//! Snailpeople (server), after tg `species_types/snail.dm` (`on_species_gain`/`on_species_loss`:
//! the shell), `/obj/item/organ/liver/snail` (`on_mob_insert`/`on_mob_remove`: the slowdown and
//! `lube_walking`) and `datums/elements/lube_walking.dm`.
//!
//! A snail liver slows its owner by 6 (`snail_speed_mod`); resting, the owner crawls 7 faster
//! (`snail_crawl`) and lubes every tile it is on for at least 2 s. A snailperson wears its shell
//! (`/obj/item/storage/backpack/snail`, `TRAIT_NODROP`) on the back when the slot is free;
//! losing the species empties the shell onto the floor and deletes it.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_shared::TilePos;
use ss13_world::{Moved, WorldSystems};

use crate::health::MoveSpeedModifier;
use crate::medical::organs::{Organ, Organs, Slot};
use crate::obj_damage::is_under;

pub const SNAIL_LIVER: &str = "/obj/item/organ/liver/snail";
pub const SNAIL_SHELL: &str = "/obj/item/storage/backpack/snail";
/// `/obj/item/organ/liver/snail::snail_speed_mod`, deciseconds per tile.
const SNAIL_SPEED: f32 = 6.0;
/// `/datum/movespeed_modifier/snail_crawl`.
const SNAIL_CRAWL: f32 = -7.0;
/// `lube_walking`'s `min_time_wet_for`.
const LUBE_SECS: f32 = 2.0;

/// On a mob with a snail liver (`lube_walking` with `require_resting`); `crawling`: the crawl
/// modifier is on (resting).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct SnailLiver {
    pub crawling: bool,
}

pub struct SnailPlugin;

impl Plugin for SnailPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (snail_livers, snail_crawl)
                .chain()
                .after(WorldSystems::Movement),
        );
    }
}

fn add_speed(
    speed: Option<Mut<'_, MoveSpeedModifier>>,
    commands: &mut Commands,
    mob: Entity,
    d: f32,
) {
    match speed {
        Some(mut m) => m.0 += d,
        None => {
            commands.entity(mob).insert(MoveSpeedModifier(d));
        }
    }
}

/// `on_mob_insert`/`on_mob_remove` of the snail liver.
// Cost: only bodies whose organs changed this tick (surgery, species changes).
fn snail_livers(
    mut commands: Commands,
    mut hosts: Query<
        (
            Entity,
            &Organs,
            Option<&SnailLiver>,
            Option<&mut MoveSpeedModifier>,
        ),
        Changed<Organs>,
    >,
    organ: Query<&Organ>,
) {
    for (mob, owned, snail, speed) in &mut hosts {
        let has = owned
            .iter()
            .filter_map(|o| organ.get(o).ok())
            .any(|o| o.slot == Slot::Liver && is_under(&o.path, SNAIL_LIVER));
        let delta = match (has, snail) {
            (true, None) => {
                commands.entity(mob).insert(SnailLiver::default());
                SNAIL_SPEED
            }
            (false, Some(s)) => {
                commands.entity(mob).remove::<SnailLiver>();
                -SNAIL_SPEED - if s.crawling { SNAIL_CRAWL } else { 0.0 }
            }
            _ => continue,
        };
        add_speed(speed, &mut commands, mob, delta);
    }
}

