//! The jobs' own spawn code past their outfit data (server), after tg's `/datum/job/*`
//! `after_spawn`, `get_mail_goodies` and `/datum/outfit/job/*` `pre_equip`/`post_equip`
//! overrides, and the mime's `/datum/action/cooldown/spell/vow_of_silence`.
//!
//! - [`pre_equip`], on [`super::join`]'s copy of the job before the outfit goes on: the second
//!   and later cooks get the Cook trim, an apron and a cap; the janitor a revolver and a
//!   speedloader on Garbage Day; the first curator of the shift the broadcast camera; the clown
//!   five bananium sheets with the bananium shipment trait; an assistant a holiday hat (20% per
//!   holiday with one); the prisoner the D-boy beanie (1%); the captain the charter the map's
//!   `job_changes` allow (none, or the planet's banner in hand).
//! - [`spawn_name`]: the clown and the mime take a name from `strings/names/clown.txt`,
//!   `mime.txt` (tg `apply_pref_name` of `clown_name`/`mime_name`, whose default is a random
//!   pick), unique among the players when one of five picks is.
//! - [`post_spawn`]: the clown is in `FACTION_CLOWN` and has `TRAIT_CLOWN_ENJOYER`, the mime
//!   `TRAIT_MIME_FAN` ([`FanTrait`]).
//! - The vow: [`grant_vow`] makes the mime mime and gives the "Break Vow" spell; casting it asks
//!   "Are you sure?", then the vow is broken for good (the `broken_vow` moodlet, one more mime
//!   slot) and the spell is gone.
//! - [`mail_goodies`]: the HoP's strange reagent while Ian is dead.
// shortcut: no name preferences (../ui/), so the clown's and mime's names are always random
// picks; no character age, so the minor bartender's card and the minor detective's candy and hat
// are never needed. Add them with the character preferences.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::jobs::{HOLIDAY_HATS, Job, OutfitSlot};
use ss13_mapload::{DmMob, MapLoadPlugin};
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::UiSystems;

use super::Jobs;
use crate::health::Stat;
use crate::mood::MoodEvent;
use crate::server::PlayerMob;
use crate::spells::Spell;
use crate::tools::tell;

pub const CLOWN: &str = "Clown";
pub const MIME: &str = "Mime";
const HEAD_OF_PERSONNEL: &str = "Head of Personnel";
const COOK_OUTFIT: &str = "/datum/outfit/job/cook";
/// `/datum/id_trim/job/cook`: `assignment` (BandaStation `JOB_COOK_RU`), `sechud_icon_state`.
const COOK_TRIM: &str = "/datum/id_trim/job/cook";
const COOK_ASSIGNMENT: &str = "Повар";
const COOK_SECHUD: &str = "hudcook";
const COOK_APRON: &str = "/obj/item/clothing/suit/apron/chef";
const COOK_CAP: &str = "/obj/item/clothing/head/soft/mime";
const JANITOR_OUTFIT: &str = "/datum/outfit/job/janitor";
const REVOLVER: &str = "/obj/item/gun/ballistic/revolver";
const SPEEDLOADER: &str = "/obj/item/ammo_box/speedloader/c357";
const CURATOR_OUTFIT: &str = "/datum/outfit/job/curator";
const BANANIUM_FIVE: &str = "/obj/item/stack/sheet/mineral/bananium/five";
const ASSISTANT_OUTFIT: &str = "/datum/outfit/job/assistant";
/// `HOLIDAY_HAT_CHANCE`.
const HOLIDAY_HAT_CHANCE: f32 = 20.0;
const PRISONER_OUTFIT: &str = "/datum/outfit/job/prisoner";
const DBOY_BEANIE: &str = "/obj/item/clothing/head/beanie/black/dboy";
const DBOY_PROB: f32 = 1.0;
const CAPTAIN_OUTFIT: &str = "/datum/outfit/job/captain";
const CHARTER: &str = "/obj/item/station_charter";
const BANNER: &str = "/obj/item/station_charter/banner";
/// `apply_pref_name`'s `safety < 5`.
const NAME_ATTEMPTS: usize = 5;
/// `FACTION_CLOWN`.
const FACTION_CLOWN: &str = "clowns";
pub const CLOWN_ENJOYER: &str = "clown_enjoyer";
pub const MIME_FAN: &str = "mime_fan";
const IAN: &str = "/mob/living/basic/pet/dog/corgi/ian";
const STRANGE_REAGENT: &str = "/obj/item/reagent_containers/cup/bottle/strange_reagent";

