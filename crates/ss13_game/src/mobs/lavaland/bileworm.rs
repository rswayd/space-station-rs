//! Bileworms burrowing (server), after tg `bileworm_actions.dm` (`resurface`, `devour`),
//! `bileworm_ai.dm`, `_bileworm.dm` and `bileworm_vileworm.dm`; their spew is
//! `super::abilities` (`bileworm_spew`).
//!
//! - Resurface: when it was hurt (`BB_BILEWORM_SCARED`) or its target is within 3 tiles, it
//!   jumps for 1 s (a hit breaks the jump: dazed and stunned 2.4 s, then it burrows anyway),
//!   dives (`break_stone`, off the map and out of reach) and comes up 0.7-1.2 s later on a
//!   random misc floor (basalt, ash, snow) it sees within 5 tiles of the target. With no such
//!   floor it gives up the target.
//! - Shared cooldowns (`MOB_SHARED_COOLDOWN_1|2`): it starts with the spew locked; resurfacing
//!   locks everything and frees the spew and devour 1.5 s later; a spew frees resurfacing and
//!   devouring 2 s later.
//! - Devour: the last target it spewed at or resurfaced near (`BB_BASIC_MOB_EXECUTION_TARGET`),
//!   down in soft crit or worse and knocked out, within 16 tiles on a misc floor: it dives to it
//!   and, if the target is still there, swallows it whole and is fully healed. The swallowed
//!   come out when it dies (`content_barfer`).
//! - 30 minutes into the round a bileworm evolves into a vileworm (`evolutionary_leap`): 175
//!   health, a 2.5 s spew of seven 27 burn globs 0.1 s apart.
//! - Visuals: the jump plays `bileworm_jump.dmi`'s 14 frames on the worm itself (still
//!   attackable, as tg's `VIS_INHERIT_ID`), a dust cloud (`mook_dust`) where it dives and comes
//!   up, `dazed` over it while stunned.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use super::abilities::{alive, capitalize, name, now, tell, visible};
use crate::combat::CombatRng;
use crate::health::{Health, Stat};
use crate::status_effects::Incap;

pub const VILEWORM: &str = "/mob/living/basic/mining/bileworm/vileworm";
/// `resurface`: `jump_length`, `jump_stun`; the time underground (`rand(0.7, 1.2 SECONDS)`).
const JUMP_SECS: f64 = 1.0;
const JUMP_STUN: f64 = 2.4;
const UNDER_SECS: (u32, u32) = (7, 12);
/// `BB_BILEWORM_FLEE_DISTANCE`; `get_unburrow_turf`'s `oview(5, target)`; devour's
/// `maximum_distance`.
pub const FLEE_DISTANCE: u32 = 3;
const UNBURROW_RANGE: i32 = 5;
pub const DEVOUR_RANGE: u32 = 16;
/// `StartCooldownOthers` after a resurface and after a spew.
const AFTER_RESURFACE: f64 = 1.5;
pub const AFTER_SPEW: f64 = 2.0;
/// `evolutionary_leap`: 30 minutes of round, or 3 s when the round is already past them.
const EVOLVE_MARK: f64 = 30.0 * 60.0;
const EVOLVE_LATE: f64 = 3.0;
const MISC_FLOOR: &str = "/turf/open/misc";
/// `icon_jump`, `BILEWORM_JUMP_FRAMES`; `mook_dust`; the dazed overlay.
const JUMP_DMI: &str = "icons/mob/simple/lavaland/bileworm_jump.dmi";
const JUMP_FRAMES: u8 = 14;
/// `emissive_state`.
const EMISSIVE: &str = "bileworm_e";
const DUST: crate::effects::temp_visual::Visual = crate::effects::temp_visual::Visual {
    layer: crate::effects::temp_visual::BELOW_MOB_LAYER,
    offset: [-16, -16],
    ..crate::effects::temp_visual::Visual::new(
        "icons/mob/simple/jungle/mook.dmi",
        "mook_leap_cloud",
        1.0,
    )
};
const BREAK_STONE: &str = "sound/effects/break_stone.ogg";
const SPLAT: &str = "sound/effects/splat.ogg";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    /// The 1 s jump `do_after`; a hit sets `damaged`.
    Jumping {
        until: f64,
        target: Entity,
        damaged: bool,
        frame: u8,
    },
    /// Stunned out of a broken jump; `burrow_again` follows.
    Dazed {
        until: f64,
        target: Entity,
    },
    /// Underground on its way to `to`; a devour checks for its meal there.
    Under {
        until: f64,
        to: TilePos,
        meal: Option<Entity>,
    },
}

