//! The secbot family's own parts and the smaller kinds (server), after tg
//! `code/modules/mob/living/basic/bots/` `ed209/`, `honkbots/`, `secbot/super_beepsky*.dm`,
//! `hygienebot/`, `vibebot/` and `dedbot.dm`:
//!
//! - ED-209 (`ed209.bt.json`): shoots its target (a disabler beam, a laser once emagged; 3 s
//!   apart, up to 9 tiles, keeping 2–3 tiles away); a downed target is stunned and cuffed with
//!   zipties like a securitron.
//! - Honkbot (`honkbot.bt.json`): hunts like a securitron, with an air horn and fake zipties;
//!   celebrates with clowns (5 s search, a honk); someone stepping onto it while it hunts slips
//!   (70%: 6 s knockdown, 3 s paralysis, "Хонк...").
//! - General Beepsky (`super_beepsky`): hunts like a securitron but cuts with its energy swords
//!   (30 brute, a random zone), never arrests; its target stepping onto it is cut too.
//! - Securitrons trip a mob that steps onto them while their target is out of reach.
//! - Hygienebot (`hygienebot.bt.json`): finds a human with blood on what they wear or hold (anyone
//!   once emagged) within 5 tiles (5 s), chases them onto their tile (bots path through people:
//!   `PASSMOB`), with trash talk from the 5th try, 4 s apart; then sprays for 3 s everything on
//!   its tile, what steps in and who it drives over: water washes (`/mob/living/carbon/wash`:
//!   the body, held items and the worn ones nothing covers) and puts out fire, an emagged one's
//!   flames set things alight (`fire_act`).
//! - Honkbot slipping (`honkbot_slip.bt.json`): a banana peel or soap and a human in view, it
//!   grabs the human, drags them onto it, steps away (the victim follows onto the slippery
//!   tile), lets go and flips; the one let go is ignored for a minute.
//! - Dedbot (`dedbot.bt.json`): hunts the living within 2 tiles that are not of its faction and
//!   slashes everything around it (18 brute each, 0.5 s); it dies into robot gibs.
//! - Vibebot (`vibebot.bt.json`): finds a human with a mind in a bad mood within 5 tiles (5 s),
//!   plays its cheering song (the grim one once emagged) on its synthesizer for 10 s, goes next
//!   to them and vibes: a random colour (grey once emagged) on itself and its light, the party
//!   moodlet of the humans next to it (every 30 s), a celebration emote and a flip.
// shortcut: no ED-209 tackle (an emagged sentient one's ability) or sheriff lines; General
// Beepsky blocks nothing.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, Span};
use ss13_world::{Moved, SpatialIndex, WorldSystems};

use super::ai::{
    BotCond, BotLeaf, DELAY_FAIL, DELAY_SUCCEED, FAIL, RUNNING, SUCCEED, blacklist, bot, bot_leaf,
    dist, ignored, is_human, move_to, par, paralyzed, patrol, pick, respond_to_summon,
    salute_authority, search,
};
use super::{BOT_HUNT, Bot, BotKind, HONKBOT_MODE_SLIP, bot_name, speak};
use crate::health::{DEFAULT_MESSAGE_RANGE, DamageType, Health, Stat};
use crate::inventory::Inventory;
use crate::mobs::ai::behaviors::{Behavior, FIND_TARGET_RATE, Perform, Strategy, can_see};
use crate::mobs::ai::bt::{Abort, Cond, Node, decorator, leaf, selector, sequence, subplan};
use crate::mobs::ai::movement::{Target, can_step, dir_towards};
use crate::mobs::ai::{AiCtx, Key, Value};
use crate::security::show;
use crate::status_effects::Incap;
use crate::zone::BodyZone;

pub const HONK_LAUGH: &str = "sound/mobs/non-humanoids/honkbot/honkbot_evil_laugh.ogg";
pub const BIKEHORN: &str = "sound/items/bikehorn.ogg";
pub const AIRHORN: &str = "sound/items/airhorn/airhorn.ogg";
pub const EGLOVES: &str = "sound/items/weapons/egloves.ogg";
const LASER: &str = "sound/items/weapons/laser.ogg";
const BLADE: &str = "sound/items/weapons/blade1.ogg";
const BLADESLICE: &str = "sound/items/weapons/bladeslice.ogg";
const DRILL: &str = "sound/items/weapons/drill.ogg";
/// The guns whose first shot is the ED-209's (`projectile_type`, `emagged_projectile_type`).
const DISABLER: &str = "/obj/item/gun/energy/disabler";
const LASER_GUN: &str = "/obj/item/gun/energy/laser";
/// `ranged_attacks` `cooldown_time`, `basic_ranged_attack` `max_range`.
const SHOOT_COOLDOWN: f64 = 3.0;
const SHOOT_RANGE: u32 = 9;
/// `BB_RANGED_SKIRMISH_MIN_DISTANCE`, `_MAX_DISTANCE`.
const SKIRMISH_MIN: u32 = 2;
const SKIRMISH_MAX: u32 = 3;
/// The energy saber's `force` lit.
const SABER_FORCE: f32 = 30.0;
/// Honkbot slippery component: `knockdown`, `paralyze`.
const SLIP_KNOCKDOWN: f32 = 6.0;
const SLIP_PARALYZE: f32 = 3.0;
/// Hygienebot: `WASH_PERIOD`, `BOT_ANGER_THRESHOLD`, `BOT_FRUSTRATION_LIMIT`.
const WASH_SECS: f64 = 3.0;
const ANGER_THRESHOLD: f64 = 5.0;
const FRUSTRATION_LIMIT: f64 = 8.0;
/// Dedbot: `BB_AGGRO_RANGE`, the exenterate `damage_dealt` and cooldown.
const DED_AGGRO: u32 = 2;
const DED_DAMAGE: f32 = 18.0;
const DED_COOLDOWN: f64 = 0.5;

/// The leaves of these kinds.
#[derive(Debug)]
pub enum SecLeaf {
    /// `basic_ranged_attack` of the ED-209.
    Shoot,
    /// `maintain_distance` (2–3 tiles).
    KeepDistance,
    /// `update_interaction_target` of `BB_CLOWN_FRIEND` (5 s).
    FindClown,
    /// `play_with_clown`.
    PlayWithClown,
    /// `hygiene_wash` (5 s).
    FindUnwashed,
    /// `wash_target`.
    Wash,
    /// `commence_trashtalk`.
    TrashTalk,
    /// The dedbot's `update_combat_targets` (aggro range 2).
    FindVictim,
    /// `exenterate`.
    Slash,
    /// The vibebot's `update_interaction_target` of `BB_VIBEBOT_PARTY_TARGET` (5 s).
    FindPartyFriend,
    /// `vibebot_party`.
    Party,
    /// The honkbot's `update_interaction_target` of `BB_SLIPPERY_TARGET` (5 s) and of
    /// `BB_SLIP_TARGET`.
    FindSlippery,
    FindSlipVictim,
    /// `grab_target` of `BB_SLIP_TARGET`.
    Grab,
    /// `release_and_slip`: a step away (the victim is dragged onto the slippery thing), then
    /// the release.
    ReleaseAndSlip {
        stepped: bool,
    },
    /// `perform_emote` "flip".
    Flip,
}

