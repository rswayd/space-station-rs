//! What single food types add to the edible component (server): the procs of tg's food files
//! (`code/modules/food_and_drinks/food/*.dm`) and `/datum/component/splat` with
//! `/datum/component/face_decal/splat`.
//!
//! - Donuts are sprinkled at a 30% chance when made (`decorate_donut`); chaos and jelly donuts
//!   get their extra filling. Popsicles shrink by one sprite per bite (4 bites); a moffin picks
//!   one of its three sprites.
//! - A thrown cream pie or ink sac splats: its smudge, the stun and blur (or blinding ink), and
//!   on a human, corgi or the AI the cream (ink) on the face (a human's moodlet) until washed
//!   off.
//! - Eggs take a crayon's colour or a clown stamp, and float in water when rotten.
//! - Pancakes stack up to 10 (eaten from the top), raw ones take blueberries or chocolate.
//! - A rod through a stick of butter, a mime's baguette held like a sword, energy cakes that
//!   cut, a death sandwich eaten the wrong way, the ghost burger's haunting and the crazy
//!   burger's smoke.
//! - Cooked and cut results take their source's name (steaks, cutlets, renamed food sliced), a
//!   burned mess turns most of its food into bad food, snowcones and plain donuts fix their
//!   reagents after crafting.
// shortcut: no memories of the splat; no disgust from the death sandwich's examine (no disgust
// system).

use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmFood, DmItem, DmMelee, DmName, IconIndex};
use ss13_reagents::is_under;
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Dir, Overlay, TilePos};
use ss13_world::SpatialIndex;

use crate::chem::{Chem, Reagents, map_pos, name_of, tell_mob, visible};
use crate::combat::CombatRng;
use crate::food::Food;
use crate::health::{DamageType, Health};
use crate::human::HumanLook;
use crate::inventory::{CarriedBy, Inventory};
use crate::sound::{PlaySound, playsound};
use crate::storage::{Stored, StoredIn, put_inside};
use crate::tools::tell;
use crate::zone::BodyZone;

const DONUT: &str = "/obj/item/food/donut";
const DONUT_PLAIN: &str = "/obj/item/food/donut/plain";
const JELLY_DONUT: &str = "/obj/item/food/donut/jelly";
const SLIME_JELLY_DONUT: &str = "/obj/item/food/donut/jelly/slimejelly";
const CHAOS_DONUT: &str = "/obj/item/food/donut/chaos";
/// `DONUT_SPRINKLE_CHANCE`.
const DONUT_SPRINKLE_CHANCE: f32 = 30.0;
const SPRINKLES: &str = "/datum/reagent/consumable/sprinkles";
const BERRYJUICE: &str = "/datum/reagent/consumable/berryjuice";
const SLIMEJELLY: &str = "/datum/reagent/toxin/slimejelly";
/// `/obj/item/food/donut/chaos/Initialize` `extra_reagent = pick(...)`.
const CHAOS_EXTRAS: [&str; 10] = [
    "/datum/reagent/consumable/nutriment",
    "/datum/reagent/consumable/capsaicin",
    "/datum/reagent/consumable/frostoil",
    "/datum/reagent/drug/krokodil",
    "/datum/reagent/toxin/plasma",
    "/datum/reagent/consumable/coco",
    "/datum/reagent/toxin/slimejelly",
    "/datum/reagent/consumable/banana",
    "/datum/reagent/consumable/berryjuice",
    "/datum/reagent/medicine/omnizine",
];
const POPSICLE: &str = "/obj/item/food/popsicle";
/// `bite_states`.
const POPSICLE_BITE_STATES: f32 = 4.0;
const MOFFIN: &str = "/obj/item/food/muffin/moffin";
const SNOWCONE: &str = "/obj/item/food/snowcones";
const ICE: &str = "/datum/reagent/consumable/ice";
const WATER: &str = "/datum/reagent/water";
const NUTRIMENT: &str = "/datum/reagent/consumable/nutriment";
const CREAM_PIE: &str = "/obj/item/food/pie/cream";
const CREAM_PIE_NOSTUN: &str = "/obj/item/food/pie/cream/nostun";
const INK_SAC: &str = "/obj/item/food/ink_sac";
const EGG: &str = "/obj/item/food/egg";
const ROTTEN_EGG: &str = "/obj/item/food/egg/rotten";
const CLOWN_STAMP: &str = "/obj/item/stamp/clown";
const REAGENT_CONTAINER: &str = "/obj/item/reagent_containers";
/// The crayon colours an egg takes (`egg/item_interaction`).
const EGG_PIGMENTS: [&str; 8] = [
    "blue", "green", "mime", "orange", "purple", "rainbow", "red", "yellow",
];
/// `pick(...)` of the clown stamp's faces.
const CLOWN_FACES: [&str; 16] = [
    "grock",
    "grimaldi",
    "rainbow",
    "chaos",
    "joker",
    "sexy",
    "standard",
    "bobble",
    "krusty",
    "bozo",
    "pennywise",
    "ronald",
    "jacobs",
    "kelly",
    "popov",
    "cluwne",
];
const PANCAKES: &str = "/obj/item/food/pancakes";
const RAW_PANCAKE: &str = "/obj/item/food/pancakes/raw";
/// `PANCAKE_MAX_STACK`.
const PANCAKE_MAX_STACK: usize = 10;
const BERRIES: &str = "/obj/item/food/grown/berries";
const CHOCOLATE_BAR: &str = "/obj/item/food/chocolatebar";
const BUTTER: &str = "/obj/item/food/butter";
const BUTTER_ON_A_STICK: &str = "/obj/item/food/butter/on_a_stick";
const RODS: &str = "/obj/item/stack/rods";
const BAGUETTE: &str = "/obj/item/food/baguette";
const COMBAT_BAGUETTE: &str = "/obj/item/food/baguette/combat";
const RAPIER_HIT: &str = "sound/items/weapons/rapierhit.ogg";
/// `/obj/item/food/baguette/combat::block_sound`.
const PARRY: &str = "sound/items/weapons/parry.ogg";
const ENERGY_CAKE: &str = "/obj/item/food/cake/birthday/energy";
const ENERGY_CAKE_SLICE: &str = "/obj/item/food/cakeslice/birthday/energy";
const BLADE_SOUND: &str = "sound/items/weapons/blade1.ogg";
const DEATH_SANDWICH: &str = "/obj/item/food/sandwich/death";
/// `correct_clothing` of the death sandwich.
const JORTS: [&str; 2] = [
    "/obj/item/clothing/under/rank/civilian/cookjorts",
    "/obj/item/clothing/under/shorts/jeanshorts",
];
/// `/datum/sprite_accessory/hair/gelled` ("Gelled Back").
const GELLED_BACK: &str = "hair_gelled";
const GHOST_BURGER: &str = "/obj/item/food/burger/ghost";
const CRAZY_BURGER: &str = "/obj/item/food/burger/crazy";
/// `SSobj` `wait`.
const PROCESS_SECS: f64 = 2.0;
const CHAIN_RATTLING: &str = "sound/misc/chain_rattling.ogg";
const ECTO_GLOB: &str = "/obj/effect/decal/cleanable/greenglow/ecto";
const SPLAT_SOUND: &str = "sound/effects/splat.ogg";
/// `SFX_HALLUCINATION_I_SEE_YOU`.
const I_SEE_YOU: [&str; 2] = [
    "sound/effects/hallucinations/i_see_you1.ogg",
    "sound/effects/hallucinations/i_see_you2.ogg",
];
const BAD_RECIPE: &str = "/obj/item/food/badrecipe";
const BAD_FOOD: &str = "/datum/reagent/toxin/bad_food";
const CONSUMABLE: &str = "/datum/reagent/consumable";
const SLAB: &str = "/obj/item/food/meat/slab";
const RAW_CUTLET: &str = "/obj/item/food/meat/rawcutlet";
const STEAK: &str = "/obj/item/food/meat/steak";
const CUTLET: &str = "/obj/item/food/meat/cutlet";
const FISHMEAT: &str = "/obj/item/food/fishmeat";
const GOLIATH_SLAB: &str = "/obj/item/food/meat/slab/goliath";
const GOLIATH_STEAK: &str = "/obj/item/food/meat/steak/goliath";
/// `slab_color` (`COLOR_RED`, no slab sets another).
const SLAB_COLOR: [u8; 4] = [0xFF, 0x00, 0x00, 0xFF];
const CORGI: &str = "/mob/living/basic/pet/dog/corgi";
/// `/datum/bodypart_overlay/simple::icon`: the cream on a carbon's head.
const BODYPART_OVERLAY_DMI: &str = "icons/mob/human/species/misc/bodypart_overlay_simple.dmi";
/// `get_normal_overlay` of a non-carbon.
const FACE_DECAL_DMI: &str = "icons/mob/effects/face_decal.dmi";

