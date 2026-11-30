//! Single food types' own behaviour (`ss13_game::food_items`) on a real server: pancakes stack
//! onto each other, a popsicle bites in four, a jelly donut gets its filling, a cream pie
//! splats on a face until it is washed off.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::chem::{Chem, Reagents};
use ss13_game::combat::NextMove;
use ss13_game::food_items::FaceDecal;
use ss13_game::inventory::Inventory;
use ss13_game::storage::{Stored, StoredIn};
use ss13_game::testing::{self, Drive, fixture_map, write_fixture};
use ss13_mapload::convert::DmTypes;
use ss13_mapload::{DmFood, DmItem};
use ss13_shared::TilePos;
use ss13_world::SpatialIndex;

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/datum/reagent": { "parent": "/datum", "declared_vars": {
        "abstract_type": { "path": "/datum/reagent" }, "name": "", "description": "",
        "color": "#000000", "taste_description": "metaphorical salt", "taste_mult": 1,
        "metabolization_rate": 0.2, "overdose_threshold": 0, "ph": 7, "specific_heat": 200,
        "chemical_flags": 0, "purity": 1, "creation_purity": 1, "inverse_chem": null,
        "inverse_chem_val": 0.25, "purge_multiplier": 1 } },
    "/datum/reagent/consumable": { "parent": "/datum/reagent", "declared_vars": {
        "abstract_type": { "path": "/datum/reagent/consumable" }, "taste_mult": 4,
        "nutriment_factor": 1, "creation_purity": 0.5 } },
    "/datum/reagent/consumable/nutriment": { "parent": "/datum/reagent/consumable",
        "declared_vars": { "name": "Nutriment", "nutriment_factor": 15,
        "metabolization_rate": 0.4 } },
    "/datum/reagent/consumable/berryjuice": { "parent": "/datum/reagent/consumable",
        "declared_vars": { "name": "Berry Juice" } },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0 } },
    "/obj": { "parent": "/atom/movable", "declared_vars": { "force": 0, "damtype": "brute" } },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "w_class": 2,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8, "tool_behaviour": null, "toolspeed": 1 } },
    "/obj/item/food": { "parent": "/obj/item", "declared_vars": {
        "food_reagents": null, "max_volume": null, "bite_consumption": null,
        "eat_time": null, "tastes": null, "eatverbs": null, "trash_type": null,
        "junkiness": null, "food_flags": null, "starting_reagent_purity": null } },
    "/obj/item/food/pancakes": { "parent": "/obj/item/food", "vars": { "name": "pancake" },
        "declared_vars": { "name": "pancake", "icon_state": "pancakes_1",
        "food_reagents": { "list": [{ "assoc": [{ "path": "/datum/reagent/consumable/nutriment" }, 4] }] } } },
    "/obj/item/food/popsicle": { "parent": "/obj/item/food", "vars": { "name": "bug popsicle" },
        "declared_vars": { "name": "bug popsicle", "icon_state": "popsicle_stick_s",
        "food_reagents": { "list": [{ "assoc": [{ "path": "/datum/reagent/consumable/nutriment" }, 12] }] } } },
    "/obj/item/food/donut": { "parent": "/obj/item/food", "declared_vars": { "name": "donut" } },
    "/obj/item/food/donut/jelly": { "parent": "/obj/item/food/donut", "vars": { "name": "jelly donut" },
        "declared_vars": { "name": "jelly donut", "icon_state": "jelly",
        "food_reagents": { "list": [{ "assoc": [{ "path": "/datum/reagent/consumable/nutriment" }, 3] }] } } },
    "/obj/item/food/pie": { "parent": "/obj/item/food", "declared_vars": { "name": "pie" } },
    "/obj/item/food/pie/cream": { "parent": "/obj/item/food/pie", "vars": { "name": "banana cream pie" },
        "declared_vars": { "name": "banana cream pie", "icon_state": "pie",
        "food_reagents": { "list": [{ "assoc": [{ "path": "/datum/reagent/consumable/nutriment" }, 8] }] } } },
    "/obj/item/card": { "parent": "/obj/item", "declared_vars": { "inhand_icon_state": "card-id" } },
    "/obj/item/card/id": { "parent": "/obj/item/card", "declared_vars": {
        "access": { "list": [] }, "icon_state": "card_grey", "slot_flags": 256,
        "worn_icon_state": "nothing" } },
    "/obj/item/card/id/advanced": { "parent": "/obj/item/card/id" },
    "/obj/item/clothing": { "parent": "/obj/item" },
    "/obj/item/clothing/under": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 2 } },
    "/obj/item/clothing/under/color": { "parent": "/obj/item/clothing/under" },
    "/obj/item/clothing/under/color/grey": { "parent": "/obj/item/clothing/under/color" },
    "/obj/item/clothing/shoes": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 128 } },
    "/obj/item/clothing/shoes/sneakers": { "parent": "/obj/item/clothing/shoes" },
    "/obj/item/clothing/shoes/sneakers/black": { "parent": "/obj/item/clothing/shoes/sneakers" },
    "/mob": { "parent": "/atom/movable", "declared_vars": { "layer": 4, "density": 1 } },
    "/mob/living": { "parent": "/mob" },
    "/mob/living/carbon": { "parent": "/mob/living" },
    "/mob/living/carbon/human": { "parent": "/mob/living/carbon", "declared_vars": {
        "icon": { "resource": "h.dmi" }, "icon_state": "human_basic" } },
    "/turf": { "parent": "/atom", "declared_vars": { "icon": { "resource": "t.dmi" } } },
    "/turf/open": { "parent": "/turf" },
    "/turf/open/floor": { "parent": "/turf/open", "declared_vars": { "icon_state": "floor" } },
    "/turf/open/space": { "parent": "/turf/open" },
    "/turf/open/space/basic": { "parent": "/turf/open/space" },
    "/turf/closed": { "parent": "/turf", "declared_vars": { "density": 1, "opacity": 1 } },
    "/turf/closed/wall": { "parent": "/turf/closed", "declared_vars": { "icon_state": "wall" } },
    "/area": { "parent": "/atom", "declared_vars": { "requires_power": 0 } },
    "/area/space": { "parent": "/area" }
  }
}"##;

