//! Watchers (server), after tg `code/modules/mob/living/basic/lavaland/watcher/`: their blasts'
//! `on_hit` (`watcher_projectiles.dm`, with the ice demon's and the basilisk's), the gaze
//! (`watcher_gaze.dm`) and the diamond magnet (`magnet`, `content_barfer`).
//!
//! - Blasts ([`blast_hit`]): `/obj/projectile/temp` moves a carbon's body temperature by twice
//!   its `temperature` (-50; the magmawing's +200, the ice demon's -75); the watcher's slows the
//!   living for 5 s (`freezing_blast`), the magmawing's sets them alight (0.1 fire stacks), the
//!   icewing's freezes them for 0.8 s (`freon/watcher`) unless they resist cold.
//! - The gaze ([`start_gaze`]): its eye glows for 1.6 s while it holds still (`do_after`), then
//!   every conscious living mob within 7 tiles that sees it and faces it (`dir & get_dir`) is
//!   flashed (intensity 4, 3 s) and confused for 12 s; the magmawing's glare paralyzes for 3 s,
//!   10 fire stacks and alight; the icewing's freezes for 5 s and throws them 3 tiles away. The
//!   watcher is then stunned 1.5 s; 20 s cooldown. Its AI glares at a target held 5 s, and it
//!   glares back at whoever hurts it (`revenge_ability`). Above it the eye opens, pulses after
//!   0.8 s, flashes and closes for 0.8 s (`eldritch.dmi`): yellow for most, red for those it is
//!   about to catch (an alternate appearance, kept up to date while it glows); a flashed viewer
//!   gets the flash over them.
//! - A player's watcher has the gaze as a button (`Disorienting Gaze`, `Searing Glare`,
//!   `Cold Stare`); its shots are its clicks (`crate::mobs::ranged`).
//! - A living watcher's eye glows (`watcher_emissive`, `watcher_emissive_bloom`).
//! - Every second a living watcher pulls diamonds (ore, sheets) and survival pens within 5 tiles
//!   one step closer; next to it they vanish into its body, and come out when it dies.
// shortcut: no parry (`parriable_projectile`, combat's); worn insulation does not
// soften the blasts' cold (as the temperature gun's beams, `crate::projectile_special`). tg's
// icewing checks are inverted (`!HAS_TRAIT(TRAIT_RESISTCOLD)` returns): here they spare the
// cold-resistant.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::{IconIndex, is_under};
use ss13_net::server::Networked;
use ss13_shared::chat::Span;
use ss13_shared::{ABOVE_LIGHTING_PLANE, Appearance, Dir, Facing, Layer, MouseOpacity, TilePos};
use ss13_world::SpatialIndex;

use ss13_tgui::server::{UiActed, UiSystems};

use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::alt_appearance::{Seers, add_alt_appearance, remove_alt_appearance};
use crate::server::PlayerMob;

use super::abilities::{alive, capitalize, name, now, tell, visible};
use crate::health::Stat;
use crate::status_effects::Incap;

