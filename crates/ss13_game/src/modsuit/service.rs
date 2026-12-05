//! Service and maintenance MOD modules (server), after tg
//! `code/modules/mod/modules/modules_service.dm` and `modules_maint.dm` (the bike horn and the
//! device modules, the stamper and BandaStation's crew monitor, are generic:
//! [`super::modules`]):
//!
//! - microwave beam: selected, a middle click on an item lying on a turf microwaves it at once
//!   (`microwave_act`: its `microwaved` result), with sparks at both ends and a beam.
//! - waddle: sealed boots squeak like clown shoes (`/datum/component/squeak`) and the wearer
//!   waddles (`/datum/element/waddling`: a hop and a tilt every step, [`Waddling`]); a clown is
//!   happy about it (`clownshoes`).
//! - perfumer (`selfcleaner`): used, it washes the wearer.
//! - tanner: used, 10 u of spray tan as vapor on the wearer, a 5% chance of a dose of radiation.
//! - balloon blowers: used, after 10 s (15 s the advanced one) a balloon (a long one) in hand
//!   for 20 oxygen damage.
//! - paper dispenser: used, after 1 s a crisp sheet in hand, or onto a table next to the wearer;
//!   each sheet adds 2% (up to 30%) that it bursts into flames.
//! - springlock: halves the activation step time; sealed, any touch, vapor or patch exposure
//!   of the wearer, or 5 moles of water vapor on its tile, sets it off: 3-5 s later it snaps
//!   shut, mutilating and killing the wearer; the suit cannot be toggled or retracted meanwhile.
//! - atrocinator: on, the wearer is upside down at negative gravity
//!   (`crate::gravity::NEGATIVE_GRAVITY`: it falls up through open space, `crate::multiz`), walks
//!   over tables, makes no footsteps but its own every other step, and nobody rides it; under
//!   a planetary sky with nothing above it flies away for good; its words are upside down
//!   (`ss13_chat::speech::UpsideDownSpeech`).
//! - the stamper's MOD stamp (`/obj/item/stamp/mod`) switches between granted, denied and void
//!   on a radial when used in hand.
// shortcut: the atrocinator has no negative gravity alert or flip animation (the flip is
// instant); the springlock's red screen flash and achievement are not shown. Add them with a
// client colour flash.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmFood, DmItem, DmName};
use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
use ss13_shared::chat::{ChatChannel, Span};
use ss13_shared::protocol::InventorySlot;
use ss13_shared::{Appearance, TilePos};
use ss13_tgui::prompt::{PromptAnswer, PromptAnswered, RadialChoice};
use ss13_world::{Moved, PassFlags};

use super::ModJob;
use super::modules::{Kind, ModModule, SelectUse, def_of, drain_power};
use super::server::{ModSuit, name, tell_mob, worn_suit};
use crate::combat::CombatRng;
use crate::construction::Job;
use crate::health::{DamageType, Health, Stat};
use crate::inventory::Inventory;
use crate::tools::{Actor, DoAfter, do_after, now};

const MICROWAVE_END: &str = "sound/machines/microwave/microwave-end.ogg";
const SPRAY: &str = "sound/effects/spray.ogg";
const INFLATE: &str = "sound/items/modsuit/inflate_bloon.ogg";
const CLICK: &str = "sound/machines/click.ogg";
const SPRINGLOCK: &str = "sound/items/modsuit/springlock.ogg";
const SNAP: &str = "sound/effects/snap.ogg";
const SPLAT: &str = "sound/effects/splat.ogg";
const CURSE: &str = "sound/effects/curse/curseattack.ogg";
const ATROCINATOR_STEP: &str = "sound/items/modsuit/atrocinator_step.ogg";
const WHIRTHUNK: &str = "sound/effects/whirthunk.ogg";
const CLOWNSTEPS: [&str; 2] = [
    "sound/effects/footstep/clownstep1.ogg",
    "sound/effects/footstep/clownstep2.ogg",
];
const SPRAYTAN: &str = "/datum/reagent/spraytan";
const PAPER: &str = "/obj/item/paper";
const BALLOON: &str = "/obj/item/toy/balloon";
const LONG_BALLOON: &str = "/obj/item/toy/balloon/long";
const ADVANCED_BALLOON: &str = "/obj/item/mod/module/balloon/advanced";
const MOD_STAMP: &str = "/obj/item/stamp/mod";
/// `icons/effects/beam.dmi` `lightning[rand(1,12)]`.
const LIGHTNING: [&str; 12] = [
    "lightning1",
    "lightning2",
    "lightning3",
    "lightning4",
    "lightning5",
    "lightning6",
    "lightning7",
    "lightning8",
    "lightning9",
    "lightning10",
    "lightning11",
    "lightning12",
];
/// The balloon blowers' `blowing_time` (deciseconds) and `oxygen_damage`.
const BLOWING_DS: f32 = 100.0;
const ADVANCED_BLOWING_DS: f32 = 150.0;
const BALLOON_OXY: f32 = 20.0;
/// The springlock's `step_change` and the water vapor that sets it off (moles).
const SPRINGLOCK_STEP_CHANGE: f32 = 0.5;
const SPRINGLOCK_VAPOR_MOLES: f64 = 5.0;
/// `snap_shut`: the chest's and each covered bodypart's brute.
const SNAP_CHEST: f32 = 200.0;
const SNAP_PART: f32 = 100.0;
/// The atrocinator's `FLY_TIME`, seconds.
const FLY_SECS: f64 = 5.0;
/// The MOD stamp's modes: radial name and icon state.
const STAMP_MODES: [(&str, &str); 3] = [
    ("Granted", "stamp-ok"),
    ("Denied", "stamp-deny"),
    ("Void", "stamp-void"),
];

