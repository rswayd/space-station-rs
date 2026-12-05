//! Lavaland megafauna (server), after tg `/mob/living/simple_animal/hostile/megafauna`
//! (`_megafauna.dm`), the hostile AI that drives them (`hostile.dm`) and their abilities
//! (`code/datums/actions/mobs/`).
//!
//! A megafauna is a basic mob ([`super::BasicMob`], its vars read by the converter from the
//! simple animal: health, melee, `del_on_death`, flying) with a [`Megafauna`] brain:
//!
//! - Every `SSnpcpool` tick (2 s, tg `handle_automated_action` -> `MoveToTarget`): it keeps its
//!   target while it is within `vision_range` (5, 18 once aggroed; through walls: megafauna
//!   smash their way), else takes the nearest living mob in sight that is not of its faction
//!   (dead ones too: `stat_attack = DEAD`). Not next to it, it opens fire (its abilities); it
//!   walks at its target (`Goto`, the AI movement of [`super::ai`]); next to it, it strikes
//!   after the `basic_mob_attack_telegraph` delay (0.25 s) and opens fire again. A dead target
//!   is devoured (`devour`: 500 brute, `gutted`, half the victim's max health healed off the
//!   station).
//! - Abilities share one cooldown (`MOB_SHARED_COOLDOWN_1`) and block melee for their cooldown
//!   (`next_melee_use_time`); their sleeps and timers are timed steps of the mob's queue,
//!   dropped when it dies (`SLEEP_CHECK_DEATH`). [`bubblegum`], [`colossus`], [`drake`],
//!   [`legion`], [`hierophant`] and [`icemoon`] (the wendigo, the demonic frost miner) hold
//!   them; the icemoon clockwork defender has none (melee twice a tick, its alloy on death).
//! - `rapid_melee` strikes spread over the AI tick, started within `melee_queue_distance`.
//! - Explosions deal 250/100/50 brute and never gib (`ex_act`); death drops the necropolis
//!   chest with its loot (`loot`, `necropolis_chests.dm` `PopulateContents`); a boss the kinetic
//!   crusher took 60% of drops its trophy, or its crusher chest (`crusher_loot`).
//! - The hierophant and the frost miner play their boss music to each new target
//!   (`boss_music`).
//! - [`placement`]: the bosses on the mining level (tg biome population, `SPAWN_MEGAFAUNA`).
//! - A boss has its GPS signal (`gps_name`); `devour` eats a carbon's lungs, heart and liver;
//!   away from its target it smashes the dense machines and structures in the way
//!   (`DestroyPathToTarget`).
// shortcut: no achievements (persistence), sentient (player) control or ability buttons.

pub mod bubblegum;
pub mod colossus;
pub mod drake;
pub mod elites;
pub mod hierophant;
pub mod icemoon;
pub mod legion;
pub mod placement;

use bevy::ecs::message::Messages;
use bevy::prelude::*;
use ss13_mapload::IconIndex;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_net::camera::server::SendCameraEffect;
use ss13_net::chat::server::SendChat;
use ss13_net::server::Networked;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_shared::protocol::CameraEffect;
use ss13_shared::{Appearance, Layer, MouseOpacity, TilePos};
use ss13_world::SpatialIndex;

use super::BasicMob;
use super::ai::movement::Target;
use super::ai::{ALWAYS_HIGH_PRIORITY, AiController, RUN_WHILE_UNWATCHED};
use crate::combat::CombatRng;
use crate::explosions::Severity;
use crate::health::{DEFAULT_MESSAGE_RANGE, DamageType, Health, HealthSystems, Stat};
use crate::server::PlayerMob;

pub const BUBBLEGUM: &str = "/mob/living/simple_animal/hostile/megafauna/bubblegum";
/// Its copies are images of the hallucination charges, never spawned as mobs.
const BUBBLEGUM_HALLUCINATION: &str =
    "/mob/living/simple_animal/hostile/megafauna/bubblegum/hallucination";
pub const COLOSSUS: &str = "/mob/living/simple_animal/hostile/megafauna/colossus";
pub const DRAKE: &str = "/mob/living/simple_animal/hostile/megafauna/dragon";
/// The admin-spawned lesser drake (`dragon/lesser`): a [`Kind::Drake`] with fewer abilities.
pub const LESSER_DRAKE: &str = "/mob/living/simple_animal/hostile/megafauna/dragon/lesser";
/// The icemoon clockwork ruin's guard (`clockwork_knight.dm`): melee only.
pub const CLOCKWORK_DEFENDER: &str =
    "/mob/living/simple_animal/hostile/megafauna/clockwork_defender";
/// `clockwork_defender` `loot`.
const CLOCKWORK_ALLOY: &str = "/obj/item/clockwork_alloy";

/// `SSnpcpool` `wait`.
pub const NPC_TICK_SECS: f64 = 2.0;
/// `vision_range`, `aggro_vision_range`.
pub const VISION_RANGE: u32 = 5;
pub const AGGRO_VISION_RANGE: u32 = 18;
/// `attack_delay` (`basic_mob_attack_telegraph`'s `telegraph_duration`).
const ATTACK_DELAY_SECS: f64 = 0.25;
/// `melee_queue_distance`.
const MELEE_QUEUE_DISTANCE: u32 = 4;
/// `devour`: brute to the victim.
const DEVOUR_DAMAGE: f32 = 500.0;
/// Steps one mob may run in one tick (catching up after a long frame).
const MAX_STEPS_PER_TICK: usize = 512;

/// `FLY_LAYER`, `ABOVE_MOB_LAYER`, `BELOW_MOB_LAYER`; `GAME_PLANE`, `ABOVE_GAME_PLANE`.
pub(super) const FLY_LAYER: f32 = 5.0;
pub(super) const ABOVE_MOB_LAYER: f32 = 4.1;
pub(super) const BELOW_MOB_LAYER: f32 = 3.7;
pub(super) const GAME_PLANE: i16 = -4;
pub(super) const ABOVE_GAME_PLANE: i16 = -3;

