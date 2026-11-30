//! The Nightwatcher's lantern (`items/heretic_lantern.dm`, `/obj/item/flashlight/lantern/heretic`):
//! switched like a flashlight (`crate::devices::flashlight`); lit, it is bulky, says so, and
//! every 2 s (`SSobj`) it burns like an open flame and flares at whoever sees it within
//! `light_range - 1` tiles: two times in three, at most once per 5 s per mob, by the mob's eye
//! protection (plus a level per 3 power of the lights on its tile), harder the longer they
//! keep looking. Heretics, their monsters and welder-grade eyes are spared.
// The trance tg rolls for long exposure (`pick_list(HERETIC_INFLUENCE_FILE, "hypnosis")`) never
// starts in BandaStation: its `heretic_influences.json` has no `hypnosis` list, and a hypnosis
// without a phrase deletes itself.
// Cost: per lit lantern, every 2 s one `view(4)` and the lights within 8 tiles of each seer.

use super::*;
use crate::vision::EYE_PROTECTION_INFINITY;
use ss13_shared::protocol::InventorySlot;

pub const HERETIC_LANTERN: &str = "/obj/item/flashlight/lantern/heretic";
/// `heat`, and `open_flame`'s `hotspot_expose(heat, 5)`.
const LANTERN_HEAT: f64 = 2400.0;
const FLAME_VOLUME: f64 = 5.0;
/// `SSobj` `wait`.
const PROCESS_SECS: f64 = 2.0;
/// `effect_cds`: a mob is flared at most this often.
const EFFECT_COOLDOWN: f64 = 5.0;
/// `WEIGHT_CLASS_NORMAL`, `WEIGHT_CLASS_BULKY`.
const NORMAL: u8 = 3;
const BULKY: u8 = 4;
/// `FLASH_PROTECTION_*`.
const HYPER_SENSITIVE: i32 = -2;
const SENSITIVE: i32 = -1;
const NONE: i32 = 0;
const FLASH: i32 = 1;
const WELDER: i32 = 2;
const WELDER_HYPER_SENSITIVE: i32 = 4;

const LANTERN_KNOWLEDGE: &str = "/datum/heretic_knowledge/nightwatchers_lantern";
const CANDLE: &str = "/obj/item/flashlight/flare/candle";
/// `start_on`: the only candles that burn here (no candle lighting yet, see
/// `crate::service::religion`).
const INFINITE_CANDLE: &str = "/obj/item/flashlight/flare/candle/infinite";

/// `nightwatchers_lantern/recipe_snowflake_check`: unlit candles do not count.
pub(super) fn lantern_atoms(path: &str, atoms: &mut Vec<Candidate<Entity>>) {
    if path != LANTERN_KNOWLEDGE {
        return;
    }
    atoms.retain(|c| {
        !knowledge::is_type(&c.path, CANDLE) || knowledge::is_type(&c.path, INFINITE_CANDLE)
    });
}

/// The lantern's own state: lit as last seen, the next `process`, `effect_cds`, `tick_counts`.
#[derive(Component, Clone, Debug, Default)]
pub struct BurningLantern {
    lit: bool,
    next_process: f64,
    cooldowns: Vec<(Entity, f64)>,
    ticks: Vec<(Entity, i32)>,
}

pub(super) fn build(app: &mut App) {
    app.add_observer(tag_lantern)
        .add_systems(Update, lantern_tick.before(crate::health::HealthSystems));
}

fn tag_lantern(
    add: On<Add<ss13_mapload::DmItem>>,
    items: Query<&ss13_mapload::DmItem>,
    mut commands: Commands,
) {
    if items
        .get(add.entity)
        .is_ok_and(|i| i.path == HERETIC_LANTERN)
    {
        commands
            .entity(add.entity)
            .try_insert_if_new(BurningLantern::default());
    }
}

/// Where the lantern acts from: itself on the floor, its holder when carried (`isturf(loc) ?
/// src : loc`); nothing inside a container.
fn center_of(world: &World, lantern: Entity) -> Option<(Entity, TilePos)> {
    if let Some(&pos) = world.get::<TilePos>(lantern) {
        return Some((lantern, pos));
    }
    let holder = world.get::<CarriedBy>(lantern)?.0;
    Some((holder, *world.get::<TilePos>(holder)?))
}

fn lantern_tick(world: &mut World) {
    let mut q = world.query::<(
        Entity,
        &BurningLantern,
        &crate::devices::flashlight::Flashlight,
    )>();
    let all: Vec<(Entity, BurningLantern, bool, f32)> = q
        .iter(world)
        .map(|(e, l, f)| (e, l.clone(), f.on, f.light.map_or(0.0, |l| l.range)))
        .collect();
    if all.is_empty() {
        return;
    }
    let t = now(world);
    for (lantern, mut state, on, range) in all {
        if on != state.lit {
            state.lit = on;
            state.next_process = t;
            set_light_on(world, lantern, on);
        }
        if state.lit && state.next_process <= t {
            state.next_process = t + PROCESS_SECS;
            process(world, lantern, &mut state, range, t);
        }
        if world.get_entity(lantern).is_ok() {
            world.entity_mut(lantern).insert(state);
        }
    }
}

