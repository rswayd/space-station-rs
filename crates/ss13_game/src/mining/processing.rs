//! The classic mining chain's furnace with its console and the unloading machine (server),
//! after tg `/obj/machinery/mineral/processing_unit`, `processing_unit_console`
//! (`code/modules/mining/machine_processing.dm`) and `/obj/machinery/mineral/unloading_machine`
//! (`machine_unloading.dm`), with tgui's `ProcessingConsole`.
//!
//! - The furnace (`input_dir` north, `output_dir` south by default) takes the stacks that come
//!   onto its input tile (the gulag one only ore) into its own unlimited store of silo
//!   materials; a stack with none stays there. While on (`SSfastprocess`, 5 a second) it puts
//!   out 5 sheets a second of the selected material (iron at first) onto the output tile, or
//!   one of the selected alloy (a smelter design) when the store holds its materials; with
//!   nothing left it switches off.
//! - The console links at map load to a furnace within 2 tiles (none: the console is gone); its
//!   window lists the stored materials with their sheets and the alloys, `setMaterial`,
//!   `setAlloy` and `toggle` (on/off).
//! - The unloading machine (`input_dir` west, `output_dir` east) moves the ore that comes onto
//!   its input tile, or the ore inside an ore box there, onto its output tile.
// tg has no boards for these, so they are never taken apart or built. The input tile is read
// every tick rather than on `COMSIG_ATOM_ENTERED`: the furnace's store has no limit and the
// unloader takes all ore, so only what they refuse (stacks without silo materials) waits there.

use bevy::ecs::message::MessageCursor;
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use ss13_mapload::mining::{PROCESSING_ROOT, UNLOADER_ROOT};
use ss13_mapload::research::SHEET_MATERIAL_AMOUNT;
use ss13_mapload::{DmItem, DmName, DmObj, DmStacker};
use ss13_shared::{Dir, TilePos};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems};
use ss13_world::SpatialIndex;

use super::orm::{can_smelt, smelter_alloys};
use super::rocks::{ORE_BOX, is_ore, stored_ores};
use super::{
    MATERIAL_VALUE, NEW_ALLOY, ProcessingConsoleUi, ProcessingData, ProcessingRow, SET_ALLOY,
    SET_MATERIAL, TOGGLE,
};
use crate::obj_damage::is_under;
use crate::science::lathe::{LatheSetup, MaterialStore};
use crate::science::points::ResearchIcons;
use crate::science::techweb::ResearchDb;

const CONSOLE: &str = "/obj/machinery/mineral/processing_unit_console";
const GULAG_UNIT: &str = "/obj/machinery/mineral/processing_unit/gulag";
const STACK: &str = "/obj/item/stack";
const IRON: &str = "/datum/material/iron";
/// `SMELT_AMOUNT`, sheets a second.
const SMELT_PER_SECOND: f64 = 5.0;
/// `SSfastprocess` `wait`.
const FAST_PROCESS_SECS: f64 = 0.2;
/// `locate(/obj/machinery/mineral/processing_unit) in range(2, src)`.
const CONSOLE_RANGE: i32 = 2;

/// A furnace's live state.
#[derive(Component, Clone, Debug, Default)]
pub struct ProcessingUnit {
    pub input: Dir,
    pub output: Dir,
    pub on: bool,
    /// `selected_material`: a material index.
    pub material: Option<usize>,
    /// `selected_alloy`: a design index.
    pub alloy: Option<usize>,
    /// `stored_research.researched_designs`.
    pub alloys: Vec<usize>,
    /// The gulag furnace's `accepted_type`: ore only.
    pub ore_only: bool,
    next_process: f64,
}

/// A processing console's furnace.
#[derive(Component, Clone, Copy, Debug)]
pub struct ProcessingConsole(pub Entity);

/// An unloading machine's directions.
#[derive(Component, Clone, Copy, Debug)]
pub struct Unloader {
    pub input: Dir,
    pub output: Dir,
}

pub(super) struct ProcessingPlugin;

impl Plugin for ProcessingPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui::<ProcessingConsoleUi>()
            .add_systems(ss13_world::MapInit, setup.after(LatheSetup))
            .add_systems(
                Update,
                (
                    furnace_ticks.run_if(any_with_component::<ProcessingUnit>),
                    unload_ticks.run_if(any_with_component::<Unloader>),
                    console_acts.in_set(UiSystems::Handle),
                ),
            );
    }
}

fn path_of(world: &World, e: Entity) -> Option<String> {
    crate::construction::path_of(world, e)
}

