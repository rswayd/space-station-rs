//! Server-side station loading.
//!
//! Two steps:
//! 1. Offline, `ss13-mapload convert` turns `dm_types.json` (from `ss13_dm_extract`) into
//!    `ss13_proto` prototypes: one per DM type the maps use (plus ancestors), id = DM path,
//!    parent = DM parent, carrying [`DmName`] and [`DmAtom`] with only the vars the type declares.
//! 2. At startup, [`MapLoadPlugin`] reads `.dmm` files, creates one `ss13_world` z-level per map
//!    z, and spawns turfs and movables from those prototypes, with `.dmm` var edits applied as
//!    prototype overrides.
//!
//! Icons stay strings in prototypes and are resolved against the current asset manifest at load,
//! once per distinct (type, var edits): regenerating assets never leaves stale ids in prototypes.

pub mod airlock_control;
pub mod ambience;
pub mod antag;
pub mod atmos;
pub mod atmos_handbook;
pub mod atmos_machine;
pub mod audit;
pub mod barsign;
pub mod border;
pub mod bots;
pub mod cable;
pub mod cargo;
pub mod cave;
pub mod cell_line_types;
pub mod circuit;
pub mod clothing;
pub mod construct;
pub mod contents;
pub mod convert;
pub mod crafting;
pub mod dispenser;
pub mod disposal;
pub mod dock;
pub mod door;
pub mod drinks;
pub mod embed;
pub mod engmisc;
pub mod fidelity;
pub mod fishing;
pub mod food;
pub mod gags;
pub mod guns;
pub mod instruments;
pub mod item;
pub mod jobs;
pub mod light;
pub mod load;
pub mod look;
pub mod mecha;
pub mod medical;
pub mod melee;
pub mod mining;
pub mod mob_spawn;
pub mod mobs;
pub mod modsuit;
pub mod nanomap;
pub mod plants;
pub mod power;
pub mod puzzle;
pub mod radio;
pub mod reagents;
pub mod research;
pub mod restaurant;
pub mod ruins;
pub mod runtime;
pub mod security;
pub mod service;
pub mod silicon;
pub mod smartfridge;
pub mod smoking;
pub mod smooth;
pub mod sound;
pub mod spawner;
pub mod stack_recipe_types;
pub mod transport;
pub mod triggers;
pub mod turf_damage;
pub mod undertile;
pub mod value;
pub mod vending;
pub mod wallmount;

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ss13_proto::ProtoAppExt;

pub use airlock_control::DmAirlockControl;
pub use atmos::{DmArea, DmAtmosPass, DmBeauty, DmTurfAtmos};
pub use atmos_machine::DmAtmosDevice;
pub use barsign::DmBarsign;
pub use border::DmBorder;
pub use bots::{BOT_RUNTIME_TYPES, DmNavBeacon};
pub use cable::DmCable;
pub use circuit::{CircuitPart, DmCircuit, DmMachine, FRAME_RUNTIME_TYPES};
pub use clothing::{DmClothing, DmTank};
pub use construct::{
    CONSTRUCTION_TYPES, DmDoorAssembly, DmObj, DmRadInsulation, DmStack, DmTable, DmTool,
    DmTurfBuild,
};
pub use contents::{
    DmCloset, DmContents, DmFancy, DmHoldable, DmLockbox, DmStorage, DmWeight, Fill, PickArm,
};
pub use dispenser::DmChemDispenser;
pub use disposal::{DISPOSAL_RUNTIME_TYPES, DmMailSort};
pub use dock::{DmDockingPort, ShuttleTemplates};
pub use door::{DmAirlockHelper, DmDoor, DoorKind};
pub use drinks::DmGlass;
pub use embed::{DmEmbed, EmbedData};
pub use engmisc::{DmConveyor, DmExtinguisher, DmMaterials, ENGMISC_RUNTIME_TYPES};
pub use fidelity::{FidelityReport, IconIndex, MapSeed, tile_changed};
pub use fishing::{DmFish, DmFishingRod};
pub use food::{DmFood, Processing, Taste};
pub use guns::{
    CasingData, DmArmor, DmCasing, DmGun, DmMagazine, DmTurret, GunSounds, MagazineData,
    ProjectileData,
};
pub use item::DmItem;
pub use light::{DmLight, OpticsPlugin};
pub use load::{
    Areas, Category, DEFAULT_AREA, DEFAULT_TURF, IconResolution, MapLoadReport, Template,
    fold_color, load_maps, load_maps_with, read_manifest,
};
pub use look::{DmLook, DmSprite};
pub use medical::{DmDefib, DmMedical, DmWounding, MEDICAL_RUNTIME_TYPES};
pub use melee::{DmDemolition, DmMelee};
pub use mining::{
    DmDiggable, DmMineral, DmModkit, DmOrderConsole, DmOre, DmOreRedemption, DmStacker, OrderItem,
    VoucherSet,
};
pub use mobs::DmMob;
pub use power::DmPower;
pub use puzzle::DmPuzzle;
pub use radio::DmRadio;
pub use reagents::DmReagents;
pub use security::{DmBaton, DmHandcuffs, DmLegcuffs};
pub use service::DmService;
pub use silicon::{DmAiSlipper, DmCamera, DmCameraConsole};
pub use smartfridge::DmSmartFridge;
pub use smoking::DmSmokable;
pub use smooth::DmSmooth;
pub use spawner::{DmSpawner, LootEntry};
pub use transport::DmTransport;
pub use triggers::DmTrigger;
pub use undertile::{DmTurf, DmUndertile, HiddenUnderTile};
pub use vending::{DmPrice, DmVending, DmVendingRefill, VendCategory, VendProduct};
pub use wallmount::{DmWallMount, WALLMOUNT_RUNTIME_TYPES};

