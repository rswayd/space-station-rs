//! Clipboards, folders, paper planes, the photocopier and the fax machine (server), after tg
//! `code/modules/paperwork/clipboard.dm`, `folders.dm`, `paperplane.dm`, `photocopier.dm` and
//! `fax.dm`.
//!
//! - A clipboard holds papers (the last clipped on top) and one pen. A paper clips on, a pen
//!   slots in, anything else is used on the top paper. In hand it lists its papers (tgui
//!   `Clipboard` as a list): read, write with its pen, take out, move to the top; take the pen.
//! - A folder holds papers, photos, secret documents and paperwork (the premade ones start with
//!   theirs); in hand it lists them to read, look at or take out, a right click takes the first
//!   one out. A pen renames it (`folder - 'name'`, or back), a knife or wirecutters cut an empty
//!   one into cardboard.
//! - Alt-click folds a paper into a paper plane (in the hands when next to it), drawn with the
//!   paper's colour and stamps (`paperplane_carbon` for a carbon copy); the plane in hand
//!   unfolds; a stamp stamps the paper inside, a pen refuses. A thrown plane may hit a human's
//!   uncovered eyes (2%, the syndicate plane's 100%).
//! - The photocopier holds blank paper (30, the prebuilt one starts full with a toner
//!   cartridge), a toner cartridge and the paper to copy. An empty hand lists its actions (tgui
//!   `Photocopier` as a list): copy `num_copies` (1-10) copies, each `PAPER_TONER_USE /
//!   toner_efficiency` of toner and one sheet, one every `time_to_print`; take the original or
//!   the cartridge out. A blank paper or a paper bin's sheets refill it. A photo is copied too
//!   (`PHOTO_TONER_USE`), without what is written on its back, and paperwork (10 sheets; not a
//!   photocopy of it).
//! - The fax machine takes a paper, paper plane or canvas; an empty hand lists the station's
//!   faxes to send it to (and the Central Command network), or takes it out. The receiving fax
//!   says who sent it and drops it 1.9 s later.
// shortcut: tier-1 stock parts (30 sheets, efficiency 2, 4 s per copy) and one blank paper
// kind; photos are copied in colour only (no greyscale mode); forms ([`super::blanks`]) are
// a list (category: name) instead of the window's tabs; no ass copies,
// payment, emag, toner colour or pixel shifting; folding never makes the syndicate plane
// (`TRAIT_PAPER_MASTER` comes from the uplink's origami kit); the fax has no wires, jams,
// history, emag network or multitool renaming, and a fax to Central Command reaches the
// CentCom fax machines without the admins' request panel (admin group).

use bevy::prelude::*;
use ss13_mapload::{DmAtom, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Overlay, TilePos};
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptKind, ask_world};

use super::paper::{PAPER, Paper, PaperBin, Writing};
use super::server::{PendingAsk, TimerJob, after, client_of, item_path, service_data, sound_at};
use crate::chem::{map_pos, name_of};
use crate::inventory::Inventory;
use crate::obj_damage::is_under;
use crate::storage::{Stored, StoredIn, in_reach, put_in_hands, put_inside, take_out};
use crate::tools::tell;

const CLIPBOARD: &str = "/obj/item/clipboard";
const FOLDER: &str = "/obj/item/folder";
pub const PAPERPLANE: &str = "/obj/item/paperplane";
const PAPERPLANE_SYNDICATE: &str = "/obj/item/paperplane/syndicate";
const CARBON_COPY: &str = "/obj/item/paper/carbon_copy";
const PEN: &str = "/obj/item/pen";
const CANVAS: &str = "/obj/item/canvas";
const PAPERSLIP: &str = "/obj/item/paper/paperslip";
const CARDBOARD: &str = "/obj/item/stack/sheet/cardboard";
/// `MAX_NAME_LEN`.
const MAX_NAME_LEN: u32 = 42;
pub const TONER: &str = "/obj/item/toner";
const COPIER: &str = "/obj/machinery/photocopier";
const FAX: &str = "/obj/machinery/fax";
const FAX_ADMIN: &str = "/obj/machinery/fax/admin";
const FAX_SYNDICATE: &str = "/obj/machinery/fax/admin/syndicate";
const FAX_AUTO_NAME: &str = "/obj/machinery/fax/auto_name";
/// `special_networks["nanotrasen"]`: `fax_id`, the default `GLOB.nt_fax_department`.
const CENTRAL_ID: &str = "central_command";
const CENTRAL_NAME: &str = "NT HR Department";
const SYNDICATE_NAME: &str = "Sabotage Department";
/// `MATTER_BIN_PAPER_CAPACITY` × tier 1, `1 + micro_laser tier`, `5 s - scanning tier`.
const PAPER_CAPACITY: u32 = 30;
const TONER_EFFICIENCY: f32 = 2.0;
const PRINT_SECS: f64 = 4.0;
/// `PAPER_TONER_USE`, `MAX_COPIES_AT_ONCE`.
const PAPER_TONER_USE: f32 = 0.125;
/// `PHOTO_TONER_USE` (`PHOTO_PAPER_USE` is one sheet).
const PHOTO_TONER_USE: f32 = 0.625;
/// `DOCUMENT_PAPER_USE`, `PAPERWORK_PAPER_USE`.
const DOCUMENT_PAPER_USE: u32 = 20;
const PAPERWORK_PAPER_USE: u32 = 10;
const MAX_COPIES: u32 = 10;
/// `/obj/machinery/fax/receive`: `addtimer(vend_item, 1.9 SECONDS)`.
const FAX_VEND_SECS: f64 = 1.9;
const PRINTER_SOUND: &str = "sound/machines/printer.ogg";
const FAX_SEND_SOUND: &str = "sound/machines/high_tech_confirm.ogg";
const EJECT_SOUND: &str = "sound/machines/eject.ogg";

/// `/obj/item/clipboard`: its pen and top paper (both inside it, with the other papers).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Clipboard {
    pub pen: Option<Entity>,
    pub top: Option<Entity>,
}

/// `/obj/item/folder`: holds papers, photos, secret documents and paperwork.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Folder;

/// `/datum/component/rename` of a folder: the name it had before (`rename_reset`).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Renamed {
    pub original: String,
}

/// A premade folder's `Initialize` content, made after map load (see [`StartingToner`]).
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct FolderContent(&'static str);

/// `folders_premade.dm`: the folders made with something inside.
const FOLDER_CONTENTS: [(&str, &str); 5] = [
    (
        "/obj/item/folder/documents",
        "/obj/item/documents/nanotrasen",
    ),
    (
        "/obj/item/folder/syndicate/red",
        "/obj/item/documents/syndicate/red",
    ),
    (
        "/obj/item/folder/syndicate/blue",
        "/obj/item/documents/syndicate/blue",
    ),
    (
        "/obj/item/folder/syndicate/mining",
        "/obj/item/documents/syndicate/mining",
    ),
    (
        "/obj/item/folder/ancient_paperwork",
        "/obj/item/paperwork/ancient",
    ),
];

/// Puts each premade folder's content in.
pub(super) fn fill_premade_folders(world: &mut World) {
    let mut folders = world.query::<(Entity, &FolderContent)>();
    let folders: Vec<(Entity, &'static str)> = folders.iter(world).map(|(e, c)| (e, c.0)).collect();
    for (folder, content) in folders {
        world.entity_mut(folder).remove::<FolderContent>();
        let Some(item) = crate::construction::spawn_detached(world, content) else {
            continue;
        };
        put_inside(world, item, folder);
        refresh_folder(world, folder);
    }
}

/// `/obj/item/paperplane`: the paper inside it is `internal_paper`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PaperPlane;

/// `/obj/item/toner` `charges`, `max_charges`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Toner {
    pub charges: f32,
    pub max: f32,
}

/// `/obj/machinery/photocopier`: the blank sheets, the cartridge and the original inside it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Photocopier {
    pub paper: u32,
    pub toner: Option<Entity>,
    pub object: Option<Entity>,
    /// `num_copies`.
    pub copies: u32,
    /// `copies_left`: busy while above zero.
    pub queue: u32,
    /// The form being printed instead of copies (`make_blank_print`): its index in
    /// [`super::blanks::PaperBlanks`] and the user whose keys fill it.
    pub blank: Option<(u16, Entity)>,
}

