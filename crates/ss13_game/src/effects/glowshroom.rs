//! Glowshrooms (server), after tg `/obj/structure/glowshroom`
//! (`code/game/objects/effects/glowshroom.dm`): mushrooms on a floor or a wall that light
//! their tile from their seed's glow gene (shadowshrooms darken it), decay and spread.
//!
//! - A glowshroom holds its [`Seed`] (the plant analyzer reads it): the type's own seed when
//!   mapped, the planted cluster's seed, or a copy of its parent's. Max integrity is
//!   `60 + 0.4 * endurance`; the light is the seed's `glow_range`/`glow_power`/`glow_color`.
//! - `calc_dir`: it takes a random free side among the dense cardinal turfs and the floor (a
//!   side another glowshroom on the tile already took is not free); on a wall it is shifted
//!   32 px onto it with a random `<state>1-3` sprite.
//! - Every 2 s (`SSobj`): once its 20-30 s cooldown is over it spreads, then it decays by
//!   `rand(1, 2) * 2`: that much damage and a tenth of it off the seed's endurance, gone at
//!   the minimum endurance. `single` (every mapped one) neither spreads nor decays.
//! - `Spread`: from a tile sharing air, up to `yield` children of the same type with a copy of
//!   the seed and the next generation, each with
//!   `100 * e^-((10 + 0.2 * glowshrooms) / potency * (generation - 1))` %, onto a visible
//!   floor within 2 tiles sharing air (75 % any, else one with no glowshroom within 1 tile,
//!   three picks), at most one per tile plus one per dense cardinal turf.
//! - A glowshroom cluster used in hand plants its glowshroom on the user's tile ([`plant`]).
//! - Hot air over 300 K burns it 5 a time ([`crate::atmos_exposure`]); plant-b-gone kills it
//!   (`crate::janitor`); burn hits sound like a welder.
//! - Acid (a xeno's, `crate::antag::xeno::abilities`) melts it at once into a molten object.
//
// Cost: one pass over the live glowshrooms every 2 s; a spread looks at 24 tiles.

use bevy::prelude::*;
use ss13_atmos::Atmos;
use ss13_mapload::{DmItem, DmObj};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Dir, Facing, Optics, TilePos};
use ss13_world::{Density, SpatialIndex};

use crate::botany::{Botany, Seed};
use crate::combat::CombatRng;
use crate::obj_damage::{Integrity, is_under};

pub const GLOWSHROOM: &str = "/obj/structure/glowshroom";
const SINGLE: &str = "/obj/structure/glowshroom/single";
const EXTREME: &str = "/obj/structure/glowshroom/extreme";
const MEDIUM: &str = "/obj/structure/glowshroom/medium";
/// The grown cluster and its `effect_path` by type, subtypes first.
const CLUSTERS: [(&str, &str); 3] = [
    (
        "/obj/item/food/grown/mushroom/glowshroom/glowcap",
        "/obj/structure/glowshroom/glowcap",
    ),
    (
        "/obj/item/food/grown/mushroom/glowshroom/shadowshroom",
        "/obj/structure/glowshroom/shadowshroom",
    ),
    ("/obj/item/food/grown/mushroom/glowshroom", GLOWSHROOM),
];
/// `myseed` by type, subtypes first.
const SEEDS: [(&str, &str); 4] = [
    (
        "/obj/structure/glowshroom/glowcap",
        "/obj/item/seeds/glowshroom/glowcap",
    ),
    (
        "/obj/structure/glowshroom/shadowshroom",
        "/obj/item/seeds/glowshroom/shadowshroom",
    ),
    (
        "/obj/structure/glowshroom/brownshroom",
        "/obj/item/seeds/reishi",
    ),
    (GLOWSHROOM, "/obj/item/seeds/glowshroom"),
];
/// `GLOWSHROOM_BASE_INTEGRITY`.
const BASE_INTEGRITY: f32 = 60.0;
/// `GLOWSHROOM_SPREAD_BASE_DIMINISH_FACTOR`, `GLOWSHROOM_SPREAD_DIMINISH_FACTOR_PER_GLOWSHROOM`.
const SPREAD_BASE_DIMINISH: f32 = 10.0;
const SPREAD_DIMINISH_PER_GLOWSHROOM: f32 = 0.2;
/// `spread_into_adjacent_chance`.
const SPREAD_INTO_ADJACENT_CHANCE: f32 = 75.0;
/// `min_delay_spread`, `max_delay_spread`, deciseconds.
const SPREAD_DELAY_DS: (u32, u32) = (200, 300);
/// `idle_decay_min`, `idle_decay_max`, `endurance_decay_rate`.
const IDLE_DECAY: (u32, u32) = (1, 2);
const ENDURANCE_DECAY_RATE: f32 = 0.1;
/// `SSobj` wait, seconds: `seconds_per_tick` of `process`.
const PROCESS_SECS: f64 = 2.0;
const WALL_SHIFT: i16 = 32;
/// `visible_message` range.
const MESSAGE_RANGE: u32 = 7;
const MOLTEN_OBJECT: &str = "/obj/effect/decal/cleanable/molten_object";
const CLOSED_TURF: &str = "/turf/closed";
const FLOOR_TURF: &str = "/turf/open/floor";
/// `blacklisted_glowshroom_turfs`.
const BLACKLISTED_TURFS: [&str; 2] = ["/turf/open/lava", "/turf/open/water"];

