//! Stack items' own behaviour (server), after tg `/obj/item/stack` (`stacks/stack.dm`), rods
//! (`rods.dm`), iron and glass sheets and shards (`sheets/sheet_types.dm`, `sheets/glass.dm`),
//! tiles (`tiles/tile_types.dm`, `tile_reskinning.dm`) and wall fillings (`wall_filling.dm`).
//! Amounts, merging by hand and use: [`crate::tools::use_stack`], [`crate::construction`];
//! crafting menus: [`crate::stack_recipes`]; mineral sheets: [`crate::sheets`].
//!
//! - The weight follows the amount (`update_weight`/`get_weight_from_size`): `full_w_class - 2`
//!   up to a third of `max_amount`, `- 1` up to two thirds, `full_w_class` above (at least
//!   tiny); the sprite too unless `novariants` (`<state>`, `<state>_2`, `<state>_3`), rods show
//!   `rods-<n>` up to five, cable coils `coil1`/`coil2` below three.
//! - A stack put on a tile other than by a throw in flight (dropped, stepped, landed, spawned)
//!   merges into the first stack of its kind there; a pulled one takes the others in instead
//!   (`Moved` -> `merge_with_loc(merge_into_ourselves = pulledby)`); one put into a storage
//!   merges into a stack of its kind there, cut so the storage stays within its weight limits
//!   (`merge_without_del`).
//! - A stack thrown at a stack of its kind takes it in (`hitby`).
//! - Right click on a stack with the active hand empty (on the floor or in the other hand): how
//!   many to take, that many into the hands (`attack_hand_secondary`, `split_n_take`).
//! - A lit welder on iron makes two rods (right click: four iron tiles), on two rods an iron sheet
//!   (right click: one rod into two tiles), on a wall filling two sheets of what it was made from,
//!   on a shard its glass sheet (`welder_act`, `welder_act_secondary`); the new stack goes into
//!   the inactive hand.
//! - A light replacer used on glass or a shard takes it in, as the other way round.
//! - A rod on glass makes reinforced glass, on plasma glass reinforced plasma glass; five lengths
//!   of cable on glass make a wired glass tile; cloth wrapped around a shard (3.5 s, 7 s for the
//!   plasma and titanium ones) makes a shiv (`item_interaction`).
//! - A tile or wall filling with reskin types used in hand: a radial of them, the whole stack
//!   becomes the pick; a tile with rotate dirs: a radial of the dirs its turf is laid with; both:
//!   "Reskin" / "Rotate" first (`attack_self`, `tile_reskin`, `tile_rotate`).
//! - Heat resistant rods on lava build a lava catwalk (`/turf/open/lava/item_interaction`).
// shortcut: the shiv does not take the shard's materials (`set_custom_materials`, with the
// material system).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmItem, DmStack, DmWeight};
use ss13_shared::chat::Span;
use ss13_shared::{Dir, TilePos};
use ss13_tgui::prompt::{
    Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, RadialChoice, ask_world,
};
use ss13_tgui::server::UiSystems;
use ss13_world::{Moved, Relocated, SpatialIndex, WorldSystems};

use crate::construction::{Job, Manufactured, can_merge, merge_into};
use crate::inventory::Inventory;
use crate::obj_damage::is_under;
use crate::sound::{PlaySound, playsound};
use crate::storage::StoredIn;
use crate::throw::Thrown;
use crate::tools::{Actor, Stack, ToolKind, do_after, stack_amount, tell, tool_of, use_stack};

const RODS: &str = "/obj/item/stack/rods";
const LAVA_RODS: &str = "/obj/item/stack/rods/lava";
const IRON: &str = "/obj/item/stack/sheet/iron";
const IRON_TILE: &str = "/obj/item/stack/tile/iron";
const TILE: &str = "/obj/item/stack/tile";
const GLASS: &str = "/obj/item/stack/sheet/glass";
const RGLASS: &str = "/obj/item/stack/sheet/rglass";
const PLASMA_GLASS: &str = "/obj/item/stack/sheet/plasmaglass";
const PLASMA_RGLASS: &str = "/obj/item/stack/sheet/plasmarglass";
const CABLE: &str = "/obj/item/stack/cable_coil";
/// `/obj/item/stack/light_w`: wired glass.
const WIRED_GLASS: &str = "/obj/item/stack/light_w";
const CLOTH: &str = "/obj/item/stack/sheet/cloth";
const WALL_FILLING: &str = "/obj/item/stack/wall_filling";
const SHARD: &str = "/obj/item/shard";
const LAVA: &str = "/turf/open/lava";
const LAVA_CATWALK: &str = "/obj/structure/lattice/catwalk/lava";
const WELDER_SOUND: &str = "sound/items/tools/welder.ogg";
/// `COMBAT_MESSAGE_RANGE`: the `vision_distance` of the welding messages.
const COMBAT_MESSAGE_RANGE: u32 = 3;
const WEIGHT_CLASS_TINY: u8 = 1;
/// Stacks with variants whose sprite another rule picks.
const OWN_ICON_STATE: [&str; 2] = [
    "/obj/item/stack/medical/mesh",
    "/obj/item/stack/license_plates/filled",
];

