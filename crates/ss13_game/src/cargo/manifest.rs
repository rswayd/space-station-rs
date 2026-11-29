//! Shipping manifests and requisition forms (server), after tg `code/modules/cargo/order.dm`
//! (`generateManifest`, `generateRequisition`, the console's "send" requisition) and
//! `exports/manifest.dm`.
//!
//! - A manifest is printed into its crate (attached to a crate: `crate::closets` tears it off
//!   on the first empty-hand click and drops it on opening). Unless the order's manifest cannot
//!   fail, it rolls `MANIFEST_ERROR_CHANCE` (5%) each: a wrong station name (only past
//!   `STATION_RENAME_TIME_LIMIT`), else-or listed contents left out or contents missing from the
//!   crate; secure crates, large crates and goody cases are immune to the content errors their
//!   trait names.
//! - Sold on the supply shuttle a stamped manifest pays or fines (`/datum/export/manifest_*`):
//!   approved and correct +12% of the order (max 120), denied and wrong the order back +24%
//!   (max 240), approved and wrong or denied and correct -48% (max 480). Unstamped ones sell as
//!   any paper.

use bevy::prelude::*;
use ss13_mapload::cargo::ExportDef;
use ss13_mapload::spawner::Rng;
use ss13_mapload::{DmName, DmObj, MapSeed};
use ss13_net::server::Networked;
use ss13_shared::TilePos;

use super::economy::Economy;
use super::export::{ExportReport, Exports};
use super::supply::{SupplyOrder, SupplyPacks, spawn_template};
use crate::closets::Closet;
use crate::obj_damage::is_under;
use crate::storage::{Stored, StoredIn};

/// `MANIFEST_ERROR_CHANCE`.
const ERROR_CHANCE: f32 = 5.0;
/// `MANIFEST_ERROR_NAME`, `MANIFEST_ERROR_CONTENTS`, `MANIFEST_ERROR_ITEM`.
pub const ERROR_NAME: u8 = 1 << 0;
pub const ERROR_CONTENTS: u8 = 1 << 1;
pub const ERROR_ITEM: u8 = 1 << 2;
/// `STATION_RENAME_TIME_LIMIT`, seconds.
const STATION_RENAME_TIME_LIMIT: f64 = 300.0;
/// `MANIFEST_HANDLING_RATE`, `MAX_HANDLING_CHARGE` (`CARGO_CRATE_VALUE * 0.6`).
const HANDLING_RATE: f64 = 0.12;
const MAX_HANDLING_CHARGE: f64 = super::supply::CARGO_CRATE_VALUE * 0.6;
pub const REQUISITION: &str = ss13_mapload::cargo::REQUISITION_PAPER;
/// The console's requisition `color`.
const REQUISITION_COLOR: [u8; 4] = [0x9e, 0xf5, 0xff, 0xff];
/// `TRAIT_NO_MISSING_ITEM_ERROR` (large and secure crates, goody cases) and
/// `TRAIT_NO_MANIFEST_CONTENTS_ERROR` (secure crates, goody cases).
const NO_ITEM_ERROR: [&str; 3] = [
    "/obj/structure/closet/crate/large",
    "/obj/structure/closet/crate/secure",
    ss13_mapload::cargo::GOODY_CASE,
];
const NO_CONTENTS_ERROR: [&str; 2] = [
    "/obj/structure/closet/crate/secure",
    ss13_mapload::cargo::GOODY_CASE,
];

/// `/obj/item/paper/fluff/jobs/cargo/manifest` vars.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub order_cost: i64,
    /// `MANIFEST_ERROR_*` bits.
    pub errors: u8,
}

/// The four `/datum/export/manifest_*` in tg's order: (id, unit name).
pub const EXPORTS: [(&str, &str); 4] = [
    ("/datum/export/manifest_correct", "approved manifest"),
    (
        "/datum/export/manifest_error_denied",
        "correctly denied manifest",
    ),
    (
        "/datum/export/manifest_error",
        "erroneously approved manifest",
    ),
    (
        "/datum/export/manifest_correct_denied",
        "erroneously denied manifest",
    ),
];

