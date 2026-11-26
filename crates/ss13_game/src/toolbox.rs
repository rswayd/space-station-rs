//! Toolbox latches (server), after tg `/obj/item/storage/toolbox`
//! (`code/game/objects/items/storage/toolboxes/_toolbox.dm`): a toolbox with `has_latches`
//! rolls its latches in `Initialize` (one; 10% two, of those 1% three, of those 0.1% four) and
//! draws them as an overlay (`update_overlays`).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, IconIndex};
use ss13_shared::{Appearance, Overlay};

pub const TOOLBOX: &str = "/obj/item/storage/toolbox";
/// The toolboxes with `has_latches = FALSE`.
const NO_LATCHES: [&str; 4] = [
    "/obj/item/storage/toolbox/mechanical/old",
    "/obj/item/storage/toolbox/emergency/old",
    "/obj/item/storage/toolbox/ammobox",
    "/obj/item/storage/toolbox/guncase",
];

/// `latches` of a toolbox with latches.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Latches(pub &'static str);

pub fn has_latches(path: &str) -> bool {
    is_under(path, TOOLBOX) && !NO_LATCHES.iter().any(|root| is_under(path, root))
}

/// `Initialize`'s roll, from three uniform rolls in [0, 1).
pub fn roll(mut unit: impl FnMut() -> f64) -> &'static str {
    if unit() >= 0.10 {
        return "single_latch";
    }
    if unit() >= 0.01 {
        return "double_latch";
    }
    if unit() >= 0.001 {
        return "triple_latch";
    }
    "quad_latch"
}

/// `Initialize` of a toolbox: its latches and their overlay.
pub fn init(world: &mut World, item: Entity) {
    let latches = world
        .get::<DmItem>(item)
        .is_some_and(|i| has_latches(&i.path))
        && world.get::<Latches>(item).is_none();
    if !latches {
        return;
    }
    let state = world
        .try_resource_scope(|_, mut rng: Mut<crate::storage::ContentsRng>| {
            roll(|| (rng.0.next_u64() >> 11) as f64 / (1u64 << 53) as f64)
        })
        .unwrap_or("single_latch");
    world.entity_mut(item).insert(Latches(state));
    let overlay = world
        .get::<DmAtom>(item)
        .and_then(|atom| world.get_resource::<IconIndex>()?.get(&atom.icon, state));
    if let Some(overlay) = overlay
        && let Some(mut look) = world.get_mut::<Appearance>(item)
    {
        look.overlays.push(Overlay::new(overlay));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latches_roll_and_old_toolboxes_have_none() {
        let rolls = |seq: [f64; 3]| {
            let mut it = seq.into_iter();
            roll(move || it.next().unwrap_or(1.0))
        };
        assert_eq!(rolls([0.5, 0.0, 0.0]), "single_latch");
        assert_eq!(rolls([0.05, 0.5, 0.0]), "double_latch");
        assert_eq!(rolls([0.05, 0.005, 0.5]), "triple_latch");
        assert_eq!(rolls([0.05, 0.005, 0.0005]), "quad_latch");
        assert!(has_latches("/obj/item/storage/toolbox/mechanical"));
        assert!(!has_latches(
            "/obj/item/storage/toolbox/mechanical/old/clean"
        ));
        assert!(!has_latches("/obj/item/storage/toolbox/guncase/traitor"));
        assert!(!has_latches("/obj/item/storage/backpack"));
    }
}
