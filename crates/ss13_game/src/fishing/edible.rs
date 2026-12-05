//! Fish as food and as a weapon (server), after tg `/obj/item/fish` (`fish/_fish.dm`):
//! `make_edible`, `after_eat`, `check_liked`, `on_fish_cooked`, `grind_results`/`on_grind`,
//! the fillet `processable` and `update_fish_force`, with the types' overrides of those procs
//! and the traits' `reagents_to_add`.
//!
//! - A fish is a [`DmFood`] (eaten by `crate::food`): per bite of `weight / 200` it holds 2
//!   protein and 1 blood (salt for saltwater fish, the traits' reagents), eaten 1.5 s a bite;
//!   every bite hurts a live fish (it dies after a third of its bites), which may slip out of the
//!   feeder's hands. Healing grows the bites back. Pacifists find live fish toxic, cat tongues
//!   and the snake eater's bandana like it.
//! - Fried or grilled (`crate::cooking`, `crate::grill`) it dies, its blood becomes twice the
//!   protein and it stops being raw and gory; 30 s of it cooks it well (its cooked taste).
//! - A knife cuts it into `num_fillets × size / 30` of its `fillet_type`, each with its share of
//!   the fish's reagents (`UsedforProcessing`).
//! - Ground (`crate::kitchen`) its protein turns into gibs, plus its `fish_grind_results()` by
//!   weight.
//! - Its force, throw force and range, attack speed and hit sound follow its weight and size;
//!   heavy fish slow whoever holds or drags them, big ones need both hands.
// shortcut: no `/datum/component/infective` floor diseases of raw fish (diseases have no
// infective items yet), no material effects on the weight.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::fishing::DmFish;
use ss13_mapload::reagents::ReagentAmount;
use ss13_mapload::{DmFood, DmItem, DmWeight, Processing, Taste};
use ss13_reagents::Holder;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use super::fish::{Fish, MAX_HEALTH};
use crate::chem::{Chem, Reagents};
use crate::food::foodtype::{FRIED, GORE, MEAT, RAW, SEAFOOD, TOXIC};

/// `FISH_WEIGHT_BITE_DIVISOR` (`FISH_GRIND_RESULTS_WEIGHT_DIVISOR * 0.4`).
pub const BITE_DIVISOR: f32 = 200.0;
/// `FISH_GRIND_RESULTS_WEIGHT_DIVISOR`.
const GRIND_DIVISOR: f32 = 500.0;
/// `FISH_FILLET_NUMBER_SIZE_DIVISOR`.
const FILLET_SIZE_DIVISOR: f32 = 30.0;
/// `FISH_SAFE_COOKING_DURATION`, deciseconds.
const SAFE_COOKING_DS: f32 = 300.0;
/// `FISH_SIZE_TWO_HANDS_REQUIRED`.
const TWO_HANDS_SIZE: f32 = 135.0;
/// `FISH_WEIGHT_SLOWDOWN`, `_DIVISOR`, `_EXPONENT`; `FISH_WEIGHT_FORCE_DIVISOR`.
const SLOWDOWN_WEIGHT: f32 = 2100.0;
const SLOWDOWN_DIVISOR: f32 = 500.0;
const SLOWDOWN_EXPONENT: f32 = 0.54;
const FORCE_DIVISOR: f32 = 250.0;
/// `FOOD_NO_EXAMINE | FOOD_NO_BITECOUNT`.
const FOOD_FLAGS: u32 = (1 << 2) | (1 << 3);
/// `/datum/component/edible` `eatverbs`.
const EATVERBS: [&str; 6] = ["bite", "chew", "nibble", "gnaw", "gobble", "chomp"];
const SFX_DEFAULT_SLAP: &str = "default_fish_slap";
const SFX_ALT_SLAP: &str = "alt_fish_slap";

const PROTEIN: &str = "/datum/reagent/consumable/nutriment/protein";
const BLOOD: &str = "/datum/reagent/blood";
const SALT: &str = "/datum/reagent/consumable/salt";
const FAT: &str = "/datum/reagent/consumable/nutriment/fat";
const LIQUIDGIBS: &str = "/datum/reagent/consumable/liquidgibs";
const BONE_DUST: &str = "/datum/reagent/bone_dust";
const BLUESPACE: &str = "/datum/reagent/bluespace";

/// `make_edible` overridden to nothing: all bones, holograms, tadpoles.
const NOT_EDIBLE: [&str; 4] = [
    "/obj/item/fish/boned",
    "/obj/item/fish/mastodon",
    "/obj/item/fish/holo",
    "/obj/item/fish/tadpole",
];

