//! Construction and integrity vars as prototype data: tools (`tool_behaviour`), stacks
//! (`/obj/item/stack`), turf construction (`baseturfs`, `floor_tile`, wall sheets and girders) and
//! structure/machine integrity, anchoring and construction state (`code/game/atom/atom_defense.dm`,
//! `code/game/objects/structures/{girders,window,grille}.dm`, `code/game/turfs/closed/walls.dm`).
//!
//! Every type of a family carries its component with all fields resolved (inherited values
//! included), so a prototype never depends on which ancestors were converted.

use bevy::prelude::*;

use crate::convert::DmTypes;
use crate::fidelity::{ext, is_under};
use crate::value::{Field, Skip, Val};

pub const TOOL_COMPONENT: &str = "dm_tool";
pub const STACK_COMPONENT: &str = "dm_stack";
pub const TURF_COMPONENT: &str = "dm_turf_build";
pub const OBJ_COMPONENT: &str = "dm_obj";
pub const TABLE_COMPONENT: &str = "dm_table";
/// `/obj/item/stack/sheet/iron`.
pub const IRON_SHEET: &str = "/obj/item/stack/sheet/iron";
pub const RAD_COMPONENT: &str = "dm_rad_insulation";
pub const DOOR_ASSEMBLY_COMPONENT: &str = "dm_door_assembly";
/// `/obj/structure/door_assembly`.
pub const DOOR_ASSEMBLY: &str = "/obj/structure/door_assembly";
const AIRLOCK: &str = "/obj/machinery/door/airlock";

/// Types the construction code spawns or turns turfs into, so `ss13-mapload convert` emits them
/// even when no converted map uses them. Fixtures convert without them; the game then skips
/// what has no prototype.
pub const CONSTRUCTION_TYPES: [&str; 32] = [
    "/turf/open/floor/plating",
    "/turf/open/floor/iron",
    // Plating built up with rods, plasteel, plastitanium (`ss13_game::reinforced_floor`).
    "/turf/open/floor/engine",
    "/turf/open/floor/engine/insulation",
    "/turf/open/floor/plating/reinforced",
    "/obj/effect/decal/cleanable/glass/plastitanium/screws",
    "/turf/closed/wall",
    "/turf/closed/wall/r_wall",
    "/turf/closed/wall/metal_foam_base",
    "/obj/structure/girder",
    "/obj/structure/girder/displaced",
    "/obj/structure/girder/reinforced",
    "/obj/structure/falsewall",
    "/obj/structure/falsewall/reinforced",
    "/obj/structure/holosign/wetsign",
    "/obj/structure/holosign/barrier",
    "/obj/structure/holosign/barrier/wetsign",
    "/obj/structure/holosign/barrier/engineering",
    "/obj/structure/holosign/barrier/atmos",
    "/obj/structure/holosign/barrier/medical",
    "/obj/structure/holosign/barrier/cyborg",
    // The forcefield projector's field (`ss13_game::devices::forcefield`).
    "/obj/structure/projected_forcefield",
    "/obj/structure/grille",
    "/obj/structure/lattice",
    "/obj/structure/lattice/catwalk",
    "/obj/structure/window/fulltile",
    IRON_SHEET,
    "/obj/item/stack/sheet/glass",
    "/obj/item/stack/sheet/plasteel",
    "/obj/item/stack/rods",
    "/obj/item/stack/tile/iron/base",
    "/obj/item/shard",
];

/// `tool_behaviour` and its speed (`/obj/item`). Only on items whose `tool_behaviour` is set.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmTool {
    /// `TOOL_*` text: `"wrench"`, `"screwdriver"`, `"crowbar"`, `"welder"`, `"cutters"`,
    /// `"multitool"`, ...
    pub behaviour: String,
    /// `toolspeed`: multiplies every `use_tool` delay.
    pub speed: f32,
    /// Welders: `max_fuel` (they start full, `starting_fuel`).
    pub max_fuel: f32,
    /// `heat` (welders 3800).
    pub heat: f32,
}

/// `/obj/item/stack` vars.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmStack {
    /// The amount a new stack of this type has (map edits override it).
    pub amount: u32,
    pub max_amount: u32,
    /// Stacks merge only with stacks of the same `merge_type` (empty: the type itself).
    pub merge_type: String,
    pub singular_name: String,
    /// Tiles: the turf they place (`/obj/item/stack/tile::turf_type`).
    pub turf_type: String,
    /// The table a table frame builds from one of these (`table_type`); empty: none.
    pub table_type: String,
    /// `full_w_class`: the weight above two thirds of `max_amount` (`get_weight_from_size`);
    /// 0: not converted, the weight is left alone.
    pub full_w_class: u32,
    /// `novariants`: the sprite does not change with the amount (`_2`, `_3` states).
    pub novariants: bool,
    /// Tiles: the dir the placed turf gets (`turf_dir`, BYOND dir bits; 0: south).
    pub turf_dir: i32,
    /// Tiles: what a tile reskins into (`tile_reskin_types`) and the dirs it can be turned to
    /// (`tile_rotate_dirs`, BYOND dir bits).
    pub tile_reskin_types: Vec<String>,
    pub tile_rotate_dirs: Vec<i32>,
    /// Wall fillings: what they reskin into (`wall_reskin_types`) and what a welder turns them
    /// back into (`made_from`).
    pub wall_reskin_types: Vec<String>,
    pub made_from: String,
}

/// Table and table frame vars (`code/game/objects/structures/tables_racks.dm`,
/// `table_frames.dm`), on `/obj/structure/table` and `/obj/structure/table_frame` and subtypes.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmTable {
    /// Tables: the frame a screwdriver leaves (`frame`).
    pub frame: String,
    /// What a wrench leaves of the frame (`framestack`, `framestackamount`).
    pub framestack: String,
    pub framestack_amount: u32,
    /// Tables: the top's material (`buildstack`, `buildstackamount`); empty: none.
    pub buildstack: String,
    pub buildstack_amount: u32,
    /// Tables: a screwdriver or wrench may take it apart (reinforced: once welded loose).
    pub deconstruction_ready: bool,
    pub can_flip: bool,
    /// Tables: the sprite sheet of the flipped table (`flipped_table_icon`), its state is
    /// `base_icon_state`.
    pub flipped_icon: String,
    pub base_icon_state: String,
    /// Tables: a grabbed mob is placed, never slammed (`slam_gently`, the operating table).
    pub slam_gently: bool,
    /// Glass tables: what breaking leaves besides the frame (`glass_shard_type`).
    pub glass_shard: String,
}

