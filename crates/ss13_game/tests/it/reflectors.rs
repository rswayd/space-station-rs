//! Reflectors over real WebTransport on 127.0.0.1: five glass finish a frame into a reflector,
//! its window turns it (presets and steps, simplified to one turn), a screwdriver locks the
//! rotation, a lit welder welds it down (then the wrench refuses) and cuts it free, a wrench
//! dismantles it into its iron and glass; the mapping reflector refuses every tool.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::inventory::{CarriedBy, Inventory};
use ss13_game::power::emitter::Reflector;
use ss13_game::reflector_ui::{ANGLE, CALCULATE, ROTATE, ReflectorUi};
use ss13_game::reflectors::ReflectorFrame;
use ss13_game::testing::{self, Drive, fixture_map, write_fixture};
use ss13_game::tools::{Stack, Welder};
use ss13_mapload::{DmItem, DmObj};
use ss13_net::ui::client::UiMessageReceived;
use ss13_shared::{Appearance, TilePos};
use ss13_shared::ui::UiServerMessage;
use ss13_tgui::UiInterface;
use ss13_world::SpatialIndex;

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0 } },
    "/obj": { "parent": "/atom/movable", "declared_vars": { "force": 0, "damtype": "brute",
        "obj_flags": 2, "max_integrity": 100 } },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/structure": { "parent": "/obj", "declared_vars": { "anchored": 1 } },
    "/obj/structure/reflector": { "parent": "/obj/structure", "declared_vars": {
        "name": "reflector base", "icon": { "resource": "s.dmi" }, "icon_state": "reflector_map",
        "anchored": 0, "density": 0, "rotation_angle": -1 } },
    "/obj/structure/reflector/single": { "parent": "/obj/structure/reflector",
        "declared_vars": { "name": "reflector", "density": 1 } },
    "/obj/structure/reflector/single/mapping": { "parent": "/obj/structure/reflector/single",
        "declared_vars": { "anchored": 1 } },
    "/obj/structure/reflector/double": { "parent": "/obj/structure/reflector",
        "declared_vars": { "name": "double sided reflector", "density": 1 } },
    "/obj/structure/reflector/box": { "parent": "/obj/structure/reflector",
        "declared_vars": { "name": "reflector box", "density": 1 } },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8,
        "tool_behaviour": null, "toolspeed": 1, "heat": 0 } },
    "/obj/item/screwdriver": { "parent": "/obj/item", "declared_vars": {
        "tool_behaviour": "screwdriver" } },
    "/obj/item/wrench": { "parent": "/obj/item", "declared_vars": {
        "tool_behaviour": "wrench" } },
    "/obj/item/weldingtool": { "parent": "/obj/item", "declared_vars": {
        "tool_behaviour": "welder", "max_fuel": 20, "heat": 3800 } },
    "/obj/item/stack": { "parent": "/obj/item", "declared_vars": { "amount": 1, "max_amount": 50 } },
    "/obj/item/stack/sheet": { "parent": "/obj/item/stack" },
    "/obj/item/stack/sheet/iron": { "parent": "/obj/item/stack/sheet" },
    "/obj/item/stack/sheet/glass": { "parent": "/obj/item/stack/sheet" },
    "/obj/item/stack/sheet/rglass": { "parent": "/obj/item/stack/sheet" },
    "/obj/item/stack/sheet/mineral": { "parent": "/obj/item/stack/sheet" },
    "/obj/item/stack/sheet/mineral/diamond": { "parent": "/obj/item/stack/sheet/mineral" },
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
    "/area": { "parent": "/atom" },
    "/area/space": { "parent": "/area" }
  }
}"##;

/// Rows top-down, the last line is y = 1. The spawn `s` (3,2) between a frame `F` (2,2) and a
/// mapping reflector `M` (4,2).
const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"F" = (/obj/structure/reflector,/turf/open/floor,/area/space)
"M" = (/obj/structure/reflector/single/mapping,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwww
wfffw
wFsMw
wwwww
"}
"##;

const FRAME: TilePos = TilePos::new(2, 2, 1);
const MAPPING: TilePos = TilePos::new(4, 2, 1);

const STATES: [(&str, &str); 10] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "toy"),
    ("s.dmi", "reflector_map"),
    ("s.dmi", "reflector_base"),
    ("s.dmi", "reflector"),
    ("s.dmi", "reflector_double"),
    ("s.dmi", "reflector_box"),
];

