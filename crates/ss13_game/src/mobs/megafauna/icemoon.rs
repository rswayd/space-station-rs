//! The icemoon bosses, after tg `megafauna/wendigo.dm` and `megafauna/demonic_frost_miner.dm`
//! and their abilities (`code/datums/actions/mobs/`: `ground_slam.dm`, `teleport.dm`, `dash.dm`,
//! `projectileattack.dm`, `sequences/projectile.dm`).
//!
//! The wendigo (2500 health, 40 brute claws, 0.6 s a tile, 0.4 s below half health):
//!
//! - Every move (teleports too) ends in a stomp (`wendigo_slam`, range 1): a shockwave on its
//!   own tile, then the ring around it 0.1 s later; a mob it meets (not one in flight) takes
//!   20 brute and is thrown 8 tiles away (10 degrees off at random, a gentle throw).
//! - `OpenFire` sets both its melee and ranged cooldowns to 10 s and picks `rand(1, 3)`:
//!   the ground slam (range 5, a ring every 0.3 s, standing still), a teleport to a visible turf
//!   6 tiles from the target (below half health followed by a shotgun of 5 slow shockwaves
//!   10 degrees apart), or a teleport back where it was created and a scream-led shockwave
//!   pattern standing still: 8 alternating circles of 24 (`alternating_circle`), a 40-step spiral
//!   (two at once below half health, `spiral_shots/wendigo`) or, only below half health,
//!   12 turning waves of 6 (`wave`); 3 s after it ends, both cooldowns end.
//! - The scream (`wendigo_scream`, 0.5 s into the pattern): every living mob in view within 7
//!   tiles gets 12 s of dizziness; the wendigo bobs for 4 s.
//! - Shockwaves are death bolts that turn as they fly (`wave_speed` degrees a pixel).
//! - Dying (`true_spawn`, not `noportal`) it opens a one-way red portal where it was created
//!   (`wendigo arena exit`); its corpse stays.
//!
//! The demonic frost miner (1500 health, `rapid_melee` 4, 2 s a tile):
//!
//! - Its hits knock the victim 7 tiles away (gentle) and heal it 50 (`knockback`, `lifesteal`).
//! - `OpenFire` (not at the dead) through the shared ability cooldown: frost orbs (8 a second
//!   apart, homing, each bursting after 2 s into 6 ice blasts; hard: 16 half a second apart),
//!   a snowball machine gun (60 in 6 s, 45 degrees of spread; hard: a dash 4 tiles toward the
//!   target and a kinetic accelerator shot), an ice shotgun (5 alternating fans 0.8 s apart;
//!   hard: a full circle and a narrow fan). The easy one in `80 - 40 × enraged` percent.
//! - At a quarter of its health an ability start enrages it instead: healed full, it rises
//!   spinning for 6 s, lands in its second form (flying, faster easy projectiles) 0.8 s later
//!   healed full again; meanwhile it neither moves nor acts.
//! - Explosions heal it `30 × severity`. The light prisms of its arena glow blue, purple once
//!   it is enraged and grey when it dies; it leaves plasma remains, an ice energy crystal and
//!   one of a resurrection crystal, ice trail boots and a demonic jackhammer.
// tg's `scream_cooldown` is never started, so the shockwave pattern is always among the
// choices, as here.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmObj, DmTurf, DmTurfBuild, ProjectileData};
use ss13_shared::animation::{Animation, AnimationStep, EaseCurve, Easing, TransformAnimation};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Dir, MouseOpacity, Optics, TilePos};
use ss13_world::SpatialIndex;

use super::colossus::{self, Aim};
use super::{Kind, Megafauna, Step as MegaStep, TempVisual, Visual, roll, shake, show, sound};
use crate::health::{DamageType, Health, Stat};
use crate::mobs::defense::hurt;
use crate::projectile::{PASSTABLE, Projectile, Shot};
use crate::zone::BodyZone;

pub const WENDIGO: &str = "/mob/living/simple_animal/hostile/megafauna/wendigo";
/// `wendigo/noportal`: no exit portal on death.
pub const WENDIGO_NOPORTAL: &str = "/mob/living/simple_animal/hostile/megafauna/wendigo/noportal";
pub const FROST_MINER: &str = "/mob/living/simple_animal/hostile/megafauna/demonic_frost_miner";

pub const SHOCKWAVE: &str = "/obj/projectile/colossus/wendigo_shockwave";
pub const SHOCKWAVE_SPIRAL: &str = "/obj/projectile/colossus/wendigo_shockwave/spiral";
pub const SHOCKWAVE_WAVE: &str = "/obj/projectile/colossus/wendigo_shockwave/wave";
pub const SHOCKWAVE_WAVE_ALT: &str = "/obj/projectile/colossus/wendigo_shockwave/wave/alternate";
pub const FROST_ORB: &str = "/obj/projectile/colossus/frost_orb";
pub const SNOWBALL: &str = "/obj/projectile/colossus/snowball";
pub const ICE_BLAST: &str = "/obj/projectile/colossus/ice_blast";
pub const KINETIC_MINER: &str = "/obj/projectile/kinetic/miner";
pub const EXIT_PORTAL: &str = "/obj/effect/portal/permanent/one_way";
pub const PRISM: &str = "/obj/structure/frost_miner_prism";
/// `demonic_frost_miner` `loot` and its `death()` picks.
pub const REMAINS: &str = "/obj/effect/decal/remains/plasma";
pub const ICE_CRYSTAL: &str = "/obj/item/ice_energy_crystal";
pub const FROST_MINER_DROPS: [&str; 3] = [
    "/obj/item/resurrection_crystal",
    "/obj/item/clothing/shoes/winterboots/ice_boots/ice_trail",
    "/obj/item/pickaxe/drill/jackhammer/demonic",
];
const EXIT_PORTAL_ID: &str = "wendigo arena exit";

const BAMF: &str = "sound/effects/bamf.ogg";
const SCREAM: &str = "sound/effects/magic/demon_dies.ogg";
const INVOKE: &str = "sound/effects/magic/clockwork/invoke_general.ogg";
const PUNCH_MISS: &str = "sound/items/weapons/punchmiss.ogg";
const KINETIC_SOUND: &str = "sound/items/weapons/kinetic_accel.ogg";
const EXPLOSION: &str = "sound/effects/explosion/explosion3.ogg";
const METEOR_IMPACT: &str = "sound/effects/meteorimpact.ogg";
const EFFECTS_DMI: &str = "icons/effects/effects.dmi";

/// `COLOR_RED_LIGHT`, `COLOR_SOFT_RED`; `LIGHT_COLOR_BLUE`, `LIGHT_COLOR_PURPLE`, `COLOR_GRAY`.
const PORTAL_COLOR: [u8; 4] = [0xFF, 0x33, 0x33, 0xFF];
const PORTAL_LIGHT: [u8; 3] = [0xFA, 0x82, 0x82];
const PRISM_BLUE: [u8; 3] = [0x64, 0x96, 0xFA];
const PRISM_PURPLE: [u8; 3] = [0x95, 0x2C, 0xF4];
const PRISM_GREY: [u8; 3] = [0x80, 0x80, 0x80];

