//! Closets in motion and from inside (server):
//!
//! - The door swings open or shut (tg `animate_door`): over `door_anim_time` the door sprite
//!   (`[icon_door || icon_state]_door`) turns about its hinge up to `door_anim_angle`, squished
//!   as it turns (`door_anim_squish`), its back (`[icon_state]_back`) showing past 90°, as two
//!   temporary visuals on the closet's tile; the closet's own door overlays wait for the end
//!   (`is_animating_door`). A closing door sweeps clones of the contents in, each clipped to
//!   the closet by an alpha mask (`/obj/effect/appearance_clone/closet_item`).
//! - A closet someone is breaking out of shakes every second (`check_if_shake`, `Shake`).
//! - The mobs inside a closed closet see it grayed with its contents and a faint door
//!   (`/datum/closet_see_inside`), as an alternate appearance only they get.
// shortcut: the inside view is a snapshot taken at closing, without the mask that keeps the
// contents within the closet's outline (`closet_see_inside_mask.dmi` moved 3 px down, on the
// contents only): here they are overlays of the gray closet, which an appearance filter would
// clip too, and an overlay mask has no offset; add with either in the contract.

use bevy::prelude::*;
use ss13_mapload::DmCloset;
use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
use ss13_shared::appearance::Overlay;
use ss13_shared::{Appearance, Dir, Facing, Filter, Layer, MouseOpacity, TilePos};

use super::{BELOW_OBJ_LAYER, Closet, InCloset, OBJ_LAYER};
use crate::alt_appearance::{Seers, add_alt_appearance, remove_alt_appearance};
use crate::construction::Job;
use crate::effects::temp_visual::{ABOVE_MOB_LAYER, TempVisual};
use crate::storage::Stored;
use crate::tools::DoAfter;

/// tg defaults of `door_anim_angle`, `door_anim_squish`, `door_hinge_x`.
const DOOR_ANGLE: f32 = 140.0;
const DOOR_SQUISH: f32 = 0.2;
const DOOR_HINGE_X: f32 = -6.5;
/// `world.tick_lag`: the door takes one step per tick.
const TICK_LAG_DS: f32 = 0.5;
/// `check_if_shake`'s `next_check_time`.
const SHAKE_CHECK_SECS: f64 = 1.0;
/// `Shake(..., shake_duration = 0.3 SECONDS, shake_interval = 0.1 SECONDS)`: two random
/// offsets and back, a decisecond each.
const SHAKE_INTERVAL_DS: f32 = 1.0;
const SEE_INSIDE: &str = "closet_see_inside";
/// `COLOR_GRAY` of the inside view.
const GRAY: [u8; 4] = [128, 128, 128, 255];
/// The inside view's door: `alpha = 85`, grayed with the rest.
const INSIDE_DOOR: [u8; 4] = [128, 128, 128, 85];

/// The closet's door overlays are hidden until `until` (game time, seconds).
#[derive(Component, Clone, Copy, Debug)]
pub struct DoorAnimating {
    until: f64,
}

/// How a closet's door swings: `door_anim_angle` (degrees), `door_anim_squish`,
/// `door_hinge_x` (pixels from the sprite's center).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DoorSwing {
    pub angle: f32,
    pub squish: f32,
    pub hinge_x: f32,
}

impl Default for DoorSwing {
    fn default() -> Self {
        Self {
            angle: DOOR_ANGLE,
            squish: DOOR_SQUISH,
            hinge_x: DOOR_HINGE_X,
        }
    }
}

impl DoorSwing {
    /// 0 is an unconverted var: no closet type sets one of these to 0.
    pub fn from_dm(dm: &DmCloset) -> Self {
        let or = |v: f32, default: f32| if v == 0.0 { default } else { v };
        Self {
            angle: or(dm.door_anim_angle, DOOR_ANGLE),
            squish: or(dm.door_anim_squish, DOOR_SQUISH),
            hinge_x: or(dm.door_hinge_x, DOOR_HINGE_X),
        }
    }
}

/// One tick of the door (`get_door_transform(angle)`): its horizontal scale, vertical shear
/// and offset, and whether its front shows (`angle < 90`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DoorFrame {
    pub scale_x: f32,
    pub skew_y: f32,
    pub offset: [f32; 2],
    pub front: bool,
}

