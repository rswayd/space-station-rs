//! Grenades (server), after tg `/obj/item/grenade` (`code/game/objects/items/grenades/`):
//! `_grenade.dm` (`attack_self`, `arm_grenade`, `detonate`, `change_det_time`,
//! `atom_deconstruct`), `flashbang.dm`, `emgrenade.dm`, `smokebomb.dm`, `syndieminibomb.dm` and
//! `clusterbuster.dm`. C-4 and X-4 (`/obj/item/grenade/c4`) are `crate::explosions::sources`.
//!
//! - Use in hand arms a grenade ([`arm`]): the arm sound, the `_active` icon state, and
//!   [`Armed`] with the game time it goes off (`det_time`, 5 s by default). An armed grenade
//!   goes off wherever it is then (in a hand, in flight, in a bag: tg `get_turf`). A screwdriver
//!   cycles the fuse through `possible_fuse_time`, a multitool asks for one; neither works on an
//!   armed grenade.
//! - [`detonate`]: a used grenade (`GRENADE_USED`) is a dud. Then by kind: the flashbang flashes
//!   and bangs the living mobs that hear it (`bang`: paralysis and knockdown in the sweet spot,
//!   `soundbang_act` by distance, staggering and dropped items further out); the EMP grenade
//!   pulses `empulse(4, 10)`; the smoke grenade lets out `DIAMOND_AREA(4)` nodes of bad smoke
//!   (`crate::effects::smoke`); explosive grenades call `explosion()`
//!   with their `ex_*` ranges and the frag ones fire shrapnel at every tile of the ring at
//!   `shrapnel_radius` (`pellet_cloud`); a clusterbang throws 4-8 payload grenades (35% each
//!   turn into a segment that throws 4-8 more), each armed for 1.5-6 s.
//! - The stingbang (and its mega kind) goes off in the holder's hand tearing that arm off, then
//!   "POP"s the mobs on and next to its tile (paralysis and knockdown by distance; on the tile a
//!   soundbang and 10 brute + 10 burn) and fires stingballs at the ring at 5 (12) tiles. The
//!   rotfrag and rotsting grenades (`primer`) count turns in hand after arming (from 1): shrapnel
//!   (or stingballs) at the ring at `turns / rots_per_mag` tiles, rounded down. Flashbangs and stingbangs
//!   spark (5-9) when they go off.
//! - The large firecracker (`festive.dm`) does not arm by hand: a hot item lights it (the
//!   ignition line, the fuse sound, 3 s), wirecutters take a second off its fuse each (the
//!   `firecracker_20`.. sprites), fire sets it off at once; it goes off with `explosion(-1, -1,
//!   2)`.
//! - A grenade destroyed by a blast goes off (`atom_deconstruct(disassembled = FALSE)`,
//!   [`on_destroyed`]).
//!
//! Cost: one pass over armed grenades per tick, only while any exist.
// shortcut: no clumsy fumbles or sticky tape (`botch_check`: no clumsiness in the port), no
// projectile hit setting a held grenade off (`hit_reaction`), no ranged click throwing an armed
// grenade, no fantasy bonuses, no cosmic fields, no flashbang lights (arming and the flash), no
// stingball embedding, no pellet cloud
// martyrs or aggregate hit messages, no blob damage from smoke; arming is logged to the server
// log, not to admins (`log_bomber`).

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, IconIndex, Opaque, ProjectileData};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Dir, TilePos};
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, ask_world};
use ss13_world::SpatialIndex;

use crate::combat::CombatRng;
use crate::health::{Health, Stat};
use crate::inventory::{CarriedBy, Inventory};
use crate::status_effects::Incap;
use crate::tools::ToolKind;

const GRENADE: &str = "/obj/item/grenade";
const C4: &str = "/obj/item/grenade/c4";
const FLASHBANG: &str = "/obj/item/grenade/flashbang";
const FLASHBANG_CLUSTER: &str = "/obj/item/grenade/flashbang/cluster";
const EMP: &str = "/obj/item/grenade/empgrenade";
const SMOKE: &str = "/obj/item/grenade/smokebomb";
const MINIBOMB: &str = "/obj/item/grenade/syndieminibomb";
const CONCUSSION: &str = "/obj/item/grenade/syndieminibomb/concussion";
const FRAG: &str = "/obj/item/grenade/frag";
const FRAG_MEGA: &str = "/obj/item/grenade/frag/mega";
const CLUSTER: &str = "/obj/item/grenade/clusterbuster";
const BARRIER: &str = "/obj/item/grenade/barrier";
const CLUSTER_SEGMENT: &str = ss13_mapload::runtime::CLUSTERBUSTER_SEGMENT;
const SHRAPNEL: &str = ss13_mapload::runtime::SHRAPNEL;
const SHRAPNEL_MEGA: &str = ss13_mapload::runtime::SHRAPNEL_MEGA;
const STINGBANG: &str = "/obj/item/grenade/stingbang";
const STINGBANG_MEGA: &str = "/obj/item/grenade/stingbang/mega";
const PRIMER: &str = "/obj/item/grenade/primer";
const PRIMER_STING: &str = "/obj/item/grenade/primer/stingbang";
const STINGBALL: &str = ss13_mapload::runtime::STINGBALL;
const STINGBALL_MEGA: &str = ss13_mapload::runtime::STINGBALL_MEGA;
const BOX_DEPLOY: &str = "sound/misc/box_deploy.ogg";
const FIRECRACKER: &str = "/obj/item/grenade/firecracker";
const FUSE_SOUND: &str = "sound/effects/fuse.ogg";
const WIRECUTTER_SOUND: &str = "sound/items/tools/wirecutter.ogg";
/// The firecracker's `det_time` (3 SECONDS).
const FIRECRACKER_DET_TIME: f64 = 3.0;
/// The stingbang's `flashbang_range`, `shrapnel_radius` (mega: 12).
const STINGBANG_RANGE: u32 = 1;
const STINGBANG_SHRAPNEL: u32 = 5;
const STINGBANG_MEGA_SHRAPNEL: u32 = 12;
/// `CLICK_CD_RAPID`, seconds.
const CLICK_CD_RAPID: f64 = 0.2;

const ARM_SOUND: &str = "sound/items/weapons/armbomb.ogg";
const FLASHBANG_SOUND: &str = "sound/items/weapons/flashbang.ogg";
const SMOKE_SOUND: &str = "sound/effects/smoke.ogg";

