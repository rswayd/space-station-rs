//! Bag of holding nesting (server), after tg `/datum/storage/bag_of_holding`
//! (`code/datums/storage/subtypes/others/bag_of_holding.dm`).
//!
//! A bag of holding, or anything holding one at any depth, put into a bag of holding does not
//! go in: its user is asked to confirm (`confirm_recursive_insertion`); on "Proceed", if it
//! still fits, the bag is still in reach and the area allows it (`NO_BOH`), the user is gibbed
//! where the bag is a tear in reality opens (`create_rift`, `crate::power::singularity`), and
//! both bags are gone with what they held.
// shortcut: the MOD bluespace storage module (`/obj/item/mod/module/storage/bluespace`) is not
// counted as a bag of holding (the modsuit's storage is the modsuit group's); no admin log or
// achievement.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_shared::chat::{ChatChannel, Span};
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::UiSystems;

use crate::storage::Stored;

/// `/obj/item/storage/backpack/holding`, the items whose `storage_type` is
/// `/datum/storage/bag_of_holding`.
pub const BAG_OF_HOLDING: &str = "/obj/item/storage/backpack/holding";
/// `NO_BOH` (`code/__DEFINES/_flags.dm`): areas where a rift cannot open.
pub const NO_BOH: u32 = 1 << 12;
const RIFT_TEXT: &str = "The Bluespace interfaces of the two devices catastrophically malfunction!";
/// `start_disaster`.
const TEAR_SOUND: &str = "sound/effects/clockcult_gateway_disrupted.ogg";

/// The confirmation of putting `item` into `bag`.
#[derive(Component, Clone, Copy, Debug)]
struct RiftPrompt {
    item: Entity,
    bag: Entity,
}

pub struct BagOfHoldingPlugin;

impl Plugin for BagOfHoldingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            rift_answers
                .in_set(UiSystems::Handle)
                .after(PromptSystems::Answer)
                .run_if(resource_exists::<Messages<PromptAnswered>>),
        );
    }
}

pub fn is_bag_of_holding(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, BAG_OF_HOLDING))
}

/// `get_all_contents()` of `item` (itself included) holds a bag of holding other than `bag`.
pub fn holds_bag_of_holding(world: &World, item: Entity, bag: Entity) -> bool {
    let mut stack = vec![item];
    while let Some(e) = stack.pop() {
        if e != bag && is_bag_of_holding(world, e) {
            return true;
        }
        if let Some(stored) = world.get::<Stored>(e) {
            stack.extend(stored.items().iter().copied());
        }
    }
    false
}

/// `/datum/storage/bag_of_holding/attempt_insert` before the insertion: true when `item` is
/// held back from `bag` and `user` is asked instead (the insertion fails).
pub fn intercept(world: &mut World, item: Entity, bag: Entity, user: Entity) -> bool {
    if !is_bag_of_holding(world, bag)
        || !holds_bag_of_holding(world, item, bag)
        || crate::storage::can_insert(world, bag, item).is_err()
    {
        return false;
    }
    let Some(client) = world
        .get::<crate::server::PlayerMob>(user)
        .map(|p| p.client)
    else {
        return true;
    };
    let name = crate::security::name_of(world, item);
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            user,
            format!("Put in {name}?"),
            "Doing this will have extremely dire consequences for the station and its crew. Be \
             sure you know what you're doing.",
            PromptKind::Alert {
                buttons: vec!["Proceed".to_owned(), "Abort".to_owned()],
                autofocus: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(RiftPrompt { item, bag });
    true
}

fn rift_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, user, answer) in answers {
        let Some(asked) = world.get::<RiftPrompt>(prompt).copied() else {
            continue;
        };
        if answer == Some(PromptAnswer::Button(0)) && confirmed(world, asked, user) {
            create_rift(world, asked.item, asked.bag, user);
        }
    }
}

