//! Mineral floors' own behaviour (server), after tg `code/game/turfs/open/floor/mineral_floor.dm`
//! and the plasma material's `/datum/component/combustible_flooder`:
//!
//! - Plasma floors (500 units of plasma: `mat_amount * 0.05` = 25 moles) flood their tile with
//!   plasma at the trigger's temperature and scrape away (air kept) when a fire on the tile
//!   (`fire_act`) or hot air (`COMSIG_TURF_EXPOSE`) reaches `FIRE_MINIMUM_TEMPERATURE_TO_EXIST`,
//!   or a hot item (a lit welder, a lighter) is used on them.
//! - Uranium floors pulse radiation (range 1, a third of `URANIUM_IRRADIATION_CHANCE`) when a
//!   living mob steps or is put on them, or they are hit or touched, at most every 1.5 s, and set
//!   off the uranium floors around them that are not cooling down.
//! - Bananium floors squeak (`SFX_CLOWN_STEP`, then 1 s quiet) under living mobs and honk (bike
//!   horn, 2 s) when hit or touched.
//!
//! Cost: one turf lookup per living mob's step or relocation.
// shortcut: burn projectiles and sparks do not light plasma floors (`projectile_react`,
// `sparks_react`); add them with projectile hits on turfs and sparks touching atoms.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::DmTurfBuild;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_world::{Moved, Relocated, WorldSystems};

use crate::combat::CombatRng;
use crate::construction::{scrape_away, turf_at};
use crate::health::Health;
use crate::obj_damage::is_under;
use crate::sound::{PlaySound, playsound};

const PLASMA: &str = "/turf/open/floor/mineral/plasma";
const URANIUM: &str = "/turf/open/floor/mineral/uranium";
const BANANIUM: &str = "/turf/open/floor/mineral/bananium";
const FIRE_MIN_TEMP: f64 = ss13_atmos::reactions::FIRE_MINIMUM_TEMPERATURE_TO_EXIST;
/// `TCMB`: `TURF_TEMPERATURE` floor of the flooded gas.
const TCMB: f64 = 2.7;
/// `SMALL_MATERIAL_AMOUNT * 5` of plasma, `* 0.05` moles.
const PLASMA_MOLES: f64 = 25.0;
/// `last_event + 15` (deciseconds).
const URANIUM_COOLDOWN: f64 = 1.5;
/// `sound_cooldown` of a squeak and of a honk.
const SQUEAK_COOLDOWN: f64 = 1.0;
const HONK_COOLDOWN: f64 = 2.0;
const BIKEHORN: &str = "sound/items/bikehorn.ogg";
/// `SFX_CLOWN_STEP`.
const CLOWN_STEPS: [&str; 2] = [
    "sound/effects/footstep/clownstep1.ogg",
    "sound/effects/footstep/clownstep2.ogg",
];

/// A uranium floor's `last_event`, a bananium floor's `sound_cooldown`: `Time` seconds.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct FloorCooldown(pub f64);

pub struct MineralFloorPlugin;

impl Plugin for MineralFloorPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // `combustible_flooder/attackby_react`, `welder_react`: before the tool acts.
        app.add_click_handler(ClickPhase::HeldOnTarget, 4497, |w, c| {
            c.held.is_some_and(|h| hot_item(w, c.client, h, c.target))
        });
        // `attackby` that nothing else took: never takes the click.
        app.add_click_handler(ClickPhase::HeldOnTarget, 4517, |w, c| {
            touched(w, c.target, true);
            false
        });
        app.add_click_handler(ClickPhase::EmptyHand, 3647, |w, c| {
            touched(w, c.target, true);
            false
        });
        app.add_systems(Update, entered.after(WorldSystems::Movement));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Plasma,
    Uranium,
    Bananium,
}

fn kind_of(world: &World, turf: Entity) -> Option<Kind> {
    let path = &world.get::<DmTurfBuild>(turf)?.path;
    if is_under(path, PLASMA) {
        Some(Kind::Plasma)
    } else if is_under(path, URANIUM) {
        Some(Kind::Uranium)
    } else if is_under(path, BANANIUM) {
        Some(Kind::Bananium)
    } else {
        None
    }
}

fn now(world: &World) -> f64 {
    world.resource::<Time>().elapsed_secs_f64()
}

/// `Entered` and `forceMove` of living mobs onto uranium and bananium floors.
fn entered(
    world: &mut World,
    mut moved: Local<MessageCursor<Moved>>,
    mut relocated: Local<MessageCursor<Relocated>>,
) {
    let mut arrivals: Vec<(Entity, TilePos)> = moved
        .read(world.resource::<Messages<Moved>>())
        .map(|m| (m.entity, m.to))
        .collect();
    arrivals.extend(
        relocated
            .read(world.resource::<Messages<Relocated>>())
            .map(|r| (r.entity, r.to)),
    );
    for (mob, to) in arrivals {
        if world.get::<Health>(mob).is_none() || world.get::<TilePos>(mob) != Some(&to) {
            continue;
        }
        if let Some(turf) = turf_at(world, to) {
            touched(world, turf, false);
        }
    }
}