/// `/datum/mood_event/clownshoes`.
const CLOWNSHOES: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "clownshoes",
    description: "Эти ботинки наследие клоунов, и я никогда их не сниму!",
    mood_change: 3.0,
    timeout: 0.0,
    hidden: false,
};

/// tg `TRAIT_WADDLING` with `/datum/element/waddling`: every step a hop and a tilt.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waddling;

/// The paper dispenser's `num_sheets_dispensed`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetsDispensed(pub u32);

/// A springlock that went off (`set_off`): it snaps shut at `at` (game seconds).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SpringlockSet {
    pub control: Entity,
    pub at: f64,
}

/// On the wearer of an active atrocinator (its `COMSIG_MOVABLE_MOVED`): `step_count`, and
/// `you_fucked_up` as the time it is gone.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Atrocinated {
    pub control: Entity,
    pub module: Entity,
    pub steps: u32,
    pub flown_at: Option<f64>,
}

/// On an atrocinator whose wearer is flying off (`you_fucked_up`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct FlownOff;

/// On the MOD stamp's radial prompt.
#[derive(Component, Clone, Copy, Debug)]
struct StampAsk {
    stamp: Entity,
}

pub(super) fn plugin(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    // The MOD stamp's mode radial (`/obj/item/stamp/mod/attack_self`).
    app.add_click_handler(ClickPhase::AttackSelf, 2992, |w, c| {
        stamp_attack_self(w, c.client, c.mob, c.target)
    })
    .add_systems(
        Update,
        (
            (waddle_moves, atrocinator_moves)
                .after(ss13_world::WorldSystems::Movement)
                .run_if(resource_exists::<Messages<Moved>>),
            springlock_snaps.run_if(any_with_component::<SpringlockSet>),
            fly_away_ends.run_if(any_with_component::<Atrocinated>),
            stamp_answers.run_if(resource_exists::<Messages<PromptAnswered>>),
        ),
    );
}

fn sound(world: &mut World, e: Entity, file: &str, vol: f32, vary: bool) {
    if let Some(pos) = crate::explosions::turf_of(world, e) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(pos, file, vol, vary));
    }
}

fn wearer_of(world: &World, control: Entity) -> Option<Entity> {
    world.get::<ModSuit>(control).and_then(|s| s.wearer)
}

fn use_cost(world: &World, module: Entity) -> f64 {
    def_of(world, module).map_or(0.0, |d| d.use_energy_cost)
}

/// `adjust_*_loss` of a living mob.
fn hurt(world: &mut World, mob: Entity, kind: DamageType, amount: f32) {
    let (Some(mut health), Some(mut stat)) = (
        world.get::<Health>(mob).cloned(),
        world.get::<Stat>(mob).copied(),
    ) else {
        return;
    };
    let changed = crate::health::apply_damage(&mut health, &mut stat, kind, amount);
    let mut e = world.entity_mut(mob);
    e.insert(health);
    if changed.is_some() {
        e.insert(stat);
    }
}

// ---------------------------------------------------------------------------------------------
// Usable modules

/// `on_use` of the perfumer, the tanner, the balloon blowers and the paper dispenser.
pub fn on_use(world: &mut World, control: Entity, module: Entity, activator: Entity, kind: Kind) {
    let Some(wearer) = wearer_of(world, control) else {
        return;
    };
    match kind {
        // `selfcleaner/on_use`: `activator.wash(CLEAN_WASH)`.
        Kind::SelfCleaner => {
            crate::janitor::wash_carbon(world, activator, crate::janitor::CLEAN_WASH);
            drain_power(world, control, use_cost(world, module));
            sound(world, activator, SPRAY, 50.0, false);
        }
        Kind::Tanner => tan(world, control, module, wearer),
        Kind::Balloon | Kind::PaperDispenser => {
            let Some(client) = crate::tools::client_of(world, wearer) else {
                return;
            };
            let (delay, job) = if kind == Kind::Balloon {
                let advanced =
                    def_of(world, module).is_some_and(|d| is_under(&d.path, ADVANCED_BALLOON));
                let delay = if advanced {
                    ADVANCED_BLOWING_DS
                } else {
                    BLOWING_DS
                };
                (delay, ModJob::Balloon { control, module })
            } else {
                (10.0, ModJob::PaperDispense { control, module })
            };
            let actor = Actor {
                client,
                mob: wearer,
                item: world
                    .get::<Inventory>(wearer)
                    .and_then(Inventory::active_item),
            };
            do_after(world, actor, wearer, delay, 0, Job::ModSuit(job));
        }
        _ => {}
    }
}