/// Turf construction vars (`/turf`).
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmTurfBuild {
    /// The DM type.
    pub path: String,
    /// `baseturfs` (a single path; lists are not supported and leave it empty).
    pub baseturf: String,
    /// `/turf/open/floor::floor_tile`: what prying the tile drops.
    pub floor_tile: String,
    pub overfloor_placed: bool,
    /// Walls: `sheet_type`, `sheet_amount`, `girder_type`, `slicing_duration` (deciseconds).
    pub sheet_type: String,
    pub sheet_amount: u32,
    pub girder_type: String,
    pub slicing_duration: f32,
    /// `explosive_resistance`: how much the turf weakens a blast passing it (walls 1,
    /// reinforced 2; `INFINITY` is dumped as 1e31).
    pub explosive_resistance: f32,
    /// `rust_resistance` (`RUST_RESISTANCE_*`): the heretic rust strength it takes to rust it.
    pub rust_resistance: f32,
    /// `turf_flags` (`NO_RUST`, ...).
    pub turf_flags: u32,
}

/// `rad_insulation` of a turf or object whose value is not `RAD_NO_INSULATION` (1): what a
/// radiation pulse passing its tile is multiplied by (`code/controllers/subsystem/radiation.dm`).
/// Absent means 1.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmRadInsulation {
    pub value: f32,
}

/// Airlock assembly vars (`code/game/objects/structures/door_assembly.dm`,
/// `door_assembly_types.dm`), on `/obj/structure/door_assembly` and its subtypes.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmDoorAssembly {
    /// The finished airlock (solid, glass).
    pub airlock_type: String,
    pub glass_type: String,
    pub base_name: String,
    /// Glass is already in.
    pub glass: bool,
    /// No glass version; `nomineral`: no mineral plating.
    pub noglass: bool,
    pub nomineral: bool,
    /// The mineral plating's sheet name (`"gold"`: `/obj/item/stack/sheet/mineral/gold`).
    pub mineral: String,
    pub multi_tile: bool,
    /// What taking it apart leaves.
    pub material_type: String,
    pub material_amt: u32,
    pub previous_assembly: String,
    pub overlays_file: String,
}

/// Integrity, anchoring and construction vars of `/obj/structure`, `/obj/machinery` and
/// `/obj/vehicle`.
#[derive(Component, Reflect, Default, Clone, Debug, PartialEq)]
pub struct DmObj {
    pub path: String,
    pub anchored: bool,
    /// `move_resist`: the `move_force` it takes to push or pull it (`MOVE_RESIST_DEFAULT` 1000,
    /// doors 2999, atmospherics `INFINITY` dumped as 1e31).
    pub move_resist: f32,
    pub max_integrity: f32,
    /// Fraction of `max_integrity` at which `atom_break` runs (0: never).
    pub integrity_failure: f32,
    /// Melee damage below this is ignored.
    pub damage_deflection: f32,
    /// `armor_type`'s `melee` rating, percent.
    pub armor_melee: f32,
    pub obj_flags: u32,
    pub resistance_flags: u32,
    /// `pass_flags_self`: what may pass it (`LETPASSTHROW`: thrown things fly over tables).
    pub pass_flags_self: u32,
    /// Girders and windows: `state` (`GIRDER_*`, `WINDOW_*`).
    pub state: i32,
    /// Girders: `stack_type`, `stack_amount`, `can_displace`.
    pub stack_type: String,
    pub stack_amount: u32,
    pub can_displace: bool,
    /// Windows: `reinf`, `fulltile`, `glass_type`, `glass_amount`, `decon_speed` (deciseconds).
    pub reinf: bool,
    pub fulltile: bool,
    pub glass_type: String,
    pub glass_amount: u32,
    pub decon_speed: f32,
    /// Grilles: `rods_type`, `rods_amount`; `broken` (pre-broken map grilles).
    pub rods_type: String,
    pub rods_amount: u32,
    pub broken: bool,
    /// Windows: `heat_resistance` (°C over 0 °C before hot air damages it).
    pub heat_resistance: f32,
    /// `armor_type`'s `bomb` rating, percent.
    pub armor_bomb: f32,
    /// `armor_type`'s `acid` rating, percent (bileworm bile).
    pub armor_acid: f32,
    /// `explosion_block` (`blocks_explosives`): how much it weakens a blast passing its tile.
    pub explosion_block: f32,
    /// False walls: `mineral`, `mineral_amount` (what taking it apart leaves) and `walltype`
    /// (the wall a screwdriver turns it into).
    pub mineral: String,
    pub mineral_amount: u32,
    pub wall_type: String,
    /// Chairs (`buildstacktype`, `buildstackamount`) and beds (`build_stack_type`,
    /// `build_stack_amount`): what taking them apart leaves.
    pub build_stack: String,
    pub build_stack_amount: u32,
    /// Chairs: `item_chair`, the item they are picked up as (empty: they are not).
    pub item_chair: String,
    /// Beds: `elevation` (mobs on it are drawn this many pixels up) and `can_deconstruct`.
    pub elevation: i32,
    pub can_deconstruct: bool,
    /// Chairs and beds: `buckle_sound`, `unbuckle_sound` (files or SFX keys; empty: none).
    pub buckle_sound: String,
    pub unbuckle_sound: String,
    /// Sinks: `capacity`, `dispensedreagent`, `has_water_reclaimer`, `reclaim_rate` (units per
    /// second); their stack is `build_stack`. Showers and toilets: `reagent_capacity`,
    /// `reagent_id`, `has_water_reclaimer` and `refill_rate` / `reclaim_rate` in the same fields.
    pub capacity: f32,
    pub dispensed_reagent: String,
    pub water_reclaimer: bool,
    pub reclaim_rate: f32,
    /// Airlocks: `assemblytype`, the assembly they are built from and leave.
    pub assembly_type: String,
    /// Reflectors: `rotation_angle`, -1 = from `dir`.
    pub rotation_angle: i32,
    /// The shuttle bar: `boot_dir`, where it throws climbers (a `dir` bit set; 0: north).
    pub boot_dir: i32,
}

