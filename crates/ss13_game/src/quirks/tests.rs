use super::*;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn every_quirk_has_one_definition_and_name() {
    for def in &QUIRKS {
        assert_eq!(def.quirk.def().path, def.path);
        assert_eq!(Quirk::by_name(def.name), Some(def.quirk));
    }
}

#[test]
fn filter_follows_points_blacklist_and_limits() {
    // 2 free points: Friendly (2) alone is fine, Jolly (4) is not.
    let ok = names(&["Friendly"]);
    assert_eq!(filter_invalid(&ok), ok);
    assert_eq!(filter_invalid(&names(&["Jolly"])), Vec::<String>::new());
    // Negative quirks pay for positive ones.
    let paid = names(&["Jolly", "Mute"]);
    assert_eq!(filter_invalid(&paid), paid);
    // Blacklisted: the later one is dropped.
    assert_eq!(
        filter_invalid(&names(&["Blind", "Nearsighted"])),
        names(&["Blind"])
    );
    // Unknown names are dropped.
    assert_eq!(filter_invalid(&names(&["Nonsense"])), Vec::<String>::new());
    // Over budget: positive quirks go from the first until the balance holds.
    assert_eq!(
        filter_invalid(&names(&["Friendly", "Jolly", "Light Drinker"])),
        names(&["Jolly", "Light Drinker"])
    );
}

#[test]
fn new_blacklists_hold() {
    assert_eq!(
        filter_invalid(&names(&["Mute", "Soft-Spoken"])),
        names(&["Mute"])
    );
    assert_eq!(
        filter_invalid(&names(&["Foreigner", "Common Second Language"])),
        names(&["Foreigner"])
    );
    assert_eq!(
        filter_invalid(&names(&["Ananas Affinity", "Ananas Aversion"])),
        names(&["Ananas Affinity"])
    );
}

#[test]
fn taste_quirks_change_the_tongue() {
    let tastes = (
        crate::food::LIKED_FOODTYPES,
        crate::food::DISLIKED_FOODTYPES,
        crate::food::TOXIC_FOODTYPES,
    );
    let mut world = World::new();
    let none = world.spawn_empty().id();
    assert_eq!(food_tastes(&world, none, tastes), tastes);
    let with = |world: &mut World, list: Vec<Quirk>| world.spawn(Quirks(list)).id();
    let vegetarian = with(&mut world, vec![Quirk::Vegetarian]);
    let (liked, disliked, _) = food_tastes(&world, vegetarian, tastes);
    assert_eq!(liked & MEAT, 0);
    assert_ne!(disliked & MEAT, 0);
    let deviant = with(&mut world, vec![Quirk::DeviantTastes]);
    assert_eq!(
        food_tastes(&world, deviant, tastes),
        (tastes.1, tastes.0, tastes.2)
    );
    // Ageusia tastes nothing but toxic food.
    let ageusia = with(&mut world, vec![Quirk::Ageusia, Quirk::PineappleLiker]);
    assert_eq!(food_tastes(&world, ageusia, tastes), (0, 0, tastes.2));
    let hater = with(&mut world, vec![Quirk::PineappleHater]);
    assert_ne!(food_tastes(&world, hater, tastes).1 & PINEAPPLE, 0);
}

#[test]
fn prefs_change_only_to_valid_sets() {
    let mut prefs = QuirkPrefs::default();
    assert_eq!(prefs.balance(), 2);
    assert!(!change_prefs(&mut prefs, "Jolly", true));
    assert!(change_prefs(&mut prefs, "Mute", true));
    assert!(change_prefs(&mut prefs, "Jolly", true));
    assert_eq!(prefs.balance(), 2);
    // Removing Mute would leave Jolly unpaid.
    assert!(!change_prefs(&mut prefs, "Mute", false));
    assert!(change_prefs(&mut prefs, "Jolly", false));
    assert!(!change_prefs(&mut prefs, "Jolly", false));
    assert_eq!(prefs.0, names(&["Mute"]));
}

