//! More Summon Events wizard events (`code/modules/events/wizard/`), on ported systems:
//!
//! - Summon Magic (`summons.dm`): `summon_magic` with a 10% survivalist chance
//!   (`crate::antag::survivalist`).
//! - G-G-G-Ghosts! (`ghost.dm` `ghost`): `set_observer_default_invisibility(0)`: every ghost,
//!   and every later one ([`crate::ghost::ObserverInvisibility`]), is seen by the living.
//! - Possessing G-G-G-Ghosts! (`ghost.dm` `possession`): every player ghost gets Boo and Possess
//!   (`crate::ghost_verbs::FunVerbs`).
//! - Invincibility (`invincible.dm`): 40 u of adminordrazine in every living human
//!   (`crate::medical::adminordrazine`).
//! - Zombie Outbreak (`blobies.dm`): a blob spore on every dead human's tile, which raises the
//!   corpse (`crate::antag::blob::minions::spawn_wild_spore`).
//! - Mass Identity Spoof (`identity_spoof.dm`, `/datum/anonymous_theme/wizards` of
//!   `admin/verbs/anonymousnames.dm`): the "Меметическая угроза" announcement, then every station
//!   player human is randomized (`randomize_human_normie`), renamed with a wizard name and handed
//!   a random wizard kit; AIs and cyborgs are renamed "Crystallized Knowledge Nexus/Sliver +N".
//!   While the theme stands ([`AnonymousTheme`]) crew joining gets the same, without the kit
//!   (`_job.dm` `GLOB.current_anonymous_theme`), and the event does not run again.
//! - Magical Rain (`magical_rain.dm`, `/datum/weather/particle/rain_storm/wizard`): the wizards
//!   become rain immune ("You feel a magical force giving you resistance to rain!"), then a
//!   station-wide rain of one reagent from `GLOB.wizard_rain_reagents` ([`wizard_rain_reagents`],
//!   built on the first rain) touches every mob under it and random tiles
//!   (`crate::weather::WeatherKind::WizardRain`); when the rain is over the immunity fades.
//!   tg ends the event (and the immunity) on the tick it starts (`end_when = 0`): here it lasts
//!   as long as its rain.
// shortcut: renaming updates the name and the carried ID cards (not PDAs or records); the theme
// is never lifted (no admin verb to end it, so no restoring announcement); the randomized body
// keeps its species features (`randomize_human_normie`'s mutant features are not ported).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use super::controller::{EventRng, EventState, RoundEvent};
use crate::health::Stat;
use crate::human::{AppearancePrefs, FACIAL_HAIR_STYLES, HumanLook};
use crate::server::PlayerMob;
use crate::tools::tell_mob;

pub const SUMMON_MAGIC: &str = "Summon Magic";
pub const GHOSTS: &str = "G-G-G-Ghosts!";
pub const POSSESSION: &str = "Possessing G-G-G-Ghosts!";
pub const INVINCIBLE: &str = "Invincibility";
pub const ZOMBIES: &str = "Zombie Outbreak";
pub const IDENTITY_SPOOF: &str = "Mass Identity Spoof";
pub const MAGICAL_RAIN: &str = "Magical Rain";

/// `/datum/anonymous_theme/wizards/player_extras`' kits.
pub const WIZARD_KITS: [&str; 6] = [
    "/obj/item/storage/box/wizard_kit",
    "/obj/item/storage/box/wizard_kit/red",
    "/obj/item/storage/box/wizard_kit/yellow",
    "/obj/item/storage/box/wizard_kit/magusred",
    "/obj/item/storage/box/wizard_kit/magusblue",
    "/obj/item/storage/box/wizard_kit/black",
];

pub fn make_summon_magic(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(SummonMagic)
}

pub fn make_ghosts(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Ghosts)
}

pub fn make_possession(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Possession)
}

pub fn make_invincible(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Invincible)
}

