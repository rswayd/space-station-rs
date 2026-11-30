//! Geese (server), after tg `/mob/living/basic/goose` and Birdboat (`goose/vomit`)
//! (`farm_animals/goose/goose.dm`, `goose_vomit.dm`, `targeting_strategies/goose_edible.dm`,
//! `elements/content_barfer.dm`).
//!
//! - A goose ([`Goose`]) eats only food and plastic (`goose_edible`, through
//!   `crate::mobs::eating`): its AI looks 4 tiles around every 10 s (Birdboat every 0.5 s), and
//!   it takes them from the hand out of combat mode. Nothing while it panics (choking or
//!   throwing up).
//! - Plastic is swallowed whole ([`InGoose`]) and the goose chokes: jittering and wheezing for
//!   30 s, then it dies. Birdboat chokes only 75% of the time; otherwise it gags and throws up
//!   5 s later.
//! - A goose eats food up; Birdboat keeps it inside (`conserve_food`), refuses more past 50
//!   things ("looks too full", at most once per 5 s), and every meal makes each step likelier
//!   to set it off throwing up (+1%, +3% and 0.2 s longer for gross food).
//! - Throwing up (`goose_vomit`, Birdboat's action, also a button for its player): the
//!   `vomit` sprite, 1.3 s later 2.5 s (and the extra) of a thing or a mess every second (and
//!   every step) while it staggers about at 80%, then the rest flung out 2-8 tiles every 0.2 s
//!   until it is empty.
//! - A dead goose throws up a mess and everything inside comes out, most of it a tile away
//!   (`content_barfer`).
// shortcut: Birdboat swallows a whole stack of edible things (tg splits one off): only plastic
// sheets come in stacks a goose wants, and those are swallowed whole in tg too. Birdboat's 5%
// deadchat control (`deadchat_plays`) waits for deadchat control (`docs/parity/mobs/ghosts.md`).

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmFood, DmItem, DmMaterials, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Dir, TilePos};
use ss13_tgui::server::{UiActed, UiSystems};
use ss13_world::{MoveRequest, Moved};

use super::BasicMob;
use super::ai::{AiController, Key};
use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::combat::CombatRng;
use crate::health::Stat;
use crate::inventory::{CarriedBy, Inventory};
use crate::server::PlayerMob;

const GOOSE: &str = "/mob/living/basic/goose";
const BIRDBOAT: &str = "/mob/living/basic/goose/vomit";
const PLASTIC: &str = "/datum/material/plastic";
/// `GOOSE_SATIATED`.
const SATIATED: usize = 50;
/// `goose_choking`: `duration`, `tick_interval`, `emote_prob`.
const CHOKE_SECS: f64 = 30.0;
const CHOKE_TICK: f64 = 2.0;
const CHOKE_EMOTE_PROB: f64 = 18.0;
const CHOKE_EMOTES: [&str; 6] = [
    "давится.",
    "кашляет.",
    "хватает ртом воздух.",
    "отчаянно пытается вдохнуть.",
    "сильно содрогается.",
    "хрипит.",
];
/// Birdboat's `choke` timer, the vomit action's 13-frame start, `goose_vomit` `vomit_duration`,
/// its `tick_interval` before and during the finale, `move_chance`, `vomit_item_chance`.
const GAG_DELAY: f64 = 5.0;
const VOMIT_START: f64 = 1.3;
const VOMIT_DURATION: f64 = 2.5;
const VOMIT_TICK: f64 = 1.0;
const FINALE_TICK: f64 = 0.2;
const MOVE_CHANCE: f32 = 80.0;
const ITEM_CHANCE: f32 = 50.0;
/// `eat_fail_feedback_cooldown`.
const FULL_FEEDBACK: f64 = 5.0;
const VOMIT: &str = "/obj/effect/decal/cleanable/vomit";
const SPLAT: &str = "sound/effects/splat.ogg";
const BUTTON: &str = "goose_vomit";
const ANIMAL_DMI: &str = "icons/mob/simple/animal.dmi";
const BACKGROUNDS: &str = "icons/mob/actions/backgrounds.dmi";

/// A goose, with Birdboat's `conserve_food` and the state of its statuses.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Goose {
    pub birdboat: bool,
    /// `BB_GOOSE_VOMIT_CHANCE`, percent per step.
    pub vomit_chance: f32,
    /// The vomit action's `extra_duration`.
    pub extra_vomit: f64,
    pub full_feedback_at: f64,
    /// Birdboat gagged: it throws up then.
    pub gag_vomit_at: Option<f64>,
    pub choking: Option<Choking>,
    pub vomiting: Option<Vomiting>,
}

