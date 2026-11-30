//! Paper, pens, stamps, paper bins and the hand labeler (server), after tg
//! `code/modules/paperwork/paper.dm`, `pen.dm`, `stamps.dm`, `paperbin.dm`, `handlabeler.dm`
//! and BandaStation's `replace_text_keys` (`modular_bandastation/paperwork`).
//!
//! - Every `/obj/item/paper` is a [`Paper`]: its `default_raw_text` (`ss13_mapload::DmService`,
//!   its `[key]`s filled without a user) is its first input. Using it in hand, or examining it
//!   from next to it, opens the `PaperSheet` window; a pen or crayon on it asks for the text
//!   (tgui's edit area is a multiline prompt here) up to `MAX_PAPER_LENGTH` in total, written in
//!   the tool's font and colour with the writer's `[name]`, `[sign]`, ... filled in; a stamp
//!   stamps it (at most `MAX_PAPER_STAMPS`, the first five as overlays). A written paper shows
//!   `paper_words` (unless `show_written_words` is off).
//! - A paper with empty `[input_field]` keys first asks where to write (tgui's field buttons):
//!   the end, or a field, which then holds the text as a child input
//!   (`add_raw_text_to_input_field`); an `autofill_type` field can fill itself with the user's
//!   value (BandaStation's right click on it).
//! - A hot tool lights a paper, folder or plane (`burn_on_item_ignition`), as does a hotspot:
//!   it burns to ash (`crate::fire`'s burning component); a burning paper cannot be read.
//! - Pens click their nib in and out in hand (a clicked pen is blunt and does not write); the
//!   four-colour pen cycles its ink (red throws faster). A forceless pen pricks whom it hits.
//!   Writing needs literacy, light (or night vision) and, for most pens, gravity.
//! - A paper bin holds 30 sheets and a pen: an empty hand takes the pen, else the top sheet (a
//!   sheet put in first, else a new one); a paper or a pen goes in; a mapped bin takes the pen
//!   on its tile; it is drawn a sheet per 8 and collapses at the overlay limit; dragging it onto
//!   the user picks it up; a hotspot burns its sheets. The natural bundle refuses carbon paper,
//!   a sharp tool cuts its cable (it falls apart, as when emptied). On April Fools a new sheet
//!   may honk.
//! - The hand labeler toggles in hand (asking for the label when it turns on) and, on, sticks a
//!   label where the cursor was: ` (label)` after the name, the label's sprite, 30 per roll; a
//!   refill restores the roll. On a labelled thing an on labeler renames the labels, an off one
//!   peels them off; washing peels them too.
// shortcut: no stamp placement in the window (stamps land at once), no noticeboards, no
// paper rename verb (no object verbs yet).

use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmName};
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptKind, ask_world};
use ss13_tgui::server::AlwaysState;

use super::PaperInput;
use super::server::{
    PendingAsk, client_of, item_path, refresh_windows, say_around, service_data, set_icon_state,
    sound_at,
};
use crate::examine::Line;
use crate::health::Health;
use crate::inventory::Inventory;
use crate::obj_damage::is_under;
use crate::tools::tell;

pub const PAPER: &str = ss13_mapload::service::PAPER_ROOT;
const PEN: &str = "/obj/item/pen";
const CRAYON: &str = "/obj/item/toy/crayon";
const STAMP: &str = "/obj/item/stamp";
const PAPER_BIN: &str = "/obj/item/paper_bin";
const LABELER: &str = "/obj/item/hand_labeler";
const LABELER_REFILL: &str = "/obj/item/hand_labeler_refill";
const BORG_LABELER: &str = "/obj/item/hand_labeler/borg";
/// `hand_labeler/borg`: "50 per label. Magical cyborg paper doesn't come cheap."
const BORG_LABEL_COST: f64 = 50.0;
const BUREAUCRACY_DMI: &str = "icons/obj/service/bureaucracy.dmi";

/// `MAX_PAPER_LENGTH`, `MAX_PAPER_STAMPS`, `MAX_PAPER_STAMPS_OVERLAYS`.
pub const MAX_PAPER_LENGTH: usize = 5000;
pub const MAX_PAPER_STAMPS: usize = 30;
const MAX_PAPER_STAMPS_OVERLAYS: usize = 4;
/// `PEN_FONT`, `FOUNTAIN_PEN_FONT`, `CRAYON_FONT`, `CHARCOAL_FONT`.
const PEN_FONT: &str = "Verdana";
const FOUNTAIN_PEN_FONT: &str = "Segoe Script";
const CRAYON_FONT: &str = "Comic Sans MS";
const CHARCOAL_FONT: &str = "Candara";
/// `/obj/item/paper_bin` `total_paper`, `PAPERS_PER_OVERLAY`, `PAPER_OVERLAY_PIXEL_SHIFT`,
/// `MAX_ATOM_OVERLAYS`.
const BIN_PAPERS: u32 = 30;
const PAPERS_PER_OVERLAY: u32 = 8;
const PAPER_OVERLAY_PIXEL_SHIFT: f32 = 2.0;
const MAX_ATOM_OVERLAYS: usize = 100;
const BUNDLE: &str = "/obj/item/paper_bin/bundlenatural";
const CARBON: &str = "/obj/item/paper/carbon";
const CABLE_COIL: &str = "/obj/item/stack/cable_coil";
/// `COLOR_OFF_WHITE` (natural paper), `CABLE_HEX_COLOR_BROWN` (the bundle's binding).
const OFF_WHITE: [u8; 4] = [0xFF, 0xF5, 0xED, 0xFF];
const CABLE_BROWN: [u8; 4] = [0xA9, 0x73, 0x4F, 0xFF];
/// `LIGHTING_TILE_IS_DARK`, `LIGHTING_NIGHTVISION_THRESHOLD`.
const LIGHTING_TILE_IS_DARK: f32 = 0.2;
const LIGHTING_NIGHTVISION_THRESHOLD: f32 = 7.0;
/// `generate_paper`'s April Fools sheet, `TRAIT_HONKSPAMMING`'s length.
const HONK_TEXT: &str = "<font face=\"Comic Sans MS\" color=\"red\"><b>HONK HONK HONK HONK HONK HONK HONK<br>HOOOOOOOOOOOOOOOOOOOOOONK<br>APRIL FOOLS</b></font>";
const HONKSPAM_SECS: f64 = 2.0;
const BIKEHORN_SOUND: &str = "sound/items/bikehorn.ogg";
/// `bundlenatural/item_interaction`: `use_tool(src, user, 1 SECONDS)`, deciseconds.
const BUNDLE_SLICE_DS: f32 = 10.0;
/// `/obj/item/hand_labeler` `labels_left`, `MAX_NAME_LEN`, `MAX_LABEL_LEN`.
const LABELS: u32 = 30;
const MAX_NAME_LEN: u32 = 42;
const MAX_LABEL_LEN: usize = 64;
const STAMP_SOUND: &str = "sound/items/handling/standard_stamp.ogg";
const PEN_CLICK_SOUND: &str = "sound/items/pen_click.ogg";
const CLICK_SOUND: &str = "sound/machines/click.ogg";
const LABEL_SOUND: &str = "sound/items/handling/component_pickup.ogg";
const PEEL_SOUND: &str = "sound/items/poster/poster_ripped.ogg";
const STICKERS_DMI: &str = "icons/obj/toys/stickers.dmi";

/// `raw_text_inputs` and the stamps (`raw_stamp_data`, by stamp name) of a paper.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Paper {
    pub inputs: Vec<PaperInput>,
    pub stamps: Vec<String>,
    /// `stamp_cache`: the icon states of the stamps drawn as overlays (cargo manifests read it).
    pub stamp_cache: Vec<String>,
}

impl Paper {
    /// `get_total_length`.
    pub fn total_length(&self) -> usize {
        self.inputs.iter().map(PaperInput::text_length).sum()
    }

    /// `is_empty`: no text and no stamps.
    pub fn is_empty(&self) -> bool {
        self.inputs.is_empty() && self.stamps.is_empty()
    }

    /// The empty input fields, as `(input index, field id)` (tgui's write buttons).
    pub fn open_fields(&self) -> Vec<(usize, usize)> {
        self.inputs
            .iter()
            .enumerate()
            .flat_map(|(i, input)| (1..=input.fields().len()).map(move |id| (i, id)))
            .collect()
    }

    /// `set_content_using_paper`: every input as raw HTML (`to_raw_html`), a blank line between.
    pub fn raw_html(&self) -> String {
        let mut out = String::new();
        for input in &self.inputs {
            out.push_str(&input_html(input));
            out.push_str(if input.raw_text.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            });
        }
        out
    }
}

/// `/datum/paper_input/to_raw_html`.
fn input_html(input: &PaperInput) -> String {
    let mut text = input.raw_text.clone();
    for (i, child) in input.children.iter().enumerate() {
        text = text.replacen(&format!("[child_{}]", i + 1), &input_html(child), 1);
    }
    if !input.font.is_empty() || !input.color.is_empty() {
        text = format!(
            "<font color='{}' face='{}'>{text}</font>",
            input.color, input.font
        );
    }
    if input.bold {
        text = format!("<b>{text}</b>");
    }
    text
}

