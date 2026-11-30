//! Pyrotechnic reagents on mobs and turfs (server), after tg
//! `chemistry/reagents/pyrotechnic_reagents.dm`: their `on_mob_life` ([`metabolized`], handed
//! over by `crate::chem` every `SSmobs` tick) and `expose_*` ([`expose`], from
//! `crate::janitor::expose_by`).
//!
//! - Thermite in the blood burns (0.5 a second); on a turf it coats it
//!   (`crate::effects::thermite`). Nitroglycerin heals the heart.
//! - Chlorine trifluoride in the blood stokes the fire stacks and burns by them; splashed on a
//!   mob it adds stacks, ignites it and lights a fire under it; on a floor it may strip the tile
//!   or burn it, and lights the 3×3 around.
//! - Phlogiston in the blood stokes and burns; on a mob a stack, a burn and fire. Napalm in the
//!   blood stokes; touching it (or a patch, a vapor) adds up to 20 stacks.
//! - Cryostylane and pyrosium in the blood burn oxygen there to cool or heat the body.
//!   Cryostylane slows surgery on its host (1.1-1.5 times by purity, a minute a unit up to 5),
//!   tints it cyan, goes 5 times slower in a corpse, and 5 u of it sprayed hurt the slimes on a
//!   tile.
//! - Teslium shocks its host every 5-30 ticks for 5-20 and doubles the shocks it takes
//!   ([`conductivity`]); energized jelly does that to all but slimes, whom it rouses and rests
//!   instead.
// The explosions, flashes, smoke and sparks of these reagents are reactions (`crate::effects`).
// shortcut: no luminescent extract cooldown of energized jelly (luminescents' extracts are not
// ported, docs/parity/mobs/species-list.md).

use bevy::prelude::*;
use ss13_atmos::Atmos;
use ss13_atmos::reactions::FIRE_MINIMUM_TEMPERATURE_TO_EXIST;
use ss13_reagents::metabolism::Metabolized;
use ss13_reagents::{Chemistry, ReagentId};
use ss13_shared::TilePos;

use crate::combat::CombatRng;
use crate::health::DamageType;
use crate::medical::organs::{self, Slot};

pub const THERMITE: &str = "/datum/reagent/thermite";
pub const NITROGLYCERIN: &str = "/datum/reagent/nitroglycerin";
pub const CLF3: &str = "/datum/reagent/clf3";
pub const PHLOGISTON: &str = "/datum/reagent/phlogiston";
pub const NAPALM: &str = "/datum/reagent/napalm";
pub const CRYOSTYLANE: &str = "/datum/reagent/cryostylane";
pub const PYROSIUM: &str = "/datum/reagent/pyrosium";
pub const TESLIUM: &str = "/datum/reagent/teslium";
pub const ENERGIZED_JELLY: &str = "/datum/reagent/teslium/energized_jelly";
const OXYGEN: &str = "/datum/reagent/oxygen";
/// `/obj/effect/hotspot` defaults (`volume`, `FIRE_MINIMUM_TEMPERATURE_TO_EXIST`).
const HOTSPOT_VOLUME: f64 = 125.0;
const FLOOR: &str = "/turf/open/floor";
/// cryostylane's `CRYO_SPEED_PREFACTOR`, `CRYO_SPEED_CONSTANT`; `COLOR_CYAN`.
const CRYO_SPEED_PREFACTOR: f32 = 0.4;
const CRYO_SPEED_CONSTANT: f32 = 0.1;
const COLOR_CYAN: [u8; 4] = [0, 255, 255, 255];
const PLATING: &str = "/turf/open/floor/plating";

/// Cryostylane in the blood (`on_mob_add` to `on_mob_delete`): the surgery slowdown it gave
/// (`add_surgery_speed_mod`, until `until` in game time) and the cyan `color`
/// (`crate::inventory` tints the body). `crate::chem` keeps metabolizing a mob with it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Cryostylane {
    pub surgery: f32,
    pub until: f64,
}

