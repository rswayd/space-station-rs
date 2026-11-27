//! Bot construction (server), after tg `code/modules/mob/living/simple_animal/bot/
//! construction.dm` and the items that start an assembly (`cup/bucket/item_interaction`,
//! `helmet/sec/item_interaction`, `medkit/tool_act`, `extinguisher/item_interaction`).
//!
//! - Cleanbot: a proximity sensor on a bucket gives the assembly (in hand); a robot arm on it
//!   builds the cleanbot.
//! - Medbot: a robot arm on an empty medkit gives the assembly (the kit's skin and healing type);
//!   a health analyzer, then a proximity sensor build the medbot.
//! - Securitron: a signaler on a security helmet gives the assembly; then a welder (a hole), a
//!   proximity sensor, a robot arm and a security baton build it. A screwdriver takes the last
//!   part back off at each step (the signaler and helmet at the first), a welder closes the hole.
//! - Firebot: a robot arm on an extinguisher gives the assembly; a red hardhat, then a proximity
//!   sensor build it.
//!
//! - General Beepsky: a wrench on a finished-arm securitron assembly opens the arm slots; three
//!   energy swords bolted on and a fourth build it (toy swords glued on at the arm step build the
//!   toy one); a screwdriver takes the swords back off.
//! - ED-209: an iron sheet on a robot endoskeleton gives the assembly; two robot legs, an armor
//!   vest, a welder, a security helmet, a proximity sensor, a cable (4 s), a disabler and a
//!   screwdriver (4 s) build it.
//! - Honkbot: a robot arm on an empty clown box gives the assembly; a proximity sensor and a bike
//!   horn build it.
//! - Vim (`helmet/space/eva/item_interaction`, `bot_assembly/vim`): a robot leg on an EVA helmet
//!   lying on the floor gives the assembly; the other leg, a flashlight, a screwdriver (4 s)
//!   and a voice analyzer build the mini-mech (`crate::mecha`), with its default parts.
//! - Hygienebot (the assembly is an iron stack recipe): a welder cuts the water hole (a wrench
//!   takes the assembly back apart into 2 iron), a proximity sensor (the welder closes the hole
//!   again), then a fluid duct (4 s; a screwdriver takes the sensor back off) builds it.
//! - Repairbot (`toolbox/tool_act`): a proximity sensor on an empty toolbox of the allowed kinds
//!   gives the chassis in the toolbox's color; a robot arm, then a conveyor belt build it, with
//!   that toolbox to drop and that color.
//! - A pen renames an assembly (`UNIQUE_RENAME | RENAME_NO_DESC`, `tool_renaming`): the bot
//!   takes that name (`nameformat` sets `created_name`); "Reset" gives back the default.
//!
//! The built bot appears where the assembly was and takes the assembly's name. Each step checks
//! the held item and the assembly's step at the moment of effect; consumed parts are deleted.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmItem, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Overlay, TilePos};

use super::{Bot, Healer};
use crate::health::DamageType;
use crate::inventory::{CarriedBy, Inventory};
use crate::tools::{ToolKind, tell};

pub const CLEANBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/cleanbot";
pub const MEDBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/medbot";
pub const SECBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/secbot";
pub const FIREBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/firebot";
pub const ED209_ASSEMBLY: &str = "/obj/item/bot_assembly/ed209";
pub const HONKBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/honkbot";
pub const VIM_ASSEMBLY: &str = "/obj/item/bot_assembly/vim";
pub const HYGIENEBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/hygienebot";
pub const REPAIRBOT_ASSEMBLY: &str = "/obj/item/bot_assembly/repairbot";
const BOT_ASSEMBLY: &str = "/obj/item/bot_assembly";
const TOOLBOX: &str = "/obj/item/storage/toolbox";
/// `toolbox/tool_act`'s `allowed_toolbox` (subtypes too), besides the plain toolbox itself.
const REPAIRBOT_TOOLBOXES: [&str; 6] = [
    "/obj/item/storage/toolbox/artistic",
    "/obj/item/storage/toolbox/crafter",
    "/obj/item/storage/toolbox/electrical",
    "/obj/item/storage/toolbox/emergency",
    "/obj/item/storage/toolbox/mechanical",
    "/obj/item/storage/toolbox/syndicate",
];
const DUCTS: &str = "/obj/item/stack/ducts";
const CONVEYOR: &str = "/obj/item/stack/conveyor";
const PEN: &str = "/obj/item/pen";
/// The hygienebot's duct step: `do_after(user, 4 SECONDS)`.
const HYGIENEBOT_PIPE_DS: f32 = 40.0;
const WELDER_SOUND: &str = "sound/items/tools/welder.ogg";
const WRENCH_SOUND: &str = "sound/items/tools/ratchet.ogg";
/// `MAX_NAME_LEN`.
const MAX_NAME_LEN: u32 = 42;
const OPTION_RENAME: &str = "Rename";
const OPTION_RESET: &str = "Reset";
const EVA_HELMET: &str = "/obj/item/clothing/head/helmet/space/eva";
const FLASHLIGHT: &str = "/obj/item/flashlight";
const VOICE_ANALYZER: &str = "/obj/item/assembly/voice";
const VIM: &str = "/obj/vehicle/sealed/mecha/vim";
/// The Vim's flashlight step: `use_tool(src, user, 4 SECONDS)`.
const VIM_SCREW_DS: f32 = 40.0;
const ROBOT_SUIT: &str = "/obj/item/robot_suit";
const IRON: &str = "/obj/item/stack/sheet/iron";
const LEGS: [&str; 2] = [
    "/obj/item/bodypart/leg/left/robot",
    "/obj/item/bodypart/leg/right/robot",
];
const VEST: &str = "/obj/item/clothing/suit/armor/vest";
const CABLE: &str = "/obj/item/stack/cable_coil";
const DISABLER: &str = "/obj/item/gun/energy/disabler";
const CLOWN_BOX: &str = "/obj/item/storage/box/clown";
const BIKEHORN: &str = "/obj/item/bikehorn";
const SABER: &str = "/obj/item/melee/energy/sword/saber";
const TOY_SWORD: &str = "/obj/item/toy/sword";
/// The ED-209's cable and gun steps: `do_after(user, 4 SECONDS)`, `use_tool(src, user, 40)`.
const ED209_STEP_DS: f32 = 40.0;
const BUCKET: &str = "/obj/item/reagent_containers/cup/bucket";
const PROX: &str = "/obj/item/assembly/prox_sensor";
const SIGNALER: &str = "/obj/item/assembly/signaler";
const SEC_HELMET: &str = "/obj/item/clothing/head/helmet/sec";
const MEDKIT: &str = "/obj/item/storage/medkit";
const HEALTH_ANALYZER: &str = "/obj/item/healthanalyzer";
const EXTINGUISHER: &str = "/obj/item/extinguisher";
const RED_HARDHAT: &str = "/obj/item/clothing/head/utility/hardhat/red";
const SEC_BATON: &str = "/obj/item/melee/baton/security";
const ARMS: [&str; 2] = [
    "/obj/item/bodypart/arm/left/robot",
    "/obj/item/bodypart/arm/right/robot",
];
const AIBOTS: &str = "icons/mob/silicon/aibots.dmi";

