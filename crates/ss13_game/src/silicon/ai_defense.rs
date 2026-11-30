//! The AI mob's own defenses (server), after tg `ai_defense.dm`, `death.dm` and the AI's
//! `flip_anchored`, `ai_mob_to_structure` (`ai.dm`).
//!
//! - Wrench (4 s): bolts or unbolts the core ([`Anchored`]: pulled and pushed only unbolted),
//!   unless the AI is conscious, powered and has its player ("the AI's bolt motors resist!").
//!   Dying unbolts it.
//! - Crowbar on a bolted AI: an open panel closes (5 s) unless its lock is shorted; a closed one
//!   asks the AI "unlock the cover?": a refusal stops it unless the user's worn ID has robotics
//!   access or the lock is shorted (then it is opened anyway); an AI without a mind does not
//!   answer, the same way. Prying takes 5 s, 40 s on a dead AI (no question).
//! - Wirecutters on a bolted AI with an open panel (40 s, 5 s dead): a malfunctioning AI shocks
//!   the user for 120 and the panel shuts; any other is disconnected into a finished core with
//!   its processor and its mind in it (tg `ai_mob_to_structure`).
//! - An emag shorts the panel lock (sparks, the AI is told).
//! - Damage with an item sparks (tg `attack_effects`); a blob hits it for 60 brute; the
//!   devastating blast of an explosion gibs it: robot gibs, its mind into a copy of its
//!   processor on the floor (tg `gib` -> `death(gibbed)` with `drop_mmi`).
//! - Messages are balloon alerts where tg's are (`crate::balloon`).
// tg `explodes_on_death` is never set (an admin var edit only): not ported.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems};
use ss13_tgui::server::UiSystems;

use super::ai::AiCore;
use super::ai_core::CoreJob;
use super::chassis::{ROBOTICS_ACCESS, tell_ai};
use crate::balloon::balloon_alert;
use crate::construction::Job;
use crate::health::Stat;
use crate::inventory::Inventory;
use crate::medical::brainmob::{self, Occupant};
use crate::obj_damage::{Anchored, anchored};
use crate::server::PlayerMob;
use crate::tools::{Actor, DoAfter, ToolKind, tell, tool_of};

/// tg `wrench_act` `use_tool(src, user, 4 SECONDS)`, deciseconds.
const BOLTS_DS: f32 = 40.0;
/// `crowbar_act`: 5 s, 40 s on a dead AI.
const PRY_DS: f32 = 50.0;
const PRY_DEAD_DS: f32 = 400.0;
/// `wirecutter_act`: 40 s, 5 s on a dead AI.
const CUT_DS: f32 = 400.0;
const CUT_DEAD_DS: f32 = 50.0;
/// `user.electrocute_act(120, src)` of a malfunctioning AI's wires.
const MALF_SHOCK: f32 = 120.0;
/// `blob_act`: `adjust_brute_loss(60)`.
pub const BLOB_DAMAGE: f32 = 60.0;

/// tg `opened`, `emagged` of the AI mob; made on first use.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AiPanel {
    pub opened: bool,
    /// tg `emagged`: the access panel lock is shorted.
    pub emagged: bool,
}

/// The AI asked to unlock its panel.
#[derive(Component, Clone, Copy, Debug)]
struct PanelPrompt {
    ai: Entity,
    user: Entity,
    user_client: Entity,
    tool: Entity,
    override_access: bool,
}

pub struct AiDefensePlugin;

impl Plugin for AiDefensePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                unbolt_on_death,
                panel_answers
                    .in_set(UiSystems::Handle)
                    .after(PromptSystems::Answer),
            ),
        );
    }
}

fn panel(world: &World, ai: Entity) -> AiPanel {
    world.get::<AiPanel>(ai).copied().unwrap_or_default()
}

fn set_panel(world: &mut World, ai: Entity, f: impl FnOnce(&mut AiPanel)) {
    let mut p = panel(world, ai);
    f(&mut p);
    world.entity_mut(ai).insert(p);
}

fn eye_of(world: &World, ai: Entity) -> Option<Entity> {
    world.get::<AiCore>(ai).map(|c| c.eye)
}

/// The AI's own balloon alert (its client is on its eye).
fn alert_ai(world: &mut World, ai: Entity, text: &str) {
    if let Some(eye) = eye_of(world, ai) {
        balloon_alert(world, eye, ai, text);
    }
}

/// tg `incapacitated` of an AI: dead, unconscious or without power.
fn incapacitated(world: &World, ai: Entity) -> bool {
    world.get::<Stat>(ai) != Some(&Stat::Conscious) || super::ai_power::depowered(world, ai)
}