/// `det_time` of `/obj/item/grenade`, seconds.
const DET_TIME: f64 = 5.0;
/// `possible_fuse_time` (`"Instant"` is 0).
const FUSES: &[f64] = &[0.0, 3.0, 4.0, 5.0];
const FLASHBANG_FUSES: &[f64] = &[3.0, 4.0, 5.0];
/// `flashbang_range`, `sweetspot_divider`.
const FLASHBANG_RANGE: u32 = 7;
const SWEETSPOT_DIVIDER: u32 = 3;
/// `SOUND_MINIMUM_PRESSURE`, kPa.
const SOUND_MINIMUM_PRESSURE: f64 = 10.0;
/// `SOUNDBANG_NORMAL`, `SOUNDBANG_STRONG`, `SOUNDBANG_OVERWHELMING`.
const SOUNDBANG_NORMAL: f32 = 1.0;
const SOUNDBANG_STRONG: f32 = 2.0;
const SOUNDBANG_OVERWHELMING: f32 = 4.0;
/// `soundbang_act`'s default `deafen_pwr` (1.5 SECONDS), and the flashbang's `15` deciseconds.
const DEAFEN: f32 = 1.5;
/// `empulse(src, 4, 10)`.
const EMP_HEAVY: i32 = 4;
const EMP_LIGHT: i32 = 10;
/// `do_smoke(4, ...)`.
const SMOKE_RANGE: u32 = 4;
/// Clusterbang `min_spawned`, `max_spawned`, `segment_chance`, `RANDOM_DETONATE_MIN_TIME` and
/// `RANDOM_DETONATE_MAX_TIME` (deciseconds).
const CLUSTER_MIN: u32 = 4;
const CLUSTER_MAX: u32 = 8;
const SEGMENT_CHANCE: f32 = 35.0;
const RANDOM_DETONATE_DS: (u32, u32) = (15, 60);

/// What a grenade does when it goes off.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Flashbang,
    Emp,
    Smoke,
    /// `ex_dev`, `ex_heavy`, `ex_light`, `ex_flame`; `shrapnel_radius` (0: none) and whether
    /// the shrapnel is the mega kind.
    Explosive {
        boom: [i32; 4],
        shrapnel: u32,
        mega: bool,
    },
    /// `payload`; a segment throws only payloads.
    Cluster {
        payload: String,
        segment: bool,
    },
    /// The chemical grenade casing (`crate::assemblies::chem_grenade`): its beakers mix.
    Chem,
    /// `/obj/item/grenade/barrier` (`crate::defenses::barricades`).
    Barrier,
    /// `/obj/item/grenade/stingbang` (`mega`: its stingballs bounce more, 12 tiles out).
    Stingbang {
        mega: bool,
    },
    /// `/obj/item/grenade/primer`: stingballs (`sting`) or shrapnel, `rots_per_mag` turns a tile.
    Primer {
        sting: bool,
        rots_per_mag: u32,
    },
    /// `/obj/item/grenade/firecracker` (`festive.dm`): lit by a hot item, not by hand.
    Firecracker,
}

/// Which shrapnel a grenade's pellet cloud fires.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pellet {
    Shrapnel,
    ShrapnelMega,
    Stingball,
    StingballMega,
}

/// A grenade's state (tg vars of `/obj/item/grenade`).
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Grenade {
    pub kind: Kind,
    /// `det_time`, seconds.
    pub det_time: f64,
    /// `possible_fuse_time`, seconds.
    pub fuses: &'static [f64],
    /// `dud_flags & GRENADE_USED`.
    pub used: bool,
    /// `type_cluster`: not logged when armed.
    pub cluster: bool,
    /// The primer's `rots` (1 when made).
    pub rots: u32,
}

/// An armed grenade (`active`): it goes off at `at` (game seconds).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Armed {
    pub at: f64,
}

pub use crate::effects::smoke::{Smoke, diamond_area};

/// The multitool's fuse prompt of a grenade.
#[derive(Component, Clone, Copy, Debug)]
pub struct FusePrompt {
    pub grenade: Entity,
}

pub struct GrenadesServerPlugin;

impl Plugin for GrenadesServerPlugin {
    fn build(&self, app: &mut App) {
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // A grenade is armed.
        app.add_click_handler(ClickPhase::AttackSelf, 2000, |w, c| {
            crate::grenades::attack_self(w, c.client, c.mob, c.target)
        });
        // A screwdriver or multitool sets the fuse of the grenade in the other hand.
        app.add_click_handler(ClickPhase::OtherHand, 800, |w, c| {
            c.held
                .is_some_and(|h| crate::grenades::item_interaction(w, c.client, c.mob, h, c.target))
        });
        // A screwdriver or multitool sets a grenade's fuse.
        app.add_click_handler(ClickPhase::HeldOnTarget, 600, |w, c| {
            c.held
                .is_some_and(|h| crate::grenades::item_interaction(w, c.client, c.mob, h, c.target))
        });
        app.add_systems(
            Update,
            (
                detonate_due.run_if(any_with_component::<Armed>),
                fuse_prompt_answers
                    .in_set(ss13_tgui::server::UiSystems::Handle)
                    .after(ss13_tgui::prompt::PromptSystems::Answer),
            ),
        );
    }
}