/// BYOND `name` and `desc`. Text macros (`\improper`, ...) are kept verbatim for the text layer.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmName {
    pub name: String,
    pub desc: String,
}

/// The static DM vars a spawned entity was built from (type defaults + map var edits).
/// Prototype data, not live state: the loader derives `Appearance`, `Facing`, `Density` and
/// [`Opaque`] from it once per template, and systems change those, never this.
#[derive(Component, Reflect, Clone, Debug, PartialEq)]
pub struct DmAtom {
    /// `.dmi` path relative to the source repo, or a rendered GAGS icon (`ss13_assets::gags`);
    /// empty = no icon.
    pub icon: String,
    /// Empty = BYOND's default (unnamed) state.
    pub icon_state: String,
    pub layer: f32,
    pub plane: i16,
    pub pixel_x: i16,
    pub pixel_y: i16,
    /// RGBA; `None` = untinted. Folded with `alpha` into `Appearance::color`.
    pub color: Option<[u8; 4]>,
    pub alpha: u8,
    /// BYOND direction bits.
    pub dir: u8,
    pub density: bool,
    pub opacity: bool,
    /// BYOND `invisibility`: above 0 hides the atom from mobs without matching `see_invisible`
    /// (landmarks and spawners use `INVISIBILITY_ABSTRACT`).
    pub invisibility: u8,
    /// BYOND `mouse_opacity` (0 transparent, 1 icon, 2 opaque).
    pub mouse_opacity: u8,
}

impl Default for DmAtom {
    /// BYOND `/atom` builtin defaults.
    fn default() -> Self {
        Self {
            icon: String::new(),
            icon_state: String::new(),
            layer: 0.0,
            plane: 0,
            pixel_x: 0,
            pixel_y: 0,
            color: None,
            alpha: 255,
            dir: 2,
            density: false,
            opacity: false,
            invisibility: 0,
            mouse_opacity: 1,
        }
    }
}

/// Types the game spawns by itself (the player mob and the assistant's kit in `ss13_game`), so
/// `ss13-mapload convert` emits them even when no converted map uses them.
pub const RUNTIME_TYPES: [&str; 4] = [
    "/mob/living/carbon/human",
    "/obj/item/card/id/advanced",
    "/obj/item/clothing/under/color/grey",
    "/obj/item/clothing/shoes/sneakers/black",
];

/// The assistant's backpack and the job box in it (`/datum/outfit/job`: `back`, `box`). Apart
/// from [`RUNTIME_TYPES`] so fixtures without containers still convert; players spawn without
/// them when their prototypes are missing.
pub const RUNTIME_CONTAINER_TYPES: [&str; 2] = [
    "/obj/item/storage/backpack",
    "/obj/item/storage/box/survival",
];

