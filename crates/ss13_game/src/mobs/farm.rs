//! Farm animals (server): udders, tipping cows, laying hens, fertile eggs and chicks growing
//! up, after tg `/datum/component/udder` (`/obj/item/udder`), `/datum/component/tippable` with the
//! cow's `after_cow_tipped` and `tipped_reaction`, `/datum/component/egg_layer`,
//! `/datum/component/fertile_egg` and `/datum/component/growth_and_differentiation`.
//!
//! - Cows and female goats have an [`Udder`] of 50 u: 20 u of milk to begin with, then every
//!   `SSobj` fire (2 s) a 5% chance of 5-10 u more. A reagent cup clicked on the living animal
//!   takes 5-10 u (`milk`); examining tells how full it is.
//! - A cow is tipped by a right click in combat mode (0.5 s), lies on its back immobile until
//!   someone rights it (right click again, 0.5 s) or it rights itself after its own 25-50 s;
//!   10-20 s after the tip its AI begins pleading with someone nearby (`tip_reaction`).
//! - Hens ([`EggLayer`]) eat wheat from the hand (1-4 eggs more, at most 8) and lay organic eggs
//!   (`SPT_PROB(1.5)` per `SSobj` fire); a quarter of them are fertile while there are at most
//!   `MAX_CHICKENS` chickens ([`FertileEgg`]): an egg lying on a floor hatches a chick after
//!   200 growth (1-2 per second), one picked up spoils. A chick ([`Growth`]) grows up into a
//!   chicken (`growth_and_differentiation`, 0.5-1% a second) unless a player has it. The easter
//!   rabbit is an egg layer too: carrots, surprise eggs, 10 to begin with, never fertile.
//! - Sheep ([`MobHarvest`]) grow one shearing every 3 minutes (at most 10, 1 to begin with); a
//!   razor shears one (5 s) into wool, grass takes 30 s off the wait, a sheep with nothing to
//!   shear wears its `_harvested` sprite. Offered on the cult's rune a sheep is not taken but
//!   gets a hat ([`CultLamb`], [`sheep_sacrificed`]).
//! - The wisdom cow ([`WisdomCow`]) is not tameable and eats nothing; its udder makes a random
//!   reagent (`get_random_reagent_id`); a hand out of combat mode on it while it is conscious
//!   gives that hand's owner 500 experience of a random skill, and it vanishes in smoke
//!   ([`wisdom_touch`]).
//! - The moonicorn ([`Moonicorn`]) gives `mushroomhallucinogen`, eats and is tamed by
//!   galaxythistle, attacks whoever does not hold one (`Strategy::Moonicorn`), injects 5 u of
//!   pax with every landed hit (`venomous`, through any clothing), grows fairy grass on every
//!   tile it steps on (`movement_turf_changer`) and, tamed, takes its tamer's factions.
//! - Goats ([`Goat`]) eat the vines, glowshrooms and flower buds they walk onto or forage
//!   (`eat_plant`: a vine with its `on_eat`, a bud 30-50 damage, a glowshroom gone, 10% "Nom"),
//!   take a 20-brute chomp out of plant mobs instead of hitting them (a pod person loses a random
//!   limb), and get an evil gleam in the eye when attacked (once per 20 s).
// shortcut: the wisdom cow's skill is one of the ported skills (`crate::skills::Skill::ALL`);
// eggs are not heated or incubated (tg only needs a turf).

use bevy::prelude::*;
use ss13_chat::capitalize;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, TilePos};
use ss13_world::Moved;

use super::BasicMob;
use super::ai::{AiController, Key, Value};
use crate::click_handlers::ClickCtx;
use crate::combat::{CombatMode, CombatRng};
use crate::health::Stat;
use crate::inventory::CarriedBy;
use crate::tools::{Actor, DoAfter};

/// `/obj/item/udder` `size`, `production_probability`, the 20 u it starts with.
const UDDER_SIZE: f32 = 50.0;
const UDDER_PRODUCTION_PROB: f32 = 5.0;
const UDDER_START: f32 = 20.0;
const MILK: &str = "/datum/reagent/consumable/milk";
const CUP_ROOT: &str = "/obj/item/reagent_containers/cup";
/// `DEFAULT_REAGENT_TEMPERATURE`.
const REAGENT_TEMP: f32 = 300.0;
/// `SSobj` and `SSdcs` waits.
const SSOBJ_WAIT: f64 = 2.0;
const SSDCS_WAIT: f64 = 1.0;
/// The cow's `tip_time`, `untip_time` (deciseconds).
const TIP_DS: f32 = 5.0;
const COW: &str = "/mob/living/basic/cow";
/// `/mob/living/basic/cow/wisdom` (spawned by `crate::events::wisdom_cow`).
pub const WISDOM_COW: &str = "/mob/living/basic/cow/wisdom";
/// `granted_experience` default.
const WISDOM_EXPERIENCE: f32 = 500.0;
const GOAT: &str = "/mob/living/basic/goat";
const MOONICORN: &str = "/mob/living/basic/cow/moonicorn";
/// `/mob/living/basic/cow/moonicorn` `milked_reagent`.
const MOONICORN_MILK: &str = "/datum/reagent/drug/mushroomhallucinogen";
/// Its `food_types` (and what tames it, `crate::mobs::pets`).
pub const GALAXYTHISTLE: &str = "/obj/item/food/grown/galaxythistle";
/// Its `venomous` reagent and amount.
const PAX: &str = "/datum/reagent/pax";
const PAX_UNITS: f32 = 5.0;
/// Its `movement_turf_changer` turf.
const FAIRY_GRASS: &str = "/turf/open/floor/grass/fairy";
/// `/mob/living/basic/goat` `edibles`.
const GLOWSHROOM: &str = "/obj/structure/glowshroom";
/// `gleam_delay`.
const GLEAM_DELAY: f64 = 20.0;
/// The `MOB_PLANT` basic mobs (`mob_biotypes` of their types).
const PLANT_MOBS: [&str; 7] = [
    "/mob/living/basic/tree",
    "/mob/living/basic/mushroom",
    "/mob/living/basic/killer_tomato",
    "/mob/living/basic/turtle",
    "/mob/living/basic/venus_human_trap",
    "/mob/living/basic/seedling",
    "/mob/living/basic/clown/banana",
];
const CHICKEN: &str = "/mob/living/basic/chicken";
const CHICK: &str = "/mob/living/basic/chick";
const ORGANIC_EGG: &str = "/obj/item/food/egg/organic";
const WHEAT: &str = "/obj/item/food/grown/wheat";
const EASTER_RABBIT: &str = "/mob/living/basic/rabbit/easter";
const SURPRISE_EGG: &str = "/obj/item/surprise_egg";
const CARROT: &str = "/obj/item/food/grown/carrotlike/carrot";
/// The easter rabbit's `lay_messages` (English in BandaStation too).
const RABBIT_LAYING_MESSAGES: [&str; 4] = [
    "hides an egg.",
    "scampers around suspiciously.",
    "begins making a huge racket.",
    "begins shuffling.",
];
const SHEEP: &str = "/mob/living/basic/sheep";
const SHEEP_DMI: &str = "icons/mob/simple/sheep.dmi";
/// The sheep's `mob_harvest`: a razor shears wool, grass speeds it up.
const RAZOR: &str = "/obj/item/razor";
const GRASS: &str = "/obj/item/food/grown/grass";
const WOOL: &str = "/obj/item/stack/sheet/cotton/wool";
/// `max_ready`, `item_generation_wait`, `item_reduction_time` (s), `item_harvest_time` (ds).
const WOOL_MAX: u32 = 10;
const WOOL_WAIT: f64 = 180.0;
const WOOL_FEED_CUT: f64 = 30.0;
const SHEAR_DS: f32 = 50.0;
const SHEAR_SOUND: &str = "sound/items/handling/surgery/scalpel1.ogg";
/// `MAX_CHICKENS`.
pub const MAX_CHICKENS: usize = 50;
/// `EGG_LAYING_MESSAGES` (BandaStation keeps them in English).
pub(crate) const EGG_LAYING_MESSAGES: [&str; 4] = [
    "lays an egg.",
    "squats down and croons.",
    "begins making a huge racket.",
    "begins clucking raucously.",
];
/// `fertile_egg` `total_growth_required` of the chicken's eggs.
const EGG_GROWTH_REQUIRED: f32 = 200.0;