/// The ported grenade types by `path` (most specific first); `None` for anything else (C-4,
/// the premade chemical grenades and the other families are not ported here).
pub fn kind_of(path: &str) -> Option<(Kind, &'static [f64])> {
    if !is_under(path, GRENADE) || is_under(path, C4) {
        return None;
    }
    let explosive = |boom, shrapnel, mega| Kind::Explosive {
        boom,
        shrapnel,
        mega,
    };
    let kind = if crate::assemblies::chem_grenade::is_casing(path) {
        Kind::Chem
    } else if is_under(path, FIRECRACKER) {
        Kind::Firecracker
    } else if is_under(path, FLASHBANG) {
        return Some((Kind::Flashbang, FLASHBANG_FUSES));
    } else if is_under(path, EMP) {
        Kind::Emp
    } else if is_under(path, SMOKE) {
        Kind::Smoke
    } else if is_under(path, CONCUSSION) {
        // `ex_dev` stays the minibomb's 1.
        explosive([1, 2, 3, 3], 0, false)
    } else if is_under(path, MINIBOMB) {
        explosive([1, 2, 4, 2], 0, false)
    } else if is_under(path, FRAG_MEGA) {
        explosive([0, 1, 3, 4], 12, true)
    } else if is_under(path, FRAG) {
        explosive([0, 1, 3, 4], 4, false)
    } else if is_under(path, BARRIER) {
        Kind::Barrier
    } else if is_under(path, STINGBANG) {
        Kind::Stingbang {
            mega: is_under(path, STINGBANG_MEGA),
        }
    } else if is_under(path, PRIMER) {
        let sting = is_under(path, PRIMER_STING);
        Kind::Primer {
            sting,
            rots_per_mag: if sting { 2 } else { 3 },
        }
    } else if is_under(path, CLUSTER) {
        let segment = is_under(path, CLUSTER_SEGMENT);
        let payload = match path.strip_prefix(CLUSTER).unwrap_or("") {
            "" | "/segment" => FLASHBANG_CLUSTER,
            "/emp" => EMP,
            "/smoke" => SMOKE,
            "/syndieminibomb" => MINIBOMB,
            // Chemical, spawner and slime payloads are not ported.
            _ => return None,
        };
        Kind::Cluster {
            payload: payload.to_owned(),
            segment,
        }
    } else {
        return None;
    };
    Some((kind, FUSES))
}

/// The grenade state of `item`, given on first use from its type.
pub fn grenade(world: &mut World, item: Entity) -> Option<Grenade> {
    if let Some(g) = world.get::<Grenade>(item) {
        return Some(g.clone());
    }
    let path = world.get::<DmItem>(item)?.path.clone();
    let (kind, fuses) = kind_of(&path)?;
    let det_time = if kind == Kind::Firecracker {
        FIRECRACKER_DET_TIME
    } else {
        DET_TIME
    };
    let g = Grenade {
        kind,
        det_time,
        fuses,
        used: false,
        cluster: false,
        rots: 1,
    };
    world.entity_mut(item).insert(g.clone());
    Some(g)
}

fn name_of(world: &World, e: Entity) -> String {
    crate::chem::name_of(world, e)
}

use crate::tools::tell_mob;

/// `/obj/item/grenade/attack_self`: arms it (an armed one ignores it). False for anything that
/// is not a ported grenade.
pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    let Some(g) = grenade(world, item) else {
        return false;
    };
    // `firecracker/attack_self`: "You need to light it manually."
    if g.kind == Kind::Firecracker {
        return true;
    }
    if world.get::<Armed>(item).is_none() {
        arm(world, item, Some((client, mob)), None);
    } else if world
        .get::<Grenade>(item)
        .is_some_and(|g| matches!(g.kind, Kind::Primer { .. }))
    {
        // `/obj/item/grenade/primer/attack_self`: one more turn.
        if let Some(mut g) = world.get_mut::<Grenade>(item) {
            g.rots += 1;
        }
        let at = world.get::<TilePos>(mob).copied();
        crate::hallucination::play_local(world, mob, at, BOX_DEPLOY, 50.0, true);
        let now = world.resource::<Time>().elapsed_secs_f64();
        world
            .entity_mut(mob)
            .insert(crate::combat::NextMove(now + CLICK_CD_RAPID));
    }
    true
}

/// tg `arm_grenade(user, delayoverride)`: goes off `delay` seconds from now (default its
/// `det_time`).
pub fn arm(world: &mut World, item: Entity, user: Option<(Entity, Entity)>, delay: Option<f64>) {
    let Some(g) = grenade(world, item) else {
        return;
    };
    let name = name_of(world, item);
    let pos = crate::explosions::turf_of(world, item);
    if !g.cluster {
        // `log_bomber`.
        info!(
            "{:?} has primed a {name} for detonation at {pos:?}",
            user.map(|(_, mob)| mob)
        );
    }
    if let Some((client, _)) = user {
        let time = crate::cooking::capitalize(&crate::jobs::display_time_text(g.det_time));
        crate::tools::tell(
            world,
            client,
            Span::Warning,
            format!("You prime {name}! {time}!"),
        );
    }
    // `firecracker/arm_grenade`: the fuse at volume 80.
    let (sound, volume) = if g.kind == Kind::Firecracker {
        (FUSE_SOUND, 80.0)
    } else {
        (ARM_SOUND, 60.0)
    };
    if let Some(pos) = pos {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, sound, volume, true),
        );
    }
    // `icon_state = (base_icon_state || initial(icon_state)) + "_active"`.
    if let Some(state) = world
        .get::<DmAtom>(item)
        .map(|a| format!("{}_active", a.icon_state))
    {
        set_icon_state(world, item, &state);
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    world.entity_mut(item).insert(Armed {
        at: now + delay.unwrap_or(g.det_time),
    });
}

/// The item's sprite shows `state` of its own icon (when the icon has it).
fn set_icon_state(world: &mut World, item: Entity, state: &str) {
    let Some(icon) = world.get::<DmAtom>(item).map(|a| a.icon.clone()) else {
        return;
    };
    let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(&icon, state))
    else {
        return;
    };
    if let Some(mut look) = world.get_mut::<Appearance>(item) {
        look.icon_state = id;
    }
    if let Some(mob) = world.get::<CarriedBy>(item).map(|c| c.0) {
        crate::inventory::refresh_look(world, mob);
    }
}

/// Armed grenades whose time came.
// Cost: per tick, one pass over armed grenades (a handful), only while any exist.
fn detonate_due(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let due: Vec<Entity> = world
        .query::<(Entity, &Armed)>()
        .iter(world)
        .filter(|(_, a)| a.at <= now)
        .map(|(e, _)| e)
        .collect();
    for item in due {
        if world.get_entity(item).is_ok() {
            detonate(world, item);
        }
    }
}