/// `/obj/item/pen/fourcolor` `colour` after its `attack_self` cycles.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FourColor(u8);

/// A clicked pen (`TRAIT_TRANSFORM_ACTIVE` of its `/datum/component/transforming`): it does not
/// write until clicked back, and is blunt (`sharpness_on = NONE`) until then; the sharpness it
/// had.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PenClicked(pub u32);

/// `can_click`: the pens without a transforming nib (and the energy dagger's own transform,
/// the uplink's).
fn can_click(path: &str) -> bool {
    is_under(path, PEN)
        && ![
            "/obj/item/pen/fourcolor",
            "/obj/item/pen/fountain",
            "/obj/item/pen/charcoal",
            "/obj/item/pen/survival",
            "/obj/item/pen/edagger",
        ]
        .iter()
        .any(|root| is_under(path, root))
}

const FOUR_COLORS: [(&str, &str); 4] = [
    ("#000000", "black"),
    ("#FF0000", "red"),
    ("#00FF00", "green"),
    ("#0000FF", "blue"),
];

/// A paper bin's sheets (`total_paper`), the papers put into it (`paper_stack`) and its pen
/// (`bin_pen`), both inside it.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct PaperBin {
    pub total: u32,
    pub stack: Vec<Entity>,
    pub pen: Option<Entity>,
}

/// The `/obj/item/label`s stuck on a thing (one sticker component each): their text and
/// sprite.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Labels(pub Vec<StuckLabel>);

#[derive(Clone, Debug, PartialEq)]
pub struct StuckLabel {
    pub text: String,
    pub overlay: Option<ss13_shared::Overlay>,
}

/// `/obj/item/hand_labeler` state.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Labeler {
    pub label: String,
    pub labels_left: u32,
    pub on: bool,
}

/// `get_writing_implement_details`.
pub(super) enum Writing {
    Pen(PaperInput),
    Stamp { state: String, icon: String },
}

pub(super) fn add_parts(world: &mut World, e: Entity, path: &str) {
    if is_under(path, PAPER) {
        // A printer may have written on it before this deferred `Initialize` ran.
        if world.get::<Paper>(e).is_some() {
            return;
        }
        let mut text = service_data(world, e).text;
        // `paperslip/fortune/Initialize`: `default_raw_text = pick(GLOB.wisdoms)` (the fortune
        // cookie's trash).
        if is_under(path, "/obj/item/paper/paperslip/fortune") {
            let wisdoms = &crate::mobs::wisdoms::WISDOMS;
            let i = world
                .get_resource_mut::<crate::combat::CombatRng>()
                .map_or(0, |mut rng| rng.range(0, wisdoms.len() as u32 - 1) as usize);
            text = wisdoms[i].to_owned();
        }
        let mut paper = Paper::default();
        if !text.is_empty() {
            // `add_raw_text(replace_text_keys(default_raw_text))`: no user to fill them from.
            let text = super::blanks::replace_text_keys(&text, |key| {
                super::blanks::replacement(world, None, key)
            });
            paper.inputs.push(input(text, PEN_FONT, "#000000", false));
        }
        world.entity_mut(e).insert((paper, AlwaysState));
        // `pixel_x = base_pixel_x + rand(-9, 9)`, `pixel_y = base_pixel_y + rand(-8, 8)`.
        let offset = world
            .get_resource_mut::<crate::combat::CombatRng>()
            .map(|mut rng| [rng.range(0, 18) as i16 - 9, rng.range(0, 16) as i16 - 8]);
        if let Some(offset) = offset
            && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(e)
        {
            look.pixel_offset = offset;
        }
        refresh_paper_look(world, e);
    } else if is_under(path, PAPER_BIN) {
        // The mapped bin's pen may be in already (`bin_mapped_pens`).
        if world.get::<PaperBin>(e).is_some() {
            return;
        }
        world.entity_mut(e).insert(PaperBin {
            total: BIN_PAPERS,
            stack: Vec::new(),
            pen: None,
        });
        refresh_bin_look(world, e);
    } else if is_under(path, LABELER) {
        world.entity_mut(e).insert(Labeler {
            label: String::new(),
            labels_left: LABELS,
            on: false,
        });
    }
}

fn input(text: String, font: &str, color: &str, bold: bool) -> PaperInput {
    PaperInput {
        raw_text: text,
        font: font.to_owned(),
        color: color.to_owned(),
        bold,
        children: Vec::new(),
    }
}

/// `paper/copy` onto `copy` (a fresh sheet): the text, the stamps and their overlays, the name.
pub(super) fn copy_paper(world: &mut World, original: Entity, copy: Entity) {
    let Some(source) = world.get::<Paper>(original).cloned() else {
        return;
    };
    if world.get::<Paper>(copy).is_none() {
        add_parts(world, copy, PAPER);
    }
    world.entity_mut(copy).insert(source);
    let overlays = world
        .get::<ss13_shared::Appearance>(original)
        .map(|a| a.overlays.clone());
    if let Some(overlays) = overlays
        && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(copy)
    {
        look.overlays = overlays;
    }
    let name = crate::chem::name_of(world, original);
    if let Some(mut dm) = world.get_mut::<DmName>(copy) {
        dm.name.clone_from(&name);
    }
    if world.get::<Name>(copy).is_some() || world.get::<DmName>(copy).is_none() {
        world.entity_mut(copy).insert(Name::new(name));
    }
    refresh_paper_look(world, copy);
}

/// `add_raw_text(text)` of printed papers (reports, manifests): the default font, black. The
/// paper's look and open windows follow.
pub fn write_printed(world: &mut World, paper: Entity, text: impl Into<String>) {
    if world.get::<Paper>(paper).is_none() {
        add_parts(world, paper, PAPER);
    }
    match world.get_mut::<Paper>(paper) {
        Some(mut state) => state
            .inputs
            .push(input(text.into(), PEN_FONT, "#000000", false)),
        None => return,
    }
    refresh_paper_look(world, paper);
    refresh_windows(world, paper);
}

pub(super) fn writing(world: &World, item: Entity) -> Option<Writing> {
    let path = item_path(world, item);
    if is_under(&path, PEN) {
        // `get_writing_implement_details`: a clicked pen writes nothing.
        if world.get::<PenClicked>(item).is_some() {
            return None;
        }
        let (font, color) = match path.as_str() {
            "/obj/item/pen/blue" => (PEN_FONT, "#0000FF"),
            "/obj/item/pen/red" => (PEN_FONT, "#FF0000"),
            "/obj/item/pen/invisible" => (PEN_FONT, "#FFFFFF"),
            "/obj/item/pen/charcoal" => (CHARCOAL_FONT, "#696969"),
            "/obj/item/pen/survival" => (FOUNTAIN_PEN_FONT, "#0000FF"),
            "/obj/item/pen/fourcolor" => {
                let i = world.get::<FourColor>(item).map_or(0, |c| c.0 as usize);
                (PEN_FONT, FOUR_COLORS[i % 4].0)
            }
            _ => (PEN_FONT, "#000000"),
        };
        return Some(Writing::Pen(input(String::new(), font, color, false)));
    }
    if is_under(&path, CRAYON) {
        let color = match path.rsplit('/').next().unwrap_or_default() {
            "red" => "#DA0000",
            "orange" => "#FF9300",
            "yellow" => "#FFF200",
            "green" => "#A8E61D",
            "blue" => "#00B7EF",
            "purple" => "#DA00FF",
            "black" => "#1C1C1C",
            "white" | "mime" => "#FFFFFF",
            "rainbow" => "#FFF000",
            _ => "#FF0000",
        };
        return Some(Writing::Pen(input(String::new(), CRAYON_FONT, color, true)));
    }
    if is_under(&path, STAMP) {
        let atom = world.get::<DmAtom>(item)?;
        return Some(Writing::Stamp {
            state: atom.icon_state.clone(),
            icon: if atom.icon.is_empty() {
                BUREAUCRACY_DMI.to_owned()
            } else {
                atom.icon.clone()
            },
        });
    }
    None
}

/// `update_icon_state`: `paper_words` once written on (unless `show_written_words` is off).
pub(super) fn refresh_paper_look(world: &mut World, paper: Entity) {
    let written = world
        .get::<Paper>(paper)
        .is_some_and(|p| !p.inputs.is_empty())
        && !service_data(world, paper).hide_words;
    let Some(atom) = world.get::<DmAtom>(paper).cloned() else {
        return;
    };
    // A torn carbon sheet is drawn as a plain `paper` (`carbon/update_icon_state`).
    let base = super::stationery::paper_base_state(world, paper)
        .map_or_else(|| atom.icon_state.clone(), str::to_owned);
    let state = if written {
        format!("{base}_words")
    } else {
        base
    };
    set_icon_state(world, paper, &atom.icon, &state);
}