#[derive(Clone, Copy)]
enum Kind {
    Text,
    /// An icon file (`{"resource": "icons/x.dmi"}`); null is empty.
    Icon,
    Path,
    Num,
    Count,
    Int,
    Bool,
    /// A list of type paths (`{"list": [{"path": ...}]}`); null is empty.
    PathList,
    /// A list of numbers; null is empty.
    IntList,
}

const TOOL_VARS: [(&str, &str, Kind); 4] = [
    ("tool_behaviour", "behaviour", Kind::Text),
    ("toolspeed", "speed", Kind::Num),
    ("max_fuel", "max_fuel", Kind::Num),
    ("heat", "heat", Kind::Num),
];

const STACK_VARS: [(&str, &str, Kind); 13] = [
    ("amount", "amount", Kind::Count),
    ("max_amount", "max_amount", Kind::Count),
    ("merge_type", "merge_type", Kind::Path),
    ("singular_name", "singular_name", Kind::Text),
    ("turf_type", "turf_type", Kind::Path),
    ("table_type", "table_type", Kind::Path),
    ("full_w_class", "full_w_class", Kind::Count),
    ("novariants", "novariants", Kind::Bool),
    ("turf_dir", "turf_dir", Kind::Int),
    ("tile_reskin_types", "tile_reskin_types", Kind::PathList),
    ("tile_rotate_dirs", "tile_rotate_dirs", Kind::IntList),
    ("wall_reskin_types", "wall_reskin_types", Kind::PathList),
    ("made_from", "made_from", Kind::Path),
];

const TABLE_VARS: [(&str, &str, Kind); 11] = [
    ("frame", "frame", Kind::Path),
    ("framestack", "framestack", Kind::Path),
    ("framestackamount", "framestack_amount", Kind::Count),
    ("buildstack", "buildstack", Kind::Path),
    ("buildstackamount", "buildstack_amount", Kind::Count),
    ("deconstruction_ready", "deconstruction_ready", Kind::Bool),
    ("can_flip", "can_flip", Kind::Bool),
    ("flipped_table_icon", "flipped_icon", Kind::Icon),
    ("base_icon_state", "base_icon_state", Kind::Text),
    ("slam_gently", "slam_gently", Kind::Bool),
    ("glass_shard_type", "glass_shard", Kind::Path),
];

/// Roots of [`DmTable`] and of the rack types the table code spawns.
const TABLE_ROOTS: [&str; 4] = [
    "/obj/structure/table",
    "/obj/structure/table_frame",
    "/obj/structure/rack",
    "/obj/item/rack_parts",
];

/// Every table, frame and rack type, and what taking them apart or building them makes, so
/// `ss13-mapload convert` emits them even when no map uses them (a frame builds any table its
/// stacks name, a table leaves its frame and stacks).
pub fn table_runtime_types(types: &DmTypes) -> Vec<String> {
    let mut out: Vec<String> = types
        .types
        .keys()
        .filter(|p| TABLE_ROOTS.iter().any(|root| is_under(p, root)))
        .cloned()
        .collect();
    let made: Vec<String> = out
        .iter()
        .flat_map(|p| ["frame", "framestack", "buildstack", "glass_shard_type"].map(|v| (p, v)))
        .filter_map(|(p, var)| type_path(types.resolved(p, var)))
        .chain(["/obj/item/stack/sheet/iron".to_owned()])
        .filter(|p| types.types.contains_key(p))
        .collect();
    out.extend(made);
    out.sort();
    out.dedup();
    out
}

const TURF_VARS: [(&str, &str, Kind); 10] = [
    ("baseturfs", "baseturf", Kind::Path),
    ("floor_tile", "floor_tile", Kind::Path),
    ("overfloor_placed", "overfloor_placed", Kind::Bool),
    ("sheet_type", "sheet_type", Kind::Path),
    ("sheet_amount", "sheet_amount", Kind::Count),
    ("girder_type", "girder_type", Kind::Path),
    ("slicing_duration", "slicing_duration", Kind::Num),
    ("explosive_resistance", "explosive_resistance", Kind::Num),
    ("rust_resistance", "rust_resistance", Kind::Num),
    ("turf_flags", "turf_flags", Kind::Count),
];

const OBJ_VARS: [(&str, &str, Kind); 28] = [
    ("anchored", "anchored", Kind::Bool),
    ("move_resist", "move_resist", Kind::Num),
    ("max_integrity", "max_integrity", Kind::Num),
    ("integrity_failure", "integrity_failure", Kind::Num),
    ("damage_deflection", "damage_deflection", Kind::Num),
    ("obj_flags", "obj_flags", Kind::Count),
    ("resistance_flags", "resistance_flags", Kind::Count),
    ("pass_flags_self", "pass_flags_self", Kind::Count),
    ("state", "state", Kind::Int),
    ("stack_type", "stack_type", Kind::Path),
    ("stack_amount", "stack_amount", Kind::Count),
    ("can_displace", "can_displace", Kind::Bool),
    ("reinf", "reinf", Kind::Bool),
    ("fulltile", "fulltile", Kind::Bool),
    ("glass_type", "glass_type", Kind::Path),
    ("glass_amount", "glass_amount", Kind::Count),
    ("decon_speed", "decon_speed", Kind::Num),
    ("rods_type", "rods_type", Kind::Path),
    ("rods_amount", "rods_amount", Kind::Count),
    ("broken", "broken", Kind::Bool),
    ("armor_type", "armor_melee", Kind::Num),
    ("armor_type", "armor_bomb", Kind::Num),
    ("armor_type", "armor_acid", Kind::Num),
    ("heat_resistance", "heat_resistance", Kind::Num),
    ("explosion_block", "explosion_block", Kind::Num),
    ("mineral", "mineral", Kind::Path),
    ("mineral_amount", "mineral_amount", Kind::Count),
    ("walltype", "wall_type", Kind::Path),
];

