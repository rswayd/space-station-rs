//! A held item on a closet (server), after tg `closets.dm`: `tool_act` out of combat mode
//! (`welder_act`, `wrench_act_secondary`, `screwdriver_act`, `crowbar_act`, `multitool_act`,
//! BandaStation's lock picking, [`super::picklock`]), then `item_interaction`; a right click is
//! `item_interaction_secondary` -> `attack_hand`. Whatever is not taken here is hit with the
//! item (`crate::obj_damage::attackby`).
//!
//! - A welder that is the closet's `cutting_tool` cuts an open closet apart in 4 s
//!   (`deconstruct(TRUE)`); else it welds a closed one shut, or open again, in 4 s
//!   (`can_weld_shut`). Another `cutting_tool` (wirecutters on cardboard, a crowbar on wooden
//!   crates) cuts an open one apart at once.
//! - A wrench's right click bolts it to the floor or loosens it (`anchorable`, not in space).
//! - Airlock electronics go into a plain closet in 4 s (it becomes secure with their access); a
//!   screwdriver takes them out of an unlocked secure one in 4 s (not past a card reader); a
//!   card reader goes into an unlocked secure one in 4 s, a crowbar pries it out in 4 s.
//! - An ID on a closed, unlocked closet with a card reader picks its access
//!   (`access_choices`): "Personal" (only that card), "Job" (the card's access), "None".
//! - On an open closet any other item is put on its tile (combat mode: hit); on a closed one an
//!   ID toggles the lock.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, ask_world};

use super::{Closet, InCloset};
use crate::airlock_construction::{AirlockElectronics, ELECTRONICS};
use crate::balloon::balloon_alert;
use crate::click_handlers::ClickCtx;
use crate::construction::Job;
use crate::health::Stat;
use crate::inventory::{CarriedBy, Inventory};
use crate::server::PlayerMob;
use crate::sound::{PlaySound, playsound};
use crate::tools::{Actor, DoAfter, ToolKind, tell, tool_of, use_tool};

pub const CARD_READER: &str = "/obj/item/stock_parts/card_reader";
/// `card_reader_choices`, and a personal closet's `access_choices`.
pub const ACCESS_CHOICES: [&str; 3] = ["Personal", "Job", "None"];
pub const PERSONAL_CHOICES: [&str; 1] = ["Personal"];
/// `use_tool`/`do_after(user, 4 SECONDS)` of every step here.
const STEP_DS: f32 = 40.0;
/// The wrench's `usesound` (`play_tool_sound(src, 75)`).
const RATCHET: &str = "sound/items/tools/ratchet.ogg";
/// `INDESTRUCTIBLE` (`resistance_flags`).
const INDESTRUCTIBLE: u32 = crate::obj_damage::INDESTRUCTIBLE;

/// The timed steps ([`Job::Closet`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosetJob {
    Weld,
    Cut,
    InstallElectronics,
    RemoveElectronics,
    InstallCardReader,
    PryCardReader,
}

/// The access type question of an ID on a card reader.
#[derive(Component, Clone, Copy, Debug)]
struct AccessPrompt {
    closet: Entity,
    card: Entity,
}

/// `HeldOnTarget` on a closet: true when the click was the closet's.
pub fn item_interaction(world: &mut World, c: &ClickCtx) -> bool {
    let Some(held) = c.held else {
        return false;
    };
    let Some(state) = world.get::<Closet>(c.target).cloned() else {
        return false;
    };
    // `user in contents`: no reaching it from inside.
    if world.get::<InCloset>(c.mob).is_some() {
        return true;
    }
    let combat = crate::medical::surgery::combat_mode(world, c.mob);
    let actor = Actor {
        client: c.client,
        mob: c.mob,
        item: Some(held),
    };
    if !combat && tool_act(world, actor, c.target, &state, c.modifiers.right) {
        return true;
    }
    if c.modifiers.right {
        return super::attack_hand(world, c.mob, c.target);
    }
    interact(world, actor, c.target, &state, combat)
}

