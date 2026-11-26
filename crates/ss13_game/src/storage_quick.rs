//! Quick storage actions (server), after tg `/datum/storage` (`code/datums/storage/storage.dm`):
//!
//! - `mass_empty`: a storage with `allow_quick_empty` (bags, some belts) used in hand empties
//!   onto the user's tile (`remove_all`, each item shifted by -8..8 pixels).
//! - `on_preattack`: a held storage with `allow_quick_gather` clicked on an item that is not a
//!   storage gathers by its [`CollectionMode`]: that item (`COLLECT_ONE`, `attempt_insert` with
//!   its refusal balloon), every item on its tile (`COLLECT_EVERYTHING`, the default) or every
//!   item of its type there (`COLLECT_SAME`) — `collect_on_turf` / `handle_mass_pickup`: silent
//!   insertions, a refused type tried once, a full storage stops; "собрано" and the rustle when
//!   something went in, "нечего собирать!" when nothing on the tile matches.
//! - `COMSIG_ATOM_ATTACK_HAND_SECONDARY`: a right click on a storage within reach with an empty
//!   hand opens it (a `quickdraw` one draws, `crate::storage::open_view`).
//! - `storage_gather_mode`: the "Switch gathering mode" button of each such storage the mob
//!   holds or wears cycles the mode (`toggle_collection_mode`).
//!
//! Cost: a gather walks one tile; the buttons are rebuilt only when an inventory changes.
// A tile is gathered at once: tg's `do_after` loop ends on its first check unless a tick
// overruns, so its progress bar lives a single tick.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmItem, DmStorage, IconIndex};
use ss13_shared::{Appearance, TilePos};
use ss13_tgui::server::{UiActed, UiSystems};

use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::inventory::{CarriedBy, Inventory};
use crate::server::PlayerMob;
use crate::storage::{Storage, Stored, StoredIn, attempt_insert};

/// `collection_mode` of a storage that gathers; absent = `COLLECT_EVERYTHING`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CollectionMode {
    /// `COLLECT_ONE`.
    One,
    /// `COLLECT_EVERYTHING`.
    #[default]
    Everything,
    /// `COLLECT_SAME`.
    Same,
}

impl CollectionMode {
    /// `collection_mode = (collection_mode + 1) % 3`.
    pub fn next(self) -> Self {
        match self {
            Self::One => Self::Everything,
            Self::Everything => Self::Same,
            Self::Same => Self::One,
        }
    }

    fn alert(self) -> &'static str {
        match self {
            Self::Same => "теперь будет собирать только один тип",
            Self::Everything => "теперь будет собирать всё",
            Self::One => "теперь будет собирать по одному.",
        }
    }
}

/// Prefix of the gathering buttons' ids; the rest is the storage's entity bits.
const BUTTON: &str = "storage_gather:";
/// Prefix of the duffel bag zipper buttons' ids (`/datum/action/item_action/zipper`).
const ZIP_BUTTON: &str = "storage_zip:";
/// `/datum/action/item_action/storage_gather_mode`.
const BUTTON_NAME: &str = "Switch gathering mode";
const ACTIONS_ITEMS: &str = "icons/mob/actions/actions_items.dmi";
const BACKGROUNDS: &str = "icons/mob/actions/backgrounds.dmi";

pub struct StorageQuickPlugin;

impl Plugin for StorageQuickPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        app.add_click_handler(ClickPhase::AttackSelf, 2973, |w, c| {
            crate::duffelbag::attack_self(w, c.client, c.mob, c.target)
        })
        .add_click_handler(ClickPhase::AttackSelf, 2983, |w, c| {
            mass_empty(w, c.mob, c.target)
        })
        .add_click_handler(ClickPhase::EmptyHand, 3623, |w, c| {
            c.modifiers.right && open_secondary(w, c.client, c.mob, c.target)
        })
        .add_click_handler(ClickPhase::HeldOnTarget, 4713, |w, c| {
            c.held.is_some_and(|held| gather(w, c.mob, held, c.target))
        })
        .add_systems(
            Update,
            refresh_buttons.after(crate::inventory::inventory_intents),
        )
        .add_systems(
            Update,
            trigger_buttons
                .in_set(UiSystems::Handle)
                .run_if(resource_exists::<Messages<UiActed<ActionButtonsUi>>>),
        );
    }
}