/// tg `detonate`: false for a dud (it stays, disarmed) or something that is not a grenade.
pub fn detonate(world: &mut World, item: Entity) -> bool {
    let Some(g) = grenade(world, item) else {
        return false;
    };
    world.entity_mut(item).remove::<Armed>();
    // `chem_grenade/detonate`: nothing before the casing is locked (not even used up).
    if g.kind == Kind::Chem && !crate::assemblies::chem_grenade::ready(world, item) {
        return false;
    }
    if g.used {
        if let Some(state) = world.get::<DmAtom>(item).map(|a| a.icon_state.clone()) {
            set_icon_state(world, item, &state);
        }
        return false;
    }
    if let Some(mut g) = world.get_mut::<Grenade>(item) {
        g.used = true;
    }
    match g.kind {
        Kind::Flashbang => flashbang(world, item),
        Kind::Emp => {
            update_mob(world, item);
            if let Some(epicenter) = crate::explosions::turf_of(world, item) {
                world.write_message(crate::emp::Empulse {
                    epicenter,
                    heavy: EMP_HEAVY,
                    light: EMP_LIGHT,
                });
            }
        }
        Kind::Smoke => {
            update_mob(world, item);
            if let Some(pos) = crate::explosions::turf_of(world, item) {
                crate::sound::playsound(
                    world,
                    crate::sound::PlaySound::new(pos, SMOKE_SOUND, 50.0, true).extrarange(-3.0),
                );
                do_smoke(world, pos, SMOKE_RANGE);
            }
        }
        Kind::Explosive {
            boom: [dev, heavy, light, flame],
            shrapnel,
            mega,
        } => {
            if let Some(pos) = crate::explosions::turf_of(world, item) {
                if shrapnel > 0 {
                    let pellet = if mega {
                        Pellet::ShrapnelMega
                    } else {
                        Pellet::Shrapnel
                    };
                    fire_shrapnel(world, item, pos, shrapnel, pellet);
                }
                let name = name_of(world, item);
                crate::explosions::explosion(
                    world,
                    pos,
                    crate::explosions::Explosion::new(dev, heavy, light)
                        .flame(flame)
                        .cause(&name),
                );
            }
        }
        Kind::Barrier => {
            if let Some(pos) = crate::explosions::turf_of(world, item) {
                crate::defenses::barricades::deploy(world, item, pos);
            }
        }
        Kind::Cluster { payload, segment } => cluster(world, item, &payload, segment),
        Kind::Stingbang { mega } => stingbang(world, item, mega),
        Kind::Primer {
            sting,
            rots_per_mag,
        } => {
            let radius = primer_radius(g.rots, rots_per_mag);
            if radius > 0
                && let Some(pos) = crate::explosions::turf_of(world, item)
            {
                let pellet = if sting {
                    Pellet::Stingball
                } else {
                    Pellet::Shrapnel
                };
                fire_shrapnel(world, item, pos, radius, pellet);
            }
        }
        Kind::Firecracker => {
            update_mob(world, item);
            if let Some(pos) = crate::explosions::turf_of(world, item) {
                let name = name_of(world, item);
                crate::explosions::explosion(
                    world,
                    pos,
                    crate::explosions::Explosion::new(-1, -1, 2).cause(&name),
                );
            }
        }
        // The casing stays (a screwdriver resets its trigger).
        Kind::Chem => {
            crate::assemblies::chem_grenade::splash(world, item);
            return true;
        }
    }
    if world.get_entity(item).is_ok() {
        world.despawn(item);
    }
    true
}

/// `/obj/item/grenade/atom_deconstruct(disassembled = FALSE)`: a grenade (or a C-4 charge)
/// destroyed by a blast goes off.
pub fn on_destroyed(world: &mut World, item: Entity) {
    if crate::explosions::sources::c4_destroyed(world, item) {
        return;
    }
    detonate(world, item);
}

/// Whether `item` is a barrier grenade.
pub fn is_barrier(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, BARRIER))
}

/// tg `update_mob`: a grenade in a mob's hands falls to its feet.
fn update_mob(world: &mut World, item: Entity) {
    let Some(mob) = world.get::<CarriedBy>(item).map(|c| c.0) else {
        return;
    };
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::inventory::put_down(world, item, pos);
    }
}

/// `dropItemToGround` of both held items.
fn drop_hands(world: &mut World, mob: Entity) {
    let (Some(hands), Some(&pos)) = (
        world.get::<Inventory>(mob).map(|i| i.hands),
        world.get::<TilePos>(mob),
    ) else {
        return;
    };
    for item in hands.into_iter().flatten() {
        if !crate::inventory::no_drop(world, item) {
            crate::inventory::put_down(world, item, pos);
        }
    }
}

// --- Flashbang ----------------------------------------------------------------------------

/// `/obj/item/grenade/flashbang/detonate`.
fn flashbang(world: &mut World, item: Entity) {
    update_mob(world, item);
    let Some(pos) = crate::explosions::turf_of(world, item) else {
        return;
    };
    // "Check that there's enough pressure on the detonation turf for the 'bang' part".
    let soundbang = world
        .get_resource::<ss13_atmos::Atmos>()
        .is_none_or(|a| a.pressure(pos).is_some_and(|p| p >= SOUND_MINIMUM_PRESSURE));
    let sparks = world.resource_mut::<CombatRng>().range(5, 9);
    crate::effects::particles::do_sparks(world, sparks, false, pos);
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, FLASHBANG_SOUND, 100.0, true)
            .extrarange(8.0)
            .falloff_exponent(0.9),
    );
    for mob in hearers(world, pos, FLASHBANG_RANGE) {
        bang(world, pos, mob, soundbang);
    }
}

/// The primer's `shrapnel_radius = round(rots / rots_per_mag)` (DM's one-argument `round`
/// floors).
pub fn primer_radius(rots: u32, rots_per_mag: u32) -> u32 {
    rots / rots_per_mag.max(1)
}

