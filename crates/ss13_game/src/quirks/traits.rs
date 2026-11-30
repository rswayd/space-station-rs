//! The trait-like quirks: Fundamentally Evil, Gamer, Thanatorenasia and the trauma quirks.

use ss13_net::server::IntentReceived;
use ss13_shared::protocol::ClientIntent;

use super::*;

/// `HAS_TRAIT(mob, TRAIT_EVIL)`.
pub fn is_evil(world: &World, mob: Entity) -> bool {
    has(world, mob, Quirk::Evil)
}

/// `HAS_TRAIT(mob, TRAIT_ANOSMIA)`.
pub fn anosmic(world: &World, mob: Entity) -> bool {
    has(world, mob, Quirk::Anosmia)
}

/// `/mob/living/proc/won_game` (`COMSIG_MOB_WON_VIDEOGAME`): the Gamer's victory moodlet.
pub fn won_game(world: &mut World, mob: Entity) {
    if has(world, mob, Quirk::Gamer) {
        mood::add_event(world, mob, "gamer_won", &GAMER_WON_EVENT);
    }
}

/// `lost_game`: the Gamer's defeat moodlet and `gamer_moment`, a curse on the common channel.
pub fn lost_game(world: &mut World, mob: Entity) {
    if !has(world, mob, Quirk::Gamer) {
        return;
    }
    mood::add_event(world, mob, "gamer_lost", &GAMER_LOST_EVENT);
    let word = {
        let mut rng = world.get_resource_or_init::<CombatRng>();
        GAMER_CURSES[rng.range(0, GAMER_CURSES.len() as u32 - 1) as usize]
    };
    if let Some(client) = world.get::<PlayerMob>(mob).map(|p| p.client) {
        world.write_message(IntentReceived {
            client,
            intent: ClientIntent::Say(format!(";{word}!!")),
        });
    }
}

/// `played_game`: anyone's `gaming` moodlet; a Gamer's withdrawal ends and its 15 minutes
/// start again (`gamed`).
pub fn played_game(world: &mut World, mob: Entity) {
    mood::add_event(world, mob, "gaming", &GAMING_EVENT);
    if has(world, mob, Quirk::Gamer) {
        mood::clear_event(world, mob, "gamer_withdrawal");
        gamer_timer(world, mob);
    }
}

/// `gaming_withdrawal_timer = addtimer(enter_withdrawal, GAMING_WITHDRAWAL_TIME)`.
pub(super) fn gamer_timer(world: &mut World, mob: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    world
        .entity_mut(mob)
        .insert(GamerWithdrawal(now + GAMING_WITHDRAWAL_SECS));
}

/// `enter_withdrawal` once the timer runs out.
pub(super) fn gamer_withdrawal(world: &mut World, mob: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    if world
        .get::<GamerWithdrawal>(mob)
        .is_some_and(|w| now >= w.0)
    {
        world.entity_mut(mob).remove::<GamerWithdrawal>();
        mood::add_event(world, mob, "gamer_withdrawal", &GAMER_WITHDRAWAL_EVENT);
    }
}

/// `apply_heterochromatic_eyes`, or back to one colour with `None`.
pub(super) fn set_right_eye(world: &mut World, mob: Entity, color: Option<[u8; 3]>) {
    let changed = world
        .get_mut::<crate::human::HumanLook>(mob)
        .is_some_and(|mut look| {
            let changed = look.eye_color_right != color;
            if changed {
                look.eye_color_right = color;
            }
            changed
        });
    if changed {
        crate::inventory::refresh_look(world, mob);
    }
}

/// Touchy's `examinate_check` (`COMSIG_CLICK_SHIFT`): a holder examines only what is
/// `Adjacent`: next to it or on it.
// shortcut: every examine click is checked (tg: shift-click only, not the examine verb).
pub fn touchy_blocks(world: &World, examiner: Entity, target: Entity) -> bool {
    has(world, examiner, Quirk::Touchy)
        && target != examiner
        && crate::cargo::economy::holder_of(world, target) != Some(examiner)
        && !crate::storage::in_reach(world, examiner, target)
}

/// `brain_trauma` of a trauma quirk with `TRAUMA_RESILIENCE_ABSOLUTE`.
pub(super) fn gain_absolute(world: &mut World, mob: Entity, kind: Kind) {
    if let Some(brain) = organs::organ(world, mob, Slot::Brain) {
        traumas::gain(world, brain, kind, Some(Resilience::Absolute));
    }
}

/// `cure_trauma_type(type, TRAUMA_RESILIENCE_ABSOLUTE)`.
pub(super) fn cure_type(world: &mut World, mob: Entity, kind: Kind) {
    if let Some(brain) = organs::organ(world, mob, Slot::Brain) {
        traumas::remove_kind(world, brain, kind);
    }
}

