//! What single plant species do (tg `code/modules/hydroponics/grown/*.dm` procs of their
//! produce and seeds).
//!
//! - Squeezed in hand ([`attack_self`]): koibeans, butterbeans and meatwheat become imitation
//!   carp meat, butter and meat at the seed's purity; a snapcorn cob gives
//!   `max(round(potency / 8), 1)` snap pops, then is a bare cob; a wormy apple's worm is pulled
//!   out (5 s); kudzu seeds are thrown on the floor (5 s) and start a space vine with the
//!   seed's vine mutations, potency and production.
//! - Tools on produce ([`item_interaction`]): anything sharp carves a pumpkin into a lantern
//!   head, cuts a potato into wedges, sharpens a carrot, parsnip or cahn'root into a shiv or
//!   (by potency) its blade, fashions a corn cob into a pipe; a spoon hollows a melon into
//!   `1 + round(potency / 25)` pulps and a helmet (or by potency a chestplate, fireproof when the
//!   seed is); a dried leaf on a log makes a torch; paper on a mushroom takes a spore print.
//! - Apples harvested from a tray with pests (`pestlevel`% each, 80% in worm soil) hold a
//!   worm: examining one finds the hole.
//! - A bungo pit holds `potency * 0.1` bungotoxin and `potency * 0.04` nutriment; a sliced
//!   onion leaves a puff of its reagents as smoke ([`used_for_processing`]); a chaplain loves
//!   holymelons ([`check_liked`]).
//! - Seedling seeds harvest into a seedling mob befriending the harvester ([`harvest_mob`]).
// shortcut: no apple throw effects (`TRAIT_MEDICAL_METABOLISM`/`TRAIT_SCIENTIST_LIVER` livers do
// not exist: medical group), no gravity insight on z-falls.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::{DmFood, DmItem, DmName, DmWounding, IconIndex, Taste};
use ss13_reagents::{Holder, is_under};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, TilePos};
use ss13_world::SpatialIndex;

use super::seeds::{Dice, Seed, dm_round};
use super::{Botany, BotanyJob};
use crate::chem::{Chem, Reagents, map_pos, name_of, tell_mob, visible};
use crate::click::ExamineClick;
use crate::combat::CombatRng;
use crate::construction::{Job, spawn_obj};
use crate::inventory::CarriedBy;
use crate::tools::{Actor, DoAfter, do_after, tell};

const KOIBEANS: &str = "/obj/item/food/grown/koibeans";
const BUTTERBEANS: &str = "/obj/item/food/grown/butterbeans";
const MEATWHEAT: &str = "/obj/item/food/grown/meatwheat";
const SNAPCORN: &str = "/obj/item/grown/snapcorn";
const SNAP_POP: &str = "/obj/item/toy/snappop";
const SNAP_COB: &str = "/obj/item/grown/corncob/snap";
const CORNCOB: &str = "/obj/item/grown/corncob";
const COB_PIPE: &str = "/obj/item/cigarette/pipe/cobpipe";
const PUMPKIN: &str = "/obj/item/food/grown/pumpkin";
const BLUMPKIN: &str = "/obj/item/food/grown/pumpkin/blumpkin";
const PUMPKIN_HEAD: &str = "/obj/item/clothing/head/utility/hardhat/pumpkinhead";
const BLUMPKIN_HEAD: &str = "/obj/item/clothing/head/utility/hardhat/pumpkinhead/blumpkin";
const POTATO: &str = "/obj/item/food/grown/potato";
const WEDGES: &str = "/obj/item/food/grown/potato/wedges";
const APPLE: &str = "/obj/item/food/grown/apple";
const WORM: &str = "/obj/item/food/bait/worm";
const BUNGO_PIT: &str = "/obj/item/food/grown/bungopit";
const BUNGOTOXIN: &str = "/datum/reagent/toxin/bungotoxin";
const NUTRIMENT: &str = "/datum/reagent/consumable/nutriment";
const ONION: &str = "/obj/item/food/grown/onion";
const HOLYMELON: &str = "/obj/item/food/grown/melonlike/holymelon";
const SPOON: &str = "/obj/item/kitchen/spoon";
const PAPER: &str = "/obj/item/paper";
const LOG: &str = "/obj/item/grown/log";
const TORCH: &str = "/obj/item/flashlight/flare/torch";
const KUDZU: &str = "/obj/item/seeds/kudzu";
const SEEDLING: &str = "/mob/living/basic/seedling";
const FUNGAL: &str = "/datum/plant_gene/trait/plant_type/fungal_metabolism";
const FIRE_RESISTANCE: &str = "/datum/plant_gene/trait/fire_resistance";
const SEEDS_DMI: &str = "icons/obj/service/hydroponics/seeds.dmi";
const BLOB_ATTACK_SOUND: &str = "sound/effects/blob/blobattack.ogg";
const PAPER_FLIP_SOUND: &str = "sound/items/paper_flip.ogg";
/// `WORM_HABITAT` tray flag.
const WORM_HABITAT: u32 = 1 << 5;
/// `GROSS | MEAT | BUGS` foodtypes a worm adds.
const WORMY: u32 =
    crate::food::foodtype::GROSS | crate::food::foodtype::MEAT | crate::food::foodtype::BUGS;
