//! The space wizard (server) after tg `/datum/antagonist/wizard` (`wizard.dm`), its spellbook
//! (`equipment/wizard_spellbook.dm`, `spellbook_entries/`), the scroll of teleportation
//! (`code/game/objects/items/scrolls.dm`), the contract of apprenticeship
//! (`_common/antag_spawner.dm`) and `/datum/outfit/wizard`.
//!
//! - **The den.** tg lazy-loads `_maps/templates/lazy_templates/wizard_den.dmm`; here it loads
//!   with the station onto its own level (like the nuclear operatives' infiltrator) when every
//!   type it places has a prototype, and its `/obj/effect/landmark/start/wizard` tiles are where
//!   wizards appear (`GLOB.wizardstart`). Without it a wizard appears at a latejoin spot ("ПРЯМО
//!   СЕЙЧАС, ПОШЕЛ ПОШЕЛ ПОШЕЛ").
//! - **Roundstart and midround** ([`spawn_wizards`]): the "Roundstart Wizard" ruleset's player gets
//!   no station job (`forced_occupations`), the "Midround Wizard" ruleset takes a ghost; either
//!   gets a fresh body in the den.
//! - **[`add_wizard`]** (`on_gain`): a human body stripped and dressed in `/datum/outfit/wizard`
//!   (robe, hat, magic sandals, light purple jumpsuit, headset, the staff in the left hand, the
//!   scroll in the right pocket, a backpack with the survival box and the spellbook bound to the
//!   wizard), the objectives (`create_objectives`: kill and escape 30%, steal and escape 30%,
//!   kill, steal and survive 25%, hijack 15%), the greeting, the wizard HUD icon, the
//!   `AntagInfoWizard` panel (objectives, "Declare Personal Quest" once:
//!   [`submit_custom_objective`], the Grand Ritual's progress) and the rename prompt (a random
//!   name from `strings/names/wizard*.txt` by default).
//! - **The spellbook** ([`Spellbook`]): 10 points; the entries below (the ported spells and
//!   artefacts), each spell up to its `spell_max_level`, buying a known spell levels it up; spells
//!   are refunded (`level × cost`) only in the den; a contract or demon bottle used on the book
//!   gives its points back ([`give_back`]). With every point left: the loadouts
//!   ([`wizard_loadout`], those whose entries are all in the book), semi-random (an offensive and
//!   a mobility entry first) and full random buys with 2 and 5 bonus points; each ends refunds.
//!   The book opens only for its owner (an unbound book binds to whoever uses it first).
//! - **The scroll** ([`crate::spells::effects::TeleportScroll`]): used in hand, the area
//!   teleport without invocation or robes, 4 uses (an apprentice's: 1), then it crumbles.
//! - **The contract** ([`ApprenticeContract`]): used in hand, the `ApprenticeContract` window's
//!   school (destruction, bluespace, healing, robeless); the ghosts who want
//!   `ROLE_WIZARD_MIDROUND` are polled for 15 s and one who signed up becomes the apprentice in
//!   smoke where the contract is ([`add_apprentice`]): the apprentice outfit (no book, no staff,
//!   a one-use scroll), the school's spells, "protect the wizard", the rename prompt.
//! - **The team** (`/datum/team/wizard`): apprentices, imposters ([`add_imposter`], the Imposter
//!   Wizard event: copies of the master's clothes, Jaunt, Teleport and Blink) and minions
//!   ([`add_minion`], `/datum/antagonist/wizard_minion`: a wizard's guardian) see each other's
//!   HUD icons (`crate::antag::hud`, [`team_master`]) and are listed under their master at round
//!   end.
//! - **Rituals** (`spellbook_entries/summons.dm`), only in books prepared in a high chaos round
//!   (dynamic tier 4): Summon Guns (once; a gun for everyone, survivalists 10% of the time,
//!   `crate::antag::survivalist`) and Summon Events (each cast turns on or intensifies wizard
//!   mode, `crate::events::controller::summon_events`).
//! - [`roundend_report`]: each wizard, its objectives and what it bought; a team's members.
//! - `/datum/antagonist/wizard/academy` has no port: nothing in tg creates it.
// Entries whose mechanics are missing (mutate, rod form, time stop, lichdom, the
// hammers, perks, the other summons and challenges, ...) are not in the book; their loadouts
// appear with them.

use std::path::PathBuf;

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_assets::dmm::DmmMap;
use ss13_mapload::antag::StealItemDef;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::spawner::Rng;
use ss13_mapload::{DmItem, IconIndex, MapLoadPlugin, MapLoadReport, ShuttleTemplates};
use ss13_net::chat::server::SendChat;
use ss13_net::server::{ClientToken, Networked};
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_tgui::UiInterface;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems};

use super::{
    AntagInfoWizardUi, ApprenticeContractUi, BUY, CHANGE_OBJECTIVES, LoadoutInfo, PURCHASE,
    PURCHASE_LOADOUT, RANDOMIZE, REFUND, ROLE_WIZARD_MIDROUND, SEMIRANDOMIZE, SpellbookData,
    SpellbookEntry, SpellbookStatic, SpellbookUi, WizardInfo, WizardRitualInfo,
};
use crate::antag::objectives::{
    Objective, ObjectiveKind, RoundEnd, considered_alive, find_steal_target, find_target,
};
use crate::antag::{AntagHudData, AntagHudUi, ObjectiveInfo};
use crate::ghost_poll::{self, PollSpec};
use crate::health::{Health, Stat};
use crate::human::HumanLook;
use crate::inventory::{CarriedBy, Inventory};
use crate::server::PlayerMob;
use crate::spells::effects::TeleportScroll;
use crate::spells::{Learned, Spell, Spells};
use crate::storage::{Stored, StoredIn};
use crate::tools::tell;

mod den;
mod gain;
pub mod ritual;
mod roundend;
pub mod runic;
mod spellbook;
use den::*;
pub use gain::*;
pub use roundend::*;
pub use runic::magic_recharge;
pub use spellbook::*;

