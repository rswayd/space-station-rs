//! Mineral walls, ore and the miner's tools (server), after tg `/turf/closed/mineral`
//! (`code/game/turfs/closed/minerals.dm`), `/obj/item/stack/ore` and `/obj/item/gibtonite`
//! (`code/modules/mining/ores_coins.dm`), the mining satchel (`/obj/item/storage/bag/ore`), the
//! ore box (`code/modules/mining/satchel_ore_box.dm`), self-recharging guns
//! (`guns/energy/recharge.dm`) and the proto-kinetic accelerator's projectile
//! (`guns/energy/kinetic_accelerator.dm`).
//!
//! - Digging (`manual_mine`): a `TOOL_MINING` item (pickaxes, drills, the jackhammer) on a
//!   mineral wall, by click or by walking into it with the tool in the active hand (`Bumped`),
//!   is a `use_tool` of `tool_mine_speed` (4 s) × `toolspeed` × the mining skill's speed (from
//!   Journeyman it may scan around the miner, [`journeyman_pulse`]); a weak wall (`weak_turf`)
//!   comes apart by hand in `hand_mine_speed` (15 s). `gets_drilled` drops the wall's
//!   `mineral_amt` of `mineral_type` ore, ends a scan flash on it and scrapes it away to its
//!   floor. Explosions drill
//!   rocks by severity and hardness (`ex_act`), kinetic blasts drill what they hit.
//! - Random walls (`/turf/closed/mineral/random`) roll their ore and veins at round start:
//!   [`super::veins`]. A wall holding a gulag boulder drops it when drilled.
//! - A golem's fists dig any wall in `tool_mine_speed` (`TRAIT_FIST_MINING`); a Hulk tears one
//!   apart in 1.25 times that with a roar on the radio, an adult alien claws one apart in it;
//!   `drill_aoe` drills a wall caught in an area blast by its hardness; a blob drills one with
//!   `prob(50 × hardness)`, acid scrapes one away, a C-4 charge planted on one drills it.
//! - The very strong rock (`/turf/closed/mineral/strong`): only a human master miner digs it,
//!   into 5 adamantine (10%: mythril) and 100 experience; explosions and acid leave it be.
//! - Gibtonite: digging it starts a chain reaction (`explosive_reaction`): a pulse every 0.5 s
//!   for `det_time` (8-10) pulses, then `explosion(1, 3, 5)`; digging it again while active blows
//!   it at once (`explosion(1, 2, 5)`). A mining scanner on it stops the reaction (`defuse`); a
//!   stable deposit is dug out as a gibtonite ore of the quality its remaining pulses give.
//! - Gibtonite ore (`/obj/item/gibtonite`): a mining tool or anything with 10 force, a
//!   projectile, an explosion or the igniter of a rigged assembly holder primes it; 10 s later
//!   it blows by its quality (`explosion(0, 1, 3)`, `(1, 2, 5)`, `(2, 4, 9)`). A mining scanner
//!   or a multitool stops it at the lowest quality. An assembly holder with an igniter rigs to
//!   it; a wrench takes the rig off.
//! - Ore: a lit welder on a stack smelts it into its `refined_type` (`welder_act`; not plasma
//!   ore); a devastating blast destroys it, lighter ones leave it be. Sand, fire, chunk
//!   overlays and thrown ore: [`super::ores`].
//! - The satchel takes only ore (`can_hold`; a boulder is refused with a hint) and scoops the
//!   ore under its carrier after every step (`handle_move`): into an ore box the carrier pulls,
//!   else merged into its stacks or inserted, with a rustle, a balloon and a line to the others
//!   (at most every 2 s) and "bag full!" once when it is full. Ore that comes onto the carrier's
//!   tile (`on_obj_entered`) is picked up too, unless it came from the hands or the satchel.
//! - The ore box takes ore and boulders by hand or a satchel's ore; its `OreBox` window (opened
//!   by examining it in reach, or by hand) lists ore by name and boulders as "Boulders" and
//!   empties it; a crowbar (5 s) pries it apart into 4 planks and its contents.
//! - Self-recharging guns (the PKA): empty unless carried by a mob (the ebow, cyborg and
//!   minebot guns hold their charge); a carried one refills its cell `recharge_time` (1.6 s,
//!   changed by cooldown modkits, `super::modkits`) after it runs low; a kinetic blast that
//!   drills rock reloads it in `recharge_time` times the firer's mining speed if that is
//!   sooner. Kinetic force does a quarter of its damage where the pressure is over 50 kPa.
// shortcut: no gibtonite ore two-handed grip, throw knockdown or admin notices, or the `extra`
// recharge time for several carried PKAs.
// tg resets the reload timer on a drilled rock even when that delays it (and undoes the rapid
// repeater's quick reload); here the sooner reload wins, as the comment there intends.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::mining::GIBTONITE_ITEM;
use ss13_mapload::{DmAtom, DmItem, DmMineral, DmName, DmOre, DmTool, IconIndex};
use ss13_shared::chat::{ChatChannel, Span};
use ss13_shared::{Appearance, TilePos};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems};
use ss13_world::{Bumped, Moved, SpatialIndex, WorldSystems};

use super::{OreBoxData, OreBoxEntry, OreBoxUi, REMOVE_ALL};
use crate::construction::{
    Job, can_merge, merge_into, scrape_away, spawn_obj, spawn_stack, turf_at,
};
use crate::explosions::{Explosion, Severity};
use crate::health::Stat;
use crate::inventory::{ALL_SLOTS, CarriedBy, Inventory};
use crate::obj_damage::is_under;
use crate::sound::{PlaySound, playsound};
use crate::storage::{Stored, StoredIn, can_insert, put_inside, take_out};
use crate::tools::{Actor, DoAfter, Stack, ToolKind, do_after, tell, tool_of, use_tool};

pub const ORE_BOX: &str = "/obj/structure/ore_box";
const ORE_BAG: &str = "/obj/item/storage/bag/ore";
const WOOD: &str = "/obj/item/stack/sheet/mineral/wood";
pub(super) const MINING_SCANNERS: [&str; 2] = [
    "/obj/item/mining_scanner",
    "/obj/item/t_scanner/adv_mining_scanner",
];
const RECHARGE_GUN: &str = "/obj/item/gun/energy/recharge";
const EBOW: &str = "/obj/item/gun/energy/recharge/ebow";
const KINETIC: &str = "/obj/projectile/kinetic";
/// `tool.force >= 10` primes gibtonite ore.
const PRIMING_FORCE: f32 = 10.0;
/// `/obj/item/gibtonite::det_time`, seconds.
const ORE_DET_SECS: f64 = 10.0;
/// `TOOL_MINING`.
const TOOL_MINING: &str = "mining";
/// `/turf/closed/mineral::tool_mine_speed`: the hardness reference.
const BASE_MINE_SPEED: f32 = 40.0;
/// `LAVALAND_EQUIPMENT_EFFECT_PRESSURE`, kPa.
const EQUIPMENT_PRESSURE: f64 = 50.0;
/// The gibtonite chain reaction's pulse.
const PULSE_SECS: f64 = 0.5;
const BREAK_STONE: &str = "sound/effects/break_stone.ogg";
/// `DEFAULT_MESSAGE_RANGE`.
const VIEW_RANGE: u32 = 7;
/// `ORE_BAG_BALOON_COOLDOWN`.
const SATCHEL_BALLOON_SECS: f64 = 2.0;
const BOULDER: &str = "/obj/item/boulder";
const METEOR_IMPACT: &str = "sound/effects/meteorimpact.ogg";
const STRONG_ROCK: &str = "/turf/closed/mineral/strong";
const MYTHRIL: &str = "/obj/item/stack/sheet/mineral/mythril";
const ADAMANTINE: &str = "/obj/item/stack/sheet/mineral/adamantine";
/// `attack_hulk`'s `pick(...)`, said with the radio prefix.
const HULK_ROARS: [&str; 5] = [
    ";RAAAAAAAARGH!",
    ";HNNNNNNNNNGGGGGGH!",
    ";GWAAAAAAAARRRHHH!",
    "NNNNNNNNGGGGGGGGHH!",
    ";AAAAAAARRRGH!",
];

