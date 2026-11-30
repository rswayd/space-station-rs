//! Bar glassware (server): tg `/obj/item/reagent_containers/cup/glass/throw_impact` -> `smash`
//! (`reagent_containers/cups/drinks.dm`, `splash_reagents` in `reagent_containers.dm`).
//!
//! A thrown glass (`isGlass`, [`DmGlass`]) that is not caught smashes on what it hit, or on the
//! tile it landed on: its contents splash out (open or not) and a broken bottle lies where it
//! was.
//!
//! Soda cans (`soda.dm`): a closed can in the active hand is shaken by a right click
//! (`attack_self_secondary`, +5 fizziness); an empty can in combat mode aimed at a carbon's head
//! is crushed on its forehead (`interact_with_atom`). Opening and bursting play their sounds
//! (`crate::chem::open_soda`).
//!
//! Shaker (`drinks.dm`): one in ten spawns as the 20th Anniversary Shaker; Alt-click turns
//! custom drinks off, or asks for a name and a description (`tgui_input_text`,
//! `reject_bad_text`, rechecked when each answer comes) and turns them on; a drinking or shot
//! glass it pours into (`try_refill`) takes that label for good (`TRAIT_WAS_RENAMED`: reagent
//! styles keep off its name).
// shortcut: the broken bottle keeps its own sprite (tg cuts the glass's sprite with a jagged
// mask), no bartender's booze slider (beer goggles), no sounds, no splash animation, and
// splashing exposes nothing, as `crate::chem`'s splash; bottles do not break over heads.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmGlass, DmItem, DmName, IconIndex};
use ss13_reagents::is_under;
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, TilePos};

use crate::chem::{CRUSHED_CAN, Fizziness, Reagents, SODA_CANS, holder, name_of, visible};
use crate::combat::CombatRng;
use crate::health::Health;

const BROKEN_BOTTLE: &str = "/obj/item/broken_bottle";

/// `throw_impact` of a glass that was not caught; `target` is what it hit (`None`: it landed).
pub fn glass_thrown(world: &mut World, item: Entity, target: Option<Entity>) {
    // BandaStation's hookah breaks the same way (`crate::hookah::thrown`).
    if crate::hookah::thrown(world, item) {
        return;
    }
    if !world.get::<DmGlass>(item).is_some_and(|g| g.is_glass) {
        return;
    }
    // In something (a disposal bin took it): not on a tile to break on.
    let Some(&pos) = world.get::<TilePos>(item) else {
        return;
    };
    if world.get::<crate::storage::StoredIn>(item).is_some()
        || world.get::<crate::inventory::CarriedBy>(item).is_some()
    {
        return;
    }
    smash(world, item, target, pos);
}

/// `smash`: `splash_reagents(allow_closed_splash = TRUE)`, the broken bottle, the glass gone.
pub fn smash(world: &mut World, item: Entity, target: Option<Entity>, pos: TilePos) {
    let volume = world
        .get::<Reagents>(item)
        .map_or(0.0, |r| r.0.total_volume);
    let no_splash = world
        .get::<Reagents>(item)
        .is_some_and(|r| r.0.flags & ss13_reagents::flags::NO_SPLASH != 0);
    if volume > 0.0 && !no_splash {
        let what = name_of(world, item);
        let text = match target.filter(|&t| world.get::<Health>(t).is_some()) {
            Some(mob) => format!("{} обливается чем-то!", name_of(world, mob)),
            None => {
                let onto = target.map_or_else(|| "пол".to_owned(), |t| name_of(world, t));
                format!("{what} разливает своё содержимое на {onto}.")
            }
        };
        visible(world, item, "", &text, Span::Notice);
        if let Some(mut r) = world.get_mut::<Reagents>(item) {
            r.0.clear();
        }
    }
    crate::construction::spawn_obj(world, BROKEN_BOTTLE, pos);
    world.despawn(item);
}

// --- Soda cans ----------------------------------------------------------------------------------

