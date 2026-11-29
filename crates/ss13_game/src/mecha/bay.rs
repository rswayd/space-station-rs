//! The mech bay (server), after tg `code/modules/vehicles/mecha/mech_bay.dm`:
//! `/obj/machinery/mech_bay_recharge_port` and `/obj/machinery/computer/mech_bay_power_console`
//! (tgui `MechBayPowerConsole`). The `recharge_floor` turf under the mech is decoration in tg.
//!
//! - The port charges the cell of a mech standing on the tile it faces (`recharging_turf`, one
//!   step in its `dir`) by `recharge_power` (its capacitors' tiers × 0.0125 ×
//!   `STANDARD_CELL_RATE`: 625 W with the board's 5 tier 1, `RefreshParts`) every machine tick,
//!   from the grid's surplus only (`charge_cell(grid_only = TRUE)`), and pays 1% of it plus its
//!   active load as heat loss. It works only while powered and linked to a console. Examined, it
//!   shows the recharge power.
//! - Both are built and taken apart as machines (`crate::machine_frame`, family `MechBay`): a
//!   screwdriver opens the port's panel (`recharge_port-o`), a crowbar then takes it apart, a
//!   wrench with the panel open turns it clockwise and moves its charging tile. A link to a
//!   port or console that is gone is dropped (`Destroy`).
//! - The console links at startup (`reconnect`) to a port within one tile, else two tiles away
//!   in a cardinal direction, unless that port already has a console; "Sync" retries. A click
//!   with an empty hand on the powered console opens the window: the mech's integrity and its
//!   cell's charge. While a mech's cell is below full the screen shows `recharge_comp_on`.
//!
//! Cost: O(ports) per machine tick (0.5 Hz; MetaStation maps three) and one tile lookup each.

use bevy::ecs::message::MessageCursor;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use ss13_mapload::fidelity::{IconIndex, is_under};
use ss13_mapload::{DmAtom, DmName};
use ss13_shared::{Appearance, Dir, Overlay, TilePos};
use ss13_tgui::UiInterface;
use ss13_tgui::interfaces::mech_bay::{
    BayCell, BayMech, MechBayData, MechBayPowerConsoleUi, RechargePort,
};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems};
use ss13_world::SpatialIndex;

use super::core::{ItemCell, Mech, MechaDb};
use crate::power::chargers::STANDARD_CELL_RATE;
use crate::power::{MACHINE_TICK_SECS, MachineTicks, Unpowered};
use crate::stock_parts::PartKind;
use ss13_mapload::DmPower;

pub const PORT: &str = "/obj/machinery/mech_bay_recharge_port";
pub const CONSOLE: &str = "/obj/machinery/computer/mech_bay_power_console";
/// `/obj/machinery/computer` icon.
const COMPUTER_DMI: &str = "icons/obj/machines/computer.dmi";
/// `RefreshParts` with the board's five tier 1 capacitors.
pub const RECHARGE_POWER: f64 = 5.0 * 0.0125 * STANDARD_CELL_RATE;
const PORT_STATE: &str = "recharge_port";

/// `/obj/machinery/mech_bay_recharge_port`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MechBayPort {
    pub console: Option<Entity>,
    /// `recharging_mech_ref`.
    pub mech: Option<Entity>,
    /// `recharging_turf`: one step in its `dir`.
    pub turf: TilePos,
    /// `recharge_power`, watts.
    pub recharge_power: f64,
}

/// `/obj/machinery/computer/mech_bay_power_console`: `recharge_port`, and whether the screen
/// shows a charging mech.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MechBayConsole {
    pub port: Option<Entity>,
    pub charging: bool,
}

pub struct MechBayPlugin;

impl Plugin for MechBayPlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // tg `attack_hand` of the mech bay console: its window.
        app.add_click_handler(ClickPhase::EmptyHand, 2200, |w, c| {
            crate::mecha::bay::interact(w, c.client, c.mob, c.target)
        });
        app.register_ui::<MechBayWindow>()
            .add_systems(
                ss13_world::MapInit,
                init_bays.after(crate::power::init_power),
            )
            .add_systems(
                Update,
                (
                    console_acts.in_set(UiSystems::Handle),
                    port_looks,
                    (process_ports, console_looks)
                        .chain()
                        .after(crate::power::PowerSystems),
                ),
            );
    }
}

