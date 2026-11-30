//! Spawning basic mobs: [`spawn_mob`] (tg `new path(loc)`) and the round-start vermin of tg
//! `SSminor_mapping.trigger_migration` (`mice_roundstart`, 10): vermin on exposed station wires
//! whose air a mouse survives.

use bevy::prelude::*;
use ss13_atmos::{Atmos, GasId};
use ss13_mapload::{DmPower, HiddenUnderTile, MapSeed};
use ss13_shared::TilePos;
use ss13_world::SpatialIndex;

/// tg `mice_roundstart` default.
pub const MICE_ROUNDSTART: usize = 10;
/// `NPC_DEFAULT_MIN_TEMP`, `NPC_DEFAULT_MAX_TEMP`.
const NPC_MIN_TEMP: f64 = 250.0;
const NPC_MAX_TEMP: f64 = 350.0;
const CABLE_ROOT: &str = "/obj/structure/cable";
const MULTIZ_CABLE: &str = "/obj/structure/cable/multilayer/multiz";
const MOUSE: &str = "/mob/living/basic/mouse";
/// `SSminor_mapping.vermin_chances`.
const VERMIN_CHANCES: &[(&str, i64)] = &[
    (MOUSE, 72),
    ("/mob/living/basic/snail", 16),
    ("/mob/living/basic/stoat", 7),
    ("/mob/living/basic/stoat/kit", 3),
    ("/mob/living/basic/regal_rat/controlled", 2),
];
const SPIDER_INFESTATION: &str = "/datum/station_trait/spider_infestation";
const MAINT_SPIDER: &str = "/mob/living/basic/spider/maintenance";
const PROB_SPIDER_REPLACEMENT: f32 = 50.0;

/// A `path` basic mob on `pos`, initialized like a mapped one (`crate::mobs` attaches its
/// definition), replicated. `None` without its prototype.
pub fn spawn_mob(world: &mut World, path: &str, pos: TilePos) -> Option<Entity> {
    let mob = crate::construction::spawn_obj(world, path, pos)?;
    world.flush();
    Some(mob)
}

/// tg `find_exposed_wires`: tiles of station levels with a cable not under a floor tile and
/// nothing dense, in a seeded shuffle.
// shortcut: "plating" is a visible cable's tile (turf types are not kept on entities); a cable
// on a catwalk counts too.
pub fn exposed_wires(world: &mut World, seed: u64) -> Vec<TilePos> {
    let levels = crate::events::controller::station_levels(world);
    let mut q = world.query_filtered::<(&DmPower, &TilePos), Without<HiddenUnderTile>>();
    let mut tiles: Vec<TilePos> = q
        .iter(world)
        .filter(|(p, pos)| {
            levels.contains(&pos.z)
                && ss13_mapload::fidelity::is_under(&p.path, CABLE_ROOT)
                && !ss13_mapload::fidelity::is_under(&p.path, MULTIZ_CABLE)
        })
        .map(|(_, &pos)| pos)
        .collect();
    tiles.sort_by_key(|p| (p.z, p.y, p.x));
    tiles.dedup();
    let index = world.resource::<SpatialIndex>();
    tiles.retain(|&p| index.dense_on_tile(p).is_empty());
    let mut rng = ss13_mapload::spawner::Rng::new(seed ^ 0x6d69_6365);
    for i in (1..tiles.len()).rev() {
        let j = rng.range(0, i as i64) as usize;
        tiles.swap(i, j);
    }
    tiles
}

/// tg `valid_mouse_turf`: at least 5 moles of oxygen, between 250 and 350 K.
pub fn valid_mouse_turf(world: &World, pos: TilePos) -> bool {
    let Some(air) = world.get_resource::<Atmos>().and_then(|a| a.air(pos)) else {
        return false;
    };
    air.get(GasId::O2) >= 5.0 && air.temperature < NPC_MAX_TEMP && air.temperature > NPC_MIN_TEMP
}

/// tg `trigger_migration(CONFIG_GET(number/mice_roundstart))` at round start.
pub(super) fn roundstart_vermin(world: &mut World) {
    if world
        .get_resource::<ss13_mapload::MapLoadPlugin>()
        .is_none()
        || world.get_resource::<Atmos>().is_none()
    {
        return;
    }
    let seed = world.get_resource::<MapSeed>().map_or(0, |s| s.0);
    let spawned = trigger_migration(world, MICE_ROUNDSTART, seed);
    if spawned > 0 {
        info!("mobs: {spawned} mice on exposed wires");
    }
}

/// tg `SSminor_mapping.trigger_migration(to_spawn)`: up to `to_spawn` vermin (`vermin_chances`,
/// or half the time a maintenance spider under the spider infestation trait) on exposed wires
/// (shuffled from `seed`) whose air a mouse survives. Returns how many places were taken; a type
/// without its prototype takes its place empty, like tg's `to_spawn--` before `new`.
pub fn trigger_migration(world: &mut World, to_spawn: usize, seed: u64) -> usize {
    let spider = crate::station_traits::has(world, SPIDER_INFESTATION);
    let mut rng = ss13_mapload::spawner::Rng::new(seed ^ 0x7665_726d);
    let mut spawned = 0;
    for pos in exposed_wires(world, seed) {
        if spawned >= to_spawn {
            break;
        }
        if !valid_mouse_turf(world, pos) {
            continue;
        }
        spawned += 1;
        let path = if spider && rng.prob(PROB_SPIDER_REPLACEMENT) {
            MAINT_SPIDER
        } else {
            crate::events::controller::pick_weight(VERMIN_CHANCES, &mut rng).unwrap_or(MOUSE)
        };
        spawn_mob(world, path, pos);
    }
    spawned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vermin_follow_tg_weights() {
        let mut rng = ss13_mapload::spawner::Rng::new(7);
        let n = 10_000;
        let mice = (0..n)
            .filter(|_| {
                crate::events::controller::pick_weight(VERMIN_CHANCES, &mut rng) == Some(MOUSE)
            })
            .count();
        assert!((6_900..7_500).contains(&mice), "{mice}");
        assert_eq!(VERMIN_CHANCES.iter().map(|(_, w)| w).sum::<i64>(), 100);
    }
}