/// A bileworm's `resurface` and `devour`, its shared cooldowns and its evolution.
#[derive(Component, Clone, Debug)]
pub struct Bileworm {
    /// `BB_BILEWORM_SCARED`.
    pub scared: bool,
    pub resurface_ready: f64,
    pub devour_ready: f64,
    /// `BB_BASIC_MOB_EXECUTION_TARGET`.
    pub execution: Option<Entity>,
    phase: Phase,
    /// When it evolves (set once the round runs); `None` for a vileworm.
    evolve_at: Option<f64>,
    evolves: bool,
    /// Its emissive is up (set once it is on the map).
    lit: bool,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (burrows, evolutions)
            .run_if(any_with_component::<Bileworm>)
            .before(crate::health::HealthSystems),
    );
}

pub(super) fn attach(world: &mut World, mob: Entity, path: &str) {
    if !is_under(path, super::BILEWORM) {
        return;
    }
    world.entity_mut(mob).insert(Bileworm {
        scared: false,
        resurface_ready: 0.0,
        devour_ready: 0.0,
        execution: None,
        phase: Phase::Idle,
        evolve_at: None,
        evolves: !is_under(path, VILEWORM),
        lit: false,
    });
}

/// `content_barfer`: the swallowed come out.
pub(super) fn on_death(world: &mut World, mob: Entity) {
    if world.get::<Bileworm>(mob).is_some() {
        world
            .entity_mut(mob)
            .remove::<super::abilities::StoredCorpse>();
        super::set_emissive(world, mob, "", &[]);
    }
}

/// A burrow under way holds it still.
pub(super) fn channeling(world: &World, mob: Entity) -> bool {
    world
        .get::<Bileworm>(mob)
        .is_some_and(|b| b.phase != Phase::Idle)
}

/// `bileworm/on_attacked`: a damaging hit scares it; one during the jump breaks it at once
/// (the `do_after`'s `extra_checks`).
pub fn attacked(world: &mut World, mob: Entity) {
    let now = now(world);
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.scared = true;
        if let Phase::Jumping { damaged, until, .. } = &mut b.phase {
            *damaged = true;
            *until = now;
        }
    }
}

/// `bileworm_spew/Activate`'s `StartCooldownOthers(2 SECONDS)`.
pub fn spewed(world: &mut World, mob: Entity, now: f64) {
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.resurface_ready = now + AFTER_SPEW;
        b.devour_ready = now + AFTER_SPEW;
    }
}

/// `and_plan_execute`'s `finish_action`: the target becomes the one to devour.
pub fn plan_execute(world: &mut World, mob: Entity, target: Option<Entity>) {
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.execution = target;
    }
}

/// `bileworm_should_resurface` with `ability_available(BB_BILEWORM_RESURFACE)`.
pub fn should_resurface(world: &World, mob: Entity, target: Option<Entity>, now: f64) -> bool {
    let Some(b) = world.get::<Bileworm>(mob) else {
        return false;
    };
    if b.phase != Phase::Idle || now < b.resurface_ready {
        return false;
    }
    if b.scared {
        return true;
    }
    let (Some(&from), Some(&at)) = (
        world.get::<TilePos>(mob),
        target.and_then(|t| world.get::<TilePos>(t)),
    ) else {
        return false;
    };
    from.chebyshev(at).is_some_and(|d| d <= FLEE_DISTANCE)
}