/// An assembly's progress (tg `build_step`, `created_name` and the kind's vars).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct BotAssembly {
    pub step: u8,
    pub created_name: String,
    /// Medbot: the kit's skin and type.
    pub skin: String,
    pub medkit: String,
    pub robot_arm: String,
    /// Secbot assembly: `swordamt`, `toyswordamt`.
    pub swords: u8,
    pub toy_swords: u8,
    /// Repairbot chassis: `toolbox`, `toolbox_color`.
    pub toolbox: String,
    pub toolbox_color: [u8; 4],
}

pub(super) fn build(app: &mut App) {
    app.add_observer(add_assembly_state)
        .add_systems(Update, rename_answers);
}

fn add_assembly_state(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    let Ok(item) = items.get(add.entity) else {
        return;
    };
    let name = default_name(&item.path);
    if name.is_empty() {
        return;
    }
    commands.entity(add.entity).insert_if_new(BotAssembly {
        step: 1,
        created_name: name.to_owned(),
        skin: "generic".to_owned(),
        medkit: MEDKIT.to_owned(),
        robot_arm: super::ROBOT_ARM.to_owned(),
        swords: 0,
        toy_swords: 0,
        toolbox: super::repair::TOOLBOX.to_owned(),
        toolbox_color: super::repair::TOOLBOX_COLOR,
    });
}

/// `initial(created_name)` of the assembly kind (empty: not an assembly).
fn default_name(path: &str) -> &'static str {
    [
        (CLEANBOT_ASSEMBLY, "Cleanbot"),
        (MEDBOT_ASSEMBLY, "Medibot"),
        (SECBOT_ASSEMBLY, "Securitron"),
        (FIREBOT_ASSEMBLY, "Firebot"),
        (ED209_ASSEMBLY, "ED-209 Security Robot"),
        (HONKBOT_ASSEMBLY, "Honkbot"),
        (VIM_ASSEMBLY, "Vim"),
        (HYGIENEBOT_ASSEMBLY, "Hygienebot"),
        (REPAIRBOT_ASSEMBLY, "Repairbot"),
    ]
    .iter()
    .find(|(p, _)| is_under(path, p))
    .map_or("", |&(_, n)| n)
}

fn path(world: &World, e: Entity) -> String {
    world
        .get::<DmItem>(e)
        .map(|i| i.path.clone())
        .unwrap_or_default()
}

fn is_arm(path: &str) -> bool {
    ARMS.iter().any(|a| is_under(path, a))
}

/// tg `get_medbot_skin` and `damagetype_healed` of a medkit type.
pub fn medkit_skin(path: &str) -> (&'static str, Healer) {
    const KITS: [(&str, &str, Healer); 8] = [
        ("/surgery_syndie", "bezerk", Healer::All),
        ("/fire", "burn", Healer::Type(DamageType::Burn)),
        ("/toxin", "tox", Healer::Type(DamageType::Tox)),
        ("/o2", "oxy", Healer::Type(DamageType::Oxy)),
        ("/brute", "brute", Healer::Type(DamageType::Brute)),
        ("/advanced", "adv", Healer::All),
        ("/tactical_lite", "bezerk", Healer::All),
        ("/tactical", "bezerk", Healer::All),
    ];
    KITS.iter()
        .find(|(sub, ..)| is_under(path, &format!("{MEDKIT}{sub}")))
        .map_or(
            ("generic", Healer::Type(DamageType::Brute)),
            |&(_, skin, healer)| (skin, healer),
        )
}

