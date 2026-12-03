//! `/obj/effect/countdown` (`countdown.dm`): a number over a ticking thing that only observers
//! see (`INVISIBILITY_OBSERVER`, `GHOST_PLANE`), its maptext redrawn when the value changes.
//!
//! Attached to every nuclear bomb (`nuclearbomb`: the seconds left while timing), supermatter
//! crystal (`supermatter`: the integrity percent, always), anomaly (`anomaly`: the seconds to its
//! detonation unless immortal), doomsday device (`doomsday`, on the malf AI: the seconds left
//! while timing) and kudzu flower bud (`flower_bud`: the seconds to its venus human trap). A
//! countdown follows its thing's tile and goes with it.
//!
//! Cost: one pass over the live countdowns per tick (a handful on a station); the `Appearance`
//! changes only when the shown text does.
//
// The syndicate bomb, transformer and hourglass countdowns belong to those objects' groups (not
// ported). The flower bud shows its unrounded seconds; tg samples them every `SSfastprocess`
// fire (0.2 s), so they are cut to that step here too.

use bevy::prelude::*;
use ss13_mapload::DmObj;
use ss13_mapload::fidelity::{IconIndex, is_under};
use ss13_net::server::{Invisibility, Networked};
use ss13_shared::{Appearance, Layer, Maptext, MaptextVAlign, MouseOpacity, TilePos};

use crate::antag::nukeop::bomb::NuclearBomb;
use crate::events::anomalies::Anomaly;
use crate::mobs::jungle::{FlowerBud, GROWTH_TIME};
use crate::power::supermatter::Supermatter;
use crate::silicon::malf_doomsday::Doomsday;

/// A countdown's drawn nothing: tg's has no icon, only maptext.
const BLANK: (&str, &str) = ("icons/effects/effects.dmi", "nothing");
const SHARD: &str = "/obj/machinery/power/supermatter_crystal/shard";

/// `/obj/effect/countdown`'s `desc`.
const DESC: &str = "We're leaving together\nBut still it's farewell\nAnd maybe we'll come back\nTo Earth, who can tell?";

/// What a countdown counts (its subtype).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountdownKind {
    NuclearBomb,
    Supermatter,
    Anomaly,
    Doomsday,
    FlowerBud,
}

impl CountdownKind {
    /// The subtype's `name`.
    fn name(self) -> &'static str {
        match self {
            Self::NuclearBomb => "nuclear bomb countdown",
            Self::Supermatter => "supermatter damage",
            Self::Anomaly => "anomaly countdown",
            Self::Doomsday => "doomsday countdown",
            Self::FlowerBud => "flower bud countdown",
        }
    }

    /// The subtype's `color` (the text's; `.maptext` is white).
    fn color(self) -> [u8; 4] {
        match self {
            Self::NuclearBomb => [0x81, 0xFF, 0x14, 0xFF],
            Self::Supermatter => [0x00, 0xFF, 0x80, 0xFF],
            Self::Anomaly | Self::Doomsday | Self::FlowerBud => [0xFF, 0x00, 0x00, 0xFF],
        }
    }

    /// `<div align='center'>` in the subtype's `get_value`.
    fn centered(self) -> bool {
        matches!(self, Self::Supermatter | Self::Doomsday)
    }

    /// The `valign` of the subtype's `get_value` (BYOND's default: top).
    fn valign(self) -> MaptextVAlign {
        match self {
            Self::Supermatter => MaptextVAlign::Bottom,
            Self::Doomsday => MaptextVAlign::Middle,
            _ => MaptextVAlign::Top,
        }
    }
}

/// An `/obj/effect/countdown` on `attached`'s tile.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Countdown {
    pub attached: Entity,
    pub kind: CountdownKind,
    /// `displayed_text`.
    pub shown: Option<String>,
}

/// On a thing with a countdown: the countdown.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HasCountdown(pub Entity);

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            attach_countdowns,
            tick_countdowns.run_if(any_with_component::<Countdown>),
        )
            .chain(),
    );
}