/// `tanner/on_use`: 10 u of spray tan into the wearer as vapor (`trans_to(methods = VAPOR)`).
fn tan(world: &mut World, control: Entity, module: Entity, wearer: Entity) {
    sound(world, control, MICROWAVE_END, 50.0, true);
    let chem = world
        .get_resource::<crate::chem::Chem>()
        .map(|c| c.0.clone());
    if let Some(chem) = chem
        && let Some(id) = chem.id(SPRAYTAN)
    {
        let temp = ss13_reagents::DEFAULT_REAGENT_TEMPERATURE;
        let mut holder = ss13_reagents::Holder::new(10.0, 0, ss13_reagents::Owner::default());
        holder.add_reagent(&chem, id, 10.0, temp, None, None, false, false);
        if let Some(mut reagents) = world.get_mut::<crate::chem::MobReagents>(wearer) {
            reagents
                .blood
                .add_reagent(&chem, id, 10.0, temp, None, None, false, false);
        }
        crate::janitor::expose_vapor(world, wearer, &holder, 1.0);
    }
    if world.resource_mut::<CombatRng>().chance(5.0) {
        crate::radiation::irradiate(world, wearer);
    }
    drain_power(world, control, use_cost(world, module));
}

/// The end of the balloon blower's or the paper dispenser's `do_after`, if the suit is still
/// worn with the module in it.
pub fn complete(world: &mut World, mob: Entity, _action: &DoAfter, job: ModJob) {
    let (ModJob::Balloon { control, module } | ModJob::PaperDispense { control, module }) = job
    else {
        return;
    };
    if worn_suit(world, mob) != Some(control)
        || !world
            .get::<ModSuit>(control)
            .is_some_and(|s| s.modules.contains(&module))
    {
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, mob) else {
        return;
    };
    match job {
        ModJob::Balloon { .. } => blow_balloon(world, control, module, mob, pos),
        _ => dispense_paper(world, control, module, mob, pos),
    }
}

/// `balloon/on_use` after its `do_after`.
fn blow_balloon(world: &mut World, control: Entity, module: Entity, mob: Entity, pos: TilePos) {
    hurt(world, mob, DamageType::Oxy, BALLOON_OXY);
    sound(world, control, INFLATE, 50.0, true);
    let advanced = def_of(world, module).is_some_and(|d| is_under(&d.path, ADVANCED_BALLOON));
    let path = if advanced { LONG_BALLOON } else { BALLOON };
    if let Some(balloon) = crate::construction::spawn_obj(world, path, pos)
        && let Some(inventory) = world.get::<Inventory>(mob).cloned()
    {
        crate::storage::put_in_hands(world, mob, &inventory, balloon);
    }
    drain_power(world, control, use_cost(world, module));
}

/// `paper_dispenser/on_use` after its `do_after`.
fn dispense_paper(world: &mut World, control: Entity, module: Entity, mob: Entity, pos: TilePos) {
    let Some(paper) = crate::construction::spawn_obj(world, PAPER, pos) else {
        return;
    };
    if let Some(mut n) = world.get_mut::<DmName>(paper) {
        n.desc = "It's crisp and warm to the touch. Must be fresh.".to_owned();
    }
    let table = world
        .resource::<ss13_world::SpatialIndex>()
        .in_radius(pos, 1)
        .find(|&e| crate::tables::is_table(world, e));
    sound(world, control, CLICK, 50.0, true);
    let text = if table.is_some() {
        "бумага выдана на стол"
    } else {
        "бумага выдана"
    };
    tell_mob(world, mob, Span::Notice, text);
    if let Some(inventory) = world.get::<Inventory>(mob).cloned() {
        crate::storage::put_in_hands(world, mob, &inventory, paper);
    }
    if let Some(table_pos) = table.and_then(|t| world.get::<TilePos>(t).copied()) {
        crate::inventory::put_down(world, paper, table_pos);
    }
    // Up to 30%, +2% per sheet made, that the sheet catches fire.
    let made = world.get::<SheetsDispensed>(module).map_or(0, |n| n.0);
    let burn_chance = (made * 2).min(30) as f32;
    if world.resource_mut::<CombatRng>().chance(burn_chance) {
        if world
            .get::<crate::inventory::CarriedBy>(paper)
            .is_some_and(|c| c.0 == mob)
        {
            crate::inventory::put_down(world, paper, pos);
        }
        tell_mob(world, mob, Span::Warning, "PC LOAD LETTER!");
        let at = crate::explosions::turf_of(world, paper).unwrap_or(pos);
        let paper_name = name(world, paper);
        let lines = crate::pull::visible_message(
            world,
            at,
            ChatChannel::Info,
            (
                Span::Warning,
                format!("{paper_name} вспыхивает, слишком хрустящая!"),
            ),
            &[],
        );
        for line in lines {
            world.write_message(line);
        }
        crate::fire::fire_act(world, paper, 1000.0);
    }
    drain_power(world, control, use_cost(world, module));
    world.entity_mut(module).insert(SheetsDispensed(made + 1));
}

