//! Accessories with their own storage (server): BandaStation's accessory holsters
//! (`modular_bandastation/objects/code/items/clothing/accessories/holsters.dm`), its ammo vest
//! (`accessories.dm`) and tg's pocket protector (`under/accessories/badges.dm`), with the
//! `/datum/storage` limits and `set_holdable` lists their `Initialize` gives them
//! (`code/datums/storage/subtypes/holsters.dm`, `pockets.dm`).
//!
//! The storage is created in `Initialize` (`create_storage`), which the converter cannot read, so
//! the limits live in [`SPECS`]. The accessory keeps its own [`Storage`]: in a hand or on the
//! floor it opens like any storage item; pinned to a jumpsuit (tg `try_attach` ->
//! `clone_storage` with the accessory as `real_location`), clicking the jumpsuit opens it or
//! puts the held item in ([`crate::storage::storage_of`]). A jumpsuit takes one such accessory
//! (`can_attach_accessory`: "isn't compatible!"). BandaStation's `update_accessory_weight`: the
//! jumpsuit weighs as much as its heaviest accessory of normal weight or more.
//!
//! BandaStation's holster behaviour: a gun going in or out clicks (`holsterin`/`holsterout`);
//! the detective holster takes one gun, a second one goes back into the hands of whoever holds
//! or wears it ("В кобуре уже есть оружие!"); the quick-draw key ([`quick_draw`],
//! `quick_accessory_draw`) holsters the held gun or draws one, the tacticool holster two guns,
//! and a holster under a suit that hides the jumpsuit (`check_covering`) cannot be reached so.
// BandaStation's `holster/attack_hand` ("tries to rip the holster off") is not ported: an
// attached holster cannot be clicked, so it only stops taking a holster out of a worn bag.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmItem, DmWeight};

use ss13_shared::chat::Span;

use super::accessories::{AccessoryOf, attached};
use crate::inventory::{CarriedBy, Inventory};
use crate::storage::{Storage, Stored, StoredIn};

const TINY: u8 = 1;
const NORMAL: u8 = 3;
const BULKY: u8 = 4;

/// One storage accessory family: the most specific root first in [`SPECS`].
pub struct Spec {
    pub root: &'static str,
    pub storage: Storage,
    /// `set_holdable`: what goes in (type roots).
    pub holdable: &'static [&'static str],
    /// What `Initialize` itself spawns inside (not `PopulateContents`, which the converter
    /// lowers).
    pub initialize: &'static [&'static str],
}

const fn limits(max_slots: u32, max_specific_storage: u8, max_total_storage: u32) -> Storage {
    Storage {
        max_slots,
        max_specific_storage,
        max_total_storage,
    }
}

/// `/datum/storage/holster/New`.
const HOLSTER: &[&str] = &[
    "/obj/item/gun/ballistic/automatic/pistol",
    "/obj/item/gun/ballistic/revolver",
    "/obj/item/gun/energy/e_gun/mini",
    "/obj/item/gun/energy/disabler",
    "/obj/item/gun/energy/dueling",
    "/obj/item/food/grown/banana",
    "/obj/item/gun/energy/laser/thermal",
    "/obj/item/gun/energy/laser/pistol",
    "/obj/item/gun/ballistic/rifle/boltaction",
    "/obj/item/gun/energy/laser/captain",
    "/obj/item/gun/energy/e_gun/hos",
    "/obj/item/gun/energy/eg_14",
];

/// `/datum/storage/holster/energy/New`.
const ENERGY: &[&str] = &[
    "/obj/item/gun/energy/e_gun/mini",
    "/obj/item/gun/energy/disabler",
    "/obj/item/gun/energy/dueling",
    "/obj/item/food/grown/banana",
    "/obj/item/gun/energy/laser/thermal",
    "/obj/item/gun/energy/recharge/ebow",
    "/obj/item/gun/energy/laser/captain",
    "/obj/item/gun/energy/laser/pistol",
    "/obj/item/gun/energy/e_gun/hos",
    "/obj/item/gun/energy/eg_14",
    "/obj/item/gun/energy/disabler/smoothbore",
    "/obj/item/gun/energy/pulse/pistol",
];