/// `countdown = new(src)` of the things' `Initialize`.
#[allow(clippy::type_complexity)]
fn attach_countdowns(
    nukes: Query<Entity, (With<NuclearBomb>, Without<HasCountdown>)>,
    crystals: Query<Entity, (With<Supermatter>, Without<HasCountdown>)>,
    anomalies: Query<Entity, (With<Anomaly>, Without<HasCountdown>)>,
    dooms: Query<Entity, (With<Doomsday>, Without<HasCountdown>)>,
    buds: Query<Entity, (With<FlowerBud>, Without<HasCountdown>)>,
    mut commands: Commands,
) {
    let new = nukes
        .iter()
        .map(|e| (e, CountdownKind::NuclearBomb))
        .chain(crystals.iter().map(|e| (e, CountdownKind::Supermatter)))
        .chain(anomalies.iter().map(|e| (e, CountdownKind::Anomaly)))
        .chain(dooms.iter().map(|e| (e, CountdownKind::Doomsday)))
        .chain(buds.iter().map(|e| (e, CountdownKind::FlowerBud)));
    for (attached, kind) in new {
        commands.queue(move |world: &mut World| {
            spawn_countdown(world, attached, kind);
        });
    }
}

/// A countdown on `attached`'s tile; it waits while `attached` is off the map (`retry_attach`).
pub fn spawn_countdown(world: &mut World, attached: Entity, kind: CountdownKind) -> Option<Entity> {
    if world.get::<HasCountdown>(attached).is_some() {
        return None;
    }
    let pos = *world.get::<TilePos>(attached)?;
    let icon_state = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(BLANK.0, BLANK.1))?;
    // `supermatter`: `pixel_y = 8`, a shard's -12.
    let pixel_y = match kind {
        CountdownKind::Supermatter
            if world
                .get::<DmObj>(attached)
                .is_some_and(|o| is_under(&o.path, SHARD)) =>
        {
            -12
        }
        CountdownKind::Supermatter => 8,
        _ => 0,
    };
    let countdown = world
        .spawn((
            Countdown {
                attached,
                kind,
                shown: None,
            },
            pos,
            Appearance {
                icon_state,
                layer: Layer(3.0),
                plane: crate::ghost::GHOST_PLANE,
                color: None,
                pixel_offset: [0, pixel_y],
                rotation: 0,
                scale: [1.0, 1.0],
                overlays: Vec::new(),
                mouse_opacity: MouseOpacity::Icon,
                glide: 0,
                filters: Vec::new(),
                maptext: None,
            },
            Networked,
            Invisibility(crate::ghost::INVISIBILITY_OBSERVER),
            Name::new(kind.name()),
        ))
        .id();
    world.entity_mut(attached).insert(HasCountdown(countdown));
    Some(countdown)
}

/// `get_value()` of `kind` on `attached`: `None` when it shows nothing; `Err` when the thing is
/// gone or no longer counts (`qdel(src)`).
fn value(
    world: &World,
    attached: Entity,
    kind: CountdownKind,
    now: f64,
) -> Result<Option<String>, ()> {
    let shown = match kind {
        CountdownKind::NuclearBomb => {
            let state = &world.get::<NuclearBomb>(attached).ok_or(())?.state;
            // `round(N.get_time_left(), 1)`; a 0 shows nothing (`if(displayed_text)`).
            state
                .timing
                .then(|| state.time_left(now))
                .filter(|&s| s > 0)
                .map(|s| s.to_string())
        }
        CountdownKind::Supermatter => {
            let crystal = &world.get::<Supermatter>(attached).ok_or(())?.crystal;
            Some(format!("{}%", crystal.integrity_percent().floor()))
        }
        CountdownKind::Anomaly => {
            let a = world.get::<Anomaly>(attached).ok_or(())?;
            // `round(time_left)` is a floor; immortal ones `stop()`.
            let left = (a.death_time - now).max(0.0).floor();
            (!a.immortal && left > 0.0).then(|| left.to_string())
        }
        CountdownKind::Doomsday => {
            let d = world.get::<Doomsday>(attached).ok_or(())?;
            // `timing` until it runs out; `seconds_remaining()`.
            d.doom_at
                .is_none()
                .then(|| (d.detonate_at - now).max(0.0).floor().to_string())
        }
        CountdownKind::FlowerBud => {
            let bud = world.get::<FlowerBud>(attached).ok_or(())?;
            let left = (bud.planted + GROWTH_TIME - now).max(0.0);
            // `SSfastprocess` wait: 0.2 s.
            let stepped = (left * 5.0).round() / 5.0;
            (stepped > 0.0).then(|| stepped.to_string())
        }
    };
    Ok(shown)
}

