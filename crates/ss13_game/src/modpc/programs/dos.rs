//! DoS Traffic Generator (`/datum/computer_file/program/ntnet_dos`, Syndicate store only):
//!
//! - the relays are listed by `uid` (their order, from 1); one is the target;
//! - executed, every `SSobj` tick while the program runs the computer floods the target with
//!   its NTNet speed × 10 packets (low 5, good 10, wired 20; `crate::ntnet_relay::dos_attack`),
//!   so several computers add up and the relay crashes past its capacity;
//! - a relay that loses power or breaks drops the attack with an error; closing the program
//!   (`kill_program`) drops it too.
// shortcut: no intrusion detection log or alarm (`SSmodular_computers`, no NTNet monitor).

use bevy::prelude::*;
use ss13_tgui::server::{UiParams, UiReject};

use super::ProgramKind;
use super::station_kinds::StationProgram;
use crate::modpc::ntnet::{ETHERNET_SIGNAL, GOOD_SIGNAL, LOW_SIGNAL};
use crate::modpc::pda::ModularComputer;
use crate::modpc::station_ui::{DOS_EXECUTE, DOS_RESET, DOS_TARGET, DosData};
use crate::ntnet_relay::NtnetRelay;
use crate::obj_damage::Integrity;
use crate::power::Unpowered;

const PROGRAM: ProgramKind = ProgramKind::Station(StationProgram::NtnetDos);
const LOST: &str = "Connection to destination relay lost.";

/// The program on a computer while it runs.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Dos {
    pub target: Option<Entity>,
    pub executed: bool,
    pub error: String,
    /// `dos_speed`, packets per tick.
    pub speed: f64,
    /// The relays in `uid` order, read while the program is in front.
    pub relays: Vec<Entity>,
}

pub fn build(app: &mut App) {
    app.add_systems(Update, process_dos.run_if(any_with_component::<Dos>));
}

fn running(c: &ModularComputer) -> bool {
    c.enabled && (c.active == Some(PROGRAM) || c.idle.contains(&PROGRAM))
}

/// `dos_speed` for an NTNet signal: `NTNETSPEED_*` × 10.
pub fn speed(signal: u8) -> f64 {
    match signal {
        LOW_SIGNAL => 5.0,
        GOOD_SIGNAL => 10.0,
        ETHERNET_SIGNAL => 20.0,
        _ => 0.0,
    }
}

/// The relays (`SSmachines.get_machines_by_type`) into the program's state, for its screen.
// Cost: the relays (one or two) per frame while the program is in front.
pub fn refresh_relays(world: &mut World, pc: Entity) {
    let mut q = world.query_filtered::<Entity, With<NtnetRelay>>();
    let mut relays: Vec<Entity> = q.iter(world).collect();
    relays.sort_unstable();
    let mut dos = world.get::<Dos>(pc).cloned().unwrap_or_default();
    if dos.relays != relays || world.get::<Dos>(pc).is_none() {
        dos.relays = relays;
        world.entity_mut(pc).insert(dos);
    }
}

fn uid(dos: &Dos, relay: Entity) -> Option<u32> {
    dos.relays
        .iter()
        .position(|&r| r == relay)
        .map(|i| i as u32 + 1)
}

