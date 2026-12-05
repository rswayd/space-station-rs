//! Random events (server): tg `SSevents` and the round events that act on systems ss13-rs has
//! (`code/modules/events/`), with BandaStation's Russian announcement texts.
//!
//! - [`controller`]: the scheduler, the event lifecycle, forced events.
//! - One file per event family; [`controls`] lists them with tg's control vars (weight,
//!   `earliest_start`, `min_players`, `max_occurrences`).
//! - [`carp_migration`], [`mice_migration`], [`vent_clog`]: spawn basic mobs (`crate::mobs`).
//! - [`anomalies`], [`immovable_rod`], [`wormholes`]: their own objects, moved and processed
//!   by this plugin's systems.
//! - [`mass_hallucination`]: the same hallucination for every human (`crate::hallucination`).
//! - [`radiation_leak`] (a machine pulses radiation until fixed with tools,
//!   `crate::radiation::RadioactiveEmitter`), [`supermatter_surge`]
//!   (`crate::power::supermatter`), [`stray_cargo`] (`crate::cargo::supplypod`),
//!   [`shuttle_loan`] (`crate::cargo::supply`, accepted at a supply console).
//! - Health: [`disease_outbreak`] (`crate::medical::diseases`), [`fake_virus`],
//!   [`heart_attack`] (`crate::medical::organs`), [`brain_trauma`]
//!   (`crate::medical::traumas`).
//! - [`shuttle`]: Shuttle Catastrophe and Shuttle Insurance (`crate::shuttle_catalog`).
//! - [`gravity_blackout`]: the station's gravity generators lose charge
//!   (`crate::power::gravity_generator::blackout`).
//! - [`wisdom_cow`]: a wisdom cow (`crate::mobs::farm`); [`nightshift`]: the station's APCs'
//!   night shift (`crate::power::set_nightshift`).
//! - [`dynamic_tweak`]: one more midround or latejoin ruleset (`crate::antag::midround`).
//! - [`wizard`], [`wizard_extra`], [`wizard_items`], [`rpg_titles`], [`object_rain`],
//!   [`carp_migration`]'s Magicarp: Summon Events' wizard events, only in wizard mode or forced.
//! - [`holidays`]: the holiday calendar (`check_holidays`) and the round start greetings;
//!   [`holiday_events`] spawn only on their holiday.
//!
//! Announcements are tg `priority_announce` from Central Command (`crate::announce`), with the
//! announcer's `ANNOUNCER_*` sound where tg names one, else its random alert sound.

pub mod anomalies;
pub mod aurora_caelus;
pub mod brain_trauma;
pub mod brand_intelligence;
pub mod bureaucratic_error;
pub mod camera_failure;
pub mod carp_migration;
pub mod comms_blackout;
pub mod controller;
pub mod disease_outbreak;
pub mod dynamic_tweak;
pub mod earthquake;
pub mod electrical_storm;
pub mod fake_virus;
pub mod false_alarm;
pub mod gravity_blackout;
pub mod grey_tide;
pub mod grid_check;
pub mod heart_attack;
pub mod holiday_events;
pub mod holidays;
pub mod immovable_rod;
pub mod ion_storm;
pub mod market_crash;
pub mod mass_hallucination;
pub mod meteors;
pub mod mice_migration;
pub mod nightshift;
pub mod object_rain;
pub mod portal_storm;
pub mod processor_overload;
pub mod radiation_leak;
pub mod radiation_storm;
pub mod rpg_titles;
pub mod scrubber_overflow;
pub mod sentience;
pub mod shuttle;
pub mod shuttle_loan;
pub mod space_vines;
pub mod stray_cargo;
pub mod supermatter_surge;
pub mod vent_clog;
pub mod wisdom_cow;
pub mod wizard;
pub mod wizard_extra;
pub mod wizard_items;
pub mod wormholes;

use bevy::prelude::*;
use ss13_shared::TilePos;

pub use controller::{
    EventControl, EventRng, EventState, Events, EventsConfig, RoundEvent, force_event,
};

/// tg `command_name()`: the default sender of `priority_announce`, with `": Сообщение"`.
pub const COMMAND_NAME: &str = "Центральное Командование";

/// tg `priority_announce(text, title)` with no sender override.
pub fn priority_announce(world: &mut World, title: &str, text: &str) {
    crate::announce::Priority::new(text, title).send(world);
}

