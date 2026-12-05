//! Hands, tg's human equipment slots and ID access (server), after tg `code/modules/mob/inventory.dm`,
//! `code/_onclick/click.dm` and `code/modules/jobs/access.dm`.
//!
//! An item in an inventory leaves the world: it loses `TilePos` (so the spatial index and
//! replication drop it) and gets [`CarriedBy`]; dropping gives the position back. "Item" is
//! [`DmItem`]: the converter puts it on `/obj/item` and its subtypes only.
//!
//! Intents, each validated against the live world when it is applied (one exclusive pass, so a
//! second client's pickup in the same tick sees the first one's effect). Clicks arrive checked
//! for sight and reach by `crate::click`:
//! - `Click` on a visible item next to the mob with the active hand empty picks it up (tg
//!   `attack_hand` -> `attempt_pickup` -> `put_in_active_hand`);
//! - `Click` with an item in the active hand on a table or rack next to the mob puts it there (tg
//!   `table_place_act`: on a table at the clicked point), out of combat mode; on a free tile next
//!   to the mob, at the clicked point (not tg: there the floor ignores items);
//! - `SwapHands` (X) and a middle click (tg `cycle_hand`), `DropActive` (Q, `dropItemToGround`:
//!   up to 6 pixels off the tile's center);
//! - `ClickSlot`: a hand slot selects that hand, an equipment slot equips the active hand's item
//!   (tg `can_equip` rules) or takes the worn item into the empty hand (tg `attack_ui`);
//!   `AltClickSlot` alt-clicks the item in a slot (a gas tank toggles internals), `CtrlClickSlot`
//!   ctrl-clicks it (a pen's head rotates).
//!
//! Every module's part of the click chain (tg `attack_self`, `attack_hand`, `item_interaction`)
//! is a handler it registers in [`crate::click_handlers`]; the core steps stay here.
//!
//! The mob's look and HUD ([`HudData`], sent through tgui as [`InventoryHudUi`]) are recomputed
//! only when its [`Inventory`] changes.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmClothing, DmItem, DmObj, DmWeight, IconIndex};
use ss13_net::server::IntentReceived;
use ss13_shared::chat::Span;
use ss13_shared::protocol::{ClickModifiers, ClientIntent, InventorySlot};
use ss13_shared::{Appearance, IconStateId, TilePos};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiSystems};
use ss13_world::{Density, Mover, SpatialIndex, WorldSystems};

use crate::click::{ClickResolved, ResolveClicks};
use crate::click_handlers::{self, AddClickHandler, ClickCtx, ClickPhase};
use crate::doors::Door;
use crate::health::Stat;
use crate::hud::{HudData, HudIcon, InventoryHudUi};
use crate::human::layers::{
    BACK_LAYER, BELT_LAYER, EARS_LAYER, FACEMASK_LAYER, GLASSES_LAYER, GLOVES_LAYER, HANDS_LAYER,
    HEAD_LAYER, ID_LAYER, NECK_LAYER, SHOES_LAYER, SUIT_LAYER, SUIT_STORE_LAYER, UNIFORM_LAYER,
};
use crate::human::{HumanAppearances, HumanLook, has_worn_sprites};
use crate::server::{PlayerMob, Players};

/// `ITEM_SLOT_ID` (`code/__DEFINES/inventory.dm`).
pub const ITEM_SLOT_ID: u32 = 1 << 8;
/// `WEIGHT_CLASS_TINY`, `POCKET_WEIGHT_CLASS` (`WEIGHT_CLASS_SMALL`), `WEIGHT_CLASS_BULKY`.
const WEIGHT_CLASS_TINY: u8 = 1;
const POCKET_WEIGHT_CLASS: u8 = 2;
const WEIGHT_CLASS_BULKY: u8 = 4;
/// `GLOB.any_suit_storage` (`code/__DEFINES/inventory.dm`): fit any suit's storage slot.
const ANY_SUIT_STORAGE: [&str; 22] = [
    "/obj/item/clipboard",
    "/obj/item/flashlight",
    "/obj/item/tank/internals/emergency_oxygen",
    "/obj/item/tank/internals/plasmaman",
    "/obj/item/vaporizer",
    "/obj/item/lighter",
    "/obj/item/pen",
    "/obj/item/modular_computer/pda",
    "/obj/item/toy/plush",
    "/obj/item/radio",
    "/obj/item/storage/bag/books",
    "/obj/item/storage/fancy/cigarettes",
    "/obj/item/tank/jetpack/captain",
    "/obj/item/stack/spacecash",
    "/obj/item/storage/wallet",
    "/obj/item/folder",
    "/obj/item/storage/box/matches",
    "/obj/item/cigarette",
    "/obj/item/gun/energy/laser/bluetag",
    "/obj/item/gun/energy/laser/redtag",
    "/obj/item/storage/belt/holster",
    "/obj/item/storage/belt/sheath",
];
/// `build_worn_icon` default file of the ID slot (`update_worn_id`).
const ID_WORN_DMI: &str = "icons/mob/clothing/id.dmi";
/// `DEFAULT_UNIFORM_FILE`, `DEFAULT_SHOES_FILE` (`update_worn_undersuit`, `update_worn_shoes`).
const UNIFORM_WORN_DMI: &str = "icons/mob/clothing/under/default.dmi";
pub(crate) const SHOES_WORN_DMI: &str = "icons/mob/clothing/feet.dmi";
/// `update_worn_back` default file.
pub(crate) const BACK_WORN_DMI: &str = "icons/mob/clothing/back.dmi";
/// `update_worn_ears` default file.
const EARS_WORN_DMI: &str = "icons/mob/clothing/ears.dmi";

/// What tg gives an assistant's ID: `/datum/id_trim/job/assistant` has no minimal access and
/// `ACCESS_MAINT_TUNNELS` as extra access; the default config (`JOBS_HAVE_MINIMAL_ACCESS` off)
/// grants `minimal | extra`.
// shortcut: the low-population default; with `JOBS_HAVE_MINIMAL_ACCESS` (or over
// `MINIMAL_ACCESS_THRESHOLD` players) tg gives none. Read the config once jobs exist.
pub const ASSISTANT_ACCESS: [&str; 1] = ["maint_tunnels"];

/// A mob's hands and worn slots. Every entity in it carries [`CarriedBy`] that mob.
#[derive(Component, Debug, Default, Clone, PartialEq, Eq)]
pub struct Inventory {
    /// Left, right (tg held indexes 1, 2).
    pub hands: [Option<Entity>; 2],
    /// Index into `hands`; tg starts with the left hand (`active_hand_index = 1`).
    pub active: usize,
    pub id: Option<Entity>,
    pub uniform: Option<Entity>,
    pub shoes: Option<Entity>,
    pub back: Option<Entity>,
    pub head: Option<Entity>,
    pub mask: Option<Entity>,
    pub neck: Option<Entity>,
    pub eyes: Option<Entity>,
    pub ears: Option<Entity>,
    pub gloves: Option<Entity>,
    pub suit: Option<Entity>,
    pub suit_storage: Option<Entity>,
    pub belt: Option<Entity>,
    /// Left, right.
    pub pockets: [Option<Entity>; 2],
}

/// Every slot of a human, hands first.
pub const ALL_SLOTS: [InventorySlot; 17] = [
    InventorySlot::LeftHand,
    InventorySlot::RightHand,
    InventorySlot::Id,
    InventorySlot::Uniform,
    InventorySlot::Shoes,
    InventorySlot::Back,
    InventorySlot::Head,
    InventorySlot::Mask,
    InventorySlot::Neck,
    InventorySlot::Eyes,
    InventorySlot::Ears,
    InventorySlot::Gloves,
    InventorySlot::Suit,
    InventorySlot::SuitStorage,
    InventorySlot::Belt,
    InventorySlot::LeftPocket,
    InventorySlot::RightPocket,
];

/// tg `ITEM_SLOT_*` bit of a slot (`code/__DEFINES/inventory.dm`).
pub fn slot_bit(slot: InventorySlot) -> u32 {
    match slot {
        InventorySlot::Suit => 1 << 0,
        InventorySlot::Uniform => 1 << 1,
        InventorySlot::Gloves => 1 << 2,
        InventorySlot::Eyes => 1 << 3,
        InventorySlot::Ears => 1 << 4,
        InventorySlot::Mask => 1 << 5,
        InventorySlot::Head => 1 << 6,
        InventorySlot::Shoes => 1 << 7,
        InventorySlot::Id => ITEM_SLOT_ID,
        InventorySlot::Belt => 1 << 9,
        InventorySlot::Back => 1 << 10,
        InventorySlot::Neck => 1 << 11,
        InventorySlot::LeftHand | InventorySlot::RightHand => 1 << 12,
        InventorySlot::SuitStorage => 1 << 13,
        InventorySlot::LeftPocket => 1 << 14,
        InventorySlot::RightPocket => 1 << 15,
    }
}

impl Inventory {
    pub fn active_item(&self) -> Option<Entity> {
        self.hands[self.active]
    }