/// The ported bosses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bubblegum,
    Colossus,
    Drake,
    Legion,
    ClockworkDefender,
    Hierophant,
    /// A lavaland elite (`/mob/living/simple_animal/hostile/asteroid/elite`, [`elites`]).
    Elite,
    /// The icemoon bosses ([`icemoon`]).
    Wendigo,
    FrostMiner,
}

impl Kind {
    pub fn of(path: &str) -> Option<Self> {
        if is_under(path, BUBBLEGUM) && !is_under(path, BUBBLEGUM_HALLUCINATION) {
            Some(Self::Bubblegum)
        } else if is_under(path, COLOSSUS) {
            Some(Self::Colossus)
        } else if is_under(path, DRAKE) {
            Some(Self::Drake)
        } else if is_under(path, legion::LEGION) {
            Some(Self::Legion)
        } else if is_under(path, CLOCKWORK_DEFENDER) {
            Some(Self::ClockworkDefender)
        } else if is_under(path, hierophant::HIEROPHANT) {
            Some(Self::Hierophant)
        } else if elites::EliteKind::of(path).is_some() {
            Some(Self::Elite)
        } else if is_under(path, icemoon::WENDIGO) {
            Some(Self::Wendigo)
        } else if is_under(path, icemoon::FROST_MINER) {
            Some(Self::FrostMiner)
        } else {
            None
        }
    }
}

/// The hostile AI and ability state of a megafauna.
#[derive(Component, Debug)]
pub struct Megafauna {
    pub kind: Kind,
    /// tg `target`.
    pub target: Option<Entity>,
    /// `Aggro()`: `vision_range` is `aggro_vision_range` until `LoseAggro()`.
    pub aggro: bool,
    next_think: f64,
    /// An ability runs until then (tg `disable_cooldown_actions` during `Activate`).
    pub busy_until: f64,
    /// The shared cooldown of its abilities.
    pub ability_ready: f64,
    /// The last ability's `next_melee_use_time`.
    pub melee_ready: f64,
    /// `ranged_cooldown`.
    pub ranged_ready: f64,
    /// Health at the last tick: a loss looks around (tg `toggle_ai_on_damage` -> `FindTarget`).
    last_health: f32,
    /// Timed steps of the running abilities.
    queue: Vec<(f64, Step)>,
    pub bubblegum: bubblegum::State,
    pub colossus: colossus::State,
    pub drake: drake::State,
    pub legion: legion::State,
    pub hierophant: hierophant::State,
    pub elite: elites::State,
    pub icemoon: icemoon::State,
}

impl Megafauna {
    fn new(kind: Kind, think_at: f64, health: f32) -> Self {
        Self {
            kind,
            target: None,
            aggro: false,
            next_think: think_at,
            busy_until: 0.0,
            ability_ready: 0.0,
            melee_ready: 0.0,
            ranged_ready: 0.0,
            last_health: health,
            queue: Vec::new(),
            bubblegum: bubblegum::State::default(),
            colossus: colossus::State::default(),
            drake: drake::State::default(),
            legion: legion::State::default(),
            hierophant: hierophant::State::default(),
            elite: elites::State::default(),
            icemoon: icemoon::State::default(),
        }
    }

    /// Runs `step` at game time `at`.
    pub(super) fn at(&mut self, at: f64, step: Step) {
        self.queue.push((at, step));
    }

    /// An ability may start (`IsAvailable` of the shared cooldown group).
    pub fn ability_available(&self, now: f64) -> bool {
        now >= self.busy_until && now >= self.ability_ready
    }

    /// `StartCooldown(cooldown)` of an ability ending at `end`.
    pub(super) fn cooldown(&mut self, end: f64, cooldown: f64) {
        self.busy_until = end;
        self.ability_ready = end + cooldown;
        self.melee_ready = self.melee_ready.max(end + cooldown);
    }

    pub fn pending_steps(&self) -> usize {
        self.queue.len()
    }
}

/// One timed step of a running ability.
#[derive(Debug)]
pub enum Step {
    /// The telegraphed strike lands (`basic_mob_attack_telegraph` -> `AttackingTarget`).
    Melee(Entity),
    Bubblegum(bubblegum::Step),
    Colossus(colossus::Step),
    Drake(drake::Step),
    Legion(legion::Step),
    Hierophant(hierophant::Step),
    Elite(elites::Step),
    Icemoon(icemoon::Step),
}

/// tg `/datum/status_effect/gutted`: devoured; while dead, never a target again.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Gutted;

/// A `/obj/effect/temp_visual` of the abilities: gone at `until`.
#[derive(Component, Clone, Copy, Debug)]
pub struct TempVisual {
    pub until: f64,
}

/// What a temp visual looks like.
#[derive(Clone, Copy, Debug)]
pub(super) struct Visual {
    pub icon: &'static str,
    pub state: &'static str,
    pub secs: f64,
    pub layer: f32,
    pub plane: i16,
    pub offset: [i16; 2],
    pub color: Option<[u8; 4]>,
}

impl Visual {
    pub const fn new(icon: &'static str, state: &'static str, secs: f64) -> Self {
        Self {
            icon,
            state,
            secs,
            layer: ABOVE_MOB_LAYER,
            plane: GAME_PLANE,
            offset: [0, 0],
            color: None,
        }
    }
}

pub(super) fn build(app: &mut App) {
    hierophant::build(app);
    elites::build(app);
    app.add_systems(PostStartup, placement::place)
        .add_systems(
            Update,
            icemoon::steer.before(crate::projectile::ProjectileSystems),
        )
        .add_systems(
            Update,
            (
                think,
                run_queues,
                icemoon::stomps,
                drake::land_strikes,
                bubblegum::bleed,
                legion::sentinels,
                hierophant::tick,
                end_boss_music,
                expire_visuals,
            )
                .chain()
                .after(crate::click::ResolveClicks)
                .before(HealthSystems),
        );
}