const DOOR_ASSEMBLY_VARS: [(&str, &str, Kind); 12] = [
    ("airlock_type", "airlock_type", Kind::Path),
    ("glass_type", "glass_type", Kind::Path),
    ("base_name", "base_name", Kind::Text),
    ("glass", "glass", Kind::Bool),
    ("noglass", "noglass", Kind::Bool),
    ("nomineral", "nomineral", Kind::Bool),
    ("mineral", "mineral", Kind::Text),
    ("multi_tile", "multi_tile", Kind::Bool),
    ("material_type", "material_type", Kind::Path),
    ("material_amt", "material_amt", Kind::Count),
    ("previous_assembly", "previous_assembly", Kind::Path),
    ("overlays_file", "overlays_file", Kind::Icon),
];

const AIRLOCK_VARS: [(&str, &str, Kind); 1] = [("assemblytype", "assembly_type", Kind::Path)];

const REFLECTOR: &str = "/obj/structure/reflector";
const REFLECTOR_VARS: [(&str, &str, Kind); 1] = [("rotation_angle", "rotation_angle", Kind::Int)];

const SHUTTLE_BAR: &str = "/obj/structure/table/wood/shuttle_bar";
const SHUTTLE_BAR_VARS: [(&str, &str, Kind); 1] = [("boot_dir", "boot_dir", Kind::Int)];

const CHAIR_VARS: [(&str, &str, Kind); 5] = [
    ("buildstacktype", "build_stack", Kind::Path),
    ("buildstackamount", "build_stack_amount", Kind::Count),
    ("item_chair", "item_chair", Kind::Path),
    ("buckle_sound", "buckle_sound", Kind::Text),
    ("unbuckle_sound", "unbuckle_sound", Kind::Text),
];

const BED_VARS: [(&str, &str, Kind); 6] = [
    ("build_stack_type", "build_stack", Kind::Path),
    ("build_stack_amount", "build_stack_amount", Kind::Count),
    ("elevation", "elevation", Kind::Int),
    ("can_deconstruct", "can_deconstruct", Kind::Bool),
    ("buckle_sound", "buckle_sound", Kind::Text),
    ("unbuckle_sound", "unbuckle_sound", Kind::Text),
];

const SINK_VARS: [(&str, &str, Kind); 6] = [
    ("buildstacktype", "build_stack", Kind::Path),
    ("buildstackamount", "build_stack_amount", Kind::Count),
    ("capacity", "capacity", Kind::Num),
    ("dispensedreagent", "dispensed_reagent", Kind::Path),
    ("has_water_reclaimer", "water_reclaimer", Kind::Bool),
    ("reclaim_rate", "reclaim_rate", Kind::Num),
];

const SHOWER_VARS: [(&str, &str, Kind); 4] = [
    ("reagent_capacity", "capacity", Kind::Num),
    ("reagent_id", "dispensed_reagent", Kind::Path),
    ("has_water_reclaimer", "water_reclaimer", Kind::Bool),
    ("refill_rate", "reclaim_rate", Kind::Num),
];

const TOILET_VARS: [(&str, &str, Kind); 4] = [
    ("reagent_capacity", "capacity", Kind::Num),
    ("reagent_id", "dispensed_reagent", Kind::Path),
    ("has_water_reclaimer", "water_reclaimer", Kind::Bool),
    ("reclaim_rate", "reclaim_rate", Kind::Num),
];

/// What bathrooms, curtains, mirrors, signs, plaques and statues leave behind or hold
/// (`crate::plumbing`, `crate::decor` of `ss13_game`).
const DECOR_RUNTIME_TYPES: [&str; 24] = [
    "/obj/item/stock_parts/water_recycler",
    "/obj/item/stack/sheet/iron",
    "/obj/item/food/urinalcake",
    "/obj/item/wallframe/urinal",
    "/obj/item/wallframe/mirror",
    "/obj/item/wallframe/mirror/broken",
    "/obj/item/shard",
    "/obj/item/sign",
    "/obj/item/plaque",
    "/obj/item/stack/sheet/cloth",
    "/obj/item/stack/sheet/plastic",
    "/obj/item/stack/rods",
    "/obj/item/stack/sheet/mineral/uranium",
    "/obj/item/stack/sheet/mineral/plasma",
    "/obj/item/stack/sheet/mineral/gold",
    "/obj/item/stack/sheet/mineral/silver",
    "/obj/item/stack/sheet/mineral/diamond",
    "/obj/item/stack/sheet/mineral/bananium",
    "/obj/item/stack/sheet/mineral/sandstone",
    "/obj/item/stack/sheet/mineral/snow",
    "/obj/item/stack/sheet/bronze",
    "/obj/item/stack/sheet/mineral/metal_hydrogen",
    "/obj/item/stack/sheet/mineral/zaukerite",
    "/obj/item/stack/sheet/mineral/wood",
];

/// Every tile and wall filling type, the turfs the tiles lay and what fillings are welded back
/// into, so `ss13-mapload convert` emits them even when no map uses them (a tile or filling is
/// reskinned in hand into any of its `tile_reskin_types` / `wall_reskin_types`).
pub fn stack_runtime_types(types: &DmTypes) -> Vec<String> {
    let mut out: Vec<String> = types
        .types
        .keys()
        .filter(|p| {
            is_under(p, "/obj/item/stack/tile") || is_under(p, "/obj/item/stack/wall_filling")
        })
        .cloned()
        .collect();
    let made: Vec<String> = out
        .iter()
        .flat_map(|p| ["turf_type", "made_from"].map(|v| (p, v)))
        .filter_map(|(p, var)| type_path(types.resolved(p, var)))
        .filter(|p| !p.is_empty())
        .collect();
    out.extend(made);
    out.retain(|p| types.types.contains_key(p));
    out.sort();
    out.dedup();
    out
}