/// A live glowshroom; its seed is the entity's [`Seed`].
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Glowshroom {
    pub generation: u32,
    /// On the floor, not on a wall.
    pub floor: bool,
    /// `spread_cooldown`: game time of the next spread.
    pub next_spread: f64,
}

/// A glowshroom spawned without [`spawn_glowshroom`] (the map), initialized next tick.
#[derive(Component)]
struct Uninitialized;

pub(super) fn build(app: &mut App) {
    app.add_observer(mark_new).add_systems(
        Update,
        (
            init_mapped.run_if(any_with_component::<Uninitialized>),
            process_glowshrooms.run_if(any_with_component::<Glowshroom>),
        )
            .chain(),
    );
}

pub fn is_glowshroom(world: &World, e: Entity) -> bool {
    world
        .get::<DmObj>(e)
        .is_some_and(|o| is_under(&o.path, GLOWSHROOM))
}

fn mark_new(add: On<Add<DmObj>>, objs: Query<&DmObj>, mut commands: Commands) {
    if objs
        .get(add.entity)
        .is_ok_and(|o| is_under(&o.path, GLOWSHROOM))
    {
        commands.entity(add.entity).try_insert(Uninitialized);
    }
}

fn init_mapped(world: &mut World) {
    let new: Vec<Entity> = world
        .query_filtered::<Entity, With<Uninitialized>>()
        .iter(world)
        .collect();
    for e in new {
        world.entity_mut(e).remove::<Uninitialized>();
        if world.get::<Glowshroom>(e).is_none() {
            initialize(world, e, None, 1);
        }
    }
}

/// `new path(pos, seed)` with `generation`: `None` without its prototype.
pub fn spawn_glowshroom(
    world: &mut World,
    path: &str,
    pos: TilePos,
    seed: Option<Seed>,
    generation: u32,
) -> Option<Entity> {
    let e = crate::construction::spawn_obj(world, path, pos)?;
    initialize(world, e, seed, generation);
    Some(e)
}

/// `myseed` of the glowshroom type `path`.
fn default_seed(path: &str) -> &'static str {
    SEEDS
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(SEEDS[3].1, |&(_, seed)| seed)
}

