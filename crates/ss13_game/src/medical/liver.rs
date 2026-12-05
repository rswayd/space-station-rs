//! The liver beyond its organ part (`super::organs`) and the metabolism it runs
//! (`crate::chem`, `ss13_reagents::metabolism`), after tg `liver/_liver.dm` and the reagents,
//! foods and items that read its job traits (`liver_traits`, [`crate::jobs::LiverTraits`]):
//!
//! - drinking hurts the liver by its type's `alcohol_tolerance` (halved for the Alcoholic's
//!   `TRAIT_HEAVY_DRINKER`, [`alcohol_liver_factor`]);
//! - a failing liver yellows the eyes on examine ([`owner_examine_lines`]); an entrails reader
//!   or a ghost reads the job off a liver ([`examine_lines`]); a clown's liver honks like a
//!   bike horn;
//! - security: sprinkles, Quadruple and Quintuple Sec heal, Beepsky Smash does not haunt (it
//!   haunts everyone else with a phantom secbot and, overdosed, a fear of security), donuts are
//!   loved; the cook: garlic heals; the bartender: the Bartender's Handshake heals (it disgusts
//!   everyone else); the clown: banana juice and the Banana Honk heal, bananas are loved; medical
//!   staff: Doctor's Delight does not drain them and an apple to the face hurts them; the
//!   engineer: a screwdriver halts radiation and heals the irradiated; assistants: pump-up,
//!   maintenance drugs and Grey Bull give the maintenance high and last longer; the coroner:
//!   pickle juice heals, pickles are loved (formaldehyde is `ss13_reagents::metabolism`'s);
//!   heads of staff and the pretenders: royal carpet makes them feel it; scientists: the Ballmer
//!   peak and an apple to the head give an insight; a human AI: welding fuel, acid
//!   (`crate::janitor`) and nanomachines (`super::diseases`) leave it be.
// shortcut: no `nearby_fake_item`/`stray_bullet` hallucinations of an officer's Beepsky Smash
// and no Syndol delusions (neither hallucination is ported), no `do_alert_animation` flick of
// the apple insight (no atom has it); Ice Grave, the royal sabrage bonus and the sabre's bane on
// assistants belong to drinks and weapons that are not ported.

use bevy::prelude::*;
use ss13_net::server::IntentReceived;
use ss13_reagents::Chemistry;
use ss13_reagents::metabolism::{Metabolized, REM};
use ss13_shared::chat::Span;
use ss13_shared::protocol::ClientIntent;

use super::organs::{self, Organ, Slot};
use crate::chem::{MobReagents, blood_amount};
use crate::combat::CombatRng;
use crate::examine::Line;
use crate::health::DamageType;
use crate::jobs::{LiverTraits, liver_has_trait};
use crate::obj_damage::is_under;
use crate::status_effects::{self, Timed};

/// The job traits of `/obj/item/organ/liver` (`liver_traits`).
pub const LAW_ENFORCEMENT_METABOLISM: &str = "law_enforcement_metabolism";
pub const CULINARY_METABOLISM: &str = "culinary_metabolism";
pub const BARTENDER_METABOLISM: &str = "bartender_metabolism";
pub const COMEDY_METABOLISM: &str = "comedy_metabolism";
pub const MEDICAL_METABOLISM: &str = "medical_metabolism";
pub const ENGINEER_METABOLISM: &str = "engineer_metabolism";
pub const ROYAL_METABOLISM: &str = "royal_metabolism";
pub const PRETENDER_ROYAL_METABOLISM: &str = "pretender_royal_metabolism";
pub const SCIENTIST_LIVER: &str = "ballmer_scientist";
pub const MAINTENANCE_METABOLISM: &str = "maintenance_metabolism";
pub const CORONER_METABOLISM: &str = ss13_reagents::metabolism::CORONER_METABOLISM;
pub const HUMAN_AI_METABOLISM: &str = "human_ai_metabolism";

/// `ALCOHOL_RATE`: the default `alcohol_tolerance`.
const ALCOHOL_RATE: f32 = ss13_reagents::metabolism::ALCOHOL_RATE;
/// `LIVER_FAILURE_STAGE_SECONDS`.
const STAGE: f32 = 60.0;

const SPRINKLES: &str = "/datum/reagent/consumable/sprinkles";
const BANANA_JUICE: &str = "/datum/reagent/consumable/banana";
const BANANAHONK: &str = "/datum/reagent/consumable/ethanol/bananahonk";
const QUADRUPLE_SEC: &str = "/datum/reagent/consumable/ethanol/quadruple_sec";
const QUINTUPLE_SEC: &str = "/datum/reagent/consumable/ethanol/quintuple_sec";
const HANDSHAKE: &str = "/datum/reagent/consumable/ethanol/bartenders_handshake";
const PICKLE_JUICE: &str = "/datum/reagent/consumable/pickle";
const DOCTOR_DELIGHT: &str = "/datum/reagent/consumable/doctor_delight";
const GARLIC: &str = "/datum/reagent/consumable/garlic";
const ROYAL_CARPET: &str = "/datum/reagent/carpet/royal";
const FUEL: &str = "/datum/reagent/fuel";
const GREY_BULL: &str = "/datum/reagent/consumable/grey_bull";
const MAINT_DRUGS: &str = "/datum/reagent/drug/maint";
const BEEPSKY_SMASH: &str = "/datum/reagent/consumable/ethanol/beepsky_smash";
const SCREWDRIVER: &str = "/datum/reagent/consumable/ethanol/screwdrivercocktail";