pub fn make_zombies(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(Zombies)
}

pub fn make_identity_spoof(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(IdentitySpoof)
}

pub fn make_magical_rain(_: &mut World) -> Box<dyn RoundEvent> {
    Box::new(MagicalRain)
}

/// `GLOB.wizard_rain_reagents`, made by the first Magical Rain.
#[derive(Resource, Clone, Debug, Default)]
pub struct WizardRainReagents(pub Vec<String>);

/// The fixed part of `/datum/weather/particle/rain_storm/wizard/New`'s whitelist.
const RAIN_REAGENTS: [&str; 32] = [
    "/datum/reagent/medicine/c2/synthflesh",
    "/datum/reagent/medicine/adminordrazine",
    "/datum/reagent/medicine/strange_reagent",
    "/datum/reagent/toxin/itching_powder",
    "/datum/reagent/toxin/polonium",
    "/datum/reagent/toxin/mutagen",
    "/datum/reagent/toxin/acid",
    "/datum/reagent/toxin/acid/fluacid",
    "/datum/reagent/toxin/acid/nitracid",
    "/datum/reagent/consumable/ethanol/wizz_fizz",
    "/datum/reagent/consumable/condensedcapsaicin",
    "/datum/reagent/consumable/frostoil",
    "/datum/reagent/clf3",
    "/datum/reagent/phlogiston",
    "/datum/reagent/napalm",
    "/datum/reagent/hair_dye",
    "/datum/reagent/barbers_aid",
    "/datum/reagent/baldium",
    "/datum/reagent/mulligan",
    "/datum/reagent/growthserum",
    "/datum/reagent/romerol",
    "/datum/reagent/gondola_mutation_toxin",
    "/datum/reagent/metalgen",
    "/datum/reagent/flightpotion",
    "/datum/reagent/eigenstate",
    "/datum/reagent/magillitis",
    "/datum/reagent/pax",
    "/datum/reagent/gluttonytoxin",
    "/datum/reagent/aslimetoxin",
    "/datum/reagent/blood",
    "/datum/reagent/hauntium",
    "/datum/reagent/copper",
];

/// `pick(subtypesof(root))` (`strict`) or `pick(typesof(root))` among the loaded reagents.
const RAIN_PICKS: [(&str, bool); 17] = [
    ("/datum/reagent/medicine", true),
    ("/datum/reagent/mutationtoxin", true),
    ("/datum/reagent/plantnutriment", true),
    ("/datum/reagent/impurity", true),
    ("/datum/reagent/drug", true),
    ("/datum/reagent/glitter/random", false),
    ("/datum/reagent/uranium", false),
    ("/datum/reagent/luminescent_fluid", false),
    ("/datum/reagent/carpet", false),
    ("/datum/reagent/water", false),
    ("/datum/reagent/fuel", false),
    ("/datum/reagent/colorful_reagent", false),
    ("/datum/reagent/ants", false),
    ("/datum/reagent/lube", false),
    ("/datum/reagent/space_cleaner", false),
    ("/datum/reagent/toxin", true),
    ("/datum/reagent/consumable", true),
];

