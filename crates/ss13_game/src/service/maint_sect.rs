//! The maintenance god (server), after tg `/datum/religion_sect/maintenance`
//! (`code/modules/religion/religion_sects.dm`), its rites (`rites.dm`, "Maintenance God") and
//! `/obj/item/ritual_totem` (`religion_structures.dm`).
//!
//! - Sacrifice: a reagent container with at least 5 units of organic slurry gives a favor per
//!   unit and is emptied; less is refused.
//! - Blessing a human puts 5 units of maintenance sludge in their blood (once: not while they
//!   have some).
//! - "Maintenance Adaptation" (150): the priest laughs, vomits, is adapted ([`MaintAdapted`],
//!   tg `TRAIT_HOPELESSLY_ADDICTED` from `maint_adaptation`: their addiction points never drop,
//!   `crate::addictions`) with the mood event and 1000 maintenance drug addiction points.
//!   "Adapted Eyes" (300, adapted only) swaps the eyes for `maintenance_adapted` ones. "Moldify"
//!   (5) turns a food on the altar into moldy food. "Create Ritual Totem" (100) turns a wood
//!   sheet on the altar into a ritual totem.
//! - The ritual totem is a religious tool for rites only (no sect choice, no sacrifices); only a
//!   priest or the high priest picks it up, nobody pulls it.
// shortcut: no stimmed and strong mutations for the adapted (not in genetics yet), the
// adapted eyes are plain eyes of their type (no night vision or light weakness of
// `/obj/item/organ/eyes/night_vision/maintenance_adapted`), the totem has no one-charge
// antimagic (`anti_magic` charges are not ported); add them with those systems.

use bevy::prelude::*;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_world::SpatialIndex;

use super::religion::{
    BASE_RITE, Blessing, HolyRole, PerformingRite, Rite, RiteDef, glob_deity, holy_role, is_human,
    rite_def, tell_mob,
};
use super::server::{item_path, say_around, sound_at};
use crate::chem::{Chem, MobReagents, Reagents, name_of};
use crate::obj_damage::is_under;

/// `desired_items`: `/obj/item/reagent_containers` "holding organic slurry".
pub(super) const REAGENT_CONTAINER: &str = "/obj/item/reagent_containers";
const YUCK: &str = "/datum/reagent/yuck";
const SLUDGE: &str = "/datum/reagent/drug/maint/sludge";
/// `MINIMUM_YUCK_REQUIRED`.
const MINIMUM_YUCK_REQUIRED: f32 = 5.0;
const FOOD: &str = "/obj/item/food";
const MOLDY_FOOD: &str = "/obj/item/food/badrecipe/moldy";
const WOOD: &str = "/obj/item/stack/sheet/mineral/wood";
pub const RITUAL_TOTEM: &str = "/obj/item/ritual_totem";
const ADAPTED_EYES: &str = "/obj/item/organ/eyes/night_vision/maintenance_adapted";
const DRINK: &str = "sound/items/drink.ogg";
const PUNCH: &str = "punch";

/// tg `TRAIT_HOPELESSLY_ADDICTED` from `"maint_adaptation"`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaintAdapted;

/// `/datum/mood_event/maintenance_adaptation` (its description names `GLOB.deity`).
const ADAPTATION_MOOD: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "maintenance_adaptation",
    description: "",
    mood_change: 8.0,
    timeout: 0.0,
    hidden: false,
};

pub(super) fn rite_def(rite: Rite) -> &'static RiteDef {
    match rite {
        Rite::MaintAdaptation => rite_def! {
            name: "Maintenance Adaptation",
            desc: "Begin your metamorphasis into a being more fit for Maintenance.",
            invocations: &[
                "Я оставляю этот мир ...",
                "... дабы стать единым целым с глубиной.",
                "Моя форма будет искажена ...",
            ],
            invoke_msg: Some("... но свою улыбку сберегу!"),
            favor_cost: 150.0,
            ..BASE_RITE
        },
        Rite::AdaptedEyes => rite_def! {
            name: "Adapted Eyes",
            desc: "Only available after maintenance adaptation. Your eyes will adapt as well, \
                   becoming useless in the light.",
            invoke_msg: Some("Я больше не хочу видеть свет."),
            favor_cost: 300.0,
            ..BASE_RITE
        },
        Rite::AdaptedFood => rite_def! {
            name: "Moldify",
            desc: "Once adapted to the Maintenance, you will not be able to eat regular food. \
                   This should help.",
            length: 5.0,
            invoke_msg: Some("Заплесневей!"),
            favor_cost: 5.0,
            ..BASE_RITE
        },
        _ => rite_def! {
            name: "Create Ritual Totem",
            desc: "Creates a ritual totem, a portable tool for performing rites on the go. \
                   Requires wood. Can only be picked up by the holy.",
            invoke_msg: Some("Падала!!!"),
            favor_cost: 100.0,
            ..BASE_RITE
        },
    }
}

