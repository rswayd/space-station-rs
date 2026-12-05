//! Damage, stat and the body's posture (server), after tg `/mob/living/carbon` (`carbon.dm`
//! `updatehealth`/`update_stat`, `living.dm` `set_stat`).
//!
//! - [`Health`]: brute/burn per bodypart (tg `/obj/item/bodypart`, capped at `max_damage`),
//!   tox/oxy; health = `maxHealth - oxy - tox - burn - brute`, rounded to `DAMAGE_PRECISION`.
//! - [`ZoneSelected`]: tg `zone_selected`, set by the HUD's zone selector (`crate::medical`).
//! - [`Stat`]: conscious, soft crit (health <= 0), hard crit (<= -30), dead (<= -100; permanent).
//!   It replaces "living = has a `Mover`": moves, clicks and hands check it.
//! - Soft crit floors the mob (it crawls at tg speed, hands blocked); hard crit and death knock it
//!   out (no moving at all). A floored mob lies: its sprite turns 90 or 270 degrees, drops to
//!   `LYING_MOB_LAYER` and 6 px down, and it stops being dense (tg `TRAIT_UNDENSE`).
//! - Breathing, pressure and body temperature damage come from `crate::breath` (tg `Life()`).
//!
//! Damage is applied through [`apply_damage`], which updates the stat at once, so an attack in the
//! same tick sees the new stat. The rest ([`BodyPosition`], speed, HUD, death message) follows
//! from `Changed<Health>`/`Changed<Stat>` in one system (plus the pull slowdown of
//! `crate::pull`).

use bevy::prelude::*;
use ss13_chat::server::Senses;
use ss13_mapload::DmAtom;
use ss13_net::chat::server::SendChat;
use ss13_net::server::NetServerSystems;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_shared::{Appearance, Dir, Facing, Layer, TilePos};
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiParams, UiReject, UiSystems};
use ss13_world::{Density, Mover, SpatialIndex};

use crate::RUN_DELAY_SECS;
use crate::combat::{CombatMode, CombatRng, NextMove};
use crate::hud::{HealthHudData, HealthHudUi, HealthReadout};
use crate::pull::PullSlowdown;
use crate::server::PlayerMob;
use crate::status_effects::{Incapacitation, STAGGERED_SLOWDOWN};
use crate::zone::{BodyZone, TargetZone};

/// `maxHealth` of `/mob/living`.
pub const MAX_HEALTH: f32 = 100.0;
/// `HEALTH_THRESHOLD_CRIT`: soft crit at or below.
pub const HEALTH_THRESHOLD_CRIT: f32 = 0.0;
/// `HEALTH_THRESHOLD_FULLCRIT`: hard crit at or below.
pub const HEALTH_THRESHOLD_FULLCRIT: f32 = -30.0;
/// `HEALTH_THRESHOLD_DEAD`.
pub const HEALTH_THRESHOLD_DEAD: f32 = -100.0;
/// `DAMAGE_PRECISION`: health is rounded to this.
pub const DAMAGE_PRECISION: f32 = 0.1;
/// `OXYLOSS_PASSOUT_THRESHOLD`: knocked out at or above, whatever the stat.
pub const OXYLOSS_PASSOUT_THRESHOLD: f32 = 50.0;
/// `SOFTCRIT_ADD_SLOWDOWN`, `CRAWLING_ADD_SLOWDOWN`, deciseconds per tile.
pub const SOFTCRIT_ADD_SLOWDOWN: f32 = 2.0;
pub const CRAWLING_ADD_SLOWDOWN: f32 = 4.0;
/// `LYING_MOB_LAYER`, `PIXEL_Y_OFFSET_LYING`.
pub const LYING_MOB_LAYER: f32 = 3.8;
pub const PIXEL_Y_OFFSET_LYING: i16 = -6;
/// `DEFAULT_MESSAGE_RANGE` and `COMBAT_MESSAGE_RANGE`, tiles.
pub const DEFAULT_MESSAGE_RANGE: u32 = 7;
pub const COMBAT_MESSAGE_RANGE: u32 = 3;

/// tg `stat` of a living mob (`STABLE`/`CONSCIOUS`, `SOFT_CRIT`, `HARD_CRIT`, `DEAD`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stat {
    #[default]
    Conscious,
    SoftCrit,
    HardCrit,
    Dead,
}

impl Stat {
    /// The stat tg `update_stat` gives a living mob at `health`.
    pub fn for_health(health: f32) -> Self {
        if health <= HEALTH_THRESHOLD_DEAD {
            Self::Dead
        } else if health <= HEALTH_THRESHOLD_FULLCRIT {
            Self::HardCrit
        } else if health <= HEALTH_THRESHOLD_CRIT {
            Self::SoftCrit
        } else {
            Self::Conscious
        }
    }
}

/// tg damage types (`BRUTE`, `BURN`, `TOX`, `OXY`, `STAMINA`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DamageType {
    Brute,
    Burn,
    Tox,
    Oxy,
    Stamina,
}

impl DamageType {
    /// A DM `damtype` value.
    pub fn from_dm(value: &str) -> Option<Self> {
        Some(match value {
            "brute" => Self::Brute,
            "burn" => Self::Burn,
            "toxin" => Self::Tox,
            "oxygen" => Self::Oxy,
            "stamina" => Self::Stamina,
            _ => return None,
        })
    }
}

/// Brute and burn of one bodypart (tg `/obj/item/bodypart` `brute_dam`, `burn_dam`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bodypart {
    pub brute: f32,
    pub burn: f32,
}

impl Bodypart {
    /// tg `get_damage`.
    pub fn damage(self) -> f32 {
        self.brute + self.burn
    }
}

/// Damage of a carbon mob: brute and burn per bodypart (tg `/obj/item/bodypart`), toxin and
/// oxygen on the mob.
// Amputated limbs are `missing` (`crate::medical::bodyparts`).
#[derive(Component, Clone, Debug, PartialEq)]
#[require(ss13_world::SeenAsMob)]
pub struct Health {
    pub max: f32,
    /// tg `get_brute_loss`/`get_fire_loss`: the bodyparts' sums, rounded to `DAMAGE_PRECISION`.
    /// Derived: changed only through [`Health::adjust`], [`Health::damage_zone`] and
    /// [`Health::heal_zone`].
    pub brute: f32,
    pub burn: f32,
    pub tox: f32,
    pub oxy: f32,
    /// Indexed by [`BodyZone::index`].
    pub parts: [Bodypart; 6],
    /// Amputated bodyparts, bits by [`BodyZone::index`]: damage aimed there hits the chest (tg
    /// `get_bodypart(zone) || get_bodypart()`).
    pub missing: u8,
    /// A basic mob (`crate::mobs`, tg `/mob/living/basic`): its `physiology` multipliers (brute,
    /// burn, toxin, oxygen, stamina). Every damage type becomes brute (tg
    /// `simple_transfer_to_brute_loss`), kept on the chest; no crit, dead at 0 health.
    pub basic: Option<[f32; 5]>,
    /// What the body's species does to damage (`crate::species`).
    pub mods: BodyMods,
    /// tg `damageoverlaytemp`: brute and burn dealt to a bodypart since the last `Life()` (which
    /// clears it, `crate::medical`), added to the HUD's brute overlay as a damage flash.
    pub overlay_temp: f32,
}

/// The damage rules a species brings: its bodyparts' `brute_modifier`/`burn_modifier`
/// (`receive_damage`), `TRAIT_TOXINLOVER`/`TRAIT_TOXIMMUNE` (`adjust_tox_loss`) and
/// `TRAIT_NOSOFTCRIT` (`update_stat`).
// shortcut: a toxin lover's blood volume does not follow its toxin damage (tg
// `adjust_blood_volume` in `adjust_tox_loss`); per-limb modifiers are one value for the body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyMods {
    pub brute: f32,
    pub burn: f32,
    pub tox_lover: bool,
    pub tox_immune: bool,
    pub no_softcrit: bool,
    /// `TRAIT_NOHARDCRIT` (the tenacity trauma, `crate::medical::traumas`).
    pub no_hardcrit: bool,
    /// `TRAIT_NODEATH` (zombies, `crate::antag::zombie`): hard crit is as far as damage goes.
    pub no_death: bool,
}

