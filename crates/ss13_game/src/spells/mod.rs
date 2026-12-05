//! Spells (server) after tg `/datum/action/cooldown/spell` (`code/modules/spells/spell.dm`) and
//! the spell types of `code/modules/spells/spell_types/` the wizard's book sells.
//!
//! - A mob's spells are [`Spells`]: each known spell with its level and the time it is ready
//!   again. Every spell is a button of the mob's [`crate::actions`] row (id `spell:<type>`,
//!   tg `button_icon_state` on `bg_spell`); its name carries the level's title ("Quickened
//!   Fireball", `get_spell_title`). Learning a known spell again levels it up
//!   (`level_spell`): `cooldown_reduction_per_rank` off the cooldown, at least 0.25 s.
//! - The button (tg `Trigger` -> `IsAvailable` -> `can_cast_spell`): conscious, not phased, the
//!   station z-level for `SPELL_REQUIRES_STATION`, no antimagic on the caster for
//!   `SPELL_REQUIRES_NO_ANTIMAGIC` ([`can_cast_magic`]), and a human needs a casting robe and a
//!   casting hat (or eyewear) for `SPELL_REQUIRES_WIZARD_GARB` (every `/obj/item/clothing/suit/
//!   wizrobe` and `/obj/item/clothing/head/wizard`, the fake ones included, as tg's
//!   `TRAIT_CASTING_CLOTHING`); other mobs need any casting item worn.
//! - Targeting: a self spell casts at once; a pointed spell (`/pointed`) arms on the button and
//!   casts on the next click within `cast_range` (a click on a floor picks a mob standing there,
//!   tg `aim_assist`), the button again disarms it; a touch spell (`/touch`) puts its hand in an
//!   empty hand and casts when the hand hits a living mob in reach, the button again takes the
//!   hand back.
//! - Casting (`Activate`): `before_cast` (a shouted or whispered spell fails without a tongue,
//!   2 s cooldown), the invocation (`INVOCATION_SHOUT` says it, `INVOCATION_WHISPER` whispers it,
//!   half the time garbled with `` ` `` for spaces) and the spell's sound, the effect, the
//!   cooldown, then `after_cast`'s sparks and smoke.
//! - Antimagic ([`can_block_magic`], [`can_cast_magic`]): a null rod or the syndicate bible
//!   (`MAGIC_RESISTANCE | MAGIC_RESISTANCE_HOLY`), a bible (`HOLY`) held or worn (not in a bag)
//!   blocks spells cast on its bearer and stops it casting; holy water in the blood is tg's
//!   `TRAIT_HOLY`. Spells and magic bolts that tg checks call it.
//!
//! The effects are in [`effects`] (the later pointed spells in [`pointed`], the later touch
//! spells in [`touch`]), staves and wands in [`magic_guns`].
// shortcut: antimagic with charges (the holymelon helmet, the psyker's) and from implants or
// organs is not ported; no spell levels past the spellbook's limits from admins, no
// `TRAIT_EMOTEMUTE`, no `COMSIG_MOB_PRE_INVOCATION` (chuuni) and no
// splattercasting; the buttons share the action row with other antagonists'
// own buttons (`crate::actions::set_buttons` replaces the row: a heretic wizard loses the spell
// buttons until the next spell refresh).

pub mod cone;
pub mod conjure;
pub mod effects;
pub mod magic_guns;
pub mod pointed;
pub mod shapeshift;
pub mod telepathy;
pub mod touch;

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_chat::server::{say_message, whisper_message};
use ss13_mapload::IconIndex;
use ss13_mapload::fidelity::is_under;
use ss13_net::chat::server::SendChat;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::{UiActed, UiSystems};
use ss13_world::SpatialIndex;

use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::click::{ClickIntercept, InterceptedClick};
use crate::health::{Health, Stat};
use crate::human::HumanLook;
use crate::inventory::Inventory;
use crate::server::PlayerMob;

pub use effects::{BoltKind, JauntStep, Jaunting, MagicBolt, SummonMark, TouchHand};
pub use magic_guns::MagicGun;

/// `MAGIC_RESISTANCE`, `MAGIC_RESISTANCE_MIND`, `MAGIC_RESISTANCE_HOLY`.
pub const MAGIC_RESISTANCE: u32 = 1 << 0;
pub const MAGIC_RESISTANCE_MIND: u32 = 1 << 1;
pub const MAGIC_RESISTANCE_HOLY: u32 = 1 << 2;

/// `SPELL_REQUIRES_*` (`code/__DEFINES/magic.dm`).
pub const SPELL_REQUIRES_WIZARD_GARB: u32 = 1 << 0;
pub const SPELL_REQUIRES_HUMAN: u32 = 1 << 1;
pub const SPELL_REQUIRES_NO_ANTIMAGIC: u32 = 1 << 4;
pub const SPELL_REQUIRES_STATION: u32 = 1 << 5;
pub const SPELL_REQUIRES_MIND: u32 = 1 << 6;
pub const SPELL_REQUIRES_MIME_VOW: u32 = 1 << 7;
/// The default `spell_requirements`.
const GARB_AND_NO_ANTIMAGIC: u32 = SPELL_REQUIRES_WIZARD_GARB | SPELL_REQUIRES_NO_ANTIMAGIC;

pub const SPELLS_DMI: &str = "icons/mob/actions/actions_spells.dmi";
const BACKGROUNDS_DMI: &str = "icons/mob/actions/backgrounds.dmi";
const BUTTON_PREFIX: &str = "spell:";
/// `garbled_invocation_prob`.
const GARBLED_INVOCATION_PROB: f32 = 50.0;
/// `level_spell`: "0 second CD starts to break things".
const MIN_COOLDOWN: f64 = 0.25;
/// `before_cast`: a tongueless caster's `StartCooldown(2 SECONDS)`.
const TONGUELESS_COOLDOWN: f64 = 2.0;

/// The casting robes and hats (`TRAIT_CASTING_CLOTHING`).
const CASTING_SUITS: [&str; 1] = ["/obj/item/clothing/suit/wizrobe"];
const CASTING_HATS: [&str; 1] = ["/obj/item/clothing/head/wizard"];
const CASTING_EYES: [&str; 1] = ["/obj/item/clothing/glasses/eyepatch/medical/chuuni"];

/// `invocation_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invocation {
    None,
    Shout,
    Whisper,
    /// `INVOCATION_EMOTE`: `invocation` seen by others, `invocation_self_message` by the caster.
    Emote,
}

/// How the spell picks what it is cast on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Targeting {
    /// Cast on the caster when the button is pressed.
    Caster,
    /// `/datum/action/cooldown/spell/pointed`: `cast_range` tiles.
    Pointed { range: u32 },
    /// `/datum/action/cooldown/spell/touch`: the `hand_path` item.
    Touch { hand: &'static str },
}

/// The ported spells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Spell {
    MagicMissile,
    Fireball,
    LightningBolt,
    Smite,
    Blind,
    DisableTech,
    Repulse,
    Smoke,
    Forcewall,
    Knock,
    Blink,
    Teleport,
    EtherealJaunt,
    Swap,
    SummonItem,
    Charge,
    Bees,
    Carp,
    Cheese,
    ConstructShell,
    ConstructShellLesser,
    Creature,
    CultFloor,
    CultWall,
    EdSwarm,
    InvisibleChair,
    InvisibleWall,
    LinkWorlds,
    Presents,
    Simian,
    Soulstone,
    SoulstoneCult,
    SoulstoneNoncult,
    SoulstonePurified,
    SoulstoneMystic,
    TheTraps,
    InfiniteGuns,
    ArcaneBarrage,
    InvisibleBox,
    SpellPacket,
    Snowball,
    DragonForm,
    GorillaForm,
    PolarBearForm,
    WolfForm,
    WildShapeshift,
    ConeOfCold,
    TeslaBlast,
    GauntletEcho,
    Telepathy,
    /// Santa's (`area_teleport/wizard/santa`): no robes, no antimagic check, the area unsaid.
    SantaTeleport,
    /// The mime's "Break Vow" (`crate::jobs::service`).
    VowOfSilence,
    SacredFlame,
    UntieShoes,
    BarnyardCurse,
    AbyssalGaze,
    Dominate,
    FingerGuns,
    Terrorize,
    SpellCards,
    MindSwap,
    ScreamForMe,
    DuffelCurse,
    LesserHeal,
}

/// A spell type's vars.
#[derive(Clone, Copy, Debug)]
pub struct SpellDef {
    pub spell: Spell,
    pub path: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// `button_icon_state` in [`SPELLS_DMI`].
    pub icon: &'static str,
    /// Played at the caster on cast; empty: none.
    pub sound: &'static str,
    /// `cooldown_time`, seconds.
    pub cooldown: f64,
    pub cooldown_reduction_per_rank: f64,
    pub max_level: u8,
    pub invocation: &'static str,
    pub invocation_type: Invocation,
    pub requirements: u32,
    pub antimagic: u32,
    pub targeting: Targeting,
    /// `active_msg`, `deactive_msg` of pointed spells (empty: tg's defaults).
    pub active_msg: &'static str,
    pub deactive_msg: &'static str,
    /// `active_overlay_icon_state`.
    pub active_border: &'static str,
    /// `button_icon`; empty: [`SPELLS_DMI`].
    pub dmi: &'static str,
    /// `background_icon_state`, `overlay_icon_state`.
    pub background: &'static str,
    pub overlay: &'static str,
    /// `garbled_invocation_prob != 0`.
    pub garble: bool,
    /// `invocation_self_message` of an emote invocation.
    pub emote_self: &'static str,
}

const fn def(spell: Spell, path: &'static str, name: &'static str) -> SpellDef {
    SpellDef {
        spell,
        path,
        name,
        desc: "",
        icon: "spell_default",
        sound: "",
        cooldown: 0.0,
        cooldown_reduction_per_rank: 0.0,
        max_level: 5,
        invocation: "",
        invocation_type: Invocation::None,
        requirements: GARB_AND_NO_ANTIMAGIC,
        antimagic: MAGIC_RESISTANCE,
        targeting: Targeting::Caster,
        active_msg: "",
        deactive_msg: "",
        active_border: "bg_spell_border_active_red",
        dmi: "",
        background: "bg_spell",
        overlay: "bg_spell_border",
        garble: true,
        emote_self: "",
    }
}

