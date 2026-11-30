//! Duffel bag zippers (server), after tg `/obj/item/storage/backpack/duffelbag`
//! (`code/game/objects/items/storage/dufflebags.dm`) and BandaStation's modified duffel bags
//! (`modular_bandastation/objects/code/items/storage/duffelbag.dm`).
//!
//! - A duffel bag starts zipped up ([`Zipped`], `set_zipper(TRUE)` in `Initialize`): its storage
//!   is soft-locked (no opening, inserting, taking out or dumping: `crate::storage`).
//! - Used in hand, or clicked with an empty hand where it is worn, a zipped bag unzips after
//!   `unzip_duration` with its sound; an unzipped one used in hand or right-clicked where it is
//!   worn zips up after 0.5 s (`attack_self`, `attack_hand`, `attack_hand_secondary`); the
//!   "Unzip"/"Zip" button does the same (`/datum/action/item_action/zipper`,
//!   `crate::storage_quick`).
//! - Unzipped, it slows its wearer by `zip_slowdown` (`crate::clothing::slowdown`).
// shortcut: no speed potion (`on_speed_potioned`); the cursed living duffel bag's
// `curse_of_hunger` is not ported.

use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_shared::chat::Span;

use crate::inventory::{CarriedBy, Inventory};

pub const DUFFELBAG: &str = "/obj/item/storage/backpack/duffelbag";
const UN_ZIP: &str = "sound/items/zip/un_zip.ogg";
const ZIP_UP: &str = "sound/items/zip/zip_up.ogg";
/// `zip_up_duration`, deciseconds.
const ZIP_UP_DS: f32 = 5.0;

/// `zipped_up` of a duffel bag.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zipped(pub bool);

/// `zip_slowdown`, `unzip_duration` (deciseconds) and `unzip_sfx` of a duffel bag type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZipSpec {
    pub zip_slowdown: f32,
    pub unzip_ds: f32,
    pub unzip_sfx: &'static str,
}

/// The types that set their own zipper vars, most specific first.
const SPECS: [(&str, ZipSpec); 3] = [
    (
        "/obj/item/storage/backpack/duffelbag/syndie/centcom",
        ZipSpec {
            zip_slowdown: 0.0,
            unzip_ds: 5.0,
            unzip_sfx: ZIP_UP,
        },
    ),
    (
        "/obj/item/storage/backpack/duffelbag/syndie",
        ZipSpec {
            zip_slowdown: 0.3,
            unzip_ds: 5.0,
            unzip_sfx: ZIP_UP,
        },
    ),
    (
        "/obj/item/storage/backpack/duffelbag/cursed",
        ZipSpec {
            zip_slowdown: 2.0,
            unzip_ds: 21.0,
            unzip_sfx: UN_ZIP,
        },
    ),
];
const DEFAULT_SPEC: ZipSpec = ZipSpec {
    zip_slowdown: 1.0,
    unzip_ds: 21.0,
    unzip_sfx: UN_ZIP,
};

/// The zipper vars of `path`; `None` for anything but a duffel bag.
pub fn spec(path: &str) -> Option<ZipSpec> {
    if !is_under(path, DUFFELBAG) {
        return None;
    }
    Some(
        SPECS
            .iter()
            .find(|(root, _)| is_under(path, root))
            .map_or(DEFAULT_SPEC, |(_, s)| *s),
    )
}

fn spec_of(world: &World, bag: Entity) -> Option<ZipSpec> {
    spec(&world.get::<DmItem>(bag)?.path)
}

/// `Initialize`: a new duffel bag is zipped up.
pub fn init(world: &mut World, item: Entity) {
    if spec_of(world, item).is_some() && world.get::<Zipped>(item).is_none() {
        world.entity_mut(item).insert(Zipped(true));
    }
}

/// A zipped duffel bag: its storage is `STORAGE_SOFT_LOCKED`.
pub fn is_zipped(world: &World, bag: Entity) -> bool {
    world.get::<Zipped>(bag).is_some_and(|z| z.0)
}

/// `set_zipper`: the lock and the slowdown follow.
pub fn set_zipper(world: &mut World, bag: Entity, zipped: bool) {
    let Some(spec) = spec_of(world, bag) else {
        return;
    };
    if world.get::<Zipped>(bag) == Some(&Zipped(zipped)) {
        return;
    }
    world.entity_mut(bag).insert(Zipped(zipped));
    if let Some(mut dm) = world.get_mut::<DmItem>(bag) {
        if zipped {
            dm.slowdown -= spec.zip_slowdown;
        } else {
            dm.slowdown += spec.zip_slowdown;
        }
    }
}

/// `attack_self` (and its secondary): a held bag unzips if zipped, else zips. True when `item`
/// is a duffel bag.
pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if spec_of(world, item).is_none() {
        return false;
    }
    start(world, client, mob, item, !is_zipped(world, item));
    true
}

