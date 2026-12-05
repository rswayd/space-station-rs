//! The anomaly cores' own `signal()` (`code/modules/research/anomaly/anomaly_core.dm`): a core
//! pulsed in an assembly (its `activate()`, after its `activation_cooldown`) does its anomaly's
//! trick around itself instead of sending a radio signal.
//!
//! - Pyroclastic: a fireball sound and a hotspot on every tile within 1.
//! - Gravitational: loose objects and the mobs without magboots within 2 step towards it.
//! - Flux: a tesla zap of 10 kJ (cutoff 5 kJ) that hurts mobs and objects and powers coils.
//! - Bluespace: the core (or the assembly holding it) blinks up to 4 tiles away.
//! - Vortex: a small vortex pulse on the tiles within 1 (pulled, blasted).
//! - Bioscrambler: the carbons within 1 are bioscrambled.
//! - Hallucination: a hallucination pulse (radius 2, 20 s, up to 60 s).
//! - Dimensional: a random dimensional theme over the tiles within 1.
//! - Ectoplasm: a haunting outburst (items within 2 haunted at 33% for 30 s).
//! - Weather: a lightning strike on a random open tile within 2, a second later.
//!
//! Cost: only when a core is pulsed (an assembly's cooldown apart); a few tiles each.
//
// shortcut: a bluespace core in a sealed MODsuit does not take the wearer along
// (`LOOSE_CONTAINER_INCLUDE_SEALED_MODSUIT`); no `circle_wave` or telegraphing visuals; the
// lightning hits objects without their energy armour (not converted).

use bevy::prelude::*;
use ss13_mapload::{DmItem, DmObj, Turf};
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_world::SpatialIndex;

use super::{AnomalyKind, EventRng, anchored, loose_obj, severity_of, step_towards};
use crate::construction::{path_of, turf_at};
use crate::health::{DamageType, Health};
use crate::inventory::CarriedBy;
use crate::medical::organs::OrganHost;
use crate::obj_damage::is_under;

/// `/obj/item/assembly` `activation_cooldown` (3 s) as the core types set it.
pub fn activation_cooldown(kind: AnomalyKind) -> f64 {
    match kind {
        AnomalyKind::Bluespace | AnomalyKind::Dimensional => 15.0,
        AnomalyKind::Vortex => 5.0,
        AnomalyKind::Bioscrambler | AnomalyKind::Hallucination => 10.0,
        AnomalyKind::Ectoplasm => 60.0,
        AnomalyKind::Flux | AnomalyKind::Grav | AnomalyKind::Pyro | AnomalyKind::Weather => 3.0,
    }
}

/// `signal()` of the core `core` of `kind`.
pub fn signal(world: &mut World, core: Entity, kind: AnomalyKind) {
    let Some(pos) = crate::explosions::turf_of(world, core) else {
        return;
    };
    match kind {
        AnomalyKind::Pyro => pyro(world, pos),
        AnomalyKind::Grav => grav(world, core, pos),
        AnomalyKind::Flux => crate::power::tesla::tesla_zap(
            world,
            core,
            pos,
            0,
            10_000.0,
            5_000.0,
            crate::power::supermatter::ZAP_MOB_DAMAGE
                | crate::power::supermatter::ZAP_OBJ_DAMAGE
                | crate::power::accumulator::ZAP_GENERATES_POWER,
            &mut Vec::new(),
            0,
        ),
        AnomalyKind::Bluespace => bluespace(world, core),
        AnomalyKind::Vortex => vortex(world, core, pos),
        AnomalyKind::Bioscrambler => {
            // `for(var/mob/living/carbon/nearby in hearers(1, get_turf(src)))`.
            let name = crate::chem::name_of(world, core);
            let near: Vec<Entity> = crate::grenades::hearers(world, pos, 1)
                .into_iter()
                .filter(|&m| world.get::<OrganHost>(m).is_some())
                .collect();
            for mob in near {
                super::exotic::bioscramble(world, mob, &name);
            }
        }
        AnomalyKind::Hallucination => {
            crate::hallucination::hallucination_pulse(world, pos, 2, 20.0, 60.0, &[]);
        }
        AnomalyKind::Dimensional => {
            let i = world
                .resource_mut::<EventRng>()
                .0
                .range(0, super::exotic::THEMES.len() as i64 - 1) as usize;
            for at in tiles_around(world, pos, 1) {
                super::exotic::apply_theme(world, &super::exotic::THEMES[i], at);
            }
        }
        AnomalyKind::Ectoplasm => super::exotic::haunt_outburst(world, pos, 2, 33.0, 30.0),
        AnomalyKind::Weather => weather(world, core, pos),
    }
}

/// `RANGE_TURFS(range, center)` within the map.
fn tiles_around(world: &World, center: TilePos, range: i32) -> Vec<TilePos> {
    let index = world.resource::<SpatialIndex>();
    let mut out = Vec::new();
    for dy in -range..=range {
        for dx in -range..=range {
            let at = TilePos::new(center.x + dx, center.y + dy, center.z);
            if index.in_bounds(at) {
                out.push(at);
            }
        }
    }
    out
}

/// `/obj/effect/hotspot` defaults (`volume`).
const HOTSPOT_VOLUME: f64 = 125.0;

/// The pyroclastic core: `new /obj/effect/hotspot(turf)` around it.
fn pyro(world: &mut World, pos: TilePos) {
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, "sound/effects/magic/fireball.ogg", 100.0, true),
    );
    let tiles = tiles_around(world, pos, 1);
    if let Some(mut atmos) = world.get_resource_mut::<ss13_atmos::Atmos>() {
        for at in tiles {
            atmos.new_hotspot(
                at,
                HOTSPOT_VOLUME,
                ss13_atmos::reactions::FIRE_MINIMUM_TEMPERATURE_TO_EXIST,
            );
        }
    }
}

