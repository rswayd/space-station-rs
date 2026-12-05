//! Traitor objectives after tg `code/game/gamemodes/objective.dm` and the traitor's forging
//! (`forge_traitor_objectives`, `forge_single_generic_objective`, `forge_ending_objective`).
//!
//! A mind here is the body the player spawned with (its entity); a target is another crew body
//! (an entity with [`PlayerJob`]). Completion is checked at round end against the live world.
//! Targets that enter cryosleep are replaced or the objectives cancelled
//! ([`replace_unavailable_objectives`], BandaStation `objective_replacement.dm`).
// Escape and maroon read the emergency shuttle (`crate::shuttle`): escaped is alive on CentCom
// once the shuttle reached `SHUTTLE_ENDGAME` and not in its brig, or any living mind when the
// round was ended by force (`SSticker.force_ending`) or the station was nuked.
// Hijack needs every owner alive aboard the hijacked shuttle at CentCom
// (`crate::shuttle_console_server`).
// tg `considered_exiled` is always false (its `istype` takes `exile && onAwayMission()` as the
// type), so it is left out. `force_escaped` is set only by the admin shuttle manipulator's
// "Into the sunset", which is not ported.
// shortcut: no AFK check for kill objectives (`considered_afk`): no client AFK tracking yet.

use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::antag::StealItemDef;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::spawner::Rng;
use ss13_shared::chat::Span;
use ss13_tgui::interfaces::ru_jobs::job_ru;

use crate::health::Stat;
use crate::human::HumanLook;
use crate::inventory::{ALL_SLOTS, Inventory};
use crate::jobs::{Jobs, PlayerJob};
use crate::storage::Stored;
use crate::tools::tell_mob;

/// tg `HIJACK_PROB`, `HIJACK_MIN_PLAYERS`, `MARTYR_PROB`, `KILL_PROB`, `MAROON_PROB`.
pub const HIJACK_PROB: f32 = 10.0;
pub const HIJACK_MIN_PLAYERS: usize = 30;
pub const MARTYR_PROB: f32 = 20.0;
pub const KILL_PROB: f32 = 50.0;
pub const MAROON_PROB: f32 = 30.0;
/// BandaStation `TRAITOR_OBJECTIVES_AMOUNT` and `BROTHER_OBJECTIVES_AMOUNT`
/// (`config/game_options.txt`).
pub const TRAITOR_OBJECTIVES_AMOUNT: usize = 2;
pub const BROTHER_OBJECTIVES_AMOUNT: usize = 2;

/// `/datum/objective_item/steal/functionalai` and the targets with their own completion checks.
const FUNCTIONAL_AI: &str = "/datum/objective_item/steal/functionalai";
const NUKEDISC: &str = "/datum/objective_item/steal/nukedisc";
const BLUEPRINTS: &str = "/datum/objective_item/steal/blueprints";
/// The objective items whose `New()` adds `special_equipment`, and that equipment.
pub const STEAL_EQUIPMENT: [(&str, &str); 2] = [
    (
        "/datum/objective_item/steal/nuke_core",
        "/obj/item/storage/box/syndie_kit/nuke",
    ),
    (
        "/datum/objective_item/steal/hdd_extraction",
        "/obj/item/paper/guides/antag/hdd_extraction",
    ),
];
/// The special objective items that are ported (the supermatter sliver is not: no extraction
/// scalpel and no main engine flag here).
const PORTED_SPECIAL_STEALS: [&str; 5] = [
    FUNCTIONAL_AI,
    NUKEDISC,
    BLUEPRINTS,
    STEAL_EQUIPMENT[0].0,
    STEAL_EQUIPMENT[1].0,
];
const AICARD: &str = "/obj/item/aicard";
const MOD_CONTROL: &str = "/obj/item/mod/control";
/// `/obj/item/disk/nuclear/fake` and its subtypes (`fake = TRUE`).
const FAKE_DISK: &str = "/obj/item/disk/nuclear/fake";
/// `/area/centcom/central_command_areas/holding` (`/datum/objective/capture`).
pub const HOLDING_AREA: &str = "/area/centcom/central_command_areas/holding";
/// `/area/shuttle/escape/brig`.
const SHUTTLE_BRIG: &str = "/area/shuttle/escape/brig";
/// `/datum/objective/steal_n_of_type/organs` `amount`.
pub const ORGANS_TO_STEAL: usize = 5;

const FREE_OBJECTIVE: &str = "Свободная задача.";
/// BandaStation `objective_replacement.dm` messages.
const TARGET_REPLACED: &str = "Ваша цель покинула раунд. Назначена новая цель!";
const NO_NEW_TARGET: &str = "Новую цель назначить не удалось.";
const NO_REPLACEMENT: &str = "Это задание не предусматривает замену цели.";

#[derive(Clone, Debug, PartialEq)]
pub enum ObjectiveKind {
    /// `/datum/objective/assassinate`.
    Assassinate { target: Option<Entity> },
    /// `/datum/objective/maroon`.
    Maroon { target: Option<Entity> },
    /// `/datum/objective/steal`.
    Steal { item: Option<StealItemDef> },
    /// `/datum/objective/escape`.
    Escape,
    /// `/datum/objective/martyr`.
    Martyr,
    /// `/datum/objective/hijack`.
    Hijack,
    /// `/datum/objective/convert_brother`: the team has more than one member.
    ConvertBrother,
    /// `/datum/objective/protect` (and `protect/nonhuman`: the targets here are crew bodies).
    Protect { target: Option<Entity> },
    /// `/datum/objective/exile`.
    Exile,
    /// `/datum/objective/destroy`: an AI mob.
    Destroy { target: Option<Entity> },
    /// `/datum/objective/custom` a player wrote (`submit_player_objective`): `completed`, and
    /// `no_failure` (the report prints no verdict).
    Custom,
    /// `/datum/objective/jailbreak`.
    Jailbreak { target: Option<Entity> },
    /// `/datum/objective/jailbreak/detain`.
    Detain { target: Option<Entity> },
    /// `/datum/objective/debrain`.
    Debrain { target: Option<Entity> },
    /// `/datum/objective/capture`: `target_amount` lifeforms in the CentCom holding area.
    Capture { amount: u32 },
    /// `/datum/objective/steal_n_of_type/organs`.
    StealOrgans,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Objective {
    pub kind: ObjectiveKind,
    pub explanation: String,
}

/// How the round ended, for the escape checks.
#[derive(Clone, Copy, Debug, Default)]
pub struct RoundEnd {
    /// tg `SSticker.force_ending`.
    pub force_ending: bool,
}

impl Objective {
    /// `martyr_compatible`.
    pub fn martyr_compatible(&self) -> bool {
        matches!(
            self.kind,
            ObjectiveKind::Assassinate { .. }
                | ObjectiveKind::Maroon { .. }
                | ObjectiveKind::Protect { .. }
                | ObjectiveKind::Destroy { .. }
                | ObjectiveKind::Jailbreak { .. }
                | ObjectiveKind::Detain { .. }
        )
    }

    /// tg `target` of the objectives that target a mind.
    pub fn target(&self) -> Option<Entity> {
        match self.kind {
            ObjectiveKind::Assassinate { target }
            | ObjectiveKind::Maroon { target }
            | ObjectiveKind::Protect { target }
            | ObjectiveKind::Destroy { target }
            | ObjectiveKind::Jailbreak { target }
            | ObjectiveKind::Detain { target }
            | ObjectiveKind::Debrain { target } => target,
            _ => None,
        }
    }

    /// `target` of a targeted objective, mutably (see [`Self::target`]).
    pub fn target_mut(&mut self) -> Option<&mut Option<Entity>> {
        match &mut self.kind {
            ObjectiveKind::Assassinate { target }
            | ObjectiveKind::Maroon { target }
            | ObjectiveKind::Protect { target }
            | ObjectiveKind::Destroy { target }
            | ObjectiveKind::Jailbreak { target }
            | ObjectiveKind::Detain { target }
            | ObjectiveKind::Debrain { target } => Some(target),
            _ => None,
        }
    }

