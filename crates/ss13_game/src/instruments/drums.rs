//! BandaStation's drum kit (`modular_bandastation/objects/code/items/instruments.dm`): a
//! stationary instrument that plays only fastened and whole, is drawn above its drummer while
//! fastened (`_active` while playing, `_broken` once broken), seats one (`can_buckle`,
//! `buckle_dir = SOUTH`), and folds with a wrench into a carried case that a wrench unfolds onto
//! the user's tile, fastened.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, DmObj};
use ss13_net::server::Networked;
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Layer, TilePos};

use super::{Song, stop_playing};
use crate::inventory::Inventory;
use crate::modpc::pda::turf_of;
use crate::obj_damage::Integrity;
use crate::tools::tell;

pub const KIT: &str = "/obj/structure/musician/drumskit";
pub const FOLDED: &str = "/obj/item/instrument/drumskit_folded";
/// `DRUMKIT_ANCHORED_LAYER`.
const ANCHORED_LAYER: f32 = 5.0;

pub fn is_kit_path(path: &str) -> bool {
    is_under(path, KIT)
}

pub fn is_kit(world: &World, e: Entity) -> bool {
    world.get::<DmObj>(e).is_some_and(|o| is_kit_path(&o.path))
}

pub fn is_folded(world: &World, e: Entity) -> bool {
    world
        .get::<DmItem>(e)
        .is_some_and(|i| is_under(&i.path, FOLDED))
}

fn broken(world: &World, kit: Entity) -> bool {
    world.get::<Integrity>(kit).is_some_and(|i| i.broken)
}

/// `update_icon_state`.
pub fn refresh(world: &mut World, kit: Entity) {
    if !is_kit(world, kit) {
        return;
    }
    let Some(atom) = world.get::<DmAtom>(kit) else {
        return;
    };
    let (base, initial_layer) = (atom.icon_state.clone(), atom.layer);
    let broken = broken(world, kit);
    let anchored = crate::obj_damage::anchored(world, kit);
    let playing = world.get::<Song>(kit).is_some_and(|s| s.playing);
    let (state, layer) = if broken {
        (format!("{base}_broken"), initial_layer)
    } else if anchored {
        let state = if playing {
            format!("{base}_active")
        } else {
            base
        };
        (state, ANCHORED_LAYER)
    } else {
        return;
    };
    crate::obj_damage::set_icon_state(world, kit, &state);
    if let Some(mut appearance) = world.get_mut::<Appearance>(kit)
        && appearance.layer != Layer(layer)
    {
        appearance.layer = Layer(layer);
    }
}

/// `atom_break`: broken for good. True when `kit` is a drum kit.
pub fn atom_break(world: &mut World, kit: Entity) -> bool {
    if !is_kit(world, kit) {
        return false;
    }
    if let Some(mut integrity) = world.get_mut::<Integrity>(kit) {
        integrity.broken = true;
    }
    stop_playing(world, kit);
    refresh(world, kit);
    true
}

/// `tool_act` with a wrench -> `pack_to_item`: the kit folds into its case, into the user's
/// hands or onto the floor.
pub fn pack(world: &mut World, client: Entity, mob: Entity, kit: Entity) {
    if broken(world, kit) {
        tell(
            world,
            client,
            Span::Warning,
            "Она сломана и не складывается.",
        );
        return;
    }
    if crate::medical::surgery::buckled_to(world, kit).is_some() {
        tell(
            world,
            client,
            Span::Warning,
            "Кто-то сидит за установкой. Сначала отстегните их.",
        );
        return;
    }
    let Some(&pos) = world.get::<TilePos>(kit) else {
        return;
    };
    stop_playing(world, kit);
    let name = crate::medical::name_of(world, kit);
    let Some(case) = crate::construction::spawn_detached(world, FOLDED) else {
        return;
    };
    world.entity_mut(case).insert(Networked);
    world.despawn(kit);
    crate::construction::tile_changed(world, pos);
    let inventory = world.get::<Inventory>(mob).cloned();
    let free_hand = inventory
        .as_ref()
        .is_some_and(|i| i.hands.iter().any(Option::is_none));
    match inventory {
        Some(inventory) if free_hand => {
            crate::storage::put_in_hands(world, mob, &inventory, case);
            tell(
                world,
                client,
                Span::Notice,
                format!("Вы складываете {name} в чехол и берёте его в руки."),
            );
        }
        _ => {
            world.entity_mut(case).insert(pos);
            tell(
                world,
                client,
                Span::Notice,
                format!("Вы складываете {name} в чехол и кладёте рядом."),
            );
        }
    }
}

/// The folded kit's `tool_act` with a wrench: a fastened kit on the user's tile, the case gone.
pub fn unfold(world: &mut World, client: Entity, mob: Entity, case: Entity) {
    let Some(pos) = turf_of(world, mob).or_else(|| turf_of(world, case)) else {
        tell(
            world,
            client,
            Span::Warning,
            "Здесь нельзя развернуть установку.",
        );
        return;
    };
    let Some(kit) = crate::construction::spawn_obj(world, KIT, pos) else {
        return;
    };
    crate::obj_damage::set_anchored(world, kit, true);
    refresh(world, kit);
    let name = crate::medical::name_of(world, kit);
    if let Some(mut inventory) = world.get_mut::<Inventory>(mob)
        && let Some(slot) = inventory.slot_of(case)
    {
        *inventory.slot_mut(slot) = None;
    }
    world.despawn(case);
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы разворачиваете {name} и фиксируете её на полу."),
    );
}
