//! Vermin on a fixture station (`ss13_game::mobs::vermin`): the hauberoach's spike hurts a
//! walker and spares the roach; cheese heals a hurt mouse; a snail hides in its shell with a
//! 5 s cooldown and pops out when it moves.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::health::{DamageType, Health};
use ss13_game::mobs::vermin::SnailShell;
use ss13_game::testing::{self, Drive, fixture_map, write_fixture};
use ss13_mapload::{DmItem, DmMob};
use ss13_shared::{Appearance, Dir, TilePos};

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0 } },
    "/obj": { "parent": "/atom/movable" },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "attack_speed": 8 } },
    "/obj/item/food": { "parent": "/obj/item" },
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
    "/obj/item/food/cheese": { "parent": "/obj/item/food", "declared_vars": {
        "name": "cheese" } },
    "/mob": { "parent": "/atom/movable", "declared_vars": { "layer": 4, "density": 1,
        "faction": { "expr": "list(FACTION_NEUTRAL)" } } },
    "/mob/living": { "parent": "/mob", "declared_vars": { "maxHealth": 100, "health": 100 } },
    "/mob/living/carbon": { "parent": "/mob/living" },
    "/mob/living/carbon/human": { "parent": "/mob/living/carbon", "declared_vars": {
        "icon": { "resource": "h.dmi" }, "icon_state": "human_basic" } },
    "/mob/living/basic": { "parent": "/mob/living", "declared_vars": {
        "maxHealth": 20, "health": 20, "speed": 1, "melee_attack_cooldown": 20,
        "attack_verb_continuous": "атакует", "attack_verb_simple": "атакует",
        "response_help_continuous": "тычет", "response_help_simple": "тычет",
        "response_harm_continuous": "пихает", "response_harm_simple": "пихает",
        "unsuitable_atmos_damage": 0, "minimum_survivable_temperature": 0,
        "maximum_survivable_temperature": 100000, "melee_damage_type": "brute",
        "icon": { "resource": "m.dmi" } } },
    "/mob/living/basic/cockroach": { "parent": "/mob/living/basic", "declared_vars": {
        "name": "cockroach", "maxHealth": 1, "health": 1, "density": 0, "basic_mob_flags": 1,
        "icon_state": "cockroach", "icon_living": "cockroach" } },
    "/mob/living/basic/cockroach/hauberoach": { "parent": "/mob/living/basic/cockroach",
        "declared_vars": { "name": "hauberoach", "icon_state": "hauberoach",
        "icon_living": "hauberoach" } },
    "/mob/living/basic/mouse": { "parent": "/mob/living/basic", "declared_vars": {
        "name": "mouse", "maxHealth": 5, "health": 5, "density": 0,
        "icon_state": "mouse_gray", "icon_living": "mouse_gray",
        "icon_dead": "mouse_gray_dead" } },
    "/mob/living/basic/snail": { "parent": "/mob/living/basic", "declared_vars": {
        "name": "snail", "maxHealth": 30, "health": 30, "density": 0,
        "icon_state": "snail", "icon_living": "snail", "icon_dead": "snail_dead" } },
    "/turf": { "parent": "/atom", "declared_vars": { "icon": { "resource": "t.dmi" } } },
    "/turf/open": { "parent": "/turf" },
    "/turf/open/floor": { "parent": "/turf/open", "declared_vars": { "icon_state": "floor" } },
    "/turf/open/space": { "parent": "/turf/open" },
    "/turf/open/space/basic": { "parent": "/turf/open/space" },
    "/turf/closed": { "parent": "/turf", "declared_vars": { "density": 1, "opacity": 1 } },
    "/turf/closed/wall": { "parent": "/turf/closed", "declared_vars": { "icon_state": "wall" } },
    "/area": { "parent": "/atom" },
    "/area/space": { "parent": "/area" },
    "/area/station": { "parent": "/area" },
    "/area/station/vermin_test": { "parent": "/area/station" }
  }
}"##;

const FACTIONS: &str = "#define FACTION_NEUTRAL \"neutral\"\n";

const STATES: [(&str, &str); 13] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "toy"),
    ("m.dmi", "cockroach"),
    ("m.dmi", "hauberoach"),
    ("m.dmi", "mouse_gray"),
    ("m.dmi", "mouse_gray_dead"),
    ("m.dmi", "snail"),
    ("m.dmi", "snail_dead"),
    ("m.dmi", "snail_shell"),
    ("m.dmi", "toy"),
];

/// `s` the player with a hauberoach (`H`) east of it; a mouse on cheese (`M`) and a snail
/// (`N`) walled off.
const MAP: &str = r##""w" = (/turf/closed/wall,/area/station/vermin_test)
"f" = (/turf/open/floor,/area/station/vermin_test)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/station/vermin_test)
"H" = (/mob/living/basic/cockroach/hauberoach,/turf/open/floor,/area/station/vermin_test)
"M" = (/mob/living/basic/mouse,/obj/item/food/cheese,/turf/open/floor,/area/station/vermin_test)
"N" = (/mob/living/basic/snail,/turf/open/floor,/area/station/vermin_test)