/// `update_icon_state` and `update_overlays`: `paper_bin0` when empty; a sheet every
/// `PAPERS_PER_OVERLAY` and the top one (the papers put in as they look, the rest as a plain
/// sheet of the bin's paper colour), stepping up a pixel each, the top paper's own overlays,
/// the lip (the bundle's cable colour) and the pen.
pub(super) fn refresh_bin_look(world: &mut World, bin: Entity) {
    let Some(state) = world.get::<PaperBin>(bin).cloned() else {
        return;
    };
    let path = item_path(world, bin);
    if let Some(atom) = world.get::<DmAtom>(bin).cloned() {
        let icon_state = if state.total < 1 {
            "paper_bin0"
        } else {
            atom.icon_state.as_str()
        };
        set_icon_state(world, bin, &atom.icon, icon_state);
    }
    let lip = match path.as_str() {
        BUNDLE => "paper_bundle_overlay",
        "/obj/item/paper_bin/carbon" => "paper_bin_carbon_overlay",
        _ => "paper_bin_overlay",
    };
    // `initial(papertype.color)` of the plain sheets.
    let sheet_color = (path == BUNDLE).then_some(OFF_WHITE);
    let index = world.get_resource::<ss13_mapload::IconIndex>();
    let id = |state: &str| index.and_then(|i| i.get(BUREAUCRACY_DMI, state));
    let mut wanted: Vec<ss13_shared::Overlay> = Vec::new();
    let mut top_z = 0;
    if state.total > 0 {
        let fresh = state.total.saturating_sub(state.stack.len() as u32);
        for n in 1..=state.total {
            if n != state.total && n % PAPERS_PER_OVERLAY != 0 {
                continue;
            }
            let z = (n as f32 / PAPERS_PER_OVERLAY as f32 - PAPER_OVERLAY_PIXEL_SHIFT).round();
            let z = z as i16;
            let stacked = (n > fresh)
                .then(|| state.stack.get((n - fresh - 1) as usize).copied())
                .flatten();
            let mut overlay = match stacked.and_then(|p| world.get::<ss13_shared::Appearance>(p)) {
                Some(look) => {
                    let mut o = ss13_shared::Overlay::new(look.icon_state);
                    o.color = look.color;
                    o
                }
                None => {
                    let Some(paper) = id("paper") else {
                        continue;
                    };
                    let mut o = ss13_shared::Overlay::new(paper);
                    o.color = sheet_color;
                    o
                }
            };
            overlay.pixel_offset = [0, z];
            wanted.push(overlay);
            if n == state.total {
                top_z = z;
                if let Some(look) = stacked.and_then(|p| world.get::<ss13_shared::Appearance>(p)) {
                    wanted.extend(look.overlays.iter().cloned());
                }
            }
        }
        if let Some(lip) = id(lip) {
            let mut overlay = ss13_shared::Overlay::new(lip);
            if path == BUNDLE {
                overlay.pixel_offset = [0, top_z];
                overlay.color = Some(CABLE_BROWN);
            }
            wanted.push(overlay);
        }
    }
    if let Some(look) = state
        .pen
        .and_then(|p| world.get::<ss13_shared::Appearance>(p))
    {
        let mut overlay = ss13_shared::Overlay::new(look.icon_state);
        overlay.pixel_offset = [0, top_z];
        wanted.push(overlay);
    }
    if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(bin)
        && look.overlays != wanted
    {
        look.overlays = wanted;
    }
}

/// `at_overlay_limit`: `MAX_ATOM_OVERLAYS - 1` overlays.
fn at_overlay_limit(world: &World, bin: Entity) -> bool {
    world
        .get::<ss13_shared::Appearance>(bin)
        .is_some_and(|a| a.overlays.len() >= MAX_ATOM_OVERLAYS - 1)
}

/// `dump_contents(drop_location(), collapse)`: the papers put in, new sheets for the rest and
/// the pen onto the bin's tile, scattered a little; a natural bundle drops its cable and is
/// gone (`bundlenatural/dump_contents`).
fn dump_bin(world: &mut World, bin: Entity, collapse: bool) {
    let Some(state) = world.get::<PaperBin>(bin).cloned() else {
        return;
    };
    let Some(at) = crate::chem::map_pos(world, bin) else {
        return;
    };
    if collapse {
        say_around(
            world,
            bin,
            Span::Warning,
            "The stack of paper collapses!".to_owned(),
            &[],
        );
    }
    let kind = bin_paper_type(&item_path(world, bin));
    let mut papers: Vec<Entity> = state
        .stack
        .iter()
        .copied()
        .filter(|&p| world.get_entity(p).is_ok())
        .collect();
    for paper in &papers {
        crate::storage::take_out(world, *paper, at);
    }
    let fresh = state.total.saturating_sub(state.stack.len() as u32);
    for _ in 0..fresh {
        if let Some(paper) = generate_paper(world, kind, at) {
            papers.push(paper);
        }
    }
    for paper in papers {
        let offset = {
            let mut rng = world.resource_mut::<crate::combat::CombatRng>();
            [rng.range(0, 6) as i16 - 3, rng.range(0, 6) as i16 - 3]
        };
        if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(paper) {
            look.pixel_offset = offset;
        }
    }
    if let Some(pen) = state.pen.filter(|&p| world.get_entity(p).is_ok()) {
        crate::storage::take_out(world, pen, at);
    }
    if let Some(mut s) = world.get_mut::<PaperBin>(bin) {
        s.total = 0;
        s.stack.clear();
        s.pen = None;
    }
    if is_under(&item_path(world, bin), BUNDLE) {
        if let Some(cable) = crate::construction::spawn_stack(world, CABLE_COIL, at, 2)
            && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(cable)
        {
            look.color = Some(CABLE_BROWN);
        }
        world.despawn(bin);
        return;
    }
    refresh_bin_look(world, bin);
}

/// `generate_paper`: a fresh sheet; on April Fools 30% of them honk.
fn generate_paper(world: &mut World, kind: &str, at: TilePos) -> Option<Entity> {
    let paper = crate::construction::spawn_obj(world, kind, at)
        .or_else(|| crate::construction::spawn_obj(world, PAPER, at))?;
    let april =
        crate::events::holidays::check_holidays(world, crate::events::holidays::APRIL_FOOLS);
    if april
        && world
            .get_resource_mut::<crate::combat::CombatRng>()
            .is_some_and(|mut rng| rng.chance(30.0))
    {
        if world.get::<Paper>(paper).is_none() {
            add_parts(world, paper, PAPER);
        }
        if let Some(mut sheet) = world.get_mut::<Paper>(paper) {
            sheet
                .inputs
                .push(input(HONK_TEXT.to_owned(), "", "", false));
        }
        world.entity_mut(paper).insert(HonkSpam(f64::NEG_INFINITY));
        refresh_paper_look(world, paper);
    }
    Some(paper)
}

/// `/datum/element/honkspam`: when the item last honked in hand (game seconds).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct HonkSpam(f64);

/// `honkspam/interact`: a bike horn on `attack_self`, once per `TRAIT_HONKSPAMMING` (2 s).
fn honk(world: &mut World, item: Entity) {
    let now = super::server::now(world);
    let Some(last) = world.get::<HonkSpam>(item).map(|h| h.0) else {
        return;
    };
    if now - last < HONKSPAM_SECS {
        return;
    }
    world.entity_mut(item).insert(HonkSpam(now));
    sound_at(world, item, BIKEHORN_SOUND, 50.0, true);
}

/// An item destroyed (`atom_destruction`): a folder's indestructible contents drop out; a
/// natural bundle falls apart (`bundlenatural/atom_deconstruct`).
pub fn destroyed(world: &mut World, item: Entity) {
    super::office::folder_destroyed(world, item);
    if world.get::<PaperBin>(item).is_some() && is_under(&item_path(world, item), BUNDLE) {
        dump_bin(world, item, false);
    }
}

/// `papertype`.
fn bin_paper_type(path: &str) -> &'static str {
    match path {
        "/obj/item/paper_bin/construction" => "/obj/item/paper/construction",
        BUNDLE => "/obj/item/paper/natural",
        "/obj/item/paper_bin/carbon" => "/obj/item/paper/carbon",
        _ => PAPER,
    }
}

/// `bin_pen` at map load: the first pen on the bin's tile goes in.
pub(super) fn bin_mapped_pens(world: &mut World) {
    let mut bins = world
        .query_filtered::<(Entity, &TilePos, &ss13_mapload::DmItem), With<ss13_world::Mapped>>();
    let bins: Vec<(Entity, String, TilePos)> = bins
        .iter(world)
        .filter(|(_, _, i)| is_under(&i.path, PAPER_BIN))
        .map(|(e, p, i)| (e, i.path.clone(), *p))
        .collect();
    for (bin, path, pos) in bins {
        if world.get::<PaperBin>(bin).is_none() {
            add_parts(world, bin, &path);
        }
        if world.get::<PaperBin>(bin).is_none_or(|b| b.pen.is_some()) {
            continue;
        }
        let pen = world
            .resource::<ss13_world::SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied()
            .find(|&e| is_under(&item_path(world, e), PEN));
        if let Some(pen) = pen {
            crate::storage::put_inside(world, pen, bin);
            if let Some(mut state) = world.get_mut::<PaperBin>(bin) {
                state.pen = Some(pen);
            }
            refresh_bin_look(world, bin);
        }
    }
}

