//! Extinguisher and fire axe cabinets (tg `extinguisher.dm`, `fireaxe.dm`).
//!
//! - Extinguisher cabinet: a map cabinet starts closed with a fire extinguisher. An empty hand
//!   takes the extinguisher (opening the cabinet), or opens/closes an empty one; a right click
//!   opens/closes it; an extinguisher clicked on an open, empty cabinet goes in, any other item
//!   (out of combat mode) opens/closes it.
//!   A wrench (6 s) takes an empty one off the wall as its frame. Broken (a quarter of its
//!   integrity) it opens for good and drops its extinguisher ("it's broken!" on closing);
//!   destroyed it leaves 2 iron.
//! - Fire axe cabinet: locked, with a fire axe. A multitool (the jaws of recovery cabinet: a
//!   drill) toggles the lock after 2 s; an unlocked cabinet opens and closes by hand (right
//!   click too); an open or broken one gives its axe to an empty hand and takes an unwielded
//!   axe back. Closed, its glass takes hits (the cracks follow its integrity, an open one takes
//!   none) and breaks at a third: two shards, the glass sound. Two glass sheets (2 s) mend a
//!   broken one, a lit welder (4 s, 2 fuel) a damaged one; destroyed it drops its item and
//!   leaves its frame.
// Telekinesis, cyborg and alien hands and the AI's lock toggle are the genetics' and silicons'
// (`attack_tk`, `iscyborg`, `attack_ai`).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmItem, DmWallMount};
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use super::{Look, WallJob, refresh_look};
use crate::balloon::balloon_alert;
use crate::construction::Job;
use crate::inventory::Inventory;
use crate::obj_damage::Integrity;
use crate::sound::{MEDIUM_RANGE_SOUND_EXTRARANGE, PlaySound, playsound};
use crate::storage::StoredIn;
use crate::tools::{Actor, ToolKind, tell, tool_of};
use ss13_mapload::DmObj;
use ss13_mapload::wallmount::{EXTINGUISHER_CABINET_ROOT, FIREAXE_CABINET_ROOT};

const EXTINGUISHER: &str = "/obj/item/extinguisher";
const GLASS: &str = "/obj/item/stack/sheet/glass";
const IRON: &str = "/obj/item/stack/sheet/iron";
const SHARD: &str = "/obj/item/shard";
const JAWS_CABINET: &str = "/obj/structure/fireaxecabinet/jawsofrecovery";
const MECHREMOVAL_CABINET: &str = "/obj/structure/fireaxecabinet/mechremoval";
const GLASS_BREAK: &str = "sound/effects/glass/glassbr3.ogg";
const DECONSTRUCT: &str = "sound/items/deconstruct.ogg";
const RATCHET: &str = "sound/items/tools/ratchet.ogg";
const WELDER: &str = "sound/items/tools/welder.ogg";
/// `extinguisher_cabinet/wrench_act`: 6 s; `fireaxecabinet` glass 2 s, welder 4 s.
const UNWRENCH_DS: f32 = 60.0;
const GLASS_REPAIR_DS: f32 = 20.0;
const WELD_REPAIR_DS: f32 = 40.0;
const CLICK: &str = "sound/machines/click.ogg";
const LOCK_TOGGLE: &str = "sound/machines/locktoggle.ogg";
/// `toggle_lock`: `do_after(user, 2 SECONDS)`, deciseconds.
const LOCK_TOGGLE_DS: f32 = 20.0;

/// `/obj/structure/extinguisher_cabinet`: `stored_extinguisher`, `opened`.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct ExtinguisherCabinet {
    pub stored: Option<Entity>,
    pub opened: bool,
}

/// `/obj/structure/fireaxecabinet`: `held_item`, `open`, `locked`, `item_path`.
#[derive(Component, Clone, Debug)]
pub struct FireaxeCabinet {
    pub held: Option<Entity>,
    pub open: bool,
    pub locked: bool,
    pub item_path: String,
}