/// tg `Initialize` of a megafauna: its brain, and an AI controller for its steps (its own
/// ticker plans; the controller only walks, always on: megafauna hunt off-screen too).
pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    let Some(kind) = Kind::of(&def.path) else {
        return;
    };
    let now = world.resource::<Time>().elapsed_secs_f64();
    // Spread the ticks of many bosses over the subsystem's wait.
    let offset = f64::from(mob.index_u32() % 20) * NPC_TICK_SECS / 20.0;
    let mut controller = AiController::default();
    controller.kind = def.path.clone();
    controller.traits = RUN_WHILE_UNWATCHED | ALWAYS_HIGH_PRIORITY;
    let mut brain = Megafauna::new(kind, now + offset, def.max_health);
    brain.drake.lesser = is_under(&def.path, LESSER_DRAKE);
    brain.legion.size = legion::size_of(&def.path);
    world.entity_mut(mob).insert((brain, controller));
    if kind == Kind::Hierophant {
        hierophant::attach(world, mob);
    }
    if kind == Kind::Elite {
        elites::attach(world, mob, &def.path);
    }
    if icemoon::is_icemoon(kind) {
        icemoon::attach(world, mob, &def.path);
    }
    // `AddComponent(/datum/component/gps, gps_name)` of a `true_spawn` boss.
    if let Some(tag) = gps_name(kind) {
        world
            .entity_mut(mob)
            .insert(crate::devices::gps::Gps::fixed(tag));
    }
}

/// `gps_name` of a boss (elites have none).
fn gps_name(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Bubblegum => "Bloody Signal",
        Kind::Colossus => "Angelic Signal",
        Kind::Drake => "Fiery Signal",
        Kind::Legion => "Echoing Signal",
        Kind::ClockworkDefender => "Clockwork Signal",
        Kind::Hierophant => "Zealous Signal",
        Kind::Wendigo => "Berserk Signal",
        Kind::FrostMiner => "Bloodchilling Signal",
        Kind::Elite => return None,
    })
}

/// `/datum/component/boss_music`: the listeners of a boss's track and when it ends for each.
#[derive(Component, Clone, Debug, Default)]
pub struct BossMusic {
    pub listeners: Vec<(Entity, f64)>,
}

/// The `boss_music` track of a boss.
fn boss_track(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Hierophant => Some("sound/music/boss/hiero_boss.ogg"),
        Kind::FrostMiner => Some("sound/music/boss/bdm_boss.ogg"),
        _ => None,
    }
}

/// `boss_music/on_target_found` (`COMSIG_HOSTILE_FOUND_TARGET`): a player's new target plays
/// the track to them, on the boss music channel, once until it ends.
fn boss_music(world: &mut World, mob: Entity, target: Entity, now: f64) {
    let Some(track) = kind_of(world, mob).and_then(boss_track) else {
        return;
    };
    let listening = world
        .get::<BossMusic>(mob)
        .is_some_and(|m| m.listeners.iter().any(|&(e, _)| e == target));
    let Some(client) = world.get::<PlayerMob>(target).map(|p| p.client) else {
        return;
    };
    if listening {
        return;
    }
    let length = crate::ambience::sound_length(world, track);
    match world.get_mut::<BossMusic>(mob) {
        Some(mut m) => m.listeners.push((target, now + length)),
        None => {
            world.entity_mut(mob).insert(BossMusic {
                listeners: vec![(target, now + length)],
            });
        }
    }
    // `playsound_local(..., 200, channel = CHANNEL_BOSS_MUSIC, pressure_affected = FALSE)`:
    // BYOND caps the volume at 100.
    if crate::sound::can_hear(world, target)
        && world.contains_resource::<Messages<ss13_net::sound::server::SendChannelSound>>()
    {
        world.write_message(ss13_net::sound::server::SendChannelSound {
            client,
            sound: ss13_shared::protocol::ChannelSound {
                channel: ss13_shared::protocol::CHANNEL_BOSS_MUSIC,
                sound: Some(ss13_shared::protocol::SoundEvent {
                    file: track.to_owned(),
                    volume: 100.0,
                    speed: 1.0,
                    offset: Some([0, 0]),
                }),
                ..default()
            },
        });
    }
}

/// `boss_music/clear_target`: a listener whose track ended or who died (`COMSIG_LIVING_DEATH`)
/// may hear it again; a dead boss's listeners all stop (`Destroy`).
// Cost: per tick, the bosses with listeners (two kinds of boss, a few players each).
fn end_boss_music(world: &mut World) {
    let now = now(world);
    let bosses: Vec<(Entity, bool, Vec<(Entity, f64)>)> = world
        .query::<(Entity, &BossMusic, &Stat)>()
        .iter(world)
        .filter(|(_, m, _)| !m.listeners.is_empty())
        .map(|(e, m, s)| (e, *s == Stat::Dead, m.listeners.clone()))
        .collect();
    for (boss, boss_dead, listeners) in bosses {
        let mut kept = Vec::new();
        for (listener, until) in listeners {
            let gone = boss_dead
                || now >= until
                || world.get::<Stat>(listener).is_none_or(|s| *s == Stat::Dead);
            if !gone {
                kept.push((listener, until));
                continue;
            }
            if let Some(client) = world.get::<PlayerMob>(listener).map(|p| p.client) {
                crate::sound::stop_sound_channel(
                    world,
                    client,
                    ss13_shared::protocol::CHANNEL_BOSS_MUSIC,
                );
            }
        }
        if let Some(mut m) = world.get_mut::<BossMusic>(boss) {
            m.listeners = kept;
        }
    }
}

