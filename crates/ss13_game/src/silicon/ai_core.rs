//! The AI core structure (server), after tg `/obj/structure/ai_core`
//! (`code/game/machinery/ai_core/_core.dm`, `core_construction.dm`) and the AI's
//! `create_core_link`, `resolve_core_link`, `break_core_link`, `make_mmi` (`ai.dm`).
//!
//! - Construction, one state after the other: the AI core board into the empty frame (crowbar
//!   pries it out), screwdriver secures it (and unsecures it), 5 cable (2 s; wirecutters take
//!   them back), a brain processor (MMI or positronic brain; crowbar pries it out), 2 reinforced
//!   glass (2 s; crowbar takes it back), then a screwdriver on the anchored frame: a processor
//!   with a present mind becomes the AI (tg `ai_structure_to_mob`: the processor and the frame
//!   are gone, the AI starts like the AI job's, without its position, linked to the rack the
//!   core was saved to), else the core is finished and empty (wirecutters back to glassed); a
//!   screwdriver on a finished core whose processor got its mind back connects it after 10 s. A
//!   welder (2 s) melts an empty frame into 4 plasteel; a wrench (2 s) bolts or unbolts every
//!   state but the finished one.
//! - A processor whose mind is not there (`brain_check`) goes in only after "make an inactive
//!   AI?"; one whose owner suicided never does, and a core around it never connects. The
//!   shipped config allows the AI (`ALLOW_AI`), so tg's `allow_ai` check always passes.
//! - A multitool saves the core to its buffer; that multitool on a law rack makes the rack the
//!   one a new AI of this core links to (tg `default_link_ref`). A right click with a multitool
//!   on a networked core (`latejoin_inactive`) switches its transmitters: an AI who joins takes
//!   the first available one (`ai::spawn_point`).
//! - An empty finished core is what a carded AI is uploaded into (`super::aicard`) and what a
//!   shunted malfunctioning AI returns to (`super::malf`): carding and shunting leave one behind
//!   with a copy of the AI's processor ([`make_mmi`]); the card keeps the AI's backup battery on
//!   the core's board ([`BoardBattery`]) and the upload gives it back. A shunted AI's core tells
//!   it about tampering, and its destruction cuts the link.
// Mind transfer from a processor whose mind ghosted out: tg makes an AI without a player that
// the ghost can no longer enter; here such a processor counts as inactive (a tg bug, not ported).
// Tool sounds (`play_tool_sound`): `crate::tools` has no `usesound`, see its parity entry.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::{DmObj, IconIndex};
use ss13_net::chat::server::SendChat;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_shared::{Appearance, Overlay, TilePos};
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems};
use ss13_tgui::server::UiSystems;

use super::ai::LinkedCore;
use super::chassis::tell_ai;
use super::mmi::BrainProcessor;
use crate::balloon::balloon_alert;
use crate::combat::CombatMode;
use crate::construction::Job;
use crate::health::Stat;
use crate::inventory::Inventory;
use crate::medical::brainmob::{self, Mind, Occupant};
use crate::obj_damage::{Anchored, is_under};
use crate::round::Suicided;
use crate::server::PlayerMob;
use crate::sound::{PlaySound, playsound};
use crate::storage::{put_inside, take_out};
use crate::tools::{Actor, DoAfter, ToolKind, tell, tool_of, tool_usable, unusable_message};

pub const AI_CORE: &str = "/obj/structure/ai_core";
pub const LATEJOIN_CORE: &str = "/obj/structure/ai_core/latejoin_inactive";
const BRAIN: &str = "/obj/item/organ/brain";
/// `/mob/living/brain` `name` before `set_name`.
const UNKNOWN_BRAINMOB: &str = "Unknown";
/// `/obj/item/circuitboard/aicore` `battery`; `/mob/living/silicon/ai` `battery`.
const BOARD_BATTERY: f64 = 200.0;
pub const AI_CORE_BOARD: &str = "/obj/item/circuitboard/aicore";
pub const RGLASS: &str = "/obj/item/stack/sheet/rglass";
pub const PLASTEEL: &str = "/obj/item/stack/sheet/plasteel";
const CABLE: &str = "/obj/item/stack/cable_coil";
const AI_DMI: &str = "icons/mob/silicon/ai.dmi";

/// tg `CORE_STATE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoreState {
    Empty = 0,
    Circuit = 1,
    Screwed = 2,
    Cabled = 3,
    Glassed = 4,
    Finished = 5,
}

/// The frame's state and contents (tg `state`, `circuit`, `core_mmi`); made on first use.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct CoreFrame {
    pub state: CoreState,
    pub board: Option<Entity>,
    pub mmi: Option<Entity>,
    /// The shunted AI this emptied core belongs to (tg the AI's `linked_core`).
    pub linked_ai: Option<Entity>,
    /// The law rack a new AI of this core links to (tg `default_link_ref`).
    pub default_link: Option<Entity>,
}

/// On a networked core (`/obj/structure/ai_core/latejoin_inactive`): tg `available`, `active`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LatejoinCore {
    /// Its transmitters are on.
    pub active: bool,
    /// No AI took it yet.
    pub available: bool,
}

impl Default for LatejoinCore {
    fn default() -> Self {
        Self {
            active: true,
            available: true,
        }
    }
}

/// tg `/obj/item/circuitboard/aicore` `battery`: the backup battery a carded AI left in its
/// core. A board without it holds a full one.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct BoardBattery(pub f64);

/// On an AI made from an MMI (tg `posibrain_inside = FALSE`): its copies are MMIs with a brain,
/// else positronic brains.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct OrganicBrain;

/// A question the core asked.
#[derive(Component, Clone, Copy, Debug)]
enum CorePrompt {
    /// tg `install_mmi`: "make an inactive AI?".
    InactiveMmi {
        core: Entity,
        user: Entity,
        mmi: Entity,
    },
}