/// Teslium's `shock_timer` (ticks since the last shock).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TesliumTimer(pub u32);

fn rand(world: &mut World, low: u32, high: u32) -> u32 {
    world.get_resource_or_init::<CombatRng>().range(low, high)
}

fn chance(world: &mut World, percent: f32) -> bool {
    world.get_resource_or_init::<CombatRng>().chance(percent)
}

fn hurt(world: &mut World, mob: Entity, kind: DamageType, amount: f32) {
    crate::mobs::defense::hurt(world, mob, kind, amount, None);
}

fn fire_stacks(world: &World, mob: Entity) -> f32 {
    world
        .get::<crate::fire::FireStacks>(mob)
        .map_or(0.0, |f| f.stacks)
}

/// Burns `amount` of the blood's oxygen (as much as is there); true if there was any.
fn burn_oxygen(world: &mut World, chem: &Chemistry, mob: Entity, amount: f32) -> bool {
    let Some(oxygen) = chem.id(OXYGEN) else {
        return false;
    };
    let Some(mut m) = world.get_mut::<crate::chem::MobReagents>(mob) else {
        return false;
    };
    if m.blood.has(oxygen).is_none() {
        return false;
    }
    m.blood.remove_reagent(oxygen, amount);
    true
}

/// `adjust_bodytemperature` and, for a human, `adjust_coretemperature`.
fn warm(world: &mut World, mob: Entity, kelvin: f32) {
    let human = world.get::<crate::human::HumanLook>(mob).is_some();
    if let Some(mut r) = world.get_mut::<crate::breath::Respiration>(mob) {
        r.bodytemperature = (r.bodytemperature + f64::from(kelvin)).max(0.0);
        if human {
            r.coretemperature = (r.coretemperature + f64::from(kelvin)).max(0.0);
        }
    }
}

/// The `on_mob_life` of the pyrotechnics metabolized this tick.
pub fn metabolized(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    list: &[Metabolized],
    secs: f32,
) {
    let mut teslium = false;
    for m in list {
        let def = chem.def(m.id);
        let r = m.ratio;
        match def.path.as_str() {
            THERMITE => hurt(world, mob, DamageType::Burn, 0.5 * r * secs),
            NITROGLYCERIN => {
                // `normalise_creation_purity()`.
                let purity = m.creation_purity / def.purity;
                organs::adjust_organ_loss(world, mob, Slot::Heart, -0.5 * r * secs * purity);
            }
            CLF3 => {
                crate::fire::adjust_fire_stacks(world, mob, 0.1 * r * secs);
                let stacks = fire_stacks(world, mob).max(1.0);
                hurt(world, mob, DamageType::Burn, 0.015 * stacks * r * secs);
            }
            PHLOGISTON => {
                crate::fire::adjust_fire_stacks(world, mob, 0.5 * r * secs);
                let stacks = fire_stacks(world, mob).max(0.15);
                hurt(world, mob, DamageType::Burn, 0.15 * stacks * r * secs);
            }
            NAPALM => crate::fire::adjust_fire_stacks(world, mob, 0.5 * r * secs),
            CRYOSTYLANE => {
                if world.get::<Cryostylane>(mob).is_none() {
                    cryostylane_add(world, mob, m.held, m.creation_purity);
                }
                if burn_oxygen(world, chem, mob, r * secs) {
                    warm(world, mob, -30.0 * r * secs);
                }
                // `on_mob_life`'s rate, then `on_mob_dead`'s: "slower consumption when dead".
                let dead =
                    world.get::<crate::health::Stat>(mob) == Some(&crate::health::Stat::Dead);
                let rate = if dead { 0.125 } else { 0.625 } * ss13_reagents::REAGENTS_METABOLISM;
                if let Some(mut reagents) = world.get_mut::<crate::chem::MobReagents>(mob)
                    && let Some(own) = reagents.blood.reagents.iter_mut().find(|x| x.id == m.id)
                {
                    own.metabolization_rate = rate;
                }
            }
            PYROSIUM => {
                if burn_oxygen(world, chem, mob, 0.5 * r * secs) {
                    warm(world, mob, 15.0 * r * secs);
                }
            }
            TESLIUM | ENERGIZED_JELLY => {
                let slime = world.get::<crate::human::HumanLook>(mob).is_some()
                    && crate::species::def_of(world, mob).biotypes & crate::species::biotype::SLIME
                        != 0;
                if def.path == ENERGIZED_JELLY && slime {
                    // `-20` deciseconds.
                    if let Some(mut effects) = crate::status_effects::effects_mut(world, mob) {
                        effects.adjust_all_immobility(-2.0 * r * secs);
                    }
                    crate::status_effects::adjust_stamina(world, mob, -5.0 * r * secs);
                    continue;
                }
                teslium = true;
                teslium_tick(world, mob);
            }
            _ => {}
        }
    }
    // A new teslium starts its own timer.
    if !teslium && world.get::<TesliumTimer>(mob).is_some() {
        world.entity_mut(mob).remove::<TesliumTimer>();
    }
    // `cryostylane/on_mob_delete`.
    if world.get::<Cryostylane>(mob).is_some()
        && crate::chem::blood_amount(world, mob, CRYOSTYLANE) <= 0.0
    {
        world.entity_mut(mob).remove::<Cryostylane>();
        crate::inventory::refresh_look(world, mob);
    }
}