/// `/obj/item/udder` with its reagents (one reagent: what the animal makes).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Udder {
    pub reagent: String,
    pub volume: f32,
}

/// `/datum/component/tippable` of a cow.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Tippable {
    pub tipped: bool,
    /// `self_right_time`, rolled at `Initialize`.
    pub self_right_secs: f64,
    /// When it rights itself (while tipped).
    pub right_at: f64,
    /// `after_cow_tipped`: when the AI starts pleading, and with whom.
    pub react_at: Option<(f64, Entity)>,
}

/// `/datum/component/egg_layer`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct EggLayer {
    pub eggs_left: u32,
    /// `eggs_added_from_eating`, `max_eggs_held`.
    pub per_feed: u32,
    pub max: u32,
    /// `egg_type`, `food_types` (one root each here), `feed_messages`, `lay_messages`.
    pub egg: &'static str,
    pub food: &'static str,
    pub feed: &'static [&'static str],
    pub lay: &'static [&'static str],
    /// The chicken's `egg_laid` callback: a quarter of the eggs are fertile.
    pub fertile: bool,
}

/// `/datum/component/mob_harvest` (a sheep's wool): `amount_ready`, `item_generation_time`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MobHarvest {
    pub ready: u32,
    pub left: f64,
}

/// `/mob/living/basic/sheep` `cult_converted`: offered on the cult's rune, it wears a hat.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CultLamb;

/// `/datum/component/fertile_egg` of a chicken's egg.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct FertileEgg {
    pub growth: f32,
}

/// `/datum/component/growth_and_differentiation` of a chick (`percent_grown`).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Growth {
    pub percent: f32,
    pub into: &'static str,
}

/// `/mob/living/basic/cow/moonicorn`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moonicorn;

/// `/mob/living/basic/goat` with its `gleam_cooldown`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Goat {
    pub gleam_ready_at: f64,
}

/// A timed farm action ([`crate::construction::Job::Fauna`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarmJob {
    Tip,
    Untip,
    /// A turtle drinks from a container (`crate::mobs::critters`).
    TurtleDrink,
    /// `mob_harvest/harvest_item`: wool off a sheep.
    Shear,
}

#[derive(Resource, Default)]
struct FarmClock {
    obj: f64,
    dcs: f64,
}

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    app.init_resource::<FarmClock>().add_systems(
        Update,
        (process.after(crate::health::HealthSystems), on_moved),
    );
    // A hen eats wheat from the hand (before `food::item_interaction` takes food on mobs).
    app.add_click_handler(ClickPhase::HeldOnTarget, 3260, feed_egg_layer);
    // A razor shears a sheep, grass feeds it (`mob_harvest/on_attackby`).
    app.add_click_handler(ClickPhase::HeldOnTarget, 3266, harvest_click);
    // A cup milks an udder; a turtle drinks nutrients (before `chem::item_interaction`).
    app.add_click_handler(ClickPhase::HeldOnTarget, 3660, |w, c| {
        milk(w, c) || super::critters::turtle_drink(w, c)
    });
}

/// The farm parts of a new basic mob.
pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    let path = def.path.as_str();
    let female = world.get::<super::pets::Gender>(mob) == Some(&super::pets::Gender::Female);
    if is_under(path, COW) || (is_under(path, GOAT) && female) {
        let reagent = if is_under(path, WISDOM_COW) {
            random_reagent(world).unwrap_or_else(|| MILK.to_owned())
        } else if is_under(path, MOONICORN) {
            MOONICORN_MILK.to_owned()
        } else {
            MILK.to_owned()
        };
        world.entity_mut(mob).insert(Udder {
            reagent,
            volume: UDDER_START,
        });
    }
    if is_under(path, MOONICORN) {
        world.entity_mut(mob).insert(Moonicorn);
    }
    if is_under(path, GOAT) {
        world.entity_mut(mob).insert(Goat {
            gleam_ready_at: 0.0,
        });
    }
    if is_under(path, WISDOM_COW) {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let skill = crate::skills::Skill::ALL
            [rng.range(0, crate::skills::Skill::ALL.len() as u32 - 1) as usize];
        world.resource_mut::<CombatRng>().0 = rng.0;
        world.entity_mut(mob).insert(WisdomCow {
            skill,
            experience: WISDOM_EXPERIENCE,
        });
    }
    if is_under(path, COW) {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let secs = f64::from(rng.range(250, 500)) / 10.0;
        world.resource_mut::<CombatRng>().0 = rng.0;
        world.entity_mut(mob).insert(Tippable {
            tipped: false,
            self_right_secs: secs,
            right_at: 0.0,
            react_at: None,
        });
        if let Some(mut c) = world.get_mut::<AiController>(mob) {
            c.bb.set(Key::TipReacting, Value::Bool(false));
        }
    }
    // BandaStation: the rooster lays no eggs (`can_egg_layer = FALSE`).
    if is_under(path, CHICKEN) && !is_under(path, "/mob/living/basic/chicken/cock") {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let per_feed = rng.range(1, 4);
        world.resource_mut::<CombatRng>().0 = rng.0;
        world.entity_mut(mob).insert(EggLayer {
            eggs_left: 0,
            per_feed,
            max: 8,
            egg: ORGANIC_EGG,
            food: WHEAT,
            feed: &["довольно кудахчет."],
            lay: &EGG_LAYING_MESSAGES,
            fertile: true,
        });
    }
    if is_under(path, EASTER_RABBIT) {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let per_feed = rng.range(1, 4);
        world.resource_mut::<CombatRng>().0 = rng.0;
        world.entity_mut(mob).insert(EggLayer {
            eggs_left: 10,
            per_feed,
            max: 8,
            egg: SURPRISE_EGG,
            food: CARROT,
            feed: &["радостно грызёт.", "радостно хрумкает."],
            lay: &RABBIT_LAYING_MESSAGES,
            fertile: false,
        });
    }
    if is_under(path, SHEEP) {
        world.entity_mut(mob).insert(MobHarvest {
            ready: 1,
            left: WOOL_WAIT,
        });
    }
    // `/mob/living/basic/chick/permanent` has no `grow_as`.
    if is_under(path, CHICK) && !is_under(path, "/mob/living/basic/chick/permanent") {
        world.entity_mut(mob).insert(Growth {
            percent: 0.0,
            into: CHICKEN,
        });
    }
}