// ---------------------------------------------------------------------------------------------
// The microwave beam

/// `microwave_beam/on_select_use` (after `used()`).
pub fn microwave_beam(world: &mut World, ctx: SelectUse) {
    if world.get::<DmItem>(ctx.target).is_none() {
        return;
    }
    // `isturf(target.loc)`: lying on the floor, not carried or stored.
    let Some(&target_pos) = world.get::<TilePos>(ctx.target) else {
        tell_mob(world, ctx.wearer, Span::Warning, "не в хранилище!");
        return;
    };
    let Some(from) = crate::explosions::turf_of(world, ctx.wearer) else {
        return;
    };
    crate::effects::particles::do_sparks(world, 2, true, from);
    let i = world.resource_mut::<CombatRng>().range(0, 11) as usize;
    crate::effects::temp_visual::beam(world, from, target_pos, LIGHTNING[i], 0.5);
    let result = world
        .get::<DmFood>(ctx.target)
        .map(|f| f.microwaved.clone())
        .filter(|r| !r.is_empty());
    let cooked = result
        .and_then(|r| crate::kitchen::microwave_act(world, ctx.target, &r, target_pos))
        .is_some();
    if cooked {
        sound(world, ctx.control, MICROWAVE_END, 50.0, false);
    } else {
        tell_mob(world, ctx.wearer, Span::Warning, "нельзя приготовить!");
    }
    crate::effects::particles::do_sparks(world, 2, true, target_pos);
    drain_power(world, ctx.control, use_cost(world, ctx.module));
}

// ---------------------------------------------------------------------------------------------
// Part activation: waddle, springlock

/// `on_part_activation` of the waddle module (the springlock's signals are checked through
/// [`springlock_exposed`] and [`springlock_gas`]).
pub fn on_part_activation(world: &mut World, control: Entity, _module: Entity, kind: Kind) {
    if kind != Kind::Waddle {
        return;
    }
    let Some(suit) = world.get::<ModSuit>(control).cloned() else {
        return;
    };
    let Some(wearer) = suit.wearer else {
        return;
    };
    if let Some(boots) = suit.parts.iter().find(|p| p.slot == InventorySlot::Shoes) {
        // `squeak` with the clown steps at 50, `falloff_exponent = 20`.
        world.entity_mut(boots.item).insert(crate::service::Squeak {
            sounds: &CLOWNSTEPS,
            volume: 50.0,
            falloff_exponent: 20.0,
            next_use: 0.0,
            steps: 0,
        });
    }
    world.entity_mut(wearer).insert(Waddling);
    if is_clown(world, wearer) {
        crate::mood::add_event(world, wearer, "clownshoes", &CLOWNSHOES);
    }
}

/// `on_part_deactivation` of the waddle module.
pub fn on_part_deactivation(world: &mut World, control: Entity, _module: Entity, kind: Kind) {
    if kind != Kind::Waddle {
        return;
    }
    let Some(suit) = world.get::<ModSuit>(control).cloned() else {
        return;
    };
    if let Some(boots) = suit.parts.iter().find(|p| p.slot == InventorySlot::Shoes)
        && world.get_entity(boots.item).is_ok()
    {
        world
            .entity_mut(boots.item)
            .remove::<crate::service::Squeak>();
    }
    let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) else {
        return;
    };
    world.entity_mut(wearer).remove::<Waddling>();
    if is_clown(world, wearer) {
        crate::mood::clear_event(world, wearer, "clownshoes");
    }
}

/// `is_clown_job(mind.assigned_role)`.
fn is_clown(world: &World, mob: Entity) -> bool {
    let Some(job) = world.get::<crate::jobs::PlayerJob>(mob) else {
        return false;
    };
    world
        .get_resource::<crate::jobs::Jobs>()
        .and_then(|j| j.data.jobs.get(job.0))
        .is_some_and(|j| j.title == crate::jobs::service::CLOWN)
}