/// `/datum/storage/holster/detective/New`.
const DETECTIVE: &[&str] = &[
    "/obj/item/gun/ballistic/automatic/pistol",
    "/obj/item/ammo_box/magazine/m9mm",
    "/obj/item/ammo_box/magazine/m9mm_aps",
    "/obj/item/ammo_box/magazine/m10mm",
    "/obj/item/ammo_box/magazine/m45",
    "/obj/item/ammo_box/magazine/m50",
    "/obj/item/gun/ballistic/revolver",
    "/obj/item/ammo_box/speedloader",
    "/obj/item/ammo_box/magazine/toy/pistol",
    "/obj/item/gun/energy/e_gun/mini",
    "/obj/item/gun/energy/disabler",
    "/obj/item/gun/energy/dueling",
    "/obj/item/gun/energy/laser/thermal",
    "/obj/item/gun/energy/laser/captain",
    "/obj/item/gun/energy/laser/pistol",
    "/obj/item/gun/energy/e_gun/hos",
    "/obj/item/gun/ballistic/rifle/boltaction",
    "/obj/item/gun/energy/eg_14",
];

/// `/datum/storage/pockets/holster/traitor/New` (the chameleon holster).
const TRAITOR: &[&str] = &[
    "/obj/item/gun/ballistic/automatic/pistol",
    "/obj/item/gun/ballistic/revolver",
    "/obj/item/food/grown/banana",
    "/obj/item/gun/energy/disabler",
    "/obj/item/gun/energy/laser/pistol",
    "/obj/item/gun/energy/laser/thermal",
    "/obj/item/gun/energy/laser/captain",
    "/obj/item/gun/energy/disabler/smoothbore",
    "/obj/item/gun/energy/pulse/pistol",
    "/obj/item/gun/energy/e_gun/hos",
    "/obj/item/gun/energy/eg_14",
    "/obj/item/gun/energy/dueling",
    "/obj/item/gun/energy/e_gun/mini",
];

/// `/datum/storage/pockets/holster/psyker/New`: the traitor list and ammo.
const PSYKER: &[&str] = &[
    "/obj/item/gun/ballistic/automatic/pistol",
    "/obj/item/gun/ballistic/revolver",
    "/obj/item/food/grown/banana",
    "/obj/item/gun/energy/disabler",
    "/obj/item/gun/energy/laser/pistol",
    "/obj/item/gun/energy/laser/thermal",
    "/obj/item/gun/energy/laser/captain",
    "/obj/item/gun/energy/disabler/smoothbore",
    "/obj/item/gun/energy/pulse/pistol",
    "/obj/item/gun/energy/e_gun/hos",
    "/obj/item/gun/energy/eg_14",
    "/obj/item/gun/energy/dueling",
    "/obj/item/gun/energy/e_gun/mini",
    "/obj/item/ammo_box/magazine",
    "/obj/item/ammo_box/speedloader",
];

/// `/datum/storage/holster/nukie/New` (BandaStation's list for the tacticool holster).
const NUKIE: &[&str] = &[
    "/obj/item/gun/ballistic/automatic/pistol",
    "/obj/item/gun/ballistic/revolver",
    "/obj/item/gun/ballistic/shotgun/automatic/combat/compact",
    "/obj/item/gun/ballistic/automatic/cm5/compact",
    "/obj/item/gun/ballistic/automatic/proto/unrestricted",
    "/obj/item/gun/ballistic/automatic/mini_uzi",
    "/obj/item/gun/energy/disabler",
    "/obj/item/gun/energy/laser/pistol",
    "/obj/item/gun/energy/laser/thermal",
    "/obj/item/gun/energy/laser/captain",
    "/obj/item/gun/energy/e_gun/hos",
    "/obj/item/gun/energy/eg_14",
    "/obj/item/gun/energy/dueling",
    "/obj/item/gun/energy/e_gun/mini",
    "/obj/item/knife/combat",
    "/obj/item/ammo_box/magazine",
    "/obj/item/ammo_box/speedloader",
    "/obj/item/ammo_casing",
    "/obj/item/grenade",
];

