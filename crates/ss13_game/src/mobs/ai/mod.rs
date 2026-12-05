//! Mob AI (server), after tg `/datum/ai_controller` (`code/datums/ai/_ai_controller.dm`,
//! `basic_mobs/base_basic_controller.dm`) and `SSai_controllers`.
//!
//! An [`AiController`] holds the mob's behavior tree ([`bt`], built per tg controller type in
//! [`trees`]), its blackboard and its movement order ([`movement`]). Every
//! [`AI_TICK_SECS`] the ticker plans the controllers that are on (tg `SelectBehaviors` with the
//! real time since the controller's last tick as `seconds_per_tick`); movement steps every
//! game tick at the mob's speed.
//!
//! Status (tg `get_expected_ai_status`, `get_active_ai_status`): off while dead (unless
//! `CAN_ACT_WHILE_DEAD`), off the map or player-controlled; on in a station or shuttle area,
//! whoever is around; on with a living player within [`INTERESTING_DIST`] (tg
//! `has_nearby_client` over the spatial grid cells of `interesting_dist`); otherwise on-low with
//! `RUN_WHILE_UNWATCHED` (on with `ALWAYS_HIGH_PRIORITY`), else off. On-low controllers plan at
//! the same rate after the others, within a wall-time budget per fire (tg's low-priority
//! background ticker).

pub mod admin;
pub mod behaviors;
pub mod bt;
pub mod captivity;
pub mod fauna;
pub mod monkey;
pub mod movement;
pub mod objects;
#[cfg(test)]
mod tests;
pub mod trees;

use std::collections::HashMap;

use bevy::prelude::*;
use ss13_mapload::mobs::MobDef;
use ss13_mapload::{Areas, DmPower};
use ss13_shared::TilePos;

use crate::combat::CombatRng;
use crate::ghost::Ghost;
use crate::health::Stat;
use crate::server::PlayerMob;

/// `SSai_controllers` `wait`: 0.25 s.
pub const AI_TICK_SECS: f64 = 0.25;
/// `AI_DEFAULT_INTERESTING_DIST`.
pub const INTERESTING_DIST: u32 = 10;

