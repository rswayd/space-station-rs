//! tg `escape_captivity` (`basic_mobs/basic_subtrees/escape_captivity.bt.json` and its
//! `_pacifist` variant), the first branch of most controllers' trees: a pawn buckled to an
//! object, shut in a container, grabbed by an enemy or restrained struggles free
//! (`execute_resist`); a basic mob smashes a dangerous buckle (kitchen spike, alien nest, energy
//! net) or a container its `obj_damage` gets through instead. Which controllers have it is
//! tg's table below ([`escape_kind`]).

use bevy::prelude::*;
use ss13_mapload::DmObj;

use super::behaviors::{Behavior, DELAY_RUNNING, DELAY_SUCCEED, FAIL, Perform, Strategy};
use super::bt::{Abort, Cond, Kind, Node, decorator, leaf, selector};
use super::{AiCtx, Key, Value};
use crate::closets::InCloset;
use crate::health::Stat;
use crate::medical::surgery::Buckled;
use crate::mobs::BasicMob;

/// `TRAIT_DANGEROUS_BUCKLE` holders.
const DANGEROUS_BUCKLES: [&str; 3] = [
    "/obj/structure/kitchenspike",
    "/obj/structure/bed/nest",
    "/obj/structure/energy_net",
];
/// `break_out_of_object` `time_between_perform`.
const BREAK_OUT_COOLDOWN: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaptivityCond {
    /// `pawn_buckled_to_obj`: writes the buckle to `BB_BASIC_MOB_ESCAPE_TARGET`.
    BuckledToObj,
    /// `pawn_contained_in_obj`: writes the container to `BB_BASIC_MOB_ESCAPE_TARGET`.
    ContainedInObj,
    /// `pawn_grabbed_by_enemy` with the controller's targeting strategy.
    GrabbedByEnemy(Strategy),
    /// `pawn_is_restrained`.
    Restrained,
    /// `buckle_target_dangerous`.
    BuckleDangerous,
    /// `container_attackable`.
    ContainerAttackable,
}

impl CaptivityCond {
    pub fn check(self, ctx: &mut AiCtx) -> bool {
        let world = &*ctx.world;
        let pawn = ctx.pawn;
        match self {
            Self::BuckledToObj => {
                // `isobj(pawn.buckled)`: not ridden on another mob.
                let Some(Buckled(obj)) = world.get::<Buckled>(pawn).copied() else {
                    return false;
                };
                if world.get::<Stat>(obj).is_some() {
                    return false;
                }
                ctx.bb.set(Key::EscapeTarget, Value::Entity(obj));
                true
            }
            Self::ContainedInObj => {
                // A mob's loc that is no turf: the containers hold mobs as `InCloset`.
                let Some(container) = world.get::<InCloset>(pawn).map(|c| c.closet) else {
                    return false;
                };
                ctx.bb.set(Key::EscapeTarget, Value::Entity(container));
                true
            }
            Self::GrabbedByEnemy(strategy) => {
                let Some(puller) = world
                    .get::<crate::pull::PulledBy>(pawn)
                    .map(crate::pull::PulledBy::puller)
                else {
                    return false;
                };
                // The pawn's `Chokehold` is its puller's `grab_state` above `GRAB_PASSIVE`.
                let grabbed = world
                    .get::<crate::pull::Chokehold>(pawn)
                    .is_some_and(|c| c.0 > crate::pull::GrabState::Passive);
                grabbed
                    && strategy.valid(ctx, puller, 0)
                    && !crate::mobs::pets::is_friend(world, pawn, puller)
            }
            Self::Restrained => crate::status_effects::incapacitation(world, pawn).restrained,
            Self::BuckleDangerous => ctx
                .bb
                .entity(Key::EscapeTarget)
                .and_then(|t| world.get::<DmObj>(t))
                .is_some_and(|o| {
                    DANGEROUS_BUCKLES
                        .iter()
                        .any(|root| ss13_mapload::fidelity::is_under(&o.path, root))
                }),
            Self::ContainerAttackable => {
                let Some(basic) = world.get::<BasicMob>(pawn) else {
                    return false;
                };
                ctx.bb
                    .entity(Key::EscapeTarget)
                    .and_then(|t| world.get::<DmObj>(t))
                    .is_some_and(|o| basic.def.obj_damage > o.damage_deflection)
            }
        }
    }
}

#[derive(Debug)]
pub enum CaptivityLeaf {
    /// `break_out_of_object/from_bb` on `BB_BASIC_MOB_ESCAPE_TARGET`.
    BreakOut,
    /// `resist`.
    Resist,
}