pub const WATCHER: &str = "/mob/living/basic/mining/watcher";
const MAGMAWING: &str = "/mob/living/basic/mining/watcher/magmawing";
const ICEWING: &str = "/mob/living/basic/mining/watcher/icewing";
const BLAST: &str = "/obj/projectile/temp/watcher";
const MAGMA_BLAST: &str = "/obj/projectile/temp/watcher/magma_wing";
const ICE_BLAST: &str = "/obj/projectile/temp/watcher/ice_wing";
const DEMON_BLAST: &str = "/obj/projectile/temp/ice_demon";
/// `temperature` of the blasts.
const BLAST_TEMP: f64 = -50.0;
const MAGMA_TEMP: f64 = 200.0;
const DEMON_TEMP: f64 = -75.0;
/// `magma_wing/apply_status`: `adjust_fire_stacks(0.1)`.
const MAGMA_STACKS: f32 = 0.1;
/// `/datum/status_effect/freon/watcher` and `extended`.
const ICE_BLAST_FREEZE: f32 = 0.8;
const GAZE_FREEZE: f32 = 5.0;
/// `watcher_gaze`: `effect_radius`, `wait_delay`, `cooldown_time`, the owner's stun.
const GAZE_RADIUS: u32 = 7;
const GAZE_WINDUP: f64 = 1.6;
const GAZE_COOLDOWN: f64 = 20.0;
const GAZE_SELF_STUN: f32 = 1.5;
/// `apply_effect`: `flash_act(intensity = 4, length = 3 SECONDS)`, `set_confusion_if_lower`.
const FLASH_INTENSITY: i32 = 4;
const FLASH_SECS: f32 = 3.0;
const CONFUSION_SECS: f32 = 12.0;
/// The fire glare: `Paralyze(3 SECONDS)`, `adjust_fire_stacks(10)`.
const GLARE_PARALYZE: f32 = 3.0;
const GLARE_STACKS: f32 = 10.0;
/// The cold stare's `max_throw`.
const STARE_THROW: u32 = 3;
/// `show_indicator_overlay`: `eldritch.dmi`, `animation_time`, `ABOVE_ALL_MOB_LAYER`,
/// `pixel_z = 28`.
const EYE_DMI: &str = "icons/effects/eldritch.dmi";
const EYE_STAGE: f64 = 0.8;
const EYE_LAYER: f32 = 4.7;
const EYE_RISE: i16 = 28;
const EYE_KEY: &str = "watcher_gaze";
/// The gaze's button: `actions_animal.dmi` `gaze` on `bg_demon` with its border.
const GAZE_ID: &str = "watcher_gaze";
const ACTIONS_DMI: &str = "icons/mob/actions/actions_animal.dmi";
const BACKGROUNDS_DMI: &str = "icons/mob/actions/backgrounds.dmi";
/// The AI's `bb_key_at_least(BB_BASIC_MOB_HAS_TARGET_TIME, 5 SECONDS)`.
pub const GAZE_AFTER: f64 = 5.0;
/// `magnet`: `pull_range`, processed by `SSdcs` (1 s); the watcher's `wanted_objects`.
const PULL_RANGE: i32 = 5;
const PULL_SECS: f64 = 1.0;
const WANTED: [&str; 3] = [
    "/obj/item/stack/sheet/mineral/diamond",
    "/obj/item/stack/ore/diamond",
    "/obj/item/pen/survival",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GazeKind {
    /// `watcher_gaze`: flash and confuse.
    Disorienting,
    /// `watcher_gaze/fire`.
    Searing,
    /// `watcher_gaze/ice`.
    Cold,
}

/// A watcher's gaze ability and its belly.
#[derive(Component, Clone, Debug)]
pub struct Watcher {
    pub gaze: GazeKind,
    pub ready_at: f64,
    /// The glow under way: when it fires and where the watcher must still be.
    pub glowing: Option<(f64, TilePos)>,
    /// What it swallowed: type and stack amount.
    pub eaten: Vec<(String, u32)>,
    next_pull: f64,
    /// The indicator over it, its next stage (when, state; empty: gone) and the flashes on
    /// the flashed.
    eye: Option<Entity>,
    eye_next: Option<(f64, &'static str)>,
    flashes: Vec<Entity>,
    /// `tracked_mobs` that are under threat: they see the red eye.
    tracked: Vec<Entity>,
    /// Its emissive eye is on.
    glow: bool,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            (gazes, magnets)
                .run_if(any_with_component::<Watcher>)
                .before(crate::health::HealthSystems),
            logins.after(crate::health::HealthSystems),
            trigger_buttons.in_set(UiSystems::Handle),
        ),
    );
}

/// A player's watcher gets its gaze button (`gaze.Grant(src)`).
fn logins(new: Query<Entity, (Added<PlayerMob>, With<Watcher>)>, mut commands: Commands) {
    for mob in &new {
        commands.queue(move |world: &mut World| {
            let Ok(mut e) = world.get_entity_mut(mob) else {
                return;
            };
            // A fresh component opens the HUD for the new client.
            e.remove::<ActionButtons>();
            refresh_button(world, mob);
        });
    }
}

