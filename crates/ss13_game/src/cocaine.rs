//! BandaStation's cocaine and crack doses (server), after `modular_bandastation/objects/code/
//! items/chems/drugs/cocaine_item.dm` and `cocaine_chem.dm` (the reagents are `crate::drugs`).
//!
//! - Frozen cocaine (`powder_cocaine`) and freebased cocaine (`freebase_cocaine`) leave one
//!   dose (cocaine, crack) per reaction where the container is (`crate::chem`).
//! - A dose of cocaine or a cocaine road is snorted (3 s, the mouth uncovered): its reagents are
//!   swallowed and it is gone. Clicked on oneself, or right-clicked with an empty hand within
//!   reach.
//! - Used in hand (1 s), a dose of cocaine divides into five roads, a cocaine brick breaks into
//!   five doses; a sharp item cuts a crack brick into four crack. All land on the user's tile.

use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use crate::chem::ChemJob;
use crate::inventory::{CarriedBy, Inventory};
use crate::medical::{name_of, visible};
use crate::modpc::pda::turf_of;
use crate::sound::{PlaySound, playsound};
use crate::tools::{Actor, DoAfter, tell};

pub const COCAINE: &str = "/obj/item/reagent_containers/cocaine";
pub const COCAINE_ROAD: &str = "/obj/item/reagent_containers/cocaine_small";
pub const COCAINE_BRICK: &str = "/obj/item/reagent_containers/cocainebrick";
pub const CRACK: &str = "/obj/item/reagent_containers/crack";
pub const CRACK_BRICK: &str = "/obj/item/reagent_containers/crackbrick";
const SNIFF: &str = "modular_bandastation/objects/code/items/chems/sound/drugs_sniff.ogg";
/// `do_after(user, 3 SECONDS)` of `snort`, `1 SECONDS` of `attack_self`, in deciseconds.
const SNORT_DS: f32 = 30.0;
const SPLIT_DS: f32 = 10.0;

pub struct CocainePlugin;

impl Plugin for CocainePlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // A dose divides, a brick breaks (before `chem::attack_self`).
        app.add_click_handler(ClickPhase::AttackSelf, 1092, |w, c| {
            split(w, c.client, c.mob, c.target)
        });
        // A dose clicked on oneself is snorted; a sharp item cuts a crack brick.
        app.add_click_handler(ClickPhase::HeldOnTarget, 3692, |w, c| {
            c.held.is_some_and(|h| {
                (c.target == c.mob && start_snort(w, c.client, c.mob, h))
                    || cut_crack(w, c.client, c.mob, h, c.target)
            })
        });
        // A sharp item on a crack brick in the other hand.
        app.add_click_handler(ClickPhase::OtherHand, 462, |w, c| {
            c.held
                .is_some_and(|h| cut_crack(w, c.client, c.mob, h, c.target))
        });
        // Right click with an empty hand: a dose within reach is snorted.
        app.add_click_handler(ClickPhase::EmptyHand, 3592, |w, c| {
            c.modifiers.right && start_snort(w, c.client, c.mob, c.target)
        });
    }
}

fn path(world: &World, e: Entity) -> Option<&str> {
    world.get::<DmItem>(e).map(|i| i.path.as_str())
}

fn is(world: &World, e: Entity, root: &str) -> bool {
    path(world, e).is_some_and(|p| is_under(p, root))
}

/// The dose a BandaStation cocaine reaction leaves (`on_reaction`).
pub fn reaction_item(reaction: &str) -> Option<&'static str> {
    match reaction {
        "/datum/chemical_reaction/powder_cocaine" => Some(COCAINE),
        "/datum/chemical_reaction/freebase_cocaine" => Some(CRACK),
        _ => None,
    }
}

fn snortable(world: &World, e: Entity) -> bool {
    is(world, e, COCAINE) || is(world, e, COCAINE_ROAD)
}

/// `snort` up to its `do_after`. True when `item` is a dose.
pub fn start_snort(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if !snortable(world, item) {
        return false;
    }
    // `iscarbon`.
    if world.get::<crate::chem::MobReagents>(mob).is_none() || world.get::<Inventory>(mob).is_none()
    {
        return true;
    }
    // `in_range` of a dose on the floor.
    if world.get::<CarriedBy>(item).is_none() {
        let near = turf_of(world, mob)
            .zip(turf_of(world, item))
            .and_then(|(a, b)| a.chebyshev(b))
            .is_some_and(|d| d <= 1);
        if !near {
            return true;
        }
    }
    if let Some(cover) = crate::clothing::cover::mouth_covered(world, mob) {
        let head = world.get::<Inventory>(mob).and_then(|i| i.head) == Some(cover);
        let what = if head {
            "головной убор"
        } else {
            "маску"
        };
        tell(
            world,
            client,
            Span::Warning,
            format!("Сначала вам нужно снять {what}!"),
        );
        return true;
    }
    let (user, src) = (name_of(world, mob), name_of(world, item));
    visible(
        world,
        mob,
        &format!("Вы начинаете внюхивать {src}..."),
        &format!("{user} начинает внюхивать {src}."),
        Span::Notice,
    );
    let actor = Actor {
        client,
        mob,
        item: Some(item),
    };
    crate::tools::do_after(
        world,
        actor,
        mob,
        SNORT_DS,
        0,
        crate::construction::Job::Chem(ChemJob::Snort { dose: item }),
    );
    true
}

