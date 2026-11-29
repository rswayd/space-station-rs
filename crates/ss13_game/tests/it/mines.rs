//! Landmines (`ss13_game::effects::mines`) on a fixture floor, server side: the pressure plate
//! (pressed on the step on, set off by the step off), a window pane passing over a mine, and the
//! AP mine's arming delay. Walkers are moved with `MoveRequest` directly (no client).

use std::path::Path;

use bevy::prelude::*;
use ss13_game::effects::mines::{MineArming, MinePlate};
use ss13_game::testing::{fixture_map, server_app, steps, write_fixture};
use ss13_mapload::{DmObj, DmTrigger};
use ss13_shared::{Dir, Facing, TilePos};
use ss13_world::{Border, MoveRequest, Mover, SpatialIndex};

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 }, "declared_vars": { "flags_1": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3 } },
    "/obj": { "parent": "/atom/movable" },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "m.dmi" }, "icon_state": "landmine", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/effect/mine": { "parent": "/obj/effect", "declared_vars": {
        "name": "dummy mine", "icon": { "resource": "m.dmi" }, "icon_state": "landmine",
        "anchored": 1 } },
    "/obj/effect/mine/shrapnel": { "parent": "/obj/effect/mine" },
    "/obj/effect/mine/shrapnel/capspawn": { "parent": "/obj/effect/mine/shrapnel" },
    "/mob": { "parent": "/atom/movable", "declared_vars": { "layer": 4, "density": 1 } },
    "/mob/living": { "parent": "/mob" },
    "/mob/living/carbon": { "parent": "/mob/living" },
    "/mob/living/carbon/human": { "parent": "/mob/living/carbon" },
    "/obj/item": { "parent": "/obj" },
    "/obj/item/card": { "parent": "/obj/item" },
    "/obj/item/card/id": { "parent": "/obj/item/card" },
    "/obj/item/card/id/advanced": { "parent": "/obj/item/card/id" },
    "/obj/item/clothing": { "parent": "/obj/item" },
    "/obj/item/clothing/under": { "parent": "/obj/item/clothing" },
    "/obj/item/clothing/under/color": { "parent": "/obj/item/clothing/under" },
    "/obj/item/clothing/under/color/grey": { "parent": "/obj/item/clothing/under/color" },
    "/obj/item/clothing/shoes": { "parent": "/obj/item/clothing" },
    "/obj/item/clothing/shoes/sneakers": { "parent": "/obj/item/clothing/shoes" },
    "/obj/item/clothing/shoes/sneakers/black": { "parent": "/obj/item/clothing/shoes/sneakers" },
    "/turf": { "parent": "/atom", "declared_vars": { "icon": { "resource": "t.dmi" } } },
    "/turf/open": { "parent": "/turf" },
    "/turf/open/floor": { "parent": "/turf/open", "declared_vars": { "icon_state": "floor" } },
    "/area": { "parent": "/atom" },
    "/area/space": { "parent": "/area" }
  }
}"##;

/// Rows top-down: the last line is y = 1. Dummy mines `M` at (3,1) and (3,3), the AP mine `C`
/// at (6,1).
const MAP: &str = r##""f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"M" = (/obj/effect/mine,/turf/open/floor,/area/space)
"C" = (/obj/effect/mine/shrapnel/capspawn,/turf/open/floor,/area/space)

(1,1,1) = {"
ffMffff
fffffff
sfMffCf
"}
"##;

const STATES: [(&str, &str); 3] = [
    ("t.dmi", "floor"),
    ("m.dmi", "landmine"),
    ("m.dmi", "landmine-inactive"),
];

fn fixture(test: &str) -> App {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("mines_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/obj/effect/mine",
        "/obj/effect/mine/shrapnel/capspawn",
        "/turf/open/floor",
        "/area/space",
    ];
    let assets = write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)]);
    let mut app = server_app(fixture_map(&assets, &["map.dmm"]), |_| {});
    app.update();
    app
}