/// The report lines of the manifest exports (their value is [`sale`]'s, never found by type).
pub fn export_defs() -> Vec<ExportDef> {
    EXPORTS
        .iter()
        .map(|(id, unit)| ExportDef {
            id: (*id).into(),
            unit_name: (*unit).into(),
            message: String::new(),
            cost: 1.0,
            k_elasticity: 0.0,
            k_hit_percentile: 0.0,
            k_recovery_secs: 0.0,
            amount_report_multiplier: 1.0,
            include_subtypes: true,
            export_types: Vec::new(),
            exclude_types: Vec::new(),
            amount: ss13_mapload::cargo::ExportAmount::One,
        })
        .collect()
}

/// Which manifest export applies and its base value (`applies_to`, `get_base_cost`): `None`
/// for an unstamped manifest.
pub fn sale(manifest: &Manifest, stamps: &[String]) -> Option<(usize, f64)> {
    let denied = stamps.iter().any(|s| s == "stamp-deny");
    let approved = !stamps.is_empty() && !denied;
    let cost = manifest.order_cost as f64;
    let wrong = manifest.errors != 0;
    let (index, value) = match (approved, denied, wrong) {
        (true, _, false) => (0, (cost * HANDLING_RATE).min(MAX_HANDLING_CHARGE)),
        (_, true, true) => (
            1,
            cost + (cost * HANDLING_RATE * 2.0).min(MAX_HANDLING_CHARGE * 2.0),
        ),
        (true, _, true) => (
            2,
            -(cost * HANDLING_RATE * 4.0).min(MAX_HANDLING_CHARGE * 4.0),
        ),
        (_, true, false) => (
            3,
            -(cost * HANDLING_RATE * 4.0).min(MAX_HANDLING_CHARGE * 4.0),
        ),
        _ => return None,
    };
    Some((index, value))
}

/// `get_cost`: tripled while boosted, `ROUND_UP`.
fn final_cost(base: f64, boosted: bool) -> i64 {
    let cost = if boosted {
        base * super::export::EXPORT_BOOST_MULT
    } else {
        base
    };
    (cost - 1e-9).ceil() as i64
}

/// A manifest sold off the shuttle (`crate::cargo::export::export_item_and_contents`). True
/// when one of the manifest exports took it.
pub fn sell(world: &World, exports: &Exports, e: Entity, report: &mut ExportReport) -> bool {
    let Some(manifest) = world.get::<Manifest>(e) else {
        return false;
    };
    let stamps = world
        .get::<crate::service::Paper>(e)
        .map(|p| p.stamp_cache.clone())
        .unwrap_or_default();
    let Some((which, base)) = sale(manifest, &stamps) else {
        return false;
    };
    let Some(index) = exports.defs.iter().position(|d| d.id == EXPORTS[which].0) else {
        return false;
    };
    let value = final_cost(base, exports.boosted().contains(&index));
    let name = world
        .get::<DmName>(e)
        .map(|n| n.name.clone())
        .unwrap_or_default();
    exports.report_line(index, value, &name, report);
    true
}

/// tg `manifest/Initialize(manifest_can_fail)`: the error rolls.
fn roll_errors(rng: &mut Rng, can_fail: bool, past_rename: bool) -> u8 {
    if !can_fail {
        return 0;
    }
    let mut errors = 0;
    if rng.prob(ERROR_CHANCE) && past_rename {
        errors |= ERROR_NAME;
    }
    if rng.prob(ERROR_CHANCE) {
        errors |= ERROR_CONTENTS;
    } else if rng.prob(ERROR_CHANCE) {
        errors |= ERROR_ITEM;
    }
    errors
}

/// tg `plural_s`.
fn plural_s(word: &str) -> &'static str {
    let lower = word.to_lowercase();
    if ["ss", "sh", "ch", "s", "x", "z"]
        .iter()
        .any(|end| lower.ends_with(end))
    {
        "es"
    } else {
        "s"
    }
}