/// `name = "\proper Космический Волшебник"`, the apprentice's `name`.
pub const WIZARD_NAME: &str = "Космический Волшебник";
pub const APPRENTICE_NAME: &str = "Ученик мага";
pub const IMPOSTER_NAME: &str = "Волшебник-самозванец";
pub const MINION_NAME: &str = "Помощник волшебника";
/// `default_custom_objective`, `CUSTOM_OBJECTIVE_MAX_LENGTH`.
const DEFAULT_CUSTOM_OBJECTIVE: &str =
    "Продемонстрируйте свои невероятные и разрушительные магические способности.";
const CUSTOM_OBJECTIVE_MAX_LENGTH: u32 = 300;
/// The contract's `poll_time`.
const APPRENTICE_POLL_SECS: f64 = 15.0;
/// `roundend_category`.
pub const ROUNDEND_CATEGORY: &str = "Волшебники/Ведьмы";
const OBJECTIVE_NAME: &str = "Задача";
/// `/obj/item/spellbook` `uses`.
pub const SPELLBOOK_USES: u32 = 10;
/// `/obj/item/teleportation_scroll` `uses`, the apprentice's.
pub const SCROLL_USES: u32 = 4;
pub const APPRENTICE_SCROLL_USES: u32 = 1;
/// `MAX_NAME_LEN`.
const MAX_NAME_LEN: u32 = 42;

pub const DEN_MAP: &str = "_maps/templates/lazy_templates/wizard_den.dmm";
pub const WIZARD_START: &str = "/obj/effect/landmark/start/wizard";
pub const SPELLBOOK: &str = "/obj/item/spellbook";
pub const SCROLL: &str = "/obj/item/teleportation_scroll";
pub const APPRENTICE_SCROLL: &str = "/obj/item/teleportation_scroll/apprentice";
pub const CONTRACT: &str = "/obj/item/antag_spawner/contract";
const WIZROBE: &str = "/obj/item/clothing/suit/wizrobe";
const WIZARD_HAT: &str = "/obj/item/clothing/head/wizard";
const MAGIC_SANDALS: &str = "/obj/item/clothing/shoes/sandal/magic";
const LIGHTPURPLE: &str = "/obj/item/clothing/under/color/lightpurple";
const HEADSET: &str = "/obj/item/radio/headset";
const STAFF: &str = "/obj/item/staff";
const SURVIVAL_BOX: &str = "/obj/item/storage/box/survival";
const WAND_BELT: &str = "/obj/item/storage/belt/wands/full";
/// `wands/full/create_wands`.
const BELT_WANDS: [&str; 7] = [
    "/obj/item/gun/magic/wand/death",
    "/obj/item/gun/magic/wand/resurrection",
    "/obj/item/gun/magic/wand/polymorph",
    "/obj/item/gun/magic/wand/teleport",
    "/obj/item/gun/magic/wand/door",
    "/obj/item/gun/magic/wand/fireball",
    "/obj/item/gun/magic/wand/shrink",
];
const ANTAG_HUD_DMI: &str = "icons/mob/huds/antag_hud.dmi";

const OFFENSIVE: &str = "Наступление";
const DEFENSIVE: &str = "Защита";
const MOBILITY: &str = "Мобильность";
const ASSISTANCE: &str = "Поддержка";
const RITUALS: &str = "Ритуалы";
/// `DYNAMIC_TIER_HIGH`: Summon Events needs a high chaos round.
const DYNAMIC_TIER_HIGH: u8 = 4;

/// What an entry gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Spell(Spell),
    /// `/datum/spellbook_entry/item`: summoned into the hands.
    Item(&'static str),
    /// `/datum/spellbook_entry/summon`: a station-wide ritual.
    Ritual(Ritual),
}

/// The ported `/datum/spellbook_entry/summon` rituals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ritual {
    /// `/datum/spellbook_entry/summon/guns` (`crate::antag::survivalist`).
    SummonGuns,
    SummonEvents,
}

/// A `/datum/spellbook_entry`.
#[derive(Clone, Copy, Debug)]
pub struct EntryDef {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub category: &'static str,
    pub cost: u32,
    pub kind: EntryKind,
}

impl EntryDef {
    /// `limit`: a spell's `spell_max_level`, items none, Summon Events 5 (each cast
    /// intensifies it).
    pub fn limit(&self) -> Option<u32> {
        match self.kind {
            EntryKind::Spell(spell) => Some(u32::from(spell.def().max_level)),
            EntryKind::Item(_) => None,
            EntryKind::Ritual(Ritual::SummonEvents) => Some(5),
            EntryKind::Ritual(Ritual::SummonGuns) => Some(1),
        }
    }

    /// Items are not refundable in the book.
    pub fn refundable(&self) -> bool {
        matches!(self.kind, EntryKind::Spell(_))
    }

    pub fn buy_word(&self) -> &'static str {
        match self.kind {
            EntryKind::Spell(_) => "Выучить",
            EntryKind::Item(_) => "Призвать",
            EntryKind::Ritual(_) => "Провести",
        }
    }
}

const fn spell(
    id: &'static str,
    name: &'static str,
    category: &'static str,
    cost: u32,
    spell: Spell,
    desc: &'static str,
) -> EntryDef {
    EntryDef {
        id,
        name,
        desc,
        category,
        cost,
        kind: EntryKind::Spell(spell),
    }
}

const fn item(
    id: &'static str,
    name: &'static str,
    category: &'static str,
    cost: u32,
    path: &'static str,
    desc: &'static str,
) -> EntryDef {
    EntryDef {
        id,
        name,
        desc,
        category,
        cost,
        kind: EntryKind::Item(path),
    }
}