impl Default for BodyMods {
    fn default() -> Self {
        Self {
            brute: 1.0,
            burn: 1.0,
            tox_lover: false,
            tox_immune: false,
            no_softcrit: false,
            no_hardcrit: false,
            no_death: false,
        }
    }
}

impl Default for Health {
    fn default() -> Self {
        Self {
            max: MAX_HEALTH,
            brute: 0.0,
            burn: 0.0,
            tox: 0.0,
            oxy: 0.0,
            parts: [Bodypart::default(); 6],
            missing: 0,
            basic: None,
            mods: BodyMods::default(),
            overlay_temp: 0.0,
        }
    }
}

/// DM `round(x, DAMAGE_PRECISION)`.
fn precise(x: f32) -> f32 {
    (x / DAMAGE_PRECISION).round() * DAMAGE_PRECISION
}

impl Health {
    /// A basic mob's damage model with its `maxHealth` and `physiology`.
    pub fn basic(max: f32, physiology: [f32; 5]) -> Self {
        Self {
            max,
            basic: Some(physiology),
            ..Self::default()
        }
    }

    /// No damage, the same body (an admin heal, a revival).
    pub fn healed(&self) -> Self {
        Self {
            max: self.max,
            basic: self.basic,
            missing: self.missing,
            mods: self.mods,
            ..Self::default()
        }
    }

    /// tg `updatehealth`.
    pub fn health(&self) -> f32 {
        let raw = self.max - self.oxy - self.tox - self.burn - self.brute;
        precise(raw)
    }

    pub fn part(&self, zone: BodyZone) -> Bodypart {
        self.parts[zone.index()]
    }

    /// The bodypart is attached (not amputated).
    pub fn has_part(&self, zone: BodyZone) -> bool {
        self.missing & (1 << zone.index()) == 0
    }

    /// Adds `amount` (negative heals) of `kind`; no damage type goes below zero. Brute and burn
    /// go over the whole body (tg `take_overall_damage`/`heal_overall_damage`).
    /// Stamina lives in `crate::status_effects` (`adjust_stamina`): it is ignored here.
    pub fn adjust(&mut self, kind: DamageType, amount: f32) {
        self.adjust_parts(kind, amount, ALL_PARTS);
    }

    /// [`Health::adjust`] with tg `required_bodytype`: brute and burn go over (or heal) only the
    /// bodyparts in `parts` (bits by [`BodyZone::index`], [`bodytype_parts`]).
    pub fn adjust_parts(&mut self, kind: DamageType, amount: f32, parts: u8) {
        if let Some(physiology) = self.basic {
            let i = match kind {
                DamageType::Brute => 0,
                DamageType::Burn => 1,
                DamageType::Tox => 2,
                DamageType::Oxy => 3,
                DamageType::Stamina => return,
            };
            // tg `simple_transfer_to_brute_loss`: clamp(bruteloss + amount, 0, maxHealth * 2).
            let brute = precise((self.brute + amount * physiology[i]).clamp(0.0, self.max * 2.0));
            self.parts = [Bodypart::default(); 6];
            self.parts[BodyZone::Chest.index()].brute = brute;
            (self.brute, self.burn, self.tox, self.oxy) = (brute, 0.0, 0.0, 0.0);
            return;
        }
        let value = match kind {
            DamageType::Brute | DamageType::Burn => {
                let burn = kind == DamageType::Burn;
                if amount > 0.0 {
                    self.take_overall(amount, burn, parts);
                } else {
                    self.heal_overall(-amount, burn, parts);
                }
                return;
            }
            DamageType::Tox => {
                // `adjust_tox_loss`: damage becomes healing for a toxin lover; immunity stops
                // damage, not healing.
                let mut amount = if self.mods.tox_lover { -amount } else { amount };
                if self.mods.tox_immune {
                    amount = amount.min(0.0);
                }
                self.tox = (self.tox + amount).max(0.0);
                return;
            }
            DamageType::Oxy => &mut self.oxy,
            DamageType::Stamina => return,
        };
        *value = (*value + amount).max(0.0);
    }

    /// tg `apply_damage` on one bodypart: `receive_damage` for a positive `amount` (capped at
    /// the part's `max_damage`), `heal_damage` for a negative one. Other kinds than brute and
    /// burn ignore the zone.
    pub fn damage_zone(&mut self, zone: BodyZone, kind: DamageType, amount: f32) {
        if self.basic.is_some() {
            return self.adjust(kind, amount);
        }
        let burn = match kind {
            DamageType::Brute => false,
            DamageType::Burn => true,
            _ => return self.adjust(kind, amount),
        };
        let zone = if self.has_part(zone) {
            zone
        } else {
            BodyZone::Chest
        };
        if amount < 0.0 {
            let (brute, burn) = if burn { (0.0, -amount) } else { (-amount, 0.0) };
            self.heal_zone(zone, brute, burn);
            return;
        }
        // `receive_damage`: the bodypart's `brute_modifier`/`burn_modifier`.
        let amount = precise(
            amount
                * if burn {
                    self.mods.burn
                } else {
                    self.mods.brute
                },
        );
        let part = &mut self.parts[zone.index()];
        let can_inflict = zone.max_damage() - part.damage();
        if can_inflict <= 0.0 || amount <= 0.0 {
            return;
        }
        let dealt = if amount > can_inflict {
            precise(amount * (can_inflict / amount))
        } else {
            amount
        };
        if burn {
            part.burn += dealt;
        } else {
            part.brute += dealt;
        }
        self.sync();
    }

    /// tg `/obj/item/bodypart/heal_damage`; returns the damage healed.
    pub fn heal_zone(&mut self, zone: BodyZone, brute: f32, burn: f32) -> f32 {
        if self.basic.is_some() {
            let before = self.brute;
            self.adjust(DamageType::Brute, -(brute + burn));
            return before - self.brute;
        }
        let part = &mut self.parts[zone.index()];
        let before = part.damage();
        if brute > 0.0 {
            part.brute = precise((part.brute - brute).max(0.0));
        }
        if burn > 0.0 {
            part.burn = precise((part.burn - burn).max(0.0));
        }
        let healed = before - part.damage();
        self.sync();
        healed
    }

    /// tg `take_overall_damage`: an even share for every part that can still take damage.
    // shortcut: tg picks the parts in random order, which decides only where a capped part's
    // excess and the rounding remainder go; here they go in `BodyZone::ALL` order.
    fn take_overall(&mut self, amount: f32, burn: bool, mask: u8) {
        let mut left = amount;
        let mut parts: Vec<BodyZone> = BodyZone::ALL
            .into_iter()
            .filter(|z| {
                mask & (1 << z.index()) != 0
                    && self.has_part(*z)
                    && self.part(*z).damage() < z.max_damage()
            })
            .collect();
        while let Some(zone) = parts.first().copied()
            && left > 0.0
        {
            let share = precise(left / parts.len() as f32);
            let before = self.part(zone).damage();
            let kind = if burn {
                DamageType::Burn
            } else {
                DamageType::Brute
            };
            self.damage_zone(zone, kind, share);
            left = precise(left - (self.part(zone).damage() - before));
            parts.remove(0);
        }
    }

    /// tg `heal_overall_damage`: heals the damaged parts one after another until `amount` is
    /// used up.
    // shortcut: tg picks the next part at random; here in `BodyZone::ALL` order.
    fn heal_overall(&mut self, amount: f32, burn: bool, mask: u8) {
        let mut left = amount;
        for zone in BodyZone::ALL {
            if left <= 0.0 {
                break;
            }
            if mask & (1 << zone.index()) == 0 {
                continue;
            }
            left = precise(if burn {
                left - self.heal_zone(zone, 0.0, left)
            } else {
                left - self.heal_zone(zone, left, 0.0)
            });
        }
    }

    /// tg `set_brute_loss(0)`, `set_fire_loss(0)`, `set_tox_loss(0)`, `set_oxy_loss(0)`
    /// (`forced`); stamina lives in `crate::status_effects`.
    pub fn clear(&mut self, kind: DamageType) {
        match kind {
            DamageType::Brute => self.parts.iter_mut().for_each(|p| p.brute = 0.0),
            DamageType::Burn => self.parts.iter_mut().for_each(|p| p.burn = 0.0),
            DamageType::Tox => self.tox = 0.0,
            DamageType::Oxy => self.oxy = 0.0,
            DamageType::Stamina => {}
        }
        self.sync();
    }