/// A shard (most specific first): its `weld_material`, `shiv_type` and `craft_time`
/// (deciseconds).
const SHARDS: [(&str, &str, &str, f32); 4] = [
    (
        "/obj/item/shard/plasma",
        PLASMA_GLASS,
        "/obj/item/knife/shiv/plasma",
        70.0,
    ),
    (
        "/obj/item/shard/titanium",
        "/obj/item/stack/sheet/titaniumglass",
        "/obj/item/knife/shiv/titanium",
        70.0,
    ),
    (
        "/obj/item/shard/plastitanium",
        "/obj/item/stack/sheet/plastitaniumglass",
        "/obj/item/knife/shiv/plastitanium",
        70.0,
    ),
    (SHARD, GLASS, "/obj/item/knife/shiv", 35.0),
];

/// The timed actions of this module ([`Job::Stack`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackItemJob {
    /// Wrapping the cloth in hand around this shard.
    Shiv(Entity),
}

/// On a prompt: the stack a right click splits.
#[derive(Component, Clone, Copy, Debug)]
struct SplitAsk(Entity);

/// On a radial: the tile or wall filling it is for, and what it asks.
#[derive(Component, Clone, Debug)]
struct SkinAsk {
    stack: Entity,
    kind: SkinKind,
}

#[derive(Clone, Debug)]
enum SkinKind {
    /// "Reskin" or "Rotate".
    Mode,
    Reskin(Vec<String>),
    Rotate(Vec<Dir>),
}

pub struct StacksPlugin;

impl Plugin for StacksPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // Before the crafting menu (`stack_recipes`, 3239): a tile's own `attack_self`.
        app.add_click_handler(ClickPhase::AttackSelf, 3223, |w, c| {
            attack_self(w, c.client, c.mob, c.target)
        });
        app.add_click_handler(ClickPhase::OtherHand, 1363, |w, c| {
            c.held.is_some_and(|h| {
                item_interaction(w, c.client, c.mob, h, c.target, c.modifiers.right)
            })
        });
        app.add_click_handler(ClickPhase::HeldOnTarget, 3443, |w, c| {
            c.held.is_some_and(|h| {
                lava_catwalk(w, c.client, h, c.target)
                    || item_interaction(w, c.client, c.mob, h, c.target, c.modifiers.right)
            })
        });
        app.add_click_handler(ClickPhase::EmptyHand, 3443, |w, c| {
            c.modifiers.right && split_prompt(w, c.client, c.mob, c.target)
        });
        app.add_systems(
            Update,
            (
                (refresh_stacks, floor_merges, storage_merges).after(WorldSystems::Movement),
                answers
                    .in_set(UiSystems::Handle)
                    .after(PromptSystems::Answer),
            ),
        );
    }
}

fn path_of(world: &World, e: Entity) -> Option<&str> {
    world.get::<DmItem>(e).map(|i| i.path.as_str())
}

fn stack_under(world: &World, e: Entity, root: &str) -> bool {
    world.get::<Stack>(e).is_some() && path_of(world, e).is_some_and(|p| is_under(p, root))
}

/// tg `get_weight_from_size`.
pub fn weight_from_size(amount: u32, max_amount: u32, full_w_class: u8) -> u8 {
    let (amount, max) = (f64::from(amount), f64::from(max_amount));
    let less = if amount <= max / 3.0 {
        2
    } else if amount <= max * 2.0 / 3.0 {
        1
    } else {
        0
    };
    full_w_class
        .saturating_sub(less)
        .max(WEIGHT_CLASS_TINY)
        .min(full_w_class)
}

/// The sprite state of a stack of `amount` (`update_icon_state`); `None` keeps it.
pub fn variant_state(
    path: &str,
    base: &str,
    amount: u32,
    max_amount: u32,
    novariants: bool,
) -> Option<String> {
    // `/obj/item/stack/rods/update_icon_state`.
    if is_under(path, RODS) {
        return Some(if amount <= 5 {
            format!("{base}-{amount}")
        } else {
            base.to_owned()
        });
    }
    // Their own `update_icon_state`: regenerative meshes show open or closed, filled license
    // plates a random plate.
    if novariants || OWN_ICON_STATE.iter().any(|root| is_under(path, root)) {
        return None;
    }
    // `/obj/item/stack/cable_coil/update_icon_state`: `coil1`, `coil2`, then `coil`.
    if is_under(path, CABLE) {
        return Some(if amount < 3 {
            format!("{base}{amount}")
        } else {
            base.to_owned()
        });
    }
    let (n, max) = (f64::from(amount), f64::from(max_amount));
    Some(if n <= max / 3.0 {
        base.to_owned()
    } else if n <= max * 2.0 / 3.0 {
        format!("{base}_2")
    } else {
        format!("{base}_3")
    })
}

/// `update_weight` and `update_appearance` of every stack whose amount changed (or that was
/// just made). Cost: only the changed stacks, a few per tick.
fn refresh_stacks(changed: Query<Entity, Changed<Stack>>, mut commands: Commands) {
    for e in &changed {
        commands.queue(move |world: &mut World| refresh(world, e));
    }
}