/// The book's entries (`subtypesof(/datum/spellbook_entry)` that are ported), tg's order.
pub const ENTRIES: [EntryDef; 40] = [
    spell(
        "/datum/spellbook_entry/fireball",
        "Fireball",
        OFFENSIVE,
        2,
        Spell::Fireball,
        "Выпускает в цель взрывной огненный шар. Считается классическим среди всех волшебников.",
    ),
    spell(
        "/datum/spellbook_entry/spell_cards",
        "Spell Cards",
        OFFENSIVE,
        2,
        Spell::SpellCards,
        "Пылающие жаром быстрые самонаводящиеся карты. Отправляйте своих врагов в теневую \
         реальность с помощью их мистической силы!",
    ),
    spell(
        "/datum/spellbook_entry/disintegrate",
        "Smite",
        OFFENSIVE,
        2,
        Spell::Smite,
        "Заряжает вашу руку нечестивой энергией, которая может быть использована для того, \
         чтобы заставить тронутую жертву жестоко взорваться.",
    ),
    spell(
        "/datum/spellbook_entry/blind",
        "Blind",
        OFFENSIVE,
        1,
        Spell::Blind,
        "Временно ослепляет одну цель.",
    ),
    spell(
        "/datum/spellbook_entry/tie_shoes",
        "Tie Shoes",
        OFFENSIVE,
        1,
        Spell::UntieShoes,
        "This unassuming spell first unties, then knots the target's shoes. While weak at first \
         glance, each upgrade quietens the spell, allowing it to untie laceless footwear and \
         even summon shoes to knot!",
    ),
    spell(
        "/datum/spellbook_entry/lightningbolt",
        "Lightning Bolt",
        OFFENSIVE,
        1,
        Spell::LightningBolt,
        "Выпустите молнию в своих врагов! Она перепрыгивает между целями, но не может сбить их \
         с ног.",
    ),
    spell(
        "/datum/spellbook_entry/barnyard",
        "Barnyard Curse",
        OFFENSIVE,
        2,
        Spell::BarnyardCurse,
        "Это заклинание обрекает неудачливую душу на обладание речью и чертами лица домашнего \
         скота.",
    ),
    spell(
        "/datum/spellbook_entry/scream_for_me",
        "Scream For Me",
        OFFENSIVE,
        1,
        Spell::ScreamForMe,
        "Садистско-кровожадное заклинание, наносящее многочисленные тяжелые кровоточащие раны \
         по всему телу жертвы.",
    ),
    item(
        "/datum/spellbook_entry/item/staffchaos",
        "Staff of Chaos",
        OFFENSIVE,
        2,
        "/obj/item/gun/magic/staff/chaos",
        "Капризный инструмент, который может стрелять всеми видами магии без всякой причины. \
         Не рекомендуется использовать его на дорогих вам людях.",
    ),
    spell(
        "/datum/spellbook_entry/magicm",
        "Magic Missile",
        DEFENSIVE,
        2,
        Spell::MagicMissile,
        "Выпускает несколько медленно движущихся магических снарядов по ближайшим целям.",
    ),
    spell(
        "/datum/spellbook_entry/disabletech",
        "Disable Tech",
        DEFENSIVE,
        1,
        Spell::DisableTech,
        "Отключает все оружие, камеры и большинство других устройств в радиусе действия.",
    ),
    spell(
        "/datum/spellbook_entry/repulse",
        "Repulse",
        DEFENSIVE,
        2,
        Spell::Repulse,
        "Отбрасывает все вокруг пользователя.",
    ),
    spell(
        "/datum/spellbook_entry/smoke",
        "Smoke",
        DEFENSIVE,
        1,
        Spell::Smoke,
        "Порождает облако удушливого дыма на вашем месте.",
    ),
    spell(
        "/datum/spellbook_entry/forcewall",
        "Force Wall",
        DEFENSIVE,
        1,
        Spell::Forcewall,
        "Создайте магический барьер, через который сможете пройти только вы.",
    ),
    spell(
        "/datum/spellbook_entry/duffelbag",
        "Bestow Cursed Duffel Bag",
        DEFENSIVE,
        1,
        Spell::DuffelCurse,
        "Проклятие, прочно прикрепляющее к спине цели демонический вещмешок. Сумка будет \
         периодически наносить урон тому, к кому она прикреплена, если ее не кормить регулярно, \
         и независимо от того, кормили ее или нет, она будет значительно замедлять передвижение \
         того, кто ее носит.",
    ),
    item(
        "/datum/spellbook_entry/item/staffhealing",
        "Staff of Healing",
        DEFENSIVE,
        1,
        "/obj/item/gun/magic/staff/healing",
        "Альтруистический посох, способный исцелять хромых и воскрешать мертвых.",
    ),
    item(
        "/datum/spellbook_entry/item/wands",
        "Wand Assortment",
        DEFENSIVE,
        2,
        WAND_BELT,
        "Коллекция палочек, позволяющих использовать их в самых разных целях. У палочек \
         ограниченное количество зарядов, поэтому будьте осторожны при их использовании. \
         Поставляется в удобном поясе или модной бандольере, если пояс уже экипирован.",
    ),
    spell(
        "/datum/spellbook_entry/mindswap",
        "Mindswap",
        MOBILITY,
        2,
        Spell::MindSwap,
        "Позволяет вам поменяться телами с целью, находящейся рядом с вами. Вы оба заснете, \
         когда это произойдет, и будет совершенно очевидно, что вы - тело цели, если кто-то \
         увидит, как вы это делаете..",
    ),
    spell(
        "/datum/spellbook_entry/knock",
        "Knock",
        MOBILITY,
        1,
        Spell::Knock,
        "Открывает ближайшие двери и шкафы.",
    ),
    spell(
        "/datum/spellbook_entry/blink",
        "Blink",
        MOBILITY,
        2,
        Spell::Blink,
        "Случайным образом телепортирует вас на небольшое расстояние.",
    ),
    spell(
        "/datum/spellbook_entry/teleport",
        "Teleport",
        MOBILITY,
        2,
        Spell::Teleport,
        "Телепортирует вас в выбранную вами область.",
    ),
    spell(
        "/datum/spellbook_entry/jaunt",
        "Ethereal Jaunt",
        MOBILITY,
        2,
        Spell::EtherealJaunt,
        "Превращает вас в эфирную форму, временно делая вас невидимым и способным проходить \
         сквозь стены.",
    ),
    spell(
        "/datum/spellbook_entry/swap",
        "Swap",
        MOBILITY,
        1,
        Spell::Swap,
        "Поменяйтесь местами с любой живой целью в пределах девяти плиток. Нажмите ПКМ, чтобы \
         отметить вторую цель. Вы всегда будете меняться местами с основной целью.",
    ),
    item(
        "/datum/spellbook_entry/item/staffdoor",
        "Staff of Door Creation",
        MOBILITY,
        1,
        "/obj/item/gun/magic/staff/door",
        "Особый посох, способный превращать твердые стены в украшенные двери. Пригодится для \
         передвижения при отсутствии другого вида передвижения. Не работает со стеклом.",
    ),
    spell(
        "/datum/spellbook_entry/summonitem",
        "Summon Item",
        ASSISTANCE,
        1,
        Spell::SummonItem,
        "Возвращает в вашу руку ранее отмеченный предмет из любой точки вселенной.",
    ),
    spell(
        "/datum/spellbook_entry/charge",
        "Charge",
        ASSISTANCE,
        1,
        Spell::Charge,
        "Это заклинание можно использовать для подзарядки самых разных предметов в ваших руках, \
         от магических артефактов до электрических компонентов. Креативный волшебник может даже \
         использовать его, чтобы наделить магической силой своего товарища.",
    ),
    item(
        "/datum/spellbook_entry/item/contract",
        "Contract of Apprenticeship",
        ASSISTANCE,
        2,
        CONTRACT,
        "Магический контракт, привязывающий ученика волшебника к вашей службе, при \
         использовании вызовет его на вашу сторону.",
    ),
    spell(
        "/datum/spellbook_entry/summon_simians",
        "Summon Simians",
        OFFENSIVE,
        2,
        Spell::Simian,
        "Это заклинание проникает глубоко в элементальный план бананов (обезьяньих, а не клоунских) и вызывает первобытных обезьян и малых горилл, которые тут же выходят из себя и нападают на все вокруг. Веселье! Их слабые, легко манипулируемые умы будут убеждены, что вы один из их союзников, но только на минуту. Если только вы не обезьяна.",
    ),
    spell(
        "/datum/spellbook_entry/teslablast",
        "Tesla Blast",
        OFFENSIVE,
        2,
        Spell::TeslaBlast,
        "Зарядите заряд тесла-дуги и выпустите его в случайную ближайшую цель! Пока она заряжается, вы можете свободно перемещаться. Дуга проскакивает между целями и может сбить их с ног.",
    ),
    spell(
        "/datum/spellbook_entry/infinite_guns",
        "Lesser Summon Guns",
        OFFENSIVE,
        3,
        Spell::InfiniteGuns,
        "Зачем перезаряжаться, если у вас бесконечное оружие? Вызывает нескончаемый поток винтовок с затвором, которые наносят небольшой урон, но сбивают цели с ног. Изучив это заклинание, вы не сможете выучить Arcane Barrage.",
    ),
    spell(
        "/datum/spellbook_entry/arcane_barrage",
        "Arcane Barrage",
        OFFENSIVE,
        3,
        Spell::ArcaneBarrage,
        "Выпустите в противников поток магической энергии с помощью этого (мощного) заклинания. Наносит гораздо больше урона, чем Lesser Summon Guns, но не сбивает цели с ног. Для использования требуются обе свободные руки. Изучив это заклинание, вы не сможете выучить Lesser Summon Gun.",
    ),
    spell(
        "/datum/spellbook_entry/the_traps",
        "The Traps!",
        DEFENSIVE,
        1,
        Spell::TheTraps,
        "Вызовите вокруг себя несколько ловушек. Они нанесут урон и разозлят любых врагов, которые на них наступят.",
    ),
    spell(
        "/datum/spellbook_entry/bees",
        "Lesser Summon Bees",
        DEFENSIVE,
        2,
        Spell::Bees,
        "Это заклинание магически бьет по транспространственному улью, мгновенно вызывая рой пчел в ваше местоположение. Эти пчелы НЕ дружелюбны ко кому-либо.",
    ),
    spell(
        "/datum/spellbook_entry/spellpacket",
        "Thrown Lightning",
        DEFENSIVE,
        2,
        Spell::SpellPacket,
        "Выкованный из мистической энергии, мешочек чистой силы, известный как мешочек заклинаний, появится в вашей руке и при броске оглушит цель.",
    ),
    spell(
        "/datum/spellbook_entry/shapeshift",
        "Wild Shapeshift",
        ASSISTANCE,
        1,
        Spell::WildShapeshift,
        "Примите на время облик другого существа, чтобы использовать его способности. После того как вы сделали свой выбор, его нельзя изменить.",
    ),
    item(
        "/datum/spellbook_entry/item/bloodbottle",
        "Bottle of Blood",
        ASSISTANCE,
        2,
        "/obj/item/antag_spawner/slaughter_demon",
        "Бутылка с магической кровью, запах которой привлекает внепространственных существ, если ее разбить. Но будьте осторожны, существа, вызываемые магией крови, неизбирательны в своих убийствах, и вы сами можете стать жертвой.",
    ),
    item(
        "/datum/spellbook_entry/item/hugbottle",
        "Bottle of Tickles",
        ASSISTANCE,
        1,
        "/obj/item/antag_spawner/slaughter_demon/laughter",
        "Бутылка с волшебным напитком, запах которого притягивает очаровательных внепространственных существ, если его разбить. Эти существа похожи на демонов резни, но они не убивают своих жертв навсегда, вместо этого помещая их во внепространственный мир обьятий, из которого они освобождаются после смерти демона. Хаотично, но не окончательно деструктивно. С другой стороны, реакция экипажа может быть очень разрушительной.",
    ),
    item(
        "/datum/spellbook_entry/item/runic_scepter",
        "Scepter of Vendormancy",
        ASSISTANCE,
        2,
        runic::SCEPTER,
        "Скипетр, содержащий силу Рунической Вендормантии. Он может вызвать до 3 рунических вендоров, которые со временем разлагаются, но могут быть брошены в противников или непосредственно взорваны. Если заряды кончатся, после длительного периода времени они восстановятся.",
    ),
    EntryDef {
        id: "/datum/spellbook_entry/summon/guns",
        name: "Summon Guns",
        desc: "Нет ничего плохого в том, чтобы вооружить команду сумасшедших, которые только и \
               ждут повода, чтобы убить вас. Но велика вероятность, что они сперва перестреляют \
               друг друга.",
        category: RITUALS,
        cost: 2,
        kind: EntryKind::Ritual(Ritual::SummonGuns),
    },
    EntryDef {
        id: "/datum/spellbook_entry/summon/events",
        name: "Summon Events",
        desc: "Подтолкните закон Мерфи и замените все события на специальные магические, которые \
               запутают и собьют с толку всех. Многократное использование увеличивает частоту \
               этих событий.",
        category: RITUALS,
        cost: 2,
        kind: EntryKind::Ritual(Ritual::SummonEvents),
    },
];

