//! The Path of Rust (`knowledge/rust_lore.dm`) and heretic rust: `rust_heretic_act` of turfs,
//! objects and mobs (`atom_act.dm` and its overrides), the heretic rust element's corruption of
//! who walks on it (`/datum/element/rust/heretic`, `rust_corruption.dm`), `rust_healing`
//! (`elements/rust_healing.dm`) and the Rustbringer's Oath.
//!
//! - The grasp of a Rust heretic wrecks robotic limbs (500 brute each) and rusts silicons and
//!   bots; right-clicked on anything not living it rusts it (an airlock loses main power
//!   first) and is used up.
//! - The Toxic Blade disgusts (50).
//! - `rust_strength` is 1, an ascended heretic's 4 (`RUST_RESISTANCE_ORGANIC`); a turf rusts
//!   when it is at least its `rust_resistance`. Heretic rust leaves a glowing rune.
//! - Who steps onto heretic rust (not a heretic, not magic-resistant, not flying or phased)
//!   gets a fresh `rust_corruption`; leaving it ends it. A mech takes 20 brute.
//! - Heretics of other paths heal on rust (`rust_healing(FALSE, 1.5, 5)`) every 2 s.
//! - The Oath (three corpses on the bridge, anywhere without a bridge): every station floor and
//!   wall rusts outward from the rune, 2 s a tile of distance; on rust the Rustbringer heals
//!   (1 a second of brute, burn, toxin and oxygen, 4 of stamina, 1 of blood) and has the
//!   `conditional_immunities` ([`rust_immune`]).
// shortcut: no heal sparkle (`/obj/effect/temp_visual/heal`) of rust healing.

use super::*;
use crate::wall_damage::{GlowingRune, HereticRust, Rusty};
use ss13_mapload::construct::DmTurfBuild;
use ss13_mapload::fidelity::is_under;

pub const RUST_START: &str = "/datum/heretic_knowledge/limited_amount/starting/base_rust";
pub const RUST_BLADE_UPGRADE: &str = "/datum/heretic_knowledge/blade_upgrade/rust";
pub const RUST_FINAL: &str = "/datum/heretic_knowledge/ultimate/rust_final";
const BRIDGE: &str = "/area/station/command/bridge";
const GLOWING_RUNE: &str = "/obj/effect/glowing_rune";
const CORDON: &str = "/turf/cordon";
const SAFE_CAPS_SPARE: &str = "/obj/structure/secure_safe/caps_spare";
const COLOR_RUSTED_GLASS: [u8; 4] = [0x91, 0x7c, 0x65, 255];
/// `RUST_RESISTANCE_BASIC`, `RUST_RESISTANCE_ORGANIC`.
pub const RUST_BASIC: u32 = 1;
pub const RUST_ORGANIC: u32 = 4;
/// The trait source of the Oath's stun immunity.
const OATH_SOURCE: &str = "rust_final";

/// The Rustbringer: the Oath's `immunities_active` and its `Life` clock.
#[derive(Component, Clone, Copy, Debug)]
pub struct Rustbringer {
    pub active: bool,
    pub next_life: f64,
}

/// A heretic's `Life` clock for `rust_healing` (`SSmobs`, 2 s).
#[derive(Component, Clone, Copy, Debug)]
pub struct RustHealing {
    pub next_life: f64,
}

/// The Oath's spreading rust: tiles by when they rust, latest first.
#[derive(Resource, Clone, Debug, Default)]
pub struct RustSpread(pub Vec<(f64, TilePos)>);

/// `heretic_data.rust_strength`: 1, `RUST_RESISTANCE_ORGANIC` once ascended; `null` (the
/// default `RUST_RESISTANCE_BASIC`) for anyone else.
// shortcut: the rust passive's levels (`heretic_passive.dm`) do not raise it.
pub fn rust_strength(world: &World, mob: Entity) -> u32 {
    match world.get::<Heretic>(mob) {
        Some(h) if h.ascended => RUST_ORGANIC,
        _ => RUST_BASIC,
    }
}

/// `is_touching_rust()`: the mob's turf is rusty, unless it is phased or in a vent.
pub fn is_touching_rust(world: &World, mob: Entity) -> bool {
    if world.get::<crate::spells::effects::Jaunting>(mob).is_some()
        || world.get::<crate::ventcrawl::Ventcrawling>(mob).is_some()
    {
        return false;
    }
    world
        .get::<TilePos>(mob)
        .and_then(|&pos| crate::construction::turf_at(world, pos))
        .is_some_and(|t| world.get::<Rusty>(t).is_some())
}

