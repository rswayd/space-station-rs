//! Cooking machines without clients: a downed monkey stuffed into the monkey recycler adds
//! its `cube_production` (0.2 with tier 1 parts), five make a cube (`monkeyrecycler.dm`); a
//! closed range with food on its tray shows its emissive light mask (`oven.dm`); the range's
//! burner and its soup pot examine as tg's (`stove_component.dm`, `stove.dm`).

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::cooking::Oven;
use ss13_game::health::Stat;
use ss13_game::monkey_recycler::{MonkeyRecycler, cube_production};
use ss13_game::species::{Species, SpeciesId};
use ss13_game::stove::Stove;
use ss13_game::testing::{self, fixture_map, write_fixture};
use ss13_game::tools::Actor;
use ss13_mapload::convert::DmTypes;
use ss13_mapload::{DmItem, DmPower};
use ss13_shared::{Appearance, EMISSIVE_PLANE, TilePos};
use ss13_world::SpatialIndex;

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/mob/living/carbon/human": {"parent": "/mob/living/carbon", "declared_vars": {"icon": {"resource": "h.dmi"}, "icon_state": "human_basic"}},
    "/mob/living/carbon": {"parent": "/mob/living"},
    "/mob/living": {"parent": "/mob"},
    "/mob": {"parent": "/atom/movable", "declared_vars": {"layer": 4, "density": 1}},
    "/obj/item/card/id/advanced": {"parent": "/obj/item/card/id"},
    "/obj/item/card/id": {"parent": "/obj/item/card", "declared_vars": {"access": {"list": []}, "icon_state": "card_grey", "slot_flags": 256, "worn_icon_state": "nothing"}},
    "/obj/item/card": {"parent": "/obj/item", "declared_vars": {"inhand_icon_state": "card-id"}},
    "/obj/item/clothing/under/color/grey": {"parent": "/obj/item/clothing/under/color"},
    "/obj/item/clothing/under/color": {"parent": "/obj/item/clothing/under"},
    "/obj/item/clothing/under": {"parent": "/obj/item/clothing", "declared_vars": {"slot_flags": 2}},
    "/obj/item/clothing": {"parent": "/obj/item"},
    "/obj/item/clothing/shoes/sneakers/black": {"parent": "/obj/item/clothing/shoes/sneakers"},
    "/obj/item/clothing/shoes/sneakers": {"parent": "/obj/item/clothing/shoes"},
    "/obj/item/clothing/shoes": {"parent": "/obj/item/clothing", "declared_vars": {"slot_flags": 128}},
    "/datum": { "parent": null },
    "/datum/reagent": { "parent": "/datum", "declared_vars": {
        "abstract_type": { "path": "/datum/reagent" }, "name": "", "description": "",
        "color": "#000000", "taste_description": "salt", "taste_mult": 1,
        "metabolization_rate": 0.2, "overdose_threshold": 0, "ph": 7, "specific_heat": 200,
        "chemical_flags": 0, "purity": 1, "creation_purity": 1, "inverse_chem": null,
        "inverse_chem_val": 0.25, "purge_multiplier": 1 } },
    "/datum/reagent/water": { "parent": "/datum/reagent", "declared_vars": { "name": "Water" } },
    "/datum/stock_part": { "parent": "/datum" },
    "/datum/stock_part/matter_bin": { "parent": "/datum/stock_part", "declared_vars": {
        "physical_object_type": { "path": "/obj/item/stock_parts/matter_bin" } } },
    "/datum/stock_part/servo": { "parent": "/datum/stock_part", "declared_vars": {
        "physical_object_type": { "path": "/obj/item/stock_parts/servo" } } },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0 } },
    "/obj": { "parent": "/atom/movable", "declared_vars": { "force": 0, "damtype": "brute",
        "obj_flags": 2, "resistance_flags": 0, "max_integrity": 500 } },
    "/obj/machinery": { "parent": "/obj", "declared_vars": { "use_power": 1,
        "idle_power_usage": 100, "active_power_usage": 1000, "power_channel": 1,
        "density": 1, "anchored": 1 } },
    "/obj/machinery/monkey_recycler": { "parent": "/obj/machinery",
        "vars": { "name": "monkey recycler" }, "declared_vars": { "name": "monkey recycler",
        "icon": { "resource": "k.dmi" }, "icon_state": "grinder",
        "circuit": { "path": "/obj/item/circuitboard/machine/monkey_recycler" } } },
    "/obj/machinery/oven": { "parent": "/obj/machinery", "vars": { "name": "oven" },
        "declared_vars": { "name": "oven", "icon": { "resource": "k.dmi" },
        "icon_state": "oven_off", "base_icon_state": "oven" } },
    "/obj/machinery/oven/range": { "parent": "/obj/machinery/oven", "vars": { "name": "range" },
        "declared_vars": { "name": "range", "icon_state": "range_off",
        "base_icon_state": "range" } },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "w_class": 2,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8, "tool_behaviour": null,
        "toolspeed": 1, "max_integrity": 200 } },
    "/obj/item/plate": { "parent": "/obj/item", "declared_vars": { "icon_state": "plate" } },
    "/obj/item/plate/oven_tray": { "parent": "/obj/item/plate", "vars": { "name": "oven tray" },
        "declared_vars": { "name": "oven tray", "icon_state": "oven_tray" } },
    "/obj/item/stock_parts": { "parent": "/obj/item" },
    "/obj/item/stock_parts/matter_bin": { "parent": "/obj/item/stock_parts", "declared_vars": {
        "name": "matter bin", "rating": 1 } },
    "/obj/item/stock_parts/servo": { "parent": "/obj/item/stock_parts", "declared_vars": {
        "name": "servo", "rating": 1 } },
    "/obj/item/circuitboard": { "parent": "/obj/item", "declared_vars": { "build_path": null } },
    "/obj/item/circuitboard/machine": { "parent": "/obj/item/circuitboard", "declared_vars": {
        "needs_anchored": 1, "req_components": null, "def_components": null } },
    "/obj/item/circuitboard/machine/monkey_recycler": {
        "parent": "/obj/item/circuitboard/machine", "declared_vars": {
        "build_path": { "path": "/obj/machinery/monkey_recycler" },
        "req_components": { "list": [
            { "assoc": [{ "path": "/datum/stock_part/matter_bin" }, 1] },
            { "assoc": [{ "path": "/datum/stock_part/servo" }, 1] } ] } } },
    "/obj/item/reagent_containers": { "parent": "/obj/item", "declared_vars": {
        "name": "Container", "icon": { "resource": "c.dmi" },
        "amount_per_transfer_from_this": 5, "has_variable_transfer_amount": 1,
        "possible_transfer_amounts": { "list": [5, 10] }, "volume": 30,
        "initial_reagent_flags": 0, "list_reagents": null, "list_reagents_purity": null,
        "fill_icon_thresholds": null, "fill_icon_state": null,
        "fill_icon": { "resource": "f.dmi" } } },
    "/obj/item/reagent_containers/cup": { "parent": "/obj/item/reagent_containers",
        "declared_vars": { "volume": 50, "initial_reagent_flags": 60, "gulp_size": 5,
        "icon_state": "bottle", "isGlass": 0 } },
    "/obj/item/reagent_containers/cup/soup_pot": { "parent": "/obj/item/reagent_containers/cup",
        "vars": { "name": "soup pot" }, "declared_vars": { "name": "soup pot",
        "icon": { "resource": "kt.dmi" }, "icon_state": "pot", "volume": 200, "w_class": 5,
        "initial_reagent_flags": 12 } },
    "/obj/item/food": { "parent": "/obj/item", "declared_vars": {
        "food_reagents": null, "max_volume": null, "bite_consumption": null,
        "eat_time": null, "tastes": null, "eatverbs": null, "trash_type": null,
        "junkiness": null, "food_flags": null, "starting_reagent_purity": null,
        "resistance_flags": 4, "foodtypes": null, "crafting_complexity": 0,
        "preserved_food": 0, "decomp_type": null, "decomp_req_handle": 0,
        "decomposition_time": 0, "ant_attracting": 0 } },
    "/obj/item/food/monkeycube": { "parent": "/obj/item/food", "vars": { "name": "monkey cube" },
        "declared_vars": { "name": "monkey cube" } },
    "/obj/item/food/meatball": { "parent": "/obj/item/food", "vars": { "name": "meatball" },
        "declared_vars": { "name": "meatball" } },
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

