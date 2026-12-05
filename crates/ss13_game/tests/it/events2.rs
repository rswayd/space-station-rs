//! Random events of the second wave (`ss13_game::events`) on the power fixture room
//! (`super::power`) without clients: Grey Tide, Camera Failure, Bureaucratic Error, the
//! Immovable Rod, Wormholes, the Ventilation Clog's vent pick and the anomalies.

use bevy::prelude::*;
use ss13_game::doors::{Door, DoorState};
use ss13_game::events::anomalies::{Anomaly, AnomalyKind, spawn_anomaly};
use ss13_game::events::controller::{EventRng, fire};
use ss13_game::events::wormholes::{Wormhole, spawn_wormhole, teleport};
use ss13_game::events::{Events, force_event};
use ss13_game::health::{Health, Stat};
use ss13_game::jobs::Jobs;
use ss13_game::power::model::{CHANNEL_AUTO_ON, CHANNEL_OFF};
use ss13_game::power::{Apc, Channel};
use ss13_game::silicon::cameras::Camera;
use ss13_game::status_effects::{Incap, StatusEffects};
use ss13_game::testing::{self, fixture_map, steps};
use ss13_mapload::DmItem;
use ss13_mapload::jobs::{Job, JobsData};
use ss13_mapload::spawner::Rng;
use ss13_shared::TilePos;
use ss13_world::SpatialIndex;

const APC: TilePos = TilePos::new(7, 5, 1);
const DOOR: TilePos = TilePos::new(5, 3, 1);

fn server(test: &str) -> App {
    let assets = super::power::fixture_assets(&format!("events2_{test}"));
    let mut app = testing::server_app(fixture_map(&assets, &["map.dmm"]), |_| {});
    app.update();
    app
}

fn run(app: &mut App, secs: f64) {
    for _ in 0..steps(secs) {
        app.update();
    }
}

fn find<T: Component>(app: &mut App, pos: TilePos) -> Entity {
    let world = app.world();
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .find(|&e| world.get::<T>(e).is_some())
        .unwrap()
}

fn mob(app: &mut App, pos: TilePos) -> Entity {
    app.world_mut()
        .spawn((pos, Health::default(), Stat::Conscious))
        .id()
}

/// Grey Tide's end (`COMSIG_GLOB_GREY_TIDE`): nothing outside the struck departments; in them
/// the powered airlock opens and is bolted, the APC turns its lighting off.
#[test]
fn grey_tide_opens_and_bolts_airlocks_and_darkens_lights() {
    let mut app = server("grey_tide");
    run(&mut app, 3.0);
    let (door, apc) = (find::<Door>(&mut app, DOOR), find::<Apc>(&mut app, APC));
    let light = Channel::Light as usize;
    assert_eq!(
        app.world().get::<Apc>(apc).unwrap().channels[light],
        CHANNEL_AUTO_ON
    );

    ss13_game::events::grey_tide::grey_tide(app.world_mut(), &["/area/station/command"]);
    let d = app.world().get::<Door>(door).unwrap();
    assert!(
        !d.locked && d.state == DoorState::Closed,
        "another department"
    );

    ss13_game::events::grey_tide::grey_tide(app.world_mut(), &["/area/station"]);
    let d = app.world().get::<Door>(door).unwrap();
    assert!(d.locked, "bolted");
    assert!(
        matches!(d.state, DoorState::Opening { .. } | DoorState::Open),
        "{:?}",
        d.state
    );
    assert_eq!(
        app.world().get::<Apc>(apc).unwrap().channels[light],
        CHANNEL_OFF
    );
    run(&mut app, 2.0);
    let d = app.world().get::<Door>(door).unwrap();
    assert_eq!(d.state, DoorState::Open, "bolted open: it stays open");
}

/// Camera Failure: the first pick always goes dark; a camera off the station network never
/// does (picking it costs no iteration, so the station camera is still reached).
#[test]
fn camera_failure_turns_off_station_cameras() {
    let mut app = server("cameras");
    for seed in 0..20 {
        let world = app.world_mut();
        let mut camera = |network: &str, x| {
            world
                .spawn((
                    TilePos::new(x, 2, 1),
                    Camera {
                        c_tag: network.into(),
                        network: vec![network.into()],
                        view_range: 7,
                        enabled: true,
                    },
                ))
                .id()
        };
        let station = camera("ss13", 3);
        let other = camera("minisat", 4);
        world.insert_resource(EventRng(Rng::new(seed)));
        let off = ss13_game::events::camera_failure::fail_cameras(world);
        assert_eq!(off, vec![station], "seed {seed}");
        assert!(!world.get::<Camera>(station).unwrap().enabled);
        assert!(world.get::<Camera>(other).unwrap().enabled);
        world.despawn(station);
        world.despawn(other);
    }
}

