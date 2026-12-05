//! MOD modules (server): tg `/obj/item/mod/module` (`modules/_module.dm`: passive, usable,
//! toggle and active modules, complexity, idle/active/use power, cooldowns, required parts,
//! pins) and the common modules whose mechanics exist here:
//!
//! - storage (`storage`, `large_capacity`, `syndicate`, `belt`, `bluespace`, any module with a
//!   `storage_type`): the control unit becomes a storage with the type's limits; uninstalling
//!   drops what it held;
//! - welding protection: the helmet's `flash_protect` becomes `FLASH_PROTECTION_WELDER_HYPER_
//!   SENSITIVE` while the module's parts are sealed;
//! - flashlight: a light on the wearer while on, its range configurable (2-5), costing
//!   `base_power × range` watts;
//! - magnetic stability (magboots): no slipping on water and ice while on, plus its
//!   `slowdown_active`;
//! - health analyzer: selected, a middle click scans the clicked mob (health or wound mode);
//! - EMP shield: `EMP_PROTECT_ALL` on the unit; the advanced one also protects the wearer and
//!   its contents while sealed.
//! - radiation protection: the parts of a suit with it sealed are radiation-protected clothing
//!   (`crate::radiation`).
//! - ion jetpacks (`jetpack`, `jetpack/advanced`, tg `/datum/component/jetpack`): while on, a
//!   weightless wearer ([`Jetpack`], `crate::spacemove`) steps without a backup, paying
//!   `use_energy_cost` per step; with stabilizers (configurable, on by default) it also stops
//!   drifting, without them it always drifts, `drift_force` times faster; an ion trail follows
//!   it and it is 0.3 ds per tile faster while floating (`jetpack/full_speed`).
//! - visors ([`VisorHud`]): the medical and security ones give the wearer that data HUD
//!   (`crate::records::hud`); the meson, thermal and night ones their vision trait
//!   (`crate::vision::worn_vision`), the meson one also `TRAIT_MADNESS_IMMUNE`
//!   (`crate::hallucination`); the night vision module night vision next to any visor.
//! - t-ray scan: while on, the wearer t-ray scans 4 tiles around on the scanners' pulse
//!   (`crate::t_scanner`).
//! - traits of sealed modules ([`wearer_trait`], read by `crate::clothing::traits::has_trait`):
//!   head protection (`TRAIT_HEAD_INJURY_BLOCKED`: tackle splats), constructor
//!   (`TRAIT_QUICK_BUILD`: stack recipes; used, an RCD scan sound), quick carry
//!   (`TRAIT_FASTMED`, `TRAIT_QUICK(ER)_CARRY`: syringes, pills, blood draws, fireman carries),
//!   bulwark (`TRAIT_BRAWLING_KNOCKDOWN_BLOCKED`: shoves, tackles; `TRAIT_NO_STAGGER`;
//!   `TRAIT_NO_THROW_HITPUSH`), shock absorber (`TRAIT_BATON_RESISTANCE`: `crate::security`;
//!   each baton hit costs `use_energy_cost` and sparks).
//! - longfall: a fall costs `use_energy_cost` per level instead of hurting, staggering after
//!   two levels or more (`crate::multiz`), a dust cloud where it lands.
//! - megaphone: the wearer speaks loudly (`VoiceSpan`), each line paying `use_energy_cost`.
//! - restraint assist (`quick_cuff`): sealed gauntlets cuff in 0.75 of the time
//!   (`TRAIT_FAST_CUFFING`, [`FastCuffing`]).
//! - holster: used, it takes the gun in the active hand (bulky at most) or draws the holstered
//!   one into the empty active hand ([`Holstered`]); uninstalled, the gun drops.
//! - anti-slip (`noslip`): sealed boots do not slip on water (`TRAIT_NO_SLIP_WATER`,
//!   [`NoSlipWater`]).
//! - bike horn: used, it honks.
//! - supply modules (GPS, clamps, drill, ore bag, loader arms and magnet, disposal selector, ash
//!   accretion, sphere transform): [`super::supply`]; science modules (reagent scanners,
//!   anti-gravity, teleporter, kinesis): [`super::science`]; the pathfinder:
//!   [`super::pathfinder`]; service and maintenance modules (microwave beam, waddle, perfumer,
//!   tanner, balloon blowers, paper dispenser, springlock, atrocinator, the MOD stamp):
//!   [`super::service`]; the rest of the general modules (burger dispenser, thermal regulator,
//!   joint torsion, jump jet, eating apparatus, plasma stabilizer, glove translator, status
//!   readout, recyclers): [`super::general`].
//! - devices (`device`, [`ModDevice`]): an active module's item lives inside it, comes out into
//!   an empty hand while it is active and goes back when it is not (the drop key, leaving the
//!   wearer's hand); a device destroyed takes its module with it.
//! - worn overlays (`generate_worn_overlay`): the module's inactive / active / use state drawn
//!   over the part of its first required slot (the unit without required slots) while its parts
//!   are sealed; `mask_worn_overlay` ones (insignia, syndicate optical suite) over every sealed
//!   part and the active unit, masked by that item's worn sprite ([`ModOverlays`]); from the
//!   wearer's species file first (BandaStation `worn_icon_species`), in the unit's color with
//!   `use_mod_colors`.
//!
//! Every other module still installs, counts its complexity, toggles or selects, pays its power
//! and cooldown.
//! - the Spider Clan's modules ([`super::ninja`]): cloaks, hacker, weapon recall, energy net,
//!   adrenaline boost, EMP pulse, star dispenser, DNA locks.
//!
// shortcut: tethers, the diagnostic visor and the remaining department modules toggle and pay
// power but have no effect yet (no tether component, diagnostic HUD); the radiation counter panel,
// the constructor's RCD holograms (no `rcd_memory`) are not drawn;
// no light color picker, the light is omnidirectional (tg: directional), no chemical scan mode
// effect. Add them with their mechanics.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::modsuit::ModuleDef;
use ss13_mapload::{DmClothing, DmItem};
use ss13_shared::chat::Span;
use ss13_shared::protocol::InventorySlot;
use ss13_shared::{Dir, IconStateId, LightSource, Optics};

use super::server::{
    ModDb, ModSuit, ModuleSelected, SHIELD_PROTECTION, buzz, check_charge, name, refresh_buttons,
    set_emp_protection, subtract_charge, tell_mob, theme_of,
};
use super::*;
use crate::emp::{PROTECT_CONTENTS, PROTECT_SELF};
use crate::health::{Health, Stat};
use crate::storage::{Storage, Stored};
use ss13_chat::speech::VoiceSpan;

/// `MODULE_ALLOW_PHASEOUT`, `MODULE_ALLOW_INCAPACITATED`, `MODULE_ALLOW_INACTIVE`,
/// `MODULE_ALLOW_UNWORN`.
pub const MODULE_ALLOW_INCAPACITATED: u32 = 1 << 1;
pub const MODULE_ALLOW_INACTIVE: u32 = 1 << 2;
pub const MODULE_ALLOW_UNWORN: u32 = 1 << 3;
/// `FLASH_PROTECTION_WELDER_HYPER_SENSITIVE`.
const WELDER_HYPER_SENSITIVE: i32 = 4;
/// The flashlight's `base_power`: `DEFAULT_CHARGE_DRAIN * 0.1` watts per tile of range.
const FLASHLIGHT_POWER_PER_RANGE: f64 = 5.0;
/// The health analyzer's `modes`.
const SCAN_MODES: [&str; 3] = ["Health", "Wound", "Chemical"];
/// The jetpacks' `drift_force`, newtons.
const JETPACK_DRIFT_FORCE: f32 = 1.5;
const ADVANCED_JETPACK_DRIFT_FORCE: f32 = 2.0;
/// `/datum/movespeed_modifier/jetpack/full_speed`, deciseconds per tile while floating.
pub const JETPACK_FULL_SPEED: f32 = -0.3;
/// `TRAIT_FAST_CUFFING`: `handcuff_time * 0.75`.
pub const FAST_CUFFING_FACTOR: f32 = 0.75;
/// The megaphone's voice span (`SPAN_COMMAND`).
const MEGAPHONE_VOICE: Span = Span::CommandHeadset;
const BIKEHORN_SOUND: &str = "sound/items/bikehorn.ogg";
/// The t-ray module's `range`.
const T_RAY_RANGE: u32 = 4;
const RCD_SCAN_SOUND: &str = "sound/items/tools/rcdscan.ogg";
/// A used module's sound: path, volume, `vary`.
struct PlaySoundArgs(&'static str, f32, bool);
/// The holster's sound both ways.
const HOLSTER_SOUND: &str = "sound/items/weapons/gun/revolver/empty.ogg";
/// `WEIGHT_CLASS_BULKY`: the biggest gun the holster takes.
const HOLSTER_MAX_W_CLASS: u8 = 4;
/// `overlay_icon_file`'s default.
const MODULES_WORN_DMI: &str = "icons/mob/clothing/modsuit/mod_modules.dmi";
const INSIGNIA: &str = "/obj/item/mod/module/insignia";
const WELDING_SYNDICATE: &str = "/obj/item/mod/module/welding/syndicate";

/// What a module does here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Storage,
    Welding,
    Flashlight,
    Magboot,
    HealthAnalyzer,
    EmpShield {
        advanced: bool,
    },
    /// `rad_protection`: its parts protect from radiation (`crate::radiation`).
    RadProtection,
    Jetpack {
        advanced: bool,
    },
    /// `visor/*`: what its `visor_traits` give.
    Visor(VisorHud),
    /// `/obj/item/mod/module/night`: `TRAIT_TRUE_NIGHT_VISION`, compatible with the visors.
    NightVision,
    Megaphone,
    QuickCuff,
    Holster,
    NoSlipWater,
    Bikehorn,
    /// Supply modules (`super::supply`).
    Gps,
    Clamp {
        loader: bool,
    },
    Drill,
    OreBag,
    Hydraulic,
    DisposalConnector,
    Magnet,
    AshAccretion,
    Sphere,
    /// Science modules (`super::science`).
    ReagentScanner {
        advanced: bool,
    },
    Antigrav,
    Teleporter,
    Kinesis,
    /// `super::pathfinder`.
    Pathfinder,
    /// The Spider Clan's modules ([`super::ninja`]).
    Stealth {
        ninja: bool,
    },
    Hacker,
    WeaponRecall,
    EnergyNet,
    AdrenalineBoost,
    /// `emp_shield/pulse`: an EMP shield that also pulses.
    EmpPulse,
    StarDispenser,
    DnaLock {
        reinforced: bool,
    },
    /// `demoralizer`: the wearer demoralises those around (`crate::syndie_spraycan`).
    Demoralizer,
    /// `t_ray`: while on, the wearer t-ray scans 4 tiles around (`crate::t_scanner`).
    TRay,
    /// Modules whose sealed parts give the wearer traits ([`part_traits`]): `headprotector`,
    /// `constructor` (also used: an RCD scan), `quick_carry`, `shove_blocker`, `shock_absorber`.
    HeadProtector,
    Constructor,
    QuickCarry {
        advanced: bool,
    },
    ShoveBlocker,
    ShockAbsorber,
    /// `longfall`: falls are paid in charge instead of damage ([`longfall_landing`]).
    Longfall,
    /// Service and maintenance modules ([`super::service`]).
    MicrowaveBeam,
    Waddle,
    SelfCleaner,
    Tanner,
    Balloon,
    PaperDispenser,
    Springlock,
    Atrocinator,
    /// General modules ([`super::general`]).
    Dispenser,
    ThermalRegulator,
    JointTorsion,
    JumpJet,
    Mouthhole,
    PlasmaStabilizer,
    SignlangRadio,
    StatusReadout,
    Recycler {
        donk: bool,
    },
    Other,
}

