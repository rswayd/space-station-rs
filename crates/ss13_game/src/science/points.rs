//! `SSresearch` (`code/controllers/subsystem/networks/research.dm`): loads the research data and
//! creates the station techweb at startup, and every second (`wait = 1 SECONDS`) gives it
//! `single_server_income` per second while one of its R&D servers (`/obj/machinery/rnd/server`)
//! works (powered, not disabled), then works through the research queue. Researching a node pays
//! the science budget `SSeconomy.techweb_bounty`.
//!
//! Cost: one pass over the servers per second (MetaStation has two).
//!
//! The master server's hard drive theft halves `income_modifier` (`super::server`); the server
//! control console is `super::server_control`.

use std::collections::HashMap;

use bevy::prelude::*;
use ss13_mapload::research::ResearchData;
use ss13_mapload::{DmObj, IconIndex, MapLoadPlugin, Template};
use ss13_proto::Prototypes;
use ss13_tgui::interfaces::vending::ProductIcon;

use super::techweb::{ResearchDb, Techweb};
use crate::cargo::economy::{ACCOUNT_SCI, Economy};
use crate::obj_damage::is_under;
use crate::power::Unpowered;

pub const SERVER_ROOT: &str = "/obj/machinery/rnd/server";
/// `SSresearch` `wait`.
pub const RESEARCH_TICK_SECS: f64 = 1.0;

/// An R&D server of the station techweb.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct ResearchServer {
    /// tg `research_disabled`.
    pub research_disabled: bool,
    /// A master server without its `source_code_hdd`.
    pub hdd_missing: bool,
}

/// Before the systems that read [`ResearchDb`] and [`Techweb`] at startup.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ResearchLoaded;

pub struct PointsPlugin;

impl Plugin for PointsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Startup,
            (load_research, build_icons).chain().in_set(ResearchLoaded),
        )
        .add_systems(ss13_world::MapInit, setup_servers.in_set(ResearchLoaded))
        .add_systems(Update, (research_tick, server_looks));
    }
}

/// Reads `<assets>/research.ron` unless a test inserted [`ResearchDb`], then creates the
/// techweb (tg `SSresearch.Initialize`).
pub fn load_research(world: &mut World) {
    if !world.contains_resource::<ResearchDb>() {
        let path = world
            .get_resource::<MapLoadPlugin>()
            .map(|m| m.assets.join(ss13_mapload::research::RESEARCH_FILE));
        let data = match path.as_deref().map(ResearchData::read) {
            Some(Ok(data)) => data,
            Some(Err(e)) => {
                warn!("{e:#}; no techweb (rerun `ss13-mapload convert`)");
                ResearchData::default()
            }
            None => ResearchData::default(),
        };
        world.insert_resource(ResearchDb::new(data));
    }
    let seed = world
        .get_resource::<crate::combat::CombatRng>()
        .map_or(0, |r| r.0);
    let db = world.resource::<ResearchDb>();
    let web = Techweb::science_seeded(db, super::experiments::ExperimentRng::new(seed));
    info!(
        "research: {} nodes ({} researched at start), {} designs ({} researched)",
        db.nodes.len(),
        web.researched.len(),
        db.designs.len(),
        web.researched_designs.len()
    );
    world.insert_resource(web);
}

/// The pictures of designs (their built type) and materials (their sheet) in the windows, by
/// [`ResearchDb`] index.
#[derive(Resource, Debug, Default)]
pub struct ResearchIcons {
    pub designs: Vec<Option<ProductIcon>>,
    pub materials: Vec<Option<ProductIcon>>,
}

fn build_icons(world: &mut World) {
    let index: HashMap<(&str, &str), ss13_shared::IconStateId> = world
        .get_resource::<IconIndex>()
        .map(|i| {
            i.0.iter()
                .map(|((dmi, state), id)| ((dmi.as_str(), state.as_str()), *id))
                .collect()
        })
        .unwrap_or_default();
    let protos = world.get_resource::<Prototypes>();
    // The south-facing first frame of the prototype.
    let icon = |path: &str| {
        let proto = protos?.get(path)?.clone();
        let appearance = Template::new(proto, &index).appearance?;
        Some(ProductIcon {
            icon_state: appearance.icon_state,
            color: appearance.color,
        })
    };
    let db = world.resource::<ResearchDb>();
    let designs = db
        .designs
        .iter()
        .map(|d| d.build_path.as_deref().and_then(icon))
        .collect();
    let materials = db
        .materials
        .iter()
        .map(|m| m.sheet_type.as_deref().and_then(icon))
        .collect();
    world.insert_resource(ResearchIcons { designs, materials });
}

