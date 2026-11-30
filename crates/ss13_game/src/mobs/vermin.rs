//! Vermin and small fauna (server), after tg `code/modules/mob/living/basic/vermin`, `snails/`
//! and BandaStation's frogs and snails (`modular_bandastation/mobs/code/simple_animal/friendly`).
//! The trees are `crate::mobs::ai::trees`; these are their leaves and the mobs' own mechanics.
//!
//! - Cockroaches hunt ants (`/obj/effect/decal/cleanable/ants` within 2 tiles, "съедает" them,
//!   5 s apart), shrug off explosions (`ex_act`, `crate::explosions`) and leave insect guts
//!   (`death_drops`); the bloodroach leaves old gibs and splatters blood over every tile in view
//!   2, bloodying and disgusting whoever stands there. A roach is squashed (`squashable`: 50%,
//!   always when dead) by a mob bigger than small stepping on it on the ground (a pacifist steps
//!   over it) or by a structure pushed over it; else it gets away. The hauberoach's spike (`caltrop`,
//!   `CALTROP_BYPASS_SHOES | CALTROP_SILENT`): a human stepping on it (on the ground, standing,
//!   not buckled, the picked leg organic, not `TRAIT_PIERCEIMMUNE`) takes 10-15 brute on that
//!   leg and is paralyzed 2 s; its `squashable` (100%) spares it then ("наступает на шип"),
//!   and only a pierce-immune walker squashes it. Glockroaches shoot (`crate::mobs::ranged`).
//! - Frogs: a landed bite injects their venom (`venomous`: space drugs 3 u, rare and crazy rare
//!   frogs mushroom hallucinogen 3 u, toxic frogs 5 u) unless the bitten zone is covered; a
//!   mob bigger than tiny stepping on a living frog makes it croak (`stepped_sound`). The toxic
//!   frog (BandaStation) itches a human touching it without gloves with an organic arm, or
//!   stepping on it barefoot with an organic leg (5 u). Frogs flee anyone in the fishing hat
//!   (`TRAIT_SCARY_FISHERMAN`).
//! - Swimmers (frogs, crabs): `go_for_swim` to a free water turf in view, 30 s there splashing
//!   about now and then, then back to land.
//! - Snails: someone who hurt it makes it pop in and out of its shell (`shell_retreat`, 5 s;
//!   a player's snail has the button): `snail_shell`, out again on any move or death. Salt on
//!   its tile kills it (500 brute). The space snail wets the tile it leaves with water (lube for
//!   the lube snail).
//! - Mice eat cheese (a tile away, 20 s apart; from a hand when it tames them; a player's mouse
//!   by clicking it): royal cheese turns the mouse into a regal rat ("ВОССТАНЬТЕ, МОИ
//!   ПОДДАННЫЕ!"); other cheese heals it fully, or, at full health one time in ten, brings
//!   another mouse of its kind (Tom's: brown; a tamed mouse's: tame) unless 64 rodents
//!   (`ratcap`) already live.
//! - Crabs speak crustacean (`speechmod`); the mothroach squeaks in pain when touched or hit
//!   (`scream_moth`).
//! - The temporary lavaland butterfly fades out (1 s) 5 s after it strays more than 5 tiles
//!   from its source or loses it, unless it comes back first; it "seems unreal".
// shortcut: snails have no reagent holder (`create_reagents`: salt in them does nothing,
// basic mobs carry no reagents), the bugkiller death that spares the bloodroach's splatter is
// not ported (chemistry); add them with those systems.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::IconIndex;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::mobs::MobDef;
use ss13_net::chat::server::SendChat;
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, TilePos};
use ss13_tgui::server::{UiActed, UiSystems};
use ss13_world::{Density, Moved, Relocated, SpatialIndex};

use super::BasicMob;
use super::ai::behaviors::{
    DELAY_FAIL, DELAY_RUNNING, DELAY_SUCCEED, FAIL, Perform, SUCCEED, can_see,
};
use super::ai::{AiCtx, Key, Value};
use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::combat::CombatRng;
use crate::health::{DEFAULT_MESSAGE_RANGE, DamageType, Stat};
use crate::inventory::{CarriedBy, Inventory};
use crate::server::PlayerMob;
use crate::zone::BodyZone;

const COCKROACH: &str = "/mob/living/basic/cockroach";
const BLOODROACH: &str = "/mob/living/basic/cockroach/bloodroach";
const HAUBEROACH: &str = "/mob/living/basic/cockroach/hauberoach";
const FROG: &str = "/mob/living/basic/frog";
const RARE_FROG: &str = "/mob/living/basic/frog/rare";
const CRAZY_RARE_FROG: &str = "/mob/living/basic/frog/crazy/rare";
const TOXIC_FROG: &str = "/mob/living/basic/frog/rare/toxic";
const SCREAM_FROG: &str = "/mob/living/basic/frog/scream";
const TOXIC_SCREAM_FROG: &str = "/mob/living/basic/frog/rare/toxic/scream";
const SNAIL: &str = "/mob/living/basic/snail";
const SPACE_SNAIL: &str = "/mob/living/basic/snail/space";
const LUBE_SNAIL: &str = "/mob/living/basic/snail/space/lube";
const MOUSE: &str = "/mob/living/basic/mouse";
const RAT: &str = "/mob/living/basic/mouse/rat";
const TOM: &str = "/mob/living/basic/mouse/brown/tom";
const BROWN_MOUSE: &str = "/mob/living/basic/mouse/brown";
const CRAB: &str = "/mob/living/basic/crab";
const MOTHROACH: &str = "/mob/living/basic/mothroach";
const TEMP_BUTTERFLY: &str = "/mob/living/basic/butterfly/lavaland/temporary";
const REGAL_RAT: &str = "/mob/living/basic/regal_rat/controlled";
const ANTS: &str = "/obj/effect/decal/cleanable/ants";
const INSECT_GUTS: &str = "/obj/effect/decal/cleanable/insectguts";
const OLD_GIBS: &str = "/obj/effect/decal/cleanable/blood/gibs/old";
const SALT: &str = "/obj/effect/decal/cleanable/food/salt";
const CHEESE: &str = "/obj/item/food/cheese";
const ROYAL_CHEESE: &str = "/obj/item/food/cheese/royal";
const WATER_TURF: &str = "/turf/open/water";
const FISHING_HAT: &str = "/obj/item/clothing/head/soft/fishing_hat";
const SPACE_DRUGS: &str = "/datum/reagent/drug/space_drugs";
const HALLUCINOGEN: &str = "/datum/reagent/drug/mushroomhallucinogen";
const PETS_DMI: &str = "icons/mob/simple/pets.dmi";
const BACKGROUNDS_DMI: &str = "icons/mob/actions/backgrounds.dmi";
/// The shell button's act id.
const SHELL_ID: &str = "shell_retreat";
/// `BB_ROACH_HUNT_COOLDOWN` `hunt_cooldown`, the ant search's `vision_range`.
const ROACH_HUNT_COOLDOWN: f64 = 5.0;
const ANT_VISION: u32 = 2;
/// `eat_cheese` `hunt_cooldown`.
const CHEESE_HUNT_COOLDOWN: f64 = 20.0;
/// `BB_KEY_SWIMMER_COOLDOWN` and the wait in the water.
pub const SWIM_COOLDOWN: f64 = 30.0;
/// `update_interaction_target`'s default `vision_range`.
const SWIM_VISION: u32 = 9;
/// `shell_retreat` `cooldown_time`.
const SHELL_COOLDOWN: f64 = 5.0;
/// `CONFIG_GET(number/ratcap)` default.
const RATCAP: usize = 64;
/// `MOB_SIZE_TINY`, `MOB_SIZE_SMALL`.
const MOB_SIZE_TINY: u8 = 0;
const MOB_SIZE_SMALL: u8 = 1;
/// The temporary butterfly's `max_distance`, its despawn delay and fade.
const BUTTERFLY_RANGE: u32 = 5;
const BUTTERFLY_DESPAWN: f64 = 5.0;
const BUTTERFLY_FADE: f64 = 1.0;
/// `/datum/mood_event/splattered_with_blood`.
const SPLATTERED: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "splattered_with_blood",
    description: "Фу, я теперь весь в крови!",
    mood_change: -4.0,
    timeout: 240.0,
    hidden: false,
};