/// The `drag_pickup` element of paper bins: dragged onto the user, into a free hand. True when
/// it was a bin on the floor.
pub fn bin_drag_pickup(world: &mut World, mob: Entity, dragged: Entity) -> bool {
    if world.get::<PaperBin>(dragged).is_none() || world.get::<TilePos>(dragged).is_none() {
        return false;
    }
    if let Some(inventory) = world.get::<Inventory>(mob).cloned()
        && let Some(hand) = [inventory.active, 1 - inventory.active]
            .into_iter()
            .find(|&h| inventory.hands[h].is_none())
    {
        crate::inventory::pick_up(world, mob, dragged, hand);
    }
    true
}

/// `attack_self`: reading a paper, the four-colour pen's colour, the labeler's switch.
pub(super) fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if world.get::<Paper>(item).is_some() {
        honk(world, item);
        read(world, client, mob, item);
        return true;
    }
    let path = item_path(world, item);
    if path == "/obj/item/pen/fourcolor" {
        let next = world.get::<FourColor>(item).map_or(1, |c| (c.0 + 1) % 4);
        world.entity_mut(item).insert(FourColor(next));
        // `throw_speed++` into red, `--` out of it.
        let speed = match next {
            1 => 1.0,
            2 => -1.0,
            _ => 0.0,
        };
        if let Some(mut dm) = world.get_mut::<ss13_mapload::DmItem>(item) {
            dm.throw_speed += speed;
        }
        let (pen, colour) = (
            crate::chem::name_of(world, item),
            FOUR_COLORS[next as usize].1,
        );
        tell(
            world,
            client,
            Span::Notice,
            format!("{pen} will now write in {colour}."),
        );
        if let Some(mut dm) = world.get_mut::<DmName>(item) {
            dm.desc = format!("It's a fancy four-color ink pen, set to {colour}.");
        }
        crate::balloon::balloon_alert(world, mob, item, "clicked");
        click_sound(world, item, CLICK_SOUND);
        return true;
    }
    if can_click(&path) {
        click_pen(world, mob, item);
        return true;
    }
    if world.get::<Labeler>(item).is_some() {
        toggle_labeler(world, client, mob, item);
        return true;
    }
    false
}

/// `transforming/do_transform` -> `pen/on_transform`: the nib in or out, its sprite
/// (`_retracted` while clicked) and the click.
fn click_pen(world: &mut World, mob: Entity, pen: Entity) {
    let was = world.get::<PenClicked>(pen).copied();
    let clicked = was.is_none();
    let sharpness = match was {
        None => {
            let sharp = world
                .get::<ss13_mapload::DmWounding>(pen)
                .map_or(0, |w| w.sharpness);
            world.entity_mut(pen).insert(PenClicked(sharp));
            0
        }
        Some(PenClicked(sharp)) => {
            world.entity_mut(pen).remove::<PenClicked>();
            sharp
        }
    };
    if let Some(mut wounding) = world.get_mut::<ss13_mapload::DmWounding>(pen) {
        wounding.sharpness = sharpness;
    }
    crate::balloon::balloon_alert(world, mob, pen, "clicked");
    click_sound(world, pen, PEN_CLICK_SOUND);
    if let Some(atom) = world.get::<DmAtom>(pen).cloned() {
        let state = if clicked {
            format!("{}_retracted", atom.icon_state)
        } else {
            atom.icon_state.clone()
        };
        set_icon_state(world, pen, &atom.icon, &state);
    }
}

/// `pen/attack` without force: a prick through `try_inject` (thick clothing on the aimed zone
/// stops it).
// shortcut: the forceless hit still plays its sound and lunge; the sleepy pen's chemicals are
// the uplink's.
pub fn pen_stab(world: &mut World, attacker: Entity, target: Entity, pen: Entity) {
    if !is_under(&item_path(world, pen), PEN) || world.get::<Health>(target).is_none() {
        return;
    }
    let Some(client) = client_of(world, attacker) else {
        return;
    };
    let actor = crate::tools::Actor {
        client,
        mob: attacker,
        item: Some(pen),
    };
    if !crate::chem::try_inject(world, actor, target) {
        return;
    }
    // The sleepy pen's lines of the same `pen/attack` (`crate::antag::syndie_items`).
    let who = crate::chem::name_of(world, target);
    tell(
        world,
        client,
        Span::Warning,
        format!("Вы колете {who} ручкой."),
    );
    crate::tools::tell_mob(world, target, Span::Danger, "Вы чувствуете лёгкий укол!");
}

/// `/datum/atom_skin/cap_pen` subtypes by `preview_name` (sorted, as `reskin_obj` lists them)
/// and `new_icon_state`.
const CAPTAIN_PEN_SKINS: [(&str, &str); 5] = [
    ("Black and Silver", "pen-fountain-b"),
    ("Command Blue", "pen-fountain-cb"),
    ("Gold", "pen-fountain-g"),
    ("Oak", "pen-fountain-o"),
    ("Rosewood", "pen-fountain-r"),
];
const CAPTAIN_PEN: &str = "/obj/item/pen/fountain/captain";

/// The captain's pen still has its `reskinable_item` (one use).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PenReskinned;

/// `reskinable_item/on_click_alt_reskin` of the captain's pen: the skin radial. True when it
/// was a pen that can still be reskinned.
pub(super) fn pen_click_alt(world: &mut World, client: Entity, mob: Entity, pen: Entity) -> bool {
    if !is_under(&item_path(world, pen), CAPTAIN_PEN) || world.get::<PenReskinned>(pen).is_some() {
        return false;
    }
    if !skin_allowed(world, mob, pen) {
        return false;
    }
    let icon = world
        .get::<DmAtom>(pen)
        .map(|a| a.icon.clone())
        .unwrap_or_default();
    let choices = CAPTAIN_PEN_SKINS
        .iter()
        .map(|(name, state)| ss13_tgui::prompt::RadialChoice {
            name: (*name).to_owned(),
            icon: crate::radial::icon_of(world, &icon, state),
        })
        .collect();
    let title = crate::chem::name_of(world, pen);
    if let Some(prompt) = crate::radial::show(
        world,
        crate::radial::RadialMenu {
            client,
            actor: mob,
            anchor: pen,
            title,
            choices,
            require_near: true,
        },
    ) {
        world.entity_mut(prompt).insert(PendingAsk::PenSkin { pen });
    }
    true
}

/// `can_perform_action(parent, NEED_DEXTERITY)` and `check_reskin_menu`: able to act, the pen
/// held or next to the user.
fn skin_allowed(world: &World, mob: Entity, pen: Entity) -> bool {
    let incap = crate::status_effects::incapacitation(world, mob);
    world.get::<crate::health::Stat>(mob) == Some(&crate::health::Stat::Conscious)
        && !incap.incapacitated
        && !incap.hands_blocked
        && (world.get::<Inventory>(mob).is_some_and(|i| i.holds(pen))
            || crate::storage::in_reach(world, mob, pen))
}

/// `set_skin_by_name`: the skin's sprite (and worn state) and `cap_pen/apply`'s description;
/// the option is used up.
pub(super) fn pen_skin_answer(world: &mut World, actor: Entity, pen: Entity, choice: usize) {
    let Some(&(name, state)) = CAPTAIN_PEN_SKINS.get(choice) else {
        return;
    };
    if world.get::<PenReskinned>(pen).is_some() || !skin_allowed(world, actor, pen) {
        return;
    }
    world.entity_mut(pen).insert(PenReskinned);
    if let Some(mut atom) = world.get_mut::<DmAtom>(pen) {
        state.clone_into(&mut atom.icon_state);
    }
    crate::obj_damage::set_icon_state(world, pen, state);
    if let Some(mut dm) = world.get_mut::<ss13_mapload::DmItem>(pen) {
        state.clone_into(&mut dm.worn_icon_state);
    }
    if let Some(mut dm) = world.get_mut::<DmName>(pen) {
        dm.desc = format!("It's an expensive {name} fountain pen. The nib is quite sharp.");
    }
    if let Some(mob) = world.get::<crate::inventory::CarriedBy>(pen).map(|c| c.0) {
        crate::inventory::refresh_look(world, mob);
    }
    if let Some(client) = client_of(world, actor) {
        let what = crate::chem::name_of(world, pen);
        tell(
            world,
            client,
            Span::Info,
            format!("{what} is now skinned as '{name}.'"),
        );
    }
}

/// `playsound(src, file, 30, TRUE, -3)`.
fn click_sound(world: &mut World, source: Entity, file: &str) {
    if let Some(at) = crate::chem::map_pos(world, source) {
        let sound = crate::sound::PlaySound::new(at, file, 30.0, true).extrarange(-3.0);
        crate::sound::playsound(world, sound);
    }
}

