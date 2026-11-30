//! Lavaland fauna (server), after tg `/mob/living/basic/mining` (`code/modules/mob/living/basic/
//! lavaland/`): the shared mining mob, the abilities its kinds fight with ([`abilities`]), their
//! AI leaves ([`ai`], the trees are `crate::mobs::ai::trees::lavaland`) and the cave population
//! of the mining level ([`spawn`]).
//!
//! - Every `/mob/living/basic/mining` (`mining.dm`): `ranged_armour` (a projectile under 30
//!   damage that is not brute does 30%: "seems resistant to"; a thrown item under 20
//!   `throwforce` bounces off with the kind's `throw_blocked_message`; the juvenile
//!   lobstrosity's 60% and 13), fights back (`ai_retaliate`), and an ash walker that hurts one
//!   loses the `ashwalker` faction of it (`on_attacked`).
//! - `crusher_loot`: the crusher's hits are tallied (`crusher_damage`, [`CrusherDamage`]); a
//!   kind with a trophy drops it on death by `prob(crusher damage / maxHealth × drop_mod)`.
//! - Goliaths dig tentacles under their target (`goliath_tentacles`), legions launch skulls
//!   that bite and turn downed humans into new legions (`skull_launcher`, `legion_brood`),
//!   watchers and basilisks shoot freezing blasts (`ranged_attacks`, their `on_hit` and the
//!   watchers' gaze and diamond magnet in [`watcher`]), brimdemons line up and
//!   fire a beam (`brimbeam`), lobstrosities rush (`basic_charge/lobster`), bileworms lob bile
//!   (`bileworm_spew`) and burrow ([`bileworm`]), hivelords throw their brood
//!   (`hivelord_spawn`), basilisks overheat ([`basilisk`]), goldgrubs run away and drop the ore
//!   they carry.
//! - Death drops: the legion's and the hivelord's regenerative cores (`death_drops`), the
//!   goldgrub's ore (`generate_loot` + `barf_contents`), the legion's corpse (`content_barfer`);
//!   a dead brimdemon bursts (`brim_burst`).
//! - Icemoon's polar bears, wolves, whelps and demonic watchers ([`icemoon`]).
//! - The jungle village's mooks: leaping workers, healers ([`mook`]).
//! - Minebots collecting ore and repairing NODE drones ([`minebot`]); raptor breeds and growth
//!   ([`raptor`]).
// shortcut: no butchering (`butcher_results`: goliath hide plates and the rest come with tg's
// butchering component), so a trophy that goes to the butcher results (the raptor's feather)
// lands on the corpse's tile; no `TRAIT_BYPASS_RANGED_ARMOR` (only a fishing bait has it). The
// kill tally (`mob_killed_tally`) is SSblackbox feedback, with the persistence.

pub mod abilities;
pub mod ai;
pub mod basilisk;
pub mod bileworm;
pub mod buttons;
pub mod icemoon;
pub mod minebot;
pub mod mook;
pub mod raptor;
pub mod spawn;
pub mod watcher;

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, Span};

use crate::combat::CombatRng;
use crate::health::{DEFAULT_MESSAGE_RANGE, DamageType, Health};

