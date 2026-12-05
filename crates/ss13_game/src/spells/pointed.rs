//! The pointed spells of `code/modules/spells/spell_types/pointed/` beyond the wizard's first
//! ones ([`super::effects`]): what they may be cast on (`is_valid_target`) and their `cast`.
//!
//! - Untie Shoes (`cast_range = INFINITY`): the target's shoes go tied -> untied -> knotted
//!   (`adjust_laces`); level 2 laces laceless shoes, level 3 summons sneakers on a barefoot
//!   human, level 4 is silent; a basic mob is slowed (`magic_ties`, 3 s per level). Its cooldown
//!   is ten times longer on a target more than 7 tiles away or on another z-level.
//! - Curse of the Barnyard: a cursed animal mask (`GLOB.cursed_animal_masks`) is melded onto a
//!   human's face (`TRAIT_NODROP`, "[animal] face"), the old mask falls (or is destroyed).
//! - Abyssal Gaze: 4 s blind and 200 K colder (skin and core) for a carbon.
//! - Dominate: a mindless living organic basic mob joins the cult (red, `FACTION_CULT`).
//! - Terrorize: a human standing in the dark (no more lit than unlit open turfs around) is
//!   terrified (`crate::afflictions::apply_terrified`).
//! - Finger Guns (3 shots) and Spell Cards (5 casts of 7 cards fanned over 30 degrees): projectile
//!   spells with charges (`projectile_amount`), handled by `super::pointed_clicks`.
//! - Mind Swap (1 tile): the caster's and the target's minds trade bodies (a guardian's
//!   summoner's instead), both sleep 40 s; wizards, cultists, changelings, revolutionaries and
//!   antimagic resist.
// shortcut: Spell Cards' lock-on cursor and homing (`lock_on_cursor`, `set_homing_target`) and
// the cards' pixel spread are not ported (they fly straight at the clicked tile, fanned);
// Mind Swap's blacklist checks the slaughter demon, brains, pAIs and megafauna by path, it has
// no `AB_CHECK_OPEN_TURF` (lockers) and no `TRAIT_NO_MINDSWAP` / `TRAIT_MIND_TEMPORARILY_GONE`
// (no sources ported); the summoned sneakers keep their default colors (no greyscale).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;
use ss13_shared::protocol::InventorySlot;

use super::effects::{BoltKind, MagicBolt, bolt_data, play};
use super::{MAGIC_RESISTANCE, Spell, Spells, can_block_magic, chat_to, cooldown_at, now};
use crate::clothing::laces::{Fastening, Laces, Tied, adjust_laces};
use crate::combat::CombatRng;
use crate::health::{Health, MoveSpeedModifier, Stat};
use crate::human::HumanLook;
use crate::inventory::{CarriedBy, Inventory, NoDrop};
use crate::medical::name_of;
use crate::projectile::Shot;
use crate::zone::BodyZone;