/// `examine` -> `ui_interact` of a paper: blind people cannot read it.
pub(super) fn read(world: &mut World, client: Entity, mob: Entity, paper: Entity) {
    // `ui_interact`: not while it burns.
    if world.get::<crate::fire::Burning>(paper).is_some() {
        return;
    }
    if crate::vision::is_blind(world, mob) {
        tell(
            world,
            client,
            Span::Warning,
            "You are blind and can't read anything!",
        );
        return;
    }
    let title = crate::chem::name_of(world, paper);
    // `can_read`'s `READING_CHECK_LITERACY`: `TRAIT_ILLITERATE` (the Illiterate quirk, dyslexia).
    if crate::medical::traumas::illiterate(world, mob) {
        tell(
            world,
            client,
            Span::Warning,
            format!("Вы пытаетесь прочитать {title}, но ничего не понимаете."),
        );
        return;
    }
    world.write_message(ss13_tgui::server::OpenUi::new::<super::PaperSheetUi>(
        client, mob, paper, title,
    ));
}

/// `in_range(user, src)`: on the examiner's tile or next to it (held things are where their
/// holder is); ghosts read from anywhere.
fn in_range_or_ghost(world: &World, examiner: Entity, target: Entity) -> bool {
    world.get::<crate::ghost::Ghost>(examiner).is_some()
        || match (
            crate::chem::map_pos(world, examiner),
            crate::chem::map_pos(world, target),
        ) {
            (Some(a), Some(b)) => a.chebyshev(b).is_some_and(|d| d <= 1),
            _ => false,
        }
}

/// The `examine` lines of papers, paper bins, labelers and labelled things.
pub fn examine_lines(world: &World, examiner: Entity, target: Entity, lines: &mut Vec<Line>) {
    if world.get::<Paper>(target).is_some() {
        let name = crate::chem::name_of(world, target);
        lines.push((
            Span::Notice,
            format!("Alt-click {name} to fold it into a paper plane."),
        ));
        if !in_range_or_ghost(world, examiner, target) {
            lines.push((Span::Warning, "You're too far away to read it!".to_owned()));
        }
    }
    if let Some(bin) = world.get::<PaperBin>(target) {
        lines.push((
            Span::Plain,
            match bin.total {
                0 => "It doesn't contain anything.".to_owned(),
                1 => "It contains one paper.".to_owned(),
                n => format!("It contains {n} papers."),
            },
        ));
    }
    if let Some(labeler) = world.get::<Labeler>(target) {
        lines.push((
            Span::Notice,
            if labeler.labels_left > 0 {
                let s = if labeler.labels_left == 1 { "" } else { "s" };
                format!(
                    "It looks like it could label {} more thing{s}.",
                    labeler.labels_left
                )
            } else {
                "It's out of labels.".to_owned()
            },
        ));
    }
    if world.get::<Labels>(target).is_some_and(|l| !l.0.is_empty()) {
        lines.push((
            Span::Notice,
            "It has a label with some words written on it. Use a hand labeler to remove it."
                .to_owned(),
        ));
    }
    super::office::examine_lines(world, target, lines);
}

/// `paper/examine` -> `ui_interact`: a paper in range opens to read.
pub fn examined(world: &mut World, client: Entity, examiner: Entity, target: Entity) {
    if world.get::<Paper>(target).is_some() && in_range_or_ghost(world, examiner, target) {
        read(world, client, examiner, target);
    }
}

/// tg `item_interaction` of papers, bins and labelers. True when the click was theirs.
pub(super) fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    // `burn_on_item_ignition`: a hot tool on a paper, folder or plane (`try_burn`), or one of
    // those held to a hot thing (`try_hold_burn`).
    if ignite(world, mob, held, target) || ignite(world, mob, target, held) {
        return true;
    }
    if world.get::<Labeler>(target).is_some() && item_path(world, held) == LABELER_REFILL {
        if let Some(mut labeler) = world.get_mut::<Labeler>(target) {
            labeler.labels_left = LABELS;
        }
        world.despawn(held);
        crate::balloon::balloon_alert(world, mob, target, "refilled");
        return true;
    }
    // A paper (or pen, or a sharp tool) into a bin, also a bin clicked on a paper
    // (`paper/item_interaction`).
    if world.get::<PaperBin>(target).is_some() && bin_interaction(world, client, mob, held, target)
    {
        return true;
    }
    if world.get::<PaperBin>(held).is_some() && world.get::<Paper>(target).is_some() {
        bin_interaction(world, client, mob, target, held);
        return true;
    }
    if world.get::<Paper>(target).is_none() {
        return false;
    }
    match writing(world, held) {
        Some(Writing::Pen(_)) => {
            if can_write(world, client, mob, held) {
                start_writing(world, client, mob, target, held);
            }
            true
        }
        Some(Writing::Stamp { state, icon }) => {
            stamp(world, client, mob, held, target, &state, &icon);
            true
        }
        None => false,
    }
}

/// `mob/can_write(tool)` (and the window a blind writer cannot open): literate, light to write
/// by (or night vision), gravity for a pen that needs it. Feedback when not.
pub(super) fn can_write(world: &mut World, client: Entity, mob: Entity, tool: Entity) -> bool {
    if crate::vision::is_blind(world, mob) {
        tell(world, client, Span::Warning, "You can't see to write!");
        return false;
    }
    if crate::medical::traumas::illiterate(world, mob) {
        tell(
            world,
            client,
            Span::Warning,
            "Вы пытаетесь писать, но вы же не умеете писать!",
        );
        return false;
    }
    // `has_light_nearby() || has_nightvision()`.
    let lit = crate::chem::map_pos(world, mob).is_none_or(|pos| {
        crate::antag::nightmare::is_lit(crate::botany::lumcount(world, pos), LIGHTING_TILE_IS_DARK)
    });
    let cutoff = crate::vision::worn_vision(world, mob).cutoff;
    let night_vision =
        (cutoff[0] + cutoff[1] + cutoff[2]) / 3.0 * 100.0 >= LIGHTING_NIGHTVISION_THRESHOLD;
    if !lit && !night_vision {
        tell(
            world,
            client,
            Span::Warning,
            "Здесь слишком темно для письма!",
        );
        return false;
    }
    let path = item_path(world, tool);
    if requires_gravity(&path) && !crate::modsuit::supply::has_gravity(world, mob) {
        let name = crate::chem::name_of(world, tool);
        tell(
            world,
            client,
            Span::Warning,
            format!("Вы пытаетесь писать с помощью {name}, но нужна гравитация!"),
        );
        return false;
    }
    true
}

/// A pen's `requires_gravity`: not the fountain pens or the charcoal stylus.
fn requires_gravity(path: &str) -> bool {
    is_under(path, PEN)
        && !is_under(path, "/obj/item/pen/fountain")
        && !is_under(path, "/obj/item/pen/charcoal")
}

/// A pen on a paper: where to write when it has empty fields, else what.
pub(super) fn start_writing(
    world: &mut World,
    client: Entity,
    mob: Entity,
    paper: Entity,
    pen: Entity,
) {
    let Some(sheet) = world.get::<Paper>(paper).cloned() else {
        return;
    };
    if sheet.total_length() >= MAX_PAPER_LENGTH {
        tell(world, client, Span::Warning, "This sheet of paper is full!");
        return;
    }
    let fields = sheet.open_fields();
    if fields.is_empty() {
        ask_text(world, client, mob, paper, pen, None);
        return;
    }
    // tgui's write buttons: the end of the document, then each field after the text before it;
    // a field with an `autofill_type` also fills itself (BandaStation's right click on it).
    let mut items = vec!["Write at the end".to_owned()];
    let mut spots = Vec::new();
    for (n, &(input, id)) in fields.iter().enumerate() {
        let text = &sheet.inputs[input];
        let range = text.fields().get(id - 1).cloned();
        let before = range
            .as_ref()
            .map(|r| super::plain_text(&text.raw_text[..r.start]))
            .unwrap_or_default();
        let context: String = {
            let chars: Vec<char> = before.trim_end().chars().collect();
            chars[chars.len().saturating_sub(24)..].iter().collect()
        };
        let label = format!("Field {}: {}", n + 1, context.trim());
        items.push(label.clone());
        let count = text.fields().len();
        spots.push(WriteSpot {
            input,
            id,
            count,
            autofill: None,
        });
        let autofill = range
            .and_then(|r| autofill_key(&text.raw_text[r]).map(str::to_owned))
            .filter(|key| super::blanks::replacement_name(key).is_some());
        if let Some(key) = autofill {
            let name = super::blanks::replacement_name(&key).unwrap_or_default();
            items.push(format!("{label} (автозаполнение: {name})"));
            spots.push(WriteSpot {
                input,
                id,
                count,
                autofill: Some(key),
            });
        }
    }
    let title = crate::chem::name_of(world, paper);
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            title,
            "Where would you like to write?",
            PromptKind::List {
                items,
                default: None,
            },
        ),
    );
    world.entity_mut(prompt).insert(PendingAsk::WriteWhere {
        paper,
        pen,
        fields: spots,
    });
}

/// One write button of [`start_writing`]: field `id` of input `input` (which had `count`
/// fields then), or its autofill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WriteSpot {
    input: usize,
    id: usize,
    count: usize,
    autofill: Option<String>,
}

/// The `autofill_type` of an `[input_field autofill_type=word]` key.
fn autofill_key(key: &str) -> Option<&str> {
    key.strip_prefix("[input_field")?
        .trim_start()
        .strip_prefix("autofill_type=")?
        .strip_suffix(']')
}

