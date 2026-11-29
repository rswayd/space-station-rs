//! Engineering programs of a modular computer (server):
//!
//! - AmpCheck (`/datum/computer_file/program/power_monitor`, consoles only): on start the
//!   console gets its own power monitor ([`crate::power::monitor::PowerMonitor`] with `program`:
//!   the cable under it, else its area's APC, the 5 s supply/demand history) and the program
//!   opens its `PowerMonitor` window;
//! - NT CIMS (`/datum/computer_file/program/supermatter_monitor`): on start (and `PRG_refresh`)
//!   the crystals on station and mining levels and the computer's level, except the syndicate
//!   shard (`include_in_cims`); their `sm_ui_data`; a focused crystal's delamination alarm raises
//!   `alert_call` while the computer has NTNet; the header shows the worst status
//!   (`smmon_<status>.gif`).

use bevy::prelude::*;
use ss13_mapload::DmPower;
use ss13_shared::TilePos;
use ss13_tgui::server::{OpenUi, UiParams, UiReject};

use super::ProgramKind;
use super::station_kinds::StationProgram;
use crate::modpc::pda::{ModularComputer, turf_of};
use crate::modpc::station_ui::{CIMS_FOCUS, CIMS_REFRESH, CimsData};
use crate::obj_damage::is_under;
use crate::power::monitor::{MonitorWindow, PowerMonitor};
use crate::power::supermatter::Supermatter;
use crate::power::supermatter_ui::{SmUid, sm_entry};

const CIMS: ProgramKind = ProgramKind::Station(StationProgram::SupermatterMonitor);
/// `/obj/machinery/power/supermatter_crystal/shard/syndicate`: `include_in_cims = FALSE`.
const SYNDICATE_SHARD: &str = "/obj/machinery/power/supermatter_crystal/shard/syndicate";
/// `alert_call`'s default sound.
const ALERT_SOUND: &str = "sound/machines/beep/twobeep_high.ogg";
/// `ui_header = "smmon_[last_status].gif"`, `SUPERMATTER_INACTIVE` .. `SUPERMATTER_DELAMINATING`.
const HEADERS: [&str; 7] = [
    "smmon_0.gif",
    "smmon_1.gif",
    "smmon_2.gif",
    "smmon_3.gif",
    "smmon_4.gif",
    "smmon_5.gif",
    "smmon_6.gif",
];

pub fn build(app: &mut App) {
    app.add_systems(Update, process_cims.run_if(any_with_component::<Cims>));
}

/// AmpCheck run on a console: `on_start` once (a fresh `search()` and history), then the window.
pub fn open_ampcheck(world: &mut World, client: Entity, actor: Entity, pc: Entity) {
    if world.get::<PowerMonitor>(pc).is_none() {
        let mut monitor = PowerMonitor {
            program: true,
            ..default()
        };
        crate::power::monitor::search(world, pc, &mut monitor);
        world.entity_mut(pc).insert(monitor);
    }
    world.write_message(OpenUi::new::<MonitorWindow>(
        client,
        actor,
        pc,
        StationProgram::PowerMonitor.filedesc(),
    ));
}

/// NT CIMS on a computer while it runs: `supermatters`, `focused_supermatter`, `last_status`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cims {
    pub supermatters: Vec<Entity>,
    pub focus: Option<Entity>,
    /// `SUPERMATTER_*`, 0 inactive .. 6 delaminating.
    pub last_status: u8,
}

/// The header icon of a running NT CIMS.
pub fn header(cims: Option<&Cims>) -> &'static str {
    HEADERS[cims.map_or(0, |c| usize::from(c.last_status).min(HEADERS.len() - 1))]
}

fn running(c: &ModularComputer) -> bool {
    c.enabled && (c.active == Some(CIMS) || c.idle.contains(&CIMS))
}