/// The Oath's `conditional_immunities` are on (read by `crate::antag::heretic::paths::grants`,
/// `crate::medical::bioware::shock_immune` and `crate::bump`).
pub fn rust_immune(world: &World, mob: Entity) -> bool {
    world.get::<Rustbringer>(mob).is_some_and(|r| r.active)
}

/// `do_rust_heretic_act`: `target.rust_heretic_act(rust_strength)`.
pub fn do_rust_heretic_act(world: &mut World, mob: Entity, target: Entity) -> bool {
    let strength = rust_strength(world, mob);
    rust_heretic_act(world, target, strength)
}

/// `rust_heretic_act(rust_strength)` of anything; true when it did something.
pub fn rust_heretic_act(world: &mut World, target: Entity, strength: u32) -> bool {
    if world.get::<DmTurfBuild>(target).is_some() {
        return world
            .get::<TilePos>(target)
            .copied()
            .is_some_and(|pos| rust_turf_act(world, pos, strength));
    }
    if world.get::<crate::silicon::Silicon>(target).is_some() {
        hurt(world, target, DamageType::Brute, 500.0);
        return true;
    }
    if world.get::<crate::bots::Bot>(target).is_some() {
        hurt(world, target, DamageType::Brute, 400.0);
        return true;
    }
    if world.get::<crate::mecha::Mech>(target).is_some() {
        crate::mecha::core::take_damage(world, target, 500.0, DamageType::Brute, "", None);
        return true;
    }
    let Some(path) = world
        .get::<ss13_mapload::DmObj>(target)
        .map(|o| o.path.clone())
    else {
        return false;
    };
    if is_under(&path, CRUCIBLE) {
        return false;
    }
    if let Some(kind) = crate::antag::cult::server::Dispenser::of(&path) {
        dispenser_crumbles(world, target, kind);
    }
    if is_under(&path, SAFE_CAPS_SPARE) {
        crate::obj_damage::take_damage_penetrating(world, target, 100.0, DamageType::Brute, 100.0);
        return true;
    }
    if world
        .get::<crate::doors::Door>(target)
        .is_some_and(|d| d.kind == ss13_mapload::DoorKind::Windoor)
    {
        return rust_windoor(world, target);
    }
    if is_under(&path, "/obj/machinery") {
        let damage = 500.0 + strength as f32 * 200.0;
        crate::obj_damage::take_bomb_damage(world, target, damage);
        return true;
    }
    if is_under(&path, "/obj/structure") {
        crate::obj_damage::take_damage(world, target, 500.0, DamageType::Brute);
        return true;
    }
    false
}

/// `/turf/rust_heretic_act`: strong enough for its `rust_resistance`, the turf rusts by magic
/// and a glowing rune appears.
pub fn rust_turf_act(world: &mut World, pos: TilePos, strength: u32) -> bool {
    let Some(turf) = crate::construction::turf_at(world, pos) else {
        return false;
    };
    let Some(build) = world.get::<DmTurfBuild>(turf) else {
        return false;
    };
    // `/turf/cordon/rust_heretic_act`.
    if is_under(&build.path, CORDON) || (strength as f32) < build.rust_resistance {
        return false;
    }
    if !crate::wall_damage::rust_turf(world, pos, true) {
        return false;
    }
    if let Some(rune) = crate::construction::spawn_obj(world, GLOWING_RUNE, pos) {
        // `glowing_rune/Initialize`: `small_rune_[rand(1, 12)]` at a random offset.
        let state = format!("small_rune_{}", rand(world, 12) + 1);
        let offset = [rand(world, 13) as i16 - 6, rand(world, 13) as i16 - 6];
        let id = icon(world, ELDRITCH_DMI, &state);
        if let Some(mut appearance) = world.get_mut::<ss13_shared::Appearance>(rune) {
            if let Some(id) = id {
                appearance.icon_state = id;
            }
            appearance.pixel_offset = offset;
        }
        world.entity_mut(rune).insert(GlowingRune);
    }
    true
}

