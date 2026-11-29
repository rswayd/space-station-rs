//! The basilisk's overheat (server), after tg `basilisk.dm` and `basilisk_overheat.dm`: a hot
//! hit — a heating temperature beam, any other burn projectile with damage, a welder, a step
//! into lava — fires it up for 3 minutes (`/datum/status_effect/basilisk_overheat`): fully
//! healed, `basilisk_alert`, 18 faster (`multiplicative_slowdown = -18`) and shooting 40 brute
//! energy blasts (`/obj/projectile/basilisk_hot`). Death, a splash (touch or vapour) of water,
//! firefighting foam, cryoxadone, frost oil or ice, or a cold temperature beam cools it down:
//! "seems to have cooled down" and a puff of smoke.
// shortcut: the puff is the quick smoke (1 s) for tg's 2 s `lifetime`.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use super::abilities::{alive, capitalize, name, now, visible};
use crate::health::{Health, MoveSpeedModifier, Stat};

pub const BASILISK: &str = "/mob/living/basic/mining/basilisk";
const HOT_BLAST: &str = "/obj/projectile/basilisk_hot";
/// `basilisk_overheat` `duration`; its movespeed modifier.
const OVERHEAT_SECS: f64 = 180.0;
const OVERHEAT_SPEEDUP: f32 = -18.0;
/// `/obj/projectile/basilisk_hot`: 40 brute.
const HOT_DAMAGE: f32 = 40.0;
/// The `/obj/projectile/temp` subtypes with a positive `temperature` (the rest cool).
const HOT_BEAMS: [&str; 3] = [
    "/obj/projectile/temp/watcher/magma_wing",
    "/obj/projectile/temp/hot",
    "/obj/projectile/temp/pyro",
];
const TEMP_BEAM: &str = "/obj/projectile/temp";
/// `chilling_reagents`.
pub const CHILLING: [&str; 5] = [
    "/datum/reagent/medicine/cryoxadone",
    "/datum/reagent/firefighting_foam",
    "/datum/reagent/consumable/frostoil",
    "/datum/reagent/consumable/ice",
    "/datum/reagent/water",
];
const LAVA: &str = "/turf/open/lava";

/// A basilisk; `until`: overheated until then.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Basilisk {
    pub until: Option<f64>,
}

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    app.add_click_handler(ClickPhase::HeldOnTarget, 1516, |w, c| {
        c.held.is_some_and(|h| welded(w, c.target, h))
    });
    app.add_systems(
        Update,
        (lava_steps, overheats)
            .run_if(any_with_component::<Basilisk>)
            .before(crate::health::HealthSystems),
    );
}

pub(super) fn attach(world: &mut World, mob: Entity, path: &str) {
    if is_under(path, BASILISK) {
        world.entity_mut(mob).insert(Basilisk::default());
    }
}

pub fn overheated(world: &World, mob: Entity) -> bool {
    world
        .get::<Basilisk>(mob)
        .is_some_and(|b| b.until.is_some())
}

/// `heat_up`: conscious and not yet overheated.
pub fn heat_up(world: &mut World, mob: Entity) {
    if world.get::<Basilisk>(mob).is_none() || overheated(world, mob) || !alive(world, mob) {
        return;
    }
    let now = now(world);
    world.entity_mut(mob).insert(Basilisk {
        until: Some(now + OVERHEAT_SECS),
    });
    if let Some(&at) = world.get::<TilePos>(mob) {
        let who = capitalize(&name(world, mob));
        visible(world, at, Span::Warning, format!("{who} разгорается!"));
    }
    // `fully_heal()`.
    if let Some(healed) = world.get::<Health>(mob).map(Health::healed) {
        world.entity_mut(mob).insert(healed);
    }
    set_living_state(world, mob, "basilisk_alert");
    add_speed(world, mob, OVERHEAT_SPEEDUP);
    if let Some(mut ranged) = world.get_mut::<crate::mobs::ranged::RangedAttacks>(mob) {
        ranged.projectile = hot_blast();
    }
}

/// `basilisk_overheat/on_remove`.
pub fn cool_down(world: &mut World, mob: Entity) {
    if !overheated(world, mob) {
        return;
    }
    world.entity_mut(mob).insert(Basilisk { until: None });
    let living = world
        .get::<crate::mobs::BasicMob>(mob)
        .map(|b| b.def.icon_living.clone());
    if let Some(state) = living {
        set_living_state(world, mob, &state);
    }
    add_speed(world, mob, -OVERHEAT_SPEEDUP);
    if let Some(mut ranged) = world.get_mut::<crate::mobs::ranged::RangedAttacks>(mob) {
        ranged.projectile =
            crate::mobs::ranged::watcher_blast("/obj/projectile/temp/watcher", 10.0);
    }
    if !alive(world, mob) {
        return;
    }
    if let Some(&at) = world.get::<TilePos>(mob) {
        let who = capitalize(&name(world, mob));
        visible(world, at, Span::Notice, format!("{who}, похоже, остывает."));
        crate::effects::smoke::do_smoke(
            world,
            0,
            at,
            Some(1),
            crate::effects::smoke::SmokeKind::Quick,
        );
    }
}

