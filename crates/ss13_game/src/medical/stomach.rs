//! The stomach's own `on_life` beyond digestion and hunger (`crate::chem`, `crate::hunger`),
//! after tg `stomach/_stomach.dm`: disgust (`handle_disgust`: stutter, confusion, dizziness,
//! vomiting, blur, the `ALERT_DISGUST` alert and the `disgust` moodlet; `disgust_metabolism`
//! wears it off), the damaged stomach throwing up the nutriment in it, and the
//! `hunger_modifier` of the species' stomachs. Disgust lives on the carbon (tg `disgust`,
//! `old_disgust`, `adjust_disgust`).
// shortcut: no swallowed objects (`stomach_contents`, cutting the stomach open, punches making
// it spill); the fly's forced vomit dry-heaves on an empty stomach (`vomit` has no
// `MOB_VOMIT_FORCE` or purge).

use bevy::prelude::*;
use ss13_shared::chat::Span;

use super::organs::{Organ, OrganHost};
use crate::breath::{AlertCategory, Alerts};
use crate::health::Stat;
use crate::mood::MoodEvent;
use crate::obj_damage::is_under;
use crate::status_effects::{self, Timed};

/// `DISGUST_LEVEL_GROSS`, `VERYGROSS`, `DISGUSTED`, `MAXEDOUT`.
pub const DISGUST_LEVEL_GROSS: f32 = 25.0;
pub const DISGUST_LEVEL_VERYGROSS: f32 = 50.0;
pub const DISGUST_LEVEL_DISGUSTED: f32 = 75.0;
pub const DISGUST_LEVEL_MAXEDOUT: f32 = 150.0;
const NUTRIMENT: &str = "/datum/reagent/consumable/nutriment";
const FLY_STOMACH: &str = "/obj/item/organ/stomach/fly";
/// The stomach's `food_reagents`: its own lining is not food to throw up.
const STOMACH_LINING: &str = "/datum/reagent/consumable/nutriment/organ_tissue/stomach_lining";
const STOMACH_LINING_UNITS: f32 = 5.0;

/// tg carbon `disgust` and `old_disgust` (the value the alert and moodlet were last set for).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Disgust {
    pub value: f32,
    pub old: f32,
}

const GROSS: MoodEvent = MoodEvent {
    id: "gross",
    description: "Я видел что-то противное.",
    mood_change: -4.0,
    timeout: 0.0,
    hidden: false,
};
const VERYGROSS: MoodEvent = MoodEvent {
    id: "verygross",
    description: "Кажется, меня сейчас стошнит...",
    mood_change: -6.0,
    timeout: 0.0,
    hidden: false,
};
const DISGUSTED: MoodEvent = MoodEvent {
    id: "disgusted",
    description: "О боже, это отвратительно...",
    mood_change: -8.0,
    timeout: 0.0,
    hidden: false,
};

/// The stomach type's `disgust_metabolism`.
pub fn disgust_metabolism(path: &str) -> f32 {
    const TABLE: [(&str, f32); 3] = [
        ("/obj/item/organ/stomach/cybernetic/tier2", 2.0),
        ("/obj/item/organ/stomach/cybernetic/tier3", 3.0),
        ("/obj/item/organ/stomach/evolved", 2.5),
    ];
    TABLE
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(1.0, |&(_, rate)| rate)
}

/// The stomach type's `hunger_modifier` (BandaStation's tajaran and vulpkanin stomachs).
pub fn hunger_modifier(path: &str) -> f32 {
    const TABLE: [(&str, f32); 2] = [
        ("/obj/item/organ/stomach/tajaran", 1.1),
        ("/obj/item/organ/stomach/vulpkanin", 1.3),
    ];
    TABLE
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(1.0, |&(_, modifier)| modifier)
}

/// The stomach type's `metabolism_efficiency`: how much of its contents drips into the blood.
pub fn metabolism_efficiency(path: &str) -> f32 {
    const TABLE: [(&str, f32); 7] = [
        ("/obj/item/organ/stomach/bone/plasmaman", 0.06),
        ("/obj/item/organ/stomach/bone", 0.025),
        ("/obj/item/organ/stomach/cybernetic/tier2", 0.07),
        ("/obj/item/organ/stomach/cybernetic/tier3", 0.1),
        ("/obj/item/organ/stomach/cybernetic/surplus", 0.025),
        ("/obj/item/organ/stomach/cybernetic", 0.035),
        ("/obj/item/organ/stomach/evolved", 0.08),
    ];
    TABLE
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(ss13_reagents::metabolism::STOMACH_EFFICIENCY, |&(_, e)| e)
}