/// `/datum/movespeed_modifier/magic_ties` `multiplicative_slowdown`, deciseconds per tile.
const MAGIC_TIES_SLOWDOWN: f32 = 0.5;
const SUMMON_SOUND: &str = "sound/effects/magic/summonitems_generic.ogg";
const RANDOM_SNEAKERS: &str = "/obj/item/clothing/shoes/sneakers/random";
/// `GLOB.cursed_animal_masks`: the mask, its `animal_type` and `curse_spawn_sound`.
// tg's frog and cow masks have no `animal_type` (a "[null] face"); they are named here.
const CURSED_MASKS: [(&str, &str, &str); 11] = [
    (
        "/obj/item/clothing/mask/animal/pig/cursed",
        "pig",
        "sound/effects/magic/pighead_curse.ogg",
    ),
    ("/obj/item/clothing/mask/animal/frog/cursed", "frog", ""),
    (
        "/obj/item/clothing/mask/animal/cowmask/cursed",
        "cow",
        "sound/effects/magic/cowhead_curse.ogg",
    ),
    (
        "/obj/item/clothing/mask/animal/horsehead/cursed",
        "horse",
        "sound/effects/magic/horsehead_curse.ogg",
    ),
    ("/obj/item/clothing/mask/animal/small/rat/cursed", "rat", ""),
    ("/obj/item/clothing/mask/animal/small/fox/cursed", "fox", ""),
    ("/obj/item/clothing/mask/animal/small/bee/cursed", "bee", ""),
    (
        "/obj/item/clothing/mask/animal/small/bear/cursed",
        "bear",
        "",
    ),
    ("/obj/item/clothing/mask/animal/small/bat/cursed", "bat", ""),
    (
        "/obj/item/clothing/mask/animal/small/raven/cursed",
        "raven",
        "",
    ),
    (
        "/obj/item/clothing/mask/animal/small/jackal/cursed",
        "jackal",
        "",
    ),
];
/// `FACTION_CULT`.
const FACTION_CULT: &str = "cult";
/// `mind_transfer`'s `unconscious_amount_caster`, `unconscious_amount_victim`.
const MINDSWAP_SLEEP_SECS: f32 = 40.0;
/// Spell Cards' `projectiles_per_fire`, `projectile_initial_spread_amount`.
const CARDS_PER_FIRE: u32 = 7;
const CARDS_SPREAD: f32 = 30.0;

/// A basic mob slowed by Untie Shoes (`/datum/movespeed_modifier/magic_ties`) until `until`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MagicTies {
    pub until: f64,
}

/// The spells cast here.
pub(super) fn handles(spell: Spell) -> bool {
    matches!(
        spell,
        Spell::UntieShoes
            | Spell::BarnyardCurse
            | Spell::AbyssalGaze
            | Spell::Dominate
            | Spell::FingerGuns
            | Spell::Terrorize
            | Spell::SpellCards
            | Spell::MindSwap
    )
}

/// `projectile_amount` of a projectile spell (1: one shot per cast).
pub fn projectile_amount(spell: Spell) -> u32 {
    match spell {
        Spell::FingerGuns => 3,
        Spell::SpellCards => 5,
        _ => 1,
    }
}

/// `untie_shoes/get_spell_title`.
pub fn untie_title(level: u8) -> &'static str {
    match level {
        2 => "Laceless ",
        3 => "Prankster's ",
        4 => "Sneakerly ",
        5 => "Clown's Own ",
        _ => "",
    }
}

/// `untie_shoes/level_spell`'s messages.
pub(super) fn untie_level_up(world: &mut World, mob: Entity, level: u8) {
    match level {
        2 => chat_to(
            world,
            mob,
            Span::Notice,
            "You will now summon laces on laceless shoes, such as jackboots.",
        ),
        3 => chat_to(
            world,
            mob,
            Span::Notice,
            "You will now summon shoes if your target has none.",
        ),
        4 => chat_to(
            world,
            mob,
            Span::BoldNotice,
            "Your invocations are now silent!",
        ),
        _ => {}
    }
}

/// `untie_shoes/after_cast`: `cooldown_time`, plus ten times it for a target out of sight
/// (another z-level or more than 7 tiles away).
pub(super) fn untie_cooldown(world: &World, mob: Entity, level: u8, at: TilePos) -> f64 {
    let cooldown = cooldown_at(Spell::UntieShoes.def(), level);
    let far = world
        .get::<TilePos>(mob)
        .and_then(|p| p.chebyshev(at))
        .is_none_or(|d| d > 7);
    if far { cooldown * 11.0 } else { cooldown }
}