    pub fn slot(&self, slot: InventorySlot) -> Option<Entity> {
        match slot {
            InventorySlot::LeftHand => self.hands[0],
            InventorySlot::RightHand => self.hands[1],
            InventorySlot::Id => self.id,
            InventorySlot::Uniform => self.uniform,
            InventorySlot::Shoes => self.shoes,
            InventorySlot::Back => self.back,
            InventorySlot::Head => self.head,
            InventorySlot::Mask => self.mask,
            InventorySlot::Neck => self.neck,
            InventorySlot::Eyes => self.eyes,
            InventorySlot::Ears => self.ears,
            InventorySlot::Gloves => self.gloves,
            InventorySlot::Suit => self.suit,
            InventorySlot::SuitStorage => self.suit_storage,
            InventorySlot::Belt => self.belt,
            InventorySlot::LeftPocket => self.pockets[0],
            InventorySlot::RightPocket => self.pockets[1],
        }
    }

    pub fn slot_mut(&mut self, slot: InventorySlot) -> &mut Option<Entity> {
        match slot {
            InventorySlot::LeftHand => &mut self.hands[0],
            InventorySlot::RightHand => &mut self.hands[1],
            InventorySlot::Id => &mut self.id,
            InventorySlot::Uniform => &mut self.uniform,
            InventorySlot::Shoes => &mut self.shoes,
            InventorySlot::Back => &mut self.back,
            InventorySlot::Head => &mut self.head,
            InventorySlot::Mask => &mut self.mask,
            InventorySlot::Neck => &mut self.neck,
            InventorySlot::Eyes => &mut self.eyes,
            InventorySlot::Ears => &mut self.ears,
            InventorySlot::Gloves => &mut self.gloves,
            InventorySlot::Suit => &mut self.suit,
            InventorySlot::SuitStorage => &mut self.suit_storage,
            InventorySlot::Belt => &mut self.belt,
            InventorySlot::LeftPocket => &mut self.pockets[0],
            InventorySlot::RightPocket => &mut self.pockets[1],
        }
    }

    /// The slot `item` is in.
    pub fn slot_of(&self, item: Entity) -> Option<InventorySlot> {
        ALL_SLOTS.into_iter().find(|&s| self.slot(s) == Some(item))
    }

    pub fn holds(&self, item: Entity) -> bool {
        self.slot_of(item).is_some()
    }

    /// tg `get_equipped_items()`: everything worn, not held.
    pub fn equipped(&self) -> impl Iterator<Item = Entity> + '_ {
        ALL_SLOTS[2..].iter().filter_map(|&s| self.slot(s))
    }

    /// Where tg's `get_idcard(hand_first = TRUE)` looks: active hand, other hand, ID slot.
    pub fn id_search(&self) -> impl Iterator<Item = Entity> {
        [
            self.hands[self.active],
            self.hands[1 - self.active],
            self.id,
            self.belt,
        ]
        .into_iter()
        .flatten()
    }

    /// The access of the ID tg's `get_idcard(hand_first = TRUE)` finds: active hand, other
    /// hand, the ID slot, then the belt (a card, or the card in a PDA there). `None` without
    /// any ID.
    pub fn access<'a>(&self, cards: &'a IdCards) -> Option<&'a [String]> {
        self.id_search().find_map(|e| cards.access_of(e))
    }

    /// The card entity `get_idcard(hand_first = TRUE)` finds.
    pub fn id_card(&self, world: &World) -> Option<Entity> {
        self.id_search().find_map(|e| get_id(world, e))
    }
}

/// tg `GetID()`: an ID card is its own ID; a modular computer (PDA) gives the card in its ID
/// slot, by reference, so access changes reach whoever uses the PDA at once.
pub fn get_id(world: &World, item: Entity) -> Option<Entity> {
    if world.get::<IdCard>(item).is_some() {
        return Some(item);
    }
    // `/obj/item/storage/wallet/GetID`: its `front_id`.
    if let Some(card) = wallet_id(world, item) {
        return Some(card);
    }
    world
        .get::<crate::modpc::pda::ModularComputer>(item)?
        .stored_id
        .filter(|&card| world.get::<IdCard>(card).is_some())
}

/// A wallet's `front_id` (`crate::wallet`).
fn wallet_id(world: &World, item: Entity) -> Option<Entity> {
    crate::wallet::front_id(world, item)
}

/// tg `GetAccess()` of the ID-holding `item` [`get_id`] accepts: a wallet's `combined_access`,
/// else its card's access.
pub fn item_access(world: &World, item: Entity) -> Option<Vec<String>> {
    let card = get_id(world, item)?;
    if crate::wallet::is_wallet(world, item) {
        return Some(crate::wallet::combined_access(world, item));
    }
    world.get::<IdCard>(card).map(|c| c.access.clone())
}

/// [`get_id`] for systems.
#[derive(bevy::ecs::system::SystemParam)]
pub struct IdCards<'w, 's> {
    cards: Query<'w, 's, &'static IdCard>,
    computers: Query<'w, 's, &'static crate::modpc::pda::ModularComputer>,
    wallets: Query<'w, 's, (&'static DmItem, &'static crate::storage::Stored)>,
    magnetic: Query<'w, 's, (), With<crate::wallet::MagneticId>>,
    wallet_access: Query<'w, 's, &'static crate::wallet::WalletAccess>,
}

impl IdCards<'_, '_> {
    /// The ID card `item` is or holds.
    pub fn id_of(&self, item: Entity) -> Option<Entity> {
        if self.cards.contains(item) {
            return Some(item);
        }
        // A wallet's `front_id` (see [`get_id`]).
        if let Ok((dm, stored)) = self.wallets.get(item)
            && ss13_mapload::fidelity::is_under(&dm.path, crate::wallet::WALLET)
            && let Some(card) = crate::wallet::pick_front(stored.items().iter().filter_map(|&e| {
                let card = self.cards.get(e).ok()?;
                Some((e, self.magnetic.contains(e), card.access.as_slice()))
            }))
        {
            return Some(card);
        }
        self.computers
            .get(item)
            .ok()?
            .stored_id
            .filter(|&card| self.cards.contains(card))
    }

    pub fn card(&self, item: Entity) -> Option<&IdCard> {
        self.cards.get(self.id_of(item)?).ok()
    }

    /// [`item_access`]: a wallet's `combined_access` (kept by `crate::wallet`), else the card's.
    pub fn access_of(&self, item: Entity) -> Option<&[String]> {
        let card = self.card(item)?;
        match self.wallet_access.get(item) {
            Ok(combined) if !combined.0.is_empty() => Some(combined.0.as_slice()),
            _ => Some(card.access.as_slice()),
        }
    }
}

/// On an item inside a mob's [`Inventory`]. Despawning the mob despawns what it carries, like
/// tg deleting a mob's contents.
#[derive(Component, Debug)]
#[relationship(relationship_target = Carried)]
pub struct CarriedBy(pub Entity);

#[derive(Component, Debug, Default)]
#[relationship_target(relationship = CarriedBy, linked_spawn)]
pub struct Carried(Vec<Entity>);

/// tg `TRAIT_NODROP`: the item cannot leave its slot by the wearer's hands (drop, place, slot
/// clicks, storage, throws) or be stripped; its granter takes it away (a changeling's arm blade
/// and chitin).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct NoDrop;

/// Whether `item` is stuck to its holder ([`NoDrop`]).
pub fn no_drop(world: &World, item: Entity) -> bool {
    world.get::<NoDrop>(item).is_some()
}

/// Live access of an ID card (tg `/obj/item/card/id::access`), from [`DmItem::access`] when the
/// card is created (`crate::storage::finish_item`).
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct IdCard {
    pub access: Vec<String>,
}

/// The access of the ID tg's `get_idcard(hand_first = TRUE)` finds on `mob` (a card or the card
/// in a PDA: active hand, other hand, ID slot, belt); empty without one.
pub fn mob_access(world: &World, mob: Entity) -> Vec<String> {
    let mut access = world
        .get::<Inventory>(mob)
        .and_then(|i| i.id_search().find_map(|e| item_access(world, e)))
        .unwrap_or_default();
    // The `simple_access` of an anagraphic abductor gland (`crate::antag::abductor`) and of a
    // drone (`crate::silicon::drones`).
    // shortcut: the station's accesses, not tg's `REGION_ALL_GLOBAL` (CentCom, Syndicate, away).
    if world
        .get::<crate::antag::abductor::server::GlandAccess>(mob)
        .is_some()
        || world.get::<crate::silicon::drones::Drone>(mob).is_some()
    {
        for a in crate::id_access::all_station_access() {
            if !access.iter().any(|o| o == a) {
                access.push(a.to_owned());
            }
        }
    }
    access
}

/// tg `allowed(user)` by ID alone ([`mob_access`] against the requirements); each caller adds
/// its own silicon rule.
pub fn id_allowed(
    world: &World,
    mob: Entity,
    req_access: &[String],
    req_one_access: &[String],
) -> bool {
    check_access(req_access, req_one_access, &mob_access(world, mob))
}

