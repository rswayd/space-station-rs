//! Icemoon fauna on a fixture station (`ss13_game::mobs::lavaland::icemoon`): an ice whelp
//! breathes a line of cold fire that burns and freezes a player; a wolf the crusher killed drops
//! its trophy (`crusher_loot`).

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::health::{DamageType, Health, Stat};
use ss13_game::testing::{self, Drive, fixture_map, write_fixture};
use ss13_mapload::{DmItem, DmMob};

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
    "/obj/item/card": { "parent": "/obj/item" },
    "/obj/item/card/id": { "parent": "/obj/item/card", "declared_vars": { "access": { "list": [] } } },
    "/obj/item/card/id/advanced": { "parent": "/obj/item/card/id" },
    "/obj/item/clothing": { "parent": "/obj/item" },
    "/obj/item/clothing/under": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 2 } },
    "/obj/item/clothing/under/color": { "parent": "/obj/item/clothing/under" },
    "/obj/item/clothing/under/color/grey": { "parent": "/obj/item/clothing/under/color" },
    "/obj/item/clothing/shoes": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 128 } },
    "/obj/item/clothing/shoes/sneakers": { "parent": "/obj/item/clothing/shoes" },
    "/obj/item/clothing/shoes/sneakers/black": { "parent": "/obj/item/clothing/shoes/sneakers" },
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
    "/mob/living/basic/mining": { "parent": "/mob/living/basic", "declared_vars": {
        "faction": { "expr": "list(FACTION_MINING, FACTION_ASHWALKER)" } } },
    "/mob/living/basic/mining/ice_whelp": { "parent": "/mob/living/basic/mining",
        "declared_vars": {
        "name": "ice whelp", "maxHealth": 300, "health": 300, "speed": 12,
        "melee_damage_lower": 20, "melee_damage_upper": 20,
        "ai_controller": { "path": "/datum/ai_controller/basic_controller/ice_whelp" },
        "icon_state": "ice_whelp", "icon_living": "ice_whelp", "icon_dead": "ice_whelp_dead" } },
    "/mob/living/basic/mining/wolf": { "parent": "/mob/living/basic/mining",
        "declared_vars": { "name": "white wolf", "icon_state": "toy" } },
    "/obj/item/crusher_trophy": { "parent": "/obj/item" },
    "/obj/item/crusher_trophy/wolf_ear": { "parent": "/obj/item/crusher_trophy",
        "declared_vars": { "name": "wolf ear" } },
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
    "/area/station/ice_test": { "parent": "/area/station" }
  }
}"##;

const FACTIONS: &str = "#define FACTION_NEUTRAL \"neutral\"\n#define FACTION_MINING \"mining\"\n\
#define FACTION_ASHWALKER \"ashwalker\"\n";

const STATES: [(&str, &str); 8] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("m.dmi", "ice_whelp"),
    ("m.dmi", "ice_whelp_dead"),
    ("i.dmi", "toy"),
    ("m.dmi", "toy"),
];

/// `s` the player (2,3), `W` an ice whelp five tiles east (7,3): past the eruption's 3, within
/// the line's 7.
const WHELP_MAP: &str = r##""w" = (/turf/closed/wall,/area/station/ice_test)
"f" = (/turf/open/floor,/area/station/ice_test)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/station/ice_test)
"W" = (/mob/living/basic/mining/ice_whelp,/turf/open/floor,/area/station/ice_test)

(1,1,1) = {"
wwwwwwwwwwww
wffffffffffw
wsffffWffffw
wffffffffffw
wwwwwwwwwwww
"}
"##;

/// A wolf, walled in alone.
const WOLF_MAP: &str = r##""w" = (/turf/closed/wall,/area/station/ice_test)
"f" = (/turf/open/floor,/area/station/ice_test)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/station/ice_test)
"O" = (/mob/living/basic/mining/wolf,/turf/open/floor,/area/station/ice_test)

(1,1,1) = {"
wwwwwwwwwwww
wsfwfffffffw
wffwfffOfffw
wffwfffffffw
wwwwwwwwwwww
"}
"##;

fn fixture(test: &str, map: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("icemoon_fauna_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/mob/living/basic/mining/ice_whelp",
        "/mob/living/basic/mining/wolf",
        "/obj/item/crusher_trophy/wolf_ear",
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/station/ice_test",
        "/area/space",
    ];
    let assets = write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", map)]);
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
    fn start(test: &str, map: &str) -> Self {
        let assets = fixture(test, map);
        Self(testing::Station::start(
            fixture_map(&assets, &["map.dmm"]),
            |_| {},
        ))
    }
}

#[test]
fn an_ice_whelp_freezes_a_player_with_its_breath() {
    let mut s = Station::start("whelp", WHELP_MAP);
    let p = s.join("p0", |_| {});
    let me = s.players[p].mob;
    // The 0.6 s forecast, then a tile every 0.085 s: 10 burn and frozen for 2 s.
    s.run_until_for(10.0, "the cold breath reaches the player", |s| {
        s.get::<Health>(me).burn >= 10.0
    });
    assert!(
        ss13_game::status_effects::incapacitation(s.0.server.world(), me).immobilized,
        "frozen in a cube"
    );
}

#[test]
fn a_wolf_the_crusher_killed_drops_its_ear() {
    let mut s = Station::start("wolf_trophy", WOLF_MAP);
    let wolf = {
        let world = s.0.server.world_mut();
        world
            .query::<(Entity, &DmMob)>()
            .iter(world)
            .find(|(_, m)| m.path == "/mob/living/basic/mining/wolf")
            .map(|(e, _)| e)
            .expect("a wolf")
    };
    let ears = |s: &mut Station| {
        let world = s.0.server.world_mut();
        world
            .query::<&DmItem>()
            .iter(world)
            .filter(|i| i.path == "/obj/item/crusher_trophy/wolf_ear")
            .count()
    };
    // Crusher hits far past its health: `prob(damage / maxHealth × 25)` is certain.
    let world = s.0.server.world_mut();
    ss13_game::mobs::lavaland::add_crusher_damage(world, wolf, 1000.0);
    ss13_game::mobs::defense::hurt(world, wolf, DamageType::Brute, 10_000.0, None);
    s.run_until_for(2.0, "the wolf dies", |s| *s.get::<Stat>(wolf) == Stat::Dead);
    // `death` runs on the stat's change, the tick after.
    s.run_until_for(2.0, "the trophy drops", |s| ears(s) == 1);
}
