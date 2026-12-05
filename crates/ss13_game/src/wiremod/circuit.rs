//! The circuit simulation, free of the world: tg `integrated_circuit.dm`, `component.dm`,
//! `port.dm`, `datatypes/` and the ported components.
//!
//! - A [`Circuit`] holds its components ([`Node`]s) with typed input and output ports. An input
//!   wired to an output gets every value the output is set to; the delivery is queued for the
//!   next 0.1 s step ([`Circuit::tick`], tg `SScircuit_component`), so a feedback loop runs one
//!   hop per step. A delivery triggers the component (unless the port has no trigger); a
//!   component with a `Trigger` input (`CIRCUIT_FLAG_INPUT_SIGNAL`) only runs when that port
//!   gets a signal, and one with a `Triggered` output (`CIRCUIT_FLAG_OUTPUT_SIGNAL`) sends it
//!   after running. Every run while the circuit is on costs `energy_usage_per_input` (10 J)
//!   from its cell; without the charge nothing runs.
//! - Signals are numbers (`COMPONENT_SIGNAL`, the time in seconds). Values convert on the way
//!   in: strings never show entity names, booleans are 0/1, an option port keeps only its
//!   options, a list port only lists.
//! - Components: arithmetic, comparison, logic, not, random, length; concatenate, to string,
//!   to number, text case, string contains; list literal, index list; clock (0.9 s), delay;
//!   speech, radio (the signaler band), voice activator; trigonometry, arctan2, toggle, string
//!   replace; binary and decimal conversion, router, multiplexer, typecast, typecheck,
//!   timepiece; concatenate list, split, element find, format list, for each; the shells' own
//!   (compact remote, controller, bot, airlock) and the USB components of machines
//!   ([`super::devices`]: teleporter console, launchpad and its console, quantum pad).
//! - Variables (`circuit_variables`): named, typed values of the circuit, added from the
//!   window; getters (listening: a set value runs them), setters, list add/remove/clear.
//!
//! What touches the world goes out as [`Effect`]s; [`super::server`] applies them.
// shortcut: no modules, tables, assoc lists or instant execution (so no filter and no
// `Airlock Access Event`); no admin circuits; a radio's `private` mode is `public` (no owner
// IDs); list literals do not count nested lists (`max_list_count`). DM lists are shared by
// reference: a list variable changed in place (list add/remove) reaches its getters and the
// inputs wired to them, not values passed further on.

use bevy::prelude::Entity;

use super::{BASIC_TYPES, ComponentData, InputPortData, OutputPortData, Ty, VariableData};
use crate::combat::CombatRng;

/// `energy_usage_per_input`: `0.001 * STANDARD_CELL_CHARGE`, joules.
pub const ENERGY_PER_INPUT: f64 = 10.0;
/// `SScircuit_component` `wait`.
pub const STEP: f64 = 0.1;
/// `COMP_CLOCK_DELAY`.
pub const CLOCK_DELAY: f64 = 0.9;
/// `COMP_DELAY_MIN_VALUE`.
pub const DELAY_MIN: f64 = 0.1;
/// The speech component's `speech_cooldown` and the radio's `signal_cooldown_time`.
pub const SPEECH_COOLDOWN: f64 = 1.0;
pub const SIGNAL_COOLDOWN: f64 = 1.0;
/// `PORT_MAX_STRING_LENGTH`, `PORT_MAX_STRING_DISPLAY`, `COMPONENT_MAX_POS`.
pub const MAX_STRING: usize = 5000;
pub const MAX_DISPLAY: usize = 100;
pub const MAX_POS: f64 = 10000.0;
/// `COMPONENT_MIN_RANDOM_POS`, `COMPONENT_MAX_RANDOM_POS`.
const RANDOM_POS: (u32, u32) = (200, 400);
/// The integrated circuit's `label_max_length`.
pub const LABEL_MAX: usize = 24;
/// `FREQ_SIGNALER`, `DEFAULT_SIGNALER_CODE`.
const FREQ_SIGNALER: f64 = 1457.0;
const DEFAULT_CODE: f64 = 30.0;
/// Deliveries per step.
// shortcut: a fixed cap instead of `MC_TICK_CHECK`; the rest waits for the next step.
const MAX_DELIVERIES: usize = 2000;
/// Queued deliveries a circuit may hold: a fan-out feedback loop otherwise grows the queue by
/// every run's outputs for as long as its cell lasts. Past it, new deliveries are dropped.
// shortcut: a fixed cap instead of tg's `MC_TICK_CHECK`-paced queue, which has no such limit
// (DM has no comparable memory cost to a queued callback); raise it if real circuits hit it.
pub const MAX_PENDING: usize = 20_000;

const IN_SIGNAL: u8 = 1;
const OUT_SIGNAL: u8 = 2;

pub const ARITHMETIC: [&str; 8] = [
    "Add", "Subtract", "Multiply", "Divide", "Modulo", "Minimum", "Maximum", "Power",
];
pub const COMPARISON: [&str; 6] = ["=", "!=", ">", "<", ">=", "<="];
pub const LOGIC: [&str; 3] = ["AND", "OR", "XOR"];
pub const TEXT_CASE: [&str; 2] = ["To Lower", "To Upper"];
pub const RADIO_PUBLICITY: [&str; 2] = ["public", "private"];
pub const TIMEPIECE_FORMAT: [&str; 2] = ["24-Hour", "12-Hour"];
pub const TIMEPIECE_UNIT: [&str; 3] = ["Hours", "Minutes", "Seconds"];
/// `PORT_TYPE_STRING`, `PORT_TYPE_NUMBER`, `PORT_COMPOSITE_TYPE_LIST`, `PORT_TYPE_ATOM`.
pub const TYPECAST: [&str; 4] = ["string", "number", "list", "entity"];
/// [`TYPECAST`] and `COMP_TYPECHECK_MOB`, `COMP_TYPECHECK_HUMAN`.
pub const TYPECHECK: [&str; 6] = ["string", "number", "list", "entity", "organism", "humanoid"];
/// `MAX_BITFIELD_SIZE`: the conversion components' most bits.
const MAX_BITS: usize = 24;
/// The router's `input_port_amount` and `output_port_amount`.
const ROUTER_PORTS: usize = 4;
/// The list add component's `max_list_size`.
pub const LIST_MAX: usize = 500;
/// `PORT_MAX_NAME_LENGTH`: a variable name is at most one less.
const NAME_MAX: usize = 50;
/// The integrated circuit's `max_setters_and_getters`.
pub const MAX_SETTERS_GETTERS: usize = 30;

/// A port value (a DM value of the port's type).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value {
    #[default]
    Null,
    Num(f64),
    Str(String),
    Entity(Entity),
    List(Vec<Value>),
}

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Num(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Entity(_) | Value::List(_) => true,
        }
    }

    pub fn num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// DM `"[value]"` (an entity shows as `entity`: names go through [`Ctx::name_of`]).
    pub fn text(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Num(n) => crate::chem::dm_num(*n as f32),
            Value::Str(s) => s.clone(),
            Value::Entity(_) => "entity".into(),
            Value::List(_) => "/list".into(),
        }
    }
}

pub(super) fn boolean(b: bool) -> Value {
    Value::Num(if b { 1.0 } else { 0.0 })
}

/// `COMPONENT_SIGNAL` (`world.time / (1 SECONDS)`); never 0, which would not trigger.
pub fn signal(now: f64) -> Value {
    Value::Num(now.max(STEP))
}

fn truncate(s: String, max: usize) -> String {
    if s.chars().count() < max {
        s
    } else {
        s.chars().take(max - 1).collect()
    }
}

/// `convert_value` of the port's datatype.
pub fn convert(ty: &Ty, v: Value, options: &[String]) -> Value {
    match ty {
        Ty::String => match v {
            Value::Null => Value::Null,
            Value::Entity(_) => Value::Str("entity".into()),
            other => Value::Str(truncate(other.text(), MAX_STRING)),
        },
        Ty::Boolean => boolean(v.truthy()),
        Ty::Option => match v {
            Value::Str(s) if options.contains(&s) => Value::Str(s),
            _ => options
                .first()
                .map_or(Value::Null, |o| Value::Str(o.clone())),
        },
        Ty::Entity | Ty::User => match v {
            Value::Entity(e) => Value::Entity(e),
            _ => Value::Null,
        },
        // `convert_value_extensive`: `for(data in value)` of a non-list is an empty list.
        Ty::List(inner) => match v {
            Value::List(items) => {
                Value::List(items.into_iter().map(|i| convert(inner, i, &[])).collect())
            }
            _ => Value::List(Vec::new()),
        },
        Ty::Any | Ty::Number | Ty::Signal => v,
    }
}