/// tg `check_access_list`: no requirement opens for anyone; otherwise every `req_access` entry
/// and, if `req_one_access` is set, one of its entries must be in `access` (no ID = no access).
pub fn check_access(req_access: &[String], req_one_access: &[String], access: &[String]) -> bool {
    if req_access.is_empty() && req_one_access.is_empty() {
        return true;
    }
    if access.is_empty() {
        return false;
    }
    req_access.iter().all(|r| access.contains(r))
        && (req_one_access.is_empty() || req_one_access.iter().any(|r| access.contains(r)))
}

impl ServerUi for InventoryHudUi {
    type Source = &'static HudData;
    type UserParam = ();
    type Act = ();

    fn static_data(_: &HudData) {}

    fn data(source: &HudData, _: Entity, _: &()) -> HudData {
        source.clone()
    }
}

pub struct InventoryServerPlugin;

impl Plugin for InventoryServerPlugin {
    fn build(&self, app: &mut App) {
        // The core steps of the click chain between the modules' hooks (priorities in
        // `crate::click_handlers`).
        // The other hand's storage opens or takes the active hand's item.
        app.add_click_handler(ClickPhase::OtherHand, 500, |w, c| {
            crate::storage::storage_of(w, c.target).is_some_and(|storage| {
                crate::storage::click_storage(w, c.client, c.mob, storage);
                true
            })
        })
        // A cyborg's module never leaves it (`TRAIT_NODROP`), nor does a `NoDrop` item.
        .add_click_handler(ClickPhase::HeldOnTarget, 4600, |w, c| {
            c.held.is_some_and(|held| {
                w.get::<crate::silicon::cyborg::RobotModule>(held).is_some() || no_drop(w, held)
            })
        })
        // tg `attackby` of a storage item: the held item goes in.
        .add_click_handler(ClickPhase::HeldOnTarget, 4700, |w, c| {
            c.held.is_some_and(|held| {
                crate::storage::storage_of(w, c.target).is_some_and(|storage| {
                    crate::storage::insert_from_hand(w, held, storage);
                    true
                })
            })
        });
        app.register_ui::<InventoryHudUi>()
            .add_systems(
                Update,
                (inventory_intents, refresh_mobs)
                    .chain()
                    .after(WorldSystems::Movement)
                    .after(ResolveClicks)
                    .after(crate::medical::MedicalClicks)
                    .before(UiSystems::Open),
            )
            .add_systems(Update, handling_sounds.after(refresh_mobs))
            .add_observer(forget_carried);
    }
}

/// `PICKUP_SOUND_VOLUME`, `DROP_SOUND_VOLUME`, `EQUIP_SOUND_VOLUME`, `YEET_SOUND_VOLUME`
/// (`code/__DEFINES/sound.dm`).
const PICKUP_SOUND_VOLUME: f32 = 15.0;
const DROP_SOUND_VOLUME: f32 = 20.0;
const EQUIP_SOUND_VOLUME: f32 = 30.0;
pub(crate) const YEET_SOUND_VOLUME: f32 = 90.0;

/// tg `sound_chain`: `playsound(src, sound, volume, sound_vary, ignore_walls = FALSE)`;
/// nothing without a sound.
pub(crate) fn item_sound(world: &mut World, at: TilePos, item: Entity, sound: &str, volume: f32) {
    let vary = world.get::<DmItem>(item).is_some_and(|d| d.sound_vary);
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(at, sound, volume, vary).ignore_walls(false),
    );
}

/// What every slot of a mob held when [`handling_sounds`] last looked.
#[derive(Component, Debug, Default)]
struct SlotsHeard([Option<Entity>; ALL_SLOTS.len()]);

/// tg `/obj/item/equipped`: an item newly in a slot it fits plays its `equip_sound`, else one
/// newly in a hand its `pickup_sound`. A mob seen for the first time records its slots
/// silently (tg `initial`: the outfit it spawned with).
// shortcut: `equipped` is seen from the slot contents, so an item put back into the slot it
// left in the same tick is not heard; add a per-move hook if that ever matters.
fn handling_sounds(
    mut commands: Commands,
    mut mobs: Query<
        (
            Entity,
            &Inventory,
            Option<&mut SlotsHeard>,
            Option<&TilePos>,
        ),
        Changed<Inventory>,
    >,
    items: Query<&DmItem>,
    mut sounds: Option<ResMut<Messages<crate::sound::PlaySound>>>,
) {
    for (mob, inventory, heard, at) in &mut mobs {
        let now = ALL_SLOTS.map(|s| inventory.slot(s));
        let Some(mut heard) = heard else {
            commands.entity(mob).insert(SlotsHeard(now));
            continue;
        };
        let before = std::mem::replace(&mut heard.0, now);
        let (Some(&at), Some(sounds)) = (at, sounds.as_mut()) else {
            continue;
        };
        for (i, slot) in ALL_SLOTS.into_iter().enumerate() {
            let Some(item) = now[i].filter(|&e| before[i] != Some(e)) else {
                continue;
            };
            let Ok(dm) = items.get(item) else {
                continue;
            };
            let hand = matches!(slot, InventorySlot::LeftHand | InventorySlot::RightHand);
            let (sound, volume) =
                if dm.slot_flags & slot_bit(slot) != 0 && !dm.equip_sound.is_empty() {
                    (&dm.equip_sound, EQUIP_SOUND_VOLUME)
                } else if hand {
                    (&dm.pickup_sound, PICKUP_SOUND_VOLUME)
                } else {
                    continue;
                };
            if !sound.is_empty() {
                sounds.write(
                    crate::sound::PlaySound::new(at, sound.clone(), volume, dm.sound_vary)
                        .ignore_walls(false),
                );
            }
        }
    }
}

