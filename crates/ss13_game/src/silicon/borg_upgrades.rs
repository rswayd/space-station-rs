//! Cyborg upgrade boards (server), after tg `/obj/item/borg/upgrade`
//! (`code/game/objects/items/robot/robot_upgrades.dm`) and the robot's `apply_upgrade`,
//! `add_to_upgrades`, `remove_from_upgrades`:
//!
//! - A board clicked on an open chassis (`crate::silicon::chassis`) is checked (a model when
//!   it needs one, not `locked`, alive, a mounting point of its `model_type`, no duplicate),
//!   then its `items_to_add` go into the model and its `items_to_remove` leave it. A one-use
//!   board is used up, the others stay inside the cyborg until the model reset drops them
//!   ([`deactivate`]: the items back, the board's own effect undone).
//! - `transform` boards change the model to their `new_model` (when it is one of the pickable
//!   models); the illegal equipment module (`syndicate`) emags the cyborg.
//! - The reclassification board takes a name in hand (`attack_self`) and renames the cyborg;
//!   the lavaproof chassis makes it immune to lava and snowstorms ([`Lavaproof`]); the
//!   self-repair module gives a toggle that heals 1 brute and burn every 4 s for 1% of a
//!   standard cell (2.5 for 3% below zero health), 0.5% at full health ([`SelfRepair`]); the
//!   expander locks the cyborg down for four tool sounds in smoke, then scales it by 1.25
//!   ([`Expanded`]); the crew pinpointer adds "Interface With Crew Monitor"; B.O.R.I.S. makes a
//!   cyborg without a player an empty AI shell (unformatted again on the model reset); a
//!   kinetic accelerator modkit goes into the mining cyborg's accelerator
//!   (`crate::mining::modkits`).
//! - A back-worn defibrillator without a cell on an open medical cyborg becomes a defibrillator
//!   board holding it (it drops when the board leaves, or when the compact board replaces it);
//!   a part replacer on an engineering one becomes the small RPED board, which the expanded
//!   RPED board replaces (the old replacer emptied onto the floor).
// The disabler cooler, ion thrusters, hypospray and omnitool boards change modules or a mob
// ability that are not ported (the self-recharging disabler, ion thrusters, the cyborg
// hypospray and omnitools): they are refused with "Upgrade error." and belong to those.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::silicon::{BorgUpgrade, UPGRADE_ROOT};
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems};
use ss13_tgui::server::UiSystems;

use super::Silicons;
use super::chassis::{Chassis, name_of, tell_mob};
use super::cyborg::{Cyborg, RobotModule, STANDARD_CELL_CHARGE};
use crate::health::{Health, Stat};
use crate::inventory::Inventory;
use crate::tools::{Actor, now};

/// Boards whose `action` works on what is not ported (see the module comment).
const UNPORTED: [&str; 6] = [
    "/obj/item/borg/upgrade/disablercooler",
    "/obj/item/borg/upgrade/thrusters",
    "/obj/item/borg/upgrade/hypospray",
    "/obj/item/borg/upgrade/piercing_hypospray",
    "/obj/item/borg/upgrade/surgery_omnitool",
    "/obj/item/borg/upgrade/engineering_omnitool",
];
const TRANSFORM: &str = "/obj/item/borg/upgrade/transform";
const SYNDICATE: &str = "/obj/item/borg/upgrade/syndicate";
const RENAME: &str = "/obj/item/borg/upgrade/rename";
const LAVAPROOF: &str = "/obj/item/borg/upgrade/lavaproof";
const SELFREPAIR: &str = "/obj/item/borg/upgrade/selfrepair";
const EXPAND: &str = "/obj/item/borg/upgrade/expand";
const PINPOINTER: &str = "/obj/item/borg/upgrade/pinpointer";
const BORIS: &str = "/obj/item/borg/upgrade/ai";
const MODKIT: &str = "/obj/item/borg/upgrade/modkit";
const DEFIB_BOARD: &str = "/obj/item/borg/upgrade/defib";
const DEFIB_BACKPACK: &str = "/obj/item/borg/upgrade/defib/backpack";
const RPED_BOARD: &str = "/obj/item/borg/upgrade/rped";
const SMALL_RPED: &str = "/obj/item/borg/upgrade/smallrped";
const SMALL_REPLACER: &str = "/obj/item/storage/part_replacer/cyborg/small";
const PART_REPLACER: &str = "/obj/item/storage/part_replacer";
const MEDICAL_MODEL: &str = "/obj/item/robot_model/medical";
const ENGINEERING_MODEL: &str = "/obj/item/robot_model/engineering";
const CYBORG_PKA: &str = "/obj/item/gun/energy/recharge/kinetic_accelerator/cyborg";
const ROBOT_ITEMS_DMI: &str = "icons/mob/silicon/robot_items.dmi";
/// The action buttons' ids.
pub const SELFREPAIR_BUTTON: &str = "borg_selfrepair";
pub const CREW_MONITOR_BUTTON: &str = "borg_crew_monitor";
/// `repair_cooldown`, seconds.
const REPAIR_COOLDOWN: f64 = 4.0;
/// `COOLDOWN_BORG_SELF_REPAIR`: between the mode reports.
const REPAIR_REPORT_COOLDOWN: f64 = 200.0;
/// `update_transform(1.25)` (BandaStation's resize).
const EXPAND_SCALE: f32 = 1.25;
/// The expander's `sleep(0.2 SECONDS)`, then four sounds `sleep(1.2 SECONDS)` apart.
const EXPAND_START_SECS: f64 = 0.2;
const EXPAND_STEP_SECS: f64 = 1.2;
const EXPAND_STEPS: u8 = 4;

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    app.add_click_handler(ClickPhase::AttackSelf, 152, |w, c| {
        attack_self(w, c.client, c.mob, c.target)
    });
    app.add_systems(
        Update,
        (
            rename_answers
                .in_set(UiSystems::Handle)
                .after(PromptSystems::Answer),
            self_repair.run_if(any_with_component::<SelfRepair>),
            expand_steps.run_if(any_with_component::<Expanding>),
        ),
    );
}