#[test]
fn addict_quirks_max_their_addiction_and_take_it_back() {
    use crate::addictions::{Addiction, Addictions, MAX_ADDICTION_POINTS};
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn_empty().id();
    assert!(add_quirk(&mut world, mob, Quirk::Smoker, false, true));
    assert!(add_quirk(&mut world, mob, Quirk::Alcoholic, false, true));
    let a = world.get::<Addictions>(mob).unwrap();
    assert_eq!(a.points(Addiction::Nicotine), MAX_ADDICTION_POINTS);
    assert_eq!(a.cycle(Addiction::Nicotine), Some(1.0));
    assert_eq!(a.cycle(Addiction::Alcohol), Some(1.0));
    let addicts = world.get::<AddictQuirks>(mob).unwrap();
    let smoker = addicts.0.iter().find(|s| s.quirk == Quirk::Smoker).unwrap();
    assert!(SMOKER_PACKS.iter().any(|(p, _)| *p == smoker.container));
    // A kicked habit comes back on the next 30 s process.
    crate::addictions::remove_points(&mut world, mob, Addiction::Nicotine, 900.0);
    assert_eq!(
        world
            .get::<Addictions>(mob)
            .unwrap()
            .cycle(Addiction::Nicotine),
        None
    );
    world.entity_mut(mob).insert(Stat::Conscious);
    process(&mut world, mob, Quirk::Smoker, 1.0);
    assert_eq!(
        world
            .get::<Addictions>(mob)
            .unwrap()
            .cycle(Addiction::Nicotine),
        Some(1.0)
    );
    assert!(remove_quirk(&mut world, mob, Quirk::Smoker));
    let a = world.get::<Addictions>(mob).unwrap();
    assert_eq!(a.points(Addiction::Nicotine), 0.0);
    assert_eq!(a.points(Addiction::Alcohol), 0.0);
}

#[test]
fn medicine_allergies_skip_the_blacklist() {
    let medicines = [
        "/datum/reagent/medicine",
        "/datum/reagent/medicine/epinephrine",
        "/datum/reagent/medicine/omnizine/godblood",
        "/datum/reagent/medicine/c2/libital",
        "/datum/reagent/medicine/c2/aiuri",
        "/datum/reagent/medicine/morphine",
        "/datum/reagent/medicine/spaceacillin",
        "/datum/reagent/medicine/inacusiate",
        "/datum/reagent/medicine/oculine",
        "/datum/reagent/medicine/mannitol",
        "/datum/reagent/water",
    ];
    let mut rng = CombatRng::default();
    let picked = pick_medicine_allergies(&medicines, &mut rng);
    assert_eq!(picked.len(), MEDICINE_ALLERGIES);
    for p in &picked {
        assert!(p.starts_with("/datum/reagent/medicine/"));
        assert!(!p.contains("epinephrine") && !p.contains("godblood"));
    }
    let mut unique = picked.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), picked.len());
}

#[test]
fn food_allergy_reacts_only_to_its_foodtype() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn_empty().id();
    assert!(add_quirk(&mut world, mob, Quirk::FoodAllergy, false, true));
    let foods = world.get::<Allergies>(mob).unwrap().foods;
    assert_eq!(foods.count_ones(), 1);
    assert!(FOOD_ALLERGIES.iter().any(|(_, bit)| *bit == foods));
    assert!(!food_allergy_reaction(&mut world, mob, !foods));
    assert!(food_allergy_reaction(&mut world, mob, foods));
    assert!(remove_quirk(&mut world, mob, Quirk::FoodAllergy));
    assert!(!food_allergy_reaction(&mut world, mob, foods));
}

#[test]
fn anxiety_grows_with_company_and_bad_mood() {
    assert_eq!(anxiety_mod(None, 400.0, 0), 0.0);
    // Two people around: 12.5 each.
    assert_eq!(anxiety_mod(None, 400.0, 2), 25.0);
    // Very well fed: calm (the factor drops to 0 at 1000 nutrition).
    assert_eq!(anxiety_mod(None, 1000.0, 1), 0.0);
    assert!(filter_invalid(&names(&["Social Anxiety", "Mute"])) == names(&["Social Anxiety"]));
}

#[test]
fn anxious_mob_gets_the_chat_component() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn(TilePos::new(1, 1, 0)).id();
    assert!(add_quirk(
        &mut world,
        mob,
        Quirk::SocialAnxiety,
        false,
        true
    ));
    assert_eq!(
        world.get::<ss13_chat::speech::Anxiety>(mob),
        Some(&ss13_chat::speech::Anxiety {
            mood_mod: 0.0,
            dumb_thing: true
        })
    );
    assert!(remove_quirk(&mut world, mob, Quirk::SocialAnxiety));
    assert!(world.get::<ss13_chat::speech::Anxiety>(mob).is_none());
}

