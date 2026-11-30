//! Ore in random mineral walls at round start (server), after tg
//! `/turf/closed/mineral/random` (`Initialize`, `randomize_ore`, `spawn_ore`), `spread_vein`,
//! `change_ore` and `calculate_rock_edges` (`code/game/turfs/closed/minerals.dm`).
//!
//! - Every random rock rolls `prob(mineral_chance)` on its type's `mineral_chances()` table
//!   (`ss13_mapload::mining::mineral_chances`; the base table has bananium on April Fools). The
//!   exposure-based ones (lavaland's volcanic rock, the snow) roll after the others, by their
//!   distance to open air (`open_turf_distance`, a breadth-first fill from the open turfs of
//!   the mining level, -1 elsewhere): each ore's weight is scaled by
//!   `1 / (1 + |vein_distance - distance|)`, the weights are made whole by the smallest factor
//!   that keeps them over zero (at most `ORE_CHANCE_PRECISION`), and the chance is
//!   `mineral_chance` times the scaled sum over the plain one.
//! - The roll is an ore (`change_ore`: 1-5 of it, its `scan_state`), a gibtonite wall of the
//!   table's kind, or (`labormineral`) a wall that drops a gulag boulder (`rock_boulder` scan).
//!   An ore spreads a vein with its `spread_chance`: a cluster (rocks within the vein size,
//!   likelier near the middle), a scatter (`rand(min², max²)` rocks around, one ore each), a
//!   plain vein (two lines through the rock to the far ends, with side branches) or branches
//!   (3-5 lines out). Veins pass into other kinds of rock half as often and never into rocks
//!   with ore or gibtonite.
//! - A snowy rock that gets ore turns ice-blue (BandaStation's `ROCK_COLOR_ICE`); an icy gulag
//!   rock takes the `icerock_wall` sprites.
// Cost: once per map load, over the mineral walls (a mining level has tens of thousands); veins
// look at most a few dozen tiles around their rock.

use std::collections::HashMap;

use bevy::prelude::*;
use ss13_mapload::mining::{
    BANANIUM, BANANIUM_APRIL_WEIGHT, GULAG_BOULDER, mineral_chances, uses_base_table,
};
use ss13_mapload::smooth::DmSmooth;
use ss13_mapload::spawner::Rng;
use ss13_mapload::{DmMineral, DmOre, DmTurfBuild, MapSeed};
use ss13_shared::{Appearance, Dir, TilePos};

use super::rocks::{GibStage, Gibtonite};
use crate::construction::{baseturfs_of, change_turf};
use crate::obj_damage::is_under;

/// `DEFAULT_BORDER_DISTANCE`.
const NO_DISTANCE: i32 = -1;
/// `ORE_CHANCE_PRECISION`.
const PRECISION: f64 = 5.0;
const SNOW_ROCK: &str = "/turf/closed/mineral/random/snow";
const LABOR_ICE: &str = "/turf/closed/mineral/random/labormineral/ice";
/// BandaStation `ROCK_COLOR_ICE` (`aesthetics/walls/code/rocks.dm`).
const ROCK_COLOR_ICE: [u8; 4] = [0xcd, 0xe2, 0xe4, 0xff];
const ICEROCK_DMI: &str = "icons/turf/walls/icerock_wall.dmi";

/// A wall that drops a boulder when drilled (`spawned_boulder`).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct WallBoulder(pub String);

/// The mineral walls of the world by tile, kept current as rolls turn some into gibtonite.
struct Rocks(HashMap<TilePos, Entity>);

impl Rocks {
    fn in_range(&self, center: TilePos, radius: i32) -> Vec<(TilePos, Entity)> {
        let mut out = Vec::new();
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let pos = offset(center, dx, dy);
                if let Some(&e) = self.0.get(&pos) {
                    out.push((pos, e));
                }
            }
        }
        out
    }
}

fn offset(pos: TilePos, dx: i32, dy: i32) -> TilePos {
    TilePos::new(pos.x + dx, pos.y + dy, pos.z)
}

/// BYOND `get_dist`.
fn dist(a: TilePos, b: TilePos) -> i32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

fn pick<T: Copy>(rng: &mut Rng, items: &[T]) -> Option<T> {
    if items.is_empty() {
        return None;
    }
    Some(items[rng.range(0, items.len() as i64 - 1) as usize])
}

