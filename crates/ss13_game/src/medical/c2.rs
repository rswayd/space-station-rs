//! Category 2 medicines (server), after tg `chemistry/reagents/cat2_medicine_reagents.dm`: what
//! they do beyond `ss13_reagents::metabolism` (which heals for libital, aiuri and multiver, and
//! runs convermol whole). `crate::chem` hands over what metabolized ([`metabolized`]),
//! `crate::janitor::expose_by` what touched a mob ([`expose`]).
//!
//! - Helbital heals brute by how close to death the body is, choking a stable one; at a
//!   0.005%/s chance out of stable it starts a game of rock-paper-scissors with death (a 60 s
//!   `tgui_alert`; a loss dusts, a win revives). An overdose curses (wasting and blinding),
//!   lifted when the helbital is gone.
//! - Libital, aiuri and multiver hurt the liver, eyes and lungs; lenturi heals burns and hurts
//!   the stomach; probital heals brute for stamina (an overdose sends to sleep), swallowed it
//!   turns partly into metafactor.
//! - Hercuri heals burns and chills the body, the blood and the fire stacks; sprayed it cools
//!   and puts out. Tirimol heals suffocation for stamina and drowsiness, and sends to sleep when
//!   it leaves after 21 cycles. Seiver heals toxins hot and radiation cold, hurting the heart.
//! - Syriniver injected heals toxins and turns into musiver by the liver's health; in the blood
//!   it hurts the liver and drains the other reagents. Musiver purges them; its overdose brings
//!   muscle weakness until it is gone.
//! - Synthflesh on the skin heals brute and burn for toxins, mends cuts, holes and burns, and
//!   from 60 u (100 u impure) unhusks a burnt body.
//! - Penthrite keeps the heart beating ([`stable_heart`]) and the body out of crit
//!   ([`crit_traits`]): in crit it heals at the heart's cost, below `-60 * purity` health the
//!   heart bursts.
// shortcut: helbital's omen after 50 cycles (`/datum/component/omen`, docs/parity/effects/
// misc-effects.md) and the janken achievement (docs/parity/round/holidays-achievements.md) are
// not ported; the hierophant span is a warning (no `.hierophant` class in the chat protocol).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_reagents::metabolism::Metabolized;
use ss13_reagents::{Chemistry, ReagentId};
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::UiSystems;

use crate::breath::{AlertCategory, Alerts, Respiration};
use crate::chem::{MobReagents, blood_amount, name_of, tell_mob, visible};
use crate::combat::CombatRng;
use crate::health::{DamageType, HEALTH_THRESHOLD_CRIT, HEALTH_THRESHOLD_FULLCRIT, Health, Stat};
use crate::medical::organs::{self, Slot};
use crate::medical::wounds;
use crate::mood::MoodEvent;
use crate::status_effects::{self, Incap, Timed};
use crate::zone::BodyZone;

pub const HELBITAL: &str = "/datum/reagent/medicine/c2/helbital";
pub const LIBITAL: &str = "/datum/reagent/medicine/c2/libital";
pub const PROBITAL: &str = "/datum/reagent/medicine/c2/probital";
pub const LENTURI: &str = "/datum/reagent/medicine/c2/lenturi";
pub const AIURI: &str = "/datum/reagent/medicine/c2/aiuri";
pub const HERCURI: &str = "/datum/reagent/medicine/c2/hercuri";
pub const TIRIMOL: &str = "/datum/reagent/medicine/c2/tirimol";
pub const SEIVER: &str = "/datum/reagent/medicine/c2/seiver";
pub const MULTIVER: &str = "/datum/reagent/medicine/c2/multiver";
pub const SYRINIVER: &str = "/datum/reagent/medicine/c2/syriniver";
pub const MUSIVER: &str = "/datum/reagent/medicine/c2/musiver";
pub const SYNTHFLESH: &str = "/datum/reagent/medicine/c2/synthflesh";
pub const PENTHRITE: &str = "/datum/reagent/medicine/c2/penthrite";
const METAFACTOR: &str = "/datum/reagent/medicine/metafactor";

/// The c2 medicines with an `on_mob_metabolize`, `on_mob_end_metabolize` or `on_mob_delete`.
const TRACKED: [&str; 5] = [HELBITAL, TIRIMOL, SEIVER, MUSIVER, PENTHRITE];
const ALL: [&str; 13] = [
    HELBITAL, LIBITAL, PROBITAL, LENTURI, AIURI, HERCURI, TIRIMOL, SEIVER, MULTIVER, SYRINIVER,
    MUSIVER, SYNTHFLESH, PENTHRITE,
];

const TEMPERATURE_DAMAGE_COEFFICIENT: f32 = 1.5;
const T0C: f32 = 273.15;
const UNHUSK_DAMAGE_THRESHOLD: f32 = 50.0;
const SYNTHFLESH_UNHUSK_AMOUNT: f32 = 60.0;
const SYNTHFLESH_UNHUSK_MAX: f32 = 100.0;
/// The `TIMER_COOLDOWN_START` of synthflesh too thin to unhusk by touch.
const SYNTHFLESH_TOUCH_CD: f64 = 16.0;
/// helbital's `tgui_alert` timeout, and `1.1 MINUTES` past which its answer is ignored.
const JANKEN_SECS: f64 = 60.0;
const JANKEN_LATE: f64 = 66.0;
/// tirimol's `drowsycd`: the first burst after 15 s, then every 45 s.
const TIRIMOL_FIRST: f64 = 15.0;
const TIRIMOL_EVERY: f64 = 45.0;

/// `/datum/mood_event/painful_medicine` (BandaStation's text).
const PAINFUL_MEDICINE: MoodEvent = MoodEvent {
    id: "painful_medicine",
    description: "Медицина может и сделает мне лучше, но сейчас она чертовски жжёт.",
    mood_change: -5.0,
    timeout: 60.0,
    hidden: false,
};