/// `/obj/machinery/chem_dispenser/drinks/beer::beer_dispensable_reagents`.
const BEER_DISPENSABLE: [&str; 25] = [
    "/datum/reagent/consumable/ethanol/absinthe",
    "/datum/reagent/consumable/ethanol/ale",
    "/datum/reagent/consumable/ethanol/applejack",
    "/datum/reagent/consumable/ethanol/beer",
    "/datum/reagent/consumable/ethanol/coconut_rum",
    "/datum/reagent/consumable/ethanol/cognac",
    "/datum/reagent/consumable/ethanol/creme_de_cacao",
    "/datum/reagent/consumable/ethanol/creme_de_coconut",
    "/datum/reagent/consumable/ethanol/creme_de_menthe",
    "/datum/reagent/consumable/ethanol/curacao",
    "/datum/reagent/consumable/ethanol/gin",
    "/datum/reagent/consumable/ethanol/hcider",
    "/datum/reagent/consumable/ethanol/kahlua",
    "/datum/reagent/consumable/ethanol/beer/maltliquor",
    "/datum/reagent/consumable/ethanol/navy_rum",
    "/datum/reagent/consumable/ethanol/rice_beer",
    "/datum/reagent/consumable/ethanol/rum",
    "/datum/reagent/consumable/ethanol/sake",
    "/datum/reagent/consumable/ethanol/tequila",
    "/datum/reagent/consumable/ethanol/triple_sec",
    "/datum/reagent/consumable/ethanol/vermouth",
    "/datum/reagent/consumable/ethanol/vodka",
    "/datum/reagent/consumable/ethanol/whiskey",
    "/datum/reagent/consumable/ethanol/wine",
    "/datum/reagent/consumable/ethanol/yuyake",
];

struct SummonMagic;

impl RoundEvent for SummonMagic {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        crate::antag::survivalist::summon_magic(world, None, 10.0);
    }
}

/// The player ghosts (`GLOB.player_list` observers), sorted.
fn player_ghosts(world: &mut World) -> Vec<Entity> {
    let mut query = world.query_filtered::<Entity, (With<crate::ghost::Ghost>, With<PlayerMob>)>();
    let mut out: Vec<Entity> = query.iter(world).collect();
    out.sort();
    out
}

/// tg `set_observer_default_invisibility(amount, message)`.
pub fn set_observer_default_invisibility(world: &mut World, amount: u8, message: Option<&str>) {
    for ghost in player_ghosts(world) {
        world
            .entity_mut(ghost)
            .insert(ss13_net::server::Invisibility(amount));
        if let Some(text) = message {
            tell_mob(world, ghost, Span::Warning, text);
        }
    }
    world.insert_resource(crate::ghost::ObserverInvisibility(amount));
}

struct Ghosts;

impl RoundEvent for Ghosts {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        set_observer_default_invisibility(world, 0, Some("You suddenly feel extremely obvious..."));
    }
}

struct Possession;

impl RoundEvent for Possession {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        for ghost in player_ghosts(world) {
            world.entity_mut(ghost).insert(crate::ghost_verbs::FunVerbs);
            tell_mob(
                world,
                ghost,
                Span::Hypnophrase,
                "You suddenly feel a welling of new spooky powers...",
            );
        }
    }
}

/// Every human by its state (`GLOB.alive_mob_list` / `dead_mob_list` humans), sorted.
fn humans(world: &mut World, dead: bool) -> Vec<Entity> {
    let mut query = world.query_filtered::<(Entity, &Stat), With<HumanLook>>();
    let mut out: Vec<Entity> = query
        .iter(world)
        .filter(|(_, stat)| (**stat == Stat::Dead) == dead)
        .map(|(e, _)| e)
        .collect();
    out.sort();
    out
}

struct Invincible;

impl RoundEvent for Invincible {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        for mob in humans(world, false) {
            // "100 ticks of absolute invinciblity (barring gibs)".
            crate::medical::cyberimps::add_blood_reagent(
                world,
                mob,
                crate::medical::ADMINORDRAZINE,
                40.0,
            );
            tell_mob(
                world,
                mob,
                Span::Notice,
                "You feel invincible, nothing can hurt you!",
            );
        }
    }
}

struct Zombies;

impl RoundEvent for Zombies {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        for corpse in humans(world, true) {
            // `H.loc`: a corpse inside something spawns nothing on a tile.
            let Some(&pos) = world.get::<TilePos>(corpse) else {
                continue;
            };
            if world.get::<crate::closets::InCloset>(corpse).is_some() {
                continue;
            }
            crate::antag::blob::minions::spawn_wild_spore(world, pos);
        }
    }
}