impl Kind {
    pub fn of(def: &ModuleDef) -> Self {
        let p = def.path.as_str();
        let under =
            |root: &str| is_under(p, &format!("{}/{root}", ss13_mapload::modsuit::MODULE_ROOT));
        if def.storage.is_some() {
            Self::Storage
        } else if let Some(kind) = super::ninja::kind_of(def) {
            kind
        } else if under("welding") {
            Self::Welding
        } else if under("flashlight") && def.light.is_some() {
            Self::Flashlight
        } else if under("magboot") {
            Self::Magboot
        } else if under("health_analyzer") {
            Self::HealthAnalyzer
        } else if under("emp_shield/advanced") {
            Self::EmpShield { advanced: true }
        } else if under("emp_shield") {
            Self::EmpShield { advanced: false }
        } else if under("rad_protection") {
            Self::RadProtection
        } else if under("jetpack/advanced") {
            Self::Jetpack { advanced: true }
        } else if under("jetpack") {
            Self::Jetpack { advanced: false }
        } else if under("visor") {
            Self::Visor(VisorHud {
                security: under("visor/sechud"),
                medical: under("visor/medhud"),
                meson: under("visor/meson"),
                thermal: under("visor/thermal"),
                night: under("visor/night"),
            })
        } else if under("night") {
            Self::NightVision
        } else if under("megaphone") {
            Self::Megaphone
        } else if under("quick_cuff") {
            Self::QuickCuff
        } else if under("holster") {
            Self::Holster
        } else if under("noslip") {
            Self::NoSlipWater
        } else if under("bikehorn") {
            Self::Bikehorn
        } else if under("gps") {
            Self::Gps
        } else if under("clamp/loader") {
            Self::Clamp { loader: true }
        } else if under("clamp") {
            Self::Clamp { loader: false }
        } else if under("drill") {
            Self::Drill
        } else if under("orebag") {
            Self::OreBag
        } else if under("hydraulic") {
            Self::Hydraulic
        } else if under("disposal_connector") {
            Self::DisposalConnector
        } else if under("magnet") {
            Self::Magnet
        } else if under("ash_accretion") {
            Self::AshAccretion
        } else if under("sphere_transform") {
            Self::Sphere
        } else if under("reagent_scanner/advanced") {
            Self::ReagentScanner { advanced: true }
        } else if under("reagent_scanner") {
            Self::ReagentScanner { advanced: false }
        } else if under("anomaly_locked/antigrav") {
            Self::Antigrav
        } else if under("anomaly_locked/teleporter") {
            Self::Teleporter
        } else if under("anomaly_locked/kinesis") {
            Self::Kinesis
        } else if under("pathfinder") {
            Self::Pathfinder
        } else if under("demoralizer") {
            Self::Demoralizer
        } else if under("t_ray") {
            Self::TRay
        } else if under("headprotector") {
            Self::HeadProtector
        } else if under("constructor") {
            Self::Constructor
        } else if under("quick_carry/advanced") {
            Self::QuickCarry { advanced: true }
        } else if under("quick_carry") {
            Self::QuickCarry { advanced: false }
        } else if under("shove_blocker") {
            Self::ShoveBlocker
        } else if under("shock_absorber") {
            Self::ShockAbsorber
        } else if under("longfall") {
            Self::Longfall
        } else if under("microwave_beam") {
            Self::MicrowaveBeam
        } else if under("waddle") {
            Self::Waddle
        } else if under("selfcleaner") {
            Self::SelfCleaner
        } else if under("tanner") {
            Self::Tanner
        } else if under("balloon") {
            Self::Balloon
        } else if under("paper_dispenser") {
            Self::PaperDispenser
        } else if under("springlock") {
            Self::Springlock
        } else if under("atrocinator") {
            Self::Atrocinator
        } else if under("dispenser") {
            Self::Dispenser
        } else if under("thermal_regulator") {
            Self::ThermalRegulator
        } else if under("joint_torsion") {
            Self::JointTorsion
        } else if under("jump_jet") {
            Self::JumpJet
        } else if under("mouthhole") {
            Self::Mouthhole
        } else if under("plasma_stabilizer") {
            Self::PlasmaStabilizer
        } else if under("signlang_radio") {
            Self::SignlangRadio
        } else if under("status_readout") {
            Self::StatusReadout
        } else if under("recycler/donk") {
            Self::Recycler { donk: true }
        } else if under("recycler") {
            Self::Recycler { donk: false }
        } else {
            Self::Other
        }
    }
}

/// A module's live state.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct ModModule {
    /// Index into [`ss13_mapload::modsuit::ModData::modules`].
    pub def: usize,
    pub kind: Kind,
    pub active: bool,
    /// `part_activated`: its required parts are sealed and `on_part_activation` ran.
    pub part_activated: bool,
    /// `COOLDOWN_DECLARE(cooldown_timer)`: game seconds.
    pub cooldown_until: f64,
    /// The health analyzer's `mode` (index into its modes).
    pub mode: usize,
    /// The flashlight's `light_range`.
    pub light_range: f32,
    /// The light this module put on the wearer.
    pub lit: Option<(Entity, LightSource)>,
    /// The jetpack's `stabilize`.
    pub stabilize: bool,
}

/// On a wearer: `TRAIT_NO_SLIP_WATER` and `TRAIT_NO_SLIP_ICE` from active magboots.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct NoSlip;

/// On a wearer: an active ion jetpack (tg `/datum/component/jetpack` on the wearer's signals).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Jetpack {
    pub control: Entity,
    pub module: Entity,
    pub stabilize: bool,
    /// Newtons; drifting is this many times faster (`inertia_move_multiplier_active`).
    pub drift_force: f32,
    /// `use_energy_cost`, joules per thrust.
    pub cost: f64,
}

/// On a wearer: the `visor_traits` of an active visor (`TRAIT_SECURITY_HUD`, `TRAIT_MEDICAL_HUD`,
/// `TRAIT_MESON_VISION` with `TRAIT_MADNESS_IMMUNE`, `TRAIT_THERMAL_VISION`,
/// `TRAIT_TRUE_NIGHT_VISION`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VisorHud {
    pub security: bool,
    pub medical: bool,
    pub meson: bool,
    pub thermal: bool,
    pub night: bool,
}

/// On a wearer: an active `/obj/item/mod/module/night` (`TRAIT_TRUE_NIGHT_VISION`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct ModNightVision;

/// On a wearer: `TRAIT_NO_SLIP_WATER` from the anti-slip module.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct NoSlipWater;

/// On a wearer: `TRAIT_FAST_CUFFING` from the restraint assist module.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FastCuffing;

/// On a wearer: an active megaphone module (`COMSIG_MOB_SAY` registered).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct ModMegaphone {
    pub control: Entity,
    pub module: Entity,
}

/// On a part or the control unit: the worn overlays of the modules drawn on it
/// (`COMSIG_ITEM_GET_SEPARATE_WORN_OVERLAYS`), drawn just above the item's own sprite.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ModOverlays(pub Vec<ModOverlay>);

/// One module's worn overlay (`generate_worn_overlay`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModOverlay {
    pub icon_state: IconStateId,
    /// The module's own `color` (the insignia's).
    pub color: Option<[u8; 4]>,
    /// `mask_worn_overlay`: drawn only over the item's own worn sprite (`add_module_overlay`'s
    /// `alpha_mask_filter(icon = icon(draw_target.icon, draw_target.icon_state))`).
    pub masked: bool,
}