    fn same_target(&self, other: &ObjectiveKind) -> bool {
        match (&self.kind, other) {
            (
                ObjectiveKind::Assassinate { target: a },
                ObjectiveKind::Assassinate { target: b },
            )
            | (ObjectiveKind::Maroon { target: a }, ObjectiveKind::Maroon { target: b })
            | (ObjectiveKind::Protect { target: a }, ObjectiveKind::Protect { target: b })
            | (ObjectiveKind::Jailbreak { target: a }, ObjectiveKind::Jailbreak { target: b })
            | (ObjectiveKind::Detain { target: a }, ObjectiveKind::Detain { target: b })
            | (ObjectiveKind::Debrain { target: a }, ObjectiveKind::Debrain { target: b })
            | (ObjectiveKind::Destroy { target: a }, ObjectiveKind::Destroy { target: b }) => {
                a == b
            }
            (ObjectiveKind::Steal { item: a }, ObjectiveKind::Steal { item: b }) => {
                a.as_ref().map(|i| &i.targetitem) == b.as_ref().map(|i| &i.targetitem)
            }
            _ => false,
        }
    }

    /// `check_completion` for its `owners` (tg `get_owners`: the owner, or the team's members).
    pub fn check_completion(&self, world: &World, owners: &[Entity], end: RoundEnd) -> bool {
        match &self.kind {
            ObjectiveKind::Assassinate { target } => {
                target.is_none_or(|t| !considered_alive(world, t))
            }
            ObjectiveKind::Maroon { target } => target.is_none_or(|t| {
                !considered_alive(world, t) || !crate::shuttle::escape_status(world, t).0
            }),
            ObjectiveKind::Steal { item } => item.as_ref().is_none_or(|item| {
                owners
                    .iter()
                    .any(|&owner| has_steal_target(world, owner, item))
            }),
            // "Require all owners escape safely."
            ObjectiveKind::Escape => owners
                .iter()
                .all(|&owner| considered_escaped(world, owner, end)),
            // `TRAITOR_SUICIDED` is not tracked: any death counts.
            ObjectiveKind::Martyr => owners.iter().all(|&owner| !considered_alive(world, owner)),
            // "Requires all owners to escape."
            ObjectiveKind::Hijack => {
                crate::shuttle::endgame(world)
                    && owners.iter().all(|&owner| {
                        considered_alive(world, owner)
                            && crate::shuttle::escape_status(world, owner).1
                    })
                    && crate::shuttle::hijacked(world)
            }
            ObjectiveKind::ConvertBrother => owners.len() > 1,
            // shortcut: `TRAIT_SUICIDED` is not tracked, a suicide is a death here.
            ObjectiveKind::Protect { target } => target.is_some_and(|t| considered_alive(world, t)),
            // "went to centcom or ended round on station".
            ObjectiveKind::Exile => owners.iter().all(|&owner| {
                considered_alive(world, owner)
                    && crate::explosions::turf_of(world, owner).is_some_and(|pos| {
                        !crate::comms_server::on_station_level(world, pos)
                            && world
                                .get_resource::<crate::shuttle::EmergencyShuttle>()
                                .is_none_or(|s| s.centcom_z != pos.z)
                    })
            }),
            // "Borgs/brains/AIs count as dead": dead, gone or without a player.
            // shortcut: tg's `z > 6` (off the standard levels) is not checked, z numbering
            // differs here; upgrade with a level-kind check if AIs can leave the station.
            ObjectiveKind::Destroy { target } => target.is_none_or(|t| {
                world.get_entity(t).ok().is_none_or(|e| {
                    e.get::<Stat>().is_none_or(|s| *s == Stat::Dead)
                        || !e.contains::<crate::server::PlayerMob>()
                })
            }),
            ObjectiveKind::Custom => true,
            ObjectiveKind::Jailbreak { target } => {
                target.is_some_and(|t| considered_escaped(world, t, end))
            }
            ObjectiveKind::Detain { target } => target.is_some_and(|t| {
                !considered_escaped(world, t, end)
                    && considered_alive(world, t)
                    && crate::shuttle::escape_status(world, t).0
            }),
            ObjectiveKind::Debrain { target } => {
                target.is_none_or(|t| brain_held_by_owner(world, t, owners))
            }
            ObjectiveKind::Capture { amount } => captured_amount(world) >= *amount as f32,
            ObjectiveKind::StealOrgans => {
                owners
                    .iter()
                    .map(|&owner| fresh_organs_on(world, owner))
                    .sum::<usize>()
                    >= ORGANS_TO_STEAL
            }
        }
    }
}

/// `/datum/objective/debrain/check_completion`: the target's mind is a brain's mob, and that
/// brain (or the processor it is in) is somewhere on a living owner.
fn brain_held_by_owner(world: &World, target: Entity, owners: &[Entity]) -> bool {
    let Some(brain) = world.get::<crate::medical::brainmob::BrainMob>(target) else {
        return false;
    };
    owners.iter().any(|&owner| {
        world.get::<Stat>(owner).is_some_and(|s| *s != Stat::Dead)
            && all_contents(world, owner).contains(&brain.container)
    })
}

/// `/datum/objective/capture/check_completion`: what the mobs in the holding area are worth.
/// Cost: one pass over the living mobs, once per check (round end).
pub fn captured_amount(world: &World) -> f32 {
    use crate::antag::xeno::{Caste, Xeno};
    let Some(mut mobs) = world.try_query::<(Entity, &Stat)>() else {
        return 0.0;
    };
    mobs.iter(world)
        .filter(|(e, _)| {
            crate::explosions::turf_of(world, *e)
                .and_then(|pos| crate::events::area_type_at(world, pos))
                .is_some_and(|area| area == HOLDING_AREA)
        })
        .map(|(e, stat)| {
            let dead = *stat == Stat::Dead;
            if world.get::<HumanLook>(e).is_some() {
                // `TRAIT_LESSER_HUMANOID`.
                if crate::transform::is_monkey(world, e) {
                    0.1
                } else if dead {
                    0.5
                } else {
                    1.0
                }
            } else {
                match world.get::<Xeno>(e).map(|x| x.caste) {
                    Some(Caste::Larva) if dead => 0.5,
                    Some(Caste::Larva) => 1.0,
                    Some(Caste::Queen) if dead => 1.5,
                    Some(Caste::Queen) => 3.0,
                    Some(_) if dead => 1.0,
                    Some(_) => 2.0,
                    None => 0.0,
                }
            }
        })
        .sum()
}

/// `/datum/objective/steal_n_of_type/organs`: organs anywhere on `owner` that are neither failing
/// nor robotic.
// tg also counts the owner's own organs (they are in its contents); only stolen ones count here.
pub fn fresh_organs_on(world: &World, owner: Entity) -> usize {
    all_contents(world, owner)
        .into_iter()
        .filter(|&e| {
            world
                .get::<crate::medical::organs::Organ>(e)
                .is_some_and(|o| !o.failing && !o.robotic)
        })
        .count()
}

/// tg `considered_alive(mind, enforce_human = TRUE)`; a death coma is alive.
pub fn considered_alive(world: &World, mind: Entity) -> bool {
    world.get_entity(mind).ok().is_some_and(|e| {
        e.get::<Stat>().is_some_and(|s| *s != Stat::Dead)
            || e.contains::<crate::health::DeathComa>()
    })
}

/// tg `considered_escaped`: alive, and the station was destroyed, or on CentCom after the
/// evacuation and not in the shuttle's brig ("In custody does not count as escaping").
pub fn considered_escaped(world: &World, mind: Entity, end: RoundEnd) -> bool {
    if !considered_alive(world, mind) {
        return false;
    }
    if end.force_ending || station_was_nuked(world) {
        return true;
    }
    if !crate::shuttle::endgame(world) {
        return false;
    }
    let area = crate::explosions::turf_of(world, mind)
        .and_then(|pos| crate::events::area_type_at(world, pos));
    !area.is_some_and(|a| is_under(a, SHUTTLE_BRIG)) && crate::shuttle::escape_status(world, mind).0
}

/// tg `GLOB.station_was_nuked`.
pub fn station_was_nuked(world: &World) -> bool {
    world
        .get_resource::<crate::antag::nukeop::server::NukeOutcome>()
        .is_some_and(|o| o.station_was_nuked)
}

/// tg `get_all_contents` of a mob: what it holds and wears, and everything inside those.
pub fn all_contents(world: &World, mob: Entity) -> Vec<Entity> {
    let Some(inventory) = world.get::<Inventory>(mob) else {
        return Vec::new();
    };
    let mut out: Vec<Entity> = ALL_SLOTS
        .iter()
        .filter_map(|&s| inventory.slot(s))
        .collect();
    let mut i = 0;
    while i < out.len() {
        if let Some(stored) = world.get::<Stored>(out[i]) {
            out.extend_from_slice(stored.items());
        }
        i += 1;
    }
    out
}

fn has_steal_target(world: &World, owner: Entity, item: &StealItemDef) -> bool {
    all_contents(world, owner).into_iter().any(|e| {
        world.get::<DmItem>(e).is_some_and(|dm| {
            // `functionalai/New`: `altitems += typesof(/obj/item/mod/control)`.
            let alt = item.altitems.contains(&dm.path)
                || (item.path == FUNCTIONAL_AI && is_under(&dm.path, MOD_CONTROL));
            (is_under(&dm.path, &item.targetitem) || alt)
                && special_completion(world, item, e, &dm.path)
        })
    })
}

/// `/datum/objective_item/proc/check_special_completion` of the ported special targets.
fn special_completion(world: &World, item: &StealItemDef, thing: Entity, path: &str) -> bool {
    match item.path.as_str() {
        NUKEDISC => !is_under(path, FAKE_DISK),
        FUNCTIONAL_AI => {
            use crate::silicon::ai::{AiCore, AiInside};
            let ai = if is_under(path, AICARD) {
                world.try_query::<(Entity, &AiInside)>().and_then(|mut q| {
                    q.iter(world)
                        .find(|(_, inside)| **inside == AiInside::Card(thing))
                        .map(|(e, _)| e)
                })
            } else {
                crate::modsuit::ai::assistant(world, thing)
            };
            ai.is_some_and(|ai| {
                world.get::<AiCore>(ai).is_some()
                    && world.get::<Stat>(ai).is_some_and(|s| *s != Stat::Dead)
            })
        }
        // shortcut: a photo does not record what it shows (`picture.has_blueprints`), so only
        // the blueprints themselves count; upgrade when photos keep their subjects.
        BLUEPRINTS => is_under(path, &item.targetitem),
        _ => true,
    }
}

/// `give_special_equipment`: the item's `special_equipment` into the backpack of a random
/// owner that is a human.
// shortcut: no supply pod fallback button (`special_equipment_fallback`): what does not fit
// goes into the hands or at the feet.
fn give_special_equipment(
    world: &mut World,
    owners: &[Entity],
    item: &StealItemDef,
    rng: &mut Rng,
) {
    let Some(&(_, path)) = STEAL_EQUIPMENT
        .iter()
        .find(|(datum, _)| *datum == item.path)
    else {
        return;
    };
    let receiver = match owners {
        [] => return,
        [one] => *one,
        _ => owners[rng.range(0, owners.len() as i64 - 1) as usize],
    };
    if world.get::<HumanLook>(receiver).is_none() {
        return;
    }
    let Some(inventory) = world.get::<Inventory>(receiver).cloned() else {
        return;
    };
    let Some(thing) = crate::construction::spawn_detached(world, path) else {
        warn!("no prototype for the special equipment {path}");
        return;
    };
    world.entity_mut(thing).insert(ss13_net::server::Networked);
    match inventory.back {
        Some(pack)
            if world.get::<crate::storage::Storage>(pack).is_some()
                && crate::storage::can_insert(world, pack, thing).is_ok() =>
        {
            crate::storage::put_inside(world, thing, pack);
        }
        _ => crate::storage::put_in_hands(world, receiver, &inventory, thing),
    }
}

/// A crew body's name and job for objective texts: `"[target.name], [job_title_ru(title)]"`.
pub(crate) fn target_text(world: &World, target: Entity) -> String {
    let name = world
        .get::<Name>(target)
        .map(|n| n.to_string())
        .unwrap_or_default();
    let title = world
        .get::<PlayerJob>(target)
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
    let title = job_ru(&title).map_or(title.clone(), str::to_owned);
    format!("{name}, {title}")
}

impl ObjectiveKind {
    /// `update_explanation_text` / `set_target`.
    pub fn explanation(&self, world: &World) -> String {
        match self {
            Self::Assassinate { target: Some(t) } => {
                format!("Убейте {}.", target_text(world, *t))
            }
            Self::Maroon { target: Some(t) } => format!(
                "Не дайте {}, эвакуироватся живым со станции.",
                target_text(world, *t)
            ),
            Self::Steal { item: Some(item) } => format!("Украдите {}", item.name),
            Self::Protect { target: Some(t) } => {
                format!("Защитите {}.", target_text(world, *t))
            }
            Self::Destroy { target: Some(t) } => {
                let name = world
                    .get::<Name>(*t)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                format!("Уничтожьте {name}, экспериментальный ИИ.")
            }
            Self::Jailbreak { target: Some(t) } => format!(
                "Удостоверьтесь, что {}, сбежит живым и вне заключения.",
                target_text(world, *t)
            ),
            Self::Detain { target: Some(t) } => format!(
                "Удостоверьтесь, что {}, доставлен на ЦК живым и в заключении.",
                target_text(world, *t)
            ),
            Self::Debrain { target: Some(t) } => {
                format!("Украдите мозг {}.", target_text(world, *t))
            }
            Self::Capture { amount } => format!(
                "Capture {amount} lifeform{} with an energy net. Live, rare specimens are worth \
                 more.",
                if *amount == 1 { "" } else { "s" }
            ),
            Self::StealOrgans => {
                "Украдите как минимум 5 органических органов! Их необходимо поддерживать свежими."
                    .to_owned()
            }
            Self::Exile => "Оставайтесь в живых за пределами станции. Не улетайте на ЦК.".to_owned(),
            Self::Assassinate { target: None }
            | Self::Maroon { target: None }
            | Self::Protect { target: None }
            | Self::Destroy { target: None }
            | Self::Jailbreak { target: None }
            | Self::Detain { target: None }
            | Self::Debrain { target: None }
            | Self::Steal { item: None } => FREE_OBJECTIVE.to_owned(),
            Self::Escape => {
                "Сбегите живым на эвакуационном шаттле или челноке, при этом не являясь в заключении."
                    .to_owned()
            }
            Self::Martyr => "Умрите славной смертью!".to_owned(),
            Self::ConvertBrother => "Пробудите цель без защиты разума, используя вашу вспышку \
                 непосредственно на цели. Любая портативная вспышка сработает, если вы потеряете или \
                 сломаете стартовую."
                .to_owned(),
            // The player's own text is the explanation.
            Self::Custom => String::new(),
            Self::Hijack => "Угоните эвакуационный шаттл, взломав его навигационные протоколы через \
                 консоль управления (Alt-Клик по консоли эвакуационного шаттла)."
                .to_owned(),
        }
    }
}

pub(crate) fn objective(world: &World, kind: ObjectiveKind) -> Objective {
    Objective {
        explanation: kind.explanation(world),
        kind,
    }
}

/// `find_target` of a kill-type objective: a living crew body that is not an owner and not
/// already the target of the same kind of objective of the owners.
pub(crate) fn find_target(
    world: &mut World,
    owners: &[Entity],
    existing: &[Objective],
    kind: fn(Option<Entity>) -> ObjectiveKind,
    rng: &mut Rng,
) -> Option<Entity> {
    find_target_excluding(world, owners, existing, kind, &[], rng)
}

/// [`find_target`] with tg's `blacklist`; also `is_valid_target`: nobody on the arrival shuttle.
pub(crate) fn find_target_excluding(
    world: &mut World,
    owners: &[Entity],
    existing: &[Objective],
    kind: fn(Option<Entity>) -> ObjectiveKind,
    blacklist: &[Entity],
    rng: &mut Rng,
) -> Option<Entity> {
    let mut crew = world.query_filtered::<(Entity, &Stat), With<PlayerJob>>();
    let mut possible: Vec<Entity> = crew
        .iter(world)
        .filter(|(e, stat)| !owners.contains(e) && !blacklist.contains(e) && **stat != Stat::Dead)
        .map(|(e, _)| e)
        .filter(|e| !existing.iter().any(|o| o.same_target(&kind(Some(*e)))))
        .collect();
    let view: &World = world;
    possible.retain(|&e| {
        !crate::explosions::turf_of(view, e)
            .and_then(|pos| crate::events::area_type_at(view, pos))
            .is_some_and(|area| is_under(area, "/area/shuttle/arrival"))
    });
    possible.sort();
    (!possible.is_empty()).then(|| possible[rng.range(0, possible.len() as i64 - 1) as usize])
}

/// `/datum/objective/steal/find_target`: a target item that exists, that no owner's job
/// excludes and that the owners do not have to steal already.
pub(crate) fn find_steal_target(
    world: &mut World,
    owners: &[Entity],
    existing: &[Objective],
    targets: &[StealItemDef],
    rng: &mut Rng,
) -> Option<StealItemDef> {
    let titles: Vec<String> = owners
        .iter()
        .filter_map(|&owner| {
            let job = world.get::<PlayerJob>(owner)?.0;
            Some(
                world
                    .get_resource::<Jobs>()?
                    .data
                    .jobs
                    .get(job)?
                    .title
                    .clone(),
            )
        })
        .collect();
    let mut items = world.query::<&DmItem>();
    let present: Vec<&str> = items.iter(world).map(|dm| dm.path.as_str()).collect();
    let approved: Vec<&StealItemDef> = targets
        .iter()
        // shortcut: the supermatter sliver (its own `target_exists` and kit) is left out until
        // the sliver can be cut off the main engine.
        .filter(|t| !t.special || PORTED_SPECIAL_STEALS.contains(&t.path.as_str()))
        .filter(|t| !titles.iter().any(|title| t.excludefromjob.contains(title)))
        .filter(|t| !t.exists_on_map || present.iter().any(|p| is_under(p, &t.targetitem)))
        .filter(|t| {
            let kind = ObjectiveKind::Steal {
                item: Some((*t).clone()),
            };
            !existing.iter().any(|o| o.same_target(&kind))
        })
        .collect();
    let picked = (!approved.is_empty())
        .then(|| approved[rng.range(0, approved.len() as i64 - 1) as usize].clone());
    if let Some(item) = &picked {
        give_special_equipment(world, owners, item, rng);
    }
    picked
}

/// `forge_single_generic_objective` (no job objectives: only the HoP has one in tg) and the
/// brothers' `forge_single_objective` (the same rolls).
fn forge_single(
    world: &mut World,
    owners: &[Entity],
    existing: &[Objective],
    targets: &[StealItemDef],
    rng: &mut Rng,
) -> Objective {
    if rng.prob(KILL_PROB) {
        // tg `DESTROY_AI_PROB(GLOB.joined_player_list.len)`: 100 / joined.
        let joined = joined_players(world);
        if joined > 0 && any_active_ai(world) && rng.prob(100.0 / joined as f32) {
            let target = find_ai_target(world, owners, rng);
            return objective(world, ObjectiveKind::Destroy { target });
        }
        if rng.prob(MAROON_PROB) {
            let target = find_target(world, owners, existing, maroon, rng);
            return objective(world, maroon(target));
        }
        let target = find_target(world, owners, existing, assassinate, rng);
        return objective(world, assassinate(target));
    }
    let item = find_steal_target(world, owners, existing, targets, rng);
    objective(world, ObjectiveKind::Steal { item })
}

/// `GLOB.joined_player_list.len`: the crew bodies.
fn joined_players(world: &mut World) -> usize {
    world
        .query_filtered::<(), With<PlayerJob>>()
        .iter(world)
        .count()
}

/// tg `active_ais()` is not empty: a living AI whose control is on, with a player or not.
fn any_active_ai(world: &mut World) -> bool {
    world
        .query::<(&crate::silicon::ai::AiCore, &Stat)>()
        .iter(world)
        .any(|(core, stat)| !core.control_disabled && *stat != Stat::Dead)
}

/// tg `active_ais(check_mind = TRUE)`: living AI mobs with a player whose control is on.
pub(crate) fn active_ais(world: &mut World) -> Vec<Entity> {
    use crate::server::PlayerMob;
    use crate::silicon::ai::AiCore;
    let mut ais = world.query_filtered::<(Entity, &AiCore, &Stat), With<PlayerMob>>();
    let mut out: Vec<Entity> = ais
        .iter(world)
        .filter(|(_, core, stat)| !core.control_disabled && **stat != Stat::Dead)
        .map(|(e, ..)| e)
        .collect();
    out.sort();
    out
}

/// `/datum/objective/destroy/find_target`: an active AI that is not an owner.
pub(crate) fn find_ai_target(
    world: &mut World,
    owners: &[Entity],
    rng: &mut Rng,
) -> Option<Entity> {
    let possible: Vec<Entity> = active_ais(world)
        .into_iter()
        .filter(|e| !owners.contains(e))
        .collect();
    (!possible.is_empty()).then(|| possible[rng.range(0, possible.len() as i64 - 1) as usize])
}

fn assassinate(target: Option<Entity>) -> ObjectiveKind {
    ObjectiveKind::Assassinate { target }
}

pub(crate) fn protect(target: Option<Entity>) -> ObjectiveKind {
    ObjectiveKind::Protect { target }
}

fn maroon(target: Option<Entity>) -> ObjectiveKind {
    ObjectiveKind::Maroon { target }
}

fn jailbreak(target: Option<Entity>) -> ObjectiveKind {
    ObjectiveKind::Jailbreak { target }
}

fn detain(target: Option<Entity>) -> ObjectiveKind {
    ObjectiveKind::Detain { target }
}

fn debrain(target: Option<Entity>) -> ObjectiveKind {
    ObjectiveKind::Debrain { target }
}

/// An objective that was replaced (`Some`) or cancelled (`None`), by its old value.
type Change = (Objective, Option<Objective>);

/// BandaStation `replace_unavailable_objectives` (`COMSIG_GLOB_MIND_ENTERED_CRYO`): `departing`
/// leaves the round. The changeling's paired identity and maroon objectives get one new target
/// together; then every other objective targeting it gets a new target (`find_target` with
/// `departing` blacklisted) or is cancelled; the revolution's heads are no targets any more
/// (no replacement). Each owner is told and, once, shown its objectives again.
// The cult's sacrifice follows its own body-deletion path (`crate::antag::cult`); the obsessed
// trauma has no antagonist datum here (`crate::medical::obsession`).
// Cost: one pass over the antagonists, when a body enters cryo storage (rare).
pub fn replace_unavailable_objectives(world: &mut World, departing: Entity) {
    use super::brother::{Brother, BrotherTeam};
    use super::changeling::server::{Changeling, LingObjective};
    use super::spy::Spy;
    use super::traitor::Traitor;
    use super::vampire::server::{Vampire, VampireObjective};
    use crate::silicon::malf::{MalfAi, MalfObjective};

    let mut rng = world
        .remove_resource::<super::dynamic::DynamicRng>()
        .map_or_else(|| Rng::new(departing.to_bits()), |r| r.0);
    let mut affected: Vec<Entity> = Vec::new();

    // `/datum/antagonist/changeling/replace_unavailable_objectives`.
    for ling in holders::<Changeling>(world, departing) {
        let objectives = world
            .get::<Changeling>(ling)
            .map(|c| c.objectives.clone())
            .unwrap_or_default();
        let identity = objectives
            .iter()
            .position(|o| matches!(o, LingObjective::EscapeIdentity { .. }));
        let paired = objectives.iter().position(
            |o| matches!(o, LingObjective::Generic(g) if matches!(g.kind, ObjectiveKind::Maroon { .. })),
        );
        let (Some(identity), Some(maroon_at)) = (identity, paired) else {
            continue;
        };
        let identity_target = match &objectives[identity] {
            LingObjective::EscapeIdentity { target, .. } => *target,
            _ => None,
        };
        let maroon_target = match &objectives[maroon_at] {
            LingObjective::Generic(g) => g.target(),
            _ => None,
        };
        if identity_target != Some(departing) || maroon_target != Some(departing) {
            continue;
        }
        let new_target = find_target_excluding(world, &[ling], &[], maroon, &[departing], &mut rng);
        let mut objectives = objectives;
        match new_target {
            Some(t) => {
                objectives[identity] = super::changeling::server::identity_theft(world, Some(t));
                objectives[maroon_at] = LingObjective::Generic(objective(world, maroon(Some(t))));
                tell_mob(
                    world,
                    ling,
                    Span::UserDanger,
                    "Ваша цель покинула раунд. Задания на запрет эвакуации и побег под чужой \
                     личностью получили общую новую цель!",
                );
            }
            None => {
                let texts = [
                    (objectives[identity].explanation(), NO_NEW_TARGET),
                    (
                        objectives[maroon_at].explanation(),
                        "Новую цель для связанных заданий назначить не удалось.",
                    ),
                ];
                for (text, reason) in texts {
                    tell_mob(world, ling, Span::UserDanger, cancelled(reason, &text));
                }
                let (first, second) = (identity.max(maroon_at), identity.min(maroon_at));
                objectives.remove(first);
                objectives.remove(second);
            }
        }
        if let Some(mut c) = world.get_mut::<Changeling>(ling) {
            c.objectives = objectives;
        }
        affected.push(ling);
    }

    // Team objectives: every brother holds a copy.
    for team in holders::<BrotherTeam>(world, departing) {
        let Some(mut data) = world.get::<BrotherTeam>(team).cloned() else {
            continue;
        };
        let owners: Vec<Entity> = data
            .members
            .iter()
            .copied()
            .filter(|&m| m != departing)
            .collect();
        let changes = replace_in(world, &mut data.objectives, &owners, departing, &mut rng);
        if changes.is_empty() {
            continue;
        }
        world.entity_mut(team).insert(data);
        for &member in &owners {
            if let Some(mut brother) = world.get_mut::<Brother>(member) {
                apply_changes(&mut brother.objectives, &changes, itself);
            }
            affected.push(member);
        }
    }

    // Individual objectives.
    for mob in holders::<Traitor>(world, departing) {
        let mut list = world
            .get::<Traitor>(mob)
            .map(|t| t.objectives.clone())
            .unwrap_or_default();
        if !replace_in(world, &mut list, &[mob], departing, &mut rng).is_empty() {
            world.get_mut::<Traitor>(mob).expect("queried").objectives = list;
            affected.push(mob);
        }
    }
    for mob in holders::<Brother>(world, departing) {
        let mut list = world
            .get::<Brother>(mob)
            .map(|b| b.objectives.clone())
            .unwrap_or_default();
        if !replace_in(world, &mut list, &[mob], departing, &mut rng).is_empty() {
            world.get_mut::<Brother>(mob).expect("queried").objectives = list;
            affected.push(mob);
        }
    }
    for mob in holders::<Spy>(world, departing) {
        let mut list = world
            .get::<Spy>(mob)
            .map(|s| s.objectives.clone())
            .unwrap_or_default();
        if !replace_in(world, &mut list, &[mob], departing, &mut rng).is_empty() {
            world.get_mut::<Spy>(mob).expect("queried").objectives = list;
            affected.push(mob);
        }
    }
    for mob in holders::<MalfAi>(world, departing) {
        let mut all = world
            .get::<MalfAi>(mob)
            .map(|m| m.objectives.clone())
            .unwrap_or_default();
        let mut kills: Vec<Objective> = all
            .iter()
            .filter_map(|o| match o {
                MalfObjective::Kill(k) => Some(k.clone()),
                _ => None,
            })
            .collect();
        let changes = replace_in(world, &mut kills, &[mob], departing, &mut rng);
        if !changes.is_empty() {
            apply_changes(&mut all, &changes, |o| match o {
                MalfObjective::Kill(k) => Some(k),
                _ => None,
            });
            world.get_mut::<MalfAi>(mob).expect("queried").objectives = all;
            affected.push(mob);
        }
    }
    for mob in holders::<Changeling>(world, departing) {
        let mut all = world
            .get::<Changeling>(mob)
            .map(|c| c.objectives.clone())
            .unwrap_or_default();
        let mut generic: Vec<Objective> = all
            .iter()
            .filter_map(|o| match o {
                LingObjective::Generic(g) => Some(g.clone()),
                _ => None,
            })
            .collect();
        let changes = replace_in(world, &mut generic, &[mob], departing, &mut rng);
        let mut changed = !changes.is_empty();
        apply_changes(&mut all, &changes, |o| match o {
            LingObjective::Generic(g) => Some(g),
            _ => None,
        });
        let mut i = 0;
        while i < all.len() {
            if !matches!(all[i], LingObjective::EscapeIdentity { target: Some(t), .. } if t == departing)
            {
                i += 1;
                continue;
            }
            changed = true;
            match find_target_excluding(world, &[mob], &[], maroon, &[departing], &mut rng) {
                Some(t) => {
                    all[i] = super::changeling::server::identity_theft(world, Some(t));
                    tell_mob(world, mob, Span::UserDanger, TARGET_REPLACED);
                    i += 1;
                }
                None => {
                    let text = all.remove(i).explanation();
                    tell_mob(
                        world,
                        mob,
                        Span::UserDanger,
                        cancelled(NO_NEW_TARGET, &text),
                    );
                }
            }
        }
        if changed {
            world
                .get_mut::<Changeling>(mob)
                .expect("queried")
                .objectives = all;
            if !affected.contains(&mob) {
                affected.push(mob);
            }
        }
    }
    for mob in holders::<Vampire>(world, departing) {
        let mut all = world
            .get::<Vampire>(mob)
            .map(|v| v.objectives.clone())
            .unwrap_or_default();
        let mut generic: Vec<Objective> = all
            .iter()
            .filter_map(|o| match o {
                VampireObjective::Generic(g) => Some(g.clone()),
                _ => None,
            })
            .collect();
        let changes = replace_in(world, &mut generic, &[mob], departing, &mut rng);
        let mut changed = !changes.is_empty();
        apply_changes(&mut all, &changes, |o| match o {
            VampireObjective::Generic(g) => Some(g),
            _ => None,
        });
        let mut i = 0;
        while i < all.len() {
            if !matches!(all[i], VampireObjective::Protect { target: Some(t), .. } if t == departing)
            {
                i += 1;
                continue;
            }
            changed = true;
            match find_target_excluding(world, &[mob], &[], protect, &[departing], &mut rng) {
                Some(t) => {
                    let text = format!("Защитите {}.", target_text(world, t));
                    all[i] = VampireObjective::Protect {
                        target: Some(t),
                        text,
                    };
                    tell_mob(world, mob, Span::UserDanger, TARGET_REPLACED);
                    i += 1;
                }
                None => {
                    let text = all.remove(i).explanation();
                    tell_mob(
                        world,
                        mob,
                        Span::UserDanger,
                        cancelled(NO_NEW_TARGET, &text),
                    );
                }
            }
        }
        if changed {
            world.get_mut::<Vampire>(mob).expect("queried").objectives = all;
            affected.push(mob);
        }
    }

    // `/datum/objective/mutiny/replace_unavailable_target`: tied to the original heads.
    let revs = super::revolution::server::drop_target(world, departing);
    for rev in revs {
        let text = cancelled(
            NO_REPLACEMENT,
            &super::revolution::server::mutiny_text(world, departing),
        );
        tell_mob(world, rev, Span::UserDanger, text);
    }
    world.insert_resource(super::dynamic::DynamicRng(rng));

    affected.sort();
    affected.dedup();
    for mob in affected {
        announce_objectives(world, mob);
        super::changeling::server::refresh(world, mob);
        super::vampire::server::refresh(world, mob);
    }
}

/// The `C` antagonists other than `departing`, in a stable order.
fn holders<C: Component>(world: &mut World, departing: Entity) -> Vec<Entity> {
    let mut out: Vec<Entity> = world
        .query_filtered::<Entity, With<C>>()
        .iter(world)
        .filter(|&e| e != departing)
        .collect();
    out.sort();
    out
}

fn itself(o: &mut Objective) -> Option<&mut Objective> {
    Some(o)
}

/// `cancel_unavailable_target(reason)`'s message.
fn cancelled(reason: &str, explanation: &str) -> String {
    format!("Ваша цель покинула раунд. {reason} Задание отменено: {explanation}")
}

/// `replace_unavailable_target` for every objective of `list` targeting `departing`: a new
/// target or the objective is removed; the `owners` are told. Returns what changed.
fn replace_in(
    world: &mut World,
    list: &mut Vec<Objective>,
    owners: &[Entity],
    departing: Entity,
    rng: &mut Rng,
) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut i = 0;
    while i < list.len() {
        if list[i].target() != Some(departing) {
            i += 1;
            continue;
        }
        let kind = list[i].kind.clone();
        let found = new_target_for(world, &kind, owners, list, departing, rng);
        match found {
            Some(kind) => {
                let new = objective(world, kind);
                changes.push((list[i].clone(), Some(new.clone())));
                list[i] = new;
                for &owner in owners {
                    tell_mob(world, owner, Span::UserDanger, TARGET_REPLACED);
                }
                i += 1;
            }
            None => {
                let old = list.remove(i);
                for &owner in owners {
                    tell_mob(
                        world,
                        owner,
                        Span::UserDanger,
                        cancelled(NO_NEW_TARGET, &old.explanation),
                    );
                }
                changes.push((old, None));
            }
        }
    }
    changes
}

