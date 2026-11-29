//! The mime's vow (`ss13_game::jobs::service`) on a real station over WebTransport on
//! 127.0.0.1: granted, the body is mute and knows "Break Vow"; cast, the vow is gone for good
//! with its moodlet and the mime job has one more slot.

use std::path::{Path, PathBuf};

use ss13_game::jobs::Jobs;
use ss13_game::jobs::service::{MIME, grant_vow};
use ss13_game::mood::Mood;
use ss13_game::service::MimeVow;
use ss13_game::spells::{CastOn, Spell, cast, knows};
use ss13_game::testing::{self, fixture_map, write_fixture};
use ss13_shared::TilePos;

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
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "toy", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8,
        "tool_behaviour": null, "toolspeed": 1, "heat": 0 } },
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

/// Rows top-down, the last line is y = 1. The spawn `s` (2,2).
const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)

(1,1,1) = {"
wwww
wffw
wsfw
wwww
"}
"##;

const SPAWN: TilePos = TilePos::new(2, 2, 1);

const STATES: [(&str, &str); 5] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "toy"),
];

fn fixture_assets() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("service_jobs_fixture");
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/space",
    ];
    write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)])
}

#[test]
fn the_mime_breaks_the_vow_for_good() {
    let assets = fixture_assets();
    let mut s = testing::Station::start(fixture_map(&assets, &["map.dmm"]), |_| {});
    s.join("p0", |_| {});
    let mob = s.players[0].mob;
    let client = s.players[0].link;
    assert_eq!(*s.get::<TilePos>(mob), SPAWN);
    let world = s.server.world_mut();
    // A mime job to give the slot back to.
    {
        let mut jobs = world.resource_mut::<Jobs>();
        let mut mime = jobs.data.jobs[0].clone();
        mime.title = MIME.into();
        mime.total_positions = 1;
        jobs.data.jobs.push(mime);
    }

    grant_vow(world, mob);
    assert!(world.get::<MimeVow>(mob).is_some());
    assert!(knows(world, mob, Spell::VowOfSilence));
    assert!(
        world
            .get::<ss13_chat::speech::Impediments>(mob)
            .is_some_and(|i| i.mute)
    );

    assert!(cast(
        world,
        client,
        mob,
        Spell::VowOfSilence,
        CastOn::Caster
    ));
    assert!(world.get::<MimeVow>(mob).is_none());
    assert!(!knows(world, mob, Spell::VowOfSilence));
    assert!(
        world
            .get::<ss13_chat::speech::Impediments>(mob)
            .is_none_or(|i| !i.mute)
    );
    assert!(
        world
            .get::<Mood>(mob)
            .is_some_and(|m| m.get("vow").is_some())
    );
    let jobs = world.resource::<Jobs>();
    let mime = jobs.data.job(MIME).unwrap();
    assert_eq!(jobs.data.jobs[mime].total_positions, 2);
}
