//! The stomach's own `on_life` beyond digestion and hunger (`crate::chem`, `crate::hunger`),
//! after tg `stomach/_stomach.dm`: disgust (`handle_disgust`: stutter, confusion, dizziness,
//! vomiting, blur, the `ALERT_DISGUST` alert and the `disgust` moodlet; `disgust_metabolism`
//! wears it off), the damaged stomach throwing up the nutriment in it, and the
//! `hunger_modifier` of the species' stomachs. Disgust lives on the carbon (tg `disgust`,
//! `old_disgust`, `adjust_disgust`).
// Swallowed things (`stomach_contents`) are the pills dissolving in it (`crate::chem`, the only
// thing swallowed whole here): vomiting throws them up, a hard punch too, they move with the
// stomach, a scalpel cuts a stomach lying around open and a cautery mends it, a critical slash
// in the chest spills them.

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
pub(crate) const STOMACH_LINING: &str =
    "/datum/reagent/consumable/nutriment/organ_tissue/stomach_lining";
pub(crate) const STOMACH_LINING_UNITS: f32 = 5.0;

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
    // `MOB_VOMIT_MESSAGE | MOB_VOMIT_FORCE | MOB_VOMIT_HARM`, `distance = 2`, `purge_ratio =
    // 0.67`.
    {
        use super::diseases::vomit_flags::{FORCE, HARM, MESSAGE};
        super::diseases::vomit_full(
            world,
            eater,
            MESSAGE | FORCE | HARM,
            super::diseases::TOXIC_VOMIT,
            0.0,
            2,
            0.67,
        );
    }
    if let Some(at) = crate::chem::map_pos(world, eater) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(at, "sound/effects/splat.ogg", 50.0, true),
        );
    }
    let name = ss13_chat::capitalize(&super::name_of(world, eater));
    super::visible_userdanger(
        world,
        eater,
        "You throw up on the floor!",
        &format!("{name} vomits on the floor!"),
        Span::Danger,
    );
}

/// tg `stomach_contents` of `holder` (a body or a stomach lying around).
pub fn contents(world: &mut World, holder: Entity) -> Vec<Entity> {
    let mut q = world.query::<(Entity, &crate::chem::DigestingPill)>();
    q.iter(world)
        .filter(|(_, d)| d.eater == holder)
        .map(|(e, _)| e)
        .collect()
}

/// `empty_contents(chance, damaging, min_amount)`: each swallowed thing out by `chance` (plus
/// a share of 100 while `min_amount` is not 0, tg counting it down past 0), onto the holder's
/// tile; a damaging spill hurts the body `w_class × 2` per thing.
pub fn empty_contents(
    world: &mut World,
    holder: Entity,
    chance: f32,
    damaging: bool,
    min_amount: i32,
) -> u32 {
    let items = contents(world, holder);
    let Some(pos) = crate::chem::map_pos(world, holder) else {
        return 0;
    };
    let len = items.len() as f32;
    let mut min_amount = min_amount;
    let mut emptied = 0;
    for item in items {
        let mut total = chance;
        if min_amount != 0 {
            total += 100.0 / (len + 1.0 - min_amount as f32);
        }
        if !world
            .get_resource_or_init::<crate::combat::CombatRng>()
            .chance(total)
        {
            continue;
        }
        world
            .entity_mut(item)
            .remove::<crate::chem::DigestingPill>();
        crate::inventory::put_down(world, item, pos);
        emptied += 1;
        min_amount -= 1;
        if !damaging || world.get::<OrganHost>(holder).is_none() {
            continue;
        }
        let damage = world
            .get::<ss13_mapload::DmWeight>(item)
            .map_or(5.0, |w| f32::from(w.w_class) * 2.0);
        super::hurt_limb(
            world,
            holder,
            crate::zone::BodyZone::Chest,
            crate::health::DamageType::Brute,
            damage,
        );
    }
    emptied
}

/// `on_vomit` (`COMSIG_CARBON_VOMITED`): 60% of each swallowed thing comes up, at least one when
/// forced.
pub fn on_vomit(world: &mut World, mob: Entity, force: bool) {
    if super::organs::organ(world, mob, super::organs::Slot::Stomach).is_some() {
        empty_contents(world, mob, 60.0, true, i32::from(force));
    }
}

/// `on_punched` (`COMSIG_HUMAN_GOT_PUNCHED`): a punch of 9 or more, not blocked by armour and not
/// a kick, makes a body with something swallowed throw it up.
pub fn on_punched(
    world: &mut World,
    attacker: Entity,
    target: Entity,
    damage: f32,
    armor: f32,
    kick: bool,
) {
    if super::organs::organ(world, target, super::organs::Slot::Stomach).is_none()
        || contents(world, target).is_empty()
        || damage < 9.0
        || armor != 0.0
        || kick
    {
        return;
    }
    // `MOB_VOMIT_MESSAGE | MOB_VOMIT_FORCE`.
    super::diseases::vomit_with(world, target, 10.0, false, false, 1, true);
    let (name, by) = (
        ss13_chat::capitalize(&super::name_of(world, target)),
        super::name_of(world, attacker),
    );
    let text = format!(
        "{name} doubles over from {by}'s punch, vomiting out the contents of their stomach!"
    );
    super::visible(world, target, &text, &text, Span::Danger);
}