fn path_of(world: &World, item: Entity) -> Option<String> {
    world.get::<DmItem>(item).map(|i| i.path.clone())
}

/// `istype(tool, /obj/item/borg/upgrade)`.
pub fn is_upgrade(world: &World, item: Entity) -> bool {
    path_of(world, item).is_some_and(|p| is_under(&p, UPGRADE_ROOT))
}

/// Why `action` refuses before doing anything (its messages to the user and to the cyborg).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// "choose a model first!"
    NoModel,
    /// "upgrade locked!"
    Locked,
    Dead,
    NoMountingPoint,
    Occupied,
    /// "Upgrade error."
    Error,
}

/// The checks of tg `item_interaction` and `action` for `def` on a cyborg of `model` (its
/// path, `None`: the default model) with `installed` boards (paths).
pub fn check(
    def: &BorgUpgrade,
    model: Option<&str>,
    dead: bool,
    installed: &[String],
) -> Result<(), Refusal> {
    if model.is_none() && def.require_model {
        return Err(Refusal::NoModel);
    }
    if def.locked {
        return Err(Refusal::Locked);
    }
    if dead {
        return Err(Refusal::Dead);
    }
    if !def.model_type.is_empty()
        && !model.is_some_and(|m| def.model_type.iter().any(|t| is_under(m, t)))
    {
        return Err(Refusal::NoMountingPoint);
    }
    if !def.allow_duplicates && installed.contains(&def.path) {
        return Err(Refusal::Occupied);
    }
    if UNPORTED.iter().any(|root| is_under(&def.path, root)) {
        return Err(Refusal::Error);
    }
    Ok(())
}

/// tg robot `item_interaction` with an upgrade, then `apply_upgrade`.
/// True when it went in (or is going in: the expander).
pub fn try_install(world: &mut World, actor: Actor, item: Entity, borg: Entity) -> bool {
    let user = actor.client;
    let Some(chassis) = world.get::<Chassis>(borg).cloned() else {
        return false;
    };
    if !chassis.opened {
        crate::tools::tell(world, user, Span::Warning, "chassis cover is closed!");
        return false;
    }
    let Some(path) = path_of(world, item) else {
        return false;
    };
    // A board missing from `silicon.ron` (an old conversion) has no known rules.
    let Some(def) = world.resource::<Silicons>().0.upgrade(&path).cloned() else {
        crate::tools::tell(world, user, Span::Danger, "Upgrade error.");
        return false;
    };
    let Some(cyborg) = world.get::<Cyborg>(borg).cloned() else {
        return false;
    };
    let model_path = cyborg
        .model
        .and_then(|i| world.resource::<Silicons>().0.models.get(i))
        .map(|m| m.path.clone());
    let installed: Vec<String> = chassis
        .upgrades
        .iter()
        .filter_map(|&u| path_of(world, u))
        .collect();
    let dead = world.get::<Stat>(borg) == Some(&Stat::Dead);
    let borg_name = name_of(world, borg);
    let refusal = check(&def, model_path.as_deref(), dead, &installed)
        .err()
        .or_else(|| custom_refusal(world, &def, borg, &cyborg, &chassis, user));
    if let Some(refusal) = refusal {
        let item_name = name_of(world, item);
        match refusal {
            Refusal::NoModel => {
                crate::tools::tell(world, user, Span::Warning, "choose a model first!");
            }
            Refusal::Locked => crate::tools::tell(world, user, Span::Warning, "upgrade locked!"),
            Refusal::Dead => crate::tools::tell(
                world,
                user,
                Span::Warning,
                format!("{item_name} will not function on a deceased cyborg!"),
            ),
            Refusal::NoMountingPoint => {
                tell_mob(
                    world,
                    borg,
                    Span::Warning,
                    "Upgrade mounting error! No suitable hardpoint detected.",
                );
                crate::tools::tell(
                    world,
                    user,
                    Span::Warning,
                    "There's no mounting point for the module!",
                );
            }
            Refusal::Occupied => {
                tell_mob(
                    world,
                    borg,
                    Span::Warning,
                    "Upgrade mounting error! Hardpoint already occupied!",
                );
                crate::tools::tell(
                    world,
                    user,
                    Span::Warning,
                    "The mounting point for the module is already occupied!",
                );
            }
            Refusal::Error => crate::tools::tell(world, user, Span::Danger, "Upgrade error."),
        }
        return false;
    }
    // `temporarilyRemoveItemFromInventory`: the board leaves the hand while `action` runs.
    crate::storage::put_inside(world, item, borg);
    if is_under(&def.path, EXPAND) {
        start_expand(world, borg, item, user, def.one_use);
        return true;
    }
    if !action(world, &def, borg, item, user) {
        crate::tools::tell(world, user, Span::Danger, "Upgrade error.");
        // "gets lost otherwise".
        if let Some(&pos) = world.get::<TilePos>(borg) {
            crate::storage::take_out(world, item, pos);
        }
        return false;
    }
    finish_install(world, borg, item, user, def.one_use, &borg_name);
    true
}

