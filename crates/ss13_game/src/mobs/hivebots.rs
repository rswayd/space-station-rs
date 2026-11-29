//! Hivebots (server), after tg `space_fauna/hivebot/`. Their bullets are `crate::mobs::ranged`'s,
//! their trees `crate::mobs::ai::trees` (`hivebot`), with the leaves here ([`HiveLeaf`]).
//!
//! - `appearance_on_aggro`: a living hivebot with a current target wears its
//!   `<icon_state>_attack` overlay.
//! - `death`: three cardinal sparks and robot debris (`death_drops`) before `DEL_ON_DEATH`.
//! - Now and then (10% a target search) a hivebot picks another living hivebot it sees within 10,
//!   goes next to it and says a random four-bit string (`relay_to_hive_partner`).
//! - The mechanic (`early_melee_attack`): its blow on a machine below full integrity restores it,
//!   on a hurt hivebot fully heals it, with sparks, then 50 s of recharge. Its AI goes to repair
//!   damaged machines it sees within 10. Its player has "Foam wall" (2 min): metal foam on its
//!   own tile when nothing dense but mobs is there.
//! - A player's hivebot bites (a mechanic repairs) what is next to it and shoots what it clicks
//!   farther away, if it shoots.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_mapload::{DmObj, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{IconStateId, TilePos};
use ss13_tgui::server::{UiActed, UiSystems};
use ss13_world::SpatialIndex;

use super::BasicMob;
use super::ai::behaviors::{DELAY_FAIL, DELAY_SUCCEED, FAIL, Perform, SUCCEED, can_see};
use super::ai::{AiController, AiCtx, Key, Value};
use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::combat::NextMove;
use crate::health::{Health, Stat};
use crate::obj_damage::Integrity;
use crate::server::PlayerMob;
use crate::tools::{now, tell_mob};

const HIVEBOT: &str = "/mob/living/basic/hivebot";
const MECHANIC: &str = "/mob/living/basic/hivebot/mechanic";
const MACHINERY: &str = "/obj/machinery";
const ROBOT_DEBRIS: &str = "/obj/effect/decal/cleanable/blood/gibs/robot_debris";
/// `repair_cooldown`, the foam wall's `cooldown_time`.
const REPAIR_COOLDOWN: f64 = 50.0;
const FOAM_COOLDOWN: f64 = 120.0;
/// The `update_interaction_target` leaves: `vision_range`, `time_between_perform`.
const VISION: u32 = 10;
const SEARCH_COOLDOWN: f64 = 2.0;
/// `relay_message` `length_of_message`.
const MESSAGE_BITS: usize = 4;
const FOAM_ID: &str = "hivebot:foam_wall";
const EFFECTS_DMI: &str = "icons/effects/effects.dmi";
const BACKGROUNDS_DMI: &str = "icons/mob/actions/backgrounds.dmi";

/// A hivebot; `aggro`: its attack overlay is on.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Hivebot {
    aggro: bool,
}

/// The hivebot mechanic's `repair_cooldown` and foam wall cooldown.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Mechanic {
    repair_ready: f64,
    foam_ready: f64,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            hive_clicks
                .after(crate::click::ResolveClicks)
                .before(crate::health::HealthSystems),
            (aggro_looks, logins).after(crate::health::HealthSystems),
        ),
    )
    .add_systems(Update, trigger_buttons.in_set(UiSystems::Handle));
}

pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    if !is_under(&def.path, HIVEBOT) {
        return;
    }
    world.entity_mut(mob).insert(Hivebot::default());
    if is_under(&def.path, MECHANIC) {
        world.entity_mut(mob).insert(Mechanic::default());
    }
}

/// `hivebot/death`: `do_sparks(3, cardinal_only = TRUE)`, then the `death_drops` debris.
pub(super) fn on_death(world: &mut World, mob: Entity, pos: TilePos) {
    if world.get::<Hivebot>(mob).is_none() {
        return;
    }
    crate::effects::particles::do_sparks(world, 3, true, pos);
    crate::construction::spawn_obj(world, ROBOT_DEBRIS, pos);
}

