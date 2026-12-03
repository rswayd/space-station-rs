//! `/obj/effect/weakpoint` (`weakpoint.dm`): a crack hidden under the station's floor tiles
//! (undertile, T-ray visible) that an explosion turns into a chain of cracks.
//!
//! - Round start (`SSminor_mapping.place_weakpoints`): 5 weakpoints, 6-12 under the Structural
//!   Weaknesses station trait, on station floor tiles that hide what is under them, outside the
//!   holodeck, near space, solars and maintenance.
//! - A blast on its tile (`ex_act`): a meandering chain of `crack_length` tiles (half the time a
//!   turn of 90-270 degrees per step, space, asteroid and snow skipped) plus `crack_split_count`
//!   half-length branches; each tile takes the blast's severity as a turf (`/turf/ex_act`, not
//!   its contents) 0.1 s later per step that a 33% roll delayed, creaking as the chain is laid.
//!   Then `new_weakpoints` new cracks (inheriting the numbers) open on the chain's tiles, the
//!   ghosts are told, and the crack is gone.
//! - A welder (4 s, 1 fuel) or one piece of duct tape seals it; examine says so.
//!
//! The chain's widening by the adjacent turfs reads `chain_turfs[turf]` of a plain list in tg
//! (always null): it adds nothing, so nothing here. `turf_changed` is registered on the
//! weakpoint itself for a turf signal, so it never runs in tg either.
//!
//! Cost: one pass over the station's turfs at round start; per blast, the chain's tiles.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::undertile::{DmTurf, UNDERFLOOR_HIDDEN};
use ss13_mapload::{MapSeed, Turf};
use ss13_shared::chat::Span;
use ss13_shared::{Dir, TilePos};
use ss13_world::SpatialIndex;

use crate::combat::CombatRng;
use crate::construction::{path_of, turf_at};
use crate::explosions::Severity;
use crate::tools::{Actor, ToolKind, tell};

pub const WEAKPOINT: &str = "/obj/effect/weakpoint";
pub const WEAKPOINT_BIG: &str = "/obj/effect/weakpoint/big";
const STICKY_TAPE: &str = "/obj/item/stack/medical/wrap/sticky_tape";
/// `CRACK_PROPAGATION_DELAY`.
const PROPAGATION_SECS: f64 = 0.1;
/// `CRACK_TURN_CHANCE`.
const TURN_CHANCE: f32 = 50.0;
/// The 33% of `ex_act`'s `crack_delay++`.
const DELAY_CHANCE: f32 = 33.0;
/// `required_strength`.
const REQUIRED_STRENGTH: Severity = Severity::Light;
/// `place_weakpoints(5)`; the trait's `rand(6, 12)`.
const ROUNDSTART: u32 = 5;
const TRAIT_MIN: u32 = 6;
const TRAIT_MAX: u32 = 12;
/// `welder_act`'s `use_tool(4 SECONDS)`, deciseconds.
const SEAL_DS: f32 = 40.0;
/// `skip_turfs`.
const SKIP_TURFS: [&str; 3] = [
    "/turf/open/space",
    "/turf/open/misc/asteroid",
    "/turf/open/misc/snow",
];
/// `get_blacklist_areas() + /area/station/maintenance`.
const BLACKLISTED_AREAS: [&str; 4] = [
    "/area/station/holodeck",
    "/area/space/nearstation",
    "/area/station/solars",
    "/area/station/maintenance",
];
const NOTIFY_SOUND: &str = "sound/effects/hit_kick.ogg";
const SFX_HULL_CREAKING: &str = "hull_creaking";

/// A weakpoint's crack numbers (`crack_length`, `crack_split_count`, `new_weakpoints`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weakpoint {
    pub crack_length: u32,
    pub crack_split_count: u32,
    pub new_weakpoints: u32,
}

impl Weakpoint {
    /// The type's numbers (`CRACK_LENGTH_DEFAULT` 8, 2, 2; the big one 15, 6, 3).
    pub fn of(path: &str) -> Self {
        if is_under(path, WEAKPOINT_BIG) {
            Self {
                crack_length: 15,
                crack_split_count: 6,
                new_weakpoints: 3,
            }
        } else {
            Self {
                crack_length: 8,
                crack_split_count: 2,
                new_weakpoints: 2,
            }
        }
    }
}

/// Timers of the blasts in progress: turfs to blast and child cracks to open, by game time.
#[derive(Resource, Default)]
pub struct Cracks {
    blasts: Vec<(f64, TilePos, Severity)>,
    children: Vec<(f64, TilePos, Vec<TilePos>, Weakpoint)>,
}