/// `/datum/mood_event/holy_consumption`.
const HOLY_CONSUMPTION: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "holy_consumption",
    description: "Воистину, эта еда была Божественна!",
    mood_change: 1.0,
    timeout: 180.0,
    hidden: false,
};
/// `do_after(user, 5 SECONDS)` of pulling a worm and of throwing kudzu seeds, deciseconds.
const FIVE_SECONDS: f32 = 50.0;

/// The squeezed plants: (type, result, others see, the squeezer sees).
const CRUSHED: [(&str, &str, &str, &str); 3] = [
    (
        KOIBEANS,
        "/obj/item/food/fishmeat/carp/imitation",
        "crushes {src} into a slab of carplike meat.",
        "You crush {src} into something that resembles a slab of carplike meat.",
    ),
    (
        BUTTERBEANS,
        "/obj/item/food/butterslice",
        "crushes {src} into a pat of butter.",
        "You crush {src} into something that resembles butter.",
    ),
    (
        MEATWHEAT,
        "/obj/item/food/meat/slab/meatwheat",
        "crushes {src} into meat.",
        "You crush {src} into something that resembles meat.",
    ),
];

/// `carrotlike`: (type, `shiv_type`, `blade_type`, `blade_string`, `potency_minimum`).
const CARROTS: [(&str, &str, &str, &str, f32); 3] = [
    (
        "/obj/item/food/grown/carrotlike/carrot",
        "/obj/item/knife/shiv/carrot",
        "/obj/item/claymore/carrot",
        "sword",
        50.0,
    ),
    (
        "/obj/item/food/grown/carrotlike/parsnip",
        "/obj/item/knife/shiv/parsnip",
        "/obj/item/melee/parsnip_sabre",
        "sabre",
        50.0,
    ),
    (
        "/obj/item/food/grown/carrotlike/cahnroot",
        "/obj/item/knife/shiv/root",
        "/obj/item/knife/combat/root",
        "dagger",
        25.0,
    ),
];

/// `melonlike`: (type, `pulp_type`, `chestplate_type`, `fire_resistant_chestplate_type`,
/// `helmet_type`, `fire_resistant_helmet_type`).
const MELONS: [(&str, &str, &str, &str, &str, &str); 3] = [
    (
        "/obj/item/food/grown/melonlike/watermelon",
        "/obj/item/food/watermelonmush",
        "/obj/item/clothing/suit/armor/durability/watermelon",
        "/obj/item/clothing/suit/armor/durability/watermelon/fire_resist",
        "/obj/item/clothing/head/helmet/durability/watermelon",
        "/obj/item/clothing/head/helmet/durability/watermelon/fire_resist",
    ),
    (
        HOLYMELON,
        "/obj/item/food/holymelonmush",
        "/obj/item/clothing/suit/armor/durability/holymelon",
        "/obj/item/clothing/suit/armor/durability/holymelon/fire_resist",
        "/obj/item/clothing/head/helmet/durability/holymelon",
        "/obj/item/clothing/head/helmet/durability/holymelon/fire_resist",
    ),
    (
        "/obj/item/food/grown/melonlike/barrelmelon",
        "/obj/item/food/barrelmelonmush",
        "/obj/item/clothing/suit/armor/durability/barrelmelon",
        "/obj/item/clothing/suit/armor/durability/barrelmelon/fire_resist",
        "/obj/item/clothing/head/helmet/durability/barrelmelon",
        "/obj/item/clothing/head/helmet/durability/barrelmelon/fire_resist",
    ),
];