#[test]
fn hobby_quirks_change_paint_heat_and_pick_one_fandom() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn(Stat::Conscious).id();
    assert_eq!(tagger_multiplier(&world, mob), 1.0);
    assert!(add_quirk(&mut world, mob, Quirk::Tagger, false, true));
    assert!(add_quirk(&mut world, mob, Quirk::Pyromania, false, true));
    assert_eq!(tagger_multiplier(&world, mob), 0.5);
    assert_eq!(heat_multiplier(&world, mob), PYROMANIA_HEAT_MOD);
    // No fire around: the count stays 0 and no moodlet.
    process(&mut world, mob, Quirk::Pyromania, 1.0);
    assert_eq!(world.get::<LastFireSize>(mob), Some(&LastFireSize(0)));
    assert!(remove_quirk(&mut world, mob, Quirk::Pyromania));
    assert_eq!(heat_multiplier(&world, mob), 1.0);
    assert_eq!(
        filter_invalid(&names(&["Clown Enjoyer", "Mime Fan", "Mute"])),
        names(&["Clown Enjoyer", "Mute"])
    );
}

#[test]
fn quirk_items_are_runtime_types() {
    let registry = ss13_mapload::runtime::runtime_types();
    let missing: Vec<String> = item_paths()
        .into_iter()
        .filter(|p| !registry.contains(p.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "not in ss13_mapload::runtime: {missing:?}"
    );
}

#[test]
fn quirk_options_follow_the_menu_rules() {
    let mut prefs = QuirkPrefs::default();
    // `is_accessible`: only an option of a chosen quirk.
    assert!(!set_option(&mut prefs, "glasses", "Thin"));
    assert!(change_prefs(&mut prefs, "Nearsighted", true));
    assert_eq!(prefs.option("glasses").as_deref(), Some("Random"));
    assert!(set_option(&mut prefs, "glasses", "Thin"));
    assert!(!set_option(&mut prefs, "glasses", "Monocle"));
    assert!(!set_option(&mut prefs, "no_such_option", "Thin"));
    assert_eq!(prefs.option("glasses").as_deref(), Some("Thin"));
    // A colour: `random_color()` once the quirk is taken, then any sanitized hex.
    assert!(change_prefs(&mut prefs, "Tagger", true));
    let rolled = prefs.option("paint_color").unwrap();
    assert!(rolled.len() == 7 && rolled.starts_with('#'), "{rolled}");
    assert!(set_option(&mut prefs, "paint_color", "ABC"));
    assert_eq!(prefs.option("paint_color").as_deref(), Some("#aabbcc"));
    assert!(!set_option(&mut prefs, "paint_color", "zz"));
    // Every option belongs to a quirk with that name in the menu, every choice list holds its
    // default.
    for option in &OPTIONS {
        assert!(QUIRKS.iter().any(|d| d.quirk == option.quirk));
        assert!(
            option.choices.is_empty()
                || option.default.is_empty()
                || option.choices.contains(&option.default),
            "{}",
            option.key
        );
    }
}

#[test]
fn options_reach_the_quirks_through_the_client() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mut prefs = QuirkPrefs::default();
    for name in ["Food Allergy", "Junkie", "Alcoholic"] {
        assert!(change_prefs(&mut prefs, name, true), "{name}");
    }
    assert!(set_option(&mut prefs, "food_allergy", "Мясо"));
    assert!(set_option(&mut prefs, "junkie", "Morphine"));
    assert!(set_option(&mut prefs, "alcoholic", "Griffeater Gin"));
    let client = world.spawn(prefs).id();
    let mob = world.spawn(PlayerMob { client }).id();
    assert!(add_quirk(&mut world, mob, Quirk::FoodAllergy, false, true));
    assert_eq!(world.get::<Allergies>(mob).unwrap().foods, MEAT);
    assert!(add_quirk(&mut world, mob, Quirk::Junkie, false, true));
    assert!(add_quirk(&mut world, mob, Quirk::Alcoholic, false, true));
    let addicts = &world.get::<AddictQuirks>(mob).unwrap().0;
    let junkie = addicts.iter().find(|a| a.quirk == Quirk::Junkie).unwrap();
    assert_eq!(junkie.reagent, "/datum/reagent/medicine/morphine");
    let alcoholic = addicts
        .iter()
        .find(|a| a.quirk == Quirk::Alcoholic)
        .unwrap();
    assert_eq!(alcoholic.container, format!("{BOTTLE_ROOT}gin"));
    assert_eq!(
        alcoholic.favorite.as_deref(),
        Some("/datum/reagent/consumable/ethanol/gin")
    );
}

