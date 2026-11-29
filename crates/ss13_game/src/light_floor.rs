//! Light floors and circuit floors (server), after tg `code/game/turfs/open/floor/light_floor.dm`
//! and `/turf/open/floor/circuit` (`misc_floor.dm`).
//!
//! - A light floor ([`LightFloor`]) glows in its colour (range 5; flickering 3, breaking 1 —
//!   raised to `MINIMUM_USEFUL_LIGHT_RANGE` —, broken or switched off none) with the matching
//!   `light_on-N` / `light_on_flicker-N` / `light_on_broken` / `light_off` sprite. A screwdriver
//!   switches it (not the fixed-colour ones), a multitool asks the colour from a radial of the ten
//!   (`coloredlights`), a working light bulb replaces a fried one (used up). Breaking the tile
//!   fries it at random (flickering, breaking or broken); an EMP picks a random colour and breaks
//!   it with `150 / severity` percent. Dance floors (`colour_cycle`) keep their animated sprite.
//! - A circuit floor ([`CircuitFloor`]) is lit (range 2, power 1.5, its `light_color`) while its
//!   area has lighting power and it is not an `always_off` type, then it draws 120 W from the
//!   area's static lighting; unpowered it shows `[base]off`.
//! - A glass floor ([`GlassFloor`]) at the bottom of its level stack, off the mining level
//!   (`ZTRAIT_NOPARALLAX`), glows with starlight (`setup_glow`: range 2, power 1, the space
//!   turf's `light_color`, `LIGHTING_HEIGHT_SPACE`).
// shortcut: map edits of `currentcolor`, `on`, `state` and `always_off` are not read (the type's
// values are used); the red alert look of circuit floors under a nuke threat is the doomsday
// device's (`crate::silicon::malf_doomsday`); the glass floors' glow keeps its colour when the
// starlight changes (`COMSIG_STARLIGHT_COLOR_CHANGED`, the aurora) and blocks no emissives.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::light::{DmLight, MINIMUM_USEFUL_LIGHT_RANGE};
use ss13_mapload::{Areas, DmAtom, DmItem, DmTurfBuild, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Dir, IconStateId, LightSource, Optics, TilePos};
use ss13_tgui::prompt::{PromptAnswer, PromptAnswered, PromptSystems, RadialChoice};
use ss13_tgui::server::UiSystems;

use crate::emp::{EmpAct, EmpRng, EmpSystems, emp_acts};
use crate::obj_damage::is_under;
use crate::power::lighting::{LightBulb, LightStatus};
use crate::power::{AreaPower, AreaPowerChanged, Channel};
use crate::tools::{Actor, ToolKind, tell};

const LIGHT_FLOOR: &str = "/turf/open/floor/light";
const COLOUR_CYCLE: &str = "/turf/open/floor/light/colour_cycle";
const DANCEFLOOR_A: &str = "/turf/open/floor/light/colour_cycle/dancefloor_a";
const DANCEFLOOR_B: &str = "/turf/open/floor/light/colour_cycle/dancefloor_b";
const BULB: &str = "/obj/item/light/bulb";
const CIRCUIT: &str = "/turf/open/floor/circuit";
/// The circuit types with `always_off = TRUE`.
const ALWAYS_OFF: [&str; 5] = [
    "/turf/open/floor/circuit/off",
    "/turf/open/floor/circuit/no_light",
    "/turf/open/floor/circuit/green/off",
    "/turf/open/floor/circuit/red/off",
    "/turf/open/floor/circuit/red/no_power",
];
/// `CIRCUIT_FLOOR_POWERUSE`, watts on `AREA_USAGE_STATIC_LIGHT`.
const CIRCUIT_FLOOR_POWERUSE: f64 = 120.0;
/// `LIGHT_COLOR_BABY_BLUE`, the plain circuit floor's `light_color`.
const LIGHT_COLOR_BABY_BLUE: [u8; 3] = [0x00, 0xAA, 0xDC];