    fn sync(&mut self) {
        self.brute = precise(self.parts.iter().map(|p| p.brute).sum());
        self.burn = precise(self.parts.iter().map(|p| p.burn).sum());
    }

    /// tg `IS_UNCONSCIOUS` from damage: hard crit, death, or `check_passout` oxyloss.
    pub fn knocked_out(&self, stat: Stat) -> bool {
        if self.basic.is_some() {
            return stat == Stat::Dead;
        }
        stat >= Stat::HardCrit || self.oxy >= OXYLOSS_PASSOUT_THRESHOLD
    }

    /// tg `TRAIT_FLOORED` from the stat: lying down.
    pub fn floored(&self, stat: Stat) -> bool {
        // A basic mob does not lie down: death changes its sprite (`crate::mobs`).
        if self.basic.is_some() {
            return false;
        }
        stat >= Stat::SoftCrit || self.knocked_out(stat)
    }

    /// Whether the mob may take a step (tg `MOBILITY_MOVE`, which `knocked_out` takes away).
    pub fn can_move(&self, stat: Stat) -> bool {
        !self.knocked_out(stat)
    }

    /// Seconds per tile: tg `RUN_DELAY` plus `damage_slowdown` (from 40 missing health, missing
    /// / 75), `carbon_softcrit` and `carbon_crawling` (lying), all in deciseconds.
    pub fn move_delay(&self, stat: Stat) -> f32 {
        let deficiency = self.max - self.health();
        let mut slowdown = 0.0;
        if deficiency >= 40.0 {
            slowdown += deficiency / 75.0;
        }
        if stat == Stat::SoftCrit {
            slowdown += SOFTCRIT_ADD_SLOWDOWN;
        }
        if self.floored(stat) {
            slowdown += CRAWLING_ADD_SLOWDOWN;
        }
        RUN_DELAY_SECS + slowdown / 10.0
    }
}

/// Every bodypart (tg `required_bodytype = ALL`).
pub const ALL_PARTS: u8 = 0b11_1111;

/// tg `required_bodytype` of a carbon: the bodyparts of `mob` that are robotic
/// (`BODYTYPE_ROBOTIC`, `robotic`) or organic (`BODYTYPE_ORGANIC`), bits by [`BodyZone::index`];
/// a mob without limbs is all organic.
pub fn bodytype_parts(world: &World, mob: Entity, robotic: bool) -> u8 {
    let limbs = world.get::<crate::medical::wounds::Limbs>(mob);
    BodyZone::ALL
        .into_iter()
        .filter(|&z| limbs.is_some_and(|l| l.limb(z).robotic) == robotic)
        .fold(0, |bits, z| bits | (1 << z.index()))
}

/// `amount` of `kind` to a living mob, then tg `update_stat` (death is permanent). Returns the old
/// stat when it changed.
pub fn apply_damage(
    health: &mut Health,
    stat: &mut Stat,
    kind: DamageType,
    amount: f32,
) -> Option<Stat> {
    health.adjust(kind, amount);
    update_stat(health, stat)
}

/// `amount` of `kind` to one bodypart of a living mob (tg `apply_damage` with a `def_zone`),
/// then tg `update_stat`. Returns the old stat when it changed.
pub fn apply_damage_zone(
    health: &mut Health,
    stat: &mut Stat,
    zone: BodyZone,
    kind: DamageType,
    amount: f32,
) -> Option<Stat> {
    let before = health.brute + health.burn;
    health.damage_zone(zone, kind, amount);
    // carbon `apply_damage`: brute or burn on a bodypart flashes the damage overlay.
    let dealt = health.brute + health.burn - before;
    if health.basic.is_none() && dealt > 0.0 {
        health.overlay_temp += dealt;
    }
    update_stat(health, stat)
}

/// tg `/mob/living/carbon/update_stat`; a basic mob's (`/mob/living/basic/update_stat`) dies at
/// 0 health and has no crit.
pub fn update_stat(health: &Health, stat: &mut Stat) -> Option<Stat> {
    if *stat == Stat::Dead {
        return None;
    }
    let new = match health.basic {
        Some(_) if health.health() <= 0.0 => Stat::Dead,
        Some(_) => Stat::Conscious,
        // `TRAIT_NODEATH`, `TRAIT_NOHARDCRIT` and `TRAIT_NOSOFTCRIT` each skip their own
        // threshold: the next one down is checked instead.
        None => {
            let (h, m) = (health.health(), health.mods);
            if h <= HEALTH_THRESHOLD_DEAD && !m.no_death {
                Stat::Dead
            } else if h <= HEALTH_THRESHOLD_FULLCRIT && !m.no_hardcrit {
                Stat::HardCrit
            } else if h <= HEALTH_THRESHOLD_CRIT && !m.no_softcrit {
                Stat::SoftCrit
            } else {
                Stat::Conscious
            }
        }
    };
    (new != *stat).then(|| std::mem::replace(stat, new))
}

/// tg `update_stat` on a gained or lost `TRAIT_NOSOFTCRIT`/`TRAIT_NOHARDCRIT`/`TRAIT_NODEATH`
/// (`init_signals.dm`): the stat follows the new [`BodyMods`] at once, not at the next damage.
pub fn restat(world: &mut World, mob: Entity) {
    let (Some(health), Some(&old)) = (world.get::<Health>(mob), world.get::<Stat>(mob)) else {
        return;
    };
    let mut stat = old;
    if update_stat(health, &mut stat).is_some() {
        world.entity_mut(mob).insert(stat);
    }
}

/// The bodyparts' `brutestate`/`burnstate` (`update_bodypart_damage_state`: `round(damage /
/// max_damage * 3)`) and `dmg_overlay_type` of a human, by [`BodyZone::index`]; `None` for a
/// missing part or one without damage overlays. Changing it redraws the body
/// (`crate::inventory`, tg `update_damage_overlays`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DamageStates {
    pub parts: [Option<(&'static str, u8, u8)>; 6],
    /// The blood's `get_damage_color`.
    pub blood_color: [u8; 4],
}

/// `dam_mob.dmi`.
const DAM_MOB_DMI: &str = "icons/mob/effects/dam_mob.dmi";
/// `DAMAGE_LAYER`, `DAMAGE_OVERLAY_LAYER`.
const DAMAGE_LAYER: f32 = 20.0;
const DAMAGE_OVERLAY_LAYER: f32 = 19.9;
/// `get_bloodtype()?.get_damage_color(owner) || BLOOD_COLOR_RED`: each blood type's `color`
/// (`blood_types.dm`, BandaStation's skrell and moth), a slime's its mutant colour, podpeople's
/// water `COLOR_LIME`.
pub fn damage_color(
    blood: Option<crate::medical::blood::BloodType>,
    look: Option<&crate::human::HumanLook>,
) -> [u8; 4] {
    use crate::medical::blood::BloodType::*;
    let rgb = match blood {
        Some(Lizard) => [0x03, 0x5A, 0x00],
        Some(Ethereal) => [0x97, 0xEE, 0x63],
        Some(Oil) => [0x2C, 0x2C, 0x2C],
        Some(Slime) => look.map_or([0xA6, 0x95, 0x9D], |l| l.mutant_color),
        Some(Water) => [0x32, 0xCD, 0x32],
        Some(Skrell) => [0x1E, 0x40, 0xFF],
        Some(Moth) => [0xB9, 0xAE, 0x9C],
        _ => [0xAA, 0x10, 0x10],
    };
    [rgb[0], rgb[1], rgb[2], 0xFF]
}

/// `dmg_overlay_type` of a species' bodyparts: `null` for ethereal, plasmaman, jelly, skeleton,
/// golem and ghost parts, `monkey` for monkeys; a robotic limb's is `robotic`.
fn dmg_overlay_type(species: crate::species::SpeciesId, robotic: bool) -> Option<&'static str> {
    use crate::species::SpeciesId::*;
    if robotic {
        return Some("robotic");
    }
    match species {
        Ethereal | Lustrous | Plasmaman | Jelly | Slime | Luminescent | Stargazer | Skeleton
        | Golem | Spirit | Ghost => None,
        Monkey => Some("monkey"),
        _ => Some("human"),
    }
}