/// `is_valid_target` of the spells here; `None` for the others.
pub(super) fn valid_target(
    world: &mut World,
    mob: Entity,
    spell: Spell,
    target: Entity,
) -> Option<bool> {
    let living = world.get::<Health>(target).is_some();
    let valid = match spell {
        // `pointed/projectile/is_valid_target`: anything.
        Spell::FingerGuns | Spell::SpellCards => true,
        // Their own `is_valid_target` without the parent's "not yourself".
        Spell::UntieShoes => living,
        // `iscarbon`.
        Spell::AbyssalGaze => world
            .get::<crate::medical::organs::OrganHost>(target)
            .is_some(),
        Spell::Dominate => dominatable(world, target),
        Spell::BarnyardCurse | Spell::Terrorize | Spell::MindSwap if target == mob => {
            chat_to(
                world,
                mob,
                Span::Warning,
                format!("You cannot cast {} on yourself!", spell.def().name),
            );
            false
        }
        Spell::BarnyardCurse => {
            world.get::<HumanLook>(target).is_some()
                && !world
                    .get::<Inventory>(target)
                    .and_then(|i| i.mask)
                    .and_then(|m| crate::construction::path_of(world, m))
                    .is_some_and(|p| CURSED_MASKS.iter().any(|(mask, ..)| *mask == p))
        }
        Spell::Terrorize => terrorizable(world, mob, target),
        Spell::MindSwap => swappable(world, mob, target),
        _ => return None,
    };
    Some(valid)
}

/// `cast` of the spells here. Always true: tg starts the cooldown whatever the cast did.
pub(super) fn cast(
    world: &mut World,
    mob: Entity,
    spell: Spell,
    level: u8,
    target: Entity,
    at: TilePos,
) -> bool {
    match spell {
        Spell::UntieShoes => untie_shoes(world, mob, target, level),
        Spell::BarnyardCurse => barnyard_curse(world, mob, target),
        Spell::AbyssalGaze => abyssal_gaze(world, mob, target),
        Spell::Dominate => dominate(world, mob, target),
        Spell::Terrorize => crate::afflictions::apply_terrified(world, target),
        Spell::FingerGuns => {
            fire(world, mob, BoltKind::MimeBullet, target, at, 0.0);
        }
        Spell::SpellCards => {
            // `spell_cards/ready_projectile`: the cards fanned out by a random share.
            let total = CARDS_SPREAD * 2.0;
            let adjusted = total - (CARDS_SPREAD / CARDS_PER_FIRE as f32) * 0.5;
            let one = adjusted / CARDS_PER_FIRE as f32;
            for i in 1..=CARDS_PER_FIRE {
                let spread = world.resource_mut::<CombatRng>().unit();
                let angle = i as f32 * one * spread - CARDS_SPREAD / 2.0;
                fire(world, mob, BoltKind::SpellCard, target, at, angle);
            }
        }
        Spell::MindSwap => mind_transfer(world, mob, target),
        _ => {}
    }
    true
}

/// `pointed/projectile/fire_projectile` of one projectile at `target`, `deviation` degrees off.
fn fire(
    world: &mut World,
    mob: Entity,
    kind: BoltKind,
    target: Entity,
    at: TilePos,
    deviation: f32,
) {
    // `if(!isturf(caster.loc))`.
    let Some(&from) = world.get::<TilePos>(mob) else {
        return;
    };
    let data = bolt_data(kind, 1);
    // `ready_projectile`: a magic projectile gets the spell's `antimagic_flags`.
    let antimagic = if kind == BoltKind::MimeBullet {
        0
    } else {
        MAGIC_RESISTANCE
    };
    crate::projectile::fire_with(
        world,
        Shot {
            data: &data,
            firer: mob,
            from,
            target: Some(target),
            target_pos: at,
            zone: BodyZone::Chest,
            hit_prone: false,
            pixel: [0, 0],
            deviation,
            fired_from: None,
        },
        MagicBolt {
            kind,
            antimagic,
            only_target: false,
        },
    );
}

// ---------------------------------------------------------------------------------------------
// Equipment helpers