/// `/datum/storage/pockets/ammo_webbing/New`.
const AMMO: &[&str] = &[
    "/obj/item/ammo_box/magazine",
    "/obj/item/ammo_box/speedloader",
];

/// `/datum/storage/pockets/pocketprotector/New`.
const POCKET_PROTECTOR: &[&str] = &[
    "/obj/item/pen",
    "/obj/item/toy/crayon",
    "/obj/item/lipstick",
    "/obj/item/flashlight/pen",
];

pub const HOLSTER_ROOT: &str = "/obj/item/clothing/accessory/holster";
const DETECTIVE_ROOT: &str = "/obj/item/clothing/accessory/holster/detective";
const ENERGY_ROOT: &str = "/obj/item/clothing/accessory/holster/energy";
const TACTICOOL_ROOT: &str = "/obj/item/clothing/accessory/holster/tacticool";
/// The holsters with `check_covering = FALSE`.
const UNCOVERED: [&str; 3] = [
    "/obj/item/clothing/accessory/holster/psyker",
    "/obj/item/clothing/accessory/holster/chameleon",
    TACTICOOL_ROOT,
];
const GUN_ROOT: &str = "/obj/item/gun";
const ENERGY_GUN_ROOT: &str = "/obj/item/gun/energy";
const HOLSTER_IN: &str = "modular_bandastation/weapon/sound/ranged/holsterin.ogg";
const HOLSTER_OUT: &str = "modular_bandastation/weapon/sound/ranged/holsterout.ogg";

/// Every storage accessory, most specific root first.
pub static SPECS: [Spec; 9] = [
    Spec {
        root: "/obj/item/clothing/accessory/holster/energy",
        storage: limits(2, NORMAL, 16),
        holdable: ENERGY,
        initialize: &[],
    },
    Spec {
        root: DETECTIVE_ROOT,
        storage: limits(3, NORMAL, 16),
        holdable: DETECTIVE,
        initialize: &[],
    },
    // `/datum/storage/pockets` limits under the psyker's own.
    Spec {
        root: "/obj/item/clothing/accessory/holster/psyker",
        storage: limits(4, NORMAL, 50),
        holdable: PSYKER,
        initialize: &[
            "/obj/item/gun/ballistic/revolver/c38",
            "/obj/item/ammo_box/speedloader/c38",
            "/obj/item/ammo_box/speedloader/c38",
            "/obj/item/ammo_box/speedloader/c38",
        ],
    },
    Spec {
        root: "/obj/item/clothing/accessory/holster/chameleon",
        storage: limits(1, NORMAL, 50),
        holdable: TRAITOR,
        initialize: &[],
    },
    Spec {
        root: "/obj/item/clothing/accessory/holster/tacticool",
        storage: limits(2, BULKY, 16),
        holdable: NUKIE,
        initialize: &[],
    },
    Spec {
        root: HOLSTER_ROOT,
        storage: limits(1, NORMAL, 16),
        holdable: HOLSTER,
        initialize: &[],
    },
    Spec {
        root: "/obj/item/clothing/accessory/ammo_vest",
        storage: limits(4, NORMAL, 9),
        holdable: AMMO,
        initialize: &[],
    },
    Spec {
        root: "/obj/item/clothing/accessory/pocketprotector/full",
        storage: limits(3, TINY, 50),
        holdable: POCKET_PROTECTOR,
        initialize: &["/obj/item/pen/red", "/obj/item/pen", "/obj/item/pen/blue"],
    },
    Spec {
        root: "/obj/item/clothing/accessory/pocketprotector",
        storage: limits(3, TINY, 50),
        holdable: POCKET_PROTECTOR,
        initialize: &[],
    },
];

/// The storage accessory family of `path`, if it is one.
pub fn spec(path: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| is_under(path, s.root))
}

fn spec_of(world: &World, item: Entity) -> Option<&'static Spec> {
    spec(&world.get::<DmItem>(item)?.path)
}

