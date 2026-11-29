//! Pet collars (server), after tg `/obj/item/clothing/neck/petcollar` and
//! `/datum/element/wears_collar` (`code/datums/elements/pet_collar.dm`).
//!
//! - A collar in hand (`attack_self`) asks for the name on its tag (`sanitize_name`, at most
//!   `MAX_NAME_LEN`): the collar becomes "<name> - <tag>", an empty or bad answer clears the tag.
//! - A collar clicked onto a mob that wears one ([`WearsCollar`]: dogs, cats, foxes, penguins,
//!   stoats, the syndicate snake) goes onto it (`attach_collar`), unless it already wears one
//!   ("already wearing a collar!"); a tagged collar renames the mob to its tag
//!   (`on_content_enter`).
//! - A collared mob shows the collar and tag overlays of its `collar_icon_state` from
//!   `icons/mob/simple/pets.dmi` (`_dead` while dead), see [`overlays`].
// shortcut: no resting overlays (`_rest`: basic mobs do not rest here), no raptor collars
// (raptors are not tamed here); the collar comes off only through the corgi strip menu in tg,
// which is not ported (`docs/parity/mobs/basic-mobs-farm-pets.md`, dogs).

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_mapload::{DmItem, DmName};
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, ask_world};

use super::BasicMob;
use crate::click_handlers::ClickCtx;
use crate::health::Stat;

const PETCOLLAR: &str = "/obj/item/clothing/neck/petcollar";
/// `wears_collar` `collar_icon` default.
const COLLAR_ICON: &str = "icons/mob/simple/pets.dmi";
/// `MAX_NAME_LEN`.
const MAX_NAME_LEN: u32 = 42;

/// `/datum/element/wears_collar` with its `collar_icon_state`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WearsCollar {
    pub state: Option<&'static str>,
}

/// The collar a mob wears (tg: in its `contents`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Collared(pub Entity);

/// A collar's `tagname`, with its `initial(name)`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct CollarTag {
    pub base: String,
    pub tag: Option<String>,
}

/// An open tag prompt for `collar`.
#[derive(Component, Clone, Copy, Debug)]
struct TagPrompt {
    collar: Entity,
}

/// The mobs that `AddElement(/datum/element/wears_collar)` and their `collar_icon_state`, most
/// specific first.
const WEARERS: [(&str, Option<&str>); 13] = [
    ("/mob/living/basic/pet/dog/corgi/puppy", Some("puppy")),
    ("/mob/living/basic/pet/dog/corgi", Some("corgi")),
    ("/mob/living/basic/pet/dog/pug", Some("pug")),
    (
        "/mob/living/basic/pet/dog/bullterrier/guarddog",
        Some("spiked"),
    ),
    ("/mob/living/basic/pet/dog/bullterrier", Some("bullterrier")),
    ("/mob/living/basic/pet/dog", None),
    ("/mob/living/basic/pet/cat/kitten", Some("kitten")),
    ("/mob/living/basic/pet/cat/breadcat", None),
    ("/mob/living/basic/pet/cat", Some("cat")),
    ("/mob/living/basic/pet/fox", None),
    ("/mob/living/basic/pet/penguin", None),
    ("/mob/living/basic/stoat", None),
    ("/mob/living/basic/snake/syndicate", None),
];

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    app.add_click_handler(ClickPhase::AttackSelf, 3397, |w, c| {
        ask_tag(w, c.client, c.mob, c.target)
    })
    // `COMSIG_ATOM_ATTACKBY` of the wearer, before the item interactions.
    .add_click_handler(ClickPhase::HeldOnTarget, 1607, attach_collar)
    .add_systems(
        Update,
        tag_answers
            .in_set(ss13_tgui::server::UiSystems::Handle)
            .after(ss13_tgui::prompt::PromptSystems::Answer),
    );
}

/// The `wears_collar` of a new basic mob.
pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    if let Some(&(_, state)) = WEARERS.iter().find(|(root, _)| is_under(&def.path, root)) {
        world.entity_mut(mob).insert(WearsCollar { state });
    }
}

fn is_collar(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, PETCOLLAR))
}

/// `petcollar/attack_self`: the tag question.
fn ask_tag(world: &mut World, client: Entity, mob: Entity, collar: Entity) -> bool {
    if !is_collar(world, collar) {
        return false;
    }
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Pet Naming",
            "Would you like to change the name on the tag?",
            PromptKind::Text {
                default: "Spot".to_owned(),
                max_length: MAX_NAME_LEN,
                multiline: false,
            },
        ),
    );
    world.entity_mut(prompt).insert(TagPrompt { collar });
    true
}