/// Whether `mob` keeps its footing on a wet floor slip of this knockdown (`crate::janitor`:
/// water 6 s, ice 12 s; lube still gets it).
pub fn resists_slip(world: &World, mob: Entity, walking_safe: bool, knockdown: f32) -> bool {
    world.get::<NoSlip>(mob).is_some() && (walking_safe || knockdown >= 12.0)
}

/// Whether the anti-slip module keeps `mob` up on a wet floor of strength `wet` (water only).
pub fn resists_wet_slip(world: &World, mob: Entity, wet: u8) -> bool {
    wet == crate::janitor::TURF_WET_WATER && world.get::<NoSlipWater>(mob).is_some()
}

/// Gives a module item its [`ModModule`] (idempotent).
pub fn init_module(world: &mut World, module: Entity) {
    if world.get::<ModModule>(module).is_some() {
        return;
    }
    let Some(path) = world.get::<DmItem>(module).map(|i| i.path.clone()) else {
        return;
    };
    if !is_under(&path, ss13_mapload::modsuit::MODULE_ROOT) {
        return;
    }
    let Some(db) = world.get_resource::<ModDb>() else {
        return;
    };
    let Some(def) = db.module(&path) else {
        return;
    };
    let module_def = &db.data.modules[def];
    let device = (module_def.module_type == MODULE_ACTIVE && !module_def.device.is_empty())
        .then(|| module_def.device.clone());
    let state = ModModule {
        def,
        kind: Kind::of(module_def),
        active: false,
        part_activated: false,
        cooldown_until: 0.0,
        mode: 0,
        light_range: module_def.light.as_ref().map_or(0.0, |l| l.0),
        lit: None,
        stabilize: true,
    };
    let kind = state.kind;
    world.entity_mut(module).insert(state);
    // `device = new device(src)` with `TRAIT_NODROP`.
    if let Some(device) = device.and_then(|path| crate::construction::spawn_detached(world, &path))
    {
        crate::storage::put_inside(world, device, module);
        world.entity_mut(device).insert(crate::inventory::NoDrop);
        world.entity_mut(module).insert(ModDevice(device));
    }
    super::supply::init(world, module, kind);
    super::pathfinder::init(world, module, kind);
    super::general::init(world, module, kind);
}

pub fn def_of(world: &World, module: Entity) -> Option<ModuleDef> {
    let i = world.get::<ModModule>(module)?.def;
    world.get_resource::<ModDb>()?.data.modules.get(i).cloned()
}

fn kind(world: &World, module: Entity) -> Kind {
    world
        .get::<ModModule>(module)
        .map_or(Kind::Other, |m| m.kind)
}

/// tg `has_required_parts`: every `required_slots` entry has one of its slots among `slots`.
pub fn has_required_parts(def: &ModuleDef, slots: u32) -> bool {
    def.required_slots.iter().all(|&needed| needed & slots != 0)
}

fn suit(world: &World, control: Entity) -> Option<ModSuit> {
    world.get::<ModSuit>(control).cloned()
}

use crate::tools::now;

fn tell_opt(world: &mut World, mob: Option<Entity>, span: Span, text: impl Into<String>) {
    if let Some(mob) = mob {
        tell_mob(world, mob, span, text);
    }
}

// ---------------------------------------------------------------------------------------------
// Install hooks

/// `on_install`.
pub fn on_install(world: &mut World, control: Entity, module: Entity) {
    match kind(world, module) {
        Kind::Storage => {
            if let Some(limits) = def_of(world, module).and_then(|d| d.storage) {
                world.entity_mut(control).insert(Storage {
                    max_slots: limits.max_slots,
                    max_specific_storage: limits.max_specific_storage,
                    max_total_storage: limits.max_total_storage,
                });
            }
        }
        Kind::EmpShield { .. } | Kind::EmpPulse => {
            set_emp_protection(world, control, SHIELD_PROTECTION, true)
        }
        k @ (Kind::AdrenalineBoost | Kind::DnaLock { .. }) => {
            super::ninja::on_install(world, control, module, k)
        }
        k @ Kind::Mouthhole => super::general::on_install(world, control, module, k),
        _ => {}
    }
}

/// `on_uninstall`: the storage's contents fall out (`atom_storage.remove_all(drop_location())`).
pub fn on_uninstall(world: &mut World, control: Entity, module: Entity) {
    match kind(world, module) {
        Kind::Storage => {
            world.entity_mut(control).remove::<Storage>();
            let held: Vec<Entity> = world
                .get::<Stored>(control)
                .map(|s| s.items().to_vec())
                .unwrap_or_default();
            if let Some(pos) = crate::chem::map_pos(world, control) {
                for item in held {
                    crate::storage::take_out(world, item, pos);
                }
            }
        }
        Kind::EmpShield { .. } | Kind::EmpPulse => {
            set_emp_protection(world, control, SHIELD_PROTECTION, false)
        }
        // `holstered.forceMove(mod.drop_location())`.
        Kind::Holster => {
            if let Some(gun) = holstered(world, module)
                && let Some(pos) = crate::chem::map_pos(world, control)
            {
                world.entity_mut(module).remove::<Holstered>();
                crate::storage::take_out(world, gun, pos);
            }
        }
        k @ Kind::Mouthhole => super::general::on_uninstall(world, module, k),
        _ => {}
    }
}

/// An active module's `device`: inside the module, or in the wearer's hand while it is active.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModDevice(pub Entity);

/// `wearer.put_in_hands(device)`: an empty usable hand, the active one first.
fn extend_device(world: &mut World, wearer: Entity, device: Entity) -> bool {
    let Some(inventory) = world.get::<crate::inventory::Inventory>(wearer) else {
        return false;
    };
    let Some(hand) = [inventory.active, 1 - inventory.active]
        .into_iter()
        .find(|&h| {
            inventory.hands[h].is_none() && crate::medical::bodyparts::has_hand(world, wearer, h)
        })
    else {
        return false;
    };
    world
        .entity_mut(device)
        .remove::<(crate::storage::StoredIn, ss13_shared::TilePos)>()
        .insert((
            crate::inventory::CarriedBy(wearer),
            ss13_net::server::Networked,
        ));
    if let Some(mut inventory) = world.get_mut::<crate::inventory::Inventory>(wearer) {
        inventory.hands[hand] = Some(device);
    }
    crate::inventory::refresh_look(world, wearer);
    true
}

/// `on_exit` / `on_device_deletion` of an active module's device, once per process: a device
/// gone deletes its module, one that left the wearer retracts it. True when the module is gone.
fn check_device(world: &mut World, control: Entity, module: Entity) -> bool {
    let Some(device) = world.get::<ModDevice>(module).map(|d| d.0) else {
        return false;
    };
    if world.get_entity(device).is_err() {
        super::server::uninstall(world, control, module);
        world.despawn(module);
        return true;
    }
    let wearer = suit(world, control).and_then(|s| s.wearer);
    let held = world
        .get::<crate::inventory::CarriedBy>(device)
        .map(|c| c.0);
    let inside = world
        .get::<crate::storage::StoredIn>(device)
        .is_some_and(|s| s.0 == module);
    if !inside && (held.is_none() || held != wearer) {
        deactivate(world, control, module, false);
    }
    false
}

/// `dropkey` (`COMSIG_KB_MOB_DROPITEM_DOWN`): the drop key with an extended device in the
/// active hand retracts it. True when it did.
pub fn device_dropkey(world: &mut World, mob: Entity) -> bool {
    let Some(held) = world
        .get::<crate::inventory::Inventory>(mob)
        .and_then(crate::inventory::Inventory::active_item)
    else {
        return false;
    };
    let Some(control) = super::server::worn_suit(world, mob) else {
        return false;
    };
    let Some(module) = suit(world, control).and_then(|s| {
        s.modules.into_iter().find(|&m| {
            world.get::<ModDevice>(m).is_some_and(|d| d.0 == held)
                && world.get::<ModModule>(m).is_some_and(|m| m.active)
        })
    }) else {
        return false;
    };
    deactivate(world, control, module, true)
}

/// The gun in a MOD holster (tg `holstered`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holstered(pub Entity);

/// The holstered gun, if it is still inside the module (`Exited` forgets it).
fn holstered(world: &World, module: Entity) -> Option<Entity> {
    let gun = world.get::<Holstered>(module)?.0;
    world
        .get::<crate::storage::StoredIn>(gun)
        .is_some_and(|s| s.0 == module)
        .then_some(gun)
}

