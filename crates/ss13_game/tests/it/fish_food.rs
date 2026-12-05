//! Fish as food over a loopback server (tg `/obj/item/fish` `make_edible`, the fillet
//! `processable`, `update_fish_force`): a pike holds five bites of protein and blood and hits
//! by its weight; a knife cuts it into three fillets that share its reagents; a goldfish is
//! eaten in one bite.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::chem::{Chem, Reagents};
use ss13_game::combat::NextMove;
use ss13_game::fishing::fish::Fish;
use ss13_game::inventory::{CarriedBy, Inventory};
use ss13_game::storage::StoredIn;
use ss13_game::testing::{self, Drive, fixture_map, write_fixture};
use ss13_mapload::DmItem;
use ss13_mapload::convert::DmTypes;
use ss13_shared::TilePos;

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
    "/datum/reagent/blood": { "parent": "/datum/reagent", "declared_vars": { "name": "Blood" } },
    "/datum/reagent/consumable": { "parent": "/datum/reagent", "declared_vars": {
        "abstract_type": { "path": "/datum/reagent/consumable" }, "taste_mult": 4,
        "nutriment_factor": 1, "creation_purity": 0.5 } },
    "/datum/reagent/consumable/nutriment": { "parent": "/datum/reagent/consumable",
        "declared_vars": { "name": "Nutriment", "nutriment_factor": 15,
        "metabolization_rate": 0.4 } },
    "/datum/reagent/consumable/nutriment/protein": {
        "parent": "/datum/reagent/consumable/nutriment",
        "declared_vars": { "name": "Protein" } },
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
        "icon": { "resource": "i.dmi" }, "icon_state": "card_grey", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "w_class": 3,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8,
        "tool_behaviour": null, "toolspeed": 1 } },
    "/obj/item/knife": { "parent": "/obj/item", "vars": { "name": "knife" }, "declared_vars": {
        "name": "knife", "tool_behaviour": "knife", "force": 10 } },
    "/obj/item/food": { "parent": "/obj/item", "declared_vars": {
        "food_reagents": null, "max_volume": null, "bite_consumption": null,
        "eat_time": null, "tastes": null, "eatverbs": null, "trash_type": null,
        "junkiness": null, "food_flags": null, "starting_reagent_purity": null } },
    "/obj/item/food/fishmeat": { "parent": "/obj/item/food", "vars": { "name": "fish fillet" },
        "declared_vars": { "name": "fish fillet",
        "food_reagents": { "list": [
            { "assoc": [{ "path": "/datum/reagent/consumable/nutriment/protein" }, 4] }] } } },
    "/obj/item/fish": { "parent": "/obj/item", "declared_vars": {
        "force": 6, "throwforce": 6, "throw_range": 8, "hitsound": "default_fish_slap",
        "average_size": 50, "average_weight": 1000, "fishing_difficulty_modifier": 0,
        "fish_traits": { "list": [] }, "required_fluid_type": "Freshwater",
        "required_temperature_min": 273.15, "required_temperature_max": 373.15,
        "feeding_frequency": 3000, "fish_movement_type": { "path": "/datum/fish_movement" },
        "stable_population": 1, "icon_state_dead": null, "death_text": "%SRC dies.",
        "fillet_type": { "path": "/obj/item/food/fishmeat" }, "num_fillets": 1 } },
    "/obj/item/fish/pike": { "parent": "/obj/item/fish", "vars": { "name": "pike" },
        "declared_vars": { "name": "pike", "average_size": 100, "average_weight": 1000 } },
    "/obj/item/fish/goldfish": { "parent": "/obj/item/fish", "vars": { "name": "goldfish" },
        "declared_vars": { "name": "goldfish", "average_size": 20, "average_weight": 200 } },
    "/obj/item/card": { "parent": "/obj/item" },
    "/obj/item/card/id": { "parent": "/obj/item/card", "declared_vars": {
        "access": { "list": [] }, "icon_state": "card_grey", "slot_flags": 256 } },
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

/// Rows top-down, the last line is y = 1: the player at (2,3), the pike east of it, the
/// goldfish beyond, the knife south-east.
const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"P" = (/obj/item/fish/pike,/turf/open/floor,/area/space)
"G" = (/obj/item/fish/goldfish,/turf/open/floor,/area/space)
"K" = (/obj/item/knife,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwwwww
wfffffw
wsPGffw
wfKfffw
wwwwwww
"}
"##;

const STATES: [(&str, &str); 5] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "card_grey"),
];