/// `/datum/element/waddling/Waddle` of every waddling mob that stepped: not buckled,
/// incapacitated or lying.
// Cost: per tick, one lookup per mob that moved.
fn waddle_moves(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    let moved: Vec<(Entity, TilePos, TilePos)> = cursor
        .read(world.resource::<Messages<Moved>>())
        .map(|m| (m.entity, m.from, m.to))
        .collect();
    for (mob, from, to) in moved {
        if world.get::<Waddling>(mob).is_none()
            || from.chebyshev(to) != Some(1)
            || world.get::<crate::medical::surgery::Buckled>(mob).is_some()
        {
            continue;
        }
        let incap = crate::status_effects::incapacitation(world, mob);
        let lying = world
            .get::<crate::health::BodyPosition>(mob)
            .is_some_and(|b| b.lying());
        if incap.incapacitated || lying {
            continue;
        }
        let roll = world
            .get_resource_or_init::<crate::animation::AnimationRng>()
            .signed_unit();
        crate::animation::play(world, mob, Animation::Transform(waddle_animation(roll)));
    }
}

/// `waddling_animation`: 4 px up at once, back down over 0.2 s turned by `pick(-12, 0, 12)`
/// (`roll` in [-1, 1] picks), then upright at once.
pub fn waddle_animation(roll: f32) -> TransformAnimation {
    let turn = if roll < -1.0 / 3.0 {
        -12.0
    } else if roll > 1.0 / 3.0 {
        12.0
    } else {
        0.0
    };
    TransformAnimation {
        steps: vec![
            AnimationStep {
                offset: [0.0, 4.0],
                ..AnimationStep::rest(0.0)
            },
            AnimationStep {
                turn,
                ..AnimationStep::rest(2.0)
            },
            AnimationStep::rest(0.0),
        ],
        loops: 1,
    }
}

/// The springlock's `step_change` on `activation_step_time` while installed.
pub fn step_factor(world: &World, control: Entity) -> f32 {
    let Some(suit) = world.get::<ModSuit>(control) else {
        return 1.0;
    };
    suit.modules
        .iter()
        .filter(|&&m| {
            world
                .get::<ModModule>(m)
                .is_some_and(|s| s.kind == Kind::Springlock)
        })
        .fold(1.0, |f, _| f * SPRINGLOCK_STEP_CHANGE)
}

/// The sealed springlock of `mob`'s MOD: (control unit, module).
fn sealed_springlock(world: &World, mob: Entity) -> Option<(Entity, Entity)> {
    let control = worn_suit(world, mob)?;
    let module = world
        .get::<ModSuit>(control)?
        .modules
        .iter()
        .copied()
        .find(|&m| {
            world
                .get::<ModModule>(m)
                .is_some_and(|s| s.part_activated && s.kind == Kind::Springlock)
        })?;
    Some((control, module))
}

/// `springlock/on_wearer_exposed`: a touch, vapor or patch exposure of the wearer.
pub fn springlock_exposed(world: &mut World, mob: Entity) {
    if let Some((control, module)) = sealed_springlock(world, mob) {
        snap_signal(world, control, module, mob);
    }
}

/// `springlock/on_wearer_exposed_gas` (`COMSIG_TURF_EXPOSE` of the wearer's turf, checked on the
/// suit's process): 5 moles of water vapor set it off.
pub fn springlock_gas(world: &mut World, control: Entity, module: Entity) {
    if !world
        .get::<ModModule>(module)
        .is_some_and(|m| m.part_activated)
    {
        return;
    }
    let Some(wearer) = wearer_of(world, control) else {
        return;
    };
    let Some(pos) = crate::explosions::turf_of(world, wearer) else {
        return;
    };
    let vapor = world
        .get_resource::<ss13_atmos::Atmos>()
        .and_then(|a| a.moles(pos, ss13_atmos::GasId::WATER_VAPOR))
        .unwrap_or(0.0);
    if vapor >= SPRINGLOCK_VAPOR_MOLES {
        snap_signal(world, control, module, wearer);
    }
}

/// `snap_signal`: a living wearer with a sealed part other than the unit hears the click; it
/// snaps 3-5 s later.
fn snap_signal(world: &mut World, control: Entity, module: Entity, wearer: Entity) {
    if world.get::<SpringlockSet>(module).is_some()
        || world.get::<Stat>(wearer) == Some(&Stat::Dead)
    {
        return;
    }
    let sealed = world
        .get::<ModSuit>(control)
        .is_some_and(|s| s.parts.iter().any(|p| p.sealed));
    if !sealed {
        return;
    }
    let text = format!("{} издаёт зловещий щелчок...", name(world, module));
    tell_mob(world, wearer, Span::Danger, text);
    sound(world, module, SPRINGLOCK, 75.0, true);
    let delay = f64::from(world.resource_mut::<CombatRng>().range(30, 50)) / 10.0;
    let at = now(world) + delay;
    world
        .entity_mut(module)
        .insert(SpringlockSet { control, at });
}

/// `on_activate_spring_block`: a set-off springlock refuses toggling and retracting. True when
/// it refused.
pub fn springlock_blocks(world: &mut World, control: Entity, user: Option<Entity>) -> bool {
    let set = world.get::<ModSuit>(control).is_some_and(|s| {
        s.modules
            .iter()
            .any(|&m| world.get::<SpringlockSet>(m).is_some())
    });
    if set && let Some(user) = user {
        tell_mob(
            world,
            user,
            Span::Warning,
            "пружинные замки не реагируют...?",
        );
    }
    set
}