/// `get_food_types()` overrides (default `SEAFOOD|MEAT|RAW|GORE`).
const FOOD_TYPES: [(&str, u32); 5] = [
    ("/obj/item/fish/lavaloop", SEAFOOD | MEAT | GORE),
    ("/obj/item/fish/soul", MEAT | RAW | GORE),
    ("/obj/item/fish/ratfish", MEAT | RAW | GORE),
    ("/obj/item/fish/slimefish", SEAFOOD | TOXIC),
    ("/obj/item/fish/fryish", FRIED | MEAT | SEAFOOD),
];

type Tastes = &'static [(&'static str, f32)];

/// `get_fish_taste()` overrides.
const RAW_TASTES: [(&str, Tastes); 19] = [
    ("/obj/item/fish/sand_crab", &[("raw crab", 2.0)]),
    (
        "/obj/item/fish/goldfish/gill",
        &[("raw fish", 2.5), ("objection", 1.0)],
    ),
    (
        "/obj/item/fish/goldfish/three_eyes",
        &[("raw fish", 2.5), ("chemical waste", 0.5)],
    ),
    (
        "/obj/item/fish/goldfish/three_eyes/gill",
        &[("raw fish", 2.5), ("objection", 1.0)],
    ),
    (
        "/obj/item/fish/zipzap",
        &[("raw fish", 2.0), ("anxiety", 1.0)],
    ),
    ("/obj/item/fish/chasm_crab", &[("raw crab", 2.0)]),
    ("/obj/item/fish/lavaloop", &[("chewy fish", 2.0)]),
    (
        "/obj/item/fish/soul",
        &[("meat", 2.0), ("soulfulness", 1.0)],
    ),
    ("/obj/item/fish/skin_crab", &[("raw crab", 2.0)]),
    (
        "/obj/item/fish/clownfish",
        &[("raw fish", 2.0), ("something funny", 1.0)],
    ),
    ("/obj/item/fish/squid", &[("raw mollusk", 2.0)]),
    (
        "/obj/item/fish/ratfish",
        &[("vermin", 2.0), ("maintenance", 1.0)],
    ),
    (
        "/obj/item/fish/sludgefish",
        &[("raw fish", 2.0), ("eau de toilet", 1.0)],
    ),
    ("/obj/item/fish/fryish", &[("fried fish", 1.0)]),
    (
        "/obj/item/fish/emulsijack",
        &[("raw fish", 2.0), ("acid", 1.0)],
    ),
    (
        "/obj/item/fish/chainsawfish",
        &[("raw fish", 2.5), ("anger", 1.0)],
    ),
    // tg defines `get_fish_taste()` twice here, the second meant as the cooked one.
    (
        "/obj/item/fish/pike/armored",
        &[("raw fish", 2.5), ("metal", 1.0)],
    ),
    ("/obj/item/fish/gunner_jellyfish", &[("cold jelly", 2.0)]),
    ("/obj/item/fish/armorfish", &[("raw prawn", 2.0)]),
];
const DEFAULT_RAW_TASTE: Tastes = &[("raw fish", 2.5), ("scales", 1.0)];

/// `get_fish_taste_cooked()` overrides.
const COOKED_TASTES: [(&str, Tastes); 10] = [
    ("/obj/item/fish/sand_crab", &[("cooked crab", 2.0)]),
    ("/obj/item/fish/chasm_crab", &[("cooked crab", 2.0)]),
    ("/obj/item/fish/soul", &[("cooked meat", 2.0)]),
    ("/obj/item/fish/skin_crab", &[("cooked crab", 2.0)]),
    (
        "/obj/item/fish/squid",
        &[("cooked mollusk", 2.0), ("tenderness", 0.5)],
    ),
    (
        "/obj/item/fish/ratfish",
        &[("cooked vermin", 2.0), ("burned fur", 0.5)],
    ),
    ("/obj/item/fish/fryish", &[("extra-fried fish", 1.0)]),
    (
        "/obj/item/fish/pike/armored",
        &[("cooked fish", 2.5), ("metal", 1.0)],
    ),
    (
        "/obj/item/fish/gunner_jellyfish",
        &[("crunchy tenderness", 2.0)],
    ),
    ("/obj/item/fish/armorfish", &[("cooked prawn", 2.0)]),
];
const DEFAULT_COOKED_TASTE: Tastes = &[("cooked fish", 2.0)];

/// `get_base_edible_reagents_to_add()` overrides: `true` adds to the base list (`..()`),
/// `false` replaces it.
const BASE_REAGENTS: [(&str, bool, Tastes); 6] = [
    ("/obj/item/fish/sockeye_salmon", true, &[(FAT, 1.0)]),
    (
        "/obj/item/fish/starfish/chrystarfish",
        true,
        &[(BLUESPACE, 5.0)],
    ),
    (
        "/obj/item/fish/flumpulus",
        true,
        &[("/datum/reagent/medicine/oculine/flumpuline", 10.0)],
    ),
    (
        "/obj/item/fish/ratfish",
        true,
        &[("/datum/reagent/rat_spit", 1.0)],
    ),
    (
        "/obj/item/fish/slimefish",
        false,
        &[("/datum/reagent/toxin/slimejelly", 5.0)],
    ),
    (
        "/obj/item/fish/fryish",
        false,
        &[(PROTEIN, 2.0), (FAT, 1.5)],
    ),
];