/// `set_light_on`: bulky, outlined and announced when lit, back to normal when put out.
// shortcut: no flicker of the light (`fire_flicker_middleman`), and the waves are not re-rolled
// on pickup and drop (`equipped`/`dropped`: the same wobble, new random directions).
fn set_light_on(world: &mut World, lantern: Entity, on: bool) {
    if on {
        let outline = crate::filters::outline(1.0, [0x0b, 0x80, 0x00, 255]);
        crate::filters::add_filter(world, lantern, "lantern_pulse", 1.0, outline);
        crate::filters::apply_wibbly_filters(world, lantern);
    } else {
        crate::filters::remove_filter(world, lantern, "lantern_pulse");
        crate::filters::remove_wibbly_filters(world, lantern, 0.0);
    }
    if let Some(mut weight) = world.get_mut::<ss13_mapload::DmWeight>(lantern) {
        weight.w_class = if on { BULKY } else { NORMAL };
    }
    let Some((at, _)) = center_of(world, lantern) else {
        return;
    };
    let what = what_of(world, lantern, at);
    let text = if on {
        format!("{what} flickers to life, casting eerie shadows around it.")
    } else {
        format!("{what} flickers out, the shadows retreating.")
    };
    crate::medical::visible(world, at, &text, &text, Span::Notice);
}

/// `(src == center) ? src : "[center]'s [src]"`.
fn what_of(world: &World, lantern: Entity, center: Entity) -> String {
    let name = name_of(world, lantern);
    if center == lantern {
        name
    } else {
        format!("{}'s {name}", name_of(world, center))
    }
}

/// `process`: `open_flame(heat, slot_flags|ITEM_SLOT_HANDS|ITEM_SLOT_SUITSTORE)` and the pulse.
fn process(world: &mut World, lantern: Entity, state: &mut BurningLantern, range: f32, t: f64) {
    let Some((center, pos)) = center_of(world, lantern) else {
        return;
    };
    let flames = center == lantern
        || world
            .get::<Inventory>(center)
            .and_then(|i| i.slot_of(lantern))
            .is_some_and(|s| {
                matches!(
                    s,
                    InventorySlot::LeftHand
                        | InventorySlot::RightHand
                        | InventorySlot::Belt
                        | InventorySlot::SuitStorage
                )
            });
    if flames && let Some(mut atmos) = world.get_resource_mut::<ss13_atmos::Atmos>() {
        atmos.hotspot_expose(pos, LANTERN_HEAT, FLAME_VOLUME, false);
    }
    // `viewers(light_range - 1, center)`.
    let reach = (range - 1.0).max(0.0);
    let seers = seers(world, pos, reach);
    let what = what_of(world, lantern, center);
    for &seer in &seers {
        try_effect_pulse(world, seer, state, &what, t);
    }
    // Unaffected, a mob's count goes down by one.
    state.ticks.retain_mut(|(e, n)| {
        if !seers.contains(e) {
            *n -= 1;
        }
        *n > 0
    });
    state.cooldowns.retain(|(_, until)| *until >= t);
}

/// The living mobs on the tiles in view of `pos`.
fn seers(world: &World, pos: TilePos, range: f32) -> Vec<Entity> {
    let index = world.resource::<ss13_world::SpatialIndex>();
    let opaque = |p: TilePos| {
        index
            .on_tile(p)
            .iter()
            .any(|&e| world.get::<ss13_mapload::Opaque>(e).is_some())
    };
    let tiles = crate::sound::hearing_view(pos, range, opaque, |p| index.in_bounds(p));
    let mut out: Vec<Entity> = index
        .in_radius(pos, range.ceil() as u32)
        .filter(|&e| {
            is_living(world, e)
                && world.get::<TilePos>(e).is_some_and(|p| tiles.contains(p))
                && world.get::<crate::closets::InCloset>(e).is_none()
        })
        .collect();
    out.sort();
    out
}

/// The summed `light_power` of the lights that reach `pos`, mobs' fire excluded (tg: the
/// sources of the tile's four lighting corners but `moblight`s).
fn light_power_at(world: &World, pos: TilePos) -> f32 {
    let index = world.resource::<ss13_world::SpatialIndex>();
    index
        .in_radius(pos, 8)
        .filter_map(|e| {
            let light = world.get::<ss13_shared::Optics>(e)?.light?;
            let &src = world.get::<TilePos>(e)?;
            if crate::fire::lit_by_fire(world, e) {
                return None;
            }
            let distance = src.chebyshev(pos)?;
            (distance as f32 <= light.range
                && crate::mobs::ai::behaviors::can_see(world, src, pos, light.range.ceil() as u32))
            .then_some(light.power)
        })
        .sum()
}

fn eyes_loss(world: &mut World, mob: Entity, amount: f32, maximum: Option<f32>) {
    use crate::medical::organs::{Slot, adjust_organ_loss, adjust_organ_loss_up_to};
    match maximum {
        Some(max) => adjust_organ_loss_up_to(world, mob, Slot::Eyes, amount, max),
        None => adjust_organ_loss(world, mob, Slot::Eyes, amount),
    }
}