/// Every ported spell, in [`Spell`] order.
pub static SPELLS: [SpellDef; 64] = [
    SpellDef {
        desc: "This spell fires several, slow moving, magic projectiles at nearby targets.",
        icon: "magicm",
        sound: "sound/effects/magic/magic_missile.ogg",
        cooldown: 20.0,
        cooldown_reduction_per_rank: 3.5,
        invocation: "FORTI GY AMA!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::MagicMissile,
            "/datum/action/cooldown/spell/aoe/magic_missile",
            "Magic Missile",
        )
    },
    SpellDef {
        desc: "This spell fires an explosive fireball at a target.",
        icon: "fireball0",
        sound: "sound/effects/magic/fireball.ogg",
        cooldown: 6.0,
        cooldown_reduction_per_rank: 1.0,
        invocation: "ONI SOMA!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        targeting: Targeting::Pointed { range: 8 },
        active_msg: "You prepare to cast your fireball spell!",
        deactive_msg: "You extinguish your fireball... for now.",
        ..def(
            Spell::Fireball,
            "/datum/action/cooldown/spell/pointed/projectile/fireball",
            "Fireball",
        )
    },
    SpellDef {
        desc: "Fire a lightning bolt at your foes! It will jump between targets, but can't knock \
               them down.",
        icon: "lightning",
        sound: "sound/effects/magic/lightningbolt.ogg",
        cooldown: 10.0,
        cooldown_reduction_per_rank: 2.0,
        invocation: "P'WAH, UNLIM'TED P'WAH!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        targeting: Targeting::Pointed { range: 7 },
        active_msg: "You energize your hands with arcane lightning!",
        deactive_msg: "You let the energy flow out of your hands back into yourself...",
        active_border: "bg_spell_border_active_yellow",
        ..def(
            Spell::LightningBolt,
            "/datum/action/cooldown/spell/pointed/projectile/lightningbolt",
            "Lightning Bolt",
        )
    },
    SpellDef {
        desc: "This spell charges your hand with an unholy energy that can be used to cause a \
               touched victim to violently explode.",
        icon: "gib",
        sound: "sound/effects/magic/disintegrate.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 10.0,
        invocation: "EI NATH!!",
        invocation_type: Invocation::Shout,
        targeting: Targeting::Touch {
            hand: "/obj/item/melee/touch_attack/smite",
        },
        ..def(
            Spell::Smite,
            "/datum/action/cooldown/spell/touch/smite",
            "Smite",
        )
    },
    SpellDef {
        desc: "This spell temporarily blinds a single target.",
        icon: "blind",
        sound: "sound/effects/magic/blind.ogg",
        cooldown: 30.0,
        cooldown_reduction_per_rank: 6.25,
        invocation: "STI KALY.",
        invocation_type: Invocation::Whisper,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        targeting: Targeting::Pointed { range: 7 },
        active_msg: "You prepare to blind a target...",
        ..def(
            Spell::Blind,
            "/datum/action/cooldown/spell/pointed/blind",
            "Blind",
        )
    },
    SpellDef {
        desc: "This spell disables all weapons, cameras and most other technology in range.",
        icon: "emp",
        sound: "sound/effects/magic/disable_tech.ogg",
        cooldown: 40.0,
        cooldown_reduction_per_rank: 5.0,
        invocation: "NEC CANTIO!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::DisableTech,
            "/datum/action/cooldown/spell/emp/disable_tech",
            "Disable Tech",
        )
    },
    SpellDef {
        desc: "This spell throws everything around the user away.",
        icon: "repulse",
        sound: "sound/effects/magic/repulse.ogg",
        cooldown: 40.0,
        cooldown_reduction_per_rank: 6.25,
        invocation: "GITTAH WEIGH!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Repulse,
            "/datum/action/cooldown/spell/aoe/repulse/wizard",
            "Repulse",
        )
    },
    SpellDef {
        desc: "This spell spawns a cloud of smoke at your location. People within will begin to \
               choke and drop their items.",
        icon: "smoke",
        cooldown: 12.0,
        cooldown_reduction_per_rank: 2.5,
        requirements: 0,
        ..def(Spell::Smoke, "/datum/action/cooldown/spell/smoke", "Smoke")
    },
    SpellDef {
        desc: "Create a magical barrier that only you can pass through.",
        icon: "shield",
        sound: "sound/effects/magic/forcewall.ogg",
        cooldown: 10.0,
        cooldown_reduction_per_rank: 1.25,
        invocation: "TARCOL MINTI ZHERI!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        ..def(
            Spell::Forcewall,
            "/datum/action/cooldown/spell/forcewall",
            "Forcewall",
        )
    },
    SpellDef {
        desc: "This spell opens nearby doors and closets.",
        icon: "knock",
        sound: "sound/effects/magic/knock.ogg",
        cooldown: 10.0,
        cooldown_reduction_per_rank: 2.0,
        invocation: "AULIE OXIN FIERA!",
        invocation_type: Invocation::Whisper,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        ..def(
            Spell::Knock,
            "/datum/action/cooldown/spell/aoe/knock",
            "Knock",
        )
    },
    SpellDef {
        desc: "This spell randomly teleports you a short distance.",
        icon: "blink",
        sound: "sound/effects/magic/blink.ogg",
        cooldown: 2.0,
        cooldown_reduction_per_rank: 0.4,
        ..def(
            Spell::Blink,
            "/datum/action/cooldown/spell/teleport/radius_turf/blink",
            "Blink",
        )
    },
    SpellDef {
        desc: "This spell teleports you to an area of your selection.",
        icon: "teleport",
        sound: "sound/effects/magic/teleport_diss.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 20.0,
        max_level: 3,
        invocation: "SCYAR NILA",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Teleport,
            "/datum/action/cooldown/spell/teleport/area_teleport/wizard",
            "Teleport",
        )
    },
    SpellDef {
        desc: "This spell turns your form ethereal, temporarily making you invisible and able to \
               pass through walls.",
        icon: "jaunt",
        sound: "sound/effects/magic/ethereal_enter.ogg",
        cooldown: 30.0,
        cooldown_reduction_per_rank: 5.0,
        ..def(
            Spell::EtherealJaunt,
            "/datum/action/cooldown/spell/jaunt/ethereal_jaunt",
            "Ethereal Jaunt",
        )
    },
    SpellDef {
        desc: "This spell allows you to swap locations with any living being. RMB: Mark a \
               secondary swap target. This secondary swap target will be discarded once you \
               swap, or else you can click yourself with the RMB to discard your secondary \
               target.",
        icon: "swap",
        cooldown: 25.0,
        cooldown_reduction_per_rank: 10.0,
        max_level: 3,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC | SPELL_REQUIRES_STATION,
        targeting: Targeting::Pointed { range: 9 },
        active_msg: "You prepare to swap locations with a target...",
        active_border: "bg_spell_border_active_blue",
        ..def(
            Spell::Swap,
            "/datum/action/cooldown/spell/pointed/swap",
            "Swap",
        )
    },
    SpellDef {
        desc: "This spell can be used to recall a previously marked item to your hand from \
               anywhere in the universe.",
        icon: "summons",
        cooldown: 10.0,
        max_level: 1,
        invocation: "Gar Yok!",
        invocation_type: Invocation::Whisper,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        ..def(
            Spell::SummonItem,
            "/datum/action/cooldown/spell/summonitem",
            "Instant Summons",
        )
    },
    SpellDef {
        desc: "This spell can be used to recharge a variety of things in your hands, from \
               magical artifacts to electrical components. A creative wizard can even use it to \
               grant magical power to a fellow magic user.",
        icon: "charge",
        sound: "sound/effects/magic/charge.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 5.0,
        invocation: "Diri Cel!",
        invocation_type: Invocation::Whisper,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        ..def(
            Spell::Charge,
            "/datum/action/cooldown/spell/charge",
            "Charge",
        )
    },
    SpellDef {
        desc: "This spell magically kicks a transdimensional beehive, instantly summoning a \
               swarm of bees to your location. These bees are NOT friendly to anyone.",
        icon: "bee",
        sound: "sound/mobs/humanoids/moth/scream_moth.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 10.0,
        invocation: "NOT THE BEES!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Bees,
            "/datum/action/cooldown/spell/conjure/bee",
            "Lesser Summon Bees",
        )
    },
    SpellDef {
        desc: "This spell conjures a simple carp.",
        sound: "sound/effects/magic/summon_karp.ogg",
        cooldown: 120.0,
        invocation: "NOUK FHUNMM SACP RISSKA!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Carp,
            "/datum/action/cooldown/spell/conjure/carp",
            "Summon Carp",
        )
    },
    SpellDef {
        desc: "This spell conjures a bunch of cheese wheels. What the hell?",
        icon: "cheese",
        sound: "sound/effects/magic/summonitems_generic.ogg",
        cooldown: 60.0,
        requirements: 0,
        invocation: "PL'YR DOT PL'CTM' OOO'B'ABEE G!",
        invocation_type: Invocation::Shout,
        garble: false,
        ..def(
            Spell::Cheese,
            "/datum/action/cooldown/spell/conjure/cheese",
            "Summon Cheese",
        )
    },
    SpellDef {
        desc: "This spell conjures a construct which may be controlled by Shades.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "artificer",
        sound: "sound/effects/magic/summonitems_generic.ogg",
        cooldown: 60.0,
        requirements: 0,
        ..def(
            Spell::ConstructShell,
            "/datum/action/cooldown/spell/conjure/construct",
            "Summon Construct Shell",
        )
    },
    SpellDef {
        desc: "This spell conjures a construct which may be controlled by Shades.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "artificer",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/effects/magic/summonitems_generic.ogg",
        cooldown: 180.0,
        requirements: 0,
        ..def(
            Spell::ConstructShellLesser,
            "/datum/action/cooldown/spell/conjure/construct/lesser",
            "Create Construct Shell",
        )
    },
    SpellDef {
        desc: "This spell tears the fabric of reality, allowing horrific daemons to spill forth.",
        sound: "sound/effects/magic/summonitems_generic.ogg",
        cooldown: 120.0,
        requirements: 0,
        invocation: "IA IA!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Creature,
            "/datum/action/cooldown/spell/conjure/creature",
            "Summon Creature Swarm",
        )
    },
    SpellDef {
        desc: "This spell constructs a cult floor.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "floorconstruct",
        background: "bg_cult",
        overlay: "bg_cult_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 2.0,
        requirements: 0,
        ..def(
            Spell::CultFloor,
            "/datum/action/cooldown/spell/conjure/cult_floor",
            "Summon Cult Floor",
        )
    },
    SpellDef {
        desc: "This spell constructs a cult wall.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "lesserconstruct",
        background: "bg_cult",
        overlay: "bg_cult_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 10.0,
        requirements: 0,
        ..def(
            Spell::CultWall,
            "/datum/action/cooldown/spell/conjure/cult_wall",
            "Summon Cult Wall",
        )
    },
    SpellDef {
        desc: "This spell dispenses wizard justice.",
        sound: "sound/items/tools/welder.ogg",
        ..def(
            Spell::EdSwarm,
            "/datum/action/cooldown/spell/conjure/summon_ed_swarm",
            "Dispense Wizard Justice",
        )
    },
    SpellDef {
        desc: "The mime's performance transmutates a chair into physical reality.",
        dmi: "icons/mob/actions/actions_mime.dmi",
        icon: "invisible_chair",
        background: "bg_mime",
        overlay: "bg_mime_border",
        cooldown: 30.0,
        max_level: 1,
        invocation: "%CASTER pulls out an invisible chair and sits down.",
        invocation_type: Invocation::Emote,
        emote_self: "You conjure an invisible chair and sit down.",
        requirements: SPELL_REQUIRES_HUMAN | SPELL_REQUIRES_MIME_VOW,
        antimagic: 0,
        ..def(
            Spell::InvisibleChair,
            "/datum/action/cooldown/spell/conjure/invisible_chair",
            "Invisible Chair",
        )
    },
    SpellDef {
        desc: "The mime's performance transmutates a wall into physical reality.",
        dmi: "icons/mob/actions/actions_mime.dmi",
        icon: "invisible_wall",
        background: "bg_mime",
        overlay: "bg_mime_border",
        cooldown: 30.0,
        max_level: 1,
        invocation: "%CASTER looks as if a wall is in front of %PRONOUN_them.",
        invocation_type: Invocation::Emote,
        emote_self: "You form a wall in front of yourself.",
        requirements: SPELL_REQUIRES_HUMAN | SPELL_REQUIRES_MIME_VOW,
        antimagic: 0,
        ..def(
            Spell::InvisibleWall,
            "/datum/action/cooldown/spell/conjure/invisible_wall",
            "Invisible Wall",
        )
    },
    SpellDef {
        desc: "A whole new dimension for you to play with! They won't be happy about it, though.",
        dmi: "icons/mob/simple/lavaland/nest.dmi",
        icon: "nether",
        sound: "sound/items/weapons/marauder.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 10.0,
        invocation: "FL'NT N' ST'L!",
        invocation_type: Invocation::Shout,
        requirements: 0,
        ..def(
            Spell::LinkWorlds,
            "/datum/action/cooldown/spell/conjure/link_worlds",
            "Link Worlds",
        )
    },
    SpellDef {
        desc: "This spell lets you reach into S-space and retrieve presents! Yay!",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 13.75,
        invocation: "HO HO HO!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Presents,
            "/datum/action/cooldown/spell/conjure/presents",
            "Conjure Presents!",
        )
    },
    SpellDef {
        desc: "This spell reaches deep into the elemental plane of bananas (the monkey one, not \
               the clown one), and summons monkeys and gorillas that will promptly flip out and \
               attack everything in sight. Fun! Their lesser, easily manipulable minds will be \
               convinced you are one of their allies, but only for a minute. Unless you also are \
               a monkey.",
        icon: "simian",
        sound: "sound/music/antag/monkey.ogg",
        cooldown: 90.0,
        cooldown_reduction_per_rank: 15.0,
        invocation: "OOGA OOGA OOGA!!!!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::Simian,
            "/datum/action/cooldown/spell/conjure/simian",
            "Summon Simians",
        )
    },
    SpellDef {
        desc: "This spell reaches into Nar'Sie's realm, summoning one of the legendary fragments \
               across time and space.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "summonsoulstone",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 240.0,
        requirements: 0,
        ..def(
            Spell::Soulstone,
            "/datum/action/cooldown/spell/conjure/soulstone",
            "Summon Soulstone",
        )
    },
    SpellDef {
        desc: "This spell reaches into Nar'Sie's realm, summoning one of the legendary fragments \
               across time and space.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "summonsoulstone",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 360.0,
        requirements: 0,
        ..def(
            Spell::SoulstoneCult,
            "/datum/action/cooldown/spell/conjure/soulstone/cult",
            "Create Nar'sian Soulstone",
        )
    },
    SpellDef {
        desc: "This spell reaches into Nar'Sie's realm, summoning one of the legendary fragments \
               across time and space.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "summonsoulstone",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 240.0,
        requirements: 0,
        ..def(
            Spell::SoulstoneNoncult,
            "/datum/action/cooldown/spell/conjure/soulstone/noncult",
            "Create Soulstone",
        )
    },
    SpellDef {
        desc: "This spell reaches into Nar'Sie's realm, summoning one of the legendary fragments \
               across time and space.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "summonsoulstone",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 240.0,
        requirements: 0,
        ..def(
            Spell::SoulstonePurified,
            "/datum/action/cooldown/spell/conjure/soulstone/purified",
            "Create Purified Soulstone",
        )
    },
    SpellDef {
        desc: "This spell reaches into Nar'Sie's realm, summoning one of the legendary fragments \
               across time and space.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "summonsoulstone",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 240.0,
        requirements: 0,
        ..def(
            Spell::SoulstoneMystic,
            "/datum/action/cooldown/spell/conjure/soulstone/mystic",
            "Create Mystic Soulstone",
        )
    },
    SpellDef {
        desc: "Summon a number of traps around you. They will damage and enrage any enemies that \
               step on them.",
        icon: "the_traps",
        sound: "sound/items/tools/welder.ogg",
        cooldown: 25.0,
        cooldown_reduction_per_rank: 5.0,
        invocation: "CAVERE INSIDIAS!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::TheTraps,
            "/datum/action/cooldown/spell/conjure/the_traps",
            "The Traps!",
        )
    },
    SpellDef {
        desc: "Why reload when you have infinite guns? Summons an unending stream of bolt action \
               rifles that deal little damage, but will knock targets down. Requires both hands \
               free to use. Learning this spell makes you unable to learn Arcane Barrage.",
        icon: "bolt_action",
        cooldown: 75.0,
        cooldown_reduction_per_rank: 18.5,
        ..def(
            Spell::InfiniteGuns,
            "/datum/action/cooldown/spell/conjure_item/infinite_guns/gun",
            "Lesser Summon Guns",
        )
    },
    SpellDef {
        desc: "Fire a torrent of arcane energy at your foes with this (powerful) spell. Deals \
               much more damage than Lesser Summon Guns, but won't knock targets down. Requires \
               both hands free to use. Learning this spell makes you unable to learn Lesser \
               Summon Gun.",
        icon: "arcane_barrage",
        cooldown: 75.0,
        cooldown_reduction_per_rank: 18.5,
        ..def(
            Spell::ArcaneBarrage,
            "/datum/action/cooldown/spell/conjure_item/infinite_guns/arcane_barrage",
            "Arcane Barrage",
        )
    },
    SpellDef {
        desc: "The mime's performance transmutates a box into physical reality.",
        dmi: "icons/mob/actions/actions_mime.dmi",
        icon: "invisible_box",
        background: "bg_mime",
        overlay: "bg_mime_border",
        cooldown: 30.0,
        max_level: 1,
        invocation: "%CASTER moves %PRONOUN_their hands in the shape of a box, pressing a \
                     box out of the air.",
        invocation_type: Invocation::Emote,
        emote_self: "You conjure up an invisible box, large enough to store a few things.",
        requirements: SPELL_REQUIRES_HUMAN | SPELL_REQUIRES_MIME_VOW,
        antimagic: 0,
        ..def(
            Spell::InvisibleBox,
            "/datum/action/cooldown/spell/conjure_item/invisible_box",
            "Invisible Box",
        )
    },
    SpellDef {
        desc: "Forged from eldrich energies, a packet of pure power, known as a spell packet \
               will appear in your hand, that - when thrown - will stun the target.",
        icon: "thrownlightning",
        cooldown: 1.0,
        max_level: 1,
        ..def(
            Spell::SpellPacket,
            "/datum/action/cooldown/spell/conjure_item/spellpacket",
            "Thrown Lightning",
        )
    },
    SpellDef {
        desc: "Concentrates cryokinetic forces to create snowballs, useful for throwing at \
               people.",
        dmi: "icons/obj/toys/toy.dmi",
        icon: "snowball",
        cooldown: 1.5,
        requirements: 0,
        antimagic: 0,
        ..def(
            Spell::Snowball,
            "/datum/action/cooldown/spell/conjure_item/snowball",
            "Snowball",
        )
    },
    SpellDef {
        desc: "Take on the shape a lesser ash drake.",
        icon: "shapeshift",
        cooldown: 10.0,
        requirements: 0,
        invocation: "%CASTER lets out a mighty roar!",
        invocation_type: Invocation::Emote,
        emote_self: "You let out a mighty roar!",
        ..def(
            Spell::DragonForm,
            "/datum/action/cooldown/spell/shapeshift/dragon",
            "Dragon Form",
        )
    },
    SpellDef {
        desc: "Take on the shape of a powerful gorilla.",
        icon: "return_to_monkey",
        cooldown: 10.0,
        requirements: 0,
        invocation: "B'NA NAH-SLEMA!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::GorillaForm,
            "/datum/action/cooldown/spell/shapeshift/gorilla",
            "Gorilla Form",
        )
    },
    SpellDef {
        desc: "Take on the shape of a polar bear.",
        icon: "shapeshift",
        cooldown: 10.0,
        requirements: 0,
        invocation: "%CASTER lets out a mighty roar!",
        invocation_type: Invocation::Emote,
        emote_self: "You let out a mighty roar!",
        ..def(
            Spell::PolarBearForm,
            "/datum/action/cooldown/spell/shapeshift/polar_bear",
            "Polar Bear Form",
        )
    },
    SpellDef {
        desc: "Take on the shape a wolf.",
        icon: "shapeshift",
        cooldown: 10.0,
        requirements: 0,
        invocation: "%CASTER lets out a mighty growl!",
        invocation_type: Invocation::Emote,
        emote_self: "You let out a mighty growl!",
        ..def(
            Spell::WolfForm,
            "/datum/action/cooldown/spell/shapeshift/wolf",
            "Wolf Form",
        )
    },
    SpellDef {
        desc: "Take on the shape of another for a time to use their natural abilities. Once \
               you've made your choice, it cannot be changed.",
        icon: "shapeshift",
        cooldown: 20.0,
        cooldown_reduction_per_rank: 8.0,
        max_level: 3,
        invocation: "RAC'WA NO!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        ..def(
            Spell::WildShapeshift,
            "/datum/action/cooldown/spell/shapeshift/wizard",
            "Wild Shapeshift",
        )
    },
    SpellDef {
        desc: "Shoots out a freezing cone in front of you.",
        cooldown: 30.0,
        cooldown_reduction_per_rank: 4.0,
        invocation: "ISAGE!",
        invocation_type: Invocation::Shout,
        ..def(
            Spell::ConeOfCold,
            "/datum/action/cooldown/spell/cone/staggered/cone_of_cold",
            "Cone of Cold",
        )
    },
    SpellDef {
        desc: "Charge up a tesla arc and release it at random nearby targets! You can move \
               freely while it charges. The arc jumps between targets and can knock them down.",
        icon: "lightning",
        sound: "sound/effects/magic/lightningbolt.ogg",
        cooldown: 30.0,
        cooldown_reduction_per_rank: 6.75,
        invocation: "UN'LTD P'WAH!",
        invocation_type: Invocation::Shout,
        active_border: "bg_spell_border_active_yellow",
        ..def(
            Spell::TeslaBlast,
            "/datum/action/cooldown/spell/charged/beam/tesla",
            "Tesla Blast",
        )
    },
    SpellDef {
        desc: "Channels energy into your gauntlet - firing its essence forward in a slow moving, \
               yet devastating, attack.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "cultfist",
        background: "bg_demon",
        overlay: "bg_demon_border",
        sound: "sound/items/weapons/resonator_blast.ogg",
        cooldown: 35.0,
        requirements: 0,
        ..def(
            Spell::GauntletEcho,
            "/datum/action/cooldown/spell/basic_projectile/juggernaut",
            "Gauntlet Echo",
        )
    },
    SpellDef {
        desc: "Телепатически передает сообщение цели.",
        dmi: "icons/mob/actions/actions_revenant.dmi",
        icon: "r_transmit",
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        antimagic: MAGIC_RESISTANCE_MIND,
        ..def(
            Spell::Telepathy,
            "/datum/action/cooldown/spell/list_target/telepathy",
            "Telepathy",
        )
    },
    SpellDef {
        desc: "This spell teleports you to an area of your selection.",
        icon: "teleport",
        sound: "sound/effects/magic/teleport_diss.ogg",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 20.0,
        max_level: 3,
        invocation: "HO HO HO!",
        invocation_type: Invocation::Shout,
        requirements: 0,
        antimagic: 0,
        ..def(
            Spell::SantaTeleport,
            "/datum/action/cooldown/spell/teleport/area_teleport/wizard/santa",
            "Santa Teleport",
        )
    },
    SpellDef {
        desc: "Break your vow of silence. Permanently.",
        dmi: "icons/mob/actions/actions_mime.dmi",
        icon: "mime_speech",
        background: "bg_mime",
        overlay: "bg_mime_border",
        max_level: 1,
        requirements: 0,
        antimagic: 0,
        garble: false,
        ..def(
            Spell::VowOfSilence,
            "/datum/action/cooldown/spell/vow_of_silence",
            "Break Vow",
        )
    },
    SpellDef {
        desc: "Makes everyone around you more flammable, and lights yourself on fire.",
        icon: "sacredflame",
        sound: "sound/effects/magic/fireball.ogg",
        cooldown: 6.0,
        invocation: "FI'RAN DADISKO!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        ..def(
            Spell::SacredFlame,
            "/datum/action/cooldown/spell/aoe/sacred_flame",
            "Sacred Flame",
        )
    },
    SpellDef {
        desc: "This unassuming spell unties and then knots the target's shoes.",
        icon: "lace",
        cooldown: 3.0,
        cooldown_reduction_per_rank: 0.2,
        max_level: 4,
        invocation: "Acetato!",
        invocation_type: Invocation::Shout,
        requirements: 0,
        antimagic: MAGIC_RESISTANCE | MAGIC_RESISTANCE_HOLY,
        // `cast_range = INFINITY`.
        targeting: Targeting::Pointed { range: u32::MAX },
        active_msg: "You prepare to tie your target's shoes!",
        ..def(
            Spell::UntieShoes,
            "/datum/action/cooldown/spell/pointed/untie_shoes",
            "Untie Shoes",
        )
    },
    SpellDef {
        desc: "This spell dooms an unlucky soul to possess the speech and facial attributes of a \
               barnyard animal.",
        icon: "barn",
        cooldown: 15.0,
        cooldown_reduction_per_rank: 3.0,
        invocation: "KN'A FTAGHU, PUCK 'BTHNK!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        targeting: Targeting::Pointed { range: 7 },
        active_msg: "You prepare to curse a target...",
        deactive_msg: "You dispel the curse.",
        ..def(
            Spell::BarnyardCurse,
            "/datum/action/cooldown/spell/pointed/barnyardcurse",
            "Curse of the Barnyard",
        )
    },
    SpellDef {
        desc: "This spell instills a deep terror in your target, temporarily chilling and \
               blinding it.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "abyssal_gaze",
        background: "bg_demon",
        overlay: "bg_demon_border",
        cooldown: 75.0,
        requirements: 0,
        antimagic: MAGIC_RESISTANCE | MAGIC_RESISTANCE_HOLY | MAGIC_RESISTANCE_MIND,
        targeting: Targeting::Pointed { range: 5 },
        active_msg: "You prepare to instill a deep terror in a target...",
        ..def(
            Spell::AbyssalGaze,
            "/datum/action/cooldown/spell/pointed/abyssal_gaze",
            "Abyssal Gaze",
        )
    },
    SpellDef {
        desc: "This spell dominates the mind of a lesser creature to the will of Nar'Sie, \
               allying it only to her direct followers.",
        dmi: "icons/mob/actions/actions_cult.dmi",
        icon: "dominate",
        background: "bg_demon",
        overlay: "bg_demon_border",
        cooldown: 60.0,
        requirements: 0,
        antimagic: MAGIC_RESISTANCE | MAGIC_RESISTANCE_HOLY | MAGIC_RESISTANCE_MIND,
        targeting: Targeting::Pointed { range: 7 },
        active_msg: "You prepare to dominate the mind of a target...",
        ..def(
            Spell::Dominate,
            "/datum/action/cooldown/spell/pointed/dominate",
            "Dominate",
        )
    },
    SpellDef {
        desc: "Shoot up to three mimed bullets from your fingers that damage and mute their \
               targets. Can't be used if you have something in your hands.",
        dmi: "icons/mob/actions/actions_mime.dmi",
        icon: "finger_guns",
        background: "bg_mime",
        overlay: "bg_mime_border",
        cooldown: 30.0,
        max_level: 1,
        invocation: "%CASTER fires %PRONOUN_their finger gun!",
        invocation_type: Invocation::Emote,
        emote_self: "You fire your finger gun!",
        requirements: SPELL_REQUIRES_HUMAN | SPELL_REQUIRES_MIME_VOW,
        antimagic: 0,
        targeting: Targeting::Pointed { range: 20 },
        active_msg: "You draw your fingers!",
        deactive_msg: "You put your fingers at ease. Another time.",
        ..def(
            Spell::FingerGuns,
            "/datum/action/cooldown/spell/pointed/projectile/finger_guns",
            "Finger Guns",
        )
    },
    SpellDef {
        desc: "Project yourself into a victim's mind, inflicting them with terror buildup. Prey \
               will become increasingly terrified. Swatting terrified prey with an open hand \
               will scare and disorient them.",
        icon: "terrify",
        background: "bg_alien",
        overlay: "bg_alien_border",
        cooldown: 25.0,
        requirements: 0,
        antimagic: MAGIC_RESISTANCE_MIND,
        targeting: Targeting::Pointed { range: 9 },
        active_msg: "You prepare to stare down a target...",
        deactive_msg: "You refocus your eyes...",
        ..def(
            Spell::Terrorize,
            "/datum/action/cooldown/spell/pointed/terrorize",
            "Terrorize",
        )
    },
    SpellDef {
        desc: "Blazing hot rapid-fire homing cards. Send your foes to the shadow realm with \
               their mystical power!",
        icon: "spellcard",
        cooldown: 5.0,
        cooldown_reduction_per_rank: 2.0,
        max_level: 3,
        invocation: "Sigi'lu M'Fan 'Tasia!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        targeting: Targeting::Pointed { range: 40 },
        ..def(
            Spell::SpellCards,
            "/datum/action/cooldown/spell/pointed/projectile/spell_cards",
            "Spell Cards",
        )
    },
    SpellDef {
        desc: "This spell allows the user to switch bodies with a target next to him.",
        icon: "mindswap",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 10.0,
        invocation: "GIN'YU CAPAN.",
        invocation_type: Invocation::Whisper,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC | SPELL_REQUIRES_MIND,
        antimagic: MAGIC_RESISTANCE | MAGIC_RESISTANCE_MIND,
        targeting: Targeting::Pointed { range: 1 },
        active_msg: "You prepare to swap minds with a target...",
        deactive_msg: "You dispel mind swap.",
        ..def(
            Spell::MindSwap,
            "/datum/action/cooldown/spell/pointed/mind_transfer",
            "Mind Swap",
        )
    },
    SpellDef {
        desc: "This wicked spell inflicts many severe wounds on your target, causing them to \
               likely bleed to death unless they receive immediate medical attention.",
        icon: "scream_for_me",
        cooldown: 60.0,
        cooldown_reduction_per_rank: 10.0,
        invocation: "SCREAM FOR ME!!",
        invocation_type: Invocation::Shout,
        targeting: Targeting::Touch {
            hand: "/obj/item/melee/touch_attack/scream_for_me",
        },
        ..def(
            Spell::ScreamForMe,
            "/datum/action/cooldown/spell/touch/scream_for_me",
            "Scream For Me",
        )
    },
    SpellDef {
        desc: "A spell that summons a duffel bag demon on the target, slowing them down and \
               slowly eating them.",
        icon: "duffelbag_curse",
        sound: "sound/effects/magic/mm_hit.ogg",
        cooldown: 6.0,
        cooldown_reduction_per_rank: 1.0,
        invocation: "HU'SWCH H'ANS!!",
        invocation_type: Invocation::Shout,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC,
        targeting: Targeting::Touch {
            hand: "/obj/item/melee/touch_attack/duffelbag",
        },
        ..def(
            Spell::DuffelCurse,
            "/datum/action/cooldown/spell/touch/duffelbag",
            "Bestow Cursed Duffel Bag",
        )
    },
    SpellDef {
        desc: "Heals a small amount of brute and burn damage to the caster.",
        sound: "sound/effects/magic/staff_healing.ogg",
        cooldown: 10.0,
        cooldown_reduction_per_rank: 1.25,
        invocation: "Victus sano!",
        invocation_type: Invocation::Whisper,
        requirements: SPELL_REQUIRES_NO_ANTIMAGIC | SPELL_REQUIRES_HUMAN,
        ..def(
            Spell::LesserHeal,
            "/datum/action/cooldown/spell/basic_heal",
            "Lesser Heal",
        )
    },
];