/// A `wizard_loadout` (`Loadouts.tsx` `SingleLoadout`): the entries bought and how often.
#[derive(Clone, Copy, Debug)]
pub struct LoadoutDef {
    pub id: &'static str,
    pub name: &'static str,
    pub author: &'static str,
    pub blurb: &'static str,
    pub icon: &'static str,
    pub entries: &'static [(&'static str, u32)],
}

/// `WIZARD_LOADOUT_*`, the book's order.
pub const LOADOUTS: [LoadoutDef; 4] = [
    LoadoutDef {
        id: "loadout_classic",
        name: "Классический Волшебник",
        author: "Архиканцлер Грей",
        blurb: "Это классический волшебник, безумно популярный в 2550-х годах. Включает \
                Fireball, Magic Missile, Ei Nath и Ethereal Jaunt. Каждую часть этого набора \
                легко использовать.",
        icon: "fire",
        entries: &[
            ("/datum/spellbook_entry/fireball", 1),
            ("/datum/spellbook_entry/magicm", 1),
            ("/datum/spellbook_entry/disintegrate", 1),
            ("/datum/spellbook_entry/jaunt", 2),
        ],
    },
    LoadoutDef {
        id: "loadout_hammer",
        name: "Сила Мьёльнира",
        author: "Егудиэль Миродрожатель",
        blurb: "Сила могучего Мьёльнира! Лучше не терять его. Этот набор включает Summon Item, \
                Mutate, Blink, Force Wall, Tesla Blast и Mjolnir. Mutate - ваша утилита в этом \
                случае.",
        icon: "hammer",
        entries: &[
            ("/datum/spellbook_entry/item/mjolnir", 1),
            ("/datum/spellbook_entry/summonitem", 1),
            ("/datum/spellbook_entry/mutate", 1),
            ("/datum/spellbook_entry/forcewall", 1),
            ("/datum/spellbook_entry/blink", 1),
            ("/datum/spellbook_entry/teslablast", 1),
        ],
    },
    LoadoutDef {
        id: "loadout_army",
        name: "Фантастическая Армия",
        author: "Просперо Зачарованный Камень",
        blurb: "Зачем убивать, когда другие с радостью сделают это за вас? Примите хаос: \
                Soulshards, Staff of Change, Necro Stone, Teleport и Jaunt!",
        icon: "pastafarianism",
        entries: &[
            ("/datum/spellbook_entry/item/soulstones", 1),
            ("/datum/spellbook_entry/item/staffchange", 1),
            ("/datum/spellbook_entry/item/necrostone", 1),
            ("/datum/spellbook_entry/teleport", 1),
            ("/datum/spellbook_entry/jaunt", 1),
        ],
    },
    LoadoutDef {
        id: "loadout_tap",
        name: "Похититель Душ",
        author: "Том Пустой",
        blurb: "Примите тьму и воспользуйтесь своей душой. Используйте мощные заклинания, такие \
                как Ei Nath, меняя тела с Mind Swap и начиная Soul Tap заново.",
        icon: "skull",
        entries: &[
            ("/datum/spellbook_entry/tap", 1),
            ("/datum/spellbook_entry/disintegrate", 1),
            ("/datum/spellbook_entry/fleshtostone", 1),
            ("/datum/spellbook_entry/mindswap", 1),
            ("/datum/spellbook_entry/knock", 1),
            ("/datum/spellbook_entry/teleport", 1),
        ],
    },
];

