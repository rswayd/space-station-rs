//! Client half of the wizard: the `Spellbook` window (`Spellbook/index.tsx`,
//! `SpellTabDisplay.tsx`, `SearchSpells.tsx`, `Loadouts.tsx`, `Randomize.tsx`): the categories
//! as tabs, each entry with its cost, cooldown, whether it needs the robes, its description and
//! the buy (and refund) button; the search, the loadouts and the randomizing pages (their buttons
//! ask for a confirmation, `Button.Confirm`); the points left below. The `AntagInfoWizard`,
//! `AntagInfoDemon` and `ApprenticeContract` windows.
// shortcut: no `wizard`/`syndicate` themes, enscribed owner's name or two-page layout (the
// categories are vertical tabs, which also stand for the table of contents); the search filters
// when its button is pressed (a re-render on every keystroke would drop the field's focus); the
// contract shows no school pictures (`icons/ui/contracts/*.png`: tgui image assets are not
// imported).

use bevy::app::Propagate;
use bevy::scene::EntityScene;
use ss13_tgui::client::{AppTguiClientExt, ClientUi, LocalOnInput, SetLocal, UiLocalState};
use ss13_ui_kit::ActParams;
use ss13_ui_kit::prelude::*;
use ss13_ui_kit::theme::{Bold, FontPx, Italic};

use super::{
    APPRENTICE_SCHOOLS, AntagInfoDemonUi, AntagInfoWizardUi, ApprenticeContractUi, BUY,
    CHANGE_OBJECTIVES, DemonInfo, LoadoutInfo, PURCHASE, PURCHASE_LOADOUT, RANDOMIZE, REFUND,
    SEMIRANDOMIZE, SpellbookData, SpellbookEntry, SpellbookStatic, SpellbookUi, WizardInfo,
    WizardRitualInfo,
};
use crate::antag::ObjectiveInfo;

/// `useState` keys: the shown page, the search text, the button waiting for its confirmation.
const TAB: &str = "category";
const SEARCH: &str = "search";
const CONFIRM: &str = "confirm";
/// The pages that are no category.
const SEARCH_TAB: &str = "search";
const LOADOUTS_TAB: &str = "loadouts";
const RANDOM_TAB: &str = "random";
/// `initial(uses)`: the loadout and randomize pages need every point.
const FULL_POINTS: u32 = 10;

type Page = Vec<Box<dyn Scene>>;

pub struct WizardClientPlugin;

impl Plugin for WizardClientPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui_view::<SpellbookUi>()
            .register_ui_view::<AntagInfoWizardUi>()
            .register_ui_view::<AntagInfoDemonUi>()
            .register_ui_view::<ApprenticeContractUi>();
    }
}

impl ClientUi for SpellbookUi {
    const WIDTH: f32 = 950.0;
    const HEIGHT: f32 = 540.0;

    fn content(st: &SpellbookStatic, data: &SpellbookData) -> impl Scene {
        book_view(st, data, &UiLocalState::default())
    }

    fn content_local(
        st: &SpellbookStatic,
        data: &SpellbookData,
        local: &UiLocalState,
    ) -> impl Scene {
        book_view(st, data, local)
    }
}

fn boxed(scene: impl Scene + 'static) -> Box<dyn Scene> {
    Box::new(scene)
}

fn text_line(text: String) -> impl Scene + use<> {
    bsn! { Node Children [ Text(text) ] }
}

fn tab(label: String, key: String, selected: bool) -> impl Scene + use<> {
    bsn! {
        @TabsTab { @content: label }
        TabsTab { selected: selected }
        SetLocal { key: {TAB.to_owned()}, value: key, rerender: true }
    }
}