/// The vars of the c2 medicine datums in a mob's blood (tg keeps them on the reagent): which
/// ran their `on_mob_metabolize` (with the `current_cycle` they last had), and their state.
/// `crate::chem` keeps metabolizing a mob with it, so the endings run.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct C2Active {
    pub reagents: Vec<(&'static str, u32)>,
    /// helbital's `helbent` (it cursed) and `reaping` (a janken is on).
    pub helbent: bool,
    pub reaping: bool,
    /// tirimol's `drowsycd` (game time), unset until its first tick.
    pub drowsy_at: Option<f64>,
    /// seiver's `rads_heal_threshold`.
    pub rads_heal_threshold: f32,
    /// musiver's overdose gave the muscle weakness trauma.
    pub muscle_trauma: bool,
    /// penthrite's `TRAIT_STABLEHEART` (an overdose takes it alone) and `TRAIT_NOSOFTCRIT`,
    /// `TRAIT_NOHARDCRIT`, `TRAIT_NOCRITDAMAGE`.
    pub stable_heart: bool,
    pub crit_traits: bool,
}

/// helbital's janken `tgui_alert`, on the prompt entity.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct JankenPrompt {
    pub mob: Entity,
    pub asked_at: f64,
}

/// When synthflesh too thin to unhusk may say so again by touch (game time).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SynthfleshTouchCd(pub f64);

pub(crate) fn build(app: &mut App) {
    app.add_systems(
        Update,
        janken_answers
            .after(PromptSystems::Answer)
            .in_set(UiSystems::Handle),
    );
}

/// penthrite's `TRAIT_STABLEHEART` (`crate::medical::bioware::stable_heart`).
pub fn stable_heart(world: &World, mob: Entity) -> bool {
    world.get::<C2Active>(mob).is_some_and(|s| s.stable_heart)
}

/// penthrite's `TRAIT_NOSOFTCRIT`, `TRAIT_NOHARDCRIT` (`crate::medical::traumas::refresh`) and
/// `TRAIT_NOCRITDAMAGE` (`crate::species::has_trait`).
pub fn crit_traits(world: &World, mob: Entity) -> bool {
    world.get::<C2Active>(mob).is_some_and(|s| s.crit_traits)
}

fn now(world: &World) -> f64 {
    world.resource::<Time>().elapsed_secs_f64()
}

fn prob(world: &mut World, percent: f32, secs: f32) -> bool {
    let mut rng = world.get_resource_or_init::<CombatRng>();
    wounds::spt_prob(&mut rng, percent, secs)
}

fn rand(world: &mut World, low: u32, high: u32) -> u32 {
    world.get_resource_or_init::<CombatRng>().range(low, high)
}

fn hurt(world: &mut World, mob: Entity, kind: DamageType, amount: f32) {
    crate::mobs::defense::hurt(world, mob, kind, amount, None);
}

/// `adjust_organ_loss(slot, amount, required_organ_flag = ORGAN_ORGANIC)`.
fn organ(world: &mut World, mob: Entity, slot: Slot, amount: f32) {
    if organs::state(world, mob, slot).is_some_and(|o| !o.robotic) {
        organs::adjust_organ_loss(world, mob, slot, amount);
    }
}