/// `update_cooldowns` of `wendigo/OpenFire`, and after a shockwave pattern.
const WENDIGO_COOLDOWN: f64 = 10.0;
const WENDIGO_PATTERN_COOLDOWN: f64 = 3.0;
/// `wendigo_slam` of a move: range, ring delay, throw range.
const STOMP_RANGE: i32 = 1;
const STOMP_DELAY: f64 = 0.1;
const SLAM_THROW: i32 = 8;
/// `ground_slam`: `range`, `delay`.
const SLAM_RANGE: i32 = 5;
const SLAM_DELAY: f64 = 0.3;
/// `wendigo_slam`'s damage.
const SLAM_DAMAGE: f32 = 20.0;
/// `teleport` `radius`.
const TELEPORT_RADIUS: i32 = 6;
/// `wendigo_scream`: its wind-up and the pause after; dizziness, range.
const SCREAM_WINDUP: f64 = 0.5;
const SCREAM_AFTER: f64 = 1.0;
const SCREAM_DIZZY: f32 = 12.0;
const SCREAM_RANGE: u32 = 7;
/// The shockwave patterns end with `SLEEP_CHECK_DEATH(3 SECONDS)`.
const PATTERN_TAIL: f64 = 3.0;
/// `shotgun_blast/wendigo`.
const WENDIGO_SHOTGUN: [f32; 5] = [-20.0, -10.0, 0.0, 10.0, 20.0];
const WENDIGO_SHOTGUN_SPEED: f32 = 0.25;

/// `projectile_attack` `homing_turn_speed`: degrees a tile.
const HOMING_TURN: f32 = 30.0;
/// `rapid_fire/shrapnel`: `break_time`, `shrapnel_angles`, `shrapnel_spread`.
const SHRAPNEL_AFTER: f64 = 2.0;
const SHRAPNEL_ANGLES: [f32; 6] = [0.0, 60.0, 120.0, 180.0, 240.0, 300.0];
const SHRAPNEL_SPREAD: u32 = 60;
/// `shotgun_blast/pattern` and `pattern/circular` `shot_angles`.
const ICE_SHOTGUN: [&[f32]; 2] = [
    &[-40.0, -20.0, 0.0, 20.0, 40.0],
    &[-30.0, -10.0, 10.0, 30.0],
];
const ICE_SHOTGUN_HARD: [&[f32]; 2] = [
    &[
        0.0, 30.0, 60.0, 90.0, 120.0, 150.0, 180.0, 210.0, 240.0, 270.0, 300.0, 330.0,
    ],
    &[-30.0, -15.0, 0.0, 15.0, 30.0],
];
/// `dash` `dash_range` and the steps' sleeps.
const DASH_RANGE: i32 = 4;
/// The frost miner's `check_enraged` timeline.
const ENRAGE_COOLDOWN: f64 = 8.0;
const ENRAGE_LAND: f64 = 6.0;
const ENRAGE_DONE: f64 = 6.8;
/// `knockback` distance, `lifesteal` heal.
const KNOCKBACK: i32 = 7;
const LIFESTEAL: f32 = 50.0;

/// The icemoon boss state of a [`Megafauna`].
#[derive(Debug, Default)]
pub struct State {
    /// Wendigo `starting`: its exit portal and its retreat.
    pub starting: Option<TilePos>,
    /// Wendigo: dying opens the portal (not `noportal`).
    pub portal: bool,
    /// Where it stood last tick: a change is a move (`Moved`).
    last_pos: Option<TilePos>,
    /// A `can_move = FALSE` ability (or the enrage) holds it until then.
    pub rooted_until: f64,
    /// Frost miner `enraged`, `enraging`.
    pub enraged: bool,
    pub enraging: bool,
}

/// What a shot is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Proj {
    Shockwave,
    Spiral,
    Wave,
    WaveAlt,
    FrostOrb,
    Snowball,
    IceBlast,
    Kinetic,
}

impl Proj {
    /// The tg type's vars.
    pub fn data(self) -> ProjectileData {
        let bolt = colossus::death_bolt();
        let path = |p: &str| p.to_owned();
        match self {
            Self::Shockwave => ProjectileData {
                path: path(SHOCKWAVE),
                ..bolt
            },
            Self::Spiral => ProjectileData {
                path: path(SHOCKWAVE_SPIRAL),
                damage: 15.0,
                ..bolt
            },
            Self::Wave => ProjectileData {
                path: path(SHOCKWAVE_WAVE),
                speed: 0.125,
                ..bolt
            },
            Self::WaveAlt => ProjectileData {
                path: path(SHOCKWAVE_WAVE_ALT),
                speed: 0.125,
                ..bolt
            },
            Self::FrostOrb => ProjectileData {
                path: path(FROST_ORB),
                damage: 20.0,
                damage_type: "burn".to_owned(),
                speed: 0.1,
                range: 500.0,
                ..bolt
            },
            Self::Snowball => ProjectileData {
                path: path(SNOWBALL),
                damage: 5.0,
                speed: 0.33,
                range: 150.0,
                ..bolt
            },
            Self::IceBlast => ProjectileData {
                path: path(ICE_BLAST),
                damage: 15.0,
                speed: 0.33,
                range: 150.0,
                ..bolt
            },
            // `/obj/projectile/kinetic/miner` over `/obj/projectile/kinetic`.
            Self::Kinetic => ProjectileData {
                path: path(KINETIC_MINER),
                damage: 18.0,
                damage_type: "brute".to_owned(),
                armor_flag: "bomb".to_owned(),
                speed: 1.25,
                range: 4.0,
                pass_flags: PASSTABLE,
                accurate_range: 100.0,
                accuracy_falloff: 7.0,
                ..default()
            },
        }
    }