/// DM `text2num`: the number the text starts with.
pub fn text2num(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let end = t
        .char_indices()
        .find(|&(_, c)| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')))
        .map_or(t.len(), |(i, _)| i);
    (1..=end)
        .rev()
        .find_map(|n| t[..n].parse::<f64>().ok().filter(|v| v.is_finite()))
}

/// What a port's update calls on its component (`trigger`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// `trigger = null`: the value is only stored.
    None,
    /// `input_received`.
    Input,
    /// The delay component's `trigger_delay`.
    Delay,
    /// The delay component's `interrupt_timer`.
    Interrupt,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InPort {
    pub name: String,
    pub ty: Ty,
    pub value: Value,
    pub trigger: Trigger,
    /// An option port's `possible_options`.
    pub options: Vec<String>,
    /// The outputs wired into it: (component id, output index).
    pub links: Vec<(u32, usize)>,
    /// Added by the component's `+`/`-` buttons (`circuit_component_add_port`).
    pub extra: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OutPort {
    pub name: String,
    pub ty: Ty,
    pub value: Value,
}

fn inp(name: &str, ty: Ty, trigger: Trigger) -> InPort {
    InPort {
        name: name.into(),
        value: convert(&ty, Value::Null, &[]),
        ty,
        trigger,
        options: Vec::new(),
        links: Vec::new(),
        extra: false,
    }
}

fn opt(name: &str, options: &[&str]) -> InPort {
    let options: Vec<String> = options.iter().map(|&o| o.to_owned()).collect();
    InPort {
        name: name.into(),
        ty: Ty::Option,
        value: options
            .first()
            .map_or(Value::Null, |o| Value::Str(o.clone())),
        trigger: Trigger::Input,
        options,
        links: Vec::new(),
        extra: false,
    }
}

fn extra(prefix: &str, n: usize, ty: Ty) -> InPort {
    InPort {
        extra: true,
        ..inp(&format!("{prefix} {n}"), ty, Trigger::Input)
    }
}

fn out(name: &str, ty: Ty) -> OutPort {
    OutPort {
        name: name.into(),
        ty,
        value: Value::Null,
    }
}

fn sig(name: &str) -> InPort {
    inp(name, Ty::Signal, Trigger::Input)
}

/// The ported component types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Arithmetic,
    Comparison,
    Logic,
    Contains,
    Not,
    Random,
    Length,
    Concat,
    ToString,
    ToNumber,
    TextCase,
    ListLiteral,
    Index,
    Clock,
    Delay,
    Speech,
    Radio,
    Hear,
    CompactRemote,
    Controller,
    Bot,
    WireBundle,
    /// `/obj/item/circuit_component/modpc`: a modular computer shell's own component.
    Modpc,
    Trigonometry,
    Arctan2,
    Toggle,
    Replace,
    /// The airlock shell's own component.
    Airlock,
    // USB components of machines, added when a cable connects ([`super::devices`]).
    TeleporterConsole,
    QuantumPad,
    Launchpad,
    LaunchpadConsole,
    // `wiremod/components/id/`.
    IdGetter,
    IdAccessReader,
    IdInfoReader,
    AccessChecker,
    // `wiremod/components/ntnet/` and `wirenet/`.
    NtnetSend,
    NtnetSendLiteral,
    NtnetReceive,
    WirenetSend,
    WirenetSendLiteral,
    WirenetReceive,
    BinaryConversion,
    DecimalConversion,
    Router,
    Multiplexer,
    Typecast,
    Typecheck,
    Timepiece,
    ConcatList,
    Split,
    ListFind,
    Format,
    Foreach,
    // `wiremod/components/variables/` and the list variable components.
    Getter,
    Setter,
    TriggerSetter,
    ListAdd,
    ListRemove,
    ListClear,
}

pub struct KindDef {
    pub kind: Kind,
    pub path: &'static str,
    /// `display_name`.
    pub name: &'static str,
    pub category: &'static str,
    pub desc: &'static str,
}

const fn def(
    kind: Kind,
    path: &'static str,
    name: &'static str,
    category: &'static str,
    desc: &'static str,
) -> KindDef {
    KindDef {
        kind,
        path,
        name,
        category,
        desc,
    }
}

pub static KINDS: [KindDef; 60] = [
    def(
        Kind::Arithmetic,
        "/obj/item/circuit_component/arithmetic",
        "Arithmetic",
        "Math",
        "General arithmetic component with arithmetic capabilities.",
    ),
    def(
        Kind::Comparison,
        "/obj/item/circuit_component/compare/comparison",
        "Comparison",
        "Math",
        "A component that compares two objects.",
    ),
    def(
        Kind::Logic,
        "/obj/item/circuit_component/compare/logic",
        "Logic",
        "Math",
        "A component with 'and' and 'or' capabilities.",
    ),
    def(
        Kind::Contains,
        "/obj/item/circuit_component/compare/contains",
        "String Contains",
        "String",
        "Checks if a string contains a word/letter",
    ),
    def(
        Kind::Not,
        "/obj/item/circuit_component/not",
        "Not",
        "Math",
        "A component that inverts its input.",
    ),
    def(
        Kind::Random,
        "/obj/item/circuit_component/random",
        "Random",
        "Math",
        "A component that returns random values.",
    ),
    def(
        Kind::Length,
        "/obj/item/circuit_component/length",
        "Length",
        "Math",
        "A component that returns the length of its input.",
    ),
    def(
        Kind::Concat,
        "/obj/item/circuit_component/concat",
        "Concatenate",
        "String",
        "A component that combines strings.",
    ),
    def(
        Kind::ToString,
        "/obj/item/circuit_component/tostring",
        "To String",
        "String",
        "A component that converts its input to text.",
    ),
    def(
        Kind::ToNumber,
        "/obj/item/circuit_component/tonumber",
        "To Number",
        "String",
        "A component that converts its input (a string) to a number.",
    ),
    def(
        Kind::TextCase,
        "/obj/item/circuit_component/textcase",
        "Text Case",
        "String",
        "A component that makes its input uppercase or lowercase.",
    ),
    def(
        Kind::ListLiteral,
        "/obj/item/circuit_component/list_literal",
        "List Literal",
        "List",
        "A component that creates a list from whatever input you give it.",
    ),
    def(
        Kind::Index,
        "/obj/item/circuit_component/index",
        "Index List",
        "List",
        "A component that returns the value of a list at a given index.",
    ),
    def(
        Kind::Clock,
        "/obj/item/circuit_component/clock",
        "Clock",
        "Utility",
        "A component that repeatedly fires.",
    ),
    def(
        Kind::Delay,
        "/obj/item/circuit_component/delay",
        "Delay",
        "Utility",
        "A component that delays a signal by a specified duration. Timer gets reset when triggered again.",
    ),
    def(
        Kind::Speech,
        "/obj/item/circuit_component/speech",
        "Speech",
        "Action",
        "A component that sends a message. Requires a shell.",
    ),
    def(
        Kind::Radio,
        "/obj/item/circuit_component/radio",
        "Radio",
        "Action",
        "A component that can listen and send frequencies. It has a 1 second cooldown between sending signals.",
    ),
    def(
        Kind::Hear,
        "/obj/item/circuit_component/hear",
        "Voice Activator",
        "Entity",
        "A component that listens for messages. Requires a shell.",
    ),
    def(
        Kind::CompactRemote,
        "/obj/item/circuit_component/compact_remote",
        "Compact Remote",
        "Unassigned",
        "Used to receive inputs from the compact remote shell. Use the shell in hand to trigger the output signal.",
    ),
    def(
        Kind::Controller,
        "/obj/item/circuit_component/controller",
        "Controller",
        "Unassigned",
        "Used to receive inputs from the controller shell. Use the shell in hand to trigger the output signal.",
    ),
    def(
        Kind::Bot,
        "/obj/item/circuit_component/bot",
        "Bot",
        "Unassigned",
        "Triggers when someone interacts with the bot.",
    ),
    def(
        Kind::WireBundle,
        "/obj/item/circuit_component/wire_bundle",
        "Wire Bundle",
        "Utility",
        "A bundle of exposed wires that assemblies can be attached to. Ports will only show up once the circuit is inserted into a shell.",
    ),
    def(
        Kind::Modpc,
        "/obj/item/circuit_component/modpc",
        "Modular Computer",
        "Unassigned",
        "Circuit for basic functions of a modular computer.",
    ),
    def(
        Kind::Trigonometry,
        "/obj/item/circuit_component/trigonometry",
        "Trigonometry",
        "Math",
        "General trigonometry component with main and inverse trigonometry functions.",
    ),
    def(
        Kind::Arctan2,
        "/obj/item/circuit_component/arctan2",
        "Arctangent 2 Component",
        "Math",
        "A two parameter arctan2 component, for calculating any angle you want.",
    ),
    def(
        Kind::Toggle,
        "/obj/item/circuit_component/compare/toggle",
        "Toggle",
        "Math",
        "A component that toggles between on and off when triggered. All input ports (except for set toggle) will trigger the component.",
    ),
    def(
        Kind::Replace,
        "/obj/item/circuit_component/compare/contains/replace",
        "String Replace",
        "String",
        "Replace any instance of a word/letter in a string with another",
    ),
    def(
        Kind::Airlock,
        "/obj/item/circuit_component/airlock",
        "Airlock",
        "Unassigned",
        "The general interface with an airlock. Includes general statuses of the airlock",
    ),
    def(
        Kind::TeleporterConsole,
        "/obj/item/circuit_component/teleporter_control_console",
        "Teleporter Control Console",
        "Unassigned",
        "Used to control a linked teleportation Hub and Station.",
    ),
    def(
        Kind::QuantumPad,
        "/obj/item/circuit_component/quantumpad",
        "Quantum Pad",
        "Unassigned",
        "A bluespace quantum-linked telepad used for teleporting objects to other quantum pads.",
    ),
    def(
        Kind::Launchpad,
        "/obj/item/circuit_component/bluespace_launchpad",
        "Bluespace Launchpad",
        "Unassigned",
        "Teleports anything to and from any location on the station. Doesn't use actual GPS coordinates, but rather offsets from the launchpad itself. Can only go as far as the launchpad can go, which depends on its parts.",
    ),
    def(
        Kind::LaunchpadConsole,
        "/obj/item/circuit_component/bluespace_launchpad/console",
        "Bluespace Launchpad Console",
        "Unassigned",
        "Teleports anything to and from any location on the station. Doesn't use actual GPS coordinates, but rather offsets from the launchpad itself. Can only go as far as the launchpad can go, which depends on its parts.",
    ),
    def(
        Kind::IdGetter,
        "/obj/item/circuit_component/id_getter",
        "Get ID",
        "ID",
        "A component that returns the first available ID card on an organism.",
    ),
    def(
        Kind::IdAccessReader,
        "/obj/item/circuit_component/id_access_reader",
        "Read ID Access",
        "ID",
        "A component that reads the access on an ID.",
    ),
    def(
        Kind::IdInfoReader,
        "/obj/item/circuit_component/id_info_reader",
        "Read ID Info",
        "ID",
        "A component that reads the name, job, and age on an ID.",
    ),
    def(
        Kind::AccessChecker,
        "/obj/item/circuit_component/compare/access",
        "Access Checker",
        "ID",
        "Performs a basic comparison between two lists of strings, with additional functions that help in using it to check access on IDs.",
    ),
    def(
        Kind::NtnetSend,
        "/obj/item/circuit_component/ntnet_send",
        "NTNet Transmitter",
        "NTNet",
        "Sends a data package through NTNet. If Encryption Key is set then transmitted data will be only picked up by receivers with the same Encryption Key.",
    ),
    def(
        Kind::NtnetSendLiteral,
        "/obj/item/circuit_component/list_literal/ntnet_send",
        "NTNet Transmitter List Literal",
        "NTNet",
        "Creates a list literal data package and sends it through NTNet. If Encryption Key is set then transmitted data will be only picked up by receivers with the same Encryption Key.",
    ),
    def(
        Kind::NtnetReceive,
        "/obj/item/circuit_component/ntnet_receive",
        "NTNet Receiver",
        "NTNet",
        "Receives data packages through NTNet. If Encryption Key is set then only signals with the same Encryption Key will be received.",
    ),
    def(
        Kind::WirenetSend,
        "/obj/item/circuit_component/wirenet_send",
        "Wirenet Transmitter",
        "Utility",
        "Sends a data package through the connected cable network. If Encryption Key is set then transmitted data will be only picked up by receivers with the same Encryption Key.",
    ),
    def(
        Kind::WirenetSendLiteral,
        "/obj/item/circuit_component/list_literal/wirenet_send",
        "Wirenet Transmitter List Literal",
        "Utility",
        "Creates a list literal data package and sends it through the connected cable network. If Encryption Key is set then transmitted data will be only picked up by receivers with the same Encryption Key.",
    ),
    def(
        Kind::WirenetReceive,
        "/obj/item/circuit_component/wirenet_receive",
        "Wirenet Receiver",
        "Utility",
        "Receives data packets through the connected cable network. If Encryption Key is set then only signals with the same Encryption Key will be received.",
    ),
    def(
        Kind::BinaryConversion,
        "/obj/item/circuit_component/binary_conversion",
        "Binary Conversion",
        "Math",
        "Splits a decimal number into an array of binary digits, or bits, represented as 1 or 0 and often used in boolean or binary operations like AND, OR and XOR.",
    ),
    def(
        Kind::DecimalConversion,
        "/obj/item/circuit_component/decimal_conversion",
        "Decimal Conversion",
        "Math",
        "Merges an array of binary digits, or bits, represented as 1 or 0 and often used in boolean or binary operations, into a decimal number.",
    ),
    def(
        Kind::Router,
        "/obj/item/circuit_component/router",
        "Router",
        "Utility",
        "Copies the input chosen by \"Input Selector\" to the output chosen by \"Output Selector\".",
    ),
    def(
        Kind::Multiplexer,
        "/obj/item/circuit_component/router/multiplexer",
        "Multiplexer",
        "Utility",
        "Copies the input chosen by \"Input Selector\" to the output.",
    ),
    def(
        Kind::Typecast,
        "/obj/item/circuit_component/typecast",
        "Typecast",
        "Utility",
        "A component that casts a value to a type if it matches or outputs null.",
    ),
    def(
        Kind::Typecheck,
        "/obj/item/circuit_component/compare/typecheck",
        "Typecheck",
        "Utility",
        "A component that checks the type of its input.",
    ),
    def(
        Kind::Timepiece,
        "/obj/item/circuit_component/timepiece",
        "Timepiece",
        "Utility",
        "A component that outputs the current station time. The text output port is used for time formats while the numerical output port is used for units of time.",
    ),
    def(
        Kind::ConcatList,
        "/obj/item/circuit_component/concat_list",
        "Concatenate List",
        "List",
        "A component that joins up a list with a separator into a single string.",
    ),
    def(
        Kind::Split,
        "/obj/item/circuit_component/split",
        "Split",
        "List",
        "Splits a string by the separator, turning it into a list",
    ),
    def(
        Kind::ListFind,
        "/obj/item/circuit_component/listin",
        "Element Find",
        "List",
        "Checks if an element is in a list and returns the index it is as if it is. Index is set to 0 on failure.",
    ),
    def(
        Kind::Format,
        "/obj/item/circuit_component/format",
        "Format List",
        "List",
        "A component that formats lists, replacing %n in the format string with corresponding nth list item.",
    ),
    def(
        Kind::Foreach,
        "/obj/item/circuit_component/foreach",
        "For Each",
        "List",
        "A component that loops through each element in a list.",
    ),
    def(
        Kind::Getter,
        "/obj/item/circuit_component/variable/getter",
        "Variable Getter",
        "Unassigned",
        "A component that gets a variable globally on the circuit.",
    ),
    def(
        Kind::Setter,
        "/obj/item/circuit_component/variable/setter",
        "Variable Setter",
        "Unassigned",
        "A component that sets a variable globally on the circuit.",
    ),
    def(
        Kind::TriggerSetter,
        "/obj/item/circuit_component/variable/setter/trigger",
        "Trigger Variable Setter",
        "Unassigned",
        "A component that sets a variable globally on the circuit. This one requires input signals and also provides an output signal",
    ),
    def(
        Kind::ListAdd,
        "/obj/item/circuit_component/variable/list/listadd",
        "List Add",
        "List",
        "Adds an element to a list variable.",
    ),
    def(
        Kind::ListRemove,
        "/obj/item/circuit_component/variable/list/listremove",
        "List Remove",
        "List",
        "Removes an element from a list variable.",
    ),
    def(
        Kind::ListClear,
        "/obj/item/circuit_component/variable/list/listclear",
        "List Clear",
        "List",
        "Clears a list variable.",
    ),
];

/// `CABLE_LAYER_*_NAME`: the wirenet components' layer buttons (`ui_buttons`), by layer bit.
pub const CABLE_LAYERS: [(u8, &str, &str); 3] = [
    (1, "1", "Red Power Line"),
    (2, "2", "Yellow Power Line"),
    (4, "3", "Blue Power Line"),
];
/// `circuit_component_wirenet_connection` `cable_layer`.
pub const DEFAULT_CABLE_LAYER: u8 = 2;

pub const TRIGONOMETRY: [&str; 6] = [
    "Sine",
    "Cosine",
    "Tangent",
    "Arcsine",
    "Arccosine",
    "Arctangent",
];

impl Kind {
    pub fn def(self) -> &'static KindDef {
        KINDS
            .iter()
            .find(|d| d.kind == self)
            .expect("every kind has a def")
    }

    /// The exact DM type (subtypes such as `index/assoc_string` are other components).
    pub fn from_path(path: &str) -> Option<Kind> {
        KINDS.iter().find(|d| d.path == path).map(|d| d.kind)
    }

    /// `circuit_component_add_port`: (minimum, maximum, prefix).
    fn extra_ports(self) -> Option<(usize, usize, &'static str)> {
        match self {
            Kind::Arithmetic | Kind::Logic | Kind::Concat => Some((2, 10, "Port")),
            Kind::ListLiteral | Kind::NtnetSendLiteral | Kind::WirenetSendLiteral => {
                Some((1, 20, "Index"))
            }
            Kind::DecimalConversion => Some((1, MAX_BITS, "Bit")),
            _ => None,
        }
    }

    /// `circuit_size`: the variable components but the list ones take no space.
    pub fn size(self) -> u32 {
        match self {
            Kind::Getter | Kind::Setter | Kind::TriggerSetter => 0,
            _ => 1,
        }
    }

    /// The variable components: (getter, setter) of `get_variable_list`.
    fn variable_use(self) -> Option<VarUse> {
        match self {
            Kind::Getter => Some(VarUse::Any),
            Kind::Setter | Kind::TriggerSetter => Some(VarUse::Modifiable),
            Kind::ListAdd | Kind::ListRemove | Kind::ListClear => Some(VarUse::List),
            _ => None,
        }
    }
}

/// Which of the circuit's variables a variable component offers: `circuit_variables`,
/// `modifiable_circuit_variables` (not lists) or `list_variables`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum VarUse {
    Any,
    Modifiable,
    List,
}

/// tg `/datum/circuit_variable`.
#[derive(Clone, Debug, PartialEq)]
pub struct Variable {
    pub name: String,
    pub ty: Ty,
    pub value: Value,
}

/// Per-component state outside the ports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeState {
    /// A running clock's next signal.
    pub clock_next: Option<f64>,
    /// A delay's pending output: when, and the value.
    pub delay: Option<(f64, Value)>,
    /// The frequency a radio listens on (`current_freq`, set by its first input).
    pub radio_freq: Option<u16>,
    /// The comparison's ports are numbers (`current_type`).
    pub numeric: bool,
    /// The toggle component's `toggle_state`.
    pub toggle: bool,
    /// A wirenet component's `cable_layer` bit.
    pub cable_layer: u8,
    /// The for each component's `current_actual_index - 1`.
    pub foreach: usize,
}

/// A component in a circuit.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Stable within its circuit; wires refer to it.
    pub id: u32,
    pub kind: Kind,
    pub inputs: Vec<InPort>,
    pub outputs: Vec<OutPort>,
    pub x: i32,
    pub y: i32,
    pub removable: bool,
    /// `circuit_size` (0 for a shell's own components).
    pub size: u32,
    /// Its item while it sits in the circuit; `None` for a shell's own components.
    pub item: Option<Entity>,
    /// The machine a USB component speaks for ([`super::devices`]).
    pub usb: Option<Entity>,
    flags: u8,
    trigger_in: Option<usize>,
    trigger_out: Option<usize>,
    pub state: NodeState,
}