/// DM `round(value, 0.1)`.
fn round_tenth(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

fn state(world: &World, mob: Entity) -> C2Active {
    world.get::<C2Active>(mob).cloned().unwrap_or_default()
}

fn set_state(world: &mut World, mob: Entity, state: C2Active) {
    if world.get::<C2Active>(mob) != Some(&state) {
        world.entity_mut(mob).insert(state);
    }
}

fn edit(world: &mut World, mob: Entity, f: impl FnOnce(&mut C2Active)) {
    let mut s = state(world, mob);
    f(&mut s);
    set_state(world, mob, s);
}

/// `adjust_bodytemperature(body, min_temp)` and, for a human, `adjust_coretemperature(core,
/// min_temp)`.
fn chill(world: &mut World, mob: Entity, body: f32, core: Option<f32>, min: f64) {
    let human = world.get::<crate::human::HumanLook>(mob).is_some();
    if let Some(mut r) = world.get_mut::<Respiration>(mob) {
        if r.bodytemperature >= min {
            r.bodytemperature = (r.bodytemperature + f64::from(body)).max(min);
        }
        if human && let Some(core) = core {
            r.coretemperature = (r.coretemperature + f64::from(core)).max(min);
        }
    }
}

/// `adjust_fire_stacks(-by)`: nothing to lower without stacks.
fn lower_fire_stacks(world: &mut World, mob: Entity, by: f32) {
    if world.get::<crate::fire::FireStacks>(mob).is_some() {
        crate::fire::adjust_fire_stacks(world, mob, -by);
    }
}

/// Removes `amount` of every blood reagent but syriniver and musiver (`issyrinormusc`),
/// scaled by its `purge_multiplier` when asked.
fn drain_others(world: &mut World, chem: &Chemistry, mob: Entity, amount: f32, purge: bool) {
    let Some(mut m) = world.get_mut::<MobReagents>(mob) else {
        return;
    };
    let others: Vec<(ReagentId, f32)> = m
        .blood
        .reagents
        .iter()
        .filter(|r| !chem.is_type(r.id, SYRINIVER) && !chem.is_type(r.id, MUSIVER))
        .map(|r| (r.id, chem.def(r.id).purge_multiplier))
        .collect();
    for (id, multiplier) in others {
        let by = if purge { multiplier } else { 1.0 };
        m.blood.remove_reagent(id, amount * by);
    }
}

fn add_blood(world: &mut World, chem: &Chemistry, mob: Entity, path: &str, amount: f32) {
    let Some(id) = chem.id(path) else {
        return;
    };
    if let Some(mut m) = world.get_mut::<MobReagents>(mob) {
        let temp = m.blood.chem_temp;
        m.blood
            .add_reagent(chem, id, amount, temp, None, None, false, false);
    }
}

fn remove_blood(world: &mut World, chem: &Chemistry, mob: Entity, path: &str, amount: f32) {
    let Some(id) = chem.id(path) else {
        return;
    };
    if let Some(mut m) = world.get_mut::<MobReagents>(mob) {
        m.blood.remove_reagent(id, amount);
    }
}

/// The `on_mob_life` and `overdose_process` of the c2 medicines metabolized this tick, then
/// the endings of those gone from the blood.
// Cost: every 2 s per mob with reagents, one lookup per metabolized reagent.
pub fn metabolized(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    list: &[Metabolized],
    secs: f32,
) {
    for m in list {
        let def = chem.def(m.id);
        let Some(&path) = ALL.iter().find(|p| **p == def.path) else {
            continue;
        };
        let purity = m.creation_purity / def.purity;
        if TRACKED.contains(&path) {
            start(world, mob, path, m.current_cycle);
        }
        if m.overdose_started && path == MUSIVER {
            musiver_overdose_start(world, mob);
        }
        if m.overdosed {
            overdose(world, chem, mob, path, m.ratio, secs);
        }
        life(world, chem, mob, path, m, purity, secs);
    }
    end_gone(world, mob);
}

/// `on_mob_metabolize` once, then the cycle count kept for the endings.
fn start(world: &mut World, mob: Entity, path: &'static str, cycle: u32) {
    let mut s = state(world, mob);
    if let Some(entry) = s.reagents.iter_mut().find(|(p, _)| *p == path) {
        entry.1 = cycle;
        set_state(world, mob, s);
        return;
    }
    s.reagents.push((path, cycle));
    match path {
        SEIVER => {
            // `rand(rads_heal_threshold - 50, rads_heal_threshold + 50)` of the initial 100.
            s.rads_heal_threshold = rand(world, 50, 150) as f32;
        }
        PENTHRITE => {
            s.stable_heart = true;
            s.crit_traits = true;
            set_state(world, mob, s);
            if let Some(mut alerts) = world.get_mut::<Alerts>(mob) {
                alerts.throw(AlertCategory::Penthrite, "template", 0);
            }
            crate::medical::traumas::refresh(world, mob);
            return;
        }
        _ => {}
    }
    set_state(world, mob, s);
}

/// `on_mob_end_metabolize` and `on_mob_delete` of the tracked medicines no longer in the blood.
fn end_gone(world: &mut World, mob: Entity) {
    let Some(s) = world.get::<C2Active>(mob).cloned() else {
        return;
    };
    let (gone, left): (Vec<_>, Vec<_>) = s
        .reagents
        .iter()
        .copied()
        .partition(|(p, _)| blood_amount(world, mob, p) <= 0.0);
    if gone.is_empty() {
        return;
    }
    edit(world, mob, |s| s.reagents = left);
    for (path, cycle) in gone {
        match path {
            HELBITAL => {
                if cycle >= 50 {
                    tell_mob(
                        world,
                        mob,
                        Span::Warning,
                        "You feel a sense of heavy dread and grave misfortune settle in as the \
                         substance leaves your body.",
                    );
                }
                if state(world, mob).helbent {
                    world
                        .entity_mut(mob)
                        .remove::<crate::curses::NecropolisCurse>();
                }
                edit(world, mob, |s| {
                    s.helbent = false;
                    s.reaping = false;
                });
            }
            TIRIMOL => {
                if cycle > 21 {
                    status_effects::apply(world, mob, Incap::Sleeping, 10.0);
                }
                edit(world, mob, |s| s.drowsy_at = None);
            }
            MUSIVER => {
                if state(world, mob).muscle_trauma {
                    if let Some(brain) = organs::organ(world, mob, Slot::Brain) {
                        crate::medical::traumas::remove_kind(
                            world,
                            brain,
                            crate::medical::traumas::Kind::MuscleWeakness,
                        );
                    }
                    edit(world, mob, |s| s.muscle_trauma = false);
                }
            }
            PENTHRITE => {
                if let Some(mut alerts) = world.get_mut::<Alerts>(mob) {
                    alerts.clear(AlertCategory::Penthrite);
                }
                edit(world, mob, |s| {
                    s.stable_heart = false;
                    s.crit_traits = false;
                });
                crate::medical::traumas::refresh(world, mob);
            }
            _ => {}
        }
    }
    if world
        .get::<C2Active>(mob)
        .is_some_and(|s| s.reagents.is_empty())
    {
        world.entity_mut(mob).remove::<C2Active>();
    }
}

/// `musiver/overdose_start`: an absolute muscle weakness (none if the brain has one already).
fn musiver_overdose_start(world: &mut World, mob: Entity) {
    let Some(brain) = organs::organ(world, mob, Slot::Brain) else {
        return;
    };
    if crate::medical::traumas::gain(
        world,
        brain,
        crate::medical::traumas::Kind::MuscleWeakness,
        Some(crate::medical::traumas::Resilience::Absolute),
    ) {
        edit(world, mob, |s| s.muscle_trauma = true);
    }
}

fn overdose(world: &mut World, chem: &Chemistry, mob: Entity, path: &str, r: f32, secs: f32) {
    match path {
        HELBITAL => {
            if !state(world, mob).helbent {
                crate::curses::apply_necropolis_curse(
                    world,
                    mob,
                    Some(crate::curses::CURSE_WASTING | crate::curses::CURSE_BLINDING),
                );
                edit(world, mob, |s| s.helbent = true);
            }
        }
        PROBITAL => {
            status_effects::adjust_stamina(world, mob, 3.0 * r * secs);
            let stamina = stamina_loss(world, mob);
            if stamina >= 80.0 {
                status_effects::adjust_timed(world, mob, Timed::Drowsiness, 2.0 * r * secs, None);
            }
            if stamina >= 100.0 {
                tell_mob(
                    world,
                    mob,
                    Span::Warning,
                    "You feel more tired than you usually do, perhaps if you rest your eyes for a \
                     bit...",
                );
                status_effects::adjust_stamina(world, mob, -100.0);
                status_effects::apply(world, mob, Incap::Sleeping, 10.0);
            }
        }
        HERCURI => {
            let cold = -10.0 * TEMPERATURE_DAMAGE_COEFFICIENT * r * secs;
            chill(world, mob, cold, Some(cold), 50.0);
        }
        SYRINIVER => {
            organ(world, mob, Slot::Liver, r * secs);
            crate::medical::stomach::adjust_disgust(world, mob, 2.0 * r * secs);
            add_blood(world, chem, mob, MUSIVER, 0.15 * r * secs);
        }
        MUSIVER => {
            organ(world, mob, Slot::Liver, 3.0 * r * secs);
            crate::medical::stomach::adjust_disgust(world, mob, 6.0 * r * secs);
        }
        PENTHRITE => {
            edit(world, mob, |s| s.stable_heart = false);
            status_effects::adjust_stamina(world, mob, 10.0 * r * secs);
            organ(world, mob, Slot::Heart, 10.0 * r * secs);
            organs::set_heartattack(world, mob, true);
        }
        _ => {}
    }
}

fn stamina_loss(world: &World, mob: Entity) -> f32 {
    world
        .get::<status_effects::StatusEffects>(mob)
        .map_or(0.0, |e| e.stamina)
}

fn life(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    path: &str,
    m: &Metabolized,
    purity: f32,
    secs: f32,
) {
    let r = m.ratio;
    match path {
        HELBITAL => helbital(world, mob, purity, r, secs),
        LIBITAL => organ(world, mob, Slot::Liver, 0.3 * r * secs),
        PROBITAL => {
            hurt(world, mob, DamageType::Brute, -3.0 * r * purity * secs);
            let sleepy = match stamina_loss(world, mob).round() as i32 {
                10..=40 => 3.0,
                41..=60 => 2.5,
                61..=200 => 2.0,
                _ => 3.5,
            };
            status_effects::adjust_stamina(world, mob, sleepy * r * secs);
        }
        LENTURI => {
            hurt(world, mob, DamageType::Burn, -3.75 * r * purity * secs);
            organ(world, mob, Slot::Stomach, 0.4 * r * secs);
        }
        AIURI => organ(world, mob, Slot::Eyes, 0.25 * r * secs),
        HERCURI => {
            let burn = world.get::<Health>(mob).map_or(0.0, |h| h.burn);
            let heal = if burn > 50.0 { 3.0 } else { 2.25 };
            hurt(world, mob, DamageType::Burn, -heal * r * secs * purity);
            let k = TEMPERATURE_DAMAGE_COEFFICIENT * r * secs;
            let body = -(rand(world, 5, 25) as f32) * k;
            let core = -(rand(world, 5, 25) as f32) * k;
            chill(world, mob, body, Some(core), 50.0);
            if let Some(mut reagents) = world.get_mut::<MobReagents>(mob) {
                // A holder below 0 K means nothing.
                reagents.blood.chem_temp = (reagents.blood.chem_temp - 10.0 * r * secs).max(0.0);
            }
            lower_fire_stacks(world, mob, r * secs);
        }
        TIRIMOL => {
            hurt(world, mob, DamageType::Oxy, -4.5 * r * secs * purity);
            status_effects::adjust_stamina(world, mob, 2.0 * r * secs);
            let now = now(world);
            match state(world, mob).drowsy_at {
                Some(at) if now >= at => {
                    status_effects::adjust_timed(world, mob, Timed::Drowsiness, 20.0, None);
                    edit(world, mob, |s| s.drowsy_at = Some(now + TIRIMOL_EVERY));
                }
                Some(_) => {}
                None => edit(world, mob, |s| s.drowsy_at = Some(now + TIRIMOL_FIRST)),
            }
        }
        SEIVER => seiver(world, mob, purity, r, secs),
        MULTIVER => organ(world, mob, Slot::Lungs, 0.5 * r * secs),
        SYRINIVER => {
            organ(world, mob, Slot::Liver, 0.54 * r * secs);
            hurt(world, mob, DamageType::Tox, -1.34 * r * secs);
            drain_others(world, chem, mob, 0.27 * r * secs, false);
        }
        MUSIVER => {
            organ(world, mob, Slot::Liver, 0.2 * r * secs);
            hurt(world, mob, DamageType::Tox, -3.0 * purity * r * secs);
            drain_others(world, chem, mob, 0.4 * r * secs, true);
        }
        PENTHRITE => penthrite(world, chem, mob, m, purity, secs),
        _ => {}
    }
}

fn helbital(world: &mut World, mob: Entity, purity: f32, r: f32, secs: f32) {
    let (Some(health), Some(&stat)) = (world.get::<Health>(mob), world.get::<Stat>(mob)) else {
        return;
    };
    let death_is_coming = (health.tox + health.oxy + health.burn + health.brute) * purity;
    let (heal, good) = match stat {
        Stat::Conscious => {
            hurt(world, mob, DamageType::Oxy, 2.0 * r * secs);
            ((death_is_coming / 20.0).max(3.0), false)
        }
        Stat::SoftCrit => {
            hurt(world, mob, DamageType::Oxy, r * secs);
            (round_tenth(death_is_coming / 13.0), true)
        }
        _ => (round_tenth(death_is_coming / 10.0), true),
    };
    hurt(world, mob, DamageType::Brute, -heal * r * secs);
    if good && !state(world, mob).reaping && prob(world, 0.005, secs) {
        janken(world, mob);
    }
}

/// helbital's game of rock-paper-scissors with death.
fn janken(world: &mut World, mob: Entity) {
    let name = name_of(world, mob);
    let text = format!("{name} has entered a game of rock-paper-scissors with death!");
    for ghost in crate::ghost_poll::ghosts(world) {
        tell_mob(world, ghost, Span::Notice, &text);
    }
    crate::curses::apply_necropolis_curse(world, mob, Some(crate::curses::CURSE_BLINDING));
    edit(world, mob, |s| {
        s.reaping = true;
        s.helbent = true;
    });
    tell_mob(
        world,
        mob,
        Span::Warning,
        "Malevolent spirits appear before you, bartering your life in a 'friendly' game of rock, \
         paper, scissors. Which do you choose?",
    );
    let Some(client) = world.get::<crate::server::PlayerMob>(mob).map(|p| p.client) else {
        // `tgui_alert` without a client answers nothing at once.
        janken_result(world, mob, now(world), false);
        return;
    };
    let ask = Ask::new(
        client,
        mob,
        "Rock Paper Scissors",
        "Janken Time! You have 60 Seconds to Choose!",
        PromptKind::Alert {
            buttons: vec!["rock".into(), "paper".into(), "scissors".into()],
            autofocus: true,
        },
    )
    .timeout(JANKEN_SECS);
    let prompt = ask_world(world, ask);
    let asked_at = now(world);
    world
        .entity_mut(prompt)
        .insert(JankenPrompt { mob, asked_at });
}

fn janken_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, bool)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.answer.is_some()))
        .collect();
    for (prompt, chose) in pending {
        let Some(j) = world.get::<JankenPrompt>(prompt).copied() else {
            continue;
        };
        janken_result(world, j.mob, j.asked_at, chose);
    }
}