fn refresh(world: &mut World, e: Entity) {
    let (Some(stack), Some(dm), Some(path), Some(atom)) = (
        world.get::<Stack>(e).copied(),
        world.get::<DmStack>(e),
        path_of(world, e),
        world.get::<DmAtom>(e),
    ) else {
        return;
    };
    let max = dm.max_amount.max(1);
    let full = u8::try_from(dm.full_w_class).unwrap_or(u8::MAX);
    let state = variant_state(path, &atom.icon_state, stack.amount, max, dm.novariants);
    if full > 0 {
        let w_class = weight_from_size(stack.amount, max, full);
        if let Some(mut weight) = world.get_mut::<DmWeight>(e) {
            if weight.w_class != w_class {
                weight.w_class = w_class;
            }
        } else {
            world.entity_mut(e).insert(DmWeight { w_class });
        }
    }
    if let Some(state) = state {
        crate::obj_damage::set_icon_state(world, e, &state);
    }
}

/// `Moved` -> `merge_with_loc`: stacks that came to a tile by a step, a relocation, a landing
/// or a spawn. Cost: per arrival of a stack, one look at its tile.
fn floor_merges(
    spawned: Query<Entity, (Added<Stack>, With<TilePos>)>,
    mut relocated: MessageReader<Relocated>,
    mut moved: MessageReader<Moved>,
    mut landed: RemovedComponents<Thrown>,
    stacks: Query<(), (With<Stack>, With<TilePos>, Without<Thrown>)>,
    pulled: Query<(), With<crate::pull::PulledBy>>,
    mut commands: Commands,
) {
    let mut arrived: Vec<Entity> = spawned
        .iter()
        .chain(relocated.read().map(|r| r.entity))
        .chain(moved.read().map(|m| m.entity))
        .chain(landed.read())
        .filter(|&e| stacks.contains(e))
        .collect();
    arrived.sort_unstable();
    arrived.dedup();
    for stack in arrived {
        let ourselves = pulled.contains(stack);
        commands.queue(move |world: &mut World| merge_with_loc(world, stack, ourselves));
    }
}

/// `Moved` into a container -> `merge_with_loc` there. Cost: per stack put into a storage.
fn storage_merges(
    stored: Query<(Entity, &StoredIn), (Changed<StoredIn>, With<Stack>)>,
    mut commands: Commands,
) {
    for (stack, &StoredIn(container)) in &stored {
        commands.queue(move |world: &mut World| merge_in_storage(world, stack, container));
    }
}

/// A stack's weight now: from its amount when the type has a `full_w_class`.
fn live_weight(world: &World, e: Entity) -> u8 {
    match (world.get::<Stack>(e), world.get::<DmStack>(e)) {
        (Some(stack), Some(dm)) if dm.full_w_class > 0 => weight_from_size(
            stack.amount,
            dm.max_amount.max(1),
            u8::try_from(dm.full_w_class).unwrap_or(u8::MAX),
        ),
        _ => world.get::<DmWeight>(e).map_or(0, |w| w.w_class),
    }
}

/// `merge_with_loc` inside a storage: into the first stack of its kind there, no more than
/// keeps the storage within its limits (`merge_without_del`'s `atom_storage` check).
pub fn merge_in_storage(world: &mut World, stack: Entity, container: Entity) {
    if world.get::<StoredIn>(stack).map(|s| s.0) != Some(container) {
        return;
    }
    let Some(limits) = world.get::<crate::storage::Storage>(container).copied() else {
        return;
    };
    let others: Vec<Entity> = world
        .get::<crate::storage::Stored>(container)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    for other in others {
        if other == stack || world.get::<Stack>(other).is_none() || !can_merge(world, stack, other)
        {
            continue;
        }
        let Some(dm) = world.get::<DmStack>(other) else {
            continue;
        };
        let (max, full) = (dm.max_amount.max(1), dm.full_w_class);
        let have = stack_amount(world, other);
        if have >= max {
            continue;
        }
        let mine = stack_amount(world, stack);
        let mut transfer = mine.min(max - have);
        if full > 0 {
            let full = u8::try_from(full).unwrap_or(u8::MAX);
            let total: u32 = world
                .get::<crate::storage::Stored>(container)
                .map(|s| {
                    s.items()
                        .iter()
                        .map(|&e| u32::from(live_weight(world, e)))
                        .sum()
                })
                .unwrap_or(0);
            transfer = storage_transfer(
                (have, mine, transfer, max, full),
                (limits.max_specific_storage, limits.max_total_storage, total),
            );
        }
        if transfer == 0 {
            continue;
        }
        if world.get::<Manufactured>(stack).is_none() {
            world.entity_mut(other).remove::<Manufactured>();
        }
        use_stack(world, stack, transfer);
        if let Some(mut s) = world.get_mut::<Stack>(other) {
            s.amount += transfer;
        }
        return;
    }
}

/// `merge_without_del`'s storage check: `transfer` from a stack of `mine` into one of `have`
/// (both in the storage, `max_amount`, `full_w_class`) cut to the nearest third of the target
/// that keeps the storage's `max_specific_storage` and `max_total_storage` (holding `total`).
pub fn storage_transfer(
    (have, mine, transfer, max, full): (u32, u32, u32, u32, u8),
    (max_specific, max_total, total): (u8, u32, u32),
) -> u32 {
    let weight = |n: u32| i64::from(weight_from_size(n, max, full));
    let cur_size = weight(have);
    let new_size = weight(have + transfer);
    // Both stacks share the storage: the source's own size changes too.
    let real_cur = cur_size + weight(mine);
    let real_new = new_size
        + if mine > transfer {
            weight(mine - transfer)
        } else {
            0
        };
    if new_size <= cur_size {
        return transfer;
    }
    let size_limit = (new_size - i64::from(max_specific))
        .max(i64::from(total) + real_new - real_cur - i64::from(max_total));
    if size_limit <= 0 {
        return transfer;
    }
    let third = i64::from(max / 3);
    if third == 0 {
        return 0;
    }
    let sum = i64::from(have + transfer);
    let to_threshold = sum - sum % third;
    (to_threshold - third * (size_limit - 1) - i64::from(have)).clamp(0, i64::from(transfer)) as u32
}

