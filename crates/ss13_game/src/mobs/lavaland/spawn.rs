//! The mining level's fauna at round start, after tg `/datum/biome/proc/populate_turfs`
//! (`code/datums/mapgen/biomes/_biome.dm`) with `/datum/biome/lavaland/basalt`: each generated
//! open turf of an area with `MOB_SPAWN_ALLOWED` (`/area/lavaland/surface/outdoors/unexplored`
//! and its `danger` part), in map order, first rolls flora (2.5%) and a feature (0.25%, 7 tiles
//! from another feature), then gets a mob at `fauna_density` 6%, picked by weight from
//! `fauna_types`: a mob or a random spawner's kind (`/obj/effect/spawner/random/lavaland_mob/*`,
//! the raptors' too) at least `mob_exclusion_radius` (9) from another mob, tendril or boss, a
//! tendril 12 from another and 7 from a boss.
//! - Every mob (not a tendril or boss) gets a `mining_mob_respawner` ([`Respawners`]): when an
//!   ash storm starts in its area and its mob is dead or gone, no living tendril (7 tiles) or
//!   boss (10, `block_mining_mob_respawns`) and no player's living mob in sight within 3 are
//!   near, 30% of the time a new one of the biome's kinds (no boss, tendril or raptor) comes
//!   1-10 s later on a visible outdoor floor within 3 tiles: a flyer swoops down from above
//!   over 0.6 s (`fly_down`: fades in, falls 64 px, slides in 32 px), anything else digs up
//!   over 2 s (`unburrow`: rises 32 px shaking, the turf shaking too) and is let out 0.5 s
//!   later; until then it is not on the map.
// shortcut: one biome (the caves of `ss13_mapload::cave` are all basalt, no shale or red rock);
// the flora and feature rolls only keep their share (placing them is the cave generator's);
// the `SPAWN_MEGAFAUNA` pick spawns nothing here: the bosses roll on their own
// (`crate::mobs::megafauna::placement`), and this population keeps its distance from them; the
// unburrow's alpha mask filter is a fade-in (no filters on the client); a player's mob stands for
// one with a mind.

use std::collections::HashSet;

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::spawner::Rng;
use ss13_mapload::{Areas, DmArea, DmPower, MapSeed};
use ss13_shared::TilePos;
use ss13_world::SpatialIndex;

use ss13_net::server::Networked;
use ss13_shared::animation::{
    Animation, AnimationStep, EaseCurve, EaseMode, Easing, TransformAnimation,
};
use ss13_shared::{Appearance, Dir, Facing};

use crate::combat::CombatRng;
use crate::health::Stat;
use crate::mining::necropolis::TENDRIL;
use crate::weather::{ActiveWeather, Stage, WeatherKind};

/// `area_flags_mapping & MOB_SPAWN_ALLOWED` on the lavaland surface.
const SPAWN_AREA: &str = "/area/lavaland/surface/outdoors/unexplored";
/// The open turfs the cave generator makes (`open_turf_type` of the lavaland biomes).
const OPEN_TURF: &str = "/turf/open/misc/asteroid";
/// `flora_density`, `feature_density`, `fauna_density` of `/datum/biome/lavaland/basalt`.
const FLORA_DENSITY: f32 = 2.5;
const FEATURE_DENSITY: f32 = 0.25;
pub const FAUNA_DENSITY: f32 = 6.0;
/// `mob_exclusion_radius` of `/datum/biome/lavaland`, `feature_exclusion_radius`,
/// `tendril_exclusion_radius`, `megafauna_exclusion_radius`.
pub const MOB_EXCLUSION_RADIUS: u32 = 9;
const FEATURE_EXCLUSION_RADIUS: u32 = 7;
pub const TENDRIL_EXCLUSION_RADIUS: u32 = 12;
const MEGAFAUNA_EXCLUSION_RADIUS: u32 = 7;
/// `/obj/effect/mining_mob_respawner`: `respawn_range`, `respawn_chance`, `min_delay`,
/// `max_delay` (seconds).
const RESPAWN_RANGE: u32 = 3;
const RESPAWN_CHANCE: f32 = 30.0;
const RESPAWN_DELAY: (u32, u32) = (1, 10);
/// `fly_down` `animate_time` and its fade-in; `unburrow` `animate_time` and its release delay;
/// `Shake` interval.
const FLY_DOWN_SECS: f64 = 0.6;
const FLY_FADE_SECS: f64 = 0.4;
const UNBURROW_SECS: f64 = 2.0;
const UNBURROW_RELEASE: f64 = 0.5;
const SHAKE_INTERVAL: f64 = 0.02;
/// `block_mining_mob_respawns` ranges of the tendril and the megafauna.
const TENDRIL_BLOCK: u32 = 7;
const MEGAFAUNA_BLOCK: u32 = 10;