fn refresh_button(world: &mut World, mob: Entity) {
    let Some((kind, ready_at, glowing)) = world
        .get::<Watcher>(mob)
        .map(|w| (w.gaze, w.ready_at, w.glowing.is_some()))
    else {
        return;
    };
    if world.get::<PlayerMob>(mob).is_none() {
        return;
    }
    let icon = |dmi: &str, state: &str| {
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(dmi, state))
    };
    let name = match kind {
        GazeKind::Disorienting => "Disorienting Gaze",
        GazeKind::Searing => "Searing Glare",
        GazeKind::Cold => "Cold Stare",
    };
    let button = ActionButton {
        id: GAZE_ID.to_owned(),
        name: name.to_owned(),
        icon: icon(ACTIONS_DMI, "gaze"),
        background: icon(BACKGROUNDS_DMI, "bg_demon"),
        border: icon(BACKGROUNDS_DMI, "bg_demon_border"),
        available: alive(world, mob) && !glowing,
        cooldown: 0.0,
        active: false,
        maptext: None,
    };
    // `StartCooldown(360 SECONDS)` while it glows.
    let ready = if ready_at.is_finite() {
        ready_at
    } else {
        now(world) + 360.0
    };
    set_buttons(world, mob, vec![(button, ready)]);
}

/// The button's `Trigger`: checked again at the moment of effect.
fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .filter(|a| a.act == GAZE_ID)
        .map(|a| (a.client, a.actor, a.source))
        .collect();
    for (client, actor, source) in pending {
        if actor != source || world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client) {
            continue;
        }
        start_gaze(world, actor);
    }
}

pub(super) fn attach(world: &mut World, mob: Entity, path: &str) {
    if !is_under(path, WATCHER) {
        return;
    }
    let gaze = if is_under(path, MAGMAWING) {
        GazeKind::Searing
    } else if is_under(path, ICEWING) {
        GazeKind::Cold
    } else {
        GazeKind::Disorienting
    };
    world.entity_mut(mob).insert(Watcher {
        gaze,
        ready_at: 0.0,
        glowing: None,
        eaten: Vec::new(),
        next_pull: 0.0,
        eye: None,
        eye_next: None,
        flashes: Vec::new(),
        tracked: Vec::new(),
        glow: false,
    });
}

/// `content_barfer`: what it swallowed falls out.
pub(super) fn on_death(world: &mut World, mob: Entity, pos: TilePos) {
    let Some(eaten) = world
        .get_mut::<Watcher>(mob)
        .map(|mut w| std::mem::take(&mut w.eaten))
    else {
        return;
    };
    for (path, amount) in eaten {
        if is_under(&path, "/obj/item/stack") {
            crate::construction::spawn_stack(world, &path, pos, amount);
        } else {
            crate::construction::spawn_obj(world, &path, pos);
        }
    }
}

/// The gaze holds the watcher still.
pub(super) fn channeling(world: &World, mob: Entity) -> bool {
    world
        .get::<Watcher>(mob)
        .is_some_and(|w| w.glowing.is_some())
}

/// `/obj/projectile/temp` `on_hit`: a carbon's body temperature (no insulation here: twice the
/// `temperature`).
fn chill(world: &mut World, target: Entity, temperature: f64) {
    if let Some(mut body) = world.get_mut::<crate::breath::Respiration>(target) {
        body.bodytemperature = (body.bodytemperature + 2.0 * temperature).max(0.0);
    }
}

fn living(world: &World, e: Entity) -> bool {
    world.get::<Stat>(e).is_some_and(|s| *s != Stat::Dead)
}

/// The watchers' and the ice demon's blasts hitting `target`; false for other projectiles.
pub fn blast_hit(world: &mut World, path: &str, target: Entity) -> bool {
    if path == DEMON_BLAST {
        chill(world, target, DEMON_TEMP);
        return true;
    }
    if !is_under(path, BLAST) {
        return false;
    }
    let magma = is_under(path, MAGMA_BLAST);
    chill(world, target, if magma { MAGMA_TEMP } else { BLAST_TEMP });
    if world.get::<Stat>(target).is_none() {
        return true;
    }
    if magma {
        crate::fire::adjust_fire_stacks(world, target, MAGMA_STACKS);
        crate::fire::ignite_mob(world, target);
    } else if is_under(path, ICE_BLAST) {
        if !crate::breath::BodyLife::of(world, target).resist_cold {
            crate::freon::freeze(world, target, Some(ICE_BLAST_FREEZE), false);
        }
    } else {
        crate::curses::apply_freezing_blast(world, target);
    }
    true
}

