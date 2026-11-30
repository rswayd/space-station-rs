//! Plexagon HR Core (`/datum/computer_file/program/job_management`, `jobmanagement.dm`): the
//! joinable crew jobs (`can_edit_job`: `JOB_CREW_MEMBER` without `JOB_CANNOT_OPEN_SLOTS`) with
//! their filled and total slots. With `ACCESS_CHANGE_IDS` on the computer's ID, checked at every
//! act:
//!
//! - a slot opens while the job has no more slots than 30% of the players, and closes while it
//!   has more; one change per 30 s station-wide (`GLOB.time_last_changed_position`), except
//!   that this computer undoes its own change at once (`opened_positions`);
//! - up to five jobs with a free slot are prioritized in the latejoin menu
//!   (`SSjob.prioritized_jobs`, [`crate::jobs::Jobs::prioritized`]).

use std::collections::HashMap;

use bevy::prelude::*;
use ss13_mapload::jobs::Job;
use ss13_net::server::ClientToken;
use ss13_tgui::server::{UiParams, UiReject};

use crate::id_access::ACCESS_CHANGE_IDS;
use crate::inventory::IdCard;
use crate::jobs::Jobs;
use crate::modpc::pda::{ModularComputer, play};
use crate::modpc::station_ui::{JOB_CLOSE, JOB_OPEN, JOB_PRIORITY, JobManagerData, JobSlotRow};
use crate::tools::now;

/// `CONFIG_GET(number/id_console_jobslot_delay)` (its default), seconds.
const CHANGE_POSITION_COOLDOWN: f64 = 30.0;
/// `max_relative_positions`: 30% of `GLOB.player_list`, in percent (compared in integers, so 3
/// slots are exactly 30% of 10 players).
const MAX_RELATIVE_POSITIONS: i64 = 30;
/// `length(SSjob.prioritized_jobs) < 5`.
const MAX_PRIORITIZED: usize = 5;
const PROMPT_CONFIRM: &str = "sound/machines/terminal/terminal_prompt_confirm.ogg";

/// `GLOB.time_last_changed_position`: when a slot last changed, seconds.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct LastSlotChange(pub f64);

/// `opened_positions` of this computer's HR app: slots it opened (positive) or closed
/// (negative), by job index.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenedPositions(pub HashMap<usize, i32>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobAct {
    /// `PRG_open_job`, `PRG_close_job`, `PRG_priority`: a job title.
    Open(String),
    Close(String),
    Priority(String),
}

pub fn parse(action: &str, params: &UiParams) -> Option<Result<JobAct, UiReject>> {
    let target = || params.get("target").unwrap_or_default().to_owned();
    Some(Ok(match action {
        JOB_OPEN => JobAct::Open(target()),
        JOB_CLOSE => JobAct::Close(target()),
        JOB_PRIORITY => JobAct::Priority(target()),
        _ => return None,
    }))
}

/// `can_edit_job`. An unlimited job (`-1`) is left alone: tg would turn it into 0 or 1 slots.
fn can_edit(job: &Job) -> bool {
    job.slots_editable && job.total_positions >= 0
}

/// `can_open_job`: `since` is the time since the last change, `opened` this computer's count.
fn can_open(total: i32, players: usize, since: f64, opened: i32) -> bool {
    i64::from(total) * 100 <= players as i64 * MAX_RELATIVE_POSITIONS
        && (CHANGE_POSITION_COOLDOWN < since || opened < 0)
}

/// `can_close_job`.
fn can_close(total: i32, players: usize, since: f64, opened: i32) -> bool {
    i64::from(total) * 100 > players as i64 * MAX_RELATIVE_POSITIONS
        && (CHANGE_POSITION_COOLDOWN < since || opened > 0)
}

/// `length(GLOB.player_list)`: every connected client.
// Cost: one pass over the connections per open HR screen per tick (a handful of screens).
fn player_count(world: &World) -> usize {
    world
        .try_query::<&ClientToken>()
        .map_or(0, |mut q| q.iter(world).count())
}

fn since_change(world: &World) -> f64 {
    now(world) - world.get_resource::<LastSlotChange>().map_or(0.0, |c| c.0)
}

/// `user_id && (ACCESS_CHANGE_IDS in user_id.access)`.
fn authed(world: &World, computer: &ModularComputer) -> bool {
    computer
        .stored_id
        .and_then(|id| world.get::<IdCard>(id))
        .is_some_and(|card| card.access.iter().any(|a| a == ACCESS_CHANGE_IDS))
}