/// A prebuilt photocopier's `starting_toner`, made after map load: map objects initialize
/// while the map loader holds `Prototypes`, and a spawn then would find no prototype (and
/// cache that).
#[derive(Component, Clone, Copy, Debug, Default)]
pub(super) struct StartingToner;

/// Gives each prebuilt photocopier its cartridge.
pub(super) fn load_starting_toner(world: &mut World) {
    let mut copiers = world.query_filtered::<Entity, With<StartingToner>>();
    let copiers: Vec<Entity> = copiers.iter(world).collect();
    for copier in copiers {
        world.entity_mut(copier).remove::<StartingToner>();
        let Some(cartridge) = crate::construction::spawn_detached(world, TONER) else {
            continue;
        };
        put_inside(world, cartridge, copier);
        set_copier(world, copier, |c| c.toner = Some(cartridge));
    }
}

/// `/obj/machinery/fax`: `fax_id`, the loaded item, `visible_to_network`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Fax {
    pub id: String,
    pub loaded: Option<Entity>,
    pub visible: bool,
}

/// A list question of these machines and holders; the entries as they were asked.
#[derive(Clone, Debug)]
pub enum OfficeAsk {
    Holder {
        holder: Entity,
        acts: Vec<HolderAct>,
    },
    Copier {
        copier: Entity,
        acts: Vec<CopierAct>,
    },
    Copies {
        copier: Entity,
    },
    /// The forms the user may print, by index into `PaperBlanks`.
    Blank {
        copier: Entity,
        blanks: Vec<u16>,
    },
    Fax {
        fax: Entity,
        acts: Vec<FaxAct>,
    },
    /// `tool_renaming`: "Rename" (item 0) or "Reset" (item 1) of a folder.
    RenameWhat {
        folder: Entity,
        pen: Entity,
    },
    /// The folder's new name.
    RenameText {
        folder: Entity,
        pen: Entity,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HolderAct {
    Read(Entity),
    /// A folder's photo (tgui `Folder`'s examine).
    View(Entity),
    Write(Entity),
    Take(Entity),
    Top(Entity),
    RemovePen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CopierAct {
    Copy,
    /// `print_blank`: the form list.
    PrintBlank,
    SetCopies,
    RemoveObject,
    RemoveToner,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FaxAct {
    Send(Entity),
    SendCentral,
    Remove,
}

pub(super) fn add_parts(world: &mut World, e: Entity, path: &str) {
    if is_under(path, CLIPBOARD) {
        world.entity_mut(e).insert(Clipboard::default());
    } else if is_under(path, FOLDER) {
        world.entity_mut(e).insert(Folder);
        if let Some(&(_, content)) = FOLDER_CONTENTS.iter().find(|(f, _)| is_under(path, f)) {
            world.entity_mut(e).insert(FolderContent(content));
        }
    } else if is_under(path, PAPERPLANE) {
        world.entity_mut(e).insert(PaperPlane);
    } else if is_under(path, TONER) {
        let charges = match path {
            "/obj/item/toner/large" => 25.0,
            "/obj/item/toner/extreme" => 200.0,
            "/obj/item/toner/infinite" => f32::INFINITY,
            _ => 5.0,
        };
        world.entity_mut(e).insert(Toner {
            charges,
            max: charges,
        });
    }
}

pub(super) fn add_obj_parts(world: &mut World, e: Entity, path: &str) {
    if is_under(path, COPIER) {
        // `/prebuilt`: `starting_toner`, `starting_paper = 30`.
        let prebuilt = path.ends_with("/prebuilt");
        world.entity_mut(e).insert(Photocopier {
            paper: if prebuilt { PAPER_CAPACITY } else { 0 },
            toner: None,
            object: None,
            copies: 1,
            queue: 0,
            blank: None,
        });
        if prebuilt {
            world.entity_mut(e).insert(StartingToner);
        }
    } else if is_under(path, FAX) {
        world.entity_mut(e).insert(Fax {
            id: if is_under(path, FAX_SYNDICATE) {
                "syndicate".to_owned()
            } else if is_under(path, FAX_ADMIN) {
                CENTRAL_ID.to_owned()
            } else {
                e.index().to_string()
            },
            loaded: None,
            visible: !is_under(path, FAX_ADMIN),
        });
    }
}

/// A clipboard or a folder: its papers are read and written in place.
pub(super) fn is_paper_holder(world: &World, e: Entity) -> bool {
    world.get::<Clipboard>(e).is_some() || world.get::<Folder>(e).is_some()
}

fn papers_in(world: &World, holder: Entity) -> Vec<Entity> {
    world
        .get::<Stored>(holder)
        .map(|s| {
            s.items()
                .iter()
                .copied()
                .filter(|&p| world.get::<Paper>(p).is_some())
                .collect()
        })
        .unwrap_or_default()
}

/// Everything inside `holder`, in order.
fn contents_of(world: &World, holder: Entity) -> Vec<Entity> {
    world
        .get::<Stored>(holder)
        .map(|s| s.items().to_vec())
        .unwrap_or_default()
}

/// `folder_insertables`: papers, photos, secret documents, paperwork.
fn folder_insertable(world: &World, item: Entity) -> bool {
    world.get::<Paper>(item).is_some()
        || world.get::<super::photo::Photo>(item).is_some()
        || crate::misc_items::documents::is_documents(world, item)
        || world.get::<super::Paperwork>(item).is_some()
}

fn inside(world: &World, item: Entity, container: Entity) -> bool {
    world
        .get::<StoredIn>(item)
        .is_some_and(|s| s.0 == container)
}

/// Held by `mob` or next to it.
fn at_hand(world: &World, mob: Entity, e: Entity) -> bool {
    world.get::<Inventory>(mob).is_some_and(|i| i.holds(e)) || in_reach(world, mob, e)
}

fn powered(world: &World, machine: Entity) -> bool {
    world.get::<crate::power::Unpowered>(machine).is_none()
}

fn to_hands(world: &mut World, mob: Entity, item: Entity) {
    if let Some(inventory) = world.get::<Inventory>(mob).cloned() {
        put_in_hands(world, mob, &inventory, item);
    } else if let Some(pos) = map_pos(world, mob) {
        take_out(world, item, pos);
    }
}

fn icon_of(world: &World, e: Entity) -> String {
    world
        .get::<DmAtom>(e)
        .map(|a| a.icon.clone())
        .unwrap_or_default()
}

fn set_overlays(world: &mut World, e: Entity, wanted: Vec<Overlay>) {
    if let Some(mut look) = world.get_mut::<Appearance>(e)
        && look.overlays != wanted
    {
        look.overlays = wanted;
    }
}

/// `clipboard/Exited` + `update_overlays`: the top paper (the newest one left when it went),
/// `clipboard_pen`, `clipboard_over`.
fn refresh_clipboard(world: &mut World, board: Entity) {
    let Some(mut state) = world.get::<Clipboard>(board).copied() else {
        return;
    };
    let papers = papers_in(world, board);
    if state.top.is_none_or(|t| !papers.contains(&t)) {
        state.top = papers.last().copied();
    }
    if state.pen.is_some_and(|p| !inside(world, p, board)) {
        state.pen = None;
    }
    world.entity_mut(board).insert(state);
    let icon = icon_of(world, board);
    let mut wanted = Vec::new();
    if let Some(look) = state.top.and_then(|t| world.get::<Appearance>(t)) {
        wanted.push(Overlay::new(look.icon_state));
    }
    let index = world.get_resource::<IconIndex>();
    let states = [state.pen.map(|_| "clipboard_pen"), Some("clipboard_over")];
    wanted.extend(
        states
            .into_iter()
            .flatten()
            .filter_map(|s| index.and_then(|i| i.get(&icon, s)))
            .map(Overlay::new),
    );
    set_overlays(world, board, wanted);
}

/// `folder/update_overlays`: `folder_paper` while it holds anything (a biscuit card's own
/// overlay, none while sealed).
pub(super) fn refresh_folder(world: &mut World, folder: Entity) {
    let full = world
        .get::<Stored>(folder)
        .is_some_and(|s| !s.items().is_empty());
    let icon = icon_of(world, folder);
    let state = super::stationery::folder_overlay(world, folder);
    let wanted: Vec<Overlay> = world
        .get_resource::<IconIndex>()
        .zip(state)
        .and_then(|(i, state)| i.get(&icon, state))
        .filter(|_| full)
        .map(Overlay::new)
        .into_iter()
        .collect();
    set_overlays(world, folder, wanted);
}

fn refresh_holder(world: &mut World, holder: Entity) {
    if world.get::<Clipboard>(holder).is_some() {
        refresh_clipboard(world, holder);
    } else {
        refresh_folder(world, holder);
    }
}

/// `clipboard/item_interaction` with a paper, `folder/interact_with_insertables`.
fn insert_paper(world: &mut World, client: Entity, paper: Entity, holder: Entity) {
    put_inside(world, paper, holder);
    let clipped = match world.get_mut::<Clipboard>(holder) {
        Some(mut board) => {
            board.top = Some(paper);
            true
        }
        None => false,
    };
    if clipped {
        let (what, onto) = (name_of(world, paper), name_of(world, holder));
        tell(
            world,
            client,
            Span::Notice,
            format!("You clip {what} onto {onto}."),
        );
    } else if let Some(item) = world.get::<ss13_mapload::DmItem>(paper).cloned()
        && !item.pickup_sound.is_empty()
        && let Some(pos) = map_pos(world, holder)
    {
        // `interact_with_insertables`: the item's `pickup_sound`.
        let sound = crate::sound::PlaySound::new(pos, item.pickup_sound, 15.0, item.sound_vary)
            .ignore_walls(false);
        crate::sound::playsound(world, sound);
    }
    refresh_holder(world, holder);
}

/// tg `click_alt` of a paper -> `make_plane`. True when `paper` is a paper the mob holds or is
/// next to.
pub(super) fn fold_plane(world: &mut World, _client: Entity, mob: Entity, paper: Entity) -> bool {
    if world.get::<Paper>(paper).is_none() {
        return false;
    }
    let held = world.get::<Inventory>(mob).is_some_and(|i| i.holds(paper));
    let pos = if held {
        map_pos(world, mob)
    } else {
        world.get::<TilePos>(paper).copied()
    };
    let Some(pos) = pos else {
        return false;
    };
    let Some(plane) = crate::construction::spawn_obj(world, PAPERPLANE, pos) else {
        return true;
    };
    put_inside(world, paper, plane);
    world.entity_mut(plane).insert(PaperPlane);
    // `paperplane/Initialize(paper_made_of)`: the paper's colour, a scattered offset.
    let color = world.get::<Appearance>(paper).and_then(|a| a.color);
    let offset = {
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        [rng.range(0, 18) as i16 - 9, rng.range(0, 16) as i16 - 8]
    };
    if let Some(mut look) = world.get_mut::<Appearance>(plane) {
        look.color = color;
        look.pixel_offset = offset;
    }
    refresh_plane(world, plane);
    if held || in_reach(world, mob, plane) {
        to_hands(world, mob, plane);
    }
    crate::balloon::balloon_alert(world, mob, plane, "folded into a plane");
    true
}

/// `paperplane/Initialize` and `update_overlays`: `paperplane_carbon` for a carbon copy, a
/// `paperplane_<stamp>` per stamp of the paper's `stamp_cache`.
pub(super) fn refresh_plane(world: &mut World, plane: Entity) {
    let Some(paper) = papers_in(world, plane).first().copied() else {
        return;
    };
    let icon = icon_of(world, plane);
    let carbon = is_under(&item_path(world, paper), CARBON_COPY);
    let base = world
        .get::<DmAtom>(plane)
        .map(|a| a.icon_state.clone())
        .unwrap_or_default();
    let state = if carbon {
        format!("{base}_carbon")
    } else {
        base.clone()
    };
    super::server::set_icon_state(world, plane, &icon, &state);
    let stamps = world
        .get::<Paper>(paper)
        .map(|p| p.stamp_cache.clone())
        .unwrap_or_default();
    let wanted: Vec<Overlay> = world
        .get_resource::<IconIndex>()
        .map(|index| {
            stamps
                .iter()
                .filter_map(|stamp| index.get(&icon, &format!("{base}_{stamp}")))
                .map(Overlay::new)
                .collect()
        })
        .unwrap_or_default();
    set_overlays(world, plane, wanted);
}

/// `paperplane/throw_impact` on a human it was not caught by: `hit_probability` percent (2, the
/// syndicate plane's 100) to hit uncovered eyes: blur, eye damage, 4 s paralysis, a scream.
pub fn plane_hit(world: &mut World, plane: Entity, mob: Entity) {
    if world.get::<PaperPlane>(plane).is_none()
        || world.get::<crate::human::HumanLook>(mob).is_none()
    {
        return;
    }
    let chance = if is_under(&item_path(world, plane), PAPERPLANE_SYNDICATE) {
        100.0
    } else {
        2.0
    };
    if !world
        .resource_mut::<crate::combat::CombatRng>()
        .chance(chance)
    {
        return;
    }
    if crate::clothing::cover::eyes_covered(world, mob).is_some() {
        return;
    }
    use crate::medical::organs::{self, Slot};
    let eyes = organs::organ(world, mob, Slot::Eyes);
    let (what, who) = (name_of(world, plane), name_of(world, mob));
    if let Some(at) = map_pos(world, mob) {
        let socket = if eyes.is_some() { "" } else { " socket" };
        let lines = crate::pull::visible_message(
            world,
            at,
            ss13_shared::chat::ChatChannel::Combat,
            (
                Span::Danger,
                format!("The {what} hits {who} in the eye{socket}!"),
            ),
            &[],
        );
        for line in lines {
            world.write_message(line);
        }
    }
    crate::vision::adjust_eye_blur(world, mob, 12.0);
    if eyes.is_some() {
        let damage = world.resource_mut::<crate::combat::CombatRng>().range(6, 8) as f32;
        organs::adjust_organ_loss(world, mob, Slot::Eyes, damage);
    }
    crate::status_effects::apply(world, mob, crate::status_effects::Incap::Paralyze, 4.0);
    crate::speech::run_emote(world, mob, "scream");
}

/// `paperplane/attack_self`: the paper back into the hands, the plane gone.
fn unfold(world: &mut World, client: Entity, mob: Entity, plane: Entity) {
    let Some(pos) = map_pos(world, plane) else {
        return;
    };
    let paper = papers_in(world, plane).first().copied();
    let paper = match paper {
        Some(p) => {
            take_out(world, p, pos);
            Some(p)
        }
        // A mapped plane makes its paper (`internal_paper = new(src)`).
        None => crate::construction::spawn_obj(world, PAPER, pos),
    };
    world.despawn(plane);
    if let Some(paper) = paper {
        to_hands(world, mob, paper);
    }
    tell(world, client, Span::Notice, "unfolded");
}

/// `attack_self` of clipboards, folders and planes.
pub(super) fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if world.get::<PaperPlane>(item).is_some() {
        unfold(world, client, mob, item);
        return true;
    }
    if !is_paper_holder(world, item) {
        return false;
    }
    crate::forensics::server::add_fingerprint(world, item, mob, false);
    holder_menu(world, client, mob, item);
    true
}

/// tgui `Clipboard` / `Folder` as a list: per paper (the top one first) read, write with the
/// clipboard's pen, take out, move to the top; take the pen out.
fn holder_menu(world: &mut World, client: Entity, mob: Entity, holder: Entity) {
    let board = world.get::<Clipboard>(holder).copied();
    let mut papers = if board.is_some() {
        papers_in(world, holder)
    } else {
        contents_of(world, holder)
    };
    papers.reverse();
    if let Some(top) = board.and_then(|b| b.top)
        && let Some(i) = papers.iter().position(|&p| p == top)
    {
        papers.remove(i);
        papers.insert(0, top);
    }
    let pen = board.and_then(|b| b.pen);
    let mut acts = Vec::new();
    for (i, &paper) in papers.iter().enumerate() {
        if world.get::<Paper>(paper).is_some() {
            acts.push(HolderAct::Read(paper));
        } else if world.get::<super::photo::Photo>(paper).is_some() {
            acts.push(HolderAct::View(paper));
        }
        if pen.is_some() {
            acts.push(HolderAct::Write(paper));
        }
        acts.push(HolderAct::Take(paper));
        if board.is_some() && i > 0 {
            acts.push(HolderAct::Top(paper));
        }
    }
    if pen.is_some() {
        acts.push(HolderAct::RemovePen);
    }
    let name = name_of(world, holder);
    if acts.is_empty() {
        tell(world, client, Span::Notice, format!("{name} is empty."));
        return;
    }
    let items = acts
        .iter()
        .map(|act| match *act {
            HolderAct::Read(p) => format!("Read: {}", name_of(world, p)),
            HolderAct::View(p) => format!("Examine: {}", name_of(world, p)),
            HolderAct::Write(p) => format!("Write on: {}", name_of(world, p)),
            HolderAct::Take(p) => format!("Take out: {}", name_of(world, p)),
            HolderAct::Top(p) => format!("Move to the top: {}", name_of(world, p)),
            HolderAct::RemovePen => {
                format!(
                    "Take out: {}",
                    pen.map(|p| name_of(world, p)).unwrap_or_default()
                )
            }
        })
        .collect();
    ask_list(
        world,
        client,
        mob,
        &name,
        items,
        OfficeAsk::Holder { holder, acts },
    );
}

fn ask_list(
    world: &mut World,
    client: Entity,
    mob: Entity,
    title: &str,
    items: Vec<String>,
    ask: OfficeAsk,
) {
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            title,
            "",
            PromptKind::List {
                items,
                default: None,
            },
        ),
    );
    world.entity_mut(prompt).insert(PendingAsk::Office(ask));
}

/// tg `ui_act` of the holders and machines, checked again: the actor next to them (or holding
/// them), the things still inside, the machine powered and not busy.
pub(super) fn answer(world: &mut World, actor: Entity, ask: OfficeAsk, answer: PromptAnswer) {
    let Some(client) = client_of(world, actor) else {
        return;
    };
    // `IS_UNCONSCIOUS_OR_CRIT(usr) || HAS_TRAIT(usr, TRAIT_HANDS_BLOCKED)`.
    if crate::status_effects::incapacitation(world, actor).hands_blocked {
        return;
    }
    match (ask, answer) {
        (OfficeAsk::Holder { holder, acts }, PromptAnswer::Item(i)) => {
            if let Some(&act) = acts.get(i)
                && at_hand(world, actor, holder)
            {
                holder_act(world, client, actor, holder, act);
            }
        }
        (OfficeAsk::Copier { copier, acts }, PromptAnswer::Item(i)) => {
            if let Some(&act) = acts.get(i)
                && in_reach(world, actor, copier)
                && powered(world, copier)
            {
                copier_act(world, client, actor, copier, act);
            }
        }
        (OfficeAsk::Blank { copier, blanks }, PromptAnswer::Item(i)) => {
            if let Some(&blank) = blanks.get(i)
                && in_reach(world, actor, copier)
                && powered(world, copier)
            {
                print_blank(world, client, actor, copier, blank);
            }
        }
        (OfficeAsk::Copies { copier }, PromptAnswer::Number(n)) => {
            if in_reach(world, actor, copier)
                && let Some(mut state) = world.get_mut::<Photocopier>(copier)
            {
                state.copies = (n.round().max(1.0) as u32).min(MAX_COPIES);
            }
        }
        (OfficeAsk::RenameWhat { folder, pen }, PromptAnswer::Item(i)) => {
            if at_hand(world, actor, folder) && super::paper::pen_at_hand(world, actor, pen) {
                rename_what(world, client, actor, folder, pen, i);
            }
        }
        (OfficeAsk::RenameText { folder, pen }, PromptAnswer::Text(text)) => {
            if at_hand(world, actor, folder) && super::paper::pen_at_hand(world, actor, pen) {
                rename_folder(world, client, folder, &text);
            }
        }
        (OfficeAsk::Fax { fax, acts }, PromptAnswer::Item(i)) => {
            if let Some(&act) = acts.get(i)
                && in_reach(world, actor, fax)
                && powered(world, fax)
            {
                fax_act(world, client, actor, fax, act);
            }
        }
        _ => {}
    }
}

fn holder_act(world: &mut World, client: Entity, actor: Entity, holder: Entity, act: HolderAct) {
    let holder_name = name_of(world, holder);
    match act {
        HolderAct::Read(paper) if inside(world, paper, holder) => {
            super::paper::read(world, client, actor, paper);
        }
        HolderAct::View(photo) if inside(world, photo, holder) => {
            super::photo::show(world, client, actor, photo);
        }
        HolderAct::Write(paper) if inside(world, paper, holder) => {
            let Some(pen) = world.get::<Clipboard>(holder).and_then(|b| b.pen) else {
                return;
            };
            if super::paper::can_write(world, client, actor, pen) {
                super::paper::start_writing(world, client, actor, paper, pen);
            }
        }
        HolderAct::Take(paper) if inside(world, paper, holder) => {
            to_hands(world, actor, paper);
            let what = name_of(world, paper);
            tell(
                world,
                client,
                Span::Notice,
                format!("You remove {what} from {holder_name}."),
            );
            refresh_holder(world, holder);
        }
        HolderAct::Top(paper) if inside(world, paper, holder) => {
            if let Some(mut board) = world.get_mut::<Clipboard>(holder) {
                board.top = Some(paper);
            }
            let what = name_of(world, paper);
            tell(
                world,
                client,
                Span::Notice,
                format!("You move {what} to the top."),
            );
            refresh_clipboard(world, holder);
        }
        HolderAct::RemovePen => {
            let Some(pen) = world
                .get::<Clipboard>(holder)
                .and_then(|b| b.pen)
                .filter(|&p| inside(world, p, holder))
            else {
                return;
            };
            to_hands(world, actor, pen);
            let what = name_of(world, pen);
            tell(
                world,
                client,
                Span::Notice,
                format!("You remove {what} from {holder_name}."),
            );
            refresh_clipboard(world, holder);
        }
        _ => {}
    }
}

/// `item_interaction` of clipboards, folders, planes, the photocopier and the fax, also a
/// clipboard or folder clicked on a paper (`paper/item_interaction`). True when it was theirs.
pub(super) fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    let held_paper = world.get::<Paper>(held).is_some();
    if world.get::<Clipboard>(held).is_some() && world.get::<Paper>(target).is_some() {
        insert_paper(world, client, target, held);
        return true;
    }
    // `folder/interact_with_atom`: an insertable picked up into the held folder.
    if world.get::<Folder>(held).is_some() && folder_insertable(world, target) {
        insert_paper(world, client, target, held);
        return true;
    }
    if let Some(board) = world.get::<Clipboard>(target).copied() {
        if held_paper {
            insert_paper(world, client, held, target);
            return true;
        }
        if board.pen.is_none() && is_under(&item_path(world, held), PEN) {
            put_inside(world, held, target);
            if let Some(mut state) = world.get_mut::<Clipboard>(target) {
                state.pen = Some(held);
            }
            let (what, into) = (name_of(world, held), name_of(world, target));
            tell(
                world,
                client,
                Span::Notice,
                format!("You slot {what} into {into}."),
            );
            refresh_clipboard(world, target);
            return true;
        }
        let Some(top) = board.top.filter(|&t| inside(world, t, target)) else {
            return false;
        };
        super::paper::item_interaction(world, client, mob, held, top);
        refresh_clipboard(world, target);
        return true;
    }
    if world.get::<Folder>(target).is_some() {
        if folder_insertable(world, held) {
            insert_paper(world, client, held, target);
            return true;
        }
        let behaviour = world
            .get::<ss13_mapload::DmTool>(held)
            .map(|t| t.behaviour.clone())
            .unwrap_or_default();
        if behaviour == "knife" || behaviour == "cutters" {
            cut_apart(world, mob, target);
            return true;
        }
        // The pen's `tool_renaming` (`UNIQUE_RENAME | RENAME_NO_DESC`).
        if matches!(super::paper::writing(world, held), Some(Writing::Pen(_))) {
            if super::paper::can_write(world, client, mob, held) {
                ask_list(
                    world,
                    client,
                    mob,
                    "Customization",
                    vec!["Rename".to_owned(), "Reset".to_owned()],
                    OfficeAsk::RenameWhat {
                        folder: target,
                        pen: held,
                    },
                );
            }
            return true;
        }
    }
    if world.get::<PaperPlane>(target).is_some() {
        return match super::paper::writing(world, held) {
            Some(Writing::Pen(_)) => {
                let what = name_of(world, target);
                tell(
                    world,
                    client,
                    Span::Warning,
                    format!("You should unfold {what} before changing it!"),
                );
                true
            }
            Some(Writing::Stamp { state, icon }) => {
                if let Some(paper) = papers_in(world, target).first().copied() {
                    super::paper::stamp(world, client, mob, held, paper, &state, &icon);
                }
                refresh_plane(world, target);
                crate::forensics::server::add_fingerprint(world, target, mob, false);
                true
            }
            None => false,
        };
    }
    if world.get::<Photocopier>(target).is_some() {
        return copier_insert(world, client, mob, held, target);
    }
    if world.get::<Fax>(target).is_some() {
        return fax_insert(world, client, mob, held, target);
    }
    false
}