/// `/mob/living/basic/mining`.
pub const MINING_ROOT: &str = "/mob/living/basic/mining";
pub const GOLIATH: &str = "/mob/living/basic/mining/goliath";
pub const IMMORTAL_GOLIATH: &str = "/mob/living/basic/mining/goliath/ancient/immortal";
pub const LEGION: &str = "/mob/living/basic/mining/legion";
pub const LEGION_BROOD: &str = "/mob/living/basic/mining/legion_brood";
pub const BRIMDEMON: &str = "/mob/living/basic/mining/brimdemon";
pub const LOBSTROSITY: &str = "/mob/living/basic/mining/lobstrosity";
pub const BILEWORM: &str = "/mob/living/basic/mining/bileworm";
pub const GOLDGRUB: &str = "/mob/living/basic/mining/goldgrub";
pub const HIVELORD: &str = "/mob/living/basic/mining/hivelord";
pub const HIVELORD_BROOD: &str = "/mob/living/basic/hivelord_brood";
const LEGION_CORE: &str = "/obj/item/organ/monster_core/regenerative_core/legion";
const REGEN_CORE: &str = "/obj/item/organ/monster_core/regenerative_core";
/// `FACTION_ASHWALKER`.
const ASHWALKER: &str = "ashwalker";
/// `ranged_armour` of mining mobs: `minimum_projectile_force`, `below_projectile_multiplier`
/// (`MINING_MOB_PROJECTILE_VULNERABILITY` is `list(BRUTE)`).
const MIN_PROJECTILE_FORCE: f32 = 30.0;
const BELOW_PROJECTILE_MULTIPLIER: f32 = 0.3;
/// `minimum_thrown_force`.
const MIN_THROWN_FORCE: f32 = 20.0;
/// `/mob/living/basic/mining/lobstrosity/juvenile/add_ranged_armour`.
const JUVENILE_LOBSTROSITY: &str = "/mob/living/basic/mining/lobstrosity/juvenile";
/// `throw_blocked_message` of the kinds that set one (`"bounces off"` otherwise).
const THROW_BLOCKED: [(&str, &str); 6] = [
    (GOLIATH, "ничего не может сделать с прочной шкурой"),
    (HIVELORD, "пролетает между телами"),
    (LEGION, "безвредно отскакивает от"),
    (
        crate::mining::necropolis::TENDRIL,
        "ничего не может сделать с толстым панцирем",
    ),
    (
        "/mob/living/basic/mining/basilisk",
        "отскакивает от панциря",
    ),
    (BILEWORM, "впитывается губчатой шкурой"),
];
/// `crusher_loot` and `crusher_drop_chance` of the kinds with a trophy; the raptors add the
/// element themselves (`drop_mod = 100`).
const CRUSHER_LOOT: [(&str, &str, f32); 5] = [
    (
        "/mob/living/basic/mining/wolf",
        "/obj/item/crusher_trophy/wolf_ear",
        25.0,
    ),
    (
        "/mob/living/basic/mining/polarbear",
        "/obj/item/crusher_trophy/bear_paw",
        25.0,
    ),
    (
        "/mob/living/basic/mining/ice_demon",
        "/obj/item/crusher_trophy/ice_demon_cube",
        25.0,
    ),
    (
        "/mob/living/basic/mining/ice_whelp",
        "/obj/item/crusher_trophy/tail_spike",
        25.0,
    ),
    (
        "/mob/living/basic/raptor",
        "/obj/item/crusher_trophy/raptor_feather",
        100.0,
    ),
];
/// The goldgrub's `generate_loot` weights.
const GRUB_LOOT: [(&str, u32); 4] = [
    ("/obj/item/stack/ore/silver", 4),
    ("/obj/item/stack/ore/gold", 3),
    ("/obj/item/stack/ore/uranium", 3),
    ("/obj/item/stack/ore/diamond", 1),
];

/// A `/mob/living/basic/mining` mob and its `ranged_armour` (the brood skulls have none: 1 and
/// 0).
#[derive(Component, Clone, Copy, Debug)]
pub struct MiningMob {
    /// `below_projectile_multiplier`.
    pub below_multiplier: f32,
    /// `minimum_thrown_force`.
    pub min_thrown: f32,
    /// `throw_blocked_message`.
    pub throw_blocked: &'static str,
}

impl MiningMob {
    /// `add_ranged_armour` of the mob at `path`.
    pub fn of(path: &str) -> Self {
        if is_under(path, LEGION_BROOD) {
            return Self {
                below_multiplier: 1.0,
                min_thrown: 0.0,
                throw_blocked: "",
            };
        }
        let juvenile = is_under(path, JUVENILE_LOBSTROSITY);
        Self {
            below_multiplier: if juvenile {
                0.6
            } else {
                BELOW_PROJECTILE_MULTIPLIER
            },
            min_thrown: if juvenile { 13.0 } else { MIN_THROWN_FORCE },
            throw_blocked: THROW_BLOCKED
                .iter()
                .find(|e| is_under(path, e.0))
                .map_or("отскакивает от", |e| e.1),
        }
    }
}

/// `/datum/status_effect/crusher_damage`: the damage kinetic crusher hits did to the mob.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct CrusherDamage(pub f32);

/// The ore a goldgrub swallowed (`generate_loot`): it drops them when it dies.
#[derive(Component, Clone, Debug, Default)]
pub struct Swallowed(pub Vec<&'static str>);

pub(super) fn build(app: &mut App) {
    abilities::build(app);
    icemoon::build(app);
    mook::build(app);
    minebot::build(app);
    raptor::build(app);
    watcher::build(app);
    basilisk::build(app);
    bileworm::build(app);
    buttons::build(app);
    app.add_systems(
        PostStartup,
        spawn::populate.after(super::megafauna::placement::place),
    )
    .add_systems(
        Update,
        (
            spawn::respawn,
            spawn::emerged.run_if(any_with_component::<spawn::Emerging>),
        ),
    );
}

/// tg `/mob/living/basic/mining/Initialize` and the kinds' own: their components.
pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    let path = def.path.as_str();
    minebot::attach(world, mob, path);
    raptor::attach(world, mob, path);
    if !is_under(path, MINING_ROOT) && !is_under(path, HIVELORD_BROOD) {
        return;
    }
    if is_under(path, MINING_ROOT) {
        world.entity_mut(mob).insert(MiningMob::of(path));
    }
    if is_under(path, GOLDGRUB) && !is_under(path, &format!("{GOLDGRUB}/baby")) {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let n = rng.range(1, 3);
        let total: u32 = GRUB_LOOT.iter().map(|l| l.1).sum();
        let loot = (0..n)
            .map(|_| {
                let mut roll = rng.range(1, total);
                GRUB_LOOT
                    .iter()
                    .find(|l| {
                        if roll <= l.1 {
                            return true;
                        }
                        roll -= l.1;
                        false
                    })
                    .map_or(GRUB_LOOT[0].0, |l| l.0)
            })
            .collect();
        world.resource_mut::<CombatRng>().0 = rng.0;
        world.entity_mut(mob).insert(Swallowed(loot));
    }
    abilities::attach(world, mob, path);
    watcher::attach(world, mob, path);
    basilisk::attach(world, mob, path);
    bileworm::attach(world, mob, path);
    icemoon::attach(world, mob, path);
    mook::attach(world, mob, path);
}

