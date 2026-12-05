//! Food (server): tg `/obj/item/food` with `/datum/component/edible` (`edible.dm`: `TryToEat`,
//! `TakeBite`, `On_Consume`), tasting (`mob/living/taste.dm`, `reagents/chemistry/taste.dm`),
//! `/datum/element/food_trash` and `/datum/element/processable` (`atom/_atom.dm`
//! `StartProcessingAtom`, edible `created_by_processing`).
//!
//! - Every food item ([`DmFood`]) gets a reagent holder of its `max_volume` (`INJECTABLE`)
//!   with its `food_reagents` at its purity, so chemistry (syringes, examine) sees it.
//! - Out of combat mode a held food clicked on yourself is eaten bite by bite: each bite takes
//!   `eat_time` (a `do_after`), moves `bite_consumption` units into the stomach, tastes them and
//!   starts the next bite; on someone else it is fed after 3 s, one bite. The eater's fullness
//!   decides the message and refuses a bite past `600 * (1 + overeat / 4000 s)`.
//! - An eaten-up food is deleted; its `trash_type` takes its place in the eater's hand.
//! - A tool clicked on food with a matching `processable` (a knife on bread, a rolling pin on
//!   dough) works on it for the element's time (`use_tool`) and replaces it with `amount`
//!   results that split its reagents (`table_required`: on a table or a tray); with several
//!   results for the tool a radial menu picks one (`ShowProcessingGui`).
// shortcut: no food buffs, decomposition, disgust, `TRAIT_FLESH_DESIRE`/`PECKISH`, golem
// materials, eating sounds, glutton trait or hologram food.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::{DmFood, DmItem, DmObj, DmTool};
use ss13_reagents::metabolism;
use ss13_reagents::{Chemistry, Holder, Owner, flags, is_under};
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_world::SpatialIndex;

use crate::chem::{Chem, MobReagents, Reagents, name_of, tell_mob, visible};
use crate::combat::{CombatMode, CombatRng};
use crate::hunger::Hunger;
use crate::inventory::{CarriedBy, Inventory};
use crate::tools::{Actor, DoAfter, do_after, tell, use_tool};

pub const FOOD_ROOT: &str = "/obj/item/food";
/// `EAT_TIME_FORCE_FEED`, deciseconds.
pub const EAT_TIME_FORCE_FEED: f32 = 30.0;
/// `DEFAULT_TASTE_SENSITIVITY` (a human tongue's `taste_sensitivity`).
pub const TASTE_SENSITIVITY: f32 = 15.0;
/// `TEXT_NO_TASTE`.
const TEXT_NO_TASTE: &str = "чего-то неописуемого";
/// Reagents with `carry_food_tastes = FALSE`: they never taste of the food they are in.
const NO_FOOD_TASTES: [&str; 2] = [
    "/datum/reagent/consumable/nutriment/fat/oil",
    "/datum/reagent/consumable/nutriment/organ_tissue/stomach_lining",
];
const NUTRIMENT_ROOT: &str = "/datum/reagent/consumable/nutriment";
const TABLE_ROOT: &str = "/obj/structure/table";
const TRAYS: [&str; 2] = ["/obj/item/storage/bag/tray", "/obj/item/plate/oven_tray"];

/// A food item's live edible state (`bitecount`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Food {
    pub bitecount: u32,
}

/// tg `last_taste_time`/`last_taste_text` of a mob.
#[derive(Component, Clone, Debug, Default)]
struct TasteMemory {
    time: f64,
    text: String,
}

/// A timed food action ([`crate::construction::Job::Food`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoodJob {
    /// One bite of the held food, by the eater.
    Bite,
    /// The held food forced on someone else.
    Feed,
    /// The `n`th `processable` of the target food with the held tool.
    Process(u8),
    /// The held item slipped into this food (`crate::food_storage`).
    Hide(Entity),
    /// The hidden item pulled out of this food.
    Unhide(Entity),
    /// The food cart packed or unpacked (`crate::food_cart`).
    FoodCart,
}

/// tg `TRAIT_DRIED` (`/datum/element/dryable/apply_dried_status`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dried;

/// `COLOR_DRIED_TAN`.
const DRIED_TAN: [u8; 4] = [0xAD, 0x72, 0x57, 0xFF];

/// Dried in place (tg `finish_drying` when the dried type is the item's own): `TRAIT_DRIED` and
/// the tan color.
// shortcut: a plain multiply by the tan instead of `color_transition_filter`.
pub fn dry(world: &mut World, item: Entity) {
    world.entity_mut(item).insert(Dried);
    if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(item) {
        look.color = Some(DRIED_TAN);
    }
}

pub struct FoodServerPlugin;

impl Plugin for FoodServerPlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // A can's tab, an egg cracked onto a griddle.
        app.add_click_handler(ClickPhase::AttackSelf, 1093, |w, c| {
            open_can(w, c.client, c.target)
        });
        app.add_click_handler(ClickPhase::HeldOnTarget, 1893, |w, c| {
            c.modifiers.right
                && c.held
                    .is_some_and(|h| crack_egg(w, c.client, c.mob, h, c.target, c.modifiers.pixel))
        });
        app.add_click_handler(ClickPhase::HeldOnTarget, 3300, |w, c| {
            c.held
                .is_some_and(|h| crate::food::item_interaction(w, c.client, c.mob, h, c.target))
        });
        app.add_observer(create_food_reagents);
        app.add_systems(
            Update,
            process_menu_answers
                .in_set(ss13_tgui::server::UiSystems::Handle)
                .after(ss13_tgui::prompt::PromptSystems::Answer),
        );
    }
}

pub fn is_food(path: &str) -> bool {
    is_under(path, FOOD_ROOT)
}

/// `/datum/component/edible/setup_initial_reagents`.
fn create_food_reagents(
    add: On<Add<DmFood>>,
    foods: Query<(&DmFood, Option<&DmItem>)>,
    chem: Option<Res<Chem>>,
    mut commands: Commands,
) {
    let Ok((dm, item)) = foods.get(add.entity) else {
        return;
    };
    let owner = Owner {
        path: item.map(|i| i.path.clone()).unwrap_or_default(),
        living: false,
    };
    let mut holder = Holder::new(dm.volume, flags::INJECTABLE, owner);
    if let Some(chem) = chem {
        let list: Vec<(u16, f32)> = dm
            .food_reagents
            .iter()
            .filter_map(|r| chem.0.id(&r.path).map(|id| (id, r.amount)))
            .collect();
        holder.add_reagent_list(&chem.0, &list, Some(dm.purity), true);
    }
    commands
        .entity(add.entity)
        .insert((Reagents(holder), Food::default()));
}

fn food_volume(world: &World, food: Entity) -> f32 {
    world
        .get::<Reagents>(food)
        .map_or(0.0, |r| r.0.total_volume)
}

/// tg `IsFoodGone`.
fn food_gone(world: &World, food: Entity) -> bool {
    world.get::<DmFood>(food).is_none() || food_volume(world, food) <= 0.0
}

/// The eater's `get_fullness()`.
fn fullness(world: &World, eater: Entity, only_consumable: bool) -> f32 {
    let nutrition = world.get::<Hunger>(eater).map_or(0.0, |h| h.nutrition);
    match (
        world.get_resource::<Chem>(),
        world.get::<MobReagents>(eater),
    ) {
        (Some(chem), Some(r)) => {
            metabolism::fullness(&chem.0, nutrition, &r.blood, &r.stomach, only_consumable)
        }
        _ => nutrition,
    }
}

fn overeat_secs(world: &World, eater: Entity) -> f32 {
    world.get::<Hunger>(eater).map_or(0.0, |h| h.overeat_secs)
}

/// tg `item_interaction` of food on a mob (`UseFromHand` -> `TryToEat`) and of a tool on food
/// (`processable`). True when the click was food's.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    if dunk(world, client, held, target) {
        return true;
    }
    if world.get::<CombatMode>(mob).is_some_and(|c| c.0) {
        return false;
    }
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    if world.get::<DmFood>(held).is_some() && world.get::<MobReagents>(target).is_some() {
        // `/obj/item/food/canned/attack`: not through a closed lid.
        if is_under(&item_path(world, held), CANNED) && world.get::<CanOpened>(held).is_none() {
            let name = name_of(world, held);
            tell(
                world,
                client,
                Span::Warning,
                format!("Крышка {name} ещё не открыта!"),
            );
            return true;
        }
        if crate::food_items::before_feed(world, mob, held, target) {
            return true;
        }
        try_to_eat(world, actor, target);
        return true;
    }
    let Some(tool) = world.get::<DmTool>(held).map(|t| t.behaviour.clone()) else {
        return false;
    };
    let matching: Vec<usize> = world
        .get::<DmFood>(target)
        .map(|f| {
            (0..f.processing.len())
                .filter(|&i| f.processing[i].tool == tool)
                .collect()
        })
        .unwrap_or_default();
    if matching.is_empty() {
        return false;
    }
    process_recipes(world, actor, target, &matching);
    true
}