(1,1,1) = {"
wwwwwwwwww
wsHffwfffw
wffffwMfNw
wffffwfffw
wwwwwwwwww
"}
"##;

fn fixture(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("vermin_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/mob/living/basic/cockroach/hauberoach",
        "/mob/living/basic/mouse",
        "/mob/living/basic/snail",
        "/obj/item/food/cheese",
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/station/vermin_test",
        "/area/space",
    ];
    let assets = write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)]);
    let types = ss13_mapload::convert::DmTypes::parse(TYPES.as_bytes()).unwrap();
    let defines: std::collections::HashMap<String, String> = FACTIONS
        .lines()
        .filter_map(|l| {
            let mut parts = l.split_whitespace().skip(1);
            Some((
                parts.next()?.to_owned(),
                parts.next()?.trim_matches('"').to_owned(),
            ))
        })
        .collect();
    let mobs = ss13_mapload::mobs::resolve(&types, &Default::default(), &defines);
    std::fs::write(assets.join(ss13_mapload::mobs::MOBS_FILE), mobs.to_ron()).unwrap();
    assets
}

struct Station(testing::Station);
ss13_game::drive_station!(Station, 0);

impl Station {
    fn start(test: &str) -> Self {
        Self(testing::Station::start(
            fixture_map(&fixture(test), &["map.dmm"]),
            |_| {},
        ))
    }

    fn mob_of(&mut self, path: &str) -> Entity {
        let world = self.0.server.world_mut();
        world
            .query::<(Entity, &DmMob)>()
            .iter(world)
            .find(|(_, m)| m.path == path)
            .map(|(e, _)| e)
            .unwrap_or_else(|| panic!("{path}"))
    }
}

#[test]
fn a_hauberoach_spikes_whoever_steps_on_it() {
    let mut s = Station::start("spike");
    let roach = s.mob_of("/mob/living/basic/cockroach/hauberoach");
    let at = *s.get::<TilePos>(roach);
    let p = s.join("p0", |_| {});
    let me = s.players[p].mob;
    s.run_until("the player steps onto the roach", |s| {
        s.try_step(p, Dir::East);
        *s.get::<TilePos>(me) == at
    });
    s.tick();
    // `caltrop`: 10-15 brute on a leg, through the shoes; the roach is not squashed.
    let brute = s.get::<Health>(me).brute;
    assert!((10.0..=15.0).contains(&brute), "spiked for {brute}");
    assert!(
        s.0.server.world().get_entity(roach).is_ok(),
        "the hauberoach survives"
    );
}

#[test]
fn cheese_heals_a_hurt_mouse() {
    let mut s = Station::start("cheese");
    let mouse = s.mob_of("/mob/living/basic/mouse");
    let world = s.0.server.world_mut();
    let cheese = world
        .query::<(Entity, &DmItem)>()
        .iter(world)
        .find(|(_, i)| i.path == "/obj/item/food/cheese")
        .map(|(e, _)| e)
        .expect("cheese");
    ss13_game::mobs::defense::hurt(world, mouse, DamageType::Brute, 3.0, None);
    ss13_game::mobs::vermin::consume_cheese(world, mouse, cheese);
    assert!(world.get_entity(cheese).is_err(), "the cheese is eaten");
    let health = world.get::<Health>(mouse).expect("mouse");
    assert_eq!(health.health(), health.max, "healed in full");
}

#[test]
fn a_snail_hides_in_its_shell() {
    let mut s = Station::start("shell");
    let snail = s.mob_of("/mob/living/basic/snail");
    let shell_state =
        s.0.server
            .world()
            .resource::<ss13_mapload::IconIndex>()
            .get("m.dmi", "snail_shell")
            .expect("shell state");
    let world = s.0.server.world_mut();
    assert!(ss13_game::mobs::vermin::toggle_shell(world, snail));
    assert!(world.get::<SnailShell>(snail).unwrap().retreated);
    assert_eq!(
        world.get::<Appearance>(snail).unwrap().icon_state,
        shell_state
    );
    // `cooldown_time` 5 s.
    assert!(!ss13_game::mobs::vermin::toggle_shell(world, snail));
    // Any step brings it out.
    let at = *world.get::<TilePos>(snail).unwrap();
    s.run_until_for(2.0, "the snail steps", |s| {
        s.0.server
            .world_mut()
            .write_message(ss13_world::MoveRequest {
                entity: snail,
                dir: Dir::West,
            });
        *s.get::<TilePos>(snail) != at
    });
    s.tick();
    assert!(!s.get::<SnailShell>(snail).retreated, "out of its shell");
    assert_ne!(s.get::<Appearance>(snail).icon_state, shell_state);
}