fn dirs_of(dm: &DmStacker, input: Dir, output: Dir) -> (Dir, Dir) {
    (
        Dir::from_bits(dm.input_dir).unwrap_or(input),
        Dir::from_bits(dm.output_dir).unwrap_or(output),
    )
}

fn setup(world: &mut World) {
    let mut q = world.query_filtered::<(Entity, &DmStacker), With<ss13_world::Mapped>>();
    let machines: Vec<(Entity, DmStacker)> = q.iter(world).map(|(e, d)| (e, d.clone())).collect();
    let (iron, alloys) = world
        .get_resource::<ResearchDb>()
        .map(|db| (db.material_index.get(IRON).copied(), smelter_alloys(db)))
        .unwrap_or_default();
    let materials = world
        .get_resource::<ResearchDb>()
        .map_or(0, |db| db.materials.len());
    for (e, dm) in machines {
        let Some(path) = path_of(world, e) else {
            continue;
        };
        if is_under(&path, PROCESSING_ROOT) {
            let (input, output) = dirs_of(&dm, Dir::North, Dir::South);
            world.entity_mut(e).insert((
                ProcessingUnit {
                    input,
                    output,
                    material: iron,
                    alloys: alloys.clone(),
                    ore_only: is_under(&path, GULAG_UNIT),
                    ..default()
                },
                MaterialStore::new(materials, None),
            ));
        } else if is_under(&path, UNLOADER_ROOT) {
            let (input, output) = dirs_of(&dm, Dir::West, Dir::East);
            world.entity_mut(e).insert(Unloader { input, output });
        }
    }
    // `processing_unit_console/Initialize`.
    let mut q = world.query_filtered::<(Entity, &DmObj, &TilePos), With<ss13_world::Mapped>>();
    let consoles: Vec<(Entity, TilePos)> = q
        .iter(world)
        .filter(|(_, o, _)| is_under(&o.path, CONSOLE))
        .map(|(e, _, p)| (e, *p))
        .collect();
    for (console, pos) in consoles {
        let unit = world
            .resource::<SpatialIndex>()
            .in_radius(pos, CONSOLE_RANGE as u32)
            .into_iter()
            .find(|&e| world.get::<ProcessingUnit>(e).is_some());
        match unit {
            Some(unit) => {
                world.entity_mut(console).insert(ProcessingConsole(unit));
            }
            None => {
                world.despawn(console);
                crate::construction::tile_changed(world, pos);
            }
        }
    }
}

/// `unload_mineral`: onto the tile on `dir` of `machine`.
fn unload(world: &mut World, machine: Entity, dir: Dir, item: Entity) {
    let Some(&pos) = world.get::<TilePos>(machine) else {
        return;
    };
    world
        .entity_mut(item)
        .remove::<crate::inventory::CarriedBy>();
    crate::storage::take_out(world, item, pos.step(dir));
}

/// The furnace's `pickup_item` and `process`. Cost: per furnace (none on station maps, a few on
/// lavaland) a tile lookup per tick, a step every 0.2 s while on.
fn furnace_ticks(world: &mut World) {
    let t = crate::tools::now(world);
    let mut q = world.query::<(Entity, &ProcessingUnit, &TilePos)>();
    let units: Vec<(Entity, ProcessingUnit, TilePos)> =
        q.iter(world).map(|(e, u, p)| (e, u.clone(), *p)).collect();
    for (unit, state, pos) in units {
        let input = pos.step(state.input);
        let here: Vec<Entity> = world.resource::<SpatialIndex>().on_tile(input).to_vec();
        for item in here {
            let accepted = if state.ore_only {
                is_ore(world, item)
            } else {
                world
                    .get::<DmItem>(item)
                    .is_some_and(|i| is_under(&i.path, STACK))
                    && world.get::<crate::tools::Stack>(item).is_some()
            };
            if accepted {
                process_ore(world, unit, item);
            }
        }
        if state.on && t >= state.next_process {
            if let Some(mut u) = world.get_mut::<ProcessingUnit>(unit) {
                u.next_process = t + FAST_PROCESS_SECS;
            }
            process(world, unit, FAST_PROCESS_SECS);
        }
    }
}