/// `GLOB.wizard_rain_reagents`: the fixed reagents, one random type of each family, a regular
/// drink and three random reagents, those loaded; made once, kept for later rains.
pub fn wizard_rain_reagents(world: &mut World) -> Vec<String> {
    if let Some(list) = world.get_resource::<WizardRainReagents>() {
        return list.0.clone();
    }
    let Some(chem) = world
        .get_resource::<crate::chem::Chem>()
        .map(|c| c.0.clone())
    else {
        return Vec::new();
    };
    let all: Vec<&str> = chem.reagents.iter().map(|r| r.path.as_str()).collect();
    let mut picks: Vec<String> = Vec::new();
    for (root, strict) in RAIN_PICKS {
        let family: Vec<&str> = all
            .iter()
            .copied()
            .filter(|p| is_under(p, root) && !(strict && *p == root))
            .collect();
        if let Some(p) = world.resource_mut::<EventRng>().pick(&family) {
            picks.push((*p).to_owned());
        }
    }
    if let Some(p) = world.resource_mut::<EventRng>().pick(&BEER_DISPENSABLE) {
        picks.push((*p).to_owned());
    }
    // `pick(subtypesof(/datum/reagent))` three times.
    let any: Vec<&str> = all
        .iter()
        .copied()
        .filter(|p| *p != "/datum/reagent")
        .collect();
    for _ in 0..3 {
        if let Some(p) = world.resource_mut::<EventRng>().pick(&any) {
            picks.push((*p).to_owned());
        }
    }
    let mut list: Vec<String> = Vec::new();
    for path in RAIN_REAGENTS.iter().map(|p| (*p).to_owned()).chain(picks) {
        if chem.id(&path).is_some() && !list.contains(&path) {
            list.push(path);
        }
    }
    world.insert_resource(WizardRainReagents(list.clone()));
    list
}

/// The living wizards (`IS_WIZARD` of `GLOB.alive_mob_list`), sorted.
fn living_wizards(world: &mut World) -> Vec<Entity> {
    let mut query =
        world.query_filtered::<(Entity, &Stat), With<crate::antag::wizard::server::Wizard>>();
    let mut out: Vec<Entity> = query
        .iter(world)
        .filter(|(_, stat)| **stat != Stat::Dead)
        .map(|(e, _)| e)
        .collect();
    out.sort();
    out
}

struct MagicalRain;

impl RoundEvent for MagicalRain {
    fn setup(&mut self, _: &mut World, ev: &mut EventState) {
        // Until its rain is over ([`RoundEvent::tick`]).
        ev.end_when = u32::MAX;
    }

    fn start(&mut self, world: &mut World, _: &mut EventState) {
        use crate::weather::RainImmune;
        for wizard in living_wizards(world) {
            if world.get::<RainImmune>(wizard).is_some() {
                continue;
            }
            world.entity_mut(wizard).insert(RainImmune);
            tell_mob(
                world,
                wizard,
                Span::Hypnophrase,
                "You feel a magical force giving you resistance to rain!",
            );
        }
        let reagents = wizard_rain_reagents(world);
        let reagent = world.resource_mut::<EventRng>().pick(&reagents).cloned();
        info!("Magical Rain of {reagent:?}");
        crate::weather::run_weather(world, crate::weather::WeatherKind::WizardRain, None);
        if let Some(rain) = world
            .resource_mut::<crate::weather::ActiveWeather>()
            .0
            .last_mut()
        {
            rain.reagent = reagent;
        }
    }

    fn tick(&mut self, world: &mut World, ev: &mut EventState) {
        if !crate::weather::running(world, crate::weather::WeatherKind::WizardRain) {
            ev.end_when = ev.active_for + 1;
        }
    }

    fn end(&mut self, world: &mut World, _: &mut EventState) {
        for wizard in living_wizards(world) {
            if world
                .entity_mut(wizard)
                .take::<crate::weather::RainImmune>()
                .is_some()
            {
                tell_mob(
                    world,
                    wizard,
                    Span::Notice,
                    "You feel your magical resistance to rain fade!",
                );
            }
        }
    }
}