/// `countdown/examine`: the desc (the countdown has no `DmName`), then the shown value.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(c) = world.get::<Countdown>(target) else {
        return;
    };
    lines.push((ss13_shared::chat::Span::Italics, DESC.to_owned()));
    let shown = c.shown.as_deref().unwrap_or_default();
    lines.push((
        ss13_shared::chat::Span::Plain,
        format!("This countdown is displaying: {shown}."),
    ));
}

/// `countdown/process()`: follows the thing and redraws on a new value.
fn tick_countdowns(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut q = world.query::<(Entity, &Countdown)>();
    let countdowns: Vec<(Entity, Entity, CountdownKind, Option<String>)> = q
        .iter(world)
        .map(|(e, c)| (e, c.attached, c.kind, c.shown.clone()))
        .collect();
    for (countdown, attached, kind, shown) in countdowns {
        let Ok(new) = value(world, attached, kind, now) else {
            if let Ok(mut thing) = world.get_entity_mut(attached) {
                thing.remove::<HasCountdown>();
            }
            world.despawn(countdown);
            continue;
        };
        if let Some(&pos) = world.get::<TilePos>(attached)
            && world.get::<TilePos>(countdown) != Some(&pos)
        {
            world.entity_mut(countdown).insert(pos);
        }
        if new == shown {
            continue;
        }
        let maptext = new.clone().map(|text| Maptext {
            text,
            color: kind.color(),
            offset: [0, 0],
            width: crate::maptext::DEFAULT_WIDTH,
            centered: kind.centered(),
            height: crate::maptext::DEFAULT_HEIGHT,
            valign: kind.valign(),
        });
        crate::maptext::set(world, countdown, maptext);
        if let Some(mut c) = world.get_mut::<Countdown>(countdown) {
            c.shown = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use ss13_shared::IconStateId;

    use super::*;
    use crate::antag::nukeop::bomb::NukeState;

    #[test]
    fn a_timing_nuke_shows_its_seconds_to_observers() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let mut icons = std::collections::HashMap::new();
        icons.insert((BLANK.0.to_owned(), BLANK.1.to_owned()), IconStateId(7));
        world.insert_resource(IconIndex(icons));
        let nuke = world
            .spawn((
                TilePos::new(3, 4, 1),
                NuclearBomb {
                    state: NukeState::default(),
                    disk: None,
                    syndicate: false,
                    actually_explode_at: None,
                    previous_level: Default::default(),
                },
            ))
            .id();
        world.run_system_once(attach_countdowns).unwrap();
        let countdown = world.get::<HasCountdown>(nuke).expect("attached").0;
        assert_eq!(
            world.get::<TilePos>(countdown),
            Some(&TilePos::new(3, 4, 1))
        );
        assert_eq!(
            world.get::<Invisibility>(countdown),
            Some(&Invisibility(crate::ghost::INVISIBILITY_OBSERVER))
        );
        let text = |world: &World| {
            world
                .get::<Appearance>(countdown)
                .unwrap()
                .maptext
                .as_ref()
                .map(|m| m.text.clone())
        };
        tick_countdowns(&mut world);
        assert_eq!(text(&world), None, "not timing: nothing shown");

        {
            let mut bomb = world.get_mut::<NuclearBomb>(nuke).unwrap();
            bomb.state.timing = true;
            bomb.state.detonation_at = Some(90.0);
        }
        tick_countdowns(&mut world);
        assert_eq!(text(&world).as_deref(), Some("90"));
        let mut lines = Vec::new();
        examine_lines(&world, countdown, &mut lines);
        assert_eq!(
            lines.last().map(|l| l.1.as_str()),
            Some("This countdown is displaying: 90.")
        );
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(30));
        tick_countdowns(&mut world);
        assert_eq!(text(&world).as_deref(), Some("60"));
        let color = world
            .get::<Appearance>(countdown)
            .unwrap()
            .maptext
            .as_ref()
            .unwrap()
            .color;
        assert_eq!(color, [0x81, 0xFF, 0x14, 0xFF]);
        let valign = world
            .get::<Appearance>(countdown)
            .unwrap()
            .maptext
            .as_ref()
            .map(|m| (m.height, m.valign));
        assert_eq!(valign, Some((32, MaptextVAlign::Top)));
        assert_eq!(CountdownKind::Supermatter.valign(), MaptextVAlign::Bottom);
        assert_eq!(CountdownKind::Doomsday.valign(), MaptextVAlign::Middle);

        world.despawn(nuke);
        tick_countdowns(&mut world);
        assert!(world.get_entity(countdown).is_err(), "gone with its bomb");
    }
}