/// The damage states of a human's bodyparts.
pub fn damage_states(
    health: &Health,
    species: crate::species::SpeciesId,
    limbs: Option<&crate::medical::wounds::Limbs>,
    blood_color: [u8; 4],
) -> DamageStates {
    let state = |dam: f32, max: f32| ((dam / max * 3.0) + 0.5).floor().clamp(0.0, 3.0) as u8;
    let mut out = [None; 6];
    for zone in BodyZone::ALL {
        if !health.has_part(zone) {
            continue;
        }
        let robotic = limbs.is_some_and(|l| l.limb(zone).robotic);
        let Some(kind) = dmg_overlay_type(species, robotic) else {
            continue;
        };
        let part = health.part(zone);
        out[zone.index()] = Some((
            kind,
            state(part.brute, zone.max_damage()),
            state(part.burn, zone.max_damage()),
        ));
    }
    DamageStates {
        parts: out,
        blood_color,
    }
}

/// `get_bodypart_damage_state` of every bodypart: the blood (tinted), the cuts over it
/// (`RESET_COLOR`) and the burns, as `(layer, overlay)`.
pub fn damage_overlays(
    states: &DamageStates,
    icons: &ss13_mapload::IconIndex,
) -> Vec<(f32, ss13_shared::Overlay)> {
    let mut out = Vec::new();
    for zone in BodyZone::ALL {
        let Some((kind, brute, burn)) = states.parts[zone.index()] else {
            continue;
        };
        let name = match zone {
            BodyZone::Head => "head",
            BodyZone::Chest => "chest",
            BodyZone::LArm => "l_arm",
            BodyZone::RArm => "r_arm",
            BodyZone::LLeg => "l_leg",
            BodyZone::RLeg => "r_leg",
        };
        let mut push = |layer: f32, state: String, color: Option<[u8; 4]>| {
            if let Some(id) = icons.get(DAM_MOB_DMI, &state) {
                out.push((
                    layer,
                    ss13_shared::Overlay {
                        color,
                        ..ss13_shared::Overlay::new(id)
                    },
                ));
            }
        };
        if brute > 0 {
            push(
                DAMAGE_LAYER,
                format!("{kind}_{name}_{brute}0"),
                Some(states.blood_color),
            );
            push(
                DAMAGE_OVERLAY_LAYER,
                format!("{kind}_{name}_{brute}0_overlay"),
                Some([255; 4]),
            );
        }
        if burn > 0 {
            push(DAMAGE_LAYER, format!("{kind}_{name}_0{burn}"), None);
        }
    }
    out
}

/// A human's [`DamageStates`] follow its damage; a change redraws the body.
// Cost: on damage changes only, a few float ops per bodypart.
fn sync_damage_states(
    mobs: Query<
        (
            Entity,
            &Health,
            Option<&crate::species::Species>,
            Option<&crate::medical::wounds::Limbs>,
            Option<&DamageStates>,
            &crate::human::HumanLook,
            Option<&crate::medical::blood::Blood>,
        ),
        Or<(
            Changed<Health>,
            Changed<crate::medical::wounds::Limbs>,
            Changed<crate::medical::blood::Blood>,
        )>,
    >,
    mut commands: Commands,
) {
    for (mob, health, species, limbs, old, look, blood) in &mobs {
        let color = damage_color(blood.map(|b| b.blood_type), Some(look));
        let new = damage_states(
            health,
            species.map_or_else(Default::default, |s| s.0),
            limbs,
            color,
        );
        if old == Some(&new) {
            continue;
        }
        commands.queue(move |world: &mut World| {
            let Ok(mut entity) = world.get_entity_mut(mob) else {
                return;
            };
            entity.insert(new);
            // The body is redrawn on an inventory change (`crate::inventory`).
            if let Some(mut inventory) = entity.get_mut::<crate::inventory::Inventory>() {
                inventory.set_changed();
            }
        });
    }
}

/// tg `TRAIT_DEATHCOMA` with `TRAIT_FAKEDEATH` (a changeling's regenerative stasis): the mob
/// keeps [`Stat::Dead`], so it looks and examines dead and cannot act, but it is alive: its
/// steps do not ghostize it and objectives count it alive (tg gives it `UNCONSCIOUS`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeathComa;

/// The sum of a mob's ability movespeed modifiers (tg `multiplicative_slowdown`), deciseconds
/// per tile; negative is faster. Kept at 0 instead of removed, so the speed follows its changes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveSpeedModifier(pub f32);

/// tg `body_position` + `lying_angle`: 0 standing, 90 or 270 lying.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyPosition {
    pub lying_angle: u16,
}

impl BodyPosition {
    pub fn lying(self) -> bool {
        self.lying_angle != 0
    }
}

/// tg `zone_selected`: where the mob's attacks and treatments aim.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZoneSelected(pub TargetZone);

impl ServerUi for HealthHudUi {
    type Source = &'static HealthHudData;
    type UserParam = ();
    /// `zone` (`zone`: a DM zone value): the zone selector (`/atom/movable/screen/zone_sel`).
    type Act = TargetZone;

    fn static_data(_: &HealthHudData) {}

    fn data(source: &HealthHudData, _: Entity, _: &()) -> HealthHudData {
        source.clone()
    }

    /// Combat mode is `ClientIntent::ToggleCombatMode`; the only act is the zone selector.
    fn parse_act(action: &str, params: &UiParams) -> Result<TargetZone, UiReject> {
        if action != "zone" {
            return Err(UiReject::UnknownAction);
        }
        params
            .get("zone")
            .and_then(TargetZone::from_dm)
            .ok_or_else(|| UiReject::BadParams("zone: expected a body zone".into()))
    }
}

/// tg `DROP_*` (`__DEFINES/blood.dm`), what a gib drops; the rest goes with the body.
pub const DROP_BRAIN: u8 = 1 << 0;
pub const DROP_ORGANS: u8 = 1 << 1;
pub const DROP_BODYPARTS: u8 = 1 << 2;
pub const DROP_ITEMS: u8 = 1 << 3;
pub const DROP_ALL_REMAINS: u8 = DROP_BRAIN | DROP_ORGANS | DROP_BODYPARTS | DROP_ITEMS;

/// tg `gib(DROP_ALL_REMAINS)`, what most of the game calls ([`gib_with`]).
pub fn gib(world: &mut World, mob: Entity) {
    gib_with(world, mob, DROP_ALL_REMAINS);
}

/// `get_gibs_type` of a carbon, a robot or anything else.
fn gibs_type(world: &World, mob: Entity, flags: u8) -> crate::effects::gibs::Gibspawner {
    use crate::effects::gibs::Gibspawner as G;
    let limbs = flags & DROP_BODYPARTS != 0;
    if let Some(xeno) = world.get::<crate::antag::xeno::Xeno>(mob) {
        return match (xeno.caste == crate::antag::xeno::Caste::Larva, limbs) {
            (true, true) => G::Larva,
            (true, false) => G::LarvaBodypartless,
            (false, true) => G::Xeno,
            (false, false) => G::XenoBodypartless,
        };
    }
    if world.get::<crate::silicon::cyborg::Cyborg>(mob).is_some() {
        return G::Robot;
    }
    match (
        world.get::<crate::medical::wounds::Limbs>(mob).is_some(),
        limbs,
    ) {
        (true, true) => G::Human,
        (true, false) => G::HumanBodypartless,
        _ => G::Generic,
    }
}

/// `gib_animation`: `/obj/effect/temp_visual/gib_animation` of the body's kind (nothing for the
/// others).
fn gib_animation(world: &mut World, mob: Entity, pos: TilePos) {
    let state = if let Some(xeno) = world.get::<crate::antag::xeno::Xeno>(mob) {
        if xeno.caste == crate::antag::xeno::Caste::Larva {
            "gibbed-l"
        } else {
            "gibbed-a"
        }
    } else if world.get::<crate::silicon::cyborg::Cyborg>(mob).is_some() {
        "gibbed-r"
    } else if world.get::<crate::species::Species>(mob).is_some() {
        if crate::species::species_of(world, mob) == crate::species::SpeciesId::Monkey {
            "gibbed-m"
        } else {
            "gibbed-h"
        }
    } else {
        return;
    };
    let visual = crate::effects::temp_visual::Visual::new("icons/mob/simple/mob.dmi", state, 1.5);
    crate::effects::temp_visual::spawn(world, pos, visual);
}