/// `/obj/structure/destructible/cult/item_dispenser/rust_heretic_act`: its heretic
/// counterpart appears and the floor rusts (then the structure takes its 500 brute).
fn dispenser_crumbles(
    world: &mut World,
    target: Entity,
    kind: crate::antag::cult::server::Dispenser,
) {
    use crate::antag::cult::server::Dispenser;
    let Some(&pos) = world.get::<TilePos>(target) else {
        return;
    };
    let made = match kind {
        Dispenser::Altar => "/obj/effect/heretic_rune",
        Dispenser::Archives => CODEX,
        Dispenser::Forge => CRUCIBLE,
    };
    let what = name_of(world, target);
    let Some(item) = crate::construction::spawn_obj(world, made, pos) else {
        warn!("heretic: no prototype for {made}");
        return;
    };
    if kind == Dispenser::Altar {
        world.entity_mut(item).insert(TransmutationRune::default());
    }
    let found = name_of(world, item);
    visible(
        world,
        target,
        "",
        &format!(
            "{} рассыпается в пыль. Среди праха вы замечаете {found}.",
            capitalize(&what)
        ),
        Span::Notice,
    );
    rust_turf_act(world, pos, RUST_BASIC);
}

/// `/obj/machinery/door/window/rust_heretic_act`: rusty glass, no armor, half its integrity
/// gone and a fifth of its maximum left.
fn rust_windoor(world: &mut World, door: Entity) -> bool {
    if world.get::<Rusty>(door).is_some() {
        return false;
    }
    if let Some(mut appearance) = world.get_mut::<ss13_shared::Appearance>(door) {
        appearance.color = Some(COLOR_RUSTED_GLASS);
    }
    crate::wall_damage::add_rust(world, door);
    if let Some(mut obj) = world.get_mut::<ss13_mapload::DmObj>(door) {
        obj.armor_melee = 0.0;
        obj.armor_bomb = 0.0;
        obj.armor_acid = 0.0;
    }
    let current = world
        .get::<crate::obj_damage::Integrity>(door)
        .map_or(0.0, |i| i.current);
    crate::obj_damage::take_damage_flagless(world, door, current * 0.5);
    // `modify_max_integrity(initial(max_integrity) * 0.2)`: what is over it is lost.
    let Some(max) = world.get_mut::<ss13_mapload::DmObj>(door).map(|mut o| {
        o.max_integrity *= 0.2;
        o.max_integrity
    }) else {
        return true;
    };
    let current = world
        .get::<crate::obj_damage::Integrity>(door)
        .map_or(0.0, |i| i.current);
    if current > max {
        crate::obj_damage::take_damage_flagless(world, door, current - max);
    }
    true
}

/// A carbon's robotic limbs take `amount` brute each (`robotic_limb.receive_damage`).
pub fn damage_robotic_limbs(world: &mut World, mob: Entity, amount: f32) {
    let Some(limbs) = world.get::<crate::medical::wounds::Limbs>(mob) else {
        return;
    };
    let zones: Vec<crate::zone::BodyZone> = crate::zone::BodyZone::ALL
        .into_iter()
        .filter(|&z| limbs.limb(z).robotic && !limbs.limb(z).missing)
        .collect();
    for zone in zones {
        crate::bots::hurt_zone_raw(world, mob, zone, DamageType::Brute, amount);
    }
}

/// `base_rust/on_mansus_grasp`: robotic limbs wrecked, silicons and bots rusted.
pub fn rust_grasp(world: &mut World, mob: Entity, target: Entity) {
    if world.get::<HumanLook>(target).is_some() {
        damage_robotic_limbs(world, target, 500.0);
    }
    do_rust_heretic_act(world, mob, target);
}

/// The grasp right-clicked on something not living (`cast_on_secondary_hand_hit` and
/// `base_rust/on_secondary_mansus_grasp`): an airlock loses main power, the target rusts, the
/// hand is used.
pub fn grasp_secondary(world: &mut World, mob: Entity, hand: Entity, target: Entity) -> bool {
    if world.get::<MansusFist>(hand).is_none_or(|f| f.owner != mob)
        || target == mob
        || is_living(world, target)
        || !world.get::<Heretic>(mob).is_some_and(|h| h.has(RUST_START))
    {
        return false;
    }
    if !can_act(world, mob) {
        return true;
    }
    if world
        .get::<crate::doors::Door>(target)
        .is_some_and(|d| d.kind == ss13_mapload::DoorKind::Airlock)
    {
        crate::wires::lose_power(world, target, true);
    }
    do_rust_heretic_act(world, mob, target);
    // `SECONDARY_ATTACK_CONTINUE_CHAIN`: the feedback, `CLICK_CD_MELEE`, the hand used.
    say(world, mob, "R'CH T'H TR'TH!");
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/items/tools/welder.ogg", 50.0, true),
        );
    }
    let t = now(world);
    world.entity_mut(mob).insert(NextMove(t + 0.8));
    super::clicks::grasp_used(world, mob, hand);
    true
}