fn book_view(
    st: &SpellbookStatic,
    data: &SpellbookData,
    local: &UiLocalState,
) -> impl Scene + use<> {
    let shown = local.get(TAB).to_owned();
    let page = match shown.as_str() {
        SEARCH_TAB | LOADOUTS_TAB | RANDOM_TAB => shown.clone(),
        _ => shown
            .parse::<usize>()
            .ok()
            .filter(|&i| i < st.categories.len())
            .unwrap_or(0)
            .to_string(),
    };
    let mut tabs: Vec<_> = st
        .categories
        .iter()
        .enumerate()
        .map(|(i, c)| tab(c.clone(), i.to_string(), page == i.to_string()))
        .collect();
    for (key, label) in [
        (SEARCH_TAB, "Поиск"),
        (LOADOUTS_TAB, "Комплекты"),
        (RANDOM_TAB, "Случайно"),
    ] {
        tabs.push(tab(label.to_owned(), key.to_owned(), page == key));
    }
    let (title, body): (String, Page) = match page.as_str() {
        SEARCH_TAB => ("Поиск".to_owned(), search_page(st, data, local)),
        LOADOUTS_TAB => ("Комплекты".to_owned(), loadouts_page(st, data, local)),
        RANDOM_TAB => ("Случайно".to_owned(), random_page(st, data, local)),
        _ => {
            let category = page
                .parse::<usize>()
                .ok()
                .and_then(|i| st.categories.get(i))
                .cloned()
                .unwrap_or_default();
            let rows = st
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.category == category)
                .map(|(i, e)| boxed(entry_view(i, e, data)))
                .collect();
            (category, rows)
        }
    };
    let points = format!("Осталось очков: {}", data.points);
    bsn! {
        @WindowContent
        Children [
            @Stack { @vertical: true, @fill: true }
            Children [
                @StackItem { @grow: 1.0 }
                Node { min_height: px(0) }
                Children [
                    @Stack { @fill: true }
                    Children [
                        @StackItem
                        Node { width: px(160), flex_shrink: 0.0 }
                        Children [
                            @Tabs { @vertical: true, @fluid: true }
                            Children [ {tabs} ]
                        ]
                        --
                        @StackItem { @grow: 1.0 }
                        Node { min_width: px(0) }
                        Children [
                            @Section { @title: title, @fill: true, @scrollable: true }
                            Children [
                                Node { flex_direction: FlexDirection::Column, row_gap: px(10) }
                                Children [ {body} ]
                            ]
                        ]
                    ]
                ]
                --
                @StackItem
                Children [
                    @Section
                    Children [
                        Node Name("spellbook: points") Propagate::<Bold>(Bold(true))
                        Children [ Text(points) ]
                    ]
                ]
            ]
        ]
    }
}

/// `SearchSpells`: the entries whose name, description or category contain the text;
/// `robeless` lists the ones that need no robes.
pub fn search(entries: &[SpellbookEntry], text: &str) -> Vec<usize> {
    let text = text.to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if text == "robeless" {
                !e.requires_wizard_garb
            } else {
                e.name.to_lowercase().contains(&text)
                    || e.desc.to_lowercase().contains(&text)
                    || e.category.to_lowercase().contains(&text)
            }
        })
        .map(|(i, _)| i)
        .collect()
}

fn search_page(st: &SpellbookStatic, data: &SpellbookData, local: &UiLocalState) -> Page {
    let text = local.get(SEARCH).to_owned();
    let placeholder = "Поиск...".to_owned();
    let value = text.clone();
    let mut page: Page = vec![boxed(bsn! {
        Node { flex_direction: FlexDirection::Row, column_gap: px(6) }
        Children [
            Node { flex_grow: 1.0 }
            Input { value: value, placeholder: placeholder, fluid: true }
            LocalOnInput({SEARCH.to_owned()})
            Name("spellbook: search")
            --
            @ss13_ui_kit::Button { @content: "Искать", @icon: "search" }
            Name("spellbook: search button")
            SetLocal { key: {TAB.to_owned()}, value: {SEARCH_TAB.to_owned()}, rerender: true }
        ]
    })];
    let found = search(&st.entries, &text);
    if found.is_empty() {
        page.push(boxed(bsn! {
            @NoticeBox Children [ Text("Заклинания не найдены!") ]
        }));
        let grey = UiColor::LightGrey.text().unwrap_or_default();
        page.push(boxed(bsn! {
            Node
            Propagate::<Italic>(Italic(true))
            Propagate::<TextColor>(TextColor(grey))
            Children [ Text("Совет по поиску: Поиск по запросу «robeless» покажет вам только те заклинания, которые не требуют облачения волшебника!") ]
        }));
    } else {
        for i in found {
            page.push(boxed(entry_view(i, &st.entries[i], data)));
        }
    }
    page
}