/// Bureaucratic Error: the overflow role and the AI never change; otherwise either one job is
/// the only one open (unlimited) or each moves by -2..+4 slots, not below 0. Both outcomes
/// come up over 100 rolls.
#[test]
fn bureaucratic_error_shuffles_slots() {
    let job = |path: &str, title: &str, total| Job {
        path: path.into(),
        title: title.into(),
        total_positions: total,
        spawn_positions: total,
        ..default()
    };
    let data = JobsData {
        jobs: vec![
            job("/datum/job/assistant", "Assistant", -1),
            job("/datum/job/ai", "AI", 1),
            job("/datum/job/station_engineer", "Station Engineer", 5),
            job("/datum/job/janitor", "Janitor", 1),
            job("/datum/job/chemist", "Chemist", 0),
        ],
        ..default()
    };
    let (mut overflow, mut shuffled) = (0, 0);
    for seed in 0..100 {
        let mut jobs = Jobs::new(data.clone(), 1);
        let mut rng = EventRng(Rng::new(seed));
        ss13_game::events::bureaucratic_error::shuffle_slots(&mut jobs, &mut rng);
        let totals: Vec<i32> = jobs.data.jobs.iter().map(|j| j.total_positions).collect();
        assert_eq!(totals[0], -1, "the overflow role");
        assert_eq!(totals[1], 1, "the AI");
        let rest = &totals[2..];
        if rest.contains(&-1) {
            overflow += 1;
            assert_eq!(rest.iter().filter(|&&t| t == -1).count(), 1, "{rest:?}");
            assert!(rest.iter().all(|&t| t == -1 || t == 0), "{rest:?}");
        } else {
            shuffled += 1;
            for (&after, before) in rest.iter().zip([5, 1, 0]) {
                assert!(
                    after >= (before - 2).max(0) && after <= before + 4,
                    "{before} -> {after}"
                );
            }
        }
    }
    assert!(overflow > 10 && shuffled > 40, "{overflow} / {shuffled}");
}

/// An immovable rod through the room's middle row: it smashes the airlock in its way,
/// penetrates the mob on its line (at least the 100 brute over the body) and is gone at its
/// destination.
#[test]
fn immovable_rod_goes_through_everything() {
    let mut app = server("rod");
    let door = find::<Door>(&mut app, DOOR);
    let victim = mob(&mut app, TilePos::new(8, 3, 1));
    let rod = ss13_game::events::immovable_rod::spawn_rod(
        app.world_mut(),
        TilePos::new(1, 3, 1),
        TilePos::new(12, 3, 1),
    );
    run(&mut app, 3.0);
    let world = app.world();
    assert!(world.get_entity(rod).is_err(), "gone at its destination");
    assert!(
        world.get::<Door>(door).is_none(),
        "the airlock is destroyed"
    );
    let brute = world.get::<Health>(victim).unwrap().brute;
    assert!(brute >= 100.0, "penetrated: {brute} brute");
}

/// A bump into a wormhole lands next to one of the wormholes on a free tile; the event puts
/// 400 of them on the room's floors and removes them all when it ends.
#[test]
fn wormholes_teleport_and_vanish() {
    let mut app = server("wormholes");
    let holes = [TilePos::new(9, 2, 1), TilePos::new(10, 4, 1)];
    for pos in holes {
        spawn_wormhole(app.world_mut(), pos);
    }
    let walker = mob(&mut app, TilePos::new(3, 2, 1));
    assert!(teleport(app.world_mut(), walker));
    let at = *app.world().get::<TilePos>(walker).unwrap();
    assert!(
        holes
            .iter()
            .any(|h| (h.x - at.x).abs() <= 1 && (h.y - at.y).abs() <= 1),
        "{at:?}"
    );
    assert!(!holes.contains(&at), "not onto a (dense) wormhole");
    let mut q = app.world_mut().query_filtered::<Entity, With<Wormhole>>();
    let placed: Vec<Entity> = q.iter(app.world()).collect();
    for hole in placed {
        app.world_mut().despawn(hole);
    }

    let world = app.world_mut();
    world.resource_mut::<Events>().scheduled = f64::MAX;
    force_event(world, ss13_game::events::wormholes::NAME, Some(false)).unwrap();
    let mut most = 0;
    for _ in 0..90 {
        fire(world);
        let mut q = world.query_filtered::<Entity, With<Wormhole>>();
        most = most.max(q.iter(world).count());
    }
    assert_eq!(most, 400);
    let mut q = world.query_filtered::<Entity, With<Wormhole>>();
    assert_eq!(q.iter(world).count(), 0, "closed when the event ends");
    assert_eq!(world.resource::<Events>().running().count(), 0);
}