/// A held `tool` used on `target` (on the floor or in the other hand). True when it was a
/// bot construction step (or refused as one).
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    tool: Entity,
    target: Entity,
) -> bool {
    let (tool_path, target_path) = (path(world, tool), path(world, target));
    if target_path.is_empty() || tool == target {
        return false;
    }
    let ctx = Ctx {
        client,
        mob,
        tool,
        target,
    };
    if is_under(&target_path, BUCKET) && is_under(&tool_path, PROX) {
        return start(world, ctx, CLEANBOT_ASSEMBLY, None);
    }
    if is_under(&target_path, SEC_HELMET) && is_under(&tool_path, SIGNALER) {
        // "There's a flashlight in us. Remove it first, or it'll be lost forever!"
        if let Some(light) = world
            .get::<crate::gun_attachments::LightMount>(target)
            .and_then(|m| m.light)
        {
            let name = crate::security::name_of(world, light);
            tell(
                world,
                client,
                Span::Warning,
                format!("{name} мешает, сначала снимите его!"),
            );
            return true;
        }
        return start(world, ctx, SECBOT_ASSEMBLY, None);
    }
    if is_under(&target_path, EXTINGUISHER) && is_arm(&tool_path) {
        return start(world, ctx, FIREBOT_ASSEMBLY, None);
    }
    // `robot_suit/item_interaction` with iron: one sheet.
    if is_under(&target_path, ROBOT_SUIT) && is_under(&tool_path, IRON) {
        if !crate::tools::use_stack(world, tool, 1) {
            tell(
                world,
                client,
                Span::Warning,
                "Нужен лист железа, чтобы начать сборку ED-209!",
            );
            return true;
        }
        let ctx = Ctx {
            tool: target,
            ..ctx
        };
        // The endoskeleton is the "part" used up; the sheet was spent above.
        return start_from(world, ctx, ED209_ASSEMBLY, target);
    }
    // `box/clown/tool_act` with a robot arm: an empty box only.
    if is_under(&target_path, CLOWN_BOX) && is_arm(&tool_path) {
        let empty = world
            .get::<crate::storage::Stored>(target)
            .is_none_or(|s| s.items().is_empty());
        if !empty {
            tell(world, client, Span::Warning, "Внутри есть предметы!");
            return true;
        }
        return start(world, ctx, HONKBOT_ASSEMBLY, None);
    }
    if is_under(&target_path, MEDKIT) && is_arm(&tool_path) {
        let empty = world
            .get::<crate::storage::Stored>(target)
            .is_none_or(|s| s.items().is_empty());
        if !empty {
            tell(world, client, Span::Warning, "Внутри есть предметы!");
            return true;
        }
        return start(world, ctx, MEDBOT_ASSEMBLY, Some(target_path));
    }
    // `helmet/space/eva/item_interaction` with a robot leg: only on the floor.
    if is_under(&target_path, EVA_HELMET) && LEGS.iter().any(|l| is_under(&tool_path, l)) {
        if world.get::<CarriedBy>(target).is_some() {
            tell(world, client, Span::Warning, "сначала положите шлем!");
            return true;
        }
        return start(world, ctx, VIM_ASSEMBLY, None);
    }
    // `toolbox/tool_act` with a proximity sensor: the repairbot chassis.
    if is_under(&target_path, TOOLBOX) && is_under(&tool_path, PROX) {
        return repairbot_start(world, ctx, &target_path);
    }
    let Some(assembly) = world.get::<BotAssembly>(target).cloned() else {
        return false;
    };
    // `tool_renaming`: rename or reset (`RENAME_NO_DESC`: no description).
    if is_under(&tool_path, PEN) && is_under(&target_path, BOT_ASSEMBLY) {
        let prompt = ss13_tgui::prompt::ask_world(
            world,
            ss13_tgui::prompt::Ask::new(
                client,
                mob,
                "Customization",
                "What would you like to edit?",
                ss13_tgui::prompt::PromptKind::List {
                    items: vec![OPTION_RENAME.to_owned(), OPTION_RESET.to_owned()],
                    default: None,
                },
            ),
        );
        world.entity_mut(prompt).insert(RenameAsk {
            assembly: target,
            naming: false,
        });
        return true;
    }
    if is_under(&target_path, HYGIENEBOT_ASSEMBLY) {
        return hygienebot_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, REPAIRBOT_ASSEMBLY) {
        return repairbot_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, CLEANBOT_ASSEMBLY) {
        return is_arm(&tool_path)
            && finish(world, ctx, "/mob/living/basic/bot/cleanbot", &assembly);
    }
    if is_under(&target_path, MEDBOT_ASSEMBLY) {
        return medbot_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, SECBOT_ASSEMBLY) {
        return secbot_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, FIREBOT_ASSEMBLY) {
        return firebot_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, ED209_ASSEMBLY) {
        return ed209_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, HONKBOT_ASSEMBLY) {
        return honkbot_step(world, ctx, &assembly, &tool_path);
    }
    if is_under(&target_path, VIM_ASSEMBLY) {
        return vim_step(world, ctx, &assembly, &tool_path);
    }
    false
}

/// `/obj/item/bot_assembly/vim/item_interaction`.
fn vim_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    match (a.step, tool_kind(world, ctx.tool)) {
        (1, _) if LEGS.iter().any(|l| is_under(tool, l)) => {
            add_part(world, ctx, 2);
            set_icon(world, ctx.target, "vim_1");
            true
        }
        (2, _) if is_under(tool, FLASHLIGHT) => {
            add_part(world, ctx, 3);
            set_icon(world, ctx.target, "vim_2");
            true
        }
        (3, Some(ToolKind::Screwdriver)) => {
            tell(world, ctx.client, Span::Notice, "закрепление фонарика...");
            crate::tools::do_after(
                world,
                crate::tools::Actor {
                    client: ctx.client,
                    mob: ctx.mob,
                    item: Some(ctx.tool),
                },
                ctx.target,
                VIM_SCREW_DS,
                0,
                crate::construction::Job::Bot(super::BotUserJob::SecureVimLight),
            );
            true
        }
        (4, _) if is_under(tool, VOICE_ANALYZER) => {
            let Some((pos, _)) = place_of(world, ctx) else {
                return true;
            };
            consume(world, ctx.tool);
            consume(world, ctx.target);
            // `new /obj/vehicle/sealed/mecha/vim(drop_location())`: not built manually, so it
            // gets its default parts.
            if let Some(mech) = crate::construction::spawn_obj(world, VIM, pos) {
                world.flush();
                crate::mecha::core::init_mech(world, mech, VIM, false);
            }
            tell(world, ctx.client, Span::Notice, "сборка завершена");
            true
        }
        _ => false,
    }
}