/// `snap_shut` of every springlock whose time came.
fn springlock_snaps(world: &mut World) {
    let now = now(world);
    let due: Vec<(Entity, Entity)> = world
        .query::<(Entity, &SpringlockSet)>()
        .iter(world)
        .filter(|(_, s)| s.at <= now)
        .map(|(e, s)| (e, s.control))
        .collect();
    for (module, control) in due {
        world.entity_mut(module).remove::<SpringlockSet>();
        snap_shut(world, control, module);
    }
}

/// `snap_shut`: the chest takes 200 brute, every bodypart a sealed part covers 100 more, and the
/// wearer dies (unless it cannot).
fn snap_shut(world: &mut World, control: Entity, module: Entity) {
    let Some(suit) = world.get::<ModSuit>(control).cloned() else {
        return;
    };
    let Some(wearer) = suit.wearer.filter(|&w| world.get_entity(w).is_ok()) else {
        return;
    };
    let Some(pos) = crate::explosions::turf_of(world, wearer) else {
        return;
    };
    let (module_name, wearer_name, suit_name) = (
        name(world, module),
        crate::security::name_of(world, wearer),
        name(world, control),
    );
    let lines = crate::pull::visible_message(
        world,
        pos,
        ChatChannel::Info,
        (
            Span::Danger,
            format!(
                "{module_name} внутри {suit_name} {wearer_name} захлопывается, калеча носителя!"
            ),
        ),
        &[(wearer, Span::UserDanger, "*ЩЁЛК*".to_owned())],
    );
    for line in lines {
        world.write_message(line);
    }
    crate::speech::run_emote(world, wearer, "scream");
    crate::sound::playsound(world, crate::sound::PlaySound::new(pos, SNAP, 75.0, true));
    crate::sound::playsound(world, crate::sound::PlaySound::new(pos, SPLAT, 50.0, true));
    use crate::zone::BodyZone;
    let present = |world: &World, zone: BodyZone| {
        world
            .get::<crate::medical::wounds::Limbs>(wearer)
            .is_none_or(|l| !l.limb(zone).missing)
    };
    if present(world, BodyZone::Chest) {
        crate::bots::hurt_zone_raw(
            world,
            wearer,
            BodyZone::Chest,
            DamageType::Brute,
            SNAP_CHEST,
        );
    }
    // The sealed parts out on the body; the unit itself is not one of `get_parts()`.
    for part in suit.parts.iter().filter(|p| p.sealed) {
        let covered = world
            .get::<ss13_mapload::DmClothing>(part.item)
            .map_or(0, |c| c.body_parts_covered);
        for zone in BodyZone::ALL {
            if crate::clothing::damage::covers_zone(covered, zone) && present(world, zone) {
                crate::bots::hurt_zone_raw(world, wearer, zone, DamageType::Brute, SNAP_PART);
            }
        }
    }
    let no_death = world.get::<Health>(wearer).is_some_and(|h| h.mods.no_death);
    if !no_death {
        crate::medical::organs::kill(world, wearer);
    }
}

// ---------------------------------------------------------------------------------------------
// The atrocinator

/// Whether `module` is an atrocinator whose wearer is flying off (`you_fucked_up`).
pub fn stuck_on(world: &World, module: Entity) -> bool {
    let Some(state) = world.get::<ModModule>(module) else {
        return false;
    };
    state.kind == Kind::Atrocinator && state.active && world.get::<FlownOff>(module).is_some()
}

/// Whether `mob` wears an active atrocinator (`COMSIG_MOVABLE_PREBUCKLE` blocks riders).
pub fn upside_down(world: &World, mob: Entity) -> bool {
    world.get::<Atrocinated>(mob).is_some()
}

/// `atrocinator/on_activation`.
pub fn atrocinator_on(world: &mut World, control: Entity, module: Entity, wearer: Entity) {
    // Whoever rides the wearer falls off.
    if let Some(rider) = crate::pull::carry::rider_of(world, wearer) {
        let text = format!(
            "{} переворачивается, и {} слетает со спины!",
            crate::security::name_of(world, wearer),
            crate::security::name_of(world, rider)
        );
        if let Some(pos) = crate::explosions::turf_of(world, wearer) {
            let lines = crate::pull::visible_message(
                world,
                pos,
                ChatChannel::Info,
                (Span::Notice, text),
                &[],
            );
            for line in lines {
                world.write_message(line);
            }
        }
        // `unbuckle_all_mobs`: the ride ends with its buckle (`crate::pull::carry`).
        world
            .entity_mut(rider)
            .remove::<crate::medical::surgery::Buckled>();
    }
    sound(world, control, CURSE, 50.0, true);
    let pass = world.get::<PassFlags>(wearer).map_or(0, |p| p.0);
    world.entity_mut(wearer).insert((
        crate::gravity::ForcedGravity(crate::gravity::NEGATIVE_GRAVITY),
        crate::gravity::UpsideDown,
        ss13_chat::speech::UpsideDownSpeech,
        crate::modsuit::ninja::SilentFootsteps,
        PassFlags(pass | crate::projectile::PASSTABLE),
        Atrocinated {
            control,
            module,
            steps: 0,
            flown_at: None,
        },
    ));
    check_upstairs(world, wearer);
}

