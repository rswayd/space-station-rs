//! Basic mobs eating, after tg `/datum/element/basic_eating` (`code/datums/elements/basic_eating.dm`)
//! and the controllers' `BB_BASIC_FOODS` (`find_food`, `move_to_and_eat`): what a mob eats, the
//! bite (heals `heal_amt`), and the `BB_NEXT_FOOD_EAT` cooldown its AI waits before looking for
//! more (tg `on_mob_eat`, `EAT_FOOD_COOLDOWN` unless the controller sets `BB_EAT_FOOD_COOLDOWN`).
//!
//! A mob eats what it is fed out of combat mode (tg `try_feed`) and what its AI walks up to.
// shortcut: the food lists are copied from each mob's `Initialize` (they are static lists or
// `typecacheof` expressions the DM dump does not resolve); move them to `mobs.ron` when the
// dump carries them.

use bevy::prelude::*;
use ss13_net::chat::server::SendChat;
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};

use super::BasicMob;
use super::ai::{AiController, Key, Value};
use crate::combat::CombatRng;
use crate::health::{DEFAULT_MESSAGE_RANGE, DamageType, Health};
use crate::inventory::CarriedBy;
use crate::server::PlayerMob;

/// `EAT_FOOD_COOLDOWN`, seconds.
pub const EAT_FOOD_COOLDOWN: f64 = 45.0;

/// A mob's `basic_eating` (and `BB_BASIC_FOODS`, the same list everywhere it is ported).
#[derive(Debug, PartialEq)]
pub struct Eating {
    /// `food_types`: DM type roots.
    pub foods: &'static [&'static str],
    /// `heal_amt`.
    pub heal: f32,
    /// `BB_EAT_FOOD_COOLDOWN`, seconds.
    pub cooldown: f64,
}

