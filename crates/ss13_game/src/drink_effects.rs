//! BandaStation's drinks (server): the `on_mob_life` and `on_mob_(end_)metabolize` of the fork's
//! reagents (`modular_bandastation/objects/code/items/consumables/drinks.dm`).
//!
//! `crate::chem` hands over what metabolized each `SSmobs` tick with its `metabolization_ratio`:
//! - Soundhand plays the air guitar, Black Blood chants, Communism On The Beach and Chifir shout
//!   their slogans, Horse Neck neighs when it starts;
//! - Vampiro above 20 units flashes the drinker's eyes;
//! - Green Fairy, Rainbow Sky and Chifir drug; Rainbow Sky heals brute and burn and hallucinates;
//! - slime tea chills a non-jellyperson; Robbusto speeds up, shortens stuns, rests the stamina,
//!   jitters and hurts the heart; Chifir tires and jitters; Vortex blinks its drinker.

use bevy::prelude::*;
use ss13_reagents::Chemistry;
use ss13_reagents::metabolism::Metabolized;
use ss13_shared::TilePos;
use ss13_shared::chat::Span;

use crate::chem::{blood_amount, name_of, tell_mob, visible};
use crate::drugs::{emote, pick, prob, rand};
use crate::health::DamageType;
use crate::medical::liver::force_say;
use crate::medical::organs::{self, Slot};
use crate::status_effects::{self, Timed};

pub const SOUNDHAND: &str = "/datum/reagent/consumable/ethanol/soundhand";
pub const BLACK_BLOOD: &str = "/datum/reagent/consumable/ethanol/black_blood";
pub const HORSE_NECK: &str = "/datum/reagent/consumable/ethanol/horse_neck";
pub const VAMPIRO: &str = "/datum/reagent/consumable/ethanol/vampiro";
pub const GREEN_FAIRY: &str = "/datum/reagent/consumable/ethanol/green_fairy";
pub const RAINBOW_SKY: &str = "/datum/reagent/consumable/ethanol/rainbow_sky";
pub const COMMUNISM_BEACH: &str = "/datum/reagent/consumable/ethanol/communism_beach";
pub const SLIMETEA: &str = "/datum/reagent/consumable/slimetea";
pub const ROBBUSTO: &str = "/datum/reagent/consumable/robbusto";
pub const VORTEX: &str = "/datum/reagent/consumable/vortex";
pub const CHIFIR: &str = "/datum/reagent/consumable/chifir";

/// `/datum/movespeed_modifier/reagent/robbusto`, deciseconds a tile.
pub const ROBBUSTO_SPEED: f32 = -0.15;
const ROBBUSTO_SPEED_ID: &str = "/datum/movespeed_modifier/reagent/robbusto";

/// The drinks with an `on_mob_metabolize`.
const STARTS: [&str; 2] = [HORSE_NECK, ROBBUSTO];

/// The drinks whose `on_mob_metabolize` ran on this mob: their `on_mob_end_metabolize` comes
/// when they leave the blood. `crate::chem` keeps metabolizing a mob with it.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct DrinksActive(pub Vec<&'static str>);

/// `crate::chem` hands over the reagents metabolized this tick.
// Cost: every 2 s per mob with reagents, one match per metabolized reagent.
pub fn metabolized(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    list: &[Metabolized],
    secs: f32,
) {
    starts(world, chem, mob, list);
    for m in list {
        life(world, mob, chem.def(m.id).path.as_str(), m, secs);
    }
    ends(world, mob);
}

/// `on_mob_metabolize` of the drinks that just started.
fn starts(world: &mut World, chem: &Chemistry, mob: Entity, list: &[Metabolized]) {
    for m in list {
        let path = chem.def(m.id).path.as_str();
        if let Some(&start) = STARTS.iter().find(|p| **p == path)
            && world
                .get::<DrinksActive>(mob)
                .is_none_or(|a| !a.0.contains(&start))
        {
            let mut active = world.get::<DrinksActive>(mob).cloned().unwrap_or_default();
            active.0.push(start);
            world.entity_mut(mob).insert(active);
            on_metabolize(world, mob, start);
        }
    }
}

/// `on_mob_end_metabolize` of the drinks gone from the blood.
fn ends(world: &mut World, mob: Entity) {
    let Some(active) = world.get::<DrinksActive>(mob).cloned() else {
        return;
    };
    let (gone, left): (Vec<&'static str>, Vec<&'static str>) = active
        .0
        .into_iter()
        .partition(|p| blood_amount(world, mob, p) <= 0.0);
    if gone.is_empty() {
        return;
    }
    if left.is_empty() {
        world.entity_mut(mob).remove::<DrinksActive>();
    } else {
        world.entity_mut(mob).insert(DrinksActive(left));
    }
    for path in gone {
        if path == ROBBUSTO {
            crate::drugs::set_speed_mod(world, mob, ROBBUSTO_SPEED_ID, None);
        }
    }
}