/// `dropItemToGround` of what `mob` wears in `slot`: true when the slot is empty after it (a
/// `TRAIT_NODROP` item stays).
pub(super) fn drop_slot(world: &mut World, mob: Entity, slot: InventorySlot) -> bool {
    let Some(item) = world.get::<Inventory>(mob).and_then(|i| i.slot(slot)) else {
        return true;
    };
    if crate::inventory::no_drop(world, item) {
        return false;
    }
    let Some(pos) = crate::explosions::turf_of(world, mob) else {
        return false;
    };
    crate::inventory::unequip(world, mob, pos, slot);
    crate::inventory::put_down(world, item, pos);
    true
}

/// `equip_to_slot_if_possible(item, slot, qdel_on_fail = TRUE)`: false (and `item` gone) when it
/// does not fit.
pub(super) fn equip_or_delete(
    world: &mut World,
    mob: Entity,
    item: Entity,
    slot: InventorySlot,
) -> bool {
    let fits = world.get::<Inventory>(mob).cloned().is_some_and(|inv| {
        inv.slot(slot).is_none() && crate::inventory::can_equip(world, mob, &inv, item, slot)
    });
    let pos = world.get::<TilePos>(item).copied();
    if !fits {
        world.despawn(item);
    } else {
        world
            .entity_mut(item)
            .remove::<(TilePos, crate::storage::StoredIn)>()
            .insert(CarriedBy(mob));
        if let Some(mut inv) = world.get_mut::<Inventory>(mob) {
            *inv.slot_mut(slot) = Some(item);
        }
        crate::inventory::refresh_look(world, mob);
    }
    if let Some(pos) = pos {
        crate::construction::tile_changed(world, pos);
    }
    fits
}

// ---------------------------------------------------------------------------------------------
// Untie Shoes

/// `untie_shoes/cast`.
fn untie_shoes(world: &mut World, mob: Entity, target: Entity, level: u8) {
    if can_block_magic(world, target, Spell::UntieShoes.def().antimagic) {
        chat_to(world, mob, Span::Warning, "The spell had no effect!");
        return;
    }
    // `invocation_type = INVOCATION_NONE` from level 4.
    let silent = level >= 4;
    let name = name_of(world, target);
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return;
    };
    if world.get::<crate::mobs::BasicMob>(target).is_some() {
        tie_animal(world, target, 3.0 * f64::from(level));
        chat_to(
            world,
            mob,
            Span::Warning,
            format!("You tie {name} with weak, magic laces!"),
        );
        if silent {
            crate::balloon::balloon_alert(world, mob, target, "magically tied!");
        } else {
            crate::balloon::balloon_alert_to_viewers(world, target, "magically tied!", None, &[]);
        }
        play(world, pos, SUMMON_SOUND);
        return;
    }
    let worn = world.get::<Inventory>(target).and_then(|i| i.shoes);
    let shoes = match worn {
        Some(shoes) => shoes,
        None => {
            // `summons_shoes` from level 3.
            if level < 3 {
                chat_to(
                    world,
                    mob,
                    Span::Warning,
                    format!("{name} isn't wearing any shoes!"),
                );
                return;
            }
            let Some(shoes) = crate::construction::spawn_obj(world, RANDOM_SNEAKERS, pos) else {
                return;
            };
            if !equip_or_delete(world, target, shoes, InventorySlot::Shoes) {
                chat_to(
                    world,
                    mob,
                    Span::Warning,
                    format!("Couldn't equip shoes on {name}!"),
                );
                return;
            }
            if !silent {
                play(world, pos, SUMMON_SOUND);
            }
            shoes
        }
    };
    let laces = world
        .get::<Laces>(shoes)
        .copied()
        .or_else(|| crate::construction::path_of(world, shoes).and_then(|p| Laces::of_path(&p)));
    let Some(laces) = laces else {
        return;
    };
    world.entity_mut(shoes).insert(laces);
    match laces.tied {
        Tied::Tied if laces.fastening == Fastening::SlipOn => {
            // `bypass_tie_status` from level 2.
            if level >= 2 {
                chat_to(
                    world,
                    mob,
                    Span::Warning,
                    format!("You magically grant laces to {name}'s shoes!"),
                );
                crate::balloon::balloon_alert(world, mob, target, "laced!");
                if let Some(mut l) = world.get_mut::<Laces>(shoes) {
                    l.fastening = Fastening::Laced;
                }
                if !silent {
                    play(world, pos, SUMMON_SOUND);
                }
            } else {
                chat_to(
                    world,
                    mob,
                    Span::Warning,
                    format!("{name} is wearing laceless shoes!"),
                );
                crate::balloon::balloon_alert(world, mob, target, "laceless!");
            }
        }
        Tied::Tied => {
            chat_to(
                world,
                mob,
                Span::Warning,
                format!("You untie {name}'s shoes!"),
            );
            crate::balloon::balloon_alert(world, mob, target, "untied!");
            adjust_laces(world, shoes, Tied::Untied, None);
        }
        Tied::Untied => {
            chat_to(
                world,
                mob,
                Span::Warning,
                format!("You knot {name}'s laces!"),
            );
            crate::balloon::balloon_alert(world, mob, target, "knotted!");
            adjust_laces(world, shoes, Tied::Knotted, None);
        }
        Tied::Knotted => chat_to(
            world,
            mob,
            Span::Warning,
            format!("{name}'s laces are already knotted!"),
        ),
    }
}