fn flags(world: &World, storage: Entity) -> Option<&DmStorage> {
    world
        .get::<DmStorage>(storage)
        .filter(|_| world.get::<Storage>(storage).is_some())
}

/// `COMSIG_ATOM_ATTACK_HAND_SECONDARY` of a `/datum/storage`: `open_storage` (a quickdraw
/// storage draws). True when `target` is a storage.
pub fn open_secondary(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    if world.get::<Storage>(target).is_none() {
        return false;
    }
    crate::storage::open_view(world, client, mob, target);
    true
}

/// `mass_empty` on `attack_self`. True when `item` is a storage that empties so.
pub fn mass_empty(world: &mut World, mob: Entity, item: Entity) -> bool {
    if !flags(world, item).is_some_and(|d| d.allow_quick_empty)
        || crate::lockbox::is_locked(world, item)
    {
        return false;
    }
    let Some(at) = crate::explosions::turf_of(world, mob) else {
        return false;
    };
    crate::storage::remove_all(world, item, at);
    true
}

/// `on_preattack` of `storage` (held by `mob`) on `thing`. True when it took the click.
pub fn gather(world: &mut World, mob: Entity, storage: Entity, thing: Entity) -> bool {
    if thing == storage
        || !flags(world, storage).is_some_and(|d| d.allow_quick_gather)
        || world.get::<DmItem>(thing).is_none()
        || world.get::<Storage>(thing).is_some()
    {
        return false;
    }
    let mode = world
        .get::<CollectionMode>(storage)
        .copied()
        .unwrap_or_default();
    if mode == CollectionMode::One {
        attempt_insert(world, thing, storage, Some(mob), true);
        return true;
    }
    // `if(!isturf(thing.loc))`: the click is taken, nothing gathered.
    let pos = world.get::<TilePos>(thing).copied().filter(|_| {
        world.get::<CarriedBy>(thing).is_none() && world.get::<StoredIn>(thing).is_none()
    });
    if let Some(pos) = pos {
        let same = (mode == CollectionMode::Same)
            .then(|| world.get::<DmItem>(thing).map(|i| i.path.clone()))
            .flatten();
        collect_on_turf(world, mob, storage, pos, same.as_deref());
    }
    true
}

/// `collect_on_turf` + `handle_mass_pickup`: the items on `pos` (of type `same` and its
/// subtypes, if given) into `storage`.
pub fn collect_on_turf(
    world: &mut World,
    mob: Entity,
    storage: Entity,
    pos: TilePos,
    same: Option<&str>,
) -> usize {
    let items: Vec<(Entity, String)> = world
        .resource::<ss13_world::SpatialIndex>()
        .on_tile(pos)
        .iter()
        .filter_map(|&e| {
            let path = &world.get::<DmItem>(e)?.path;
            (e != storage && same.is_none_or(|root| is_under(path, root)))
                .then(|| (e, path.clone()))
        })
        .collect();
    if items.is_empty() {
        crate::balloon::balloon_alert(world, mob, storage, "нечего собирать!");
        return 0;
    }
    let max_slots = world.get::<Storage>(storage).map_or(0, |s| s.max_slots);
    let mut rejections: Vec<String> = Vec::new();
    let mut success = 0;
    for (item, path) in items {
        if rejections.contains(&path) {
            continue;
        }
        if !attempt_insert(world, item, storage, Some(mob), false) {
            let held = world.get::<Stored>(storage).map_or(0, |s| s.items().len());
            if held as u32 >= max_slots {
                break;
            }
            rejections.push(path);
            continue;
        }
        success += 1;
    }
    if success > 0 {
        let sound = world
            .get::<DmStorage>(storage)
            .filter(|d| d.do_rustle && !d.rustle_sound.is_empty())
            .map(|d| d.rustle_sound.clone());
        if let Some(sound) = sound
            && let Some(at) = crate::explosions::turf_of(world, storage)
        {
            crate::sound::playsound(
                world,
                crate::sound::PlaySound::new(at, sound, 50.0, true).extrarange(-5.0),
            );
        }
        crate::balloon::balloon_alert(world, mob, storage, "собрано");
    }
    success
}