/// The Ventilation Clog needs an unwelded station vent: with one the event runs, with it
/// welded the event dies in `setup`.
#[test]
fn vent_clog_needs_an_open_vent() {
    use ss13_game::atmos_machinery::VentPump;
    use ss13_game::events::vent_clog::MINOR;
    let mut app = server("vent_clog");
    let world = app.world_mut();
    world.resource_mut::<Events>().scheduled = f64::MAX;
    let vent = world
        .spawn((
            TilePos::new(9, 2, 1),
            VentPump {
                on: true,
                releasing: true,
                pressure_checks: 1,
                external_pressure_bound: 101.325,
                internal_pressure_bound: 0.0,
                welded: false,
                area: None,
                overclocked: false,
            },
        ))
        .id();
    fn clogs(world: &World) -> usize {
        world
            .resource::<Events>()
            .running()
            .filter(|&n| n == MINOR)
            .count()
    }
    force_event(world, MINOR, Some(false)).unwrap();
    assert_eq!(clogs(world), 1);
    world.get_mut::<VentPump>(vent).unwrap().welded = true;
    force_event(world, MINOR, Some(false)).unwrap();
    assert_eq!(clogs(world), 1, "no open vent: killed");
}

/// A gravitational anomaly (held in place, `move_chance = 0`) knocks down the mob standing on
/// it and pulls a loose item a step closer; a flux anomaly past its lifespan detonates and is
/// gone.
#[test]
fn anomalies_pull_knock_down_and_detonate() {
    let mut app = server("anomalies");
    let at = TilePos::new(8, 2, 1);
    let world = app.world_mut();
    let grav = spawn_anomaly(world, AnomalyKind::Grav, at, None);
    world.get_mut::<Anomaly>(grav).unwrap().move_chance = 0.0;
    let item = world
        .spawn((
            TilePos::new(11, 2, 1),
            DmItem {
                path: "/obj/item/test".into(),
                ..default()
            },
        ))
        .id();
    let victim = mob(&mut app, at);
    let flux = spawn_anomaly(
        app.world_mut(),
        AnomalyKind::Flux,
        TilePos::new(3, 4, 1),
        None,
    );
    app.world_mut().get_mut::<Anomaly>(flux).unwrap().death_time = 0.0;

    run(&mut app, 2.5);
    let world = app.world();
    let knocked = world
        .get::<StatusEffects>(victim)
        .map_or(0.0, |e| e.remaining(Incap::Knockdown));
    assert!(knocked > 0.0, "knocked down");
    assert_eq!(
        *world.get::<TilePos>(item).unwrap(),
        TilePos::new(10, 2, 1),
        "pulled a step"
    );
    assert!(world.get_entity(flux).is_err(), "detonated");
    assert!(world.get_entity(grav).is_ok());
}

/// A signal on another code leaves an anomaly alone; its core's frequency and code neutralize
/// it and count a core of its type for the round (`anomalyNeutralize`); a decoy has no core.
#[test]
fn signaller_neutralizes_anomaly() {
    use ss13_game::events::anomalies::{CoresMade, signal_received};
    let mut app = server("neutralize");
    let world = app.world_mut();
    let grav = spawn_anomaly(world, AnomalyKind::Grav, TilePos::new(8, 2, 1), None);
    world.get_mut::<Anomaly>(grav).unwrap().move_chance = 0.0;
    let core = world.get::<Anomaly>(grav).unwrap().core.expect("a core");
    assert_eq!(core.frequency % 2, 1, "odd free frequency");
    assert!((1201..=1599).contains(&core.frequency));
    assert!((1..=100).contains(&core.code));

    signal_received(world, core.frequency, core.code % 100 + 1, None);
    assert!(world.get_entity(grav).is_ok(), "wrong code");
    // Out of a low-range signaller's reach.
    signal_received(
        world,
        core.frequency,
        core.code,
        Some((TilePos::new(30, 30, 1), 5)),
    );
    assert!(world.get_entity(grav).is_ok(), "out of range");
    signal_received(world, core.frequency, core.code, None);
    assert!(world.get_entity(grav).is_err(), "neutralized");
    assert_eq!(
        world.resource::<CoresMade>().0.get(&AnomalyKind::Grav),
        Some(&1)
    );
}