/// A `fauna_types` entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fauna {
    Mob(&'static str),
    Spawner(&'static [(&'static str, u32)]),
    /// `/obj/effect/spawner/random/lavaland_mob/raptor`: no respawns.
    Raptor,
    Tendril,
    /// `SPAWN_MEGAFAUNA`: rolled by the megafauna's own placement.
    Megafauna,
}

/// `/obj/effect/spawner/random/lavaland_mob/goliath`.
const GOLIATHS: &[(&str, u32)] = &[
    ("/mob/living/basic/mining/goliath", 99),
    ("/mob/living/basic/mining/goliath/ancient/immortal", 1),
];
/// `/obj/effect/spawner/random/lavaland_mob/legion`.
const LEGIONS: &[(&str, u32)] = &[
    ("/mob/living/basic/mining/legion", 19),
    ("/mob/living/basic/mining/legion/dwarf", 1),
];
/// `/obj/effect/spawner/random/lavaland_mob/watcher`.
const WATCHERS: &[(&str, u32)] = &[
    ("/mob/living/basic/mining/watcher", 80),
    ("/mob/living/basic/mining/watcher/magmawing", 15),
    ("/mob/living/basic/mining/watcher/icewing", 5),
];
/// `/obj/effect/spawner/random/lavaland_mob/raptor`.
const RAPTORS: &[(&str, u32)] = &[
    ("/mob/living/basic/raptor/red", 25),
    ("/mob/living/basic/raptor/white", 25),
    ("/mob/living/basic/raptor/purple", 25),
    ("/mob/living/basic/raptor/green", 25),
    ("/mob/living/basic/raptor/yellow", 25),
    ("/mob/living/basic/raptor/blue", 25),
    ("/mob/living/basic/raptor/black", 1),
];

/// `/datum/biome/lavaland/basalt` `fauna_types`.
pub const BASALT_FAUNA: [(Fauna, u32); 9] = [
    (Fauna::Megafauna, 2),
    (Fauna::Spawner(GOLIATHS), 50),
    (Fauna::Spawner(LEGIONS), 40),
    (Fauna::Spawner(WATCHERS), 20),
    (Fauna::Mob("/mob/living/basic/mining/bileworm"), 10),
    (Fauna::Mob("/mob/living/basic/mining/lobstrosity/lava"), 20),
    (Fauna::Raptor, 15),
    (Fauna::Mob("/mob/living/basic/mining/goldgrub"), 15),
    (Fauna::Tendril, 7),
];

/// A respawned mob coming out (`unburrow`, `fly_down`): off the map until `at`, a copy of it
/// animating in its place.
#[derive(Component, Clone, Copy, Debug)]
pub struct Emerging {
    pub at: f64,
    pub pos: TilePos,
    visual: Option<Entity>,
}

/// One `mining_mob_respawner`: its turf and its mob.
#[derive(Clone, Copy, Debug)]
pub struct Respawner {
    pub pos: TilePos,
    pub mob: Option<Entity>,
}