fn confuse(world: &mut World, mob: Entity, secs: f32) {
    crate::status_effects::adjust_timed(
        world,
        mob,
        crate::status_effects::Timed::Confusion,
        secs,
        None,
    );
}

/// `try_effect_pulse`.
fn try_effect_pulse(
    world: &mut World,
    seer: Entity,
    state: &mut BurningLantern,
    what: &str,
    t: f64,
) {
    // A tiny bit of variance.
    if world.resource_mut::<CombatRng>().chance(33.0) {
        return;
    }
    if state
        .cooldowns
        .iter()
        .any(|&(e, until)| e == seer && until >= t)
    {
        return;
    }
    let tick_count = state
        .ticks
        .iter()
        .find(|(e, _)| *e == seer)
        .map_or(0, |(_, n)| *n);
    let mut protection = if world.get::<HumanLook>(seer).is_some() {
        crate::security::eye_protection(world, seer)
    } else {
        0
    };
    if protection >= WELDER_HYPER_SENSITIVE || is_heretic_or_monster(world, seer) {
        state.ticks.retain_mut(|(e, n)| {
            if *e == seer {
                *n -= 1;
            }
            *n > 0
        });
        return;
    }
    if protection < EYE_PROTECTION_INFINITY
        && let Some(&at) = world.get::<TilePos>(seer)
    {
        // Bright lights around take the edge off (free levels of eye protection).
        protection += (light_power_at(world, at) / 3.0).round().max(0.0) as i32;
    }
    state.cooldowns.retain(|(e, _)| *e != seer);
    state.cooldowns.push((seer, t + EFFECT_COOLDOWN));
    match state.ticks.iter_mut().find(|(e, _)| *e == seer) {
        Some((_, n)) => *n = tick_count + 1,
        None => state.ticks.push((seer, tick_count + 1)),
    }
    let stamina = world
        .get::<crate::status_effects::StatusEffects>(seer)
        .map_or(0.0, |e| e.stamina);
    let flinch = format!("{what} emits a bright flash of light, causing you to flinch.");
    match protection {
        p if p > WELDER => {
            chat_to(
                world,
                seer,
                Span::Notice,
                format!("{what} emits a bright flash of light."),
            );
        }
        WELDER => {
            chat_to(world, seer, Span::Danger, flinch);
            eyes_loss(world, seer, 3.0, Some(30.0));
        }
        FLASH => {
            chat_to(world, seer, Span::Danger, flinch);
            eyes_loss(world, seer, 4.0, Some(40.0));
            crate::vision::adjust_eye_blur(world, seer, 2.0);
            if tick_count > 2 && (stamina < 60.0 || (tick_count > 8 && stamina < 100.0)) {
                crate::status_effects::adjust_stamina(world, seer, 10.0);
            }
            if tick_count > 3 {
                confuse(world, seer, 2.0);
            }
        }
        NONE => {
            chat_to(
                world,
                seer,
                Span::Danger,
                format!("A bright flash of light from {what} blinds you for a moment!"),
            );
            eyes_loss(world, seer, 5.0, None);
            crate::vision::adjust_temp_blindness(world, seer, 1.0);
            crate::vision::adjust_eye_blur(world, seer, 4.0);
            if tick_count > 2 && (stamina < 60.0 || (tick_count > 8 && stamina < 100.0)) {
                crate::status_effects::adjust_stamina(world, seer, 10.0);
            }
            if tick_count > 3 {
                confuse(world, seer, 4.0);
            }
        }
        SENSITIVE => {
            chat_to(
                world,
                seer,
                Span::Danger,
                format!("A bright flash of light from {what} blinds you!"),
            );
            eyes_loss(world, seer, 8.0, None);
            crate::vision::adjust_temp_blindness(world, seer, 2.0);
            crate::vision::adjust_eye_blur(world, seer, 8.0);
            if tick_count > 1 && (stamina < 80.0 || (tick_count > 6 && stamina < 120.0)) {
                crate::status_effects::adjust_stamina(world, seer, 10.0);
            }
            if tick_count > 2 {
                confuse(world, seer, if tick_count > 3 { 8.0 } else { 4.0 });
            }
        }
        p if p <= HYPER_SENSITIVE => {
            chat_to(
                world,
                seer,
                Span::Danger,
                format!("A bright flash of light from {what} blinds you!"),
            );
            eyes_loss(world, seer, 15.0, None);
            crate::vision::adjust_temp_blindness(world, seer, 4.0);
            crate::vision::adjust_eye_blur(world, seer, 12.0);
            if stamina < 80.0 || (tick_count > 4 && stamina < 120.0) {
                crate::status_effects::adjust_stamina(world, seer, 30.0);
            }
            if tick_count > 1 {
                confuse(world, seer, if tick_count > 2 { 12.0 } else { 6.0 });
            }
        }
        _ => {}
    }
}