/// tg `is_decorated` after `decorate_donut`.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Sprinkled;

/// `/datum/component/face_decal/splat` on a mob: its `icon_state` and `color`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceDecal {
    pub state: &'static str,
    pub color: Option<[u8; 4]>,
}

/// A baguette held like a sword (`fake_swordplay`): what it had before.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Swordplay {
    hitsound: String,
    force: f32,
    block_chance: Option<f32>,
}

/// One pancake's sprite on the stack it lies on (`update_snack_overlays`).
#[derive(Component, Clone, Debug, PartialEq)]
struct PancakeLayer(Overlay);

/// A pancake base that holds a stack.
#[derive(Component, Clone, Copy, Debug, Default)]
struct PancakeStack;

/// A raw pancake with an additive: its `stack_name`.
#[derive(Component, Clone, Debug, PartialEq)]
struct PancakeStackName(&'static str);

/// `meat_type` of a raw cutlet: the slab it was cut from.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct MeatType(String);

/// The ghost burger (`process`) and its facing for `step(src, dir)`.
#[derive(Component, Clone, Copy, Debug)]
struct GhostBurger(Dir);

/// `/obj/item/food/burger/crazy` (`process`).
#[derive(Component, Clone, Copy, Debug)]
struct CrazyBurger;

pub struct FoodItemsPlugin;

impl Plugin for FoodItemsPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // A mime's baguette in hand.
        app.add_click_handler(ClickPhase::AttackSelf, 1087, |w, c| {
            baguette_attack_self(w, c.mob, c.target)
        });
        // Crayons, stamps and water on eggs, pancakes on pancakes, rods into butter.
        app.add_click_handler(ClickPhase::HeldOnTarget, 3297, |w, c| {
            c.held
                .is_some_and(|h| held_on_target(w, c.client, c.mob, h, c.target))
        });
        app.add_observer(initialize).add_systems(
            Update,
            (
                process_burgers,
                drop_swordplay.run_if(any_with_component::<Swordplay>),
                refresh_stacks.run_if(any_with_component::<PancakeStack>),
                late_popsicle_looks.run_if(any_with_component::<PopsicleLookPending>),
            ),
        );
    }
}

fn path_of(world: &World, e: Entity) -> String {
    world
        .get::<DmItem>(e)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}

/// `icon_state = state`, for the sprite and for whatever reads the atom's state later.
fn set_state(world: &mut World, e: Entity, state: &str) {
    crate::obj_damage::set_icon_state(world, e, state);
    if let Some(mut atom) = world.get_mut::<DmAtom>(e) {
        atom.icon_state = state.to_owned();
    }
}

/// `reagents.add_reagent(path, amount)`.
fn add_reagent(world: &mut World, e: Entity, path: &str, amount: f32) {
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let Some(id) = chem.id(path) else {
        return;
    };
    if let Some(mut reagents) = world.get_mut::<Reagents>(e) {
        let temp = reagents.0.chem_temp;
        reagents
            .0
            .add_reagent(&chem, id, amount, temp, None, None, false, false);
    }
}

fn remove_reagent(world: &mut World, e: Entity, path: &str, amount: f32) {
    let Some(id) = world.get_resource::<Chem>().and_then(|c| c.0.id(path)) else {
        return;
    };
    if let Some(mut reagents) = world.get_mut::<Reagents>(e) {
        reagents.0.remove_reagent(id, amount);
    }
}

fn rng_range(world: &mut World, low: u32, high: u32) -> u32 {
    world.resource_mut::<CombatRng>().range(low, high)
}

/// Takes `item` out of whichever hand holds it (tg `temporarilyRemoveItemFromInventory`).
fn out_of_hands(world: &mut World, item: Entity) {
    let Some(holder) = world.get::<CarriedBy>(item).map(|c| c.0) else {
        return;
    };
    if let Some(mut inventory) = world.get_mut::<Inventory>(holder) {
        for hand in &mut inventory.hands {
            if *hand == Some(item) {
                *hand = None;
            }
        }
    }
}

// --- Initialize ------------------------------------------------------------------------------

/// The types' own `Initialize` after the edible component's reagents.
fn initialize(add: On<Add<Food>>, items: Query<&DmItem>, mut commands: Commands) {
    let food = add.entity;
    let Ok(item) = items.get(food) else {
        return;
    };
    let path = item.path.clone();
    let ours = [DONUT, POPSICLE, MOFFIN, GHOST_BURGER, CRAZY_BURGER]
        .iter()
        .any(|root| is_under(&path, root));
    if !ours {
        return;
    }
    commands.queue(move |world: &mut World| {
        if world.get_entity(food).is_err() {
            return;
        }
        if is_under(&path, DONUT) {
            init_donut(world, food, &path);
        } else if is_under(&path, POPSICLE) {
            // `bite_consumption = reagents.total_volume / bite_states`.
            let volume = world
                .get::<Reagents>(food)
                .map_or(0.0, |r| r.0.total_volume);
            if let Some(mut dm) = world.get_mut::<DmFood>(food) {
                dm.bite_consumption = volume / POPSICLE_BITE_STATES;
            }
            if !popsicle_look(world, food, 0) {
                world.entity_mut(food).insert(PopsicleLookPending);
            }
        } else if is_under(&path, MOFFIN) {
            let n = rng_range(world, 1, 3);
            set_state(world, food, &format!("moffin_{n}"));
        } else if is_under(&path, GHOST_BURGER) {
            world.entity_mut(food).insert(GhostBurger(Dir::South));
        } else {
            world.entity_mut(food).insert(CrazyBurger);
        }
    });
}

/// `/obj/item/food/donut/in_box_sprite` of `donut` (a jelly donut looks like the plain one of
/// its frosting); `None` for anything else.
pub fn donut_in_box_state(world: &World, donut: Entity) -> Option<String> {
    let path = &world.get::<DmItem>(donut)?.path;
    if !is_under(path, DONUT) {
        return None;
    }
    let state = match world.get::<Sprinkled>(donut) {
        Some(_) => decorated_icon(path)?.to_owned(),
        None => world.get::<DmAtom>(donut)?.icon_state.clone(),
    };
    Some(if is_under(path, JELLY_DONUT) {
        format!("{}_inbox", state.replace("jelly", "donut"))
    } else {
        format!("{state}_inbox")
    })
}

