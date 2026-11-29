//! Basic mobs that shoot (server), after tg `/datum/component/ranged_attacks` (`RangedAttack` of
//! a basic mob: a casing's projectile at the target, `cooldown_time` between shots) and the
//! `basic_ranged_attack` leaf (`basic_attacking.dm`): in sight within `max_range`, and, with
//! `avoid_friendly_fire`, never through a friend in the way (the shooter steps aside instead).
//!
//! The ported shooters are the hivebots (`/obj/item/ammo_casing/hivebot`: 10 brute), the
//! glockroaches (10 brute, 1 s; mobroaches in bursts of 4, 2 s), the stick gunman (`/obj/item/ammo_casing/c9mm`, 5 s), and lavaland's watchers and basilisks
//! (`/obj/projectile/temp/watcher`: 10 burn, the wings' 5; 3 s).
//! Troopers (`crate::mobs::troopers`) fire their casings' projectiles (with pellets), in
//! `burst_shots` 0.2 s apart (`burst_intervals`), with their `projectile_sound`.
// shortcut: no casings left behind; hivebots, stickmen and watchers fire silently (tg's default
// `projectile_sound` is the pistol shot), add it when their sounds are checked.

use bevy::prelude::*;
use ss13_mapload::ProjectileData;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_shared::{Dir, TilePos};
use ss13_world::{MoveRequest, SpatialIndex};

use super::ai::behaviors::{DELAY_SUCCEED, FAIL, Perform, Strategy, can_see};
use super::ai::{AiCtx, Key};
use crate::health::{Health, Stat};

/// `/datum/component/ranged_attacks` of a mob.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct RangedAttacks {
    pub projectile: ProjectileData,
    /// `cooldown_time`, seconds.
    pub cooldown: f64,
    /// When it may shoot again.
    pub next: f64,
    /// `projectile_sound`, played at 100 with `vary`; empty: silent.
    pub sound: String,
    /// `burst_shots` (1: a single shot), fired `BURST_INTERVAL` apart.
    pub burst: u32,
    /// The casing's `pellets` (at least 1), `variance` and `randomspread`.
    pub pellets: u32,
    pub variance: f32,
    pub randomspread: bool,
    /// The burst's shots still to come: when, and at whom.
    pub queued: Vec<(f64, Entity)>,
}

/// `burst_intervals` default, seconds.
pub const BURST_INTERVAL: f64 = 0.2;

impl RangedAttacks {
    /// One silent projectile every `cooldown` seconds.
    pub fn new(projectile: ProjectileData, cooldown: f64) -> Self {
        Self {
            projectile,
            cooldown,
            next: 0.0,
            sound: String::new(),
            burst: 1,
            pellets: 1,
            variance: 0.0,
            randomspread: false,
            queued: Vec::new(),
        }
    }
}

/// `/obj/projectile/hivebotbullet` with the `/obj/projectile` defaults.
pub fn hivebot_bullet() -> ProjectileData {
    ProjectileData {
        path: "/obj/projectile/hivebotbullet".to_owned(),
        damage: 10.0,
        damage_type: "brute".to_owned(),
        armor_flag: "bullet".to_owned(),
        speed: 1.25,
        range: 50.0,
        pass_flags: crate::projectile::PASSTABLE,
        accurate_range: 100.0,
        accuracy_falloff: 7.0,
        ..default()
    }
}

/// `/obj/projectile/bullet/c9mm` with the `/obj/projectile/bullet` defaults (no embedding).
pub fn c9mm_bullet() -> ProjectileData {
    ProjectileData {
        path: "/obj/projectile/bullet/c9mm".to_owned(),
        damage: 30.0,
        damage_type: "brute".to_owned(),
        armor_flag: "bullet".to_owned(),
        speed: 1.25,
        range: 50.0,
        pass_flags: crate::projectile::PASSTABLE,
        accurate_range: 100.0,
        accuracy_falloff: 7.0,
        wound_falloff_tile: -5.0,
        // `SHARP_POINTY`.
        sharpness: 2,
        ..default()
    }
}