/// tg `Button.Confirm`: the first click asks (`confirm` local state), the second acts.
fn confirm_button(
    key: &str,
    label: &str,
    icon: &str,
    act: &str,
    params: ActParams,
    disabled: bool,
    local: &UiLocalState,
) -> Box<dyn Scene> {
    let name = Name::new(format!("spellbook: {key}"));
    if local.get(CONFIRM) == key {
        let act = act.to_owned();
        boxed(bsn! {
            @ss13_ui_kit::Button { @content: "Подтвердить?", @icon: "check" }
            ss13_ui_kit::Button { color: UiColor::Good, disabled: disabled }
            Act({act})
            params
            name
            SetLocal { key: {CONFIRM.to_owned()}, value: {String::new()}, rerender: true }
        })
    } else {
        let (label, icon, key) = (label.to_owned(), icon.to_owned(), key.to_owned());
        boxed(bsn! {
            @ss13_ui_kit::Button { @content: label, @icon: icon }
            ss13_ui_kit::Button { disabled: disabled }
            name
            SetLocal { key: {CONFIRM.to_owned()}, value: key, rerender: true }
        })
    }
}

/// `PointLocked`.
fn locked() -> Box<dyn Scene> {
    let purple = UiColor::Purple.text().unwrap_or_default();
    boxed(bsn! {
        Node
        Propagate::<FontPx>(FontPx(18.0))
        Propagate::<TextColor>(TextColor(purple))
        Name("spellbook: locked")
        Children [ Text("У вас недостаточно очков для использования этой страницы.") ]
    })
}

fn loadouts_page(st: &SpellbookStatic, data: &SpellbookData, local: &UiLocalState) -> Page {
    let full = data.points >= FULL_POINTS;
    let mut page: Page = Vec::new();
    if !full {
        page.push(locked());
    }
    page.push(boxed(text_line(
        "Федерация Волшебников признаёт, что иногда выбор труден. Здесь вы можете выбрать \
         одобренные комплекты волшебника."
            .to_owned(),
    )));
    for loadout in &st.loadouts {
        page.push(loadout_view(loadout, full, local));
    }
    page
}

fn loadout_view(l: &LoadoutInfo, full: bool, local: &UiLocalState) -> Box<dyn Scene> {
    let title = l.name.clone();
    let blurb = l.blurb.clone();
    let author = format!("Добавлено {}.", l.author);
    let button = confirm_button(
        &l.id,
        "Приобрести набор",
        &l.icon,
        PURCHASE_LOADOUT,
        ActParams(vec![("id".into(), l.id.clone())]),
        !full,
        local,
    );
    let violet = UiColor::Violet.text().unwrap_or_default();
    boxed(bsn! {
        @Section { @title: title }
        Children [
            Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
            Children [
                Node Children [ Text(blurb) ]
                --
                Node Children [ {EntityScene(button)} ]
                --
                Node Propagate::<TextColor>(TextColor(violet)) Children [ Text(author) ]
            ]
        ]
    })
}