/// `/datum/mood_event/broken_vow`.
const BROKEN_VOW: MoodEvent = MoodEvent {
    id: "broken_vow",
    description: "Я опозорил своё имя и предал своих коллег-мимов, нарушив нашу священную клятву...",
    mood_change: -4.0,
    timeout: 180.0,
    hidden: false,
};

/// The outfits' shift-long `static` state: `/datum/job/cook` `cooks`, the curator's
/// `cameraman_choosen`.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct ServiceSpawns {
    pub cooks: u32,
    pub camera_given: bool,
}

/// `GLOB.clown_names`, `GLOB.mime_names`.
#[derive(Resource, Clone, Debug, Default)]
pub struct ServiceNames {
    pub clown: Vec<String>,
    pub mime: Vec<String>,
}

/// `TRAIT_CLOWN_ENJOYER` / `TRAIT_MIME_FAN` from the job (`INNATE_TRAIT`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FanTrait(pub &'static str);

/// A "Break Vow" confirmation.
#[derive(Component, Clone, Copy, Debug)]
struct BreakVowPrompt;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ServiceSpawns>()
        .add_systems(Startup, load_names)
        .add_systems(
            Update,
            break_vow_answers
                .after(PromptSystems::Answer)
                .in_set(UiSystems::Handle),
        );
}