const DONUT: &str = "/obj/item/food/donut";
const PICKLE: &str = "/obj/item/food/pickle";
const BANANA: &str = "/obj/item/food/grown/banana";
const APPLE: &str = "/obj/item/food/grown/apple";
const BIKEHORN: &str = "sound/items/bikehorn.ogg";
const CHIME: &str = "sound/machines/chime.ogg";

/// `/datum/mood_event/maintenance_high`.
const MAINTENANCE_HIGH: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "maintenance_high",
    description: "Я на вершине мира, детка! Тайдим весь мир!",
    mood_change: 6.0,
    timeout: 120.0,
    hidden: false,
};

/// `steve.json` `ballmer_good_msg`.
const BALLMER_GOOD: [&str; 5] = [
    "Послушайте меня. Что если, и это всего лишь теория - мы сделаем РнД управляемым с наших ПДА?",
    "Господа, что если мы сделаем блюспейс проводку, чтобы мыши больше не могли перегрызать провода?",
    "Не знаю как вы, господа, но я считаю что разделение карт и ПДА - пиздец как не удобно. Что если мы просто объединим их? Тогда их будет труднее украсть.",
    "Я думаю, что нам следует создать свой git репозиторий под лицензией AGPLv3 для наших исследований, чтобы мы могли свободно делиться ими с другими станциями.",
    "Какого хуя мы не превратим всю обувь в галоши? У нас есть технология.",
];
/// `steve.json` `ballmer_windows_me_msg`.
const BALLMER_WINDOWS_ME: [&str; 9] = [
    "Кто продолжает коммитить в мастер?",
    "Лучшая идея на свете: Утилизационные трубы вместо коридоров.",
    "Кто сожрал все пончики?",
    "Господа, радикальная идея: H.O.N.K. мехи, но без бананиума.",
    "Мы ведь локализируем наши технологии на отдельной ветке? Что если мы объединим её с мастером? Тогда у нас не будет разделения кодовой базы.",
    "Мы должны хранить банковские записи в веб-масштабируемом хранилище данных, таком как /dev/null.",
    "Что если, мы будем использовать язык написанный за неделю на салфетке, для всех наших серверов?",
    "Бля, а что если, мы... ну это... в каждый ПДА поставим веб-сервер с автозапуском, с стандартными админ-паролями?",
    "Вы когда-нибудь задумывались, поддерживает ли /dev/null шардинг?",
];
/// `BALLMER_PEAK_LOW_END`, `BALLMER_PEAK_HIGH_END`, `BALLMER_PEAK_WINDOWS_ME`.
const BALLMER_PEAK_LOW_END: f32 = 12.9;
const BALLMER_PEAK_HIGH_END: f32 = 13.8;
const BALLMER_PEAK_WINDOWS_ME: f32 = 26.0;
/// `royal/on_mob_life`'s lines.
const ROYAL_LINES: [&str; 3] = [
    "Peasants..",
    "This carpet is worth more than your contracts!",
    "I could fire you at any time...",
];

const BONE_LIVER: &str = "/obj/item/organ/liver/bone";
const PLASMAMAN_LIVER: &str = "/obj/item/organ/liver/bone/plasmaman";
const SNAIL_LIVER: &str = "/obj/item/organ/liver/snail";
const POD_LIVER: &str = "/obj/item/organ/liver/pod";
const GOLEM_LIVER: &str = "/obj/item/organ/liver/golem";
const HIGADRITE: &str = "/datum/reagent/medicine/higadrite";
const BONE_HURTING_JUICE: &str = "/datum/reagent/toxin/bonehurtingjuice";
const SALT: &str = "/datum/reagent/consumable/salt";
const GUNPOWDER: &str = "/datum/reagent/gunpowder";
const PLANTBGONE: &str = "/datum/reagent/toxin/plantbgone";
const CONSUMABLE: &str = "/datum/reagent/consumable";
const MINERAL: &str = "/datum/reagent/consumable/nutriment/mineral";
const SEAR: &str = "sound/items/weapons/sear.ogg";
const DESECRATION: [&str; 3] = [
    "sound/effects/desecration/desecration-01.ogg",
    "sound/effects/desecration/desecration-02.ogg",
    "sound/effects/desecration/desecration-03.ogg",
];

/// On a mob drinking Beepsky Smash without an officer's liver: the phantom secbot trauma it
/// was given (`beepsky_hallucination`), taken away when the drink is gone.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeepskySmashed;

/// A liver type's `alcohol_tolerance`.
pub fn alcohol_tolerance(path: &str) -> f32 {
    const TABLE: [(&str, f32); 9] = [
        ("/obj/item/organ/liver/cybernetic/tier3", ALCOHOL_RATE * 0.2),
        (
            "/obj/item/organ/liver/cybernetic/surplus",
            ALCOHOL_RATE * 2.0,
        ),
        ("/obj/item/organ/liver/evolved", ALCOHOL_RATE * 0.5),
        ("/obj/item/organ/liver/bloody", ALCOHOL_RATE * 0.8),
        ("/obj/item/organ/liver/distillery", ALCOHOL_RATE * 0.1),
        ("/obj/item/organ/liver/fly", 0.007),
        // BandaStation's species livers.
        ("/obj/item/organ/liver/skrell", ALCOHOL_RATE * 4.0),
        ("/obj/item/organ/liver/tajaran", ALCOHOL_RATE * 2.0),
        ("/obj/item/organ/liver/vulpkanin", ALCOHOL_RATE * 2.5),
    ];
    TABLE
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(ALCOHOL_RATE, |&(_, t)| t)
}

