//! The traitor (server) after tg `/datum/antagonist/traitor` (BandaStation strings).
//!
//! [`add_traitor`] is `add_antag_datum(/datum/antagonist/traitor)` on a body: `on_gain` gives
//! the uplink silently, forges the objectives and the ending objective, picks the employer, and
//! the base `on_gain` greets ("Вы - Предатель."), opens the info panel and grants the antag info
//! button and the antag HUD icon ([`AntagHudData`]). The info panel ([`AntagInfoTraitorUi`]) is
//! also the traitor's notes: objectives, the uplink code and how to unlock it. At round end
//! [`roundend_report`] is tg's `antag_report` section for traitors.
//!
//! The uplink also gets the traitor's sales (`create_uplink_sales`) and, once, lets the owner
//! replace the objectives with one they write (`renegotiate_objectives` ->
//! `submit_player_objective`): the escape-type objectives stay, the custom one goes first and
//! is reported without a verdict.
//!
//! Every traitor hears the round's code phrases and responses ([`SyndicateCodewords`], tg
//! `SStraitor`) highlighted blue and red ([`Codewords`]); they are in the info panel and the
//! report footer.
// shortcut: no moodlets; the clown keeps his clumsiness (no mutations here).

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_chat::server::Codewords;
use ss13_mapload::IconIndex;
use ss13_mapload::antag::TraitorFlavor;
use ss13_mapload::spawner::Rng;
use ss13_mapload::{Areas, DmName, DmPower};
use ss13_net::chat::server::SendChat;
use ss13_net::server::ClientToken;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_tgui::interfaces::ru_jobs::job_ru;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiSystems};

use super::dynamic::DynamicRng;
use super::objectives::{Objective, ObjectiveKind, RoundEnd, forge_traitor_objectives};
use super::uplink::{PurchaseLog, UplinkCatalog, add_sales, give_uplink, open_uplink};
use super::{AntagHudData, AntagHudUi, AntagInfoTraitorUi, ObjectiveInfo, TraitorInfo};
use crate::health::Stat;
use crate::jobs::{Jobs, PlayerJob};
use crate::server::PlayerMob;

/// `name = "\proper Предатель"`.
pub const TRAITOR_NAME: &str = "Предатель";
/// `roundend_category`.
pub const ROUNDEND_CATEGORY: &str = "Предатели";
/// `roundend_report`'s objective lines: "Задача #<n>".
const OBJECTIVE_NAME: &str = "Задача";
/// `antag_hud_name` in `hud_icon`.
const ANTAG_HUD: (&str, &str) = ("icons/mob/huds/antag_hud.dmi", "traitor");
/// `default_custom_objective`.
const DEFAULT_CUSTOM_OBJECTIVE: &str =
    "Perform an overcomplicated heist on valuable Nanotrasen assets.";
/// `CUSTOM_OBJECTIVE_MAX_LENGTH`.
const CUSTOM_OBJECTIVE_MAX_LENGTH: u32 = 300;

/// tg `GLOB.syndicate_employers`, `GLOB.nanotrasen_employers`, `GLOB.hijack_employers`,
/// `GLOB.normal_employers` (`code/__DEFINES/antagonists.dm`, BandaStation's edits).
const SYNDICATE_EMPLOYERS: [&str; 8] = [
    "Cybersun Industries",
    "Donk Corporation",
    "Gorlex Marauders",
    "MI13",
    "Tiger Cooperative Occultist",
    "Waffle Corporation Terrorist",
    "Waffle Corporation",
    "S.E.L.F. Activist",
];
const NANOTRASEN_EMPLOYERS: [&str; 2] = ["Corporate Climber", "Legal Trouble"];
const HIJACK_EMPLOYERS: [&str; 3] = [
    "Gone Postal",
    "Tiger Cooperative Occultist",
    "Waffle Corporation Terrorist",
];
const NORMAL_EMPLOYERS: [&str; 8] = [
    "Corporate Climber",
    "Cybersun Industries",
    "Donk Corporation",
    "Gorlex Marauders",
    "S.E.L.F. Activist",
    "Legal Trouble",
    "MI13",
    "Waffle Corporation",
];

/// The traitor antagonist datum, on the body it was given to (the mind here).
#[derive(Component, Clone, Debug)]
pub struct Traitor {
    /// The player's key (tg `owner.key`) for the report.
    pub key: String,
    pub employer: String,
    pub flavor: TraitorFlavor,
    pub objectives: Vec<Objective>,
    pub ending: ObjectiveKind,
    pub uplink: Option<Entity>,
    pub code: Option<String>,
    pub unlock_text: String,
    /// tg `antag_memory`: the uplink's `unlock_note`.
    pub memory: String,
    /// The uplink's bought `failsafe_code`, for the info panel.
    pub failsafe_code: Option<String>,
    /// `can_assign_self_objectives`: a custom objective may still be chosen.
    pub can_assign_self_objectives: bool,
}