/// `SODA_FIZZINESS_SHAKE`.
const FIZZINESS_SHAKE: f32 = 5.0;
pub const CAN_OPEN: &str = "can_open";
pub const CAN_POP: &str = "sound/items/can/can_pop.ogg";
const CAN_SHAKE: &str = "sound/items/can/can_shake.ogg";
const PIERCE: &str = "sound/items/weapons/pierce.ogg";

fn sound_at(world: &mut World, e: Entity, sound: &str, vol: f32) {
    if let Some(pos) = crate::explosions::turf_of(world, e) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(pos, sound, vol, true));
    }
}

/// tg `soda_cans/attack_self_secondary`: a closed can in the active hand is shaken up. True when
/// `item` is a closed can.
pub fn shake_soda(world: &mut World, mob: Entity, item: Entity) -> bool {
    if !is_under(&path_of(world, item), SODA_CANS)
        || holder(world, item).is_none_or(|h| h.is_drainable())
    {
        return false;
    }
    sound_at(world, item, CAN_SHAKE, 50.0);
    let (user, can) = (name_of(world, mob), name_of(world, item));
    // shortcut: seen by everyone in range, not only within 2 tiles (`vision_distance = 2`);
    // upgrade when `visible` takes a range.
    visible(
        world,
        mob,
        &format!("Вы взбалтываете {can}!"),
        &format!("{user} трясёт {can}!"),
        Span::Danger,
    );
    let fizz = world.get::<Fizziness>(item).map_or(0.0, |f| f.0) + FIZZINESS_SHAKE;
    world.entity_mut(item).insert(Fizziness(fizz));
    true
}

/// tg `soda_cans/interact_with_atom`: an empty can in combat mode aimed at a carbon's head is
/// crushed on its forehead. True when it was.
pub fn crush_on_forehead(world: &mut World, mob: Entity, can: Entity, target: Entity) -> bool {
    if !is_under(&path_of(world, can), SODA_CANS)
        || !crate::throw::is_carbon(world, target)
        || holder(world, can).is_none_or(|h| h.total_volume > 0.0)
        || !world
            .get::<crate::combat::CombatMode>(mob)
            .is_some_and(|c| c.0)
        || world
            .get::<crate::health::ZoneSelected>(mob)
            .is_none_or(|z| z.0 != crate::zone::TargetZone::Head)
    {
        return false;
    }
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return false;
    };
    let (user, name) = (name_of(world, mob), name_of(world, can));
    if target == mob {
        visible(
            world,
            mob,
            &format!("Вы сминаете {name} о свой лоб."),
            &format!("{user} сминает {name} о свой лоб!"),
            Span::Warning,
        );
    } else {
        let victim = name_of(world, target);
        visible(
            world,
            mob,
            &format!("Вы сминаете {name} о лоб {victim}."),
            &format!("{user} сминает {name} о лоб {victim}!"),
            Span::Warning,
        );
    }
    let vol = world.resource_mut::<CombatRng>().range(10, 50) as f32;
    crate::sound::playsound(world, crate::sound::PlaySound::new(pos, PIERCE, vol, true));
    let state = world.get::<Appearance>(can).map(|a| a.icon_state);
    if let Some(crushed) = crate::construction::spawn_obj(world, CRUSHED_CAN, pos)
        && let Some(state) = state
        && let Some(mut look) = world.get_mut::<Appearance>(crushed)
    {
        // `crushed_can.icon_state = icon_state`.
        look.icon_state = state;
    }
    world.despawn(can);
    true
}

// --- Shaker -------------------------------------------------------------------------------------

pub const SHAKER: &str = "/obj/item/reagent_containers/cup/glass/shaker";
const DRINKING_GLASS: &str = "/obj/item/reagent_containers/cup/glass/drinkingglass";

/// tg `TRAIT_WAS_RENAMED`: a glass labelled by a shaker keeps its name and description over
/// reagent styles (`takes_reagent_appearance/update_name`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WasRenamed;

/// tg shaker `using_custom_drinks`, `custom_drink_name`, `custom_drink_desc`; absent = off with
/// the defaults.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct CustomDrinks {
    pub enabled: bool,
    pub name: String,
    pub desc: String,
}

impl Default for CustomDrinks {
    fn default() -> Self {
        Self {
            enabled: false,
            name: "Custom drink".into(),
            desc: "Mixed by your favourite bartender!".into(),
        }
    }
}