impl CaptivityLeaf {
    pub fn cooldown(&self) -> f64 {
        match self {
            Self::BreakOut => BREAK_OUT_COOLDOWN,
            Self::Resist => 0.0,
        }
    }

    pub fn setup(&mut self, ctx: &mut AiCtx) -> bool {
        match self {
            Self::BreakOut => escape_target(ctx).is_some(),
            Self::Resist => true,
        }
    }

    pub fn perform(&mut self, ctx: &mut AiCtx) -> Perform {
        match self {
            Self::BreakOut => {
                let Some(target) = escape_target(ctx) else {
                    return FAIL;
                };
                break_out_blow(ctx, target);
                DELAY_RUNNING
            }
            Self::Resist => {
                crate::pull::execute_resist(ctx.world, Entity::PLACEHOLDER, ctx.pawn);
                DELAY_SUCCEED
            }
        }
    }
}

/// `should_attack_target`: the escape target still exists and holds the pawn.
fn escape_target(ctx: &AiCtx) -> Option<Entity> {
    let target = ctx.bb.entity(Key::EscapeTarget)?;
    ctx.world.get_entity(target).ok()?;
    let inside = ctx.world.get::<InCloset>(ctx.pawn).map(|c| c.closet) == Some(target);
    let buckled = ctx.world.get::<Buckled>(ctx.pawn).map(|b| b.0) == Some(target);
    (inside || buckled).then_some(target)
}

/// `ai_interact(target, combat_mode = TRUE)`: a basic mob's blow on the object; another pawn
/// (a monkey) clicks it in combat mode.
fn break_out_blow(ctx: &mut AiCtx, target: Entity) {
    if ctx.world.get::<BasicMob>(ctx.pawn).is_some() {
        crate::mobs::defense::attack_obj(ctx.world, ctx.pawn, target);
        return;
    }
    let (Some(from), Some(&to)) = (
        ctx.pawn_pos(),
        ctx.world.get::<ss13_shared::TilePos>(target),
    ) else {
        return;
    };
    let ready = ctx
        .world
        .get::<crate::combat::NextMove>(ctx.pawn)
        .is_none_or(|n| ctx.now >= n.0);
    if !ready {
        return;
    }
    if let Some(mut mode) = ctx.world.get_mut::<crate::combat::CombatMode>(ctx.pawn) {
        mode.set_if_neq(crate::combat::CombatMode(true));
    }
    // No client: the click consumers act on `mob`.
    ctx.world.write_message(crate::click::ClickResolved {
        client: Entity::PLACEHOLDER,
        mob: ctx.pawn,
        mob_pos: from,
        target,
        target_pos: to,
        modifiers: default(),
    });
}

/// The `escape_captivity` subtree (`pacifist`: `escape_captivity/pacifist`, which never attacks
/// what holds it). `strategy` is the controller's `BB_TARGETING_STRATEGY`.
pub fn escape_captivity(pacifist: bool, strategy: Strategy) -> Node {
    let resist = || leaf(Behavior::Captivity(CaptivityLeaf::Resist));
    let break_out_or_resist = |gate: CaptivityCond| {
        if pacifist {
            resist()
        } else {
            selector(vec![
                decorator(
                    Cond::Captivity(gate),
                    false,
                    Abort::None,
                    leaf(Behavior::Captivity(CaptivityLeaf::BreakOut)),
                ),
                resist(),
            ])
        }
    };
    selector(vec![
        decorator(
            Cond::Captivity(CaptivityCond::BuckledToObj),
            false,
            Abort::Lower,
            break_out_or_resist(CaptivityCond::BuckleDangerous),
        ),
        decorator(
            Cond::Captivity(CaptivityCond::ContainedInObj),
            false,
            Abort::Lower,
            break_out_or_resist(CaptivityCond::ContainerAttackable),
        ),
        decorator(
            Cond::Captivity(CaptivityCond::GrabbedByEnemy(strategy)),
            false,
            Abort::Lower,
            resist(),
        ),
        decorator(
            Cond::Captivity(CaptivityCond::Restrained),
            false,
            Abort::Lower,
            resist(),
        ),
    ])
}

/// Whether tg controller `path` starts its tree with `escape_captivity` (`Some(false)`) or its
/// pacifist variant (`Some(true)`): the nearest of its types with a `*.bt.json` in the table.
pub fn escape_kind(path: &str) -> Option<bool> {
    ESCAPE_TREES
        .iter()
        .filter(|(root, _)| ss13_mapload::fidelity::is_under(path, root))
        .max_by_key(|(root, _)| root.len())
        .and_then(|&(_, kind)| kind)
}

const BC: &str = "/datum/ai_controller/basic_controller";