/// `/obj/projectile/temp/watcher` (and its wings) with the `/obj/projectile` defaults: burn,
/// checked against energy armour (their `on_hit`: `crate::mobs::lavaland::watcher`).
pub fn watcher_blast(path: &str, damage: f32) -> ProjectileData {
    ProjectileData {
        path: path.to_owned(),
        damage,
        damage_type: "burn".to_owned(),
        armor_flag: "energy".to_owned(),
        speed: 1.25,
        range: 50.0,
        pass_flags: crate::projectile::PASSTABLE,
        accurate_range: 100.0,
        accuracy_falloff: 7.0,
        ..default()
    }
}

/// The `ranged_attacks` of mob type `path`: hivebots with `ranged_attacker`, the stick gunman,
/// watchers and basilisks (`ranged_cooldown` 3 s, the component's default).
fn ranged_of(path: &str) -> Option<RangedAttacks> {
    let under = |root: &str| is_under(path, root);
    let watcher = |projectile: ProjectileData| Some(RangedAttacks::new(projectile, 3.0));
    if under("/mob/living/basic/mining/watcher/magmawing") {
        return watcher(watcher_blast(
            "/obj/projectile/temp/watcher/magma_wing",
            5.0,
        ));
    }
    if under("/mob/living/basic/mining/watcher/icewing") {
        return watcher(watcher_blast("/obj/projectile/temp/watcher/ice_wing", 5.0));
    }
    if under("/mob/living/basic/mining/watcher") || under("/mob/living/basic/mining/basilisk") {
        return watcher(watcher_blast("/obj/projectile/temp/watcher", 10.0));
    }
    if under("/mob/living/basic/mining/ice_demon") {
        // `/obj/projectile/temp/ice_demon`: 5 burn, `speed` 0.25.
        return watcher(ProjectileData {
            speed: 0.25,
            ..watcher_blast("/obj/projectile/temp/ice_demon", 5.0)
        });
    }
    if under("/mob/living/basic/cockroach/glockroach") {
        // `/obj/item/ammo_casing/glockroach` (`/obj/projectile/glockroachbullet`: 10 brute) every
        // `ranged_cooldown` (1 s), with the component's pistol shot; the mobroach fires 4-shot
        // bursts every 2 s.
        let mobroach = under("/mob/living/basic/cockroach/glockroach/mobroach");
        let bullet = ProjectileData {
            path: "/obj/projectile/glockroachbullet".to_owned(),
            ..hivebot_bullet()
        };
        return Some(RangedAttacks {
            sound: "sound/items/weapons/gun/pistol/shot.ogg".to_owned(),
            burst: if mobroach { 4 } else { 1 },
            ..RangedAttacks::new(bullet, if mobroach { 2.0 } else { 1.0 })
        });
    }
    if under("/mob/living/basic/stickman/ranged") {
        return Some(RangedAttacks::new(c9mm_bullet(), 5.0));
    }
    let cooldown = if under("/mob/living/basic/hivebot/rapid") {
        1.5
    } else if under("/mob/living/basic/hivebot/range")
        || under("/mob/living/basic/hivebot/strong")
        || under("/mob/living/basic/hivebot/mechanic")
    {
        3.0
    } else {
        return None;
    };
    Some(RangedAttacks::new(hivebot_bullet(), cooldown))
}

pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    if let Some(ranged) = ranged_of(&def.path) {
        world.entity_mut(mob).insert(ranged);
    }
}

/// `basic_ranged_attack` `perform` with the `Basic` targeting strategy.
pub fn attack(ctx: &mut AiCtx, key: Key, max_range: u32, avoid_friendly_fire: bool) -> Perform {
    let Some(target) = ctx
        .bb
        .entity(key)
        .filter(|&t| ctx.world.get_entity(t).is_ok())
    else {
        return FAIL;
    };
    let (Some(from), Some(&to)) = (ctx.pawn_pos(), ctx.world.get::<TilePos>(target)) else {
        return FAIL;
    };
    if !can_see(ctx.world, from, to, max_range) || !Strategy::Basic.valid(ctx, target, 0) {
        return FAIL;
    }
    if avoid_friendly_fire && friendly_in_path(ctx, from, to, target) {
        adjust_position(ctx, from, to);
        return FAIL;
    }
    let Some(ranged) = ctx.world.get::<RangedAttacks>(ctx.pawn).cloned() else {
        return FAIL;
    };
    if ctx.now < ranged.next {
        return FAIL;
    }
    if let Some(mut r) = ctx.world.get_mut::<RangedAttacks>(ctx.pawn) {
        r.next = ctx.now + ranged.cooldown;
    }
    for i in 1..ranged.burst {
        let at = ctx.now + f64::from(i) * BURST_INTERVAL;
        if let Some(mut r) = ctx.world.get_mut::<RangedAttacks>(ctx.pawn) {
            r.queued.push((at, target));
        }
    }
    shoot(ctx.world, ctx.pawn, &ranged, target, from, to);
    DELAY_SUCCEED
}