/// tg `merge_with_loc`: into the first stack of its kind on the tile that takes some; pulled
/// (`merge_into_ourselves`), the others into it until it is full.
pub fn merge_with_loc(world: &mut World, stack: Entity, into_ourselves: bool) {
    let Some(&pos) = world.get::<TilePos>(stack) else {
        return;
    };
    let others: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .filter(|&e| e != stack && world.get::<Thrown>(e).is_none())
        .filter(|&e| world.get::<Stack>(e).is_some())
        .collect();
    for other in others {
        if world.get_entity(stack).is_err() {
            return;
        }
        if world.get_entity(other).is_err() || !can_merge(world, stack, other) {
            continue;
        }
        let full = |world: &World, e: Entity| {
            stack_amount(world, e) >= world.get::<DmStack>(e).map_or(50, |s| s.max_amount)
        };
        if into_ourselves {
            if full(world, stack) {
                return;
            }
            merge_into(world, other, stack);
            if world.get_entity(other).is_ok() {
                return;
            }
        } else {
            if full(world, other) {
                continue;
            }
            merge_into(world, stack, other);
            return;
        }
    }
}

/// `examine` of iron (`sheet/iron/examine`), tiles and wall fillings.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    let (Some(dm), Some(item)) = (world.get::<DmStack>(target), world.get::<DmItem>(target)) else {
        return;
    };
    if is_under(&item.path, IRON) {
        for line in [
            "Правый клик по полу, чтобы построить:",
            "- Незакреплённую балку",
            "- Раму компьютера или машины (с платой)",
        ] {
            lines.push((Span::Notice, line.to_owned()));
        }
    }
    let tile = is_under(&item.path, TILE);
    if !tile && !is_under(&item.path, WALL_FILLING) {
        return;
    }
    if !dm.tile_reskin_types.is_empty()
        || !dm.tile_rotate_dirs.is_empty()
        || !dm.wall_reskin_types.is_empty()
    {
        lines.push((
            Span::Notice,
            "Используйте в руке, чтобы выбрать нужный вид.".to_owned(),
        ));
    }
    // `ceil(MAX_LIVING_HEALTH / throwforce)`: throws to crit a human.
    if item.throwforce > 0.0 {
        let throws = (100.0 / item.throwforce).ceil() as u32;
        let value = match throws {
            1..=3 => "превосходное",
            4..=6 => "отличное",
            7..=9 => "хорошее",
            10..=12 => "вполне приличное",
            13..=15 => "посредственное",
            _ => return,
        };
        lines.push((
            Span::Notice,
            format!("Из этого выйдет {value} метательное оружие."),
        ));
    }
}

/// `/obj/item/stack/hitby`: a stack hit by a thrown stack of its kind merges into it. True when
/// `hit` was such a stack.
pub fn hitby(world: &mut World, item: Entity, hit: Entity) -> bool {
    if world.get::<Stack>(hit).is_none() || !can_merge(world, hit, item) {
        return false;
    }
    merge_into(world, hit, item);
    true
}