/// A liver type's `toxTolerance` and `liver_resistance`.
pub fn toxin_handling(path: &str) -> (f32, f32) {
    const DEFAULT: f32 = ss13_reagents::metabolism::LIVER_DEFAULT_TOX_TOLERANCE;
    const TABLE: [(&str, f32, f32); 8] = [
        ("/obj/item/organ/liver/alien", 15.0, 0.333),
        ("/obj/item/organ/liver/cybernetic/tier2", 5.0, 1.2),
        ("/obj/item/organ/liver/cybernetic/tier3", 10.0, 1.5),
        ("/obj/item/organ/liver/cybernetic/surplus", 1.0, 0.75),
        ("/obj/item/organ/liver/cybernetic", 2.0, 0.9),
        ("/obj/item/organ/liver/evolved", 6.0, 1.5),
        ("/obj/item/organ/liver/bloody", DEFAULT + 1.0, 1.1),
        ("/obj/item/organ/liver/fish", DEFAULT, 1.5),
    ];
    TABLE
        .iter()
        .find(|(root, ..)| is_under(path, root))
        .map_or((DEFAULT, 1.0), |&(_, tolerance, resistance)| {
            (tolerance, resistance)
        })
}

/// `TRAIT_STABLELIVER` (a skeleton's liver, higadrite in the blood) or
/// `TRAIT_LIVERLESS_METABOLISM`: a failing liver does no harm (`handle_failing_organs`).
pub fn stable(world: &World, mob: Entity) -> bool {
    use crate::species::{Trait, has_trait};
    organs::state(world, mob, Slot::Liver).is_some_and(|l| is_under(&l.path, BONE_LIVER))
        || blood_amount(world, mob, HIGADRITE) > 0.0
        || has_trait(world, mob, Trait::LiverlessMetabolism)
}

/// `ss13_reagents::metabolism::Body::alcohol_liver_factor` of `mob`: its liver's
/// `alcohol_tolerance`, halved by `TRAIT_HEAVY_DRINKER`; 0 without a liver (`istype(liver)`).
pub fn alcohol_liver_factor(world: &World, mob: Entity) -> f32 {
    let Some(liver) = organs::state(world, mob, Slot::Liver) else {
        return 0.0;
    };
    let heavy = crate::quirks::has(world, mob, crate::quirks::Quirk::Alcoholic);
    alcohol_tolerance(&liver.path) * if heavy { 0.5 } else { 1.0 }
}

fn has(world: &World, mob: Entity, name: &str) -> bool {
    liver_has_trait(world, mob, name)
}

fn prob(world: &mut World, percent: f32, secs: f32) -> bool {
    let mut rng = world.get_resource_or_init::<CombatRng>();
    super::wounds::spt_prob(&mut rng, percent, secs)
}

fn pick<'a>(world: &mut World, lines: &[&'a str]) -> &'a str {
    let i = world
        .get_resource_or_init::<CombatRng>()
        .range(0, lines.len() as u32 - 1);
    lines[i as usize]
}

/// `heal_bodypart_damage(brute, burn)` and the other heals: negative damage.
fn heal(world: &mut World, mob: Entity, kind: DamageType, amount: f32) {
    if amount > 0.0 {
        crate::mobs::defense::hurt(world, mob, kind, -amount, None);
    }
}

/// `say(line, forced)`: the mob's own say (a player only).
pub(crate) fn force_say(world: &mut World, mob: Entity, line: &str) {
    if let Some(client) = world.get::<crate::server::PlayerMob>(mob).map(|p| p.client) {
        world.write_message(IntentReceived {
            client,
            intent: ClientIntent::Say(line.to_owned()),
        });
    }
}

