//! The space wizard (tg `/datum/antagonist/wizard`, `code/modules/antagonists/wizard/`): a
//! Wizard Federation magician who starts in its den, buys spells and artefacts from its
//! spellbook and teleports onto the station. [`server`] is the antagonist, its den, book and
//! apprentices; [`client`] draws the spellbook; the spells are `crate::spells`.
//!
//! - `Spellbook` (`Spellbook/index.tsx`): the entries by category with their cost, cooldown and
//!   whether they need the robes; `act('purchase', { spellref })`, `act('refund', { spellref })`.
//! - `AntagInfoWizard` (`AntagInfoWizard.tsx`): the objectives, the "Declare Personal Quest"
//!   button (`act('change_objectives')`), the Grand Ritual's progress and the book's guide.
//! - `AntagInfoDemon` (`AntagInfoDemon.tsx`): the slaughter and laughter demons' panel
//!   (`crate::antag::slaughter`).
//! - The book's loadouts (`act('purchase_loadout', { id })`) and randomizing
//!   (`act('semirandomize')`, `act('randomize')`).
//! - The teleport destinations, the apprentice's school and the wizard's name are tgui prompts.

use serde::{Deserialize, Serialize};
use ss13_tgui::UiInterface;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod server;

/// tg `ROLE_WIZARD`, `ROLE_WIZARD_MIDROUND`: the `be_special` keys of the roundstart and the
/// midround wizard (the midround one also answers apprentice contracts).
pub const ROLE_WIZARD: &str = "Wizard";
pub const ROLE_WIZARD_MIDROUND: &str = "Wizard (Midround)";

/// `act('purchase', { spellref })`, `act('refund', { spellref })`.
pub const PURCHASE: &str = "purchase";
pub const REFUND: &str = "refund";
pub const PURCHASE_LOADOUT: &str = "purchase_loadout";
pub const SEMIRANDOMIZE: &str = "semirandomize";
pub const RANDOMIZE: &str = "randomize";
/// `/datum/antagonist/ui_act` `change_objectives`.
pub const CHANGE_OBJECTIVES: &str = "change_objectives";

/// The wizard's (and apprentice's) info panel.
pub struct AntagInfoWizardUi;

impl UiInterface for AntagInfoWizardUi {
    const NAME: &'static str = "AntagInfoWizard";
    type Data = WizardRitualInfo;
    type StaticData = WizardInfo;
}

/// `/datum/antagonist/wizard/ui_static_data`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WizardInfo {
    pub objectives: Vec<crate::antag::ObjectiveInfo>,
    pub can_change_objective: bool,
}

/// `ui_data` `ritual`: `next_area` is empty without a ritual (the apprentice's).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WizardRitualInfo {
    pub remaining: u32,
    pub next_area: String,
}

/// The contract of apprenticeship (`ApprenticeContract.tsx`): `act('buy', { school })`.
pub struct ApprenticeContractUi;

impl UiInterface for ApprenticeContractUi {
    const NAME: &'static str = "ApprenticeContract";
    type Data = ();
    type StaticData = ();
}

pub const BUY: &str = "buy";
/// `ALL_APPRENTICE_TYPES`, the window's order.
pub const APPRENTICE_SCHOOLS: [&str; 4] = ["destruction", "bluespace", "healing", "robeless"];

/// The slaughter and laughter demons' info panel.
pub struct AntagInfoDemonUi;

impl UiInterface for AntagInfoDemonUi {
    const NAME: &'static str = "AntagInfoDemon";
    type Data = ();
    type StaticData = DemonInfo;
}

/// `/datum/antagonist/slaughter/ui_static_data`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DemonInfo {
    pub fluff: String,
    pub objectives: Vec<crate::antag::ObjectiveInfo>,
    pub explain_attack: bool,
}

/// A book loadout (`Loadouts.tsx` `SingleLoadout`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadoutInfo {
    pub id: String,
    pub name: String,
    pub author: String,
    pub blurb: String,
    pub icon: String,
}

/// The wizard's spellbook.
pub struct SpellbookUi;

impl UiInterface for SpellbookUi {
    const NAME: &'static str = "Spellbook";
    type Data = SpellbookData;
    type StaticData = SpellbookStatic;
}

/// One `/datum/spellbook_entry` (`ui_static_data` `entries`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpellbookEntry {
    /// The `spellref` of its acts.
    pub id: String,
    pub name: String,
    pub desc: String,
    /// `cat`.
    pub category: String,
    pub cost: u32,
    pub refundable: bool,
    pub buyword: String,
    pub requires_wizard_garb: bool,
    /// Purchases allowed (`limit`); `None`: no limit.
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpellbookStatic {
    pub entries: Vec<SpellbookEntry>,
    /// The categories in the book's order.
    pub categories: Vec<String>,
    /// `initial(uses) + semi_random_bonus`, `initial(uses) + full_random_bonus`.
    pub semi_random_bonus: u32,
    pub full_random_bonus: u32,
    /// The loadouts whose entries are all in the book.
    pub loadouts: Vec<LoadoutInfo>,
}

/// `ui_data`, with the entries' `times` and `cooldown` (tg sends them as static data).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpellbookData {
    pub owner: String,
    pub points: u32,
    /// Per entry, in [`SpellbookStatic::entries`] order.
    pub times: Vec<u32>,
    /// A spell's cooldown at the caster's level, seconds.
    pub cooldowns: Vec<Option<f32>>,
}

impl SpellbookData {
    /// `SpellTabDisplay`'s buy button: enough points and under the limit.
    pub fn can_buy(&self, i: usize, entry: &SpellbookEntry) -> bool {
        let times = self.times.get(i).copied().unwrap_or(0);
        self.points >= entry.cost && entry.limit.is_none_or(|l| times < l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buying_needs_points_and_room() {
        let entry = SpellbookEntry {
            cost: 2,
            limit: Some(1),
            ..Default::default()
        };
        let mut data = SpellbookData {
            points: 2,
            times: vec![0],
            ..Default::default()
        };
        assert!(data.can_buy(0, &entry));
        data.times[0] = 1;
        assert!(!data.can_buy(0, &entry));
        data.times[0] = 0;
        data.points = 1;
        assert!(!data.can_buy(0, &entry));
    }
}