impl SecLeaf {
    pub fn cooldown(&self) -> f64 {
        match self {
            Self::Shoot => SHOOT_COOLDOWN,
            Self::FindClown | Self::FindUnwashed | Self::FindPartyFriend | Self::FindSlippery => {
                5.0
            }
            Self::Slash => DED_COOLDOWN,
            _ => 0.0,
        }
    }

    pub fn perform(&mut self, ctx: &mut AiCtx) -> Perform {
        match self {
            Self::Shoot => shoot(ctx),
            Self::KeepDistance => keep_distance(ctx),
            Self::FindClown => find_clown(ctx),
            Self::PlayWithClown => play_with_clown(ctx),
            Self::FindUnwashed => find_unwashed(ctx),
            Self::Wash => wash_target(ctx),
            Self::TrashTalk => trash_talk(ctx),
            Self::FindVictim => find_victim(ctx),
            Self::Slash => slash(ctx),
            Self::FindPartyFriend => find_party_friend(ctx),
            Self::Party => party(ctx),
            Self::FindSlippery => find_slippery(ctx),
            Self::FindSlipVictim => find_slip_victim(ctx),
            Self::Grab => grab(ctx),
            Self::ReleaseAndSlip { stepped } => release_and_slip(ctx, stepped),
            Self::Flip => {
                crate::speech::run_emote(ctx.world, ctx.pawn, "flip");
                SUCCEED
            }
        }
    }

    pub fn finish(&mut self, ctx: &mut AiCtx, succeeded: bool) {
        match self {
            Self::ReleaseAndSlip { stepped } => *stepped = false,
            Self::PlayWithClown | Self::Party => {
                if let Some(t) = ctx.bb.entity(Key::FriendTarget) {
                    blacklist(ctx, t);
                }
                ctx.bb.clear(Key::FriendTarget);
            }
            Self::Wash => {
                ctx.bb.clear(Key::CurrentTarget);
                let frustration = frustration(ctx);
                ctx.bb.set(Key::WashFrustration, Value::Time(0.0));
                if succeeded && frustration > ANGER_THRESHOLD {
                    let line = pick(ctx, &super::voice::HYGIENE_DONE);
                    speak(ctx.world, ctx.pawn, line, false);
                }
            }
            _ => {}
        }
    }
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            stepped_onto.after(WorldSystems::Movement),
            vibe_songs,
            slip_grabs,
        ),
    );
}

/// The bot kinds whose controllers are here.
pub fn tree(path: &str) -> Option<Node> {
    let root = |p: &str| format!("/datum/ai_controller/basic_controller/bot{p}");
    Some(if is_under(path, &root("/ed209")) {
        ed209()
    } else if is_under(path, &root("/honkbot")) {
        honkbot()
    } else if is_under(path, &root("/secbot/super_beepsky")) {
        super::ai::secbot_tree()
    } else if is_under(path, &root("/hygienebot")) {
        hygienebot()
    } else if is_under(path, &root("/dedbot")) {
        dedbot()
    } else if is_under(path, &root("/vibebot")) {
        vibebot()
    } else {
        return None;
    })
}

fn sec_leaf(l: SecLeaf) -> Node {
    bot_leaf(BotLeaf::Sec(l))
}

/// `ed209.bt.json`.
fn ed209() -> Node {
    let stunned = decorator(
        Cond::Bot(BotCond::TargetDown),
        false,
        Abort::Both,
        crate::mobs::ai::bt::parallel(
            vec![
                subplan(bot_leaf(BotLeaf::SecAttack), true, true, 0.0),
                move_to(Key::CurrentTarget, 1),
            ],
            crate::mobs::ai::bt::ParallelOpts {
                repeat_secondary: true,
                finish_on_primary: true,
                ..crate::mobs::ai::bt::ParallelOpts::default()
            },
        ),
    );
    let shooting = crate::mobs::ai::bt::parallel(
        vec![
            subplan(sec_leaf(SecLeaf::Shoot), true, true, 0.0),
            sec_leaf(SecLeaf::KeepDistance),
        ],
        crate::mobs::ai::bt::ParallelOpts {
            repeat_secondary: true,
            finish_on_primary: true,
            ..crate::mobs::ai::bt::ParallelOpts::default()
        },
    );
    selector(vec![
        respond_to_summon(),
        par(
            vec![
                selector(vec![
                    decorator(
                        Cond::KeySet(Key::CurrentTarget),
                        false,
                        Abort::Both,
                        selector(vec![stunned, shooting]),
                    ),
                    patrol(),
                ]),
                bot_leaf(BotLeaf::AcquireCriminal),
            ],
            FIND_TARGET_RATE,
            true,
        ),
    ])
}

/// `honkbot_slip.bt.json`: drag someone onto a banana peel or soap in view, let go, flip.
fn honkbot_slip() -> Node {
    decorator(
        Cond::Bot(BotCond::SlipReady),
        false,
        Abort::Both,
        sequence(vec![
            move_to(Key::SlipTarget, 1),
            sec_leaf(SecLeaf::Grab),
            decorator(
                Cond::Bot(BotCond::GrabbingSlipTarget),
                false,
                Abort::SelfOnly,
                move_to(Key::SlipperyTarget, 0),
            ),
            sec_leaf(SecLeaf::ReleaseAndSlip { stepped: false }),
            sec_leaf(SecLeaf::Flip),
        ]),
    )
}

/// `honkbot.bt.json`.
fn honkbot() -> Node {
    let friend = decorator(
        Cond::KeySet(Key::FriendTarget),
        false,
        Abort::Both,
        sequence(vec![
            move_to(Key::FriendTarget, 1),
            sec_leaf(SecLeaf::PlayWithClown),
        ]),
    );
    par(
        vec![
            selector(vec![
                respond_to_summon(),
                par(
                    vec![
                        selector(vec![
                            decorator(
                                Cond::KeySet(Key::CurrentTarget),
                                false,
                                Abort::Both,
                                super::ai::sec_combat(),
                            ),
                            honkbot_slip(),
                            friend,
                            patrol(),
                        ]),
                        selector(vec![
                            bot_leaf(BotLeaf::AcquireCriminal),
                            sequence(vec![
                                sec_leaf(SecLeaf::FindSlippery),
                                sec_leaf(SecLeaf::FindSlipVictim),
                            ]),
                            sec_leaf(SecLeaf::FindClown),
                        ]),
                    ],
                    FIND_TARGET_RATE,
                    true,
                ),
            ]),
            salute_authority(super::ai::BOT_SALUTES),
        ],
        1.0,
        true,
    )
}