/// End of the Vim's screwdriver step, rechecked: the assembly still at it, the tool in hand.
fn complete_vim(world: &mut World, mob: Entity, action: &crate::tools::DoAfter) {
    let target = action.target;
    if world.get::<BotAssembly>(target).is_none_or(|a| a.step != 3) {
        return;
    }
    let held = action.item.filter(|&i| {
        world
            .get::<Inventory>(mob)
            .is_some_and(|inv| inv.active_item() == Some(i))
    });
    if held.is_none_or(|t| tool_kind(world, t) != Some(ToolKind::Screwdriver)) {
        return;
    }
    set_step(world, target, 4);
    set_icon(world, target, "vim_3");
    tell(world, action.client, Span::Notice, "фонарик закреплён");
}

#[derive(Clone, Copy)]
struct Ctx {
    client: Entity,
    mob: Entity,
    tool: Entity,
    target: Entity,
}

/// Where the target is: its tile, or its holder's and the hand it is in.
fn place_of(world: &World, ctx: Ctx) -> Option<(TilePos, Option<usize>)> {
    if let Some(&pos) = world.get::<TilePos>(ctx.target) {
        return Some((pos, None));
    }
    let holder = world.get::<CarriedBy>(ctx.target)?.0;
    let pos = *world.get::<TilePos>(holder)?;
    let hand = world
        .get::<Inventory>(holder)
        .and_then(|i| i.hands.iter().position(|&h| h == Some(ctx.target)));
    Some((pos, hand.filter(|_| holder == ctx.mob)))
}

/// The held part is used up.
fn consume(world: &mut World, item: Entity) {
    if world.get_entity(item).is_ok() {
        world.despawn(item);
    }
}

/// The first step: `tool` and `target` become a new assembly of `kind` in the target's hand
/// (or on its tile).
fn start(world: &mut World, ctx: Ctx, kind: &str, medkit: Option<String>) -> bool {
    start_assembly(world, ctx, kind, medkit);
    true
}

/// [`start`], giving the new assembly.
fn start_assembly(
    world: &mut World,
    ctx: Ctx,
    kind: &str,
    medkit: Option<String>,
) -> Option<Entity> {
    let (pos, hand) = place_of(world, ctx)?;
    let tool_name = crate::security::name_of(world, ctx.tool);
    consume(world, ctx.tool);
    consume(world, ctx.target);
    let assembly = crate::construction::spawn_obj(world, kind, pos)?;
    world.flush();
    if let Some(kit) = medkit {
        let (skin, _) = medkit_skin(&kit);
        if let Some(mut a) = world.get_mut::<BotAssembly>(assembly) {
            a.skin = skin.to_owned();
            a.medkit = kit;
        }
        set_icon(world, assembly, &format!("medbot_assembly_{skin}"));
    }
    if let Some(hand) = hand
        && let Some(inventory) = world.get::<Inventory>(ctx.mob).cloned()
        && inventory.hands[hand].is_none()
    {
        world
            .entity_mut(assembly)
            .remove::<TilePos>()
            .insert(CarriedBy(ctx.mob));
        world.get_mut::<Inventory>(ctx.mob).expect("cloned").hands[hand] = Some(assembly);
    }
    tell(
        world,
        ctx.client,
        Span::Notice,
        format!("Вы добавляете {tool_name}."),
    );
    Some(assembly)
}

/// [`start`] where only `consumed` goes (the other part was a stack, already used).
fn start_from(world: &mut World, ctx: Ctx, kind: &str, consumed: Entity) -> bool {
    let Some((pos, hand)) = place_of(
        world,
        Ctx {
            target: consumed,
            ..ctx
        },
    ) else {
        return true;
    };
    consume(world, consumed);
    let Some(assembly) = crate::construction::spawn_obj(world, kind, pos) else {
        return true;
    };
    world.flush();
    if let Some(hand) = hand
        && let Some(inventory) = world.get::<Inventory>(ctx.mob).cloned()
        && inventory.hands[hand].is_none()
    {
        world
            .entity_mut(assembly)
            .remove::<TilePos>()
            .insert(CarriedBy(ctx.mob));
        world.get_mut::<Inventory>(ctx.mob).expect("cloned").hands[hand] = Some(assembly);
    }
    tell(
        world,
        ctx.client,
        Span::Notice,
        "Вы вооружаете каркас робота.",
    );
    true
}

/// An assembly dropped by a dying bot keeps its name (`created_name = name`).
pub fn set_name(world: &mut World, assembly: Entity, name: &str) {
    world.flush();
    if let Some(mut a) = world.get_mut::<BotAssembly>(assembly) {
        a.created_name = name.to_owned();
    }
}

fn set_icon(world: &mut World, e: Entity, state: &str) {
    let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(AIBOTS, state))
    else {
        return;
    };
    if let Some(mut look) = world.get_mut::<Appearance>(e) {
        look.icon_state = id;
    }
}

fn overlay(world: &mut World, e: Entity, state: &str, on: bool) {
    let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(AIBOTS, state))
    else {
        return;
    };
    if let Some(mut look) = world.get_mut::<Appearance>(e) {
        look.overlays.retain(|o| o.icon_state != id);
        if on {
            look.overlays.push(Overlay::new(id));
        }
    }
}

fn set_step(world: &mut World, e: Entity, step: u8) {
    if let Some(mut a) = world.get_mut::<BotAssembly>(e) {
        a.step = step;
    }
}

/// A secbot assembly at `step` with its overlays (the dying secbot's drop).
pub fn set_secbot_step(world: &mut World, assembly: Entity, step: u8, name: &str) {
    world.flush();
    set_step(world, assembly, step);
    if let Some(mut a) = world.get_mut::<BotAssembly>(assembly) {
        a.created_name = name.to_owned();
    }
    overlay(world, assembly, "hs_hole", step >= 2);
}

/// A part added: it is used up, the assembly moves on.
fn add_part(world: &mut World, ctx: Ctx, step: u8) -> bool {
    let tool_name = crate::security::name_of(world, ctx.tool);
    consume(world, ctx.tool);
    set_step(world, ctx.target, step);
    tell(
        world,
        ctx.client,
        Span::Notice,
        format!("Вы добавляете {tool_name}."),
    );
    true
}