/// A timed mining action ([`crate::construction::Job::Mining`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MiningJob {
    /// A mining tool on a wall (`manual_mine`).
    Dig,
    /// A weak wall by hand (`attack_hand`).
    DigByHand,
    /// A crowbar on an ore box.
    PryOreBox,
    /// A marker beacon by hand ([`super::beacons`]).
    PickUpBeacon,
    /// A marker beacon into a beacon stack.
    CollectBeacon,
    /// A fulton beacon kit unfolding ([`super::fulton`]).
    UnfoldFultonBeacon,
    /// A fulton beacon folding into its kit.
    FoldFultonBeacon,
    /// A fulton pack attaching to a thing.
    Fulton,
    /// The first mining scanner scan of an ore vent ([`super::vents`]).
    ScanVent,
    /// A step of a mining tool on a boulder ([`super::boulders`]).
    CrushBoulder,
    /// A shovel or a mining tool on sand, basalt or snow ([`super::digging`]).
    DigFloor,
    /// A Hulk tearing a wall apart (`attack_hulk`).
    DigHulk,
    /// An alien clawing a wall apart (`attack_alien`).
    DigAlien,
}

/// tg `GIBTONITE_*` stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GibStage {
    Unstruck,
    Active,
    Stable,
    Detonated,
}

/// A gibtonite deposit's state (tg `stage`, `det_time`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Gibtonite {
    pub stage: GibStage,
    pub det_time: i32,
    /// The next pulse of an active deposit.
    pub next_pulse: f64,
}

/// tg `GIBTONITE_QUALITY_*` of a dug-out gibtonite ore.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GibtoniteQuality(pub u8);

/// A primed gibtonite ore (`primed`, `det_timer`): it blows at this game time.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct GibPrimed(pub f64);

/// A self-recharging gun's reload timer (tg `recharge_timerid`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Recharging {
    pub due: Option<f64>,
}

pub(super) struct RocksPlugin;

impl Plugin for RocksPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui::<OreBoxUi>()
            .init_resource::<OreLeftStorage>()
            .add_observer(ore_left_storage)
            .add_systems(ss13_world::MapInit, super::veins::roll_random_ores)
            .add_systems(
                Update,
                (
                    (dig_on_bump, scoop_ore, ore_arrivals, recharge_guns)
                        .chain()
                        .after(WorldSystems::Movement),
                    ore_box_examined,
                    gibtonite_pulses.run_if(any_with_component::<Gibtonite>),
                    primed_ores.run_if(any_with_component::<GibPrimed>),
                    ore_box_acts.in_set(UiSystems::Handle),
                ),
            );
    }
}

fn is_mining_tool(world: &World, item: Entity) -> bool {
    world
        .get::<DmTool>(item)
        .is_some_and(|t| t.behaviour == TOOL_MINING)
}

fn item_path(world: &World, item: Entity) -> Option<&str> {
    world.get::<DmItem>(item).map(|i| i.path.as_str())
}

fn obj_path(world: &World, e: Entity) -> Option<String> {
    crate::construction::path_of(world, e)
}

/// tg `/turf/closed/mineral/item_interaction` and the other mining clicks of a held item: a
/// mining tool or a mining scanner on a wall, ore or a satchel into an ore box, a crowbar on an
/// ore box, a lit welder on ore. True when handled.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    if world.get::<DmMineral>(target).is_some() {
        if let Some(path) = item_path(world, held)
            && MINING_SCANNERS.iter().any(|s| is_under(path, s))
            && world.get::<Gibtonite>(target).is_some()
        {
            defuse(world, target, mob);
            return true;
        }
        if is_mining_tool(world, held) {
            if is_strong(world, target) && !strong_rock_allows(world, client, mob) {
                return true;
            }
            manual_mine(world, actor, target);
            return true;
        }
        return false;
    }
    let target_path = obj_path(world, target).unwrap_or_default();
    // `/obj/item/storage/bag/ore/item_interaction`.
    if is_under(&target_path, ORE_BAG)
        && item_path(world, held).is_some_and(|p| is_under(p, BOULDER))
    {
        let (boulder, bag) = (
            crate::examine::name_of(world, held),
            crate::examine::name_of(world, target),
        );
        tell(
            world,
            client,
            Span::Warning,
            format!(
                "{} не помещается в {bag}. Может, сначала разбить его или найти рудный ящик.",
                ss13_shared::capitalize(&boulder)
            ),
        );
        return true;
    }
    if is_under(&target_path, ORE_BOX) {
        return ore_box_interaction(world, actor, held, target);
    }
    if is_under(&target_path, GIBTONITE_ITEM) {
        return gibtonite_ore_interaction(world, actor, held, target);
    }
    if world.get::<DmOre>(target).is_some()
        && tool_of(world, held).map(|t| t.0) == Some(ToolKind::Welder)
    {
        smelt_with_welder(world, client, held, target);
        return true;
    }
    false
}

/// `manual_mine`: a `use_tool` of the wall's `tool_mine_speed`.
fn manual_mine(world: &mut World, actor: Actor, wall: Entity) {
    let Some(speed) = world.get::<DmMineral>(wall).map(|m| m.tool_mine_speed) else {
        return;
    };
    if world.get::<DoAfter>(actor.mob).is_some() {
        return;
    }
    if let Some(tool) = actor.item {
        journeyman_pulse(world, actor.mob, tool);
    }
    // `use_tool`'s `TOOL_MINING` skill modifier.
    let speed = speed * mining_speed(world, actor.mob);
    use_tool(world, actor, wall, speed, 0, Job::Mining(MiningJob::Dig));
}

/// `TRAIT_FIST_MINING`: a golem's arms dig like a pickaxe.
// shortcut: by species (golems have golem arms); bodypart traits are not modelled.
pub fn fist_mining(world: &World, mob: Entity) -> bool {
    crate::species::species_of(world, mob) == crate::species::SpeciesId::Golem
}

/// tg `/turf/closed/mineral/attack_hand`: weak walls come apart by hand in `hand_mine_speed`,
/// any wall under mining fists in `tool_mine_speed`. True when handled.
pub fn attack_hand(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    let Some(m) = world.get::<DmMineral>(target).cloned() else {
        return false;
    };
    let mining_arms = fist_mining(world, mob);
    if !m.weak_turf && !mining_arms {
        return false;
    }
    if world.get::<DoAfter>(mob).is_some() {
        return true;
    }
    let actor = Actor {
        client,
        mob,
        item: None,
    };
    let base = if mining_arms {
        m.tool_mine_speed
    } else {
        m.hand_mine_speed
    };
    let speed = base * mining_speed(world, mob);
    crate::balloon::balloon_alert(world, mob, target, "вытаскиваем куски...");
    do_after(
        world,
        actor,
        target,
        speed,
        0,
        Job::Mining(MiningJob::DigByHand),
    );
    true
}

/// tg `/turf/closed/mineral/attack_hulk`: torn apart in `tool_mine_speed × 1.25`. True when
/// `target` is a mineral wall.
pub fn attack_hulk(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    let Some(speed) = world.get::<DmMineral>(target).map(|m| m.tool_mine_speed) else {
        return false;
    };
    if world.get::<DoAfter>(mob).is_none() {
        let actor = Actor {
            client,
            mob,
            item: None,
        };
        do_after(
            world,
            actor,
            target,
            speed * 1.25,
            0,
            Job::Mining(MiningJob::DigHulk),
        );
    }
    true
}

