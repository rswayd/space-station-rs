//! General MOD modules (server), after tg `code/modules/mod/modules/modules_general.dm` (the
//! storages, jetpacks, EMP shields, flashlight, longfall and shock absorber are
//! [`super::modules`], the DNA lock [`super::ninja`]):
//!
//! - burger dispenser (`dispenser`): used, a plain burger in the wearer's hands.
//! - thermal regulator: on, it pulls the wearer's body temperature towards its setting
//!   (20-45 °C) at the space suit regulator's rate.
//! - joint torsion ratchet: with the boots sealed, each step the wearer walks (not floating,
//!   flying, thrown, lying or buckled) charges the core 22.5 J, per module installed.
//! - ionic jump jet: used, after a 1 s shaking `do_after` the wearer rockets one level up with
//!   five seconds of zero gravity ([`JumpJetted`]) and a jet plume, and the suit's jetpack
//!   turns on; an interrupted launch is on a 3 s cooldown only.
//! - eating apparatus (`mouthhole`): installs only on a helmet or mask covering the mouth and
//!   takes `HEADCOVERSMOUTH`/`MASKCOVERSMOUTH` and `PEPPERPROOF` off it, sealed or not, until
//!   it is removed.
//! - plasma stabilizer: while the suit is worn its wearer counts as head-sealed against plasma
//!   self-ignition (`TRAIT_HEAD_ATMOS_SEALED`); the sealed helmet shows a violet visor.
//! - glove translator (`signlang_radio`): sealed gloves give `TRAIT_CAN_SIGN_ON_COMMS`.
//! - status readout: a sealed back plays a flatline when the wearer dies and, with its sensor
//!   booster (configurable), gives `TRAIT_MULTIZ_SUIT_SENSORS`.
//! - recyclers (`recycler`, `recycler/donk`): on, trash, shards, lights, broken bottles, casings
//!   and cigarette butts on the wearer's tile become materials (silo materials; the Donk one
//!   iron at 0.7); selected, a middle click on a storage or an adjacent open turf dispenses
//!   every whole sheet (the Donk one a mini box of riot darts per 12.5 sheets of iron).
// shortcut: the status readout's tgui panel (vitals, DNA, viruses) is not drawn; trash is
// picked up on the wearer's tile every tick instead of on `COMSIG_ATOM_ENTERED` (a freshly
// spawned item goes at once, not 0.5 s later).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmClothing, DmItem, DmMaterials};
use ss13_shared::TilePos;
use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
use ss13_shared::chat::{ChatChannel, Span};
use ss13_shared::protocol::InventorySlot;
use ss13_world::{Moved, SpatialIndex};

use super::ModJob;
use super::ModuleConfig;
use super::modules::{Kind, ModModule, SelectUse, def_of, drain_power};
use super::server::{ModSuit, add_charge, name, worn_suit};
use crate::clothing::cover::{HEADCOVERSMOUTH, MASKCOVERSMOUTH, PEPPERPROOF};
use crate::construction::Job;
use crate::death::TimeOfDeath;
use crate::effects::temp_visual::{BELOW_MOB_LAYER, Visual};
use crate::inventory::Inventory;
use crate::tools::{Actor, DoAfter, do_after, now};