/// A snail's `shell_retreat` ability: retreated (`TRAIT_SHELL_RETREATED`) and its cooldown.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct SnailShell {
    pub retreated: bool,
    pub ready_at: f64,
}

/// A mouse that eats cheese from a hand (`make_tameable` gave it `tameable` and with it
/// `basic_eating`; rats, Tom and mice born tame have neither).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheeseEater;

/// `/mob/living/basic/butterfly/lavaland/temporary`: its source, and when it fades out.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct TemporaryButterfly {
    pub source: Option<Entity>,
    pub despawn_at: Option<f64>,
    pub fading_until: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VerminCond {
    /// `target_has_trait(TRAIT_SCARY_FISHERMAN)`: the key's mob wears the fishing hat.
    ScaryFisherman(Key),
}

impl VerminCond {
    pub fn check(self, ctx: &mut AiCtx) -> bool {
        match self {
            Self::ScaryFisherman(key) => ctx
                .bb
                .entity(key)
                .is_some_and(|t| scary_fisherman(&*ctx.world, t)),
        }
    }
}

#[derive(Debug)]
pub enum VerminLeaf {
    /// `update_interaction_target` of ants (`oview_single_type/ants`, 2 tiles).
    AcquireAnts { key: Key },
    /// `hunt_target` of the ants (`always_reset_target`, `BB_ROACH_HUNT_COOLDOWN` 5 s).
    HuntAnts { key: Key },
    /// `update_interaction_target` of cheese a tile away (`oview_single_type/cheese`).
    AcquireCheese { key: Key },
    /// `hunt_target/interact_with_target` of the cheese (`BB_MOUSE_CHEESE_HUNT_COOLDOWN` 20 s).
    EatCheese { key: Key },
    /// `update_interaction_target` of a free water turf (`water`) or land turf in view.
    AcquireSwimTurf { key: Key, water: bool },
    /// `wait` for `secs`.
    WaitFor { secs: f64, until: Option<f64> },
    /// `swim_splash`.
    SwimSplash,
    /// `use_mob_ability(BB_SNAIL_RETREAT_ABILITY)`.
    ShellRetreat,
    /// `express_happiness` (`crate::mobs::critters`).
    ExpressHappiness,
}

impl VerminLeaf {
    pub fn cooldown(&self) -> f64 {
        0.0
    }

    pub fn setup(&mut self, ctx: &mut AiCtx) -> bool {
        match self {
            Self::HuntAnts { key } | Self::EatCheese { key } => ctx.truthy(*key),
            Self::WaitFor { secs, until } => {
                *until = Some(ctx.now + *secs);
                true
            }
            _ => true,
        }
    }

    pub fn perform(&mut self, ctx: &mut AiCtx) -> Perform {
        match *self {
            Self::AcquireAnts { key } => {
                let found = nearest_in_view(ctx, ANT_VISION, |world, e| {
                    crate::construction::path_of(world, e).is_some_and(|p| is_under(&p, ANTS))
                });
                set_found(ctx, key, found)
            }
            Self::HuntAnts { key } => {
                let Some(ants) = ctx.bb.entity(key) else {
                    return DELAY_FAIL;
                };
                // `target_caught` of something neither living nor edible.
                let name = super::defense::name_of(ctx.world, ants);
                super::defense::emote(ctx.world, ctx.pawn, &format!("съедает {name}!"));
                ctx.world.despawn(ants);
                ctx.bb.set(
                    Key::RoachHuntCooldown,
                    Value::Time(ctx.now + ROACH_HUNT_COOLDOWN),
                );
                DELAY_SUCCEED
            }
            Self::AcquireCheese { key } => {
                // `oview` sees what lies on turfs only, so `anything` and `pickup_item` agree.
                let found = nearest_in_view(ctx, 1, |world, e| {
                    is_cheese(world, e)
                        && world.get::<CarriedBy>(e).is_none()
                        && world.get::<crate::storage::StoredIn>(e).is_none()
                });
                set_found(ctx, key, found)
            }
            Self::EatCheese { key } => {
                let Some(cheese) = ctx.bb.entity(key) else {
                    return DELAY_FAIL;
                };
                let near = ctx
                    .pawn_pos()
                    .zip(ctx.target_pos(key))
                    .and_then(|(a, b)| a.chebyshev(b))
                    .is_some_and(|d| d <= 1);
                if !near || !is_cheese(ctx.world, cheese) {
                    return DELAY_FAIL;
                }
                consume_cheese(ctx.world, ctx.pawn, cheese);
                ctx.bb.set(
                    Key::CheeseHuntCooldown,
                    Value::Time(ctx.now + CHEESE_HUNT_COOLDOWN),
                );
                DELAY_SUCCEED
            }
            Self::AcquireSwimTurf { key, water } => {
                let Some(from) = ctx.pawn_pos() else {
                    return DELAY_FAIL;
                };
                match swim_turf(ctx.world, from, water) {
                    Some(tile) => {
                        ctx.bb.set(key, Value::Tile(tile));
                        DELAY_SUCCEED
                    }
                    None => {
                        ctx.bb.clear(key);
                        DELAY_FAIL
                    }
                }
            }
            Self::WaitFor { until, .. } => {
                if until.is_none_or(|t| ctx.now >= t) {
                    DELAY_SUCCEED
                } else {
                    DELAY_RUNNING
                }
            }
            Self::SwimSplash => {
                let here = ctx.pawn_pos();
                let in_water = here.is_some_and(|p| is_water(&*ctx.world, p));
                if !in_water || !ctx.spt_prob(5.0) {
                    return FAIL;
                }
                super::defense::emote(ctx.world, ctx.pawn, "разбрызгивает воду вокруг!");
                SUCCEED
            }
            Self::ShellRetreat => {
                if toggle_shell(ctx.world, ctx.pawn) {
                    DELAY_SUCCEED
                } else {
                    DELAY_FAIL
                }
            }
            Self::ExpressHappiness => super::critters::express_happiness(ctx),
        }
    }