/// The text prompt for the end of `paper` or one of its fields (`(input, id, fields then)`).
fn ask_text(
    world: &mut World,
    client: Entity,
    mob: Entity,
    paper: Entity,
    pen: Entity,
    field: Option<(usize, usize, usize)>,
) {
    let used = world.get::<Paper>(paper).map_or(0, Paper::total_length);
    if used >= MAX_PAPER_LENGTH {
        return;
    }
    let title = crate::chem::name_of(world, paper);
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            title,
            "What would you like to write?",
            PromptKind::Text {
                default: String::new(),
                max_length: (MAX_PAPER_LENGTH - used) as u32,
                multiline: field.is_none(),
            },
        ),
    );
    world
        .entity_mut(prompt)
        .insert(PendingAsk::Write { paper, pen, field });
}

/// The chosen place (0 = the end), checked again: the pen and paper still at hand. An
/// autofill writes the user's value into its field at once.
pub(super) fn where_answer(
    world: &mut World,
    actor: Entity,
    paper: Entity,
    pen: Entity,
    fields: &[WriteSpot],
    choice: usize,
) {
    let Some(client) = client_of(world, actor) else {
        return;
    };
    if !pen_at_hand(world, actor, pen) || !reachable(world, actor, paper) {
        return;
    }
    let Some(i) = choice.checked_sub(1) else {
        ask_text(world, client, actor, paper, pen, None);
        return;
    };
    let Some(spot) = fields.get(i).cloned() else {
        return;
    };
    match spot.autofill {
        Some(key) => {
            if !can_write(world, client, actor, pen) {
                return;
            }
            let Some(value) = super::blanks::replacement(world, Some(actor), &key) else {
                return;
            };
            let field = Some((spot.input, spot.id, spot.count));
            write_text(world, client, paper, pen, field, value);
        }
        None => {
            let count = world
                .get::<Paper>(paper)
                .and_then(|p| p.inputs.get(spot.input))
                .map_or(0, |t| t.fields().len());
            let field = Some((spot.input, spot.id, count));
            ask_text(world, client, actor, paper, pen, field);
        }
    }
}

/// The pen in the active hand, or the pen of a clipboard held or in reach (tg `ui_act` writes
/// with `clipboard.pen` unless a stamp is held).
pub(super) fn pen_at_hand(world: &World, actor: Entity, pen: Entity) -> bool {
    let Some(inventory) = world.get::<Inventory>(actor) else {
        return false;
    };
    if inventory.active_item() == Some(pen) {
        return true;
    }
    let Some(board) = world.get::<crate::storage::StoredIn>(pen).map(|s| s.0) else {
        return false;
    };
    world
        .get::<super::office::Clipboard>(board)
        .is_some_and(|c| c.pen == Some(pen))
        && reachable(world, actor, board)
}

/// The prompt's text onto the paper (`ui_act("add_text")`) or into one of its fields, checked
/// again: the pen still at hand, the paper in reach, the length, the field still there (filling
/// another one renumbers them, so a changed count refuses).
pub(super) fn write_answer(
    world: &mut World,
    actor: Entity,
    paper: Entity,
    pen: Entity,
    field: Option<(usize, usize, usize)>,
    text: &str,
) {
    let Some(client) = client_of(world, actor) else {
        return;
    };
    if !pen_at_hand(world, actor, pen)
        || !reachable(world, actor, paper)
        || !can_write(world, client, actor, pen)
    {
        return;
    }
    if text.trim().is_empty() {
        tell(
            world,
            client,
            Span::Warning,
            "You forgot to write anything!",
        );
        return;
    }
    // BandaStation's `parseReplacements` of what was typed: the writer's `[name]`, `[sign]`, ...
    let text = super::blanks::replace_text_keys(text, |key| {
        super::blanks::replacement(world, Some(actor), key)
    });
    write_text(world, client, paper, pen, field, text);
}

/// `ui_act("add_text")` after its checks: the text in the pen's look onto the paper or into one
/// of its fields (the field still there: filling another one renumbers them, so a changed count
/// refuses), within `MAX_PAPER_LENGTH`.
fn write_text(
    world: &mut World,
    client: Entity,
    paper: Entity,
    pen: Entity,
    field: Option<(usize, usize, usize)>,
    text: String,
) {
    let Some(Writing::Pen(mut line)) = writing(world, pen) else {
        return;
    };
    let used = world.get::<Paper>(paper).map_or(0, Paper::total_length);
    if used + text.chars().count() > MAX_PAPER_LENGTH {
        return;
    }
    line.raw_text = text;
    let written = match (world.get_mut::<Paper>(paper), field) {
        (Some(mut state), None) => {
            state.inputs.push(line);
            true
        }
        (Some(mut state), Some((input, id, count))) => state
            .inputs
            .get_mut(input)
            .filter(|t| t.fields().len() == count)
            .is_some_and(|t| t.fill_field(id, line)),
        (None, _) => false,
    };
    if !written {
        return;
    }
    if let Some(pos) = crate::chem::map_pos(world, paper) {
        let sound = crate::sound::PlaySound::new(pos, "writing_pen", 50.0, true)
            .extrarange(crate::sound::SHORT_RANGE_SOUND_EXTRARANGE)
            .falloff_exponent(crate::sound::SOUND_FALLOFF_EXPONENT + 3.0)
            .ignore_walls(false);
        crate::sound::playsound(world, sound);
    }
    tell(
        world,
        client,
        Span::Plain,
        "You have added to your paper masterpiece!",
    );
    refresh_paper_look(world, paper);
    refresh_windows(world, paper);
}

/// Held by `mob` or adjacent to it, or inside a clipboard or folder that is (tg
/// `IsContainedAtomAccessible`).
pub(super) fn reachable(world: &World, mob: Entity, item: Entity) -> bool {
    let near = |e: Entity| {
        world.get::<Inventory>(mob).is_some_and(|i| i.holds(e))
            || crate::storage::in_reach(world, mob, e)
    };
    if near(item) {
        return true;
    }
    world
        .get::<crate::storage::StoredIn>(item)
        .map(|s| s.0)
        .is_some_and(|holder| super::office::is_paper_holder(world, holder) && near(holder))
}

/// `ui_act("add_stamp")` / the blind stamp of `item_interaction`.
pub(super) fn stamp(
    world: &mut World,
    client: Entity,
    mob: Entity,
    tool: Entity,
    paper: Entity,
    state: &str,
    icon: &str,
) {
    if world
        .get::<Paper>(paper)
        .is_some_and(|p| p.stamps.len() >= MAX_PAPER_STAMPS)
    {
        tell(
            world,
            client,
            Span::Warning,
            "There is nowhere else you can stamp!",
        );
        return;
    }
    let tool_name = crate::chem::name_of(world, tool);
    let overlay = world
        .get_resource::<ss13_mapload::IconIndex>()
        .and_then(|i| i.get(icon, &format!("paper_{state}")));
    let draw = match world.get_mut::<Paper>(paper) {
        Some(mut sheet) => {
            sheet.stamps.push(tool_name.clone());
            let draw = sheet.stamp_cache.len() <= MAX_PAPER_STAMPS_OVERLAYS;
            if draw {
                sheet.stamp_cache.push(state.to_owned());
            }
            draw
        }
        None => return,
    };
    if draw && let Some(id) = overlay {
        // `stamp_overlay.pixel_w = rand(-2, 2)`, `pixel_z = rand(-3, 2)`.
        let offset = world
            .get_resource_mut::<crate::combat::CombatRng>()
            .map_or([0, 0], |mut rng| {
                [rng.range(0, 4) as i16 - 2, rng.range(0, 5) as i16 - 3]
            });
        let mut stamp = ss13_shared::Overlay::new(id);
        stamp.pixel_offset = offset;
        if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(paper) {
            look.overlays.push(stamp);
        }
    }
    let (user, what) = (
        crate::chem::name_of(world, mob),
        crate::chem::name_of(world, paper),
    );
    say_around(
        world,
        paper,
        Span::Notice,
        format!("{user} stamps {what} with {tool_name}!"),
        &[(mob, format!("You stamp {what} with {tool_name}!"))],
    );
    sound_at(world, paper, STAMP_SOUND, 50.0, true);
    refresh_windows(world, paper);
}