/// `DEFAULT_CHARGE_DRAIN * 0.45`: the joint torsion ratchet's `power_per_step`, joules.
pub const POWER_PER_STEP: f64 = 22.5;
const BURGER: &str = "/obj/item/food/burger/plain";
const CLICK: &str = "sound/machines/click.ogg";
const ROCKET: &str = "sound/vehicles/rocketlaunch.ogg";
const FLATLINE: &str = "sound/effects/flatline3.ogg";
const MICROWAVE_END: &str = "sound/machines/microwave/microwave-end.ogg";
const BUZZ_SIGH: &str = "sound/machines/buzz/buzz-sigh.ogg";
/// `SFX_RUSTLE`.
const RUSTLE: &str = "rustle";
const T0C: f64 = 273.15;
/// The thermal regulator's `min_temp` (`T20C`) and `max_temp`.
const THERMAL_MIN: f64 = 293.15;
const THERMAL_MAX: f64 = 318.15;
/// `/datum/status_effect/jump_jet` `duration`, seconds.
const JUMP_JET_SECS: f64 = 5.0;
/// `FAILED_ACTIVATION_COOLDOWN`, seconds.
const FAILED_COOLDOWN_SECS: f64 = 3.0;
/// The jump jet's launch `do_after`, deciseconds.
const LAUNCH_DS: f32 = 10.0;
/// `Shake(duration = 1 SECONDS)`: `shake_interval` 0.02 s, ±2 px.
const SHAKE_STEPS: usize = 49;
const SHAKE_INTERVAL_DS: f32 = 0.2;
const SHAKE_PX: f32 = 2.0;
/// `COLOR_VIOLET`.
const VIOLET: [u8; 4] = [0xB9, 0x00, 0xF7, 0xFF];
/// `SHEET_MATERIAL_AMOUNT`; `MAX_STACK_SIZE`.
const SHEET: f32 = 100.0;
const MAX_STACK: u32 = 50;
/// The recycler's `allowed_item_types`.
const RECYCLABLE: [&str; 6] = [
    "/obj/item/trash",
    "/obj/item/shard",
    "/obj/item/light",
    "/obj/item/broken_bottle",
    "/obj/item/ammo_casing",
    "/obj/item/cigbutt",
];
/// The Donk recycler's `efficiency`, `accepted_mats`, `ammobox_type` and `required_amount`.
const DONK_EFFICIENCY: f32 = 0.7;
const IRON: &str = "/datum/material/iron";
pub const DONK_AMMO_BOX: &str = "/obj/item/ammo_box/foambox/riot/mini";
const DONK_COST: f32 = 1250.0;

/// `/obj/effect/temp_visual/mook_dust` (the longfall's landing).
pub const MOOK_DUST: Visual = Visual {
    layer: BELOW_MOB_LAYER,
    offset: [-16, -16],
    ..Visual::new("icons/mob/simple/jungle/mook.dmi", "mook_leap_cloud", 1.0)
};
/// `/obj/effect/temp_visual/jet_plume`.
const JET_PLUME: Visual = Visual {
    layer: BELOW_MOB_LAYER,
    ..Visual::new("icons/effects/effects.dmi", "jet_plume", 0.4)
};

/// The thermal regulator's `temperature_setting`, kelvin.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ThermalSetting(pub f64);

/// The status readout's `sensor_boost`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorBoost(pub bool);

/// On a wearer whose sealed boots carry joint torsion ratchets (`COMSIG_MOVABLE_MOVED`): its
/// control unit.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratcheting(pub Entity);

/// tg `/datum/status_effect/jump_jet`: zero gravity until `until` (game seconds).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct JumpJetted {
    pub until: f64,
}

/// The eating apparatus' former cover flags: each part it changed with its `flags_cover` and
/// `visor_flags_cover`.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct FormerCover(pub Vec<(Entity, u32, u32)>);

/// A recycler's `material_container`: amount by material type.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct RecyclerStore(pub Vec<(String, f32)>);

/// On a wearer: an active recycler (`COMSIG_MOVABLE_MOVED`, `COMSIG_ATOM_ENTERED`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recycling {
    pub control: Entity,
    pub module: Entity,
    pub donk: bool,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            torsion_steps
                .after(ss13_world::WorldSystems::Movement)
                .run_if(resource_exists::<Messages<Moved>>),
            jump_jet_ends.run_if(any_with_component::<JumpJetted>),
            recycle_trash.run_if(any_with_component::<Recycling>),
            readout_deaths,
        ),
    );
}

fn sound(world: &mut World, e: Entity, file: &str, vol: f32, vary: bool) {
    if let Some(pos) = crate::explosions::turf_of(world, e) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(pos, file, vol, vary));
    }
}

fn wearer_of(world: &World, control: Entity) -> Option<Entity> {
    world.get::<ModSuit>(control).and_then(|s| s.wearer)
}