fn random_page(st: &SpellbookStatic, data: &SpellbookData, local: &UiLocalState) -> Page {
    let full = data.points >= FULL_POINTS;
    let mut page: Page = Vec::new();
    if !full {
        page.push(locked());
    }
    page.push(boxed(text_line(format!(
        "Частичная рандомизация гарантирует получение хотя бы некоторой мобильности и \
         смертоносности. Гарантировано получение заклинаний на {} очков.",
        st.semi_random_bonus
    ))));
    page.push(confirm_button(
        SEMIRANDOMIZE,
        "Частичная рандомизация",
        "dice-three",
        SEMIRANDOMIZE,
        ActParams(Vec::new()),
        !full,
        local,
    ));
    page.push(boxed(text_line(format!(
        "Полная рандомизация даст что угодно. И назад дороги нет! Гарантировано получение \
         заклинаний на {} очков.",
        st.full_random_bonus
    ))));
    page.push(confirm_button(
        RANDOMIZE,
        "Полная рандомизация",
        "dice",
        RANDOMIZE,
        ActParams(Vec::new()),
        !full,
        local,
    ));
    page
}

/// `SpellTabDisplay`'s entry: name, cost and cooldown, description, the buttons.
fn entry_view(i: usize, entry: &SpellbookEntry, data: &SpellbookData) -> impl Scene + use<> {
    let times = data.times.get(i).copied().unwrap_or(0);
    let can_buy = data.can_buy(i, entry);
    let cooldown = data
        .cooldowns
        .get(i)
        .copied()
        .flatten()
        .map(|c| format!("Перезарядка: {c} с"));
    let garb = entry
        .requires_wizard_garb
        .then(|| "Требуется мантия".to_owned());
    let meta = [Some(format!("Стоимость: {}", entry.cost)), cooldown, garb]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" | ");
    let name = entry.name.clone();
    let desc = entry.desc.clone();
    let buyword = entry.buyword.clone();
    let buy_params = ActParams(vec![("spellref".into(), entry.id.clone())]);
    let button_name = Name::new(format!("spellbook: {}", entry.id));
    let refund = (entry.refundable && times > 0).then(|| {
        let params = ActParams(vec![("spellref".into(), entry.id.clone())]);
        EntityScene(bsn! {
            @ss13_ui_kit::Button { @content: "Вернуть", @icon: "arrow-rotate-left" }
            Act({REFUND.to_owned()})
            params
        })
    });
    let dim = Color::srgba(1.0, 1.0, 1.0, 0.6);
    bsn! {
        Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
        Children [
            Node { flex_direction: FlexDirection::Row, column_gap: px(8) }
            Children [
                Node Propagate::<Bold>(Bold(true)) Propagate::<FontPx>(FontPx(14.0))
                Children [ Text(name) ]
                --
                Node Propagate::<TextColor>(TextColor(dim))
                Children [ Text(meta) ]
            ]
            --
            Node Children [ Text(desc) ]
            --
            Node { flex_direction: FlexDirection::Row, column_gap: px(6) }
            Children [
                @ss13_ui_kit::Button { @content: buyword, @icon: "plus" }
                ss13_ui_kit::Button { disabled: {!can_buy} }
                Act({PURCHASE.to_owned()})
                buy_params
                button_name
                --
                {refund}
            ]
        ]
    }
}

/// `ObjectivePrintout`'s lines.
fn objective_lines(objectives: &[ObjectiveInfo]) -> Page {
    let mut lines: Vec<String> = objectives
        .iter()
        .map(|o| format!("#{}: {}", o.count, o.explanation))
        .collect();
    if lines.is_empty() {
        lines.push("Ни одной!".to_owned());
    }
    lines.into_iter().map(|l| boxed(text_line(l))).collect()
}

fn colored(color: UiColor, text: &str) -> Box<dyn Scene> {
    let color = color.text().unwrap_or_default();
    let text = text.to_owned();
    boxed(bsn! {
        Node Propagate::<TextColor>(TextColor(color)) Children [ Text(text) ]
    })
}

/// tg `AntagInfoWizard.tsx`.
impl ClientUi for AntagInfoWizardUi {
    const WIDTH: f32 = 620.0;
    const HEIGHT: f32 = 630.0;