/// What a dying lavaland mob leaves (before a `DEL_ON_DEATH` mob is gone): `death_drops`, the
/// goldgrub's ore, the brimdemon's burst.
pub(super) fn on_death(world: &mut World, mob: Entity, def: &MobDef, pos: TilePos) {
    let path = def.path.as_str();
    drop_crusher_loot(world, mob, path, pos);
    if is_under(path, LEGION) {
        crate::construction::spawn_obj(world, LEGION_CORE, pos);
    } else if is_under(path, HIVELORD) {
        crate::construction::spawn_obj(world, REGEN_CORE, pos);
    }
    if let Some(Swallowed(ores)) = world.entity_mut(mob).take::<Swallowed>() {
        for ore in ores {
            crate::construction::spawn_stack(world, ore, pos, 1);
        }
    }
    abilities::on_death(world, mob, path);
    watcher::on_death(world, mob, pos);
    bileworm::on_death(world, mob);
    icemoon::on_death(world, path, pos);
    crate::mining::necropolis::on_death(world, mob, pos);
    minebot::on_death(world, mob, path, pos);
}

/// `crusher_damage/damage_taken` and the mark's `detonate`: `amount` more crusher damage on a
/// living mob.
pub fn add_crusher_damage(world: &mut World, mob: Entity, amount: f32) {
    if amount <= 0.0 || world.get::<Health>(mob).is_none() {
        return;
    }
    if let Some(mut tally) = world.get_mut::<CrusherDamage>(mob) {
        tally.0 += amount;
    } else {
        world.entity_mut(mob).insert(CrusherDamage(amount));
    }
}

/// `/datum/element/crusher_loot/on_death`: the trophy by the crusher's share of the damage.
fn drop_crusher_loot(world: &mut World, mob: Entity, path: &str, pos: TilePos) {
    let Some(&(_, trophy, drop_mod)) = CRUSHER_LOOT.iter().find(|l| is_under(path, l.0)) else {
        return;
    };
    let Some(CrusherDamage(total)) = world.get::<CrusherDamage>(mob).copied() else {
        return;
    };
    let max = world.get::<Health>(mob).map_or(0.0, |h| h.max);
    if max > 0.0
        && world
            .resource_mut::<CombatRng>()
            .chance(total / max * drop_mod)
    {
        crate::construction::spawn_obj(world, trophy, pos);
    }
}

/// `ranged_armour` `pre_thrown_impact`: a thrown item too weak for the mob's hide bounces off
/// (no hit at all).
pub fn blocks_throw(world: &mut World, mob: Entity, item: Entity, throwforce: f32) -> bool {
    let Some(armour) = world.get::<MiningMob>(mob).copied() else {
        return false;
    };
    if throwforce >= armour.min_thrown {
        return false;
    }
    if let Some(&at) = world.get::<TilePos>(mob) {
        let (thing, name) = (
            crate::security::name_of(world, item),
            crate::security::name_of(world, mob),
        );
        crate::security::show(
            world,
            at,
            DEFAULT_MESSAGE_RANGE,
            ChatChannel::Combat,
            (
                Span::Danger,
                format!("{thing} {} {name}!", armour.throw_blocked),
            ),
            &[],
        );
    }
    true
}

/// tg `ranged_armour` `pre_bullet_impact` of a mining mob: the damage a projectile does to it.
pub fn ranged_armour(world: &mut World, target: Entity, damage: f32, damage_type: &str) -> f32 {
    let Some(armour) = world.get::<MiningMob>(target).copied() else {
        return damage;
    };
    let through = armoured(damage, damage_type, armour.below_multiplier);
    if through < damage
        && let Some(&at) = world.get::<TilePos>(target)
    {
        let name = crate::security::name_of(world, target);
        crate::security::show(
            world,
            at,
            DEFAULT_MESSAGE_RANGE,
            ChatChannel::Combat,
            (
                Span::Danger,
                format!("{name} кажется устойчивым к снаряду!"),
            ),
            &[],
        );
    }
    through
}