/// The mining level's respawners, the respawns waiting for their delay (game second,
/// respawner index) and the storms already handled (kind, end of their main stage).
#[derive(Resource, Default, Debug)]
pub struct Respawners {
    pub list: Vec<Respawner>,
    pub pending: Vec<(f64, usize)>,
    seen: Vec<(WeatherKind, f64)>,
}

fn pick_weight<T: Copy>(table: &[(T, u32)], rng: &mut Rng) -> T {
    let total: u32 = table.iter().map(|e| e.1).sum();
    let mut roll = rng.range(1, i64::from(total)) as u32;
    for &(item, weight) in table {
        if roll <= weight {
            return item;
        }
        roll -= weight;
    }
    table[table.len() - 1].0
}

/// The kind a mob entry spawns (`new picked_mob`, a spawner's `pick_weight`).
fn resolve(entry: Fauna, rng: &mut Rng) -> Option<&'static str> {
    match entry {
        Fauna::Mob(path) => Some(path),
        Fauna::Spawner(kinds) => Some(pick_weight(kinds, rng)),
        Fauna::Raptor => Some(pick_weight(RAPTORS, rng)),
        Fauna::Tendril => Some(TENDRIL),
        Fauna::Megafauna => None,
    }
}

fn near(list: &[TilePos], tile: TilePos, radius: u32) -> bool {
    list.iter()
        .any(|p| p.chebyshev(tile).is_some_and(|d| d <= radius))
}

/// `populate_turfs` over `tiles` (in map order) with the bosses already at `megafauna`: where
/// each mob goes, and whether it gets a respawner.
pub fn plan(
    tiles: &[TilePos],
    rng: &mut Rng,
    megafauna: &[TilePos],
) -> Vec<(TilePos, &'static str, bool)> {
    let mut mobs: Vec<TilePos> = megafauna.to_vec();
    let mut tendrils: Vec<TilePos> = Vec::new();
    let mut features: Vec<TilePos> = Vec::new();
    let mut out = Vec::new();
    for &tile in tiles {
        if rng.prob(FLORA_DENSITY) {
            continue;
        }
        if rng.prob(FEATURE_DENSITY) && !near(&features, tile, FEATURE_EXCLUSION_RADIUS) {
            features.push(tile);
            continue;
        }
        if !rng.prob(FAUNA_DENSITY) {
            continue;
        }
        let entry = pick_weight(&BASALT_FAUNA, rng);
        let tendril = entry == Fauna::Tendril;
        let blocked = if tendril {
            near(&tendrils, tile, TENDRIL_EXCLUSION_RADIUS)
                || near(megafauna, tile, MEGAFAUNA_EXCLUSION_RADIUS)
        } else {
            near(&mobs, tile, MOB_EXCLUSION_RADIUS)
        };
        if blocked {
            continue;
        }
        let Some(path) = resolve(entry, rng) else {
            continue;
        };
        if tendril {
            tendrils.push(tile);
        }
        mobs.push(tile);
        out.push((tile, path, !tendril));
    }
    out
}

/// The respawner's `valid_mobs`: the biome's entries but the bosses, raptors and tendrils.
pub fn respawn_pick(rng: &mut Rng) -> &'static str {
    loop {
        let entry = pick_weight(&BASALT_FAUNA, rng);
        if !matches!(entry, Fauna::Megafauna | Fauna::Raptor | Fauna::Tendril)
            && let Some(path) = resolve(entry, rng)
        {
            return path;
        }
    }
}