/// tg `holster/on_use`: the gun in the active hand goes in, or the holstered one comes out.
fn holster_use(world: &mut World, control: Entity, module: Entity) {
    let Some(wearer) = suit(world, control).and_then(|s| s.wearer) else {
        return;
    };
    let Some(inventory) = world.get::<crate::inventory::Inventory>(wearer).cloned() else {
        return;
    };
    let say = |world: &mut World, text: &str| tell_mob(world, wearer, Span::Notice, text);
    let sound = |world: &mut World| {
        if let Some(pos) = crate::chem::map_pos(world, control) {
            crate::sound::playsound(
                world,
                crate::sound::PlaySound::new(pos, HOLSTER_SOUND, 100.0, true),
            );
        }
    };
    match holstered(world, module) {
        None => {
            world.entity_mut(module).remove::<Holstered>();
            let Some(held) = inventory.active_item() else {
                say(world, "нечего убирать в кобуру!");
                return;
            };
            let w_class = world
                .get::<ss13_mapload::DmWeight>(held)
                .map_or(0, |w| w.w_class);
            if world.get::<crate::guns::Gun>(held).is_none() || w_class > HOLSTER_MAX_W_CLASS {
                say(world, "не подходит!");
                return;
            }
            // `transferItemToLoc(force = FALSE)`: not an item stuck to the hand.
            if crate::inventory::no_drop(world, held) {
                return;
            }
            if let Some(mut inv) = world.get_mut::<crate::inventory::Inventory>(wearer) {
                let active = inv.active;
                inv.hands[active] = None;
            }
            crate::storage::put_inside(world, held, module);
            world.entity_mut(module).insert(Holstered(held));
            say(world, "оружие убрано в кобуру");
            sound(world);
        }
        Some(gun) if inventory.active_item().is_none() => {
            world.entity_mut(module).remove::<Holstered>();
            world
                .entity_mut(gun)
                .remove::<(crate::storage::StoredIn, ss13_shared::TilePos)>()
                .insert(crate::inventory::CarriedBy(wearer));
            if let Some(mut inv) = world.get_mut::<crate::inventory::Inventory>(wearer) {
                let active = inv.active;
                inv.hands[active] = Some(gun);
            }
            say(world, "оружие извлечено");
            sound(world);
        }
        Some(_) => say(world, "кобура занята!"),
    }
}

/// The part covering the head (`get_part_from_slot(ITEM_SLOT_HEAD)`, else mask, else eyes).
fn head_cover(suit: &ModSuit) -> Option<(Entity, i32)> {
    [
        InventorySlot::Head,
        InventorySlot::Mask,
        InventorySlot::Eyes,
    ]
    .into_iter()
    .find_map(|slot| suit.parts.iter().find(|p| p.slot == slot))
    .map(|p| (p.item, p.flash_protect))
}

/// `on_part_activation`: every required part is sealed.
pub fn on_part_activation(world: &mut World, control: Entity, module: Entity) {
    let Some(suit) = suit(world, control) else {
        return;
    };
    match kind(world, module) {
        Kind::Welding => {
            if let Some((helmet, _)) = head_cover(&suit)
                && let Some(mut c) = world.get_mut::<DmClothing>(helmet)
            {
                c.flash_protect = WELDER_HYPER_SENSITIVE;
            }
        }
        Kind::EmpShield { advanced: true } => {
            if let Some(wearer) = suit.wearer {
                set_emp_protection(world, wearer, PROTECT_SELF | PROTECT_CONTENTS, true);
            }
        }
        Kind::QuickCuff => {
            if let Some(wearer) = suit.wearer {
                world.entity_mut(wearer).insert(FastCuffing);
            }
        }
        Kind::NoSlipWater => {
            if let Some(wearer) = suit.wearer {
                world.entity_mut(wearer).insert(NoSlipWater);
            }
        }
        Kind::AshAccretion => super::supply::ash_sealed(world, control, module),
        Kind::Demoralizer => {
            if let Some(wearer) = suit.wearer {
                world
                    .entity_mut(wearer)
                    .insert(crate::syndie_spraycan::Demoraliser(
                        &crate::syndie_spraycan::MODULE,
                    ));
            }
        }
        Kind::WeaponRecall => {
            super::ninja::on_part_activation(world, control, module, Kind::WeaponRecall)
        }
        k @ (Kind::Waddle | Kind::Springlock) => {
            super::service::on_part_activation(world, control, module, k)
        }
        k @ Kind::JointTorsion => super::general::on_part_activation(world, control, module, k),
        _ => {}
    }
}

/// `on_part_deactivation`.
pub fn on_part_deactivation(world: &mut World, control: Entity, module: Entity) {
    let Some(suit) = suit(world, control) else {
        return;
    };
    match kind(world, module) {
        Kind::Welding => {
            if let Some((helmet, initial)) = head_cover(&suit)
                && let Some(mut c) = world.get_mut::<DmClothing>(helmet)
            {
                c.flash_protect = initial;
            }
        }
        Kind::EmpShield { advanced: true } => {
            if let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) {
                set_emp_protection(world, wearer, PROTECT_SELF | PROTECT_CONTENTS, false);
            }
        }
        Kind::QuickCuff => {
            if let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) {
                world.entity_mut(wearer).remove::<FastCuffing>();
            }
        }
        Kind::NoSlipWater => {
            if let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) {
                world.entity_mut(wearer).remove::<NoSlipWater>();
            }
        }
        Kind::Demoralizer => {
            if let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) {
                world
                    .entity_mut(wearer)
                    .remove::<crate::syndie_spraycan::Demoraliser>();
            }
        }
        Kind::Clamp { .. } => super::supply::drop_crates(world, control, module),
        Kind::AshAccretion => super::supply::shed_ash(world, control, module),
        k @ (Kind::WeaponRecall | Kind::EnergyNet) => {
            super::ninja::on_part_deactivation(world, control, module, k)
        }
        k @ (Kind::Waddle | Kind::Springlock) => {
            super::service::on_part_deactivation(world, control, module, k)
        }
        k @ Kind::JointTorsion => super::general::on_part_deactivation(world, control, module, k),
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Using modules

/// tg `on_select(activator)`: toggles a toggle or active module, uses a usable one.
pub fn on_select(world: &mut World, control: Entity, module: Entity, activator: Entity) {
    let (Some(suit), Some(def)) = (suit(world, control), def_of(world, module)) else {
        return;
    };
    let who = Some(activator);
    let allow_flags = allow_flags(&def, kind(world, module));
    if suit.wearer.is_none() && allow_flags & MODULE_ALLOW_UNWORN == 0 {
        tell_opt(world, who, Span::Warning, "не надет!");
        return;
    }
    let off = !suit.active || suit.activating;
    if (off && allow_flags & (MODULE_ALLOW_INACTIVE | MODULE_ALLOW_UNWORN) == 0)
        || def.module_type == MODULE_PASSIVE
    {
        tell_opt(world, who, Span::Warning, "не активен!");
        return;
    }
    let theme = theme_of(world, &suit);
    if !has_required_parts(&def, suit.part_slots(&theme, true))
        && allow_flags & MODULE_ALLOW_UNWORN == 0
    {
        tell_opt(world, who, Span::Warning, "нужные части не активны!");
        buzz(world, control);
        return;
    }
    if def.module_type == MODULE_USABLE {
        if used(world, control, module, who) {
            on_use(world, control, module, activator);
        }
    } else if world.get::<ModModule>(module).is_some_and(|m| m.active) {
        deactivate(world, control, module, true);
    } else {
        activate(world, control, module, who);
    }
}

/// The module's `allow_flags`. The pathfinder's are written as a `list(...)` in tg, which the
/// converter cannot read as flags; its intent (`MODULE_ALLOW_INACTIVE|MODULE_ALLOW_UNWORN`) is
/// used.
fn allow_flags(def: &ModuleDef, kind: Kind) -> u32 {
    if kind == Kind::Pathfinder {
        def.allow_flags | MODULE_ALLOW_INACTIVE | MODULE_ALLOW_UNWORN
    } else {
        def.allow_flags
    }
}

/// tg `activate(activator)`. True when it turned on.
pub fn activate(
    world: &mut World,
    control: Entity,
    module: Entity,
    activator: Option<Entity>,
) -> bool {
    let (Some(suit), Some(def), Some(state)) = (
        suit(world, control),
        def_of(world, module),
        world.get::<ModModule>(module).cloned(),
    ) else {
        return false;
    };
    if now(world) < state.cooldown_until {
        tell_opt(world, activator, Span::Warning, "на перезарядке!");
        return false;
    }
    if !suit.active || suit.activating || !check_charge(world, control, f64::MIN_POSITIVE) {
        tell_opt(world, activator, Span::Warning, "нет питания!");
        return false;
    }
    let Some(wearer) = suit.wearer else {
        return false;
    };
    // `COMSIG_MODULE_TRIGGERED`.
    if !super::anomalock::may_trigger(world, module, Some(wearer)) {
        return false;
    }
    // `sphere_transform/activate`.
    if state.kind == Kind::Sphere && !super::supply::has_gravity(world, wearer) {
        tell_opt(world, activator, Span::Warning, "нет гравитации!");
        return false;
    }
    if def.module_type == MODULE_ACTIVE {
        if let Some(old) = suit.selected.filter(|&s| s != module) {
            deactivate(world, control, old, false);
        }
        if let Some(mut s) = world.get_mut::<ModSuit>(control) {
            s.selected = Some(module);
        }
        match world.get::<ModDevice>(module).map(|d| d.0) {
            Some(device) => {
                let device_name = name(world, device);
                if !extend_device(world, wearer, device) {
                    if let Some(mut s) = world.get_mut::<ModSuit>(control)
                        && s.selected == Some(module)
                    {
                        s.selected = None;
                    }
                    let text = format!("не удаётся выдвинуть {device_name}!");
                    tell_opt(world, activator, Span::Warning, text);
                    return false;
                }
                tell_opt(
                    world,
                    activator,
                    Span::Notice,
                    format!("{device_name} выдвинут"),
                );
            }
            None => {
                world.entity_mut(wearer).insert(ModuleSelected);
                let text = format!(
                    "{} активирован, используйте средней кнопкой мыши",
                    name(world, module)
                );
                tell_mob(world, wearer, Span::Notice, text);
            }
        }
    }
    if let Some(mut m) = world.get_mut::<ModModule>(module) {
        m.active = true;
    }
    on_activation(world, control, module);
    refresh_buttons(world, suit.holder);
    true
}