/// The ported megafauna kind of `mob`.
pub fn kind_of(world: &World, mob: Entity) -> Option<Kind> {
    world.get::<Megafauna>(mob).map(|m| m.kind)
}

/// Queues `step` of `mob` at `at`.
pub(super) fn schedule(world: &mut World, mob: Entity, at: f64, step: Step) {
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.at(at, step);
    }
}

use crate::tools::now;

/// `SSnpcpool` -> `handle_automated_action` of every megafauna whose tick is due.
// Cost: every 2 s per boss (a handful on the mining level) one scan of the tiles within its
// vision range (11x11, 37x37 aggroed) when it has no target.
fn think(world: &mut World) {
    let now = now(world);
    let due: Vec<Entity> = world
        .query::<(Entity, &Megafauna)>()
        .iter(world)
        .filter(|(_, m)| now >= m.next_think)
        .map(|(e, _)| e)
        .collect();
    for mob in due {
        if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
            m.next_think = now + NPC_TICK_SECS;
        }
        think_one(world, mob, now);
    }
}

fn think_one(world: &mut World, mob: Entity, now: f64) {
    let (Some(&pos), Some(&stat), Some(health)) = (
        world.get::<TilePos>(mob),
        world.get::<Stat>(mob),
        world.get::<Health>(mob).map(Health::health),
    ) else {
        return;
    };
    if stat != Stat::Conscious {
        stop_moving(world, mob);
        return;
    }
    // A sentient boss is its player's (tg's hostile AI is off with a client).
    if world.get::<PlayerMob>(mob).is_some() {
        return;
    }
    let Some(m) = world.get::<Megafauna>(mob) else {
        return;
    };
    let (current, aggro, hurt) = (m.target, m.aggro, health < m.last_health);
    let (vision_range, aggro_range) = vision(m.kind);
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.last_health = health;
    }
    if moving_itself(world, mob) {
        return;
    }
    let vision = if aggro { aggro_range } else { vision_range };
    // `MoveToTarget`: a target out of sight is still chased within the vision range
    // (`environment_smash`), shot at too (`ranged_ignores_vision`).
    let kept = current.filter(|&t| {
        valid_target(world, mob, t)
            && world
                .get::<TilePos>(t)
                .and_then(|&p| p.chebyshev(pos))
                .is_some_and(|d| d <= vision)
    });
    let range = if hurt { aggro_range } else { vision };
    let hierophant = world.get::<Megafauna>(mob).map(|m| m.kind) == Some(Kind::Hierophant);
    let Some(target) = kept.or_else(|| find_target(world, mob, pos, range)) else {
        if hierophant {
            hierophant::on_no_target(world, mob, now);
        }
        lose_target(world, mob);
        return;
    };
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.target = Some(target);
        m.aggro = true;
    }
    if current != Some(target) {
        boss_music(world, mob, target, now);
    }
    if hierophant {
        if current == Some(target) {
            hierophant::on_target(world, mob, target, now);
        } else {
            hierophant::on_new_target(world, mob, target, now);
        }
    }
    let Some(&to) = world.get::<TilePos>(target) else {
        return;
    };
    let adjacent = world
        .resource::<SpatialIndex>()
        .adjacent(pos, to, |e| e == target);
    if !adjacent {
        destroy_path_to_target(world, mob, pos, to);
        open_fire(world, mob, target);
    }
    if !moving_itself(world, mob) {
        // `Goto(target, move_to_delay, minimum_distance)`.
        let min_dist = match world.get::<Megafauna>(mob).map(|m| m.kind) {
            Some(Kind::Bubblegum) => bubblegum::minimum_distance(world, mob, target, now),
            Some(Kind::Legion) => legion::minimum_distance(world, mob, now),
            _ => 1,
        };
        if let Some(mut c) = world.get_mut::<AiController>(mob) {
            c.movement.start(Target::Entity(target), min_dist);
        }
        // `melee_queue_distance`: a rapid striker starts its strikes within 4 tiles (each lands
        // only next to the target).
        let rapid = rapid_melee(kind_of(world, mob)) > 1
            && pos.chebyshev(to).is_some_and(|d| d <= MELEE_QUEUE_DISTANCE);
        if adjacent || rapid {
            melee_action(world, mob, target, now);
        }
    }
}

/// `DestroyPathToTarget` (`environment_smash`, every AI tick away from the target): a blow
/// (`attack_animal`, `obj_damage`) on the first dense machine or structure next to it toward the
/// target, on both sides of a diagonal. Walls only signal `COMSIG_ATOM_ATTACK_ANIMAL` there and
/// stand.
fn destroy_path_to_target(world: &mut World, mob: Entity, pos: TilePos, to: TilePos) {
    let smashes = world
        .get::<BasicMob>(mob)
        .is_some_and(|b| b.def.environment_smash > 0);
    let Some(dir) = crate::pull::dir_between(pos, to).filter(|_| smashes) else {
        return;
    };
    let (dx, dy) = dir.offset();
    let steps: &[(i32, i32)] = if dx != 0 && dy != 0 {
        &[(dx, 0), (0, dy)]
    } else {
        &[(dx, dy)]
    };
    for &(dx, dy) in steps {
        let tile = TilePos::new(pos.x + dx, pos.y + dy, pos.z);
        // `CanSmashTurfs`: a wall or rock there takes the blow, so nothing on it does.
        let closed = crate::construction::turf_at(world, tile)
            .and_then(|t| world.get::<ss13_mapload::DmTurf>(t))
            .is_some_and(|t| t.closed);
        if closed {
            continue;
        }
        let obstacle = {
            let index = world.resource::<SpatialIndex>();
            index.dense_on_tile(tile).iter().copied().find(|&e| {
                world.get::<ss13_mapload::DmObj>(e).is_some_and(|o| {
                    is_under(&o.path, "/obj/machinery") || is_under(&o.path, "/obj/structure")
                }) && index.adjacent(pos, tile, |b| b == e)
            })
        };
        if let Some(obstacle) = obstacle {
            // The AI's blow waits on nothing but its tick.
            world.entity_mut(mob).remove::<crate::combat::NextMove>();
            super::defense::attack_obj(world, mob, obstacle);
        }
    }
}