/// tg `/turf/closed/mineral/attack_alien`: clawed apart in `tool_mine_speed`. True when
/// `target` is a mineral wall.
pub fn attack_alien(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    let Some(speed) = world.get::<DmMineral>(target).map(|m| m.tool_mine_speed) else {
        return false;
    };
    if world.get::<DoAfter>(mob).is_some() {
        return true;
    }
    crate::balloon::balloon_alert(world, mob, target, "копаем...");
    if let Some(&pos) = world.get::<TilePos>(target) {
        playsound(world, PlaySound::new(pos, BREAK_STONE, 50.0, true));
    }
    let actor = Actor {
        client,
        mob,
        item: None,
    };
    do_after(
        world,
        actor,
        target,
        speed,
        0,
        Job::Mining(MiningJob::DigAlien),
    );
    true
}

/// tg `drill_aoe`: a wall caught in an area blast (the mech's kinetic accelerator, a crusher
/// trophy) is drilled unless it is harder than the base rock and the roll fails; walls with
/// ore or a boulder always go.
pub fn drill_aoe(world: &mut World, pos: TilePos, user: Option<Entity>, exp_multiplier: f32) {
    let Some(wall) = turf_at(world, pos) else {
        return;
    };
    let Some(m) = world.get::<DmMineral>(wall).cloned() else {
        return;
    };
    let speed_change = f64::from(BASE_MINE_SPEED / m.tool_mine_speed.max(1.0));
    let always = speed_change >= 1.0
        || !m.mineral_type.is_empty()
        || world.get::<super::veins::WallBoulder>(wall).is_some();
    let chance = 100.0 * (1.0 - (1.0 - speed_change.sqrt()) * 1.5);
    if always
        || world
            .get_resource_mut::<crate::combat::CombatRng>()
            .is_some_and(|mut rng| rng.chance(chance as f32))
    {
        if let Some(user) = user
            && exp_multiplier > 0.0
        {
            crate::skills::mining_experience(world, user, wall, exp_multiplier);
        }
        gets_drilled(world, pos, user);
    }
}

/// tg `/turf/closed/mineral/Bumped`: walking into a wall with a mining tool in the active hand
/// digs it.
fn dig_on_bump(world: &mut World, mut cursor: Local<MessageCursor<Bumped>>) {
    let bumps: Vec<Bumped> = cursor
        .read(world.resource::<Messages<Bumped>>())
        .copied()
        .collect();
    for bump in bumps {
        if world.get::<DmMineral>(bump.obstacle).is_none() {
            continue;
        }
        let Some(held) = world
            .get::<Inventory>(bump.entity)
            .and_then(Inventory::active_item)
        else {
            continue;
        };
        let Some(client) = world
            .get::<crate::server::PlayerMob>(bump.entity)
            .map(|p| p.client)
        else {
            continue;
        };
        if is_mining_tool(world, held) && world.get::<DoAfter>(bump.entity).is_none() {
            let actor = Actor {
                client,
                mob: bump.entity,
                item: Some(held),
            };
            manual_mine(world, actor, bump.obstacle);
        }
    }
}

/// The end of a [`MiningJob`].
pub fn complete(world: &mut World, mob: Entity, action: &DoAfter, job: MiningJob) {
    let target = action.target;
    match job {
        MiningJob::Dig | MiningJob::DigByHand => {
            // `if(!ismineralturf(src))`: someone else got it first.
            if world.get::<DmMineral>(target).is_some() {
                // `manual_mine` drills with `exp_multiplier = 1`, `attack_hand` with none.
                if job == MiningJob::Dig {
                    crate::skills::mining_experience(world, mob, target, 1.0);
                }
                gets_drilled(world, action.target_pos, Some(mob));
            }
        }
        MiningJob::PryOreBox => {
            let is_box = obj_path(world, target).is_some_and(|p| is_under(&p, ORE_BOX));
            if !is_box {
                return;
            }
            let (user, name) = (
                crate::examine::name_of(world, mob),
                crate::examine::name_of(world, target),
            );
            let chat = crate::pull::visible_message(
                world,
                action.target_pos,
                ChatChannel::Local,
                (Span::Notice, format!("{user} разламывает {name}.")),
                &[(mob, Span::Notice, format!("Вы разламываете {name}."))],
            );
            for message in chat {
                world.write_message(message);
            }
            deconstruct_ore_box(world, target);
        }
        MiningJob::PickUpBeacon | MiningJob::CollectBeacon => {
            super::beacons::complete(world, mob, action, job);
        }
        MiningJob::UnfoldFultonBeacon | MiningJob::FoldFultonBeacon | MiningJob::Fulton => {
            super::fulton::complete(world, mob, action, job);
        }
        MiningJob::ScanVent => super::vents::complete_scan(world, mob, action),
        MiningJob::CrushBoulder => super::boulders::complete_crush(world, mob, action),
        MiningJob::DigFloor => super::digging::complete(world, mob, action),
        MiningJob::DigHulk => {
            if world.get::<DmMineral>(target).is_none() {
                return;
            }
            playsound(
                world,
                PlaySound::new(action.target_pos, METEOR_IMPACT, 100.0, true),
            );
            let roar = {
                let mut rng = world.resource_mut::<crate::combat::CombatRng>();
                HULK_ROARS[rng.range(0, HULK_ROARS.len() as u32 - 1) as usize]
            };
            world.write_message(ss13_net::server::IntentReceived {
                client: action.client,
                intent: ss13_shared::protocol::ClientIntent::Say(roar.into()),
            });
            gets_drilled(world, action.target_pos, Some(mob));
        }
        MiningJob::DigAlien => {
            if world.get::<DmMineral>(target).is_some() {
                gets_drilled(world, action.target_pos, Some(mob));
            }
        }
    }
}

/// tg `gets_drilled`: the wall's ore drops and it scrapes away to its floor. Gibtonite reacts
/// instead (see the module docs).
pub fn gets_drilled(world: &mut World, pos: TilePos, user: Option<Entity>) {
    let Some(wall) = turf_at(world, pos) else {
        return;
    };
    let Some(mineral) = world.get::<DmMineral>(wall).cloned() else {
        return;
    };
    if let Some(gib) = world.get::<Gibtonite>(wall).copied() {
        match gib.stage {
            GibStage::Unstruck if mineral.mineral_amt >= 1 => {
                playsound(
                    world,
                    PlaySound::new(pos, "sound/effects/hit_on_shattered_glass.ogg", 50.0, true),
                );
                explosive_reaction(world, wall, user);
                return;
            }
            GibStage::Active if mineral.mineral_amt >= 1 => {
                detonate(world, wall, pos, (1, 2, 5));
            }
            GibStage::Stable => {
                let quality = match gib.det_time {
                    ..=0 => 3,
                    1..=2 => 2,
                    _ => 1,
                };
                if let Some(ore) = spawn_obj(world, GIBTONITE_ITEM, pos) {
                    world.entity_mut(ore).insert(GibtoniteQuality(quality));
                    if quality > 1 {
                        set_icon_state(world, ore, &format!("gibtonite_{quality}"));
                    }
                }
            }
            _ => {}
        }
        super::scanners::clear_overlays(world, pos);
        scrape_away(world, pos, false);
        return;
    }
    if is_strong(world, wall) {
        strong_drilled(world, pos, user);
        return;
    }
    let boulder = world
        .get::<super::veins::WallBoulder>(wall)
        .map(|b| b.0.clone());
    super::scanners::clear_overlays(world, pos);
    scrape_away(world, pos, false);
    if !mineral.mineral_type.is_empty() && mineral.mineral_amt > 0 {
        spawn_stack(world, &mineral.mineral_type, pos, mineral.mineral_amt);
    }
    // `spawned_boulder`.
    // shortcut: no `platform_lifespan` (boulders make no lava platforms yet).
    if let Some(boulder) = boulder {
        spawn_obj(world, &boulder, pos);
    }
    playsound(world, PlaySound::new(pos, BREAK_STONE, 50.0, true));
}

fn set_icon_state(world: &mut World, e: Entity, state: &str) {
    let Some(icon) = world.get::<DmAtom>(e).map(|a| a.icon.clone()) else {
        return;
    };
    let id = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(&icon, state));
    if let (Some(id), Some(mut look)) = (id, world.get_mut::<Appearance>(e)) {
        look.icon_state = id;
    }
}