/// `/obj/structure/glowshroom/Initialize(mapload, newseed)`.
fn initialize(world: &mut World, e: Entity, seed: Option<Seed>, generation: u32) {
    let Some(path) = world.get::<DmObj>(e).map(|o| o.path.clone()) else {
        return;
    };
    let Some(&pos) = world.get::<TilePos>(e) else {
        return;
    };
    let plants = world.get_resource::<Botany>().map(|b| b.0.clone());
    let seed = seed.or_else(|| {
        let plants = plants.as_ref()?;
        Some(Seed::new(plants.seed_def(default_seed(&path))?, plants))
    });
    let Some(mut seed) = seed else {
        return;
    };
    // `modify_max_integrity`: from full integrity, so `round(new_max)`.
    let max = BASE_INTEGRITY + (100.0 - BASE_INTEGRITY) / 100.0 * seed.endurance;
    if let Some(mut obj) = world.get_mut::<DmObj>(e) {
        obj.max_integrity = max;
    }
    world.entity_mut(e).insert(Integrity {
        current: max.floor().max(1.0),
        broken: false,
    });
    if let Some(light) = crate::botany::produce::seed_glow(&seed, plants.as_deref()) {
        match world.get_mut::<Optics>(e) {
            Some(mut optics) => optics.light = Some(light),
            None => {
                world.entity_mut(e).insert(Optics {
                    light: Some(light),
                    ..default()
                });
            }
        }
    }
    let (dir, floor) =
        world.resource_scope(|world, mut rng: Mut<CombatRng>| calc_dir(world, e, pos, &mut rng));
    let base = world
        .get::<ss13_mapload::DmAtom>(e)
        .map(|a| a.icon_state.clone())
        .unwrap_or_default();
    if floor {
        crate::obj_damage::set_icon_state(world, e, &base);
    } else {
        let (dx, dy) = dir.offset();
        if let Some(mut look) = world.get_mut::<Appearance>(e) {
            look.pixel_offset = [dx as i16 * WALL_SHIFT, dy as i16 * WALL_SHIFT];
        }
        let variant = world.resource_mut::<CombatRng>().range(1, 3);
        crate::obj_damage::set_icon_state(world, e, &format!("{base}{variant}"));
    }
    // The `extreme` and `medium` stats come after the base `Initialize` (integrity and light
    // keep the seed's). tg checks the generation before the parent sets it, so every child got
    // them again; only the first generation does here.
    if generation == 1 {
        let stats = if is_under(&path, EXTREME) {
            Some((100.0, 100.0, 10.0))
        } else if is_under(&path, MEDIUM) {
            Some((50.0, 50.0, 5.0))
        } else {
            None
        };
        if let Some((potency, endurance, yield_)) = stats {
            seed.potency = potency;
            seed.endurance = endurance;
            seed.yield_ = yield_;
        }
    }
    let delay = world
        .resource_mut::<CombatRng>()
        .range(SPREAD_DELAY_DS.0, SPREAD_DELAY_DS.1);
    let next_spread = crate::tools::now(world) + f64::from(delay) / 10.0;
    world.entity_mut(e).insert((
        Facing(dir),
        seed,
        Glowshroom {
            generation,
            floor,
            next_spread,
        },
    ));
}

/// DM dir bits of the cardinals.
fn dir_bit(dir: Dir) -> u8 {
    match dir {
        Dir::North => 1,
        Dir::South => 2,
        Dir::East => 4,
        Dir::West => 8,
        _ => 0,
    }
}

const FLOOR_BIT: u8 = 16;

/// The free sides of `calc_dir`: the floor and every dense cardinal side, minus those the
/// other glowshrooms on the tile took (`taken`: their dir bits, [`FLOOR_BIT`] for the floor).
fn free_sides(dense: u8, taken: u8) -> u8 {
    (FLOOR_BIT | dense) & !taken
}