    /// `wendigo_shockwave` `wave_speed`: degrees turned a pixel flown.
    fn wave_speed(self) -> Option<f32> {
        match self {
            Self::Shockwave | Self::Spiral => Some(0.5),
            Self::Wave => Some(0.3),
            Self::WaveAlt => Some(-0.3),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// One ring of `wendigo_slam` around `origin`; the next one follows `delay` later.
    Slam {
        origin: TilePos,
        ring: i32,
        range: i32,
        delay: f64,
    },
    /// `wendigo_scream` after its wind-up.
    Scream,
    /// Shots fired at once; `speed` multiplies theirs.
    Volley {
        proj: Proj,
        target: Entity,
        aims: Vec<Aim>,
        speed: f32,
    },
    /// `spiral_shots/wendigo/create_spiral_attack` after its scream: the angle to the target
    /// is taken now.
    Spiral {
        target: Entity,
        enraged: bool,
    },
    /// One homing frost orb at the target.
    FrostOrb {
        target: Entity,
        spread: f32,
        speed: f32,
    },
    /// `explode_into_shrapnel`.
    Shrapnel {
        orb: Entity,
        target: Entity,
    },
    /// `dash_to`: out from the step back toward where it started.
    Dash {
        target: Entity,
    },
    DashLand {
        to: TilePos,
        decoy: Option<Entity>,
        forward: TilePos,
    },
    /// `kinetic_accelerator/Activate`.
    Kinetic {
        target: Entity,
    },
    /// `check_enraged` after its rise, and its landing.
    EnrageLand,
    EnrageDone,
}

/// A shockwave that turns as it flies, or a homing orb.
#[derive(Component, Clone, Copy, Debug)]
pub enum Steer {
    /// `wendigo_shockwave/process_movement`: `original_angle + pixel_moves * wave_speed`.
    Wave {
        original: f32,
        deg_per_px: f32,
        px: f32,
    },
    /// `process_homing` every tile flown: at most `turn` degrees toward `target`.
    Homing { target: Entity, turn: f32, px: f32 },
}

impl Steer {
    /// The angle after flying `px` more pixels from `(x, y)` (tiles) at `angle`; `target` the
    /// homing target's tile.
    fn advance(&mut self, angle: f32, at: (f32, f32), target: Option<TilePos>, px: f32) -> f32 {
        match self {
            Self::Wave {
                original,
                deg_per_px,
                px: flown,
            } => {
                *flown += px;
                (*original + *flown * *deg_per_px).rem_euclid(360.0)
            }
            Self::Homing {
                turn, px: flown, ..
            } => {
                *flown += px;
                let mut angle = angle;
                while *flown >= TILE_PX {
                    *flown -= TILE_PX;
                    if let Some(t) = target {
                        let want = (t.x as f32 - at.0).atan2(t.y as f32 - at.1).to_degrees();
                        // `closer_angle_difference`.
                        let diff = (want - angle + 180.0).rem_euclid(360.0) - 180.0;
                        angle = (angle + diff.clamp(-*turn, *turn)).rem_euclid(360.0);
                    }
                }
                angle
            }
        }
    }
}

const TILE_PX: f32 = ss13_shared::TILE_SIZE as f32;

pub(super) fn is_icemoon(kind: Kind) -> bool {
    matches!(kind, Kind::Wendigo | Kind::FrostMiner)
}

fn state(world: &World, mob: Entity) -> Option<&State> {
    world.get::<Megafauna>(mob).map(|m| &m.icemoon)
}

fn pos_of(world: &World, e: Entity) -> Option<TilePos> {
    world.get::<TilePos>(e).copied()
}

/// `Initialize`: the wendigo remembers its turf; the frost miner lights its prisms blue.
pub(super) fn attach(world: &mut World, mob: Entity, path: &str) {
    let pos = pos_of(world, mob);
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.icemoon.starting = pos;
        m.icemoon.last_pos = pos;
        m.icemoon.portal = !is_under(path, WENDIGO_NOPORTAL);
    }
    if is_under(path, FROST_MINER) {
        light_prisms(world, PRISM_BLUE, 5.0);
    }
}

/// Rooted by an ability or rising in its enrage: its AI neither walks nor strikes.
pub fn rooted(world: &World, mob: Entity) -> bool {
    let now = crate::tools::now(world);
    state(world, mob).is_some_and(|s| now < s.rooted_until || s.enraging)
}

fn root(world: &mut World, mob: Entity, until: f64) {
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.icemoon.rooted_until = m.icemoon.rooted_until.max(until);
    }
    super::stop_moving(world, mob);
}

/// `update_cooldowns(SET_MELEE, SET_RANGED)`: twice as long on a rebuked boss.
fn update_cooldowns(world: &mut World, mob: Entity, secs: f64, now: f64) {
    let rebuked = world
        .get::<crate::curses::Rebuked>(mob)
        .is_some_and(|r| now < r.until);
    let secs = if rebuked { secs * 2.0 } else { secs };
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.melee_ready = now + secs;
        m.ranged_ready = now + secs;
    }
}

/// `StartCooldown` of a shared-cooldown ability run from `now` to `end`; melee stays free
/// (`melee_cooldown_time = 0`).
fn ability_cooldown(world: &mut World, mob: Entity, end: f64, cooldown: f64) {
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.busy_until = end;
        m.ability_ready = end + cooldown;
    }
}

fn queue(world: &mut World, mob: Entity, steps: Vec<(f64, Step)>) {
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        for (at, step) in steps {
            m.at(at, MegaStep::Icemoon(step));
        }
    }
}

fn health_frac(world: &World, mob: Entity) -> f32 {
    world
        .get::<Health>(mob)
        .map_or(1.0, |h| h.health() / h.max.max(1.0))
}

fn target_dead(world: &World, target: Entity) -> bool {
    world.get::<Stat>(target) == Some(&Stat::Dead)
}

// --- Wendigo -----------------------------------------------------------------------------------

/// `WENDIGO_ENRAGED`.
fn wendigo_enraged(world: &World, mob: Entity) -> bool {
    health_frac(world, mob) <= 0.5
}

/// `wendigo/OpenFire`.
pub(super) fn open_fire(world: &mut World, mob: Entity, target: Entity, now: f64) {
    match super::kind_of(world, mob) {
        Some(Kind::Wendigo) => wendigo_open_fire(world, mob, target, now),
        Some(Kind::FrostMiner) => miner_open_fire(world, mob, target, now),
        _ => {}
    }
}