/// `pre_bullet_impact`'s multiplier: under 30 and not brute, `multiplier` of it gets through.
pub fn armoured(damage: f32, damage_type: &str, multiplier: f32) -> f32 {
    if damage >= MIN_PROJECTILE_FORCE || damage_type == "brute" {
        damage
    } else {
        damage * multiplier
    }
}

/// `/mob/living/basic/mining/on_attacked`: an ash walker mob hurt by an ash walker stops being
/// one.
pub fn on_attacked(world: &mut World, victim: Entity, attacker: Entity) {
    mook::on_attacked(world, victim, attacker);
    watcher::revenge(world, victim, attacker);
    abilities::beam_attacked(world, victim, attacker);
    abilities::hivelord_attacked(world, victim, attacker);
    bileworm::attacked(world, victim);
    if world.get::<MiningMob>(victim).is_none() {
        return;
    }
    let ashwalker = |world: &World, e: Entity| {
        world
            .get::<crate::mobs::Faction>(e)
            .is_some_and(|f| f.0.iter().any(|f| f == ASHWALKER))
    };
    if !ashwalker(world, victim) || !ashwalker(world, attacker) {
        return;
    }
    if let Some(mut faction) = world.get_mut::<crate::mobs::Faction>(victim) {
        faction.0.retain(|f| f != ASHWALKER);
    }
}

/// `emissive_appearance` overlays: every emissive overlay of the mob goes, then `states` of
/// `icon` glow over it (none: off).
pub(crate) fn set_emissive(world: &mut World, mob: Entity, icon: &str, states: &[&str]) {
    let ids: Vec<ss13_shared::IconStateId> = world
        .get_resource::<ss13_mapload::fidelity::IconIndex>()
        .map(|i| states.iter().filter_map(|s| i.get(icon, s)).collect())
        .unwrap_or_default();
    let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(mob) else {
        return;
    };
    let glows = |o: &ss13_shared::Overlay| o.plane == Some(ss13_shared::EMISSIVE_PLANE);
    let current: Vec<_> = look
        .overlays
        .iter()
        .filter(|o| glows(o))
        .map(|o| o.icon_state)
        .collect();
    if current == ids {
        return;
    }
    look.overlays.retain(|o| !glows(o));
    look.overlays
        .extend(ids.into_iter().map(|id| ss13_shared::Overlay {
            plane: Some(ss13_shared::EMISSIVE_PLANE),
            ..ss13_shared::Overlay::new(id)
        }));
}

/// An ability holds the mob still (tg `do_after` on itself with `PAUSE_DURING_DO_AFTER`): its
/// AI waits.
pub fn busy(world: &World, mob: Entity) -> bool {
    abilities::channeling(world, mob)
        || icemoon::channeling(world, mob)
        || mook::channeling(world, mob)
        || minebot::channeling(world, mob)
        || watcher::channeling(world, mob)
        || bileworm::channeling(world, mob)
}

/// Applies `amount` of `kind` to a living mob on `zone` (a carbon's) through
/// `crate::mobs::defense`.
pub(crate) fn hurt(
    world: &mut World,
    mob: Entity,
    kind: DamageType,
    amount: f32,
    zone: Option<crate::zone::BodyZone>,
) {
    super::defense::hurt(world, mob, kind, amount, zone);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranged_armour_softens_weak_non_brute_projectiles() {
        // A 10 burn watcher blast or laser: 30%.
        let m = MiningMob::of(GOLIATH).below_multiplier;
        assert!((armoured(10.0, "burn", m) - 3.0).abs() < 1e-6);
        // Kinetic accelerators and bullets are brute: all of it.
        assert_eq!(armoured(10.0, "brute", m), 10.0);
        // Strong enough to go through.
        assert_eq!(armoured(30.0, "burn", m), 30.0);
    }

    #[test]
    fn hides_block_weak_throws_by_kind() {
        let goliath = MiningMob::of(GOLIATH);
        assert_eq!(goliath.min_thrown, 20.0);
        assert!(goliath.throw_blocked.contains("шкурой"));
        let juvenile = MiningMob::of("/mob/living/basic/mining/lobstrosity/juvenile/lava");
        assert_eq!(
            (juvenile.below_multiplier, juvenile.min_thrown),
            (0.6, 13.0)
        );
        assert_eq!(
            MiningMob::of("/mob/living/basic/mining/watcher").throw_blocked,
            "отскакивает от"
        );
        assert_eq!(MiningMob::of(LEGION_BROOD).min_thrown, 0.0);
    }
}