/// tg `deactivate(activator, display_message)`.
pub fn deactivate(world: &mut World, control: Entity, module: Entity, display: bool) -> bool {
    let (Some(suit), Some(def)) = (suit(world, control), def_of(world, module)) else {
        return false;
    };
    // `atrocinator/deactivate`: no way back once flying off.
    if super::service::stuck_on(world, module) {
        tell_opt(world, suit.wearer, Span::Danger, "Слишком поздно.");
        return false;
    }
    if let Some(mut m) = world.get_mut::<ModModule>(module) {
        m.active = false;
    }
    if def.module_type == MODULE_ACTIVE {
        if let Some(mut s) = world.get_mut::<ModSuit>(control)
            && s.selected == Some(module)
        {
            s.selected = None;
        }
        let device = world.get::<ModDevice>(module).map(|d| d.0);
        if let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) {
            if device.is_none() {
                world.entity_mut(wearer).remove::<ModuleSelected>();
            }
            if display {
                let text = match device {
                    Some(device) => format!("{} убран", name(world, device)),
                    None => format!("{} деактивирован", name(world, module)),
                };
                tell_mob(world, wearer, Span::Notice, text);
            }
        }
        // `transferItemToLoc(device, src, force = TRUE)`.
        if let Some(device) = device.filter(|&d| world.get_entity(d).is_ok()) {
            crate::storage::put_inside(world, device, module);
        }
    }
    on_deactivation(world, control, module);
    refresh_buttons(world, suit.holder);
    true
}

/// tg `used(activator)`: the cooldown starts. True when it could be used.
pub fn used(world: &mut World, control: Entity, module: Entity, activator: Option<Entity>) -> bool {
    let (Some(def), Some(state)) = (
        def_of(world, module),
        world.get::<ModModule>(module).cloned(),
    ) else {
        return false;
    };
    let now = now(world);
    if now < state.cooldown_until {
        tell_opt(world, activator, Span::Warning, "на перезарядке!");
        return false;
    }
    if !check_charge(world, control, def.use_energy_cost) {
        tell_opt(world, activator, Span::Warning, "недостаточно заряда!");
        return false;
    }
    // `COMSIG_MODULE_TRIGGERED`.
    let wearer = suit(world, control).and_then(|s| s.wearer);
    if !super::anomalock::may_trigger(world, module, wearer) {
        return false;
    }
    // The adrenaline boost's own `used()`: its radium.
    if !super::ninja::may_use(world, control, module, state.kind) {
        return false;
    }
    if let Some(mut m) = world.get_mut::<ModModule>(module) {
        m.cooldown_until = now + f64::from(def.cooldown_time) / 10.0;
    }
    true
}

/// tg `on_use(activator)` of the usable modules ported here (the others do nothing).
fn on_use(world: &mut World, control: Entity, module: Entity, activator: Entity) {
    let sound = match kind(world, module) {
        Kind::Bikehorn => PlaySoundArgs(BIKEHORN_SOUND, 100.0, false),
        // `rcd_scan(src, fade_time = 10 SECONDS)`.
        Kind::Constructor => PlaySoundArgs(RCD_SCAN_SOUND, 50.0, true),
        Kind::Holster => return holster_use(world, control, module),
        Kind::Gps => return super::supply::gps_use(world, control, module),
        Kind::OreBag => return super::supply::orebag_use(world, control, module),
        Kind::Pathfinder => return super::pathfinder::on_use(world, control, module, activator),
        k @ (Kind::SelfCleaner | Kind::Tanner | Kind::Balloon | Kind::PaperDispenser) => {
            return super::service::on_use(world, control, module, activator, k);
        }
        k @ (Kind::Dispenser | Kind::JumpJet) => {
            return super::general::on_use(world, control, module, activator, k);
        }
        k => {
            super::ninja::on_use(world, control, module, k);
            return;
        }
    };
    if let Some(pos) = crate::chem::map_pos(world, control) {
        let PlaySoundArgs(path, volume, vary) = sound;
        crate::sound::playsound(world, crate::sound::PlaySound::new(pos, path, volume, vary));
    }
    let cost = def_of(world, module).map_or(0.0, |d| d.use_energy_cost);
    drain_power(world, control, cost);
}

/// tg `drain_power(amount)`: nothing is taken when there is not enough.
pub(crate) fn drain_power(world: &mut World, control: Entity, amount: f64) -> bool {
    if !check_charge(world, control, amount) {
        return false;
    }
    subtract_charge(world, control, amount);
    true
}

/// What a selected module's middle click is about (tg `on_select_use(target)`).
#[derive(Clone, Copy, Debug)]
pub struct SelectUse {
    pub control: Entity,
    pub module: Entity,
    pub client: Entity,
    pub wearer: Entity,
    pub target: Entity,
}

/// tg `on_select_use(target)` of a selected module without a device: the health analyzer's
/// scan and the modules of `super::supply` and `super::science`.
pub fn on_select_use(
    world: &mut World,
    control: Entity,
    module: Entity,
    client: Entity,
    target: Entity,
) {
    let (Some(suit), Some(def)) = (suit(world, control), def_of(world, module)) else {
        return;
    };
    let Some(wearer) = suit.wearer else {
        return;
    };
    let traits = crate::status_effects::incapacitation(world, wearer);
    if def.allow_flags & MODULE_ALLOW_INCAPACITATED == 0
        && (traits.incapacitated || world.get::<Stat>(wearer) != Some(&Stat::Conscious))
    {
        return;
    }
    let kind = kind(world, module);
    // `sphere_transform/used`: `lavaland_equipment_pressure_check`.
    if kind == Kind::Sphere && !super::supply::low_pressure(world, wearer) {
        tell_mob(world, wearer, Span::Warning, "слишком высокое давление!");
        if let Some(pos) = crate::chem::map_pos(world, control) {
            crate::sound::playsound(
                world,
                crate::sound::PlaySound::new(pos, super::supply::DRY_FIRE, 25.0, true),
            );
        }
        return;
    }
    if !used(world, control, module, Some(wearer)) {
        return;
    }
    let ctx = SelectUse {
        control,
        module,
        client,
        wearer,
        target,
    };
    match kind {
        Kind::Clamp { loader } => return super::supply::clamp(world, ctx, loader),
        Kind::Drill => return super::supply::drill(world, ctx),
        Kind::Hydraulic => return super::supply::hydraulic(world, ctx),
        Kind::Magnet => return super::supply::magnet(world, ctx),
        Kind::Sphere => return super::supply::sphere_fire(world, ctx),
        Kind::Teleporter => return super::science::teleporter(world, ctx),
        Kind::Kinesis => return super::science::kinesis(world, ctx),
        Kind::MicrowaveBeam => return super::service::microwave_beam(world, ctx),
        Kind::Recycler { donk } => return super::general::recycler_dispense(world, ctx, donk),
        _ => {}
    }
    if super::ninja::on_select_use(world, control, module, kind, target) {
        return;
    }
    if kind != Kind::HealthAnalyzer || world.get::<Health>(target).is_none() {
        return;
    }
    let mode = world.get::<ModModule>(module).map_or(0, |m| m.mode);
    let message = match mode {
        0 => crate::health_scan::healthscan(world, target),
        1 => crate::health_scan::woundscan(world, None, target, false),
        _ => {
            tell_mob(
                world,
                wearer,
                Span::Warning,
                "Химический анализ недоступен.",
            );
            None
        }
    };
    if let Some(message) = message {
        world.write_message(ss13_net::chat::server::SendChat {
            clients: vec![client],
            message,
        });
    }
    drain_power(world, control, def.use_energy_cost);
}

/// `on_activation`.
fn on_activation(world: &mut World, control: Entity, module: Entity) {
    let Some(wearer) = suit(world, control).and_then(|s| s.wearer) else {
        return;
    };
    match kind(world, module) {
        Kind::Flashlight => light_on(world, module, wearer),
        Kind::Magboot => {
            world.entity_mut(wearer).insert(NoSlip);
        }
        Kind::Jetpack { advanced } => {
            let stabilize = world.get::<ModModule>(module).is_none_or(|m| m.stabilize);
            let cost = def_of(world, module).map_or(0.0, |d| d.use_energy_cost);
            let drift_force = if advanced {
                ADVANCED_JETPACK_DRIFT_FORCE
            } else {
                JETPACK_DRIFT_FORCE
            };
            // `setup_trail`: `trail_follow/ion/grav_allowed`, generated only while floating
            // (`should_trigger`), which the plain ion trail checks by itself.
            world.entity_mut(wearer).insert((
                Jetpack {
                    control,
                    module,
                    stabilize,
                    drift_force,
                    cost,
                },
                crate::effects::trail::Trail::new(crate::effects::trail::TrailKind::Ion),
            ));
        }
        Kind::Visor(hud) => {
            world.entity_mut(wearer).insert(hud);
        }
        Kind::NightVision => {
            world.entity_mut(wearer).insert(ModNightVision);
        }
        Kind::Megaphone => {
            world.entity_mut(wearer).insert((
                ModMegaphone { control, module },
                VoiceSpan(MEGAPHONE_VOICE, None),
            ));
        }
        Kind::ReagentScanner { advanced } => {
            world
                .entity_mut(wearer)
                .insert(super::science::ReagentScanner { module, advanced });
        }
        Kind::Antigrav => super::science::antigrav_on(world, control, wearer),
        Kind::Sphere => super::supply::sphere_on(world, control, module, wearer),
        k @ Kind::Stealth { .. } => super::ninja::on_activation(world, control, module, k),
        Kind::Atrocinator => super::service::atrocinator_on(world, control, module, wearer),
        Kind::Recycler { donk } => {
            super::general::recycler_on(world, control, module, wearer, donk)
        }
        _ => {}
    }
}