fn set_reaping(world: &mut World, mob: Entity, reaping: bool) {
    if world.get::<C2Active>(mob).is_some() {
        edit(world, mob, |s| s.reaping = reaping);
    }
}

fn janken_result(world: &mut World, mob: Entity, asked_at: f64, chose: bool) {
    if world.get::<Health>(mob).is_none() {
        return;
    }
    // "good job, you ruined it".
    if asked_at + JANKEN_LATE < now(world) {
        set_reaping(world, mob, false);
        return;
    }
    if !chose {
        tell_mob(
            world,
            mob,
            Span::Warning,
            "You decide to not press your luck, but the spirits remain... hopefully they'll go \
             away soon.",
        );
        set_reaping(world, mob, false);
        return;
    }
    match rand(world, 1, 3) {
        1 => {
            tell_mob(
                world,
                mob,
                Span::Warning,
                "You tie, and the malevolent spirits disappear... for now.",
            );
            set_reaping(world, mob, false);
        }
        2 => {
            tell_mob(
                world,
                mob,
                Span::Warning,
                "You lose, and the malevolent spirits smirk eerily as they surround your body.",
            );
            info!("{mob} has lost rock paper scissors with the grim reaper and been dusted");
            crate::health::dust(world, mob);
        }
        _ => {
            tell_mob(
                world,
                mob,
                Span::Warning,
                "You win, and the malevolent spirits fade away as well as your wounds.",
            );
            // `revive(HEAL_ALL & ~HEAL_REFRESH_ORGANS)`, then `del_reagent`.
            crate::spells::effects::full_heal(world, mob);
            if let Some(chem) = world
                .get_resource::<crate::chem::Chem>()
                .map(|c| c.0.clone())
            {
                remove_blood(world, &chem, mob, HELBITAL, f32::MAX);
            }
        }
    }
}