/// A timed construction step and the state it started from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreJob {
    /// Welder on an empty frame.
    Melt,
    /// Wrench: anchored before.
    Unfasten { anchored: bool },
    /// 5 cable on a screwed board.
    Cable,
    /// 2 reinforced glass on a cabled frame with a processor.
    Glass,
    /// Screwdriver on a finished core with an active processor.
    Connect,
    /// Wrench on the AI mob (`super::ai_defense`): bolted before.
    AiBolts { anchored: bool },
    /// Crowbar on the AI mob's access panel: open before.
    AiPanel { opened: bool },
    /// Wirecutters on the AI mob's open panel: its neural network.
    AiDisconnect,
}

pub struct AiCorePlugin;

impl Plugin for AiCorePlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // Tools, boards, cable, processors and glass on an AI core frame.
        app.add_click_handler(ClickPhase::HeldOnTarget, 1460, |w, c| {
            c.held.is_some_and(|h| {
                item_interaction(w, c.client, c.mob, h, c.target, c.modifiers.right)
            })
        });
        // A multitool holding a core on a law rack, before the rack's own window.
        app.add_click_handler(ClickPhase::HeldOnTarget, 895, |w, c| {
            c.held.is_some_and(|h| link_rack(w, c.mob, h, c.target))
        });
        app.add_observer(frame_removed)
            .add_observer(mapped_latejoin_core)
            .add_systems(
                Update,
                prompt_answers
                    .in_set(UiSystems::Handle)
                    .after(PromptSystems::Answer),
            );
    }
}

fn path_of(world: &World, e: Entity) -> String {
    crate::construction::path_of(world, e).unwrap_or_default()
}

/// A mapped networked core is one from the start (tg `GLOB.latejoin_ai_cores`).
fn mapped_latejoin_core(add: On<Add<DmObj>>, objs: Query<&DmObj>, mut commands: Commands) {
    let core = add.entity;
    if objs
        .get(core)
        .is_ok_and(|o| is_under(&o.path, LATEJOIN_CORE))
    {
        commands.queue(move |world: &mut World| {
            if world.get_entity(core).is_ok() {
                frame(world, core);
            }
        });
    }
}

/// Whether `e` is an AI core frame.
pub fn is_core(world: &World, e: Entity) -> bool {
    world.get::<CoreFrame>(e).is_some() || is_under(&path_of(world, e), AI_CORE)
}

/// The frame's state, made from its type on first use (`latejoin_inactive` is finished and
/// anchored, the base type empty and loose).
pub fn frame(world: &mut World, e: Entity) -> Option<CoreFrame> {
    if let Some(f) = world.get::<CoreFrame>(e) {
        return Some(f.clone());
    }
    let path = path_of(world, e);
    if !is_under(&path, AI_CORE) {
        return None;
    }
    let finished = is_under(&path, LATEJOIN_CORE);
    // tg `Initialize` of a finished core: its board and `core_mmi ||= new organic(...)`.
    let (board, mmi) = if finished {
        let pos = world.get::<TilePos>(e).copied().unwrap_or_default();
        let board = crate::construction::spawn_detached(world, AI_CORE_BOARD);
        let mmi = spawn_processor(world, true, UNKNOWN_BRAINMOB, pos);
        for part in [board, mmi].into_iter().flatten() {
            put_inside(world, part, e);
        }
        (board, mmi)
    } else {
        (None, None)
    };
    let state = CoreFrame {
        state: if finished {
            CoreState::Finished
        } else {
            CoreState::Empty
        },
        board,
        mmi,
        linked_ai: None,
        default_link: None,
    };
    if world.get::<Anchored>(e).is_none() {
        world.entity_mut(e).insert(Anchored(finished));
    }
    world.entity_mut(e).insert(state.clone());
    if finished {
        world.entity_mut(e).insert(LatejoinCore::default());
    }
    Some(state)
}

use crate::obj_damage::anchored;

fn set_state(world: &mut World, core: Entity, state: CoreState) {
    if let Some(mut f) = world.get_mut::<CoreFrame>(core) {
        f.state = state;
    }
    refresh_look(world, core);
}

/// tg `update_icon_state`: `build_<state>` (`build_3b` with a processor), finished `ai-core`
/// with the `ai-empty` screen.
fn refresh_look(world: &mut World, core: Entity) {
    let Some(f) = world.get::<CoreFrame>(core).cloned() else {
        return;
    };
    let (state, screen) = match f.state {
        CoreState::Finished => ("ai-core".to_owned(), true),
        CoreState::Cabled if f.mmi.is_some() => ("build_3b".to_owned(), false),
        s => (format!("build_{}", s as u8), false),
    };
    let Some(icons) = world.get_resource::<IconIndex>() else {
        return;
    };
    let base = icons.get(AI_DMI, &state);
    let empty = icons.get(AI_DMI, "ai-empty");
    let Some(mut look) = world.get_mut::<Appearance>(core) else {
        return;
    };
    if let Some(base) = base
        && look.icon_state != base
    {
        look.icon_state = base;
    }
    let mut overlays = look.overlays.clone();
    overlays.retain(|o| Some(o.icon_state) != empty);
    if screen {
        overlays.extend(empty.map(Overlay::new));
    }
    if look.overlays != overlays {
        look.overlays = overlays;
    }
}

