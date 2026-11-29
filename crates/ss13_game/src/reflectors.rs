//! Reflectors (server), after tg `code/game/objects/structures/reflector.dm`, with tgui's
//! `Reflector` window (`crate::reflector_ui`). How a finished one turns a beam is
//! `crate::power::emitter::Reflector`.
//!
//! - The frame (`/obj/structure/reflector`, from 5 iron) takes 5 glass (a reflector), 10
//!   reinforced glass (a double sided one) or a diamond (a box); any other sheet on a finished
//!   one is refused.
//! - An empty hand opens the window of a finished, unlocked one: presets, a set angle and ±5/10/15
//!   steps, every angle simplified to 0..360; a screwdriver locks or unlocks the rotation.
//! - A lit welder repairs a damaged one (4 s), else welds it to the floor or cuts it free (2 s);
//!   a wrench (8 s) dismantles an unwelded one into its iron and its sheets.
//! - The `mapping` ones are fixed: no tools, no items, no turning, no explosions, no singularity.
// shortcut: the base sprite turns with the mirror (the appearance has one rotation, tg turns only
// the deflector overlay; needs an overlay rotation in `ss13_shared::Overlay`).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmItem, DmName, DmObj, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Dir, Overlay, TilePos};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems};

use crate::construction::Job;
use crate::medical::{name_of, visible};
use crate::obj_damage::{Integrity, anchored, is_under, set_anchored};
use crate::power::emitter::{Reflector, ReflectorKind, dir2angle};
use crate::reflector_ui::*;
use crate::sound::{PlaySound, playsound};
use crate::tools::{Actor, DoAfter, ToolKind, tell, tool_of, tool_usable, unusable_message};

pub const REFLECTOR: &str = "/obj/structure/reflector";
pub const SINGLE: &str = "/obj/structure/reflector/single";
pub const DOUBLE: &str = "/obj/structure/reflector/double";
pub const BOX: &str = "/obj/structure/reflector/box";
const SHEET: &str = "/obj/item/stack/sheet";
const IRON: &str = "/obj/item/stack/sheet/iron";
const GLASS: &str = "/obj/item/stack/sheet/glass";
const RGLASS: &str = "/obj/item/stack/sheet/rglass";
const DIAMOND: &str = "/obj/item/stack/sheet/mineral/diamond";
/// `framebuildstackamount`.
const FRAME_IRON: u32 = 5;
/// `wrench_act`: 8 s; `welder_act`: 4 s to repair, 2 s to weld or cut.
const DISMANTLE_DS: f32 = 80.0;
const REPAIR_DS: f32 = 40.0;
const WELD_DS: f32 = 20.0;
const WELDER_SOUND: &str = "sound/items/tools/welder.ogg";
const RATCHET: &str = "sound/items/tools/ratchet.ogg";
const SCREWDRIVER_SOUND: &str = "sound/items/tools/screwdriver.ogg";

/// tg `can_rotate` and `admin` of every reflector, finished or not.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReflectorFrame {
    pub can_rotate: bool,
    /// The `mapping` subtypes.
    pub admin: bool,
}

/// The timed steps of this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReflectorJob {
    Dismantle,
    Repair,
    Weld { anchor: bool },
}

/// A parsed `ui_act`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReflectorAct {
    Rotate(f64),
    Calculate(f64),
}

impl ServerUi for ReflectorUi {
    type Source = (&'static Reflector, Option<&'static DmName>);
    type UserParam = ();
    type Act = ReflectorAct;

    fn static_data(_: (&Reflector, Option<&DmName>)) {}

    fn data((reflector, name): (&Reflector, Option<&DmName>), _: Entity, _: &()) -> ReflectorData {
        ReflectorData {
            reflector_name: name
                .map(|n| crate::obj_damage::strip(&n.name).to_owned())
                .unwrap_or_default(),
            rotation_angle: reflector.angle,
        }
    }