/// `cryostylane/on_mob_add`: "between a 1.1x and a 1.5x to surgery time depending on purity",
/// for a minute a unit (5 at most), and the cyan body.
fn cryostylane_add(world: &mut World, mob: Entity, amount: f32, creation_purity: f32) {
    let surgery = 1.0 + (CRYO_SPEED_PREFACTOR * (1.0 - creation_purity) + CRYO_SPEED_CONSTANT);
    let until = world.resource::<Time>().elapsed_secs_f64() + f64::from((amount * 60.0).min(300.0));
    world.entity_mut(mob).insert(Cryostylane { surgery, until });
    crate::inventory::refresh_look(world, mob);
}

/// The patient's `mob_surgery_speed_mods` (`crate::medical::surgery`): cryostylane's.
pub fn surgery_speed_mod(world: &World, mob: Entity) -> f32 {
    let now = world.resource::<Time>().elapsed_secs_f64();
    world
        .get::<Cryostylane>(mob)
        .filter(|c| now < c.until)
        .map_or(1.0, |c| c.surgery)
}

/// `color = COLOR_CYAN` on a drawn body: the color multiplies every overlay that has its own
/// (the others take the body's).
pub fn tint_cyan(appearance: &mut ss13_shared::Appearance) {
    let mul = |a: [u8; 4], b: [u8; 4]| -> [u8; 4] {
        std::array::from_fn(|i| (u16::from(a[i]) * u16::from(b[i]) / 255) as u8)
    };
    appearance.color = Some(mul(appearance.color.unwrap_or([255; 4]), COLOR_CYAN));
    for overlay in &mut appearance.overlays {
        if let Some(own) = overlay.color {
            overlay.color = Some(mul(own, COLOR_CYAN));
        }
    }
}

/// `teslium/on_mob_life`: `shock_timer++`, a shock at `rand(5, 30)` or more.
fn teslium_tick(world: &mut World, mob: Entity) {
    let timer = world.get::<TesliumTimer>(mob).map_or(0, |t| t.0) + 1;
    if timer < rand(world, 5, 30) {
        world.entity_mut(mob).insert(TesliumTimer(timer));
        return;
    }
    world.entity_mut(mob).insert(TesliumTimer(0));
    let damage = rand(world, 5, 20) as f32;
    // `SHOCK_NOGLOVES`: from inside, the gloves do not matter.
    crate::wires::electrocute_act(world, mob, damage, mob, 1.0);
}

