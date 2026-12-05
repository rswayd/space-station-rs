//! The syndicate uplink (server) after tg `/datum/component/uplink`, `/datum/uplink_handler` and
//! `/datum/uplink_item`.
//!
//! [`give_uplink`] (tg `/datum/mind/give_uplink`) hides an [`Uplink`] in the traitor's device:
//! tg's `get_uplink_location` ([`uplink_location`]: by default the PDA, else a radio, else a
//! pen; never a radio for a mute or a mime), else in a starting uplink implant of 16 TC
//! (`/obj/item/implant/uplink/starting`, [`implant_uplink`]). In a PDA, setting the messenger
//! ringtone to the code ("123 Альфа") unlocks it and opens the `Uplink` window (`new_ringtone`,
//! [`unlock_by_ringtone`]); using the device in hand then opens the uplink until it is locked
//! again ([`attack_self`], `interact`). In a headset, saying the three-word code on the uplink
//! channel (`:z`) does (`new_message`; tg's `new_frequency` is registered to no signal); the
//! code never goes out on the radio. A pen unlocks when its head was last turned to the code's
//! two angles ([`rotate_pen`], [`pen_rotation`]). An implant unlocks with its action button
//! ([`implant_activation`]); a telecrystal stack pressed onto its host charges it. The owner sees
//! the code examining the device ([`examine_lines`]). Buying is
//! checked at the moment of effect (`can_purchase_item`): the uplink is active and in the
//! buyer's hands or slots (`inventory_state`), the item is sold to traitors, the shop is not
//! locked, the population is high enough, there are telecrystals and stock. The item appears in
//! the buyer's hands, else at their feet (a mech always lands there). The window does not list
//! items restricted to other roles or species (tg `Uplink`'s `restricted_roles` and
//! `restricted_species` filters).
//!
//! A traitor's uplink also gets 4-6 sales (`create_uplink_sales`) in the "Discounted Gear"
//! category: copies of catalog items at 25/50/75% off, bought by their own id (`<path>?sale`)
//! with their own stock. The bought failsafe code (`/datum/uplink_item/device_tools/failsafe`)
//! is a second code that blows the device up when typed as the ringtone or said on `:z`
//! ([`failsafe`]). Clicking the telecrystal count withdraws raw telecrystals (`buy_raw_tc`, an
//! amount asked with `tgui_input_number`); a telecrystal stack used on an active uplink loads
//! them back ([`item_interaction`], `load_tc`).
//!
//! The ready uplink devices (`uplink_devices.dm`, [`init_device_uplink`]) get theirs when they
//! appear: `/obj/item/uplink` and its subtypes (open, not lockable; the debug ones with 9000 TC
//! buy anything, `debug_mode`), the multitool uplink (open) and the pen uplink (locked, with no
//! code, as in tg).
// shortcut: the `uplink_loc` preference is not read (no such preference yet,
// `docs/parity/ui/preferences.md`): [`give_uplink`] asks for tg's default, the PDA. No refunds
// (`COMSIG_ITEM_ATTEMPT_TC_REIMBURSE`) and no nuclear team discounts.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::ecs::message::MessageCursor;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use ss13_chat::radio::RADIO_CHANNEL_UPLINK;
use ss13_chat::server::{SaySystems, Spoke};
use ss13_chat::speech::RadioTarget;
use ss13_mapload::antag::{
    ANTAG_FILE, AntagData, UPLINK_ALL_SYNDIE_OPS, UPLINK_CLOWN_OPS, UPLINK_LONE_OP,
    UPLINK_NUKE_OPS, UPLINK_TRAITORS, UplinkItemDef,
};
use ss13_mapload::fidelity::is_under;
use ss13_mapload::spawner::Rng;
use ss13_mapload::{DmItem, DmName, MapLoadPlugin, Template, read_manifest};
use ss13_net::chat::server::SendChat;
use ss13_net::server::Networked;
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, ChatMessage, Span};
use ss13_tgui::UiStatus;
use ss13_tgui::interfaces::vending::ProductIcon;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::{
    AlwaysState, AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems, UiWindow,
};

use super::{
    BUY, BUY_RAW_TC, LOCK, RENEGOTIATE_OBJECTIVES, UplinkData, UplinkItemRecord, UplinkStatic,
    UplinkUi,
};
use crate::health::Stat;
use crate::inventory::{CarriedBy, Inventory};
use crate::jobs::PlayerJob;
use crate::modpc::pda::ModularComputer;
use crate::radio::Radio;

/// tg `TELECRYSTALS_DEFAULT`.
pub const TELECRYSTALS_DEFAULT: u32 = 20;
/// tg `/datum/component/uplink` `name`: the window title.
const UPLINK_NAME: &str = "syndicate uplink";
/// `/obj/item/pen`.
pub const PEN: &str = "/obj/item/pen";
/// `/obj/item/modular_computer/pda` (`get_uplink_location` looks for a PDA, not any computer).
const PDA: &str = "/obj/item/modular_computer/pda";
/// tg `PEN_ROTATIONS`: how many last angles a pen's code has.
const PEN_ROTATIONS: usize = 2;
/// `/obj/item/implant/uplink/starting` (`TELECRYSTALS_DEFAULT - UPLINK_IMPLANT_TELECRYSTAL_COST`)
/// and `/precharged` (`TELECRYSTALS_PRELOADED_IMPLANT`).
pub const UPLINK_IMPLANT_STARTING: &str = "/obj/item/implant/uplink/starting";
pub const UPLINK_IMPLANT_PRECHARGED: &str = "/obj/item/implant/uplink/precharged";
const UPLINK_IMPLANT_TELECRYSTAL_COST: u32 = 4;
const TELECRYSTALS_PRELOADED_IMPLANT: u32 = 10;
/// `/obj/item/implant/uplink/implant`'s `unlock_text`.
const IMPLANT_UNLOCK_TEXT: &str = "За небольшое количество телекристаллов Синдикат хитроумно \
                                   вживил вам свой аплинк. Чтобы получить доступ к нему, просто \
                                   активируйте его.";
/// `/obj/item/uplink` (`uplink_devices.dm`), the multitool and pen uplinks.
const ITEM_UPLINK: &str = "/obj/item/uplink";
const MULTITOOL_UPLINK: &str = "/obj/item/multitool/uplink";
const PEN_UPLINK: &str = "/obj/item/pen/uplink";
/// `/obj/item/uplink/debug/Initialize`'s `tc_amount`.
const DEBUG_TELECRYSTALS: u32 = 9000;
/// `is_mime_job`.
const MIME: &str = "Mime";
/// tg `RADIO_TOKEN_UPLINK`.
pub const RADIO_TOKEN_UPLINK: &str = ":z";
/// The failsafe code's uplink item (`item = ABSTRACT_UPLINK_ITEM`: nothing spawns).
pub const FAILSAFE_ITEM: &str = "/datum/uplink_item/device_tools/failsafe";
/// `/obj/item/stack/telecrystal`.
pub const TELECRYSTAL: &str = "/obj/item/stack/telecrystal";
/// `/datum/uplink_item/badass/balloon`: the ghosts hear of its purchase.
const BALLOON_ITEM: &str = "/datum/uplink_item/badass/balloon";
/// The raw telecrystal's uplink item: not logged (`log_purchase` returns).
const TELECRYSTAL_ITEM: &str = "/datum/uplink_item/bundles_tc/telecrystal";
/// The id of a sale copy of an item: its path and this (tg `REF(item)` of the copy).
pub const SALE_SUFFIX: &str = "?sale";
/// tg `TRAITOR_DISCOUNT_MIN_PRICE`.
const DISCOUNT_MIN_PRICE: u32 = 4;
/// `/datum/antagonist/traitor` `uplink_sales_min`, `uplink_sales_max`.
const SALES_MIN: i64 = 4;
const SALES_MAX: i64 = 6;
/// `/datum/uplink_category/discounts` `name`, when the catalog has none.
const DISCOUNT_CATEGORY_NAME: &str = "Discounted Gear";
/// `create_uplink_sales`' `disclaimer`.
const DISCLAIMERS: [&str; 12] = [
    "Void where prohibited.",
    "Not recommended for children.",
    "Contains small parts.",
    "Check local laws for legality in region.",
    "Do not taunt.",
    "Not responsible for direct, indirect, incidental or consequential damages resulting from \
     any defect, error or failure to perform.",
    "Keep away from fire or flames.",
    "Product is provided \"as is\" without any implied or expressed warranties.",
    "As seen on TV.",
    "For recreational use only.",
    "Use only as directed.",
    "16% sales tax will be charged for orders originating within Space Nebraska.",
];

/// The catalog and the item templates, loaded at startup from `<assets>/antag.ron`.
#[derive(Resource, Default)]
pub struct UplinkCatalog {
    pub data: AntagData,
    templates: HashMap<String, Template>,
    board: Arc<UplinkStatic>,
    /// The catalogs of the operatives' uplinks by flag (`UPLINK_NUKE_OPS`, `UPLINK_LONE_OP`,
    /// `UPLINK_CLOWN_OPS`).
    op_boards: Vec<(u32, Arc<UplinkStatic>)>,
}

impl UplinkCatalog {
    pub fn item(&self, path: &str) -> Option<&UplinkItemDef> {
        self.data.uplink_items.iter().find(|i| i.path == path)
    }

    /// Whether the catalog can spawn the item type `item` (it has a prototype).
    pub fn has_template(&self, item: &str) -> bool {
        self.templates.contains_key(item)
    }
}

/// A fresh `item` (an uplink item's type) from the catalog's templates, out of the world.
pub fn spawn_template(world: &mut World, item: &str) -> Option<Entity> {
    world.resource_scope(|world, catalog: Mut<UplinkCatalog>| {
        catalog.templates.get(item).map(|t| t.spawn(world, None))
    })
}

/// tg `/datum/component/uplink` with its `/datum/uplink_handler`, on the device it hides in.
#[derive(Component, Debug, Clone)]
pub struct Uplink {
    /// The traitor's body (tg `owner` / `uplink_handler.owner`).
    pub owner: Entity,
    pub unlock_code: String,
    pub locked: bool,
    pub active: bool,
    pub lockable: bool,
    pub telecrystals: u32,
    pub uplink_flag: u32,
    /// `item_stock`: stock left by stock key ([`stock_key`]: the shared key, else the item path).
    pub item_stock: HashMap<String, i32>,
    /// Distinct purchases (`length(purchase_log.purchase_log)`).
    pub purchases: Vec<String>,
    pub shop_locked: bool,
    pub assigned_role: String,
    /// `assigned_species`: the owner's species id (`SPECIES_*`), empty for a device's own.
    pub assigned_species: String,
    /// `primary_objectives` as the window lists them: (`task_name`, `task_text`).
    pub primary_objectives: Vec<(String, String)>,
    /// `failsafe_code`: typed like the unlock code, it blows the device up.
    pub failsafe_code: Option<String>,
    /// `extra_purchasable`: the sale copies, by their `<path>?sale` id.
    pub sales: Vec<UplinkItemDef>,
    /// `can_replace_objectives`: the owner may still pick a custom objective.
    pub can_renegotiate: bool,
    /// The component's `name`: the window title.
    pub name: String,
    /// `uplink_handler.debug_mode`: every purchase passes `can_purchase_item`.
    pub debug: bool,
    /// A pen's `previous_attempts`: the last angles its head was turned to.
    pub previous_attempts: Vec<u32>,
    board: Arc<UplinkStatic>,
}