fn on_metabolize(world: &mut World, mob: Entity, path: &'static str) {
    match path {
        HORSE_NECK => {
            if world
                .get_resource_or_init::<crate::combat::CombatRng>()
                .chance(50.0)
            {
                let line = pick(
                    world,
                    &[
                        "NEEIIGGGHHHH!",
                        "NEEEIIIIGHH!",
                        "NEIIIGGHH!",
                        "HAAWWWWW!",
                        "HAAAWWW!",
                    ],
                );
                force_say(world, mob, line);
            }
        }
        ROBBUSTO => {
            crate::drugs::set_speed_mod(world, mob, ROBBUSTO_SPEED_ID, Some(ROBBUSTO_SPEED));
        }
        _ => {}
    }
}

fn say_some(world: &mut World, mob: Entity, percent: f32, secs: f32, lines: &[&str]) {
    if prob(world, percent, secs) {
        let line = pick(world, lines);
        force_say(world, mob, line);
    }
}

/// `set_drugginess(secs)`.
fn drug(world: &mut World, mob: Entity, secs: f32) {
    status_effects::set_timed(world, mob, Timed::Drugginess, secs, false);
}

/// `istype(dna.species, /datum/species/jelly)`.
fn jellyperson(world: &World, mob: Entity) -> bool {
    use crate::species::SpeciesId;
    matches!(
        crate::species::species_of(world, mob),
        SpeciesId::Jelly | SpeciesId::Slime | SpeciesId::Luminescent | SpeciesId::Stargazer
    )
}

fn life(world: &mut World, mob: Entity, path: &str, m: &Metabolized, secs: f32) {
    let r = m.ratio;
    match path {
        SOUNDHAND => {
            if prob(world, 10.0, secs) {
                emote(world, mob, &["airguitar"]);
            }
        }
        BLACK_BLOOD => say_some(
            world,
            mob,
            5.0,
            secs,
            &[
                "Fuu ma'jin!",
                "Sas'so c'arta forbici!",
                "Ta'gh fara'qha fel d'amar det!",
                "Kla'atu barada nikt'o!",
                "Fel'th Dol Ab'orod!",
                "In'totum Lig'abis!",
                "Ethra p'ni dedol!",
                "Ditans Gut'ura Inpulsa!",
                "O bidai nabora se'sma!",
            ],
        ),
        VAMPIRO => {
            if m.held > 20.0 && prob(world, 50.0, secs) {
                let text = format!("Глаза {} ослепительно вспыхивают!", name_of(world, mob));
                visible(world, mob, &text, &text, Span::Warning);
            }
        }
        GREEN_FAIRY => drug(world, mob, 20.0 * r * secs),
        RAINBOW_SKY => {
            heal(world, mob, DamageType::Brute, r * secs);
            heal(world, mob, DamageType::Burn, r * secs);
            drug(world, mob, 30.0 * r * secs);
            crate::hallucination::adjust_hallucinations(world, mob, 10.0 * r * secs);
        }
        COMMUNISM_BEACH => say_some(
            world,
            mob,
            5.0,
            secs,
            &[
                "За СССП!",
                "Равенство для всех!",
                "Революция вперед!",
                "К черту власть капитализма!",
            ],
        ),
        SLIMETEA => {
            if prob(world, 5.0, secs) && !jellyperson(world, mob) {
                if let Some(mut resp) = world.get_mut::<crate::breath::Respiration>(mob) {
                    resp.bodytemperature -= 2.0 * f64::from(secs);
                }
                let line = pick(
                    world,
                    &[
                        "Вы чувствуете себя склизским",
                        "Вы прилипаете ко всему",
                        "Вы слышите как что-то хлюпает в вашем ботинке",
                    ],
                );
                tell_mob(world, mob, Span::Notice, line);
            }
        }
        ROBBUSTO => {
            let high = pick(
                world,
                &["Вы чувствуете себя бодрее", "Вы должны быть быстрее!"],
            );
            if prob(world, 2.5, secs) {
                tell_mob(world, mob, Span::Notice, high);
            }
            crate::mood::add_event(world, mob, "tweaking", &crate::drugs::STIMULANT_MEDIUM);
            // `-10` deciseconds of each.
            if let Some(mut effects) = status_effects::effects_mut(world, mob) {
                effects.adjust_all_immobility(-(r * secs));
            }
            status_effects::adjust_stamina(world, mob, -r * secs);
            status_effects::set_timed(world, mob, Timed::Jitter, 4.0 * r * secs, true);
            let heart = rand(world, 1, 3) as f32;
            organs::adjust_organ_loss(world, mob, Slot::Heart, heart * r * secs / 5.0);
            if prob(world, 2.5, secs) {
                emote(world, mob, &["twitch", "shiver"]);
            }
        }
        VORTEX => {
            if prob(world, 5.0, secs)
                && let Some(&pos) = world.get::<TilePos>(mob)
            {
                let precision = rand(world, 2, 3) as i32;
                crate::teleport::do_teleport(
                    world,
                    mob,
                    pos,
                    crate::teleport::Tele {
                        precision,
                        channel: crate::teleport::Channel::Bluespace,
                        ..default()
                    },
                );
            }
        }
        CHIFIR => {
            drug(world, mob, 10.0 * r * secs);
            say_some(
                world,
                mob,
                10.0,
                secs,
                &[
                    "Эх, раз, ещё раз, ещё много-много раз!",
                    "Марсианский централ, ветер северный!",
                    "Мурка, ты мой мурёночек…",
                    "За решёткой мостика не видать...",
                ],
            );
            status_effects::adjust_stamina(world, mob, 2.0 * r * secs);
            status_effects::set_timed(world, mob, Timed::Jitter, 4.0 * r * secs, true);
        }
        _ => {}
    }
}