/// tg `/obj/effect/decal/cleanable`.
pub const CLEANABLE_ROOT: &str = "/obj/effect/decal/cleanable";

/// The type path of a cleanable decal (blood, dirt, vomit), which has no other component
/// naming its type; inserted by [`load::Template::spawn`].
#[derive(Component, Clone, Debug, PartialEq)]
pub struct DmCleanable {
    pub path: String,
}

/// Blocks vision (BYOND `opacity = TRUE`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Opaque;

/// The tile's turf. Exactly one entity per tile has it.
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(ss13_world::SeenAsTurf)]
pub struct Turf;

/// A BYOND area: one entity per area type, not per tile; tiles map to it through [`Areas`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Area;

/// Loads maps at startup (in `PreStartup`, so every `Startup` system sees the station).
///
/// Needs `ss13_world::WorldPlugin` and `ss13_proto::ProtoPlugin` loading
/// [`Self::prototypes_dir`] (the output of `ss13-mapload convert`).
#[derive(Resource, Clone, Debug)]
pub struct MapLoadPlugin {
    /// BYOND source checkout the map paths are relative to.
    pub source: PathBuf,
    /// Map names (`MetaStation` = `_maps/map_files/MetaStation/MetaStation.dmm`) or `.dmm` paths;
    /// loaded in order onto consecutive z-levels.
    pub maps: Vec<String>,
    /// Generated assets: `manifest.postcard` and `prototypes/`.
    pub assets: PathBuf,
}

impl MapLoadPlugin {
    /// `SS13_MAP` (comma-separated names or paths; unset = no map), `SS13_SOURCE`
    /// (default `../BandaStation`), `SS13_ASSETS` (default `assets/generated`).
    pub fn from_env() -> Option<Self> {
        let maps: Vec<String> = std::env::var("SS13_MAP")
            .ok()?
            .split(',')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_owned)
            .collect();
        let var = |name: &str, default: &str| {
            PathBuf::from(std::env::var(name).unwrap_or_else(|_| default.to_owned()))
        };
        (!maps.is_empty()).then(|| Self {
            source: var("SS13_SOURCE", env!("SS13_SOURCE")),
            maps,
            assets: var("SS13_ASSETS", "assets/generated"),
        })
    }

    pub fn map_paths(&self) -> Vec<PathBuf> {
        self.maps
            .iter()
            .map(|m| {
                if m.ends_with(".dmm") {
                    self.source.join(m)
                } else {
                    self.source.join(format!("_maps/map_files/{m}/{m}.dmm"))
                }
            })
            .collect()
    }

    pub fn prototypes_dir(&self) -> PathBuf {
        self.assets.join("prototypes")
    }
}

/// tg's lavaland map (`LoadGroup(FailedZs, "Lavaland", "map_files/Mining", "Lavaland.dmm")`).
pub const LAVALAND_MAP: &str = "_maps/map_files/Mining/Lavaland.dmm";

/// The mining level (tg `SSmapping.loadWorld` for `minetype = lavaland`): loaded onto its own
/// z-level right after the station maps and before the shuttle templates, so the station's
/// levels stay the first maps' and the mining level is no station level. Its `genturf` caves,
/// lava rivers ([`cave`]) and ruins ([`ruins`]) are generated at load. Insert before the map
/// loads (`PreStartup`); the server binary inserts [`MiningLevel::from_env`], tests opt in.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct MiningLevel(pub PathBuf);

impl MiningLevel {
    /// `SS13_MINING_LEVEL`: `0` (or `off`, `none`) loads none, a `.dmm` path (relative to the
    /// source) that map; unset, the station map json's `minetype` (tg default `lavaland`) picks
    /// [`LAVALAND_MAP`]. Only for a real station map (fixture maps name `.dmm` files).
    // shortcut: `minetype = ice` (Icebox's moon is part of its station levels) loads nothing.
    pub fn from_env(map: &MapLoadPlugin) -> Option<Self> {
        let var = std::env::var("SS13_MINING_LEVEL").unwrap_or_default();
        let var = var.trim();
        if matches!(var, "0" | "off" | "none") {
            return None;
        }
        if var.ends_with(".dmm") {
            return Some(Self(map.source.join(var)));
        }
        let station = map.maps.first().filter(|m| !m.ends_with(".dmm"))?;
        let minetype = dock::map_json(&map.source, station)
            .and_then(|j| j.get("minetype")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "lavaland".to_owned());
        let path = map.source.join(LAVALAND_MAP);
        (minetype == "lavaland" && ss13_data::exists(&path)).then_some(Self(path))
    }
}

