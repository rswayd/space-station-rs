//! Windows, grilles, railings and platforms by hand, alt-click and tool (server), after tg
//! `code/game/objects/structures/window.dm`, `grille.dm`, `railings.dm`, `platform.dm`,
//! BandaStation's `objects/code/structures/platform.dm` and `/datum/element/simple_rotation`.
//!
//! - An empty hand knocks on a window, bashes it in combat mode (a paper frame then takes 4
//!   brute). A directional window seen from behind its tile is reached only past what else on
//!   that tile lets the user through (`can_be_reached`); tools on an unreachable one hit it.
//! - An empty hand hits a grille for 5-10 brute, unless the cable under it shocks first (70 %).
//! - Alt-click turns a loose window or railing counterclockwise, alt+right click clockwise, when
//!   nothing else on the tile that blocks construction faces the new way (`ROTATION_NEEDS_ROOM`).
//!   A wooden fence facing north draws at `MOB_LAYER`, a BandaStation platform facing south above
//!   mobs.
//! - Railings: a wrench bolts or unbolts one, wirecutters cut it into rods (2, a corner 1), a
//!   welder repairs it (4 s). BandaStation platforms come apart with a screwdriver into their
//!   sheets (4, a corner 2); tg platforms with a right click: screwdriver 2 s, wrench 4 s.
//! - A full-tile window shows its cracks (`damage75/50/25` of `structures.dmi`). A damaged paper
//!   frame lets the light through and shows its paper torn (`paper-torn`, else `paper-whole`,
//!   drawn under the frame) until it is patched with paper (2 s, +4 integrity each); a hot item
//!   sets it on fire.
//! - A window breaks into its glass's shards and glass decal (and rods if reinforced); a paper
//!   frame into wood and 1-4 sheets of natural paper.
//! - Spray-painted a dark colour a full-tile window turns opaque, any other colour clears it, as
//!   does scrubbing it (`on_painted`, `wash`).
//! - The hardened shuttle window takes no welder, screwdriver, wrench or crowbar
//!   (`tool_blocker`).
//! - Railings let airborne movers over them both ways (`railing/CanPass`, `on_exit`:
//!   `MOVETYPES_NOT_TOUCHING_GROUND`): railings are [`FlyOver`], and a mob that flies
//!   ([`crate::multiz::flies`]) or floats without gravity ([`crate::spacemove::Weightless`], tg
//!   `TRAIT_MOVE_FLOATING` from `NO_GRAVITY_TRAIT`) is [`Airborne`].
// shortcut: `Airborne` is refreshed before each step a mover asks for in the tick's input
// (after `forward_moves`) and when weightlessness or a basic mob comes or goes, not when a trait
// alone changes; a step requested by a system unordered with that one sees the previous state.
// Make flight a component of its own when traits are.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmBorder, DmObj, IconIndex, Opaque};
use ss13_net::chat::server::SendChat;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_shared::{Appearance, Dir, Facing, Layer, Overlay, TilePos};
use ss13_world::{Airborne, FlyOver, MoveRequest, SpatialIndex, WorldSystems};

use crate::combat::{CLICK_CD_MELEE, CombatMode, CombatRng, NextMove};
use crate::construction::{Job, spawn_obj, spawn_stack};
use crate::health::{COMBAT_MESSAGE_RANGE, DamageType};
use crate::inventory::Inventory;
use crate::obj_damage::{
    GRILLE, INDESTRUCTIBLE, Integrity, WINDOW, anchored, is_under, set_anchored, take_damage,
};
use crate::security::name_of;
use crate::sound::{PlaySound, playsound};
use crate::tools::{Actor, DoAfter, ToolKind, do_after, tell, tool_of, tool_usable, use_tool};

const RAILING: &str = ss13_mapload::border::RAILING_ROOT;
const RAILING_CORNER: &str = "/obj/structure/railing/corner";
const WOODEN_FENCE: &str = "/obj/structure/railing/wooden_fence";
/// BandaStation's platforms (railing subtypes).
const BANDA_PLATFORM: &str = "/obj/structure/railing/platform";
const BANDA_PLATFORM_REINFORCED: &str = "/obj/structure/railing/platform/reinforced";
const BANDA_PLATFORM_CORNERS: [&str; 2] = [
    "/obj/structure/railing/platform/corner",
    "/obj/structure/railing/platform/reinforced/corner",
];
/// tg's raised platforms.
pub const PLATFORM: &str = "/obj/structure/platform";
const PAPERFRAME: &str = "/obj/structure/window/paperframe";
const HARDENED_SHUTTLE_WINDOW: &str = "/obj/structure/window/reinforced/shuttle/indestructible";
const PAPER: &str = "/obj/item/paper";
const NATURAL_PAPER: &str = "/obj/item/paper/natural";
const RODS: &str = "/obj/item/stack/rods";
const IRON: &str = "/obj/item/stack/sheet/iron";
const WOOD: &str = "/obj/item/stack/sheet/mineral/wood";
const STRUCTURES_DMI: &str = "icons/obj/structures.dmi";
/// The paper frame's paper (`paperframe::torn`, `paperframe::paper`).
const STRUCTURE_VARIATIONS_DMI: &str = "icons/obj/smooth_structures/structure_variations.dmi";