/// What a manifest lists of `container` (`container_contents`): each name once with its count,
/// stacks by `singular_name` and amount.
fn list_contents(world: &World, container: Entity) -> Vec<(String, u32)> {
    let mut counted: Vec<(String, u32)> = Vec::new();
    let items = world
        .get::<Stored>(container)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    for item in items {
        let stack = world.get::<ss13_mapload::DmStack>(item);
        let (name, n) = match stack {
            Some(dm) => (
                if dm.singular_name.is_empty() {
                    crate::chem::name_of(world, item)
                } else {
                    dm.singular_name.clone()
                },
                world
                    .get::<crate::tools::Stack>(item)
                    .map_or(dm.amount, |s| s.amount),
            ),
            None => (crate::chem::name_of(world, item), 1),
        };
        match counted.iter_mut().find(|(c, _)| *c == name) {
            Some((_, count)) => *count += n,
            None => counted.push((name, n)),
        }
    }
    counted
}

fn container_path(world: &World, e: Entity) -> String {
    world
        .get::<DmObj>(e)
        .map(|o| o.path.clone())
        .or_else(|| crate::construction::path_of(world, e))
        .unwrap_or_default()
}

/// tg `generateManifest(container, owner, packname, cost)`: the manifest paper inside
/// `container`, its errors rolled and applied, attached to a crate. `ids` is the order number
/// (or a goody box's `"#1 #2 "`), `pack_name` `None` for a goody box. `None` without the
/// paper's prototype.
pub fn generate_manifest(
    world: &mut World,
    container: Entity,
    owner: &str,
    ids: &str,
    pack_name: Option<&str>,
    cost: f64,
    can_fail: bool,
) -> Option<Entity> {
    let paper = spawn_template(world, ss13_mapload::cargo::MANIFEST_PAPER, None)?;
    let seed = world.get_resource::<MapSeed>().map_or(0, |s| s.0);
    let mut rng = Rng::new(seed ^ paper.to_bits().rotate_left(17));
    let now = world.resource::<Time>().elapsed_secs_f64();
    let past_rename = world
        .get_resource::<crate::round::Ticker>()
        .is_some_and(|t| t.round_duration(now) > STATION_RENAME_TIME_LIMIT);
    let path = container_path(world, container);
    let mut errors = roll_errors(&mut rng, can_fail, past_rename);
    let station = if errors & ERROR_NAME != 0 {
        world
            .get_resource::<crate::misc_items::charter::StationNameParts>()
            .map(|p| p.new_name(&mut rng))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| crate::round::station_name(world))
    } else {
        crate::round::station_name(world)
    };
    let mut name = match pack_name {
        Some(pack) => format!("shipping manifest - #{ids} ({pack})"),
        None => "shipping manifest - (Grouped Item Crate)".to_owned(),
    };
    let mut text = "<h2>Центральное Командование Shipping Manifest</h2><hr/>".to_owned();
    if !owner.is_empty() && owner != "Cargo" {
        text.push_str(&format!("Direct purchase from {owner}<br/>"));
        name.push_str(&format!(" - Purchased by {owner}"));
    }
    let plural = if pack_name.is_some() { "" } else { "s" };
    text.push_str(&format!(
        "Order{plural}: {ids}<br/>Destination: {station}<br/>"
    ));
    if let Some(pack) = pack_name {
        text.push_str(&format!("Item: {pack}<br/>"));
    }
    text.push_str("Contents: <br/><ul>");
    let mut contents = list_contents(world, container);
    let held = world
        .get::<Stored>(container)
        .map_or(0, |s| s.items().len());
    if errors & ERROR_CONTENTS != 0 && !contents.is_empty() {
        if NO_CONTENTS_ERROR.iter().any(|t| is_under(&path, t)) {
            errors &= !ERROR_CONTENTS;
        } else {
            // `rand(1, round(len * 0.5))` (`round` floors); `rand(1, 0)` is 0 or 1.
            let half = (held / 2) as i64;
            let n = if half >= 1 {
                rng.range(1, half)
            } else {
                rng.range(0, 1)
            };
            for _ in 0..n {
                if contents.is_empty() {
                    break;
                }
                let i = rng.range(0, contents.len() as i64 - 1) as usize;
                contents[i].1 -= 1;
                if contents[i].1 == 0 {
                    contents.remove(i);
                }
            }
        }
    }
    for (item, n) in &contents {
        let s = if *n == 1 { "" } else { plural_s(item) };
        text.push_str(&format!("<li> {n} {item}{s}</li>"));
    }
    text.push_str("</ul><h4>Stamp below to confirm receipt of goods:</h4>");
    if errors & ERROR_ITEM != 0 {
        if NO_ITEM_ERROR.iter().any(|t| is_under(&path, t)) {
            errors &= !ERROR_ITEM;
        } else {
            for _ in 0..(held / 10).max(1) {
                let items = world
                    .get::<Stored>(container)
                    .map(|s| s.items().to_vec())
                    .unwrap_or_default();
                if items.is_empty() {
                    break;
                }
                let lost = items[rng.range(0, items.len() as i64 - 1) as usize];
                world.despawn(lost);
            }
        }
    }
    if errors != 0 {
        info!("cargo: supply order {ids} has a manifest with errors {errors:#b}");
    }
    let desc = world
        .get::<DmName>(paper)
        .map(|n| n.desc.clone())
        .unwrap_or_default();
    world.entity_mut(paper).insert((
        Networked,
        StoredIn(container),
        DmName { name, desc },
        Manifest {
            order_cost: cost.round() as i64,
            errors,
        },
    ));
    crate::service::write_printed(world, paper, text);
    if let Some(mut closet) = world.get_mut::<Closet>(container) {
        closet.manifest = Some(paper);
        crate::closets::refresh_look(world, container);
    }
    Some(paper)
}