/// The types `Initialize` spawns into storage accessories (their templates are built at start).
pub fn content_paths() -> impl Iterator<Item = &'static str> {
    SPECS.iter().flat_map(|s| s.initialize.iter().copied())
}

/// `create_storage` + the `Initialize` contents of a storage accessory at `path`.
pub fn initialize_contents(path: &str) -> &'static [&'static str] {
    spec(path).map_or(&[], |s| s.initialize)
}

/// `can_hold` of a storage accessory: true when it refuses `item`. False for other storages.
pub fn refuses(world: &World, storage: Entity, item: Entity) -> bool {
    let Some(spec) = spec_of(world, storage) else {
        return false;
    };
    let Some(path) = world.get::<DmItem>(item).map(|i| i.path.as_str()) else {
        return true;
    };
    !spec.holdable.iter().any(|root| is_under(path, root))
}

fn path_under(world: &World, e: Entity, root: &str) -> bool {
    world
        .get::<DmItem>(e)
        .is_some_and(|i| is_under(&i.path, root))
}

/// `playsound(src, sound, 25, TRUE)` at the holster.
fn click(world: &mut World, holster: Entity, sound: &str) {
    if let Some(at) = crate::explosions::turf_of(world, holster) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(at, sound.to_owned(), 25.0, true),
        );
    }
}

/// Who holds the holster, or the jumpsuit or bag it is in (`src.loc`, `src.loc.loc`).
fn holder(world: &World, holster: Entity) -> Option<Entity> {
    let outer = jumpsuit_of(world, holster).or_else(|| world.get::<StoredIn>(holster).map(|s| s.0));
    world
        .get::<CarriedBy>(holster)
        .or_else(|| world.get::<CarriedBy>(outer?))
        .map(|c| c.0)
}

/// `holster/Entered`: a gun clicks in; BandaStation's detective holster keeps one gun and hands a
/// second one back.
pub fn gun_entered(
    insert: On<Insert<StoredIn>>,
    stored: Query<&StoredIn>,
    items: Query<&DmItem>,
    mut commands: Commands,
) {
    let gun = insert.entity;
    let Ok(&StoredIn(holster)) = stored.get(gun) else {
        return;
    };
    // Every insertion in the world passes here: only a gun in a holster goes on.
    let under = |e: Entity, root: &str| items.get(e).is_ok_and(|i| is_under(&i.path, root));
    if !under(holster, HOLSTER_ROOT) || !under(gun, GUN_ROOT) {
        return;
    }
    commands.queue(move |world: &mut World| {
        if world.get_entity(gun).is_err()
            || world.get::<StoredIn>(gun).map(|s| s.0) != Some(holster)
            || !path_under(world, holster, HOLSTER_ROOT)
            || !path_under(world, gun, GUN_ROOT)
        {
            return;
        }
        click(world, holster, HOLSTER_IN);
        if !path_under(world, holster, DETECTIVE_ROOT) {
            return;
        }
        let other = world.get::<Stored>(holster).is_some_and(|s| {
            s.items()
                .iter()
                .any(|&e| e != gun && path_under(world, e, GUN_ROOT))
        });
        if !other {
            return;
        }
        let user = holder(world, holster);
        match user.and_then(|u| Some((u, world.get::<Inventory>(u)?.clone()))) {
            Some((user, inventory)) => {
                crate::storage::put_in_hands(world, user, &inventory, gun);
                crate::tools::tell_mob(world, user, Span::Warning, "В кобуре уже есть оружие!");
            }
            None => {
                if let Some(at) = crate::explosions::turf_of(world, holster) {
                    crate::storage::take_out(world, gun, at);
                }
            }
        }
    });
}

