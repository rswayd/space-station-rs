//! The reflector's window (client): tgui `Reflector.tsx`. The data is `crate::reflector_ui`, the
//! server half `crate::reflectors`.
// shortcut: the presets are text arrows in one column list and the angle is a number, not
// rotated Font Awesome icons in a 3×3 table (ui_kit buttons have no icon rotation); add with
// `iconRotation` in ui_kit.

use bevy::scene::EntityScene;
use ss13_tgui::client::{ActOnChange, AppTguiClientExt, ClientUi};
use ss13_ui_kit::ActParams;
use ss13_ui_kit::prelude::*;

use crate::reflector_ui::*;

pub struct ReflectorClientPlugin;

impl Plugin for ReflectorClientPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui_view::<ReflectorUi>();
    }
}

impl ClientUi for ReflectorUi {
    const WIDTH: f32 = 219.0;
    const HEIGHT: f32 = 200.0;

    fn content(_: &(), data: &ReflectorData) -> impl Scene {
        reflector_view(data)
    }
}

fn button(label: String, action: &str, angle: String) -> Box<dyn Scene> {
    let action = action.to_owned();
    let params = ActParams(vec![(ANGLE.to_owned(), angle)]);
    Box::new(bsn! {
        @Button { @content: label }
        Act(action)
        params
    })
}

fn reflector_view(d: &ReflectorData) -> impl Scene + use<> {
    let mut presets: Vec<Box<dyn Scene>> = Vec::new();
    for column in PRESETS {
        for (label, angle) in column {
            if label.is_empty() {
                presets.push(Box::new(
                    bsn! { Text({format!("{:.0}°", d.rotation_angle)}) },
                ));
            } else {
                presets.push(button(label.to_owned(), ROTATE, angle.to_string()));
            }
        }
    }
    let input = NumberInput {
        value: d.rotation_angle,
        min_value: 0.0,
        max_value: 359.0,
        step: 1.0,
        step_pixel_size: 1.0,
        unit: "degrees".to_owned(),
        tick_while_dragging: true,
        ..Default::default()
    };
    let on_change = ActOnChange {
        action: ROTATE.into(),
        param: ANGLE.into(),
    };
    let field: Box<dyn Scene> = Box::new(bsn! { Node { width: px(90) } input on_change });
    let steps: Vec<Box<dyn Scene>> = STEPS
        .into_iter()
        .map(|step| {
            let label = if step > 0 {
                format!("+{step}")
            } else {
                step.to_string()
            };
            button(label, CALCULATE, step.to_string())
        })
        .collect();
    bsn! {
        @WindowContent
        Children [
            @Section { @title: "Presets" }
            Children [ {presets} ]
            --
            @Section { @title: "Angle" }
            Children [
                @LabeledList
                Children [
                    @LabeledListItem { @label: "Set rotation" }
                    Children [ {EntityScene(field)} ]
                ]
                --
                {steps}
            ]
        ]
    }
}