/// An item left an inventory by any path (dropped, despawned): its slot empties.
fn forget_carried(
    remove: On<Remove<CarriedBy>>,
    carried: Query<&CarriedBy>,
    mut inventories: Query<&mut Inventory>,
) {
    let item = remove.entity;
    let Ok(&CarriedBy(mob)) = carried.get(item) else {
        return;
    };
    if let Ok(mut inventory) = inventories.get_mut(mob)
        && let Some(slot) = inventory.slot_of(item)
    {
        *inventory.slot_mut(slot) = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    /// A resolved click (seen, adjacent, by the client's living mob) on `target`, then at
    /// `pos`.
    Click {
        target: Entity,
        pos: TilePos,
        modifiers: ClickModifiers,
    },
    Swap,
    Drop,
    Slot(InventorySlot),
    AltSlot(InventorySlot),
    CtrlSlot(InventorySlot),
    RightSlot(InventorySlot),
    QuickEquip,
    SmartEquip(InventorySlot),
    AccessoryDraw,
}

/// Every action, in the order it arrived (the network caps intents per client per tick): keys
/// and slot clicks first, then world clicks (one per client per tick, `crate::click`).
pub(crate) fn inventory_intents(
    world: &mut World,
    mut intents: Local<MessageCursor<IntentReceived>>,
    mut clicks: Local<MessageCursor<ClickResolved>>,
    mut middle: Local<MessageCursor<crate::click::MiddleClick>>,
) {
    let mut actions: Vec<(Entity, Action)> = intents
        .read(world.resource::<Messages<IntentReceived>>())
        .filter_map(|i| {
            let action = match i.intent {
                ClientIntent::SwapHands => Action::Swap,
                ClientIntent::DropActive => Action::Drop,
                ClientIntent::ClickSlot(slot) => Action::Slot(slot),
                ClientIntent::AltClickSlot(slot) => Action::AltSlot(slot),
                ClientIntent::CtrlClickSlot(slot) => Action::CtrlSlot(slot),
                ClientIntent::RightClickSlot(slot) => Action::RightSlot(slot),
                ClientIntent::QuickEquip => Action::QuickEquip,
                ClientIntent::SmartEquip(slot) => Action::SmartEquip(slot),
                ClientIntent::QuickAccessoryDraw => Action::AccessoryDraw,
                _ => return None,
            };
            Some((i.client, action))
        })
        .collect();
    // tg `MiddleClickOn` -> `cycle_hand`: with two hands, the other one.
    actions.extend(
        middle
            .read(world.resource::<Messages<crate::click::MiddleClick>>())
            .map(|m| (m.client, Action::Swap)),
    );
    actions.extend(
        clicks
            .read(world.resource::<Messages<ClickResolved>>())
            .map(|c| {
                let action = Action::Click {
                    target: c.target,
                    pos: c.target_pos,
                    modifiers: c.modifiers,
                };
                (c.client, action)
            }),
    );
    for (client, action) in actions {
        apply(world, client, action);
    }
}

/// The client's conscious mob (tg `TRAIT_HANDS_BLOCKED` from crit, stuns, handcuffs;
/// `TRAIT_INCAPACITATED`): on the map, with hands.
fn actor(world: &World, client: Entity) -> Option<(Entity, TilePos)> {
    let mob = world.resource::<Players>().mob(client)?;
    let entity = world.get_entity(mob).ok()?;
    if entity.get::<Stat>() != Some(&Stat::Conscious) || !entity.contains::<Inventory>() {
        return None;
    }
    let traits = crate::status_effects::incapacitation(world, mob);
    if traits.hands_blocked || traits.incapacitated {
        return None;
    }
    entity.get::<PlayerMob>().filter(|p| p.client == client)?;
    Some((mob, *entity.get::<TilePos>()?))
}

fn apply(world: &mut World, client: Entity, action: Action) {
    let Some((mob, mob_pos)) = actor(world, client) else {
        return;
    };
    // tg `/atom/movable/screen/inventory/Click`: nothing during the click cooldown.
    let now = world.resource::<Time>().elapsed_secs_f64();
    if matches!(action, Action::Slot(_))
        && world
            .get::<crate::combat::NextMove>(mob)
            .is_some_and(|n| now < n.0)
    {
        return;
    }
    let inventory = world
        .get::<Inventory>(mob)
        .expect("checked by actor")
        .clone();
    match action {
        // tg `perform_hand_swap` on a cyborg: `cycle_modules`, three slots.
        Action::Swap
            if world
                .get::<crate::silicon::cyborg::ModuleSlots>(mob)
                .is_some() =>
        {
            crate::silicon::cyborg::cycle_modules(world, mob);
        }
        Action::Swap => set_active(world, mob, 1 - inventory.active),
        Action::Slot(slot @ (InventorySlot::LeftHand | InventorySlot::RightHand)) => {
            let hand = usize::from(slot == InventorySlot::RightHand);
            // The item in the other hand is clicked, not the slot (tg draws held items over
            // their slots): the active hand's item is used (tg `attack_self`), the other hand's
            // takes the active hand's item or opens (a storage); else the hand is selected.
            if let Some(item) = inventory.hands[hand] {
                let ctx = ClickCtx {
                    client,
                    mob,
                    mob_pos,
                    held: inventory.active_item(),
                    target: item,
                    pos: mob_pos,
                    modifiers: ClickModifiers::default(),
                    active_hand: inventory.active,
                };
                let phase = if hand == inventory.active {
                    ClickPhase::AttackSelf
                } else {
                    ClickPhase::OtherHand
                };
                if click_handlers::run(world, phase, &ctx) {
                    return;
                }
            }
            set_active(world, mob, hand);
        }
        // A cyborg's back slot is its model's module storage; it has no other slots.
        Action::Slot(slot)
            if crate::silicon::cyborg::inventory_action(
                world,
                client,
                mob,
                if slot == InventorySlot::Back {
                    crate::silicon::cyborg::CyborgAction::Back
                } else {
                    crate::silicon::cyborg::CyborgAction::OtherSlot
                },
            ) => {}
        Action::Slot(slot) => click_equip_slot(world, client, mob, mob_pos, &inventory, slot),
        // tg `click_alt` of the item in the slot: a gas tank toggles internals.
        // tg `attack_self_secondary` of the active hand's item.
        Action::RightSlot(slot) => {
            let active = if inventory.active == 0 {
                InventorySlot::LeftHand
            } else {
                InventorySlot::RightHand
            };
            if slot == active
                && let Some(item) = inventory.slot(slot)
                && crate::atmos::is_analyzer(world, item)
            {
                crate::atmos::open_analyzer(world, client, mob, item);
            } else if slot == active
                && let Some(item) = inventory.slot(slot)
                && crate::devices::broadcast_camera::rename(world, client, mob, item)
            {
                // A broadcast camera's name.
            } else if slot == active
                && let Some(item) = inventory.slot(slot)
                && crate::forensics::spoofer::toggle_mode(world, mob, item)
            {
                // The forensics spoofer scans or applies.
            } else if slot == active
                && let Some(item) = inventory.slot(slot)
                && crate::devices::jammer::toggle(world, mob, item)
            {
                // A radio jammer turns on or off.
            } else if slot == active
                && let Some(item) = inventory.slot(slot)
                && crate::bar::shake_soda(world, mob, item)
            {
                // A closed soda can is shaken up.
            } else if slot == active
                && let Some(item) = inventory.slot(slot)
                && crate::service::art::palette_menu(world, client, mob, item)
            {
                // A paint palette's or spray can's colours (`/datum/component/palette`).
            } else if slot != active
                && inventory.active_item().is_none()
                && let Some(item) = inventory.slot(slot)
                && crate::stacks::split_prompt(world, client, mob, item)
            {
                // `/obj/item/stack/attack_hand_secondary`: how many to take out.
            } else if let Some(item) = inventory.slot(slot)
                && crate::duffelbag::attack_hand_secondary(world, client, mob, item)
            {
                // A duffel bag zips up.
            } else if let Some(item) = inventory.slot(slot)
                && crate::fancy::attack_hand_secondary(world, mob, item)
            {
                // A cigarette pack gives a cigarette.
            } else if let Some(item) = inventory.slot(slot)
                && world.get::<crate::storage::Storage>(item).is_some()
            {
                // `/datum/storage` `COMSIG_ATOM_ATTACK_HAND_SECONDARY`: `open_storage`.
                crate::storage::open_view(world, client, mob, item);
            } else if let Some(item) = inventory.slot(slot) {
                // A jumpsuit's sensors (`attack_self_secondary`, `attack_hand_secondary`).
                crate::clothing::right_click_slot(world, client, mob, item);
            }
        }
        // tg `item_ctrl_click` of the item in the slot.
        Action::CtrlSlot(slot) => {
            if let Some(item) = inventory.slot(slot)
                && !crate::clothing::spacesuit::ctrl_click(world, client, mob, item)
            {
                crate::antag::uplink::rotate_pen(world, client, mob, item);
            }
        }
        Action::AltSlot(slot) => {
            if let Some(item) = inventory.slot(slot)
                && crate::defenses::barricades::toggle_barrier(world, client, item)
            {
                // A barrier grenade's mode changed.
            } else if let Some(item) = inventory.slot(slot)
                && world.get::<crate::internals::TankAir>(item).is_some()
            {
                crate::internals::toggle(world, client, mob, item);
            } else if let Some(item) = inventory.slot(slot)
                && crate::atmos::is_analyzer(world, item)
            {
                crate::atmos::barometer(world, client, mob, item);
            } else if let Some(item) = inventory.slot(slot)
                && crate::forensics::server::clear_logs(world, client, item)
            {
                // The forensic scanner's log is cleared.
            } else if let Some(item) = inventory.slot(slot)
                && crate::bar::click_alt(world, client, mob, item)
            {
                // A shaker's custom drinks, a cup lid, a bottle cap.
            } else if let Some(item) = inventory.slot(slot)
                && crate::radiation::geiger_alt_click(world, client, item)
            {
                // The Geiger counter's level is cleared.
            } else if let Some(item) = inventory.slot(slot)
                && crate::radio::click_alt(world, client, item)
            {
                // A command headset switches its loud mode.
            } else if let Some(item) = inventory.slot(slot)
                && crate::service::server::click_alt(world, client, mob, item)
            {
                // A paper is folded into a plane.
            } else if let Some(item) = inventory.slot(slot)
                && crate::clothing::click_alt(world, client, mob, item)
            {
                // A jumpsuit's style, a toggle suit, a breath mask.
            } else if let Some(item) = inventory.slot(slot)
                && crate::cargo::money::click_alt(world, client, mob, item)
            {
                // A holochip splits, an ID card withdraws.
            } else if let Some(item) = inventory.slot(slot)
                && crate::science::quantum_pad::click_alt(world, client, mob, item)
            {
                // A quantum keycard unlinks.
            } else if let Some(item) = inventory.slot(slot)
                && crate::extinguisher::click_alt(world, client, mob, item)
            {
                // An extinguisher is emptied.
            } else if let Some(item) = inventory.slot(slot)
                && crate::crayons::toggle_cap(world, client, item)
            {
                // A spray can's cap.
            } else if let Some(item) = inventory.slot(slot)
                && crate::devices::broadcast_camera::click_alt(world, mob, item)
            {
                // A broadcast camera's microphone.
            } else if let Some(item) = inventory.slot(slot)
                && crate::fancy::click_alt(world, mob, item)
            {
                // A cigarette pack gives its lighter or a cigarette.
            } else if let Some(item) = inventory.slot(slot) {
                // A PDA gives back its ID.
                crate::modpc::pda::alt_click(world, mob, item);
            }
        }
        // tg `/datum/keybinding/human/can_use`: `ishuman`.
        Action::QuickEquip | Action::SmartEquip(_) | Action::AccessoryDraw
            if world
                .get::<crate::silicon::cyborg::ModuleSlots>(mob)
                .is_some()
                || world.get::<crate::dextrous::Dextrous>(mob).is_some() => {}
        Action::QuickEquip => quick_equip(world, client, mob, &inventory),
        Action::SmartEquip(slot) => smart_equip(world, client, mob, &inventory, slot),
        Action::AccessoryDraw => quick_accessory_draw(world, client, mob, &inventory),
        Action::Drop
            if crate::silicon::cyborg::inventory_action(
                world,
                client,
                mob,
                crate::silicon::cyborg::CyborgAction::Drop,
            ) => {}
        // `/obj/item/mod/module/dropkey`: an extended MOD device goes back in.
        Action::Drop if crate::modsuit::modules::device_dropkey(world, mob) => {}
        Action::Drop => {
            if let Some(item) = inventory.active_item().filter(|&i| !no_drop(world, i)) {
                let mut rng = world.resource_mut::<crate::combat::CombatRng>();
                let offset = [0, 0].map(|_| rng.range(0, 12) as i16 - 6);
                put_down_at(world, item, mob_pos, offset);
            }
        }
        Action::Click {
            target,
            pos,
            modifiers,
        } => {
            // Something earlier this tick (another client's pickup) may have moved it.
            if world.get::<TilePos>(target) != Some(&pos) {
                return;
            }
            // A wound treatment, surgery, drapes, paddles, an IV drip (`crate::medical`).
            if world
                .resource::<crate::medical::MedicalHandled>()
                .0
                .contains(&mob)
            {
                return;
            }
            // tg `/atom/attack_hand`: what an empty hand touches takes its prints.
            if inventory.active_item().is_none()
                && world.get::<crate::health::Health>(target).is_none()
            {
                crate::forensics::server::add_fingerprint(world, target, mob, false);
            }
            let ctx = ClickCtx {
                client,
                mob,
                mob_pos,
                held: inventory.active_item(),
                target,
                pos,
                modifiers,
                active_hand: inventory.active,
            };
            // Module hooks first (`crate::click_handlers`), then picking up or placing.
            match inventory.active_item() {
                None => {
                    if !click_handlers::run(world, ClickPhase::EmptyHand, &ctx) {
                        pick_up(world, mob, target, inventory.active);
                    }
                }
                Some(held) => {
                    if !click_handlers::run(world, ClickPhase::HeldOnTarget, &ctx) {
                        place(world, mob, held, target, pos, modifiers);
                    }
                }
            }
        }
    }
}

fn set_active(world: &mut World, mob: Entity, hand: usize) {
    // tg `two_handed/on_swapping_hands`: the offhand's hand is busy holding the weapon.
    if crate::weapons::two_handed::blocks_swap(world, mob, hand) {
        return;
    }
    let mut inventory = world.get_mut::<Inventory>(mob).expect("checked by actor");
    if inventory.active != hand {
        inventory.active = hand;
    }
}

pub(crate) fn pick_up(world: &mut World, mob: Entity, target: Entity, hand: usize) {
    let Ok(entity) = world.get_entity(target) else {
        return;
    };
    let pickable = entity.get::<DmItem>().is_some_and(DmItem::pickable)
        && entity.contains::<TilePos>()
        && !entity.contains::<CarriedBy>()
        // `monkeycube/attempt_pickup`: not while it expands.
        && !entity.contains::<crate::food::CubeExpanding>();
    if !pickable || !crate::medical::bodyparts::has_hand(world, mob, hand) {
        return;
    }
    // `ritual_totem/pickup`: only a priest lifts it.
    if crate::service::totem_refuses_pickup(world, mob, target) {
        return;
    }
    world
        .entity_mut(target)
        .remove::<TilePos>()
        .insert(CarriedBy(mob));
    world
        .get_mut::<Inventory>(mob)
        .expect("checked by actor")
        .hands[hand] = Some(target);
    // tg `attempt_pickup`: `add_fingerprint(user)`.
    crate::forensics::server::add_fingerprint(world, target, mob, false);
}

/// tg `LETPASSTHROW` (`pass_flags_self`): thrown things fly over it (tables, racks, trays).
pub(crate) const LETPASSTHROW: u32 = 1 << 6;
/// tg `LETPASSCLICKS`: reaching past it diagonally is not blocked.
pub(crate) const LETPASSCLICKS: u32 = 1 << 13;

/// Whether `entity`'s `pass_flags_self` has any of `flags`.
pub(crate) fn lets_pass(world: &World, entity: Entity, flags: u32) -> bool {
    world
        .get::<DmObj>(entity)
        .is_some_and(|o| o.pass_flags_self & flags != 0)
}

/// Clicked with `held` on `target` on `pos`, next to the mob.
/// - A table or rack (tg `base_item_interaction` -> `table_place_act`, rack): out of combat
///   mode the item goes onto its tile, on a table at the clicked point (`ICON_X`/`ICON_Y`
///   minus 16, clamped to the tile).
/// - Not tg (there the floor ignores items): a free tile (a turf, or something lying on it;
///   never items, mobs, doors or dense things) takes it at the clicked point too.
// shortcut: no tray emptying or card dealing onto tables (tg `tray_act`, `deck_act`), no
// flipped tables; add with trays and card decks.
fn place(
    world: &mut World,
    mob: Entity,
    held: Entity,
    target: Entity,
    pos: TilePos,
    modifiers: ClickModifiers,
) {
    if crate::tables::place(world, mob, held, target, pos, modifiers) {
        return;
    }
    let clicked = modifiers
        .pixel
        .map_or([0, 0], |p| p.map(|v| i16::from(v).clamp(-16, 16)));
    let entity = world.entity(target);
    let surface = !entity.contains::<DmItem>()
        && !entity.contains::<Mover>()
        && !entity.contains::<Door>()
        && !entity.contains::<Density>();
    if surface
        && world
            .resource::<SpatialIndex>()
            .dense_on_tile(pos)
            .is_empty()
    {
        put_down_at(world, held, pos, clicked);
    }
}

/// Out of the inventory (the slot empties in [`forget_carried`]) onto `pos`, at its own pixel
/// offset.
pub(crate) fn put_down(world: &mut World, item: Entity, pos: TilePos) {
    put_down_at(world, item, pos, [0, 0]);
}

/// [`put_down`] `offset` pixels off its own offset (tg `transfer_item_to_turf`: `pixel_x =
/// base_pixel_x + x_offset`).
pub(crate) fn put_down_at(world: &mut World, item: Entity, pos: TilePos, offset: [i16; 2]) {
    let base = world
        .get::<DmAtom>(item)
        .map_or([0, 0], |a| [a.pixel_x, a.pixel_y]);
    // tg `dropped(silent = FALSE)`: `drop_sound`.
    if world.get::<CarriedBy>(item).is_some() {
        let sound = world
            .get::<DmItem>(item)
            .map(|d| d.drop_sound.clone())
            .unwrap_or_default();
        item_sound(world, pos, item, &sound, DROP_SOUND_VOLUME);
    }
    let mut entity = world.entity_mut(item);
    entity.remove::<CarriedBy>().insert(pos);
    if let Some(mut look) = entity.get_mut::<Appearance>() {
        let wanted = [base[0] + offset[0], base[1] + offset[1]];
        if look.pixel_offset != wanted {
            look.pixel_offset = wanted;
        }
    }
}

/// tg `attack_ui(slot)` on an equipment slot (`/atom/movable/screen/inventory/Click`): a worn
/// storage opens or takes the held item ([`crate::storage::click_storage`]); anything else worn
/// goes to the empty active hand (`attack_hand` -> pickup, unequipping it); the active hand's
/// item goes into the empty slot if tg `can_equip` allows it.
// shortcut: no `equip_delay_self` (tg makes space suits take a `do_after` to put on).
fn click_equip_slot(
    world: &mut World,
    client: Entity,
    mob: Entity,
    mob_pos: TilePos,
    inventory: &Inventory,
    slot: InventorySlot,
) {
    let hand = inventory.active;
    if inventory.active_item().is_some_and(|i| no_drop(world, i)) {
        return;
    }
    match (inventory.active_item(), inventory.slot(slot)) {
        // tg `attackby` of the worn item: an ID card into a worn PDA.
        (Some(held), Some(worn))
            if crate::modpc::pda::item_interaction(world, client, mob, held, worn) => {}
        // An accessory, cable or cloth on worn clothing (`crate::clothing`).
        (Some(held), Some(worn))
            if crate::clothing::item_interaction(world, client, mob, held, worn) => {}
        // A storage, or a jumpsuit with a holster (`crate::storage::storage_of`).
        (_, Some(worn)) if crate::storage::storage_of(world, worn).is_some() => {
            let storage = crate::storage::storage_of(world, worn).expect("checked by the guard");
            crate::storage::click_storage(world, client, mob, storage);
        }
        // tg `watertank/attack_hand` from the back, `item_interaction` with its nozzle.
        (None, Some(worn)) if crate::watertank::attack_hand_worn(world, client, mob, worn) => {}
        (Some(held), Some(worn)) if crate::watertank::nozzle_on_tank(world, held, worn) => {}
        // tg `defibrillator/attack_hand` from its slot: the paddles come out or go back.
        (None, Some(worn)) if crate::medical::defib::attack_hand_worn(world, client, mob, worn) => {
        }
        // tg `shoes/attack_hand`: the wearer works on their untied or knotted laces.
        (None, Some(worn)) if crate::clothing::laces::attack_hand_worn(world, mob, worn) => {}
        (None, Some(worn)) if no_drop(world, worn) => {}
        (None, Some(worn)) => {
            unequip(world, mob, mob_pos, slot);
            world
                .get_mut::<Inventory>(mob)
                .expect("checked by actor")
                .hands[hand] = Some(worn);
        }
        (Some(item), None) if can_equip(world, mob, inventory, item, slot) => {
            equip_from_hand(world, mob, hand, item, slot);
        }
        _ => {}
    }
}

/// The active hand's item goes into the empty `slot`.
fn equip_from_hand(world: &mut World, mob: Entity, hand: usize, item: Entity, slot: InventorySlot) {
    let mut inventory = world.get_mut::<Inventory>(mob).expect("checked by actor");
    inventory.hands[hand] = None;
    *inventory.slot_mut(slot) = Some(item);
}

/// tg `equip_to_appropriate_slot`'s `slot_priority` (per-item `slot_equipment_priority` is not
/// ported: `/obj/item/clothing/mask/...` overrides are ordering niceties).
const QUICK_EQUIP_SLOTS: [InventorySlot; 15] = [
    InventorySlot::Back,
    InventorySlot::Id,
    InventorySlot::Uniform,
    InventorySlot::Suit,
    InventorySlot::Mask,
    InventorySlot::Head,
    InventorySlot::Neck,
    InventorySlot::Shoes,
    InventorySlot::Gloves,
    InventorySlot::Ears,
    InventorySlot::Eyes,
    InventorySlot::Belt,
    InventorySlot::SuitStorage,
    InventorySlot::LeftPocket,
    InventorySlot::RightPocket,
];

/// tg `execute_quick_equip` -> `equip_to_best_slot`: the first free slot in priority order, else
/// a held or worn storage (`equip_priorities`).
// shortcut: no `equip_delay_self` wait (the slot click has none either); add with the equip
// delays.
fn quick_equip(world: &mut World, client: Entity, mob: Entity, inventory: &Inventory) {
    let Some(item) = inventory.active_item() else {
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            "Вы ничего не держите, что можно было бы экипировать!",
        );
        return;
    };
    if no_drop(world, item) {
        return;
    }
    if let Some(slot) = QUICK_EQUIP_SLOTS
        .into_iter()
        .find(|&s| can_equip(world, mob, inventory, item, s))
    {
        equip_from_hand(world, mob, inventory.active, item, slot);
        return;
    }
    // `user.active_storage?.attempt_insert`: the storage the player has open.
    if let Some(storage) = world
        .get::<crate::storage::StorageView>(mob)
        .and_then(|v| v.storage)
        && crate::storage::can_insert(world, storage, item).is_ok()
    {
        crate::storage::insert_from_hand(world, item, storage);
        return;
    }
    let storages = [
        inventory.hands[1 - inventory.active],
        inventory.belt,
        inventory.back,
        inventory.suit,
        inventory.uniform,
    ];
    for gear in storages.into_iter().flatten() {
        if let Some(storage) = crate::storage::storage_of(world, gear)
            && crate::storage::can_insert(world, storage, item).is_ok()
        {
            crate::storage::insert_from_hand(world, item, storage);
            return;
        }
    }
    let name = crate::security::name_of(world, item);
    crate::tools::tell(
        world,
        client,
        Span::Warning,
        format!("Вы никуда не можете экипировать {name}!"),
    );
}