pub fn gaze_ready(world: &World, mob: Entity, now: f64) -> bool {
    world
        .get::<Watcher>(mob)
        .is_some_and(|w| w.glowing.is_none() && now >= w.ready_at)
        && alive(world, mob)
}

/// `watcher_gaze/Activate`: the eye starts glowing. False when it cannot.
pub fn start_gaze(world: &mut World, mob: Entity) -> bool {
    let now = now(world);
    if !gaze_ready(world, mob, now) {
        return false;
    }
    let Some(&at) = world.get::<TilePos>(mob) else {
        return false;
    };
    if let Some(mut w) = world.get_mut::<Watcher>(mob) {
        w.glowing = Some((now + GAZE_WINDUP, at));
        // `StartCooldown(360 SECONDS)` while it glows; the real one starts at the end.
        w.ready_at = f64::INFINITY;
        w.tracked.clear();
    }
    show_eye(
        world,
        mob,
        at,
        "eye_open",
        Some((now + EYE_STAGE, "eye_pulse")),
    );
    refresh_button(world, mob);
    let who = capitalize(&name(world, mob));
    visible(
        world,
        at,
        Span::Warning,
        format!("Глаз {who} зловеще светится!"),
    );
    true
}

/// `revenge_ability`: a watcher without a mind glares back at a valid attacker.
pub fn revenge(world: &mut World, victim: Entity, attacker: Entity) {
    if world.get::<Watcher>(victim).is_none()
        || world.get::<crate::server::PlayerMob>(victim).is_some()
        || attacker == victim
        || !living(world, attacker)
        || crate::mobs::same_faction(world, victim, attacker)
    {
        return;
    }
    start_gaze(world, victim);
}

/// `valid_target`: conscious, not the watcher, facing it.
fn facing_it(world: &World, viewer: Entity, viewer_pos: TilePos, owner_pos: TilePos) -> bool {
    let conscious = world.get::<Stat>(viewer) == Some(&Stat::Conscious)
        && !crate::status_effects::knocked_out(world, viewer);
    let Some(towards) = crate::mobs::ai::movement::dir_towards(viewer_pos, owner_pos) else {
        return false;
    };
    let facing = world.get::<Facing>(viewer).map_or(Dir::South, |f| f.0);
    conscious && (facing as u8) & (towards as u8) != 0
}