/// The stomach's `Moved`: what it holds goes with it, out of the body or into one. Out of a body
/// a pill stops dissolving (`DigestingPill::at` keeps the seconds left until it is back).
pub(super) fn move_contents(world: &mut World, from: Entity, to: Entity, into_body: bool) {
    let now = world
        .get_resource::<Time>()
        .map_or(0.0, |t| t.elapsed_secs_f64());
    for item in contents(world, from) {
        if let Some(mut d) = world.get_mut::<crate::chem::DigestingPill>(item) {
            d.eater = to;
            d.at = if into_body { now + d.at } else { d.at - now };
        }
    }
}

/// `stomach/tool_act`: a scalpel cuts a stomach lying around open (3 s, spilling what it holds,
/// half its health in damage), a cautery mends the cut. True when the click is taken.
pub fn tool_act(
    world: &mut World,
    actor: crate::tools::Actor,
    held: Entity,
    target: Entity,
) -> bool {
    let Some(stomach) = world.get::<Organ>(target).cloned() else {
        return false;
    };
    if stomach.slot != super::organs::Slot::Stomach
        || world.get::<super::organs::OrganOf>(target).is_some()
    {
        return false;
    }
    let tool = world
        .get::<ss13_mapload::DmTool>(held)
        .map(|t| t.behaviour.clone())
        .unwrap_or_default();
    let cut = world.get::<CutOpen>(target).map_or(0.0, |c| c.0);
    let (job, start) = match tool.as_str() {
        "scalpel" if cut > 0.0 => {
            crate::balloon::balloon_alert(world, actor.mob, target, "already cut open!");
            return true;
        }
        "scalpel" => (StomachJob::CutOpen, "cutting open..."),
        "cautery" if cut <= 0.0 => {
            crate::balloon::balloon_alert(world, actor.mob, target, "fully intact!");
            return true;
        }
        "cautery" => (StomachJob::Mend, "mending the incision..."),
        _ => return false,
    };
    crate::balloon::balloon_alert(world, actor.mob, target, start);
    let sound = match job {
        StomachJob::CutOpen => "sound/items/handling/surgery/scalpel1.ogg",
        StomachJob::Mend => "sound/items/handling/surgery/cautery1.ogg",
    };
    if let Some(at) = crate::chem::map_pos(world, actor.mob) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(at, sound, 75.0, false));
    }
    crate::tools::do_after(
        world,
        actor,
        target,
        30.0,
        0,
        crate::construction::Job::Medical(super::MedJob::Stomach(job)),
    );
    true
}

/// On a stomach cut open: `cut_open_damage` left to mend.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct CutOpen(pub f32);

/// The scalpel's and the cautery's `do_after` on a stomach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StomachJob {
    CutOpen,
    Mend,
}

