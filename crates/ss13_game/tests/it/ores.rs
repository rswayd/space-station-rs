//! Ore stacks on a fixture station without clients (`ss13_game::mining::ores`): a stack shows a
//! chunk per unit over one (at most 9) and drops them as it shrinks; fire melts it; any blast
//! blows sand away; an ash storm makes sand on the ground fade out; an ore container takes ore
//! and gives a stack back onto the user's tile; a crystal breaks off a polycrystal into the
//! empty hand; ore updates reach the requests consoles that take them; the furnace melts sheets
//! from its input tile and puts its material out while on, the unloader moves ore along.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::explosions::Severity;
use ss13_game::health::Health;
use ss13_game::inventory::Inventory;
use ss13_game::mining::ores::{self, Fading, OreChunks};
use ss13_game::storage::StoredIn;
use ss13_game::testing::{self, fixture_map, write_fixture};
use ss13_game::tools::{Stack, stack_amount, use_stack};
use ss13_mapload::{Areas, DmItem, DmObj};
use ss13_shared::{Appearance, TilePos};
use ss13_world::SpatialIndex;

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0, "pass_flags_self": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0 } },
    "/obj": { "parent": "/atom/movable", "declared_vars": { "max_integrity": 100,
        "req_access": null } },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "w_class": 3, "tool_behaviour": null,
        "toolspeed": 1,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null } },
    "/obj/item/stack": { "parent": "/obj/item", "declared_vars": { "amount": 1,
        "max_amount": 50, "merge_type": null, "singular_name": null } },
    "/obj/item/stack/sheet": { "parent": "/obj/item/stack" },
    "/obj/item/stack/sheet/iron": { "parent": "/obj/item/stack/sheet", "declared_vars": {
        "name": "iron", "merge_type": { "path": "/obj/item/stack/sheet/iron" } } },
    "/obj/item/stack/sheet/mineral": { "parent": "/obj/item/stack/sheet" },
    "/obj/item/stack/sheet/mineral/wood": { "parent": "/obj/item/stack/sheet/mineral",
        "declared_vars": { "name": "wooden plank",
        "merge_type": { "path": "/obj/item/stack/sheet/mineral/wood" } } },
    "/obj/item/stack/sheet/bluespace_crystal": { "parent": "/obj/item/stack/sheet",
        "declared_vars": { "name": "bluespace polycrystal",
        "merge_type": { "path": "/obj/item/stack/sheet/bluespace_crystal" } } },
    "/obj/item/stack/ore": { "parent": "/obj/item/stack", "declared_vars": { "points": 0,
        "refined_type": null, "name": "rock", "scan_state": "" } },
    "/obj/item/stack/ore/glass": { "parent": "/obj/item/stack/ore", "declared_vars": {
        "name": "sand", "merge_type": { "path": "/obj/item/stack/ore/glass" } } },
    "/obj/item/stack/ore/iron": { "parent": "/obj/item/stack/ore", "declared_vars": {
        "name": "iron ore", "points": 1, "merge_type": { "path": "/obj/item/stack/ore/iron" },
        "refined_type": { "path": "/obj/item/stack/sheet/iron" } } },
    "/obj/item/stack/ore/bluespace_crystal": { "parent": "/obj/item/stack/ore",
        "declared_vars": { "name": "bluespace crystal", "points": 50,
        "merge_type": { "path": "/obj/item/stack/ore/bluespace_crystal" } } },
    "/obj/item/stack/ore/bluespace_crystal/refined": {
        "parent": "/obj/item/stack/ore/bluespace_crystal", "declared_vars": {
        "name": "refined bluespace crystal", "points": 0,
        "merge_type": { "path": "/obj/item/stack/ore/bluespace_crystal/refined" } } },
    "/obj/structure": { "parent": "/obj", "declared_vars": { "anchored": 1 } },
    "/obj/structure/ore_container": { "parent": "/obj/structure", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy" } },
    "/obj/structure/ore_container/food_trough": { "parent": "/obj/structure/ore_container",
        "declared_vars": { "density": 1 } },
    "/obj/structure/ore_container/food_trough/raptor_trough": {
        "parent": "/obj/structure/ore_container/food_trough",
        "declared_vars": { "name": "raptor trough" } },
    "/obj/machinery": { "parent": "/obj", "declared_vars": { "anchored": 1, "density": 1,
        "icon": { "resource": "m.dmi" }, "icon_state": "machine" } },
    "/obj/machinery/mineral": { "parent": "/obj/machinery", "declared_vars": {
        "input_dir": 1, "output_dir": 2 } },
    "/obj/machinery/mineral/processing_unit": { "parent": "/obj/machinery/mineral",
        "declared_vars": { "name": "furnace" } },
    "/obj/machinery/mineral/processing_unit_console": { "parent": "/obj/machinery/mineral",
        "declared_vars": { "name": "production machine console" } },
    "/obj/machinery/mineral/unloading_machine": { "parent": "/obj/machinery/mineral",
        "declared_vars": { "name": "unloading machine", "input_dir": 8, "output_dir": 4 } },
    "/mob": { "parent": "/atom/movable", "declared_vars": { "layer": 4, "density": 1 } },
    "/obj/item/card": { "parent": "/obj/item" },
    "/obj/item/card/id": { "parent": "/obj/item/card", "declared_vars": {
        "access": { "list": [] }, "slot_flags": 256 } },
    "/obj/item/card/id/advanced": { "parent": "/obj/item/card/id" },
    "/obj/item/clothing": { "parent": "/obj/item" },
    "/obj/item/clothing/under": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 2 } },
    "/obj/item/clothing/under/color": { "parent": "/obj/item/clothing/under" },
    "/obj/item/clothing/under/color/grey": { "parent": "/obj/item/clothing/under/color" },
    "/obj/item/clothing/shoes": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 128 } },
    "/obj/item/clothing/shoes/sneakers": { "parent": "/obj/item/clothing/shoes" },
    "/obj/item/clothing/shoes/sneakers/black": { "parent": "/obj/item/clothing/shoes/sneakers" },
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
    "/area": { "parent": "/atom" },
    "/area/space": { "parent": "/area" }
  }
}"##;