/// The genitive tg passes as `slot_item_name`; `None`: not a smart-equip slot (the slot comes
/// from the client).
fn smart_equip_name(slot: InventorySlot) -> Option<&'static str> {
    match slot {
        InventorySlot::Belt => Some("пояса"),
        InventorySlot::Back => Some("сумки"),
        InventorySlot::SuitStorage => Some("из хранилища костюма"),
        InventorySlot::LeftPocket => Some("левого кармана"),
        InventorySlot::RightPocket => Some("правого кармана"),
        _ => None,
    }
}

/// tg `smart_equip_targeted`.
fn smart_equip(
    world: &mut World,
    client: Entity,
    mob: Entity,
    inventory: &Inventory,
    slot: InventorySlot,
) {
    let Some(slot_name) = smart_equip_name(slot) else {
        return;
    };
    let thing = inventory.active_item().filter(|&i| !no_drop(world, i));
    let Some(equipped) = inventory.slot(slot) else {
        match thing {
            Some(item) if can_equip(world, mob, inventory, item, slot) => {
                equip_from_hand(world, mob, inventory.active, item, slot);
            }
            Some(_) => {}
            None => crate::tools::tell(
                world,
                client,
                Span::Warning,
                format!("У вас нет {slot_name}, чтобы брать что-то оттуда!"),
            ),
        }
        return;
    };
    let Some(storage) = crate::storage::storage_of(world, equipped) else {
        match thing {
            // `equipped_item.attack_hand(src)`: what the slot holds goes to the empty hand.
            None if !no_drop(world, equipped) => {
                let Some(mob_pos) = world.get::<TilePos>(mob).copied() else {
                    return;
                };
                unequip(world, mob, mob_pos, slot);
                world
                    .get_mut::<Inventory>(mob)
                    .expect("checked by actor")
                    .hands[inventory.active] = Some(equipped);
            }
            None => {}
            Some(item) => {
                let (name, into) = (
                    crate::security::name_of(world, item),
                    crate::security::name_of(world, equipped),
                );
                crate::tools::tell(
                    world,
                    client,
                    Span::Warning,
                    format!("Вы не можете поместить {name} в {into}!"),
                );
            }
        }
        return;
    };
    if crate::lockbox::is_locked(world, storage) {
        let name = crate::security::name_of(world, equipped);
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            format!("Замок на {name} закрыт!"),
        );
        return;
    }
    if let Some(item) = thing {
        // A full or unfitting storage says why (`storage::refusal_text`).
        crate::storage::insert_from_hand(world, item, storage);
        return;
    }
    let last = world
        .get::<crate::storage::Stored>(storage)
        .and_then(|s| s.items().last().copied());
    let Some(last) = last else {
        let name = crate::security::name_of(world, equipped);
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            format!("Нечего вытаскивать из {name}!"),
        );
        return;
    };
    crate::storage::put_in_hands(world, mob, inventory, last);
}