fn wendigo_open_fire(world: &mut World, mob: Entity, target: Entity, now: f64) {
    update_cooldowns(world, mob, WENDIGO_COOLDOWN, now);
    let enraged = wendigo_enraged(world, mob);
    // `speed = 4` enraged, else `initial(speed)` (6), deciseconds a tile.
    let delay = if enraged {
        0.4
    } else {
        world
            .get::<crate::mobs::BasicMob>(mob)
            .map_or(0.6, |b| b.def.speed.max(0.0) / 10.0)
    };
    if let Some(mut mover) = world.get_mut::<ss13_world::Mover>(mob)
        && mover.delay != delay
    {
        mover.delay = delay;
    }
    if target_dead(world, target) {
        return;
    }
    let (attack, shockwave, wave_dir_neg) = roll(world, |rng| {
        (
            rng.range(1, 3),
            rng.range(1, if enraged { 3 } else { 2 }),
            rng.chance(50.0),
        )
    });
    match attack {
        1 => ground_slam(world, mob, now),
        2 => {
            teleport_near(world, mob, target);
            if enraged {
                let aims: Vec<Aim> = WENDIGO_SHOTGUN.iter().map(|&s| Aim::Target(s)).collect();
                if let Some(pos) = pos_of(world, mob) {
                    sound(world, pos, INVOKE, 200.0, 2.0);
                }
                volley(
                    world,
                    mob,
                    Proj::Shockwave,
                    target,
                    &aims,
                    WENDIGO_SHOTGUN_SPEED,
                );
            }
        }
        _ => {
            if let Some(home) = state(world, mob).and_then(|s| s.starting) {
                crate::teleport::do_teleport(
                    world,
                    mob,
                    home,
                    crate::teleport::Tele {
                        forced: true,
                        ..default()
                    },
                );
            }
            let start = SCREAM_WINDUP + SCREAM_AFTER;
            let mut steps = vec![(now + SCREAM_WINDUP, Step::Scream)];
            let length = match shockwave {
                1 => {
                    // `alternating_circle`: 24 a circle, every other one half a step turned.
                    let (speed, pause) = if enraged { (1.0, 0.4) } else { (0.66, 0.6) };
                    for times in 1..=8u32 {
                        let offset = (times % 2) as f32;
                        let aims = (1..=24)
                            .map(|shot| Aim::Angle(shot as f32 * 15.0 + offset * 15.0 * 0.5))
                            .collect();
                        steps.push((
                            now + start + f64::from(times - 1) * pause,
                            Step::Volley {
                                proj: Proj::Shockwave,
                                target,
                                aims,
                                speed,
                            },
                        ));
                    }
                    start + 8.0 * pause + PATTERN_TAIL
                }
                2 => {
                    // `spiral_shots/attack_sequence`: enraged, a second's pause and two at once,
                    // each with its own scream.
                    let lead = if enraged { 1.0 } else { 0.0 };
                    steps.clear();
                    let spirals = if enraged { 2 } else { 1 };
                    for _ in 0..spirals {
                        steps.push((now + lead + SCREAM_WINDUP, Step::Scream));
                        steps.push((now + lead + start, Step::Spiral { target, enraged }));
                    }
                    lead + start + 4.0 + PATTERN_TAIL
                }
                _ => {
                    // `wave`: 12 turning rings of 6, 0.6 s apart.
                    let dir: f32 = if wave_dir_neg { -1.0 } else { 1.0 };
                    let proj = if wave_dir_neg {
                        Proj::WaveAlt
                    } else {
                        Proj::Wave
                    };
                    for times in 1..=12u32 {
                        let aims = (1..=6)
                            .map(|shot| Aim::Angle(shot as f32 * 60.0 - times as f32 * 5.0 * dir))
                            .collect();
                        steps.push((
                            now + start + f64::from(times - 1) * 0.6,
                            Step::Volley {
                                proj,
                                target,
                                aims,
                                speed: 1.0,
                            },
                        ));
                    }
                    start + 12.0 * 0.6 + PATTERN_TAIL
                }
            };
            root(world, mob, now + length);
            if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
                m.busy_until = now + length;
            }
            queue(world, mob, steps);
            update_cooldowns(world, mob, length + WENDIGO_PATTERN_COOLDOWN, now);
        }
    }
}

/// `ground_slam/Activate`: rings out to 5 tiles, standing still.
fn ground_slam(world: &mut World, mob: Entity, now: f64) {
    let Some(origin) = pos_of(world, mob) else {
        return;
    };
    let length = f64::from(SLAM_RANGE + 1) * SLAM_DELAY;
    root(world, mob, now + length);
    slam_ring(world, mob, origin, 0, SLAM_RANGE, SLAM_DELAY, now);
}

/// `teleport/teleport_to`: a random open turf in view of the target, exactly 6 tiles off.
fn teleport_near(world: &mut World, mob: Entity, target: Entity) {
    let Some(center) = pos_of(world, target) else {
        return;
    };
    let ends: Vec<TilePos> = {
        let w: &World = world;
        let index = w.resource::<SpatialIndex>();
        let r = TELEPORT_RADIUS;
        let mut out = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs().max(dy.abs()) != r {
                    continue;
                }
                let p = TilePos::new(center.x + dx, center.y + dy, center.z);
                if index.in_bounds(p)
                    && !closed(w, p)
                    && crate::mobs::ai::behaviors::can_see(w, center, p, r as u32)
                {
                    out.push(p);
                }
            }
        }
        out
    };
    if ends.is_empty() {
        return;
    }
    let i = roll(world, |rng| rng.range(0, ends.len() as u32 - 1)) as usize;
    crate::teleport::do_teleport(
        world,
        mob,
        ends[i],
        crate::teleport::Tele {
            forced: true,
            ..default()
        },
    );
}

/// `isclosedturf`.
fn closed(world: &World, pos: TilePos) -> bool {
    crate::construction::turf_at(world, pos)
        .and_then(|t| world.get::<DmTurf>(t))
        .is_some_and(|t| t.closed)
}

/// One ring of `wendigo_slam`: the bang, smoke on the ring, its mobs thrown; then the next ring.
fn slam_ring(
    world: &mut World,
    mob: Entity,
    origin: TilePos,
    ring: i32,
    range: i32,
    delay: f64,
    now: f64,
) {
    sound(world, origin, BAMF, 600.0, 10.0);
    let name = crate::security::name_of(world, mob);
    let tiles: Vec<TilePos> = {
        let index = world.resource::<SpatialIndex>();
        let mut out = Vec::new();
        for dy in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs().max(dy.abs()) != ring {
                    continue;
                }
                let p = TilePos::new(origin.x + dx, origin.y + dy, origin.z);
                if index.in_bounds(p) {
                    out.push(p);
                }
            }
        }
        out
    };
    for tile in tiles {
        super::spawn_visual(world, tile, Visual::new(EFFECTS_DMI, "smoke", 0.5));
        for victim in super::living_on(world, tile) {
            if victim == mob || world.get::<crate::throw::Thrown>(victim).is_some() {
                continue;
            }
            crate::tools::tell_mob(
                world,
                victim,
                Span::UserDanger,
                format!("{name}'s ground slam shockwave sends you flying!"),
            );
            let offset = roll(world, |rng| rng.range(0, 20) as f32 - 10.0);
            let to = {
                let index = world.resource::<SpatialIndex>();
                super::drake::ranged_target_turf(
                    |p| index.in_bounds(p),
                    pos_of(world, mob).unwrap_or(origin),
                    tile,
                    SLAM_THROW,
                    offset,
                )
            };
            gentle_throw(world, victim, to, SLAM_THROW as u32, 2.0);
            hurt(world, victim, DamageType::Brute, SLAM_DAMAGE, None);
            shake_mob(world, victim, 2.0, 1.0);
        }
    }
    if ring < range {
        queue(
            world,
            mob,
            vec![(
                now + delay,
                Step::Slam {
                    origin,
                    ring: ring + 1,
                    range,
                    delay,
                },
            )],
        );
    }
}

/// `throw_at(..., gentle = TRUE)`: the landing hurts nobody.
fn gentle_throw(world: &mut World, mob: Entity, to: TilePos, range: u32, speed: f32) {
    // On before it flies: a throw that ends in its first steps lands gently too.
    world.entity_mut(mob).insert(crate::throw::GentleThrow);
    if !crate::throw::throw_at(world, mob, to, range, speed) {
        world.entity_mut(mob).remove::<crate::throw::GentleThrow>();
    }
}

/// `shake_camera(mob, duration, strength)`.
fn shake_mob(world: &mut World, mob: Entity, duration_ds: f32, strength: f32) {
    use bevy::ecs::message::Messages;
    use ss13_net::camera::server::SendCameraEffect;
    if !world.contains_resource::<Messages<SendCameraEffect>>() {
        return;
    }
    if let Some(client) = world.get::<crate::server::PlayerMob>(mob).map(|p| p.client) {
        world.write_message(SendCameraEffect {
            client,
            effect: ss13_shared::protocol::CameraEffect::Shake {
                duration_ds,
                strength,
            },
        });
    }
}

