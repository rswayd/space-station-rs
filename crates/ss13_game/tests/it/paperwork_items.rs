//! Paperwork items over a loopback server: premade papers fill their `[key]`s and scraps keep
//! their sprite; the writer's keys and an autofill field; a pen clicks; folders take paperwork,
//! give it back on a right click, are renamed by a pen and cut apart; paperwork tells whose job
//! it is and the photocopier copies it stamped; the labeler sticks and peels a label; a paper
//! bin holds a pen; a stamped paper's plane shows the stamp, a syndicate plane hits the eyes; a
//! paper in a fire burns to ash.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_game::inventory::{CarriedBy, Inventory};
use ss13_game::service::{Labels, Paper, PaperBin, Paperwork, PenClicked, Photocopier};
use ss13_game::storage::StoredIn;
use ss13_game::testing::{self, Drive, fixture_map, write_fixture};
use ss13_mapload::{DmItem, DmName, DmObj, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::protocol::{ClickModifiers, ClientIntent, InventorySlot};
use ss13_shared::{Appearance, TilePos};
use ss13_tgui::UiInterface;
use ss13_tgui::interfaces::list_input::ListInputUi;
use ss13_tgui::interfaces::text_input::TextInputUi;
use ss13_tgui::server::UiWindow;

const TYPES: &str = r##"{
  "schema": 3,
  "types": {
    "/datum": { "parent": null },
    "/atom": { "parent": "/datum", "vars": {
        "name": null, "desc": null, "icon": null, "icon_state": null, "layer": 2, "plane": -4,
        "alpha": 255, "color": null, "dir": 2, "density": 0, "opacity": 0, "pixel_x": 0,
        "pixel_y": 0, "invisibility": 0 } },
    "/atom/movable": { "parent": "/atom", "declared_vars": { "layer": 3, "anchored": 0 } },
    "/obj": { "parent": "/atom/movable", "declared_vars": { "force": 0, "damtype": "brute" } },
    "/obj/effect": { "parent": "/obj" },
    "/obj/effect/landmark": { "parent": "/obj/effect", "declared_vars": {
        "icon": { "resource": "l.dmi" }, "icon_state": "x2", "invisibility": 101 } },
    "/obj/effect/landmark/start": { "parent": "/obj/effect/landmark" },
    "/obj/effect/landmark/start/assistant": { "parent": "/obj/effect/landmark/start" },
    "/obj/effect/decal": { "parent": "/obj/effect" },
    "/obj/effect/decal/cleanable": { "parent": "/obj/effect/decal" },
    "/obj/effect/decal/cleanable/ash": { "parent": "/obj/effect/decal/cleanable",
        "vars": { "name": "ashes" }, "declared_vars": { "name": "ashes",
        "icon": { "resource": "t.dmi" }, "icon_state": "floor" } },
    "/obj/item": { "parent": "/obj", "declared_vars": {
        "icon": { "resource": "i.dmi" }, "icon_state": "card_grey", "interaction_flags_item": 1,
        "slot_flags": 0, "inhand_icon_state": null, "w_class": 1,
        "lefthand_file": { "resource": "l.dmi" }, "righthand_file": { "resource": "r.dmi" },
        "worn_icon": null, "worn_icon_state": null, "attack_speed": 8 } },
    "/obj/item/paper": { "parent": "/obj/item", "declared_vars": { "name": "paper",
        "icon_state": "paper", "default_raw_text": null, "show_written_words": 1,
        "resistance_flags": 4, "max_integrity": 50 } },
    "/obj/item/paper/fluff": { "parent": "/obj/item/paper", "declared_vars": {
        "default_raw_text": "Станция: [station_name] \\[x\\]" } },
    "/obj/item/paper/crumpled": { "parent": "/obj/item/paper", "declared_vars": {
        "icon_state": "scrap", "show_written_words": 0, "default_raw_text": "scrap" } },
    "/obj/item/paper/form": { "parent": "/obj/item/paper", "declared_vars": {
        "default_raw_text": "Имя: [input_field autofill_type=name]" } },
    "/obj/item/pen": { "parent": "/obj/item", "declared_vars": { "icon_state": "pen" } },
    "/obj/item/folder": { "parent": "/obj/item", "declared_vars": { "name": "folder" } },
    "/obj/item/paperwork": { "parent": "/obj/item", "declared_vars": {
        "name": "paperwork documents" } },
    "/obj/item/paperwork/cargo": { "parent": "/obj/item/paperwork" },
    "/obj/item/paperwork/photocopy": { "parent": "/obj/item/paperwork" },
    "/obj/item/stamp": { "parent": "/obj/item", "declared_vars": { "icon_state": "stamp-ok" } },
    "/obj/item/stamp/head": { "parent": "/obj/item/stamp" },
    "/obj/item/stamp/head/qm": { "parent": "/obj/item/stamp/head", "declared_vars": {
        "icon_state": "stamp-qm" } },
    "/obj/item/hand_labeler": { "parent": "/obj/item", "declared_vars": {
        "icon_state": "labeler0" } },
    "/obj/item/paper_bin": { "parent": "/obj/item", "declared_vars": { "name": "paper bin",
        "icon_state": "paper_bin1", "w_class": 3 } },
    "/obj/item/paperplane": { "parent": "/obj/item", "declared_vars": {
        "icon_state": "paperplane" } },
    "/obj/item/paperplane/syndicate": { "parent": "/obj/item/paperplane" },
    "/obj/item/toner": { "parent": "/obj/item" },
    "/obj/item/wirecutters": { "parent": "/obj/item", "declared_vars": {
        "tool_behaviour": "cutters" } },
    "/obj/item/card": { "parent": "/obj/item" },
    "/obj/item/card/id": { "parent": "/obj/item/card", "declared_vars": {
        "access": { "list": [] }, "icon_state": "card_grey", "slot_flags": 256 } },
    "/obj/item/card/id/advanced": { "parent": "/obj/item/card/id" },
    "/obj/item/clothing": { "parent": "/obj/item" },
    "/obj/item/clothing/under": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 2 } },
    "/obj/item/clothing/under/color": { "parent": "/obj/item/clothing/under" },
    "/obj/item/clothing/under/color/grey": { "parent": "/obj/item/clothing/under/color" },
    "/obj/item/clothing/shoes": { "parent": "/obj/item/clothing", "declared_vars": { "slot_flags": 128 } },
    "/obj/item/clothing/shoes/sneakers": { "parent": "/obj/item/clothing/shoes" },
    "/obj/item/clothing/shoes/sneakers/black": { "parent": "/obj/item/clothing/shoes/sneakers" },
    "/obj/machinery": { "parent": "/obj", "declared_vars": { "density": 1, "anchored": 1,
        "icon": { "resource": "i.dmi" }, "icon_state": "card_grey" } },
    "/obj/machinery/photocopier": { "parent": "/obj/machinery" },
    "/obj/machinery/photocopier/prebuilt": { "parent": "/obj/machinery/photocopier" },
    "/mob": { "parent": "/atom/movable", "declared_vars": { "layer": 4, "density": 1 } },
    "/mob/living": { "parent": "/mob" },
    "/mob/living/carbon": { "parent": "/mob/living" },
    "/mob/living/carbon/human": { "parent": "/mob/living/carbon", "declared_vars": {
        "icon": { "resource": "h.dmi" }, "icon_state": "human_basic" } },
    "/turf": { "parent": "/atom", "declared_vars": { "icon": { "resource": "t.dmi" } } },
    "/turf/open": { "parent": "/turf" },
    "/turf/open/floor": { "parent": "/turf/open", "declared_vars": { "icon_state": "floor" } },
    "/turf/open/space": { "parent": "/turf/open" },
    "/turf/open/space/basic": { "parent": "/turf/open/space" },
    "/turf/closed": { "parent": "/turf", "declared_vars": { "density": 1, "opacity": 1 } },
    "/turf/closed/wall": { "parent": "/turf/closed", "declared_vars": { "icon_state": "wall" } },
    "/area": { "parent": "/atom", "declared_vars": { "requires_power": 0 } },
    "/area/space": { "parent": "/area", "declared_vars": { "static_lighting": 0 } }
  }
}"##;

