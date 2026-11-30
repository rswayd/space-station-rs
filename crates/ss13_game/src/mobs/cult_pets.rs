//! Cultist pets (server), after tg `/datum/element/cultist_pet` (`datums/elements/pet_cult.dm`)
//! and the `pet_cult` controller (`pets/pet_cult/pet_cult_ai.dm`, `pet_cult_bt.dm`,
//! `pet_cult.bt.json`).
//!
//! - A living dog or cat offered on the cult's offer rune (`COMSIG_LIVING_CULT_SACRIFICED` from
//!   `crate::antag::cult`) still counts as a sacrifice but is not gibbed: it turns cultist. It
//!   forgets its commands and obeys the cult's (stay, free, follow, attack), bites for 10-15,
//!   has at least 50 health and is healed, serves only the `cult` faction, takes its cult look
//!   (corgis `narsian`, pugs `pug_cult`, cats `cat_cult`, other dogs a rune red) and its new
//!   controller ([`CultLeaf`] through `crate::mobs::ai::fauna`). Dead, it bursts into gibs and
//!   leaves a soulstone (`death_drops`, `DEL_ON_DEATH`).
//! - Its commands are tg's `move`, `attack`, `follow`, `free`, `idle` and `draw_rune`
//!   ("rune", "revival"): the "Create Revival Rune" ability ([`RuneSpell`], also a button for
//!   its player): the exit-blood sound, 5 s standing still, then a revival rune under it; 30 s
//!   cooldown after the cast, interrupted or not.
//! - It eats organs and blood (`basic_eating`, heals 15; `crate::mobs::eating`). A mindless
//!   cult pet wears the cult indicator over it. A player in it (or one logging in) joins the
//!   cult (`add_antag_datum(/datum/antagonist/cult)`).
//! - The controller, by priority: pet commands; walking up to a cultist it is not yet friends
//!   with to befriend it ("eagerly awaits your command..."); while the cult can revive (three
//!   sacrifices unused, `SOULS_TO_REVIVE`), activating a revival rune within 9 tiles with a dead
//!   cultist on it (`raise_dead/invoke` with the pet as invoker, every 3 s), else dragging a
//!   dead cultist it sees (not buckled, not pulled, not on such a rune) onto the last revival
//!   rune it saw; else biting non-cultists (`targeting_strategy/basic/cultist`) or wandering.
//! - A pet already in the cult is no target of the offer rune again.
//!
//! Cost: the finders run every 1.5-5 s per cult pet over a 9-tile radius.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::server::{UiActed, UiSystems};
use ss13_world::SpatialIndex;

use super::BasicMob;
use super::ai::behaviors::{DELAY_FAIL, DELAY_SUCCEED, Perform, can_see};
use super::ai::{AiController, AiCtx, Key, Value};
use super::pets::{ObeysCommands, PetCommand};
use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::antag::cult::server::{CultTeam, Rune, RuneKind, can_revive_dead, is_cultist};
use crate::health::{Health, Stat};
use crate::medical::surgery::Buckled;

