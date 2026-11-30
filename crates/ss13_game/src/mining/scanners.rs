//! Mining scanners (server), after tg `/obj/item/mining_scanner` and
//! `/obj/item/t_scanner/adv_mining_scanner` (`code/modules/mining/equipment/mineral_scanner.dm`).
//!
//! - The manual scanner used in hand by a player pulses (`mineral_scan_pulse`, range 7) at most
//!   every 3.5 s (`cooldown`).
//! - The automatic scanners switch on and off in hand (`toggle_on`, sprite `…0`/`…1`); while on
//!   they pulse from wherever they are on the `SSobj` tick (2 s) once their cooldown (3.5 s;
//!   5 s for the lesser one) is over: range 7, the lesser one 4. A cyborg's starts on.
//! - A pulse flashes the `scan_state` of every mineral wall in range (`flash_scan`: the
//!   `ore_visuals.dmi` state fading out over 3.5 s, restarted by a new scan) and shows the
//!   minerals of the ore vents in range (`add_mineral_overlays`). A vent not yet discovered or
//!   tapped pings (sonar; radar, a balloon and "ore vent nearby" for a discovered untapped
//!   one) louder the closer it is, and the scanner shakes.
// shortcut: the admin debug scanner (`mining_scanner/admin`, every rock of the world for good)
// pulses like the manual one; admin tooling.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, DmMineral, IconIndex};
use ss13_shared::animation::{
    Animation, AnimationStep, EaseCurve, EaseMode, Easing, TransformAnimation,
};
use ss13_shared::{Appearance, Layer, MouseOpacity, TilePos};
use ss13_world::SpatialIndex;

use super::vents::OreVent;
use crate::effects::temp_visual::TempVisual;
use crate::sound::{PlaySound, playsound};
use crate::tools::now;

pub const MANUAL: &str = "/obj/item/mining_scanner";
pub const AUTO: &str = "/obj/item/t_scanner/adv_mining_scanner";
const LESSER: &str = "/obj/item/t_scanner/adv_mining_scanner/lesser";
const CYBORG: &str = "/obj/item/t_scanner/adv_mining_scanner/cyborg";
/// `world.view` ("15x15") of the manual scan, the automatic one's `range`.
const VIEW_RANGE: u32 = 7;
/// `SSobj` `wait`.
const PROCESS_SECS: f64 = 2.0;
const ORE_VISUALS: &str = "icons/effects/ore_visuals.dmi";
/// `/obj/effect/temp_visual/mining_overlay`: `duration`, `HIGH_GAME_PLANE`, `FLASH_LAYER`.
const OVERLAY_SECS: f64 = 3.5;
const HIGH_GAME_PLANE: i16 = 32;
const FLASH_LAYER: f32 = 1.0;

/// A scanner's `current_cooldown` (and an automatic one's `on`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MiningScanner {
    pub on: bool,
    pub ready_at: f64,
}

/// A `mining_overlay` flashing the ore of the wall on its tile.
#[derive(Component, Clone, Copy, Debug)]
struct ScanOverlay;

#[derive(Resource, Default)]
struct ProcessClock {
    next: f64,
}

pub(super) struct ScannersPlugin;

impl Plugin for ScannersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProcessClock>()
            .add_observer(cyborg_starts_on)
            .add_systems(Update, process);
    }
}

fn item_path(world: &World, e: Entity) -> Option<&str> {
    world.get::<DmItem>(e).map(|i| i.path.as_str())
}

/// `cooldown` and `range` of a scanner type; `None` for anything else.
fn stats(path: &str) -> Option<(f64, u32)> {
    if is_under(path, LESSER) {
        Some((5.0, 4))
    } else if is_under(path, AUTO) || is_under(path, MANUAL) {
        Some((3.5, VIEW_RANGE))
    } else {
        None
    }
}

/// `adv_mining_scanner/cyborg/Initialize`: `toggle_on()`.
fn cyborg_starts_on(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    if items
        .get(add.entity)
        .is_ok_and(|i| is_under(&i.path, CYBORG))
    {
        let item = add.entity;
        commands.queue(move |world: &mut World| {
            if world.get_entity(item).is_ok() {
                toggle_on(world, item);
            }
        });
    }
}