/// `semi_random_bonus`, `full_random_bonus`.
pub const SEMI_RANDOM_BONUS: u32 = 2;
pub const FULL_RANDOM_BONUS: u32 = 5;

pub fn entry(id: &str) -> Option<(usize, &'static EntryDef)> {
    ENTRIES.iter().enumerate().find(|(_, e)| e.id == id)
}

/// The apprentice schools (`APPRENTICE_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum School {
    Destruction,
    Bluespace,
    Healing,
    Robeless,
}

impl School {
    pub const ALL: [School; 4] = [
        School::Destruction,
        School::Bluespace,
        School::Healing,
        School::Robeless,
    ];

    /// The `APPRENTICE_*` key.
    pub fn key(self) -> &'static str {
        match self {
            School::Destruction => "destruction",
            School::Bluespace => "bluespace",
            School::Healing => "healing",
            School::Robeless => "robeless",
        }
    }

    /// `apprentice/equip_wizard`: the spells taught.
    pub fn spells(self) -> &'static [Spell] {
        match self {
            School::Destruction => &[Spell::MagicMissile, Spell::Fireball],
            School::Bluespace => &[Spell::Teleport, Spell::EtherealJaunt],
            School::Healing => &[Spell::Charge, Spell::Forcewall],
            School::Robeless => &[Spell::Knock, Spell::MindSwap],
        }
    }

    fn lesson(self, master: &str) -> String {
        match self {
            School::Destruction => format!(
                "Однако ваша служба не прошла даром. Учась у {master}, вы выучили мощные, \
                 разрушительные заклинания. Вы можете использовать заклинания «Magic Missile» и \
                 «Fireball»."
            ),
            School::Bluespace => format!(
                "Однако ваша служба не прошла даром. Учась у {master}, вы изучили заклинания \
                 перемещения, изменяющие реальность. Вы можете использовать заклинания «Teleport» \
                 и «Ethereal Jaunt»."
            ),
            School::Healing => format!(
                "Однако ваша служба не прошла даром. Учась у {master}, вы изучили \
                 жизненно-спасительные заклинания выживания. Вы можете использовать заклинания \
                 «Charge» и «Forcewall», а также владеете посохом исцеления."
            ),
            School::Robeless => format!(
                "Однако ваша служба не прошла даром. Учась у {master}, Вы выучили скрытные \
                 заклинания, не нуждающиеся в магических одеяниях. Вы можете использовать \
                 заклинания «Knock» и «Mindswap»."
            ),
        }
    }
}