impl Uplink {
    /// `/datum/component/uplink/Initialize(owner, lockable, enabled = FALSE, uplink_flag,
    /// starting_tc)`: locked and inactive (the callers open the unlockable ones).
    fn new(owner: Entity, telecrystals: u32, uplink_flag: u32, role: &str) -> Self {
        Self {
            owner,
            unlock_code: String::new(),
            locked: true,
            active: false,
            lockable: true,
            telecrystals,
            uplink_flag,
            item_stock: HashMap::from([
                (SHARED_STOCK_KITS.to_owned(), 1),
                (SHARED_STOCK_SURPLUS.to_owned(), 1),
            ]),
            purchases: Vec::new(),
            shop_locked: false,
            assigned_role: role.to_owned(),
            assigned_species: String::new(),
            primary_objectives: Vec::new(),
            failsafe_code: None,
            sales: Vec::new(),
            can_renegotiate: false,
            name: UPLINK_NAME.to_owned(),
            debug: false,
            previous_attempts: Vec::new(),
            board: Arc::default(),
        }
    }

    /// tg `new_message`: the code anywhere in the message, case-insensitive.
    pub fn heard_code(&self, message: &str) -> bool {
        !self.unlock_code.is_empty()
            && message
                .to_lowercase()
                .contains(&self.unlock_code.to_lowercase())
    }

    /// tg `new_message`'s failsafe branch: the failsafe code anywhere in the message.
    pub fn heard_failsafe(&self, message: &str) -> bool {
        self.failsafe_code
            .as_ref()
            .is_some_and(|c| !c.is_empty() && message.to_lowercase().contains(&c.to_lowercase()))
    }

    /// A sale copy by its id, else the catalog's item.
    fn item_def(&self, catalog: &UplinkCatalog, id: &str) -> Option<UplinkItemDef> {
        self.sales
            .iter()
            .find(|i| i.path == id)
            .or_else(|| catalog.item(id))
            .cloned()
    }
}

/// A purchase, for the round-end report (`/datum/uplink_purchase_entry`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Purchase {
    pub name: String,
    pub spent: u32,
    pub amount: u32,
}

/// The purchase log of a traitor body (tg `GLOB.uplink_purchase_logs_by_key[key]`).
#[derive(Component, Clone, Debug, Default)]
pub struct PurchaseLog {
    pub entries: Vec<Purchase>,
    pub total_spent: u32,
}

impl PurchaseLog {
    /// `log_purchase`: one entry per item and price.
    pub fn log(&mut self, name: &str, spent: u32) {
        match self
            .entries
            .iter_mut()
            .find(|e| e.name == name && e.spent == spent)
        {
            Some(entry) => entry.amount += 1,
            None => self.entries.push(Purchase {
                name: name.to_owned(),
                spent,
                amount: 1,
            }),
        }
        self.total_spent += spent;
    }
}

pub struct UplinkPlugin;

impl Plugin for UplinkPlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // An unlocked uplink opens before its device's own use (`COMSIG_ITEM_ATTACK_SELF`).
        app.add_click_handler(ClickPhase::AttackSelf, 51, |w, c| {
            crate::antag::uplink::attack_self(w, c.client, c.mob, c.target)
        });
        // Telecrystals into the uplink in the other hand.
        app.add_click_handler(ClickPhase::OtherHand, 1000, |w, c| {
            c.held.is_some_and(|h| {
                crate::antag::uplink::item_interaction(w, c.client, c.mob, h, c.target)
            })
        });
        // Telecrystals into an active uplink (`load_tc`).
        app.add_click_handler(ClickPhase::HeldOnTarget, 100, |w, c| {
            c.held.is_some_and(|h| {
                crate::antag::uplink::item_interaction(w, c.client, c.mob, h, c.target)
            })
        });
        // A syndicrate key into a united surplus crate, before the closets' own tools.
        app.add_click_handler(ClickPhase::HeldOnTarget, 4451, |w, c| {
            c.held
                .is_some_and(|h| crate::antag::surplus::use_key(w, c.mob, h, c.target))
        });
        app.register_ui::<UplinkUi>()
            .init_resource::<UplinkCatalog>()
            .add_observer(device_uplinks)
            .add_systems(Startup, load_catalog)
            .add_systems(
                Update,
                (
                    unlock_by_radio.after(SaySystems).before(UiSystems::Open),
                    uplink_status.in_set(UiSystems::StatusHook),
                    uplink_acts.in_set(UiSystems::Handle),
                    raw_tc_answers
                        .in_set(UiSystems::Handle)
                        .after(PromptSystems::Answer),
                    pen_answers
                        .in_set(UiSystems::Handle)
                        .after(PromptSystems::Answer),
                ),
            );
    }
}

fn load_catalog(world: &mut World) {
    let Some(assets) = world
        .get_resource::<MapLoadPlugin>()
        .map(|m| m.assets.clone())
    else {
        return;
    };
    let data = match AntagData::read(&assets.join(ANTAG_FILE)) {
        Ok(data) => data,
        Err(e) => {
            warn!("no uplink catalog or steal targets (run `ss13-mapload convert`): {e:#}");
            return;
        }
    };
    let manifest = read_manifest(&assets).unwrap_or_default();
    let index = manifest.index();
    let mut templates = HashMap::new();
    for item in &data.uplink_items {
        let proto = world
            .get_resource::<ss13_proto::Prototypes>()
            .and_then(|p| p.get(&item.item).cloned());
        match proto {
            Some(proto) => {
                templates.insert(item.item.clone(), Template::new(proto, &index));
            }
            None => warn!(
                "uplink item {} has no prototype for {}",
                item.path, item.item
            ),
        }
    }
    let board_of = |flag: u32| {
        let items: Vec<UplinkItemRecord> = data
            .uplink_items
            .iter()
            .filter(|i| i.purchasable_from & flag != 0 && templates.contains_key(&i.item))
            .map(|i| record(i, &templates))
            .collect();
        UplinkStatic {
            categories: categories_of(&data, &items),
            items,
            // `/obj/item/uplink` is not lockable; a traitor's hidden uplink is.
            lockable: flag == UPLINK_TRAITORS,
        }
    };
    let board = Arc::new(board_of(UPLINK_TRAITORS));
    // `UPLINK_ALL_SYNDIE_OPS`: the debug nuclear uplink's.
    let op_boards: Vec<(u32, Arc<UplinkStatic>)> = [
        UPLINK_NUKE_OPS,
        UPLINK_LONE_OP,
        UPLINK_CLOWN_OPS,
        UPLINK_ALL_SYNDIE_OPS,
    ]
    .into_iter()
    .map(|flag| (flag, Arc::new(board_of(flag))))
    .collect();
    info!(
        "uplink: {} items for traitors, {} for nuclear operatives, {} steal targets",
        board.items.len(),
        op_boards[0].1.items.len(),
        data.steal_items.len()
    );
    world.insert_resource(UplinkCatalog {
        data,
        templates,
        board,
        op_boards,
    });
}

/// The window's entry for `item` (`/datum/asset/json/uplink`, `extra_purchasable`).
fn record(item: &UplinkItemDef, templates: &HashMap<String, Template>) -> UplinkItemRecord {
    UplinkItemRecord {
        id: item.path.clone(),
        name: item.name.clone(),
        desc: item.desc.clone(),
        cost: item.cost,
        category: item.category.clone(),
        icon: templates
            .get(&item.item)
            .and_then(|t| t.appearance.as_ref())
            .map(|a| ProductIcon {
                icon_state: a.icon_state,
                color: a.color,
            }),
        limited_stock: item.limited_stock,
        lock_other_purchases: item.lock_other_purchases,
        population_minimum: item.population_minimum,
        stock_key: stock_key(item).to_owned(),
        cost_override: item.cost_override.clone(),
    }
}

/// tg `UPLINK_SHARED_STOCK_KITS`, `UPLINK_SHARED_STOCK_SURPLUS`: one of each per uplink
/// handler (`item_stock`'s initial value).
pub const SHARED_STOCK_KITS: &str = "uplink_shared_stock_kits";
pub const SHARED_STOCK_SURPLUS: &str = "uplink_shared_stock_surplus";

/// The item's `stock_key`: the shared one, else its own path (`stock_key = type`).
pub fn stock_key(item: &UplinkItemDef) -> &str {
    if item.stock_key.is_empty() {
        &item.path
    } else {
        &item.stock_key
    }
}

/// The window's catalog for `role` and `species`: tg's `Uplink` hides the items restricted to
/// other roles or species.
fn board_for_role(
    catalog: &UplinkCatalog,
    board: &Arc<UplinkStatic>,
    role: &str,
    species: &str,
) -> Arc<UplinkStatic> {
    let hidden = |r: &UplinkItemRecord| {
        catalog.item(&r.id).is_some_and(|i| {
            (!i.restricted_roles.is_empty() && !i.restricted_roles.iter().any(|x| x == role))
                || (!i.restricted_species.is_empty()
                    && !i.restricted_species.iter().any(|x| x == species))
        })
    };
    if !board.items.iter().any(&hidden) {
        return board.clone();
    }
    let mut out = (**board).clone();
    out.items.retain(|r| !hidden(r));
    out.categories = categories_of(&catalog.data, &out.items);
    Arc::new(out)
}

/// Categories that have `items`, by weight.
fn categories_of(data: &AntagData, items: &[UplinkItemRecord]) -> Vec<String> {
    data.uplink_categories
        .iter()
        .filter(|c| items.iter().any(|i| &i.category == *c))
        .cloned()
        .collect()
}

/// `get_discount`: `pick_weight(SMALL = 4, AVERAGE = 2, BIG = 1)` as 25%, 50%, 75% off.
fn roll_discount(rng: &mut Rng) -> f32 {
    match rng.range(1, 7) {
        1..=4 => 0.25,
        5..=6 => 0.5,
        _ => 0.75,
    }
}

/// `create_uplink_sales(num, discounts, -1, eligible)`: one item of each of up to `num` random
/// categories, as a discounted copy with the `?sale` id.
pub fn create_sales(
    num: usize,
    category: &str,
    eligible: &[UplinkItemDef],
    rng: &mut Rng,
) -> Vec<UplinkItemDef> {
    let mut per_category: Vec<(String, Vec<&UplinkItemDef>)> = Vec::new();
    for item in eligible {
        match per_category.iter_mut().find(|(c, _)| *c == item.category) {
            Some((_, items)) => items.push(item),
            None => per_category.push((item.category.clone(), vec![item])),
        }
    }
    let mut sales = Vec::new();
    for _ in 0..num.min(per_category.len()) {
        let (_, items) = per_category.remove(rng.range(0, per_category.len() as i64 - 1) as usize);
        let taken = items[rng.range(0, items.len() as i64 - 1) as usize];
        let mut sale = taken.clone();
        let mut discount = roll_discount(rng);
        if sale.limited_discount_stock > 0 {
            sale.limited_stock = sale.limited_discount_stock;
        }
        // "Tough love for nuke ops."
        if sale.cost >= 20 {
            discount *= 0.5;
        }
        let initial = taken.cost;
        // DM `round(x)` with one argument floors.
        sale.cost = ((initial as f32 * (1.0 - discount)).floor() as u32).max(1);
        let off = ((initial - sale.cost.min(initial)) as f32 / initial.max(1) as f32 * 100.0)
            .floor() as u32;
        sale.path = format!("{}{SALE_SUFFIX}", taken.path);
        // `stock_key = WEAKREF(uplink_item)`: a sale has a stock of its own.
        sale.stock_key.clear();
        sale.category = category.to_owned();
        sale.name = format!("{} ({off}% off!)", taken.name);
        let disclaimer = DISCLAIMERS[rng.range(0, DISCLAIMERS.len() as i64 - 1) as usize];
        sale.desc = format!(
            "{} Normally costs {initial} TC. All sales final. {disclaimer}",
            taken.desc
        );
        sales.push(sale);
    }
    sales
}