/// `/obj/item/grenade/stingbang/detonate`: in a hand it tears that arm off first.
fn stingbang(world: &mut World, item: Entity, mega: bool) {
    use crate::zone::BodyZone;
    if let Some(mob) = world.get::<CarriedBy>(item).map(|c| c.0)
        && let Some(hand) = world
            .get::<Inventory>(mob)
            .and_then(|i| i.hands.iter().position(|&h| h == Some(item)))
    {
        let zone = [BodyZone::LArm, BodyZone::RArm][hand];
        update_mob(world, item);
        let torn = crate::medical::bodyparts::dismember(world, mob, zone, false);
        if let Some(&at) = world.get::<TilePos>(mob) {
            let (user, name) = (crate::security::name_of(world, mob), name_of(world, item));
            let arm = if hand == 0 {
                "левую руку"
            } else {
                "правую руку"
            };
            let (others, own) = if torn {
                (
                    format!("{name} взрывается в руке {user}, разрывая {arm} в клочья!"),
                    format!("{name} взрывается у вас в руке, разрывая вашу {arm} в клочья!"),
                )
            } else {
                (
                    format!("{name} взрывается в руке {user}!"),
                    format!("{name} взрывается у вас в руке!"),
                )
            };
            crate::security::show(
                world,
                at,
                crate::health::COMBAT_MESSAGE_RANGE,
                ss13_shared::chat::ChatChannel::Combat,
                (Span::Danger, others),
                &[(mob, Span::BoldWarning, own)],
            );
        }
    }
    let Some(pos) = crate::explosions::turf_of(world, item) else {
        return;
    };
    let (radius, pellet) = if mega {
        (STINGBANG_MEGA_SHRAPNEL, Pellet::StingballMega)
    } else {
        (STINGBANG_SHRAPNEL, Pellet::Stingball)
    };
    fire_shrapnel(world, item, pos, radius, pellet);
    let sparks = world.resource_mut::<CombatRng>().range(5, 9);
    crate::effects::particles::do_sparks(world, sparks, false, pos);
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, FLASHBANG_SOUND, 50.0, true)
            .extrarange(8.0)
            .falloff_exponent(0.9),
    );
    for mob in hearers(world, pos, STINGBANG_RANGE) {
        pop(world, pos, mob);
    }
}