/// `GLOB.current_anonymous_theme` (only the wizards' theme is ported).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct AnonymousTheme;

/// `can_spawn_event`: not while a theme stands.
pub fn identity_spoof_can_run(world: &mut World) -> bool {
    world.get_resource::<AnonymousTheme>().is_none()
}

struct IdentitySpoof;

impl RoundEvent for IdentitySpoof {
    fn start(&mut self, world: &mut World, _: &mut EventState) {
        world.insert_resource(AnonymousTheme);
        super::priority_announce(
            world,
            "Меметическая угроза",
            "Ваша станция попала в зону действия Меметической Угрозы Федерации Волшебников. Ты \
             не туыыы, и ти.. ниеее--- Добро пожаловать в Академию, ученики!",
        );
        // `anonymous_all_players`: station crew humans and silicons with a player.
        let mut query = world.query_filtered::<Entity, (
            With<PlayerMob>,
            With<crate::jobs::PlayerJob>,
            Without<crate::ghost::Ghost>,
        )>();
        let mut players: Vec<Entity> = query.iter(world).collect();
        players.sort();
        for mob in players {
            // tg `return`s after the first silicon, leaving the rest of the crew named.
            anonymize(world, mob, true);
        }
    }
}

/// One player under the theme: a silicon's anonymous AI name, or a human's random body, wizard
/// name and (`extras`) wizard kit.
fn anonymize(world: &mut World, mob: Entity, extras: bool) {
    if world.get::<crate::silicon::Silicon>(mob).is_some() {
        let is_ai = world.get::<crate::silicon::ai::AiCore>(mob).is_some();
        let n = world.resource_mut::<EventRng>().0.range(1, 99);
        let name = format!(
            "Crystallized Knowledge {} +{n}",
            if is_ai { "Nexus" } else { "Sliver" }
        );
        rename(world, mob, name);
        return;
    }
    if world.get::<HumanLook>(mob).is_none() {
        return;
    }
    randomize_human_normie(world, mob);
    let name = crate::antag::wizard::server::random_name(world);
    rename(world, mob, name);
    if extras {
        let Some(&kit) = world.resource_mut::<EventRng>().pick(&WIZARD_KITS) else {
            return;
        };
        if let Some(item) = crate::construction::spawn_detached(world, kit) {
            crate::antag::wizard::server::give(world, mob, item);
        }
    }
}

/// tg `randomize_human_normie` (then `update_dna_identity`): the sex, skin tone, eye and hair
/// colors and the hair and facial hair styles; the species stays.
pub fn randomize_human_normie(world: &mut World, mob: Entity) {
    let seed = world.resource_mut::<EventRng>().0.next_u64();
    let random = AppearancePrefs::random(seed).body();
    let facial = *world
        .resource_mut::<EventRng>()
        .pick(&FACIAL_HAIR_STYLES)
        .expect("facial hair styles");
    let Some(mut look) = world.get::<HumanLook>(mob).cloned() else {
        return;
    };
    // "Sorry enbys but statistically you are not average enough."
    look.female = random.female && look.species.def().sexes;
    look.skin_tone = random.skin_tone;
    look.eye_color = random.eye_color;
    look.eye_color_right = None;
    look.hair_color = random.hair_color;
    look.facial_hair_color = random.hair_color;
    look.hair_style = random.hair_style;
    // `random_facial_hairstyle`: women are shaved.
    look.facial_hair_style = (!look.female).then(|| facial.to_owned());
    if let Some(mut dna) = world.get::<crate::genetics::Dna>(mob).cloned() {
        let rng = &mut world
            .get_resource_or_init::<crate::genetics::GeneticsRng>()
            .0;
        dna.unique_identity = crate::genetics::unique_identity(&look, rng);
        world.entity_mut(mob).insert(dna);
    }
    world.entity_mut(mob).insert(look);
}