/// tg `client || deployed_shell?.client`.
fn has_player(world: &World, ai: Entity) -> bool {
    eye_of(world, ai).is_some_and(|e| world.get::<PlayerMob>(e).is_some())
        || world
            .get::<super::ai_shell::DeployedShell>(ai)
            .is_some_and(|d| world.get::<PlayerMob>(d.shell).is_some())
}

/// The held `tool` on the AI mob `ai`. False when it does nothing (an attack follows).
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    user: Entity,
    tool: Entity,
    ai: Entity,
    right: bool,
) -> bool {
    // tg `base_item_interaction`: tool acts only out of combat mode, these on a left click.
    if right || crate::martial::combat_mode(world, user) {
        return false;
    }
    let Some((kind, _)) = tool_of(world, tool) else {
        return false;
    };
    if world.get::<DoAfter>(user).is_some() {
        return true;
    }
    let actor = Actor {
        client,
        mob: user,
        item: Some(tool),
    };
    match kind {
        ToolKind::Wrench => wrench_act(world, actor, ai),
        ToolKind::Crowbar => crowbar_act(world, actor, ai),
        ToolKind::Wirecutters => wirecutter_act(world, actor, ai),
        _ => return false,
    }
    true
}

/// tg `wrench_act`.
fn wrench_act(world: &mut World, actor: Actor, ai: Entity) {
    let user = actor.mob;
    if !incapacitated(world, ai) && has_player(world, ai) {
        balloon_alert(world, user, ai, "the AI's bolt motors resist!");
        return;
    }
    let was = anchored(world, ai);
    let (doing, done) = if was {
        ("loosening", "loosened")
    } else {
        ("tightening", "tightened")
    };
    balloon_alert(world, user, ai, &format!("{doing} bolts..."));
    alert_ai(world, ai, &format!("bolts being {done}..."));
    crate::tools::use_tool(
        world,
        actor,
        ai,
        BOLTS_DS,
        0,
        Job::AiCore(CoreJob::AiBolts { anchored: was }),
    );
}

/// The worn ID's access has robotics (tg `human_user.wear_id.GetAccess()`).
fn robotics_override(world: &World, user: Entity) -> bool {
    world
        .get::<Inventory>(user)
        .and_then(|i| i.id)
        .and_then(|id| crate::inventory::item_access(world, id))
        .is_some_and(|access| access.iter().any(|a| a == ROBOTICS_ACCESS))
}

/// tg `crowbar_act`.
fn crowbar_act(world: &mut World, actor: Actor, ai: Entity) {
    let user = actor.mob;
    if !anchored(world, ai) {
        balloon_alert(world, user, ai, "bolt it down first!");
        return;
    }
    let p = panel(world, ai);
    if p.opened {
        if p.emagged {
            balloon_alert(world, user, ai, "access panel lock damaged!");
            return;
        }
        balloon_alert(world, user, ai, "closing access panel...");
        alert_ai(world, ai, "access panel being closed...");
        crate::tools::use_tool(
            world,
            actor,
            ai,
            PRY_DS,
            0,
            Job::AiCore(CoreJob::AiPanel { opened: true }),
        );
        return;
    }
    if world.get::<Stat>(ai) == Some(&Stat::Dead) {
        tell(
            world,
            actor.client,
            Span::Warning,
            "The access panel looks damaged, you try dislodging the cover.",
        );
        start_pry(world, actor, ai);
        return;
    }
    let override_access = robotics_override(world, user);
    let name = crate::security::name_of(world, ai);
    let eye = eye_of(world, ai);
    let ai_client = eye
        .and_then(|e| world.get::<PlayerMob>(e))
        .map(|p| p.client);
    let mind = eye.is_some_and(|e| brainmob::mind_of(world, e).is_some())
        || world.get::<super::ai_shell::DeployedShell>(ai).is_some();
    if let (Some(ai_client), Some(eye)) = (ai_client, eye) {
        let user_name = crate::security::name_of(world, user);
        let prompt = ss13_tgui::prompt::ask_world(
            world,
            Ask::new(
                ai_client,
                eye,
                "AI Access Panel",
                format!("{user_name} is attempting to open your access panel, unlock the cover?"),
                PromptKind::Alert {
                    buttons: vec!["Yes".to_owned(), "No".to_owned()],
                    autofocus: true,
                },
            ),
        );
        world.entity_mut(prompt).insert(PanelPrompt {
            ai,
            user,
            user_client: actor.client,
            tool: actor.item.expect("a tool"),
            override_access,
        });
    } else if mind {
        // A mind without a client to ask (a ghost, a shell): no answer.
        consent(world, actor, ai, None, override_access);
    } else {
        let emagged = p.emagged;
        if !override_access && !emagged {
            tell(
                world,
                actor.client,
                Span::Notice,
                format!(
                    "{name} did not respond to your request to unlock its access panel cover lock."
                ),
            );
            return;
        }
        tell(
            world,
            actor.client,
            Span::Notice,
            format!(
                "{name} did not respond to your request to unlock its access panel cover lock. \
                 You{}open it anyway.",
                if emagged { " " } else { " swipe your ID and " }
            ),
        );
        start_pry(world, actor, ai);
    }
}