/// `ui_data`.
pub fn data(world: &World, pc: Entity) -> JobManagerData {
    let authed = world
        .get::<ModularComputer>(pc)
        .is_some_and(|c| authed(world, c));
    let since = since_change(world);
    let cooldown = (CHANGE_POSITION_COOLDOWN - since).round().max(0.0) as u32;
    let Some(jobs) = world.get_resource::<Jobs>() else {
        return JobManagerData {
            authed,
            cooldown,
            ..default()
        };
    };
    let players = player_count(world);
    let opened = world.get::<OpenedPositions>(pc);
    let slots = jobs
        .data
        .jobs
        .iter()
        .enumerate()
        .filter(|(_, j)| j.slots_editable)
        .map(|(i, j)| {
            let o = opened.and_then(|o| o.0.get(&i)).copied().unwrap_or(0);
            let editable = authed && can_edit(j);
            JobSlotRow {
                title: j.title.clone(),
                current: jobs.positions(i),
                total: j.total_positions,
                status_open: editable && can_open(j.total_positions, players, since, o),
                status_close: editable && can_close(j.total_positions, players, since, o),
            }
        })
        .collect();
    JobManagerData {
        authed,
        cooldown,
        slots,
        prioritized: jobs
            .prioritized
            .iter()
            .filter_map(|&j| jobs.data.jobs.get(j))
            .map(|j| j.title.clone())
            .collect(),
    }
}