impl Goose {
    /// `BB_GOOSE_PANICKED`.
    pub fn panicked(&self) -> bool {
        self.choking.is_some() || self.vomiting.is_some_and(|v| v.started)
    }
}

/// `/datum/status_effect/goose_choking`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choking {
    pub until: f64,
    pub next_tick: f64,
}

/// The vomit action under way: `started` once `/datum/status_effect/goose_vomit` is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vomiting {
    pub started: bool,
    pub next_tick: f64,
    pub duration: f64,
    pub elapsed: f64,
    pub interval: f64,
}

/// Something inside a goose (`forceMove(goose)`): no tile until it comes out.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct InGoose(pub Entity);

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            process.after(crate::health::HealthSystems),
            on_moved,
            grant_buttons,
        ),
    )
    .add_systems(
        Update,
        trigger_buttons
            .in_set(UiSystems::Handle)
            .run_if(resource_exists::<Messages<UiActed<ActionButtonsUi>>>),
    );
}

/// The goose parts of a new basic mob.
pub(super) fn attach(world: &mut World, mob: Entity, path: &str) {
    if is_under(path, GOOSE) {
        world.entity_mut(mob).insert(Goose {
            birdboat: is_under(path, BIRDBOAT),
            ..Default::default()
        });
    }
}

/// `goose_edible` and the goose's `on_tried_gobbling`: an item that is food or has plastic.
pub fn goose_edible(world: &World, thing: Entity) -> bool {
    world.get::<DmItem>(thing).is_some()
        && (world.get::<DmFood>(thing).is_some() || plastic(world, thing))
}

fn plastic(world: &World, thing: Entity) -> bool {
    world
        .get::<DmMaterials>(thing)
        .is_some_and(|m| m.materials.iter().any(|p| is_under(p, PLASTIC)))
}

fn now(world: &World) -> f64 {
    world.resource::<Time>().elapsed_secs_f64()
}

fn roll(world: &mut World, percent: f32) -> bool {
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let hit = rng.chance(percent);
    world.resource_mut::<CombatRng>().0 = rng.0;
    hit
}

fn pick(world: &mut World, len: usize) -> usize {
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let i = rng.range(0, len as u32 - 1) as usize;
    world.resource_mut::<CombatRng>().0 = rng.0;
    i
}

/// What is inside `goose`.
// Cost: one pass over the few swallowed things, only when a goose eats or throws up.
pub fn contents(world: &mut World, goose: Entity) -> Vec<Entity> {
    let mut found: Vec<Entity> = world
        .query::<(Entity, &InGoose)>()
        .iter(world)
        .filter(|(_, g)| g.0 == goose)
        .map(|(e, _)| e)
        .collect();
    found.sort_by_key(|e| e.to_bits());
    found
}

fn name(world: &World, e: Entity) -> String {
    ss13_chat::capitalize(&super::defense::name_of(world, e))
}

fn visible(world: &mut World, mob: Entity, span: Span, text: String) {
    crate::chem::visible(world, mob, &text, &text, span);
}

/// `basic_eating/try_eating` + `finish_eating` of a goose with `on_tried_gobbling` and
/// `on_gobbled`. True when it bit (the AI's eating cooldown starts).
pub fn eat(world: &mut World, goose: Entity, food: Entity, feeder: Option<Entity>) -> bool {
    let Some(state) = world.get::<Goose>(goose).cloned() else {
        return false;
    };
    if state.panicked() || !goose_edible(world, food) {
        return false;
    }
    if !super::eating::bite_message(world, goose, food, 0.0) {
        return false;
    }
    let now = now(world);
    if state.birdboat && contents(world, goose).len() > SATIATED {
        if now >= state.full_feedback_at {
            if feeder.is_some() {
                let text = format!(
                    "{} выглядит слишком сытым, чтобы съесть {}!",
                    name(world, goose),
                    super::defense::name_of(world, food)
                );
                visible(world, goose, Span::Notice, text);
            }
            if let Some(mut g) = world.get_mut::<Goose>(goose) {
                g.full_feedback_at = now + FULL_FEEDBACK;
            }
        }
        return true;
    }
    if let Some(mut c) = world.get_mut::<AiController>(goose) {
        c.bb.clear(Key::TargetFood);
    }
    if plastic(world, food) {
        let food_name = super::defense::name_of(world, food);
        let text = format!("{} давится, проглотив {food_name}!", name(world, goose));
        visible(world, goose, Span::BoldWarning, text);
        swallow(world, goose, food);
        choke(world, goose, &food_name);
        return true;
    }
    if !state.birdboat {
        if world.get::<crate::tools::Stack>(food).is_some() {
            crate::tools::consume(world, food, 1);
        } else {
            world.despawn(food);
        }
        return true;
    }
    let gross = world
        .get::<DmFood>(food)
        .is_some_and(|f| f.foodtypes & ss13_mapload::food::GROSS != 0);
    if let Some(mut g) = world.get_mut::<Goose>(goose) {
        if gross {
            g.vomit_chance += 3.0;
            g.extra_vomit += 0.2;
        } else {
            g.vomit_chance += 1.0;
        }
    }
    swallow(world, goose, food);
    true
}

