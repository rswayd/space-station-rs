//! The janitor cyborg's auto-wash (server), after tg `/datum/action/toggle_buffer`
//! (`code/modules/mob/living/silicon/robot/robot_model.dm`) and `/datum/looping_sound/wash`.
//!
//! - The janitor model grants "Activate Auto-Wash" (`be_transformed_to`); it goes with the
//!   model.
//! - Off: after a 4 s toggle cooldown and with water in the model's bucket, the wash revs up
//!   for a 4 s do_after (its sound starts, the cyborg rumbles); pressing again meanwhile
//!   cancels it ("activation cancelled!"). Then the cyborg moves at `auto_wash` slowdown 3 and
//!   every step (and the start) cleans its tile: a `CLEAN_SCRUB` wash with 1 u of a cleaning
//!   reagent, the floor exposed to the bucket (at most 10 u worth), 2 u used.
//! - On: "de-activating auto-wash...": cleaning stops at once, the sound runs to its next
//!   sound and the cyborg rumbles 2.6 s longer, then the slowdown goes. An empty bucket
//!   switches it off the same way.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_shared::TilePos;
use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
use ss13_world::Moved;

use super::chassis::ChassisJob;
use super::cyborg::{Cyborg, model_modules};
use crate::balloon::balloon_alert;
use crate::chem::{Chem, Reagents};
use crate::construction::Job;
use crate::looping_sound::defs::WASH;
use crate::obj_damage::is_under;
use crate::tools::{Actor, DoAfter, now};

/// The action button's id.
pub const BUTTON: &str = "toggle_buffer";
pub const JANITOR: &str = "/obj/item/robot_model/janitor";
const BUCKET: &str = "/obj/item/reagent_containers/cup/bucket";
const ACTIONS_DMI: &str = "icons/mob/actions/actions_silicon.dmi";
/// `/datum/movespeed_modifier/auto_wash`.
const SPEED_MOD: &str = "auto_wash";
const SLOWDOWN: f32 = 3.0;
/// `toggle_cooldown` on activation, seconds.
const TOGGLE_COOLDOWN: f64 = 4.0;
/// The rev-up `do_after`, deciseconds.
const REV_UP_DS: f32 = 40.0;
/// What the wind-down adds to the sound's time left, seconds.
const WIND_DOWN: f64 = 2.6;
/// `REAGENT_CLEANS`.
const REAGENT_CLEANS: u32 = 1 << 7;

/// The action's state on a janitor cyborg.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct AutoWash {
    /// `buffer_on`: from activation until the wind-down ends.
    pub on: bool,
    /// Cleaning on every move (`COMSIG_MOVABLE_MOVED`), off at the start of the wind-down.
    pub cleaning: bool,
    /// `toggle_cooldown`.
    pub ready_at: f64,
    /// The wind-down's timers: the sound stops, then `turn_off_wash`.
    pub sound_off_at: Option<f64>,
    pub off_at: Option<f64>,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (clean_on_move, wind_down).run_if(any_with_component::<AutoWash>),
    )
    .add_observer(rev_up_ended);
}

/// `be_transformed_to` of the janitor model: the action is granted.
pub fn grant(world: &mut World, borg: Entity) {
    world.entity_mut(borg).insert(AutoWash::default());
    super::malf_modules::add_button(
        world,
        borg,
        BUTTON,
        "Activate Auto-Wash",
        (ACTIONS_DMI, "activate_wash"),
    );
}

/// The model's `Destroy`: the action goes, a running wash stops without its wind-down.
pub fn revoke(world: &mut World, borg: Entity) {
    let Some(state) = world.get::<AutoWash>(borg).copied() else {
        return;
    };
    if state.on {
        turn_off(world, borg);
    }
    crate::looping_sound::cancel(world, borg, WASH.path, false);
    crate::animation::play(world, borg, Animation::StopTransforms);
    world.entity_mut(borg).remove::<AutoWash>();
    super::malf_modules::remove_button(world, borg, BUTTON);
}

/// The model's bucket (`locate() in model.modules`).
fn bucket(world: &World, borg: Entity) -> Option<Entity> {
    model_modules(world, borg).into_iter().find(|&m| {
        world
            .get::<ss13_mapload::DmItem>(m)
            .is_some_and(|i| is_under(&i.path, BUCKET))
    })
}

fn bucket_volume(world: &World, borg: Entity) -> f32 {
    bucket(world, borg)
        .and_then(|b| world.get::<Reagents>(b))
        .map_or(0.0, |r| r.0.total_volume)
}