/// tg `crowbar_act` after `tgui_alert`: `Some(true)` "Yes", `Some(false)` "No", `None` no answer.
fn consent(world: &mut World, actor: Actor, ai: Entity, yes: Option<bool>, override_access: bool) {
    let emagged = panel(world, ai).emagged;
    let name = crate::security::name_of(world, ai);
    if yes == Some(false) && !override_access && !emagged {
        tell(
            world,
            actor.client,
            Span::Notice,
            format!("{name} refuses to unlock its access panel."),
        );
        return;
    }
    if yes != Some(true) && (override_access || emagged) {
        tell(
            world,
            actor.client,
            Span::Warning,
            format!(
                "{name} refuses to unlock its access panel...so you{}open it anyway!",
                if emagged { " " } else { " swipe your ID and " }
            ),
        );
    }
    start_pry(world, actor, ai);
}

fn start_pry(world: &mut World, actor: Actor, ai: Entity) {
    balloon_alert(world, actor.mob, ai, "prying open access panel...");
    alert_ai(world, ai, "access panel being pried open...");
    let delay = if world.get::<Stat>(ai) == Some(&Stat::Dead) {
        PRY_DEAD_DS
    } else {
        PRY_DS
    };
    crate::tools::use_tool(
        world,
        actor,
        ai,
        delay,
        0,
        Job::AiCore(CoreJob::AiPanel { opened: false }),
    );
}

/// The AI's answers: the user still holds the crowbar out of combat mode.
fn panel_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.answer.clone()))
        .collect();
    for (prompt, answer) in pending {
        let Some(asked) = world.get::<PanelPrompt>(prompt).copied() else {
            continue;
        };
        let holding = world
            .get::<Inventory>(asked.user)
            .and_then(Inventory::active_item)
            == Some(asked.tool);
        if !holding
            || world.get::<AiCore>(asked.ai).is_none()
            || world.get::<DoAfter>(asked.user).is_some()
            || panel(world, asked.ai).opened
        {
            continue;
        }
        let yes = match answer {
            Some(PromptAnswer::Button(0)) => Some(true),
            Some(PromptAnswer::Button(1)) => Some(false),
            _ => None,
        };
        let actor = Actor {
            client: asked.user_client,
            mob: asked.user,
            item: Some(asked.tool),
        };
        consent(world, actor, asked.ai, yes, asked.override_access);
    }
}

/// tg `wirecutter_act`.
fn wirecutter_act(world: &mut World, actor: Actor, ai: Entity) {
    let user = actor.mob;
    if !anchored(world, ai) {
        balloon_alert(world, user, ai, "bolt it down first!");
        return;
    }
    if !panel(world, ai).opened {
        balloon_alert(world, user, ai, "open the access panel first!");
        return;
    }
    alert_ai(world, ai, "neural network being disconnected...");
    balloon_alert(world, user, ai, "disconnecting neural network...");
    let delay = if world.get::<Stat>(ai) == Some(&Stat::Dead) {
        CUT_DEAD_DS
    } else {
        CUT_DS
    };
    crate::tools::use_tool(
        world,
        actor,
        ai,
        delay,
        0,
        Job::AiCore(CoreJob::AiDisconnect),
    );
}

