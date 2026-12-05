//! Client half of the antagonists: the `Uplink` window (tg `Uplink/index.tsx`, `GenericUplink`,
//! `PrimaryObjectiveMenu`), the `AntagInfoTraitor` and `AntagInfoBrother` panels, and the
//! headless `AntagHud`: the antag info action button at the top left (tg
//! `/datum/action/antag_info`, `round_end` on the HUD's `template` background) and the antag HUD
//! icon drawn over the own mob and the team mates the server lists (tg `antag_hud` and the team's
//! `has_antagonist` HUD: images only the antagonist's client gets).
//!
//! The uplink's search field (`useState('')` of `GenericUplink`) lists the items of every category
//! whose name holds the text, in compact rows; a category tab clears it.
// shortcut: no window themes (`syndicate`, `ntos`), until tgui themes land (ui/tgui.md).

use bevy::app::Propagate;
use bevy::picking::events::PointerClick;
use bevy::picking::pointer::PointerButton;
use bevy::scene::EntityScene;
use bevy::ui_widgets::Activate;
use ss13_net::client::{NetEntityMap, SendIntent};
use ss13_net::ui::client::UiMessageReceived;
use ss13_render::atlas::frame_rect;
use ss13_render::{IconAtlas, MapInsets, RenderSystems};
use ss13_shared::protocol::ClientIntent;
use ss13_shared::ui::UiServerMessage;
use ss13_shared::{ABOVE_LIGHTING_PLANE, Appearance, Dir, IconStateId, Overlay};
use ss13_tgui::client::{
    AppTguiClientExt, ClientUi, ClientWindow, SetLocal, UiLocalState, UiSprite, memo,
};
use ss13_tgui::{UiInterface, decode};
use ss13_ui_kit::prelude::*;
use ss13_ui_kit::theme::{Bold, FontPx, Italic};

use super::{
    AntagHudData, AntagHudUi, AntagInfoBrainwashedUi, AntagInfoBrotherUi, AntagInfoSpyUi,
    AntagInfoTraitorUi, BUY, BUY_RAW_TC, BrotherInfo, LOCK, OPEN_INFO, RENEGOTIATE_OBJECTIVES,
    SpyBountyRecord, SpyInfo, SpyUplinkData, SpyUplinkUi, TraitorInfo, UplinkData,
    UplinkItemRecord, UplinkStatic, UplinkUi,
};

/// One 32 px HUD tile at the map's zoom 2.
const TILE_PX: f32 = 64.0;
/// tg `get_action_buttons_icons` of the midnight style, and the antag info button's icon.
const BUTTON_BG: (&str, &str) = ("icons/hud/screen_midnight.dmi", "template");
const BUTTON_ICON: (&str, &str) = ("icons/hud/actions.dmi", "round_end");
/// `useState` keys of the uplink: the tab (`"0"` objectives, `"2"` market) and the category.
const TAB: &str = "tab";
const CATEGORY: &str = "category";
/// `useState` keys of the market: the search text, compact mode (`"1"` when on).
const SEARCH: &str = "search";
const COMPACT: &str = "compact";
/// Bumped when a category tab clears the search, so the search field is built anew.
const SEARCH_GEN: &str = "search_gen";
/// [`memo`] key of the search field (xor [`SEARCH_GEN`]): typing keeps the focused field.
const MEMO_SEARCH: u64 = 0x0a71_5ea2_0000_0000;

pub struct AntagClientPlugin;

impl Plugin for AntagClientPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui_view::<UplinkUi>()
            .register_ui_view::<AntagInfoTraitorUi>()
            .register_ui_view::<AntagInfoBrotherUi>()
            .register_ui_view::<AntagInfoBrainwashedUi>()
            .register_ui_view::<AntagInfoSpyUi>()
            .register_ui_view::<SpyUplinkUi>()
            .register_ui_headless::<AntagHudUi>()
            .init_resource::<AntagHud>()
            .add_observer(search_changed)
            .add_observer(clear_search)
            .add_systems(Startup, spawn_button)
            .add_systems(
                Update,
                (
                    receive_hud,
                    draw_button.run_if(resource_changed::<AntagHud>),
                    follow_map_insets.run_if(resource_changed::<MapInsets>),
                ),
            )
            .add_systems(PostUpdate, hud_overlay.before(RenderSystems));
    }
}

/// The server's antag HUD window and its last data; `window` is `None` for a non-antagonist.
#[derive(Resource, Default, Debug)]
pub struct AntagHud {
    pub window: Option<u32>,
    pub data: AntagHudData,
}

#[derive(Component)]
struct ButtonRoot;

#[derive(Component)]
struct InfoButton;

#[derive(Component)]
struct ButtonIcon;