/// `/obj/item/grown/log` `accepted`: dried leaves that make a torch.
const TORCH_LEAVES: [&str; 6] = [
    "/obj/item/food/grown/tobacco",
    "/obj/item/food/grown/tea",
    "/obj/item/food/grown/ash_flora/mushroom_leaf",
    "/obj/item/food/grown/ambrosia/vulgaris",
    "/obj/item/food/grown/ambrosia/deus",
    "/obj/item/food/grown/wheat",
];
/// Logs whose `CheckAccepted` refuses leaves.
const NO_TORCH_LOGS: [&str; 2] = ["/obj/item/grown/log/steel", "/obj/item/grown/log/bamboo"];

/// `/obj/item/grown/snapcorn` `snap_pops`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SnapPops(pub u32);

/// `/obj/item/food/grown/apple` `appleworm`, and `found_worm`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct AppleWorm {
    pub found: bool,
}

pub(super) fn build(app: &mut App) {
    app.add_observer(on_new_seed)
        .add_systems(Update, examine_apples);
}

fn path_of(world: &World, e: Entity) -> String {
    world
        .get::<DmItem>(e)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}

fn roll<T>(world: &mut World, f: impl FnOnce(&mut CombatRng) -> T) -> T {
    f(&mut world.resource_mut::<CombatRng>())
}

/// `snapcorn/add_juice`: `max(round(potency / 8), 1)`.
pub fn snap_pops(potency: f32) -> u32 {
    dm_round(potency / 8.0).max(1.0) as u32
}

/// `melonlike/item_interaction`: `1 + round(potency / 25)` pulps.
pub fn pulp_count(potency: f32) -> u32 {
    1 + dm_round(potency / 25.0).max(0.0) as u32
}

/// The chance (percent) of the better armour or blade: `max(0, potency - minimum) / 50`.
pub fn upgrade_chance(potency: f32, minimum: f32) -> f32 {
    (potency - minimum).max(0.0) / 50.0
}

/// `Initialize` of the grown items whose seed sets more than its genes: the snapcorn's pops,
/// the bungo pit's poison (after `prepare_result`, on every seed put on it).
fn on_new_seed(
    insert: On<Insert<Seed>>,
    mut items: Query<(&DmItem, &Seed, Option<&mut Reagents>)>,
    chem: Option<Res<Chem>>,
    mut commands: Commands,
) {
    let Ok((item, seed, reagents)) = items.get_mut(insert.entity) else {
        return;
    };
    if is_under(&item.path, SNAPCORN) {
        commands
            .entity(insert.entity)
            .insert(SnapPops(snap_pops(seed.potency)));
    } else if is_under(&item.path, BUNGO_PIT)
        && let (Some(mut reagents), Some(chem)) = (reagents, chem)
    {
        let holder: &mut Holder = &mut reagents.0;
        holder.clear();
        let list: Vec<(u16, f32)> = [
            (BUNGOTOXIN, seed.potency * 0.10),
            (NUTRIMENT, seed.potency * 0.04),
        ]
        .into_iter()
        .filter_map(|(p, a)| chem.0.id(p).map(|id| (id, a)))
        .collect();
        holder.add_reagent_list(&chem.0, &list, None, false);
    }
}