/// `folder/Destroy`: what is `INDESTRUCTIBLE` inside goes to its drop location first.
pub(super) fn folder_destroyed(world: &mut World, folder: Entity) {
    if world.get::<Folder>(folder).is_none() {
        return;
    }
    let Some(at) = map_pos(world, folder) else {
        return;
    };
    for item in contents_of(world, folder) {
        let indestructible = world
            .get::<ss13_mapload::DmItem>(item)
            .is_some_and(|i| i.resistance_flags & crate::obj_damage::INDESTRUCTIBLE != 0);
        if indestructible {
            take_out(world, item, at);
        }
    }
}

/// `folder/sharp_thing_act`: an empty folder cut into cardboard, into the hands.
fn cut_apart(world: &mut World, mob: Entity, folder: Entity) {
    let name = name_of(world, folder);
    if world
        .get::<Stored>(folder)
        .is_some_and(|s| !s.items().is_empty())
    {
        crate::balloon::balloon_alert(world, mob, folder, &format!("empty {name} first!"));
        return;
    }
    crate::balloon::balloon_alert(world, mob, folder, "cut apart");
    let Some(pos) = map_pos(world, folder) else {
        return;
    };
    world.despawn(folder);
    if let Some(sheet) = crate::construction::spawn_stack(world, CARDBOARD, pos, 1) {
        to_hands(world, mob, sheet);
    }
}