fn spawn_button(mut commands: Commands) {
    let root = commands
        .spawn((
            ButtonRoot,
            Name::new("antag hud"),
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(0),
                bottom: px(0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .id();
    // tg `ui_action_palette`-adjacent first action slot, "WEST:6,NORTH:-6" at zoom 2.
    let button = commands
        .spawn((
            InfoButton,
            Name::new("antag info"),
            Node {
                position_type: PositionType::Absolute,
                width: px(TILE_PX),
                height: px(TILE_PX),
                left: px(12),
                top: px(12),
                ..default()
            },
            ImageNode::default(),
            Visibility::Hidden,
            ChildOf(root),
        ))
        .observe(click_button)
        .id();
    commands.spawn((
        ButtonIcon,
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        ImageNode::default(),
        Pickable::IGNORE,
        ChildOf(button),
    ));
}

/// On the market's search field.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct UplinkSearch;

/// On a category tab: activating it clears the search (`setSearchText('')`).
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct ClearsUplinkSearch;

/// `Input.onChange={setSearchText}`: the list re-renders on every edit.
fn search_changed(
    changed: On<InputChanged>,
    fields: Query<(), With<UplinkSearch>>,
    parents: Query<&ChildOf>,
    mut windows: Query<(&mut ClientWindow, &mut UiLocalState)>,
) {
    if !fields.contains(changed.entity) {
        return;
    }
    let Some(root) = parents
        .iter_ancestors(changed.entity)
        .find(|&e| windows.contains(e))
    else {
        return;
    };
    let Ok((mut window, mut local)) = windows.get_mut(root) else {
        return;
    };
    if local.get(SEARCH) != changed.value {
        local.set(SEARCH, &changed.value);
        window.mark_dirty();
    }
}

fn clear_search(
    activate: On<Activate>,
    tabs: Query<(), With<ClearsUplinkSearch>>,
    parents: Query<&ChildOf>,
    mut windows: Query<(&mut ClientWindow, &mut UiLocalState)>,
) {
    if !tabs.contains(activate.entity) {
        return;
    }
    let Some(root) = parents
        .iter_ancestors(activate.entity)
        .find(|&e| windows.contains(e))
    else {
        return;
    };
    let Ok((mut window, mut local)) = windows.get_mut(root) else {
        return;
    };
    if local.get(SEARCH).is_empty() {
        return;
    }
    let generation = local.get(SEARCH_GEN).parse::<u64>().unwrap_or(0) + 1;
    local.set(SEARCH, "");
    local.set(SEARCH_GEN, &generation.to_string());
    window.mark_dirty();
}

/// `GenericUplink` `items`: the selected category's, or, while searching, every item whose name
/// holds the text (any case).
fn shown_items<'a>(
    st: &'a UplinkStatic,
    category: &str,
    search: &str,
) -> Vec<&'a UplinkItemRecord> {
    let search = search.to_lowercase();
    st.items
        .iter()
        .filter(|i| {
            if search.is_empty() {
                i.category == category
            } else {
                i.name.to_lowercase().contains(&search)
            }
        })
        .collect()
}

fn click_button(
    click: On<PointerClick>,
    hud: Res<AntagHud>,
    mut intents: MessageWriter<SendIntent>,
) {
    if click.button != PointerButton::Primary {
        return;
    }
    if let Some(window) = hud.window {
        intents.write(SendIntent(ClientIntent::UiAct {
            window,
            action: OPEN_INFO.to_owned(),
            params: Vec::new(),
        }));
    }
}

fn receive_hud(mut received: MessageReader<UiMessageReceived>, mut hud: ResMut<AntagHud>) {
    for UiMessageReceived(message) in received.read() {
        let data = match message {
            UiServerMessage::Open {
                window,
                interface,
                data,
                ..
            } if interface == AntagHudUi::NAME => {
                hud.window = Some(*window);
                Some(data)
            }
            UiServerMessage::Update {
                window,
                data: Some(data),
                ..
            } if hud.window == Some(*window) => Some(data),
            UiServerMessage::Close { window } if hud.window == Some(*window) => {
                *hud = AntagHud::default();
                None
            }
            _ => None,
        };
        if let Some(data) = data.filter(|d| !d.is_empty()) {
            match decode::<AntagHudData>(data) {
                Ok(data) => hud.data = data,
                Err(e) => warn!("undecodable antag HUD data: {e}"),
            }
        }
    }
}

fn draw_button(
    hud: Res<AntagHud>,
    mut atlas: Option<ResMut<IconAtlas>>,
    mut buttons: Query<(&mut ImageNode, &mut Visibility), (With<InfoButton>, Without<ButtonIcon>)>,
    mut icons: Query<&mut ImageNode, With<ButtonIcon>>,
) {
    let mut image = |(dmi, state): (&str, &str)| {
        let atlas = atlas.as_deref_mut()?;
        let id = atlas.manifest.index().get(&(dmi, state)).copied()?;
        let (info, handle) = atlas.state(id)?;
        Some(ImageNode {
            image: handle,
            rect: frame_rect(info, Dir::South, 0),
            ..default()
        })
    };
    let (bg, icon) = match hud.window {
        Some(_) => (image(BUTTON_BG), image(BUTTON_ICON)),
        None => (None, None),
    };
    for (mut node, mut visibility) in &mut buttons {
        *visibility = if hud.window.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(bg) = &bg {
            *node = bg.clone();
        }
    }
    if let Some(icon) = icon {
        for mut node in &mut icons {
            *node = icon.clone();
        }
    }
}

fn follow_map_insets(insets: Res<MapInsets>, mut roots: Query<&mut Node, With<ButtonRoot>>) {
    for mut node in &mut roots {
        node.left = px(insets.left);
        node.right = px(insets.right);
    }
}

/// The antag HUD icon on the own mob and the listed team mates: an overlay above the lighting,
/// added again whenever a replicated appearance replaced it, and taken off when the server no
/// longer lists it (a deconversion). Cost: the overlay lists of the own mob and the team mates in
/// view (a few) per frame.
fn hud_overlay(
    hud: Res<AntagHud>,
    map: Res<NetEntityMap>,
    mut mobs: Query<&mut Appearance>,
    mut drawn: Local<Vec<(Entity, IconStateId)>>,
) {
    let mut wanted: Vec<(Entity, IconStateId)> = Vec::new();
    if let Some(icon) = hud.data.hud_icon {
        let mates = hud.data.team.iter().filter_map(|&id| map.get(id));
        wanted.extend(map.controlled().into_iter().chain(mates).map(|m| (m, icon)));
    }
    wanted.extend(
        hud.data
            .team_icons
            .iter()
            .filter_map(|&(id, icon)| Some((map.get(id)?, icon))),
    );
    for &(mob, icon) in drawn.iter() {
        if !wanted.contains(&(mob, icon))
            && let Ok(mut appearance) = mobs.get_mut(mob)
        {
            appearance
                .overlays
                .retain(|o| o.icon_state != icon || o.plane != Some(ABOVE_LIGHTING_PLANE));
        }
    }
    for &(mob, icon) in &wanted {
        let Ok(mut appearance) = mobs.get_mut(mob) else {
            continue;
        };
        if !appearance.overlays.iter().any(|o| o.icon_state == icon) {
            appearance.overlays.push(Overlay {
                plane: Some(ABOVE_LIGHTING_PLANE),
                dir: Some(Dir::South),
                ..Overlay::new(icon)
            });
        }
    }
    *drawn = wanted;
}

impl ClientUi for UplinkUi {
    const WIDTH: f32 = 700.0;
    const HEIGHT: f32 = 600.0;

    fn content(st: &UplinkStatic, data: &UplinkData) -> impl Scene {
        uplink_view(st, data, &UiLocalState::default())
    }

    fn content_local(st: &UplinkStatic, data: &UplinkData, local: &UiLocalState) -> impl Scene {
        uplink_view(st, data, local)
    }
}

fn uplink_view(st: &UplinkStatic, data: &UplinkData, local: &UiLocalState) -> impl Scene + use<> {
    let has_objectives = !data.primary_objectives.is_empty();
    let market = !has_objectives || local.get(TAB) == "2";
    let tabs = has_objectives.then(|| {
        EntityScene(bsn! {
            @StackItem { @grow: 1.0 }
            Children [
                @Tabs { @fluid: true }
                Children [
                    @TabsTab { @content: "Основные задачи", @icon: "star" }
                    TabsTab { selected: {!market} }
                    SetLocal { key: {TAB.to_owned()}, value: {"0".to_owned()}, rerender: true }
                    --
                    @TabsTab { @content: "Рынок", @icon: "store" }
                    TabsTab { selected: market }
                    SetLocal { key: {TAB.to_owned()}, value: {"2".to_owned()}, rerender: true }
                ]
            ]
        })
    });
    let lock = st.lockable.then(|| {
        EntityScene(bsn! {
            @StackItem
            Children [
                @ss13_ui_kit::Button { @content: "Закрыть", @icon: "lock" }
                ss13_ui_kit::Button { color: UiColor::Transparent }
                Act({LOCK.to_owned()})
            ]
        })
    });
    let body: Box<dyn SceneList> = if market {
        Box::new(EntityScene(market_view(st, data, local)))
    } else {
        Box::new(EntityScene(objectives_view(data)))
    };
    bsn! {
        @WindowContent
        Children [
            @Stack { @vertical: true, @fill: true }
            Children [
                @StackItem
                Children [
                    @Section { @fitted: true }
                    Children [
                        @Stack
                        Children [ {tabs} -- {lock} ]
                    ]
                ]
                --
                @StackItem { @grow: 1.0 }
                Node { min_height: px(0) }
                Children [ {body} ]
            ]
        ]
    }
}

/// `PrimaryObjectiveMenu`.
fn objectives_view(data: &UplinkData) -> impl Scene + use<> {
    let objectives: Vec<_> = data
        .primary_objectives
        .iter()
        .map(|(name, text)| {
            let (name, text) = (name.clone(), text.clone());
            bsn! {
                Node { flex_direction: FlexDirection::Column, margin: UiRect::bottom(px(8)) }
                Children [
                    Node { padding: UiRect::all(px(4)) }
                    BackgroundColor(Color::srgb(0.35, 0.05, 0.05))
                    Propagate::<Bold>(Bold(true))
                    Children [ Text(name) ]
                    --
                    Node { padding: UiRect::all(px(4)) }
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.4))
                    Children [ Text(text) ]
                ]
            }
        })
        .collect();
    let green = UiColor::Green.text().unwrap_or_default();
    // `can_renegotiate`: "Replace objectives with a custom one".
    let renegotiate = data.can_renegotiate.then(|| {
        EntityScene(bsn! {
            @ss13_ui_kit::Button {
                @content: "Заменить задачи на собственную",
                @icon: "pen",
            }
            Name("uplink: renegotiate")
            Act({RENEGOTIATE_OBJECTIVES.to_owned()})
        })
    });
    bsn! {
        @Section { @fill: true, @scrollable: true }
        Children [
            Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center }
            Children [
                Node { margin: UiRect::vertical(px(24)) }
                Propagate::<Bold>(Bold(true))
                Propagate::<FontPx>(FontPx(14.4))
                Propagate::<TextColor>(TextColor(green))
                Children [ Text("ПРИВЕТСТВУЕМ, АГЕНТ.") ]
                --
                Node { margin: UiRect::bottom(px(24)) }
                Propagate::<Bold>(Bold(true))
                Propagate::<FontPx>(FontPx(14.4))
                Children [ Text("Агент, это ваши основные задачи. Выполните их любой ценой.") ]
                --
                Node { flex_direction: FlexDirection::Column, width: percent(100) }
                Children [ {objectives} ]
                --
                Node Children [ {renegotiate} ]
                --
                Node { margin: UiRect::top(px(24)) }
                Propagate::<FontPx>(FontPx(9.6))
                Children [ Text("SyndOS Version 3.17") ]
                --
                Node
                Propagate::<FontPx>(FontPx(9.6))
                Propagate::<TextColor>(TextColor(green))
                Children [ Text("Безопасное соединение") ]
            ]
        ]
    }
}