/// `hygienebot.bt.json`.
fn hygienebot() -> Node {
    let wash = decorator(
        Cond::KeySet(Key::CurrentTarget),
        false,
        Abort::Both,
        par(
            vec![
                crate::mobs::ai::bt::parallel(
                    vec![
                        sec_leaf(SecLeaf::Wash),
                        leaf(Behavior::MoveToTarget {
                            key: Key::CurrentTarget,
                            dist: 0,
                            finish_on_arrival: false,
                        }),
                    ],
                    crate::mobs::ai::bt::ParallelOpts {
                        repeat_secondary: true,
                        finish_on_primary: true,
                        ..crate::mobs::ai::bt::ParallelOpts::default()
                    },
                ),
                decorator(
                    Cond::KeyOffCooldown(Key::TrashTalkCooldown),
                    false,
                    Abort::None,
                    sec_leaf(SecLeaf::TrashTalk),
                ),
            ],
            1.0,
            true,
        ),
    );
    selector(vec![
        respond_to_summon(),
        par(
            vec![
                selector(vec![wash, patrol()]),
                sec_leaf(SecLeaf::FindUnwashed),
                salute_authority(super::ai::BOT_SALUTES),
            ],
            FIND_TARGET_RATE,
            true,
        ),
    ])
}

/// `dedbot.bt.json`.
fn dedbot() -> Node {
    par(
        vec![
            selector(vec![
                decorator(
                    Cond::KeySet(Key::CurrentTarget),
                    false,
                    Abort::Both,
                    sequence(vec![
                        move_to(Key::CurrentTarget, 1),
                        sec_leaf(SecLeaf::Slash),
                    ]),
                ),
                respond_to_summon(),
                patrol(),
            ]),
            sec_leaf(SecLeaf::FindVictim),
        ],
        FIND_TARGET_RATE,
        true,
    )
}

/// `is_target_stunned`: paralyzed, or down in stamina crit (a disabler's work).
pub fn target_down(world: &World, target: Entity) -> bool {
    paralyzed(world, target)
        || world
            .get::<crate::status_effects::StatusEffects>(target)
            .is_some_and(|s| s.stamcrit)
}

/// `vibebot.bt.json`.
fn vibebot() -> Node {
    let party = decorator(
        Cond::KeySet(Key::FriendTarget),
        false,
        Abort::None,
        sequence(vec![
            move_to(Key::FriendTarget, 1),
            sec_leaf(SecLeaf::Party),
        ]),
    );
    selector(vec![
        respond_to_summon(),
        par(
            vec![
                selector(vec![party, patrol()]),
                sec_leaf(SecLeaf::FindPartyFriend),
            ],
            FIND_TARGET_RATE,
            true,
        ),
    ])
}

fn target(ctx: &AiCtx, key: Key) -> Option<(Entity, TilePos)> {
    let t = ctx
        .bb
        .entity(key)
        .filter(|&t| ctx.world.get_entity(t).is_ok())?;
    Some((t, ctx.world.get::<TilePos>(t).copied()?))
}

/// The first shot of `gun`'s prototype: what the ED-209 fires.
fn shot_of(world: &World, gun: &str) -> Option<ss13_mapload::CasingData> {
    let proto = world.get_resource::<ss13_proto::Prototypes>()?.get(gun)?;
    proto.get::<ss13_mapload::DmGun>()?.shots.first().cloned()
}

/// `basic_ranged_attack` -> `ranged_attacks/fire_ranged_attack` of the ED-209.
fn shoot(ctx: &mut AiCtx) -> Perform {
    let Some((t, pos)) = target(ctx, Key::CurrentTarget) else {
        return FAIL;
    };
    let Some(from) = ctx.pawn_pos() else {
        return FAIL;
    };
    if from.chebyshev(pos).is_none_or(|d| d > SHOOT_RANGE)
        || !can_see(ctx.world, from, pos, SHOOT_RANGE)
    {
        return DELAY_FAIL;
    }
    let emagged = bot(ctx).is_some_and(Bot::emagged);
    let Some(casing) = shot_of(ctx.world, if emagged { LASER_GUN } else { DISABLER }) else {
        return DELAY_FAIL;
    };
    super::play(ctx.world, ctx.pawn, LASER, 50.0);
    crate::projectile::fire(
        ctx.world,
        crate::projectile::Shot {
            data: &casing.projectile,
            firer: ctx.pawn,
            from,
            target: Some(t),
            target_pos: pos,
            zone: BodyZone::Chest,
            hit_prone: true,
            pixel: [0, 0],
            deviation: 0.0,
            fired_from: None,
        },
    );
    DELAY_SUCCEED
}

/// `maintain_distance`: closer than 2 steps back, further than 3 closes in.
fn keep_distance(ctx: &mut AiCtx) -> Perform {
    let Some((t, pos)) = target(ctx, Key::CurrentTarget) else {
        return FAIL;
    };
    let Some(from) = ctx.pawn_pos() else {
        return FAIL;
    };
    let d = from.chebyshev(pos).unwrap_or(u32::MAX);
    if d > SKIRMISH_MAX {
        ctx.movement.start(Target::Entity(t), SKIRMISH_MAX);
    } else if d < SKIRMISH_MIN {
        ctx.movement.stop();
        let away = dir_towards(pos, from)
            .filter(|&dir| can_step(ctx.world.resource::<SpatialIndex>(), ctx.pawn, from, dir));
        if let Some(dir) = away
            && ctx
                .world
                .get::<ss13_world::Mover>(ctx.pawn)
                .is_some_and(|m| m.ready_at() <= ctx.now)
        {
            ctx.world.write_message(ss13_world::MoveRequest {
                entity: ctx.pawn,
                dir,
            });
        }
    } else {
        ctx.movement.stop();
    }
    RUNNING
}

/// `targeting_strategy/clown_friend`: a conscious clown.
fn is_clown(world: &World, e: Entity) -> bool {
    if world.get::<Stat>(e) != Some(&Stat::Conscious) {
        return false;
    }
    let Some(job) = world.get::<crate::jobs::PlayerJob>(e) else {
        return false;
    };
    world
        .get_resource::<crate::jobs::Jobs>()
        .and_then(|j| j.data.jobs.get(job.0))
        .is_some_and(|j| j.title == "Clown")
}

fn find_clown(ctx: &mut AiCtx) -> Perform {
    if ctx.truthy(Key::FriendTarget) {
        return DELAY_SUCCEED;
    }
    let found = search(ctx, 5, is_clown);
    match super::ai::first_reachable(ctx, found, 1, 10, true) {
        Some(t) => {
            ctx.bb.set(Key::FriendTarget, Value::Entity(t));
            DELAY_SUCCEED
        }
        None => DELAY_FAIL,
    }
}

/// `play_with_clown`: an emote and a honk.
fn play_with_clown(ctx: &mut AiCtx) -> Perform {
    let Some((t, pos)) = target(ctx, Key::FriendTarget) else {
        return DELAY_FAIL;
    };
    if dist(ctx, pos).is_none_or(|d| d > 1) {
        return RUNNING;
    }
    let who = bot_name(ctx.world, t);
    crate::mobs::defense::emote(ctx.world, ctx.pawn, &format!("празднует вместе с {who}!"));
    honk(ctx.world, ctx.pawn);
    DELAY_SUCCEED
}

/// `/datum/action/cooldown/mob_cooldown/bot/honk`.
pub fn honk(world: &mut World, mob: Entity) {
    super::play(world, mob, BIKEHORN, 50.0);
    attacking_state(world, mob);
}