fn load_names(world: &mut World) {
    let source = world
        .get_resource::<MapLoadPlugin>()
        .map(|m| m.source.clone());
    let read = |file: &str| -> Vec<String> {
        source
            .as_ref()
            .and_then(|s| ss13_data::read(&s.join("strings/names").join(file)).ok())
            .map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    world.insert_resource(ServiceNames {
        clown: read("clown.txt"),
        mime: read("mime.txt"),
    });
}

/// The outfit `pre_equip` overrides, on the job copy `join` equips.
pub fn pre_equip(world: &mut World, def: &mut Job) {
    let Some(path) = def.outfit.as_ref().map(|o| o.path.clone()) else {
        return;
    };
    match path.as_str() {
        COOK_OUTFIT => {
            let mut spawns = world.get_resource_or_init::<ServiceSpawns>();
            let other_cooks = spawns.cooks > 0;
            spawns.cooks += 1;
            if other_cooks {
                def.trim = Some(COOK_TRIM.to_owned());
                def.assignment = COOK_ASSIGNMENT.to_owned();
                def.sechud_icon_state = COOK_SECHUD.to_owned();
                set_item(def, OutfitSlot::Suit, COOK_APRON);
                set_item(def, OutfitSlot::Head, COOK_CAP);
            }
        }
        JANITOR_OUTFIT
            if crate::events::holidays::check_holidays(
                world,
                crate::events::holidays::GARBAGEDAY,
            ) =>
        {
            add_to_backpack(def, REVOLVER);
            set_item(def, OutfitSlot::RPocket, SPEEDLOADER);
        }
        CURATOR_OUTFIT => {
            let mut spawns = world.get_resource_or_init::<ServiceSpawns>();
            if !spawns.camera_given {
                spawns.camera_given = true;
                add_to_backpack(def, crate::devices::broadcast_camera::BROADCAST_CAMERA);
            }
        }
        super::CLOWN_OUTFIT
            if crate::station_traits::has(world, crate::station_traits::BANANIUM_SHIPMENT) =>
        {
            add_to_backpack(def, BANANIUM_FIVE);
        }
        ASSISTANT_OUTFIT => holiday_hat(world, def),
        PRISONER_OUTFIT if world.resource_mut::<Jobs>().rng.prob(DBOY_PROB) => {
            set_item(def, OutfitSlot::Head, DBOY_BEANIE);
        }
        CAPTAIN_OUTFIT => captain_charter(world, def),
        _ => {}
    }
}

/// `path` in `slot`, replacing what the outfit had there, in tg's equip order.
fn set_item(def: &mut Job, slot: OutfitSlot, path: &str) {
    let Some(outfit) = def.outfit.as_mut() else {
        return;
    };
    outfit.items.retain(|(s, _)| *s != slot);
    outfit.items.push((slot, path.to_owned()));
    // `OutfitSlot` orders as tg equips.
    outfit.items.sort_by_key(|&(s, _)| s);
}

fn add_to_backpack(def: &mut Job, path: &str) {
    if let Some(outfit) = def.outfit.as_mut() {
        outfit.backpack_contents.push((path.to_owned(), 1));
    }
}

/// `give_holiday_hat`: each of today's holidays with a hat, 20%, while the head is free.
fn holiday_hat(world: &mut World, def: &mut Job) {
    let today: Vec<&'static str> = world
        .get_resource::<crate::events::holidays::Holidays>()
        .map(|h| h.active.iter().map(|d| d.name).collect())
        .unwrap_or_default();
    for name in today {
        let Some(&(_, hat)) = HOLIDAY_HATS.iter().find(|(n, _)| *n == name) else {
            continue;
        };
        let head_free = def
            .outfit
            .as_ref()
            .is_some_and(|o| o.item(OutfitSlot::Head).is_none());
        if world.resource_mut::<Jobs>().rng.prob(HOLIDAY_HAT_CHANCE) && head_free {
            set_item(def, OutfitSlot::Head, hat);
        }
    }
}

/// `/datum/outfit/job/captain/pre_equip`: `CHECK_MAP_JOB_CHANGE(JOB_CAPTAIN, "no_charter")`
/// takes the charter away; `"special_charter"` swaps it for the banner in a free hand.
// shortcut: the banner's `name_type` (the moon, the asteroid) is not set: the charter's group
// names it a planet (../items/).
fn captain_charter(world: &World, def: &mut Job) {
    let Some(change) = map_job_change(world, super::CAPTAIN) else {
        return;
    };
    let truthy = |v: &serde_json::Value| {
        !matches!(v, serde_json::Value::Null | serde_json::Value::Bool(false))
            && v.as_i64() != Some(0)
            && v.as_str() != Some("")
    };
    let no_charter = change.get("no_charter").is_some_and(truthy);
    let special = change.get("special_charter").is_some_and(truthy);
    if !no_charter && !special {
        return;
    }
    let Some(outfit) = def.outfit.as_mut() else {
        return;
    };
    outfit.backpack_contents.retain(|(p, _)| p != CHARTER);
    if no_charter {
        return;
    }
    let hand = [OutfitSlot::LHand, OutfitSlot::RHand]
        .into_iter()
        .find(|&h| outfit.item(h).is_none());
    if let Some(hand) = hand {
        set_item(def, hand, BANNER);
    }
}

/// tg `CHECK_MAP_JOB_CHANGE`: the station map json's `job_changes[title]`.
fn map_job_change(world: &World, title: &str) -> Option<serde_json::Value> {
    let map = world.get_resource::<MapLoadPlugin>()?;
    let station = map.maps.first().filter(|m| !m.ends_with(".dmm"))?;
    ss13_mapload::dock::map_json(&map.source, station)?
        .get("job_changes")?
        .get(title)
        .cloned()
}

/// The clown's and mime's `apply_pref_name`: a name of their list nobody playing has (five
/// picks); else the clown keeps the first pick (`post_equip`'s `pick(GLOB.clown_names)`), the
/// mime its character name.
pub fn spawn_name(world: &mut World, title: &str, name: String) -> String {
    let list = match (title, world.get_resource::<ServiceNames>()) {
        (CLOWN, Some(names)) => names.clown.clone(),
        (MIME, Some(names)) => names.mime.clone(),
        _ => return name,
    };
    if list.is_empty() {
        return name;
    }
    let taken: Vec<String> = world
        .query_filtered::<&Name, With<PlayerMob>>()
        .iter(world)
        .map(|n| n.to_string())
        .collect();
    let mut first = None;
    for _ in 0..NAME_ATTEMPTS {
        let i = world
            .resource_mut::<Jobs>()
            .rng
            .range(0, list.len() as i64 - 1) as usize;
        let pick = &list[i];
        if !taken.contains(pick) {
            return pick.clone();
        }
        first.get_or_insert_with(|| pick.clone());
    }
    match title {
        CLOWN => first.unwrap_or(name),
        _ => name,
    }
}

/// The clown's and mime's `post_equip` past the outfit: `add_faction(FACTION_CLOWN)` and
/// `ADD_TRAIT(TRAIT_CLOWN_ENJOYER)`, `ADD_TRAIT(TRAIT_MIME_FAN)`.
pub fn post_spawn(world: &mut World, mob: Entity, title: &str) {
    match title {
        CLOWN => {
            let mut faction = world
                .get::<crate::mobs::Faction>(mob)
                .cloned()
                .unwrap_or_else(|| {
                    crate::mobs::Faction(vec![crate::mobs::Faction::NEUTRAL.to_owned()])
                });
            if !faction.0.iter().any(|f| f == FACTION_CLOWN) {
                faction.0.push(FACTION_CLOWN.to_owned());
            }
            world
                .entity_mut(mob)
                .insert((faction, FanTrait(CLOWN_ENJOYER)));
        }
        MIME => {
            world.entity_mut(mob).insert(FanTrait(MIME_FAN));
        }
        _ => {}
    }
}

/// `HAS_TRAIT(mob, trait)` of a [`FanTrait`] from the job.
pub fn has_fan_trait(world: &World, mob: Entity, name: &str) -> bool {
    world.get::<FanTrait>(mob).is_some_and(|t| t.0 == name)
}

/// `vow_of_silence/Grant`: `TRAIT_MIMING` and the "Break Vow" spell.
pub fn grant_vow(world: &mut World, mob: Entity) {
    world.entity_mut(mob).insert(crate::service::MimeVow);
    crate::spells::learn(world, mob, Spell::VowOfSilence);
    crate::medical::traumas::refresh(world, mob);
}

/// `vow_of_silence/before_cast`: `tgui_alert("Are you sure? There's no going back.")`.
pub fn ask_break_vow(world: &mut World, client: Entity, mob: Entity) {
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Break Vow",
            "Are you sure? There's no going back.",
            PromptKind::Alert {
                buttons: vec!["I'm Sure".into(), "Abort".into()],
                autofocus: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(BreakVowPrompt);
}

/// "I'm Sure": the spell is cast, if the asker still controls a mob knowing it.
fn break_vow_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Entity)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .filter(|a| matches!(a.answer, Some(PromptAnswer::Button(0))))
        .map(|a| (a.prompt, a.client, a.actor))
        .collect();
    for (prompt, client, mob) in pending {
        if world.get::<BreakVowPrompt>(prompt).is_none()
            || world.get::<PlayerMob>(mob).map(|p| p.client) != Some(client)
            || !crate::spells::knows(world, mob, Spell::VowOfSilence)
        {
            continue;
        }
        crate::spells::cast(
            world,
            client,
            mob,
            Spell::VowOfSilence,
            crate::spells::CastOn::Caster,
        );
    }
}

