//! R&D servers and the techweb links of the R&D machines (server), after tg
//! `/obj/machinery/rnd/server` and `/obj/machinery/rnd/server/master` (`server.dm`) and the
//! `multitool_act`s of `rdmachines.dm`, `rdconsole.dm` and `server_control.dm`.
//!
//! - A multitool on a server saves its techweb to the multitool's buffer (the buffer holds the
//!   server). With such a buffer, a multitool on an R&D machine with its panel shut, an R&D
//!   console or a server control console links it to that techweb: the station has one
//!   techweb, so nothing changes but the control console's message.
//! - The master server keeps the theft objective's source code hard drive. Only antagonists find
//!   its hatch; anyone else's tool: "you can't find an obvious maintenance hatch!". A screwdriver
//!   takes the 4 front panel screws (7.5 s each), a crowbar pries the drive loose (15 s),
//!   wirecutters cut its 6 wires (7.5 s each) and the drive comes out into the hand. The
//!   techweb's `income_modifier` halves when the drive comes out and when the server is
//!   destroyed with it.
// shortcut: the buffer names the server, not the techweb, on examine; no ninja overload
// (`overload_source_code_hdd`) and no hard drive panel overlay. Add with ninjas and the server's
// overlays.

use bevy::prelude::*;
use ss13_mapload::DmTool;
use ss13_shared::chat::Span;

use super::points::ResearchServer;
use super::techweb::Techweb;
use crate::click_handlers::ClickCtx;
use crate::construction::{Job, panel_open, spawn_obj};
use crate::inventory::Inventory;
use crate::tools::{
    Actor, ToolKind, multitool_buffer, set_multitool_buffer, tell, tool_of, use_tool,
};

pub const MASTER_SERVER: &str = "/obj/machinery/rnd/server/master";
pub const SOURCE_CODE_HDD: &str = ss13_mapload::runtime::SOURCE_CODE_HDD;
/// Deciseconds: each screw and each wire, the housing.
const SCREW_DS: f32 = 75.0;
const PRY_DS: f32 = 150.0;
const FRONT_PANEL_SCREWS: u32 = 4;
const HDD_WIRES: u32 = 6;

/// `HDD_PANEL_CLOSED` .. `HDD_CUT_LOOSE`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HddState {
    #[default]
    PanelClosed,
    PanelOpen,
    Pried,
    CutLoose,
}

/// The master server's `deconstruction_state`, `front_panel_screws` and `hdd_wires`.
#[derive(Component, Clone, Copy, Debug)]
pub struct MasterServer {
    pub state: HddState,
    pub screws: u32,
    pub wires: u32,
}

impl Default for MasterServer {
    fn default() -> Self {
        Self {
            state: HddState::PanelClosed,
            screws: FRONT_PANEL_SCREWS,
            wires: HDD_WIRES,
        }
    }
}

/// A timed step of the hard drive theft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerJob {
    Screw,
    Pry,
    Cut,
}

fn combat(world: &World, mob: Entity) -> bool {
    world
        .get::<crate::combat::CombatMode>(mob)
        .is_some_and(|c| c.0)
}

/// `user.is_antag()`.
fn is_antag(world: &World, mob: Entity) -> bool {
    world.get::<crate::antag::AntagHudData>(mob).is_some()
}

/// The R&D machines' held-item clicks before the tool and wire handlers: the destructive
/// analyzer's insertion, the master server's hatch and the multitool links. True when the click
/// was theirs.
pub fn held_on_target(world: &mut World, ctx: &ClickCtx) -> bool {
    let Some(held) = ctx.held else {
        return false;
    };
    let target = ctx.target;
    if super::analyzer::base_item_interaction(
        world,
        ctx.client,
        ctx.mob,
        held,
        target,
        ctx.modifiers.right,
    ) {
        return true;
    }
    let actor = Actor {
        client: ctx.client,
        mob: ctx.mob,
        item: Some(held),
    };
    if world.get::<MasterServer>(target).is_some() {
        return master_interaction(world, actor, held, target);
    }
    if tool_of(world, held).map(|t| t.0) != Some(ToolKind::Multitool) || combat(world, ctx.mob) {
        return false;
    }
    multitool_act(world, actor, held, target)
}

/// The `multitool_act`s: a server saves its techweb, the others link to the buffer's.
fn multitool_act(world: &mut World, actor: Actor, tool: Entity, target: Entity) -> bool {
    let buffered_web =
        multitool_buffer(world, tool).is_some_and(|b| world.get::<ResearchServer>(b).is_some());
    if world.get::<ResearchServer>(target).is_some() {
        if !world.contains_resource::<Techweb>() {
            return false;
        }
        set_multitool_buffer(world, tool, target);
        tell(
            world,
            actor.client,
            Span::Notice,
            "saved to multitool buffer",
        );
        return true;
    }
    if world
        .get::<super::server_control::ServerControl>(target)
        .is_some()
    {
        if buffered_web {
            tell(world, actor.client, Span::Notice, "techweb connected");
        }
        return true;
    }
    if world.get::<super::console::RdConsole>(target).is_some()
        && world
            .get::<crate::modpc::pda::ModularComputer>(target)
            .is_none()
    {
        // `stored_research = tool.buffer`: the one station techweb.
        return true;
    }
    // `/obj/machinery/rnd/multitool_act` with the panel shut (an open panel shows the wires); the
    // E.X.P.E.R.I-MENTOR's own takes only its wires.
    let rnd = world.get::<super::lathe::Lathe>(target).is_some()
        || world.get::<super::analyzer::Analyzer>(target).is_some();
    rnd && !panel_open(world, target) && buffered_web
}

