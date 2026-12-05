//! Smaller mining devices (server), after tg `code/modules/mining/equipment/`: the lazarus
//! injector (`lazarus_injector.dm`), the vent pointer (`vent_pointer.dm`) and the Kheiral cuffs
//! (`kheiral_cuffs.dm`).
//!
//! - A loaded injector used on a dead basic mob of organic sentience (`SENTIENCE_ORGANIC`: not
//!   megafauna, bots or humanoids) revives it fully (`revive(HEAL_ALL)`), adds the neutral
//!   faction and befriends the user (`lazarus_revive`), then is spent (`lazarus_empty`). A
//!   living or wrong creature is refused with a balloon.
//! - An EMP makes it malfunction: the revived mob is not befriended; one with a mind is
//!   enslaved to the reviver (`enslave_mind_to_creator`, `crate::antag::minions`) and told the
//!   reviver is its master.
//! - The vent pointer used in hand switches on and off like any pinpointer; while on (every
//!   0.2 s, `SSfastprocess`) it locks onto the nearest ore vent on its level that is neither
//!   discovered nor tapped (keeping its last one when there is none) and points at it: "direct"
//!   within 8 tiles, close up to 12, medium from 14 to 20, far beyond.
//! - Kheiral cuffs on the wrist (the gloves slot, or pinned to the worn jumpsuit) click shut
//!   (`handcuffs.ogg`) and, off the station's levels, become a GPS signal
//!   "*<ID name>'s Kheiral Link" ("gps activated"); back on the station or off the wrist the
//!   signal goes ("gps de-activated"). Examined, they tell the signal is on.
// shortcut: no wormhole jaunter or grappling gun yet; the cuffs have no emissive glow and their
// multi-level suit sensors (`TRAIT_MULTIZ_SUIT_SENSORS`) belong to the crew monitor
// (`crate::clothing::sensors`); the wrist and level are checked twice a second instead of on
// `equipped`/`dropped`/`COMSIG_MOVABLE_Z_CHANGED`.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::mobs::SENTIENCE_ORGANIC;
use ss13_shared::chat::Span;

use crate::examine::Line;
use crate::health::Stat;
use crate::mobs::BasicMob;
use crate::obj_damage::is_under;
use crate::sound::{PlaySound, playsound};

const LAZARUS: &str = "/obj/item/lazarus_injector";
const REFILL_SOUND: &str = "sound/effects/refill.ogg";
const GOOD_POLICY: &str =
    "Вы вернулись к жизни благодаря инъектору лазаруса! Вы теперь дружественны ко всем.";
const BAD_POLICY: &str = "Вы вернулись к жизни благодаря неисправному инъектору лазаруса! Вы \
                          теперь слуга того, кто вас вернул к жизни.";

/// A lazarus injector's `loaded` and `malfunctioning`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LazarusInjector {
    pub loaded: bool,
    pub malfunctioning: bool,
}

const VENT_POINTER: &str = "/obj/item/pinpointer/vent";
/// `SSfastprocess`.
const POINTER_SECS: f64 = 0.2;
/// The vent pointer's `minimum_range`, `close_range`, `medium_range`.
const VENT_MINIMUM_RANGE: f64 = 8.0;
const VENT_CLOSE_RANGE: i32 = 12;
const VENT_MEDIUM_RANGE: i32 = 20;

const KHEIRAL_CUFFS: &str = "/obj/item/clothing/accessory/kheiral_cuffs";
const CUFFS_SOUND: &str = "sound/items/weapons/handcuffs.ogg";
const CUFFS_SECS: f64 = 0.5;

/// Kheiral cuffs: `on_wrist` and `gps_enabled`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KheiralCuffs {
    pub on_wrist: bool,
    pub gps_enabled: bool,
}

/// A vent pointer's `active` and `target`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VentPointer {
    pub active: bool,
    pub target: Option<Entity>,
}

pub(super) struct DevicesPlugin;

impl Plugin for DevicesPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(on_item_added).add_systems(
            Update,
            (
                injector_emps.in_set(crate::emp::EmpSystems::Effects),
                tick_vent_pointers.run_if(any_with_component::<VentPointer>),
                tick_kheiral_cuffs.run_if(any_with_component::<KheiralCuffs>),
            ),
        );
    }
}