/// `/mob/living/basic/cow/wisdom` `granted_wisdom`, `granted_experience`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct WisdomCow {
    pub skill: crate::skills::Skill,
    pub experience: f32,
}

/// `get_random_reagent_id()`: a reagent with `REAGENT_SPAWN_RANDOM_PRODUCERS`.
pub(crate) fn random_reagent(world: &mut World) -> Option<String> {
    let pool = world
        .get_resource::<crate::botany::Botany>()
        .map(|b| b.0.data.random_reagents.clone())
        .filter(|p| !p.is_empty())?;
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let pick = pool[rng.range(0, pool.len() as u32 - 1) as usize].clone();
    world.resource_mut::<CombatRng>().0 = rng.0;
    Some(pick)
}

/// The wisdom cow's `attack_hand` out of combat mode (the caller checked both are conscious):
/// the user gains its experience, the cow vanishes in smoke. True when `cow` is one.
pub fn wisdom_touch(world: &mut World, user: Entity, cow: Entity) -> bool {
    let Some(wisdom) = world.get::<WisdomCow>(cow).copied() else {
        return false;
    };
    let name = super::defense::name_of(world, cow);
    if let Some(client) = world
        .get::<crate::server::PlayerMob>(user)
        .map(|p| p.client)
    {
        crate::tools::tell(
            world,
            client,
            Span::NiceGreen,
            format!("{name} шепчет вам глубокую мудрость и исчезает!"),
        );
    }
    // `user.mind?.adjust_experience`: skills live on the mob here.
    crate::skills::adjust_experience(world, user, wisdom.skill, wisdom.experience, false);
    if let Some(&pos) = world.get::<TilePos>(cow) {
        crate::effects::smoke::do_smoke(
            world,
            1,
            pos,
            None,
            crate::effects::smoke::SmokeKind::Basic,
        );
    }
    world.despawn(cow);
    true
}

/// `is_holding_item_of_type(/obj/item/food/grown/galaxythistle)`.
pub fn holding_galaxythistle(world: &World, mob: Entity) -> bool {
    world
        .get::<crate::inventory::Inventory>(mob)
        .is_some_and(|inv| {
            inv.hands.iter().flatten().any(|&item| {
                world
                    .get::<ss13_mapload::DmItem>(item)
                    .is_some_and(|i| is_under(&i.path, GALAXYTHISTLE))
            })
        })
}

/// The moonicorn's `venomous` pax after a landed hit (`INJECT_CHECK_PENETRATE_THICK`).
pub fn after_melee(world: &mut World, attacker: Entity, target: Entity) {
    if world.get::<Moonicorn>(attacker).is_none()
        || world.get::<Stat>(target).is_none_or(|s| *s == Stat::Dead)
    {
        return;
    }
    crate::medical::cyberimps::add_blood_reagent(world, target, PAX, PAX_UNITS);
}

/// `moonicorn/tamed`: `APPLY_FACTION_AND_ALLIES_FROM(src, tamer)` (its allies are the friends
/// list `tameable` already fills).
pub fn moonicorn_tamed(world: &mut World, cow: Entity, tamer: Entity) {
    let factions = world
        .get::<super::Faction>(tamer)
        .map_or_else(|| vec![super::Faction::NEUTRAL.to_owned()], |f| f.0.clone());
    if let Some(mut own) = world.get_mut::<super::Faction>(cow) {
        for f in factions {
            if !own.0.contains(&f) {
                own.0.push(f);
            }
        }
    }
}

/// `goat/on_pre_attack` on a living target: a plant mob loses a big chomp (20 brute, a pod
/// person a random limb) instead of being hit. True when it took the attack.
pub fn goat_pre_melee(world: &mut World, goat: Entity, target: Entity) -> bool {
    if world.get::<Goat>(goat).is_none() || !is_plant_mob(world, target) {
        return false;
    }
    super::defense::hurt(world, target, crate::health::DamageType::Brute, 20.0, None);
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let volume = rng.range(30, 50) as f32;
    let zone = crate::zone::BodyZone::ALL[rng.range(0, 5) as usize];
    world.resource_mut::<CombatRng>().0 = rng.0;
    if let Some(&pos) = world.get::<TilePos>(goat) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/items/eatfood.ogg", volume, true),
        );
    }
    let human = world.get::<crate::human::HumanLook>(target).is_some();
    let part = if human {
        crate::medical::bodyparts::dismember(world, target, zone, false);
        zone.ru().0
    } else {
        "body"
    };
    let name = capitalize(&super::defense::name_of(world, goat));
    let victim = super::defense::name_of(world, target);
    crate::medical::visible_userdanger(
        world,
        target,
        &format!("{name} takes a big chomp out of your {part}!"),
        &format!("{name} takes a big chomp out of {victim}!"),
        Span::Warning,
    );
    true
}

/// `mob_biotypes & MOB_PLANT`: a pod person, or one of the plant basic mobs.
pub(crate) fn is_plant_mob(world: &World, mob: Entity) -> bool {
    if let Some(b) = world.get::<BasicMob>(mob) {
        return PLANT_MOBS.iter().any(|root| is_under(&b.def.path, root));
    }
    world.get::<crate::human::HumanLook>(mob).is_some()
        && crate::species::def_of(world, mob).biotypes & crate::species::biotype::PLANT != 0
}

/// `goat/eat_plant` on one of its `edibles`; false for anything else.
pub fn goat_eat(world: &mut World, goat: Entity, plant: Entity) -> bool {
    let path = crate::construction::path_of(world, plant).unwrap_or_default();
    if world
        .get::<crate::events::space_vines::Vine>(plant)
        .is_some()
    {
        crate::events::space_vines::eat(world, plant, goat);
    } else if is_under(&path, crate::events::space_vines::FLOWER_BUD) {
        let damage = world.resource_mut::<CombatRng>().range(30, 50) as f32;
        crate::obj_damage::take_damage(world, plant, damage, crate::health::DamageType::Brute);
    } else if is_under(&path, GLOWSHROOM) {
        world.despawn(plant);
    } else {
        return false;
    }
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let nom = rng.chance(10.0);
    let volume = rng.range(30, 50) as f32;
    world.resource_mut::<CombatRng>().0 = rng.0;
    if nom {
        super::megafauna::say(world, goat, "Nom");
        if let Some(&pos) = world.get::<TilePos>(goat) {
            crate::sound::playsound(
                world,
                crate::sound::PlaySound::new(pos, "sound/items/eatfood.ogg", volume, true),
            );
        }
    }
    true
}