/// `set_attacking_state`: "-c" for a moment (until the next look refresh).
fn attacking_state(world: &mut World, mob: Entity) {
    let Some(icon) = world
        .get::<crate::mobs::BasicMob>(mob)
        .map(|b| b.def.icon.clone())
    else {
        return;
    };
    let base = world
        .get::<Bot>(mob)
        .map(|b| b.base_icon.clone())
        .unwrap_or_default();
    crate::mobs::set_icon_state(world, mob, &icon, &format!("{base}-c"));
}

/// The honkbot's `post_stun`: a carbon target stutters 40 s and jitters (at least 100 s), the
/// "-c" look (the deafening is not ported).
pub fn honk_post_stun(world: &mut World, mob: Entity, target: Entity) {
    if world
        .get::<crate::medical::organs::OrganHost>(target)
        .is_none()
    {
        return;
    }
    use crate::status_effects::{Timed, set_timed};
    set_timed(world, target, Timed::Stutter, 40.0, false);
    set_timed(world, target, Timed::Jitter, 100.0, true);
    attacking_state(world, mob);
    // `if(HAS_TRAIT(current_target, TRAIT_DEAF)) return; sound_damage(deafen = 10 SECONDS)`:
    // the ears ring (`adjustEarDamage(0, 10 SECONDS)`).
    if !crate::sound::can_hear(world, target) {
        return;
    }
    crate::medical::organs::sound_damage(world, target, 0.0, 10.0);
}

/// The honkbot's `post_arrest`: a honk (any of the `honkbot_e` sounds once emagged) and the
/// evil laugh.
pub fn honk_post_arrest(world: &mut World, mob: Entity) {
    let emagged = world.get::<Bot>(mob).is_some_and(Bot::emagged);
    super::play(
        world,
        mob,
        if emagged { "honkbot_e" } else { BIKEHORN },
        50.0,
    );
    super::play(world, mob, HONK_LAUGH, 75.0);
    let name = bot_name(world, mob);
    if let Some(&pos) = world.get::<TilePos>(mob) {
        show(
            world,
            pos,
            DEFAULT_MESSAGE_RANGE,
            ChatChannel::Local,
            (Span::Danger, format!("{name} зловеще хохочет!")),
            &[],
        );
    }
}

/// General Beepsky's `early_melee_attack`: the swords.
pub fn grievous_slash(world: &mut World, mob: Entity, victim: Entity) {
    let Some(&pos) = world.get::<TilePos>(victim) else {
        return;
    };
    let zone = {
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        BodyZone::ALL[rng.range(0, BodyZone::ALL.len() as u32 - 1) as usize]
    };
    super::hurt_zone(world, victim, zone, DamageType::Brute, SABER_FORCE);
    super::play(world, mob, BLADE, 50.0);
    let (name, who) = (bot_name(world, mob), bot_name(world, victim));
    show(
        world,
        pos,
        DEFAULT_MESSAGE_RANGE,
        ChatChannel::Combat,
        (
            Span::Danger,
            format!("{name} рубит {who} энергетическим мечом!"),
        ),
        &[(
            victim,
            Span::BoldWarning,
            format!("{name} рубит вас энергетическим мечом!"),
        )],
    );
}

/// `targeting_strategy/capable_human/washable_human`: a conscious human with blood on what
/// they wear or hold (`INCLUDE_HELD`), any while emagged.
fn washable(world: &World, hygienebot: &Bot, e: Entity) -> bool {
    if !is_human(world, e) || world.get::<Stat>(e) != Some(&Stat::Conscious) {
        return false;
    }
    hygienebot.emagged()
        || world.get::<Inventory>(e).is_some_and(|inv| {
            inv.hands
                .iter()
                .flatten()
                .copied()
                .chain(inv.equipped())
                .any(|item| crate::forensics::server::blood_stained(world, item))
        })
}

fn frustration(ctx: &AiCtx) -> f64 {
    ctx.bb.time(Key::WashFrustration).unwrap_or(0.0)
}

fn find_unwashed(ctx: &mut AiCtx) -> Perform {
    let Some(me) = bot(ctx).cloned() else {
        return FAIL;
    };
    if ctx.truthy(Key::CurrentTarget) {
        return DELAY_SUCCEED;
    }
    let found = search(ctx, 5, |w, e| washable(w, &me, e));
    let Some(&(t, _)) = found.first() else {
        return DELAY_FAIL;
    };
    ctx.bb.set(Key::CurrentTarget, Value::Entity(t));
    // `on_target_found`: an emagged one washes each person once.
    if me.emagged() {
        blacklist(ctx, t);
    }
    speak(ctx.world, ctx.pawn, super::voice::HYGIENE_FOUND[0], false);
    DELAY_SUCCEED
}

/// `wash_target` -> `melee_attack` -> `on_attack`: 3 s of spraying.
fn wash_target(ctx: &mut AiCtx) -> Perform {
    let Some((t, pos)) = target(ctx, Key::CurrentTarget) else {
        return DELAY_FAIL;
    };
    // `get_dist(living_pawn, unclean_target) > 0`: on their tile.
    if dist(ctx, pos).is_none_or(|d| d > 0) {
        return RUNNING;
    }
    start_washing(ctx.world, ctx.pawn, ctx.now);
    commence_wash(ctx.world, ctx.pawn, t);
    DELAY_SUCCEED
}

/// `on_attack`: washing for `WASH_PERIOD`, everything on its tile washed.
fn start_washing(world: &mut World, mob: Entity, now: f64) {
    let Some(bot) = world.get::<Bot>(mob) else {
        return;
    };
    if now < bot.washing_until {
        return;
    }
    if let Some(mut b) = world.get_mut::<Bot>(mob) {
        b.washing_until = now + WASH_SECS;
    }
    super::refresh_look(world, mob);
    if let Some(&pos) = world.get::<TilePos>(mob) {
        let here: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(pos)
            .iter()
            .copied()
            .filter(|&e| e != mob && world.get::<ss13_mapload::Turf>(e).is_none())
            .collect();
        for e in here {
            commence_wash(world, mob, e);
        }
    }
}

/// `commence_wash`: water washes (`wash(CLEAN_WASH)`) and puts out fire (`extinguish`); an
/// emagged one's flames set it alight (`fire_act()`).
fn commence_wash(world: &mut World, mob: Entity, target: Entity) {
    if world.get_entity(target).is_err() {
        return;
    }
    if world.get::<Bot>(mob).is_some_and(Bot::emagged) {
        crate::fire::fire_act(world, target, 0.0);
        return;
    }
    if world.get::<Health>(target).is_some() {
        wash_carbon(world, target);
        crate::fire::extinguish_mob(world, target);
    } else {
        crate::janitor::wash(world, target, crate::janitor::CLEAN_WASH);
        if world.get_entity(target).is_ok() {
            crate::fire::extinguish_obj(world, target);
        }
    }
}