/// `LIGHTFLOOR_FINE`, `_FLICKER`, `_BREAKING`, `_BROKEN`.
pub const LIGHTFLOOR_FINE: u8 = 0;
pub const LIGHTFLOOR_FLICKER: u8 = 1;
pub const LIGHTFLOOR_BREAKING: u8 = 2;
pub const LIGHTFLOOR_BROKEN: u8 = 3;

/// `coloredlights`: cyan, soft red, orange, green, dim yellow, dark blue, lavender, white, slime
/// lamp, fire.
const COLORED_LIGHTS: [[u8; 3]; 10] = [
    [0x7D, 0xE1, 0xE1],
    [0xFA, 0x82, 0x82],
    [0xFA, 0x96, 0x32],
    [0x64, 0xC8, 0x64],
    [0xE1, 0xE1, 0x7D],
    [0x64, 0x96, 0xFA],
    [0x9B, 0x51, 0xFF],
    [0xFF, 0xFF, 0xFF],
    [0xAF, 0xC8, 0x4B],
    [0xFA, 0xA0, 0x19],
];
const COLOR_NAMES: [&str; 10] = [
    "Голубой",
    "Красный",
    "Оранжевый",
    "Зелёный",
    "Жёлтый",
    "Синий",
    "Лавандовый",
    "Белый",
    "Салатовый",
    "Огненный",
];

/// A light floor's `on`, `state` and `currentcolor` (an index of [`COLORED_LIGHTS`]).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightFloor {
    pub on: bool,
    pub state: u8,
    pub color: usize,
}

impl Default for LightFloor {
    fn default() -> Self {
        Self {
            on: true,
            state: LIGHTFLOOR_FINE,
            color: 0,
        }
    }
}

/// A circuit floor's `on` (`None`: tg's `-1` before the first power check) and the sprite it
/// was mapped with (`initial(icon_state)`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CircuitFloor {
    pub on: Option<bool>,
    initial: Option<IconStateId>,
}

/// `/turf/open/floor/glass`: its starlight glow is set up once.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlassFloor;

const GLASS_FLOOR: &str = "/turf/open/floor/glass";
const SPACE: &str = "/turf/open/space";
/// `COLOR_STARLIGHT`, the fallback of space's `light_color`.
const COLOR_STARLIGHT: [u8; 3] = [0x85, 0x89, 0xFA];
/// `LIGHTING_HEIGHT_SPACE`.
const LIGHTING_HEIGHT_SPACE: f32 = -0.5;

/// On a multitool's colour radial.
#[derive(Component, Clone, Copy, Debug)]
struct ColourAsk {
    floor: Entity,
    multitool: Entity,
}

pub struct LightFloorPlugin;

impl Plugin for LightFloorPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(setup)
            .add_observer(circuit_gone)
            .add_systems(
                Update,
                (
                    (init_light_floors, init_circuits, circuit_power, init_glass).chain(),
                    emp.in_set(EmpSystems::Effects),
                    colour_answers
                        .in_set(UiSystems::Handle)
                        .after(PromptSystems::Answer),
                ),
            );
    }
}

fn setup(add: On<Add<DmTurfBuild>>, turfs: Query<&DmTurfBuild>, mut commands: Commands) {
    let Ok(build) = turfs.get(add.entity) else {
        return;
    };
    if is_under(&build.path, LIGHT_FLOOR) {
        commands
            .entity(add.entity)
            .insert_if_new(LightFloor::default());
    } else if is_under(&build.path, GLASS_FLOOR) {
        commands.entity(add.entity).insert_if_new(GlassFloor);
    } else if is_under(&build.path, CIRCUIT) {
        commands.entity(add.entity).insert_if_new(CircuitFloor {
            on: None,
            initial: None,
        });
    }
}