/// The `appearance_on_aggro` overlay of a hivebot; `None` for every other mob.
pub fn overlays(world: &World, mob: Entity, dead: bool) -> Option<Vec<IconStateId>> {
    let bot = world.get::<Hivebot>(mob)?;
    let basic = world.get::<BasicMob>(mob)?;
    if !bot.aggro || dead {
        return Some(Vec::new());
    }
    // A hivebot's `icon_living` is its `initial(icon_state)`.
    let state = format!("{}_attack", basic.def.icon_living);
    Some(
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(&basic.def.icon, &state))
            .into_iter()
            .collect(),
    )
}

/// `COMSIG_AI_BLACKBOARD_KEY_SET/CLEARED(BB_CURRENT_TARGET)` and death: the overlay follows.
// Cost: per tick, per hivebot one blackboard lookup; the look is rebuilt only on a change.
fn aggro_looks(world: &mut World) {
    let bots: Vec<(Entity, bool, Option<Entity>)> = world
        .query::<(Entity, &Hivebot, Option<&AiController>, &Stat)>()
        .iter(world)
        .map(|(e, h, c, s)| {
            let target = c
                .and_then(|c| c.bb.entity(Key::CurrentTarget))
                .filter(|_| *s != Stat::Dead);
            (e, h.aggro, target)
        })
        .collect();
    for (bot, was, target) in bots {
        let aggro = target.is_some_and(|t| world.get_entity(t).is_ok());
        if aggro != was {
            world.entity_mut(bot).insert(Hivebot { aggro });
            super::set_look(world, bot, false);
        }
    }
}

/// A player's hivebot clicking: `UnarmedAttack` next to it (the mechanic's
/// `early_melee_attack` first), `RangedAttack` farther.
fn hive_clicks(world: &mut World, mut clicks: Local<MessageCursor<crate::click::ClickResolved>>) {
    let clicks: Vec<crate::click::ClickResolved> = clicks
        .read(world.resource::<Messages<crate::click::ClickResolved>>())
        .copied()
        .collect();
    for click in clicks {
        let (bot, target) = (click.mob, click.target);
        if world.get::<Hivebot>(bot).is_none()
            || bot == target
            || click.modifiers.right
            || world.get::<Stat>(bot) != Some(&Stat::Conscious)
        {
            continue;
        }
        let adjacent =
            world
                .resource::<SpatialIndex>()
                .adjacent(click.mob_pos, click.target_pos, |e| e == target);
        if !adjacent {
            if world.get::<super::ranged::RangedAttacks>(bot).is_some() {
                super::ranged::player_fire(world, bot, target, click.target_pos);
            }
            continue;
        }
        if world.get::<Mechanic>(bot).is_some() && early_melee(world, bot, target) {
            continue;
        }
        if world.get::<Health>(target).is_some() {
            super::defense::melee_attack(world, bot, target);
        }
    }
}

/// `mechanic/early_melee_attack`: a machine or a hivebot is repaired instead of hit
/// (`BASIC_MOB_END_ATTACK_CHAIN_COOLDOWN`). False when it is neither.
fn early_melee(world: &mut World, bot: Entity, target: Entity) -> bool {
    let t = now(world);
    if world.get::<NextMove>(bot).is_some_and(|n| t < n.0) {
        return true;
    }
    let machine = world
        .get::<DmObj>(target)
        .is_some_and(|o| is_under(&o.path, MACHINERY));
    if machine {
        repair_machine(world, bot, target);
    } else if world.get::<Hivebot>(target).is_some() {
        repair_hivebot(world, bot, target);
    } else {
        return false;
    }
    let cooldown = world
        .get::<BasicMob>(bot)
        .map_or(0.0, |b| f64::from(b.def.melee_attack_cooldown) / 10.0);
    world.entity_mut(bot).insert(NextMove(t + cooldown));
    true
}

/// `get_integrity()` and `max_integrity` of a machine (full without integrity tracking).
fn integrity(world: &World, machine: Entity) -> (f32, f32) {
    let max = world.get::<DmObj>(machine).map_or(0.0, |o| o.max_integrity);
    let current = world.get::<Integrity>(machine).map_or(max, |i| i.current);
    (current, max)
}

/// The cooldown check of the repairs: false (and a balloon) while recharging.
fn ready(world: &mut World, bot: Entity) -> bool {
    let t = now(world);
    if world
        .get::<Mechanic>(bot)
        .is_some_and(|m| t < m.repair_ready)
    {
        crate::balloon::balloon_alert(world, bot, bot, "recharging!");
        return false;
    }
    true
}

