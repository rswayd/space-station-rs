//! A modular computer's paper (`stored_paper`, `max_paper`): `print_text` puts a printed sheet
//! on the computer's tile, a paper or a paper bin used on the computer refills it
//! (`paper_act`, `paper_bin_act`). The crew list prints the manifest (`crew_manifest`
//! `PRG_print`).
// shortcut: no examine line with the paper count (the computers have no examine hook yet).

use bevy::prelude::*;
use ss13_mapload::{DmItem, DmName};

use super::pda::{ModularComputer, play, turf_of};
use crate::obj_damage::is_under;
use crate::service::PaperBin;

/// `max_paper`.
pub const MAX_PAPER: u32 = 30;
/// `stored_paper` of a computer, and of the paper-heavy PDAs.
const STORED_PAPER: u32 = 10;
const ROLE_STORED_PAPER: u32 = 20;
/// The PDAs that start with `stored_paper = 20`.
const PAPER_PDAS: [&str; 2] = [
    "/obj/item/modular_computer/pda/crew/heads/quartermaster",
    "/obj/item/modular_computer/pda/crew/cargo",
];
const PAPER: &str = "/obj/item/paper";
const PAPER_BIN: &str = "/obj/item/paper_bin";
const PAPER_INSERT: &str = "sound/machines/computer/paper_insert.ogg";

/// `stored_paper` of a new computer of type `path`.
pub fn starting_paper(path: &str) -> u32 {
    if PAPER_PDAS.iter().any(|p| is_under(path, p)) {
        ROLE_STORED_PAPER
    } else {
        STORED_PAPER
    }
}

/// `print_text(text, paper_title)`: `false` without paper.
pub fn print_text(world: &mut World, pc: Entity, text: String, title: &str) -> bool {
    if world
        .get::<ModularComputer>(pc)
        .is_none_or(|c| c.stored_paper == 0)
    {
        return false;
    }
    let Some(at) = turf_of(world, pc) else {
        return false;
    };
    let Some(paper) = crate::construction::spawn_obj(world, PAPER, at) else {
        return false;
    };
    if !title.is_empty() {
        world.entity_mut(paper).insert(DmName {
            name: title.to_owned(),
            desc: String::new(),
        });
    }
    crate::service::write_printed(world, paper, text);
    if let Some(mut c) = world.get_mut::<ModularComputer>(pc) {
        c.stored_paper -= 1;
    }
    true
}

/// `paper_act` / `paper_bin_act` of `held` used on the computer `target`.
pub fn insert_paper(world: &mut World, mob: Entity, held: Entity, target: Entity) -> bool {
    let Some(stored) = world.get::<ModularComputer>(target).map(|c| c.stored_paper) else {
        return false;
    };
    let path = world
        .get::<DmItem>(held)
        .map(|i| i.path.clone())
        .unwrap_or_default();
    if is_under(&path, PAPER) {
        if stored >= MAX_PAPER {
            crate::balloon::balloon_alert(world, mob, target, "нет больше места!");
            return true;
        }
        world.despawn(held);
        add_paper(world, target, 1);
        crate::balloon::balloon_alert(world, mob, target, "бумага вставлена");
        play(world, target, PAPER_INSERT, 40.0, true);
        return true;
    }
    let Some(bin) = world.get::<PaperBin>(held).cloned() else {
        return false;
    };
    if !is_under(&path, PAPER_BIN) {
        return false;
    }
    if bin.total == 0 {
        crate::balloon::balloon_alert(world, mob, target, "корзина пуста!");
        return true;
    }
    let added = bin.total.min(MAX_PAPER.saturating_sub(stored));
    if added == 0 {
        return true;
    }
    // `remove_paper`: the papers put into the bin go first, then its blank sheets.
    let mut stack = bin.stack.clone();
    for _ in 0..added {
        if let Some(sheet) = stack.pop()
            && world.get_entity(sheet).is_ok()
        {
            world.despawn(sheet);
        }
    }
    if let Some(mut state) = world.get_mut::<PaperBin>(held) {
        state.total -= added;
        state.stack = stack;
    }
    crate::service::refresh_bin_look(world, held);
    add_paper(world, target, added);
    crate::balloon::balloon_alert(world, mob, target, "бумага вставлена");
    let now = world
        .get::<ModularComputer>(target)
        .map_or(0, |c| c.stored_paper);
    if let Some(client) = world.get::<crate::server::PlayerMob>(mob).map(|p| p.client) {
        crate::tools::tell(
            world,
            client,
            ss13_shared::chat::Span::Notice,
            format!(
                "Добавлено {added} новых листов. У вас теперь {now} / {MAX_PAPER} сохранённой \
                 бумага для печати."
            ),
        );
    }
    play(world, target, PAPER_INSERT, 40.0, true);
    true
}