/// The controller cult pets get.
pub const CONTROLLER: &str = "/datum/ai_controller/basic_controller/pet_cult";
const DOG: &str = "/mob/living/basic/pet/dog";
const CORGI: &str = "/mob/living/basic/pet/dog/corgi";
const PUG: &str = "/mob/living/basic/pet/dog/pug";
const CAT: &str = "/mob/living/basic/pet/cat";
const SOULSTONE: &str = "/obj/item/soulstone";
/// `FACTION_CULT`.
pub const FACTION_CULT: &str = "cult";
/// `PET_CULT_ATTACK_UPPER`, `PET_CULT_HEALTH`.
const ATTACK_UPPER: f32 = 15.0;
const CULT_HEALTH: f32 = 50.0;
/// `RUNE_COLOR_MEDIUMRED`.
const MEDIUM_RED: [u8; 4] = [0xC8, 0x00, 0x00, 0xFF];
/// `BB_FRIENDLY_MESSAGE`.
const FRIENDLY_MESSAGE: &str = "с нетерпением ждёт ваших приказов...";
const VISION: u32 = 9;
/// The cult's commands, in tg's order (`new_pet_commands`).
const CULT_COMMANDS: &[PetCommand] = &[
    PetCommand::Move,
    PetCommand::Attack,
    PetCommand::Follow,
    PetCommand::Free,
    PetCommand::Stay,
    PetCommand::DrawRune,
];
/// `revive_rune`: `create_summon_timer`, `cooldown_time`, `sound`, its button.
const CONJURE_SECS: f64 = 5.0;
const RUNE_COOLDOWN: f64 = 30.0;
const RUNE_SOUND: &str = "sound/effects/magic/exit_blood.ogg";
pub const RUNE_BUTTON: &str = "pet_revive_rune";
const RUNE_DMI: &str = "icons/obj/antags/cult/rune.dmi";
const BACKGROUNDS_DMI: &str = "icons/mob/actions/backgrounds.dmi";
const PETS_DMI: &str = "icons/mob/simple/pets.dmi";

/// `/datum/action/cooldown/spell/conjure/revive_rune`: when it is ready, the cast under way
/// (its end and the tile it must stay on).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct RuneSpell {
    pub ready_at: f64,
    pub casting: Option<(f64, TilePos)>,
}

/// A pet that joined the cult.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct CultPet;

/// `IS_CULTIST_OR_CULTIST_MOB`: a cultist, or a mob of the cult's faction.
pub fn is_cultist_or_cult_mob(world: &World, mob: Entity) -> bool {
    is_cultist(world, mob)
        || world
            .get::<super::Faction>(mob)
            .is_some_and(|f| f.0.iter().any(|x| x == FACTION_CULT))
}

/// The `cultist_pet` element's `pet_cult_icon_state` of mob type `path` (`None`: the red tint);
/// `None` outside dogs and cats.
fn cult_look(path: &str) -> Option<Option<&'static str>> {
    if is_under(path, CORGI) {
        Some(Some("narsian"))
    } else if is_under(path, PUG) {
        Some(Some("pug_cult"))
    } else if is_under(path, DOG) {
        Some(None)
    } else if is_under(path, CAT) {
        Some(Some("cat_cult"))
    } else {
        None
    }
}

/// A target the offer rune passes over: a pet already in the cult (offering it again would only
/// count another sacrifice).
pub fn spared_by_offer(world: &World, mob: Entity) -> bool {
    world.get::<CultPet>(mob).is_some()
}