pub struct TraitorPlugin;

impl Plugin for TraitorPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui::<AntagInfoTraitorUi>().add_systems(
            Update,
            (
                open_info.in_set(UiSystems::Handle),
                custom_objective_answers
                    .in_set(UiSystems::Handle)
                    .after(PromptSystems::Answer),
            ),
        );
    }
}

/// `pick_employer`: 75% a syndicate employer, else a Nanotrasen one, among those that hire for
/// the ending objective.
pub fn pick_employer(hijacker: bool, rng: &mut Rng) -> &'static str {
    let syndicate = rng.prob(75.0);
    let possible: Vec<&str> = SYNDICATE_EMPLOYERS
        .iter()
        .chain(&NANOTRASEN_EMPLOYERS)
        .copied()
        .filter(|e| {
            if hijacker {
                !NORMAL_EMPLOYERS.contains(e)
            } else {
                !HIJACK_EMPLOYERS.contains(e)
            }
        })
        .filter(|e| {
            if syndicate {
                !NANOTRASEN_EMPLOYERS.contains(e)
            } else {
                !SYNDICATE_EMPLOYERS.contains(e)
            }
        })
        .collect();
    // An empty pick (a Nanotrasen hijacker) is null in tg; take the first hijack employer.
    possible
        .get(rng.range(0, possible.len() as i64 - 1) as usize)
        .copied()
        .unwrap_or(HIJACK_EMPLOYERS[0])
}

/// `SStraitor.syndicate_code_phrase`, `syndicate_code_response`: made once, for the first
/// traitor (tg at server start).
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct SyndicateCodewords {
    pub phrases: Vec<String>,
    pub responses: Vec<String>,
}

/// The word lists `generate_code_phrase` picks from.
#[derive(Default)]
struct PhrasePools {
    /// `LOWER_TEXT(job_title_ru(job.title))` of `SSjob.joinable_occupations`.
    jobs: Vec<String>,
    /// `/area/space` and the station areas, `format_text`ed.
    locations: Vec<String>,
    ion: crate::events::ion_storm::IonWords,
}

fn pick_from(list: &[String], rng: &mut Rng) -> String {
    if list.is_empty() {
        return String::new();
    }
    list[rng.range(0, list.len() as i64 - 1) as usize].clone()
}

/// tg `generate_code_phrase(return_list = TRUE)`: 2-5 words, at most one name or job and one
/// drink, food or place; the rest abstract nouns, objects, adjectives or threats. `name` is
/// `generate_random_name()` (the manifest is empty when tg makes the codewords).
fn generate_code_phrase(
    pools: &PhrasePools,
    rng: &mut Rng,
    name: &mut impl FnMut(&mut Rng) -> String,
) -> Vec<String> {
    let ion = |key: &str, rng: &mut Rng| {
        pick_from(pools.ion.0.get(key).map_or(&[][..], Vec::as_slice), rng).to_lowercase()
    };
    // `pick(50; 2, 200; 3, 50; 4, 25; 5)`.
    let maxwords = match rng.range(1, 325) {
        1..=50 => 2,
        51..=250 => 3,
        251..=300 => 4,
        _ => 5,
    };
    let mut safety = vec![1, 2, 3];
    let mut out = Vec::new();
    for words in (1..=maxwords).rev() {
        if words == 1 && safety.contains(&1) && safety.contains(&2) {
            safety = vec![rng.range(1, 2)];
        } else if words == 1 && maxwords == 2 {
            safety = vec![3];
        }
        match safety[rng.range(0, safety.len() as i64 - 1) as usize] {
            1 => {
                if rng.range(1, 2) == 1 || pools.jobs.is_empty() {
                    out.push(name(rng));
                } else {
                    out.push(pick_from(&pools.jobs, rng));
                }
                safety.retain(|&s| s != 1);
            }
            2 => {
                out.push(match rng.range(1, 3) {
                    1 => ion("iondrinks", rng),
                    2 => ion("ionfood", rng),
                    _ => pick_from(&pools.locations, rng).to_lowercase(),
                });
                safety.retain(|&s| s != 2);
            }
            _ => out.push(match rng.range(1, 4) {
                1 => ion("ionabstract", rng),
                2 => ion("ionobjects", rng),
                3 => ion("ionadjectives", rng),
                _ => ion("ionthreats", rng),
            }),
        }
    }
    out.retain(|w| !w.is_empty());
    out
}