/// `vision_range` and `aggro_vision_range` of `kind`.
fn vision(kind: Kind) -> (u32, u32) {
    match kind {
        Kind::Legion => (13, AGGRO_VISION_RANGE),
        Kind::ClockworkDefender => (9, 9),
        // `aggro_vision_range = 21`: one side of its arena to the other.
        Kind::Hierophant => (VISION_RANGE, 21),
        Kind::Elite => (elites::VISION_RANGE, AGGRO_VISION_RANGE),
        Kind::Wendigo => (9, AGGRO_VISION_RANGE),
        // `vision_range = 18`: a fight does not end when its target runs a bit away.
        Kind::FrostMiner => (AGGRO_VISION_RANGE, AGGRO_VISION_RANGE),
        _ => (VISION_RANGE, AGGRO_VISION_RANGE),
    }
}

/// An ability moves the boss (the drake's swoop, Bubblegum's charges): its AI neither walks
/// nor strikes.
fn moving_itself(world: &World, mob: Entity) -> bool {
    drake::swooping(world, mob)
        || bubblegum::charging(world, mob)
        || legion::flying(world, mob)
        || hierophant::blinking(world, mob)
        || icemoon::rooted(world, mob)
}

/// `CanAttack` of a megafauna: a living mob (dead too) not of its faction, not gutted.
pub fn valid_target(world: &World, mob: Entity, target: Entity) -> bool {
    let Ok(e) = world.get_entity(target) else {
        return false;
    };
    target != mob
        && e.contains::<Health>()
        && e.contains::<TilePos>()
        && !e.contains::<crate::ghost::Ghost>()
        && !e.contains::<crate::closets::InCloset>()
        && !(e.contains::<Gutted>() && e.get::<Stat>() == Some(&Stat::Dead))
        // Elites' `stat_attack = HARD_CRIT`: never the dead.
        && !(kind_of(world, mob) == Some(Kind::Elite) && e.get::<Stat>() == Some(&Stat::Dead))
        && !super::same_faction(world, mob, target)
}

/// `FindTarget` -> `PickTarget`: the nearest valid mob in sight within `range`.
fn find_target(world: &World, mob: Entity, pos: TilePos, range: u32) -> Option<Entity> {
    let index = world.resource::<SpatialIndex>();
    index
        .in_radius(pos, range)
        .filter(|&e| valid_target(world, mob, e))
        .filter_map(|e| {
            let p = *world.get::<TilePos>(e)?;
            super::ai::behaviors::can_see(world, pos, p, range)
                .then(|| (pos.chebyshev(p).unwrap_or(u32::MAX), e))
        })
        .min_by_key(|&(d, e)| (d, e.to_bits()))
        .map(|(_, e)| e)
}

/// `LoseTarget` -> `LoseAggro`.
fn lose_target(world: &mut World, mob: Entity) {
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.target = None;
        m.aggro = false;
    }
    stop_moving(world, mob);
}

pub(super) fn stop_moving(world: &mut World, mob: Entity) {
    if let Some(mut c) = world.get_mut::<AiController>(mob) {
        c.movement.stop();
    }
}

/// `OpenFire` of the boss, behind `ranged_cooldown`.
fn open_fire(world: &mut World, mob: Entity, target: Entity) {
    let now = now(world);
    let Some((kind, ready)) = world
        .get::<Megafauna>(mob)
        .map(|m| (m.kind, m.ranged_ready))
    else {
        return;
    };
    if now < ready {
        return;
    }
    match kind {
        Kind::Bubblegum => bubblegum::open_fire(world, mob, target, now),
        Kind::Colossus => colossus::open_fire(world, mob, target, now),
        Kind::Drake => drake::open_fire(world, mob, target, now),
        Kind::Legion => legion::open_fire(world, mob, target, now),
        Kind::Hierophant => hierophant::open_fire(world, mob, target, now),
        Kind::Elite => elites::open_fire(world, mob, target, now),
        Kind::Wendigo | Kind::FrostMiner => icemoon::open_fire(world, mob, target, now),
        // `clockwork_defender/OpenFire`: nothing.
        Kind::ClockworkDefender => {}
    }
}

/// `MeleeAction` through the telegraph: the strike lands after `attack_delay` if the target is
/// still next to it.
fn melee_action(world: &mut World, mob: Entity, target: Entity, now: f64) {
    let Some(m) = world.get::<Megafauna>(mob) else {
        return;
    };
    let pending = m.queue.iter().any(|(_, s)| matches!(s, Step::Melee(_)));
    if now < m.melee_ready || pending {
        return;
    }
    // `rapid_melee`: that many strikes per AI tick, spread over it.
    let rapid = rapid_melee(kind_of(world, mob));
    for i in 0..rapid {
        let at = now + ATTACK_DELAY_SECS + f64::from(i) * NPC_TICK_SECS / f64::from(rapid);
        schedule(world, mob, at, Step::Melee(target));
    }
}

/// `rapid_melee` of a boss.
fn rapid_melee(kind: Option<Kind>) -> u32 {
    match kind {
        Some(Kind::ClockworkDefender) => 2,
        Some(Kind::FrostMiner) => 4,
        _ => 1,
    }
}