/// Blackboard keys (tg `BB_*`) the ported trees use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// `BB_CURRENT_TARGET`.
    CurrentTarget,
    /// `BB_BASIC_MOB_FLEE_TARGET`.
    FleeTarget,
    /// `BB_FLEE_LOCATION`.
    FleeLocation,
    /// `BB_BASIC_MOB_STOP_FLEEING`.
    StopFleeing,
    /// `BB_BASIC_MOB_MELEE_COOLDOWN_TIMER`.
    MeleeCooldown,
    /// `BB_MOUSE_TARGET` (a cat's prey).
    MouseTarget,
    /// `BB_LOW_PRIORITY_HUNTING_TARGET` (a mouse's cable).
    LowPriorityHunting,
    /// `BB_MOUSE_WANTS_TO_EAT_CABLE`.
    WantsToEatCable,
    /// `BB_MOUSE_CABLE_HUNT_COOLDOWN`.
    CableHuntCooldown,
    /// `BB_CARP_MIGRATION_TARGET`, `BB_CARP_MIGRATION_PATH`.
    MigrationTarget,
    MigrationPath,
    /// `BB_BASIC_MOB_RETALIATE_LIST`.
    RetaliateList,
    /// Bots (`crate::bots::ai`): `BB_BEACON_TARGET`, `BB_PREVIOUS_BEACON_TARGET`,
    /// `BB_BOT_SUMMON_TARGET`, `BB_BOT_BEACON_COOLDOWN`, `BB_SALUTE_COOLDOWN`,
    /// `BB_TEMPORARY_IGNORE_LIST` (target -> until), `BB_PATIENT_IN_CRIT`,
    /// `BB_POST_CLEAN_COOLDOWN`, and the medbot's and firebot's announcement cooldowns.
    BeaconTarget,
    PreviousBeacon,
    SummonTarget,
    BeaconCooldown,
    SaluteCooldown,
    IgnoreList,
    PatientInCrit,
    PostCleanCooldown,
    AnnounceCooldown,
    /// `BB_MULEBOT_TRAVEL_TARGET` (the beacon a MULEbot drives to).
    TravelTarget,
    /// The hygienebot's `BB_WASH_FRUSTRATION` (a count in [`Value::Time`]) and
    /// `BB_TRASH_TALK_COOLDOWN`; the cleanbot's `BB_ACID_SPRAY_COOLDOWN`.
    WashFrustration,
    TrashTalkCooldown,
    AcidSprayCooldown,
    /// The honkbot's `BB_CLOWN_FRIEND`, the vibebot's `BB_VIBEBOT_PARTY_TARGET`.
    FriendTarget,
    /// The honkbot's `BB_SLIPPERY_TARGET` (a banana peel or soap) and `BB_SLIP_TARGET` (who it
    /// drags onto it).
    SlipperyTarget,
    SlipTarget,
    /// `BB_TEMPORARILY_IGNORE_FACTION`: the basic targeting strategy skips its faction check.
    IgnoreFaction,
    /// `BB_TARGET_FOOD`, `BB_NEXT_FOOD_EAT` (`find_food`, `move_to_and_eat`).
    TargetFood,
    NextFoodEat,
    /// Robot customers (`crate::restaurant`): `BB_CUSTOMER_MY_SEAT`, `BB_CUSTOMER_EXIT_PORTAL`.
    CustomerSeat,
    CustomerExit,
    /// `BB_ACTIVE_PET_COMMAND` ([`Value::Pet`]) and `BB_CURRENT_PET_TARGET`
    /// (`crate::mobs::pets`).
    ActivePetCommand,
    PetTarget,
    /// `BB_BASIC_MOB_TIP_REACTING`, `BB_BASIC_MOB_TIPPER` (`crate::mobs::farm`).
    TipReacting,
    Tipper,
    /// `BB_BREED_READY`, `BB_BABIES_TARGET`, `BB_PARTNER_SEARCH_TIMEOUT`, `BB_FUCKS`.
    BreedReady,
    BabiesTarget,
    PartnerSearchTimeout,
    WantsToBreed,
    /// The turtle's `BB_TURTLE_HEADBUTT_VICTIM`, `BB_TURTLE_HEADBUTT_COOLDOWN`,
    /// `BB_TURTLE_FLORA_TARGET`, `BB_TURTLE_FLORA_COOLDOWN`.
    HeadbuttVictim,
    HeadbuttCooldown,
    FloraTarget,
    FloraCooldown,
    /// `BB_HIVE_PARTNER`, `BB_MACHINE_TARGET` (`crate::mobs::hivebots`).
    HivePartner,
    MachineTarget,
    /// `ai_target_timer`'s `BB_BASIC_MOB_HAS_TARGET_TIME`: since when ([`Value::Time`]) the
    /// target in `TargetTimerOf` has been the current one (`crate::mobs::lavaland::ai`).
    TargetTimer,
    TargetTimerOf,
    /// A trader's `BB_SHOP_SPOT` (`crate::mobs::trader`).
    ShopSpot,
    /// Monkeys ([`monkey`]): `BB_MONKEY_ENEMIES` (mob -> hatred in [`Value::Attackers`]),
    /// `BB_MONKEY_PICKUPTARGET`, `BB_MONKEY_AGGRESSIVE`, `BB_MONKEY_BLACKLISTITEMS`.
    MonkeyEnemies,
    MonkeyPickup,
    MonkeyAggressive,
    MonkeyBlacklist,
    /// Risen vendors ([`objects`]): `BB_VENDING_TILT_COOLDOWN`, `BB_VENDING_UNTILT_COOLDOWN`,
    /// `BB_VENDING_LAST_HIT_SUCCESSFUL`.
    VendingTiltCooldown,
    VendingUntiltCooldown,
    VendingLastHit,
    /// The bee's `BB_TARGET_HYDRO` (`crate::mobs::bees`).
    TargetHydro,
    /// The bee's `BB_TARGET_HOME` (a habitable apiary it flies to) and `BB_CURRENT_HOME` while
    /// it wants into its home (`BB_WANTS_TO_TRANSITION_HIVE`).
    TargetHome,
    CurrentHome,
    /// The cult pet's `BB_FRIENDLY_CULTIST`, `BB_OCCUPIED_RUNE`, `BB_NEARBY_RUNE`,
    /// `BB_DEAD_CULTIST` (`crate::mobs::cult_pets`).
    FriendlyCultist,
    OccupiedRune,
    NearbyRune,
    DeadCultist,
    /// Vermin (`crate::mobs::vermin`): `BB_ROACH_HUNT_COOLDOWN`, `BB_CURRENT_HUNTING_TARGET`
    /// (a mouse's cheese), `BB_MOUSE_CHEESE_HUNT_COOLDOWN`, `BB_SWIM_ALTERNATE_TURF` (a
    /// [`Value::Tile`]) and `BB_KEY_SWIMMER_COOLDOWN`.
    RoachHuntCooldown,
    CurrentHunting,
    CheeseHuntCooldown,
    SwimTurf,
    SwimCooldown,
    /// `BB_BASIC_MOB_ESCAPE_TARGET`: what holds the pawn ([`captivity`]).
    EscapeTarget,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Entity(Entity),
    Tile(TilePos),
    Bool(bool),
    /// Game time, seconds.
    Time(f64),
    Tiles(Vec<TilePos>),
    /// Attacker -> game time of its last attack.
    Attackers(Vec<(Entity, f64)>),
    /// A pet command (`BB_ACTIVE_PET_COMMAND`).
    Pet(crate::mobs::pets::PetCommand),
}