/// A wizard objective.
#[derive(Clone, Debug, PartialEq)]
pub enum WizardObjective {
    Common(Objective),
    /// `/datum/objective/survive`.
    Survive,
    /// The apprentice's `/datum/objective/protect` of its master.
    Protect {
        target: Entity,
        text: String,
    },
    /// `on_ritual_complete`: "Завершите Великий ритуал не менее семи раз."
    RitualDone,
    /// `submit_player_objective`'s `/datum/objective/custom` (always completed).
    Custom(String),
}

impl WizardObjective {
    pub fn explanation(&self) -> String {
        match self {
            Self::Common(o) => o.explanation.clone(),
            Self::Survive => "Оставайтесь в живых до самого конца.".to_owned(),
            Self::Protect { text, .. } => text.clone(),
            Self::RitualDone => "Завершите Великий ритуал не менее семи раз.".to_owned(),
            Self::Custom(text) => text.clone(),
        }
    }

    pub fn check_completion(&self, world: &World, owner: Entity, end: RoundEnd) -> bool {
        match self {
            Self::Common(o) => o.check_completion(world, &[owner], end),
            Self::Survive => considered_alive(world, owner),
            Self::RitualDone | Self::Custom(_) => true,
            Self::Protect { target, .. } => considered_alive(world, *target),
        }
    }
}

/// The wizard (or apprentice, or imposter) antagonist datum, on its body.
#[derive(Component, Clone, Debug)]
pub struct Wizard {
    pub key: String,
    /// The apprentice's (and imposter's) `master`.
    pub master: Option<Entity>,
    pub school: Option<School>,
    pub objectives: Vec<WizardObjective>,
    /// `GLOB.wizard_spellbook_purchases_by_key`: entry name and times.
    pub purchases: Vec<(&'static str, u32)>,
    /// `/datum/antagonist/wizard/apprentice/imposter`.
    pub imposter: bool,
    /// `can_assign_self_objectives`: only the wizard itself, once.
    pub can_assign_self_objectives: bool,
}

impl Wizard {
    pub fn antag_name(&self) -> &'static str {
        if self.imposter {
            IMPOSTER_NAME
        } else if self.master.is_some() {
            APPRENTICE_NAME
        } else {
            WIZARD_NAME
        }
    }

    fn objective_infos(&self) -> Vec<ObjectiveInfo> {
        self.objectives
            .iter()
            .enumerate()
            .map(|(i, o)| ObjectiveInfo {
                count: i as u32 + 1,
                explanation: o.explanation(),
                complete: false,
            })
            .collect()
    }
}

/// `/datum/antagonist/wizard_minion`: served the wizard `master` (a necromantic stone's thrall,
/// a wizard's guardian).
#[derive(Component, Clone, Debug)]
pub struct WizardMinion {
    pub key: String,
    pub master: Entity,
    /// "Служи <master>".
    pub objective: String,
}

/// The wizard team `mob` belongs to, by its master wizard (`wiz_team.master_wizard`).
pub fn team_master(
    mob: Entity,
    wizard: Option<&Wizard>,
    minion: Option<&WizardMinion>,
) -> Option<Entity> {
    match (wizard, minion) {
        (Some(w), _) => Some(w.master.unwrap_or(mob)),
        (None, Some(m)) => Some(m.master),
        (None, None) => None,
    }
}

/// `/obj/item/spellbook`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Spellbook {
    /// `owner`: the mind (body) it is bound to.
    pub owner: Option<Entity>,
    pub owner_name: String,
    pub uses: u32,
    pub refunds_allowed: bool,
    /// Each entry's `times`, in [`ENTRIES`] order.
    pub times: Vec<u32>,
    /// `prepare_spells`' `can_be_purchased()` of the rituals: the round was high chaos when the
    /// book was made (and `NO_SUMMON_EVENTS` is off, as in BandaStation's config).
    pub rituals: bool,
}

impl Spellbook {
    /// `entries`: what the book offers, with each one's index in [`ENTRIES`].
    pub fn entries(&self) -> impl Iterator<Item = (usize, &'static EntryDef)> + '_ {
        ENTRIES
            .iter()
            .enumerate()
            .filter(|(_, e)| self.rituals || !matches!(e.kind, EntryKind::Ritual(_)))
    }

    pub fn offers(&self, i: usize) -> bool {
        self.entries().any(|(j, _)| j == i)
    }

    /// Every entry of `loadout` is in the book (the others come with their ports).
    pub fn has_loadout(&self, loadout: &LoadoutDef) -> bool {
        loadout
            .entries
            .iter()
            .all(|(id, _)| entry(id).is_some_and(|(i, _)| self.offers(i)))
    }
}

impl Default for Spellbook {
    fn default() -> Self {
        Self {
            owner: None,
            owner_name: String::new(),
            uses: SPELLBOOK_USES,
            refunds_allowed: true,
            times: vec![0; ENTRIES.len()],
            rituals: false,
        }
    }
}

/// `/obj/item/antag_spawner/contract`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApprenticeContract {
    pub used: bool,
    /// Calling an apprentice (the ghost poll is open).
    pub polling: bool,
}