/// `blade_upgrade/rust`: the Toxic Blade disgusts.
pub fn rust_blade(world: &mut World, mob: Entity, target: Entity) {
    if mob != target
        && world
            .get::<Heretic>(mob)
            .is_some_and(|h| h.has(RUST_BLADE_UPGRADE))
    {
        crate::medical::stomach::adjust_disgust(world, target, 50.0);
    }
}

/// Someone moved onto `pos`: heretic rust corrupts the living anew (`on_entered` after the old
/// tile's `on_exited`) and hurts a mech; anything else ends the corruption.
fn stepped(world: &mut World, e: Entity, pos: TilePos) {
    let heretic_rust = crate::construction::turf_at(world, pos)
        .is_some_and(|t| world.get::<HereticRust>(t).is_some());
    if world.get::<crate::mecha::Mech>(e).is_some() {
        if heretic_rust {
            crate::mecha::core::take_damage(world, e, 20.0, DamageType::Brute, "", None);
        }
        return;
    }
    if world.get::<crate::curses::RustCorruption>(e).is_some() {
        crate::curses::set_rust_corruption(world, e, false);
    }
    if !heretic_rust
        || is_heretic(world, e)
        || crate::species::has_trait(world, e, crate::species::Trait::MoveFlying)
        || world.get::<crate::spells::effects::Jaunting>(e).is_some()
        || world.get::<crate::ventcrawl::Ventcrawling>(e).is_some()
        || crate::spells::can_block_magic(world, e, crate::spells::MAGIC_RESISTANCE)
    {
        return;
    }
    crate::curses::set_rust_corruption(world, e, true);
}

/// Mobs and mechs that moved this frame, checked against heretic rust. Cost: one turf lookup
/// per moved mob.
pub(super) fn rust_steps(
    moved: Query<
        (Entity, &TilePos),
        (
            Changed<TilePos>,
            Or<(With<Health>, With<crate::mecha::Mech>)>,
        ),
    >,
    mut commands: Commands,
) {
    for (e, &pos) in &moved {
        commands.queue(move |world: &mut World| {
            if world.get_entity(e).is_ok() {
                stepped(world, e, pos);
            }
        });
    }
}

/// `rust_final/recipe_snowflake_check`: on the bridge, when the station has one.
pub(super) fn bridge_check(world: &mut World, client: Entity, path: &str, loc: TilePos) -> bool {
    if path != RUST_FINAL {
        return true;
    }
    let allowed = {
        let Some(areas) = world.get_resource::<ss13_mapload::Areas>() else {
            return true;
        };
        let is_bridge = |area: Entity| {
            world
                .get::<ss13_mapload::DmPower>(area)
                .is_some_and(|p| is_under(&p.path, BRIDGE))
        };
        // `on_research`: a map without a bridge lets it happen anywhere.
        !areas.entities().iter().any(|&a| is_bridge(a)) || areas.area_at(loc).is_some_and(is_bridge)
    };
    if allowed {
        return true;
    }
    tell(
        world,
        client,
        Span::Warning,
        "ритуал провален, нужно быть в Bridge!",
    );
    false
}

/// `rust_final/on_finished_recipe`: the station rusts outward from `center`, the Rustbringer
/// is made.
pub fn rust_ascend(world: &mut World, mob: Entity, center: TilePos) {
    let t = now(world);
    world.entity_mut(mob).insert(Rustbringer {
        active: false,
        next_life: t + 2.0,
    });
    world.entity_mut(mob).remove::<RustHealing>();
    let levels = crate::events::controller::station_levels(world);
    let mut q = world.query_filtered::<(&TilePos, &DmTurfBuild), With<ss13_mapload::Turf>>();
    // `GLOB.station_turfs`: floors and walls of the station levels, without `NO_RUST`.
    let mut by_dist: std::collections::BTreeMap<i32, Vec<TilePos>> = Default::default();
    for (&pos, build) in q.iter(world) {
        if !levels.contains(&pos.z)
            || build.turf_flags & (1 << 5) != 0
            || !(is_under(&build.path, "/turf/open/floor")
                || is_under(&build.path, "/turf/closed/wall"))
        {
            continue;
        }
        let dist = (pos.x - center.x).abs().max((pos.y - center.y).abs());
        if dist > 0 {
            by_dist.entry(dist).or_default().push(pos);
        }
    }
    let mut queue = Vec::new();
    for (dist, mut turfs) in by_dist {
        // `transform_area`: shuffled, thirds after 5, 1.65 and 3.3 s.
        for i in (1..turfs.len()).rev() {
            let j = rand(world, i + 1);
            turfs.swap(i, j);
        }
        let start = t + 2.0 * f64::from(dist);
        let n = turfs.len();
        for (i, pos) in turfs.into_iter().enumerate() {
            let delay = if i < n / 3 {
                5.0
            } else if i < n * 2 / 3 {
                5.0 * 0.33
            } else {
                5.0 * 0.66
            };
            queue.push((start + delay, pos));
        }
    }
    let mut spread = world.get_resource_or_insert_with(RustSpread::default);
    spread.0.extend(queue);
    spread.0.sort_by(|a, b| b.0.total_cmp(&a.0));
}