/// `wendigo_scream`'s cry: dizziness for those in view, a bobbing body.
fn scream(world: &mut World, mob: Entity) {
    let Some(pos) = pos_of(world, mob) else {
        return;
    };
    sound(world, pos, SCREAM, 600.0, 10.0);
    let shift = roll(world, |rng| rng.range(5, 15)) as f32;
    crate::animation::play(
        world,
        mob,
        Animation::Transform(TransformAnimation {
            steps: vec![
                AnimationStep {
                    offset: [0.0, shift],
                    ..AnimationStep::rest(1.0)
                },
                AnimationStep::rest(1.0),
            ],
            loops: 20,
        }),
    );
    let name = crate::security::name_of(world, mob);
    let hearers: Vec<Entity> = {
        let w: &World = world;
        w.resource::<SpatialIndex>()
            .in_radius(pos, SCREAM_RANGE)
            .filter(|&e| e != mob && w.get::<Health>(e).is_some() && w.get::<Stat>(e).is_some())
            .filter(|&e| {
                w.get::<TilePos>(e)
                    .is_some_and(|&p| crate::mobs::ai::behaviors::can_see(w, pos, p, SCREAM_RANGE))
            })
            .collect()
    };
    for victim in hearers {
        crate::status_effects::set_timed(
            world,
            victim,
            crate::status_effects::Timed::Dizziness,
            SCREAM_DIZZY,
            true,
        );
        crate::tools::tell_mob(
            world,
            victim,
            Span::Danger,
            format!("{name} screams loudly!"),
        );
    }
}

/// The spiral's 40 steps a decisecond apart from `at`: 5 shots a step turning 5 degrees each;
/// enraged 2 a step, turning faster each step.
pub fn spiral_angles(base: f32, dir: f32, enraged: bool) -> Vec<Vec<f32>> {
    let e = if enraged { 1.0 } else { 0.0 };
    (1..=40)
        .map(|shot| {
            let shot = shot as f32;
            let per = 5 - if enraged { 3 } else { 0 };
            let change = (5.0 + e * shot / 6.0) * dir;
            (1..=per)
                .map(|count| base + shot * change + count as f32 * 360.0 / per as f32)
                .collect()
        })
        .collect()
}

/// `wendigo/death`: the exit portal where it was created.
fn wendigo_death(world: &mut World, mob: Entity) {
    let Some(s) = state(world, mob) else {
        return;
    };
    let (Some(at), true) = (s.starting, s.portal) else {
        return;
    };
    let Some(portal) = crate::construction::spawn_obj(world, EXIT_PORTAL, at) else {
        return;
    };
    match world.get_mut::<ss13_mapload::DmTrigger>(portal) {
        Some(mut t) => t.id = EXIT_PORTAL_ID.to_owned(),
        None => {
            world.entity_mut(portal).insert(ss13_mapload::DmTrigger {
                path: EXIT_PORTAL.to_owned(),
                id: EXIT_PORTAL_ID.to_owned(),
                ..default()
            });
        }
    }
    if let Some(mut look) = world.get_mut::<Appearance>(portal) {
        look.color = Some(PORTAL_COLOR);
    }
    set_light(world, portal, PORTAL_LIGHT, 20.0);
}

// --- Demonic frost miner -----------------------------------------------------------------------

/// `demonic_frost_miner/OpenFire` -> `Trigger` -> `start_attack`.
fn miner_open_fire(world: &mut World, mob: Entity, target: Entity, now: f64) {
    if target_dead(world, target) {
        return;
    }
    let Some(m) = world.get::<Megafauna>(mob) else {
        return;
    };
    let (enraged, enraging) = (m.icemoon.enraged, m.icemoon.enraging);
    if !m.ability_available(now) || enraging {
        return;
    }
    // `FROST_MINER_SHOULD_ENRAGE`: the ability is blocked, the enrage starts.
    if health_frac(world, mob) <= 0.25 && !enraged {
        enrage(world, mob, now);
        return;
    }
    let (easy, attack) = roll(world, |rng| {
        (
            rng.chance(80.0 - if enraged { 40.0 } else { 0.0 }),
            rng.range(1, 3),
        )
    });
    // `projectile_speed_multiplier = 1 + enraged` of the easy ones.
    let fast = if enraged { 2.0 } else { 1.0 };
    let mut steps = Vec::new();
    let (length, cooldown) = match (attack, easy) {
        (1, _) => {
            // `rapid_fire/shrapnel` (`strong`: 16 half a second apart).
            let (count, delay, speed) = if easy { (8, 1.0, fast) } else { (16, 0.5, 1.0) };
            for i in 0..count {
                let spread = roll(world, |rng| rng.range(0, 360) as f32 - 180.0);
                steps.push((
                    now + f64::from(i) * delay,
                    Step::FrostOrb {
                        target,
                        spread,
                        speed,
                    },
                ));
            }
            (f64::from(count) * delay, 6.0)
        }
        (2, true) => {
            // `rapid_fire`: 60 snowballs, 0.1 s apart, 45 degrees of spread.
            for i in 0..60u32 {
                let spread = roll(world, |rng| rng.range(0, 90) as f32 - 45.0);
                steps.push((
                    now + f64::from(i) * 0.1,
                    Step::Volley {
                        proj: Proj::Snowball,
                        target,
                        aims: vec![Aim::Target(spread)],
                        speed: fast,
                    },
                ));
            }
            (6.0, 1.5)
        }
        (2, false) => {
            // `direct_and_aoe`: the dash now, the kinetic shot 0.1 s on. Its own 12 s cooldown
            // is overwritten by its parts': the shot's 1.5 s at 0.1 s, the dash's 1.5 s once it
            // lands at 0.3 s (`StartCooldownOthers`).
            steps.push((now, Step::Dash { target }));
            steps.push((now + 0.1, Step::Kinetic { target }));
            (0.3, 1.5)
        }
        (_, easy) => {
            // `shotgun_blast/pattern`: 5 fans 0.8 s apart, `shot_angles[i % 2 + 1]`.
            let (patterns, speed) = if easy {
                (ICE_SHOTGUN, fast)
            } else {
                (ICE_SHOTGUN_HARD, 1.0)
            };
            for i in 1..=5u32 {
                let pattern = patterns[(i % 2) as usize];
                steps.push((
                    now + f64::from(i - 1) * 0.8,
                    Step::Volley {
                        proj: Proj::IceBlast,
                        target,
                        aims: pattern.iter().map(|&a| Aim::Target(a)).collect(),
                        speed,
                    },
                ));
            }
            (4.0, 2.0)
        }
    };
    ability_cooldown(world, mob, now + length, cooldown);
    queue(world, mob, steps);
}