/// `/obj/item/grenade/stingbang/proc/pop` on `mob`.
fn pop(world: &mut World, at: TilePos, mob: Entity) {
    use crate::health::DamageType;
    if world.get::<Stat>(mob).is_none_or(|s| *s == Stat::Dead) {
        return;
    }
    if crate::sound::can_hear(world, mob) {
        tell_mob(world, mob, Span::Warning, "POP");
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let distance = at.chebyshev(pos).unwrap_or(0);
    let d = distance.max(1) as f32;
    if crate::vision::flash_act(world, mob, 1, false, false, 2.5) {
        // `Paralyze(max(10 / distance, 5))`, `Knockdown(max(100 / distance, 60))` (ds).
        crate::status_effects::apply(world, mob, Incap::Paralyze, (10.0 / d).max(5.0) / 10.0);
        crate::status_effects::knockdown(world, mob, (100.0 / d).max(60.0) / 10.0, 0.0);
    }
    if distance > 0 {
        return;
    }
    crate::status_effects::apply(world, mob, Incap::Paralyze, 2.0);
    crate::status_effects::knockdown(world, mob, 20.0, 0.0);
    if crate::sound::can_hear(world, mob) {
        // `soundbang_act(SOUNDBANG_NORMAL, 200, 10, 15)`.
        crate::explosions::ex_act::soundbang_act(world, mob, SOUNDBANG_NORMAL, 20.0, 10.0, DEAFEN);
    }
    crate::mobs::defense::hurt(world, mob, DamageType::Brute, 10.0, None);
    crate::mobs::defense::hurt(world, mob, DamageType::Burn, 10.0, None);
    tell_mob(
        world,
        mob,
        Span::BoldWarning,
        "Взрыв стингбэнга оставляет на вас ушибы и ожоги!",
    );
}

/// `get_hearers_in_view(range, turf)`: the living mobs on the tiles seen from `pos`.
pub(crate) fn hearers(world: &World, pos: TilePos, range: u32) -> Vec<Entity> {
    let index = world.resource::<SpatialIndex>();
    let opaque = |p: TilePos| {
        index
            .on_tile(p)
            .iter()
            .any(|&e| world.get::<Opaque>(e).is_some())
    };
    let seen = crate::sound::hearing_view(pos, range as f32, opaque, |p| index.in_bounds(p));
    index
        .in_radius(pos, range)
        .filter(|&e| {
            world.get::<Health>(e).is_some()
                && world.get::<TilePos>(e).is_some_and(|p| seen.contains(p))
        })
        .collect()
}

/// `clamp(ceil(flashbang_range / sweetspot_divider), 0, flashbang_range)`.
pub fn sweetspot(range: u32) -> u32 {
    range.div_ceil(SWEETSPOT_DIVIDER).min(range)
}

/// `/obj/item/grenade/flashbang/proc/bang` on `mob`.
fn bang(world: &mut World, at: TilePos, mob: Entity, soundbang: bool) {
    if world.get::<Stat>(mob).is_none_or(|s| *s == Stat::Dead) {
        return;
    }
    let hears = crate::sound::can_hear(world, mob);
    if hears {
        tell_mob(world, mob, Span::Warning, "BANG");
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let distance = at.chebyshev(pos).unwrap_or(0);
    let d = distance.max(1) as f32;
    let sweet = sweetspot(FLASHBANG_RANGE);
    // Flash: `flash_act(affect_silicon = 1)`.
    if crate::vision::flash_act(world, mob, 1, false, false, 2.5) {
        let silicon = world.get::<crate::silicon::Silicon>(mob).is_some();
        if distance <= sweet || silicon {
            // `Paralyze(max(20 / distance, 5))`, `Knockdown(max(200 / distance, 60))` (ds).
            crate::status_effects::apply(world, mob, Incap::Paralyze, (20.0 / d).max(5.0) / 10.0);
            crate::status_effects::knockdown(world, mob, (200.0 / d).max(60.0) / 10.0, 0.0);
        } else {
            // `adjust_dizzy_up_to(max(200 / distance, 5), 20 SECONDS)` (ds).
            crate::status_effects::adjust_timed(
                world,
                mob,
                crate::status_effects::Timed::Dizziness,
                (200.0 / d).max(5.0) / 10.0,
                Some(20.0),
            );
        }
        drop_hands(world, mob);
    }
    // Bang.
    if !soundbang && distance > 0 {
        return;
    }
    // `get_ear_protection(ignore_deafness = FALSE)`: the deaf are fully protected.
    if !hears {
        return;
    }
    let ear = |world: &mut World, max: u32| world.resource_mut::<CombatRng>().range(0, max) as f32;
    let ear_soundbang = crate::explosions::ex_act::soundbang_act;
    if distance == 0 {
        ear_soundbang(world, mob, SOUNDBANG_OVERWHELMING, 20.0, 10.0, DEAFEN);
        return;
    }
    // "Adds more stun as to not prime n' pull".
    if distance <= 1 {
        ear_soundbang(world, mob, SOUNDBANG_STRONG, 3.0, 5.0, DEAFEN);
        return;
    }
    if distance <= sweet {
        let damage = ear(world, 5);
        ear_soundbang(
            world,
            mob,
            SOUNDBANG_NORMAL,
            (20.0 / d).max(6.0),
            damage,
            DEAFEN,
        );
        return;
    }
    let damage = ear(world, 2);
    if ear_soundbang(world, mob, SOUNDBANG_NORMAL, 0.0, damage, DEAFEN) <= 0.0 {
        return;
    }
    // `adjust_staggered_up_to(max(200 / distance, 5), 10 SECONDS)`.
    let dead = crate::status_effects::cannot_stagger(world, mob);
    if let Some(mut e) = crate::status_effects::effects_mut(world, mob) {
        e.adjust_staggered_up_to((200.0 / d).max(5.0) / 10.0, 10.0, dead);
    }
    drop_hands(world, mob);
}

// --- Smoke --------------------------------------------------------------------------------

/// `do_smoke(range, location)` of the bad smoke (smoke grenades, the smoke spell).
pub(crate) fn do_smoke(world: &mut World, origin: TilePos, range: u32) {
    crate::effects::smoke::do_smoke(
        world,
        range,
        origin,
        None,
        crate::effects::smoke::SmokeKind::Bad,
    );
}

// --- Shrapnel -----------------------------------------------------------------------------

/// `/obj/projectile/bullet/shrapnel` (and `/mega`) with the `/obj/projectile/bullet` and
/// `/obj/projectile` defaults it inherits.
pub fn shrapnel_data(mega: bool) -> ProjectileData {
    ProjectileData {
        path: if mega { SHRAPNEL_MEGA } else { SHRAPNEL }.to_owned(),
        damage: 14.0,
        damage_type: "brute".into(),
        armor_flag: "bullet".into(),
        weak_against_armour: true,
        speed: 1.25,
        range: if mega { 45.0 } else { 20.0 },
        pass_flags: crate::projectile::PASSTABLE,
        accurate_range: 100.0,
        accuracy_falloff: 7.0,
        ricochets_max: if mega { 6 } else { 2 },
        ricochet_chance: if mega { 130.0 } else { 70.0 },
        ricochet_decay_chance: if mega { 0.9 } else { 0.7 },
        ricochet_decay_damage: 0.7,
        ricochet_incidence_leeway: if mega { 0.0 } else { 60.0 },
        wound_bonus: 30.0,
        wound_falloff_tile: -5.0,
        // `SHARP_EDGED`.
        sharpness: 1,
        ..default()
    }
}

/// `/obj/projectile/bullet/pellet/stingball` (and `/mega`) with what it inherits from
/// `/obj/projectile/bullet/pellet`, `/obj/projectile/bullet` and `/obj/projectile`.
pub fn stingball_data(mega: bool) -> ProjectileData {
    ProjectileData {
        path: if mega { STINGBALL_MEGA } else { STINGBALL }.to_owned(),
        damage: 3.0,
        stamina: 8.0,
        damage_type: "brute".into(),
        armor_flag: "bullet".into(),
        speed: 1.25,
        range: 50.0,
        pass_flags: crate::projectile::PASSTABLE,
        accurate_range: 100.0,
        accuracy_falloff: 7.0,
        ricochets_max: if mega { 6 } else { 4 },
        ricochet_chance: if mega { 110.0 } else { 66.0 },
        ricochet_decay_chance: 1.0,
        ricochet_decay_damage: 0.9,
        ricochet_incidence_leeway: 0.0,
        damage_falloff_tile: -0.25,
        wound_falloff_tile: -5.0,
        // `SHARP_POINTY`.
        sharpness: 2,
        ..default()
    }
}

/// The tiles of the square ring `radius` tiles out (`RANGE_TURFS(r) - RANGE_TURFS(r - 1)`).
pub fn ring(center: TilePos, radius: u32) -> Vec<TilePos> {
    let r = radius as i32;
    let mut out = Vec::new();
    for dy in -r..=r {
        for dx in -r..=r {
            if dx.abs().max(dy.abs()) == r {
                out.push(TilePos::new(center.x + dx, center.y + dy, center.z));
            }
        }
    }
    out
}

/// `pellet_cloud/create_blast_pellets`: one pellet at every tile of the ring.
fn fire_shrapnel(world: &mut World, grenade: Entity, pos: TilePos, radius: u32, pellet: Pellet) {
    let data = match pellet {
        Pellet::Shrapnel => shrapnel_data(false),
        Pellet::ShrapnelMega => shrapnel_data(true),
        Pellet::Stingball => stingball_data(false),
        Pellet::StingballMega => stingball_data(true),
    };
    for target in ring(pos, radius) {
        crate::projectile::fire(
            world,
            crate::projectile::Shot {
                data: &data,
                firer: grenade,
                from: pos,
                target: None,
                target_pos: target,
                zone: crate::zone::BodyZone::Chest,
                hit_prone: true,
                pixel: [0, 0],
                deviation: 0.0,
                fired_from: Some(grenade),
            },
        );
    }
}

// --- Clusterbang --------------------------------------------------------------------------

/// How a clusterbang splits: `(payloads, segments)` from `rand(min, max)` payloads, each of
/// which turns into a segment with `segment_chance` (`roll` is DM `prob`).
pub fn cluster_split(spawned: u32, mut roll: impl FnMut() -> bool) -> (u32, u32) {
    let mut payloads = spawned;
    let mut segments = 0;
    for _ in 0..spawned {
        if roll() {
            segments += 1;
            payloads -= 1;
        }
    }
    (payloads, segments)
}

/// `/obj/item/grenade/clusterbuster/detonate` (and the segment's).
fn cluster(world: &mut World, item: Entity, payload: &str, segment: bool) {
    update_mob(world, item);
    let Some(pos) = crate::explosions::turf_of(world, item) else {
        return;
    };
    let spawned = world
        .resource_mut::<CombatRng>()
        .range(CLUSTER_MIN, CLUSTER_MAX);
    let (payloads, segments) = if segment {
        (spawned, 0)
    } else {
        cluster_split(spawned, || {
            world.resource_mut::<CombatRng>().chance(SEGMENT_CHANCE)
        })
    };
    for _ in 0..segments {
        // `new /obj/item/grenade/clusterbuster/segment(drop_location(), src)`.
        let kind = Kind::Cluster {
            payload: payload.to_owned(),
            segment: true,
        };
        spawn_armed(world, CLUSTER_SEGMENT, pos, Some(kind));
    }
    for _ in 0..payloads {
        spawn_armed(world, payload, pos, None);
    }
    let name = name_of(world, item);
    info!("{name} at {pos:?} split into {payloads} payloads and {segments} segments");
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, ARM_SOUND, 75.0, true).extrarange(-3.0),
    );
}