/// `new path(src)`: an item spawned straight into `cabinet`.
fn spawn_into(world: &mut World, path: &str, cabinet: Entity) -> Option<Entity> {
    let &pos = world.get::<TilePos>(cabinet)?;
    let item = crate::construction::spawn_obj(world, path, pos)?;
    crate::storage::put_inside(world, item, cabinet);
    Some(item)
}

/// `extinguisher_cabinet/Initialize(mapload)`: closed, with an extinguisher.
pub(super) fn add_extinguisher_cabinet(world: &mut World, e: Entity) {
    let stored = spawn_into(world, EXTINGUISHER, e);
    world.entity_mut(e).insert(ExtinguisherCabinet {
        stored,
        opened: false,
    });
}

/// `fireaxecabinet/Initialize`: `held_item = new item_path(src)` when it populates.
pub(super) fn add_fireaxe_cabinet(world: &mut World, e: Entity, dm: &DmWallMount) {
    let held = if dm.populate_contents && !dm.item_path.is_empty() {
        spawn_into(world, &dm.item_path, e)
    } else {
        None
    };
    world.entity_mut(e).insert(FireaxeCabinet {
        held,
        open: false,
        locked: dm.locked,
        item_path: dm.item_path.clone(),
    });
}

/// The item still in `cabinet` (tg `Exited` clears the var when it leaves some other way).
fn inside(world: &World, cabinet: Entity, item: Option<Entity>) -> Option<Entity> {
    item.filter(|&i| world.get::<StoredIn>(i).is_some_and(|s| s.0 == cabinet))
}

fn item_path(world: &World, item: Entity) -> Option<&str> {
    world.get::<DmItem>(item).map(|i| i.path.as_str())
}

fn click_sound(world: &mut World, cabinet: Entity, vol: f32, quiet: bool) {
    if let Some(&pos) = world.get::<TilePos>(cabinet) {
        let sound = PlaySound::new(pos, CLICK, vol, true);
        // `playsound(loc, 'click.ogg', 15, TRUE, -3)`.
        let sound = if quiet {
            sound.extrarange(MEDIUM_RANGE_SOUND_EXTRARANGE)
        } else {
            sound
        };
        playsound(world, sound);
    }
}

fn give(world: &mut World, mob: Entity, item: Entity) {
    if let Some(inventory) = world.get::<Inventory>(mob).cloned() {
        crate::storage::put_in_hands(world, mob, &inventory, item);
    }
}

/// tg `attack_hand` / `attack_hand_secondary` of the cabinets. True when `target` is one.
pub(super) fn interact(
    world: &mut World,
    client: Entity,
    mob: Entity,
    target: Entity,
    right: bool,
) -> bool {
    if let Some(cabinet) = world.get::<ExtinguisherCabinet>(target).copied() {
        let stored = inside(world, target, cabinet.stored);
        match stored {
            Some(item) if !right => {
                give(world, mob, item);
                tell(world, client, Span::Notice, "extinguisher removed");
                let opened = !cabinet.opened;
                world.entity_mut(target).insert(ExtinguisherCabinet {
                    stored: None,
                    opened: true,
                });
                if opened {
                    click_sound(world, target, 15.0, true);
                }
                refresh_look(world, target);
            }
            _ => {
                world
                    .entity_mut(target)
                    .insert(ExtinguisherCabinet { stored, ..cabinet });
                toggle_extinguisher_cabinet(world, mob, target);
            }
        }
        return true;
    }
    if let Some(cabinet) = world.get::<FireaxeCabinet>(target).cloned() {
        let held = inside(world, target, cabinet.held);
        if !right
            && (cabinet.open || broken(world, target))
            && let Some(item) = held
        {
            give(world, mob, item);
            if let Some(mut c) = world.get_mut::<FireaxeCabinet>(target) {
                c.held = None;
            }
            refresh_look(world, target);
        } else {
            toggle_open(world, client, target);
        }
        return true;
    }
    false
}