/// `/datum/quirk/phobia/add`: the trauma of the chosen phobia; nothing without a client.
pub(super) fn phobia(world: &mut World, mob: Entity) {
    use crate::medical::phobia_data::PHOBIAS;
    let Some(choice) = choice(world, mob, "phobia") else {
        return;
    };
    if let Some(index) = PHOBIAS.iter().position(|p| p.key == choice) {
        gain_absolute(world, mob, Kind::Phobia(index));
    }
}

/// `death_dnr_poll/mob_died` (`COMSIG_LIVING_DNR`): the body that `ghost` gave up on waits for
/// a ghost to take it when revived. `revive_title`: the name and the job.
// shortcut: no special roles in the title, no orbit twitching, spawners menu entry, medical HUD
// status, formaldehyde block or brain-only waiting; add them with those systems.
pub fn on_dnr(world: &mut World, body: Entity) {
    if !has(world, body, Quirk::DnrPoll) {
        return;
    }
    let mut title = crate::security::name_of(world, body);
    let job = world.get::<crate::jobs::PlayerJob>(body).and_then(|j| {
        world
            .get_resource::<crate::jobs::Jobs>()?
            .data
            .jobs
            .get(j.0)
            .map(|j| j.title.clone())
    });
    if let Some(job) = job {
        title.push_str(&format!("? Job: {job}"));
    }
    let dead = world.get::<Stat>(body) == Some(&Stat::Dead);
    world
        .entity_mut(body)
        .insert(GhostroleOnRevive { title, dead });
}

/// `ghostrole_on_revive/on_revive` (`COMSIG_LIVING_REVIVE`): a waiting body that came back to
/// life polls the ghosts.
// Cost: every tick over the few DNR bodies of Thanatorenasia holders, one stat read each.
pub(super) fn revive_polls(world: &mut World) {
    let mut query = world.query::<(Entity, &Stat, &GhostroleOnRevive)>();
    let changed: Vec<(Entity, bool)> = query
        .iter(world)
        .filter(|(_, stat, g)| g.dead != (**stat == Stat::Dead))
        .map(|(e, stat, _)| (e, *stat == Stat::Dead))
        .collect();
    for (body, dead) in changed {
        if let Some(mut g) = world.get_mut::<GhostroleOnRevive>(body) {
            g.dead = dead;
        }
        if !dead {
            poll_revived(world, body);
        }
    }
}

/// `poll_ghosts`: 15 s for a ghost to take the body; nobody, and it dies again
/// (`refuse_revival_if_failed`).
fn poll_revived(world: &mut World, body: Entity) {
    use crate::ghost_poll::{self, PollSpec};
    if world.get::<PlayerMob>(body).is_some()
        || !world.contains_resource::<ghost_poll::Polls>()
        || ghost_poll::is_polling_target(world, body)
    {
        return;
    }
    let Some(title) = world
        .get::<GhostroleOnRevive>(body)
        .map(|g| g.title.clone())
    else {
        return;
    };
    let spec = PollSpec {
        question: format!("Would you like to play as {title}?"),
        role_name: title,
        secs: DNR_POLL_SECS,
        ignore: Some(POLL_IGNORE_RECOVERED_CREW),
        target: Some(body),
        ..default()
    };
    let group = ghost_poll::ghosts(world);
    ghost_poll::poll_candidates(world, spec, group, move |world, mut signed_up| {
        if world.get::<GhostroleOnRevive>(body).is_none() {
            return;
        }
        // Again at the moment of effect: still alive and nobody's.
        let alive = world.get::<Stat>(body).is_some_and(|s| *s != Stat::Dead);
        if !alive || world.get::<PlayerMob>(body).is_some() {
            return;
        }
        if let Some(chosen) = ghost_poll::pick_candidate(world, &mut signed_up)
            && crate::medical::brainmob::possess(world, chosen.client, chosen.mob, body)
        {
            world.despawn(chosen.mob);
            world.entity_mut(body).remove::<GhostroleOnRevive>();
            // The old owner's ghost gave the body up for good.
            let old: Vec<Entity> = world
                .query::<(Entity, &crate::mind::DnrBody)>()
                .iter(world)
                .filter(|(_, d)| d.0 == body)
                .map(|(e, _)| e)
                .collect();
            for ghost in old {
                world.entity_mut(ghost).remove::<crate::mind::DnrBody>();
            }
            info!("{body} was taken over by a ghost due to the Thanatorenasia quirk");
            // `on_successful_revive`.
            // shortcut: the welcome comes at once (tg: 2 s later).
            let name = crate::security::name_of(world, body);
            tell_mob(
                world,
                body,
                (
                    Span::Notice,
                    &format!(
                        "{name} has Thanatorenasia - you are their new owner. If you choose to \
                         \"Do Not Resuscitate\" upon death, another ghost will take over the \
                         body once again."
                    ),
                ),
            );
            return;
        }
        let name = crate::security::name_of(world, body);
        world.entity_mut(body).insert(Stat::Dead);
        crate::chem::visible(
            world,
            body,
            "",
            &format!("{name}'s soul is struggling to return!"),
            Span::Danger,
        );
    });
}