/// The z-level the [`MiningLevel`] loaded onto, if one did.
pub fn mining_z(world: &World) -> Option<u16> {
    let path = &world.get_resource::<MiningLevel>()?.0;
    world
        .get_resource::<MapLoadReport>()?
        .maps
        .iter()
        .find(|m| &m.path == path)
        .map(|m| m.first_z)
}

/// Registers the prototype components the converter emits. [`MapLoadPlugin`] adds it; add it
/// alone to load the generated prototypes without loading a map (tests, tools).
pub struct DmProtoPlugin;

impl Plugin for DmProtoPlugin {
    fn build(&self, app: &mut App) {
        app.register_proto_component::<DmName>("dm_name")
            .register_proto_component::<DmAtom>("dm_atom")
            .register_proto_component::<DmLight>("dm_light")
            .register_proto_component::<DmDoor>("dm_door")
            .register_proto_component::<DmAirlockHelper>("dm_airlock_helper")
            .register_proto_component::<DmSmooth>("dm_smooth")
            .register_proto_component::<DmTurf>("dm_turf")
            .register_proto_component::<DmRadInsulation>(construct::RAD_COMPONENT)
            .register_proto_component::<DmUndertile>("dm_undertile")
            .register_proto_component::<DmSpawner>("dm_spawner")
            .register_proto_component::<DmItem>("dm_item")
            .register_proto_component::<DmVending>("dm_vending")
            .register_proto_component::<DmVendingRefill>("dm_vending_refill")
            .register_proto_component::<DmPrice>("dm_price")
            .register_proto_component::<DmBorder>("dm_border")
            .register_proto_component::<DmTurfAtmos>("dm_turf_atmos")
            .register_proto_component::<DmAtmosPass>("dm_atmos_pass")
            .register_proto_component::<DmArea>("dm_area")
            .register_proto_component::<DmBeauty>("dm_beauty")
            .register_proto_component::<turf_damage::DmTurfDamage>("dm_turf_damage")
            .register_proto_component::<DmAtmosDevice>("dm_atmos_device")
            .register_proto_component::<DmCloset>("dm_closet")
            .register_proto_component::<DmLockbox>("dm_lockbox")
            .register_proto_component::<DmContents>("dm_contents")
            .register_proto_component::<DmStorage>("dm_storage")
            .register_proto_component::<DmHoldable>("dm_holdable")
            .register_proto_component::<DmFancy>("dm_fancy")
            .register_proto_component::<DmWeight>("dm_weight")
            .register_proto_component::<DmPower>("dm_power")
            .register_proto_component::<DmRadio>("dm_radio")
            .register_proto_component::<DmCamera>("dm_camera")
            .register_proto_component::<DmCameraConsole>("dm_camera_console")
            .register_proto_component::<mob_spawn::DmMobSpawn>("dm_mob_spawn")
            .register_proto_component::<DmAiSlipper>("dm_ai_slipper")
            .register_proto_component::<DmLook>("dm_look")
            .register_proto_component::<DmCable>("dm_cable")
            .register_proto_component::<DmConveyor>("dm_conveyor")
            .register_proto_component::<DmExtinguisher>("dm_extinguisher")
            .register_proto_component::<DmMaterials>("dm_materials")
            .register_proto_component::<DmClothing>("dm_clothing")
            .register_proto_component::<DmTank>("dm_tank")
            .register_proto_component::<DmBaton>("dm_baton")
            .register_proto_component::<DmMelee>(melee::MELEE_COMPONENT)
            .register_proto_component::<DmDemolition>(melee::DEMOLITION_COMPONENT)
            .register_proto_component::<DmEmbed>(embed::EMBED_COMPONENT)
            .register_proto_component::<DmHandcuffs>("dm_handcuffs")
            .register_proto_component::<DmLegcuffs>("dm_legcuffs")
            .register_proto_component::<DmGun>("dm_gun")
            .register_proto_component::<DmMagazine>("dm_magazine")
            .register_proto_component::<DmCasing>("dm_casing")
            .register_proto_component::<DmArmor>("dm_armor")
            .register_proto_component::<DmTurret>("dm_turret")
            .register_proto_component::<DmDockingPort>("dm_docking_port")
            .register_proto_component::<DmMailSort>("dm_mail_sort")
            .register_proto_component::<DmNavBeacon>("dm_navbeacon")
            .register_proto_component::<DmTransport>("dm_transport")
            .register_proto_component::<DmTrigger>("dm_trigger")
            .register_proto_component::<DmPuzzle>("dm_puzzle")
            .register_proto_component::<DmTool>(construct::TOOL_COMPONENT)
            .register_proto_component::<DmStack>(construct::STACK_COMPONENT)
            .register_proto_component::<DmTurfBuild>(construct::TURF_COMPONENT)
            .register_proto_component::<DmObj>(construct::OBJ_COMPONENT)
            .register_proto_component::<DmTable>(construct::TABLE_COMPONENT)
            .register_proto_component::<DmDoorAssembly>(construct::DOOR_ASSEMBLY_COMPONENT)
            .register_proto_component::<DmMedical>(medical::MEDICAL_COMPONENT)
            .register_proto_component::<DmWounding>(medical::WOUNDING_COMPONENT)
            .register_proto_component::<DmDefib>(medical::DEFIB_COMPONENT)
            .register_proto_component::<DmReagents>(reagents::CONTAINER_COMPONENT)
            .register_proto_component::<DmFood>(food::FOOD_COMPONENT)
            .register_proto_component::<DmChemDispenser>(dispenser::DISPENSER_COMPONENT)
            .register_proto_component::<DmSmartFridge>(smartfridge::FRIDGE_COMPONENT)
            .register_proto_component::<DmGlass>(drinks::GLASS_COMPONENT)
            .register_proto_component::<DmSmokable>(smoking::SMOKABLE_COMPONENT)
            .register_proto_component::<DmBarsign>(barsign::BARSIGN_COMPONENT)
            .register_proto_component::<DmService>(service::SERVICE_COMPONENT)
            .register_proto_component::<DmFish>(fishing::FISH_COMPONENT)
            .register_proto_component::<DmFishingRod>(fishing::ROD_COMPONENT)
            .register_proto_component::<DmMob>("dm_mob")
            .register_proto_component::<DmWallMount>("dm_wallmount")
            .register_proto_component::<DmAirlockControl>("dm_airlock_control")
            .register_proto_component::<DmCircuit>("dm_circuit")
            .register_proto_component::<DmMachine>("dm_machine")
            .register_proto_component::<DmMineral>(mining::MINERAL_COMPONENT)
            .register_proto_component::<DmOre>(mining::ORE_COMPONENT)
            .register_proto_component::<DmOreRedemption>(mining::ORM_COMPONENT)
            .register_proto_component::<DmOrderConsole>(mining::ORDER_COMPONENT)
            .register_proto_component::<DmModkit>(mining::MODKIT_COMPONENT)
            .register_proto_component::<DmStacker>(mining::STACKER_COMPONENT)
            .register_proto_component::<DmDiggable>(mining::DIGGABLE_COMPONENT);
    }
}

