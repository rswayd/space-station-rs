//! The uplink's devices, after tg `uplink_devices.dm`, `give_uplink`, `implantuplink.dm` and the
//! component's pen and implant handlers, on a bare `World`.
//!
//! - The ready devices get their own uplinks: the dusty radio's 10 TC, the debug nuclear uplink's
//!   9000 TC over every operatives' flag, the locked pen uplink no rotation opens; an operative's
//!   device keeps the uplink it was given.
//! - A debug uplink buys past `can_purchase_item`.
//! - Without a PDA or a radio the uplink hides in a pen; the code's two angles in a row unlock
//!   it, a wrong one first does not matter.
//! - A mute traitor with only a headset (and anyone with nothing) gets a starting uplink implant
//!   of 16 TC: a second uplink implant is refused, a telecrystal stack pressed onto oneself
//!   charges it, the implant's button unlocks it.
//! - A species-restricted item (the moths' lantern) sells to its species only.

use bevy::prelude::*;
use ss13_chat::speech::Impediments;
use ss13_game::antag::uplink::{
    BuyReject, TELECRYSTAL, Uplink, UplinkCatalog, give_op_uplink, give_uplink, implant_activation,
    init_device_uplink, item_interaction, pen_rotation, purchase,
};
use ss13_game::health::{Health, Stat};
use ss13_game::implants::{Implant, ImplantKind, implant, implants_of, parts::host_of};
use ss13_game::inventory::{CarriedBy, Inventory};
use ss13_game::radio::{Radio, RadioKind};
use ss13_game::tools::Stack;
use ss13_mapload::DmItem;
use ss13_mapload::antag::{UPLINK_ALL_SYNDIE_OPS, UPLINK_NUKE_OPS, UPLINK_TRAITORS, UplinkItemDef};
use ss13_mapload::spawner::Rng;

fn item(world: &mut World, path: &str) -> Entity {
    world
        .spawn(DmItem {
            path: path.into(),
            ..default()
        })
        .id()
}

fn mob(world: &mut World) -> Entity {
    world
        .spawn((Health::default(), Stat::Conscious, Inventory::default()))
        .id()
}

fn phonetic() -> Vec<String> {
    ["Альфа", "Браво", "Чарли"].map(String::from).to_vec()
}

#[test]
fn ready_devices_start_with_their_uplinks() {
    let mut world = World::new();
    let dusty = item(&mut world, "/obj/item/uplink/old");
    assert!(init_device_uplink(&mut world, dusty));
    let u = world.get::<Uplink>(dusty).unwrap();
    assert_eq!(
        (u.telecrystals, u.name.as_str(), u.uplink_flag, u.debug),
        (10, "dusty radio", UPLINK_TRAITORS, false)
    );
    assert!(
        !u.locked && !u.lockable && u.active,
        "open, as `lockable = FALSE`"
    );

    let debug = item(&mut world, "/obj/item/uplink/nuclear/debug");
    assert!(init_device_uplink(&mut world, debug));
    let u = world.get::<Uplink>(debug).unwrap();
    assert_eq!(
        (u.telecrystals, u.uplink_flag, u.debug),
        (9000, UPLINK_ALL_SYNDIE_OPS, true)
    );

    let multitool = item(&mut world, "/obj/item/multitool/uplink");
    assert!(init_device_uplink(&mut world, multitool));
    assert!(!world.get::<Uplink>(multitool).unwrap().locked);

    // The pen uplink is locked and has no code: no rotation opens it.
    let user = mob(&mut world);
    let pen = item(&mut world, "/obj/item/pen/uplink");
    assert!(init_device_uplink(&mut world, pen));
    let u = world.get::<Uplink>(pen).unwrap();
    assert!(u.locked && u.lockable && !u.active && u.unlock_code.is_empty());
    for deg in [0, 0, 90, 180] {
        assert!(!pen_rotation(&mut world, user, pen, deg));
    }
    assert!(world.get::<Uplink>(pen).unwrap().locked);

    // An operative's uplink stays the operative's.
    let op = mob(&mut world);
    let radio = item(&mut world, "/obj/item/uplink/nuclear");
    give_op_uplink(&mut world, op, radio, 25, UPLINK_NUKE_OPS);
    assert!(!init_device_uplink(&mut world, radio));
    let u = world.get::<Uplink>(radio).unwrap();
    assert_eq!((u.owner, u.telecrystals), (op, 25));

    let toy = item(&mut world, "/obj/item/toy");
    assert!(!init_device_uplink(&mut world, toy));
}

#[test]
fn a_debug_uplink_skips_the_purchase_checks() {
    let mut world = World::new();
    let mut catalog = UplinkCatalog::default();
    catalog.data.uplink_items = vec![UplinkItemDef {
        path: "/datum/uplink_item/big".into(),
        name: "big".into(),
        item: "/obj/item/toy".into(),
        cost: 30,
        purchasable_from: UPLINK_TRAITORS,
        limited_stock: -1,
        ..default()
    }];
    world.insert_resource(catalog);
    let user = mob(&mut world);
    let device = item(&mut world, "/obj/item/uplink");
    world.entity_mut(device).insert(CarriedBy(user));
    world.get_mut::<Inventory>(user).unwrap().hands[0] = Some(device);
    assert!(init_device_uplink(&mut world, device));
    world.get_mut::<Uplink>(device).unwrap().telecrystals = 0;
    assert_eq!(
        purchase(&mut world, user, device, "/datum/uplink_item/big"),
        Err(BuyReject::Telecrystals)
    );
    world.get_mut::<Uplink>(device).unwrap().debug = true;
    // Past every check: only the missing prototype stops it here.
    assert_eq!(
        purchase(&mut world, user, device, "/datum/uplink_item/big"),
        Err(BuyReject::NoPrototype)
    );
}