/// tg `explosive_reaction`: the chain reaction starts.
fn explosive_reaction(world: &mut World, wall: Entity, user: Option<Entity>) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(mut gib) = world.get_mut::<Gibtonite>(wall) else {
        return;
    };
    if gib.stage != GibStage::Unstruck {
        return;
    }
    gib.stage = GibStage::Active;
    gib.next_pulse = now;
    world.entity_mut(wall).insert(DmName {
        name: "gibtonite deposit".into(),
        desc: "An active gibtonite reserve. Run!".into(),
    });
    if let Some(&pos) = world.get::<TilePos>(wall) {
        crate::security::show(
            world,
            pos,
            crate::health::COMBAT_MESSAGE_RANGE,
            ChatChannel::Combat,
            (
                Span::Danger,
                "There's gibtonite inside! It's going to explode!".into(),
            ),
            &[],
        );
        info!("gibtonite reaction at {pos:?} triggered by {user:?}");
    }
}

/// tg `defuse`: a mining scanner stops an active deposit.
fn defuse(world: &mut World, wall: Entity, _defuser: Entity) {
    let Some(mut gib) = world.get_mut::<Gibtonite>(wall) else {
        return;
    };
    if gib.stage != GibStage::Active {
        return;
    }
    gib.stage = GibStage::Stable;
    gib.det_time = gib.det_time.max(0);
    let left = gib.det_time;
    world.entity_mut(wall).insert(DmName {
        name: "gibtonite deposit".into(),
        desc: "An inactive gibtonite reserve. The ore can be extracted.".into(),
    });
    if let Some(&pos) = world.get::<TilePos>(wall) {
        crate::security::show(
            world,
            pos,
            crate::health::COMBAT_MESSAGE_RANGE,
            ChatChannel::Info,
            (
                Span::Notice,
                format!(
                    "The chain reaction stopped! The gibtonite had {left} reactions left till the explosion!"
                ),
            ),
            &[],
        );
    }
}

fn detonate(world: &mut World, wall: Entity, pos: TilePos, (dev, heavy, light): (i32, i32, i32)) {
    if let Some(mut gib) = world.get_mut::<Gibtonite>(wall) {
        gib.stage = GibStage::Detonated;
    }
    if let Some(mut m) = world.get_mut::<DmMineral>(wall) {
        m.mineral_amt = 0;
    }
    let mut ex = Explosion::new(dev, heavy, light);
    ex.flame = Some(0.0);
    ex.flash = Some(0.0);
    ex.cause = "gibtonite".into();
    crate::explosions::explosion(world, pos, ex);
}

/// tg `countdown`: one pulse per 0.5 s, the blast when `det_time` runs out.
fn gibtonite_pulses(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut query = world.query::<(Entity, &mut Gibtonite, &TilePos)>();
    let mut due = Vec::new();
    for (e, mut gib, pos) in query.iter_mut(world) {
        if gib.stage != GibStage::Active {
            continue;
        }
        while now >= gib.next_pulse && gib.det_time > 0 {
            gib.det_time -= 1;
            gib.next_pulse += PULSE_SECS;
        }
        if gib.det_time <= 0 && now >= gib.next_pulse {
            due.push((e, *pos));
        }
    }
    for (wall, pos) in due {
        let amount = world.get::<DmMineral>(wall).map_or(0, |m| m.mineral_amt);
        if amount >= 1 {
            detonate(world, wall, pos, (1, 3, 5));
        } else if let Some(mut gib) = world.get_mut::<Gibtonite>(wall) {
            gib.stage = GibStage::Detonated;
        }
    }
}

/// tg `/turf/closed/mineral/ex_act`: harder rocks resist light and heavy blasts. True when the
/// turf of `pos` is a mineral wall.
pub fn ex_act(world: &mut World, pos: TilePos, severity: Severity) -> bool {
    let Some((wall, speed)) =
        turf_at(world, pos).and_then(|t| Some((t, world.get::<DmMineral>(t)?.tool_mine_speed)))
    else {
        return false;
    };
    // `strong/ex_act`: untouched.
    if is_strong(world, wall) {
        return true;
    }
    let hardness = BASE_MINE_SPEED / speed.max(1.0);
    let drilled = match severity {
        Severity::Devastate => true,
        Severity::Heavy => world
            .resource_mut::<crate::combat::CombatRng>()
            .chance(90.0 * hardness),
        Severity::Light => world
            .resource_mut::<crate::combat::CombatRng>()
            .chance(75.0 * hardness),
    };
    if drilled {
        gets_drilled(world, pos, None);
    }
    true
}

/// `ex_act(severity, target)` with the wall itself as the target (a C-4 charge planted on it):
/// drilled whatever the severity. True when `pos` holds a mineral wall.
pub fn ex_act_targeted(world: &mut World, pos: TilePos) -> bool {
    let Some(wall) = turf_at(world, pos).filter(|&t| world.get::<DmMineral>(t).is_some()) else {
        return false;
    };
    if !is_strong(world, wall) {
        gets_drilled(world, pos, None);
    }
    true
}

/// `/turf/closed/mineral/blob_act`: `prob(50 × hardness)` drilled. True when `wall` is a
/// mineral wall.
pub fn blob_act(world: &mut World, wall: Entity) -> bool {
    let Some(speed) = world.get::<DmMineral>(wall).map(|m| m.tool_mine_speed) else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(wall) else {
        return true;
    };
    let chance = 50.0 * BASE_MINE_SPEED / speed.max(1.0);
    if world
        .get_resource_mut::<crate::combat::CombatRng>()
        .is_some_and(|mut rng| rng.chance(chance))
    {
        gets_drilled(world, pos, None);
    }
    true
}

/// `/turf/closed/mineral/acid_melt`: scraped away (the strong rock resists). True when `pos`
/// held a mineral wall.
pub fn acid_melt(world: &mut World, pos: TilePos) -> bool {
    let Some(wall) = turf_at(world, pos).filter(|&t| world.get::<DmMineral>(t).is_some()) else {
        return false;
    };
    if !is_strong(world, wall) {
        super::scanners::clear_overlays(world, pos);
        scrape_away(world, pos, false);
    }
    true
}

/// `/turf/closed/mineral/strong`.
pub fn is_strong(world: &World, wall: Entity) -> bool {
    obj_path(world, wall).is_some_and(|p| is_under(&p, STRONG_ROCK))
}

fn master_miner(world: &World, mob: Entity) -> bool {
    world.get::<crate::human::HumanLook>(mob).is_some()
        && crate::skills::level(world, mob, crate::skills::Skill::Mining)
            >= crate::skills::LEVEL_MASTER
}

/// `strong/item_interaction`: only a human master miner may try. tg's skill check
/// (`!level >= SKILL_LEVEL_MASTER`) never refuses; the intended one is used.
fn strong_rock_allows(world: &mut World, client: Entity, mob: Entity) -> bool {
    if world.get::<crate::human::HumanLook>(mob).is_none() {
        tell(
            world,
            client,
            Span::Warning,
            "Только более развитый вид мог бы разбить такую скалу!",
        );
        return false;
    }
    if !master_miner(world, mob) {
        tell(
            world,
            client,
            Span::Warning,
            "Скала кажется слишком прочной. Может, получится, когда стану мастером горного дела.",
        );
        return false;
    }
    true
}

/// `strong/gets_drilled`: only by a human master miner, into 5 adamantine (10%: mythril) and
/// 100 mining experience.
// shortcut: no `legendary_miner` award (achievements are not ported).
fn strong_drilled(world: &mut World, pos: TilePos, user: Option<Entity>) {
    let Some(user) = user.filter(|&u| master_miner(world, u)) else {
        return;
    };
    let mythril = world
        .get_resource_mut::<crate::combat::CombatRng>()
        .is_some_and(|mut rng| rng.chance(10.0));
    super::scanners::clear_overlays(world, pos);
    scrape_away(world, pos, false);
    spawn_stack(world, if mythril { MYTHRIL } else { ADAMANTINE }, pos, 5);
    playsound(world, PlaySound::new(pos, BREAK_STONE, 50.0, true));
    crate::skills::adjust_experience(world, user, crate::skills::Skill::Mining, 100.0, false);
}