/// The stomach's `after_eat` after every bite (`crate::food`): a fly's stomach throws the food
/// right back up, without losing any nutrition.
pub fn after_eat(world: &mut World, eater: Entity) {
    let fly = super::organs::state(world, eater, super::organs::Slot::Stomach)
        .is_some_and(|s| is_under(&s.path, FLY_STOMACH));
    if !fly {
        return;
    }
    // `MOB_VOMIT_MESSAGE | MOB_VOMIT_FORCE | MOB_VOMIT_HARM`, `distance = 2`.
    super::diseases::vomit(world, eater, 0.0, false, false, 2);
    if let Some(at) = crate::chem::map_pos(world, eater) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(at, "sound/effects/splat.ogg", 50.0, true),
        );
    }
    let name = ss13_chat::capitalize(&super::name_of(world, eater));
    super::visible(
        world,
        eater,
        "You throw up on the floor!",
        &format!("{name} vomits on the floor!"),
        Span::Danger,
    );
}

/// `disgust` of `mob` (0 for a mob that has none).
pub fn disgust(world: &World, mob: Entity) -> f32 {
    world.get::<Disgust>(mob).map_or(0.0, |d| d.value)
}

/// carbon `adjust_disgust(amount)`: clamped to `0..=DISGUST_LEVEL_MAXEDOUT`; other mobs have none.
pub fn adjust_disgust(world: &mut World, mob: Entity, amount: f32) {
    adjust_disgust_up_to(world, mob, amount, DISGUST_LEVEL_MAXEDOUT);
}

/// carbon `adjust_disgust(amount, max)`.
pub fn adjust_disgust_up_to(world: &mut World, mob: Entity, amount: f32, max: f32) {
    if world.get::<OrganHost>(mob).is_none() || amount == 0.0 {
        return;
    }
    let mut d = world.get::<Disgust>(mob).copied().unwrap_or_default();
    let value = (d.value + amount).clamp(0.0, max.max(0.0));
    if value == d.value && world.get::<Disgust>(mob).is_some() {
        return;
    }
    d.value = value;
    world.entity_mut(mob).insert(d);
}

/// The stomach's `on_life` past digestion: `handle_disgust`, then a damaged stomach with
/// nutriment in it may throw up.
pub(super) fn on_life(world: &mut World, mob: Entity, stomach: &Organ, secs: f32) {
    handle_disgust(world, mob, disgust_metabolism(&stomach.path), secs);
    let spec = stomach.spec();
    if stomach.damage < spec.low_threshold {
        return;
    }
    let Some(chem) = world
        .get_resource::<crate::chem::Chem>()
        .map(|c| c.0.clone())
    else {
        return;
    };
    // `locate(/datum/reagent/consumable/nutriment) in reagents`: the first one, subtypes too.
    let nutri = world.get::<crate::chem::MobReagents>(mob).and_then(|r| {
        r.stomach
            .reagents
            .iter()
            .find(|r| chem.is_type(r.id, NUTRIMENT))
            .map(|r| (chem.def(r.id).path.clone(), r.volume))
    });
    let Some((path, mut volume)) = nutri else {
        return;
    };
    if path == STOMACH_LINING {
        volume = (volume - STOMACH_LINING_UNITS).max(0.0);
    }
    if volume <= 0.0 {
        return;
    }
    let damage = stomach.damage;
    let mut rng = super::fork_rng(world);
    let low = super::wounds::spt_prob(&mut rng, 0.0125 * damage * volume * volume, secs);
    let high = !low
        && damage > spec.high_threshold
        && super::wounds::spt_prob(&mut rng, 0.05 * damage * volume * volume, secs);
    if low || high {
        super::diseases::vomit(world, mob, damage, true, false, 1);
        crate::tools::tell_mob(
            world,
            mob,
            Span::Warning,
            "Your stomach reels in pain as you're incapable of holding down all that food!",
        );
    }
}