impl Plugin for MapLoadPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((DmProtoPlugin, OpticsPlugin))
            .init_resource::<Areas>()
            .insert_resource(self.clone())
            .add_systems(PreStartup, load_on_startup);
        if !app.world().contains_resource::<MapSeed>() {
            app.insert_resource(MapSeed::from_env());
        }
    }
}

fn load_on_startup(world: &mut World) {
    let config = world.resource::<MapLoadPlugin>().clone();
    let seed = world.resource::<MapSeed>().0;
    let mut paths = config.map_paths();
    let mining = world.get_resource::<MiningLevel>().map(|m| m.0.clone());
    paths.extend(mining.clone());
    if let Some(templates) = world.get_resource::<ShuttleTemplates>() {
        paths.extend(templates.0.iter().cloned());
    }
    // `setup_ruins` picks only templates whose types were converted.
    let templates = mining.as_ref().map_or_else(Vec::new, |_| {
        let protos = world.get_resource::<ss13_proto::Prototypes>();
        ruins::read_lavaland(&config.source, seed, |p| {
            protos.is_some_and(|protos| protos.get(p).is_some())
        })
    });
    let caves = |path: &std::path::Path, map: &mut ss13_assets::dmm::DmmMap| {
        if mining.as_deref() == Some(path) {
            let n = cave::generate(map, seed, cave::LAVALAND_OPEN, cave::LAVALAND_CLOSED);
            info!("mining level {}: {n} cave tiles generated", path.display());
            let n = cave::spawn_rivers(
                map,
                seed,
                cave::LAVALAND_RIVER_NODES,
                cave::LAVALAND_RIVER,
                cave::RIVER_AREA,
            );
            info!("mining level: {n} lava river tiles");
            let mut rng = spawner::Rng::new(seed ^ 0x5345_4544);
            let placed = ruins::seed(map, &templates, ruins::LAVALAND_BUDGET, &mut rng);
            info!(
                "mining level: {} ruins placed: {:?}",
                placed.len(),
                placed.iter().map(|r| r.suffix).collect::<Vec<_>>()
            );
        }
    };
    let result = read_manifest(&config.assets).and_then(|manifest| {
        let report = load_maps_with(world, &paths, &manifest, &caves)?;
        Ok((report, fidelity::apply(world, &manifest, seed)))
    });
    // The server has nothing to simulate without its station: fail at startup, loudly.
    let (report, fidelity) = result.unwrap_or_else(|e| panic!("map load failed: {e:#}"));
    info!("{report}");
    info!("{fidelity}");
    world.insert_resource(atmos::overlay_icons(world.resource::<IconIndex>()));
    world.insert_resource(atmos::hotspot_icons(world.resource::<IconIndex>()));
    world.insert_resource(report);
    world.insert_resource(fidelity);
}