/// tg `/datum/antagonist/traitor/on_gain`'s sales: items of the uplink's flag that can be
/// discounted, cost at least 4 TC and are not barred to the uplink's role; `rand(4, 6)` of
/// them go on sale. The window's catalog gets them in the discount category.
pub fn add_sales(world: &mut World, device: Entity, rng: &mut Rng) {
    let Some(uplink) = world.get::<Uplink>(device) else {
        return;
    };
    let (flag, role) = (uplink.uplink_flag, uplink.assigned_role.clone());
    let catalog = world.resource::<UplinkCatalog>();
    let eligible: Vec<UplinkItemDef> = catalog
        .data
        .uplink_items
        .iter()
        .filter(|i| {
            catalog.templates.contains_key(&i.item)
                && i.path != FAILSAFE_ITEM
                && !i.cant_discount
                && i.purchasable_from & flag != 0
                && i.cost >= DISCOUNT_MIN_PRICE
                && (i.restricted_roles.is_empty() || i.restricted_roles.contains(&role))
        })
        .cloned()
        .collect();
    let category = match catalog.data.discount_category.as_str() {
        "" => DISCOUNT_CATEGORY_NAME.to_owned(),
        name => name.to_owned(),
    };
    let num = rng.range(SALES_MIN, SALES_MAX) as usize;
    let sales = create_sales(num, &category, &eligible, rng);
    let mut board = (*uplink.board).clone();
    board
        .items
        .extend(sales.iter().map(|s| record(s, &catalog.templates)));
    let mut data = catalog.data.clone();
    if !data.uplink_categories.contains(&category) {
        data.uplink_categories.push(category);
    }
    board.categories = categories_of(&data, &board.items);
    let mut uplink = world.get_mut::<Uplink>(device).expect("checked above");
    uplink.sales = sales;
    uplink.board = Arc::new(board);
}

/// tg `generate_code` for `device`, never the unlock code: a number and a word for a PDA,
/// three words for a radio.
fn generate_code(world: &World, device: Entity, phonetic: &[String], rng: &mut Rng) -> String {
    let unlock = world
        .get::<Uplink>(device)
        .map(|u| u.unlock_code.clone())
        .unwrap_or_default();
    let word = |rng: &mut Rng| {
        phonetic
            .get(rng.range(0, phonetic.len() as i64 - 1) as usize)
            .cloned()
            .unwrap_or_default()
    };
    for _ in 0..100 {
        let code = if world.get::<ModularComputer>(device).is_some() {
            let number = rng.range(100, 999);
            format!("{number} {}", word(rng))
        } else if is_pen(world, device) {
            pen_code(rng)
        } else {
            format!("{} {} {}", word(rng), word(rng), word(rng))
        };
        if code != unlock {
            return code;
        }
    }
    String::new()
}

/// Where `item` is: its tile, or its carrier's or container's.
fn turf_of(world: &World, item: Entity) -> Option<TilePos> {
    let mut e = item;
    for _ in 0..8 {
        if let Some(&pos) = world.get::<TilePos>(e) {
            return Some(pos);
        }
        e = world
            .get::<CarriedBy>(e)
            .map(|c| c.0)
            .or_else(|| world.get::<crate::storage::StoredIn>(e).map(|s| s.0))?;
    }
    None
}

/// tg `failsafe`: `explosion(parent, 1, 2, 3)` where the device is, and the device is gone.
pub fn failsafe(world: &mut World, device: Entity, user: Option<Entity>) {
    let Some(pos) = turf_of(world, device) else {
        return;
    };
    let owner = world.get::<Uplink>(device).map(|u| u.owner);
    warn!(
        "uplink failsafe explosion at {pos:?} triggered by {user:?}; the uplink's owner was \
         {owner:?}"
    );
    crate::explosions::explosion(
        world,
        pos,
        crate::explosions::Explosion::new(1, 2, 3).cause("uplink failsafe"),
    );
    if world.get_entity(device).is_ok() {
        world.despawn(device);
    }
}

/// What [`give_uplink`] hid and where.
#[derive(Clone, Debug)]
pub struct UplinkGiven {
    pub device: Entity,
    pub code: String,
    /// `unlock_text`, for the info panel.
    pub unlock_text: String,
    /// `unlock_note`, for the notes (`antag_memory`).
    pub unlock_note: String,
}

/// The device's name as tg prints it (`uplink_loc.name`).
fn item_name(world: &World, item: Entity) -> String {
    world
        .get::<DmName>(item)
        .map(|n| n.name.replace("\\improper ", ""))
        .or_else(|| world.get::<Name>(item).map(|n| n.to_string()))
        .unwrap_or_default()
}

/// tg `get_uplink_location`'s `desired_location` (the `uplink_loc` preference); `Implant` skips
/// the search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UplinkLoc {
    Pda,
    Radio,
    Pen,
    Implant,
}

/// Whether `item` is a pen (`/obj/item/pen` and its subtypes).
fn is_pen(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|dm| is_under(&dm.path, PEN))
}

/// tg `/mob/living/carbon/get_uplink_location(desired)`: the PDA, the radio and the pen (one in
/// the PDA first) on `mob`, the desired one first, then in tg's order.
pub fn uplink_location(world: &World, mob: Entity, desired: UplinkLoc) -> Option<Entity> {
    let contents = super::objectives::all_contents(world, mob);
    let pda = contents.iter().copied().find(|&e| {
        world
            .get::<ModularComputer>(e)
            .is_some_and(|c| is_under(&c.path, PDA))
    });
    let radio = contents
        .iter()
        .copied()
        .find(|&e| world.get::<Radio>(e).is_some());
    let in_pda = pda.and_then(|p| {
        contents.iter().copied().find(|&e| {
            is_pen(world, e)
                && world
                    .get::<crate::storage::StoredIn>(e)
                    .is_some_and(|s| s.0 == p)
        })
    });
    let pen = in_pda.or_else(|| contents.iter().copied().find(|&e| is_pen(world, e)));
    match desired {
        UplinkLoc::Pda => pda.or(radio).or(pen),
        UplinkLoc::Radio => radio.or(pda).or(pen),
        UplinkLoc::Pen => pen.or(pda).or(radio),
        UplinkLoc::Implant => None,
    }
}

/// The job title of `mob` (`mind.assigned_role.title`), empty without one.
fn role_of(world: &World, mob: Entity) -> String {
    world
        .get::<PlayerJob>(mob)
        .and_then(|j| {
            Some(
                world
                    .get_resource::<crate::jobs::Jobs>()?
                    .data
                    .jobs
                    .get(j.0)?
                    .title
                    .clone(),
            )
        })
        .unwrap_or_default()
}

/// The traitors' catalog without the items of other roles than `role` or other species than
/// `species`.
fn traitor_board(world: &World, role: &str, species: &str) -> Arc<UplinkStatic> {
    world
        .get_resource::<UplinkCatalog>()
        .map(|catalog| board_for_role(catalog, &catalog.board, role, species))
        .unwrap_or_default()
}

/// `dna.species.id` of `mob`.
fn species_key(world: &World, mob: Entity) -> String {
    crate::species::species_of(world, mob).def().key.to_owned()
}

/// DM `english_list` of the pen's angles ("12 and 345").
fn english_angles(code: &str) -> String {
    code.split(' ').collect::<Vec<_>>().join(" and ")
}

/// tg `/datum/mind/give_uplink(silent = TRUE)` for `mob` with the default preference (the PDA).
pub fn give_uplink(
    world: &mut World,
    mob: Entity,
    phonetic: &[String],
    rng: &mut ss13_mapload::spawner::Rng,
) -> Option<UplinkGiven> {
    give_uplink_at(world, mob, UplinkLoc::Pda, phonetic, rng)
}

/// tg `give_uplink(silent = TRUE)` with the `uplink_loc` preference `desired`: an uplink in the
/// device [`uplink_location`] finds (a mute or a mime gets none in a radio), else a starting
/// uplink implant.
pub fn give_uplink_at(
    world: &mut World,
    mob: Entity,
    desired: UplinkLoc,
    phonetic: &[String],
    rng: &mut ss13_mapload::spawner::Rng,
) -> Option<UplinkGiven> {
    let role = role_of(world, mob);
    // `cant_speak`: `TRAIT_MUTE` or `is_mime_job`.
    let cant_speak = world
        .get::<ss13_chat::speech::Impediments>(mob)
        .is_some_and(|i| i.mute)
        || role == MIME;
    let desired = if desired == UplinkLoc::Radio && cant_speak {
        UplinkLoc::Pda
    } else {
        desired
    };
    let device = uplink_location(world, mob, desired)
        .filter(|&d| !(cant_speak && world.get::<Radio>(d).is_some()));
    let Some(device) = device else {
        return give_starting_implant(world, mob);
    };
    let word = |rng: &mut Rng| {
        phonetic
            .get(rng.range(0, phonetic.len() as i64 - 1) as usize)
            .cloned()
            .unwrap_or_default()
    };
    let name = item_name(world, device);
    // `setup_unlock_code` (`generate_code`) and `give_uplink`'s `unlock_text`.
    let (code, unlock_text, unlock_note) = if world.get::<ModularComputer>(device).is_some() {
        let number = rng.range(100, 999);
        let code = format!("{number} {}", word(rng));
        (
            code.clone(),
            format!(
                "Ваш аплинк хитро замаскирован под ваш {name}. Просто введите код \"{code}\" в \
                 настройках рингтона, чтобы открыть скрытые возможности."
            ),
            format!("Uplink Passcode: {code} ({name})."),
        )
    } else if world.get::<Radio>(device).is_some() {
        let code = format!("{} {} {}", word(rng), word(rng), word(rng));
        (
            code.clone(),
            format!(
                "Ваш аплинк хитро замаскирован под ваш {name}. Просто скажите \"{code}\" на \
                 частоте {RADIO_TOKEN_UPLINK}, чтобы открыть скрытые возможности."
            ),
            format!("Radio Passcode: {code} ({name}, {RADIO_TOKEN_UPLINK} channel)."),
        )
    } else {
        let code = pen_code(rng);
        let instructions = english_angles(&code);
        (
            code,
            format!(
                "Ваш аплинк хитро замаскирован под ваш {name}. Просто поверните верхнюю часть \
                 ручки {instructions} из исходного положения, чтобы раскрыть скрытые \
                 возможности."
            ),
            format!("Uplink Degrees: {instructions} ({name})."),
        )
    };
    let species = species_key(world, mob);
    let board = traitor_board(world, &role, &species);
    let mut uplink = Uplink::new(mob, TELECRYSTALS_DEFAULT, UPLINK_TRAITORS, &role);
    uplink.unlock_code = code.clone();
    uplink.assigned_species = species;
    uplink.board = board;
    // The window follows `inventory_state` ([`uplink_status`]), not the map distance.
    world.entity_mut(device).insert((uplink, AlwaysState));
    if world.get::<PurchaseLog>(mob).is_none() {
        world.entity_mut(mob).insert(PurchaseLog::default());
    }
    Some(UplinkGiven {
        device,
        code,
        unlock_text,
        unlock_note,
    })
}