/// `attack_hand_secondary`: how many to take out. True when `stack` is one.
pub fn split_prompt(world: &mut World, client: Entity, mob: Entity, stack: Entity) -> bool {
    if world.get::<Stack>(stack).is_none() || world.get::<DmStack>(stack).is_none() {
        return false;
    }
    let max = stack_amount(world, stack);
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Разделение стопки",
            "Сколько листов вы хотите взять из стопки?",
            PromptKind::Number {
                default: 0.0,
                min: 0.0,
                max: f64::from(max),
                round: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(SplitAsk(stack));
    true
}

/// tg `split_n_take`: `amount` of `stack` as a new stack in the hands (`put_in_hands`), else on
/// the floor under the user.
pub fn split_n_take(world: &mut World, mob: Entity, stack: Entity, amount: u32) -> Option<Entity> {
    if amount == 0 || stack_amount(world, stack) < amount {
        return None;
    }
    let path = path_of(world, stack)?.to_owned();
    let manufactured = world.get::<Manufactured>(stack).is_some();
    let new = new_stack(world, mob, &path, amount, Hands::Any)?;
    // `copy_evidences`: the split keeps the seal.
    if manufactured {
        world.entity_mut(new).insert(Manufactured);
    }
    use_stack(world, stack, amount);
    Some(new)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hands {
    /// `put_in_hands`: the active hand first.
    Any,
    /// `put_in_inactive_hand`.
    Inactive,
}

/// A new `amount` stack of `path` under `mob`, into its hands when one is free.
fn new_stack(
    world: &mut World,
    mob: Entity,
    path: &str,
    amount: u32,
    hands: Hands,
) -> Option<Entity> {
    let pos = *world.get::<TilePos>(mob)?;
    let new = crate::construction::spawn_detached(world, path)?;
    world.entity_mut(new).insert(Stack { amount });
    crate::storage::take_out(world, new, pos);
    if let Some(inventory) = world.get::<Inventory>(mob).cloned() {
        let other = 1 - inventory.active;
        let order: &[usize] = match hands {
            Hands::Any => &[inventory.active, other],
            Hands::Inactive => &[other],
        };
        if let Some(&hand) = order.iter().find(|&&h| inventory.hands[h].is_none()) {
            crate::inventory::pick_up(world, mob, new, hand);
        }
    }
    Some(new)
}

/// The item used on a stack or shard (in the other hand or on the floor). True when handled.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
    right: bool,
) -> bool {
    if tool_of(world, held).map(|t| t.0) == Some(ToolKind::Welder) {
        return welder_act(world, client, mob, held, target, right);
    }
    if right {
        return false;
    }
    // `sheet/glass/item_interaction`, `shard/item_interaction`: a light replacer takes them in.
    if (stack_under(world, target, GLASS) || shard_of(world, target).is_some())
        && crate::power::lighting::refill_from(world, client, target, held)
    {
        return true;
    }
    let glass = stack_under(world, target, GLASS);
    let plasma_glass = stack_under(world, target, PLASMA_GLASS);
    if (glass || plasma_glass) && stack_under(world, held, RODS) {
        let made = if glass { RGLASS } else { PLASMA_RGLASS };
        reinforce(world, client, mob, held, target, made);
        return true;
    }
    if glass && stack_under(world, held, CABLE) {
        if stack_amount(world, held) < 5 || stack_amount(world, target) < 1 {
            tell(
                world,
                client,
                Span::Warning,
                "Нужно пять отрезков кабеля и один лист стекла, чтобы сделать проводное стекло!",
            );
            return true;
        }
        let Some(&pos) = world.get::<TilePos>(mob) else {
            return true;
        };
        use_stack(world, held, 5);
        use_stack(world, target, 1);
        tell(
            world,
            client,
            Span::Notice,
            "Вы присоединяете провод к стеклу.",
        );
        crate::construction::spawn_stack(world, WIRED_GLASS, pos, 1);
        return true;
    }
    if let Some(shard) = shard_of(world, target)
        && stack_under(world, held, CLOTH)
    {
        tell(
            world,
            client,
            Span::Notice,
            "Вы начинаете обматывать осколок тканью...",
        );
        // In hand the shard moves with its holder: the timer follows the holder instead.
        let on = if world.get::<TilePos>(target).is_some() {
            target
        } else {
            mob
        };
        let actor = Actor {
            client,
            mob,
            item: Some(held),
        };
        do_after(
            world,
            actor,
            on,
            shard.3,
            0,
            Job::Stack(StackItemJob::Shiv(target)),
        );
        return true;
    }
    false
}

/// `/obj/item/stack/sheet/glass/item_interaction`, `plasmaglass/item_interaction` with rods:
/// one of each makes one reinforced sheet, into the hands if the glass ran out there.
fn reinforce(
    world: &mut World,
    client: Entity,
    mob: Entity,
    rods: Entity,
    glass: Entity,
    made: &str,
) {
    if stack_amount(world, rods) < 1 || stack_amount(world, glass) < 1 {
        let text = if made == RGLASS {
            "Нужен один стержень и один лист стекла, чтобы сделать укреплённое стекло!"
        } else {
            "Нужен один стержень и один лист плазменного стекла, чтобы сделать укреплённое \
             плазменное стекло!"
        };
        tell(world, client, Span::Warning, text);
        return;
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let replace = world
        .get::<Inventory>(mob)
        .is_some_and(|inv| inv.hands[1 - inv.active] == Some(glass));
    let Some(new) = crate::construction::spawn_stack(world, made, pos, 1) else {
        return;
    };
    use_stack(world, rods, 1);
    use_stack(world, glass, 1);
    if replace && world.get_entity(glass).is_err() && world.get_entity(new).is_ok() {
        crate::assemblies::server::to_hands(world, mob, new);
    }
}

fn shard_of(world: &World, e: Entity) -> Option<(&'static str, &'static str, &'static str, f32)> {
    let path = path_of(world, e)?;
    SHARDS.iter().find(|s| is_under(path, s.0)).copied()
}

/// tg `use_tool(delay = 0)` of a welder: lit (any fuel), the flash, the sound. False (with the
/// warning) when it is off.
fn weld_now(world: &mut World, client: Entity, mob: Entity, welder: Entity, volume: f32) -> bool {
    if !crate::tools::tool_usable(world, welder, 0, 0.0) {
        let text = crate::tools::unusable_message(world, welder, 0);
        tell(world, client, Span::Warning, text);
        return false;
    }
    crate::tools::welder_flash(world, mob);
    if let Some(&pos) = world.get::<TilePos>(mob) {
        playsound(world, PlaySound::new(pos, WELDER_SOUND, volume, true));
    }
    true
}

/// The welding message to the others around (`ignored_mobs = user`).
fn shaped(world: &mut World, mob: Entity, what: &str, welder: Entity) {
    let user = crate::examine::name_of(world, mob);
    let tool = crate::examine::name_of(world, welder);
    let text = format!("{user} делает {what} с помощью {tool}.");
    crate::medical::visible_range(world, mob, "", &text, Span::Notice, COMBAT_MESSAGE_RANGE);
}

/// `welder_act`/`welder_act_secondary` of iron, rods, wall fillings and shards.
fn welder_act(
    world: &mut World,
    client: Entity,
    mob: Entity,
    welder: Entity,
    target: Entity,
    right: bool,
) -> bool {
    if stack_under(world, target, IRON) {
        if !weld_now(world, client, mob, welder, 40.0) {
            return true;
        }
        let (path, amount, what) = if right {
            (IRON_TILE, 4, "напольную плитку из железа")
        } else {
            (RODS, 2, "стержни из железа")
        };
        shaped(world, mob, what, welder);
        // `use(1)` before `put_in_inactive_hand`: a last sheet there leaves the hand free.
        use_stack(world, target, 1);
        new_stack(world, mob, path, amount, Hands::Inactive);
        return true;
    }
    if stack_under(world, target, RODS) {
        if !right && stack_amount(world, target) < 2 {
            crate::balloon::balloon_alert(world, mob, target, "недостаточно стержней!");
            return true;
        }
        if !weld_now(world, client, mob, welder, 40.0) {
            return true;
        }
        let (path, amount, used, what) = if right {
            (IRON_TILE, 2, 1, "напольную плитку из стержней")
        } else {
            (IRON, 1, 2, "лист железа из стержней")
        };
        shaped(world, mob, what, welder);
        use_stack(world, target, used);
        new_stack(world, mob, path, amount, Hands::Inactive);
        return true;
    }
    if right {
        return false;
    }
    if stack_under(world, target, WALL_FILLING) {
        let made_from = world
            .get::<DmStack>(target)
            .map(|s| s.made_from.clone())
            .unwrap_or_default();
        if made_from.is_empty() {
            tell(world, client, Span::Warning, "Это не переплавить!");
            return true;
        }
        if !weld_now(world, client, mob, welder, 40.0) {
            return true;
        }
        let holding = world
            .get::<Inventory>(mob)
            .is_some_and(|inv| inv.hands.contains(&Some(target)));
        let Some(&pos) = world.get::<TilePos>(mob) else {
            return true;
        };
        let Some(new) = crate::construction::spawn_stack(world, &made_from, pos, 2) else {
            return true;
        };
        let name = crate::examine::name_of(world, new);
        let user = crate::examine::name_of(world, mob);
        let tool = crate::examine::name_of(world, welder);
        crate::medical::visible(
            world,
            mob,
            &format!("Вы переплавляете заполнитель в {name} с помощью {tool}."),
            &format!("{user} переплавляет заполнитель в {name} с помощью {tool}."),
            Span::Notice,
        );
        use_stack(world, target, 1);
        if holding && world.get_entity(target).is_err() && world.get_entity(new).is_ok() {
            crate::assemblies::server::to_hands(world, mob, new);
        }
        return true;
    }
    if let Some((_, sheet, _, _)) = shard_of(world, target) {
        if !weld_now(world, client, mob, welder, 50.0) {
            return true;
        }
        let Some(&pos) = world.get::<TilePos>(mob) else {
            return true;
        };
        world.despawn(target);
        if let Some(new) = crate::construction::spawn_stack(world, sheet, pos, 1) {
            let name = crate::examine::name_of(world, new);
            tell(
                world,
                client,
                Span::Notice,
                format!("Вы расплавляете осколок в {name}."),
            );
        }
        return true;
    }
    false
}

/// [`Job::Stack`] done.
pub fn complete(world: &mut World, mob: Entity, action: &crate::tools::DoAfter, job: StackItemJob) {
    match job {
        StackItemJob::Shiv(shard) => {
            let (Some((_, _, shiv, _)), Some(cloth)) = (shard_of(world, shard), action.item) else {
                return;
            };
            if !stack_under(world, cloth, CLOTH) || !use_stack(world, cloth, 1) {
                return;
            }
            world.despawn(shard);
            let Some(new) = crate::construction::spawn_detached(world, shiv) else {
                return;
            };
            tell(
                world,
                action.client,
                Span::Notice,
                "Вы обматываете осколок тканью и получаете самодельное оружие.",
            );
            crate::assemblies::server::to_hands(world, mob, new);
        }
    }
}

/// `/turf/open/lava/item_interaction` with heat resistant rods. True when handled.
fn lava_catwalk(world: &mut World, client: Entity, held: Entity, turf: Entity) -> bool {
    let on_lava = world.get::<ss13_mapload::Turf>(turf).is_some()
        && crate::construction::path_of(world, turf).is_some_and(|p| is_under(&p, LAVA));
    if !on_lava || !stack_under(world, held, LAVA_RODS) {
        return false;
    }
    let Some(&pos) = world.get::<TilePos>(turf) else {
        return false;
    };
    let built = world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .any(|&e| {
            crate::construction::path_of(world, e).is_some_and(|p| is_under(&p, LAVA_CATWALK))
        });
    if built {
        tell(world, client, Span::Warning, "Здесь уже есть решётка!");
        return true;
    }
    if !use_stack(world, held, 1) {
        tell(
            world,
            client,
            Span::Warning,
            "Нужен один стержень, чтобы собрать жаропрочную решётку.",
        );
        return true;
    }
    tell(world, client, Span::Notice, "Вы собираете решётку.");
    playsound(
        world,
        PlaySound::new(pos, crate::construction::GENHIT_SOUND, 50.0, true),
    );
    crate::construction::spawn_obj(world, LAVA_CATWALK, pos);
    true
}

/// `/obj/item/stack/tile/attack_self`, `/obj/item/stack/wall_filling/attack_self`. True when
/// the stack has something to pick.
fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    let Some(dm) = world.get::<DmStack>(item) else {
        return false;
    };
    let reskins = if dm.wall_reskin_types.is_empty() {
        dm.tile_reskin_types.clone()
    } else {
        dm.wall_reskin_types.clone()
    };
    let dirs: Vec<Dir> = dm
        .tile_rotate_dirs
        .iter()
        .filter_map(|&d| u8::try_from(d).ok().and_then(Dir::from_bits))
        .collect();
    let kind = match (reskins.is_empty(), dirs.is_empty()) {
        (true, true) => return false,
        (false, false) => SkinKind::Mode,
        (false, true) => SkinKind::Reskin(reskins),
        (true, false) => SkinKind::Rotate(dirs),
    };
    show_skins(world, client, mob, item, kind);
    true
}

fn show_skins(world: &mut World, client: Entity, mob: Entity, stack: Entity, kind: SkinKind) {
    let choices: Vec<RadialChoice> = match &kind {
        SkinKind::Mode => [
            ("Сменить вид", "radial_reskin"),
            ("Повернуть", "radial_rotate"),
        ]
        .into_iter()
        .map(|(name, state)| RadialChoice {
            name: name.to_owned(),
            icon: crate::radial::radial_icon(world, state),
        })
        .collect(),
        SkinKind::Reskin(types) => types
            .iter()
            .map(|path| RadialChoice {
                name: crate::machine_frame::type_name(world, path),
                icon: proto_icon(world, path),
            })
            .collect(),
        SkinKind::Rotate(dirs) => {
            let turf = world
                .get::<DmStack>(stack)
                .map(|s| s.turf_type.clone())
                .unwrap_or_default();
            let icon = proto_icon(world, &turf);
            dirs.iter()
                .map(|&d| RadialChoice {
                    name: dir_name(d).to_owned(),
                    icon,
                })
                .collect()
        }
    };
    let title = crate::examine::name_of(world, stack);
    if let Some(prompt) = crate::radial::show(
        world,
        crate::radial::RadialMenu {
            client,
            actor: mob,
            anchor: stack,
            title,
            choices,
            require_near: true,
        },
    ) {
        world.entity_mut(prompt).insert(SkinAsk { stack, kind });
    }
}

/// The sprite a type starts with (`image(initial(icon), initial(icon_state))`).
pub(crate) fn proto_icon(world: &World, path: &str) -> Option<ss13_shared::IconStateId> {
    let atom = world
        .get_resource::<ss13_proto::Prototypes>()?
        .get(path)?
        .get::<DmAtom>()?
        .clone();
    crate::radial::icon_of(world, &atom.icon, &atom.icon_state)
}

/// `dir2text`.
fn dir_name(dir: Dir) -> &'static str {
    match dir {
        Dir::North => "север",
        Dir::South => "юг",
        Dir::East => "восток",
        Dir::West => "запад",
        Dir::NorthEast => "северо-восток",
        Dir::NorthWest => "северо-запад",
        Dir::SouthEast => "юго-восток",
        Dir::SouthWest => "юго-запад",
    }
}