/// `attack_self` of both kinds. True when `item` is a mining scanner.
pub fn attack_self(world: &mut World, mob: Entity, item: Entity) -> bool {
    let Some(path) = item_path(world, item).map(str::to_owned) else {
        return false;
    };
    if is_under(&path, AUTO) {
        toggle_on(world, item);
        return true;
    }
    if !is_under(&path, MANUAL) {
        return false;
    }
    // `if(!user.client)`.
    if world.get::<crate::server::PlayerMob>(mob).is_none() {
        return true;
    }
    let Some((cooldown, range)) = stats(&path) else {
        return true;
    };
    let t = now(world);
    let state = world
        .get::<MiningScanner>(item)
        .copied()
        .unwrap_or_default();
    if state.ready_at > t {
        return true;
    }
    world.entity_mut(item).insert(MiningScanner {
        ready_at: t + cooldown,
        ..state
    });
    if let Some(pos) = world.get::<TilePos>(mob).copied() {
        mineral_scan_pulse(world, pos, range, Some(item));
    }
    true
}

/// `toggle_on`: `on` flips, the sprite's last digit follows (`advmining0` -> `advmining1`).
fn toggle_on(world: &mut World, item: Entity) {
    let mut state = world
        .get::<MiningScanner>(item)
        .copied()
        .unwrap_or_default();
    state.on = !state.on;
    world.entity_mut(item).insert(state);
    let id = match (world.get::<DmAtom>(item), world.get_resource::<IconIndex>()) {
        (Some(atom), Some(icons)) => {
            let mut base = atom.icon_state.clone();
            base.pop();
            icons.get(&atom.icon, &format!("{base}{}", u8::from(state.on)))
        }
        _ => None,
    };
    if let (Some(id), Some(mut look)) = (id, world.get_mut::<Appearance>(item))
        && look.icon_state != id
    {
        look.icon_state = id;
    }
    let holder = world.get::<crate::inventory::CarriedBy>(item).map(|c| c.0);
    if let Some(mob) = holder
        && let Some(mut inventory) = world.get_mut::<crate::inventory::Inventory>(mob)
    {
        inventory.set_changed();
    }
}

/// `process` -> `scan()` of the automatic scanners that are on.
/// Cost: every 2 s, one pass over the switched-on scanners (a handful).
fn process(world: &mut World) {
    let t = now(world);
    let mut clock = world.resource_mut::<ProcessClock>();
    if t < clock.next {
        return;
    }
    clock.next = t + PROCESS_SECS;
    let due: Vec<(Entity, String)> = world
        .query::<(Entity, &MiningScanner, &DmItem)>()
        .iter(world)
        .filter(|(_, s, _)| s.on && s.ready_at <= t)
        .map(|(e, _, i)| (e, i.path.clone()))
        .collect();
    for (item, path) in due {
        let Some((cooldown, range)) = stats(&path) else {
            continue;
        };
        if let Some(mut s) = world.get_mut::<MiningScanner>(item) {
            s.ready_at = t + cooldown;
        }
        if let Some(pos) = crate::explosions::turf_of(world, item) {
            mineral_scan_pulse(world, pos, range, Some(item));
        }
    }
}

/// `mineral_scan_pulse(start_turf, range, scanner)`.
pub fn mineral_scan_pulse(world: &mut World, start: TilePos, range: u32, scanner: Option<Entity>) {
    let mut vents_nearby = false;
    let mut undiscovered = false;
    let mut radar_volume: i32 = 30;
    let scanner_pos = scanner.and_then(|s| crate::explosions::turf_of(world, s));
    let near: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .in_radius(start, range)
        .collect();
    let mut rocks = Vec::new();
    for e in near {
        if let Some(vent) = world.get::<OreVent>(e) {
            if !vents_nearby && (!vent.discovered || !vent.tapped) {
                vents_nearby = true;
                if vent.discovered {
                    undiscovered = true;
                }
            }
            let dist = world
                .get::<TilePos>(e)
                .zip(scanner_pos)
                .and_then(|(a, b)| a.chebyshev(b))
                .unwrap_or(0) as i32;
            radar_volume = radar_volume.max(80 - dist * 10);
            super::vents::add_mineral_overlays(world, e);
        } else if let (Some(m), Some(&pos)) = (world.get::<DmMineral>(e), world.get::<TilePos>(e))
            && !m.scan_state.is_empty()
        {
            rocks.push((pos, m.scan_state.clone()));
        }
    }
    for (pos, state) in rocks {
        flash_scan(world, pos, &state);
    }
    let Some(scanner) = scanner.filter(|_| vents_nearby) else {
        return;
    };
    let Some(at) = scanner_pos else {
        return;
    };
    let sound = if undiscovered {
        crate::balloon::balloon_alert_to_viewers(world, scanner, "ore vent nearby", None, &[]);
        "sound/machines/radar-ping.ogg"
    } else {
        "sound/machines/sonar-ping.ogg"
    };
    playsound(world, PlaySound::new(at, sound, radar_volume as f32, false));
    crate::animation::play(world, scanner, Animation::Transform(spasm(15)));
}

