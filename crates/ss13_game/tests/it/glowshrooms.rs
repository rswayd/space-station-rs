//! Glowshrooms (`ss13_game::effects::glowshroom`) on a walled 7x5 floor, no clients: a mapped
//! `extreme` glowshroom takes its seed, integrity and light, spreads children of the next
//! generation within its first 30 s and decays while the `single` one does not; a glowshroom
//! cluster plants a glowshroom on its user's tile, once per tile without walls.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::botany::Seed;
use ss13_game::effects::glowshroom::{GLOWSHROOM, Glowshroom, plant};
use ss13_game::obj_damage::Integrity;
use ss13_game::testing::{self, fixture_map, steps, write_fixture};
use ss13_mapload::DmObj;
use ss13_mapload::convert::DmTypes;
use ss13_shared::{Optics, TilePos};

const EXTREME: &str = "/obj/structure/glowshroom/extreme";
const SINGLE: &str = "/obj/structure/glowshroom/single";
const CLUSTER: &str = "/obj/item/food/grown/mushroom/glowshroom";

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/datum/armor": { "parent": "/datum", "declared_vars": { "melee": { "expr": "0" },
        "bomb": { "expr": "0" } } },
    "/datum/reagent": { "parent": "/datum", "declared_vars": {
        "abstract_type": { "path": "/datum/reagent" }, "name": "", "description": "",
        "color": "#000000", "taste_description": "metaphorical salt", "taste_mult": 1,
        "metabolization_rate": 0.2, "overdose_threshold": 0, "ph": 7, "specific_heat": 200,
        "chemical_flags": 0, "purity": 1, "creation_purity": 1, "inverse_chem": null,
        "inverse_chem_val": 0.25, "purge_multiplier": 1 } },
    "/datum/plant_gene": { "parent": "/datum", "declared_vars": {
        "name": null, "description": "", "mutability_flags": null } },
    "/datum/plant_gene/trait": { "parent": "/datum/plant_gene", "declared_vars": {
        "rate": 0.05, "trait_ids": null, "trait_flags": 0, "seed_blacklist": null } },
    "/datum/plant_gene/trait/glow": { "parent": "/datum/plant_gene/trait", "declared_vars": {
        "name": "Bioluminescence", "rate": 0.03, "mutability_flags": 7,
        "glow_color": "#C3E381" } },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 }, "declared_vars": { "can_atmos_pass": 1,
        "flags_1": 0, "max_integrity": 500, "armor_type": { "expr": "/datum/armor" },
        "integrity_failure": 0, "damage_deflection": 0, "resistance_flags": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0,
        "explosion_block": 0 } },
    "/obj": { "parent": "/atom/movable", "declared_vars": { "force": 0, "damtype": "brute",
        "obj_flags": 2 } },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/structure": { "parent": "/obj", "declared_vars": { "icon": { "resource": "i.dmi" },
        "icon_state": "toy" } },
    "/obj/structure/glowshroom": { "parent": "/obj/structure", "vars": { "name": "glowshroom" },
        "declared_vars": { "name": "glowshroom", "icon": { "resource": "g.dmi" },
        "icon_state": "glowshroom", "anchored": 1, "max_integrity": 60 } },
    "/obj/structure/glowshroom/extreme": { "parent": "/obj/structure/glowshroom" },
    "/obj/structure/glowshroom/single": { "parent": "/obj/structure/glowshroom" },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "max_integrity": 200, "w_class": 2,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8,
        "tool_behaviour": null, "toolspeed": 1, "heat": 0 } },
    "/obj/item/seeds": { "parent": "/obj/item", "declared_vars": {
        "abstract_type": { "path": "/obj/item/seeds" }, "plantname": "Plants", "product": null,
        "species": "", "growing_icon": { "resource": "icons/obj/service/hydroponics/growing.dmi" },
        "icon_grow": null, "icon_dead": null, "icon_harvest": null, "plant_icon_offset": 8,
        "lifespan": 25, "endurance": 15, "maturation": 6, "production": 6, "yield": 3,
        "potency": 10, "growthstages": 6, "instability": 5, "rarity": 0, "mutatelist": null,
        "genes": { "list": [] }, "reagents_add": null, "weed_rate": 1, "weed_chance": 5,
        "seed_flags": 1 } },
    "/obj/item/seeds/glowshroom": { "parent": "/obj/item/seeds",
        "vars": { "name": "glowshroom mycelium pack" },
        "declared_vars": { "name": "glowshroom mycelium pack", "plantname": "Glowshrooms",
        "species": "glowshroom", "product": { "path": "/obj/item/food/grown/mushroom/glowshroom" },
        "lifespan": 100, "endurance": 30, "maturation": 15, "production": 1, "yield": 3,
        "potency": 30, "instability": 20, "growthstages": 4,
        "genes": { "list": [{ "path": "/datum/plant_gene/trait/glow" }] } } },
    "/obj/item/food": { "parent": "/obj/item", "declared_vars": {
        "food_reagents": null, "max_volume": null, "bite_consumption": null,
        "eat_time": null, "tastes": null, "eatverbs": null, "trash_type": null,
        "junkiness": null, "food_flags": null, "starting_reagent_purity": null } },
    "/obj/item/food/grown": { "parent": "/obj/item/food", "declared_vars": {
        "abstract_type": { "path": "/obj/item/food/grown" }, "max_volume": 100,
        "bite_consumption_mod": 1, "seed": null } },
    "/obj/item/food/grown/mushroom": { "parent": "/obj/item/food/grown" },
    "/obj/item/food/grown/mushroom/glowshroom": { "parent": "/obj/item/food/grown/mushroom",
        "vars": { "name": "glowshroom cluster" }, "declared_vars": {
        "name": "glowshroom cluster", "seed": { "path": "/obj/item/seeds/glowshroom" } } },
    "/obj/item/card": { "parent": "/obj/item" },
    "/obj/item/card/id": { "parent": "/obj/item/card", "declared_vars": { "slot_flags": 256 } },
    "/obj/item/card/id/advanced": { "parent": "/obj/item/card/id" },
    "/obj/item/clothing": { "parent": "/obj/item" },
    "/obj/item/clothing/under": { "parent": "/obj/item/clothing" },
    "/obj/item/clothing/under/color": { "parent": "/obj/item/clothing/under" },
    "/obj/item/clothing/under/color/grey": { "parent": "/obj/item/clothing/under/color" },
    "/obj/item/clothing/shoes": { "parent": "/obj/item/clothing" },
    "/obj/item/clothing/shoes/sneakers": { "parent": "/obj/item/clothing/shoes" },
    "/obj/item/clothing/shoes/sneakers/black": { "parent": "/obj/item/clothing/shoes/sneakers" },
    "/mob": { "parent": "/atom/movable", "declared_vars": { "layer": 4, "density": 1 } },
    "/mob/living": { "parent": "/mob" },
    "/mob/living/carbon": { "parent": "/mob/living" },
    "/mob/living/carbon/human": { "parent": "/mob/living/carbon", "declared_vars": {
        "icon": { "resource": "h.dmi" }, "icon_state": "human_basic" } },
    "/turf": { "parent": "/atom", "declared_vars": { "icon": { "resource": "t.dmi" },
        "blocks_air": 0, "can_atmos_pass": 0, "initial_gas_mix": "o2=22;n2=82;TEMP=293.15",
        "temperature": 293.15, "baseturfs": { "path": "/turf/baseturf_bottom" },
        "explosive_resistance": 0 } },
    "/turf/open": { "parent": "/turf", "declared_vars": { "can_atmos_pass": -1,
        "planetary_atmos": 0 } },
    "/turf/open/floor": { "parent": "/turf/open", "declared_vars": { "icon_state": "floor",
        "baseturfs": { "path": "/turf/open/floor/plating" }, "overfloor_placed": 1,
        "floor_tile": null } },
    "/turf/open/floor/iron": { "parent": "/turf/open/floor" },
    "/turf/open/floor/plating": { "parent": "/turf/open/floor", "declared_vars": {
        "icon_state": "plating", "overfloor_placed": 0,
        "baseturfs": { "path": "/turf/open/space/basic" } } },
    "/turf/open/space": { "parent": "/turf/open", "declared_vars": { "temperature": 2.7,
        "initial_gas_mix": "TEMP=2.7" } },
    "/turf/open/space/basic": { "parent": "/turf/open/space" },
    "/turf/closed": { "parent": "/turf", "declared_vars": { "density": 1, "opacity": 1,
        "blocks_air": 1 } },
    "/turf/closed/wall": { "parent": "/turf/closed", "declared_vars": { "icon_state": "wall",
        "baseturfs": { "path": "/turf/open/floor/plating" }, "explosive_resistance": 1 } },
    "/area": { "parent": "/atom" },
    "/area/space": { "parent": "/area" },
    "/area/station": { "parent": "/area" },
    "/area/station/hallway": { "parent": "/area/station" }
  }
}"##;