/// `format_text`: the name without its `\improper`/`\proper` macro.
fn format_text(name: &str) -> String {
    name.trim_start_matches("\\improper ")
        .trim_start_matches("\\proper ")
        .to_owned()
}

/// The round's [`SyndicateCodewords`], made on first use.
pub fn syndicate_codewords(world: &mut World) -> SyndicateCodewords {
    if let Some(words) = world.get_resource::<SyndicateCodewords>() {
        return words.clone();
    }
    let jobs = world
        .get_resource::<Jobs>()
        .map(|j| {
            j.data
                .jobs
                .iter()
                .map(|job| {
                    job_ru(&job.title)
                        .unwrap_or(job.title.as_str())
                        .to_lowercase()
                })
                .collect()
        })
        .unwrap_or_default();
    let mut locations: Vec<String> = Vec::new();
    if let Some(areas) = world.get_resource::<Areas>() {
        for &area in areas.entities() {
            let Some(power) = world.get::<DmPower>(area) else {
                continue;
            };
            if power.path != "/area/space" && !power.path.starts_with("/area/station") {
                continue;
            }
            if let Some(name) = world.get::<DmName>(area).map(|n| format_text(&n.name))
                && !name.is_empty()
                && !locations.contains(&name)
            {
                locations.push(name);
            }
        }
    }
    let pools = PhrasePools {
        jobs,
        locations,
        ion: crate::events::ion_storm::IonWords::load(world),
    };
    let mut rng = world
        .remove_resource::<DynamicRng>()
        .map_or_else(|| Rng::new(0x5ec7e7), |r| r.0);
    let mut name = |rng: &mut Rng| {
        world
            .get_resource_mut::<Jobs>()
            .and_then(|mut j| j.random_name(&Default::default()))
            .unwrap_or_else(|| format!("Агент {}", rng.range(1, 99)))
    };
    let words = SyndicateCodewords {
        phrases: generate_code_phrase(&pools, &mut rng, &mut name),
        responses: generate_code_phrase(&pools, &mut rng, &mut name),
    };
    world.insert_resource(DynamicRng(rng));
    world.insert_resource(words.clone());
    info!(
        "syndicate code phrases: {:?}, responses: {:?}",
        words.phrases, words.responses
    );
    words
}

/// `AddComponent(/datum/component/codeword_hearing, ..., "blue"/"red", src)`.
fn codeword_hearing(words: &SyndicateCodewords) -> Codewords {
    Codewords(vec![
        (words.phrases.clone(), Span::Blue),
        (words.responses.clone(), Span::Red),
    ])
}

pub(super) fn chat(world: &mut World, client: Option<Entity>, span: Span, text: impl Into<String>) {
    if let Some(client) = client {
        world.write_message(SendChat {
            clients: vec![client],
            message: ChatMessage::simple(ChatChannel::System, span, text),
        });
    }
}

/// `add_antag_datum(/datum/antagonist/traitor)` on `mob`. `false` if it already is one.
pub fn add_traitor(world: &mut World, mob: Entity) -> bool {
    gain(world, mob, true)
}