fn setup_servers(world: &mut World) {
    let mut query = world.query_filtered::<(Entity, &DmObj), With<ss13_world::Mapped>>();
    let servers: Vec<Entity> = query
        .iter(world)
        .filter(|(_, o)| is_under(&o.path, SERVER_ROOT))
        .map(|(e, _)| e)
        .collect();
    info!("research: {} R&D servers", servers.len());
    for e in servers {
        setup_server(world, e);
    }
}

/// A server's state (map load and `crate::machine_frame`): `name += " [num2hex(rand(1,65535), -1)]"`
/// for fluff, the master server's `"Master " + name` and its hard drive.
pub(crate) fn setup_server(world: &mut World, e: Entity) {
    world.entity_mut(e).insert(ResearchServer::default());
    let suffix = world
        .get_resource_mut::<crate::combat::CombatRng>()
        .map_or(1, |mut rng| rng.range(1, 65535));
    let master = world
        .get::<DmObj>(e)
        .is_some_and(|o| is_under(&o.path, super::server::MASTER_SERVER));
    if let Some(mut name) = world.get_mut::<ss13_mapload::DmName>(e) {
        name.name = format!("{} {suffix:X}", name.name);
        if master {
            name.name = format!(
                "\\improper Master {}",
                crate::vending::plain_name(&name.name)
            );
        }
    }
    if master {
        world
            .entity_mut(e)
            .insert(super::server::MasterServer::default());
    }
}

/// tg `/obj/machinery/rnd/server/update_icon_state` (off unpowered, `_t` with the panel open,
/// halted when not working) and the master server's overlays (its stripes, the open hard drive
/// panel), checked once a second.
fn server_looks(world: &mut World, mut next: Local<f64>) {
    let now = crate::tools::now(world);
    if now < *next {
        return;
    }
    *next = now + RESEARCH_TICK_SECS;
    let mut query = world.query::<(
        Entity,
        &ResearchServer,
        Has<Unpowered>,
        Has<crate::emp::Emped>,
        Option<&super::server::MasterServer>,
    )>();
    let looks: Vec<(Entity, &'static str, Option<bool>)> = query
        .iter(world)
        .map(|(e, server, unpowered, emped, master)| {
            let state = if unpowered {
                "RD-server-off"
            } else if crate::construction::panel_open(world, e) {
                "RD-server-on_t"
            } else if emped || server.research_disabled {
                "RD-server-halt"
            } else {
                "RD-server-on"
            };
            let hdd_panel = master.map(|m| m.state != super::server::HddState::PanelClosed);
            (e, state, hdd_panel)
        })
        .collect();
    for (e, state, hdd_panel) in looks {
        crate::obj_damage::set_icon_state(world, e, state);
        let Some(hdd_panel) = hdd_panel else {
            continue;
        };
        let Some(icon) = world.get::<ss13_mapload::DmAtom>(e).map(|a| a.icon.clone()) else {
            continue;
        };
        let Some(index) = world.get_resource::<IconIndex>() else {
            continue;
        };
        let overlays: Vec<ss13_shared::Overlay> =
            ["RD-server-objective-stripes", "RD-server-hdd-panel-open"]
                .into_iter()
                .take(if hdd_panel { 2 } else { 1 })
                .filter_map(|s| index.get(&icon, s))
                .map(ss13_shared::Overlay::new)
                .collect();
        if let Some(mut appearance) = world.get_mut::<ss13_shared::Appearance>(e)
            && appearance.overlays != overlays
        {
            appearance.overlays = overlays;
        }
    }
}

/// tg `SSresearch.fire()`.
fn research_tick(
    time: Res<Time>,
    mut next: Local<f64>,
    db: Option<Res<ResearchDb>>,
    web: Option<ResMut<Techweb>>,
    servers: Query<(&ResearchServer, Has<Unpowered>, Has<crate::emp::Emped>)>,
    economy: Option<ResMut<Economy>>,
) {
    let (Some(db), Some(mut web)) = (db, web) else {
        return;
    };
    let now = time.elapsed_secs_f64();
    if now < *next {
        return;
    }
    *next = now + RESEARCH_TICK_SECS;
    // `refresh_working`: `machine_stat & (NOPOWER|EMPED)` or `research_disabled` stop a server.
    let working = servers
        .iter()
        .any(|(s, unpowered, emped)| !unpowered && !emped && !s.research_disabled);
    web.generate_points(&db, working, now);
    if web.queue.is_empty() {
        return;
    }
    let done = web.process_queue(&db);
    if let Some(mut economy) = economy {
        for _ in &done {
            pay_bounty(&db, &mut economy);
        }
    }
}

/// `get_that_dosh`: the science budget gains the techweb bounty.
pub fn pay_bounty(db: &ResearchDb, economy: &mut Economy) {
    if let Some(account) = economy.department_mut(ACCOUNT_SCI) {
        account.adjust_money(db.techweb_bounty as i64);
    }
}