/// `ability_available(BB_BILEWORM_DEVOUR)` with `mob_stat_at_least(SOFT_CRIT)` on the
/// execution target.
pub fn devour_ready(world: &World, mob: Entity, now: f64) -> Option<Entity> {
    let b = world.get::<Bileworm>(mob)?;
    if b.phase != Phase::Idle || now < b.devour_ready {
        return None;
    }
    let meal = b.execution?;
    world
        .get::<Stat>(meal)
        .is_some_and(|s| *s >= Stat::SoftCrit)
        .then_some(meal)
}

fn misc_floor(world: &World, pos: TilePos) -> bool {
    crate::construction::turf_at(world, pos)
        .and_then(|t| crate::construction::path_of(world, t))
        .is_some_and(|p| is_under(&p, MISC_FLOOR))
}

/// The worm's look: a jump frame, or itself again (`None`).
fn show_frame(world: &mut World, mob: Entity, frame: Option<u8>) {
    let Some((icon, living)) = world
        .get::<crate::mobs::BasicMob>(mob)
        .map(|b| (b.def.icon.clone(), b.icon_living.clone()))
    else {
        return;
    };
    match frame {
        Some(f) => {
            crate::mobs::set_icon_state(world, mob, JUMP_DMI, &format!("{living}_jump_{f}"));
            let state = format!("{EMISSIVE}_jump_{f}");
            super::set_emissive(world, mob, JUMP_DMI, &[state.as_str()]);
        }
        None => {
            crate::mobs::set_icon_state(world, mob, &icon, &living);
            glow(world, mob, &icon);
        }
    }
}

/// `update_overlays`: `bileworm_e` while alive and not jumping.
fn glow(world: &mut World, mob: Entity, icon: &str) {
    let states: &[&str] = if world.get::<Stat>(mob) == Some(&Stat::Dead) {
        &[]
    } else {
        &[EMISSIVE]
    };
    super::set_emissive(world, mob, icon, states);
}

fn dust(world: &mut World, at: TilePos) {
    crate::effects::temp_visual::spawn(world, at, DUST);
}

fn play(world: &mut World, at: TilePos, file: &str) {
    crate::sound::playsound(world, crate::sound::PlaySound::new(at, file, 50.0, true));
}

/// The AI's `resurface/Activate`: only when scared or the target is close.
pub fn start_resurface(world: &mut World, mob: Entity, target: Entity) -> bool {
    let now = now(world);
    should_resurface(world, mob, Some(target), now) && resurface(world, mob, target)
}

/// `resurface/Activate`: everything locked, the jump starts. False while busy or on cooldown.
pub fn resurface(world: &mut World, mob: Entity, target: Entity) -> bool {
    let now = now(world);
    if !world
        .get::<Bileworm>(mob)
        .is_some_and(|b| b.phase == Phase::Idle && now >= b.resurface_ready)
    {
        return false;
    }
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.resurface_ready = f64::INFINITY;
        b.devour_ready = f64::INFINITY;
        b.phase = Phase::Jumping {
            until: now + JUMP_SECS,
            target,
            damaged: false,
            frame: 0,
        };
    }
    if let Some(mut s) = world.get_mut::<super::abilities::Spew>(mob) {
        s.ready_at = f64::INFINITY;
    }
    true
}

/// `get_unburrow_turf`: a random misc floor the target sees within 5 tiles (not its own).
fn unburrow_spot(world: &World, at: TilePos, rng: &mut CombatRng) -> Option<TilePos> {
    let mut spots = Vec::new();
    for dy in -UNBURROW_RANGE..=UNBURROW_RANGE {
        for dx in -UNBURROW_RANGE..=UNBURROW_RANGE {
            let pos = TilePos::new(at.x + dx, at.y + dy, at.z);
            if pos != at
                && misc_floor(world, pos)
                && crate::mobs::ai::behaviors::can_see(world, at, pos, UNBURROW_RANGE as u32)
            {
                spots.push(pos);
            }
        }
    }
    (!spots.is_empty()).then(|| spots[rng.range(0, spots.len() as u32 - 1) as usize])
}