/// `holster/Exited`: a gun drawn clicks out.
pub fn gun_exited(
    discard: On<Discard<StoredIn>>,
    stored: Query<&StoredIn>,
    items: Query<&DmItem>,
    mut commands: Commands,
) {
    let gun = discard.entity;
    let Ok(&StoredIn(holster)) = stored.get(gun) else {
        return;
    };
    // Every insertion in the world passes here: only a gun in a holster goes on.
    let under = |e: Entity, root: &str| items.get(e).is_ok_and(|i| is_under(&i.path, root));
    if !under(holster, HOLSTER_ROOT) || !under(gun, GUN_ROOT) {
        return;
    }
    commands.queue(move |world: &mut World| {
        if world.get_entity(holster).is_err()
            || world.get::<StoredIn>(gun).map(|s| s.0) == Some(holster)
            || !path_under(world, holster, HOLSTER_ROOT)
            || !path_under(world, gun, GUN_ROOT)
        {
            return;
        }
        click(world, holster, HOLSTER_OUT);
    });
}

/// `get_held_item_of_type`: the active hand's item of `root`, else the other hand's.
fn held_of_type(world: &World, inventory: &Inventory, root: &str) -> Option<Entity> {
    [inventory.active, 1 - inventory.active]
        .into_iter()
        .filter_map(|h| inventory.hands[h])
        .find(|&e| path_under(world, e, root))
}

fn guns_in(world: &World, storage: Entity, root: &str) -> Vec<Entity> {
    world.get::<Stored>(storage).map_or_else(Vec::new, |s| {
        s.items()
            .iter()
            .copied()
            .filter(|&e| path_under(world, e, root))
            .collect()
    })
}

/// BandaStation `quick_accessory_draw` with a holster pinned to the jumpsuit (the key's other
/// accessories are the caller's). True when `accessory` is a holster.
pub fn quick_draw(world: &mut World, client: Entity, mob: Entity, accessory: Entity) -> bool {
    if !path_under(world, accessory, HOLSTER_ROOT) {
        return false;
    }
    let Some(inventory) = world.get::<Inventory>(mob).cloned() else {
        return true;
    };
    let say = |world: &mut World, span: Span, text: String| {
        crate::tools::tell(world, client, span, text);
    };
    let name = |world: &World, e: Entity| crate::security::name_of(world, e);
    let draw = |world: &mut World, gun: Entity| {
        crate::storage::put_in_hands(world, mob, &inventory, gun);
        let text = format!("Вы быстро достаёте {}.", name(world, gun));
        crate::tools::tell(world, client, Span::Notice, text);
    };
    let holster = |world: &mut World, gun: Entity| {
        if !crate::storage::insert_from_hand(world, gun, accessory) {
            let text = format!(
                "{} не помещается в кобуру!",
                ss13_shared::capitalize(&name(world, gun))
            );
            crate::tools::tell(world, client, Span::Warning, text);
        }
    };
    if path_under(world, accessory, TACTICOOL_ROOT) {
        let guns = guns_in(world, accessory, GUN_ROOT);
        if let Some(held) = held_of_type(world, &inventory, GUN_ROOT) {
            if guns.len() >= 2 {
                say(world, Span::Warning, "Тактическая кобура заполнена!".into());
            } else {
                holster(world, held);
            }
            return true;
        }
        match guns.first() {
            Some(&gun) => draw(world, gun),
            None => say(world, Span::Warning, "В кобуре нет оружия!".into()),
        }
        return true;
    }
    // `can_access_holster`.
    let covering = !UNCOVERED.iter().any(|r| path_under(world, accessory, r));
    let covered = inventory
        .suit
        .and_then(|s| world.get::<ss13_mapload::DmClothing>(s))
        .is_some_and(|c| c.flags_inv & super::cover::HIDEJUMPSUIT != 0);
    if covering && covered {
        say(
            world,
            Span::Warning,
            "Кобура скрыта под плотной одеждой!".into(),
        );
        return true;
    }
    // `toggle_holster` with the holster's gun type.
    let (root, empty) = if path_under(world, accessory, ENERGY_ROOT) {
        (ENERGY_GUN_ROOT, "Кобура пуста!")
    } else {
        (GUN_ROOT, "В кобуре нет оружия!")
    };
    if let Some(held) = held_of_type(world, &inventory, root) {
        holster(world, held);
    } else if let Some(&gun) = guns_in(world, accessory, root).first() {
        draw(world, gun);
    } else {
        say(world, Span::Warning, empty.into());
    }
    true
}