/// `BLOCKS_CONSTRUCTION_DIR` (`obj_flags`).
const BLOCKS_CONSTRUCTION_DIR: u32 = 1 << 10;
/// `MOB_LAYER`, `ABOVE_MOB_LAYER`.
const MOB_LAYER: f32 = 4.0;
const ABOVE_MOB_LAYER: f32 = 4.1;
/// `paperframe/item_interaction`: `do_after(2 SECONDS)`, `atom_integrity + 4`.
const PATCH_DS: f32 = 20.0;
const PATCH_INTEGRITY: f32 = 4.0;
/// `railing/welder_act`: `use_tool(40)`.
const RAILING_REPAIR_DS: f32 = 40.0;
/// `platform/screwdriver_act_secondary`, `wrench_act_secondary`.
const PLATFORM_SCREW_DS: f32 = 20.0;
const PLATFORM_WRENCH_DS: f32 = 40.0;

mod sounds {
    pub const KNOCK: &str = "sound/effects/glass/glassknock.ogg";
    pub const BASH: &str = "sound/effects/glass/glassbash.ogg";
    /// `SFX_PAGE_TURN`.
    pub const PAGE_TURN: &str = "page_turn";
    pub const SLASHMISS: &str = "sound/items/weapons/slashmiss.ogg";
    pub use ss13_mapload::sound::files::DECONSTRUCT;
}

/// The `do_after`s of this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowJob {
    /// A welder on a railing.
    RailingRepair,
    /// A screwdriver or wrench on a tg platform (right click).
    PlatformApart,
    /// The held paper patches the paper frame.
    Patch,
}

pub struct WindowStructuresPlugin;

impl Plugin for WindowStructuresPlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // tg `window/attack_hand` (knock, bash), `grille/attack_hand` (a hit).
        app.add_click_handler(ClickPhase::EmptyHand, 2991, |w, c| {
            attack_hand(w, c.client, c.mob, c.target)
        });
        // Railing and platform tools, paper on a paper frame, tools on an unreachable window.
        app.add_click_handler(ClickPhase::HeldOnTarget, 4481, |w, c| {
            c.held
                .is_some_and(|h| item_interaction(w, c.client, c.mob, h, c.target, c.modifiers))
        });
        app.add_observer(dir_layer_on_add)
            .add_observer(railing_fly_over)
            .add_observer(
                |add: On<Add<crate::spacemove::Weightless>>, mut commands: Commands| {
                    queue_airborne(&mut commands, add.entity);
                },
            )
            .add_observer(
                |remove: On<Remove<crate::spacemove::Weightless>>, mut commands: Commands| {
                    queue_airborne(&mut commands, remove.entity);
                },
            )
            .add_observer(
                |add: On<Add<crate::mobs::BasicMob>>, mut commands: Commands| {
                    queue_airborne(&mut commands, add.entity);
                },
            )
            .add_systems(ss13_world::MapInit, mapped_paper_frames)
            .add_systems(
                Update,
                airborne_movers
                    .after(crate::server::forward_moves)
                    .before(WorldSystems::Movement),
            );
    }
}

/// `paperframe/Initialize` of the mapped ones: the icons are known only once the maps are in.
fn mapped_paper_frames(world: &mut World) {
    let frames: Vec<Entity> = world
        .query_filtered::<(Entity, &DmObj), With<ss13_world::Mapped>>()
        .iter(world)
        .filter(|(_, o)| is_under(&o.path, PAPERFRAME))
        .map(|(e, _)| e)
        .collect();
    for e in frames {
        refresh(world, e);
    }
}

/// `railing/CanPass` and `on_exit` let airborne movers through: every railing (the types whose
/// border blocks every `dir` bit: [`DmBorder::any_bit`]) is [`FlyOver`].
fn railing_fly_over(add: On<Add<DmBorder>>, borders: Query<&DmBorder>, mut commands: Commands) {
    if borders.get(add.entity).is_ok_and(|b| b.any_bit) {
        commands.entity(add.entity).try_insert(FlyOver);
    }
}

/// tg `movement_type & MOVETYPES_NOT_TOUCHING_GROUND`: flying or floating without gravity.
pub fn airborne(world: &World, e: Entity) -> bool {
    world.get::<crate::spacemove::Weightless>(e).is_some() || crate::multiz::flies(world, e)
}

fn queue_airborne(commands: &mut Commands, e: Entity) {
    // Queued: on removal the component is still there while the observer runs.
    commands.queue(move |world: &mut World| sync_airborne(world, e));
}

/// [`Airborne`] of `e` as [`airborne`] says.
pub fn sync_airborne(world: &mut World, e: Entity) {
    let Ok(entity) = world.get_entity(e) else {
        return;
    };
    let has = entity.contains::<Airborne>();
    let wants = airborne(world, e);
    if wants && !has {
        world.entity_mut(e).insert(Airborne);
    } else if has && !wants {
        world.entity_mut(e).remove::<Airborne>();
    }
}

/// Each mover that asks to step this tick is checked first: O(requests).
fn airborne_movers(
    world: &mut World,
    mut cursor: Local<MessageCursor<MoveRequest>>,
    mut batch: Local<Vec<Entity>>,
) {
    batch.extend(
        cursor
            .read(world.resource::<Messages<MoveRequest>>())
            .map(|r| r.entity),
    );
    for e in batch.drain(..) {
        sync_airborne(world, e);
    }
}