impl Node {
    pub fn new(kind: Kind, id: u32) -> Node {
        use Trigger::{Delay, Input, Interrupt, None as NoTrigger};
        let both = IN_SIGNAL | OUT_SIGNAL;
        let compare_outs = || {
            vec![
                out("True", Ty::Signal),
                out("False", Ty::Signal),
                out("Result", Ty::Boolean),
            ]
        };
        let (mut inputs, outputs, flags) = match kind {
            Kind::Arithmetic => (
                vec![
                    opt("Arithmetic Option", &ARITHMETIC),
                    extra("Port", 1, Ty::Number),
                    extra("Port", 2, Ty::Number),
                ],
                vec![out("Output", Ty::Number)],
                both,
            ),
            Kind::Comparison => (
                vec![
                    opt("Comparison Option", &COMPARISON),
                    inp("A", Ty::Any, Input),
                    inp("B", Ty::Any, Input),
                    sig("Compare"),
                ],
                compare_outs(),
                0,
            ),
            Kind::Logic => (
                vec![
                    opt("Logic Options", &LOGIC),
                    extra("Port", 1, Ty::Any),
                    extra("Port", 2, Ty::Any),
                    sig("Compare"),
                ],
                compare_outs(),
                0,
            ),
            Kind::Contains => (
                vec![
                    inp("Needle", Ty::String, Input),
                    inp("Haystack", Ty::String, Input),
                    sig("Compare"),
                ],
                compare_outs(),
                0,
            ),
            Kind::Not => (
                vec![inp("Input", Ty::Any, Input)],
                vec![out("Result", Ty::Boolean)],
                both,
            ),
            Kind::Random => (
                vec![
                    inp("Minimum", Ty::Number, NoTrigger),
                    inp("Maximum", Ty::Number, NoTrigger),
                ],
                vec![out("Output", Ty::Number)],
                both,
            ),
            Kind::Length => (
                vec![inp("Input", Ty::Any, Input)],
                vec![out("Length", Ty::Number)],
                both,
            ),
            Kind::Concat => (
                vec![extra("Port", 1, Ty::String), extra("Port", 2, Ty::String)],
                vec![out("Output", Ty::String)],
                both,
            ),
            Kind::ToString => (
                vec![inp("Input", Ty::Any, Input)],
                vec![out("Output", Ty::String)],
                both,
            ),
            Kind::ToNumber => (
                vec![inp("Input", Ty::String, Input)],
                vec![out("Output", Ty::Number)],
                both,
            ),
            Kind::TextCase => (
                vec![
                    opt("Textcase Options", &TEXT_CASE),
                    inp("Input", Ty::String, Input),
                ],
                vec![out("Output", Ty::String)],
                both,
            ),
            Kind::ListLiteral => (
                vec![opt("List Type", &BASIC_TYPES), extra("Index", 1, Ty::Any)],
                vec![out("Value", Ty::List(Box::new(Ty::Any)))],
                both,
            ),
            Kind::Index => (
                vec![
                    opt("List Type", &BASIC_TYPES),
                    inp("Index", Ty::Number, Input),
                    inp("List", Ty::List(Box::new(Ty::Any)), Input),
                ],
                vec![out("Value", Ty::Any)],
                both,
            ),
            Kind::Clock => (
                vec![inp("On", Ty::Boolean, Input)],
                vec![out("Signal", Ty::Signal)],
                0,
            ),
            Kind::Delay => (
                vec![
                    inp("Delay", Ty::Number, NoTrigger),
                    inp("Trigger", Ty::Signal, Delay),
                    inp("Interrupt", Ty::Signal, Interrupt),
                ],
                vec![out("Result", Ty::Signal)],
                0,
            ),
            Kind::Speech => (
                vec![
                    inp("Message", Ty::String, NoTrigger),
                    inp("Quiet Mode", Ty::Boolean, Input),
                ],
                Vec::new(),
                both,
            ),
            Kind::Radio => {
                let mut freq = inp("Frequency", Ty::Number, Input);
                freq.value = Value::Num(FREQ_SIGNALER);
                let mut code = inp("Code", Ty::Number, Input);
                code.value = Value::Num(DEFAULT_CODE);
                (
                    vec![
                        opt("Encryption Options", &RADIO_PUBLICITY),
                        freq,
                        code,
                        sig("Send"),
                    ],
                    vec![out("Received", Ty::Signal)],
                    0,
                )
            }
            Kind::Hear => {
                let mut on = inp("On", Ty::Boolean, Input);
                on.value = boolean(true);
                (
                    vec![on],
                    vec![
                        out("Message", Ty::String),
                        out("Language", Ty::String),
                        out("Speaker", Ty::Entity),
                        out("Speaker Name", Ty::String),
                        out("Triggered", Ty::Signal),
                    ],
                    0,
                )
            }
            Kind::CompactRemote => (
                Vec::new(),
                vec![out("User", Ty::Entity), out("Signal", Ty::Signal)],
                0,
            ),
            Kind::Bot => (
                Vec::new(),
                vec![out("User", Ty::User), out("Signal", Ty::Signal)],
                0,
            ),
            // tg adds the light ports only to computers with a light; here every computer has
            // them and a computer without a light ignores them.
            Kind::Modpc => (
                vec![
                    sig("Turn On/Off"),
                    inp("Print Text", Ty::String, NoTrigger),
                    sig("Print"),
                    sig("Toggle Lights"),
                    inp("Red", Ty::Number, NoTrigger),
                    inp("Green", Ty::Number, NoTrigger),
                    inp("Blue", Ty::Number, NoTrigger),
                    sig("Set Color"),
                ],
                vec![out("Turned On", Ty::Signal), out("Shut Down", Ty::Signal)],
                0,
            ),
            Kind::Trigonometry => (
                vec![
                    opt("Trigonometric Function", &TRIGONOMETRY),
                    inp("Input", Ty::Number, Input),
                ],
                vec![out("Output", Ty::Number)],
                both,
            ),
            Kind::Arctan2 => (
                vec![
                    inp("Delta X", Ty::Number, Input),
                    inp("Delta Y", Ty::Number, Input),
                ],
                vec![out("Angle", Ty::Number)],
                both,
            ),
            Kind::Toggle => (
                vec![
                    inp("Set Toggle State", Ty::Boolean, Input),
                    sig("Toggle And Compare"),
                    sig("Compare"),
                ],
                compare_outs(),
                0,
            ),
            Kind::Replace => (
                vec![
                    inp("Needle", Ty::String, Input),
                    inp("Haystack", Ty::String, Input),
                    inp("Replacement", Ty::String, Input),
                    sig("Compare"),
                ],
                vec![
                    out("True", Ty::Signal),
                    out("False", Ty::Signal),
                    out("Result", Ty::String),
                ],
                0,
            ),
            Kind::Airlock => (
                vec![sig("Bolt"), sig("Unbolt"), sig("Open"), sig("Close")],
                vec![
                    out("Is Open", Ty::Boolean),
                    out("Is Bolted", Ty::Boolean),
                    out("Opened", Ty::Signal),
                    out("Closed", Ty::Signal),
                    out("Bolted", Ty::Signal),
                    out("Unbolted", Ty::Signal),
                ],
                0,
            ),
            Kind::TeleporterConsole => (
                vec![
                    inp("New Target", Ty::String, Input),
                    sig("Set Target"),
                    sig("Update Targets"),
                ],
                vec![
                    out("Current Target", Ty::String),
                    out("Possible Targets", Ty::List(Box::new(Ty::Any))),
                    out("Failed", Ty::Signal),
                ],
                OUT_SIGNAL,
            ),
            Kind::QuantumPad => (
                vec![inp("Target Pad", Ty::Entity, Input)],
                vec![out("On Fail", Ty::Signal)],
                IN_SIGNAL,
            ),
            Kind::Launchpad | Kind::LaunchpadConsole => {
                let mut ports = Vec::new();
                if kind == Kind::LaunchpadConsole {
                    let mut id = inp("Launchpad ID", Ty::Number, NoTrigger);
                    id.value = Value::Num(1.0);
                    ports.push(id);
                }
                ports.extend([
                    inp("X offset", Ty::Number, Input),
                    inp("Y offset", Ty::Number, Input),
                    sig("Send"),
                    sig("Retrieve"),
                ]);
                (
                    ports,
                    vec![
                        out("Sent", Ty::Signal),
                        out("Retrieved", Ty::Signal),
                        out("Fail reason", Ty::String),
                        out("Failed", Ty::Signal),
                    ],
                    0,
                )
            }
            Kind::IdGetter => (
                vec![
                    inp("Target", Ty::Entity, Input),
                    inp("Prioritize Hands", Ty::Boolean, Input),
                ],
                vec![out("ID", Ty::Entity)],
                both,
            ),
            Kind::IdAccessReader => (
                vec![inp("Target", Ty::Entity, Input)],
                vec![out("Access", Ty::List(Box::new(Ty::String)))],
                both,
            ),
            Kind::IdInfoReader => (
                vec![inp("Target", Ty::Entity, Input)],
                vec![
                    out("Name", Ty::String),
                    out("Rank", Ty::String),
                    out("Age", Ty::Number),
                ],
                both,
            ),
            Kind::AccessChecker => (
                vec![
                    inp("Access To Check", Ty::List(Box::new(Ty::String)), Input),
                    inp("Required Access", Ty::List(Box::new(Ty::String)), Input),
                    inp("Check Any", Ty::Boolean, Input),
                    sig("Compare"),
                ],
                compare_outs(),
                0,
            ),
            Kind::NtnetSend | Kind::WirenetSend => (
                vec![
                    opt("List Type", &BASIC_TYPES),
                    inp("Data Package", Ty::List(Box::new(Ty::Any)), Input),
                    inp("Encryption Key", Ty::String, Input),
                ],
                Vec::new(),
                IN_SIGNAL,
            ),
            Kind::NtnetSendLiteral | Kind::WirenetSendLiteral => (
                vec![
                    opt("List Type", &BASIC_TYPES),
                    extra("Index", 1, Ty::Any),
                    inp("Encryption Key", Ty::String, Input),
                ],
                vec![out("Value", Ty::List(Box::new(Ty::Any)))],
                both,
            ),
            Kind::NtnetReceive | Kind::WirenetReceive => (
                vec![
                    opt("List Type", &BASIC_TYPES),
                    inp("Encryption Key", Ty::String, Input),
                ],
                vec![out("Data Package", Ty::List(Box::new(Ty::Any)))],
                OUT_SIGNAL,
            ),
            // Its ports come with the shell's wires ([`Circuit::set_bundle_ports`]).
            Kind::WireBundle => (Vec::new(), Vec::new(), 0),
            Kind::BinaryConversion => (
                vec![inp("Number", Ty::Number, Input)],
                vec![out("Bit 1", Ty::Boolean)],
                0,
            ),
            Kind::DecimalConversion => (
                vec![extra("Bit", 1, Ty::Number)],
                vec![out("Number", Ty::Number)],
                0,
            ),
            Kind::Router | Kind::Multiplexer => {
                let mut input_selector = inp("Input Selector", Ty::Number, Input);
                input_selector.value = Value::Num(1.0);
                let mut ports = vec![opt("Router Options", &BASIC_TYPES), input_selector];
                let outs = if kind == Kind::Router {
                    let mut output_selector = inp("Output Selector", Ty::Number, Input);
                    output_selector.value = Value::Num(1.0);
                    ports.push(output_selector);
                    (1..=ROUTER_PORTS)
                        .map(|i| out(&format!("Output {i}"), Ty::Any))
                        .collect()
                } else {
                    vec![out("Output", Ty::Any)]
                };
                ports
                    .extend((1..=ROUTER_PORTS).map(|i| inp(&format!("Input {i}"), Ty::Any, Input)));
                (ports, outs, both)
            }
            Kind::Typecast => (
                vec![
                    opt("Typecast Options", &TYPECAST),
                    inp("Input", Ty::Any, Input),
                ],
                vec![out("Output", Ty::String)],
                both,
            ),
            Kind::Typecheck => (
                vec![
                    opt("Typecheck Options", &TYPECHECK),
                    inp("Value", Ty::Any, Input),
                    sig("Compare"),
                ],
                compare_outs(),
                0,
            ),
            Kind::Timepiece => (
                vec![
                    opt("Time Format", &TIMEPIECE_FORMAT),
                    opt("Unit of Time", &TIMEPIECE_UNIT),
                ],
                vec![
                    out("Time Format", Ty::String),
                    out("Unit of Time", Ty::Number),
                ],
                both,
            ),
            Kind::ConcatList => (
                vec![
                    inp("List", Ty::List(Box::new(Ty::Any)), Input),
                    inp("Seperator", Ty::String, Input),
                ],
                vec![out("Output", Ty::String)],
                both,
            ),
            Kind::Split => (
                vec![
                    inp("Input", Ty::String, Input),
                    inp("Seperator", Ty::String, Input),
                ],
                vec![out("Output", Ty::List(Box::new(Ty::String)))],
                both,
            ),
            Kind::ListFind => (
                vec![
                    opt("List Type", &BASIC_TYPES),
                    inp("List", Ty::List(Box::new(Ty::Any)), Input),
                    inp("To Check", Ty::Any, Input),
                ],
                vec![
                    out("Succeeded", Ty::Signal),
                    out("Failed", Ty::Signal),
                    out("Result", Ty::Number),
                    out("Index", Ty::Number),
                ],
                IN_SIGNAL,
            ),
            Kind::Format => (
                vec![
                    inp("Format", Ty::String, Input),
                    inp("Params", Ty::List(Box::new(Ty::Any)), Input),
                ],
                vec![out("Output", Ty::String)],
                both,
            ),
            Kind::Foreach => (
                vec![
                    opt("List Type", &BASIC_TYPES),
                    inp("List Input", Ty::List(Box::new(Ty::Any)), Input),
                    sig("Next Index"),
                    sig("Reset And Trigger"),
                ],
                vec![
                    out("Element", Ty::Any),
                    out("Index", Ty::Number),
                    out("Next Index", Ty::Signal),
                    out("On Finished", Ty::Signal),
                ],
                0,
            ),
            // The `Variable` options are the circuit's ([`Circuit::refresh_variable_options`]).
            Kind::Getter => (vec![opt("Variable", &[])], vec![out("Value", Ty::Any)], 0),
            Kind::Setter | Kind::TriggerSetter => (
                vec![opt("Variable", &[]), inp("Input", Ty::Any, Input)],
                Vec::new(),
                if kind == Kind::TriggerSetter { both } else { 0 },
            ),
            Kind::ListAdd => {
                let mut duplicates = inp("Allow Duplicate", Ty::Number, Input);
                duplicates.value = Value::Num(0.0);
                (
                    vec![
                        opt("Variable", &[]),
                        inp("To Add", Ty::Any, Input),
                        duplicates,
                    ],
                    vec![out("Failed", Ty::Signal)],
                    both,
                )
            }
            Kind::ListRemove => (
                vec![opt("Variable", &[]), inp("To Remove", Ty::Any, Input)],
                Vec::new(),
                both,
            ),
            Kind::ListClear => (vec![opt("Variable", &[])], Vec::new(), both),
            Kind::Controller => (
                Vec::new(),
                vec![
                    out("User", Ty::User),
                    out("Signal", Ty::Signal),
                    out("Alternate Signal", Ty::Signal),
                    out("Extra Signal", Ty::Signal),
                ],
                0,
            ),
        };
        let mut outputs = outputs;
        let mut trigger_in = None;
        let mut trigger_out = None;
        if flags & IN_SIGNAL != 0 {
            inputs.push(sig("Trigger"));
            trigger_in = Some(inputs.len() - 1);
        }
        if flags & OUT_SIGNAL != 0 {
            outputs.push(out("Triggered", Ty::Signal));
            trigger_out = Some(outputs.len() - 1);
        }
        Node {
            id,
            kind,
            inputs,
            outputs,
            x: 0,
            y: 0,
            removable: true,
            size: 1,
            item: None,
            usb: None,
            flags,
            trigger_in,
            trigger_out,
            state: NodeState {
                cable_layer: DEFAULT_CABLE_LAYER,
                ..NodeState::default()
            },
        }
    }

    /// The encryption key port of a network component (after the variable ports).
    pub fn key_port(&self) -> Option<usize> {
        self.inputs.iter().position(|p| p.name == "Encryption Key")
    }

    /// The `Compare` port of the compare components (their last input).
    fn compare_port(&self) -> usize {
        self.inputs.len() - 1
    }

    fn extras(&self) -> Vec<Value> {
        self.inputs
            .iter()
            .filter(|p| p.extra)
            .map(|p| p.value.clone())
            .collect()
    }

    fn value(&self, port: usize) -> &Value {
        &self.inputs[port].value
    }

    fn option(&self, port: usize) -> String {
        self.inputs[port].value.text()
    }
}

/// What a run changes in the world.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// The shell says it (`say`, whispered range in quiet mode).
    Say { text: String, quiet: bool },
    /// The wire bundle's `Pulse <wire>` input: the assembly on that wire of the shell
    /// activates (`attached?.activate()`); `port` is the wire's index.
    BundleActivate { port: usize },
    /// A radio component posts a signal (`post_signal`).
    Radio {
        node: u32,
        frequency: u16,
        code: i32,
    },
    /// The modular computer component acts on its computer (`crate::modpc::circuit`).
    Computer(ComputerEffect),
    /// A machine's USB component or the airlock component got an input
    /// ([`super::devices::device_input`]).
    Device { node: u32, port: usize },
    /// A transmitter sends a data package: through NTNet (`send_ntnet_data`) or the cable
    /// network under the shell (`powernet/data_transmission`).
    Network {
        node: u32,
        wirenet: bool,
        packet: Packet,
    },
}

/// A sent data package (`list("data", "enc_key", "port")`): the port's datatype stands for the
/// port.
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub data: Value,
    pub key: Value,
    pub ty: Ty,
}

/// What the modular computer component asks of its computer.
#[derive(Clone, Debug, PartialEq)]
pub enum ComputerEffect {
    /// `toggle_power`: shut down if on, else `turn_on`.
    TogglePower,
    /// `print_text` of the `Print Text` value.
    Print(String),
    /// `toggle_flashlight`.
    ToggleLight,
    /// `set_flashlight_color`: each channel clamped to 0-255.
    LightColor([u8; 3]),
}

/// What a run sees of the world.
pub struct Ctx<'a> {
    pub now: f64,
    /// The cell's charge, joules; `None` without a cell. Runs take from it.
    pub charge: Option<f64>,
    pub has_shell: bool,
    pub rng: &'a mut CombatRng,
    /// An entity's name when it is in range of the circuit (`tostring`'s `max_range`).
    pub name_of: &'a dyn Fn(Entity) -> Option<String>,
    /// `get_idcard(prioritize_hands)` of a mob within 1 tile of the circuit.
    pub id_of: &'a dyn Fn(Entity, bool) -> Option<Entity>,
    /// What the ID components read off an ID card within 1 tile of the circuit.
    pub id_card: &'a dyn Fn(Entity) -> Option<IdInfo>,
    /// `find_functional_ntnet_relay()`.
    pub ntnet: bool,
    /// `STATION_TIME_PASSED()`, seconds.
    pub round_time: f64,
    /// `ismob`: `Some(ishuman)` of a mob, `None` of anything else.
    pub mob_kind: &'a dyn Fn(Entity) -> Option<bool>,
    pub effects: Vec<Effect>,
}

/// An ID card as the ID components see it: `GetAccess()`, `registered_name`, `assignment`,
/// `registered_age`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IdInfo {
    pub access: Vec<String>,
    pub name: String,
    pub assignment: String,
    pub age: f64,
}