/// The storage accessory pinned to `uniform` (tg: the jumpsuit's cloned `atom_storage`).
pub fn storage_accessory(world: &World, uniform: Entity) -> Option<Entity> {
    attached(world, uniform)
        .into_iter()
        .find(|&a| world.get::<Storage>(a).is_some())
}

/// tg `TRAIT_GUNFLIP`: a belt holster worn on the belt or the suit storage, a wand bandolier on
/// the suit storage, or BandaStation's holster accessory pinned to the worn jumpsuit.
pub fn gunflip(world: &World, mob: Entity) -> bool {
    use ss13_shared::protocol::InventorySlot;
    let Some(inv) = world.get::<crate::inventory::Inventory>(mob) else {
        return false;
    };
    let path = |slot| {
        inv.slot(slot)
            .and_then(|e| world.get::<DmItem>(e))
            .map(|i| i.path.as_str())
    };
    let holster =
        |p: Option<&str>| p.is_some_and(|p| is_under(p, "/obj/item/storage/belt/holster"));
    holster(path(InventorySlot::Belt))
        || holster(path(InventorySlot::SuitStorage))
        || path(InventorySlot::SuitStorage)
            .is_some_and(|p| is_under(p, "/obj/item/storage/belt/wand_bandolier"))
        || inv.slot(InventorySlot::Uniform).is_some_and(|u| {
            attached(world, u).into_iter().any(|a| {
                world
                    .get::<DmItem>(a)
                    .is_some_and(|i| is_under(&i.path, HOLSTER_ROOT))
            })
        })
}

/// The jumpsuit a pinned accessory is on.
pub fn jumpsuit_of(world: &World, accessory: Entity) -> Option<Entity> {
    world.get::<AccessoryOf>(accessory).map(|a| a.0)
}

/// The jumpsuit's `w_class` before accessories weighed on it.
#[derive(Component, Clone, Copy, Debug)]
pub struct BaseWeight(pub u8);