/// teslium's `MODIFY_PHYSIOLOGY(PHYS_COEFF_ELEC_CONDUCTIVITY, 2)` from `on_mob_metabolize` to
/// `on_mob_end_metabolize`: doubled by each teslium type metabolizing in the blood
/// (`crate::wires`' `electrocute_act`).
pub fn conductivity(world: &World, mob: Entity) -> f32 {
    let (Some(m), Some(chem)) = (
        world.get::<crate::chem::MobReagents>(mob),
        world.get_resource::<crate::chem::Chem>(),
    ) else {
        return 1.0;
    };
    m.blood
        .reagents
        .iter()
        .filter(|r| r.metabolizing && chem.0.is_type(r.id, TESLIUM))
        .fold(1.0, |c, _| c * 2.0)
}

/// `new /obj/effect/hotspot(pos)` unless one is there (`locate(/obj/effect/hotspot)`).
fn hotspot(world: &mut World, pos: TilePos) {
    if let Some(mut atmos) = world.get_resource_mut::<Atmos>()
        && atmos.hotspot(pos).is_none()
    {
        atmos.new_hotspot(pos, HOTSPOT_VOLUME, FIRE_MINIMUM_TEMPERATURE_TO_EXIST);
    }
}

fn turf_path(world: &World, pos: TilePos) -> Option<String> {
    crate::construction::turf_at(world, pos).and_then(|t| crate::construction::path_of(world, t))
}

/// `expose_mob` / `expose_turf` of the pyrotechnics; `living` and `turf` as
/// `crate::janitor::expose_by` found the target.
#[allow(clippy::too_many_arguments)]
pub fn expose(
    world: &mut World,
    chem: &Chemistry,
    target: Entity,
    id: ReagentId,
    volume: f32,
    methods: u32,
    touch_protection: f32,
    turf: Option<TilePos>,
    living: bool,
) {
    use crate::janitor::{PATCH, TOUCH, VAPOR};
    let path = chem.def(id).path.as_str();
    match (path, turf) {
        // "damages slime simplemobs when 5u is sprayed".
        (CRYOSTYLANE, Some(pos)) if volume >= 5.0 => {
            let slimes: Vec<Entity> = world
                .resource::<ss13_world::SpatialIndex>()
                .on_tile(pos)
                .iter()
                .copied()
                .filter(|&e| world.get::<crate::science::xenobio::Slime>(e).is_some())
                .collect();
            for slime in slimes {
                let damage = rand(world, 15, 30) as f32;
                hurt(world, slime, DamageType::Tox, damage);
            }
        }
        (THERMITE, Some(pos)) if volume >= 1.0 => crate::effects::thermite::add(world, pos, volume),
        (CLF3, Some(pos)) => clf3_turf(world, pos, volume),
        (CLF3, None) if living => {
            crate::fire::adjust_fire_stacks(world, target, (volume / 5.0).min(10.0));
            crate::fire::ignite_mob(world, target);
            if let Some(&pos) = world.get::<TilePos>(target) {
                hotspot(world, pos);
            }
        }
        (PHLOGISTON, None) if living => {
            crate::fire::adjust_fire_stacks(world, target, 1.0);
            let burn = (0.3 * fire_stacks(world, target) * (1.0 - touch_protection)).max(0.3);
            hurt(world, target, DamageType::Burn, burn);
            crate::fire::ignite_mob(world, target);
        }
        (NAPALM, None) if living && methods & (TOUCH | VAPOR | PATCH) != 0 => {
            crate::fire::adjust_fire_stacks(world, target, (volume / 4.0).min(20.0));
        }
        _ => {}
    }
}