/// The AI's `devour/Activate` on its execution target.
pub fn start_devour(world: &mut World, mob: Entity, meal: Entity) -> bool {
    let now = now(world);
    devour_ready(world, mob, now) == Some(meal) && meal != mob && devour(world, mob, meal, now)
}

/// `ability_available` of devour: idle and off its shared cooldown.
pub fn can_devour(world: &World, mob: Entity, now: f64) -> bool {
    world
        .get::<Bileworm>(mob)
        .is_some_and(|b| b.phase == Phase::Idle && now >= b.devour_ready)
}

/// `devour/Activate` on what a player's bileworm clicked. False when refused.
pub fn player_devour(world: &mut World, mob: Entity, meal: Entity) -> bool {
    let now = now(world);
    if !can_devour(world, mob, now) {
        return false;
    }
    if meal == mob {
        tell(
            world,
            mob,
            Span::Warning,
            "Нельзя съесть самого себя!".to_owned(),
        );
        return false;
    }
    if world.get::<Health>(meal).is_none() {
        tell(world, mob, Span::Warning, "Это не еда!".to_owned());
        return false;
    }
    devour(world, mob, meal, now)
}

/// `devour/Activate`'s checks: a knocked-out meal on a misc floor.
fn devour(world: &mut World, mob: Entity, meal: Entity, now: f64) -> bool {
    if !crate::status_effects::knocked_out(world, meal) {
        tell(
            world,
            mob,
            Span::Warning,
            "Нельзя это есть, пока оно ещё брыкается! Сначала оно должно хотя бы потерять \
             сознание."
                .to_owned(),
        );
        return false;
    }
    let Some(&to) = world.get::<TilePos>(meal) else {
        return false;
    };
    if !misc_floor(world, to) {
        tell(
            world,
            mob,
            Span::Warning,
            "Цель на чём-то, сквозь что не прорыться!".to_owned(),
        );
        return false;
    }
    dive(world, mob, to, Some(meal), now);
    true
}

/// `burrow`'s dive: off the map (and out of reach) until it comes up at `to`.
fn dive(world: &mut World, mob: Entity, to: TilePos, meal: Option<Entity>, now: f64) {
    if let Some(&at) = world.get::<TilePos>(mob) {
        play(world, at, BREAK_STONE);
        dust(world, at);
    }
    let under = f64::from(
        world
            .resource_mut::<CombatRng>()
            .range(UNDER_SECS.0, UNDER_SECS.1),
    ) / 10.0;
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.scared = false;
        b.phase = Phase::Under {
            until: now + under,
            to,
            meal,
        };
    }
    world.entity_mut(mob).remove::<TilePos>();
}