/// The split amounts and the radial picks, checked again at the moment of effect.
fn answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answered: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, mob, answer) in answered {
        if let Some(SplitAsk(stack)) = world.get::<SplitAsk>(prompt).copied() {
            let Some(PromptAnswer::Number(n)) = answer else {
                continue;
            };
            // `!stackmaterial || !can_perform_action(src, FORBID_TELEKINESIS_REACH)`.
            let n = n.max(0.0) as u32;
            if n == 0
                || world.get_entity(stack).is_err()
                || !crate::radial::can_still_use(world, mob, stack)
            {
                continue;
            }
            if split_n_take(world, mob, stack, n).is_some() {
                tell(
                    world,
                    client,
                    Span::Notice,
                    format!("Вы берёте из стопки {n} шт."),
                );
            }
            continue;
        }
        let Some(ask) = world.get::<SkinAsk>(prompt).cloned() else {
            continue;
        };
        let Some(PromptAnswer::Item(i)) = answer else {
            continue;
        };
        if world.get_entity(ask.stack).is_err()
            || !crate::radial::can_still_use(world, mob, ask.stack)
        {
            continue;
        }
        match ask.kind {
            SkinKind::Mode => {
                let Some(dm) = world.get::<DmStack>(ask.stack) else {
                    continue;
                };
                let kind = if i == 0 {
                    SkinKind::Reskin(dm.tile_reskin_types.clone())
                } else {
                    SkinKind::Rotate(
                        dm.tile_rotate_dirs
                            .iter()
                            .filter_map(|&d| u8::try_from(d).ok().and_then(Dir::from_bits))
                            .collect(),
                    )
                };
                // The answered menu is still alive: the next one on the same stack must not
                // read as a second click closing it.
                world
                    .entity_mut(prompt)
                    .remove::<crate::radial::RadialGuard>();
                show_skins(world, client, mob, ask.stack, kind);
            }
            SkinKind::Reskin(types) => {
                if let Some(choice) = types.get(i) {
                    reskin(world, mob, ask.stack, choice);
                }
            }
            SkinKind::Rotate(dirs) => {
                if let (Some(&dir), Some(mut dm)) =
                    (dirs.get(i), world.get_mut::<DmStack>(ask.stack))
                {
                    dm.turf_dir = i32::from(dir as u8);
                }
            }
        }
    }
}