/// tg `calc_dir`: the side and whether it is the floor.
fn calc_dir(world: &World, me: Entity, pos: TilePos, rng: &mut CombatRng) -> (Dir, bool) {
    let dense = Dir::CARDINALS
        .into_iter()
        .filter(|&d| dense_turf(world, pos.step(d)))
        .fold(0, |bits, d| bits | dir_bit(d));
    let taken = shrooms_on(world, pos)
        .into_iter()
        .filter(|&e| e != me)
        .filter_map(|e| world.get::<Glowshroom>(e).map(|g| (e, g.floor)))
        .fold(0, |bits, (e, floor)| {
            bits | if floor {
                FLOOR_BIT
            } else {
                world.get::<Facing>(e).map_or(0, |f| dir_bit(f.0))
            }
        });
    let free = free_sides(dense, taken);
    let sides: Vec<u8> = [1, 2, 4, 8, FLOOR_BIT]
        .into_iter()
        .filter(|b| free & b != 0)
        .collect();
    if sides.is_empty() {
        return (Dir::North, true);
    }
    let bit = sides[rng.range(0, sides.len() as u32 - 1) as usize];
    match Dir::CARDINALS.into_iter().find(|&d| dir_bit(d) == bit) {
        Some(dir) => (dir, false),
        None => (Dir::North, true),
    }
}

fn dense_turf(world: &World, pos: TilePos) -> bool {
    crate::construction::turf_at(world, pos).is_some_and(|t| world.get::<Density>(t).is_some())
}

fn turf_path(world: &World, pos: TilePos) -> Option<String> {
    let turf = crate::construction::turf_at(world, pos)?;
    crate::construction::path_of(world, turf)
}

fn shrooms_on(world: &World, pos: TilePos) -> Vec<Entity> {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .filter(|&e| world.get::<Glowshroom>(e).is_some())
        .collect()
}

/// `TURF_SHARES`: some neighbour shares its air.
fn shares_air(world: &World, pos: TilePos) -> bool {
    world
        .get_resource::<Atmos>()
        .is_some_and(|a| !a.adjacent_turfs(pos, false).is_empty())
}

/// `chance_generation` of `Spread`, percent.
pub fn spread_chance(potency: f32, glowshrooms: u32, generation: u32) -> f32 {
    if generation <= 1 {
        return 100.0;
    }
    if potency <= 0.0 {
        return 0.0;
    }
    let diminish = SPREAD_BASE_DIMINISH + SPREAD_DIMINISH_PER_GLOWSHROOM * glowshrooms as f32;
    100.0 * (-(diminish / potency * (generation - 1) as f32)).exp()
}

/// `process(seconds_per_tick)` of every glowshroom but the `single` ones, every 2 s.
fn process_glowshrooms(world: &mut World, mut last: Local<Option<f64>>) {
    let now = crate::tools::now(world);
    let Some(at) = *last else {
        *last = Some(now);
        return;
    };
    if now - at < PROCESS_SECS {
        return;
    }
    *last = Some(at + PROCESS_SECS);
    let all: Vec<(Entity, String)> = world
        .query_filtered::<(Entity, &DmObj), With<Glowshroom>>()
        .iter(world)
        .map(|(e, o)| (e, o.path.clone()))
        .collect();
    // `GLOB.glowshrooms`, kept up to date as children sprout.
    let mut total = all.len() as u32;
    for (e, path) in all {
        if is_under(&path, SINGLE) || world.get_entity(e).is_err() {
            continue;
        }
        let due = world
            .get::<Glowshroom>(e)
            .is_some_and(|g| now >= g.next_spread);
        if due {
            let delay = world
                .resource_mut::<CombatRng>()
                .range(SPREAD_DELAY_DS.0, SPREAD_DELAY_DS.1);
            if let Some(mut g) = world.get_mut::<Glowshroom>(e) {
                g.next_spread = now + f64::from(delay) / 10.0;
            }
            spread(world, e, &path, &mut total);
        }
        let amount = world
            .resource_mut::<CombatRng>()
            .range(IDLE_DECAY.0, IDLE_DECAY.1) as f32
            * 2.0;
        decay(world, e, amount);
    }
}

/// tg `Decay(amount)`.
fn decay(world: &mut World, e: Entity, amount: f32) {
    let endurance = {
        let Some(mut seed) = world.get_mut::<Seed>(e) else {
            return;
        };
        seed.adjust_endurance(-amount * ENDURANCE_DECAY_RATE);
        seed.endurance
    };
    let hit = crate::obj_damage::take_damage_flagless(world, e, amount);
    if !hit.destroyed
        && world.get_entity(e).is_ok()
        && endurance <= crate::botany::seeds::MIN_PLANT_ENDURANCE
    {
        world.despawn(e);
    }
}