/// `pick_weight` over positive weights.
fn pick_weight<'a>(rng: &mut Rng, table: &[(&'a str, f64)]) -> Option<&'a str> {
    let total: f64 = table.iter().map(|(_, w)| w.max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let mut roll = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * total;
    for &(item, w) in table {
        if w <= 0.0 {
            continue;
        }
        if roll < w {
            return Some(item);
        }
        roll -= w;
    }
    table.iter().rev().find(|(_, w)| *w > 0.0).map(|(i, _)| *i)
}

fn ore_def(world: &World, path: &str) -> Option<DmOre> {
    world
        .get_resource::<ss13_proto::Prototypes>()?
        .get(path)?
        .get::<DmOre>()
        .cloned()
}

fn rock_path(world: &World, rock: Entity) -> String {
    world
        .get::<DmTurfBuild>(rock)
        .map(|t| t.path.clone())
        .unwrap_or_default()
}

fn base_icon(world: &World, rock: Entity) -> String {
    world
        .get::<DmSmooth>(rock)
        .map(|s| s.base_icon_state.clone())
        .unwrap_or_default()
}

/// `rock.mineral_type || istype(rock, /turf/closed/mineral/gibtonite)`.
fn taken(world: &World, rock: Entity) -> bool {
    world
        .get::<DmMineral>(rock)
        .is_none_or(|m| !m.mineral_type.is_empty() || m.gibtonite)
}

fn has_ore(world: &World, rock: Entity) -> bool {
    world
        .get::<DmMineral>(rock)
        .is_none_or(|m| !m.mineral_type.is_empty())
}