fn path(world: &World, e: Entity) -> Option<&str> {
    world.get::<DmObj>(e).map(|o| o.path.as_str())
}

fn facing(world: &World, e: Entity) -> Dir {
    world.get::<Facing>(e).map_or(Dir::South, |f| f.0)
}

fn combat(world: &World, mob: Entity) -> bool {
    world.get::<CombatMode>(mob).is_some_and(|c| c.0)
}

/// A visible message in `COMBAT_MESSAGE_RANGE` and the actor's own line.
fn announce(world: &mut World, actor: Actor, at: TilePos, span: Span, others: String, own: String) {
    let clients =
        crate::obj_damage::clients_in_range(world, at, COMBAT_MESSAGE_RANGE, &[actor.mob]);
    world.write_message(SendChat {
        clients,
        message: ChatMessage {
            channel: ChatChannel::Info,
            segments: vec![ChatSegment::new(span, others)],
        },
    });
    tell(world, actor.client, span, own);
}

fn melee_cooldown(world: &mut World, mob: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    world.entity_mut(mob).insert(NextMove(now + CLICK_CD_MELEE));
}

/// BYOND `get_dir(from, to)` as direction bits (0 on the same tile).
fn dir_bits(from: TilePos, to: TilePos) -> u8 {
    let (dx, dy) = ((to.x - from.x).signum(), (to.y - from.y).signum());
    u8::from(dy > 0) | u8::from(dy < 0) << 1 | u8::from(dx > 0) << 2 | u8::from(dx < 0) << 3
}

/// `/obj/structure/window/proc/can_be_reached`: a directional window whose tile the user is
/// behind is reached only if no object on that tile refuses the user coming from its side
/// (`CanPass`: a dense full-tile object, or a dense border object facing that side).
pub fn can_be_reached(world: &World, user: Entity, window: Entity) -> bool {
    if world.get::<DmObj>(window).is_none_or(|o| o.fulltile) {
        return true;
    }
    let (Some(&from), Some(&at)) = (world.get::<TilePos>(user), world.get::<TilePos>(window))
    else {
        return true;
    };
    let checking = dir_bits(from, at);
    if checking & facing(world, window) as u8 == 0 {
        return true;
    }
    let side = Dir::from_bits(checking).map_or(0, |d| d.reverse() as u8);
    let index = world.resource::<SpatialIndex>();
    let full_tile = index
        .dense_on_tile(at)
        .iter()
        .any(|&e| world.get::<DmObj>(e).is_some());
    let border = index.border_on_tile(at).iter().any(|&(e, edges)| {
        // Windows and windoors refuse `border_dir == dir`, railings `border_dir & dir`.
        let any_bit = world.get::<DmBorder>(e).is_some_and(|b| b.any_bit);
        world.get::<DmObj>(e).is_some()
            && edges != 0
            && (edges == side || (any_bit && edges & side != 0))
    });
    !full_tile && !border
}

/// tg `attack_hand` of a window (knock, bash) or a grille (a hit). False for anything else.
pub fn attack_hand(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    let Some(target_path) = path(world, target).map(str::to_owned) else {
        return false;
    };
    let Some(&at) = world.get::<TilePos>(target) else {
        return false;
    };
    let actor = Actor {
        client,
        mob,
        item: None,
    };
    let (user, what) = (name_of(world, mob), name_of(world, target));
    if is_under(&target_path, GRILLE) {
        // `grille/attack_hand`.
        melee_cooldown(world, mob);
        crate::animation::do_attack_animation(world, mob, target);
        announce(
            world,
            actor,
            at,
            Span::Warning,
            format!("{user} бьёт {what}."),
            format!("Вы бьёте {what}."),
        );
        if !crate::construction::grille_shock(world, target, mob, 70.0) {
            let damage = world.resource_mut::<CombatRng>().range(5, 10) as f32;
            take_damage(world, target, damage, DamageType::Brute);
        }
        return true;
    }
    if !is_under(&target_path, WINDOW) {
        return false;
    }
    if !can_be_reached(world, mob, target) {
        return true;
    }
    melee_cooldown(world, mob);
    let paper = is_under(&target_path, PAPERFRAME);
    if combat(world, mob) {
        announce(
            world,
            actor,
            at,
            Span::Warning,
            format!("{user} колотит {what}!"),
            format!("Вы колотите {what}!"),
        );
        let sound = if paper {
            sounds::SLASHMISS
        } else {
            sounds::BASH
        };
        playsound(world, PlaySound::new(at, sound, 100.0, true));
        // `paperframe/attack_hand`: it tears.
        if paper {
            take_damage(world, target, 4.0, DamageType::Brute);
        }
    } else {
        announce(
            world,
            actor,
            at,
            Span::Notice,
            format!("{user} стучит по {what}."),
            format!("Вы стучите по {what}."),
        );
        let sound = if paper {
            sounds::PAGE_TURN
        } else {
            sounds::KNOCK
        };
        playsound(world, PlaySound::new(at, sound, 50.0, true));
    }
    true
}