/// `attack_hand` on the bag where `mob` wears or holds it: a zipped bag unzips instead of
/// opening. True when it took the click.
pub fn attack_hand(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if !is_zipped(world, item) || world.get::<CarriedBy>(item).map(|c| c.0) != Some(mob) {
        return false;
    }
    start(world, client, mob, item, false);
    true
}

/// `attack_hand_secondary`: an unzipped bag `mob` wears or holds zips up.
pub fn attack_hand_secondary(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if spec_of(world, item).is_none() || world.get::<CarriedBy>(item).map(|c| c.0) != Some(mob) {
        return false;
    }
    if !is_zipped(world, item) {
        start(world, client, mob, item, true);
    }
    true
}

/// The balloon, the sound and the `do_after` of zipping (`zip`) or unzipping `bag`.
pub fn start(world: &mut World, client: Entity, mob: Entity, bag: Entity, zip: bool) {
    let Some(spec) = spec_of(world, bag) else {
        return;
    };
    let (text, sound, delay) = if zip {
        ("zipping...", ZIP_UP, ZIP_UP_DS)
    } else {
        ("unzipping...", spec.unzip_sfx, spec.unzip_ds)
    };
    crate::balloon::balloon_alert(world, mob, bag, text);
    if let Some(at) = crate::explosions::turf_of(world, bag) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(at, sound, 100.0, false));
    }
    // A carried bag has no tile: the timer watches its wearer.
    crate::tools::do_after(
        world,
        crate::tools::Actor {
            client,
            mob,
            item: None,
        },
        mob,
        delay,
        0,
        crate::construction::Job::Interact(crate::drag::DragJob::Zipper { bag, zip }),
    );
}

/// End of the zipper `do_after`: `zipper_matches` (nobody zipped it meanwhile) and the bag is
/// still on the user.
pub fn complete(world: &mut World, mob: Entity, bag: Entity, zip: bool) {
    // `zipper_matches` is the `do_after`'s `extra_checks`: a mismatch fails it.
    if is_zipped(world, bag) == zip {
        failed(world, mob, zip);
        return;
    }
    if !world.get::<Inventory>(mob).is_some_and(|i| i.holds(bag)) {
        return;
    }
    set_zipper(world, bag, zip);
    crate::balloon::balloon_alert(world, mob, bag, if zip { "zipped" } else { "unzipped" });
}

/// A failed zipper `do_after`: `user.balloon_alert(user, "unzip failed!")`.
pub fn failed(world: &mut World, mob: Entity, zip: bool) {
    let text = if zip { "zip failed!" } else { "unzip failed!" };
    crate::balloon::balloon_alert(world, mob, mob, text);
}

/// `examine`.
pub fn examine_lines(world: &World, item: Entity, lines: &mut Vec<(Span, String)>) {
    let Some(&Zipped(zipped)) = world.get::<Zipped>(item) else {
        return;
    };
    let text = if zipped {
        "It's zipped up, preventing you from accessing its contents."
    } else {
        "It's unzipped, and harder to move in."
    };
    lines.push((Span::Plain, text.to_owned()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duffel_types_keep_their_zipper_vars() {
        assert_eq!(
            spec("/obj/item/storage/backpack/duffelbag/med"),
            Some(DEFAULT_SPEC)
        );
        assert_eq!(
            spec("/obj/item/storage/backpack/duffelbag/syndie/ammo").map(|s| s.zip_slowdown),
            Some(0.3)
        );
        assert_eq!(
            spec("/obj/item/storage/backpack/duffelbag/syndie/centcom/med").map(|s| s.zip_slowdown),
            Some(0.0)
        );
        assert_eq!(spec("/obj/item/storage/backpack"), None);
    }

    #[test]
    fn unzipping_unlocks_and_slows() {
        let mut world = World::new();
        let mob = world.spawn_empty().id();
        let bag = world
            .spawn((
                DmItem {
                    path: DUFFELBAG.into(),
                    slowdown: 0.0,
                    ..default()
                },
                CarriedBy(mob),
            ))
            .id();
        world.entity_mut(mob).insert(Inventory {
            back: Some(bag),
            ..default()
        });
        init(&mut world, bag);
        assert!(is_zipped(&world, bag));
        complete(&mut world, mob, bag, false);
        assert!(!is_zipped(&world, bag));
        assert_eq!(world.get::<DmItem>(bag).unwrap().slowdown, 1.0);
        // Already unzipped: a second unzip does nothing.
        complete(&mut world, mob, bag, false);
        assert_eq!(world.get::<DmItem>(bag).unwrap().slowdown, 1.0);
        complete(&mut world, mob, bag, true);
        assert!(is_zipped(&world, bag));
        assert_eq!(world.get::<DmItem>(bag).unwrap().slowdown, 0.0);
        // Taken off meanwhile: nothing.
        world.get_mut::<Inventory>(mob).unwrap().back = None;
        complete(&mut world, mob, bag, false);
        assert!(is_zipped(&world, bag));
    }
}