/// Rows top-down, the last line is y = 1: the trough `T` at (4,2).
const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"T" = (/obj/structure/ore_container/food_trough/raptor_trough,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwwww
wsfffw
wffTfw
wwwwww
"}
"##;

/// The furnace `P` (3,4) with its console `C` (4,4), the unloader `U` (6,2).
const FURNACE_MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"P" = (/obj/machinery/mineral/processing_unit,/turf/open/floor,/area/space)
"C" = (/obj/machinery/mineral/processing_unit_console,/turf/open/floor,/area/space)
"U" = (/obj/machinery/mineral/unloading_machine,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwwwwww
wsfffffw
wfPCfffw
wffffffw
wffffUfw
wwwwwwww
"}
"##;

const FLOOR: TilePos = TilePos::new(2, 2, 1);
const NEXT_TO_TROUGH: TilePos = TilePos::new(3, 2, 1);
const TROUGH_AT: TilePos = TilePos::new(4, 2, 1);
const IRON_ORE: &str = "/obj/item/stack/ore/iron";
const SAND: &str = "/obj/item/stack/ore/glass";
const POLYCRYSTAL: &str = "/obj/item/stack/sheet/bluespace_crystal";

const STATES: [(&str, &str); 6] = [
    ("m.dmi", "machine"),
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "toy"),
];

fn fixture_assets() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("ores_fixture");
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/obj/item/stack/ore/iron",
        "/obj/item/stack/ore/glass",
        "/obj/item/stack/ore/bluespace_crystal/refined",
        "/obj/item/stack/sheet/iron",
        "/obj/item/stack/sheet/mineral/wood",
        "/obj/item/stack/sheet/bluespace_crystal",
        "/obj/structure/ore_container/food_trough/raptor_trough",
        "/obj/machinery/mineral/processing_unit",
        "/obj/machinery/mineral/processing_unit_console",
        "/obj/machinery/mineral/unloading_machine",
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/space",
    ];
    write_fixture(
        &dir,
        TYPES,
        &used,
        &STATES,
        &[("map.dmm", MAP), ("furnace.dmm", FURNACE_MAP)],
    )
}

fn spawn(app: &mut App, path: &str, at: TilePos, amount: u32) -> Entity {
    ss13_game::construction::spawn_stack(app.world_mut(), path, at, amount).expect(path)
}

fn chunks(app: &App, ore: Entity) -> Vec<[i16; 2]> {
    app.world()
        .get::<OreChunks>(ore)
        .map(|c| c.0.clone())
        .unwrap_or_default()
}