/// `/mob/living/carbon/wash`: the mob itself, then what it holds and the worn items nothing
/// covers (glasses under a mask or helmet that covers the eyes stay).
fn wash_carbon(world: &mut World, target: Entity) {
    use crate::clothing::cover::{eyes_covered, obscured, slot_hidden};
    use ss13_shared::protocol::InventorySlot;
    crate::janitor::wash(world, target, crate::janitor::CLEAN_WASH);
    let Some(inventory) = world.get::<Inventory>(target).cloned() else {
        return;
    };
    let hidden = obscured(world, target);
    let glasses_covered = eyes_covered(world, target).is_some_and(|c| Some(c) != inventory.eyes);
    let worn = inventory.equipped().filter(|&item| {
        inventory.slot_of(item).is_some_and(|slot| {
            !slot_hidden(hidden, slot) && !(slot == InventorySlot::Eyes && glasses_covered)
        })
    });
    let items: Vec<Entity> = inventory
        .hands
        .iter()
        .flatten()
        .copied()
        .chain(worn)
        .collect();
    for item in items {
        crate::janitor::wash(world, item, crate::janitor::CLEAN_WASH);
    }
}

fn trash_talk(ctx: &mut AiCtx) -> Perform {
    if !ctx.truthy(Key::CurrentTarget) {
        return DELAY_FAIL;
    }
    let count = (frustration(ctx) + 1.0).min(FRUSTRATION_LIMIT);
    ctx.bb.set(Key::WashFrustration, Value::Time(count));
    ctx.bb
        .set(Key::TrashTalkCooldown, Value::Time(ctx.now + 4.0));
    if count < ANGER_THRESHOLD {
        return DELAY_FAIL;
    }
    let line = pick(ctx, &super::voice::HYGIENE_THREATS);
    speak(ctx.world, ctx.pawn, line, false);
    DELAY_SUCCEED
}

fn find_victim(ctx: &mut AiCtx) -> Perform {
    if let Some((t, pos)) = target(ctx, Key::CurrentTarget)
        && dist(ctx, pos).is_some_and(|d| d <= 16)
        && Strategy::Basic.valid(ctx, t, 0)
    {
        return SUCCEED;
    }
    let found = search(ctx, DED_AGGRO, |_, _| true);
    let victim = found
        .into_iter()
        .map(|(e, _)| e)
        .find(|&e| Strategy::Basic.valid(ctx, e, DED_AGGRO) && !ignored(ctx, e));
    match victim {
        Some(t) => {
            ctx.bb.set(Key::CurrentTarget, Value::Entity(t));
            SUCCEED
        }
        None => {
            ctx.bb.clear(Key::CurrentTarget);
            FAIL
        }
    }
}

/// `exenterate`: 18 brute to every living thing around it but its own faction.
fn slash(ctx: &mut AiCtx) -> Perform {
    let Some((_, pos)) = target(ctx, Key::CurrentTarget) else {
        return DELAY_FAIL;
    };
    if dist(ctx, pos).is_none_or(|d| d > 1) {
        return DELAY_FAIL;
    }
    let Some(from) = ctx.pawn_pos() else {
        return DELAY_FAIL;
    };
    let around: Vec<Entity> = ctx
        .world
        .resource::<SpatialIndex>()
        .in_radius(from, 1)
        .filter(|&e| e != ctx.pawn)
        .collect();
    let victims: Vec<Entity> = around
        .into_iter()
        .filter(|&e| Strategy::Basic.valid(ctx, e, 1))
        .collect();
    let name = bot_name(ctx.world, ctx.pawn);
    super::play(ctx.world, ctx.pawn, DRILL, 100.0);
    show(
        ctx.world,
        from,
        DEFAULT_MESSAGE_RANGE,
        ChatChannel::Combat,
        (Span::Danger, format!("{name} яростно трясётся!")),
        &[],
    );
    for victim in victims {
        let zone = [
            BodyZone::Chest,
            BodyZone::Chest,
            BodyZone::RArm,
            BodyZone::LArm,
            BodyZone::RLeg,
            BodyZone::LLeg,
        ][ctx.rng.range(0, 5) as usize];
        if ctx.world.get::<crate::mobs::BasicMob>(victim).is_some() {
            if let Some(mut h) = ctx.world.get::<Health>(victim).cloned() {
                h.adjust(DamageType::Brute, DED_DAMAGE);
                super::ai::set_health(ctx.world, victim, h);
            }
        } else {
            super::hurt_zone(ctx.world, victim, zone, DamageType::Brute, DED_DAMAGE);
        }
        if let Some(c) = ctx
            .world
            .get::<crate::server::PlayerMob>(victim)
            .map(|p| p.client)
        {
            crate::tools::tell(
                ctx.world,
                c,
                Span::Warning,
                format!("Вас режут лезвия {name}!"),
            );
        }
    }
    super::play(ctx.world, ctx.pawn, BLADESLICE, 50.0);
    DELAY_SUCCEED
}

/// `COMSIG_ATOM_ENTERED` on a bot's tile (`connect_loc`): a securitron trips who steps onto it
/// while its target is out of reach, a honkbot slips them, General Beepsky cuts his target, a
/// cleanbot with a knife stabs (and learns titles), a spraying hygienebot washes them.
// Cost: per tick, per `Moved` one tile lookup (a few entities); bots on that tile only.
fn stepped_onto(world: &mut World, mut moves: Local<MessageCursor<Moved>>) {
    let moved: Vec<Moved> = moves
        .read(world.resource::<Messages<Moved>>())
        .copied()
        .collect();
    let now = world.resource::<Time>().elapsed_secs_f64();
    for step in moved {
        let mob = step.entity;
        // `hygienebot/on_bot_movement`: spraying, it washes the humans it drives over.
        if world
            .get::<Bot>(mob)
            .is_some_and(|b| b.kind == BotKind::Hygiene && now < b.washing_until)
        {
            let humans: Vec<Entity> = world
                .resource::<SpatialIndex>()
                .on_tile(step.to)
                .iter()
                .copied()
                .filter(|&e| e != mob && is_human(world, e))
                .collect();
            for human in humans {
                commence_wash(world, mob, human);
            }
            continue;
        }
        if world.get::<Health>(mob).is_none() || world.get::<Bot>(mob).is_some() {
            continue;
        }
        let bots: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .on_tile(step.to)
            .iter()
            .copied()
            .filter(|&e| e != mob && world.get::<Bot>(e).is_some_and(Bot::on))
            .collect();
        for bot in bots {
            entered(world, bot, mob, now);
        }
    }
}