/// The `on_mob_metabolize` of pump-up, maintenance drugs and Grey Bull with a maintenance
/// liver: the maintenance high (`rand(-1, 6)`, a bad trip below 0) and a fifth slower rate.
fn maintenance_high(world: &mut World, mob: Entity, m: &Metabolized) {
    let change = world.get_resource_or_init::<CombatRng>().range(0, 7) as f32 - 1.0;
    let mut mood = crate::mood::ActiveMood::new("maintenance_fun", &MAINTENANCE_HIGH);
    mood.mood_change = change;
    if change < 0.0 {
        mood.description = "Нет! Не надо! Только не мои перчатки! Аргххх!".into();
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    if let Some(mut moods) = world.get_mut::<crate::mood::Mood>(mob) {
        moods.add_instance(now, mood);
    }
    if let Some(mut reagents) = world.get_mut::<MobReagents>(mob)
        && let Some(r) = reagents.blood.reagents.iter_mut().find(|r| r.id == m.id)
    {
        r.metabolization_rate *= 0.8;
    }
}

/// The `handle_chemical` of the species livers that take a reagent over
/// (`COMSIG_MOB_STOP_REAGENT_TICK`): the units a second they use up instead of metabolizing it.
/// A skeleton's bones soak up bone hurting juice; salt sears a snail.
pub fn reagent_tick(liver: &str, reagent: &str, rate: f32) -> Option<f32> {
    if is_under(liver, BONE_LIVER) && is_under(reagent, BONE_HURTING_JUICE) {
        return Some(rate);
    }
    if is_under(liver, SNAIL_LIVER) && is_under(reagent, SALT) {
        return Some(ss13_reagents::REAGENTS_METABOLISM);
    }
    None
}

/// `golem/handle_chemical`: a golem only feeds on minerals.
pub fn digests(liver: &str, reagent: &str) -> bool {
    !is_under(liver, GOLEM_LIVER) || !is_under(reagent, CONSUMABLE) || is_under(reagent, MINERAL)
}

/// What the liver did with the reagents it took over this tick ([`reagent_tick`]).
pub fn taken_over(world: &mut World, mob: Entity, list: &[(String, bool)], secs: f32) {
    for (path, overdosed) in list {
        if is_under(path, BONE_HURTING_JUICE) {
            bone_hurting_juice(world, mob, *overdosed, secs);
        } else if is_under(path, SALT) {
            if let Some(at) = crate::chem::map_pos(world, mob) {
                crate::sound::playsound(world, crate::sound::PlaySound::new(at, SEAR, 30.0, true));
            }
            crate::mobs::defense::hurt(world, mob, DamageType::Burn, secs, None);
        }
    }
}

/// `liver/bone/handle_chemical` of bone hurting juice.
fn bone_hurting_juice(world: &mut World, mob: Entity, overdosed: bool, secs: f32) {
    status_effects::adjust_stamina(world, mob, 3.25 * secs);
    crate::mobs::defense::hurt(world, mob, DamageType::Brute, 0.25 * secs, None);
    if prob(world, 10.0, secs) {
        match world.get_resource_or_init::<CombatRng>().range(1, 3) {
            1 => {
                let line = pick(
                    world,
                    &[
                        "oof.",
                        "ouch.",
                        "my bones.",
                        "oof ouch.",
                        "oof ouch my bones.",
                    ],
                );
                force_say(world, mob, line);
            }
            2 => {
                let text = pick(
                    world,
                    &[
                        "oofs silently.",
                        "looks like their bones hurt.",
                        "grimaces, as though their bones hurt.",
                    ],
                );
                // `manual_emote`.
                let line = format!("{} {text}", super::name_of(world, mob));
                super::visible(world, mob, &line, &line, Span::Emote);
            }
            _ => crate::tools::tell_mob(world, mob, Span::Warning, "Your bones hurt!"),
        }
    }
    if !overdosed || !prob(world, 2.0, secs) {
        return;
    }
    use crate::zone::BodyZone;
    let zones = [
        BodyZone::LArm,
        BodyZone::RArm,
        BodyZone::LLeg,
        BodyZone::RLeg,
    ];
    let zone = zones[world.get_resource_or_init::<CombatRng>().range(0, 3) as usize];
    let has_part = world
        .get::<crate::health::Health>(mob)
        .is_some_and(|h| h.has_part(zone));
    if has_part {
        if let Some(at) = crate::chem::map_pos(world, mob) {
            let file = pick(world, &DESECRATION);
            crate::sound::playsound(world, crate::sound::PlaySound::new(at, file, 50.0, true));
        }
        let name = ss13_chat::capitalize(&super::name_of(world, mob));
        super::visible(
            world,
            mob,
            "Your bones hurt so much that your missing muscles spasm!!",
            &format!("{name} rattles loudly and flails around!!"),
            Span::Warning,
        );
        force_say(world, mob, "OOF!!");
        super::hurt_limb(world, mob, zone, DamageType::Brute, 200.0);
    } else {
        crate::tools::tell_mob(
            world,
            mob,
            Span::Warning,
            format!(
                "Your missing {} aches from wherever you left it.",
                zone.ru().0
            ),
        );
        crate::speech::run_emote(world, mob, "sigh");
    }
}

/// What `crate::chem` hands over each `SSmobs` tick: the job-liver parts of the metabolized
/// reagents' `on_mob_metabolize`, `on_mob_life` and `overdose_start`.
// Cost: every 2 s per mob with reagents, a path match per metabolized reagent.
pub fn metabolized(
    world: &mut World,
    chem: &Chemistry,
    mob: Entity,
    list: &[Metabolized],
    secs: f32,
) {
    end_beepsky_smash(world, chem, mob);
    let liver = organs::state(world, mob, Slot::Liver)
        .filter(|l| !l.failing)
        .map(|l| l.path.clone())
        .unwrap_or_default();
    for m in list {
        let path = chem.def(m.id).path.clone();
        let r = m.ratio;
        // `on_mob_metabolize`: the first tick it metabolizes.
        let first = m.current_cycle == 1;
        let path = path.as_str();
        // `liver/bone/plasmaman/handle_chemical`: gunpowder gets a plasmaman high.
        // shortcut: no wound `on_xadone` of plasma and hot ice (wound cryo effects are unported).
        if is_under(&liver, PLASMAMAN_LIVER) && is_under(path, GUNPOWDER) {
            status_effects::set_timed(world, mob, Timed::Drugginess, 15.0 * secs, false);
            if crate::hallucination::remaining(world, mob) < m.held {
                crate::hallucination::adjust_hallucinations(world, mob, 2.5 * secs);
            }
        }
        // `liver/pod/handle_chemical`: weedkiller poisons a plant.
        if is_under(&liver, POD_LIVER)
            && path == PLANTBGONE
            && crate::species::def_of(world, mob).biotypes & crate::species::biotype::PLANT != 0
        {
            crate::mobs::defense::hurt(world, mob, DamageType::Tox, 1.5 * secs, None);
        }
        if is_under(path, SPRINKLES) || is_under(path, QUADRUPLE_SEC) {
            if has(world, mob, LAW_ENFORCEMENT_METABOLISM) {
                let amount = if is_under(path, SPRINKLES) { 0.5 } else { 1.0 };
                heal(world, mob, DamageType::Brute, amount * r * secs);
                heal(world, mob, DamageType::Burn, amount * r * secs);
            }
        } else if is_under(path, QUINTUPLE_SEC) {
            if has(world, mob, LAW_ENFORCEMENT_METABOLISM) {
                heal(world, mob, DamageType::Brute, 2.0 * r * secs);
                heal(world, mob, DamageType::Burn, r * secs);
                status_effects::adjust_stamina(world, mob, -5.0 * r * secs);
            }
        } else if is_under(path, BEEPSKY_SMASH) {
            beepsky_smash(world, mob, m, first, secs);
        } else if is_under(path, BANANA_JUICE) || is_under(path, BANANAHONK) {
            let simian = crate::species::has_trait(world, mob, crate::species::Trait::Simian);
            if has(world, mob, COMEDY_METABOLISM) || simian {
                let amount = if is_under(path, BANANAHONK) { 1.0 } else { 0.5 };
                heal(world, mob, DamageType::Brute, amount * r * secs);
                heal(world, mob, DamageType::Burn, amount * r * secs);
            }
        } else if is_under(path, HANDSHAKE) {
            // tg uses `REM` here, not the metabolization ratio.
            if has(world, mob, BARTENDER_METABOLISM) {
                heal(world, mob, DamageType::Brute, REM * secs);
                heal(world, mob, DamageType::Burn, REM * secs);
            } else {
                super::stomach::adjust_disgust(world, mob, 2.0 * REM * secs);
            }
        } else if is_under(path, PICKLE_JUICE) {
            if has(world, mob, CORONER_METABOLISM) {
                heal(world, mob, DamageType::Tox, 0.5 * r * secs);
            }
        } else if is_under(path, DOCTOR_DELIGHT) {
            doctor_delight(world, mob, r, secs);
        } else if is_under(path, GARLIC) {
            // "stays in the system much longer than sprinkles/banana juice, so heals slower".
            if has(world, mob, CULINARY_METABOLISM) && prob(world, 10.0, secs) {
                heal(world, mob, DamageType::Brute, 3.34 * r);
                heal(world, mob, DamageType::Burn, 3.34 * r);
            }
        } else if is_under(path, ROYAL_CARPET) {
            royal_carpet(world, mob, secs);
        } else if is_under(path, SCREWDRIVER) {
            screwdriver_heal(world, mob, r, secs);
        } else if path == FUEL {
            if !has(world, mob, HUMAN_AI_METABOLISM) {
                crate::mobs::defense::hurt(world, mob, DamageType::Tox, 0.5 * secs, None);
            }
        } else if (path == crate::drugs::PUMPUP || is_under(path, MAINT_DRUGS) || path == GREY_BULL)
            && first
            && has(world, mob, MAINTENANCE_METABOLISM)
        {
            maintenance_high(world, mob, m);
        }
    }
}

/// `beepsky_smash`: `on_mob_metabolize` haunts a drinker without an officer's liver (and an
/// accomplished drinker burns through it four times as fast), `on_mob_life` jitters and rests
/// an officer, `overdose_start` makes the others afraid of security.
fn beepsky_smash(world: &mut World, mob: Entity, m: &Metabolized, first: bool, secs: f32) {
    use super::traumas::{Kind, Resilience, gain};
    let officer = has(world, mob, LAW_ENFORCEMENT_METABOLISM);
    let brain = organs::organ(world, mob, Slot::Brain);
    if first {
        if crate::quirks::has(world, mob, crate::quirks::Quirk::AlcoholTolerance)
            && let Some(mut reagents) = world.get_mut::<MobReagents>(mob)
            && let Some(r) = reagents.blood.reagents.iter_mut().find(|r| r.id == m.id)
        {
            r.metabolization_rate = 4.0 * ss13_reagents::REAGENTS_METABOLISM;
        }
        if !officer
            && let Some(brain) = brain
            && gain(world, brain, Kind::Beepsky, Some(Resilience::Absolute))
        {
            world.entity_mut(mob).insert(BeepskySmashed);
        }
    }
    status_effects::set_timed(world, mob, Timed::Jitter, 4.0, true);
    if officer {
        status_effects::adjust_stamina(world, mob, -4.0 * m.ratio * secs);
    }
    if m.overdose_started
        && !officer
        && let Some(brain) = brain
    {
        let security = super::fear::phobia_index("security").unwrap_or(0);
        gain(
            world,
            brain,
            Kind::Phobia(security),
            Some(Resilience::Basic),
        );
    }
}

/// `beepsky_smash/on_mob_end_metabolize`: the drink is gone, and so is the phantom secbot.
fn end_beepsky_smash(world: &mut World, chem: &Chemistry, mob: Entity) {
    if world.get::<BeepskySmashed>(mob).is_none() {
        return;
    }
    let left = chem.id(BEEPSKY_SMASH).is_some_and(|id| {
        world
            .get::<MobReagents>(mob)
            .is_some_and(|r| r.blood.amount(id) > 0.0)
    });
    if left {
        return;
    }
    world.entity_mut(mob).remove::<BeepskySmashed>();
    if let Some(brain) = organs::organ(world, mob, Slot::Brain) {
        super::traumas::remove_kind(world, brain, super::traumas::Kind::Beepsky);
    }
}

/// `doctor_delight/on_mob_life`: a quarter of every damage a second; it eats the nutrition of
/// everyone but medical staff.
fn doctor_delight(world: &mut World, mob: Entity, r: f32, secs: f32) {
    for kind in [
        DamageType::Brute,
        DamageType::Burn,
        DamageType::Tox,
        DamageType::Oxy,
    ] {
        heal(world, mob, kind, 0.25 * r * secs);
    }
    if has(world, mob, MEDICAL_METABOLISM) {
        return;
    }
    if let Some(mut hunger) = world.get_mut::<crate::hunger::Hunger>(mob)
        && hunger.nutrition - 2.0 > 0.0
    {
        hunger.adjust(-r * secs);
    }
}

/// `carpet/royal/on_mob_life`: royalty feels it, pretenders feel like impostors.
fn royal_carpet(world: &mut World, mob: Entity, secs: f32) {
    if organs::organ(world, mob, Slot::Liver).is_none() {
        return;
    }
    if has(world, mob, ROYAL_METABOLISM) {
        if prob(world, 5.0, secs) {
            crate::tools::tell_mob(world, mob, Span::Plain, "You feel like royalty.");
        }
        if prob(world, 2.5, secs) {
            let line = pick(world, &ROYAL_LINES);
            force_say(world, mob, line);
        }
    } else if has(world, mob, PRETENDER_ROYAL_METABOLISM) && prob(world, 8.0, secs) {
        crate::tools::tell_mob(world, mob, Span::Plain, "You feel like an impostor...");
    }
}

/// `screwdrivercocktail/on_mob_life` of an engineer's liver: `TRAIT_HALT_RADIATION_EFFECTS`
/// while it metabolizes (`crate::radiation`).
pub fn screwdriver_halts_radiation(world: &World, mob: Entity) -> bool {
    blood_amount(world, mob, SCREWDRIVER) > 0.0 && has(world, mob, ENGINEER_METABOLISM)
}

/// The screwdriver's heal of an irradiated engineer, every `SSmobs` tick it metabolizes.
fn screwdriver_heal(world: &mut World, mob: Entity, ratio: f32, secs: f32) {
    if screwdriver_halts_radiation(world, mob) && crate::radiation::is_irradiated(world, mob) {
        heal(world, mob, DamageType::Tox, 2.0 * ratio * secs);
    }
}

/// `/datum/status_effect/inebriated/drunk/on_tick_effects`: the Ballmer peak of a whimsical
/// scientist (5% a tick).
pub fn ballmer_peak(world: &mut World, mob: Entity, drunk: f32) {
    if drunk < ss13_reagents::metabolism::TIPSY_THRESHOLD || !has(world, mob, SCIENTIST_LIVER) {
        return;
    }
    let whimsical = world
        .get::<crate::mood::Mood>(mob)
        .is_some_and(|m| m.has_personality(crate::personality::Personality::Whimsical));
    if !whimsical || !world.get_resource_or_init::<CombatRng>().chance(5.0) {
        return;
    }
    if (BALLMER_PEAK_LOW_END..=BALLMER_PEAK_HIGH_END).contains(&drunk) {
        let line = pick(world, &BALLMER_GOOD);
        force_say(world, mob, line);
    }
    if drunk > BALLMER_PEAK_WINDOWS_ME {
        let line = pick(world, &BALLMER_WINDOWS_ME);
        force_say(world, mob, line);
    }
}

/// The `check_liked` callbacks of donuts (security), pickles (the coroner) and bananas (the
/// clown): `FOOD_LIKED`, unless the eater tastes nothing.
pub fn check_liked(world: &World, eater: Entity, food: Entity) -> bool {
    let Some(path) = crate::construction::path_of(world, food) else {
        return false;
    };
    let wanted = if is_under(&path, DONUT) {
        LAW_ENFORCEMENT_METABOLISM
    } else if is_under(&path, PICKLE) {
        CORONER_METABOLISM
    } else if is_under(&path, BANANA) {
        COMEDY_METABOLISM
    } else {
        return false;
    };
    !crate::quirks::has(world, eater, crate::quirks::Quirk::Ageusia) && has(world, eater, wanted)
}

/// `apple/throw_impact` on a human, not caught: medical staff take 2 brute where it was aimed,
/// a scientist hit in the head has a 2% insight.
pub fn apple_hit(world: &mut World, apple: Entity, hit: Entity, thrower: Option<Entity>) {
    let is_apple = crate::construction::path_of(world, apple).is_some_and(|p| is_under(&p, APPLE));
    if !is_apple
        || world.get::<crate::human::HumanLook>(hit).is_none()
        || organs::organ(world, hit, Slot::Liver).is_none()
    {
        return;
    }
    // `throwingdatum.target_zone`: the thrower's aim.
    let zone = thrower
        .and_then(|t| world.get::<crate::health::ZoneSelected>(t))
        .map_or(crate::zone::BodyZone::Chest, |z| z.0.check_zone());
    if has(world, hit, MEDICAL_METABOLISM) {
        crate::mobs::defense::hurt(world, hit, DamageType::Brute, 2.0, Some(zone));
    } else if has(world, hit, SCIENTIST_LIVER)
        && zone == crate::zone::BodyZone::Head
        && world.get_resource_or_init::<CombatRng>().chance(2.0)
    {
        gravity_reminder(world, hit);
    }
}

/// `apple/onZImpact`: an apple falling onto a turf with a human may remind a scientist (40%).
pub fn apple_z_impact(world: &mut World, apple: Entity, at: ss13_shared::TilePos) {
    let is_apple = crate::construction::path_of(world, apple).is_some_and(|p| is_under(&p, APPLE));
    if !is_apple {
        return;
    }
    // `locate(/mob/living/carbon/human) in impacted_turf`: the first one.
    let human = world
        .resource::<ss13_world::SpatialIndex>()
        .on_tile(at)
        .iter()
        .copied()
        .find(|&e| world.get::<crate::human::HumanLook>(e).is_some());
    let Some(human) = human else {
        return;
    };
    if has(world, human, SCIENTIST_LIVER) && world.get_resource_or_init::<CombatRng>().chance(40.0)
    {
        gravity_reminder(world, human);
    }
}

/// `apple/gravity_reminder`: a chime and an important insight.
fn gravity_reminder(world: &mut World, mob: Entity) {
    if let Some(&at) = world.get::<ss13_shared::TilePos>(mob) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(at, CHIME, 50.0, true));
    }
    let line = pick(world, &BALLMER_GOOD);
    force_say(world, mob, line);
}