    fn content(info: &WizardInfo, data: &WizardRitualInfo) -> impl Scene {
        let red = UiColor::Red.text().unwrap_or_default();
        let objectives = objective_lines(&info.objectives);
        let quest = info.can_change_objective.then(|| {
            EntityScene(bsn! {
                @ss13_ui_kit::Button { @content: "Declare Personal Quest" }
                ss13_ui_kit::Button { color: UiColor::Violet }
                Act({CHANGE_OBJECTIVES.to_owned()})
                Name("wizard info: quest")
            })
        });
        let ritual_color = Color::srgb_u8(0xbd, 0x54, 0xe0);
        let ritual = (!data.next_area.is_empty()).then(|| {
            let lines: Vec<_> = [
                "Кроме того, выполните Великий ритуал - вызывая ритуальный круг в нескольких \
                 центрах силы."
                    .to_owned(),
                format!("Вы должны завершить ритуал еще {} раз.", data.remaining),
                format!("Следующее место проведения ритуала - {}.", data.next_area),
            ]
            .into_iter()
            .map(text_line)
            .collect();
            EntityScene(bsn! {
                Node { flex_direction: FlexDirection::Column }
                Propagate::<TextColor>(TextColor(ritual_color))
                Name("wizard info: ritual")
                Children [ {lines} ]
            })
        });
        let book: Page = vec![
            boxed(text_line(
                "У вас есть книга заклинаний, привязанная к вам. Вы можете использовать её, \
                 чтобы выбрать ваш магический арсенал."
                    .to_owned(),
            )),
            colored(
                UiColor::Red,
                "На странице смертоносности содержатся наступающие заклинания, чтобы уничтожить \
                 ваших врагов.",
            ),
            colored(
                UiColor::Orange,
                "На странице защиты содержатся защитные заклинания, чтобы сохранить себя живым. \
                 Помните, что вы можете быть могущественным, но вы все еще просто человек.",
            ),
            colored(
                UiColor::Yellow,
                "На странице передвижения содержатся заклинания мобильности, очень важный аспект \
                 выживания и выполнения поставленных задач.",
            ),
            colored(
                UiColor::Teal,
                "На странице призывания содержатся заклинания призыва и другие полезные \
                 заклинания для того, чтобы не сражаться в одиночку. Осторожно, не все \
                 призванные вами находятся на вашей стороне.",
            ),
            colored(
                UiColor::Violet,
                "На странице ритуалов есть мощные глобальные эффекты, которые поставят станцию \
                 против самой себя. Имейте в виду, что они либо дорогие, или просто для пафоса.",
            ),
            colored(
                UiColor::Green,
                "(Если вы не знаете, что взять, или являетесь новичком в Федерации, перейдите в \
                 секцию \"Наборы снаряжения, одобренные волшебниками\". Там вы найдете несколько \
                 наборов, которые хорошо подходят для новых волшебников.)",
            ),
        ];
        let gear: Page = vec![
            boxed(text_line(
                "Свиток телепортации: 4 использования для телепортации, куда вы захотите. Вы не \
                 сможете вернуться в логово, поэтому убедитесь, что у вас все готово, перед \
                 отправкой."
                    .to_owned(),
            )),
            boxed(text_line(
                "Мантии волшебника: Используется для произношения большинства заклинаний. В \
                 вашей книге заклинаний вы узнаете, какие заклинания нельзя использовать без \
                 вашего одеяния."
                    .to_owned(),
            )),
        ];
        bsn! {
            @WindowContent
            Children [
                @Stack { @vertical: true, @fill: true }
                Children [
                    @StackItem { @grow: 1.0 }
                    Node { min_height: px(0) }
                    Children [
                        @Section { @fill: true, @scrollable: true }
                        Children [
                            Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                            Children [
                                Node
                                Propagate::<FontPx>(FontPx(20.0))
                                Propagate::<TextColor>(TextColor(red))
                                Children [ Text("Вы Космический волшебник!") ]
                                --
                                Node Propagate::<Bold>(Bold(true))
                                Children [ Text("Федерация космических волшебников выдала вам следующие задачи:") ]
                                --
                                Node { flex_direction: FlexDirection::Column }
                                Name("wizard info: objectives")
                                Children [ {objectives} ]
                                --
                                Node Children [ {quest} ]
                                --
                                Node Children [ {ritual} ]
                            ]
                        ]
                    ]
                    --
                    @StackItem
                    Children [
                        @Section { @title: "Книга заклинаний" }
                        Children [
                            Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
                            Children [ {book} ]
                        ]
                    ]
                    --
                    @StackItem
                    Children [
                        @Section { @title: "Разное снаряжение" }
                        Children [
                            Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
                            Children [ {gear} ]
                        ]
                    ]
                    --
                    @StackItem
                    Children [
                        @Section
                        Children [
                            Node
                            Propagate::<FontPx>(FontPx(20.0))
                            Propagate::<TextColor>(TextColor(red))
                            Children [ Text("Помните: Не забудьте подготовить свои заклинания.") ]
                        ]
                    ]
                ]
            ]
        }
    }
}