fn entered(world: &mut World, bot: Entity, mob: Entity, now: f64) {
    let Some(b) = world.get::<Bot>(bot).cloned() else {
        return;
    };
    let current = world
        .get::<crate::mobs::ai::AiController>(bot)
        .and_then(|c| c.bb.entity(Key::CurrentTarget));
    let carbon = is_human(world, mob);
    match b.kind {
        // `secbot/on_entered` -> `knockOver`.
        BotKind::Sec if carbon => {
            let Some(target) = current else {
                return;
            };
            let near = world
                .get::<TilePos>(target)
                .zip(world.get::<TilePos>(bot))
                .and_then(|(a, b)| a.chebyshev(*b))
                .is_some_and(|d| d <= 1);
            if !near {
                let (name, who) = (bot_name(world, bot), bot_name(world, mob));
                // `knockOver`: `Paralyze(40)`.
                crate::status_effects::apply(world, mob, Incap::Paralyze, 4.0);
                if let Some(&pos) = world.get::<TilePos>(mob) {
                    show(
                        world,
                        pos,
                        DEFAULT_MESSAGE_RANGE,
                        ChatChannel::Combat,
                        (
                            Span::Warning,
                            format!("{who} спотыкается об {name} и падает!"),
                        ),
                        &[],
                    );
                }
            }
        }
        // The honkbot's slippery component (`pre_slip`: 70% while hunting).
        BotKind::Honk if carbon => {
            if current.is_none() || b.security_flags & HONKBOT_MODE_SLIP == 0 {
                return;
            }
            if !world
                .resource_mut::<crate::combat::CombatRng>()
                .chance(70.0)
            {
                return;
            }
            crate::status_effects::knockdown(world, mob, SLIP_KNOCKDOWN, 0.0);
            crate::status_effects::apply(world, mob, Incap::Paralyze, SLIP_PARALYZE);
            speak(world, bot, "Хонк...", false);
            attacking_state(world, bot);
        }
        BotKind::Grievous if current == Some(mob) => {
            let name = bot_name(world, bot);
            let who = bot_name(world, mob);
            super::play(
                world,
                bot,
                "sound/mobs/non-humanoids/beepsky/beepskyspinsabre.ogg",
                100.0,
            );
            if let Some(&pos) = world.get::<TilePos>(mob) {
                show(
                    world,
                    pos,
                    DEFAULT_MESSAGE_RANGE,
                    ChatChannel::Combat,
                    (
                        Span::Warning,
                        format!("{name} размахивает мечами и режет {who}!"),
                    ),
                    &[],
                );
            }
            grievous_slash(world, bot, mob);
        }
        BotKind::Clean if carbon && b.knife.is_some() => super::cleanbot_stab(world, bot, mob),
        BotKind::Hygiene if now < b.washing_until => commence_wash(world, bot, mob),
        _ => {}
    }
}

/// The secbot kinds' target was set (`on_target_set` of the controller): the announcement and
/// the mode.
pub fn on_target_set(world: &mut World, mob: Entity, target: Entity, threat: i32) {
    let Some(kind) = world.get::<Bot>(mob).map(|b| b.kind) else {
        return;
    };
    match kind {
        BotKind::Sec | BotKind::Grievous => {
            speak(
                world,
                mob,
                &format!("Level {threat} infraction alert!"),
                false,
            );
            let file = {
                let mut rng = world.resource_mut::<crate::combat::CombatRng>();
                [
                    "sound/mobs/non-humanoids/beepsky/criminal.ogg",
                    "sound/mobs/non-humanoids/beepsky/justice.ogg",
                    "sound/mobs/non-humanoids/beepsky/freeze.ogg",
                ][rng.range(0, 2) as usize]
            };
            super::play(world, mob, file, 50.0);
            super::set_mode(world, mob, BOT_HUNT);
            if kind == BotKind::Grievous {
                let (name, who) = (bot_name(world, mob), bot_name(world, target));
                crate::mobs::defense::emote(world, mob, &format!("указывает на {who}!"));
                let _ = name;
            }
        }
        BotKind::Ed209 => {
            let line = {
                let mut rng = world.resource_mut::<crate::combat::CombatRng>();
                ["Scumbag alert!", "Threat detected!"][rng.range(0, 1) as usize]
            };
            speak(world, mob, line, false);
        }
        // The honkbot controller has no `on_target_set`.
        _ => {}
    }
}

// Honkbot slipping (`honkbot_slip`).

/// `BB_SLIPPERY_ITEMS`.
const SLIPPERY_ITEMS: [&str; 2] = ["/obj/item/grown/bananapeel", "/obj/item/soap"];
/// `can_see_target` and `vision_range` of the slip nodes.
const SLIP_RANGE: u32 = 5;

/// A honkbot dragging `BB_SLIP_TARGET` (for its `COMSIG_ATOM_NO_LONGER_PULLING`).
#[derive(Component, Clone, Copy, Debug)]
pub struct SlipGrab(pub Entity);

fn slippery(world: &World, e: Entity) -> bool {
    world
        .get::<ss13_mapload::DmItem>(e)
        .is_some_and(|i| SLIPPERY_ITEMS.iter().any(|p| is_under(&i.path, p)))
}

/// `targeting_strategy/can_see/slip_victim` past the sight check: a human, not buckled, with
/// gravity.
fn slip_victim(world: &World, e: Entity) -> bool {
    is_human(world, e)
        && world.get::<crate::medical::surgery::Buckled>(e).is_none()
        && world
            .get::<TilePos>(e)
            .is_some_and(|&p| crate::multiz::has_gravity(world, p))
}

fn in_sight(ctx: &AiCtx, pos: TilePos) -> bool {
    ctx.pawn_pos()
        .is_some_and(|from| can_see(ctx.world, from, pos, SLIP_RANGE))
}

/// The `can_see_target` decorators of both keys and `pawn_has_gravity`.
pub(super) fn slip_ready(ctx: &AiCtx) -> bool {
    let seen = |key| target(ctx, key).is_some_and(|(_, pos)| in_sight(ctx, pos));
    seen(Key::SlipperyTarget)
        && seen(Key::SlipTarget)
        && ctx
            .pawn_pos()
            .is_some_and(|p| crate::multiz::has_gravity(ctx.world, p))
}

/// `is_grabbing_target` of `BB_SLIP_TARGET`.
pub(super) fn grabbing_slip_target(ctx: &AiCtx) -> bool {
    ctx.bb.entity(Key::SlipTarget).is_some_and(|t| {
        ctx.world
            .get::<crate::pull::Pulling>(ctx.pawn)
            .is_some_and(|p| p.0 == t)
    })
}

/// Keeps a key's target while it passes `valid` in sight, else the first that does.
fn update_target(
    ctx: &mut AiCtx,
    key: Key,
    valid: fn(&World, Entity) -> bool,
    reachable: bool,
) -> Perform {
    if let Some((t, pos)) = target(ctx, key)
        && !ignored(ctx, t)
        && valid(ctx.world, t)
        && in_sight(ctx, pos)
    {
        return DELAY_SUCCEED;
    }
    let found: Vec<(Entity, TilePos)> = search(ctx, SLIP_RANGE, valid)
        .into_iter()
        .filter(|&(_, pos)| in_sight(ctx, pos))
        .collect();
    let picked = if reachable {
        super::ai::first_reachable(ctx, found, 1, 10, true)
    } else {
        found.first().map(|&(e, _)| e)
    };
    match picked {
        Some(t) => {
            ctx.bb.set(key, Value::Entity(t));
            DELAY_SUCCEED
        }
        None => {
            ctx.bb.clear(key);
            DELAY_FAIL
        }
    }
}

fn find_slippery(ctx: &mut AiCtx) -> Perform {
    update_target(ctx, Key::SlipperyTarget, slippery, false)
}

/// `must_be_reachable`.
fn find_slip_victim(ctx: &mut AiCtx) -> Perform {
    update_target(ctx, Key::SlipTarget, slip_victim, true)
}