fn repaired(world: &mut World, bot: Entity, fixed: Entity) {
    if let Some(&pos) = world.get::<TilePos>(fixed) {
        crate::effects::particles::do_sparks(world, 3, true, pos);
    }
    tell_mob(world, bot, Span::Warning, "Repairs complete!");
    let t = now(world);
    if let Some(mut m) = world.get_mut::<Mechanic>(bot) {
        m.repair_ready = t + REPAIR_COOLDOWN;
    }
}

/// `mechanic/repair_machine`: `repair_damage` to full (`atom_fix` past `integrity_failure`).
pub fn repair_machine(world: &mut World, bot: Entity, machine: Entity) {
    let (current, max) = integrity(world, machine);
    if current >= max {
        tell_mob(
            world,
            bot,
            Span::Warning,
            "Diagnostics indicate that this machine is at peak integrity.",
        );
        return;
    }
    if !ready(world, bot) {
        return;
    }
    let failure = world
        .get::<DmObj>(machine)
        .map_or(0.0, |o| o.integrity_failure);
    if let Some(mut i) = world.get_mut::<Integrity>(machine) {
        i.current = max;
        if failure > 0.0 && max > failure * max {
            i.broken = false;
        }
    }
    repaired(world, bot, machine);
}

/// `mechanic/repair_hivebot`: `revive(HEAL_ALL)`.
fn repair_hivebot(world: &mut World, bot: Entity, target: Entity) {
    if world
        .get::<Health>(target)
        .is_none_or(|h| h.health() >= h.max)
    {
        tell_mob(
            world,
            bot,
            Span::Warning,
            "Diagnostics indicate that this unit is at peak integrity.",
        );
        return;
    }
    if !ready(world, bot) {
        return;
    }
    crate::spells::effects::full_heal(world, target);
    repaired(world, bot, target);
}

// ---------------------------------------------------------------------------------------------
// AI

/// The hivebot controllers' own leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HiveLeaf {
    /// `update_interaction_target` of `BB_MACHINE_TARGET` (`oview_single_type/machine`,
    /// `damaged_machine`).
    AcquireDamagedMachine,
    /// `hunt_target/repair_machines` (`always_reset_target`).
    RepairMachine,
    /// `update_interaction_target` of `BB_HIVE_PARTNER` (`oview_single_type/hivebot`,
    /// `living_not_dead`).
    AcquirePartner,
    /// `relay_message` to `BB_HIVE_PARTNER`.
    RelayMessage,
}

impl HiveLeaf {
    /// tg `time_between_perform`.
    pub fn cooldown(self) -> f64 {
        match self {
            Self::AcquireDamagedMachine | Self::AcquirePartner => SEARCH_COOLDOWN,
            _ => 0.0,
        }
    }

    pub fn perform(self, ctx: &mut AiCtx) -> Perform {
        match self {
            Self::AcquireDamagedMachine => acquire(ctx, Key::MachineTarget, damaged_machine),
            Self::AcquirePartner => acquire(ctx, Key::HivePartner, living_hivebot),
            Self::RepairMachine => {
                let Some(machine) = ctx.bb.entity(Key::MachineTarget) else {
                    return FAIL;
                };
                let (Some(from), Some(&to)) = (ctx.pawn_pos(), ctx.world.get::<TilePos>(machine))
                else {
                    return FAIL;
                };
                if from.chebyshev(to).is_none_or(|d| d > 1) {
                    return FAIL;
                }
                repair_machine(ctx.world, ctx.pawn, machine);
                SUCCEED
            }
            Self::RelayMessage => {
                if ctx
                    .bb
                    .entity(Key::HivePartner)
                    .is_none_or(|p| ctx.world.get_entity(p).is_err())
                {
                    return DELAY_FAIL;
                }
                let bits: String = (0..MESSAGE_BITS)
                    .map(|_| if ctx.prob(50.0) { '1' } else { '0' })
                    .collect();
                super::ai::behaviors::say(ctx, &bits);
                DELAY_SUCCEED
            }
        }
    }

    pub fn finish(self, ctx: &mut AiCtx) {
        if self == Self::RepairMachine {
            ctx.bb.clear(Key::MachineTarget);
        }
    }
}