impl Spell {
    pub fn def(self) -> &'static SpellDef {
        &SPELLS[self as usize]
    }

    pub fn from_path(path: &str) -> Option<Self> {
        SPELLS.iter().find(|d| d.path == path).map(|d| d.spell)
    }

    fn button_id(self) -> String {
        format!("{BUTTON_PREFIX}{}", self.def().path)
    }

    fn from_button(id: &str) -> Option<Self> {
        Self::from_path(id.strip_prefix(BUTTON_PREFIX)?)
    }
}

/// `get_spell_title`.
pub fn spell_title(level: u8) -> &'static str {
    match level {
        2 => "Efficient ",
        3 => "Quickened ",
        4 => "Free ",
        5 => "Instant ",
        6 => "Ludicrous ",
        _ => "",
    }
}

/// `cooldown_time` at `level` (`level_spell` takes `cooldown_reduction_per_rank` per level).
pub fn cooldown_at(def: &SpellDef, level: u8) -> f64 {
    let ranks = f64::from(level.saturating_sub(1));
    if def.cooldown_reduction_per_rank == 0.0 {
        return def.cooldown;
    }
    (def.cooldown - def.cooldown_reduction_per_rank * ranks).max(MIN_COOLDOWN)
}

/// One spell a mob knows (the action datum).
#[derive(Clone, Debug, PartialEq)]
pub struct KnownSpell {
    pub spell: Spell,
    /// `spell_level`.
    pub level: u8,
    /// `next_use_time`, `Time::elapsed_secs_f64`.
    pub ready_at: f64,
    /// Summon item's `marked_item` (checked against its [`SummonMark`]).
    pub marked: Option<Entity>,
    /// A touch spell's `attached_hand`.
    pub hand: Option<Entity>,
    /// `spell_requirements &= ~SPELL_REQUIRES_WIZARD_GARB` (Robeless Casting,
    /// `crate::events::wizard`).
    pub robeless: bool,
    /// Conjured items of a `delete_old` spell (`item_refs`).
    pub conjured: Vec<Entity>,
    /// A shapeshift spell's `shapeshift_type`.
    pub shape: Option<&'static str>,
    /// Untie Shoes' invocation, picked once (`New`: `pick("Acetato!", "Agaletto!")`).
    pub variant: u8,
}

