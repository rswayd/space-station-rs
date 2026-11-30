//! The forcefield projector (server), after tg `/obj/item/forcefield_projector` and
//! `/obj/structure/projected_forcefield` (`code/game/objects/items/devices/forcefieldprojector.dm`).
//!
//! Clicked on a tile within 7 (adjacent or far), the projector materialises a dense forcefield
//! there after 1 s, at most 3 at once, never on its own tile, a dense turf or a tile that
//! already has a forcefield; clicked on one of its own fields it removes it, used in hand it
//! removes them all. The projector's shield integrity (250) recharges 2/s with no fields up and
//! drains 0.5/s per field; damage to a field drains it instead of the field (fields are
//! indestructible). At zero integrity, or when a field is farther than 7 tiles from the
//! projector, the field flickers out.
// shortcut: no projector-wide busy flag (the user's own do_after is the lock); fields stop
// nothing by pass flags (tg `PASSGLASS` lets lasers through), when projectiles get pass flags.
// Cost: one pass over the projectors per tick (those charged and without fields skipped) (a handful per round), one tile
// lookup per click.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmItem, Turf};
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_world::SpatialIndex;

use crate::click::RangedClick;
use crate::construction::Job;
use crate::inventory::{CarriedBy, Inventory};
use crate::modpc::pda::turf_of;
use crate::sound::{PlaySound, playsound};
use crate::storage::StoredIn;
use crate::tools::{Actor, do_after, tell};

use super::DeviceJob;

const PROJECTOR: &str = "/obj/item/forcefield_projector";
pub const FIELD: &str = "/obj/structure/projected_forcefield";
const MAX_INTEGRITY: f32 = 250.0;
const MAX_FIELDS: usize = 3;
const DISTANCE_LIMIT: u32 = 7;
/// `creation_time = 1 SECONDS`, in deciseconds.
const CREATION_DS: f32 = 10.0;
const CLICK: &str = "sound/machines/click.ogg";
const FIRE: &str = "sound/items/weapons/resonator_fire.ogg";
const BLAST: &str = "sound/items/weapons/resonator_blast.ogg";
const HIT: &str = "sound/items/weapons/egloves.ogg";

/// `/obj/item/forcefield_projector`: `shield_integrity`, `current_fields`.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct ForcefieldProjector {
    pub integrity: f32,
    pub fields: Vec<Entity>,
}

impl Default for ForcefieldProjector {
    fn default() -> Self {
        Self {
            integrity: MAX_INTEGRITY,
            fields: Vec::new(),
        }
    }
}

/// A projected forcefield and its `generator`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Forcefield {
    pub generator: Entity,
}

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    // Used in hand: every field goes.
    app.add_click_handler(ClickPhase::AttackSelf, 1785, |w, c| {
        attack_self(w, c.client, c.target)
    });
    // `interact_with_atom` -> `ranged_interact_with_atom`.
    app.add_click_handler(ClickPhase::HeldOnTarget, 4755, |w, c| {
        let Some(held) = c
            .held
            .filter(|&h| w.get::<ForcefieldProjector>(h).is_some())
        else {
            return false;
        };
        let actor = Actor {
            client: c.client,
            mob: c.mob,
            item: Some(held),
        };
        interact(w, actor, held, c.target);
        true
    });
    app.add_observer(add_projector)
        .add_observer(projector_gone)
        .add_systems(Update, (ranged_projects, process));
}

fn add_projector(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    if items
        .get(add.entity)
        .is_ok_and(|i| is_under(&i.path, PROJECTOR))
    {
        commands
            .entity(add.entity)
            .try_insert_if_new(ForcefieldProjector::default());
    }
}

fn ranged_projects(world: &mut World, mut cursor: Local<MessageCursor<RangedClick>>) {
    let clicks: Vec<RangedClick> = cursor
        .read(world.resource::<Messages<RangedClick>>())
        .copied()
        .collect();
    for click in clicks {
        let Some(held) = world
            .get::<Inventory>(click.mob)
            .and_then(Inventory::active_item)
            .filter(|&h| world.get::<ForcefieldProjector>(h).is_some())
        else {
            continue;
        };
        if world.get_entity(click.target).is_err() {
            continue;
        }
        let actor = Actor {
            client: click.client,
            mob: click.mob,
            item: Some(held),
        };
        interact(world, actor, held, click.target);
    }
}