/// `GenericUplink`: the currency and compact toggle, the search field, the category tabs and the
/// shown items.
fn market_view(st: &UplinkStatic, data: &UplinkData, local: &UiLocalState) -> impl Scene + use<> {
    let selected = match local.get(CATEGORY) {
        "" => st.categories.first().cloned().unwrap_or_default(),
        s => s.to_owned(),
    };
    let search = local.get(SEARCH).to_owned();
    let compact_on = local.get(COMPACT) == "1";
    let (compact_icon, compact_tip) = if compact_on {
        ("maximize", "Подробный")
    } else {
        ("minimize", "Компактный")
    };
    let compact_value = if compact_on { "" } else { "1" }.to_owned();
    let currency = format!("{} TC", data.telecrystals);
    let generation = local.get(SEARCH_GEN).parse::<u64>().unwrap_or(0);
    let search_value = search.clone();
    let search_bar = memo(MEMO_SEARCH ^ generation, move || {
        bsn! {
            Input {
                value: {search_value.clone()},
                placeholder: {"Search...".to_owned()},
                auto_focus: true,
                fluid: true,
            }
            UplinkSearch
            Name("uplink: search")
        }
    });
    let categories: Vec<_> = st
        .categories
        .iter()
        .map(|category| {
            let is_selected = *category == selected;
            let category = category.clone();
            bsn! {
                @TabsTab { @content: {category.clone()} }
                TabsTab { selected: is_selected }
                SetLocal { key: {CATEGORY.to_owned()}, value: category, rerender: true }
                ClearsUplinkSearch
            }
        })
        .collect();
    let compact = !search.is_empty() || compact_on;
    let items: Vec<_> = shown_items(st, &selected, &search)
        .into_iter()
        .map(|i| item_row(i, data, compact))
        .collect();
    let empty_text = if search.is_empty() {
        "В этой категории пусто."
    } else {
        "Нет результатов поиска."
    };
    let empty = items
        .is_empty()
        .then(|| EntityScene(bsn! { @NoticeBox Children [ Text(empty_text) ] }));
    bsn! {
        @Stack { @fill: true }
        Children [
            @StackItem
            Node { width: px(160) }
            Children [
                @Stack { @vertical: true, @fill: true }
                Children [
                    @StackItem
                    Children [
                        @Stack
                        Children [
                            @StackItem { @grow: 1.0 }
                            Children [
                                @ss13_ui_kit::Button { @content: currency, @fluid: true }
                                Propagate::<Bold>(Bold(true))
                                Name("uplink: telecrystals")
                                Act({BUY_RAW_TC.to_owned()})
                            ]
                            --
                            @StackItem
                            Children [
                                @ss13_ui_kit::Button { @icon: compact_icon, @tooltip: compact_tip }
                                Name("uplink: compact")
                                SetLocal { key: {COMPACT.to_owned()}, value: compact_value, rerender: true }
                            ]
                        ]
                    ]
                    --
                    @StackItem
                    Children [ {search_bar} ]
                    --
                    @StackItem { @grow: 1.0 }
                    Children [
                        @Tabs { @vertical: true, @fill: true }
                        Children [ {categories} ]
                    ]
                ]
            ]
            --
            @StackItem { @grow: 1.0 }
            Node { min_width: px(0) }
            Children [
                @Section { @fill: true, @scrollable: true }
                Children [ {empty} -- {items} ]
            ]
        ]
    }
}