fn path(world: &World, turf: Entity) -> &str {
    world
        .get::<DmTurfBuild>(turf)
        .map_or("", |b| b.path.as_str())
}

fn icon(world: &World, turf: Entity, state: &str) -> Option<IconStateId> {
    let dmi = &world.get::<DmAtom>(turf)?.icon;
    world.get_resource::<IconIndex>()?.get(dmi, state)
}

fn set_icon(world: &mut World, turf: Entity, id: Option<IconStateId>) {
    if let (Some(id), Some(mut appearance)) = (id, world.get_mut::<Appearance>(turf))
        && appearance.icon_state != id
    {
        appearance.icon_state = id;
    }
}

fn set_light(world: &mut World, turf: Entity, light: Option<LightSource>) {
    let mut optics = world.get::<Optics>(turf).cloned().unwrap_or_default();
    if optics.light != light {
        optics.light = light;
        world.entity_mut(turf).insert(optics);
    }
}

fn glow(range: f32, power: f32, color: [u8; 3]) -> LightSource {
    LightSource {
        range,
        power,
        color,
        height: 1.0,
        angle: 360,
        dir: Dir::North,
        offset: [0, 0],
    }
}

fn init_light_floors(world: &mut World) {
    let new: Vec<Entity> = world
        .query_filtered::<Entity, Added<LightFloor>>()
        .iter(world)
        .collect();
    for turf in new {
        refresh(world, turf);
    }
}

/// `/turf/open/floor/light/update_appearance`: its light and sprite.
pub fn refresh(world: &mut World, turf: Entity) {
    let Some(f) = world.get::<LightFloor>(turf).copied() else {
        return;
    };
    let color = COLORED_LIGHTS[f.color];
    let range = match (f.on, f.state) {
        (false, _) => None,
        (true, LIGHTFLOOR_FINE) => Some(5.0),
        (true, LIGHTFLOOR_FLICKER) => Some(3.0),
        (true, LIGHTFLOOR_BREAKING) => Some(MINIMUM_USEFUL_LIGHT_RANGE),
        _ => None,
    };
    set_light(world, turf, range.map(|r| glow(r, 1.0, color)));
    let n = f.color + 1;
    let state = match (f.on, f.state) {
        (false, _) => "light_off".to_owned(),
        (true, LIGHTFLOOR_FINE) => {
            let path = path(world, turf);
            if is_under(path, DANCEFLOOR_A) {
                "light_on-dancefloor_A".to_owned()
            } else if is_under(path, DANCEFLOOR_B) {
                "light_on-dancefloor_B".to_owned()
            } else if is_under(path, COLOUR_CYCLE) {
                "light_on-cycle_all".to_owned()
            } else {
                format!("light_on-{n}")
            }
        }
        (true, LIGHTFLOOR_FLICKER) => format!("light_on_flicker-{n}"),
        (true, LIGHTFLOOR_BREAKING) => "light_on_broken".to_owned(),
        _ => "light_off".to_owned(),
    };
    let id = icon(world, turf, &state);
    set_icon(world, turf, id);
}

/// `/turf/open/floor/light/break_tile`: the bulb fries (`pick(FLICKER, BREAKING, BROKEN)`).
pub fn break_light(world: &mut World, turf: Entity) {
    if world.get::<LightFloor>(turf).is_none() {
        return;
    }
    let state = world
        .resource_mut::<crate::combat::CombatRng>()
        .range(u32::from(LIGHTFLOOR_FLICKER), u32::from(LIGHTFLOOR_BROKEN)) as u8;
    if let Some(mut f) = world.get_mut::<LightFloor>(turf) {
        f.state = state;
    }
    refresh(world, turf);
}