/// `cultist_pet/become_cultist` on `COMSIG_LIVING_CULT_SACRIFICED`: true for `STOP_SACRIFICE`
/// (the pet turned, it is not gibbed).
pub fn become_cultist(world: &mut World, pet: Entity) -> bool {
    let Some(path) = world.get::<BasicMob>(pet).map(|b| b.def.path.clone()) else {
        return false;
    };
    let Some(look) = cult_look(&path) else {
        return false;
    };
    if world.get::<Stat>(pet) == Some(&Stat::Dead) {
        return false;
    }
    if world.get::<CultPet>(pet).is_some() {
        return true;
    }
    // Stats, the death drops and the new controller on the definition.
    let def = {
        let Some(mut basic) = world.get_mut::<BasicMob>(pet) else {
            return false;
        };
        let def = std::sync::Arc::make_mut(&mut basic.def);
        def.melee_damage_lower = def.melee_damage_lower.max(ATTACK_UPPER - 5.0);
        def.melee_damage_upper = def.melee_damage_upper.max(ATTACK_UPPER);
        def.max_health = def.max_health.max(CULT_HEALTH);
        // tg's `basic_mob_flags &= DEL_ON_DEATH` meant `|=`: the drops replace the body.
        def.basic_mob_flags |= super::DEL_ON_DEATH;
        def.ai_controller = CONTROLLER.to_owned();
        if let Some(state) = look {
            basic.icon_living = state.to_owned();
        }
        basic.def.clone()
    };
    // `fully_heal`: no damage, the basic body kept.
    if let Some(old) = world.get::<Health>(pet).cloned() {
        world.entity_mut(pet).insert(Health {
            max: def.max_health,
            basic: old.basic,
            mods: old.mods,
            ..Health::default()
        });
    }
    world.entity_mut(pet).insert((
        Stat::Conscious,
        super::Faction(vec![FACTION_CULT.to_owned()]),
        CultPet,
        RuneSpell::default(),
        ObeysCommands {
            commands: CULT_COMMANDS,
            follow_on_befriend: false,
        },
    ));
    // `source.mind?.add_antag_datum(/datum/antagonist/cult, team)`.
    if world.get::<crate::server::PlayerMob>(pet).is_some() {
        join_cult(world, pet);
    }
    if let Some(controller) = AiController::for_mob(&def) {
        world.entity_mut(pet).insert(controller);
    }
    if look.is_none()
        && let Some(mut appearance) = world.get_mut::<ss13_shared::Appearance>(pet)
    {
        appearance.color = Some(MEDIUM_RED);
    }
    super::set_look(world, pet, false);
    info!("{pet} joined the cult as a pet");
    true
}

/// The cult pet's `on_login` (and a player already in it): a cultist of the team, with the
/// rune button beside the cult's.
fn join_cult(world: &mut World, pet: Entity) {
    if world.contains_resource::<CultTeam>() {
        crate::antag::cult::server::add_cultist(world, pet);
    }
    refresh_button(world, pet);
    super::set_look(world, pet, false);
}

/// The rune button of a cult pet with a player (`rune_ability.Grant`).
pub fn rune_button(world: &World, pet: Entity) -> Option<(ActionButton, f64)> {
    let spell = world.get::<RuneSpell>(pet)?;
    world.get::<crate::server::PlayerMob>(pet)?;
    let icons = world.get_resource::<ss13_mapload::IconIndex>();
    Some((
        ActionButton {
            id: RUNE_BUTTON.to_owned(),
            name: "Create Revival Rune".to_owned(),
            icon: icons.and_then(|i| i.get(RUNE_DMI, "1")),
            background: icons.and_then(|i| i.get(BACKGROUNDS_DMI, "bg_cult")),
            border: icons.and_then(|i| i.get(BACKGROUNDS_DMI, "bg_cult_border")),
            available: spell.casting.is_none(),
            cooldown: 0.0,
            active: false,
            maptext: None,
        },
        spell.ready_at,
    ))
}

/// The pet's buttons again: the cult's refresh carries the rune button for a cultist.
fn refresh_button(world: &mut World, pet: Entity) {
    if world
        .get::<crate::antag::cult::server::Cultist>(pet)
        .is_some()
    {
        crate::antag::cult::server::refresh(world, pet);
        return;
    }
    let Some(button) = rune_button(world, pet) else {
        return;
    };
    let mut buttons: Vec<(ActionButton, f64)> = world
        .get::<ActionButtons>(pet)
        .map(|b| {
            b.0.iter()
                .filter(|(b, _)| b.id != RUNE_BUTTON)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    buttons.push(button);
    set_buttons(world, pet, buttons);
}

/// The cult indicator over a mindless cult pet (`on_overlays_updated`).
pub fn overlays(world: &World, pet: Entity) -> Option<Vec<ss13_shared::IconStateId>> {
    world.get::<CultPet>(pet)?;
    if world.get::<crate::server::PlayerMob>(pet).is_some() {
        return Some(Vec::new());
    }
    Some(
        world
            .get_resource::<ss13_mapload::IconIndex>()
            .and_then(|i| i.get(PETS_DMI, "pet_cult_indicator"))
            .into_iter()
            .collect(),
    )
}

/// The `draw_rune` command or the button: `IsAvailable` (conscious, not incapacitated, off
/// cooldown, not casting), then the cast begins. False when it is not available.
pub fn draw_rune(world: &mut World, pet: Entity) -> bool {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(spell) = world.get::<RuneSpell>(pet).copied() else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(pet) else {
        return false;
    };
    if spell.casting.is_some()
        || now < spell.ready_at
        || world.get::<Stat>(pet) != Some(&Stat::Conscious)
        || crate::status_effects::incapacitation(world, pet).incapacitated
    {
        return false;
    }
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, RUNE_SOUND, 50.0, true),
    );
    if let Some(mut s) = world.get_mut::<RuneSpell>(pet) {
        s.casting = Some((now + CONJURE_SECS, pos));
    }
    if let Some(mut c) = world.get_mut::<AiController>(pet) {
        c.movement.stop();
    }
    refresh_button(world, pet);
    true
}