/// The generated open turfs of the spawn areas on level `z`, in map order (rows bottom up).
fn spawn_tiles(world: &World, z: u16) -> Vec<TilePos> {
    let areas = world.resource::<Areas>();
    let allowed: Vec<Entity> = areas
        .entities()
        .iter()
        .copied()
        .filter(|&a| {
            world
                .get::<DmPower>(a)
                .is_some_and(|p| is_under(&p.path, SPAWN_AREA))
        })
        .collect();
    if allowed.is_empty() {
        return Vec::new();
    }
    let index = world.resource::<SpatialIndex>();
    let Some((w, h)) = index.level_size(z) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for y in 1..=h as i32 {
        for x in 1..=w as i32 {
            let pos = TilePos::new(x, y, z);
            if !areas.area_at(pos).is_some_and(|a| allowed.contains(&a))
                || !index.dense_on_tile(pos).is_empty()
            {
                continue;
            }
            let open = crate::construction::turf_at(world, pos)
                .and_then(|t| crate::construction::path_of(world, t))
                .is_some_and(|p| is_under(&p, OPEN_TURF));
            if open {
                out.push(pos);
            }
        }
    }
    out
}

/// Round start (after the bosses are placed): the fauna of the mining level
/// ([`ss13_mapload::mining_z`]).
// Cost: once at startup, one pass over the level's tiles (65k on Lavaland) and an exclusion
// check per roll against the mobs placed so far (about a hundred).
pub(super) fn populate(world: &mut World) {
    let Some(z) = ss13_mapload::mining_z(world) else {
        return;
    };
    let seed = world.get_resource::<MapSeed>().map_or(0, |s| s.0);
    let tiles = spawn_tiles(world, z);
    let megafauna: Vec<TilePos> = world
        .query::<(&crate::mobs::megafauna::Megafauna, &TilePos)>()
        .iter(world)
        .filter(|(_, p)| p.z == z)
        .map(|(_, p)| *p)
        .collect();
    let mut rng = Rng::new(seed ^ 0x4641_554e_4121);
    let picks = plan(&tiles, &mut rng, &megafauna);
    let mut respawners = Respawners::default();
    for (pos, path, respawns) in picks {
        let mob = crate::mobs::spawn::spawn_mob(world, path, pos);
        if respawns {
            respawners.list.push(Respawner { pos, mob });
        }
    }
    info!(
        "lavaland: {} fauna on z{z} ({} open tiles)",
        respawners.list.len(),
        tiles.len()
    );
    world.insert_resource(respawners);
}

/// A living respawn blocker in range of `pos`: a tendril (7) or a boss (10).
fn respawn_blocked(world: &mut World, pos: TilePos) -> bool {
    let in_range = |p: &TilePos, r: u32| p.chebyshev(pos).is_some_and(|d| d <= r);
    let tendril = world
        .query::<(&crate::mining::necropolis::Tendril, &TilePos, &Stat)>()
        .iter(world)
        .any(|(_, p, s)| *s != Stat::Dead && in_range(p, TENDRIL_BLOCK));
    tendril
        || world
            .query::<(&crate::mobs::megafauna::Megafauna, &TilePos, &Stat)>()
            .iter(world)
            .any(|(m, p, s)| {
                m.kind != crate::mobs::megafauna::Kind::Elite
                    && *s != Stat::Dead
                    && in_range(p, MEGAFAUNA_BLOCK)
            })
}

/// `on_storm_event` of the respawners in `areas` on `levels`.
fn on_storm(world: &mut World, areas: &HashSet<Entity>, levels: &[u16]) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let list = world.resource::<Respawners>().list.clone();
    for (i, r) in list.into_iter().enumerate() {
        let in_storm = levels.contains(&r.pos.z)
            && world
                .resource::<Areas>()
                .area_at(r.pos)
                .is_some_and(|a| areas.contains(&a));
        let alive = r
            .mob
            .and_then(|m| world.get::<Stat>(m).copied())
            .is_some_and(|s| s != Stat::Dead);
        if !in_storm || alive || respawn_blocked(world, r.pos) {
            continue;
        }
        let watched = world
            .query::<(&crate::server::PlayerMob, &TilePos, &Stat)>()
            .iter(world)
            .any(|(_, &p, &s)| {
                s != Stat::Dead
                    && crate::mobs::ai::behaviors::can_see(world, r.pos, p, RESPAWN_RANGE)
            });
        if watched || !world.resource_mut::<CombatRng>().chance(RESPAWN_CHANCE) {
            continue;
        }
        let delay = world
            .resource_mut::<CombatRng>()
            .range(RESPAWN_DELAY.0, RESPAWN_DELAY.1);
        world
            .resource_mut::<Respawners>()
            .pending
            .push((now + f64::from(delay), i));
    }
}