/// `refresh()` (also `on_start`): the crystals the computer covers, the focus dropped.
pub fn refresh(world: &mut World, pc: Entity) {
    let last_status = world.get::<Cims>(pc).map_or(0, |c| c.last_status);
    let mut supermatters = Vec::new();
    if let Some(here) = turf_of(world, pc) {
        let stations = crate::events::controller::station_levels(world);
        let mining = ss13_mapload::mining_z(world);
        let mut q = world.query_filtered::<(
            Entity,
            Option<&DmPower>,
            Option<&TilePos>,
            Option<&SmUid>,
        ), With<Supermatter>>();
        let mut found: Vec<(u32, Entity)> = q
            .iter(world)
            .filter(|(_, dm, pos, _)| {
                !dm.is_some_and(|d| is_under(&d.path, SYNDICATE_SHARD))
                    && pos.is_some_and(|p| {
                        stations.contains(&p.z) || mining == Some(p.z) || p.z == here.z
                    })
            })
            .map(|(e, _, _, uid)| (uid.map_or(u32::MAX, |u| u.0), e))
            .collect();
        found.sort_unstable();
        supermatters = found.into_iter().map(|(_, e)| e).collect();
    }
    world.entity_mut(pc).insert(Cims {
        supermatters,
        focus: None,
        last_status,
    });
}