/// `send_death_moodlets` where a bare test world has no one to see it.
fn gib_moodlets(world: &mut World, mob: Entity, pos: TilePos) {
    if world.contains_resource::<SpatialIndex>() && world.contains_resource::<Time>() {
        crate::mood::send_death_moodlets(world, mob, pos);
    }
}

/// `ghostize()` for good: the ghost has no body to return to.
pub(crate) fn ghostize_gone(world: &mut World, mob: Entity) {
    if let Some(client) = world.get::<PlayerMob>(mob).map(|p| p.client)
        && let Some(ghost) = crate::ghost::ghostize_client(world, client)
        && let Some(mut g) = world.get_mut::<crate::ghost::Ghost>(ghost)
    {
        g.body = None;
    }
}

/// Everything the mob holds and wears, and its handcuffs.
pub(crate) fn carried_items(world: &World, mob: Entity) -> Vec<Entity> {
    use crate::inventory::{ALL_SLOTS, Inventory};
    let mut carried: Vec<Entity> = world
        .get::<Inventory>(mob)
        .map(|inv| ALL_SLOTS.iter().filter_map(|&s| inv.slot(s)).collect())
        .unwrap_or_default();
    carried.extend(world.get::<crate::restraints::Handcuffed>(mob).map(|h| h.0));
    carried.extend(world.get::<crate::legcuffs::Legcuffed>(mob).map(|l| l.0));
    carried
}

/// Despawns what the body takes along (`qdel` of its contents).
pub(crate) fn despawn_all(world: &mut World, items: Vec<Entity>) {
    for item in items {
        if let Ok(item) = world.get_entity_mut(item) {
            item.despawn();
        }
    }
}

/// tg `gib(drop_bitflags)`: the gibs splash about (`spawn_gibs`, not for a hologram), a standing
/// body plays its animation, the mob dies (`death(TRUE)` skips the emote), bystanders see it, the
/// player becomes a ghost. `DROP_ITEMS` drops what it carries (half a tile aside, a `NoDrop` one
/// goes with it, as without the flag); mobs inside come out; organs and limbs follow the flags
/// (`crate::medical::bodyparts::spill_remains`).
pub fn gib_with(world: &mut World, mob: Entity, flags: u8) {
    use crate::inventory::NoDrop;
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let gibs = gibs_type(world, mob, flags);
    let hologram = world.get::<crate::holodeck::Hologram>(mob).is_some();
    if !world.get::<BodyPosition>(mob).is_some_and(|b| b.lying()) {
        gib_animation(world, mob, pos);
    }
    world.entity_mut(mob).insert(Stat::Dead);
    gib_moodlets(world, mob, pos);
    ghostize_gone(world, mob);
    if flags & DROP_ITEMS != 0 {
        // A snare fizzles instead of dropping; a bola or a trap falls.
        crate::legcuffs::remove(world, mob, pos);
        for item in carried_items(world, mob) {
            if world.get::<NoDrop>(item).is_some() {
                world.despawn(item);
                continue;
            }
            crate::inventory::put_down(world, item, pos);
            let stepped = {
                let mut rng = world.resource_mut::<crate::combat::CombatRng>();
                rng.chance(50.0).then(|| {
                    const ALL: [ss13_shared::Dir; 8] = ss13_shared::Dir::DMI_ORDER;
                    ALL[rng.range(0, 7) as usize]
                })
            };
            if let Some(dir) = stepped
                && !crate::effects::step_blocked(world, pos, dir, crate::effects::Pass::Particle)
            {
                world.entity_mut(item).insert(pos.step(dir));
            }
        }
    } else {
        let carried = carried_items(world, mob);
        despawn_all(world, carried);
    }
    // carbon `gib`: `for(var/mob/M in src) M.forceMove(Tsec)`, ejected before the body goes.
    let inside: Vec<Entity> = world
        .query::<(Entity, &crate::closets::InCloset)>()
        .iter(world)
        .filter(|(_, c)| c.closet == mob)
        .map(|(e, _)| e)
        .collect();
    for eaten in inside {
        crate::closets::let_out(world, eaten);
        let text = format!(
            "{} вырывается из {}!",
            crate::security::name_of(world, eaten),
            crate::security::name_of(world, mob)
        );
        crate::chem::visible(world, eaten, &text, &text, ss13_shared::chat::Span::Danger);
    }
    crate::medical::bodyparts::spill_remains(world, mob, pos, flags);
    world.despawn(mob);
    if !hologram {
        crate::effects::gibs::spawn_gibs(world, gibs, pos);
    }
    crate::construction::tile_changed(world, pos);
}

/// tg `inflate_gib`: the body swells up over `anim_secs`, then gibs after `gib_secs`.
#[derive(Component, Clone, Copy, Debug)]
pub struct Inflating {
    at: f64,
    flags: u8,
}

/// tg `inflate_gib(drop_bitflags, gib_time, anim_time)`; a body already swelling is left alone.
pub fn inflate_gib(world: &mut World, mob: Entity, flags: u8, gib_secs: f64, anim_secs: f32) {
    if world.get_entity(mob).is_err() || world.get::<Inflating>(mob).is_some() {
        return;
    }
    let at = world.resource::<Time>().elapsed_secs_f64() + gib_secs;
    world.entity_mut(mob).insert(Inflating { at, flags });
    use ss13_shared::animation::{Animation, AnimationStep, EaseCurve, Easing, TransformAnimation};
    crate::animation::play(
        world,
        mob,
        Animation::Transform(TransformAnimation {
            steps: vec![AnimationStep {
                scale: [1.8, 1.2],
                time_ds: anim_secs * 10.0,
                easing: Easing::of(EaseCurve::Sine),
                ..AnimationStep::rest(0.0)
            }],
            loops: 1,
        }),
    );
}

/// The `inflate_gib` defaults: `DROP_BRAIN|DROP_ORGANS|DROP_ITEMS`, 2.5 s, 4 s.
pub fn inflate_gib_default(world: &mut World, mob: Entity) {
    inflate_gib(world, mob, DROP_BRAIN | DROP_ORGANS | DROP_ITEMS, 2.5, 4.0);
}

fn inflating_mobs(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let due: Vec<(Entity, u8)> = world
        .query::<(Entity, &Inflating)>()
        .iter(world)
        .filter(|(_, i)| i.at <= now)
        .map(|(e, i)| (e, i.flags))
        .collect();
    for (mob, flags) in due {
        gib_with(world, mob, flags);
    }
}

/// tg `dust()` with its defaults ([`dust_with`]).
pub fn dust(world: &mut World, mob: Entity) {
    dust_with(world, mob, false, false, true);
}

/// tg `spawn_dust`'s path for the body.
fn dust_remains(world: &World, mob: Entity, just_ash: bool) -> &'static str {
    /// `MOB_SIZE_LARGE`.
    const MOB_SIZE_LARGE: u8 = 3;
    let ash = if crate::mobs::pets::mob_size(world, mob) >= MOB_SIZE_LARGE {
        "/obj/effect/decal/cleanable/ash/large"
    } else {
        "/obj/effect/decal/cleanable/ash"
    };
    if just_ash {
        return ash;
    }
    if world.get::<crate::antag::xeno::Xeno>(mob).is_some() {
        "/obj/effect/decal/remains/xeno"
    } else if world.get::<crate::medical::wounds::Limbs>(mob).is_some() {
        if crate::species::species_of(world, mob) == crate::species::SpeciesId::Plasmaman {
            "/obj/effect/decal/remains/plasma"
        } else {
            "/obj/effect/decal/remains/human"
        }
    } else {
        ash
    }
}

/// tg `dust(just_ash, drop_items, give_moodlet)`: the mob dies, its player becomes a ghost, the
/// body goes with what it carries (or what it carries falls first) and leaves remains.
// shortcut: no dust animation and instant removal (tg fades the mob for 1.3 s; a body lingering
// that long needs every caller to expect it), no robot override (the MMI is ported with brains).
pub fn dust_with(
    world: &mut World,
    mob: Entity,
    just_ash: bool,
    drop_items: bool,
    give_moodlet: bool,
) {
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    if give_moodlet {
        gib_moodlets(world, mob, pos);
    }
    world.entity_mut(mob).insert(Stat::Dead);
    ghostize_gone(world, mob);
    let carried = carried_items(world, mob);
    if drop_items {
        for item in carried {
            crate::inventory::put_down(world, item, pos);
        }
    } else {
        despawn_all(world, carried);
    }
    let remains = dust_remains(world, mob, just_ash);
    world.despawn(mob);
    crate::construction::spawn_obj(world, remains, pos);
    crate::construction::tile_changed(world, pos);
}