/// `goat/on_attacked`: an evil gleam, once per `gleam_delay`.
pub fn on_attacked(world: &mut World, victim: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(mut goat) = world.get_mut::<Goat>(victim) else {
        return;
    };
    if now < goat.gleam_ready_at {
        return;
    }
    goat.gleam_ready_at = now + GLEAM_DELAY;
    let name = capitalize(&super::defense::name_of(world, victim));
    let text = format!("{name} gets an evil-looking gleam in its eye.");
    crate::chem::visible(world, victim, &text, &text, Span::Danger);
}

/// Steps of goats (`goat/on_move`: the edibles on the new tile) and moonicorns
/// (`movement_turf_changer`: fairy grass under them).
// Cost: per step, one component lookup; a goat's or moonicorn's step looks at its tile.
fn on_moved(world: &mut World, mut cursor: Local<bevy::ecs::message::MessageCursor<Moved>>) {
    if !world.contains_resource::<Messages<Moved>>() {
        return;
    }
    let moved: Vec<Moved> = cursor
        .read(world.resource::<Messages<Moved>>())
        .copied()
        .filter(|m| {
            world.get::<Goat>(m.entity).is_some() || world.get::<Moonicorn>(m.entity).is_some()
        })
        .collect();
    for m in moved {
        if world.get::<Stat>(m.entity).is_none_or(|s| *s == Stat::Dead) {
            continue;
        }
        if world.get::<Moonicorn>(m.entity).is_some() {
            grow_fairy_grass(world, m.to);
            continue;
        }
        let here: Vec<Entity> = world
            .resource::<ss13_world::SpatialIndex>()
            .on_tile(m.to)
            .to_vec();
        for plant in here {
            if plant != m.entity && world.get_entity(plant).is_ok() {
                goat_eat(world, m.entity, plant);
            }
        }
    }
}

/// `movement_turf_changer/on_moved`: not over fairy grass already nor a groundless turf.
fn grow_fairy_grass(world: &mut World, pos: TilePos) {
    let Some(turf) = crate::construction::turf_at(world, pos) else {
        return;
    };
    let groundless = world
        .get::<ss13_mapload::undertile::DmTurf>(turf)
        .is_some_and(|t| t.groundless);
    let fairy =
        crate::construction::path_of(world, turf).is_some_and(|p| is_under(&p, FAIRY_GRASS));
    if !groundless && !fairy {
        crate::construction::place_on_top(world, pos, FAIRY_GRASS, true);
    }
}

/// Tipped over (tg `TRAIT_IMMOBILIZED` from `TIPPED_OVER`): no steps.
pub fn immobilized(world: &World, mob: Entity) -> bool {
    world.get::<Tippable>(mob).is_some_and(|t| t.tipped) || super::cult_pets::conjuring(world, mob)
}

/// `udder/on_examine`.
pub fn examine_lines(world: &World, mob: Entity, lines: &mut Vec<crate::examine::Line>) {
    harvest_examine(world, mob, lines);
    let Some(udder) = world.get::<Udder>(mob) else {
        return;
    };
    if world.get::<Stat>(mob) != Some(&Stat::Conscious) {
        return;
    }
    let name = super::defense::name_of(world, mob);
    let percent = (udder.volume / UDDER_SIZE * 100.0).round();
    let text = if percent <= 10.0 {
        format!("Вымя {name} пустое.")
    } else if percent < 100.0 {
        format!("Вымя {name} можно подоить, если есть во что.")
    } else {
        format!("Вымя {name} полное и круглое, его можно подоить, если есть во что.")
    };
    lines.push((Span::Notice, text));
    if world.get::<Tippable>(mob).is_some_and(|t| t.tipped) {
        lines.push((Span::Warning, format!("{name} лежит на спине!")));
    }
}

/// `udder/on_attackby` -> `milk`: a reagent cup on a conscious animal.
fn milk(world: &mut World, ctx: &ClickCtx) -> bool {
    let (Some(cup), mob) = (ctx.held, ctx.target) else {
        return false;
    };
    if world.get::<Udder>(mob).is_none() || ctx.modifiers.right {
        return false;
    }
    let is_cup = world
        .get::<ss13_mapload::DmItem>(cup)
        .is_some_and(|i| is_under(&i.path, CUP_ROOT));
    if !is_cup || world.get::<Stat>(mob) != Some(&Stat::Conscious) {
        return false;
    }
    let Some(chem) = world
        .get_resource::<crate::chem::Chem>()
        .map(|c| c.0.clone())
    else {
        return false;
    };
    let Some(holder) = world.get::<crate::chem::Reagents>(cup).map(|r| r.0.clone()) else {
        return false;
    };
    let cup_name = super::defense::name_of(world, cup);
    let mob_name = super::defense::name_of(world, mob);
    if holder.total_volume >= holder.maximum_volume {
        crate::tools::tell(
            world,
            ctx.client,
            Span::Warning,
            format!("{cup_name} полон."),
        );
        return true;
    }
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let want = rng.range(5, 10) as f32;
    world.resource_mut::<CombatRng>().0 = rng.0;
    let Some(udder) = world.get::<Udder>(mob).cloned() else {
        return false;
    };
    let amount = want
        .min(udder.volume)
        .min(holder.maximum_volume - holder.total_volume);
    let id = chem.id(&udder.reagent);
    if amount <= 0.0 || id.is_none() {
        crate::tools::tell(
            world,
            ctx.client,
            Span::Warning,
            "Вымя пустое. Подождите ещё немного...",
        );
        return true;
    }
    let mut holder = holder;
    let added = holder.add_reagent(
        &chem,
        id.expect("checked"),
        amount,
        REAGENT_TEMP,
        Some(1.0),
        None,
        false,
        false,
    );
    if let Some(mut r) = world.get_mut::<crate::chem::Reagents>(cup) {
        r.0 = holder;
    }
    crate::chem::refresh_container(world, &chem, cup);
    if let Some(mut u) = world.get_mut::<Udder>(mob) {
        u.volume = (u.volume - added.max(0.0)).max(0.0);
    }
    let user = super::defense::name_of(world, ctx.mob);
    crate::chem::visible(
        world,
        ctx.mob,
        &format!("Вы доите {mob_name} в {cup_name}."),
        &format!("{user} доит {mob_name} в {cup_name}."),
        Span::Notice,
    );
    true
}