/// A payload or segment: armed for 1.5-6 s (`type_cluster`), it scatters 1-4 random steps.
// shortcut: tg's payload spawner steps itself between payloads (`step_away(src, loc)`); here
// each payload takes its own random steps.
fn spawn_armed(world: &mut World, path: &str, pos: TilePos, kind: Option<Kind>) {
    let Some(e) = crate::construction::spawn_obj(world, path, pos) else {
        return;
    };
    let Some(mut g) = grenade(world, e) else {
        return;
    };
    if let Some(kind) = kind {
        g.kind = kind;
    }
    g.cluster = true;
    let (ds, steps) = {
        let mut rng = world.resource_mut::<CombatRng>();
        (
            rng.range(RANDOM_DETONATE_DS.0, RANDOM_DETONATE_DS.1),
            rng.range(1, 4),
        )
    };
    let now = world.resource::<Time>().elapsed_secs_f64();
    world.entity_mut(e).insert((
        g,
        Armed {
            at: now + f64::from(ds) / 10.0,
        },
    ));
    for _ in 0..steps {
        let dir = Dir::DMI_ORDER[world.resource_mut::<CombatRng>().range(0, 7) as usize];
        let _ = crate::pull::step_once(world, e, dir, None);
    }
}

// --- Fuse ---------------------------------------------------------------------------------

/// The screwdriver's `change_det_time()`: the next of `fuses` after `current` (the first when
/// `current` is the last or not among them).
pub fn next_fuse(fuses: &[f64], current: f64) -> f64 {
    let next = fuses
        .iter()
        .position(|&f| f == current)
        .map_or(0, |i| i + 1);
    fuses
        .get(next)
        .or(fuses.first())
        .copied()
        .unwrap_or(DET_TIME)
}

fn fuse_message(det_time: f64) -> String {
    if det_time <= 0.0 {
        "You modify the time delay. It's set to be instantaneous.".to_owned()
    } else {
        format!(
            "You modify the time delay. It's set for {}.",
            crate::jobs::display_time_text(det_time)
        )
    }
}

/// `screwdriver_act` and `multitool_act` of a grenade held in the other hand or next to the
/// user. False when `held` is not one of those tools or `target` is not a ported grenade.
pub fn item_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    if firecracker_interaction(world, client, mob, held, target) {
        return true;
    }
    let Some((tool, _)) = crate::tools::tool_of(world, held) else {
        return false;
    };
    if !matches!(tool, ToolKind::Screwdriver | ToolKind::Multitool) {
        return false;
    }
    let Some(g) = grenade(world, target) else {
        return false;
    };
    if world.get::<Armed>(target).is_some() {
        return false;
    }
    if tool == ToolKind::Screwdriver {
        let det_time = next_fuse(g.fuses, g.det_time);
        if let Some(mut g) = world.get_mut::<Grenade>(target) {
            g.det_time = det_time;
        }
        crate::tools::tell(world, client, Span::Notice, fuse_message(det_time));
        return true;
    }
    let items = g
        .fuses
        .iter()
        .map(|&f| {
            if f <= 0.0 {
                "Instant".to_owned()
            } else {
                format!("{f}")
            }
        })
        .collect();
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Detonation Timer",
            "Please enter a new detonation time",
            PromptKind::List {
                items,
                default: None,
            },
        ),
    );
    world
        .entity_mut(prompt)
        .insert(FusePrompt { grenade: target });
    true
}

/// `firecracker/item_interaction` (a hot item lights it) and `wirecutter_act` (a second off the
/// fuse, down to none). False when `target` is no firecracker or the tool does neither.
fn firecracker_interaction(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
) -> bool {
    if world
        .get::<DmItem>(target)
        .is_none_or(|i| !is_under(&i.path, FIRECRACKER))
        || grenade(world, target).is_none()
    {
        return false;
    }
    if world.get::<Armed>(target).is_some() {
        return false;
    }
    let (user, what) = (name_of(world, mob), name_of(world, target));
    if let Some(text) = crate::smoking::ignition_text(world, held, &user, &what) {
        crate::chem::visible(world, mob, &text, &text, Span::Notice);
        arm(world, target, Some((client, mob)), None);
        return true;
    }
    if crate::tools::tool_of(world, held).map(|(t, _)| t) != Some(ToolKind::Wirecutters) {
        return false;
    }
    let det_time = world.get::<Grenade>(target).map_or(0.0, |g| g.det_time);
    if det_time <= 0.0 {
        crate::tools::tell(
            world,
            client,
            Span::Danger,
            "You've already removed all of the fuse!",
        );
        return true;
    }
    let det_time = (det_time - 1.0).max(0.0);
    if let Some(mut g) = world.get_mut::<Grenade>(target) {
        g.det_time = det_time;
    }
    let tool = name_of(world, held);
    crate::tools::tell(
        world,
        client,
        Span::Notice,
        format!("You shorten the fuse of {what} with {tool}."),
    );
    if let Some(pos) = crate::explosions::turf_of(world, target) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, WIRECUTTER_SOUND, 20.0, true),
        );
    }
    // `icon_state = initial(icon_state) + "_[det_time]"` (deciseconds).
    if let Some(state) = world
        .get::<DmAtom>(target)
        .map(|a| format!("{}_{}", a.icon_state, (det_time * 10.0).round() as i64))
    {
        set_icon_state(world, target, &state);
    }
    true
}

/// `firecracker/fire_act`: it goes off. True when `thing` is a firecracker.
pub fn fire_act(world: &mut World, thing: Entity) -> bool {
    if world
        .get::<DmItem>(thing)
        .is_none_or(|i| !is_under(&i.path, FIRECRACKER))
    {
        return false;
    }
    detonate(world, thing);
    true
}