const STATES: [(&str, &str); 10] = [
    ("t.dmi", "floor"),
    ("t.dmi", "plating"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "toy"),
    ("g.dmi", "glowshroom"),
    ("g.dmi", "glowshroom1"),
    ("g.dmi", "glowshroom2"),
    ("g.dmi", "glowshroom3"),
];

const KEYS: &str = r#""w" = (/turf/closed/wall,/area/station/hallway)
"f" = (/turf/open/floor/iron,/area/station/hallway)
"e" = (/obj/structure/glowshroom/extreme,/turf/open/floor/iron,/area/station/hallway)
"s" = (/obj/structure/glowshroom/single,/turf/open/floor/iron,/area/station/hallway)
"A" = (/obj/effect/landmark/start/assistant,/turf/open/floor/iron,/area/station/hallway)"#;

/// Walls around a 7x5 floor: the `extreme` glowshroom `e` (5,4), the `single` one `s` (2,2) in
/// a corner, the spawn `A` (8,6).
fn map() -> String {
    let mut rows = Vec::new();
    for y in (1..=7).rev() {
        let row: String = (1..=9)
            .map(|x| match (x, y) {
                (1 | 9, _) | (_, 1 | 7) => 'w',
                (5, 4) => 'e',
                (2, 2) => 's',
                (8, 6) => 'A',
                _ => 'f',
            })
            .collect();
        rows.push(row);
    }
    format!("{KEYS}\n\n(1,1,1) = {{\"\n{}\n\"}}\n", rows.join("\n"))
}