fn is_gibtonite_ore(world: &World, e: Entity) -> bool {
    item_path(world, e).is_some_and(|p| is_under(p, GIBTONITE_ITEM))
}

/// The assembly holder rigged to a gibtonite ore (`rig`).
fn rig_of(world: &World, ore: Entity) -> Option<Entity> {
    world
        .get::<Stored>(ore)?
        .items()
        .iter()
        .copied()
        .find(|&e| {
            world
                .get::<crate::assemblies::server::AssemblyHolder>(e)
                .is_some()
        })
}

/// tg `/obj/item/gibtonite/item_interaction`, `wrench_act` and `multitool_act`.
fn gibtonite_ore_interaction(world: &mut World, actor: Actor, held: Entity, ore: Entity) -> bool {
    use crate::assemblies::server::{Assembly, AssemblyHolder, Device, parts_of};
    let holder = world.get::<AssemblyHolder>(held).is_some();
    if holder && rig_of(world, ore).is_none() {
        let igniter = parts_of(world, held).into_iter().any(|p| {
            matches!(
                world.get::<Assembly>(p).map(|a| &a.device),
                Some(Device::Igniter { .. })
            )
        });
        if !igniter {
            return false;
        }
        put_inside(world, held, ore);
        if let Some(mut h) = world.get_mut::<AssemblyHolder>(held) {
            h.master = Some(ore);
        }
        info!("{:?} attached rig {held:?} to gibtonite {ore:?}", actor.mob);
        tell(world, actor.client, Span::Notice, "attached rig");
        return true;
    }
    match tool_of(world, held).map(|t| t.0) {
        Some(ToolKind::Wrench) => {
            let Some(rig) = rig_of(world, ore) else {
                return false;
            };
            if let Some(mut h) = world.get_mut::<AssemblyHolder>(rig) {
                h.master = None;
            }
            info!(
                "{:?} detached rig {rig:?} from gibtonite {ore:?}",
                actor.mob
            );
            crate::assemblies::server::to_hands(world, actor.mob, rig);
            tell(world, actor.client, Span::Notice, "detached rig");
            return true;
        }
        Some(ToolKind::Multitool) => {
            defuse_ore(world, ore, Some(actor.mob));
            return true;
        }
        _ => {}
    }
    let force = world.get::<DmItem>(held).map_or(0.0, |i| i.force);
    if is_mining_tool(world, held) || force >= PRIMING_FORCE {
        prime_ore(world, ore, Some(actor.mob));
        return true;
    }
    if item_path(world, held).is_some_and(|p| MINING_SCANNERS.iter().any(|s| is_under(p, s))) {
        defuse_ore(world, ore, Some(actor.mob));
        return true;
    }
    false
}

/// A held tool on the gibtonite ore in the other hand. True when handled.
pub fn hand_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    if !is_gibtonite_ore(world, target) {
        return false;
    }
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    gibtonite_ore_interaction(world, actor, held, target)
}

/// tg `GibtoniteReaction`: the ore primes and blows in 10 s.
pub fn prime_ore(world: &mut World, ore: Entity, user: Option<Entity>) {
    if !is_gibtonite_ore(world, ore) || world.get::<GibPrimed>(ore).is_some() {
        return;
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    world.entity_mut(ore).insert(GibPrimed(now + ORE_DET_SECS));
    set_icon_state(world, ore, "gibtonite_active");
    let Some(pos) = crate::explosions::turf_of(world, ore) else {
        return;
    };
    playsound(
        world,
        PlaySound::new(pos, "sound/effects/hit_on_shattered_glass.ogg", 50.0, true),
    );
    if let Some(user) = user {
        let name = crate::security::name_of(world, user);
        let what = crate::security::name_of(world, ore);
        let at = world.get::<TilePos>(user).copied().unwrap_or(pos);
        crate::security::show(
            world,
            at,
            crate::health::DEFAULT_MESSAGE_RANGE,
            ChatChannel::Combat,
            (
                Span::Warning,
                format!("{name} strikes the {what}, causing a chain reaction!"),
            ),
            &[(
                user,
                Span::Danger,
                format!("You strike the {what}, causing a chain reaction."),
            )],
        );
    }
    info!("gibtonite ore {ore:?} at {pos:?} primed by {user:?}");
}

/// tg `/obj/item/gibtonite/defuse`: the reaction stops, the quality drops to the lowest.
pub fn defuse_ore(world: &mut World, ore: Entity, defuser: Option<Entity>) {
    if world.get::<GibPrimed>(ore).is_none() {
        return;
    }
    world
        .entity_mut(ore)
        .remove::<GibPrimed>()
        .insert(GibtoniteQuality(1));
    set_icon_state(world, ore, "gibtonite");
    if let Some(defuser) = defuser
        && let Some(&at) = world.get::<TilePos>(defuser)
    {
        crate::security::show(
            world,
            at,
            crate::health::DEFAULT_MESSAGE_RANGE,
            ChatChannel::Info,
            (
                Span::Notice,
                "The chain reaction stopped! ...The ore's quality looks diminished.".into(),
            ),
            &[(
                defuser,
                Span::Notice,
                "You stopped the chain reaction. ...The ore's quality looks diminished.".into(),
            )],
        );
    }
}

/// tg `/obj/item/gibtonite/detonate` when the timer runs out.
fn primed_ores(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut query = world.query::<(Entity, &GibPrimed)>();
    let due: Vec<Entity> = query
        .iter(world)
        .filter(|(_, p)| now >= p.0)
        .map(|(e, _)| e)
        .collect();
    for ore in due {
        let quality = world.get::<GibtoniteQuality>(ore).map_or(1, |q| q.0);
        let Some(pos) = crate::explosions::turf_of(world, ore) else {
            world.despawn(ore);
            continue;
        };
        let (dev, heavy, light) = match quality {
            3 => (2, 4, 9),
            2 => (1, 2, 5),
            _ => (0, 1, 3),
        };
        // Still primed: the blast's own `ex_act` on it does nothing more.
        let mut ex = Explosion::new(dev, heavy, light);
        ex.flame = Some(0.0);
        ex.flash = Some(0.0);
        ex.cause = "gibtonite ore".into();
        crate::explosions::explosion(world, pos, ex);
        if world.get_entity(ore).is_ok() {
            world.despawn(ore);
        }
    }
}

/// `COMSIG_IGNITER_ACTIVATE` on the holder's loc: a rigged gibtonite ore primes.
pub fn igniter_activated(world: &mut World, igniter: Entity) {
    use crate::assemblies::server::{Assembly, Attached};
    let Some(Attached::Holder(holder)) = world.get::<Assembly>(igniter).map(|a| a.attached) else {
        return;
    };
    let Some(ore) = world.get::<StoredIn>(holder).map(|s| s.0) else {
        return;
    };
    if is_gibtonite_ore(world, ore) {
        info!("gibtonite ore {ore:?} primed by its rig {holder:?}");
        prime_ore(world, ore, None);
    }
}

/// `/obj/item/gibtonite/bullet_act`: any projectile primes it.
pub fn bullet_act(world: &mut World, firer: Entity, target: Entity) {
    if is_gibtonite_ore(world, target) {
        let user = world.get_entity(firer).is_ok().then_some(firer);
        prime_ore(world, target, user);
    }
}

/// `/obj/item/gibtonite/ex_act` (it primes, nothing else), `/obj/item/stack/ore/ex_act`
/// (destroyed by devastation, untouched by lighter blasts) and `ore/glass/ex_act` (sand goes in
/// any blast). True when `item` is one of them.
pub fn item_ex_act(world: &mut World, item: Entity, severity: Severity) -> bool {
    if is_gibtonite_ore(world, item) {
        prime_ore(world, item, None);
        return true;
    }
    if !is_ore(world, item) {
        return false;
    }
    if super::ores::sand_ex_act(world, item) {
        return true;
    }
    if severity >= Severity::Devastate {
        world.despawn(item);
    }
    true
}

/// `/obj/item/gibtonite/examine`, `ore_box/examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    if obj_path(world, target).is_some_and(|p| is_under(&p, ORE_BOX)) {
        lines.push((Span::Notice, "Можно разломать ломом.".into()));
        return;
    }
    if !is_gibtonite_ore(world, target) {
        return;
    }
    lines.push(if rig_of(world, target).is_some() {
        (
            Span::Warning,
            "There is some kind of device rigged to it!".into(),
        )
    } else {
        (Span::Notice, "You could rig something to it.".into())
    });
}