/// The projector's fields that still exist (its list pruned to them).
fn live_fields(world: &mut World, projector: Entity) -> Vec<Entity> {
    let Some(p) = world.get::<ForcefieldProjector>(projector) else {
        return Vec::new();
    };
    let live: Vec<Entity> = p
        .fields
        .iter()
        .copied()
        .filter(|&f| {
            world
                .get::<Forcefield>(f)
                .is_some_and(|f| f.generator == projector)
        })
        .collect();
    if let Some(mut p) = world.get_mut::<ForcefieldProjector>(projector)
        && p.fields != live
    {
        p.fields.clone_from(&live);
    }
    live
}

/// Why a field cannot go on `pos` now, as the player's warning (`None` for a silent refusal),
/// or `Ok` when it can.
fn refusal(world: &mut World, projector: Entity, pos: TilePos) -> Result<(), Option<&'static str>> {
    let index = world.resource::<SpatialIndex>();
    if index
        .on_tile(pos)
        .iter()
        .any(|&e| world.get::<Forcefield>(e).is_some())
    {
        return Err(Some("Здесь уже есть силовое поле!"));
    }
    if index
        .dense_on_tile(pos)
        .iter()
        .any(|&e| world.get::<Turf>(e).is_some())
    {
        return Err(None);
    }
    let Some(here) = turf_of(world, projector) else {
        return Err(None);
    };
    if here.chebyshev(pos).is_none_or(|d| d > DISTANCE_LIMIT) {
        return Err(None);
    }
    if here == pos {
        return Err(Some("Цель слишком близко, отмена!"));
    }
    if live_fields(world, projector).len() >= MAX_FIELDS {
        return Err(Some("Проектор не может поддерживать больше полей!"));
    }
    Ok(())
}

/// `ranged_interact_with_atom` of a held projector on `target`.
fn interact(world: &mut World, actor: Actor, projector: Entity, target: Entity) {
    // `check_allowed_items(not_inside = TRUE)`: only what lies on a tile.
    if world.get::<CarriedBy>(target).is_some() || world.get::<StoredIn>(target).is_some() {
        return;
    }
    if world
        .get::<Forcefield>(target)
        .is_some_and(|f| f.generator == projector)
    {
        let name = crate::medical::name_of(world, target);
        tell(
            world,
            actor.client,
            Span::Notice,
            format!("Вы отключаете {name}."),
        );
        remove_field(world, target);
        return;
    }
    let Some(&pos) = world.get::<TilePos>(target) else {
        return;
    };
    if let Err(warning) = refusal(world, projector, pos) {
        if let Some(text) = warning {
            tell(world, actor.client, Span::Warning, text);
        }
        return;
    }
    if let Some(at) = turf_of(world, projector) {
        playsound(world, PlaySound::new(at, CLICK, 20.0, true));
    }
    let job = Job::Device(DeviceJob::Forcefield { projector });
    if !do_after(world, actor, target, CREATION_DS, 0, job) {
        tell(
            world,
            actor.client,
            Span::Notice,
            "Проектор занят созданием силового поля.",
        );
    }
}

/// The do_after's end: the tile checked again, then the field.
pub(super) fn complete(world: &mut World, mob: Entity, target: Entity, projector: Entity) {
    let held = world
        .get::<Inventory>(mob)
        .and_then(Inventory::active_item)
        .is_some_and(|h| h == projector);
    let Some(&pos) = world.get::<TilePos>(target) else {
        return;
    };
    if !held || refusal(world, projector, pos).is_err() {
        return;
    }
    let Some(field) = crate::construction::spawn_obj(world, FIELD, pos) else {
        return;
    };
    world.entity_mut(field).insert(Forcefield {
        generator: projector,
    });
    if let Some(mut p) = world.get_mut::<ForcefieldProjector>(projector) {
        p.fields.push(field);
    }
    if let Some(at) = turf_of(world, projector) {
        playsound(world, PlaySound::new(at, FIRE, 50.0, true));
    }
    let user = crate::medical::name_of(world, mob);
    crate::medical::visible(
        world,
        mob,
        "Вы проецируете силовое поле.",
        &format!("{user} проецирует силовое поле!"),
        Span::Warning,
    );
    let now = world.resource::<Time>().elapsed_secs_f64();
    world
        .entity_mut(mob)
        .insert(crate::combat::NextMove(now + crate::combat::CLICK_CD_MELEE));
}