/// Ports with their charging tile, then consoles `reconnect()`.
fn init_bays(world: &mut World) {
    let mut q = world
        .query_filtered::<(Entity, &DmPower, &TilePos, Option<&DmAtom>), With<ss13_world::Mapped>>(
        );
    let found: Vec<(Entity, bool, TilePos, u8)> = q
        .iter(world)
        .filter_map(|(e, dm, &pos, atom)| {
            let dir = atom.map_or(4, |a| a.dir);
            if is_under(&dm.path, PORT) {
                Some((e, true, pos, dir))
            } else if is_under(&dm.path, CONSOLE) {
                Some((e, false, pos, dir))
            } else {
                None
            }
        })
        .collect();
    for &(e, port, pos, dir) in &found {
        if port {
            insert_port(world, e, pos, dir);
        }
    }
    for &(e, port, ..) in &found {
        if !port {
            world.entity_mut(e).insert(MechBayConsole::default());
            reconnect(world, e);
        }
    }
}

fn insert_port(world: &mut World, e: Entity, pos: TilePos, dir: u8) {
    let turf = Dir::from_bits(dir).map_or(pos, |d| pos.step(d));
    let recharge_power = power_of(world, e);
    world.entity_mut(e).insert(MechBayPort {
        console: None,
        mech: None,
        turf,
        recharge_power,
    });
}

/// `RefreshParts`: the capacitors' tiers; a port without a board never runs it and keeps the
/// var's `0.025 * STANDARD_CELL_RATE`.
fn power_of(world: &World, port: Entity) -> f64 {
    let boardless = world
        .get::<crate::stock_parts::ComponentParts>(port)
        .is_none()
        && world
            .get::<ss13_mapload::DmMachine>(port)
            .is_none_or(|m| m.circuit.is_empty());
    if boardless {
        return 0.025 * STANDARD_CELL_RATE;
    }
    f64::from(crate::stock_parts::ratings(world, port).sum(PartKind::Capacitor))
        * 0.0125
        * STANDARD_CELL_RATE
}

/// tg `mech_bay_recharge_port/RefreshParts` (from [`crate::stock_parts::refresh`]).
pub fn refresh_parts(world: &mut World, machine: Entity) {
    if world.get::<MechBayPort>(machine).is_none() {
        return;
    }
    let power = power_of(world, machine);
    if let Some(mut p) = world.get_mut::<MechBayPort>(machine) {
        p.recharge_power = power;
    }
}

fn dir_of(world: &World, e: Entity) -> u8 {
    world
        .get::<ss13_shared::Facing>(e)
        .map(|f| f.0 as u8)
        .or_else(|| world.get::<DmAtom>(e).map(|a| a.dir))
        .unwrap_or(4)
}

/// A port or console built from a frame (`crate::machine_frame::setup_built`): its
/// `Initialize`.
pub fn setup_built(world: &mut World, machine: Entity) {
    let Some(path) = world.get::<DmPower>(machine).map(|d| d.path.clone()) else {
        return;
    };
    let Some(&pos) = world.get::<TilePos>(machine) else {
        return;
    };
    if is_under(&path, PORT) {
        let dir = dir_of(world, machine);
        insert_port(world, machine, pos, dir);
    } else if is_under(&path, CONSOLE) {
        world.entity_mut(machine).insert(MechBayConsole::default());
        reconnect(world, machine);
    }
}

/// tg `mech_bay_recharge_port/wrench_act`: `default_change_direction_wrench` (clockwise, only
/// with the panel open), then the charging tile follows. True when the click was its.
pub fn wrench_act(world: &mut World, client: Entity, port: Entity) -> bool {
    if world.get::<MechBayPort>(port).is_none() || !crate::construction::panel_open(world, port) {
        return false;
    }
    let Some(dir) = Dir::from_bits(crate::atmos_machinery::turn_cw(dir_of(world, port))) else {
        return false;
    };
    world.entity_mut(port).insert(ss13_shared::Facing(dir));
    if let Some(&pos) = world.get::<TilePos>(port)
        && let Some(mut p) = world.get_mut::<MechBayPort>(port)
    {
        p.turf = pos.step(dir);
    }
    let name = crate::examine::name_of(world, port);
    crate::tools::tell(
        world,
        client,
        ss13_shared::chat::Span::Notice,
        format!("Вы поворачиваете {name}."),
    );
    true
}

/// `update_icon_state`: `recharge_port-o` with the panel open.
fn port_looks(world: &mut World) {
    let mut q = world.query_filtered::<(Entity, &crate::construction::PanelOpen), (
        With<MechBayPort>,
        Changed<crate::construction::PanelOpen>,
    )>();
    let ports: Vec<(Entity, bool)> = q.iter(world).map(|(e, p)| (e, p.0)).collect();
    for (port, open) in ports {
        let state = if open {
            format!("{PORT_STATE}-o")
        } else {
            PORT_STATE.to_owned()
        };
        crate::obj_damage::set_icon_state(world, port, &state);
    }
}