/// `"<server time> (PT: <round time>)"` of a requisition's name, and the time line.
fn timestamps(world: &World) -> (String, String) {
    let secs = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
        % 86_400;
    let server = format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    );
    let round = crate::records::manifest::round_timestamp(world);
    let line = format!(
        "Time of Order: <span title='Shift Time: {round}' style='border-bottom: 1px dotted;'>\
         {server}</span><br/>"
    );
    (format!("{server} (PT: {round})"), line)
}

/// A new requisition paper on `pos` named `name` with `text`.
fn print_requisition(world: &mut World, pos: TilePos, name: String, text: String, tint: bool) {
    let Some(paper) = crate::construction::spawn_obj(world, REQUISITION, pos) else {
        warn!("cargo: no prototype of {REQUISITION}");
        return;
    };
    let desc = world
        .get::<DmName>(paper)
        .map(|n| n.desc.clone())
        .unwrap_or_default();
    world.entity_mut(paper).insert(DmName { name, desc });
    crate::service::write_printed(world, paper, text);
    if tint && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(paper) {
        look.color = Some(REQUISITION_COLOR);
    }
}

fn access_line(packs: &SupplyPacks, order: &SupplyOrder) -> String {
    let access = &packs.packs[order.pack].access;
    crate::id_access::access_desc(access)
        .unwrap_or_default()
        .to_owned()
}

fn payer(world: &World, order: &SupplyOrder) -> Option<String> {
    let id = order.paying_account?;
    world
        .resource::<Economy>()
        .account(id)
        .map(|a| a.holder.clone())
}