/// Rows top-down, the last line is y = 1. The spawn `S` (2,2) has a pancake, `P` another east
/// of it, `F` a popsicle, a jelly donut and a cream pie.
const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"S" = (/obj/effect/landmark/start/assistant,/obj/item/food/pancakes,/turf/open/floor,/area/space)
"P" = (/obj/item/food/pancakes,/turf/open/floor,/area/space)
"F" = (/obj/item/food/popsicle,/obj/item/food/donut/jelly,/obj/item/food/pie/cream,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwww
wSPFw
wwwww
"}
"##;

const SPAWN: TilePos = TilePos::new(2, 2, 1);
const PANCAKE: TilePos = TilePos::new(3, 2, 1);
const FOODS: TilePos = TilePos::new(4, 2, 1);

/// Manifest order = `IconStateId`.
const STATES: [(&str, &str); 13] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "toy"),
    ("i.dmi", "pancakes_1"),
    ("i.dmi", "pancakes_2"),
    ("i.dmi", "pancakes_3"),
    ("i.dmi", "popsicle_stick_s"),
    ("i.dmi", "creamsicle_o"),
    ("i.dmi", "creamsicle_o_1"),
    ("i.dmi", "jelly"),
    ("i.dmi", "pie"),
];

fn start(test: &str) -> testing::Station {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("food_items_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/obj/item/food/pancakes",
        "/obj/item/food/popsicle",
        "/obj/item/food/donut/jelly",
        "/obj/item/food/pie/cream",
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/space",
    ];
    write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)]);
    let types = DmTypes::parse(TYPES.as_bytes()).unwrap();
    let (chem, _) = ss13_mapload::reagents::chem_data(&types);
    std::fs::write(dir.join(ss13_reagents::CHEM_FILE), chem.to_ron()).unwrap();
    let assets: PathBuf = dir;
    let mut s = testing::Station::start(fixture_map(&assets, &["map.dmm"]), |_| {});
    s.join_all(1, |_| {});
    s
}