/// `process_ore`: the stack's materials into the store (it has no limit).
pub fn process_ore(world: &mut World, unit: Entity, item: Entity) {
    let Some(path) = world.get::<DmItem>(item).map(|i| i.path.clone()) else {
        return;
    };
    let Some(per_unit) = world
        .get_resource::<ResearchDb>()
        .and_then(|db| db.stacks.get(&path).cloned())
    else {
        return;
    };
    let amount = crate::tools::stack_amount(world, item);
    let taken = world
        .get_mut::<MaterialStore>(unit)
        .map_or(0, |mut s| s.insert_stack(&per_unit, amount));
    if taken > 0 {
        crate::tools::use_stack(world, item, taken);
    }
}

/// `process(seconds_per_tick)`: `smelt_ore` or `smelt_alloy`.
pub fn process(world: &mut World, unit: Entity, secs: f64) {
    let Some(state) = world.get::<ProcessingUnit>(unit).cloned() else {
        return;
    };
    if let Some(material) = state.material {
        smelt_ore(world, unit, &state, material, secs);
    } else if let Some(alloy) = state.alloy {
        smelt_alloy(world, unit, &state, alloy, secs);
    }
}

fn switch_off(world: &mut World, unit: Entity) {
    if let Some(mut u) = world.get_mut::<ProcessingUnit>(unit) {
        u.on = false;
    }
}

fn smelt_ore(world: &mut World, unit: Entity, state: &ProcessingUnit, material: usize, secs: f64) {
    let have = world
        .get::<MaterialStore>(unit)
        .and_then(|s| s.amounts.get(material).copied())
        .unwrap_or(0);
    let batch = SMELT_PER_SECOND * secs;
    let sheets = if f64::from(have) >= SHEET_MATERIAL_AMOUNT * batch {
        batch.round() as u32
    } else {
        (f64::from(have) / SHEET_MATERIAL_AMOUNT).floor() as u32
    };
    let sheet_type = world
        .get_resource::<ResearchDb>()
        .and_then(|db| db.materials.get(material))
        .and_then(|m| m.sheet_type.clone());
    let (Some(sheet_type), true) = (sheet_type, sheets > 0) else {
        switch_off(world, unit);
        return;
    };
    let Some(&pos) = world.get::<TilePos>(unit) else {
        return;
    };
    if let Some(mut s) = world.get_mut::<MaterialStore>(unit)
        && let Some(n) = s.amounts.get_mut(material)
    {
        *n -= sheets * SHEET_MATERIAL_AMOUNT as u32;
    }
    // `retrieve_stack` makes manufactured sheets.
    crate::construction::spawn_manufactured(world, &sheet_type, pos.step(state.output), sheets);
}

fn smelt_alloy(world: &mut World, unit: Entity, state: &ProcessingUnit, design: usize, secs: f64) {
    if !state.alloys.contains(&design) {
        switch_off(world, unit);
        return;
    }
    let Some((cost, build_path, possible)) = world.get_resource::<ResearchDb>().and_then(|db| {
        let d = db.designs.get(design)?;
        let cost: Vec<(usize, f64)> = d
            .materials
            .iter()
            .filter_map(|(m, n)| Some((*db.material_index.get(m)?, *n)))
            .collect();
        let possible = world
            .get::<MaterialStore>(unit)
            .map_or(0, |s| can_smelt(db, s, design));
        Some((cost, d.build_path.clone()?, possible))
    }) else {
        switch_off(world, unit);
        return;
    };
    let amount = possible.min((SMELT_PER_SECOND * secs).round() as u32);
    if amount == 0 {
        switch_off(world, unit);
        return;
    }
    if let Some(mut s) = world.get_mut::<MaterialStore>(unit) {
        s.use_materials(&cost, 1.0, amount);
    }
    let Some(&pos) = world.get::<TilePos>(unit) else {
        return;
    };
    // `generate_mineral`: one of the design's item, whatever the amount used.
    crate::construction::spawn_obj(world, &build_path, pos.step(state.output));
}

/// `unloading_machine/pickup_item`. Cost: per unloader (lavaland only) a tile lookup per tick.
fn unload_ticks(world: &mut World) {
    let mut q = world.query::<(Entity, &Unloader, &TilePos)>();
    let machines: Vec<(Entity, Unloader, TilePos)> =
        q.iter(world).map(|(e, u, p)| (e, *u, *p)).collect();
    for (machine, unloader, pos) in machines {
        let here: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(pos.step(unloader.input))
            .to_vec();
        for e in here {
            if is_ore(world, e) {
                unload(world, machine, unloader.output, e);
            } else if path_of(world, e).is_some_and(|p| is_under(&p, ORE_BOX)) {
                for ore in stored_ores(world, e) {
                    unload(world, machine, unloader.output, ore);
                }
            }
        }
    }
}