/// `atrocinator/on_deactivation`: right side up again, falling back down from open space.
pub fn atrocinator_off(world: &mut World, module: Entity, wearer: Entity) {
    if world
        .get::<Atrocinated>(wearer)
        .is_none_or(|a| a.module != module)
    {
        return;
    }
    sound(world, module, CURSE, 50.0, true);
    if world
        .get::<crate::gravity::ForcedGravity>(wearer)
        .is_some_and(|g| g.0 == crate::gravity::NEGATIVE_GRAVITY)
    {
        world
            .entity_mut(wearer)
            .remove::<crate::gravity::ForcedGravity>();
    }
    let pass = world.get::<PassFlags>(wearer).map_or(0, |p| p.0) & !crate::projectile::PASSTABLE;
    let mut e = world.entity_mut(wearer);
    e.remove::<(
        Atrocinated,
        crate::gravity::UpsideDown,
        ss13_chat::speech::UpsideDownSpeech,
        crate::modsuit::ninja::SilentFootsteps,
    )>();
    if pass == 0 {
        e.remove::<PassFlags>();
    } else {
        e.insert(PassFlags(pass));
    }
    // The look is built again without the flip.
    if let Some(mut look) = world.get_mut::<Appearance>(wearer) {
        look.set_changed();
    }
    crate::multiz::z_fall(world, wearer, 1);
}