/// `lube_walking`: `on_resting_changed` and `lubricate` on every step while crawling.
// Cost: one pass over the snail-livered mobs (rarely any) and a component check per step.
fn snail_crawl(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    let snails: Vec<(Entity, bool, bool)> = world
        .query::<(Entity, &SnailLiver, Option<&crate::rest::Rest>)>()
        .iter(world)
        .map(|(e, s, r)| (e, s.crawling, r.is_some_and(|r| r.resting)))
        .collect();
    for (mob, crawling, resting) in snails {
        if crawling == resting {
            continue;
        }
        // Lying down lubes the tile first; on no turf there is no crawl.
        let crawl = resting && lubricate(world, mob);
        if crawl == crawling {
            continue;
        }
        if let Some(mut s) = world.get_mut::<SnailLiver>(mob) {
            s.crawling = crawl;
        }
        let d = if crawl { SNAIL_CRAWL } else { -SNAIL_CRAWL };
        let current = world.get::<MoveSpeedModifier>(mob).map_or(0.0, |m| m.0);
        world.entity_mut(mob).insert(MoveSpeedModifier(current + d));
    }
    let moved: Vec<Entity> = cursor
        .read(world.resource::<Messages<Moved>>())
        .map(|m| m.entity)
        .collect();
    for mob in moved {
        if world.get::<SnailLiver>(mob).is_some_and(|s| s.crawling) {
            lubricate(world, mob);
        }
    }
}

/// `lubricate`: `MakeSlippery(TURF_WET_LUBE, min_wet_time = 2 SECONDS)` under the mob.
fn lubricate(world: &mut World, mob: Entity) -> bool {
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return false;
    };
    crate::janitor::make_slippery(world, pos, crate::janitor::TURF_WET_LUBE, LUBE_SECS, 0.0);
    true
}

/// `/datum/species/snail/on_species_gain`: the shell onto a free back slot
/// (`equip_to_slot_or_del`: an occupied one keeps its bag).
pub fn gain_shell(world: &mut World, mob: Entity) {
    if world
        .get::<crate::inventory::Inventory>(mob)
        .is_none_or(|i| i.back.is_some())
    {
        return;
    }
    let Some(shell) = crate::construction::spawn_detached(world, SNAIL_SHELL) else {
        warn!("snail: no prototype for {SNAIL_SHELL}");
        return;
    };
    world.entity_mut(shell).insert((
        ss13_net::server::Networked,
        crate::inventory::CarriedBy(mob),
        crate::inventory::NoDrop,
    ));
    if let Some(mut inventory) = world.get_mut::<crate::inventory::Inventory>(mob) {
        inventory.back = Some(shell);
    }
}

/// `/datum/species/snail/on_species_loss`: the shell empties onto the floor and is deleted.
pub fn lose_shell(world: &mut World, mob: Entity) {
    let Some(shell) = world
        .get::<crate::inventory::Inventory>(mob)
        .and_then(|i| i.back)
        .filter(|&b| {
            world
                .get::<ss13_mapload::DmItem>(b)
                .is_some_and(|i| is_under(&i.path, SNAIL_SHELL))
        })
    else {
        return;
    };
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::storage::remove_all(world, shell, pos);
    }
    if let Some(mut inventory) = world.get_mut::<crate::inventory::Inventory>(mob) {
        inventory.back = None;
    }
    world.despawn(shell);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snail_livers_slow_and_crawl() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Moved>()
            .add_plugins(SnailPlugin);
        let world = app.world_mut();
        let mob = world
            .spawn((MoveSpeedModifier(0.0), crate::rest::Rest::default()))
            .id();
        // Another organ keeps `Organs` on the body when the liver goes.
        for path in ["/obj/item/organ/heart", SNAIL_LIVER] {
            let organ = crate::medical::organs::spawn_organ(world, path).unwrap();
            world
                .entity_mut(organ)
                .insert(crate::medical::organs::OrganOf(mob));
        }
        let liver = crate::medical::organs::organ(world, mob, Slot::Liver).unwrap();
        app.update();
        let speed = |app: &App| app.world().get::<MoveSpeedModifier>(mob).unwrap().0;
        assert_eq!(speed(&app), SNAIL_SPEED);
        // Resting, off any turf: no crawl.
        app.world_mut()
            .get_mut::<crate::rest::Rest>(mob)
            .unwrap()
            .resting = true;
        app.update();
        assert_eq!(speed(&app), SNAIL_SPEED);
        // The liver out: back to normal.
        app.world_mut().despawn(liver);
        app.update();
        assert!(app.world().get::<SnailLiver>(mob).is_none());
        assert_eq!(speed(&app), 0.0);
    }
}