pub(super) fn build(app: &mut App) {
    app.init_resource::<Cracks>()
        .add_systems(Update, propagate)
        .add_systems(
            PostStartup,
            place_weakpoints.after(ss13_world::run_map_init),
        );
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    app.add_click_handler(ClickPhase::HeldOnTarget, 3471, |w, c| {
        c.held.is_some_and(|held| {
            item_interaction(
                w,
                Actor {
                    client: c.client,
                    mob: c.mob,
                    item: Some(held),
                },
                c.target,
            )
        })
    });
}

/// `new path(pos)` of a weakpoint: hidden under the floor tile (`levelupdate`), fading in
/// (`animate(alpha = 255, 0.3 s)`). `None` without its prototype.
pub fn spawn_weakpoint(world: &mut World, path: &str, pos: TilePos) -> Option<Entity> {
    let crack = crate::construction::spawn_obj(world, path, pos)?;
    world.entity_mut(crack).insert(Weakpoint::of(path));
    use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
    let fade = |alpha, time_ds| AnimationStep {
        alpha: Some(alpha),
        ..AnimationStep::rest(time_ds)
    };
    crate::animation::play(
        world,
        crack,
        Animation::Transform(TransformAnimation {
            steps: vec![fade(0, 0.0), fade(255, 3.0)],
            loops: 1,
        }),
    );
    Some(crack)
}

fn is_weakpoint(world: &World, e: Entity) -> bool {
    world.get::<Weakpoint>(e).is_some()
}

fn weakpoint_on(world: &World, pos: TilePos) -> bool {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .any(|&e| is_weakpoint(world, e))
}

/// A turf on `pos` that is not one of `skip_turfs`; `None` off the map.
fn turf_ok(world: &World, pos: TilePos) -> Option<bool> {
    let turf = turf_at(world, pos)?;
    let path = path_of(world, turf).unwrap_or_default();
    Some(!SKIP_TURFS.iter().any(|s| is_under(&path, s)))
}

/// `turn(dir, angle)`: counterclockwise by `angle` degrees (multiples of 45).
pub fn turn(dir: Dir, angle: i32) -> Dir {
    const CCW: [Dir; 8] = [
        Dir::North,
        Dir::NorthWest,
        Dir::West,
        Dir::SouthWest,
        Dir::South,
        Dir::SouthEast,
        Dir::East,
        Dir::NorthEast,
    ];
    let i = CCW.iter().position(|&d| d == dir).unwrap_or(0) as i32;
    CCW[(i + angle / 45).rem_euclid(8) as usize]
}

/// `get_crack_chain(start, length, add_splits)`.
fn crack_chain(
    world: &mut World,
    start: TilePos,
    length: u32,
    add_splits: bool,
    split_count: u32,
) -> Vec<TilePos> {
    let mut cracked = Vec::new();
    let mut current = start;
    let mut dir = Dir::CARDINALS[world.resource_mut::<CombatRng>().range(0, 3) as usize];
    for _ in 0..length {
        {
            let mut rng = world.resource_mut::<CombatRng>();
            if rng.chance(TURN_CHANCE) {
                let angle = [90, 135, 180, 225, 270][rng.range(0, 4) as usize];
                dir = turn(dir, angle);
            }
        }
        current = current.step(dir);
        match turf_ok(world, current) {
            None => break,
            Some(false) => continue,
            Some(true) => cracked.push(current),
        }
    }
    if add_splits {
        for _ in 0..split_count {
            // tg's `pick()` of an empty list is a runtime: no branch then.
            if cracked.is_empty() {
                break;
            }
            let i = world
                .resource_mut::<CombatRng>()
                .range(0, cracked.len() as u32 - 1) as usize;
            let from = cracked[i];
            let branch = crack_chain(world, from, (length / 2).max(1), false, split_count);
            cracked.extend(branch);
        }
    }
    cracked
}

/// `weakpoint/ex_act`: false when `thing` is no weakpoint.
pub fn ex_act(world: &mut World, thing: Entity, severity: Severity) -> bool {
    let Some(&crack) = world.get::<Weakpoint>(thing) else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(thing) else {
        return true;
    };
    if severity < REQUIRED_STRENGTH {
        // `balloon_alert_to_hearers("*crack*")`, the ominous creak.
        crate::balloon::balloon_alert_to_viewers(world, thing, "*crack*", None, &[]);
        creak(world, pos, 50.0);
        return true;
    }
    let chain = crack_chain(
        world,
        pos,
        crack.crack_length,
        true,
        crack.crack_split_count,
    );
    info!(
        "Station weakpoint triggered, affecting {} turfs at {pos:?}",
        chain.len()
    );
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut delay = 0u32;
    let mut blasts = Vec::with_capacity(chain.len());
    for &tile in &chain {
        blasts.push((now + PROPAGATION_SECS * f64::from(delay), tile, severity));
        creak(world, tile, 35.0);
        if world.resource_mut::<CombatRng>().chance(DELAY_CHANCE) {
            delay += 1;
        }
    }
    let at = now + PROPAGATION_SECS * f64::from(delay);
    let mut cracks = world.resource_mut::<Cracks>();
    cracks.blasts.extend(blasts);
    // `spawns_children`: always for the ported types.
    cracks.children.push((at, pos, chain, crack));
    world.despawn(thing);
    true
}