/// tg `item_interaction` of the cabinets. True when the click was theirs.
pub(super) fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
    _modifiers: ss13_shared::protocol::ClickModifiers,
) -> bool {
    let combat = world
        .get::<crate::combat::CombatMode>(mob)
        .is_some_and(|c| c.0);
    let tool = tool_of(world, held).map(|(kind, _)| kind);
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    if let Some(cabinet) = world.get::<ExtinguisherCabinet>(target).copied() {
        // `ITEM_INTERACT_SKIP_TO_ATTACK`.
        if combat {
            return false;
        }
        let stored = inside(world, target, cabinet.stored);
        // `wrench_act`.
        if tool == Some(ToolKind::Wrench) {
            if stored.is_some() {
                balloon_alert(world, mob, target, "должен быть пуст!");
                return true;
            }
            balloon_alert(world, mob, target, "разборка шкафа...");
            sound(world, target, RATCHET, 50.0);
            crate::tools::use_tool(
                world,
                actor,
                target,
                UNWRENCH_DS,
                0,
                Job::WallMount(WallJob::DeconstructCabinet),
            );
            return true;
        }
        let is_extinguisher = item_path(world, held).is_some_and(|p| is_under(p, EXTINGUISHER));
        if is_extinguisher && stored.is_none() && cabinet.opened {
            crate::storage::put_inside(world, held, target);
            world.entity_mut(target).insert(ExtinguisherCabinet {
                stored: Some(held),
                opened: true,
            });
            tell(world, client, Span::Notice, "extinguisher stored");
            refresh_look(world, target);
        } else {
            world
                .entity_mut(target)
                .insert(ExtinguisherCabinet { stored, ..cabinet });
            toggle_extinguisher_cabinet(world, mob, target);
        }
        return true;
    }
    if let Some(cabinet) = world.get::<FireaxeCabinet>(target).cloned() {
        let broken = broken(world, target);
        // `welder_act` (tool acts come first, out of combat mode only).
        if !combat && tool == Some(ToolKind::Welder) && !broken {
            if !damaged(world, target) {
                balloon_alert(world, mob, target, "уже починено!");
                return true;
            }
            if !crate::tools::tool_usable(world, held, 2, 0.0) {
                let text = crate::tools::unusable_message(world, held, 2);
                tell(world, client, Span::Warning, text);
                return true;
            }
            balloon_alert(world, mob, target, "ремонт...");
            sound(world, target, WELDER, 50.0);
            crate::tools::use_tool(
                world,
                actor,
                target,
                WELD_REPAIR_DS,
                2,
                Job::WallMount(WallJob::WeldCabinet { welder: held }),
            );
            return true;
        }
        let unlocking = if is_under(&cabinet_path(world, target), JAWS_CABINET) {
            "drill"
        } else {
            "multitool"
        };
        let behaviour = world
            .get::<ss13_mapload::DmTool>(held)
            .map(|t| t.behaviour.clone())
            .unwrap_or_default();
        if behaviour == unlocking {
            start_toggle_lock(world, client, mob, held, target);
            return true;
        }
        let held_path = item_path(world, held).unwrap_or_default().to_owned();
        if is_under(&held_path, GLASS) && broken {
            if crate::tools::stack_amount(world, held) < 2 {
                balloon_alert(world, mob, target, "нужно больше стекла!");
                return true;
            }
            balloon_alert(world, mob, target, "ремонт");
            crate::tools::do_after(
                world,
                actor,
                target,
                GLASS_REPAIR_DS,
                2,
                Job::WallMount(WallJob::GlassCabinet { glass: held }),
            );
            return true;
        }
        if !cabinet.open && !broken {
            return false;
        }
        let fits = !cabinet.item_path.is_empty() && is_under(&held_path, &cabinet.item_path);
        if !fits || inside(world, target, cabinet.held).is_some() {
            if !broken {
                toggle_open(world, client, target);
            }
            return true;
        }
        if crate::weapons::two_handed::is_wielded(world, held) {
            balloon_alert(world, mob, target, "сначала возьмите в одну руку!");
            return true;
        }
        crate::storage::put_inside(world, held, target);
        if let Some(mut c) = world.get_mut::<FireaxeCabinet>(target) {
            c.held = Some(held);
        }
        refresh_look(world, target);
        return true;
    }
    false
}