/// tg `blackboard`.
#[derive(Debug, Default, Clone)]
pub struct Blackboard(pub HashMap<Key, Value>);

impl Blackboard {
    pub fn get(&self, key: Key) -> Option<&Value> {
        self.0.get(&key)
    }

    pub fn set(&mut self, key: Key, value: Value) {
        self.0.insert(key, value);
    }

    pub fn clear(&mut self, key: Key) {
        self.0.remove(&key);
    }

    pub fn entity(&self, key: Key) -> Option<Entity> {
        match self.0.get(&key) {
            Some(Value::Entity(e)) => Some(*e),
            _ => None,
        }
    }

    pub fn time(&self, key: Key) -> Option<f64> {
        match self.0.get(&key) {
            Some(Value::Time(t)) => Some(*t),
            _ => None,
        }
    }
}

/// What one controller tick works with.
pub struct AiCtx<'w> {
    pub world: &'w mut World,
    pub pawn: Entity,
    pub bb: &'w mut Blackboard,
    pub movement: &'w mut movement::AiMovement,
    pub now: f64,
    /// tg `seconds_per_tick` of this tick.
    pub spt: f64,
    pub rng: CombatRng,
    /// tg `active_execution_index`.
    pub active: u32,
    /// tg `cancelled_during_tick`.
    pub cancelled: bool,
}