/// `check_enraged`: healed, it rises for 6 s and lands enraged 0.8 s later.
fn enrage(world: &mut World, mob: Entity, now: f64) {
    update_cooldowns(world, mob, ENRAGE_COOLDOWN, now);
    ability_cooldown(world, mob, now, ENRAGE_COOLDOWN);
    heal_full(world, mob);
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.icemoon.enraged = true;
        m.icemoon.enraging = true;
    }
    super::stop_moving(world, mob);
    crate::animation::play(
        world,
        mob,
        Animation::Transform(TransformAnimation {
            steps: vec![
                AnimationStep {
                    offset: [0.0, 96.0],
                    easing: Easing::of(EaseCurve::Elastic),
                    ..AnimationStep::rest(100.0)
                },
                // Held until it comes down (`StopTransforms` then).
                AnimationStep {
                    offset: [0.0, 96.0],
                    ..AnimationStep::rest(600.0)
                },
            ],
            loops: 1,
        }),
    );
    crate::speech::spin(world, mob, 100, 10);
    queue(
        world,
        mob,
        vec![
            (now + ENRAGE_LAND, Step::EnrageLand),
            (now + ENRAGE_DONE, Step::EnrageDone),
        ],
    );
}

fn heal_full(world: &mut World, mob: Entity) {
    if let Some(mut health) = world.get_mut::<Health>(mob) {
        let max = health.max;
        health.adjust(DamageType::Brute, -max);
    }
}

/// `knockback` (7 tiles, gentle) and `lifesteal` (50) of the frost miner's landed hit.
pub(super) fn after_melee(world: &mut World, mob: Entity, target: Entity) {
    if super::kind_of(world, mob) != Some(Kind::FrostMiner) {
        return;
    }
    if !target_dead(world, target)
        && let Some(mut health) = world.get_mut::<Health>(mob)
    {
        health.adjust(DamageType::Brute, -LIFESTEAL);
    }
    let (Some(from), Some(at)) = (pos_of(world, mob), pos_of(world, target)) else {
        return;
    };
    if world
        .get::<crate::obj_damage::Anchored>(target)
        .is_some_and(|a| a.0)
    {
        return;
    }
    let Some(dir) = crate::pull::dir_between(from, at) else {
        return;
    };
    let (dx, dy) = dir.offset();
    let to = TilePos::new(at.x + dx * KNOCKBACK, at.y + dy * KNOCKBACK, at.z);
    gentle_throw(world, target, to, KNOCKBACK as u32, 1.0);
}

/// `demonic_frost_miner/ex_act`: the blast heals it.
pub(super) fn absorb_explosion(world: &mut World, mob: Entity, severity: f32) {
    if let Some(mut health) = world.get_mut::<Health>(mob) {
        health.adjust(DamageType::Brute, -30.0 * severity);
    }
    if let Some(pos) = pos_of(world, mob) {
        let name = crate::security::name_of(world, mob);
        show(
            world,
            pos,
            Span::Danger,
            format!("{name} absorbs the explosion!"),
        );
    }
}

/// `dash_to`: an open turf 4 tiles off, no farther from the target, with a clear line; the
/// nearest to the target among them.
fn dash(world: &mut World, mob: Entity, target: Entity, now: f64) {
    let Some(own) = pos_of(world, mob) else {
        return;
    };
    let target_at = pos_of(world, target);
    let self_dist = target_at.and_then(|t| t.chebyshev(own)).unwrap_or(0);
    let mut options: Vec<(TilePos, u32)> = {
        let w: &World = world;
        let index = w.resource::<SpatialIndex>();
        let r = DASH_RANGE;
        let mut out = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                let p = TilePos::new(own.x + dx, own.y + dy, own.z);
                if !index.in_bounds(p) || closed(w, p) || dx.abs().max(dy.abs()) < r {
                    continue;
                }
                let d = target_at.and_then(|t| t.chebyshev(p)).unwrap_or(0);
                if d > self_dist || lava_or_chasm(w, p) {
                    continue;
                }
                let clear = super::drake::get_line(own, p)
                    .into_iter()
                    .all(|t| !blocked(w, t));
                if clear {
                    out.push((p, d));
                }
            }
        }
        out
    };
    if target_at.is_some() {
        let closest = options
            .iter()
            .map(|&(_, d)| d)
            .filter(|&d| d < DASH_RANGE as u32)
            .min()
            .unwrap_or(DASH_RANGE as u32);
        options.retain(|&(_, d)| d == closest);
    }
    if options.is_empty() {
        return;
    }
    let (i, r1, r2) = roll(world, |rng| {
        (
            rng.range(0, options.len() as u32 - 1),
            rng.unit(),
            rng.unit(),
        )
    });
    let to = options[i as usize].0;
    let back = step(to, cardinal_dir(to, own, r1));
    let forward = step(own, cardinal_dir(own, to, r2));
    super::spawn_visual(world, back, Visual::new(EFFECTS_DMI, "smoke", 0.5));
    super::spawn_visual(world, forward, Visual::new(EFFECTS_DMI, "smoke", 0.5));
    let decoy = spawn_decoy(world, mob, own, now);
    world.entity_mut(mob).insert(back);
    sound(world, own, PUNCH_MISS, 40.0, -1.0);
    // `alpha = 0`, back to 255 over 0.5 s.
    crate::animation::play(
        world,
        mob,
        Animation::Transform(TransformAnimation {
            steps: vec![
                AnimationStep {
                    alpha: Some(0),
                    ..AnimationStep::rest(0.0)
                },
                AnimationStep {
                    alpha: Some(255),
                    ..AnimationStep::rest(5.0)
                },
            ],
            loops: 1,
        }),
    );
    queue(
        world,
        mob,
        vec![(now + 0.2, Step::DashLand { to, decoy, forward })],
    );
}

/// `get_step(from, dir)`.
fn step(from: TilePos, dir: Option<Dir>) -> TilePos {
    let (dx, dy) = dir.map_or((0, 0), Dir::offset);
    TilePos::new(from.x + dx, from.y + dy, from.z)
}

/// `get_cardinal_dir`: weighed at random by the distances.
fn cardinal_dir(from: TilePos, to: TilePos, roll01: f32) -> Option<Dir> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if dx == 0 && dy == 0 {
        return None;
    }
    let (ax, ay) = (dx.abs() as f32, dy.abs() as f32);
    if roll01 * (ax + ay) < ay {
        Some(if dy > 0 { Dir::North } else { Dir::South })
    } else {
        Some(if dx > 0 { Dir::East } else { Dir::West })
    }
}

/// `is_blocked_turf(exclude_mobs = TRUE)`.
fn blocked(world: &World, pos: TilePos) -> bool {
    let index = world.resource::<SpatialIndex>();
    !index.in_bounds(pos)
        || index
            .dense_on_tile(pos)
            .iter()
            .any(|&e| world.get::<Health>(e).is_none())
}

/// `islava(turf) || ischasm(turf)`.
fn lava_or_chasm(world: &World, pos: TilePos) -> bool {
    crate::construction::turf_at(world, pos)
        .and_then(|t| world.get::<DmTurfBuild>(t))
        .is_some_and(|t| {
            is_under(&t.path, "/turf/open/lava") || is_under(&t.path, "/turf/open/chasm")
        })
}