impl KnownSpell {
    pub fn cooldown(&self) -> f64 {
        cooldown_at(self.spell.def(), self.level)
    }

    /// `name` after `level_spell`.
    pub fn name(&self) -> String {
        let title = if self.spell == Spell::UntieShoes {
            pointed::untie_title(self.level)
        } else {
            spell_title(self.level)
        };
        format!("{title}{}", self.spell.def().name)
    }
}

/// The spells of a mob (`owner.actions` of spell type).
#[derive(Component, Clone, Debug, Default)]
pub struct Spells {
    pub known: Vec<KnownSpell>,
    /// The pointed spell waiting for its click (tg `click_intercept`).
    pub aiming: Option<Spell>,
    /// Swap's `second_target`.
    pub second_target: Option<Entity>,
    /// Telepathy's `message`: read by its `cast` right after the prompts.
    pub message: Option<String>,
    /// `current_amount` of the aimed projectile spell with charges (`projectile_amount > 1`).
    pub shots: u32,
}

impl Spells {
    pub fn get(&self, spell: Spell) -> Option<&KnownSpell> {
        self.known.iter().find(|k| k.spell == spell)
    }

    pub fn get_mut(&mut self, spell: Spell) -> Option<&mut KnownSpell> {
        self.known.iter_mut().find(|k| k.spell == spell)
    }
}