/// `trigger_effect`: everyone in sight facing the watcher.
fn trigger(world: &mut World, mob: Entity, kind: GazeKind, at: TilePos) {
    let range = GAZE_RADIUS as i32;
    let mut victims = Vec::new();
    {
        let index = world.resource::<SpatialIndex>();
        for dy in -range..=range {
            for dx in -range..=range {
                let pos = TilePos::new(at.x + dx, at.y + dy, at.z);
                for &e in index.on_tile(pos) {
                    if e != mob && world.get::<Stat>(e).is_some() {
                        victims.push((e, pos));
                    }
                }
            }
        }
    }
    let who = name(world, mob);
    let now = now(world);
    show_eye(
        world,
        mob,
        at,
        "eye_flash",
        Some((now + EYE_STAGE, "eye_close")),
    );
    for (viewer, pos) in victims {
        if !crate::mobs::ai::behaviors::can_see(world, pos, at, GAZE_RADIUS)
            || !facing_it(world, viewer, pos, at)
        {
            continue;
        }
        match kind {
            GazeKind::Disorienting => {
                if !crate::vision::flash_act(
                    world,
                    viewer,
                    FLASH_INTENSITY,
                    false,
                    true,
                    FLASH_SECS,
                ) {
                    continue;
                }
                if let Some(mut e) = crate::status_effects::effects_mut(world, viewer) {
                    e.set_confusion_if_lower(CONFUSION_SECS);
                }
                tell(
                    world,
                    viewer,
                    Span::Warning,
                    format!("Вас ослепляет пронзительный взгляд {who}!"),
                );
            }
            GazeKind::Searing => {
                tell(
                    world,
                    viewer,
                    Span::Warning,
                    format!("Испепеляющий взгляд {who} валит вас с ног!"),
                );
                crate::status_effects::apply(world, viewer, Incap::Paralyze, GLARE_PARALYZE);
                crate::fire::adjust_fire_stacks(world, viewer, GLARE_STACKS);
                crate::fire::ignite_mob(world, viewer);
            }
            GazeKind::Cold => {
                if crate::breath::BodyLife::of(world, viewer).resist_cold {
                    continue;
                }
                tell(
                    world,
                    viewer,
                    Span::Warning,
                    format!("Вас отбрасывает сила холодного взгляда {who}!"),
                );
                crate::freon::freeze(world, viewer, Some(GAZE_FREEZE), false);
                // `get_edge_target_turf(owner, get_dir(owner, get_step_away(viewer, owner)))`.
                if let Some(dir) = crate::mobs::ai::movement::dir_towards(at, pos) {
                    let edge = (0..STARE_THROW).fold(pos, |p, _| p.step(dir));
                    crate::throw::throw_at(world, viewer, edge, STARE_THROW, 1.0);
                }
            }
        }
        // `flick_overlay_global` of `eye_flash` on a flashed viewer with a client.
        if world.get::<crate::server::PlayerMob>(viewer).is_some()
            && let Some(look) = eye_look(world, "eye_flash", 0)
        {
            let flash = world
                .spawn((Name::new("eye_flash"), pos, look, Networked))
                .id();
            if let Some(mut w) = world.get_mut::<Watcher>(mob) {
                w.flashes.push(flash);
            }
        }
    }
    crate::status_effects::set(world, mob, Incap::Stun, GAZE_SELF_STUN);
}

