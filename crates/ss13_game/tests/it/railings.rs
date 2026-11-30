//! Railings and paper frames on a fixture station, server side: an airborne mob crosses a railing
//! both ways while a walker is stopped (tg `railing/CanPass`, `on_exit`), and a paper frame's paper
//! is drawn under its frame, torn while it is damaged (`paperframe/update_overlays`). Mobs are
//! moved with `MoveRequest` directly.

use std::path::Path;

use bevy::prelude::*;
use ss13_game::obj_damage::Integrity;
use ss13_game::spacemove::Weightless;
use ss13_game::species::{Species, SpeciesId};
use ss13_game::testing::{fixture_map, server_app, write_fixture};
use ss13_mapload::{DmObj, IconIndex};
use ss13_shared::{Appearance, Dir, Facing, TilePos};
use ss13_world::{Airborne, Density, FlyOver, MoveRequest, Mover, SpatialIndex};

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
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/item": { "parent": "/obj", "declared_vars": { "interaction_flags_item": 1 } },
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
    "/obj/structure": { "parent": "/obj" },
    "/obj/structure/railing": { "parent": "/obj/structure", "declared_vars": {
        "name": "railing", "icon": { "resource": "r.dmi" }, "icon_state": "railing",
        "density": 1, "anchored": 1, "flags_1": 2 } },
    "/obj/structure/window": { "parent": "/obj/structure", "declared_vars": {
        "icon": { "resource": "w.dmi" }, "icon_state": "window", "density": 1, "flags_1": 2,
        "layer": 3.2, "max_integrity": 50 } },
    "/obj/structure/window/paperframe": { "parent": "/obj/structure/window", "declared_vars": {
        "name": "paper frame", "icon": { "resource": "pf.dmi" }, "icon_state": "paperframes-0",
        "opacity": 1, "max_integrity": 15, "fulltile": 1, "flags_1": 8 } },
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
    "/area": { "parent": "/atom" },
    "/area/space": { "parent": "/area" }
  }
}"##;

/// Rows top-down: the last line is y = 1. A railing `r` facing north on (3,3), a paper frame
/// `P` on (6,3).
const MAP: &str = r##""f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"r" = (/obj/structure/railing{dir = 1},/turf/open/floor,/area/space)
"P" = (/obj/structure/window/paperframe,/turf/open/floor,/area/space)

(1,1,1) = {"
ffffffff
ffffffff
ffrffPff
ffffffff
sfffffff
"}
"##;

const RAILING: TilePos = TilePos::new(3, 3, 1);
const NORTH_OF_RAILING: TilePos = TilePos::new(3, 4, 1);
const FRAME: TilePos = TilePos::new(6, 3, 1);
const VARIATIONS: &str = "icons/obj/smooth_structures/structure_variations.dmi";

/// Manifest order = `IconStateId`.
const STATES: [(&str, &str); 8] = [
    ("t.dmi", "floor"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("r.dmi", "railing"),
    ("w.dmi", "window"),
    ("pf.dmi", "paperframes-0"),
    (VARIATIONS, "paper-whole"),
    (VARIATIONS, "paper-torn"),
];

fn fixture(test: &str) -> App {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("railings_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/obj/structure/railing",
        "/obj/structure/window/paperframe",
        "/turf/open/floor",
        "/turf/open/space/basic",
        "/area/space",
    ];
    let assets = write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)]);
    server_app(fixture_map(&assets, &["map.dmm"]), |_| {})
}

fn mob(app: &mut App, pos: TilePos) -> Entity {
    app.world_mut()
        .spawn((pos, Mover::new(0.0), Density, Facing(Dir::South)))
        .id()
}

fn pos(app: &App, e: Entity) -> TilePos {
    *app.world().get::<TilePos>(e).unwrap()
}

/// One step request and one tick; whether the mob moved.
fn walk(app: &mut App, entity: Entity, dir: Dir) -> bool {
    let before = pos(app, entity);
    app.world_mut().write_message(MoveRequest { entity, dir });
    app.update();
    pos(app, entity) != before
}

fn on_tile<T: Component>(app: &App, at: TilePos) -> Entity {
    let world = app.world();
    world
        .resource::<SpatialIndex>()
        .on_tile(at)
        .iter()
        .copied()
        .find(|&e| world.get::<T>(e).is_some())
        .unwrap_or_else(|| panic!("nothing at {at:?}"))
}

#[test]
fn a_flying_mob_crosses_a_railing_a_walker_does_not() {
    let mut app = fixture("fly");
    let railing = on_tile::<ss13_world::Border>(&app, RAILING);
    assert!(app.world().get::<FlyOver>(railing).is_some());

    // A walker: stopped on the way out and on the way in.
    let walker = mob(&mut app, RAILING);
    assert!(!walk(&mut app, walker, Dir::North));
    let outside = mob(&mut app, NORTH_OF_RAILING);
    assert!(!walk(&mut app, outside, Dir::South));
    app.world_mut().despawn(outside);
    assert!(app.world().get::<Airborne>(walker).is_none());
    // Not dense from here on, so the spirit can share its tile; borders ignore a mover's density.
    app.world_mut().entity_mut(walker).remove::<Density>();

    // A spirit (`TRAIT_MOVE_FLYING`) flies over both ways.
    let spirit = mob(&mut app, RAILING);
    app.world_mut()
        .entity_mut(spirit)
        .insert(Species(SpeciesId::Spirit));
    assert!(walk(&mut app, spirit, Dir::North));
    assert_eq!(pos(&app, spirit), NORTH_OF_RAILING);
    assert!(app.world().get::<Airborne>(spirit).is_some());
    assert!(walk(&mut app, spirit, Dir::South));
    assert_eq!(pos(&app, spirit), RAILING);

    // Floating without gravity (`TRAIT_MOVE_FLOATING`) too, and on the ground again it walks.
    app.world_mut()
        .entity_mut(walker)
        .insert(Weightless::default());
    assert!(walk(&mut app, walker, Dir::North));
    app.world_mut().entity_mut(walker).remove::<Weightless>();
    app.update();
    assert!(app.world().get::<Airborne>(walker).is_none());
    assert!(!walk(&mut app, walker, Dir::South));
}

#[test]
fn a_paper_frame_draws_its_paper_under_the_frame() {
    let mut app = fixture("paper");
    let frame = on_tile::<DmObj>(&app, FRAME);
    let icons = app.world().resource::<IconIndex>();
    let whole = icons.get(VARIATIONS, "paper-whole").unwrap();
    let torn = icons.get(VARIATIONS, "paper-torn").unwrap();
    let paper = |app: &App| {
        app.world()
            .get::<Appearance>(frame)
            .unwrap()
            .overlays
            .iter()
            .filter(|o| o.icon_state == whole || o.icon_state == torn)
            .map(|o| (o.icon_state, o.below))
            .collect::<Vec<_>>()
    };
    assert_eq!(paper(&app), [(whole, true)]);

    app.world_mut().get_mut::<Integrity>(frame).unwrap().current = 11.0;
    ss13_game::window_structures::refresh(app.world_mut(), frame);
    assert_eq!(paper(&app), [(torn, true)]);
    app.world_mut().get_mut::<Integrity>(frame).unwrap().current = 15.0;
    ss13_game::window_structures::refresh(app.world_mut(), frame);
    assert_eq!(paper(&app), [(whole, true)]);
}