/// `make_mob`: a visible floor in range, outdoors, not closed or groundless.
fn make_mob(world: &mut World, i: usize) {
    let Some(center) = world.resource::<Respawners>().list.get(i).map(|r| r.pos) else {
        return;
    };
    let r = RESPAWN_RANGE as i32;
    let mut spots = Vec::new();
    for dy in -r..=r {
        for dx in -r..=r {
            let pos = TilePos::new(center.x + dx, center.y + dy, center.z);
            if !crate::mobs::ai::behaviors::can_see(world, center, pos, RESPAWN_RANGE) {
                continue;
            }
            let ground = crate::construction::turf_at(world, pos)
                .and_then(|t| crate::construction::path_of(world, t))
                .is_some_and(|p| {
                    !is_under(&p, "/turf/closed") && !GROUNDLESS.iter().any(|g| is_under(&p, g))
                });
            let outdoors = world
                .resource::<Areas>()
                .area_at(pos)
                .and_then(|a| world.get::<DmArea>(a))
                .is_some_and(|a| a.outdoors);
            if ground && outdoors {
                spots.push(pos);
            }
        }
    }
    if spots.is_empty() {
        return;
    }
    let seed = world.resource_mut::<CombatRng>().range(0, u32::MAX - 1);
    let mut rng = Rng::new(u64::from(seed));
    let path = respawn_pick(&mut rng);
    let pos = spots[rng.range(0, spots.len() as i64 - 1) as usize];
    let mob = crate::mobs::spawn::spawn_mob(world, path, pos);
    if let Some(mob) = mob {
        emerge(world, mob, pos);
    }
    if let Some(r) = world.resource_mut::<Respawners>().list.get_mut(i) {
        r.mob = mob;
    }
}

fn step(offset: [f32; 2], alpha: Option<u8>, secs: f64) -> AnimationStep {
    AnimationStep {
        offset,
        alpha,
        ..AnimationStep::rest((secs * 10.0) as f32)
    }
}

/// `Shake(x, y, duration)`: a random offset every 0.02 s, then rest; `base` moves along.
fn shake(
    rng: &mut CombatRng,
    amp: [f32; 2],
    secs: f64,
    base: impl Fn(f64) -> ([f32; 2], Option<u8>),
) -> Vec<AnimationStep> {
    let n = (secs / SHAKE_INTERVAL) as u32;
    let mut steps: Vec<AnimationStep> = (1..n)
        .map(|i| {
            let t = f64::from(i) / f64::from(n);
            let (at, alpha) = base(t);
            let jitter = [rng.unit() * 2.0 - 1.0, rng.unit() * 2.0 - 1.0];
            step(
                [at[0] + jitter[0] * amp[0], at[1] + jitter[1] * amp[1]],
                alpha,
                SHAKE_INTERVAL,
            )
        })
        .collect();
    let (end, alpha) = base(1.0);
    steps.push(step(end, alpha, SHAKE_INTERVAL));
    steps
}