fn fixture_assets(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("glowshrooms_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        GLOWSHROOM,
        EXTREME,
        SINGLE,
        CLUSTER,
        "/obj/item/seeds/glowshroom",
        "/turf/open/floor/iron",
        "/turf/open/floor/plating",
        "/turf/open/space/basic",
        "/turf/closed/wall",
        "/area/space",
        "/area/station/hallway",
    ];
    let dir = write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", &map())]);
    let types = DmTypes::parse(TYPES.as_bytes()).unwrap();
    let (chem, _) = ss13_mapload::reagents::chem_data(&types);
    std::fs::write(dir.join(ss13_reagents::CHEM_FILE), chem.to_ron()).unwrap();
    let plants = ss13_mapload::plants::resolve(&types);
    std::fs::write(dir.join(ss13_mapload::plants::PLANTS_FILE), plants.to_ron()).unwrap();
    dir
}

fn server(test: &str) -> App {
    let assets = fixture_assets(test);
    let mut app = testing::server_app(fixture_map(&assets, &["map.dmm"]), |app| {
        app.add_plugins(ss13_atmos::AtmosPlugin);
    });
    app.update();
    app
}

const fn at(x: i32, y: i32) -> TilePos {
    TilePos::new(x, y, 1)
}

fn run(app: &mut App, secs: f64) {
    for _ in 0..steps(secs) {
        app.update();
    }
}