/// The jumps, dazes and dives.
// Cost: per tick, one pass over the bileworms (tens on lavaland).
fn burrows(world: &mut World) {
    let now = now(world);
    let unlit: Vec<(Entity, String)> = world
        .query::<(Entity, &Bileworm, &crate::mobs::BasicMob, &Stat)>()
        .iter(world)
        .filter(|(_, b, _, s)| !b.lit && **s != Stat::Dead)
        .map(|(e, _, m, _)| (e, m.def.icon.clone()))
        .collect();
    for (mob, icon) in unlit {
        glow(world, mob, &icon);
        if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
            b.lit = true;
        }
    }
    // The jump's frames, `jump_length / BILEWORM_JUMP_FRAMES` each.
    let frames: Vec<(Entity, u8)> = world
        .query::<(Entity, &Bileworm)>()
        .iter(world)
        .filter_map(|(e, b)| match b.phase {
            Phase::Jumping { until, frame, .. } if now < until => {
                let left = ((until - now) / JUMP_SECS).clamp(0.0, 1.0);
                let next = 1 + ((1.0 - left) * f64::from(JUMP_FRAMES)).min(13.0) as u8;
                (next != frame).then_some((e, next))
            }
            _ => None,
        })
        .collect();
    for (mob, next) in frames {
        if let Some(mut b) = world.get_mut::<Bileworm>(mob)
            && let Phase::Jumping { frame, .. } = &mut b.phase
        {
            *frame = next;
        }
        show_frame(world, mob, Some(next));
    }
    let due: Vec<(Entity, Phase)> = world
        .query::<(Entity, &Bileworm)>()
        .iter(world)
        .filter(|(_, b)| match b.phase {
            Phase::Idle => false,
            Phase::Jumping { until, .. }
            | Phase::Dazed { until, .. }
            | Phase::Under { until, .. } => now >= until,
        })
        .map(|(e, b)| (e, b.phase))
        .collect();
    for (mob, phase) in due {
        match phase {
            Phase::Idle => {}
            Phase::Jumping {
                target, damaged, ..
            } => {
                show_frame(world, mob, None);
                if damaged || !alive(world, mob) {
                    // The `do_after` broke: dazed, then it burrows anyway.
                    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
                        b.phase = Phase::Dazed {
                            until: now + JUMP_STUN,
                            target,
                        };
                    }
                    crate::status_effects::apply(world, mob, Incap::Stun, JUMP_STUN as f32);
                    if let Some(&at) = world.get::<TilePos>(mob) {
                        crate::effects::temp_visual::spawn(
                            world,
                            at,
                            crate::effects::temp_visual::Visual {
                                dir: Some(ss13_shared::Dir::South),
                                ..crate::effects::temp_visual::Visual::new(
                                    "icons/effects/effects.dmi",
                                    "dazed",
                                    JUMP_STUN,
                                )
                            },
                        );
                    }
                    free_after_resurface(world, mob, now);
                    continue;
                }
                burrow(world, mob, target, now);
            }
            Phase::Dazed { target, .. } => {
                if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
                    b.phase = Phase::Idle;
                }
                // `burrow_again`: not out cold or in crit.
                if world.get::<Stat>(mob) == Some(&Stat::Conscious)
                    && !crate::status_effects::knocked_out(world, mob)
                {
                    burrow(world, mob, target, now);
                }
            }
            Phase::Under { to, meal, .. } => surface(world, mob, to, meal, now),
        }
    }
}

/// `burrow` after the jump: under to a floor near the target, or the target given up.
fn burrow(world: &mut World, mob: Entity, target: Entity, now: f64) {
    let spot = world.get::<TilePos>(target).copied().and_then(|at| {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let spot = unburrow_spot(world, at, &mut rng);
        world.resource_mut::<CombatRng>().0 = rng.0;
        spot
    });
    let Some(to) = spot else {
        tell(
            world,
            mob,
            Span::Warning,
            "Не удалось зарыться рядом с целью!".to_owned(),
        );
        if let Some(mut ai) = world.get_mut::<crate::mobs::ai::AiController>(mob) {
            ai.bb.clear(crate::mobs::ai::Key::CurrentTarget);
        }
        if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
            b.phase = Phase::Idle;
        }
        free_after_resurface(world, mob, now);
        return;
    };
    dive(world, mob, to, None, now);
}

/// `resurface/Activate`'s `StartCooldownOthers(1.5 SECONDS)` once `burrow` returns.
fn free_after_resurface(world: &mut World, mob: Entity, now: f64) {
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.devour_ready = now + AFTER_RESURFACE;
    }
    if let Some(mut s) = world.get_mut::<super::abilities::Spew>(mob) {
        s.ready_at = now + AFTER_RESURFACE;
    }
}