/// A part comes back off onto the assembly's tile.
fn drop_part(world: &mut World, ctx: Ctx, part: &str) {
    if let Some((pos, _)) = place_of(world, ctx) {
        crate::construction::spawn_obj(world, part, pos);
    }
}

/// The finished bot where the assembly was, named after it.
fn finish(world: &mut World, ctx: Ctx, bot_path: &str, assembly: &BotAssembly) -> bool {
    let Some((pos, _)) = place_of(world, ctx) else {
        return true;
    };
    consume(world, ctx.tool);
    build_bot(world, ctx, pos, bot_path, assembly);
    true
}

/// The assembly becomes the bot at `pos` (the last part already used up).
fn build_bot(
    world: &mut World,
    ctx: Ctx,
    pos: TilePos,
    bot_path: &str,
    assembly: &BotAssembly,
) -> Option<Entity> {
    consume(world, ctx.target);
    let bot = crate::construction::spawn_obj(world, bot_path, pos)?;
    // The basic mob and its bot attach through queued commands.
    world.flush();
    world
        .entity_mut(bot)
        .insert(Name::new(assembly.created_name.clone()));
    if let Some(mut b) = world.get_mut::<Bot>(bot) {
        b.robot_arm = assembly.robot_arm.clone();
        if bot_path.ends_with("/medbot") {
            let (skin, healer) = medkit_skin(&assembly.medkit);
            b.skin = skin.to_owned();
            b.healer = healer;
            b.medkit = assembly.medkit.clone();
        }
    }
    if bot_path == super::repair::REPAIRBOT {
        super::repair::set_toolbox(world, bot, &assembly.toolbox, assembly.toolbox_color);
    }
    super::refresh_look(world, bot);
    tell(world, ctx.client, Span::Notice, "Бип-буп!");
    Some(bot)
}

fn tool_kind(world: &World, item: Entity) -> Option<ToolKind> {
    crate::tools::tool_of(world, item).map(|t| t.0)
}

/// `use_tool(src, user, 0)` of a welder: lit, nothing spent.
fn welder_ready(world: &mut World, ctx: Ctx) -> bool {
    if crate::tools::tool_usable(world, ctx.tool, 0, 0.0) {
        return true;
    }
    let text = crate::tools::unusable_message(world, ctx.tool, 0);
    tell(world, ctx.client, Span::Warning, text);
    false
}

fn medbot_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    match a.step {
        1 if is_under(tool, HEALTH_ANALYZER) => {
            add_part(world, ctx, 2);
            overlay(world, ctx.target, "medbot_assembly_analyzer", true);
            true
        }
        2 if is_under(tool, PROX) => finish(world, ctx, "/mob/living/basic/bot/medbot", a),
        _ => false,
    }
}

fn firebot_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    match a.step {
        1 if is_under(tool, RED_HARDHAT) => {
            add_part(world, ctx, 2);
            set_icon(world, ctx.target, "firebot_helmet");
            true
        }
        2 if is_under(tool, PROX) => finish(world, ctx, "/mob/living/basic/bot/firebot", a),
        _ => false,
    }
}

fn secbot_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    let kind = tool_kind(world, ctx.tool);
    match (a.step, kind) {
        (1, Some(ToolKind::Welder)) => {
            if welder_ready(world, ctx) {
                set_step(world, ctx.target, 2);
                overlay(world, ctx.target, "hs_hole", true);
                tell(world, ctx.client, Span::Notice, "Вы прорезаете отверстие!");
            }
            true
        }
        (1, Some(ToolKind::Screwdriver)) => {
            drop_part(world, ctx, SIGNALER);
            drop_part(world, ctx, SEC_HELMET);
            consume(world, ctx.target);
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы отсоединяете сигнализатор от шлема.",
            );
            true
        }
        (2, _) if is_under(tool, PROX) => {
            add_part(world, ctx, 3);
            overlay(world, ctx.target, "hs_eye", true);
            true
        }
        (2, Some(ToolKind::Welder)) => {
            if welder_ready(world, ctx) {
                set_step(world, ctx.target, 1);
                overlay(world, ctx.target, "hs_hole", false);
                tell(world, ctx.client, Span::Notice, "Вы заваривате отверстие!");
            }
            true
        }
        (3, _) if is_arm(tool) => {
            if let Some(mut asm) = world.get_mut::<BotAssembly>(ctx.target) {
                asm.robot_arm = tool.to_owned();
            }
            add_part(world, ctx, 4);
            overlay(world, ctx.target, "hs_arm", true);
            true
        }
        (3, Some(ToolKind::Screwdriver)) => {
            drop_part(world, ctx, PROX);
            set_step(world, ctx.target, 2);
            overlay(world, ctx.target, "hs_eye", false);
            true
        }
        (4, _) if is_under(tool, SEC_BATON) => {
            finish(world, ctx, "/mob/living/basic/bot/secbot", a)
        }
        (4, Some(ToolKind::Wrench)) => {
            set_step(world, ctx.target, 5);
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы настраиваете слоты для дополнительного оружия.",
            );
            true
        }
        (4, _) if is_under(tool, TOY_SWORD) && a.swords == 0 => {
            if a.toy_swords < 3 {
                add_sword(world, ctx, true);
                true
            } else {
                finish(world, ctx, "/mob/living/basic/bot/secbot/grievous/toy", a)
            }
        }
        (5, Some(ToolKind::Screwdriver)) => {
            // tg resets `swordamt` before dropping them, losing the swords.
            for _ in 0..a.swords {
                drop_part(world, ctx, SABER);
            }
            if let Some(mut asm) = world.get_mut::<BotAssembly>(ctx.target) {
                asm.swords = 0;
            }
            set_step(world, ctx.target, 4);
            set_icon(world, ctx.target, "helmet_signaler");
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы откручиваете энергетические мечи.",
            );
            true
        }
        (5, _) if is_under(tool, SABER) => {
            if a.swords < 3 {
                add_sword(world, ctx, false);
                true
            } else {
                finish(world, ctx, "/mob/living/basic/bot/secbot/grievous", a)
            }
        }
        (4, Some(ToolKind::Screwdriver)) => {
            drop_part(world, ctx, &a.robot_arm);
            set_step(world, ctx.target, 3);
            overlay(world, ctx.target, "hs_arm", false);
            // The glue of the toy swords snaps (tg resets the count first and drops none).
            for _ in 0..a.toy_swords {
                drop_part(world, ctx, TOY_SWORD);
            }
            if a.toy_swords > 0 {
                if let Some(mut asm) = world.get_mut::<BotAssembly>(ctx.target) {
                    asm.toy_swords = 0;
                }
                set_icon(world, ctx.target, "helmet_signaler");
            }
            true
        }
        _ => false,
    }
}