/// The objective `kind` with a new target other than `departing`, if one is found.
fn new_target_for(
    world: &mut World,
    kind: &ObjectiveKind,
    owners: &[Entity],
    existing: &[Objective],
    departing: Entity,
    rng: &mut Rng,
) -> Option<ObjectiveKind> {
    let ctor: fn(Option<Entity>) -> ObjectiveKind = match kind {
        ObjectiveKind::Assassinate { .. } => assassinate,
        ObjectiveKind::Maroon { .. } => maroon,
        ObjectiveKind::Protect { .. } => protect,
        ObjectiveKind::Jailbreak { .. } => jailbreak,
        ObjectiveKind::Detain { .. } => detain,
        ObjectiveKind::Debrain { .. } => debrain,
        ObjectiveKind::Destroy { .. } => {
            let possible: Vec<Entity> = active_ais(world)
                .into_iter()
                .filter(|e| !owners.contains(e) && *e != departing)
                .collect();
            if possible.is_empty() {
                return None;
            }
            let target = possible[rng.range(0, possible.len() as i64 - 1) as usize];
            return Some(ObjectiveKind::Destroy {
                target: Some(target),
            });
        }
        _ => return None,
    };
    let target = find_target_excluding(world, owners, existing, ctor, &[departing], rng)?;
    Some(ctor(Some(target)))
}