    pub fn finish(&mut self, ctx: &mut AiCtx, succeeded: bool) {
        match self {
            // `always_reset_target`.
            Self::HuntAnts { key } => ctx.bb.clear(*key),
            Self::EatCheese { key } if !succeeded => ctx.bb.clear(*key),
            Self::WaitFor { until, .. } => *until = None,
            _ => {}
        }
    }
}

/// The nearest entity within `range` in view of the pawn that passes `pick`.
fn nearest_in_view(
    ctx: &AiCtx,
    range: u32,
    pick: impl Fn(&World, Entity) -> bool,
) -> Option<Entity> {
    let from = ctx.pawn_pos()?;
    let world = &*ctx.world;
    let mut found: Vec<(u32, Entity)> = world
        .resource::<SpatialIndex>()
        .in_radius(from, range)
        .filter(|&e| e != ctx.pawn && pick(world, e))
        .filter_map(|e| {
            let at = *world.get::<TilePos>(e)?;
            can_see(world, from, at, range).then_some(())?;
            Some((from.chebyshev(at)?, e))
        })
        .collect();
    found.sort_by_key(|&(d, e)| (d, e.to_bits()));
    found.first().map(|&(_, e)| e)
}

fn set_found(ctx: &mut AiCtx, key: Key, found: Option<Entity>) -> Perform {
    match found {
        Some(e) => {
            ctx.bb.set(key, Value::Entity(e));
            DELAY_SUCCEED
        }
        None => {
            ctx.bb.clear(key);
            DELAY_FAIL
        }
    }
}

fn path_of_mob(world: &World, mob: Entity) -> Option<&str> {
    world.get::<BasicMob>(mob).map(|b| b.def.path.as_str())
}

fn mob_is(world: &World, mob: Entity, root: &str) -> bool {
    path_of_mob(world, mob).is_some_and(|p| is_under(p, root))
}

fn is_cheese(world: &World, e: Entity) -> bool {
    world
        .get::<ss13_mapload::DmItem>(e)
        .is_some_and(|i| is_under(&i.path, CHEESE))
}

fn is_human(world: &World, e: Entity) -> bool {
    world.get::<crate::medical::wounds::Limbs>(e).is_some() && world.get::<BasicMob>(e).is_none()
}

/// `HAS_TRAIT(mob, TRAIT_SCARY_FISHERMAN)`: the fishing hat's `clothing_traits`, worn on the head.
pub fn scary_fisherman(world: &World, mob: Entity) -> bool {
    world
        .get::<Inventory>(mob)
        .and_then(|i| i.head)
        .and_then(|h| world.get::<ss13_mapload::DmItem>(h))
        .is_some_and(|i| is_under(&i.path, FISHING_HAT))
}

/// `iswaterturf`.
fn is_water(world: &World, pos: TilePos) -> bool {
    crate::construction::turf_at(world, pos)
        .and_then(|t| crate::construction::path_of(world, t))
        .is_some_and(|p| is_under(&p, WATER_TURF))
}

/// `walkable_turf`: an open turf with nothing dense on it.
fn walkable(world: &World, pos: TilePos) -> bool {
    let Some(turf) = crate::construction::turf_at(world, pos) else {
        return false;
    };
    world.get::<Density>(turf).is_none()
        && !world
            .get::<ss13_mapload::DmTurf>(turf)
            .is_some_and(|t| t.closed)
        && !crate::devices::rcd::blocked(world, pos, false, &[])
}

/// The nearest walkable water (or land) turf in view within 9 tiles.
// Cost: the 19×19 tiles around a swimmer, at most once a second while it wants to swim (30 s
// apart once it has); swimmers are few.
fn swim_turf(world: &World, from: TilePos, water: bool) -> Option<TilePos> {
    let r = SWIM_VISION as i32;
    let mut best: Option<(u32, TilePos)> = None;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx == 0 && dy == 0 {
                continue;
            }
            let pos = TilePos {
                x: from.x + dx,
                y: from.y + dy,
                z: from.z,
            };
            let d = dx.unsigned_abs().max(dy.unsigned_abs());
            if best.is_some_and(|(b, _)| b <= d) {
                continue;
            }
            if is_water(world, pos) == water
                && walkable(world, pos)
                && can_see(world, from, pos, SWIM_VISION)
            {
                best = Some((d, pos));
            }
        }
    }
    best.map(|(_, p)| p)
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            crossings.after(ss13_world::WorldSystems::Movement),
            butterflies,
            player_mice.after(crate::click::ResolveClicks),
            shell_logins,
            shell_buttons.in_set(UiSystems::Handle),
        ),
    );
}

pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    let path = def.path.as_str();
    if is_under(path, CRAB) {
        world
            .entity_mut(mob)
            .insert(ss13_chat::accents::Accents(vec![
                ss13_chat::accents::Accent::Crustacean,
            ]));
    }
    if is_under(path, SNAIL) {
        world.entity_mut(mob).insert(SnailShell::default());
    }
    if is_under(path, MOUSE) && !is_under(path, RAT) && !is_under(path, TOM) {
        world.entity_mut(mob).insert(CheeseEater);
    }
    if is_under(path, TEMP_BUTTERFLY) {
        world.entity_mut(mob).insert(TemporaryButterfly::default());
    }
}