/// A sword bolted (or a toy one glued) onto an arm slot.
fn add_sword(world: &mut World, ctx: Ctx, toy: bool) {
    consume(world, ctx.tool);
    if let Some(mut asm) = world.get_mut::<BotAssembly>(ctx.target) {
        asm.created_name = "General Beepsky".to_owned();
        if toy {
            asm.toy_swords += 1;
        } else {
            asm.swords += 1;
        }
    }
    set_icon(world, ctx.target, "grievous_assembly");
    let text = if toy {
        "Вы приклеиваете игрушечный меч к слоту руки."
    } else {
        "Вы прикручиваете энергетический меч к слоту руки."
    };
    tell(world, ctx.client, Span::Notice, text);
}

/// `/obj/item/bot_assembly/ed209/item_interaction`.
fn ed209_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    let kind = tool_kind(world, ctx.tool);
    match (a.step, kind) {
        (1 | 2, _) if LEGS.iter().any(|l| is_under(tool, l)) => {
            let next = a.step + 1;
            add_part(world, ctx, next);
            set_icon(
                world,
                ctx.target,
                if next == 2 { "ed209_leg" } else { "ed209_legs" },
            );
            true
        }
        (3, _) if is_under(tool, VEST) => {
            add_part(world, ctx, 4);
            set_icon(world, ctx.target, "ed209_shell");
            true
        }
        (4, Some(ToolKind::Welder)) => {
            if welder_ready(world, ctx) {
                set_step(world, ctx.target, 5);
                tell(
                    world,
                    ctx.client,
                    Span::Notice,
                    "Вы привариваете жилет к каркасу.",
                );
            }
            true
        }
        (5, _) if is_under(tool, SEC_HELMET) => {
            add_part(world, ctx, 6);
            set_icon(world, ctx.target, "ed209_hat");
            true
        }
        (6, _) if is_under(tool, PROX) => {
            add_part(world, ctx, 7);
            set_icon(world, ctx.target, "ed209_prox");
            true
        }
        (7, _) if is_under(tool, CABLE) => {
            if crate::tools::stack_amount(world, ctx.tool) < 1 {
                tell(
                    world,
                    ctx.client,
                    Span::Warning,
                    "Нужен кусок кабеля, чтобы подключить ED-209!",
                );
                return true;
            }
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы начинаете подключать проводку...",
            );
            crate::tools::do_after(
                world,
                crate::tools::Actor {
                    client: ctx.client,
                    mob: ctx.mob,
                    item: Some(ctx.tool),
                },
                ctx.target,
                ED209_STEP_DS,
                0,
                crate::construction::Job::Bot(super::BotUserJob::WireEd209),
            );
            true
        }
        (8, _) if is_under(tool, DISABLER) => {
            add_part(world, ctx, 9);
            set_icon(world, ctx.target, "ed209_taser");
            true
        }
        (9, Some(ToolKind::Screwdriver)) => {
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы начинаете закреплять оружие на каркасе...",
            );
            crate::tools::do_after(
                world,
                crate::tools::Actor {
                    client: ctx.client,
                    mob: ctx.mob,
                    item: Some(ctx.tool),
                },
                ctx.target,
                ED209_STEP_DS,
                0,
                crate::construction::Job::Bot(super::BotUserJob::FinishEd209),
            );
            true
        }
        _ => false,
    }
}

/// End of the ED-209's timed steps, rechecked: the assembly at the same step, the tool in hand.
pub fn complete_ed209(
    world: &mut World,
    mob: Entity,
    action: &crate::tools::DoAfter,
    job: super::BotUserJob,
) {
    let target = action.target;
    let Some(a) = world.get::<BotAssembly>(target).cloned() else {
        return;
    };
    let Some(tool) = action.item.filter(|&i| {
        world
            .get::<Inventory>(mob)
            .is_some_and(|inv| inv.active_item() == Some(i))
    }) else {
        return;
    };
    let ctx = Ctx {
        client: action.client,
        mob,
        tool,
        target,
    };
    match job {
        super::BotUserJob::WireEd209 => {
            if a.step != 7 || !crate::tools::use_stack(world, tool, 1) {
                return;
            }
            set_step(world, target, 8);
            tell(world, ctx.client, Span::Notice, "Вы подключаете проводку.");
        }
        super::BotUserJob::FinishEd209 => {
            if a.step != 9 || tool_kind(world, tool) != Some(ToolKind::Screwdriver) {
                return;
            }
            // The screwdriver stays: only the assembly goes.
            let ctx = Ctx {
                tool: target,
                ..ctx
            };
            finish(world, ctx, "/mob/living/basic/bot/secbot/ed209", &a);
            tell(world, ctx.client, Span::Notice, "Вы завершаете ED-209.");
        }
        super::BotUserJob::SecureVimLight => complete_vim(world, mob, action),
        super::BotUserJob::PipeHygienebot
        | super::BotUserJob::AttachKnife
        | super::BotUserJob::PlaceHat => {}
    }
}