/// What a living carbon mob gets at spawn.
pub fn living_bundle() -> impl Bundle {
    (
        Health::default(),
        Stat::Conscious,
        BodyPosition::default(),
        CombatMode::default(),
        NextMove::default(),
        HealthHudData::default(),
        Incapacitation::default(),
        ZoneSelected::default(),
        // `/mob` `pass_flags_self`: movers with `PASSMOB` walk through it.
        ss13_world::PassFlagsSelf(crate::mobs::PASSMOB),
    )
}

/// Applied to mobs and their HUD after the gameplay systems of a tick; consumers run after it.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HealthSystems;

pub struct HealthServerPlugin;

impl Plugin for HealthServerPlugin {
    fn build(&self, app: &mut App) {
        app.register_ui::<HealthHudUi>()
            .add_plugins(crate::death::DeathPlugin)
            .add_systems(
                Update,
                (
                    body_state.in_set(HealthSystems).before(UiSystems::Open),
                    sync_damage_states.in_set(HealthSystems),
                ),
            )
            .add_systems(
                Update,
                inflating_mobs
                    .before(HealthSystems)
                    .run_if(any_with_component::<Inflating>),
            )
            .add_systems(PostUpdate, lying_appearance.before(NetServerSystems::Send));
    }
}

/// `/mob/living/silicon` `death_sound`.
const SILICON_DEATH_SOUND: &str = "sound/mobs/non-humanoids/cyborg/borg_deathsound.ogg";

type BodyItem<'a> = (
    Entity,
    &'a Health,
    Ref<'a, Stat>,
    &'a mut BodyPosition,
    Option<&'a mut Mover>,
    Option<&'a mut Facing>,
    Has<Density>,
    &'a mut HealthHudData,
    &'a CombatMode,
    Option<&'a PlayerMob>,
    Option<&'a TilePos>,
    Option<&'a Name>,
    Option<&'a PullSlowdown>,
    Option<&'a Incapacitation>,
    (
        Option<&'a ZoneSelected>,
        Option<&'a crate::hunger::Fat>,
        Option<&'a crate::medical::LimbLimits>,
        Option<&'a crate::mecha::Pilot>,
        Option<&'a MoveSpeedModifier>,
        Option<&'a crate::janitor::Walking>,
        Option<&'a crate::taser::TaseSlowdown>,
        Option<&'a crate::mood::SanitySlowdown>,
        Option<&'a crate::hallucination::ScrewyHud>,
        Option<&'a crate::modsuit::server::SuitSlowdown>,
        Option<&'a crate::vehicles::Rider>,
        Option<&'a crate::buffs::FoodBuff>,
        Option<&'a crate::clothing::slowdown::EquipmentSlowdown>,
        Option<&'a crate::science::xenobio::TurfSlowdown>,
        Option<&'a crate::cars::CarOccupant>,
    ),
);

/// Everything that follows the damage and the stat: posture, density, speed, the owner's HUD, the
/// death message.
fn body_state(
    mut mobs: Query<
        BodyItem,
        Or<(
            Changed<Health>,
            Changed<Stat>,
            Changed<CombatMode>,
            Added<HealthHudData>,
            Changed<PullSlowdown>,
            Changed<Incapacitation>,
            Changed<ZoneSelected>,
            Changed<crate::hunger::Fat>,
            Changed<crate::medical::LimbLimits>,
            Changed<crate::mecha::Pilot>,
            Changed<MoveSpeedModifier>,
            Changed<crate::janitor::Walking>,
            Changed<crate::taser::TaseSlowdown>,
            Changed<crate::mood::SanitySlowdown>,
            // `Or` takes at most 15 filters.
            Or<(
                Changed<crate::modsuit::server::SuitSlowdown>,
                Changed<crate::vehicles::Rider>,
                Changed<crate::buffs::FoodBuff>,
                Changed<crate::clothing::slowdown::EquipmentSlowdown>,
                Changed<crate::science::xenobio::TurfSlowdown>,
                Changed<crate::cars::CarOccupant>,
            )>,
        )>,
    >,
    index: Res<SpatialIndex>,
    players: Query<&PlayerMob>,
    senses: Senses,
    mut rng: ResMut<CombatRng>,
    mut open: MessageWriter<OpenUi>,
    mut chat: MessageWriter<SendChat>,
    silicons: Query<Has<crate::silicon::ai::AiCore>, With<crate::silicon::Silicon>>,
    mut sounds: MessageWriter<crate::sound::PlaySound>,
    mut commands: Commands,
) {
    for (
        mob,
        health,
        stat,
        mut posture,
        mover,
        facing,
        dense,
        mut hud,
        combat,
        player,
        pos,
        name,
        drag,
        traits,
        (
            zone,
            fat,
            limits,
            pilot,
            speed,
            walking,
            tased,
            sanity,
            screwy,
            suit,
            rider,
            food,
            worn,
            turf_slowdown,
            car_seat,
        ),
    ) in &mut mobs
    {
        let traits = traits.copied().unwrap_or_default();
        // tg `bulky_drag` from `crate::pull`, deciseconds.
        let mut delay = health.move_delay(*stat) + drag.map_or(0.0, |d| d.0) / 10.0;
        // `/datum/movespeed_modifier/config_walk_run/walk`: WALK_DELAY instead of RUN_DELAY.
        if walking.is_some_and(|w| w.0) {
            delay += crate::janitor::WALK_DELAY_SECS - RUN_DELAY_SECS;
        }
        // `TRAIT_FLOORED` from status effects crawls like soft crit (`carbon_crawling`);
        // `/datum/movespeed_modifier/staggered`.
        if (traits.floored || traits.resting) && !health.floored(*stat) {
            delay += CRAWLING_ADD_SLOWDOWN / 10.0;
        }
        if traits.staggered {
            delay += STAGGERED_SLOWDOWN / 10.0;
        }
        if fat.is_some_and(|f| f.0) {
            delay += crate::hunger::OBESITY_SLOWDOWN / 10.0;
        }
        // `/datum/movespeed_modifier/sanity` (`crate::mood`).
        if let Some(sanity) = sanity {
            delay += sanity.0 / 10.0;
        }
        // MOD parts (`/datum/movespeed_modifier/equipment_speedmod`, `crate::modsuit`).
        if let Some(suit) = suit {
            delay += suit.0 / 10.0;
        }
        // `/datum/movespeed_modifier/equipment_speedmod` (`crate::clothing::slowdown`).
        if let Some(worn) = worn {
            delay = (delay + worn.0 / 10.0).max(0.0);
        }
        // `/datum/movespeed_modifier/turf_slowdown` (`crate::science::xenobio`).
        if let Some(turf) = turf_slowdown {
            delay = (delay + turf.0 / 10.0).max(0.0);
        }
        // Limping and disabled legs (`crate::medical::wounds`).
        if let Some(limits) = limits {
            delay += limits.slowdown / 10.0;
        }
        // `/datum/movespeed_modifier/food_haste` (`crate::buffs`).
        if let Some(food) = food {
            delay = (delay + food.move_slowdown() / 10.0).max(0.0);
        }
        // Movespeed modifiers of abilities (negative: faster).
        if let Some(speed) = speed {
            delay = (delay + speed.0 / 10.0).max(0.0);
        }
        // `being_tased`, `tasing_someone` (`crate::taser`).
        if let Some(tased) = tased {
            delay += tased.0 / 10.0;
        }
        // A pilot walks at its mech's pace (`crate::mecha`).
        if let Some(pilot) = pilot {
            delay = pilot.move_delay;
        }
        // A driver at its vehicle's (`crate::vehicles`).
        if let Some(rider) = rider {
            delay = rider.move_delay;
        }
        // A car driver at its car's (`crate::cars`).
        if let Some(seat) = car_seat.filter(|s| s.driver()) {
            delay = seat.move_delay;
        }
        // `/mob/living/silicon/on_lying_down`: silicons always stand (no turn, layer or
        // `TRAIT_UNDENSE`).
        let floored =
            !silicons.contains(mob) && (health.floored(*stat) || traits.floored || traits.resting);
        if floored != posture.lying() {
            if floored {
                // tg `lying_angle_on_lying_down`: either side; facing east or west turns to a
                // random north or south, so the body falls on its side.
                posture.lying_angle = if rng.chance(50.0) { 90 } else { 270 };
                if let Some(mut facing) = facing
                    && matches!(facing.0, Dir::East | Dir::West)
                {
                    facing.0 = if rng.chance(50.0) {
                        Dir::North
                    } else {
                        Dir::South
                    };
                }
            } else {
                posture.lying_angle = 0;
            }
        }
        // tg `TRAIT_UNDENSE` while lying; a pilot is inside its mech, an occupant inside its
        // car.
        let inside = pilot.is_some() || car_seat.is_some();
        if (posture.lying() || inside) && dense {
            commands.entity(mob).remove::<Density>();
        } else if !posture.lying() && !inside && !dense {
            commands.entity(mob).insert(Density);
        }
        if let Some(mut mover) = mover
            && mover.delay != delay
        {
            mover.delay = delay;
        }
        let mut readout = HealthReadout {
            health: health.health(),
            max: health.max,
            brute: health.brute,
            burn: health.burn,
            tox: health.tox,
            oxy: health.oxy,
            dead: *stat == Stat::Dead,
            limbs: doll_limbs(health),
        };
        // Hallucinated health HUDs (`crate::hallucination`); a change touches `Health`.
        if let Some(screwy) = screwy {
            screwy.apply(&mut readout, *stat);
        }
        hud.set_if_neq(HealthHudData {
            health: Some(readout),
            combat_mode: combat.0,
            move_delay: delay,
            // A driver's steps drive its vehicle (`crate::vehicles`).
            immobile: (!health.can_move(*stat) || traits.immobilized) && rider.is_none(),
            phasing: false,
            relayed: pilot.is_some() || rider.is_some() || car_seat.is_some(),
            zone_selected: zone.copied().unwrap_or_default().0,
        });
        if let Some(player) = player {
            open.write(OpenUi::new::<HealthHudUi>(player.client, mob, mob, ""));
        }
        if stat.is_changed() && *stat == Stat::Dead && !stat.is_added() {
            let Some(&pos) = pos else {
                continue;
            };
            // tg `deathgasp` (carbons have `ALWAYS_DEATHGASP`, silicons a `death_sound`),
            // BandaStation translation: `message_AI`, `message_robot` for other silicons.
            let name = name.map_or("Кто-то", |n| n.as_str());
            let text = match silicons.get(mob) {
                Ok(true) => " скрипит, экран мерцает, пока системы медленно выключаются.",
                Ok(false) => " на мгновение вздрагивает и замирает, глаза медленно темнеют.",
                Err(_) => " цепенеет и расслабляется, взгляд становится пустым и безжизненным...",
            };
            // `/mob/living/silicon` `death_sound`; `should_play_sound`: not at 50 oxygen damage.
            if silicons.contains(mob) && health.oxy < 50.0 {
                sounds.write(
                    crate::sound::PlaySound::new(pos, SILICON_DEATH_SOUND, 200.0, true)
                        .ignore_walls(true),
                );
            }
            let message = ChatMessage {
                channel: ChatChannel::Local,
                segments: vec![
                    ChatSegment::new(Span::Name, name),
                    ChatSegment::new(Span::Emote, text),
                ],
            };
            let clients =
                clients_in_view(&index, &players, &senses, pos, DEFAULT_MESSAGE_RANGE, &[]);
            chat.write(SendChat { clients, message });
        }
    }
}