fn seiver(world: &mut World, mob: Entity, purity: f32, r: f32, secs: f32) {
    let temp = world
        .get::<MobReagents>(mob)
        .map_or(0.0, |m| m.blood.chem_temp)
        .min(1000.0);
    let chemtemp = if temp == 0.0 { T0C } else { temp };
    let mut healypoints = 0.0;
    // "you're hot".
    let toxcalc = round_tenth(5.0 + (chemtemp - 1000.0) / 175.0).min(5.0) * r * secs * purity;
    if toxcalc > 0.0 {
        hurt(world, mob, DamageType::Tox, -toxcalc);
        healypoints += toxcalc;
    }
    // "and you're cold".
    let mut radcalc = round_tenth((T0C - chemtemp) / 6.0) * r * secs;
    if radcalc > 0.0 && crate::radiation::is_irradiated(world, mob) {
        radcalc *= purity;
        let threshold = state(world, mob).rads_heal_threshold;
        if chemtemp < threshold * 0.1 {
            hurt(world, mob, DamageType::Tox, -radcalc * 0.9);
        } else if chemtemp < threshold {
            hurt(world, mob, DamageType::Tox, -radcalc * 0.75);
        }
        healypoints += radcalc / 5.0;
    }
    organ(world, mob, Slot::Heart, round_tenth(healypoints) / 5.0);
}