/// Held items on windows, railings and platforms before `crate::construction`'s tool acts.
/// False when nothing here takes the click.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
    modifiers: ss13_shared::protocol::ClickModifiers,
) -> bool {
    let Some(target_path) = path(world, target).map(str::to_owned) else {
        return false;
    };
    let now = world.resource::<Time>().elapsed_secs_f64();
    // `crate::construction` stops clicks in the cooldown.
    if world.get::<NextMove>(mob).is_some_and(|n| now < n.0) {
        return false;
    }
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    let tool = tool_of(world, held).map(|(kind, _)| kind);
    if is_under(&target_path, WINDOW) {
        return window_interaction(world, actor, tool, target, &target_path);
    }
    if combat(world, mob) {
        return false;
    }
    let Some(kind) = tool else {
        return false;
    };
    if is_under(&target_path, PLATFORM) {
        // `platform/screwdriver_act_secondary`, `wrench_act_secondary`.
        let delay = match kind {
            ToolKind::Screwdriver => PLATFORM_SCREW_DS,
            ToolKind::Wrench => PLATFORM_WRENCH_DS,
            _ => return false,
        };
        if !modifiers.right {
            return false;
        }
        let what = name_of(world, target);
        if use_tool(
            world,
            actor,
            target,
            delay,
            0,
            Job::Window(WindowJob::PlatformApart),
        ) {
            tell(
                world,
                client,
                Span::Notice,
                format!("Вы начинаете разбирать {what}..."),
            );
        }
        return true;
    }
    if !is_under(&target_path, RAILING) {
        return false;
    }
    railing_tool(world, actor, kind, target, &target_path)
}

/// A window's own `item_interaction` and `tool_act`'s `can_be_reached`.
fn window_interaction(
    world: &mut World,
    actor: Actor,
    tool: Option<ToolKind>,
    window: Entity,
    window_path: &str,
) -> bool {
    let held = actor.item.expect("a held item");
    if is_under(window_path, PAPERFRAME) {
        // `paperframe/item_interaction`: fire first, then paper out of combat mode.
        let heat =
            f64::from(crate::medical::surgery::ToolInfo::read(world, Some(held)).temperature);
        if heat >= ss13_atmos::reactions::FIRE_MINIMUM_TEMPERATURE_TO_EXIST {
            crate::fire::fire_act(world, window, heat);
            return true;
        }
        let damaged = world
            .get::<Integrity>(window)
            .zip(world.get::<DmObj>(window))
            .is_some_and(|(i, o)| i.current < o.max_integrity);
        let paper = world
            .get::<ss13_mapload::DmItem>(held)
            .is_some_and(|i| is_under(&i.path, PAPER));
        if !combat(world, actor.mob) && paper && damaged {
            if do_after(
                world,
                actor,
                window,
                PATCH_DS,
                0,
                Job::Window(WindowJob::Patch),
            ) {
                let (user, what) = (name_of(world, actor.mob), name_of(world, window));
                let at = world.get::<TilePos>(window).copied().unwrap_or_default();
                announce(
                    world,
                    actor,
                    at,
                    Span::Notice,
                    format!("{user} начинает латать дыры в {what}."),
                    format!("Вы начинаете латать дыры в {what}."),
                );
            }
            return true;
        }
    }
    if tool.is_none() || combat(world, actor.mob) {
        return false;
    }
    // `window/tool_act`: an unreachable window is hit instead (`ITEM_INTERACT_SKIP_TO_ATTACK`).
    if !can_be_reached(world, actor.mob, window) {
        crate::obj_damage::attackby(world, actor, window);
        return true;
    }
    // `tool_blocker` of the hardened shuttle window: the primary acts of these tools do nothing.
    is_under(window_path, HARDENED_SHUTTLE_WINDOW)
        && matches!(
            tool,
            Some(ToolKind::Welder | ToolKind::Screwdriver | ToolKind::Wrench | ToolKind::Crowbar)
        )
}

/// `railing/wrench_act`, `wirecutter_act`, `welder_act`; BandaStation platforms'
/// `screwdriver_act` (their `wirecutter_act` does nothing).
fn railing_tool(
    world: &mut World,
    actor: Actor,
    kind: ToolKind,
    railing: Entity,
    railing_path: &str,
) -> bool {
    let client = actor.client;
    let what = name_of(world, railing);
    let indestructible = world
        .get::<DmObj>(railing)
        .is_some_and(|o| o.resistance_flags & INDESTRUCTIBLE != 0);
    let banda_platform = is_under(railing_path, BANDA_PLATFORM);
    match kind {
        ToolKind::Wrench => {
            let now = !anchored(world, railing);
            set_anchored(world, railing, now);
            let text = if now {
                format!("Вы прикрепляете {what} к полу.")
            } else {
                format!("Вы открепляете {what} от пола.")
            };
            tell(world, client, Span::Notice, text);
        }
        ToolKind::Wirecutters if !banda_platform => {
            if indestructible {
                tell(
                    world,
                    client,
                    Span::Warning,
                    format!("Вы пытаетесь разрезать {what}, но она слишком прочная!"),
                );
                return true;
            }
            tell(
                world,
                client,
                Span::Warning,
                format!("Вы разрезаете {what}."),
            );
            crate::obj_damage::deconstruct(world, railing, true);
        }
        ToolKind::Screwdriver if banda_platform => {
            if indestructible {
                tell(
                    world,
                    client,
                    Span::Warning,
                    format!("Вы пытаетесь разобрать {what}, но она слишком прочная!"),
                );
                return true;
            }
            tell(
                world,
                client,
                Span::Warning,
                format!("Вы разбираете {what}."),
            );
            crate::obj_damage::deconstruct(world, railing, true);
        }
        ToolKind::Welder => {
            let full = world
                .get::<Integrity>(railing)
                .zip(world.get::<DmObj>(railing))
                .is_none_or(|(i, o)| i.current >= o.max_integrity);
            if full {
                tell(
                    world,
                    client,
                    Span::Warning,
                    format!(
                        "{} и так в хорошем состоянии!",
                        ss13_shared::capitalize(&what)
                    ),
                );
                return true;
            }
            let item = actor.item.expect("a held tool");
            if !tool_usable(world, item, 1, 0.0) {
                let text = crate::tools::unusable_message(world, item, 1);
                tell(world, client, Span::Warning, text);
                return true;
            }
            if use_tool(
                world,
                actor,
                railing,
                RAILING_REPAIR_DS,
                0,
                Job::Window(WindowJob::RailingRepair),
            ) {
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!("Вы начинаете чинить {what}..."),
                );
            }
        }
        _ => return false,
    }
    true
}