/// `on_gain`; `show_panel: false` skips opening the info panel (it stays on the antag button).
fn gain(world: &mut World, mob: Entity, show_panel: bool) -> bool {
    if world.get::<Traitor>(mob).is_some() || world.get_entity(mob).is_err() {
        return false;
    }
    let mut rng = world
        .remove_resource::<DynamicRng>()
        .map_or_else(|| Rng::new(mob.to_bits()), |r| r.0);
    let catalog_data = world
        .get_resource::<UplinkCatalog>()
        .map(|c| (c.data.phonetic_alphabet.clone(), c.data.steal_items.clone()))
        .unwrap_or_default();
    let (phonetic, steal_targets) = catalog_data;
    let given = give_uplink(world, mob, &phonetic, &mut rng);
    let (objectives, ending) = forge_traitor_objectives(world, mob, &steal_targets, &mut rng);
    let employer = pick_employer(ending == ObjectiveKind::Hijack, &mut rng);
    if let Some(given) = &given {
        add_sales(world, given.device, &mut rng);
    }
    world.insert_resource(DynamicRng(rng));
    let flavor = world
        .get_resource::<UplinkCatalog>()
        .and_then(|c| {
            c.data
                .traitor_flavor
                .iter()
                .find(|(name, _)| name == employer)
                .map(|(_, f)| f.clone())
        })
        .unwrap_or_default();
    if let Some(given) = &given
        && let Some(mut uplink) = world.get_mut::<super::uplink::Uplink>(given.device)
    {
        uplink.primary_objectives = primary_objectives(&objectives, &phonetic);
        uplink.can_renegotiate = true;
    }
    let client = world.get::<PlayerMob>(mob).map(|p| p.client);
    let key = client
        .and_then(|c| world.get::<ClientToken>(c))
        .map(|t| t.0.clone())
        .unwrap_or_default();
    let hud_icon = world
        .get_resource::<IconIndex>()
        .and_then(|index| index.get(ANTAG_HUD.0, ANTAG_HUD.1));
    world.entity_mut(mob).insert((
        Traitor {
            key,
            employer: employer.to_owned(),
            flavor,
            objectives,
            ending,
            uplink: given.as_ref().map(|g| g.device),
            // An uplink implant has no code (`unlock_code = null`).
            code: given
                .as_ref()
                .map(|g| g.code.clone())
                .filter(|c| !c.is_empty()),
            unlock_text: given
                .as_ref()
                .map(|g| g.unlock_text.clone())
                .unwrap_or_default(),
            memory: given
                .as_ref()
                .map(|g| g.unlock_note.clone())
                .unwrap_or_default(),
            failsafe_code: None,
            can_assign_self_objectives: true,
        },
        AntagHudData {
            hud_icon,
            ..default()
        },
    ));
    if world.get::<PurchaseLog>(mob).is_none() {
        world.entity_mut(mob).insert(PurchaseLog::default());
    }
    // `should_give_codewords` is TRUE for every traitor here.
    let words = syndicate_codewords(world);
    world.entity_mut(mob).insert(codeword_hearing(&words));
    // The base `on_gain` (`silent = FALSE`): `greet()`, the panel note, the panel itself.
    chat(world, client, Span::Bold, format!("Вы - {TRAITOR_NAME}."));
    crate::sound::play_stinger(world, mob, ss13_mapload::sound::files::STINGER_TRAITOR);
    chat(
        world,
        client,
        Span::BoldNotice,
        "Для большей информации - прочтите панель. Вы можете вернуться снова, нажав кнопку \
         сверху слева.",
    );
    if let Some(client) = client {
        world.write_message(OpenUi::new::<AntagHudUi>(client, mob, mob, ""));
        if show_panel {
            world.write_message(OpenUi::new::<AntagInfoTraitorUi>(
                client,
                mob,
                mob,
                TRAITOR_NAME,
            ));
        }
    }
    info!(
        "{mob} is a traitor of {employer}{}",
        if given.is_some() {
            ""
        } else {
            " without an uplink"
        }
    );
    true
}

/// `ui_data`'s `primary_objectives`: "DIRECTIVE <phonetic word>" names.
fn primary_objectives(objectives: &[Objective], phonetic: &[String]) -> Vec<(String, String)> {
    objectives
        .iter()
        .enumerate()
        .map(|(i, o)| {
            let name = match phonetic.get(i) {
                Some(word) => format!("DIRECTIVE {}", word.to_uppercase()),
                None => format!("DIRECTIVE {}", i + 1),
            };
            (name, o.explanation.clone())
        })
        .collect()
}

/// On a `submit_player_objective` prompt.
#[derive(Component, Clone, Copy, Debug)]
struct CustomObjectivePrompt;

/// `submit_player_objective`: asks the traitor `mob` for its objective.
pub fn ask_custom_objective(world: &mut World, client: Entity, mob: Entity) {
    if !world
        .get::<Traitor>(mob)
        .is_some_and(|t| t.can_assign_self_objectives)
    {
        return;
    }
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Custom Objective",
            "Specify your new objective.",
            PromptKind::Text {
                default: DEFAULT_CUSTOM_OBJECTIVE.to_owned(),
                max_length: CUSTOM_OBJECTIVE_MAX_LENGTH,
                multiline: false,
            },
        ),
    );
    world.entity_mut(prompt).insert(CustomObjectivePrompt);
}

/// The objective written: checked again (still a traitor that may choose), then
/// `submit_player_objective(retain_existing = FALSE, retain_escape = TRUE)`.
fn custom_objective_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, mob, answer) in answers {
        if world.get::<CustomObjectivePrompt>(prompt).is_none() {
            continue;
        }
        let Some(PromptAnswer::Text(text)) = answer else {
            continue;
        };
        submit_custom_objective(world, mob, &text);
        announce_objectives(world, Some(client), mob);
    }
}

