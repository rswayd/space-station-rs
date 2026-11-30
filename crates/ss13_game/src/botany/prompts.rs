//! Tray clicks that ask first: emptying the nutrients with an empty right hand (tg
//! `attack_hand_secondary`, `empty_tray`) and locking a plant's mutation with a fully charged
//! floral somatoray (the floragun branch of `item_interaction`).

use std::collections::BTreeMap;

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::UiSystems;

use super::tray::Tray;
use super::{Botany, TraySnail, refresh_tray, snail_left};
use crate::chem::{Reagents, name_of};
use crate::health::Stat;
use crate::tools::tell;

pub const FLORAGUN_ROOT: &str = "/obj/item/gun/energy/floragun";
/// `FLORA_GUN_MIN_ENDURANCE`.
pub const FLORA_GUN_MIN_ENDURANCE: f32 = 20.0;

/// The question a prompt entity asks for a tray.
#[derive(Component, Clone, Debug)]
enum TrayPrompt {
    /// "Empty Tray Nutrients?"
    Empty { tray: Entity },
    /// "Plant Mutation Locks": the offered plant names and their seed types.
    Lock {
        tray: Entity,
        gun: Entity,
        choices: Vec<(String, String)>,
    },
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        answers
            .in_set(UiSystems::Handle)
            .after(PromptSystems::Answer)
            .run_if(resource_exists::<Messages<PromptAnswered>>),
    );
}

fn client_of(world: &World, mob: Entity) -> Option<Entity> {
    world.get::<crate::server::PlayerMob>(mob).map(|p| p.client)
}

/// `attack_hand_secondary`: an unanchored tray swallows the click, an anchored one asks.
pub fn ask_empty(world: &mut World, client: Entity, mob: Entity, tray: Entity) {
    if world
        .get::<crate::obj_damage::Anchored>(tray)
        .is_some_and(|a| !a.0)
    {
        return;
    }
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Empty Tray Nutrients?",
            "Are you sure you wish to empty the tray's nutrient beaker?",
            PromptKind::Alert {
                buttons: vec!["Yes".to_owned(), "No".to_owned()],
                autofocus: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(TrayPrompt::Empty { tray });
}

/// `empty_tray()`: the nutrients are gone, a snail in the tray drops out.
pub fn empty_tray(world: &mut World, mob: Entity, tray: Entity) {
    if let Some(mut reagents) = world.get_mut::<Reagents>(tray) {
        reagents.0.clear();
    }
    if let (Some(holder), Some(&pos)) = (
        world.get::<TraySnail>(tray).map(|s| s.0),
        world.get::<TilePos>(tray),
    ) {
        crate::storage::take_out(world, holder, pos);
        snail_left(world, tray, holder);
    }
    if let Some(client) = client_of(world, mob) {
        let name = name_of(world, tray);
        tell(
            world,
            client,
            Span::Warning,
            format!("You empty {name}'s nutrient tank."),
        );
    }
    refresh_tray(world, tray);
}

/// The floragun branch of `item_interaction`: a full cell, a hardy plant with mutations, then
/// the list of what it can mutate into (`sort_list` of the plant names).
pub fn mutation_lock(world: &mut World, client: Entity, mob: Entity, gun: Entity, tray: Entity) {
    let gun_name = name_of(world, gun);
    if crate::guns::energy_cell(world, gun).is_none_or(|(charge, max, _)| charge < max) {
        tell(
            world,
            client,
            Span::Notice,
            format!("{gun_name} must be fully charged to lock in a mutation!"),
        );
        return;
    }
    let Some(seed) = world.get::<Tray>(tray).and_then(|t| t.myseed.clone()) else {
        let name = name_of(world, tray);
        tell(world, client, Span::Warning, format!("{name} is empty!"));
        return;
    };
    if seed.endurance <= FLORA_GUN_MIN_ENDURANCE {
        tell(
            world,
            client,
            Span::Warning,
            format!(
                "{} isn't hardy enough to sequence its mutation!",
                seed.plantname
            ),
        );
        return;
    }
    if seed.mutatelist.is_empty() {
        tell(
            world,
            client,
            Span::Warning,
            format!("{} has nothing else to mutate into!", seed.plantname),
        );
        return;
    }
    let plants = world.resource::<Botany>().0.clone();
    // `fresh_mut_list[plantname] = path`: a later type of the same name wins, sorted by name.
    let mut by_name = BTreeMap::new();
    for path in &seed.mutatelist {
        if let Some(def) = plants.seed_def(path) {
            by_name.insert(def.plantname.clone(), path.clone());
        }
    }
    let choices: Vec<(String, String)> = by_name.into_iter().collect();
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Plant Mutation Locks",
            "Mutation to lock",
            PromptKind::List {
                items: choices.iter().map(|(n, _)| n.clone()).collect(),
                default: None,
            },
        ),
    );
    world
        .entity_mut(prompt)
        .insert(TrayPrompt::Lock { tray, gun, choices });
}

/// `user.can_perform_action(tray)`: conscious, able and next to it.
fn can_act(world: &World, mob: Entity, tray: Entity) -> bool {
    world.get::<Stat>(mob) == Some(&Stat::Conscious)
        && !crate::status_effects::incapacitation(world, mob).incapacitated
        && crate::storage::in_reach(world, mob, tray)
}

fn answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answered: Vec<(Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, mob, answer) in answered {
        let Some(asked) = world.get::<TrayPrompt>(prompt).cloned() else {
            continue;
        };
        match asked {
            TrayPrompt::Empty { tray } => {
                if answer == Some(PromptAnswer::Button(0))
                    && world.get::<Tray>(tray).is_some()
                    && can_act(world, mob, tray)
                {
                    empty_tray(world, mob, tray);
                }
            }
            TrayPrompt::Lock { tray, gun, choices } => {
                let Some(PromptAnswer::Item(i)) = answer else {
                    continue;
                };
                let Some((name, path)) = choices.get(i).cloned() else {
                    continue;
                };
                if world.get_entity(gun).is_err() || !can_act(world, mob, tray) {
                    continue;
                }
                lock_mutation(world, mob, tray, gun, &name, &path);
            }
        }
    }
}

/// The pick: the plant mutates only into it, its endurance halves, the gun's cell is drained.
fn lock_mutation(
    world: &mut World,
    mob: Entity,
    tray: Entity,
    gun: Entity,
    name: &str,
    path: &str,
) {
    let Some(mut state) = world.get::<Tray>(tray).cloned() else {
        return;
    };
    let Some(seed) = state.myseed.as_mut() else {
        return;
    };
    seed.mutatelist = vec![path.to_owned()];
    let endurance = seed.endurance / 2.0;
    seed.set_endurance(endurance);
    let plantname = seed.plantname.clone();
    world.entity_mut(tray).insert(state);
    if let Some(mut g) = world.get_mut::<crate::guns::Gun>(gun) {
        g.charge = 0.0;
    }
    if let Some(client) = client_of(world, mob) {
        let gun_name = name_of(world, gun);
        tell(
            world,
            client,
            Span::Notice,
            format!("{plantname}'s mutation was set to {name}, depleting {gun_name}'s cell!"),
        );
    }
    refresh_tray(world, tray);
}