/// End of a [`WindowJob`] `do_after` (`crate::tools` checked that nobody moved).
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: WindowJob) {
    let target = action.target;
    let Some(target_path) = path(world, target).map(str::to_owned) else {
        return;
    };
    let max = world.get::<DmObj>(target).map_or(0.0, |o| o.max_integrity);
    match job {
        WindowJob::RailingRepair => {
            if !is_under(&target_path, RAILING) {
                return;
            }
            if let Some(mut integrity) = world.get_mut::<Integrity>(target) {
                integrity.current = max;
            }
            let what = name_of(world, target);
            tell(
                world,
                action.client,
                Span::Notice,
                format!("Вы чините {what}."),
            );
        }
        WindowJob::PlatformApart => {
            if !is_under(&target_path, PLATFORM) {
                return;
            }
            let wrench = action
                .item
                .and_then(|i| tool_of(world, i))
                .is_some_and(|(k, _)| k == ToolKind::Wrench);
            if wrench {
                playsound(
                    world,
                    PlaySound::new(action.target_pos, sounds::DECONSTRUCT, 50.0, true),
                );
            }
            crate::obj_damage::deconstruct(world, target, true);
        }
        WindowJob::Patch => {
            let held = world.get::<Inventory>(mob).and_then(Inventory::active_item);
            let paper = held.filter(|&h| Some(h) == action.item);
            let Some(paper) = paper else {
                return;
            };
            let Some(current) = world.get::<Integrity>(target).map(|i| i.current) else {
                return;
            };
            if !is_under(&target_path, PAPERFRAME) || current >= max {
                return;
            }
            world.despawn(paper);
            if let Some(mut integrity) = world.get_mut::<Integrity>(target) {
                integrity.current = (current + PATCH_INTEGRITY).min(max);
            }
            refresh(world, target);
            let (user, what) = (name_of(world, mob), name_of(world, target));
            let actor = Actor {
                client: action.client,
                mob,
                item: None,
            };
            announce(
                world,
                actor,
                action.target_pos,
                Span::Notice,
                format!("{user} латает дыры в {what}."),
                format!("Вы латаете дыры в {what}."),
            );
        }
    }
}

/// `simple_rotation` of windows and railings: alt-click counterclockwise, alt+right click
/// clockwise. True when `target` rotates this way (whether or not it turned).
pub fn click_alt(world: &mut World, client: Entity, target: Entity, clockwise: bool) -> bool {
    let Some(target_path) = path(world, target).map(str::to_owned) else {
        return false;
    };
    let window = is_under(&target_path, WINDOW);
    if !window && !is_under(&target_path, RAILING) {
        return false;
    }
    if anchored(world, target) {
        let text = if window {
            "Сначала открутите!"
        } else {
            "Сначала открепите!"
        };
        tell(world, client, Span::Warning, text);
        return true;
    }
    let to = turned(facing(world, target), clockwise);
    let fulltile = world.get::<DmObj>(target).is_some_and(|o| o.fulltile);
    let Some(&pos) = world.get::<TilePos>(target) else {
        return true;
    };
    if !valid_build_direction(world, pos, to, fulltile, target) {
        tell(
            world,
            client,
            Span::Warning,
            "Нельзя повернуть в эту сторону!",
        );
        return true;
    }
    crate::door_structures::face(world, target, to);
    dir_layer(world, target);
    // `window/post_rotation`: `air_update_turf`.
    crate::construction::tile_changed(world, pos);
    true
}

/// BYOND `turn(dir, 90)` (counterclockwise) or `turn(dir, -90)`.
fn turned(dir: Dir, clockwise: bool) -> Dir {
    let (x, y) = dir.offset();
    let (nx, ny) = if clockwise { (y, -x) } else { (-y, x) };
    Dir::DMI_ORDER
        .into_iter()
        .find(|d| d.offset() == (nx, ny))
        .unwrap_or(dir)
}