/// BandaStation `quick_accessory_draw` (`modular_bandastation/weapon/code/ranged/
/// quik_accessory.dm`): the jumpsuit's first accessory with a storage.
// shortcut: every accessory acts as `toggle_accessory_storage` (the held item in, else the first
// thing out); no tacticool two-gun holster, gun-type filter or `can_access_holster`; add them
// when holsters get their gun rules.
fn quick_accessory_draw(world: &mut World, client: Entity, mob: Entity, inventory: &Inventory) {
    let say = |world: &mut World, span: Span, text: String| {
        crate::tools::tell(world, client, span, text);
    };
    let Some(uniform) = inventory.uniform else {
        say(world, Span::Warning, "На вас нет формы!".to_owned());
        return;
    };
    let has_accessories = world
        .get::<crate::clothing::accessories::Accessories>(uniform)
        .is_some_and(|a| !a.items().is_empty());
    if !has_accessories {
        say(world, Span::Warning, "Нет аксессуаров!".to_owned());
        return;
    }
    let Some(accessory) = crate::clothing::holsters::storage_accessory(world, uniform) else {
        say(
            world,
            Span::Warning,
            "Нет аксессуара с хранилищем!".to_owned(),
        );
        return;
    };
    if crate::clothing::holsters::quick_draw(world, client, mob, accessory) {
        return;
    }
    let Some(storage) = crate::storage::storage_of(world, accessory) else {
        return;
    };
    if let Some(held) = inventory.active_item().filter(|&i| !no_drop(world, i)) {
        if !crate::storage::insert_from_hand(world, held, storage) {
            let name = crate::security::name_of(world, held);
            say(world, Span::Warning, format!("Не удалось убрать {name}!"));
        }
        return;
    }
    let first = world
        .get::<crate::storage::Stored>(storage)
        .and_then(|s| s.items().first().copied());
    let Some(first) = first else {
        say(world, Span::Warning, "Карман пуст!".to_owned());
        return;
    };
    crate::storage::put_in_hands(world, mob, inventory, first);
    let name = crate::security::name_of(world, first);
    say(world, Span::Notice, format!("Вы достаёте {name}."));
}

/// tg `/datum/species/proc/can_equip` for `mob`, an organic human with every limb, into an
/// empty `slot` (hands excluded: they are not equipped through it here).
pub fn can_equip(
    world: &World,
    mob: Entity,
    inventory: &Inventory,
    item: Entity,
    slot: InventorySlot,
) -> bool {
    let Some(dm) = world.get::<DmItem>(item) else {
        return false;
    };
    // A dextrous basic mob has its own few slots (`crate::dextrous`).
    if let Some(dextrous) = world.get::<crate::dextrous::Dextrous>(mob) {
        return crate::dextrous::can_equip(dextrous.layout, inventory, dm, slot);
    }
    // The species' `no_equip_flags`.
    // shortcut: no `species_exception` items.
    if inventory.slot(slot).is_some() || !crate::species::can_wear(world, mob, slot_bit(slot)) {
        return false;
    }
    let w_class = world
        .get::<DmWeight>(item)
        .copied()
        .unwrap_or_default()
        .w_class;
    if dm.slot_flags & slot_bit(slot) == 0 {
        let excused = match slot {
            InventorySlot::LeftPocket | InventorySlot::RightPocket => {
                w_class <= POCKET_WEIGHT_CLASS
            }
            InventorySlot::SuitStorage => true,
            _ => false,
        };
        if !excused {
            return false;
        }
    }
    match slot {
        InventorySlot::LeftHand | InventorySlot::RightHand => false,
        // Need a jumpsuit on an organic chest or legs.
        InventorySlot::Id
        | InventorySlot::Belt
        | InventorySlot::LeftPocket
        | InventorySlot::RightPocket => inventory.uniform.is_some(),
        InventorySlot::SuitStorage => {
            let Some((suit, suit_path)) = inventory.suit.and_then(|s| {
                Some((
                    world.get::<DmClothing>(s)?,
                    world.get::<DmItem>(s)?.path.as_str(),
                ))
            }) else {
                return false;
            };
            if w_class == WEIGHT_CLASS_TINY
                || ANY_SUIT_STORAGE.iter().any(|r| is_under(&dm.path, r))
            {
                return true;
            }
            // `allowed` after the suit's `Initialize` (`GLOB.security_vest_allowed`, ...).
            w_class <= WEIGHT_CLASS_BULKY
                && crate::clothing::secgear::suit_allows(suit_path, &suit.allowed, &dm.path)
        }
        _ => true,
    }
}