/// The player starts at (2,3), the items lie on (3,3), the photocopier stands at (2,4).
const MAP: &str = r##""w" = (/turf/closed/wall,/area/space)
"f" = (/turf/open/floor,/area/space)
"s" = (/obj/effect/landmark/start/assistant,/turf/open/floor,/area/space)
"o" = (/obj/item/paper,/obj/item/paper/fluff,/obj/item/paper/crumpled,/obj/item/paper/form,/obj/item/pen,/obj/item/folder,/obj/item/paperwork/cargo,/obj/item/stamp/head/qm,/obj/item/hand_labeler,/obj/item/paper_bin,/obj/item/paperplane/syndicate,/obj/item/wirecutters,/turf/open/floor,/area/space)
"Q" = (/obj/machinery/photocopier/prebuilt,/turf/open/floor,/area/space)

(1,1,1) = {"
wwwww
wQffw
wsofw
wfffw
wwwww
"}
"##;

const STATES: [(&str, &str); 17] = [
    ("t.dmi", "floor"),
    ("t.dmi", "wall"),
    ("l.dmi", "x2"),
    ("h.dmi", "human_basic"),
    ("i.dmi", "card_grey"),
    ("i.dmi", "paper"),
    ("i.dmi", "paper_words"),
    ("i.dmi", "scrap"),
    ("i.dmi", "scrap_words"),
    ("i.dmi", "pen"),
    ("i.dmi", "pen_retracted"),
    ("i.dmi", "paper_stamp-qm"),
    ("i.dmi", "paperplane"),
    ("i.dmi", "paperplane_stamp-qm"),
    ("i.dmi", "paper_bin1"),
    ("i.dmi", "paper_bin0"),
    ("i.dmi", "paper_bin_overlay"),
];

const PAPER: &str = "/obj/item/paper";
const FLUFF: &str = "/obj/item/paper/fluff";
const SCRAP: &str = "/obj/item/paper/crumpled";
const FORM: &str = "/obj/item/paper/form";
const PEN: &str = "/obj/item/pen";
const FOLDER: &str = "/obj/item/folder";
const CARGO_WORK: &str = "/obj/item/paperwork/cargo";
const PHOTOCOPY: &str = "/obj/item/paperwork/photocopy";
const QM_STAMP: &str = "/obj/item/stamp/head/qm";
const LABELER: &str = "/obj/item/hand_labeler";
const BIN: &str = "/obj/item/paper_bin";
const PLANE: &str = "/obj/item/paperplane";
const SYNDICATE_PLANE: &str = "/obj/item/paperplane/syndicate";
const CUTTERS: &str = "/obj/item/wirecutters";
const COPIER: &str = "/obj/machinery/photocopier/prebuilt";

fn fixture_assets(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("paperwork_items_fixture")
        .join(test);
    let used = [
        "/obj/effect/landmark/start/assistant",
        "/obj/effect/decal/cleanable/ash",
        PAPER,
        FLUFF,
        SCRAP,
        FORM,
        PEN,
        FOLDER,
        CARGO_WORK,
        PHOTOCOPY,
        QM_STAMP,
        LABELER,
        BIN,
        PLANE,
        SYNDICATE_PLANE,
        CUTTERS,
        "/obj/item/toner",
        COPIER,
        "/turf/open/floor",
        "/turf/closed/wall",
        "/turf/open/space/basic",
        "/area/space",
    ];
    write_fixture(&dir, TYPES, &used, &STATES, &[("map.dmm", MAP)])
}

/// The station and the id of the last prompt window answered.
struct Station(testing::Station, u32);
ss13_game::drive_station!(Station, 0);

impl Station {
    fn start(test: &str) -> Self {
        let assets = fixture_assets(test);
        let mut s = testing::Station::start(fixture_map(&assets, &["map.dmm"]), |app| {
            app.add_plugins(ss13_chat::server::ChatServerPlugin);
        });
        s.join_all(1, |_| {});
        let mut s = Self(s, 0);
        let mob = s.players[0].mob;
        s.server
            .world_mut()
            .entity_mut(mob)
            .insert(TilePos::new(2, 3, 1));
        for _ in 0..5 {
            s.tick();
        }
        s
    }

    fn item(&mut self, path: &str) -> Entity {
        let world = self.server.world_mut();
        let mut q = world.query::<(Entity, &DmItem)>();
        q.iter(world)
            .find(|(_, i)| i.path == path)
            .map(|(e, _)| e)
            .unwrap_or_else(|| panic!("{path} on the map"))
    }

    fn obj(&mut self, path: &str) -> Entity {
        let world = self.server.world_mut();
        let mut q = world.query::<(Entity, &DmObj)>();
        q.iter(world)
            .find(|(_, o)| o.path == path)
            .map(|(e, _)| e)
            .unwrap_or_else(|| panic!("{path} on the map"))
    }

    /// `item` into the mob's active hand, whatever was there dropped onto (3,3).
    fn put_in_hand(&mut self, item: Entity) {
        let mob = self.players[0].mob;
        let world = self.server.world_mut();
        let hand = world.get::<Inventory>(mob).unwrap().active;
        if let Some(old) = world.get::<Inventory>(mob).unwrap().hands[hand] {
            world
                .entity_mut(old)
                .remove::<CarriedBy>()
                .insert(TilePos::new(3, 3, 1));
        }
        world
            .entity_mut(item)
            .remove::<(TilePos, StoredIn)>()
            .insert(CarriedBy(mob));
        world.get_mut::<Inventory>(mob).unwrap().hands[hand] = Some(item);
    }

    fn empty_hand(&mut self) {
        let mob = self.players[0].mob;
        let world = self.server.world_mut();
        let hand = world.get::<Inventory>(mob).unwrap().active;
        if let Some(old) = world.get::<Inventory>(mob).unwrap().hands[hand] {
            world
                .entity_mut(old)
                .remove::<CarriedBy>()
                .insert(TilePos::new(3, 3, 1));
        }
        world.get_mut::<Inventory>(mob).unwrap().hands[hand] = None;
    }

    fn active(&self) -> Option<Entity> {
        self.get::<Inventory>(self.players[0].mob).active_item()
    }

    fn active_slot(&self) -> InventorySlot {
        if self.get::<Inventory>(self.players[0].mob).active == 0 {
            InventorySlot::LeftHand
        } else {
            InventorySlot::RightHand
        }
    }

    fn window(&mut self, interface: &str) -> Option<u32> {
        let link = self.players[0].link;
        let world = self.server.world_mut();
        let mut q = world.query::<&UiWindow>();
        q.iter(world)
            .filter(|w| w.client == link && w.interface == interface)
            .map(|w| w.id)
            .max()
    }

    /// Waits for a window of `interface` newer than the last one answered and answers it.
    fn answer(&mut self, interface: &str, action: &str, key: &str, value: &str) {
        let last = self.1;
        self.run_until(&format!("{interface} opens for {value}"), |s| {
            s.window(interface).is_some_and(|id| id > last)
        });
        let id = self.window(interface).unwrap();
        self.1 = id;
        self.act(0, id, action, &[(key, value)]);
    }

    fn pick(&mut self, entry: &str) {
        self.answer(ListInputUi::NAME, "submit", "entry", entry);
    }

    fn type_in(&mut self, text: &str) {
        self.answer(TextInputUi::NAME, "submit", "entry", text);
    }

    fn name(&self, e: Entity) -> String {
        self.get::<DmName>(e).name.clone()
    }

    fn state(&self, icon: &str, state: &str) -> ss13_shared::IconStateId {
        self.server
            .world()
            .resource::<IconIndex>()
            .get(icon, state)
            .unwrap_or_else(|| panic!("{icon}:{state} in the fixture"))
    }

    fn count(&mut self, path: &str) -> usize {
        let world = self.server.world_mut();
        let mut q = world.query::<&DmItem>();
        q.iter(world).filter(|i| i.path == path).count()
    }
}

#[test]
fn papers_fill_keys_and_pens_write_and_click() {
    let mut s = Station::start("papers_fill_keys_and_pens_write_and_click");
    let (fluff, scrap, form, paper) = (s.item(FLUFF), s.item(SCRAP), s.item(FORM), s.item(PAPER));
    s.run_until("the premade papers have their text", |s| {
        [fluff, scrap, form]
            .iter()
            .all(|&p| s.try_get::<Paper>(p).is_some_and(|p| !p.inputs.is_empty()))
    });
    // `replace_text_keys(default_raw_text)` without a user; `\[x\]` is a plain `[x]`.
    let text = s.get::<Paper>(fluff).inputs[0].raw_text.clone();
    assert!(
        text.starts_with("Станция: ") && text.ends_with(" [x]"),
        "{text}"
    );
    assert!(!text.contains("[station_name]"), "{text}");
    // `show_written_words = FALSE`: a written scrap keeps its sprite.
    let scrap_state = s.state("i.dmi", "scrap");
    assert_eq!(s.get::<Appearance>(scrap).icon_state, scrap_state);

    let mob = s.players[0].mob;
    let name = s.get::<Name>(mob).as_str().to_owned();
    let pen = s.item(PEN);
    s.put_in_hand(pen);
    // The form's autofill field fills itself with the writer's name.
    s.click(0, form);
    s.pick("Field 1: Имя: (автозаполнение: Имя)");
    s.run_until("the field is autofilled", |s| {
        s.get::<Paper>(form).inputs[0].full_text() == format!("Имя: {name}")
    });
    // What the writer types has their keys filled in.
    s.click(0, paper);
    s.type_in("[name] was here");
    s.run_until("the paper is written on", |s| {
        s.get::<Paper>(paper)
            .inputs
            .last()
            .is_some_and(|i| i.raw_text == format!("{name} was here"))
    });

    // The pen clicks its nib in: it writes nothing then, and clicks back out.
    let slot = s.active_slot();
    s.send(0, ClientIntent::ClickSlot(slot));
    s.run_until("the pen is clicked", |s| {
        s.try_get::<PenClicked>(pen).is_some()
    });
    let retracted = s.state("i.dmi", "pen_retracted");
    assert_eq!(s.get::<Appearance>(pen).icon_state, retracted);
    s.send(0, ClientIntent::ClickSlot(slot));
    s.run_until("the pen is clicked back", |s| {
        s.try_get::<PenClicked>(pen).is_none()
    });
}

#[test]
fn folders_hold_paperwork_are_renamed_and_cut() {
    let mut s = Station::start("folders_hold_paperwork_are_renamed_and_cut");
    let (folder, work) = (s.item(FOLDER), s.item(CARGO_WORK));
    s.run_until("the folder and paperwork are set up", |s| {
        s.try_get::<Paperwork>(work).is_some()
    });
    s.put_in_hand(work);
    s.click(0, folder);
    s.run_until("the paperwork is in the folder", |s| {
        s.try_get::<StoredIn>(work).is_some_and(|i| i.0 == folder)
    });
    let mut lines = Vec::new();
    let mob = s.players[0].mob;
    ss13_game::service::paperwork_examine_lines(s.server.world(), mob, folder, &mut lines);
    let name = s
        .server
        .world()
        .get::<ss13_mapload::DmName>(work)
        .unwrap()
        .name
        .clone();
    let hint = format!("Right-click to remove {name}.");
    assert!(lines.iter().any(|(_, t)| *t == hint), "{lines:?}");
    // A right click with an empty hand takes it back out.
    s.empty_hand();
    let right = ClickModifiers {
        right: true,
        ..Default::default()
    };
    s.click_with(0, folder, right);
    s.run_until("the paperwork is back in hand", |s| {
        s.active() == Some(work)
    });

    // The pen renames it, then resets the name.
    let pen = s.item(PEN);
    s.put_in_hand(pen);
    s.click(0, folder);
    s.pick("Rename");
    s.type_in("Отчёты");
    s.run_until("the folder is renamed", |s| {
        s.name(folder) == "folder - 'Отчёты'"
    });
    s.click(0, folder);
    s.pick("Reset");
    s.run_until("the name is back", |s| s.name(folder) == "folder");

    // Wirecutters cut the empty folder apart.
    let cutters = s.item(CUTTERS);
    s.put_in_hand(cutters);
    s.click(0, folder);
    s.run_until("the folder is cut apart", |s| {
        s.server.world().get_entity(folder).is_err()
    });
}

#[test]
fn paperwork_tells_its_job_and_is_photocopied_stamped() {
    let mut s = Station::start("paperwork_tells_its_job_and_is_photocopied_stamped");
    let (work, stamp, copier) = (s.item(CARGO_WORK), s.item(QM_STAMP), s.obj(COPIER));
    s.run_until("the copier is set up with paper and toner", |s| {
        s.try_get::<Photocopier>(copier)
            .is_some_and(|c| c.paper == 30 && c.toner.is_some())
            && s.try_get::<Paperwork>(work).is_some()
    });
    // An assistant learns whose job it is.
    let mob = s.players[0].mob;
    let mut lines: Vec<(Span, String)> = Vec::new();
    ss13_game::service::paperwork_examine_more(s.server.world(), mob, work, &mut lines);
    assert!(
        lines
            .iter()
            .any(|(_, t)| t.ends_with("this looks like a job for the Quartermaster.")),
        "{lines:?}"
    );
    s.put_in_hand(stamp);
    s.click(0, work);
    s.run_until("the paperwork is stamped", |s| {
        s.get::<Paperwork>(work).stamped
    });

    s.put_in_hand(work);
    s.click(0, copier);
    s.run_until("the paperwork is in the copier", |s| {
        s.get::<Photocopier>(copier).object == Some(work)
    });
    s.empty_hand();
    s.click(0, copier);
    s.pick("Copy (1)");
    s.run_until("the photocopy comes out", |s| s.count(PHOTOCOPY) == 1);
    let copy = s.item(PHOTOCOPY);
    let copied = s.get::<Paperwork>(copy).clone();
    assert!(copied.photocopy && copied.stamped, "{copied:?}");
    assert_eq!(copied.stamp_icon, "paper_stamp-pc");
    assert_eq!(copied.requested, "/obj/item/stamp/head/qm");
    assert_eq!(s.get::<Photocopier>(copier).paper, 20, "10 sheets a copy");

    // No copies of copies.
    s.put_in_hand(copy);
    s.click(0, copier);
    for _ in 0..5 {
        s.tick();
    }
    assert!(
        s.try_get::<StoredIn>(copy).is_none(),
        "the photocopy is refused"
    );
}

#[test]
fn labels_bins_planes_and_fire() {
    let mut s = Station::start("labels_bins_planes_and_fire");
    let (labeler, bin) = (s.item(LABELER), s.item(BIN));
    s.run_until("the bin is set up", |s| {
        s.try_get::<PaperBin>(bin).is_some()
    });
    // The labeler turns on, asks for its text and sticks a label on the bin.
    s.put_in_hand(labeler);
    let slot = s.active_slot();
    s.send(0, ClientIntent::ClickSlot(slot));
    s.type_in("Входящие");
    for _ in 0..3 {
        s.tick();
    }
    s.click(0, bin);
    s.run_until("the bin is labelled", |s| {
        s.name(bin) == "paper bin (Входящие)"
    });
    assert_eq!(s.get::<Labels>(bin).0.len(), 1);
    // Off, it peels the label off.
    s.send(0, ClientIntent::ClickSlot(slot));
    for _ in 0..3 {
        s.tick();
    }
    s.click(0, bin);
    s.run_until("the label is off", |s| s.name(bin) == "paper bin");
    assert!(s.try_get::<Labels>(bin).is_none());

    // A pen goes into the bin and comes out first, then a sheet.
    let pen = s.item(PEN);
    s.put_in_hand(pen);
    s.click(0, bin);
    s.run_until("the pen is in the bin", |s| {
        s.get::<PaperBin>(bin).pen == Some(pen)
    });
    s.empty_hand();
    s.click(0, bin);
    s.run_until("the pen is back in hand", |s| s.active() == Some(pen));
    s.empty_hand();
    s.click(0, bin);
    s.run_until("a sheet is taken", |s| s.get::<PaperBin>(bin).total == 29);
    let mob = s.players[0].mob;
    let mut lines = Vec::new();
    ss13_game::service::paperwork_examine_lines(s.server.world(), mob, bin, &mut lines);
    assert!(
        lines.iter().any(|(_, t)| t == "It contains 29 papers."),
        "{lines:?}"
    );

    // A stamped paper folds into a plane that shows the stamp.
    let (paper, stamp) = (s.item(PAPER), s.item(QM_STAMP));
    s.run_until("the paper is set up", |s| {
        s.try_get::<Paper>(paper).is_some()
    });
    s.put_in_hand(stamp);
    // `item` may pick the sheet just taken from the bin, which `put_in_hand` dropped.
    s.run_until("the paper is seen", |s| s.net_id(0, paper).is_some());
    s.click(0, paper);
    s.run_until("the paper is stamped", |s| {
        !s.get::<Paper>(paper).stamp_cache.is_empty()
    });
    s.put_in_hand(paper);
    let slot = s.active_slot();
    s.send(0, ClientIntent::AltClickSlot(slot));
    s.run_until("a plane is in hand", |s| {
        s.active()
            .is_some_and(|i| s.try_get::<DmItem>(i).is_some_and(|d| d.path == PLANE))
    });
    let plane = s.active().unwrap();
    let stamped = s.state("i.dmi", "paperplane_stamp-qm");
    assert!(
        s.get::<Appearance>(plane)
            .overlays
            .iter()
            .any(|o| o.icon_state == stamped)
    );

    // The syndicate plane always finds uncovered eyes.
    let syndicate = s.item(SYNDICATE_PLANE);
    ss13_game::service::paperplane_hit(s.server.world_mut(), syndicate, mob);
    assert!(
        s.get::<ss13_game::status_effects::StatusEffects>(mob)
            .paralyze
            > 0.0
    );

    // A hotspot sets the scrap alight: it burns to ash.
    let scrap = s.item(SCRAP);
    s.run_until("the scrap is set up", |s| {
        s.try_get::<Paper>(scrap).is_some()
    });
    assert!(ss13_game::service::paperwork_fire_act(
        s.server.world_mut(),
        scrap,
        1000.0
    ));
    assert!(s.try_get::<ss13_game::fire::Burning>(scrap).is_some());
    s.run_until_for(20.0, "the scrap burns away", |s| {
        s.server.world().get_entity(scrap).is_err()
    });
    let ashes = {
        let world = s.server.world_mut();
        let mut q = world.query::<&DmName>();
        q.iter(world).filter(|n| n.name == "ashes").count()
    };
    assert_eq!(ashes, 1);
}