#[test]
fn random_quirks_never_conflict_or_repeat() {
    let mut rng = CombatRng(7);
    for held in [0, 2, 8] {
        for _ in 0..50 {
            let set = random_quirk_set(held, &mut rng);
            assert!(set.len() >= 3);
            let mut unique = set.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), set.len());
            for list in &BLACKLIST {
                assert!(set.iter().filter(|q| list.contains(q)).count() <= 1);
            }
        }
    }
}

#[test]
fn csl_falls_back_below_75_sanity() {
    use ss13_chat::language::LanguageId;
    assert_eq!(csl_fallback_of(Some(LanguageId::Uncommon), 80.0), None);
    assert_eq!(csl_fallback_of(None, 10.0), None);
    let f = csl_fallback_of(Some(LanguageId::Uncommon), 10.0).unwrap();
    assert_eq!((f.language, f.bonus), (LanguageId::Uncommon, 25));
    // `round(8 * sqrt(75), 5)`: 69.3 is 70.
    assert_eq!(
        csl_fallback_of(Some(LanguageId::Uncommon), 75.0)
            .unwrap()
            .bonus,
        70
    );
}

#[test]
fn shifty_eyes_make_examiners_imagine_eye_contact() {
    use ss13_net::chat::server::SendChat;
    let mut world = World::new();
    world.init_resource::<Time>();
    world.init_resource::<Messages<SendChat>>();
    world.insert_resource(CombatRng(3));
    let client = world.spawn_empty().id();
    let examiner = world
        .spawn((PlayerMob { client }, TilePos::new(1, 1, 0)))
        .id();
    let target = world.spawn((Stat::Conscious, TilePos::new(2, 1, 0))).id();
    let contacts = move |world: &mut World| {
        for _ in 0..500 {
            eye_contact(world, examiner, target, 0.0);
        }
        let n = world
            .resource::<Messages<SendChat>>()
            .iter_current_update_messages()
            .filter(|c| c.message.plain_text().contains("смотрите в глаза"))
            .count();
        world.resource_mut::<Messages<SendChat>>().clear();
        n
    };
    // Nobody looked back: no contact.
    assert_eq!(contacts(&mut world), 0);
    // `prob(10 - get_dist)`: 9% a tile away, about 45 of 500.
    world
        .entity_mut(target)
        .insert(Quirks(vec![Quirk::ShiftyEyes]));
    let n = contacts(&mut world);
    assert!((15..100).contains(&n), "{n}");
    // Past `EYE_CONTACT_RANGE`, never.
    world.entity_mut(target).insert(TilePos::new(8, 1, 0));
    assert_eq!(contacts(&mut world), 0);
}

#[test]
fn trauma_quirks_give_absolute_traumas_and_take_them_back() {
    use crate::medical::organs::{OrganHost, OrganOf, spawn_organ};
    use crate::medical::phobia_data::PHOBIAS;
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world
        .spawn((
            crate::health::Health::default(),
            Stat::Conscious,
            OrganHost,
            crate::medical::wounds::Limbs::default(),
            Inventory::default(),
            TilePos::new(1, 1, 1),
        ))
        .id();
    let brain = spawn_organ(&mut world, Slot::Brain.spec().path).unwrap();
    world.entity_mut(brain).insert(OrganOf(mob));
    // The phobia of the client's option.
    let mut prefs = QuirkPrefs::default();
    assert!(change_prefs(&mut prefs, "Phobia", true));
    assert!(
        PHOBIAS
            .iter()
            .any(|p| Some(p.key) == prefs.option("phobia").as_deref())
    );
    assert!(set_option(&mut prefs, "phobia", "spiders"));
    let client = world.spawn(prefs).id();
    world.entity_mut(mob).insert(PlayerMob { client });
    let spiders = PHOBIAS.iter().position(|p| p.key == "spiders").unwrap();
    for quirk in [Quirk::Phobia, Quirk::Monophobia, Quirk::Narcolepsy] {
        assert!(add_quirk(&mut world, mob, quirk, false, true));
    }
    let held = traumas::of_mob(&world, mob);
    for kind in [
        Kind::Phobia(spiders),
        Kind::Monophobia,
        Kind::Narcolepsy { permanent: true },
    ] {
        let trauma = held.iter().find(|t| t.kind == kind).unwrap();
        assert_eq!(trauma.resilience, Resilience::Absolute);
    }
    for quirk in [Quirk::Phobia, Quirk::Monophobia, Quirk::Narcolepsy] {
        assert!(remove_quirk(&mut world, mob, quirk));
    }
    assert!(traumas::of_mob(&world, mob).is_empty());
}