/// BandaStation `update_accessory_weight`: the heaviest accessory of `WEIGHT_CLASS_NORMAL` or
/// more sets the jumpsuit's weight, back to its own without one.
pub fn update_weight(world: &mut World, uniform: Entity) {
    let weight = |world: &World, e: Entity| world.get::<DmWeight>(e).map(|w| w.w_class);
    let Some(current) = weight(world, uniform) else {
        return;
    };
    let base = match world.get::<BaseWeight>(uniform) {
        Some(b) => b.0,
        None => {
            world.entity_mut(uniform).insert(BaseWeight(current));
            current
        }
    };
    let heaviest = attached(world, uniform)
        .into_iter()
        .filter_map(|a| weight(world, a))
        .filter(|&w| w >= NORMAL)
        .max()
        .unwrap_or(0);
    let wanted = base.max(heaviest);
    if wanted != current
        && let Some(mut w) = world.get_mut::<DmWeight>(uniform)
    {
        w.w_class = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(world: &mut World, path: &str, w_class: u8) -> Entity {
        world
            .spawn((
                DmItem {
                    path: path.into(),
                    ..default()
                },
                DmWeight { w_class },
            ))
            .id()
    }

    #[test]
    fn the_most_specific_holster_wins() {
        assert_eq!(
            spec("/obj/item/clothing/accessory/holster/energy/disabler")
                .unwrap()
                .storage
                .max_slots,
            2
        );
        assert_eq!(
            spec("/obj/item/clothing/accessory/holster/tacticool/cowboy")
                .unwrap()
                .storage
                .max_specific_storage,
            BULKY
        );
        assert_eq!(
            spec("/obj/item/clothing/accessory/holster").unwrap().root,
            HOLSTER_ROOT
        );
        assert!(spec("/obj/item/clothing/accessory/medal").is_none());
        assert_eq!(
            initialize_contents("/obj/item/clothing/accessory/pocketprotector/full").len(),
            3
        );
    }

    #[test]
    fn holsters_hold_guns_only() {
        let mut world = World::new();
        let holster = item(&mut world, HOLSTER_ROOT, BULKY);
        let pistol = item(
            &mut world,
            "/obj/item/gun/ballistic/automatic/pistol/m1911",
            2,
        );
        let wrench = item(&mut world, "/obj/item/wrench", 2);
        assert!(!refuses(&world, holster, pistol));
        assert!(refuses(&world, holster, wrench));
        let detective = item(
            &mut world,
            "/obj/item/clothing/accessory/holster/detective/full",
            BULKY,
        );
        let revolver = item(
            &mut world,
            "/obj/item/gun/ballistic/revolver/c38/detective",
            2,
        );
        let loader = item(&mut world, "/obj/item/ammo_box/speedloader/c38", 1);
        assert!(!refuses(&world, detective, revolver));
        assert!(!refuses(&world, detective, loader));
    }

    #[test]
    fn a_detective_holster_hands_a_second_gun_back() {
        let mut app = App::new();
        app.add_observer(gun_entered)
            .add_observer(gun_exited)
            .add_message::<crate::sound::PlaySound>();
        let world = app.world_mut();
        let mob = world.spawn(Inventory::default()).id();
        let detective = item(
            world,
            "/obj/item/clothing/accessory/holster/detective",
            BULKY,
        );
        world.entity_mut(detective).insert(CarriedBy(mob));
        let revolver = item(world, "/obj/item/gun/ballistic/revolver/c38/detective", 2);
        let pistol = item(world, "/obj/item/gun/ballistic/automatic/pistol", 2);
        world.entity_mut(revolver).insert(StoredIn(detective));
        world.flush();
        assert_eq!(
            world.get::<StoredIn>(revolver).map(|s| s.0),
            Some(detective)
        );
        world.entity_mut(pistol).insert(StoredIn(detective));
        world.flush();
        assert!(world.get::<StoredIn>(pistol).is_none());
        assert!(
            world
                .get::<Inventory>(mob)
                .unwrap()
                .hands
                .contains(&Some(pistol))
        );
    }

    #[test]
    fn a_heavy_accessory_weighs_on_the_jumpsuit() {
        let mut world = World::new();
        let uniform = item(
            &mut world,
            "/obj/item/clothing/under/rank/security/officer",
            3,
        );
        let holster = item(&mut world, HOLSTER_ROOT, BULKY);
        world.entity_mut(holster).insert(AccessoryOf(uniform));
        update_weight(&mut world, uniform);
        assert_eq!(world.get::<DmWeight>(uniform).unwrap().w_class, BULKY);
        world.entity_mut(holster).remove::<AccessoryOf>();
        update_weight(&mut world, uniform);
        assert_eq!(world.get::<DmWeight>(uniform).unwrap().w_class, 3);
    }

    #[test]
    fn a_pinned_holster_opens_from_its_jumpsuit() {
        let mut world = World::new();
        let uniform = item(
            &mut world,
            "/obj/item/clothing/under/rank/security/officer",
            3,
        );
        let holster = item(&mut world, HOLSTER_ROOT, BULKY);
        world
            .entity_mut(holster)
            .insert((spec(HOLSTER_ROOT).unwrap().storage, AccessoryOf(uniform)));
        let mob = world.spawn_empty().id();
        world
            .entity_mut(uniform)
            .insert(crate::inventory::CarriedBy(mob));
        assert_eq!(crate::storage::storage_of(&world, uniform), Some(holster));
        assert_eq!(crate::storage::storage_of(&world, holster), Some(holster));
        assert!(crate::storage::reachable(&world, mob, holster));
        let pistol = item(&mut world, "/obj/item/gun/ballistic/automatic/pistol", 2);
        assert!(crate::storage::can_insert(&world, holster, pistol).is_ok());
        world
            .entity_mut(pistol)
            .insert(crate::storage::StoredIn(holster));
        let other = item(&mut world, "/obj/item/gun/ballistic/revolver", 2);
        assert_eq!(
            crate::storage::can_insert(&world, holster, other),
            Err(crate::storage::Refusal::Full)
        );
    }
}