/// tg `valid_build_direction` for `turning` itself: no other object on `pos` that blocks
/// construction faces `dir` (a full-tile one: none at all).
fn valid_build_direction(
    world: &World,
    pos: TilePos,
    dir: Dir,
    fulltile: bool,
    turning: Entity,
) -> bool {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .filter(|&&e| e != turning)
        .filter_map(|&e| Some((e, world.get::<DmObj>(e)?)))
        .filter(|(_, o)| o.obj_flags & BLOCKS_CONSTRUCTION_DIR != 0)
        .all(|(e, _)| !fulltile && facing(world, e) != dir)
}

fn dir_layer_on_add(add: On<Add<DmObj>>, objs: Query<&DmObj>, mut commands: Commands) {
    let e = add.entity;
    let Ok(obj) = objs.get(e) else {
        return;
    };
    if is_under(&obj.path, WOODEN_FENCE) || is_under(&obj.path, BANDA_PLATFORM) {
        commands.queue(move |world: &mut World| dir_layer(world, e));
    }
    // `paperframe/Initialize`: `update_appearance`, its paper.
    if is_under(&obj.path, PAPERFRAME) {
        commands.queue(move |world: &mut World| refresh(world, e));
    }
}

/// `wooden_fence/adjust_dir_layer` (facing north: `MOB_LAYER`) and the BandaStation platform's
/// (facing south: `ABOVE_MOB_LAYER`).
fn dir_layer(world: &mut World, e: Entity) {
    let (Some(p), Some(initial)) = (
        path(world, e).map(str::to_owned),
        world.get::<DmAtom>(e).map(|a| a.layer),
    ) else {
        return;
    };
    let dir = facing(world, e) as u8;
    let layer = if is_under(&p, WOODEN_FENCE) && dir & Dir::North as u8 != 0 {
        MOB_LAYER
    } else if is_under(&p, BANDA_PLATFORM) && dir & Dir::South as u8 != 0 {
        ABOVE_MOB_LAYER
    } else {
        initial
    };
    if let Some(mut appearance) = world.get_mut::<Appearance>(e)
        && appearance.layer != Layer(layer)
    {
        appearance.layer = Layer(layer);
    }
}

/// `atom_deconstruct` of railings and platforms: their stacks. True for those.
pub fn deconstruct(world: &mut World, obj: &DmObj, pos: TilePos) -> bool {
    let p = obj.path.as_str();
    let (stack, amount) = if is_under(p, PLATFORM) {
        match platform_sheets(p) {
            Some(sheets) => sheets,
            None => return true,
        }
    } else if is_under(p, BANDA_PLATFORM) {
        let sheet = if is_under(p, BANDA_PLATFORM_REINFORCED) {
            "/obj/item/stack/sheet/plasteel"
        } else {
            IRON
        };
        let corner = BANDA_PLATFORM_CORNERS.iter().any(|c| is_under(p, c));
        (sheet, if corner { 2 } else { 4 })
    } else if is_under(p, RAILING) {
        let stack = if is_under(p, WOODEN_FENCE) {
            WOOD
        } else {
            RODS
        };
        (stack, if is_under(p, RAILING_CORNER) { 1 } else { 2 })
    } else {
        return false;
    };
    spawn_stack(world, stack, pos, amount);
    true
}

/// `platform/atom_deconstruct`: `sheet_type` × 2, else the sheets of its `custom_materials`;
/// `None` when nothing is left (the pizza platform's material has no sheet).
// shortcut: a material platform leaves iron, the material it was declared with (no material
// datums), whatever it was crafted from; add with the material system.
fn platform_sheets(path: &str) -> Option<(&'static str, u32)> {
    const SHEETS: [(&str, &str); 12] = [
        (
            "/obj/structure/platform/titanium",
            "/obj/item/stack/sheet/mineral/titanium",
        ),
        (
            "/obj/structure/platform/plastitanium",
            "/obj/item/stack/sheet/mineral/plastitanium",
        ),
        (
            "/obj/structure/platform/silver",
            "/obj/item/stack/sheet/mineral/silver",
        ),
        (
            "/obj/structure/platform/gold",
            "/obj/item/stack/sheet/mineral/gold",
        ),
        (
            "/obj/structure/platform/bronze",
            "/obj/item/stack/sheet/bronze",
        ),
        (
            "/obj/structure/platform/uranium",
            "/obj/item/stack/sheet/mineral/uranium",
        ),
        ("/obj/structure/platform/wood", WOOD),
        (
            "/obj/structure/platform/bamboo",
            "/obj/item/stack/sheet/mineral/bamboo",
        ),
        (
            "/obj/structure/platform/sandstone",
            "/obj/item/stack/sheet/mineral/sandstone",
        ),
        // tg's `sheet_type = /datum/material/runedmetal` makes no item; its sheet is meant.
        (
            "/obj/structure/platform/cult",
            "/obj/item/stack/sheet/runed_metal",
        ),
        (
            "/obj/structure/platform/paper",
            "/obj/item/stack/sheet/paperframes",
        ),
        ("/obj/structure/platform/pizza", ""),
    ];
    let sheet = SHEETS
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(IRON, |&(_, sheet)| sheet);
    (!sheet.is_empty()).then_some((sheet, 2))
}