fn sound(world: &mut World, cabinet: Entity, file: &str, volume: f32) {
    if let Some(&pos) = world.get::<TilePos>(cabinet) {
        playsound(world, PlaySound::new(pos, file, volume, true));
    }
}

fn cabinet_path(world: &World, cabinet: Entity) -> String {
    world
        .get::<DmObj>(cabinet)
        .map(|o| o.path.clone())
        .unwrap_or_default()
}

/// tg `broken`.
fn broken(world: &World, cabinet: Entity) -> bool {
    world.get::<Integrity>(cabinet).is_some_and(|i| i.broken)
}

/// `atom_integrity < max_integrity`.
fn damaged(world: &World, cabinet: Entity) -> bool {
    let max = world.get::<DmObj>(cabinet).map_or(0.0, |o| o.max_integrity);
    world
        .get::<Integrity>(cabinet)
        .is_some_and(|i| i.current < max)
}

/// `repair_damage(max_integrity - get_integrity())`, and `broken = FALSE` for the glass.
fn repair(world: &mut World, cabinet: Entity, unbreak: bool) {
    let max = world.get::<DmObj>(cabinet).map_or(0.0, |o| o.max_integrity);
    if let Some(mut integrity) = world.get_mut::<Integrity>(cabinet) {
        integrity.current = max;
        if unbreak {
            integrity.broken = false;
        }
    }
    refresh_look(world, cabinet);
}

/// The cabinets take damage (`obj_damage`).
pub fn breakable(path: &str) -> bool {
    is_under(path, EXTINGUISHER_CABINET_ROOT) || is_under(path, FIREAXE_CABINET_ROOT)
}

/// `fireaxecabinet/take_damage`: an open one takes none (and makes no sound).
pub fn ignores_damage(world: &World, e: Entity) -> bool {
    world.get::<FireaxeCabinet>(e).is_some_and(|c| c.open)
}

/// `take_damage` -> `update_appearance()`: the glass cracks follow the integrity.
pub fn damaged_look(world: &mut World, e: Entity) {
    if world.get::<FireaxeCabinet>(e).is_some() {
        refresh_look(world, e);
    }
}

/// `atom_break` of the cabinets. True when `e` is one.
pub fn atom_break(world: &mut World, e: Entity) -> bool {
    let cabinet = world.get::<ExtinguisherCabinet>(e).copied();
    let axe = world.get::<FireaxeCabinet>(e).is_some();
    if cabinet.is_none() && !axe {
        return false;
    }
    if broken(world, e) {
        return true;
    }
    if let Some(mut integrity) = world.get_mut::<Integrity>(e) {
        integrity.broken = true;
    }
    let Some(&pos) = world.get::<TilePos>(e) else {
        return true;
    };
    if let Some(cabinet) = cabinet {
        // Open for good, the extinguisher out.
        if let Some(item) = inside(world, e, cabinet.stored) {
            crate::storage::take_out(world, item, pos);
        }
        world.entity_mut(e).insert(ExtinguisherCabinet {
            stored: None,
            opened: true,
        });
    } else {
        playsound(world, PlaySound::new(pos, GLASS_BREAK, 100.0, true));
        crate::construction::spawn_obj(world, SHARD, pos);
        crate::construction::spawn_obj(world, SHARD, pos);
    }
    refresh_look(world, e);
    true
}