/// tg `/datum/element/dunkable` `get_dunked`: a dunkable food used on a `DUNKABLE` container
/// soaks up to `amount_per_dunk` units. True when it was a dunk.
fn dunk(world: &mut World, client: Entity, held: Entity, target: Entity) -> bool {
    let Some(amount) = world
        .get::<DmFood>(held)
        .map(|f| f.dunk_amount)
        .filter(|&a| a > 0.0)
    else {
        return false;
    };
    let Some((container_flags, volume)) = world
        .get::<Reagents>(target)
        .map(|r| (r.0.flags, r.0.total_volume))
    else {
        return false;
    };
    if container_flags & flags::DUNKABLE == 0 {
        return false;
    }
    let (food, container) = (name_of(world, held), name_of(world, target));
    if container_flags & flags::DRAINABLE == 0 {
        tell(
            world,
            client,
            Span::Warning,
            format!("{container} is unable to be dunked in!"),
        );
        return true;
    }
    // Not tg: its message names the container twice ("You dunk the cup into the cup").
    if crate::chem::transfer(world, target, held, amount) > 0.0 {
        tell(
            world,
            client,
            Span::Notice,
            format!("You dunk {food} into {container}."),
        );
    } else if volume <= 0.0 {
        tell(
            world,
            client,
            Span::Warning,
            format!("{container} is empty!"),
        );
    } else {
        tell(world, client, Span::Warning, format!("{food} is full!"));
    }
    true
}

/// tg `CanConsume`.
fn can_consume(world: &mut World, actor: Actor, eater: Entity) -> bool {
    if world.get::<MobReagents>(eater).is_none() {
        return false;
    }
    if crate::clothing::cover::mouth_covered(world, eater).is_some() {
        tell(world, actor.client, Span::Warning, "рот закрыт!");
        return false;
    }
    // `COMSIG_CARBON_ATTEMPT_EAT` of a choking mob (`crate::afflictions`).
    !crate::afflictions::blocks_eating(world, eater)
}

/// The food a held item eats with: itself, what tongs hold, a plate's first food
/// (`crate::kitchen_ware`), a pancake stack's top one (`crate::food_items`) or clothing's moth
/// snack (`crate::species::moth`).
fn food_of(world: &World, item: Entity) -> Entity {
    crate::kitchen_ware::held_food(world, item)
        .or_else(|| crate::food_items::pancake_top(world, item))
        .or_else(|| {
            world
                .get::<crate::species::moth::MothSnack>(item)
                .map(|s| s.0)
        })
        .unwrap_or(item)
}

/// tg `TryToEat` up to its `do_after`. `actor.item` is the food, or tongs or a plate with it.
pub(crate) fn try_to_eat(world: &mut World, actor: Actor, eater: Entity) {
    let food = food_of(world, actor.item.expect("held food"));
    if food_gone(world, food) || !can_consume(world, actor, eater) {
        return;
    }
    if world.get::<DoAfter>(actor.mob).is_some() {
        return;
    }
    let eat_time = world.get::<DmFood>(food).map_or(10.0, |f| f.eat_time);
    let fullness = fullness(world, eater, false) + 10.0;
    let voracious = crate::quirks::has(world, eater, crate::quirks::Quirk::Voracious);
    // `EAT_TIME_VORACIOUS_MULT`, or `EAT_TIME_VORACIOUS_FULL_MULT` scaled by how full one is
    // (not when force-fed).
    let time_mult = match voracious {
        false => 1.0,
        true if fullness < crate::hunger::NUTRITION_LEVEL_FAT || eater != actor.mob => 0.65,
        true => fullness / crate::hunger::NUTRITION_LEVEL_FAT * 4.0,
    };
    if eater == actor.mob {
        do_after(
            world,
            actor,
            eater,
            eat_time * time_mult,
            0,
            crate::construction::Job::Food(FoodJob::Bite),
        );
        return;
    }
    let (feeder, victim, src) = (
        name_of(world, actor.mob),
        name_of(world, eater),
        name_of(world, food),
    );
    if fullness <= 600.0 * (1.0 + overeat_secs(world, eater) / 2000.0) || voracious {
        visible(
            world,
            actor.mob,
            &format!("Вы пытаетесь накормить {victim} с помощью {src}."),
            &format!("{feeder} пытается накормить {victim} с помощью {src}."),
            Span::Danger,
        );
        tell_mob(
            world,
            eater,
            Span::UserDanger,
            &format!("{feeder} пытается накормить вас с помощью {src}."),
        );
    } else {
        visible(
            world,
            actor.mob,
            &format!("Вы больше не можете протолкнуть {src} в горло {victim}!"),
            &format!("{feeder} больше не может протолкнуть {src} в горло {victim}!"),
            Span::Danger,
        );
        return;
    }
    do_after(
        world,
        actor,
        eater,
        EAT_TIME_FORCE_FEED * time_mult,
        0,
        crate::construction::Job::Food(FoodJob::Feed),
    );
}

/// `ru_eat_verb` (BandaStation `ru_verbs.toml` `eat_verbs`): second person, or third with `s`.
fn ru_eat_verb(verb: &str, third: bool) -> String {
    let (you, they) = match verb {
        "bite" => ("кусаете", "кусает"),
        "chew" => ("жуёте", "жуёт"),
        "nibble" => ("покусываете", "покусывает"),
        "gnaw" => ("грызёте", "грызёт"),
        "gobble" => ("пожираете", "пожирает"),
        "chomp" => ("лопаете", "лопает"),
        _ if third => return format!("{verb}s"),
        _ => return verb.to_owned(),
    };
    if third { they } else { you }.to_owned()
}

/// The rest of a [`FoodJob`] after its `do_after`, with tg's checks at that moment.
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: FoodJob) {
    let actor = Actor {
        client: action.client,
        mob,
        item: action.item,
    };
    match job {
        FoodJob::Bite => self_bite(world, actor),
        FoodJob::Feed => {
            let (Some(food), eater) = (action.item.map(|i| food_of(world, i)), action.target)
            else {
                return;
            };
            if food_gone(world, food) || !can_consume(world, actor, eater) {
                return;
            }
            let (feeder, victim, src) = (
                name_of(world, mob),
                name_of(world, eater),
                name_of(world, food),
            );
            visible(
                world,
                mob,
                &format!("Вы заставляете {victim} съесть {src}!"),
                &format!("{feeder} заставляет {victim} съесть {src}!"),
                Span::Danger,
            );
            tell_mob(
                world,
                eater,
                Span::UserDanger,
                &format!("{feeder} заставляет вас съесть {src}!"),
            );
            take_bite(world, eater, mob, food);
        }
        FoodJob::Process(index) => finish_process(world, actor, action.target, index as usize),
        FoodJob::Hide(food) => crate::food_storage::complete_insert(world, mob, action, food),
        FoodJob::Unhide(food) => crate::food_storage::complete_remove(world, mob, action, food),
        FoodJob::FoodCart => crate::food_cart::complete(world, mob, action),
    }
}

/// tg `TryToEat` after the eater's own `do_after`: the fullness message, the bite and the next
/// bite.
fn self_bite(world: &mut World, actor: Actor) {
    let Some(food) = actor.item.map(|i| food_of(world, i)) else {
        return;
    };
    let eater = actor.mob;
    if food_gone(world, food) || !can_consume(world, actor, eater) {
        return;
    }
    let dm = world
        .get::<DmFood>(food)
        .expect("checked by food_gone")
        .clone();
    let fullness = fullness(world, eater, false) + 10.0;
    let verb = {
        let mut rng = world.resource_mut::<CombatRng>();
        let i = rng.range(0, dm.eatverbs.len().max(1) as u32 - 1) as usize;
        dm.eatverbs.get(i).cloned().unwrap_or_else(|| "bite".into())
    };
    let (you, they) = (ru_eat_verb(&verb, false), ru_eat_verb(&verb, true));
    let (user, src) = (name_of(world, eater), name_of(world, food));
    let (satiety, nutrition) = world
        .get::<Hunger>(eater)
        .map_or((0.0, 0.0), |h| (h.satiety, h.nutrition));
    let voracious = crate::quirks::has(world, eater, crate::quirks::Quirk::Voracious);
    if dm.junkiness > 0.0
        && satiety < -150.0
        && nutrition > crate::hunger::NUTRITION_LEVEL_STARVING + 50.0
        && !voracious
    {
        tell(
            world,
            actor.client,
            Span::Warning,
            "Вам сейчас не хочется есть фастфуд!",
        );
        return;
    }
    let (own, others) = if fullness > 600.0 * (1.0 + overeat_secs(world, eater) / 4000.0) {
        if voracious {
            (
                format!("Вы прожорливо проталкиваете {src} себе в горло."),
                format!("{user} прожорливо проталкивает {src} себе в горло."),
            )
        } else {
            visible(
                world,
                eater,
                &format!("Вы больше не можете протолкнуть {src} себе в горло!"),
                &format!("{user} больше не может протолкнуть {src} себе в горло!"),
                Span::Warning,
            );
            return;
        }
    } else if fullness > 500.0 && voracious {
        (format!("Вы {you} {src}."), format!("{user} {they} {src}."))
    } else if fullness > 500.0 {
        (
            format!("Вы неохотно {you} часть от {src}."),
            format!("{user} неохотно {they} часть от {src}."),
        )
    } else if fullness > 150.0 {
        (format!("Вы {you} {src}."), format!("{user} {they} {src}."))
    } else if fullness > 50.0 {
        (
            format!("Вы жадно {you} {src}."),
            format!("{user} жадно {they} {src}."),
        )
    } else {
        (
            format!("Вы жадно {you} {src}, проглатывая пищу!"),
            format!("{user} жадно {they} {src}, проглатывая пищу!"),
        )
    };
    visible(world, eater, &own, &others, Span::Notice);
    take_bite(world, eater, eater, food);
    // "If we're not force-feeding and there's an eat delay, try take another bite".
    if dm.eat_time > 0.0 && world.get_entity(food).is_ok() {
        try_to_eat(world, actor, eater);
    }
}