fn item_on(s: &testing::Station, pos: TilePos, path: &str) -> Entity {
    let world = s.server.world();
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .find(|&e| world.get::<DmItem>(e).is_some_and(|i| i.path == path))
        .unwrap_or_else(|| panic!("{path} on {pos:?}"))
}

fn amount(s: &testing::Station, e: Entity, path: &str) -> f32 {
    let id = s.server.world().resource::<Chem>().0.id(path).unwrap();
    s.get::<Reagents>(e).0.amount(id)
}

#[test]
fn pancakes_stack_onto_each_other() {
    let mut s = start("pancakes_stack_onto_each_other");
    let mob = s.players[0].mob;
    let (top, base) = (
        item_on(&s, PANCAKE, "/obj/item/food/pancakes"),
        item_on(&s, SPAWN, "/obj/item/food/pancakes"),
    );
    s.run_until("both pancakes replicate", |s| {
        s.client_copy(0, top).is_some() && s.client_copy(0, base).is_some()
    });
    s.click(0, top);
    s.run_until("picked up", |s| {
        s.get::<Inventory>(mob).active_item() == Some(top)
    });
    s.run_until("off cooldown", |s| s.now() >= s.get::<NextMove>(mob).0);
    s.click(0, base);
    s.run_until("stacked", |s| {
        s.server
            .world()
            .get::<StoredIn>(top)
            .is_some_and(|i| i.0 == base)
    });
    assert!(s.get::<Inventory>(mob).active_item().is_none());
    assert_eq!(s.get::<Stored>(base).items().to_vec(), vec![top]);
    s.run_until("renamed", |s| {
        s.server
            .world()
            .get::<Name>(base)
            .is_some_and(|n| n.as_str() == "stack of pancakes")
    });
    s.run_until("drawn on top", |s| {
        s.get::<ss13_shared::Appearance>(base).overlays.len() == 1
    });
}

#[test]
fn foods_initialize_their_own_way() {
    let s = start("foods_initialize_their_own_way");
    // `bite_consumption = reagents.total_volume / bite_states`.
    let popsicle = item_on(&s, FOODS, "/obj/item/food/popsicle");
    assert_eq!(s.get::<DmFood>(popsicle).bite_consumption, 3.0);
    assert_eq!(
        s.get::<ss13_shared::Appearance>(popsicle).overlays.len(),
        1,
        "the creamsicle on its stick"
    );
    // `jelly/Initialize`: 3 units of berry juice on top of its food reagents.
    let donut = item_on(&s, FOODS, "/obj/item/food/donut/jelly");
    assert_eq!(
        amount(&s, donut, "/datum/reagent/consumable/berryjuice"),
        3.0
    );
    assert_eq!(
        amount(&s, donut, "/datum/reagent/consumable/nutriment"),
        3.0
    );
}

#[test]
fn a_cream_pie_splats_until_washed() {
    let mut s = start("a_cream_pie_splats_until_washed");
    let mob = s.players[0].mob;
    let pie = item_on(&s, FOODS, "/obj/item/food/pie/cream");
    let world = s.server.world_mut();
    assert!(ss13_game::food_items::splat(world, pie, Some(mob)));
    assert!(world.get_entity(pie).is_err(), "the pie is gone");
    assert_eq!(
        world.get::<FaceDecal>(mob),
        Some(&FaceDecal {
            state: "creampie",
            color: None
        })
    );
    // Water does not clean blood off, a full wash does.
    assert!(!ss13_game::food_items::clean_face_decal(world, mob, 0));
    ss13_game::janitor::wash(world, mob, ss13_game::janitor::CLEAN_TYPE_BLOOD);
    assert!(world.get::<FaceDecal>(mob).is_none());
    s.step();
}