fn item_path(world: &World, item: Entity) -> String {
    world
        .get::<ss13_mapload::DmItem>(item)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}

/// `istype(tool, cutting_tool)`.
fn is_cutting_tool(world: &World, item: Entity, state: &Closet) -> bool {
    !state.cutting_tool.is_empty() && is_under(&item_path(world, item), &state.cutting_tool)
}

fn name(world: &World, e: Entity) -> String {
    crate::security::name_of(world, e)
}

/// tg `tool_act` (`_secondary` on a right click).
fn tool_act(world: &mut World, actor: Actor, closet: Entity, state: &Closet, right: bool) -> bool {
    let held = actor.item.expect("a held item");
    let Some((kind, _)) = tool_of(world, held) else {
        return false;
    };
    if right {
        return kind == ToolKind::Wrench && wrench_act_secondary(world, actor, closet, state);
    }
    let picklock = |world: &mut World| {
        super::picklock::tool_click(world, actor.client, actor.mob, closet, held)
    };
    match kind {
        ToolKind::Welder => welder_act(world, actor, closet, state),
        ToolKind::Screwdriver => screwdriver_act(world, actor, closet, state) || picklock(world),
        ToolKind::Crowbar => crowbar_act(world, actor, closet, state),
        ToolKind::Multitool => {
            super::multitool_act(world, actor.mob, closet, held) || picklock(world)
        }
        ToolKind::Wirecutters => picklock(world),
        _ => false,
    }
}

/// tg `welder_act`.
fn welder_act(world: &mut World, actor: Actor, closet: Entity, state: &Closet) -> bool {
    let held = actor.item.expect("a held item");
    if state.opened && is_cutting_tool(world, held, state) {
        let indestructible = world
            .get::<ss13_mapload::DmObj>(closet)
            .is_some_and(|o| o.resistance_flags & INDESTRUCTIBLE != 0);
        let what = name(world, closet);
        if indestructible {
            tell(
                world,
                actor.client,
                Span::Warning,
                format!("Вы не можете разрезать {what}!"),
            );
            return true;
        }
        if world.get::<DoAfter>(actor.mob).is_none()
            && use_tool(
                world,
                actor,
                closet,
                STEP_DS,
                0,
                Job::Closet(ClosetJob::Cut),
            )
        {
            tell(
                world,
                actor.client,
                Span::Notice,
                format!("Вы начинаете разрезать {what}..."),
            );
        }
        return true;
    }
    if !state.can_weld_shut {
        return false;
    }
    if world.get::<DoAfter>(actor.mob).is_none() {
        use_tool(
            world,
            actor,
            closet,
            STEP_DS,
            0,
            Job::Closet(ClosetJob::Weld),
        );
    }
    true
}

/// tg `wrench_act_secondary`.
fn wrench_act_secondary(world: &mut World, actor: Actor, closet: Entity, state: &Closet) -> bool {
    if !state.anchorable {
        balloon_alert(world, actor.mob, closet, "no anchor bolts!");
        return true;
    }
    let Some(&pos) = world.get::<TilePos>(closet) else {
        return true;
    };
    let anchored = crate::obj_damage::anchored(world, closet);
    // Loosening it in space is allowed.
    if !anchored && crate::construction::is_space(world, pos) {
        balloon_alert(world, actor.mob, closet, "nothing to anchor to!");
        return true;
    }
    crate::obj_damage::set_anchored(world, closet, !anchored);
    playsound(world, PlaySound::new(pos, RATCHET, 75.0, true));
    let text = if anchored { "unanchored" } else { "anchored" };
    crate::balloon::balloon_alert_to_viewers(world, actor.mob, text, None, &[]);
    true
}

/// tg `can_unscrew_airlock_electronics`.
fn can_unscrew(world: &mut World, user: Entity, closet: Entity, state: &Closet) -> bool {
    if !state.secure || state.opened {
        return false;
    }
    if state.card_reader {
        balloon_alert(world, user, closet, "attached to reader!");
        return false;
    }
    if state.locked {
        balloon_alert(world, user, closet, "unlock first!");
        return false;
    }
    true
}