/// The fish traits' `reagents_to_add` (`COMSIG_GENERATE_REAGENTS_TO_ADD`).
const TRAIT_REAGENTS: [(&str, &str, f32); 7] = [
    ("/datum/fish_trait/yucky", "/datum/reagent/yuck", 1.2),
    (
        "/datum/fish_trait/toxic",
        "/datum/reagent/toxin/tetrodotoxin",
        1.0,
    ),
    (
        "/datum/fish_trait/toxic/carpotoxin",
        "/datum/reagent/toxin/carpotoxin",
        4.0,
    ),
    ("/datum/fish_trait/lubed", "/datum/reagent/lube", 1.2),
    ("/datum/fish_trait/antigrav", "/datum/reagent/gravitum", 2.3),
    (
        "/datum/fish_trait/electrogenesis",
        "/datum/reagent/consumable/liquidelectricity",
        1.5,
    ),
    (
        "/datum/fish_trait/hallucinogenic",
        "/datum/reagent/toxin/mindbreaker/fish",
        1.0,
    ),
];

/// `fish_grind_results()` overrides.
const GRIND_RESULTS: [(&str, Tastes); 3] = [
    ("/obj/item/fish/boned", &[(BONE_DUST, 10.0)]),
    ("/obj/item/fish/starfish", &[(BLUESPACE, 10.0)]),
    (
        "/obj/item/fish/mastodon",
        &[(BONE_DUST, 5.0), (LIQUIDGIBS, 5.0)],
    ),
];

/// `TRAIT_FISH_SURVIVE_COOKING` (`/obj/item/fish/fryish/Initialize`).
const SURVIVES_COOKING: &str = "/obj/item/fish/fryish";
/// `TRAIT_FISH_SHOULD_TWOHANDED` (`/obj/item/fish/pike/Initialize`).
const SHOULD_TWOHANDED: &str = "/obj/item/fish/pike";
/// `TRAIT_FISH_EATER`: the cat tongue's `organ_traits`, the snake eater's bandana.
const CAT_TONGUE: &str = "/obj/item/organ/tongue/cat";
const SNAKE_EATER: &str = "/obj/item/clothing/head/costume/snakeeater";

/// `/datum/mood_event/pacifist_eating_fish_item`.
const PACIFIST_EATING_FISH: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "pacifist_eating_fish_item",
    description: "Я не должен был есть живых существ...",
    mood_change: -1.0,
    timeout: 240.0,
    hidden: false,
};

/// After the first frying or grilling (`on_fish_cooked`); `well`: `TRAIT_FISH_WELL_COOKED`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FishCooked {
    pub well: bool,
}

/// The type's weapon vars (`initial()`), which `update_fish_force` starts from.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct FishWeapon {
    force: f32,
    throw_range: f32,
    attack_speed: f32,
    hitsound: String,
    inhand_icon_state: String,
}