/// `/datum/storage/bag/ore`'s `set_holdable(/obj/item/stack/ore)`: a mining satchel refuses
/// anything else.
pub fn satchel_refuses(world: &World, storage: Entity, item: Entity) -> bool {
    item_path(world, storage).is_some_and(|p| is_under(p, ORE_BAG)) && !is_ore(world, item)
}

/// `/obj/item/stack/ore/welder_act`: a lit welder smelts `max(1, ceil(1 / sheets))` ore into
/// `max(1, floor(sheets))` sheets of its `refined_type`, where `sheets` is the ore's material
/// per unit in sheets.
fn smelt_with_welder(world: &mut World, client: Entity, welder: Entity, ore: Entity) {
    let Some(refined) = world
        .get::<DmOre>(ore)
        .map(|o| o.refined_type.clone())
        .filter(|r| !r.is_empty())
    else {
        return;
    };
    if super::ores::plasma_refuses_welder(world, client, ore) {
        return;
    }
    if !crate::tools::tool_usable(world, welder, 0, 0.0) {
        let text = crate::tools::unusable_message(world, welder, 0);
        tell(world, client, Span::Warning, text);
        return;
    }
    let sheets = super::ores::sheets_per_unit(world, ore);
    let used = ((1.0 / sheets).ceil() as u32).max(1);
    if crate::tools::stack_amount(world, ore) < used {
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, ore) else {
        return;
    };
    crate::tools::use_stack(world, ore, used);
    spawn_stack(world, &refined, pos, (sheets.floor() as u32).max(1));
}

/// The satchel a mob carries (`equipped` registers it on its carrier).
fn carried_satchel(world: &World, mob: Entity) -> Option<Entity> {
    let inventory = world.get::<Inventory>(mob)?;
    ALL_SLOTS
        .iter()
        .filter_map(|&s| inventory.slot(s))
        .find(|&i| item_path(world, i).is_some_and(|p| is_under(p, ORE_BAG)))
}

/// A satchel's `spam_protection` and `ore_bag_balloon_cooldown`.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct SatchelAlerts {
    spam_protection: bool,
    balloon_ready_at: f64,
}

/// Ore that left a storage this tick, and which one (`old_loc` of `on_obj_entered`).
#[derive(Resource, Default)]
struct OreLeftStorage(Vec<(Entity, Entity)>);

fn ore_left_storage(
    remove: On<Remove<StoredIn>>,
    ores: Query<&StoredIn, With<DmOre>>,
    mut left: ResMut<OreLeftStorage>,
) {
    if let Ok(container) = ores.get(remove.entity) {
        left.0.push((remove.entity, container.0));
    }
}

fn pulled_ore_box(world: &World, mob: Entity) -> Option<Entity> {
    world
        .get::<crate::pull::Pulling>(mob)
        .map(|p| p.0)
        .filter(|&b| obj_path(world, b).is_some_and(|p| is_under(&p, ORE_BOX)))
}

/// tg `/obj/item/storage/bag/ore/handle_move` after each step of its carrier.
// Cost: one inventory scan per step of a mob with an inventory, one tile lookup for those
// carrying a satchel.
fn scoop_ore(world: &mut World, mut cursor: Local<MessageCursor<Moved>>) {
    let moved: Vec<Moved> = cursor
        .read(world.resource::<Messages<Moved>>())
        .copied()
        .collect();
    for m in moved {
        let Some(bag) = carried_satchel(world, m.entity) else {
            continue;
        };
        if world.get::<Stat>(m.entity) != Some(&Stat::Conscious) {
            continue;
        }
        let ores: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(m.to)
            .iter()
            .copied()
            .filter(|&e| world.get::<DmOre>(e).is_some())
            .collect();
        if ores.is_empty() {
            continue;
        }
        let pulled_box = pulled_ore_box(world, m.entity);
        let mut picked = false;
        for ore in ores {
            picked |= pickup_ore(world, m.entity, bag, ore, pulled_box);
        }
        let mut alerts = world.get::<SatchelAlerts>(bag).copied().unwrap_or_default();
        if !picked {
            alerts.spam_protection = false;
            world.entity_mut(bag).insert(alerts);
            continue;
        }
        playsound(world, PlaySound::new(m.to, "rustle", 50.0, true));
        let t = crate::tools::now(world);
        if t < alerts.balloon_ready_at {
            continue;
        }
        alerts.spam_protection = false;
        alerts.balloon_ready_at = t + SATCHEL_BALLOON_SECS;
        world.entity_mut(bag).insert(alerts);
        let user = crate::examine::name_of(world, m.entity);
        let (balloon, others) = match pulled_box {
            Some(ore_box) => {
                let name = crate::examine::name_of(world, ore_box);
                (
                    "ссыпает руду в ящик",
                    format!("{user} выгружает руду из-под себя в {name}."),
                )
            }
            None => (
                "собирает руду в сумку",
                format!("{user} собирает руду у себя под ногами."),
            ),
        };
        crate::balloon::balloon_alert(world, m.entity, bag, balloon);
        // `visible_message(ignored_mobs = user)`.
        let clients = crate::obj_damage::clients_in_range(world, m.to, VIEW_RANGE, &[m.entity]);
        world.write_message(ss13_net::chat::server::SendChat {
            clients,
            message: ss13_shared::chat::ChatMessage::simple(
                ChatChannel::Local,
                Span::Notice,
                others,
            ),
        });
    }
}

/// tg `on_obj_entered` and `on_atom_initialized_on`: ore that comes onto the tile of a mob with
/// a satchel (spawned, stepped, landed or put out of another container; not from the hands or
/// out of that satchel) is picked up. Cost: per ore arrival, one tile lookup.
fn ore_arrivals(
    new: Query<(Entity, &TilePos), Added<DmOre>>,
    mut relocated: MessageReader<ss13_world::Relocated>,
    mut moved: MessageReader<Moved>,
    ores: Query<(), With<DmOre>>,
    mut left: ResMut<OreLeftStorage>,
    mut commands: Commands,
) {
    let taken = std::mem::take(&mut left.0);
    let mut arrived: Vec<(Entity, TilePos, Option<Entity>)> =
        new.iter().map(|(e, p)| (e, *p, None)).collect();
    for r in relocated.read().filter(|r| ores.contains(r.entity)) {
        let container = taken.iter().find(|(o, _)| *o == r.entity).map(|(_, c)| *c);
        // Out of a hand: `old_loc` is the carrier, the satchel's `loc`.
        if r.from.is_none() && container.is_none() {
            continue;
        }
        arrived.push((r.entity, r.to, container));
    }
    arrived.extend(
        moved
            .read()
            .filter(|m| ores.contains(m.entity))
            .map(|m| (m.entity, m.to, None)),
    );
    if arrived.is_empty() {
        return;
    }
    commands.queue(move |world: &mut World| {
        for (ore, pos, from) in arrived {
            catch_ore(world, ore, pos, from);
        }
    });
}

