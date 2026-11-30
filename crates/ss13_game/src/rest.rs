//! Resting (server), after tg `code/modules/mob/living/living.dm` (`toggle_resting`,
//! `set_resting`, `get_up`, `rest_checks_callback`): Shift+B (BandaStation's `rest` keybinding)
//! or the HUD rest button (`/atom/movable/screen/rest`, `act_rest`/`act_rest_on`).
//!
//! - Lying down is at once ("Вы ложитесь."). Lying by choice works like any lying: the mob is
//!   drawn lying, is not dense, crawls (`carbon_crawling`) and cannot pull (`TRAIT_PULL_BLOCKED`,
//!   `crate::pull`); its hands stay free.
//! - Standing up takes 1 s (`get_up`, which ignores moves and the held item); resting again or
//!   being floored meanwhile cancels it. A mob floored by something else when it stops resting
//!   stands when that ends, at once like every other floored mob here.
//! - Something else flooring the mob (a knockdown, crit, a neck grab) leaves it lying when it
//!   ends: it gets up the same way, in 1 s (`on_floored_end` -> `get_up`).
//! - The `Sleep` verb (`mob_sleep`, the statpanel's IC tab): after a yes to "Вы уверены, что
//!   хотите немного поспать?" the mob sleeps 40 s (`SetSleeping(400)`).
//! - A basic mob with an `icon_resting` (BandaStation `mobs_resting.dm`) shows it while resting
//!   (`crate::mobs::set_look`).
// shortcut: no `TRAIT_FORCED_STANDING` and no buckling that forces a posture; add with those.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_net::server::IntentReceived;
use ss13_shared::chat::Span;
use ss13_shared::protocol::ClientIntent;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::{UiActed, UiSystems};

use crate::health::{BodyPosition, Stat};
use crate::server::Players;
use crate::status_effects::{Incapacitation, StatusEffects};
use crate::tools::tell;

/// `get_up_time`, seconds.
pub const GET_UP_SECS: f64 = 1.0;

pub struct RestPlugin;

impl Plugin for RestPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (rest_intents, get_up, basic_resting_look).chain())
            .add_systems(
                Update,
                floored_get_up
                    .after(crate::status_effects::StatusSystems)
                    .before(crate::health::HealthSystems),
            )
            .add_systems(
                Update,
                (sleep_verb, sleep_answers.after(PromptSystems::Answer)).in_set(UiSystems::Handle),
            );
    }
}

/// tg `resting`, on a living mob, and the lying it chose: `down` until standing up finishes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Rest {
    pub resting: bool,
    pub down: bool,
    /// When standing up finishes (`get_up`'s `do_after`).
    pub up_at: Option<f64>,
}

fn rest_intents(world: &mut World, mut cursor: Local<MessageCursor<IntentReceived>>) {
    let toggles: Vec<Entity> = cursor
        .read(world.resource::<Messages<IntentReceived>>())
        .filter(|i| i.intent == ClientIntent::ToggleRest)
        .map(|i| i.client)
        .collect();
    for client in toggles {
        let Some(mob) = world.resource::<Players>().mob(client) else {
            continue;
        };
        let resting = world.get::<Rest>(mob).is_some_and(|r| r.resting);
        set_resting(world, Some(client), mob, !resting);
    }
}

/// Whether something other than resting floors `mob` (tg `TRAIT_FLOORED`).
fn floored(world: &World, mob: Entity) -> bool {
    world.get::<Incapacitation>(mob).is_some_and(|t| t.floored)
        || world
            .get::<StatusEffects>(mob)
            .is_some_and(StatusEffects::floored)
}

/// tg `set_resting(new_resting, silent = !client)`: a conscious living mob only (tg
/// `MOBILITY_REST`).
pub fn set_resting(world: &mut World, client: Option<Entity>, mob: Entity, resting: bool) {
    if world.get::<Stat>(mob) != Some(&Stat::Conscious) {
        return;
    }
    let mut rest = world.get::<Rest>(mob).copied().unwrap_or_default();
    if rest.resting == resting {
        return;
    }
    rest.resting = resting;
    let lying = world.get::<BodyPosition>(mob).is_some_and(|b| b.lying());
    let text = if resting {
        rest.up_at = None;
        rest.down = true;
        if lying {
            "Вы будете пытаться лежать на полу."
        } else {
            "Вы ложитесь."
        }
    } else if !lying {
        rest.down = false;
        "Вы будете пытаться встать с пола."
    } else if floored(world, mob) {
        rest.down = false;
        "Вы встанете с пола как только это станет возможным."
    } else {
        let now = world.resource::<Time>().elapsed_secs_f64();
        rest.up_at = Some(now + GET_UP_SECS);
        "Вы встаете."
    };
    world.entity_mut(mob).insert(rest);
    if let Some(client) = client {
        tell(world, client, Span::Notice, text);
    }
}