/// Every chair and bed type, the chairs' items and what taking them apart leaves, so
/// `ss13-mapload convert` emits them even when no map uses them (a chair is picked up as its
/// `item_chair`, which is set down as the chair again).
pub fn furniture_runtime_types(types: &DmTypes) -> Vec<String> {
    let mut out: Vec<String> = types
        .types
        .keys()
        .filter(|p| {
            [
                "/obj/structure/chair",
                "/obj/item/chair",
                "/obj/structure/bed",
            ]
            .iter()
            .any(|root| is_under(p, root))
        })
        .cloned()
        .collect();
    // A sink, shower or toilet taken apart or pried leaves its water recycler; the rest of the
    // bathroom and decor debris.
    out.extend(
        DECOR_RUNTIME_TYPES
            .into_iter()
            .filter(|p| types.types.contains_key(*p))
            .map(str::to_owned),
    );
    let made: Vec<String> = out
        .iter()
        .flat_map(|p| ["buildstacktype", "build_stack_type"].map(|v| (p, v)))
        .chain(
            types
                .types
                .keys()
                .filter(|p| is_under(p, "/obj/structure/sink"))
                .map(|p| (p, "buildstacktype")),
        )
        .filter_map(|(p, var)| type_path(types.resolved(p, var)))
        .filter(|p| types.types.contains_key(p))
        .collect();
    out.extend(made);
    out.sort();
    out.dedup();
    out
}

/// The airlock types an airlock painter paints with (`available_paint_jobs`), in tg's order.
pub const PAINT_JOBS: [(&str, &str); 16] = [
    ("Public", "/obj/machinery/door/airlock/public"),
    ("Engineering", "/obj/machinery/door/airlock/engineering"),
    ("Atmospherics", "/obj/machinery/door/airlock/atmos"),
    ("Security", "/obj/machinery/door/airlock/security"),
    ("Command", "/obj/machinery/door/airlock/command"),
    ("Medical", "/obj/machinery/door/airlock/medical"),
    ("Virology", "/obj/machinery/door/airlock/virology"),
    ("Research", "/obj/machinery/door/airlock/research"),
    ("Hydroponics", "/obj/machinery/door/airlock/hydroponics"),
    ("Freezer", "/obj/machinery/door/airlock/freezer"),
    ("Science", "/obj/machinery/door/airlock/science"),
    ("Mining", "/obj/machinery/door/airlock/mining"),
    ("Maintenance", "/obj/machinery/door/airlock/maintenance"),
    ("External", "/obj/machinery/door/airlock/external"),
    (
        "External Maintenance",
        "/obj/machinery/door/airlock/maintenance/external",
    ),
    ("Standard", "/obj/machinery/door/airlock"),
];

/// Every airlock assembly type, the airlocks they build and leave, the painter's airlock types
/// and their assemblies, and what building and taking them apart uses
/// (`ss13_game::airlock_construction`), so `ss13-mapload convert` emits them even when no map
/// uses them.
pub fn door_assembly_runtime_types(types: &DmTypes) -> Vec<String> {
    let mut out: Vec<String> = types
        .types
        .keys()
        .filter(|p| is_under(p, DOOR_ASSEMBLY))
        .cloned()
        .collect();
    out.extend(PAINT_JOBS.iter().map(|(_, p)| (*p).to_owned()));
    let made: Vec<String> = out
        .iter()
        .flat_map(|p| {
            [
                "airlock_type",
                "glass_type",
                "material_type",
                "previous_assembly",
                "assemblytype",
            ]
            .map(|v| (p, v))
        })
        .filter_map(|(p, var)| type_path(types.resolved(p, var)))
        .chain(
            [
                "/obj/item/electronics/airlock",
                "/obj/item/airlock_painter",
                "/obj/item/stack/cable_coil",
                "/obj/item/stack/sheet/iron",
                "/obj/item/stack/sheet/glass",
                "/obj/item/stack/sheet/rglass",
                "/obj/item/shard",
            ]
            .map(str::to_owned),
        )
        .collect();
    out.extend(made);
    out.retain(|p| types.types.contains_key(p));
    out.sort();
    out.dedup();
    out
}

/// A dumped value as a number: plain numbers and constant expressions the extractor kept as
/// text (`{"expr": "50"}`); null is 0.
fn number(v: Option<&serde_json::Value>) -> Option<f64> {
    match v {
        None | Some(serde_json::Value::Null) => Some(0.0),
        Some(serde_json::Value::Number(n)) => n.as_f64(),
        Some(serde_json::Value::Object(o)) => o.get("expr")?.as_str()?.trim().parse().ok(),
        Some(_) => None,
    }
}

/// A dumped type path (`{"path": ...}` or a constant `{"expr": "/a/b"}`); null is empty.
fn type_path(v: Option<&serde_json::Value>) -> Option<String> {
    match v {
        None | Some(serde_json::Value::Null) => Some(String::new()),
        Some(serde_json::Value::Object(o)) => {
            let p = o.get("path").or_else(|| o.get("expr"))?.as_str()?;
            p.starts_with('/').then(|| p.to_owned())
        }
        Some(_) => None,
    }
}

fn ron_str(s: &str) -> String {
    ron::to_string(s).expect("strings always serialize")
}

fn value_ron(kind: Kind, v: Option<&serde_json::Value>) -> Option<String> {
    Some(match kind {
        Kind::Text => match v {
            Some(serde_json::Value::String(s)) => ron_str(s),
            None | Some(serde_json::Value::Null) => ron_str(""),
            _ => return None,
        },
        Kind::Path => ron_str(&type_path(v)?),
        Kind::Icon => match v {
            Some(serde_json::Value::Object(o)) => ron_str(o.get("resource")?.as_str()?),
            None | Some(serde_json::Value::Null) => ron_str(""),
            _ => return None,
        },
        Kind::Num => format!("{:?}", number(v)? as f32),
        Kind::Count => (number(v)?.max(0.0) as u32).to_string(),
        Kind::Int => (number(v)? as i32).to_string(),
        Kind::Bool => (number(v)? != 0.0).to_string(),
        Kind::PathList => {
            let items = list_items(v)?;
            let paths: Vec<String> = items
                .iter()
                .filter_map(|i| type_path(Some(i)))
                .filter(|p| !p.is_empty())
                .collect();
            ron::to_string(&paths).expect("strings always serialize")
        }
        Kind::IntList => {
            let items = list_items(v)?;
            let nums: Vec<i32> = items
                .iter()
                .filter_map(|i| number(Some(i)))
                .map(|n| n as i32)
                .collect();
            ron::to_string(&nums).expect("numbers always serialize")
        }
    })
}