/// `/obj/item/bot_assembly/honkbot/item_interaction`.
fn honkbot_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    match a.step {
        1 if is_under(tool, PROX) => {
            add_part(world, ctx, 2);
            set_icon(world, ctx.target, "honkbot_proxy");
            true
        }
        2 if is_under(tool, BIKEHORN) => {
            let done = finish(world, ctx, "/mob/living/basic/bot/secbot/honkbot", a);
            if let Some(&pos) = world.get::<TilePos>(ctx.mob) {
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(pos, "sound/machines/ping.ogg", 50.0, true),
                );
            }
            done
        }
        _ => false,
    }
}

/// The toolbox's sound of a step (`use_tool(volume)`).
fn tool_sound(world: &mut World, ctx: Ctx, sound: &str, volume: f32) {
    if let Some((pos, _)) = place_of(world, ctx) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, sound, volume, true),
        );
    }
}

/// `/obj/item/bot_assembly/hygienebot/item_interaction`.
fn hygienebot_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    match (a.step, tool_kind(world, ctx.tool)) {
        (1, Some(ToolKind::Welder)) => {
            if welder_ready(world, ctx) {
                tool_sound(world, ctx, WELDER_SOUND, 40.0);
                set_step(world, ctx.target, 2);
                tell(
                    world,
                    ctx.client,
                    Span::Notice,
                    "Вы прорезаете отверстие для воды!",
                );
            }
            true
        }
        (1, Some(ToolKind::Wrench)) => {
            let Some((pos, _)) = place_of(world, ctx) else {
                return true;
            };
            tool_sound(world, ctx, WRENCH_SOUND, 40.0);
            consume(world, ctx.target);
            crate::construction::spawn_stack(world, IRON, pos, 2);
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы разбираете сборку гигиенобота.",
            );
            true
        }
        (2, _) if is_under(tool, PROX) => add_part(world, ctx, 3),
        (2, Some(ToolKind::Welder)) => {
            if welder_ready(world, ctx) {
                tool_sound(world, ctx, WELDER_SOUND, 30.0);
                set_step(world, ctx.target, 1);
                tell(
                    world,
                    ctx.client,
                    Span::Notice,
                    "Вы завариваете отверстие для воды!",
                );
            }
            true
        }
        (3, Some(ToolKind::Screwdriver)) => {
            drop_part(world, ctx, PROX);
            set_step(world, ctx.target, 2);
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы отсоединяете датчик приближения.",
            );
            true
        }
        (3, _) if is_under(tool, DUCTS) => {
            if crate::tools::stack_amount(world, ctx.tool) < 1 {
                tell(
                    world,
                    ctx.client,
                    Span::Warning,
                    "Нужна одна труба, чтобы закончить сборку!",
                );
                return true;
            }
            tell(
                world,
                ctx.client,
                Span::Notice,
                "Вы начинаете подключать трубы...",
            );
            // A held assembly has no tile: the action is on the user (who must keep still).
            let on = if world.get::<TilePos>(ctx.target).is_some() {
                ctx.target
            } else {
                ctx.mob
            };
            crate::tools::do_after(
                world,
                crate::tools::Actor {
                    client: ctx.client,
                    mob: ctx.mob,
                    item: Some(ctx.tool),
                },
                on,
                HYGIENEBOT_PIPE_DS,
                0,
                crate::construction::Job::Bot(super::BotUserJob::PipeHygienebot),
            );
            true
        }
        _ => false,
    }
}

/// End of the hygienebot's duct step, rechecked: the assembly still at it, a duct in hand.
// tg's `!do_after(...) && D.use(1)` never spends the duct; it is used up here.
pub fn complete_hygienebot(world: &mut World, mob: Entity, action: &crate::tools::DoAfter) {
    let held: Vec<Entity> = world
        .get::<Inventory>(mob)
        .map(|inv| inv.hands.iter().flatten().copied().collect())
        .unwrap_or_default();
    let Some(target) = std::iter::once(action.target).chain(held).find(|&e| {
        is_under(&path(world, e), HYGIENEBOT_ASSEMBLY)
            && world.get::<BotAssembly>(e).is_some_and(|a| a.step == 3)
    }) else {
        return;
    };
    let Some(tool) = action.item.filter(|&i| {
        world
            .get::<Inventory>(mob)
            .is_some_and(|inv| inv.active_item() == Some(i))
    }) else {
        return;
    };
    if !is_under(&path(world, tool), DUCTS) {
        return;
    }
    let ctx = Ctx {
        client: action.client,
        mob,
        tool,
        target,
    };
    let (Some(a), Some((pos, _))) = (
        world.get::<BotAssembly>(target).cloned(),
        place_of(world, ctx),
    ) else {
        return;
    };
    if !crate::tools::use_stack(world, tool, 1) {
        return;
    }
    tell(world, ctx.client, Span::Notice, "Вы подключаете трубы.");
    build_bot(world, ctx, pos, "/mob/living/basic/bot/hygienebot", &a);
}

/// `toolbox/tool_act` with a proximity sensor: an empty toolbox of the allowed kinds becomes
/// the repairbot chassis in its color, in the toolbox's hand.
fn repairbot_start(world: &mut World, ctx: Ctx, toolbox: &str) -> bool {
    if toolbox != TOOLBOX && !REPAIRBOT_TOOLBOXES.iter().any(|t| is_under(toolbox, t)) {
        return true;
    }
    let empty = world
        .get::<crate::storage::Stored>(ctx.target)
        .is_none_or(|s| s.items().is_empty());
    if !empty {
        crate::balloon::balloon_alert(world, ctx.mob, ctx.target, "не пуст!");
        return true;
    }
    // `toolbox_colors[type] || "#445eb3"`: the exact type.
    let color = match toolbox.strip_prefix(TOOLBOX) {
        Some("/electrical") => [0xb7, 0x79, 0x31, 0xff],
        Some("/artistic") => [0x37, 0x87, 0x52, 0xff],
        Some("/crafter") => [0x9d, 0x32, 0x82, 0xff],
        Some("/syndicate") => [0x3d, 0x3d, 0x3d, 0xff],
        _ => super::repair::TOOLBOX_COLOR,
    };
    let Some(assembly) = start_assembly(world, ctx, REPAIRBOT_ASSEMBLY, None) else {
        return true;
    };
    if let Some(mut a) = world.get_mut::<BotAssembly>(assembly) {
        a.toolbox = toolbox.to_owned();
        a.toolbox_color = color;
    }
    if let Some(mut look) = world.get_mut::<Appearance>(assembly) {
        look.color = Some(color);
    }
    reset_color_overlay(world, assembly, "repairbot_base_sensor");
    true
}

