//! Podpeople light (server), after tg `/datum/status_effect/grouped/bodypart_effect/photosynthesis`
//! (`bodypart_effects/photosynthesis.dm`) of the pod bodyparts.
//!
//! Once a second, scaled by the share of the six bodyparts the body still has
//! (`GET_BODYPART_COEFFICIENT`): on a turf, nutrition below "almost full" changes by
//! `5 × (min(1, lumcount) - 0.5)` and a well-lit tile (more than 0.2 over half light) heals 0.5
//! brute, burn, toxin and oxygen damage; below starving + 50 nutrition (also inside anything,
//! where there is no light) the body takes 1 brute.

use bevy::prelude::*;
use ss13_shared::TilePos;

use crate::health::{DamageType, Health, Stat, apply_damage};
use crate::species::{Species, SpeciesId};
use crate::zone::BodyZone;

/// `NUTRITION_LEVEL_ALMOST_FULL`, `NUTRITION_LEVEL_STARVING`.
const NUTRITION_ALMOST_FULL: f32 = 535.0;
const NUTRITION_STARVING: f32 = 150.0;

/// Once a second over the podpeople.
// Cost: once a second, a pass over the mobs with a species and one lumcount per podperson (a
// handful per round).
pub(super) fn photosynthesis(world: &mut World, mut last: Local<Option<f64>>) {
    let t = world.resource::<Time>().elapsed_secs_f64();
    let since = t - last.unwrap_or(t);
    if last.is_some() && since < 1.0 {
        return;
    }
    *last = Some(t);
    if since <= 0.0 {
        return;
    }
    let pods: Vec<Entity> = world
        .query::<(Entity, &Species)>()
        .iter(world)
        .filter(|(_, s)| s.0 == SpeciesId::Pod)
        .map(|(e, _)| e)
        .collect();
    for mob in pods {
        tick(world, mob, since as f32);
    }
}

/// One `tick(seconds_between_ticks)`; `secs` scales it to the time since the last one.
pub fn tick(world: &mut World, mob: Entity, secs: f32) {
    let Some(health) = world.get::<Health>(mob) else {
        return;
    };
    // `round(bodyparts.len / BODYPARTS_DEFAULT_MAXIMUM, 0.1)`.
    let parts = BodyZone::ALL
        .into_iter()
        .filter(|&z| health.has_part(z))
        .count();
    let coefficient = (parts as f32 / 6.0 * 10.0).round() / 10.0 * secs;
    let nutrition = world
        .get::<crate::hunger::Hunger>(mob)
        .map_or(NUTRITION_ALMOST_FULL, |h| h.nutrition);
    // There is no light inside objects.
    let pos = world
        .get::<TilePos>(mob)
        .copied()
        .filter(|_| world.get::<crate::closets::InCloset>(mob).is_none());
    if let Some(pos) = pos {
        // A tile without lighting counts as fully lit (`get_lumcount` of fullbright areas).
        let light = crate::botany::lumcount(world, pos).unwrap_or(1.0).min(1.0) - 0.5;
        if nutrition < NUTRITION_ALMOST_FULL
            && let Some(mut hunger) = world.get_mut::<crate::hunger::Hunger>(mob)
        {
            hunger.adjust(5.0 * light * coefficient);
        }
        if light > 0.2 {
            let mut health = world.get::<Health>(mob).cloned().expect("checked above");
            let before = health.clone();
            for kind in [
                DamageType::Brute,
                DamageType::Burn,
                DamageType::Tox,
                DamageType::Oxy,
            ] {
                health.adjust(kind, -0.5 * coefficient);
            }
            if health != before {
                world.entity_mut(mob).insert(health);
            }
        }
    }
    if nutrition < NUTRITION_STARVING + 50.0 {
        let (Some(mut health), Some(mut stat)) = (
            world.get::<Health>(mob).cloned(),
            world.get::<Stat>(mob).copied(),
        ) else {
            return;
        };
        if apply_damage(&mut health, &mut stat, DamageType::Brute, coefficient).is_some() {
            world.entity_mut(mob).insert(stat);
        }
        world.entity_mut(mob).insert(health);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pod(world: &mut World, nutrition: f32) -> Entity {
        let mut health = Health::default();
        health.adjust(DamageType::Tox, 10.0);
        world
            .spawn((
                health,
                Stat::Conscious,
                Species(SpeciesId::Pod),
                crate::hunger::Hunger::new(nutrition),
            ))
            .id()
    }

    #[test]
    fn light_feeds_and_heals_darkness_starves() {
        let mut world = World::new();
        world.init_resource::<ss13_world::SpatialIndex>();
        // An unlit tile (no turf at all) counts as fully lit: +2.5 nutrition, 0.5 toxin healed.
        let fed = pod(&mut world, 300.0);
        world.entity_mut(fed).insert(TilePos::new(1, 1, 1));
        tick(&mut world, fed, 1.0);
        assert_eq!(
            world.get::<crate::hunger::Hunger>(fed).unwrap().nutrition,
            302.5
        );
        assert_eq!(world.get::<Health>(fed).unwrap().tox, 9.5);
        // Nowhere (inside something) and starving: 1 brute, nothing healed.
        let starving = pod(&mut world, 100.0);
        tick(&mut world, starving, 1.0);
        let h = world.get::<Health>(starving).unwrap();
        assert_eq!((h.brute, h.tox), (1.0, 10.0));
        assert_eq!(
            world
                .get::<crate::hunger::Hunger>(starving)
                .unwrap()
                .nutrition,
            100.0
        );
    }
}