impl ServerUi for ApprenticeContractUi {
    type Source = &'static ApprenticeContract;
    type UserParam = ();
    type Act = School;

    fn static_data(_: &ApprenticeContract) {}

    fn data(_: &ApprenticeContract, _: Entity, _: &()) {}

    fn parse_act(action: &str, params: &UiParams) -> Result<School, UiReject> {
        if action != BUY {
            return Err(UiReject::UnknownAction);
        }
        params
            .get("school")
            .and_then(|k| School::ALL.into_iter().find(|s| s.key() == k))
            .ok_or_else(|| UiReject::BadParams("school: expected an apprentice school".into()))
    }
}

/// Insert before `GameServerPlugin` to say where the den template comes from.
#[derive(Resource, Clone, Debug, Default)]
pub struct WizardConfig {
    /// `None`: [`DEN_MAP`] of the BYOND checkout, with a real station map.
    pub den: Option<PathBuf>,
}

/// The den loaded with the station: its level and its wizard start tiles.
#[derive(Resource, Clone, Debug, Default)]
pub struct WizardDen {
    pub z: Option<u16>,
    pub spawns: Vec<TilePos>,
    next: usize,
}

#[derive(Resource, Clone)]
struct DenCandidate(PathBuf);

#[derive(Resource, Clone)]
struct DenTemplate(PathBuf);

/// `GLOB.wizard_first`, `GLOB.wizard_second`.
#[derive(Resource, Default)]
struct WizardNames {
    first: Vec<String>,
    second: Vec<String>,
}

#[derive(Resource)]
struct WizardRng(Rng);

/// A prompt of a wizard waiting for its answer.
#[derive(Component, Clone, Copy, Debug)]
enum WizardPrompt {
    /// `rename_wizard`: the default name.
    Rename,
    /// `submit_player_objective`.
    CustomObjective,
}

#[derive(Component, Clone, Debug)]
struct RenameDefault(String);

/// A minion's panel (tg's default `AntagInfoGeneric`).
pub struct MinionInfoWindow;

impl UiInterface for MinionInfoWindow {
    const NAME: &'static str = crate::antag::cult::AntagInfoGenericUi::NAME;
    type Data = ();
    type StaticData = crate::antag::BrotherInfo;
}

impl ServerUi for MinionInfoWindow {
    type Source = &'static WizardMinion;
    type UserParam = ();
    type Act = ();

    fn static_data(minion: &WizardMinion) -> crate::antag::BrotherInfo {
        crate::antag::BrotherInfo {
            antag_name: MINION_NAME.to_owned(),
            objectives: vec![ObjectiveInfo {
                count: 1,
                explanation: minion.objective.clone(),
                complete: false,
            }],
        }
    }

    fn data(_: &WizardMinion, _: Entity, _: &()) {}
}

/// A parsed `AntagInfoWizard` act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeObjectives;

impl ServerUi for AntagInfoWizardUi {
    type Source = (&'static Wizard, Option<&'static ritual::GrandRitual>);
    type UserParam = ();
    type Act = ChangeObjectives;

    fn static_data((wizard, _): (&Wizard, Option<&ritual::GrandRitual>)) -> WizardInfo {
        WizardInfo {
            objectives: wizard.objective_infos(),
            can_change_objective: wizard.can_assign_self_objectives,
        }
    }

    fn data(
        (_, ritual): (&Wizard, Option<&ritual::GrandRitual>),
        _: Entity,
        _: &(),
    ) -> WizardRitualInfo {
        ritual.map_or_else(WizardRitualInfo::default, |r| WizardRitualInfo {
            remaining: ritual::FINALE_COUNT.saturating_sub(r.times_completed),
            next_area: r.target_name.clone(),
        })
    }