/// A finished, anchored core on `pos` with a board and a copy of `ai`'s processor, without its
/// mind (tg `new /obj/structure/ai_core(loc, CORE_STATE_FINISHED, make_mmi())`). `None` without
/// its prototype.
pub fn spawn_empty_core(world: &mut World, pos: TilePos, ai: Entity) -> Option<Entity> {
    let core = crate::construction::spawn_obj(world, AI_CORE, pos)?;
    let board = crate::construction::spawn_detached(world, AI_CORE_BOARD);
    if let Some(board) = board {
        put_inside(world, board, core);
    }
    let mmi = make_mmi(world, ai, pos);
    if let Some(mmi) = mmi {
        put_inside(world, mmi, core);
    }
    world.entity_mut(core).insert((
        CoreFrame {
            state: CoreState::Finished,
            board,
            mmi,
            linked_ai: None,
            default_link: None,
        },
        Anchored(true),
    ));
    refresh_look(world, core);
    Some(core)
}

/// tg `make_mmi`: a new processor named after `ai` (`real_name`, its suicide flag): an MMI with
/// a fresh brain for an AI made from one ([`OrganicBrain`]), else a positronic brain, with a
/// living brainmob and no mind. Nowhere yet (inside nothing, no tile): the caller places it.
pub fn make_mmi(world: &mut World, ai: Entity, pos: TilePos) -> Option<Entity> {
    let organic = world.get::<OrganicBrain>(ai).is_some();
    let name = crate::security::name_of(world, ai);
    let suicided = world.get::<Suicided>(ai).is_some();
    let mmi = spawn_processor(world, organic, &name, pos)?;
    if suicided && let Some(Occupant(brainmob)) = world.get::<Occupant>(mmi).copied() {
        world.entity_mut(brainmob).insert(Suicided);
    }
    Some(mmi)
}

/// A detached MMI with a fresh brain (`organic`) or a positronic brain, its brainmob alive,
/// named `name`, without a mind.
fn spawn_processor(world: &mut World, organic: bool, name: &str, pos: TilePos) -> Option<Entity> {
    let path = if organic {
        super::mmi::MMI
    } else {
        super::mmi::POSIBRAIN
    };
    let mmi = crate::construction::spawn_detached(world, path)?;
    super::mmi::processor(world, mmi)?;
    if organic {
        let brain = crate::medical::organs::spawn_organ(world, BRAIN)?;
        brainmob::spawn_brainmob(world, brain, pos, name, Stat::Dead);
        super::mmi::insert_brain(world, mmi, brain);
    } else {
        // tg `brainmob.set_stat(STABLE)`: posibrains are dead by default.
        let mob = brainmob::spawn_brainmob(world, mmi, pos, name, Stat::Conscious);
        super::mmi::set_brainmob(world, mmi, Some(mob));
        if let Some(mut p) = world.get_mut::<BrainProcessor>(mmi) {
            p.name = name.to_owned();
        }
        super::mmi::refresh_look(world, mmi);
    }
    Some(mmi)
}

/// tg `new_core.circuit.battery = battery`: the core's board keeps `battery`.
pub fn set_board_battery(world: &mut World, core: Entity, battery: f64) {
    if let Some(board) = world.get::<CoreFrame>(core).and_then(|f| f.board) {
        world.entity_mut(board).insert(BoardBattery(battery));
    }
}

/// tg `/obj/structure/ai_core/atom_deconstruct` (destroyed by damage): 2 reinforced glass from
/// a glassed core, 5 cable from a cabled one, its processor and board, 4 plasteel. False for
/// anything else.
pub fn deconstruct(world: &mut World, core: Entity, obj: &DmObj, pos: TilePos) -> bool {
    if !is_under(&obj.path, AI_CORE) {
        return false;
    }
    let Some(f) = frame(world, core) else {
        return false;
    };
    if f.state >= CoreState::Glassed {
        crate::construction::spawn_stack(world, RGLASS, pos, 2);
    }
    if f.state >= CoreState::Cabled {
        crate::construction::spawn_stack(world, CABLE, pos, 5);
    }
    for part in [f.mmi, f.board].into_iter().flatten() {
        take_out(world, part, pos);
    }
    if let Some(mut fr) = world.get_mut::<CoreFrame>(core) {
        fr.mmi = None;
        fr.board = None;
    }
    crate::construction::spawn_stack(world, PLASTEEL, pos, 4);
    true
}

/// tg `create_core_link`: the shunted `ai` belongs to `core`.
pub fn link(world: &mut World, ai: Entity, core: Entity) {
    if let Some(mut f) = world.get_mut::<CoreFrame>(core) {
        f.linked_ai = Some(ai);
    }
    world.entity_mut(ai).insert(LinkedCore(core));
}

/// tg `resolve_core_link`: the AI mob comes out of its container onto its linked core's tile and
/// the core is gone. False without a linked core.
pub fn resolve_link(world: &mut World, ai: Entity) -> bool {
    let Some(LinkedCore(core)) = world.get::<LinkedCore>(ai).copied() else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(core) else {
        world.entity_mut(ai).remove::<LinkedCore>();
        return false;
    };
    world.entity_mut(ai).remove::<LinkedCore>();
    if let Some(mut f) = world.get_mut::<CoreFrame>(core) {
        f.linked_ai = None;
    }
    despawn_core(world, core);
    take_out(world, ai, pos);
    crate::construction::tile_changed(world, pos);
    true
}

/// The core and what is inside it (tg `qdel(src)`, `QDEL_NULL(circuit)`, `QDEL_NULL(core_mmi)`).
pub fn despawn_core(world: &mut World, core: Entity) {
    let Some(f) = world.get::<CoreFrame>(core).cloned() else {
        world.try_despawn(core).ok();
        return;
    };
    if let Some(mmi) = f.mmi {
        let brain = world
            .get::<super::mmi::BrainProcessor>(mmi)
            .and_then(|p| p.brain);
        super::mmi::set_brainmob(world, mmi, None);
        if let Some(brain) = brain {
            world.try_despawn(brain).ok();
        }
        world.try_despawn(mmi).ok();
    }
    if let Some(board) = f.board {
        world.try_despawn(board).ok();
    }
    let pos = world.get::<TilePos>(core).copied();
    world.try_despawn(core).ok();
    if let Some(pos) = pos {
        crate::construction::tile_changed(world, pos);
    }
}