/// `generate_code` of a pen: `PEN_ROTATIONS` angles of 1-360, space-separated.
fn pen_code(rng: &mut Rng) -> String {
    (0..PEN_ROTATIONS)
        .map(|_| rng.range(1, 360).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `give_uplink`'s fallback: `new /obj/item/implant/uplink/starting` implanted silently. The
/// given device is the implant's uplink entity; it has no code.
fn give_starting_implant(world: &mut World, mob: Entity) -> Option<UplinkGiven> {
    let id = crate::implants::next_id(world);
    let imp = crate::implants::Implant::new(UPLINK_IMPLANT_STARTING, id)?;
    crate::implants::implant_silent(world, mob, imp).ok()?;
    let device = crate::implants::implants_of(world, mob)
        .iter()
        .find(|i| i.id == id)?
        .part?;
    Some(UplinkGiven {
        device,
        code: String::new(),
        unlock_text: IMPLANT_UNLOCK_TEXT.to_owned(),
        unlock_note: String::new(),
    })
}

/// `/obj/item/implant/uplink/implant(target)`: the implant's uplink (its entity) in `host`, a
/// new one for a new implant (locked, lockable, the type's `starting_tc`), else the removed
/// implant's own `part` again, which `AddComponent` keeps (`COMPONENT_DUPE_UNIQUE`). The host
/// becomes its owner either way (`uplink_handler.owner = target.mind`).
pub fn implant_uplink(world: &mut World, host: Entity, path: &str, part: Option<Entity>) -> Entity {
    let role = role_of(world, host);
    let species = species_key(world, host);
    let board = traitor_board(world, &role, &species);
    if world.get::<PurchaseLog>(host).is_none() {
        world.entity_mut(host).insert(PurchaseLog::default());
    }
    let part = part.filter(|&p| world.get::<Uplink>(p).is_some());
    if let Some(part) = part {
        let mut uplink = world.get_mut::<Uplink>(part).expect("checked above");
        uplink.owner = host;
        uplink.assigned_role = role;
        uplink.assigned_species = species;
        uplink.board = board;
        world
            .entity_mut(part)
            .insert((crate::implants::parts::ImplantPart { host }, ChildOf(host)));
        return part;
    }
    let tc = if is_under(path, UPLINK_IMPLANT_STARTING) {
        TELECRYSTALS_DEFAULT - UPLINK_IMPLANT_TELECRYSTAL_COST
    } else if is_under(path, UPLINK_IMPLANT_PRECHARGED) {
        TELECRYSTALS_PRELOADED_IMPLANT
    } else {
        0
    };
    let mut uplink = Uplink::new(host, tc, UPLINK_TRAITORS, &role);
    uplink.assigned_species = species;
    uplink.board = board;
    world
        .spawn((
            crate::implants::parts::ImplantPart { host },
            uplink,
            AlwaysState,
            DmName {
                name: "имплант аплинка".to_owned(),
                desc: "Sneeki breeki.".to_owned(),
            },
            ChildOf(host),
        ))
        .id()
}

/// tg `implant_activation`: the implant's uplink unlocks and opens for its host.
pub fn implant_activation(world: &mut World, client: Entity, host: Entity, part: Entity) {
    let Some(mut uplink) = world.get_mut::<Uplink>(part) else {
        return;
    };
    uplink.locked = false;
    open_uplink(world, client, host, part);
}

/// `inventory_state` for an uplink: `device` is in `user`'s hands or slots, or implanted in it.
fn carried_by(world: &World, user: Entity, device: Entity) -> bool {
    world
        .get::<Inventory>(user)
        .is_some_and(|i| i.holds(device))
        || crate::implants::parts::host_of(world, device) == Some(user)
}

/// `/obj/item/uplink/nuclear` (`uplink_flag = UPLINK_NUKE_OPS`, `owner` = the operative): an
/// open, unlockable uplink of `tc` telecrystals in `device`.
pub fn give_nuclear_uplink(world: &mut World, owner: Entity, device: Entity, tc: u32) {
    give_op_uplink(world, owner, device, tc, UPLINK_NUKE_OPS);
}

/// [`give_nuclear_uplink`] with the uplink type's flag: `/obj/item/uplink/loneop`
/// (`UPLINK_LONE_OP`), `/obj/item/uplink/clownop` (`UPLINK_CLOWN_OPS`).
pub fn give_op_uplink(world: &mut World, owner: Entity, device: Entity, tc: u32, flag: u32) {
    give_item_uplink(
        world,
        owner,
        device,
        tc,
        flag,
        super::nukeop::ROLE_OPERATIVE,
    );
}

/// `/obj/item/uplink` (`AddComponent(/datum/component/uplink, owner, lockable = FALSE, enabled =
/// TRUE, uplink_flag, starting_tc)`): an open uplink of `tc` telecrystals in `device`, the
/// traitors' catalog for `UPLINK_TRAITORS`, the operatives' for their flags.
pub fn give_item_uplink(
    world: &mut World,
    owner: Entity,
    device: Entity,
    tc: u32,
    flag: u32,
    role: &str,
) {
    let board = world
        .get_resource::<UplinkCatalog>()
        .and_then(|c| {
            if flag == UPLINK_TRAITORS {
                return Some(c.board.clone());
            }
            c.op_boards
                .iter()
                .find(|(f, _)| *f == flag)
                .map(|(_, b)| b.clone())
        })
        .unwrap_or_default();
    let mut uplink = Uplink::new(owner, tc, flag, role);
    // `if(!lockable) active = TRUE; locked = FALSE`.
    uplink.lockable = false;
    uplink.locked = false;
    uplink.active = true;
    uplink.board = board;
    world.entity_mut(device).insert((uplink, AlwaysState));
    // An admin-spawned device has no owner (`Entity::PLACEHOLDER`) and no purchase log.
    if world.get_entity(owner).is_ok() && world.get::<PurchaseLog>(owner).is_none() {
        world.entity_mut(owner).insert(PurchaseLog::default());
    }
}

/// `uplink_devices.dm`: the uplink a ready device of type `path` starts with (`Initialize`'s
/// flag, `tc_amount`, `name`, `debug_mode`, `lockable`), `None` for other types.
fn device_uplink(path: &str) -> Option<(u32, u32, &'static str, bool, bool)> {
    let traitors = (
        UPLINK_TRAITORS,
        TELECRYSTALS_DEFAULT,
        UPLINK_NAME,
        false,
        false,
    );
    if is_under(path, ITEM_UPLINK) {
        let sub = |t: &str| is_under(path, &format!("{ITEM_UPLINK}/{t}"));
        return Some(if sub("nuclear/debug") {
            (
                UPLINK_ALL_SYNDIE_OPS,
                DEBUG_TELECRYSTALS,
                "debug nuclear uplink",
                true,
                false,
            )
        } else if sub("debug") {
            (
                UPLINK_TRAITORS,
                DEBUG_TELECRYSTALS,
                "debug uplink",
                true,
                false,
            )
        } else if sub("nuclear") || sub("nuclear_restricted") {
            (
                UPLINK_NUKE_OPS,
                TELECRYSTALS_DEFAULT,
                UPLINK_NAME,
                false,
                false,
            )
        } else if sub("loneop") {
            (
                UPLINK_LONE_OP,
                TELECRYSTALS_DEFAULT,
                UPLINK_NAME,
                false,
                false,
            )
        } else if sub("clownop") {
            (
                UPLINK_CLOWN_OPS,
                TELECRYSTALS_DEFAULT,
                UPLINK_NAME,
                false,
                false,
            )
        } else if sub("old") {
            (UPLINK_TRAITORS, 10, "dusty radio", false, false)
        } else {
            traitors
        });
    }
    if is_under(path, MULTITOOL_UPLINK) {
        return Some(traitors);
    }
    // `AddComponent(/datum/component/uplink, owner, TRUE, FALSE, UPLINK_TRAITORS, tc_amount)`.
    is_under(path, PEN_UPLINK).then_some((
        UPLINK_TRAITORS,
        TELECRYSTALS_DEFAULT,
        UPLINK_NAME,
        false,
        true,
    ))
}

/// The ready devices' `Initialize` ([`init_device_uplink`]) once they exist.
fn device_uplinks(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    let Ok(item) = items.get(add.entity) else {
        return;
    };
    if device_uplink(&item.path).is_none() {
        return;
    }
    let entity = add.entity;
    commands.queue(move |world: &mut World| {
        init_device_uplink(world, entity);
    });
}

/// `/obj/item/uplink/Initialize` (and the debug, nuclear, lone operative, clown operative and
/// dusty subtypes), `/obj/item/multitool/uplink/Initialize`, `/obj/item/pen/uplink/Initialize`:
/// the device's own uplink, without an owner. A device that already got one (an operative's,
/// [`give_op_uplink`]) keeps it. `true` when it got one.
pub fn init_device_uplink(world: &mut World, item: Entity) -> bool {
    if world.get::<Uplink>(item).is_some() {
        return false;
    }
    let Some((flag, tc, name, debug, lockable)) = world
        .get::<DmItem>(item)
        .and_then(|dm| device_uplink(&dm.path))
    else {
        return false;
    };
    give_item_uplink(world, Entity::PLACEHOLDER, item, tc, flag, "");
    let mut uplink = world.get_mut::<Uplink>(item).expect("just inserted");
    uplink.name = name.to_owned();
    uplink.debug = debug;
    if lockable {
        // `enabled = FALSE`: locked, and the pen uplink gets no unlock code.
        uplink.lockable = true;
        uplink.locked = true;
        uplink.active = false;
    }
    true
}

/// tg `interact` (`COMSIG_ITEM_ATTACK_SELF`): an unlocked uplink opens instead of its device's
/// own use. `false` for a locked one or another item.
pub fn attack_self(world: &mut World, client: Entity, user: Entity, item: Entity) -> bool {
    if !world.get::<Uplink>(item).is_some_and(|u| !u.locked) {
        return false;
    }
    open_uplink(world, client, user, item);
    true
}

/// `on_examine`: the owner is reminded of the code and the failsafe code.
pub fn examine_lines(
    world: &World,
    examiner: Entity,
    target: Entity,
    lines: &mut Vec<crate::examine::Line>,
) {
    let Some(uplink) = world.get::<Uplink>(target).filter(|u| u.owner == examiner) else {
        return;
    };
    let pen = is_pen(world, target);
    let shown = |code: &str| {
        if pen {
            english_angles(code)
        } else {
            code.to_owned()
        }
    };
    let name = item_name(world, target);
    let code = if uplink.unlock_code.is_empty() {
        String::new()
    } else {
        format!(", the code to unlock it is {}", shown(&uplink.unlock_code))
    };
    lines.push((
        Span::Warning,
        format!("{name} contains your hidden uplink{code}."),
    ));
    if let Some(failsafe) = &uplink.failsafe_code {
        lines.push((
            Span::Warning,
            format!("The failsafe code is {}.", shown(failsafe)),
        ));
    }
}

/// On a pen rotation prompt: the pen.
#[derive(Component, Clone, Copy, Debug)]
struct PenPrompt {
    pen: Entity,
}

/// tg `/obj/item/pen/item_ctrl_click`: a pen held by `user` asks for its head's new angle.
/// `false` for anything but a pen. Called from `ClientIntent::CtrlClickSlot`.
pub fn rotate_pen(world: &mut World, client: Entity, user: Entity, pen: Entity) -> bool {
    if !is_pen(world, pen) {
        return false;
    }
    if !world.get::<Inventory>(user).is_some_and(|i| i.holds(pen)) {
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            "You must be holding the pen to continue!",
        );
        return true;
    }
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            user,
            "Rotate Pen Head",
            "What angle would you like to rotate the pen head to? (0-360)",
            PromptKind::Number {
                default: 0.0,
                min: 0.0,
                max: 360.0,
                round: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(PenPrompt { pen });
    true
}

fn pen_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, user, answer) in answers {
        let Some(PenPrompt { pen }) = world.get::<PenPrompt>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Number(deg)) = answer else {
            continue;
        };
        // `can_perform_action(src, FORBID_TELEKINESIS_REACH) || loc != user`, again.
        let held = world.get::<Inventory>(user).is_some_and(|i| i.holds(pen));
        if !deg.is_finite()
            || !held
            || world
                .get::<Stat>(user)
                .is_some_and(|s| *s != Stat::Conscious)
        {
            continue;
        }
        let deg = deg.clamp(0.0, 360.0) as u32;
        tell(
            world,
            user,
            Span::Notice,
            format!("You rotate the top of the pen to {deg} degrees."),
        );
        pen_rotation(world, user, pen, deg);
    }
}

