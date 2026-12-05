//! Uplink bundles (server), after tg `code/modules/uplink/uplink_items/bundle.dm` and
//! `code/game/objects/structures/crates_lockers/crates/syndicrate.dm`.
//!
//! - "Random Item" (`bundles_tc/random`) buys, at its own price, a random catalog item that the
//!   uplink could buy right now (`can_purchase_item`); the random item itself is not logged.
//! - The surplus crates (`bundles_tc/surplus`, `/united`) come down on the buyer's tile in
//!   BandaStation's syndicate portal (`crate::cargo::supplypod::launch_syndicate`), filled with
//!   random catalog items sold to the uplink (`check_if_restricted`), each pick kept with its
//!   `surplus` chance while it fits the crate's worth (40 TC, the united one 100 TC). The crate
//!   and every item in it are logged, the items as "Surplus Item: <name>" for 0 TC.
//! - The united crate ([`Syndicrate`]) arrives locked and empty: only a syndicrate key used on it
//!   makes its contents and unlocks it (the key is used up); until then nothing unlocks it
//!   (`togglelock` does nothing, `crate::closets::kinds::lock_blocked`) and every hit of at least
//!   `DAMAGE_PRECISION` has a 25% chance to set off its anti-tamper explosion (heavy 1, light 2,
//!   flash 2).
//! - The syndi-kits share one stock per uplink, so do both surplus crates and the key
//!   (`UPLINK_SHARED_STOCK_KITS`, `UPLINK_SHARED_STOCK_SURPLUS`, `crate::antag::uplink`).

use bevy::prelude::*;
use ss13_mapload::DmObj;
use ss13_mapload::antag::UplinkItemDef;
use ss13_mapload::fidelity::is_under;
use ss13_net::server::Networked;
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, Span};

use super::uplink::{
    BuyReject, PurchaseLog, Uplink, UplinkCatalog, can_purchase_item, check_if_restricted,
    purchase, spawn_template,
};
use crate::combat::CombatRng;
use crate::storage::{Stored, StoredIn};

pub const RANDOM_ITEM: &str = "/datum/uplink_item/bundles_tc/random";
pub const SURPLUS_ITEM: &str = "/datum/uplink_item/bundles_tc/surplus";
const UNITED_SURPLUS_ITEM: &str = "/datum/uplink_item/bundles_tc/surplus/united";
pub const SYNDICRATE: &str = "/obj/structure/closet/crate/secure/syndicrate";
const SYNDICRATE_KEY: &str = "/obj/item/syndicrate_key";
/// `crate_tc_value` of the surplus crate and of the united one.
const SURPLUS_TC: u32 = 40;
const UNITED_SURPLUS_TC: u32 = 100;
/// tg `DAMAGE_PRECISION`.
const DAMAGE_PRECISION: f32 = 0.1;
/// `syndicrate/take_damage`: `if(prob(75)) return ..()`.
const SAFE_HIT_CHANCE: f32 = 75.0;
const KEY_SOUND: &str = "sound/machines/airlock/boltsup.ogg";

/// `/obj/structure/closet/crate/secure/syndicrate`'s `created_items` and `unlock_contents`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Syndicrate {
    pub created_items: bool,
    /// Item types the key makes inside.
    pub unlock_contents: Vec<String>,
}

/// `bundles_tc/random/purchase`: one of the catalog items `can_purchase_item` allows (not this
/// one, the contractor's only with a contractor hub, as `can_be_bought`), bought through
/// `purchase_item`. Nothing to pick: nothing happens. Returns what was bought, else the device.
pub fn buy_random(world: &mut World, user: Entity, device: Entity) -> Result<Entity, BuyReject> {
    let uplink = world
        .get::<Uplink>(device)
        .cloned()
        .ok_or(BuyReject::NoUplink)?;
    let hub = world
        .get::<super::contractor::ContractorHub>(uplink.owner)
        .is_some();
    let items: Vec<UplinkItemDef> = {
        let catalog = world.resource::<UplinkCatalog>();
        catalog
            .data
            .uplink_items
            .iter()
            .filter(|i| i.path != RANDOM_ITEM && catalog.has_template(&i.item))
            .filter(|i| hub || !is_under(&i.path, super::contractor::SHOP_ROOT))
            .cloned()
            .collect()
    };
    let possible: Vec<String> = items
        .into_iter()
        .filter(|i| can_purchase_item(world, &uplink, i))
        .map(|i| i.path)
        .collect();
    if possible.is_empty() {
        return Ok(device);
    }
    let pick = world
        .get_resource_or_init::<CombatRng>()
        .range(0, possible.len() as u32 - 1) as usize;
    info!(
        "uplink: {user} purchased a random uplink item with {} telecrystals remaining",
        uplink.telecrystals
    );
    purchase(world, user, device, &possible[pick])
}