/// What [`learn`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Learned {
    New,
    /// `level_spell`: the new level.
    Leveled(u8),
    /// Already at `spell_max_level`.
    MaxLevel,
}

/// A teleport prompt waiting for its answer (`tgui_input_list` in `before_cast`).
#[derive(Component, Clone, Debug)]
pub struct TeleportPrompt {
    /// The area teleport spell, or a scroll of teleportation (no invocation, its uses).
    pub scroll: Option<Entity>,
    /// The area teleport spell cast ([`Spell::Teleport`] or [`Spell::SantaTeleport`]).
    pub spell: Spell,
    pub areas: Vec<Entity>,
}

pub struct SpellsPlugin;

impl Plugin for SpellsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<JauntStep>()
            .add_systems(
                Update,
                (
                    trigger_buttons,
                    pointed_clicks,
                    teleport_answers.after(PromptSystems::Answer),
                    shapeshift::answers.after(PromptSystems::Answer),
                    telepathy::answers.after(PromptSystems::Answer),
                )
                    .in_set(UiSystems::Handle),
            )
            .add_systems(
                Update,
                effects::touch_clicks
                    .after(crate::security::security_clicks)
                    .before(crate::combat::MeleeSystems),
            )
            .add_systems(
                Update,
                (effects::jaunt_steps, effects::tick_spells)
                    .chain()
                    .after(ss13_world::WorldSystems::Movement)
                    .before(crate::health::HealthSystems),
            )
            .add_systems(
                Update,
                (
                    effects::jaunt_look,
                    refresh_on_change,
                    pointed::tick.run_if(any_with_component::<pointed::MagicTies>),
                ),
            )
            .add_systems(
                Update,
                (
                    conjure::tick,
                    cone::tick.before(crate::health::HealthSystems),
                ),
            )
            .add_systems(
                Update,
                shapeshift::form_clicks
                    .after(crate::click::ResolveClicks)
                    .before(crate::health::HealthSystems),
            )
            .add_plugins(magic_guns::MagicGunsPlugin);
    }
}

// ---------------------------------------------------------------------------------------------
// Learning

/// `new spell_type(...).Grant(mob)`, or `level_spell` of a known one.
pub fn learn(world: &mut World, mob: Entity, spell: Spell) -> Learned {
    if world.get::<Spells>(mob).is_none() {
        world.entity_mut(mob).insert(Spells::default());
    }
    let mut spells = world.get_mut::<Spells>(mob).expect("inserted above");
    let result = match spells.get_mut(spell) {
        Some(known) if known.level >= spell.def().max_level => Learned::MaxLevel,
        Some(known) => {
            known.level += 1;
            Learned::Leveled(known.level)
        }
        None => {
            spells.known.push(KnownSpell {
                spell,
                level: 1,
                ready_at: 0.0,
                marked: None,
                hand: None,
                robeless: false,
                conjured: Vec::new(),
                shape: None,
                variant: 0,
            });
            Learned::New
        }
    };
    if matches!(result, Learned::Leveled(l) if spell == Spell::Simian && l == spell.def().max_level)
    {
        conjure::simian_mastery(world, mob);
    }
    if spell == Spell::UntieShoes {
        match result {
            Learned::New => {
                let variant = world
                    .get_resource_mut::<crate::combat::CombatRng>()
                    .map_or(0, |mut rng| rng.range(0, 1) as u8);
                if let Some(mut spells) = world.get_mut::<Spells>(mob)
                    && let Some(known) = spells.get_mut(spell)
                {
                    known.variant = variant;
                }
            }
            Learned::Leveled(level) => pointed::untie_level_up(world, mob, level),
            Learned::MaxLevel => {}
        }
    }
    refresh(world, mob);
    result
}

/// `qdel(spell)`: forgets `spell`; its level (0 when unknown).
pub fn forget(world: &mut World, mob: Entity, spell: Spell) -> u8 {
    let Some(known) = world.get::<Spells>(mob).and_then(|s| s.get(spell)).cloned() else {
        return 0;
    };
    if let Some(hand) = known.hand {
        effects::remove_hand(world, mob, hand);
    }
    if let Some(item) = known.marked
        && world
            .get::<SummonMark>(item)
            .is_some_and(|m| m.owner == mob)
    {
        world.entity_mut(item).remove::<SummonMark>();
    }
    if let Some(mut spells) = world.get_mut::<Spells>(mob) {
        spells.known.retain(|k| k.spell != spell);
        if spells.aiming == Some(spell) {
            spells.aiming = None;
        }
    }
    if world.get::<Spells>(mob).is_some_and(|s| s.aiming.is_none()) {
        world.entity_mut(mob).remove::<ClickIntercept>();
    }
    refresh(world, mob);
    known.level
}

pub fn knows(world: &World, mob: Entity, spell: Spell) -> bool {
    world
        .get::<Spells>(mob)
        .is_some_and(|s| s.get(spell).is_some())
}

/// The mob's spell buttons, after the buttons other things gave it.
pub fn refresh(world: &mut World, mob: Entity) {
    let Some(spells) = world.get::<Spells>(mob).cloned() else {
        return;
    };
    let icon = |world: &World, dmi: &str, state: &str| {
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(dmi, state))
    };
    let mut buttons: Vec<(ActionButton, f64)> = world
        .get::<ActionButtons>(mob)
        .map(|b| {
            b.0.iter()
                .filter(|(button, _)| !button.id.starts_with(BUTTON_PREFIX))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for known in &spells.known {
        let def = known.spell.def();
        let active = spells.aiming == Some(known.spell) || known.hand.is_some();
        let background = icon(world, BACKGROUNDS_DMI, def.background);
        let border = icon(
            world,
            BACKGROUNDS_DMI,
            if active {
                def.active_border
            } else {
                def.overlay
            },
        );
        let dmi = if def.dmi.is_empty() {
            SPELLS_DMI
        } else {
            def.dmi
        };
        let available = can_cast(world, mob, known.spell).is_ok();
        buttons.push((
            ActionButton {
                id: known.spell.button_id(),
                name: known.name(),
                icon: icon(world, dmi, def.icon),
                background,
                border,
                available,
                cooldown: 0.0,
                active,
                maptext: None,
            },
            known.ready_at,
        ));
    }
    set_buttons(world, mob, buttons);
}

/// The buttons follow what the caster wears and its state (`update_status_on_signal`).
// Cost: per tick, the casters whose inventory or stat changed.
fn refresh_on_change(
    mobs: Query<Entity, (With<Spells>, Or<(Changed<Inventory>, Changed<Stat>)>)>,
    mut commands: Commands,
) {
    for mob in &mobs {
        commands.queue(move |world: &mut World| refresh(world, mob));
    }
}

// ---------------------------------------------------------------------------------------------
// Checks

use crate::tools::now;

pub(crate) use crate::tools::tell_mob as chat_to;

/// An item `mob` holds or wears (not what is inside its bags).
fn carried(world: &World, mob: Entity) -> Vec<Entity> {
    world
        .get::<Inventory>(mob)
        .map(|i| {
            i.hands
                .iter()
                .flatten()
                .copied()
                .chain(i.equipped())
                .collect()
        })
        .unwrap_or_default()
}

fn path_of(world: &World, e: Entity) -> Option<String> {
    crate::construction::path_of(world, e)
}

/// The antimagic flags of an item (`/datum/component/anti_magic` of its type).
pub fn item_antimagic(path: &str) -> u32 {
    if is_under(path, "/obj/item/nullrod") || is_under(path, "/obj/item/book/bible/syndicate") {
        // `/datum/element/nullrod_core`.
        MAGIC_RESISTANCE | MAGIC_RESISTANCE_HOLY
    } else if is_under(path, "/obj/item/book/bible") {
        MAGIC_RESISTANCE_HOLY
    } else {
        0
    }
}

/// The antimagic `mob` carries: its items' and tg `TRAIT_HOLY` (holy water in the blood).
fn antimagic_of(world: &World, mob: Entity) -> u32 {
    let mut flags = carried(world, mob)
        .into_iter()
        .filter_map(|item| path_of(world, item))
        .fold(0, |acc, path| acc | item_antimagic(&path));
    if crate::chem::blood_amount(world, mob, "/datum/reagent/water/holywater") > 0.0 {
        flags |= MAGIC_RESISTANCE_HOLY;
    }
    // The antimagic and godwoken traumas (`TRAIT_ANTIMAGIC`, `TRAIT_HOLY`).
    flags |= crate::medical::special_traumas::antimagic_flags(world, mob);
    // The psyker, the nullwave song and dream protection (`crate::service`).
    flags |= crate::service::religion_antimagic(world, mob);
    flags
}

/// `/mob/proc/can_block_magic(casted_magic_flags)`: true when `mob` resists magic of `flags`.
pub fn can_block_magic(world: &World, mob: Entity, flags: u32) -> bool {
    flags != 0 && antimagic_of(world, mob) & flags != 0
}

/// `/mob/proc/can_cast_magic(magic_flags)`: antimagic on the caster stops its casting
/// (`COMSIG_MOB_RESTRICT_MAGIC`).
pub fn can_cast_magic(world: &World, mob: Entity, flags: u32) -> bool {
    flags == 0 || antimagic_of(world, mob) & flags == 0
}

/// tg `on_block_magic_effects` for a blocked spell: the message (no shield overlay).
pub fn block_effects(world: &mut World, mob: Entity) {
    let name = crate::medical::name_of(world, mob);
    crate::medical::visible(
        world,
        mob,
        "",
        &format!("{name} пульсирует красным, поглощая магическую энергию!"),
        Span::Warning,
    );
    crate::medical::visible(
        world,
        mob,
        "Сильная магическая аура пульсирует вокруг вас, когда она рассеивается в воздухе!",
        "",
        Span::UserDanger,
    );
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/effects/magic/magic_block.ogg", 50.0, true),
        );
    }
}