/// A cult pet casting holds still (its AI does not move it).
pub fn conjuring(world: &World, pet: Entity) -> bool {
    world
        .get::<RuneSpell>(pet)
        .is_some_and(|s| s.casting.is_some())
}

/// The cast's `do_after`: moved, down or incapacitated, it fails ("need to stay still!");
/// finished, a revival rune under the pet. The cooldown starts either way.
// Cost: a pass over the few cult pets per tick.
fn conjure(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let casting: Vec<(Entity, f64, TilePos)> = world
        .query::<(Entity, &RuneSpell)>()
        .iter(world)
        .filter_map(|(e, s)| s.casting.map(|(until, pos)| (e, until, pos)))
        .collect();
    for (pet, until, pos) in casting {
        let still = world.get::<TilePos>(pet) == Some(&pos)
            && world.get::<Stat>(pet) == Some(&Stat::Conscious)
            && !crate::status_effects::incapacitation(world, pet).incapacitated;
        if still && now < until {
            continue;
        }
        if let Some(mut s) = world.get_mut::<RuneSpell>(pet) {
            s.casting = None;
            s.ready_at = now + RUNE_COOLDOWN;
        }
        if still {
            crate::antag::cult::server::spawn_rune(world, RuneKind::Revive, pos, None);
        } else {
            crate::tools::tell_mob(world, pet, Span::Warning, "нужно стоять на месте!");
        }
        refresh_button(world, pet);
    }
}

/// Players logging into cult pets, and their button clicks.
fn on_login(world: &mut World) {
    let pets: Vec<Entity> = world
        .query_filtered::<Entity, (With<CultPet>, Added<crate::server::PlayerMob>)>()
        .iter(world)
        .collect();
    for pet in pets {
        join_cult(world, pet);
    }
}

fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .filter(|a| a.act == RUNE_BUTTON)
        .map(|a| (a.client, a.actor, a.source))
        .collect();
    for (client, actor, source) in pending {
        if actor == source
            && world
                .get::<crate::server::PlayerMob>(actor)
                .map(|p| p.client)
                == Some(client)
        {
            draw_rune(world, actor);
        }
    }
}

pub(super) fn build(app: &mut App) {
    app.add_systems(Update, (conjure, on_login)).add_systems(
        Update,
        trigger_buttons
            .in_set(UiSystems::Handle)
            .run_if(resource_exists::<Messages<UiActed<ActionButtonsUi>>>),
    );
}

/// `death_drops` of a cult pet (before `DEL_ON_DEATH` takes it): gibs and a soulstone.
pub fn on_death(world: &mut World, mob: Entity, pos: TilePos) {
    if world.get::<CultPet>(mob).is_none() {
        return;
    }
    crate::effects::gibs::spawn_gibs(world, crate::effects::gibs::Gibspawner::Generic, pos);
    crate::construction::spawn_obj(world, SOULSTONE, pos);
}