/// `update_overlays` of the repairbot chassis: `RESET_COLOR` parts over the colored box.
fn reset_color_overlay(world: &mut World, e: Entity, state: &str) {
    let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(AIBOTS, state))
    else {
        return;
    };
    if let Some(mut look) = world.get_mut::<Appearance>(e) {
        look.overlays.retain(|o| o.icon_state != id);
        look.overlays.push(Overlay {
            color: Some([0xff; 4]),
            ..Overlay::new(id)
        });
    }
}

/// `/obj/item/bot_assembly/repairbot/item_interaction`.
fn repairbot_step(world: &mut World, ctx: Ctx, a: &BotAssembly, tool: &str) -> bool {
    match a.step {
        1 if is_arm(tool) => {
            add_part(world, ctx, 2);
            reset_color_overlay(world, ctx.target, "repairbot_base_arms");
            tell(world, ctx.client, Span::Notice, "Бип-буп!");
            true
        }
        2 if is_under(tool, CONVEYOR) => {
            let Some((pos, _)) = place_of(world, ctx) else {
                return true;
            };
            if !crate::tools::use_stack(world, ctx.tool, 1) {
                return true;
            }
            build_bot(world, ctx, pos, super::repair::REPAIRBOT, a);
            true
        }
        _ => false,
    }
}

/// The assembly's pen name: what it was called before.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
struct Renamed {
    original: String,
}

/// On a rename prompt: the assembly, and whether the name itself is asked.
#[derive(Component, Clone, Copy, Debug)]
struct RenameAsk {
    assembly: Entity,
    naming: bool,
}

/// The pen's prompts answered, after their sleep: the assembly is still in reach.
fn rename_answers(
    world: &mut World,
    mut cursor: Local<bevy::ecs::message::MessageCursor<ss13_tgui::prompt::PromptAnswered>>,
) {
    use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, ask_world};
    let answered: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<bevy::ecs::message::Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, mob, answer) in answered {
        let Some(RenameAsk { assembly, naming }) = world.get::<RenameAsk>(prompt).copied() else {
            continue;
        };
        if world.get::<BotAssembly>(assembly).is_none()
            || !crate::storage::in_reach(world, mob, assembly)
        {
            continue;
        }
        let current = crate::examine::name_of(world, assembly);
        match (naming, answer) {
            (false, Some(PromptAnswer::Item(0))) => {
                let prompt = ask_world(
                    world,
                    Ask::new(
                        client,
                        mob,
                        "Object Name",
                        format!("What do you want to name {current}?"),
                        PromptKind::Text {
                            default: current,
                            max_length: MAX_NAME_LEN,
                            multiline: false,
                        },
                    ),
                );
                world.entity_mut(prompt).insert(RenameAsk {
                    assembly,
                    naming: true,
                });
            }
            (false, Some(PromptAnswer::Item(1))) => {
                // `rename_reset`: `created_name = initial(created_name)`.
                if let Some(old) = world.get::<Renamed>(assembly).cloned() {
                    set_shown_name(world, assembly, &old.original);
                    world.entity_mut(assembly).remove::<Renamed>();
                }
                let initial = default_name(&path(world, assembly)).to_owned();
                if let Some(mut a) = world.get_mut::<BotAssembly>(assembly) {
                    a.created_name = initial;
                }
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!("You have successfully reset {current}'s name."),
                );
            }
            (true, Some(PromptAnswer::Text(text))) => {
                let input = crate::records::console::sanitize(&text, MAX_NAME_LEN as usize);
                if input.is_empty() || input == current {
                    tell(
                        world,
                        client,
                        Span::Notice,
                        format!("You changed {current} to... well... {current}."),
                    );
                    continue;
                }
                let original = world
                    .get::<Renamed>(assembly)
                    .map_or_else(|| current.clone(), |r| r.original.clone());
                world.entity_mut(assembly).insert(Renamed { original });
                // `nameformat`: the bot will take this name.
                if let Some(mut a) = world.get_mut::<BotAssembly>(assembly) {
                    a.created_name = input.clone();
                }
                set_shown_name(world, assembly, &input);
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!("You have successfully renamed the {current} to {input}."),
                );
            }
            _ => {}
        }
    }
}

/// The atom's shown name, its description kept.
fn set_shown_name(world: &mut World, e: Entity, name: &str) {
    let desc = world
        .get::<ss13_mapload::DmName>(e)
        .map(|n| n.desc.clone())
        .unwrap_or_default();
    world.entity_mut(e).insert(ss13_mapload::DmName {
        name: name.to_owned(),
        desc,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn medkits_give_their_skins_and_healing() {
        assert_eq!(medkit_skin("/obj/item/storage/medkit/fire").0, "burn");
        assert_eq!(
            medkit_skin("/obj/item/storage/medkit/toxin").1,
            Healer::Type(DamageType::Tox)
        );
        assert_eq!(
            medkit_skin("/obj/item/storage/medkit/advanced"),
            ("adv", Healer::All)
        );
        assert_eq!(medkit_skin("/obj/item/storage/medkit/regular").0, "generic");
        // `tactical_lite` is not under `tactical`.
        assert_eq!(
            medkit_skin("/obj/item/storage/medkit/tactical_lite").0,
            "bezerk"
        );
    }
}