/// `lock_other_purchases` notice of the item description (`Uplink/index.tsx`).
const LOCK_WARNING: &str = "Покупка этого предмета навсегда заблокирует возможность дальнейших покупок. К тому же, если вы купили любой другой предмет, то вы не сможете купить этот.";

/// `ItemList` entry: full mode — a 64 px icon, the name as the section title with the cost
/// button, the population lock and the description; compact mode — a 32 px icon, the name, the
/// description as an info tooltip and the cost button in one fitted row.
fn item_row(item: &UplinkItemRecord, data: &UplinkData, compact: bool) -> impl Scene + use<> {
    let disabled = !data.can_buy(item);
    let insufficient_population =
        data.joined_population != 0 && data.joined_population < item.population_minimum;
    let population_tooltip = format!(
        "This item is not cleared for operations performed against stations crewed by fewer than {} people.",
        item.population_minimum
    );
    // `cost_override_string || `${item.cost} ${currency}``.
    let cost = if item.cost_override.is_empty() {
        format!("{} TC", item.cost)
    } else {
        item.cost_override.clone()
    };
    let name = item.name.clone();
    let mut desc = item.desc.clone();
    let lock_notice = item.lock_other_purchases.then(|| {
        EntityScene(bsn! {
            @NoticeBox
            Children [ Text(LOCK_WARNING) ]
        })
    });
    let params = ActParams(vec![("path".to_owned(), item.id.clone())]);
    let button_name = Name::new(format!("buy: {}", item.name));
    let size = if compact { 32.0 } else { 64.0 };
    let icon = item.icon.map(move |i| {
        EntityScene(bsn! {
            Node { width: px(size), height: px(size) }
            UiSprite { icon_state: {Some(i.icon_state)}, color: {i.color} }
        })
    });
    let buy: Box<dyn SceneList> = Box::new(EntityScene(bsn! {
        @ss13_ui_kit::Button { @content: cost }
        ss13_ui_kit::Button { disabled: disabled }
        Act({BUY.to_owned()})
        params
        button_name
    }));
    let body: Box<dyn SceneList> = if compact {
        if item.lock_other_purchases {
            desc.push_str("\n\n");
            desc.push_str(LOCK_WARNING);
        }
        let name_tooltip = if insufficient_population {
            population_tooltip.clone()
        } else {
            Default::default()
        };
        let lock = insufficient_population.then(|| {
            EntityScene(
                bsn! { Node { margin: UiRect::right(px(8)) } Children [ @Icon { @name: "lock" } ] },
            )
        });
        let opacity = if insufficient_population { 0.5 } else { 1.0 };
        Box::new(EntityScene(bsn! {
            Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center }
            Children [
                Node { flex_grow: 1.0, min_width: px(0), overflow: Overflow::clip(), align_items: AlignItems::Center }
                Propagate::<Bold>(Bold(true))
                Propagate::<TextColor>(TextColor(Color::srgba(1.0, 1.0, 1.0, opacity)))
                Tooltip { content: name_tooltip }
                Children [ {lock} -- Node Children [ Text(name) ] ]
                --
                Node { margin: UiRect::horizontal(px(4)) }
                Tooltip { content: desc }
                Children [ @Icon { @name: "info-circle" } ]
                --
                Node { margin: UiRect::all(px(8)) }
                Children [ {buy} ]
            ]
        }))
    } else {
        let population = insufficient_population.then(|| {
            EntityScene(bsn! {
                Node { flex_direction: FlexDirection::Row }
                Propagate::<TextColor>(TextColor(Color::srgba(1.0, 1.0, 1.0, 0.5)))
                Children [
                    Node { margin: UiRect::right(px(6)) }
                    Children [ @Icon { @name: "lock" } ]
                    --
                    Node Children [ Text(population_tooltip) ]
                ]
            })
        });
        Box::new(EntityScene(bsn! {
            @Section { @title: {name.clone()}, @buttons: buy }
            Children [
                Node { flex_direction: FlexDirection::Column }
                Children [
                    Node Children [ {population} ]
                    --
                    Node
                    Propagate::<TextColor>(TextColor(Color::srgba(1.0, 1.0, 1.0, 0.75)))
                    Children [ Text(desc) ]
                    --
                    Node { margin: UiRect::top(px(6)) }
                    Children [ {lock_notice} ]
                ]
            ]
        }))
    };
    let row = bsn! {
        Node { flex_direction: FlexDirection::Row }
        Children [
            Node { width: px(size), height: px(size), margin: UiRect::right(px(6)), flex_shrink: 0.0 }
            Children [ {icon} ]
            --
            Node { flex_grow: 1.0, min_width: px(0) }
            Children [ {body} ]
        ]
    };
    let gap = if compact { 4.0 } else { 8.0 };
    bsn! {
        Node { margin: UiRect::bottom(px(gap)) }
        Children [
            @Section { @fitted: compact }
            Children [ {row} ]
        ]
    }
}