/// `venomous`: the frog's reagent and amount.
fn frog_venom(path: &str) -> Option<(&'static str, f32)> {
    if !is_under(path, FROG) {
        None
    } else if is_under(path, TOXIC_FROG) {
        Some((HALLUCINOGEN, 5.0))
    } else if is_under(path, RARE_FROG) || is_under(path, CRAZY_RARE_FROG) {
        Some((HALLUCINOGEN, 3.0))
    } else {
        Some((SPACE_DRUGS, 3.0))
    }
}

/// `venomous/do_venom` after a frog's landed bite on `zone`.
pub fn after_melee(world: &mut World, attacker: Entity, target: Entity, zone: BodyZone) {
    let Some((venom, dose)) = path_of_mob(world, attacker).and_then(frog_venom) else {
        return;
    };
    if world.get::<Stat>(target).is_none_or(|s| *s == Stat::Dead)
        || !crate::botany::produce::can_inject_zone(world, target, zone)
    {
        return;
    }
    crate::medical::cyberimps::add_blood_reagent(world, target, venom, dose);
}

/// A human's hand on a basic mob (`attack_hand`, any intent): the mothroach's squeak, the toxic
/// frog's itch.
pub fn attack_hand(world: &mut World, user: Entity, mob: Entity) {
    let Some(path) = path_of_mob(world, mob).map(str::to_owned) else {
        return;
    };
    let stat = world.get::<Stat>(mob).copied().unwrap_or_default();
    if is_under(&path, MOTHROACH) && stat != Stat::Dead {
        moth_scream(world, mob);
    }
    // BandaStation `frog/rare/toxic/attack_hand`: bare skin of an organic arm.
    if is_under(&path, TOXIC_FROG) && is_human(world, user) {
        let gloved = world
            .get::<Inventory>(user)
            .is_some_and(|i| i.gloves.is_some());
        let arm = match world.get::<Inventory>(user).map_or(0, |i| i.active) {
            0 => BodyZone::LArm,
            _ => BodyZone::RArm,
        };
        let organic = world
            .get::<crate::medical::wounds::Limbs>(user)
            .is_some_and(|l| !l.limb(arm).robotic);
        if !gloved && organic {
            if let Some(client) = world.get::<PlayerMob>(user).map(|p| p.client) {
                let name = super::defense::name_of(world, mob);
                crate::tools::tell(
                    world,
                    client,
                    Span::Warning,
                    format!("Дотронувшись до {name}, ваша кожа начинает чесаться!"),
                );
            }
            toxin_affect(world, user, &path);
        }
    }
}

/// An item's hit on a basic mob (`attackby`): the mothroach's squeak.
pub fn attacked_by_item(world: &mut World, mob: Entity) {
    if mob_is(world, mob, MOTHROACH) && world.get::<Stat>(mob) != Some(&Stat::Dead) {
        moth_scream(world, mob);
    }
}

fn moth_scream(world: &mut World, mob: Entity) {
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(
                pos,
                "sound/mobs/humanoids/moth/scream_moth.ogg",
                50.0,
                true,
            ),
        );
    }
}

/// BandaStation `toxin_affect`: the frog's `poison_type`, `poison_per_bite` units.
fn toxin_affect(world: &mut World, human: Entity, frog_path: &str) {
    if let Some((venom, dose)) = frog_venom(frog_path) {
        crate::medical::cyberimps::add_blood_reagent(world, human, venom, dose);
    }
}

/// tg `/mob/living/basic/cockroach/ex_act`: explosions do nothing to it.
pub fn ignores_explosions(world: &World, mob: Entity) -> bool {
    mob_is(world, mob, COCKROACH)
}

/// The vermin parts of `death` (before `DEL_ON_DEATH` takes the mob).
pub(super) fn on_death(world: &mut World, mob: Entity, def: &MobDef, pos: TilePos) {
    let path = def.path.as_str();
    // `COMSIG_LIVING_DEATH` -> `unretreat_from_shell`.
    if world.get::<SnailShell>(mob).is_some_and(|s| s.retreated) {
        unretreat(world, mob);
        refresh_shell_button(world, mob);
    }
    if !is_under(path, COCKROACH) {
        return;
    }
    // `death_drops`.
    let drop = if is_under(path, BLOODROACH) {
        OLD_GIBS
    } else {
        INSECT_GUTS
    };
    crate::construction::spawn_obj(world, drop, pos);
    if is_under(path, BLOODROACH) {
        bloodroach_splatter(world, pos);
    }
}

/// `bloodroach/death`: blood over every tile in view 2, on everyone standing there.
fn bloodroach_splatter(world: &mut World, from: TilePos) {
    for dy in -2..=2 {
        for dx in -2..=2 {
            let pos = TilePos {
                x: from.x + dx,
                y: from.y + dy,
                z: from.z,
            };
            if !can_see(world, from, pos, 2) {
                continue;
            }
            crate::janitor::add_splatter_floor(world, pos, false);
            let living: Vec<Entity> = world
                .resource::<SpatialIndex>()
                .on_tile(pos)
                .iter()
                .copied()
                .filter(|&e| world.get::<crate::health::Health>(e).is_some())
                .collect();
            for victim in living {
                let name = super::defense::name_of(world, victim);
                crate::chem::visible(
                    world,
                    victim,
                    "Вас забрызгало кровью!",
                    &format!("{name} забрызган кровью!"),
                    Span::Danger,
                );
                let mut rng = CombatRng(world.resource::<CombatRng>().0);
                let blood = crate::medical::blood::BloodType::random_human(&mut rng);
                world.resource_mut::<CombatRng>().0 = rng.0;
                crate::forensics::server::add_blood_dna(
                    world,
                    victim,
                    &[("Non-human DNA".to_owned(), blood)],
                );
                // `TRAIT_EVIL`: "Fascinating!".
                let event = if crate::quirks::is_evil(world, victim) {
                    crate::mood::MoodEvent {
                        description: "Я покрыт кровью. Очаровательно!",
                        mood_change: 0.0,
                        ..SPLATTERED
                    }
                } else {
                    SPLATTERED
                };
                crate::mood::add_event(world, victim, "splattered_with_blood", &event);
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(pos, "sound/effects/splat.ogg", 50.0, true),
                );
            }
        }
    }
}