/// `window/spawn_debris` (`glass_material_datum`'s `shard_type` and `debris_type`, rods of a
/// reinforced one), `paperframe/spawn_debris`.
pub fn spawn_debris(world: &mut World, obj: &DmObj, pos: TilePos) {
    if is_under(&obj.path, PAPERFRAME) {
        spawn_stack(world, WOOD, pos, 1);
        let papers = world.resource_mut::<CombatRng>().range(1, 4);
        for _ in 0..papers {
            spawn_obj(world, NATURAL_PAPER, pos);
        }
        return;
    }
    let (shard, debris) = glass_material(&obj.path);
    let shards = if obj.fulltile { 2 } else { 1 };
    for _ in 0..shards {
        spawn_obj(world, shard, pos);
    }
    spawn_obj(world, debris, pos);
    if obj.reinf {
        spawn_stack(world, RODS, pos, shards);
    }
}

/// The shard and glass decal of a window's `glass_material_datum`.
fn glass_material(path: &str) -> (&'static str, &'static str) {
    const PLASTITANIUM: [&str; 3] = [
        "/obj/structure/window/reinforced/plasma/plastitanium",
        "/obj/structure/window/reinforced/shuttle/survival_pod",
        "/obj/structure/window/reinforced/survival_pod",
    ];
    const PLASMA: [&str; 2] = [
        "/obj/structure/window/plasma",
        "/obj/structure/window/reinforced/plasma",
    ];
    if PLASTITANIUM.iter().any(|r| is_under(path, r)) {
        (
            "/obj/item/shard/plastitanium",
            "/obj/effect/decal/cleanable/glass/plastitanium",
        )
    } else if PLASMA.iter().any(|r| is_under(path, r)) {
        (
            "/obj/item/shard/plasma",
            "/obj/effect/decal/cleanable/glass/plasma",
        )
    } else if is_under(path, "/obj/structure/window/reinforced/shuttle") {
        (
            "/obj/item/shard/titanium",
            "/obj/effect/decal/cleanable/glass/titanium",
        )
    } else {
        ("/obj/item/shard", "/obj/effect/decal/cleanable/glass")
    }
}

/// `window/update_overlays` (the cracks of a full-tile window), `paperframe/update_overlays`
/// (its paper, whole or torn, under the frame: `ABOVE_OBJ_LAYER - 0.1` below the window's
/// `ABOVE_OBJ_LAYER`) and `paperframe/update_appearance` (opaque only while whole), after the
/// window's integrity changed or it was made (no [`Integrity`] yet: whole).
pub fn refresh(world: &mut World, window: Entity) {
    let Some(obj) = world.get::<DmObj>(window).cloned() else {
        return;
    };
    let current = world
        .get::<Integrity>(window)
        .map_or(obj.max_integrity, |i| i.current);
    if !is_under(&obj.path, WINDOW) || !obj.fulltile || obj.max_integrity <= 0.0 {
        return;
    }
    let paper = is_under(&obj.path, PAPERFRAME);
    let whole = current >= obj.max_integrity;
    if paper {
        set_opaque(world, window, whole);
    }
    let Some(icons) = world.get_resource::<IconIndex>() else {
        return;
    };
    let paper_states =
        ["paper-whole", "paper-torn"].map(|s| icons.get(STRUCTURE_VARIATIONS_DMI, s));
    let stale: Vec<_> = [25, 50, 75]
        .map(|n| icons.get(STRUCTURES_DMI, &format!("damage{n}")))
        .into_iter()
        .chain(paper_states)
        .flatten()
        .collect();
    let crack = crack_state(current / obj.max_integrity)
        .and_then(|n| icons.get(STRUCTURES_DMI, &format!("damage{n}")));
    let paper_overlay = paper
        .then(|| paper_states[usize::from(!whole)])
        .flatten()
        .map(|id| Overlay {
            below: true,
            ..Overlay::new(id)
        });
    let Some(appearance) = world.get::<Appearance>(window) else {
        return;
    };
    let mut overlays: Vec<Overlay> = appearance
        .overlays
        .iter()
        .filter(|o| !stale.contains(&o.icon_state))
        .cloned()
        .collect();
    overlays.extend(crack.map(Overlay::new));
    overlays.extend(paper_overlay);
    if appearance.overlays != overlays
        && let Some(mut appearance) = world.get_mut::<Appearance>(window)
    {
        appearance.overlays = overlays;
    }
}

/// `ceil(ratio * 4) * 25`, drawn only up to 75.
fn crack_state(ratio: f32) -> Option<u32> {
    let n = (ratio * 4.0).ceil().max(0.0) as u32 * 25;
    (n <= 75).then_some(n)
}

fn set_opaque(world: &mut World, e: Entity, opaque: bool) {
    let has = world.get::<Opaque>(e).is_some();
    if opaque && !has {
        world.entity_mut(e).insert(Opaque);
    } else if !opaque && has {
        world.entity_mut(e).remove::<Opaque>();
    }
}

/// `window/on_painted` (windows have `ALLOW_DARK_PAINTS_1`): a dark colour makes a full-tile
/// window opaque, any other its own opacity again. False when `target` is no window.
pub fn on_painted(world: &mut World, target: Entity, dark: bool) -> bool {
    let Some(obj) = world.get::<DmObj>(target) else {
        return false;
    };
    if !is_under(&obj.path, WINDOW) {
        return false;
    }
    let fulltile = obj.fulltile;
    let initial = world.get::<DmAtom>(target).is_some_and(|a| a.opacity);
    set_opaque(world, target, (dark && fulltile) || initial);
    true
}