/// `/datum/component/manual_blinking` of Fluoride Stare (`0.5, 3 MINUTES, 30 SECONDS`, silent):
/// the eyes it watches, `last_blink` (game time) and the two warnings given.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ManualBlinking {
    pub eyes: Option<Entity>,
    pub last_blink: f64,
    pub warn_grace: bool,
    pub warn_dying: bool,
}

/// `IS_ROBOTIC_ORGAN` of the eyes in the eyes slot, `None` without eyes.
fn organic_eyes(world: &World, mob: Entity) -> Option<Entity> {
    let eyes = organs::organ(world, mob, Slot::Eyes)?;
    let organ = world.get::<organs::Organ>(eyes)?;
    (!organ.robotic && !organ.path.contains("/robotic")).then_some(eyes)
}

/// `fluoride_stare/add`: `TRAIT_NO_EYELIDS` and manual blinking.
pub(super) fn fluoride_stare(world: &mut World, mob: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let eyes = organic_eyes(world, mob);
    world.entity_mut(mob).insert(ManualBlinking {
        eyes,
        last_blink: now,
        warn_grace: false,
        warn_dying: false,
    });
}

/// `manual_blinking/process` (`SSdcs`, every second here), paused while dead
/// (`COMSIG_LIVING_DEATH`/`REVIVE`); new organic eyes start the count again
/// (`check_added_organ`), none stop it.
pub(super) fn manual_blinking(world: &mut World, mob: Entity, secs: f32) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let eyes = organic_eyes(world, mob);
    let dead = world.get::<Stat>(mob) == Some(&Stat::Dead);
    let Some(mut blinking) = world.get::<ManualBlinking>(mob).copied() else {
        return;
    };
    if blinking.eyes != eyes {
        blinking.eyes = eyes;
        blinking.last_blink = now;
    }
    let mut damage = false;
    let mut line = None;
    if eyes.is_some() && !dead {
        if now > blinking.last_blink + BLINK_WARNING_SECS + BLINK_GRACE_SECS {
            if !blinking.warn_dying {
                blinking.warn_dying = true;
                line = Some((
                    Span::UserDanger,
                    "Your eyes begin to wither, you need to blink!",
                ));
            }
            damage = true;
        } else if now > blinking.last_blink + BLINK_WARNING_SECS && !blinking.warn_grace {
            blinking.warn_grace = true;
            line = Some((Span::Danger, "You feel a need to blink!"));
        }
    }
    world.entity_mut(mob).insert(blinking);
    if let Some(line) = line {
        tell_mob(world, mob, line);
    }
    if damage {
        organs::adjust_organ_loss(world, mob, Slot::Eyes, BLINK_DAMAGE_PER_SECOND * secs);
    }
}

/// `manual_blinking/on_dropper` (`COMSIG_MOB_REAGENTS_DROPPED_INTO_EYES`): at least a unit of
/// saline-glucose dropped into the eyes counts as a blink.
pub fn dropped_into_eyes(world: &mut World, mob: Entity, saline: f32) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    if saline >= MIN_SALINE
        && let Some(mut blinking) = world.get_mut::<ManualBlinking>(mob)
    {
        blinking.last_blink = now;
        blinking.warn_grace = false;
        blinking.warn_dying = false;
    }
}

/// `HAS_TRAIT(mob, TRAIT_IMMUNODEFICIENCY)`.
pub fn immunodeficient(world: &World, mob: Entity) -> bool {
    has(world, mob, Quirk::Immunodeficiency)
}

/// `HAS_TRAIT(mob, TRAIT_THROWINGARM)`.
pub fn throwing_arm(world: &World, mob: Entity) -> bool {
    has(world, mob, Quirk::ThrowingArm)
}

/// `HAS_TRAIT(mob, TRAIT_KEEN_NOSE)`.
pub fn keen_nose(world: &World, mob: Entity) -> bool {
    has(world, mob, Quirk::KeenNose)
}