/// `radiate()` of a uranium floor, `squeak()` (stepped on) or `honk()` (hit, touched) of a
/// bananium one.
fn touched(world: &mut World, turf: Entity, hit: bool) {
    match kind_of(world, turf) {
        Some(Kind::Uranium) => radiate(world, turf),
        Some(Kind::Bananium) => {
            let now = now(world);
            if world.get::<FloorCooldown>(turf).is_some_and(|c| now <= c.0) {
                return;
            }
            let Some(&pos) = world.get::<TilePos>(turf) else {
                return;
            };
            let (sound, cooldown) = if hit {
                (BIKEHORN, HONK_COOLDOWN)
            } else {
                let i = world.resource_mut::<CombatRng>().range(0, 1) as usize;
                (CLOWN_STEPS[i], SQUEAK_COOLDOWN)
            };
            world.entity_mut(turf).insert(FloorCooldown(now + cooldown));
            playsound(world, PlaySound::new(pos, sound, 50.0, true));
        }
        _ => {}
    }
}

/// `/turf/open/floor/mineral/uranium/proc/radiate`: this floor and, through `orange(1)`, every
/// connected uranium floor off its cooldown pulse once.
fn radiate(world: &mut World, turf: Entity) {
    let now = now(world);
    let ready = |world: &World, t: Entity| {
        kind_of(world, t) == Some(Kind::Uranium)
            && world
                .get::<FloorCooldown>(t)
                .is_none_or(|c| now > c.0 + URANIUM_COOLDOWN)
    };
    if !ready(&*world, turf) {
        return;
    }
    let mut pending = vec![turf];
    while let Some(t) = pending.pop() {
        world.entity_mut(t).insert(FloorCooldown(now));
        crate::radiation::radiation_pulse(
            world,
            t,
            1.0,
            crate::radiation::RAD_VERY_LIGHT_INSULATION,
            crate::radiation::URANIUM_IRRADIATION_CHANCE / 3.0,
            crate::radiation::URANIUM_RADIATION_MINIMUM_EXPOSURE_TIME,
        );
        let Some(&pos) = world.get::<TilePos>(t) else {
            continue;
        };
        for dx in -1..=1 {
            for dy in -1..=1 {
                let near = TilePos::new(pos.x + dx, pos.y + dy, pos.z);
                if let Some(n) = turf_at(world, near)
                    && n != t
                    && !pending.contains(&n)
                    && ready(&*world, n)
                {
                    pending.push(n);
                }
            }
        }
    }
}

/// `combustible_flooder/flood` of a plasma floor: the plasma on its tile at `temperature`, the
/// floor scraped away (`CHANGETURF_INHERIT_AIR | CHANGETURF_FORCEOP`).
fn flood(world: &mut World, turf: Entity, temperature: f64) {
    let Some(&pos) = world.get::<TilePos>(turf) else {
        return;
    };
    scrape_away(world, pos, true);
    if let Some(mut atmos) = world.get_resource_mut::<ss13_atmos::Atmos>() {
        let gas = format!("plasma={PLASMA_MOLES};TEMP={}", temperature.max(TCMB));
        if atmos.spawn_air(pos, &gas).is_err() {
            warn!("plasma floor gas {gas:?} does not parse");
        }
    }
}

/// `flame_react` (`fire_act`) and `hotspots_react` (`COMSIG_TURF_EXPOSE`) of a plasma floor.
/// True when `thing` was one and flooded.
pub fn fire_act(world: &mut World, thing: Entity, temperature: f64) -> bool {
    if temperature < FIRE_MIN_TEMP || kind_of(world, thing) != Some(Kind::Plasma) {
        return false;
    }
    flood(world, thing, temperature);
    true
}

/// `attackby_react`, `welder_react`: a held item at least as hot as a fire floods a plasma
/// floor.
fn hot_item(world: &mut World, client: Entity, held: Entity, turf: Entity) -> bool {
    if kind_of(world, turf) != Some(Kind::Plasma) {
        return false;
    }
    let temperature =
        f64::from(crate::medical::surgery::ToolInfo::read(world, Some(held)).temperature);
    if temperature < FIRE_MIN_TEMP {
        return false;
    }
    crate::tools::tell(world, client, Span::Danger, "Плазменный пол вспыхивает!");
    flood(world, turf, temperature);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mineral_kinds() {
        let mut world = World::new();
        let floor = |world: &mut World, path: &str| {
            world
                .spawn(DmTurfBuild {
                    path: path.into(),
                    ..default()
                })
                .id()
        };
        let plasma = floor(&mut world, "/turf/open/floor/mineral/plasma/tiled");
        let uranium = floor(&mut world, "/turf/open/floor/mineral/uranium");
        let banana = floor(&mut world, "/turf/open/floor/mineral/bananium/airless");
        let gold = floor(&mut world, "/turf/open/floor/mineral/gold");
        assert_eq!(kind_of(&world, plasma), Some(Kind::Plasma));
        assert_eq!(kind_of(&world, uranium), Some(Kind::Uranium));
        assert_eq!(kind_of(&world, banana), Some(Kind::Bananium));
        assert_eq!(kind_of(&world, gold), None);
        assert!(!fire_act(&mut world, plasma, FIRE_MIN_TEMP - 1.0));
        assert!(!fire_act(&mut world, gold, 5000.0));
    }
}