/// `atom_deconstruct` of the cabinets: the item out, then the frame (an extinguisher cabinet
/// destroyed: 2 iron). True when `e` is one.
pub fn deconstruct(world: &mut World, e: Entity, pos: TilePos, disassembled: bool) -> bool {
    let item = if let Some(c) = world.get::<ExtinguisherCabinet>(e).copied() {
        inside(world, e, c.stored)
    } else if let Some(c) = world.get::<FireaxeCabinet>(e).cloned() {
        inside(world, e, c.held)
    } else {
        return false;
    };
    if let Some(item) = item {
        crate::storage::take_out(world, item, pos);
    }
    let path = cabinet_path(world, e);
    if is_under(&path, EXTINGUISHER_CABINET_ROOT) {
        if disassembled {
            crate::construction::spawn_obj(world, "/obj/item/wallframe/extinguisher_cabinet", pos);
        } else {
            crate::construction::spawn_stack(world, IRON, pos, 2);
        }
    } else {
        let frame = if is_under(&path, JAWS_CABINET) {
            "/obj/item/wallframe/fireaxecabinet/jawsofrecovery"
        } else if is_under(&path, MECHREMOVAL_CABINET) {
            "/obj/item/wallframe/fireaxecabinet/mechremoval"
        } else {
            "/obj/item/wallframe/fireaxecabinet"
        };
        crate::construction::spawn_obj(world, frame, pos);
    }
    true
}

/// The end of the cabinets' `use_tool`s.
pub(super) fn finish_job(world: &mut World, mob: Entity, cabinet: Entity, job: WallJob) {
    match job {
        WallJob::DeconstructCabinet => {
            let stored = world
                .get::<ExtinguisherCabinet>(cabinet)
                .and_then(|c| inside(world, cabinet, c.stored));
            if stored.is_some() {
                return;
            }
            sound(world, cabinet, DECONSTRUCT, 50.0);
            balloon_alert(world, mob, mob, "шкаф разобран");
            crate::obj_damage::deconstruct(world, cabinet, true);
        }
        WallJob::GlassCabinet { glass } => {
            if !broken(world, cabinet) || !crate::tools::use_stack(world, glass, 2) {
                return;
            }
            repair(world, cabinet, true);
        }
        WallJob::WeldCabinet { welder } => {
            if broken(world, cabinet) || !crate::tools::consume(world, welder, 2) {
                return;
            }
            repair(world, cabinet, false);
            balloon_alert(world, mob, cabinet, "починено");
        }
        _ => {}
    }
}

/// tg `extinguisher_cabinet/toggle_cabinet`.
fn toggle_extinguisher_cabinet(world: &mut World, mob: Entity, cabinet: Entity) {
    let opened = world
        .get::<ExtinguisherCabinet>(cabinet)
        .is_some_and(|c| c.opened);
    if opened && broken(world, cabinet) {
        balloon_alert(world, mob, mob, "он сломан!");
        return;
    }
    click_sound(world, cabinet, 15.0, true);
    if let Some(mut c) = world.get_mut::<ExtinguisherCabinet>(cabinet) {
        c.opened = !c.opened;
    }
    refresh_look(world, cabinet);
}

/// tg `fireaxecabinet/toggle_open`.
fn toggle_open(world: &mut World, client: Entity, cabinet: Entity) {
    let Some(locked) = world.get::<FireaxeCabinet>(cabinet).map(|c| c.locked) else {
        return;
    };
    if locked {
        tell(world, client, Span::Warning, "won't budge!");
        return;
    }
    if let Some(mut c) = world.get_mut::<FireaxeCabinet>(cabinet) {
        c.open = !c.open;
    }
    click_sound(world, cabinet, 30.0, false);
    refresh_look(world, cabinet);
}