/// The anomaly neutralizer neutralizes an anomaly (a core of its type counts for the round)
/// and burns out, leaving a decoy alone; the anomaly releaser turns a core into a stable
/// anomaly of its type that outlives its lifespan, and only once.
#[test]
fn neutralizer_and_releaser() {
    use ss13_game::construction::Job as DoJob;
    use ss13_game::events::anomalies::{
        CoresMade, ReleaserUsed, complete_release, neutralizer_act,
    };
    use ss13_game::tools::{Actor, DoAfter};
    let mut app = server("neutralizer");
    let user = mob(&mut app, TilePos::new(7, 2, 1));
    let world = app.world_mut();
    let item = |world: &mut World, path: &str, pos: Option<TilePos>| {
        let e = world
            .spawn(DmItem {
                path: path.into(),
                ..default()
            })
            .id();
        if let Some(pos) = pos {
            world.entity_mut(e).insert(pos);
        }
        e
    };
    let pyro = spawn_anomaly(world, AnomalyKind::Pyro, TilePos::new(8, 2, 1), None);
    let tool = item(world, "/obj/item/anomaly_neutralizer", None);
    let actor = Actor {
        client: user,
        mob: user,
        item: Some(tool),
    };
    let other = item(world, "/obj/item/test", None);
    assert!(!neutralizer_act(
        world,
        Actor {
            item: Some(other),
            ..actor
        },
        pyro
    ));
    assert!(neutralizer_act(world, actor, pyro));
    assert!(world.get_entity(pyro).is_err(), "neutralized");
    assert!(world.get_entity(tool).is_err(), "burnt out");
    assert_eq!(
        world.resource::<CoresMade>().0.get(&AnomalyKind::Pyro),
        Some(&1)
    );

    let at = TilePos::new(3, 4, 1);
    let core = item(world, "/obj/item/assembly/signaler/anomaly/pyro", Some(at));
    let releaser = item(world, "/obj/item/anomaly_releaser", None);
    let action = |target: Entity| DoAfter {
        client: user,
        target,
        target_pos: at,
        user_pos: TilePos::new(7, 2, 1),
        item: Some(releaser),
        amount: 0,
        ends_at: 0.0,
        job: DoJob::AnomalyRelease,
    };
    complete_release(world, &action(core));
    assert!(world.get_entity(core).is_err(), "core used up");
    assert!(world.get::<ReleaserUsed>(releaser).is_some());
    let released: Vec<Entity> = world
        .query_filtered::<Entity, With<Anomaly>>()
        .iter(world)
        .collect();
    assert_eq!(released.len(), 1);
    let anomaly = released[0];
    {
        let a = world.get::<Anomaly>(anomaly).unwrap();
        assert_eq!(a.kind, AnomalyKind::Pyro);
        assert!(a.immortal && a.core.is_some(), "stable, with a fresh core");
    }
    world.get_mut::<Anomaly>(anomaly).unwrap().death_time = 0.0;
    let second = item(world, "/obj/item/assembly/signaler/anomaly/grav", Some(at));
    complete_release(world, &action(second));
    assert!(
        world.get_entity(second).is_ok(),
        "a used releaser does nothing"
    );

    run(&mut app, 2.5);
    assert!(app.world().get_entity(anomaly).is_ok(), "immortal");
}

/// Radiation Leak: a dense powered station machine starts pulsing radiation with the fixing
/// methods on examine; once its leak is fixed (the repair's end removes `RadiationLeak`), the
/// event ends on its next fire and the emitter is gone.
#[test]
fn radiation_leak_emits_until_fixed() {
    use ss13_game::events::radiation_leak::{NAME, RadiationLeak};
    use ss13_game::radiation::RadioactiveEmitter;
    let mut app = server("radiation_leak");
    let world = app.world_mut();
    world.resource_mut::<Events>().scheduled = f64::MAX;
    world.spawn((
        TilePos::new(9, 2, 1),
        ss13_mapload::DmPower {
            path: "/obj/machinery/leaky".into(),
            use_power: 1.0,
            ..default()
        },
        ss13_world::Density,
    ));
    force_event(world, NAME, Some(false)).unwrap();
    // `start_when = 1`: the second fire starts it.
    fire(world);
    fire(world);
    let leaking: Vec<Entity> = world
        .query_filtered::<Entity, (With<RadiationLeak>, With<RadioactiveEmitter>)>()
        .iter(world)
        .collect();
    assert_eq!(leaking.len(), 1);
    let machine = leaking[0];
    let tools = world.get::<RadiationLeak>(machine).unwrap().tools.clone();
    assert!((1..=3).contains(&tools.len()));
    assert!(
        world
            .get::<RadioactiveEmitter>(machine)
            .unwrap()
            .examine_text
            .as_deref()
            .is_some_and(|t| t.contains("Оно испускает зеленый газ"))
    );
    world.entity_mut(machine).remove::<RadiationLeak>();
    fire(world);
    assert!(world.get::<RadioactiveEmitter>(machine).is_none());
    assert_eq!(
        world
            .resource::<Events>()
            .running()
            .filter(|&n| n == NAME)
            .count(),
        0
    );
}