/// `computer.visible_message(span_notice("\The [computer] prints out a paper."))`.
pub fn announce_print(world: &mut World, pc: Entity) {
    let Some(at) = turf_of(world, pc) else {
        return;
    };
    let name = ss13_shared::capitalize(&crate::security::name_of(world, pc));
    let sends = crate::pull::visible_message(
        world,
        at,
        ss13_shared::chat::ChatChannel::Local,
        (
            ss13_shared::chat::Span::Notice,
            format!("{name} prints out a paper."),
        ),
        &[],
    );
    for send in sends.into_iter().filter(|s| !s.clients.is_empty()) {
        world.write_message(send);
    }
}

/// `crew_manifest/ui_act("PRG_print")`.
pub fn print_manifest(world: &mut World, client: Entity, pc: Entity) -> Result<(), &'static str> {
    let departments = match (
        world.get_resource::<crate::jobs::Jobs>(),
        world.get_resource::<crate::records::manifest::Manifest>(),
    ) {
        (Some(jobs), Some(manifest)) => manifest.departments(&jobs.data),
        _ => Vec::new(),
    };
    let text = format!("<h4>Crew Manifest</h4><br>{}", manifest_html(&departments));
    let title = format!(
        "crew manifest ({})",
        crate::records::manifest::round_timestamp(world)
    );
    if !print_text(world, pc, text, &title) {
        crate::tools::tell(
            world,
            client,
            ss13_shared::chat::Span::Notice,
            "Printer is out of paper.",
        );
        return Ok(());
    }
    announce_print(world, pc);
    Ok(())
}

/// `/datum/manifest/get_html(monochrome = FALSE)`.
pub fn manifest_html(departments: &[super::ManifestDepartment]) -> String {
    let mut html = String::from(
        "<head><style>.manifest {border-collapse:collapse;}.manifest td, th {border:1px solid \
         #DEF; background-color:white; color:black; padding:.25em}.manifest th {height: 2em; \
         background-color: #48C; color:white}.manifest tr.head th { background-color: #488; }\
         .manifest tr.alt td {background-color: #DEF}</style></head><table class=\"manifest\" \
         width='350px'><tr class='head'><th>Name</th><th>Rank</th></tr>",
    );
    for department in departments {
        html.push_str(&format!("<tr><th colspan=3>{}</th></tr>", department.name));
        for (i, (name, rank)) in department.entries.iter().enumerate() {
            let class = if i % 2 == 1 { " class='alt'" } else { "" };
            html.push_str(&format!("<tr{class}><td>{name}</td><td>{rank}</td></tr>"));
        }
    }
    html.push_str("</table>");
    html
}

fn add_paper(world: &mut World, pc: Entity, n: u32) {
    if let Some(mut c) = world.get_mut::<ModularComputer>(pc) {
        c.stored_paper += n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_pdas_start_with_more_paper() {
        assert_eq!(
            starting_paper("/obj/item/modular_computer/pda/crew/cargo"),
            20
        );
        assert_eq!(
            starting_paper("/obj/item/modular_computer/pda/crew/heads/quartermaster"),
            20
        );
        assert_eq!(starting_paper("/obj/item/modular_computer/pda/crew"), 10);
        assert_eq!(
            starting_paper(crate::modpc::programs::ID_CONSOLE),
            STORED_PAPER
        );
    }

    #[test]
    fn the_manifest_prints_as_a_table() {
        let html = manifest_html(&[super::super::ManifestDepartment {
            name: "Security".into(),
            entries: vec![
                ("Ann".into(), "Head of Security".into()),
                ("Bob".into(), "Security Officer".into()),
            ],
        }]);
        assert!(html.contains("<tr><th colspan=3>Security</th></tr>"));
        assert!(html.contains("<tr><td>Ann</td><td>Head of Security</td></tr>"));
        assert!(html.contains("<tr class='alt'><td>Bob</td><td>Security Officer</td></tr>"));
        assert!(html.ends_with("</table>"));
    }

    #[test]
    fn printing_needs_paper() {
        let mut world = World::new();
        let mut pc = ModularComputer::pda("/obj/item/modular_computer/pda/crew", "PDA");
        pc.stored_paper = 0;
        let pc = world.spawn(pc).id();
        assert!(!print_text(&mut world, pc, "text".into(), "report"));
    }
}