fn catch_ore(world: &mut World, ore: Entity, pos: TilePos, from: Option<Entity>) {
    if world.get::<TilePos>(ore) != Some(&pos) {
        return;
    }
    let mobs: Vec<Entity> = world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .copied()
        .filter(|&e| world.get::<Inventory>(e).is_some())
        .collect();
    for mob in mobs {
        let Some(bag) = carried_satchel(world, mob).filter(|&b| Some(b) != from) else {
            continue;
        };
        let pulled_box = pulled_ore_box(world, mob);
        pickup_ore(world, mob, bag, ore, pulled_box);
        return;
    }
}

/// tg `pickup_ore`: into the pulled ore box, else merged into the satchel's stacks, else in;
/// a full satchel says so once ("bag full!") until something is picked up again.
fn pickup_ore(
    world: &mut World,
    user: Entity,
    bag: Entity,
    ore: Entity,
    ore_box: Option<Entity>,
) -> bool {
    if let Some(ore_box) = ore_box {
        put_inside(world, ore, ore_box);
        return true;
    }
    let stored: Vec<Entity> = world
        .get::<Stored>(bag)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    for into in stored {
        if world.get_entity(ore).is_err() {
            return true;
        }
        if can_merge(world, ore, into) {
            merge_into(world, ore, into);
        }
    }
    if world.get_entity(ore).is_err() {
        return true;
    }
    if can_insert(world, bag, ore).is_ok() {
        put_inside(world, ore, bag);
        return true;
    }
    let mut alerts = world.get::<SatchelAlerts>(bag).copied().unwrap_or_default();
    if !alerts.spam_protection {
        crate::balloon::balloon_alert(world, user, bag, "сумка полна!");
        alerts.spam_protection = true;
        world.entity_mut(bag).insert(alerts);
    }
    false
}

/// tg `/obj/structure/ore_box/item_interaction` and `crowbar_act`.
fn ore_box_interaction(world: &mut World, actor: Actor, held: Entity, ore_box: Entity) -> bool {
    if world.get::<DmOre>(held).is_some()
        || item_path(world, held).is_some_and(|p| is_under(p, BOULDER))
    {
        put_inside(world, held, ore_box);
        return true;
    }
    if world.get::<crate::storage::Storage>(held).is_some() {
        let ores: Vec<Entity> = world
            .get::<Stored>(held)
            .map(|s| s.items().to_vec())
            .unwrap_or_default()
            .into_iter()
            .filter(|&e| world.get::<DmOre>(e).is_some())
            .collect();
        for ore in ores {
            put_inside(world, ore, ore_box);
        }
        let (bag, name) = (
            crate::examine::name_of(world, held),
            crate::examine::name_of(world, ore_box),
        );
        tell(
            world,
            actor.client,
            Span::Notice,
            format!("Вы высыпаете руду из {bag} в {name}."),
        );
        return true;
    }
    let combat = world
        .get::<crate::combat::CombatMode>(actor.mob)
        .is_some_and(|c| c.0);
    if !combat && tool_of(world, held).map(|t| t.0) == Some(ToolKind::Crowbar) {
        use_tool(
            world,
            actor,
            ore_box,
            50.0,
            0,
            Job::Mining(MiningJob::PryOreBox),
        );
        return true;
    }
    false
}

/// `atom_deconstruct`: 4 planks, then `dump_box_contents`.
fn deconstruct_ore_box(world: &mut World, ore_box: Entity) {
    let Some(&pos) = world.get::<TilePos>(ore_box) else {
        return;
    };
    spawn_stack(world, WOOD, pos, 4);
    dump_box(world, ore_box);
    world.despawn(ore_box);
    crate::construction::tile_changed(world, pos);
}

/// `dump_box_contents`.
pub fn dump_box(world: &mut World, ore_box: Entity) {
    let Some(&pos) = world.get::<TilePos>(ore_box) else {
        return;
    };
    let items: Vec<Entity> = world
        .get::<Stored>(ore_box)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    for item in items {
        take_out(world, item, pos);
    }
}

/// `ore_box/examine`: "Can be pried apart." (`examine_lines`), and the window opens for an
/// examiner in reach or a ghost.
fn ore_box_examined(
    world: &mut World,
    mut cursor: Local<MessageCursor<crate::click::ExamineClick>>,
) {
    let clicks: Vec<crate::click::ExamineClick> = cursor
        .read(world.resource::<Messages<crate::click::ExamineClick>>())
        .copied()
        .collect();
    for click in clicks {
        if !obj_path(world, click.target).is_some_and(|p| is_under(&p, ORE_BOX)) {
            continue;
        }
        let near = match (
            world.get::<TilePos>(click.examiner),
            world.get::<TilePos>(click.target),
        ) {
            (Some(a), Some(b)) => a.chebyshev(*b).is_some_and(|d| d <= 1),
            _ => false,
        };
        if near || world.get::<crate::ghost::Ghost>(click.examiner).is_some() {
            open_ore_box(world, click.client, click.examiner, click.target);
        }
    }
}

fn open_ore_box(world: &mut World, client: Entity, mob: Entity, ore_box: Entity) {
    let name = world
        .get::<DmName>(ore_box)
        .map(|n| crate::vending::plain_name(&n.name).to_owned())
        .unwrap_or_default();
    world.write_message(OpenUi::new::<OreBoxUi>(client, mob, ore_box, name));
}

/// An empty hand on an ore box opens its window too (tg opens it on `examine` only); on a weak
/// wall, digs it. True when handled.
pub fn interact(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    if attack_hand(world, client, mob, target) {
        return true;
    }
    if !obj_path(world, target).is_some_and(|p| is_under(&p, ORE_BOX)) {
        return false;
    }
    open_ore_box(world, client, mob, target);
    true
}

impl ServerUi for OreBoxUi {
    type Source = Option<&'static Stored>;
    type UserParam = (
        Query<'static, 'static, &'static DmName>,
        Query<'static, 'static, &'static Stack>,
    );
    type Act = ();

    fn static_data(_: Option<&Stored>) {}

    fn data(
        stored: Option<&Stored>,
        _: Entity,
        (names, stacks): &bevy::ecs::system::SystemParamItem<
            '_,
            '_,
            (
                Query<'static, 'static, &'static DmName>,
                Query<'static, 'static, &'static Stack>,
            ),
        >,
    ) -> OreBoxData {
        let mut materials: Vec<OreBoxEntry> = Vec::new();
        for &item in stored.map(Stored::items).unwrap_or_default() {
            // Anything but ore is listed as "Boulders", one each.
            let (name, amount) = match stacks.get(item) {
                Ok(stack) => (
                    names.get(item).map(|n| n.name.clone()).unwrap_or_default(),
                    stack.amount,
                ),
                Err(_) => ("Boulders".to_owned(), 1),
            };
            match materials.iter_mut().find(|m| m.name == name) {
                Some(m) => m.amount += amount,
                None => materials.push(OreBoxEntry { name, amount }),
            }
        }
        OreBoxData { materials }
    }