/// `tippable/interact_with_tippable` (right click with an empty hand, in combat mode): tips the
/// cow over or rights it. True when the click is taken (no shove then).
pub fn tip_click(world: &mut World, actor: Actor, target: Entity) -> bool {
    let Some(tip) = world.get::<Tippable>(target).cloned() else {
        return false;
    };
    if !world.get::<CombatMode>(actor.mob).is_some_and(|c| c.0) {
        return false;
    }
    // `DOING_INTERACTION_WITH_TARGET`.
    if world
        .get::<DoAfter>(actor.mob)
        .is_some_and(|d| d.target == target)
    {
        return true;
    }
    let name = super::defense::name_of(world, target);
    let user = super::defense::name_of(world, actor.mob);
    if tip.tipped {
        crate::chem::visible(
            world,
            actor.mob,
            &format!("Вы начинаете поднимать {name}..."),
            &format!("{user} начинает поднимать {name}."),
            Span::Notice,
        );
        crate::tools::do_after(
            world,
            actor,
            target,
            TIP_DS,
            0,
            crate::construction::Job::Fauna(FarmJob::Untip),
        );
        return true;
    }
    // `try_tip`: not while it is down already.
    if world.get::<Stat>(target) != Some(&Stat::Conscious) {
        return true;
    }
    crate::chem::visible(
        world,
        actor.mob,
        &format!("Вы начинаете опрокидывать {name}..."),
        &format!("{user} начинает опрокидывать {name}."),
        Span::Warning,
    );
    crate::tools::do_after(
        world,
        actor,
        target,
        TIP_DS,
        0,
        crate::construction::Job::Fauna(FarmJob::Tip),
    );
    true
}

/// A finished [`FarmJob`].
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: FarmJob) {
    match job {
        FarmJob::Tip => do_tip(world, mob, action.target),
        FarmJob::Untip => do_untip(world, Some(mob), action.target),
        FarmJob::TurtleDrink => super::critters::turtle_drank(world, mob, action),
        FarmJob::Shear => sheared(world, mob, action.target),
    }
}

/// `do_tip` + the cow's `after_cow_tipped`.
pub fn do_tip(world: &mut World, tipper: Entity, cow: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(tip) = world.get::<Tippable>(cow).cloned() else {
        return;
    };
    // Two tippers at once: the second does nothing.
    if tip.tipped {
        return;
    }
    let name = super::defense::name_of(world, cow);
    let user = super::defense::name_of(world, tipper);
    crate::chem::visible(
        world,
        tipper,
        &format!("Вы опрокидываете {name}."),
        &format!("{user} опрокидывает {name}."),
        Span::Warning,
    );
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let react = f64::from(rng.range(100, 200)) / 10.0;
    world.resource_mut::<CombatRng>().0 = rng.0;
    if let Some(mut t) = world.get_mut::<Tippable>(cow) {
        t.tipped = true;
        t.right_at = now + t.self_right_secs;
        t.react_at = Some((now + react, tipper));
    }
    set_rotation(world, cow, 180);
    if let Some(mut c) = world.get_mut::<AiController>(cow) {
        c.movement.stop();
        c.cancel = true;
    }
}

/// `do_untip` (someone rights it) or `right_self` (`None`).
pub fn do_untip(world: &mut World, untipper: Option<Entity>, cow: Entity) {
    if !world.get::<Tippable>(cow).is_some_and(|t| t.tipped) {
        return;
    }
    let name = super::defense::name_of(world, cow);
    match untipper {
        Some(user) => {
            let user_name = super::defense::name_of(world, user);
            crate::chem::visible(
                world,
                user,
                &format!("Вы поднимаете {name}."),
                &format!("{user_name} поднимает {name}."),
                Span::Notice,
            );
        }
        None => super::defense::emote(world, cow, "встаёт на ноги."),
    }
    if let Some(mut t) = world.get_mut::<Tippable>(cow) {
        t.tipped = false;
        t.react_at = None;
    }
    set_rotation(world, cow, 0);
    if let Some(mut c) = world.get_mut::<AiController>(cow) {
        c.bb.set(Key::TipReacting, Value::Bool(false));
        c.bb.clear(Key::Tipper);
    }
}

/// `transform = turn(transform, 180)` while tipped.
fn set_rotation(world: &mut World, mob: Entity, degrees: u16) {
    if let Some(mut look) = world.get_mut::<Appearance>(mob)
        && look.rotation != degrees
    {
        look.rotation = degrees;
    }
}

/// `egg_layer/feed_food`: its food from the hand, out of combat mode.
fn feed_egg_layer(world: &mut World, ctx: &ClickCtx) -> bool {
    let (Some(food), hen) = (ctx.held, ctx.target) else {
        return false;
    };
    let Some(layer) = world.get::<EggLayer>(hen).cloned() else {
        return false;
    };
    let fits = world
        .get::<ss13_mapload::DmItem>(food)
        .is_some_and(|i| is_under(&i.path, layer.food));
    if !fits || world.get::<CombatMode>(ctx.mob).is_some_and(|c| c.0) {
        return false;
    }
    let name = super::defense::name_of(world, hen);
    if world.get::<Stat>(hen) == Some(&Stat::Dead) {
        crate::tools::tell(world, ctx.client, Span::Warning, format!("{name} мертва!"));
        return true;
    }
    if layer.eggs_left > layer.max {
        crate::tools::tell(
            world,
            ctx.client,
            Span::Warning,
            format!("{name} не выглядит голодной!"),
        );
        return true;
    }
    let food_name = super::defense::name_of(world, food);
    let user = super::defense::name_of(world, ctx.mob);
    crate::chem::visible(
        world,
        ctx.mob,
        &format!("Вы кормите {name} с руки: {food_name}."),
        &format!("{user} кормит {name} с руки: {food_name}."),
        Span::Notice,
    );
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let feed = layer.feed[rng.range(0, layer.feed.len() as u32 - 1) as usize];
    world.resource_mut::<CombatRng>().0 = rng.0;
    super::defense::emote(world, hen, feed);
    world.despawn(food);
    // tg adds `min(eggs_left + eggs_added_from_eating, max)` on top of `eggs_left` (doubling
    // it); the intended total is that minimum.
    if let Some(mut l) = world.get_mut::<EggLayer>(hen) {
        l.eggs_left = (l.eggs_left + l.per_feed).min(l.max);
    }
    true
}

/// The `SSobj` (2 s: udders, egg layers, fertile eggs) and `SSdcs` (1 s: chicks growing up)
/// processing, and the tippable timers.
// Cost: every 2 s a pass over the few udders, hens and eggs; every 1 s over the chicks.
fn process(world: &mut World) {
    let delta = world.resource::<Time>().delta_secs_f64();
    let now = world.resource::<Time>().elapsed_secs_f64();
    let (obj_fires, dcs_fires) = {
        let mut clock = world.resource_mut::<FarmClock>();
        clock.obj += delta;
        clock.dcs += delta;
        let obj = (clock.obj / SSOBJ_WAIT).floor();
        clock.obj -= obj * SSOBJ_WAIT;
        let dcs = (clock.dcs / SSDCS_WAIT).floor();
        clock.dcs -= dcs * SSDCS_WAIT;
        (obj as u32, dcs as u32)
    };
    tip_timers(world, now);
    for _ in 0..obj_fires {
        udders(world);
        harvests(world);
        lay_eggs(world);
        fertile_eggs(world);
    }
    for _ in 0..dcs_fires {
        grow(world);
    }
}