/// tg `can_pryout_card_reader`.
fn can_pry_reader(world: &mut World, user: Entity, closet: Entity, state: &Closet) -> bool {
    if !state.card_reader || state.opened {
        return false;
    }
    if state.locked {
        balloon_alert(world, user, closet, "unlock first!");
        return false;
    }
    true
}

/// tg `can_install_airlock_electronics`.
fn can_install_electronics(
    world: &mut World,
    user: Entity,
    closet: Entity,
    state: &Closet,
) -> bool {
    if state.secure || !state.can_install_electronics || state.opened {
        return false;
    }
    if state.broken {
        balloon_alert(world, user, closet, "its broken!");
        return false;
    }
    if state.locked {
        balloon_alert(world, user, closet, "unlock first!");
        return false;
    }
    true
}

/// tg `can_install_card_reader`.
fn can_install_reader(world: &mut World, user: Entity, closet: Entity, state: &Closet) -> bool {
    if state.card_reader
        || !state.can_install_electronics
        || state.access_choices.is_empty()
        || state.opened
    {
        return false;
    }
    let refusal = if state.broken {
        "its broken!"
    } else if !state.secure {
        "no electronics inside!"
    } else if state.locked {
        "unlock first!"
    } else {
        return true;
    };
    balloon_alert(world, user, closet, refusal);
    false
}

/// `user.visible_message(others, own)` of a step's start.
fn begin(world: &mut World, user: Entity, own: String, others: String) {
    crate::chem::visible(world, user, &own, &others, Span::Notice);
}

/// tg `screwdriver_act`: the airlock electronics start coming out.
fn screwdriver_act(world: &mut World, actor: Actor, closet: Entity, state: &Closet) -> bool {
    if !can_unscrew(world, actor.mob, closet, state) {
        return false;
    }
    if world.get::<DoAfter>(actor.mob).is_some() {
        return true;
    }
    let job = Job::Closet(ClosetJob::RemoveElectronics);
    if use_tool(world, actor, closet, STEP_DS, 0, job) {
        let (who, what) = (name(world, actor.mob), name(world, closet));
        begin(
            world,
            actor.mob,
            format!("Вы начинаете снимать электронику с {what}..."),
            format!("{who} начинает снимать электронику с {what}."),
        );
    }
    true
}

/// tg `crowbar_act`: the card reader starts coming out.
fn crowbar_act(world: &mut World, actor: Actor, closet: Entity, state: &Closet) -> bool {
    if !can_pry_reader(world, actor.mob, closet, state) {
        return false;
    }
    if world.get::<DoAfter>(actor.mob).is_some() {
        return true;
    }
    let job = Job::Closet(ClosetJob::PryCardReader);
    if use_tool(world, actor, closet, STEP_DS, 0, job) {
        let (who, what) = (name(world, actor.mob), name(world, closet));
        begin(
            world,
            actor.mob,
            format!("Вы начинаете выковыривать считыватель карт из {what}..."),
            format!("{who} начинает выковыривать считыватель карт из {what}."),
        );
    }
    true
}