/// `play_spawn_animation`: off the map while a copy swoops down or digs up in its place.
fn emerge(world: &mut World, mob: Entity, pos: TilePos) {
    let flying = world
        .get::<crate::mobs::BasicMob>(mob)
        .is_some_and(|b| b.def.flying);
    let look = world.get::<Appearance>(mob).cloned();
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let (steps, facing, until) = if flying {
        // `fly_down`: `pick(1, -1)` sides; it faces the way it slides.
        let side = if rng.chance(50.0) { 1.0 } else { -1.0 };
        let x = 32.0 * side;
        let fade = (FLY_FADE_SECS / FLY_DOWN_SECS) as f32;
        let steps = vec![
            step([x, 64.0], Some(0), 0.0),
            AnimationStep {
                easing: Easing::with(EaseCurve::Quad, EaseMode::In),
                ..step(
                    [x * (1.0 - fade * fade), 64.0 * (1.0 - fade)],
                    Some(255),
                    FLY_FADE_SECS,
                )
            },
            step([0.0, 0.0], None, FLY_DOWN_SECS - FLY_FADE_SECS),
        ];
        let facing = if side < 0.0 { Dir::East } else { Dir::West };
        (steps, facing, now + FLY_DOWN_SECS)
    } else {
        // `unburrow`: up 32 px over 2 s, `Shake(1, 0.5)`, a random cardinal facing.
        let mut steps = vec![step([0.0, -32.0], Some(0), 0.0)];
        steps.extend(shake(&mut rng, [1.0, 0.5], UNBURROW_SECS, |t| {
            ([0.0, -32.0 * (1.0 - t as f32)], Some((255.0 * t) as u8))
        }));
        let facing = Dir::CARDINALS[rng.range(0, 3) as usize];
        (steps, facing, now + UNBURROW_SECS + UNBURROW_RELEASE)
    };
    let turf_shake =
        (!flying).then(|| shake(&mut rng, [0.5, 0.5], UNBURROW_SECS, |_| ([0.0; 2], None)));
    world.resource_mut::<CombatRng>().0 = rng.0;
    let visual = look.map(|look| {
        let visual = world
            .spawn((Name::new("emerging"), pos, look, Facing(facing), Networked))
            .id();
        crate::animation::play(
            world,
            visual,
            Animation::Transform(TransformAnimation { steps, loops: 1 }),
        );
        visual
    });
    if let (Some(steps), Some(turf)) = (turf_shake, crate::construction::turf_at(world, pos)) {
        crate::animation::play(
            world,
            turf,
            Animation::Transform(TransformAnimation { steps, loops: 1 }),
        );
    }
    world.entity_mut(mob).remove::<TilePos>().insert((
        Facing(facing),
        Emerging {
            at: until,
            pos,
            visual,
        },
    ));
}

/// `release`: the mob steps out where its copy was.
// Cost: per tick, the few mobs coming out.
pub(super) fn emerged(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let due: Vec<(Entity, Emerging)> = world
        .query::<(Entity, &Emerging)>()
        .iter(world)
        .filter(|(_, e)| now >= e.at)
        .map(|(e, em)| (e, *em))
        .collect();
    for (mob, em) in due {
        if let Some(visual) = em.visual
            && world.get_entity(visual).is_ok()
        {
            world.despawn(visual);
        }
        world.entity_mut(mob).remove::<Emerging>().insert(em.pos);
        crate::construction::tile_changed(world, em.pos);
    }
}

/// `GLOB.turfs_without_ground`.
const GROUNDLESS: [&str; 5] = [
    "/turf/open/space",
    "/turf/open/chasm",
    "/turf/open/lava",
    "/turf/open/water",
    "/turf/open/openspace",
];