/// The `pet_cult` controller's own leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CultLeaf {
    /// `update_interaction_target` of `BB_FRIENDLY_CULTIST` (`befriendable_cultist`, 9 tiles,
    /// every 5 s).
    FindFriendlyCultist,
    /// `befriend_target` of `BB_FRIENDLY_CULTIST` (forgotten after).
    Befriend,
    /// `find_occupied_rune` (every 3 s).
    FindOccupiedRune,
    /// `activate_rune` (every 3 s).
    ActivateRune,
    /// `find_dead_cultist`.
    FindDeadCultist,
    /// `drag_target` of `BB_DEAD_CULTIST`.
    Drag,
}

impl CultLeaf {
    /// tg `time_between_perform`.
    pub fn cooldown(self) -> f64 {
        match self {
            Self::FindFriendlyCultist => 5.0,
            Self::FindOccupiedRune | Self::ActivateRune => 3.0,
            _ => 0.0,
        }
    }

    pub fn perform(self, ctx: &mut AiCtx) -> Perform {
        match self {
            Self::FindFriendlyCultist => find_friendly(ctx),
            Self::Befriend => befriend(ctx),
            Self::FindOccupiedRune => find_occupied_rune(ctx),
            Self::ActivateRune => activate_rune(ctx),
            Self::FindDeadCultist => find_dead_cultist(ctx),
            Self::Drag => drag(ctx),
        }
    }

    pub fn finish(self, ctx: &mut AiCtx) {
        match self {
            Self::Befriend => ctx.bb.clear(Key::FriendlyCultist),
            Self::ActivateRune => ctx.bb.clear(Key::OccupiedRune),
            _ => {}
        }
    }
}

/// Living things the pawn sees within [`VISION`], nearest first.
fn seen(ctx: &AiCtx) -> Vec<(Entity, TilePos)> {
    let Some(from) = ctx.pawn_pos() else {
        return Vec::new();
    };
    let world = &*ctx.world;
    let mut found: Vec<(u32, Entity, TilePos)> = world
        .resource::<SpatialIndex>()
        .in_radius(from, VISION)
        .filter(|&e| e != ctx.pawn)
        .filter_map(|e| {
            let pos = *world.get::<TilePos>(e)?;
            let d = from.chebyshev(pos)?;
            can_see(world, from, pos, VISION).then_some((d, e, pos))
        })
        .collect();
    found.sort_by_key(|&(d, e, _)| (d, e));
    found.into_iter().map(|(_, e, p)| (e, p)).collect()
}

fn is_human(world: &World, mob: Entity) -> bool {
    world.get::<crate::human::HumanLook>(mob).is_some()
}

/// The cult has souls for another revival (`LAZYLEN(GLOB.sacrificed) - SOULS_TO_REVIVE -
/// GLOB.sacrifices_used >= 0`).
fn can_revive(world: &World) -> bool {
    world
        .get_resource::<CultTeam>()
        .is_some_and(|t| can_revive_dead(t.sacrificed, t.sacrifices_used))
}

fn is_revive_rune(world: &World, e: Entity) -> bool {
    world
        .get::<Rune>(e)
        .is_some_and(|r| r.kind == RuneKind::Revive)
}

fn revive_rune_at(world: &World, pos: TilePos) -> bool {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .any(|&e| is_revive_rune(world, e))
}

fn dead_cultist(world: &World, mob: Entity) -> bool {
    is_human(world, mob) && world.get::<Stat>(mob) == Some(&Stat::Dead) && is_cultist(world, mob)
}

fn find_friendly(ctx: &mut AiCtx) -> Perform {
    let world = &*ctx.world;
    let found = seen(ctx).into_iter().find(|&(e, _)| {
        is_human(world, e)
            && world.get::<Stat>(e).is_some_and(|s| *s != Stat::Dead)
            && is_cultist(world, e)
            && !super::pets::allied(world, ctx.pawn, e)
    });
    match found {
        Some((e, _)) => {
            ctx.bb.set(Key::FriendlyCultist, Value::Entity(e));
            DELAY_SUCCEED
        }
        None => {
            ctx.bb.clear(Key::FriendlyCultist);
            DELAY_FAIL
        }
    }
}