/// `liver/examine`: what an entrails reader (or a ghost) reads off a liver.
pub fn examine_lines(world: &World, examiner: Entity, target: Entity, lines: &mut Vec<Line>) {
    let Some(traits) = world.get::<LiverTraits>(target) else {
        return;
    };
    if world
        .get::<Organ>(target)
        .is_none_or(|o| o.slot != Slot::Liver)
        || !(crate::mind::has_mind_trait(world, examiner, "entrails_reader")
            || world.get::<crate::ghost::Ghost>(examiner).is_some())
    {
        return;
    }
    let has = |name: &str| traits.0.iter().any(|t| t == name);
    const JOBS: [(&str, &str); 10] = [
        (
            LAW_ENFORCEMENT_METABOLISM,
            "Fatty deposits and sprinkle residue, imply that this is the liver of someone in \
             security.",
        ),
        (
            CULINARY_METABOLISM,
            "The high iron content and slight smell of garlic, implies that this is the liver \
             of a cook.",
        ),
        (
            BARTENDER_METABOLISM,
            "The decidedly well-used look from periods of prolonged exposure to a wide variety \
             of alcohols, implies that this is the liver of a bartender.",
        ),
        (
            COMEDY_METABOLISM,
            "A smell of bananas, a slippery sheen and honking when depressed, implies that this \
             is the liver of a clown.",
        ),
        (
            MEDICAL_METABOLISM,
            "Marks of stress and a faint whiff of medicinal alcohol, imply that this is the \
             liver of a medical worker.",
        ),
        (
            ENGINEER_METABOLISM,
            "Signs of radiation exposure and space adaption, implies that this is the liver of \
             an engineer.",
        ),
        (
            SCIENTIST_LIVER,
            "Strange glowing residues, sprinklings of congealed solid plasma, and what seem to \
             be tumors indicate this is the radiated liver of a scientist.",
        ),
        (
            MAINTENANCE_METABOLISM,
            "A half-digested rat's tail (somehow), disgusting sludge, and the faint smell of \
             Grey Bull imply this is what remains of an assistant's liver.",
        ),
        (
            CORONER_METABOLISM,
            "An aroma of pickles and sea water, along with being remarkably well-preserved, \
             imply this is what remains of a coroner's liver.",
        ),
        (
            HUMAN_AI_METABOLISM,
            "The liver appears barely human and entirely self-sufficient, implying this is \
             what remains of a human AI's liver.",
        ),
    ];
    for (name, text) in JOBS {
        if has(name) {
            lines.push((Span::Info, text.to_owned()));
        }
    }
    // "royal trumps pretender royal".
    if has(ROYAL_METABOLISM) {
        lines.push((
            Span::Info,
            "A rich diet of luxury food, suppleness from soft beds, implies that this is the \
             liver of a head of staff."
                .to_owned(),
        ));
    } else if has(PRETENDER_ROYAL_METABOLISM) {
        lines.push((
            Span::Info,
            "A diet of imitation caviar, and signs of insomnia, implies that this is the liver \
             of someone who wants to be a head of staff."
                .to_owned(),
        ));
    }
}