/// tg `TakeBite`: `bite_consumption` units into the eater's stomach, tasted; an emptied food is
/// consumed.
fn take_bite(world: &mut World, eater: Entity, feeder: Entity, food: Entity) {
    let Some(dm) = world.get::<DmFood>(food).cloned() else {
        return;
    };
    if let Some(mut hunger) = world.get_mut::<Hunger>(eater)
        && hunger.satiety > -200.0
    {
        hunger.satiety -= dm.junkiness;
    }
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let Some(mut holder) = world
        .get_mut::<Reagents>(food)
        .map(|mut r| std::mem::replace(&mut r.0, Holder::new(0.0, 0, Owner::default())))
    else {
        return;
    };
    if holder.total_volume <= 0.0 {
        world.entity_mut(food).insert(Reagents(holder));
        return;
    }
    // `if(bitecount == 0) apply_buff(eater)`: a hand-crafted dish, unbitten (`crate::buffs`).
    if world.get::<Food>(food).is_some_and(|f| f.bitecount == 0) {
        let complexity = if world.get::<Handmade>(food).is_some() {
            dm.crafting_complexity
        } else {
            0
        };
        crate::buffs::apply_food_buff(world, eater, complexity, holder.average_purity());
    }
    let part = (dm.bite_consumption / holder.total_volume).min(1.0);
    let bite: Vec<(u16, f32)> = holder
        .reagents
        .iter()
        .map(|r| (r.id, r.volume * part))
        .collect();
    let mut swallowed = false;
    // tg `expel_ingested` without a stomach.
    // shortcut: the bite is lost (no vomit decal with the reagents).
    if crate::medical::organs::lacks(world, eater, crate::medical::organs::Slot::Stomach) {
        let mut gone = Holder::new(dm.bite_consumption, 0, Owner::default());
        holder.trans_to(
            &chem,
            &mut gone,
            dm.bite_consumption,
            1.0,
            None,
            false,
            false,
        );
    } else if let Some(mut m) = world.get_mut::<MobReagents>(eater) {
        holder.trans_to(
            &chem,
            &mut m.stomach,
            dm.bite_consumption,
            1.0,
            None,
            false,
            false,
        );
        swallowed = true;
    }
    // `trans_to(eater, methods = INGEST)`: the bite exposes the eater.
    if swallowed {
        let mut exposed = Holder::new(dm.bite_consumption + 1.0, flags::NO_REACT, Owner::default());
        for &(id, volume) in &bite {
            exposed.add_reagent(
                &chem,
                id,
                volume,
                holder.chem_temp,
                None,
                None,
                false,
                false,
            );
        }
        crate::janitor::expose_methods(world, eater, &exposed, crate::janitor::INGEST);
    }
    let left = holder.total_volume;
    world.entity_mut(food).insert(Reagents(holder));
    if let Some(mut f) = world.get_mut::<Food>(food) {
        f.bitecount += 1;
    }
    // `COMSIG_FOOD_EATEN`.
    crate::botany::produce::on_eaten(world, eater, food);
    crate::food_storage::on_eaten(world, eater, feeder, food);
    crate::food_items::on_eaten(world, eater, food);
    if world.get_entity(food).is_err() {
        return;
    }
    let text = taste_message(&chem, &bite, &dm.tastes, taste_sensitivity(world, eater));
    taste(world, eater, text);
    check_liked(world, eater, food, &dm);
    if left <= 0.0 {
        on_consume(world, eater, feeder, food, &dm);
    } else {
        crate::fishing::edible::after_eat(world, feeder, food);
    }
    crate::species::moth::after_eat(world, food);
    // The eater's stomach's `after_eat`.
    crate::medical::stomach::after_eat(world, eater);
}

/// `foodtypes` bits (`code/__DEFINES/food.dm`).
pub mod foodtype {
    pub const MEAT: u32 = 1 << 0;
    pub const VEGETABLES: u32 = 1 << 1;
    pub const RAW: u32 = 1 << 2;
    pub const JUNKFOOD: u32 = 1 << 3;
    pub const GRAIN: u32 = 1 << 4;
    pub const FRUIT: u32 = 1 << 5;
    pub const DAIRY: u32 = 1 << 6;
    pub const FRIED: u32 = 1 << 7;
    pub const ALCOHOL: u32 = 1 << 8;
    pub const SUGAR: u32 = 1 << 9;
    pub const GROSS: u32 = 1 << 10;
    pub const TOXIC: u32 = 1 << 11;
    pub const CLOTH: u32 = 1 << 14;
    pub const NUTS: u32 = 1 << 15;
    pub const SEAFOOD: u32 = 1 << 16;
    pub const ORANGES: u32 = 1 << 17;
    pub const BUGS: u32 = 1 << 18;
    pub const GORE: u32 = 1 << 19;
    pub const STONE: u32 = 1 << 20;
}

/// A human tongue's tastes (`/obj/item/organ/tongue`): `JUNKFOOD | FRIED`,
/// `GROSS | RAW | CLOTH | BUGS | GORE`, `TOXIC`.
pub const LIKED_FOODTYPES: u32 = foodtype::JUNKFOOD | foodtype::FRIED;
pub const DISLIKED_FOODTYPES: u32 =
    foodtype::GROSS | foodtype::RAW | foodtype::CLOTH | foodtype::BUGS | foodtype::GORE;
pub const TOXIC_FOODTYPES: u32 = foodtype::TOXIC;

/// `liked_foodtypes`, `disliked_foodtypes`, `toxic_foodtypes` of the tongue types that change
/// them (`organs/internal/tongue/_tongue.dm`, BandaStation `species/.../*_internal.dm`), with the
/// inherited values written out.
const TONGUE_TASTES: [(&str, u32, u32, u32); 17] = {
    use foodtype::*;
    [
        (
            "/obj/item/organ/tongue/lizard",
            GORE | MEAT | SEAFOOD | NUTS | BUGS,
            GRAIN | DAIRY | CLOTH | GROSS,
            TOXIC,
        ),
        (
            "/obj/item/organ/tongue/zombie",
            GROSS | MEAT | RAW | GORE,
            0,
            TOXIC,
        ),
        (
            "/obj/item/organ/tongue/bone/plasmaman",
            VEGETABLES,
            FRUIT | CLOTH,
            TOXIC,
        ),
        (
            "/obj/item/organ/tongue/bone",
            GROSS | MEAT | RAW | GORE | DAIRY,
            0,
            TOXIC,
        ),
        ("/obj/item/organ/tongue/ethereal", 0, GROSS, 0),
        (
            "/obj/item/organ/tongue/cat",
            SEAFOOD | ORANGES | BUGS | GORE,
            GROSS | CLOTH | RAW,
            TOXIC,
        ),
        ("/obj/item/organ/tongue/jelly", MEAT | BUGS, GROSS, 0),
        (
            "/obj/item/organ/tongue/monkey",
            MEAT | FRUIT | BUGS,
            CLOTH,
            TOXIC,
        ),
        (
            "/obj/item/organ/tongue/moth",
            VEGETABLES | DAIRY | CLOTH,
            FRUIT | GROSS | BUGS | GORE,
            MEAT | RAW | SEAFOOD,
        ),
        (
            "/obj/item/organ/tongue/pod",
            VEGETABLES | FRUIT | GRAIN,
            GORE | MEAT | DAIRY | SEAFOOD | BUGS,
            TOXIC,
        ),
        ("/obj/item/organ/tongue/golem", STONE, 0, 0),
        (
            "/obj/item/organ/tongue/skrell",
            VEGETABLES | FRUIT,
            SEAFOOD,
            ALCOHOL | MEAT,
        ),
        (
            "/obj/item/organ/tongue/tajaran",
            MEAT | SEAFOOD | DAIRY,
            NUTS | GROSS | ORANGES,
            SUGAR,
        ),
        (
            "/obj/item/organ/tongue/vulpkanin",
            RAW | MEAT | SEAFOOD,
            FRUIT | NUTS | GROSS | GRAIN,
            TOXIC,
        ),
        // The rest keep the human tastes.
        (
            "/obj/item/organ/tongue",
            LIKED_FOODTYPES,
            DISLIKED_FOODTYPES,
            TOXIC_FOODTYPES,
        ),
        (
            "/obj/item/organ/tongue/robot",
            LIKED_FOODTYPES,
            DISLIKED_FOODTYPES,
            TOXIC_FOODTYPES,
        ),
        (
            "/obj/item/organ/tongue/abductor",
            LIKED_FOODTYPES,
            DISLIKED_FOODTYPES,
            TOXIC_FOODTYPES,
        ),
    ]
};

/// The `(liked, disliked, toxic)` foodtypes of a tongue of type `path` (its nearest listed
/// ancestor).
pub fn tongue_tastes(path: &str) -> (u32, u32, u32) {
    TONGUE_TASTES
        .iter()
        .filter(|(p, ..)| is_under(path, p))
        .max_by_key(|(p, ..)| p.len())
        .map_or(
            (LIKED_FOODTYPES, DISLIKED_FOODTYPES, TOXIC_FOODTYPES),
            |&(_, l, d, t)| (l, d, t),
        )
}

/// What an eater tastes food with: its tongue's foodtypes after the taste quirks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palate {
    pub liked: u32,
    pub disliked: u32,
    pub toxic: u32,
    /// `TRAIT_AGEUSIA` (or no tongue): only toxic food counts.
    pub ageusia: bool,
}