/// The custom objective first, the escape-type ones after it; the choice is used up. `false`
/// when `mob` cannot choose (not a traitor, or it already did).
pub fn submit_custom_objective(world: &mut World, mob: Entity, text: &str) -> bool {
    let Some(mut traitor) = world.get_mut::<Traitor>(mob) else {
        return false;
    };
    if !traitor.can_assign_self_objectives {
        return false;
    }
    let mut objectives = vec![Objective {
        kind: ObjectiveKind::Custom,
        explanation: text.to_owned(),
    }];
    // `escape_objectives`: escape, survive, martyr, exile (only escape and martyr exist here).
    objectives.extend(
        traitor
            .objectives
            .iter()
            .filter(|o| matches!(o.kind, ObjectiveKind::Escape | ObjectiveKind::Martyr))
            .cloned(),
    );
    traitor.objectives = objectives.clone();
    traitor.can_assign_self_objectives = false;
    let device = traitor.uplink;
    info!("{mob} chose a custom objective: {text}");
    let phonetic = world
        .get_resource::<UplinkCatalog>()
        .map(|c| c.data.phonetic_alphabet.clone())
        .unwrap_or_default();
    if let Some(device) = device
        && let Some(mut uplink) = world.get_mut::<super::uplink::Uplink>(device)
    {
        uplink.primary_objectives = primary_objectives(&objectives, &phonetic);
        uplink.can_renegotiate = false;
    }
    true
}

/// The admin mind panel's `obj_announce`: the traitor `mob`'s objectives to its player. False
/// when it is no traitor.
pub fn announce_objectives_of(world: &mut World, mob: Entity) -> bool {
    if world.get::<Traitor>(mob).is_none() {
        return false;
    }
    let client = world.get::<PlayerMob>(mob).map(|p| p.client);
    announce_objectives(world, client, mob);
    true
}

/// `/datum/mind/announce_objectives`.
fn announce_objectives(world: &mut World, client: Option<Entity>, mob: Entity) {
    let Some(objectives) = world.get::<Traitor>(mob).map(|t| t.objectives.clone()) else {
        return;
    };
    chat(world, client, Span::Notice, "Ваши текущие задачи:");
    for (i, objective) in objectives.iter().enumerate() {
        if let Some(client) = client {
            world.write_message(SendChat {
                clients: vec![client],
                message: ChatMessage {
                    channel: ChatChannel::System,
                    segments: vec![
                        ChatSegment::new(Span::Bold, format!("{OBJECTIVE_NAME} #{}", i + 1)),
                        ChatSegment::new(Span::Plain, format!(": {}", objective.explanation)),
                    ],
                },
            });
        }
    }
}