/// `tool_renaming/async_rename`'s choice.
fn rename_what(
    world: &mut World,
    client: Entity,
    actor: Entity,
    folder: Entity,
    pen: Entity,
    choice: usize,
) {
    if choice == 0 {
        let name = name_of(world, folder);
        let prompt = ask_world(
            world,
            Ask::new(
                client,
                actor,
                "Object Name",
                format!("What do you want to name {name}?"),
                PromptKind::Text {
                    default: name,
                    max_length: MAX_NAME_LEN,
                    multiline: false,
                },
            ),
        );
        world
            .entity_mut(prompt)
            .insert(PendingAsk::Office(OfficeAsk::RenameText { folder, pen }));
        return;
    }
    // "Reset": `qdel(rename)` -> `rename_reset`.
    if let Some(renamed) = world.get::<Renamed>(folder).cloned() {
        world.entity_mut(folder).remove::<Renamed>();
        super::server::set_name(world, folder, &renamed.original);
    }
    let name = name_of(world, folder);
    tell(
        world,
        client,
        Span::Notice,
        format!("You have successfully reset {name}'s name."),
    );
}

/// `AddComponent(/datum/component/rename, nameformat(input))`: `folder - 'input'`, with the
/// pen's scratch.
fn rename_folder(world: &mut World, client: Entity, folder: Entity, text: &str) {
    let old = name_of(world, folder);
    let text = text.trim();
    if text.is_empty() || text == old {
        tell(
            world,
            client,
            Span::Notice,
            format!("You changed {old} to... well... {old}."),
        );
        return;
    }
    if world.get::<Renamed>(folder).is_none() {
        world.entity_mut(folder).insert(Renamed {
            original: old.clone(),
        });
    }
    let text: String = text.chars().take(MAX_NAME_LEN as usize).collect();
    super::server::set_name(world, folder, &format!("folder - '{text}'"));
    if let Some(pos) = map_pos(world, folder) {
        let sound = crate::sound::PlaySound::new(pos, "writing_pen", 50.0, true)
            .extrarange(crate::sound::SHORT_RANGE_SOUND_EXTRARANGE)
            .falloff_exponent(crate::sound::SOUND_FALLOFF_EXPONENT + 3.0)
            .ignore_walls(false);
        crate::sound::playsound(world, sound);
    }
    let name = name_of(world, folder);
    tell(
        world,
        client,
        Span::Notice,
        format!("You have successfully renamed the {old} to {name}."),
    );
}