/// tg `/datum/map_template/load` mid-round: loads `path` onto a new z-level, runs the
/// fidelity passes over it and files it in [`MapLoadReport`]. The map pass stays open: the
/// caller registers what it needs (a shuttle's docks) and then calls
/// [`ss13_world::run_map_init`], which brings the new entities up as at round start.
/// Returns the first new z-level. Needs [`MapLoadPlugin`] (the assets) and the atmos icon
/// resources of the startup load.
// shortcut: reads the manifest again (and doors read it once more in their init), a one-off
// hitch per load; keep the manifest's index in a resource if loads become frequent.
pub fn load_template(world: &mut World, path: &Path) -> anyhow::Result<u16> {
    load_template_with(world, path, &|_, _| {})
}

/// [`load_template`] with `prepare` run on the parsed map before it spawns (a virtual domain
/// pastes its safehouse and takes its landmarks out, `ss13_game::science::bitrunning`).
pub fn load_template_with(
    world: &mut World,
    path: &Path,
    prepare: &dyn Fn(&Path, &mut ss13_assets::dmm::DmmMap),
) -> anyhow::Result<u16> {
    let assets = world
        .get_resource::<MapLoadPlugin>()
        .ok_or_else(|| anyhow::anyhow!("no MapLoadPlugin"))?
        .assets
        .clone();
    let manifest = read_manifest(&assets)?;
    let report = load_maps_with(world, &[path.to_owned()], &manifest, prepare)?;
    let first_z = report
        .maps
        .first()
        .ok_or_else(|| anyhow::anyhow!("nothing loaded"))?
        .first_z;
    let seed = world.get_resource::<MapSeed>().map_or(0, |s| s.0) ^ u64::from(first_z);
    let fidelity = fidelity::apply(world, &manifest, seed);
    info!("{report}");
    info!("{fidelity}");
    let mut total = world.get_resource_or_insert_with(MapLoadReport::default);
    for (category, n) in report.counts {
        *total.counts.entry(category).or_default() += n;
    }
    total.maps.extend(report.maps);
    Ok(first_z)
}

/// Reads and parses one generated RON file, naming the path in both errors.
pub(crate) fn read_ron<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> anyhow::Result<T> {
    let text = anyhow::Context::with_context(ss13_data::read_to_string(path), || {
        format!("reading {}", path.display())
    })?;
    anyhow::Context::with_context(ron::from_str(&text), || {
        format!("parsing {}", path.display())
    })
}