/// tg `AntagInfoDemon.tsx`.
impl ClientUi for AntagInfoDemonUi {
    const WIDTH: f32 = 620.0;
    const HEIGHT: f32 = 356.0;

    fn content(info: &DemonInfo, _: &()) -> impl Scene {
        let red = UiColor::Red.text().unwrap_or_default();
        let fluff = info.fluff.clone();
        let objectives = objective_lines(&info.objectives);
        let powers = info.explain_attack.then(|| {
            let blue = Color::srgb_u8(0xad, 0xd8, 0xe6);
            let yellow = UiColor::Yellow.text().unwrap_or_default();
            EntityScene(bsn! {
                @Section { @title: "Demonic Powers" }
                Name("demon info: powers")
                Children [
                    Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                    Children [
                        Node Propagate::<TextColor>(TextColor(blue))
                        Children [ Text("Blood Jaunt:") ]
                        --
                        Node Children [ Text("You can dive in and out of blood to travel anywhere you need to be. You will gain a speed boost upon leaving the jaunt for surprise attacks. You can drag victims you have disabled through the blood, consuming them and restoring health.") ]
                        --
                        Node Propagate::<TextColor>(TextColor(yellow))
                        Children [ Text("Monstrous strike:") ]
                        --
                        Node Children [ Text("You can launch a devastating slam attack by right-clicking, capable of smashing bones in one strike. Great for preventing the escape of your victims, as their wounds will slow them.") ]
                    ]
                ]
            })
        });
        bsn! {
            @WindowContent
            Children [
                @Stack { @fill: true }
                Children [
                    @StackItem
                    Children [ {EntityScene(demon_runes())} ]
                    --
                    @StackItem { @grow: 1.0 }
                    Node { min_width: px(0) }
                    Children [
                        @Stack { @vertical: true, @fill: true }
                        Children [
                            @StackItem { @grow: 1.0 }
                            Node { min_height: px(0) }
                            Children [
                                @Section { @fill: true, @scrollable: true }
                                Children [
                                    Node { flex_direction: FlexDirection::Column, row_gap: px(6) }
                                    Children [
                                        Node
                                        Propagate::<FontPx>(FontPx(20.0))
                                        Propagate::<TextColor>(TextColor(red))
                                        Name("demon info: fluff")
                                        Children [ Text(fluff) ]
                                        --
                                        Node Propagate::<Bold>(Bold(true))
                                        Children [ Text("It is in your nature to accomplish these goals:") ]
                                        --
                                        Node { flex_direction: FlexDirection::Column }
                                        Children [ {objectives} ]
                                    ]
                                ]
                            ]
                            --
                            @StackItem
                            Children [ {powers} ]
                        ]
                    ]
                    --
                    @StackItem
                    Children [ {EntityScene(demon_runes())} ]
                ]
            ]
        }
    }
}

/// `DemonRunes`: "YUKTOPUS" four times down a column (`HellishRunes__demonrune`).
fn demon_runes() -> impl Scene + use<> {
    let column = "YUKTOPUS"
        .repeat(4)
        .chars()
        .map(String::from)
        .collect::<Vec<_>>()
        .join("\n");
    let red = UiColor::Red.text().unwrap_or_default();
    bsn! {
        @Section { @fill: true }
        Name("demon info: runes")
        Children [
            Node Propagate::<TextColor>(TextColor(red)) Children [ Text(column) ]
        ]
    }
}