/// `temp_visual/decoy/fading/halfsecond`: the miner's look where it stood, fading out.
fn spawn_decoy(world: &mut World, mob: Entity, pos: TilePos, now: f64) -> Option<Entity> {
    let mut look = world.get::<Appearance>(mob)?.clone();
    look.mouse_opacity = MouseOpacity::Transparent;
    let decoy = world
        .spawn((
            Name::new("decoy"),
            pos,
            look,
            ss13_net::server::Networked,
            TempVisual { until: now + 0.5 },
        ))
        .id();
    crate::animation::play(
        world,
        decoy,
        Animation::Transform(TransformAnimation {
            steps: vec![AnimationStep {
                alpha: Some(0),
                ..AnimationStep::rest(5.0)
            }],
            loops: 1,
        }),
    );
    Some(decoy)
}

/// The frost miner's prisms (`GLOB.frost_miner_prisms`): colour and light.
// Cost: one pass over the map's objects, at a frost miner's spawn, enrage and death only.
fn light_prisms(world: &mut World, color: [u8; 3], range: f32) {
    let prisms: Vec<Entity> = world
        .query::<(Entity, &DmObj)>()
        .iter(world)
        .filter(|(_, o)| is_under(&o.path, PRISM))
        .map(|(e, _)| e)
        .collect();
    for prism in prisms {
        if let Some(mut look) = world.get_mut::<Appearance>(prism) {
            look.color = Some([color[0], color[1], color[2], 0xFF]);
        }
        set_light(world, prism, color, range);
    }
}

/// `set_light(range)` in `color` (power 1).
fn set_light(world: &mut World, e: Entity, color: [u8; 3], range: f32) {
    let light = ss13_shared::LightSource {
        range,
        power: 1.0,
        color,
        height: 1.0,
        angle: 360,
        dir: Dir::South,
        offset: [0, 0],
    };
    match world.get_mut::<Optics>(e) {
        Some(mut optics) => optics.light = Some(light),
        None => {
            world.entity_mut(e).insert(Optics {
                light: Some(light),
                ..default()
            });
        }
    }
}

/// `demonic_frost_miner/death`: the prisms dim; one of its three prizes and its loot.
fn miner_death(world: &mut World, pos: TilePos) {
    light_prisms(world, PRISM_GREY, 1.0);
    let pick = roll(world, |rng| rng.range(0, 2)) as usize;
    // Every prize is in `MEGAFAUNA_RUNTIME_TYPES`.
    let prize = FROST_MINER_DROPS[pick];
    crate::construction::spawn_obj(world, prize, pos);
    crate::construction::spawn_obj(world, REMAINS, pos);
    crate::construction::spawn_obj(world, ICE_CRYSTAL, pos);
}

// --- Shared ------------------------------------------------------------------------------------

/// The boss's death: the wendigo's portal, the frost miner's drops.
pub(super) fn on_death(world: &mut World, mob: Entity, pos: TilePos) {
    match super::kind_of(world, mob) {
        Some(Kind::Wendigo) => wendigo_death(world, mob),
        Some(Kind::FrostMiner) => miner_death(world, pos),
        _ => {}
    }
}

/// `shoot_projectile` from `from`: `Aim::Angle` is `set_angle`.
fn shoot(
    world: &mut World,
    mob: Entity,
    from: TilePos,
    target: Entity,
    proj: Proj,
    aim: Aim,
    speed: f32,
) -> Option<Entity> {
    let (target, target_pos, deviation) = match aim {
        Aim::Target(spread) => (Some(target), pos_of(world, target)?, spread),
        Aim::Angle(angle) => (None, from, angle),
        Aim::Tile(to) => (None, to, 0.0),
    };
    let mut data = proj.data();
    data.speed *= speed;
    let angle =
        (crate::projectile::aim_angle(from, target_pos, [0, 0]) + deviation).rem_euclid(360.0);
    let shot = Shot {
        data: &data,
        firer: mob,
        from,
        target,
        target_pos,
        zone: BodyZone::Chest,
        // `colossus/can_hit_target`: every living thing it meets is a direct target.
        hit_prone: true,
        pixel: [0, 0],
        deviation,
        fired_from: None,
    };
    // `rapid_fire/shrapnel` `has_homing`: the frost orbs.
    if proj == Proj::FrostOrb
        && let Some(t) = target
    {
        return crate::projectile::fire_with(
            world,
            shot,
            Steer::Homing {
                target: t,
                turn: HOMING_TURN,
                px: 0.0,
            },
        );
    }
    match proj.wave_speed() {
        Some(deg_per_px) => crate::projectile::fire_with(
            world,
            shot,
            Steer::Wave {
                original: angle,
                deg_per_px,
                px: 0.0,
            },
        ),
        None => crate::projectile::fire(world, shot),
    }
}

fn volley(world: &mut World, mob: Entity, proj: Proj, target: Entity, aims: &[Aim], speed: f32) {
    let Some(from) = pos_of(world, mob) else {
        return;
    };
    for &aim in aims {
        shoot(world, mob, from, target, proj, aim, speed);
    }
}