/// `damaged_machine/is_valid_target`.
fn damaged_machine(world: &World, e: Entity) -> bool {
    world.get::<Integrity>(e).is_some()
        && world
            .get::<DmObj>(e)
            .is_some_and(|o| is_under(&o.path, MACHINERY))
        && {
            let (current, max) = integrity(world, e);
            current < max
        }
}

/// `oview_single_type/hivebot` + `living_not_dead`.
fn living_hivebot(world: &World, e: Entity) -> bool {
    world.get::<Hivebot>(e).is_some() && world.get::<Stat>(e).is_some_and(|s| *s != Stat::Dead)
}

/// `update_interaction_target` (`TARGET_REVALIDATE`): the current target while it stays valid,
/// else a random valid one in view within [`VISION`].
// Cost: every 2 s per hivebot, one radius-10 index scan.
fn acquire(ctx: &mut AiCtx, key: Key, valid: fn(&World, Entity) -> bool) -> Perform {
    let Some(from) = ctx.pawn_pos() else {
        return DELAY_FAIL;
    };
    let pawn = ctx.pawn;
    let world = &*ctx.world;
    let seen = |e: Entity| {
        e != pawn
            && valid(world, e)
            && world
                .get::<TilePos>(e)
                .is_some_and(|&to| can_see(world, from, to, VISION))
    };
    if ctx.bb.entity(key).is_some_and(seen) {
        return DELAY_SUCCEED;
    }
    let found: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .in_radius(from, VISION)
        .filter(|&e| seen(e))
        .collect();
    if found.is_empty() {
        ctx.bb.clear(key);
        return DELAY_FAIL;
    }
    let pick = found[ctx.rng.range(0, found.len() as u32 - 1) as usize];
    ctx.bb.set(key, Value::Entity(pick));
    DELAY_SUCCEED
}

// ---------------------------------------------------------------------------------------------
// Foam wall

/// A player's mechanic gets its button.
fn logins(new: Query<Entity, (Added<PlayerMob>, With<Mechanic>)>, mut commands: Commands) {
    for mob in &new {
        commands.queue(move |world: &mut World| {
            let Ok(mut e) = world.get_entity_mut(mob) else {
                return;
            };
            // A fresh component opens the HUD for the new client.
            e.remove::<ActionButtons>();
            refresh_buttons(world, mob);
        });
    }
}

fn refresh_buttons(world: &mut World, mob: Entity) {
    let Some(m) = world.get::<Mechanic>(mob).copied() else {
        return;
    };
    let icon = |dmi: &str, state: &str| {
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(dmi, state))
    };
    let button = ActionButton {
        id: FOAM_ID.to_owned(),
        name: "Foam wall".to_owned(),
        icon: icon(EFFECTS_DMI, "metalfoam"),
        background: icon(BACKGROUNDS_DMI, "bg_spell"),
        border: icon(BACKGROUNDS_DMI, "bg_spell_border"),
        available: world.get::<Stat>(mob) == Some(&Stat::Conscious),
        cooldown: 0.0,
        active: false,
        maptext: None,
    };
    set_buttons(world, mob, vec![(button, m.foam_ready)]);
}

/// `conjure/foam_wall`: `can_cast_spell` (own tile not blocked but by mobs), then
/// `/obj/structure/foamedmetal` on it (`summon_radius = 0`).
fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .filter(|a| a.act == FOAM_ID)
        .map(|a| (a.client, a.actor, a.source))
        .collect();
    for (client, actor, source) in pending {
        let t = now(world);
        if actor != source
            || world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client)
            || world.get::<Stat>(actor) != Some(&Stat::Conscious)
            || world
                .get::<Mechanic>(actor)
                .is_none_or(|m| t < m.foam_ready)
            || crate::construction::blocked_for(world, actor)
        {
            continue;
        }
        let Some(&pos) = world.get::<TilePos>(actor) else {
            continue;
        };
        crate::construction::spawn_obj(world, crate::effects::foam::FOAMED_METAL, pos);
        if let Some(mut m) = world.get_mut::<Mechanic>(actor) {
            m.foam_ready = t + FOAM_COOLDOWN;
        }
        refresh_buttons(world, actor);
    }
}