impl ClientUi for AntagInfoTraitorUi {
    const WIDTH: f32 = 620.0;
    const HEIGHT: f32 = 580.0;

    fn content(info: &TraitorInfo, _: &()) -> impl Scene {
        let intro = info.intro.clone();
        let mut lines: Vec<String> = info
            .objectives
            .iter()
            .map(|o| format!("#{}: {}", o.count, o.explanation))
            .collect();
        if lines.is_empty() {
            lines.push("Ни одной!".to_owned());
        }
        let objectives: Vec<_> = lines
            .into_iter()
            .map(|line| bsn! { Node Children [ Text(line) ] })
            .collect();
        let yellow = Color::srgb(1.0, 1.0, 0.0);
        let lightblue = Color::srgb(0.68, 0.85, 0.9);
        let (allies, goal) = (info.allies.clone(), info.goal.clone());
        let uplink = info.given_uplink.then(|| {
            let intro = info.uplink_intro.clone();
            let code = info
                .code
                .as_ref()
                .map(|c| format!("Код: {c}"))
                .unwrap_or_default();
            let unlock = info.uplink_unlock_info.clone();
            // `failsafe_code` in `badstyle` (red).
            let failsafe = info.failsafe_code.as_ref().map(|f| {
                let text = format!("Запасной код: {f}");
                EntityScene(bsn! {
                    Node
                    Propagate::<TextColor>(TextColor(Color::srgb(1.0, 0.3, 0.3)))
                    Name("traitor info: failsafe")
                    Children [ Text(text) ]
                })
            });
            EntityScene(bsn! {
                @StackItem
                Children [
                    @Section { @title: "Аплинк" }
                    Children [
                        Node { flex_direction: FlexDirection::Column }
                        Propagate::<Bold>(Bold(true))
                        Children [
                            Node Children [ Text(intro) ]
                            --
                            Node
                            Propagate::<TextColor>(TextColor(lightblue))
                            Name("traitor info: code")
                            Children [ Text(code) ]
                            --
                            Node Children [ {failsafe} ]
                            --
                            Node { margin: UiRect::top(px(6)) }
                            Children [ Text(unlock) ]
                        ]
                    ]
                ]
            })
        });
        let codewords: Box<dyn SceneList> = if info.has_codewords {
            let (phrases, responses) = (info.phrases.clone(), info.responses.clone());
            let blue = Color::hsl(224.1, 1.0, 0.565);
            let red = Color::hsl(0.0, 1.0, 0.5);
            Box::new(EntityScene(bsn! {
                Node { column_gap: px(8) }
                Children [
                    Node { flex_grow: 1.0, flex_basis: px(0), flex_direction: FlexDirection::Column }
                    Children [
                        Node Children [ Text("Ваш наниматель предоставил вам кодовые слова для идентификации других агентов. Используйте слова во время обычных разговора, если считаете, что говорите с агентом. Но будьте осторожны, так как каждый может быть потенциальным противником.") ]
                        --
                        Node
                        Propagate::<TextColor>(TextColor(Color::srgb(1.0, 0.3, 0.3)))
                        Children [ Text("Вы запомнили кодовые слова, позволяющие распозновать их, когда вы их услышите.") ]
                    ]
                    --
                    Node { flex_grow: 1.0, flex_basis: px(0), flex_direction: FlexDirection::Column }
                    Children [
                        Node Children [ Text("Кодовые фразы:") ]
                        --
                        Node
                        Propagate::<Bold>(Bold(true))
                        Propagate::<TextColor>(TextColor(blue))
                        Name("traitor info: phrases")
                        Children [ Text(phrases) ]
                        --
                        Node Children [ Text("Кодовые ответы:") ]
                        --
                        Node
                        Propagate::<Bold>(Bold(true))
                        Propagate::<TextColor>(TextColor(red))
                        Name("traitor info: responses")
                        Children [ Text(responses) ]
                    ]
                ]
            }))
        } else {
            Box::new(EntityScene(bsn! {
                Node Children [ Text("Вам не были предоставлены кодовые слова. Вы должны использовать альтернативные способы поиска потенциальных союзников. Но будьте осторожны, так как каждый может быть потенциальным противником.") ]
            }))
        };
        bsn! {
            @WindowContent
            Children [
                @Stack { @vertical: true, @fill: true }
                Children [
                    @StackItem { @grow: 1.0 }
                    Children [
                        @Stack { @fill: true }
                        Children [
                            @StackItem
                            Node { width: percent(70) }
                            Children [
                                @Section { @title: "Введение", @fill: true, @scrollable: true }
                                Children [
                                    Node { margin: UiRect::bottom(px(8)) }
                                    Propagate::<FontPx>(FontPx(25.0))
                                    Children [ Text(intro) ]
                                    --
                                    Node Propagate::<Bold>(Bold(true))
                                    Children [ Text("Ваши текущие задачи:") ]
                                    --
                                    Node { flex_direction: FlexDirection::Column }
                                    Children [ {objectives} ]
                                ]
                            ]
                            --
                            @StackItem
                            Node { width: percent(30) }
                            Children [
                                @Section { @title: "Наниматель", @fill: true, @scrollable: true }
                                Children [
                                    Node
                                    Propagate::<Bold>(Bold(true))
                                    Propagate::<TextColor>(TextColor(yellow))
                                    Children [ Text("Ваши обязанности:") ]
                                    --
                                    Node { margin: UiRect::bottom(px(8)) }
                                    Children [ Text(allies) ]
                                    --
                                    Node
                                    Propagate::<Bold>(Bold(true))
                                    Propagate::<TextColor>(TextColor(lightblue))
                                    Children [ Text("От нанимателя:") ]
                                    --
                                    Node Children [ Text(goal) ]
                                ]
                            ]
                        ]
                    ]
                    --
                    {uplink}
                    --
                    @StackItem
                    Children [
                        @Section { @title: "Кодовые слова" }
                        Children [ {codewords} ]
                    ]
                ]
            ]
        }
    }
}

