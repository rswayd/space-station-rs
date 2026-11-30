//! The space suit's thermal regulator (server), after tg `/obj/item/clothing/suit/space`
//! (`code/modules/clothing/spacesuits/_spacesuits.dm`).
//!
//! - Every space suit is made with a cell inside (`Initialize`: a high-capacity cell, a hyper
//!   cell for the syndicate and bounty hunter suits); an outfit turns its regulator on
//!   (`on_outfit_equip`), a mapped or spawned suit starts with it off.
//! - Worn as the outer suit with the regulator on, each Life tick takes `THERMAL_REGULATOR_COST`
//!   from the cell and moves the body towards `temperature_setting` (`crate::breath`); without a
//!   cell, or out of charge, the regulator switches itself off. On, the suit's cold protection
//!   is `SPACE_SUIT_MIN_TEMP_PROTECT`, off `SPACE_SUIT_MIN_TEMP_PROTECT_OFF` (its DM value).
//! - The "Toggle Suit Thermal Regulator" button of the worn suit switches it (not without
//!   charge). Alt-click or a crowbar opens and closes the cell cover; with it open a cell goes
//!   in, and ctrl-click or use in hand takes it out into the hands. A screwdriver asks for the
//!   temperature (20..45 °C, emagged -20..120 °C). Examine shows the regulator, the setting, the
//!   charge and the cover. An EMP that reaches the contents hits the cell.
// shortcut: no battery HUD icon (`/atom/movable/screen/spacesuit`, moved to ui/hud.md; the
// state is [`hud_state`]), the button keeps the suit's sprite instead of `thermal_on/off`; no
// inducer refusal (no inducers on suits), no fishing modifier, no `equipment_bodypart_texture`.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_shared::chat::Span;
use ss13_shared::protocol::InventorySlot;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, ask_world};

use crate::breath::BODYTEMP_NORMAL;
use crate::emp::{EmpAct, EmpSystems};
use crate::inventory::Inventory;
use crate::mecha::core::ItemCell;
use crate::security::name_of;
use crate::storage::StoredIn;
use crate::tools::{ToolKind, tell, tell_mob, tool_of};

pub const SPACE_SUIT: &str = "/obj/item/clothing/suit/space";
const HIGH_CELL: &str = "/obj/item/stock_parts/power_store/cell/high";
const HYPER_CELL: &str = "/obj/item/stock_parts/power_store/cell/hyper";
/// The suits whose `cell` is a hyper cell (`syndi.dm`, `bountyhunter.dm`).
const HYPER_SUITS: [&str; 2] = [
    "/obj/item/clothing/suit/space/syndicate",
    "/obj/item/clothing/suit/space/hunter",
];
const CELL: &str = "/obj/item/stock_parts/power_store/cell";
/// `THERMAL_REGULATOR_COST` (`0.018 * STANDARD_CELL_CHARGE`), joules per process.
pub const THERMAL_REGULATOR_COST: f64 = 0.018 * 10_000.0;
/// `T0C`.
const T0C: f64 = 273.15;
pub const TOGGLE_BUTTON: &str = "Toggle Suit Thermal Regulator";

/// `cell`, `cell_cover_open`, `thermal_on`, `temperature_setting` (kelvin) and `EMAGGED`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct SpaceSuit {
    /// [`cell_of`] checks it is still inside.
    pub cell: Option<Entity>,
    pub cover_open: bool,
    pub thermal_on: bool,
    pub temperature_setting: f64,
    pub emagged: bool,
    /// `Initialize` already made its cell.
    stocked: bool,
}

impl Default for SpaceSuit {
    fn default() -> Self {
        Self {
            cell: None,
            cover_open: false,
            thermal_on: false,
            temperature_setting: BODYTEMP_NORMAL,
            emagged: false,
            stocked: false,
        }
    }
}

/// A screwdriver's temperature prompt.
#[derive(Component, Clone, Copy, Debug)]
struct TemperatureAsk {
    suit: Entity,
    low: f64,
    high: f64,
}

pub(super) fn build(app: &mut App) {
    app.add_observer(add_suit)
        .add_systems(
            Update,
            temperature_answers.after(crate::click::ResolveClicks),
        )
        .add_systems(
            Update,
            emp_cells
                .in_set(EmpSystems::Effects)
                .run_if(any_with_component::<SpaceSuit>),
        );
}