fn add_speed(world: &mut World, mob: Entity, delta: f32) {
    let current = world.get::<MoveSpeedModifier>(mob).map_or(0.0, |m| m.0);
    world
        .entity_mut(mob)
        .insert(MoveSpeedModifier(current + delta));
}

/// `add_movespeed_modifier(magic_ties)` with its `TIMER_UNIQUE | TIMER_OVERRIDE` removal.
fn tie_animal(world: &mut World, mob: Entity, secs: f64) {
    let until = now(world) + secs;
    if let Some(mut ties) = world.get_mut::<MagicTies>(mob) {
        ties.until = until;
        return;
    }
    add_speed(world, mob, MAGIC_TIES_SLOWDOWN);
    world.entity_mut(mob).insert(MagicTies { until });
}

/// The magic ties come off when their time is up.
// Cost: per tick, the mobs tied (rare).
pub(super) fn tick(world: &mut World) {
    let t = now(world);
    let done: Vec<Entity> = world
        .query::<(Entity, &MagicTies)>()
        .iter(world)
        .filter(|(_, ties)| t >= ties.until)
        .map(|(e, _)| e)
        .collect();
    for mob in done {
        world.entity_mut(mob).remove::<MagicTies>();
        add_speed(world, mob, -MAGIC_TIES_SLOWDOWN);
    }
}

// ---------------------------------------------------------------------------------------------
// Curse of the Barnyard, Abyssal Gaze, Dominate, Terrorize

/// `barnyardcurse/cast`.
fn barnyard_curse(world: &mut World, mob: Entity, target: Entity) {
    let name = name_of(world, target);
    if can_block_magic(world, target, Spell::BarnyardCurse.def().antimagic) {
        crate::medical::visible(
            world,
            target,
            "Your face starts burning up, but the flames are repulsed by your anti-magic \
             protection!",
            &format!(
                "{name}'s face bursts into flames, which instantly burst outward, leaving them \
                 unharmed!"
            ),
            Span::Danger,
        );
        chat_to(world, mob, Span::Warning, "The spell had no effect!");
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return;
    };
    let i = world
        .resource_mut::<CombatRng>()
        .range(0, CURSED_MASKS.len() as u32 - 1) as usize;
    let (path, animal, sound) = CURSED_MASKS[i];
    let Some(mask) = crate::construction::spawn_obj(world, path, pos) else {
        return;
    };
    // The mask's `make_cursed` in `Initialize`.
    world
        .entity_mut(mask)
        .insert((NoDrop, Name::new(format!("{animal} face"))));
    if !sound.is_empty() {
        play(world, pos, sound);
    }
    crate::medical::visible_userdanger(
        world,
        target,
        &format!(
            "Your face burns up, and shortly after the fire you realise you have the face of a \
             {animal}!"
        ),
        &format!("{name}'s face bursts into flames, and a barnyard animal's head takes its place!"),
        Span::Danger,
    );
    // "Can't drop? Nuke it".
    if !drop_slot(world, target, InventorySlot::Mask)
        && let Some(old) = world.get::<Inventory>(target).and_then(|i| i.mask)
    {
        if let Some(mut inv) = world.get_mut::<Inventory>(target) {
            inv.mask = None;
        }
        world.despawn(old);
    }
    equip_or_delete(world, target, mask, InventorySlot::Mask);
    crate::vision::flash_act(world, target, 1, false, false, 2.5);
}