/// tg `mech_bay_recharge_port/examine`: the recharge power.
// shortcut: shown at any range (tg: adjacent or a ghost), as the other status displays here.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(port) = world.get::<MechBayPort>(target) else {
        return;
    };
    lines.push((
        ss13_shared::chat::Span::Notice,
        format!(
            "The status display reads: Recharge power <b>{}</b>.",
            crate::power::apc_ui::siunit(port.recharge_power, "W", 1)
        ),
    ));
}

fn port_on(world: &World, pos: TilePos) -> Option<Entity> {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .find(|&e| world.get::<MechBayPort>(e).is_some())
}

/// tg `mech_bay_power_console/reconnect`.
pub fn reconnect(world: &mut World, console: Entity) {
    // A port that is gone is no link (`mech_bay_recharge_port/Destroy`).
    let stale = world
        .get::<MechBayConsole>(console)
        .and_then(|c| c.port)
        .is_some_and(|p| world.get::<MechBayPort>(p).is_none());
    if stale && let Some(mut c) = world.get_mut::<MechBayConsole>(console) {
        c.port = None;
    }
    if world
        .get::<MechBayConsole>(console)
        .is_none_or(|c| c.port.is_some())
    {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(console) else {
        return;
    };
    // `locate() in range(1, src)`: the 3x3 square, row by row.
    let mut port = None;
    'near: for dy in [1, 0, -1] {
        for dx in -1..=1 {
            if let Some(p) = port_on(world, TilePos::new(pos.x + dx, pos.y + dy, pos.z)) {
                port = Some(p);
                break 'near;
            }
        }
    }
    if port.is_none() {
        port = [Dir::North, Dir::South, Dir::East, Dir::West]
            .into_iter()
            .find_map(|d| port_on(world, pos.step(d).step(d)));
    }
    let Some(port) = port else {
        return;
    };
    let gone = world
        .get::<MechBayPort>(port)
        .and_then(|p| p.console)
        .is_some_and(|c| world.get::<MechBayConsole>(c).is_none());
    let mut state = world.get_mut::<MechBayPort>(port).expect("found above");
    if gone {
        state.console = None;
    }
    if state.console.is_none() {
        state.console = Some(console);
        world
            .get_mut::<MechBayConsole>(console)
            .expect("checked")
            .port = Some(port);
    }
}

/// One machine tick of every port (tg `mech_bay_recharge_port/process`).
fn process_ports(world: &mut World, mut last: Local<Option<u64>>) {
    let ticks = world.resource::<MachineTicks>().0;
    let from = last.unwrap_or(ticks);
    *last = Some(ticks);
    for _ in from..ticks {
        let mut q = world.query_filtered::<Entity, (With<MechBayPort>, Without<Unpowered>)>();
        let ports: Vec<Entity> = q.iter(world).collect();
        for port in ports {
            process_port(world, port, MACHINE_TICK_SECS);
        }
    }
}

fn mech_on(world: &World, pos: TilePos) -> Option<Entity> {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .find(|&e| world.get::<Mech>(e).is_some())
}

pub fn process_port(world: &mut World, port: Entity, dt: f64) {
    let Some(mut state) = world.get::<MechBayPort>(port).copied() else {
        return;
    };
    // A console that is gone is no link (`mech_bay_power_console/Destroy`).
    if state
        .console
        .is_none_or(|c| world.get::<MechBayConsole>(c).is_none())
    {
        if state.console.is_some() {
            state.console = None;
            world.entity_mut(port).insert(state);
        }
        return;
    }
    let mech = state
        .mech
        .filter(|&m| world.get::<Mech>(m).is_some())
        .or_else(|| mech_on(world, state.turf));
    state.mech = mech;
    if let Some(cell) = mech.and_then(|m| world.get::<Mech>(m)?.cell)
        && let Some(mut c) = world.get::<ItemCell>(cell).map(|c| c.0)
        && c.used_charge() > 0.0
    {
        let given = crate::power::charge_cell(world, port, state.recharge_power * dt, &mut c, true);
        if given > 0.0 {
            let active = world
                .get::<DmPower>(port)
                .map_or(0.0, |d| d.active_power_usage);
            crate::power::machine_use_energy(world, port, (given + active) * 0.01, false);
        }
        world.entity_mut(cell).insert(ItemCell(c));
    }
    if mech.is_some_and(|m| world.get::<TilePos>(m) != Some(&state.turf)) {
        state.mech = None;
    }
    if world.get::<MechBayPort>(port) != Some(&state) {
        world.entity_mut(port).insert(state);
    }
}