/// `ui_data`.
pub fn data(world: &World, pc: Entity) -> DosData {
    let Some(dos) = world.get::<Dos>(pc) else {
        return DosData::default();
    };
    let attacking = dos
        .target
        .filter(|_| dos.executed)
        .and_then(|t| world.get::<NtnetRelay>(t));
    DosData {
        error: dos.error.clone(),
        target: attacking.is_some(),
        speed: dos.speed,
        overload: attacking.map_or(0.0, |r| r.dos_overload),
        capacity: attacking.map_or(0.0, |r| r.dos_capacity),
        relays: (1..=dos.relays.len() as u32).collect(),
        focus: dos.target.and_then(|t| uid(dos, t)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DosAct {
    /// `PRG_target_relay`: a relay's `uid`.
    Target(u32),
    Reset,
    Execute,
}

pub fn parse(action: &str, params: &UiParams) -> Option<Result<DosAct, UiReject>> {
    match action {
        DOS_TARGET => Some(
            params
                .number("targid")
                .map(|n| DosAct::Target(n.clamp(0.0, f64::from(u32::MAX)) as u32)),
        ),
        DOS_RESET => Some(Ok(DosAct::Reset)),
        DOS_EXECUTE => Some(Ok(DosAct::Execute)),
        _ => None,
    }
}

/// `ui_act`.
pub fn apply(world: &mut World, pc: Entity, act: DosAct) -> Result<(), &'static str> {
    let mut dos = world.get::<Dos>(pc).cloned().unwrap_or_default();
    match act {
        DosAct::Target(id) => {
            if let Some(&relay) = (id as usize).checked_sub(1).and_then(|i| dos.relays.get(i)) {
                dos.target = Some(relay);
            }
        }
        DosAct::Reset => {
            dos.target = None;
            dos.executed = false;
            dos.error.clear();
        }
        DosAct::Execute => {
            if dos.target.is_none() {
                return Err("no target");
            }
            dos.executed = true;
            info!("ntnet: excess traffic flood targeting relay from {pc}");
        }
    }
    world.entity_mut(pc).insert(dos);
    Ok(())
}

/// The relay's `is_operational`: powered and not broken (a DoS crash keeps it operational).
fn operational(world: &World, relay: Entity) -> bool {
    world.get::<NtnetRelay>(relay).is_some()
        && world.get::<Unpowered>(relay).is_none()
        && world.get::<Integrity>(relay).is_none_or(|i| !i.broken)
}

/// `process_tick` every `SSobj` tick.
// Cost: computers running the program (a few, antagonists only) per 2 s.
fn process_dos(world: &mut World, mut since: Local<f64>) {
    *since += world.resource::<Time>().delta_secs_f64();
    if *since < crate::modpc::power::PROCESS_SECS {
        return;
    }
    *since = 0.0;
    let mut q = world.query::<(Entity, &ModularComputer, &Dos)>();
    let all: Vec<(Entity, bool, Dos)> = q
        .iter(world)
        .map(|(e, c, d)| (e, running(c), d.clone()))
        .collect();
    for (pc, running, mut dos) in all {
        if !running {
            world.entity_mut(pc).remove::<Dos>();
            continue;
        }
        let before = dos.clone();
        dos.speed = speed(crate::modpc::ntnet::status(world, pc));
        if let Some(relay) = dos.target.filter(|_| dos.executed) {
            crate::ntnet_relay::dos_attack(world, relay, dos.speed);
            if !operational(world, relay) {
                dos.target = None;
                dos.error = LOST.to_owned();
            }
        }
        if dos != before {
            world.entity_mut(pc).insert(dos);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn executed_floods_the_target_until_it_loses_power() {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<crate::modpc::ntnet::Ntnet>();
        let mut computer = ModularComputer::console(
            "/obj/machinery/modular_computer/preset/civilian",
            "console",
            vec![PROGRAM],
        );
        computer.enabled = true;
        computer.active = Some(PROGRAM);
        let pc = world.spawn(computer).id();
        let relay = world.spawn(NtnetRelay::default()).id();
        refresh_relays(&mut world, pc);
        assert_eq!(data(&world, pc).relays, [1]);
        assert!(apply(&mut world, pc, DosAct::Execute).is_err(), "no target");
        apply(&mut world, pc, DosAct::Target(7)).unwrap();
        assert_eq!(data(&world, pc).focus, None);
        apply(&mut world, pc, DosAct::Target(1)).unwrap();
        apply(&mut world, pc, DosAct::Execute).unwrap();

        // Two ticks from a wired console: 20 packets each.
        for _ in 0..2 {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs(2));
            world.run_system_once(process_dos).unwrap();
        }
        assert_eq!(world.get::<NtnetRelay>(relay).unwrap().dos_overload, 40.0);
        let shown = data(&world, pc);
        assert!(shown.target);
        assert_eq!((shown.speed, shown.overload), (20.0, 40.0));

        world.entity_mut(relay).insert(Unpowered);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(2));
        world.run_system_once(process_dos).unwrap();
        let shown = data(&world, pc);
        assert_eq!(shown.error, LOST);
        assert!(!shown.target);
        apply(&mut world, pc, DosAct::Reset).unwrap();
        assert!(data(&world, pc).error.is_empty());
    }
}