fn shroom(app: &mut App, path: &str) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &DmObj)>()
        .iter(world)
        .find(|(_, o)| o.path == path)
        .map(|(e, _)| e)
        .unwrap_or_else(|| panic!("{path} on the map"))
}

fn shrooms(app: &mut App) -> Vec<(TilePos, Glowshroom)> {
    let world = app.world_mut();
    world
        .query::<(&TilePos, &Glowshroom)>()
        .iter(world)
        .map(|(p, g)| (*p, *g))
        .collect()
}

#[test]
fn an_extreme_glowshroom_spreads_and_decays() {
    let mut app = server("an_extreme_glowshroom_spreads_and_decays");
    let extreme = shroom(&mut app, EXTREME);
    let single = shroom(&mut app, SINGLE);
    let world = app.world();
    let seed = world.get::<Seed>(extreme).expect("its own seed");
    assert_eq!((seed.potency, seed.yield_), (100.0, 10.0), "extreme stats");
    // Integrity and light come from the glowshroom seed before the extreme stats:
    // `60 + 0.4 * 30` and `1.4 + 30 * 0.03` tiles.
    let full = world.get::<Integrity>(extreme).map(|i| i.current);
    assert_eq!(full, Some(72.0));
    let light = world
        .get::<Optics>(extreme)
        .and_then(|o| o.light)
        .expect("it glows");
    assert!((light.range - 2.3).abs() < 1e-4, "{light:?}");
    assert_eq!(light.color, [0xc3, 0xe3, 0x81]);
    // The cooldown is 20-30 s.
    run(&mut app, 33.0);
    let all = shrooms(&mut app);
    let children: Vec<&(TilePos, Glowshroom)> =
        all.iter().filter(|(_, g)| g.generation == 2).collect();
    assert!(!children.is_empty(), "it spread: {all:?}");
    assert!(
        children
            .iter()
            .all(|(p, _)| p.chebyshev(at(5, 4)).is_some_and(|d| (1..=2).contains(&d))),
        "within 2 tiles: {children:?}"
    );
    let world = app.world();
    let left = world.get::<Integrity>(extreme).map_or(0.0, |i| i.current);
    assert!(left < 72.0 && left > 0.0, "it decays: {left}");
    assert_eq!(
        world.get::<Integrity>(single).map(|i| i.current),
        Some(72.0),
        "a single one does not"
    );
}

#[test]
fn a_cluster_plants_one_glowshroom_per_open_tile() {
    let mut app = server("a_cluster_plants_one_glowshroom_per_open_tile");
    let world = app.world_mut();
    let user = world.spawn(at(7, 3)).id();
    let cluster =
        ss13_game::construction::spawn_obj(world, CLUSTER, at(7, 3)).expect("glowshroom cluster");
    assert!(plant(world, user, cluster));
    assert!(world.get_entity(cluster).is_err(), "the cluster is used up");
    let planted: Vec<(TilePos, Glowshroom)> = shrooms(&mut app)
        .into_iter()
        .filter(|(p, _)| *p == at(7, 3))
        .collect();
    assert_eq!(planted.len(), 1, "{planted:?}");
    assert_eq!(planted[0].1.generation, 1);
    assert!(planted[0].1.floor, "no wall around: on the floor");
    let world = app.world_mut();
    let second =
        ss13_game::construction::spawn_obj(world, CLUSTER, at(7, 3)).expect("glowshroom cluster");
    assert!(plant(world, user, second));
    assert!(
        world.get_entity(second).is_ok(),
        "too many shrooms here to plant it"
    );
}