/// The `changes` [`replace_in`] made to a copy, made to the list holding the originals.
fn apply_changes<T>(
    list: &mut Vec<T>,
    changes: &[Change],
    inner: impl Fn(&mut T) -> Option<&mut Objective>,
) {
    list.retain_mut(|item| {
        let Some(o) = inner(item) else {
            return true;
        };
        match changes.iter().find(|(old, _)| old == o) {
            Some((_, Some(new))) => {
                *o = new.clone();
                true
            }
            Some((_, None)) => false,
            None => true,
        }
    });
}

/// `/datum/mind/announce_objectives`: every objective of the mind's antagonist datums.
fn announce_objectives(world: &mut World, mob: Entity) {
    let mut lines: Vec<String> = Vec::new();
    if let Some(t) = world.get::<super::traitor::Traitor>(mob) {
        lines.extend(t.objectives.iter().map(|o| o.explanation.clone()));
    }
    if let Some(b) = world.get::<super::brother::Brother>(mob) {
        lines.extend(b.objectives.iter().map(|o| o.explanation.clone()));
    }
    if let Some(s) = world.get::<super::spy::Spy>(mob) {
        lines.extend(s.objectives.iter().map(|o| o.explanation.clone()));
    }
    if let Some(c) = world.get::<super::changeling::server::Changeling>(mob) {
        lines.extend(c.objectives.iter().map(|o| o.explanation()));
    }
    if let Some(v) = world.get::<super::vampire::server::Vampire>(mob) {
        lines.extend(v.objectives.iter().map(|o| o.explanation()));
    }
    if let Some(m) = world.get::<crate::silicon::malf::MalfAi>(mob) {
        lines.extend(m.objectives.iter().map(|o| o.explanation().to_owned()));
    }
    tell_mob(world, mob, Span::Notice, "Ваши текущие задачи:");
    for (i, line) in lines.iter().enumerate() {
        tell_mob(
            world,
            mob,
            Span::Plain,
            format!("Задача #{}: {line}", i + 1),
        );
    }
}