/// `animate_door`'s ticks, `0 to door_anim_time / world.tick_lag`.
pub fn door_frames(swing: DoorSwing, time_ds: f32, closing: bool) -> Vec<DoorFrame> {
    let steps = (time_ds / TICK_LAG_DS).round().max(1.0) as u32;
    let h = swing.hinge_x;
    (0..=steps)
        .map(|step| {
            let t = step as f32 / steps as f32;
            let angle = swing.angle * if closing { 1.0 - t } else { t };
            let (sin, cos) = angle.to_radians().sin_cos();
            let skew_y = -sin * swing.squish;
            // `Translate(-hinge) * matrix(cos, 0, 0, skew, 1, 0) * Translate(hinge)`: the hinge
            // stays put, so the shear's lift at the hinge is taken back.
            DoorFrame {
                scale_x: cos,
                skew_y,
                offset: [h * (1.0 - cos), -skew_y * h],
                front: angle < 90.0,
            }
        })
        .collect()
}

/// The front's and the back's animations: both follow the door, each is drawn only while
/// its side faces the viewer (BYOND changes the `icon_state` at the start of a step).
pub fn door_animations(frames: &[DoorFrame]) -> [TransformAnimation; 2] {
    [true, false].map(|front| {
        let alpha = |f: &DoorFrame| if f.front == front { 255 } else { 0 };
        let at = |f: &DoorFrame, alpha: Option<u8>, time_ds: f32| AnimationStep {
            offset: f.offset,
            scale: [f.scale_x, 1.0],
            skew: [0.0, f.skew_y],
            alpha,
            ..AnimationStep::rest(time_ds)
        };
        let mut steps = vec![at(&frames[0], Some(alpha(&frames[0])), 0.0)];
        for pair in frames.windows(2) {
            if pair[1].front != pair[0].front {
                steps.push(at(&pair[0], Some(alpha(&pair[1])), 0.0));
            }
            steps.push(at(&pair[1], None, TICK_LAG_DS));
        }
        TransformAnimation { steps, loops: 1 }
    })
}

/// tg `animate_door(closing)`: nothing for a closet without a door animation.
pub(super) fn animate_door(world: &mut World, closet: Entity, closing: bool) {
    let Some(state) = world.get::<Closet>(closet) else {
        return;
    };
    if state.door_anim_time <= 0.0 {
        return;
    }
    let time = state.door_anim_time;
    let swing = state.door_swing;
    let mask = state.sprites.door_mask;
    let sides = [
        (state.sprites.door_front, true),
        (state.sprites.door_back, false),
    ];
    let (Some(&pos), Some(look)) = (
        world.get::<TilePos>(closet),
        world.get::<Appearance>(closet).cloned(),
    ) else {
        return;
    };
    let now = world.resource::<Time>().elapsed_secs_f64();
    let until = now + f64::from(time) / 10.0;
    // Float layers follow the closet's layer once `update_appearance` has run.
    let closet_layer = if closing { OBJ_LAYER } else { BELOW_OBJ_LAYER };
    if closing && let Some(mask) = mask {
        clone_contents(world, closet, pos, mask, closet_layer, until);
    }
    let [front_anim, back_anim] = door_animations(&door_frames(swing, time, closing));
    for ((sprite, front), anim) in sides.into_iter().zip([front_anim, back_anim]) {
        let Some(icon_state) = sprite else {
            continue;
        };
        // The front swings out over the mobs (`ABOVE_MOB_LAYER`), the back lies over the
        // closet (`FLOAT_LAYER`).
        let layer = if front {
            ABOVE_MOB_LAYER
        } else {
            closet_layer + 0.01
        };
        let visual = world
            .spawn((
                Name::new("closet door"),
                pos,
                Facing(Dir::South),
                Appearance {
                    icon_state,
                    layer: Layer(layer),
                    overlays: vec![],
                    rotation: 0,
                    mouse_opacity: MouseOpacity::Transparent,
                    glide: 0,
                    scale: [1.0, 1.0],
                    filters: vec![],
                    maptext: None,
                    ..look.clone()
                },
                ss13_net::server::Networked,
                TempVisual { until },
            ))
            .id();
        crate::animation::play(world, visual, Animation::Transform(anim));
    }
    world
        .get_mut::<Closet>(closet)
        .expect("checked above")
        .animating_door = true;
    world.entity_mut(closet).insert(DoorAnimating { until });
}