/// `decorated_icon` of a donut type that is not born decorated (`is_decorated`).
fn decorated_icon(path: &str) -> Option<&'static str> {
    const DECORATED: [&str; 9] = [
        "chaos", "meat", "trumpet", "apple", "caramel", "blumpkin", "bungo", "matcha", "laugh",
    ];
    let last = path.rsplit('/').next()?;
    if DECORATED.contains(&last) {
        return None;
    }
    let jelly = is_under(path, JELLY_DONUT);
    let slime = is_under(path, SLIME_JELLY_DONUT);
    Some(match last {
        "choco" if jelly => "jelly_choc_sprinkles",
        "choco" => "donut_choc_sprinkles",
        "plain" | "berry" if jelly && !slime => "jelly_homer",
        _ => "donut_homer",
    })
}

/// `/obj/item/food/donut/Initialize` and the chaos and jelly donuts' extra filling.
fn init_donut(world: &mut World, food: Entity, path: &str) {
    if world
        .resource_mut::<CombatRng>()
        .chance(DONUT_SPRINKLE_CHANCE)
    {
        decorate_donut(world, food, path);
    }
    let extra = if is_under(path, CHAOS_DONUT) {
        let i = rng_range(world, 0, CHAOS_EXTRAS.len() as u32 - 1) as usize;
        Some(CHAOS_EXTRAS[i])
    } else if is_under(path, SLIME_JELLY_DONUT) {
        Some(SLIMEJELLY)
    } else if is_under(path, JELLY_DONUT) {
        Some(BERRYJUICE)
    } else {
        None
    };
    if let Some(extra) = extra {
        add_reagent(world, food, extra, 3.0);
    }
}

/// `decorate_donut`.
fn decorate_donut(world: &mut World, food: Entity, path: &str) {
    let Some(icon) = decorated_icon(path) else {
        return;
    };
    if world.get::<Sprinkled>(food).is_some() {
        return;
    }
    let name = format!("sprinkled {}", name_of(world, food));
    world.entity_mut(food).insert((Sprinkled, Name::new(name)));
    set_state(world, food, icon);
    if let Some(mut item) = world.get_mut::<DmItem>(food) {
        item.inhand_icon_state = "donut2".into();
    }
    add_reagent(world, food, SPRINKLES, 1.0);
}

/// `overlay_state` of a popsicle type.
fn popsicle_state(path: &str) -> &'static str {
    const STATES: [(&str, &str); 9] = [
        ("/obj/item/food/popsicle/creamsicle_berry", "creamsicle_m"),
        ("/obj/item/food/popsicle/jumbo", "jumbo"),
        (
            "/obj/item/food/popsicle/licorice_creamsicle",
            "licorice_creamsicle",
        ),
        ("/obj/item/food/popsicle/meatsicle", "meatsicle"),
        ("/obj/item/food/popsicle/pineapple_pop", "pineapple_pop"),
        ("/obj/item/food/popsicle/sea_salt", "sea_salt_pop"),
        ("/obj/item/food/popsicle/topsicle/banana", "topsicle_banana"),
        (
            "/obj/item/food/popsicle/topsicle/pineapple",
            "topsicle_pineapple",
        ),
        ("/obj/item/food/popsicle/topsicle", "topsicle_berry"),
    ];
    STATES
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or("creamsicle_o", |&(_, state)| state)
}

/// A popsicle spawned before its look could be drawn (a map's, ahead of the icon index and its
/// appearance).
#[derive(Component)]
struct PopsicleLookPending;

fn late_popsicle_looks(world: &mut World) {
    let pending: Vec<Entity> = world
        .query_filtered::<Entity, (With<PopsicleLookPending>, With<Appearance>)>()
        .iter(world)
        .collect();
    if !world.contains_resource::<IconIndex>() {
        return;
    }
    // One try once both are there: a state the icons lack stays undrawn, as in tg.
    for food in pending {
        popsicle_look(world, food, 0);
        world.entity_mut(food).remove::<PopsicleLookPending>();
    }
}

/// `popsicle/update_overlays`: the edible part, a smaller sprite per bite. False when it cannot
/// be drawn yet.
fn popsicle_look(world: &mut World, food: Entity, bitecount: u32) -> bool {
    let base = popsicle_state(&path_of(world, food));
    let state = if bitecount == 0 {
        base.to_owned()
    } else {
        format!("{base}_{}", bitecount.min(3))
    };
    let Some(icon) = world.get::<DmAtom>(food).map(|a| a.icon.clone()) else {
        return false;
    };
    let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(&icon, &state))
    else {
        return false;
    };
    let Some(mut look) = world.get_mut::<Appearance>(food) else {
        return false;
    };
    look.overlays = vec![Overlay::new(id)];
    true
}

/// `on_craft_completion` of the snowcones and plain donuts, after the recipe's reagents.
pub fn on_craft_completion(world: &mut World, result: Entity) {
    let path = path_of(world, result);
    if is_under(&path, SNOWCONE) {
        // "replaces the ice from the input with water", "then add 1u nutriment for free".
        remove_reagent(world, result, ICE, 15.0);
        add_reagent(world, result, WATER, 11.0);
        add_reagent(world, result, NUTRIMENT, 1.0);
    } else if is_under(&path, DONUT_PLAIN) && world.get::<Sprinkled>(result).is_some() {
        add_reagent(world, result, SPRINKLES, 1.0);
    }
}

// --- Eating ----------------------------------------------------------------------------------

/// `COMSIG_FOOD_EATEN` and the `after_eat` callbacks, after a bite.
pub fn on_eaten(world: &mut World, eater: Entity, food: Entity) {
    let path = path_of(world, food);
    if is_under(&path, POPSICLE) {
        let bitecount = world.get::<Food>(food).map_or(0, |f| f.bitecount);
        popsicle_look(world, food, bitecount);
    } else if is_under(&path, ENERGY_CAKE_SLICE) {
        // `bite_taken`.
        tell_mob(
            world,
            eater,
            Span::Danger,
            "Поедая кусок торта, вы случайно ранитесь о спрятанный в нём энергетический кинжал!",
        );
        cut(world, eater, 18.0);
    } else if is_under(&path, DEATH_SANDWICH) && !eats_death_sandwich_right(world, eater) {
        // `after_eat`.
        crate::balloon::balloon_alert(world, eater, eater, "съедено неправильно!");
        let disease =
            crate::medical::diseases::Disease::new(crate::medical::diseases::Kind::DeathSandwich);
        crate::medical::diseases::force_contract(world, eater, &disease);
    }
}

/// The energy cake's blade: brute to the head and the blade's sound.
fn cut(world: &mut World, mob: Entity, amount: f32) {
    crate::medical::hurt_limb(world, mob, BodyZone::Head, DamageType::Brute, amount);
    if let Some(pos) = map_pos(world, mob) {
        playsound(world, PlaySound::new(pos, BLADE_SOUND, 5.0, true));
    }
}