impl Palate {
    pub const HUMAN: Self = Self {
        liked: LIKED_FOODTYPES,
        disliked: DISLIKED_FOODTYPES,
        toxic: TOXIC_FOODTYPES,
        ageusia: false,
    };
}

/// `LIKED_FOOD_QUALITY_CHANGE`, `TOXIC_FOOD_QUALITY_THRESHOLD`, `FOOD_QUALITY_TOP`.
const LIKED_CHANGE: i32 = 2;
pub const TOXIC_QUALITY: i32 = -8;
const QUALITY_TOP: i32 = 7;
/// `GLOB.food_quality_description`, from `FOOD_QUALITY_NORMAL` (1).
const QUALITY_LABELS: [&str; 7] = [
    "неплохая",
    "хорошая",
    "вкусная",
    "очень вкусная",
    "фантастическая",
    "превосходная",
    "богоподобная",
];
/// `FOOD_FLAGS_IC`, lowercased for the examine line.
const FOODTYPE_NAMES: [&str; 22] = [
    "meat",
    "vegetables",
    "raw",
    "junk food",
    "grain",
    "fruit",
    "dairy",
    "fried",
    "alcohol",
    "sugar",
    "gross",
    "toxic",
    "pineapple",
    "breakfast",
    "cloth",
    "nuts",
    "seafood",
    "oranges",
    "bugs",
    "gore",
    "rocks",
    "egg",
];

/// `TRAIT_HANDMADE`: a player made it (in a kitchen machine), so its `crafting_complexity`
/// counts.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Handmade;

/// A food's `last_check_time` (game seconds) of `checkLiked`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
struct LikedChecked(f64);

/// tg `get_perceived_food_quality` for a human eater with `palate` (`None`: not a human, no
/// preferences).
pub fn perceived_quality(dm: &DmFood, handmade: bool, palate: Option<Palate>) -> i32 {
    let mut quality = if handmade {
        dm.crafting_complexity as i32
    } else {
        0
    };
    if let Some(palate) = palate {
        // Toxic food is the only category that ignores ageusia.
        if dm.foodtypes & palate.toxic != 0 {
            return TOXIC_QUALITY;
        }
        if palate.ageusia {
            return 0;
        }
        quality -= LIKED_CHANGE * (dm.foodtypes & palate.disliked).count_ones() as i32;
        quality += LIKED_CHANGE * (dm.foodtypes & palate.liked).count_ones() as i32;
    }
    quality.min(QUALITY_TOP)
}

/// tg `get_liked_foodtypes`, `get_disliked_foodtypes`, `get_toxic_foodtypes` of a carbon: the
/// tongue organ's tastes after the taste quirks (`crate::quirks`).
pub(crate) fn palate_of(world: &World, mob: Entity) -> Option<Palate> {
    use crate::medical::organs::{Slot, lacks, state};
    world.get::<crate::medical::wounds::Limbs>(mob)?;
    if lacks(world, mob, Slot::Tongue) {
        // No tongue: `/mob/living/get_toxic_foodtypes`.
        return Some(Palate {
            liked: 0,
            disliked: 0,
            toxic: TOXIC_FOODTYPES,
            ageusia: true,
        });
    }
    // A mob without modelled organs tastes with a human tongue.
    let tastes = state(world, mob, Slot::Tongue).map_or(
        (LIKED_FOODTYPES, DISLIKED_FOODTYPES, TOXIC_FOODTYPES),
        |t| tongue_tastes(&t.path),
    );
    let (liked, disliked, toxic) = crate::quirks::food_tastes(world, mob, tastes);
    Some(Palate {
        liked,
        disliked,
        toxic,
        ageusia: crate::quirks::has(world, mob, crate::quirks::Quirk::Ageusia),
    })
}

/// tg `checkLiked` (every 5 s of a food's bites): what the eater thinks of it.
fn check_liked(world: &mut World, eater: Entity, food: Entity, dm: &DmFood) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    if world
        .get::<LikedChecked>(food)
        .is_some_and(|c| c.0 + 5.0 > now)
        || world.get::<crate::medical::wounds::Limbs>(eater).is_none()
    {
        return;
    }
    world.entity_mut(food).insert(LikedChecked(now));
    // Food Allergy: `FOOD_QUALITY_DANGEROUS` -> `check_allergic_reaction`.
    if crate::quirks::food_allergy_reaction(world, eater, dm.foodtypes) {
        return;
    }
    let handmade = world.get::<Handmade>(food).is_some();
    // `check_liked` callbacks (`FOOD_LIKED`) of produce.
    let quality = if crate::botany::species::check_liked(world, eater, food)
        || crate::medical::liver::check_liked(world, eater, food)
    {
        LIKED_CHANGE
    } else if let Some(liked) = crate::food_items::check_liked(world, eater, food) {
        // `FOOD_ALLERGIC` -> `FOOD_QUALITY_DANGEROUS`, below the toxic threshold.
        if liked { LIKED_CHANGE } else { TOXIC_QUALITY }
    } else if let Some(liked) = crate::fishing::edible::check_liked(world, eater, food) {
        if liked { LIKED_CHANGE } else { TOXIC_QUALITY }
    } else {
        perceived_quality(dm, handmade, palate_of(world, eater))
    };
    // The moodlets of `checkLiked` (`crate::mood`).
    // shortcut: no disgust (`adjust_disgust`), breakfast or good food memories.
    use crate::mood::events::{DISGUSTING_FOOD, GROSS_FOOD};
    let (span, text) = if quality <= TOXIC_QUALITY {
        crate::mood::add_event(world, eater, "toxic_food", &DISGUSTING_FOOD);
        (Span::Warning, "Что это, черт побери, было?!".to_owned())
    } else if quality < 0 {
        crate::mood::add_event(world, eater, "gross_food", &GROSS_FOOD);
        (Span::Notice, "Эта пища была ужасна...".to_owned())
    } else if quality == 0 {
        return;
    } else {
        let label = QUALITY_LABELS[(quality - 1) as usize];
        // `get_average_purity(/datum/reagent/consumable) * 2`: 100% at a purity of 50% (over
        // all of the food's reagents: food holds consumables).
        let purity = world
            .get::<Reagents>(food)
            .filter(|r| r.0.total_volume > 0.0)
            .map_or(0.5, |r| r.0.average_purity());
        crate::mood::add_food_event(world, eater, quality, label, purity * 2.0);
        (Span::Notice, format!("Это {label} пища."))
    };
    tell_mob(world, eater, span, &text);
}

/// The edible's examine: its food types and how good it looks to `viewer`.
pub fn examine_lines(world: &World, food: Entity, viewer: Entity, lines: &mut Vec<(Span, String)>) {
    crate::food_items::examine_lines(world, food, viewer, lines);
    let Some(dm) = world.get::<DmFood>(food) else {
        return;
    };
    // `/datum/element/processable/OnExamine`, one line per element.
    for process in &dm.processing {
        let result = prototype_name(world, &process.result);
        let tool = tool_behaviour_name(&process.tool);
        let text = match (process.amount > 1, process.plural) {
            (true, true) => format!(
                "It can be turned into {} {result} with <b>{tool}</b>!",
                process.amount
            ),
            (true, false) => format!(
                "It can be turned into {} {result}{} with <b>{tool}</b>!",
                process.amount,
                plural_s(&result)
            ),
            (false, true) => format!("It can be turned into some {result} with <b>{tool}</b>!"),
            (false, false) => format!(
                "It can be turned into {} {result} with <b>{tool}</b>!",
                a_or_an(&result)
            ),
        };
        lines.push((Span::Notice, text));
    }
    // `FOOD_NO_EXAMINE`.
    if dm.food_flags & (1 << 2) != 0 {
        return;
    }
    if dm.foodtypes != 0 {
        let types: Vec<&str> = (0..FOODTYPE_NAMES.len())
            .filter(|i| dm.foodtypes & (1 << i) != 0)
            .map(|i| FOODTYPE_NAMES[i])
            .collect();
        lines.push((
            Span::Notice,
            format!("Состав пищи: {}.", types_list(&types)),
        ));
    }
    let handmade = world.get::<Handmade>(food).is_some();
    let quality = perceived_quality(dm, handmade, palate_of(world, viewer));
    lines.push(if quality > 0 {
        let label = QUALITY_LABELS[(quality.min(QUALITY_TOP) - 1) as usize];
        (Span::Green, format!("Это выглядит, как {label} пища."))
    } else if quality == 0 {
        (Span::Notice, "Это пища выглядит съедобно.".to_owned())
    } else if quality <= TOXIC_QUALITY {
        (Span::Warning, "Эта пища выглядит отвратительно!".to_owned())
    } else {
        (Span::Warning, "Эта пища выглядит несъедобной.".to_owned())
    });
}

/// tg `tool_behaviour_name` of the tools processable food takes.
fn tool_behaviour_name(tool: &str) -> &'static str {
    match tool {
        "knife" => "a cutting tool",
        "rolling pin" => "a rolling pin",
        "saw" => "a saw",
        _ => "something... but the gods didn't set this up right (Please report this bug)",
    }
}

/// tg `plural_s`.
fn plural_s(word: &str) -> &'static str {
    let lower = word.to_lowercase();
    if ["ss", "sh", "ch", "s", "x", "z"]
        .iter()
        .any(|end| lower.ends_with(end))
    {
        "es"
    } else {
        "s"
    }
}