/// The floors of `oview(2)` a glowshroom on `pos` may spread to.
fn spread_targets(world: &World, pos: TilePos) -> Vec<TilePos> {
    let index = world.resource::<SpatialIndex>();
    let mut out = Vec::new();
    for dy in -2..=2 {
        for dx in -2..=2 {
            let p = TilePos::new(pos.x + dx, pos.y + dy, pos.z);
            if (dx, dy) == (0, 0) || !index.in_bounds(p) {
                continue;
            }
            let floor = turf_path(world, p).is_some_and(|t| {
                is_under(&t, FLOOR_TURF) && !BLACKLISTED_TURFS.iter().any(|b| is_under(&t, b))
            });
            if floor
                && shares_air(world, p)
                && crate::mobs::ai::behaviors::can_see(world, pos, p, 2)
            {
                out.push(p);
            }
        }
    }
    out
}

/// A glowshroom on `pos` or a tile next to it (`locate() in view(1, pos)`).
fn shroom_near(world: &World, pos: TilePos) -> bool {
    (-1..=1).any(|dy| {
        (-1..=1)
            .any(|dx| !shrooms_on(world, TilePos::new(pos.x + dx, pos.y + dy, pos.z)).is_empty())
    })
}

/// tg `Spread()`.
fn spread(world: &mut World, e: Entity, path: &str, total: &mut u32) {
    let Some(&pos) = world.get::<TilePos>(e) else {
        return;
    };
    if !shares_air(world, pos) {
        return;
    }
    let targets = spread_targets(world, pos);
    if targets.is_empty() {
        return;
    }
    let (Some(seed), Some(generation)) = (
        world.get::<Seed>(e).cloned(),
        world.get::<Glowshroom>(e).map(|g| g.generation),
    ) else {
        return;
    };
    let chance = spread_chance(seed.potency, *total, generation);
    for _ in 0..seed.yield_.max(0.0) as u32 {
        if !world.resource_mut::<CombatRng>().chance(chance) {
            continue;
        }
        let adjacent = world
            .resource_mut::<CombatRng>()
            .chance(SPREAD_INTO_ADJACENT_CHANCE);
        let mut new_loc = None;
        for _ in 0..3 {
            let i = world
                .resource_mut::<CombatRng>()
                .range(0, targets.len() as u32 - 1) as usize;
            let candidate = targets[i];
            if adjacent || !shroom_near(world, candidate) {
                new_loc = Some(candidate);
                break;
            }
        }
        let Some(new_loc) = new_loc else {
            break;
        };
        let places = 1 + Dir::CARDINALS
            .into_iter()
            .filter(|&d| dense_turf(world, new_loc.step(d)))
            .count();
        if shrooms_on(world, new_loc).len() >= places {
            continue;
        }
        let copy = world
            .get_resource::<Botany>()
            .map(|b| b.0.clone())
            .map_or_else(|| seed.clone(), |plants| seed.copy(&plants));
        if spawn_glowshroom(world, path, new_loc, Some(copy), generation + 1).is_some() {
            *total += 1;
        }
    }
}

/// `isturf(user.loc)`: not in a closet, a pipe, a mech or someone's hands.
fn on_turf(world: &World, mob: Entity) -> bool {
    world.get::<crate::closets::InCloset>(mob).is_none()
        && world.get::<crate::ventcrawl::Ventcrawling>(mob).is_none()
        && world.get::<crate::mecha::Pilot>(mob).is_none()
        && world.get::<crate::inventory::CarriedBy>(mob).is_none()
        && world.get::<TilePos>(mob).is_some()
}