/// tg `get_up` after its `do_after`: not resting again (`rest_checks_callback`), the chosen
/// lying ends; a mob floored meanwhile keeps lying for that reason and stands when it ends.
fn get_up(mut mobs: Query<&mut Rest>, time: Res<Time>) {
    let now = time.elapsed_secs_f64();
    for mut rest in &mut mobs {
        if rest.up_at.is_some_and(|t| now >= t) {
            rest.up_at = None;
            if !rest.resting {
                rest.down = false;
            }
        }
    }
}

/// On a mob something other than resting floors: when that ends it gets up (`on_floored_end`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FlooredLying;

/// tg `on_floored_start`/`on_floored_end`: a mob lying because it was floored gets up after
/// [`GET_UP_SECS`] once nothing floors it any more, unless it rests (`get_up` of a lying mob).
/// Runs between the status effects and the posture, so the mob never stands up in between.
// Cost: runs on stat, damage and incapacitation changes only.
fn floored_get_up(
    mut mobs: Query<
        (
            Entity,
            &crate::health::Health,
            &Stat,
            &mut Incapacitation,
            Option<&BodyPosition>,
            Has<FlooredLying>,
            Option<&mut Rest>,
        ),
        Or<(
            Changed<Incapacitation>,
            Changed<Stat>,
            Changed<crate::health::Health>,
        )>,
    >,
    time: Res<Time>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (mob, health, stat, mut traits, body, was, rest) in &mut mobs {
        let floored = health.floored(*stat) || traits.floored;
        if floored && !was {
            commands.entity(mob).try_insert(FlooredLying);
            continue;
        }
        if floored || !was {
            continue;
        }
        commands.entity(mob).try_remove::<FlooredLying>();
        let lying = body.is_some_and(|b| b.lying());
        if !lying || *stat == Stat::Dead || health.basic.is_some() {
            continue;
        }
        match rest {
            Some(rest) if rest.resting => continue,
            Some(mut rest) => {
                rest.down = true;
                rest.up_at = Some(now + GET_UP_SECS);
            }
            None => {
                commands.entity(mob).try_insert(Rest {
                    resting: false,
                    down: true,
                    up_at: Some(now + GET_UP_SECS),
                });
            }
        }
        traits.resting = true;
    }
}

/// BandaStation `/mob/living/basic/update_resting`: a living basic mob's sprite follows its
/// resting (`icon_resting`, [`crate::mobs::set_look`]).
fn basic_resting_look(
    mobs: Query<(Entity, &Stat), (With<crate::mobs::BasicMob>, Changed<Rest>)>,
    mut commands: Commands,
) {
    for (mob, stat) in &mobs {
        if *stat != Stat::Dead {
            commands.queue(move |world: &mut World| crate::mobs::set_look(world, mob, false));
        }
    }
}

/// On a `mob_sleep` alert.
#[derive(Component, Clone, Copy, Debug)]
struct SleepPrompt;

/// `mob_sleep`'s `SetSleeping(400)`, seconds.
pub const SLEEP_VERB_SECS: f32 = 40.0;

/// The IC tab's Sleep verb: "already asleep", or the alert.
fn sleep_verb(
    world: &mut World,
    mut acts: Local<MessageCursor<UiActed<crate::statpanel::StatPanelUi>>>,
) {
    use crate::statpanel::{IC_TAB, IC_VERB_SLEEP, StatPanelHost, StatPanelUi};
    let pending: Vec<(Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<StatPanelUi>>>())
        .filter(|a| a.act.tab == IC_TAB && a.act.name == IC_VERB_SLEEP)
        .map(|a| (a.client, a.source))
        .collect();
    for (client, source) in pending {
        if world.get::<StatPanelHost>(source).map(|h| h.client) != Some(client) {
            continue;
        }
        let Some(mob) = world.resource::<Players>().mob(client) else {
            continue;
        };
        if world.get::<crate::health::Health>(mob).is_none() || world.get::<Stat>(mob).is_none() {
            continue;
        }
        if world
            .get::<StatusEffects>(mob)
            .is_some_and(|e| e.sleeping > 0.0)
        {
            tell(world, client, Span::Warning, "Вы уже спите!");
            continue;
        }
        let ask = Ask::new(
            client,
            mob,
            "Сон",
            "Вы уверены, что хотите немного поспать?",
            PromptKind::Alert {
                buttons: vec!["Да".into(), "Нет".into()],
                autofocus: true,
            },
        );
        let prompt = ask_world(world, ask);
        world.entity_mut(prompt).insert(SleepPrompt);
    }
}