/// tg `on_core_destroyed` / `break_core_link`: a destroyed linked core tells its shunted AI.
fn frame_removed(remove: On<Remove<CoreFrame>>, frames: Query<&CoreFrame>, mut commands: Commands) {
    let Some(ai) = frames.get(remove.entity).ok().and_then(|f| f.linked_ai) else {
        return;
    };
    let core = remove.entity;
    commands.queue(move |world: &mut World| {
        if world.get::<LinkedCore>(ai) != Some(&LinkedCore(core)) {
            return;
        }
        world.entity_mut(ai).remove::<LinkedCore>();
        tell_ai(world, ai, Span::Danger, "Your core has been destroyed!");
    });
}

/// tg `balloon_alert(user, text)` of the core.
fn alert(world: &mut World, user: Entity, core: Entity, text: &str) {
    balloon_alert(world, user, core, text);
}

/// tg `AI_CORE_BRAIN`: "brain" for a positronic brain, "MMI" else.
fn brain_word(world: &World, mmi: Entity) -> &'static str {
    if is_under(&path_of(world, mmi), super::mmi::POSIBRAIN) {
        "brain"
    } else {
        "MMI"
    }
}

/// The held `tool` on an AI core frame (on the AI mob: `super::ai_defense`). False for anything
/// that is neither.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    tool: Entity,
    target: Entity,
    right: bool,
) -> bool {
    if world.get::<super::ai::AiCore>(target).is_some() {
        return super::ai_defense::item_interaction(world, client, mob, tool, target, right);
    }
    if !is_core(world, target) {
        return false;
    }
    if world.get::<DoAfter>(mob).is_some() {
        return true;
    }
    let Some(f) = frame(world, target) else {
        return false;
    };
    let combat = world.get::<CombatMode>(mob).is_some_and(|c| c.0);
    // tg `on_core_item_interaction` of a shunted AI's core.
    if let Some(ai) = f.linked_ai
        && !combat
    {
        tell_ai(world, ai, Span::Danger, "CORE TAMPERING DETECTED!");
    }
    let actor = Actor {
        client,
        mob,
        item: Some(tool),
    };
    // tg `base_item_interaction`: tool acts only out of combat mode.
    if let Some((kind, _)) = tool_of(world, tool) {
        if combat {
            return false;
        }
        if right {
            return kind == ToolKind::Multitool && toggle_transmitters(world, mob, target);
        }
        return tool_act(world, actor, kind, target, &f);
    }
    if f.state == CoreState::Finished || right {
        return false;
    }
    let path = path_of(world, tool);
    if is_under(&path, AI_CORE_BOARD) {
        if f.state != CoreState::Empty {
            return false;
        }
        put_inside(world, tool, target);
        if let Some(mut fr) = world.get_mut::<CoreFrame>(target) {
            fr.board = Some(tool);
        }
        set_state(world, target, CoreState::Circuit);
        sound(world, target, "sound/items/deconstruct.ogg");
        return true;
    }
    if is_under(&path, CABLE) {
        if f.state != CoreState::Screwed {
            return false;
        }
        if !tool_usable(world, tool, 5, 0.0) {
            alert(world, mob, target, "not enough cable!");
            return true;
        }
        alert(world, mob, target, "adding cable...");
        crate::tools::use_tool(world, actor, target, 20.0, 5, Job::AiCore(CoreJob::Cable));
        return true;
    }
    if is_under(&path, super::mmi::PROCESSOR) {
        if f.state != CoreState::Cabled || f.mmi.is_some() {
            return false;
        }
        install_mmi(world, client, mob, tool, target);
        return true;
    }
    if is_under(&path, RGLASS) {
        if f.state != CoreState::Cabled {
            return false;
        }
        if f.mmi.is_none() {
            alert(world, mob, target, "needs a processor!");
            return true;
        }
        if !tool_usable(world, tool, 2, 0.0) {
            alert(world, mob, target, "not enough reinforced glass!");
            return true;
        }
        crate::tools::use_tool(world, actor, target, 20.0, 2, Job::AiCore(CoreJob::Glass));
        return true;
    }
    false
}

fn sound(world: &mut World, core: Entity, file: &str) {
    if let Some(&pos) = world.get::<TilePos>(core) {
        playsound(world, PlaySound::new(pos, file, 50.0, true));
    }
}

/// Whether the processor's brainmob suicided (tg `suicide_check`, `suicided()`).
fn suicided(world: &World, mmi: Option<Entity>) -> bool {
    mmi.and_then(|m| world.get::<Occupant>(m))
        .is_some_and(|o| world.get::<Suicided>(o.0).is_some())
}

/// tg `install_mmi`: an inactive processor only after "make an inactive AI?".
fn install_mmi(world: &mut World, client: Entity, user: Entity, mmi: Entity, core: Entity) {
    if world.get::<BrainProcessor>(mmi).is_none() && super::mmi::processor(world, mmi).is_none() {
        return;
    }
    if super::mmi::brain_check(world, client, mmi).is_some() {
        // `allow_ai` is on in the shipped config; job bans: docs/parity/admin.
        install_processor(world, mmi, core);
        return;
    }
    let word = brain_word(world, mmi);
    let prompt = ss13_tgui::prompt::ask_world(
        world,
        Ask::new(
            client,
            user,
            format!("Installing AI {word}"),
            format!("This {word} is inactive, would you like to make an inactive AI?"),
            PromptKind::Alert {
                buttons: vec!["Yes".to_owned(), "No".to_owned()],
                autofocus: true,
            },
        ),
    );
    world
        .entity_mut(prompt)
        .insert(CorePrompt::InactiveMmi { core, user, mmi });
}