/// `apply_upgrade` after a successful `action`.
fn finish_install(
    world: &mut World,
    borg: Entity,
    item: Entity,
    user: Entity,
    one_use: bool,
    borg_name: &str,
) {
    crate::tools::tell(
        world,
        user,
        Span::Notice,
        format!("You apply the upgrade to {borg_name}."),
    );
    add_to_upgrades(world, borg, item, one_use);
    crate::tools::tell(world, user, Span::Notice, "upgrade installed");
}

/// What the ported `action` overrides refuse before changing anything.
fn custom_refusal(
    world: &mut World,
    def: &BorgUpgrade,
    borg: Entity,
    cyborg: &Cyborg,
    chassis: &Chassis,
    user: Entity,
) -> Option<Refusal> {
    if is_under(&def.path, SYNDICATE) && chassis.emagged {
        return Some(Refusal::Error);
    }
    if is_under(&def.path, TRANSFORM)
        && def
            .new_model
            .as_ref()
            .is_some_and(|m| model_index(world, m).is_none())
    {
        return Some(Refusal::Error);
    }
    if is_under(&def.path, EXPAND) {
        // `TRAIT_NO_TRANSFORM`: mid-transform or mid-expansion.
        if world.get::<super::cyborg::Transforming>(borg).is_some()
            || world.get::<Expanding>(borg).is_some()
        {
            return Some(Refusal::Error);
        }
        if world.get::<Expanded>(borg).is_some() {
            crate::tools::tell(
                world,
                user,
                Span::Warning,
                "This unit already has an expand module installed!",
            );
            return Some(Refusal::Error);
        }
    }
    // "You cannot replace a player unless the key is completely removed."
    if is_under(&def.path, BORIS) && world.get::<crate::server::PlayerMob>(borg).is_some() {
        let name = name_of(world, borg);
        let braintype = name
            .rsplit_once('-')
            .and_then(|(head, _)| head.rsplit(' ').next())
            .unwrap_or("Cyborg")
            .to_owned();
        crate::tools::tell(
            world,
            user,
            Span::Warning,
            format!("Intelligence patterns detected in this {braintype}. Aborting."),
        );
        return Some(Refusal::Error);
    }
    // The items need a model to go into.
    let moves_items = !def.items_to_add.is_empty() || !def.items_to_remove.is_empty();
    (moves_items && cyborg.model_item.is_none()).then_some(Refusal::Error)
}

fn model_index(world: &World, path: &str) -> Option<usize> {
    world
        .resource::<Silicons>()
        .0
        .models
        .iter()
        .position(|m| m.path == path)
}

/// tg `action` after its checks: the items, then the ported overrides. False: refused late
/// (a modkit that does not fit the accelerator).
fn action(world: &mut World, def: &BorgUpgrade, borg: Entity, board: Entity, user: Entity) -> bool {
    if is_under(&def.path, MODKIT) {
        // `for(var/obj/item/gun/energy/recharge/kinetic_accelerator/cyborg/H in R.model.modules)
        // return install(H, usr, FALSE)`; no accelerator: installed with nothing to do.
        let user_mob = world.resource::<crate::server::Players>().mob(user);
        if let Some(gun) = super::cyborg::model_modules(world, borg)
            .into_iter()
            .find(|&m| path_of(world, m).is_some_and(|p| is_under(&p, CYBORG_PKA)))
            && !crate::mining::modkits::install(world, board, gun, user_mob.map(|m| (user, m)))
        {
            return false;
        }
    }
    // `defib/action`: a full defibrillator installed before pops out for the compact one.
    if is_under(&def.path, DEFIB_BOARD)
        && !is_under(&def.path, DEFIB_BACKPACK)
        && let Some(pack) = installed_board(world, borg, DEFIB_BACKPACK)
    {
        drop_board(world, borg, pack);
        crate::tools::tell(
            world,
            user,
            Span::Notice,
            "The defibrillator pops out of the chassis as the compact upgrade installs.",
        );
    }
    if !def.items_to_add.is_empty() {
        install_items(world, borg, &def.items_to_add);
    }
    if !def.items_to_remove.is_empty() {
        remove_items(world, borg, &def.items_to_remove);
    }
    // `rped/action`: the small RPED module goes, emptied, onto the floor.
    if is_under(&def.path, RPED_BOARD)
        && let Some(small) = installed_board(world, borg, SMALL_RPED)
    {
        crate::tools::tell(
            world,
            user,
            Span::Notice,
            "The old RPED module is now expanded and gets more space",
        );
        if let Some(&pos) = world.get::<TilePos>(borg) {
            let replacer = super::cyborg::model_modules(world, borg)
                .into_iter()
                .find(|&m| path_of(world, m).is_some_and(|p| is_under(&p, SMALL_REPLACER)));
            if let Some(replacer) = replacer {
                crate::storage::remove_all(world, replacer, pos);
                world.entity_mut(replacer).remove::<RobotModule>();
                crate::storage::take_out(world, replacer, pos);
            }
        }
        forget_board(world, borg, small);
        world.entity_mut(small).despawn();
    }
    if is_under(&def.path, SYNDICATE) {
        super::chassis::set_emagged(world, borg, true);
    }
    if is_under(&def.path, TRANSFORM)
        && let Some(index) = def.new_model.as_deref().and_then(|m| model_index(world, m))
    {
        let model = world.resource::<Silicons>().0.models[index].clone();
        super::cyborg::transform_to(world, borg, index, &model);
        super::cyborg::start_transform(world, borg, &model.name);
    }
    if is_under(&def.path, RENAME) {
        rename(world, borg, board);
    }
    if is_under(&def.path, LAVAPROOF) {
        world.entity_mut(borg).insert(Lavaproof);
    }
    if is_under(&def.path, SELFREPAIR) {
        world.entity_mut(board).insert(SelfRepair {
            owner: borg,
            ..default()
        });
        super::malf_modules::add_button(
            world,
            borg,
            SELFREPAIR_BUTTON,
            "Toggle self-repair module",
            (ROBOT_ITEMS_DMI, "selfrepair_off"),
        );
    }
    if is_under(&def.path, PINPOINTER) {
        world
            .entity_mut(board)
            .insert(crate::clothing::sensors::CrewConsole::default());
        super::malf_modules::add_button(
            world,
            borg,
            CREW_MONITOR_BUTTON,
            "Interface With Crew Monitor",
            (ROBOT_ITEMS_DMI, "crew_monitor"),
        );
    }
    if is_under(&def.path, BORIS) {
        make_shell(world, borg);
    }
    true
}