fn organ_set(app: &App, mob: Entity) -> Vec<Entity> {
    let mut organs: Vec<Entity> = app
        .world()
        .get::<ss13_game::medical::organs::Organs>(mob)
        .map(|o| o.iter().collect())
        .unwrap_or_default();
    organs.sort();
    organs
}

/// A bioscrambler pulses on its first process: a carbon within 2 tiles gets one of its organs
/// swapped for another species' (the old one is gone); one 3 tiles away keeps them.
#[test]
fn bioscrambler_swaps_an_organ() {
    let mut app = server("bioscrambler");
    let near = mob(&mut app, TilePos::new(9, 2, 1));
    let far = mob(&mut app, TilePos::new(11, 2, 1));
    app.update();
    let (near_before, far_before) = (organ_set(&app, near), organ_set(&app, far));
    assert!(!near_before.is_empty(), "carbons get organs");
    let anomaly = spawn_anomaly(
        app.world_mut(),
        AnomalyKind::Bioscrambler,
        TilePos::new(8, 2, 1),
        None,
    );
    app.world_mut()
        .get_mut::<Anomaly>(anomaly)
        .unwrap()
        .move_chance = 0.0;
    run(&mut app, 2.5);
    let after = organ_set(&app, near);
    assert_ne!(after, near_before, "an organ was replaced");
    assert_eq!(after.len(), near_before.len(), "one for one");
    assert_eq!(organ_set(&app, far), far_before, "out of range");
}

/// A dimensional anomaly takes one turf of its spiral per process; with no turfs left it
/// relocates while it has teleports, then it is gone.
#[test]
fn dimensional_transmutes_then_relocates_and_ends() {
    use ss13_game::events::anomalies::exotic::{Dimensional, prepare_area};
    let mut app = server("dimensional");
    let at = TilePos::new(8, 2, 1);
    let e = spawn_anomaly(app.world_mut(), AnomalyKind::Dimensional, at, None);
    prepare_area(app.world_mut(), e, Some(6));
    let queued = app.world().get::<Dimensional>(e).unwrap().targets.len();
    assert!(queued > 0, "floors around");
    assert_eq!(app.world().get::<Dimensional>(e).unwrap().targets[0], at);
    run(&mut app, 2.5);
    assert_eq!(
        app.world().get::<Dimensional>(e).unwrap().targets.len(),
        queued - 1
    );
    {
        let mut d = app.world_mut().get_mut::<Dimensional>(e).unwrap();
        d.targets.clear();
        d.teleports_left = 1;
    }
    run(&mut app, 2.0);
    let d = app.world().get::<Dimensional>(e).unwrap();
    assert_eq!(d.teleports_left, 0, "relocated once");
    assert!(d.theme.is_some());
    app.world_mut()
        .get_mut::<Dimensional>(e)
        .unwrap()
        .targets
        .clear();
    run(&mut app, 2.0);
    assert!(app.world().get_entity(e).is_err(), "out of teleports");
}

/// An ectoplasm anomaly detonating at 50% power opens a ghost portal that closes after two
/// minutes; under 10% it leaves nothing.
#[test]
fn ectoplasm_portal_by_power() {
    use ss13_game::events::anomalies::exotic::{Ectoplasm, GhostPortal};
    let mut app = server("ectoplasm");
    let world = app.world_mut();
    let strong = spawn_anomaly(world, AnomalyKind::Ectoplasm, TilePos::new(8, 2, 1), None);
    let weak = spawn_anomaly(world, AnomalyKind::Ectoplasm, TilePos::new(3, 4, 1), None);
    for (e, power) in [(strong, 60.0), (weak, 5.0)] {
        world.entity_mut(e).insert(Ectoplasm {
            power,
            orbiting: 0,
            override_ghosts: true,
        });
        world.get_mut::<Anomaly>(e).unwrap().death_time = 0.0;
    }
    run(&mut app, 2.5);
    let world = app.world_mut();
    assert!(world.get_entity(strong).is_err() && world.get_entity(weak).is_err());
    let portals: Vec<TilePos> = world
        .query_filtered::<&TilePos, With<GhostPortal>>()
        .iter(world)
        .copied()
        .collect();
    assert_eq!(portals, vec![TilePos::new(8, 2, 1)]);
    run(&mut app, 121.0);
    let world = app.world_mut();
    assert_eq!(
        world
            .query_filtered::<(), With<GhostPortal>>()
            .iter(world)
            .count(),
        0,
        "closed"
    );
}

