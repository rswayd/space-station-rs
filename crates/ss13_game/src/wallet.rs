//! Wallets (server), after tg `/obj/item/storage/wallet`
//! (`code/game/objects/items/storage/wallets.dm`).
//!
//! - `front_id` ([`front_id`], `refreshID`): the first magnetic card ([`MagneticId`], an agent
//!   card forged with wallet spoofing), else the card with the most private-command-or-higher
//!   accesses (`tally_access(ACCESS_FLAG_PRV_COMMAND)`), else the first card. It is what
//!   `GetID()` gives (`crate::inventory::get_id`).
//! - `combined_access` ([`WalletAccess`], `GetAccess`): every access of every card inside; what
//!   `allowed()` sees through the wallet (`crate::inventory::mob_access`, `Inventory::access`).
//! - `update_label`: "[name] displaying [front_id]"; `update_overlays`: the front card's sprite
//!   and its overlays under the wallet's `overlay_icon_state`.
//!
//! Cost: a wallet is refreshed only when its contents change or a card in it changes (change
//! detection); at most four items each.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, DmName, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Overlay};

use crate::id_access::{ACCESS_FLAG_PRV_COMMAND, access_flag};
use crate::inventory::IdCard;
use crate::storage::{Storage, Stored, StoredIn};

/// `/obj/item/storage/wallet`.
pub const WALLET: &str = "/obj/item/storage/wallet";
/// `/obj/item/storage/wallet/random`: mapped as `random_wallet`, a plain wallet once it exists.
const RANDOM_WALLET: &str = "/obj/item/storage/wallet/random";

/// `TRAIT_MAGNETIC_ID_CARD`: the card jumps to the front of a wallet.
#[derive(Component, Debug, Clone, Copy)]
pub struct MagneticId;

/// A wallet's `combined_access`.
#[derive(Component, Debug, Default, Clone, PartialEq)]
pub struct WalletAccess(pub Vec<String>);

/// What [`refresh`] changed on the wallet: its own name (`src::name`) and the overlays it added.
#[derive(Component, Debug, Clone)]
struct WalletLook {
    base_name: String,
    shown: Vec<Overlay>,
}

pub struct WalletPlugin;

impl Plugin for WalletPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, dirty_wallets);
    }
}

pub fn is_wallet(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, WALLET))
}

/// `tally_access(id_card, ACCESS_FLAG_PRV_COMMAND)`.
pub fn tally(access: &[String]) -> usize {
    access
        .iter()
        .filter(|a| access_flag(a) >= ACCESS_FLAG_PRV_COMMAND)
        .count()
}

/// `refreshID`'s choice among the cards in contents order: `(card, magnetic, access)`.
pub fn pick_front<'a>(
    cards: impl IntoIterator<Item = (Entity, bool, &'a [String])>,
) -> Option<Entity> {
    let mut first = None;
    let mut best: Option<(Entity, usize)> = None;
    for (card, magnetic, access) in cards {
        if magnetic {
            return Some(card);
        }
        first.get_or_insert(card);
        let score = tally(access);
        if score > best.map_or(0, |(_, s)| s) {
            best = Some((card, score));
        }
    }
    best.map(|(card, _)| card).or(first)
}