/// The end of [`tool_act`].
pub fn finish_tool(
    world: &mut World,
    actor: crate::tools::Actor,
    stomach: Entity,
    job: StomachJob,
) {
    let Some(mut state) = world.get::<Organ>(stomach).cloned() else {
        return;
    };
    let (user, name) = (
        super::name_of(world, actor.mob),
        crate::examine::name_of(world, stomach),
    );
    let at = crate::chem::map_pos(world, stomach);
    match job {
        StomachJob::CutOpen => {
            if let Some(at) = at {
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(
                        at,
                        "sound/items/handling/surgery/scalpel2.ogg",
                        75.0,
                        false,
                    ),
                );
            }
            let emptied = empty_contents(world, stomach, 100.0, false, 0);
            if emptied > 0
                && let Some(at) = at
            {
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(at, "sound/effects/splat.ogg", 50.0, false),
                );
            }
            let (own, others) = if emptied > 0 {
                (
                    format!("You cut {name} open."),
                    format!("{user} cuts {name} open!"),
                )
            } else {
                (
                    format!("You cut {name} open, but there's nothing inside."),
                    format!("{user} cuts {name} open, but it's empty."),
                )
            };
            super::visible(world, actor.mob, &own, &others, Span::Warning);
            let before = state.damage;
            let half = state.spec().max_health * 0.5;
            state.apply_damage(half, state.spec().max_health);
            let done = state.damage - before;
            world.entity_mut(stomach).insert(state);
            let cut = world.get::<CutOpen>(stomach).map_or(0.0, |c| c.0) + done;
            world.entity_mut(stomach).insert(CutOpen(cut));
        }
        StomachJob::Mend => {
            let Some(CutOpen(cut)) = world.get::<CutOpen>(stomach).copied() else {
                return;
            };
            if let Some(at) = at {
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(
                        at,
                        "sound/items/handling/surgery/cautery2.ogg",
                        75.0,
                        false,
                    ),
                );
            }
            crate::balloon::balloon_alert(world, actor.mob, stomach, "incision mended");
            state.apply_damage(-cut, state.spec().max_health);
            world.entity_mut(stomach).insert(state);
            world.entity_mut(stomach).remove::<CutOpen>();
        }
    }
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
pub(super) fn on_life(world: &mut World, mob: Entity, organ: Entity, stomach: &Organ, secs: f32) {
    contents_life(world, mob, organ, secs);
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

/// The second `stomach/on_life` (every third `SSmobs` fire, with something swallowed): a stomach
/// cut open in a chest with a critical slash may spill all of it (5 brute a thing), else what it
/// holds rubs the open cut (`w_class` brute each).
// shortcut: no chest cavity to catch a small item (cavity implants are surgery's), no acid of
// `TRAIT_STRONG_STOMACH`; pills are never sharp, so nothing cuts the stomach from inside.
fn contents_life(world: &mut World, mob: Entity, stomach: Entity, secs: f32) {
    use crate::zone::BodyZone;
    let fired = world
        .get_resource::<crate::breath::MobsClock>()
        .map_or(0, |c| c.times_fired);
    if !fired.is_multiple_of(3) || world.get::<CutOpen>(stomach).is_none() {
        return;
    }
    let items = contents(world, mob);
    if items.is_empty() {
        return;
    }
    let critical = world
        .get::<super::wounds::Limbs>(mob)
        .and_then(|l| l.limb(BodyZone::Chest).wound(super::wounds::Series::Slash))
        .is_some_and(|w| w.kind == super::wounds::WoundKind::SlashCritical);
    let chest = world
        .get::<crate::health::Health>(mob)
        .map_or(0.0, |h| h.part(BodyZone::Chest).damage());
    let spills = critical && {
        let mut rng = super::fork_rng(world);
        super::wounds::spt_prob(&mut rng, chest, secs * 3.0)
    };
    if spills {
        let emptied = empty_contents(world, mob, 100.0, false, 0);
        if emptied > 0 {
            super::hurt_limb(
                world,
                mob,
                BodyZone::Chest,
                crate::health::DamageType::Brute,
                emptied as f32 * 5.0,
            );
            if let Some(at) = crate::chem::map_pos(world, mob) {
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(at, "sound/effects/splat.ogg", 50.0, false),
                );
            }
            let name = super::name_of(world, mob);
            super::visible_userdanger(
                world,
                mob,
                "Contents of your intestines spill out from a huge cut in your chest!",
                &format!(
                    "Contents of {name}'s intestines spill out from a huge cut in their chest!"
                ),
                Span::Danger,
            );
        }
        return;
    }
    for item in items {
        let damage = world
            .get::<ss13_mapload::DmWeight>(item)
            .map_or(1.0, |w| f32::from(w.w_class));
        super::hurt_limb(
            world,
            mob,
            BodyZone::Chest,
            crate::health::DamageType::Brute,
            damage,
        );
    }
}

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    // tg `stomach/tool_act`: a scalpel or a cautery on a stomach lying around.
    app.add_click_handler(ClickPhase::HeldOnTarget, 2645, |w, c| {
        c.held.is_some_and(|h| {
            let actor = crate::tools::Actor {
                client: c.client,
                mob: c.mob,
                item: Some(h),
            };
            tool_act(w, actor, h, c.target)
        })
    });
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
    fn swallowed_pills_come_up_and_move_with_the_stomach() {
        use crate::chem::DigestingPill;
        use ss13_shared::TilePos;
        let mut world = World::new();
        world.init_resource::<crate::combat::CombatRng>();
        let at = TilePos::new(1, 1, 0);
        let mob = world.spawn((OrganHost, at)).id();
        let stomach =
            super::super::organs::spawn_organ(&mut world, "/obj/item/organ/stomach").unwrap();
        world
            .entity_mut(stomach)
            .insert(super::super::organs::OrganOf(mob));
        let pill = world
            .spawn(DigestingPill {
                eater: mob,
                at: 10.0,
            })
            .id();
        assert_eq!(contents(&mut world, mob), vec![pill]);
        // Out of the body the pill waits in the stomach.
        move_contents(&mut world, mob, stomach, false);
        assert_eq!(world.get::<DigestingPill>(pill).unwrap().eater, stomach);
        move_contents(&mut world, stomach, mob, true);
        assert_eq!(world.get::<DigestingPill>(pill).unwrap().at, 10.0);
        assert_eq!(empty_contents(&mut world, mob, 100.0, false, 0), 1);
        assert!(world.get::<DigestingPill>(pill).is_none());
        assert_eq!(world.get::<TilePos>(pill), Some(&at));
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
