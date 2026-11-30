use super::*;

#[test]
fn objectives_explain_and_complete() {
    let mut h = Heretic::new("k".into(), 0.0);
    assert!(!HereticObjective::PickPath.complete(&h));
    let minor = HereticObjective::MinorSacrifice { target: 4 };
    assert_eq!(
        minor.explanation(),
        "Принесите в жертву не менее 4 членов экипажа."
    );
    h.total_sacrifices = 4;
    assert!(minor.complete(&h));
    assert!(!HereticObjective::MajorSacrifice.complete(&h));
    h.high_value_sacrifices = 1;
    assert!(HereticObjective::MajorSacrifice.complete(&h));
    h.objectives = vec![minor, HereticObjective::MajorSacrifice];
    assert_eq!(h.can_ascend(), Ok(()));
    h.feast_of_owls = true;
    assert!(h.can_ascend().is_err());
}

#[test]
fn points_cross_the_aura_threshold() {
    let mut h = Heretic::new("k".into(), 0.0);
    assert_eq!(h.points, 1);
    assert!(!h.adjust_points(8));
    assert!(h.adjust_points(1), "nine gained is more than eight");
    assert_eq!(h.points, 10);
    h.adjust_points(-20);
    assert_eq!((h.points, h.knowledge_gained), (0, 9));
}

#[test]
fn influences_per_heretic_follow_tg() {
    let total = |n: u32| -> u32 {
        (1..=n)
            .map(|i| (NUM_INFLUENCES_PER_HERETIC + 1).saturating_sub(i).max(1))
            .sum()
    };
    assert_eq!(total(1), 5);
    assert_eq!(total(2), 9);
    assert_eq!(total(6), 5 + 4 + 3 + 2 + 1 + 1);
}

#[test]
fn the_heart_says_how_far() {
    let at = |x, y| TilePos::new(x, y, 1);
    assert_eq!(
        heart_message(at(1, 1), Some(at(5, 1)), false),
        "очень близко, east!"
    );
    assert_eq!(
        heart_message(at(1, 1), Some(at(1, 30)), false),
        "близко, north!"
    );
    assert_eq!(
        heart_message(at(50, 50), Some(at(10, 10)), true),
        "мертвы, далеко, southwest!"
    );
    assert_eq!(
        heart_message(at(1, 1), Some(TilePos::new(1, 1, 2)), false),
        "в другом мире!"
    );
    assert_eq!(
        heart_message(at(1, 1), Some(at(200, 1)), false),
        "очень далеко!"
    );
}

#[test]
fn ascension_text_fills_name_and_spooks() {
    let mut n = 0;
    let text = ascension_text(
        "%SPOOKY% Лорд %NAME% вознесся! %SPOOKY%",
        "Боб",
        || {
            n += 1;
            format!("<{n}>")
        },
    );
    assert_eq!(text, "<1> Лорд Боб вознесся! <2>");
}

#[test]
fn void_prison_skips_crates_and_the_lantern_unlit_candles() {
    let c = |path: &str| Candidate {
        thing: Entity::PLACEHOLDER,
        path: path.into(),
        stack: None,
    };
    let paths = |atoms: &[Candidate<Entity>]| -> Vec<String> {
        atoms.iter().map(|a| a.path.clone()).collect()
    };
    let mut atoms = vec![
        c("/obj/structure/closet"),
        c("/obj/structure/closet/crate/large"),
        c("/obj/structure/closet/body_bag"),
        c("/obj/item/restraints/handcuffs"),
    ];
    void::prison_atoms("/datum/heretic_knowledge/void_prison", &mut atoms);
    assert_eq!(
        paths(&atoms),
        ["/obj/structure/closet", "/obj/item/restraints/handcuffs"]
    );
    let mut candles = vec![
        c("/obj/item/flashlight/flare/candle"),
        c("/obj/item/flashlight/flare/candle/infinite"),
        c("/obj/item/flashlight/lamp"),
    ];
    lantern::lantern_atoms(
        "/datum/heretic_knowledge/nightwatchers_lantern",
        &mut candles,
    );
    assert_eq!(
        paths(&candles),
        [
            "/obj/item/flashlight/flare/candle/infinite",
            "/obj/item/flashlight/lamp"
        ]
    );
    // Other rituals keep their closets and candles.
    let mut kept = vec![c("/obj/structure/closet/crate")];
    void::prison_atoms("/datum/heretic_knowledge/armor/void", &mut kept);
    assert_eq!(kept.len(), 1);
}

#[test]
fn influences_give_nearby_heretics_xray_on_a_cooldown() {
    use crate::breath::{AlertCategory, Alerts};
    use ss13_net::sound::server::SendSound;
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .add_message::<SendSound>()
        .add_systems(Update, (influence_xray, expire_xray));
    let at = |x| TilePos::new(x, 1, 1);
    let heretic = app
        .world_mut()
        .spawn((Heretic::new("k".into(), 0.0), at(1), Alerts::default()))
        .id();
    let far = app
        .world_mut()
        .spawn((Heretic::new("f".into(), 0.0), at(30), Alerts::default()))
        .id();
    app.world_mut().spawn((at(8), Influence::default()));
    let has = |app: &App, e| app.world().get::<EldritchXray>(e).is_some();
    let alert = |app: &App| {
        app.world()
            .get::<Alerts>(heretic)
            .unwrap()
            .get(AlertCategory::TemporaryXray)
            .is_some()
    };
    let step = |app: &mut App, secs: f64, x: i32| {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f64(secs));
        app.world_mut().entity_mut(heretic).insert(at(x));
        app.update();
    };
    step(&mut app, 1.0, 1);
    assert!(has(&app, heretic) && alert(&app), "7 tiles away");
    assert!(!has(&app, far));
    step(&mut app, 11.0, 2);
    assert!(
        !has(&app, heretic) && !alert(&app),
        "10 s, then the cooldown"
    );
    step(&mut app, 180.0, 3);
    assert!(has(&app, heretic), "again after 3 minutes");
}
