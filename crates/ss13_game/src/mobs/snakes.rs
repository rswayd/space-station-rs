//! Snakes (server), after tg `space_fauna/snake/` and BandaStation's syndicate snakes
//! (`modular_bandastation/mobs/code/simple_animal/pets/snake_syndicate.dm`). Their tree, mouse
//! eating, taming, held form, swarming, vents and collars are the shared mob modules'.
//!
//! - `venomous`: a landed bite on a living target that is not dead, where the bitten zone is not
//!   under thick clothing (`try_inject`), injects the snake's venom: 4 u of toxin, the banded
//!   snake 2 u of cyanide, the harmless banded snake 0.4 u of milk.
//! - The banded snake's double examine (`examine_more`) gives a rhyme telling the dangerous from
//!   the harmless.
//! - A player's snake bites what it clicks (`UnarmedAttack` -> `melee_attack`).
//! - Syndicate snakes (`shh`): a touch gives a heart and "радостно шипит!", a blow "злобно
//!   шипит!"; their "Animal" verb "Помахать хвостом" spins them; Rouge wears her black HoS beret
//!   (`update_overlays`).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::IconIndex;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_shared::IconStateId;
use ss13_shared::chat::Span;
use ss13_tgui::server::{UiActed, UiSystems};

use crate::combat::CombatRng;
use crate::health::{Health, Stat};
use crate::zone::BodyZone;

const SNAKE: &str = "/mob/living/basic/snake";
const BANDED: &str = "/mob/living/basic/snake/banded";
const HARMLESS: &str = "/mob/living/basic/snake/banded/harmless";
const SYNDICATE: &str = "/mob/living/basic/snake/syndicate";
const ROUGE: &str = "/mob/living/basic/snake/syndicate/rouge";
const TOXIN: &str = "/datum/reagent/toxin";
const CYANIDE: &str = "/datum/reagent/toxin/cyanide";
const MILK: &str = "/datum/reagent/consumable/milk";
const ROUGE_DMI: &str = "modular_bandastation/mobs/icons/rouge_accessories.dmi";
const ROUGE_BERET: &str = "beret_hos_black";

/// `GAME_VERB_DESC(/mob/living/basic/snake/syndicate, chasetail, ...)`: category and name.
pub const VERB_TAB: &str = "Animal";
pub const VERB_CHASETAIL: &str = "Помахать хвостом";

const RHYMES_DANGEROUS: [&str; 4] = [
    "Yellow on red, it'll kill you dead.",
    "Black on yellow, nasty little fellow.",
    "Yellow on black, stay the hell back.",
    "Yellow on black, it's bound to attack.",
];
const RHYMES_HARMLESS: [&str; 4] = [
    "Red on yellow, friendly old fellow.",
    "Yellow on red, it's pretty good. Wait, that doesn't rhyme...",
    "Yellow on black, will not attack.",
    "Black on yellow, chill and mellow.",
];

/// A snake: its `venomous` reagent and `venom_dose`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Snake {
    pub venom: &'static str,
    pub dose: f32,
    pub syndicate: bool,
}

/// The `special_reagent` and `venom_dose` of snake type `path`.
pub fn venom_of(path: &str) -> Option<(&'static str, f32)> {
    if !is_under(path, SNAKE) {
        None
    } else if is_under(path, HARMLESS) {
        Some((MILK, 0.4))
    } else if is_under(path, BANDED) {
        Some((CYANIDE, 2.0))
    } else {
        Some((TOXIN, 4.0))
    }
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        snake_clicks
            .after(crate::click::ResolveClicks)
            .before(crate::health::HealthSystems),
    )
    .add_systems(Update, verbs.in_set(UiSystems::Handle));
}

pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    if let Some((venom, dose)) = venom_of(&def.path) {
        world.entity_mut(mob).insert(Snake {
            venom,
            dose,
            syndicate: is_under(&def.path, SYNDICATE),
        });
    }
}

/// A player's snake bites the living it clicks.
fn snake_clicks(world: &mut World, mut clicks: Local<MessageCursor<crate::click::ClickResolved>>) {
    let clicks: Vec<crate::click::ClickResolved> = clicks
        .read(world.resource::<Messages<crate::click::ClickResolved>>())
        .copied()
        .collect();
    for click in clicks {
        let (mob, target) = (click.mob, click.target);
        if world.get::<Snake>(mob).is_none()
            || mob == target
            || click.modifiers.right
            || world.get::<Stat>(mob) != Some(&Stat::Conscious)
            || world.get::<Health>(target).is_none()
        {
            continue;
        }
        super::defense::melee_attack(world, mob, target);
    }
}