fn add_suit(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    if !items
        .get(add.entity)
        .is_ok_and(|i| is_under(&i.path, SPACE_SUIT))
    {
        return;
    }
    let suit = add.entity;
    commands.entity(suit).insert_if_new(SpaceSuit::default());
    commands.queue(move |world: &mut World| stock(world, suit));
}

/// `Initialize`: `cell = new cell(src)`, once.
pub fn stock(world: &mut World, suit: Entity) {
    let Some(state) = world.get::<SpaceSuit>(suit) else {
        return;
    };
    if state.stocked {
        return;
    }
    let path = world.get::<DmItem>(suit).map_or("", |i| i.path.as_str());
    let cell_path = if HYPER_SUITS.iter().any(|t| is_under(path, t)) {
        HYPER_CELL
    } else {
        HIGH_CELL
    };
    let cell = crate::construction::spawn_detached(world, cell_path);
    if let Some(cell) = cell {
        crate::storage::put_inside(world, cell, suit);
    }
    if let Some(mut s) = world.get_mut::<SpaceSuit>(suit) {
        s.stocked = true;
        s.cell = cell;
    }
}

/// `on_outfit_equip`: the regulator goes on (silently) when the suit has its cell.
pub fn outfit_equip(world: &mut World, suit: Entity) {
    world.flush();
    stock(world, suit);
    if world
        .get::<SpaceSuit>(suit)
        .is_some_and(|s| !s.thermal_on && s.cell.is_some())
    {
        toggle(world, None, suit, false);
    }
}

/// The cell still inside.
pub fn cell_of(world: &World, suit: Entity) -> Option<Entity> {
    let cell = world.get::<SpaceSuit>(suit)?.cell?;
    world
        .get::<StoredIn>(cell)
        .is_some_and(|s| s.0 == suit)
        .then_some(cell)
}

fn charge(world: &World, suit: Entity) -> Option<ItemCell> {
    cell_of(world, suit).and_then(|c| world.get::<ItemCell>(c).copied())
}

/// Its regulator is on (the cold protection `crate::breath` reads).
pub fn regulating(world: &World, suit: Entity) -> bool {
    world.get::<SpaceSuit>(suit).is_some_and(|s| s.thermal_on)
}

/// `toggle_spacesuit(toggler, manual_toggle)`: `toggler` gets the messages.
pub fn toggle(world: &mut World, toggler: Option<Entity>, suit: Entity, manual: bool) {
    let Some(on) = world.get::<SpaceSuit>(suit).map(|s| s.thermal_on) else {
        return;
    };
    let name = name_of(world, suit);
    let charged = charge(world, suit).is_some_and(|c| c.0.charge >= THERMAL_REGULATOR_COST);
    if !on && !charged {
        if let Some(mob) = toggler {
            tell_mob(
                world,
                mob,
                Span::Warning,
                format!("У терморегулятора {name} нет заряда."),
            );
        }
        return;
    }
    if let Some(mut s) = world.get_mut::<SpaceSuit>(suit) {
        s.thermal_on = !on;
    }
    let Some(mob) = toggler else {
        return;
    };
    let (word, own) = if on {
        ("выключаете", "выключается")
    } else {
        ("включаете", "включается")
    };
    if manual {
        tell_mob(
            world,
            mob,
            Span::Notice,
            format!("Вы {word} терморегулятор {name}."),
        );
    } else {
        tell_mob(
            world,
            mob,
            Span::Danger,
            format!("Вы чувствуете, как терморегулятор {name} сам {own}!"),
        );
    }
}

/// `process` of the suit `mob` wears: the cell pays for this tick; the body's target
/// temperature when the regulator works (`crate::breath` moves the body).
pub fn process(world: &mut World, mob: Entity, suit: Entity) -> Option<f64> {
    let state = world.get::<SpaceSuit>(suit)?.clone();
    if !state.thermal_on {
        return None;
    }
    let Some(cell) = cell_of(world, suit) else {
        toggle(world, Some(mob), suit, false);
        return None;
    };
    let paid = world
        .get_mut::<ItemCell>(cell)
        .is_some_and(|mut c| c.0.take(THERMAL_REGULATOR_COST, false) > 0.0);
    if !paid {
        toggle(world, Some(mob), suit, false);
        let cell = name_of(world, cell);
        tell_mob(
            world,
            mob,
            Span::Warning,
            format!("Терморегулятор отключается: в {cell} закончился заряд."),
        );
        return None;
    }
    Some(state.temperature_setting)
}

