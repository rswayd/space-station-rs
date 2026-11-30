//! Pointing (server): shift+middle click, tg `ShiftMiddleClickOn` -> `/mob/verb/pointed` ->
//! `_pointed` (`code/modules/point/point.dm`, `mob/living/living.dm`).
//!
//! A living mob that is not incapacitated (restraints aside) points at something it sees, at
//! most once a second (BandaStation's `pointed_cooldown`): tg's `/obj/effect/temp_visual/point`
//! arrow (`icons/hud/screen_gen.dmi` `arrow`, `POINT_PLANE`) shows over the target for
//! `POINT_TIME` (2.5 s) and everyone in view reads "<name> указывает на <target>.", the pointer
//! "Вы указываете на <target>.". The arrow flies there from the pointer's tile in
//! `POINT_TIME / 4.5` (BandaStation's `point_at` edit) and the pointer turns to face the target
//! (`/mob/point_at` -> `face_atom`).
//!
//! A ghost points too (`/mob/dead/observer/_pointed`): its arrow has the ghost's invisibility,
//! so only those who see ghosts see it and read "<b>name</b> points to <target>.".
// shortcut: the flight is linear (tg `CIRCULAR_EASING | EASE_OUT`); add easing when the client
// animates `pixel_offset` with curves. Handless or restrained carbons point like others: tg makes
// them `*point` emote, which belongs to the emotes group (no emote system in the port yet).
// Pointing at one's own held items (tg's thought bubble) needs a HUD slot point intent; the
// inventory HUD sends only plain/alt/ctrl/right slot clicks.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::IconIndex;
use ss13_net::chat::server::SendChat;
use ss13_net::server::{Invisibility, Networked, SeeInvisible};
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_shared::{Appearance, Facing, IconStateId, Layer, MouseOpacity, TilePos};
use ss13_world::SpatialIndex;

use crate::click::{PointClick, ResolveClicks};
use crate::health::{DEFAULT_MESSAGE_RANGE, Stat};
use crate::security::name_of;

/// `POINT_TIME`.
pub const POINT_SECS: f64 = 2.5;
/// BandaStation `TIMER_COOLDOWN_START(src, "pointed_cooldown", 1 SECONDS)`.
pub const POINT_COOLDOWN_SECS: f64 = 1.0;
/// `/obj/effect/temp_visual/point`: `icon`, `icon_state`, `plane = POINT_PLANE`.
pub const POINT_ICON: (&str, &str) = ("icons/hud/screen_gen.dmi", "arrow");
const POINT_PLANE: i16 = 6;
/// `/obj/effect/temp_visual` `layer = ABOVE_MOB_LAYER`.
const ABOVE_MOB_LAYER: f32 = 4.1;

/// A pointing arrow, gone at this time.
#[derive(Component, Clone, Copy, Debug)]
pub struct PointArrow {
    pub until: f64,
}

/// A flying arrow: it is first replicated on the pointer's tile, then moves to `to` gliding.
#[derive(Component, Clone, Copy, Debug)]
pub struct ArrowFlight {
    pub to: TilePos,
    pub pixel_offset: [i16; 2],
    pub at: f64,
}

/// When the mob may point again.
#[derive(Component, Clone, Copy, Debug)]
pub struct PointCooldown(pub f64);

pub struct PointServerPlugin;

impl Plugin for PointServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                points.after(ResolveClicks),
                fly_arrows.run_if(any_with_component::<ArrowFlight>),
                expire_arrows.run_if(any_with_component::<PointArrow>),
            ),
        );
    }
}

fn points(world: &mut World, mut clicks: Local<MessageCursor<PointClick>>) {
    let clicks: Vec<PointClick> = clicks
        .read(world.resource::<Messages<PointClick>>())
        .copied()
        .collect();
    let now = world.resource::<Time>().elapsed_secs_f64();
    for click in clicks {
        let (mob, target) = (click.mob, click.target);
        let Ok(entity) = world.get_entity(mob) else {
            continue;
        };
        let ghost = entity.contains::<crate::ghost::Ghost>();
        // `/mob/living/pointed`: `INCAPACITATED_IGNORING(src, INCAPABLE_RESTRAINTS)`; a ghost
        // only has the cooldown (`/mob/_pointed`).
        if (!ghost
            && (entity.get::<Stat>() != Some(&Stat::Conscious)
                || entity.contains::<crate::closets::InCloset>()
                || crate::status_effects::incapacitation(world, mob).incapacitated))
            || entity.get::<PointCooldown>().is_some_and(|c| now < c.0)
            || world.get::<PointArrow>(target).is_some()
        {
            continue;
        }
        let invisibility = entity.get::<Invisibility>().map_or(0, |i| i.0);
        let (Some(&from), Some(&at)) = (entity.get::<TilePos>(), world.get::<TilePos>(target))
        else {
            continue;
        };
        if from.z != at.z {
            continue;
        }
        world
            .entity_mut(mob)
            .insert(PointCooldown(now + POINT_COOLDOWN_SECS));
        // `face_atom`.
        if let Some(dir) = face_dir(from, at)
            && let Some(mut facing) = world.get_mut::<Facing>(mob)
        {
            facing.set_if_neq(Facing(dir));
        }
        let offset = world
            .get::<Appearance>(target)
            .map_or([0, 0], |a| a.pixel_offset);
        spawn_arrow(world, from, at, offset, now, invisibility);
        if ghost {
            announce_ghost(world, mob, target, from, invisibility);
        } else {
            announce(world, click.client, mob, target, from);
        }
    }
}