/// `forceMove(goose)`: out of the hand or off the floor.
fn swallow(world: &mut World, goose: Entity, item: Entity) {
    if let Some(holder) = world.get::<CarriedBy>(item).map(|c| c.0) {
        if let Some(mut inventory) = world.get_mut::<Inventory>(holder)
            && let Some(slot) = inventory.slot_of(item)
        {
            *inventory.slot_mut(slot) = None;
        }
        world.entity_mut(item).remove::<CarriedBy>();
    }
    let pos = world.get::<TilePos>(item).copied();
    world
        .entity_mut(item)
        .remove::<TilePos>()
        .insert(InGoose(goose));
    if let Some(pos) = pos {
        crate::construction::tile_changed(world, pos);
    }
}

/// `choke`: `goose_choking`; Birdboat gags instead a quarter of the time.
fn choke(world: &mut World, goose: Entity, food_name: &str) {
    let now = now(world);
    let birdboat = world.get::<Goose>(goose).is_some_and(|g| g.birdboat);
    if birdboat && !roll(world, 75.0) {
        let text = format!("{} давится: {food_name}!", name(world, goose));
        visible(world, goose, Span::Warning, text);
        super::defense::emote(world, goose, "давится и кашляет!");
        if let Some(mut g) = world.get_mut::<Goose>(goose) {
            g.gag_vomit_at = Some(now + GAG_DELAY);
        }
        return;
    }
    if let Some(mut g) = world.get_mut::<Goose>(goose)
        && g.choking.is_none()
    {
        g.choking = Some(Choking {
            until: now + CHOKE_SECS,
            next_tick: now + CHOKE_TICK,
        });
    }
    jitter(world, goose, CHOKE_SECS);
}

fn jitter(world: &mut World, mob: Entity, secs: f64) {
    crate::status_effects::set_timed(
        world,
        mob,
        crate::status_effects::Timed::Jitter,
        secs as f32,
        true,
    );
}

/// The vomit action's `IsAvailable` (`AB_CHECK_CONSCIOUS | AB_CHECK_INCAPACITATED`, not under
/// way, something inside) and `Activate`. False when it is not available.
pub fn vomit(world: &mut World, goose: Entity) -> bool {
    let Some(state) = world.get::<Goose>(goose).cloned() else {
        return false;
    };
    if state.vomiting.is_some()
        || world.get::<Stat>(goose) != Some(&Stat::Conscious)
        || crate::status_effects::incapacitation(world, goose).incapacitated
        || contents(world, goose).is_empty()
    {
        return false;
    }
    let now = now(world);
    if let Some(mut g) = world.get_mut::<Goose>(goose) {
        g.vomit_chance = 0.0;
        // `on_started_vomiting`: it coughs the plastic out.
        g.choking = None;
        g.vomiting = Some(Vomiting {
            started: false,
            next_tick: now + VOMIT_START,
            duration: VOMIT_DURATION,
            elapsed: 0.0,
            interval: VOMIT_TICK,
        });
    }
    crate::animation::flick(world, goose, "vomit_start");
    super::set_look(world, goose, false);
    refresh_button(world, goose);
    true
}

/// The sprite a goose wears while it throws up.
pub fn living_state(world: &World, mob: Entity) -> Option<&'static str> {
    world
        .get::<Goose>(mob)
        .and_then(|g| g.vomiting)
        .map(|_| "vomit")
}