/// `update_hud_icon`'s state (`SPACESUIT_*`): what the battery HUD would show.
pub fn hud_state(world: &World, suit: Entity) -> &'static str {
    let Some(cell) = charge(world, suit) else {
        return "missing";
    };
    if cell.0.charge < THERMAL_REGULATOR_COST {
        return "empty";
    }
    match cell.0.percent() {
        p if p <= 20.0 => "very_low",
        p if p <= 40.0 => "low",
        p if p <= 60.0 => "mid",
        _ => "high",
    }
}

/// The button the worn suit gives (`actions_types`).
pub fn buttons(world: &World, slot: InventorySlot, item: Entity) -> Vec<&'static str> {
    if slot == InventorySlot::Suit && world.get::<SpaceSuit>(item).is_some() {
        vec![TOGGLE_BUTTON]
    } else {
        Vec::new()
    }
}

/// `ui_action_click`.
pub fn trigger(world: &mut World, mob: Entity, item: Entity, name: &str) -> bool {
    if name != TOGGLE_BUTTON || world.get::<SpaceSuit>(item).is_none() {
        return false;
    }
    toggle(world, Some(mob), item, true);
    true
}

/// `toggle_spacesuit_cell`.
fn toggle_cover(world: &mut World, client: Entity, suit: Entity) {
    let Some(open) = world.get_mut::<SpaceSuit>(suit).map(|mut s| {
        s.cover_open = !s.cover_open;
        s.cover_open
    }) else {
        return;
    };
    let name = name_of(world, suit);
    let word = if open {
        "открываете"
    } else {
        "закрываете"
    };
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы {word} крышку батарейного отсека {name}."),
    );
}

/// `click_alt`: the cell cover.
pub fn click_alt(world: &mut World, client: Entity, _mob: Entity, item: Entity) -> bool {
    if world.get::<SpaceSuit>(item).is_none() {
        return false;
    }
    toggle_cover(world, client, item);
    true
}

/// `remove_cell`: with the cover open, the cell into `mob`'s hands (else onto the floor).
fn remove_cell(world: &mut World, client: Entity, mob: Entity, suit: Entity) -> bool {
    let open = world.get::<SpaceSuit>(suit).is_some_and(|s| s.cover_open);
    let Some(cell) = cell_of(world, suit).filter(|_| open) else {
        return false;
    };
    if let Some(mut s) = world.get_mut::<SpaceSuit>(suit) {
        s.cell = None;
        // `Exited`: the regulator stops with its cell.
        s.thermal_on = false;
    }
    if let Some(pos) = crate::explosions::turf_of(world, suit) {
        crate::storage::take_out(world, cell, pos);
    }
    if let Some(inventory) = world.get::<Inventory>(mob).cloned()
        && let Some(hand) = [inventory.active, 1 - inventory.active]
            .into_iter()
            .find(|&h| inventory.hands[h].is_none())
    {
        crate::inventory::pick_up(world, mob, cell, hand);
    }
    let (who, cell_name, suit_name) = (
        name_of(world, mob),
        name_of(world, cell),
        name_of(world, suit),
    );
    if let Some(pos) = crate::explosions::turf_of(world, mob) {
        crate::security::show(
            world,
            pos,
            crate::health::DEFAULT_MESSAGE_RANGE,
            ss13_shared::chat::ChatChannel::Info,
            (
                Span::Notice,
                format!("{who} вынимает {cell_name} из {suit_name}!"),
            ),
            &[(mob, Span::Notice, format!("Вы вынимаете {cell_name}."))],
        );
    } else {
        tell(
            world,
            client,
            Span::Notice,
            format!("Вы вынимаете {cell_name}."),
        );
    }
    true
}

/// `attack_self`: the cell out.
pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if world.get::<SpaceSuit>(item).is_none() {
        return false;
    }
    remove_cell(world, client, mob, item);
    true
}

/// `item_ctrl_click`: the cell out when the cover is open.
pub fn ctrl_click(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    world.get::<SpaceSuit>(item).is_some() && remove_cell(world, client, mob, item)
}

