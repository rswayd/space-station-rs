//! The reflector's window (client): tgui `Reflector.tsx`. The data is `crate::reflector_ui`, the
//! server half `crate::reflectors`.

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

fn preset(icon: &str, rotation: f32, angle: u16) -> Box<dyn Scene> {
    let icon = icon.to_owned();
    let params = ActParams(vec![(ANGLE.to_owned(), angle.to_string())]);
    Box::new(bsn! {
        @Button { @icon: icon, @icon_rotation: rotation }
        Act({ROTATE.to_owned()})
        params
        Node { margin: UiRect::bottom(unit(1.0)) }
    })
}

fn step(value: i16) -> Box<dyn Scene> {
    let (icon, right, content) = if value > 0 {
        ("redo-alt", true, format!("+{value}"))
    } else {
        ("undo-alt", false, value.to_string())
    };
    let params = ActParams(vec![(ANGLE.to_owned(), value.to_string())]);
    Box::new(bsn! {
        @Button { @icon: icon, @icon_right: right, @content: content, @fluid: true }
        Act({CALCULATE.to_owned()})
        params
        Node { margin: UiRect::bottom(unit(1.0)) }
    })
}

fn reflector_view(d: &ReflectorData) -> impl Scene + use<> {
    let columns: Vec<Box<dyn Scene>> = PRESETS
        .into_iter()
        .map(|column| {
            let cells: Vec<Box<dyn Scene>> = column
                .into_iter()
                .map(|(icon, rotation, angle)| {
                    if icon.is_empty() {
                        let current = d.rotation_angle as f32;
                        Box::new(bsn! {
                            Node { padding: UiRect::horizontal(unit(0.75)), margin: UiRect::bottom(unit(1.0)) }
                            Children [
                                @Icon { @name: "angle-double-up", @size: 1.66, @rotation: current }
                            ]
                        }) as Box<dyn Scene>
                    } else {
                        preset(icon, rotation, angle)
                    }
                })
                .collect();
            Box::new(bsn! {
                Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center }
                Children [ {cells} ]
            }) as Box<dyn Scene>
        })
        .collect();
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
    let field: Box<dyn Scene> = Box::new(bsn! { input on_change });
    let (left, right) = STEPS.split_at(3);
    let left: Vec<Box<dyn Scene>> = left.iter().map(|v| step(*v)).collect();
    let right: Vec<Box<dyn Scene>> = right.iter().map(|v| step(*v)).collect();
    let label_color = TextColor(UiColor::Label.base());
    bsn! {
        @WindowContent
        Children [
            @Stack
            Children [
                @StackItem
                Children [
                    @Section { @title: "Presets", @fill: true }
                    Children [
                        Node {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::Center,
                            margin: UiRect::top(unit(3.5)),
                        }
                        Children [ {columns} ]
                    ]
                ]
                --
                @Section { @title: "Angle", @fill: true }
                Children [
                    // `LabeledControls.Item`: the control centered, its label under it.
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        margin: UiRect::left(half_unit(1.0)),
                    }
                    Children [
                        {EntityScene(field)}
                        --
                        Text("Set rotation") label_color
                    ]
                    --
                    @Stack { @fill: true }
                    Children [
                        @Stack { @vertical: true, @fill: true }
                        Children [ {left} ]
                        --
                        @Stack { @vertical: true }
                        Children [ {right} ]
                    ]
                ]
            ]
        ]
    }
}