/// The mob is drawn again from its body and inventory (tg `update_body_parts`).
pub(crate) fn refresh_look(world: &mut World, mob: Entity) {
    if let Some(mut inventory) = world.get_mut::<Inventory>(mob) {
        inventory.set_changed();
    }
}

/// Takes the item out of `slot` (it stays carried: the caller puts it somewhere), and drops
/// what can no longer stay, like tg `/mob/living/carbon/human/doUnEquip`: the suit storage with
/// the suit; pockets, ID and belt with the jumpsuit.
pub fn unequip(world: &mut World, mob: Entity, mob_pos: TilePos, slot: InventorySlot) {
    let mut inventory = world
        .get_mut::<Inventory>(mob)
        .expect("a mob with an inventory");
    *inventory.slot_mut(slot) = None;
    let falls: &[InventorySlot] = match slot {
        InventorySlot::Suit => &[InventorySlot::SuitStorage],
        InventorySlot::Uniform => &[
            InventorySlot::RightPocket,
            InventorySlot::LeftPocket,
            InventorySlot::Id,
            InventorySlot::Belt,
        ],
        _ => &[],
    };
    let dropped: Vec<Entity> = falls
        .iter()
        .filter_map(|&s| inventory.slot_mut(s).take())
        .collect();
    for item in dropped {
        put_down(world, item, mob_pos);
    }
}

type MobItem<'a> = (
    Ref<'a, Inventory>,
    Option<&'a crate::dextrous::Dextrous>,
    Option<&'a HumanLook>,
    &'a mut HudData,
    Option<&'a mut Appearance>,
    &'a PlayerMob,
    Has<crate::restraints::Handcuffed>,
    Option<&'a crate::antag::cult::server::CultHalo>,
    Has<crate::legcuffs::Legcuffed>,
    Has<crate::pyrotechnics::Cryostylane>,
    Option<&'a crate::health::DamageStates>,
    Option<&'a crate::food_items::FaceDecal>,
);

/// Look and HUD of mobs whose inventory changed (pickups, drops, swaps; spawn counts).
fn refresh_mobs(
    mut mobs: Query<(Entity, MobItem), Changed<Inventory>>,
    items: Query<(&DmItem, Option<&DmAtom>, Option<&Appearance>), Without<PlayerMob>>,
    icons: Option<Res<IconIndex>>,
    mut humans: Option<ResMut<HumanAppearances>>,
    mut open: MessageWriter<OpenUi>,
    worn: crate::clothing::WornLook,
) {
    for (
        mob,
        (
            inventory,
            dextrous,
            body,
            mut hud,
            appearance,
            player,
            cuffed,
            halo,
            legcuffed,
            cyan,
            damage,
            face,
        ),
    ) in &mut mobs
    {
        let icon = |slot: Option<Entity>| {
            let (_, _, appearance) = items.get(slot?).ok()?;
            appearance.map(|a| HudIcon {
                icon_state: a.icon_state,
                color: a.color,
            })
        };
        let data = HudData {
            hands: inventory.hands.map(&icon),
            active: inventory.active as u8,
            id: icon(inventory.id),
            uniform: icon(inventory.uniform),
            shoes: icon(inventory.shoes),
            back: icon(inventory.back),
            head: icon(inventory.head),
            mask: icon(inventory.mask),
            neck: icon(inventory.neck),
            eyes: icon(inventory.eyes),
            ears: icon(inventory.ears),
            gloves: icon(inventory.gloves),
            suit: icon(inventory.suit),
            suit_storage: icon(inventory.suit_storage),
            belt: icon(inventory.belt),
            pockets: inventory.pockets.map(&icon),
            layout: dextrous.map_or_else(Default::default, |d| d.layout),
        };
        hud.set_if_neq(data);
        // Opens the HUD on spawn, refreshes it at once afterwards.
        open.write(OpenUi::new::<InventoryHudUi>(player.client, mob, mob, ""));

        let (Some(body), Some(humans), Some(mut appearance)) =
            (body, humans.as_deref_mut(), appearance)
        else {
            continue;
        };
        // What the clothing hides is not drawn (tg `obscured_slots`, `crate::clothing::cover`).
        let hidden = worn.obscured(&inventory);
        let shown = crate::clothing::cover::shown(&inventory, hidden);
        // Items without hand-resolved sprites are drawn by `item_sprites`.
        let path = |slot: Option<Entity>| {
            Some(items.get(slot?).ok()?.0.path.clone()).filter(|p| has_worn_sprites(p))
        };
        let look = HumanLook {
            uniform: path(shown.uniform),
            shoes: path(shown.shoes),
            ..crate::clothing::cover::hide_body(body.clone(), hidden)
        };
        let mut sprites = icons
            .as_deref()
            .map(|icons| {
                let mut sprites = item_sprites(&shown, &items, icons);
                sprites.extend(worn.overlays(&shown, icons));
                sprites
            })
            .unwrap_or_default();
        let mut blood = icons
            .as_deref()
            .map(|icons| {
                let mut tinted = worn.blood(&shown, icons);
                tinted.extend(worn.mod_overlays(&shown, icons));
                tinted
            })
            .unwrap_or_default();
        // tg `update_damage_overlays` (`crate::health::DamageStates`).
        if let (Some(damage), Some(icons)) = (damage, icons.as_deref()) {
            blood.extend(crate::health::damage_overlays(damage, icons));
        }
        // `/datum/component/face_decal`: cream (or ink) on the head.
        if let (Some(face), Some(icons)) = (face, icons.as_deref())
            && let Some(decal) = crate::food_items::face_decal_overlay(face, body, icons)
        {
            blood.push(decal);
        }
        // tg `update_worn_handcuffs`.
        if cuffed && let Some(cuffs) = icons.as_deref().and_then(crate::restraints::overlay) {
            sprites.push(cuffs);
        }
        // tg `update_worn_legcuffs`.
        if legcuffed && let Some(cuffs) = icons.as_deref().and_then(crate::legcuffs::overlay) {
            sprites.push(cuffs);
        }
        // tg `/datum/status_effect/cult_halo/add_halo`.
        if let (Some(&halo), Some(icons)) = (halo, icons.as_deref())
            && let Some(overlay) = crate::antag::cult::server::halo_overlay(icons, halo)
        {
            sprites.push(overlay);
        }
        match humans.dressed_with(&look, &sprites, &blood) {
            Ok(mut dressed) => {
                // Cryostylane's `color = COLOR_CYAN`.
                if cyan {
                    crate::pyrotechnics::tint_cyan(&mut dressed);
                }
                appearance.set_if_neq(dressed);
            }
            Err(e) if inventory.is_added() => warn!("player mob keeps its template icon: {e}"),
            Err(e) => debug!("player mob look not updated: {e}"),
        }
    }
}