/// `attack_self` of the species that do something in hand. True when it was one.
pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    let path = path_of(world, item);
    if let Some(&(_, result, others, own)) = CRUSHED.iter().find(|c| is_under(&path, c.0)) {
        crush(world, mob, item, result, others, own);
        return true;
    }
    if is_under(&path, SNAPCORN) {
        pick_snap_pop(world, client, mob, item);
        return true;
    }
    let actor = Actor {
        client,
        mob,
        item: Some(item),
    };
    if is_under(&path, APPLE) {
        if world.get::<AppleWorm>(item).is_none() {
            return false;
        }
        crate::balloon::balloon_alert(world, mob, mob, "pulling out worm...");
        do_after(
            world,
            actor,
            mob,
            FIVE_SECONDS,
            0,
            Job::Botany(BotanyJob::PullWorm),
        );
        return true;
    }
    if is_under(&path, KUDZU) && world.get::<Seed>(item).is_some() {
        let user = name_of(world, mob);
        let text = format!("{user} begins throwing seeds on the ground...");
        visible(world, mob, &text, &text, Span::Danger);
        do_after(
            world,
            actor,
            mob,
            FIVE_SECONDS,
            0,
            Job::Botany(BotanyJob::PlantKudzu),
        );
        return true;
    }
    false
}

fn crush(world: &mut World, mob: Entity, item: Entity, result: &str, others: &str, own: &str) {
    let src = name_of(world, item);
    let user = name_of(world, mob);
    visible(
        world,
        mob,
        &own.replace("{src}", &src),
        &format!("{user} {}", others.replace("{src}", &src)),
        Span::Notice,
    );
    let Some(pos) = map_pos(world, mob) else {
        return;
    };
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, BLOB_ATTACK_SOUND, 50.0, true),
    );
    let purity = world
        .get::<Seed>(item)
        .cloned()
        .map(|s| roll(world, |d| s.reagent_purity(d)));
    world.despawn(item);
    let Some(made) = spawn_obj(world, result, pos) else {
        return;
    };
    world.flush();
    // `set_all_reagents_purity(seed.get_reagent_purity())`.
    if let (Some(purity), Some(mut reagents)) = (purity, world.get_mut::<Reagents>(made)) {
        for r in &mut reagents.0.reagents {
            r.purity = purity;
        }
    }
    crate::skillchips::give_to_hands(world, mob, made);
}

/// `snapcorn/attack_self`: a snap pop into the hands; the last leaves the bare cob.
fn pick_snap_pop(world: &mut World, client: Entity, mob: Entity, item: Entity) {
    tell(
        world,
        client,
        Span::Notice,
        "You pick a snap pop from the cob.",
    );
    let Some(pos) = map_pos(world, mob) else {
        return;
    };
    if let Some(pop) = spawn_obj(world, SNAP_POP, pos)
        && world.get::<crate::inventory::Inventory>(mob).is_some()
    {
        world.flush();
        crate::skillchips::give_to_hands(world, mob, pop);
    }
    let left = world
        .get::<SnapPops>(item)
        .map_or(1, |p| p.0)
        .saturating_sub(1);
    if left == 0 {
        world.despawn(item);
        spawn_obj(world, SNAP_COB, pos);
    } else {
        world.entity_mut(item).insert(SnapPops(left));
    }
}

/// The end of a species' timed action: the item is still in the user's hands.
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: BotanyJob) {
    let Some(item) = action.item else {
        return;
    };
    if world.get_entity(item).is_err() || world.get::<CarriedBy>(item).map(|c| c.0) != Some(mob) {
        return;
    }
    match job {
        BotanyJob::PullWorm => pull_worm(world, mob, item),
        BotanyJob::PlantKudzu => plant_kudzu(world, action.client, mob, item),
        _ => {}
    }
}

/// `apple/attack_self` after the `do_after`: the worm out, the apple clean again.
fn pull_worm(world: &mut World, mob: Entity, apple: Entity) {
    if world.get::<AppleWorm>(apple).is_none() {
        return;
    }
    if let Some(pos) = map_pos(world, mob) {
        spawn_obj(world, WORM, pos);
    }
    world.entity_mut(apple).remove::<AppleWorm>();
    let i = roll(world, |d| d.pick(4));
    let who = ["serpent", "worm", "extra protein", "friendly neighbor"][i];
    if let Some(mut name) = world.get_mut::<DmName>(apple) {
        name.desc = format!("It's a little piece of Eden. The {who} is gone.");
    }
    if let Some(mut food) = world.get_mut::<DmFood>(apple) {
        food.tastes = vec![Taste {
            text: "apple".into(),
            weight: 1.0,
        }];
        food.foodtypes &= !WORMY;
    }
}