fn cards_in(world: &World, wallet: Entity) -> Vec<(Entity, bool, &[String])> {
    world
        .get::<Stored>(wallet)
        .map(|s| {
            s.items()
                .iter()
                .filter_map(|&e| {
                    let card = world.get::<IdCard>(e)?;
                    Some((
                        e,
                        world.get::<MagneticId>(e).is_some(),
                        card.access.as_slice(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `front_id` of `wallet`; `None` for an empty wallet or anything else.
pub fn front_id(world: &World, wallet: Entity) -> Option<Entity> {
    if !is_wallet(world, wallet) {
        return None;
    }
    pick_front(cards_in(world, wallet))
}

/// `combined_access |= id_card.access` over the cards in `wallet`, in contents order.
pub fn combined_access(world: &World, wallet: Entity) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, _, access) in cards_in(world, wallet) {
        for a in access {
            if !out.contains(a) {
                out.push(a.clone());
            }
        }
    }
    out
}

/// Wallets whose contents or cards changed get refreshed (`Entered`/`Exited` -> `refreshID`).
fn dirty_wallets(
    mut commands: Commands,
    filled: Query<Entity, (With<Storage>, Or<(Changed<Stored>, Added<Storage>)>)>,
    cards: Query<&StoredIn, (With<IdCard>, Or<(Changed<IdCard>, Changed<MagneticId>)>)>,
    mut emptied: RemovedComponents<Stored>,
    mut demagnetized: RemovedComponents<MagneticId>,
    stored_in: Query<&StoredIn>,
    items: Query<&DmItem>,
) {
    let mut dirty: Vec<Entity> = filled.iter().collect();
    dirty.extend(cards.iter().map(|s| s.0));
    dirty.extend(emptied.read());
    dirty.extend(
        demagnetized
            .read()
            .filter_map(|e| stored_in.get(e).ok().map(|s| s.0)),
    );
    dirty.retain(|&w| items.get(w).is_ok_and(|i| is_under(&i.path, WALLET)));
    dirty.sort();
    dirty.dedup();
    for wallet in dirty {
        commands.queue(move |world: &mut World| refresh(world, wallet));
    }
}

/// `refreshID`: the combined access, the label and the overlays.
pub fn refresh(world: &mut World, wallet: Entity) {
    if world.get_entity(wallet).is_err() || !is_wallet(world, wallet) {
        return;
    }
    let front = front_id(world, wallet);
    let access = WalletAccess(combined_access(world, wallet));
    if world.get::<WalletAccess>(wallet) != Some(&access) {
        world.entity_mut(wallet).insert(access);
    }
    let look = world.get::<WalletLook>(wallet).cloned().unwrap_or_else(|| {
        let base_name = world
            .get::<DmName>(wallet)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        WalletLook {
            base_name,
            shown: Vec::new(),
        }
    });
    // `random/Initialize`: `icon_state = "wallet"`.
    let random = world
        .get::<DmItem>(wallet)
        .is_some_and(|i| is_under(&i.path, RANDOM_WALLET));
    if random {
        crate::obj_damage::set_icon_state(world, wallet, "wallet");
    }
    // `update_label`.
    let label = match front {
        Some(card) => format!(
            "{} displaying {}",
            look.base_name,
            crate::security::name_of(world, card)
        ),
        None => look.base_name.clone(),
    };
    if let Some(mut name) = world.get_mut::<DmName>(wallet)
        && name.name != label
    {
        name.name = label;
    }
    // `update_overlays`: the card, its own overlays, then the wallet's `overlay_icon_state`
    // (`[icon_state]_overlay` for every wallet type).
    let mut shown = Vec::new();
    if let Some(card) = front
        && let Some(card_look) = world.get::<Appearance>(card)
    {
        shown.push(Overlay::new(card_look.icon_state));
        shown.extend(card_look.overlays.iter().cloned());
        let state = match world.get::<DmAtom>(wallet) {
            Some(_) if random => "wallet".to_owned(),
            Some(atom) => atom.icon_state.clone(),
            None => String::new(),
        };
        let overlay = world.get::<DmAtom>(wallet).and_then(|atom| {
            world
                .get_resource::<IconIndex>()?
                .get(&atom.icon, &format!("{state}_overlay"))
        });
        shown.extend(overlay.map(Overlay::new));
    }
    if let Some(mut appearance) = world.get_mut::<Appearance>(wallet) {
        let mut overlays: Vec<Overlay> = appearance
            .overlays
            .iter()
            .filter(|o| !look.shown.contains(o))
            .cloned()
            .collect();
        overlays.extend(shown.iter().cloned());
        if appearance.overlays != overlays {
            appearance.overlays = overlays;
        }
    }
    world.entity_mut(wallet).insert(WalletLook {
        base_name: look.base_name,
        shown,
    });
}

/// `examine`: a wallet showing a card says how to take it out.
pub fn examine_lines(world: &World, item: Entity, lines: &mut Vec<(Span, String)>) {
    if front_id(world, item).is_some() {
        lines.push((Span::Notice, "Alt-click to remove the id.".to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn access(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn front_id_prefers_magnetic_then_command_tally_then_first() {
        let mut world = World::new();
        let [a, b, c] = [(); 3].map(|_| world.spawn_empty().id());
        let plain = access(&["maint_tunnels"]);
        let command = access(&["captain", "hop", "maint_tunnels"]);
        let none: Vec<String> = Vec::new();
        // No command access anywhere: the first card.
        assert_eq!(
            pick_front([(a, false, plain.as_slice()), (b, false, none.as_slice())]),
            Some(a)
        );
        // The most private command accesses win.
        assert_eq!(
            pick_front([(a, false, plain.as_slice()), (b, false, command.as_slice())]),
            Some(b)
        );
        // A magnetic card wins over any tally, even after it.
        assert_eq!(
            pick_front([
                (a, false, command.as_slice()),
                (b, false, plain.as_slice()),
                (c, true, none.as_slice()),
            ]),
            Some(c)
        );
        assert_eq!(pick_front(std::iter::empty()), None);
    }

    fn look(icon: u32) -> Appearance {
        Appearance {
            icon_state: ss13_shared::IconStateId(icon),
            layer: ss13_shared::Layer(3.0),
            plane: -4,
            color: None,
            pixel_offset: [0, 0],
            rotation: 0,
            mouse_opacity: Default::default(),
            glide: 0,
            overlays: Vec::new(),
            scale: [1.0, 1.0],
            filters: Vec::new(),
            maptext: None,
        }
    }

    #[test]
    fn a_wallet_shows_its_front_card_and_opens_with_every_card() {
        let mut world = World::new();
        let named = |name: &str| DmName {
            name: name.into(),
            desc: String::new(),
        };
        let wallet = world
            .spawn((
                DmItem {
                    path: WALLET.into(),
                    ..default()
                },
                named("wallet"),
                look(1),
            ))
            .id();
        let card = |world: &mut World, name: &str, icon: u32, list: &[&str]| {
            world
                .spawn((
                    IdCard {
                        access: access(list),
                    },
                    named(name),
                    look(icon),
                    StoredIn(wallet),
                ))
                .id()
        };
        let miner = card(&mut world, "miner ID", 2, &["mining"]);
        let hop = card(&mut world, "HoP ID", 3, &["hop", "change_ids"]);
        world.spawn((named("photo"), StoredIn(wallet)));
        assert_eq!(front_id(&world, wallet), Some(hop));
        assert_eq!(crate::inventory::get_id(&world, wallet), Some(hop));
        refresh(&mut world, wallet);
        assert_eq!(
            world.get::<DmName>(wallet).unwrap().name,
            "wallet displaying HoP ID"
        );
        assert_eq!(
            world.get::<WalletAccess>(wallet).unwrap().0,
            access(&["mining", "hop", "change_ids"])
        );
        assert!(
            world
                .get::<Appearance>(wallet)
                .unwrap()
                .overlays
                .contains(&Overlay::new(ss13_shared::IconStateId(3)))
        );
        // `GetAccess` through the ID slot: every card's access.
        let mob = world
            .spawn(crate::inventory::Inventory {
                id: Some(wallet),
                ..default()
            })
            .id();
        let opened = crate::inventory::mob_access(&world, mob);
        assert!(opened.contains(&"mining".to_owned()) && opened.contains(&"hop".to_owned()));
        // The HoP card out: the miner's card is in front, the name and sprite follow.
        world.entity_mut(hop).remove::<StoredIn>();
        refresh(&mut world, wallet);
        assert_eq!(front_id(&world, wallet), Some(miner));
        assert_eq!(
            world.get::<DmName>(wallet).unwrap().name,
            "wallet displaying miner ID"
        );
        let overlays = &world.get::<Appearance>(wallet).unwrap().overlays;
        assert!(!overlays.contains(&Overlay::new(ss13_shared::IconStateId(3))));
        assert!(overlays.contains(&Overlay::new(ss13_shared::IconStateId(2))));
        // A magnetic card jumps to the front.
        let agent = card(&mut world, "agent ID", 4, &[]);
        world.entity_mut(agent).insert(MagneticId);
        assert_eq!(front_id(&world, wallet), Some(agent));
    }
}