fn revving(world: &World, borg: Entity) -> bool {
    world
        .get::<DoAfter>(borg)
        .is_some_and(|d| d.job == Job::Cyborg(ChassisJob::AutoWash))
}

/// `allow_buffer_activate` while off.
fn allow(world: &mut World, borg: Entity) -> bool {
    if bucket_volume(world, borg) < 0.1 {
        balloon_alert(world, borg, borg, "bucket is empty!");
        return false;
    }
    true
}

/// `toggle_buffer/Trigger`.
pub fn trigger(world: &mut World, borg: Entity) {
    let Some(state) = world.get::<AutoWash>(borg).copied() else {
        return;
    };
    if world.get::<Cyborg>(borg).is_none() {
        return;
    }
    // `DOING_INTERACTION(owner, "auto_wash_toggle")` sets `block_buffer_change`, which the
    // rev-up's `extra_checks` turn into its cancellation.
    if revving(world, borg) {
        world.entity_mut(borg).remove::<DoAfter>();
        balloon_alert(world, borg, borg, "activation cancelled!");
        return;
    }
    let t = now(world);
    if state.on {
        if t < state.ready_at {
            balloon_alert(world, borg, borg, "auto-wash deactivating, please hold...");
            return;
        }
        balloon_alert(world, borg, borg, "de-activating auto-wash...");
        deactivate(world, borg);
        return;
    }
    if t < state.ready_at {
        balloon_alert(world, borg, borg, "auto-wash refreshing, please hold...");
        return;
    }
    if let Some(mut s) = world.get_mut::<AutoWash>(borg) {
        s.ready_at = t + TOGGLE_COOLDOWN;
    }
    if !allow(world, borg) {
        return;
    }
    // The action is the player's button: no player, no rev-up.
    let Some(client) = world
        .get::<crate::server::PlayerMob>(borg)
        .map(|p| p.client)
    else {
        return;
    };
    balloon_alert(world, borg, borg, "activating auto-wash...");
    crate::looping_sound::start(world, borg, &WASH);
    rumble(world, borg, 1.0, 17, 0, None);
    // `do_after` fails when the active module changes.
    let item = world
        .get::<crate::inventory::Inventory>(borg)
        .and_then(crate::inventory::Inventory::active_item);
    let actor = Actor {
        client,
        mob: borg,
        item,
    };
    if !crate::tools::do_after(
        world,
        actor,
        borg,
        REV_UP_DS,
        0,
        Job::Cyborg(ChassisJob::AutoWash),
    ) {
        crate::looping_sound::stop(world, borg, WASH.path);
        crate::animation::play(world, borg, Animation::StopTransforms);
    }
}

/// The rev-up's `do_after` done (`super::chassis::complete`): the wash goes on if the bucket
/// still allows it.
pub fn revved_up(world: &mut World, borg: Entity) {
    if world.get::<AutoWash>(borg).is_none() {
        return;
    }
    if !allow(world, borg) {
        crate::looping_sound::stop(world, borg, WASH.path);
        crate::animation::play(world, borg, Animation::StopTransforms);
        return;
    }
    activate(world, borg);
}

/// An interrupted rev-up ("Coward"): the sound stops and the rumble ends.
fn rev_up_ended(remove: On<Remove<DoAfter>>, actions: Query<&DoAfter>, mut commands: Commands) {
    let Ok(action) = actions.get(remove.entity) else {
        return;
    };
    if action.job != Job::Cyborg(ChassisJob::AutoWash) {
        return;
    }
    let (borg, ends_at) = (remove.entity, action.ends_at);
    commands.queue(move |world: &mut World| {
        if now(world) >= ends_at {
            return;
        }
        crate::looping_sound::stop(world, borg, WASH.path);
        crate::animation::play(world, borg, Animation::StopTransforms);
    });
}

/// `activate_wash`.
fn activate(world: &mut World, borg: Entity) {
    if let Some(mut s) = world.get_mut::<AutoWash>(borg) {
        s.on = true;
        s.cleaning = true;
    }
    crate::drugs::set_speed_mod(world, borg, SPEED_MOD, Some(SLOWDOWN));
    let jump = {
        let mut rng = world.get_resource_or_init::<crate::animation::AnimationRng>();
        [pixel_roll(&mut rng, 7.0), pixel_roll(&mut rng, 7.0)]
    };
    // tg's 100 random poses loop here as the most a transform animation may have.
    rumble(
        world,
        borg,
        2.0,
        ss13_shared::animation::MAX_ANIMATION_STEPS - 1,
        0,
        Some(jump),
    );
    if !crate::looping_sound::is_active(world, borg, WASH.path) {
        crate::looping_sound::start(world, borg, &WASH);
    }
    clean(world, borg);
    set_button(world, borg, true);
}