/// BYOND `face_atom`: the cardinal of the larger offset, north/south on a tie.
fn face_dir(from: TilePos, to: TilePos) -> Option<ss13_shared::Dir> {
    use ss13_shared::Dir;
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if dx == 0 && dy == 0 {
        return None;
    }
    Some(if dx.abs() > dy.abs() {
        if dx > 0 { Dir::East } else { Dir::West }
    } else if dy > 0 {
        Dir::North
    } else {
        Dir::South
    })
}

/// The glide rate covering `from` -> `to` (plus the target's offset) in `POINT_TIME / 4.5`.
pub fn flight_rate(from: TilePos, to: TilePos, pixel_offset: [i16; 2]) -> u16 {
    let dx = (to.x - from.x) as f32 * 32.0 + f32::from(pixel_offset[0]);
    let dy = (to.y - from.y) as f32 * 32.0 + f32::from(pixel_offset[1]);
    let secs = (POINT_SECS / 4.5) as f32;
    ((dx * dx + dy * dy).sqrt() / secs)
        .ceil()
        .clamp(1.0, f32::from(u16::MAX)) as u16
}

fn spawn_arrow(
    world: &mut World,
    from: TilePos,
    at: TilePos,
    pixel_offset: [i16; 2],
    now: f64,
    invisibility: u8,
) {
    let icon = world
        .get_resource::<IconIndex>()
        .and_then(|icons| icons.get(POINT_ICON.0, POINT_ICON.1));
    let mut arrow = world.spawn((
        Name::new("pointer"),
        from,
        Appearance {
            icon_state: icon.unwrap_or(IconStateId(u32::MAX)),
            layer: Layer(ABOVE_MOB_LAYER),
            plane: POINT_PLANE,
            color: None,
            pixel_offset,
            rotation: 0,
            overlays: vec![],
            // `pointed()` ignores the arrows; nothing clicks them.
            mouse_opacity: MouseOpacity::Transparent,
            glide: 0,
            scale: [1.0, 1.0],
        },
        Networked,
        PointArrow {
            until: now + POINT_SECS,
        },
    ));
}

/// `visible_message(span_infoplain("[span_name(name)] указывает на [target]."), span_notice(...))`.
fn announce(world: &mut World, client: Entity, mob: Entity, target: Entity, from: TilePos) {
    let (name, what) = (name_of(world, mob), name_of(world, target));
    let others = crate::obj_damage::clients_in_range(world, from, DEFAULT_MESSAGE_RANGE, &[mob]);
    world.write_message(SendChat {
        clients: others,
        message: ChatMessage {
            channel: ChatChannel::Local,
            segments: vec![
                ChatSegment::new(Span::Name, name),
                ChatSegment::new(Span::Plain, format!(" указывает на {what}.")),
            ],
        },
    });
    world.write_message(SendChat {
        clients: vec![client],
        message: ChatMessage {
            channel: ChatChannel::Local,
            segments: vec![ChatSegment::new(
                Span::Notice,
                format!("Вы указываете на {what}."),
            )],
        },
    });
}

/// `temp_visual` `duration`: the arrow despawns.
fn expire_arrows(time: Res<Time>, arrows: Query<(Entity, &PointArrow)>, mut commands: Commands) {
    let now = time.elapsed_secs_f64();
    for (arrow, point) in &arrows {
        if now >= point.until {
            commands.entity(arrow).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_shared::Dir;

    #[test]
    fn faces_the_larger_offset() {
        let o = TilePos::new(5, 5, 1);
        assert_eq!(face_dir(o, TilePos::new(8, 6, 1)), Some(Dir::East));
        assert_eq!(face_dir(o, TilePos::new(4, 2, 1)), Some(Dir::South));
        assert_eq!(face_dir(o, TilePos::new(7, 7, 1)), Some(Dir::North));
        assert_eq!(face_dir(o, o), None);
    }

    #[test]
    fn the_arrow_flies_in_point_time_over_four_and_a_half() {
        let o = TilePos::new(5, 5, 1);
        // 3 tiles = 96 px in 0.556 s.
        assert_eq!(flight_rate(o, TilePos::new(8, 5, 1), [0, 0]), 173);
        assert_eq!(flight_rate(o, o, [0, 0]), 1);
    }
}