/// `folder/attack_hand` with a right click: the first thing inside into the hand (a sealed
/// biscuit refuses). True when `target` is a folder holding something.
pub(super) fn folder_right_click(
    world: &mut World,
    client: Entity,
    mob: Entity,
    target: Entity,
) -> bool {
    if world.get::<Folder>(target).is_none() {
        return false;
    }
    let Some(first) = contents_of(world, target).first().copied() else {
        return false;
    };
    if world
        .get::<super::Biscuit>(target)
        .is_some_and(|b| !b.cracked)
    {
        crate::balloon::balloon_alert(world, mob, target, "open first!");
        return true;
    }
    to_hands(world, mob, first);
    let (what, from) = (name_of(world, first), name_of(world, target));
    tell(
        world,
        client,
        Span::Notice,
        format!("You remove {what} from {from}."),
    );
    refresh_folder(world, target);
    true
}

/// `folder/examine`: how to take the first thing out (not from a sealed biscuit).
pub(super) fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    if world.get::<Folder>(target).is_none()
        || world
            .get::<super::Biscuit>(target)
            .is_some_and(|b| !b.cracked)
    {
        return;
    }
    if let Some(&first) = contents_of(world, target).first() {
        let name = name_of(world, first);
        lines.push((Span::Notice, format!("Right-click to remove {name}.")));
    }
}

/// `attack_hand` -> `ui_interact` of the photocopier and the fax.
pub(super) fn interact(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    if world.get::<Photocopier>(target).is_some() {
        if powered(world, target) {
            copier_menu(world, client, mob, target);
        }
        return true;
    }
    if world.get::<Fax>(target).is_some() {
        if powered(world, target) {
            fax_menu(world, client, mob, target);
        }
        return true;
    }
    false
}

/// `photocopier/item_interaction`.
fn copier_insert(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    copier: Entity,
) -> bool {
    let Some(state) = world.get::<Photocopier>(copier).copied() else {
        return false;
    };
    if world.get::<Toner>(held).is_some() {
        if state.toner.is_some() {
            tell(world, client, Span::Warning, "another cartridge inside!");
            return true;
        }
        put_inside(world, held, copier);
        set_copier(world, copier, |c| c.toner = Some(held));
        tell(world, client, Span::Notice, "cartridge inserted");
        return true;
    }
    if world.get::<PaperPlane>(held).is_some() {
        tell(world, client, Span::Warning, "flatten paper first!");
        return true;
    }
    // No infinite paper chain: the original paperwork makes the copies.
    if world
        .get::<super::Paperwork>(held)
        .is_some_and(|w| w.photocopy)
    {
        tell(world, client, Span::Warning, "too blurry!");
        let what = name_of(world, held);
        tell(
            world,
            client,
            Span::Warning,
            format!("The {what} is far too messy to produce a good copy!"),
        );
        return true;
    }
    if is_under(&item_path(world, held), PAPERSLIP) {
        tell(world, client, Span::Warning, "too small!");
        return true;
    }
    if let Some(bin) = world.get::<PaperBin>(held).cloned() {
        copier_take_bin(world, client, copier, held, bin);
        return true;
    }
    // `/obj/item/documents` is in `allowed_copy_types` too (`crate::misc_items::documents`).
    let blank = match world.get::<Paper>(held) {
        Some(paper) => paper.is_empty(),
        None if crate::misc_items::documents::is_documents(world, held) => false,
        None if super::photo::copyable(world, held) => false,
        None if world.get::<super::Paperwork>(held).is_some() => false,
        None => return false,
    };
    if blank {
        if state.paper >= PAPER_CAPACITY {
            tell(world, client, Span::Warning, "cannot hold more paper!");
            return true;
        }
        world.despawn(held);
        set_copier(world, copier, |c| c.paper += 1);
        tell(world, client, Span::Notice, "paper inserted");
        return true;
    }
    // `insert_copy_object`.
    if state.object.is_some_and(|o| inside(world, o, copier)) {
        tell(world, client, Span::Warning, "scanner tray occupied!");
        return true;
    }
    put_inside(world, held, copier);
    set_copier(world, copier, |c| c.object = Some(held));
    crate::forensics::server::add_fingerprint(world, copier, mob, false);
    tell(world, client, Span::Notice, "copy object inserted");
    true
}