/// tg `mech_bay_power_console/update_overlays`: `recharge_comp_on` while powered and the
/// port's mech has a cell below full.
fn console_looks(
    mut consoles: Query<(&mut MechBayConsole, &mut Appearance, Has<Unpowered>)>,
    ports: Query<&MechBayPort>,
    mechs: Query<&Mech>,
    cells: Query<&ItemCell>,
    icons: Option<Res<IconIndex>>,
) {
    let Some(icons) = icons else {
        return;
    };
    for (mut console, mut appearance, unpowered) in &mut consoles {
        let charging = !unpowered
            && console
                .port
                .and_then(|p| ports.get(p).ok()?.mech)
                .and_then(|m| mechs.get(m).ok()?.cell)
                .and_then(|c| cells.get(c).ok())
                .is_some_and(|c| c.0.charge < c.0.maxcharge);
        if console.charging == charging {
            continue;
        }
        console.charging = charging;
        let Some(id) = icons.get(COMPUTER_DMI, "recharge_comp_on") else {
            continue;
        };
        if charging {
            appearance.overlays.push(Overlay::new(id));
        } else {
            appearance.overlays.retain(|o| o.icon_state != id);
        }
    }
}

/// The server half of `MechBayPowerConsole`.
pub struct MechBayWindow;

impl UiInterface for MechBayWindow {
    const NAME: &'static str = MechBayPowerConsoleUi::NAME;
    type Data = MechBayData;
    type StaticData = ();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MechBayAct {
    Reconnect,
}

impl ServerUi for MechBayWindow {
    type Source = &'static MechBayConsole;
    type UserParam = (
        Query<'static, 'static, &'static MechBayPort>,
        Query<'static, 'static, (&'static Mech, Option<&'static DmName>)>,
        Query<'static, 'static, &'static ItemCell>,
        Option<Res<'static, MechaDb>>,
    );
    type Act = MechBayAct;

    fn static_data(_: &MechBayConsole) {}

    fn data(
        console: &MechBayConsole,
        _: Entity,
        (ports, mechs, cells, db): &SystemParamItem<'_, '_, Self::UserParam>,
    ) -> MechBayData {
        let Some(port) = console.port.and_then(|p| ports.get(p).ok()) else {
            return MechBayData::default();
        };
        let mech = port
            .mech
            .and_then(|m| mechs.get(m).ok())
            .map(|(mech, name)| {
                let maxhealth = db
                    .as_ref()
                    .and_then(|db| db.data.mechs.get(mech.def))
                    .map_or(0.0, |d| d.max_integrity);
                BayMech {
                    health: mech.integrity,
                    maxhealth,
                    cell: mech.cell.and_then(|c| cells.get(c).ok()).map(|c| BayCell {
                        charge: c.0.charge as f32,
                        maxcharge: c.0.maxcharge as f32,
                    }),
                    name: name
                        .map(|n| crate::vending::plain_name(&n.name).to_owned())
                        .unwrap_or_default(),
                }
            });
        MechBayData {
            recharge_port: Some(RechargePort { mech }),
        }
    }

    fn parse_act(action: &str, _: &UiParams) -> Result<MechBayAct, UiReject> {
        match action {
            "reconnect" => Ok(MechBayAct::Reconnect),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

fn console_acts(world: &mut World, mut acts: Local<MessageCursor<UiActed<MechBayWindow>>>) {
    let pending: Vec<Entity> = acts
        .read(world.resource::<Messages<UiActed<MechBayWindow>>>())
        .map(|a| a.source)
        .collect();
    for console in pending {
        reconnect(world, console);
    }
}

/// tg `attack_hand` -> `ui_interact` of a powered console. True when the click was its.
pub fn interact(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    if world.get::<MechBayConsole>(target).is_none() {
        return false;
    }
    open(world, client, mob, target);
    true
}

/// `ui_interact` (also for silicons): only while powered (tg `can_interact`: `is_operational`).
pub fn open(world: &mut World, client: Entity, actor: Entity, console: Entity) {
    if world.get::<Unpowered>(console).is_some() {
        return;
    }
    let title = world.get::<DmName>(console).map_or_else(String::new, |n| {
        crate::vending::plain_name(&n.name).to_owned()
    });
    world.write_message(OpenUi::new::<MechBayWindow>(client, actor, console, title));
}