/// `item_interaction` (a cell through the open cover), `crowbar_act`, `screwdriver_act`.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    let Some(state) = world.get::<SpaceSuit>(target).cloned() else {
        return false;
    };
    let is_cell = world
        .get::<DmItem>(held)
        .is_some_and(|i| is_under(&i.path, CELL))
        && world.get::<ItemCell>(held).is_some();
    if state.cover_open && is_cell {
        let name = name_of(world, target);
        if cell_of(world, target).is_some() {
            tell(
                world,
                client,
                Span::Warning,
                format!("В {name} уже установлена батарея."),
            );
            return true;
        }
        // `transferItemToLoc`: out of the hand.
        if let Some(mut inventory) = world.get_mut::<Inventory>(mob)
            && let Some(hand) = inventory.hands.iter_mut().find(|h| **h == Some(held))
        {
            *hand = None;
        }
        crate::cooking::from_hand(world, held, target);
        if let Some(mut s) = world.get_mut::<SpaceSuit>(target) {
            s.cell = Some(held);
        }
        let cell = name_of(world, held);
        tell(
            world,
            client,
            Span::Notice,
            format!("Вы успешно устанавливаете {cell} в {name}."),
        );
        return true;
    }
    match tool_of(world, held).map(|(t, _)| t) {
        Some(ToolKind::Crowbar) => {
            toggle_cover(world, client, target);
            true
        }
        Some(ToolKind::Screwdriver) => {
            let (low, high) = if state.emagged {
                (-20.0, 120.0)
            } else {
                (20.0, 45.0)
            };
            let ask = Ask::new(
                client,
                mob,
                "Терморегулятор",
                format!(
                    "Какую температуру установить на терморегуляторе? ({low}-{high} градусов Цельсия)"
                ),
                PromptKind::Number {
                    default: ((state.temperature_setting - T0C) * 10.0).round() / 10.0,
                    min: low,
                    max: high,
                    round: false,
                },
            );
            let prompt = ask_world(world, ask);
            world.entity_mut(prompt).insert(TemperatureAsk {
                suit: target,
                low,
                high,
            });
            true
        }
        _ => false,
    }
}

/// The screwdriver prompt's answer: `if(deg_c && deg_c >= range_low && deg_c <= range_high)`.
fn temperature_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let Some(messages) = world.get_resource::<Messages<PromptAnswered>>() else {
        return;
    };
    let pending: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(messages)
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, mob, answer) in pending {
        let Some(ask) = world.get::<TemperatureAsk>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Number(deg_c)) = answer else {
            continue;
        };
        if deg_c == 0.0 || deg_c < ask.low || deg_c > ask.high {
            continue;
        }
        // Checked at the moment of effect: the suit is still within reach.
        let near = crate::explosions::turf_of(world, mob)
            .zip(crate::explosions::turf_of(world, ask.suit))
            .and_then(|(a, b)| a.chebyshev(b))
            .is_some_and(|d| d <= 1);
        if !near {
            continue;
        }
        if let Some(mut s) = world.get_mut::<SpaceSuit>(ask.suit) {
            s.temperature_setting = ((T0C + deg_c) * 10.0).round() / 10.0;
        }
        tell(
            world,
            client,
            Span::Notice,
            format!("Показания на дисплее меняются на {deg_c} °C."),
        );
    }
}

/// `emag_act`: the temperature limits go.
pub fn emag(world: &mut World, mob: Entity, suit: Entity) -> bool {
    let Some(mut s) = world.get_mut::<SpaceSuit>(suit) else {
        return false;
    };
    if s.emagged {
        return false;
    }
    s.emagged = true;
    crate::balloon::balloon_alert(world, mob, suit, "ограничения терморегулятора сняты");
    if let Some(pos) = crate::explosions::turf_of(world, suit) {
        let sound = crate::sound::PlaySound::new(pos, "sparks", 50.0, true);
        crate::sound::playsound(world, sound);
    }
    true
}

/// `emp_act`: the cell, unless the contents are protected.
fn emp_cells(world: &mut World, mut cursor: Local<MessageCursor<EmpAct>>) {
    for ev in crate::emp::emp_acts(world, &mut cursor) {
        if !ev.hits_contents() {
            continue;
        }
        if let Some(cell) = cell_of(world, ev.target) {
            crate::emp::power::cell_emp_act(world, cell, ev.severity);
        }
    }
}