/// `right_self` after `self_right_time`; `set_tip_react_blackboard` after 10-20 s.
fn tip_timers(world: &mut World, now: f64) {
    let tipped: Vec<(Entity, Tippable)> = world
        .query::<(Entity, &Tippable)>()
        .iter(world)
        .filter(|(_, t)| t.tipped)
        .map(|(e, t)| (e, t.clone()))
        .collect();
    for (cow, tip) in tipped {
        if now >= tip.right_at {
            do_untip(world, None, cow);
            continue;
        }
        if let Some((at, tipper)) = tip.react_at
            && now >= at
        {
            if let Some(mut t) = world.get_mut::<Tippable>(cow) {
                t.react_at = None;
            }
            if let Some(mut c) = world.get_mut::<AiController>(cow) {
                c.bb.set(Key::TipReacting, Value::Bool(true));
                c.bb.set(Key::Tipper, Value::Entity(tipper));
            }
        }
    }
}

/// `udder/process` -> `generate`.
fn udders(world: &mut World) {
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let mut q = world.query::<(&mut Udder, &Stat)>();
    for (mut udder, stat) in q.iter_mut(world) {
        if *stat == Stat::Dead || !rng.chance(UDDER_PRODUCTION_PROB) {
            continue;
        }
        let add = rng.range(5, 10) as f32;
        udder.volume = (udder.volume + add).min(UDDER_SIZE);
    }
    world.resource_mut::<CombatRng>().0 = rng.0;
}

/// `mob_harvest/process`: one more shearing every `item_generation_wait` while alive.
fn harvests(world: &mut World) {
    let grown: Vec<Entity> = world
        .query::<(Entity, &mut MobHarvest, &Stat)>()
        .iter_mut(world)
        .filter_map(|(e, mut h, stat)| {
            if *stat == Stat::Dead || h.ready >= WOOL_MAX {
                return None;
            }
            h.left -= SSOBJ_WAIT;
            if h.left > 0.0 {
                return None;
            }
            h.left = WOOL_WAIT;
            h.ready += 1;
            Some(e)
        })
        .collect();
    for sheep in grown {
        super::set_look(world, sheep, false);
    }
}

/// `mob_harvest/on_update_icon_state`: the `_harvested` sprite while nothing is ready.
pub fn harvested(world: &World, mob: Entity) -> bool {
    world.get::<MobHarvest>(mob).is_some_and(|h| h.ready < 1)
}

/// `mob_harvest/on_examine`.
fn harvest_examine(world: &World, mob: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(h) = world.get::<MobHarvest>(mob) else {
        return;
    };
    let name = capitalize(&super::defense::name_of(world, mob));
    let text = match h.ready {
        0 => format!("{name}, похоже, нужно ещё немного времени."),
        1 => format!("{name} готова к стрижке."),
        n => format!("{name} можно постричь примерно {n} раз."),
    };
    lines.push((Span::Notice, text));
}

/// `mob_harvest/on_attackby`: a razor starts shearing (`harvest_item`), grass takes
/// `item_reduction_time` off the wait (`remove_wait_time`).
fn harvest_click(world: &mut World, ctx: &ClickCtx) -> bool {
    let (Some(held), sheep) = (ctx.held, ctx.target) else {
        return false;
    };
    let Some(harvest) = world.get::<MobHarvest>(sheep).cloned() else {
        return false;
    };
    let Some(path) = world
        .get::<ss13_mapload::DmItem>(held)
        .map(|i| i.path.clone())
    else {
        return false;
    };
    let name = super::defense::name_of(world, sheep);
    if is_under(&path, RAZOR) {
        if harvest.ready < 1 {
            crate::tools::tell(
                world,
                ctx.client,
                Span::Warning,
                format!("У {name}, кажется, недостаточно мягкой шерсти для стрижки."),
            );
            return true;
        }
        crate::tools::tell(
            world,
            ctx.client,
            Span::Notice,
            format!("Вы начинаете стричь мягкую шерсть с {name}..."),
        );
        let actor = Actor {
            client: ctx.client,
            mob: ctx.mob,
            item: Some(held),
        };
        crate::tools::do_after(
            world,
            actor,
            sheep,
            SHEAR_DS,
            0,
            crate::construction::Job::Fauna(FarmJob::Shear),
        );
        return true;
    }
    if !is_under(&path, GRASS) {
        return false;
    }
    if harvest.ready >= WOOL_MAX {
        crate::tools::tell(
            world,
            ctx.client,
            Span::Warning,
            format!(
                "{} выглядит слишком сытой, чтобы её кормить!",
                capitalize(&name)
            ),
        );
    } else {
        if let Some(mut h) = world.get_mut::<MobHarvest>(sheep) {
            h.left -= WOOL_FEED_CUT;
        }
        crate::tools::tell(
            world,
            ctx.client,
            Span::Notice,
            format!("Вы кормите {name}."),
        );
    }
    // tg deletes the grass even when the sheep is too full.
    world.despawn(held);
    true
}

/// The end of `harvest_item`'s `do_after`: one wool off the sheep.
fn sheared(world: &mut World, user: Entity, sheep: Entity) {
    let ready = world.get::<MobHarvest>(sheep).map(|h| h.ready);
    let Some(&pos) = world.get::<TilePos>(sheep) else {
        return;
    };
    // Someone else sheared it meanwhile.
    if !ready.is_some_and(|r| r >= 1) {
        return;
    }
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, SHEAR_SOUND, 20.0, true),
    );
    let name = super::defense::name_of(world, sheep);
    crate::tools::tell_mob(
        world,
        user,
        Span::Notice,
        format!("Вы состригаете немного мягкой шерсти с {name}."),
    );
    if let Some(mut h) = world.get_mut::<MobHarvest>(sheep) {
        h.ready -= 1;
    }
    super::set_look(world, sheep, false);
    crate::construction::spawn_obj(world, WOOL, pos);
}

/// The sheep's `on_sacrificed` (`COMSIG_LIVING_CULT_SACRIFICED`): `None` when `mob` is no
/// sheep; else the sacrifice stops, silently (`Some(true)`) when it was offered before.
pub fn sheep_sacrificed(world: &mut World, mob: Entity, invokers: &[Entity]) -> Option<bool> {
    let path = world.get::<BasicMob>(mob)?.def.path.clone();
    if !is_under(&path, SHEEP) {
        return None;
    }
    let name = super::defense::name_of(world, mob);
    if world.get::<CultLamb>(mob).is_some() {
        for &i in invokers {
            crate::tools::tell_mob(
                world,
                i,
                Span::CultItalic,
                format!("{} has already been sacrificed!", capitalize(&name)),
            );
        }
        return Some(true);
    }
    for &i in invokers {
        crate::tools::tell_mob(
            world,
            i,
            Span::CultItalic,
            "This feels a bit too cliché, don't you think?",
        );
    }
    world.entity_mut(mob).insert(CultLamb);
    super::megafauna::say(world, mob, "BAAAAAAAAH!");
    super::set_look(world, mob, false);
    Some(false)
}