/// The core's questions answered: rechecked at the moment of effect.
fn prompt_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.answer.clone()))
        .collect();
    for (prompt, answer) in pending {
        let Some(&CorePrompt::InactiveMmi { core, user, mmi }) = world.get::<CorePrompt>(prompt)
        else {
            continue;
        };
        if answer != Some(PromptAnswer::Button(0)) {
            continue;
        }
        // tg `QDELETED(...) || !user.is_holding(mmi) || !Adjacent(user)`.
        let holding = world.get::<Inventory>(user).is_some_and(|i| i.holds(mmi));
        let near = crate::martial::adjacent(world, user, core);
        let Some(f) = world.get::<CoreFrame>(core).cloned() else {
            continue;
        };
        if !holding || !near {
            continue;
        }
        if suicided(world, Some(mmi)) {
            let word = brain_word(world, mmi);
            alert(world, user, core, &format!("{word} is useless!"));
            continue;
        }
        if f.state == CoreState::Cabled && f.mmi.is_none() {
            install_processor(world, mmi, core);
        }
    }
}

/// `transferItemToLoc(mmi, src)`: the processor goes in.
fn install_processor(world: &mut World, processor: Entity, core: Entity) {
    if world.get::<BrainProcessor>(processor).is_none()
        && super::mmi::processor(world, processor).is_none()
    {
        return;
    }
    put_inside(world, processor, core);
    if let Some(mut f) = world.get_mut::<CoreFrame>(core) {
        f.mmi = Some(processor);
    }
    refresh_look(world, core);
}

/// The processor's brainmob with a present client (tg `core_mmi.brainmob.mind`).
fn active_mind(world: &mut World, f: &CoreFrame) -> Option<(Entity, Entity)> {
    let Occupant(mob) = world.get::<Occupant>(f.mmi?).copied()?;
    match brainmob::mind_of(world, mob)? {
        Mind::Client(client) => Some((mob, client)),
        Mind::Ghost(_) => None,
    }
}

/// Whether the core's processor holds a mind (tg `core_mmi?.brainmob?.mind`).
pub fn has_mind(world: &mut World, core: Entity) -> bool {
    let Some(f) = world.get::<CoreFrame>(core).cloned() else {
        return false;
    };
    f.mmi
        .and_then(|m| world.get::<Occupant>(m).copied())
        .is_some_and(|Occupant(mob)| brainmob::mind_of(world, mob).is_some())
}

/// tg `multitool_act`: the core into the multitool's buffer.
fn save_to_buffer(world: &mut World, user: Entity, tool: Entity, core: Entity) {
    crate::tools::set_multitool_buffer(world, tool, core);
    alert(world, user, core, "core saved to buffer");
}

/// tg `latejoin_inactive/multitool_act_secondary`. False for any other core.
fn toggle_transmitters(world: &mut World, user: Entity, core: Entity) -> bool {
    let Some(mut latejoin) = world.get_mut::<LatejoinCore>(core) else {
        return false;
    };
    latejoin.active = !latejoin.active;
    let text = if latejoin.active {
        "activated transmitters"
    } else {
        "deactivated transmitters"
    };
    alert(world, user, core, text);
    true
}

/// tg `/obj/machinery/ai_law_rack/multitool_act` with a core in the buffer: the core's new AI
/// links to this rack. False for anything else (the rack opens its window).
fn link_rack(world: &mut World, user: Entity, tool: Entity, rack: Entity) -> bool {
    if world.get::<super::law_rack::LawRack>(rack).is_none()
        || tool_of(world, tool).map(|(k, _)| k) != Some(ToolKind::Multitool)
        || world.get::<CombatMode>(user).is_some_and(|c| c.0)
    {
        return false;
    }
    let Some(core) = crate::tools::multitool_buffer(world, tool).filter(|&c| is_core(world, c))
    else {
        return false;
    };
    if frame(world, core).is_none() {
        return false;
    }
    if let Some(mut f) = world.get_mut::<CoreFrame>(core) {
        f.default_link = Some(rack);
    }
    balloon_alert(world, user, rack, "linked core to rack");
    true
}

/// tg `latejoin_inactive/is_available`: still unclaimed, transmitting, in a `BLOBS_ALLOWED`
/// area with equipment power, on a station level, on a floor (or a lift platform).
pub fn latejoin_available(world: &World, core: Entity) -> bool {
    let Some(latejoin) = world.get::<LatejoinCore>(core) else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(core) else {
        return false;
    };
    if !latejoin.available || !latejoin.active {
        return false;
    }
    let (_, flags) = crate::teleport::area_flags(world, pos);
    if flags & crate::antag::blob::BLOBS_ALLOWED == 0
        || super::ai_power::lacks_power(world, pos)
        || !crate::events::controller::station_levels(world).contains(&pos.z)
    {
        return false;
    }
    let floor = crate::construction::turf_at(world, pos)
        .and_then(|t| crate::construction::path_of(world, t))
        .is_some_and(|p| is_under(&p, "/turf/open/floor"));
    floor
        || world
            .resource::<ss13_world::SpatialIndex>()
            .on_tile(pos)
            .iter()
            .any(|&e| path_of(world, e).starts_with("/obj/structure/transport/linear"))
}