#[test]
fn gamer_withdraws_after_15_minutes_and_likes_only_junk_food() {
    use std::time::Duration;
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn((Stat::Conscious, Mood::default())).id();
    assert!(add_quirk(&mut world, mob, Quirk::Gamer, false, true));
    let (liked, _, _) = food_tastes(&world, mob, (crate::food::LIKED_FOODTYPES, 0, 0));
    assert_eq!(liked, crate::food::foodtype::JUNKFOOD);
    let withdrawn = |w: &World| {
        w.get::<Mood>(mob)
            .unwrap()
            .get("gamer_withdrawal")
            .is_some()
    };
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(14 * 60));
    process(&mut world, mob, Quirk::Gamer, 1.0);
    assert!(!withdrawn(&world));
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(61));
    process(&mut world, mob, Quirk::Gamer, 1.0);
    assert!(withdrawn(&world));
    // A game ends it and starts the 15 minutes again; winning cheers, losing hurts.
    played_game(&mut world, mob);
    assert!(!withdrawn(&world));
    won_game(&mut world, mob);
    lost_game(&mut world, mob);
    let mood = world.get::<Mood>(mob).unwrap();
    assert!(mood.get("gaming").is_some() && mood.get("gamer_won").is_some());
    assert!(mood.get("gamer_lost").is_some());
    assert!(remove_quirk(&mut world, mob, Quirk::Gamer));
    assert!(world.get::<GamerWithdrawal>(mob).is_none());
    assert!(filter_invalid(&names(&["Gamer", "Ageusia"])) == names(&["Gamer"]));
}

#[test]
fn thanatorenasia_waits_on_a_dnr_body() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let body = world.spawn(Stat::Dead).id();
    crate::quirks::on_dnr(&mut world, body);
    assert!(world.get::<GhostroleOnRevive>(body).is_none());
    world.entity_mut(body).insert(Name::new("Джон Доу"));
    assert!(add_quirk(&mut world, body, Quirk::DnrPoll, false, true));
    crate::quirks::on_dnr(&mut world, body);
    assert_eq!(
        world.get::<GhostroleOnRevive>(body),
        Some(&GhostroleOnRevive {
            title: "Джон Доу".to_owned(),
            dead: true,
        })
    );
    // Revived with no ghosts to ask (no polls here): it follows the stat, no poll.
    world.entity_mut(body).insert(Stat::Conscious);
    revive_polls(&mut world);
    assert!(!world.get::<GhostroleOnRevive>(body).unwrap().dead);
}

#[test]
fn heterochromatic_colours_the_right_eye_until_the_eyes_go() {
    use crate::human::{HumanLook, parts};
    use crate::medical::organs::OrganHost;
    let mut world = World::new();
    world.init_resource::<Time>();
    let mut prefs = QuirkPrefs::default();
    assert!(change_prefs(&mut prefs, "Heterochromatic", true));
    assert!(set_option(&mut prefs, "heterochromatic", "#00ff00"));
    let client = world.spawn(prefs).id();
    let mob = world
        .spawn((
            Stat::Conscious,
            PlayerMob { client },
            HumanLook::random_assistant(3),
            OrganHost,
        ))
        .id();
    assert!(add_quirk(
        &mut world,
        mob,
        Quirk::Heterochromatic,
        false,
        true
    ));
    let look = world.get::<HumanLook>(mob).unwrap().clone();
    assert_eq!(look.eye_color_right, Some([0, 255, 0]));
    let drawn = parts(&look).unwrap();
    let eye = |side: &str| {
        drawn
            .iter()
            .find(|p| p.state.ends_with(side) && p.dmi.contains("eyes"))
            .and_then(|p| p.color)
    };
    assert_eq!(eye("_r"), Some([0, 255, 0]));
    assert_eq!(eye("_l"), Some(look.eye_color));
    // No eyes organ: the heterochromia is gone.
    process(&mut world, mob, Quirk::Heterochromatic, 1.0);
    assert_eq!(world.get::<HumanLook>(mob).unwrap().eye_color_right, None);
}