/// `paper_bin/item_interaction`: a stack at the overlay limit collapses; a paper goes in (not
/// carbon paper into a natural bundle), a pen when it has none, a sharp tool cuts a bundle's
/// cable. True when the click was the bin's.
fn bin_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    bin: Entity,
) -> bool {
    // `bundlenatural/item_interaction` before the bin's own.
    if is_under(&item_path(world, bin), BUNDLE) {
        if is_under(&item_path(world, held), CARBON) {
            let what = crate::chem::name_of(world, held);
            let into = crate::chem::name_of(world, bin);
            tell(
                world,
                client,
                Span::Warning,
                format!("{what} won't fit into {into}."),
            );
            return true;
        }
        if crate::medical::surgery::ToolInfo::read(world, Some(held)).sharpness != 0 {
            let actor = crate::tools::Actor {
                client,
                mob,
                item: Some(held),
            };
            crate::tools::use_tool(
                world,
                actor,
                bin,
                BUNDLE_SLICE_DS,
                0,
                crate::construction::Job::Paperwork(PaperworkJob::SliceBundle),
            );
            return true;
        }
    }
    if at_overlay_limit(world, bin) {
        dump_bin(world, bin, true);
        return true;
    }
    if world.get::<Paper>(held).is_some() {
        insert_into_bin(world, client, held, bin);
        return true;
    }
    if is_under(&item_path(world, held), PEN)
        && world.get::<PaperBin>(bin).is_some_and(|b| b.pen.is_none())
    {
        let (what, into) = (
            crate::chem::name_of(world, held),
            crate::chem::name_of(world, bin),
        );
        crate::storage::put_inside(world, held, bin);
        if let Some(mut state) = world.get_mut::<PaperBin>(bin) {
            state.pen = Some(held);
        }
        tell(
            world,
            client,
            Span::Notice,
            format!("You put {what} in {into}."),
        );
        refresh_bin_look(world, bin);
        return true;
    }
    false
}

/// The paperwork items' timed steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaperworkJob {
    /// A sharp tool cuts a natural bundle's cable (`use_tool(src, user, 1 SECONDS)`).
    SliceBundle,
}

/// The job's effect once the `do_after` ends.
pub fn complete(world: &mut World, mob: Entity, action: &crate::tools::DoAfter, job: PaperworkJob) {
    let PaperworkJob::SliceBundle = job;
    let bundle = action.target;
    if world.get::<PaperBin>(bundle).is_none() {
        return;
    }
    if let Some(client) = client_of(world, mob) {
        let name = crate::chem::name_of(world, bundle);
        tell(
            world,
            client,
            Span::Notice,
            format!("You slice the cable from {name}."),
        );
    }
    dump_bin(world, bundle, false);
}

/// `paper_bin/item_interaction` with a paper.
fn insert_into_bin(world: &mut World, client: Entity, paper: Entity, bin: Entity) {
    let what = crate::chem::name_of(world, paper);
    let where_ = crate::chem::name_of(world, bin);
    crate::storage::put_inside(world, paper, bin);
    if let Some(mut state) = world.get_mut::<PaperBin>(bin) {
        state.stack.push(paper);
        state.total += 1;
    }
    tell(
        world,
        client,
        Span::Notice,
        format!("You put {what} in {where_}."),
    );
    refresh_bin_look(world, bin);
}

/// `paper_bin/attack_hand`: a stack at the overlay limit collapses; the pen first, else the top
/// sheet into the hand; an emptied natural bundle comes apart. True when `bin` is a bin.
pub(super) fn take_from_bin(world: &mut World, client: Entity, mob: Entity, bin: Entity) -> bool {
    let Some(state) = world.get::<PaperBin>(bin).cloned() else {
        return false;
    };
    if at_overlay_limit(world, bin) {
        dump_bin(world, bin, true);
        return true;
    }
    let where_ = crate::chem::name_of(world, bin);
    let Some(pos) = crate::chem::map_pos(world, mob) else {
        return true;
    };
    let taken = if let Some(pen) = state.pen.filter(|&p| world.get_entity(p).is_ok()) {
        if let Some(mut s) = world.get_mut::<PaperBin>(bin) {
            s.pen = None;
        }
        Some(pen)
    } else if state.total > 0 {
        let mut stack = state.stack.clone();
        let paper = match stack.pop().filter(|&p| world.get_entity(p).is_ok()) {
            Some(p) => Some(p),
            None => {
                let kind = bin_paper_type(&item_path(world, bin));
                generate_paper(world, kind, pos)
            }
        };
        if let Some(mut s) = world.get_mut::<PaperBin>(bin) {
            s.total -= 1;
            s.stack = stack;
        }
        paper
    } else {
        tell(world, client, Span::Warning, format!("{where_} is empty!"));
        None
    };
    if let Some(item) = taken
        && let Some(inventory) = world.get::<Inventory>(mob).cloned()
    {
        crate::forensics::server::add_fingerprint(world, item, mob, false);
        crate::storage::put_in_hands(world, mob, &inventory, item);
        let what = crate::chem::name_of(world, item);
        tell(
            world,
            client,
            Span::Notice,
            format!("You take {what} out of {where_}."),
        );
    }
    crate::forensics::server::add_fingerprint(world, bin, mob, false);
    refresh_bin_look(world, bin);
    // `bundlenatural/attack_hand`: no paper left, it comes apart.
    if is_under(&item_path(world, bin), BUNDLE)
        && world.get::<PaperBin>(bin).is_some_and(|b| b.total == 0)
    {
        dump_bin(world, bin, false);
    }
    true
}

/// `hand_labeler/interact`: on asks for the text.
fn toggle_labeler(world: &mut World, client: Entity, mob: Entity, labeler: Entity) {
    let (on, label) = match world.get_mut::<Labeler>(labeler) {
        Some(mut state) => {
            state.on = !state.on;
            (state.on, state.label.clone())
        }
        None => return,
    };
    if let Some(atom) = world.get::<DmAtom>(labeler).cloned() {
        set_icon_state(
            world,
            labeler,
            &atom.icon,
            if on { "labeler1" } else { "labeler0" },
        );
    }
    let name = crate::chem::name_of(world, labeler);
    if !on {
        tell(world, client, Span::Notice, format!("You turn off {name}."));
        return;
    }
    tell(world, client, Span::Notice, format!("You turn on {name}."));
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Set Label",
            "Label text",
            PromptKind::Text {
                default: label,
                max_length: MAX_NAME_LEN,
                multiline: false,
            },
        ),
    );
    world
        .entity_mut(prompt)
        .insert(PendingAsk::Label { labeler });
}

/// The label text, checked again: the labeler still held.
pub(super) fn label_answer(world: &mut World, actor: Entity, labeler: Entity, text: &str) {
    let Some(client) = client_of(world, actor) else {
        return;
    };
    let held = world
        .get::<Inventory>(actor)
        .is_some_and(|i| i.holds(labeler));
    // `reject_bad_text`: no control characters.
    let text = text.trim();
    if !held || text.is_empty() || text.chars().any(char::is_control) {
        tell(world, client, Span::Warning, "Invalid text!");
        return;
    }
    if let Some(mut state) = world.get_mut::<Labeler>(labeler) {
        state.label = text.to_owned();
    }
    tell(
        world,
        client,
        Span::Notice,
        format!("You set the text to '{text}'."),
    );
}

/// The papers, folders and planes (`AddElement(/datum/element/burn_on_item_ignition)`).
fn burns_by_item(world: &World, e: Entity) -> bool {
    world.get::<Paper>(e).is_some()
        || world.get::<super::office::Folder>(e).is_some()
        || world.get::<super::office::PaperPlane>(e).is_some()
}

/// `burn_on_item_ignition/try_burn` of `source` with `tool`: a flammable thing not burning yet
/// leaves the user's hands, the tool's ignition line goes round, and it catches fire
/// (`fire_act(tool.get_temperature())`); a paper's windows close (`COMSIG_ATOM_IGNITED_BY_ITEM`).
/// True when it was lit.
// shortcut: no clumsy self-ignition (no clumsy trait yet); upgrade with the trait.
fn ignite(world: &mut World, mob: Entity, tool: Entity, source: Entity) -> bool {
    if !burns_by_item(world, source) || world.get::<crate::fire::Burning>(source).is_some() {
        return false;
    }
    let flags = world
        .get::<ss13_mapload::DmItem>(source)
        .map_or(0, |i| i.resistance_flags);
    if flags & crate::fire::FLAMMABLE == 0 || flags & crate::fire::FIRE_PROOF != 0 {
        return false;
    }
    let (user, what) = (
        crate::chem::name_of(world, mob),
        crate::chem::name_of(world, source),
    );
    let Some(line) = crate::smoking::ignition_text(world, tool, &user, &what) else {
        return false;
    };
    if world.get::<Inventory>(mob).is_some_and(|i| i.holds(source))
        && let Some(at) = crate::chem::map_pos(world, mob)
    {
        crate::inventory::put_down(world, source, at);
        crate::forensics::server::add_fingerprint(world, source, mob, false);
    }
    say_around(world, source, Span::Notice, line, &[]);
    let heat = crate::medical::surgery::ToolInfo::read(world, Some(tool)).temperature;
    item_fire_act(world, source, f64::from(heat));
    close_windows(world, source);
    true
}

/// `/obj/fire_act` of a flammable paper, folder or plane: `0.02 * temperature` fire damage (at
/// most 20), then it burns (`/datum/component/burning`) to ash.
fn item_fire_act(world: &mut World, item: Entity, temperature: f64) {
    let potential = (0.02 * temperature) as f32;
    if potential > 0.0 {
        crate::fire::fire_damage(world, item, potential.min(20.0));
    }
    if world.get_entity(item).is_ok() {
        crate::fire::set_burning(world, item);
    }
}

/// `custom_fire_overlay()` of papers (`paper_onfire_overlay`) and planes (`paperplane_onfire`).
pub fn custom_fire_overlay(world: &World, thing: Entity) -> Option<(&'static str, &'static str)> {
    if world.get::<Paper>(thing).is_some() {
        Some((BUREAUCRACY_DMI, "paper_onfire_overlay"))
    } else if world.get::<super::office::PaperPlane>(thing).is_some() {
        Some((BUREAUCRACY_DMI, "paperplane_onfire"))
    } else {
        None
    }
}