/// tg `pen_rotation` (`COMSIG_PEN_ROTATED`): the last [`PEN_ROTATIONS`] angles of the pen's
/// head; the unlock code's unlocks and opens the uplink, the failsafe code's blows it up.
/// `false` when nothing happened.
pub fn pen_rotation(world: &mut World, user: Entity, pen: Entity, degrees: u32) -> bool {
    let Some(mut uplink) = world.get_mut::<Uplink>(pen) else {
        return false;
    };
    uplink.previous_attempts.push(degrees);
    if uplink.previous_attempts.len() > PEN_ROTATIONS {
        uplink.previous_attempts.remove(0);
    }
    let attempts = uplink
        .previous_attempts
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    // `compare_list(previous_attempts, unlock_code)`: never with no code (the pen uplink).
    if !uplink.unlock_code.is_empty() && attempts == uplink.unlock_code {
        uplink.locked = false;
        uplink.previous_attempts.clear();
        if let Some(client) = world
            .get::<crate::server::PlayerMob>(user)
            .map(|p| p.client)
        {
            open_uplink(world, client, user, pen);
        }
        tell(
            world,
            user,
            Span::Warning,
            "Your pen makes a clicking noise, before quickly rotating back to 0 degrees!",
        );
        return true;
    }
    if uplink.failsafe_code.as_deref() == Some(attempts.as_str()) {
        failsafe(world, pen, Some(user));
        return true;
    }
    false
}

/// `interact`: an unlocked uplink opens its window for `user`.
pub fn open_uplink(world: &mut World, client: Entity, user: Entity, device: Entity) {
    let name = match world.get_mut::<Uplink>(device) {
        Some(mut uplink) => {
            if uplink.locked {
                return;
            }
            uplink.active = true;
            uplink.name.clone()
        }
        None => UPLINK_NAME.to_owned(),
    };
    world.write_message(OpenUi::new::<UplinkUi>(client, user, device, name));
}

/// tg `new_ringtone` (`COMSIG_TABLET_CHANGE_ID`): the unlock code typed as the ringtone of
/// `device` unlocks its uplink and opens the window. `true` when it did (the ringtone stays).
pub fn unlock_by_ringtone(
    world: &mut World,
    client: Entity,
    user: Entity,
    device: Entity,
    ringtone: &str,
) -> bool {
    let Some(mut uplink) = world.get_mut::<Uplink>(device) else {
        return false;
    };
    let typed = ringtone.trim().to_lowercase();
    if typed != uplink.unlock_code.trim().to_lowercase() {
        // `COMPONENT_STOP_RINGTONE_CHANGE` after the failsafe.
        if uplink
            .failsafe_code
            .as_ref()
            .is_some_and(|c| !c.trim().is_empty() && c.trim().to_lowercase() == typed)
        {
            failsafe(world, device, Some(user));
            return true;
        }
        return false;
    }
    uplink.locked = false;
    open_uplink(world, client, user, device);
    world.write_message(SendChat {
        clients: vec![client],
        message: ChatMessage::simple(
            ChatChannel::System,
            Span::Plain,
            "The computer softly beeps.",
        ),
    });
    true
}

/// tg `new_message` on `RADIO_CHANNEL_UPLINK`: the code said into the headset unlocks it.
fn unlock_by_radio(
    mut spoken: MessageReader<Spoke>,
    mobs: Query<&Inventory>,
    mut uplinks: Query<&mut Uplink>,
    mut open: MessageWriter<OpenUi>,
    mut chat: MessageWriter<SendChat>,
    mut commands: Commands,
) {
    for spoke in spoken.read() {
        if spoke.radio != Some(RadioTarget::Channel(RADIO_CHANNEL_UPLINK)) {
            continue;
        }
        let Some(device) = mobs.get(spoke.speaker).ok().and_then(|inv| inv.ears) else {
            continue;
        };
        let Ok(mut uplink) = uplinks.get_mut(device) else {
            continue;
        };
        if !uplink.heard_code(&spoke.text) {
            if uplink.heard_failsafe(&spoke.text) {
                let speaker = spoke.speaker;
                commands.queue(move |world: &mut World| failsafe(world, device, Some(speaker)));
            }
            continue;
        }
        uplink.locked = false;
        uplink.active = true;
        open.write(OpenUi::new::<UplinkUi>(
            spoke.client,
            spoke.speaker,
            device,
            uplink.name.clone(),
        ));
        chat.write(SendChat {
            clients: vec![spoke.client],
            message: ChatMessage::simple(
                ChatChannel::System,
                Span::Plain,
                "As you whisper the code into your headset, a soft chime fills your ears.",
            ),
        });
    }
}

/// Whether a transmission of `text` from `device` on `channel` is swallowed by its uplink (tg
/// `COMPONENT_CANNOT_USE_RADIO` from `new_message`). `crate::radio` asks before transmitting.
pub fn swallows(uplink: Option<&Uplink>, channel: Option<RadioTarget>, text: &str) -> bool {
    channel == Some(RadioTarget::Channel(RADIO_CHANNEL_UPLINK))
        && uplink.is_some_and(|u| u.heard_code(text))
}