/// tg `priority_announce(text, title, ANNOUNCER_*)`.
pub fn priority_announce_sound(world: &mut World, title: &str, text: &str, sound: &str) {
    crate::announce::Priority::new(text, title)
        .sound(sound)
        .send(world);
}

/// tg `station_name()`.
pub fn station_name(world: &World) -> String {
    crate::round::station_name(world)
}

/// The type of an area (areas carry it in [`ss13_mapload::DmPower`]).
pub fn area_type(world: &World, area: Entity) -> Option<&str> {
    world
        .get::<ss13_mapload::DmPower>(area)
        .map(|p| p.path.as_str())
}

/// The type of the area at `pos`.
pub fn area_type_at(world: &World, pos: TilePos) -> Option<&str> {
    let area = world.get_resource::<ss13_mapload::Areas>()?.area_at(pos)?;
    area_type(world, area)
}

/// The tiles of `/area/station` areas on station levels, with their area (tg
/// `GLOB.station_turfs`). One scan of the station levels (~65k tiles on MetaStation): for
/// events that pick from them once.
pub fn station_tiles(world: &World) -> Vec<(Entity, TilePos)> {
    let Some(areas) = world.get_resource::<ss13_mapload::Areas>() else {
        return Vec::new();
    };
    let index = world.resource::<ss13_world::SpatialIndex>();
    let mut tiles = Vec::new();
    for z in controller::station_levels(world) {
        let Some((w, h)) = index.level_size(z) else {
            continue;
        };
        for y in 1..=h as i32 {
            for x in 1..=w as i32 {
                let pos = TilePos::new(x, y, z);
                let Some(area) = areas.area_at(pos) else {
                    continue;
                };
                if area_type(world, area)
                    .is_some_and(|p| crate::obj_damage::is_under(p, "/area/station"))
                {
                    tiles.push((area, pos));
                }
            }
        }
    }
    tiles
}

const MINUTE: f64 = 60.0;