/// DM `\a` before a name: `an` before a vowel.
fn a_or_an(word: &str) -> &'static str {
    if word
        .chars()
        .next()
        .is_some_and(|c| "aeiouAEIOU".contains(c))
    {
        "an"
    } else {
        "a"
    }
}

/// DM `english_list`.
fn types_list(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// tg `get_taste_sensitivity` of a carbon: its tongue's `taste_sensitivity` (lower tastes
/// fainter flavours), the default without one.
pub fn taste_sensitivity(world: &World, mob: Entity) -> f32 {
    const TONGUES: [(&str, f32); 9] = [
        ("/obj/item/organ/tongue/lizard", 10.0),
        ("/obj/item/organ/tongue/zombie", 32.0),
        ("/obj/item/organ/tongue/alien", 10.0),
        ("/obj/item/organ/tongue/robot", 25.0),
        ("/obj/item/organ/tongue/ethereal", 10.0),
        ("/obj/item/organ/tongue/fly", 25.0),
        ("/obj/item/organ/tongue/stoat", 12.0),
        // BandaStation's "can tell more tastes apart".
        ("/obj/item/organ/tongue/tajaran", 10.0),
        ("/obj/item/organ/tongue/vulpkanin", 10.0),
    ];
    crate::medical::organs::state(world, mob, crate::medical::organs::Slot::Tongue).map_or(
        TASTE_SENSITIVITY,
        |t| {
            TONGUES
                .iter()
                .find(|(root, _)| crate::obj_damage::is_under(&t.path, root))
                .map_or(TASTE_SENSITIVITY, |&(_, s)| s)
        },
    )
}

/// tg `/mob/living/check_tasting_blocks` and `send_taste_message`: at most one taste per 5 s,
/// and the same taste not again within 10 s.
fn taste(world: &mut World, mob: Entity, text: String) {
    // `check_tasting_blocks`: `TRAIT_AGEUSIA`.
    if crate::quirks::has(world, mob, crate::quirks::Quirk::Ageusia) {
        return;
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    let memory = world
        .get::<TasteMemory>(mob)
        .cloned()
        .unwrap_or(TasteMemory {
            time: f64::NEG_INFINITY,
            text: String::new(),
        });
    if memory.time + 5.0 >= now || (memory.text == text && memory.time + 10.0 >= now) {
        return;
    }
    tell_mob(world, mob, Span::Notice, &format!("Вы чувствуете {text}."));
    world
        .entity_mut(mob)
        .insert(TasteMemory { time: now, text });
}

/// tg `generate_reagents_taste_message` of `bite` (reagent, units) from a food with `tastes`
/// (what its nutriment carries as data).
pub fn taste_message(
    chem: &Chemistry,
    bite: &[(u16, f32)],
    tastes: &[ss13_mapload::Taste],
    threshold: f32,
) -> String {
    let food_total: f32 = tastes.iter().map(|t| t.weight).sum();
    let mut found: Vec<(String, f32)> = Vec::new();
    let mut total = 0.0;
    for &(id, volume) in bite {
        let def = chem.def(id);
        if def.taste_mult == 0.0 {
            continue;
        }
        let carries = is_under(&def.path, NUTRIMENT_ROOT)
            && !NO_FOOD_TASTES.iter().any(|p| is_under(&def.path, p))
            && food_total > 0.0;
        let data: Vec<(&str, f32)> = if carries {
            tastes
                .iter()
                .map(|t| (t.text.as_str(), t.weight / food_total))
                .collect()
        } else {
            vec![(def.taste_description.as_str(), 1.0)]
        };
        for (text, weight) in data {
            let strength = weight * volume * def.taste_mult;
            match found.iter_mut().find(|(t, _)| t == text) {
                Some(entry) => entry.1 += strength,
                None => found.push((text.to_owned(), strength)),
            }
            total += strength;
        }
    }
    if total <= 0.0 {
        return TEXT_NO_TASTE.to_owned();
    }
    if found.len() == 1 {
        return format!("вкус {}", found[0].0);
    }
    // `sortTim(cmp_numeric_dsc)`: stable.
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (mut strong, mut mild, mut weak) = (Vec::new(), Vec::new(), Vec::new());
    for (text, strength) in found {
        let percent = strength / total * 100.0;
        if percent < threshold {
            continue;
        } else if percent <= threshold * 2.0 {
            weak.push(text);
        } else if percent <= threshold * 4.0 {
            mild.push(text);
        } else {
            strong.push(text);
        }
    }
    let mut messages = Vec::new();
    if !strong.is_empty() {
        messages.push(format!("сильный аромат {}", english_list(&strong)));
    }
    if !mild.is_empty() {
        messages.push(format!("вкус {}", english_list(&mild)));
    }
    if !weak.is_empty() {
        messages.push(format!("нотку {}", english_list(&weak)));
    }
    english_list(&messages)
}

/// BandaStation `english_list`: "a", "a и b", "a, b и c"; empty: [`TEXT_NO_TASTE`].
fn english_list(items: &[String]) -> String {
    match items {
        [] => TEXT_NO_TASTE.to_owned(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} и {last}", rest.join(", ")),
    }
}

/// tg `On_Consume` and `/datum/element/food_trash`: the food is gone, its trash goes into the
/// hand that held it.
fn on_consume(world: &mut World, eater: Entity, feeder: Entity, food: Entity, dm: &DmFood) {
    let src = name_of(world, food);
    tell_mob(
        world,
        feeder,
        Span::Warning,
        &format!("Ничего более не осталось от {src}, о нет!"),
    );
    let holder = world.get::<CarriedBy>(food).map(|c| c.0);
    let hand = holder.and_then(|h| {
        let inventory = world.get::<Inventory>(h)?;
        inventory.hands.iter().position(|&i| i == Some(food))
    });
    let pos = crate::chem::map_pos(world, food).or_else(|| world.get::<TilePos>(eater).copied());
    // Grown trash (a banana peel) gets the plant's seed (`generate_trash`).
    let seed = world.get::<crate::botany::Seed>(food).cloned();
    crate::food_storage::release(world, food);
    world.despawn(food);
    if dm.trash_type.is_empty() {
        return;
    }
    let Some(pos) = pos else {
        return;
    };
    let Some(trash) = crate::construction::spawn_obj(world, &dm.trash_type, pos) else {
        return;
    };
    if let Some(seed) = seed.filter(|_| crate::botany::produce::is_grown(&dm.trash_type)) {
        world.entity_mut(trash).insert(seed);
    }
    if let (Some(holder), Some(hand)) = (holder, hand) {
        crate::inventory::pick_up(world, holder, trash, hand);
    }
}

/// A table or a tray on `pos` (tg `table_required`).
fn on_table(world: &World, pos: TilePos) -> bool {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .any(|&e| {
            world
                .get::<DmObj>(e)
                .is_some_and(|o| is_under(&o.path, TABLE_ROOT))
                || world
                    .get::<DmItem>(e)
                    .is_some_and(|i| TRAYS.iter().any(|t| is_under(&i.path, t)))
        })
}

/// tg `processable/try_process` of each element for the tool (`table_required` refuses with a
/// message and leaves the recipe out), then `process_recipes`: one left starts, several ask.
fn process_recipes(world: &mut World, actor: Actor, food: Entity, matching: &[usize]) {
    let Some(dm) = world.get::<DmFood>(food).cloned() else {
        return;
    };
    let placed = table_or_tray(world, food);
    let mut options = Vec::new();
    for &i in matching {
        let process = &dm.processing[i];
        if process.table_required && !placed {
            let result = prototype_name(world, &process.result);
            tell(
                world,
                actor.client,
                Span::Notice,
                format!("You cannot make {result} here! You need a table or at least a tray."),
            );
            continue;
        }
        options.push(i);
    }
    match options.as_slice() {
        [] => {}
        [only] => start_processing(world, actor, food, *only),
        _ => {
            let choices = options
                .iter()
                .map(|&i| ss13_tgui::prompt::RadialChoice {
                    name: prototype_name(world, &dm.processing[i].result),
                    icon: crate::stacks::proto_icon(world, &dm.processing[i].result),
                })
                .collect();
            let title = name_of(world, food);
            if let Some(prompt) = crate::radial::show(
                world,
                crate::radial::RadialMenu {
                    client: actor.client,
                    actor: actor.mob,
                    anchor: food,
                    title,
                    choices,
                    require_near: true,
                },
            ) {
                world.entity_mut(prompt).insert(ProcessMenu {
                    food,
                    tool: actor.item,
                    options,
                });
            }
        }
    }
}

/// On a prompt: the food it is the processing radial of, the tool and the recipe per choice.
#[derive(Component, Clone, Debug)]
struct ProcessMenu {
    food: Entity,
    tool: Option<Entity>,
    options: Vec<usize>,
}

/// `ShowProcessingGui` after `show_radial_menu`: the pick starts, while the food is in reach
/// and the tool still in the active hand.
fn process_menu_answers(
    world: &mut World,
    mut cursor: Local<MessageCursor<ss13_tgui::prompt::PromptAnswered>>,
) {
    use ss13_tgui::prompt::{PromptAnswer, PromptAnswered};
    let answers: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, mob, answer) in answers {
        let Some(menu) = world.get::<ProcessMenu>(prompt).cloned() else {
            continue;
        };
        let Some(PromptAnswer::Item(i)) = answer else {
            continue;
        };
        let Some(&index) = menu.options.get(i) else {
            continue;
        };
        let in_hand = world.get::<Inventory>(mob).and_then(Inventory::active_item);
        if world.get_entity(menu.food).is_err()
            || in_hand != menu.tool
            || !crate::radial::can_still_use(world, mob, menu.food)
        {
            continue;
        }
        let actor = Actor {
            client,
            mob,
            item: menu.tool,
        };
        start_processing(world, actor, menu.food, index);
    }
}

/// The `table_required` place: on a turf with a table or a tray, or inside a serving tray.
fn table_or_tray(world: &World, food: Entity) -> bool {
    if let Some(&pos) = world.get::<TilePos>(food) {
        return on_table(world, pos);
    }
    world
        .get::<crate::storage::StoredIn>(food)
        .and_then(|s| world.get::<DmItem>(s.0))
        .is_some_and(|i| is_under(&i.path, TRAYS[0]))
}

/// tg `StartProcessingAtom` up to `use_tool`.
fn start_processing(world: &mut World, actor: Actor, food: Entity, index: usize) {
    let Some(process) = world
        .get::<DmFood>(food)
        .and_then(|f| f.processing.get(index).cloned())
    else {
        return;
    };
    if world.get::<DoAfter>(actor.mob).is_some() {
        return;
    }
    let src = name_of(world, food);
    tell(
        world,
        actor.client,
        Span::Notice,
        format!("You start working on {src}."),
    );
    if !process.sound.is_empty()
        && let Some(pos) = crate::explosions::turf_of(world, food)
    {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, process.sound.clone(), 50.0, true),
        );
    }
    use_tool(
        world,
        actor,
        food,
        process.time,
        0,
        crate::construction::Job::Food(FoodJob::Process(index as u8)),
    );
}