/// tg `/obj/machinery/rnd/server/master` `tool_act`, `item_interaction` and the hatch steps.
fn master_interaction(world: &mut World, actor: Actor, held: Entity, target: Entity) -> bool {
    let client = actor.client;
    let Some(master) = world.get::<MasterServer>(target).copied() else {
        return false;
    };
    let path = world
        .get::<ss13_mapload::DmItem>(held)
        .map(|i| i.path.clone())
        .unwrap_or_default();
    if crate::obj_damage::is_under(&path, SOURCE_CODE_HDD) {
        let text = match master.state {
            HddState::PanelClosed => "you can't find a place to insert it!",
            HddState::PanelOpen => "you weren't trained to install this!",
            HddState::Pried => "the HDD housing is completely broken, it won't fit!",
            HddState::CutLoose => "the HDD housing is completely broken and all the wires are cut!",
        };
        tell(world, client, Span::Warning, text);
        return true;
    }
    let has_behaviour = world
        .get::<DmTool>(held)
        .is_some_and(|t| !t.behaviour.is_empty());
    if !has_behaviour {
        return false;
    }
    let in_combat = combat(world, actor.mob);
    // Only antags are given the training and knowledge to disassemble this thing.
    if !is_antag(world, actor.mob) {
        if in_combat {
            return false;
        }
        tell(
            world,
            client,
            Span::Warning,
            "you can't find an obvious maintenance hatch!",
        );
        return true;
    }
    if in_combat {
        return false;
    }
    let hdd = "r&d server hard disk drive";
    match tool_of(world, held).map(|t| t.0) {
        Some(ToolKind::Screwdriver) if master.state == HddState::PanelClosed => {
            let n = master.screws;
            tell(
                world,
                client,
                Span::Notice,
                format!(
                    "You can see {n} screw{}. You start unscrewing {}...",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "it" } else { "them" }
                ),
            );
            use_tool(
                world,
                actor,
                target,
                SCREW_DS,
                0,
                Job::RdServer(ServerJob::Screw),
            );
            true
        }
        Some(ToolKind::Crowbar) if master.state == HddState::PanelOpen => {
            tell(
                world,
                client,
                Span::Notice,
                format!(
                    "You can see {hdd} in a secure housing behind the front panel. You begin to \
                     pry it loose..."
                ),
            );
            use_tool(
                world,
                actor,
                target,
                PRY_DS,
                0,
                Job::RdServer(ServerJob::Pry),
            );
            true
        }
        Some(ToolKind::Wirecutters) if master.state == HddState::Pried => {
            let n = master.wires;
            tell(
                world,
                client,
                Span::Notice,
                format!(
                    "There are {n} wire{} connected to {hdd}. You start cutting {}...",
                    if n == 1 { "" } else { "s" },
                    if n == 1 { "it" } else { "them" }
                ),
            );
            use_tool(
                world,
                actor,
                target,
                SCREW_DS,
                0,
                Job::RdServer(ServerJob::Cut),
            );
            true
        }
        // The server's own `multitool_act`.
        Some(ToolKind::Multitool) => multitool_act(world, actor, held, target),
        _ => false,
    }
}

/// A hatch step done (`while(tool.use_tool(...))`: the screws and wires go on one by one).
pub fn complete(world: &mut World, actor: Actor, target: Entity, job: ServerJob) {
    let Some(mut master) = world.get::<MasterServer>(target).copied() else {
        return;
    };
    let client = actor.client;
    let again = match job {
        ServerJob::Screw if master.state == HddState::PanelClosed => {
            master.screws = master.screws.saturating_sub(1);
            if master.screws > 0 {
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!(
                        "The screw breaks as you remove it. Only {} left...",
                        master.screws
                    ),
                );
                true
            } else {
                master.state = HddState::PanelOpen;
                let name = crate::examine::name_of(world, target);
                let name = crate::vending::plain_name(&name);
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!("You remove the last screw from {name}'s front panel."),
                );
                false
            }
        }
        ServerJob::Pry if master.state == HddState::PanelOpen => {
            master.state = HddState::Pried;
            tell(
                world,
                client,
                Span::Notice,
                "You destroy the housing, prying r&d server hard disk drive free.",
            );
            false
        }
        ServerJob::Cut if master.state == HddState::Pried => {
            master.wires = master.wires.saturating_sub(1);
            if master.wires > 0 {
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!(
                        "You delicately cut the wire. {} wire{} left...",
                        master.wires,
                        if master.wires == 1 { "" } else { "s" }
                    ),
                );
                true
            } else {
                master.state = HddState::CutLoose;
                tell(
                    world,
                    client,
                    Span::Notice,
                    "You cut the final wire and remove r&d server hard disk drive.",
                );
                take_hdd(world, actor.mob, target);
                false
            }
        }
        _ => return,
    };
    world.entity_mut(target).insert(master);
    if again {
        use_tool(world, actor, target, SCREW_DS, 0, Job::RdServer(job));
    }
}