/// `grab_target` -> `start_pulling`.
fn grab(ctx: &mut AiCtx) -> Perform {
    let Some((t, pos)) = target(ctx, Key::SlipTarget) else {
        return DELAY_FAIL;
    };
    if grabbing_slip_target(ctx) {
        return DELAY_SUCCEED;
    }
    if dist(ctx, pos).is_none_or(|d| d > 1) || !crate::pull::can_be_pulled(ctx.world, ctx.pawn, t) {
        return DELAY_FAIL;
    }
    use crate::pull::{GrabState, PullSlowdown, Pulling};
    ctx.world.entity_mut(ctx.pawn).insert((
        Pulling(t),
        GrabState::Passive,
        PullSlowdown(0.0),
        SlipGrab(t),
    ));
    // `/mob/living/start_pulling`: skin contact, the passive grab message.
    crate::medical::diseases::touch(ctx.world, ctx.pawn, t);
    let (user, victim) = (bot_name(ctx.world, ctx.pawn), bot_name(ctx.world, t));
    let chat = crate::pull::visible_message(
        ctx.world,
        pos,
        ChatChannel::Combat,
        (Span::Warning, format!("{user} пассивно хватает {victim}!")),
        &[(t, Span::Warning, format!("{user} пассивно хватает вас!"))],
    );
    for message in chat {
        ctx.world.write_message(message);
    }
    DELAY_SUCCEED
}

/// `release_and_slip`: a step in a free direction other than the victim's, which drags it onto
/// the slippery tile; the pull ends on the next tick, once the step is made.
fn release_and_slip(ctx: &mut AiCtx, stepped: &mut bool) -> Perform {
    let Some((_, victim_at)) = target(ctx, Key::SlipTarget) else {
        return DELAY_FAIL;
    };
    if !grabbing_slip_target(ctx) {
        return DELAY_FAIL;
    }
    let Some(from) = ctx.pawn_pos() else {
        return DELAY_FAIL;
    };
    if !*stepped {
        if ctx
            .world
            .get::<ss13_world::Mover>(ctx.pawn)
            .is_some_and(|m| m.ready_at() > ctx.now)
        {
            return RUNNING;
        }
        let toward = crate::pull::dir_between(from, victim_at);
        let dirs: Vec<ss13_shared::Dir> = {
            let index = ctx.world.resource::<SpatialIndex>();
            ss13_shared::Dir::DMI_ORDER
                .into_iter()
                .filter(|&d| Some(d) != toward && can_step(index, ctx.pawn, from, d))
                .collect()
        };
        if !dirs.is_empty() {
            let dir = dirs[ctx.rng.range(0, dirs.len() as u32 - 1) as usize];
            ctx.world.write_message(ss13_world::MoveRequest {
                entity: ctx.pawn,
                dir,
            });
            *stepped = true;
            return RUNNING;
        }
    }
    ctx.world
        .entity_mut(ctx.pawn)
        .remove::<crate::pull::Pulling>();
    DELAY_SUCCEED
}

/// The honkbot controller's `on_stop_pulling`: the one it let go of is ignored a while.
// Cost: per tick, the honkbots dragging someone (rarely any).
fn slip_grabs(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let ended: Vec<Entity> = world
        .query::<(Entity, &SlipGrab, Option<&crate::pull::Pulling>)>()
        .iter(world)
        .filter(|(_, g, p)| p.is_none_or(|p| p.0 != g.0))
        .map(|(e, ..)| e)
        .collect();
    let secs = super::ai::unreachable_secs(BotKind::Honk);
    for mob in ended {
        world.entity_mut(mob).remove::<SlipGrab>();
        if let Some(mut controller) = world.get_mut::<crate::mobs::ai::AiController>(mob)
            && let Some(victim) = controller.bb.entity(Key::SlipTarget)
        {
            super::ai::blacklist_in(&mut controller.bb, secs, now, victim);
            controller.bb.clear(Key::SlipTarget);
        }
    }
}

// Vibebot (`vibebot/`).

/// `VIBEBOT_CHEER_SONG`, `VIBEBOT_GRIM_MUSIC` (`__DEFINES/song.dm`).
const CHEER_SONG: &str = include_str!("vibebot_cheer.txt");
const GRIM_MUSIC: &str = include_str!("vibebot_grim.txt");
/// The instrument the vibebot is built with (`new /obj/item/instrument/piano_synth(src)`).
const PIANO_SYNTH: &str = "/obj/item/instrument/piano_synth";
/// `addtimer(stop_playing, 10 SECONDS)`.
const SONG_SECS: f64 = 10.0;
/// `/datum/action/cooldown/mob_cooldown` `cooldown_time`, `VIBE_MOOD_TIMER`.
const VIBE_COOLDOWN: f64 = 5.0;
const VIBE_MOOD_SECS: f64 = 30.0;
/// `COLOR_GRAY`, the emagged vibebot's colour.
const COLOR_GRAY: [u8; 3] = [0x80, 0x80, 0x80];
const VIBE_CATEGORY: &str = "vibebot_party";
/// `/datum/mood_event/festive_party`, `/datum/mood_event/depressing_party`.
const FESTIVE_PARTY: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "festive_party",
    description: "Это была просто потрясающая вечеринка!",
    mood_change: 2.0,
    timeout: 30.0,
    hidden: false,
};
const DEPRESSING_PARTY: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "depressing_party",
    description: "Это была очень мрачная вечеринка...",
    mood_change: -1.0,
    timeout: 30.0,
    hidden: false,
};

/// The vibebot's `vibe` ability and the stop of its song.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Vibe {
    /// `StartCooldown()`.
    ready_at: f64,
    /// `COOLDOWN_START(src, change_mood, VIBE_MOOD_TIMER)`.
    mood_ready_at: f64,
    song_stops_at: Option<f64>,
}

/// `vibebot/Initialize`: the vibe ability and the piano synthesizer (`BB_SONG_INSTRUMENT`),
/// whose song plays from the bot itself.
pub fn attach_vibebot(world: &mut World, mob: Entity) {
    world.entity_mut(mob).insert(Vibe::default());
    let song = world
        .get_resource::<crate::instruments::InstrumentDb>()
        .and_then(|db| {
            let holder = db.0.holders.get(PIANO_SYNTH)?;
            let allowed = db
                .synthesizer_ids()
                .into_iter()
                .map(|id| crate::instruments_ui::PossibleInstrument {
                    name: db.name(&id),
                    id,
                })
                .collect();
            let mut song = crate::instruments::Song::new(holder, allowed);
            song.instrument_ready = song.instrument.as_deref().is_some_and(|id| db.ready(id));
            Some(song)
        });
    if let Some(song) = song {
        world.entity_mut(mob).insert(song);
    }
}

/// `targeting_strategy/capable_human/party_friend`: a human with a mind, not incapacitated, in
/// a bad mood.
// shortcut: no birthday person (`TRAIT_BIRTHDAY_BOY` and the birthday song): the birthday
// station trait is not ported (`crate::station_traits`).
fn party_friend(world: &World, e: Entity) -> bool {
    super::ai::is_human(world, e)
        && world.get::<Stat>(e) == Some(&Stat::Conscious)
        && !crate::status_effects::incapacitation(world, e).incapacitated
        && world.get::<crate::mind::MindData>(e).is_some()
        && world
            .get::<crate::mood::Mood>(e)
            .is_some_and(|m| m.mood_level < crate::mood::MOOD_LEVEL_NEUTRAL)
}