/// `ranged_attacks/fire_ranged_attack` of a player's mob (`COMSIG_MOB_ATTACK_RANGED`): at what
/// it clicked on `to`, once the cooldown is over, with the rest of its burst queued.
pub fn player_fire(world: &mut World, firer: Entity, target: Entity, to: TilePos) {
    let (Some(ranged), Some(&from)) = (
        world.get::<RangedAttacks>(firer).cloned(),
        world.get::<TilePos>(firer),
    ) else {
        return;
    };
    let now = world.resource::<Time>().elapsed_secs_f64();
    if now < ranged.next {
        return;
    }
    if let Some(mut r) = world.get_mut::<RangedAttacks>(firer) {
        r.next = now + ranged.cooldown;
        for i in 1..ranged.burst {
            r.queued.push((now + f64::from(i) * BURST_INTERVAL, target));
        }
    }
    shoot(world, firer, &ranged, target, from, to);
}

/// `async_fire_ranged_attack`: faces the target, plays the sound, fires every pellet.
fn shoot(
    world: &mut World,
    firer: Entity,
    ranged: &RangedAttacks,
    target: Entity,
    from: TilePos,
    to: TilePos,
) {
    if let Some(dir) = crate::pull::dir_between(from, to)
        && let Some(mut facing) = world.get_mut::<ss13_shared::Facing>(firer)
    {
        facing.set_if_neq(ss13_shared::Facing(dir));
    }
    if !ranged.sound.is_empty() {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(from, ranged.sound.clone(), 100.0, true),
        );
    }
    let spreads = if ranged.pellets > 1 {
        let casing = ss13_mapload::CasingData {
            pellets: ranged.pellets,
            variance: ranged.variance,
            randomspread: ranged.randomspread,
            ..default()
        };
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        crate::guns::pellet_spreads(&mut rng, &casing, 0.0)
    } else {
        vec![0.0]
    };
    for deviation in spreads {
        crate::projectile::fire(
            world,
            crate::projectile::Shot {
                data: &ranged.projectile,
                firer,
                from,
                target: Some(target),
                target_pos: to,
                zone: crate::zone::BodyZone::Chest,
                // `combat_mode = TRUE` shooters hit the prone too.
                hit_prone: true,
                pixel: [0, 0],
                deviation,
                fired_from: None,
            },
        );
    }
}

/// The burst's later shots (tg `addtimer(... i * burst_intervals)`), at the target's tile then;
/// a shooter that died or lost its target meanwhile holds fire.
pub fn fire_bursts(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut due = Vec::new();
    let mut q = world.query::<(Entity, &mut RangedAttacks)>();
    for (mob, mut ranged) in q.iter_mut(world) {
        if ranged.queued.iter().any(|&(at, _)| at <= now) {
            let (ready, wait): (Vec<_>, Vec<_>) =
                ranged.queued.drain(..).partition(|&(at, _)| at <= now);
            ranged.queued = wait;
            due.extend(ready.into_iter().map(|(_, t)| (mob, t)));
        }
    }
    for (mob, target) in due {
        if world.get::<Stat>(mob) != Some(&Stat::Conscious) {
            continue;
        }
        let (Some(&from), Some(&to)) = (world.get::<TilePos>(mob), world.get::<TilePos>(target))
        else {
            continue;
        };
        let Some(ranged) = world.get::<RangedAttacks>(mob).cloned() else {
            continue;
        };
        shoot(world, mob, &ranged, target, from, to);
    }
}