/// Numb's `TRAIT_ANALGESIA` and `TRAIT_NO_DAMAGE_OVERLAY`.
pub fn numb(world: &World, mob: Entity) -> bool {
    has(world, mob, Quirk::Numb)
}

/// `/datum/quirk/numb/add` and `remove`: the `fake_healthy` screwy HUD.
pub(super) fn numb_hud(world: &mut World, mob: Entity, on: bool) {
    crate::hallucination::screwy(world, mob, |hud| {
        hud.healthy = if on {
            hud.healthy.saturating_add(1)
        } else {
            hud.healthy.saturating_sub(1)
        };
    });
}

/// `/datum/quirk/erratic/add`: the current personalities are the base, the first swap comes in
/// 5 to 10 minutes.
pub(super) fn erratic_add(world: &mut World, mob: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let base = world.get::<Mood>(mob).map_or(0, |m| m.personalities);
    let minutes = world.get_resource_or_init::<CombatRng>().range(5, 10);
    world.entity_mut(mob).insert(ErraticState {
        next_at: now + f64::from(minutes) * 60.0,
        base,
        index: 0,
    });
}

/// `/datum/quirk/erratic/remove`: back to the base personalities.
pub(super) fn erratic_remove(world: &mut World, mob: Entity) {
    let Some(state) = world.entity_mut(mob).take::<ErraticState>() else {
        return;
    };
    replace_personalities(world, mob, state.base);
    announce_personality(world, mob);
}

/// `/datum/quirk/erratic/process`: every 6 to 12 minutes, while conscious, the personalities
/// swap: odd swaps to a random set, even ones back to the base.
pub(super) fn erratic_process(world: &mut World, mob: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(mut state) = world.get::<ErraticState>(mob).copied() else {
        return;
    };
    // shortcut: no `TRAIT_FEARLESS` check (the trait has no source here).
    if now < state.next_at || crate::status_effects::knocked_out(world, mob) {
        return;
    }
    let minutes = world.get_resource_or_init::<CombatRng>().range(6, 12);
    state.next_at = now + f64::from(minutes) * 60.0;
    state.index += 1;
    let normal = state.index % 2 == 0;
    if normal {
        state.index = 0;
    }
    world.entity_mut(mob).insert(state);
    if normal {
        replace_personalities(world, mob, state.base);
        tell_mob(
            world,
            mob,
            (Span::Notice, "Вы чувствуете себя... нормально."),
        );
    } else {
        let max = crate::personality::MAX_PERSONALITIES as u32;
        let bits = if world.get_resource_or_init::<CombatRng>().chance(1.0) {
            0
        } else {
            random_personalities(world, max - 2, max + 1)
        };
        replace_personalities(world, mob, bits);
        tell_mob(
            world,
            mob,
            (Span::Notice, "Вы чувствуете себя... по-другому."),
        );
    }
    announce_personality(world, mob);
}

/// `SSpersonalities.select_random_personalities(lower_end, upper_end)`: as bits.
fn random_personalities(world: &mut World, lower: u32, upper: u32) -> u64 {
    use crate::personality::{PERSONALITIES, Personality, is_incompatible};
    let mut rng = world.get_resource_or_init::<CombatRng>();
    let num = rng.range(lower, upper) as usize;
    let mut pool: Vec<Personality> = PERSONALITIES.iter().map(|d| d.personality).collect();
    let mut selected: Vec<Personality> = Vec::new();
    while selected.len() < num && !pool.is_empty() {
        let picked = pool.swap_remove(rng.range(0, pool.len() as u32 - 1) as usize);
        if !is_incompatible(&selected, picked) {
            selected.push(picked);
        }
    }
    selected.iter().fold(0, |bits, p| bits | p.bit())
}

/// Erratic's `replace_personalities`: `clear_personalities`, then `add_personalities`.
fn replace_personalities(world: &mut World, mob: Entity, bits: u64) {
    crate::personality::clear_personalities(world, mob);
    for def in crate::personality::PERSONALITIES {
        if bits & def.personality.bit() != 0 {
            crate::personality::apply_to_mob(world, mob, def.personality);
        }
    }
}

/// `announce_personality_change`.
fn announce_personality(world: &mut World, mob: Entity) {
    let bits = world.get::<Mood>(mob).map_or(0, |m| m.personalities);
    let names: Vec<&str> = crate::personality::PERSONALITIES
        .iter()
        .filter(|d| bits & d.personality.bit() != 0)
        .map(|d| d.name)
        .collect();
    let list = match names.as_slice() {
        [] => "ничего".to_owned(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} и {last}", rest.join(", ")),
    };
    tell_mob(
        world,
        mob,
        (Span::Green, &format!("Ваша личность сейчас: {list}.")),
    );
}