/// `screwdriver_act` and `multitool_act` of a light floor. True when it was one.
pub fn tool_act(world: &mut World, actor: Actor, kind: ToolKind, turf: Entity) -> bool {
    if world.get::<LightFloor>(turf).is_none() {
        return false;
    }
    // `can_modify_colour` is FALSE only on the colour cycling dance floors.
    let cycle = is_under(path(world, turf), COLOUR_CYCLE);
    match kind {
        ToolKind::Screwdriver => {
            if let Some(mut f) = world.get_mut::<LightFloor>(turf) {
                f.on = !f.on;
            }
            refresh(world, turf);
            true
        }
        ToolKind::Multitool => {
            if cycle {
                return true;
            }
            let choices = (1..=COLORED_LIGHTS.len())
                .map(|n| RadialChoice {
                    name: COLOR_NAMES[n - 1].to_owned(),
                    icon: icon(world, turf, &format!("light_on-{n}")),
                })
                .collect();
            if let (Some(multitool), Some(prompt)) = (
                actor.item,
                crate::radial::show(
                    world,
                    crate::radial::RadialMenu {
                        client: actor.client,
                        actor: actor.mob,
                        anchor: turf,
                        title: "Светящийся пол".to_owned(),
                        choices,
                        require_near: true,
                    },
                ),
            ) {
                world.entity_mut(prompt).insert(ColourAsk {
                    floor: turf,
                    multitool,
                });
            }
            true
        }
        _ => false,
    }
}

/// `check_menu`, then `currentcolor = choice`.
fn colour_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, mob, answer) in pending {
        let Some(ask) = world.get::<ColourAsk>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Item(i)) = answer else {
            continue;
        };
        let holding = world
            .get::<crate::inventory::Inventory>(mob)
            .is_some_and(|inv| inv.hands.contains(&Some(ask.multitool)));
        if i >= COLORED_LIGHTS.len()
            || !holding
            || !crate::radial::can_still_use(world, mob, ask.floor)
        {
            continue;
        }
        let Some(mut f) = world.get_mut::<LightFloor>(ask.floor) else {
            continue;
        };
        f.color = i;
        refresh(world, ask.floor);
    }
}

/// `/turf/open/floor/light/item_interaction`: a working bulb fixes a fried floor. True when the
/// click is used up.
pub fn item_interaction(world: &mut World, actor: Actor, held: Entity, turf: Entity) -> bool {
    let Some(f) = world.get::<LightFloor>(turf).copied() else {
        return false;
    };
    if !world
        .get::<DmItem>(held)
        .is_some_and(|i| is_under(&i.path, BULB))
    {
        return false;
    }
    let client = actor.client;
    if world
        .get::<LightBulb>(held)
        .is_some_and(|b| b.status != LightStatus::Ok)
    {
        tell(world, client, Span::Danger, "Лампочка разбита!");
        return true;
    }
    if f.state == LIGHTFLOOR_FINE {
        tell(
            world,
            client,
            Span::Notice,
            "Лампочка в порядке, менять её не нужно.",
        );
        return true;
    }
    world.despawn(held);
    if let Some(mut f) = world.get_mut::<LightFloor>(turf) {
        f.state = LIGHTFLOOR_FINE;
    }
    refresh(world, turf);
    tell(world, client, Span::Notice, "Вы заменяете лампочку.");
    true
}

/// `/turf/open/floor/light/emp_act`.
fn emp(world: &mut World, mut cursor: Local<MessageCursor<EmpAct>>) {
    for ev in emp_acts(world, &mut cursor) {
        if !ev.hits_self() {
            continue;
        }
        let Some(f) = world.get::<LightFloor>(ev.target).copied() else {
            continue;
        };
        if f.state == LIGHTFLOOR_BROKEN {
            continue;
        }
        let color = world
            .resource_mut::<crate::combat::CombatRng>()
            .range(0, COLORED_LIGHTS.len() as u32 - 1) as usize;
        if let Some(mut f) = world.get_mut::<LightFloor>(ev.target) {
            f.color = color;
        }
        refresh(world, ev.target);
        let breaks = world
            .resource_mut::<EmpRng>()
            .prob(150.0 / f64::from(ev.severity));
        if breaks && let Some(&pos) = world.get::<TilePos>(ev.target) {
            crate::turf_damage::break_tile(world, pos);
        }
    }
}