/// `basilisk/bullet_act` and `basilisk_overheat/on_shot`: projectile `path` hit it.
pub fn shot(world: &mut World, mob: Entity, path: &str, damage: f32, damage_type: &str) {
    if world.get::<Basilisk>(mob).is_none() {
        return;
    }
    if is_under(path, TEMP_BEAM) {
        if HOT_BEAMS.iter().any(|p| is_under(path, p)) {
            heat_up(world, mob);
        } else {
            cool_down(world, mob);
        }
        return;
    }
    if damage > 0.0 && damage_type == "burn" {
        heat_up(world, mob);
    }
}

/// `basilisk/welder_act`: "Who would do this?" The click goes on.
pub fn welded(world: &mut World, mob: Entity, tool: Entity) -> bool {
    if world.get::<Basilisk>(mob).is_some()
        && crate::tools::tool_of(world, tool).is_some_and(|t| t.0 == crate::tools::ToolKind::Welder)
    {
        heat_up(world, mob);
    }
    false
}

/// `/obj/projectile/basilisk_hot` with the `/obj/projectile` defaults.
fn hot_blast() -> ss13_mapload::ProjectileData {
    ss13_mapload::ProjectileData {
        damage_type: "brute".to_owned(),
        armor_flag: "bullet".to_owned(),
        ..crate::mobs::ranged::watcher_blast(HOT_BLAST, HOT_DAMAGE)
    }
}

fn set_living_state(world: &mut World, mob: Entity, state: &str) {
    let Some(icon) = world
        .get::<crate::mobs::BasicMob>(mob)
        .map(|b| b.def.icon.clone())
    else {
        return;
    };
    if let Some(mut b) = world.get_mut::<crate::mobs::BasicMob>(mob) {
        b.icon_living = state.to_owned();
    }
    if alive(world, mob) {
        crate::mobs::set_icon_state(world, mob, &icon, state);
    }
}

fn add_speed(world: &mut World, mob: Entity, delta: f32) {
    let current = world.get::<MoveSpeedModifier>(mob).map_or(0.0, |m| m.0);
    world
        .entity_mut(mob)
        .insert(MoveSpeedModifier(current + delta));
}

/// `check_lava` on `COMSIG_MOVABLE_MOVED`: plain lava (`TRAIT_LAVA_IMMUNE` lava) heats it.
// Cost: per tick, the basilisks that moved.
fn lava_steps(
    world: &mut World,
    moved: &mut QueryState<(Entity, &TilePos), (With<Basilisk>, Changed<TilePos>)>,
) {
    let stepped: Vec<(Entity, TilePos)> = moved.iter(world).map(|(e, p)| (e, *p)).collect();
    for (mob, pos) in stepped {
        let lava = crate::construction::turf_at(world, pos)
            .and_then(|t| crate::construction::path_of(world, t))
            .is_some_and(|p| is_under(&p, LAVA) && !p.contains("plasma"));
        if lava {
            heat_up(world, mob);
        }
    }
}

/// The 3 minutes run out; death cools it at once.
fn overheats(world: &mut World) {
    let now = now(world);
    let done: Vec<Entity> = world
        .query::<(Entity, &Basilisk, &Stat)>()
        .iter(world)
        .filter(|(_, b, s)| {
            b.until.is_some_and(|t| now >= t) || (b.until.is_some() && **s == Stat::Dead)
        })
        .map(|(e, _, _)| e)
        .collect();
    for mob in done {
        cool_down(world, mob);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_beams_and_burns_heat_cold_beams_cool() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let mob = world.spawn((Basilisk::default(), Stat::Conscious)).id();
        shot(
            &mut world,
            mob,
            "/obj/projectile/temp/watcher",
            10.0,
            "burn",
        );
        assert!(!overheated(&world, mob), "a freezing blast is cold");
        shot(&mut world, mob, "/obj/projectile/beam/laser", 20.0, "burn");
        assert!(overheated(&world, mob));
        shot(&mut world, mob, "/obj/projectile/temp/cryo", 0.0, "burn");
        assert!(!overheated(&world, mob));
        shot(&mut world, mob, "/obj/projectile/bullet", 20.0, "brute");
        assert!(!overheated(&world, mob));
    }
}