fn tool_act(world: &mut World, actor: Actor, kind: ToolKind, core: Entity, f: &CoreFrame) -> bool {
    let user = actor.mob;
    let tool = actor.item.expect("a tool");
    let say = |world: &mut World, text: &str| alert(world, user, core, text);
    let drop_at = world.get::<TilePos>(core).copied();
    match kind {
        ToolKind::Welder => {
            if f.state != CoreState::Empty {
                say(world, "frame has to be empty!");
            } else if !tool_usable(world, tool, 1, 0.0) {
                let text = unusable_message(world, tool, 1);
                tell(world, actor.client, Span::Warning, text);
            } else {
                crate::tools::use_tool(world, actor, core, 20.0, 1, Job::AiCore(CoreJob::Melt));
            }
        }
        ToolKind::Wrench => {
            if f.state == CoreState::Finished {
                say(world, "can't be unanchored while operational!");
            } else {
                let anchored = anchored(world, core);
                crate::tools::use_tool(
                    world,
                    actor,
                    core,
                    20.0,
                    0,
                    Job::AiCore(CoreJob::Unfasten { anchored }),
                );
            }
        }
        ToolKind::Screwdriver => match f.state {
            CoreState::Empty => say(world, "nothing to screw in there!"),
            CoreState::Circuit => {
                set_state(world, core, CoreState::Screwed);
                say(world, "board secured");
            }
            CoreState::Screwed => {
                set_state(world, core, CoreState::Circuit);
                say(world, "board unsecured");
            }
            CoreState::Cabled => say(world, "can't reach the board!"),
            CoreState::Glassed => {
                if !anchored(world, core) {
                    say(world, "isn't anchored!");
                } else if suicided(world, f.mmi) {
                    say(world, "processor is completely useless!");
                } else if active_mind(world, f).is_some() {
                    if let Some(ai) = structure_to_mob(world, core) {
                        alert(world, user, ai, "connected monitor and neural network");
                    }
                } else {
                    set_state(world, core, CoreState::Finished);
                    say(world, "connected monitor");
                }
            }
            CoreState::Finished => {
                if active_mind(world, f).is_none() || suicided(world, f.mmi) {
                    say(world, "processor is inactive!");
                } else if !anchored(world, core) {
                    say(world, "anchor it first!");
                } else {
                    say(world, "connecting neural network...");
                    crate::tools::use_tool(
                        world,
                        actor,
                        core,
                        100.0,
                        0,
                        Job::AiCore(CoreJob::Connect),
                    );
                }
            }
        },
        ToolKind::Crowbar => match f.state {
            CoreState::Empty => say(world, "nothing to pry out!"),
            CoreState::Circuit => {
                if let (Some(board), Some(at)) = (f.board, drop_at) {
                    take_out(world, board, at);
                }
                if let Some(mut fr) = world.get_mut::<CoreFrame>(core) {
                    fr.board = None;
                }
                set_state(world, core, CoreState::Empty);
            }
            CoreState::Screwed => say(world, "won't budge!"),
            CoreState::Cabled => match (f.mmi, drop_at) {
                (Some(mmi), Some(at)) => {
                    take_out(world, mmi, at);
                    if let Some(mut fr) = world.get_mut::<CoreFrame>(core) {
                        fr.mmi = None;
                    }
                    refresh_look(world, core);
                }
                _ => say(world, "nothing to pry out!"),
            },
            CoreState::Glassed => {
                if let Some(at) = drop_at {
                    crate::construction::spawn_stack(world, RGLASS, at, 2);
                }
                set_state(world, core, CoreState::Cabled);
            }
            CoreState::Finished => say(world, "display is on!"),
        },
        ToolKind::Wirecutters => match f.state {
            CoreState::Empty | CoreState::Circuit => say(world, "nothing to cut!"),
            CoreState::Screwed => return false,
            CoreState::Cabled => {
                if let Some(mmi) = f.mmi {
                    let word = brain_word(world, mmi);
                    say(world, &format!("{word} in the way!"));
                } else {
                    if let Some(at) = drop_at {
                        crate::construction::spawn_stack(world, CABLE, at, 5);
                    }
                    set_state(world, core, CoreState::Screwed);
                }
            }
            CoreState::Glassed => say(world, "nothing left to cut!"),
            CoreState::Finished => set_state(world, core, CoreState::Glassed),
        },
        ToolKind::Multitool => save_to_buffer(world, user, tool, core),
    }
    true
}

/// The timed step's effect, if the frame is still in the state it started from (tg
/// `CHECK_STATE_CALLBACK`).
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: CoreJob) {
    if matches!(
        job,
        CoreJob::AiBolts { .. } | CoreJob::AiPanel { .. } | CoreJob::AiDisconnect
    ) {
        super::ai_defense::complete(world, mob, action, job);
        return;
    }
    let core = action.target;
    let Some(f) = world.get::<CoreFrame>(core).cloned() else {
        return;
    };
    let consume = |world: &mut World| {
        action
            .item
            .is_none_or(|i| crate::tools::consume(world, i, action.amount))
    };
    match job {
        CoreJob::Melt => {
            if f.state != CoreState::Empty || !consume(world) {
                return;
            }
            // tg `atom_deconstruct`: 4 plasteel (an empty frame holds nothing else).
            if let Some(&at) = world.get::<TilePos>(core) {
                crate::construction::spawn_stack(world, PLASTEEL, at, 4);
            }
            despawn_core(world, core);
        }
        CoreJob::Unfasten { anchored: was } => {
            if f.state == CoreState::Finished || anchored(world, core) != was {
                return;
            }
            world.entity_mut(core).insert(Anchored(!was));
            sound(world, core, "sound/items/tools/ratchet.ogg");
        }
        CoreJob::Cable => {
            if f.state == CoreState::Screwed && consume(world) {
                set_state(world, core, CoreState::Cabled);
            }
        }
        CoreJob::Glass => {
            if f.state == CoreState::Cabled && f.mmi.is_some() && consume(world) {
                set_state(world, core, CoreState::Glassed);
            }
        }
        CoreJob::Connect => {
            if f.state != CoreState::Finished {
                return;
            }
            match structure_to_mob(world, core) {
                Some(ai) => alert(world, mob, ai, "connected neural network"),
                None => alert(world, mob, core, "processor is inactive!"),
            }
        }
        CoreJob::AiBolts { .. } | CoreJob::AiPanel { .. } | CoreJob::AiDisconnect => {}
    }
}