/// `adjust_brute_loss(-amount)` / `adjust_fire_loss(-amount)`.
fn heal(world: &mut World, mob: Entity, kind: DamageType, amount: f32) {
    if amount > 0.0 {
        crate::mobs::defense::hurt(world, mob, kind, -amount, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(path: &str) -> ss13_reagents::ReagentDef {
        ss13_reagents::ReagentDef {
            path: path.into(),
            name: "Robbusto".into(),
            description: String::new(),
            color: "#4e361b".into(),
            taste_description: String::new(),
            taste_mult: 1.0,
            metabolization_rate: 0.4,
            overdose_threshold: 0.0,
            ph: 7.0,
            specific_heat: 200.0,
            chemical_flags: 0,
            purity: 1.0,
            creation_purity: 1.0,
            inverse_chem: None,
            inverse_chem_val: 0.25,
            purge_multiplier: 1.0,
            toxpwr: 0.0,
            health_required: 0.0,
            liver_tolerance_multiplier: 1.0,
            liver_damage_multiplier: 1.0,
            silent_toxin: false,
            boozepwr: 0.0,
            brute_heal: 0.0,
            nutriment_factor: 1.0,
            penetrates_skin: 4,
            default_container: String::new(),
            addiction_types: Vec::new(),
        }
    }

    #[test]
    fn robbusto_speeds_up_until_it_leaves_the_blood() {
        use std::sync::Arc;
        let chem = Chemistry::new(ss13_reagents::ChemData {
            reagents: vec![def(ROBBUSTO)],
            ..Default::default()
        });
        let mut world = World::new();
        world.init_resource::<Time>();
        world.insert_resource(crate::chem::Chem(Arc::new(chem.clone())));
        let mut blood = crate::chem::mob_holder();
        blood.add_reagent(&chem, 0, 5.0, 310.0, None, None, true, false);
        let mob = world
            .spawn((
                crate::chem::MobReagents {
                    blood,
                    stomach: crate::chem::mob_holder(),
                    drunk: 0.0,
                },
                crate::health::MoveSpeedModifier(0.0),
            ))
            .id();
        let m = Metabolized {
            id: 0,
            volume: 0.8,
            ratio: 1.0,
            overdosed: false,
            overdose_started: false,
            current_cycle: 1,
            creation_purity: 1.0,
            held: 5.0,
        };
        // `life` is random; the start and the end are not.
        starts(&mut world, &chem, mob, std::slice::from_ref(&m));
        starts(&mut world, &chem, mob, &[m]);
        ends(&mut world, mob);
        assert_eq!(world.get::<DrinksActive>(mob).unwrap().0, vec![ROBBUSTO]);
        let speed = |world: &World| {
            world
                .get::<crate::health::MoveSpeedModifier>(mob)
                .unwrap()
                .0
        };
        // Added once, however many ticks it metabolizes.
        assert_eq!(speed(&world), ROBBUSTO_SPEED);
        world
            .get_mut::<crate::chem::MobReagents>(mob)
            .unwrap()
            .blood = crate::chem::mob_holder();
        ends(&mut world, mob);
        assert!(world.get::<DrinksActive>(mob).is_none());
        assert_eq!(speed(&world), 0.0);
    }
}