/// `liver/on_owner_examine`: a failing liver yellows the owner's visible eyes.
pub fn owner_examine_lines(world: &World, mob: Entity, lines: &mut Vec<Line>) {
    let Some(liver) = organs::state(world, mob, Slot::Liver) else {
        return;
    };
    // `is_eyes_visible(requires_eyes = TRUE)`.
    let eyes_visible = organs::organ(world, mob, Slot::Eyes).is_some()
        && crate::clothing::cover::obscured(world, mob) & crate::clothing::cover::HIDEEYES == 0;
    if !liver.failing || world.get::<crate::human::HumanLook>(mob).is_none() || !eyes_visible {
        return;
    }
    let name = super::name_of(world, mob);
    let t = liver.failure_time;
    lines.push(if t < 3.0 * STAGE {
        (Span::Notice, format!("{name}'s eyes are slightly yellow."))
    } else if t < 4.0 * STAGE {
        (
            Span::Notice,
            format!("{name}'s eyes are completely yellow, and they are visibly suffering."),
        )
    } else {
        (
            Span::Danger,
            format!(
                "{name}'s eyes are completely yellow and swelling with pus. They don't look like \
                 they will be alive for much longer."
            ),
        )
    });
}

/// `on_add_comedy_metabolism`: a clown's liver honks like a bike horn.
fn comedy_liver(add: On<Insert<LiverTraits>>, mut commands: Commands) {
    let liver = add.entity;
    commands.queue(move |world: &mut World| {
        let comedy = world
            .get::<LiverTraits>(liver)
            .is_some_and(|t| t.0.iter().any(|t| t == COMEDY_METABOLISM));
        if !comedy || world.get::<crate::service::Squeak>(liver).is_some() {
            return;
        }
        world.entity_mut(liver).insert(crate::service::Squeak {
            sounds: &[BIKEHORN],
            volume: 50.0,
            falloff_exponent: 20.0,
            next_use: 0.0,
            steps: 0,
        });
    });
}