/// In-hand and worn sprites, tg `build_worn_icon`: in hands `inhand_icon_state || icon_state`
/// from `lefthand_file`/`righthand_file`; worn (every worn slot but the pockets; a uniform or
/// shoes only without hand-resolved sprites) `worn_icon_state || icon_state` from `worn_icon || <slot default>`.
/// A state the `.dmi` lacks draws nothing, as in BYOND (ID cards are
/// `worn_icon_state = "nothing"`).
// GAGS items name their rendered worn and in-hand icons (`ss13_mapload::gags`).
// shortcut: no item `color` on worn sprites, no
// `inhand_x/y_dimension` offsets for large sprites.
fn item_sprites(
    inventory: &Inventory,
    items: &Query<(&DmItem, Option<&DmAtom>, Option<&Appearance>), Without<PlayerMob>>,
    icons: &IconIndex,
) -> Vec<(f32, IconStateId)> {
    let state = |atom: Option<&DmAtom>, own: &str| -> String {
        if own.is_empty() {
            atom.map(|a| a.icon_state.clone()).unwrap_or_default()
        } else {
            own.to_owned()
        }
    };
    let mut out = Vec::new();
    for (hand, slot) in inventory.hands.iter().enumerate() {
        let Some((item, atom, _)) = slot.and_then(|e| items.get(e).ok()) else {
            continue;
        };
        let dmi = if hand == 0 {
            &item.lefthand_file
        } else {
            &item.righthand_file
        };
        let st = state(atom, &item.inhand_icon_state);
        if let Some(id) = icons.get(dmi, &st) {
            out.push((HANDS_LAYER, id));
        }
    }
    // (slot, layer, default file, drawn with the body when it has hand-resolved sprites)
    // Pockets draw nothing (tg `update_pockets` only moves the HUD icons).
    let worn = [
        (inventory.uniform, UNIFORM_LAYER, UNIFORM_WORN_DMI, true),
        (inventory.shoes, SHOES_LAYER, SHOES_WORN_DMI, true),
        (inventory.back, BACK_LAYER, BACK_WORN_DMI, false),
        (inventory.id, ID_LAYER, ID_WORN_DMI, false),
        (
            inventory.gloves,
            GLOVES_LAYER,
            "icons/mob/clothing/hands.dmi",
            false,
        ),
        (inventory.ears, EARS_LAYER, EARS_WORN_DMI, false),
        (
            inventory.suit,
            SUIT_LAYER,
            "icons/mob/clothing/suits/default.dmi",
            false,
        ),
        (
            inventory.eyes,
            GLASSES_LAYER,
            "icons/mob/clothing/eyes.dmi",
            false,
        ),
        (
            inventory.belt,
            BELT_LAYER,
            "icons/mob/clothing/belt.dmi",
            false,
        ),
        (
            inventory.suit_storage,
            SUIT_STORE_LAYER,
            "icons/mob/clothing/belt_mirror.dmi",
            false,
        ),
        (
            inventory.neck,
            NECK_LAYER,
            "icons/mob/clothing/neck.dmi",
            false,
        ),
        (
            inventory.mask,
            FACEMASK_LAYER,
            "icons/mob/clothing/mask.dmi",
            false,
        ),
        (
            inventory.head,
            HEAD_LAYER,
            "icons/mob/clothing/head/default.dmi",
            false,
        ),
    ];
    for (slot, layer, default_dmi, body) in worn {
        let Some((item, atom, _)) = slot.and_then(|e| items.get(e).ok()) else {
            continue;
        };
        if body && has_worn_sprites(&item.path) {
            continue;
        }
        if let Some(id) = worn_sprite(item, atom, default_dmi, icons) {
            out.push((layer, id));
        }
    }
    out
}

/// An item's worn sprite: `worn_icon_state || icon_state` from `worn_icon || default_dmi`.
pub(crate) fn worn_sprite(
    item: &DmItem,
    atom: Option<&DmAtom>,
    default_dmi: &str,
    icons: &IconIndex,
) -> Option<IconStateId> {
    let dmi = if item.worn_icon.is_empty() {
        default_dmi
    } else {
        &item.worn_icon
    };
    let state = if item.worn_icon_state.is_empty() {
        atom.map(|a| a.icon_state.as_str()).unwrap_or_default()
    } else {
        item.worn_icon_state.as_str()
    };
    icons.get(dmi, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn access_follows_tg_check_access_list() {
        let none: Vec<String> = vec![];
        let brig = list(&["brig"]);
        let assistant = list(&ASSISTANT_ACCESS);
        let officer = list(&["brig", "security", "maint_tunnels"]);
        // Public doors open even without an ID.
        assert!(check_access(&none, &none, &none));
        assert!(!check_access(&brig, &none, &none));
        assert!(!check_access(&brig, &none, &assistant));
        assert!(check_access(&brig, &none, &officer));
        // req_access is all-of.
        assert!(!check_access(&list(&["brig", "armory"]), &none, &officer));
        // req_one_access is any-of, on top of req_access.
        let one = list(&["armory", "maint_tunnels"]);
        assert!(check_access(&none, &one, &assistant));
        assert!(!check_access(&none, &list(&["armory"]), &assistant));
        assert!(check_access(&brig, &one, &officer));
        assert!(!check_access(&brig, &one, &list(&["brig"])));
    }

    #[test]
    fn handling_sounds_follow_the_slots() {
        use crate::sound::PlaySound;
        let mut app = App::new();
        app.add_message::<PlaySound>()
            .add_systems(Update, handling_sounds);
        let at = TilePos::new(1, 1, 1);
        let belt = app
            .world_mut()
            .spawn(DmItem {
                slot_flags: slot_bit(InventorySlot::Belt),
                pickup_sound: "pickup.ogg".into(),
                equip_sound: "equip.ogg".into(),
                drop_sound: "drop.ogg".into(),
                ..default()
            })
            .id();
        let mob = app.world_mut().spawn((at, Inventory::default())).id();
        let step = |app: &mut App, f: &dyn Fn(&mut Inventory)| {
            f(&mut app.world_mut().get_mut::<Inventory>(mob).unwrap());
            app.update();
            app.world_mut()
                .resource_mut::<Messages<PlaySound>>()
                .drain()
                .map(|s| (s.sound, s.vol))
                .collect::<Vec<_>>()
        };
        // The first look is the outfit it spawned with (tg `initial`): silent.
        assert!(step(&mut app, &|inv| inv.belt = Some(belt)).is_empty());
        assert_eq!(
            step(&mut app, &|inv| {
                inv.belt = None;
                inv.hands[0] = Some(belt);
            }),
            [("pickup.ogg".to_owned(), 15.0)]
        );
        assert_eq!(
            step(&mut app, &|inv| {
                inv.hands[0] = None;
                inv.belt = Some(belt);
            }),
            [("equip.ogg".to_owned(), 30.0)]
        );
        // Not its slot: no equip sound, and only hands pick up.
        assert!(
            step(&mut app, &|inv| {
                inv.belt = None;
                inv.pockets[0] = Some(belt);
            })
            .is_empty()
        );
        // Swapping hands changes nothing it holds.
        assert!(step(&mut app, &|inv| inv.active = 1).is_empty());

        // Dropped (`put_down`): its `drop_sound` where it lands.
        app.world_mut().entity_mut(belt).insert(CarriedBy(mob));
        put_down(app.world_mut(), belt, at);
        let dropped: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<PlaySound>>()
            .drain()
            .map(|s| (s.sound, s.vol, s.ignore_walls))
            .collect();
        assert_eq!(dropped, [("drop.ogg".to_owned(), 20.0, false)]);
    }

    #[test]
    fn id_lookup_prefers_hands() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let slot_card = world
            .spawn(IdCard {
                access: list(&["a"]),
            })
            .id();
        let hand_card = world
            .spawn(IdCard {
                access: list(&["b"]),
            })
            .id();
        let toy = world.spawn_empty().id();
        let mut check = |inventory: Inventory| {
            world
                .run_system_once_with(
                    |In(inventory): In<Inventory>, cards: IdCards| {
                        inventory.access(&cards).map(<[String]>::to_vec)
                    },
                    inventory,
                )
                .unwrap()
        };
        let mut inventory = Inventory {
            hands: [Some(toy), None],
            id: Some(slot_card),
            ..default()
        };
        assert_eq!(check(inventory.clone()), Some(list(&["a"])));
        inventory.hands[1] = Some(hand_card);
        assert_eq!(
            check(inventory.clone()),
            Some(list(&["b"])),
            "the other hand first"
        );
        inventory.active = 1;
        inventory.hands[0] = Some(slot_card);
        assert_eq!(
            check(inventory.clone()),
            Some(list(&["b"])),
            "the active hand first"
        );
        assert_eq!(check(Inventory::default()), None);
    }

    #[test]
    fn the_belt_is_searched_after_the_id_slot() {
        let mut world = World::new();
        let card = world
            .spawn(IdCard {
                access: list(&["belt"]),
            })
            .id();
        let mut pc = crate::modpc::pda::ModularComputer::pda(crate::modpc::pda::PDA_ROOT, "pda");
        pc.stored_id = Some(card);
        let pda = world.spawn(pc).id();
        let mut inventory = Inventory {
            belt: Some(pda),
            ..default()
        };
        assert_eq!(inventory.id_card(&world), Some(card));
        let worn = world
            .spawn(IdCard {
                access: list(&["worn"]),
            })
            .id();
        inventory.id = Some(worn);
        assert_eq!(inventory.id_card(&world), Some(worn));
    }

    #[test]
    fn a_pda_gives_its_card_by_reference() {
        let mut world = World::new();
        let card = world
            .spawn(IdCard {
                access: list(&["a"]),
            })
            .id();
        let mut pc = crate::modpc::pda::ModularComputer::pda(crate::modpc::pda::PDA_ROOT, "pda");
        pc.stored_id = Some(card);
        let pda = world.spawn(pc).id();
        let inventory = Inventory {
            id: Some(pda),
            ..default()
        };
        assert_eq!(inventory.id_card(&world), Some(card));
        world
            .get_mut::<IdCard>(card)
            .unwrap()
            .access
            .push("b".into());
        assert_eq!(get_id(&world, pda), Some(card));
        assert_eq!(world.get::<IdCard>(card).unwrap().access, list(&["a", "b"]));
    }
}