/// `/mob/living/simple_animal/hostile/megafauna/AttackingTarget`.
fn attacking_target(world: &mut World, mob: Entity, target: Entity) {
    let now = now(world);
    let (Some(&from), Some(&to)) = (world.get::<TilePos>(mob), world.get::<TilePos>(target)) else {
        return;
    };
    let near = world
        .resource::<SpatialIndex>()
        .adjacent(from, to, |e| e == target);
    let ready = world
        .get::<Megafauna>(mob)
        .is_some_and(|m| now >= m.melee_ready);
    if !near || !ready || !valid_target(world, mob, target) || moving_itself(world, mob) {
        return;
    }
    if world.get::<Stat>(target) == Some(&Stat::Dead) {
        devour(world, mob, target);
        return;
    }
    // `hierophant/AttackingTarget`: no strike, a burst.
    if kind_of(world, mob) == Some(Kind::Hierophant) {
        hierophant::attacking_target(world, mob, target, now);
        return;
    }
    // A simple animal's strikes wait on its AI and `recovery_time` only, never on a basic
    // mob's `melee_attack_cooldown` (its `rapid_melee` strikes come faster).
    world.entity_mut(mob).remove::<crate::combat::NextMove>();
    if super::defense::melee_attack(world, mob, target) {
        icemoon::after_melee(world, mob, target);
    }
    if kind_of(world, mob) == Some(Kind::Legion) {
        legion::after_attack(world, mob, target);
    }
    // Elites strike as plain hostile mobs (`hostile/AttackingTarget`).
    if kind_of(world, mob) != Some(Kind::Elite) {
        open_fire(world, mob, target);
    }
}

/// `devour` -> `celebrate_kill`.
fn devour(world: &mut World, mob: Entity, victim: Entity) {
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let name = crate::security::name_of(world, mob);
    let victim_name = crate::security::name_of(world, victim);
    show(
        world,
        pos,
        Span::Danger,
        format!("{name} disembowels {victim_name}!"),
    );
    // NPC monsters do not heal on the station.
    let station = crate::events::controller::station_levels(world).contains(&pos.z);
    let heal = world.get::<Health>(victim).map_or(0.0, |h| h.max) * 0.5;
    if !station && let Some(mut health) = world.get_mut::<Health>(mob) {
        health.adjust(DamageType::Brute, -heal);
    }
    if kind_of(world, mob) == Some(Kind::Hierophant) {
        hierophant::celebrate_kill(world, mob, victim);
    }
    // A carbon's lungs, heart and liver are eaten.
    use crate::medical::organs::{self, Slot};
    for slot in [Slot::Lungs, Slot::Heart, Slot::Liver] {
        if let Some(organ) = organs::organ(world, victim, slot) {
            organs::remove(world, organ, false);
            world.despawn(organ);
        }
    }
    super::defense::hurt(world, victim, DamageType::Brute, DEVOUR_DAMAGE, None);
    world.entity_mut(victim).insert((Stat::Dead, Gutted));
    lose_target(world, mob);
    // `bubblegum/devour`: bubblegum in a dish.
    if kind_of(world, mob) == Some(Kind::Bubblegum) {
        crate::construction::spawn_obj(world, bubblegum::GUM, pos);
    }
}

/// Runs the due steps of every megafauna in time order; a dead one's are dropped.
fn run_queues(world: &mut World) {
    let now = now(world);
    let mobs: Vec<Entity> = world
        .query::<(Entity, &Megafauna)>()
        .iter(world)
        .filter(|(_, m)| m.queue.iter().any(|(t, _)| *t <= now))
        .map(|(e, _)| e)
        .collect();
    for mob in mobs {
        for _ in 0..MAX_STEPS_PER_TICK {
            let alive = world.get::<Stat>(mob).is_some_and(|s| *s != Stat::Dead);
            let Some(mut m) = world.get_mut::<Megafauna>(mob) else {
                break;
            };
            if !alive {
                m.queue.clear();
                break;
            }
            let Some(i) = m
                .queue
                .iter()
                .enumerate()
                .filter(|(_, (t, _))| *t <= now)
                .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
                .map(|(i, _)| i)
            else {
                break;
            };
            let (at, step) = m.queue.swap_remove(i);
            match step {
                Step::Melee(target) => attacking_target(world, mob, target),
                Step::Bubblegum(step) => bubblegum::run(world, mob, at, step),
                Step::Colossus(step) => colossus::run(world, mob, at, step),
                Step::Drake(step) => drake::run(world, mob, at, step),
                Step::Legion(step) => legion::run(world, mob, at, step),
                Step::Hierophant(step) => hierophant::run(world, mob, at, step),
                Step::Elite(step) => elites::run(world, mob, at, step),
                Step::Icemoon(step) => icemoon::run(world, mob, at, step),
            }
        }
    }
}

fn expire_visuals(time: Res<Time>, visuals: Query<(Entity, &TempVisual)>, mut commands: Commands) {
    let now = time.elapsed_secs_f64();
    for (e, v) in &visuals {
        if now >= v.until {
            commands.entity(e).despawn();
        }
    }
}

/// A temp visual on `pos`; `None` without its icon.
pub(super) fn spawn_visual(world: &mut World, pos: TilePos, v: Visual) -> Option<Entity> {
    let icon = world.get_resource::<IconIndex>()?.get(v.icon, v.state)?;
    let until = now(world) + v.secs;
    Some(
        world
            .spawn((
                Name::new(v.state),
                pos,
                Appearance {
                    icon_state: icon,
                    layer: Layer(v.layer),
                    plane: v.plane,
                    color: v.color,
                    pixel_offset: v.offset,
                    rotation: 0,
                    overlays: vec![],
                    mouse_opacity: MouseOpacity::Transparent,
                    glide: 0,
                    scale: [1.0, 1.0],
                    filters: Vec::new(),
                    maptext: None,
                },
                Networked,
                TempVisual { until },
            ))
            .id(),
    )
}

/// `visible_message` from `pos`.
pub(super) fn show(world: &mut World, pos: TilePos, span: Span, text: String) {
    let clients = crate::obj_damage::clients_in_range(world, pos, DEFAULT_MESSAGE_RANGE, &[]);
    world.write_message(SendChat {
        clients,
        message: ChatMessage::simple(ChatChannel::Combat, span, text),
    });
}