/// `ui_act`.
pub fn apply(world: &mut World, pc: Entity, act: JobAct) -> Result<(), &'static str> {
    let computer = world.get::<ModularComputer>(pc).ok_or("no computer")?;
    if !authed(world, computer) {
        return Err("no ACCESS_CHANGE_IDS on the ID");
    }
    let players = player_count(world);
    let since = since_change(world);
    let time = now(world);
    let mut opened = world
        .get::<OpenedPositions>(pc)
        .cloned()
        .unwrap_or_default();
    let mut jobs = world.get_resource_mut::<Jobs>().ok_or("no jobs")?;
    let title = match &act {
        JobAct::Open(t) | JobAct::Close(t) | JobAct::Priority(t) => t,
    };
    let j = jobs.data.job(title).ok_or("no such job")?;
    if !can_edit(&jobs.data.jobs[j]) {
        return Err("job slots cannot be edited");
    }
    let total = jobs.data.jobs[j].total_positions;
    let own = opened.0.get(&j).copied().unwrap_or(0);
    let mut stamp = false;
    let mut error = None;
    match act {
        JobAct::Open(_) => {
            if !can_open(total, players, since, own) {
                return Err("cannot open a slot now");
            }
            stamp = own >= 0;
            jobs.data.jobs[j].total_positions += 1;
            *opened.0.entry(j).or_default() += 1;
        }
        JobAct::Close(_) => {
            if !can_close(total, players, since, own) {
                return Err("cannot close a slot now");
            }
            // Closing a slot this computer opened is instant and leaves the clock alone.
            stamp = own <= 0;
            jobs.data.jobs[j].total_positions -= 1;
            *opened.0.entry(j).or_default() -= 1;
            jobs.prune_prioritized();
        }
        JobAct::Priority(_) => {
            if total <= jobs.positions(j) as i32 {
                return Err("no free slot to prioritize");
            }
            if let Some(i) = jobs.prioritized.iter().position(|&p| p == j) {
                jobs.prioritized.remove(i);
            } else if jobs.prioritized.len() < MAX_PRIORITIZED {
                jobs.prioritized.push(j);
            } else {
                error = Some(
                    "Error: CentCom employment protocols restrict prioritising more than 5 jobs.",
                );
            }
        }
    }
    if stamp {
        world.insert_resource(LastSlotChange(time));
    }
    world.entity_mut(pc).insert(opened);
    if let Some(line) = error {
        crate::atmos_machinery::machine_say(world, pc, line);
    }
    play(world, pc, PROMPT_CONFIRM, 50.0, false);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ss13_mapload::jobs::JobsData;

    use super::*;
    use crate::modpc::programs::ID_CONSOLE;

    fn world(players: usize, totals: &[(&str, i32, bool)]) -> (World, Entity) {
        let mut world = World::new();
        world.init_resource::<Time>();
        let data = JobsData {
            jobs: totals
                .iter()
                .map(|&(title, total, editable)| Job {
                    title: title.to_owned(),
                    total_positions: total,
                    slots_editable: editable,
                    ..default()
                })
                .collect(),
            ..default()
        };
        world.insert_resource(Jobs::new(data, 1));
        for i in 0..players {
            world.spawn(ClientToken(format!("p{i}")));
        }
        let card = world
            .spawn(IdCard {
                access: vec![ACCESS_CHANGE_IDS.to_owned()],
            })
            .id();
        let mut pc = ModularComputer::console(ID_CONSOLE, "console", Vec::new());
        pc.stored_id = Some(card);
        let pc = world.spawn(pc).id();
        (world, pc)
    }

    fn wait(world: &mut World, secs: u64) {
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(secs));
    }

    fn total(world: &World, title: &str) -> i32 {
        let jobs = world.resource::<Jobs>();
        jobs.data.jobs[jobs.data.job(title).unwrap()].total_positions
    }

    #[test]
    fn slots_open_within_the_player_share_and_the_cooldown() {
        // 10 players: a slot opens while the job has at most 3, closes while it has more.
        let (mut world, pc) = world(10, &[("Medical Doctor", 3, true), ("Captain", 1, false)]);
        let rows = data(&world, pc);
        assert!(rows.authed);
        assert_eq!(rows.slots.len(), 1, "the captain cannot be edited");
        // The station clock starts at 0: the first change waits out the cooldown.
        assert_eq!(rows.cooldown, 30);
        assert!(!rows.slots[0].status_open);
        assert!(apply(&mut world, pc, JobAct::Open("Medical Doctor".into())).is_err());
        wait(&mut world, 31);
        assert!(data(&world, pc).slots[0].status_open);
        apply(&mut world, pc, JobAct::Open("Medical Doctor".into())).unwrap();
        assert_eq!(total(&world, "Medical Doctor"), 4);
        assert_eq!(data(&world, pc).cooldown, 30);
        // 4 > 3: no more opening; closing undoes this computer's change at once.
        let row = data(&world, pc).slots[0].clone();
        assert!(!row.status_open && row.status_close);
        apply(&mut world, pc, JobAct::Close("Medical Doctor".into())).unwrap();
        assert_eq!(total(&world, "Medical Doctor"), 3);
        // Back at 3 with no own change left: opening waits for the cooldown, closing for more
        // slots.
        assert!(apply(&mut world, pc, JobAct::Open("Medical Doctor".into())).is_err());
        assert!(apply(&mut world, pc, JobAct::Close("Medical Doctor".into())).is_err());
        assert!(apply(&mut world, pc, JobAct::Open("Captain".into())).is_err());
        wait(&mut world, 31);
        apply(&mut world, pc, JobAct::Open("Medical Doctor".into())).unwrap();
        assert_eq!(total(&world, "Medical Doctor"), 4);
    }

    #[test]
    fn closing_below_the_share_needs_more_slots_than_it() {
        let (mut world, pc) = world(10, &[("Cook", 4, true), ("Assistant", -1, true)]);
        wait(&mut world, 31);
        apply(&mut world, pc, JobAct::Close("Cook".into())).unwrap();
        assert_eq!(total(&world, "Cook"), 3);
        // The closed slot reopens at once; the unlimited assistant is never changed.
        apply(&mut world, pc, JobAct::Open("Cook".into())).unwrap();
        assert_eq!(total(&world, "Cook"), 4);
        assert!(apply(&mut world, pc, JobAct::Open("Assistant".into())).is_err());
        assert_eq!(total(&world, "Assistant"), -1);
    }

    #[test]
    fn up_to_five_jobs_with_free_slots_are_prioritized() {
        let titles = ["A", "B", "C", "D", "E", "F", "G"];
        let mut jobs: Vec<(&str, i32, bool)> = titles.iter().map(|&t| (t, 1, true)).collect();
        jobs[6].1 = 0;
        let (mut world, pc) = world(1, &jobs);
        for t in &titles[..6] {
            apply(&mut world, pc, JobAct::Priority((*t).into())).unwrap();
        }
        assert_eq!(data(&world, pc).prioritized, ["A", "B", "C", "D", "E"]);
        // No free slot: refused.
        assert!(apply(&mut world, pc, JobAct::Priority("G".into())).is_err());
        // Toggled off; a filled job drops out.
        apply(&mut world, pc, JobAct::Priority("A".into())).unwrap();
        let b = world.resource::<Jobs>().data.job("B").unwrap();
        world.resource_mut::<Jobs>().add_position(b);
        assert_eq!(data(&world, pc).prioritized, ["C", "D", "E"]);
    }

    #[test]
    fn without_change_ids_nothing_changes() {
        let (mut world, pc) = world(10, &[("Cook", 1, true)]);
        wait(&mut world, 31);
        let card = world.get::<ModularComputer>(pc).unwrap().stored_id.unwrap();
        world.get_mut::<IdCard>(card).unwrap().access = vec!["hop".into()];
        assert!(!data(&world, pc).authed);
        assert!(!data(&world, pc).slots[0].status_open);
        assert!(apply(&mut world, pc, JobAct::Open("Cook".into())).is_err());
        assert!(apply(&mut world, pc, JobAct::Priority("Cook".into())).is_err());
        assert!(world.resource::<Jobs>().prioritized.is_empty());
        assert_eq!(total(&world, "Cook"), 1);
    }
}