#[test]
fn a_pen_hides_the_uplink_without_a_pda_or_radio() {
    let mut world = World::new();
    let traitor = mob(&mut world);
    let pen = item(&mut world, "/obj/item/pen");
    world.entity_mut(pen).insert(CarriedBy(traitor));
    world.get_mut::<Inventory>(traitor).unwrap().pockets[0] = Some(pen);
    let given = give_uplink(&mut world, traitor, &phonetic(), &mut Rng::new(7)).unwrap();
    assert_eq!(given.device, pen);
    let angles: Vec<u32> = given.code.split(' ').map(|a| a.parse().unwrap()).collect();
    assert_eq!(angles.len(), 2);
    assert!(angles.iter().all(|a| (1..=360).contains(a)));
    assert!(given.unlock_text.contains("поверните верхнюю часть ручки"));
    assert!(given.unlock_text.contains(" and "));
    assert!(world.get::<Uplink>(pen).unwrap().locked);

    // The last two angles count.
    let wrong = if angles[0] == 360 { 1 } else { angles[0] + 1 };
    assert!(!pen_rotation(&mut world, traitor, pen, wrong));
    assert!(!pen_rotation(&mut world, traitor, pen, angles[0]));
    assert!(pen_rotation(&mut world, traitor, pen, angles[1]));
    let u = world.get::<Uplink>(pen).unwrap();
    assert!(!u.locked);
    assert!(u.previous_attempts.is_empty());
}

#[test]
fn a_mute_traitor_gets_an_uplink_implant() {
    let mut world = World::new();
    let traitor = mob(&mut world);
    world.entity_mut(traitor).insert(Impediments {
        mute: true,
        ..default()
    });
    let headset = item(&mut world, "/obj/item/radio/headset");
    world.entity_mut(headset).insert((
        CarriedBy(traitor),
        Radio {
            kind: RadioKind::Headset,
            on: true,
            frequency: ss13_chat::radio::FREQ_COMMON,
            broadcasting: false,
            listening: true,
            canhear_range: 0,
            special_channels: 0,
            channels: Default::default(),
            tx_cut: false,
        },
    ));
    world.get_mut::<Inventory>(traitor).unwrap().ears = Some(headset);
    let given = give_uplink(&mut world, traitor, &phonetic(), &mut Rng::new(3)).unwrap();
    assert!(world.get::<Uplink>(headset).is_none(), "not in a radio");
    let part = given.device;
    assert_eq!(host_of(&world, part), Some(traitor));
    assert!(given.code.is_empty());
    assert!(given.unlock_text.contains("активируйте"));
    let u = world.get::<Uplink>(part).unwrap();
    assert_eq!((u.telecrystals, u.owner), (16, traitor));
    assert!(u.locked && u.lockable);
    assert_eq!(
        implants_of(&world, traitor)
            .iter()
            .filter(|i| i.kind == ImplantKind::Uplink)
            .count(),
        1
    );

    // A second uplink implant does not go in.
    let second = Implant::new("/obj/item/implant/uplink", 1000).unwrap();
    assert!(implant(&mut world, traitor, None, second).is_err());

    // Telecrystals pressed onto oneself charge it, locked or not.
    let stack = item(&mut world, TELECRYSTAL);
    world.entity_mut(stack).insert(Stack { amount: 5 });
    let client = world.spawn_empty().id();
    assert!(item_interaction(
        &mut world, client, traitor, stack, traitor
    ));
    assert_eq!(world.get::<Uplink>(part).unwrap().telecrystals, 21);
    assert!(world.get_entity(stack).is_err(), "the whole stack is used");

    // The implant's button unlocks it.
    implant_activation(&mut world, client, traitor, part);
    let u = world.get::<Uplink>(part).unwrap();
    assert!(!u.locked && u.active);
}

#[test]
fn species_restricted_items_sell_to_their_species() {
    let mut world = World::new();
    let mut catalog = UplinkCatalog::default();
    catalog.data.uplink_items = vec![UplinkItemDef {
        path: "/datum/uplink_item/species_restricted/moth_lantern".into(),
        name: "Extra-Bright Lantern".into(),
        item: "/obj/item/flashlight/lantern/syndicate".into(),
        cost: 2,
        purchasable_from: UPLINK_TRAITORS,
        limited_stock: -1,
        restricted_species: vec!["moth".into()],
        ..default()
    }];
    world.insert_resource(catalog);
    let user = mob(&mut world);
    let pda = item(&mut world, "/obj/item/uplink");
    world.entity_mut(pda).insert(CarriedBy(user));
    world.get_mut::<Inventory>(user).unwrap().hands[0] = Some(pda);
    assert!(init_device_uplink(&mut world, pda));
    let path = "/datum/uplink_item/species_restricted/moth_lantern";
    world.get_mut::<Uplink>(pda).unwrap().assigned_species = "human".into();
    assert_eq!(
        purchase(&mut world, user, pda, path),
        Err(BuyReject::NotSold)
    );
    world.get_mut::<Uplink>(pda).unwrap().assigned_species = "moth".into();
    assert_eq!(
        purchase(&mut world, user, pda, path),
        Err(BuyReject::NoPrototype),
        "sold: only the missing prototype stops it here"
    );
}