/// Birdboat's examine line.
pub fn examine_lines(world: &World, mob: Entity, lines: &mut Vec<crate::examine::Line>) {
    if world.get::<Goose>(mob).is_some_and(|g| g.birdboat) {
        lines.push((
            Span::Notice,
            "Почему-то он всё ещё выглядит голодным.".to_owned(),
        ));
    }
}

/// The goose's timers: the gag, `goose_choking` and `goose_vomit` ticks.
// Cost: a pass over the few geese per tick.
fn process(world: &mut World) {
    let now = now(world);
    let geese: Vec<(Entity, Goose)> = world
        .query::<(Entity, &Goose, &Stat)>()
        .iter(world)
        .filter(|(_, g, s)| {
            **s != Stat::Dead
                && (g.gag_vomit_at.is_some() || g.choking.is_some() || g.vomiting.is_some())
        })
        .map(|(e, g, _)| (e, g.clone()))
        .collect();
    for (goose, state) in geese {
        if let Some(at) = state.gag_vomit_at
            && now >= at
        {
            if let Some(mut g) = world.get_mut::<Goose>(goose) {
                g.gag_vomit_at = None;
            }
            vomit(world, goose);
        }
        if let Some(choking) = world.get::<Goose>(goose).and_then(|g| g.choking) {
            choke_tick(world, goose, choking, now);
        }
        if let Some(v) = world.get::<Goose>(goose).and_then(|g| g.vomiting)
            && now >= v.next_tick
        {
            vomit_tick(world, goose, v, now);
        }
    }
}

fn choke_tick(world: &mut World, goose: Entity, choking: Choking, now: f64) {
    if now >= choking.until {
        if let Some(mut g) = world.get_mut::<Goose>(goose) {
            g.choking = None;
        }
        if let Some(mut basic) = world.get_mut::<BasicMob>(goose) {
            std::sync::Arc::make_mut(&mut basic.def).death_message =
                "издаёт последний задушенный гогот и безжизненно обмякает...".to_owned();
        }
        crate::medical::organs::kill(world, goose);
        return;
    }
    if now < choking.next_tick {
        return;
    }
    if let Some(mut g) = world.get_mut::<Goose>(goose)
        && let Some(c) = g.choking.as_mut()
    {
        c.next_tick += CHOKE_TICK;
    }
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let rate = 1.0 - (1.0 - CHOKE_EMOTE_PROB / 100.0).powf(CHOKE_TICK);
    let emotes = rng.chance((rate * 100.0) as f32);
    let line = CHOKE_EMOTES[rng.range(0, CHOKE_EMOTES.len() as u32 - 1) as usize];
    world.resource_mut::<CombatRng>().0 = rng.0;
    if emotes {
        super::defense::emote(world, goose, line);
    }
}

/// `start_vomiting` after the start animation, then `goose_vomit/tick`.
fn vomit_tick(world: &mut World, goose: Entity, mut v: Vomiting, now: f64) {
    if !v.started {
        let extra = world.get::<Goose>(goose).map_or(0.0, |g| g.extra_vomit);
        v.started = true;
        v.duration = VOMIT_DURATION + extra;
        v.next_tick = now + v.interval;
        if let Some(mut g) = world.get_mut::<Goose>(goose) {
            g.extra_vomit = 0.0;
            g.vomiting = Some(v);
        }
        jitter(world, goose, v.duration);
        return;
    }
    v.elapsed += v.interval;
    if contents(world, goose).is_empty() {
        stop_vomiting(world, goose);
        return;
    }
    if v.elapsed <= v.duration {
        vomit_iteratively(world, goose, true);
    } else {
        v.interval = FINALE_TICK;
        jitter(world, goose, 1.0);
        hurl_item(world, goose, true);
    }
    v.next_tick = now + v.interval;
    if let Some(mut g) = world.get_mut::<Goose>(goose)
        && g.vomiting.is_some()
    {
        g.vomiting = Some(v);
    }
}

/// `goose_vomit/on_remove`.
fn stop_vomiting(world: &mut World, goose: Entity) {
    if let Some(mut g) = world.get_mut::<Goose>(goose) {
        g.vomiting = None;
    }
    if world.get::<Stat>(goose) != Some(&Stat::Dead) {
        crate::animation::flick(world, goose, "vomit_end");
        super::set_look(world, goose, false);
    }
    refresh_button(world, goose);
}