/// `attack_self`: all fields go. True when `item` is a projector.
fn attack_self(world: &mut World, client: Entity, item: Entity) -> bool {
    if world.get::<ForcefieldProjector>(item).is_none() {
        return false;
    }
    let fields = live_fields(world, item);
    if fields.is_empty() {
        return true;
    }
    let name = crate::medical::name_of(world, item);
    tell(
        world,
        client,
        Span::Notice,
        format!("Вы отключаете {name}, все активные силовые поля гаснут."),
    );
    for field in fields {
        remove_field(world, field);
    }
    live_fields(world, item);
    true
}

/// `projected_forcefield/Destroy`.
fn remove_field(world: &mut World, field: Entity) {
    let Some(&pos) = world.get::<TilePos>(field) else {
        return;
    };
    if world.get::<Forcefield>(field).is_none() {
        return;
    }
    let name = crate::medical::name_of(world, field);
    crate::medical::visible(
        world,
        field,
        "",
        &format!("{name} мерцает и исчезает!"),
        Span::Warning,
    );
    playsound(world, PlaySound::new(pos, BLAST, 25.0, true));
    world.despawn(field);
    crate::construction::tile_changed(world, pos);
}

/// `projected_forcefield/take_damage` (from `crate::obj_damage`): the hit sound, the damage to
/// the generator's integrity. True when `target` is a projected field.
pub fn absorb(world: &mut World, target: Entity, amount: f32) -> bool {
    let Some(&Forcefield { generator }) = world.get::<Forcefield>(target) else {
        return false;
    };
    if let Some(&pos) = world.get::<TilePos>(target) {
        playsound(world, PlaySound::new(pos, HIT, 80.0, true));
    }
    if let Some(mut p) = world.get_mut::<ForcefieldProjector>(generator) {
        p.integrity = (p.integrity - amount).max(0.0);
    }
    true
}

/// `integrity` after `seconds` with `fields` up.
fn next_integrity(integrity: f32, fields: usize, seconds: f32) -> f32 {
    if fields == 0 {
        (integrity + seconds * 2.0).min(MAX_INTEGRITY)
    } else {
        (integrity - fields as f32 * seconds * 0.5).max(0.0)
    }
}

/// `forcefield_projector/process`: integrity, and the fields it can no longer hold.
fn process(world: &mut World) {
    let seconds = world.resource::<Time>().delta_secs();
    let projectors: Vec<Entity> = world
        .query::<(Entity, &ForcefieldProjector)>()
        .iter(world)
        .filter(|(_, p)| p.integrity < MAX_INTEGRITY || !p.fields.is_empty())
        .map(|(e, _)| e)
        .collect();
    for e in projectors {
        let fields = live_fields(world, e);
        let Some(mut p) = world.get_mut::<ForcefieldProjector>(e) else {
            continue;
        };
        p.integrity = next_integrity(p.integrity, fields.len(), seconds);
        let empty = p.integrity <= 0.0;
        let here = turf_of(world, e);
        for field in fields {
            let far = match (here, world.get::<TilePos>(field)) {
                (Some(h), Some(&at)) => h.chebyshev(at).is_none_or(|d| d > DISTANCE_LIMIT),
                _ => true,
            };
            if empty || far {
                remove_field(world, field);
            }
        }
    }
}

/// A projector's fields go with it (tg leaves them up for good, unpowered).
fn projector_gone(
    remove: On<Remove<ForcefieldProjector>>,
    projectors: Query<&ForcefieldProjector>,
    mut commands: Commands,
) {
    let Ok(p) = projectors.get(remove.entity) else {
        return;
    };
    let fields = p.fields.clone();
    commands.queue(move |world: &mut World| {
        for field in fields {
            remove_field(world, field);
        }
    });
}

/// `forcefield_projector/examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let Some(p) = world.get::<ForcefieldProjector>(target) else {
        return;
    };
    let live = p
        .fields
        .iter()
        .filter(|&&f| world.get::<Forcefield>(f).is_some())
        .count();
    let percent = (p.integrity / MAX_INTEGRITY * 100.0).round();
    lines.push((
        Span::Notice,
        format!("Сейчас поддерживает {live}/{MAX_FIELDS} полей, заряд {percent}%."),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrity_recharges_idle_and_drains_per_field() {
        assert_eq!(next_integrity(100.0, 0, 2.0), 104.0);
        assert_eq!(next_integrity(249.0, 0, 2.0), MAX_INTEGRITY);
        assert_eq!(next_integrity(100.0, 3, 2.0), 97.0);
        assert_eq!(next_integrity(1.0, 3, 2.0), 0.0);
    }
}