const PIKE: &str = "/obj/item/fish/pike";
const GOLDFISH: &str = "/obj/item/fish/goldfish";
const KNIFE: &str = "/obj/item/knife";
const FILLET: &str = "/obj/item/food/fishmeat";
const PROTEIN: &str = "/datum/reagent/consumable/nutriment/protein";
const BLOOD: &str = "/datum/reagent/blood";

fn fixture_assets(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("fish_food_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        PIKE,
        GOLDFISH,
        KNIFE,
        FILLET,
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

struct Station(testing::Station);
ss13_game::drive_station!(Station, 0);

impl Station {
    fn start(test: &str) -> Self {
        let assets = fixture_assets(test);
        let mut s = testing::Station::start(fixture_map(&assets, &["map.dmm"]), |_| {});
        s.join_all(1, |_| {});
        s.without_mood();
        Self(s)
    }

    fn mob(&self) -> Entity {
        self.players[0].mob
    }

    fn items(&mut self, path: &str) -> Vec<Entity> {
        let world = self.server.world_mut();
        let mut q = world.query::<(Entity, &DmItem)>();
        q.iter(world)
            .filter(|(_, i)| i.path == path)
            .map(|(e, _)| e)
            .collect()
    }

    fn amount(&self, e: Entity, path: &str) -> f32 {
        let id = self.server.world().resource::<Chem>().0.id(path).unwrap();
        self.get::<Reagents>(e).0.amount(id)
    }

    /// `item` into the active hand, whatever was there dropped on the floor.
    fn put_in_hand(&mut self, item: Entity) {
        let mob = self.mob();
        let world = self.server.world_mut();
        let hand = world.get::<Inventory>(mob).unwrap().active;
        if let Some(old) = world.get::<Inventory>(mob).unwrap().hands[hand] {
            world
                .entity_mut(old)
                .remove::<CarriedBy>()
                .insert(TilePos::new(5, 4, 1));
        }
        world
            .entity_mut(item)
            .remove::<(TilePos, StoredIn)>()
            .insert(CarriedBy(mob));
        world.get_mut::<Inventory>(mob).unwrap().hands[hand] = Some(item);
    }

    /// Clicks `target` once the click cooldown is over.
    fn click_when_ready(&mut self, target: Entity) {
        let mob = self.mob();
        self.run_until("off cooldown", |s| s.now() >= s.get::<NextMove>(mob).0);
        self.click(0, target);
    }
}

#[test]
fn a_pike_is_cut_into_fillets_and_a_goldfish_eaten() {
    let mut s = Station::start("a_pike_is_cut_into_fillets_and_a_goldfish_eaten");
    let mob = s.mob();
    let (pike, goldfish, knife) = (s.items(PIKE)[0], s.items(GOLDFISH)[0], s.items(KNIFE)[0]);
    s.run_until("the fish are edible", |s| {
        s.try_get::<Reagents>(pike).is_some() && s.try_get::<Reagents>(goldfish).is_some()
    });
    // `make_edible`: 1000 kc are five bites of 2 protein and 1 blood, a quarter more room.
    assert_eq!(s.amount(pike, PROTEIN), 10.0);
    assert_eq!(s.amount(pike, BLOOD), 5.0);
    assert_eq!(s.get::<Reagents>(pike).0.maximum_volume, 19.0);
    // `update_fish_force`: 100 cm is bulky (+5), weight rank 3 is one below (-10%).
    let force = s.get::<DmItem>(pike).force;
    assert!((force - 9.9).abs() < 1e-3, "{force}");
    assert_eq!(s.get::<DmItem>(pike).throw_range, 5.0);
    assert!(s.get::<Fish>(pike).alive);

    // A knife: 100 cm / 30 = three fillets after 1.5 s, each with a third of the fish.
    s.put_in_hand(knife);
    s.click_when_ready(pike);
    s.run_until_for(10.0, "three fillets", |s| s.items(FILLET).len() == 3);
    assert!(
        s.server.world().get_entity(pike).is_err(),
        "the pike is gone"
    );
    for fillet in s.items(FILLET) {
        let protein = s.amount(fillet, PROTEIN);
        assert!((protein - 10.0 / 3.0).abs() < 0.01, "{protein}");
        let blood = s.amount(fillet, BLOOD);
        assert!((blood - 5.0 / 3.0).abs() < 0.01, "{blood}");
    }

    // A 200 kc goldfish is one bite (eaten in 1.5 s), gone with it.
    s.put_in_hand(goldfish);
    s.click_when_ready(mob);
    s.run_until_for(10.0, "the goldfish is eaten", |s| {
        s.server.world().get_entity(goldfish).is_err()
    });
}