fn prototype_name(world: &World, path: &str) -> String {
    world
        .get_resource::<ss13_proto::Prototypes>()
        .and_then(|p| p.get(path).cloned())
        .and_then(|p| p.get::<ss13_mapload::DmName>().map(|n| n.name.clone()))
        .unwrap_or_else(|| ss13_mapload::convert::default_name(path))
}

/// The end of `StartProcessingAtom`: `amount` results, each with its share of the food's
/// reagents (edible `created_by_processing`), and the food deleted.
fn finish_process(world: &mut World, actor: Actor, food: Entity, index: usize) {
    let Some(process) = world
        .get::<DmFood>(food)
        .and_then(|f| f.processing.get(index).cloned())
    else {
        return;
    };
    // `drop_location`: a tray's contents drop where the tray is (storage `AllowDrop` is FALSE).
    let Some(pos) = crate::explosions::turf_of(world, food) else {
        return;
    };
    if process.table_required && !table_or_tray(world, food) {
        return;
    }
    let src = name_of(world, food);
    let base_offset = world
        .get::<ss13_shared::Appearance>(food)
        .map_or([0, 0], |a| a.pixel_offset);
    let original = world.get::<Reagents>(food).map(|r| r.0.clone());
    let chem = world.get_resource::<Chem>().map(|c| c.0.clone());
    let amount = process.amount.max(1);
    let name = prototype_name(world, &process.result);
    let mut results = Vec::new();
    for _ in 0..amount {
        let Some(made) = crate::construction::spawn_obj(world, &process.result, pos) else {
            continue;
        };
        results.push(made);
        let made_holder = world
            .get::<Reagents>(made)
            .map(|r| (r.0.flags, r.0.owner.clone()));
        // A fish passes its reagents its own way (`crate::fishing::edible::used_for_processing`).
        let fish = world.get::<crate::fishing::fish::Fish>(food).is_some();
        if !fish
            && let (Some(original), Some(chem), Some((flags, owner))) =
                (&original, &chem, made_holder)
        {
            let volume = (original.maximum_volume / amount as f32).ceil();
            let mut holder = Holder::new(volume, flags, owner);
            let share = original.total_volume / amount as f32;
            original
                .clone()
                .trans_to(chem, &mut holder, share, 1.0, None, true, true);
            world.entity_mut(made).insert(Reagents(holder));
        }
    }
    world.flush();
    // `pixel_x = pixel_x` of the source, the second and later results scattered by 8 px.
    for (i, &made) in results.iter().enumerate() {
        let mut offset = base_offset;
        if i > 0
            && let Some(mut rng) = world.get_resource_mut::<CombatRng>()
        {
            offset[0] += rng.range(0, 16) as i16 - 8;
            offset[1] += rng.range(0, 16) as i16 - 8;
        }
        if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(made) {
            look.pixel_offset = offset;
        }
        // `OnCreatedFromProcessing`: `TRAIT_HANDMADE` when a player made it.
        if world.get::<crate::server::PlayerMob>(actor.mob).is_some() {
            world.entity_mut(made).insert(Handmade);
        }
    }
    crate::custom_food::on_processed(world, food, &results);
    crate::food_items::created_from_processing(world, food, &results);
    if let Some(original) = &original {
        crate::botany::species::used_for_processing(world, food, pos, original);
        crate::fishing::edible::used_for_processing(world, food, original, &results);
    }
    crate::food_storage::release(world, food);
    world.despawn(food);
    crate::construction::tile_changed(world, pos);
    let plural = if process.plural { "" } else { plural_s(&name) };
    tell(
        world,
        actor.client,
        Span::Notice,
        format!("You manage to create {amount} {name}{plural} from {src}."),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_reagents::{ChemData, ReagentDef};

    #[test]
    fn quality_follows_the_tongue() {
        let human = Some(Palate::HUMAN);
        let food = |foodtypes, crafting_complexity| DmFood {
            foodtypes,
            crafting_complexity,
            ..default()
        };
        // Raw meat: disliked once (RAW), MEAT is neutral.
        assert_eq!(perceived_quality(&food(1 | 4, 0), false, human), -2);
        // Fried junk food, handmade with complexity 3: 3 + 2 + 2.
        assert_eq!(perceived_quality(&food(8 | 128, 3), true, human), 7);
        // Not handmade: the complexity does not count.
        assert_eq!(perceived_quality(&food(8, 3), false, human), 2);
        // Capped at FOOD_QUALITY_TOP.
        assert_eq!(perceived_quality(&food(8 | 128, 5), true, human), 7);
        // Toxic beats everything, ageusia too; ageusia tastes nothing else, not even the
        // handmade complexity.
        assert_eq!(
            perceived_quality(&food(2048 | 8, 5), true, human),
            TOXIC_QUALITY
        );
        let ageusia = Some(Palate {
            ageusia: true,
            ..Palate::HUMAN
        });
        assert_eq!(
            perceived_quality(&food(2048, 0), false, ageusia),
            TOXIC_QUALITY
        );
        assert_eq!(perceived_quality(&food(8, 3), true, ageusia), 0);
        // Not a human: no preferences.
        assert_eq!(perceived_quality(&food(2048, 0), false, None), 0);
    }

    #[test]
    fn species_tongues_have_their_tastes() {
        use foodtype::*;
        // A moth's tongue: meat is toxic.
        let (_, _, toxic) = tongue_tastes("/obj/item/organ/tongue/moth");
        assert_eq!(toxic, MEAT | RAW | SEAFOOD);
        // A plasmaman's bone tongue is not the plain bone tongue.
        assert_eq!(
            tongue_tastes("/obj/item/organ/tongue/bone/plasmaman").0,
            VEGETABLES
        );
        // Lustrous ethereal inherits the ethereal tongue: nothing toxic.
        assert_eq!(
            tongue_tastes("/obj/item/organ/tongue/ethereal/lustrous").2,
            0
        );
        // BandaStation tajaran: sugar is toxic.
        assert_eq!(tongue_tastes("/obj/item/organ/tongue/tajaran").2, SUGAR);
        // Unlisted tongues taste like a human's.
        assert_eq!(
            tongue_tastes("/obj/item/organ/tongue/snail"),
            (LIKED_FOODTYPES, DISLIKED_FOODTYPES, TOXIC_FOODTYPES)
        );
        // Moth meat: toxic.
        let moth = Palate {
            liked: VEGETABLES | DAIRY | CLOTH,
            disliked: FRUIT | GROSS | BUGS | GORE,
            toxic: MEAT | RAW | SEAFOOD,
            ageusia: false,
        };
        let meat = DmFood {
            foodtypes: MEAT,
            ..default()
        };
        assert_eq!(perceived_quality(&meat, false, Some(moth)), TOXIC_QUALITY);
    }

    fn reagent(path: &str, taste: &str, mult: f32) -> ReagentDef {
        ReagentDef {
            path: path.into(),
            name: path.rsplit('/').next().unwrap().into(),
            description: String::new(),
            color: "#FFFFFF".into(),
            taste_description: taste.into(),
            taste_mult: mult,
            metabolization_rate: 0.4,
            overdose_threshold: 0.0,
            ph: 7.0,
            specific_heat: 200.0,
            chemical_flags: 0,
            purity: 1.0,
            creation_purity: 1.0,
            inverse_chem: None,
            inverse_chem_val: 0.0,
            purge_multiplier: 1.0,
            toxpwr: 0.0,
            health_required: 0.0,
            liver_tolerance_multiplier: 0.0,
            liver_damage_multiplier: 1.0,
            silent_toxin: false,
            boozepwr: 0.0,
            brute_heal: 0.0,
            nutriment_factor: 15.0,
            penetrates_skin: 4,
            default_container: String::new(),
            addiction_types: Vec::new(),
        }
    }

    #[test]
    fn tastes_follow_generate_reagents_taste_message() {
        let chem = Chemistry::new(ChemData {
            glass_styles: Vec::new(),
            reagents: vec![
                reagent("/datum/reagent/consumable/nutriment", "generic food", 4.0),
                reagent("/datum/reagent/consumable/salt", "salt", 2.0),
                reagent("/datum/reagent/consumable/nutriment/fat/oil", "oil", 0.8),
            ],
            reactions: vec![],
        });
        let bread = [ss13_mapload::Taste {
            text: "bread".into(),
            weight: 10.0,
        }];
        assert_eq!(
            taste_message(&chem, &[(0, 2.0)], &bread, 15.0),
            "вкус bread"
        );
        assert_eq!(
            taste_message(&chem, &[(0, 2.0)], &[], 15.0),
            "вкус generic food",
            "nutriment without food data tastes of itself"
        );
        // bread 8, salt 2, oil 0.08: bread strong (79%), salt weak (19.8% <= 30), oil too weak.
        assert_eq!(
            taste_message(&chem, &[(0, 2.0), (1, 1.0), (2, 0.1)], &bread, 15.0),
            "сильный аромат bread и нотку salt"
        );
        let mixed = [
            ss13_mapload::Taste {
                text: "umami".into(),
                weight: 2.0,
            },
            ss13_mapload::Taste {
                text: "dough".into(),
                weight: 2.0,
            },
            ss13_mapload::Taste {
                text: "laziness".into(),
                weight: 1.0,
            },
        ];
        // 40%, 40%, 20%: two mild ("<= 60"), one weak ("<= 30").
        assert_eq!(
            taste_message(&chem, &[(0, 1.0)], &mixed, 15.0),
            "вкус umami и dough и нотку laziness"
        );
        assert_eq!(taste_message(&chem, &[], &bread, 15.0), TEXT_NO_TASTE);
    }

    #[test]
    fn eat_verbs_are_translated_like_bandastation() {
        assert_eq!(ru_eat_verb("chomp", false), "лопаете");
        assert_eq!(ru_eat_verb("chomp", true), "лопает");
        assert_eq!(ru_eat_verb("slurp", true), "slurps");
    }
}

/// `/obj/item/food/egg`, what it cracks into and the mess it leaves.
const EGG: &str = "/obj/item/food/egg";
const RAW_EGG: &str = "/obj/item/food/rawegg";
const SPORE_SACK: &str = "/obj/item/food/spore_sack";
const RAW_SPORE_EGG: &str = "/obj/item/food/rawegg/spore";
const EGG_SMUDGE: &str = "/obj/effect/decal/cleanable/food/egg_smudge";
const CHICK: &str = "/mob/living/basic/chick";
/// `chick_throw_prob`.
const CHICK_THROW_PROB: f32 = 13.0;
const CANNED: &str = "/obj/item/food/canned";
const DONK_POCKET: &str = "/obj/item/food/donkpocket";
const OMNIZINE: &str = "/datum/reagent/medicine/omnizine";

/// `/obj/item/food/canned`: its tab is pulled back (`reagents.flags |= OPENCONTAINER`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct CanOpened;

fn item_path(world: &World, item: Entity) -> String {
    world
        .get::<DmItem>(item)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}

/// `omnizine_to_add` of a donk pocket type: 6, the flavoured ones 2, a warm one none.
fn donk_omnizine(path: &str) -> f32 {
    const FLAVOURED: [&str; 5] = ["dank", "spicy", "teriyaki", "pizza", "berry"];
    let Some(kind) = path.strip_prefix(DONK_POCKET) else {
        return 0.0;
    };
    let kind = kind.trim_start_matches('/');
    if !(kind.is_empty() || path.as_bytes().get(DONK_POCKET.len()) == Some(&b'/')) {
        return 0.0;
    }
    match kind.split('/').next().unwrap_or_default() {
        "warm" => 0.0,
        first if FLAVOURED.contains(&first) => 2.0,
        _ => 6.0,
    }
}

/// The `added_reagents` of a donk pocket's `bakeable`/`microwavable`: the warmed `made` gets
/// the omnizine of the cold `source`. A burned mess turns to bad food first
/// (`crate::food_items::cooked_result`).
pub fn warm_bonus(world: &mut World, source: Entity, made: Entity) {
    crate::food_items::cooked_result(world, made);
    let amount = donk_omnizine(&item_path(world, source));
    if amount <= 0.0 {
        return;
    }
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    if let (Some(id), Some(mut reagents)) = (chem.id(OMNIZINE), world.get_mut::<Reagents>(made)) {
        let temp = reagents.0.chem_temp;
        reagents
            .0
            .add_reagent(&chem, id, amount, temp, None, None, false, false);
    }
}

/// `/obj/item/food/canned/attack_self` -> `open_can`. True when the click opened it.
pub fn open_can(world: &mut World, client: Entity, item: Entity) -> bool {
    if !is_under(&item_path(world, item), CANNED) || world.get::<CanOpened>(item).is_some() {
        return false;
    }
    let name = name_of(world, item);
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы отгибаете язычок {name}."),
    );
    if let Some(pos) = crate::explosions::turf_of(world, item) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/items/foodcanopen.ogg", 50.0, false),
        );
    }
    world.entity_mut(item).insert(CanOpened);
    if let Some(mut reagents) = world.get_mut::<Reagents>(item) {
        reagents.0.flags |= flags::OPENCONTAINER;
    }
    if let Some(state) = world
        .get::<ss13_mapload::DmAtom>(item)
        .map(|a| format!("{}_open", a.icon_state))
    {
        crate::obj_damage::set_icon_state(world, item, &state);
    }
    true
}