/// `examine` of a light floor.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(f) = world.get::<LightFloor>(target) else {
        return;
    };
    for text in [
        "На его краю есть небольшая трещина.",
        "Мультитулом можно сменить цвет.",
        "Отвёрткой его можно включить или выключить.",
    ] {
        lines.push((Span::Notice, text.to_owned()));
    }
    if f.state != LIGHTFLOOR_FINE {
        lines.push((Span::Danger, "Похоже, лампочка перегорела!".to_owned()));
    }
}

/// `/turf/open/floor/glass/setup_glow`.
fn init_glass(world: &mut World) {
    let new: Vec<(Entity, TilePos)> = world
        .query_filtered::<(Entity, &TilePos), Added<GlassFloor>>()
        .iter(world)
        .map(|(e, &p)| (e, p))
        .collect();
    if new.is_empty() {
        return;
    }
    let mining = ss13_mapload::mining_z(world);
    let color = world
        .get_resource::<ss13_proto::Prototypes>()
        .and_then(|p| p.get(SPACE))
        .and_then(|p| p.get::<DmLight>())
        .and_then(|l| l.light_color)
        .map_or(COLOR_STARLIGHT, |[r, g, b, _]| [r, g, b]);
    for (turf, pos) in new {
        let bottom = world
            .get_resource::<crate::multiz::ZLevels>()
            .is_none_or(|z| z.below(pos.z).is_none());
        if bottom && mining != Some(pos.z) {
            let mut light = glow(2.0, 1.0, color);
            light.height = LIGHTING_HEIGHT_SPACE;
            set_light(world, turf, Some(light));
        }
    }
}

fn init_circuits(world: &mut World) {
    let new: Vec<Entity> = world
        .query_filtered::<Entity, Added<CircuitFloor>>()
        .iter(world)
        .collect();
    for turf in new {
        let mapped = world.get::<Appearance>(turf).map(|a| a.icon_state);
        if let Some(mut c) = world.get_mut::<CircuitFloor>(turf) {
            c.initial = mapped;
        }
        handle_powerchange(world, turf);
    }
}

/// `COMSIG_AREA_POWER_CHANGE` of the circuit floors in the areas that changed.
// Cost: per area power change (rare), one pass over the circuit floors (a few hundred at most).
fn circuit_power(world: &mut World, mut cursor: Local<MessageCursor<AreaPowerChanged>>) {
    let Some(messages) = world.get_resource::<Messages<AreaPowerChanged>>() else {
        return;
    };
    let mut changed: Vec<Entity> = cursor.read(messages).map(|c| c.0).collect();
    if changed.is_empty() {
        return;
    }
    changed.sort_unstable();
    changed.dedup();
    let floors: Vec<Entity> = {
        let mut q = world.query_filtered::<(Entity, &TilePos), With<CircuitFloor>>();
        let areas = world.get_resource::<Areas>();
        q.iter(world)
            .filter(|(_, pos)| {
                areas
                    .and_then(|a| a.area_at(**pos))
                    .is_some_and(|a| changed.contains(&a))
            })
            .map(|(e, _)| e)
            .collect()
    };
    for turf in floors {
        handle_powerchange(world, turf);
    }
}

fn area_of(world: &World, turf: Entity) -> Option<Entity> {
    let &pos = world.get::<TilePos>(turf)?;
    world.get_resource::<Areas>()?.area_at(pos)
}