/// `examine` within reach: the regulator, the setting, the charge and the cover.
pub fn examine_lines(world: &World, item: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(s) = world.get::<SpaceSuit>(item) else {
        return;
    };
    let celsius = ((s.temperature_setting - T0C) * 10.0).round() / 10.0;
    let fahrenheit = ((s.temperature_setting * 1.8 - 459.67) * 10.0).round() / 10.0;
    let on = if s.thermal_on {
        "включён"
    } else {
        "выключен"
    };
    lines.push((
        Span::Notice,
        format!("Терморегулятор {on}, температура установлена на {celsius} °C ({fahrenheit} °F)."),
    ));
    let charge = match charge(world, item) {
        Some(c) => format!("{}%", (c.0.percent() * 10.0).round() / 10.0),
        None => "!ошибка!".to_owned(),
    };
    lines.push((
        Span::Notice,
        format!("Индикатор заряда показывает {charge}."),
    ));
    if s.cover_open {
        lines.push((
            Span::Notice,
            "Крышка батарейного отсека открыта, видны батарея и ручки настройки.".to_owned(),
        ));
        let cell = match cell_of(world, item) {
            Some(cell) => format!(
                "{} надёжно закреплена.",
                ss13_shared::capitalize(&name_of(world, cell))
            ),
            None => "Гнездо для батареи пусто.".to_owned(),
        };
        lines.push((Span::Notice, cell));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::power::Cell;

    fn suit_with_cell(world: &mut World, charge: f64) -> (Entity, Entity) {
        let suit = world.spawn(()).id();
        let cell = world
            .spawn((
                ItemCell(Cell {
                    charge,
                    maxcharge: 100_000.0,
                    chargerate: 7_500.0,
                }),
                StoredIn(suit),
            ))
            .id();
        world.entity_mut(suit).insert(SpaceSuit {
            cell: Some(cell),
            stocked: true,
            ..default()
        });
        (suit, cell)
    }

    #[test]
    fn the_regulator_pays_each_tick_and_stops_when_empty() {
        let mut world = World::new();
        let mob = world.spawn(()).id();
        let (suit, cell) = suit_with_cell(&mut world, THERMAL_REGULATOR_COST * 1.5);
        // Off: nothing happens.
        assert_eq!(process(&mut world, mob, suit), None);
        toggle(&mut world, None, suit, true);
        assert!(regulating(&world, suit));
        assert_eq!(process(&mut world, mob, suit), Some(BODYTEMP_NORMAL));
        let left = world.get::<ItemCell>(cell).unwrap().0.charge;
        assert!((left - THERMAL_REGULATOR_COST * 0.5).abs() < 1e-6);
        // Not enough for another tick: it switches itself off.
        assert_eq!(process(&mut world, mob, suit), None);
        assert!(!regulating(&world, suit));
        // And cannot be turned on again.
        toggle(&mut world, None, suit, true);
        assert!(!regulating(&world, suit));
        assert_eq!(hud_state(&world, suit), "empty");
    }

    #[test]
    fn hud_states_follow_the_charge() {
        let mut world = World::new();
        let (suit, cell) = suit_with_cell(&mut world, 100_000.0);
        assert_eq!(hud_state(&world, suit), "high");
        world.get_mut::<ItemCell>(cell).unwrap().0.charge = 50_000.0;
        assert_eq!(hud_state(&world, suit), "mid");
        world.get_mut::<ItemCell>(cell).unwrap().0.charge = 15_000.0;
        assert_eq!(hud_state(&world, suit), "very_low");
        world.entity_mut(cell).remove::<StoredIn>();
        assert_eq!(hud_state(&world, suit), "missing");
    }

    #[test]
    fn no_cell_turns_the_regulator_off() {
        let mut world = World::new();
        let mob = world.spawn(()).id();
        let (suit, cell) = suit_with_cell(&mut world, 100_000.0);
        toggle(&mut world, None, suit, true);
        world.entity_mut(cell).remove::<StoredIn>();
        assert_eq!(process(&mut world, mob, suit), None);
        assert!(!regulating(&world, suit));
    }
}