/// The gravitational core: `orange(2)` loose objects and the mobs that do not negate gravity
/// step towards it.
fn grav(world: &mut World, core: Entity, pos: TilePos) {
    let near: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .in_radius(pos, 2)
        .filter(|&t| t != core && world.get::<Turf>(t).is_none())
        .collect();
    for &t in &near {
        if loose_obj(world, t) {
            step_towards(world, t, pos);
        }
    }
    for &t in &near {
        if world.get::<Health>(t).is_some() && !crate::spacemove::negates_gravity(world, t) {
            step_towards(world, t, pos);
        }
    }
}

/// The bluespace core: `get_loose_container` (the assembly holder it is in, else itself)
/// blinks up to 4 tiles away, out of a hand or a bag.
fn bluespace(world: &mut World, core: Entity) {
    use crate::assemblies::server::{Assembly, Attached};
    let loose = match world.get::<Assembly>(core).map(|a| a.attached) {
        Some(Attached::Holder(holder)) => holder,
        _ => core,
    };
    let Some(pos) = crate::explosions::turf_of(world, loose) else {
        return;
    };
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, "sound/effects/magic/blink.ogg", 100.0, true),
    );
    let Some(dest) = crate::events::wormholes::teleport_turf(world, pos, 4) else {
        return;
    };
    if world.get::<CarriedBy>(loose).is_some() {
        crate::inventory::put_down(world, loose, dest);
    } else if world.get::<crate::storage::StoredIn>(loose).is_some() {
        crate::storage::take_out(world, loose, dest);
    } else {
        world.entity_mut(loose).insert(dest);
    }
}

/// The vortex core's pulse: on each tile within 1, a force of `rand(EXPLODE_NONE,
/// EXPLODE_HEAVY)`; 33% of the time what is there is pulled a step closer (anchored objects
/// are blasted instead), 25% of the time the tile is blasted.
fn vortex(world: &mut World, core: Entity, pos: TilePos) {
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, "sound/effects/bamf.ogg", 100.0, true),
    );
    for at in tiles_around(world, pos, 1) {
        let (force, pull, destroy) = {
            let rng = &mut world.resource_mut::<EventRng>().0;
            let force = rng.range(0, 2) as u32;
            (force, rng.prob(33.0), rng.prob(25.0))
        };
        let severity = severity_of(force);
        if pull {
            let here: Vec<Entity> = world
                .resource::<SpatialIndex>()
                .on_tile(at)
                .iter()
                .copied()
                .filter(|&t| t != core && world.get::<Turf>(t).is_none())
                .collect();
            for &t in &here {
                let obj = (world.get::<DmObj>(t).is_some() || world.get::<DmItem>(t).is_some())
                    && world.get::<Health>(t).is_none()
                    && world.get::<CarriedBy>(t).is_none()
                    && path_of(world, t).is_none_or(|p| !is_under(&p, super::EFFECT));
                if !obj {
                    continue;
                }
                if anchored(world, t) {
                    if let Some(severity) = severity {
                        crate::explosions::queue_movables(world, &[t], severity);
                    }
                } else {
                    step_towards(world, t, pos);
                }
            }
            for &t in &here {
                if world.get::<Health>(t).is_some() {
                    step_towards(world, t, pos);
                }
            }
        }
        if destroy && let Some(severity) = severity {
            crate::explosions::queue_turfs(world, &[at], severity);
        }
    }
}

/// The weather core: a random open tile within 2 is struck a second later.
fn weather(world: &mut World, core: Entity, pos: TilePos) {
    let open: Vec<TilePos> = tiles_around(world, pos, 2)
        .into_iter()
        .filter(|&at| {
            turf_at(world, at)
                .and_then(|t| path_of(world, t))
                .is_some_and(|p| is_under(&p, "/turf/open"))
        })
        .collect();
    let Some(&target) = world.resource_mut::<EventRng>().pick(&open) else {
        return;
    };
    crate::hallucination::later(world, 1.0, move |world| strike(world, core, target));
}

/// `strike(target)`: the bolt's sound; the living there are shocked (20, tesla, no stun), the
/// objects take 15 burn.
fn strike(world: &mut World, core: Entity, target: TilePos) {
    use crate::wires::shock_flags::{SHOCK_NOSTUN, SHOCK_TESLA};
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(target, "sound/effects/magic/lightningbolt.ogg", 66.0, true),
    );
    let here: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .on_tile(target)
        .iter()
        .copied()
        .collect();
    for &mob in &here {
        if world.get::<Health>(mob).is_none() {
            continue;
        }
        crate::tools::tell_mob(
            world,
            mob,
            Span::UserDanger,
            "You've been struck by lightning!",
        );
        let source = if world.get_entity(core).is_ok() {
            core
        } else {
            mob
        };
        let siemens = crate::electric_chair::gloves_siemens(world, mob);
        crate::wires::electrocute_act_with(
            world,
            mob,
            20.0,
            source,
            siemens,
            SHOCK_TESLA | SHOCK_NOSTUN,
        );
    }
    for &obj in &here {
        if world.get_entity(obj).is_ok() && world.get::<DmObj>(obj).is_some() {
            crate::obj_damage::take_damage_armor(world, obj, 15.0, DamageType::Burn, 0.0);
        }
    }
}