/// tg `closet/item_interaction` after the tools.
fn interact(world: &mut World, actor: Actor, closet: Entity, state: &Closet, combat: bool) -> bool {
    let held = actor.item.expect("a held item");
    let path = item_path(world, held);
    let (who, what) = (name(world, actor.mob), name(world, closet));
    let install = if is_under(&path, ELECTRONICS)
        && can_install_electronics(world, actor.mob, closet, state)
    {
        Some((
            ClosetJob::InstallElectronics,
            format!("Вы начинаете устанавливать электронику в {what}..."),
            format!("{who} устанавливает электронику в {what}."),
        ))
    } else if is_under(&path, CARD_READER) && can_install_reader(world, actor.mob, closet, state) {
        Some((
            ClosetJob::InstallCardReader,
            "Вы начинаете устанавливать считыватель карт.".to_owned(),
            format!("{who} устанавливает считыватель карт."),
        ))
    } else {
        None
    };
    if let Some((job, own, others)) = install {
        if world.get::<DoAfter>(actor.mob).is_none()
            && crate::tools::do_after(world, actor, closet, STEP_DS, 0, Job::Closet(job))
        {
            begin(world, actor.mob, own, others);
        }
        return true;
    }
    let card = crate::inventory::get_id(world, held);
    if let Some(card) = card
        && super::takes_registration(state)
    {
        match state.access_choices {
            [] => {}
            [only] => super::set_access_choice(world, actor.mob, closet, card, only),
            choices => ask_access(world, actor, closet, card, choices),
        }
        return true;
    }
    if state.opened {
        let welder = tool_of(world, held).is_some_and(|(k, _)| k == ToolKind::Welder);
        if !welder && is_cutting_tool(world, held, state) {
            crate::chem::visible(
                world,
                actor.mob,
                &format!("Вы разбираете {what}."),
                &format!("{who} разбирает {what}."),
                Span::Notice,
            );
            crate::obj_damage::deconstruct(world, closet, true);
            return true;
        }
        if combat {
            return false;
        }
        // tg `transfer_item_to_turf`.
        if world
            .get::<CarriedBy>(held)
            .is_some_and(|c| c.0 == actor.mob)
            && let Some(&pos) = world.get::<TilePos>(closet)
        {
            world.entity_mut(held).remove::<CarriedBy>().insert(pos);
        }
        return true;
    }
    if !combat || nobludgeon(world, held) {
        let Some(card) = card else {
            return false;
        };
        super::toggle_lock(world, Some(actor.mob), closet, Some(card));
        return true;
    }
    false
}

/// `NOBLUDGEON` (`item_flags`).
fn nobludgeon(world: &World, item: Entity) -> bool {
    world
        .get::<ss13_mapload::DmItem>(item)
        .is_some_and(|i| i.item_flags & (1 << 6) != 0)
}

/// `tgui_input_list(user, "Set Access Type", "Access Type", access_choices)`.
fn ask_access(world: &mut World, actor: Actor, closet: Entity, card: Entity, choices: &[&str]) {
    let ask = Ask::new(
        actor.client,
        actor.mob,
        "Access Type",
        "Set Access Type",
        PromptKind::List {
            items: choices.iter().map(|c| (*c).to_owned()).collect(),
            default: None,
        },
    );
    let prompt = ask_world(world, ask);
    world
        .entity_mut(prompt)
        .insert(AccessPrompt { closet, card });
}

/// The access type answers, revalidated: the body is the client's, conscious and next to the
/// closet, which still takes an ID, and the card is still in its hands.
pub(super) fn access_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, actor, answer) in pending {
        let Some(AccessPrompt { closet, card }) = world.get::<AccessPrompt>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Item(index)) = answer else {
            continue;
        };
        let (Some(&at), Some(&pos)) = (world.get::<TilePos>(actor), world.get::<TilePos>(closet))
        else {
            continue;
        };
        let holds_card = world.get::<Inventory>(actor).is_some_and(|inv| {
            inv.active_item()
                .is_some_and(|held| crate::inventory::get_id(world, held) == Some(card))
        });
        if world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client)
            || world.get::<Stat>(actor) != Some(&Stat::Conscious)
            || at.chebyshev(pos).is_none_or(|d| d > 1)
            || !holds_card
        {
            continue;
        }
        let Some(state) = world.get::<Closet>(closet) else {
            continue;
        };
        let Some(&choice) = state.access_choices.get(index) else {
            continue;
        };
        if super::takes_registration(state) {
            super::set_access_choice(world, actor, closet, card, choice);
        }
    }
}