pub(super) fn run(world: &mut World, mob: Entity, at: f64, step: Step) {
    match step {
        Step::Slam {
            origin,
            ring,
            range,
            delay,
        } => slam_ring(world, mob, origin, ring, range, delay, at),
        Step::Scream => scream(world, mob),
        Step::Volley {
            proj,
            target,
            aims,
            speed,
        } => volley(world, mob, proj, target, &aims, speed),
        Step::Spiral { target, enraged } => {
            let (Some(from), Some(to)) = (pos_of(world, mob), pos_of(world, target)) else {
                return;
            };
            let base = crate::projectile::angle_between(from, to);
            let dir = if roll(world, |rng| rng.chance(50.0)) {
                -1.0
            } else {
                1.0
            };
            let steps = spiral_angles(base, dir, enraged)
                .into_iter()
                .enumerate()
                .map(|(i, angles)| {
                    (
                        at + i as f64 * 0.1,
                        Step::Volley {
                            proj: Proj::Spiral,
                            target,
                            aims: angles.into_iter().map(Aim::Angle).collect(),
                            speed: 1.0,
                        },
                    )
                })
                .collect();
            queue(world, mob, steps);
        }
        Step::FrostOrb {
            target,
            spread,
            speed,
        } => {
            let Some(from) = pos_of(world, mob) else {
                return;
            };
            if let Some(orb) = shoot(
                world,
                mob,
                from,
                target,
                Proj::FrostOrb,
                Aim::Target(spread),
                speed,
            ) {
                queue(
                    world,
                    mob,
                    vec![(at + SHRAPNEL_AFTER, Step::Shrapnel { orb, target })],
                );
            }
        }
        Step::Shrapnel { orb, target } => {
            let Some(from) = world
                .get::<Projectile>(orb)
                .and_then(|_| world.get::<TilePos>(orb).copied())
            else {
                return;
            };
            let spreads: Vec<f32> = roll(world, |rng| {
                SHRAPNEL_ANGLES
                    .iter()
                    .map(|&a| a + rng.range(0, SHRAPNEL_SPREAD * 2) as f32 - SHRAPNEL_SPREAD as f32)
                    .collect()
            });
            for angle in spreads {
                shoot(
                    world,
                    mob,
                    from,
                    target,
                    Proj::IceBlast,
                    Aim::Angle(angle),
                    1.0,
                );
            }
            world.despawn(orb);
        }
        Step::Dash { target } => dash(world, mob, target, at),
        Step::DashLand { to, decoy, forward } => {
            if let Some(decoy) = decoy
                && let Ok(mut e) = world.get_entity_mut(decoy)
            {
                e.insert(forward);
            }
            world.entity_mut(mob).insert(to);
            sound(world, to, PUNCH_MISS, 40.0, -1.0);
        }
        Step::Kinetic { target } => {
            let Some(from) = pos_of(world, mob) else {
                return;
            };
            shoot(
                world,
                mob,
                from,
                target,
                Proj::Kinetic,
                Aim::Target(0.0),
                1.0,
            );
            sound(world, from, KINETIC_SOUND, 200.0, 2.0);
            let name = crate::security::name_of(world, mob);
            show(
                world,
                from,
                Span::Danger,
                format!("{name} fires the proto-kinetic accelerator!"),
            );
            let dir = pos_of(world, target).and_then(|to| crate::pull::dir_between(from, to));
            if let Some(dir) = dir
                && let Some(mut facing) = world.get_mut::<ss13_shared::Facing>(mob)
            {
                facing.set_if_neq(ss13_shared::Facing(dir));
            }
        }
        Step::EnrageLand => {
            let Some(pos) = pos_of(world, mob) else {
                return;
            };
            sound(world, pos, EXPLOSION, 100.0, 0.0);
            let icon = world
                .get::<crate::mobs::BasicMob>(mob)
                .map(|b| b.def.icon.clone());
            if let Some(icon) = icon {
                crate::mobs::set_icon_state(world, mob, &icon, "demonic_miner_phase2");
            }
            crate::animation::play(world, mob, Animation::StopTransforms);
            crate::animation::play(
                world,
                mob,
                Animation::Transform(TransformAnimation {
                    steps: vec![
                        AnimationStep {
                            offset: [0.0, 96.0],
                            ..AnimationStep::rest(0.0)
                        },
                        AnimationStep::rest(8.0),
                    ],
                    loops: 1,
                }),
            );
            crate::speech::spin(world, mob, 8, 2);
            light_prisms(world, PRISM_PURPLE, 5.0);
        }
        Step::EnrageDone => {
            let Some(pos) = pos_of(world, mob) else {
                return;
            };
            shake(world, pos, crate::health::DEFAULT_MESSAGE_RANGE, 3.0, 2.0);
            sound(world, pos, METEOR_IMPACT, 100.0, 0.0);
            // `TRAIT_MOVE_FLYING` is one more source of the flight `simple_flying` already gives.
            if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
                m.icemoon.enraging = false;
            }
            heal_full(world, mob);
        }
    }
}

/// Every tick: a wendigo that moved stomps (`Moved` -> `wendigo_slam`).
// Cost: per tick one look at each megafauna's position (a handful on a level).
pub(super) fn stomps(world: &mut World) {
    let now = crate::tools::now(world);
    let moved: Vec<(Entity, TilePos)> = world
        .query::<(Entity, &Megafauna, &TilePos)>()
        .iter(world)
        .filter(|(_, m, p)| m.kind == Kind::Wendigo && m.icemoon.last_pos != Some(**p))
        .map(|(e, _, p)| (e, *p))
        .collect();
    for (mob, pos) in moved {
        if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
            m.icemoon.last_pos = Some(pos);
        }
        if world.get::<Stat>(mob) == Some(&Stat::Dead) {
            continue;
        }
        slam_ring(world, mob, pos, 0, STOMP_RANGE, STOMP_DELAY, now);
    }
}

/// Turns the shockwaves and the homing orbs before they move.
// Cost: per tick, the steered shots in flight only.
pub(super) fn steer(
    time: Res<Time>,
    mut shots: Query<(&mut Projectile, &mut Steer, &mut Appearance)>,
    positions: Query<&TilePos>,
) {
    let dt = time.delta_secs();
    for (mut p, mut s, mut look) in &mut shots {
        let px = p.data.speed * 10.0 * dt * TILE_PX;
        let target = match *s {
            Steer::Homing { target, .. } => positions.get(target).ok().copied(),
            Steer::Wave { .. } => None,
        };
        let angle = s.advance(p.angle, (p.x, p.y), target, px);
        if angle == p.angle {
            continue;
        }
        let (sin, cos) = angle.to_radians().sin_cos();
        p.angle = angle;
        p.dx = sin;
        p.dy = cos;
        look.rotation = angle.round() as u16 % 360;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_path() {
        assert_eq!(Kind::of(WENDIGO), Some(Kind::Wendigo));
        assert_eq!(Kind::of(WENDIGO_NOPORTAL), Some(Kind::Wendigo));
        assert_eq!(Kind::of(FROST_MINER), Some(Kind::FrostMiner));
    }

    #[test]
    fn spiral_turns_and_speeds_up_enraged() {
        let calm = spiral_angles(0.0, 1.0, false);
        assert_eq!(calm.len(), 40);
        assert_eq!(calm[0].len(), 5);
        // Shot 1: 5 degrees turned, five 72 degrees apart.
        assert_eq!(calm[0][0], 5.0 + 72.0);
        assert_eq!(calm[1][0], 10.0 + 72.0);
        let mad = spiral_angles(0.0, -1.0, true);
        assert_eq!(mad[0].len(), 2);
        // Shot 6: (5 + 6/6) × 6 the other way, then half a turn per shot.
        assert!((mad[5][0] - (-36.0 + 180.0)).abs() < 1e-4, "{:?}", mad[5]);
    }

    #[test]
    fn shockwaves_turn_and_orbs_home() {
        let mut wave = Steer::Wave {
            original: 90.0,
            deg_per_px: 0.5,
            px: 0.0,
        };
        assert_eq!(wave.advance(90.0, (0.0, 0.0), None, 32.0), 106.0);
        // A target due north of an orb flying east: at most 30 degrees a tile.
        let mut orb = Steer::Homing {
            target: Entity::PLACEHOLDER,
            turn: HOMING_TURN,
            px: 0.0,
        };
        let north = Some(TilePos::new(0, 10, 1));
        assert_eq!(
            orb.advance(90.0, (0.0, 0.0), north, 16.0),
            90.0,
            "half a tile"
        );
        assert_eq!(orb.advance(90.0, (0.0, 0.0), north, 16.0), 60.0);
    }

    #[test]
    fn shots_match_tg() {
        assert_eq!(Proj::Spiral.data().damage, 15.0);
        assert_eq!(Proj::Wave.data().speed, 0.125);
        let orb = Proj::FrostOrb.data();
        assert_eq!((orb.damage, orb.speed, orb.range), (20.0, 0.1, 500.0));
        assert_eq!(orb.damage_type, "burn");
        assert_eq!(Proj::Kinetic.data().range, 4.0);
        assert_eq!(Proj::WaveAlt.wave_speed(), Some(-0.3));
    }
}