/// `clf3/expose_turf`: plating may be scraped away (10% + 5% broken + 10% burnt), a floor
/// loses its tile (`volume`%) or else burns (`volume`%); a floor lights the 3×3 around.
fn clf3_turf(world: &mut World, pos: TilePos, volume: f32) {
    let is = |world: &World, root: &str| {
        turf_path(world, pos).is_some_and(|p| ss13_mapload::fidelity::is_under(&p, root))
    };
    if is(&*world, PLATING) {
        let damaged = crate::construction::turf_at(world, pos)
            .and_then(|t| world.get::<crate::turf_damage::TurfDamaged>(t).copied())
            .unwrap_or_default();
        let percent = 10.0
            + f32::from(u8::from(damaged.burnt)) * 1.0
            + 5.0 * f32::from(u8::from(damaged.broken));
        if chance(world, percent) {
            crate::construction::scrape_away(world, pos, true);
        }
    }
    if is(&*world, FLOOR) && chance(world, volume) {
        // `make_plating()`: plating keeps itself.
        if !is(&*world, PLATING) {
            crate::construction::scrape_away(world, pos, true);
        }
    } else if chance(world, volume) {
        crate::turf_damage::burn_tile(world, pos);
    }
    if is(&*world, FLOOR) {
        for dx in -1..=1 {
            for dy in -1..=1 {
                let near = TilePos::new(pos.x + dx, pos.y + dy, pos.z);
                if turf_path(world, near).is_some_and(|p| p.starts_with("/turf/open")) {
                    hotspot(world, near);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_reagents::{ChemData, ReagentDef};

    fn def(path: &str) -> ReagentDef {
        ReagentDef {
            path: path.into(),
            name: String::new(),
            description: String::new(),
            color: "#000000".into(),
            taste_description: String::new(),
            taste_mult: 1.0,
            metabolization_rate: 0.2,
            overdose_threshold: 0.0,
            ph: 7.0,
            specific_heat: 200.0,
            chemical_flags: 0,
            purity: 1.0,
            creation_purity: 1.0,
            inverse_chem: None,
            inverse_chem_val: 0.25,
            purge_multiplier: 1.0,
            toxpwr: 0.0,
            health_required: 0.0,
            liver_tolerance_multiplier: 1.0,
            liver_damage_multiplier: 1.0,
            silent_toxin: false,
            boozepwr: 0.0,
            brute_heal: 0.0,
            nutriment_factor: 0.0,
            penetrates_skin: 0,
            default_container: String::new(),
            addiction_types: Vec::new(),
        }
    }

    #[test]
    fn napalm_sticks_by_touch_not_by_mouth() {
        use crate::janitor::{INGEST, TOUCH};
        let mut world = World::new();
        world.init_resource::<Time>();
        let chem = Chemistry::new(ChemData {
            reagents: vec![def(NAPALM)],
            ..Default::default()
        });
        let touched = world.spawn_empty().id();
        // `min(volume / 4, 20)`.
        expose(&mut world, &chem, touched, 0, 40.0, TOUCH, 0.0, None, true);
        assert_eq!(fire_stacks(&world, touched), 10.0);
        let drinker = world.spawn_empty().id();
        expose(&mut world, &chem, drinker, 0, 40.0, INGEST, 0.0, None, true);
        assert_eq!(fire_stacks(&world, drinker), 0.0);
    }

    #[test]
    fn napalm_in_the_blood_stokes_the_fire() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let chem = Chemistry::new(ChemData {
            reagents: vec![def(NAPALM)],
            ..Default::default()
        });
        let mob = world.spawn_empty().id();
        let m = Metabolized {
            id: 0,
            volume: 0.4,
            ratio: 1.0,
            overdosed: false,
            overdose_started: false,
            current_cycle: 1,
            creation_purity: 1.0,
            held: 10.0,
        };
        metabolized(&mut world, &chem, mob, &[m], 2.0);
        // `0.5 * ratio * seconds`.
        assert_eq!(fire_stacks(&world, mob), 1.0);
    }

    #[test]
    fn cryostylane_slows_surgery_and_tints_while_in_the_blood() {
        use std::sync::Arc;
        let mut world = World::new();
        world.init_resource::<Time>();
        let chem = Chemistry::new(ChemData {
            reagents: vec![def(CRYOSTYLANE)],
            ..Default::default()
        });
        world.insert_resource(crate::chem::Chem(Arc::new(chem.clone())));
        let mut blood = crate::chem::mob_holder();
        blood.add_reagent(&chem, 0, 2.0, 310.0, None, None, true, false);
        let mob = world
            .spawn(crate::chem::MobReagents {
                blood,
                stomach: crate::chem::mob_holder(),
                drunk: 0.0,
            })
            .id();
        let m = Metabolized {
            id: 0,
            volume: 0.05,
            ratio: 1.0,
            overdosed: false,
            overdose_started: false,
            current_cycle: 1,
            creation_purity: 0.5,
            held: 2.0,
        };
        metabolized(&mut world, &chem, mob, &[m], 2.0);
        // 1 + 0.4 * (1 - 0.5) + 0.1.
        assert!((surgery_speed_mod(&world, mob) - 1.3).abs() < 1e-6);
        let rate = world
            .get::<crate::chem::MobReagents>(mob)
            .unwrap()
            .blood
            .reagents[0]
            .metabolization_rate;
        assert!((rate - 0.125).abs() < 1e-6, "{rate}");
        world
            .get_mut::<crate::chem::MobReagents>(mob)
            .unwrap()
            .blood = crate::chem::mob_holder();
        metabolized(&mut world, &chem, mob, &[], 2.0);
        assert_eq!(surgery_speed_mod(&world, mob), 1.0);
        assert!(world.get::<Cryostylane>(mob).is_none());
    }

    #[test]
    fn cyan_multiplies_colored_overlays() {
        let mut look = ss13_shared::Appearance {
            icon_state: ss13_shared::IconStateId(0),
            layer: ss13_shared::Layer(4.0),
            plane: -4,
            color: None,
            pixel_offset: [0, 0],
            rotation: 0,
            scale: [1.0, 1.0],
            overlays: Vec::new(),
            mouse_opacity: ss13_shared::MouseOpacity::Icon,
            glide: 0,
            filters: Vec::new(),
            maptext: None,
        };
        let mut skin = ss13_shared::Overlay::new(ss13_shared::IconStateId(1));
        skin.color = Some([200, 100, 50, 255]);
        look.overlays.push(skin);
        look.overlays
            .push(ss13_shared::Overlay::new(ss13_shared::IconStateId(2)));
        tint_cyan(&mut look);
        assert_eq!(look.color, Some([0, 255, 255, 255]));
        assert_eq!(look.overlays[0].color, Some([0, 100, 50, 255]));
        assert_eq!(look.overlays[1].color, None);
    }

    #[test]
    fn metabolizing_teslium_doubles_shocks() {
        use std::sync::Arc;
        let mut world = World::new();
        let chem = Chemistry::new(ChemData {
            reagents: vec![def(TESLIUM), def(ENERGIZED_JELLY)],
            ..Default::default()
        });
        world.insert_resource(crate::chem::Chem(Arc::new(chem.clone())));
        let mut blood = crate::chem::mob_holder();
        blood.add_reagent(&chem, 0, 5.0, 310.0, None, None, true, false);
        blood.add_reagent(&chem, 1, 5.0, 310.0, None, None, true, false);
        let mob = world
            .spawn(crate::chem::MobReagents {
                blood,
                stomach: crate::chem::mob_holder(),
                drunk: 0.0,
            })
            .id();
        // Not metabolized yet: no `on_mob_metabolize`.
        assert_eq!(conductivity(&world, mob), 1.0);
        for r in &mut world
            .get_mut::<crate::chem::MobReagents>(mob)
            .unwrap()
            .blood
            .reagents
        {
            r.metabolizing = true;
        }
        // Each subtype's `on_mob_metabolize` doubles it.
        assert_eq!(conductivity(&world, mob), 4.0);
    }
}