/// `seeds/apple/harvest` of one apple: a worm with `pestlevel`% chance (80% in worm soil).
pub fn on_harvested(world: &mut World, product: Entity, pestlevel: f32, tray_flags: u32) {
    if !is_under(&path_of(world, product), APPLE) {
        return;
    }
    let chance = if tray_flags & WORM_HABITAT != 0 {
        80.0
    } else {
        pestlevel
    };
    if !roll(world, |d| d.prob(chance)) {
        return;
    }
    world.entity_mut(product).insert(AppleWorm::default());
    if let Some(mut food) = world.get_mut::<DmFood>(product) {
        food.tastes = vec![
            Taste {
                text: "apple".into(),
                weight: 1.0,
            },
            Taste {
                text: "worms".into(),
                weight: 2.0,
            },
        ];
        food.foodtypes |= WORMY;
    }
}

/// `apple/examine`: a living examiner finds the hole once.
fn examine_apples(world: &mut World, mut cursor: Local<MessageCursor<ExamineClick>>) {
    let clicks: Vec<ExamineClick> = cursor
        .read(world.resource::<Messages<ExamineClick>>())
        .copied()
        .collect();
    for click in clicks {
        if world.get::<AppleWorm>(click.target).is_none_or(|w| w.found)
            || world.get::<crate::ghost::Ghost>(click.examiner).is_some()
        {
            continue;
        }
        let name = name_of(world, click.target);
        crate::balloon::balloon_alert(
            world,
            click.examiner,
            click.target,
            &format!("there is a hole in this {name}!"),
        );
        world
            .entity_mut(click.target)
            .insert(AppleWorm { found: true });
        if let Some(mut dm) = world.get_mut::<DmName>(click.target) {
            dm.desc = "It's a little piece of Eden. Serpent not included, contains a worm as a replacement.".into();
        }
    }
}

/// `kudzu/plant(user)`: a space vine on the user's tile.
fn plant_kudzu(world: &mut World, client: Entity, mob: Entity, seeds: Entity) {
    let Some(seed) = world.get::<Seed>(seeds).cloned() else {
        return;
    };
    let name = name_of(world, seeds);
    // `isturf(user.loc)`: not inside a closet.
    let pos = world
        .get::<TilePos>(mob)
        .copied()
        .filter(|_| world.get::<crate::closets::InCloset>(mob).is_none());
    let Some(pos) = pos else {
        tell(
            world,
            client,
            Span::Warning,
            format!("You need more space to plant {name}."),
        );
        return;
    };
    if crate::construction::is_space(world, pos) {
        return;
    }
    use crate::events::space_vines::{Mutations, Vine, spawn_controller};
    let vined = world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .any(|&e| world.get::<Vine>(e).is_some());
    if vined {
        tell(
            world,
            client,
            Span::Warning,
            format!("There is too much kudzu here to plant {name}."),
        );
        return;
    }
    tell(world, client, Span::Notice, format!("You plant {name}."));
    info!(
        "botany: kudzu planted by {} at {pos:?}",
        name_of(world, mob)
    );
    let mutations: Vec<_> = Mutations(seed.vine_mutations).iter().collect();
    spawn_controller(
        world,
        pos,
        &mutations,
        Some(f64::from(seed.potency)),
        Some(f64::from(seed.production)),
        false,
    );
    world.despawn(seeds);
    tell(
        world,
        client,
        Span::Notice,
        "You plant the kudzu. You monster.",
    );
}