/// The vermin reactions to something entering a tile (`COMSIG_ATOM_ENTERED` of the vermin on
/// it, a mover's own `Moved`).
// Cost: per step, the entities on the tile entered.
fn crossings(
    world: &mut World,
    mut moved: Local<MessageCursor<Moved>>,
    mut relocated: Local<MessageCursor<Relocated>>,
) {
    // (mover, the tile it stepped from, the tile entered).
    let steps: Vec<(Entity, Option<TilePos>, TilePos)> = moved
        .read(world.resource::<Messages<Moved>>())
        .map(|m| (m.entity, Some(m.from), m.to))
        .chain(
            relocated
                .read(world.resource::<Messages<Relocated>>())
                .map(|r| (r.entity, None, r.to)),
        )
        .collect();
    for (mover, from, to) in steps {
        if world.get_entity(mover).is_err() {
            continue;
        }
        if world.get::<crate::health::Health>(mover).is_none() {
            // A salt pile landing on a snail (`snail/on_entered`).
            let path = crate::construction::path_of(world, mover).unwrap_or_default();
            // A structure pushed over a roach (`squashable/on_entered`).
            if is_under(&path, "/obj/structure") {
                let roaches: Vec<Entity> = world
                    .resource::<SpatialIndex>()
                    .on_tile(to)
                    .iter()
                    .copied()
                    .filter(|&e| mob_is(world, e, COCKROACH))
                    .collect();
                for roach in roaches {
                    // The hauberoach's `on_squish` fails on a structure: its 100% squash.
                    let chance = if mob_is(world, roach, HAUBEROACH) {
                        100.0
                    } else {
                        50.0
                    };
                    roach_crossed(world, roach, mover, false, chance);
                }
            }
            if is_under(&path, SALT) {
                let snails: Vec<Entity> = world
                    .resource::<SpatialIndex>()
                    .on_tile(to)
                    .iter()
                    .copied()
                    .filter(|&e| mob_is(world, e, SNAIL))
                    .collect();
                for snail in snails {
                    salt_exposure(world, snail);
                }
            }
            continue;
        }
        // The mover's own: a snail out of its shell (`COMSIG_MOVABLE_ATTEMPTED_MOVE`: steps
        // only), its salt (`snail/Moved`), the space snail's trail (`snail/space/Move`).
        if let Some(path) = path_of_mob(world, mover).map(str::to_owned) {
            if from.is_some() && world.get::<SnailShell>(mover).is_some_and(|s| s.retreated) {
                unretreat(world, mover);
            }
            if is_under(&path, SNAIL) && salt_on(world, to) {
                salt_exposure(world, mover);
            }
            if is_under(&path, SPACE_SNAIL)
                && world.get::<Stat>(mover) != Some(&Stat::Dead)
                && let Some(from) = from
            {
                wet_trail(world, from, is_under(&path, LUBE_SNAIL));
            }
        }
        let here: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(to)
            .iter()
            .copied()
            .filter(|&e| e != mover && world.get::<BasicMob>(e).is_some())
            .collect();
        for critter in here {
            let Some(path) = path_of_mob(world, critter).map(str::to_owned) else {
                continue;
            };
            if is_under(&path, FROG) {
                frog_stepped(world, critter, &path, mover);
            } else if is_under(&path, HAUBEROACH) {
                hauberoach_stepped(world, critter, mover);
            } else if is_under(&path, COCKROACH) {
                roach_crossed(world, critter, mover, true, 50.0);
            }
        }
    }
}

fn salt_on(world: &World, pos: TilePos) -> bool {
    world
        .resource::<SpatialIndex>()
        .on_tile(pos)
        .iter()
        .any(|&e| crate::construction::path_of(world, e).is_some_and(|p| is_under(&p, SALT)))
}

/// `on_salt_exposure`.
fn salt_exposure(world: &mut World, snail: Entity) {
    if world.get::<Stat>(snail) == Some(&Stat::Dead) {
        return;
    }
    let name = super::defense::name_of(world, snail);
    crate::chem::visible(
        world,
        snail,
        "Вы бурно реагируете, попробовав соль.",
        &format!("{name} бурно реагирует, попробовав соль!"),
        Span::Danger,
    );
    super::defense::hurt(world, snail, DamageType::Brute, 500.0, None);
}

/// BandaStation `snail/space/make_wet_floor`: `reagents.expose(old_loc, TOUCH, 10)` of its 10 u
/// (water, or lube) and more: water's `MakeSlippery(TURF_WET_WATER, 10 s, 60 s)`, lube's
/// `(TURF_WET_LUBE, 15 s, 12 s)`.
fn wet_trail(world: &mut World, pos: TilePos, lube: bool) {
    if lube {
        crate::janitor::make_slippery(world, pos, crate::janitor::TURF_WET_LUBE, 15.0, 12.0);
    } else {
        crate::janitor::make_slippery(world, pos, crate::janitor::TURF_WET_WATER, 10.0, 60.0);
    }
}

/// The frog's `on_entered` (BandaStation's toxic frog's too).
fn frog_stepped(world: &mut World, frog: Entity, path: &str, mover: Entity) {
    let stat = world.get::<Stat>(frog).copied().unwrap_or_default();
    if stat == Stat::Conscious && super::pets::mob_size(world, mover) > MOB_SIZE_TINY {
        let sound = stepped_sound(path);
        if let Some(&pos) = world.get::<TilePos>(frog) {
            crate::sound::playsound(world, crate::sound::PlaySound::new(pos, sound, 50.0, true));
        }
    }
    if !is_under(path, TOXIC_FROG) || stat != Stat::Conscious || !is_human(world, mover) {
        return;
    }
    if world
        .get::<Inventory>(mover)
        .is_some_and(|i| i.shoes.is_some())
    {
        return;
    }
    let organic_leg = world
        .get::<crate::medical::wounds::Limbs>(mover)
        .is_some_and(|l| !l.limb(BodyZone::LLeg).robotic || !l.limb(BodyZone::RLeg).robotic);
    if !organic_leg {
        return;
    }
    toxin_affect(world, mover, path);
    if let Some(client) = world.get::<PlayerMob>(mover).map(|p| p.client) {
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            "Ваши ступни начинают чесаться!",
        );
    }
}

/// `stepped_sound` (BandaStation's screams; the screaming frogs keep tg's).
fn stepped_sound(path: &str) -> &'static str {
    if is_under(path, TOXIC_SCREAM_FROG) || is_under(path, SCREAM_FROG) {
        "sound/mobs/non-humanoids/frog/huuu.ogg"
    } else if is_under(path, TOXIC_FROG) {
        "modular_bandastation/mobs/sound/frog_scream_3.ogg"
    } else {
        "modular_bandastation/mobs/sound/frog_scream_2.ogg"
    }
}