/// `/obj/item/food/egg/interact_with_atom_secondary`: a right click with an egg on a griddle
/// cracks it open there. True when the click is taken.
pub fn crack_egg(
    world: &mut World,
    client: Entity,
    mob: Entity,
    egg: Entity,
    griddle: Entity,
    pixel: Option<[i8; 2]>,
) -> bool {
    // `spore_sack/interact_with_atom_secondary` cracks the same way.
    let path = item_path(world, egg);
    let raw_path = if is_under(&path, SPORE_SACK) {
        RAW_SPORE_EGG
    } else if is_under(&path, EGG) {
        RAW_EGG
    } else {
        return false;
    };
    let Some(count) = world
        .get::<crate::cooking::Griddle>(griddle)
        .map(|g| g.items.len())
    else {
        return false;
    };
    if count >= crate::cooking::GRIDDLE_MAX_ITEMS {
        tell(world, client, Span::Warning, "нет места!");
        return true;
    }
    let Some(&pos) = world.get::<TilePos>(griddle) else {
        return true;
    };
    let Some(raw) = crate::construction::spawn_obj(world, raw_path, pos) else {
        return true;
    };
    // `reagents.trans_to(broken_egg, total_volume, copy_only = TRUE)`.
    let source = world.get::<Reagents>(egg).map(|r| r.0.clone());
    let chem = world.get_resource::<Chem>().map(|c| c.0.clone());
    if let (Some(mut source), Some(chem)) = (source, chem)
        && let Some(mut target) = world.get_mut::<Reagents>(raw)
    {
        let total = source.total_volume;
        source.trans_to(&chem, &mut target.0, total, 1.0, None, false, false);
    }
    let offset = pixel.map_or([0, 0], |p| p.map(|v| i16::from(v).clamp(-16, 16)));
    crate::cooking::add_to_griddle(world, griddle, raw, offset);
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, "sound/items/sheath.ogg", 40.0, true),
    );
    let name = name_of(world, egg);
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы разбиваете {name}."),
    );
    if let Some(mut inventory) = world.get_mut::<Inventory>(mob) {
        for hand in &mut inventory.hands {
            if *hand == Some(egg) {
                *hand = None;
            }
        }
    }
    world.entity_mut(egg).despawn();
    true
}

/// `throw_impact` of an egg, thrown and not caught (the splatting foods:
/// `crate::food_items::splat`): `hit` is what it hit (`None`: it landed). True when the item is
/// gone.
pub fn thrown(world: &mut World, item: Entity, hit: Option<Entity>) -> bool {
    if crate::food_items::splat(world, item, hit) {
        return true;
    }
    if !is_under(&item_path(world, item), EGG) || world.get::<CarriedBy>(item).is_some() {
        return false;
    }
    let Some(pos) = hit
        .and_then(|h| crate::explosions::turf_of(world, h))
        .or_else(|| world.get::<TilePos>(item).copied())
    else {
        return false;
    };
    crate::construction::spawn_obj(world, EGG_SMUDGE, pos);
    if world.resource_mut::<CombatRng>().chance(CHICK_THROW_PROB) {
        spawn_impact_chick(world, item, pos);
    }
    // `reagents.expose(hit_atom, TOUCH)`: what it hit, or the floor it landed on.
    let target = hit.or_else(|| crate::construction::turf_at(world, pos));
    if let (Some(target), Some(holder)) = (target, world.get::<Reagents>(item).map(|r| r.0.clone()))
    {
        crate::janitor::expose(world, target, &holder, 1.0);
    }
    if world.get_entity(item).is_ok() {
        world.entity_mut(item).despawn();
    }
    true
}

/// `GLOB.chicks_from_eggs`: chicks hatched by thrown eggs.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct ChicksFromEggs(pub usize);