/// The contents a closing door sweeps in: clones of their looks at the closet, under the
/// door's back (`FLOAT_LAYER - 1`), each masked to the closet with the mask moved back by the
/// clone's own pixel offset; gone with the door (`end_door_animation`).
fn clone_contents(
    world: &mut World,
    closet: Entity,
    pos: TilePos,
    mask: ss13_shared::IconStateId,
    closet_layer: f32,
    until: f64,
) {
    let mut contents: Vec<Entity> = world
        .get::<Stored>(closet)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    contents.extend(super::mobs_inside(world, closet));
    for e in contents {
        let Some(seen) = world.get::<Appearance>(e) else {
            continue;
        };
        let mut look = seen.clone();
        // A mob inside is drawn transparent; the clone shows it as it was.
        if let Some(inside) = world.get::<InCloset>(e) {
            look.color = inside.look.0;
        }
        look.layer = Layer(closet_layer + 0.005);
        look.mouse_opacity = MouseOpacity::Transparent;
        look.glide = 0;
        look.filters.push(Filter::AlphaMask {
            mask,
            offset: [-look.pixel_offset[0], -look.pixel_offset[1]],
            inverse: false,
        });
        let facing = world
            .get::<Facing>(e)
            .copied()
            .unwrap_or(Facing(Dir::South));
        world.spawn((
            Name::new("closet item clone"),
            pos,
            facing,
            look,
            ss13_net::server::Networked,
            TempVisual { until },
        ));
    }
}

/// tg `end_door_animation`: the door overlays come back.
pub(super) fn end_door_animations(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let done: Vec<Entity> = world
        .query::<(Entity, &DoorAnimating)>()
        .iter(world)
        .filter(|(_, a)| a.until <= now)
        .map(|(e, _)| e)
        .collect();
    for closet in done {
        world.entity_mut(closet).remove::<DoorAnimating>();
        if let Some(mut state) = world.get_mut::<Closet>(closet) {
            state.animating_door = false;
        }
        super::refresh_look(world, closet);
    }
}

/// `check_if_shake` once a second: the closets someone is breaking out of shake.
pub(super) fn shake_resisting(world: &mut World, mut next: Local<f64>) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    if now < *next {
        return;
    }
    *next = now + SHAKE_CHECK_SECS;
    let closets: Vec<Entity> = world
        .query::<&DoAfter>()
        .iter(world)
        .filter(|a| matches!(a.job, Job::ClosetBreakout))
        .map(|a| a.target)
        .collect();
    for closet in closets {
        shake(world, closet);
    }
}

/// tg `Shake(x_shake_pixel_shift, y_shake_pixel_shift, 0.3 SECONDS, 0.1 SECONDS)`: closets
/// shift up to 2 px across and 1 up or down, crates 1 and 2.
fn shake(world: &mut World, closet: Entity) {
    let Some(is_crate) = world.get::<Closet>(closet).map(|c| c.sprites.is_crate) else {
        return;
    };
    let shift: [f32; 2] = if is_crate { [1.0, 2.0] } else { [2.0, 1.0] };
    let rolls = {
        let mut rng = world.get_resource_or_init::<crate::animation::AnimationRng>();
        [0, 1].map(|_| {
            [0, 1].map(|axis| {
                // `rand(-shift, shift)`: whole pixels.
                (rng.signed_unit() * (shift[axis] + 0.5))
                    .round()
                    .clamp(-shift[axis], shift[axis])
            })
        })
    };
    let step = |offset: [f32; 2]| AnimationStep {
        offset,
        ..AnimationStep::rest(SHAKE_INTERVAL_DS)
    };
    let animation = TransformAnimation {
        steps: vec![
            step(rolls[0]),
            step(rolls[1]),
            AnimationStep::rest(SHAKE_INTERVAL_DS),
        ],
        loops: 1,
    };
    crate::animation::play(world, closet, Animation::Transform(animation));
}