/// The health doll's limb states (tg `/atom/movable/screen/healthdoll/human`
/// `update_icon_state`: `ceil(damage / max_damage * 5)`), in [`crate::hud::DOLL_LIMBS`] order.
fn doll_limbs(health: &Health) -> [u8; 6] {
    crate::hud::DOLL_LIMBS.map(|zone| {
        let damage = health.part(zone).damage() / zone.max_damage();
        (damage * 5.0).ceil().clamp(0.0, 5.0) as u8
    })
}

/// Clients whose mob (or ghost) is within `range` of `pos` and perceives it (an AI eye only where
/// its cameras see), except the mobs in `exclude` (tg `visible_message` `ignored_mobs`).
// shortcut: range only, no line of sight (tg uses `viewers()`, which opaque turfs block), as for
// speech in `ss13_chat`.
pub fn clients_in_view(
    index: &SpatialIndex,
    players: &Query<&PlayerMob>,
    senses: &Senses,
    pos: TilePos,
    range: u32,
    exclude: &[Entity],
) -> Vec<Entity> {
    index
        .in_radius(pos, range)
        .filter(|e| !exclude.contains(e))
        .filter(|&e| senses.perceives(e, pos))
        .filter_map(|e| players.get(e).ok().map(|p| p.client))
        .collect()
}