/// `vomit_iteratively`: a thing or a mess, and maybe a stagger.
fn vomit_iteratively(world: &mut World, goose: Entity, can_move: bool) {
    if roll(world, ITEM_CHANCE) {
        hurl_item(world, goose, false);
    } else if let Some(&pos) = world.get::<TilePos>(goose) {
        make_mess(world, goose, pos);
    }
    if can_move && roll(world, MOVE_CHANCE) {
        let dir = Dir::DMI_ORDER[pick(world, Dir::DMI_ORDER.len())];
        world.write_message(MoveRequest { entity: goose, dir });
    }
}

/// `hurl_item`: one thing out onto the goose's tile with a mess, thrown 1 (2-8) tiles off.
fn hurl_item(world: &mut World, goose: Entity, strongly: bool) {
    let inside = contents(world, goose);
    if inside.is_empty() {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(goose) else {
        return;
    };
    let item = inside[pick(world, inside.len())];
    world.entity_mut(item).remove::<InGoose>().insert(pos);
    crate::construction::tile_changed(world, pos);
    if !make_mess(world, goose, pos) {
        return;
    }
    let range = if strongly {
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let r = rng.range(2, 8);
        world.resource_mut::<CombatRng>().0 = rng.0;
        r
    } else {
        1
    };
    let dir = Dir::DMI_ORDER[pick(world, Dir::DMI_ORDER.len())];
    let mut target = pos;
    for _ in 0..range {
        target = target.step(dir);
    }
    crate::throw::throw_at(world, item, target, range, 2.0);
}

/// `make_mess`: vomit on an open floor with a splat. False off an open floor.
fn make_mess(world: &mut World, goose: Entity, pos: TilePos) -> bool {
    if crate::medical::diseases::effects::add_vomit_floor(world, goose, pos, VOMIT, 0.0).is_none() {
        return false;
    }
    crate::sound::playsound(world, crate::sound::PlaySound::new(pos, SPLAT, 50.0, true));
    true
}

/// A dead goose: its statuses end, a mess when something is inside (`death`), and
/// `content_barfer` lets it all out, 90% of it a step away.
pub fn on_death(world: &mut World, goose: Entity, pos: TilePos) {
    let Some(mut g) = world.get_mut::<Goose>(goose) else {
        return;
    };
    g.choking = None;
    g.vomiting = None;
    g.gag_vomit_at = None;
    let inside = contents(world, goose);
    if inside.is_empty() {
        return;
    }
    make_mess(world, goose, pos);
    for item in inside {
        let mut to = pos;
        if roll(world, 90.0) {
            let step = pos.step(Dir::DMI_ORDER[pick(world, Dir::DMI_ORDER.len())]);
            if !crate::construction::tile_blocked(world, step) {
                to = step;
            }
        }
        world.entity_mut(item).remove::<InGoose>().insert(to);
        crate::construction::tile_changed(world, to);
    }
    crate::construction::tile_changed(world, pos);
}

/// Birdboat's `Moved`: `BB_GOOSE_VOMIT_CHANCE` to start throwing up; throwing up, each step
/// brings up more (`goose_vomit/on_owner_moved`).
fn on_moved(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    if !world.contains_resource::<Messages<Moved>>() {
        return;
    }
    let moved: Vec<(Entity, Goose)> = cursor
        .read(world.resource::<Messages<Moved>>())
        .filter_map(|m| Some((m.entity, world.get::<Goose>(m.entity)?.clone())))
        .collect();
    for (goose, state) in moved {
        if world.get::<Stat>(goose).is_none_or(|s| *s == Stat::Dead) {
            continue;
        }
        if state.vomiting.is_some_and(|v| v.started) {
            vomit_iteratively(world, goose, false);
        } else if state.birdboat && state.vomit_chance > 0.0 && roll(world, state.vomit_chance) {
            vomit(world, goose);
        }
    }
}

fn button(world: &World, goose: Entity) -> ActionButton {
    let icons = world.get_resource::<IconIndex>();
    ActionButton {
        id: BUTTON.to_owned(),
        name: "Блевать".to_owned(),
        icon: icons.and_then(|i| i.get(ANIMAL_DMI, "vomit")),
        background: icons.and_then(|i| i.get(BACKGROUNDS, "bg_default")),
        border: None,
        available: world
            .get::<Goose>(goose)
            .is_some_and(|g| g.vomiting.is_none()),
        cooldown: 0.0,
        active: false,
        maptext: None,
    }
}

/// Birdboat's player gets the vomit button (`vomit_action.Grant`).
fn grant_buttons(world: &mut World) {
    let new: Vec<Entity> = world
        .query_filtered::<(Entity, &Goose), Added<PlayerMob>>()
        .iter(world)
        .filter(|(_, g)| g.birdboat)
        .map(|(e, _)| e)
        .collect();
    for goose in new {
        refresh_button(world, goose);
    }
}

/// The vomit button as it is now, beside the mob's other buttons.
fn refresh_button(world: &mut World, goose: Entity) {
    if world.get::<PlayerMob>(goose).is_none()
        || !world.get::<Goose>(goose).is_some_and(|g| g.birdboat)
    {
        return;
    }
    let mut buttons: Vec<(ActionButton, f64)> = world
        .get::<ActionButtons>(goose)
        .map(|b| {
            b.0.iter()
                .filter(|(b, _)| b.id != BUTTON)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    buttons.push((button(world, goose), 0.0));
    set_buttons(world, goose, buttons);
}

/// A click on the vomit button, checked at the moment of effect.
fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .filter(|a| a.act == BUTTON)
        .map(|a| (a.client, a.actor, a.source))
        .collect();
    for (client, actor, source) in pending {
        if actor != source
            || world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client)
            || world.get::<Goose>(actor).is_none()
        {
            continue;
        }
        if contents(world, actor).is_empty() {
            crate::tools::tell(world, client, Span::Warning, "Желудок пуст!");
            continue;
        }
        vomit(world, actor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut app = App::new();
        app.add_plugins(ss13_world::WorldPlugin);
        app.world_mut()
            .resource_mut::<ss13_world::SpatialIndex>()
            .create_level(1, 20, 20)
            .unwrap();
        let mut world = std::mem::take(app.world_mut());
        world.init_resource::<Time>();
        world.insert_resource(CombatRng(5));
        world
    }

    fn item(world: &mut World, food: bool, plastic: bool) -> Entity {
        let mut e = world.spawn(DmItem::default());
        if food {
            e.insert(DmFood::default());
        }
        if plastic {
            e.insert(DmMaterials {
                materials: vec![PLASTIC.to_owned()],
                amounts: vec![1.0],
            });
        }
        e.id()
    }

    #[test]
    fn geese_want_only_food_and_plastic() {
        let mut w = world();
        let (food, toy, rock) = (
            item(&mut w, true, false),
            item(&mut w, false, true),
            item(&mut w, false, false),
        );
        assert!(goose_edible(&w, food));
        assert!(goose_edible(&w, toy));
        assert!(!goose_edible(&w, rock));
    }

    #[test]
    fn swallowed_things_come_out_of_a_dead_goose() {
        let mut w = world();
        let goose = w
            .spawn((
                Goose {
                    birdboat: true,
                    choking: Some(Choking {
                        until: 30.0,
                        next_tick: 2.0,
                    }),
                    ..Default::default()
                },
                Stat::Dead,
                TilePos::new(5, 5, 1),
            ))
            .id();
        let thing = item(&mut w, true, false);
        w.entity_mut(thing).insert(TilePos::new(6, 5, 1));
        swallow(&mut w, goose, thing);
        assert!(w.get::<TilePos>(thing).is_none());
        assert_eq!(contents(&mut w, goose), vec![thing]);
        on_death(&mut w, goose, TilePos::new(5, 5, 1));
        assert!(contents(&mut w, goose).is_empty());
        let at = *w.get::<TilePos>(thing).unwrap();
        assert!(at.chebyshev(TilePos::new(5, 5, 1)).unwrap() <= 1, "{at:?}");
        assert_eq!(w.get::<Goose>(goose).unwrap().choking, None);
    }

    #[test]
    fn a_panicking_goose_eats_nothing() {
        let choking = Goose {
            choking: Some(Choking {
                until: 1.0,
                next_tick: 1.0,
            }),
            ..Default::default()
        };
        assert!(choking.panicked());
        let warming_up = Goose {
            vomiting: Some(Vomiting {
                started: false,
                next_tick: 1.3,
                duration: VOMIT_DURATION,
                elapsed: 0.0,
                interval: VOMIT_TICK,
            }),
            ..Default::default()
        };
        assert!(
            !warming_up.panicked(),
            "the start animation is no panic yet"
        );
        assert!(!Goose::default().panicked());
    }
}