/// The sheep's `update_overlays`: the cult hat while alive.
pub fn overlays(world: &World, mob: Entity, dead: bool) -> Option<Vec<ss13_shared::IconStateId>> {
    world.get::<CultLamb>(mob)?;
    if dead {
        return Some(Vec::new());
    }
    Some(
        world
            .get_resource::<ss13_mapload::IconIndex>()
            .and_then(|i| i.get(SHEEP_DMI, "hat"))
            .into_iter()
            .collect(),
    )
}

/// tg `SPT_PROB(percent_per_second, seconds)`.
fn spt_prob(rng: &mut CombatRng, percent_per_second: f64, seconds: f64) -> bool {
    let rate = 1.0 - (1.0 - percent_per_second / 100.0).powf(seconds);
    rng.chance((rate * 100.0) as f32)
}

/// `egg_layer/process` and the chicken's `egg_laid`.
fn lay_eggs(world: &mut World) {
    let hens: Vec<(Entity, TilePos, EggLayer)> = world
        .query::<(Entity, &EggLayer, &Stat, &TilePos)>()
        .iter(world)
        .filter(|(_, l, s, _)| l.eggs_left > 0 && **s == Stat::Conscious)
        .map(|(e, l, _, p)| (e, *p, l.clone()))
        .collect();
    for (hen, pos, layer) in hens {
        if world.get::<crate::closets::InCloset>(hen).is_some() {
            continue;
        }
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let lays = spt_prob(&mut rng, 1.5, SSOBJ_WAIT);
        let message = layer.lay[rng.range(0, layer.lay.len() as u32 - 1) as usize];
        let offset = [0, 0].map(|_: i16| rng.range(0, 12) as i16 - 6);
        let fertile = rng.chance(25.0);
        world.resource_mut::<CombatRng>().0 = rng.0;
        if !lays {
            continue;
        }
        super::defense::emote(world, hen, message);
        if let Some(mut l) = world.get_mut::<EggLayer>(hen) {
            l.eggs_left -= 1;
        }
        let Some(egg) = crate::construction::spawn_obj(world, layer.egg, pos) else {
            continue;
        };
        if let Some(mut look) = world.get_mut::<Appearance>(egg) {
            look.pixel_offset = offset;
        }
        if layer.fertile && fertile && chicken_count(world) <= MAX_CHICKENS {
            world.entity_mut(egg).insert(FertileEgg { growth: 0.0 });
        }
    }
}

/// `GLOB.chicken_count`: chickens in the world.
pub fn chicken_count(world: &mut World) -> usize {
    world
        .query::<&BasicMob>()
        .iter(world)
        .filter(|b| is_under(&b.def.path, CHICKEN))
        .count()
}

/// `fertile_egg/process`: grows on a turf, spoils elsewhere, hatches at 200.
fn fertile_eggs(world: &mut World) {
    let eggs: Vec<Entity> = world
        .query_filtered::<Entity, With<FertileEgg>>()
        .iter(world)
        .collect();
    for egg in eggs {
        let on_turf = world.get::<TilePos>(egg).is_some() && world.get::<CarriedBy>(egg).is_none();
        if !on_turf {
            world.entity_mut(egg).remove::<FertileEgg>();
            continue;
        }
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let rate = rng.range(1, 2) as f32;
        world.resource_mut::<CombatRng>().0 = rng.0;
        let Some(mut fertile) = world.get_mut::<FertileEgg>(egg) else {
            continue;
        };
        fertile.growth += rate * SSOBJ_WAIT as f32;
        if fertile.growth < EGG_GROWTH_REQUIRED {
            continue;
        }
        let Some(&pos) = world.get::<TilePos>(egg) else {
            continue;
        };
        let name = super::defense::name_of(world, egg);
        let clients = crate::obj_damage::clients_in_range(
            world,
            pos,
            crate::health::DEFAULT_MESSAGE_RANGE,
            &[],
        );
        world.write_message(ss13_net::chat::server::SendChat {
            clients,
            message: ss13_shared::chat::ChatMessage::simple(
                ss13_shared::chat::ChatChannel::Info,
                Span::Notice,
                format!("{name} с тихим треском вылупляется."),
            ),
        });
        world.despawn(egg);
        super::spawn::spawn_mob(world, CHICK, pos);
    }
}