/// `Initialize` of a general module.
pub fn init(world: &mut World, module: Entity, kind: Kind) {
    match kind {
        Kind::ThermalRegulator => {
            world
                .entity_mut(module)
                .insert(ThermalSetting(crate::breath::BODYTEMP_NORMAL));
        }
        Kind::StatusReadout => {
            world.entity_mut(module).insert(SensorBoost(true));
        }
        Kind::Recycler { .. } => {
            world.entity_mut(module).insert(RecyclerStore::default());
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Install hooks

/// The parts of the suit in `slot` (`get_part_from_slot`).
fn part_in(suit: &ModSuit, slot: InventorySlot) -> Option<Entity> {
    suit.parts.iter().find(|p| p.slot == slot).map(|p| p.item)
}

/// `mouthhole/can_install`: a helmet or mask that covers the mouth (or is pepperproof),
/// sealed or not.
pub fn can_install(world: &World, control: Entity, module: Entity) -> bool {
    if world.get::<ModModule>(module).map(|m| m.kind) != Some(Kind::Mouthhole) {
        return true;
    }
    let Some(suit) = world.get::<ModSuit>(control) else {
        return false;
    };
    let covers = |slot: InventorySlot, bits: u32| {
        part_in(suit, slot)
            .and_then(|p| world.get::<DmClothing>(p))
            .is_some_and(|c| (c.flags_cover | c.visor_flags_cover) & bits != 0)
    };
    covers(InventorySlot::Head, HEADCOVERSMOUTH | PEPPERPROOF)
        || covers(InventorySlot::Mask, MASKCOVERSMOUTH | PEPPERPROOF)
}

/// `mouthhole/on_install`: the helmet and mask stop covering the mouth.
pub fn on_install(world: &mut World, control: Entity, module: Entity, kind: Kind) {
    if kind != Kind::Mouthhole {
        return;
    }
    let Some(suit) = world.get::<ModSuit>(control).cloned() else {
        return;
    };
    let mut former = Vec::new();
    for (slot, bits) in [
        (InventorySlot::Head, HEADCOVERSMOUTH | PEPPERPROOF),
        (InventorySlot::Mask, MASKCOVERSMOUTH | PEPPERPROOF),
    ] {
        let Some(part) = part_in(&suit, slot) else {
            continue;
        };
        if let Some(mut c) = world.get_mut::<DmClothing>(part) {
            former.push((part, c.flags_cover, c.visor_flags_cover));
            c.flags_cover &= !bits;
            c.visor_flags_cover &= !bits;
        }
    }
    world.entity_mut(module).insert(FormerCover(former));
}

/// `mouthhole/on_uninstall`: the flags come back.
pub fn on_uninstall(world: &mut World, module: Entity, kind: Kind) {
    if kind != Kind::Mouthhole {
        return;
    }
    let former = world
        .get::<FormerCover>(module)
        .map(|f| f.0.clone())
        .unwrap_or_default();
    for (part, flags, visor) in former {
        if let Some(mut c) = world.get_mut::<DmClothing>(part) {
            c.flags_cover |= flags;
            c.visor_flags_cover |= visor;
        }
    }
    world.entity_mut(module).remove::<FormerCover>();
}

/// `on_part_activation` of the general modules.
pub fn on_part_activation(world: &mut World, control: Entity, _module: Entity, kind: Kind) {
    if kind == Kind::JointTorsion
        && let Some(wearer) = wearer_of(world, control)
    {
        world.entity_mut(wearer).insert(Ratcheting(control));
    }
}

/// `on_part_deactivation` of the general modules: the last ratchet stops listening.
pub fn on_part_deactivation(world: &mut World, control: Entity, module: Entity, kind: Kind) {
    if kind != Kind::JointTorsion {
        return;
    }
    let Some(wearer) = wearer_of(world, control).filter(|&w| world.get_entity(w).is_ok()) else {
        return;
    };
    if ratchets(world, control, Some(module)) == 0 {
        world.entity_mut(wearer).remove::<Ratcheting>();
    }
}

/// The sealed joint torsion ratchets of the suit, `except` one.
fn ratchets(world: &World, control: Entity, except: Option<Entity>) -> usize {
    world.get::<ModSuit>(control).map_or(0, |s| {
        s.modules
            .iter()
            .filter(|&&m| Some(m) != except)
            .filter(|&&m| {
                world
                    .get::<ModModule>(m)
                    .is_some_and(|s| s.kind == Kind::JointTorsion && s.part_activated)
            })
            .count()
    })
}

/// The traits a general module gives the wearer of its suit, beyond the sealed ones of
/// `super::modules::part_traits`: the plasma stabilizer's on equip, the status readout's sensor
/// booster while sealed.
pub fn module_trait(world: &World, module: Entity, state: &ModModule, name: &str) -> bool {
    use crate::clothing::traits::{HEAD_ATMOS_SEALED, MULTIZ_SUIT_SENSORS};
    match state.kind {
        Kind::PlasmaStabilizer => name == HEAD_ATMOS_SEALED,
        Kind::StatusReadout => {
            name == MULTIZ_SUIT_SENSORS
                && state.part_activated
                && world.get::<SensorBoost>(module).is_none_or(|b| b.0)
        }
        _ => false,
    }
}

/// `plasma_stabilizer/generate_worn_overlay`: the visor in violet over the sealed helmet.
pub fn stabilizer_visor(world: &World, suit: &ModSuit) -> Option<super::modules::ModOverlay> {
    let skin = world
        .get_resource::<super::server::ModDb>()?
        .data
        .themes
        .get(suit.theme)?
        .skins
        .iter()
        .find(|s| s.name == suit.skin)?;
    let worn = if skin.worn_icon.is_empty() {
        super::server::MOD_WORN_ICON
    } else {
        skin.worn_icon.as_str()
    };
    let icon_state = world
        .get_resource::<ss13_mapload::fidelity::IconIndex>()?
        .get(worn, &format!("{}-helmet-visor", suit.skin))?;
    Some(super::modules::ModOverlay {
        icon_state,
        color: Some(VIOLET),
        masked: false,
    })
}

// ---------------------------------------------------------------------------------------------
// Usable modules

/// `on_use` of the burger dispenser and the jump jet.
pub fn on_use(world: &mut World, control: Entity, module: Entity, activator: Entity, kind: Kind) {
    let Some(wearer) = wearer_of(world, control) else {
        return;
    };
    match kind {
        Kind::Dispenser => dispense(world, control, module, activator, wearer),
        Kind::JumpJet => launch(world, control, module, activator, wearer),
        _ => {}
    }
}

/// `dispenser/on_use` (`dispense_time` 0: at once).
fn dispense(world: &mut World, control: Entity, module: Entity, activator: Entity, wearer: Entity) {
    let Some(pos) = crate::explosions::turf_of(world, wearer) else {
        return;
    };
    let Some(food) = crate::construction::spawn_obj(world, BURGER, pos) else {
        return;
    };
    if let Some(inventory) = world.get::<Inventory>(wearer).cloned() {
        crate::storage::put_in_hands(world, wearer, &inventory, food);
    }
    let text = format!("{} выдан", name(world, food));
    crate::balloon::balloon_alert(world, activator, wearer, &text);
    sound(world, control, CLICK, 100.0, true);
    let cost = def_of(world, module).map_or(0.0, |d| d.use_energy_cost);
    drain_power(world, control, cost);
}

/// `jump_jet/on_use` up to its `do_after`.
fn launch(world: &mut World, control: Entity, module: Entity, activator: Entity, wearer: Entity) {
    // `DOING_INTERACTION(mod.wearer, mod.wearer)`.
    if world
        .get::<DoAfter>(wearer)
        .is_some_and(|d| d.target == wearer)
    {
        crate::balloon::balloon_alert(world, activator, wearer, "занят!");
        return;
    }
    let Some(client) = crate::tools::client_of(world, wearer) else {
        return;
    };
    crate::balloon::balloon_alert(world, wearer, wearer, "запуск...");
    shake(world, wearer);
    let actor = Actor {
        client,
        mob: wearer,
        item: world
            .get::<Inventory>(wearer)
            .and_then(Inventory::active_item),
    };
    let job = Job::ModSuit(ModJob::JumpJet { control, module });
    if !do_after(world, actor, wearer, LAUNCH_DS, 0, job) {
        interrupted(world, module);
    }
}

/// tg `Shake(duration = 1 SECONDS)`: a random offset of up to 2 px every 0.02 s, then rest.
fn shake(world: &mut World, mob: Entity) {
    let mut steps: Vec<AnimationStep> = {
        let mut rng = world.get_resource_or_init::<crate::animation::AnimationRng>();
        let mut px = || {
            (rng.signed_unit() * (SHAKE_PX + 0.5))
                .round()
                .clamp(-SHAKE_PX, SHAKE_PX)
        };
        (0..SHAKE_STEPS)
            .map(|_| AnimationStep {
                offset: [px(), px()],
                ..AnimationStep::rest(SHAKE_INTERVAL_DS)
            })
            .collect()
    };
    steps.push(AnimationStep::rest(SHAKE_INTERVAL_DS));
    crate::animation::play(
        world,
        mob,
        Animation::Transform(TransformAnimation { steps, loops: 1 }),
    );
}

/// `start_cooldown(FAILED_ACTIVATION_COOLDOWN)` of a launch that did not happen.
pub fn interrupted(world: &mut World, module: Entity) {
    let until = now(world) + FAILED_COOLDOWN_SECS;
    if let Some(mut m) = world.get_mut::<ModModule>(module) {
        m.cooldown_until = until;
    }
}

/// The end of the jump jet's `do_after`: the launch, if the suit is still worn with it.
pub fn complete(world: &mut World, mob: Entity, _action: &DoAfter, job: ModJob) {
    let ModJob::JumpJet { control, module } = job else {
        return;
    };
    if worn_suit(world, mob) != Some(control)
        || !world
            .get::<ModSuit>(control)
            .is_some_and(|s| s.modules.contains(&module))
    {
        return;
    }
    let Some(from) = crate::explosions::turf_of(world, mob) else {
        return;
    };
    sound(world, mob, ROCKET, 100.0, true);
    let until = now(world) + JUMP_JET_SECS;
    world
        .entity_mut(mob)
        .insert((JumpJetted { until }, crate::gravity::ForcedGravity(0.0)));
    // `zMove(UP, z_move_flags = ZMOVE_CHECK_PULLS)`.
    if let Some(to) = crate::multiz::can_z_move(
        world,
        mob,
        true,
        from,
        None,
        crate::multiz::ZMoveFlags::STAIRS,
    ) {
        crate::multiz::z_move(world, mob, to, false);
        let who = crate::security::name_of(world, mob);
        let lines = crate::pull::visible_message(
            world,
            from,
            ChatChannel::Info,
            (Span::Warning, format!("{who} взмывает в воздух!")),
            &[],
        );
        for line in lines {
            world.write_message(line);
        }
    }
    crate::effects::temp_visual::spawn(world, from, JET_PLUME);
    // `linked_jetpack.on_activation()`: the suit's jetpack turns on.
    let jetpack = world.get::<ModSuit>(control).and_then(|s| {
        s.modules.iter().copied().find(|&m| {
            world
                .get::<ModModule>(m)
                .is_some_and(|s| matches!(s.kind, Kind::Jetpack { .. }) && !s.active)
        })
    });
    if let Some(jetpack) = jetpack {
        super::modules::activate(world, control, jetpack, None);
    }
}

/// `jump_jet/on_remove`: the forced zero gravity ends.
// Cost: per tick, only the mobs that jumped in the last five seconds.
fn jump_jet_ends(world: &mut World) {
    let time = now(world);
    let mut q = world.query::<(Entity, &JumpJetted)>();
    let ended: Vec<Entity> = q
        .iter(world)
        .filter(|(_, j)| time >= j.until)
        .map(|(e, _)| e)
        .collect();
    for mob in ended {
        world.entity_mut(mob).remove::<JumpJetted>();
        if world
            .get::<crate::gravity::ForcedGravity>(mob)
            .is_some_and(|g| g.0 == 0.0)
        {
            world
                .entity_mut(mob)
                .remove::<crate::gravity::ForcedGravity>();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Processing modules

/// `thermal_regulator/on_active_process`.
pub fn regulate(world: &mut World, control: Entity, module: Entity, dt: f64) {
    let setting = world
        .get::<ThermalSetting>(module)
        .map_or(crate::breath::BODYTEMP_NORMAL, |s| s.0);
    if let Some(wearer) = wearer_of(world, control)
        && let Some(mut r) = world.get_mut::<crate::breath::Respiration>(wearer)
    {
        r.suit_regulator(setting, dt);
    }
}

/// `joint_torsion/on_moved` of every ratcheting wearer that took a step of its own.
// Cost: per tick, one component lookup per mob that moved.
fn torsion_steps(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    let moved: Vec<(Entity, TilePos, TilePos)> = cursor
        .read(world.resource::<Messages<Moved>>())
        .map(|m| (m.entity, m.from, m.to))
        .collect();
    for (mob, from, to) in moved {
        if world.get::<Ratcheting>(mob).is_none() || from.chebyshev(to) != Some(1) {
            continue;
        }
        torsion_step(world, mob);
    }
}

/// One step of a ratcheting wearer: walking on its own feet, each sealed ratchet charges the
/// core `power_per_step`. True when it charged.
pub fn torsion_step(world: &mut World, mob: Entity) -> bool {
    let Some(Ratcheting(control)) = world.get::<Ratcheting>(mob).copied() else {
        return false;
    };
    if wearer_of(world, control) != Some(mob) {
        return false;
    }
    let lying = world
        .get::<crate::health::BodyPosition>(mob)
        .is_some_and(|b| b.lying());
    // `movement_type & (FLOATING|FLYING)`, `throwing`, `LYING_DOWN`, `buckled`.
    if lying
        || world.get::<crate::throw::Thrown>(mob).is_some()
        || world.get::<crate::medical::surgery::Buckled>(mob).is_some()
        || crate::multiz::flies(world, mob)
        || !super::supply::has_gravity(world, mob)
    {
        return false;
    }
    let n = ratchets(world, control, None);
    if n == 0 {
        return false;
    }
    add_charge(world, control, POWER_PER_STEP * n as f64);
    true
}

/// `status_readout/death_sound` (`COMSIG_LIVING_DEATH`).
// Cost: only the mobs that died this tick.
fn readout_deaths(world: &mut World, dead: &mut QueryState<Entity, Added<TimeOfDeath>>) {
    let died: Vec<Entity> = dead.iter(world).collect();
    for mob in died {
        let Some(control) = worn_suit(world, mob) else {
            continue;
        };
        let readout = world.get::<ModSuit>(control).is_some_and(|s| {
            s.modules.iter().any(|&m| {
                world
                    .get::<ModModule>(m)
                    .is_some_and(|s| s.kind == Kind::StatusReadout && s.part_activated)
            })
        });
        if readout {
            sound(world, mob, FLATLINE, 50.0, false);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Configuration

/// `get_configuration` of the thermal regulator and the status readout.
pub fn configuration(world: &World, module: Entity, kind: Kind) -> Vec<ModuleConfig> {
    match kind {
        Kind::ThermalRegulator => {
            let setting = world
                .get::<ThermalSetting>(module)
                .map_or(crate::breath::BODYTEMP_NORMAL, |s| s.0);
            let celsius = |k: f64| ((k - T0C) * 100.0).round() / 100.0;
            vec![ModuleConfig {
                key: "temperature_setting".into(),
                display_name: "Температура".into(),
                kind: "number".into(),
                value: format!("{}", celsius(setting)),
                values: vec![
                    format!("{}", celsius(THERMAL_MIN)),
                    format!("{}", celsius(THERMAL_MAX)),
                ],
            }]
        }
        Kind::StatusReadout => {
            let on = world.get::<SensorBoost>(module).is_none_or(|b| b.0);
            vec![ModuleConfig {
                key: "sensor_boost".into(),
                display_name: "Усилитель датчиков костюма".into(),
                kind: "bool".into(),
                value: if on { "1" } else { "0" }.into(),
                values: Vec::new(),
            }]
        }
        _ => Vec::new(),
    }
}

/// `configure_edit` of the thermal regulator and the status readout.
pub fn configure_edit(world: &mut World, module: Entity, kind: Kind, key: &str, value: &str) {
    match (kind, key) {
        (Kind::ThermalRegulator, "temperature_setting") => {
            let Ok(celsius) = value.trim().parse::<f64>() else {
                return;
            };
            if !celsius.is_finite() {
                return;
            }
            world.entity_mut(module).insert(ThermalSetting(
                (celsius + T0C).clamp(THERMAL_MIN, THERMAL_MAX),
            ));
        }
        (Kind::StatusReadout, "sensor_boost") => {
            let on = matches!(value.trim(), "1" | "true" | "TRUE");
            world.entity_mut(module).insert(SensorBoost(on));
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Recyclers

/// `recycler/on_activation`.
pub fn recycler_on(world: &mut World, control: Entity, module: Entity, wearer: Entity, donk: bool) {
    world.entity_mut(wearer).insert(Recycling {
        control,
        module,
        donk,
    });
}

/// `recycler/on_deactivation`.
pub fn recycler_off(world: &mut World, module: Entity, wearer: Entity) {
    if world
        .get::<Recycling>(wearer)
        .is_some_and(|r| r.module == module)
    {
        world.entity_mut(wearer).remove::<Recycling>();
    }
}

fn recyclable(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| RECYCLABLE.iter().any(|root| is_under(&i.path, root)))
}

/// Whether the container takes `material` (`MATERIAL_SILO_STORED`; the Donk one iron).
fn accepts(world: &World, material: &str, donk: bool) -> bool {
    if donk {
        return material == IRON;
    }
    world
        .get_resource::<crate::science::techweb::ResearchDb>()
        .is_some_and(|db| db.materials.iter().any(|m| m.id == material))
}

/// `on_wearer_moved`/`on_obj_entered` -> `insert_trash` for every recyclable item on the tile of
/// each recycling wearer.
// Cost: per tick, one tile's contents per wearer with an active recycler.
fn recycle_trash(world: &mut World) {
    let mut q = world.query::<(Entity, &Recycling, &TilePos)>();
    let wearers: Vec<(Entity, Recycling, TilePos)> =
        q.iter(world).map(|(e, r, p)| (e, *r, *p)).collect();
    for (wearer, r, pos) in wearers {
        if wearer_of(world, r.control) != Some(wearer) {
            continue;
        }
        let trash: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied()
            .filter(|&e| recyclable(world, e))
            .collect();
        for item in trash {
            insert_trash(world, r, item);
        }
    }
}

/// `insert_trash`: its materials into the container (`insert_item(multiplier = efficiency)`),
/// the item gone either way.
pub fn insert_trash(world: &mut World, r: Recycling, item: Entity) {
    let efficiency = if r.donk { DONK_EFFICIENCY } else { 1.0 };
    let materials = world.get::<DmMaterials>(item).cloned().unwrap_or_default();
    let accepted: Vec<(String, f32)> = materials
        .materials
        .iter()
        .zip(&materials.amounts)
        .filter(|(m, _)| accepts(world, m, r.donk))
        .map(|(m, &a)| (m.clone(), a * efficiency))
        .collect();
    if let Some(mut store) = world.get_mut::<RecyclerStore>(r.module) {
        for (material, amount) in accepted {
            match store.0.iter_mut().find(|(m, _)| *m == material) {
                Some((_, have)) => *have += amount,
                None => store.0.push((material, amount)),
            }
        }
    }
    world.despawn(item);
    if let Some(pos) = crate::explosions::turf_of(world, r.control) {
        let mut s = crate::sound::PlaySound::new(pos, RUSTLE, 50.0, true);
        s.extrarange = -5.0;
        crate::sound::playsound(world, s);
    }
}

/// `recycler/on_select_use` (after `used()`): a storage, else an adjacent open turf.
pub fn recycler_dispense(world: &mut World, ctx: SelectUse, donk: bool) {
    let storage = world.get::<crate::storage::Storage>(ctx.target).is_some();
    let Some(at) = crate::chem::map_pos(world, ctx.target) else {
        return;
    };
    if !storage {
        let adjacent = world
            .get::<TilePos>(ctx.wearer)
            .and_then(|w| w.chebyshev(at))
            .is_some_and(|d| d <= 1);
        if !open_turf(world, at) || !adjacent {
            return;
        }
    }
    let into = storage.then_some(ctx.target);
    let made = if donk {
        dispense_ammo(world, ctx, at, into)
    } else {
        retrieve_all(world, ctx, at, into)
    };
    if made {
        let text = if donk {
            "коробка патронов выдана."
        } else {
            "материал выдан"
        };
        crate::balloon::balloon_alert(world, ctx.wearer, ctx.wearer, text);
        sound(world, ctx.control, MICROWAVE_END, 50.0, true);
    } else {
        crate::balloon::balloon_alert(world, ctx.wearer, ctx.wearer, "недостаточно материала");
        sound(world, ctx.control, BUZZ_SIGH, 50.0, true);
    }
}

/// `isopenturf`.
fn open_turf(world: &World, pos: TilePos) -> bool {
    world.resource::<SpatialIndex>().in_bounds(pos)
        && crate::construction::turf_at(world, pos)
            .and_then(|t| crate::construction::path_of(world, t))
            .is_some_and(|p| is_under(&p, "/turf/open"))
}

/// `attempt_insert_storage`: into the storage when there is one, else left where it is.
fn place(world: &mut World, item: Entity, into: Option<Entity>, wearer: Entity) {
    if let Some(storage) = into {
        crate::storage::attempt_insert(world, item, storage, Some(wearer), false);
    }
}

/// `material_container.retrieve_all(target)`: every whole sheet out. True when any came out.
fn retrieve_all(world: &mut World, ctx: SelectUse, at: TilePos, into: Option<Entity>) -> bool {
    let stored = world
        .get::<RecyclerStore>(ctx.module)
        .map(|s| s.0.clone())
        .unwrap_or_default();
    let mut made = false;
    let mut left = Vec::new();
    for (material, amount) in stored {
        let sheets = (amount / SHEET).floor() as u32;
        let sheet_type = world
            .get_resource::<crate::science::techweb::ResearchDb>()
            .and_then(|db| {
                db.materials
                    .iter()
                    .find(|m| m.id == material)
                    .and_then(|m| m.sheet_type.clone())
            });
        let Some(sheet_type) = sheet_type.filter(|_| sheets > 0) else {
            left.push((material, amount));
            continue;
        };
        let mut todo = sheets;
        while todo > 0 {
            let chunk = todo.min(MAX_STACK);
            todo -= chunk;
            if let Some(stack) =
                crate::construction::spawn_manufactured(world, &sheet_type, at, chunk)
            {
                place(world, stack, into, ctx.wearer);
            }
        }
        made = true;
        left.push((material, amount - sheets as f32 * SHEET));
    }
    if let Some(mut s) = world.get_mut::<RecyclerStore>(ctx.module) {
        s.0 = left;
    }
    made
}

/// `recycler/donk/dispense`: 12.5 sheets of iron make a mini box of riot darts.
fn dispense_ammo(world: &mut World, ctx: SelectUse, at: TilePos, into: Option<Entity>) -> bool {
    let paid = world
        .get_mut::<RecyclerStore>(ctx.module)
        .is_some_and(
            |mut s| match s.0.iter_mut().find(|(m, a)| m == IRON && *a >= DONK_COST) {
                Some((_, have)) => {
                    *have -= DONK_COST;
                    true
                }
                None => false,
            },
        );
    if !paid {
        return false;
    }
    if let Some(product) = crate::construction::spawn_obj(world, DONK_AMMO_BOX, at) {
        place(world, product, into, ctx.wearer);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermal_setting_reads_and_clamps_in_celsius() {
        let mut world = World::new();
        let module = world
            .spawn(ThermalSetting(crate::breath::BODYTEMP_NORMAL))
            .id();
        let config = configuration(&world, module, Kind::ThermalRegulator);
        assert_eq!(config[0].value, "37");
        assert_eq!(config[0].values, vec!["20".to_owned(), "45".to_owned()]);
        configure_edit(
            &mut world,
            module,
            Kind::ThermalRegulator,
            "temperature_setting",
            "90",
        );
        assert_eq!(
            world.get::<ThermalSetting>(module),
            Some(&ThermalSetting(THERMAL_MAX))
        );
        configure_edit(
            &mut world,
            module,
            Kind::ThermalRegulator,
            "temperature_setting",
            "25",
        );
        let k = world.get::<ThermalSetting>(module).unwrap().0;
        assert!((k - 298.15).abs() < 1e-9, "{k}");
    }

    #[test]
    fn sensor_booster_toggles() {
        let mut world = World::new();
        let module = world.spawn(SensorBoost(true)).id();
        configure_edit(&mut world, module, Kind::StatusReadout, "sensor_boost", "0");
        assert_eq!(world.get::<SensorBoost>(module), Some(&SensorBoost(false)));
        assert_eq!(
            configuration(&world, module, Kind::StatusReadout)[0].value,
            "0"
        );
    }
}