/// A shaker's open label prompt: the name step (`None`), then the description step.
#[derive(Component, Clone, Debug)]
struct ShakerAsk {
    shaker: Entity,
    name: Option<String>,
}

/// A shaker spawned before its 20th anniversary sprite could be drawn.
#[derive(Component)]
struct ShakerLookPending;

pub struct BarPlugin;

impl Plugin for BarPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(shaker_initialize).add_systems(
            Update,
            (
                shaker_answers
                    .in_set(ss13_tgui::server::UiSystems::Handle)
                    .after(ss13_tgui::prompt::PromptSystems::Answer),
                late_shaker_looks.run_if(any_with_component::<ShakerLookPending>),
            ),
        );
    }
}

/// `shaker/Initialize`: one in ten is the Nanotrasen 20th Anniversary Shaker.
fn shaker_initialize(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    let shaker = add.entity;
    if items.get(shaker).is_ok_and(|i| i.path == SHAKER) {
        commands.queue(move |world: &mut World| {
            if world.get_entity(shaker).is_err()
                || !world
                    .get_resource_mut::<CombatRng>()
                    .is_some_and(|mut rng| rng.chance(10.0))
            {
                return;
            }
            if let Some(mut name) = world.get_mut::<DmName>(shaker) {
                name.name = "Nanotrasen 20th Anniversary Shaker".into();
                name.desc
                    .push_str(" It has an emblazoned Nanotrasen logo on it.");
            }
            if let Some(mut atom) = world.get_mut::<DmAtom>(shaker) {
                atom.icon_state = "shaker_n".into();
            }
            if !anniversary_look(world, shaker) {
                world.entity_mut(shaker).insert(ShakerLookPending);
            }
        });
    }
}

/// The `shaker_n` sprite; false when it cannot be drawn yet.
fn anniversary_look(world: &mut World, shaker: Entity) -> bool {
    let Some(icon) = world.get::<DmAtom>(shaker).map(|a| a.icon.clone()) else {
        return false;
    };
    let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(&icon, "shaker_n"))
    else {
        return false;
    };
    let Some(mut look) = world.get_mut::<Appearance>(shaker) else {
        return false;
    };
    look.icon_state = id;
    true
}

fn late_shaker_looks(world: &mut World) {
    if !world.contains_resource::<IconIndex>() {
        return;
    }
    let pending: Vec<Entity> = world
        .query_filtered::<Entity, (With<ShakerLookPending>, With<Appearance>)>()
        .iter(world)
        .collect();
    for shaker in pending {
        anniversary_look(world, shaker);
        world.entity_mut(shaker).remove::<ShakerLookPending>();
    }
}

/// `can_perform_action(src, NEED_HANDS|FORBID_TELEKINESIS_REACH)`: conscious, able, and the
/// shaker in hand or next to the user.
fn can_use(world: &World, mob: Entity, shaker: Entity) -> bool {
    world.get::<crate::health::Stat>(mob) == Some(&crate::health::Stat::Conscious)
        && !crate::status_effects::incapacitation(world, mob).incapacitated
        && (world
            .get::<crate::inventory::CarriedBy>(shaker)
            .is_some_and(|c| c.0 == mob)
            || crate::storage::in_reach(world, mob, shaker))
}

/// `shaker/click_alt`: custom drinks off, or the name and description prompts that turn them
/// on. True when `shaker` is a shaker.
pub fn shaker_click_alt(world: &mut World, client: Entity, mob: Entity, shaker: Entity) -> bool {
    if path_of(world, shaker) != SHAKER {
        return false;
    }
    let custom = world
        .get::<CustomDrinks>(shaker)
        .cloned()
        .unwrap_or_default();
    if custom.enabled {
        world.entity_mut(shaker).insert(CustomDrinks {
            enabled: false,
            ..custom
        });
        crate::balloon::balloon_alert(world, mob, shaker, "свои напитки выключены");
        return true;
    }
    ask(world, client, mob, shaker, None, &custom.name);
    true
}

