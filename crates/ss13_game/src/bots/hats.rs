//! Bots that wear hats, after tg `/datum/element/hat_wearer` (the hygienebot, the ED-209 and
//! the medbot add it).
//!
//! A head item used on such a bot is put on after 3 s of standing still (the bot's previous
//! hat drops); it is drawn on the bot as its worn sprite (`worn_icon`, `icon_state`) at the
//! kind's offset. The hat drops when the bot dies (`ELEMENT_DETACH_ON_HOST_DESTROY`).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, IconIndex};
use ss13_shared::{Overlay, TilePos};

use super::{Bot, BotKind, BotUserJob};
use crate::inventory::Inventory;
use crate::tools::Actor;

const HEAD: &str = "/obj/item/clothing/head";
/// The worn file of head items without their own (`icons/mob/clothing/head/default.dmi`).
const HEAD_WORN_DMI: &str = "icons/mob/clothing/head/default.dmi";
/// `place_hat`: `do_after(attacker, delay = 3 SECONDS)`.
const PLACE_DS: f32 = 30.0;

/// The hat a bot wears (inside it).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotHat(pub Entity);

/// The kind's `hat_offsets` (`pixel_w`, `pixel_z`), for the kinds with the element.
fn offsets(kind: BotKind) -> Option<[i16; 2]> {
    match kind {
        BotKind::Hygiene => Some([1, 1]),
        BotKind::Ed209 => Some([2, 0]),
        BotKind::Med => Some([4, -9]),
        _ => None,
    }
}

fn is_hat(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, HEAD))
}

/// `on_attack_by` with a head item: the hat goes on after the `do_after`. True when handled.
pub fn attack_by(world: &mut World, actor: Actor, item: Entity, mob: Entity) -> bool {
    let Some(kind) = world.get::<Bot>(mob).map(|b| b.kind) else {
        return false;
    };
    if offsets(kind).is_none() || !is_hat(world, item) {
        return false;
    }
    crate::tools::do_after(
        world,
        actor,
        mob,
        PLACE_DS,
        0,
        crate::construction::Job::Bot(BotUserJob::PlaceHat),
    );
    true
}

/// End of `place_hat`: the hat, still in the active hand, onto the bot (`on_entered` drops
/// the one it wore).
pub fn place(world: &mut World, user: Entity, action: &crate::tools::DoAfter) {
    let mob = action.target;
    let Some(hat) = action.item.filter(|&i| {
        world
            .get::<Inventory>(user)
            .is_some_and(|inv| inv.active_item() == Some(i))
    }) else {
        return;
    };
    if world.get::<Bot>(mob).is_none() || !is_hat(world, hat) {
        return;
    }
    drop_hat(world, mob);
    if let Some(mut inv) = world.get_mut::<Inventory>(user)
        && let Some(slot) = inv.hands.iter_mut().find(|h| **h == Some(hat))
    {
        *slot = None;
    }
    crate::storage::put_inside(world, hat, mob);
    world.entity_mut(mob).insert(BotHat(hat));
    super::refresh_look(world, mob);
}

/// The worn hat comes off onto the bot's tile (a new hat, the bot's death).
pub fn drop_hat(world: &mut World, mob: Entity) {
    let Some(BotHat(hat)) = world.get::<BotHat>(mob).copied() else {
        return;
    };
    world.entity_mut(mob).remove::<BotHat>();
    if world.get_entity(hat).is_ok()
        && let Some(&pos) = world.get::<TilePos>(mob)
    {
        crate::storage::take_out(world, hat, pos);
    }
    super::refresh_look(world, mob);
}

/// `on_overlays_updated`: the hat's `worn_icon` with its `icon_state`, at the kind's offset.
pub fn overlay(world: &World, mob: Entity) -> Option<Overlay> {
    let BotHat(hat) = *world.get::<BotHat>(mob)?;
    let offset = offsets(world.get::<Bot>(mob)?.kind)?;
    let item = world.get::<DmItem>(hat)?;
    let dmi = if item.worn_icon.is_empty() {
        HEAD_WORN_DMI
    } else {
        item.worn_icon.as_str()
    };
    let state = &world.get::<DmAtom>(hat)?.icon_state;
    let id = world.get_resource::<IconIndex>()?.get(dmi, state)?;
    Some(Overlay {
        pixel_offset: offset,
        ..Overlay::new(id)
    })
}