    fn parse_act(action: &str, params: &UiParams) -> Result<ReflectorAct, UiReject> {
        match action {
            ROTATE => Ok(ReflectorAct::Rotate(params.number(ANGLE)?)),
            CALCULATE => Ok(ReflectorAct::Calculate(params.number(ANGLE)?)),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

pub struct ReflectorsPlugin;

impl Plugin for ReflectorsPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        app.register_ui::<ReflectorUi>()
            .add_observer(add_reflector)
            .add_systems(ss13_world::MapInit, refresh_mapped)
            .add_systems(Update, reflector_acts.in_set(UiSystems::Handle));
        app.add_click_handler(ClickPhase::EmptyHand, 3635, |w, c| {
            interact(w, c.client, c.mob, c.target)
        });
        app.add_click_handler(ClickPhase::HeldOnTarget, 3445, |w, c| {
            c.held.is_some_and(|h| {
                item_interaction(w, c.client, c.mob, h, c.target, c.modifiers.right)
            })
        });
    }
}

/// What `path` finishes as, `None` for the bare frame.
pub fn kind_of(path: &str) -> Option<ReflectorKind> {
    if is_under(path, SINGLE) {
        Some(ReflectorKind::Single)
    } else if is_under(path, DOUBLE) {
        Some(ReflectorKind::Double)
    } else if is_under(path, BOX) {
        Some(ReflectorKind::Box)
    } else {
        None
    }
}

/// Reflectors take damage (`obj_damage`).
pub fn breakable(path: &str) -> bool {
    is_under(path, REFLECTOR)
}

/// The `mapping` reflectors: `ex_act` and `singularity_act` do nothing.
pub fn is_admin(world: &World, e: Entity) -> bool {
    world.get::<ReflectorFrame>(e).is_some_and(|f| f.admin)
}

/// `buildstacktype`, `buildstackamount` of a finished one.
fn build_stack(kind: ReflectorKind) -> (&'static str, u32) {
    match kind {
        ReflectorKind::Single => (GLASS, 5),
        ReflectorKind::Double => (RGLASS, 10),
        ReflectorKind::Box => (DIAMOND, 1),
    }
}

/// `deflector_icon_state`.
fn deflector_state(kind: ReflectorKind) -> &'static str {
    match kind {
        ReflectorKind::Single => "reflector",
        ReflectorKind::Double => "reflector_double",
        ReflectorKind::Box => "reflector_box",
    }
}

/// `SIMPLIFY_DEGREES`.
pub fn simplify_degrees(angle: f64) -> f64 {
    angle - (angle / 360.0).floor() * 360.0
}

/// `reflector/Initialize`: the angle from `rotation_angle`, or from `dir` when it is -1.
fn add_reflector(add: On<Add<DmObj>>, objs: Query<&DmObj>, mut commands: Commands) {
    let Ok(obj) = objs.get(add.entity) else {
        return;
    };
    if !is_under(&obj.path, REFLECTOR) {
        return;
    }
    let entity = add.entity;
    let admin = obj.path.ends_with("/mapping");
    let kind = kind_of(&obj.path);
    let rotation = obj.rotation_angle;
    commands.queue(move |world: &mut World| {
        if world.get_entity(entity).is_err() {
            return;
        }
        let dir = world
            .get::<DmAtom>(entity)
            .and_then(|a| Dir::from_bits(a.dir))
            .unwrap_or(Dir::South);
        let angle = if rotation == -1 {
            dir2angle(dir)
        } else {
            f64::from(rotation)
        };
        let mut e = world.entity_mut(entity);
        e.insert(ReflectorFrame {
            can_rotate: !admin,
            admin,
        });
        if let Some(kind) = kind {
            e.insert(Reflector { kind, angle });
        }
        refresh_look(world, entity);
    });
}

/// Map objects are spawned before the icon index may be there: their looks once it is.
fn refresh_mapped(world: &mut World) {
    let found: Vec<Entity> = world
        .query_filtered::<Entity, With<ReflectorFrame>>()
        .iter(world)
        .collect();
    for e in found {
        refresh_look(world, e);
    }
}