/// A cockroach's `squashable` (`chance`, always when dead; `SQUASHED_SHOULD_BE_GIBBED`): a mob
/// bigger than small on the ground squashes it (a pacifist steps over it), a structure crushes
/// it; else it gets away.
fn roach_crossed(world: &mut World, roach: Entity, mover: Entity, living: bool, chance: f32) {
    // `SQUASHED_DONT_SQUASH_IN_CONTENTS`.
    if world.get::<crate::closets::InCloset>(roach).is_some() {
        return;
    }
    let dead = world.get::<Stat>(roach) == Some(&Stat::Dead);
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let squash = dead || rng.chance(chance);
    world.resource_mut::<CombatRng>().0 = rng.0;
    let name = super::defense::name_of(world, mover);
    let roach_name = super::defense::name_of(world, roach);
    if living {
        if super::pets::mob_size(world, mover) <= MOB_SIZE_SMALL
            || crate::multiz::flies(world, mover)
        {
            return;
        }
        if world
            .get::<crate::medical::traumas::Pacifist>(mover)
            .is_some()
        {
            crate::chem::visible(
                world,
                mover,
                &format!("Вы осторожно переступаете через {roach_name}, чтобы не навредить ему."),
                &format!("{name} осторожно переступает через {roach_name}."),
                Span::Notice,
            );
            return;
        }
        if squash {
            crate::chem::visible(
                world,
                mover,
                &format!("Вы раздавили {roach_name}."),
                &format!("{name} раздавил {roach_name}."),
                Span::Notice,
            );
        }
    } else if squash {
        crate::chem::visible(
            world,
            roach,
            "",
            &format!("{roach_name} раздавлен под {name}."),
            Span::Notice,
        );
    }
    if squash {
        squish(world, roach);
    } else {
        crate::chem::visible(
            world,
            roach,
            "",
            &format!("{roach_name} уворачивается от раздавливания."),
            Span::Notice,
        );
    }
}

/// `squashable/Squish` with `SQUASHED_SHOULD_BE_GIBBED`: it dies whole (roaches leave no gibs).
fn squish(world: &mut World, roach: Entity) {
    let max = world
        .get::<BasicMob>(roach)
        .map_or(0.0, |b| b.def.max_health);
    super::defense::hurt(world, roach, DamageType::Brute, max, None);
}

/// The hauberoach's `caltrop` then its `squashable` with `on_squish`.
fn hauberoach_stepped(world: &mut World, roach: Entity, mover: Entity) {
    let pierce_immune =
        crate::species::has_trait(world, mover, crate::species::Trait::PierceImmune);
    if is_human(world, mover) && !pierce_immune {
        caltrop(world, mover);
    }
    let name = super::defense::name_of(world, mover);
    let roach_name = super::defense::name_of(world, roach);
    if !pierce_immune {
        crate::chem::visible(
            world,
            mover,
            &format!("Вы наступаете на шип {roach_name}!"),
            &format!("{name} наступает на шип {roach_name}!"),
            Span::Danger,
        );
        return;
    }
    crate::chem::visible(
        world,
        mover,
        &format!("Вы раздавили {roach_name}, даже не заметив его шипа."),
        &format!("{name} давит {roach_name}, даже не заметив его шипа."),
        Span::Notice,
    );
    // The callback failed: the plain squash, always (`squash_chance` 100).
    if super::pets::mob_size(world, mover) <= MOB_SIZE_SMALL || crate::multiz::flies(world, mover) {
        return;
    }
    if world
        .get::<crate::medical::traumas::Pacifist>(mover)
        .is_some()
    {
        crate::chem::visible(
            world,
            mover,
            &format!("Вы осторожно переступаете через {roach_name}, чтобы не навредить ему."),
            &format!("{name} осторожно переступает через {roach_name}."),
            Span::Notice,
        );
        return;
    }
    crate::chem::visible(
        world,
        mover,
        &format!("Вы раздавили {roach_name}."),
        &format!("{name} раздавил {roach_name}."),
        Span::Notice,
    );
    squish(world, roach);
}

/// `caltrop/on_entered` of the spike (10-15, `CALTROP_BYPASS_SHOES | CALTROP_SILENT`).
fn caltrop(world: &mut World, human: Entity) {
    if crate::multiz::flies(world, human)
        || world
            .get::<crate::medical::surgery::Buckled>(human)
            .is_some()
        || world
            .get::<crate::health::BodyPosition>(human)
            .is_some_and(|b| b.lying())
    {
        return;
    }
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let zone = if rng.chance(50.0) {
        BodyZone::LLeg
    } else {
        BodyZone::RLeg
    };
    let damage = rng.range(10, 15) as f32;
    world.resource_mut::<CombatRng>().0 = rng.0;
    let leg_ok = world
        .get::<crate::medical::wounds::Limbs>(human)
        .is_some_and(|l| {
            let leg = l.limb(zone);
            !leg.missing && !leg.robotic
        });
    if !leg_ok {
        return;
    }
    super::defense::hurt(world, human, DamageType::Brute, damage, Some(zone));
    crate::status_effects::apply(world, human, crate::status_effects::Incap::Paralyze, 2.0);
}

/// `shell_retreat/Activate`: in or out, then the 5 s cooldown. False while it cools down or the
/// snail cannot act.
pub fn toggle_shell(world: &mut World, snail: Entity) -> bool {
    let now = crate::tools::now(world);
    let Some(shell) = world.get::<SnailShell>(snail).copied() else {
        return false;
    };
    if now < shell.ready_at || world.get::<Stat>(snail) != Some(&Stat::Conscious) {
        return false;
    }
    if shell.retreated {
        unretreat(world, snail);
    } else {
        let name = super::defense::name_of(world, snail);
        crate::chem::visible(
            world,
            snail,
            "Вы прячетесь в раковину..",
            &format!("{name} быстро прячется в свою раковину!"),
            Span::Danger,
        );
        if let Some(mut s) = world.get_mut::<SnailShell>(snail) {
            s.retreated = true;
        }
        shell_look(world, snail, true);
    }
    if let Some(mut s) = world.get_mut::<SnailShell>(snail) {
        s.ready_at = now + SHELL_COOLDOWN;
    }
    refresh_shell_button(world, snail);
    true
}