/// `venomous/do_venom` after a landed bite on `zone`.
pub fn after_melee(world: &mut World, snake: Entity, target: Entity, zone: BodyZone) {
    let Some(s) = world.get::<Snake>(snake).copied() else {
        return;
    };
    if world.get::<Stat>(target).is_none_or(|s| *s == Stat::Dead)
        || !crate::botany::produce::can_inject_zone(world, target, zone)
    {
        return;
    }
    crate::medical::cyberimps::add_blood_reagent(world, target, s.venom, s.dose);
}

/// `banded/examine_more`.
pub fn examine_more_lines(world: &World, mob: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(path) = world
        .get::<super::BasicMob>(mob)
        .map(|b| b.def.path.as_str())
    else {
        return;
    };
    if !is_under(path, BANDED) {
        return;
    }
    // Examining has no mutable rng: the rhyme turns with the game time instead of `pick`.
    let i = (crate::tools::now(world) * 10.0) as usize % RHYMES_HARMLESS.len();
    lines.push((
        Span::Notice,
        "You examine the bands on the snake very closely...".to_owned(),
    ));
    if is_under(path, HARMLESS) {
        lines.push((Span::Info, RHYMES_HARMLESS[i].to_owned()));
        lines.push((Span::Notice, "This snake is not dangerous!".to_owned()));
    } else {
        lines.push((Span::Info, RHYMES_DANGEROUS[i].to_owned()));
        lines.push((Span::Notice, "This snake is dangerous!".to_owned()));
    }
}

/// The syndicate snake's `attack_hand` -> `shh`: a touch (`harm` false) or a blow.
pub fn touched(world: &mut World, mob: Entity, harm: bool) {
    if !world.get::<Snake>(mob).is_some_and(|s| s.syndicate)
        || world.get::<Stat>(mob) != Some(&Stat::Conscious)
    {
        return;
    }
    if harm {
        super::defense::emote(world, mob, "злобно шипит!");
    } else {
        super::defense::heart(world, mob);
        super::defense::emote(world, mob, "радостно шипит!");
    }
}

/// Rouge's `update_overlays`; `None` for every other mob.
pub fn overlays(world: &World, path: &str) -> Option<Vec<IconStateId>> {
    if !is_under(path, ROUGE) {
        return None;
    }
    Some(
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(ROUGE_DMI, ROUGE_BERET))
            .into_iter()
            .collect(),
    )
}

/// Whether `mob` has the syndicate snake's verbs.
pub fn has_verbs(world: &World, mob: Entity) -> bool {
    world.get::<Snake>(mob).is_some_and(|s| s.syndicate)
}

/// The "Animal" verb of the stat panel: `chasetail`.
fn verbs(
    world: &mut World,
    mut acts: Local<MessageCursor<UiActed<crate::statpanel::StatPanelUi>>>,
) {
    use crate::statpanel::{StatPanelHost, StatPanelUi};
    let pending: Vec<(Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<StatPanelUi>>>())
        .filter(|a| a.act.tab == VERB_TAB && a.act.name == VERB_CHASETAIL)
        .map(|a| (a.client, a.source))
        .collect();
    for (client, source) in pending {
        if world.get::<StatPanelHost>(source).map(|h| h.client) != Some(client) {
            continue;
        }
        let Some(mob) = world.resource::<crate::server::Players>().mob(client) else {
            continue;
        };
        if !has_verbs(world, mob) {
            continue;
        }
        let mut rng = CombatRng(world.resource::<CombatRng>().0);
        let (seen, own) = (rng.range(0, 1), rng.range(0, 1));
        world.resource_mut::<CombatRng>().0 = rng.0;
        let name = super::defense::name_of(world, mob);
        let others = format!("{name} {}.", ["кружится", "махает хвостом"][seen as usize]);
        let own = ["Вы кружитесь.", "Вы махаете хвостом."][own as usize];
        crate::medical::visible(world, mob, own, &others, Span::Plain);
        crate::speech::spin(world, mob, 20, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn venom_follows_the_snake_type() {
        assert_eq!(venom_of("/mob/living/basic/snake"), Some((TOXIN, 4.0)));
        assert_eq!(venom_of(BANDED), Some((CYANIDE, 2.0)));
        assert_eq!(venom_of(HARMLESS), Some((MILK, 0.4)));
        assert_eq!(venom_of(ROUGE), Some((TOXIN, 4.0)));
        assert_eq!(venom_of("/mob/living/basic/mouse"), None);
    }
}