/// tg `new /obj/item/electronics/airlock(drop_location())` with the closet's access.
pub(super) fn drop_electronics(world: &mut World, state: &Closet, pos: TilePos) {
    let Some(item) = crate::construction::spawn_obj(world, ELECTRONICS, pos) else {
        return;
    };
    let one_access = !state.req_one_access.is_empty();
    world.entity_mut(item).insert(AirlockElectronics {
        accesses: if one_access {
            state.req_one_access.clone()
        } else {
            state.req_access.clone()
        },
        one_access,
        ..default()
    });
}

/// The `do_after` item is still in the user's hands: it is used up.
fn use_up(world: &mut World, mob: Entity, item: Option<Entity>) -> bool {
    let Some(item) = item else {
        return false;
    };
    let Some(mut inventory) = world.get_mut::<Inventory>(mob) else {
        return false;
    };
    let Some(slot) = inventory.slot_of(item) else {
        return false;
    };
    *inventory.slot_mut(slot) = None;
    world.despawn(item);
    true
}

/// The end of a [`ClosetJob`]: the closet's state is checked again first.
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: ClosetJob) {
    let closet = action.target;
    let (Some(state), Some(&pos)) = (
        world.get::<Closet>(closet).cloned(),
        world.get::<TilePos>(closet),
    ) else {
        return;
    };
    let (who, what) = (name(world, mob), name(world, closet));
    match job {
        ClosetJob::Weld => {
            if state.opened {
                return;
            }
            let welded = !state.welded;
            world
                .get_mut::<Closet>(closet)
                .expect("checked above")
                .welded = welded;
            let (own, others) = if welded {
                (
                    format!("Вы завариваете {what}."),
                    format!("{who} заваривает {what}."),
                )
            } else {
                (
                    format!("Вы развариваете {what}."),
                    format!("{who} разваривает {what}."),
                )
            };
            crate::chem::visible(world, mob, &own, &others, Span::Notice);
            super::refresh_look(world, closet);
        }
        ClosetJob::Cut => {
            if !state.opened {
                return;
            }
            crate::chem::visible(
                world,
                mob,
                &format!("Вы разрезаете {what}."),
                &format!("{who} разрезает {what}."),
                Span::Notice,
            );
            crate::obj_damage::deconstruct(world, closet, true);
        }
        ClosetJob::InstallElectronics => {
            if !can_install_electronics(world, mob, closet, &state) {
                return;
            }
            let electronics = action
                .item
                .map(|item| crate::airlock_construction::electronics_of(world, item))
                .unwrap_or_default();
            if !use_up(world, mob, action.item) {
                return;
            }
            let mut live = world.get_mut::<Closet>(closet).expect("checked above");
            // `inherit_airlock_electronics_access`.
            if electronics.one_access {
                live.req_one_access = electronics.accesses;
                live.req_access.clear();
            } else {
                live.req_access = electronics.accesses;
                live.req_one_access.clear();
            }
            live.secure = true;
            balloon_alert(world, mob, closet, "electronics installed");
            super::refresh_look(world, closet);
        }
        ClosetJob::InstallCardReader => {
            if !can_install_reader(world, mob, closet, &state) || !use_up(world, mob, action.item) {
                return;
            }
            world
                .get_mut::<Closet>(closet)
                .expect("checked above")
                .card_reader = true;
            balloon_alert(world, mob, closet, "card reader installed");
        }
        ClosetJob::RemoveElectronics => {
            if !can_unscrew(world, mob, closet, &state) {
                return;
            }
            drop_electronics(world, &state, pos);
            let mut live = world.get_mut::<Closet>(closet).expect("checked above");
            live.req_access.clear();
            live.req_one_access.clear();
            live.owner = None;
            live.secure = false;
            balloon_alert(world, mob, closet, "electronics removed");
            super::refresh_look(world, closet);
        }
        ClosetJob::PryCardReader => {
            if !can_pry_reader(world, mob, closet, &state) {
                return;
            }
            crate::construction::spawn_obj(world, CARD_READER, pos);
            world
                .get_mut::<Closet>(closet)
                .expect("checked above")
                .card_reader = false;
            balloon_alert(world, mob, closet, "card reader removed");
        }
    }
}