/// `playsound(SFX_HULL_CREAKING, vary, pressure_affected = FALSE, ignore_walls = TRUE)`.
fn creak(world: &mut World, pos: TilePos, vol: f32) {
    let mut sound = crate::sound::PlaySound::new(pos, SFX_HULL_CREAKING, vol, true);
    sound.pressure_affected = false;
    sound.ignore_walls = true;
    crate::sound::playsound(world, sound);
}

/// The due timers: turf blasts, then the new cracks.
fn propagate(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let (blasts, children) = {
        let mut cracks = world.resource_mut::<Cracks>();
        if cracks.blasts.is_empty() && cracks.children.is_empty() {
            return;
        }
        let (due, wait): (Vec<_>, Vec<_>) = cracks.blasts.drain(..).partition(|b| b.0 <= now);
        cracks.blasts = wait;
        let (kids, wait): (Vec<_>, Vec<_>) = cracks.children.drain(..).partition(|c| c.0 <= now);
        cracks.children = wait;
        (due, kids)
    };
    for (_, tile, severity) in blasts {
        crate::explosions::ex_act::ex_act_turf(world, tile, severity);
    }
    for (_, origin, chain, numbers) in children {
        create_new_cracks(world, origin, chain, numbers);
    }
}

/// `/turf/proc/create_new_cracks` of `origin`.
fn create_new_cracks(world: &mut World, origin: TilePos, mut chain: Vec<TilePos>, n: Weakpoint) {
    if chain.is_empty() {
        chain.push(origin);
        chain.extend(Dir::CARDINALS.map(|d| origin.step(d)));
        chain.retain(|&p| turf_at(world, p).is_some());
    }
    chain.retain(|&p| turf_ok(world, p) == Some(true));
    let mut new = Vec::new();
    while (new.len() as u32) < n.new_weakpoints {
        if chain.is_empty() {
            return;
        }
        let i = world
            .resource_mut::<CombatRng>()
            .range(0, chain.len() as u32 - 1) as usize;
        let at = chain.swap_remove(i);
        if weakpoint_on(world, at) {
            continue;
        }
        let Some(crack) = spawn_weakpoint(world, WEAKPOINT, at) else {
            return;
        };
        // The parent's numbers, in case they were var-edited.
        world.entity_mut(crack).insert(n);
        new.push(at);
    }
    let Some(&at) = new.first() else {
        return;
    };
    let area = world
        .get_resource::<ss13_mapload::Areas>()
        .and_then(|a| a.area_at(at))
        .map(|a| crate::shuttle::area_name(world, a))
        .unwrap_or_default();
    // `notify_ghosts(header = "Weakpoint created", ghost_sound = hit_kick)`.
    let text = format!("A new crack has been spawned in {area}.");
    for ghost in crate::ghost_poll::ghosts(world) {
        crate::tools::tell_mob(world, ghost, Span::GhostAlert, &text);
        if let Some(client) = world
            .get::<crate::server::PlayerMob>(ghost)
            .map(|p| p.client)
        {
            world.write_message(ss13_net::sound::server::SendSound {
                client,
                sound: ss13_shared::protocol::SoundEvent {
                    file: NOTIFY_SOUND.to_owned(),
                    volume: 100.0,
                    speed: 1.0,
                    offset: None,
                },
            });
        }
    }
}

/// `place_weakpoints(weakpoint_amount)` at round start.
// The map json's `bonus_weakpoints` is the map loading's (only `"shuttles"` is read; MetaStation
// has none).
fn place_weakpoints(world: &mut World) {
    if world
        .get_resource::<ss13_mapload::MapLoadPlugin>()
        .is_none()
    {
        return;
    }
    let seed = world.get_resource::<MapSeed>().map_or(0, |s| s.0);
    let mut rng = ss13_mapload::spawner::Rng::new(seed ^ 0x7765_616b);
    let amount = if crate::station_traits::has(world, crate::station_traits::STRUCTURAL_WEAKNESS) {
        rng.range(i64::from(TRAIT_MIN), i64::from(TRAIT_MAX)) as u32
    } else {
        ROUNDSTART
    };
    let mut turfs = suitable_turfs(world, &mut rng);
    let mut placed = 0;
    while placed < amount {
        let Some(pos) = turfs.pop() else {
            break;
        };
        let area = world
            .get_resource::<ss13_mapload::Areas>()
            .and_then(|a| a.area_at(pos))
            .and_then(|a| world.get::<ss13_mapload::DmPower>(a))
            .map(|p| p.path.clone())
            .unwrap_or_default();
        if BLACKLISTED_AREAS.iter().any(|b| is_under(&area, b)) {
            continue;
        }
        spawn_weakpoint(world, WEAKPOINT, pos);
        placed += 1;
    }
    if placed > 0 {
        info!("weakpoints: {placed} placed");
    }
}