/// `abyssal_gaze/cast`.
fn abyssal_gaze(world: &mut World, mob: Entity, target: Entity) {
    if can_block_magic(world, target, Spell::AbyssalGaze.def().antimagic) {
        chat_to(world, mob, Span::Warning, "The spell had no effect!");
        chat_to(
            world,
            target,
            Span::Warning,
            "You feel a freezing darkness closing in on you, but it rapidly dissipates.",
        );
        return;
    }
    chat_to(
        world,
        target,
        Span::UserDanger,
        "A freezing darkness surrounds you...",
    );
    let (target_pos, mob_pos) = (
        crate::explosions::turf_of(world, target),
        crate::explosions::turf_of(world, mob),
    );
    crate::hallucination::play_local(
        world,
        target,
        target_pos,
        "sound/effects/hallucinations/i_see_you1.ogg",
        50.0,
        true,
    );
    crate::hallucination::play_local(world, mob, mob_pos, "sound/effects/ghost2.ogg", 50.0, true);
    crate::vision::adjust_temp_blindness(world, target, 4.0);
    // `amount_to_cool`: the core of a human, the skin of any carbon (`min_temp = 0`).
    let human = world.get::<HumanLook>(target).is_some();
    if let Some(mut resp) = world.get_mut::<crate::breath::Respiration>(target) {
        if human {
            resp.coretemperature = (resp.coretemperature - 200.0).max(0.0);
        }
        resp.bodytemperature = (resp.bodytemperature - 200.0).max(0.0);
    }
}

/// `dominate/is_valid_target`: a mindless, living, organic basic mob not of the cult nor holy.
fn dominatable(world: &World, target: Entity) -> bool {
    let organic = world
        .get::<crate::mobs::BasicMob>(target)
        .is_some_and(|b| b.def.sentience_type == ss13_mapload::mobs::SENTIENCE_ORGANIC);
    let mindless = !super::has_mind(world, target);
    let cult = world
        .get::<crate::mobs::Faction>(target)
        .is_some_and(|f| f.0.iter().any(|x| x == FACTION_CULT));
    organic
        && mindless
        && world.get::<Stat>(target).is_some_and(|s| *s != Stat::Dead)
        && !cult
        && !can_block_magic(world, target, super::MAGIC_RESISTANCE_HOLY)
}

/// `dominate/cast`.
fn dominate(world: &mut World, mob: Entity, target: Entity) {
    if can_block_magic(world, target, Spell::Dominate.def().antimagic) {
        chat_to(
            world,
            target,
            Span::Warning,
            "Your feel someone attempting to subject your mind to terrible machinations!",
        );
        let name = name_of(world, target);
        chat_to(
            world,
            mob,
            Span::Warning,
            format!("{name} resists your domination!"),
        );
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return;
    };
    // `add_atom_colour("#990000", FIXED_COLOUR_PRIORITY)`.
    if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(target) {
        look.color = Some([0x99, 0x00, 0x00, 0xff]);
    }
    let mut faction = world
        .get::<crate::mobs::Faction>(target)
        .cloned()
        .unwrap_or_else(|| crate::mobs::Faction(vec![crate::mobs::Faction::NEUTRAL.to_owned()]));
    faction.0.push(FACTION_CULT.to_owned());
    world.entity_mut(target).insert(faction);
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, "sound/effects/ghost.ogg", 100.0, true),
    );
    // `/obj/effect/temp_visual/cult/sac` (`duration = 10`).
    crate::effects::temp_visual::spawn(
        world,
        pos,
        crate::effects::temp_visual::Visual {
            dir: Some(ss13_shared::Dir::South),
            ..crate::effects::temp_visual::Visual::new("icons/effects/cult.dmi", "sacconsume", 1.0)
        },
    );
}