/// `ui_state` `inventory_state` + `ui_act`'s `if(!active) return`: the device must be active
/// and in the user's hands or slots; an unconscious user sees it disabled.
fn uplink_status(
    mut windows: Query<&mut UiWindow>,
    uplinks: Query<&Uplink>,
    users: Query<(&Inventory, Option<&Stat>)>,
    implanted: Query<&crate::implants::parts::ImplantPart>,
) {
    for mut window in &mut windows {
        if window.interface != <UplinkUi as ss13_tgui::UiInterface>::NAME {
            continue;
        }
        let active = uplinks.get(window.source).is_ok_and(|u| u.active);
        let user = users.get(window.actor).ok();
        let held = user.is_some_and(|(inv, _)| inv.holds(window.source))
            || implanted
                .get(window.source)
                .is_ok_and(|p| p.host == window.actor);
        if !active || !held {
            window.cap_status(UiStatus::Close);
        } else if user.is_some_and(|(_, stat)| stat.is_some_and(|s| *s != Stat::Conscious)) {
            window.cap_status(UiStatus::Disabled);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UplinkAct {
    Buy(String),
    BuyRawTc,
    Lock,
    RenegotiateObjectives,
}

impl ServerUi for UplinkUi {
    type Source = &'static Uplink;
    type UserParam = Query<'static, 'static, (), With<PlayerJob>>;
    type Act = UplinkAct;

    fn static_data(uplink: &Uplink) -> UplinkStatic {
        UplinkStatic {
            lockable: uplink.lockable,
            ..(*uplink.board).clone()
        }
    }

    fn data(
        uplink: &Uplink,
        user: Entity,
        crew: &SystemParamItem<'_, '_, Self::UserParam>,
    ) -> UplinkData {
        let mut current_stock: Vec<(String, i32)> = uplink
            .item_stock
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        current_stock.sort();
        UplinkData {
            telecrystals: uplink.telecrystals,
            joined_population: crew.iter().count() as u32,
            primary_objectives: uplink.primary_objectives.clone(),
            purchased_items: uplink.purchases.len() as u32,
            // `shop_locked && !data.debug`: no dimmer over a debug uplink.
            shop_locked: uplink.shop_locked && !uplink.debug,
            current_stock,
            // `user.mind == uplink_handler.owner && can_replace_objectives`.
            can_renegotiate: uplink.can_renegotiate && user == uplink.owner,
        }
    }

    fn parse_act(action: &str, params: &UiParams) -> Result<UplinkAct, UiReject> {
        match action {
            BUY => params
                .get("path")
                .filter(|p| p.starts_with("/datum/uplink_item/"))
                .map(|p| UplinkAct::Buy(p.to_owned()))
                .ok_or_else(|| UiReject::BadParams("path: expected an uplink item type".into())),
            BUY_RAW_TC => Ok(UplinkAct::BuyRawTc),
            LOCK => Ok(UplinkAct::Lock),
            RENEGOTIATE_OBJECTIVES => Ok(UplinkAct::RenegotiateObjectives),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

/// Why a purchase was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuyReject {
    NoUplink,
    Inactive,
    NotHeld,
    UnknownItem,
    NotSold,
    ShopLocked,
    LocksOtherPurchases,
    Population,
    Telecrystals,
    OutOfStock,
    NoPrototype,
    /// The failsafe code on a device without an unlock code ("doesn't support code entry").
    NoCodeEntry,
}

/// `can_purchase_item` against the live world.
fn can_purchase(world: &mut World, uplink: &Uplink, item: &UplinkItemDef) -> Result<(), BuyReject> {
    if uplink.shop_locked {
        return Err(BuyReject::ShopLocked);
    }
    if item.lock_other_purchases && !uplink.purchases.is_empty() {
        return Err(BuyReject::LocksOtherPurchases);
    }
    if !check_if_restricted(uplink, item) {
        return Err(BuyReject::NotSold);
    }
    let joined = world
        .query_filtered::<(), With<PlayerJob>>()
        .iter(world)
        .count() as u32;
    if joined < item.population_minimum {
        return Err(BuyReject::Population);
    }
    if uplink.telecrystals < item.cost {
        return Err(BuyReject::Telecrystals);
    }
    if uplink
        .item_stock
        .get(stock_key(item))
        .is_some_and(|&n| n <= 0)
    {
        return Err(BuyReject::OutOfStock);
    }
    Ok(())
}

/// tg `check_if_restricted` without `can_be_bought`: sold to the uplink's flag, role and
/// species.
pub fn check_if_restricted(uplink: &Uplink, item: &UplinkItemDef) -> bool {
    let restricted = (!item.restricted_roles.is_empty()
        && !item.restricted_roles.contains(&uplink.assigned_role))
        || (!item.restricted_species.is_empty()
            && !item.restricted_species.contains(&uplink.assigned_species));
    item.purchasable_from & uplink.uplink_flag != 0 && !restricted
}

/// `can_purchase_item` of `uplink` for the catalog item `item` (`debug_mode` passes all).
pub fn can_purchase_item(world: &mut World, uplink: &Uplink, item: &UplinkItemDef) -> bool {
    uplink.debug || can_purchase(world, uplink, item).is_ok()
}

/// `uplink_handler.purchase_item` with every check against the live world. Returns the item.
pub fn purchase(
    world: &mut World,
    user: Entity,
    device: Entity,
    path: &str,
) -> Result<Entity, BuyReject> {
    let uplink = world
        .get::<Uplink>(device)
        .cloned()
        .ok_or(BuyReject::NoUplink)?;
    if !uplink.active || uplink.locked {
        return Err(BuyReject::Inactive);
    }
    if !carried_by(world, user, device) {
        return Err(BuyReject::NotHeld);
    }
    let catalog = world.resource::<UplinkCatalog>();
    let item = uplink
        .item_def(catalog, path)
        .ok_or(BuyReject::UnknownItem)?;
    // `can_purchase_item` (`debug_mode` skips it).
    if !uplink.debug {
        can_purchase(world, &uplink, &item)?;
    }
    if item.path == FAILSAFE_ITEM {
        return buy_failsafe(world, user, device, &item);
    }
    // `/datum/uplink_item/contractor/can_be_bought`: the shop needs the contractor hub.
    if is_under(&item.path, super::contractor::SHOP_ROOT)
        && world
            .get::<super::contractor::ContractorHub>(uplink.owner)
            .is_none()
    {
        return Err(BuyReject::NotSold);
    }
    if item.path == super::contractor::REROLL_ITEM {
        return buy_reroll(world, user, device, &item);
    }
    // `bundles_tc/random/purchase`: another item bought instead.
    if item.path == super::surplus::RANDOM_ITEM {
        return super::surplus::buy_random(world, user, device);
    }
    // `bundles_tc/surplus/spawn_item`: a filled crate sent by pod.
    let surplus = is_under(&item.path, super::surplus::SURPLUS_ITEM);
    let spawned = if surplus {
        super::surplus::spawn_crate(world, user, &uplink, &item)
    } else {
        spawn_template(world, &item.item)
    };
    let spawned = spawned.ok_or(BuyReject::NoPrototype)?;
    let mut uplink = world.get_mut::<Uplink>(device).expect("checked above");
    // A shared key's stock exists from the start (`item_stock`'s initial value).
    let key = stock_key(&item).to_owned();
    if item.limited_stock != -1 {
        uplink
            .item_stock
            .entry(key.clone())
            .or_insert(item.limited_stock);
    }
    if let Some(left) = uplink.item_stock.get_mut(&key) {
        *left -= 1;
    }
    uplink.telecrystals = uplink.telecrystals.saturating_sub(item.cost);
    if !uplink.purchases.iter().any(|p| p == path) {
        uplink.purchases.push(path.to_owned());
    }
    if item.lock_other_purchases {
        uplink.shop_locked = true;
    }
    let owner = uplink.owner;
    // `contract_kit/purchase`: the contractor shop joins `extra_purchasable`.
    if item.path == super::contractor::CONTRACT_KIT_ITEM {
        add_extra_items(world, device, &super::contractor::SHOP_ITEMS);
    }
    if surplus {
        if let Some(mut log) = world.get_mut::<PurchaseLog>(owner) {
            log.log(&item.name, item.cost);
        }
        super::surplus::log_loot(world, owner, spawned);
        info!(
            "uplink: {user} bought {} for {} TC ({} left)",
            item.name,
            item.cost,
            world.get::<Uplink>(device).map_or(0, |u| u.telecrystals)
        );
        return Ok(spawned);
    }
    let Some(in_hand) = hand_or_floor(world, user, spawned, &item.item) else {
        return Err(BuyReject::NotHeld);
    };
    // `badass/balloon/spawn_item`: `notify_ghosts`, as a line to every ghost.
    if item.path == BALLOON_ITEM {
        let text = format!(
            "{} has purchased a BADASS Syndicate Balloon!",
            crate::security::name_of(world, user)
        );
        for ghost in crate::ghost_poll::ghosts(world) {
            crate::tools::tell_mob(world, ghost, Span::GhostAlert, &text);
        }
    }
    if item.path != TELECRYSTAL_ITEM
        && let Some(mut log) = world.get_mut::<PurchaseLog>(owner)
    {
        log.log(&item.name, item.cost);
    }
    let name = capitalize(&item_name(world, spawned));
    let text = if in_hand {
        format!("{name} материализуется в вашей руке!")
    } else {
        format!("{name} материализуется на полу!")
    };
    if let Some(client) = world
        .get::<crate::server::PlayerMob>(user)
        .map(|p| p.client)
    {
        world.write_message(SendChat {
            clients: vec![client],
            message: ChatMessage::simple(ChatChannel::System, Span::BoldNotice, text),
        });
    }
    info!(
        "uplink: {user} bought {} for {} TC ({} left)",
        item.name,
        item.cost,
        world.get::<Uplink>(device).map_or(0, |u| u.telecrystals)
    );
    Ok(spawned)
}

/// `spawn_item`: the fresh `spawned` (of type `item`) into `user`'s hands, the active hand
/// first; else (or not an item: a mech) onto their tile. `Some(true)` in a hand; `None` (it is
/// gone) when `user` is nowhere.
pub fn hand_or_floor(world: &mut World, user: Entity, spawned: Entity, item: &str) -> Option<bool> {
    crate::storage::finish_item(world, spawned, 0);
    let is_item = world.get::<DmItem>(spawned).is_some();
    let hand = world.get::<Inventory>(user).and_then(|inventory| {
        [inventory.active, 1 - inventory.active]
            .into_iter()
            .find(|&h| is_item && inventory.hands[h].is_none())
    });
    let pos = crate::explosions::turf_of(world, user);
    match (hand, pos) {
        (Some(hand), _) => {
            world
                .entity_mut(spawned)
                .insert((Networked, CarriedBy(user)));
            world
                .get_mut::<Inventory>(user)
                .expect("checked above")
                .hands[hand] = Some(spawned);
            Some(true)
        }
        (None, Some(pos)) => {
            world.entity_mut(spawned).insert((Networked, pos));
            // tg `new spawn_path(get_turf(user))` runs a crate's (the hats crate) and the
            // mech's `Initialize`.
            if !is_item {
                crate::closets::kinds::make_closet(world, spawned);
            }
            if !is_item
                && world
                    .get_resource::<crate::mecha::core::MechaDb>()
                    .is_some_and(|db| db.mech(item).is_some())
            {
                crate::mecha::core::init_mech(world, spawned, item, false);
            }
            Some(false)
        }
        (None, None) => {
            world.entity_mut(spawned).despawn();
            None
        }
    }
}

/// `spawn_item_for_generic_use(user)` of the catalog's uplink item `path`: its item in `user`'s
/// hands or at their feet ([`hand_or_floor`]). `None` without a catalog entry or prototype.
pub fn spawn_for_generic_use(
    world: &mut World,
    user: Entity,
    path: &str,
) -> Option<(Entity, bool)> {
    let spawned = world.resource_scope(|world, catalog: Mut<UplinkCatalog>| {
        let item = catalog.item(path)?;
        let template = catalog.templates.get(&item.item)?;
        Some((template.spawn(world, None), item.item.clone()))
    });
    let (spawned, item) = spawned?;
    hand_or_floor(world, user, spawned, &item).map(|in_hand| (spawned, in_hand))
}

/// Whether the catalog can spawn the uplink item `path` (it has a prototype).
pub fn can_spawn(catalog: &UplinkCatalog, path: &str) -> bool {
    catalog
        .item(path)
        .is_some_and(|i| catalog.templates.contains_key(&i.item))
}

/// `extra_purchasable += new uplink_item`: catalog items (sold to nobody by themselves) offered
/// by this uplink, in their own category.
pub fn add_extra_items(world: &mut World, device: Entity, paths: &[&str]) {
    let Some(uplink) = world.get::<Uplink>(device) else {
        return;
    };
    let flag = uplink.uplink_flag;
    let catalog = world.resource::<UplinkCatalog>();
    let extra: Vec<UplinkItemDef> = paths
        .iter()
        .filter(|p| !uplink.sales.iter().any(|s| s.path == **p))
        .filter_map(|p| catalog.item(p).cloned())
        .map(|mut i| {
            i.purchasable_from = flag;
            i
        })
        .collect();
    if extra.is_empty() {
        return;
    }
    let mut board = (*uplink.board).clone();
    board
        .items
        .extend(extra.iter().map(|i| record(i, &catalog.templates)));
    let mut data = catalog.data.clone();
    for i in &extra {
        if !data.uplink_categories.contains(&i.category) {
            data.uplink_categories.push(i.category.clone());
        }
    }
    board.categories = categories_of(&data, &board.items);
    let mut uplink = world.get_mut::<Uplink>(device).expect("checked above");
    uplink.sales.extend(extra);
    uplink.board = Arc::new(board);
}

/// `/datum/uplink_item/contractor/reroll/spawn_item`: new contracts, nothing spawns. Returns
/// the device.
fn buy_reroll(
    world: &mut World,
    user: Entity,
    device: Entity,
    item: &UplinkItemDef,
) -> Result<Entity, BuyReject> {
    let owner = world
        .get::<Uplink>(device)
        .ok_or(BuyReject::NoUplink)?
        .owner;
    if !super::contractor::reroll(world, owner) {
        return Err(BuyReject::NotSold);
    }
    let mut uplink = world.get_mut::<Uplink>(device).expect("checked above");
    if item.limited_stock != -1 {
        *uplink
            .item_stock
            .entry(stock_key(item).to_owned())
            .or_insert(item.limited_stock) -= 1;
    }
    uplink.telecrystals = uplink.telecrystals.saturating_sub(item.cost);
    if !uplink.purchases.iter().any(|p| p == &item.path) {
        uplink.purchases.push(item.path.clone());
    }
    if let Some(mut log) = world.get_mut::<PurchaseLog>(owner) {
        log.log(&item.name, item.cost);
    }
    info!("uplink: {user} rerolled the contracts of {owner}");
    Ok(device)
}

/// `/datum/uplink_item/device_tools/failsafe/spawn_item`: a new failsafe code (never the
/// unlock code), noted in the traitor's memory and told to the buyer. Returns the device.
// tg spends the telecrystals before finding out that an implant cannot take codes; here a
// device without an unlock code refuses before charging.
fn buy_failsafe(
    world: &mut World,
    user: Entity,
    device: Entity,
    item: &UplinkItemDef,
) -> Result<Entity, BuyReject> {
    let uplink = world.get::<Uplink>(device).ok_or(BuyReject::NoUplink)?;
    if uplink.unlock_code.is_empty() {
        tell(
            world,
            user,
            Span::Warning,
            "This device doesn't support code entry!",
        );
        return Err(BuyReject::NoCodeEntry);
    }
    let phonetic = world
        .resource::<UplinkCatalog>()
        .data
        .phonetic_alphabet
        .clone();
    let mut rng = world
        .remove_resource::<super::dynamic::DynamicRng>()
        .map_or_else(|| Rng::new(device.to_bits()), |r| r.0);
    let code = generate_code(world, device, &phonetic, &mut rng);
    world.insert_resource(super::dynamic::DynamicRng(rng));
    let mut uplink = world.get_mut::<Uplink>(device).expect("checked above");
    uplink.telecrystals = uplink.telecrystals.saturating_sub(item.cost);
    if !uplink.purchases.iter().any(|p| p == &item.path) {
        uplink.purchases.push(item.path.clone());
    }
    uplink.failsafe_code = Some(code.clone());
    let owner = uplink.owner;
    if let Some(mut log) = world.get_mut::<PurchaseLog>(owner) {
        log.log(&item.name, item.cost);
    }
    let traitor = world.get_mut::<super::traitor::Traitor>(user).map(|mut t| {
        t.memory
            .push_str(&format!("\nUplink Failsafe Code: {code}"));
        t.failsafe_code = Some(code.clone());
    });
    let recall = if traitor.is_some() {
        " You may check your antagonist info to recall this."
    } else {
        ""
    };
    tell(
        world,
        user,
        Span::Warning,
        format!("The new failsafe code for this uplink is now: {code}.{recall}"),
    );
    Ok(device)
}

/// A line to `mob`'s player.
fn tell(world: &mut World, mob: Entity, span: Span, text: impl Into<String>) {
    if let Some(client) = world.get::<crate::server::PlayerMob>(mob).map(|p| p.client) {
        world.write_message(SendChat {
            clients: vec![client],
            message: ChatMessage::simple(ChatChannel::System, span, text),
        });
    }
}

/// On a `buy_raw_tc` prompt: the uplink it withdraws from.
#[derive(Component, Clone, Copy, Debug)]
struct RawTcPrompt {
    device: Entity,
}

/// `ui_act("buy_raw_tc")`: an active uplink with telecrystals asks how many.
fn ask_raw_tc(world: &mut World, client: Entity, user: Entity, device: Entity) {
    let Some(tc) = world
        .get::<Uplink>(device)
        .filter(|u| u.active)
        .map(|u| u.telecrystals)
    else {
        return;
    };
    if tc == 0 {
        return;
    }
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            user,
            "Buy Raw TC",
            "How many raw telecrystals to buy?",
            PromptKind::Number {
                default: f64::from(tc),
                min: 0.0,
                max: f64::from(tc),
                round: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(RawTcPrompt { device });
}

fn raw_tc_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, user, answer) in answers {
        let Some(RawTcPrompt { device }) = world.get::<RawTcPrompt>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Number(amount)) = answer else {
            continue;
        };
        // `!desired_amount || desired_amount < 1`.
        if !amount.is_finite() || amount < 1.0 {
            continue;
        }
        if let Err(reason) = purchase_raw_tc(world, user, device, amount as u32) {
            debug!("raw telecrystals for {user} refused: {reason:?}");
        }
    }
}

/// `uplink_handler.purchase_raw_tc`, re-checked after the prompt: the uplink is still active
/// and held, the shop is not locked and has the telecrystals. The stack goes into the hands.
pub fn purchase_raw_tc(
    world: &mut World,
    user: Entity,
    device: Entity,
    amount: u32,
) -> Result<Entity, BuyReject> {
    let uplink = world.get::<Uplink>(device).ok_or(BuyReject::NoUplink)?;
    if !uplink.active || uplink.locked {
        return Err(BuyReject::Inactive);
    }
    if uplink.shop_locked {
        return Err(BuyReject::ShopLocked);
    }
    if amount == 0 || uplink.telecrystals < amount {
        return Err(BuyReject::Telecrystals);
    }
    if !carried_by(world, user, device) {
        return Err(BuyReject::NotHeld);
    }
    let pos = world
        .get::<TilePos>(user)
        .copied()
        .ok_or(BuyReject::NotHeld)?;
    let stack = crate::construction::spawn_stack(world, TELECRYSTAL, pos, amount)
        .ok_or(BuyReject::NoPrototype)?;
    world
        .get_mut::<Uplink>(device)
        .expect("checked above")
        .telecrystals -= amount;
    let inventory = world.get::<Inventory>(user).cloned().unwrap_or_default();
    crate::storage::put_in_hands(world, user, &inventory, stack);
    info!("uplink: {user} withdrew {amount} raw telecrystals");
    Ok(stack)
}

/// tg `OnAttackBy` -> `load_tc`: a telecrystal stack used on an active uplink charges it with
/// the whole stack. False for anything else (an inactive uplink lets the click through).
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    let is_tc = world
        .get::<DmItem>(held)
        .is_some_and(|i| is_under(&i.path, TELECRYSTAL));
    if is_tc && target == mob {
        press_tc(world, client, mob, held);
        return true;
    }
    if !is_tc || !world.get::<Uplink>(target).is_some_and(|u| u.active) {
        return false;
    }
    let amount = crate::tools::stack_amount(world, held);
    let (tc_name, device_name) = (item_name(world, held), item_name(world, target));
    world
        .get_mut::<Uplink>(target)
        .expect("checked above")
        .telecrystals += amount;
    world.despawn(held);
    world.write_message(SendChat {
        clients: vec![client],
        message: ChatMessage::simple(
            ChatChannel::System,
            Span::Notice,
            format!("You slot {tc_name} into {device_name} and charge its internal uplink."),
        ),
    });
    info!("uplink: loaded {amount} telecrystals into {target}");
    true
}

/// `/obj/item/stack/telecrystal/interact_with_atom` on its user: the stack charges the first
/// uplink implant in them (locked or not), else nothing happens (`ITEM_INTERACT_BLOCKING`).
fn press_tc(world: &mut World, client: Entity, mob: Entity, stack: Entity) {
    let Some(part) = crate::implants::implants_of(world, mob)
        .iter()
        .filter(|i| i.kind == crate::implants::ImplantKind::Uplink)
        .find_map(|i| i.part.filter(|&p| world.get::<Uplink>(p).is_some()))
    else {
        return;
    };
    let amount = crate::tools::stack_amount(world, stack);
    let tc_name = item_name(world, stack);
    world
        .get_mut::<Uplink>(part)
        .expect("checked above")
        .telecrystals += amount;
    world.despawn(stack);
    crate::tools::tell(
        world,
        client,
        Span::Notice,
        format!("You press {tc_name} onto yourself and charge your hidden uplink."),
    );
    info!("uplink: {mob} charged their uplink implant with {amount} telecrystals");
}

use ss13_chat::capitalize;

/// `ui_act`: `buy`, `buy_raw_tc`, `lock` and `renegotiate_objectives`.
fn uplink_acts(world: &mut World, mut acts: Local<MessageCursor<UiActed<UplinkUi>>>) {
    let pending: Vec<(Entity, Entity, Entity, UplinkAct)> = acts
        .read(world.resource::<Messages<UiActed<UplinkUi>>>())
        .map(|a| (a.client, a.actor, a.source, a.act.clone()))
        .collect();
    for (client, user, device, act) in pending {
        if !world.get::<Uplink>(device).is_some_and(|u| u.active) {
            continue;
        }
        match act {
            UplinkAct::BuyRawTc => ask_raw_tc(world, client, user, device),
            UplinkAct::RenegotiateObjectives => {
                if world
                    .get::<Uplink>(device)
                    .is_some_and(|u| u.can_renegotiate && u.owner == user)
                {
                    super::traitor::ask_custom_objective(world, client, user);
                }
            }
            UplinkAct::Buy(path) => {
                if let Err(reason) = purchase(world, user, device, &path) {
                    debug!("uplink purchase of {path} by {user} refused: {reason:?}");
                }
            }
            // `lock_uplink`: the window closes through [`uplink_status`].
            UplinkAct::Lock => {
                if let Some(mut uplink) = world.get_mut::<Uplink>(device)
                    && uplink.lockable
                {
                    uplink.active = false;
                    uplink.locked = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_mapload::antag::UplinkItemDef;

    fn catalog(items: Vec<UplinkItemDef>) -> UplinkCatalog {
        UplinkCatalog {
            data: AntagData {
                uplink_items: items,
                ..default()
            },
            ..default()
        }
    }

    fn def(path: &str, cost: u32) -> UplinkItemDef {
        UplinkItemDef {
            path: path.into(),
            name: path.into(),
            item: "/obj/item/toy".into(),
            cost,
            purchasable_from: UPLINK_TRAITORS,
            limited_stock: -1,
            ..default()
        }
    }

    /// A user holding an unlocked uplink with `tc`; no item prototypes, so a purchase that
    /// passes every check stops at `NoPrototype`.
    fn world(tc: u32) -> (World, Entity, Entity) {
        let mut world = World::new();
        let mut cheap = def("/datum/uplink_item/a", 1);
        cheap.limited_stock = 1;
        let mut balloon = def("/datum/uplink_item/balloon", 2);
        balloon.lock_other_purchases = true;
        let mut nukie = def("/datum/uplink_item/nukie", 1);
        nukie.purchasable_from = 1 << 1;
        world.insert_resource(catalog(vec![
            cheap,
            balloon,
            nukie,
            def("/datum/uplink_item/big", 30),
        ]));
        let user = world.spawn(TilePos::new(1, 1, 1)).id();
        let device = world.spawn(CarriedBy(user)).id();
        world.entity_mut(user).insert(Inventory {
            ears: Some(device),
            ..default()
        });
        let mut uplink = Uplink::new(user, tc, UPLINK_TRAITORS, "");
        uplink.unlock_code = "Альфа Браво Чарли".into();
        uplink.locked = false;
        uplink.active = true;
        world.entity_mut(device).insert(uplink);
        (world, user, device)
    }

    /// The syndi-kits share one stock per uplink; a sale keeps a stock of its own.
    #[test]
    fn shared_stock_keys_limit_every_item_of_the_key() {
        let (mut world, user, device) = world(50);
        let kit = |path: &str| UplinkItemDef {
            stock_key: SHARED_STOCK_KITS.into(),
            ..def(path, 20)
        };
        world.insert_resource(catalog(vec![
            kit("/datum/uplink_item/bundles_tc/bundle_a"),
            kit("/datum/uplink_item/bundles_tc/bundle_b"),
            def("/datum/uplink_item/a", 1),
        ]));
        let buy = |world: &mut World, path: &str| purchase(world, user, device, path).err();
        // One kit left at the start: past every check, only the prototype is missing here.
        assert_eq!(
            world.get::<Uplink>(device).unwrap().item_stock[SHARED_STOCK_KITS],
            1
        );
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/bundles_tc/bundle_b"),
            Some(BuyReject::NoPrototype)
        );
        world
            .get_mut::<Uplink>(device)
            .unwrap()
            .item_stock
            .insert(SHARED_STOCK_KITS.into(), 0);
        for path in [
            "/datum/uplink_item/bundles_tc/bundle_a",
            "/datum/uplink_item/bundles_tc/bundle_b",
        ] {
            assert_eq!(buy(&mut world, path), Some(BuyReject::OutOfStock));
        }
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/a"),
            Some(BuyReject::NoPrototype)
        );
        let sales = create_sales(
            1,
            "Discounts",
            &[kit("/datum/uplink_item/bundles_tc/bundle_a")],
            &mut Rng::new(1),
        );
        let sale = &sales[0];
        assert_eq!(
            stock_key(sale),
            "/datum/uplink_item/bundles_tc/bundle_a?sale"
        );
        let record = record(
            &kit("/datum/uplink_item/bundles_tc/bundle_a"),
            &HashMap::new(),
        );
        assert_eq!(record.stock_key, SHARED_STOCK_KITS);
    }

    /// The random item buys nothing (and spends nothing) when no item can be bought.
    #[test]
    fn a_random_item_with_nothing_to_pick_spends_nothing() {
        let (mut world, user, device) = world(20);
        world.insert_resource(catalog(vec![def(super::super::surplus::RANDOM_ITEM, 0)]));
        assert_eq!(
            purchase(&mut world, user, device, super::super::surplus::RANDOM_ITEM),
            Ok(device)
        );
        let uplink = world.get::<Uplink>(device).unwrap();
        assert_eq!(uplink.telecrystals, 20);
        assert!(uplink.purchases.is_empty());
    }

    /// Items restricted to other roles are not listed; the role's own are.
    #[test]
    fn the_window_hides_other_roles_items() {
        let mut hook = def("/datum/uplink_item/role_restricted/meathook", 11);
        hook.restricted_roles = vec!["Cook".into()];
        hook.category = "Role-Restricted".into();
        let mut toolbox = def("/datum/uplink_item/device_tools/toolbox", 1);
        toolbox.category = "Misc. Gadgets".into();
        let mut catalog = catalog(vec![hook, toolbox]);
        catalog.data.uplink_categories = vec!["Misc. Gadgets".into(), "Role-Restricted".into()];
        let items: Vec<UplinkItemRecord> = catalog
            .data
            .uplink_items
            .iter()
            .map(|i| record(i, &HashMap::new()))
            .collect();
        let board = Arc::new(UplinkStatic {
            categories: categories_of(&catalog.data, &items),
            items,
            lockable: true,
        });
        let ids = |b: &UplinkStatic| b.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
        let cook = board_for_role(&catalog, &board, "Cook", "human");
        assert_eq!(ids(&cook).len(), 2);
        let clown = board_for_role(&catalog, &board, "Clown", "human");
        assert_eq!(ids(&clown), ["/datum/uplink_item/device_tools/toolbox"]);
        assert_eq!(clown.categories, ["Misc. Gadgets"]);
    }

    #[test]
    fn purchases_are_checked_at_the_moment_of_effect() {
        let (mut world, user, device) = world(20);
        let buy = |world: &mut World, path: &str| purchase(world, user, device, path).err();
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/a"),
            Some(BuyReject::NoPrototype)
        );
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/x"),
            Some(BuyReject::UnknownItem)
        );
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/nukie"),
            Some(BuyReject::NotSold)
        );
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/big"),
            Some(BuyReject::Telecrystals)
        );
        // Out of stock, a shop locked by an earlier purchase, a lock-other item after one.
        world
            .get_mut::<Uplink>(device)
            .unwrap()
            .item_stock
            .insert("/datum/uplink_item/a".into(), 0);
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/a"),
            Some(BuyReject::OutOfStock)
        );
        world.get_mut::<Uplink>(device).unwrap().purchases = vec!["x".into()];
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/balloon"),
            Some(BuyReject::LocksOtherPurchases)
        );
        world.get_mut::<Uplink>(device).unwrap().shop_locked = true;
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/big"),
            Some(BuyReject::ShopLocked)
        );
        // Not in the user's slots any more; locked.
        world.get_mut::<Inventory>(user).unwrap().ears = None;
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/a"),
            Some(BuyReject::NotHeld)
        );
        world.get_mut::<Uplink>(device).unwrap().locked = true;
        assert_eq!(
            buy(&mut world, "/datum/uplink_item/a"),
            Some(BuyReject::Inactive)
        );
        // Nothing was spent by refused purchases.
        assert_eq!(world.get::<Uplink>(device).unwrap().telecrystals, 20);
    }

    #[test]
    fn sales_are_discounted_copies_one_per_category() {
        let item = |path: &str, cost, category: &str| UplinkItemDef {
            category: category.into(),
            ..def(path, cost)
        };
        let eligible = [
            item("/datum/uplink_item/a", 10, "A"),
            item("/datum/uplink_item/b", 8, "A"),
            item("/datum/uplink_item/c", 20, "B"),
            item("/datum/uplink_item/d", 4, "C"),
        ];
        for seed in 0..50 {
            let mut rng = Rng::new(seed);
            let sales = create_sales(6, "Discounted Gear", &eligible, &mut rng);
            assert_eq!(sales.len(), 3, "one per category");
            for sale in &sales {
                let base = sale.path.strip_suffix(SALE_SUFFIX).expect("a sale id");
                let original = eligible.iter().find(|i| i.path == base).unwrap();
                assert_eq!(sale.category, "Discounted Gear");
                assert!(sale.cost >= 1 && sale.cost < original.cost, "{sale:?}");
                assert!(sale.name.ends_with("% off!)"), "{}", sale.name);
                if original.cost >= 20 {
                    // Half the discount: 12.5%, 25% or 37.5% off 20.
                    assert!([17, 15, 12].contains(&sale.cost), "{}", sale.cost);
                }
            }
            let mut originals: Vec<&str> = sales
                .iter()
                .map(|s| {
                    eligible
                        .iter()
                        .find(|i| format!("{}{SALE_SUFFIX}", i.path) == s.path)
                        .unwrap()
                        .category
                        .as_str()
                })
                .collect();
            originals.sort();
            assert_eq!(originals, ["A", "B", "C"]);
        }
        let mut rng = Rng::new(1);
        assert_eq!(create_sales(2, "D", &eligible, &mut rng).len(), 2);
    }

    #[test]
    fn sale_copies_and_the_failsafe_are_bought_from_the_uplink() {
        let (mut world, user, device) = world(20);
        let mut sale = def("/datum/uplink_item/big?sale", 15);
        sale.category = "Discounted Gear".into();
        world.get_mut::<Uplink>(device).unwrap().sales = vec![sale];
        // The sale passes every check (no prototype here); a sale id the uplink lacks does not.
        assert_eq!(
            purchase(&mut world, user, device, "/datum/uplink_item/big?sale").err(),
            Some(BuyReject::NoPrototype)
        );
        assert_eq!(
            purchase(&mut world, user, device, "/datum/uplink_item/a?sale").err(),
            Some(BuyReject::UnknownItem)
        );
        // The failsafe: a second code, not the unlock code, heard on the uplink channel.
        world
            .resource_mut::<UplinkCatalog>()
            .data
            .uplink_items
            .push(def(FAILSAFE_ITEM, 1));
        world.resource_mut::<UplinkCatalog>().data.phonetic_alphabet =
            ["Альфа", "Браво", "Чарли", "Дельта"]
                .map(str::to_owned)
                .to_vec();
        assert_eq!(
            purchase(&mut world, user, device, FAILSAFE_ITEM),
            Ok(device)
        );
        let uplink = world.get::<Uplink>(device).unwrap();
        assert_eq!(uplink.telecrystals, 19);
        let code = uplink.failsafe_code.clone().expect("a failsafe code");
        assert_ne!(code, uplink.unlock_code);
        assert_eq!(code.split(' ').count(), 3, "a radio's code: {code}");
        assert!(uplink.heard_failsafe(&format!("ну {code}")));
        assert!(!uplink.heard_failsafe("Альфа"));
        // Without an unlock code (a nuclear uplink) nothing is charged.
        world.get_mut::<Uplink>(device).unwrap().unlock_code.clear();
        assert_eq!(
            purchase(&mut world, user, device, FAILSAFE_ITEM).err(),
            Some(BuyReject::NoCodeEntry)
        );
        assert_eq!(world.get::<Uplink>(device).unwrap().telecrystals, 19);
    }

    #[test]
    fn telecrystals_load_into_an_active_uplink_only() {
        let (mut world, user, device) = world(3);
        world.init_resource::<Messages<SendChat>>();
        let client = world.spawn_empty().id();
        let crystals = |world: &mut World| {
            world
                .spawn((
                    DmItem {
                        path: TELECRYSTAL.into(),
                        ..default()
                    },
                    crate::tools::Stack { amount: 5 },
                ))
                .id()
        };
        let tc = crystals(&mut world);
        assert!(item_interaction(&mut world, client, user, tc, device));
        assert_eq!(world.get::<Uplink>(device).unwrap().telecrystals, 8);
        assert!(world.get_entity(tc).is_err(), "the stack is used up");
        world.get_mut::<Uplink>(device).unwrap().active = false;
        let tc = crystals(&mut world);
        assert!(!item_interaction(&mut world, client, user, tc, device));
        assert_eq!(world.get::<Uplink>(device).unwrap().telecrystals, 8);
        // Raw telecrystals: refused on an inactive uplink, or past the balance.
        assert_eq!(
            purchase_raw_tc(&mut world, user, device, 2).err(),
            Some(BuyReject::Inactive)
        );
        world.get_mut::<Uplink>(device).unwrap().active = true;
        assert_eq!(
            purchase_raw_tc(&mut world, user, device, 9).err(),
            Some(BuyReject::Telecrystals)
        );
    }

    #[test]
    fn the_code_unlocks_only_on_the_uplink_channel() {
        let (world, _, device) = world(20);
        let uplink = world.get::<Uplink>(device);
        let channel = Some(RadioTarget::Channel(RADIO_CHANNEL_UPLINK));
        assert!(swallows(uplink, channel, "эээ альфа браво чарли!"));
        assert!(!swallows(uplink, channel, "альфа браво"));
        assert!(!swallows(
            uplink,
            Some(RadioTarget::Headset),
            "Альфа Браво Чарли"
        ));
        assert!(!swallows(None, channel, "Альфа Браво Чарли"));
        let mut log = PurchaseLog::default();
        log.log("Toolbox", 1);
        log.log("Toolbox", 1);
        log.log("Balloon", 20);
        assert_eq!(log.entries.len(), 2);
        assert_eq!((log.entries[0].amount, log.total_spent), (2, 22));
    }
}