fn befriend(ctx: &mut AiCtx) -> Perform {
    let Some(friend) = ctx.bb.entity(Key::FriendlyCultist) else {
        return DELAY_FAIL;
    };
    let near = ctx
        .pawn_pos()
        .zip(ctx.target_pos(Key::FriendlyCultist))
        .and_then(|(a, b)| a.chebyshev(b))
        .is_some_and(|d| d <= 1);
    if !near {
        return DELAY_FAIL;
    }
    super::pets::befriend(ctx.world, ctx.pawn, friend);
    let name = super::defense::name_of(ctx.world, ctx.pawn);
    crate::tools::tell_mob(
        ctx.world,
        friend,
        Span::Notice,
        format!("{name} {FRIENDLY_MESSAGE}"),
    );
    DELAY_SUCCEED
}

fn find_occupied_rune(ctx: &mut AiCtx) -> Perform {
    if !can_revive(ctx.world) {
        ctx.bb.clear(Key::OccupiedRune);
        return DELAY_FAIL;
    }
    for (rune, pos) in seen(ctx) {
        if !is_revive_rune(ctx.world, rune) {
            continue;
        }
        ctx.bb.set(Key::NearbyRune, Value::Entity(rune));
        let occupied = ctx
            .world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .any(|&e| dead_cultist(ctx.world, e));
        if occupied {
            ctx.bb.set(Key::OccupiedRune, Value::Entity(rune));
            return DELAY_SUCCEED;
        }
    }
    DELAY_FAIL
}

fn activate_rune(ctx: &mut AiCtx) -> Perform {
    let Some(rune) = ctx
        .bb
        .entity(Key::OccupiedRune)
        .filter(|&r| ctx.world.get_entity(r).is_ok())
    else {
        return DELAY_FAIL;
    };
    let (Some(from), Some(at)) = (ctx.pawn_pos(), ctx.target_pos(Key::OccupiedRune)) else {
        return DELAY_FAIL;
    };
    if from.chebyshev(at).is_none_or(|d| d > 1) {
        return DELAY_FAIL;
    }
    let occupied = ctx
        .world
        .resource::<SpatialIndex>()
        .on_tile(at)
        .iter()
        .any(|&e| dead_cultist(ctx.world, e));
    if !occupied {
        return DELAY_FAIL;
    }
    // `ai_interact` -> `cultist_pet/activate_rune` -> `attack_hand`: the pet invokes it alone.
    crate::antag::cult::server::invoke_revive(ctx.world, rune, &[ctx.pawn]);
    DELAY_SUCCEED
}

fn find_dead_cultist(ctx: &mut AiCtx) -> Perform {
    if !can_revive(ctx.world) {
        ctx.bb.clear(Key::DeadCultist);
        return DELAY_FAIL;
    }
    if ctx.world.get::<crate::pull::Pulling>(ctx.pawn).is_some() {
        return DELAY_FAIL;
    }
    let world = &*ctx.world;
    let found = seen(ctx).into_iter().find(|&(e, pos)| {
        dead_cultist(world, e)
            && world.get::<Buckled>(e).is_none()
            && world.get::<crate::pull::PulledBy>(e).is_none()
            && !revive_rune_at(world, pos)
    });
    match found {
        Some((e, _)) => {
            ctx.bb.set(Key::DeadCultist, Value::Entity(e));
            DELAY_SUCCEED
        }
        None => DELAY_FAIL,
    }
}