/// The items of a dumped list (`{"list": [...]}`); null is empty, anything else is not a list.
fn list_items(v: Option<&serde_json::Value>) -> Option<Vec<serde_json::Value>> {
    match v {
        None | Some(serde_json::Value::Null) => Some(Vec::new()),
        Some(serde_json::Value::Object(o)) => Some(o.get("list")?.as_array()?.clone()),
        Some(_) => None,
    }
}

fn fields(
    types: &DmTypes,
    path: &str,
    component: &'static str,
    vars: &[(&'static str, &'static str, Kind)],
    out: &mut Vec<Field>,
) {
    for &(var, key, kind) in vars {
        let value = if var == "armor_type" {
            // The rating of the armor datum (`armor_<rating>`), not the path.
            let armor = type_path(types.resolved(path, var)).unwrap_or_default();
            let rating = key.trim_start_matches("armor_");
            let value = number(types.resolved(&armor, rating)).unwrap_or(0.0);
            Some(format!("{:?}", value as f32))
        } else {
            value_ron(kind, types.resolved(path, var))
        };
        if let Some(ron) = value {
            out.push(ext(component, key, ron));
        }
    }
}

/// Converter fields of `path`.
pub fn type_fields(types: &DmTypes, path: &str) -> Vec<Field> {
    let mut out = Vec::new();
    if !types.types.contains_key(path) {
        return out;
    }
    if is_under(path, "/turf") || is_under(path, "/obj") {
        // `null` (platforms) is read as no insulation: DM's `insulation *= null` zeroes the
        // pulse, a full block nobody meant for a half wall.
        let value = match types.resolved(path, "rad_insulation") {
            None | Some(serde_json::Value::Null) => None,
            v => number(v),
        };
        if let Some(v) = value.filter(|&v| v != 1.0) {
            out.push(ext(RAD_COMPONENT, "value", format!("{:?}", v as f32)));
        }
    }
    if is_under(path, "/obj/item") {
        let behaviour = types.resolved(path, "tool_behaviour");
        if behaviour.is_some_and(|b| b.is_string()) {
            fields(types, path, TOOL_COMPONENT, &TOOL_VARS, &mut out);
        }
        if is_under(path, "/obj/item/stack") {
            fields(types, path, STACK_COMPONENT, &STACK_VARS, &mut out);
        }
    } else if is_under(path, "/turf") {
        out.push(ext(TURF_COMPONENT, "path", ron_str(path)));
        fields(types, path, TURF_COMPONENT, &TURF_VARS, &mut out);
    } else if is_under(path, "/obj/structure")
        || is_under(path, "/obj/machinery")
        || is_under(path, "/obj/vehicle")
    {
        out.push(ext(OBJ_COMPONENT, "path", ron_str(path)));
        fields(types, path, OBJ_COMPONENT, &OBJ_VARS, &mut out);
        if is_under(path, "/obj/structure/table") || is_under(path, "/obj/structure/table_frame") {
            fields(types, path, TABLE_COMPONENT, &TABLE_VARS, &mut out);
        }
        if is_under(path, DOOR_ASSEMBLY) {
            fields(
                types,
                path,
                DOOR_ASSEMBLY_COMPONENT,
                &DOOR_ASSEMBLY_VARS,
                &mut out,
            );
        }
        if is_under(path, AIRLOCK) {
            fields(types, path, OBJ_COMPONENT, &AIRLOCK_VARS, &mut out);
        }
        if is_under(path, REFLECTOR) {
            fields(types, path, OBJ_COMPONENT, &REFLECTOR_VARS, &mut out);
        }
        if is_under(path, SHUTTLE_BAR) {
            fields(types, path, OBJ_COMPONENT, &SHUTTLE_BAR_VARS, &mut out);
        }
        if is_under(path, "/obj/structure/chair") {
            fields(types, path, OBJ_COMPONENT, &CHAIR_VARS, &mut out);
        }
        if is_under(path, "/obj/structure/bed") {
            fields(types, path, OBJ_COMPONENT, &BED_VARS, &mut out);
        }
        if is_under(path, "/obj/structure/sink") {
            fields(types, path, OBJ_COMPONENT, &SINK_VARS, &mut out);
        }
        if is_under(path, "/obj/machinery/shower") {
            fields(types, path, OBJ_COMPONENT, &SHOWER_VARS, &mut out);
        }
        if is_under(path, "/obj/structure/toilet") {
            fields(types, path, OBJ_COMPONENT, &TOILET_VARS, &mut out);
        }
    }
    out
}