/// `forge_traitor_objectives` + `forge_ending_objective`: the objectives and the ending one
/// (escape, martyr or, for a hijacker, hijack, which tg keeps out of the list).
pub fn forge_traitor_objectives(
    world: &mut World,
    owner: Entity,
    targets: &[StealItemDef],
    rng: &mut Rng,
) -> (Vec<Objective>, ObjectiveKind) {
    let joined = joined_players(world);
    let hijacker = joined >= HIJACK_MIN_PLAYERS && rng.prob(HIJACK_PROB);
    let mut objectives = Vec::new();
    for _ in usize::from(hijacker)..TRAITOR_OBJECTIVES_AMOUNT {
        let generated = forge_single(world, &[owner], &objectives, targets, rng);
        objectives.push(generated);
    }
    if hijacker {
        return (objectives, ObjectiveKind::Hijack);
    }
    let martyr_ok = objectives.iter().all(Objective::martyr_compatible);
    let ending = if martyr_ok && rng.prob(MARTYR_PROB) {
        ObjectiveKind::Martyr
    } else {
        ObjectiveKind::Escape
    };
    objectives.push(objective(world, ending.clone()));
    (objectives, ending)
}

/// `/datum/team/brother_team/forge_brother_objectives` for the team's `owners` (its members when
/// the first one joins): convert a brother, `BROTHER_OBJECTIVES_AMOUNT` kill or steal objectives
/// (one more for a team that may convert two, one less for a hijacker, at least one), then
/// hijack (10%) or escape.
pub fn forge_brother_objectives(
    world: &mut World,
    owners: &[Entity],
    brothers_left: u32,
    targets: &[StealItemDef],
    rng: &mut Rng,
) -> Vec<Objective> {
    let mut objectives = vec![objective(world, ObjectiveKind::ConvertBrother)];
    let hijacker = rng.prob(HIJACK_PROB);
    let count = (BROTHER_OBJECTIVES_AMOUNT + usize::from(brothers_left > 2))
        .saturating_sub(usize::from(hijacker))
        .max(1);
    for _ in 0..count {
        let generated = forge_single(world, owners, &objectives, targets, rng);
        objectives.push(generated);
    }
    let ending = if hijacker {
        ObjectiveKind::Hijack
    } else {
        ObjectiveKind::Escape
    };
    objectives.push(objective(world, ending));
    objectives
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::CarriedBy;
    use crate::storage::StoredIn;

    fn steal_def(target: &str) -> StealItemDef {
        StealItemDef {
            path: "/datum/objective_item/steal/caplaser".into(),
            name: "капитанское антикварное лазерное оружие".into(),
            targetitem: target.into(),
            exists_on_map: true,
            ..default()
        }
    }

    fn item(world: &mut World, path: &str) -> Entity {
        world
            .spawn(DmItem {
                path: path.into(),
                ..default()
            })
            .id()
    }

    #[test]
    fn kill_objectives_complete_when_the_target_is_dead_or_gone() {
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, PlayerJob(0))).id();
        let target = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Боб")))
            .id();
        let kill = Objective {
            kind: ObjectiveKind::Assassinate {
                target: Some(target),
            },
            explanation: String::new(),
        };
        let end = RoundEnd::default();
        assert!(!kill.check_completion(&world, &[owner], end));
        world.entity_mut(target).insert(Stat::SoftCrit);
        assert!(!kill.check_completion(&world, &[owner], end));
        world.entity_mut(target).insert(Stat::Dead);
        assert!(kill.check_completion(&world, &[owner], end));
        world.despawn(target);
        assert!(kill.check_completion(&world, &[owner], end));
        // A free objective is always complete.
        let free = objective(&world, assassinate(None));
        assert_eq!(free.explanation, FREE_OBJECTIVE);
        assert!(free.check_completion(&world, &[owner], end));
    }

    #[test]
    fn steal_needs_the_item_anywhere_on_the_owner() {
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, Inventory::default())).id();
        let steal = Objective {
            kind: ObjectiveKind::Steal {
                item: Some(steal_def("/obj/item/gun/energy/laser/captain")),
            },
            explanation: String::new(),
        };
        let end = RoundEnd::default();
        assert!(!steal.check_completion(&world, &[owner], end));
        // In a box in the backpack: found (a subtype counts, as `istype`).
        let pack = item(&mut world, "/obj/item/storage/backpack");
        let boxed = item(&mut world, "/obj/item/storage/box");
        let laser = item(&mut world, "/obj/item/gun/energy/laser/captain/scattershot");
        world.entity_mut(pack).insert(CarriedBy(owner));
        world.entity_mut(boxed).insert(StoredIn(pack));
        world.entity_mut(laser).insert(StoredIn(boxed));
        world.get_mut::<Inventory>(owner).unwrap().back = Some(pack);
        assert!(steal.check_completion(&world, &[owner], end));
        // Dropped: not any more.
        world.entity_mut(laser).remove::<StoredIn>();
        assert!(!steal.check_completion(&world, &[owner], end));
    }

    #[test]
    fn escape_and_martyr_follow_the_owner() {
        let mut world = World::new();
        let owner = world.spawn(Stat::Conscious).id();
        let escape = objective(&world, ObjectiveKind::Escape);
        let martyr = objective(&world, ObjectiveKind::Martyr);
        let forced = RoundEnd { force_ending: true };
        assert!(escape.check_completion(&world, &[owner], forced));
        assert!(!escape.check_completion(&world, &[owner], RoundEnd::default()));
        assert!(!martyr.check_completion(&world, &[owner], forced));
        world.entity_mut(owner).insert(Stat::Dead);
        assert!(!escape.check_completion(&world, &[owner], forced));
        assert!(martyr.check_completion(&world, &[owner], forced));
        assert!(!objective(&world, ObjectiveKind::Hijack).check_completion(
            &world,
            &[owner],
            forced
        ));
    }

    #[test]
    fn forging_picks_real_targets_and_an_ending() {
        let mut world = World::new();
        world.insert_resource(Jobs::new(crate::jobs::fallback_jobs(), 0));
        let owner = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Агент")))
            .id();
        let crew = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Боб")))
            .id();
        world.spawn((Stat::Dead, PlayerJob(0), Name::new("Труп")));
        item(&mut world, "/obj/item/gun/energy/laser/captain");
        let targets = vec![
            steal_def("/obj/item/gun/energy/laser/captain"),
            // Not on the map: never picked.
            steal_def("/obj/item/hand_tele"),
        ];
        for seed in 0..40 {
            let mut rng = Rng::new(seed);
            let (objectives, ending) =
                forge_traitor_objectives(&mut world, owner, &targets, &mut rng);
            assert_eq!(objectives.len(), TRAITOR_OBJECTIVES_AMOUNT + 1);
            assert_eq!(objectives.last().unwrap().kind, ending);
            assert!(matches!(
                ending,
                ObjectiveKind::Escape | ObjectiveKind::Martyr
            ));
            for o in &objectives[..TRAITOR_OBJECTIVES_AMOUNT] {
                match &o.kind {
                    // The only living crew member, at most once per kind.
                    ObjectiveKind::Assassinate { target } | ObjectiveKind::Maroon { target } => {
                        assert!(target.is_none() || *target == Some(crew));
                    }
                    ObjectiveKind::Steal { item } => {
                        assert!(item.as_ref().is_none_or(|i| {
                            i.targetitem == "/obj/item/gun/energy/laser/captain"
                        }))
                    }
                    other => panic!("{other:?}"),
                }
            }
            let kills = objectives
                .iter()
                .filter(|o| o.kind == assassinate(Some(crew)))
                .count();
            assert!(kills <= 1);
            if ending == ObjectiveKind::Martyr {
                assert!(objectives[..2].iter().all(Objective::martyr_compatible));
            }
        }
        let kill = objective(&world, assassinate(Some(crew)));
        let assistant = job_ru("Assistant").unwrap_or("Assistant");
        assert_eq!(kill.explanation, format!("Убейте Боб, {assistant}."));
    }

    fn held(world: &mut World, owner: Entity, thing: Entity) {
        world.entity_mut(thing).insert(CarriedBy(owner));
        world.get_mut::<Inventory>(owner).unwrap().back = Some(thing);
    }

    #[test]
    fn special_steal_targets_check_what_they_hold() {
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, Inventory::default())).id();
        let end = RoundEnd::default();
        let disk = Objective {
            kind: ObjectiveKind::Steal {
                item: Some(StealItemDef {
                    path: NUKEDISC.into(),
                    targetitem: "/obj/item/disk/nuclear".into(),
                    special: true,
                    ..default()
                }),
            },
            explanation: String::new(),
        };
        // `fake = TRUE` disks do not count.
        let fake = item(&mut world, "/obj/item/disk/nuclear/fake/obvious");
        held(&mut world, owner, fake);
        assert!(!disk.check_completion(&world, &[owner], end));
        let real = item(&mut world, "/obj/item/disk/nuclear");
        held(&mut world, owner, real);
        assert!(disk.check_completion(&world, &[owner], end));

        // A card counts only with a living AI inside.
        let ai_steal = Objective {
            kind: ObjectiveKind::Steal {
                item: Some(StealItemDef {
                    path: FUNCTIONAL_AI.into(),
                    targetitem: AICARD.into(),
                    special: true,
                    ..default()
                }),
            },
            explanation: String::new(),
        };
        let card = item(&mut world, AICARD);
        held(&mut world, owner, card);
        assert!(!ai_steal.check_completion(&world, &[owner], end));
        let eye = world.spawn_empty().id();
        let ai = world
            .spawn((
                crate::silicon::ai::AiCore {
                    eye,
                    control_disabled: false,
                    connected_robots: Vec::new(),
                },
                crate::silicon::ai::AiInside::Card(card),
                Stat::Conscious,
            ))
            .id();
        assert!(ai_steal.check_completion(&world, &[owner], end));
        world.entity_mut(ai).insert(Stat::Dead);
        assert!(!ai_steal.check_completion(&world, &[owner], end));
    }

    #[test]
    fn the_extraction_targets_are_offered_and_the_supermatter_is_not() {
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, PlayerJob(0))).id();
        let special = |path: &str, target: &str| StealItemDef {
            path: path.into(),
            targetitem: target.into(),
            special: true,
            ..default()
        };
        let targets = [
            special(
                "/datum/objective_item/steal/supermatter",
                "/obj/item/nuke_core/supermatter_sliver",
            ),
            special(STEAL_EQUIPMENT[1].0, "/obj/item/disk/computer/hdd_theft"),
        ];
        for seed in 0..20 {
            let mut rng = Rng::new(seed);
            let picked = find_steal_target(&mut world, &[owner], &[], &targets, &mut rng);
            assert_eq!(picked.unwrap().path, STEAL_EQUIPMENT[1].0);
        }
    }

    #[test]
    fn jailbreak_and_detain_follow_the_escape() {
        let mut world = World::new();
        let owner = world.spawn(Stat::Conscious).id();
        let target = world.spawn(Stat::Conscious).id();
        let free_run = objective(&world, jailbreak(Some(target)));
        let custody = objective(&world, detain(Some(target)));
        let end = RoundEnd::default();
        assert!(!free_run.check_completion(&world, &[owner], end));
        assert!(!custody.check_completion(&world, &[owner], end));
        // A nuked station lets everybody alive escape.
        world.insert_resource(crate::antag::nukeop::server::NukeOutcome {
            station_was_nuked: true,
            station_nuke_source: None,
        });
        assert!(free_run.check_completion(&world, &[owner], end));
        assert!(!custody.check_completion(&world, &[owner], end));
        world.entity_mut(target).insert(Stat::Dead);
        assert!(!free_run.check_completion(&world, &[owner], end));
        assert!(free_run.martyr_compatible() && custody.martyr_compatible());
        assert_eq!(
            objective(&world, jailbreak(None)).explanation,
            FREE_OBJECTIVE
        );
    }

    #[test]
    fn debrain_needs_the_brain_on_a_living_owner() {
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, Inventory::default())).id();
        let body = world.spawn(Stat::Conscious).id();
        let in_body = objective(&world, debrain(Some(body)));
        let end = RoundEnd::default();
        assert!(!in_body.check_completion(&world, &[owner], end));
        // The mind went into the brain's mob.
        let brain = item(&mut world, "/obj/item/organ/brain");
        let brainmob = world
            .spawn(crate::medical::brainmob::BrainMob { container: brain })
            .id();
        let theft = objective(&world, debrain(Some(brainmob)));
        assert!(!theft.check_completion(&world, &[owner], end));
        held(&mut world, owner, brain);
        assert!(theft.check_completion(&world, &[owner], end));
        world.entity_mut(owner).insert(Stat::Dead);
        assert!(!theft.check_completion(&world, &[owner], end));
    }

    #[test]
    fn capture_counts_the_holding_area() {
        let mut world = World::new();
        let holding = world
            .spawn(ss13_mapload::DmPower {
                path: HOLDING_AREA.into(),
                ..default()
            })
            .id();
        let mut areas = ss13_mapload::Areas::default();
        areas.add_area(holding);
        assert!(areas.add_level(1, 5, 5, holding));
        world.insert_resource(areas);
        let pos = ss13_shared::TilePos::new(2, 2, 1);
        world.spawn((Stat::Conscious, HumanLook::random_assistant(1), pos));
        world.spawn((Stat::Dead, HumanLook::random_assistant(2), pos));
        // Off the map: not captured.
        world.spawn((Stat::Conscious, HumanLook::random_assistant(3)));
        assert!((captured_amount(&world) - 1.5).abs() < 1e-4);
        let capture = objective(&world, ObjectiveKind::Capture { amount: 2 });
        assert!(!capture.check_completion(&world, &[], RoundEnd::default()));
        world.spawn((Stat::Conscious, HumanLook::random_assistant(4), pos));
        assert!(capture.check_completion(&world, &[], RoundEnd::default()));
    }

    #[test]
    fn organs_count_only_fresh_organic_ones() {
        use crate::medical::organs::{Organ, Slot};
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, Inventory::default())).id();
        let pack = item(&mut world, "/obj/item/storage/backpack");
        held(&mut world, owner, pack);
        let mut organs = Vec::new();
        for _ in 0..ORGANS_TO_STEAL {
            let organ = world
                .spawn(Organ::new(Slot::Stomach, "/obj/item/organ/stomach"))
                .id();
            world.entity_mut(organ).insert(StoredIn(pack));
            organs.push(organ);
        }
        let steal = objective(&world, ObjectiveKind::StealOrgans);
        let end = RoundEnd::default();
        assert!(steal.check_completion(&world, &[owner], end));
        world.get_mut::<Organ>(organs[0]).unwrap().failing = true;
        assert!(!steal.check_completion(&world, &[owner], end));
        world.get_mut::<Organ>(organs[0]).unwrap().failing = false;
        world.get_mut::<Organ>(organs[1]).unwrap().robotic = true;
        assert!(!steal.check_completion(&world, &[owner], end));
    }

    #[test]
    fn a_target_leaving_the_round_is_replaced_or_the_objective_cancelled() {
        let mut world = World::new();
        let owner = world.spawn((Stat::Conscious, PlayerJob(0))).id();
        let departing = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Боб")))
            .id();
        let other = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Алиса")))
            .id();
        let mut rng = Rng::new(1);
        let mut list = vec![
            objective(&world, assassinate(Some(departing))),
            objective(&world, ObjectiveKind::Escape),
        ];
        let changes = replace_in(&mut world, &mut list, &[owner], departing, &mut rng);
        assert_eq!(changes.len(), 1);
        assert_eq!(list[0].kind, assassinate(Some(other)));
        assert!(list[0].explanation.contains("Алиса"));
        // A copy elsewhere (a brother's) follows the same change.
        let mut copy = vec![
            changes[0].0.clone(),
            objective(&world, ObjectiveKind::Escape),
        ];
        apply_changes(&mut copy, &changes, itself);
        assert_eq!(copy, list);

        // Nobody else left to target: the objective is cancelled.
        world.entity_mut(other).insert(Stat::Dead);
        let mut list = vec![objective(&world, maroon(Some(departing)))];
        let changes = replace_in(&mut world, &mut list, &[owner], departing, &mut rng);
        assert!(list.is_empty());
        assert_eq!(changes[0].1, None);
    }

    #[test]
    fn cryo_departure_retargets_a_traitor() {
        use crate::antag::traitor::Traitor;
        let mut world = World::new();
        let departing = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Боб")))
            .id();
        let other = world
            .spawn((Stat::Conscious, PlayerJob(0), Name::new("Алиса")))
            .id();
        let traitor = world.spawn((Stat::Conscious, PlayerJob(0))).id();
        let objectives = vec![
            objective(&world, protect(Some(departing))),
            objective(&world, ObjectiveKind::Escape),
        ];
        world.entity_mut(traitor).insert(Traitor {
            key: String::new(),
            employer: String::new(),
            flavor: default(),
            objectives,
            ending: ObjectiveKind::Escape,
            uplink: None,
            code: None,
            unlock_text: String::new(),
            memory: String::new(),
            failsafe_code: None,
            can_assign_self_objectives: false,
        });
        replace_unavailable_objectives(&mut world, departing);
        let kept = world.get::<Traitor>(traitor).unwrap().objectives.clone();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].kind, protect(Some(other)));
    }
}
