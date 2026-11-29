//! The reflector's window data, shared by both halves: tgui `Reflector.tsx`. The server half is
//! `crate::reflectors`, the client view `crate::reflector_client`.

use serde::{Deserialize, Serialize};
use ss13_tgui::UiInterface;

/// tgui `Reflector`.
pub struct ReflectorUi;

impl UiInterface for ReflectorUi {
    const NAME: &'static str = "Reflector";
    type Data = ReflectorData;
    type StaticData = ();
}

/// `ui_data`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReflectorData {
    pub reflector_name: String,
    pub rotation_angle: f64,
}

/// `rotate`: `rotation_angle` is the new angle.
pub const ROTATE: &str = "rotate";
/// `calculate`: `rotation_angle` is added to the current angle.
pub const CALCULATE: &str = "calculate";
pub const ANGLE: &str = "rotation_angle";
/// The preset buttons: their text and angle, in the window's three columns.
pub const PRESETS: [[(&str, u16); 3]; 3] = [
    [("↖", 315), ("←", 270), ("↙", 225)],
    [("↑", 0), ("", 0), ("↓", 180)],
    [("↗", 45), ("→", 90), ("↘", 135)],
];
/// The `calculate` buttons.
pub const STEPS: [i16; 6] = [-5, -10, -15, 5, 10, 15];