/// `/turf/closed/mineral/random/Initialize` and `SSore_generation`'s `randomize_ore` of every
/// random rock loaded in this pass; gibtonite walls get their `det_time`.
pub(super) fn roll_random_ores(world: &mut World) {
    let seed = world.get_resource::<MapSeed>().map_or(0, |s| s.0);
    let mut rng = Rng::new(seed ^ 0x6d69_6e65);
    let mut mapped =
        world.query_filtered::<(Entity, &DmMineral, &TilePos), With<ss13_world::Mapped>>();
    let mut rolls: Vec<(TilePos, Entity, DmMineral)> = mapped
        .iter(world)
        .map(|(e, m, p)| (*p, e, m.clone()))
        .collect();
    if rolls.is_empty() {
        return;
    }
    rolls.sort_unstable_by_key(|(p, ..)| (p.z, p.y, p.x));
    let mut all = world.query::<(Entity, &TilePos, &DmMineral)>();
    let mut rocks = Rocks(all.iter(world).map(|(e, p, _)| (*p, e)).collect());
    for (_, rock, mineral) in &rolls {
        if mineral.gibtonite && world.get::<Gibtonite>(*rock).is_none() {
            arm_gibtonite(world, &mut rng, *rock);
        }
    }
    let april =
        crate::events::holidays::check_holidays(world, crate::events::holidays::APRIL_FOOLS);
    let (exposed, plain): (Vec<_>, Vec<_>) = rolls
        .into_iter()
        .filter(|(_, _, m)| m.mineral_chance > 0.0)
        .partition(|(_, _, m)| m.exposure_based);
    let mut rolled = 0;
    for (pos, rock, mineral) in plain {
        let path = rock_path(world, rock);
        let table = table_of(&path, april);
        if rng.prob(mineral.mineral_chance)
            && let Some(ore) = pick_weight(&mut rng, &table)
        {
            spawn_ore(world, &mut rng, &mut rocks, pos, ore);
            rolled += 1;
        }
    }
    if !exposed.is_empty() {
        let distances = rock_edges(world, &rocks);
        let mut cache: HashMap<(String, i32), (Vec<(&'static str, f64)>, f64)> = HashMap::new();
        for (pos, rock, mineral) in exposed {
            let path = rock_path(world, rock);
            let distance = distances.get(&pos).copied().unwrap_or(NO_DISTANCE);
            let (table, chance) = cache
                .entry((path.clone(), distance))
                .or_insert_with(|| {
                    depth_table(
                        &*world,
                        &table_of(&path, april),
                        mineral.mineral_chance,
                        distance,
                    )
                })
                .clone();
            if rng.prob(chance as f32)
                && let Some(ore) = pick_weight(&mut rng, &table)
            {
                spawn_ore(world, &mut rng, &mut rocks, pos, ore);
                rolled += 1;
            }
        }
    }
    if rolled > 0 {
        info!("mining: {rolled} random rocks got ore");
    }
}

/// `mineral_chances()` of a rock type as weights.
fn table_of(path: &str, april: bool) -> Vec<(&'static str, f64)> {
    let mut table: Vec<(&'static str, f64)> = mineral_chances(path)
        .iter()
        .map(|&(p, w)| (p, f64::from(w)))
        .collect();
    if april && uses_base_table(path) {
        table.insert(0, (BANANIUM, f64::from(BANANIUM_APRIL_WEIGHT)));
    }
    table
}

/// `randomize_ore`'s weights and chance at `distance` from open air.
fn depth_table(
    world: &World,
    table: &[(&'static str, f64)],
    mineral_chance: f32,
    distance: i32,
) -> (Vec<(&'static str, f64)>, f64) {
    let mut out = table.to_vec();
    let (mut total, mut base, mut lowest) = (0.0, 0.0, 1.0_f64);
    for entry in out.iter_mut() {
        if entry.1 <= 0.0 {
            continue;
        }
        base += entry.1;
        let Some(ore) =
            ore_def(world, entry.0).filter(|_| entry.0.starts_with("/obj/item/stack/ore"))
        else {
            total += entry.1;
            continue;
        };
        let factor = 1.0 / (1.0 + f64::from((ore.vein_distance - distance).abs()));
        lowest = (1.0 / (entry.1 * factor)).ceil().min(PRECISION).max(lowest);
        entry.1 *= factor;
        total += entry.1;
    }
    for entry in out.iter_mut() {
        entry.1 = (entry.1 * lowest).floor();
    }
    let chance = if base > 0.0 {
        f64::from(mineral_chance) * total / base
    } else {
        0.0
    };
    (out, chance)
}

/// `calculate_rock_edges`: on the mining level, every mineral wall's distance to the nearest
/// open turf (1 next to one), filled breadth-first through the walls.
fn rock_edges(world: &mut World, rocks: &Rocks) -> HashMap<TilePos, i32> {
    let mut out = HashMap::new();
    let Some(z) = ss13_mapload::mining_z(world) else {
        return out;
    };
    let mut open = world.query::<(&TilePos, &DmTurfBuild)>();
    let open: Vec<TilePos> = open
        .iter(world)
        .filter(|(p, t)| p.z == z && is_under(&t.path, "/turf/open"))
        .map(|(p, _)| *p)
        .collect();
    let mut queue = std::collections::VecDeque::new();
    for pos in open {
        for dir in Dir::CARDINALS {
            let (dx, dy) = dir.offset();
            let next = offset(pos, dx, dy);
            if rocks.0.contains_key(&next) && !out.contains_key(&next) {
                out.insert(next, 1);
                queue.push_back(next);
            }
        }
    }
    while let Some(pos) = queue.pop_front() {
        let d = out[&pos];
        for dir in Dir::CARDINALS {
            let (dx, dy) = dir.offset();
            let next = offset(pos, dx, dy);
            if rocks.0.contains_key(&next) && !out.contains_key(&next) {
                out.insert(next, d + 1);
                queue.push_back(next);
            }
        }
    }
    out
}

fn arm_gibtonite(world: &mut World, rng: &mut Rng, rock: Entity) {
    let det_time = rng.range(8, 10) as i32;
    world.entity_mut(rock).insert(Gibtonite {
        stage: GibStage::Unstruck,
        det_time,
        next_pulse: 0.0,
    });
}

/// `spawn_ore`: a gibtonite wall, or the ore and maybe its vein.
fn spawn_ore(world: &mut World, rng: &mut Rng, rocks: &mut Rocks, pos: TilePos, ore: &str) {
    let Some(&rock) = rocks.0.get(&pos) else {
        return;
    };
    if is_under(ore, "/turf") {
        let base = baseturfs_of(world, rock);
        if let Some(turf) = change_turf(world, pos, ore, base, false) {
            rocks.0.insert(pos, turf);
            if world.get::<DmMineral>(turf).is_some() {
                arm_gibtonite(world, rng, turf);
            }
        }
        return;
    }
    change_ore(world, rng, rock, ore, true);
    if let Some(def) = ore_def(world, ore)
        && rng.prob(def.spread_chance)
    {
        spread_vein(world, rng, rocks, pos, ore, &def);
    }
}

/// `change_ore`: the wall now holds `ore` (1-5 of it when `random`).
pub fn change_ore(world: &mut World, rng: &mut Rng, rock: Entity, ore: &str, random: bool) {
    // `gibtonite/change_ore`: nothing.
    if world.get::<DmMineral>(rock).is_some_and(|m| m.gibtonite) {
        return;
    }
    if is_under(ore, "/obj/item/boulder") {
        if let Some(mut m) = world.get_mut::<DmMineral>(rock) {
            m.scan_state = "rock_boulder".to_owned();
        }
        world
            .entity_mut(rock)
            .insert(WallBoulder(GULAG_BOULDER.to_owned()));
        return;
    }
    let amount = random.then(|| rng.range(1, 5) as u32);
    if !is_under(ore, "/obj/item/stack/ore") {
        return;
    }
    let scan_state = ore_def(world, ore)
        .map(|o| o.scan_state)
        .unwrap_or_default();
    let Some(mut m) = world.get_mut::<DmMineral>(rock) else {
        return;
    };
    if let Some(amount) = amount {
        m.mineral_amt = amount;
    }
    m.scan_state = scan_state;
    m.mineral_type = ore.to_owned();
    let path = rock_path(world, rock);
    if is_under(&path, SNOW_ROCK)
        && let Some(mut look) = world.get_mut::<Appearance>(rock)
    {
        look.color = Some(ROCK_COLOR_ICE);
    }
    if is_under(&path, LABOR_ICE)
        && let Some(mut smooth) = world.get_mut::<DmSmooth>(rock)
    {
        smooth.icon = ICEROCK_DMI.to_owned();
        smooth.base_icon_state = "icerock_wall".to_owned();
        if let Some(&pos) = world.get::<TilePos>(rock)
            && world.contains_resource::<ss13_mapload::IconIndex>()
        {
            ss13_mapload::smooth::resmooth_around(world, pos);
        }
    }
}

fn set_amount(world: &mut World, rock: Entity, amount: u32) {
    if let Some(mut m) = world.get_mut::<DmMineral>(rock) {
        m.mineral_amt = amount;
    }
}

/// `spread_vein` of `ore` from the rock on `src`.
fn spread_vein(
    world: &mut World,
    rng: &mut Rng,
    rocks: &mut Rocks,
    src: TilePos,
    ore: &str,
    def: &DmOre,
) {
    let Some(&src_rock) = rocks.0.get(&src) else {
        return;
    };
    // `ore_sizes`: larger veins are rarer.
    let (min, max) = (def.min_vein_size, def.max_vein_size.max(def.min_vein_size));
    let sizes: Vec<(i32, f64)> = (min..=max).map(|i| (i, f64::from(max - i + 1))).collect();
    let total: f64 = sizes.iter().map(|(_, w)| w).sum();
    let mut roll = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64 * total;
    let mut size = max;
    for &(i, w) in &sizes {
        if roll < w {
            size = i;
            break;
        }
        roll -= w;
    }
    let base = base_icon(world, src_rock);
    // The rocks a vein may take: other kinds of rock half the time.
    let candidates = |world: &World, rng: &mut Rng| -> Vec<(TilePos, Entity)> {
        rocks
            .in_range(src, size)
            .into_iter()
            .filter(|&(_, rock)| base_icon(world, rock) == base || !rng.prob(50.0))
            .filter(|&(_, rock)| !taken(world, rock))
            .collect()
    };
    match def.vein_type.as_str() {
        "cluster" => {
            for (pos, rock) in rocks.in_range(src, size) {
                if taken(world, rock) {
                    continue;
                }
                let spread = if base_icon(world, rock) == base {
                    100.0
                } else {
                    50.0
                };
                let (dx, dy) = (f64::from(src.x - pos.x), f64::from(src.y - pos.y));
                let falloff = (1.0 - (dx * dx + dy * dy).sqrt() / f64::from(size.max(1)))
                    .max(0.0)
                    .sqrt();
                if pos == src || rng.prob((spread * falloff) as f32) {
                    change_ore(world, rng, rock, ore, true);
                }
            }
        }
        "scatter" => {
            let mut pool = candidates(&*world, rng);
            let count = rng.range(i64::from(min * min), i64::from(max * max));
            for _ in 0..count {
                if pool.is_empty() {
                    break;
                }
                let i = rng.range(0, pool.len() as i64 - 1) as usize;
                let (_, rock) = pool.swap_remove(i);
                change_ore(world, rng, rock, ore, false);
                set_amount(world, rock, 1);
            }
        }
        "plain" => {
            let pool = candidates(&*world, rng);
            let Some((first_end, _)) = pick(rng, &pool) else {
                return;
            };
            let first_dist = dist(src, first_end).max(1);
            let second_dist = size - first_dist;
            // DM `round(x, 1)`.
            let far = |a: i32, b: i32| {
                let step = f64::from(b - a) / f64::from(first_dist) * f64::from(second_dist);
                a - (step + 0.5).floor() as i32
            };
            let located = TilePos::new(far(src.x, first_end.x), far(src.y, first_end.y), src.z);
            let second_end = if crate::construction::turf_at(world, located).is_some() {
                located
            } else {
                src
            };
            let ends: Vec<TilePos> = rocks
                .in_range(second_end, 1)
                .into_iter()
                .filter(|&(_, rock)| !has_ore(world, rock))
                .map(|(p, _)| p)
                .collect();
            let Some(second_end) = pick(rng, &ends) else {
                return;
            };
            let line: Vec<TilePos> = crate::radiation::get_line(first_end, src)
                .into_iter()
                .chain(crate::radiation::get_line(second_end, src))
                .collect();
            for pos in line {
                let Some(&rock) = rocks.0.get(&pos) else {
                    continue;
                };
                change_ore(world, rng, rock, ore, true);
                if pos == src || rng.prob(100.0 / dist(src, pos).max(1) as f32) {
                    let dir = Dir::CARDINALS[rng.range(0, 3) as usize];
                    let (dx, dy) = dir.offset();
                    if let Some(&side) = rocks.0.get(&offset(pos, dx, dy))
                        && !has_ore(world, side)
                    {
                        change_ore(world, rng, side, ore, true);
                    }
                }
            }
        }
        "branch" => {
            for _ in 0..rng.range(3, 5) {
                let pool = candidates(&*world, rng);
                let Some((end, _)) = pick(rng, &pool) else {
                    continue;
                };
                for pos in crate::radiation::get_line(src, end) {
                    if let Some(&rock) = rocks.0.get(&pos)
                        && !has_ore(world, rock)
                    {
                        change_ore(world, rng, rock, ore, true);
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gibtonite_keeps_its_weight_and_the_full_chance() {
        let world = World::new();
        let table = [("/turf/closed/mineral/gibtonite", 2.0)];
        // Gibtonite is not an ore: no depth factor.
        let (out, chance) = depth_table(&world, &table, 7.0, 3);
        assert_eq!(out, vec![("/turf/closed/mineral/gibtonite", 2.0)]);
        assert_eq!(chance, 7.0);
    }

    #[test]
    fn a_scatter_vein_puts_single_ores_around() {
        let mut world = World::new();
        let center = TilePos::new(3, 3, 1);
        let mut rocks = Rocks(HashMap::new());
        for y in 1..=5 {
            for x in 1..=5 {
                let pos = TilePos::new(x, y, 1);
                let e = world.spawn((pos, DmMineral::default())).id();
                rocks.0.insert(pos, e);
            }
        }
        let def = DmOre {
            vein_type: "scatter".into(),
            min_vein_size: 2,
            max_vein_size: 2,
            ..default()
        };
        let ore = "/obj/item/stack/ore/silver";
        let mut rng = Rng::new(7);
        let src = rocks.0[&center];
        change_ore(&mut world, &mut rng, src, ore, true);
        spread_vein(&mut world, &mut rng, &mut rocks, center, ore, &def);
        let with_ore: Vec<u32> = rocks
            .0
            .values()
            .filter_map(|&e| world.get::<DmMineral>(e))
            .filter(|m| m.mineral_type == ore)
            .map(|m| m.mineral_amt)
            .collect();
        // `rand(2², 2²)` more rocks, one ore each, besides the source's 1-5.
        assert_eq!(with_ore.len(), 5);
        assert!(with_ore.iter().filter(|&&n| n == 1).count() >= 4);
    }

    #[test]
    fn ranges_and_distances_are_byond_ones() {
        let a = TilePos::new(5, 5, 1);
        assert_eq!(dist(a, TilePos::new(7, 4, 1)), 2);
        let rocks = Rocks(
            [
                (a, Entity::PLACEHOLDER),
                (TilePos::new(6, 6, 1), Entity::PLACEHOLDER),
            ]
            .into_iter()
            .collect(),
        );
        assert_eq!(rocks.in_range(a, 1).len(), 2);
        assert_eq!(rocks.in_range(TilePos::new(8, 8, 1), 1).len(), 0);
    }
}