/// `/obj/item/food/grown/mushroom/glowshroom/attack_self`: the cluster planted on the user's
/// tile as its `effect_path`, with its seed. False for anything else.
pub fn plant(world: &mut World, mob: Entity, item: Entity) -> bool {
    let Some(effect) = world.get::<DmItem>(item).and_then(|i| {
        CLUSTERS
            .iter()
            .find(|(root, _)| is_under(&i.path, root))
            .map(|&(_, effect)| effect)
    }) else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return true;
    };
    if crate::construction::is_space(world, pos) {
        return true;
    }
    let name = crate::examine::name_of(world, item);
    if !on_turf(world, mob) {
        crate::tools::tell_mob(
            world,
            mob,
            Span::Warning,
            format!("You need more space to plant {name}."),
        );
        return true;
    }
    let walls = Dir::CARDINALS
        .into_iter()
        .filter(|&d| turf_path(world, pos.step(d)).is_some_and(|t| is_under(&t, CLOSED_TURF)))
        .count();
    if shrooms_on(world, pos).len() > walls {
        crate::tools::tell_mob(
            world,
            mob,
            Span::Warning,
            format!("There are too many shrooms here to plant {name}."),
        );
        return true;
    }
    let seed = world.get::<Seed>(item).cloned();
    spawn_glowshroom(world, effect, pos, seed, 1);
    crate::tools::tell_mob(world, mob, Span::Notice, format!("You plant {name}."));
    if world.get::<crate::inventory::CarriedBy>(item).is_some() {
        crate::inventory::put_down(world, item, pos);
    }
    world.despawn(item);
    true
}

/// `glowshroom/acid_act`: it melts away at once into a molten object. False for anything else.
pub fn acid_act(world: &mut World, e: Entity) -> bool {
    if !is_glowshroom(world, e) {
        return false;
    }
    let Some(&pos) = world.get::<TilePos>(e) else {
        return false;
    };
    let name = crate::examine::name_of(world, e);
    super::tell_near(
        world,
        pos,
        MESSAGE_RANGE,
        Span::Danger,
        &format!("The {name} melts away!"),
    );
    if let Some(molten) = crate::construction::spawn_obj(world, MOLTEN_OBJECT, pos)
        && let Some(mut dm) = world.get_mut::<ss13_mapload::DmName>(molten)
    {
        let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
            "an"
        } else {
            "a"
        };
        dm.desc = format!("Looks like this was {article} {name} some time ago.");
    }
    world.despawn(e);
    true
}

/// BYOND `\th`: `1st`, `2nd`, `3rd`, `11th`.
fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// `glowshroom/examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(g) = world.get::<Glowshroom>(target) else {
        return;
    };
    let name = crate::examine::name_of(world, target);
    lines.push((
        Span::Info,
        format!("This is a {} generation {name}!", ordinal(g.generation)),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_chance_falls_with_generation_and_count() {
        assert_eq!(spread_chance(30.0, 0, 1), 100.0);
        // e^-(10 / 30) = 71.65 %.
        assert!((spread_chance(30.0, 0, 2) - 71.65).abs() < 0.01);
        // 50 glowshrooms: e^-(20 / 30 * 2) = 26.36 %.
        assert!((spread_chance(30.0, 50, 3) - 26.36).abs() < 0.01);
        assert_eq!(spread_chance(0.0, 0, 2), 0.0);
    }

    #[test]
    fn sides_and_seeds() {
        // Walls north and east, a glowshroom already on the floor and one on the north wall.
        assert_eq!(free_sides(1 | 4, FLOOR_BIT | 1), 4);
        assert_eq!(free_sides(0, 0), FLOOR_BIT);
        assert_eq!(
            default_seed("/obj/structure/glowshroom/shadowshroom"),
            "/obj/item/seeds/glowshroom/shadowshroom"
        );
        assert_eq!(
            default_seed("/obj/structure/glowshroom/single"),
            "/obj/item/seeds/glowshroom"
        );
    }

    #[test]
    fn ordinals() {
        let all: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101, 111]
            .into_iter()
            .map(ordinal)
            .collect();
        assert_eq!(
            all,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st",
                "111th"
            ]
        );
    }
}