/// The drive into the hand (`try_put_in_hand`), research at half speed.
fn take_hdd(world: &mut World, mob: Entity, server: Entity) {
    lose_hdd(world, server);
    let Some(&pos) = world.get::<ss13_shared::TilePos>(mob) else {
        return;
    };
    let Some(hdd) = spawn_obj(world, SOURCE_CODE_HDD, pos) else {
        return;
    };
    if let Some(inventory) = world.get::<Inventory>(mob).cloned() {
        crate::storage::put_in_hands(world, mob, &inventory, hdd);
        crate::inventory::refresh_look(world, mob);
    }
}

/// `source_code_hdd = null` and `stored_research.income_modifier *= 0.5`, once.
fn lose_hdd(world: &mut World, server: Entity) {
    let Some(mut s) = world.get_mut::<ResearchServer>(server) else {
        return;
    };
    if s.hdd_missing {
        return;
    }
    s.hdd_missing = true;
    if let Some(mut web) = world.get_resource_mut::<Techweb>() {
        web.income_modifier *= 0.5;
    }
}

/// tg `/obj/machinery/rnd/examine` (within reach or as a ghost) and the master server's
/// hatch state.
pub fn examine_lines(
    world: &World,
    examiner: Entity,
    target: Entity,
    lines: &mut Vec<crate::examine::Line>,
) {
    let rnd = world.get::<super::lathe::Lathe>(target).is_some()
        || world.get::<super::analyzer::Analyzer>(target).is_some()
        || world
            .get::<super::experimentor::Experimentor>(target)
            .is_some()
        || world.get::<ResearchServer>(target).is_some();
    if !rnd {
        return;
    }
    if let Some(master) = world.get::<MasterServer>(target) {
        lines.push((
            Span::Plain,
            "It looks incredibly resistant to damage!".to_owned(),
        ));
        let text = match master.state {
            HddState::PanelClosed => {
                "The front panel is closed. You can see some recesses which may have screws."
            }
            HddState::PanelOpen => {
                "The front panel is dangling open. The HDD is in a secure housing. Looks like \
                 you'll have to pry it loose."
            }
            HddState::Pried => {
                "The front panel is dangling open. The HDD has been pried from its housing. It \
                 is still connected by wires."
            }
            HddState::CutLoose => {
                "The front panel is dangling open. All you can see inside are cut wires and \
                 mangled metal."
            }
        };
        lines.push((Span::Plain, text.to_owned()));
    }
    let near = world.get::<crate::ghost::Ghost>(examiner).is_some()
        || matches!(
            (
                crate::explosions::turf_of(world, examiner),
                crate::explosions::turf_of(world, target),
            ),
            (Some(a), Some(b)) if a.chebyshev(b).is_some_and(|d| d <= 1)
        );
    if !near {
        return;
    }
    let open = panel_open(world, target);
    lines.push((
        Span::Notice,
        "A multitool with techweb designs can be uploaded here.".to_owned(),
    ));
    lines.push((
        Span::Notice,
        format!(
            "Its maintenance panel can be screwed {}.",
            if open { "closed" } else { "open" }
        ),
    ));
    if open {
        lines.push((
            Span::Notice,
            "Use a multitool or wirecutters to interact with wires.".to_owned(),
        ));
        lines.push((Span::Notice, "The machine can be pried apart.".to_owned()));
    }
}

/// tg `/obj/machinery/rnd/server/master/on_deconstruction`: destroyed with its drive inside,
/// research slows to half (from `crate::obj_damage::deconstruct`).
pub fn on_deconstruction(world: &mut World, target: Entity) {
    if world.get::<MasterServer>(target).is_some() {
        let name = crate::examine::name_of(world, target);
        info!("research: {name} destroyed with its source code hard drive");
        lose_hdd(world, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hard_drive_loss_halves_income_once() {
        let mut world = World::new();
        world.insert_resource(Techweb {
            income_modifier: 1.0,
            ..default()
        });
        let server = world
            .spawn((ResearchServer::default(), MasterServer::default()))
            .id();
        lose_hdd(&mut world, server);
        on_deconstruction(&mut world, server);
        assert_eq!(world.resource::<Techweb>().income_modifier, 0.5);
        assert!(world.get::<ResearchServer>(server).unwrap().hdd_missing);
    }
}