impl AiCtx<'_> {
    /// tg `blackboard_key_exists`: a living entity, a non-empty list, a true or set value.
    pub fn truthy(&self, key: Key) -> bool {
        match self.bb.get(key) {
            None => false,
            Some(Value::Entity(e)) => self.world.get_entity(*e).is_ok(),
            Some(Value::Bool(b)) => *b,
            Some(Value::Tiles(t)) => !t.is_empty(),
            Some(Value::Attackers(a)) => !a.is_empty(),
            Some(Value::Tile(_) | Value::Time(_) | Value::Pet(_)) => true,
        }
    }

    /// DM `prob(percent)`.
    pub fn prob(&mut self, percent: f32) -> bool {
        self.rng.chance(percent)
    }

    /// tg `SPT_PROB(percent_per_second, seconds_per_tick)`.
    pub fn spt_prob(&mut self, percent_per_second: f64) -> bool {
        let rate = 1.0 - (1.0 - percent_per_second / 100.0).powf(self.spt);
        self.rng.chance((rate * 100.0) as f32)
    }

    /// A target key's position: an entity's tile or a stored tile.
    pub fn target_pos(&self, key: Key) -> Option<TilePos> {
        match self.bb.get(key)? {
            Value::Entity(e) => self.world.get::<TilePos>(*e).copied(),
            Value::Tile(t) => Some(*t),
            _ => None,
        }
    }

    pub fn pawn_pos(&self) -> Option<TilePos> {
        self.world.get::<TilePos>(self.pawn).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AiStatus {
    On,
    /// tg `AI_STATUS_ON_LOW`.
    OnLow,
    #[default]
    Off,
}

/// tg `ai_traits`: `STOP_MOVING_WHEN_PULLED`, `RUN_WHILE_UNWATCHED` (on wherever it is).
pub const STOP_MOVING_WHEN_PULLED: u32 = 1 << 0;
pub const RUN_WHILE_UNWATCHED: u32 = 1 << 1;
/// tg `ALWAYS_HIGH_PRIORITY`, `CAN_ACT_WHILE_DEAD`.
pub const ALWAYS_HIGH_PRIORITY: u32 = 1 << 2;
pub const CAN_ACT_WHILE_DEAD: u32 = 1 << 3;
/// tg `PAUSE_DURING_DO_AFTER`, `CAN_ACT_WHILE_GRABBED`, `CAN_ACT_IN_STASIS`.
pub const PAUSE_DURING_DO_AFTER: u32 = 1 << 4;
pub const CAN_ACT_WHILE_GRABBED: u32 = 1 << 5;
pub const CAN_ACT_IN_STASIS: u32 = 1 << 6;
/// tg `DEFAULT_AI_FLAGS`, the base `/datum/ai_controller` `ai_traits`.
pub const DEFAULT_AI_FLAGS: u32 = PAUSE_DURING_DO_AFTER | CAN_ACT_WHILE_GRABBED;

/// The run-gating bits of a DM `ai_traits` value (`PAUSE_DURING_DO_AFTER` 4,
/// `CAN_ACT_IN_STASIS` 8, `CAN_ACT_WHILE_GRABBED` 16) as [`AiController::traits`].
pub fn gating_traits(dm: u32) -> u32 {
    let mut traits = 0;
    if dm & (1 << 2) != 0 {
        traits |= PAUSE_DURING_DO_AFTER;
    }
    if dm & (1 << 3) != 0 {
        traits |= CAN_ACT_IN_STASIS;
    }
    if dm & (1 << 4) != 0 {
        traits |= CAN_ACT_WHILE_GRABBED;
    }
    traits
}

/// tg `/datum/ai_controller` on a mob.
#[derive(Component, Default)]
pub struct AiController {
    /// The tg controller type.
    pub kind: String,
    pub tree: bt::Tree,
    pub bb: Blackboard,
    pub movement: movement::AiMovement,
    pub status: AiStatus,
    /// Game time of the last planning tick (0: none since it turned on).
    pub last_tick: f64,
    pub traits: u32,
    /// tg `ai_retaliate` on the mob ([`Retaliates`]).
    pub retaliates: bool,
    /// tg `cancel_current_plan` asked from outside (a bot's reset): done before the next tick.
    pub cancel: bool,
    active: u32,
}

impl AiController {
    /// The controller of a mob's `ai_controller` type, when [`trees`] has it.
    pub fn for_mob(def: &MobDef) -> Option<Self> {
        let built = trees::build(&def.ai_controller, def)?;
        Some(Self {
            kind: def.ai_controller.clone(),
            tree: bt::Tree::new(built.roots),
            bb: Blackboard(built.blackboard.into_iter().collect()),
            movement: movement::AiMovement::default(),
            status: AiStatus::Off,
            last_tick: 0.0,
            traits: built.traits | gating_traits(def.ai_traits),
            retaliates: built.retaliates,
            cancel: false,
            active: 0,
        })
    }
}

/// tg `TRAIT_AI_PAUSED` (a ridden mount, `crate::mobs::riding`): the controller stays off.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct AiPaused;

/// Mobs that remember who hurt them (tg `/datum/element/ai_retaliate`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Retaliates;

/// tg `ai_retaliate` `on_attacked`: the attacker goes into `BB_BASIC_MOB_RETALIATE_LIST`.
/// Also tg `ai_flee_while_injured` (carp): `BB_BASIC_MOB_STOP_FLEEING` follows the health.
pub fn record_attacker(world: &mut World, victim: Entity, attacker: Entity) {
    crate::restaurant::on_attacked(world, victim, attacker);
    crate::mobs::pets::on_attacked(world, victim, attacker);
    crate::mobs::lavaland::on_attacked(world, victim, attacker);
    crate::mobs::illusion::on_attacked(world, victim);
    crate::mobs::farm::on_attacked(world, victim);
    monkey::on_attacked(world, victim, attacker);
    let now = world.resource::<Time>().elapsed_secs_f64();
    let health = world.get::<crate::health::Health>(victim).cloned();
    let retaliates = world.get::<Retaliates>(victim).is_some();
    let Some(mut controller) = world.get_mut::<AiController>(victim) else {
        return;
    };
    if retaliates && victim != attacker {
        let mut list = match controller.bb.get(Key::RetaliateList) {
            Some(Value::Attackers(list)) => list.clone(),
            _ => Vec::new(),
        };
        list.retain(|(e, _)| *e != attacker);
        list.push((attacker, now));
        controller
            .bb
            .set(Key::RetaliateList, Value::Attackers(list));
    }
    if let Some(health) = health {
        flee_while_injured(&mut controller, &health);
    }
}

/// tg `ai_flee_while_injured` (`stop_fleeing_at` 1, `start_fleeing_below` 0.5) on a controller
/// whose mob has the element: its tree starts with `BB_BASIC_MOB_STOP_FLEEING` set
/// ([`trees::Built::blackboard`]; carp, pigs, ponies, penguins).
pub fn flee_while_injured(controller: &mut AiController, health: &crate::health::Health) {
    let Some(Value::Bool(stop)) = controller.bb.get(Key::StopFleeing).cloned() else {
        return;
    };
    let fraction = health.health() / health.max;
    if stop && fraction <= 0.5 {
        controller.bb.set(Key::StopFleeing, Value::Bool(false));
    } else if !stop && fraction >= 1.0 {
        controller.bb.set(Key::StopFleeing, Value::Bool(true));
    }
}

#[derive(Resource, Default)]
struct AiClock {
    elapsed: f64,
}

/// Live count of the last planning pass (dev logs and tests).
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct AiStats {
    pub controllers: usize,
    pub on: usize,
    /// Controllers ticked over the server's life.
    pub ticked: u64,
    /// Planning passes run and their total wall time (dev logs, the MetaStation measurement).
    pub passes: u64,
    pub pass_nanos: u64,
}

pub(super) fn build(app: &mut App) {
    app.init_resource::<AiClock>()
        .init_resource::<AiStats>()
        .init_resource::<LowPriorityRun>()
        .add_systems(
            Update,
            // After the tick's damage and moves: steps are taken at the next `Movement`.
            (plan, movement::step_movers)
                .chain()
                .after(crate::health::HealthSystems),
        );
}

/// `SSai_controllers` `fire`: statuses, then a planning tick of every controller that is on;
/// then `SSlow_priority_ai_controllers` (`SS_BACKGROUND`): the on-low ones within
/// [`LOW_PRIORITY_BUDGET`] of wall time, the rest of the pass resumed at the next fire (tg
/// `currentrun` with `MC_TICK_CHECK`).
// Cost: every 0.25 s, per controller one status check (a few component reads and a look at the
// players in its 3x3 spatial cells) and, when on, one tree walk (tens of nodes, a vision scan of
// ~19x19 tiles at most once a second per targeting leaf). Off controllers cost the status
// check only.
fn plan(world: &mut World) {
    let delta = world.resource::<Time>().delta_secs_f64();
    {
        let mut clock = world.resource_mut::<AiClock>();
        clock.elapsed += delta;
        if clock.elapsed < AI_TICK_SECS {
            return;
        }
        clock.elapsed %= AI_TICK_SECS;
    }
    let started = bevy::platform::time::Instant::now();
    let now = world.resource::<Time>().elapsed_secs_f64();
    // Living players by spatial cell, for the status rules.
    let players: Vec<TilePos> = world
        .query_filtered::<(&TilePos, Option<&Stat>), (With<PlayerMob>, Without<Ghost>)>()
        .iter(world)
        .filter(|(_, s)| s.is_none_or(|s| *s != Stat::Dead))
        .map(|(p, _)| *p)
        .collect();
    let players = PlayerCells::new(&players);
    let mobs: Vec<Entity> = world
        .query_filtered::<Entity, With<AiController>>()
        .iter(world)
        .collect();
    let previous = *world.resource::<AiStats>();
    let mut stats = AiStats {
        controllers: mobs.len(),
        ticked: previous.ticked,
        passes: previous.passes + 1,
        ..default()
    };
    let mut on_low = Vec::new();
    for mob in mobs {
        // Eaten or gone earlier in this pass.
        if world.get_entity(mob).is_err() {
            continue;
        }
        let status = expected_status(world, mob, &players);
        let Some(current) = world.get::<AiController>(mob).map(|c| c.status) else {
            continue;
        };
        if status == AiStatus::Off && current == AiStatus::Off {
            continue;
        }
        let mut controller = take_controller(world, mob);
        if status != controller.status {
            controller.status = status;
            controller.last_tick = 0.0;
            if status == AiStatus::Off {
                // tg `set_ai_status(AI_STATUS_OFF)` cancels the plan.
                with_ctx(world, mob, &mut controller, now, 0.0, |tree, ctx| {
                    tree.reset(ctx)
                });
                controller.movement.stop();
            }
        }
        if std::mem::take(&mut controller.cancel) {
            with_ctx(world, mob, &mut controller, now, 0.0, |tree, ctx| {
                tree.reset(ctx)
            });
        }
        match controller.status {
            AiStatus::On => tick_controller(world, mob, &mut controller, now, &mut stats),
            AiStatus::OnLow => on_low.push(mob),
            AiStatus::Off => {}
        }
        put_controller(world, mob, controller);
    }
    // The low-priority ticker: a new pass copies the on-low list, an unfinished one goes on.
    let mut run = std::mem::take(&mut world.resource_mut::<LowPriorityRun>().0);
    if run.is_empty() {
        run = on_low;
        run.reverse();
    }
    let low_started = bevy::platform::time::Instant::now();
    while let Some(mob) = run.pop() {
        let still_low = world
            .get::<AiController>(mob)
            .is_some_and(|c| c.status == AiStatus::OnLow);
        if !still_low {
            continue;
        }
        let mut controller = take_controller(world, mob);
        tick_controller(world, mob, &mut controller, now, &mut stats);
        put_controller(world, mob, controller);
        if low_started.elapsed() >= LOW_PRIORITY_BUDGET {
            break;
        }
    }
    world.resource_mut::<LowPriorityRun>().0 = run;
    stats.pass_nanos = previous.pass_nanos + started.elapsed().as_nanos() as u64;
    world.insert_resource(stats);
}

/// Wall time per fire of the low-priority ticker (tg's background subsystems run in what the
/// tick has left).
const LOW_PRIORITY_BUDGET: std::time::Duration = std::time::Duration::from_millis(2);

/// The low-priority ticker's `currentrun`, popped from the back.
#[derive(Resource, Default)]
struct LowPriorityRun(Vec<Entity>);

/// The tree and blackboard move out of the component while it plans, so behaviors get the
/// world (no archetype move: the component stays).
fn take_controller(world: &mut World, mob: Entity) -> AiController {
    let mut c = world
        .get_mut::<AiController>(mob)
        .expect("checked by the caller");
    AiController {
        kind: std::mem::take(&mut c.kind),
        tree: std::mem::take(&mut c.tree),
        bb: std::mem::take(&mut c.bb),
        movement: std::mem::take(&mut c.movement),
        ..*c
    }
}

fn put_controller(world: &mut World, mob: Entity, mut controller: AiController) {
    if let Some(mut c) = world.get_mut::<AiController>(mob) {
        // Traits may change while planning only through the blackboard owner (events set
        // them between passes), so the component's own are kept.
        controller.traits = c.traits;
        *c = controller;
    }
}

/// tg `SelectBehaviors` with the real time since the controller's last tick.
fn tick_controller(
    world: &mut World,
    mob: Entity,
    controller: &mut AiController,
    now: f64,
    stats: &mut AiStats,
) {
    // tg pauses a controller while its pawn is in a `do_after` (a bot's task), keeping its
    // plan (`AI_PREVENT_CANCEL_ACTIONS`). Lavaland mobs' abilities hold them still the same
    // way (`PAUSE_DURING_DO_AFTER`).
    let in_do_after = controller.traits & PAUSE_DURING_DO_AFTER != 0
        && world.get::<crate::tools::DoAfter>(mob).is_some();
    if in_do_after
        || crate::bots::busy(world, mob)
        || crate::mobs::lavaland::busy(world, mob)
        || crate::mobs::jungle::busy(world, mob)
    {
        return;
    }
    stats.on += 1;
    stats.ticked += 1;
    let spt = if controller.last_tick > 0.0 {
        now - controller.last_tick
    } else {
        AI_TICK_SECS
    };
    controller.last_tick = now;
    with_ctx(world, mob, controller, now, spt, |tree, ctx| tree.tick(ctx));
}

/// Living players by spatial cell of [`INTERESTING_DIST`] tiles (tg `has_nearby_client` over
/// the spatial grid cells): a controller looks at its own cell and the eight around it.
pub struct PlayerCells(HashMap<(u16, i32, i32), Vec<TilePos>>);

impl PlayerCells {
    pub fn new(players: &[TilePos]) -> Self {
        let mut cells: HashMap<(u16, i32, i32), Vec<TilePos>> = HashMap::new();
        for &p in players {
            cells.entry(Self::cell(p)).or_default().push(p);
        }
        Self(cells)
    }

    fn cell(p: TilePos) -> (u16, i32, i32) {
        let size = INTERESTING_DIST as i32;
        (p.z, p.x.div_euclid(size), p.y.div_euclid(size))
    }

    fn near(&self, pos: TilePos) -> bool {
        let (z, cx, cy) = Self::cell(pos);
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                self.0.get(&(z, cx + dx, cy + dy)).is_some_and(|ps| {
                    ps.iter()
                        .any(|p| p.chebyshev(pos).is_some_and(|d| d <= INTERESTING_DIST))
                })
            })
        })
    }
}