/// An unanchored crate: not an effect, so it presses plates.
fn walker(app: &mut App, pos: TilePos) -> Entity {
    app.world_mut()
        .spawn((
            pos,
            Mover::new(0.0),
            Facing(Dir::East),
            DmObj {
                path: "/obj/structure/closet/crate".into(),
                ..default()
            },
        ))
        .id()
}

fn walk(app: &mut App, entity: Entity, dir: Dir) {
    app.world_mut().write_message(MoveRequest { entity, dir });
    app.update();
}

fn mine_at(app: &App, at: TilePos) -> Option<Entity> {
    let world = app.world();
    world
        .resource::<SpatialIndex>()
        .on_tile(at)
        .iter()
        .copied()
        .find(|&e| world.get::<DmTrigger>(e).is_some())
}

#[test]
fn stepping_off_the_pressed_plate_sets_it_off() {
    let mut app = fixture("plate");
    let at = TilePos::new(3, 1, 1);
    let mine = mine_at(&app, at).expect("the mapped mine");
    let w = walker(&mut app, TilePos::new(2, 1, 1));
    walk(&mut app, w, Dir::East);
    assert_eq!(app.world().get::<MinePlate>(mine), Some(&MinePlate(w)));
    assert!(
        mine_at(&app, at).is_some(),
        "pressing the plate is only a click"
    );
    walk(&mut app, w, Dir::East);
    assert!(mine_at(&app, at).is_none(), "stepping off sets it off");

    // Teleported off the plate: set off all the same.
    let at = TilePos::new(3, 3, 1);
    let w = walker(&mut app, TilePos::new(2, 3, 1));
    walk(&mut app, w, Dir::East);
    assert!(mine_at(&app, at).is_some());
    app.world_mut().entity_mut(w).insert(TilePos::new(7, 3, 1));
    app.update();
    assert!(
        mine_at(&app, at).is_none(),
        "a teleport off the plate sets it off"
    );
}

#[test]
fn a_teleport_onto_the_mine_presses_its_plate() {
    let mut app = fixture("teleport_on");
    let at = TilePos::new(3, 1, 1);
    let mine = mine_at(&app, at).expect("the mapped mine");
    let w = walker(&mut app, TilePos::new(7, 3, 1));
    app.update();
    app.world_mut().entity_mut(w).insert(at);
    app.update();
    assert_eq!(app.world().get::<MinePlate>(mine), Some(&MinePlate(w)));
}

#[test]
fn a_window_pane_facing_its_move_passes_over_and_sets_it_off() {
    let mut app = fixture("border");
    let at = TilePos::new(3, 3, 1);
    let pane = walker(&mut app, TilePos::new(2, 3, 1));
    app.world_mut()
        .entity_mut(pane)
        .insert(Border::facing(Dir::East, false));
    walk(&mut app, pane, Dir::East);
    assert!(mine_at(&app, at).is_none(), "a pane passing over it");

    // One facing across the move does not touch the other mine.
    let at = TilePos::new(3, 1, 1);
    let side = walker(&mut app, TilePos::new(2, 1, 1));
    app.world_mut()
        .entity_mut(side)
        .insert(Border::facing(Dir::North, false));
    walk(&mut app, side, Dir::East);
    walk(&mut app, side, Dir::East);
    assert!(mine_at(&app, at).is_some());
}

#[test]
fn the_ap_mine_arms_three_seconds_after_it_appears() {
    let mut app = fixture("arming");
    let at = TilePos::new(6, 1, 1);
    let mine = mine_at(&app, at).expect("the AP mine");
    assert!(app.world().get::<MineArming>(mine).is_some());
    // Inactive: crossing it does nothing.
    let w = walker(&mut app, TilePos::new(5, 1, 1));
    walk(&mut app, w, Dir::East);
    walk(&mut app, w, Dir::East);
    assert!(mine_at(&app, at).is_some());
    for _ in 0..steps(3.5) {
        app.update();
    }
    assert!(app.world().get::<MineArming>(mine).is_none(), "armed");
    walk(&mut app, w, Dir::West);
    assert_eq!(app.world().get::<MinePlate>(mine), Some(&MinePlate(w)));
}