fn fixture_assets() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("reflectors_fixture");
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/obj/structure/reflector",
        "/obj/structure/reflector/single",
        "/obj/structure/reflector/single/mapping",
        "/obj/structure/reflector/double",
        "/obj/structure/reflector/box",
        "/obj/item/screwdriver",
        "/obj/item/wrench",
        "/obj/item/weldingtool",
        "/obj/item/stack/sheet/iron",
        "/obj/item/stack/sheet/glass",
        "/obj/item/stack/sheet/rglass",
        "/obj/item/stack/sheet/mineral/diamond",
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/space",
    ];
    write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)])
}

#[derive(Resource, Default)]
struct Received {
    windows: Vec<(u32, String)>,
}

fn record(mut ui: MessageReader<UiMessageReceived>, mut received: ResMut<Received>) {
    for UiMessageReceived(message) in ui.read() {
        if let UiServerMessage::Open {
            window, interface, ..
        } = message
        {
            received.windows.push((*window, interface.clone()));
        }
    }
}

struct Station(testing::Station);

ss13_game::drive_station!(Station, 0);

impl Station {
    fn start() -> Self {
        let assets = fixture_assets();
        let mut s = testing::Station::start(fixture_map(&assets, &["map.dmm"]), |_| {});
        s.join("p0", |app| {
            app.init_resource::<Received>().add_systems(Update, record);
        });
        // A good mood speeds tool use up (`crate::actionspeed`); the timings are tg's bare ones.
        s.without_mood();
        Self(s)
    }

    fn mob(&self) -> Entity {
        self.players[0].mob
    }

    fn obj_on(&self, pos: TilePos, path: &str) -> Option<Entity> {
        let world = self.server.world();
        (world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied())
        .find(|&e| world.get::<DmObj>(e).is_some_and(|o| o.path == path))
    }

    fn stack_on(&self, pos: TilePos, path: &str) -> u32 {
        let world = self.server.world();
        (world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied())
        .filter(|&e| world.get::<DmItem>(e).is_some_and(|i| i.path == path))
        .filter_map(|e| world.get::<Stack>(e).map(|s| s.amount))
        .sum()
    }

    /// A new `path` item straight into the active hand, the old one gone.
    fn give_new(&mut self, path: &str) -> Entity {
        let mob = self.mob();
        let world = self.server.world_mut();
        let old = {
            let inventory = world.get::<Inventory>(mob).unwrap();
            inventory.hands[inventory.active]
        };
        if let Some(old) = old {
            world.despawn(old);
        }
        let item = ss13_game::construction::spawn_obj(world, path, TilePos::new(3, 3, 1)).unwrap();
        world
            .entity_mut(item)
            .remove::<TilePos>()
            .insert(CarriedBy(mob));
        let mut inventory = world.get_mut::<Inventory>(mob).unwrap();
        let hand = inventory.active;
        inventory.hands[hand] = Some(item);
        item
    }

    fn empty_hand(&mut self) {
        let mob = self.mob();
        let world = self.server.world_mut();
        let old = {
            let inventory = world.get::<Inventory>(mob).unwrap();
            inventory.hands[inventory.active]
        };
        if let Some(old) = old.filter(|&e| world.get_entity(e).is_ok()) {
            world.despawn(old);
        }
        let mut inventory = world.get_mut::<Inventory>(mob).unwrap();
        let hand = inventory.active;
        inventory.hands[hand] = None;
    }

    fn angle(&self, e: Entity) -> f64 {
        self.get::<Reflector>(e).angle
    }

    fn anchored(&self, e: Entity) -> bool {
        ss13_game::obj_damage::anchored(self.server.world(), e)
    }
}