#[test]
fn ore_chunks_fire_sand_storms_and_containers() {
    let assets = fixture_assets();
    let mut app = testing::server_app(fixture_map(&assets, &["map.dmm"]), |_| {});
    app.update();

    // Five units: four extra chunks within 8 pixels, the stack itself scattered.
    let ore = spawn(&mut app, IRON_ORE, FLOOR, 5);
    app.update();
    app.update();
    let drawn = chunks(&app, ore);
    assert_eq!(drawn.len(), 4);
    assert!(drawn.iter().flatten().all(|o| (-8..=8).contains(o)));
    let look = app.world().get::<Appearance>(ore).unwrap();
    assert_eq!(look.overlays.len(), 4);
    let [x, y] = look.pixel_offset;
    assert!((-8..=8).contains(&x) && (-8..=0).contains(&y));
    // Down to two: the first chunk stays.
    use_stack(app.world_mut(), ore, 3);
    app.update();
    assert_eq!(chunks(&app, ore), drawn[..1].to_vec());

    // Fire melts it.
    ss13_game::fire::fire_act(app.world_mut(), ore, 1000.0);
    assert!(app.world().get_entity(ore).is_err(), "melted");

    // Any blast blows sand away; other ore only goes in a devastating one.
    let sand = spawn(&mut app, SAND, FLOOR, 2);
    assert!(ss13_game::mining::rocks::item_ex_act(
        app.world_mut(),
        sand,
        Severity::Light
    ));
    assert!(app.world().get_entity(sand).is_err(), "sand blown away");
    let ore = spawn(&mut app, IRON_ORE, FLOOR, 2);
    ss13_game::mining::rocks::item_ex_act(app.world_mut(), ore, Severity::Heavy);
    assert!(app.world().get_entity(ore).is_ok(), "ore stays");

    // A storm over the area: the sand on the ground fades out and is gone in 3 s.
    let sand = spawn(&mut app, SAND, FLOOR, 1);
    let area = app
        .world()
        .resource::<Areas>()
        .area_at(FLOOR)
        .expect("area");
    ores::storm_hits(app.world_mut(), &[1], &HashSet::from([area]));
    assert!(app.world().get::<Fading>(sand).is_some());
    assert!(app.world().get::<Fading>(ore).is_none(), "only sand");
    for _ in 0..testing::steps(3.5) {
        app.update();
    }
    assert!(app.world().get_entity(sand).is_err(), "faded out");

    // The ore container takes the ore and gives it back onto the user's tile.
    let world = app.world();
    let trough = world
        .resource::<SpatialIndex>()
        .on_tile(TROUGH_AT)
        .iter()
        .copied()
        .find(|&e| world.get::<DmObj>(e).is_some())
        .expect("trough");
    let user = app
        .world_mut()
        .spawn((NEXT_TO_TROUGH, Health::default()))
        .id();
    assert!(ores::container_interaction(
        app.world_mut(),
        user,
        ore,
        trough
    ));
    assert_eq!(app.world().get::<StoredIn>(ore).map(|s| s.0), Some(trough));
    ores::withdraw(app.world_mut(), trough, user, ore.to_bits());
    assert_eq!(app.world().get::<TilePos>(ore), Some(&NEXT_TO_TROUGH));
    assert!(app.world().get::<StoredIn>(ore).is_none());

    // A crystal breaks off the polycrystal in the other hand into the empty one.
    let poly = spawn(&mut app, POLYCRYSTAL, NEXT_TO_TROUGH, 2);
    let miner = app
        .world_mut()
        .spawn((
            NEXT_TO_TROUGH,
            Inventory {
                hands: [None, Some(poly)],
                ..default()
            },
        ))
        .id();
    app.world_mut().entity_mut(poly).remove::<TilePos>();
    assert!(ores::break_off_crystal(
        app.world_mut(),
        Entity::PLACEHOLDER,
        miner,
        poly,
        0
    ));
    let crystal = app.world().get::<Inventory>(miner).unwrap().hands[0].expect("in hand");
    assert_eq!(
        app.world().get::<DmItem>(crystal).map(|i| i.path.as_str()),
        Some(ores::REFINED_CRYSTAL)
    );
    assert_eq!(app.world().get::<Stack>(crystal).map(|s| s.amount), Some(1));
    assert_eq!(stack_amount(app.world(), poly), 1);
}