/// `handle_disgust(disgusted, seconds_per_tick)` with the stomach's `disgust_metabolism`.
fn handle_disgust(world: &mut World, mob: Entity, metabolism: f32, secs: f32) {
    let Some(state) = world.get::<Disgust>(mob).copied() else {
        return;
    };
    let disgust = state.value;
    if disgust > 0.0 {
        let mut rng = super::fork_rng(world);
        let mut prob = |percent: f32| super::wounds::spt_prob(&mut rng, percent, secs);
        let pukeprob = 2.5 + 0.025 * disgust;
        if disgust >= DISGUST_LEVEL_GROSS {
            if prob(5.0) {
                status_effects::adjust_timed(world, mob, Timed::Stutter, 2.0, None);
                status_effects::adjust_timed(world, mob, Timed::Confusion, 2.0, None);
            }
            let awake = world.get::<Stat>(mob) == Some(&Stat::Conscious)
                && !status_effects::knocked_out(world, mob);
            if prob(5.0) && awake {
                crate::tools::tell_mob(world, mob, Span::Warning, "You feel kind of iffy...");
            }
            status_effects::adjust_timed(world, mob, Timed::Jitter, -6.0, None);
        }
        if disgust >= DISGUST_LEVEL_VERYGROSS {
            if prob(pukeprob) {
                status_effects::adjust_timed(world, mob, Timed::Confusion, 2.5, None);
                status_effects::adjust_timed(world, mob, Timed::Stutter, 2.0, None);
                // `VOMIT_CATEGORY_KNOCKDOWN`, `distance = 0`.
                super::diseases::vomit(world, mob, 10.0, true, false, 0);
                adjust_disgust(world, mob, -50.0);
            }
            status_effects::set_timed(world, mob, Timed::Dizziness, 10.0, true);
        }
        if disgust >= DISGUST_LEVEL_DISGUSTED && prob(13.0) {
            crate::vision::set_eye_blur_if_lower(world, mob, 6.0);
        }
        adjust_disgust(world, mob, -0.25 * metabolism * secs);
    }
    let Some(mut state) = world.get::<Disgust>(mob).copied() else {
        return;
    };
    if state.old == state.value {
        return;
    }
    state.old = state.value;
    world.entity_mut(mob).insert(state);
    refresh_alert(world, mob, state.value);
}

/// The `switch(disgust)` of `handle_disgust`: the alert and moodlet of the level.
fn refresh_alert(world: &mut World, mob: Entity, disgust: f32) {
    let level = if disgust < DISGUST_LEVEL_GROSS {
        None
    } else if disgust < DISGUST_LEVEL_VERYGROSS {
        Some(("gross", &GROSS))
    } else if disgust < DISGUST_LEVEL_DISGUSTED {
        Some(("gross2", &VERYGROSS))
    } else {
        Some(("gross3", &DISGUSTED))
    };
    match level {
        None => clear(world, mob),
        Some((state, event)) => {
            if let Some(mut alerts) = world.get_mut::<Alerts>(mob) {
                alerts.throw(AlertCategory::Disgust, state, 0);
            }
            crate::mood::add_event(world, mob, "disgust", event);
        }
    }
}

/// `on_mob_remove`: the stomach takes the alert and moodlet with it.
pub(super) fn clear(world: &mut World, mob: Entity) {
    if let Some(mut alerts) = world.get_mut::<Alerts>(mob)
        && alerts.get(AlertCategory::Disgust).is_some()
    {
        alerts.clear(AlertCategory::Disgust);
    }
    crate::mood::clear_event(world, mob, "disgust");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn species_stomachs_have_their_numbers() {
        assert_eq!(hunger_modifier("/obj/item/organ/stomach/tajaran"), 1.1);
        assert_eq!(hunger_modifier("/obj/item/organ/stomach/vulpkanin"), 1.3);
        assert_eq!(hunger_modifier("/obj/item/organ/stomach"), 1.0);
        assert_eq!(
            disgust_metabolism("/obj/item/organ/stomach/cybernetic/tier3"),
            3.0
        );
        assert_eq!(
            disgust_metabolism("/obj/item/organ/stomach/cybernetic"),
            1.0
        );
    }

    fn human(world: &mut World) -> Entity {
        world
            .spawn((
                OrganHost,
                Stat::Conscious,
                Alerts::default(),
                crate::mood::Mood::default(),
            ))
            .id()
    }

    #[test]
    fn disgust_clamps_and_sets_the_alert_by_level() {
        let mut world = World::new();
        world.init_resource::<crate::combat::CombatRng>();
        world.init_resource::<Time>();
        let mob = human(&mut world);
        adjust_disgust(&mut world, mob, 400.0);
        assert_eq!(disgust(&world, mob), DISGUST_LEVEL_MAXEDOUT);
        adjust_disgust(&mut world, mob, -200.0);
        assert_eq!(disgust(&world, mob), 0.0);
        adjust_disgust(&mut world, mob, 30.0);
        handle_disgust(&mut world, mob, 1.0, 2.0);
        // 0.25 a second wears off.
        assert_eq!(disgust(&world, mob), 29.5);
        let alert = world
            .get::<Alerts>(mob)
            .unwrap()
            .get(AlertCategory::Disgust);
        assert_eq!(alert.map(|a| a.state), Some("gross"));
        assert!(
            world
                .get::<crate::mood::Mood>(mob)
                .unwrap()
                .get("disgust")
                .is_some()
        );
        adjust_disgust(&mut world, mob, -29.5);
        handle_disgust(&mut world, mob, 1.0, 2.0);
        assert!(
            world
                .get::<Alerts>(mob)
                .unwrap()
                .get(AlertCategory::Disgust)
                .is_none()
        );
        // A mob without organs has no disgust.
        let rock = world.spawn_empty().id();
        adjust_disgust(&mut world, rock, 30.0);
        assert_eq!(disgust(&world, rock), 0.0);
    }
}