/// The multitool's answer, checked now (`can_perform_action`): the grenade in the user's hands
/// or next to it, not armed.
fn fuse_prompt_answers(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, actor, answer) in answers {
        let Some(FusePrompt { grenade }) = world.get::<FusePrompt>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Item(i)) = answer else {
            continue;
        };
        if world.get::<Armed>(grenade).is_some() || !within_reach(world, actor, grenade) {
            continue;
        }
        let Some(&fuse) = world.get::<Grenade>(grenade).and_then(|g| g.fuses.get(i)) else {
            continue;
        };
        // `change_det_time(time)`: `clamp(time SECONDS, 0, 5 SECONDS)`.
        let det_time = fuse.clamp(0.0, DET_TIME);
        if let Some(mut g) = world.get_mut::<Grenade>(grenade) {
            g.det_time = det_time;
        }
        crate::tools::tell(world, client, Span::Notice, fuse_message(det_time));
    }
}

/// Held by `mob`, or on a tile next to it.
fn within_reach(world: &World, mob: Entity, item: Entity) -> bool {
    if world.get::<CarriedBy>(item).is_some_and(|c| c.0 == mob) {
        return true;
    }
    match (world.get::<TilePos>(mob), world.get::<TilePos>(item)) {
        (Some(&a), Some(&b)) => a.chebyshev(b).is_some_and(|d| d <= 1),
        _ => false,
    }
}

/// `/obj/item/grenade/examine`: the timer.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    // `display_timer = (stage == GRENADE_READY)` of the chemical grenade.
    if crate::assemblies::chem_grenade::hides_timer(world, target) {
        return;
    }
    let det_time = match world.get::<Grenade>(target) {
        Some(g) => g.det_time,
        None => match world.get::<DmItem>(target).and_then(|d| kind_of(&d.path)) {
            Some((Kind::Firecracker, _)) => FIRECRACKER_DET_TIME,
            Some(_) => DET_TIME,
            None => return,
        },
    };
    let line = if det_time > 0.0 {
        format!(
            "The timer is set to {}.",
            crate::jobs::display_time_text(det_time)
        )
    } else {
        "It is set for instant detonation.".to_owned()
    };
    lines.push((Span::Plain, line));
    if is_barrier(world, target) {
        lines.push((Span::Notice, "Alt-клик — переключить режим.".to_owned()));
    }
    if world.get::<Grenade>(target).is_some_and(|g| g.used) {
        lines.push((
            Span::Warning,
            "It looks like it's already been used.".to_owned(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_follow_the_type_tree() {
        assert_eq!(
            kind_of("/obj/item/grenade/firecracker").map(|k| k.0),
            Some(Kind::Firecracker)
        );
        assert_eq!(
            kind_of("/obj/item/grenade/flashbang/cluster").map(|k| k.0),
            Some(Kind::Flashbang)
        );
        assert_eq!(
            kind_of("/obj/item/grenade/syndieminibomb/concussion").map(|k| k.0),
            Some(Kind::Explosive {
                boom: [1, 2, 3, 3],
                shrapnel: 0,
                mega: false
            })
        );
        assert_eq!(
            kind_of("/obj/item/grenade/clusterbuster/emp").map(|k| k.0),
            Some(Kind::Cluster {
                payload: EMP.into(),
                segment: false
            })
        );
        assert_eq!(kind_of("/obj/item/grenade/clusterbuster/inferno"), None);
        assert_eq!(kind_of("/obj/item/grenade/c4/x4"), None);
        assert_eq!(
            kind_of("/obj/item/grenade/chem_grenade").map(|k| k.0),
            Some(Kind::Chem)
        );
        assert_eq!(kind_of("/obj/item/grenade/chem_grenade/metalfoam"), None);
        assert_eq!(kind_of("/obj/item/toy"), None);
        assert_eq!(
            kind_of("/obj/item/grenade/stingbang/mega").map(|k| k.0),
            Some(Kind::Stingbang { mega: true })
        );
        assert_eq!(
            kind_of("/obj/item/grenade/primer/stingbang").map(|k| k.0),
            Some(Kind::Primer {
                sting: true,
                rots_per_mag: 2
            })
        );
    }

    #[test]
    fn a_primer_grows_a_tile_every_few_turns() {
        // Armed and never turned: `round(1 / 3)` is no shrapnel at all.
        assert_eq!(primer_radius(1, 3), 0);
        assert_eq!(primer_radius(5, 3), 1);
        assert_eq!(primer_radius(6, 3), 2);
        assert_eq!(primer_radius(5, 2), 2);
        // Stingballs hurt little and bounce far more than shrapnel.
        let sting = stingball_data(false);
        assert_eq!(
            (sting.damage, sting.stamina, sting.ricochets_max),
            (3.0, 8.0, 4)
        );
        assert_eq!(stingball_data(true).ricochets_max, 6);
    }

    #[test]
    fn screwdriver_cycles_the_fuse() {
        assert_eq!(next_fuse(FUSES, 5.0), 0.0);
        assert_eq!(next_fuse(FUSES, 0.0), 3.0);
        assert_eq!(next_fuse(FUSES, 3.0), 4.0);
        assert_eq!(next_fuse(FLASHBANG_FUSES, 5.0), 3.0);
        // Not in the list: the first.
        assert_eq!(next_fuse(FLASHBANG_FUSES, 0.0), 3.0);
    }

    #[test]
    fn flashbang_sweetspot_and_smoke_area() {
        assert_eq!(sweetspot(7), 3);
        assert_eq!(sweetspot(1), 1);
        assert_eq!(diamond_area(4), 41);
        assert_eq!(diamond_area(0), 1);
    }

    #[test]
    fn shrapnel_ring_is_the_outer_square() {
        let c = TilePos::new(10, 10, 1);
        let tiles = ring(c, 4);
        assert_eq!(tiles.len(), 81 - 49);
        assert!(tiles.iter().all(|t| c.chebyshev(*t) == Some(4)));
        assert_eq!(ring(c, 1).len(), 8);
    }

    #[test]
    fn clusterbang_segments_take_from_the_payloads() {
        assert_eq!(cluster_split(6, || false), (6, 0));
        assert_eq!(cluster_split(6, || true), (0, 6));
        let mut flip = false;
        assert_eq!(
            cluster_split(4, || {
                flip = !flip;
                flip
            }),
            (2, 2)
        );
    }
}