/// tg `ai_structure_to_mob`: the processor's mind becomes an AI on the core's tile, linked to
/// the core's saved rack; the core and the processor are gone. `None` without a present mind,
/// for a suicided one or without the AI's prototype.
pub fn structure_to_mob(world: &mut World, core: Entity) -> Option<Entity> {
    let f = world.get::<CoreFrame>(core).cloned()?;
    if suicided(world, f.mmi) {
        return None;
    }
    let (mob, client) = active_mind(world, &f)?;
    let pos = *world.get::<TilePos>(core)?;
    let name = world
        .get::<Name>(mob)
        .map_or_else(|| "ИИ".to_owned(), |n| n.as_str().to_owned());
    let mmi = f.mmi?;
    let organic = !is_under(&path_of(world, mmi), super::mmi::POSIBRAIN);
    // The brainmob loses its radio first; the new AI's `attach_client` despawns it.
    super::mmi::set_brainmob(world, mmi, None);
    let ai = super::ai::spawn_ai_linked(world, client, pos, &name, None, f.default_link)?;
    if organic {
        world.entity_mut(ai).insert(OrganicBrain);
    }
    despawn_core(world, core);
    deadchat_online(world, ai, pos);
    info!("{name} ({client}) brought online as AI {ai} at {pos:?}");
    Some(ai)
}

/// tg `deadchat_broadcast(" has been brought online at <b>[area]</b>.")`.
fn deadchat_online(world: &mut World, ai: Entity, pos: TilePos) {
    let name = crate::security::name_of(world, ai);
    let area = crate::bots::area_name(world, pos);
    let clients: Vec<Entity> = world
        .query_filtered::<&PlayerMob, With<crate::ghost::Ghost>>()
        .iter(world)
        .map(|p| p.client)
        .collect();
    world.write_message(SendChat {
        clients,
        message: ChatMessage {
            channel: ChatChannel::Local,
            segments: vec![
                ChatSegment::new(Span::Name, name),
                ChatSegment::new(Span::Emote, " has been brought online at "),
                ChatSegment::new(Span::Bold, area),
                ChatSegment::new(Span::Emote, "."),
            ],
        },
    });
}

/// Whether an AI mob may be uploaded into `core`: finished, without an active mind or a
/// suicided processor (tg `/obj/structure/ai_core/transfer_ai`). The refusal, else: empty for
/// a silent one.
pub fn upload_refusal(world: &mut World, core: Entity) -> Option<String> {
    let Some(f) = frame(world, core) else {
        return Some(String::new());
    };
    if f.state != CoreState::Finished {
        return Some(String::new());
    }
    let name = crate::security::name_of(world, core);
    if has_mind(world, core) {
        return Some(format!("{name} already contains an active mind!"));
    }
    if let Some(mmi) = f.mmi.filter(|&m| suicided(world, Some(m))) {
        let word = brain_word(world, mmi);
        return Some(format!("{word} installed in {name} is completely useless!"));
    }
    None
}

/// tg `transfer_ai(AI_TRANS_FROM_CARD)`'s copies onto the AI before the core goes: the board's
/// backup battery, and `posibrain_inside` from the core's processor.
pub fn take_upload(world: &mut World, core: Entity, ai: Entity) {
    let Some(f) = world.get::<CoreFrame>(core).cloned() else {
        return;
    };
    let battery = f
        .board
        .and_then(|b| world.get::<BoardBattery>(b))
        .map_or(BOARD_BATTERY, |b| b.0);
    if let Some(mut power) = world.get_mut::<super::ai_power::AiPower>(ai) {
        power.battery = battery;
    }
    let organic = f
        .mmi
        .is_some_and(|m| !is_under(&path_of(world, m), super::mmi::POSIBRAIN));
    if organic {
        world.entity_mut(ai).insert(OrganicBrain);
    } else {
        world.entity_mut(ai).remove::<OrganicBrain>();
    }
}