/// Dev and admins: `SS13_DEV_TRAITOR` makes a joining body a traitor; `unlocked` also unlocks
/// and opens its uplink; `brother` makes it a blood brother instead, `vampire` a vampire
/// (`ancient` an ancient one), `changeling` a changeling.
pub fn dev_traitor(world: &mut World, client: Entity, mob: Entity) {
    let dev = world
        .get_resource::<super::dynamic::DynamicConfig>()
        .map(|c| c.dev_traitor)
        .unwrap_or_default();
    if dev == super::dynamic::DevTraitor::Brother {
        super::brother::add_brother(world, mob, None);
        return;
    }
    if dev == super::dynamic::DevTraitor::Vampire {
        super::vampire::server::add_vampire(world, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::AncientVampire {
        super::vampire::server::make_ancient_vampire(world, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::Changeling {
        super::changeling::server::add_changeling(world, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::Nukeop {
        super::nukeop::server::dev_nukeop(world, client, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::Cult {
        super::cult::server::add_cultist_equipped(world, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::Heretic {
        super::heretic::server::add_heretic(world, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::Wizard {
        super::wizard::server::dev_wizard(world, client, mob);
        return;
    }
    if dev == super::dynamic::DevTraitor::Revolution {
        let head = !world.contains_resource::<super::revolution::server::RevolutionHandler>();
        super::revolution::server::add_revolutionary(world, mob, head);
        return;
    }
    let unlocked = dev == super::dynamic::DevTraitor::Unlocked;
    // An opened uplink would sit under the info panel.
    if dev == super::dynamic::DevTraitor::Off || !gain(world, mob, !unlocked) {
        return;
    }
    if unlocked && let Some(device) = world.get::<Traitor>(mob).and_then(|t| t.uplink) {
        if let Some(mut uplink) = world.get_mut::<super::uplink::Uplink>(device) {
            uplink.locked = false;
        }
        open_uplink(world, client, mob, device);
    }
}

impl ServerUi for AntagInfoTraitorUi {
    type Source = (&'static Traitor, Option<&'static Codewords>);
    type UserParam = ();
    type Act = ();

    fn static_data((traitor, codewords): (&Traitor, Option<&Codewords>)) -> TraitorInfo {
        let joined = |i: usize| {
            codewords
                .and_then(|c| c.0.get(i))
                .map(|(words, _)| words.join(", "))
                .unwrap_or_default()
        };
        TraitorInfo {
            has_codewords: codewords.is_some(),
            phrases: joined(0),
            responses: joined(1),
            failsafe_code: traitor.failsafe_code.clone(),
            theme: traitor.flavor.ui_theme.clone(),
            intro: traitor.flavor.introduction.clone(),
            allies: traitor.flavor.allies.clone(),
            goal: traitor.flavor.goal.clone(),
            code: traitor.code.clone(),
            has_uplink: traitor.uplink.is_some(),
            given_uplink: true,
            uplink_intro: traitor.flavor.uplink.clone(),
            uplink_unlock_info: traitor.unlock_text.clone(),
            objectives: traitor
                .objectives
                .iter()
                .enumerate()
                .map(|(i, o)| ObjectiveInfo {
                    count: i as u32 + 1,
                    explanation: o.explanation.clone(),
                    complete: false,
                })
                .collect(),
        }
    }

    fn data(_: (&Traitor, Option<&Codewords>), _: Entity, _: &()) {}
}

/// `/datum/action/antag_info/Trigger`: the panel of the antagonist the button belongs to.
fn open_info(world: &mut World, mut acts: Local<MessageCursor<UiActed<AntagHudUi>>>) {
    let pending: Vec<(Entity, Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<AntagHudUi>>>())
        .map(|a| (a.client, a.actor, a.source))
        .collect();
    for (client, actor, source) in pending {
        if world.get::<Traitor>(source).is_some() {
            world.write_message(OpenUi::new::<AntagInfoTraitorUi>(
                client,
                actor,
                source,
                TRAITOR_NAME,
            ));
        }
    }
}

/// tg `printplayer`: "<key> был <name>, <job>, и выжил/умер".
pub(crate) fn print_player(world: &World, mob: Entity, key: &str) -> ChatMessage {
    let name = world
        .get::<Name>(mob)
        .map(|n| n.to_string())
        .unwrap_or_default();
    let title = world
        .get::<PlayerJob>(mob)
        .and_then(|j| {
            Some(
                world
                    .get_resource::<Jobs>()?
                    .data
                    .jobs
                    .get(j.0)?
                    .title
                    .clone(),
            )
        })
        .unwrap_or_default();
    let mut segments = vec![
        ChatSegment::new(Span::Bold, key.to_owned()),
        ChatSegment::new(Span::Plain, " был "),
        ChatSegment::new(Span::Bold, name),
    ];
    if !title.is_empty() {
        let title = job_ru(&title).map_or(title.clone(), str::to_owned);
        segments.push(ChatSegment::new(Span::Plain, ", "));
        segments.push(ChatSegment::new(Span::Bold, format!("{title},")));
    }
    segments.push(ChatSegment::new(Span::Plain, " и "));
    segments.push(match world.get::<Stat>(mob) {
        Some(Stat::Dead) => ChatSegment::new(Span::RedText, "умер"),
        Some(_) => ChatSegment::new(Span::GreenText, "выжил"),
        None => ChatSegment::new(Span::RedText, "его тело было уничтожено!"),
    });
    ChatMessage {
        channel: ChatChannel::System,
        segments,
    }
}

/// tg `antag_report` for traitors: the header, then each traitor's `roundend_report`, then the
/// malfunctioning AIs' (their `roundend_category` is the traitors').
pub fn roundend_report(world: &mut World, end: RoundEnd) -> Vec<ChatMessage> {
    let mut query = world.query::<(Entity, &Traitor, Option<&PurchaseLog>)>();
    let mut traitors: Vec<(Entity, Traitor, PurchaseLog)> = query
        .iter(world)
        .map(|(e, t, log)| (e, t.clone(), log.cloned().unwrap_or_default()))
        .collect();
    let malfs = crate::silicon::malf::roundend_lines(world, end);
    if traitors.is_empty() && malfs.is_empty() {
        return Vec::new();
    }
    traitors.sort_by_key(|(e, ..)| *e);
    let line = |segments: Vec<ChatSegment>| ChatMessage {
        channel: ChatChannel::System,
        segments,
    };
    let mut out = vec![line(vec![ChatSegment::new(
        Span::Bold,
        format!("{ROUNDEND_CATEGORY} были:"),
    )])];
    for (mob, traitor, log) in traitors {
        out.push(print_player(world, mob, &traitor.key));
        let name = world
            .get::<Name>(mob)
            .map(|n| n.to_string())
            .unwrap_or_default();
        out.push(line(vec![
            ChatSegment::new(Span::Plain, format!("{name} ")),
            ChatSegment::new(Span::Bold, traitor.flavor.roundend_report.clone()),
        ]));
        let mut won = true;
        let mut objective_lines = Vec::new();
        for (i, objective) in traitor.objectives.iter().enumerate() {
            let done = objective.check_completion(world, &[mob], end);
            won &= done;
            let mut segments = vec![
                ChatSegment::new(Span::Bold, format!("{OBJECTIVE_NAME} #{}", i + 1)),
                ChatSegment::new(Span::Plain, format!(": {} ", objective.explanation)),
            ];
            // `get_roundend_success_suffix`: nothing for a `no_failure` objective.
            if objective.kind != ObjectiveKind::Custom {
                segments.push(if done {
                    ChatSegment::new(Span::GreenText, "Успех!")
                } else {
                    ChatSegment::new(Span::RedText, "Неудача.")
                });
            }
            objective_lines.push(line(segments));
        }
        if traitor.uplink.is_some() {
            // `generate_render(FALSE)`: one `[name]` per entry, `x<n>` for repeats.
            let purchases: String = log
                .entries
                .iter()
                .map(|p| {
                    let times = if p.amount > 1 {
                        format!("x{}", p.amount)
                    } else {
                        String::new()
                    };
                    format!("[{}{times}]", p.name)
                })
                .collect();
            let mut text = format!("(использовал {} ТК) {purchases}", log.total_spent);
            if log.total_spent == 0 && won {
                // The `badass` icon of `icons/ui/antags/badass.dmi`.
                text.push_str(" [badass]");
            }
            out.push(line(vec![ChatSegment::new(Span::Plain, text)]));
        }
        out.extend(objective_lines);
        out.extend(super::contractor::roundend_lines(world, mob));
        let role = TRAITOR_NAME.to_lowercase();
        out.push(line(vec![if won {
            ChatSegment::new(Span::GreenText, format!("{role} был успешен!"))
        } else {
            ChatSegment::new(Span::RedText, format!("{role} провалился!"))
        }]));
    }
    out.extend(malfs);
    // `roundend_report_footer`.
    if let Some(words) = world.get_resource::<SyndicateCodewords>() {
        out.push(line(vec![
            ChatSegment::new(Span::Bold, "Кодовыми фразами были: "),
            ChatSegment::new(Span::Blue, words.phrases.join(", ")),
        ]));
        out.push(line(vec![
            ChatSegment::new(Span::Bold, "Кодовыми ответами были: "),
            ChatSegment::new(Span::RedText, words.responses.join(", ")),
        ]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn employers_follow_the_ending_and_faction() {
        for seed in 0..100 {
            let mut rng = Rng::new(seed);
            let normal = pick_employer(false, &mut rng);
            assert!(!HIJACK_EMPLOYERS.contains(&normal), "{normal}");
            let hijack = pick_employer(true, &mut rng);
            assert!(!NORMAL_EMPLOYERS.contains(&hijack), "{hijack}");
        }
        let names = primary_objectives(
            &[Objective {
                kind: ObjectiveKind::Escape,
                explanation: "Сбегите".into(),
            }],
            &["Альфа".into()],
        );
        assert_eq!(
            names,
            [("DIRECTIVE АЛЬФА".to_owned(), "Сбегите".to_owned())]
        );
    }

    #[test]
    fn code_phrases_have_two_to_five_words_and_one_name_at_most() {
        let pools = PhrasePools {
            jobs: vec!["капитан".into()],
            locations: vec!["Мостик".into()],
            ion: crate::events::ion_storm::IonWords(
                [
                    "ionabstract",
                    "ionobjects",
                    "ionadjectives",
                    "ionthreats",
                    "ionfood",
                    "iondrinks",
                ]
                .iter()
                .map(|k| (k.to_string(), vec![format!("{k}-СЛОВО")]))
                .collect(),
            ),
        };
        for seed in 0..200 {
            let mut rng = Rng::new(seed);
            let words = generate_code_phrase(&pools, &mut rng, &mut |_| "Имя Фамилия".into());
            assert!((2..=5).contains(&words.len()), "{words:?}");
            let named = words
                .iter()
                .filter(|w| *w == "Имя Фамилия" || *w == "капитан")
                .count();
            let places = words
                .iter()
                .filter(|w| {
                    w.starts_with("ionfood") || w.starts_with("iondrinks") || *w == "мостик"
                })
                .count();
            assert!(named <= 1 && places <= 1, "{words:?}");
            // Two words always hold a name/job or a drink/food/place.
            if words.len() == 2 {
                assert!(named + places >= 1, "{words:?}");
            }
            assert!(
                words.iter().all(|w| !w.contains("СЛОВО")),
                "lowercased: {words:?}"
            );
        }
    }

    #[test]
    fn codewords_highlight_heard_speech() {
        let words = codeword_hearing(&SyndicateCodewords {
            phrases: vec!["водка".into()],
            responses: vec!["красный шар".into()],
        });
        let message = ss13_chat::server::say_message("Боб", "Водка и КРАСНЫЙ ШАР!");
        let lit = words.highlight(message.clone(), "Водка и КРАСНЫЙ ШАР!");
        assert_eq!(lit.plain_text(), message.plain_text());
        let spans: Vec<(Span, &str)> = lit
            .segments
            .iter()
            .map(|s| (s.span, s.text.as_str()))
            .collect();
        assert!(spans.contains(&(Span::Blue, "Водка")), "{spans:?}");
        assert!(spans.contains(&(Span::Red, "КРАСНЫЙ ШАР")), "{spans:?}");
        assert!(spans.contains(&(Span::Say, " и ")), "{spans:?}");
    }

    #[test]
    fn report_marks_objectives_green_or_red() {
        let mut world = World::new();
        let mob = world
            .spawn((Stat::Conscious, Name::new("Агент"), PurchaseLog::default()))
            .id();
        let victim = world.spawn(Stat::Conscious).id();
        let objectives = vec![
            Objective {
                kind: ObjectiveKind::Assassinate {
                    target: Some(victim),
                },
                explanation: "Убейте Боба.".into(),
            },
            Objective {
                kind: ObjectiveKind::Escape,
                explanation: "Сбегите.".into(),
            },
        ];
        world.entity_mut(mob).insert(Traitor {
            key: "p0".into(),
            employer: "MI13".into(),
            flavor: TraitorFlavor {
                roundend_report: "был агентом MI13.".into(),
                ..default()
            },
            objectives,
            ending: ObjectiveKind::Escape,
            uplink: Some(victim),
            code: None,
            unlock_text: String::new(),
            memory: String::new(),
            failsafe_code: None,
            can_assign_self_objectives: true,
        });
        world
            .get_mut::<PurchaseLog>(mob)
            .unwrap()
            .log("Full Syndicate Toolbox", 1);
        let report = roundend_report(&mut world, RoundEnd { force_ending: true });
        let text: Vec<String> = report.iter().map(ChatMessage::plain_text).collect();
        assert_eq!(text[0], "Предатели были:");
        assert_eq!(text[1], "p0 был Агент и выжил");
        assert_eq!(text[2], "Агент был агентом MI13.");
        assert_eq!(text[3], "(использовал 1 ТК) [Full Syndicate Toolbox]");
        assert_eq!(text[4], "Задача #1: Убейте Боба. Неудача.");
        assert_eq!(report[4].segments[2].span, Span::RedText);
        assert_eq!(text[5], "Задача #2: Сбегите. Успех!");
        assert_eq!(report[5].segments[2].span, Span::GreenText);
        assert_eq!(text[6], "предатель провалился!");
        world.entity_mut(victim).insert(Stat::Dead);
        let report = roundend_report(&mut world, RoundEnd { force_ending: true });
        assert_eq!(report[6].plain_text(), "предатель был успешен!");
        // A custom objective replaces the kill one, keeps the escape, and has no verdict.
        assert!(submit_custom_objective(
            &mut world,
            mob,
            "Украсть все тосты."
        ));
        assert!(!submit_custom_objective(&mut world, mob, "Ещё раз."));
        let kinds: Vec<ObjectiveKind> = world
            .get::<Traitor>(mob)
            .unwrap()
            .objectives
            .iter()
            .map(|o| o.kind.clone())
            .collect();
        assert_eq!(kinds, [ObjectiveKind::Custom, ObjectiveKind::Escape]);
        let report = roundend_report(&mut world, RoundEnd { force_ending: true });
        assert_eq!(report[4].plain_text(), "Задача #1: Украсть все тосты. ");
        assert_eq!(report[4].segments.len(), 2);
    }
}