/// `toggle_collection_mode`.
pub fn toggle_collection_mode(world: &mut World, mob: Entity, storage: Entity) {
    let mode = world
        .get::<CollectionMode>(storage)
        .copied()
        .unwrap_or_default()
        .next();
    world.entity_mut(storage).insert(mode);
    crate::balloon::balloon_alert(world, mob, storage, mode.alert());
}

fn is_ours(id: &str) -> bool {
    id.starts_with(BUTTON) || id.starts_with(ZIP_BUTTON)
}

/// The gathering and zipper buttons (`update_actions`, `actions_types`) after the mob's other
/// buttons, when its inventory changed or a bag it carries was (un)zipped.
fn refresh_buttons(world: &mut World) {
    let mut q = world.query_filtered::<Entity, (Changed<Inventory>, With<PlayerMob>)>();
    let mut mobs: Vec<Entity> = q.iter(world).collect();
    let mut zips = world.query_filtered::<&CarriedBy, Changed<crate::duffelbag::Zipped>>();
    mobs.extend(zips.iter(world).map(|c| c.0));
    mobs.sort();
    mobs.dedup();
    for mob in mobs {
        if world.get::<PlayerMob>(mob).is_none() {
            continue;
        }
        let Some(inventory) = world.get::<Inventory>(mob).cloned() else {
            continue;
        };
        let icons = world.get_resource::<IconIndex>();
        let carried: Vec<Entity> = inventory
            .hands
            .iter()
            .flatten()
            .copied()
            .chain(inventory.equipped())
            .collect();
        let gathering = carried
            .iter()
            .filter(|&&item| flags(world, item).is_some_and(|d| d.allow_quick_gather))
            .map(|&item| (format!("{BUTTON}{}", item.to_bits()), BUTTON_NAME, item));
        // `zipper/on_zip_change`: "Unzip" while zipped, "Zip" while open.
        let zippers = carried.iter().filter_map(|&item| {
            let zipped = world.get::<crate::duffelbag::Zipped>(item)?.0;
            let name = if zipped { "Unzip" } else { "Zip" };
            Some((format!("{ZIP_BUTTON}{}", item.to_bits()), name, item))
        });
        let ours: Vec<(ActionButton, f64)> = gathering
            .chain(zippers)
            .map(|(id, name, item)| {
                let gather = id.starts_with(BUTTON);
                (
                    ActionButton {
                        id,
                        name: name.to_owned(),
                        icon: world.get::<Appearance>(item).map(|a| a.icon_state),
                        background: icons.and_then(|i| {
                            if gather {
                                i.get(ACTIONS_ITEMS, "storage_gather_switch")
                            } else {
                                i.get(BACKGROUNDS, "bg_default")
                            }
                        }),
                        border: icons
                            .filter(|_| gather)
                            .and_then(|i| i.get(BACKGROUNDS, "bg_tech_border")),
                        available: true,
                        cooldown: 0.0,
                        active: false,
                        maptext: None,
                    },
                    0.0,
                )
            })
            .collect();
        let current = world.get::<ActionButtons>(mob);
        let had = current.is_some_and(|b| b.0.iter().any(|(b, _)| is_ours(&b.id)));
        if ours.is_empty() && !had {
            continue;
        }
        let mut buttons: Vec<(ActionButton, f64)> = current
            .map(|b| {
                b.0.iter()
                    .filter(|(b, _)| !is_ours(&b.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        buttons.extend(ours);
        set_buttons(world, mob, buttons);
    }
}

/// A click on a gathering button, checked at the moment of effect: the client's conscious mob
/// still holds or wears that storage (`AB_CHECK_CONSCIOUS`).
fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity, String)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .filter(|a| is_ours(&a.act))
        .map(|a| (a.client, a.actor, a.source, a.act.clone()))
        .collect();
    for (client, actor, source, id) in pending {
        if actor != source
            || world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client)
            || world.get::<crate::health::Stat>(actor) != Some(&crate::health::Stat::Conscious)
            || crate::status_effects::incapacitation(world, actor).incapacitated
        {
            continue;
        }
        let (zipper, bits) = match id.strip_prefix(ZIP_BUTTON) {
            Some(bits) => (true, bits),
            None => (false, id.strip_prefix(BUTTON).unwrap_or_default()),
        };
        let Some(storage) = bits.parse::<u64>().ok().and_then(Entity::try_from_bits) else {
            continue;
        };
        let held = world
            .get::<Inventory>(actor)
            .is_some_and(|i| i.holds(storage));
        if !held {
            continue;
        }
        if zipper {
            // `ui_action_click` -> `attack_self`.
            crate::duffelbag::attack_self(world, client, actor, storage);
        } else if flags(world, storage).is_some_and(|d| d.allow_quick_gather) {
            toggle_collection_mode(world, actor, storage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_mode_cycles_like_tg() {
        let mode = CollectionMode::default();
        assert_eq!(mode, CollectionMode::Everything);
        assert_eq!(mode.next(), CollectionMode::Same);
        assert_eq!(mode.next().next(), CollectionMode::One);
        assert_eq!(mode.next().next().next(), CollectionMode::Everything);
    }

    #[test]
    fn a_bag_gathers_its_tile_and_empties_in_hand() {
        use ss13_mapload::{DmHoldable, DmWeight};
        let mut app = App::new();
        app.add_plugins(ss13_world::SpatialIndexPlugin)
            .add_message::<crate::sound::PlaySound>();
        app.world_mut()
            .resource_mut::<ss13_world::SpatialIndex>()
            .create_level(1, 8, 8)
            .unwrap();
        let world = app.world_mut();
        let at = TilePos::new(2, 2, 1);
        let bag = |world: &mut World, slots: u32| {
            world
                .spawn((
                    DmItem {
                        path: "/obj/item/storage/bag/plants".into(),
                        ..default()
                    },
                    DmWeight { w_class: 3 },
                    Storage {
                        max_slots: slots,
                        max_specific_storage: 3,
                        max_total_storage: 50,
                    },
                    DmStorage {
                        allow_quick_gather: true,
                        allow_quick_empty: true,
                        do_rustle: false,
                        ..default()
                    },
                    DmHoldable {
                        can_hold: vec!["/obj/item/seeds".into()],
                        ..default()
                    },
                ))
                .id()
        };
        let item = |world: &mut World, path: &str| {
            world
                .spawn((
                    DmItem {
                        path: path.into(),
                        ..default()
                    },
                    DmWeight { w_class: 1 },
                    at,
                ))
                .id()
        };
        let mob = world.spawn(at).id();
        let small = bag(world, 2);
        let irons = [(); 2].map(|_| item(world, "/obj/item/seeds/tomato"));
        let gold = item(world, "/obj/item/seeds/wheat");
        let pen = item(world, "/obj/item/pen");
        // `COLLECT_EVERYTHING`: what fits until the bag is full; the pen is refused.
        assert_eq!(collect_on_turf(world, mob, small, at, None), 2);
        assert_eq!(world.get::<Stored>(small).unwrap().items().len(), 2);
        assert!(world.get::<StoredIn>(pen).is_none());
        // `COLLECT_SAME`: only the clicked item's type.
        let big = bag(world, 10);
        let left: Vec<Entity> = irons
            .into_iter()
            .chain([gold])
            .filter(|&e| world.get::<StoredIn>(e).is_none())
            .collect();
        let path = world.get::<DmItem>(left[0]).unwrap().path.clone();
        world.entity_mut(big).insert(CollectionMode::Same);
        assert!(gather(world, mob, big, left[0]));
        assert_eq!(world.get::<StoredIn>(left[0]).map(|s| s.0), Some(big));
        assert!(
            world
                .get::<Stored>(big)
                .unwrap()
                .items()
                .iter()
                .all(|&e| world.get::<DmItem>(e).unwrap().path == path)
        );
        // A storage is never gathered; nothing matching says so and takes nothing.
        assert!(!gather(world, mob, big, small));
        assert_eq!(
            collect_on_turf(world, mob, big, at, Some("/obj/item/toy")),
            0
        );
        // `mass_empty`: everything onto the user's tile.
        assert!(mass_empty(world, mob, small));
        assert!(
            world
                .get::<Stored>(small)
                .is_none_or(|s| s.items().is_empty())
        );
        assert_eq!(
            world
                .resource::<ss13_world::SpatialIndex>()
                .on_tile(at)
                .iter()
                .filter(|&&e| world
                    .get::<DmItem>(e)
                    .is_some_and(|i| i.path.contains("seeds")))
                .count(),
            3 - world.get::<Stored>(big).map_or(0, |s| s.items().len())
        );
    }
}