/// `TRAIT_CASTING_CLOTHING` of a worn item.
pub fn is_casting_clothing(path: &str) -> bool {
    CASTING_SUITS
        .iter()
        .chain(&CASTING_HATS)
        .chain(&CASTING_EYES)
        .any(|root| is_under(path, root))
}

/// The robe and the hat checks of `SPELL_REQUIRES_WIZARD_GARB` for a human.
pub fn wizard_garb(world: &World, mob: Entity) -> (bool, bool) {
    let Some(inv) = world.get::<Inventory>(mob) else {
        return (false, false);
    };
    let worn = |slot: Option<Entity>, roots: &[&str]| {
        slot.and_then(|e| path_of(world, e))
            .is_some_and(|p| roots.iter().any(|r| is_under(&p, r)))
    };
    let robe = worn(inv.suit, &CASTING_SUITS);
    let hat = worn(inv.head, &CASTING_HATS) || worn(inv.eyes, &CASTING_EYES);
    (robe, hat)
}

/// The wizard's den (`/area/centcom/wizard_station`).
pub fn in_wizard_den(world: &World, pos: TilePos) -> bool {
    area_path(world, pos).is_some_and(|p| is_under(&p, "/area/centcom/wizard_station"))
}

/// `NOTELEPORT` areas: CentCom's (the den is one).
pub fn no_teleport(world: &World, pos: TilePos) -> bool {
    area_path(world, pos).is_some_and(|p| is_under(&p, "/area/centcom"))
}

fn area_path(world: &World, pos: TilePos) -> Option<String> {
    let area = world.get_resource::<ss13_mapload::Areas>()?.area_at(pos)?;
    world
        .get::<ss13_mapload::DmPower>(area)
        .map(|p| p.path.clone())
}

/// tg `mob.mind`: the mind's data, or a player in the body (a jobless antagonist has no
/// [`crate::mind::MindData`] yet still a mind).
pub fn has_mind(world: &World, mob: Entity) -> bool {
    world.get::<crate::mind::MindData>(mob).is_some() || world.get::<PlayerMob>(mob).is_some()
}

/// `IsAvailable` + `can_cast_spell`: `Err(Some(text))` with tg's feedback, `Err(None)` silent.
pub fn can_cast(world: &World, mob: Entity, spell: Spell) -> Result<(), Option<String>> {
    let def = spell.def();
    let garb = def.requirements & SPELL_REQUIRES_WIZARD_GARB != 0
        && !world
            .get::<Spells>(mob)
            .and_then(|s| s.get(spell))
            .is_some_and(|k| k.robeless);
    // `AB_CHECK_CONSCIOUS`, `AB_CHECK_PHASED`.
    if world.get::<Stat>(mob) != Some(&Stat::Conscious) || world.get::<Jaunting>(mob).is_some() {
        return Err(None);
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return Err(None);
    };
    // Touch spells: `AB_CHECK_HANDS_BLOCKED`, `MOBILITY_USE`.
    if matches!(def.targeting, Targeting::Touch { .. })
        && crate::status_effects::incapacitation(world, mob).hands_blocked
    {
        return Err(None);
    }
    if def.requirements & SPELL_REQUIRES_STATION != 0
        && !crate::events::controller::station_levels(world).contains(&pos.z)
    {
        return Err(Some(format!("You can't cast {} here!", def.name)));
    }
    // Mindless mobs are not players: no feedback.
    if def.requirements & SPELL_REQUIRES_MIND != 0 && !has_mind(world, mob) {
        return Err(None);
    }
    if def.requirements & SPELL_REQUIRES_MIME_VOW != 0
        && world.get::<crate::service::MimeVow>(mob).is_none()
    {
        return Err(Some("You must dedicate yourself to silence first!".into()));
    }
    if def.requirements & SPELL_REQUIRES_NO_ANTIMAGIC != 0
        && !can_cast_magic(world, mob, def.antimagic)
    {
        return Err(Some(format!(
            "Some form of antimagic is preventing you from casting {}!",
            def.name
        )));
    }
    if invocation_of(world, mob, spell).0 != Invocation::None
        && let Some(text) = cannot_invoke(world, mob, def)
    {
        return Err(Some(text));
    }
    // `finger_guns`: `AB_CHECK_HANDS_BLOCKED | AB_CHECK_INCAPACITATED`, then its `try_invoke`.
    if spell == Spell::FingerGuns {
        let incap = crate::status_effects::incapacitation(world, mob);
        if incap.hands_blocked || incap.incapacitated || world.get::<HumanLook>(mob).is_none() {
            return Err(None);
        }
        if world
            .get::<Inventory>(mob)
            .and_then(Inventory::active_item)
            .is_some()
        {
            return Err(Some(
                "You can't properly fire your finger guns with something in your hand.".into(),
            ));
        }
    }
    // `mind_transfer/can_cast_spell`.
    if spell == Spell::MindSwap && world.get::<crate::round::Suicided>(mob).is_some() {
        return Err(Some(
            "You're killing yourself! You can't concentrate enough to do this!".into(),
        ));
    }
    if world.get::<HumanLook>(mob).is_some() {
        if garb {
            let (robe, hat) = wizard_garb(world, mob);
            if !robe {
                return Err(Some(
                    "You don't feel strong enough without your robe!".into(),
                ));
            }
            if !hat {
                return Err(Some(
                    "You don't feel strong enough without your hat!".into(),
                ));
            }
        }
    } else {
        if def.requirements & SPELL_REQUIRES_HUMAN != 0 {
            return Err(Some(format!("{} can only be cast by humans!", def.name)));
        }
        if garb
            && !carried(world, mob)
                .into_iter()
                .filter_map(|e| path_of(world, e))
                .any(|p| is_casting_clothing(&p))
        {
            return Err(Some(
                "You don't feel strong enough without your hat!".into(),
            ));
        }
    }
    // `/datum/action/cooldown/spell/jaunt/can_cast_spell`.
    // `check_teleport_valid(owner, ...)` also refuses `TRAIT_NO_TELEPORT`.
    if spell == Spell::EtherealJaunt
        && (no_teleport(world, pos) || world.get::<crate::teleport::NoTeleport>(mob).is_some())
    {
        return Err(Some(
            "Some dull, universal force is stopping you from jaunting here.".into(),
        ));
    }
    Ok(())
}

/// `try_invoke`: a said spell needs `can_speak()` (`TRAIT_MUTE`, `silenced`).
fn cannot_invoke(world: &World, mob: Entity, def: &SpellDef) -> Option<String> {
    let mute = world
        .get::<ss13_chat::speech::Impediments>(mob)
        .is_some_and(|i| i.mute)
        || world
            .get::<ss13_chat::speech::SpeechEffects>(mob)
            .is_some_and(|e| e.silenced);
    (mute && matches!(def.invocation_type, Invocation::Shout | Invocation::Whisper))
        .then(|| format!("You can't get the words out to invoke {}!", def.name))
}

/// `invocation_type` and `invocation` of `spell` as `mob` knows it: Untie Shoes picked its words
/// when learned and is silent from level 4 (`level_spell`).
fn invocation_of(world: &World, mob: Entity, spell: Spell) -> (Invocation, &'static str) {
    let def = spell.def();
    if spell != Spell::UntieShoes {
        return (def.invocation_type, def.invocation);
    }
    let known = world.get::<Spells>(mob).and_then(|s| s.get(spell));
    let words = if known.is_some_and(|k| k.variant == 1) {
        "Agaletto!"
    } else {
        "Acetato!"
    };
    if known.is_some_and(|k| k.level >= 4) {
        (Invocation::None, words)
    } else {
        (def.invocation_type, words)
    }
}

/// [`can_cast`] with its feedback to the caster.
fn checked(world: &mut World, mob: Entity, spell: Spell) -> bool {
    match can_cast(world, mob, spell) {
        Ok(()) => true,
        Err(Some(text)) => {
            chat_to(world, mob, Span::Warning, text);
            false
        }
        Err(None) => false,
    }
}

fn ready(world: &World, mob: Entity, spell: Spell) -> bool {
    world
        .get::<Spells>(mob)
        .and_then(|s| s.get(spell))
        .is_some_and(|k| now(world) >= k.ready_at)
}

/// `StartCooldown(secs)`; `None`: the spell's own cooldown.
pub fn start_cooldown(world: &mut World, mob: Entity, spell: Spell, secs: Option<f64>) {
    let t = now(world);
    if let Some(mut spells) = world.get_mut::<Spells>(mob)
        && let Some(known) = spells.get_mut(spell)
    {
        known.ready_at = t + secs.unwrap_or_else(|| known.cooldown());
    }
    refresh(world, mob);
}