/// The ported controls with tg's vars (`code/modules/events/*.dm`; defaults: `earliest_start`
/// 20 minutes, `max_occurrences` 20); BandaStation changes only
/// `/datum/round_event_control/operative` (`min_players = 30`).
pub fn controls() -> Vec<EventControl> {
    let c = |name, weight, earliest_min: f64, min_players, max_occurrences, make| EventControl {
        name,
        weight,
        earliest_start: earliest_min * MINUTE,
        min_players,
        max_occurrences,
        occurrences: 0,
        fakeable: true,
        admin_disabled: false,
        wizard: false,
        holiday: None,
        available: None,
        make,
    };
    let unfakeable = |control: EventControl| EventControl {
        fakeable: false,
        ..control
    };
    let needs = |check: fn(&mut World) -> bool, control: EventControl| EventControl {
        available: Some(check),
        ..control
    };
    let summon = |control: EventControl| EventControl {
        wizard: true,
        ..control
    };
    let on = |holiday: &'static str, control: EventControl| EventControl {
        holiday: Some(holiday),
        ..control
    };
    vec![
        c(grid_check::NAME, 10, 20.0, 0, 3, grid_check::make),
        c(
            electrical_storm::NAME,
            20,
            10.0,
            5,
            20,
            electrical_storm::make,
        ),
        c(comms_blackout::NAME, 30, 20.0, 0, 20, comms_blackout::make),
        needs(
            gravity_blackout::has_station_generator,
            c(
                gravity_blackout::NAME,
                30,
                20.0,
                0,
                20,
                gravity_blackout::make,
            ),
        ),
        c(
            processor_overload::NAME,
            15,
            20.0,
            20,
            20,
            processor_overload::make,
        ),
        c(radiation_storm::NAME, 10, 20.0, 0, 1, radiation_storm::make),
        c(radiation_leak::NAME, 15, 20.0, 0, 3, radiation_leak::make),
        needs(
            supermatter_surge::has_engineers,
            c(
                supermatter_surge::NAME,
                15,
                20.0,
                0,
                1,
                supermatter_surge::make,
            ),
        ),
        c(stray_cargo::NAME, 20, 10.0, 0, 4, stray_cargo::make),
        needs(
            shuttle_loan::available,
            c(shuttle_loan::NAME, 10, 7.0, 0, 3, shuttle_loan::make),
        ),
        c(
            brand_intelligence::NAME,
            5,
            20.0,
            15,
            1,
            brand_intelligence::make,
        ),
        c(market_crash::NAME, 10, 20.0, 0, 20, market_crash::make),
        needs(
            shuttle::catastrophe_available,
            c(
                shuttle::CATASTROPHE,
                10,
                20.0,
                0,
                1,
                shuttle::make_catastrophe,
            ),
        ),
        needs(
            shuttle::insurance_available,
            c(shuttle::INSURANCE, 10, 20.0, 0, 1, shuttle::make_insurance),
        ),
        c(carp_migration::NAME, 15, 10.0, 12, 6, carp_migration::make),
        unfakeable(c(false_alarm::NAME, 20, 20.0, 0, 5, false_alarm::make)),
        c(meteors::WAVE_NORMAL, 4, 25.0, 15, 3, meteors::make_normal),
        c(
            meteors::WAVE_THREATENING,
            5,
            35.0,
            20,
            3,
            meteors::make_threatening,
        ),
        c(
            meteors::WAVE_CATASTROPHIC,
            7,
            45.0,
            25,
            3,
            meteors::make_catastrophic,
        ),
        c(meteors::WAVE_MEATY, 2, 25.0, 15, 1, meteors::make_meaty),
        c(
            meteors::DUST_STORM,
            14,
            15.0,
            15,
            3,
            meteors::make_dust_storm,
        ),
        unfakeable(c(
            meteors::SPACE_DUST,
            200,
            0.0,
            0,
            1000,
            meteors::make_space_dust,
        )),
        unfakeable(c(
            meteors::STRAY_METEOR,
            15,
            20.0,
            15,
            3,
            meteors::make_stray,
        )),
        c(meteors::SANDSTORM, 10, 35.0, 35, 3, meteors::make_sandstorm),
        // Weight 0, `max_occurrences` 0: admin only.
        unfakeable(c(
            meteors::SANDSTORM_CLASSIC,
            0,
            0.0,
            0,
            0,
            meteors::make_sandstorm_classic,
        )),
        unfakeable(c(
            meteors::DARK_MATTEOR,
            0,
            20.0,
            0,
            0,
            meteors::make_dark_matteor,
        )),
        unfakeable(c(
            camera_failure::NAME,
            100,
            20.0,
            0,
            20,
            camera_failure::make,
        )),
        c(grey_tide::NAME, 10, 20.0, 5, 2, grey_tide::make),
        c(ion_storm::NAME, 15, 20.0, 2, 20, ion_storm::make),
        needs(
            earthquake::is_planetary,
            c(earthquake::NAME, 7, 35.0, 20, 3, earthquake::make),
        ),
        needs(
            scrubber_overflow::has_scrubbers,
            c(
                scrubber_overflow::NORMAL,
                10,
                20.0,
                10,
                3,
                scrubber_overflow::make_normal,
            ),
        ),
        needs(
            scrubber_overflow::has_scrubbers,
            c(
                scrubber_overflow::THREATENING,
                4,
                35.0,
                25,
                1,
                scrubber_overflow::make_threatening,
            ),
        ),
        needs(
            scrubber_overflow::has_scrubbers,
            c(
                scrubber_overflow::CATASTROPHIC,
                2,
                45.0,
                35,
                1,
                scrubber_overflow::make_catastrophic,
            ),
        ),
        // Weight 0, `max_occurrences = 0`: admins only.
        needs(
            scrubber_overflow::has_scrubbers,
            c(
                scrubber_overflow::EVERY_VENT,
                0,
                20.0,
                0,
                0,
                scrubber_overflow::make_every_vent,
            ),
        ),
        c(
            bureaucratic_error::NAME,
            5,
            20.0,
            0,
            1,
            bureaucratic_error::make,
        ),
        c(immovable_rod::NAME, 10, 20.0, 15, 5, immovable_rod::make),
        c(wormholes::NAME, 2, 20.0, 2, 3, wormholes::make),
        c(mice_migration::NAME, 10, 20.0, 0, 20, mice_migration::make),
        c(vent_clog::MINOR, 25, 5.0, 0, 20, vent_clog::make_minor),
        c(vent_clog::MAJOR, 12, 10.0, 0, 5, vent_clog::make_major),
        c(
            vent_clog::CRITICAL,
            8,
            25.0,
            15,
            3,
            vent_clog::make_critical,
        ),
        c(vent_clog::STRANGE, 5, 5.0, 0, 2, vent_clog::make_strange),
        c(anomalies::FLUX, 20, 20.0, 10, 5, anomalies::make_flux),
        c(
            anomalies::BLUESPACE,
            15,
            20.0,
            1,
            1,
            anomalies::make_bluespace,
        ),
        c(anomalies::GRAV, 25, 20.0, 1, 5, anomalies::make_grav),
        c(
            anomalies::GRAV_HIGH,
            15,
            20.0,
            1,
            1,
            anomalies::make_grav_high,
        ),
        c(anomalies::PYRO, 20, 20.0, 1, 5, anomalies::make_pyro),
        c(anomalies::VORTEX, 10, 20.0, 20, 2, anomalies::make_vortex),
        c(
            anomalies::HALLUCINATION,
            20,
            20.0,
            10,
            5,
            anomalies::make_hallucination,
        ),
        c(
            anomalies::BIOSCRAMBLER,
            20,
            20.0,
            10,
            5,
            anomalies::make_bioscrambler,
        ),
        c(
            anomalies::DIMENSIONAL,
            20,
            20.0,
            10,
            5,
            anomalies::make_dimensional,
        ),
        c(
            anomalies::ECTOPLASM,
            4,
            20.0,
            30,
            2,
            anomalies::make_ectoplasm,
        ),
        needs(
            anomalies::no_weather_running,
            c(anomalies::WEATHER, 10, 20.0, 0, 2, anomalies::make_weather),
        ),
        needs(
            anomalies::no_weather_running,
            c(
                anomalies::WEATHER_THUNDERING,
                5,
                20.0,
                0,
                1,
                anomalies::make_weather_thundering,
            ),
        ),
        unfakeable(c(
            mass_hallucination::NAME,
            10,
            20.0,
            1,
            2,
            mass_hallucination::make,
        )),
        needs(
            disease_outbreak::has_candidates,
            c(
                disease_outbreak::CLASSIC,
                5,
                20.0,
                10,
                1,
                disease_outbreak::make_classic,
            ),
        ),
        needs(
            disease_outbreak::has_candidates,
            c(
                disease_outbreak::ADVANCED,
                15,
                15.0,
                35,
                1,
                disease_outbreak::make_advanced,
            ),
        ),
        c(fake_virus::NAME, 20, 20.0, 0, 20, fake_virus::make),
        c(sentience::NAME, 10, 20.0, 0, 20, sentience::make),
        c(sentience::NAME_ALL, 0, 20.0, 0, 20, sentience::make_all),
        c(wisdom_cow::NAME, 20, 20.0, 0, 1, wisdom_cow::make),
        c(aurora_caelus::NAME, 1, 5.0, 0, 1, aurora_caelus::make),
        c(
            portal_storm::SYNDICATE,
            2,
            30.0,
            15,
            20,
            portal_storm::make_syndicate,
        ),
        c(
            portal_storm::NARSIE,
            0,
            20.0,
            0,
            0,
            portal_storm::make_narsie,
        ),
        unfakeable(c(space_vines::NAME, 15, 20.0, 10, 3, space_vines::make)),
        // `max_occurrences = 0` without `ENABLE_NIGHT_SHIFTS` (off in BandaStation's config).
        unfakeable(c(nightshift::NAME, 2, 0.5, 0, 0, nightshift::make)),
        needs(
            heart_attack::has_candidates,
            c(heart_attack::NAME, 20, 20.0, 40, 2, heart_attack::make),
        ),
        unfakeable(c(brain_trauma::NAME, 25, 20.0, 13, 20, brain_trauma::make)),
        needs(
            dynamic_tweak::can_run,
            unfakeable(c(dynamic_tweak::NAME, 10, 20.0, 0, 1, dynamic_tweak::make)),
        ),
        // BandaStation `min_players = 30`; the weight grows while the disk is neglected
        // (`crate::antag::nukeop::lone::disk_security`).
        unfakeable(c(
            crate::antag::nukeop::lone::EVENT_NAME,
            0,
            20.0,
            30,
            1,
            crate::antag::nukeop::lone::make,
        )),
        summon(c(wizard::ROBELESS, 2, 0.0, 0, 1, wizard::make_robeless)),
        summon(c(wizard::IMPROVED, 3, 0.0, 0, 4, wizard::make_improved)),
        summon(c(
            wizard::SHUFFLE_PLACES,
            2,
            0.0,
            0,
            5,
            wizard::make_shuffle_places,
        )),
        summon(c(
            wizard::SHUFFLE_NAMES,
            4,
            0.0,
            0,
            5,
            wizard::make_shuffle_names,
        )),
        summon(c(
            wizard::SHUFFLE_MINDS,
            1,
            0.0,
            0,
            3,
            wizard::make_shuffle_minds,
        )),
        summon(c(wizard::BABEL, 3, 0.0, 0, 1, wizard::make_babel)),
        // `NO_SUMMON_GUNS` is off in BandaStation's config.
        summon(c(
            wizard::SUMMON_GUNS,
            1,
            0.0,
            0,
            1,
            wizard::make_summon_guns,
        )),
        summon(c(wizard::LAVA, 2, 0.0, 0, 3, wizard::make_lava)),
        summon(c(wizard::IMPOSTER, 1, 0.0, 0, 1, wizard::make_imposter)),
        summon(c(wizard::RACE_SWAP, 2, 0.0, 0, 5, wizard::make_race_swap)),
        summon(c(wizard::MADNESS, 1, 0.0, 0, 20, wizard::make_madness)),
        // Weight 0: badmin exclusive.
        summon(c(
            wizard::FAKE_EXPLOSION,
            0,
            0.0,
            0,
            1,
            wizard::make_fake_explosion,
        )),
        summon(c(
            wizard::DEPARTMENT_REVOLT,
            0,
            0.0,
            0,
            1,
            wizard::make_department_revolt,
        )),
        needs(
            wizard::petsplosion_can_run,
            summon(c(
                wizard::PETSPLOSION,
                2,
                0.0,
                0,
                1,
                wizard::make_petsplosion,
            )),
        ),
        needs(
            wizard_items::embedding_can_run,
            summon(c(
                wizard_items::EMBEDPOCALYPSE,
                2,
                0.0,
                0,
                1,
                wizard_items::make_embedpocalypse,
            )),
        ),
        needs(
            wizard_items::embedding_can_run,
            summon(c(
                wizard_items::STICKY,
                6,
                0.0,
                0,
                1,
                wizard_items::make_sticky,
            )),
        ),
        summon(c(
            wizard_items::CURSED_ITEMS,
            3,
            0.0,
            0,
            3,
            wizard_items::make_cursed_items,
        )),
        summon(c(
            wizard_items::GREENTEXT,
            4,
            0.0,
            0,
            1,
            wizard_items::make_greentext,
        )),
        summon(c(
            object_rain::ANIMALS,
            2,
            0.0,
            0,
            2,
            object_rain::make_animals,
        )),
        summon(c(
            wizard_extra::SUMMON_MAGIC,
            1,
            0.0,
            0,
            1,
            wizard_extra::make_summon_magic,
        )),
        summon(c(
            wizard_extra::GHOSTS,
            3,
            0.0,
            0,
            1,
            wizard_extra::make_ghosts,
        )),
        summon(c(
            wizard_extra::POSSESSION,
            2,
            0.0,
            0,
            5,
            wizard_extra::make_possession,
        )),
        summon(c(
            wizard_extra::INVINCIBLE,
            3,
            0.0,
            0,
            5,
            wizard_extra::make_invincible,
        )),
        // `blobies` and `identity_spoof` keep the default `earliest_start`.
        summon(c(
            wizard_extra::ZOMBIES,
            3,
            20.0,
            0,
            3,
            wizard_extra::make_zombies,
        )),
        needs(
            wizard_extra::identity_spoof_can_run,
            summon(c(
                wizard_extra::IDENTITY_SPOOF,
                5,
                20.0,
                0,
                1,
                wizard_extra::make_identity_spoof,
            )),
        ),
        summon(c(
            wizard_extra::MAGICAL_RAIN,
            3,
            0.0,
            0,
            5,
            wizard_extra::make_magical_rain,
        )),
        summon(c(
            rpg_titles::RPG_TITLES,
            3,
            0.0,
            0,
            1,
            rpg_titles::make_rpg_titles,
        )),
        summon(c(
            carp_migration::MAGICARP,
            1,
            0.0,
            0,
            1,
            carp_migration::make_magicarp,
        )),
        summon(c(object_rain::FOOD, 2, 0.0, 0, 2, object_rain::make_food)),
        summon(c(object_rain::CASH, 2, 0.0, 0, 2, object_rain::make_cash)),
        summon(c(object_rain::FISH, 2, 0.0, 0, 2, object_rain::make_fish)),
        on(
            holidays::HALLOWEEN,
            c(
                holiday_events::SPOOKY,
                -1,
                0.0,
                0,
                1,
                holiday_events::make_spooky,
            ),
        ),
        on(
            holidays::EASTER,
            c(
                holiday_events::EASTER,
                -1,
                0.0,
                0,
                1,
                holiday_events::make_easter,
            ),
        ),
        on(
            holidays::VALENTINES,
            c(
                holiday_events::VALENTINES,
                -1,
                0.0,
                0,
                1,
                holiday_events::make_valentines,
            ),
        ),
        on(
            holidays::CHRISTMAS,
            c(
                crate::antag::santa::NAME,
                20,
                30.0,
                0,
                1,
                crate::antag::santa::make,
            ),
        ),
        on(
            holidays::EASTER,
            c(
                holiday_events::RABBITS,
                5,
                20.0,
                0,
                10,
                holiday_events::make_rabbits,
            ),
        ),
    ]
}