/// `.dmm` var edits: a stack's `amount`, a reflector's `rotation_angle`, a shuttle bar's
/// `boot_dir`.
pub fn ext_field(path: &str, var: &str, value: Val) -> Result<Field, Skip> {
    let int_var = if var == "rotation_angle" && is_under(path, REFLECTOR) {
        Some("rotation_angle")
    } else if var == "boot_dir" && is_under(path, SHUTTLE_BAR) {
        Some("boot_dir")
    } else {
        None
    };
    if let Some(key) = int_var {
        return match value {
            Val::Num(n) => Ok(ext(OBJ_COMPONENT, key, (n as i32).to_string())),
            _ => Err(Skip::Unsupported),
        };
    }
    if var != "amount" || !is_under(path, "/obj/item/stack") {
        return Err(Skip::UnknownVar);
    }
    match value {
        Val::Num(n) => Ok(ext(
            STACK_COMPONENT,
            "amount",
            (n.max(0.0) as u32).to_string(),
        )),
        _ => Err(Skip::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPES: &str = r##"{
      "schema": 3,
      "types": {
        "/datum": { "parent": null },
        "/datum/armor": { "parent": "/datum", "declared_vars": { "melee": { "expr": "0" } } },
        "/datum/armor/structure_window": { "parent": "/datum/armor", "declared_vars": {
            "melee": { "expr": "50" } } },
        "/atom": { "parent": "/datum", "declared_vars": { "max_integrity": 500,
            "armor_type": { "expr": "/datum/armor" }, "integrity_failure": 0,
            "damage_deflection": 0, "resistance_flags": 0, "baseturfs": null } },
        "/obj": { "parent": "/atom", "declared_vars": { "obj_flags": 2, "anchored": 0 } },
        "/obj/item": { "parent": "/obj", "declared_vars": { "tool_behaviour": null,
            "toolspeed": 1, "heat": 0 } },
        "/obj/item/wrench": { "parent": "/obj/item", "declared_vars": {
            "tool_behaviour": "wrench" } },
        "/obj/item/weldingtool": { "parent": "/obj/item", "declared_vars": {
            "tool_behaviour": "welder", "max_fuel": 20, "heat": 3800 } },
        "/obj/item/stack": { "parent": "/obj/item", "declared_vars": { "amount": 1,
            "max_amount": 50, "merge_type": null } },
        "/obj/item/stack/rods": { "parent": "/obj/item/stack", "declared_vars": {
            "merge_type": { "path": "/obj/item/stack/rods" }, "singular_name": "iron rod" } },
        "/obj/structure": { "parent": "/obj", "declared_vars": { "anchored": 1,
            "max_integrity": 300 } },
        "/obj/structure/window": { "parent": "/obj/structure", "declared_vars": {
            "armor_type": { "expr": "/datum/armor/structure_window" }, "max_integrity": 50,
            "state": 0, "reinf": 0, "glass_type": { "path": "/obj/item/stack/sheet/glass" },
            "glass_amount": 1, "decon_speed": 30 } },
        "/turf": { "parent": "/atom", "declared_vars": {
            "baseturfs": { "path": "/turf/baseturf_bottom" } } },
        "/turf/open": { "parent": "/turf" },
        "/turf/open/floor": { "parent": "/turf/open", "declared_vars": {
            "baseturfs": { "path": "/turf/open/floor/plating" }, "overfloor_placed": 1 } }
      }
    }"##;

    #[test]
    fn construction_vars_resolve_through_inheritance() {
        let types = DmTypes::parse(TYPES.as_bytes()).unwrap();
        let ron = |path| crate::value::patch_ron(&type_fields(&types, path));
        assert_eq!(ron("/obj/item"), "{}", "no tool, no stack");
        assert_eq!(
            ron("/obj/item/weldingtool"),
            r#"{"dm_tool": (behaviour: "welder", speed: 1.0, max_fuel: 20.0, heat: 3800.0)}"#
        );
        assert!(ron("/obj/item/stack/rods").contains(
            r#""dm_stack": (amount: 1, max_amount: 50, merge_type: "/obj/item/stack/rods", singular_name: "iron rod", turf_type: "", table_type: "", full_w_class: 0, novariants: false, turf_dir: 0, tile_reskin_types: [], tile_rotate_dirs: [], wall_reskin_types: [], made_from: "")"#
        ));
        let window = ron("/obj/structure/window");
        assert!(window.contains("max_integrity: 50.0"), "{window}");
        assert!(window.contains("armor_melee: 50.0"), "{window}");
        assert!(window.contains("anchored: true"), "{window}");
        assert!(window.contains(r#"glass_type: "/obj/item/stack/sheet/glass""#));
        let floor = ron("/turf/open/floor");
        assert!(
            floor.contains(r#"baseturf: "/turf/open/floor/plating""#),
            "{floor}"
        );
        assert!(floor.contains("overfloor_placed: true"));
        assert_eq!(
            ext_field("/obj/item/stack/rods", "amount", Val::Num(20.0)),
            Ok(ext(STACK_COMPONENT, "amount", "20"))
        );
        assert_eq!(
            ext_field("/obj/structure/window", "amount", Val::Num(20.0)),
            Err(Skip::UnknownVar)
        );
    }

    #[test]
    fn rad_insulation_is_emitted_only_when_it_insulates() {
        let types = DmTypes::parse(
            br##"{ "schema": 3, "types": {
              "/datum": { "parent": null },
              "/atom": { "parent": "/datum", "declared_vars": { "rad_insulation": 1 } },
              "/turf": { "parent": "/atom" },
              "/turf/closed": { "parent": "/turf", "declared_vars": { "rad_insulation": 0.7 } },
              "/turf/open": { "parent": "/turf" },
              "/obj": { "parent": "/atom" },
              "/obj/structure": { "parent": "/obj" },
              "/obj/structure/platform": { "parent": "/obj/structure", "declared_vars": {
                  "rad_insulation": null } }
            } }"##,
        )
        .unwrap();
        let rad = |path| {
            type_fields(&types, path)
                .into_iter()
                .find(|f| matches!(f, Field::Ext { component, .. } if *component == RAD_COMPONENT))
        };
        assert_eq!(
            rad("/turf/closed"),
            Some(ext(RAD_COMPONENT, "value", "0.7"))
        );
        assert_eq!(rad("/turf/open"), None);
        assert_eq!(rad("/obj/structure/platform"), None);
    }

    #[test]
    fn tables_bring_their_frames_and_stacks() {
        let types = DmTypes::parse(
            br##"{ "schema": 3, "types": {
              "/datum": { "parent": null },
              "/atom": { "parent": "/datum" },
              "/obj": { "parent": "/atom" },
              "/obj/item": { "parent": "/obj" },
              "/obj/item/stack": { "parent": "/obj/item" },
              "/obj/item/stack/rods": { "parent": "/obj/item/stack" },
              "/obj/item/stack/sheet/iron": { "parent": "/obj/item/stack" },
              "/obj/item/stack/sheet/glass": { "parent": "/obj/item/stack" },
              "/obj/item/shard": { "parent": "/obj/item" },
              "/obj/item/rack_parts": { "parent": "/obj/item" },
              "/obj/structure": { "parent": "/obj" },
              "/obj/structure/table": { "parent": "/obj/structure", "declared_vars": {
                  "frame": { "path": "/obj/structure/table_frame" },
                  "framestack": { "path": "/obj/item/stack/rods" },
                  "buildstack": { "path": "/obj/item/stack/sheet/iron" } } },
              "/obj/structure/table/glass": { "parent": "/obj/structure/table", "declared_vars": {
                  "buildstack": { "path": "/obj/item/stack/sheet/glass" },
                  "glass_shard_type": { "path": "/obj/item/shard" } } },
              "/obj/structure/table_frame": { "parent": "/obj/structure" },
              "/obj/structure/rack": { "parent": "/obj/structure" },
              "/obj/structure/girder": { "parent": "/obj/structure" }
            } }"##,
        )
        .unwrap();
        let got = table_runtime_types(&types);
        for want in [
            "/obj/structure/table",
            "/obj/structure/table/glass",
            "/obj/structure/table_frame",
            "/obj/structure/rack",
            "/obj/item/rack_parts",
            "/obj/item/stack/rods",
            "/obj/item/stack/sheet/iron",
            "/obj/item/stack/sheet/glass",
            "/obj/item/shard",
        ] {
            assert!(got.iter().any(|p| p == want), "{want} missing from {got:?}");
        }
        assert!(!got.iter().any(|p| p == "/obj/structure/girder"));
    }

    #[test]
    fn chairs_and_beds_bring_their_stacks_and_items() {
        let types = DmTypes::parse(
            br##"{ "schema": 3, "types": {
              "/datum": { "parent": null },
              "/atom": { "parent": "/datum" },
              "/obj": { "parent": "/atom" },
              "/obj/item": { "parent": "/obj" },
              "/obj/item/stack": { "parent": "/obj/item" },
              "/obj/item/stack/sheet/iron": { "parent": "/obj/item/stack" },
              "/obj/item/stack/sheet/mineral/wood": { "parent": "/obj/item/stack" },
              "/obj/item/chair": { "parent": "/obj/item" },
              "/obj/structure": { "parent": "/obj" },
              "/obj/structure/chair": { "parent": "/obj/structure", "declared_vars": {
                  "buildstacktype": { "path": "/obj/item/stack/sheet/iron" },
                  "buildstackamount": 1, "item_chair": { "path": "/obj/item/chair" } } },
              "/obj/structure/chair/comfy": { "parent": "/obj/structure/chair",
                  "declared_vars": { "buildstackamount": 2, "item_chair": null } },
              "/obj/structure/bed": { "parent": "/obj/structure", "declared_vars": {
                  "build_stack_type": { "path": "/obj/item/stack/sheet/mineral/wood" },
                  "build_stack_amount": 2, "elevation": 8, "can_deconstruct": 1 } },
              "/obj/structure/girder": { "parent": "/obj/structure" }
            } }"##,
        )
        .unwrap();
        let got = furniture_runtime_types(&types);
        for want in [
            "/obj/structure/chair",
            "/obj/structure/chair/comfy",
            "/obj/item/chair",
            "/obj/structure/bed",
            "/obj/item/stack/sheet/iron",
            "/obj/item/stack/sheet/mineral/wood",
        ] {
            assert!(got.iter().any(|p| p == want), "{want} missing from {got:?}");
        }
        assert!(!got.iter().any(|p| p == "/obj/structure/girder"));
        let ron = |path| crate::value::patch_ron(&type_fields(&types, path));
        let comfy = ron("/obj/structure/chair/comfy");
        assert!(
            comfy.contains(r#"build_stack: "/obj/item/stack/sheet/iron""#),
            "{comfy}"
        );
        assert!(comfy.contains("build_stack_amount: 2"), "{comfy}");
        assert!(comfy.contains(r#"item_chair: """#), "{comfy}");
        let bed = ron("/obj/structure/bed");
        assert!(bed.contains("elevation: 8"), "{bed}");
        assert!(bed.contains("can_deconstruct: true"), "{bed}");
        assert!(
            bed.contains(r#"build_stack: "/obj/item/stack/sheet/mineral/wood""#),
            "{bed}"
        );
    }

    #[test]
    fn showers_and_toilets_read_their_water_vars() {
        let types = DmTypes::parse(
            br##"{ "schema": 3, "types": {
              "/datum": { "parent": null },
              "/atom": { "parent": "/datum" },
              "/obj": { "parent": "/atom" },
              "/obj/item": { "parent": "/obj" },
              "/obj/item/stock_parts/water_recycler": { "parent": "/obj/item" },
              "/obj/item/sign": { "parent": "/obj/item" },
              "/obj/machinery": { "parent": "/obj" },
              "/obj/machinery/shower": { "parent": "/obj/machinery", "declared_vars": {
                  "reagent_capacity": 200, "refill_rate": 0.5, "has_water_reclaimer": 1,
                  "reagent_id": { "path": "/datum/reagent/water" } } },
              "/obj/structure": { "parent": "/obj" },
              "/obj/structure/toilet": { "parent": "/obj/structure", "declared_vars": {
                  "reagent_capacity": 200, "reclaim_rate": 0.5, "has_water_reclaimer": 1,
                  "reagent_id": { "path": "/datum/reagent/water" } } },
              "/obj/structure/toilet/greyscale": { "parent": "/obj/structure/toilet",
                  "declared_vars": { "has_water_reclaimer": 0 } }
            } }"##,
        )
        .unwrap();
        let ron = |path| crate::value::patch_ron(&type_fields(&types, path));
        let shower = ron("/obj/machinery/shower");
        assert!(shower.contains("capacity: 200.0"), "{shower}");
        assert!(shower.contains("reclaim_rate: 0.5"), "{shower}");
        assert!(shower.contains("water_reclaimer: true"), "{shower}");
        assert!(
            shower.contains(r#"dispensed_reagent: "/datum/reagent/water""#),
            "{shower}"
        );
        let greyscale = ron("/obj/structure/toilet/greyscale");
        assert!(greyscale.contains("water_reclaimer: false"), "{greyscale}");
        assert!(greyscale.contains("reclaim_rate: 0.5"), "{greyscale}");
        let got = furniture_runtime_types(&types);
        for want in ["/obj/item/stock_parts/water_recycler", "/obj/item/sign"] {
            assert!(got.iter().any(|p| p == want), "{want} missing from {got:?}");
        }
    }
}
