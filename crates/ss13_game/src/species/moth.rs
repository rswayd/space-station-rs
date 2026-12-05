//! Cloth eating (server), after tg `/obj/item/clothing/attack` with `TRAIT_CLOTH_EATER` (moths,
//! moth stomachs), `/obj/item/food/clothing` (`modules/clothing/clothing.dm`) and
//! `/datum/reagent/consumable/nutriment/cloth_fibers` (`food_reagents.dm`).
//!
//! Out of combat mode a cloth eater's held clothing (not `INDESTRUCTIBLE`) used on a mob is that
//! clothing's snack: a hidden food made on first use, named as the clothing was, of 1-unit bites
//! of cloth fibers tasting of dust and lint (`crate::food` eats it like any food). Every bite
//! takes `MOTH_EATING_CLOTHING_DAMAGE` off the clothing's integrity (`CONSUME`). Cloth fibers in
//! the blood give `CLOTHING_NUTRITION_GAIN` nutrition per metabolization while satiety is under
//! `MAX_SATIETY`, and take all of it plus `2 × CLOTHING_NUTRITION_GAIN` back when they are gone.

use bevy::prelude::*;
use ss13_mapload::reagents::ReagentAmount;
use ss13_mapload::{DmClothing, DmFood, DmItem, Taste};
use ss13_reagents::Chemistry;
use ss13_reagents::metabolism::Metabolized;

use crate::chem::MobReagents;
use crate::combat::CombatMode;
use crate::species::{Trait, has_trait};
use crate::tools::Actor;

pub const CLOTH_FIBERS: &str = "/datum/reagent/consumable/nutriment/cloth_fibers";
/// `MOTH_EATING_CLOTHING_DAMAGE`.
const MOTH_EATING_CLOTHING_DAMAGE: f32 = 15.0;
/// `CLOTHING_NUTRITION_GAIN`, `MAX_SATIETY`.
const CLOTHING_NUTRITION_GAIN: f32 = 15.0;
const MAX_SATIETY: f32 = 600.0;
/// `DEFAULT_EDIBLE_VOLUME`: the `INFINITY` of `food_reagents` fills it.
const SNACK_VOLUME: f32 = 50.0;

/// On clothing: its `moth_snack`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MothSnack(pub Entity);

/// On a snack: the clothing it stands for (`clothing` weakref).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnackOf(pub Entity);

/// The cloth fibers' `delayed_satiety_drain` while they are in the blood.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ClothFibers(pub f32);

pub struct MothPlugin;

impl Plugin for MothPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        app.add_click_handler(ClickPhase::HeldOnTarget, 4303, |w, c| {
            c.held
                .is_some_and(|h| attack(w, c.client, c.mob, h, c.target))
        });
        app.add_observer(drop_snack);
    }
}

/// The clothing's snack, made on first use (`create_moth_snack`).
pub fn snack_of(world: &mut World, clothing: Entity) -> Entity {
    if let Some(&MothSnack(snack)) = world.get::<MothSnack>(clothing)
        && world.get_entity(snack).is_ok()
    {
        return snack;
    }
    let name = crate::chem::name_of(world, clothing);
    let food = DmFood {
        food_reagents: vec![ReagentAmount {
            path: CLOTH_FIBERS.into(),
            amount: SNACK_VOLUME,
        }],
        volume: SNACK_VOLUME,
        purity: 0.5,
        bite_consumption: 1.0,
        eat_time: 10.0,
        tastes: ["dust", "lint"]
            .map(|t| Taste {
                text: t.into(),
                weight: 1.0,
            })
            .to_vec(),
        eatverbs: ["bite", "chew", "nibble", "gnaw", "gobble", "chomp"]
            .map(String::from)
            .to_vec(),
        foodtypes: crate::food::foodtype::CLOTH,
        ..default()
    };
    // Out of the world: no position, never replicated; `crate::food` gives it its reagents.
    let snack = world.spawn((food, Name::new(name), SnackOf(clothing))).id();
    world.flush();
    world.entity_mut(clothing).insert(MothSnack(snack));
    snack
}