/// `calculate_trajectory`: the line's tiles, and both cardinal neighbours at each diagonal step,
/// without the ends.
pub fn trajectory(from: TilePos, to: TilePos) -> Vec<TilePos> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let steps = dx.abs().max(dy.abs());
    let mut line: Vec<TilePos> = (0..=steps)
        .map(|i| {
            let t = if steps == 0 {
                0.0
            } else {
                f64::from(i) / f64::from(steps)
            };
            TilePos::new(
                from.x + (f64::from(dx) * t).round() as i32,
                from.y + (f64::from(dy) * t).round() as i32,
                from.z,
            )
        })
        .collect();
    let mut extra = Vec::new();
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.x != b.x && a.y != b.y {
            extra.push(TilePos::new(b.x, a.y, a.z));
            extra.push(TilePos::new(a.x, b.y, a.z));
        }
    }
    line.extend(extra);
    line.retain(|&p| p != from && p != to);
    line
}

/// `check_friendly_in_path`: a living mob in the way the shooter would not shoot.
fn friendly_in_path(ctx: &AiCtx, from: TilePos, to: TilePos, target: Entity) -> bool {
    let world = &*ctx.world;
    let index = world.resource::<SpatialIndex>();
    trajectory(from, to).into_iter().any(|p| {
        index.on_tile(p).iter().any(|&e| {
            e != ctx.pawn
                && e != target
                && world.get::<Health>(e).is_some()
                && !Strategy::Basic.valid(ctx, e, 0)
        })
    })
}

/// `adjust_position`: a step to the free neighbour closest to the target, never farther away.
fn adjust_position(ctx: &mut AiCtx, from: TilePos, to: TilePos) {
    let far = from.chebyshev(to).unwrap_or(0);
    let index = ctx.world.resource::<SpatialIndex>();
    let best = Dir::DMI_ORDER
        .into_iter()
        .filter(|&d| super::ai::movement::can_step(index, ctx.pawn, from, d))
        .filter_map(|d| Some((from.step(d).chebyshev(to)?, d)))
        .filter(|&(dist, _)| dist <= far)
        .min_by_key(|&(dist, d)| (dist, d as u8));
    if let Some((_, dir)) = best {
        ctx.world.write_message(MoveRequest {
            entity: ctx.pawn,
            dir,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trajectory_covers_diagonal_corners() {
        let from = TilePos::new(0, 0, 0);
        let line = trajectory(from, TilePos::new(3, 0, 0));
        assert_eq!(line, vec![TilePos::new(1, 0, 0), TilePos::new(2, 0, 0)]);
        let diag = trajectory(from, TilePos::new(2, 2, 0));
        assert!(diag.contains(&TilePos::new(1, 1, 0)));
        assert!(diag.contains(&TilePos::new(1, 0, 0)));
        assert!(diag.contains(&TilePos::new(0, 1, 0)));
        assert!(!diag.contains(&from));
    }

    #[test]
    fn hivebots_shoot() {
        assert!(ranged_of("/mob/living/basic/hivebot").is_none());
        assert_eq!(
            ranged_of("/mob/living/basic/hivebot/rapid").map(|r| r.cooldown),
            Some(1.5)
        );
        assert_eq!(hivebot_bullet().damage, 10.0);
    }

    #[test]
    fn watchers_and_basilisks_shoot_freezing_blasts() {
        let watcher = ranged_of("/mob/living/basic/mining/watcher").unwrap();
        assert_eq!(watcher.projectile.damage, 10.0);
        assert_eq!(watcher.cooldown, 3.0);
        let demon = ranged_of("/mob/living/basic/mining/ice_demon").unwrap();
        assert_eq!(demon.projectile.damage, 5.0);
        assert_eq!(demon.projectile.speed, 0.25);
        let magma = ranged_of("/mob/living/basic/mining/watcher/magmawing").unwrap();
        assert_eq!(
            magma.projectile.path,
            "/obj/projectile/temp/watcher/magma_wing"
        );
        assert!(ranged_of("/mob/living/basic/mining/basilisk").is_some());
        assert!(ranged_of("/mob/living/basic/mining/goliath").is_none());
    }
}