fn on_item_added(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    if items
        .get(add.entity)
        .is_ok_and(|i| is_under(&i.path, LAZARUS))
    {
        commands.entity(add.entity).insert_if_new(LazarusInjector {
            loaded: true,
            malfunctioning: false,
        });
    }
    if items
        .get(add.entity)
        .is_ok_and(|i| is_under(&i.path, VENT_POINTER))
    {
        commands
            .entity(add.entity)
            .insert_if_new(VentPointer::default());
    }
    if items
        .get(add.entity)
        .is_ok_and(|i| is_under(&i.path, KHEIRAL_CUFFS))
    {
        commands
            .entity(add.entity)
            .insert_if_new(KheiralCuffs::default());
    }
}

/// `lazarus_injector/interact_with_atom`. True when handled.
pub fn item_interaction(world: &mut World, mob: Entity, held: Entity, target: Entity) -> bool {
    let Some(injector) = world.get::<LazarusInjector>(held).copied() else {
        return false;
    };
    if !injector.loaded {
        return false;
    }
    // `COMSIG_ATOM_ON_LAZARUS_INJECTOR`: a dead fish (`crate::fishing::fish::use_lazarus`).
    if let Some(revived) = crate::fishing::fish::use_lazarus(world, mob, target) {
        if revived {
            expend(world, mob, held, target);
        }
        return true;
    }
    let Some(sentience) = world.get::<BasicMob>(target).map(|b| b.def.sentience_type) else {
        return false;
    };
    // `compare_sentience_type(revive_type)`.
    if sentience != SENTIENCE_ORGANIC {
        crate::balloon::balloon_alert(world, mob, target, "invalid creature!");
        return true;
    }
    if world.get::<Stat>(target).is_none_or(|s| *s != Stat::Dead) {
        crate::balloon::balloon_alert(world, mob, target, "it's not dead!");
        return true;
    }
    lazarus_revive(world, target, mob, injector.malfunctioning);
    expend(world, mob, held, target);
    true
}

/// `lazarus_injector/expend`.
fn expend(world: &mut World, mob: Entity, held: Entity, target: Entity) {
    let user = crate::medical::name_of(world, mob);
    let name = crate::medical::name_of(world, target);
    let item = crate::medical::name_of(world, held);
    crate::medical::visible(
        world,
        mob,
        &format!("{user} injects {name} with {item}, reviving it."),
        &format!("{user} injects {name} with {item}, reviving it."),
        Span::Notice,
    );
    if let Some(mut i) = world.get_mut::<LazarusInjector>(held) {
        i.loaded = false;
    }
    if let Some(pos) = crate::chem::map_pos(world, held) {
        playsound(world, PlaySound::new(pos, REFILL_SOUND, 50.0, true));
    }
    crate::obj_damage::set_icon_state(world, held, "lazarus_empty");
}

/// `/mob/living/lazarus_revive`.
pub fn lazarus_revive(world: &mut World, mob: Entity, reviver: Entity, malfunctioning: bool) {
    crate::spells::effects::full_heal(world, mob);
    match world.get_mut::<crate::mobs::Faction>(mob) {
        Some(mut f) => {
            if !f.0.iter().any(|x| x == crate::mobs::Faction::NEUTRAL) {
                f.0.push(crate::mobs::Faction::NEUTRAL.to_owned());
            }
        }
        None => {
            world.entity_mut(mob).insert(crate::mobs::Faction(vec![
                crate::mobs::Faction::NEUTRAL.to_owned(),
            ]));
        }
    }
    if !malfunctioning {
        crate::mobs::pets::befriend(world, mob, reviver);
    }
    if malfunctioning {
        if world.get::<crate::mind::MindData>(mob).is_some() {
            crate::antag::minions::enslave_to_creator(world, mob, reviver);
        }
        let master = crate::medical::name_of(world, reviver);
        crate::tools::tell_mob(
            world,
            mob,
            Span::UserDanger,
            format!(
                "{} - ваш хозяин. Помогайте хозяину во всем любой ценой.",
                ss13_shared::capitalize(&master)
            ),
        );
    }
    let policy = if malfunctioning {
        BAD_POLICY
    } else {
        GOOD_POLICY
    };
    crate::tools::tell_mob(world, mob, Span::BoldNotice, policy);
}