/// `item_interaction` of produce with a tool (`held` on `target`). True when it was one.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    let path = path_of(world, target);
    if path.is_empty() || !super::produce::is_grown(&path) {
        return false;
    }
    let held_path = path_of(world, held);
    let sharp = world
        .get::<DmWounding>(held)
        .is_some_and(|w| w.sharpness != 0);
    let Some(pos) = map_pos(world, mob) else {
        return false;
    };
    let src = name_of(world, target);
    let tool = name_of(world, held);
    let potency = world.get::<Seed>(target).map(|s| s.potency);
    if is_under(&path, LOG)
        && TORCH_LEAVES.iter().any(|l| is_under(&held_path, l))
        && !NO_TORCH_LOGS.iter().any(|l| is_under(&path, l))
    {
        // `log/item_interaction`: a dried leaf makes a torch.
        if world.get::<crate::food::Dried>(held).is_none() {
            crate::balloon::balloon_alert(world, mob, mob, "dry it first!");
            return true;
        }
        crate::balloon::balloon_alert(world, mob, mob, "torch crafted");
        world.despawn(held);
        world.despawn(target);
        if let Some(torch) = spawn_obj(world, TORCH, pos) {
            world.flush();
            crate::skillchips::give_to_hands(world, mob, torch);
        }
        return true;
    }
    if is_under(&held_path, PAPER) && world.get::<DmFood>(target).is_some() {
        return spore_print(world, mob, held, target);
    }
    if is_under(&held_path, SPOON) {
        let Some(&(_, pulp, chest, fire_chest, helmet, fire_helmet)) =
            MELONS.iter().find(|m| is_under(&path, m.0))
        else {
            return false;
        };
        let potency = potency.unwrap_or(0.0);
        let count = pulp_count(potency);
        crate::balloon::balloon_alert(world, mob, mob, &format!("scooped out {count} pulp(s)"));
        for _ in 0..count {
            spawn_obj(world, pulp, pos);
        }
        let fireproof = world
            .get::<Seed>(target)
            .is_some_and(|s| s.has_gene(FIRE_RESISTANCE));
        let chestplate = roll(world, |d| d.prob(upgrade_chance(potency, 50.0)));
        // tg swaps the two messages.
        let (armor, kind) = match (chestplate, fireproof) {
            (true, true) => (fire_chest, "chestplate"),
            (true, false) => (chest, "chestplate"),
            (false, true) => (fire_helmet, "helmet"),
            (false, false) => (helmet, "helmet"),
        };
        tell(
            world,
            client,
            Span::Notice,
            format!("You hollow {src} into a {kind} with {tool}."),
        );
        world.despawn(target);
        if let Some(made) = spawn_obj(world, armor, pos) {
            world.flush();
            crate::skillchips::give_to_hands(world, mob, made);
        }
        return true;
    }
    if !sharp {
        return false;
    }
    if is_under(&path, CORNCOB) {
        tell(
            world,
            client,
            Span::Notice,
            format!("You use {tool} to fashion a pipe out of the corn cob!"),
        );
        spawn_obj(world, COB_PIPE, pos);
        world.despawn(target);
        return true;
    }
    if is_under(&path, PUMPKIN) {
        tell(
            world,
            client,
            Span::Notice,
            format!("You carve a face into {src}!"),
        );
        let head = if is_under(&path, BLUMPKIN) {
            BLUMPKIN_HEAD
        } else {
            PUMPKIN_HEAD
        };
        spawn_obj(world, head, pos);
        world.despawn(target);
        return true;
    }
    if is_under(&path, POTATO) {
        tell(
            world,
            client,
            Span::Notice,
            format!("You cut the potato into wedges with {tool}."),
        );
        world.despawn(target);
        if let Some(wedges) = spawn_obj(world, WEDGES, pos) {
            world.flush();
            crate::skillchips::give_to_hands(world, mob, wedges);
        }
        return true;
    }
    if let Some(&(_, shiv, blade, blade_name, minimum)) =
        CARROTS.iter().find(|c| is_under(&path, c.0))
    {
        let Some(potency) = potency else {
            return false;
        };
        let better = roll(world, |d| d.prob(upgrade_chance(potency, minimum)));
        let (made, kind) = if better {
            (blade, blade_name)
        } else {
            (shiv, "shiv")
        };
        tell(
            world,
            client,
            Span::Notice,
            format!("You sharpen {src} into a {kind} with {tool}."),
        );
        world.despawn(target);
        if let Some(made) = spawn_obj(world, made, pos) {
            world.flush();
            crate::skillchips::give_to_hands(world, mob, made);
        }
        return true;
    }
    false
}