/// `ui_data`: `sm_data` of the listed crystals still there, `focus_uid`.
pub fn data(world: &World, pc: Entity) -> CimsData {
    let Some(cims) = world.get::<Cims>(pc) else {
        return CimsData::default();
    };
    let uid = |e: Entity| world.get::<SmUid>(e).map_or(0, |u| u.0);
    let sm_data = cims
        .supermatters
        .iter()
        .filter_map(|&e| {
            let sm = world.get::<Supermatter>(e)?;
            let area = world
                .get::<TilePos>(e)
                .map(|&p| crate::bots::area_name(world, p))
                .unwrap_or_default();
            Some(sm_entry(&sm.crystal, uid(e), area))
        })
        .collect();
    CimsData {
        sm_data,
        focus_uid: cims.focus.map(uid),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CimsAct {
    Refresh,
    /// `PRG_focus`: a crystal's `uid`.
    Focus(u32),
}

pub fn parse(action: &str, params: &UiParams) -> Option<Result<CimsAct, UiReject>> {
    match action {
        CIMS_REFRESH => Some(Ok(CimsAct::Refresh)),
        CIMS_FOCUS => Some(
            params
                .number("focus_uid")
                .map(|n| CimsAct::Focus(n.clamp(0.0, f64::from(u32::MAX)) as u32)),
        ),
        _ => None,
    }
}

/// `ui_act`: a focus on a listed crystal toggles (`focus_supermatter`/`unfocus_supermatter`).
pub fn apply(world: &mut World, pc: Entity, act: CimsAct) -> Result<(), &'static str> {
    match act {
        CimsAct::Refresh => refresh(world, pc),
        CimsAct::Focus(uid) => {
            let Some(mut cims) = world.get::<Cims>(pc).cloned() else {
                return Err("not running");
            };
            let Some(sm) = cims
                .supermatters
                .iter()
                .copied()
                .find(|&e| world.get::<SmUid>(e).is_some_and(|u| u.0 == uid))
            else {
                return Err("not a listed crystal");
            };
            cims.focus = (cims.focus != Some(sm)).then_some(sm);
            world.entity_mut(pc).insert(cims);
        }
    }
    Ok(())
}

/// `send_alert` on `COMSIG_SUPERMATTER_DELAM_ALARM` of `sm` (`crate::power::supermatter`).
pub fn delam_alarm(world: &mut World, sm: Entity) {
    let mut q = world.query::<(Entity, &Cims)>();
    let focused: Vec<Entity> = q
        .iter(world)
        .filter(|(_, c)| c.focus == Some(sm))
        .map(|(e, _)| e)
        .collect();
    for pc in focused {
        if crate::modpc::ntnet::status(world, pc) == crate::modpc::ntnet::NO_SIGNAL {
            continue;
        }
        super::chat::alert_call_of(
            world,
            pc,
            CIMS,
            "Crystal delamination in progress!",
            ALERT_SOUND,
        );
    }
}

/// `process_tick` of NT CIMS: the worst status of its crystals for the header, deleted crystals
/// dropped (`clear_supermatter`); a closed program forgets its list (`kill_program`).
// Cost: computers running NT CIMS (a few) × their crystals (one or two) per frame.
fn process_cims(world: &mut World) {
    let mut q = world.query::<(Entity, &ModularComputer, &Cims)>();
    let all: Vec<(Entity, bool, Cims)> = q
        .iter(world)
        .map(|(e, c, m)| (e, running(c), m.clone()))
        .collect();
    for (pc, running, mut cims) in all {
        if !running {
            world.entity_mut(pc).remove::<Cims>();
            continue;
        }
        let before = cims.clone();
        cims.supermatters
            .retain(|&e| world.get::<Supermatter>(e).is_some());
        if cims.focus.is_some_and(|f| !cims.supermatters.contains(&f)) {
            cims.focus = None;
        }
        cims.last_status = cims
            .supermatters
            .iter()
            .filter_map(|&e| world.get::<Supermatter>(e))
            .map(|s| s.crystal.status() as u8)
            .max()
            .unwrap_or(0);
        if cims != before {
            world.entity_mut(pc).insert(cims);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::power::supermatter::Crystal;

    fn crystal(world: &mut World, uid: u32, pos: TilePos, path: &str) -> Entity {
        world
            .spawn((
                Supermatter::for_test(Crystal::default()),
                SmUid(uid),
                pos,
                DmPower {
                    path: path.to_owned(),
                    ..default()
                },
            ))
            .id()
    }

    #[test]
    fn cims_lists_its_crystals_focuses_and_shows_the_worst_status() {
        use super::super::{ENGINEERING_CONSOLE, console_programs};
        let mut world = World::new();
        let mut computer = ModularComputer::console(
            ENGINEERING_CONSOLE,
            "console",
            console_programs(ENGINEERING_CONSOLE).unwrap(),
        );
        assert!(computer.programs.contains(&CIMS));
        computer.enabled = true;
        computer.active = Some(CIMS);
        let pc = world.spawn((computer, TilePos::new(1, 1, 2))).id();
        const ENGINE: &str = "/obj/machinery/power/supermatter_crystal/engine";
        let here = crystal(&mut world, 1, TilePos::new(5, 5, 2), ENGINE);
        // Another level (no station levels known here) and the syndicate shard stay out.
        crystal(&mut world, 2, TilePos::new(5, 5, 5), ENGINE);
        crystal(&mut world, 3, TilePos::new(6, 6, 2), SYNDICATE_SHARD);
        refresh(&mut world, pc);
        assert_eq!(world.get::<Cims>(pc).unwrap().supermatters, [here]);
        assert_eq!(data(&world, pc).sm_data.len(), 1);
        assert_eq!(data(&world, pc).sm_data[0].uid, 1);

        assert!(apply(&mut world, pc, CimsAct::Focus(2)).is_err());
        apply(&mut world, pc, CimsAct::Focus(1)).unwrap();
        assert_eq!(data(&world, pc).focus_uid, Some(1));
        apply(&mut world, pc, CimsAct::Focus(1)).unwrap();
        assert_eq!(data(&world, pc).focus_uid, None);

        assert_eq!(header(world.get::<Cims>(pc)), "smmon_0.gif");
        world
            .get_mut::<Supermatter>(here)
            .unwrap()
            .crystal
            .final_countdown = true;
        process_cims(&mut world);
        assert_eq!(header(world.get::<Cims>(pc)), "smmon_6.gif");

        // Closed: the list goes with it (`kill_program`).
        world.get_mut::<ModularComputer>(pc).unwrap().active = None;
        process_cims(&mut world);
        assert!(world.get::<Cims>(pc).is_none());
    }

    #[test]
    fn acts_parse_hostile_params() {
        let params: Vec<(String, String)> = vec![("focus_uid".into(), "NaN".into())];
        assert!(matches!(
            parse(CIMS_FOCUS, &UiParams::new(&params)),
            Some(Err(_))
        ));
        let params: Vec<(String, String)> = vec![("focus_uid".into(), "-5".into())];
        assert_eq!(
            parse(CIMS_FOCUS, &UiParams::new(&params)),
            Some(Ok(CimsAct::Focus(0)))
        );
        assert_eq!(parse("PRG_exit", &UiParams::new(&[])), None);
    }
}