/// The lying look on top of whatever built the appearance (`crate::inventory` rebuilds it from
/// the mob type's layer and offset on every inventory change): idempotent, so it only writes when
/// the result differs.
fn lying_appearance(
    mut mobs: Query<
        (
            &BodyPosition,
            &DmAtom,
            &mut Appearance,
            Option<&crate::tables::Elevated>,
            Option<&crate::pixel_shift::PixelShift>,
            Option<&crate::pull::HeldOffset>,
            Has<crate::gravity::UpsideDown>,
        ),
        Or<(
            Changed<BodyPosition>,
            Changed<Appearance>,
            Changed<crate::tables::Elevated>,
            Changed<crate::pixel_shift::PixelShift>,
            Changed<crate::pull::HeldOffset>,
            Changed<crate::gravity::UpsideDown>,
        )>,
    >,
) {
    for (posture, atom, mut appearance, elevated, shift, held, upside_down) in &mut mobs {
        // tg `/datum/element/elevation`: up on a table or rack, lying or not.
        let up = elevated.map_or(0, |e| e.0);
        let (layer, pixel_y) = if posture.lying() {
            // tg `on_lying_down` lowers the layer only while it is the type's own.
            (LYING_MOB_LAYER, atom.pixel_y + PIXEL_Y_OFFSET_LYING + up)
        } else {
            (atom.layer, atom.pixel_y + up)
        };
        // Grab and riding offsets (`crate::pull`); a rider's layer is the riding one.
        let held = held.copied().unwrap_or_default();
        let layer = held.layer.unwrap_or(layer);
        // BandaStation pixel shift (`crate::pixel_shift`), on top of everything else.
        let [sx, sy] = shift.map_or([0, 0], |s| s.0);
        let [sx, sy] = [sx + held.pixel[0], sy + held.pixel[1]];
        // `TRAIT_MOVE_UPSIDE_DOWN` (negative gravity): flipped (`transform.b`, `.e` negated)
        // and `add_offsets(y_add = 4)`.
        let (flip_y, scale_y) = if upside_down {
            (4, -appearance.scale[1].abs())
        } else {
            (0, appearance.scale[1].abs())
        };
        let wanted = (
            Layer(layer),
            [atom.pixel_x + sx, pixel_y + sy + flip_y],
            posture.lying_angle,
            [appearance.scale[0], scale_y],
        );
        let current = (
            appearance.layer,
            appearance.pixel_offset,
            appearance.rotation,
            appearance.scale,
        );
        if wanted != current {
            appearance.layer = wanted.0;
            appearance.pixel_offset = wanted.1;
            appearance.rotation = wanted.2;
            appearance.scale = wanted.3;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hurt(brute: f32) -> (Health, Stat) {
        let mut health = Health::default();
        let mut stat = Stat::Conscious;
        apply_damage(&mut health, &mut stat, DamageType::Brute, brute);
        (health, stat)
    }

    #[test]
    fn thresholds_follow_tg() {
        assert_eq!(Stat::for_health(100.0), Stat::Conscious);
        assert_eq!(Stat::for_health(0.1), Stat::Conscious);
        assert_eq!(Stat::for_health(0.0), Stat::SoftCrit);
        assert_eq!(Stat::for_health(-29.9), Stat::SoftCrit);
        assert_eq!(Stat::for_health(-30.0), Stat::HardCrit);
        assert_eq!(Stat::for_health(-99.9), Stat::HardCrit);
        assert_eq!(Stat::for_health(-100.0), Stat::Dead);
        assert_eq!(hurt(99.0).1, Stat::Conscious);
        assert_eq!(hurt(100.0).1, Stat::SoftCrit);
        assert_eq!(hurt(130.0).1, Stat::HardCrit);
        assert_eq!(hurt(200.0).1, Stat::Dead);
    }

    #[test]
    fn required_bodytype_spares_the_other_parts() {
        let mut health = Health::default();
        let organic = ALL_PARTS & !(1 << BodyZone::LArm.index());
        health.adjust_parts(DamageType::Burn, 50.0, organic);
        assert_eq!(health.part(BodyZone::LArm).burn, 0.0);
        assert!((health.burn - 50.0).abs() < 1e-3, "{}", health.burn);
        health.damage_zone(BodyZone::LArm, DamageType::Brute, 10.0);
        health.adjust_parts(DamageType::Brute, -100.0, organic);
        assert_eq!(
            health.part(BodyZone::LArm).brute,
            10.0,
            "a prosthetic is not healed"
        );
    }

    #[test]
    fn damage_states_round_a_third_of_max_damage() {
        use crate::species::SpeciesId;
        let red = damage_color(None, None);
        assert_eq!(red, [0xAA, 0x10, 0x10, 0xFF], "BLOOD_COLOR_RED");
        let mut health = Health::default();
        let mut stat = Stat::Conscious;
        apply_damage_zone(
            &mut health,
            &mut stat,
            BodyZone::Chest,
            DamageType::Brute,
            100.0,
        );
        apply_damage_zone(
            &mut health,
            &mut stat,
            BodyZone::LArm,
            DamageType::Burn,
            8.0,
        );
        let states = damage_states(&health, SpeciesId::Human, None, red);
        // 100 / 200 * 3 = 1.5 -> 2; 8 / 50 * 3 = 0.48 -> 0.
        assert_eq!(states.parts[BodyZone::Chest.index()], Some(("human", 2, 0)));
        assert_eq!(states.parts[BodyZone::LArm.index()], Some(("human", 0, 0)));
        // Ethereal parts draw no damage; a missing part has no state.
        let ethereal = damage_states(&health, SpeciesId::Ethereal, None, red);
        assert!(ethereal.parts.iter().all(Option::is_none));
        health.missing = 1 << BodyZone::Head.index();
        let monkey = damage_states(&health, SpeciesId::Monkey, None, red);
        assert_eq!(monkey.parts[0], None);
        assert_eq!(monkey.parts[1], Some(("monkey", 2, 0)));
        assert_eq!(
            damage_color(Some(crate::medical::blood::BloodType::Lizard), None),
            [0x03, 0x5A, 0x00, 0xFF]
        );
    }

    #[test]
    fn crit_traits_skip_their_own_threshold() {
        let mut health = Health::default();
        health.adjust(DamageType::Oxy, 250.0);
        let stat_with = |mods: BodyMods| {
            let mut health = health.clone();
            health.mods = mods;
            let mut stat = Stat::Conscious;
            update_stat(&health, &mut stat);
            stat
        };
        let mut mods = BodyMods {
            no_death: true,
            ..BodyMods::default()
        };
        assert_eq!(stat_with(mods), Stat::HardCrit);
        mods.no_hardcrit = true;
        assert_eq!(stat_with(mods), Stat::SoftCrit);
        mods.no_softcrit = true;
        assert_eq!(stat_with(mods), Stat::Conscious);
        // Losing `TRAIT_NODEATH` kills at once.
        let mut world = World::new();
        let mut held = health.clone();
        held.mods.no_death = true;
        let mob = world.spawn((held, Stat::HardCrit)).id();
        world.get_mut::<Health>(mob).unwrap().mods.no_death = false;
        restat(&mut world, mob);
        assert_eq!(world.get::<Stat>(mob), Some(&Stat::Dead));
    }

    #[test]
    fn health_sums_every_type_and_rounds_to_precision() {
        let mut health = Health::default();
        health.adjust(DamageType::Brute, 10.04);
        health.adjust(DamageType::Burn, 5.0);
        health.adjust(DamageType::Tox, 2.0);
        health.adjust(DamageType::Oxy, 3.0);
        health.adjust(DamageType::Stamina, 50.0);
        assert!((health.health() - 80.0).abs() < 1e-4, "{}", health.health());
        health.adjust(DamageType::Brute, -100.0);
        assert_eq!(health.brute, 0.0, "healing stops at zero");
    }

    #[test]
    fn death_is_permanent_and_reported_once() {
        let (mut health, mut stat) = hurt(200.0);
        assert_eq!(stat, Stat::Dead);
        assert_eq!(
            apply_damage(&mut health, &mut stat, DamageType::Brute, -150.0),
            None
        );
        assert_eq!(stat, Stat::Dead);
        let mut health = Health::default();
        let mut stat = Stat::Conscious;
        assert_eq!(
            apply_damage(&mut health, &mut stat, DamageType::Burn, 100.0),
            Some(Stat::Conscious)
        );
        assert_eq!(
            apply_damage(&mut health, &mut stat, DamageType::Burn, 1.0),
            None
        );
    }

    #[test]
    fn posture_and_speed_follow_the_stat() {
        let (health, stat) = hurt(20.0);
        assert!(!health.floored(stat) && health.can_move(stat));
        assert_eq!(health.move_delay(stat), RUN_DELAY_SECS);
        // 50 missing: damage slowdown 50/75 ds.
        let (health, stat) = hurt(50.0);
        assert!((health.move_delay(stat) - (RUN_DELAY_SECS + 50.0 / 750.0)).abs() < 1e-5);
        // Soft crit crawls: run + 100/75 + softcrit 2 + crawling 4 deciseconds.
        let (health, stat) = hurt(100.0);
        assert!(health.floored(stat) && health.can_move(stat));
        let expected = RUN_DELAY_SECS + (100.0 / 75.0 + 2.0 + 4.0) / 10.0;
        assert!((health.move_delay(stat) - expected).abs() < 1e-5);
        let (health, stat) = hurt(130.0);
        assert!(health.floored(stat) && !health.can_move(stat));
        // Passing out from oxyloss above crit.
        let mut health = Health::default();
        health.adjust(DamageType::Oxy, 50.0);
        assert!(health.knocked_out(Stat::Conscious) && !health.can_move(Stat::Conscious));
    }

    #[test]
    fn bodyparts_cap_spread_and_heal_like_tg() {
        let mut health = Health::default();
        // `receive_damage` caps a limb at `max_damage` (50).
        health.damage_zone(BodyZone::LArm, DamageType::Brute, 70.0);
        assert_eq!(health.part(BodyZone::LArm).brute, 50.0);
        health.damage_zone(BodyZone::LArm, DamageType::Burn, 10.0);
        assert_eq!(
            health.part(BodyZone::LArm).burn,
            0.0,
            "a maxed limb takes nothing"
        );
        health.damage_zone(BodyZone::Chest, DamageType::Brute, 45.0);
        assert_eq!((health.brute, health.burn), (95.0, 0.0));
        assert!((health.health() - 5.0).abs() < 1e-4);
        // A bruise pack (`heal_brute` 40) on the chest.
        assert_eq!(health.heal_zone(BodyZone::Chest, 40.0, 0.0), 40.0);
        assert_eq!(health.part(BodyZone::Chest).brute, 5.0);
        // Healing stops at zero and only heals the zone's own damage.
        assert_eq!(health.heal_zone(BodyZone::Chest, 40.0, 10.0), 5.0);
        assert_eq!(health.brute, 50.0);
        // Overall damage: an even share per part that can take it (the full arm takes none).
        health.adjust(DamageType::Burn, 10.0);
        assert_eq!(health.part(BodyZone::LArm).burn, 0.0);
        assert_eq!(health.part(BodyZone::Head).burn, 2.0);
        assert!((health.burn - 10.0).abs() < 1e-4, "{}", health.burn);
        // Overall healing takes it back from wherever it is.
        health.adjust(DamageType::Burn, -7.0);
        assert!((health.burn - 3.0).abs() < 1e-4, "{}", health.burn);
        health.adjust(DamageType::Brute, -100.0);
        assert_eq!(health.brute, 0.0);
        // A zoned negative amount heals that zone.
        health.damage_zone(BodyZone::Head, DamageType::Brute, 12.0);
        health.damage_zone(BodyZone::Head, DamageType::Brute, -2.0);
        assert_eq!(health.part(BodyZone::Head).brute, 10.0);
    }
}
