//! Holiday events (`code/modules/events/holiday/`): they spawn only on their holiday
//! ([`super::EventControl::holiday`]); a negative weight triggers them at the first random
//! pick of the round.
//!
//! - 2 SPOOKY! (`halloween.dm`): a trick-o-treat bag of six treats in every human's backpack;
//!   Poly gives way to the Ghost of Poly.
//! - Easter Eggselence (`easter.dm`): the Easter announcement (the eggs in maintenance loot are
//!   the holiday's `celebrate()`, `super::holidays`).
//! - Release the Rabbits! (`easter.dm`): Easter rabbits on 35% of the event spawns and 15% of the
//!   maintenance landmarks, space rabbits on 15% of the carp spawns.
//! - Valentines! (`vday.dm`): the announcement, then everyone is put on a date
//!   (`crate::antag::valentine`).
//!
//! Visit by Santa is `crate::antag::santa`.
// shortcut: Ian's bedsheet hat (`place_on_head`) waits for corgi hats (`dog_fashion`,
// docs/parity/mobs/basic-mobs-farm-pets.md); the valentine card's message and the candy heart's
// text (`strings/valentines.json`) are not picked.

use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_net::server::Networked;

use super::controller::{EventRng, EventState, RoundEvent};
use crate::inventory::Inventory;

pub const SPOOKY: &str = "2 SPOOKY! (Halloween)";
pub const EASTER: &str = "Easter Eggselence";
pub const RABBITS: &str = "Release the Rabbits!";
pub const VALENTINES: &str = "Valentines!";

const BACKPACK: &str = "/obj/item/storage/backpack";
const TREAT_BAG: &str = "/obj/item/storage/spooky";
/// `/obj/item/storage/spooky/Initialize`'s picks.
const TREATS: [&str; 7] = [
    "/obj/item/food/cookie/sugar/spookyskull",
    "/obj/item/food/cookie/sugar/spookycoffin",
    "/obj/item/food/candy_corn",
    "/obj/item/food/candy",
    "/obj/item/food/candiedapple",
    "/obj/item/food/chocolatebar",
    "/obj/item/organ/brain",
];
const RABBIT: &str = "/mob/living/basic/rabbit/easter";
const POLY: &str = "/mob/living/basic/parrot/poly";
const POLY_GHOST: &str = "/mob/living/basic/parrot/poly/ghost";
const SPACE_RABBIT: &str = "/mob/living/basic/rabbit/easter/space";

pub fn make_spooky(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Spooky)
}

pub fn make_easter(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Easter)
}

pub fn make_rabbits(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Rabbits)
}

pub fn make_valentines(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Valentines)
}

struct Valentines;

impl RoundEvent for Valentines {
    fn announce(&mut self, world: &mut World, _: &mut EventState, _: bool) {
        super::priority_announce(
            world,
            "",
            "Сегодня День святого Валентина! Подарите валентинку кому-нибудь особенному!",
        );
    }

    fn start(&mut self, world: &mut World, _: &mut EventState) {
        crate::antag::valentine::start_valentines(world);
    }
}

struct Spooky;

impl RoundEvent for Spooky {
    fn announce(&mut self, world: &mut World, _: &mut EventState, _: bool) {
        const LINES: [&str; 5] = [
            "RATTLE ME BONES!",
            "THE RIDE NEVER ENDS!",
            "A SKELETON POPS OUT!",
            "SPOOKY SCARY SKELETONS!",
            "CREWMEMBERS BEWARE, YOU'RE IN FOR A SCARE!",
        ];
        let text = world.resource_mut::<EventRng>().pick(&LINES).copied();
        if let Some(text) = text {
            super::priority_announce(world, "THE CALL IS COMING FROM INSIDE THE HOUSE", text);
        }
    }

    fn start(&mut self, world: &mut World, _: &mut EventState) {
        // `GLOB.human_list`: the dead too.
        let mut packs: Vec<Entity> = world
            .query_filtered::<&Inventory, With<crate::human::HumanLook>>()
            .iter(world)
            .filter_map(|inv| inv.back)
            .collect();
        packs.sort();
        packs.retain(|&p| {
            world
                .get::<DmItem>(p)
                .is_some_and(|i| is_under(&i.path, BACKPACK))
        });
        for pack in packs {
            give_treat_bag(world, pack);
        }
        // `GLOB.mob_living_list` Polys: the ghost where the bird was.
        let mut birds: Vec<Entity> = world
            .query::<(Entity, &crate::mobs::BasicMob)>()
            .iter(world)
            .filter(|(_, m)| is_under(&m.def.path, POLY) && !is_under(&m.def.path, POLY_GHOST))
            .map(|(e, _)| e)
            .collect();
        birds.sort();
        for bird in birds {
            if let Some(pos) = crate::explosions::turf_of(world, bird) {
                crate::mobs::spawn::spawn_mob(world, POLY_GHOST, pos);
            }
            world.despawn(bird);
        }
    }
}

/// `new /obj/item/storage/spooky(backpack)`: the bag and its six treats.
pub fn give_treat_bag(world: &mut World, pack: Entity) -> Option<Entity> {
    let bag = crate::construction::spawn_detached(world, TREAT_BAG)?;
    world.entity_mut(bag).insert(Networked);
    crate::storage::put_inside(world, bag, pack);
    for _ in 0..6 {
        let Some(&path) = world.resource_mut::<EventRng>().pick(&TREATS) else {
            continue;
        };
        if let Some(treat) = crate::construction::spawn_detached(world, path) {
            world.entity_mut(treat).insert(Networked);
            crate::storage::put_inside(world, treat, bag);
        }
    }
    Some(bag)
}

struct Easter;

impl RoundEvent for Easter {
    fn announce(&mut self, world: &mut World, _: &mut EventState, _: bool) {
        const LINES: [&str; 4] = [
            "Hip-hop into Easter!",
            "Find some Bunny's stash!",
            "Today is National 'Hunt a Wabbit' Day.",
            "Be kind, give Chocolate Eggs!",
        ];
        let text = world.resource_mut::<EventRng>().pick(&LINES).copied();
        if let Some(text) = text {
            super::priority_announce(world, "", text);
        }
    }
}

struct Rabbits;

impl RoundEvent for Rabbits {
    fn announce(&mut self, world: &mut World, _: &mut EventState, _: bool) {
        let text = format!(
            "На борту {} обнаружены неопознанные пушистые объекты. Остерегайтесь очаровашек.",
            super::station_name(world)
        );
        super::priority_announce_sound(
            world,
            "Пушистая тревога",
            &text,
            crate::announce::ANNOUNCER_ALIENS,
        );
    }

    fn start(&mut self, world: &mut World, _: &mut EventState) {
        let spawns = world.resource::<crate::server::SpawnPoints>();
        let (public, maint, carp) = (
            spawns.event_spawn.clone(),
            spawns.maintenance.clone(),
            spawns.carp.clone(),
        );
        for (tiles, chance, path) in [
            (public, 35.0, RABBIT),
            (maint, 15.0, RABBIT),
            (carp, 15.0, SPACE_RABBIT),
        ] {
            for pos in tiles {
                if world.resource_mut::<EventRng>().0.prob(chance) {
                    crate::mobs::spawn::spawn_mob(world, path, pos);
                }
            }
        }
    }
}