/// `tile_reskin`: the whole stack as `choice`, into the active hand.
fn reskin(world: &mut World, mob: Entity, stack: Entity, choice: &str) {
    if path_of(world, stack) == Some(choice) {
        return;
    }
    let amount = stack_amount(world, stack);
    if !crate::construction::has_template(world, choice) {
        return;
    }
    world.despawn(stack);
    new_stack(world, mob, choice, amount, Hands::Any);
}

#[cfg(test)]
mod tests {
    use ss13_world::WorldPlugin;

    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, WorldPlugin))
            .add_systems(Update, (refresh_stacks, floor_merges));
        app.world_mut()
            .resource_mut::<SpatialIndex>()
            .create_level(1, 5, 5)
            .unwrap();
        app
    }

    fn iron(world: &mut World, amount: u32, pos: Option<TilePos>) -> Entity {
        let mut e = world.spawn((
            DmItem {
                path: IRON.into(),
                ..default()
            },
            DmAtom {
                icon_state: "sheet-metal".into(),
                ..default()
            },
            DmStack {
                amount: 1,
                max_amount: 50,
                merge_type: IRON.into(),
                full_w_class: 3,
                ..default()
            },
            DmWeight { w_class: 3 },
            Stack { amount },
        ));
        if let Some(pos) = pos {
            e.insert(pos);
        }
        e.id()
    }

    #[test]
    fn stacks_arriving_on_a_tile_merge_into_the_one_there() {
        let mut app = app();
        let at = TilePos::new(2, 2, 1);
        let lying = iron(app.world_mut(), 40, Some(at));
        app.update();
        let carried = iron(app.world_mut(), 20, None);
        app.update();
        assert_eq!(app.world().get::<Stack>(lying).unwrap().amount, 40);
        // Dropped (given a tile back): into the one lying there, up to its max.
        app.world_mut().entity_mut(carried).insert(at);
        app.update();
        // The weights follow on the next tick (the merge lands after this tick's check).
        app.update();
        let world = app.world();
        assert_eq!(world.get::<Stack>(lying).unwrap().amount, 50);
        assert_eq!(world.get::<Stack>(carried).unwrap().amount, 10);
        assert_eq!(world.get::<DmWeight>(lying).unwrap().w_class, 3);
        assert_eq!(world.get::<DmWeight>(carried).unwrap().w_class, 1);
    }

    #[test]
    fn a_pulled_stack_takes_the_others_in() {
        let mut app = app();
        let world = app.world_mut();
        let at = TilePos::new(3, 3, 1);
        let a = iron(world, 5, Some(at));
        let b = iron(world, 7, Some(at));
        merge_with_loc(world, a, true);
        assert_eq!(world.get::<Stack>(a).unwrap().amount, 12);
        assert!(world.get_entity(b).is_err());
        let c = iron(world, 3, Some(at));
        merge_with_loc(world, c, false);
        assert_eq!(world.get::<Stack>(a).unwrap().amount, 15);
        assert!(world.get_entity(c).is_err());
    }

    #[test]
    fn weight_steps_by_thirds_and_never_below_tiny() {
        assert_eq!(weight_from_size(1, 50, 3), 1);
        assert_eq!(weight_from_size(16, 50, 3), 1);
        assert_eq!(weight_from_size(17, 50, 3), 2);
        assert_eq!(weight_from_size(33, 50, 3), 2);
        assert_eq!(weight_from_size(34, 50, 3), 3);
        assert_eq!(weight_from_size(1, 50, 1), 1);
        assert_eq!(weight_from_size(40, 50, 2), 2);
    }

    #[test]
    fn a_storage_merge_stops_at_its_weight_limits() {
        // 30 sheets into 10 in a storage that takes normal items: all of them; one that takes
        // small items only: up to 32, the last amount still small.
        assert_eq!(storage_transfer((10, 30, 30, 50, 3), (3, 14, 5)), 30);
        assert_eq!(storage_transfer((10, 30, 30, 50, 3), (2, 14, 5)), 22);
        assert_eq!(storage_transfer((20, 5, 5, 50, 3), (3, 4, 4)), 5);
    }

    #[test]
    fn variants_follow_the_amount() {
        let sheet = "/obj/item/stack/sheet/iron";
        assert_eq!(
            variant_state(sheet, "sheet-metal", 10, 50, false).as_deref(),
            Some("sheet-metal")
        );
        assert_eq!(
            variant_state(sheet, "sheet-metal", 20, 50, false).as_deref(),
            Some("sheet-metal_2")
        );
        assert_eq!(
            variant_state(sheet, "sheet-metal", 50, 50, false).as_deref(),
            Some("sheet-metal_3")
        );
        assert_eq!(variant_state(sheet, "tile", 50, 60, true), None);
        assert_eq!(
            variant_state(RODS, "rods", 3, 50, true).as_deref(),
            Some("rods-3")
        );
        assert_eq!(
            variant_state(LAVA_RODS, "lavarods", 30, 30, true).as_deref(),
            Some("lavarods")
        );
    }
}