/// tg `fireaxecabinet/toggle_lock`: the message and sound, then the `do_after`.
fn start_toggle_lock(
    world: &mut World,
    client: Entity,
    mob: Entity,
    tool: Entity,
    cabinet: Entity,
) {
    tell(world, client, Span::Notice, "Resetting circuitry...");
    if let Some(&pos) = world.get::<TilePos>(cabinet) {
        playsound(world, PlaySound::new(pos, LOCK_TOGGLE, 50.0, true));
    }
    crate::tools::do_after(
        world,
        Actor {
            client,
            mob,
            item: Some(tool),
        },
        cabinet,
        LOCK_TOGGLE_DS,
        0,
        Job::WallMount(WallJob::ToggleLock),
    );
}

/// The end of `toggle_lock`'s `do_after`.
pub(super) fn finish_toggle_lock(world: &mut World, client: Entity, cabinet: Entity) {
    let Some(mut c) = world.get_mut::<FireaxeCabinet>(cabinet) else {
        return;
    };
    c.locked = !c.locked;
    let text = if !c.locked {
        "You disable the locking modules."
    } else {
        "You re-enable the locking modules."
    };
    tell(world, client, Span::Notice, text);
    refresh_look(world, cabinet);
}

/// `fireaxecabinet/update_overlays`: the glass by `hp_percent`, `glass4` broken.
fn glass_state(world: &World, e: Entity) -> &'static str {
    let Some(integrity) = world.get::<Integrity>(e) else {
        return "glass";
    };
    if integrity.broken {
        return "glass4";
    }
    let max = world.get::<DmObj>(e).map_or(0.0, |o| o.max_integrity);
    let percent = if max > 0.0 {
        integrity.current / max * 100.0
    } else {
        100.0
    };
    glass_for(percent)
}

/// The glass overlay of `hp_percent` (DM `switch` ranges take the first match).
pub fn glass_for(percent: f32) -> &'static str {
    if percent <= 40.0 {
        "glass3"
    } else if percent <= 60.0 {
        "glass2"
    } else if percent <= 80.0 {
        "glass1"
    } else {
        "glass"
    }
}

/// tg `update_icon_state` / `update_overlays` of the cabinets.
pub(super) fn look(world: &World, e: Entity) -> Option<Look> {
    if let Some(cabinet) = world.get::<ExtinguisherCabinet>(e) {
        let kind = inside(world, e, cabinet.stored)
            .and_then(|i| item_path(world, i))
            .map(|p| {
                ["mini", "advanced", "crafted"]
                    .into_iter()
                    .find(|k| is_under(p, &format!("{EXTINGUISHER}/{k}")))
                    .unwrap_or("default")
            });
        return Some(Look {
            icon_state: kind.map_or_else(
                || "extinguisher".to_owned(),
                |k| format!("extinguisher_{k}"),
            ),
            overlays: vec![(
                if cabinet.opened { "door_open" } else { "door" }.to_owned(),
                false,
            )],
            light: None,
        });
    }
    let cabinet = world.get::<FireaxeCabinet>(e)?;
    let dm = world.get::<DmWallMount>(e)?;
    let mut overlays = Vec::new();
    if inside(world, e, cabinet.held).is_some() {
        overlays.push((dm.item_overlay.clone(), false));
    }
    let glass = glass_state(world, e);
    if cabinet.open {
        overlays.push((format!("{glass}_raised"), false));
    } else {
        overlays.push((glass.to_owned(), false));
        overlays.push((
            if cabinet.locked { "locked" } else { "unlocked" }.to_owned(),
            false,
        ));
    }
    let icon_state = world
        .get::<ss13_mapload::DmAtom>(e)
        .map_or_else(String::new, |a| a.icon_state.clone());
    Some(Look {
        icon_state,
        overlays,
        light: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_cracks_by_integrity() {
        assert_eq!(glass_for(100.0), "glass");
        assert_eq!(glass_for(80.0), "glass1");
        assert_eq!(glass_for(50.0), "glass2");
        assert_eq!(glass_for(40.0), "glass3");
        assert_eq!(glass_for(10.0), "glass3");
    }
}