/// tg `install_items`: new modules into the model.
fn install_items(world: &mut World, borg: Entity, items: &[String]) {
    let Some(model) = world.get::<Cyborg>(borg).and_then(|c| c.model_item) else {
        return;
    };
    let Some(&pos) = world.get::<TilePos>(borg) else {
        return;
    };
    for path in items {
        if let Some(module) = crate::construction::spawn_obj(world, path, pos) {
            world.entity_mut(module).insert(RobotModule);
            crate::storage::put_inside(world, module, model);
        }
    }
}

/// tg `remove_items`: `locate(type) in model.modules` (subtypes too), held ones included.
fn remove_items(world: &mut World, borg: Entity, items: &[String]) {
    let Some(model) = world.get::<Cyborg>(borg).and_then(|c| c.model_item) else {
        return;
    };
    super::cyborg::stow_held(world, borg, false);
    for root in items {
        let found = world.get::<crate::storage::Stored>(model).and_then(|s| {
            s.items().iter().copied().find(|&m| {
                world
                    .get::<DmItem>(m)
                    .is_some_and(|i| is_under(&i.path, root))
            })
        });
        if let Some(module) = found {
            world.entity_mut(module).despawn();
        }
    }
}

/// tg `add_to_upgrades`: a one-use board is used up, the others go inside the cyborg.
fn add_to_upgrades(world: &mut World, borg: Entity, item: Entity, one_use: bool) {
    let item_name = name_of(world, item);
    tell_mob(
        world,
        borg,
        Span::Notice,
        format!(
            "----------------\nNew hardware detected...Identified as \"{item_name}\"...Setup \
             complete.\n----------------"
        ),
    );
    if one_use {
        crate::modpc::silicon::logevent(
            world,
            borg,
            &format!("Firmware {item_name} run successfully."),
        );
        world.entity_mut(item).despawn();
        return;
    }
    crate::storage::put_inside(world, item, borg);
    if let Some(mut chassis) = world.get_mut::<Chassis>(borg) {
        chassis.upgrades.push(item);
    }
    crate::modpc::silicon::logevent(
        world,
        borg,
        &format!("Hardware {item_name} installed successfully."),
    );
}

/// tg `remove_from_upgrades` -> `deactivate` of a board leaving the cyborg (the model reset):
/// its items back out of the model and its own effect undone.
pub fn deactivate(world: &mut World, borg: Entity, board: Entity) {
    let Some(path) = path_of(world, board) else {
        return;
    };
    if let Some(def) = world.resource::<Silicons>().0.upgrade(&path).cloned() {
        if !def.items_to_add.is_empty() {
            remove_items(world, borg, &def.items_to_add);
        }
        if !def.items_to_remove.is_empty() {
            install_items(world, borg, &def.items_to_remove);
        }
    }
    if is_under(&path, LAVAPROOF) {
        world.entity_mut(borg).remove::<Lavaproof>();
    }
    if is_under(&path, SELFREPAIR) {
        world.entity_mut(board).remove::<SelfRepair>();
        super::malf_modules::remove_button(world, borg, SELFREPAIR_BUTTON);
    }
    if is_under(&path, PINPOINTER) {
        world
            .entity_mut(board)
            .remove::<crate::clothing::sensors::CrewConsole>();
        super::malf_modules::remove_button(world, borg, CREW_MONITOR_BUTTON);
    }
    if is_under(&path, EXPAND) {
        shrink(world, borg);
    }
    // `defib/backpack/deactivate`: the defibrillator drops, and the board with it goes.
    if is_under(&path, DEFIB_BACKPACK)
        && let Some(DefibInstance(defib)) = world.get::<DefibInstance>(board).copied()
        && let Some(&pos) = world.get::<TilePos>(borg)
    {
        crate::storage::take_out(world, defib, pos);
        world.entity_mut(board).remove::<DefibInstance>();
        forget_board(world, borg, board);
        world.entity_mut(board).despawn();
        return;
    }
    if is_under(&path, MODKIT) {
        // `uninstall`: out of the accelerator's kits.
        world
            .entity_mut(board)
            .remove::<crate::mining::modkits::ModkitIn>();
    }
}