/// The rest of `confirm_recursive_insertion`: both still exist, the user can act on the bag,
/// it still fits and the area allows a rift.
fn confirmed(world: &World, asked: RiftPrompt, user: Entity) -> bool {
    if [asked.item, asked.bag, user]
        .iter()
        .any(|&e| world.get_entity(e).is_err())
    {
        return false;
    }
    let traits = crate::status_effects::incapacitation(world, user);
    if world.get::<crate::health::Stat>(user) != Some(&crate::health::Stat::Conscious)
        || traits.incapacitated
        || traits.hands_blocked
        || !crate::storage::reachable(world, user, asked.bag)
        || crate::storage::can_insert(world, asked.bag, asked.item).is_err()
    {
        return false;
    }
    let Some(at) = crate::explosions::turf_of(world, user) else {
        return false;
    };
    crate::teleport::area_flags(world, at).1 & NO_BOH == 0
}

/// `create_rift`: the user is gibbed, a tear opens where the bag is, both bags are gone.
pub fn create_rift(world: &mut World, inserted: Entity, bag: Entity, user: Entity) {
    let Some(rift_loc) = crate::explosions::turf_of(world, bag) else {
        return;
    };
    let lines = crate::pull::visible_message(
        world,
        rift_loc,
        ChatChannel::Info,
        (Span::BoldWarning, RIFT_TEXT.to_owned()),
        &[(user, Span::Danger, RIFT_TEXT.to_owned())],
    );
    for line in lines {
        world.write_message(line);
    }
    crate::health::gib(world, user);
    crate::power::singularity::spawn_singularity(
        world,
        crate::power::singularity::REALITY_TEAR,
        rift_loc,
    );
    // `start_disaster`: tg passes 200 as `vary`, meaning the volume.
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(rift_loc, TEAR_SOUND, 200.0, true)
            .extrarange(3.0)
            .falloff_exponent(1.0)
            .frequency(0.33)
            .pressure_affected(false)
            .ignore_walls(true)
            .falloff_distance(7.0),
    );
    // `qdel(inserted)`, `qdel(parent)`: their contents go with them.
    for e in [inserted, bag] {
        if let Ok(entity) = world.get_entity_mut(e) {
            entity.despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Storage, StoredIn, can_insert, put_inside};
    use ss13_mapload::{DmStorage, DmWeight};

    fn storage(world: &mut World, path: &str, big_nesting: bool) -> Entity {
        world
            .spawn((
                DmItem {
                    path: path.into(),
                    ..default()
                },
                DmWeight { w_class: 4 },
                Storage {
                    max_slots: 30,
                    max_specific_storage: 6,
                    max_total_storage: 35,
                },
                DmStorage {
                    allow_big_nesting: big_nesting,
                    ..default()
                },
            ))
            .id()
    }

    #[test]
    fn a_bag_of_holding_into_another_is_held_back_and_asked() {
        let mut world = World::new();
        world.init_resource::<Messages<ss13_tgui::server::OpenUi>>();
        let outer = storage(&mut world, BAG_OF_HOLDING, true);
        let inner = storage(&mut world, BAG_OF_HOLDING, true);
        let backpack = storage(&mut world, "/obj/item/storage/backpack", false);
        let other_pack = storage(&mut world, "/obj/item/storage/backpack", false);
        let client = world.spawn_empty().id();
        let user = world.spawn(crate::server::PlayerMob { client }).id();
        // `allow_big_nesting`: a bulky storage fits into a bag of holding, not a backpack.
        assert_eq!(can_insert(&world, outer, backpack), Ok(()));
        assert_eq!(
            can_insert(&world, backpack, other_pack),
            Err(crate::storage::Refusal::Nesting)
        );
        // A plain backpack goes in normally.
        assert!(!intercept(&mut world, backpack, outer, user));
        // A bag of holding, or a backpack holding one, is held back with a question.
        assert!(intercept(&mut world, inner, outer, user));
        put_inside(&mut world, inner, other_pack);
        assert!(holds_bag_of_holding(&world, other_pack, outer));
        assert!(intercept(&mut world, other_pack, outer, user));
        assert!(world.get::<StoredIn>(other_pack).is_none());
        let mut prompts = world.query::<&RiftPrompt>();
        let asked: Vec<(Entity, Entity)> = prompts.iter(&world).map(|p| (p.item, p.bag)).collect();
        assert_eq!(asked.len(), 2);
        assert!(asked.contains(&(other_pack, outer)));
        // Into anything else nothing is asked.
        assert!(!intercept(&mut world, inner, backpack, user));
    }
}