/// `/obj/item/clothing/attack`: a cloth eater feeds `target` the held clothing. True when the
/// click was taken.
pub fn attack(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    if world.get::<DmClothing>(held).is_none()
        || world.get::<MobReagents>(target).is_none()
        || world.get::<CombatMode>(mob).is_some_and(|c| c.0)
        || !has_trait(world, mob, Trait::ClothEater)
        || world
            .get::<DmItem>(held)
            .is_some_and(|i| i.resistance_flags & crate::obj_damage::INDESTRUCTIBLE != 0)
    {
        return false;
    }
    snack_of(world, held);
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    crate::food::try_to_eat(world, actor, target);
    true
}

/// The snack's `after_eat`: the clothing takes the bite's damage; a snack whose clothing is gone
/// goes too.
pub fn after_eat(world: &mut World, food: Entity) {
    let Some(&SnackOf(clothing)) = world.get::<SnackOf>(food) else {
        return;
    };
    if world.get_entity(clothing).is_err() {
        world.despawn(food);
        return;
    }
    crate::clothing::damage::consume_damage(world, clothing, MOTH_EATING_CLOTHING_DAMAGE);
}

/// Deleted clothing takes its snack along.
fn drop_snack(remove: On<Remove<MothSnack>>, snacks: Query<&MothSnack>, mut commands: Commands) {
    if let Ok(&MothSnack(snack)) = snacks.get(remove.entity) {
        commands.entity(snack).try_despawn();
    }
}

/// `cloth_fibers/on_mob_life` and `on_mob_delete` (`crate::chem` keeps metabolizing a mob with
/// [`ClothFibers`]).
pub fn metabolized(world: &mut World, chem: &Chemistry, mob: Entity, list: &[Metabolized]) {
    let in_blood = list.iter().any(|m| chem.def(m.id).path == CLOTH_FIBERS);
    let drain = world.get::<ClothFibers>(mob).map(|c| c.0);
    if !in_blood {
        if let Some(drain) = drain {
            world.entity_mut(mob).remove::<ClothFibers>();
            if let Some(mut hunger) = world.get_mut::<crate::hunger::Hunger>(mob) {
                hunger.adjust(-drain);
            }
        }
        return;
    }
    let mut drain = drain.unwrap_or(2.0 * CLOTHING_NUTRITION_GAIN);
    if let Some(mut hunger) = world.get_mut::<crate::hunger::Hunger>(mob)
        && hunger.satiety < MAX_SATIETY
    {
        hunger.adjust(CLOTHING_NUTRITION_GAIN);
        drain += CLOTHING_NUTRITION_GAIN;
    }
    world.entity_mut(mob).insert(ClothFibers(drain));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clothing::damage::{CHEST, ClothingWear, GROIN, Wear};
    use ss13_mapload::DmName;

    /// Every bite of a snack wears its clothing: damaged at `integrity_failure` (40% of 200),
    /// shredded at 0, covering nothing.
    #[test]
    fn bites_wear_the_clothing_out() {
        let mut world = World::new();
        let coat = world
            .spawn((
                DmItem {
                    path: "/obj/item/clothing/suit/apron".into(),
                    max_integrity: 200.0,
                    ..default()
                },
                DmClothing {
                    body_parts_covered: CHEST | GROIN,
                    ..default()
                },
                DmName {
                    name: "apron".into(),
                    desc: String::new(),
                },
            ))
            .id();
        let snack = snack_of(&mut world, coat);
        assert_eq!(snack_of(&mut world, coat), snack, "made once");
        assert_eq!(world.get::<Name>(snack).unwrap().as_str(), "apron");
        let food = world.get::<DmFood>(snack).unwrap();
        assert_eq!(food.bite_consumption, 1.0);
        assert_eq!(food.food_reagents[0].path, CLOTH_FIBERS);
        for _ in 0..8 {
            after_eat(&mut world, snack);
        }
        let wear = world.get::<ClothingWear>(coat).unwrap();
        assert_eq!(wear.integrity, 80.0);
        assert_eq!(wear.state, Wear::Damaged);
        for _ in 0..6 {
            after_eat(&mut world, snack);
        }
        assert_eq!(
            world.get::<ClothingWear>(coat).unwrap().state,
            Wear::Shredded
        );
        assert_eq!(world.get::<DmClothing>(coat).unwrap().body_parts_covered, 0);
        // The clothing gone, its snack goes on the next bite.
        world.entity_mut(coat).remove::<MothSnack>();
        world.despawn(coat);
        after_eat(&mut world, snack);
        assert!(world.get_entity(snack).is_err());
    }
}