fn penthrite(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    m: &Metabolized,
    purity: f32,
    secs: f32,
) {
    let r = m.ratio;
    organ(world, mob, Slot::Stomach, 0.25 * r * secs);
    // `crit_threshold + HEALTH_THRESHOLD_FULLCRIT * (2 * purity)`: "we cannot save someone
    // below our lowered crit threshold".
    let floor = HEALTH_THRESHOLD_CRIT + HEALTH_THRESHOLD_FULLCRIT * 2.0 * purity;
    // tg reads `health` before `updatehealth`: the same value for both checks.
    let Some(health) = world.get::<Health>(mob).map(Health::health) else {
        return;
    };
    if health <= HEALTH_THRESHOLD_CRIT && health > floor {
        for (kind, amount) in [
            (DamageType::Tox, -2.0),
            (DamageType::Brute, -2.0),
            (DamageType::Burn, -2.0),
            (DamageType::Oxy, -6.0),
        ] {
            hurt(world, mob, kind, amount * r * secs);
        }
        if let Some(mut resp) = world.get_mut::<Respiration>(mob)
            && resp.losebreath != 0.0
        {
            resp.losebreath = 0.0;
        }
        // "your heart is barely keeping up!"
        organ(world, mob, Slot::Heart, (m.held / 10.0).max(1.0) * r * secs);
        let jitter = rand(world, 0, 4) as f32 * r * secs;
        status_effects::set_timed(world, mob, Timed::Jitter, jitter, true);
        let dizzy = rand(world, 0, 4) as f32 * r * secs;
        status_effects::set_timed(world, mob, Timed::Dizziness, dizzy, true);
        if prob(world, 18.0, secs) {
            tell_mob(
                world,
                mob,
                Span::Danger,
                "Your body is trying to give up, but your heart is still beating!",
            );
        }
    }
    if health <= floor {
        edit(world, mob, |s| {
            s.stable_heart = false;
            s.crit_traits = false;
        });
        crate::medical::traumas::refresh(world, mob);
        tell_mob(
            world,
            mob,
            Span::Danger,
            "You feel something rupturing inside your chest!",
        );
        if !crate::medical::surgery::analgesia(world, mob) {
            crate::speech::run_emote(world, mob, "scream");
        }
        organs::set_heartattack(world, mob, true);
        // `volume = 0`.
        remove_blood(world, chem, mob, PENTHRITE, f32::MAX);
    }
}

/// The `expose_mob` of the c2 medicines on a living `mob` (`crate::janitor::expose_by`).
#[allow(clippy::too_many_arguments)]
pub fn expose(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    id: ReagentId,
    creation_purity: f32,
    volume: f32,
    methods: u32,
    touch_protection: f32,
) {
    use crate::janitor::{INGEST, INJECT, PATCH, TOUCH, VAPOR};
    // `iscarbon`.
    if world.get::<MobReagents>(mob).is_none() {
        return;
    }
    let def = chem.def(id);
    let purity = creation_purity / def.purity;
    match def.path.as_str() {
        PROBITAL if methods & INGEST != 0 => {
            remove_blood(world, chem, mob, PROBITAL, volume * 0.05);
            add_blood(world, chem, mob, METAFACTOR, volume * 0.25);
        }
        SYRINIVER if methods & INJECT != 0 => {
            // "prevents cheesing with ultralow doses".
            if volume >= 0.4 {
                hurt(world, mob, DamageType::Tox, -1.5 * volume.min(2.0) * purity);
            }
            let Some(liver) = organs::state(world, mob, Slot::Liver) else {
                return;
            };
            if liver.failing {
                return;
            }
            // "the more damaged the liver the worse we metabolize".
            let conversion = volume * ((100.0 - liver.damage).min(80.0) / 100.0) * purity;
            remove_blood(world, chem, mob, SYRINIVER, conversion);
            add_blood(world, chem, mob, MUSIVER, conversion);
        }
        HERCURI if methods & VAPOR != 0 => {
            chill(
                world,
                mob,
                -volume * TEMPERATURE_DAMAGE_COEFFICIENT,
                None,
                50.0,
            );
            lower_fire_stacks(world, mob, volume / 2.0);
            if volume >= def.metabolization_rate {
                crate::fire::extinguish_mob(world, mob);
            }
        }
        SYNTHFLESH if methods & (PATCH | TOUCH | VAPOR) != 0 => {
            synthflesh(
                world,
                chem,
                mob,
                creation_purity,
                volume,
                methods,
                touch_protection,
            );
        }
        _ => {}
    }
}