/// `/obj/item/pinpointer/attack_self` of a vent pointer: on or off. True when handled.
pub fn attack_self(world: &mut World, mob: Entity, item: Entity) -> bool {
    let Some(mut p) = world.get_mut::<VentPointer>(item) else {
        return false;
    };
    p.active = !p.active;
    let active = p.active;
    if !active {
        p.target = None;
    }
    crate::devices::toggle_sound(world, item);
    refresh_vent_pointer(world, item);
    crate::devices::toggle_message(world, mob, active);
    true
}

/// `vent/scan_for_target`: the nearest undiscovered, untapped vent on the pointer's level.
fn scan_for_vent(world: &mut World, item: Entity) {
    let Some(here) = crate::explosions::turf_of(world, item) else {
        return;
    };
    let nearest = world
        .query::<(Entity, &super::vents::OreVent, &ss13_shared::TilePos)>()
        .iter(world)
        .filter(|(_, v, p)| !v.discovered && !v.tapped && p.z == here.z)
        .filter_map(|(e, _, p)| Some((p.chebyshev(here)?, e)))
        .min()
        .map(|(_, e)| e);
    if let (Some(vent), Some(mut p)) = (nearest, world.get_mut::<VentPointer>(item)) {
        p.target = Some(vent);
    }
}

/// `update_overlays` with the vent pointer's ranges (`get_direction_icon`).
fn refresh_vent_pointer(world: &mut World, item: Entity) {
    let Some(p) = world.get::<VentPointer>(item).copied() else {
        return;
    };
    if !p.active {
        crate::antag::nukeop::server::set_pinpointer_overlay(world, item, None);
        return;
    }
    let here = crate::explosions::turf_of(world, item);
    let there = p
        .target
        .filter(|&t| world.get_entity(t).is_ok())
        .and_then(|t| crate::explosions::turf_of(world, t));
    let state = match (here, there) {
        (Some(here), Some(there)) if here.z == there.z => vent_state(here, there),
        _ => Some(("pinonnull".to_owned(), None)),
    };
    crate::antag::nukeop::server::set_pinpointer_overlay(world, item, state);
}

/// `get_direction_icon(here, there)` with the vent pointer's ranges; tg draws nothing at
/// exactly `close_range + 1`.
fn vent_state(
    here: ss13_shared::TilePos,
    there: ss13_shared::TilePos,
) -> Option<(String, Option<ss13_shared::Dir>)> {
    let (dx, dy) = (there.x - here.x, there.y - here.y);
    if f64::from(dx).hypot(f64::from(dy)) <= VENT_MINIMUM_RANGE {
        return Some(("pinondirect".to_owned(), None));
    }
    let dir = crate::antag::nukeop::server::pinpointer_state(here, Some(there), false).1;
    let d = dx.abs().max(dy.abs());
    let range = if d <= VENT_CLOSE_RANGE {
        "close"
    } else if d > VENT_CLOSE_RANGE + 1 && d <= VENT_MEDIUM_RANGE {
        "medium"
    } else if d > VENT_MEDIUM_RANGE {
        "far"
    } else {
        return None;
    };
    Some((format!("pinon{range}"), dir))
}

/// `process` of the active vent pointers. Cost: every 0.2 s, one pass over the vents (a few
/// dozen) per active pointer (a handful).
fn tick_vent_pointers(world: &mut World, mut next: Local<f64>) {
    let now = crate::tools::now(world);
    if now < *next {
        return;
    }
    *next = now + POINTER_SECS;
    let active: Vec<Entity> = world
        .query::<(Entity, &VentPointer)>()
        .iter(world)
        .filter(|(_, p)| p.active)
        .map(|(e, _)| e)
        .collect();
    for item in active {
        scan_for_vent(world, item);
        refresh_vent_pointer(world, item);
    }
}

/// Who wears `cuffs` on the wrist: in the gloves slot, or pinned to the worn jumpsuit.
fn wrist_of(world: &World, cuffs: Entity) -> Option<Entity> {
    use crate::inventory::{CarriedBy, Inventory};
    if let Some(&CarriedBy(mob)) = world.get::<CarriedBy>(cuffs) {
        return world
            .get::<Inventory>(mob)
            .is_some_and(|i| i.gloves == Some(cuffs))
            .then_some(mob);
    }
    let suit = world
        .get::<crate::clothing::accessories::AccessoryOf>(cuffs)?
        .0;
    let &CarriedBy(mob) = world.get::<CarriedBy>(suit)?;
    world
        .get::<Inventory>(mob)
        .is_some_and(|i| i.uniform == Some(suit))
        .then_some(mob)
}