/// `check_upstairs`: open space above takes the wearer up; a planetary sky with no level above
/// takes it away.
fn check_upstairs(world: &mut World, wearer: Entity) {
    if world
        .get::<Atrocinated>(wearer)
        .is_none_or(|a| a.flown_at.is_some())
        || !crate::gravity::negative_gravity(world, wearer)
        || world
            .get::<crate::medical::surgery::Buckled>(wearer)
            .is_some()
    {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(wearer) else {
        return;
    };
    let above = world
        .get_resource::<crate::multiz::ZLevels>()
        .and_then(|z| z.step(pos, true));
    match above {
        Some(up) if crate::multiz::is_openspace(world, up) => {
            crate::multiz::z_fall(world, wearer, 1);
        }
        None if planetary(world, pos) => fly_away(world, wearer),
        _ => {}
    }
}

/// `planetary_atmos` of the open turf at `pos`.
fn planetary(world: &World, pos: TilePos) -> bool {
    crate::construction::turf_at(world, pos)
        .and_then(|t| world.get::<ss13_atmos::TurfAir>(t))
        .is_some_and(|a| a.planetary)
}

/// `fly_away`: stunned, the wearer drifts up out of sight and is gone after 5 s.
fn fly_away(world: &mut World, wearer: Entity) {
    let now = now(world);
    let Some(module) = world.get_mut::<Atrocinated>(wearer).map(|mut a| {
        a.flown_at = Some(now);
        a.module
    }) else {
        return;
    };
    world.entity_mut(module).insert(FlownOff);
    sound(world, wearer, WHIRTHUNK, 75.0, true);
    tell_mob(world, wearer, Span::UserDanger, "Это было глупо.");
    if let Some(mut effects) = crate::status_effects::effects_mut(world, wearer) {
        effects.apply(crate::status_effects::Incap::Stun, FLY_SECS as f32);
    }
    crate::animation::play(
        world,
        wearer,
        Animation::Transform(TransformAnimation {
            steps: vec![AnimationStep {
                offset: [0.0, 256.0],
                alpha: Some(0),
                ..AnimationStep::rest(FLY_SECS as f32 * 10.0)
            }],
            loops: 1,
        }),
    );
}

/// `QDEL_IN(mod.wearer, FLY_TIME)`: the flown-off wearer is gone with what it carries.
fn fly_away_ends(world: &mut World) {
    let now = now(world);
    let gone: Vec<Entity> = world
        .query::<(Entity, &Atrocinated)>()
        .iter(world)
        .filter(|(_, a)| a.flown_at.is_some_and(|t| now - t >= FLY_SECS))
        .map(|(e, _)| e)
        .collect();
    for mob in gone {
        world.entity_mut(mob).insert(Stat::Dead);
        crate::health::ghostize_gone(world, mob);
        let carried = crate::health::carried_items(world, mob);
        crate::health::despawn_all(world, carried);
        world.despawn(mob);
    }
}

/// `check_upstairs` on every step of an atrocinated wearer, and its own step sound every other
/// step.
// Cost: per tick, one lookup per mob that moved.
fn atrocinator_moves(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    let moved: Vec<(Entity, TilePos)> = cursor
        .read(world.resource::<Messages<Moved>>())
        .map(|m| (m.entity, m.to))
        .collect();
    for (mob, to) in moved {
        let Some(state) = world.get::<Atrocinated>(mob).copied() else {
            continue;
        };
        check_upstairs(world, mob);
        if world.get::<TilePos>(mob) != Some(&to) || state.flown_at.is_some() {
            continue;
        }
        if state.steps % 2 == 0 {
            crate::sound::playsound(
                world,
                crate::sound::PlaySound::new(to, ATROCINATOR_STEP, 35.0, true),
            );
        }
        if let Some(mut a) = world.get_mut::<Atrocinated>(mob) {
            a.steps += 1;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The MOD stamp

/// `/obj/item/stamp/mod/attack_self`: a radial of the other two modes.
fn stamp_attack_self(world: &mut World, client: Entity, mob: Entity, stamp: Entity) -> bool {
    let Some(atom) = world.get::<DmAtom>(stamp).cloned() else {
        return false;
    };
    if !world
        .get::<DmItem>(stamp)
        .is_some_and(|i| is_under(&i.path, MOD_STAMP))
    {
        return false;
    }
    let modes: Vec<usize> = (0..STAMP_MODES.len())
        .filter(|&i| STAMP_MODES[i].1 != atom.icon_state)
        .collect();
    let choices = modes
        .iter()
        .map(|&i| RadialChoice {
            name: STAMP_MODES[i].0.to_owned(),
            icon: crate::radial::icon_of(world, &atom.icon, STAMP_MODES[i].1),
        })
        .collect();
    let title = name(world, stamp);
    if let Some(prompt) = crate::radial::show(
        world,
        crate::radial::RadialMenu {
            client,
            actor: mob,
            anchor: stamp,
            title,
            choices,
            require_near: true,
        },
    ) {
        world.entity_mut(prompt).insert(StampAsk { stamp });
        // The prompt keeps the slices' order of `modes`.
        world.entity_mut(prompt).insert(StampModes(modes));
    }
    true
}

/// The modes offered by a [`StampAsk`] radial, in slice order.
#[derive(Component, Clone, Debug)]
struct StampModes(Vec<usize>);

/// The picked mode, if the stamp is still held (`check_menu`).
fn stamp_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, mob, answer) in pending {
        let (Some(ask), Some(modes)) = (
            world.get::<StampAsk>(prompt).copied(),
            world.get::<StampModes>(prompt).cloned(),
        ) else {
            continue;
        };
        let Some(PromptAnswer::Item(i)) = answer else {
            continue;
        };
        let Some(&mode) = modes.0.get(i) else {
            continue;
        };
        let held = world
            .get::<Inventory>(mob)
            .is_some_and(|inv| inv.hands.contains(&Some(ask.stamp)));
        let incap = crate::status_effects::incapacitation(world, mob);
        if !held || incap.incapacitated {
            continue;
        }
        let state = STAMP_MODES[mode].1;
        if let Some(mut atom) = world.get_mut::<DmAtom>(ask.stamp) {
            atom.icon_state = state.to_owned();
        }
        crate::obj_damage::set_icon_state(world, ask.stamp, state);
        sound(world, ask.stamp, CLICK, 30.0, true);
        crate::inventory::refresh_look(world, mob);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_modules_have_their_kinds() {
        let kind = |path: &str| {
            Kind::of(&ss13_mapload::modsuit::ModuleDef {
                path: path.to_owned(),
                ..Default::default()
            })
        };
        let root = ss13_mapload::modsuit::MODULE_ROOT;
        assert_eq!(kind(&format!("{root}/microwave_beam")), Kind::MicrowaveBeam);
        assert_eq!(kind(&format!("{root}/waddle")), Kind::Waddle);
        assert_eq!(kind(&format!("{root}/selfcleaner")), Kind::SelfCleaner);
        assert_eq!(kind(&format!("{root}/tanner")), Kind::Tanner);
        assert_eq!(kind(&format!("{root}/balloon/advanced")), Kind::Balloon);
        assert_eq!(
            kind(&format!("{root}/paper_dispenser")),
            Kind::PaperDispenser
        );
        assert_eq!(kind(&format!("{root}/springlock")), Kind::Springlock);
        assert_eq!(kind(&format!("{root}/atrocinator")), Kind::Atrocinator);
    }

    #[test]
    fn waddle_hops_and_tilts_by_the_roll() {
        let left = waddle_animation(-0.9);
        assert_eq!(left.steps.len(), 3);
        assert_eq!(left.steps[0].offset, [0.0, 4.0]);
        assert_eq!(left.steps[1].turn, -12.0);
        assert_eq!(left.steps[1].time_ds, 2.0);
        assert_eq!(waddle_animation(0.0).steps[1].turn, 0.0);
        assert_eq!(waddle_animation(0.9).steps[1].turn, 12.0);
    }
}