/// `icon_state = "reflector_base"` and the deflector overlay turned by the angle.
fn refresh_look(world: &mut World, e: Entity) {
    let Some(icon) = world.get::<DmAtom>(e).map(|a| a.icon.clone()) else {
        return;
    };
    let deflector = world.get::<Reflector>(e).map(|r| (r.kind, r.angle));
    let Some(index) = world.get_resource::<IconIndex>() else {
        return;
    };
    let Some(base) = index.get(&icon, "reflector_base") else {
        return;
    };
    let overlays: Vec<Overlay> = deflector
        .and_then(|(kind, _)| index.get(&icon, deflector_state(kind)))
        .map(Overlay::new)
        .into_iter()
        .collect();
    let rotation = deflector.map_or(0, |(_, angle)| simplify_degrees(angle.round()) as u16);
    if let Some(mut appearance) = world.get_mut::<Appearance>(e)
        && (appearance.icon_state != base
            || appearance.overlays != overlays
            || appearance.rotation != rotation)
    {
        appearance.icon_state = base;
        appearance.overlays = overlays;
        appearance.rotation = rotation;
    }
}

/// `set_angle`: only while the rotation is unlocked.
fn set_angle(world: &mut World, e: Entity, angle: f64) {
    if !world.get::<ReflectorFrame>(e).is_some_and(|f| f.can_rotate) {
        return;
    }
    if let Some(mut r) = world.get_mut::<Reflector>(e) {
        r.angle = angle;
    }
    refresh_look(world, e);
}

/// `attack_hand` -> `ui_interact`.
fn interact(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    let Some(frame) = world.get::<ReflectorFrame>(target).copied() else {
        return false;
    };
    if world.get::<Reflector>(target).is_none() {
        crate::balloon::balloon_alert(world, mob, target, "нечего поворачивать!");
        return true;
    }
    if !frame.can_rotate {
        crate::balloon::balloon_alert(world, mob, target, "нельзя повернуть!");
        return true;
    }
    let title = name_of(world, target);
    world.write_message(OpenUi::new::<ReflectorUi>(client, mob, target, title));
    true
}

fn sound(world: &mut World, at: Entity, file: &str, volume: f32) {
    if let Some(&pos) = world.get::<TilePos>(at) {
        playsound(world, PlaySound::new(pos, file, volume, true));
    }
}

/// `tool_act` (out of combat mode) and `item_interaction`.
fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
    right: bool,
) -> bool {
    let Some(frame) = world.get::<ReflectorFrame>(target).copied() else {
        return false;
    };
    let combat = world
        .get::<crate::combat::CombatMode>(mob)
        .is_some_and(|c| c.0);
    let tool = tool_of(world, held).map(|(kind, _)| kind);
    if !combat
        && world
            .get::<ss13_mapload::DmTool>(held)
            .is_some_and(|t| !t.behaviour.is_empty())
    {
        if frame.admin {
            return true;
        }
        if !right && let Some(tool) = tool {
            let actor = Actor {
                client,
                mob,
                item: Some(held),
            };
            if tool_act(world, actor, target, frame, tool) {
                return true;
            }
        }
    }
    if right {
        return false;
    }
    if frame.admin {
        return true;
    }
    let path = world
        .get::<DmItem>(held)
        .map(|i| i.path.clone())
        .unwrap_or_default();
    if !is_under(&path, SHEET) {
        return false;
    }
    if world.get::<Reflector>(target).is_some() {
        return true;
    }
    let (needed, result, missing) = if is_under(&path, GLASS) {
        (
            5,
            SINGLE,
            "Нужно пять листов стекла, чтобы сделать отражатель!",
        )
    } else if is_under(&path, RGLASS) {
        (
            10,
            DOUBLE,
            "Нужно десять листов армированного стекла, чтобы сделать двойной отражатель!",
        )
    } else if is_under(&path, DIAMOND) {
        (1, BOX, "")
    } else {
        return false;
    };
    if !crate::tools::use_stack(world, held, needed) {
        if !missing.is_empty() {
            tell(world, client, Span::Warning, missing);
        }
        return true;
    }
    if let Some(&pos) = world.get::<TilePos>(target) {
        world.despawn(target);
        crate::construction::spawn_obj(world, result, pos);
    }
    true
}