/// tg `AntagInfoBrother.tsx`: "You are the {antag_name}!" and `ObjectivePrintout`.
impl ClientUi for AntagInfoBrotherUi {
    const WIDTH: f32 = 620.0;
    const HEIGHT: f32 = 250.0;

    fn content(info: &BrotherInfo, _: &()) -> impl Scene {
        let title = format!("You are the {}!", info.antag_name);
        let mut lines: Vec<String> = info
            .objectives
            .iter()
            .map(|o| format!("#{}: {}", o.count, o.explanation))
            .collect();
        if lines.is_empty() {
            lines.push("Ни одной!".to_owned());
        }
        let objectives: Vec<_> = lines
            .into_iter()
            .map(|line| bsn! { Node Children [ Text(line) ] })
            .collect();
        let red = UiColor::Red.text().unwrap_or_default();
        bsn! {
            @WindowContent
            Children [
                @Section { @fill: true, @scrollable: true }
                Children [
                    Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                    Children [
                        Node
                        Propagate::<FontPx>(FontPx(20.0))
                        Propagate::<TextColor>(TextColor(red))
                        Name("brother info: title")
                        Children [ Text(title) ]
                        --
                        Node Propagate::<Bold>(Bold(true))
                        Children [ Text("Ваши текущие задачи:") ]
                        --
                        Node { flex_direction: FlexDirection::Column }
                        Children [ {objectives} ]
                    ]
                ]
            ]
        }
    }
}