/// Controller types with their own `*.bt.json` that reach `escape_captivity` (`Some(pacifist)`),
/// and the subtypes of those whose own tree does not (`None`).
static ESCAPE_TREES: std::sync::LazyLock<Vec<(String, Option<bool>)>> =
    std::sync::LazyLock::new(|| {
        const FULL: &[&str] = &[
            "alien",
            "basilisk",
            "bear",
            "bileworm",
            "blob_spore",
            "blob_zombie",
            "blobbernaut",
            "bot/dedbot",
            "brimdemon",
            "carp",
            "clown",
            "cockroach/aggro",
            "cockroach/glockroach",
            "cockroach/mobroach",
            "cow/moonicorn",
            "crab",
            "dark_wizard",
            "eyeball",
            "faithless",
            "fake_crewman",
            "festivus_pole",
            "fox",
            "frog/trash",
            "garden_gnome",
            "ghost",
            "giant_spider",
            "goliath",
            "goose",
            "gorilla",
            "gutlunch/gutlunch_warrior",
            "hivebot/mechanic",
            "hivebot/ranged",
            "ice_demon",
            "ice_whelp",
            "illusion",
            "leaper",
            "legion",
            "legion_lesser",
            "living_limb_flesh",
            "lobstrosity",
            "mega_arachnid",
            "meteor_heart",
            "mimic_copy",
            "mook",
            "mouse/rat",
            "netguardian",
            "paper_wizard",
            "pet_cult",
            "polar",
            "proteon",
            "raptor",
            "raw_prophet",
            "regal_rat",
            "revolutionary",
            "rust_walker",
            "seedling/meanie",
            "simple/simple_ability",
            "simple/simple_ability_melee",
            "simple/simple_ability_ranged",
            "simple/simple_ability_retaliate",
            "simple/simple_capricious",
            "simple/simple_goon",
            "simple/simple_hostile",
            "simple/simple_hostile_obstacles",
            "simple/simple_ranged",
            "simple/simple_ranged_retaliate",
            "simple/simple_retaliate",
            "simple/simple_skirmisher",
            "slime",
            "snake",
            "stalker",
            "star_gazer",
            "statue",
            "thing_boss",
            "trooper",
            "vatbeast",
            "watcher",
            "wizard",
            "wolf",
            "wraith",
            "wumborian_fugu",
            "zombie",
        ];
        const PACIFIST: &[&str] = &[
            "baby_raptor",
            "babygrub",
            "bot",
            "cat/bread",
            "cat/cake",
            "giant_spider/pest",
            "giant_spider/weak",
            "gutlunch/gutlunch_baby",
            "gutlunch/gutlunch_milk",
            "lobstrosity/juvenile/calm",
            "mimic_crate",
            "seedling",
            "spaceman",
            "spiderling",
            "suspicious_mannequin",
            "trader",
            "young_spider",
        ];
        const NONE: &[&str] = &[
            "bot/mulebot",
            "carp/passive",
            "carp/pet",
            "fox/docile",
            "giant_spider/retaliate",
            "goose/calm",
            "mimic_copy/gun",
            "zombie/stupid",
        ];
        let mut table: Vec<(String, Option<bool>)> = Vec::new();
        for (names, kind) in [(FULL, Some(false)), (PACIFIST, Some(true)), (NONE, None)] {
            table.extend(names.iter().map(|n| (format!("{BC}/{n}"), kind)));
        }
        table.push(("/datum/ai_controller/blood_drunk_miner".into(), Some(false)));
        table
    });

/// The strategy of the first `acquire_target` leaf under `node` (tg `BB_TARGETING_STRATEGY`).
pub fn targeting_strategy(node: &Node) -> Option<Strategy> {
    match &node.kind {
        Kind::Selector { children, .. }
        | Kind::Sequence { children, .. }
        | Kind::Parallel { children, .. } => children.iter().find_map(targeting_strategy),
        Kind::Subplan { child, .. }
        | Kind::Decorator { child, .. }
        | Kind::TimeLimit { child, .. } => targeting_strategy(child),
        Kind::Leaf { behavior, .. } => match behavior {
            Behavior::AcquireCombatTarget { strategy, .. } => Some(*strategy),
            _ => None,
        },
    }
}

/// `escape` as the first branch of the tree: the first child of a root selector (where tg's
/// json has it), else a selector over it and the roots.
pub fn prepend(escape: Node, mut roots: Vec<Node>) -> Vec<Node> {
    if roots.len() == 1
        && let Kind::Selector { children, .. } = &mut roots[0].kind
    {
        children.insert(0, escape);
        return roots;
    }
    let mut children = vec![escape];
    children.extend(roots);
    vec![selector(children)]
}