/// The energy cakes' `attack` on a mob (feeding, eating): the whole cake cuts its target, a
/// pacifist may not use either on someone else. True when the attack stops here.
pub fn before_feed(world: &mut World, mob: Entity, food: Entity, target: Entity) -> bool {
    let path = path_of(world, food);
    let cake = is_under(&path, ENERGY_CAKE);
    if !cake && !is_under(&path, ENERGY_CAKE_SLICE) {
        return false;
    }
    let pacifist = target != mob
        && world
            .get::<crate::medical::traumas::Pacifist>(mob)
            .is_some();
    if !cake {
        if pacifist {
            crate::balloon::balloon_alert(world, mob, mob, "это опасно!");
            return true;
        }
        return false;
    }
    if !pacifist {
        energy_bite(world, target);
    }
    false
}

/// `energy_bite(target_mob, user)`: the one the cake was used on is hurt.
fn energy_bite(world: &mut World, target: Entity) {
    tell_mob(
        world,
        target,
        Span::Danger,
        "Поедая торт, вы случайно ранитесь о спрятанный в нём энергетический меч!",
    );
    cut(world, target, 30.0);
}

/// The energy cake's `attack` in combat mode, after the hit (pacifists do not hit).
pub fn after_attack(world: &mut World, target: Entity, weapon: Entity) {
    if is_under(&path_of(world, weapon), ENERGY_CAKE) {
        energy_bite(world, target);
    }
}

/// `death/check_liked`: the gelled back hair and jorts.
fn eats_death_sandwich_right(world: &World, eater: Entity) -> bool {
    let gelled = world
        .get::<HumanLook>(eater)
        .is_some_and(|l| l.hair_style.as_deref() == Some(GELLED_BACK));
    let jorts = world
        .get::<Inventory>(eater)
        .and_then(|i| i.uniform)
        .and_then(|u| world.get::<DmItem>(u))
        .is_some_and(|u| JORTS.iter().any(|j| is_under(&u.path, j)));
    gelled && jorts
}

/// The `check_liked` callbacks of these types: `Some(true)` for `FOOD_LIKED`, `Some(false)` for
/// `FOOD_ALLERGIC`.
pub fn check_liked(world: &World, eater: Entity, food: Entity) -> Option<bool> {
    is_under(&path_of(world, food), DEATH_SANDWICH).then(|| eats_death_sandwich_right(world, eater))
}

/// The food a held stack of pancakes is eaten from: its top one (`pancakes/attack`).
pub fn pancake_top(world: &World, item: Entity) -> Option<Entity> {
    world.get::<PancakeStack>(item)?;
    world.get::<Stored>(item)?.items().last().copied()
}

// --- Examine ---------------------------------------------------------------------------------

/// The types' own `examine` lines.
pub fn examine_lines(world: &World, food: Entity, viewer: Entity, lines: &mut Vec<(Span, String)>) {
    let path = path_of(world, food);
    if is_under(&path, MOFFIN) {
        let cloth = crate::food::palate_of(world, viewer)
            .is_some_and(|p| p.liked & crate::food::foodtype::CLOTH != 0);
        lines.push(if cloth {
            (
                Span::NiceGreen,
                "Ох! Тут даже кусочки одежды сверху! Вкуснятина!".to_owned(),
            )
        } else {
            (
                Span::Warning,
                "Вы не совсем уверены, что там сверху...".to_owned(),
            )
        });
    } else if is_under(&path, BAGUETTE) {
        if world.get::<crate::service::MimeVow>(viewer).is_some() {
            lines.push((
                Span::Notice,
                "Этим можно орудовать как мечом, если использовать в руке.".to_owned(),
            ));
        }
    } else if is_under(&path, DEATH_SANDWICH) {
        if world.get::<HumanLook>(viewer).is_some() && !eats_death_sandwich_right(world, viewer) {
            lines.push((
                Span::Warning,
                format!(
                    "Вы представляете, как едите {}. Во рту внезапно появляется кислый привкус и \
                     ужасное чувство, что вы сделали что-то не так.",
                    name_of(world, food)
                ),
            ));
        }
    } else if path == BUTTER {
        lines.push((
            Span::Notice,
            "Будь у вас стержень, можно было бы сделать масло на палочке.".to_owned(),
        ));
    } else if is_under(&path, PANCAKES) {
        pancake_examine(world, food, &path, lines);
    }
}

fn pancake_examine(world: &World, food: Entity, path: &str, lines: &mut Vec<(Span, String)>) {
    if path == RAW_PANCAKE && world.get::<PancakeStackName>(food).is_none() {
        lines.push((
            Span::Notice,
            "Блин можно изменить, добавив черники или шоколада, пока он не дожарился.".to_owned(),
        ));
    }
    let stacked: Vec<Entity> = world
        .get::<Stored>(food)
        .filter(|_| world.get::<PancakeStack>(food).is_some())
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    if stacked.is_empty() {
        return;
    }
    let desc = match stacked.len() {
        1..=2 => "A stack of fluffy pancakes.",
        3..=6 => "A fat stack of fluffy pancakes!",
        7..=9 => "A grand tower of fluffy, delicious pancakes!",
        _ => {
            "A massive towering spire of fluffy, delicious pancakes. It looks like it could tumble over!"
        }
    };
    lines.push((Span::Plain, desc.to_owned()));
    let names: String = stacked
        .iter()
        .map(|&p| format!("{}, ", name_of(world, p)))
        .collect();
    let base = world
        .get::<DmName>(food)
        .map(|n| n.name.clone())
        .unwrap_or_default();
    lines.push((
        Span::Plain,
        format!("It contains {names}on top of a {base}."),
    ));
}

// --- Item interactions -----------------------------------------------------------------------

/// The `item_interaction` of eggs, raw pancakes, pancakes and butter with `held`. True when
/// the click is taken.
fn held_on_target(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    let path = path_of(world, target);
    if is_under(&path, EGG) {
        return egg_interaction(world, client, held, target, &path);
    }
    if path == RAW_PANCAKE && raw_pancake_additive(world, client, held, target) {
        return true;
    }
    if is_under(&path, PANCAKES) && is_under(&path_of(world, held), PANCAKES) {
        stack_pancake(world, client, held, target);
        return true;
    }
    // `if(contents.len) return pancake.item_interaction(...)`: the top one of a stack.
    if is_under(&path, PANCAKES)
        && let Some(top) = pancake_top(world, target)
    {
        return path_of(world, top) == RAW_PANCAKE
            && raw_pancake_additive(world, client, held, top);
    }
    if path == BUTTER && is_under(&path_of(world, held), RODS) {
        butter_on_a_stick(world, client, mob, held, target);
        return true;
    }
    false
}