const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"M" = (/obj/machinery/monkey_recycler,/turf/open/floor,/area/space)
"R" = (/obj/machinery/oven/range,/turf/open/floor,/area/space)
"b" = (/obj/item/food/meatball,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwww
wMbRw
wwwww
"}
"##;

const RECYCLER_AT: TilePos = TilePos::new(2, 2, 1);
const RANGE_AT: TilePos = TilePos::new(4, 2, 1);
const MONKEY_CUBE: &str = "/obj/item/food/monkeycube";

const STATES: [(&str, &str); 14] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("i.dmi", "toy"),
    ("i.dmi", "oven_tray"),
    ("c.dmi", "bottle"),
    ("kt.dmi", "pot"),
    ("k.dmi", "grinder"),
    ("k.dmi", "grinder_open"),
    ("k.dmi", "grinder_monkey"),
    ("k.dmi", "range_off"),
    ("k.dmi", "range_on"),
    ("k.dmi", "range_lid_closed"),
    ("k.dmi", "range_light_mask"),
    ("k.dmi", "range_on_flame"),
];

fn fixture(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cooking_machines_fixture")
        .join(test);
    let used = [
        "/obj/machinery/monkey_recycler",
        "/obj/machinery/oven/range",
        "/obj/item/plate/oven_tray",
        "/obj/item/reagent_containers/cup/soup_pot",
        "/obj/item/stock_parts/matter_bin",
        "/obj/item/stock_parts/servo",
        "/obj/item/circuitboard/machine/monkey_recycler",
        "/obj/item/food/meatball",
        MONKEY_CUBE,
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/space",
    ];
    let dir = write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)]);
    let types = DmTypes::parse(TYPES.as_bytes()).unwrap();
    let (chem, _) = ss13_mapload::reagents::chem_data(&types);
    std::fs::write(dir.join(ss13_reagents::CHEM_FILE), chem.to_ron()).unwrap();
    dir
}