/// No world (tests): nobody has an ID.
pub fn no_id(_: Entity, _: bool) -> Option<Entity> {
    None
}

pub fn no_card(_: Entity) -> Option<IdInfo> {
    None
}

/// No world (tests): nothing is a mob.
pub fn no_mob(_: Entity) -> Option<bool> {
    None
}

#[derive(Default)]
struct Outcome {
    outs: Vec<(usize, Value)>,
    /// `input_received` returned true: no `Triggered` signal.
    stop: bool,
}

/// tg `/obj/item/integrated_circuit`'s logic.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Circuit {
    pub nodes: Vec<Node>,
    next_id: u32,
    /// Set by the shell.
    pub on: bool,
    pub display_name: String,
    /// Deliveries for the next step: (component id, input index, value).
    pending: Vec<(u32, usize, Value)>,
    /// `current_size`.
    pub size: u32,
    /// `COOLDOWN_SIGNALLER_SEND` on the circuit.
    pub signal_ready: f64,
    /// `COOLDOWN_CIRCUIT_SPEECH` on the shell.
    pub speech_ready: f64,
    /// `circuit_variables`, in the order they were added.
    pub variables: Vec<Variable>,
}

impl Circuit {
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// Something to do on the next steps: deliveries, running clocks, pending delays.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
            || self
                .nodes
                .iter()
                .any(|n| n.state.clock_next.is_some() || n.state.delay.is_some())
    }

    /// `add_component`: at a random spot of the board. A shell's own components are
    /// unremovable and take no space.
    pub fn add(
        &mut self,
        kind: Kind,
        item: Option<Entity>,
        removable: bool,
        rng: &mut CombatRng,
    ) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let mut node = Node::new(kind, id);
        node.item = item;
        node.removable = removable;
        node.size = if removable { kind.size() } else { 0 };
        node.x = rng.range(RANDOM_POS.0, RANDOM_POS.1) as i32;
        node.y = rng.range(RANDOM_POS.0, RANDOM_POS.1) as i32;
        self.size += node.size;
        self.nodes.push(node);
        if kind.variable_use().is_some() {
            self.refresh_variable_options();
        }
        id
    }

    /// `variable_name.possible_options = get_variable_list(parent)` of every variable
    /// component (tg shares the circuit's live list, so it follows added and removed
    /// variables).
    fn refresh_variable_options(&mut self) {
        let vars = &self.variables;
        for n in &mut self.nodes {
            let Some(usage) = n.kind.variable_use() else {
                continue;
            };
            n.inputs[0].options = vars
                .iter()
                .filter(|v| match usage {
                    VarUse::Any => true,
                    VarUse::Modifiable => !matches!(v.ty, Ty::List(_)),
                    VarUse::List => matches!(v.ty, Ty::List(_)),
                })
                .map(|v| v.name.clone())
                .collect();
        }
    }

    /// `ui_act("add_variable")`: false when refused (`return` without `TRUE`).
    // shortcut: no associative list variables (no assoc list datatype), refused.
    pub fn add_variable(
        &mut self,
        name: &str,
        datatype: &str,
        is_list: bool,
        is_assoc: bool,
    ) -> bool {
        let name: String = name.chars().take(NAME_MAX - 1).collect();
        let name = name.trim();
        if name.is_empty() || self.variables.iter().any(|v| v.name == name) {
            return true;
        }
        if !BASIC_TYPES.contains(&datatype) || is_assoc {
            return false;
        }
        let Some(ty) = Ty::parse(datatype) else {
            return false;
        };
        let (ty, value) = if is_list {
            (Ty::List(Box::new(ty)), Value::List(Vec::new()))
        } else {
            (ty, Value::Null)
        };
        self.variables.push(Variable {
            name: name.to_owned(),
            ty,
            value,
        });
        self.refresh_variable_options();
        true
    }

    /// `ui_act("remove_variable")`.
    pub fn remove_variable(&mut self, name: &str) -> bool {
        let before = self.variables.len();
        self.variables.retain(|v| v.name != name);
        if self.variables.len() == before {
            return false;
        }
        self.refresh_variable_options();
        true
    }

    /// `ui_act("add_setter_or_getter")`: a getter or setter of `variable` at (x, y); the
    /// balloon when the circuit has its most.
    pub fn add_setter_or_getter(
        &mut self,
        variable: &str,
        is_setter: bool,
        (x, y): (f64, f64),
        ctx: &mut Ctx,
    ) -> Result<(), &'static str> {
        let count = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, Kind::Getter | Kind::Setter) && n.item.is_none())
            .count();
        if count >= MAX_SETTERS_GETTERS {
            return Err("setter and getter count at maximum capacity");
        }
        let kind = if is_setter {
            Kind::Setter
        } else {
            Kind::Getter
        };
        let id = self.add(kind, None, true, ctx.rng);
        self.set_input(id, 0, Value::Str(variable.to_owned()), ctx);
        if let Some(i) = self.index_of(id) {
            self.set_coordinates(i, x, y);
        }
        Ok(())
    }

    /// `/datum/circuit_variable/set_value`: the new value, and every getter of it runs.
    fn set_variable(&mut self, name: &str, value: Value, ctx: &mut Ctx) {
        let Some(v) = self.variables.iter_mut().find(|v| v.name == name) else {
            return;
        };
        v.value = value;
        for id in self.getters_of(name) {
            self.trigger(id, None, ctx);
        }
    }

    /// The listeners of a variable: getters bound to it (`set_current_variable` runs on their
    /// first trigger, which setting the `Variable` port is).
    fn getters_of(&self, name: &str) -> Vec<u32> {
        self.nodes
            .iter()
            .filter(|n| n.kind == Kind::Getter && matches!(n.value(0), Value::Str(s) if s == name))
            .map(|n| n.id)
            .collect()
    }

    /// A list variable changed in place: what holds the same DM list sees it, here the
    /// getters' outputs and the inputs wired to them, without running anything.
    fn share_list(&mut self, name: &str) {
        let Some(value) = self
            .variables
            .iter()
            .find(|v| v.name == name)
            .map(|v| v.value.clone())
        else {
            return;
        };
        for id in self.getters_of(name) {
            let Some(i) = self.index_of(id) else {
                continue;
            };
            let ty = self.nodes[i].outputs[0].ty.clone();
            self.nodes[i].outputs[0].value = convert(&ty, value.clone(), &[]);
            for n in &mut self.nodes {
                for p in &mut n.inputs {
                    if p.links.contains(&(id, 0)) {
                        p.value = convert(&p.ty, value.clone(), &p.options);
                    }
                }
            }
        }
    }

    /// `attach_circuit_components` of a USB port: the machine's component joins; it goes with
    /// the cable ([`super::devices`]), so it takes no space and cannot be ejected as an item.
    pub fn add_usb(&mut self, kind: Kind, machine: Entity, rng: &mut CombatRng) -> u32 {
        let id = self.add(kind, None, false, rng);
        if let Some(i) = self.index_of(id) {
            self.nodes[i].usb = Some(machine);
        }
        id
    }

    /// `remove_component` + `disconnect`: its wires go.
    pub fn remove(&mut self, id: u32) -> Option<Node> {
        let i = self.index_of(id)?;
        let node = self.nodes.remove(i);
        for n in &mut self.nodes {
            for p in &mut n.inputs {
                p.links.retain(|&(from, _)| from != id);
            }
        }
        self.pending.retain(|&(to, _, _)| to != id);
        self.size -= node.size;
        Some(node)
    }

    /// `set_shell`: the shell's components join, the circuit turns on and every component
    /// runs once.
    pub fn attach_shell(&mut self, parts: &[Kind], ctx: &mut Ctx) {
        for &kind in parts {
            self.add(kind, None, false, ctx.rng);
        }
        self.on = true;
        let ids: Vec<u32> = self.nodes.iter().map(|n| n.id).collect();
        for id in ids {
            self.trigger(id, None, ctx);
        }
    }

    /// `remove_current_shell`: the shell's components leave, the circuit turns off.
    pub fn detach_shell(&mut self) {
        let parts: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| !n.removable && n.item.is_none())
            .map(|n| n.id)
            .collect();
        for id in parts {
            self.remove(id);
        }
        self.on = false;
    }

    fn output_ty(&self, id: u32, port: usize) -> Option<&Ty> {
        let i = self.index_of(id)?;
        self.nodes[i].outputs.get(port).map(|p| &p.ty)
    }

    /// `ui_act("add_connection")` by 0-based positions.
    pub fn connect(
        &mut self,
        input: (usize, usize),
        output: (usize, usize),
        ctx: &mut Ctx,
    ) -> bool {
        let (Some(to), Some(from)) = (self.nodes.get(input.0), self.nodes.get(output.0)) else {
            return false;
        };
        let (Some(in_port), Some(out_port)) = (to.inputs.get(input.1), from.outputs.get(output.1))
        else {
            return false;
        };
        if !in_port.ty.can_receive_from(&out_port.ty) {
            return false;
        }
        let link = (from.id, output.1);
        if in_port.links.contains(&link) {
            return true;
        }
        let (to_id, value, avoid_update) =
            (to.id, out_port.value.clone(), in_port.ty == Ty::Signal);
        self.nodes[input.0].inputs[input.1].links.push(link);
        // `DATATYPE_FLAG_AVOID_VALUE_UPDATE`: wiring a signal does not fire it.
        if !avoid_update {
            self.set_input(to_id, input.1, value, ctx);
        }
        true
    }

    /// `ui_act("remove_connection")`: the port's `disconnect_all` (its value goes too).
    pub fn disconnect(&mut self, component: usize, is_input: bool, port: usize) -> bool {
        let Some(node) = self.nodes.get_mut(component) else {
            return false;
        };
        let id = node.id;
        if is_input {
            let Some(p) = node.inputs.get_mut(port) else {
                return false;
            };
            p.value = Value::Null;
            p.links.clear();
        } else {
            let Some(p) = node.outputs.get_mut(port) else {
                return false;
            };
            p.value = Value::Null;
            for n in &mut self.nodes {
                for p in &mut n.inputs {
                    p.links.retain(|&l| l != (id, port));
                }
            }
        }
        true
    }

    /// `set_output`: every wired input gets it on the next step.
    pub fn set_output(&mut self, id: u32, port: usize, value: Value) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        let Some(p) = self.nodes[i].outputs.get_mut(port) else {
            return;
        };
        let value = convert(&p.ty, value, &[]);
        p.value = value.clone();
        for n in &self.nodes {
            for (j, input) in n.inputs.iter().enumerate() {
                if input.links.contains(&(id, port)) && self.pending.len() < MAX_PENDING {
                    self.pending.push((n.id, j, value.clone()));
                }
            }
        }
    }

    /// `set_input`: stores the value and triggers the component.
    pub fn set_input(&mut self, id: u32, port: usize, value: Value, ctx: &mut Ctx) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        let Some(p) = self.nodes[i].inputs.get_mut(port) else {
            return;
        };
        p.value = convert(&p.ty, value, &p.options);
        if p.trigger != Trigger::None {
            self.trigger(id, Some(port), ctx);
        }
    }

    /// `trigger_component`.
    pub fn trigger(&mut self, id: u32, port: Option<usize>, ctx: &mut Ctx) -> bool {
        self.pre_input(id, port);
        let Some(i) = self.index_of(id) else {
            return false;
        };
        if !self.should_receive(i, port, ctx) {
            return false;
        }
        let outcome = match port.map(|p| self.nodes[i].inputs[p].trigger) {
            Some(Trigger::None) => return false,
            Some(Trigger::Delay) => self.delay_trigger(i, ctx.now),
            Some(Trigger::Interrupt) => {
                self.nodes[i].state.delay = None;
                Outcome::default()
            }
            _ => self.input_received(i, port, ctx),
        };
        for (p, v) in outcome.outs {
            self.set_output(id, p, v);
        }
        if outcome.stop {
            return false;
        }
        if let Some(i) = self.index_of(id)
            && let Some(t) = self.nodes[i].trigger_out
            && self.nodes[i].flags & OUT_SIGNAL != 0
        {
            self.set_output(id, t, signal(ctx.now));
        }
        true
    }

    /// `should_receive_input`: on, powered, and for `Trigger`ed components, by that port.
    fn should_receive(&self, i: usize, port: Option<usize>, ctx: &mut Ctx) -> bool {
        if !self.on {
            return false;
        }
        // "If the server is down, don't use power or attempt to send data".
        if matches!(self.nodes[i].kind, Kind::NtnetSend | Kind::NtnetSendLiteral) && !ctx.ntnet {
            return false;
        }
        match &mut ctx.charge {
            Some(c) if *c >= ENERGY_PER_INPUT => *c -= ENERGY_PER_INPUT,
            _ => return false,
        }
        let n = &self.nodes[i];
        let default_trigger = port.is_none_or(|p| n.inputs[p].trigger == Trigger::Input);
        let by_trigger =
            port.is_some_and(|p| Some(p) == n.trigger_in && n.inputs[p].value.truthy());
        !(default_trigger && n.flags & IN_SIGNAL != 0 && !by_trigger)
    }

    /// `pre_input_received`: port types that follow an option, the radio's frequency.
    fn pre_input(&mut self, id: u32, port: Option<usize>) {
        let Some(i) = self.index_of(id) else {
            return;
        };
        let n = &self.nodes[i];
        let kind = n.kind;
        match kind {
            Kind::Comparison => {
                let numeric = !matches!(n.option(0).as_str(), "=" | "!=");
                if n.state.numeric != numeric {
                    self.nodes[i].state.numeric = numeric;
                    let ty = if numeric { Ty::Number } else { Ty::Any };
                    self.set_input_type(i, 1, ty.clone());
                    self.set_input_type(i, 2, ty);
                }
            }
            Kind::ListLiteral | Kind::NtnetSendLiteral | Kind::WirenetSendLiteral
                if port == Some(0) =>
            {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                let extras: Vec<usize> =
                    (0..n.inputs.len()).filter(|&p| n.inputs[p].extra).collect();
                self.set_output_type(i, 0, Ty::List(Box::new(ty.clone())));
                for p in extras {
                    self.set_input_type(i, p, ty.clone());
                }
            }
            Kind::NtnetSend | Kind::WirenetSend if port == Some(0) => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                self.set_input_type(i, 1, Ty::List(Box::new(ty)));
            }
            Kind::NtnetReceive | Kind::WirenetReceive if port == Some(0) => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                self.set_output_type(i, 0, Ty::List(Box::new(ty)));
            }
            Kind::Index if port == Some(0) => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                self.set_input_type(i, 2, Ty::List(Box::new(ty.clone())));
                self.set_output_type(i, 0, ty);
            }
            Kind::Router | Kind::Multiplexer => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                let first = if kind == Kind::Router { 3 } else { 2 };
                let (ins, outs) = (n.inputs.len(), n.outputs.len());
                for p in first..ins.min(first + ROUTER_PORTS) {
                    self.set_input_type(i, p, ty.clone());
                }
                for p in 0..outs.min(ROUTER_PORTS) {
                    self.set_output_type(i, p, ty.clone());
                }
            }
            // A `list` cast has no datatype of that name: `set_datatype` falls back to any.
            Kind::Typecast => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                self.set_output_type(i, 0, ty);
            }
            Kind::ListFind => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                self.set_input_type(i, 1, Ty::List(Box::new(ty.clone())));
                self.set_input_type(i, 2, ty);
            }
            Kind::Foreach if port == Some(0) => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                self.set_input_type(i, 1, Ty::List(Box::new(ty.clone())));
                self.set_output_type(i, 0, ty);
            }
            Kind::Getter => {
                let var = self.variable(&n.option(0)).cloned();
                if let Some(var) = var {
                    self.set_output_type(i, 0, var.ty);
                    self.set_output(id, 0, var.value);
                }
            }
            Kind::Setter | Kind::TriggerSetter if port == Some(0) => {
                if let Some(ty) = self.variable(&n.option(0)).map(|v| v.ty.clone()) {
                    self.set_input_type(i, 1, ty);
                }
            }
            Kind::ListAdd | Kind::ListRemove => {
                if let Some(Ty::List(inner)) = self.variable(&n.option(0)).map(|v| v.ty.clone()) {
                    self.set_input_type(i, 1, *inner);
                }
            }
            Kind::Radio => {
                let freq = n.value(1).num().unwrap_or(0.0);
                let freq = ss13_chat::radio::sanitize_frequency(freq, true, false);
                self.nodes[i].inputs[1].value = Value::Num(f64::from(freq));
            }
            _ => {}
        }
    }

    /// `parent.circuit_variables[variable_name.value]`.
    fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables.iter().find(|v| v.name == name)
    }

    /// `set_datatype` of an input: its value goes, wires it cannot take break.
    fn set_input_type(&mut self, i: usize, port: usize, ty: Ty) {
        if self.nodes[i].inputs[port].ty == ty {
            return;
        }
        let links = self.nodes[i].inputs[port].links.clone();
        let kept: Vec<(u32, usize)> = links
            .into_iter()
            .filter(|&(n, o)| self.output_ty(n, o).is_some_and(|t| ty.can_receive_from(t)))
            .collect();
        let p = &mut self.nodes[i].inputs[port];
        p.ty = ty;
        p.value = Value::Null;
        p.links = kept;
    }

    /// `set_datatype` of an output: wired inputs that cannot take it disconnect.
    fn set_output_type(&mut self, i: usize, port: usize, ty: Ty) {
        if self.nodes[i].outputs[port].ty == ty {
            return;
        }
        let id = self.nodes[i].id;
        self.nodes[i].outputs[port].ty = ty.clone();
        self.nodes[i].outputs[port].value = Value::Null;
        for n in &mut self.nodes {
            for p in &mut n.inputs {
                if p.links.contains(&(id, port)) && !p.ty.can_receive_from(&ty) {
                    p.links.retain(|&l| l != (id, port));
                }
            }
        }
    }

    fn delay_trigger(&mut self, i: usize, now: f64) -> Outcome {
        let n = &mut self.nodes[i];
        let delay = n.value(0).num().unwrap_or(0.0);
        let value = n.value(1).clone();
        if delay > DELAY_MIN {
            n.state.delay = Some((now + delay, value));
            Outcome::default()
        } else {
            n.state.delay = None;
            Outcome {
                outs: vec![(0, value)],
                stop: false,
            }
        }
    }

    /// `input_received` of each component.
    fn input_received(&mut self, i: usize, port: Option<usize>, ctx: &mut Ctx) -> Outcome {
        let id = self.nodes[i].id;
        let n = &self.nodes[i];
        let mut outs = Vec::new();
        let kind = n.kind;
        match kind {
            Kind::Arithmetic => outs.push((0, arithmetic(&n.option(0), &n.extras()))),
            Kind::Comparison | Kind::Logic | Kind::Contains => {
                let result = match n.kind {
                    Kind::Comparison => compare(&n.option(0), n.value(1), n.value(2)),
                    Kind::Logic => logic(&n.option(0), &n.extras()),
                    _ => contains(n.value(0), n.value(1)),
                };
                let compare_port = n.compare_port();
                if port == Some(compare_port) && n.value(compare_port).truthy() {
                    outs.push((if result { 0 } else { 1 }, signal(ctx.now)));
                }
                outs.push((2, boolean(result)));
            }
            Kind::Not => outs.push((0, boolean(!n.value(0).truthy()))),
            Kind::Random => {
                let low = n.value(0).num().unwrap_or(0.0).round();
                let high = n.value(1).num().unwrap_or(0.0).round();
                let result = if high < low {
                    0.0
                } else {
                    let span = (high - low).min(f64::from(u32::MAX - 1)) as u32;
                    low + f64::from(ctx.rng.range(0, span))
                };
                outs.push((0, Value::Num(result)));
            }
            Kind::Length => {
                let len = match n.value(0) {
                    Value::Str(s) => s.chars().count(),
                    Value::List(l) => l.len(),
                    _ => 0,
                };
                outs.push((0, Value::Num(len as f64)));
            }
            Kind::Concat => {
                let text: String = n
                    .extras()
                    .iter()
                    .filter(|v| **v != Value::Null)
                    .map(Value::text)
                    .collect();
                outs.push((0, Value::Str(text)));
            }
            Kind::ToString => {
                let text = match n.value(0) {
                    Value::Entity(e) => (ctx.name_of)(*e).unwrap_or_else(|| "entity".into()),
                    v => v.text(),
                };
                outs.push((0, Value::Str(text)));
            }
            Kind::ToNumber => {
                let v = text2num(&n.value(0).text()).map_or(Value::Null, Value::Num);
                outs.push((0, v));
            }
            Kind::TextCase => {
                if let Value::Str(s) = n.value(1) {
                    let s = if n.option(0) == TEXT_CASE[1] {
                        s.to_uppercase()
                    } else {
                        s.to_lowercase()
                    };
                    outs.push((0, Value::Str(s)));
                }
            }
            Kind::ListLiteral | Kind::NtnetSendLiteral | Kind::WirenetSendLiteral => {
                let ty = Ty::parse(&n.option(0)).unwrap_or(Ty::Any);
                let items: Vec<Value> = n
                    .extras()
                    .into_iter()
                    .map(|v| convert(&ty, v, &[]))
                    .collect();
                if kind != Kind::ListLiteral {
                    let key = n.key_port().map_or(Value::Null, |k| n.value(k).clone());
                    ctx.effects.push(Effect::Network {
                        node: id,
                        wirenet: kind == Kind::WirenetSendLiteral,
                        packet: Packet {
                            data: Value::List(items.clone()),
                            key,
                            ty: n.outputs[0].ty.clone(),
                        },
                    });
                }
                outs.push((0, Value::List(items)));
            }
            Kind::NtnetSend | Kind::WirenetSend => {
                ctx.effects.push(Effect::Network {
                    node: id,
                    wirenet: kind == Kind::WirenetSend,
                    packet: Packet {
                        data: n.value(1).clone(),
                        key: n.value(2).clone(),
                        ty: n.inputs[1].ty.clone(),
                    },
                });
            }
            Kind::Index => {
                let v = match (n.value(1), n.value(2)) {
                    (Value::Num(index), Value::List(list)) if *index != 0.0 => {
                        let index = index.floor();
                        if (1.0..=list.len() as f64).contains(&index) {
                            list[index as usize - 1].clone()
                        } else {
                            Value::Null
                        }
                    }
                    _ => Value::Null,
                };
                outs.push((0, v));
            }
            Kind::Clock => {
                let on = n.value(0).truthy();
                let state = &mut self.nodes[i].state;
                if !on {
                    state.clock_next = None;
                } else if state.clock_next.is_none() {
                    state.clock_next = Some(ctx.now + CLOCK_DELAY);
                }
            }
            Kind::Speech => {
                if ctx.has_shell && ctx.now >= self.speech_ready && n.value(0).truthy() {
                    ctx.effects.push(Effect::Say {
                        text: n.value(0).text(),
                        quiet: n.value(1).num().unwrap_or(0.0) > 0.0,
                    });
                    self.speech_ready = ctx.now + SPEECH_COOLDOWN;
                }
            }
            Kind::Radio => {
                if ctx.now < self.signal_ready {
                    return Outcome::default();
                }
                let frequency = n.value(1).num().unwrap_or(0.0) as u16;
                let send = port == Some(3) && n.value(3).truthy();
                let code = n.value(2).num().unwrap_or(0.0).round() as i32;
                self.nodes[i].state.radio_freq = Some(frequency);
                if send {
                    self.signal_ready = ctx.now + SIGNAL_COOLDOWN;
                    ctx.effects.push(Effect::Radio {
                        node: id,
                        frequency,
                        code,
                    });
                }
            }
            Kind::WireBundle => {
                if let Some(port) = port {
                    ctx.effects.push(Effect::BundleActivate { port });
                }
            }
            Kind::Modpc if ctx.has_shell => {
                let channel = |p: usize| n.value(p).num().unwrap_or(0.0).clamp(0.0, 255.0) as u8;
                let effect = match port {
                    Some(0) => Some(ComputerEffect::TogglePower),
                    Some(2) => Some(ComputerEffect::Print(n.value(1).text())),
                    Some(3) => Some(ComputerEffect::ToggleLight),
                    Some(7) => Some(ComputerEffect::LightColor([
                        channel(4),
                        channel(5),
                        channel(6),
                    ])),
                    _ => None,
                };
                ctx.effects.extend(effect.map(Effect::Computer));
            }
            Kind::Trigonometry => {
                let x = n.value(1).num().unwrap_or(0.0);
                let r = match n.option(0).as_str() {
                    "Cosine" => x.to_radians().cos(),
                    "Tangent" => x.to_radians().tan(),
                    "Arcsine" => x.clamp(-1.0, 1.0).asin().to_degrees(),
                    "Arccosine" => x.clamp(-1.0, 1.0).acos().to_degrees(),
                    "Arctangent" => x.atan().to_degrees(),
                    _ => x.to_radians().sin(),
                };
                outs.push((0, Value::Num(r)));
            }
            Kind::Arctan2 => {
                let (x, y) = (
                    n.value(0).num().unwrap_or(0.0),
                    n.value(1).num().unwrap_or(0.0),
                );
                outs.push((0, Value::Num(y.atan2(x).to_degrees())));
            }
            Kind::Toggle => {
                if port == Some(0) {
                    let value = n.value(0).truthy();
                    self.nodes[i].state.toggle = value;
                    return Outcome::default();
                }
                let mut toggle = n.state.toggle;
                if port == Some(1) && n.value(1).truthy() {
                    toggle = !toggle;
                    outs.push((if toggle { 0 } else { 1 }, signal(ctx.now)));
                }
                if port == Some(2) && n.value(2).truthy() {
                    outs.push((if toggle { 0 } else { 1 }, signal(ctx.now)));
                }
                outs.push((2, boolean(toggle)));
                self.nodes[i].state.toggle = toggle;
            }
            Kind::Replace => {
                let result = match (n.value(0), n.value(1)) {
                    (Value::Str(f), Value::Str(h)) if !f.is_empty() && !h.is_empty() => {
                        Value::Str(replacetext(h, f, &n.value(2).text()))
                    }
                    _ => Value::Null,
                };
                let compare_port = n.compare_port();
                if port == Some(compare_port) && n.value(compare_port).truthy() {
                    outs.push((if result.truthy() { 0 } else { 1 }, signal(ctx.now)));
                }
                outs.push((2, result));
            }
            Kind::IdGetter => {
                let card = match n.value(0) {
                    Value::Entity(mob) => (ctx.id_of)(*mob, n.value(1).truthy()),
                    _ => None,
                };
                outs.push((0, card.map_or(Value::Null, Value::Entity)));
            }
            Kind::IdAccessReader | Kind::IdInfoReader => {
                let info = match n.value(0) {
                    Value::Entity(card) => (ctx.id_card)(*card),
                    _ => None,
                };
                if kind == Kind::IdAccessReader {
                    let access = info.map_or(Value::Null, |i| {
                        Value::List(i.access.into_iter().map(Value::Str).collect())
                    });
                    outs.push((0, access));
                } else if let Some(i) = info {
                    outs.push((0, Value::Str(i.name)));
                    outs.push((1, Value::Str(i.assignment)));
                    outs.push((2, Value::Num(i.age)));
                } else {
                    outs.extend([(0, Value::Null), (1, Value::Null), (2, Value::Null)]);
                }
            }
            Kind::AccessChecker => {
                let result = check_access_list(n.value(0), n.value(1), n.value(2).truthy());
                let compare_port = n.compare_port();
                if port == Some(compare_port) && n.value(compare_port).truthy() {
                    outs.push((if result { 0 } else { 1 }, signal(ctx.now)));
                }
                outs.push((2, boolean(result)));
            }
            Kind::Airlock if ctx.has_shell && port.is_some() => {
                ctx.effects.push(Effect::Device {
                    node: id,
                    port: port.unwrap_or(0),
                });
            }
            Kind::TeleporterConsole
            | Kind::QuantumPad
            | Kind::Launchpad
            | Kind::LaunchpadConsole => {
                if let Some(port) = port {
                    ctx.effects.push(Effect::Device { node: id, port });
                }
            }
            Kind::BinaryConversion => {
                let number = n.value(0).num().unwrap_or(0.0);
                let negative = number < 0.0;
                // DM `&` works on the integer part.
                let bits = number.abs().trunc() as i64;
                let len = n.outputs.len();
                for k in 0..len {
                    let bit = (k == 0 && negative) || (bits >> (len - 1 - k)) & 1 == 1;
                    outs.push((k, boolean(bit)));
                }
            }
            Kind::DecimalConversion => {
                let result: f64 = n
                    .extras()
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.truthy())
                    .map(|(k, _)| 2f64.powi(k as i32))
                    .sum();
                outs.push((0, Value::Num(result)));
            }
            Kind::Router | Kind::Multiplexer => {
                // `WRAPACCESS`: a selector out of range wraps around, 0 is 1.
                let wrap = |selector: &Value, len: usize| -> usize {
                    let s = selector.num().unwrap_or(0.0).trunc() as i64;
                    let s = if s == 0 { 1 } else { s };
                    (s - 1).rem_euclid(len as i64) as usize
                };
                let first = if kind == Kind::Router { 3 } else { 2 };
                let input = first + wrap(n.value(1), ROUTER_PORTS);
                let output = if kind == Kind::Router {
                    wrap(n.value(2), ROUTER_PORTS)
                } else {
                    0
                };
                outs.push((output, n.value(input).clone()));
            }
            Kind::Typecast => {
                let v = n.value(1);
                let keep = match n.option(0).as_str() {
                    "string" => matches!(v, Value::Str(_)),
                    "number" => matches!(v, Value::Num(_)),
                    "list" => matches!(v, Value::List(_)),
                    "entity" => matches!(v, Value::Entity(_)),
                    _ => false,
                };
                outs.push((0, if keep { v.clone() } else { Value::Null }));
            }
            Kind::Typecheck => {
                let v = n.value(1);
                let mob = match v {
                    Value::Entity(e) => (ctx.mob_kind)(*e),
                    _ => None,
                };
                let result = match n.option(0).as_str() {
                    "string" => matches!(v, Value::Str(_)),
                    "number" => matches!(v, Value::Num(_)),
                    "list" => matches!(v, Value::List(_)),
                    "entity" => matches!(v, Value::Entity(_)),
                    "organism" => mob.is_some(),
                    "humanoid" => mob == Some(true),
                    _ => false,
                };
                let compare_port = n.compare_port();
                if port == Some(compare_port) && n.value(compare_port).truthy() {
                    outs.push((if result { 0 } else { 1 }, signal(ctx.now)));
                }
                outs.push((2, boolean(result)));
            }
            Kind::Timepiece => {
                let (text, unit) = timepiece(ctx.round_time, &n.option(0), &n.option(1));
                outs.push((0, Value::Str(text)));
                outs.push((1, Value::Num(unit)));
            }
            Kind::ConcatList => {
                let separator = n.value(1).text();
                if let (false, Value::List(list)) = (separator.is_empty(), n.value(0)) {
                    let text: Vec<String> = list.iter().map(Value::text).collect();
                    outs.push((0, Value::Str(text.join(&separator))));
                }
            }
            Kind::Split => {
                if let (Value::Str(text), Value::Str(separator)) = (n.value(0), n.value(1)) {
                    outs.push((0, Value::List(splittext(text, separator))));
                }
            }
            Kind::ListFind => {
                if let Value::List(list) = n.value(1) {
                    let index = list
                        .iter()
                        .position(|v| v == n.value(2))
                        .map_or(0, |k| k + 1);
                    outs.push((3, Value::Num(index as f64)));
                    outs.push((2, boolean(index != 0)));
                    outs.push((if index != 0 { 0 } else { 1 }, signal(ctx.now)));
                }
            }
            Kind::Format => {
                let result = match n.value(0) {
                    Value::Str(format) => Value::Str(format_list(format, n.value(1), ctx.name_of)),
                    _ => Value::Null,
                };
                outs.push((0, result));
            }
            Kind::Foreach => {
                if port == Some(3) {
                    self.nodes[i].state.foreach = 0;
                }
                if matches!(port, Some(2 | 3)) {
                    let n = &self.nodes[i];
                    let next = n.state.foreach;
                    let element = match n.value(1) {
                        Value::List(list) => Some(list.get(next).cloned()),
                        _ => None,
                    };
                    match element {
                        Some(Some(v)) => {
                            outs.push((0, v));
                            outs.push((1, Value::Num((next + 1) as f64)));
                            outs.push((2, signal(ctx.now)));
                            self.nodes[i].state.foreach = next + 1;
                        }
                        Some(None) => outs.push((3, signal(ctx.now))),
                        None => {}
                    }
                }
            }
            Kind::Setter | Kind::TriggerSetter => {
                let name = n.option(0);
                let value = n.value(1).clone();
                if self.variable(&name).is_some() {
                    self.set_variable(&name, value, ctx);
                }
            }
            Kind::ListAdd | Kind::ListRemove | Kind::ListClear => {
                let name = n.option(0);
                let item = n.value(1).clone();
                let duplicates = kind == Kind::ListAdd && n.value(2).truthy();
                if kind == Kind::ListClear {
                    if self.variable(&name).is_some() {
                        self.set_variable(&name, Value::List(Vec::new()), ctx);
                    }
                    return Outcome { outs, stop: false };
                }
                let Some(Value::List(list)) = self
                    .variables
                    .iter_mut()
                    .find(|v| v.name == name)
                    .map(|v| &mut v.value)
                else {
                    return Outcome { outs, stop: false };
                };
                if kind == Kind::ListRemove {
                    // DM `-=` drops the last match.
                    if let Some(k) = list.iter().rposition(|v| *v == item) {
                        list.remove(k);
                    }
                } else if list.len() >= LIST_MAX {
                    outs.push((0, signal(ctx.now)));
                    return Outcome { outs, stop: false };
                } else if duplicates || !list.contains(&item) {
                    list.push(item);
                }
                self.share_list(&name);
            }
            Kind::Getter
            | Kind::Delay
            | Kind::NtnetReceive
            | Kind::WirenetReceive
            | Kind::Hear
            | Kind::CompactRemote
            | Kind::Controller
            | Kind::Bot
            | Kind::Airlock
            | Kind::Modpc => {}
        }
        Outcome { outs, stop: false }
    }

    /// One `SScircuit_component` step: the deliveries queued before it, then due clocks
    /// (`SSclock_component`) and delays (`addtimer`).
    pub fn tick(&mut self, ctx: &mut Ctx) {
        self.tick_with(ctx, MAX_DELIVERIES);
    }

    /// [`Self::tick`], at most `limit` deliveries now; the rest waits for the next step.
    pub fn tick_with(&mut self, ctx: &mut Ctx, limit: usize) {
        let mut batch = std::mem::take(&mut self.pending);
        if batch.len() > limit {
            let rest = batch.split_off(limit);
            self.pending = rest;
        }
        for (id, port, value) in batch {
            self.set_input(id, port, value, ctx);
        }
        let now = ctx.now;
        let due: Vec<(u32, Option<f64>, Option<Value>)> = self
            .nodes
            .iter()
            .map(|n| {
                let clock = n.state.clock_next.filter(|&t| t <= now);
                let delay = n
                    .state
                    .delay
                    .as_ref()
                    .filter(|(t, _)| *t <= now)
                    .map(|(_, v)| v.clone());
                (n.id, clock, delay)
            })
            .filter(|(_, c, d)| c.is_some() || d.is_some())
            .collect();
        for (id, clock, delay) in due {
            if let Some(at) = clock {
                if let Some(i) = self.index_of(id) {
                    self.nodes[i].state.clock_next = Some((at + CLOCK_DELAY).max(now));
                }
                self.set_output(id, 0, signal(now));
            }
            if let Some(v) = delay {
                if let Some(i) = self.index_of(id) {
                    self.nodes[i].state.delay = None;
                }
                self.set_output(id, 0, v);
            }
        }
    }

    /// Whether a wire bundle is in the circuit (`TRAIT_COMPONENT_WIRE_BUNDLE`: one at most).
    pub fn has_bundle(&self) -> bool {
        self.nodes.iter().any(|n| n.kind == Kind::WireBundle)
    }

    /// `wire_bundle/register_shell`: a `Pulse <wire>` input and a `<wire> Pulsed` output per
    /// wire of the shell.
    pub fn set_bundle_ports(&mut self, wires: &[String]) {
        for n in self.nodes.iter_mut().filter(|n| n.kind == Kind::WireBundle) {
            n.inputs = wires.iter().map(|w| sig(&format!("Pulse {w}"))).collect();
            n.outputs = wires
                .iter()
                .map(|w| out(&format!("{w} Pulsed"), Ty::Signal))
                .collect();
        }
    }

    /// `wire_bundle/unregister_shell`: its ports go, with the wires into and out of them.
    pub fn clear_bundle_ports(&mut self) {
        let ids: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::WireBundle)
            .map(|n| n.id)
            .collect();
        for n in &mut self.nodes {
            if n.kind == Kind::WireBundle {
                n.inputs.clear();
                n.outputs.clear();
            }
            for p in &mut n.inputs {
                p.links.retain(|(from, _)| !ids.contains(from));
            }
        }
        self.pending.retain(|(to, _, _)| !ids.contains(to));
    }

    /// `wire_bundle/on_pulse_wire`: the wire's `Pulsed` output signals.
    pub fn bundle_pulsed(&mut self, index: usize, now: f64) {
        let ids: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::WireBundle && index < n.outputs.len())
            .map(|n| n.id)
            .collect();
        for id in ids {
            self.set_output(id, index, signal(now));
        }
    }

    /// A shell's own component sends a signal on `port` (no `User` port: the modular
    /// computer's `Turned On` / `Shut Down`).
    pub fn shell_output(&mut self, kind: Kind, port: usize, now: f64) -> bool {
        let Some(id) = self.nodes.iter().find(|n| n.kind == kind).map(|n| n.id) else {
            return false;
        };
        self.set_output(id, port, signal(now));
        true
    }

    /// A shell's own component sends its signal: the user on its `User` port, then `port`.
    pub fn shell_event(&mut self, kind: Kind, port: usize, user: Entity, now: f64) -> bool {
        let Some(id) = self.nodes.iter().find(|n| n.kind == kind).map(|n| n.id) else {
            return false;
        };
        self.set_output(id, 0, Value::Entity(user));
        self.set_output(id, port, signal(now));
        true
    }

    /// `receive_signal` of the radios listening on `frequency` with the same code.
    pub fn radio_receive(&mut self, from: Option<u32>, frequency: u16, code: i32, now: f64) {
        let hits: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| {
                n.kind == Kind::Radio
                    && Some(n.id) != from
                    && n.state.radio_freq == Some(frequency)
                    && n.value(2).num().unwrap_or(0.0).round() as i32 == code
            })
            .map(|n| n.id)
            .collect();
        for id in hits {
            self.set_output(id, 0, signal(now));
        }
    }

    /// `ntnet_receive`/`on_circuit_transmission` of the receivers `ids`: the key must match and
    /// the receiver's list type take the sender's.
    pub fn network_receive(&mut self, ids: &[u32], packet: &Packet, now: f64) {
        let hits: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| {
                ids.contains(&n.id)
                    && matches!(n.kind, Kind::NtnetReceive | Kind::WirenetReceive)
                    && n.key_port().map(|k| n.value(k)) == Some(&packet.key)
                    && n.outputs[0].ty.can_receive_from(&packet.ty)
            })
            .map(|n| n.id)
            .collect();
        for id in hits {
            self.set_output(id, 0, packet.data.clone());
            if let Some(t) = self
                .nodes
                .iter()
                .find(|n| n.id == id)
                .and_then(|n| n.trigger_out)
            {
                self.set_output(id, t, signal(now));
            }
        }
    }

    /// The receivers of a kind (`NtnetReceive`, `WirenetReceive`) with their cable layer.
    pub fn receivers(&self, kind: Kind) -> Vec<(u32, u8)> {
        self.nodes
            .iter()
            .filter(|n| n.kind == kind)
            .map(|n| (n.id, n.state.cable_layer))
            .collect()
    }

    /// A wirenet component's cable layer.
    pub fn cable_layer(&self, id: u32) -> Option<u8> {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.state.cable_layer)
    }

    /// Voice activators: `Hear`.
    pub fn hear(
        &mut self,
        speaker: Entity,
        shell: Option<Entity>,
        message: &str,
        language: &str,
        voice: &str,
        now: f64,
    ) {
        if shell == Some(speaker) {
            return;
        }
        let hits: Vec<u32> = self
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Hear && n.value(0).truthy())
            .map(|n| n.id)
            .collect();
        for id in hits {
            self.set_output(id, 0, Value::Str(message.to_owned()));
            self.set_output(id, 1, Value::Str(language.to_owned()));
            self.set_output(id, 2, Value::Entity(speaker));
            self.set_output(id, 3, Value::Str(voice.to_owned()));
            self.set_output(id, 4, signal(now));
        }
    }

    /// `ui_act("set_component_input")` by 0-based positions: `None` is `set_null`. The
    /// handled text (`handle_manual_input`) goes in; a signal answers with its balloon.
    pub fn manual_input(
        &mut self,
        component: usize,
        port: usize,
        input: Option<&str>,
        ctx: &mut Ctx,
    ) -> Option<String> {
        let n = self.nodes.get(component)?;
        let p = n.inputs.get(port)?;
        let id = n.id;
        let Some(text) = input else {
            self.set_input(id, port, Value::Null, ctx);
            return None;
        };
        if !p.ty.manual_input() {
            return None;
        }
        let mut balloon = None;
        let value = match p.ty {
            Ty::Number => Value::Num(text2num(text)?),
            Ty::Any => text2num(text).map_or_else(|| Value::Str(text.to_owned()), Value::Num),
            Ty::Signal => {
                balloon = Some(format!("triggered {}", p.name));
                signal(ctx.now)
            }
            Ty::Boolean => boolean(text2num(text).map_or(!text.is_empty(), |v| v != 0.0)),
            _ => Value::Str(text.to_owned()),
        };
        self.set_input(id, port, value, ctx);
        balloon
    }

    /// `ui_act("get_component_value")`: `"<port> value: <text>"`.
    pub fn output_text(&self, component: usize, port: usize) -> Option<String> {
        let p = self.nodes.get(component)?.outputs.get(port)?;
        let mut text = match &p.value {
            Value::Null => "null".to_owned(),
            v => v.text(),
        };
        if text.chars().count() >= MAX_DISPLAY - 1 {
            text = text.chars().take(MAX_DISPLAY - 1).collect();
            text.push_str("...");
        }
        Some(format!("{} value: {text}", p.name))
    }

    /// `ui_perform_action`: the `+`/`-` buttons of the components with variable ports.
    pub fn perform_action(&mut self, component: usize, action: &str) -> bool {
        let Some(n) = self.nodes.get_mut(component) else {
            return false;
        };
        // `circuit_component_wirenet_connection/on_action`.
        if is_wirenet(n.kind)
            && let Some(&(layer, _, _)) = CABLE_LAYERS.iter().find(|(_, _, name)| *name == action)
        {
            n.state.cable_layer = layer;
            return true;
        }
        // Its bits are outputs (`is_output`), all of them.
        if n.kind == Kind::BinaryConversion {
            let (id, len) = (n.id, n.outputs.len());
            match action {
                "add" if len < MAX_BITS => {
                    n.outputs
                        .push(out(&format!("Bit {}", len + 1), Ty::Boolean));
                }
                "remove" if len > 1 => {
                    n.outputs.pop();
                    for m in &mut self.nodes {
                        for p in &mut m.inputs {
                            p.links.retain(|&l| l != (id, len - 1));
                        }
                    }
                }
                _ => return false,
            }
            return true;
        }
        let Some((min, max, prefix)) = n.kind.extra_ports() else {
            return false;
        };
        let extras: Vec<usize> = (0..n.inputs.len()).filter(|&p| n.inputs[p].extra).collect();
        let (Some(&first), Some(&last)) = (extras.first(), extras.last()) else {
            return false;
        };
        let id = n.id;
        match action {
            "add" if extras.len() < max => {
                let ty = n.inputs[first].ty.clone();
                n.inputs
                    .insert(last + 1, extra(prefix, extras.len() + 1, ty));
                if let Some(t) = &mut n.trigger_in
                    && *t > last
                {
                    *t += 1;
                }
                for (to, p, _) in &mut self.pending {
                    if *to == id && *p > last {
                        *p += 1;
                    }
                }
            }
            "remove" if extras.len() > min => {
                n.inputs.remove(last);
                if let Some(t) = &mut n.trigger_in
                    && *t > last
                {
                    *t -= 1;
                }
                self.pending.retain(|&(to, p, _)| !(to == id && p == last));
                for (to, p, _) in &mut self.pending {
                    if *to == id && *p > last {
                        *p -= 1;
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// `ui_act("set_component_coordinates")`.
    pub fn set_coordinates(&mut self, component: usize, x: f64, y: f64) -> bool {
        let Some(n) = self.nodes.get_mut(component) else {
            return false;
        };
        n.x = x.clamp(-MAX_POS, MAX_POS) as i32;
        n.y = y.clamp(-MAX_POS, MAX_POS) as i32;
        true
    }

    /// `set_display_name`: `copytext_char(name, 1, label_max_length)`.
    pub fn set_display_name(&mut self, name: &str) {
        self.display_name = name.chars().take(LABEL_MAX - 1).collect();
    }

    /// `ui_data`'s variables.
    pub fn variables_ui(&self) -> Vec<VariableData> {
        self.variables
            .iter()
            .map(|v| VariableData {
                name: v.name.clone(),
                datatype: v.ty.name(),
                color: v.ty.color().to_owned(),
                is_list: matches!(v.value, Value::List(_)),
            })
            .collect()
    }

    /// `ui_data`'s components.
    pub fn ui_data(&self) -> Vec<ComponentData> {
        self.nodes
            .iter()
            .map(|n| {
                let d = n.kind.def();
                ComponentData {
                    name: d.name.to_owned(),
                    category: d.category.to_owned(),
                    color: "blue".to_owned(),
                    x: n.x,
                    y: n.y,
                    // A USB component ejects as its cable's disconnection (`detach`).
                    removable: n.removable || n.usb.is_some(),
                    input_ports: n
                        .inputs
                        .iter()
                        .enumerate()
                        .map(|(j, p)| InputPortData {
                            name: p.name.clone(),
                            datatype: p.ty.name(),
                            color: p.ty.color().to_owned(),
                            port_ref: format!("i{}.{j}", n.id),
                            connected_to: p
                                .links
                                .iter()
                                .map(|(from, o)| format!("o{from}.{o}"))
                                .collect(),
                            current_data: match &p.value {
                                Value::Null | Value::Entity(_) => None,
                                Value::List(l) => Some(format!("list ({})", l.len())),
                                v => Some(v.text()),
                            },
                            options: p.options.clone(),
                        })
                        .collect(),
                    output_ports: n
                        .outputs
                        .iter()
                        .enumerate()
                        .map(|(j, p)| OutputPortData {
                            name: p.name.clone(),
                            datatype: p.ty.name(),
                            color: p.ty.color().to_owned(),
                            port_ref: format!("o{}.{j}", n.id),
                        })
                        .collect(),
                    ui_buttons: {
                        let mut buttons = Vec::new();
                        if is_wirenet(n.kind) {
                            buttons.extend(
                                CABLE_LAYERS
                                    .iter()
                                    .map(|&(_, icon, name)| (icon.to_owned(), name.to_owned())),
                            );
                        }
                        if n.kind.extra_ports().is_some() || n.kind == Kind::BinaryConversion {
                            buttons.push(("plus".to_owned(), "add".to_owned()));
                            buttons.push(("minus".to_owned(), "remove".to_owned()));
                        }
                        buttons
                    },
                }
            })
            .collect()
    }
}

/// The components with a cable layer (`circuit_component_wirenet_connection`).
pub fn is_wirenet(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::WirenetSend | Kind::WirenetSendLiteral | Kind::WirenetReceive
    )
}

/// The arithmetic component: null ports are skipped; a division by zero gives null.
/// `check_access_list` with the access checker's `Required Access` as `req_access` (or, with
/// `Check Any`, `req_one_access`).
// tg copies the required list into `req_access` only from its window or a loaded save, so a
// wired `Required Access` is ignored there; here the port's current value counts.
fn check_access_list(subject: &Value, required: &Value, any: bool) -> bool {
    let strings = |v: &Value| -> Vec<String> {
        match v {
            Value::List(l) => l.iter().map(Value::text).collect(),
            _ => Vec::new(),
        }
    };
    let required = strings(required);
    if required.is_empty() {
        return true;
    }
    let subject = strings(subject);
    if subject.is_empty() {
        return false;
    }
    if any {
        required.iter().any(|r| subject.contains(r))
    } else {
        required.iter().all(|r| subject.contains(r))
    }
}

fn arithmetic(op: &str, ports: &[Value]) -> Value {
    let Some((first, rest)) = ports.split_first() else {
        return Value::Null;
    };
    let mut result = first.num();
    for v in rest {
        let Some(v) = v.num() else {
            continue;
        };
        let r = result.unwrap_or(0.0);
        result = Some(match op {
            "Subtract" => r - v,
            "Multiply" => r * v,
            "Divide" => {
                if v == 0.0 {
                    return Value::Null;
                }
                r / v
            }
            // DM `%` works on integers. A zero divisor is a runtime error in tg: null here.
            "Modulo" => {
                let d = v.trunc() as i64;
                if d == 0 {
                    return Value::Null;
                }
                ((r.trunc() as i64) % d) as f64
            }
            "Minimum" => r.min(v),
            "Maximum" => r.max(v),
            "Power" => r.powf(v),
            _ => r + v,
        });
    }
    result.map_or(Value::Null, Value::Num)
}

fn compare(op: &str, a: &Value, b: &Value) -> bool {
    let (x, y) = (a.num().unwrap_or(0.0), b.num().unwrap_or(0.0));
    match op {
        "!=" => a != b,
        ">" => x > y,
        "<" => x < y,
        ">=" => x >= y,
        "<=" => x <= y,
        _ => a == b,
    }
}

fn logic(op: &str, ports: &[Value]) -> bool {
    let truthy = ports.iter().filter(|v| v.truthy()).count();
    match op {
        "OR" => truthy > 0,
        "XOR" => truthy > 0 && truthy < ports.len(),
        _ => !ports.is_empty() && truthy == ports.len(),
    }
}

/// The timepiece's outputs: `round_timestamp()` or `time_to_twelve_hour()`, and the hours,
/// minutes or seconds of it.
fn timepiece(round_time: f64, format: &str, unit: &str) -> (String, f64) {
    const HOUR: u64 = 3600;
    // `time2text` wraps at midnight.
    let secs = round_time.max(0.0) as u64 % (24 * HOUR);
    let hms = |t: u64| format!("{:02}:{:02}:{:02}", t / HOUR, t / 60 % 60, t % 60);
    let text = if format == TIMEPIECE_FORMAT[1] {
        let mut t = secs;
        let mut am_pm = "AM";
        if t > 12 * HOUR {
            am_pm = "PM";
            if t > 13 * HOUR {
                t -= 12 * HOUR;
            }
        } else if t < HOUR {
            t += 12 * HOUR;
        }
        format!("{} {am_pm}", hms(t))
    } else {
        hms(secs)
    };
    let unit = match unit {
        "Minutes" => secs / 60 % 60,
        "Seconds" => secs % 60,
        _ => secs / HOUR,
    };
    (text, unit as f64)
}

/// DM `splittext` (case-sensitive); an empty separator splits nothing.
fn splittext(text: &str, separator: &str) -> Vec<Value> {
    if separator.is_empty() {
        return vec![Value::Str(text.to_owned())];
    }
    text.split(separator)
        .map(|s| Value::Str(s.to_owned()))
        .collect()
}

/// The format list component: `%n` becomes the n-th parameter (`[BAD INDEX]` past the list or
/// on null, `[OUT OF RANGE]` for an entity farther than 7 tiles).
fn format_list(format: &str, params: &Value, name_of: &dyn Fn(Entity) -> Option<String>) -> String {
    // The port makes anything a list, so tg's `[NO LIST]` never shows.
    let params: &[Value] = match params {
        Value::List(l) => l,
        _ => &[],
    };
    let mut out = String::with_capacity(format.len());
    let mut rest = format;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let digits = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        if digits == 0 {
            out.push('%');
            rest = after;
            continue;
        }
        let index = after[..digits].parse::<usize>().unwrap_or(0);
        let value = index.checked_sub(1).and_then(|k| params.get(k));
        match value {
            None | Some(Value::Null) => out.push_str("[BAD INDEX]"),
            Some(Value::Entity(e)) => match name_of(*e) {
                Some(name) => out.push_str(&name),
                None => out.push_str("[OUT OF RANGE]"),
            },
            Some(v) => out.push_str(&v.text()),
        }
        rest = &after[digits..];
    }
    out.push_str(rest);
    out
}

/// `replacetext` (case-insensitive).
fn replacetext(haystack: &str, needle: &str, replacement: &str) -> String {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let hay: Vec<char> = haystack.chars().collect();
    let find: Vec<char> = needle.chars().map(lower).collect();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0;
    while i < hay.len() {
        if i + find.len() <= hay.len()
            && hay[i..i + find.len()]
                .iter()
                .map(|&c| lower(c))
                .eq(find.iter().copied())
        {
            out.push_str(replacement);
            i += find.len();
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// `findtext` (case-insensitive).
fn contains(needle: &Value, haystack: &Value) -> bool {
    match (needle, haystack) {
        (Value::Str(n), Value::Str(h)) if !n.is_empty() && !h.is_empty() => {
            h.to_lowercase().contains(&n.to_lowercase())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_names(_: Entity) -> Option<String> {
        None
    }

    struct Bench {
        circuit: Circuit,
        rng: CombatRng,
        charge: f64,
        now: f64,
        effects: Vec<Effect>,
    }

    impl Bench {
        fn new() -> Self {
            let circuit = Circuit {
                on: true,
                ..Default::default()
            };
            Self {
                circuit,
                rng: CombatRng(7),
                charge: 10_000.0,
                now: 10.0,
                effects: Vec::new(),
            }
        }

        fn with<R>(&mut self, f: impl FnOnce(&mut Circuit, &mut Ctx) -> R) -> R {
            let mut ctx = Ctx {
                now: self.now,
                charge: Some(self.charge),
                has_shell: true,
                rng: &mut self.rng,
                name_of: &no_names,
                id_of: &no_id,
                id_card: &no_card,
                ntnet: true,
                round_time: self.now,
                mob_kind: &no_mob,
                effects: Vec::new(),
            };
            let r = f(&mut self.circuit, &mut ctx);
            self.charge = ctx.charge.unwrap_or(0.0);
            self.effects.extend(ctx.effects);
            r
        }

        fn add(&mut self, kind: Kind) -> usize {
            let id = self.circuit.add(kind, None, true, &mut self.rng);
            self.circuit.index_of(id).unwrap()
        }

        fn input(&mut self, c: usize, p: usize, text: &str) {
            self.with(|circuit, ctx| circuit.manual_input(c, p, Some(text), ctx));
        }

        fn connect(&mut self, input: (usize, usize), output: (usize, usize)) -> bool {
            self.with(|c, ctx| c.connect(input, output, ctx))
        }

        fn step(&mut self) {
            self.now += STEP;
            self.with(|c, ctx| c.tick(ctx));
        }

        fn out(&self, c: usize, p: usize) -> &Value {
            &self.circuit.nodes[c].outputs[p].value
        }
    }

    /// `check_access_list`: nothing required passes, else all (or, with `Check Any`, one) of
    /// the required accesses must be on the list.
    #[test]
    fn access_checker_lists() {
        let list = |l: &[&str]| Value::List(l.iter().map(|s| Value::Str((*s).into())).collect());
        assert!(check_access_list(&Value::Null, &list(&[]), false));
        assert!(!check_access_list(&list(&[]), &list(&["sec"]), true));
        assert!(check_access_list(
            &list(&["sec", "eng"]),
            &list(&["eng", "sec"]),
            false
        ));
        assert!(!check_access_list(
            &list(&["sec"]),
            &list(&["eng", "sec"]),
            false
        ));
        assert!(check_access_list(
            &list(&["sec"]),
            &list(&["eng", "sec"]),
            true
        ));
    }

    #[test]
    fn arithmetic_runs_on_its_trigger_only() {
        let mut b = Bench::new();
        let add = b.add(Kind::Arithmetic);
        b.input(add, 1, "2");
        b.input(add, 2, "3.5");
        assert_eq!(*b.out(add, 0), Value::Null, "no trigger yet");
        b.input(add, 3, "");
        assert_eq!(*b.out(add, 0), Value::Num(5.5));
        assert!(b.out(add, 1).truthy(), "Triggered fires");
        b.input(add, 0, "Divide");
        b.input(add, 2, "0");
        b.input(add, 3, "");
        assert_eq!(*b.out(add, 0), Value::Null, "division by zero");
        assert_eq!(
            arithmetic("Modulo", &[Value::Num(7.5), Value::Num(2.0)]),
            Value::Num(1.0)
        );
        assert_eq!(
            arithmetic("Subtract", &[Value::Null, Value::Num(4.0)]),
            Value::Num(-4.0)
        );
        assert_eq!(arithmetic("Add", &[Value::Null, Value::Null]), Value::Null);
    }

    #[test]
    fn wires_deliver_on_the_next_step_and_chain() {
        let mut b = Bench::new();
        let add = b.add(Kind::Arithmetic);
        let tostring = b.add(Kind::ToString);
        let concat = b.add(Kind::Concat);
        // Arithmetic Output -> To String Input; Triggered -> To String Trigger.
        assert!(b.connect((tostring, 0), (add, 0)));
        assert!(b.connect((tostring, 1), (add, 1)));
        assert!(b.connect((concat, 1), (tostring, 0)));
        assert!(b.connect((concat, 2), (tostring, 1)));
        assert!(!b.connect((add, 1), (tostring, 0)), "string into number");
        b.input(concat, 0, "x=");
        b.input(add, 1, "40");
        b.input(add, 2, "2");
        b.input(add, 3, "");
        assert_eq!(*b.out(tostring, 0), Value::Null, "queued for the next step");
        b.step();
        assert_eq!(*b.out(tostring, 0), Value::Str("42".into()));
        b.step();
        assert_eq!(*b.out(concat, 0), Value::Str("x=42".into()));
        // Energy: every run of a powered circuit takes 10 J.
        assert!(b.charge < 10_000.0);
    }

    #[test]
    fn no_charge_no_run() {
        let mut b = Bench::new();
        let not = b.add(Kind::Not);
        b.charge = 5.0;
        b.input(not, 1, "");
        assert_eq!(*b.out(not, 0), Value::Null);
        b.charge = 100.0;
        b.input(not, 1, "");
        assert_eq!(*b.out(not, 0), Value::Num(1.0));
        b.circuit.on = false;
        b.input(not, 0, "1");
        b.input(not, 1, "");
        assert_eq!(*b.out(not, 0), Value::Num(1.0), "off: unchanged");
    }

    #[test]
    fn comparison_signals_true_or_false_and_retypes() {
        let mut b = Bench::new();
        let cmp = b.add(Kind::Comparison);
        b.input(cmp, 1, "5");
        b.input(cmp, 2, "5");
        assert_eq!(*b.out(cmp, 2), Value::Num(1.0), "result on any input");
        assert_eq!(*b.out(cmp, 0), Value::Null, "no True without Compare");
        b.input(cmp, 3, "");
        assert!(b.out(cmp, 0).truthy());
        b.input(cmp, 0, ">");
        assert_eq!(b.circuit.nodes[cmp].inputs[1].ty, Ty::Number);
        assert_eq!(b.circuit.nodes[cmp].inputs[1].value, Value::Null);
        b.input(cmp, 1, "3");
        b.input(cmp, 2, "1");
        b.input(cmp, 3, "");
        assert_eq!(*b.out(cmp, 2), Value::Num(1.0));
        assert!(!logic("XOR", &[Value::Num(1.0), Value::Num(1.0)]));
        assert!(logic("XOR", &[Value::Num(1.0), Value::Null]));
        assert!(!logic("AND", &[Value::Num(1.0), Value::Null]));
        assert!(contains(
            &Value::Str("LO".into()),
            &Value::Str("hello".into())
        ));
    }

    #[test]
    fn network_packages_reach_receivers_with_the_key() {
        let mut b = Bench::new();
        let send = b.add(Kind::NtnetSendLiteral);
        let recv = b.add(Kind::NtnetReceive);
        let other = b.add(Kind::NtnetReceive);
        b.input(send, 0, "number");
        b.input(send, 1, "7");
        b.input(send, 2, "k");
        b.input(recv, 0, "number");
        b.input(recv, 1, "k");
        b.input(other, 1, "x");
        assert!(b.effects.is_empty(), "only the trigger sends");
        b.input(send, 3, "");
        let packet = b
            .effects
            .iter()
            .find_map(|e| match e {
                Effect::Network {
                    wirenet: false,
                    packet,
                    ..
                } => Some(packet.clone()),
                _ => None,
            })
            .expect("sent");
        assert_eq!(packet.data, Value::List(vec![Value::Num(7.0)]));
        assert_eq!(packet.ty, Ty::List(Box::new(Ty::Number)));
        let ids = [b.circuit.nodes[recv].id, b.circuit.nodes[other].id];
        b.circuit.network_receive(&ids, &packet, 12.0);
        assert_eq!(*b.out(recv, 0), Value::List(vec![Value::Num(7.0)]));
        assert_eq!(*b.out(recv, 1), Value::Num(12.0), "Triggered");
        assert_eq!(*b.out(other, 0), Value::Null, "another key");
        // An entity list receiver cannot take a number list.
        b.input(other, 0, "entity");
        b.input(other, 1, "k");
        b.circuit.network_receive(&ids, &packet, 13.0);
        assert_eq!(*b.out(other, 0), Value::Null);
        // The wirenet layer buttons.
        let wire = b.add(Kind::WirenetReceive);
        assert_eq!(b.circuit.cable_layer(b.circuit.nodes[wire].id), Some(2));
        assert!(b.circuit.perform_action(wire, "Blue Power Line"));
        assert_eq!(b.circuit.cable_layer(b.circuit.nodes[wire].id), Some(4));
        assert!(!b.circuit.perform_action(recv, "Blue Power Line"));
    }

    #[test]
    fn variable_ports_and_lists() {
        let mut b = Bench::new();
        let list = b.add(Kind::ListLiteral);
        assert!(b.circuit.perform_action(list, "add"));
        assert_eq!(b.circuit.nodes[list].inputs[2].name, "Index 2");
        assert_eq!(b.circuit.nodes[list].trigger_in, Some(3));
        b.input(list, 0, "number");
        assert_eq!(
            b.circuit.nodes[list].outputs[0].ty,
            Ty::List(Box::new(Ty::Number))
        );
        b.input(list, 1, "4");
        b.input(list, 2, "9");
        b.input(list, 3, "");
        let index = b.add(Kind::Index);
        b.input(index, 0, "number");
        assert!(b.connect((index, 2), (list, 0)));
        b.input(index, 1, "2");
        b.input(index, 3, "");
        assert_eq!(*b.out(index, 0), Value::Num(9.0));
        assert!(b.circuit.perform_action(list, "remove"));
        assert!(!b.circuit.perform_action(list, "remove"), "minimum 1");
    }

    #[test]
    fn clock_and_delay_follow_time() {
        let mut b = Bench::new();
        let clock = b.add(Kind::Clock);
        let delay = b.add(Kind::Delay);
        assert!(b.connect((delay, 1), (clock, 0)));
        b.input(delay, 0, "2");
        b.input(clock, 0, "1");
        assert!(b.circuit.busy());
        for _ in 0..8 {
            b.step();
        }
        assert_eq!(*b.out(clock, 0), Value::Null, "not before 0.9 s");
        for _ in 0..2 {
            b.step();
        }
        assert!(b.out(clock, 0).truthy(), "fired after 0.9 s");
        // A running clock would re-arm the delay every 0.9 s (`TIMER_OVERRIDE`).
        b.input(clock, 0, "0");
        assert_eq!(b.circuit.nodes[clock].state.clock_next, None);
        b.step();
        assert_eq!(*b.out(delay, 0), Value::Null, "delayed by 2 s");
        for _ in 0..25 {
            b.step();
        }
        assert!(b.out(delay, 0).truthy());
        assert!(!b.circuit.busy());
    }

    #[test]
    fn speech_radio_and_shell_parts() {
        let mut b = Bench::new();
        let speech = b.add(Kind::Speech);
        let radio = b.add(Kind::Radio);
        b.input(speech, 0, "hello");
        b.input(speech, 2, "");
        b.input(speech, 2, "");
        assert_eq!(
            b.effects,
            vec![Effect::Say {
                text: "hello".into(),
                quiet: false
            }],
            "one line per cooldown"
        );
        b.effects.clear();
        b.input(radio, 3, "");
        let id = b.circuit.nodes[radio].id;
        assert_eq!(
            b.effects,
            vec![Effect::Radio {
                node: id,
                frequency: 1457,
                code: 30
            }]
        );
        b.circuit.radio_receive(None, 1457, 30, 11.0);
        assert!(b.out(radio, 0).truthy(), "listens on its frequency");

        let mut b = Bench::new();
        let not = b.add(Kind::Not);
        b.circuit.on = false;
        b.with(|c, ctx| c.attach_shell(&[Kind::CompactRemote], ctx));
        assert!(b.circuit.on);
        assert_eq!(b.circuit.size, 1, "shell parts take no space");
        let remote = b.circuit.nodes.len() - 1;
        assert!(b.connect((not, 1), (remote, 1)));
        assert!(
            b.circuit
                .shell_event(Kind::CompactRemote, 1, Entity::PLACEHOLDER, 12.0)
        );
        b.step();
        assert_eq!(*b.out(not, 0), Value::Num(1.0));
        b.circuit.detach_shell();
        assert!(!b.circuit.on);
        assert_eq!(b.circuit.nodes.len(), 1);
        assert!(b.circuit.nodes[not].inputs[1].links.is_empty(), "wires go");
    }

    #[test]
    fn wire_bundle_ports_follow_the_shell_wires() {
        let mut b = Bench::new();
        let not = b.add(Kind::Not);
        let bundle = b.add(Kind::WireBundle);
        assert!(b.circuit.has_bundle());
        assert!(
            b.circuit.nodes[bundle].inputs.is_empty(),
            "no ports before a shell"
        );
        b.circuit
            .set_bundle_ports(&["Port 1".to_owned(), "Port 2".to_owned()]);
        let node = &b.circuit.nodes[bundle];
        assert_eq!(node.inputs[1].name, "Pulse Port 2");
        assert_eq!(node.outputs[0].name, "Port 1 Pulsed");
        // An input pulses the assembly on that wire.
        b.input(bundle, 1, "");
        assert_eq!(b.effects, vec![Effect::BundleActivate { port: 1 }]);
        // A pulsed wire signals its output.
        assert!(b.connect((not, 1), (bundle, 0)));
        b.circuit.bundle_pulsed(0, 20.0);
        b.step();
        assert_eq!(*b.out(not, 0), Value::Num(1.0));
        // The shell gone, the ports and their wires go.
        b.circuit.clear_bundle_ports();
        assert!(b.circuit.nodes[bundle].outputs.is_empty());
        assert!(b.circuit.nodes[not].inputs[1].links.is_empty());
    }

    #[test]
    fn a_feedback_loop_terminates_and_stays_bounded() {
        let mut b = Bench::new();
        b.charge = 100_000_000.0;
        // Every component's `Triggered` drives the other two: the queue doubles every step.
        let nodes = [b.add(Kind::Not), b.add(Kind::Not), b.add(Kind::Not)];
        for to in nodes {
            for from in nodes {
                if to != from {
                    assert!(b.connect((to, 1), (from, 1)));
                }
            }
        }
        b.input(nodes[0], 1, "");
        for _ in 0..200 {
            b.step();
            assert!(b.circuit.pending.len() <= MAX_PENDING);
        }
        assert!(b.charge < 100_000_000.0, "the loop ran on its charge");
        assert!(
            b.circuit.pending.len() > MAX_DELIVERIES,
            "the fan-out filled the queue"
        );

        // Out of charge the loop dies: what is queued drains without running anything.
        b.charge = 0.0;
        for _ in 0..=MAX_PENDING / MAX_DELIVERIES {
            b.step();
        }
        assert!(b.circuit.pending.is_empty());
        assert_eq!(b.charge, 0.0);
    }

    #[test]
    fn acts_outside_the_circuit_are_refused() {
        let mut b = Bench::new();
        let a = b.add(Kind::Not);
        let c = b.add(Kind::Not);
        assert!(b.connect((a, 0), (c, 0)));
        let wires = b.circuit.nodes[a].inputs[0].links.clone();
        // Unknown component, unknown ports.
        assert!(!b.connect((9, 0), (c, 0)));
        assert!(!b.connect((a, 0), (9, 0)));
        assert!(!b.connect((a, 9), (c, 0)));
        assert!(!b.connect((a, 0), (c, 9)));
        assert!(!b.circuit.disconnect(9, true, 0));
        assert!(!b.circuit.disconnect(a, true, 9));
        assert!(!b.circuit.perform_action(9, "add"));
        assert!(!b.circuit.set_coordinates(9, 0.0, 0.0));
        assert_eq!(
            b.with(|circuit, ctx| circuit.manual_input(9, 0, Some("1"), ctx)),
            None
        );
        assert_eq!(b.circuit.output_text(9, 0), None);
        assert_eq!(b.circuit.nodes[a].inputs[0].links, wires, "nothing changed");
    }

    #[test]
    fn pure_components() {
        let mut b = Bench::new();
        let trig = b.add(Kind::Trigonometry);
        b.input(trig, 1, "30");
        b.input(trig, 2, "");
        let Value::Num(sine) = *b.out(trig, 0) else {
            panic!();
        };
        assert!((sine - 0.5).abs() < 1e-9);
        let atan = b.add(Kind::Arctan2);
        b.input(atan, 0, "1");
        b.input(atan, 1, "1");
        b.input(atan, 2, "");
        let Value::Num(angle) = *b.out(atan, 0) else {
            panic!();
        };
        assert!((angle - 45.0).abs() < 1e-9);

        let toggle = b.add(Kind::Toggle);
        b.input(toggle, 1, "");
        assert_eq!(*b.out(toggle, 2), Value::Num(1.0));
        assert!(b.out(toggle, 0).truthy());
        b.input(toggle, 0, "0");
        assert_eq!(*b.out(toggle, 2), Value::Num(1.0), "set does not output");
        b.input(toggle, 2, "");
        assert_eq!(*b.out(toggle, 2), Value::Num(0.0));

        let rep = b.add(Kind::Replace);
        b.input(rep, 0, "CAT");
        b.input(rep, 1, "a cat, a Cat");
        b.input(rep, 2, "dog");
        b.input(rep, 3, "");
        assert_eq!(*b.out(rep, 2), Value::Str("a dog, a dog".into()));
    }

    fn strs(items: &[&str]) -> Value {
        Value::List(items.iter().map(|s| Value::Str((*s).into())).collect())
    }

    impl Bench {
        /// `set_input` of a value the window cannot type (lists).
        fn set(&mut self, c: usize, p: usize, value: Value) {
            let id = self.circuit.nodes[c].id;
            self.with(|circuit, ctx| circuit.set_input(id, p, value, ctx));
        }
    }

    #[test]
    fn bits_and_routing() {
        let mut b = Bench::new();
        let bin = b.add(Kind::BinaryConversion);
        assert!(b.circuit.perform_action(bin, "add"));
        assert!(b.circuit.perform_action(bin, "add"));
        b.input(bin, 0, "5");
        let bits: Vec<Value> = (0..3).map(|k| b.out(bin, k).clone()).collect();
        assert_eq!(
            bits,
            [boolean(true), boolean(false), boolean(true)],
            "MSB first"
        );
        b.input(bin, 0, "-1");
        assert_eq!(*b.out(bin, 0), boolean(true), "the sign bit");
        assert!(b.circuit.perform_action(bin, "remove"));
        assert_eq!(b.circuit.nodes[bin].outputs.len(), 2);

        let dec = b.add(Kind::DecimalConversion);
        assert!(b.circuit.perform_action(dec, "add"));
        assert!(b.circuit.perform_action(dec, "add"));
        b.input(dec, 0, "1");
        b.input(dec, 2, "1");
        assert_eq!(*b.out(dec, 0), Value::Num(5.0), "bit 1 is the lowest");

        let router = b.add(Kind::Router);
        b.input(router, 4, "two");
        b.input(router, 1, "6"); // wraps to input 2
        b.input(router, 2, "0"); // 0 is 1
        b.input(router, 7, "");
        assert_eq!(*b.out(router, 0), Value::Str("two".into()));
        b.input(router, 0, "number");
        assert_eq!(b.circuit.nodes[router].inputs[3].ty, Ty::Number);
        assert_eq!(b.circuit.nodes[router].outputs[3].ty, Ty::Number);
        let mux = b.add(Kind::Multiplexer);
        b.input(mux, 2, "first");
        b.input(mux, 6, "");
        assert_eq!(*b.out(mux, 0), Value::Str("first".into()));
    }

    #[test]
    fn types_and_time() {
        let mut b = Bench::new();
        let cast = b.add(Kind::Typecast);
        b.input(cast, 0, "number");
        assert_eq!(b.circuit.nodes[cast].outputs[0].ty, Ty::Number);
        b.input(cast, 1, "12");
        b.input(cast, 2, "");
        assert_eq!(*b.out(cast, 0), Value::Num(12.0));
        b.input(cast, 1, "abc");
        b.input(cast, 2, "");
        assert_eq!(*b.out(cast, 0), Value::Null);
        b.input(cast, 0, "list");
        assert_eq!(b.circuit.nodes[cast].outputs[0].ty, Ty::Any);

        let check = b.add(Kind::Typecheck);
        b.input(check, 1, "word");
        b.input(check, 2, "");
        assert_eq!(*b.out(check, 2), boolean(true), "a string");
        assert!(b.out(check, 0).truthy());
        b.input(check, 0, "organism");
        b.input(check, 2, "");
        assert_eq!(*b.out(check, 2), boolean(false));

        assert_eq!(
            timepiece(3725.0, "24-Hour", "Minutes"),
            ("01:02:05".into(), 2.0)
        );
        assert_eq!(
            timepiece(600.0, "12-Hour", "Hours"),
            ("12:10:00 AM".into(), 0.0)
        );
        assert_eq!(
            timepiece(14.0 * 3600.0, "12-Hour", "Seconds"),
            ("02:00:00 PM".into(), 0.0)
        );
        let clock = b.add(Kind::Timepiece);
        b.input(clock, 2, "");
        assert_eq!(*b.out(clock, 0), Value::Str("00:00:10".into()));
        assert_eq!(*b.out(clock, 1), Value::Num(0.0));
    }

    #[test]
    fn list_components() {
        let mut b = Bench::new();
        let concat = b.add(Kind::ConcatList);
        b.set(
            concat,
            0,
            Value::List(vec![Value::Num(1.0), Value::Str("b".into()), Value::Null]),
        );
        b.input(concat, 1, ", ");
        b.input(concat, 2, "");
        assert_eq!(*b.out(concat, 0), Value::Str("1, b, ".into()));

        let split = b.add(Kind::Split);
        b.input(split, 0, "a;b;;c");
        b.input(split, 1, ";");
        b.input(split, 2, "");
        assert_eq!(*b.out(split, 0), strs(&["a", "b", "", "c"]));

        let find = b.add(Kind::ListFind);
        b.input(find, 0, "string");
        b.set(find, 1, strs(&["x", "y"]));
        b.input(find, 2, "y");
        b.input(find, 3, "");
        assert_eq!(*b.out(find, 3), Value::Num(2.0));
        assert!(b.out(find, 0).truthy());
        b.input(find, 2, "z");
        b.input(find, 3, "");
        assert_eq!(*b.out(find, 3), Value::Num(0.0));
        assert!(b.out(find, 1).truthy());

        let format = b.add(Kind::Format);
        b.input(format, 0, "%2 and %1, %3%");
        b.set(format, 1, strs(&["a", "b"]));
        b.input(format, 2, "");
        assert_eq!(
            *b.out(format, 0),
            Value::Str("b and a, [BAD INDEX]%".into())
        );

        let each = b.add(Kind::Foreach);
        b.set(each, 1, strs(&["p", "q"]));
        b.input(each, 3, "");
        assert_eq!(*b.out(each, 0), Value::Str("p".into()));
        b.input(each, 2, "");
        assert_eq!(*b.out(each, 0), Value::Str("q".into()));
        assert_eq!(*b.out(each, 1), Value::Num(2.0));
        assert_eq!(*b.out(each, 3), Value::Null);
        b.input(each, 2, "");
        assert!(b.out(each, 3).truthy(), "finished");
        b.input(each, 3, "");
        assert_eq!(*b.out(each, 1), Value::Num(1.0), "reset");
    }

    #[test]
    fn variables_with_getters_and_setters() {
        let mut b = Bench::new();
        assert!(b.circuit.add_variable("count", "number", false, false));
        assert!(b.circuit.add_variable("  names ", "string", true, false));
        assert!(!b.circuit.add_variable("bad", "table", false, false));
        assert!(!b.circuit.add_variable("assoc", "string", false, true));
        assert_eq!(b.circuit.variables.len(), 2);
        assert_eq!(b.circuit.variables[1].name, "names");
        assert_eq!(b.circuit.variables_ui()[1].datatype, "string list");

        b.with(|c, ctx| c.add_setter_or_getter("count", false, (5.0, 6.0), ctx))
            .unwrap();
        b.with(|c, ctx| c.add_setter_or_getter("count", true, (0.0, 0.0), ctx))
            .unwrap();
        let (getter, setter) = (0, 1);
        assert_eq!(b.circuit.size, 0, "setters and getters take no space");
        assert_eq!(b.circuit.nodes[getter].outputs[0].ty, Ty::Number);
        assert_eq!(b.circuit.nodes[setter].inputs[1].ty, Ty::Number);
        assert_eq!(
            b.circuit.nodes[setter].inputs[0].options,
            ["count"],
            "lists are not set"
        );
        b.input(setter, 1, "42");
        assert_eq!(b.circuit.variables[0].value, Value::Num(42.0));
        assert_eq!(*b.out(getter, 0), Value::Num(42.0), "the getter listens");

        let add = b.add(Kind::ListAdd);
        assert_eq!(b.circuit.nodes[add].inputs[0].options, ["names"]);
        b.input(add, 0, "names");
        assert_eq!(b.circuit.nodes[add].inputs[1].ty, Ty::String);
        for name in ["a", "a", "b"] {
            b.input(add, 1, name);
            b.input(add, 3, "");
        }
        assert_eq!(
            b.circuit.variables[1].value,
            strs(&["a", "b"]),
            "no duplicates"
        );
        b.input(add, 2, "1");
        b.input(add, 1, "a");
        b.input(add, 3, "");
        let remove = b.add(Kind::ListRemove);
        b.input(remove, 0, "names");
        b.input(remove, 1, "a");
        b.input(remove, 2, "");
        assert_eq!(
            b.circuit.variables[1].value,
            strs(&["a", "b"]),
            "the last match goes"
        );
        let clear = b.add(Kind::ListClear);
        b.input(clear, 0, "names");
        b.input(clear, 1, "");
        assert_eq!(b.circuit.variables[1].value, Value::List(Vec::new()));

        assert!(b.circuit.remove_variable("names"));
        assert!(b.circuit.nodes[add].inputs[0].options.is_empty());
        for _ in 2..MAX_SETTERS_GETTERS {
            b.with(|c, ctx| c.add_setter_or_getter("count", false, (0.0, 0.0), ctx))
                .unwrap();
        }
        assert!(
            b.with(|c, ctx| c.add_setter_or_getter("count", false, (0.0, 0.0), ctx))
                .is_err()
        );
    }

    #[test]
    fn conversions_like_dm() {
        assert_eq!(text2num("12abc"), Some(12.0));
        assert_eq!(text2num(" -1.5e2x"), Some(-150.0));
        assert_eq!(text2num("abc"), None);
        assert_eq!(
            convert(&Ty::String, Value::Entity(Entity::PLACEHOLDER), &[]),
            Value::Str("entity".into())
        );
        let options = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(
            convert(&Ty::Option, Value::Str("zzz".into()), &options),
            Value::Str("a".into())
        );
        assert_eq!(
            convert(&Ty::List(Box::new(Ty::Number)), Value::Null, &[]),
            Value::List(Vec::new())
        );
    }
}