/// `/obj/item/food/egg/item_interaction`.
fn egg_interaction(
    world: &mut World,
    client: Entity,
    held: Entity,
    egg: Entity,
    path: &str,
) -> bool {
    let (src, tool) = (name_of(world, egg), name_of(world, held));
    if let Some(pigment) = world
        .get::<crate::crayons::Crayon>(held)
        .map(|c| c.crayon_color)
    {
        if !EGG_PIGMENTS.contains(&pigment) {
            tell(
                world,
                client,
                Span::Notice,
                format!(
                    "{} отказывается принимать этот цвет!",
                    ss13_shared::capitalize(&src)
                ),
            );
            return true;
        }
        tell(
            world,
            client,
            Span::Notice,
            format!("Вы раскрашиваете {src} с помощью {tool}."),
        );
        set_state(world, egg, &format!("egg-{pigment}"));
        return true;
    }
    let held_path = path_of(world, held);
    if is_under(&held_path, CLOWN_STAMP) {
        let i = rng_range(world, 0, CLOWN_FACES.len() as u32 - 1) as usize;
        set_state(world, egg, &format!("egg-clown-{}", CLOWN_FACES[i]));
        if let Some(mut name) = world.get_mut::<DmName>(egg) {
            name.desc = "An egg that has been decorated with the grotesque, robustable likeness \
                         of a clown's face. "
                .into();
        }
        tell(
            world,
            client,
            Span::Notice,
            format!(
                "Вы штампуете {src} с помощью {tool}, создавая художественное и совсем не \
                 пугающее подобие клоунского грима."
            ),
        );
        return true;
    }
    if !is_under(&held_path, REAGENT_CONTAINER) {
        return false;
    }
    let water = world.get_resource::<Chem>().and_then(|c| c.0.id(WATER));
    let wet = world
        .get::<Reagents>(held)
        .is_some_and(|r| r.0.is_drainable() && water.is_some_and(|w| r.0.has(w).is_some()));
    if !wet {
        return false;
    }
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы проверяете, не протухло ли {src}."),
    );
    if is_under(path, ROTTEN_EGG) {
        tell(
            world,
            client,
            Span::Warning,
            format!("{} всплывает в {tool}!", ss13_shared::capitalize(&src)),
        );
    } else {
        tell(
            world,
            client,
            Span::Notice,
            format!("{} тонет в {tool}!", ss13_shared::capitalize(&src)),
        );
    }
    true
}

/// `/obj/item/food/pancakes/raw/item_interaction`: blueberries or chocolate in an unchanged
/// raw pancake. True when one went in.
fn raw_pancake_additive(world: &mut World, client: Entity, held: Entity, pancake: Entity) -> bool {
    if world.get::<PancakeStackName>(pancake).is_some() {
        return false;
    }
    let held_path = path_of(world, held);
    let (result, name, state, stack) = if is_under(&held_path, BERRIES) {
        (
            "/obj/item/food/pancakes/blueberry",
            "raw blueberry pancake",
            "rawbbpancakes_1",
            "rawbbpancakes",
        )
    } else if is_under(&held_path, CHOCOLATE_BAR) {
        (
            "/obj/item/food/pancakes/chocolatechip",
            "raw chocolate chip pancake",
            "rawccpancakes_1",
            "rawccpancakes",
        )
    } else {
        return false;
    };
    let tool = name_of(world, held);
    out_of_hands(world, held);
    world.despawn(held);
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы добавляете {tool} в {}.", name_of(world, pancake)),
    );
    world
        .entity_mut(pancake)
        .insert((Name::new(name), PancakeStackName(stack)));
    set_state(world, pancake, state);
    // `AddComponent(/datum/component/grillable, cook_result = newresult)`.
    if let Some(mut dm) = world.get_mut::<DmFood>(pancake) {
        dm.grill_result = result.into();
    }
    true
}

/// `stack_name` of a pancake: its additive's, else its sprite's (`pancakes_1` -> `pancakes`).
fn stack_name(world: &World, pancake: Entity) -> String {
    if let Some(name) = world.get::<PancakeStackName>(pancake) {
        return name.0.to_owned();
    }
    let state = world
        .get::<DmAtom>(pancake)
        .map(|a| a.icon_state.clone())
        .unwrap_or_default();
    state
        .strip_suffix("_1")
        .map_or(state.clone(), str::to_owned)
}

/// `/obj/item/food/pancakes/item_interaction` with another pancake (or stack).
fn stack_pancake(world: &mut World, client: Entity, held: Entity, base: Entity) {
    if held == base {
        return;
    }
    let count = |w: &World, e: Entity| {
        w.get::<PancakeStack>(e)
            .and(w.get::<Stored>(e))
            .map_or(0, |s| s.items().len())
    };
    let (have, adding) = (count(world, base), count(world, held));
    if have >= PANCAKE_MAX_STACK || have + adding > PANCAKE_MAX_STACK {
        let name = name_of(world, base);
        tell(
            world,
            client,
            Span::Warning,
            format!("Нельзя добавить столько блинов на {name}!"),
        );
        return;
    }
    let (what, onto) = (name_of(world, held), name_of(world, base));
    out_of_hands(world, held);
    // The held pancake, then the pancakes it carried, each on top.
    let mut moved = vec![held];
    if world.get::<PancakeStack>(held).is_some()
        && let Some(stored) = world.get::<Stored>(held)
    {
        moved.extend(stored.items().iter().copied());
    }
    world.entity_mut(held).remove::<PancakeStack>();
    if let Some(mut look) = world.get_mut::<Appearance>(held) {
        look.overlays.clear();
    }
    let icon = world
        .get::<DmAtom>(base)
        .map(|a| a.icon.clone())
        .unwrap_or_default();
    world.entity_mut(base).insert(PancakeStack);
    for (n, pancake) in moved.into_iter().enumerate() {
        // `pancake.name = initial(pancake.name)`.
        world.entity_mut(pancake).remove::<(Name, PancakeLayer)>();
        let state = format!("{}_{}", stack_name(world, pancake), rng_range(world, 1, 3));
        let height = (have + n + 1) as i16;
        let x = rng_range(world, 0, 2) as i16 - 1;
        let id = world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(&icon, &state));
        put_inside(world, pancake, base);
        if let Some(id) = id {
            let mut overlay = Overlay::new(id);
            overlay.pixel_offset = [x, 3 * height - 1];
            world.entity_mut(pancake).insert(PancakeLayer(overlay));
        }
    }
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы кладёте {what} на {onto}."),
    );
}

/// Pancake stacks whose contents changed (stacked, a top pancake eaten): the name and the
/// pancakes drawn on top.
// Cost: per tick, the stacks whose contents changed and the emptied ones.
fn refresh_stacks(world: &mut World) {
    let mut changed = world
        .query_filtered::<Entity, (With<PancakeStack>, Or<(Changed<Stored>, Without<Stored>)>)>();
    let stacks: Vec<Entity> = changed.iter(world).collect();
    for base in stacks {
        let overlays: Vec<Overlay> = world
            .get::<Stored>(base)
            .map(|s| s.items().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| world.get::<PancakeLayer>(p).map(|l| l.0.clone()))
            .collect();
        let empty = overlays.is_empty();
        if let Some(mut look) = world.get_mut::<Appearance>(base)
            && look.overlays != overlays
        {
            look.overlays = overlays;
        }
        // `update_name`.
        if empty {
            world.entity_mut(base).remove::<(PancakeStack, Name)>();
        } else {
            world
                .entity_mut(base)
                .insert(Name::new("stack of pancakes"));
        }
    }
}

/// `/obj/item/food/butter/item_interaction` with rods.
fn butter_on_a_stick(world: &mut World, client: Entity, mob: Entity, rods: Entity, butter: Entity) {
    let src = name_of(world, butter);
    if !crate::tools::use_stack(world, rods, 1) {
        tell(
            world,
            client,
            Span::Warning,
            format!("Не хватает железа, чтобы насадить {src} на палочку!"),
        );
        return;
    }
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы вставляете стержень в {src}."),
    );
    let Some(pos) = map_pos(world, butter) else {
        return;
    };
    out_of_hands(world, butter);
    world.despawn(butter);
    let Some(stick) = crate::construction::spawn_obj(world, BUTTER_ON_A_STICK, pos) else {
        return;
    };
    // `IsReachableBy(user)`.
    let near = world
        .get::<TilePos>(mob)
        .and_then(|p| p.chebyshev(pos))
        .is_some_and(|d| d <= 1);
    if near {
        crate::assemblies::server::to_hands(world, mob, stick);
    }
}

