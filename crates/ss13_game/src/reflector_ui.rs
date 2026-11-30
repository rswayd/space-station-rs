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
/// The preset buttons in the window's three columns: icon, its `iconRotation` and the angle sent.
/// The empty middle one is the current-angle indicator.
pub const PRESETS: [[(&str, f32, u16); 3]; 3] = [
    [
        ("arrow-left", 45.0, 315),
        ("arrow-left", 0.0, 270),
        ("arrow-left", -45.0, 225),
    ],
    [("arrow-up", 0.0, 0), ("", 0.0, 0), ("arrow-down", 0.0, 180)],
    [
        ("arrow-right", -45.0, 45),
        ("arrow-right", 0.0, 90),
        ("arrow-right", 45.0, 135),
    ],
];
/// The `calculate` buttons: the left column, then the right one.
pub const STEPS: [i16; 6] = [-5, -10, -15, 5, 10, 15];