// shortcut: drawn like the generic panel (title and objectives), without tg's purple
// `abductor` theme and its "This Directive must be followed." lines.
impl ClientUi for AntagInfoBrainwashedUi {
    const WIDTH: f32 = crate::antag::cult::AntagInfoGenericUi::WIDTH;
    const HEIGHT: f32 = crate::antag::cult::AntagInfoGenericUi::HEIGHT;

    fn content(info: &BrotherInfo, data: &()) -> impl Scene {
        crate::antag::cult::AntagInfoGenericUi::content(info, data)
    }
}

/// tg `AntagInfoSpy.tsx`: where the uplink is, how it works, the objectives.
// shortcut: without the `ntos_darkmode` theme and the "Make Your Own Plan" button.
impl ClientUi for AntagInfoSpyUi {
    const WIDTH: f32 = 380.0;
    const HEIGHT: f32 = 450.0;

    fn content(info: &SpyInfo, _: &()) -> impl Scene {
        let name = if info.antag_name.is_empty() {
            "Шпион".to_owned()
        } else {
            info.antag_name.clone()
        };
        let title = format!("Вы {name}.");
        let location = info
            .uplink_location
            .clone()
            .unwrap_or_else(|| "что-то".to_owned());
        let intro = format!(
            "Вы были оснащены специальным аплинком, замаскированным под {location}, который \
             поможет вам красть вещи со станции."
        );
        let mut lines: Vec<String> = info
            .objectives
            .iter()
            .map(|o| format!("#{}: {}", o.count, o.explanation))
            .collect();
        if lines.is_empty() {
            lines.push("Ни одной!".to_owned());
        }
        let objectives: Vec<_> = lines
            .into_iter()
            .map(|line| bsn! { Node Children [ Text(line) ] })
            .collect();
        let green = Color::srgb(0.125, 0.69, 0.26);
        let red = Color::srgb(0.88, 0.24, 0.24);
        bsn! {
            @WindowContent
            Children [
                @Section { @title: {title}, @fill: true, @scrollable: true }
                Children [
                    Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                    Children [
                        Node Propagate::<FontPx>(FontPx(14.4)) Children [ Text(intro) ]
                        --
                        Node
                        Propagate::<TextColor>(TextColor(green))
                        Children [ Text("Используйте в руке чтобы включить аплинк, и ПКМ по вещам-целям, чтобы их украсть.") ]
                        --
                        Node Children [ Text("Вы можете быть не одни: на станции могут находиться другие шпионы.") ]
                        --
                        Node Children [ Text("Работайте вместе, или против них: Выбор за вами, но") ]
                        --
                        Node
                        Propagate::<TextColor>(TextColor(red))
                        Children [ Text("вы не сможете получить награду дважды.") ]
                        --
                        Node Propagate::<Bold>(Bold(true))
                        Children [ Text("Ваша миссия, если вы решите ее принять:") ]
                        --
                        Node { flex_direction: FlexDirection::Column }
                        Name("spy info: objectives")
                        Children [ {objectives} ]
                    ]
                ]
            ]
        }
    }
}