/// tg `ApprenticeContract.tsx`: a school per section with its blurb and "Выбрать".
impl ClientUi for ApprenticeContractUi {
    const WIDTH: f32 = 620.0;
    const HEIGHT: f32 = 600.0;

    fn content(_: &(), _: &()) -> impl Scene {
        let green = UiColor::Green.text().unwrap_or_default();
        let schools: Vec<_> = APPRENTICE_SCHOOLS
            .iter()
            .map(|&key| {
                let (title, blurb) = school_text(key);
                let params = ActParams(vec![("school".into(), key.to_owned())]);
                let name = Name::new(format!("contract: {key}"));
                bsn! {
                    @Section
                    Children [
                        Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
                        Children [
                            Node Propagate::<FontPx>(FontPx(20.0)) Children [ Text(title) ]
                            --
                            Node Propagate::<FontPx>(FontPx(16.0)) Children [ Text(blurb) ]
                            --
                            @ss13_ui_kit::Button { @content: "Выбрать" }
                            Act({BUY.to_owned()})
                            params
                            name
                        ]
                    ]
                }
            })
            .collect();
        bsn! {
            @WindowContent
            Children [
                @Stack { @vertical: true, @fill: true }
                Children [
                    @StackItem
                    Children [
                        @Section
                        Children [
                            Node
                            Propagate::<TextColor>(TextColor(green))
                            Propagate::<FontPx>(FontPx(15.0))
                            Children [ Text("Если вы не можете связаться с кем-то из своих учеников сегодня, вы можете сунуть контракт обратно в книгу заклинаний, чтобы возместить его стоимость.") ]
                        ]
                    ]
                    --
                    @StackItem { @grow: 1.0 }
                    Node { min_height: px(0) }
                    Children [
                        @Section { @fill: true, @scrollable: true }
                        Children [
                            Node { flex_direction: FlexDirection::Column, row_gap: px(4) }
                            Children [ {schools} ]
                        ]
                    ]
                ]
            ]
        }
    }
}

/// `ApprenticeSelection`'s `fluffName` and `blurb`.
fn school_text(key: &str) -> (&'static str, &'static str) {
    match key {
        "destruction" => (
            "Ученик Разрушения",
            "Ваш ученик владеет наступательной магией. Они владеют «Magic Missile» и «Fireball».",
        ),
        "bluespace" => (
            "Студент Транслокации",
            "Ваш ученик способен бросить вызов физике, проникая сквозь твердые предметы и \
             преодолевая огромные расстояния в мгновение ока. Они владеют «Teleport» и \
             «Ethereal Jaunt».",
        ),
        "healing" => (
            "Неофит Восстановления",
            "Ваш ученик обучается заклинаниям, которые помогут вам в выживании. Они знают \
             «Forcewall» и «Charge» и имеют при себе Посох исцеления.",
        ),
        _ => (
            "Безробный Ученик",
            "Ваш ученик учится применять заклинания без одеяний. Они владеют «Knock» и \
             «Mindswap».",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_name_desc_category_and_robeless() {
        let entries = vec![
            SpellbookEntry {
                name: "Fireball".into(),
                desc: "boom".into(),
                category: "Наступление".into(),
                requires_wizard_garb: true,
                ..Default::default()
            },
            SpellbookEntry {
                name: "Smoke".into(),
                desc: "cloud".into(),
                category: "Защита".into(),
                ..Default::default()
            },
        ];
        assert_eq!(search(&entries, "FIRE"), [0]);
        assert_eq!(search(&entries, "cloud"), [1]);
        assert_eq!(search(&entries, "защ"), [1]);
        assert_eq!(search(&entries, "robeless"), [1]);
        assert!(search(&entries, "nothing").is_empty());
    }
}