/// `window/wash`: any scrubbing gives a window its own opacity back. True when it changed.
pub fn wash(world: &mut World, target: Entity, clean_types: u32) -> bool {
    if clean_types & crate::janitor::CLEAN_SCRUB == 0
        || !world
            .get::<DmObj>(target)
            .is_some_and(|o| is_under(&o.path, WINDOW))
    {
        return false;
    }
    let initial = world.get::<DmAtom>(target).is_some_and(|a| a.opacity);
    if world.get::<Opaque>(target).is_some() == initial {
        return false;
    }
    set_opaque(world, target, initial);
    true
}

#[cfg(test)]
mod tests {
    use ss13_world::{Border, Density, WorldPlugin};

    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, WorldPlugin))
            .add_message::<SendChat>();
        app.world_mut()
            .resource_mut::<SpatialIndex>()
            .create_level(1, 5, 5)
            .unwrap();
        app
    }

    fn obj(path: &str) -> DmObj {
        DmObj {
            path: path.into(),
            ..default()
        }
    }

    fn pane(world: &mut World, at: TilePos, dir: Dir) -> Entity {
        world
            .spawn((
                DmObj {
                    obj_flags: BLOCKS_CONSTRUCTION_DIR,
                    ..obj(WINDOW)
                },
                Facing(dir),
                Border::facing(dir, false),
                Density,
                at,
            ))
            .id()
    }

    #[test]
    fn turning_and_get_dir() {
        assert_eq!(turned(Dir::North, false), Dir::West);
        assert_eq!(turned(Dir::North, true), Dir::East);
        assert_eq!(turned(Dir::SouthEast, false), Dir::NorthEast);
        let at = TilePos::new(2, 2, 1);
        assert_eq!(dir_bits(at, at), 0);
        assert_eq!(dir_bits(TilePos::new(2, 1, 1), at), Dir::North as u8);
        assert_eq!(dir_bits(TilePos::new(1, 1, 1), at), Dir::NorthEast as u8);
    }

    #[test]
    fn cracks_by_integrity() {
        assert_eq!(crack_state(1.0), None);
        assert_eq!(crack_state(0.8), None);
        assert_eq!(crack_state(0.75), Some(75));
        assert_eq!(crack_state(0.6), Some(75));
        assert_eq!(crack_state(0.3), Some(50));
        assert_eq!(crack_state(0.1), Some(25));
    }

    #[test]
    fn debris_and_sheets_by_type() {
        assert_eq!(
            glass_material("/obj/structure/window/reinforced/plasma/plastitanium").0,
            "/obj/item/shard/plastitanium"
        );
        assert_eq!(
            glass_material("/obj/structure/window/plasma/fulltile").0,
            "/obj/item/shard/plasma"
        );
        assert_eq!(
            glass_material("/obj/structure/window/reinforced/shuttle").0,
            "/obj/item/shard/titanium"
        );
        assert_eq!(
            glass_material("/obj/structure/window/reinforced/fulltile").0,
            "/obj/item/shard"
        );
        assert_eq!(platform_sheets(PLATFORM), Some((IRON, 2)));
        assert_eq!(
            platform_sheets("/obj/structure/platform/wood/stage"),
            Some((WOOD, 2))
        );
        assert_eq!(platform_sheets("/obj/structure/platform/pizza"), None);
    }

    /// A pane on the north edge of (2,2) is reached from (2,1) only if nothing else on its
    /// tile refuses entry from the south; from (2,3), the side it faces, always.
    #[test]
    fn a_window_behind_another_is_out_of_reach() {
        let mut app = app();
        let world = app.world_mut();
        let at = TilePos::new(2, 2, 1);
        let north = pane(world, at, Dir::North);
        let behind = world.spawn(TilePos::new(2, 1, 1)).id();
        let front = world.spawn(TilePos::new(2, 3, 1)).id();
        app.update();
        let world = app.world_mut();
        assert!(can_be_reached(world, behind, north));
        let south = pane(world, at, Dir::South);
        app.update();
        let world = app.world_mut();
        assert_eq!(
            world.get::<Border>(south).map(|b| b.edges),
            Some(Dir::South as u8)
        );
        assert!(!can_be_reached(world, behind, north));
        assert!(can_be_reached(world, front, north));
    }

    /// `ROTATION_NEEDS_ROOM`: a loose pane does not turn onto an edge another pane holds.
    #[test]
    fn rotation_needs_room_and_a_loose_window() {
        let mut app = app();
        let world = app.world_mut();
        let at = TilePos::new(2, 2, 1);
        let loose = pane(world, at, Dir::North);
        pane(world, at, Dir::West);
        let client = world.spawn_empty().id();
        app.update();
        let world = app.world_mut();
        // Counterclockwise from north is west: taken.
        assert!(click_alt(world, client, loose, false));
        assert_eq!(facing(world, loose), Dir::North);
        assert!(click_alt(world, client, loose, true));
        assert_eq!(facing(world, loose), Dir::East);
        assert_eq!(
            world.get::<Border>(loose).map(|b| b.edges),
            Some(Dir::East as u8)
        );
        set_anchored(world, loose, true);
        assert!(click_alt(world, client, loose, true));
        assert_eq!(facing(world, loose), Dir::East);
    }
}