fn with_ctx(
    world: &mut World,
    pawn: Entity,
    controller: &mut AiController,
    now: f64,
    spt: f64,
    f: impl FnOnce(&mut bt::Tree, &mut AiCtx),
) {
    let rng = CombatRng(world.resource::<CombatRng>().0);
    let AiController {
        tree,
        bb,
        movement,
        active,
        ..
    } = controller;
    let mut ctx = AiCtx {
        world,
        pawn,
        bb,
        movement,
        now,
        spt,
        rng,
        active: *active,
        cancelled: false,
    };
    f(tree, &mut ctx);
    *active = ctx.active;
    let rng = ctx.rng.0;
    world.resource_mut::<CombatRng>().0 = rng;
}

/// tg basic controller `get_able_to_run`: `INCAPACITATED_IGNORING(pawn, ignored)`, where
/// `incapacitated` is the status effects' (stun, paralysis, knockout, stamcrit), restraints,
/// an aggressive grab on the pawn and stasis; the last two are ignored per
/// `CAN_ACT_WHILE_GRABBED` / `CAN_ACT_IN_STASIS`. The monkey controller also ignores
/// restraints (tg `/datum/ai_controller/monkey/get_able_to_run`).
fn incapacitated(e: EntityRef<'_>, traits: u32) -> bool {
    let monkey = e
        .get::<AiController>()
        .is_some_and(|c| ss13_mapload::fidelity::is_under(&c.kind, monkey::MONKEY));
    e.get::<crate::status_effects::StatusEffects>()
        .is_some_and(|s| s.incapacitated())
        || (!monkey
            && e.get::<crate::status_effects::Incapacitation>()
                .is_some_and(|i| i.restrained))
        || (traits & CAN_ACT_WHILE_GRABBED == 0
            && e.get::<crate::pull::Chokehold>()
                .is_some_and(|c| c.0 >= crate::pull::GrabState::Aggressive))
        || (traits & CAN_ACT_IN_STASIS == 0 && in_stasis(e))
}