fn server(test: &str) -> App {
    let assets = fixture(test);
    let mut app = testing::server_app(fixture_map(&assets, &["map.dmm"]), |_| {});
    app.update();
    app.update();
    app
}

fn machine(world: &mut World, path: &str) -> Entity {
    let mut q = world.query::<(Entity, &DmPower)>();
    q.iter(world)
        .find(|(_, p)| p.path == path)
        .map(|(e, _)| e)
        .expect("the mapped machine")
}

fn items_on(world: &World, pos: TilePos, path: &str) -> usize {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .filter(|&&e| world.get::<DmItem>(e).is_some_and(|i| i.path == path))
        .count()
}

/// Five downed monkeys are one cube's worth: `interact` makes it and empties the store; a
/// conscious monkey is refused.
#[test]
fn monkey_recycler_turns_monkeys_into_cubes() {
    let mut app = server("recycler");
    let world = app.world_mut();
    let recycler = machine(world, "/obj/machinery/monkey_recycler");
    assert_eq!(cube_production(world, recycler), 0.2);
    // `tell` only queues chat: any entity stands in for the client.
    let user = world.spawn(RECYCLER_AT).id();
    let actor = Actor {
        client: user,
        mob: user,
        item: None,
    };
    let awake = world
        .spawn((Species(SpeciesId::Monkey), Stat::Conscious, RECYCLER_AT))
        .id();
    assert!(ss13_game::monkey_recycler::mouse_drop_receive(
        world, actor, recycler, awake
    ));
    assert!(world.get_entity(awake).is_ok(), "it struggles too much");
    for _ in 0..5 {
        let monkey = world
            .spawn((Species(SpeciesId::Monkey), Stat::Dead, RECYCLER_AT))
            .id();
        assert!(ss13_game::monkey_recycler::mouse_drop_receive(
            world, actor, recycler, monkey
        ));
        assert!(world.get_entity(monkey).is_err(), "stuffed in");
    }
    assert_eq!(
        world.get::<MonkeyRecycler>(recycler).unwrap().stored_matter,
        1.0
    );
    let (_, lines) = ss13_game::examine::examine_lines(world, user, recycler);
    assert!(
        lines
            .iter()
            .any(|(_, l)| l.contains("Производит 0.2 кубиков")),
        "{lines:?}"
    );
    assert!(ss13_game::monkey_recycler::interact(world, user, recycler));
    world.flush();
    assert_eq!(items_on(world, RECYCLER_AT, MONKEY_CUBE), 1);
    assert_eq!(
        world.get::<MonkeyRecycler>(recycler).unwrap().stored_matter,
        0.0
    );
    assert!(ss13_game::monkey_recycler::interact(world, user, recycler));
    world.flush();
    assert_eq!(items_on(world, RECYCLER_AT, MONKEY_CUBE), 1, "nothing left");
    app.update();
    let world = app.world();
    let look = world.get::<Appearance>(recycler).unwrap();
    assert_eq!(look.overlays.len(), 1, "the grinder_monkey overlay");
}

/// Food on the closed range's tray lights its mask; the burner and the empty pot examine.
#[test]
fn range_glows_and_examines() {
    let mut app = server("range");
    let world = app.world_mut();
    let range = machine(world, "/obj/machinery/oven/range");
    let tray = world
        .get::<Oven>(range)
        .unwrap()
        .tray
        .expect("a mapped tray");
    let lit = |world: &World| {
        world
            .get::<Appearance>(range)
            .unwrap()
            .overlays
            .iter()
            .any(|o| o.plane == Some(EMISSIVE_PLANE))
    };
    assert!(!lit(world), "an empty tray");
    let meatball = {
        let mut q = world.query::<(Entity, &DmItem)>();
        q.iter(world)
            .find(|(_, i)| i.path == "/obj/item/food/meatball")
            .map(|(e, _)| e)
            .unwrap()
    };
    ss13_game::storage::put_inside(world, meatball, tray);
    ss13_game::cooking::refresh_look(world, range);
    assert!(lit(world), "the light mask with food on the tray");

    let user = world.spawn(RANGE_AT).id();
    let (_, lines) = ss13_game::examine::examine_lines(world, user, range);
    assert!(
        lines
            .iter()
            .any(|(_, l)| l == "Вы можете включить прожиг с помощью ПКМ."),
        "{lines:?}"
    );
    let pot = world.get::<Stove>(range).unwrap().container.expect("a pot");
    let (_, lines) = ss13_game::examine::examine_lines(world, user, pot);
    let text: Vec<&str> = lines.iter().map(|(_, l)| l.as_str()).collect();
    assert!(text.contains(&"Внутри вы можете увидеть:"), "{text:?}");
    assert!(text.contains(&"Ничего."), "{text:?}");
    assert!(
        text.contains(&"Есть место для еще 24 ингредиентов или 200 юнитов реагентов."),
        "{text:?}"
    );
}
