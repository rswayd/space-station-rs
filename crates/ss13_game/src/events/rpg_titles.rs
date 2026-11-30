//! RPG Titles (`code/modules/events/wizard/rpgtitles.dm`, wizard event, weight 3, once): every
//! living player gets "Level N <title>" hovering below them as maptext, in their runechat colour;
//! the title is the job's `rpg_title` (else its title), "Anomaly" for a basic mob. A crew
//! member's ID card takes the RPG title as its assignment. While the controller stands
//! ([`RpgTitles`]) crew joining and players taking a new living body get one too
//! (`COMSIG_GLOB_CREWMEMBER_JOINED`, `COMSIG_GLOB_MOB_LOGGED_IN`).
// shortcut: basic mobs are always "Anomaly" (no mob biotypes to build "Beastly Lizard" from); the
// card keeps its sprite and description (no `card_rpg` / `rpg_assigned` states, no "adventuring
// license" name: `update_label` overwrites it in tg too).

use bevy::prelude::*;
use ss13_chat::language::ScrambleSeed;
use ss13_shared::Maptext;

use super::controller::{EventRng, EventState, RoundEvent};
use crate::health::Stat;
use crate::jobs::{Jobs, PlayerJob};
use crate::server::PlayerMob;

pub const RPG_TITLES: &str = "RPG Titles";
/// `maptext_width = max(maptext_width, 112)`, `maptext_height = max(maptext_height, 32)`,
/// `maptext_x = -38`, `maptext_y = -32`: the box just under the tile.
const WIDTH: u16 = 112;
const HEIGHT: u16 = 32;
const OFFSET: [i16; 2] = [-38, -32];

pub fn make_rpg_titles(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Titles)
}

/// `GLOB.rpgtitle_controller`.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct RpgTitles;

struct Titles;

impl RoundEvent for Titles {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        world.insert_resource(RpgTitles);
        // `handle_current_jobs`: `GLOB.alive_player_list`.
        let mut q = world.query_filtered::<(Entity, &Stat), With<PlayerMob>>();
        let mut players: Vec<Entity> = q
            .iter(world)
            .filter(|(_, s)| **s != Stat::Dead)
            .map(|(e, _)| e)
            .collect();
        players.sort();
        for mob in players {
            give_title(world, mob);
        }
    }
}

/// `on_crewmember_join`: the title maptext and, for crew, the card's assignment.
pub fn give_title(world: &mut World, mob: Entity) {
    let job = world
        .get::<PlayerJob>(mob)
        .and_then(|j| world.get_resource::<Jobs>()?.data.jobs.get(j.0).cloned());
    let title = if world.get::<crate::mobs::BasicMob>(mob).is_some() {
        "Anomaly".to_owned()
    } else {
        match &job {
            Some(job) if !job.rpg_title.is_empty() => job.rpg_title.clone(),
            Some(job) => job.title.clone(),
            // `/datum/job/unassigned`.
            None => "Peasant".to_owned(),
        }
    };
    let level = world.resource_mut::<EventRng>().0.range(1, 100);
    let name = crate::medical::name_of(world, mob);
    let seed = world.get_resource::<ScrambleSeed>().map_or(0, |s| s.0);
    let [r, g, b] = crate::runechat::chat_color(&name, seed, 1.0);
    crate::maptext::set(
        world,
        mob,
        Some(Maptext {
            text: format!("Level {level} {title}"),
            color: [r, g, b, 255],
            offset: OFFSET,
            width: WIDTH,
            centered: true,
            height: HEIGHT,
            // `vertical-align: top`.
            valign: ss13_shared::MaptextVAlign::Top,
        }),
    );
    let Some(rpg_title) = job.map(|j| j.rpg_title).filter(|t| !t.is_empty()) else {
        return;
    };
    let card = world
        .get::<crate::inventory::Inventory>(mob)
        .and_then(|i| i.id_card(world));
    let Some(card) = card else {
        return;
    };
    let Some(mut reg) = world.get_mut::<crate::outfit::IdRegistration>(card) else {
        return;
    };
    reg.assignment = rpg_title;
    let label = crate::outfit::id_label(&reg.registered_name, &reg.assignment);
    world.entity_mut(card).insert(Name::new(label));
}

/// While the controller stands: crew joining (`on_crewmember_join`), and a player in a living
/// body without maptext (`on_mob_login`).
#[allow(clippy::type_complexity)]
pub(super) fn title_joiners(
    titles: Option<Res<RpgTitles>>,
    joined: Query<Entity, Added<PlayerJob>>,
    logged_in: Query<
        (Entity, &Stat, &ss13_shared::Appearance),
        (Added<PlayerMob>, Without<PlayerJob>),
    >,
    mut commands: Commands,
) {
    if titles.is_none() {
        return;
    }
    let logins = logged_in
        .iter()
        .filter(|(_, stat, appearance)| **stat != Stat::Dead && appearance.maptext.is_none())
        .map(|(e, ..)| e);
    for mob in joined.iter().chain(logins) {
        commands.queue(move |world: &mut World| give_title(world, mob));
    }
}

#[cfg(test)]
mod tests {
    use ss13_mapload::spawner::Rng;

    use super::*;

    #[test]
    fn a_crew_member_gets_a_level_and_the_jobs_rpg_title() {
        let mut world = World::new();
        world.insert_resource(EventRng(Rng::new(3)));
        let mut data = crate::jobs::fallback_jobs();
        data.jobs.push(ss13_mapload::jobs::Job {
            title: "Assistant".into(),
            rpg_title: "Lout".into(),
            ..Default::default()
        });
        let index = data.jobs.len() - 1;
        world.insert_resource(Jobs::new(data, 1));
        let mob = world
            .spawn((
                Name::new("Joe"),
                PlayerJob(index),
                ss13_shared::Appearance {
                    icon_state: ss13_shared::IconStateId(0),
                    layer: ss13_shared::Layer(4.0),
                    plane: -1,
                    color: None,
                    pixel_offset: [0, 0],
                    rotation: 0,
                    scale: [1.0, 1.0],
                    overlays: Vec::new(),
                    mouse_opacity: Default::default(),
                    glide: 0,
                    filters: Vec::new(),
                    maptext: None,
                },
            ))
            .id();
        give_title(&mut world, mob);
        let maptext = world
            .get::<ss13_shared::Appearance>(mob)
            .unwrap()
            .maptext
            .clone()
            .expect("a title");
        let level: u32 = maptext
            .text
            .strip_prefix("Level ")
            .and_then(|t| t.strip_suffix(" Lout"))
            .and_then(|n| n.parse().ok())
            .expect(&maptext.text);
        assert!((1..=100).contains(&level));
        assert_eq!(maptext.offset, [-38, -32]);
        assert_eq!((maptext.width, maptext.height), (112, 32));
        assert_eq!(maptext.valign, ss13_shared::MaptextVAlign::Top);
        assert!(maptext.centered);
    }
}