#[test]
fn ore_updates_reach_only_the_consoles_that_take_them() {
    use ss13_game::wallmount::requests::{RequestsConsole, send_ore_update};
    let assets = fixture_assets();
    let mut app = testing::server_app(fixture_map(&assets, &["map.dmm"]), |_| {});
    app.update();
    let world = app.world_mut();
    let listening = world
        .spawn((
            FLOOR,
            RequestsConsole {
                department: "Cargo Bay".into(),
                receive_ore_updates: true,
                ..default()
            },
        ))
        .id();
    let deaf = world
        .spawn((
            NEXT_TO_TROUGH,
            RequestsConsole {
                department: "Mining".into(),
                ..default()
            },
        ))
        .id();
    let stock = vec![("Iron".to_owned(), "12.5 sheets".to_owned())];
    assert!(send_ore_update(
        world,
        Some(FLOOR),
        "Ore Redemption Machine",
        "Now available in Cargo Bay:",
        stock.clone()
    ));
    let got = &world.get::<RequestsConsole>(listening).unwrap().messages;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].content, "Now available in Cargo Bay:");
    assert_eq!(got[0].appended, stock);
    assert_eq!(got[0].request_type, "Ore Update");
    assert!(
        world
            .get::<RequestsConsole>(deaf)
            .unwrap()
            .messages
            .is_empty()
    );
}

fn iron_research() -> ss13_game::science::techweb::ResearchDb {
    use ss13_mapload::research::{MaterialDef, ResearchData};
    ss13_game::science::techweb::ResearchDb::new(ResearchData {
        materials: vec![MaterialDef {
            id: "/datum/material/iron".into(),
            name: "iron".into(),
            sheet_type: Some("/obj/item/stack/sheet/iron".into()),
            color: None,
        }],
        stacks: vec![(
            "/obj/item/stack/sheet/iron".into(),
            vec![("/datum/material/iron".into(), 100.0)],
        )],
        ..default()
    })
}

#[test]
fn the_furnace_melts_and_casts_and_the_unloader_moves_ore() {
    use ss13_game::mining::processing::{self, ProcessingAct, ProcessingConsole, ProcessingUnit};
    let assets = fixture_assets();
    let mut app = testing::server_app(fixture_map(&assets, &["furnace.dmm"]), |app| {
        app.insert_resource(iron_research());
    });
    app.update();
    let (furnace_at, console_at) = (TilePos::new(3, 4, 1), TilePos::new(4, 4, 1));
    let find = |app: &App, pos: TilePos, f: &dyn Fn(&World, Entity) -> bool| {
        let world = app.world();
        world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied()
            .find(|&e| f(world, e))
    };
    let furnace = find(&app, furnace_at, &|w, e| {
        w.get::<ProcessingUnit>(e).is_some()
    })
    .expect("furnace set up");
    let console = find(&app, console_at, &|w, e| {
        w.get::<ProcessingConsole>(e).is_some()
    })
    .expect("console linked");
    assert_eq!(
        app.world().get::<ProcessingConsole>(console).map(|c| c.0),
        Some(furnace)
    );

    // Three sheets on the input tile (north) go into the furnace.
    let sheets = spawn(
        &mut app,
        "/obj/item/stack/sheet/iron",
        TilePos::new(3, 5, 1),
        3,
    );
    app.update();
    app.update();
    assert!(app.world().get_entity(sheets).is_err(), "melted in");
    let store = app
        .world()
        .get::<ss13_game::science::lathe::MaterialStore>(furnace)
        .unwrap();
    assert_eq!(store.amounts, vec![300]);

    // On: a sheet a step onto the output tile (south), then off when empty.
    processing::apply(app.world_mut(), furnace, ProcessingAct::Toggle);
    for _ in 0..testing::steps(1.5) {
        app.update();
    }
    let world = app.world();
    let cast: u32 = world
        .resource::<SpatialIndex>()
        .on_tile(TilePos::new(3, 3, 1))
        .iter()
        .filter(|&&e| {
            world
                .get::<DmItem>(e)
                .is_some_and(|i| i.path == "/obj/item/stack/sheet/iron")
        })
        .map(|&e| stack_amount(world, e))
        .sum();
    assert_eq!(cast, 3);
    assert!(!app.world().get::<ProcessingUnit>(furnace).unwrap().on);

    // The unloader takes ore from the west onto the east.
    let ore = spawn(&mut app, IRON_ORE, TilePos::new(5, 2, 1), 2);
    app.update();
    app.update();
    assert_eq!(
        app.world().get::<TilePos>(ore),
        Some(&TilePos::new(7, 2, 1))
    );
}