    fn parse_act(action: &str, _: &UiParams) -> Result<(), UiReject> {
        match action {
            REMOVE_ALL => Ok(()),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

fn ore_box_acts(world: &mut World, mut acts: Local<MessageCursor<UiActed<OreBoxUi>>>) {
    let boxes: Vec<Entity> = acts
        .read(world.resource::<Messages<UiActed<OreBoxUi>>>())
        .map(|a| a.source)
        .collect();
    for ore_box in boxes {
        if obj_path(world, ore_box).is_some_and(|p| is_under(&p, ORE_BOX)) {
            dump_box(world, ore_box);
        }
    }
}

/// tg `/obj/item/gun/energy/recharge::holds_charge`.
// shortcut: the recharge guns' values are written here, not converted per type
// (`super::modkits::base_recharge` has their `recharge_time`).
fn holds_charge(path: &str) -> bool {
    is_under(path, EBOW)
        || is_under(
            path,
            "/obj/item/gun/energy/recharge/kinetic_accelerator/cyborg",
        )
        || is_under(
            path,
            "/obj/item/gun/energy/recharge/kinetic_accelerator/minebot",
        )
}

/// tg `attempt_reload(set_recharge_time)` of `gun`, deciseconds: the reload timer restarts
/// (`restart`) or, if one runs sooner, keeps it.
pub fn attempt_reload(world: &mut World, gun: Entity, recharge_ds: f64, restart: bool) {
    let full = match (
        world.get::<crate::guns::Gun>(gun),
        world.get::<ss13_mapload::DmGun>(gun),
    ) {
        (Some(g), Some(dm)) => g.charge >= dm.cell_maxcharge,
        _ => return,
    };
    if full {
        return;
    }
    let at = world.resource::<Time>().elapsed_secs_f64() + recharge_ds / 10.0;
    let mut entity = world.entity_mut(gun);
    match entity.get_mut::<Recharging>() {
        Some(mut r) => {
            r.due = Some(match r.due {
                Some(due) if !restart => due.min(at),
                _ => at,
            });
        }
        None => {
            entity.insert(Recharging { due: Some(at) });
        }
    }
}

/// tg `attempt_reload` / `reload` / `empty_if_not_held` for every self-recharging gun.
// Cost: a handful of guns (PKAs, ebows), each checked once per tick.
#[allow(clippy::type_complexity)]
fn recharge_guns(
    mut guns: Query<(
        Entity,
        &DmItem,
        &mut crate::guns::Gun,
        &ss13_mapload::DmGun,
        Option<&mut Recharging>,
        Option<&CarriedBy>,
        Option<&super::modkits::RechargeTime>,
    )>,
    positions: Query<&TilePos>,
    time: Res<Time>,
    mut commands: Commands,
    mut sounds: MessageWriter<PlaySound>,
) {
    let now = time.elapsed_secs_f64();
    for (e, item, mut gun, dm, recharging, carried, recharge) in &mut guns {
        if !is_under(&item.path, RECHARGE_GUN) {
            continue;
        }
        let holds = holds_charge(&item.path);
        let recharge_ds =
            recharge.map_or_else(|| super::modkits::base_recharge(&item.path), |t| t.0);
        let Some(mut recharging) = recharging else {
            // `Initialize`: `empty()` unless it holds its charge.
            if !holds {
                gun.charge = 0.0;
            }
            commands.entity(e).insert(Recharging::default());
            continue;
        };
        if carried.is_none() && !holds {
            if gun.charge > 0.0 {
                gun.charge = 0.0;
            }
            recharging.due = None;
            continue;
        }
        if gun.charge >= dm.cell_maxcharge {
            recharging.due = None;
            continue;
        }
        match recharging.due {
            None => recharging.due = Some(now + recharge_ds / 10.0),
            Some(at) if now >= at => {
                gun.charge = dm.cell_maxcharge;
                recharging.due = None;
                let pos = carried
                    .and_then(|c| positions.get(c.0).ok())
                    .or_else(|| positions.get(e).ok());
                if let Some(&pos) = pos {
                    sounds.write(PlaySound::new(
                        pos,
                        "sound/items/weapons/kinetic_reload.ogg",
                        60.0,
                        true,
                    ));
                }
            }
            Some(_) => {}
        }
    }
}

/// `/obj/projectile/kinetic/prehit_pierce`: the modkits' `projectile_prehit`, then kinetic
/// force weakens to its `pressure_decrease` (a quarter, raised by modkits) where the target's
/// pressure is over 50 kPa (`lavaland_equipment_pressure_check`).
pub fn kinetic_prehit(world: &mut World, p: &mut crate::projectile::Projectile, target: Entity) {
    if !is_under(&p.data.path, KINETIC) {
        return;
    }
    super::modkits::prehit(world, p, target);
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return;
    };
    if pressure_over(world, pos) {
        p.data.damage *= super::modkits::pressure_decrease(world, p.fired_from);
    }
}

pub(crate) fn pressure_over(world: &World, pos: TilePos) -> bool {
    world
        .get_resource::<ss13_atmos::Atmos>()
        .and_then(|a| a.pressure(pos))
        .unwrap_or(0.0)
        > EQUIPMENT_PRESSURE
}

/// `/obj/projectile/kinetic/strike_thing` on what it hit: the modkits strike, a mineral wall
/// is drilled and the gun may reload sooner.
pub fn kinetic_strike(world: &mut World, p: &crate::projectile::Projectile, target: Entity) {
    if !is_under(&p.data.path, KINETIC) {
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return;
    };
    strike_thing(world, p, Some(target), pos);
}

/// `/obj/projectile/kinetic/on_range`: the blast where it stops.
pub fn kinetic_on_range(world: &mut World, p: &mut crate::projectile::Projectile, pos: TilePos) {
    if !is_under(&p.data.path, KINETIC) {
        return;
    }
    if pressure_over(world, pos) {
        p.data.damage *= super::modkits::pressure_decrease(world, p.fired_from);
    }
    strike_thing(world, p, None, pos);
}

fn strike_thing(
    world: &mut World,
    p: &crate::projectile::Projectile,
    target: Option<Entity>,
    pos: TilePos,
) {
    let mineral =
        |world: &World| turf_at(world, pos).filter(|&t| world.get::<DmMineral>(t).is_some());
    let was_mineral = mineral(&*world).is_some();
    super::modkits::strike(world, p, target, pos, was_mineral);
    let Some(wall) = mineral(&*world) else {
        return;
    };
    // `gets_drilled(firer, 1)`.
    crate::skills::mining_experience(world, p.firer, wall, 1.0);
    gets_drilled(world, pos, Some(p.firer));
    // `if(iscarbon(firer))`: `attempt_reload(recharge_time * skill_modifier)`.
    if let Some(gun) = p.fired_from
        && world.get::<crate::human::HumanLook>(p.firer).is_some()
    {
        let time =
            super::modkits::recharge_time(world, gun) * f64::from(mining_speed(world, p.firer));
        attempt_reload(world, gun, time, false);
    }
}

/// `get_skill_modifier(/datum/skill/mining, SKILL_SPEED_MODIFIER)`.
/// `use_tool`'s `TOOL_MINING` scan: from Journeyman mining, `SKILL_PROBS_MODIFIER` percent of
/// uses pulse a scan of range 2 (`SKILL_LEVEL_JOURNEYMAN - 2`) around the user.
pub(super) fn journeyman_pulse(world: &mut World, mob: Entity, tool: Entity) {
    use crate::skills::{LEVEL_JOURNEYMAN, Modifier, Skill};
    if crate::skills::level(world, mob, Skill::Mining) < LEVEL_JOURNEYMAN {
        return;
    }
    let percent = crate::skills::modifier(world, mob, Skill::Mining, Modifier::Probs);
    if !world
        .resource_mut::<crate::combat::CombatRng>()
        .chance(percent)
    {
        return;
    }
    if let Some(&pos) = world.get::<TilePos>(mob) {
        let range = u32::from(LEVEL_JOURNEYMAN - 2);
        super::scanners::mineral_scan_pulse(world, pos, range, Some(tool));
    }
}

pub(super) fn mining_speed(world: &World, mob: Entity) -> f32 {
    crate::skills::modifier(
        world,
        mob,
        crate::skills::Skill::Mining,
        crate::skills::Modifier::Speed,
    )
}

/// Whether `item` is an ore stack (for other modules: the ORM).
pub fn is_ore(world: &World, item: Entity) -> bool {
    world.get::<DmOre>(item).is_some()
}

/// Items in a storage that are ore (`atom_storage.remove_type(/obj/item/stack/ore)`).
pub fn stored_ores(world: &World, storage: Entity) -> Vec<Entity> {
    world
        .get::<Stored>(storage)
        .map(|s| s.items().to_vec())
        .unwrap_or_default()
        .into_iter()
        .filter(|&e| world.get::<DmOre>(e).is_some())
        .collect()
}