/// The Oath's spread: the tiles whose time came rust (it goes on without its heretic, as tg's
/// timers do).
pub(super) fn rust_spread(world: &mut World) {
    let t = now(world);
    loop {
        let due = world
            .get_resource::<RustSpread>()
            .and_then(|s| s.0.last().copied())
            .filter(|(at, _)| *at <= t);
        let Some((_, pos)) = due else {
            break;
        };
        world.resource_mut::<RustSpread>().0.pop();
        rust_turf_act(world, pos, RUST_ORGANIC);
    }
}

/// The Rustbringer's immunities and healing, other heretics' rust healing.
pub(super) fn tick(world: &mut World, t: f64) {
    let mut q = world.query::<(Entity, &Rustbringer)>();
    let lords: Vec<(Entity, Rustbringer)> = q.iter(world).map(|(e, r)| (e, *r)).collect();
    for (mob, mut lord) in lords {
        // `on_move`: the immunities follow the rust underfoot.
        let touching = is_touching_rust(world, mob);
        if touching != lord.active {
            lord.active = touching;
            if touching {
                crate::status_effects::add_stun_immunity(world, mob, OATH_SOURCE);
            } else {
                crate::status_effects::remove_stun_immunity(world, mob, OATH_SOURCE);
            }
        }
        if t >= lord.next_life {
            lord.next_life = t + 2.0;
            if touching && world.get::<Stat>(mob) != Some(&Stat::Dead) {
                // `on_life`: `1 * DELTA_WORLD_TIME(SSmobs)`.
                for kind in [
                    DamageType::Brute,
                    DamageType::Burn,
                    DamageType::Tox,
                    DamageType::Oxy,
                ] {
                    hurt(world, mob, kind, -2.0);
                }
                crate::status_effects::adjust_stamina(world, mob, -8.0);
                add_blood(world, mob, 2.0);
            }
        }
        world.entity_mut(mob).insert(lord);
    }

    // `rust_healing(FALSE, 1.5, 5)` of heretics outside the Path of Rust.
    let mut q = world.query::<(Entity, &Heretic, Option<&RustHealing>)>();
    let healers: Vec<(Entity, Option<f64>)> = q
        .iter(world)
        .filter(|(_, h, _)| !h.has(RUST_START))
        .map(|(e, _, r)| (e, r.map(|r| r.next_life)))
        .collect();
    for (mob, next) in healers {
        let Some(next) = next else {
            world
                .entity_mut(mob)
                .insert(RustHealing { next_life: t + 2.0 });
            continue;
        };
        if t < next {
            continue;
        }
        world
            .entity_mut(mob)
            .insert(RustHealing { next_life: t + 2.0 });
        if world.get::<Stat>(mob) == Some(&Stat::Dead) || !is_touching_rust(world, mob) {
            continue;
        }
        // `delta_time = DELTA_WORLD_TIME(SSmobs) * 0.5`: 1.
        hurt(world, mob, DamageType::Brute, -1.5);
        hurt(world, mob, DamageType::Burn, -1.5);
        hurt(world, mob, DamageType::Tox, -1.5);
        hurt(world, mob, DamageType::Oxy, -0.75);
        crate::status_effects::adjust_stamina(world, mob, -5.0);
        if let Some(mut effects) = crate::status_effects::effects_mut(world, mob) {
            effects.adjust_all_immobility(-0.5);
        }
        add_blood(world, mob, 2.5);
        let normal = crate::species::def_of(world, mob).bodytemp_normal;
        if let Some(mut r) = world.get_mut::<crate::breath::Respiration>(mob) {
            r.bodytemperature += (normal - r.bodytemperature) / 5.0;
        }
    }
}

/// `adjust_blood_volume(amount, maximum = BLOOD_VOLUME_NORMAL)`.
fn add_blood(world: &mut World, mob: Entity, amount: f32) {
    if let Some(mut blood) = world.get_mut::<crate::medical::blood::Blood>(mob) {
        blood.adjust(amount, 0.0, crate::medical::blood::BLOOD_VOLUME_NORMAL);
    }
}