/// The nearest override of `path` (the longest matching root).
fn nearest<T: Copy>(table: &[(&'static str, T)], path: &str) -> Option<T> {
    table
        .iter()
        .filter(|(root, _)| is_under(path, root))
        .max_by_key(|(root, _)| root.len())
        .map(|&(_, v)| v)
}

fn path_of(world: &World, e: Entity) -> String {
    world
        .get::<DmItem>(e)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}

pub fn is_edible(path: &str) -> bool {
    !NOT_EDIBLE.iter().any(|root| is_under(path, root))
}

/// `get_food_types()`.
pub fn food_types(path: &str) -> u32 {
    nearest(&FOOD_TYPES, path).unwrap_or(SEAFOOD | MEAT | RAW | GORE)
}

fn tastes_of(list: Tastes) -> Vec<Taste> {
    list.iter()
        .map(|&(text, weight)| Taste {
            text: text.to_owned(),
            weight,
        })
        .collect()
}

/// `get_fish_taste()` / `get_fish_taste_cooked()`.
pub fn fish_taste(path: &str, cooked: bool) -> Vec<Taste> {
    tastes_of(if cooked {
        nearest(&COOKED_TASTES, path).unwrap_or(DEFAULT_COOKED_TASTE)
    } else {
        nearest(&RAW_TASTES, path).unwrap_or(DEFAULT_RAW_TASTE)
    })
}

/// `get_base_edible_reagents_to_add()` with the traits' reagents: what one bite holds.
/// `cooked`: `TRAIT_FOOD_FRIED` or `TRAIT_FOOD_BBQ_GRILLED`.
pub fn reagents_per_bite(path: &str, def: &DmFish, cooked: bool) -> Vec<(String, f32)> {
    fn add(list: &mut Vec<(String, f32)>, reagent: &str, amount: f32) {
        match list.iter_mut().find(|r| r.0 == reagent) {
            Some(r) => r.1 += amount,
            None => list.push((reagent.to_owned(), amount)),
        }
    }
    let mut list: Vec<(String, f32)> = Vec::new();
    let own = BASE_REAGENTS
        .iter()
        .filter(|(root, ..)| is_under(path, root))
        .max_by_key(|(root, ..)| root.len());
    if own.is_none_or(|&(_, extends, _)| extends) {
        if cooked {
            add(&mut list, PROTEIN, 4.0);
        } else {
            add(&mut list, PROTEIN, 2.0);
            add(&mut list, BLOOD, 1.0);
        }
        if def.required_fluid_type == "Saltwater" {
            add(&mut list, SALT, 0.4);
        }
    }
    if let Some(&(_, _, extra)) = own {
        for &(reagent, amount) in extra {
            add(&mut list, reagent, amount);
        }
    }
    for t in &def.fish_traits {
        // `reagents_to_add` is a var: a subtype's list replaces its parent's.
        if let Some(&(_, reagent, amount)) = TRAIT_REAGENTS
            .iter()
            .filter(|(root, ..)| is_under(t, root))
            .max_by_key(|(root, ..)| root.len())
        {
            add(&mut list, reagent, amount);
        }
    }
    list
}

/// `add_fillet_type`: `num_fillets × size / 30` (at least one), half a second each.
pub fn fillet(def: &DmFish, size: f32) -> Option<Processing> {
    if def.fillet_type.is_empty() {
        return None;
    }
    let amount = ((def.num_fillets as f32 * size / FILLET_SIZE_DIVISOR).round() as u32).max(1);
    Some(Processing {
        tool: "knife".to_owned(),
        result: def.fillet_type.clone(),
        amount,
        time: 5.0 * amount as f32,
        table_required: false,
        sound: String::new(),
        plural: false,
    })
}

/// `GET_FISH_WEIGHT_RANK`: 1 up to 250, one more each time the weight doubles.
pub fn weight_rank(weight: f32) -> i32 {
    ((1.0 + (weight / FORCE_DIVISOR).max(1.0).log2() + 0.5).floor() as i32).max(1)
}

/// `GET_FISH_SLOWDOWN`, from 2100 on.
pub fn slowdown(weight: f32) -> f32 {
    if weight < SLOWDOWN_WEIGHT {
        return 0.0;
    }
    let raw = (weight / SLOWDOWN_DIVISOR).powf(SLOWDOWN_EXPONENT) - 1.3;
    (raw * 10.0 + 0.5).floor() / 10.0
}

/// `update_fish_force` (and `get_force_rank`, `calculate_fish_force_bonus`): force, attack
/// speed (deciseconds) and throw range from the base ones.
pub fn weapon_stats(
    force: f32,
    attack_speed: f32,
    throw_range: f32,
    weight: f32,
    w_class: u8,
) -> (f32, f32, f32) {
    let rank = weight_rank(weight);
    let throw_range = throw_range - rank as f32;
    let (mut force, mut attack_speed) = (force, attack_speed);
    match w_class {
        1 => {
            force -= 3.0;
            attack_speed -= 1.0;
        }
        3 => force += 2.0,
        4 => {
            force += 5.0;
            attack_speed += 1.0;
        }
        5 => {
            force += 9.0;
            attack_speed += 2.0;
        }
        6 => {
            force += 13.0;
            attack_speed += 4.0;
        }
        _ => {}
    }
    let bonus = rank - i32::from(w_class);
    if bonus != 0 {
        attack_speed += bonus as f32 * 0.1;
        force = (force * (1.0 + bonus as f32 * 0.1) * 10.0 + 0.5).floor() / 10.0;
    }
    (force, attack_speed, throw_range)
}

/// `make_edible` (once, at `Initialize`): the edible component and the fillets.
pub fn make_edible(world: &mut World, e: Entity) {
    let Some(def) = world.get::<DmFish>(e).cloned() else {
        return;
    };
    let Some((size, weight)) = world.get::<Fish>(e).map(|f| (f.size, f.weight)) else {
        return;
    };
    let path = path_of(world, e);
    if let Some(item) = world.get::<DmItem>(e).cloned() {
        world.entity_mut(e).insert(FishWeapon {
            force: item.force,
            throw_range: item.throw_range,
            attack_speed: item.attack_speed,
            hitsound: item.hitsound,
            inhand_icon_state: item.inhand_icon_state,
        });
    }
    let mut food = DmFood {
        purity: 1.0,
        eat_time: 15.0,
        food_flags: FOOD_FLAGS,
        foodtypes: food_types(&path),
        tastes: fish_taste(&path, false),
        eatverbs: EATVERBS.map(str::to_owned).to_vec(),
        processing: fillet(&def, size).into_iter().collect(),
        ..default()
    };
    let edible = is_edible(&path);
    if !edible && food.processing.is_empty() {
        refresh_weapon(world, e);
        return;
    }
    if edible {
        let per_bite = reagents_per_bite(&path, &def, false);
        let bites = weight / BITE_DIVISOR;
        let total: f32 = per_bite.iter().map(|(_, a)| a * bites).sum();
        food.food_reagents = per_bite
            .iter()
            .map(|(p, a)| ReagentAmount {
                path: p.clone(),
                amount: a * bites,
            })
            .collect();
        // `maximum_volume = round(total * 1.25)`: some room for condiments.
        food.volume = (total * 1.25).round();
        // `total_volume / bites_to_finish`: what one bite holds.
        food.bite_consumption = per_bite.iter().map(|(_, a)| a).sum();
    }
    world.entity_mut(e).insert(food);
    // The edible observer makes the holder; a fish's is not injectable (`create_reagents`
    // without flags).
    world.flush();
    if let Some(mut r) = world.get_mut::<Reagents>(e) {
        r.0.flags = 0;
    }
    refresh_weapon(world, e);
}

/// `update_size_and_weight` after the fish's size and weight changed from `old_weight`: the
/// reagents follow the weight, the fillets the size, and the weapon both.
pub fn resized(world: &mut World, e: Entity, old_weight: f32) {
    let Some((size, weight)) = world.get::<Fish>(e).map(|f| (f.size, f.weight)) else {
        return;
    };
    let def = world.get::<DmFish>(e).cloned();
    if old_weight > 0.0 && weight != old_weight {
        let ratio = weight / old_weight;
        if let Some(mut r) = world.get_mut::<Reagents>(e) {
            for reagent in &mut r.0.reagents {
                reagent.volume *= ratio;
            }
            r.0.maximum_volume *= ratio;
            r.0.update_total();
        }
        if let Some(mut food) = world.get_mut::<DmFood>(e) {
            food.volume *= ratio;
            for reagent in &mut food.food_reagents {
                reagent.amount *= ratio;
            }
        }
    }
    if let Some(def) = def
        && let Some(mut food) = world.get_mut::<DmFood>(e)
    {
        food.processing = fillet(&def, size).into_iter().collect();
    }
    refresh_weapon(world, e);
}

/// `update_fish_force`, the in-hand state by size, the slowdowns and `two_handed`.
fn refresh_weapon(world: &mut World, e: Entity) {
    let Some(base) = world.get::<FishWeapon>(e).cloned() else {
        return;
    };
    let Some((size, weight)) = world.get::<Fish>(e).map(|f| (f.size, f.weight)) else {
        return;
    };
    let w_class = world.get::<DmWeight>(e).map_or(3, |w| w.w_class);
    let path = path_of(world, e);
    let (force, attack_speed, throw_range) = weapon_stats(
        base.force,
        base.attack_speed,
        base.throw_range,
        weight,
        w_class,
    );
    let two_handed = size > TWO_HANDS_SIZE || (is_under(&path, SHOULD_TWOHANDED) && w_class >= 4);
    let mut inhand = base.inhand_icon_state.clone();
    if inhand.is_empty() {
        inhand = match w_class {
            0..=2 => "fish_small",
            3 => "fish_normal",
            4 => "fish_bulky",
            _ => "fish_huge",
        }
        .to_owned();
    }
    if two_handed {
        inhand.push_str("_wielded");
    }
    let slowdown = slowdown(weight);
    if let Some(mut item) = world.get_mut::<DmItem>(e) {
        item.force = force;
        item.throwforce = force;
        item.attack_speed = attack_speed;
        item.throw_range = throw_range;
        item.hitsound = if force >= 15.0 && base.hitsound == SFX_DEFAULT_SLAP {
            SFX_ALT_SLAP.to_owned()
        } else {
            base.hitsound.clone()
        };
        item.inhand_icon_state = inhand;
        item.slowdown = slowdown;
    }
    world
        .entity_mut(e)
        .insert(crate::pull::DragSlowdown((slowdown * 0.5).round()));
    if two_handed {
        use crate::weapons::two_handed::{Force, Spec, TwoHanded};
        world.entity_mut(e).insert(TwoHanded {
            spec: Spec {
                root: ss13_mapload::fishing::FISH_ROOT,
                require_twohands: true,
                force: Force::Same,
                icon: false,
                wieldsound: "",
                unwieldsound: "",
            },
            force_unwielded: force,
            force_wielded: force,
            force_multiplier: 1.0,
            sharpened_increase: 0.0,
            base_icon: String::new(),
        });
    }
}

/// `generate_fish_reagents(multiplier)`: `bites` bites' worth of reagents added.
fn generate_reagents(world: &mut World, e: Entity, bites: f32) {
    let Some(def) = world.get::<DmFish>(e).cloned() else {
        return;
    };
    let path = path_of(world, e);
    let cooked = world.get::<crate::cooking::Fried>(e).is_some()
        || world.get::<crate::grill::BbqGrilled>(e).is_some();
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let list: Vec<(u16, f32)> = reagents_per_bite(&path, &def, cooked)
        .iter()
        .filter_map(|(p, a)| chem.id(p).map(|id| (id, a * bites)))
        .collect();
    if let Some(mut r) = world.get_mut::<Reagents>(e) {
        r.0.add_reagent_list(&chem, &list, Some(1.0), false);
    }
}

/// `regenerate_bites` when a bitten fish heals by `healed` of the `damage` it had.
pub fn regrow_bites(world: &mut World, e: Entity, healed: f32, damage: f32) {
    let Some(bites) = world.get::<Fish>(e).map(|f| f.bites) else {
        return;
    };
    if bites <= 0.0 || damage <= 0.0 {
        return;
    }
    // tg scales by the damage left instead of the damage healed (a full heal grows none back).
    let amount = (bites * (healed / damage).min(1.0)).min(bites);
    if amount <= 0.0 {
        return;
    }
    if let Some(mut f) = world.get_mut::<Fish>(e) {
        f.bites -= amount;
    }
    generate_reagents(world, e, amount);
}

/// `after_eat`: a bite of a fish with something left hurts it, and a live one may slip out of
/// the feeder's hands (`flinch_on_eat`).
pub fn after_eat(world: &mut World, feeder: Entity, food: Entity) {
    let Some(weight) = world.get::<Fish>(food).map(|f| f.weight) else {
        return;
    };
    if world
        .get::<Reagents>(food)
        .is_none_or(|r| r.0.total_volume <= 0.0)
    {
        return;
    }
    if let Some(mut fish) = world.get_mut::<Fish>(food) {
        fish.bites += 1.0;
    }
    let bites_to_finish = (weight / BITE_DIVISOR).max(f32::EPSILON);
    // `damage_fish((max_integrity / bites_to_finish) * 3)`: integrity 200, health 100 of it.
    super::fish::damage(world, food, (2.0 * MAX_HEALTH / bites_to_finish) * 3.0);
    let alive = world.get::<Fish>(food).is_some_and(|f| f.alive);
    if !alive
        || !world
            .resource_mut::<crate::combat::CombatRng>()
            .chance(50.0)
    {
        return;
    }
    let held = world
        .get::<crate::inventory::CarriedBy>(food)
        .is_some_and(|c| c.0 == feeder);
    let Some(&pos) = world.get::<TilePos>(feeder).filter(|_| held) else {
        return;
    };
    crate::inventory::put_down(world, food, pos);
    crate::construction::tile_changed(world, pos);
    let name = crate::chem::name_of(world, food);
    crate::chem::tell_mob(
        world,
        feeder,
        Span::Warning,
        &format!("{name} slips out of your hands in pain!"),
    );
    // tg calls `throw_at(target_turf)` without a speed, which never throws.
    let (dx, dy) = {
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        loop {
            let (dx, dy) = (rng.range(0, 2) as i32 - 1, rng.range(0, 2) as i32 - 1);
            if (dx, dy) != (0, 0) {
                break (dx, dy);
            }
        }
    };
    let target = TilePos::new(pos.x + dx * 2, pos.y + dy * 2, pos.z);
    let speed = world.get::<DmItem>(food).map_or(2.0, |i| i.throw_speed);
    crate::throw::throw_at(world, food, target, 2, speed);
}

/// `check_liked` of a fish: `Some(false)` (`FOOD_TOXIC`) for a pacifist eating it alive,
/// `Some(true)` (`FOOD_LIKED`) for fish eaters; `None` for others and other food.
pub fn check_liked(world: &mut World, eater: Entity, food: Entity) -> Option<bool> {
    let alive = world.get::<Fish>(food)?.alive;
    let pacifist = world
        .get::<crate::medical::traumas::Pacifist>(eater)
        .is_some();
    if pacifist && alive {
        crate::mood::add_event(world, eater, "eating_fish", &PACIFIST_EATING_FISH);
        return Some(false);
    }
    if crate::quirks::has(world, eater, crate::quirks::Quirk::Ageusia) {
        return None;
    }
    let cat_tongue =
        crate::medical::organs::state(world, eater, crate::medical::organs::Slot::Tongue)
            .is_some_and(|t| is_under(&t.path, CAT_TONGUE));
    let bandana = world
        .get::<crate::inventory::Inventory>(eater)
        .and_then(|i| i.slot(ss13_shared::protocol::InventorySlot::Head))
        .is_some_and(|h| is_under(&path_of(world, h), SNAKE_EATER));
    ((cat_tongue || bandana) && !crate::quirks::has(world, eater, crate::quirks::Quirk::Vegetarian))
        .then_some(true)
}

/// `on_fish_cooked` (`COMSIG_ITEM_FRIED`, `COMSIG_ITEM_BARBEQUE_GRILLED`) after `cooking_time`
/// deciseconds; `on_fish_cooked_again` the next times.
pub fn on_cooked(world: &mut World, e: Entity, cooking_time: f32) {
    if world.get::<Fish>(e).is_none() {
        return;
    }
    let path = path_of(world, e);
    let first = world.get::<FishCooked>(e).is_none();
    if first || !is_under(&path, SURVIVES_COOKING) {
        super::fish::kill(world, e);
    }
    if first {
        world.entity_mut(e).insert(FishCooked::default());
        cook_reagents(world, e);
        if let Some(mut food) = world.get_mut::<DmFood>(e) {
            food.foodtypes = food_types(&path) & !(RAW | GORE);
        }
    }
    if cooking_time >= SAFE_COOKING_DS {
        // `well_cooked`: the protein tastes cooked.
        if let Some(mut c) = world.get_mut::<FishCooked>(e) {
            c.well = true;
        }
        if let Some(mut food) = world.get_mut::<DmFood>(e) {
            food.tastes = fish_taste(&path, true);
        }
    }
}

/// `on_fish_cooked`'s reagents: the blood goes, the protein doubles, the holder grows for it.
fn cook_reagents(world: &mut World, e: Entity) {
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let (Some(protein), Some(blood)) = (chem.id(PROTEIN), chem.id(BLOOD)) else {
        return;
    };
    let (weight, bites) = world
        .get::<Fish>(e)
        .map_or((0.0, 0.0), |f| (f.weight, f.bites));
    let Some(mut r) = world.get_mut::<Reagents>(e) else {
        return;
    };
    let holder: &mut Holder = &mut r.0;
    let old_blood = holder.amount(blood);
    let protein_volume = holder.amount(protein);
    holder.reagents.retain(|x| x.id != blood);
    if old_blood > 0.0 || protein_volume > 0.0 {
        let initial = weight / BITE_DIVISOR;
        let left = initial - bites;
        let mult = if bites > 0.0 && left > 0.0 {
            initial / left
        } else {
            1.0
        };
        holder.maximum_volume += (protein_volume - old_blood) * mult;
        for x in &mut holder.reagents {
            if x.id == protein {
                x.volume *= 2.0;
            }
        }
    }
    holder.update_total();
}

/// `grind_results()` of a fish item, by weight.
pub fn grind_results(path: &str, weight: f32) -> Vec<(&'static str, f32)> {
    let Some(list) = nearest(&GRIND_RESULTS, path) else {
        return Vec::new();
    };
    let mult = ((weight / GRIND_DIVISOR * 10.0).floor() / 10.0).max(0.1);
    list.iter().map(|&(r, a)| (r, a * mult)).collect()
}

/// The fish has `grind_results()` (it grinds without reagents).
pub fn has_grind_results(world: &World, e: Entity) -> bool {
    world.get::<Fish>(e).is_some() && nearest(&GRIND_RESULTS, &path_of(world, e)).is_some()
}

/// `on_grind` (its protein turns into gibs) and `grind_results()`: what the grinder adds on
/// top of the fish's reagents.
pub fn grind_prepare(world: &mut World, e: Entity) -> Vec<(u16, f32)> {
    let Some(weight) = world.get::<Fish>(e).map(|f| f.weight) else {
        return Vec::new();
    };
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return Vec::new();
    };
    // Two `convert_reagent` calls of all the protein: the first leaves none for the blood.
    if let (Some(protein), Some(gibs)) = (chem.id(PROTEIN), chem.id(LIQUIDGIBS))
        && let Some(mut r) = world.get_mut::<Reagents>(e)
    {
        let amount = r.0.amount(protein);
        if amount > 0.0 {
            r.0.reagents.retain(|x| x.id != protein);
            r.0.update_total();
            r.0.add_reagent(
                &chem,
                gibs,
                amount * 0.4,
                ss13_reagents::DEFAULT_REAGENT_TEMPERATURE,
                None,
                None,
                true,
                false,
            );
        }
    }
    grind_results(&path_of(world, e), weight)
        .into_iter()
        .filter_map(|(p, a)| chem.id(p).map(|id| (id, a)))
        .collect()
}

/// `UsedforProcessing`: each fillet gets its share of every reagent of the fish (a reagent it
/// already has is set to the share, the rest of its own stay).
pub fn used_for_processing(world: &mut World, fish: Entity, original: &Holder, made: &[Entity]) {
    if world.get::<Fish>(fish).is_none() || made.is_empty() {
        return;
    }
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let share = 1.0 / made.len() as f32;
    for &m in made {
        let Some(mut r) = world.get_mut::<Reagents>(m) else {
            continue;
        };
        for reagent in &original.reagents {
            let volume = reagent.volume * share;
            if let Some(own) = r.0.reagents.iter_mut().find(|x| x.id == reagent.id) {
                own.volume = volume;
            } else {
                r.0.add_reagent(
                    &chem,
                    reagent.id,
                    volume,
                    original.chem_temp,
                    Some(reagent.purity),
                    Some(reagent.ph),
                    true,
                    false,
                );
            }
        }
        r.0.update_total();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fish(fluid: &str, traits: &[&str]) -> DmFish {
        DmFish {
            required_fluid_type: fluid.into(),
            fish_traits: traits.iter().map(|t| (*t).to_owned()).collect(),
            fillet_type: "/obj/item/food/fishmeat".into(),
            num_fillets: 1,
            ..default()
        }
    }

    #[test]
    fn bites_hold_protein_blood_salt_and_trait_reagents() {
        let goldfish = fish("Freshwater", &[]);
        assert_eq!(
            reagents_per_bite("/obj/item/fish/goldfish", &goldfish, false),
            vec![(PROTEIN.to_owned(), 2.0), (BLOOD.to_owned(), 1.0)]
        );
        let puffer = fish("Saltwater", &["/datum/fish_trait/toxic"]);
        let bite = reagents_per_bite("/obj/item/fish/pufferfish", &puffer, false);
        assert!(bite.contains(&(SALT.to_owned(), 0.4)));
        assert!(bite.contains(&("/datum/reagent/toxin/tetrodotoxin".to_owned(), 1.0)));
        // A subtype trait's list replaces its parent's.
        let carp = fish("Freshwater", &["/datum/fish_trait/toxic/carpotoxin"]);
        let bite = reagents_per_bite("/obj/item/fish/carp", &carp, false);
        assert!(bite.contains(&("/datum/reagent/toxin/carpotoxin".to_owned(), 4.0)));
        assert!(!bite.iter().any(|(p, _)| p.ends_with("tetrodotoxin")));
        // Cooked: twice the protein, no blood; slimefish replace the list.
        assert_eq!(
            reagents_per_bite("/obj/item/fish/goldfish", &goldfish, true),
            vec![(PROTEIN.to_owned(), 4.0)]
        );
        assert_eq!(
            reagents_per_bite("/obj/item/fish/slimefish", &goldfish, false),
            vec![("/datum/reagent/toxin/slimejelly".to_owned(), 5.0)]
        );
        assert!(!is_edible("/obj/item/fish/boned"));
        assert!(is_edible("/obj/item/fish/goldfish"));
        assert_eq!(
            food_types("/obj/item/fish/goldfish"),
            SEAFOOD | MEAT | RAW | GORE
        );
        assert_eq!(food_types("/obj/item/fish/ratfish"), MEAT | RAW | GORE);
        assert_eq!(
            fish_taste("/obj/item/fish/goldfish/three_eyes/gill", false)[1].text,
            "objection"
        );
        assert_eq!(
            fish_taste("/obj/item/fish/goldfish", true)[0].text,
            "cooked fish"
        );
    }

    #[test]
    fn size_and_weight_make_fillets_force_and_slowdown() {
        let def = fish("Freshwater", &[]);
        // 20 cm: one fillet; 100 cm: three, 1.5 s.
        assert_eq!(fillet(&def, 20.0).unwrap().amount, 1);
        let big = fillet(&def, 100.0).unwrap();
        assert_eq!((big.amount, big.time), (3, 15.0));
        assert!(fillet(&DmFish::default(), 50.0).is_none());
        assert_eq!(weight_rank(200.0), 1);
        assert_eq!(weight_rank(1000.0), 3);
        assert_eq!(weight_rank(4000.0), 5);
        // A 1000 kc normal fish: rank 3, w_class 3: no bonus, +2.
        assert_eq!(weapon_stats(6.0, 8.0, 8.0, 1000.0, 3), (8.0, 8.0, 5.0));
        // A tiny 200 kc fish: rank 1, w_class 1.
        assert_eq!(weapon_stats(6.0, 8.0, 8.0, 200.0, 1), (3.0, 7.0, 7.0));
        assert_eq!(slowdown(2000.0), 0.0);
        assert_eq!(slowdown(5000.0), 2.2);
        assert_eq!(
            grind_results("/obj/item/fish/boned", 1000.0),
            vec![(BONE_DUST, 20.0)]
        );
        assert_eq!(
            grind_results("/obj/item/fish/boned", 10.0),
            vec![(BONE_DUST, 1.0)]
        );
        assert!(grind_results("/obj/item/fish/goldfish", 1000.0).is_empty());
    }
}
