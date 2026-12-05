//! Vampires' Thirst (server), after tg `/datum/species/human/vampire/on_life`
//! (`species_types/vampire.dm`), once per `SSmobs` fire (`COMSIG_LIVING_LIFE`, also when dead).
//!
//! In a coffin a vampire heals 2 brute and burn (organic bodyparts), toxin and oxygen damage a
//! second. Elsewhere it loses 0.125 blood a second and turns to dust at `BLOOD_VOLUME_SURVIVE`;
//! in the chapel it burns: 10 burn and 3 fire stacks a second, set alight.

use bevy::prelude::*;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use crate::breath::{MobsClock, SSMOBS_WAIT_SECS};
use crate::health::{DamageType, Health, Stat, apply_damage, bodytype_parts};
use crate::medical::blood::{BLOOD_VOLUME_MAXIMUM, BLOOD_VOLUME_SURVIVE, Blood};
use crate::obj_damage::is_under;
use crate::species::{Species, SpeciesId};
use crate::tools::tell_mob;

const COFFIN: &str = "/obj/structure/closet/crate/coffin";
const CHAPEL: &str = "/area/station/service/chapel";

/// Once per `SSmobs` fire over the vampires.
// Cost: every 2 s a pass over the mobs with a species (vampires are an admin/holiday species).
pub(super) fn vampire_life(world: &mut World, mut seen: Local<u64>) {
    let Some(fired) = world.get_resource::<MobsClock>().map(|c| c.times_fired) else {
        return;
    };
    if fired == *seen {
        return;
    }
    let fires = fired - *seen;
    *seen = fired;
    let vampires: Vec<Entity> = world
        .query::<(Entity, &Species)>()
        .iter(world)
        .filter(|(_, s)| s.0 == SpeciesId::Vampire)
        .map(|(e, _)| e)
        .collect();
    for mob in vampires {
        for _ in 0..fires {
            if world.get_entity(mob).is_ok() {
                on_life(world, mob, SSMOBS_WAIT_SECS as f32);
            }
        }
    }
}

/// The coffin's rest: 2 brute and burn (organic bodyparts), toxin and oxygen a second.
fn coffin_heal(world: &mut World, mob: Entity, spt: f32) {
    let organic = bodytype_parts(world, mob, false);
    let Some(mut health) = world.get::<Health>(mob).cloned() else {
        return;
    };
    let before = health.clone();
    health.adjust_parts(DamageType::Brute, -2.0 * spt, organic);
    health.adjust_parts(DamageType::Burn, -2.0 * spt, organic);
    health.adjust(DamageType::Tox, -2.0 * spt);
    health.adjust(DamageType::Oxy, -2.0 * spt);
    if health != before {
        world.entity_mut(mob).insert(health);
    }
}

/// `on_life(seconds_per_tick)`.
pub fn on_life(world: &mut World, mob: Entity, spt: f32) {
    let closet = world.get::<crate::closets::InCloset>(mob).map(|c| c.closet);
    let in_coffin = closet.is_some_and(|c| {
        world
            .get::<ss13_mapload::DmObj>(c)
            .is_some_and(|o| is_under(&o.path, COFFIN))
    });
    if in_coffin {
        coffin_heal(world, mob, spt);
        return;
    }
    if let Some(mut blood) = world.get_mut::<Blood>(mob) {
        blood.adjust(-0.125 * spt, 0.0, BLOOD_VOLUME_MAXIMUM);
        if blood.volume <= BLOOD_VOLUME_SURVIVE {
            tell_mob(world, mob, Span::Danger, "You ran out of blood!");
            crate::health::dust(world, mob);
            return;
        }
    }
    // `get_area(vampire)`: a vampire inside something is in its holder's area.
    let pos = world
        .get::<TilePos>(mob)
        .or_else(|| closet.and_then(|c| world.get::<TilePos>(c)))
        .copied();
    if pos.is_some_and(|p| {
        crate::events::area_type_at(world, p).is_some_and(|area| is_under(area, CHAPEL))
    }) {
        tell_mob(world, mob, Span::Warning, "You don't belong here!");
        if let (Some(mut health), Some(mut stat)) = (
            world.get::<Health>(mob).cloned(),
            world.get::<Stat>(mob).copied(),
        ) {
            if apply_damage(&mut health, &mut stat, DamageType::Burn, 10.0 * spt).is_some() {
                world.entity_mut(mob).insert(stat);
            }
            world.entity_mut(mob).insert(health);
        }
        crate::fire::adjust_fire_stacks(world, mob, 3.0 * spt);
        crate::fire::ignite_mob(world, mob);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::medical::blood::BloodType;

    fn vampire(world: &mut World) -> Entity {
        world
            .spawn((
                Health::default(),
                Stat::Conscious,
                Species(SpeciesId::Vampire),
                Blood::new(BloodType::OPlus),
            ))
            .id()
    }

    #[test]
    fn the_thirst_drains_blood_outside_a_coffin() {
        let mut world = World::new();
        let mob = vampire(&mut world);
        let start = world.get::<Blood>(mob).unwrap().volume;
        on_life(&mut world, mob, 2.0);
        assert!((world.get::<Blood>(mob).unwrap().volume - (start - 0.25)).abs() < 1e-4);
        // A coffin's rest heals 2 of each a second.
        let mut health = Health::default();
        health.adjust(DamageType::Tox, 10.0);
        health.adjust(DamageType::Brute, 10.0);
        world.entity_mut(mob).insert(health);
        coffin_heal(&mut world, mob, 2.0);
        let h = world.get::<Health>(mob).unwrap();
        assert_eq!((h.tox, h.brute), (6.0, 6.0));
    }
}