/// tg `ResetModel`'s `hasExpanded` undo: back to the normal size.
// tg undoes it with `update_transform(0.5)`, the size before BandaStation's 1.25: restored
// exactly here.
pub fn shrink(world: &mut World, borg: Entity) {
    if world.get::<Expanded>(borg).is_none() {
        return;
    }
    world.entity_mut(borg).remove::<Expanded>();
    if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(borg) {
        look.scale = [1.0, 1.0];
        look.pixel_offset[1] -= expand_translation();
    }
}

/// `get_transform_translation_size(1.25)`: the sprite stays on its feet.
fn expand_translation() -> i16 {
    ((EXPAND_SCALE - 1.0) * 16.0) as i16
}

/// An installed board of `root`.
fn installed_board(world: &World, borg: Entity, root: &str) -> Option<Entity> {
    world
        .get::<Chassis>(borg)?
        .upgrades
        .iter()
        .copied()
        .find(|&b| path_of(world, b).is_some_and(|p| is_under(&p, root)))
}

/// `upgrades -= old_upgrade`.
fn forget_board(world: &mut World, borg: Entity, board: Entity) {
    if let Some(mut chassis) = world.get_mut::<Chassis>(borg) {
        chassis.upgrades.retain(|&b| b != board);
    }
}

/// A board moved out of the cyborg (`remove_from_upgrades`): deactivated, on the floor unless
/// that deleted it.
fn drop_board(world: &mut World, borg: Entity, board: Entity) {
    deactivate(world, borg, board);
    forget_board(world, borg, board);
    if world.get_entity(board).is_ok()
        && let Some(&pos) = world.get::<TilePos>(borg)
    {
        crate::storage::take_out(world, board, pos);
    }
}

// ---------------------------------------------------------------------------------------------
// Defibrillator and RPED

/// The full defibrillator a backpack board stands for (`defib_instance`).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefibInstance(pub Entity);

/// tg robot `item_interaction` with a defibrillator or a part replacer (out of combat mode):
/// made into an upgrade board and installed. True when `item` was one.
pub fn item_interaction(world: &mut World, actor: Actor, item: Entity, borg: Entity) -> bool {
    let Some(path) = path_of(world, item) else {
        return false;
    };
    let defib = is_under(&path, crate::medical::defib::DEFIB_ROOT);
    if !defib && !is_under(&path, PART_REPLACER) {
        return false;
    }
    let balloon = |world: &mut World, text: &str| {
        crate::balloon::balloon_alert(world, actor.mob, borg, text);
    };
    if !world.get::<Chassis>(borg).is_some_and(|c| c.opened) {
        balloon(world, "chassis cover is closed!");
        return true;
    }
    let model = world
        .get::<Cyborg>(borg)
        .and_then(|c| c.model)
        .and_then(|i| world.resource::<Silicons>().0.models.get(i))
        .map(|m| m.path.clone())
        .unwrap_or_default();
    let item_name = name_of(world, item);
    let board = if defib {
        if !is_under(&model, MEDICAL_MODEL) {
            balloon(world, "wrong cyborg model!");
            return true;
        }
        if world.get::<Stat>(borg) == Some(&Stat::Dead) {
            balloon(world, "it's dead!");
            return true;
        }
        // Belt defibrillators need not apply.
        if world.get::<DmItem>(item).is_none_or(|i| {
            i.slot_flags & crate::inventory::slot_bit(ss13_shared::protocol::InventorySlot::Back)
                == 0
        }) {
            balloon(world, "doesn't fit!");
            return true;
        }
        if world
            .get::<crate::medical::defib::Defib>(item)
            .is_some_and(|d| d.cell.is_some())
        {
            balloon(world, &format!("remove {item_name}'s cell first!"));
            return true;
        }
        if installed_board(world, borg, DEFIB_BOARD).is_some() {
            balloon(world, "already has a defibrillator!");
            return true;
        }
        let Some(&pos) = world.get::<TilePos>(borg) else {
            return true;
        };
        let Some(board) = crate::construction::spawn_obj(world, DEFIB_BACKPACK, pos) else {
            return true;
        };
        // `name = defib_instance.name`, the unit in nullspace (here inside the board).
        world
            .entity_mut(board)
            .insert((Name::new(item_name.clone()), DefibInstance(item)));
        crate::storage::put_inside(world, item, board);
        board
    } else {
        if !is_under(&model, ENGINEERING_MODEL) {
            balloon(world, "wrong cyborg model!");
            return true;
        }
        if installed_board(world, borg, RPED_BOARD).is_some() {
            balloon(world, "already has a RPED!");
            return true;
        }
        let Some(&pos) = world.get::<TilePos>(borg) else {
            return true;
        };
        world.entity_mut(item).despawn();
        let Some(board) = crate::construction::spawn_obj(world, SMALL_RPED, pos) else {
            return true;
        };
        board
    };
    if try_install(world, actor, board, borg) {
        let text = if defib {
            "defibrillator installed".to_owned()
        } else {
            format!("{item_name} installed")
        };
        balloon(world, &text);
    }
    true
}

// ---------------------------------------------------------------------------------------------
// Reclassification board

/// The name the reclassification board holds (`heldname`).
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldName(pub String);

/// A name prompt for this board.
#[derive(Component, Clone, Copy, Debug)]
struct RenamePrompt {
    board: Entity,
}