/// `unretreat_from_shell`.
fn unretreat(world: &mut World, snail: Entity) {
    let name = super::defense::name_of(world, snail);
    crate::chem::visible(
        world,
        snail,
        "Вы высовываете голову из раковины.",
        &format!("{name} медленно высовывает голову из раковины!"),
        Span::Danger,
    );
    if let Some(mut s) = world.get_mut::<SnailShell>(snail) {
        s.retreated = false;
    }
    shell_look(world, snail, false);
}

/// `snail/update_icon_state`: `snail_shell` while retreated and alive.
fn shell_look(world: &mut World, snail: Entity, retreated: bool) {
    if world.get::<Stat>(snail) == Some(&Stat::Dead) {
        return;
    }
    if !retreated {
        super::set_look(world, snail, false);
        return;
    }
    let Some(dmi) = world.get::<BasicMob>(snail).map(|b| b.def.icon.clone()) else {
        return;
    };
    // The state is looked up in the snail's own file (tg's would draw nothing where it is
    // missing).
    let id = world.get_resource::<IconIndex>().and_then(|i| {
        i.get(&dmi, "snail_shell")
            .or_else(|| i.get(PETS_DMI, "snail_shell"))
    });
    if let (Some(id), Some(mut look)) = (id, world.get_mut::<Appearance>(snail)) {
        look.icon_state = id;
    }
}

/// A player's snail gets the shell button (`grant_actions_by_list`).
fn shell_logins(new: Query<Entity, (Added<PlayerMob>, With<SnailShell>)>, mut commands: Commands) {
    for mob in &new {
        commands.queue(move |world: &mut World| {
            let Ok(mut e) = world.get_entity_mut(mob) else {
                return;
            };
            e.remove::<ActionButtons>();
            refresh_shell_button(world, mob);
        });
    }
}

fn refresh_shell_button(world: &mut World, mob: Entity) {
    let Some(shell) = world.get::<SnailShell>(mob).copied() else {
        return;
    };
    if world.get::<PlayerMob>(mob).is_none() {
        return;
    }
    let icon = |dmi: &str, state: &str| {
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(dmi, state))
    };
    let button = ActionButton {
        id: SHELL_ID.to_owned(),
        name: "Shell Retreat".to_owned(),
        icon: icon(PETS_DMI, "snail_shell"),
        background: icon(BACKGROUNDS_DMI, "bg_default"),
        border: icon(BACKGROUNDS_DMI, "bg_default_border"),
        available: world.get::<Stat>(mob) == Some(&Stat::Conscious),
        cooldown: 0.0,
        active: false,
        maptext: None,
    };
    set_buttons(world, mob, vec![(button, shell.ready_at)]);
}

/// The button's `Trigger`, checked at the moment of effect.
fn shell_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .filter(|a| a.act == SHELL_ID)
        .map(|a| (a.client, a.actor, a.source))
        .collect();
    for (client, actor, source) in pending {
        if actor != source || world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client) {
            continue;
        }
        toggle_shell(world, actor);
    }
}

/// The living mice that count towards the `ratcap` (`SSmobs.cheeserats`: all but Tom).
fn cheeserats(world: &mut World) -> usize {
    world
        .query::<(&BasicMob, &Stat)>()
        .iter(world)
        .filter(|(b, s)| {
            **s != Stat::Dead && is_under(&b.def.path, MOUSE) && !is_under(&b.def.path, TOM)
        })
        .count()
}

/// `mouse/try_consume_cheese`.
pub fn consume_cheese(world: &mut World, mouse: Entity, cheese: Entity) {
    let Some(path) = path_of_mob(world, mouse).map(str::to_owned) else {
        return;
    };
    let Some(&pos) = world.get::<TilePos>(mouse) else {
        return;
    };
    let name = ss13_chat::capitalize(&super::defense::name_of(world, mouse));
    let cheese_name = super::defense::name_of(world, cheese);
    let royal = world
        .get::<ss13_mapload::DmItem>(cheese)
        .is_some_and(|i| is_under(&i.path, ROYAL_CHEESE));
    if royal {
        crate::chem::visible(
            world,
            mouse,
            &format!("Вы поглощаете {cheese_name}, и начинаете превращаться во что-то... великое!"),
            &format!("{name} поглощает {cheese_name}! Он превращается во что-то... великое!"),
            Span::Warning,
        );
        world.despawn(cheese);
        evolve_into_regal_rat(world, mouse, pos);
        return;
    }
    let (health, max) = world
        .get::<crate::health::Health>(mouse)
        .map_or((0.0, 0.0), |h| (h.health(), h.max));
    let hurt = health < max;
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let heal = rng.chance(90.0);
    world.resource_mut::<CombatRng>().0 = rng.0;
    if heal || hurt {
        let own = format!(
            "Вы надкусываете {cheese_name}{}.",
            if hurt {
                ", восстанавливая своё здоровье!"
            } else {
                ""
            }
        );
        crate::chem::visible(
            world,
            mouse,
            &own,
            &format!("{name} надкусывает {cheese_name}."),
            Span::Notice,
        );
        if let Some(mut h) = world.get_mut::<crate::health::Health>(mouse) {
            h.adjust(DamageType::Brute, -max);
        }
    } else if cheeserats(world) >= RATCAP {
        crate::chem::visible(
            world,
            mouse,
            &format!(
                "Вы осторожно надкусываете {cheese_name}, пряча его от {RATCAP} других грызунов на станции."
            ),
            &format!("{name} осторожно ест {cheese_name}, пряча его от {RATCAP} других грызунов!"),
            Span::Warning,
        );
    } else {
        crate::chem::visible(
            world,
            mouse,
            &format!("Вы прогрызаете {cheese_name}, привлекая другого грызуна!"),
            &format!("{name} прогрызает {cheese_name}, привлекая другого грызуна!"),
            Span::Notice,
        );
        create_a_new_rat(world, mouse, &path, pos);
    }
    world.despawn(cheese);
}

/// A mouse fed cheese from a hand: `basic_eating`'s bite, then `tameable/try_tame`, whose
/// `tamed()` eats the cheese instead (`try_consume_cheese`). False when it does not eat it.
pub fn feed_cheese(world: &mut World, mouse: Entity, cheese: Entity, feeder: Entity) -> bool {
    if world.get::<CheeseEater>(mouse).is_none() || !is_cheese(world, cheese) {
        return false;
    }
    let path = world
        .get::<ss13_mapload::DmItem>(cheese)
        .map(|i| i.path.clone())
        .unwrap_or_default();
    let untamed = world.get::<super::pets::Tameable>(mouse).is_some();
    super::pets::try_tame(world, mouse, feeder, &path);
    if untamed && world.get::<super::pets::Tameable>(mouse).is_none() {
        consume_cheese(world, mouse, cheese);
        return true;
    }
    super::eating::bite(world, mouse, cheese, 0.0)
}