/// Takes off `wearer` what the module's `on_activation` gave it.
fn strip_wearer(world: &mut World, module: Entity, kind: Kind, wearer: Entity) {
    match kind {
        Kind::Magboot => {
            world.entity_mut(wearer).remove::<NoSlip>();
        }
        Kind::Jetpack { .. } => {
            if world
                .get::<Jetpack>(wearer)
                .is_some_and(|j| j.module == module)
            {
                world
                    .entity_mut(wearer)
                    .remove::<(Jetpack, crate::effects::trail::Trail)>();
            }
        }
        Kind::Visor(_) => {
            world.entity_mut(wearer).remove::<VisorHud>();
        }
        Kind::NightVision => {
            world.entity_mut(wearer).remove::<ModNightVision>();
        }
        Kind::ReagentScanner { .. }
            if world
                .get::<super::science::ReagentScanner>(wearer)
                .is_some_and(|r| r.module == module) =>
        {
            world
                .entity_mut(wearer)
                .remove::<super::science::ReagentScanner>();
        }
        Kind::Antigrav => super::science::antigrav_off(world, module, wearer),
        Kind::Sphere => super::supply::sphere_off(world, module, wearer),
        Kind::Magnet => super::supply::magnet_off(world, wearer),
        Kind::Stealth { .. } => super::ninja::strip(world, module, kind, wearer),
        Kind::Atrocinator => super::service::atrocinator_off(world, module, wearer),
        Kind::Recycler { .. } => super::general::recycler_off(world, module, wearer),
        Kind::Megaphone
            if world
                .get::<ModMegaphone>(wearer)
                .is_some_and(|m| m.module == module) =>
        {
            {
                world.entity_mut(wearer).remove::<ModMegaphone>();
                // A handheld megaphone in the active hand keeps its voice.
                let handheld = world
                    .get::<crate::inventory::Inventory>(wearer)
                    .and_then(crate::inventory::Inventory::active_item)
                    .and_then(|i| world.get::<crate::devices::Megaphone>(i))
                    .is_some_and(|m| m.voiced == Some(wearer));
                if !handheld {
                    world.entity_mut(wearer).remove::<VoiceSpan>();
                }
            }
        }
        _ => {}
    }
}

/// `on_deactivation`.
fn on_deactivation(world: &mut World, control: Entity, module: Entity) {
    let wearer = suit(world, control).and_then(|s| s.wearer);
    let kind = kind(world, module);
    if kind == Kind::Flashlight {
        light_off(world, module);
    }
    if kind == Kind::Kinesis {
        super::science::clear_grab(world, module, true);
    }
    if let Some(w) = wearer.filter(|&w| world.get_entity(w).is_ok()) {
        strip_wearer(world, module, kind, w);
    }
}

/// `jetpack/stabilize` (`COMSIG_MOVABLE_SPACEMOVE`) with `check_on_move.Invoke(FALSE)`: an
/// active jetpack with the charge for a thrust holds a weightless wearer when stabilized or on
/// its own step; the own step pays the thrust (`move_react`'s `check_on_move.Invoke(TRUE)`).
pub fn jetpack_holds(world: &mut World, mob: Entity, dir: Option<Dir>, continuous: bool) -> bool {
    let Some(jet) = world.get::<Jetpack>(mob).copied() else {
        return false;
    };
    let own_step = !continuous && dir.is_some();
    if !(jet.stabilize || own_step) || !check_charge(world, jet.control, jet.cost) {
        return false;
    }
    if own_step {
        subtract_charge(world, jet.control, jet.cost);
    }
    true
}

/// Whether a weightless `mob` can thrust at all (its HUD does not say it is stuck).
pub fn jetpack_ready(world: &World, mob: Entity) -> bool {
    world
        .get::<Jetpack>(mob)
        .is_some_and(|j| check_charge(world, j.control, j.cost))
}

/// `TRAIT_NOGRAV_ALWAYS_DRIFT`: an active jetpack without stabilizers.
pub fn always_drifts(world: &World, mob: Entity) -> bool {
    world.get::<Jetpack>(mob).is_some_and(|j| !j.stabilize)
}

/// `min(inertia_move_multiplier_passive, inertia_move_multiplier_active)`: a jetpack divides the
/// drift's loop delay by its `drift_force`.
pub fn inertia_multiplier(world: &World, e: Entity) -> f64 {
    world
        .get::<Jetpack>(e)
        .map_or(1.0, |j| 1.0 / f64::from(j.drift_force.max(1.0)))
}

/// `megaphone/handle_speech`: every line of a wearer with an active megaphone module pays
/// `use_energy_cost`.
pub fn megaphone_spoke(world: &mut World, speaker: Entity) {
    let Some(m) = world.get::<ModMegaphone>(speaker).copied() else {
        return;
    };
    let cost = def_of(world, m.module).map_or(0.0, |d| d.use_energy_cost);
    drain_power(world, m.control, cost);
}

/// The data HUDs a worn active visor gives `mob`: (security, medical).
pub fn visor_huds(world: &World, mob: Entity) -> (bool, bool) {
    world
        .get::<VisorHud>(mob)
        .map_or((false, false), |v| (v.security, v.medical))
}

/// Whether `mob`'s MOD gives it the trait `name` (`crate::clothing::traits` names, read by
/// `crate::clothing::traits::has_trait`): an active visor's `visor_traits`, the night vision
/// module, and the `on_part_activation` traits of modules whose parts are sealed.
// Cost: per check, a worn suit lookup (its slots) and a pass over its modules (a handful).
pub fn wearer_trait(world: &World, mob: Entity, name: &str) -> bool {
    use crate::clothing::traits::{MESON_VISION, THERMAL_VISION, TRUE_NIGHT_VISION};
    let visor = world.get::<VisorHud>(mob).copied().unwrap_or_default();
    let vision = match name {
        MESON_VISION => visor.meson,
        THERMAL_VISION => visor.thermal,
        TRUE_NIGHT_VISION => visor.night || world.get::<ModNightVision>(mob).is_some(),
        _ => false,
    };
    if vision {
        return true;
    }
    let Some(suit) = super::server::worn_suit(world, mob).and_then(|c| world.get::<ModSuit>(c))
    else {
        return false;
    };
    suit.modules.iter().any(|&m| {
        world.get::<ModModule>(m).is_some_and(|s| {
            (s.part_activated && part_traits(s.kind).contains(&name))
                || super::general::module_trait(world, m, s, name)
        })
    })
}

/// The traits a module's `on_part_activation` adds to the wearer.
fn part_traits(kind: Kind) -> &'static [&'static str] {
    use crate::clothing::traits as t;
    match kind {
        Kind::HeadProtector => &[t::HEAD_INJURY_BLOCKED],
        Kind::Constructor => &[t::QUICK_BUILD],
        Kind::QuickCarry { advanced: false } => &[t::FASTMED, t::QUICK_CARRY],
        Kind::QuickCarry { advanced: true } => &[t::FASTMED, t::QUICKER_CARRY],
        Kind::ShoveBlocker => &[
            t::BRAWLING_KNOCKDOWN_BLOCKED,
            t::NO_STAGGER,
            t::NO_THROW_HITPUSH,
        ],
        Kind::ShockAbsorber => &[t::BATON_RESISTANCE],
        Kind::SignlangRadio => &[t::CAN_SIGN_ON_COMMS],
        _ => &[],
    }
}

/// The sealed module of `kind` in `mob`'s MOD: (control unit, module).
fn sealed_module(world: &World, mob: Entity, kind: Kind) -> Option<(Entity, Entity)> {
    let control = super::server::worn_suit(world, mob)?;
    let suit = world.get::<ModSuit>(control)?;
    suit.modules
        .iter()
        .copied()
        .find(|&m| {
            world
                .get::<ModModule>(m)
                .is_some_and(|s| s.part_activated && s.kind == kind)
        })
        .map(|m| (control, m))
}

/// `shock_absorber/mob_batoned` (`COMSIG_MOB_BATONED`): the hit costs `use_energy_cost` and
/// sparks.
pub fn batoned(world: &mut World, mob: Entity) {
    let Some((control, module)) = sealed_module(world, mob, Kind::ShockAbsorber) else {
        return;
    };
    let cost = def_of(world, module).map_or(0.0, |d| d.use_energy_cost);
    drain_power(world, control, cost);
    if let Some(pos) = crate::explosions::turf_of(world, mob) {
        crate::effects::particles::do_sparks(world, 5, true, pos);
    }
}

/// `longfall/z_impact_react` (`COMSIG_LIVING_Z_IMPACT`): with the charge for
/// `use_energy_cost × levels` the wearer lands unhurt (staggered after two levels or more).
/// True when it cancelled the damage.
pub fn longfall_landing(world: &mut World, mob: Entity, levels: u32) -> bool {
    let Some((control, module)) = sealed_module(world, mob, Kind::Longfall) else {
        return false;
    };
    let cost = def_of(world, module).map_or(0.0, |d| d.use_energy_cost) * f64::from(levels);
    if !drain_power(world, control, cost) {
        return false;
    }
    let extreme = levels >= 2;
    if extreme {
        let dead = crate::status_effects::cannot_stagger(world, mob);
        if let Some(mut e) = crate::status_effects::effects_mut(world, mob) {
            e.adjust_staggered_up_to(
                crate::security::STAGGERED_SLOWDOWN_LENGTH * levels as f32,
                10.0,
                dead,
            );
        }
    }
    // `new /obj/effect/temp_visual/mook_dust(fell_on)`.
    if let Some(fell_on) = crate::explosions::turf_of(world, mob) {
        crate::effects::temp_visual::spawn(world, fell_on, super::general::MOOK_DUST);
    }
    let who = crate::security::name_of(world, mob);
    let others = if extreme {
        format!("{who} безопасно приземляется, но едва удерживается на ногах.")
    } else {
        format!("{who} безопасно и весьма стильно приземляется на ноги.")
    };
    let own = format!("{} защищает вас от урона!", name(world, module));
    if let Some(pos) = crate::explosions::turf_of(world, mob) {
        let lines = crate::pull::visible_message(
            world,
            pos,
            ss13_shared::chat::ChatChannel::Info,
            (Span::Notice, others),
            &[(mob, Span::Notice, own)],
        );
        for line in lines {
            world.write_message(line);
        }
    }
    true
}