/// `deactivate_wash`: cleaning stops now, the rest after the sound's next sound and 2.6 s.
fn deactivate(world: &mut World, borg: Entity) {
    let t = now(world);
    let time_left = crate::looping_sound::time_left(world, borg, WASH.path).unwrap_or(0.0);
    let finished_by = time_left + WIND_DOWN;
    if let Some(mut s) = world.get_mut::<AutoWash>(borg) {
        s.ready_at = t + finished_by;
        s.cleaning = false;
        s.sound_off_at = Some(t + time_left);
        s.off_at = Some(t + finished_by);
    }
    // One 0.1 s pose per decisecond until the end, then 0.2 s back to rest.
    let poses = ((finished_by * 10.0) as usize)
        .saturating_sub(1)
        .min(ss13_shared::animation::MAX_ANIMATION_STEPS - 2);
    rumble(world, borg, 1.0, poses, 1, None);
}

/// `turn_off_wash`.
fn turn_off(world: &mut World, borg: Entity) {
    if let Some(mut s) = world.get_mut::<AutoWash>(borg) {
        s.on = false;
        s.cleaning = false;
        s.off_at = None;
    }
    crate::drugs::set_speed_mod(world, borg, SPEED_MOD, None);
    set_button(world, borg, false);
}

/// The wind-down's timers.
fn wind_down(world: &mut World) {
    let t = now(world);
    let mut q = world.query::<(Entity, &AutoWash)>();
    let due: Vec<(Entity, AutoWash)> = q
        .iter(world)
        .filter(|(_, s)| {
            s.sound_off_at.is_some_and(|at| t >= at) || s.off_at.is_some_and(|at| t >= at)
        })
        .map(|(e, s)| (e, *s))
        .collect();
    for (borg, state) in due {
        if state.sound_off_at.is_some_and(|at| t >= at) {
            if let Some(mut s) = world.get_mut::<AutoWash>(borg) {
                s.sound_off_at = None;
            }
            crate::looping_sound::stop(world, borg, WASH.path);
        }
        if state.off_at.is_some_and(|at| t >= at) {
            turn_off(world, borg);
        }
    }
}

/// `COMSIG_MOVABLE_MOVED` -> `clean` while cleaning.
fn clean_on_move(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    let moved: Vec<Entity> = cursor
        .read(world.resource::<Messages<Moved>>())
        .map(|m| m.entity)
        .collect();
    for borg in moved {
        if world.get::<AutoWash>(borg).is_some_and(|s| s.cleaning) {
            clean(world, borg);
        }
    }
}

/// `toggle_buffer/clean`: the tile under the cyborg.
pub fn clean(world: &mut World, borg: Entity) {
    let holder =
        bucket(world, borg).and_then(|b| world.get::<Reagents>(b).map(|r| (b, r.0.clone())));
    let Some((bucket, holder)) = holder.filter(|(_, h)| h.total_volume >= 0.1) else {
        balloon_alert(world, borg, borg, "bucket is empty, de-activating...");
        deactivate(world, borg);
        return;
    };
    let Some(&pos) = world.get::<TilePos>(borg) else {
        return;
    };
    let Some(turf) = crate::construction::turf_at(world, pos) else {
        return;
    };
    let cleans = world.get_resource::<Chem>().is_some_and(|chem| {
        holder
            .reagents
            .iter()
            .any(|r| r.volume >= 1.0 && chem.0.def(r.id).chemical_flags & REAGENT_CLEANS != 0)
    });
    if cleans {
        crate::janitor::wash(world, turf, crate::janitor::CLEAN_SCRUB);
    }
    crate::janitor::expose(world, turf, &holder, (10.0 / holder.total_volume).min(1.0));
    // `reaction()` uses nothing up.
    if let Some(mut reagents) = world.get_mut::<Reagents>(bucket) {
        reagents.0.remove_all(2.0);
    }
}