    fn parse_act(action: &str, _: &UiParams) -> Result<ChangeObjectives, UiReject> {
        match action {
            CHANGE_OBJECTIVES => Ok(ChangeObjectives),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

/// A parsed spellbook act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellbookAct {
    Purchase(String),
    Refund(String),
    Loadout(&'static str),
    SemiRandomize,
    Randomize,
}

impl ServerUi for SpellbookUi {
    type Source = &'static Spellbook;
    type UserParam = ();
    type Act = SpellbookAct;

    fn static_data(book: &Spellbook) -> SpellbookStatic {
        let mut categories: Vec<String> = Vec::new();
        for (_, e) in book.entries() {
            if !categories.iter().any(|c| c == e.category) {
                categories.push(e.category.to_owned());
            }
        }
        SpellbookStatic {
            entries: book
                .entries()
                .map(|(_, e)| SpellbookEntry {
                    id: e.id.to_owned(),
                    name: e.name.to_owned(),
                    desc: e.desc.to_owned(),
                    category: e.category.to_owned(),
                    cost: e.cost,
                    refundable: e.refundable(),
                    buyword: e.buy_word().to_owned(),
                    requires_wizard_garb: matches!(e.kind, EntryKind::Spell(s)
                        if s.def().requirements & crate::spells::SPELL_REQUIRES_WIZARD_GARB != 0),
                    limit: e.limit(),
                })
                .collect(),
            categories,
            semi_random_bonus: SPELLBOOK_USES + SEMI_RANDOM_BONUS,
            full_random_bonus: SPELLBOOK_USES + FULL_RANDOM_BONUS,
            loadouts: LOADOUTS
                .iter()
                .filter(|l| book.has_loadout(l))
                .map(|l| LoadoutInfo {
                    id: l.id.to_owned(),
                    name: l.name.to_owned(),
                    author: l.author.to_owned(),
                    blurb: l.blurb.to_owned(),
                    icon: l.icon.to_owned(),
                })
                .collect(),
        }
    }

    fn data(book: &Spellbook, _: Entity, _: &()) -> SpellbookData {
        SpellbookData {
            owner: book.owner_name.clone(),
            points: book.uses,
            times: book
                .entries()
                .map(|(i, _)| book.times.get(i).copied().unwrap_or(0))
                .collect(),
            // `set_spell_info`: the spell's initial cooldown.
            cooldowns: book
                .entries()
                .map(|(_, e)| match e.kind {
                    EntryKind::Spell(s) => Some(s.def().cooldown as f32),
                    EntryKind::Item(_) | EntryKind::Ritual(_) => None,
                })
                .collect(),
        }
    }

    fn parse_act(action: &str, params: &UiParams) -> Result<SpellbookAct, UiReject> {
        let spellref = || {
            params
                .get("spellref")
                .filter(|r| entry(r).is_some())
                .map(str::to_owned)
                .ok_or_else(|| UiReject::BadParams("spellref: expected an entry".into()))
        };
        match action {
            PURCHASE => spellref().map(SpellbookAct::Purchase),
            REFUND => spellref().map(SpellbookAct::Refund),
            PURCHASE_LOADOUT => params
                .get("id")
                .and_then(|id| LOADOUTS.iter().find(|l| l.id == id))
                .map(|l| SpellbookAct::Loadout(l.id))
                .ok_or_else(|| UiReject::BadParams("id: expected a loadout".into())),
            SEMIRANDOMIZE => Ok(SpellbookAct::SemiRandomize),
            RANDOMIZE => Ok(SpellbookAct::Randomize),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

/// The wizard's `do_after`s (`crate::construction::Job::Wizard`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WizardJob {
    DrawRune,
    InvokeRune,
    SummonVendor(TilePos),
    RechargeScepter(Entity),
}

/// A finished [`WizardJob`].
pub fn complete(world: &mut World, mob: Entity, action: &crate::tools::DoAfter, job: WizardJob) {
    match job {
        WizardJob::DrawRune | WizardJob::InvokeRune => {
            ritual::complete_job(world, mob, action, job)
        }
        WizardJob::SummonVendor(_) => {
            if let Some(scepter) = action.item {
                runic::complete_job(world, mob, scepter, job);
            }
        }
        WizardJob::RechargeScepter(item) => runic::complete_job(world, mob, item, job),
    }
}

pub struct WizardPlugin;

impl Plugin for WizardPlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // The spellbook opens, the scroll of teleportation and the contract ask.
        app.add_click_handler(ClickPhase::AttackSelf, 700, |w, c| {
            crate::antag::wizard::server::attack_self(w, c.client, c.mob, c.target)
        });
        app.add_click_handler(ClickPhase::AttackSelf, 3301, |w, c| {
            runic::attack_self(w, c.client, c.mob, c.target)
        });
        app.add_click_handler(ClickPhase::HeldOnTarget, 3451, |w, c| {
            runic::held_on_target(w, c)
        });
        app.add_click_handler(ClickPhase::EmptyHand, 3451, ritual::interact);
        // A contract or demon bottle on the spellbook gives its points back.
        app.add_click_handler(ClickPhase::HeldOnTarget, 3461, |w, c| {
            c.held
                .is_some_and(|held| give_back(w, c.mob, c.target, held))
        });
        app.add_click_handler(ClickPhase::OtherHand, 1701, |w, c| {
            c.held
                .is_some_and(|held| give_back(w, c.mob, c.target, held))
        });
        if !app.world().contains_resource::<WizardConfig>() {
            app.init_resource::<WizardConfig>();
        }
        let config = app.world().resource::<WizardConfig>().clone();
        let den = config.den.or_else(|| {
            let map = app.world().get_resource::<MapLoadPlugin>()?;
            // Only with a real station map: fixture maps name `.dmm` files.
            map.maps.first().filter(|m| !m.ends_with(".dmm"))?;
            let path = map.source.join(DEN_MAP);
            ss13_data::exists(&path).then_some(path)
        });
        if let Some(den) = den {
            app.insert_resource(DenCandidate(den));
        }
        app.register_ui::<SpellbookUi>()
            .register_ui::<AntagInfoWizardUi>()
            .register_ui::<ApprenticeContractUi>()
            .register_ui::<MinionInfoWindow>()
            .init_resource::<WizardDen>()
            .add_systems(Startup, (load_names, find_den))
            .add_systems(Update, adopt_items)
            .add_systems(
                Update,
                (
                    open_info,
                    info_acts,
                    contract_acts,
                    book_acts,
                    prompt_answers.after(PromptSystems::Answer),
                    ritual::buttons,
                    ritual::finale_answers.after(PromptSystems::Answer),
                )
                    .in_set(UiSystems::Handle),
            )
            .add_systems(
                Update,
                (
                    runic::adopt,
                    (runic::ranged_clicks, runic::tick, ritual::tick)
                        .after(crate::click::ResolveClicks),
                ),
            );
    }

    /// The den loads with the station only when every type on it has a prototype (assets
    /// converted with it); prototypes exist from `ProtoPlugin::finish` on.
    fn finish(&self, app: &mut App) {
        let Some(den) = app
            .world()
            .get_resource::<DenCandidate>()
            .map(|d| d.0.clone())
        else {
            return;
        };
        let missing = missing_types(app.world(), &den);
        if !missing.is_empty() {
            warn!(
                "wizard den {} not loaded: no prototypes for {missing:?} (rerun `ss13-mapload \
                 convert`)",
                den.display()
            );
            return;
        }
        info!("wizard den template {}", den.display());
        let world = app.world_mut();
        match world.get_resource_mut::<ShuttleTemplates>() {
            Some(mut templates) => templates.0.push(den.clone()),
            None => {
                world.insert_resource(ShuttleTemplates(vec![den.clone()]));
            }
        }
        app.insert_resource(DenTemplate(den));
    }
}

// ---------------------------------------------------------------------------------------------
// Helpers

use crate::tools::tell_mob as chat_to;

#[cfg(test)]
mod tests;