// ---------------------------------------------------------------------------------------------
// Invocation

/// `invocation()`: the words, said or whispered; half the time garbled.
pub fn invoke(world: &mut World, mob: Entity, kind: Invocation, words: &str) {
    let garbled = world
        .resource_mut::<crate::combat::CombatRng>()
        .chance(GARBLED_INVOCATION_PROB);
    if garbled {
        say_invocation(world, mob, kind, &words.replace(' ', "`"));
    } else {
        say_invocation(world, mob, kind, words);
    }
}

/// `invocation()` with `garbled_invocation_prob = 0`; also the Grand Ritual's magic words.
pub fn say_invocation(world: &mut World, mob: Entity, kind: Invocation, text: &str) {
    if text.is_empty() || kind == Invocation::None {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let name = crate::medical::name_of(world, mob);
    let (clients, message) = match kind {
        Invocation::Shout => (
            crate::chem::clients_near(world, pos, None),
            say_message(&name, text),
        ),
        Invocation::Whisper => (
            crate::obj_damage::clients_in_range(world, pos, 1, &[]),
            whisper_message(&name, text),
        ),
        // `INVOCATION_EMOTE`: seen only (`custom_emote`); handled by `spell_emote`.
        Invocation::Emote | Invocation::None => return,
    };
    world.write_message(SendChat { clients, message });
}

/// `spell_feedback`: the invocation and the sound.
fn feedback(world: &mut World, mob: Entity, spell: Spell, words: Option<&str>) {
    let def = spell.def();
    let (kind, own_words) = invocation_of(world, mob, spell);
    let words = words.unwrap_or(own_words);
    if kind == Invocation::Emote {
        spell_emote(world, mob, def);
    } else if def.garble {
        invoke(world, mob, kind, words);
    } else {
        say_invocation(world, mob, kind, words);
    }
    if !def.sound.is_empty()
        && let Some(&pos) = world.get::<TilePos>(mob)
    {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, def.sound, 50.0, true),
        );
    }
}

/// `invocation()` of `INVOCATION_EMOTE`: `%CASTER` named, the caster's own text.
fn spell_emote(world: &mut World, mob: Entity, def: &SpellDef) {
    let name = crate::medical::name_of(world, mob);
    let others = def
        .invocation
        .replace("%CASTER", &name)
        .replace("%PRONOUN_their", "their")
        .replace("%PRONOUN_them", "them");
    let own = if def.emote_self.is_empty() {
        others.clone()
    } else {
        def.emote_self.to_owned()
    };
    crate::medical::visible(world, mob, &own, &others, Span::Notice);
}

/// `before_cast` of a shouted or whispered spell: a human without a tongue fails it; of a
/// gesture spell: a human without usable hands.
fn tongue_check(world: &mut World, mob: Entity, spell: Spell) -> bool {
    let def = spell.def();
    if def.invocation_type == Invocation::Emote && world.get::<HumanLook>(mob).is_some() {
        let hands = (0..2)
            .filter(|&h| crate::medical::bodyparts::has_hand(world, mob, h))
            .count();
        if hands > 0 {
            return true;
        }
        let arms = world
            .get::<crate::medical::wounds::Limbs>(mob)
            .map_or(2, |l| {
                [crate::zone::BodyZone::LArm, crate::zone::BodyZone::RArm]
                    .into_iter()
                    .filter(|&z| !l.limb(z).missing)
                    .count()
            });
        let (arm_describer, none) = match arms {
            2 => ("arms limply", ""),
            1 => ("arm wildly", ""),
            _ => ("arm stumps", ", as you have none"),
        };
        let name = crate::medical::name_of(world, mob);
        crate::medical::visible(
            world,
            mob,
            &format!(
                "You can't position your hands correctly to invoke {}{none}...",
                def.name
            ),
            &format!("{name} wiggles around their {arm_describer}."),
            Span::Warning,
        );
        if world.get::<Spells>(mob).and_then(|s| s.aiming) == Some(spell) {
            set_aim(world, mob, None);
        }
        start_cooldown(world, mob, spell, Some(TONGUELESS_COOLDOWN));
        return false;
    }
    let (kind, words) = invocation_of(world, mob, spell);
    if !matches!(kind, Invocation::Shout | Invocation::Whisper)
        || world.get::<HumanLook>(mob).is_none()
        || world.get::<ss13_chat::speech::Tongueless>(mob).is_none()
    {
        return true;
    }
    invoke(world, mob, kind, words);
    chat_to(
        world,
        mob,
        Span::Warning,
        format!(
            "Your lack of tongue is making it difficult to say the correct words to cast {}...",
            def.name
        ),
    );
    if world.get::<Spells>(mob).and_then(|s| s.aiming) == Some(spell) {
        set_aim(world, mob, None);
    }
    start_cooldown(world, mob, spell, Some(TONGUELESS_COOLDOWN));
    false
}

// ---------------------------------------------------------------------------------------------
// Casting

/// What a spell is cast on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CastOn {
    /// The caster (self spells, aoe around it).
    Caster,
    /// A clicked atom (pointed spells), `right`: a right click.
    Atom {
        target: Entity,
        pos: TilePos,
        right: bool,
    },
    /// The area teleport's chosen area.
    Area(Entity),
}

/// `Activate`: the checks, `before_cast`, the feedback, the effect, the cooldown and
/// `after_cast`. True when it was cast.
pub fn cast(world: &mut World, client: Entity, mob: Entity, spell: Spell, on: CastOn) -> bool {
    if !ready(world, mob, spell) {
        return false;
    }
    // `jaunt/PreActivate`: `COMSIG_MOB_PRE_JAUNT` (the bluespace grounding implant).
    if spell == Spell::EtherealJaunt && crate::implants::jaunt_blocked(world, mob) {
        return false;
    }
    if !checked(world, mob, spell) || !tongue_check(world, mob, spell) {
        return false;
    }
    let level = world
        .get::<Spells>(mob)
        .and_then(|s| s.get(spell))
        .map_or(1, |k| k.level);
    let words = match on {
        // `area_teleport/invocation`: "[invocation], [AREA]!".
        CastOn::Area(area) if spell == Spell::Teleport => Some(format!(
            "{}, {}!",
            spell.def().invocation,
            crate::shuttle::area_name(world, area).to_uppercase()
        )),
        _ => None,
    };
    feedback(world, mob, spell, words.as_deref());
    info!("{mob} casts {spell:?} (level {level}) on {on:?}");
    if !effects::cast(world, client, mob, spell, level, on) {
        return false;
    }
    // `untie_shoes/after_cast`: its own cooldown, ten times longer out of sight.
    let secs = match on {
        CastOn::Atom { pos, .. } if spell == Spell::UntieShoes => {
            Some(pointed::untie_cooldown(world, mob, level, pos))
        }
        _ => None,
    };
    start_cooldown(world, mob, spell, secs);
    true
}

fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity, String)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .map(|a| (a.client, a.actor, a.source, a.act.clone()))
        .collect();
    for (client, actor, source, id) in pending {
        let Some(spell) = Spell::from_button(&id) else {
            continue;
        };
        // The client must still control the caster, and the caster know the spell (`Trigger`).
        if actor != source
            || world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client)
            || !knows(world, actor, spell)
        {
            continue;
        }
        trigger(world, client, actor, spell);
    }
}

/// tg `Trigger` of a spell button.
fn trigger(world: &mut World, client: Entity, mob: Entity, spell: Spell) {
    match spell.def().targeting {
        Targeting::Pointed { .. } => {
            let aiming = world.get::<Spells>(mob).and_then(|s| s.aiming);
            if aiming == Some(spell) {
                // `unset_click_ability(refund_cooldown = TRUE)` -> `on_deactivation`.
                set_aim(world, mob, None);
                // `pointed/projectile/on_deactivation`: the shots fired count.
                let amount = pointed::projectile_amount(spell);
                let shots = world.get::<Spells>(mob).map_or(0, |s| s.shots);
                if amount > 1 && shots > 0 {
                    let used = f64::from(amount - shots.min(amount)) / f64::from(amount);
                    let full = world
                        .get::<Spells>(mob)
                        .and_then(|s| s.get(spell))
                        .map_or(0.0, KnownSpell::cooldown);
                    start_cooldown(world, mob, spell, Some(full * used));
                    if let Some(mut spells) = world.get_mut::<Spells>(mob) {
                        spells.shots = 0;
                    }
                }
                let def = spell.def();
                let text = if def.deactive_msg.is_empty() {
                    format!("You dispel {}.", def.name)
                } else {
                    def.deactive_msg.to_owned()
                };
                chat_to(world, mob, Span::Notice, text);
                return;
            }
            if !ready(world, mob, spell) || !checked(world, mob, spell) {
                return;
            }
            set_aim(world, mob, Some(spell));
            // `pointed/projectile/on_activation`: `current_amount = projectile_amount`.
            if let Some(mut spells) = world.get_mut::<Spells>(mob) {
                spells.shots = pointed::projectile_amount(spell);
            }
            let def = spell.def();
            let active = if def.active_msg.is_empty() {
                format!("You prepare to use {} on a target...", def.name)
            } else {
                def.active_msg.to_owned()
            };
            chat_to(
                world,
                mob,
                Span::Notice,
                format!("{active} Left-click to cast the spell on a target!"),
            );
        }
        Targeting::Touch { .. } => effects::toggle_hand(world, mob, spell),
        Targeting::Caster if matches!(spell, Spell::Teleport | Spell::SantaTeleport) => {
            if ready(world, mob, spell) && checked(world, mob, spell) {
                teleport_prompt(world, client, mob, None, spell);
            }
        }
        Targeting::Caster if spell == Spell::WildShapeshift => {
            if ready(world, mob, spell) && checked(world, mob, spell) {
                shapeshift::trigger_wild(world, client, mob);
            }
        }
        Targeting::Caster if spell == Spell::Telepathy => {
            if ready(world, mob, spell) && checked(world, mob, spell) {
                telepathy::open_list(world, client, mob);
            }
        }
        // `vow_of_silence/before_cast`: the confirmation first.
        Targeting::Caster if spell == Spell::VowOfSilence => {
            if ready(world, mob, spell) && checked(world, mob, spell) {
                crate::jobs::service::ask_break_vow(world, client, mob);
            }
        }
        Targeting::Caster if spell == Spell::TeslaBlast => {
            if ready(world, mob, spell) && checked(world, mob, spell) {
                cone::begin_channel(world, client, mob, spell);
            }
        }
        Targeting::Caster => {
            cast(world, client, mob, spell, CastOn::Caster);
        }
    }
}