/// `/obj/item/ritual_totem` (also `can_be_pulled`: never).
pub fn is_totem(world: &World, e: Entity) -> bool {
    is_under(&item_path(world, e), RITUAL_TOTEM)
}

fn yuck_in(world: &World, container: Entity) -> f32 {
    let (Some(chem), Some(reagents)) = (
        world.get_resource::<Chem>(),
        world.get::<Reagents>(container),
    ) else {
        return 0.0;
    };
    chem.0.id(YUCK).map_or(0.0, |id| reagents.0.amount(id))
}

/// `maintenance/on_sacrifice`.
pub(super) fn sacrifice(world: &mut World, client: Entity, offering: Entity, deity: &str) {
    let yuck = yuck_in(world, offering);
    if yuck < MINIMUM_YUCK_REQUIRED {
        let name = name_of(world, offering);
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            format!("{name} does not have enough organic slurry for {deity} to enjoy."),
        );
        return;
    }
    crate::tools::tell(
        world,
        client,
        Span::Notice,
        format!("{deity} loves organic slurry."),
    );
    super::religion::religion_mut(world).adjust_favor(yuck);
    sound_at(world, offering, DRINK, 50.0, true);
    if let Some(mut reagents) = world.get_mut::<Reagents>(offering) {
        reagents.0.clear();
    }
}

/// `maintenance/sect_bless`.
pub(super) fn sect_bless(world: &mut World, user: Entity, target: Entity) -> Blessing {
    if !is_human(world, target) {
        return Blessing::Failed;
    }
    let deity = glob_deity(world);
    if crate::chem::blood_amount(world, target, SLUDGE) > 0.0 {
        tell_mob(
            world,
            target,
            Span::Warning,
            format!("{deity} has already empowered them."),
        );
        return Blessing::Ignored;
    }
    if let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone())
        && let Some(id) = chem.id(SLUDGE)
        && let Some(mut reagents) = world.get_mut::<MobReagents>(target)
    {
        reagents.blood.add_reagent(
            &chem,
            id,
            5.0,
            ss13_reagents::DEFAULT_REAGENT_TEMPERATURE,
            None,
            None,
            false,
            false,
        );
    }
    let (name, user_name) = (name_of(world, target), name_of(world, user));
    say_around(
        world,
        target,
        Span::Notice,
        format!("{user_name} empowers {name} with the power of {deity}!"),
        &[],
    );
    tell_mob(
        world,
        target,
        Span::BoldNotice,
        format!("The power of {deity} has made you harder to wound for a while!"),
    );
    sound_at(world, user, PUNCH, 25.0, true);
    crate::mood::add_event(world, target, "blessing", &super::library::BLESSING);
    Blessing::Success
}

fn tool_pos(world: &World, tool: Entity) -> Option<TilePos> {
    world
        .get::<TilePos>(tool)
        .copied()
        .or_else(|| crate::chem::map_pos(world, tool))
}

fn on_tool_tile(world: &World, tool: Entity, root: &str, skip: Option<&str>) -> Option<Entity> {
    let pos = tool_pos(world, tool)?;
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .find(|&e| {
            let path = item_path(world, e);
            is_under(&path, root) && skip.is_none_or(|s| !is_under(&path, s))
        })
}

fn has_adapted_eyes(world: &World, mob: Entity) -> bool {
    crate::medical::organs::state(world, mob, crate::medical::organs::Slot::Eyes)
        .is_some_and(|o| is_under(&o.path, ADAPTED_EYES))
}

/// The rites' `perform_rite` checks.
pub(super) fn rite_target(
    world: &mut World,
    user: Entity,
    tool: Entity,
    rite: Rite,
) -> Option<Option<Entity>> {
    match rite {
        Rite::MaintAdaptation => {
            if !is_human(world, user) {
                return None;
            }
            if world.get::<MaintAdapted>(user).is_some() {
                tell_mob(world, user, Span::Warning, "You've already adapted.");
                return None;
            }
            Some(None)
        }
        Rite::AdaptedEyes => {
            if !is_human(world, user) {
                return None;
            }
            if world.get::<MaintAdapted>(user).is_none() {
                tell_mob(
                    world,
                    user,
                    Span::Warning,
                    "You need to adapt to maintenance first.",
                );
                return None;
            }
            if has_adapted_eyes(world, user) {
                tell_mob(world, user, Span::Warning, "Your eyes are already adapted!");
                return None;
            }
            Some(None)
        }
        Rite::AdaptedFood => {
            let food = on_tool_tile(world, tool, FOOD, Some(MOLDY_FOOD));
            if food.is_none() {
                let what = name_of(world, tool);
                tell_mob(
                    world,
                    user,
                    Span::Warning,
                    format!("You need to place food on {what} to do this!"),
                );
            }
            Some(Some(food?))
        }
        _ => {
            let wood = on_tool_tile(world, tool, WOOD, None);
            if wood.is_none() {
                tell_mob(
                    world,
                    user,
                    Span::Warning,
                    "You need a piece of wood to do this!",
                );
            }
            Some(Some(wood?))
        }
    }
}