/// `COMSIG_WEATHER_BEGAN_IN_AREA` of the ash storm (not its emberfall, a subtype), the sand
/// and snow storms, and the delayed respawns.
// Cost: per tick, the running weathers (usually none) and the pending respawns; per storm
// start, one pass over the respawners (about a hundred) with a scan of players, tendrils and
// bosses each.
pub(super) fn respawn(world: &mut World) {
    let Some(now) = world.get_resource::<Time>().map(|t| t.elapsed_secs_f64()) else {
        return;
    };
    type Started = (WeatherKind, f64, HashSet<Entity>, Vec<u16>);
    let started: Vec<Started> = match (
        world.get_resource::<ActiveWeather>(),
        world.get_resource::<Respawners>(),
    ) {
        (Some(active), Some(respawners)) => active
            .0
            .iter()
            .filter(|w| {
                w.stage == Stage::Main
                    && matches!(
                        w.kind,
                        WeatherKind::AshStorm | WeatherKind::SandStorm | WeatherKind::SnowStorm
                    )
                    && !respawners.seen.contains(&(w.kind, w.stage_end))
            })
            .map(|w| (w.kind, w.stage_end, w.areas.clone(), w.levels.clone()))
            .collect(),
        _ => return,
    };
    let due: Vec<usize> = {
        let mut respawners = world.resource_mut::<Respawners>();
        if started.is_empty() && respawners.pending.is_empty() {
            return;
        }
        respawners.seen.retain(|s| s.1 > now);
        respawners.seen.extend(started.iter().map(|s| (s.0, s.1)));
        let due = respawners
            .pending
            .iter()
            .filter(|p| p.0 <= now)
            .map(|p| p.1)
            .collect();
        respawners.pending.retain(|p| p.0 > now);
        due
    };
    for (_, _, areas, levels) in &started {
        on_storm(world, areas, levels);
    }
    for i in due {
        make_mob(world, i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fauna_keeps_its_distance_and_density() {
        let tiles: Vec<TilePos> = (1..=200)
            .flat_map(|y| (1..=200).map(move |x| TilePos::new(x, y, 3)))
            .collect();
        let boss = TilePos::new(100, 100, 3);
        let picks = plan(&tiles, &mut Rng::new(42), &[boss]);
        assert_eq!(picks, plan(&tiles, &mut Rng::new(42), &[boss]), "seeded");
        assert!(picks.len() > 50, "{}", picks.len());
        let tendril = |p: &&str| *p == TENDRIL;
        for (i, (a, pa, _)) in picks.iter().enumerate() {
            assert!(
                a.chebyshev(boss).unwrap() > if tendril(pa) { 7 } else { MOB_EXCLUSION_RADIUS }
            );
            for (b, pb, _) in &picks[i + 1..] {
                let d = a.chebyshev(*b).unwrap();
                if tendril(pa) && tendril(pb) {
                    assert!(d > TENDRIL_EXCLUSION_RADIUS);
                } else if !tendril(pa) && !tendril(pb) {
                    assert!(d > MOB_EXCLUSION_RADIUS);
                }
            }
        }
        // Goliaths and legions are the most common.
        let goliaths = picks
            .iter()
            .filter(|(_, p, _)| p.starts_with("/mob/living/basic/mining/goliath"))
            .count();
        assert!(goliaths * 5 > picks.len(), "{goliaths} of {}", picks.len());
        assert!(picks.iter().all(|(_, p, _)| {
            p.starts_with("/mob/living/basic/mining/") || p.starts_with("/mob/living/basic/raptor/")
        }));
        // Tendrils have no respawner, the rest do.
        assert!(picks.iter().all(|(_, p, r)| *r != tendril(p)));
    }

    #[test]
    fn respawns_skip_bosses_raptors_and_tendrils() {
        let mut rng = Rng::new(3);
        for _ in 0..500 {
            let p = respawn_pick(&mut rng);
            assert!(
                p != TENDRIL && !p.starts_with("/mob/living/basic/raptor"),
                "{p}"
            );
        }
    }

    #[test]
    fn spawners_pick_their_kinds_by_weight() {
        let mut rng = Rng::new(1);
        let mut immortal = 0;
        for _ in 0..1000 {
            if pick_weight(GOLIATHS, &mut rng).ends_with("immortal") {
                immortal += 1;
            }
        }
        assert!(immortal < 40, "{immortal}");
    }
}