/// `fully_replace_character_name(old, new)`: the name, and the carried ID cards registered to the
/// old one.
fn rename(world: &mut World, mob: Entity, name: String) {
    let old = crate::medical::name_of(world, mob);
    for item in crate::antag::objectives::all_contents(world, mob) {
        let Some(mut reg) = world.get_mut::<crate::outfit::IdRegistration>(item) else {
            continue;
        };
        if reg.registered_name != old {
            continue;
        }
        reg.registered_name = name.clone();
        let label = crate::outfit::id_label(&reg.registered_name, &reg.assignment);
        world.entity_mut(item).insert(Name::new(label));
    }
    info!("{mob} ({old}) is anonymized as {name}");
    world.entity_mut(mob).insert(Name::new(name));
}

/// `GLOB.current_anonymous_theme` in `_job.dm`: crew joining while the theme stands is
/// randomized and renamed.
pub(super) fn anonymize_joiners(
    theme: Option<Res<AnonymousTheme>>,
    joined: Query<Entity, Added<crate::jobs::PlayerJob>>,
    mut commands: Commands,
) {
    if theme.is_none() {
        return;
    }
    for mob in &joined {
        commands.queue(move |world: &mut World| anonymize(world, mob, false));
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::message::Messages;
    use ss13_mapload::spawner::Rng;
    use ss13_net::chat::server::SendChat;
    use ss13_net::server::Invisibility;

    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Messages<SendChat>>();
        world.insert_resource(EventRng(Rng::new(7)));
        world
    }

    #[test]
    fn ghosts_become_visible_now_and_later() {
        let mut world = world();
        let client = world.spawn_empty().id();
        let ghost = world
            .spawn((
                crate::ghost::Ghost { body: None },
                PlayerMob { client },
                Invisibility(crate::ghost::INVISIBILITY_OBSERVER),
            ))
            .id();
        set_observer_default_invisibility(&mut world, 0, Some("obvious"));
        assert_eq!(world.get::<Invisibility>(ghost), Some(&Invisibility(0)));
        assert_eq!(
            world.get_resource::<crate::ghost::ObserverInvisibility>(),
            Some(&crate::ghost::ObserverInvisibility(0))
        );
        assert_eq!(world.resource::<Messages<SendChat>>().len(), 1);
    }

    #[test]
    fn the_spoof_renames_the_body_and_its_card() {
        let mut world = world();
        let card = world
            .spawn((
                Name::new("ID-карта «Joe» (Assistant)"),
                crate::outfit::IdRegistration {
                    registered_name: "Joe".into(),
                    assignment: "Assistant".into(),
                    job: "Assistant".into(),
                },
            ))
            .id();
        let mob = world
            .spawn((
                Name::new("Joe"),
                HumanLook::random_assistant(1),
                crate::inventory::Inventory {
                    id: Some(card),
                    ..default()
                },
            ))
            .id();
        anonymize(&mut world, mob, true);
        let name = world.get::<Name>(mob).unwrap().to_string();
        assert_ne!(name, "Joe");
        let reg = world.get::<crate::outfit::IdRegistration>(card).unwrap();
        assert_eq!(reg.registered_name, name);
        assert_eq!(
            world.get::<Name>(card).unwrap().as_str(),
            crate::outfit::id_label(&name, "Assistant")
        );
        let look = world.get::<HumanLook>(mob).unwrap();
        assert!(
            !look.female || look.facial_hair_style.is_none(),
            "women are shaved"
        );

        let borg = world.spawn((Name::new("R2"), crate::silicon::Silicon)).id();
        anonymize(&mut world, borg, true);
        assert!(
            world
                .get::<Name>(borg)
                .unwrap()
                .as_str()
                .starts_with("Crystallized Knowledge Sliver +")
        );
    }
}