/// `on_closet_closed`: the mobs inside see the closet grayed, its contents in it and its door
/// faint over them.
pub(super) fn see_inside(world: &mut World, closet: Entity) {
    let mobs = super::mobs_inside(world, closet);
    if mobs.is_empty() {
        return;
    }
    let Some(state) = world.get::<Closet>(closet) else {
        return;
    };
    let (Some(base), door) = (state.sprites.base, state.sprites.door_closed) else {
        return;
    };
    let Some(mut look) = world.get::<Appearance>(closet).cloned() else {
        return;
    };
    look.icon_state = base;
    look.color = Some(GRAY);
    look.layer = Layer(BELOW_OBJ_LAYER);
    let items: Vec<Entity> = world
        .get::<Stored>(closet)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    let mut overlays = Vec::new();
    for e in items.iter().chain(&mobs) {
        let Some(seen) = world.get::<Appearance>(*e) else {
            continue;
        };
        // A mob inside is drawn transparent; its own color is the one it had.
        let color = world
            .get::<InCloset>(*e)
            .map_or(seen.color, |inside| inside.look.0);
        overlays.push(Overlay {
            color: gray(color),
            pixel_offset: seen.pixel_offset,
            ..Overlay::new(seen.icon_state)
        });
        overlays.extend(seen.overlays.iter().map(|o| Overlay {
            color: gray(o.color),
            pixel_offset: [
                o.pixel_offset[0] + seen.pixel_offset[0],
                o.pixel_offset[1] + seen.pixel_offset[1],
            ],
            ..o.clone()
        }));
    }
    if let Some(door) = door {
        overlays.push(Overlay {
            color: Some(INSIDE_DOOR),
            ..Overlay::new(door)
        });
    }
    look.overlays = overlays;
    remove_alt_appearance(world, closet, SEE_INSIDE);
    add_alt_appearance(world, closet, SEE_INSIDE, Seers { mobs, groups: 0 }, look);
}

/// `on_closet_pre_open`: the inside view is gone.
pub(super) fn stop_seeing_inside(world: &mut World, closet: Entity) {
    remove_alt_appearance(world, closet, SEE_INSIDE);
}

/// The `COLOR_GRAY` color filter: an own color is halved, none takes the closet's gray.
fn gray(color: Option<[u8; 4]>) -> Option<[u8; 4]> {
    color.map(|[r, g, b, a]| {
        let half = |c: u8| (u16::from(c) * 128 / 255) as u8;
        [half(r), half(g), half(b), a]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_door_turns_about_its_hinge_and_shows_its_back_past_90() {
        let swing = DoorSwing::default();
        let frames = door_frames(swing, 2.0, false);
        assert_eq!(frames.len(), 5, "4 ticks of 0.5 ds");
        assert_eq!(
            frames[0],
            DoorFrame {
                scale_x: 1.0,
                skew_y: 0.0,
                offset: [0.0, 0.0],
                front: true
            }
        );
        let last = frames[4];
        assert!(!last.front && (last.scale_x - (-0.766)).abs() < 0.01);
        // `-sin(140°) * 0.2`.
        assert!((last.skew_y - (-0.1286)).abs() < 1e-3, "{last:?}");
        // The hinge (x = -6.5, y = 0) stays where it is: shear, then scale, then offset.
        for f in &frames {
            let (x, y) = (DOOR_HINGE_X, 0.0);
            let y = y + f.skew_y * x;
            let x = x * f.scale_x;
            assert!((x + f.offset[0] - DOOR_HINGE_X).abs() < 1e-4, "{f:?}");
            assert!((y + f.offset[1]).abs() < 1e-4, "{f:?}");
        }
        assert_eq!(
            frames.iter().map(|f| f.front).collect::<Vec<_>>(),
            [true, true, true, false, false]
        );
        let closing = door_frames(swing, 2.0, true);
        assert!(!closing[0].front && closing[4].front && closing[4].scale_x == 1.0);
        // A freezer's door stops at 123°.
        let freezer = DoorSwing {
            angle: 123.0,
            squish: 0.22,
            ..swing
        };
        let end = door_frames(freezer, 2.0, false)[4];
        assert!((end.scale_x - 123f32.to_radians().cos()).abs() < 1e-4);

        let [front, back] = door_animations(&frames);
        assert_eq!(front.steps[0].alpha, Some(255));
        assert_eq!(back.steps[0].alpha, Some(0));
        assert_eq!(front.steps.last().unwrap().skew, [0.0, last.skew_y]);
        // The switch to the back is instant, before the step into 105°.
        let switch = front.steps.iter().position(|s| s.alpha == Some(0)).unwrap();
        assert_eq!(front.steps[switch].time_ds, 0.0);
        let total = |a: &TransformAnimation| a.steps.iter().map(|s| s.time_ds).sum::<f32>();
        assert_eq!((total(&front), total(&back)), (2.0, 2.0));
    }

    #[test]
    fn the_inside_is_gray() {
        assert_eq!(gray(None), None);
        assert_eq!(gray(Some([255, 0, 64, 200])), Some([128, 0, 32, 200]));
    }
}