/// The timed steps' effects (`crate::silicon::ai_core::complete` hands them here).
pub fn complete(world: &mut World, user: Entity, action: &DoAfter, job: CoreJob) {
    let ai = action.target;
    if world.get::<AiCore>(ai).is_none() {
        return;
    }
    match job {
        CoreJob::AiBolts { anchored: was } => {
            if anchored(world, ai) != was {
                return;
            }
            world.entity_mut(ai).insert(Anchored(!was));
            let text = if was {
                "bolts loosened"
            } else {
                "bolts tightened"
            };
            balloon_alert(world, user, ai, text);
            alert_ai(world, ai, text);
        }
        CoreJob::AiPanel { opened: was } => {
            if panel(world, ai).opened != was {
                return;
            }
            set_panel(world, ai, |p| p.opened = !was);
            let text = if was {
                "access panel closed"
            } else {
                "access panel opened"
            };
            alert_ai(world, ai, text);
            balloon_alert(world, user, ai, text);
        }
        CoreJob::AiDisconnect => {
            if world.get::<super::malf::MalfAi>(ai).is_some() {
                tell(
                    world,
                    action.client,
                    Span::UserDanger,
                    "The voltage inside the wires rises dramatically!",
                );
                let siemens = crate::electric_chair::gloves_siemens(world, user);
                crate::wires::electrocute_act(world, user, MALF_SHOCK, ai, siemens);
                set_panel(world, ai, |p| p.opened = false);
                return;
            }
            tell_ai(
                world,
                ai,
                Span::Danger,
                "You feel incredibly confused and disorientated.",
            );
            if let Some(core) = to_structure(world, ai) {
                balloon_alert(world, user, core, "disconnected neural network");
            }
        }
        _ => {}
    }
}

/// tg `emag_act`: the access panel lock shorts. False when it already is.
pub fn emag_act(world: &mut World, user: Entity, ai: Entity) -> bool {
    if panel(world, ai).emagged {
        balloon_alert(world, user, ai, "access panel lock already shorted!");
        return false;
    }
    balloon_alert(world, user, ai, "access panel lock shorted");
    let name = crate::security::name_of(world, user);
    tell_ai(
        world,
        ai,
        Span::Warning,
        format!("{name} shorts out your access panel lock!"),
    );
    if let Some(&pos) = world.get::<TilePos>(ai) {
        crate::effects::particles::do_sparks(world, 3, false, pos);
    }
    set_panel(world, ai, |p| p.emagged = true);
    true
}

/// tg `attack_effects`: an item's hit that did damage sparks off a living AI.
pub fn attack_effects(world: &mut World, target: Entity, damage: f32) {
    if damage <= 0.0
        || world.get::<AiCore>(target).is_none()
        || world.get::<Stat>(target) == Some(&Stat::Dead)
    {
        return;
    }
    if let Some(&pos) = world.get::<TilePos>(target) {
        crate::emp::do_sparks(world, pos);
    }
}

/// tg `death`: `if(is_anchored) flip_anchored()`.
fn unbolt_on_death(
    cores: Query<(Entity, &Stat, Option<&Anchored>), (With<AiCore>, Changed<Stat>)>,
    mut commands: Commands,
) {
    for (ai, stat, bolted) in &cores {
        if *stat == Stat::Dead && bolted.is_some_and(|a| a.0) {
            commands.entity(ai).insert(Anchored(false));
        }
    }
}

/// The client of the AI's mind moves into `processor`'s brainmob (tg `mind?.transfer_to`):
/// from its eye, or the ghost that left it.
fn mind_into(world: &mut World, ai: Entity, processor: Entity) {
    let Some(Occupant(brainmob)) = world.get::<Occupant>(processor).copied() else {
        return;
    };
    let Some(eye) = eye_of(world, ai) else {
        return;
    };
    if !brainmob::transfer_mind(world, eye, brainmob) {
        brainmob::transfer_mind(world, ai, brainmob);
    }
}

/// tg `ai_mob_to_structure`: a finished core with the AI's processor, its mind in it; the AI is
/// gone. `None` without the core's prototype (the AI stays).
pub fn to_structure(world: &mut World, ai: Entity) -> Option<Entity> {
    let pos = *world.get::<TilePos>(ai)?;
    super::ai_shell::undeploy(world, ai);
    super::malf_doomsday::shut_off(world, ai);
    let core = super::ai_core::spawn_empty_core(world, pos, ai)?;
    if let Some(mmi) = world
        .get::<super::ai_core::CoreFrame>(core)
        .and_then(|f| f.mmi)
    {
        mind_into(world, ai, mmi);
    }
    super::ai::despawn_ai(world, ai);
    Some(core)
}

/// tg `/mob/living/silicon/ai/ex_act(EXPLODE_DEVASTATE)` -> `gib(DROP_ALL_REMAINS)`: robot gibs,
/// the mind into a copy of the processor on the floor (`death(gibbed, drop_mmi)`), no deathgasp.
pub fn gib(world: &mut World, ai: Entity) {
    let Some(&pos) = world.get::<TilePos>(ai) else {
        return;
    };
    super::ai_shell::undeploy(world, ai);
    if let Some(mmi) = super::ai_core::make_mmi(world, ai, pos) {
        crate::storage::take_out(world, mmi, pos);
        mind_into(world, ai, mmi);
    }
    crate::effects::gibs::spawn_gibs(world, crate::effects::gibs::Gibspawner::Robot, pos);
    super::ai::despawn_ai(world, ai);
}