/// `generate_possible_items`: catalog items other than `this`, sold to `uplink`
/// (`check_if_restricted`, the contractor's only with a hub) and with a `surplus` chance.
fn possible_items(world: &World, uplink: &Uplink, this: &str) -> Vec<(String, u32, u32)> {
    let hub = world
        .get::<super::contractor::ContractorHub>(uplink.owner)
        .is_some();
    let catalog = world.resource::<UplinkCatalog>();
    catalog
        .data
        .uplink_items
        .iter()
        .filter(|i| i.path != this && i.surplus > 0 && catalog.has_template(&i.item))
        .filter(|i| hub || !is_under(&i.path, super::contractor::SHOP_ROOT))
        .filter(|i| check_if_restricted(uplink, i))
        .map(|i| (i.item.clone(), i.cost, i.surplus))
        .collect()
}

/// `fill_crate`: random picks of `possible` (item, cost, surplus) until `budget` is spent; a
/// pick is dropped with `100 - surplus` percent or when it costs more than is left.
// tg loops forever when nothing left fits the budget; here the fill stops then.
pub fn fill(possible: &[(String, u32, u32)], mut budget: u32, rng: &mut CombatRng) -> Vec<String> {
    let mut out = Vec::new();
    while budget > 0
        && possible
            .iter()
            .any(|(_, cost, surplus)| *surplus > 0 && *cost > 0 && *cost <= budget)
    {
        let (item, cost, surplus) = &possible[rng.range(0, possible.len() as u32 - 1) as usize];
        if rng.chance(100.0 - *surplus as f32) || budget < *cost {
            continue;
        }
        budget -= cost;
        out.push(item.clone());
    }
    out
}

/// `bundles_tc/surplus/spawn_item`: the crate of `item` (`crate_type`), filled (the united one
/// keeps its contents for the key), sent to `user`'s tile in the syndicate portal. Returns the
/// crate, still out of the world until the portal opens.
pub fn spawn_crate(
    world: &mut World,
    user: Entity,
    uplink: &Uplink,
    item: &UplinkItemDef,
) -> Option<Entity> {
    let pos = crate::explosions::turf_of(world, user)?;
    let crate_entity = spawn_template(world, &item.item)?;
    crate::closets::kinds::make_closet(world, crate_entity);
    let budget = if item.path == UNITED_SURPLUS_ITEM {
        UNITED_SURPLUS_TC
    } else {
        SURPLUS_TC
    };
    let possible = possible_items(world, uplink, &item.path);
    let picks = fill(
        &possible,
        budget,
        &mut world.get_resource_or_init::<CombatRng>(),
    );
    if is_under(&item.item, SYNDICRATE) {
        world.entity_mut(crate_entity).insert(Syndicrate {
            created_items: false,
            unlock_contents: picks,
        });
    } else {
        for path in &picks {
            put_inside(world, crate_entity, path);
        }
    }
    crate::cargo::supplypod::launch_syndicate(
        world,
        pos,
        crate::cargo::supplypod::PodCargo::Things(vec![crate_entity]),
    );
    Some(crate_entity)
}

/// `new item_path(crate)`.
fn put_inside(world: &mut World, crate_entity: Entity, path: &str) {
    let Some(item) = spawn_template(world, path) else {
        return;
    };
    world
        .entity_mut(item)
        .insert((Networked, StoredIn(crate_entity)));
    crate::storage::finish_item(world, item, 1);
}

/// `bundles_tc/surplus/log_purchase`'s entries for the loot: one per type, "Surplus Item: <the
/// uplink item's name>" for 0 TC.
// tg looks the loot's type up in `uplink_items_by_type`, keyed by uplink item types, so it
// always falls back to the loot's own name; the uplink item's name is what was meant.
pub fn log_loot(world: &mut World, owner: Entity, crate_entity: Entity) {
    let loot: Vec<Entity> = world
        .get::<Stored>(crate_entity)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    let w: &World = world;
    let names: Vec<String> = loot
        .into_iter()
        .map(|item| {
            let path = w
                .get::<ss13_mapload::DmItem>(item)
                .map(|i| i.path.clone())
                .unwrap_or_default();
            w.resource::<UplinkCatalog>()
                .data
                .uplink_items
                .iter()
                .find(|i| i.item == path)
                .map_or_else(|| crate::security::name_of(w, item), |i| i.name.clone())
        })
        .collect();
    let Some(mut log) = world.get_mut::<PurchaseLog>(owner) else {
        return;
    };
    for name in names {
        log.log(&format!("Surplus Item: {name}"), 0);
    }
}