fn drag(ctx: &mut AiCtx) -> Perform {
    let Some(target) = ctx
        .bb
        .entity(Key::DeadCultist)
        .filter(|&t| ctx.world.get_entity(t).is_ok())
    else {
        return DELAY_FAIL;
    };
    if ctx.world.get::<crate::pull::Pulling>(ctx.pawn) == Some(&crate::pull::Pulling(target)) {
        return DELAY_SUCCEED;
    }
    if ctx.world.get::<crate::pull::PulledBy>(target).is_some() {
        return DELAY_FAIL;
    }
    let adjacent = ctx
        .pawn_pos()
        .zip(ctx.target_pos(Key::DeadCultist))
        .and_then(|(a, b)| a.chebyshev(b))
        .is_some_and(|d| d <= 1);
    if !adjacent || !crate::pull::can_be_pulled(ctx.world, ctx.pawn, target) {
        return DELAY_FAIL;
    }
    ctx.world.entity_mut(ctx.pawn).insert((
        crate::pull::Pulling(target),
        crate::pull::GrabState::Passive,
        crate::pull::PullSlowdown(0.0),
    ));
    DELAY_SUCCEED
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut app = App::new();
        app.add_plugins(ss13_world::WorldPlugin);
        app.world_mut()
            .resource_mut::<SpatialIndex>()
            .create_level(1, 20, 20)
            .unwrap();
        let mut world = std::mem::take(app.world_mut());
        world.init_resource::<Time>();
        world
    }

    #[test]
    fn the_revival_rune_needs_the_pet_to_stand_still_then_cools_down() {
        let mut w = world();
        let pet = w
            .spawn((RuneSpell::default(), TilePos::new(3, 3, 1), Stat::Conscious))
            .id();
        assert!(draw_rune(&mut w, pet));
        assert!(conjuring(&w, pet));
        assert!(super::super::farm::immobilized(&w, pet), "it holds still");
        assert!(!draw_rune(&mut w, pet), "already casting");
        conjure(&mut w);
        assert!(conjuring(&w, pet), "5 s are not over");
        w.entity_mut(pet).insert(TilePos::new(4, 3, 1));
        conjure(&mut w);
        assert_eq!(
            w.get::<RuneSpell>(pet).copied(),
            Some(RuneSpell {
                ready_at: RUNE_COOLDOWN,
                casting: None,
            }),
            "moved: the cast fails, the cooldown starts"
        );
        assert!(!draw_rune(&mut w, pet), "cooling down");
    }

    #[test]
    fn mindless_cult_pets_wear_the_indicator_and_eat_organs() {
        let mut w = World::new();
        let pet = w.spawn(CultPet).id();
        let dog = w.spawn_empty().id();
        assert!(overlays(&w, dog).is_none());
        assert!(overlays(&w, pet).is_some());
        let eats = crate::mobs::eating::eating(&w, pet).unwrap();
        assert_eq!(eats.heal, 15.0);
        let organ = w
            .spawn(ss13_mapload::DmItem {
                path: "/obj/item/organ/heart".to_owned(),
                ..Default::default()
            })
            .id();
        let blood = w
            .spawn(ss13_mapload::DmObj {
                path: "/obj/effect/decal/cleanable/blood/splatter".to_owned(),
                ..Default::default()
            })
            .id();
        assert!(crate::mobs::eating::is_food(&w, organ, eats));
        assert!(crate::mobs::eating::is_food(&w, blood, eats));
    }

    #[test]
    fn cult_looks_follow_the_pet_types() {
        assert_eq!(
            cult_look("/mob/living/basic/pet/dog/corgi/ian"),
            Some(Some("narsian"))
        );
        assert_eq!(
            cult_look("/mob/living/basic/pet/dog/pug"),
            Some(Some("pug_cult"))
        );
        assert_eq!(
            cult_look("/mob/living/basic/pet/dog/bullterrier"),
            Some(None)
        );
        assert_eq!(
            cult_look("/mob/living/basic/pet/cat/kitten"),
            Some(Some("cat_cult"))
        );
        assert_eq!(cult_look("/mob/living/basic/mouse"), None);
    }
}