/// `evolve_into_regal_rat`.
fn evolve_into_regal_rat(world: &mut World, mouse: Entity, pos: TilePos) {
    let Some(rat) = super::spawn::spawn_mob(world, REGAL_RAT, pos) else {
        return;
    };
    if world.get::<PlayerMob>(mouse).is_some() {
        crate::medical::brainmob::transfer_mind(world, mouse, rat);
    }
    world.despawn(mouse);
    let name = super::defense::name_of(world, rat);
    let clients = crate::obj_damage::clients_in_range(world, pos, DEFAULT_MESSAGE_RANGE, &[]);
    world.write_message(SendChat {
        clients,
        message: ss13_chat::server::say_message(&name, "ВОССТАНЬТЕ, МОИ ПОДДАННЫЕ! СКРИИИИИ!"),
    });
}

/// `create_a_new_rat`: a mouse (tame after a tame parent), Tom's brown, a rat's rat.
fn create_a_new_rat(world: &mut World, parent: Entity, path: &str, pos: TilePos) {
    let (child, tame) = if is_under(path, RAT) {
        (RAT, false)
    } else if is_under(path, TOM) {
        (BROWN_MOUSE, true)
    } else {
        // `TRAIT_TAMED`: a mouse whose `tameable` is spent.
        (MOUSE, world.get::<super::pets::Tameable>(parent).is_none())
    };
    let Some(baby) = super::spawn::spawn_mob(world, child, pos) else {
        return;
    };
    if tame {
        // `make_tameable` with `TRAIT_TAMED`.
        world
            .entity_mut(baby)
            .remove::<(super::pets::Tameable, CheeseEater)>();
        super::pets::add_faction(world, baby, super::Faction::NEUTRAL);
    }
}

/// A player's mouse eats the cheese it clicks next to it (`mouse/UnarmedAttack`).
fn player_mice(world: &mut World, mut clicks: Local<MessageCursor<crate::click::ClickResolved>>) {
    let clicks: Vec<crate::click::ClickResolved> = clicks
        .read(world.resource::<Messages<crate::click::ClickResolved>>())
        .copied()
        .collect();
    for click in clicks {
        let (mob, target) = (click.mob, click.target);
        if click.modifiers.right
            || !mob_is(world, mob, MOUSE)
            || world.get::<Stat>(mob) != Some(&Stat::Conscious)
            || !is_cheese(world, target)
        {
            continue;
        }
        let near = world
            .get::<TilePos>(mob)
            .zip(world.get::<TilePos>(target))
            .and_then(|(a, b)| a.chebyshev(*b))
            .is_some_and(|d| d <= 1);
        if near {
            consume_cheese(world, mob, target);
        }
    }
}

/// `butterfly/lavaland/temporary/process` (`SSprocessing`, here every tick) and `fadeout`.
// Cost: per tick a pass over the temporary butterflies (none unless a source spawns them).
fn butterflies(world: &mut World) {
    let now = crate::tools::now(world);
    let all: Vec<(Entity, TemporaryButterfly)> = world
        .query::<(Entity, &TemporaryButterfly)>()
        .iter(world)
        .map(|(e, t)| (e, *t))
        .collect();
    for (fly, mut t) in all {
        if let Some(until) = t.fading_until {
            if now >= until {
                world.despawn(fly);
            }
            continue;
        }
        let here = world.get::<TilePos>(fly).copied();
        let near = t.source.is_some_and(|s| {
            world
                .get::<TilePos>(s)
                .zip(here)
                .and_then(|(a, b)| a.chebyshev(b))
                .is_some_and(|d| d <= BUTTERFLY_RANGE)
        });
        match (near, t.despawn_at) {
            (true, Some(_)) => t.despawn_at = None,
            (false, None) => t.despawn_at = Some(now + BUTTERFLY_DESPAWN),
            (false, Some(at)) if now >= at => {
                t.fading_until = Some(now + BUTTERFLY_FADE);
                if world.get::<Appearance>(fly).is_some() {
                    let fade = ss13_shared::animation::AnimationStep {
                        alpha: Some(0),
                        ..ss13_shared::animation::AnimationStep::rest(
                            (BUTTERFLY_FADE * 10.0) as f32,
                        )
                    };
                    crate::animation::play(
                        world,
                        fly,
                        ss13_shared::animation::Animation::Transform(
                            ss13_shared::animation::TransformAnimation {
                                steps: vec![fade],
                                loops: 1,
                            },
                        ),
                    );
                }
            }
            _ => {}
        }
        if let Some(mut c) = world.get_mut::<TemporaryButterfly>(fly) {
            *c = t;
        }
    }
}

/// `butterfly/lavaland/temporary/examine`.
pub fn examine_lines(world: &World, mob: Entity, lines: &mut Vec<crate::examine::Line>) {
    if world.get::<TemporaryButterfly>(mob).is_some() {
        lines.push((Span::Notice, "В ней есть что-то нереальное...".to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frog_venoms_follow_their_types() {
        assert_eq!(
            frog_venom("/mob/living/basic/frog"),
            Some((SPACE_DRUGS, 3.0))
        );
        assert_eq!(
            frog_venom("/mob/living/basic/frog/rare"),
            Some((HALLUCINOGEN, 3.0))
        );
        assert_eq!(
            frog_venom("/mob/living/basic/frog/crazy/rare"),
            Some((HALLUCINOGEN, 3.0))
        );
        assert_eq!(
            frog_venom("/mob/living/basic/frog/rare/toxic"),
            Some((HALLUCINOGEN, 5.0))
        );
        assert_eq!(
            frog_venom("/mob/living/basic/frog/crazy"),
            Some((SPACE_DRUGS, 3.0))
        );
        assert_eq!(frog_venom("/mob/living/basic/crab"), None);
    }

    #[test]
    fn frog_step_sounds() {
        assert_eq!(
            stepped_sound("/mob/living/basic/frog/scream/nonconformist"),
            "sound/mobs/non-humanoids/frog/huuu.ogg"
        );
        assert_eq!(
            stepped_sound("/mob/living/basic/frog/rare/toxic"),
            "modular_bandastation/mobs/sound/frog_scream_3.ogg"
        );
        assert_eq!(
            stepped_sound("/mob/living/basic/frog"),
            "modular_bandastation/mobs/sound/frog_scream_2.ogg"
        );
    }
}