/// `TRAIT_STASIS`: a stasis bed, or a slime's stasis (in a xenobiology console's storage or
/// BZ).
fn in_stasis(e: EntityRef<'_>) -> bool {
    e.contains::<crate::medical::stasis::InStasis>()
        || e.get::<crate::science::xenobio::Slime>()
            .is_some_and(|s| s.stasis)
}

/// tg `get_expected_ai_status` (see the module docs).
fn expected_status(world: &World, mob: Entity, players: &PlayerCells) -> AiStatus {
    let e = world.entity(mob);
    let Some(&pos) = e.get::<TilePos>() else {
        return AiStatus::Off;
    };
    let traits = e.get::<AiController>().map_or(0, |c| c.traits);
    let dead = e.get::<Stat>().is_some_and(|s| *s != Stat::Conscious);
    // Inside a container only `escape_captivity` acts: a tree without it would walk and fight
    // from in there, where tg's sees and reaches nothing.
    // A bot that is off cannot run (`/datum/ai_controller/basic_controller/bot/get_able_to_run`).
    let escapes = e.get::<AiController>().is_some_and(|c| c.tree.escapes);
    if e.contains::<PlayerMob>()
        || e.contains::<AiPaused>()
        || (dead && traits & CAN_ACT_WHILE_DEAD == 0)
        || (e.contains::<crate::closets::InCloset>() && !escapes)
        || e.get::<crate::bots::Bot>().is_some_and(|b| !b.on())
        || incapacitated(e, traits)
    {
        return AiStatus::Off;
    }
    let station = world
        .get_resource::<Areas>()
        .and_then(|a| a.area_at(pos))
        .and_then(|area| world.get::<DmPower>(area))
        .is_some_and(|p| {
            ss13_mapload::fidelity::is_under(&p.path, "/area/station")
                || ss13_mapload::fidelity::is_under(&p.path, "/area/shuttle")
        });
    if station || players.near(pos) {
        return AiStatus::On;
    }
    if traits & RUN_WHILE_UNWATCHED != 0 {
        if traits & ALWAYS_HIGH_PRIORITY != 0 {
            return AiStatus::On;
        }
        return AiStatus::OnLow;
    }
    AiStatus::Off
}