/// `rename/attack_self`. True when `item` is a reclassification board.
pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    if !path_of(world, item).is_some_and(|p| is_under(&p, RENAME)) {
        return false;
    }
    let default = world
        .get::<HeldName>(item)
        .map(|h| h.0.clone())
        .unwrap_or_default();
    let prompt = ss13_tgui::prompt::ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Cyborg Reclassification",
            "Enter new robot name",
            PromptKind::Text {
                default,
                max_length: ss13_shared::chat::MAX_NAME_LEN as u32,
                multiline: false,
            },
        ),
    );
    world
        .entity_mut(prompt)
        .insert(RenamePrompt { board: item });
    true
}

/// `sanitize_name(..., allow_numbers = TRUE)`; nothing while the board is not held any more.
fn rename_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.actor, a.answer.clone()))
        .collect();
    for (prompt, mob, answer) in pending {
        let Some(RenamePrompt { board }) = world.get::<RenamePrompt>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Text(text)) = answer else {
            continue;
        };
        let Some(name) = ss13_shared::text::sanitize_name(&text, true, true) else {
            continue;
        };
        let holding = world
            .get::<Inventory>(mob)
            .is_some_and(|i| i.hands.contains(&Some(board)));
        if holding {
            world.entity_mut(board).insert(HeldName(name));
        }
    }
}

/// `rename/action`: `custom_name = heldname`, `updatename()`; an empty one gives the standard
/// name back.
fn rename(world: &mut World, borg: Entity, board: Entity) {
    let held = world
        .get::<HeldName>(board)
        .map(|h| h.0.clone())
        .unwrap_or_default();
    let name = if held.is_empty() {
        standard_name(world, borg)
    } else {
        held
    };
    let old = name_of(world, borg);
    world.entity_mut(borg).insert(Name::new(name.clone()));
    // `notify_ai(AI_NOTIFICATION_CYBORG_RENAMED)`: from `fully_replace_character_name` on a
    // change, from `action` itself when the name stays.
    if let Some(ai) = world.get::<Cyborg>(borg).and_then(|c| c.connected_ai) {
        super::chassis::tell_ai(
            world,
            ai,
            Span::Notice,
            format!(
                "NOTICE - Cyborg reclassification detected: {old} is now designated as {name}."
            ),
        );
    }
}

/// `get_standard_name`: "[designation] [braintype]-[identifier]" from the cyborg's current name.
fn standard_name(world: &World, borg: Entity) -> String {
    let name = name_of(world, borg);
    let designation = world
        .get::<Cyborg>(borg)
        .and_then(|c| c.model)
        .and_then(|i| world.resource::<Silicons>().0.models.get(i))
        .map_or_else(|| "Default".to_owned(), |m| m.name.clone());
    match name.rsplit_once('-') {
        Some((head, id)) => {
            let braintype = head.rsplit(' ').next().unwrap_or("Cyborg");
            format!("{designation} {braintype}-{id}")
        }
        None => name,
    }
}

// ---------------------------------------------------------------------------------------------
// Lavaproof chassis, self-repair, crew monitor

/// `TRAIT_LAVA_IMMUNE`, `TRAIT_SNOWSTORM_IMMUNE` from the lavaproof chassis.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lavaproof;

/// The self-repair module's state, on the board.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SelfRepair {
    pub owner: Entity,
    pub on: bool,
    /// `next_repair`.
    pub next_repair: f64,
    /// `energy_cost`: its last repair mode's.
    pub energy_cost: f64,
    /// `COOLDOWN_BORG_SELF_REPAIR` ends.
    pub report_at: f64,
}

impl Default for SelfRepair {
    fn default() -> Self {
        Self {
            owner: Entity::PLACEHOLDER,
            on: false,
            next_repair: 0.0,
            energy_cost: 0.01 * STANDARD_CELL_CHARGE,
            report_at: 0.0,
        }
    }
}

/// The cyborg's board buttons (`ui_action_click`). True when `id` was one.
pub fn trigger(world: &mut World, client: Entity, borg: Entity, id: &str) -> bool {
    let boards = world
        .get::<Chassis>(borg)
        .map(|c| c.upgrades.clone())
        .unwrap_or_default();
    match id {
        SELFREPAIR_BUTTON => {
            let Some(board) = boards
                .into_iter()
                .find(|&b| world.get::<SelfRepair>(b).is_some())
            else {
                return true;
            };
            let on = world.get::<SelfRepair>(board).is_some_and(|s| s.on);
            let text = if on {
                "You deactivate the self-repair module."
            } else {
                "You activate the self-repair module."
            };
            tell_mob(world, borg, Span::Notice, text);
            set_self_repair(world, board, !on);
            true
        }
        CREW_MONITOR_BUTTON => {
            if let Some(board) = boards.into_iter().find(|&b| {
                world
                    .get::<crate::clothing::sensors::CrewConsole>(b)
                    .is_some()
            }) {
                // `GLOB.crewmonitor.show(borg, borg)`.
                crate::clothing::sensors::show(world, client, borg, board, false);
            }
            true
        }
        _ => false,
    }
}

/// `activate_sr`/`deactivate_sr`, with the button's `selfrepair_on`/`_off`.
fn set_self_repair(world: &mut World, board: Entity, on: bool) {
    let Some(mut state) = world.get_mut::<SelfRepair>(board) else {
        return;
    };
    state.on = on;
    let borg = state.owner;
    let Some(mut list) = world
        .get::<crate::actions::ActionButtons>(borg)
        .map(|b| b.0.clone())
    else {
        return;
    };
    let icon = world
        .get_resource::<ss13_mapload::IconIndex>()
        .and_then(|i| {
            i.get(
                ROBOT_ITEMS_DMI,
                if on {
                    "selfrepair_on"
                } else {
                    "selfrepair_off"
                },
            )
        });
    for (b, _) in &mut list {
        if b.id == SELFREPAIR_BUTTON {
            b.icon = icon;
        }
    }
    crate::actions::set_buttons(world, borg, list);
}