/// `growth_and_differentiation/process` + `grow` (`ready_to_grow`: conscious; a player's chick
/// never grows, `COMSIG_MOB_CLIENT_LOGIN` kills the component).
fn grow(world: &mut World) {
    let chicks: Vec<(Entity, Growth)> = world
        .query::<(Entity, &Growth)>()
        .iter(world)
        .map(|(e, g)| (e, g.clone()))
        .collect();
    for (chick, growth) in chicks {
        if world.get::<crate::server::PlayerMob>(chick).is_some() {
            world.entity_mut(chick).remove::<Growth>();
            continue;
        }
        let stat = world.get::<Stat>(chick).copied();
        if stat == Some(Stat::Dead) {
            world.entity_mut(chick).remove::<Growth>();
            continue;
        }
        if growth.percent < 100.0 {
            // `SPT_PROB(100)` then `rand(0.5, 1)`.
            let mut rng = CombatRng(world.resource::<CombatRng>().0);
            let add = 0.5 + rng.unit() * 0.5;
            world.resource_mut::<CombatRng>().0 = rng.0;
            if let Some(mut g) = world.get_mut::<Growth>(chick) {
                g.percent += add;
            }
            continue;
        }
        let in_closet = world.get::<crate::closets::InCloset>(chick).is_some();
        if stat != Some(Stat::Conscious) || in_closet {
            continue;
        }
        let Some(&pos) = world.get::<TilePos>(chick) else {
            continue;
        };
        let new_name = super::mob_defs(world)
            .0
            .get(growth.into)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        super::defense::emote(world, chick, &format!("вырастает в {new_name}!"));
        world.despawn(chick);
        super::spawn::spawn_mob(world, growth.into, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut app = App::new();
        app.add_plugins(ss13_world::WorldPlugin);
        app.world_mut()
            .resource_mut::<ss13_world::SpatialIndex>()
            .create_level(1, 20, 20)
            .unwrap();
        let mut world = std::mem::take(app.world_mut());
        world.init_resource::<Time>();
        world.insert_resource(CombatRng(11));
        world
    }

    #[test]
    fn the_wisdom_cow_grants_its_skill_and_vanishes() {
        use crate::skills::{Skill, Skills};
        let mut w = world();
        let user = w.spawn(Stat::Conscious).id();
        let plain_cow = w.spawn(Stat::Conscious).id();
        assert!(!wisdom_touch(&mut w, user, plain_cow));
        // No tile: no smoke (the fixture world has no fluid groups).
        let cow = w
            .spawn((
                Stat::Conscious,
                WisdomCow {
                    skill: Skill::Mining,
                    experience: WISDOM_EXPERIENCE,
                },
            ))
            .id();
        assert!(wisdom_touch(&mut w, user, cow));
        assert!(w.get_entity(cow).is_err(), "it disappears");
        assert_eq!(w.get::<Skills>(user).unwrap().exp(Skill::Mining), 500.0);
    }

    #[test]
    fn a_tipped_cow_pleads_then_rights_itself() {
        let mut w = world();
        let cow = w
            .spawn((
                TilePos::new(5, 5, 1),
                Stat::Conscious,
                Tippable {
                    tipped: false,
                    self_right_secs: 30.0,
                    right_at: 0.0,
                    react_at: None,
                },
                AiController::default(),
            ))
            .id();
        let farmer = w.spawn((TilePos::new(6, 5, 1), Stat::Conscious)).id();
        do_tip(&mut w, farmer, cow);
        assert!(immobilized(&w, cow));
        let (react_at, tipper) = w.get::<Tippable>(cow).unwrap().react_at.unwrap();
        assert!((10.0..=20.0).contains(&react_at), "{react_at}");
        assert_eq!(tipper, farmer);
        // A second tipper changes nothing.
        do_tip(&mut w, farmer, cow);
        tip_timers(&mut w, 20.5);
        let bb = &w.get::<AiController>(cow).unwrap().bb;
        assert_eq!(bb.get(Key::TipReacting), Some(&Value::Bool(true)));
        assert_eq!(bb.entity(Key::Tipper), Some(farmer));
        tip_timers(&mut w, 30.5);
        assert!(!immobilized(&w, cow), "`self_right_time` passed");
        let bb = &w.get::<AiController>(cow).unwrap().bb;
        assert_eq!(bb.get(Key::TipReacting), Some(&Value::Bool(false)));
    }

    #[test]
    fn spt_prob_scales_with_time() {
        let mut rng = CombatRng(7);
        let hits = (0..10_000).filter(|_| spt_prob(&mut rng, 1.5, 2.0)).count();
        // 1 - 0.985^2 = 2.98%.
        assert!((250..350).contains(&hits), "{hits}");
    }

    #[test]
    fn a_goat_eats_its_edibles_and_gleams_once_per_delay() {
        let mut w = world();
        let goat = w
            .spawn((
                Goat {
                    gleam_ready_at: 0.0,
                },
                Stat::Conscious,
            ))
            .id();
        let obj = |path: &str| ss13_mapload::DmObj {
            path: path.to_owned(),
            ..Default::default()
        };
        let shroom = w.spawn(obj(GLOWSHROOM)).id();
        let table = w.spawn(obj("/obj/structure/table")).id();
        assert!(goat_eat(&mut w, goat, shroom));
        assert!(w.get_entity(shroom).is_err(), "the glowshroom is eaten");
        assert!(!goat_eat(&mut w, goat, table));
        assert!(w.get_entity(table).is_ok());
        on_attacked(&mut w, goat);
        assert_eq!(w.get::<Goat>(goat).unwrap().gleam_ready_at, GLEAM_DELAY);
        w.get_mut::<Goat>(goat).unwrap().gleam_ready_at = 5.0;
        on_attacked(&mut w, goat);
        assert_eq!(
            w.get::<Goat>(goat).unwrap().gleam_ready_at,
            5.0,
            "still cooling down"
        );
    }

    #[test]
    fn wool_grows_back_while_the_sheep_lives_and_has_room() {
        let mut w = world();
        let sheep = w
            .spawn((
                Stat::Conscious,
                MobHarvest {
                    ready: 0,
                    left: 3.0,
                },
            ))
            .id();
        assert!(harvested(&w, sheep));
        let mut lines = Vec::new();
        harvest_examine(&w, sheep, &mut lines);
        assert!(lines[0].1.contains("ещё немного времени"), "{lines:?}");
        harvests(&mut w);
        assert_eq!(w.get::<MobHarvest>(sheep).unwrap().ready, 0, "1 s left");
        harvests(&mut w);
        assert_eq!(
            w.get::<MobHarvest>(sheep).unwrap(),
            &MobHarvest {
                ready: 1,
                left: WOOL_WAIT
            }
        );
        assert!(!harvested(&w, sheep));
        w.get_mut::<MobHarvest>(sheep).unwrap().ready = WOOL_MAX;
        w.get_mut::<MobHarvest>(sheep).unwrap().left = 1.0;
        harvests(&mut w);
        assert_eq!(w.get::<MobHarvest>(sheep).unwrap().ready, WOOL_MAX, "full");
        let mut lines = Vec::new();
        harvest_examine(&w, sheep, &mut lines);
        assert!(lines[0].1.contains("примерно 10 раз"), "{lines:?}");
        w.get_mut::<MobHarvest>(sheep).unwrap().ready = 0;
        *w.get_mut::<Stat>(sheep).unwrap() = Stat::Dead;
        harvests(&mut w);
        assert_eq!(
            w.get::<MobHarvest>(sheep).unwrap().left,
            1.0,
            "dead: no time passes"
        );
    }

    #[test]
    fn a_sheep_on_the_offer_rune_gets_a_hat_once() {
        let mut w = world();
        let basic = |path: &str| BasicMob {
            def: std::sync::Arc::new(MobDef {
                path: path.to_owned(),
                ..Default::default()
            }),
            icon_living: String::new(),
            icon_dead: String::new(),
            mouth: false,
        };
        let sheep = w.spawn(basic(SHEEP)).id();
        let cow = w.spawn(basic(COW)).id();
        assert_eq!(sheep_sacrificed(&mut w, cow, &[]), None, "not a sheep");
        assert_eq!(sheep_sacrificed(&mut w, sheep, &[]), Some(false));
        assert!(w.get::<CultLamb>(sheep).is_some());
        assert_eq!(
            sheep_sacrificed(&mut w, sheep, &[]),
            Some(true),
            "silently refused the second time"
        );
        assert_eq!(
            overlays(&w, sheep, true),
            Some(Vec::new()),
            "no hat when dead"
        );
    }

    #[test]
    fn a_galaxythistle_in_hand_is_seen() {
        let mut w = world();
        let thistle = w
            .spawn(ss13_mapload::DmItem {
                path: GALAXYTHISTLE.to_owned(),
                ..Default::default()
            })
            .id();
        let mut inventory = crate::inventory::Inventory::default();
        let holder = w.spawn_empty().id();
        assert!(!holding_galaxythistle(&w, holder));
        inventory.hands[1] = Some(thistle);
        w.entity_mut(holder).insert(inventory);
        assert!(holding_galaxythistle(&w, holder));
    }
}