/// `spawn_impact_chick`: one chick, at 3% a jackpot of up to 4, never past `MAX_CHICKENS`
/// chicks from eggs.
fn spawn_impact_chick(world: &mut World, egg: Entity, pos: TilePos) {
    let hatched = world.get_resource_or_init::<ChicksFromEggs>().0;
    let remaining = crate::mobs::farm::MAX_CHICKENS.saturating_sub(hatched);
    if remaining < 1 {
        return;
    }
    let count = if world.resource_mut::<CombatRng>().chance(97.0) {
        1
    } else {
        remaining.min(4)
    };
    let text = if count > 1 {
        format!("{count} chicks come out of the egg! Jackpot!")
    } else {
        "A chick comes out of the cracked egg!".to_owned()
    };
    visible(world, egg, &text, &text, Span::Notice);
    for _ in 0..count {
        crate::mobs::spawn::spawn_mob(world, CHICK, pos);
    }
    world.resource_mut::<ChicksFromEggs>().0 += count;
}

const MONKEY_CUBE: &str = "/obj/item/food/monkeycube";
/// `CONFIG_GET(number/monkeycap)` default.
const MONKEY_CAP: usize = 64;

/// A monkey cube's `expanding`: it is fading out, cannot be picked up (`attempt_pickup`) and
/// is deleted half a second after it expanded (`QDEL_IN`, [`crate::traps::DeleteAt`]).
#[derive(Component, Clone, Copy, Debug)]
pub struct CubeExpanding;

/// `/obj/item/food/monkeycube/Expand` (on water, a syringe of it): dropped from its holder, the
/// cube's `spawned_mob` grows where it is (monkeys up to the station's cap of cube monkeys),
/// with the cube's faction (`SET_FACTION_AND_ALLIES_FROM`: none, or the syndicate cube's).
/// True when `cube` was one and is expanding.
pub fn expand_cube(world: &mut World, cube: Entity) -> bool {
    use crate::science::xenobio_console::ConsoleMonkey;
    let path = item_path(world, cube);
    if !is_under(&path, MONKEY_CUBE) {
        return false;
    }
    if world.get::<CubeExpanding>(cube).is_some() {
        return true;
    }
    world.entity_mut(cube).insert(CubeExpanding);
    if let Some(holder) = world.get::<CarriedBy>(cube).map(|c| c.0) {
        if let Some(mut inventory) = world.get_mut::<Inventory>(holder) {
            for hand in &mut inventory.hands {
                if *hand == Some(cube) {
                    *hand = None;
                }
            }
        }
        if let Some(&pos) = world.get::<TilePos>(holder) {
            crate::inventory::put_down(world, cube, pos);
        }
    }
    let Some(pos) = crate::explosions::turf_of(world, cube) else {
        return true;
    };
    let syndicate = is_under(&path, "/obj/item/food/monkeycube/syndicate");
    let mob = if path == MONKEY_CUBE || syndicate {
        let alive = world
            .query_filtered::<(), With<ConsoleMonkey>>()
            .iter(world)
            .count();
        if alive < MONKEY_CAP {
            let kind = if syndicate {
                "/datum/ai_controller/monkey/angry"
            } else {
                crate::mobs::ai::monkey::MONKEY
            };
            let monkey = crate::mobs::ai::monkey::spawn(world, pos, kind);
            world.entity_mut(monkey).insert(ConsoleMonkey);
            Some(monkey)
        } else {
            if let Some(spammer) = crate::forensics::server::fingerprintslast(world, cube) {
                crate::chem::tell_mob(
                    world,
                    spammer,
                    Span::Warning,
                    &format!(
                        "Bluespace harmonics prevent the creation of more than {MONKEY_CAP} monkeys on the station at one time!"
                    ),
                );
            }
            None
        }
    } else {
        cube_mob(world, &path).and_then(|mob| crate::mobs::spawn::spawn_mob(world, mob, pos))
    };
    let name = name_of(world, cube);
    match mob {
        Some(mob) => {
            let faction = if syndicate {
                vec![
                    crate::mobs::Faction::NEUTRAL.to_owned(),
                    "Syndicate".to_owned(),
                ]
            } else {
                Vec::new()
            };
            world.entity_mut(mob).insert(crate::mobs::Faction(faction));
            let text = format!("{} расширяется!", ss13_chat::capitalize(&name));
            visible(world, cube, &text, &text, Span::Notice);
            // `bananas.alpha = 0`, `Scale(0.1)`, then `animate(0.5 SECONDS, QUAD_EASING|EASE_OUT)`.
            grow_in(world, mob);
        }
        None => {
            if crate::forensics::server::fingerprintslast(world, cube).is_none() {
                let text = format!("{} не может расшириться!", ss13_chat::capitalize(&name));
                visible(world, cube, &text, &text, Span::Notice);
                world.entity_mut(cube).remove::<CubeExpanding>();
                return true;
            }
        }
    }
    use ss13_shared::animation::{
        Animation, AnimationStep, EaseCurve, EaseMode, Easing, TransformAnimation,
    };
    crate::animation::play(
        world,
        cube,
        Animation::Transform(TransformAnimation {
            steps: vec![AnimationStep {
                scale: [0.0, 0.0],
                alpha: Some(0),
                easing: Easing::with(EaseCurve::Quad, EaseMode::In),
                ..AnimationStep::rest(4.0)
            }],
            loops: 1,
        }),
    );
    let at = crate::tools::now(world) + 0.5;
    world.entity_mut(cube).insert(crate::traps::DeleteAt(at));
    true
}

/// `/obj/item/food/monkeycube/on_mail_unwrap`. True when `item` was a cube (handled).
pub(crate) fn unwrapped_in_traitor_mail(
    world: &mut World,
    mob: Entity,
    letter: &str,
    item: Entity,
) -> bool {
    if !is_under(&item_path(world, item), MONKEY_CUBE) {
        return false;
    }
    tell_mob(
        world,
        mob,
        Span::Danger,
        &format!("As you open {letter}, its contents rapidly expand!"),
    );
    expand_cube(world, item);
    true
}

/// The `spawned_mob` of a cube that is not a monkey's (the monster cube picks by weight).
fn cube_mob(world: &mut World, path: &str) -> Option<&'static str> {
    use ss13_mapload::food::{CUBE_MOBS, MONSTER_CUBE_MOBS};
    if is_under(path, "/obj/item/food/monkeycube/random") {
        let total: u32 = MONSTER_CUBE_MOBS.iter().map(|&(_, w)| w).sum();
        let mut roll = world.resource_mut::<CombatRng>().range(1, total);
        for (mob, weight) in MONSTER_CUBE_MOBS {
            if roll <= weight {
                return Some(mob);
            }
            roll -= weight;
        }
        return None;
    }
    CUBE_MOBS
        .iter()
        .find(|(cube, _)| is_under(path, cube))
        .map(|&(_, mob)| mob)
}

/// A spawned mob fading and growing in from a tenth of its size.
fn grow_in(world: &mut World, mob: Entity) {
    use ss13_shared::animation::{
        Animation, AnimationStep, EaseCurve, EaseMode, Easing, TransformAnimation,
    };
    let start = AnimationStep {
        scale: [0.1, 0.1],
        alpha: Some(0),
        ..AnimationStep::rest(0.0)
    };
    let grow = AnimationStep {
        alpha: Some(255),
        easing: Easing::with(EaseCurve::Quad, EaseMode::Out),
        ..AnimationStep::rest(5.0)
    };
    crate::animation::play(
        world,
        mob,
        Animation::Transform(TransformAnimation {
            steps: vec![start, grow],
            loops: 1,
        }),
    );
}

#[cfg(test)]
mod kitchen_tests {
    use super::*;

    #[test]
    fn cubes_hold_their_spawned_mobs() {
        let mut world = World::new();
        world.insert_resource(CombatRng(7));
        assert_eq!(
            cube_mob(&mut world, "/obj/item/food/monkeycube/bee"),
            Some("/mob/living/basic/bee")
        );
        assert_eq!(cube_mob(&mut world, MONKEY_CUBE), None);
        for _ in 0..50 {
            let mob = cube_mob(&mut world, "/obj/item/food/monkeycube/random").unwrap();
            assert!(
                ss13_mapload::food::MONSTER_CUBE_MOBS
                    .iter()
                    .any(|&(m, _)| m == mob)
            );
        }
    }

    #[test]
    fn processable_examine_words_follow_tg() {
        assert_eq!(tool_behaviour_name("knife"), "a cutting tool");
        assert_eq!(tool_behaviour_name("rolling pin"), "a rolling pin");
        assert_eq!(plural_s("bread slice"), "s");
        assert_eq!(plural_s("raw cutlet"), "s");
        assert_eq!(plural_s("tortilla dish"), "es");
        assert_eq!(a_or_an("apple slice"), "an");
        assert_eq!(a_or_an("flat dough"), "a");
    }

    #[test]
    fn donk_pockets_warm_up_with_omnizine() {
        assert_eq!(donk_omnizine("/obj/item/food/donkpocket"), 6.0);
        assert_eq!(
            donk_omnizine("/obj/item/food/donkpocket/spicy/homemade"),
            2.0
        );
        assert_eq!(donk_omnizine("/obj/item/food/donkpocket/honk"), 6.0);
        assert_eq!(donk_omnizine("/obj/item/food/donkpocket/warm/spicy"), 0.0);
        assert_eq!(donk_omnizine("/obj/item/food/donkpocketx"), 0.0);
        assert_eq!(donk_omnizine("/obj/item/food/burger"), 0.0);
    }
}