/// `food/grown/item_interaction` with paper on a mushroom: the paper and the plant are gone,
/// its seed is left as a spore print.
fn spore_print(world: &mut World, mob: Entity, paper: Entity, plant: Entity) -> bool {
    let Some(seed) = world
        .get::<Seed>(plant)
        .filter(|s| s.has_gene(FUNGAL))
        .cloned()
    else {
        return false;
    };
    let Some(pos) = map_pos(world, plant) else {
        return false;
    };
    let Some(botany) = world.get_resource::<Botany>().cloned() else {
        return false;
    };
    world.despawn(paper);
    let Some(print) = super::plants::spawn_seed(world, &botany.0, &seed, pos) else {
        return true;
    };
    let plant_name = seed.plantname.to_lowercase();
    let name = format!("{plant_name} spore print");
    if let Some(mut s) = world.get_mut::<Seed>(print) {
        s.name = name.clone();
    }
    if let Some(mut dm) = world.get_mut::<DmName>(print) {
        dm.name = name.clone();
        dm.desc = format!(
            "A dusting of {plant_name} spores have been deposited in a beautiful pattern on the surface of the paper. "
        );
    }
    world.entity_mut(print).insert(Name::new(name));
    let state = format!("spore_print{}", roll(world, |d| d.rand(1, 3)));
    if let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(SEEDS_DMI, &state))
        && let Some(mut look) = world.get_mut::<Appearance>(print)
    {
        look.icon_state = id;
    }
    if let Some(at) = map_pos(world, mob) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(at, PAPER_FLIP_SOUND, 20.0, false),
        );
    }
    world.despawn(plant);
    true
}

/// `onion/UsedforProcessing`: the onion's reagents puff out as smoke on its tile.
pub fn used_for_processing(world: &mut World, food: Entity, pos: TilePos, reagents: &Holder) {
    if !is_under(&path_of(world, food), ONION) {
        return;
    }
    crate::effects::smoke::do_chem_smoke(
        world,
        0,
        pos,
        None,
        reagents,
        crate::effects::smoke::SmokeKind::Chem,
    );
}

/// The `check_liked` callbacks of produce: `true` is `FOOD_LIKED`. A chaplain tasting a
/// holymelon gets its moodlet too.
pub fn check_liked(world: &mut World, eater: Entity, food: Entity) -> bool {
    if !is_under(&path_of(world, food), HOLYMELON)
        || world.get::<crate::medical::wounds::Limbs>(eater).is_none()
        || crate::service::holy_role(world, eater).is_none()
        || crate::quirks::has(world, eater, crate::quirks::Quirk::Ageusia)
    {
        return false;
    }
    tell_mob(world, eater, Span::Notice, "Truly, a piece of heaven!");
    crate::mood::add_event(world, eater, "Divine_chew", &HOLY_CONSUMPTION);
    true
}

/// `seeds/seedling/harvest`: the seedling mob on a random open turf next to the tray (or the
/// tray's own), befriending the harvester. True when the seed's product is a seedling.
pub fn harvest_mob(world: &mut World, product: &str, tray: Entity, harvester: Entity) -> bool {
    if !is_under(product, SEEDLING) {
        return false;
    }
    let Some(&center) = world.get::<TilePos>(tray) else {
        return true;
    };
    let open: Vec<TilePos> = ss13_shared::Dir::CARDINALS
        .iter()
        .map(|d| center.step(*d))
        .filter(|&p| {
            crate::construction::turf_at(world, p)
                .and_then(|t| crate::construction::path_of(world, t))
                .is_some_and(|p| is_under(&p, "/turf/open"))
        })
        .collect();
    let pos = if open.is_empty() {
        center
    } else {
        open[roll(world, |d| d.pick(open.len()))]
    };
    if let Some(mob) = crate::mobs::spawn::spawn_mob(world, product, pos) {
        crate::mobs::pets::befriend(world, mob, harvester);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_follow_potency() {
        assert_eq!(snap_pops(0.0), 1);
        assert_eq!(snap_pops(15.0), 1);
        assert_eq!(snap_pops(50.0), 6);
        assert_eq!(pulp_count(24.0), 1);
        assert_eq!(pulp_count(100.0), 5);
        assert_eq!(upgrade_chance(40.0, 50.0), 0.0);
        assert_eq!(upgrade_chance(100.0, 50.0), 1.0);
        assert_eq!(upgrade_chance(75.0, 25.0), 1.0);
    }
}