/// A paper bin's blank sheets into the copier, up to its capacity.
fn copier_take_bin(
    world: &mut World,
    client: Entity,
    copier: Entity,
    bin: Entity,
    state: PaperBin,
) {
    if state.total == 0 {
        tell(world, client, Span::Warning, "paper bin empty!");
        return;
    }
    let room =
        PAPER_CAPACITY.saturating_sub(world.get::<Photocopier>(copier).map_or(0, |c| c.paper));
    let mut taken = 0;
    let mut stack = Vec::new();
    for paper in state.stack.iter().copied() {
        let blank = world.get::<Paper>(paper).is_none_or(Paper::is_empty);
        if blank && taken < room {
            world.despawn(paper);
            taken += 1;
        } else {
            stack.push(paper);
        }
    }
    // The sheets never taken out are blank.
    let fresh = state.total.saturating_sub(state.stack.len() as u32);
    let more = fresh.min(room - taken);
    taken += more;
    if taken == 0 {
        tell(world, client, Span::Warning, "cannot hold more paper!");
        return;
    }
    if let Some(mut bin_state) = world.get_mut::<PaperBin>(bin) {
        bin_state.total -= taken;
        bin_state.stack = stack;
    }
    super::paper::refresh_bin_look(world, bin);
    set_copier(world, copier, |c| c.paper += taken);
    tell(
        world,
        client,
        Span::Notice,
        format!("{taken} paper inserted"),
    );
}

fn set_copier(world: &mut World, copier: Entity, change: impl FnOnce(&mut Photocopier)) {
    if let Some(mut state) = world.get_mut::<Photocopier>(copier) {
        change(&mut state);
    }
}

fn copier_menu(world: &mut World, client: Entity, mob: Entity, copier: Entity) {
    let Some(state) = world.get::<Photocopier>(copier).copied() else {
        return;
    };
    let toner =
        state
            .toner
            .and_then(|t| world.get::<Toner>(t))
            .map_or("no cartridge".to_owned(), |t| {
                if t.charges.is_finite() {
                    format!("toner {:.0}%", t.charges / t.max * 100.0)
                } else {
                    "toner 100%".to_owned()
                }
            });
    let name = name_of(world, copier);
    tell(
        world,
        client,
        Span::Notice,
        format!(
            "{name}: {} sheets, {toner}{}.",
            state.paper,
            if state.queue > 0 {
                format!(", {} copies left", state.queue)
            } else {
                String::new()
            }
        ),
    );
    let mut acts = Vec::new();
    if state.object.is_some() {
        acts.push(CopierAct::Copy);
    }
    if world
        .get_resource::<super::blanks::PaperBlanks>()
        .is_some_and(|b| !b.0.is_empty())
    {
        acts.push(CopierAct::PrintBlank);
    }
    acts.push(CopierAct::SetCopies);
    if state.object.is_some() {
        acts.push(CopierAct::RemoveObject);
    }
    if state.toner.is_some() {
        acts.push(CopierAct::RemoveToner);
    }
    let object = state.object.map(|o| name_of(world, o)).unwrap_or_default();
    let items = acts
        .iter()
        .map(|act| match act {
            CopierAct::Copy => format!("Copy ({})", state.copies),
            CopierAct::PrintBlank => format!("Печать бланка ({})", state.copies),
            CopierAct::SetCopies => "Set the number of copies".to_owned(),
            CopierAct::RemoveObject => format!("Take out: {object}"),
            CopierAct::RemoveToner => "Take out the toner cartridge".to_owned(),
        })
        .collect();
    ask_list(
        world,
        client,
        mob,
        &name,
        items,
        OfficeAsk::Copier { copier, acts },
    );
}

fn copier_act(world: &mut World, client: Entity, actor: Entity, copier: Entity, act: CopierAct) {
    let Some(state) = world.get::<Photocopier>(copier).copied() else {
        return;
    };
    // `check_busy`.
    if state.queue > 0 && act != CopierAct::SetCopies {
        tell(world, client, Span::Warning, "printer is busy!");
        return;
    }
    match act {
        CopierAct::Copy => start_copies(world, client, copier, state, None),
        CopierAct::PrintBlank => {
            // `ui_static_data`: the forms the user's access allows.
            let access = crate::inventory::mob_access(world, actor);
            let (blanks, items): (Vec<u16>, Vec<String>) = world
                .get_resource::<super::blanks::PaperBlanks>()
                .map(|all| {
                    super::blanks::printable(all, &access)
                        .into_iter()
                        .filter_map(|b| {
                            let index = all.0.iter().position(|x| x.code == b.code)?;
                            Some((
                                index as u16,
                                format!("{}: {} ({})", b.category, b.name, b.code),
                            ))
                        })
                        .unzip()
                })
                .unwrap_or_default();
            if blanks.is_empty() {
                return;
            }
            let name = name_of(world, copier);
            ask_list(
                world,
                client,
                actor,
                &name,
                items,
                OfficeAsk::Blank { copier, blanks },
            );
        }
        CopierAct::SetCopies => {
            let name = name_of(world, copier);
            let prompt = ask_world(
                world,
                Ask::new(
                    client,
                    actor,
                    name,
                    "How many copies?",
                    PromptKind::Number {
                        default: f64::from(state.copies),
                        min: 1.0,
                        max: f64::from(MAX_COPIES),
                        round: true,
                    },
                ),
            );
            world
                .entity_mut(prompt)
                .insert(PendingAsk::Office(OfficeAsk::Copies { copier }));
        }
        CopierAct::RemoveObject => {
            let Some(object) = state.object.filter(|&o| inside(world, o, copier)) else {
                return;
            };
            to_hands(world, actor, object);
            set_copier(world, copier, |c| c.object = None);
            let (what, from) = (name_of(world, object), name_of(world, copier));
            tell(
                world,
                client,
                Span::Notice,
                format!("You take {what} out of {from}."),
            );
        }
        CopierAct::RemoveToner => {
            let Some(toner) = state.toner.filter(|&t| inside(world, t, copier)) else {
                return;
            };
            to_hands(world, actor, toner);
            set_copier(world, copier, |c| c.toner = None);
        }
    }
}

/// `print_blank`, checked at the moment of effect: not busy, the form still there and allowed
/// to the user (tg trusts the window's list here).
fn print_blank(world: &mut World, client: Entity, actor: Entity, copier: Entity, blank: u16) {
    let Some(state) = world.get::<Photocopier>(copier).copied() else {
        return;
    };
    if state.queue > 0 {
        tell(world, client, Span::Warning, "printer is busy!");
        return;
    }
    let access = crate::inventory::mob_access(world, actor);
    let allowed = world
        .get_resource::<super::blanks::PaperBlanks>()
        .and_then(|all| all.0.get(blank as usize))
        .is_some_and(|b| {
            b.required_access
                .as_ref()
                .is_none_or(|a| access.contains(a))
        });
    if allowed {
        start_copies(world, client, copier, state, Some((blank, actor)));
    }
}