/// Coming up: `break_stone`; a devour swallows its meal if it is still there.
fn surface(world: &mut World, mob: Entity, to: TilePos, meal: Option<Entity>, now: f64) {
    world.entity_mut(mob).insert(to);
    crate::construction::tile_changed(world, to);
    play(world, to, BREAK_STONE);
    dust(world, to);
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.phase = Phase::Idle;
    }
    let Some(meal) = meal else {
        free_after_resurface(world, mob, now);
        return;
    };
    // `and_clear_target`.
    if let Some(mut b) = world.get_mut::<Bileworm>(mob) {
        b.execution = None;
    }
    if world.get::<TilePos>(meal) != Some(&to) || world.get::<Health>(meal).is_none() {
        tell(
            world,
            mob,
            Span::Warning,
            "Кто-то украл ваш ужин!".to_owned(),
        );
        return;
    }
    let who = name(world, mob);
    tell(world, meal, Span::Danger, format!("Вас пожирает {who}!"));
    let text = format!("{} пожирает {}!", capitalize(&who), name(world, meal));
    visible(world, to, Span::Warning, text);
    if let Some(healed) = world.get::<Health>(mob).map(Health::healed) {
        world.entity_mut(mob).insert(healed);
    }
    play(world, to, SPLAT);
    crate::closets::put_mob_inside(world, meal, mob);
    world
        .entity_mut(mob)
        .insert(super::abilities::StoredCorpse(meal));
}

/// `evolutionary_leap`: the timer starts with the round; a living bileworm then becomes a
/// vileworm ("evolves into a vileworm!").
// Cost: per tick, one pass over the bileworms.
fn evolutions(world: &mut World) {
    let now = now(world);
    let Some(played) = world
        .get_resource::<crate::round::Ticker>()
        .filter(|t| t.state() >= crate::lobby::GameState::Playing)
        .map(|t| t.round_duration(now))
    else {
        return;
    };
    let worms: Vec<(Entity, Option<f64>)> = world
        .query::<(Entity, &Bileworm)>()
        .iter(world)
        .filter(|(_, b)| b.evolves)
        .map(|(e, b)| (e, b.evolve_at))
        .collect();
    for (worm, at) in worms {
        match at {
            None => {
                let delay = if played > EVOLVE_MARK {
                    EVOLVE_LATE
                } else {
                    EVOLVE_MARK - played
                };
                if let Some(mut b) = world.get_mut::<Bileworm>(worm) {
                    b.evolve_at = Some(now + delay);
                }
            }
            Some(at) if now >= at => {
                if let Some(mut b) = world.get_mut::<Bileworm>(worm) {
                    b.evolves = false;
                }
                // A burrowing worm is off the map: it evolves once it is back.
                if world.get::<Stat>(worm) == Some(&Stat::Dead)
                    || world.get::<TilePos>(worm).is_none()
                {
                    if world.get::<TilePos>(worm).is_none()
                        && let Some(mut b) = world.get_mut::<Bileworm>(worm)
                    {
                        b.evolves = true;
                        b.evolve_at = Some(now + EVOLVE_LATE);
                    }
                    continue;
                }
                let Some(&pos) = world.get::<TilePos>(worm) else {
                    continue;
                };
                let text = format!(
                    "{} эволюционирует в вилечервя!",
                    capitalize(&name(world, worm))
                );
                visible(world, pos, Span::Warning, text);
                crate::transform::transform_into_mob(world, worm, VILEWORM, false);
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scared_or_crowded_worm_resurfaces() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let worm = world.spawn(TilePos::new(5, 5, 1)).id();
        let near = world.spawn(TilePos::new(7, 5, 1)).id();
        let far = world.spawn(TilePos::new(12, 5, 1)).id();
        attach(&mut world, worm, super::super::BILEWORM);
        assert!(should_resurface(&world, worm, Some(near), 0.0));
        assert!(!should_resurface(&world, worm, Some(far), 0.0));
        attacked(&mut world, worm);
        assert!(should_resurface(&world, worm, Some(far), 0.0));
        spewed(&mut world, worm, 10.0);
        assert!(!should_resurface(&world, worm, Some(far), 11.0));
        assert!(should_resurface(&world, worm, Some(far), 12.0));
    }
}