/// `spasm_animation(loops)`: a one-pixel shake around the rest pose.
fn spasm(loops: u16) -> TransformAnimation {
    let step = |offset: [f32; 2], time_ds: f32| AnimationStep {
        offset,
        ..AnimationStep::rest(time_ds)
    };
    TransformAnimation {
        steps: vec![
            step([-1.0, 0.0], 0.1),
            step([0.0, 1.0], 0.1),
            step([1.0, 0.0], 0.2),
            step([0.0, -1.0], 0.3),
            step([0.0, 0.0], 0.1),
        ],
        loops,
    }
}

/// `/turf/closed/mineral/flash_scan`: the wall's ore over it, fading to nothing in 3.5 s; a new
/// scan restarts it.
fn flash_scan(world: &mut World, pos: TilePos, state: &str) {
    clear_overlays(world, pos);
    let fade = Easing {
        curve: EaseCurve::Linear,
        mode: EaseMode::In,
    };
    let look = (ORE_VISUALS, state, [0, 0], FLASH_LAYER, HIGH_GAME_PLANE);
    if let Some(e) = spawn_fading(world, pos, look, OVERLAY_SECS, fade) {
        world.entity_mut(e).insert(ScanOverlay);
    }
}

/// The scan flashes on `pos` end (`gets_drilled`, a new flash).
pub(super) fn clear_overlays(world: &mut World, pos: TilePos) {
    let old: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .filter(|&e| world.get::<ScanOverlay>(e).is_some())
        .collect();
    for e in old {
        world.despawn(e);
    }
}

/// An unclickable `(dmi, state, offset, layer, plane)` visual on `pos` that fades out over
/// `secs` and is then gone (`animate(src, alpha = 0, time, easing)` on a temporary visual or a
/// `flick_overlay_view`).
pub(super) fn spawn_fading(
    world: &mut World,
    pos: TilePos,
    (dmi, state, offset, layer, plane): (&str, &str, [i16; 2], f32, i16),
    secs: f64,
    easing: Easing,
) -> Option<Entity> {
    let id = world.get_resource::<IconIndex>()?.get(dmi, state)?;
    let t = now(world);
    let e = world
        .spawn((
            Name::new(state.to_owned()),
            pos,
            Appearance {
                icon_state: id,
                layer: Layer(layer),
                plane,
                color: None,
                pixel_offset: offset,
                rotation: 0,
                scale: [1.0, 1.0],
                overlays: vec![],
                mouse_opacity: MouseOpacity::Transparent,
                glide: 0,
                filters: Vec::new(),
                maptext: None,
            },
            ss13_net::server::Networked,
            TempVisual { until: t + secs },
        ))
        .id();
    crate::animation::play(
        world,
        e,
        Animation::Transform(TransformAnimation {
            steps: vec![AnimationStep {
                alpha: Some(0),
                easing,
                ..AnimationStep::rest(secs as f32 * 10.0)
            }],
            loops: 1,
        }),
    );
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_stats_follow_their_types() {
        assert_eq!(stats(MANUAL), Some((3.5, 7)));
        assert_eq!(stats(AUTO), Some((3.5, 7)));
        assert_eq!(stats(LESSER), Some((5.0, 4)));
        assert_eq!(stats(CYBORG), Some((3.5, 7)));
        assert_eq!(stats("/obj/item/t_scanner"), None);
    }

    #[test]
    fn spasm_returns_to_rest() {
        let a = spasm(15);
        assert_eq!(a.loops, 15);
        assert_eq!(a.steps.last().unwrap().offset, [0.0, 0.0]);
    }
}