/// `screwdriver_act`, `wrench_act`, `welder_act`. True when handled.
fn tool_act(
    world: &mut World,
    actor: Actor,
    target: Entity,
    frame: ReflectorFrame,
    tool: ToolKind,
) -> bool {
    let Some(held) = actor.item else {
        return false;
    };
    let name = name_of(world, target);
    let user = name_of(world, actor.mob);
    let start = |world: &mut World, ds: f32, job: ReflectorJob| {
        crate::tools::use_tool(world, actor, target, ds, 0, Job::Reflector(job));
    };
    match tool {
        ToolKind::Screwdriver => {
            let can_rotate = !frame.can_rotate;
            world.entity_mut(target).insert(ReflectorFrame {
                can_rotate,
                ..frame
            });
            let verb = if can_rotate {
                "разблокируете"
            } else {
                "блокируете"
            };
            tell(
                world,
                actor.client,
                Span::Notice,
                format!("Вы {verb} поворот {name}."),
            );
            sound(world, target, SCREWDRIVER_SOUND, 50.0);
            true
        }
        ToolKind::Wrench => {
            if anchored(world, target) {
                tell(
                    world,
                    actor.client,
                    Span::Warning,
                    format!("Сначала срежьте {name} с пола!"),
                );
                return true;
            }
            visible(
                world,
                actor.mob,
                &format!("Вы начинаете разбирать {name}..."),
                &format!("{user} начинает разбирать {name}."),
                Span::Notice,
            );
            sound(world, target, RATCHET, 50.0);
            start(world, DISMANTLE_DS, ReflectorJob::Dismantle);
            true
        }
        ToolKind::Welder => {
            // `tool_start_check(user, amount = 1)`.
            if !tool_usable(world, held, 1, 0.0) {
                let text = unusable_message(world, held, 1);
                tell(world, actor.client, Span::Warning, text);
                return true;
            }
            let (own, others, ds, job) = if damaged(world, target) {
                (
                    format!("Вы начинаете чинить {name}..."),
                    format!("{user} начинает чинить {name}."),
                    REPAIR_DS,
                    ReflectorJob::Repair,
                )
            } else if !anchored(world, target) {
                (
                    format!("Вы начинаете приваривать {name} к полу..."),
                    format!("{user} начинает приваривать {name} к полу."),
                    WELD_DS,
                    ReflectorJob::Weld { anchor: true },
                )
            } else {
                (
                    format!("Вы начинаете срезать {name} с пола..."),
                    format!("{user} начинает срезать {name} с пола."),
                    WELD_DS,
                    ReflectorJob::Weld { anchor: false },
                )
            };
            visible(world, actor.mob, &own, &others, Span::Notice);
            sound(world, target, WELDER_SOUND, 50.0);
            start(world, ds, job);
            true
        }
        _ => false,
    }
}

/// `atom_integrity < max_integrity`.
fn damaged(world: &World, e: Entity) -> bool {
    let max = world.get::<DmObj>(e).map_or(0.0, |o| o.max_integrity);
    world.get::<Integrity>(e).is_some_and(|i| i.current < max)
}