/// `snort` after its `do_after`: the dose's reagents swallowed, the dose gone.
pub fn finish_snort(world: &mut World, mob: Entity, action: &DoAfter, dose: Entity) {
    if world.get_entity(dose).is_err() || !snortable(world, dose) {
        return;
    }
    let src = name_of(world, dose);
    tell(
        world,
        action.client,
        Span::Notice,
        format!("Ты закончил внюхивать {src}."),
    );
    let total = crate::chem::holder(world, dose).map_or(0.0, |h| h.total_volume);
    if total > 0.0 {
        crate::chem::transfer_to_mob(world, dose, mob, total, true);
    }
    if let Some(pos) = turf_of(world, dose) {
        playsound(world, PlaySound::new(pos, SNIFF, 15.0, true));
    }
    drop_from_hands(world, dose);
    world.despawn(dose);
}

fn drop_from_hands(world: &mut World, item: Entity) {
    let Some(carrier) = world.get::<CarriedBy>(item).map(|c| c.0) else {
        return;
    };
    if let Some(mut inventory) = world.get_mut::<Inventory>(carrier)
        && let Some(slot) = inventory.slot_of(item)
    {
        *inventory.slot_mut(slot) = None;
    }
}

/// `attack_self` of a dose (divides) or a cocaine brick (breaks), up to its `do_after`.
fn split(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    let (own, others) = if is(world, item, COCAINE) {
        ("Ты начинаешь делить", "начинает делить")
    } else if is(world, item, COCAINE_BRICK) {
        ("Ты начинаешь ломать", "начинает ломать")
    } else {
        return false;
    };
    let (user, src) = (name_of(world, mob), name_of(world, item));
    visible(
        world,
        mob,
        &format!("{own} {src}..."),
        &format!("{user} {others} {src}."),
        Span::Notice,
    );
    let actor = Actor {
        client,
        mob,
        item: Some(item),
    };
    crate::tools::do_after(
        world,
        actor,
        mob,
        SPLIT_DS,
        0,
        crate::construction::Job::Chem(ChemJob::Split { dose: item }),
    );
    true
}

/// The pieces of `item` on `pos`, `item` gone.
fn break_into(world: &mut World, item: Entity, piece: &str, count: u32, pos: TilePos) {
    for _ in 0..count {
        crate::construction::spawn_obj(world, piece, pos);
    }
    drop_from_hands(world, item);
    world.despawn(item);
}

/// `attack_self` after its `do_after`: five roads or five doses on the user's tile.
pub fn finish_split(world: &mut World, mob: Entity, action: &DoAfter, dose: Entity) {
    if world.get_entity(dose).is_err() {
        return;
    }
    let (done, piece) = if is(world, dose, COCAINE) {
        ("Ты закончил делить", COCAINE_ROAD)
    } else if is(world, dose, COCAINE_BRICK) {
        ("Ты закончил ломать", COCAINE)
    } else {
        return;
    };
    let Some(pos) = turf_of(world, mob) else {
        return;
    };
    let src = name_of(world, dose);
    tell(world, action.client, Span::Notice, format!("{done} {src}."));
    break_into(world, dose, piece, 5, pos);
}

/// `crackbrick/attackby` with a sharp item: four crack on the user's tile.
fn cut_crack(world: &mut World, client: Entity, mob: Entity, held: Entity, brick: Entity) -> bool {
    if !is(world, brick, CRACK_BRICK) {
        return false;
    }
    let sharp = world
        .get::<ss13_mapload::DmWounding>(held)
        .is_some_and(|w| w.sharpness != 0);
    if !sharp {
        return false;
    }
    let Some(pos) = turf_of(world, mob) else {
        return true;
    };
    let src = name_of(world, brick);
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы разрезали {src} на несколько кусков."),
    );
    break_into(world, brick, CRACK, 4, pos);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cocaine_reactions_leave_their_doses() {
        assert_eq!(
            reaction_item("/datum/chemical_reaction/powder_cocaine"),
            Some(COCAINE)
        );
        assert_eq!(
            reaction_item("/datum/chemical_reaction/freebase_cocaine"),
            Some(CRACK)
        );
        assert_eq!(reaction_item("/datum/chemical_reaction/water"), None);
    }
}