pub(super) fn build(app: &mut App) {
    app.add_observer(comedy_liver);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn livers_tolerate_alcohol_by_type() {
        assert_eq!(alcohol_tolerance("/obj/item/organ/liver"), ALCOHOL_RATE);
        assert_eq!(
            alcohol_tolerance("/obj/item/organ/liver/skrell"),
            ALCOHOL_RATE * 4.0
        );
        assert_eq!(
            alcohol_tolerance("/obj/item/organ/liver/cybernetic/tier3"),
            ALCOHOL_RATE * 0.2
        );
        // Tier 2 keeps the base tolerance.
        assert_eq!(
            alcohol_tolerance("/obj/item/organ/liver/cybernetic/tier2"),
            ALCOHOL_RATE
        );
    }

    fn mob_with_liver(world: &mut World, path: &str) -> (Entity, Entity) {
        let mob = world.spawn(organs::OrganHost).id();
        let liver = organs::spawn_organ(world, path).unwrap();
        world.entity_mut(liver).insert(organs::OrganOf(mob));
        (mob, liver)
    }

    #[test]
    fn the_liver_sets_how_drinking_hurts_it() {
        let mut world = World::new();
        let (mob, liver) = mob_with_liver(&mut world, "/obj/item/organ/liver/vulpkanin");
        assert_eq!(alcohol_liver_factor(&world, mob), ALCOHOL_RATE * 2.5);
        organs::remove(&mut world, liver, true);
        assert_eq!(
            alcohol_liver_factor(&world, mob),
            0.0,
            "no liver, no damage"
        );
    }

    fn reagent(path: &str) -> ss13_reagents::ReagentDef {
        ss13_reagents::ReagentDef {
            path: path.into(),
            name: String::new(),
            description: String::new(),
            color: "#FFFFFF".into(),
            taste_description: String::new(),
            taste_mult: 1.0,
            metabolization_rate: 0.2,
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
            nutriment_factor: 0.0,
            penetrates_skin: 4,
            default_container: String::new(),
            addiction_types: Vec::new(),
        }
    }

    #[test]
    fn sprinkles_heal_only_an_officer() {
        use crate::health::{Health, Stat};
        let chem = Chemistry::new(ss13_reagents::ChemData {
            reagents: vec![reagent(SPRINKLES)],
            ..Default::default()
        });
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<CombatRng>();
        let bruised = |world: &mut World, traits: Vec<String>| {
            let (mob, liver) = mob_with_liver(world, "/obj/item/organ/liver");
            world
                .entity_mut(mob)
                .insert((Health::default(), Stat::Conscious));
            world.entity_mut(liver).insert(LiverTraits(traits));
            crate::mobs::defense::hurt(world, mob, DamageType::Brute, 10.0, None);
            mob
        };
        let officer = bruised(&mut world, vec![LAW_ENFORCEMENT_METABOLISM.into()]);
        let cook = bruised(&mut world, vec![CULINARY_METABOLISM.into()]);
        let tick = Metabolized {
            id: 0,
            volume: 0.4,
            ratio: 1.0,
            overdosed: false,
            overdose_started: false,
            current_cycle: 2,
            creation_purity: 1.0,
            held: 5.0,
        };
        for mob in [officer, cook] {
            metabolized(&mut world, &chem, mob, &[tick], 2.0);
        }
        // 0.5 × ratio 1 × 2 s brute (and burn) healed.
        assert!((world.get::<Health>(officer).unwrap().brute - 9.0).abs() < 1e-4);
        assert_eq!(world.get::<Health>(cook).unwrap().brute, 10.0);
    }

    #[test]
    fn species_livers_take_their_reagents_over() {
        assert_eq!(
            reagent_tick(
                "/obj/item/organ/liver/bone/plasmaman",
                BONE_HURTING_JUICE,
                0.4
            ),
            Some(0.4)
        );
        assert_eq!(
            reagent_tick("/obj/item/organ/liver", BONE_HURTING_JUICE, 0.4),
            None
        );
        assert_eq!(
            reagent_tick(SNAIL_LIVER, SALT, 1.0),
            Some(ss13_reagents::REAGENTS_METABOLISM)
        );
        assert!(!digests(GOLEM_LIVER, "/datum/reagent/consumable/nutriment"));
        assert!(digests(GOLEM_LIVER, MINERAL));
        assert!(digests(
            "/obj/item/organ/liver",
            "/datum/reagent/consumable/nutriment"
        ));
    }

    #[test]
    fn an_entrails_reader_reads_the_job_off_a_liver() {
        let mut world = World::new();
        let (_, liver) = mob_with_liver(&mut world, "/obj/item/organ/liver");
        world.entity_mut(liver).insert(LiverTraits(vec![
            PRETENDER_ROYAL_METABOLISM.into(),
            ROYAL_METABOLISM.into(),
            CORONER_METABOLISM.into(),
        ]));
        let reader = world.spawn_empty().id();
        let mut lines = Vec::new();
        examine_lines(&world, reader, liver, &mut lines);
        assert!(
            lines.is_empty(),
            "only an entrails reader or a ghost can tell"
        );
        let mut mind = crate::mind::MindData::new(String::new(), String::new());
        mind.traits.push("entrails_reader".into());
        world.entity_mut(reader).insert(mind);
        examine_lines(&world, reader, liver, &mut lines);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].1.contains("coroner"));
        // Royal trumps pretender royal.
        assert!(lines[1].1.contains("liver of a head of staff"));
    }
}