/// [`ReflectorJob`] at the end of its `do_after`.
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: ReflectorJob) {
    let target = action.target;
    let Some(&pos) = world.get::<TilePos>(target) else {
        return;
    };
    if world.get::<ReflectorFrame>(target).is_none() {
        return;
    }
    let name = name_of(world, target);
    let user = name_of(world, mob);
    match job {
        ReflectorJob::Dismantle => {
            if anchored(world, target) {
                return;
            }
            let kind = world.get::<Reflector>(target).map(|r| r.kind);
            world.despawn(target);
            crate::construction::spawn_stack(world, IRON, pos, FRAME_IRON);
            if let Some((stack, amount)) = kind.map(build_stack) {
                crate::construction::spawn_stack(world, stack, pos, amount);
            }
            tell(
                world,
                action.client,
                Span::Notice,
                format!("Вы разбираете {name}."),
            );
        }
        ReflectorJob::Repair => {
            let max = world.get::<DmObj>(target).map_or(0.0, |o| o.max_integrity);
            if let Some(mut integrity) = world.get_mut::<Integrity>(target) {
                integrity.current = max;
            }
            visible(
                world,
                mob,
                &format!("Вы заканчиваете чинить {name}."),
                &format!("{user} чинит {name}."),
                Span::Notice,
            );
        }
        ReflectorJob::Weld { anchor } => {
            if anchored(world, target) == anchor {
                return;
            }
            set_anchored(world, target, anchor);
            let text = if anchor {
                format!("Вы привариваете {name} к полу.")
            } else {
                format!("Вы срезаете {name} с пола.")
            };
            tell(world, action.client, Span::Notice, text);
        }
    }
}

/// `ui_act`, rechecked at the moment of effect (`physical_state`: next to it).
fn reflector_acts(world: &mut World, mut acts: Local<MessageCursor<UiActed<ReflectorUi>>>) {
    let pending: Vec<(Entity, Entity, ReflectorAct)> = acts
        .read(world.resource::<Messages<UiActed<ReflectorUi>>>())
        .map(|a| (a.actor, a.source, a.act))
        .collect();
    for (user, reflector, act) in pending {
        let near = world
            .get::<TilePos>(user)
            .zip(world.get::<TilePos>(reflector))
            .and_then(|(a, b)| a.chebyshev(*b))
            .is_some_and(|d| d <= 1);
        let Some(current) = world.get::<Reflector>(reflector).map(|r| r.angle) else {
            continue;
        };
        if !near
            || !world
                .get::<ReflectorFrame>(reflector)
                .is_some_and(|f| f.can_rotate && !f.admin)
        {
            continue;
        }
        let angle = match act {
            ReflectorAct::Rotate(angle) => angle,
            ReflectorAct::Calculate(step) => current + step,
        };
        set_angle(world, reflector, simplify_degrees(angle));
    }
}

/// `examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let (Some(frame), Some(r)) = (
        world.get::<ReflectorFrame>(target),
        world.get::<Reflector>(target),
    ) else {
        return;
    };
    let lock = if frame.can_rotate {
        "разблокирован"
    } else {
        "заблокирован"
    };
    lines.push((
        Span::Info,
        format!("Он повёрнут на {} градусов, поворот {lock}.", r.angle),
    ));
    if frame.admin {
        return;
    }
    if frame.can_rotate {
        lines.push((
            Span::Notice,
            "Используйте <b>руку</b>, чтобы изменить направление.".to_owned(),
        ));
        lines.push((
            Span::Notice,
            "Используйте <b>отвёртку</b>, чтобы заблокировать поворот.".to_owned(),
        ));
    } else {
        lines.push((
            Span::Notice,
            "Используйте <b>отвёртку</b>, чтобы разблокировать поворот.".to_owned(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrees_simplify_into_one_turn() {
        assert_eq!(simplify_degrees(370.0), 10.0);
        assert_eq!(simplify_degrees(-5.0), 355.0);
        assert_eq!(simplify_degrees(360.0), 0.0);
        assert_eq!(simplify_degrees(45.5), 45.5);
    }

    #[test]
    fn kinds_and_their_sheets() {
        assert_eq!(kind_of(REFLECTOR), None);
        assert_eq!(
            kind_of("/obj/structure/reflector/single/mapping"),
            Some(ReflectorKind::Single)
        );
        assert_eq!(build_stack(ReflectorKind::Double), (RGLASS, 10));
        assert_eq!(build_stack(ReflectorKind::Box), (DIAMOND, 1));
    }
}