/// `to_chat(mob, span_userdanger(text))`.
pub(super) fn tell(world: &mut World, mob: Entity, text: String) {
    if let Some(client) = world.get::<PlayerMob>(mob).map(|p| p.client) {
        world.write_message(SendChat {
            clients: vec![client],
            message: ChatMessage::simple(ChatChannel::Combat, Span::UserDanger, text),
        });
    }
}

/// `say(text)` with the mob's `speak_emote`.
pub(super) fn say(world: &mut World, mob: Entity, text: &str) {
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let name = crate::security::name_of(world, mob);
    let verb = world
        .get::<BasicMob>(mob)
        .and_then(|b| b.def.speak_emote.first().cloned())
        .unwrap_or_else(|| "says".to_owned());
    let message = ChatMessage {
        channel: ChatChannel::Local,
        segments: vec![
            ChatSegment::new(Span::Name, name),
            ChatSegment::new(Span::Say, format!(" {verb}, \"{text}\"")),
        ],
    };
    let clients = crate::obj_damage::clients_in_range(world, pos, DEFAULT_MESSAGE_RANGE, &[]);
    world.write_message(SendChat { clients, message });
}

/// `shake_camera(viewer, duration, strength)` for the players within `range` of `pos`.
pub(super) fn shake(world: &mut World, pos: TilePos, range: u32, duration_ds: f32, strength: f32) {
    if !world.contains_resource::<Messages<SendCameraEffect>>() {
        return;
    }
    let clients: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .in_radius(pos, range)
        .filter_map(|e| world.get::<PlayerMob>(e).map(|p| p.client))
        .collect();
    for client in clients {
        world.write_message(SendCameraEffect {
            client,
            effect: CameraEffect::Shake {
                duration_ds,
                strength,
            },
        });
    }
}

pub(super) fn sound(world: &mut World, pos: TilePos, file: &str, vol: f32, extrarange: f32) {
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, file, vol, true).extrarange(extrarange),
    );
}

/// The living mobs on `pos`.
pub(super) fn living_on(world: &World, pos: TilePos) -> Vec<Entity> {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .filter(|&e| world.get::<Health>(e).is_some() && world.get::<Stat>(e).is_some())
        .collect()
}

/// A combat roll of the shared stream.
pub(super) fn roll<T>(world: &mut World, f: impl FnOnce(&mut CombatRng) -> T) -> T {
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let out = f(&mut rng);
    world.resource_mut::<CombatRng>().0 = rng.0;
    out
}

/// `/mob/living/simple_animal/hostile/megafauna/ex_act` (`dragon/ex_act` ignores light ones,
/// `bubblegum/ex_act` too and takes harder ones as light): fixed brute, never gibbed. False for
/// other mobs.
pub fn ex_act(world: &mut World, mob: Entity, severity: Severity) -> bool {
    let Some(kind) = kind_of(world, mob).filter(|&k| k != Kind::Elite) else {
        return false;
    };
    if kind == Kind::FrostMiner {
        icemoon::absorb_explosion(world, mob, f32::from(severity as u8));
        return true;
    }
    let amount = match severity {
        Severity::Light if matches!(kind, Kind::Drake | Kind::Bubblegum) => return true,
        _ if kind == Kind::Bubblegum => 50.0,
        Severity::Devastate => 250.0,
        Severity::Heavy => 100.0,
        Severity::Light => 50.0,
    };
    super::defense::hurt(world, mob, DamageType::Brute, amount, None);
    true
}

/// `projectile_hit` of a boss that blocks the projectile (`BULLET_ACT_BLOCK`): an enraged
/// Bubblegum. The projectile is spent without effect.
pub fn deflects_projectile(world: &mut World, target: Entity) -> bool {
    bubblegum::deflects(world, target)
}

/// A projectile's hit (`on_hit`, `COMSIG_ATOM_BULLET_ACT`): the colossus' bolts and shield.
pub fn on_projectile_hit(world: &mut World, p: &crate::projectile::Projectile, target: Entity) {
    if kind_of(world, target) == Some(Kind::Colossus) {
        colossus::shield(world, target);
    }
    // `/obj/projectile/colossus/on_hit` of every subtype but the snowball
    // (`explode_hit_objects`); the frost orb and the ice blast `EX_ACT` once more on top.
    let path = p.data.path.as_str();
    if is_under(path, colossus::BOLT) && !is_under(path, icemoon::SNOWBALL) {
        colossus::bolt_hit(world, target);
        if is_under(path, icemoon::FROST_ORB) || is_under(path, icemoon::ICE_BLAST) {
            colossus::bolt_hit(world, target);
        }
    }
}

/// `PopulateContents` of a boss chest by its type, for a chest mapped or spawned without its
/// boss (`crate::mining::necropolis::populate`); a `/crusher` chest adds its boss's trophy.
pub fn chest_loot(world: &mut World, path: &str) -> Option<Vec<&'static str>> {
    let (kind, mut loot) = if is_under(path, bubblegum::CHEST) {
        (Kind::Bubblegum, bubblegum::loot(world))
    } else if is_under(path, colossus::CHEST) {
        (Kind::Colossus, colossus::loot(world))
    } else if is_under(path, drake::CHEST) {
        (Kind::Drake, drake::loot(world))
    } else {
        return None;
    };
    if path.ends_with("/crusher") {
        loot.extend(crusher_trophy(kind));
    }
    Some(loot)
}