fn find_party_friend(ctx: &mut AiCtx) -> Perform {
    if ctx.truthy(Key::FriendTarget) {
        return DELAY_SUCCEED;
    }
    let Some(&(t, _)) = search(ctx, 5, party_friend).first() else {
        return DELAY_FAIL;
    };
    ctx.bb.set(Key::FriendTarget, Value::Entity(t));
    // `COMSIG_AI_BLACKBOARD_KEY_SET(BB_VIBEBOT_PARTY_TARGET)` -> `play_music`.
    play_music(ctx.world, ctx.pawn, ctx.now);
    DELAY_SUCCEED
}

/// `play_music`: the cheering song (the grim one once emagged) for 10 seconds.
fn play_music(world: &mut World, mob: Entity, now: f64) {
    if world.get::<crate::instruments::Song>(mob).is_none() {
        return;
    }
    crate::instruments::stop_playing(world, mob);
    let emagged = world.get::<Bot>(mob).is_some_and(Bot::emagged);
    let parsed =
        crate::instruments::song::parse_song(if emagged { GRIM_MUSIC } else { CHEER_SONG });
    let started = world
        .get_mut::<crate::instruments::Song>(mob)
        .is_some_and(|mut song| {
            song.lines = parsed.lines;
            song.bpm = parsed.bpm;
            song.instrument_ready && song.start(mob)
        });
    if started && let Some(mut vibe) = world.get_mut::<Vibe>(mob) {
        vibe.song_stops_at = Some(now + SONG_SECS);
    }
}

/// The 10 s timers of the vibebots' songs.
// Cost: per tick, one pass over the vibebots (a handful).
fn vibe_songs(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let due: Vec<Entity> = world
        .query::<(Entity, &Vibe)>()
        .iter(world)
        .filter(|(_, v)| v.song_stops_at.is_some_and(|t| t <= now))
        .map(|(e, _)| e)
        .collect();
    for mob in due {
        if let Some(mut vibe) = world.get_mut::<Vibe>(mob) {
            vibe.song_stops_at = None;
        }
        crate::instruments::stop_playing(world, mob);
    }
}

/// `vibebot_party`: the vibe ability on the friend, then a celebration and a flip.
fn party(ctx: &mut AiCtx) -> Perform {
    let Some((t, pos)) = target(ctx, Key::FriendTarget) else {
        return DELAY_FAIL;
    };
    if dist(ctx, pos).is_none_or(|d| d > 1) {
        return RUNNING;
    }
    vibe(ctx.world, ctx.pawn, ctx.now);
    let who = bot_name(ctx.world, t);
    crate::mobs::defense::emote(ctx.world, ctx.pawn, &format!("празднует вместе с {who}!"));
    crate::speech::run_emote(ctx.world, ctx.pawn, "flip");
    DELAY_SUCCEED
}

/// `/datum/action/cooldown/mob_cooldown/bot/vibe` on someone else (`vibe`): a random colour
/// (grey once emagged) on the bot and its light, and every 30 s the party moodlet of the humans
/// next to it.
pub fn vibe(world: &mut World, mob: Entity, now: f64) {
    let Some(mut state) = world.get::<Vibe>(mob).copied() else {
        return;
    };
    if now < state.ready_at {
        return;
    }
    state.ready_at = now + VIBE_COOLDOWN;
    let emagged = world.get::<Bot>(mob).is_some_and(Bot::emagged);
    let color = if emagged {
        COLOR_GRAY
    } else {
        let mut rng = world.resource_mut::<crate::combat::CombatRng>();
        [0; 3].map(|_| rng.range(0, 255) as u8)
    };
    set_vibe_color(world, mob, Some(color));
    if now >= state.mood_ready_at
        && let Some(&pos) = world.get::<TilePos>(mob)
    {
        let event = if emagged {
            &DEPRESSING_PARTY
        } else {
            &FESTIVE_PARTY
        };
        let near: Vec<Entity> = world
            .resource::<SpatialIndex>()
            .in_radius(pos, 1)
            .filter(|&e| e != mob && super::ai::is_human(world, e))
            .collect();
        for human in near {
            crate::mood::add_event(world, human, VIBE_CATEGORY, event);
        }
        state.mood_ready_at = now + VIBE_MOOD_SECS;
    }
    world.entity_mut(mob).insert(state);
}

/// `add_atom_colour(TEMPORARY_COLOUR_PRIORITY)` and `set_light_color` (`None`: `remove_colors`).
fn set_vibe_color(world: &mut World, mob: Entity, color: Option<[u8; 3]>) {
    let tint = color.map(|[r, g, b]| [r, g, b, 255]);
    if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(mob)
        && look.color != tint
    {
        look.color = tint;
    }
    // `set_light_color(null)`: tg's default `light_color` (`COLOR_WHITE`).
    let light = color.unwrap_or([255, 255, 255]);
    if let Some(mut optics) = world.get_mut::<ss13_shared::Optics>(mob)
        && optics.light.is_some_and(|l| l.color != light)
        && let Some(source) = optics.light.as_mut()
    {
        source.color = light;
    }
}

/// `COMSIG_BOT_RESET` -> `remove_colors` of the vibe ability.
pub fn vibe_reset(world: &mut World, mob: Entity) {
    if world.get::<Vibe>(mob).is_some() {
        set_vibe_color(world, mob, None);
    }
}

/// The custom controls of these kinds (`ui_data`): the securitron's, then the kind's own.
pub fn toggles(kind: BotKind) -> &'static [(&'static str, u32)] {
    use super::{SECBOT_CHECK_IDS, SECBOT_CHECK_RECORDS, SECBOT_HANDCUFF_TARGET};
    match kind {
        BotKind::Ed209 => &[
            ("handcuff", SECBOT_HANDCUFF_TARGET),
            ("check_ids", SECBOT_CHECK_IDS),
            ("check_records", SECBOT_CHECK_RECORDS),
        ],
        BotKind::Honk => &[
            ("slip_people", HONKBOT_MODE_SLIP),
            ("fake_cuff", SECBOT_HANDCUFF_TARGET),
            ("check_ids", SECBOT_CHECK_IDS),
            ("check_records", SECBOT_CHECK_RECORDS),
        ],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controllers_pick_their_trees() {
        let c = |p: &str| format!("/datum/ai_controller/basic_controller/bot{p}");
        assert!(tree(&c("/ed209")).is_some());
        assert!(tree(&c("/ed209/syndicate")).is_some());
        assert!(tree(&c("/honkbot")).is_some());
        assert!(tree(&c("/hygienebot")).is_some());
        assert!(tree(&c("/dedbot")).is_some());
        assert!(tree(&c("/secbot/super_beepsky")).is_some());
        assert!(tree(&c("/secbot")).is_none());
        assert!(tree(&c("/vibebot")).is_some());
    }

    #[test]
    fn kind_toggles_follow_tg_names() {
        assert_eq!(
            toggles(BotKind::Honk)[0],
            ("slip_people", HONKBOT_MODE_SLIP)
        );
        assert_eq!(toggles(BotKind::Ed209).len(), 3);
        assert!(toggles(BotKind::Sec).is_empty());
    }
}