pub struct EventsServerPlugin;

impl Plugin for EventsServerPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // Items on kudzu (`attacked_by`), an empty hand freeing the tangled.
        app.add_click_handler(ClickPhase::HeldOnTarget, 4495, |w, c| {
            let actor = crate::tools::Actor {
                client: c.client,
                mob: c.mob,
                item: c.held,
            };
            space_vines::attacked_by(w, actor, c.target)
        });
        app.add_click_handler(ClickPhase::EmptyHand, 3175, |w, c| {
            space_vines::attack_hand(w, c.target)
        });
        // tg `analyzer_act` of anomalies and anomaly cores: their frequency and code.
        app.add_click_handler(ClickPhase::HeldOnTarget, 5090, |w, c| {
            c.held
                .is_some_and(|h| anomalies::analyzer_act(w, c.client, h, c.target))
        });
        // The anomaly neutralizer on an anomaly, the anomaly releaser on a core.
        app.add_click_handler(ClickPhase::HeldOnTarget, 1580, |w, c| {
            let actor = crate::tools::Actor {
                client: c.client,
                mob: c.mob,
                item: c.held,
            };
            anomalies::neutralizer_act(w, actor, c.target)
                || anomalies::releaser_act(w, actor, c.target)
        });
        // `/datum/component/meteor_combat`: punching, batting and mining meteors.
        app.add_click_handler(ClickPhase::EmptyHand, 3559, |w, c| {
            meteors::punch(w, c.mob, c.target)
        });
        app.add_click_handler(ClickPhase::HeldOnTarget, 1519, |w, c| {
            c.held
                .is_some_and(|h| meteors::attacked(w, c.client, c.mob, h, c.target))
        });
        // tg `COMSIG_ATOM_TOOL_ACT` of a Radiation Leak's machine: before the machine's own
        // tool acts.
        app.add_click_handler(ClickPhase::HeldOnTarget, 1585, |w, c| {
            !c.modifiers.right
                && radiation_leak::tool_act(
                    w,
                    crate::tools::Actor {
                        client: c.client,
                        mob: c.mob,
                        item: c.held,
                    },
                    c.target,
                )
        });
        wizard_items::build(app);
        app.init_resource::<EventsConfig>()
            .init_resource::<holidays::HolidaysConfig>()
            .init_resource::<anomalies::CoresMade>()
            .init_resource::<grid_check::GridCheckCooldown>()
            .add_observer(meteors::release_cargo)
            .add_systems(Startup, controller::init_events)
            .add_systems(
                Update,
                (
                    controller::events_fire,
                    meteors::move_meteors,
                    meteors::process_meteor_mode,
                    immovable_rod::move_rods,
                    anomalies::process_anomalies,
                    fake_virus::process_fake_viruses,
                    heart_attack::process_heart_attacks,
                    wizard::curse_joiners,
                    wizard::madden_joiners,
                    wizard_extra::anonymize_joiners,
                    rpg_titles::title_joiners,
                    aurora_caelus::process_fades,
                    space_vines::process_vines,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    wormholes::enter_wormholes,
                    anomalies::anomaly_contacts,
                    space_vines::vine_contacts,
                    space_vines::resist_vines,
                )
                    .after(ss13_world::WorldSystems::Movement),
            );
    }
}