/// `update_button_name`, `apply_button_icon`.
fn set_button(world: &mut World, borg: Entity, on: bool) {
    let Some(mut list) = world
        .get::<crate::actions::ActionButtons>(borg)
        .map(|b| b.0.clone())
    else {
        return;
    };
    let (name, state) = if on {
        ("De-Activate Auto-Wash", "deactivate_wash")
    } else {
        ("Activate Auto-Wash", "activate_wash")
    };
    let icon = world
        .get_resource::<ss13_mapload::IconIndex>()
        .and_then(|i| i.get(ACTIONS_DMI, state));
    for (b, _) in &mut list {
        if b.id == BUTTON {
            b.name = name.to_owned();
            b.icon = icon;
        }
    }
    crate::actions::set_buttons(world, borg, list);
}

/// `rand(-amplitude, amplitude)`, whole pixels.
fn pixel_roll(rng: &mut crate::animation::AnimationRng, amplitude: f32) -> f32 {
    ((rng.signed_unit() + 1.0) / 2.0 * (2.0 * amplitude + 1.0))
        .floor()
        .min(2.0 * amplitude)
        - amplitude
}

/// tg's rumbles: `animate(pixel to base, 0.1 s)`, then `poses` random poses of `amplitude`
/// pixels 0.1 s each, looping `loops` times (0: until replaced), from `jump` when given (the
/// pixel offset set just before). Replaces the cyborg's other transform animations.
fn rumble(
    world: &mut World,
    borg: Entity,
    amplitude: f32,
    poses: usize,
    loops: u16,
    jump: Option<[f32; 2]>,
) {
    let mut steps = vec![AnimationStep::rest(1.0)];
    {
        let mut rng = world.get_resource_or_init::<crate::animation::AnimationRng>();
        for _ in 0..poses {
            let offset = [
                pixel_roll(&mut rng, amplitude),
                pixel_roll(&mut rng, amplitude),
            ];
            steps.push(AnimationStep {
                offset,
                ..AnimationStep::rest(1.0)
            });
        }
    }
    // The wind-down ends at rest over 0.2 s.
    if loops == 1 {
        steps.push(AnimationStep::rest(2.0));
    }
    crate::animation::play(world, borg, Animation::StopTransforms);
    if let Some(offset) = jump {
        crate::animation::play(
            world,
            borg,
            Animation::Transform(TransformAnimation {
                steps: vec![
                    AnimationStep {
                        offset,
                        ..AnimationStep::rest(0.0)
                    },
                    AnimationStep::rest(1.0),
                ],
                loops: 1,
            }),
        );
    }
    crate::animation::play(
        world,
        borg,
        Animation::Transform(TransformAnimation { steps, loops }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wind_down_stops_cleaning_at_once_and_the_slowdown_after() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let borg = world.spawn(AutoWash::default()).id();
        activate_state(&mut world, borg);
        assert_eq!(
            world
                .get::<crate::health::MoveSpeedModifier>(borg)
                .map(|m| m.0),
            Some(SLOWDOWN)
        );
        deactivate(&mut world, borg);
        let state = *world.get::<AutoWash>(borg).unwrap();
        assert!(state.on && !state.cleaning, "{state:?}");
        // No sound running: only the 2.6 s.
        assert_eq!(state.off_at, Some(WIND_DOWN));
        assert_eq!(state.ready_at, WIND_DOWN);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f64(1.0));
        wind_down(&mut world);
        assert!(world.get::<AutoWash>(borg).unwrap().on);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f64(2.0));
        wind_down(&mut world);
        let state = *world.get::<AutoWash>(borg).unwrap();
        assert!(!state.on && state.off_at.is_none(), "{state:?}");
        assert_eq!(
            world
                .get::<crate::health::MoveSpeedModifier>(borg)
                .map(|m| m.0),
            Some(0.0)
        );
    }

    /// `activate_wash` without the tile cleaning (no map here).
    fn activate_state(world: &mut World, borg: Entity) {
        if let Some(mut s) = world.get_mut::<AutoWash>(borg) {
            s.on = true;
            s.cleaning = true;
        }
        crate::drugs::set_speed_mod(world, borg, SPEED_MOD, Some(SLOWDOWN));
    }

    #[test]
    fn pixel_rolls_are_whole_and_in_range() {
        let mut rng = crate::animation::AnimationRng::default();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..500 {
            let p = pixel_roll(&mut rng, 2.0);
            assert_eq!(p.fract(), 0.0);
            assert!((-2.0..=2.0).contains(&p), "{p}");
            seen.insert(p as i32);
        }
        assert_eq!(seen.len(), 5);
    }
}