#[test]
fn smooth_headed_is_confident_in_a_wig() {
    use ss13_mapload::DmItem;
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world
        .spawn((
            Stat::Conscious,
            Mood::default(),
            Inventory::default(),
            crate::human::HumanLook::random_assistant(1),
        ))
        .id();
    assert!(add_quirk(&mut world, mob, Quirk::Bald, false, false));
    let mood = |w: &World| {
        w.get::<Mood>(mob)
            .unwrap()
            .get("bad_hair_day")
            .map(|e| e.id)
    };
    let wear = |world: &mut World, path: Option<&str>| {
        let item = path.map(|p| {
            world
                .spawn(DmItem {
                    path: p.to_owned(),
                    ..default()
                })
                .id()
        });
        world.get_mut::<Inventory>(mob).unwrap().head = item;
        process(world, mob, Quirk::Bald, 1.0);
    };
    wear(&mut world, Some(NATURAL_WIG));
    assert_eq!(mood(&world), Some("confident_mane"));
    wear(&mut world, Some("/obj/item/clothing/head/beanie"));
    assert_eq!(mood(&world), None);
    wear(&mut world, None);
    assert_eq!(mood(&world), Some("bald"));
}

#[test]
fn trait_quirks_answer_their_checks() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn(Stat::Conscious).id();
    assert!(!is_evil(&world, mob) && !anosmic(&world, mob));
    assert!(add_quirk(&mut world, mob, Quirk::Evil, false, true));
    assert!(add_quirk(&mut world, mob, Quirk::Anosmia, false, true));
    assert!(is_evil(&world, mob) && anosmic(&world, mob));
    assert!(crate::breath::BodyLife::of(&world, mob).anosmia);
}

#[test]
fn fluoride_stare_withers_unblinked_eyes_until_saline() {
    use crate::medical::organs::{OrganHost, OrganOf, spawn_organ};
    use std::time::Duration;
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn((Stat::Conscious, OrganHost)).id();
    let eyes = spawn_organ(&mut world, Slot::Eyes.spec().path).unwrap();
    world.entity_mut(eyes).insert(OrganOf(mob));
    assert!(add_quirk(
        &mut world,
        mob,
        Quirk::FluorideStare,
        false,
        true
    ));
    let damage = |w: &World| organs::state(w, mob, Slot::Eyes).unwrap().damage;
    let wait = |world: &mut World, secs: u64| {
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(secs));
        process(world, mob, Quirk::FluorideStare, 1.0);
    };
    // 3 minutes: the warning; 30 s more: half a point a second.
    wait(&mut world, 181);
    assert!(world.get::<ManualBlinking>(mob).unwrap().warn_grace);
    assert_eq!(damage(&world), 0.0);
    wait(&mut world, 30);
    wait(&mut world, 1);
    assert!((damage(&world) - 1.0).abs() < 1e-4, "{}", damage(&world));
    // A unit of saline in the eyes is a blink; less is not.
    dropped_into_eyes(&mut world, mob, 0.5);
    wait(&mut world, 1);
    assert!((damage(&world) - 1.5).abs() < 1e-4);
    dropped_into_eyes(&mut world, mob, 1.0);
    wait(&mut world, 1);
    assert!((damage(&world) - 1.5).abs() < 1e-4);
    assert!(!world.get::<ManualBlinking>(mob).unwrap().warn_dying);
    assert!(filter_invalid(&names(&["Blind", "Fluoride Stare"])) == names(&["Blind"]));
    assert!(remove_quirk(&mut world, mob, Quirk::FluorideStare));
    assert!(world.get::<ManualBlinking>(mob).is_none());
}