/// `selfrepair/process` every `repair_cooldown` while on.
// Cost: the boards switched on (a few a round), one health and cell update each per 4 s.
fn self_repair(world: &mut World) {
    let t = now(world);
    let mut q = world.query::<(Entity, &SelfRepair)>();
    let due: Vec<(Entity, SelfRepair)> = q
        .iter(world)
        .filter(|(_, s)| s.on && t >= s.next_repair)
        .map(|(e, s)| (e, *s))
        .collect();
    for (board, mut state) in due {
        let borg = state.owner;
        let alive = world.get::<Stat>(borg).is_some_and(|s| *s != Stat::Dead);
        let (Some(cyborg), true) = (world.get::<Cyborg>(borg).cloned(), alive) else {
            set_self_repair(world, board, false);
            continue;
        };
        if world.get::<Chassis>(borg).is_some_and(|c| c.cell.is_none()) {
            tell_mob(
                world,
                borg,
                Span::Warning,
                "Self-repair module deactivated. Please insert power cell.",
            );
            set_self_repair(world, board, false);
            continue;
        }
        if cyborg.charge < state.energy_cost * 2.0 {
            tell_mob(
                world,
                borg,
                Span::Warning,
                "Self-repair module deactivated. Please recharge.",
            );
            set_self_repair(world, board, false);
            continue;
        }
        let (health, max) = world
            .get::<Health>(borg)
            .map_or((0.0, 0.0), |h| (h.health(), h.max));
        let cost = if health < max {
            let (amount, cost) = if health < 0.0 {
                (2.5, 0.03 * STANDARD_CELL_CHARGE)
            } else {
                (1.0, 0.01 * STANDARD_CELL_CHARGE)
            };
            state.energy_cost = cost;
            if let Some(mut h) = world.get_mut::<Health>(borg) {
                h.adjust(crate::health::DamageType::Brute, -amount);
                h.adjust(crate::health::DamageType::Burn, -amount);
            }
            cost
        } else {
            0.005 * STANDARD_CELL_CHARGE
        };
        if let Some(mut c) = world.get_mut::<Cyborg>(borg) {
            c.charge = (c.charge - cost).max(0.0);
        }
        state.next_repair = t + REPAIR_COOLDOWN;
        if t >= state.report_at {
            state.report_at = t + REPAIR_REPORT_COOLDOWN;
            let mode = if health < 0.0 {
                "critical"
            } else if health < max {
                "normal"
            } else {
                "standby"
            };
            tell_mob(
                world,
                borg,
                Span::Notice,
                format!("Self-repair is active in {mode} mode."),
            );
        }
        if let Some(mut s) = world.get_mut::<SelfRepair>(board) {
            s.next_repair = state.next_repair;
            s.energy_cost = state.energy_cost;
            s.report_at = state.report_at;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Expander

/// `hasExpanded`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Expanded;

/// The expander's `action` running (`TRAIT_NO_TRANSFORM`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Expanding {
    board: Entity,
    user: Entity,
    one_use: bool,
    prev_lockcharge: bool,
    step: u8,
    next_at: f64,
}

/// `expand/action` up to its sleeps: locked down, anchored, smoke.
fn start_expand(world: &mut World, borg: Entity, board: Entity, user: Entity, one_use: bool) {
    let prev_lockcharge = world.get::<Chassis>(borg).is_some_and(|c| c.lockcharge);
    super::chassis::set_lockdown(world, borg, true);
    world
        .entity_mut(borg)
        .insert(crate::obj_damage::Anchored(true));
    if let Some(&pos) = world.get::<TilePos>(borg) {
        crate::effects::smoke::do_smoke(
            world,
            1,
            pos,
            None,
            crate::effects::smoke::SmokeKind::Basic,
        );
    }
    let next_at = now(world) + EXPAND_START_SECS;
    world.entity_mut(borg).insert(Expanding {
        board,
        user,
        one_use,
        prev_lockcharge,
        step: 0,
        next_at,
    });
}

/// The expander's four tool sounds, then the new size and the rest of `apply_upgrade`.
fn expand_steps(world: &mut World) {
    let t = now(world);
    let mut q = world.query::<(Entity, &Expanding)>();
    let due: Vec<(Entity, Expanding)> = q
        .iter(world)
        .filter(|(_, e)| t >= e.next_at)
        .map(|(e, s)| (e, *s))
        .collect();
    for (borg, state) in due {
        if state.step < EXPAND_STEPS {
            if let Some(&pos) = world.get::<TilePos>(borg) {
                let sounds = super::cyborg::TRANSFORM_SOUNDS;
                let i = world
                    .get_resource_or_init::<crate::combat::CombatRng>()
                    .range(0, sounds.len() as u32 - 1) as usize;
                let mut sound = crate::sound::PlaySound::new(pos, sounds[i], 80.0, true);
                sound.extrarange = -1.0;
                crate::sound::playsound(world, sound);
            }
            world.entity_mut(borg).insert(Expanding {
                step: state.step + 1,
                next_at: t + EXPAND_STEP_SECS,
                ..state
            });
            continue;
        }
        world.entity_mut(borg).remove::<Expanding>();
        if !state.prev_lockcharge {
            super::chassis::set_lockdown(world, borg, false);
        }
        world
            .entity_mut(borg)
            .insert(crate::obj_damage::Anchored(false));
        world.entity_mut(borg).insert(Expanded);
        if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(borg) {
            look.scale = [EXPAND_SCALE, EXPAND_SCALE];
            look.pixel_offset[1] += expand_translation();
        }
        if world.get_entity(state.board).is_err() {
            continue;
        }
        let borg_name = name_of(world, borg);
        finish_install(
            world,
            borg,
            state.board,
            state.user,
            state.one_use,
            &borg_name,
        );
    }
}

// ---------------------------------------------------------------------------------------------
// B.O.R.I.S.

/// tg `make_shell` on a built cyborg: an empty shell, its lamp off.
fn make_shell(world: &mut World, borg: Entity) {
    let identifier = name_of(world, borg)
        .rsplit('-')
        .next()
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(0);
    world.entity_mut(borg).insert((
        super::ai_shell::AiShell {
            identifier,
            mainframe: None,
        },
        Name::new(format!("Empty AI Shell-{identifier}")),
    ));
    super::cyborg::toggle_headlamp(world, borg, true);
}

/// tg `revert_shell` (the model reset): the AI leaves, the cyborg is unformatted.
pub fn revert_shell(world: &mut World, borg: Entity) {
    let Some(shell) = world.get::<super::ai_shell::AiShell>(borg).copied() else {
        return;
    };
    if let Some(ai) = shell.mainframe {
        super::ai_shell::undeploy(world, ai);
    }
    world.entity_mut(borg).remove::<super::ai_shell::AiShell>();
    world.entity_mut(borg).insert(Name::new(format!(
        "Unformatted Cyborg-{}",
        shell.identifier
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(path: &str) -> BorgUpgrade {
        BorgUpgrade {
            path: path.into(),
            ..default()
        }
    }

    fn test_borg(world: &mut World, charge: f64) -> Entity {
        world
            .spawn((
                Cyborg {
                    model: None,
                    model_item: None,
                    charge,
                    max_charge: 100_000.0,
                    low_power: false,
                    connected_ai: None,
                    lawupdate: true,
                },
                Stat::Conscious,
                Health::default(),
            ))
            .id()
    }

    #[test]
    fn self_repair_heals_every_four_seconds_for_charge() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let borg = test_borg(&mut world, 1000.0);
        world
            .get_mut::<Health>(borg)
            .unwrap()
            .adjust(crate::health::DamageType::Brute, 10.0);
        let board = world
            .spawn(SelfRepair {
                owner: borg,
                on: true,
                ..default()
            })
            .id();
        self_repair(&mut world);
        let h = world.get::<Health>(borg).unwrap().brute;
        assert!((h - 9.0).abs() < 0.01, "{h}");
        assert_eq!(world.get::<Cyborg>(borg).unwrap().charge, 900.0);
        // Not before the cooldown.
        self_repair(&mut world);
        assert_eq!(world.get::<Cyborg>(borg).unwrap().charge, 900.0);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(4));
        self_repair(&mut world);
        assert_eq!(world.get::<Cyborg>(borg).unwrap().charge, 800.0);
        // Below twice the cost it switches off.
        world.get_mut::<Cyborg>(borg).unwrap().charge = 150.0;
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(4));
        self_repair(&mut world);
        assert!(!world.get::<SelfRepair>(board).unwrap().on);
        assert_eq!(world.get::<Cyborg>(borg).unwrap().charge, 150.0);
    }

    #[test]
    fn mounting_checks_follow_action() {
        const MINER: &str = "/obj/item/robot_model/miner";
        let drill = BorgUpgrade {
            require_model: true,
            model_type: vec![MINER.into()],
            ..board("/obj/item/borg/upgrade/diamond_drill")
        };
        assert_eq!(check(&drill, None, false, &[]), Err(Refusal::NoModel));
        assert_eq!(
            check(&drill, Some("/obj/item/robot_model/janitor"), false, &[]),
            Err(Refusal::NoMountingPoint)
        );
        assert_eq!(check(&drill, Some(MINER), true, &[]), Err(Refusal::Dead));
        assert_eq!(check(&drill, Some(MINER), false, &[]), Ok(()));
        assert_eq!(
            check(
                &drill,
                Some(MINER),
                false,
                std::slice::from_ref(&drill.path)
            ),
            Err(Refusal::Occupied)
        );
        let dup = BorgUpgrade {
            allow_duplicates: true,
            ..drill.clone()
        };
        assert_eq!(
            check(&dup, Some(MINER), false, std::slice::from_ref(&dup.path)),
            Ok(())
        );
        let locked = BorgUpgrade {
            locked: true,
            ..board("/obj/item/borg/upgrade/amop")
        };
        assert_eq!(check(&locked, None, false, &[]), Err(Refusal::Locked));
        assert_eq!(
            check(&board("/obj/item/borg/upgrade/thrusters"), None, false, &[]),
            Err(Refusal::Error)
        );
        assert_eq!(
            check(&board("/obj/item/borg/upgrade/rename"), None, false, &[]),
            Ok(())
        );
        assert_eq!(
            check(
                &board("/obj/item/borg/upgrade/hypospray/expanded"),
                None,
                false,
                &[]
            ),
            Err(Refusal::Error)
        );
    }
}