// --- The baguette ----------------------------------------------------------------------------

/// `/obj/item/food/baguette/attack_self`: a mime starts or stops holding it like a sword.
fn baguette_attack_self(world: &mut World, mob: Entity, baguette: Entity) -> bool {
    if !is_under(&path_of(world, baguette), BAGUETTE)
        || world.get::<crate::service::MimeVow>(mob).is_none()
    {
        return false;
    }
    if world.get::<Swordplay>(baguette).is_some() {
        end_swordplay(world, baguette, Some(mob));
    } else {
        begin_swordplay(world, mob, baguette);
    }
    true
}

/// `begin_swordplay` (the combat baguette: `active_force` 20, `active_block` 50).
fn begin_swordplay(world: &mut World, mob: Entity, baguette: Entity) {
    let src = name_of(world, baguette);
    let user = name_of(world, mob);
    visible(
        world,
        mob,
        &format!(
            "Вы начинаете орудовать {src} как мечом, крепко сжимая нижний конец как воображаемую \
             рукоять."
        ),
        &format!("{user} начинает орудовать {src} как мечом!"),
        Span::Notice,
    );
    let combat = is_under(&path_of(world, baguette), COMBAT_BAGUETTE);
    let Some(mut item) = world.get_mut::<DmItem>(baguette) else {
        return;
    };
    let hitsound = std::mem::replace(&mut item.hitsound, RAPIER_HIT.into());
    let force = item.force;
    if combat {
        item.force = 20.0;
    }
    let block_chance = if combat {
        let had = world.get::<DmMelee>(baguette).map(|m| m.block_chance);
        let mut melee = world.get::<DmMelee>(baguette).cloned().unwrap_or_default();
        melee.block_chance = 50.0;
        if melee.block_sound.is_empty() {
            melee.block_sound = PARRY.into();
        }
        world.entity_mut(baguette).insert(melee);
        Some(had.unwrap_or(-1.0))
    } else {
        None
    };
    world.entity_mut(baguette).insert(Swordplay {
        hitsound,
        force,
        block_chance,
    });
}

/// `end_swordplay`; `user` is told when they chose it.
fn end_swordplay(world: &mut World, baguette: Entity, user: Option<Entity>) {
    let Some(saved) = world.get::<Swordplay>(baguette).cloned() else {
        return;
    };
    world.entity_mut(baguette).remove::<Swordplay>();
    if let Some(mut item) = world.get_mut::<DmItem>(baguette) {
        item.hitsound = saved.hitsound;
        item.force = saved.force;
    }
    match saved.block_chance {
        // The baguette had no melee data before: it goes again.
        Some(had) if had < 0.0 => {
            world.entity_mut(baguette).remove::<DmMelee>();
        }
        Some(had) => {
            if let Some(mut melee) = world.get_mut::<DmMelee>(baguette) {
                melee.block_chance = had;
            }
        }
        None => {}
    }
    if let Some(mob) = user {
        let (src, name) = (name_of(world, baguette), name_of(world, mob));
        visible(
            world,
            mob,
            &format!("Вы снова держите {src} как обычно."),
            &format!("{name} больше не держит {src} как меч!"),
            Span::Notice,
        );
    }
}

/// `on_sword_dropped`, `on_sword_equipped` out of the hands: the swordplay ends.
// Cost: per tick, the baguettes held as swords.
fn drop_swordplay(world: &mut World) {
    let mut swords = world.query_filtered::<(Entity, Option<&CarriedBy>), With<Swordplay>>();
    let held: Vec<(Entity, Option<Entity>)> = swords
        .iter(world)
        .map(|(e, c)| (e, c.map(|c| c.0)))
        .collect();
    for (baguette, holder) in held {
        let in_hand = holder
            .and_then(|h| world.get::<Inventory>(h))
            .is_some_and(|i| i.hands.contains(&Some(baguette)));
        if !in_hand {
            end_swordplay(world, baguette, None);
        }
    }
}

/// `TRAIT_CUSTOM_TAP_SOUND` of a baguette held as a sword: it hits with its sound at no force.
pub fn custom_tap_sound(world: &World, item: Entity) -> bool {
    world.get::<Swordplay>(item).is_some()
}

// --- Burgers ---------------------------------------------------------------------------------

/// `ghost/process` and `crazy/process` on `SSobj`.
fn process_burgers(world: &mut World, mut next: Local<f64>) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    if now < *next {
        return;
    }
    *next = now + PROCESS_SECS;
    let mut ghosts = world.query_filtered::<(Entity, &GhostBurger, &TilePos), Without<StoredIn>>();
    let haunting: Vec<(Entity, Dir, TilePos)> =
        ghosts.iter(world).map(|(e, g, &p)| (e, g.0, p)).collect();
    for (burger, dir, pos) in haunting {
        if world.get::<CarriedBy>(burger).is_none() {
            haunt(world, burger, dir, pos);
        }
    }
    let mut crazy = world.query_filtered::<Entity, With<CrazyBurger>>();
    let crazy: Vec<Entity> = crazy.iter(world).collect();
    for burger in crazy {
        let smokes = {
            let mut rng = world.resource_mut::<CombatRng>();
            crate::medical::wounds::spt_prob(&mut rng, 2.5, PROCESS_SECS as f32)
        };
        if smokes && let Some(pos) = crate::explosions::turf_of(world, burger) {
            crate::effects::smoke::do_smoke(
                world,
                0,
                pos,
                None,
                crate::effects::smoke::SmokeKind::BadGreen,
            );
        }
    }
}

/// `ghost/process` of a burger on a turf: `rand(100)`.
fn haunt(world: &mut World, burger: Entity, dir: Dir, pos: TilePos) {
    let roll = rng_range(world, 0, 100);
    let src = ss13_shared::capitalize(&name_of(world, burger));
    match roll {
        97..=100 => {
            let text = format!("{src} гремит цепью.");
            visible(world, burger, &text, &text, Span::Notice);
            playsound(world, PlaySound::new(pos, CHAIN_RATTLING, 300.0, true));
        }
        91..=96 => {
            let line = if rng_range(world, 0, 1) == 0 {
                "OoOoOoo."
            } else {
                "OoooOOooOoo!!"
            };
            crate::atmos_machinery::machine_say(world, burger, line);
        }
        84..=90 => {
            let dir = Dir::DMI_ORDER[rng_range(world, 0, 7) as usize];
            world.entity_mut(burger).insert(GhostBurger(dir));
            step(world, burger, pos, dir);
        }
        71..=83 => step(world, burger, pos, dir),
        65..=70 => flicker_near(world, pos),
        62..=64 => {
            let file = crate::sound::pick_file(world, &I_SEE_YOU);
            playsound(world, PlaySound::new(pos, file, 50.0, true));
        }
        61 => {
            let text = format!("{src} выплёвывает сгусток эктоплазмы!");
            visible(world, burger, &text, &text, Span::Notice);
            crate::construction::spawn_obj(world, ECTO_GLOB, pos);
            playsound(world, PlaySound::new(pos, SPLAT_SOUND, 200.0, true));
        }
        _ => {}
    }
}

/// `step(src, dir)`: one tile, not into a wall or anything dense.
fn step(world: &mut World, e: Entity, pos: TilePos, dir: Dir) {
    let next = pos.step(dir);
    let index = world.resource::<SpatialIndex>();
    if !index.in_bounds(next) || !index.dense_on_tile(next).is_empty() {
        return;
    }
    world.entity_mut(e).insert(next);
    crate::construction::tile_changed(world, pos);
    crate::construction::tile_changed(world, next);
}