/// `do_copy_loop`'s checks: as many copies as the toner and paper allow, the first one
/// `time_to_print` away. `blank`: a form instead of the original.
fn start_copies(
    world: &mut World,
    client: Entity,
    copier: Entity,
    state: Photocopier,
    blank: Option<(u16, Entity)>,
) {
    if blank.is_none() && !state.object.is_some_and(|o| inside(world, o, copier)) {
        return;
    }
    let name = name_of(world, copier);
    let flash = |text: &str| format!("An error message flashes across {name}'s screen: \"{text}\"");
    let (paper_use, toner_use) = match (blank, state.object) {
        (None, Some(o)) => copy_cost(world, o),
        _ => (1, PAPER_TONER_USE),
    };
    let per_copy = toner_use / TONER_EFFICIENCY;
    let mut amount = state.copies;
    let mut error = None;
    match state.toner.and_then(|t| world.get::<Toner>(t)) {
        None => {
            amount = 0;
            error = Some(flash("No toner cartridge found. Aborting."));
        }
        Some(toner) if toner.charges < per_copy * amount as f32 => {
            amount = (toner.charges / per_copy).floor() as u32;
            let full = if amount >= 1 { "full " } else { "" };
            error = Some(flash(&format!(
                "Not enough toner to perform {full}operation."
            )));
        }
        Some(_) => {}
    }
    if state.paper < paper_use * amount {
        amount = state.paper / paper_use;
        let full = if amount >= 1 { "full " } else { "" };
        error = Some(flash(&format!(
            "Not enough paper to perform {full}operation."
        )));
    }
    if let Some(error) = error {
        tell(world, client, Span::Warning, error);
    }
    if amount == 0 {
        return;
    }
    set_copier(world, copier, |c| {
        c.queue = amount;
        c.blank = blank;
    });
    sound_at(world, copier, PRINTER_SOUND, 50.0, false);
    after(world, PRINT_SECS, TimerJob::Copy { copier });
}

/// `PAPER_PAPER_USE`, `PAPER_TONER_USE` of a paper; `DOCUMENT_PAPER_USE` and
/// `DOCUMENT_TONER_USE` of secret documents.
fn copy_cost(world: &World, original: Entity) -> (u32, f32) {
    if crate::misc_items::documents::is_documents(world, original) {
        (
            DOCUMENT_PAPER_USE,
            PAPER_TONER_USE * DOCUMENT_PAPER_USE as f32,
        )
    } else if super::photo::copyable(world, original) {
        (1, PHOTO_TONER_USE)
    } else if world.get::<super::Paperwork>(original).is_some() {
        (
            PAPERWORK_PAPER_USE,
            PAPER_TONER_USE * PAPERWORK_PAPER_USE as f32,
        )
    } else {
        (1, PAPER_TONER_USE)
    }
}

/// One copy of the original onto the copier's tile; the next one is queued. The loop stops
/// without power, the cartridge, the original, paper or toner (`make_paper_copy` -> null).
pub(super) fn next_copy(world: &mut World, copier: Entity) {
    let Some(state) = world.get::<Photocopier>(copier).copied() else {
        return;
    };
    if state.queue == 0 {
        return;
    }
    if let Some((blank, user)) = state.blank {
        next_blank(world, copier, state, blank, user);
        return;
    }
    let original = state.object.filter(|&o| inside(world, o, copier));
    let (paper_use, toner_use) = original.map_or((1, PAPER_TONER_USE), |o| copy_cost(world, o));
    let per_copy = toner_use / TONER_EFFICIENCY;
    let toner = state
        .toner
        .filter(|&t| world.get::<Toner>(t).is_some_and(|t| t.charges >= per_copy));
    let pos = world.get::<TilePos>(copier).copied();
    let (Some(original), Some(toner), Some(pos), true, true) = (
        original,
        toner,
        pos,
        powered(world, copier),
        state.paper >= paper_use,
    ) else {
        set_copier(world, copier, |c| c.queue = 0);
        return;
    };
    let copy = if crate::misc_items::documents::is_documents(world, original) {
        crate::misc_items::documents::make_copy(world, original, pos)
    } else if super::photo::copyable(world, original) {
        super::photo::copy_photo(world, original, pos)
    } else if world.get::<super::Paperwork>(original).is_some() {
        super::stationery::copy_paperwork(world, original, pos)
    } else {
        let copy = crate::construction::spawn_obj(world, PAPER, pos);
        if let Some(copy) = copy {
            super::paper::copy_paper(world, original, copy);
        }
        copy
    };
    if let Some(copy) = copy {
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        let offset = [0, 0].map(|_| rng.range(0, 20) as i16 - 10);
        if let Some(mut look) = world.get_mut::<Appearance>(copy) {
            look.pixel_offset = offset;
        }
    }
    if let Some(mut cartridge) = world.get_mut::<Toner>(toner) {
        cartridge.charges -= per_copy;
    }
    set_copier(world, copier, |c| {
        c.paper -= paper_use;
        c.queue -= 1;
    });
    if world
        .get::<Photocopier>(copier)
        .is_some_and(|c| c.queue > 0)
    {
        sound_at(world, copier, PRINTER_SOUND, 50.0, false);
        after(world, PRINT_SECS, TimerJob::Copy { copier });
    }
}

/// One form (`make_blank_print`): a sheet named after it with the user's keys filled in. The
/// loop stops like [`next_copy`]'s, without the original.
fn next_blank(world: &mut World, copier: Entity, state: Photocopier, blank: u16, user: Entity) {
    let per_copy = PAPER_TONER_USE / TONER_EFFICIENCY;
    let toner = state
        .toner
        .filter(|&t| world.get::<Toner>(t).is_some_and(|t| t.charges >= per_copy));
    let form = world
        .get_resource::<super::blanks::PaperBlanks>()
        .and_then(|b| b.0.get(blank as usize).cloned());
    let pos = world.get::<TilePos>(copier).copied();
    let (Some(form), Some(toner), Some(pos), true, true) =
        (form, toner, pos, powered(world, copier), state.paper >= 1)
    else {
        set_copier(world, copier, |c| {
            c.queue = 0;
            c.blank = None;
        });
        return;
    };
    // The user may be gone by now: `replace_text_keys(text, null)` then.
    let user = world.get_entity(user).is_ok().then_some(user);
    let text = super::blanks::replace_text_keys(&form.info, |key| {
        super::blanks::replacement(world, user, key)
    });
    if let Some(sheet) = crate::construction::spawn_obj(world, PAPER, pos) {
        super::paper::write_printed(world, sheet, text);
        super::server::set_name(world, sheet, &format!("бумага - '{}'", form.name));
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        let offset = [0, 0].map(|_| rng.range(0, 20) as i16 - 10);
        if let Some(mut look) = world.get_mut::<Appearance>(sheet) {
            look.pixel_offset = offset;
        }
    }
    if let Some(mut cartridge) = world.get_mut::<Toner>(toner) {
        cartridge.charges -= per_copy;
    }
    set_copier(world, copier, |c| {
        c.paper -= 1;
        c.queue -= 1;
        if c.queue == 0 {
            c.blank = None;
        }
    });
    if world
        .get::<Photocopier>(copier)
        .is_some_and(|c| c.queue > 0)
    {
        sound_at(world, copier, PRINTER_SOUND, 50.0, false);
        after(world, PRINT_SECS, TimerJob::Copy { copier });
    }
}

/// `fax/item_interaction`: a paper, plane or canvas loads (`allowed_types`).
fn fax_insert(world: &mut World, client: Entity, mob: Entity, held: Entity, fax: Entity) -> bool {
    if world
        .get::<crate::combat::CombatMode>(mob)
        .is_some_and(|c| c.0)
    {
        return false;
    }
    let path = item_path(world, held);
    // `is_allowed_type`: the load check wire cut lets the exotic types in too.
    let exotic = world
        .get::<crate::device_wires::WireState>(fax)
        .is_some_and(|w| w.exotic)
        && EXOTIC_FAXES.iter().any(|t| is_under(&path, t));
    let allowed = world.get::<Paper>(held).is_some()
        || world.get::<PaperPlane>(held).is_some()
        || is_under(&path, CANVAS)
        || exotic;
    if !allowed {
        return false;
    }
    let loaded = world
        .get::<Fax>(fax)
        .and_then(|f| f.loaded)
        .filter(|&l| inside(world, l, fax));
    if loaded.is_some() {
        tell(world, client, Span::Warning, "item already loaded!");
        return true;
    }
    put_inside(world, held, fax);
    if let Some(mut state) = world.get_mut::<Fax>(fax) {
        state.loaded = Some(held);
    }
    true
}