fn synthflesh(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    creation_purity: f32,
    volume: f32,
    methods: u32,
    touch_protection: f32,
) {
    let interference = 1.0 - touch_protection;
    if interference <= 0.0 {
        return;
    }
    let Some(before) = world.get::<Health>(mob).cloned() else {
        return;
    };
    hurt(world, mob, DamageType::Brute, -1.25 * volume * interference);
    hurt(world, mob, DamageType::Burn, -1.25 * volume * interference);
    let after = world.get::<Health>(mob).cloned().unwrap_or_default();
    let harmies = (before.brute - after.brute).clamp(0.0, before.brute);
    let burnies = (before.burn - after.burn).clamp(0.0, before.burn);
    synthflesh_wounds(world, mob, volume);
    let healed = harmies + burnies;
    // 0.5 - 0.75.
    hurt(
        world,
        mob,
        DamageType::Tox,
        healed * (0.5 + 0.25 * (1.0 - creation_purity)),
    );
    let updated = healed > 0.0;
    // A patch speaks once per `PATCH_MESSAGE_COOLDOWN` (`crate::chem::QuietExpose`).
    let show = world.get::<crate::chem::QuietExpose>(mob).is_none();
    let name = name_of(world, mob);
    if updated && show {
        let text = format!("A rubbery liquid partially coats {name}'s burns.");
        visible(world, mob, &text, &text, Span::Notice);
        if world.get::<Stat>(mob) != Some(&Stat::Dead) {
            tell_mob(
                world,
                mob,
                Span::Danger,
                "You feel your burns and bruises healing! It stings like hell!",
            );
            crate::mood::add_event(world, mob, "painful_medicine", &PAINFUL_MEDICINE);
        }
    }
    // "don't unhusk non husked mobs".
    if world.get::<crate::death::BurnHusk>(mob).is_none() {
        return;
    }
    let burn = world.get::<Health>(mob).map_or(0.0, |h| h.burn);
    if burn > UNHUSK_DAMAGE_THRESHOLD {
        if show && !updated {
            let text = format!(
                "The liquid fails to properly stick on {name}. {name}'s burns need to be repaired \
                 first!"
            );
            visible(world, mob, &text, &text, Span::Warning);
        }
        return;
    }
    let (mut current_volume, mut current_purity) = chem
        .id(SYNTHFLESH)
        .and_then(|id| {
            world
                .get::<MobReagents>(mob)
                .and_then(|m| m.blood.has(id).map(|r| (r.volume, r.purity)))
        })
        .unwrap_or((0.0, 0.0));
    // Touch does not put it into the blood: both volumes count.
    if methods & crate::janitor::TOUCH != 0 {
        current_purity = if current_volume > 0.0 {
            (current_volume * current_purity + volume * creation_purity) / (current_volume + volume)
        } else {
            creation_purity
        };
        current_volume += volume;
    }
    if current_volume >= SYNTHFLESH_UNHUSK_MAX
        || current_volume * current_purity >= SYNTHFLESH_UNHUSK_AMOUNT
    {
        crate::death::cure_husk(world, mob, true);
        // "it won't do anything in their blood".
        remove_blood(world, chem, mob, SYNTHFLESH, current_volume);
        let text = format!("A rubbery liquid coats {name}'s burns. {name} looks a lot healthier!");
        visible(world, mob, &text, &text, Span::Notice);
    } else if show && !updated {
        if methods & crate::janitor::TOUCH != 0 {
            // "if they are laying in a pool of synthflesh".
            let now = now(world);
            if world
                .get::<SynthfleshTouchCd>(mob)
                .is_some_and(|cd| now < cd.0)
            {
                return;
            }
            world
                .entity_mut(mob)
                .insert(SynthfleshTouchCd(now + SYNTHFLESH_TOUCH_CD));
            let text = format!(
                "The liquid fails to properly stick on {name}. There isn't enough to unhusk!"
            );
            visible(world, mob, &text, &text, Span::BoldNotice);
        } else {
            let text = format!(
                "A rubbery liquid partially mends {name}... It seems more is required to fully \
                 unhusk!"
            );
            visible(world, mob, &text, &text, Span::Notice);
        }
    }
}

