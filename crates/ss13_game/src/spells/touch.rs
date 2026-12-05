//! The touch spells of `code/modules/spells/spell_types/touch/` beyond Smite
//! ([`super::effects`] holds the hand itself): `is_valid_target`, `cast_on_hand_hit` and
//! `on_antimagic_triggered`.
//!
//! - Scream For Me: a human screams and every bodypart it has gets a critical slash
//!   (`cause_wound_of_type_and_severity(WOUND_SLASH, part, MODERATE, CRITICAL)` picks the
//!   highest); antimagic slashes the caster's arm that held the hand instead.
//! - Bestow Cursed Duffel Bag (carbons only): flash, 5 s immobilized and knocked down, 80
//!   stamina; then a cursed duffel bag on the back (the worn back item falls), else in a hand
//!   (the held items fall, the inactive one first). A victim already wearing one only collapses.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_shared::protocol::InventorySlot;

use super::pointed::{drop_slot, equip_or_delete};
use super::{Spell, chat_to};
use crate::combat::CombatRng;
use crate::human::HumanLook;
use crate::inventory::Inventory;
use crate::medical::name_of;
use crate::medical::wounds::{Limbs, WoundKind, apply_wound};
use crate::zone::BodyZone;

const CURSED_DUFFELBAG: &str = "/obj/item/storage/backpack/duffelbag/cursed";
/// `duffelbag`'s `elaborate_backstory`.
const BACKSTORIES: [&str; 7] = [
    "spacewar origin story",
    "military background",
    "corporate connections",
    "life in the colonies",
    "anti-government activities",
    "upbringing on the space farm",
    "fond memories with your buddy Keith",
];

fn backstory(world: &mut World) -> &'static str {
    let i = world
        .resource_mut::<CombatRng>()
        .range(0, BACKSTORIES.len() as u32 - 1) as usize;
    BACKSTORIES[i]
}

/// `is_valid_target` of a touch spell on a living `target`.
pub(super) fn valid_target(world: &World, spell: Spell, target: Entity) -> bool {
    match spell {
        // `iscarbon`.
        Spell::DuffelCurse => world
            .get::<crate::medical::organs::OrganHost>(target)
            .is_some(),
        _ => true,
    }
}

/// `on_antimagic_triggered` of the touch spells here.
pub(super) fn on_antimagic(
    world: &mut World,
    mob: Entity,
    hand: Entity,
    spell: Spell,
    victim: Entity,
) {
    let victim_name = name_of(world, victim);
    match spell {
        Spell::ScreamForMe => {
            let caster = name_of(world, mob);
            crate::medical::visible_userdanger(
                world,
                mob,
                &format!("The spell bounces from {victim_name}'s skin back into your arm!"),
                &format!("The feedback mutilates {caster}'s arm!"),
                Span::Warning,
            );
            // `get_holding_bodypart_of_item(hand)`.
            let arm = world
                .get::<Inventory>(mob)
                .and_then(|i| i.hands.iter().position(|&h| h == Some(hand)))
                .map(|i| {
                    if i == 0 {
                        BodyZone::LArm
                    } else {
                        BodyZone::RArm
                    }
                });
            if let Some(zone) = arm {
                slash(world, mob, zone);
            }
        }
        Spell::DuffelCurse => {
            chat_to(
                world,
                mob,
                Span::Warning,
                format!("The spell can't seem to affect {victim_name}!"),
            );
            let story = backstory(world);
            chat_to(
                world,
                victim,
                Span::Warning,
                format!(
                    "You really don't feel like talking about your {story} with complete \
                     strangers today."
                ),
            );
        }
        _ => {}
    }
}

/// `cast_on_hand_hit` of the touch spells here: false keeps the hand.
pub(super) fn hand_hit(world: &mut World, mob: Entity, spell: Spell, victim: Entity) -> bool {
    match spell {
        Spell::ScreamForMe => scream_for_me(world, victim),
        Spell::DuffelCurse => {
            duffelbag(world, mob, victim);
            true
        }
        _ => false,
    }
}

/// `cause_wound_of_type_and_severity(WOUND_SLASH, part, MODERATE, CRITICAL)`: the critical
/// slash, on a bodypart that is there.
fn slash(world: &mut World, mob: Entity, zone: BodyZone) {
    if let Some(mut limbs) = world.get_mut::<Limbs>(mob) {
        let limb = limbs.limb_mut(zone);
        if !limb.missing {
            apply_wound(limb, WoundKind::SlashCritical);
        }
    }
}

/// `scream_for_me/cast_on_hand_hit`.
fn scream_for_me(world: &mut World, victim: Entity) -> bool {
    if world.get::<HumanLook>(victim).is_none() {
        return false;
    }
    crate::medical::diseases::emote(world, victim, "scream");
    for zone in BodyZone::ALL {
        slash(world, victim, zone);
    }
    true
}

/// `duffelbag/cast_on_hand_hit`.
fn duffelbag(world: &mut World, mob: Entity, victim: Entity) {
    crate::vision::flash_act(world, victim, 1, false, false, 2.5);
    crate::status_effects::apply(world, victim, crate::status_effects::Incap::Immobilize, 5.0);
    crate::status_effects::adjust_stamina(world, victim, 80.0);
    crate::status_effects::knockdown(world, victim, 5.0, 0.0);
    let cursed = world
        .get::<Inventory>(victim)
        .and_then(|i| i.back)
        .and_then(|b| crate::construction::path_of(world, b))
        .is_some_and(|p| is_under(&p, CURSED_DUFFELBAG));
    let name = name_of(world, victim);
    if cursed {
        chat_to(
            world,
            mob,
            Span::Warning,
            format!(
                "The burden of {name}'s duffel bag becomes too much, shoving them to the floor!"
            ),
        );
        chat_to(
            world,
            victim,
            Span::Warning,
            "The weight of this bag becomes overburdening!",
        );
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, victim) else {
        return;
    };
    let Some(bag) = crate::construction::spawn_obj(world, CURSED_DUFFELBAG, pos) else {
        return;
    };
    let story = backstory(world);
    crate::medical::visible(
        world,
        victim,
        &format!(
            "You feel something attaching itself to you, and a strong desire to discuss your \
             {story} at length!"
        ),
        &format!("A growling duffel bag appears on {name}!"),
        Span::Danger,
    );
    // On the back first (`equip_to_slot_if_possible(..., qdel_on_fail = TRUE)`).
    if drop_slot(world, victim, InventorySlot::Back) {
        equip_or_delete(world, victim, bag, InventorySlot::Back);
        return;
    }
    // Else an empty hand, else the inactive hand emptied, else the active one.
    if give(world, victim, bag, pos) {
        return;
    }
    let (active, inactive) = match world.get::<Inventory>(victim) {
        Some(inv) => (inv.active, 1 - inv.active),
        None => return,
    };
    for hand in [inactive, active] {
        let slot = if hand == 0 {
            InventorySlot::LeftHand
        } else {
            InventorySlot::RightHand
        };
        drop_slot(world, victim, slot);
        if give(world, victim, bag, pos) {
            return;
        }
    }
    // tg leaves the bag where it appeared.
}

/// `put_in_hands`: the bag into an empty hand, the active one first.
fn give(world: &mut World, mob: Entity, bag: Entity, pos: TilePos) -> bool {
    let given = super::effects::put_in_hands(world, mob, bag);
    if given {
        crate::construction::tile_changed(world, pos);
        crate::inventory::refresh_look(world, mob);
    }
    given
}