/// `locate(/obj/machinery/light) in view(4, src)`, then `flicker()`.
fn flicker_near(world: &mut World, pos: TilePos) {
    let mut light = None;
    'search: for dx in -4..=4 {
        for dy in -4..=4 {
            let tile = TilePos::new(pos.x + dx, pos.y + dy, pos.z);
            for &e in world.resource::<SpatialIndex>().on_tile(tile) {
                if world.get::<crate::power::LightFixture>(e).is_some() {
                    light = Some(e);
                    break 'search;
                }
            }
        }
    }
    if let Some(light) = light {
        crate::power::lighting::flicker(world, light, 10);
    }
}

// --- Splat -----------------------------------------------------------------------------------

/// `/datum/component/splat` of the cream pie and the ink sac, thrown and not caught: `hit` is
/// what it hit (`None`: it landed). True when the item is gone.
pub fn splat(world: &mut World, item: Entity, hit: Option<Entity>) -> bool {
    let path = path_of(world, item);
    let ink = is_under(&path, INK_SAC);
    if !(ink || is_under(&path, CREAM_PIE)) || world.get::<CarriedBy>(item).is_some() {
        return false;
    }
    let Some(pos) = hit
        .and_then(|h| crate::explosions::turf_of(world, h))
        .or_else(|| world.get::<TilePos>(item).copied())
    else {
        return false;
    };
    let smudge = if ink {
        "/obj/effect/decal/cleanable/food/squid_ink"
    } else {
        "/obj/effect/decal/cleanable/food/pie_smudge"
    };
    crate::construction::spawn_obj(world, smudge, pos);
    let mut can_splat_on = true;
    if let Some(victim) = hit.filter(|&h| world.get::<Health>(h).is_some()) {
        // `iscarbon`: on the head, if there is one.
        if let Some(limbs) = world.get::<crate::medical::wounds::Limbs>(victim) {
            can_splat_on = !limbs.limb(BodyZone::Head).missing;
        }
        if ink {
            blind_em(world, item, victim, pos, can_splat_on);
        } else {
            stun_and_blur(world, item, victim, pos, can_splat_on, &path);
        }
        if can_splat_on {
            add_face_decal(world, victim, ink);
        }
    }
    world.entity_mut(item).despawn();
    true
}

/// `cream/stun_and_blur`.
// shortcut: any throw stuns (tg needs `force >= move_resist * MOVE_FORCE_FORCEPUSH_RATIO`).
fn stun_and_blur(
    world: &mut World,
    pie: Entity,
    victim: Entity,
    pos: TilePos,
    can_splat_on: bool,
    path: &str,
) {
    if !is_under(path, CREAM_PIE_NOSTUN) {
        crate::status_effects::apply(world, victim, crate::status_effects::Incap::Paralyze, 2.0);
    }
    if can_splat_on {
        crate::vision::set_eye_blur_if_lower(world, victim, 2.0);
    }
    let (who, what) = (name_of(world, victim), name_of(world, pie));
    visible(
        world,
        victim,
        &format!("Вам в лицо прилетает {what}!"),
        &format!("{who} получает в лицо {what}!"),
        Span::Warning,
    );
    playsound(world, PlaySound::new(pos, "desecration", 50.0, true));
}

/// `ink_sac/blind_em`.
fn blind_em(world: &mut World, sac: Entity, victim: Entity, pos: TilePos, can_splat_on: bool) {
    if can_splat_on {
        // `adjust_temp_blindness_up_to(2.5 SECONDS, 3 SECONDS)`.
        let blind = world
            .get::<crate::vision::Vision>(victim)
            .map_or(0.0, |v| v.temp_blind);
        if blind < 3.0 {
            crate::vision::adjust_temp_blindness(world, victim, 2.5_f32.min(3.0 - blind));
        }
        if let Some(mut effects) = world.get_mut::<crate::status_effects::StatusEffects>(victim) {
            effects.adjust_confusion_up_to(2.5, 3.0);
        }
    }
    let (who, what) = (name_of(world, victim), name_of(world, sac));
    visible(
        world,
        victim,
        &format!("Вас обрызгивает чернилами {what}!"),
        &format!("{who} обрызгивает чернилами {what}!"),
        Span::Warning,
    );
    playsound(world, PlaySound::new(pos, "desecration", 50.0, true));
}

/// `hit_atom.AddComponent(/datum/component/face_decal/splat, ...)` on a splattable mob (a
/// human, a corgi), with the carbon's moodlet.
fn add_face_decal(world: &mut World, mob: Entity, ink: bool) {
    // `splat_color || source.color`: the ink's `COLOR_NEARLY_ALL_BLACK`.
    let decal = FaceDecal {
        state: "creampie",
        color: ink.then_some([0x11, 0x11, 0x11, 0xFF]),
    };
    if world.get::<HumanLook>(mob).is_some() {
        world.entity_mut(mob).insert(decal);
        crate::inventory::refresh_look(world, mob);
        let event = if ink { INKED } else { CREAMPIE };
        crate::mood::add_event(world, mob, "splat", &event);
        return;
    }
    if splattable(world, mob).is_none() {
        return;
    }
    world.entity_mut(mob).insert(decal);
    if world.get::<crate::mobs::BasicMob>(mob).is_some() {
        redraw_basic(world, mob);
    } else if let Some(overlay) = basic_face_overlay(world, mob)
        && let Some(mut look) = world.get_mut::<Appearance>(mob)
    {
        // The AI core keeps overlays it does not own (`crate::silicon::ai_core`).
        look.overlays.push(overlay);
    }
}

/// `GLOB.splattable` past humans: a corgi, the AI.
fn splattable(world: &World, mob: Entity) -> Option<&'static str> {
    if world
        .get::<crate::mobs::BasicMob>(mob)
        .is_some_and(|b| is_under(&b.def.path, CORGI))
    {
        return Some("corgi");
    }
    world.get::<crate::silicon::ai::AiCore>(mob).map(|_| "ai")
}

fn redraw_basic(world: &mut World, mob: Entity) {
    let dead = world.get::<crate::health::Stat>(mob) == Some(&crate::health::Stat::Dead);
    crate::mobs::set_look(world, mob, dead);
}

/// `face_decal/get_normal_overlay` of a non-carbon: `[icon_state]_corgi` (drawn by
/// `crate::mobs::set_look`) or `_ai`.
pub fn basic_face_overlay(world: &World, mob: Entity) -> Option<Overlay> {
    let decal = world.get::<FaceDecal>(mob)?;
    let kind = splattable(world, mob)?;
    let id = world
        .get_resource::<IconIndex>()?
        .get(FACE_DECAL_DMI, &format!("{}_{kind}", decal.state))?;
    let mut overlay = Overlay::new(id);
    overlay.color = decal.color;
    Some(overlay)
}

/// `/datum/mood_event/creampie` (`MOOD_EVENT_WHIMSY`: `crate::personality`).
const CREAMPIE: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "creampie",
    description: "Я весь в креме. На вкус как пирог.",
    mood_change: -2.0,
    timeout: 180.0,
    hidden: false,
};
/// `/datum/mood_event/inked`.
const INKED: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "inked",
    description: "На меня брызнули чернила кальмара. На вкус солёные...",
    mood_change: -3.0,
    timeout: 180.0,
    hidden: false,
};