/// `fax_name`: the mapped one, the area's for `auto_name`, the networks' for the admin faxes,
/// else `Unregistered fax <id>`.
pub fn fax_name(world: &World, fax: Entity) -> String {
    let named = service_data(world, fax).title;
    if !named.is_empty() {
        return named;
    }
    let path = item_path(world, fax);
    if is_under(&path, FAX_SYNDICATE) {
        return SYNDICATE_NAME.to_owned();
    }
    if is_under(&path, FAX_ADMIN) {
        return CENTRAL_NAME.to_owned();
    }
    if is_under(&path, FAX_AUTO_NAME)
        && let Some(&pos) = world.get::<TilePos>(fax)
    {
        return crate::bots::area_name(world, pos);
    }
    let id = world
        .get::<Fax>(fax)
        .map(|f| f.id.clone())
        .unwrap_or_default();
    format!("Unregistered fax {id}")
}

/// The other faxes on the station network, by name.
fn destinations(world: &mut World, fax: Entity) -> Vec<(String, Entity)> {
    let mut faxes = world.query::<(Entity, &Fax)>();
    let others: Vec<Entity> = faxes
        .iter(world)
        .filter(|(e, f)| *e != fax && f.visible)
        .map(|(e, _)| e)
        .collect();
    let mut out: Vec<(String, Entity)> = others
        .into_iter()
        .map(|e| (fax_name(world, e), e))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn fax_menu(world: &mut World, client: Entity, mob: Entity, fax: Entity) {
    let name = name_of(world, fax);
    let Some(loaded) = world
        .get::<Fax>(fax)
        .and_then(|f| f.loaded)
        .filter(|&l| inside(world, l, fax))
    else {
        tell(
            world,
            client,
            Span::Notice,
            format!("{name}: no paper loaded."),
        );
        return;
    };
    let mut acts = Vec::new();
    let mut items = Vec::new();
    for (dest, e) in destinations(world, fax) {
        acts.push(FaxAct::Send(e));
        items.push(format!("Send to {dest}"));
    }
    acts.push(FaxAct::SendCentral);
    items.push(format!("Send to {CENTRAL_NAME}"));
    acts.push(FaxAct::Remove);
    items.push(format!("Take out: {}", name_of(world, loaded)));
    ask_list(
        world,
        client,
        mob,
        &name,
        items,
        OfficeAsk::Fax { fax, acts },
    );
}

fn fax_act(world: &mut World, client: Entity, actor: Entity, fax: Entity, act: FaxAct) {
    let Some(loaded) = world
        .get::<Fax>(fax)
        .and_then(|f| f.loaded)
        .filter(|&l| inside(world, l, fax))
    else {
        return;
    };
    match act {
        FaxAct::Remove => {
            to_hands(world, actor, loaded);
            sound_at(world, fax, EJECT_SOUND, 50.0, false);
        }
        FaxAct::Send(dest) => {
            if world.get::<Fax>(dest).is_none_or(|f| !f.visible) {
                return;
            }
            let sender = fax_name(world, fax);
            receive(world, dest, loaded, &sender);
            sound_at(world, fax, FAX_SEND_SOUND, 50.0, false);
        }
        FaxAct::SendCentral => {
            // `send_special`: paper only on the protected network.
            if world.get::<Paper>(loaded).is_none() {
                let name = name_of(world, fax);
                tell(
                    world,
                    client,
                    Span::Warning,
                    format!(
                        "{name}: Fax cannot send all above paper on this protected network, sorry."
                    ),
                );
                return;
            }
            let sender = fax_name(world, fax);
            sound_at(world, fax, FAX_SEND_SOUND, 50.0, false);
            send_central(world, loaded, &sender);
        }
    }
    if let Some(mut state) = world.get_mut::<Fax>(fax)
        && state.loaded == Some(loaded)
    {
        state.loaded = None;
    }
}

/// `GLOB.fax_autoprinting` (BandaStation): the original to the first CentCom fax, copies to the
/// others; without one the paper leaves the station all the same.
fn send_central(world: &mut World, paper: Entity, sender: &str) {
    let mut faxes = world.query::<(Entity, &Fax)>();
    let central: Vec<Entity> = faxes
        .iter(world)
        .filter(|(_, f)| f.id == CENTRAL_ID)
        .map(|(e, _)| e)
        .collect();
    let Some((&first, rest)) = central.split_first() else {
        world.despawn(paper);
        return;
    };
    for &fax in rest {
        let Some(pos) = world.get::<TilePos>(fax).copied() else {
            continue;
        };
        if let Some(copy) = crate::construction::spawn_obj(world, PAPER, pos) {
            super::paper::copy_paper(world, paper, copy);
            receive(world, fax, copy, sender);
        }
    }
    receive(world, first, paper, sender);
}

/// `fax/receive`: inside the fax at once, out after the animation.
fn receive(world: &mut World, fax: Entity, item: Entity, sender: &str) {
    put_inside(world, item, fax);
    sound_at(world, fax, PRINTER_SOUND, 50.0, false);
    crate::atmos_machinery::machine_say(
        world,
        fax,
        &format!("Received correspondence from {sender}."),
    );
    after(world, FAX_VEND_SECS, TimerJob::FaxVend { fax, item });
    // `alert_listeners`: the FaxBond programs subscribed to this fax.
    crate::modpc::programs::faxbond::fax_received(world, fax, sender);
}

/// `vend_item`: onto the fax's tile.
pub(super) fn vend(world: &mut World, fax: Entity, item: Entity) {
    if !inside(world, item, fax) {
        return;
    }
    if let Some(pos) = world.get::<TilePos>(fax).copied() {
        take_out(world, item, pos);
        // `hurl_contents` (the throw wire): flung 1-4 tiles in a random direction.
        if world
            .get::<crate::device_wires::WireState>(fax)
            .is_some_and(|w| w.hurl)
        {
            hurl(world, item, pos);
        }
    }
}

/// tg `/obj/machinery/fax` `exotic_types`.
const EXOTIC_FAXES: [&str; 13] = [
    "/obj/item/card",
    "/obj/item/folder/biscuit",
    "/obj/item/food/breadslice",
    "/obj/item/food/chapslice",
    "/obj/item/food/cookie",
    "/obj/item/food/grilled_chapslice",
    "/obj/item/food/pizza/flatbread",
    "/obj/item/food/pizzaslice",
    "/obj/item/food/root_flatbread",
    "/obj/item/food/salami",
    "/obj/item/holochip",
    "/obj/item/stack/spacecash",
    "/obj/item/throwing_star",
];

/// `throw_at(get_edge_target_turf(loc, pick(alldirs)), rand(1, 4), EMBED_THROWSPEED_THRESHOLD)`.
fn hurl(world: &mut World, item: Entity, pos: TilePos) {
    let (dir, range) = {
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        (rng.range(0, 7) as usize, rng.range(1, 4))
    };
    let (dx, dy) = [
        (0, 1),
        (1, 1),
        (1, 0),
        (1, -1),
        (0, -1),
        (-1, -1),
        (-1, 0),
        (-1, 1),
    ][dir];
    let target = TilePos::new(pos.x + dx * 32, pos.y + dy * 32, pos.z);
    let now_ds = world.resource::<Time>().elapsed_secs_f64() * 10.0;
    // `EMBED_THROWSPEED_THRESHOLD`.
    let Some(path) = crate::throw::Trajectory::new(pos, target, range, 4.0, now_ds) else {
        return;
    };
    world.entity_mut(item).insert(crate::throw::Thrown {
        path,
        thrower: None,
        target: None,
        last_dir: None,
    });
}