/// tg `/obj/structure/ai_core/examine` and the networked core's.
pub fn examine_lines(world: &World, core: Entity, lines: &mut Vec<crate::examine::Line>) {
    let path = path_of(world, core);
    if world.get::<CoreFrame>(core).is_none() && !is_under(&path, AI_CORE) {
        return;
    }
    let latejoin = is_under(&path, LATEJOIN_CORE);
    let (state, mmi) = world.get::<CoreFrame>(core).map_or(
        (
            if latejoin {
                CoreState::Finished
            } else {
                CoreState::Empty
            },
            None,
        ),
        |f| (f.state, f.mmi),
    );
    let bolts = if anchored(world, core) || (latejoin && world.get::<Anchored>(core).is_none()) {
        "tightened"
    } else {
        "loosened"
    };
    lines.push((
        Span::Notice,
        format!("It has some bolts that look {bolts}."),
    ));
    let station = world
        .get::<TilePos>(core)
        .is_some_and(|p| crate::events::controller::station_levels(world).contains(&p.z));
    lines.push((
        Span::Notice,
        format!(
            "Save this core to a multitool's buffer and upload it to a module rack to \
             automatically link it on first boot. Otherwise, it will link{} to the first rack \
             found.",
            if station {
                " to the station's core rack or"
            } else {
                ""
            }
        ),
    ));
    // tg `core_mmi?.brainmob?.mind && !suicide_check()`; read-only here: a present player.
    let mind = mmi
        .and_then(|m| world.get::<Occupant>(m))
        .is_some_and(|o| world.get::<PlayerMob>(o.0).is_some())
        && !suicided(world, mmi);
    let text = match state {
        CoreState::Empty => {
            "There is a slot for a circuit board, the frame can be melted down.".to_owned()
        }
        CoreState::Circuit => {
            "The circuit board can be screwed into place or pried out.".to_owned()
        }
        CoreState::Screwed => {
            "The frame can be wired, the circuit board can be unfastened.".to_owned()
        }
        CoreState::Cabled => match mmi {
            Some(m) => format!(
                "There is a slot for a reinforced glass panel, the {} could be pried out.",
                brain_word(world, m)
            ),
            None => "There are wires which could be hooked up to an MMI or positronic brain, or \
                     cut."
                .to_owned(),
        },
        CoreState::Glassed => format!(
            "The monitor {}can be screwed in, the panel can be pried out.",
            if mind { "and neural interface " } else { "" }
        ),
        CoreState::Finished => format!(
            "The monitor's connection can be cut{}",
            if mind {
                " the neural interface can be screwed in."
            } else {
                "."
            }
        ),
    };
    lines.push((Span::Notice, text));
    if latejoin {
        let active = world.get::<LatejoinCore>(core).is_none_or(|l| l.active);
        let (on, verb) = if active {
            ("on", "deactivate")
        } else {
            ("off", "activate")
        };
        lines.push((Span::Info, format!("Its transmitter seems to be {on}.")));
        lines.push((
            Span::Notice,
            format!("You could {verb} it by right clicking with a multitool."),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::StoredIn;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Time>();
        world
    }

    fn spawn_frame(world: &mut World, state: CoreState) -> Entity {
        world
            .spawn((
                DmObj {
                    path: AI_CORE.into(),
                    ..default()
                },
                TilePos::new(2, 2, 1),
                CoreFrame {
                    state,
                    board: None,
                    mmi: None,
                    linked_ai: None,
                    default_link: None,
                },
                Anchored(true),
            ))
            .id()
    }

    #[test]
    fn a_frame_is_made_from_its_type() {
        let mut world = world();
        let plain = world
            .spawn(DmObj {
                path: AI_CORE.into(),
                ..default()
            })
            .id();
        let latejoin = world
            .spawn(DmObj {
                path: LATEJOIN_CORE.into(),
                ..default()
            })
            .id();
        assert_eq!(frame(&mut world, plain).unwrap().state, CoreState::Empty);
        assert_eq!(world.get::<Anchored>(plain), Some(&Anchored(false)));
        assert_eq!(
            frame(&mut world, latejoin).unwrap().state,
            CoreState::Finished
        );
        assert_eq!(world.get::<Anchored>(latejoin), Some(&Anchored(true)));
        assert_eq!(
            world.get::<LatejoinCore>(latejoin),
            Some(&LatejoinCore::default())
        );
        assert!(world.get::<LatejoinCore>(plain).is_none());
    }

    #[test]
    fn an_empty_finished_core_takes_an_upload_and_a_glassed_one_does_not() {
        let mut world = world();
        let finished = spawn_frame(&mut world, CoreState::Finished);
        let glassed = spawn_frame(&mut world, CoreState::Glassed);
        assert_eq!(upload_refusal(&mut world, finished), None);
        assert!(upload_refusal(&mut world, glassed).is_some());
    }

    #[test]
    fn a_suicided_processor_refuses_the_upload_and_the_mind() {
        let mut world = world();
        let core = spawn_frame(&mut world, CoreState::Finished);
        let mmi = world
            .spawn(DmObj {
                path: super::super::mmi::POSIBRAIN.into(),
                ..default()
            })
            .id();
        let brainmob = world.spawn(Suicided).id();
        world.entity_mut(mmi).insert(Occupant(brainmob));
        world.get_mut::<CoreFrame>(core).unwrap().mmi = Some(mmi);
        let why = upload_refusal(&mut world, core).unwrap();
        assert!(why.starts_with("brain installed in "), "{why}");
        assert!(why.ends_with(" is completely useless!"), "{why}");
        assert!(structure_to_mob(&mut world, core).is_none());
    }

    #[test]
    fn the_upload_takes_the_board_battery_and_the_brain_kind() {
        let mut world = world();
        let core = spawn_frame(&mut world, CoreState::Finished);
        let board = world.spawn(BoardBattery(57.0)).id();
        let mmi = world
            .spawn(DmObj {
                path: super::super::mmi::MMI.into(),
                ..default()
            })
            .id();
        {
            let mut f = world.get_mut::<CoreFrame>(core).unwrap();
            f.board = Some(board);
            f.mmi = Some(mmi);
        }
        let ai = world.spawn(super::super::ai_power::AiPower::default()).id();
        take_upload(&mut world, core, ai);
        assert_eq!(
            world
                .get::<super::super::ai_power::AiPower>(ai)
                .unwrap()
                .battery,
            57.0
        );
        assert!(world.get::<OrganicBrain>(ai).is_some());
    }

    #[test]
    fn a_linked_core_returns_its_ai_to_its_tile() {
        let mut world = world();
        let frame = spawn_frame(&mut world, CoreState::Finished);
        let apc = world.spawn(TilePos::new(5, 5, 1)).id();
        let ai = world.spawn(StoredIn(apc)).id();
        link(&mut world, ai, frame);
        assert_eq!(world.get::<CoreFrame>(frame).unwrap().linked_ai, Some(ai));
        assert!(resolve_link(&mut world, ai));
        assert_eq!(world.get::<TilePos>(ai), Some(&TilePos::new(2, 2, 1)));
        assert!(world.get_entity(frame).is_err());
        assert!(world.get::<LinkedCore>(ai).is_none());
        assert!(!resolve_link(&mut world, ai));
    }
}