/// An empty hand on a processing console opens its window. True when handled.
pub fn interact(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    if world.get::<ProcessingConsole>(target).is_none() {
        return false;
    }
    let name = world
        .get::<DmName>(target)
        .map(|n| crate::vending::plain_name(&n.name).to_owned())
        .unwrap_or_default();
    world.write_message(OpenUi::new::<ProcessingConsoleUi>(
        client, mob, target, name,
    ));
    true
}

type ProcessingParams = (
    Query<'static, 'static, (&'static ProcessingUnit, &'static MaterialStore)>,
    Option<Res<'static, ResearchDb>>,
    Option<Res<'static, ResearchIcons>>,
);

impl ServerUi for ProcessingConsoleUi {
    type Source = &'static ProcessingConsole;
    type UserParam = ProcessingParams;
    type Act = ProcessingAct;

    fn static_data(_: &ProcessingConsole) {}

    fn data(
        console: &ProcessingConsole,
        _: Entity,
        (units, db, icons): &SystemParamItem<'_, '_, ProcessingParams>,
    ) -> ProcessingData {
        let (Ok((unit, store)), Some(db)) = (units.get(console.0), db.as_deref()) else {
            return ProcessingData::default();
        };
        let icons = icons.as_deref();
        let materials = db
            .materials
            .iter()
            .enumerate()
            .map(|(i, m)| ProcessingRow {
                id: i as u32,
                name: crate::science::lathe::plain(&m.name).to_owned(),
                sheets: Some(
                    (f64::from(store.amounts.get(i).copied().unwrap_or(0)) / SHEET_MATERIAL_AMOUNT)
                        .floor() as u32,
                ),
                icon: icons.and_then(|ic| ic.materials.get(i).copied().flatten()),
                selected: unit.material == Some(i),
            })
            .collect();
        let alloys = unit
            .alloys
            .iter()
            .filter_map(|&d| {
                Some(ProcessingRow {
                    id: d as u32,
                    name: db.designs.get(d)?.name.clone(),
                    sheets: None,
                    icon: icons.and_then(|ic| ic.designs.get(d).copied().flatten()),
                    selected: unit.alloy == Some(d),
                })
            })
            .collect();
        ProcessingData {
            materials,
            alloys,
            state: unit.on,
        }
    }

    fn parse_act(action: &str, params: &UiParams) -> Result<ProcessingAct, UiReject> {
        let index = |key: &str| -> Result<usize, UiReject> {
            let n = params.number(key)?;
            if n < 0.0 || n.fract() != 0.0 || n > f64::from(u16::MAX) {
                return Err(UiReject::BadParams(format!("{key}: not an index")));
            }
            Ok(n as usize)
        };
        Ok(match action {
            SET_MATERIAL => ProcessingAct::Material(index(MATERIAL_VALUE)?),
            SET_ALLOY => ProcessingAct::Alloy(index(NEW_ALLOY)?),
            TOGGLE => ProcessingAct::Toggle,
            _ => return Err(UiReject::UnknownAction),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessingAct {
    /// A material index.
    Material(usize),
    /// A design index.
    Alloy(usize),
    Toggle,
}

fn console_acts(world: &mut World, mut acts: Local<MessageCursor<UiActed<ProcessingConsoleUi>>>) {
    let pending: Vec<(Entity, ProcessingAct)> = acts
        .read(world.resource::<Messages<UiActed<ProcessingConsoleUi>>>())
        .map(|a| (a.source, a.act))
        .collect();
    for (console, act) in pending {
        let Some(unit) = world.get::<ProcessingConsole>(console).map(|c| c.0) else {
            continue;
        };
        apply(world, unit, act);
    }
}

/// A console act on its furnace: an unknown material is ignored (`locate` fails); any alloy
/// is taken, and a furnace on an unknown one switches off at its next step.
pub fn apply(world: &mut World, unit: Entity, act: ProcessingAct) {
    let materials = world
        .get_resource::<ResearchDb>()
        .map_or(0, |db| db.materials.len());
    let t = crate::tools::now(world);
    let Some(mut u) = world.get_mut::<ProcessingUnit>(unit) else {
        return;
    };
    match act {
        ProcessingAct::Material(m) if m < materials => {
            u.material = Some(m);
            u.alloy = None;
        }
        ProcessingAct::Material(_) => {}
        ProcessingAct::Alloy(d) => {
            u.material = None;
            u.alloy = Some(d);
        }
        ProcessingAct::Toggle => {
            u.on = !u.on;
            if u.on {
                u.next_process = t;
            }
        }
    }
}