/// tg `supply_order/generateRequisition(T)` (the express console's orders).
pub fn generate_requisition(world: &mut World, order: &SupplyOrder, pos: TilePos) {
    let (pack, access) = {
        let packs = world.resource::<SupplyPacks>();
        (
            packs.packs[order.pack].name.clone(),
            access_line(packs, order),
        )
    };
    let station = crate::round::station_name(world);
    let (_, time) = timestamps(world);
    let mut text = format!(
        "<h2>{station} Supply Requisition</h2><hr/>Order #{}<br/>{time}Item: {pack}<br/>\
         Access Restrictions: {access}<br/>Requested by: {}<br/>",
        order.id, order.orderer
    );
    if let Some(holder) = payer(world, order) {
        text.push_str(&format!("Paid by: {holder}<br/>"));
    }
    text.push_str(&format!(
        "Rank: {}<br/>Comment: {}<br/>",
        order.orderer_rank, order.reason
    ));
    let name = format!("requisition form - #{} ({pack})", order.id);
    print_requisition(world, pos, name, text, false);
}

/// The supply console's "send" while calling the shuttle: one requisition of the whole
/// shopping list, tinted.
pub fn console_requisition(world: &mut World, pos: TilePos) {
    let orders = world
        .resource::<super::supply::SupplyOrders>()
        .shopping_list
        .clone();
    if orders.is_empty() {
        return;
    }
    let station = crate::round::station_name(world);
    let (stamp, time) = timestamps(world);
    let mut text = format!("<h2>{station} Supply Requisition</h2><hr/>{time}<br/>");
    for order in &orders {
        let (pack, access) = {
            let packs = world.resource::<SupplyPacks>();
            (
                packs.packs[order.pack].name.clone(),
                access_line(packs, order),
            )
        };
        text.push_str(&format!("<b>{pack}</b></br>- Order ID: {}</br>", order.id));
        if !access.is_empty() {
            text.push_str(&format!("- Access Restrictions: {access}</br>"));
        }
        text.push_str(&format!(
            "- Ordered by: {} ({})</br>",
            order.orderer, order.orderer_rank
        ));
        if let Some(holder) = payer(world, order) {
            text.push_str(&format!("- Paid Privately by: {holder}<br/>"));
        }
        if !order.reason.is_empty() {
            text.push_str(&format!("- Reason Given: {}</br>", order.reason));
        }
        text.push_str("</br></br>");
    }
    print_requisition(
        world,
        pos,
        format!("requisition form - {stamp}"),
        text,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamped(cost: i64, errors: u8, stamps: &[&str]) -> Option<(usize, i64)> {
        let stamps: Vec<String> = stamps.iter().map(|s| (*s).to_owned()).collect();
        sale(
            &Manifest {
                order_cost: cost,
                errors,
            },
            &stamps,
        )
        .map(|(i, base)| (i, final_cost(base, false)))
    }

    #[test]
    fn stamped_manifests_pay_or_fine_like_tg() {
        assert_eq!(stamped(1000, 0, &[]), None);
        assert_eq!(stamped(1000, 0, &["stamp-ok"]), Some((0, 120)));
        assert_eq!(stamped(500, 0, &["stamp-qm"]), Some((0, 60)));
        assert_eq!(stamped(500, ERROR_ITEM, &["stamp-deny"]), Some((1, 620)));
        assert_eq!(stamped(2000, ERROR_NAME, &["stamp-ok"]), Some((2, -480)));
        assert_eq!(stamped(100, 0, &["stamp-ok", "stamp-deny"]), Some((3, -48)));
        assert_eq!(final_cost(-57.6, false), -57);
        assert_eq!(final_cost(40.0, true), 120);
    }

    #[test]
    fn manifests_that_cannot_fail_roll_nothing() {
        let mut rng = Rng::new(7);
        assert!((0..200).all(|_| roll_errors(&mut rng, false, true) == 0));
        let mut rng = Rng::new(7);
        let rolled: Vec<u8> = (0..2000)
            .map(|_| roll_errors(&mut rng, true, false))
            .collect();
        assert!(rolled.iter().all(|e| e & ERROR_NAME == 0));
        assert!(rolled.iter().any(|e| e & ERROR_CONTENTS != 0));
        assert!(rolled.iter().any(|e| e & ERROR_ITEM != 0));
        assert!(
            rolled
                .iter()
                .all(|e| e & (ERROR_CONTENTS | ERROR_ITEM) != (ERROR_CONTENTS | ERROR_ITEM))
        );
    }
}