/// "Да": `SetSleeping(400)`.
fn sleep_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let Some(messages) = world.get_resource::<Messages<PromptAnswered>>() else {
        return;
    };
    let pending: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = answers
        .read(messages)
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, mob, answer) in pending {
        if world.get::<SleepPrompt>(prompt).is_none()
            || answer != Some(PromptAnswer::Button(0))
            || world.resource::<Players>().mob(client) != Some(mob)
        {
            continue;
        }
        crate::status_effects::set(
            world,
            mob,
            crate::status_effects::Incap::Sleeping,
            SLEEP_VERB_SECS,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn tick(world: &mut World) {
        world.run_system_once(super::get_up).unwrap();
    }

    fn world() -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(Players::default());
        let mob = world.spawn((Stat::Conscious, BodyPosition::default())).id();
        (world, mob)
    }

    fn advance(world: &mut World, secs: f64) {
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f64(secs));
    }

    #[test]
    fn lies_down_at_once_and_gets_up_after_a_second() {
        let (mut world, mob) = world();
        set_resting(&mut world, None, mob, true);
        assert_eq!(
            world.get::<Rest>(mob).map(|r| (r.resting, r.down)),
            Some((true, true))
        );
        world
            .entity_mut(mob)
            .insert(BodyPosition { lying_angle: 90 });
        set_resting(&mut world, None, mob, false);
        tick(&mut world);
        assert!(world.get::<Rest>(mob).unwrap().down, "still getting up");
        advance(&mut world, GET_UP_SECS);
        tick(&mut world);
        assert!(!world.get::<Rest>(mob).unwrap().down);
    }

    #[test]
    fn resting_again_keeps_the_mob_down() {
        let (mut world, mob) = world();
        world
            .entity_mut(mob)
            .insert(BodyPosition { lying_angle: 90 });
        set_resting(&mut world, None, mob, true);
        set_resting(&mut world, None, mob, false);
        set_resting(&mut world, None, mob, true);
        advance(&mut world, GET_UP_SECS);
        tick(&mut world);
        assert!(world.get::<Rest>(mob).unwrap().down, "rested again");

        // Floored meanwhile: the chosen lying still ends (the knockdown keeps the mob down).
        set_resting(&mut world, None, mob, false);
        let mut effects = StatusEffects::default();
        effects.knockdown = 5.0;
        world.entity_mut(mob).insert(effects);
        advance(&mut world, GET_UP_SECS);
        tick(&mut world);
        assert!(!world.get::<Rest>(mob).unwrap().down);
    }

    #[test]
    fn a_floored_mob_gets_up_a_second_after_it_ends() {
        let (mut world, mob) = world();
        world.entity_mut(mob).insert((
            crate::health::Health::default(),
            BodyPosition { lying_angle: 90 },
            Incapacitation {
                floored: true,
                ..default()
            },
        ));
        world.run_system_once(floored_get_up).unwrap();
        assert!(world.get::<FlooredLying>(mob).is_some());
        world.get_mut::<Incapacitation>(mob).unwrap().floored = false;
        world.run_system_once(floored_get_up).unwrap();
        assert!(world.get::<FlooredLying>(mob).is_none());
        assert!(
            world.get::<Incapacitation>(mob).unwrap().resting,
            "still lying while it gets up"
        );
        assert_eq!(world.get::<Rest>(mob).unwrap().up_at, Some(GET_UP_SECS));
        advance(&mut world, GET_UP_SECS);
        tick(&mut world);
        assert!(!world.get::<Rest>(mob).unwrap().down);
    }

    #[test]
    fn the_unconscious_do_not_toggle() {
        let (mut world, mob) = world();
        world.entity_mut(mob).insert(Stat::SoftCrit);
        set_resting(&mut world, None, mob, true);
        assert!(world.get::<Rest>(mob).is_none());
    }
}