/// `handle_powerchange`: on with the area's lighting power (an area without power data is
/// treated as powered), its static load follows, then `update_appearance`.
fn handle_powerchange(world: &mut World, turf: Entity) {
    let Some(circuit) = world.get::<CircuitFloor>(turf).copied() else {
        return;
    };
    let path = path(world, turf).to_owned();
    let area = area_of(world, turf);
    let on = !ALWAYS_OFF.iter().any(|p| is_under(&path, p))
        && area
            .and_then(|a| world.get::<AreaPower>(a))
            .is_none_or(|p| p.powered(Channel::Light));
    if circuit.on == Some(on) {
        return;
    }
    if let Some(mut power) = area.and_then(|a| world.get_mut::<AreaPower>(a)) {
        let load = &mut power.static_power[Channel::Light as usize];
        if on {
            *load += CIRCUIT_FLOOR_POWERUSE;
        } else if circuit.on == Some(true) {
            *load -= CIRCUIT_FLOOR_POWERUSE;
        }
    }
    if let Some(mut c) = world.get_mut::<CircuitFloor>(turf) {
        c.on = Some(on);
    }
    let color = world
        .get::<DmLight>(turf)
        .and_then(|l| l.light_color)
        .map_or(LIGHT_COLOR_BABY_BLUE, |[r, g, b, _]| [r, g, b]);
    set_light(world, turf, on.then(|| glow(2.0, 1.5, color)));
    let id = if on {
        circuit.initial
    } else {
        let base = if is_under(&path, "/turf/open/floor/circuit/green") {
            "gcircuit"
        } else if is_under(&path, "/turf/open/floor/circuit/red") {
            "rcircuit"
        } else {
            "bcircuit"
        };
        icon(world, turf, &format!("{base}off"))
    };
    set_icon(world, turf, id);
}

/// `/turf/open/floor/circuit/Destroy`: a lit floor's load leaves its area.
fn circuit_gone(
    remove: On<Remove<CircuitFloor>>,
    floors: Query<(&CircuitFloor, &TilePos)>,
    areas: Option<Res<Areas>>,
    mut power: Query<&mut AreaPower>,
) {
    let Ok((circuit, &pos)) = floors.get(remove.entity) else {
        return;
    };
    if circuit.on != Some(true) {
        return;
    }
    if let Some(mut p) = areas
        .and_then(|a| a.area_at(pos))
        .and_then(|a| power.get_mut(a).ok())
    {
        p.static_power[Channel::Light as usize] -= CIRCUIT_FLOOR_POWERUSE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_names_line_up() {
        assert_eq!(COLORED_LIGHTS.len(), COLOR_NAMES.len());
        assert_eq!(
            COLORED_LIGHTS[0],
            [0x7D, 0xE1, 0xE1],
            "LIGHT_COLOR_CYAN first"
        );
        assert!(ALWAYS_OFF.iter().all(|p| is_under(p, CIRCUIT)));
    }

    /// Fine: range 5 in its colour; off: dark; fried: flicker 3, breaking 1.4 or nothing.
    #[test]
    fn light_follows_state() {
        let mut world = World::new();
        world.init_resource::<crate::combat::CombatRng>();
        let turf = world.spawn(LightFloor::default()).id();
        refresh(&mut world, turf);
        let light = world.get::<Optics>(turf).unwrap().light.unwrap();
        assert_eq!((light.range, light.color), (5.0, COLORED_LIGHTS[0]));
        world.get_mut::<LightFloor>(turf).unwrap().on = false;
        refresh(&mut world, turf);
        assert!(world.get::<Optics>(turf).unwrap().light.is_none());
        world.get_mut::<LightFloor>(turf).unwrap().on = true;
        break_light(&mut world, turf);
        let state = world.get::<LightFloor>(turf).unwrap().state;
        let range = world.get::<Optics>(turf).unwrap().light.map(|l| l.range);
        let expected = match state {
            LIGHTFLOOR_FLICKER => Some(3.0),
            LIGHTFLOOR_BREAKING => Some(MINIMUM_USEFUL_LIGHT_RANGE),
            LIGHTFLOOR_BROKEN => None,
            other => panic!("not fried: {other}"),
        };
        assert_eq!(range, expected);
    }
}