/// `terrorize/is_valid_target`: a human in the dark (`check_lumcount_above(0.2)` of the open
/// turfs in `range(1)`: no more lit than unlit).
fn terrorizable(world: &mut World, mob: Entity, target: Entity) -> bool {
    if world.get::<HumanLook>(target).is_none() {
        crate::balloon::balloon_alert(world, mob, target, "cannot be terrorized!");
        return false;
    }
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return false;
    };
    let (mut lit, mut unlit) = (0u32, 0u32);
    for dx in -1..=1 {
        for dy in -1..=1 {
            let p = TilePos::new(pos.x + dx, pos.y + dy, pos.z);
            let open = crate::construction::turf_at(world, p)
                .and_then(|t| crate::construction::path_of(world, t))
                .is_some_and(|path| is_under(&path, "/turf/open"));
            if !open {
                continue;
            }
            if crate::antag::nightmare::is_lit(crate::botany::lumcount(world, p), 0.2) {
                lit += 1;
            } else {
                unlit += 1;
            }
        }
    }
    if lit > unlit {
        crate::balloon::balloon_alert(world, mob, target, "must be in the dark!");
        return false;
    }
    true
}

// ---------------------------------------------------------------------------------------------
// Mind Swap

/// `mind_transfer`'s `blacklisted_mobs`.
const MINDSWAP_BLACKLIST: [&str; 4] = [
    "/mob/living/basic/demon/slaughter",
    "/mob/living/brain",
    "/mob/living/silicon/pai",
    "/mob/living/simple_animal/hostile/megafauna",
];

/// `mind_transfer/is_valid_target`.
fn swappable(world: &mut World, mob: Entity, target: Entity) -> bool {
    let warn = |world: &mut World, text: String| {
        chat_to(world, mob, Span::Warning, text);
        false
    };
    if world.get::<Health>(target).is_none() {
        return warn(world, "You can only swap minds with living beings!".into());
    }
    let path = crate::construction::path_of(world, target).unwrap_or_default();
    if world
        .get::<crate::medical::brainmob::BrainMob>(target)
        .is_some()
        || MINDSWAP_BLACKLIST.iter().any(|p| is_under(&path, p))
    {
        let i = world.resource_mut::<CombatRng>().range(0, 3) as usize;
        let what = ["powerful", "strange", "arcane", "obscene"][i];
        return warn(world, format!("This creature is too {what} to control!"));
    }
    if world
        .get::<crate::mobs::guardian::Guardian>(target)
        .is_some_and(|g| g.summoner == Some(mob))
    {
        return warn(
            world,
            "Swapping minds with your own guardian would just put you back into your own head!"
                .into(),
        );
    }
    if world.get::<Stat>(target) == Some(&Stat::Dead) {
        return warn(world, "You don't particularly want to be dead!".into());
    }
    if !super::has_mind(world, target) {
        return warn(
            world,
            "They don't appear to have a mind to swap into!".into(),
        );
    }
    // `target_requires_key`: a player in the body (not a ghost that left it).
    if world.get::<crate::server::PlayerMob>(target).is_none() {
        return warn(
            world,
            "They appear to be catatonic! Not even magic can affect their vacant mind.".into(),
        );
    }
    true
}