/// The anomaly refinery takes a raw core and a two-tank valve; a tank rupturing inside it is
/// cancelled (no blast, no gas) and judged: under the required light radius the core stays raw,
/// at it the raw core becomes a finished core of its type counted for the round; the test ends
/// 10 s after it started, dropping both out.
#[test]
fn anomaly_refinery_compresses_a_raw_core() {
    use ss13_game::assemblies::ttv::Valve;
    use ss13_game::events::anomalies::CoresMade;
    use ss13_game::internals::TankAir;
    use ss13_game::science::anomaly_refinery::{
        REFINERY, Refinery, internal_explosion, item_interaction, required_radius, start_test,
    };
    use ss13_game::storage::StoredIn;
    use ss13_mapload::DmObj;
    let mut app = server("refinery");
    let user = mob(&mut app, TilePos::new(7, 2, 1));
    let world = app.world_mut();
    let at = TilePos::new(8, 2, 1);
    let refinery = world
        .spawn((
            at,
            DmObj {
                path: REFINERY.into(),
                anchored: true,
                ..default()
            },
        ))
        .id();
    let item = |world: &mut World, path: &str| {
        world
            .spawn(DmItem {
                path: path.into(),
                ..default()
            })
            .id()
    };
    let raw = item(world, "/obj/item/raw_anomaly_core/grav");
    assert_eq!(required_radius(world, raw), Some(4));
    let valve = item(world, "/obj/item/transfer_valve");
    let tank = |world: &mut World| {
        let t = item(world, "/obj/item/tank/internals/plasma");
        world.entity_mut(t).insert((
            TankAir {
                air: Default::default(),
                volume: 70.0,
                distribute_pressure: 0.0,
            },
            StoredIn(valve),
        ));
        t
    };
    let (one, two) = (tank(world), tank(world));
    world.entity_mut(valve).insert(Valve {
        tank_one: Some(one),
        tank_two: Some(two),
        ..Valve::default()
    });
    assert!(item_interaction(world, user, user, raw, refinery));
    assert!(item_interaction(world, user, user, valve, refinery));
    let r = world.get::<Refinery>(refinery).unwrap();
    assert_eq!((r.core, r.bomb), (Some(raw), Some(valve)));

    start_test(world, refinery);
    assert!(world.get::<Refinery>(refinery).unwrap().active);
    // A weak rupture: light radius 1.
    assert!(internal_explosion(world, two, 1.0));
    assert!(world.get_entity(raw).is_ok(), "still raw");
    assert!(
        world
            .get::<Refinery>(refinery)
            .unwrap()
            .test_status
            .is_some(),
        "failure noted"
    );
    // A clean second test with a strong one: light radius 10.
    world.get_mut::<Refinery>(refinery).unwrap().test_status = None;
    assert!(internal_explosion(world, two, 50.0));
    assert!(world.get_entity(raw).is_err(), "compressed");
    let core = world
        .get::<Refinery>(refinery)
        .unwrap()
        .core
        .expect("a core");
    assert_eq!(
        world.get::<DmItem>(core).unwrap().path,
        "/obj/item/assembly/signaler/anomaly/grav"
    );
    assert_eq!(
        world.resource::<CoresMade>().0.get(&AnomalyKind::Grav),
        Some(&1)
    );
    // Not a refinery's tank: no cancel.
    let loose = item(world, "/obj/item/tank/internals/plasma");
    assert!(!internal_explosion(world, loose, 50.0));

    run(&mut app, 11.0);
    let world = app.world();
    let r = world.get::<Refinery>(refinery).unwrap();
    assert!(!r.active && r.core.is_none() && r.bomb.is_none(), "ended");
    assert_eq!(world.get::<TilePos>(core), Some(&at), "dropped out");
}