fn ask(
    world: &mut World,
    client: Entity,
    mob: Entity,
    shaker: Entity,
    name: Option<String>,
    default: &str,
) {
    let (title, message, max_length, multiline) = if name.is_none() {
        ("Название напитка", "Название напитка", 45, false)
    } else {
        ("Описание напитка", "Описание напитка", 64, true)
    };
    let prompt = ss13_tgui::prompt::ask_world(
        world,
        ss13_tgui::prompt::Ask::new(
            client,
            mob,
            title,
            message,
            ss13_tgui::prompt::PromptKind::Text {
                default: default.to_owned(),
                max_length,
                multiline,
            },
        ),
    );
    world.entity_mut(prompt).insert(ShakerAsk { shaker, name });
}

fn shaker_answers(
    world: &mut World,
    mut cursor: Local<MessageCursor<ss13_tgui::prompt::PromptAnswered>>,
) {
    let answers: Vec<_> = cursor
        .read(world.resource::<Messages<ss13_tgui::prompt::PromptAnswered>>())
        .filter_map(|a| {
            let ask = world.get::<ShakerAsk>(a.prompt)?.clone();
            Some((ask, a.client, a.actor, a.answer.clone()))
        })
        .collect();
    for (ShakerAsk { shaker, name }, client, mob, answer) in answers {
        let Some(custom) = world
            .get_entity(shaker)
            .ok()
            .map(|e| e.get::<CustomDrinks>().cloned().unwrap_or_default())
        else {
            continue;
        };
        let text = match answer {
            Some(ss13_tgui::prompt::PromptAnswer::Text(t)) => t,
            _ => String::new(),
        };
        let max = if name.is_none() { 64 } else { 128 };
        let Some(text) = crate::comms_server::reject_bad_text(&text, max) else {
            let alert = if name.is_none() {
                "неверное название напитка!"
            } else {
                "неверное описание напитка!"
            };
            crate::balloon::balloon_alert(world, mob, shaker, alert);
            world.entity_mut(shaker).insert(CustomDrinks {
                enabled: false,
                ..custom
            });
            continue;
        };
        if !can_use(world, mob, shaker) {
            continue;
        }
        match name {
            None => {
                let desc = custom.desc.clone();
                ask(world, client, mob, shaker, Some(text), &desc);
            }
            Some(name) => {
                world.entity_mut(shaker).insert(CustomDrinks {
                    enabled: true,
                    name,
                    desc: text,
                });
                crate::balloon::balloon_alert(world, mob, shaker, "теперь наливаются свои напитки");
            }
        }
    }
}

/// `shaker/handle_transfer` (`COMSIG_REAGENTS_CUP_TRANSFER_TO` of `try_refill`): a drinking or
/// shot glass poured into from a shaker with custom drinks on takes its label.
pub fn cup_transferred(world: &mut World, from: Entity, target: Entity) {
    let Some(custom) = world
        .get::<CustomDrinks>(from)
        .filter(|c| c.enabled)
        .cloned()
    else {
        return;
    };
    if !is_under(&path_of(world, target), DRINKING_GLASS) {
        return;
    }
    world.entity_mut(target).insert((
        DmName {
            name: custom.name,
            desc: custom.desc,
        },
        WasRenamed,
    ));
}

/// `shaker/examine`.
pub fn shaker_examine_lines(world: &World, shaker: Entity, lines: &mut Vec<(Span, String)>) {
    if path_of(world, shaker) != SHAKER {
        return;
    }
    let custom = world
        .get::<CustomDrinks>(shaker)
        .cloned()
        .unwrap_or_default();
    let toggle = if custom.enabled {
        "отключить"
    } else {
        "включить"
    };
    lines.push((
        Span::Notice,
        format!("Alt-клик, чтобы {toggle} свои названия напитков."),
    ));
    if custom.enabled {
        lines.push((
            Span::Notice,
            format!("Напитки из этого шейкера будут называться: {}", custom.name),
        ));
        lines.push((
            Span::Notice,
            format!(
                "Напитки из этого шейкера будут с описанием: {}",
                custom.desc
            ),
        ));
    }
}

fn path_of(world: &World, e: Entity) -> String {
    world
        .get::<DmItem>(e)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}