/// `on_synthflesh` of every wound: burns regenerate flesh, cuts and holes bleed less.
fn synthflesh_wounds(world: &mut World, mob: Entity, volume: f32) {
    let Some(mut limbs) = world.get::<wounds::Limbs>(mob).cloned() else {
        return;
    };
    let mut told = Vec::new();
    for zone in BodyZone::ALL {
        let limb = limbs.limb_mut(zone);
        // Backwards: a closed or demoted wound only moves those after it.
        for i in (0..limb.wounds.len()).rev() {
            if i >= limb.wounds.len() {
                continue;
            }
            match limb.wounds[i].def().series {
                // "20u patch will heal 10 flesh standard".
                wounds::Series::Burn => limb.wounds[i].flesh_healing += volume * 0.5,
                wounds::Series::Slash => {
                    wounds::adjust_slash(limb, i, -0.075 * volume, zone, &mut told);
                }
                wounds::Series::Pierce => {
                    wounds::adjust_pierce(limb, i, -0.025 * volume);
                }
                wounds::Series::Bone => {}
            }
        }
    }
    if world.get::<wounds::Limbs>(mob) != Some(&limbs) {
        world.entity_mut(mob).insert(limbs);
    }
    for effect in told {
        if let wounds::TickEffect::Tell(span, text) = effect {
            tell_mob(world, mob, span, &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_reagents::{ChemData, ReagentDef};
    use std::sync::Arc;

    fn def(path: &str, overdose: f32) -> ReagentDef {
        ReagentDef {
            path: path.into(),
            name: String::new(),
            description: String::new(),
            color: "#000000".into(),
            taste_description: String::new(),
            taste_mult: 1.0,
            metabolization_rate: 0.1,
            overdose_threshold: overdose,
            ph: 7.0,
            specific_heat: 200.0,
            chemical_flags: 0,
            purity: 0.75,
            creation_purity: 0.75,
            inverse_chem: None,
            inverse_chem_val: 0.0,
            purge_multiplier: 1.0,
            toxpwr: 0.0,
            health_required: 0.0,
            liver_tolerance_multiplier: 1.0,
            liver_damage_multiplier: 1.0,
            silent_toxin: false,
            boozepwr: 0.0,
            brute_heal: 0.0,
            nutriment_factor: 0.0,
            penetrates_skin: 0,
            default_container: String::new(),
            addiction_types: Vec::new(),
        }
    }

    fn setup(paths: &[&str]) -> (World, Chemistry, Entity) {
        let chem = Chemistry::new(ChemData {
            reagents: paths.iter().map(|p| def(p, 0.0)).collect(),
            ..Default::default()
        });
        let mut world = World::new();
        world.init_resource::<Time>();
        world.insert_resource(crate::chem::Chem(Arc::new(chem.clone())));
        let mob = world
            .spawn((
                Health::default(),
                Stat::Conscious,
                MobReagents {
                    blood: crate::chem::mob_holder(),
                    stomach: crate::chem::mob_holder(),
                    drunk: 0.0,
                },
            ))
            .id();
        (world, chem, mob)
    }

    fn tick(id: ReagentId, held: f32, cycle: u32) -> Metabolized {
        Metabolized {
            id,
            volume: 0.2,
            ratio: 1.0,
            overdosed: false,
            overdose_started: false,
            current_cycle: cycle,
            creation_purity: 0.75,
            held,
        }
    }

    fn put(world: &mut World, chem: &Chemistry, mob: Entity, id: ReagentId, amount: f32) {
        let mut m = world.get_mut::<MobReagents>(mob).unwrap();
        m.blood
            .add_reagent(chem, id, amount, 310.0, None, None, true, false);
    }

    #[test]
    fn helbital_heals_by_how_close_to_death() {
        let (mut world, chem, mob) = setup(&[HELBITAL]);
        hurt(&mut world, mob, DamageType::Brute, 30.0);
        hurt(&mut world, mob, DamageType::Tox, 100.0);
        world.entity_mut(mob).insert(Stat::SoftCrit);
        put(&mut world, &chem, mob, 0, 5.0);
        metabolized(&mut world, &chem, mob, &[tick(0, 5.0, 1)], 2.0);
        let h = world.get::<Health>(mob).unwrap();
        // round(130 / 13, 0.1) * 2 s healed, 1 * 2 s of oxygen.
        assert!((h.brute - 10.0).abs() < 1e-3, "{}", h.brute);
        assert!((h.oxy - 2.0).abs() < 1e-3, "{}", h.oxy);
        assert!(world.get::<C2Active>(mob).unwrap().reagents[0].0 == HELBITAL);
    }

    #[test]
    fn syriniver_injected_heals_toxins() {
        let (mut world, chem, mob) = setup(&[SYRINIVER, MUSIVER]);
        hurt(&mut world, mob, DamageType::Tox, 10.0);
        put(&mut world, &chem, mob, 0, 2.0);
        expose(
            &mut world,
            &chem,
            mob,
            0,
            0.75,
            2.0,
            crate::janitor::INJECT,
            0.0,
        );
        // -1.5 * min(2, 2) toxins; no organs modelled: no liver, no conversion.
        let tox = world.get::<Health>(mob).unwrap().tox;
        assert!((tox - 7.0).abs() < 1e-3, "{tox}");
        let m = world.get::<MobReagents>(mob).unwrap();
        assert_eq!(m.blood.amount(1), 0.0);
    }

    #[test]
    fn tirimol_sleeps_when_it_leaves_after_21_cycles() {
        let (mut world, chem, mob) = setup(&[TIRIMOL]);
        put(&mut world, &chem, mob, 0, 1.0);
        metabolized(&mut world, &chem, mob, &[tick(0, 1.0, 22)], 2.0);
        assert!(world.get::<C2Active>(mob).unwrap().drowsy_at.is_some());
        world.get_mut::<MobReagents>(mob).unwrap().blood = crate::chem::mob_holder();
        metabolized(&mut world, &chem, mob, &[], 2.0);
        assert!(world.get::<C2Active>(mob).is_none());
        let effects = world.get::<status_effects::StatusEffects>(mob).unwrap();
        assert_eq!(effects.remaining(Incap::Sleeping), 10.0);
    }

    #[test]
    fn penthrite_holds_the_crit_traits_while_in_the_blood() {
        let (mut world, chem, mob) = setup(&[PENTHRITE]);
        put(&mut world, &chem, mob, 0, 5.0);
        metabolized(&mut world, &chem, mob, &[tick(0, 5.0, 1)], 2.0);
        assert!(stable_heart(&world, mob) && crit_traits(&world, mob));
        let mut od = tick(0, 5.0, 2);
        od.overdosed = true;
        metabolized(&mut world, &chem, mob, &[od], 2.0);
        // The overdose takes the stable heart alone.
        assert!(!stable_heart(&world, mob) && crit_traits(&world, mob));
        world.get_mut::<MobReagents>(mob).unwrap().blood = crate::chem::mob_holder();
        metabolized(&mut world, &chem, mob, &[], 2.0);
        assert!(!crit_traits(&world, mob));
    }

    #[test]
    fn penthrite_bursts_the_heart_below_its_floor() {
        let (mut world, chem, mob) = setup(&[PENTHRITE]);
        hurt(&mut world, mob, DamageType::Tox, 170.0);
        put(&mut world, &chem, mob, 0, 5.0);
        // Health -70 is below `-60 * purity` (purity 1).
        metabolized(&mut world, &chem, mob, &[tick(0, 5.0, 1)], 2.0);
        assert!(!crit_traits(&world, mob));
        assert_eq!(world.get::<MobReagents>(mob).unwrap().blood.amount(0), 0.0);
    }

    #[test]
    fn seiver_heals_toxins_only_when_hot() {
        let (mut world, chem, mob) = setup(&[SEIVER]);
        hurt(&mut world, mob, DamageType::Tox, 20.0);
        put(&mut world, &chem, mob, 0, 5.0);
        world.get_mut::<MobReagents>(mob).unwrap().blood.chem_temp = 1000.0;
        metabolized(&mut world, &chem, mob, &[tick(0, 5.0, 1)], 2.0);
        // min(round(5 + 0, 0.1), 5) * 2 s.
        let tox = world.get::<Health>(mob).unwrap().tox;
        assert!((tox - 10.0).abs() < 1e-3, "{tox}");
        // `5 + (100 - 1000) / 175` rounds below 0.
        world.get_mut::<MobReagents>(mob).unwrap().blood.chem_temp = 100.0;
        metabolized(&mut world, &chem, mob, &[tick(0, 5.0, 2)], 2.0);
        assert!((world.get::<Health>(mob).unwrap().tox - 10.0).abs() < 1e-3);
    }

    #[test]
    fn synthflesh_heals_for_toxins() {
        let (mut world, chem, mob) = setup(&[SYNTHFLESH]);
        hurt(&mut world, mob, DamageType::Brute, 20.0);
        expose(
            &mut world,
            &chem,
            mob,
            0,
            1.0,
            10.0,
            crate::janitor::TOUCH,
            0.0,
        );
        let h = world.get::<Health>(mob).unwrap();
        // 12.5 brute healed, half of it in toxins (pure).
        assert!((h.brute - 7.5).abs() < 1e-3, "{}", h.brute);
        assert!((h.tox - 6.25).abs() < 1e-3, "{}", h.tox);
    }
}