/// `set_click_ability` / `unset_click_ability`.
pub fn set_aim(world: &mut World, mob: Entity, spell: Option<Spell>) {
    if let Some(mut spells) = world.get_mut::<Spells>(mob) {
        spells.aiming = spell;
    }
    if spell.is_some() {
        world.entity_mut(mob).insert(ClickIntercept);
    } else {
        world.entity_mut(mob).remove::<ClickIntercept>();
    }
    refresh(world, mob);
}

/// tg pointed `aim_assist`: a click on a turf means a human (else any mob) standing there.
fn aim_assist(world: &World, target: Entity, pos: TilePos) -> Entity {
    if world.get::<ss13_mapload::Turf>(target).is_none() {
        return target;
    }
    let on_tile = world.resource::<SpatialIndex>().on_tile(pos);
    on_tile
        .iter()
        .copied()
        .find(|&e| world.get::<HumanLook>(e).is_some() && world.get::<Health>(e).is_some())
        .or_else(|| {
            on_tile
                .iter()
                .copied()
                .find(|&e| world.get::<Health>(e).is_some())
        })
        .unwrap_or(target)
}

/// Clicks of a mob aiming a pointed spell: tg `InterceptClickOn`, `is_valid_target`, the
/// `cast_range` check of `before_cast`.
fn pointed_clicks(world: &mut World, mut clicks: Local<MessageCursor<InterceptedClick>>) {
    let clicks: Vec<InterceptedClick> = clicks
        .read(world.resource::<Messages<InterceptedClick>>())
        .copied()
        .collect();
    for click in clicks {
        let Some(spell) = world.get::<Spells>(click.mob).and_then(|s| s.aiming) else {
            // Not a spell's intercept.
            continue;
        };
        let Targeting::Pointed { range } = spell.def().targeting else {
            continue;
        };
        if world.get::<PlayerMob>(click.mob).map(|p| p.client) != Some(click.client) {
            continue;
        }
        let target = aim_assist(world, click.target, click.target_pos);
        // `swap/InterceptClickOn`: a right click marks (or on the caster clears) the second
        // target.
        if spell == Spell::Swap && click.right {
            effects::mark_swap_target(world, click.mob, target, click.target_pos);
            continue;
        }
        if !valid_target(world, click.mob, spell, target) {
            continue;
        }
        if click
            .mob_pos
            .chebyshev(click.target_pos)
            .is_none_or(|d| d > range)
        {
            chat_to(world, click.mob, Span::Warning, "too far away!");
            continue;
        }
        let on = CastOn::Atom {
            target,
            pos: click.target_pos,
            right: click.right,
        };
        if !cast(world, click.client, click.mob, spell, on) {
            continue;
        }
        // A projectile spell with charges (`projectile_amount > 1`, no `unset_after_click`):
        // `fire_projectile` uses one up, `after_cast` makes the spell ready again while any are
        // left, the last one unsets the click (the cooldown already started).
        if pointed::projectile_amount(spell) > 1 {
            let t = now(world);
            let left = world.get_mut::<Spells>(click.mob).map_or(0, |mut s| {
                s.shots = s.shots.saturating_sub(1);
                s.shots
            });
            if left > 0 {
                if let Some(mut spells) = world.get_mut::<Spells>(click.mob)
                    && let Some(known) = spells.get_mut(spell)
                {
                    known.ready_at = t;
                }
                refresh(world, click.mob);
                continue;
            }
        }
        if world.get::<Spells>(click.mob).and_then(|s| s.aiming) == Some(spell) {
            // `unset_after_click`.
            set_aim(world, click.mob, None);
        }
    }
}

/// `is_valid_target` of the pointed spells.
fn valid_target(world: &mut World, mob: Entity, spell: Spell, target: Entity) -> bool {
    if let Some(valid) = pointed::valid_target(world, mob, spell, target) {
        return valid;
    }
    match spell {
        // `pointed/projectile/is_valid_target`: anything.
        Spell::Fireball | Spell::LightningBolt => true,
        _ if target == mob => {
            chat_to(
                world,
                mob,
                Span::Warning,
                format!("You cannot cast {} on yourself!", spell.def().name),
            );
            false
        }
        Spell::Blind => {
            world.get::<HumanLook>(target).is_some()
                && world.get::<Health>(target).is_some()
                && !crate::vision::is_blind(world, target)
        }
        Spell::Swap => {
            let living = world.get::<Health>(target).is_some();
            if !living {
                chat_to(
                    world,
                    mob,
                    Span::Warning,
                    "You can only swap locations with living beings!",
                );
            }
            living
        }
        _ => true,
    }
}

// ---------------------------------------------------------------------------------------------
// Area teleport

/// `GLOB.teleportlocs`: the station's areas, by name.
pub fn teleport_areas(world: &World) -> Vec<(String, Entity)> {
    let mut out: Vec<(String, Entity)> = world
        .resource::<ss13_mapload::Areas>()
        .entities()
        .iter()
        .copied()
        .filter(|&a| {
            world
                .get::<ss13_mapload::DmPower>(a)
                .is_some_and(|p| is_under(&p.path, "/area/station"))
        })
        .map(|a| (crate::shuttle::area_name(world, a), a))
        .filter(|(name, _)| !name.is_empty())
        .collect();
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// `area_teleport/before_cast`: "Chose an area to teleport to." (`scroll`: a scroll's).
pub fn open_teleport_prompt(
    world: &mut World,
    client: Entity,
    mob: Entity,
    scroll: Option<Entity>,
) {
    teleport_prompt(world, client, mob, scroll, Spell::Teleport);
}

fn teleport_prompt(
    world: &mut World,
    client: Entity,
    mob: Entity,
    scroll: Option<Entity>,
    spell: Spell,
) {
    let areas = teleport_areas(world);
    if areas.is_empty() {
        return;
    }
    let items: Vec<String> = areas.iter().map(|(n, _)| n.clone()).collect();
    let ask = Ask::new(
        client,
        mob,
        "Teleport",
        "Chose an area to teleport to.",
        PromptKind::List {
            items,
            default: None,
        },
    );
    let prompt = ask_world(world, ask);
    world.entity_mut(prompt).insert(TeleportPrompt {
        scroll,
        spell,
        areas: areas.into_iter().map(|(_, a)| a).collect(),
    });
}

fn teleport_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, actor, answer) in pending {
        let Some(asked) = world.get::<TeleportPrompt>(prompt).cloned() else {
            continue;
        };
        let Some(PromptAnswer::Item(i)) = answer else {
            continue;
        };
        let Some(&area) = asked.areas.get(i) else {
            continue;
        };
        // Checked again after the wait (`QDELETED(cast_on) || !can_cast_spell()`).
        if world.get::<PlayerMob>(actor).map(|p| p.client) != Some(client) {
            continue;
        }
        match asked.scroll {
            None => {
                if knows(world, actor, asked.spell) {
                    cast(world, client, actor, asked.spell, CastOn::Area(area));
                }
            }
            Some(scroll) => effects::scroll_teleport(world, actor, scroll, area),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_are_in_enum_order_and_unique() {
        for (i, def) in SPELLS.iter().enumerate() {
            assert_eq!(def.spell as usize, i, "{}", def.path);
            assert_eq!(Spell::from_path(def.path), Some(def.spell));
            assert_eq!(Spell::from_button(&def.spell.button_id()), Some(def.spell));
        }
    }

    #[test]
    fn levels_shorten_the_cooldown_to_a_floor() {
        let fireball = Spell::Fireball.def();
        assert_eq!(cooldown_at(fireball, 1), 6.0);
        assert_eq!(cooldown_at(fireball, 5), 2.0);
        // Blink: 2 s - 4 * 0.4 s = 0.4 s; never below 0.25 s.
        let blink = Spell::Blink.def();
        assert!((cooldown_at(blink, 5) - 0.4).abs() < 1e-9);
        assert_eq!(cooldown_at(Spell::Teleport.def(), 3), 20.0);
        let swap = Spell::Swap.def();
        assert_eq!(cooldown_at(swap, 3), 5.0);
        assert_eq!(
            cooldown_at(
                &SpellDef {
                    cooldown: 1.0,
                    cooldown_reduction_per_rank: 1.0,
                    ..*swap
                },
                3
            ),
            MIN_COOLDOWN
        );
        assert_eq!(spell_title(1), "");
        assert_eq!(spell_title(3), "Quickened ");
    }

    #[test]
    fn antimagic_items_and_casting_clothes() {
        assert_eq!(
            item_antimagic("/obj/item/nullrod/claymore"),
            MAGIC_RESISTANCE | MAGIC_RESISTANCE_HOLY
        );
        assert_eq!(
            item_antimagic("/obj/item/book/bible"),
            MAGIC_RESISTANCE_HOLY
        );
        assert_eq!(item_antimagic("/obj/item/toolbox"), 0);
        assert!(is_casting_clothing("/obj/item/clothing/suit/wizrobe/red"));
        // tg's fake robes inherit the robe's `TRAIT_CASTING_CLOTHING`.
        assert!(is_casting_clothing("/obj/item/clothing/head/wizard/fake"));
        assert!(!is_casting_clothing("/obj/item/clothing/suit/armor"));
    }

    #[test]
    fn learning_levels_up_to_the_cap() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let mob = world.spawn_empty().id();
        assert_eq!(learn(&mut world, mob, Spell::Teleport), Learned::New);
        assert_eq!(learn(&mut world, mob, Spell::Teleport), Learned::Leveled(2));
        assert_eq!(learn(&mut world, mob, Spell::Teleport), Learned::Leveled(3));
        assert_eq!(learn(&mut world, mob, Spell::Teleport), Learned::MaxLevel);
        let known = world
            .get::<Spells>(mob)
            .unwrap()
            .get(Spell::Teleport)
            .unwrap();
        assert_eq!(known.name(), "Quickened Teleport");
        assert_eq!(forget(&mut world, mob, Spell::Teleport), 3);
        assert!(!knows(&world, mob, Spell::Teleport));
    }

    #[test]
    fn a_mute_caster_cannot_say_the_words() {
        let mut world = World::new();
        let mob = world.spawn_empty().id();
        let teleport = Spell::Teleport.def();
        assert_eq!(cannot_invoke(&world, mob, teleport), None);
        world
            .entity_mut(mob)
            .insert(ss13_chat::speech::Impediments {
                mute: true,
                ..default()
            });
        assert_eq!(
            cannot_invoke(&world, mob, teleport).as_deref(),
            Some("You can't get the words out to invoke Teleport!")
        );
        let silent = SpellDef {
            invocation_type: Invocation::None,
            ..*teleport
        };
        assert_eq!(cannot_invoke(&world, mob, &silent), None);
        world
            .entity_mut(mob)
            .insert(ss13_chat::speech::Impediments::default())
            .insert(ss13_chat::speech::SpeechEffects {
                silenced: true,
                ..default()
            });
        assert!(cannot_invoke(&world, mob, teleport).is_some());
    }
}