/// The kinetic crusher trophy of a boss (`crusher_loot`, the crusher chests' `PopulateContents`).
fn crusher_trophy(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Bubblegum => "/obj/item/crusher_trophy/demon_claws",
        Kind::Colossus => "/obj/item/crusher_trophy/blaster_tubes",
        Kind::Drake => "/obj/item/crusher_trophy/tail_spike",
        Kind::Hierophant => "/obj/item/crusher_trophy/vortex_talisman",
        Kind::FrostMiner => "/obj/item/crusher_trophy/ice_block_talisman",
        Kind::Wendigo => "/obj/item/crusher_trophy/wendigo_horn",
        Kind::Legion | Kind::ClockworkDefender | Kind::Elite => return None,
    })
}

/// `crusher_loot` with `guaranteed_drop = 0.6`: kinetic crusher hits dealt 60% of the boss's
/// health ([`crate::mobs::lavaland::CrusherDamage`]).
fn crusher_earned(world: &World, mob: Entity) -> bool {
    let dealt = world
        .get::<crate::mobs::lavaland::CrusherDamage>(mob)
        .map_or(0.0, |d| d.0);
    let max = world.get::<Health>(mob).map_or(0.0, |h| h.max);
    max > 0.0 && dealt / max >= 0.6
}

/// tg `drop_loot` of a dying megafauna, before `del_on_death`: its necropolis chest with what
/// `PopulateContents` puts in it. Its abilities stop.
pub(super) fn on_death(world: &mut World, mob: Entity, pos: TilePos) {
    let Some(kind) = kind_of(world, mob) else {
        return;
    };
    if let Some(mut m) = world.get_mut::<Megafauna>(mob) {
        m.queue.clear();
        m.target = None;
    }
    stop_moving(world, mob);
    // `boss_music/Destroy` of a boss gone with `del_on_death`.
    let listeners = world
        .get_mut::<BossMusic>(mob)
        .map(|mut m| std::mem::take(&mut m.listeners))
        .unwrap_or_default();
    for (listener, _) in listeners {
        if let Some(client) = world.get::<PlayerMob>(listener).map(|p| p.client) {
            crate::sound::stop_sound_channel(
                world,
                client,
                ss13_shared::protocol::CHANNEL_BOSS_MUSIC,
            );
        }
    }
    drake::end_swoop_state(world, mob);
    if kind == Kind::Bubblegum {
        bubblegum::on_death(world, mob);
    }
    let crusher = crusher_earned(world, mob);
    // `drop_immediately = del_on_death`: a boss that leaves no corpse drops its trophy; the
    // wendigo's corpse keeps it as butcher loot.
    // shortcut: no wendigo horn until mobs can be butchered.
    if crusher
        && matches!(kind, Kind::Hierophant | Kind::FrostMiner)
        && let Some(trophy) = crusher_trophy(kind)
    {
        crate::construction::spawn_obj(world, trophy, pos);
    }
    match kind {
        Kind::Legion => return legion::on_death(world, mob, pos),
        Kind::Hierophant => return hierophant::on_death(world, mob, pos),
        Kind::Elite => return elites::on_death(world, mob, pos),
        Kind::Wendigo | Kind::FrostMiner => return icemoon::on_death(world, mob, pos),
        Kind::ClockworkDefender => {
            crate::construction::spawn_obj(world, CLOCKWORK_ALLOY, pos);
            return;
        }
        _ => {}
    }
    // `dragon/lesser`: `loot = list()`.
    if world.get::<Megafauna>(mob).is_some_and(|m| m.drake.lesser) {
        return;
    }
    let (chest, mut loot) = match kind {
        Kind::Bubblegum => (bubblegum::CHEST, bubblegum::loot(world)),
        Kind::Colossus => (colossus::CHEST, colossus::loot(world)),
        Kind::Drake => (drake::CHEST, drake::loot(world)),
        Kind::Legion
        | Kind::ClockworkDefender
        | Kind::Hierophant
        | Kind::Elite
        | Kind::Wendigo
        | Kind::FrostMiner => return,
    };
    // `replace_crusher_drop`: the crusher chest, its trophy on top of the loot.
    let crusher_chest = format!("{chest}/crusher");
    let chest = if crusher {
        loot.extend(crusher_trophy(kind));
        crusher_chest.as_str()
    } else {
        chest
    };
    let Some(chest) = crate::construction::spawn_obj(world, chest, pos) else {
        return;
    };
    for path in loot {
        if let Some(item) = crate::construction::spawn_obj(world, path, pos) {
            crate::storage::put_inside(world, item, chest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_path() {
        assert_eq!(Kind::of(COLOSSUS), Some(Kind::Colossus));
        assert_eq!(Kind::of(DRAKE), Some(Kind::Drake));
        assert_eq!(Kind::of(LESSER_DRAKE), Some(Kind::Drake));
        assert_eq!(Kind::of(BUBBLEGUM), Some(Kind::Bubblegum));
        assert_eq!(Kind::of(BUBBLEGUM_HALLUCINATION), None);
        assert_eq!(Kind::of(legion::LEGION), Some(Kind::Legion));
        assert_eq!(Kind::of(legion::SMALL), Some(Kind::Legion));
        assert_eq!(Kind::of(CLOCKWORK_DEFENDER), Some(Kind::ClockworkDefender));
        assert_eq!(Kind::of(hierophant::HIEROPHANT), Some(Kind::Hierophant));
    }

    #[test]
    fn abilities_share_one_cooldown_and_block_melee() {
        let mut m = Megafauna::new(Kind::Colossus, 0.0, 2500.0);
        assert!(m.ability_available(0.0));
        m.cooldown(4.5, 2.5);
        assert!(!m.ability_available(4.0), "running");
        assert!(!m.ability_available(6.0), "cooling down");
        assert!(m.ability_available(7.0));
        assert_eq!(m.melee_ready, 7.0);
        // A shorter later cooldown never shortens the melee block.
        m.cooldown(5.0, 0.5);
        assert_eq!(m.melee_ready, 7.0);
        assert_eq!(m.ability_ready, 5.5);
    }
}