#[test]
fn touchy_examines_only_what_it_can_touch() {
    let mut world = World::new();
    world.init_resource::<Time>();
    world.init_resource::<ss13_world::SpatialIndex>();
    let mob = world.spawn((Stat::Conscious, TilePos::new(1, 1, 0))).id();
    let far = world.spawn(TilePos::new(4, 1, 0)).id();
    let near = world.spawn(TilePos::new(1, 1, 0)).id();
    let held = world.spawn(CarriedBy(mob)).id();
    assert!(!touchy_blocks(&world, mob, far));
    assert!(add_quirk(&mut world, mob, Quirk::Touchy, false, true));
    assert!(touchy_blocks(&world, mob, far));
    assert!(!touchy_blocks(&world, mob, near));
    assert!(!touchy_blocks(&world, mob, held));
    assert!(!touchy_blocks(&world, mob, mob));
}

#[test]
fn numb_feels_no_pain_and_sees_a_healthy_hud() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn((Stat::Conscious, Mood::default())).id();
    assert!(!crate::medical::surgery::analgesia(&world, mob));
    assert!(add_quirk(&mut world, mob, Quirk::Numb, false, true));
    assert!(crate::medical::surgery::analgesia(&world, mob));
    let healthy = |w: &World| {
        w.get::<crate::hallucination::ScrewyHud>(mob)
            .map_or(0, |h| h.healthy)
    };
    assert_eq!(healthy(&world), 1);
    // `MOOD_EVENT_PAIN` passes it by.
    mood::add_event(&mut world, mob, "back_pain", &events::BACK_PAIN);
    assert!(world.get::<Mood>(mob).unwrap().get("back_pain").is_none());
    assert!(remove_quirk(&mut world, mob, Quirk::Numb));
    assert_eq!(healthy(&world), 0);
    assert!(!crate::medical::surgery::analgesia(&world, mob));
    mood::add_event(&mut world, mob, "back_pain", &events::BACK_PAIN);
    assert!(world.get::<Mood>(mob).unwrap().get("back_pain").is_some());
}

#[test]
fn erratic_swaps_personalities_and_comes_back() {
    use crate::personality::Personality;
    use std::time::Duration;
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn((Stat::Conscious, Mood::default())).id();
    crate::personality::apply_to_mob(&mut world, mob, Personality::Apathetic);
    let base = world.get::<Mood>(mob).unwrap().personalities;
    assert!(add_quirk(&mut world, mob, Quirk::Erratic, false, true));
    let state = |w: &World| *w.get::<ErraticState>(mob).unwrap();
    assert_eq!(state(&world).base, base);
    // Not before 5 minutes.
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(4 * 60));
    process(&mut world, mob, Quirk::Erratic, 1.0);
    assert_eq!(state(&world).index, 0);
    // By 10 minutes the first swap is a random set.
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(7 * 60));
    process(&mut world, mob, Quirk::Erratic, 1.0);
    assert_eq!(state(&world).index, 1);
    let picked = world.get::<Mood>(mob).unwrap().personalities;
    let chosen: Vec<Personality> = crate::personality::PERSONALITIES
        .iter()
        .map(|d| d.personality)
        .filter(|p| picked & p.bit() != 0)
        .collect();
    for (i, &p) in chosen.iter().enumerate() {
        assert!(!crate::personality::is_incompatible(&chosen[i + 1..], p));
    }
    // The next one, 6 to 12 minutes later, is the base again.
    world
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(13 * 60));
    process(&mut world, mob, Quirk::Erratic, 1.0);
    assert_eq!(state(&world).index, 0);
    assert_eq!(world.get::<Mood>(mob).unwrap().personalities, base);
    assert!(remove_quirk(&mut world, mob, Quirk::Erratic));
    assert!(world.get::<ErraticState>(mob).is_none());
    assert_eq!(world.get::<Mood>(mob).unwrap().personalities, base);
}

#[test]
fn body_and_illness_quirks_answer_their_checks() {
    let mut world = World::new();
    world.init_resource::<Time>();
    let mob = world.spawn(Stat::Conscious).id();
    assert!(!immunodeficient(&world, mob) && !throwing_arm(&world, mob));
    assert!(!keen_nose(&world, mob));
    for quirk in [Quirk::Immunodeficiency, Quirk::ThrowingArm, Quirk::KeenNose] {
        assert!(add_quirk(&mut world, mob, quirk, false, true));
    }
    assert!(immunodeficient(&world, mob) && throwing_arm(&world, mob));
    assert!(keen_nose(&world, mob));
    assert_eq!(
        // The later of the two goes; a lone positive one would be over the points.
        filter_invalid(&names(&["Anosmia", "Keen Nose"])),
        names(&["Anosmia"])
    );
}