#[test]
fn frame_finishes_turns_welds_and_comes_apart() {
    let mut s = Station::start();
    let frame = s.obj_on(FRAME, "/obj/structure/reflector").unwrap();
    assert!(
        s.try_get::<Reflector>(frame).is_none(),
        "a bare frame reflects nothing"
    );

    // Four glass sheets are not enough; five make a reflector facing the map's south.
    let glass = s.give_new("/obj/item/stack/sheet/glass");
    s.server.world_mut().get_mut::<Stack>(glass).unwrap().amount = 4;
    s.run_for(1.0);
    s.click(0, frame);
    s.run_for(1.0);
    assert!(s.obj_on(FRAME, "/obj/structure/reflector").is_some());
    s.server.world_mut().get_mut::<Stack>(glass).unwrap().amount = 5;
    s.click(0, frame);
    s.run_until("a reflector", |s| {
        s.obj_on(FRAME, "/obj/structure/reflector/single").is_some()
    });
    let reflector = s.obj_on(FRAME, "/obj/structure/reflector/single").unwrap();
    assert!(s.obj_on(FRAME, "/obj/structure/reflector").is_none());
    assert_eq!(s.angle(reflector), 180.0);

    // The window turns it: a preset, then a step back past zero.
    s.empty_hand();
    s.run_until("replicated", |s| s.net_id(0, reflector).is_some());
    s.click(0, reflector);
    s.run_until("Reflector opens", |s| {
        s.players[0]
            .app
            .world()
            .resource::<Received>()
            .windows
            .iter()
            .any(|(_, i)| i == ReflectorUi::NAME)
    });
    let window = s.players[0]
        .app
        .world()
        .resource::<Received>()
        .windows
        .last()
        .unwrap()
        .0;
    s.act(0, window, ROTATE, &[(ANGLE, "0")]);
    s.run_until("turned north", |s| s.angle(reflector) == 0.0);
    s.act(0, window, CALCULATE, &[(ANGLE, "-15")]);
    s.run_until("a step back", |s| s.angle(reflector) == 345.0);
    // Only the mirror turns, the base stays upright.
    s.run_until("the deflector turned", |s| {
        let a = s.get::<Appearance>(reflector);
        a.rotation == 0 && a.overlays.iter().map(|o| o.rotation).eq([345])
    });

    // A screwdriver locks the rotation: the window's acts do nothing.
    s.give_new("/obj/item/screwdriver");
    s.run_for(1.0);
    s.click(0, reflector);
    s.run_until("locked", |s| !s.get::<ReflectorFrame>(reflector).can_rotate);
    s.act(0, window, ROTATE, &[(ANGLE, "90")]);
    s.run_for(1.0);
    assert_eq!(s.angle(reflector), 345.0);

    // A lit welder welds it to the floor in 2 s; the wrench then refuses.
    let welder = s.give_new("/obj/item/weldingtool");
    s.server.world_mut().get_mut::<Welder>(welder).unwrap().on = true;
    s.run_for(1.0);
    s.click(0, reflector);
    s.run_until("welded", |s| s.anchored(reflector));
    s.give_new("/obj/item/wrench");
    s.run_for(1.0);
    s.click(0, reflector);
    s.run_for(10.0);
    assert!(s.obj_on(FRAME, "/obj/structure/reflector/single").is_some());

    // Cut free, the wrench takes 8 s to leave 5 iron and its 5 glass.
    let welder = s.give_new("/obj/item/weldingtool");
    s.server.world_mut().get_mut::<Welder>(welder).unwrap().on = true;
    s.run_for(1.0);
    s.click(0, reflector);
    s.run_until("cut free", |s| !s.anchored(reflector));
    s.give_new("/obj/item/wrench");
    s.run_for(1.0);
    s.click(0, reflector);
    let started = s.now();
    s.run_until_for(15.0, "dismantled", |s| {
        s.obj_on(FRAME, "/obj/structure/reflector/single").is_none()
    });
    assert!(s.now() - started >= 7.9, "8 s, got {}", s.now() - started);
    assert_eq!(s.stack_on(FRAME, "/obj/item/stack/sheet/iron"), 5);
    assert_eq!(s.stack_on(FRAME, "/obj/item/stack/sheet/glass"), 5);
}

#[test]
fn the_mapping_reflector_refuses_tools() {
    let mut s = Station::start();
    let fixed = s
        .obj_on(MAPPING, "/obj/structure/reflector/single/mapping")
        .unwrap();
    assert!(s.get::<ReflectorFrame>(fixed).admin);
    s.give_new("/obj/item/screwdriver");
    s.run_for(1.0);
    s.click(0, fixed);
    s.run_for(1.0);
    assert!(!s.get::<ReflectorFrame>(fixed).can_rotate, "stays locked");
    s.give_new("/obj/item/wrench");
    s.run_for(1.0);
    s.click(0, fixed);
    s.run_for(10.0);
    assert!(
        s.obj_on(MAPPING, "/obj/structure/reflector/single/mapping")
            .is_some()
    );
}