/// `vow_of_silence/cast`: the vow is broken, the mime job opens one more slot, the spell is gone.
pub fn break_vow(world: &mut World, client: Entity, mob: Entity) {
    tell(
        world,
        client,
        Span::Notice,
        "You break your vow of silence.",
    );
    info!("{mob} broke their vow of silence");
    crate::mood::add_event(world, mob, "vow", &BROKEN_VOW);
    world.entity_mut(mob).remove::<crate::service::MimeVow>();
    crate::medical::traumas::refresh(world, mob);
    if let Some(mut jobs) = world.get_resource_mut::<Jobs>()
        && let Some(mime) = jobs.data.job(MIME)
    {
        jobs.data.jobs[mime].total_positions += 1;
    }
    crate::spells::forget(world, mob, Spell::VowOfSilence);
}

/// `get_mail_goodies` past the job's list: the HoP's strange reagent while Ian is dead.
pub fn mail_goodies(world: &mut World, title: &str) -> Vec<(String, u32)> {
    if title != HEAD_OF_PERSONNEL {
        return Vec::new();
    }
    let ian_dead = world
        .query::<(&DmMob, &Stat)>()
        .iter(world)
        .any(|(mob, stat)| is_under(&mob.path, IAN) && *stat == Stat::Dead);
    if ian_dead {
        vec![(STRANGE_REAGENT.to_owned(), 20)]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::broadcast_camera::BROADCAST_CAMERA;
    use crate::jobs::fallback_jobs;

    fn world() -> World {
        let mut world = World::new();
        world.insert_resource(Jobs::new(fallback_jobs(), 1));
        world
    }

    fn job(outfit: &str) -> Job {
        let mut def = fallback_jobs().jobs[0].clone();
        def.outfit.as_mut().unwrap().path = outfit.into();
        def
    }

    fn in_backpack(def: &Job, path: &str) -> bool {
        def.outfit
            .as_ref()
            .unwrap()
            .backpack_contents
            .iter()
            .any(|(p, _)| p == path)
    }

    #[test]
    fn the_second_cook_is_a_cook_and_one_curator_films() {
        let mut world = world();
        let chef = job(COOK_OUTFIT);
        let mut first = chef.clone();
        pre_equip(&mut world, &mut first);
        assert_eq!(first, chef);
        let mut second = chef.clone();
        pre_equip(&mut world, &mut second);
        assert_eq!(second.assignment, COOK_ASSIGNMENT);
        assert_eq!(second.trim.as_deref(), Some(COOK_TRIM));
        assert_eq!(second.sechud_icon_state, COOK_SECHUD);
        let outfit = second.outfit.as_ref().unwrap();
        assert_eq!(outfit.item(OutfitSlot::Suit), Some(COOK_APRON));
        assert_eq!(outfit.item(OutfitSlot::Head), Some(COOK_CAP));
        let slots: Vec<OutfitSlot> = outfit.items.iter().map(|&(s, _)| s).collect();
        let mut ordered = slots.clone();
        ordered.sort();
        assert_eq!(slots, ordered, "still in equip order");
        assert_eq!(world.resource::<ServiceSpawns>().cooks, 2);

        let mut curator = job(CURATOR_OUTFIT);
        pre_equip(&mut world, &mut curator);
        assert!(in_backpack(&curator, BROADCAST_CAMERA));
        let mut another = job(CURATOR_OUTFIT);
        pre_equip(&mut world, &mut another);
        assert!(!in_backpack(&another, BROADCAST_CAMERA));
    }

    #[test]
    fn garbage_day_arms_the_janitor_and_bananium_reaches_the_clown() {
        let mut world = world();
        let mut janitor = job(JANITOR_OUTFIT);
        pre_equip(&mut world, &mut janitor);
        assert!(!in_backpack(&janitor, REVOLVER));
        let garbage = crate::events::holidays::HOLIDAYS
            .iter()
            .find(|h| h.name == crate::events::holidays::GARBAGEDAY)
            .unwrap();
        world.insert_resource(crate::events::holidays::Holidays {
            active: vec![garbage],
            year: 2026,
        });
        pre_equip(&mut world, &mut janitor);
        assert!(in_backpack(&janitor, REVOLVER));
        assert_eq!(
            janitor.outfit.as_ref().unwrap().item(OutfitSlot::RPocket),
            Some(SPEEDLOADER)
        );

        let mut clown = job(super::super::CLOWN_OUTFIT);
        pre_equip(&mut world, &mut clown);
        assert!(!in_backpack(&clown, BANANIUM_FIVE));
        world.insert_resource(crate::station_traits::StationTraits {
            active: vec![
                crate::station_traits::trait_def(crate::station_traits::BANANIUM_SHIPMENT).unwrap(),
            ],
        });
        pre_equip(&mut world, &mut clown);
        assert!(in_backpack(&clown, BANANIUM_FIVE));
    }

    #[test]
    fn clowns_and_mimes_take_free_names_of_their_lists() {
        let mut world = world();
        world.insert_resource(ServiceNames {
            clown: vec!["Хонкер".into()],
            mime: vec!["Марцел".into()],
        });
        assert_eq!(spawn_name(&mut world, CLOWN, "Боб".into()), "Хонкер");
        assert_eq!(spawn_name(&mut world, MIME, "Боб".into()), "Марцел");
        assert_eq!(spawn_name(&mut world, "Assistant", "Боб".into()), "Боб");
        world.spawn((
            Name::new("Хонкер"),
            PlayerMob {
                client: Entity::PLACEHOLDER,
            },
        ));
        world.spawn((
            Name::new("Марцел"),
            PlayerMob {
                client: Entity::PLACEHOLDER,
            },
        ));
        // Taken: the clown keeps `post_equip`'s pick, the mime its own name.
        assert_eq!(spawn_name(&mut world, CLOWN, "Боб".into()), "Хонкер");
        assert_eq!(spawn_name(&mut world, MIME, "Боб".into()), "Боб");
    }

    #[test]
    fn the_hop_is_mailed_strange_reagent_while_ian_is_dead() {
        let mut world = world();
        let ian = world
            .spawn((DmMob { path: IAN.into() }, Stat::Conscious))
            .id();
        assert!(mail_goodies(&mut world, HEAD_OF_PERSONNEL).is_empty());
        world.entity_mut(ian).insert(Stat::Dead);
        assert_eq!(
            mail_goodies(&mut world, HEAD_OF_PERSONNEL),
            vec![(STRANGE_REAGENT.to_owned(), 20)]
        );
        assert!(mail_goodies(&mut world, "Clown").is_empty());
    }
}