/// `show_indicator_overlay` (`[state]_y` for most, `[state]` for the tracked) over the watcher
/// at `at`, with its next stage.
fn show_eye(
    world: &mut World,
    mob: Entity,
    at: TilePos,
    state: &'static str,
    next: Option<(f64, &'static str)>,
) {
    clear_eye(world, mob, false);
    let tracked = world
        .get::<Watcher>(mob)
        .map(|w| w.tracked.clone())
        .unwrap_or_default();
    let eye = eye_look(world, &format!("{state}_y"), EYE_RISE).map(|look| {
        let eye = world.spawn((Name::new(state), at, look, Networked)).id();
        if let Some(red) = eye_look(world, state, EYE_RISE) {
            add_alt_appearance(
                world,
                eye,
                EYE_KEY,
                Seers {
                    mobs: tracked,
                    groups: 0,
                },
                red,
            );
        }
        eye
    });
    if let Some(mut w) = world.get_mut::<Watcher>(mob) {
        w.eye = eye;
        w.eye_next = next;
    }
}

/// `clear_current_overlay`; with `flashes`, the viewers' flashes too.
fn clear_eye(world: &mut World, mob: Entity, flashes: bool) {
    let (eye, gone) = match world.get_mut::<Watcher>(mob) {
        Some(mut w) => {
            w.eye_next = None;
            let gone = if flashes {
                std::mem::take(&mut w.flashes)
            } else {
                Vec::new()
            };
            (w.eye.take(), gone)
        }
        None => return,
    };
    for e in eye.into_iter().chain(gone) {
        if world.get_entity(e).is_ok() {
            world.despawn(e);
        }
    }
}

fn eye_look(world: &World, state: &str, rise: i16) -> Option<Appearance> {
    let icon_state = world.get_resource::<IconIndex>()?.get(EYE_DMI, state)?;
    Some(Appearance {
        icon_state,
        layer: Layer(EYE_LAYER),
        plane: ABOVE_LIGHTING_PLANE,
        color: None,
        pixel_offset: [0, rise],
        rotation: 0,
        overlays: vec![],
        mouse_opacity: MouseOpacity::Transparent,
        glide: 0,
        scale: [1.0, 1.0],
        filters: Vec::new(),
        maptext: None,
    })
}

/// `update_state` of the mobs in range while it glows: who is about to be caught.
fn track(world: &mut World, mob: Entity, at: TilePos) {
    let range = GAZE_RADIUS as i32;
    let mut caught = Vec::new();
    {
        let index = world.resource::<SpatialIndex>();
        for dy in -range..=range {
            for dx in -range..=range {
                let pos = TilePos::new(at.x + dx, at.y + dy, at.z);
                for &e in index.on_tile(pos) {
                    if e != mob
                        && world.get::<crate::server::PlayerMob>(e).is_some()
                        && facing_it(world, e, pos, at)
                    {
                        caught.push(e);
                    }
                }
            }
        }
    }
    let Some(w) = world.get::<Watcher>(mob) else {
        return;
    };
    if w.tracked == caught {
        return;
    }
    let eye = w.eye;
    let state = eye
        .and_then(|e| world.get::<Name>(e))
        .map(|n| n.as_str().to_owned());
    if let Some(mut w) = world.get_mut::<Watcher>(mob) {
        w.tracked = caught.clone();
    }
    if let (Some(eye), Some(state)) = (eye, state)
        && let Some(red) = eye_look(world, &state, EYE_RISE)
    {
        remove_alt_appearance(world, eye, EYE_KEY);
        add_alt_appearance(
            world,
            eye,
            EYE_KEY,
            Seers {
                mobs: caught,
                groups: 0,
            },
            red,
        );
    }
}

/// The glows: done ones fire (or fizzle if the watcher moved or went down), then the cooldown;
/// the indicator's stages.
// Cost: per tick, one pass over the watchers (tens on lavaland); a glowing one scans 15×15
// tiles (1.6 s per 20 s at most).
fn gazes(world: &mut World) {
    let now = now(world);
    // `update_overlays`: the eye glows while it lives.
    let glows: Vec<(Entity, bool, String)> = world
        .query::<(Entity, &Watcher, &Stat, &crate::mobs::BasicMob)>()
        .iter(world)
        .filter(|(_, w, s, _)| w.glow != (**s != Stat::Dead))
        .map(|(e, _, s, b)| (e, *s != Stat::Dead, b.def.icon.clone()))
        .collect();
    for (mob, on, icon) in glows {
        let states: &[&str] = if on {
            &["watcher_emissive", "watcher_emissive_bloom"]
        } else {
            &[]
        };
        super::set_emissive(world, mob, &icon, states);
        if let Some(mut w) = world.get_mut::<Watcher>(mob) {
            w.glow = on;
        }
    }
    let mut due = Vec::new();
    let mut glowing = Vec::new();
    let mut stages = Vec::new();
    for (e, w) in world.query::<(Entity, &Watcher)>().iter(world) {
        if let Some((fire_at, pos)) = w.glowing {
            if now >= fire_at {
                due.push((e, w.gaze, pos));
            } else {
                glowing.push((e, pos));
            }
        }
        if let Some((at, state)) = w.eye_next
            && now >= at
        {
            stages.push((e, state));
        }
    }
    for (mob, pos) in glowing {
        if world.get::<TilePos>(mob) == Some(&pos) && alive(world, mob) {
            track(world, mob, pos);
        } else {
            // The `do_after` failed: no flash.
            if let Some(mut w) = world.get_mut::<Watcher>(mob) {
                w.glowing = None;
                w.ready_at = now + GAZE_COOLDOWN;
                w.tracked.clear();
            }
            clear_eye(world, mob, true);
            refresh_button(world, mob);
        }
    }
    for (mob, state) in stages {
        let Some(&at) = world.get::<TilePos>(mob) else {
            continue;
        };
        if world
            .get::<Watcher>(mob)
            .is_some_and(|w| w.eye_next.is_none())
        {
            continue;
        }
        match state {
            "eye_pulse" => show_eye(world, mob, at, state, None),
            "eye_close" => {
                if let Some(mut w) = world.get_mut::<Watcher>(mob) {
                    w.tracked.clear();
                }
                show_eye(world, mob, at, state, Some((now + EYE_STAGE, "")));
            }
            _ => clear_eye(world, mob, true),
        }
    }
    for (mob, kind, pos) in due {
        if let Some(mut w) = world.get_mut::<Watcher>(mob) {
            w.glowing = None;
            w.ready_at = now + GAZE_COOLDOWN;
        }
        refresh_button(world, mob);
        let still = world.get::<TilePos>(mob) == Some(&pos)
            && alive(world, mob)
            && !crate::status_effects::incapacitation(world, mob).incapacitated;
        if still {
            trigger(world, mob, kind, pos);
        } else {
            clear_eye(world, mob, true);
        }
    }
}

/// `magnet/process` of the living watchers.
// Cost: once a second per living watcher, an 11×11 tile scan of the spatial index.
fn magnets(world: &mut World) {
    let now = now(world);
    let due: Vec<(Entity, TilePos)> = world
        .query::<(Entity, &Watcher, &TilePos, &Stat)>()
        .iter(world)
        .filter(|(_, w, _, s)| now >= w.next_pull && **s != Stat::Dead)
        .map(|(e, _, p, _)| (e, *p))
        .collect();
    for (mob, at) in due {
        if let Some(mut w) = world.get_mut::<Watcher>(mob) {
            w.next_pull = now + PULL_SECS;
        }
        let mut wanted = Vec::new();
        {
            let index = world.resource::<SpatialIndex>();
            for dy in -PULL_RANGE..=PULL_RANGE {
                for dx in -PULL_RANGE..=PULL_RANGE {
                    let pos = TilePos::new(at.x + dx, at.y + dy, at.z);
                    if pos == at {
                        continue;
                    }
                    for &e in index.on_tile(pos) {
                        let is_wanted = world
                            .get::<DmItem>(e)
                            .is_some_and(|i| WANTED.iter().any(|w| is_under(&i.path, w)));
                        if is_wanted {
                            wanted.push((e, pos));
                        }
                    }
                }
            }
        }
        for (item, pos) in wanted {
            if pos.chebyshev(at) == Some(1) {
                consume(world, mob, item, at);
            } else if let Some(dir) = crate::mobs::ai::movement::dir_towards(pos, at) {
                step_item(world, item, dir);
            }
        }
    }
}

/// `Move(get_step_towards)`: a diagonal as two cardinal steps, either order.
fn step_item(world: &mut World, item: Entity, dir: Dir) {
    let step = |world: &mut World, d| crate::pull::step_passing(world, item, d, |_, _| false);
    let (dx, dy) = dir.offset();
    if dx == 0 || dy == 0 {
        let _ = step(world, dir);
        return;
    }
    let v = if dy > 0 { Dir::North } else { Dir::South };
    let h = if dx > 0 { Dir::East } else { Dir::West };
    if step(world, v).is_ok() {
        let _ = step(world, h);
    } else if step(world, h).is_ok() {
        let _ = step(world, v);
    }
}

/// `consume`: "seems to vanish into" the watcher.
fn consume(world: &mut World, mob: Entity, item: Entity, at: TilePos) {
    let Some(path) = world.get::<DmItem>(item).map(|i| i.path.clone()) else {
        return;
    };
    let amount = crate::tools::stack_amount(world, item);
    let text = format!(
        "{} словно исчезает в теле {}!",
        capitalize(&name(world, item)),
        name(world, mob)
    );
    world.despawn(item);
    if let Some(mut w) = world.get_mut::<Watcher>(mob) {
        w.eaten.push((path, amount));
    }
    visible(world, at, Span::Warning, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaze_kinds_follow_the_wings() {
        let mut world = World::new();
        let plain = world.spawn_empty().id();
        let magma = world.spawn_empty().id();
        attach(&mut world, plain, WATCHER);
        attach(&mut world, magma, MAGMAWING);
        assert_eq!(
            world.get::<Watcher>(plain).unwrap().gaze,
            GazeKind::Disorienting
        );
        assert_eq!(world.get::<Watcher>(magma).unwrap().gaze, GazeKind::Searing);
    }
}