/// An anomaly-locked MOD module triggers only with its core: a gravitational core goes into
/// kinesis (a bluespace one is not its), and comes back out; a prototype starts with a core it
/// never gives up.
#[test]
fn anomaly_locked_module_needs_its_core() {
    use ss13_game::modsuit::anomalock::{
        AnomalyLock, complete_removal, item_interaction, lock, may_trigger,
    };
    use ss13_game::tools::Actor;
    let mut app = server("anomalock");
    let user = mob(&mut app, TilePos::new(7, 2, 1));
    let world = app.world_mut();
    let item = |world: &mut World, path: &str| {
        world
            .spawn(DmItem {
                path: path.into(),
                ..default()
            })
            .id()
    };
    let module = item(world, "/obj/item/mod/module/anomaly_locked/kinesis");
    assert!(!may_trigger(world, module, Some(user)), "no core");
    let actor = |held| Actor {
        client: user,
        mob: user,
        item: Some(held),
    };
    let wrong = item(world, "/obj/item/assembly/signaler/anomaly/bluespace");
    assert!(!item_interaction(world, actor(wrong), module));
    let core = item(world, "/obj/item/assembly/signaler/anomaly/grav");
    assert!(item_interaction(world, actor(core), module));
    assert_eq!(world.get::<AnomalyLock>(module).unwrap().core, Some(core));
    assert!(may_trigger(world, module, Some(user)));
    let other = item(world, "/obj/item/assembly/signaler/anomaly/grav");
    assert!(
        item_interaction(world, actor(other), module),
        "already has one"
    );
    assert_eq!(world.get::<AnomalyLock>(module).unwrap().core, Some(core));
    complete_removal(world, user, user, module);
    assert_eq!(world.get::<AnomalyLock>(module).unwrap().core, None);
    assert_eq!(
        world.get::<TilePos>(core),
        Some(&TilePos::new(7, 2, 1)),
        "out"
    );

    let prototype = item(
        world,
        "/obj/item/mod/module/anomaly_locked/kinesis/prototype",
    );
    let (_, l) = lock(world, prototype).unwrap();
    let built = l.core.expect("prebuilt");
    assert!(may_trigger(world, prototype, None));
    complete_removal(world, user, user, prototype);
    assert_eq!(
        world.get::<AnomalyLock>(prototype).unwrap().core,
        Some(built),
        "not removable"
    );
}

/// A weather anomaly starts a storm over its area (telegraphing a fifth of its 300 s life, with
/// it as the source); neutralizing it winds the storm down. A thunderbolt shocks who stands
/// where it strikes.
#[test]
fn weather_anomaly_storm_winds_down_when_neutralized() {
    use ss13_game::events::anomalies::exotic::WeatherAnomaly;
    use ss13_game::events::anomalies::{neutralize, spawn_weather};
    use ss13_game::weather::{ActiveWeather, Stage, WeatherKind, thunder_act_turf};
    let mut app = server("weather_anomaly");
    let at = TilePos::new(8, 2, 1);
    let world = app.world_mut();
    let e = spawn_weather(world, at, None, true);
    assert_eq!(
        world.get::<WeatherAnomaly>(e).map(|w| w.weather),
        Some(WeatherKind::RainStorm),
        "the thundering kind rains"
    );
    {
        let active = &world.resource::<ActiveWeather>().0;
        assert_eq!(active.len(), 1);
        let w = &active[0];
        assert_eq!((w.source, w.stage), (Some(e), Stage::Telegraph));
        assert!(!w.areas.is_empty() && !w.tiles.is_empty());
        assert!(w.thunder_chance > 0.0);
        assert!((w.end_duration - 20.0).abs() < 0.5);
    }
    neutralize(world, e);
    assert_eq!(
        world.resource::<ActiveWeather>().0[0].stage,
        Stage::WindDown
    );

    let victim = mob(&mut app, TilePos::new(9, 2, 1));
    let before = app.world().get::<Health>(victim).unwrap().clone();
    thunder_act_turf(app.world_mut(), TilePos::new(9, 2, 1));
    assert_ne!(
        *app.world().get::<Health>(victim).unwrap(),
        before,
        "struck"
    );
}

/// A neutralized anomaly leaves a puff of bad smoke; a devastating blast deletes an anomaly, a
/// lighter one does not; anomalies glow; a pulsed pyroclastic core lights fires around itself.
/// On the grenades fixture (it has the smoke and the air).
#[test]
fn anomaly_smoke_blast_light_and_pyro_core() {
    use ss13_game::assemblies::server::activate;
    use ss13_game::effects::smoke::{Smoke, SmokeKind};
    use ss13_game::events::anomalies::neutralize;
    use ss13_game::explosions::Severity;
    use ss13_game::explosions::ex_act::ex_act_movable;
    let mut app = super::grenades::server("anomaly_smoke");
    let world = app.world_mut();
    let at = TilePos::new(8, 5, 1);
    let grav = spawn_anomaly(world, AnomalyKind::Grav, at, None);
    let light = world
        .get::<ss13_shared::Optics>(grav)
        .and_then(|o| o.light)
        .expect("a light");
    assert_eq!(light.range, 3.0);
    neutralize(world, grav);
    world.flush();
    let smoke = world
        .resource::<SpatialIndex>()
        .on_tile(at)
        .iter()
        .find_map(|&e| world.get::<Smoke>(e).map(|s| s.kind));
    assert_eq!(smoke, Some(SmokeKind::Bad));

    let flux = spawn_anomaly(world, AnomalyKind::Flux, TilePos::new(3, 4, 1), None);
    ex_act_movable(world, flux, Severity::Heavy);
    assert!(world.get_entity(flux).is_ok(), "heavy spares it");
    ex_act_movable(world, flux, Severity::Devastate);
    assert!(world.get_entity(flux).is_err(), "devastated");

    let pyro_at = TilePos::new(14, 5, 1);
    let pyro = world
        .spawn((
            pyro_at,
            DmItem {
                path: "/obj/item/assembly/signaler/anomaly/pyro".into(),
                ..default()
            },
        ))
        .id();
    world.flush();
    assert!(activate(world, pyro));
    let atmos = world.resource::<ss13_atmos::Atmos>();
    assert!(atmos.hotspot(pyro_at).is_some(), "a fire on its tile");
    assert!(
        atmos.hotspot(TilePos::new(15, 6, 1)).is_some(),
        "and around it"
    );
}

