//! Digging sand, basalt and snow (server), after tg `/turf/open/misc/asteroid`
//! (`code/game/turfs/open/asteroid.dm`).
//!
//! - A shovel or a mining tool on such a floor, by a user standing on a turf, digs it in a
//!   `use_tool` of 4 s (`getDug`): the floor breaks (`break_tile`, its `asteroid_dug` look) and
//!   drops 5 of its `dig_result` (sand, basalt sand, snow) and, at `worm_chance`, a worm. A dug
//!   floor (broken, or mapped `dug`) is "already excavated!".
//! - A mining satchel on such a floor takes the ore lying there.
// shortcut: dug basalt keeps its glow (basalt light is not ported) and is not refilled by ash
// storms (`GLOB.dug_up_basalt`, the weather's part).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mining::{DmDiggable, WORM};
use ss13_mapload::{DmItem, DmOre, DmTool};
use ss13_shared::TilePos;
use ss13_world::SpatialIndex;

use super::rocks::MiningJob;
use crate::construction::Job;
use crate::tools::{Actor, DoAfter, use_tool};

/// `DIG_SHEET_AMOUNT`.
const DIG_SHEET_AMOUNT: u32 = 5;
/// `use_tool(src, user, 4 SECONDS)`, deciseconds.
const DIG_DS: f32 = 40.0;
const ORE_BAG: &str = "/obj/item/storage/bag/ore";

/// `can_dig(user)`: not dug yet; else the balloon.
fn can_dig(world: &mut World, mob: Entity, turf: Entity) -> bool {
    let dug = world.get::<DmDiggable>(turf).is_some_and(|d| d.dug)
        || world
            .get::<crate::turf_damage::TurfDamaged>(turf)
            .is_some_and(|d| d.broken);
    if dug {
        crate::balloon::balloon_alert(world, mob, turf, "already excavated!");
    }
    !dug
}

/// `/turf/open/misc/asteroid/item_interaction`. True when handled.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    if world.get::<DmDiggable>(target).is_none() {
        return false;
    }
    let Some(&pos) = world.get::<TilePos>(target) else {
        return false;
    };
    if world
        .get::<DmItem>(held)
        .is_some_and(|i| is_under(&i.path, ORE_BAG))
    {
        let ores: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied()
            .filter(|&e| world.get::<DmOre>(e).is_some())
            .collect();
        for ore in ores {
            crate::storage::attempt_insert(world, ore, held, Some(mob), true);
        }
        return true;
    }
    let Some(behaviour) = world.get::<DmTool>(held).map(|t| t.behaviour.clone()) else {
        return false;
    };
    let mining = behaviour == "mining";
    if !mining && behaviour != "shovel" {
        return false;
    }
    if !can_dig(world, mob, target) {
        return true;
    }
    // `isturf(user.loc)`.
    if world.get::<TilePos>(mob).is_none() {
        return true;
    }
    crate::balloon::balloon_alert(world, mob, target, "digging...");
    let mut delay = DIG_DS;
    if mining {
        // `use_tool`'s `TOOL_MINING` part.
        super::rocks::journeyman_pulse(world, mob, held);
        delay *= super::rocks::mining_speed(world, mob);
    }
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    use_tool(
        world,
        actor,
        target,
        delay,
        0,
        Job::Mining(MiningJob::DigFloor),
    );
    true
}

/// The end of the dig: `can_dig` again, then `getDug`.
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter) {
    let turf = action.target;
    let Some(dig) = world.get::<DmDiggable>(turf).cloned() else {
        return;
    };
    if !can_dig(world, mob, turf) {
        return;
    }
    let pos = action.target_pos;
    if !crate::turf_damage::break_tile(world, pos) {
        return;
    }
    if !dig.dig_result.is_empty() {
        crate::construction::spawn_stack(world, &dig.dig_result, pos, DIG_SHEET_AMOUNT);
    }
    if world
        .resource_mut::<crate::combat::CombatRng>()
        .chance(dig.worm_chance)
    {
        crate::construction::spawn_obj(world, WORM, pos);
    }
}