/// `find_satchel_suitable_turfs`: station floors that hide what is under them, shuffled.
fn suitable_turfs(world: &mut World, rng: &mut ss13_mapload::spawner::Rng) -> Vec<TilePos> {
    let levels = crate::events::controller::station_levels(world);
    let mut q = world.query_filtered::<(Entity, &TilePos, &DmTurf), With<Turf>>();
    let candidates: Vec<(Entity, TilePos)> = q
        .iter(world)
        .filter(|(_, pos, t)| {
            levels.contains(&pos.z) && t.underfloor_accessibility == UNDERFLOOR_HIDDEN
        })
        .map(|(e, &pos, _)| (e, pos))
        .collect();
    let mut tiles: Vec<TilePos> = candidates
        .into_iter()
        .filter(|&(e, _)| path_of(world, e).is_some_and(|p| is_under(&p, "/turf/open/floor")))
        .map(|(_, pos)| pos)
        .collect();
    tiles.sort_by_key(|p| (p.z, p.y, p.x));
    for i in (1..tiles.len()).rev() {
        let j = rng.range(0, i as i64) as usize;
        tiles.swap(i, j);
    }
    tiles
}

/// `welder_act` and `item_interaction` (duct tape).
fn item_interaction(world: &mut World, actor: Actor, target: Entity) -> bool {
    if !is_weakpoint(world, target) {
        return false;
    }
    let Some(item) = actor.item else {
        return false;
    };
    let name = crate::examine::name_of(world, target);
    if world
        .get::<ss13_mapload::DmItem>(item)
        .is_some_and(|i| is_under(&i.path, STICKY_TAPE))
    {
        if !crate::tools::consume(world, item, 1) {
            return true;
        }
        let tape = crate::examine::name_of(world, item);
        tell(
            world,
            actor.client,
            Span::Notice,
            format!("The {name} is sealed with a little elbow grease and a mound of {tape}."),
        );
        world.despawn(target);
        return true;
    }
    if !matches!(
        crate::tools::tool_of(world, item),
        Some((ToolKind::Welder, _))
    ) {
        return false;
    }
    tell(
        world,
        actor.client,
        Span::Notice,
        format!("You begin to strengthen {name}..."),
    );
    crate::tools::use_tool(
        world,
        actor,
        target,
        SEAL_DS,
        1,
        crate::construction::Job::SealWeakpoint,
    );
    true
}

/// The welder's `use_tool` finished.
pub fn sealed(world: &mut World, action: &crate::tools::DoAfter) {
    if !is_weakpoint(world, action.target) {
        return;
    }
    if !action
        .item
        .is_none_or(|i| crate::tools::consume(world, i, action.amount))
    {
        return;
    }
    let name = crate::examine::name_of(world, action.target);
    tell(
        world,
        action.client,
        Span::Notice,
        format!("The {name} is fully sealed, eliminating the risk of the weakpoint growing."),
    );
    world.despawn(action.target);
}

/// `weakpoint/examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    if !is_weakpoint(world, target) {
        return;
    }
    let name = crate::examine::name_of(world, target);
    lines.push((
        Span::Notice,
        format!("The {name} could be repaired with a welder."),
    ));
    lines.push((
        Span::Warning,
        format!("A strong enough explosion will cause {name} to expand."),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_go_counterclockwise() {
        assert_eq!(turn(Dir::North, 90), Dir::West);
        assert_eq!(turn(Dir::North, 270), Dir::East);
        assert_eq!(turn(Dir::East, 135), Dir::NorthWest);
        assert_eq!(turn(Dir::South, 180), Dir::North);
        assert_eq!(turn(Dir::West, 225), Dir::NorthEast);
    }

    #[test]
    fn big_cracks_reach_further() {
        assert_eq!(Weakpoint::of(WEAKPOINT).crack_length, 8);
        let big = Weakpoint::of(WEAKPOINT_BIG);
        assert_eq!(
            (big.crack_length, big.crack_split_count, big.new_weakpoints),
            (15, 6, 3)
        );
    }
}