/// The rites' `invoke_effect`.
pub(super) fn invoke_effect(
    world: &mut World,
    user: Entity,
    state: PerformingRite,
    pos: TilePos,
) -> bool {
    match state.rite {
        Rite::MaintAdaptation => {
            tell_mob(
                world,
                user,
                Span::Warning,
                "You feel your genes rattled and reshaped. You're becoming something new.",
            );
            crate::medical::diseases::effects::emote(world, user, "laugh");
            world.entity_mut(user).insert(MaintAdapted);
            let mut mood = crate::mood::ActiveMood::new("maint_adaptation", &ADAPTATION_MOOD);
            mood.description = format!(
                "Божество {} помогло мне адаптироваться к техническим помещениям!",
                glob_deity(world)
            );
            let now = world.resource::<Time>().elapsed_secs_f64();
            if let Some(mut m) = world.get_mut::<crate::mood::Mood>(user) {
                m.add_instance(now, mood);
            }
            // `vomit(VOMIT_CATEGORY_DEFAULT)`.
            crate::medical::diseases::effects::vomit(world, user, 10.0, true, false, 1);
            crate::addictions::add_points(
                world,
                user,
                crate::addictions::Addiction::MaintenanceDrugs,
                1000.0,
            );
            true
        }
        Rite::AdaptedEyes => {
            tell_mob(
                world,
                user,
                Span::Warning,
                "You feel your eyes adapt to the darkness!",
            );
            use crate::medical::organs;
            if let Some(old) = organs::organ(world, user, organs::Slot::Eyes) {
                organs::remove(world, old, true);
                if world.get_entity(old).is_ok() {
                    world.despawn(old);
                }
            }
            if let Some(eyes) = organs::spawn_organ(world, ADAPTED_EYES) {
                organs::insert(world, eyes, user);
            }
            true
        }
        Rite::AdaptedFood => {
            let Some(food) = state
                .target
                .filter(|&f| world.get::<TilePos>(f) == Some(&pos))
            else {
                tell_mob(world, user, Span::Warning, "Your target left the altar!");
                return false;
            };
            let name = name_of(world, food);
            tell_mob(
                world,
                user,
                Span::Warning,
                format!("{name} becomes rancid!"),
            );
            crate::medical::diseases::effects::emote(world, user, "laugh");
            crate::construction::spawn_obj(world, MOLDY_FOOD, pos);
            world.despawn(food);
            true
        }
        _ => {
            let Some(wood) = state
                .target
                .filter(|&w| world.get::<TilePos>(w) == Some(&pos))
            else {
                tell_mob(world, user, Span::Warning, "Your target left the altar!");
                return false;
            };
            let name = name_of(world, wood);
            tell_mob(
                world,
                user,
                Span::Warning,
                format!("{name} reshapes into a totem!"),
            );
            if !crate::tools::use_stack(world, wood, 1) {
                // tg returns without a value here: the rite still counts as done.
                return true;
            }
            crate::medical::diseases::effects::emote(world, user, "laugh");
            crate::construction::spawn_obj(world, RITUAL_TOTEM, pos);
            true
        }
    }
}

/// `ritual_totem/pickup`: anyone but a priest or the high priest lets go of it. True when
/// `taker` may not pick `item` up (told why).
pub fn totem_refuses_pickup(world: &mut World, taker: Entity, item: Entity) -> bool {
    if !is_totem(world, item) {
        return false;
    }
    let name = name_of(world, item);
    match holy_role(world, taker) {
        None => {
            tell_mob(
                world,
                taker,
                Span::Warning,
                format!("Try as you may, you're seemingly unable to pick {name} up!"),
            );
            true
        }
        Some(HolyRole::Deacon) => {
            let deity = glob_deity(world);
            tell_mob(
                world,
                taker,
                Span::Warning,
                format!(
                    "You cannot pick {name} up. It seems you aren't important enough to {deity} \
                     to do that."
                ),
            );
            true
        }
        Some(_) => false,
    }
}