/// `format_deciseconds`: "mm:ss".
pub fn format_deciseconds(deciseconds: u32) -> String {
    let seconds = deciseconds / 10;
    let minutes = seconds / 60;
    format!("{:02}:{:02}", minutes % 60, seconds % 60)
}

/// tg `SpyUplink.tsx`: the bounties with their reward, dimmed when stolen or out of reach.
// shortcut: without the `ntos_darkmode` theme and the dimmer's icon; the dimmer is a line.
impl ClientUi for SpyUplinkUi {
    const WIDTH: f32 = 450.0;
    const HEIGHT: f32 = 615.0;

    fn content(_: &(), data: &SpyUplinkData) -> impl Scene {
        let timer = format!(
            "Время до обновления: {}",
            format_deciseconds(data.time_left)
        );
        let bounties: Vec<_> = data.bounties.iter().map(bounty_view).collect();
        bsn! {
            @WindowContent
            Children [
                @Section { @title: "Шпионские заказы", @fill: true, @scrollable: true }
                Children [
                    Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                    Children [
                        Node Name("spy uplink: timer") Children [ Text(timer) ]
                        --
                        Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                        Children [ {bounties} ]
                    ]
                ]
            ]
        }
    }
}

fn bounty_view(bounty: &SpyBountyRecord) -> impl Scene + use<> {
    let color = match bounty.difficulty.to_lowercase().as_str() {
        "easy" => UiColor::Good,
        "medium" => UiColor::Average,
        _ => UiColor::Bad,
    }
    .text()
    .unwrap_or_default();
    let dimmer = if bounty.claimed {
        Some(("Украдено!", UiColor::Bad))
    } else if !bounty.can_claim {
        Some((
            "Ваши наниматели считают, что вы неспособны завершить это.",
            UiColor::Average,
        ))
    } else {
        None
    };
    let dimmer = dimmer.map(|(text, c)| {
        let c = c.text().unwrap_or_default();
        EntityScene(bsn! {
            Node
            Propagate::<TextColor>(TextColor(c))
            Propagate::<Italic>(Italic(true))
            Children [ Text(text) ]
        })
    });
    let name = ss13_shared::capitalize(&bounty.name);
    let help = bounty.help.clone();
    let reward = format!("Награда: {}", bounty.reward);
    bsn! {
        Node { flex_direction: FlexDirection::Column, padding: UiRect::all(px(4)) }
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.25))
        Children [
            Node Children [ {dimmer} ]
            --
            Node Propagate::<TextColor>(TextColor(color)) Children [ Text(name) ]
            --
            Node { padding: UiRect::left(px(8)) }
            Propagate::<Italic>(Italic(true))
            Children [ Text(help) ]
            --
            Node Propagate::<Italic>(Italic(true)) Children [ Text(reward) ]
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_lists_matching_names_of_every_category() {
        let item = |name: &str, category: &str| UplinkItemRecord {
            id: name.into(),
            name: name.into(),
            desc: "pistol".into(),
            category: category.into(),
            limited_stock: -1,
            ..Default::default()
        };
        let st = UplinkStatic {
            categories: vec!["A".into(), "B".into()],
            items: vec![
                item("Emag", "A"),
                item("C-4", "B"),
                item("Energy Sword", "B"),
            ],
            lockable: true,
        };
        let names = |found: Vec<&UplinkItemRecord>| -> Vec<String> {
            found.into_iter().map(|i| i.name.clone()).collect()
        };
        assert_eq!(names(shown_items(&st, "B", "")), ["C-4", "Energy Sword"]);
        // Any category, by name only, any case.
        assert_eq!(names(shown_items(&st, "B", "e")), ["Emag", "Energy Sword"]);
        assert!(shown_items(&st, "A", "pistol").is_empty());
    }
}