/// Whether `closet` is a syndicrate the key has not opened yet (`syndicrate/togglelock`).
pub fn locks_shut(world: &World, closet: Entity) -> bool {
    world
        .get::<DmObj>(closet)
        .is_some_and(|o| is_under(&o.path, SYNDICRATE))
        && !world
            .get::<Syndicrate>(closet)
            .is_some_and(|s| s.created_items)
}

/// `syndicrate/item_interaction` with a syndicrate key: the contents appear inside, the key is
/// used up, the crate unlocks. False for anything else.
pub fn use_key(world: &mut World, user: Entity, held: Entity, target: Entity) -> bool {
    let is_key = world
        .get::<ss13_mapload::DmItem>(held)
        .is_some_and(|i| is_under(&i.path, SYNDICRATE_KEY));
    if !is_key || !locks_shut(world, target) {
        return false;
    }
    let contents = match world.get_mut::<Syndicrate>(target) {
        Some(mut state) => {
            state.created_items = true;
            std::mem::take(&mut state.unlock_contents)
        }
        None => {
            world.entity_mut(target).insert(Syndicrate {
                created_items: true,
                ..default()
            });
            Vec::new()
        }
    };
    for path in &contents {
        put_inside(world, target, path);
    }
    world.despawn(held);
    crate::tools::tell_mob(
        world,
        user,
        Span::Notice,
        "You twist the key into both locks at once, opening the crate.",
    );
    if let Some(&pos) = world.get::<TilePos>(target) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, KEY_SOUND, 50.0, false),
        );
    }
    crate::closets::toggle_lock(world, Some(user), target, None);
    true
}

/// `syndicrate/take_damage` before the key opened it: a hit of at least `DAMAGE_PRECISION` sets
/// off the anti-tamper system one time in four (the crate is gone). True when it went off.
pub fn anti_tamper(world: &mut World, target: Entity, amount: f32) -> bool {
    if amount < DAMAGE_PRECISION || !locks_shut(world, target) {
        return false;
    }
    if world
        .get_resource_or_init::<CombatRng>()
        .chance(SAFE_HIT_CHANCE)
    {
        return false;
    }
    let Some(&pos) = world.get::<TilePos>(target) else {
        return false;
    };
    crate::security::show(
        world,
        pos,
        crate::health::DEFAULT_MESSAGE_RANGE,
        ChatChannel::Local,
        (
            Span::Danger,
            "The syndicrate's anti-tamper system activates!".to_owned(),
        ),
        &[],
    );
    // `qdel(src)` before the queued blast reaches it.
    world.despawn(target);
    let mut blast = crate::explosions::Explosion::new(0, 1, 2);
    blast.flash = Some(2.0);
    blast.cause = "syndicrate anti-tamper".into();
    crate::explosions::explosion(world, pos, blast);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fill_spends_the_budget_on_items_that_fit() {
        let possible = vec![
            ("/obj/item/a".to_owned(), 3, 100),
            ("/obj/item/b".to_owned(), 7, 100),
            ("/obj/item/never".to_owned(), 5, 0),
            ("/obj/item/huge".to_owned(), 90, 100),
        ];
        for seed in 0..50 {
            let picks = fill(&possible, 40, &mut CombatRng(seed));
            let cost: u32 = picks
                .iter()
                .map(|p| possible.iter().find(|(i, ..)| i == p).unwrap().1)
                .sum();
            assert!((38..=40).contains(&cost), "seed {seed}: {cost}");
            assert!(
                !picks
                    .iter()
                    .any(|p| p == "/obj/item/never" || p == "/obj/item/huge")
            );
        }
        // Nothing fits: no endless loop.
        assert!(fill(&possible[3..], 40, &mut CombatRng(1)).is_empty());
    }

    #[test]
    fn a_syndicrate_stays_shut_until_its_key() {
        let mut world = World::new();
        let obj = |path: &str| DmObj {
            path: path.into(),
            ..default()
        };
        let syndicrate = world.spawn(obj(SYNDICRATE)).id();
        let plain = world.spawn(obj("/obj/structure/closet/crate/secure")).id();
        assert!(locks_shut(&world, syndicrate));
        assert!(!locks_shut(&world, plain));
        // Below `DAMAGE_PRECISION` nothing goes off.
        assert!(!anti_tamper(&mut world, syndicrate, 0.05));
        world.entity_mut(syndicrate).insert(Syndicrate {
            created_items: true,
            ..default()
        });
        assert!(!locks_shut(&world, syndicrate));
        assert!(!anti_tamper(&mut world, syndicrate, 50.0));
    }
}