/// `mind_transfer/cast` -> `swap_minds`.
fn mind_transfer(world: &mut World, mob: Entity, target: Entity) {
    let to_swap = world
        .get::<crate::mobs::guardian::Guardian>(target)
        .and_then(|g| g.summoner)
        .unwrap_or(target);
    let resists = can_block_magic(world, to_swap, Spell::MindSwap.def().antimagic)
        || world
            .get::<crate::antag::wizard::server::Wizard>(to_swap)
            .is_some()
        || world
            .get::<crate::antag::cult::server::Cultist>(to_swap)
            .is_some()
        || world
            .get::<crate::antag::changeling::server::Changeling>(to_swap)
            .is_some()
        || world
            .get::<crate::antag::revolution::server::Revolutionary>(to_swap)
            .is_some()
        || !super::has_mind(world, to_swap);
    if resists {
        chat_to(
            world,
            mob,
            Span::Warning,
            "Their mind is resisting your spell!",
        );
        return;
    }
    swap_minds(world, mob, to_swap);
    for body in [mob, to_swap] {
        crate::status_effects::apply(
            world,
            body,
            crate::status_effects::Incap::Unconscious,
            MINDSWAP_SLEEP_SECS,
        );
        // `SEND_SOUND`: only the two hear it.
        crate::hallucination::play_local(
            world,
            body,
            None,
            "sound/effects/magic/mandswap.ogg",
            100.0,
            false,
        );
    }
}

/// `caster_mind.transfer_to(to_swap)`, `to_swap_mind.transfer_to(caster)`: the minds' data, the
/// players and the mind-bound spells trade bodies.
pub fn swap_minds(world: &mut World, a: Entity, b: Entity) {
    // The aim and the touch hands belong to the bodies left behind.
    for body in [a, b] {
        if world
            .get::<Spells>(body)
            .is_some_and(|s| s.aiming.is_some())
        {
            super::set_aim(world, body, None);
        }
        let hands: Vec<Entity> = world
            .get::<Spells>(body)
            .map(|s| s.known.iter().filter_map(|k| k.hand).collect())
            .unwrap_or_default();
        for hand in hands {
            super::effects::remove_hand(world, body, hand);
        }
    }
    let stand_in = world.spawn_empty().id();
    crate::mind::transfer(world, b, stand_in);
    crate::mind::transfer(world, a, b);
    crate::mind::transfer(world, stand_in, a);
    if world.get_entity(stand_in).is_ok() {
        world.despawn(stand_in);
    }
    crate::events::wizard::swap_minds(world, a, b);
    let spells_a = world.entity_mut(a).take::<Spells>();
    let spells_b = world.entity_mut(b).take::<Spells>();
    if let Some(spells) = spells_a {
        world.entity_mut(b).insert(spells);
    }
    if let Some(spells) = spells_b {
        world.entity_mut(a).insert(spells);
    }
    super::refresh(world, a);
    super::refresh(world, b);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untie_shoes_titles_and_far_cooldown() {
        assert_eq!(untie_title(1), "");
        assert_eq!(untie_title(4), "Sneakerly ");
        let mut world = World::new();
        let mob = world.spawn(TilePos::new(0, 0, 1)).id();
        let near = untie_cooldown(&world, mob, 1, TilePos::new(7, 0, 1));
        assert!((near - 3.0).abs() < 1e-9);
        let far = untie_cooldown(&world, mob, 1, TilePos::new(8, 0, 1));
        assert!((far - 33.0).abs() < 1e-9);
        let other_z = untie_cooldown(&world, mob, 1, TilePos::new(0, 0, 2));
        assert!((other_z - 33.0).abs() < 1e-9);
    }

    #[test]
    fn projectile_spells_have_their_charges() {
        assert_eq!(projectile_amount(Spell::FingerGuns), 3);
        assert_eq!(projectile_amount(Spell::SpellCards), 5);
        assert_eq!(projectile_amount(Spell::Fireball), 1);
        assert!(handles(Spell::MindSwap) && !handles(Spell::Fireball));
    }
}