fn tag_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.answer.clone()))
        .collect();
    for (prompt, answer) in answers {
        let Some(TagPrompt { collar }) = world.get::<TagPrompt>(prompt).copied() else {
            continue;
        };
        if world.get_entity(collar).is_err() {
            continue;
        }
        let text = match answer {
            Some(PromptAnswer::Text(t)) => t,
            _ => String::new(),
        };
        set_tag(
            world,
            collar,
            ss13_shared::text::sanitize_name(&text, false, true),
        );
    }
}

/// The collar's `tagname` and name ("<initial name> - <tag>", or the initial name untagged).
pub fn set_tag(world: &mut World, collar: Entity, tag: Option<String>) {
    let base = match world.get::<CollarTag>(collar) {
        Some(t) => t.base.clone(),
        None => world
            .get::<DmName>(collar)
            .map(|n| n.name.clone())
            .unwrap_or_default(),
    };
    let name = match &tag {
        Some(t) => format!("{base} - {t}"),
        None => base.clone(),
    };
    let desc = world
        .get::<DmName>(collar)
        .map(|n| n.desc.clone())
        .unwrap_or_default();
    world
        .entity_mut(collar)
        .insert((CollarTag { base, tag }, DmName { name, desc }));
}

/// `wears_collar/attach_collar` and `on_content_enter`.
fn attach_collar(world: &mut World, ctx: &ClickCtx) -> bool {
    let (Some(collar), mob) = (ctx.held, ctx.target) else {
        return false;
    };
    if !is_collar(world, collar) || world.get::<WearsCollar>(mob).is_none() {
        return false;
    }
    if world.get::<Collared>(mob).is_some() {
        crate::balloon::balloon_alert(world, ctx.mob, mob, "already wearing a collar!");
        return true;
    }
    if crate::inventory::no_drop(world, collar) {
        return true;
    }
    crate::storage::put_inside(world, collar, mob);
    world.entity_mut(mob).insert(Collared(collar));
    if let Some(tag) = world.get::<CollarTag>(collar).and_then(|t| t.tag.clone()) {
        world.entity_mut(mob).insert(Name::new(tag));
    }
    let dead = world.get::<Stat>(mob) == Some(&Stat::Dead);
    super::set_look(world, mob, dead);
    true
}

/// `wears_collar/on_overlays_updated`: the collar and tag states of a collared mob.
pub fn overlays(world: &World, mob: Entity, dead: bool) -> Vec<ss13_shared::IconStateId> {
    let (Some(wears), true) = (
        world.get::<WearsCollar>(mob),
        world.get::<Collared>(mob).is_some() && world.get::<BasicMob>(mob).is_some(),
    ) else {
        return Vec::new();
    };
    let Some(state) = wears.state else {
        return Vec::new();
    };
    let Some(index) = world.get_resource::<ss13_mapload::IconIndex>() else {
        return Vec::new();
    };
    let tag = if dead { "_dead" } else { "" };
    ["collar", "tag"]
        .iter()
        .filter_map(|part| index.get(COLLAR_ICON, &format!("{state}{tag}{part}")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wearers_take_their_collar_state() {
        let state = |path: &str| {
            WEARERS
                .iter()
                .find(|(root, _)| is_under(path, root))
                .map(|w| w.1)
        };
        assert_eq!(
            state("/mob/living/basic/pet/dog/corgi/ian"),
            Some(Some("corgi"))
        );
        assert_eq!(
            state("/mob/living/basic/pet/dog/corgi/puppy"),
            Some(Some("puppy"))
        );
        assert_eq!(
            state("/mob/living/basic/pet/cat/runtime"),
            Some(Some("cat"))
        );
        assert_eq!(state("/mob/living/basic/pet/fox/renault"), Some(None));
        assert_eq!(state("/mob/living/basic/cow"), None);
    }

    #[test]
    fn a_tag_names_the_collar() {
        let mut w = World::new();
        let collar = w
            .spawn(DmName {
                name: "ошейник".to_owned(),
                desc: String::new(),
            })
            .id();
        set_tag(&mut w, collar, Some("Бобик".to_owned()));
        assert_eq!(w.get::<DmName>(collar).unwrap().name, "ошейник - Бобик");
        set_tag(&mut w, collar, None);
        assert_eq!(w.get::<DmName>(collar).unwrap().name, "ошейник");
        assert_eq!(w.get::<CollarTag>(collar).unwrap().tag, None);
    }
}