/// The high intensity gravitational anomaly forces a gravity of 0-3 within 7 tiles while it
/// lives; the field goes with it.
#[test]
fn high_gravity_anomaly_forces_a_field() {
    use ss13_game::events::anomalies::spawn_grav_high;
    use ss13_game::gravity::{GravityFields, field_gravity};
    let mut app = server("grav_high");
    let world = app.world_mut();
    let at = TilePos::new(8, 2, 1);
    let e = spawn_grav_high(world, at, None);
    world.get_mut::<Anomaly>(e).unwrap().move_chance = 0.0;
    let field = world.resource::<GravityFields>().of(e).expect("a field");
    assert_eq!((field.center, field.range), (at, 7));
    assert!((0.0..=3.0).contains(&field.gravity));
    assert_eq!(
        field_gravity(world, TilePos::new(15, 2, 1)),
        Some(field.gravity)
    );
    assert_eq!(field_gravity(world, TilePos::new(16, 2, 1)), None);
    world.get_mut::<Anomaly>(e).unwrap().death_time = 0.0;

    run(&mut app, 2.5);
    let world = app.world();
    assert!(world.get_entity(e).is_err(), "detonated");
    assert!(
        world.resource::<GravityFields>().of(e).is_none(),
        "field gone"
    );
}

/// A pulsed gravitational core pulls a loose item within 2 a step closer, then waits out its
/// cooldown; a core that hears its code neutralizes the anomaly on its tile instead of
/// pulsing.
#[test]
fn anomaly_cores_signal_their_effects() {
    use ss13_game::assemblies::server::{Assembly, Device, activate, post_signal};
    let mut app = server("anomaly_cores");
    let world = app.world_mut();
    let item = |world: &mut World, path: &str, pos: TilePos| {
        let e = world
            .spawn((
                pos,
                DmItem {
                    path: path.into(),
                    ..default()
                },
            ))
            .id();
        world.flush();
        e
    };
    let core = item(
        world,
        "/obj/item/assembly/signaler/anomaly/grav",
        TilePos::new(8, 2, 1),
    );
    let loose = item(world, "/obj/item/test", TilePos::new(10, 2, 1));
    assert!(world.get::<Assembly>(core).is_some(), "an assembly");
    assert!(activate(world, core));
    assert_eq!(
        *world.get::<TilePos>(loose).unwrap(),
        TilePos::new(9, 2, 1),
        "pulled a step"
    );
    assert!(!activate(world, core), "cooling down");

    let anomaly_at = TilePos::new(11, 2, 1);
    let anomaly = spawn_anomaly(world, AnomalyKind::Hallucination, anomaly_at, None);
    let listener = item(
        world,
        "/obj/item/assembly/signaler/anomaly/flux",
        anomaly_at,
    );
    if let Some(mut a) = world.get_mut::<Assembly>(listener)
        && let Device::Signaler {
            frequency, code, ..
        } = &mut a.device
    {
        *frequency = 1457;
        *code = 42;
    }
    let sender = world.spawn_empty().id();
    post_signal(world, sender, None, 1457, 42, None, 0);
    assert!(
        world.get_entity(anomaly).is_err(),
        "neutralized on its tile"
    );
    assert!(world.get_entity(listener).is_ok());
}

/// The bluespace sparkle takes the flash's place over the eyes.
#[test]
fn bluespace_sparkle_replaces_the_flash() {
    use ss13_game::vision::{Vision, bluespace_sparkle, flash_act};
    let mut app = server("sparkle");
    let victim = mob(&mut app, TilePos::new(8, 2, 1));
    let world = app.world_mut();
    assert!(bluespace_sparkle(world, victim, 2.0));
    let v = world.get::<Vision>(victim).unwrap();
    assert!(v.sparkle && v.flash == 2.0);
    assert!(flash_act(world, victim, 1, true, true, 2.5));
    assert!(!world.get::<Vision>(victim).unwrap().sparkle);
}