/// The cream on a human's head (`bodypart_overlay`: `_lizard` on a snout, `_monkey` on a
/// monkey head, else `_human`), for `crate::inventory`'s look refresh. None without a head.
pub fn face_decal_overlay(
    decal: &FaceDecal,
    look: &HumanLook,
    icons: &IconIndex,
) -> Option<(f32, Overlay)> {
    use crate::species::SpeciesId;
    if look.missing & (1 << BodyZone::Head.index()) != 0 {
        return None;
    }
    let shape = match look.species {
        SpeciesId::Lizard | SpeciesId::Ashwalker | SpeciesId::Silverscale => "lizard",
        SpeciesId::Monkey => "monkey",
        _ => "human",
    };
    let id = icons.get(BODYPART_OVERLAY_DMI, &format!("{}_{shape}", decal.state))?;
    let mut overlay = Overlay::new(id);
    overlay.color = decal.color;
    Some((crate::human::layers::BODY_FRONT_LAYER, overlay))
}

/// `face_decal/clean_up` on a wash with `CLEAN_TYPE_BLOOD`. True when there was one.
pub fn clean_face_decal(world: &mut World, mob: Entity, clean_types: u32) -> bool {
    if clean_types & crate::janitor::CLEAN_TYPE_BLOOD == 0 {
        return false;
    }
    if world.get::<FaceDecal>(mob).is_none() {
        return false;
    }
    let drawn = basic_face_overlay(world, mob).map(|o| o.icon_state);
    world.entity_mut(mob).remove::<FaceDecal>();
    if world.get::<HumanLook>(mob).is_some() {
        crate::inventory::refresh_look(world, mob);
        crate::mood::clear_event(world, mob, "splat");
    } else {
        redraw_basic(world, mob);
        // `set_look` leaves a plain mob's overlays alone.
        if let (Some(id), Some(mut look)) = (drawn, world.get_mut::<Appearance>(mob)) {
            look.overlays.retain(|o| o.icon_state != id);
        }
    }
    true
}

// --- Cooked and cut results ------------------------------------------------------------------

/// `badrecipe/convert_to_bad_food` on a cooked or decomposed result: 60-80% of each consumable
/// reagent becomes bad food.
pub fn cooked_result(world: &mut World, made: Entity) {
    if !is_under(&path_of(world, made), BAD_RECIPE) {
        return;
    }
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let Some(reagents) = world.get::<Reagents>(made).map(|r| {
        r.0.reagents
            .iter()
            .filter(|r| chem.is_type(r.id, CONSUMABLE))
            .map(|r| (r.id, r.volume))
            .collect::<Vec<_>>()
    }) else {
        return;
    };
    let mut bad = 0.0;
    let mut cuts = Vec::new();
    for (id, volume) in reagents {
        let part = volume * rng_range(world, 6, 8) as f32 * 0.1;
        bad += part;
        cuts.push((id, part));
    }
    let Some(bad_id) = chem.id(BAD_FOOD) else {
        return;
    };
    if let Some(mut r) = world.get_mut::<Reagents>(made) {
        for (id, part) in cuts {
            r.0.remove_reagent(id, part);
        }
        let temp = r.0.chem_temp;
        r.0.add_reagent(&chem, bad_id, bad, temp, None, None, false, false);
    }
}

/// `goliath/burn()`: a goliath slab burnt by fire "finishes cooking" into its steak where it
/// was. True when `path` was one.
pub fn burn(world: &mut World, path: &str, at: TilePos, name: &str) -> bool {
    if !is_under(path, GOLIATH_SLAB) {
        return false;
    }
    if let Some(steak) = crate::construction::spawn_obj(world, GOLIATH_STEAK, at) {
        let text = format!("{} заканчивает готовиться!", ss13_shared::capitalize(name));
        visible(world, steak, &text, &text, Span::Notice);
    }
    true
}

/// `COMSIG_ITEM_MICROWAVE_COOKED_RESULT` of steaks and cutlets: named after their meat.
pub fn microwave_cooked(world: &mut World, source: Entity, made: Entity) {
    let path = path_of(world, made);
    let name = if is_under(&path, STEAK) {
        format!("{} steak", name_of(world, source))
    } else if is_under(&path, CUTLET) && is_under(&path_of(world, source), RAW_CUTLET) {
        let Some(meat) = world.get::<MeatType>(source).map(|m| m.0.clone()) else {
            return;
        };
        format!("{meat} cutlet")
    } else {
        return;
    };
    world.entity_mut(made).insert(Name::new(name));
}

/// `OnCreatedFromProcessing` of the results cut from `original`: a renamed food's slices are
/// "slice of" it (`edible/created_by_processing`), raw cutlets take their slab's name and
/// colour.
pub fn created_from_processing(world: &mut World, original: Entity, results: &[Entity]) {
    let src = name_of(world, original);
    let renamed = world
        .get::<Name>(original)
        .zip(world.get::<DmName>(original))
        .is_some_and(|(n, dm)| n.as_str() != dm.name);
    let slab = is_under(&path_of(world, original), SLAB);
    let coloration = slab
        .then(|| {
            let icon = world.get::<DmAtom>(*results.first()?)?.icon.clone();
            world
                .get_resource::<IconIndex>()?
                .get(&icon, "rawcutlet_coloration")
        })
        .flatten();
    for &made in results {
        let path = path_of(world, made);
        // `TRAIT_FOOD_DONT_INHERIT_NAME_FROM_PROCESSED`; a custom food named its slices itself.
        if renamed && !is_under(&path, FISHMEAT) && world.get::<Name>(made).is_none() {
            world
                .entity_mut(made)
                .insert(Name::new(format!("slice of {src}")));
        }
        if slab && is_under(&path, RAW_CUTLET) {
            world.entity_mut(made).insert((
                Name::new(format!("raw {src} cutlet")),
                MeatType(src.clone()),
            ));
            if let Some(id) = coloration
                && let Some(mut look) = world.get_mut::<Appearance>(made)
            {
                let mut overlay = Overlay::new(id);
                overlay.color = Some(SLAB_COLOR);
                look.overlays.push(overlay);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn donuts_decorate_by_type() {
        assert_eq!(
            decorated_icon("/obj/item/food/donut/plain"),
            Some("donut_homer")
        );
        assert_eq!(decorated_icon("/obj/item/food/donut/chaos"), None);
        assert_eq!(decorated_icon("/obj/item/food/donut/jelly/laugh"), None);
        assert_eq!(
            decorated_icon("/obj/item/food/donut/choco"),
            Some("donut_choc_sprinkles")
        );
        assert_eq!(
            decorated_icon("/obj/item/food/donut/jelly/slimejelly/choco"),
            Some("jelly_choc_sprinkles")
        );
        assert_eq!(
            decorated_icon("/obj/item/food/donut/jelly/plain"),
            Some("jelly_homer")
        );
        assert_eq!(
            decorated_icon("/obj/item/food/donut/jelly/slimejelly/plain"),
            Some("donut_homer")
        );
    }

    #[test]
    fn popsicles_use_their_overlay_state() {
        assert_eq!(popsicle_state("/obj/item/food/popsicle"), "creamsicle_o");
        assert_eq!(
            popsicle_state("/obj/item/food/popsicle/creamsicle_orange"),
            "creamsicle_o"
        );
        assert_eq!(
            popsicle_state("/obj/item/food/popsicle/topsicle/banana"),
            "topsicle_banana"
        );
        assert_eq!(
            popsicle_state("/obj/item/food/popsicle/topsicle"),
            "topsicle_berry"
        );
    }
}