/// `TRAIT_MADNESS_IMMUNE` from an active meson visor.
pub fn madness_immune(world: &World, mob: Entity) -> bool {
    world.get::<VisorHud>(mob).is_some_and(|v| v.meson)
}

/// BandaStation `/obj/item/mod/module` `worn_icon_species`: the module overlays of a species.
fn species_modules_dmi(world: &World, mob: Entity) -> Option<&'static str> {
    match crate::species::def_of(world, mob).key {
        "vulpkanin" => Some("icons/bandastation/mob/species/vulpkanin/clothing/modules.dmi"),
        "tajaran" => Some("icons/bandastation/mob/species/tajaran/clothing/modules.dmi"),
        "skrell" => Some("icons/bandastation/mob/species/skrell/clothing/modules.dmi"),
        _ => None,
    }
}

/// `get_current_overlay_state`.
fn overlay_state(def: &ModuleDef, state: &ModModule, now: f64) -> Option<String> {
    let pick = if !def.overlay_use.is_empty() && now < state.cooldown_until {
        &def.overlay_use
    } else if !def.overlay_active.is_empty() && state.active {
        &def.overlay_active
    } else {
        &def.overlay_inactive
    };
    (!pick.is_empty()).then(|| pick.clone())
}

/// `on_install`'s overlay target: the part in the first required slot, else the unit.
fn overlay_target(world: &World, suit: &ModSuit, def: &ModuleDef, control: Entity) -> Entity {
    let Some(&first) = def.required_slots.first() else {
        return control;
    };
    let theme = theme_of(world, suit);
    if theme.slot_flags & first != 0 {
        return control;
    }
    suit.parts
        .iter()
        .find(|p| crate::inventory::slot_bit(p.slot) & first != 0)
        .map_or(control, |p| p.item)
}

/// The worn overlays of every module (`generate_worn_overlay`) onto their items' [`ModOverlays`];
/// true when one changed (the wearer is drawn again).
// Cost: per suit per tick, a pass over its modules (a handful) and an icon lookup each.
pub fn refresh_overlays(world: &mut World, control: Entity) -> bool {
    let Some(suit) = suit(world, control) else {
        return false;
    };
    let theme = theme_of(world, &suit);
    let sealed = suit.part_slots(&theme, true);
    let now = now(world);
    let species_dmi = suit.wearer.and_then(|w| species_modules_dmi(world, w));
    // `use_mod_colors`: the unit's `color` (here its paint tint, `super::paint`).
    let mod_color = world
        .get::<ss13_shared::Appearance>(control)
        .and_then(|a| a.color);
    let mut wanted: Vec<(Entity, Vec<ModOverlay>)> = suit
        .parts
        .iter()
        .map(|p| p.item)
        .chain([control])
        .map(|e| (e, Vec::new()))
        .collect();
    for &module in &suit.modules {
        let (Some(mut def), Some(state)) = (
            def_of(world, module),
            world.get::<ModModule>(module).cloned(),
        ) else {
            continue;
        };
        if !def.mask_worn_overlay && !has_required_parts(&def, sealed) {
            continue;
        }
        let mut color = if def.use_mod_colors { mod_color } else { None };
        // The subtypes' `generate_worn_overlay`: per skin; the insignia in its own color, the
        // syndicate optical suite "on" in combat mode.
        if is_under(&def.path, INSIGNIA) {
            def.overlay_inactive = format!("module_insignia-{}", suit.skin);
            color = ss13_mapload::value::parse_color(&def.color);
        } else if is_under(&def.path, WELDING_SYNDICATE) {
            let combat = suit
                .wearer
                .and_then(|w| world.get::<crate::combat::CombatMode>(w))
                .is_some_and(|c| c.0);
            let on = if combat { "on" } else { "off" };
            def.overlay_inactive = format!("module_armorbooster_{on}-{}", suit.skin);
        }
        // `plasma_stabilizer/generate_worn_overlay`: the violet visor over the sealed helmet.
        if state.kind == Kind::PlasmaStabilizer
            && let Some(visor) = super::general::stabilizer_visor(world, &suit)
        {
            let target = overlay_target(world, &suit, &def, control);
            if let Some((_, list)) = wanted.iter_mut().find(|(e, _)| *e == target) {
                list.push(visor);
            }
        }
        let Some(icon_state) = overlay_state(&def, &state, now) else {
            continue;
        };
        let dmi = if def.overlay_icon.is_empty() {
            MODULES_WORN_DMI
        } else {
            def.overlay_icon.as_str()
        };
        // BandaStation `worn_icon_species`: the wearer's species file first.
        let Some(id) = world
            .get_resource::<ss13_mapload::fidelity::IconIndex>()
            .and_then(|i| {
                species_dmi
                    .and_then(|s| i.get(s, &icon_state))
                    .or_else(|| i.get(dmi, &icon_state))
            })
        else {
            continue;
        };
        let overlay = ModOverlay {
            icon_state: id,
            color,
            masked: def.mask_worn_overlay,
        };
        // `mask_worn_overlay`: on every sealed part and the unit while active
        // (`get_parts(all = TRUE)`, `part_datum.sealed`), each masked by its own sprite.
        let targets: Vec<Entity> = if def.mask_worn_overlay {
            suit.parts
                .iter()
                .filter(|p| p.sealed)
                .map(|p| p.item)
                .chain(suit.active.then_some(control))
                .collect()
        } else {
            vec![overlay_target(world, &suit, &def, control)]
        };
        for target in targets {
            if let Some((_, list)) = wanted.iter_mut().find(|(e, _)| *e == target) {
                list.push(overlay);
            }
        }
    }
    let mut changed = false;
    for (e, list) in wanted {
        let now_has = world.get::<ModOverlays>(e).map(|o| o.0.clone());
        match (now_has, list.is_empty()) {
            (None, true) => {}
            (Some(old), _) if old == list => {}
            (Some(_), true) => {
                world.entity_mut(e).remove::<ModOverlays>();
                changed = true;
            }
            (_, false) => {
                world.entity_mut(e).insert(ModOverlays(list));
                changed = true;
            }
        }
    }
    changed
}

/// tg `on_process(seconds_per_tick)`: with its parts sealed, an active module pays its active
/// cost (or turns off without it), an idle one its idle cost.
pub fn on_process(world: &mut World, control: Entity, module: Entity, dt: f64) {
    let (Some(def), Some(state)) = (
        def_of(world, module),
        world.get::<ModModule>(module).cloned(),
    ) else {
        return;
    };
    if !state.part_activated {
        return;
    }
    if state.active && check_device(world, control, module) {
        return;
    }
    if state.active {
        if !drain_power(world, control, active_power(world, module) * dt) {
            deactivate(world, control, module, true);
            return;
        }
        match state.kind {
            // `sphere_transform/on_active_process`: no gravity, no ball; `on_statchange`: an
            // unconscious wearer neither.
            Kind::Sphere => {
                if let Some(wearer) = suit(world, control).and_then(|s| s.wearer)
                    && (!super::supply::has_gravity(world, wearer)
                        || world.get::<Stat>(wearer) != Some(&Stat::Conscious))
                {
                    deactivate(world, control, module, true);
                }
            }
            Kind::Kinesis => super::science::kinesis_process(world, control, module, dt),
            Kind::ThermalRegulator => super::general::regulate(world, control, module, dt),
            // `t_ray/on_active_process`: `t_ray_scan(mod.wearer, 0.8 SECONDS, range)` on the
            // shared pulse.
            Kind::TRay => {
                if let Some(wearer) = suit(world, control).and_then(|s| s.wearer)
                    && let Some(mut requests) =
                        world.get_resource_mut::<crate::t_scanner::TRayRequests>()
                {
                    requests.0.push((wearer, T_RAY_RANGE));
                }
            }
            _ => {}
        }
    } else {
        drain_power(world, control, def.idle_power_cost * dt);
    }
    if state.kind == Kind::Springlock {
        super::service::springlock_gas(world, control, module);
    }
}

/// `active_power_cost` (the flashlight's follows its range).
pub fn active_power(world: &World, module: Entity) -> f64 {
    let Some(state) = world.get::<ModModule>(module) else {
        return 0.0;
    };
    if state.kind == Kind::Flashlight {
        return FLASHLIGHT_POWER_PER_RANGE * f64::from(state.light_range);
    }
    def_of(world, module).map_or(0.0, |d| d.active_power_cost)
}

/// `COMSIG_MOD_UPDATE_SPEED`: what the module adds to the suit's slowdown.
pub fn slowdown(world: &World, module: Entity) -> f32 {
    match world.get::<ModModule>(module) {
        Some(m) if m.active && m.kind == Kind::Magboot => {
            def_of(world, module).map_or(0.0, |d| d.slowdown_active)
        }
        Some(m) if m.kind == Kind::AshAccretion => super::supply::ash_slowdown(world, module),
        // `/datum/movespeed_modifier/sphere` on the wearer.
        Some(m) if m.active && m.kind == Kind::Sphere => super::supply::SPHERE_SPEED,
        _ => 0.0,
    }
}