/// `SStgui.close_uis(src)`.
fn close_windows(world: &mut World, source: Entity) {
    let mut windows = world.query::<&mut ss13_tgui::server::UiWindow>();
    for mut window in windows.iter_mut(world) {
        if window.source == source {
            window.cap_status(ss13_tgui::UiStatus::Close);
        }
    }
}

/// `fire_act` of the paperwork things in a hotspot: a paper bin's sheets burn away (a natural
/// bundle with them); flammable papers, folders and planes catch fire. True when it was one.
pub fn fire_act(world: &mut World, thing: Entity, temperature: f64) -> bool {
    if let Some(bin) = world.get::<PaperBin>(thing).cloned() {
        // `bundlenatural/fire_act`: `qdel(src)`, with what is in it.
        if is_under(&item_path(world, thing), BUNDLE) {
            for e in bin.stack.into_iter().chain(bin.pen) {
                if world.get_entity(e).is_ok() {
                    world.despawn(e);
                }
            }
            world.despawn(thing);
            return true;
        }
        if bin.total > 0 {
            for paper in bin.stack {
                if world.get_entity(paper).is_ok() {
                    world.despawn(paper);
                }
            }
            if let Some(mut state) = world.get_mut::<PaperBin>(thing) {
                state.total = 0;
                state.stack.clear();
            }
            refresh_bin_look(world, thing);
        }
        return true;
    }
    if !burns_by_item(world, thing) {
        return false;
    }
    let flags = world
        .get::<ss13_mapload::DmItem>(thing)
        .map_or(0, |i| i.resistance_flags);
    if flags & crate::fire::FLAMMABLE != 0 && flags & crate::fire::FIRE_PROOF == 0 {
        item_fire_act(world, thing, temperature);
    }
    true
}

/// A world click with a held labeler: a labelled target's labels take it first (their
/// `interacted_with`: renamed by a labeler that is on, peeled off by one that is off), else an
/// on labeler sticks a new label where the cursor was (`interact_with_atom`). True when the
/// click was the labeler's.
pub(super) fn labeler_click(
    world: &mut World,
    mob: Entity,
    labeler: Entity,
    target: Entity,
    pixel: Option<[i8; 2]>,
) -> bool {
    let Some(state) = world.get::<Labeler>(labeler).cloned() else {
        return false;
    };
    if world.get::<Labels>(target).is_some_and(|l| !l.0.is_empty()) {
        relabel(world, mob, labeler, &state, target);
        return true;
    }
    if !state.on {
        return false;
    }
    apply_label(world, mob, labeler, target, pixel);
    true
}

/// The labels' `interacted_with`.
fn relabel(world: &mut World, mob: Entity, labeler: Entity, state: &Labeler, target: Entity) {
    let Some(labels) = world.get::<Labels>(target).cloned() else {
        return;
    };
    if !state.on {
        sound_at(world, target, PEEL_SOUND, 20.0, true);
        crate::balloon::balloon_alert(world, mob, target, "label removed");
        for label in &labels.0 {
            remove_label(world, target, label);
        }
        world.entity_mut(target).remove::<Labels>();
        return;
    }
    if state.label.is_empty() {
        crate::balloon::balloon_alert(world, mob, labeler, "no text set!");
        return;
    }
    if labels.0.iter().all(|l| l.text == state.label) {
        crate::balloon::balloon_alert(world, mob, target, "already labelled!");
        return;
    }
    let mut bare = crate::chem::name_of(world, target);
    for label in &labels.0 {
        bare = strip_label(&bare, &label.text);
    }
    if bare.chars().count() + state.label.chars().count() > MAX_LABEL_LEN {
        crate::balloon::balloon_alert(world, mob, target, "label too long!");
        return;
    }
    // `update_label_name`: each label off the name, renamed, back on.
    let mut renamed = labels.clone();
    for label in &mut renamed.0 {
        let name = strip_label(&crate::chem::name_of(world, target), &label.text);
        label.text.clone_from(&state.label);
        super::server::set_name(world, target, &format!("{name} ({})", label.text));
    }
    world.entity_mut(target).insert(renamed);
    sound_at(world, target, LABEL_SOUND, 20.0, true);
    crate::balloon::balloon_alert(world, mob, target, "label renamed");
}

/// `remove_label`: `(label)` out of the name wherever it is, the ends trimmed; its sticker
/// overlay off.
fn remove_label(world: &mut World, target: Entity, label: &StuckLabel) {
    let name = strip_label(&crate::chem::name_of(world, target), &label.text);
    super::server::set_name(world, target, &name);
    if let Some(overlay) = &label.overlay
        && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(target)
        && let Some(i) = look.overlays.iter().position(|o| o == overlay)
    {
        look.overlays.remove(i);
    }
}

fn strip_label(name: &str, text: &str) -> String {
    name.replace(&format!("({text})"), "").trim().to_owned()
}

/// The sticker component's `on_clean` -> the label's `on_peel`: washing takes the labels off.
/// True when there were any.
pub fn labels_clean_act(world: &mut World, target: Entity) -> bool {
    let Some(labels) = world.get::<Labels>(target).cloned() else {
        return false;
    };
    world.entity_mut(target).remove::<Labels>();
    for label in &labels.0 {
        remove_label(world, target, label);
    }
    !labels.0.is_empty()
}

/// `apply_label`: a `/obj/item/label` stuck on (`stick_to_atom` at the cursor): ` (label)` after
/// the target's name and the label's sprite.
fn apply_label(
    world: &mut World,
    mob: Entity,
    labeler: Entity,
    target: Entity,
    pixel: Option<[i8; 2]>,
) {
    let Some(state) = world.get::<Labeler>(labeler).cloned() else {
        return;
    };
    // `hand_labeler/borg/apply_label`: only a cyborg uses it.
    let borg = is_under(&item_path(world, labeler), BORG_LABELER);
    if borg && world.get::<crate::silicon::cyborg::Cyborg>(mob).is_none() {
        return;
    }
    if state.labels_left == 0 {
        crate::balloon::balloon_alert(world, mob, labeler, "no labels left!");
        return;
    }
    if state.label.is_empty() {
        crate::balloon::balloon_alert(world, mob, labeler, "no text set!");
        return;
    }
    let name = crate::chem::name_of(world, target);
    if name.chars().count() + state.label.chars().count() > MAX_LABEL_LEN {
        crate::balloon::balloon_alert(world, mob, labeler, "label too long!");
        return;
    }
    if world.get::<Health>(target).is_some() {
        crate::balloon::balloon_alert(world, mob, target, "can't label!");
        return;
    }
    crate::balloon::balloon_alert_to_viewers(world, target, "labelled", None, &[]);
    let user = crate::chem::name_of(world, mob);
    say_around(
        world,
        target,
        Span::Notice,
        format!("{user} labels {name} with \"{}\".", state.label),
        &[(mob, format!("You label {name} with \"{}\".", state.label))],
    );
    // The sticker component's overlay where the cursor was, in the target's own frame.
    let overlay = world
        .get_resource::<ss13_mapload::IconIndex>()
        .and_then(|i| i.get(STICKERS_DMI, "label"))
        .map(|id| {
            let base = world
                .get::<ss13_shared::Appearance>(target)
                .map_or([0, 0], |a| a.pixel_offset);
            let [x, y] = pixel.map_or([0, 0], |[x, y]| [i16::from(x), i16::from(y)]);
            let mut overlay = ss13_shared::Overlay::new(id);
            overlay.pixel_offset = [(x - base[0]).clamp(-16, 16), (y - base[1]).clamp(-16, 16)];
            overlay
        });
    if let Some(overlay) = &overlay
        && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(target)
    {
        look.overlays.push(overlay.clone());
    }
    super::server::set_name(world, target, &format!("{name} ({})", state.label));
    let label = StuckLabel {
        text: state.label.clone(),
        overlay,
    };
    match world.get_mut::<Labels>(target) {
        Some(mut labels) => labels.0.push(label),
        None => {
            world.entity_mut(target).insert(Labels(vec![label]));
        }
    }
    sound_at(world, target, LABEL_SOUND, 20.0, true);
    if let Some(mut s) = world.get_mut::<Labeler>(labeler) {
        s.labels_left -= 1;
    }
    // The cyborg's roll refills from its cell, `BORG_LABEL_COST` a label (none taken from a
    // cell that cannot pay: `cell.use` fails).
    if borg {
        let used = world
            .get::<Labeler>(labeler)
            .map_or(0, |l| LABELS - l.labels_left);
        if let Some(mut l) = world.get_mut::<Labeler>(labeler) {
            l.labels_left = LABELS;
        }
        let cost = f64::from(used) * BORG_LABEL_COST;
        if let Some(mut cyborg) = world.get_mut::<crate::silicon::cyborg::Cyborg>(mob)
            && cyborg.charge >= cost
        {
            cyborg.charge -= cost;
        }
    }
}