/// `equipped`/`dropped` and `check_z` of the cuffs: the click, then
/// `connect_kheiral_network`/`remove_kheiral_network`.
/// Cost: twice a second, one pass over the cuffs (a handful).
fn tick_kheiral_cuffs(world: &mut World, mut next: Local<f64>) {
    let now = crate::tools::now(world);
    if now < *next {
        return;
    }
    *next = now + CUFFS_SECS;
    let all: Vec<(Entity, KheiralCuffs)> = world
        .query::<(Entity, &KheiralCuffs)>()
        .iter(world)
        .map(|(e, c)| (e, *c))
        .collect();
    let station = crate::events::controller::station_levels(world);
    for (cuffs, state) in all {
        let wearer = wrist_of(world, cuffs);
        let pos = crate::explosions::turf_of(world, cuffs);
        let far = pos.is_some_and(|p| !station.contains(&p.z));
        let mut new = state;
        new.on_wrist = wearer.is_some();
        if new.on_wrist != state.on_wrist
            && let Some(pos) = pos
        {
            playsound(world, PlaySound::new(pos, CUFFS_SOUND, 30.0, true));
        }
        let want_gps = new.on_wrist && far;
        if want_gps && !state.gps_enabled {
            let mob = wearer.expect("on the wrist");
            let name =
                crate::clothing::cover::id_name(world, mob).unwrap_or_else(|| "Unknown".to_owned());
            world
                .entity_mut(cuffs)
                .insert(crate::devices::gps::Gps::fixed(&format!(
                    "*{name}'s Kheiral Link"
                )));
            crate::balloon::balloon_alert(world, mob, cuffs, "gps activated");
            new.gps_enabled = true;
        } else if !want_gps && state.gps_enabled {
            world.entity_mut(cuffs).remove::<crate::devices::gps::Gps>();
            // The balloon goes to whoever still has them (`remove_kheiral_network(loc)`).
            let holder =
                wearer.or_else(|| world.get::<crate::inventory::CarriedBy>(cuffs).map(|c| c.0));
            if let Some(mob) = holder {
                crate::balloon::balloon_alert(world, mob, cuffs, "gps de-activated");
            }
            new.gps_enabled = false;
        }
        if new != state {
            world.entity_mut(cuffs).insert(new);
        }
    }
}

/// `lazarus_injector/emp_act`.
fn injector_emps(world: &mut World, mut cursor: Local<MessageCursor<crate::emp::EmpAct>>) {
    for ev in crate::emp::emp_acts(world, &mut cursor) {
        if !ev.hits_self() {
            continue;
        }
        if let Some(mut i) = world.get_mut::<LazarusInjector>(ev.target) {
            i.malfunctioning = true;
        }
    }
}

/// `lazarus_injector/examine`; the vent pointer's `pinpointer/examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<Line>) {
    if world
        .get::<KheiralCuffs>(target)
        .is_some_and(|c| c.gps_enabled)
    {
        lines.push((Span::Notice, "The cuff's GPS signal is on.".to_owned()));
    }
    if let Some(&VentPointer {
        target: Some(vent), ..
    }) = world.get::<VentPointer>(target)
    {
        let name = crate::examine::name_of(world, vent);
        lines.push((Span::Plain, format!("It is currently tracking {name}.")));
    }
    let Some(i) = world.get::<LazarusInjector>(target) else {
        return;
    };
    let name = crate::examine::name_of(world, target);
    if !i.loaded {
        lines.push((Span::Info, format!("{name} is empty.")));
    }
    if i.malfunctioning {
        lines.push((
            Span::Info,
            format!("The display on {name} seems to be flickering."),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_shared::{Dir, TilePos};

    #[test]
    fn vent_pointer_ranges() {
        let here = TilePos::new(10, 10, 1);
        let at = |dx, dy| vent_state(here, TilePos::new(10 + dx, 10 + dy, 1));
        assert_eq!(at(5, 5), Some(("pinondirect".to_owned(), None)));
        assert_eq!(at(12, 0), Some(("pinonclose".to_owned(), Some(Dir::East))));
        assert_eq!(at(0, 13), None);
        assert_eq!(
            at(0, -20),
            Some(("pinonmedium".to_owned(), Some(Dir::South)))
        );
        assert_eq!(at(21, 0).map(|s| s.0), Some("pinonfar".to_owned()));
    }
}