// ---------------------------------------------------------------------------------------------
// Configuration

/// `get_configuration`.
pub fn configuration(world: &World, module: Entity) -> Vec<ModuleConfig> {
    let Some(state) = world.get::<ModModule>(module) else {
        return Vec::new();
    };
    match state.kind {
        Kind::Flashlight => {
            let (min, max) = def_of(world, module)
                .and_then(|d| d.light)
                .map_or((2.0, 5.0), |l| (l.3, l.4));
            vec![ModuleConfig {
                key: "light_range".into(),
                display_name: "Дальность света".into(),
                kind: "number".into(),
                value: format!("{}", state.light_range),
                values: vec![format!("{min}"), format!("{max}")],
            }]
        }
        Kind::HealthAnalyzer => vec![ModuleConfig {
            key: "mode".into(),
            display_name: "Режим сканирования".into(),
            kind: "list".into(),
            value: SCAN_MODES[state.mode.min(SCAN_MODES.len() - 1)].into(),
            values: SCAN_MODES.iter().map(|m| (*m).to_owned()).collect(),
        }],
        Kind::DisposalConnector => super::supply::disposal_configuration(world, module),
        Kind::Jetpack { .. } => vec![ModuleConfig {
            key: "stabilizers".into(),
            display_name: "Стабилизаторы".into(),
            kind: "bool".into(),
            value: if state.stabilize { "1" } else { "0" }.into(),
            values: Vec::new(),
        }],
        k @ (Kind::ThermalRegulator | Kind::StatusReadout) => {
            super::general::configuration(world, module, k)
        }
        _ => Vec::new(),
    }
}

/// `configure_edit(key, value)`, the value checked against the module's limits.
pub fn configure_edit(world: &mut World, control: Entity, module: Entity, key: &str, value: &str) {
    let Some(state) = world.get::<ModModule>(module).cloned() else {
        return;
    };
    match (state.kind, key) {
        (Kind::Flashlight, "light_range") => {
            let Ok(range) = value.trim().parse::<f32>() else {
                return;
            };
            let (min, max) = def_of(world, module)
                .and_then(|d| d.light)
                .map_or((2.0, 5.0), |l| (l.3, l.4));
            if !range.is_finite() {
                return;
            }
            if let Some(mut m) = world.get_mut::<ModModule>(module) {
                m.light_range = range.clamp(min, max);
            }
            if let Some((target, _)) = state.lit {
                light_off(world, module);
                light_on(world, module, target);
            }
        }
        (Kind::HealthAnalyzer, "mode") => {
            if let Some(i) = SCAN_MODES.iter().position(|m| *m == value)
                && let Some(mut m) = world.get_mut::<ModModule>(module)
            {
                m.mode = i;
            }
        }
        (Kind::DisposalConnector, "disposal_tag") => {
            super::supply::disposal_configure(world, module, value);
        }
        // `configure_jetpack(text2num(value))`: an active jetpack's wearer follows at once.
        (Kind::Jetpack { .. }, "stabilizers") => {
            let stabilize = matches!(value.trim(), "1" | "true" | "TRUE");
            if let Some(mut m) = world.get_mut::<ModModule>(module) {
                m.stabilize = stabilize;
            }
            if let Some(wearer) = suit(world, control).and_then(|s| s.wearer)
                && let Some(mut jet) = world.get_mut::<Jetpack>(wearer)
                && jet.module == module
            {
                jet.stabilize = stabilize;
            }
        }
        (k @ (Kind::ThermalRegulator | Kind::StatusReadout), key) => {
            super::general::configure_edit(world, module, k, key, value)
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// The flashlight

/// `#rrggbb` to RGB (white when malformed).
fn parse_color(text: &str) -> [u8; 3] {
    let hex = text.trim_start_matches('#');
    let byte = |i: usize| {
        hex.get(i..i + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    match (byte(0), byte(2), byte(4)) {
        (Some(r), Some(g), Some(b)) => [r, g, b],
        _ => [255, 255, 255],
    }
}

fn light_on(world: &mut World, module: Entity, wearer: Entity) {
    let (Some(state), Some(def)) = (
        world.get::<ModModule>(module).cloned(),
        def_of(world, module),
    ) else {
        return;
    };
    let Some((_, power, color, ..)) = def.light else {
        return;
    };
    let light = LightSource {
        range: state.light_range,
        power,
        color: parse_color(&color),
        height: 1.0,
        angle: 360,
        dir: Dir::South,
        offset: [0, 0],
    };
    // Another light on the wearer stays (one `Optics` light per entity).
    match world.get_mut::<Optics>(wearer) {
        Some(mut o) if o.light.is_none() => o.light = Some(light),
        Some(_) => return,
        None => {
            world.entity_mut(wearer).insert(Optics {
                light: Some(light),
                ..default()
            });
        }
    }
    if let Some(mut m) = world.get_mut::<ModModule>(module) {
        m.lit = Some((wearer, light));
    }
}

fn light_off(world: &mut World, module: Entity) {
    let Some((target, light)) = world
        .get_mut::<ModModule>(module)
        .and_then(|mut m| m.lit.take())
    else {
        return;
    };
    if world.get_entity(target).is_err() {
        return;
    }
    if let Some(mut o) = world.get_mut::<Optics>(target)
        && o.light == Some(light)
    {
        if !o.opaque && o.tile.is_none() {
            world.entity_mut(target).remove::<Optics>();
        } else {
            o.light = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(path: &str) -> ModuleDef {
        ModuleDef {
            path: path.into(),
            ..Default::default()
        }
    }

    #[test]
    fn kinds_follow_module_types() {
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/welding")),
            Kind::Welding
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/magboot/advanced")),
            Kind::Magboot
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/emp_shield/advanced")),
            Kind::EmpShield { advanced: true }
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/jetpack/advanced")),
            Kind::Jetpack { advanced: true }
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/visor/sechud")),
            Kind::Visor(VisorHud {
                security: true,
                ..default()
            })
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/visor/thermal")),
            Kind::Visor(VisorHud {
                thermal: true,
                ..default()
            })
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/night")),
            Kind::NightVision
        );
        assert_eq!(Kind::of(&def("/obj/item/mod/module/t_ray")), Kind::TRay);
        for (path, kind) in [
            ("/obj/item/mod/module/dispenser", Kind::Dispenser),
            ("/obj/item/mod/module/dispenser/ninja", Kind::StarDispenser),
            ("/obj/item/mod/module/paper_dispenser", Kind::PaperDispenser),
            ("/obj/item/mod/module/jump_jet", Kind::JumpJet),
            (
                "/obj/item/mod/module/recycler/donk",
                Kind::Recycler { donk: true },
            ),
            (
                "/obj/item/mod/module/recycler",
                Kind::Recycler { donk: false },
            ),
            ("/obj/item/mod/module/mouthhole", Kind::Mouthhole),
        ] {
            assert_eq!(Kind::of(&def(path)), kind, "{path}");
        }
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/quick_carry/advanced")),
            Kind::QuickCarry { advanced: true }
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/shove_blocker/locked")),
            Kind::ShoveBlocker
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/longfall")),
            Kind::Longfall
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/holster")),
            Kind::Holster
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/noslip")),
            Kind::NoSlipWater
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/clamp/loader")),
            Kind::Clamp { loader: true }
        );
        assert_eq!(Kind::of(&def("/obj/item/mod/module/magnet")), Kind::Magnet);
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/reagent_scanner/advanced")),
            Kind::ReagentScanner { advanced: true }
        );
        assert_eq!(
            Kind::of(&def(
                "/obj/item/mod/module/anomaly_locked/teleporter/prebuilt"
            )),
            Kind::Teleporter
        );
        assert_eq!(
            Kind::of(&def("/obj/item/mod/module/pathfinder")),
            Kind::Pathfinder
        );
        let mut storage = def("/obj/item/mod/module/storage/bluespace");
        storage.storage = Some(Default::default());
        assert_eq!(Kind::of(&storage), Kind::Storage);
    }

    /// The anti-slip module's trait stops water slips only.
    #[test]
    fn anti_slip_resists_water_only() {
        use crate::janitor::{TURF_WET_LUBE, TURF_WET_WATER};
        let mut world = World::new();
        let mob = world.spawn_empty().id();
        assert!(!resists_wet_slip(&world, mob, TURF_WET_WATER));
        world.entity_mut(mob).insert(NoSlipWater);
        assert!(resists_wet_slip(&world, mob, TURF_WET_WATER));
        assert!(!resists_wet_slip(&world, mob, TURF_WET_LUBE));
    }

    #[test]
    fn required_parts_need_one_slot_of_each_entry() {
        let mut d = def("/obj/item/mod/module/flashlight");
        // `ITEM_SLOT_HEAD|ITEM_SLOT_MASK`.
        d.required_slots = vec![(1 << 6) | (1 << 5)];
        assert!(has_required_parts(&d, 1 << 6));
        assert!(!has_required_parts(&d, 1 << 10));
        d.required_slots.push(1 << 2);
        assert!(!has_required_parts(&d, 1 << 6));
        assert!(has_required_parts(&d, (1 << 6) | (1 << 2)));
        assert!(has_required_parts(&def("/obj/item/mod/module/storage"), 0));
    }

    #[test]
    fn light_colors_parse() {
        assert_eq!(parse_color("#FF8000"), [255, 128, 0]);
        assert_eq!(parse_color("nonsense"), [255, 255, 255]);
    }
}