static COW: Eating = Eating {
    foods: &["/obj/item/food/grown/wheat"],
    heal: 0.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
/// The goat's `edibles`; without `basic_eating` nothing sets `BB_NEXT_FOOD_EAT`, so it forages
/// on without a pause.
static GOAT: Eating = Eating {
    foods: &[
        "/obj/structure/alien/resin/flower_bud",
        "/obj/structure/glowshroom",
        "/obj/structure/spacevine",
    ],
    heal: 0.0,
    cooldown: 0.0,
};
/// `/mob/living/basic/cow/moonicorn` `food_types`.
static MOONICORN: Eating = Eating {
    foods: &[super::farm::GALAXYTHISTLE],
    heal: 0.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
static LIZARD: Eating = Eating {
    foods: &["/mob/living/basic/butterfly", "/mob/living/basic/cockroach"],
    heal: 5.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
/// BandaStation `lizard/big` (iguanas, gators, crocodiles).
static BIG_LIZARD: Eating = Eating {
    foods: &[
        "/obj/item/food/meat",
        "/obj/item/food/deadmouse",
        "/mob/living/basic/mouse",
        "/mob/living/basic/butterfly",
        "/mob/living/basic/cockroach",
    ],
    heal: 5.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
static MOTHROACH: Eating = Eating {
    foods: &["/obj/item/clothing"],
    heal: 0.0,
    cooldown: 60.0,
};
static PENGUIN: Eating = Eating {
    foods: &["/obj/item/fish"],
    heal: 10.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
static SNAKE: Eating = Eating {
    foods: &["/mob/living/basic/mouse", "/obj/item/food/deadmouse"],
    heal: 2.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
static TURTLE: Eating = Eating {
    foods: &["/obj/item/seeds"],
    heal: 0.0,
    cooldown: EAT_FOOD_COOLDOWN,
};
static SNAIL: Eating = Eating {
    foods: &["/obj/item/food/grown", "/obj/item/food/appleslice"],
    heal: 0.0,
    cooldown: EAT_FOOD_COOLDOWN,
};

/// The goose's `basic_eating` (`food_types = /obj/item`, `COMSIG_MOB_PRE_EAT` lets only food
/// and plastic through: [`super::goose::goose_edible`]) and `BB_EAT_FOOD_COOLDOWN`.
static GOOSE: Eating = Eating {
    foods: &["/obj/item"],
    heal: 0.0,
    cooldown: 10.0,
};
/// Birdboat's calm controller: `BB_EAT_FOOD_COOLDOWN = 0.5 SECONDS`.
static BIRDBOAT: Eating = Eating {
    foods: &["/obj/item"],
    heal: 0.0,
    cooldown: 0.5,
};

/// `cultist_pet/become_cultist`'s `cult_appetite` (dogs and cats eat nothing else here).
static CULT_PET: Eating = Eating {
    foods: &["/obj/item/organ", "/obj/effect/decal/cleanable/blood"],
    heal: 15.0,
    cooldown: EAT_FOOD_COOLDOWN,
};

/// Whether `eating` is a goose's.
pub fn is_goose(eating: &Eating) -> bool {
    std::ptr::eq(eating, &GOOSE) || std::ptr::eq(eating, &BIRDBOAT)
}

/// How far the AI looks for food: `forage_for_goose_food` searches `oview(4)`.
pub fn vision(eating: &Eating, default: u32) -> u32 {
    if is_goose(eating) { 4 } else { default }
}

/// `/mob/living/basic/gorilla` `gorilla_food`.
static GORILLA: Eating = Eating {
    foods: &[
        "/obj/item/food/bread/banana",
        "/obj/item/food/breadslice/banana",
        "/obj/item/food/cnds/banana_honk",
        "/obj/item/food/grown/banana",
        "/obj/item/food/popsicle/topsicle/banana",
        "/obj/item/food/salad/fruit",
        "/obj/item/food/salad/jungle",
        "/obj/item/food/sundae",
    ],
    heal: 10.0,
    cooldown: EAT_FOOD_COOLDOWN,
};

/// The `basic_eating` of mob type `path` (cows and snakes through `tameable`).
pub fn eating_of(path: &str) -> Option<&'static Eating> {
    let under = |root: &str| ss13_mapload::fidelity::is_under(path, root);
    // The wisdom cow's `setup_eating` does nothing.
    if under(super::farm::WISDOM_COW) {
        return None;
    }
    let table: [(&str, &'static Eating); 13] = [
        ("/mob/living/basic/goose/vomit", &BIRDBOAT),
        ("/mob/living/basic/goose", &GOOSE),
        ("/mob/living/basic/gorilla", &GORILLA),
        ("/mob/living/basic/lizard/big", &BIG_LIZARD),
        ("/mob/living/basic/lizard", &LIZARD),
        ("/mob/living/basic/cow/moonicorn", &MOONICORN),
        ("/mob/living/basic/cow", &COW),
        ("/mob/living/basic/goat", &GOAT),
        ("/mob/living/basic/mothroach", &MOTHROACH),
        ("/mob/living/basic/pet/penguin", &PENGUIN),
        ("/mob/living/basic/snake", &SNAKE),
        ("/mob/living/basic/turtle", &TURTLE),
        ("/mob/living/basic/snail", &SNAIL),
    ];
    table
        .into_iter()
        .find(|(root, _)| under(root))
        .map(|(_, e)| e)
}

/// The mob's [`Eating`].
pub fn eating(world: &World, mob: Entity) -> Option<&'static Eating> {
    if world.get::<super::cult_pets::CultPet>(mob).is_some() {
        return Some(&CULT_PET);
    }
    eating_of(&world.get::<BasicMob>(mob)?.def.path)
}

/// `is_type_in_list(thing, food_types)`, by the thing's DM type.
pub fn is_food(world: &World, thing: Entity, eating: &Eating) -> bool {
    let Ok(e) = world.get_entity(thing) else {
        return false;
    };
    let path: Option<&str> = e
        .get::<BasicMob>()
        .map(|b| b.def.path.as_str())
        .or_else(|| e.get::<ss13_mapload::DmItem>().map(|i| i.path.as_str()))
        .or_else(|| e.get::<ss13_mapload::DmObj>().map(|o| o.path.as_str()));
    let listed = path.is_some_and(|p| {
        eating
            .foods
            .iter()
            .any(|root| ss13_mapload::fidelity::is_under(p, root))
    });
    // Vines are spawned without a prototype: the goat knows them by their component.
    let vine = std::ptr::eq(eating, &GOAT)
        && world
            .get::<crate::events::space_vines::Vine>(thing)
            .is_some();
    // The turtle's `pre_eat_food`: only seeds of plants that bear food.
    vine || (listed
        && (!std::ptr::eq(eating, &TURTLE) || super::critters::turtle_accepts(world, thing))
        && (!is_goose(eating) || super::goose::goose_edible(world, thing)))
}

/// tg `pickup_item` on a food target: on a turf (not carried), and never a player's mob (tg
/// would delete it; ss13-rs keeps players' entities).
pub fn edible_now(world: &World, eater: Entity, thing: Entity, eating: &Eating) -> bool {
    thing != eater
        && world.get::<TilePos>(thing).is_some()
        && world.get::<CarriedBy>(thing).is_none()
        && world.get::<PlayerMob>(thing).is_none()
        && is_food(world, thing, eating)
}

/// tg `basic_eating/try_eating` + `finish_eating`: the bite message, the heal and the food
/// gone. Returns the game time of the eater's next meal (tg `on_mob_eat` -> `BB_NEXT_FOOD_EAT`)
/// when it ate; the caller puts it on the blackboard (the planner holds it while planning).
pub fn eat(world: &mut World, eater: Entity, food: Entity) -> Option<f64> {
    eat_fed(world, eater, food, None)
}

/// [`eat`] of what `feeder` holds out (tg `try_eating`'s `feeder`).
pub fn eat_fed(
    world: &mut World,
    eater: Entity,
    food: Entity,
    feeder: Option<Entity>,
) -> Option<f64> {
    let eating = eating(world, eater)?;
    if !is_food(world, food, eating) {
        return None;
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    if std::ptr::eq(eating, &TURTLE) {
        super::critters::turtle_ate(world, eater, food);
    }
    // The goat has no `basic_eating`: its `ai_interact` bites through `on_pre_attack`.
    if std::ptr::eq(eating, &GOAT) {
        return super::farm::goat_eat(world, eater, food).then_some(now + eating.cooldown);
    }
    if is_goose(eating) {
        return super::goose::eat(world, eater, food, feeder).then_some(now + eating.cooldown);
    }
    if !bite(world, eater, food, eating.heal) {
        return None;
    }
    Some(now + eating.cooldown)
}

/// `finish_eating`: the bite message and sound, the heal, the food gone (one of a stack).
pub fn bite(world: &mut World, eater: Entity, food: Entity, heal: f32) -> bool {
    if !bite_message(world, eater, food, heal) {
        return false;
    }
    if world.get::<crate::tools::Stack>(food).is_some() {
        crate::tools::consume(world, food, 1);
    } else {
        world.despawn(food);
    }
    true
}

/// `try_eating`'s message, the heal and `finish_eating`'s sound, the food left alone.
pub fn bite_message(world: &mut World, eater: Entity, food: Entity, heal: f32) -> bool {
    let Some(&pos) = world.get::<TilePos>(eater) else {
        return false;
    };
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    // tg `pick("bite","chew","nibble","gnaw","gobble","chomp")`, in BandaStation's
    // `[eat_verbs]` third person.
    const VERBS: [&str; 6] = [
        "кусает",
        "жуёт",
        "покусывает",
        "грызёт",
        "пожирает",
        "лопает",
    ];
    let verb = VERBS[rng.range(0, VERBS.len() as u32 - 1) as usize];
    world.resource_mut::<CombatRng>().0 = rng.0;
    let name = |e: Entity| {
        world
            .get::<Name>(e)
            .map(|n| n.as_str().to_owned())
            .or_else(|| world.get::<ss13_mapload::DmName>(e).map(|n| n.name.clone()))
            .unwrap_or_default()
    };
    let (eater_name, food_name) = (name(eater), name(food));
    let mut chars = eater_name.chars();
    let eater_name: String = chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    if heal > 0.0
        && let Some(mut health) = world.get_mut::<Health>(eater)
    {
        health.adjust(DamageType::Brute, -heal);
    }
    let clients = crate::obj_damage::clients_in_range(world, pos, DEFAULT_MESSAGE_RANGE, &[]);
    world.write_message(SendChat {
        clients,
        message: ChatMessage {
            channel: ChatChannel::Info,
            segments: vec![ChatSegment::new(
                Span::Notice,
                format!("{eater_name} {verb} {food_name}."),
            )],
        },
    });
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, "sound/items/eatfood.ogg", 30.0, true),
    );
    true
}

/// A human feeds a basic mob what it eats, out of combat mode (tg `basic_eating/try_feed`), or
/// what tames it (the `basic_eating` `tameable` adds): true when the mob ate it. Then tg
/// `COMSIG_MOB_ATE` with the feeder: `tameable/try_tame` (`crate::mobs::pets`), and a parrot's
/// cracker (`consume_cracker`, `crate::mobs::parrot`).
pub fn try_feed(world: &mut World, mob: Entity, food: Entity, feeder: Entity) -> bool {
    let conscious = world.get::<crate::health::Stat>(mob) == Some(&crate::health::Stat::Conscious);
    if !conscious {
        return false;
    }
    if super::vermin::feed_cheese(world, mob, food, feeder) {
        return true;
    }
    let food_path = world
        .get::<ss13_mapload::DmItem>(food)
        .map(|i| i.path.clone())
        .unwrap_or_default();
    let eats = eating(world, mob).is_some_and(|e| is_food(world, food, e));
    if eats {
        let Some(next) = eat_fed(world, mob, food, Some(feeder)) else {
            return false;
        };
        if let Some(mut controller) = world.get_mut::<AiController>(mob) {
            controller.bb.set(Key::NextFoodEat, Value::Time(next));
        }
    } else if super::pets::is_tame_food(world, mob, &food_path) {
        if !bite(world, mob, food, 0.0) {
            return false;
        }
    } else {
        return false;
    }
    if world.get::<super::parrot::Parrot>(mob).is_some()
        && ss13_mapload::fidelity::is_under(&food_path, "/obj/item/food/cracker")
    {
        super::parrot::ate_cracker(world, mob);
    }
    super::pets::try_tame(world, mob, feeder, &food_path);
    true
}
