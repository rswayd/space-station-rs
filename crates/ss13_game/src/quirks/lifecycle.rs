use super::*;

/// tg `has_quirk`.
pub fn has(world: &World, mob: Entity, quirk: Quirk) -> bool {
    world.get::<Quirks>(mob).is_some_and(|q| q.has(quirk))
}

/// tg `SSquirks.filter_invalid_quirks`: drops unknown names, blacklisted pairs and positive
/// quirks past the limit, then, while the point balance is positive (more spent than given),
/// positive quirks from the first on. Returns the same list when all of it is valid.
pub fn filter_invalid(names: &[String]) -> Vec<String> {
    let mut new: Vec<String> = Vec::new();
    let mut positive: Vec<(String, i32)> = Vec::new();
    let mut balance = -DEFAULT_QUIRK_POINTS;
    for name in names {
        let Some(quirk) = Quirk::by_name(name) else {
            continue;
        };
        let blacklisted = BLACKLIST.iter().any(|list| {
            list.contains(&quirk)
                && list
                    .iter()
                    .any(|other| *other != quirk && new.iter().any(|n| n == other.def().name))
        });
        if blacklisted {
            continue;
        }
        let value = quirk.def().value;
        if value > 0 {
            if positive.len() == MAX_POSITIVE_QUIRKS {
                continue;
            }
            positive.push((name.clone(), value));
        }
        balance += value;
        new.push(name.clone());
    }
    if balance > 0 {
        let mut left = balance;
        for (name, value) in positive {
            left -= value;
            new.retain(|n| *n != name);
            if left <= 0 {
                break;
            }
        }
    }
    new
}

/// tg `give_quirk`/`remove_quirk` of the preferences middleware: the change is kept only when
/// the result is valid as a whole. True if it was applied.
pub fn change_prefs(prefs: &mut QuirkPrefs, name: &str, give: bool) -> bool {
    let current = filter_invalid(&prefs.0);
    let new: Vec<String> = if give {
        let mut new = current.clone();
        if !new.iter().any(|n| n == name) {
            new.push(name.to_owned());
        }
        new
    } else {
        if !current.iter().any(|n| n == name) {
            return false;
        }
        current.iter().filter(|n| *n != name).cloned().collect()
    };
    if filter_invalid(&new) != new {
        return false;
    }
    prefs.0 = new;
    // A random `create_default_value`, rolled once: `random_color()` of a colour option,
    // `pick(get_choices())` of a choiced one.
    if give && let Some(quirk) = Quirk::by_name(name) {
        for option in OPTIONS
            .iter()
            .filter(|o| o.quirk == quirk && o.default.is_empty())
        {
            if prefs.1.iter().all(|(k, _)| k != option.key) {
                let mut rng = CombatRng::default();
                let value = if option.choices.is_empty() {
                    format!("#{:06x}", rng.range(0, 0xff_ffff))
                } else {
                    option.choices[rng.range(0, option.choices.len() as u32 - 1) as usize]
                        .to_owned()
                };
                prefs.1.push((option.key.to_owned(), value));
            }
        }
    }
    true
}

/// The menu entries of `quirk`'s customization options (its static data).
pub fn option_infos(quirk: Quirk) -> Vec<crate::lobby::QuirkOptionInfo> {
    OPTIONS
        .iter()
        .filter(|o| o.quirk == quirk)
        .map(|o| crate::lobby::QuirkOptionInfo {
            key: o.key.to_owned(),
            name: o.name.to_owned(),
            choices: o.choices.iter().map(|c| (*c).to_owned()).collect(),
            default: o.default.to_owned(),
        })
        .collect()
}

/// tg `set_preference` of a quirk's option: refused unless its quirk is chosen (`is_accessible`)
/// and the value is one of its choices (a colour: any `#rrggbb`, `sanitize_hexcolor`). True if
/// it was applied.
pub fn set_option(prefs: &mut QuirkPrefs, key: &str, value: &str) -> bool {
    let Some(option) = OPTIONS.iter().find(|o| o.key == key) else {
        return false;
    };
    if !prefs.0.iter().any(|n| n == option.quirk.def().name) {
        return false;
    }
    let value = if option.choices.is_empty() {
        match ss13_tgui::interfaces::color_picker::sanitize_hex(value) {
            Some(v) => v,
            None => return false,
        }
    } else if option.choices.contains(&value) {
        value.to_owned()
    } else {
        return false;
    };
    match prefs.1.iter_mut().find(|(k, _)| k == key) {
        Some((_, v)) => *v = value,
        None => prefs.1.push((key.to_owned(), value)),
    }
    true
}

/// tg's colour preference input: the colour picker for the option `key` of a chosen quirk.
pub fn ask_color(commands: &mut Commands, client: Entity, prefs: &QuirkPrefs, key: &str) {
    use ss13_tgui::prompt::{Ask, PromptKind, ask};
    let Some(option) = OPTIONS
        .iter()
        .find(|o| o.key == key && o.choices.is_empty())
    else {
        return;
    };
    if !prefs.0.iter().any(|n| n == option.quirk.def().name) {
        return;
    }
    let default = prefs
        .option(key)
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "#ffffff".to_owned());
    let prompt = ask(
        commands,
        Ask::new(
            client,
            client,
            option.name,
            option.name,
            PromptKind::Color {
                default,
                autofocus: true,
            },
        ),
    );
    commands
        .entity(prompt)
        .insert(QuirkColorPrompt(key.to_owned()));
}

/// A colour option's prompt (tg's colour preference input), answered by [`color_answers`].
#[derive(Component, Clone, Debug)]
pub struct QuirkColorPrompt(pub String);

/// The picked colour of a [`QuirkColorPrompt`] into the client's options.
pub(super) fn color_answers(
    world: &mut World,
    mut cursor: Local<bevy::ecs::message::MessageCursor<ss13_tgui::prompt::PromptAnswered>>,
) {
    use ss13_tgui::prompt::{PromptAnswer, PromptAnswered};
    let Some(messages) = world.get_resource::<Messages<PromptAnswered>>() else {
        return;
    };
    let answers: Vec<(Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(messages)
        .map(|a| (a.prompt, a.client, a.answer.clone()))
        .collect();
    for (prompt, client, answer) in answers {
        let Some(key) = world.get::<QuirkColorPrompt>(prompt).map(|p| p.0.clone()) else {
            continue;
        };
        let Some(PromptAnswer::Color(color)) = answer else {
            continue;
        };
        if let Some(mut prefs) = world.get_mut::<QuirkPrefs>(client) {
            let mut new = prefs.clone();
            if set_option(&mut new, &key, &color) {
                *prefs = new;
            }
        }
    }
}

/// `read_preference` of a quirk option through `client_source ||= quirk_holder.client`: the
/// value set in the controlling client's menu (or its default); None without a client.
pub(super) fn choice(world: &World, mob: Entity, key: &str) -> Option<String> {
    let client = world.get::<PlayerMob>(mob)?.client;
    world.get::<QuirkPrefs>(client)?.option(key)
}

/// [`choice`] as an index into the option's list without "Random" (the `GLOB` list order);
/// None for "Random" or without a client.
pub(super) fn chosen_index(world: &World, mob: Entity, key: &str) -> Option<usize> {
    let value = choice(world, mob, key)?;
    let option = OPTIONS.iter().find(|o| o.key == key)?;
    option
        .choices
        .iter()
        .filter(|c| **c != "Random")
        .position(|c| *c == value)
}

/// [`choice`] of a colour option as RGBA; None for an unset random default or no client.
pub(super) fn chosen_color(world: &World, mob: Entity, key: &str) -> Option<[u8; 4]> {
    let [r, g, b] = ss13_tgui::interfaces::job_selection::parse_hex(&choice(world, mob, key)?)?;
    Some([r, g, b, 255])
}

/// `RANDOM_QUIRK_BONUS`, `MINIMUM_RANDOM_QUIRKS`.
const RANDOM_QUIRK_BONUS: i32 = 3;
const MINIMUM_RANDOM_QUIRKS: i32 = 3;

/// tg `SSquirks.randomise_quirks` (eigenstasium's new self): a random set of about as many
/// quirks as the mob has, balanced towards zero points with negative, then positive ones; the
/// quirks kept stay, the others go, the new ones are added.
// tg skips "blacklisted" quirks with `quirk in GLOB.quirk_blacklist` (never true: a list of
// lists), picks the balancing quirks from every quirk and lets `!value < 0` through any of them;
// the intent is ported: no conflicting picks, no repeats, only negative then positive ones.
pub fn randomise_quirks(world: &mut World, mob: Entity) {
    let current: Vec<Quirk> = world
        .get::<Quirks>(mob)
        .map(|q| q.0.clone())
        .unwrap_or_default();
    let mut to_add = {
        let mut rng = world.get_resource_or_init::<CombatRng>();
        random_quirk_set(current.len(), &mut rng)
    };
    for quirk in current {
        if let Some(i) = to_add.iter().position(|q| *q == quirk) {
            to_add.remove(i);
            continue;
        }
        remove_quirk(world, mob, quirk);
    }
    for quirk in to_add {
        add_quirk(world, mob, quirk, true, true);
    }
}

/// The pick of [`randomise_quirks`] for a mob with `held` quirks.
pub fn random_quirk_set(held: usize, rng: &mut CombatRng) -> Vec<Quirk> {
    let spread = rng.range(0, 2 * RANDOM_QUIRK_BONUS as u32) as i32 - RANDOM_QUIRK_BONUS;
    let bonus = (held as i32 + spread).max(MINIMUM_RANDOM_QUIRKS) as usize;
    let mut possible: Vec<Quirk> = QUIRKS.iter().map(|d| d.quirk).collect();
    let mut to_add: Vec<Quirk> = Vec::new();
    let (mut good, mut score) = (0, 0);
    let conflicts = |to_add: &[Quirk], quirk: Quirk| {
        BLACKLIST
            .iter()
            .any(|list| list.contains(&quirk) && to_add.iter().any(|q| list.contains(q)))
    };
    let mut take = |possible: &mut Vec<Quirk>| {
        let i = rng.range(0, possible.len() as u32 - 1) as usize;
        possible.swap_remove(i)
    };
    while to_add.len() < bonus && !possible.is_empty() {
        let quirk = take(&mut possible);
        if conflicts(&to_add, quirk) {
            continue;
        }
        let value = quirk.def().value;
        if value > 0 {
            good += 1;
        }
        score += value;
        to_add.push(quirk);
    }
    while score > 0 && !possible.is_empty() {
        let quirk = take(&mut possible);
        let value = quirk.def().value;
        if value >= 0 || conflicts(&to_add, quirk) {
            continue;
        }
        score += value;
        to_add.push(quirk);
    }
    while score < 0 && good <= MAX_POSITIVE_QUIRKS && !possible.is_empty() {
        let quirk = take(&mut possible);
        let value = quirk.def().value;
        if value <= 0 || conflicts(&to_add, quirk) {
            continue;
        }
        good += 1;
        score += value;
        to_add.push(quirk);
    }
    to_add
}

/// tg `AssignQuirks`: the client's chosen quirks onto its new human, silently, with their items.
pub fn assign(world: &mut World, client: Entity, mob: Entity) {
    let Some(prefs) = world.get::<QuirkPrefs>(client) else {
        return;
    };
    let names = filter_invalid(&prefs.0);
    for name in names {
        if let Some(quirk) = Quirk::by_name(&name) {
            add_quirk(world, mob, quirk, false, true);
        }
    }
}

pub(super) fn tell_mob(world: &mut World, mob: Entity, (span, text): (Span, &str)) {
    crate::tools::tell_mob(world, mob, span, text);
}

/// tg `add_quirk` -> `add_to_holder`: false if the mob has it already. `announce`: the gain
/// line; `unique`: the one-time effects (items).
pub fn add_quirk(
    world: &mut World,
    mob: Entity,
    quirk: Quirk,
    announce: bool,
    unique: bool,
) -> bool {
    if world.get_entity(mob).is_err() || has(world, mob, quirk) {
        return false;
    }
    match world.get_mut::<Quirks>(mob) {
        Some(mut quirks) => quirks.0.push(quirk),
        None => {
            world.entity_mut(mob).insert(Quirks(vec![quirk]));
        }
    }
    let def = quirk.def();
    info!("{mob} gained the quirk {}", def.path);
    // `add`.
    match quirk {
        Quirk::Hypersensitive => {
            if let Some(mut mood) = world.get_mut::<Mood>(mob) {
                mood.mood_modifier += 0.5;
                mood.update_mood();
            }
        }
        Quirk::Unstable => {
            if let Some(mut mood) = world.get_mut::<Mood>(mob) {
                mood.unstable = true;
            }
        }
        Quirk::Mute | Quirk::Pacifist | Quirk::SoftSpoken | Quirk::Monochromacy => {
            traumas::refresh(world, mob)
        }
        Quirk::Bilingual => bilingual(world, mob),
        Quirk::Csl => csl(world, mob, true),
        Quirk::Foreigner => foreigner(world, mob, true),
        Quirk::Bald => {
            let (covered, wig) = head_cover(world, mob);
            let old_hair = world
                .get_mut::<crate::human::HumanLook>(mob)
                .map(|mut look| look.hair_style.take());
            if let Some(old_hair) = old_hair {
                world.entity_mut(mob).insert(BaldHead {
                    old_hair,
                    covered,
                    wig,
                });
                crate::inventory::refresh_look(world, mob);
            }
        }
        Quirk::BodyPurist => update_cybernetics(world, mob),
        Quirk::Numb => numb_hud(world, mob, true),
        Quirk::Erratic => erratic_add(world, mob),
        Quirk::Junkie | Quirk::Smoker | Quirk::Alcoholic => addict_add(world, mob, quirk),
        Quirk::MedicineAllergy | Quirk::FoodAllergy => allergy_add(world, mob, quirk),
        // `post_add`: the policy line.
        Quirk::Pyromania => tell_mob(
            world,
            mob,
            (
                Span::Info,
                "Обратите внимание: наличие черты pyromania не даёт вам никаких дополнительных \
                 прав на устраивание поджогов.",
            ),
        ),
        Quirk::Phobia => phobia(world, mob),
        Quirk::FluorideStare => fluoride_stare(world, mob),
        // `heterochromatic/add`: the chosen colour; nothing without a client.
        Quirk::Heterochromatic => {
            if let Some([r, g, b, _]) = chosen_color(world, mob, "heterochromatic") {
                set_right_eye(world, mob, Some([r, g, b]));
            }
        }
        Quirk::Monophobia => gain_absolute(world, mob, Kind::Monophobia),
        Quirk::Narcolepsy => gain_absolute(world, mob, Kind::Narcolepsy { permanent: true }),
        // `post_add`: the gamer starts off quelled.
        Quirk::Gamer => gamer_timer(world, mob),
        // `evil/post_add`: the policy line.
        Quirk::Evil => tell_mob(
            world,
            mob,
            (
                Span::Info,
                "Обратите внимание, что несмотря на то, что вы можете быть fundamentally evil, \
                 это НЕ даёт вам никаких дополнительных прав нападать на людей или сеять хаос.",
            ),
        ),
        // `chip_connector/post_add`: the description, in bold.
        Quirk::ChipConnector => tell_mob(world, mob, (Span::BoldWarning, def.desc)),
        Quirk::SocialAnxiety => {
            let mood_mod = anxiety_mood_mod(world, mob);
            world.entity_mut(mob).insert(ss13_chat::speech::Anxiety {
                mood_mod,
                dumb_thing: true,
            });
        }
        // `/datum/brain_trauma/severe/paralysis/hemiplegic` of the chosen side, else a random one.
        Quirk::Hemiplegic => {
            let side = match choice(world, mob, "hemiplegic").as_deref() {
                Some("Left Side") => Paralysis::Left,
                Some("Right Side") => Paralysis::Right,
                _ if world.get_resource_or_init::<CombatRng>().chance(50.0) => Paralysis::Left,
                _ => Paralysis::Right,
            };
            if let Some(brain) = organs::organ(world, mob, Slot::Brain) {
                traumas::gain(
                    world,
                    brain,
                    Kind::Paralysis(side),
                    Some(Resilience::Absolute),
                );
            }
        }
        // `/datum/brain_trauma/severe/paralysis/paraplegic`, `TRAUMA_RESILIENCE_ABSOLUTE`.
        Quirk::Paraplegic => {
            if let Some(brain) = organs::organ(world, mob, Slot::Brain) {
                traumas::gain(
                    world,
                    brain,
                    Kind::Paralysis(Paralysis::Legs),
                    Some(Resilience::Absolute),
                );
            }
        }
        _ => {}
    }
    if announce && let Some(gain) = def.gain {
        tell_mob(world, mob, gain);
    }
    if unique {
        match quirk {
            // The blindfold in the `blindfold_color` colour (`add_atom_colour`).
            Quirk::Blind => {
                if let Some(blindfold) = spawn_item(world, BLINDFOLD) {
                    if let Some(color) = chosen_color(world, mob, "blindfold_color")
                        && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(blindfold)
                    {
                        look.color = Some(color);
                    }
                    place_item(world, mob, blindfold, &[Location::Eyes, Location::Hands]);
                }
            }
            // The chosen `GLOB.nearsighted_glasses`: "Random" picks one, no client gives the
            // regular pair.
            Quirk::Nearsighted => {
                let glasses = match choice(world, mob, "glasses") {
                    None => GLASSES,
                    Some(_) => match chosen_index(world, mob, "glasses") {
                        Some(i) => NEARSIGHTED_GLASSES[i],
                        None => {
                            let last = NEARSIGHTED_GLASSES.len() as u32 - 1;
                            let i = world.get_resource_or_init::<CombatRng>().range(0, last);
                            NEARSIGHTED_GLASSES[i as usize]
                        }
                    },
                };
                give_item(
                    world,
                    mob,
                    glasses,
                    &[Location::Eyes, Location::Backpack, Location::Hands],
                );
            }
            Quirk::Deaf => {
                give_item(world, mob, DEAF_PIN, &[Location::Backpack, Location::Hands]);
            }
            Quirk::Limper => {
                give_item(world, mob, CANE, &[Location::Hands, Location::Backpack]);
            }
            Quirk::TinMan => tin_man(world, mob),
            Quirk::Photographer => photographer(world, mob),
            Quirk::Immunodeficiency => {
                give_item(
                    world,
                    mob,
                    SURGICAL_MASK,
                    &[Location::Mask, Location::Backpack, Location::Hands],
                );
                give_item(
                    world,
                    mob,
                    IMMUNE_BOOSTERS,
                    &[
                        Location::LeftPocket,
                        Location::RightPocket,
                        Location::Backpack,
                        Location::Hands,
                    ],
                );
            }
            Quirk::FluorideStare => {
                for path in [SALINE_BOTTLE, DROPPER] {
                    give_item(
                        world,
                        mob,
                        path,
                        &[
                            Location::LeftPocket,
                            Location::RightPocket,
                            Location::Backpack,
                            Location::Hands,
                        ],
                    );
                }
            }
            // `bald/add_unique`: a natural wig, on the head if it is bare.
            // shortcut: the wig keeps no hairstyle and a job hat is not moved onto it
            // (`hat_stabilizer`): wigs are not modelled (clothing group).
            Quirk::Bald => {
                give_item(
                    world,
                    mob,
                    NATURAL_WIG,
                    &[Location::Head, Location::Backpack, Location::Hands],
                );
            }
            Quirk::Narcolepsy => {
                if let Some(bottle) = spawn_item(world, STIMULANT_BOTTLE) {
                    let at = place_item(
                        world,
                        mob,
                        bottle,
                        &[
                            Location::Backpack,
                            Location::LeftPocket,
                            Location::RightPocket,
                            Location::Hands,
                        ],
                    );
                    let name = crate::security::name_of(world, bottle);
                    tell_mob(
                        world,
                        mob,
                        (
                            Span::BoldNotice,
                            &format!(
                                "У вас есть {name} {at}. Дано вам, чтобы помочь не заснуть в эту \
                                 смену..."
                            ),
                        ),
                    );
                }
            }
            Quirk::ChipConnector => chip_connector(world, mob),
            Quirk::Chipped => chipped(world, mob),
            Quirk::Junkie | Quirk::Smoker | Quirk::Alcoholic => addict_items(world, mob, quirk),
            Quirk::MedicineAllergy | Quirk::FoodAllergy => allergy_items(world, mob, quirk),
            // `set_painting_tool_color(paint_color)`.
            Quirk::Tagger => {
                if let Some(can) = spawn_item(world, SPRAYCAN) {
                    world.flush();
                    if let Some(color) = chosen_color(world, mob, "paint_color")
                        && let Some(mut crayon) = world.get_mut::<crate::crayons::Crayon>(can)
                    {
                        crayon.color = color;
                    }
                    place_item(world, mob, can, &[Location::Backpack, Location::Hands]);
                }
            }
            Quirk::ClownEnjoyer | Quirk::MimeFan | Quirk::Musician => {
                let path = match quirk {
                    Quirk::ClownEnjoyer => CLOWN_PIN,
                    Quirk::MimeFan => MIME_PIN,
                    _ => MUSIC_BEACON,
                };
                give_item(world, mob, path, &[Location::Backpack, Location::Hands]);
            }
            Quirk::BrainTumor => {
                if let Some(at) = give_item(
                    world,
                    mob,
                    MANNITOL_BOTTLE,
                    &[
                        Location::LeftPocket,
                        Location::RightPocket,
                        Location::Backpack,
                        Location::Hands,
                    ],
                ) {
                    let text = format!(
                        "У вас есть баночка таблеток маннитола {at}. Они помогут вам выжить, пока \
                         вы не получите запас лекарств. Не полагайтесь на них слишком сильно!"
                    );
                    if let Some(client) = world.get::<PlayerMob>(mob).map(|p| p.client) {
                        crate::tools::tell(world, client, Span::BoldNotice, text);
                    }
                }
            }
            _ => {}
        }
    }
    true
}

/// `/datum/quirk/bilingual/add` with the "Random" language preference: one roundstart species
/// language, or Galactic Uncommon when that one is already known.
// shortcut: no language, "speakable" or skill preferences (always spoken and understood).
pub(super) fn bilingual(world: &mut World, mob: Entity) {
    use ss13_chat::language::{ALL, LanguageHolder, LanguageId, LanguageSource};
    let pool = crate::species::uncommon_roundstart_languages();
    if pool.is_empty() {
        return;
    }
    let pick = {
        let mut rng = world.get_resource_or_init::<CombatRng>();
        pool[rng.range(0, pool.len() as u32 - 1) as usize]
    };
    let knows = |w: &World, l: LanguageId| {
        ss13_chat::language::understanding(w.get::<LanguageHolder>(mob), false, l)
            >= ss13_chat::language::FULL
    };
    let mut language = pick;
    if knows(world, language) {
        language = LanguageId::Uncommon;
        let text = if knows(world, language) {
            "Вы уже знакомы с данной чертой в своих предпочтениях, поэтому не стали изучать ее."
        } else {
            "Вы уже знакомы с данной чертой в своих предпочтениях, поэтому вместо нее вы выучили \
             старогалактический."
        };
        if let Some(client) = world.get::<PlayerMob>(mob).map(|p| p.client) {
            crate::tools::tell(world, client, Span::BoldNotice, text);
        }
        if knows(world, language) {
            return;
        }
    }
    ss13_chat::language::edit_holder(world, mob, |h| {
        h.grant(language, ALL, LanguageSource::Quirk);
    });
}

/// tg `remove_quirk`: false if the mob does not have it.
pub fn remove_quirk(world: &mut World, mob: Entity, quirk: Quirk) -> bool {
    let Some(mut quirks) = world.get_mut::<Quirks>(mob) else {
        return false;
    };
    let Some(i) = quirks.0.iter().position(|q| *q == quirk) else {
        return false;
    };
    quirks.0.remove(i);
    match quirk {
        Quirk::Hypersensitive => {
            if let Some(mut mood) = world.get_mut::<Mood>(mob) {
                mood.mood_modifier -= 0.5;
                mood.update_mood();
            }
        }
        Quirk::Unstable => {
            if let Some(mut mood) = world.get_mut::<Mood>(mob) {
                mood.unstable = false;
            }
        }
        Quirk::Jolly => mood::clear_event(world, mob, "jolly"),
        Quirk::Numb => numb_hud(world, mob, false),
        Quirk::Erratic => erratic_remove(world, mob),
        Quirk::Depression => mood::clear_event(world, mob, "depression"),
        Quirk::BadBack => mood::clear_event(world, mob, "back_pain"),
        Quirk::Mute | Quirk::Pacifist | Quirk::SoftSpoken | Quirk::Monochromacy => {
            traumas::refresh(world, mob)
        }
        Quirk::Csl => csl(world, mob, false),
        Quirk::Foreigner => foreigner(world, mob, false),
        Quirk::Phobia => cure_type(world, mob, Kind::Phobia(0)),
        Quirk::FluorideStare => {
            world.entity_mut(mob).remove::<ManualBlinking>();
        }
        Quirk::Heterochromatic => set_right_eye(world, mob, None),
        Quirk::Monophobia => cure_type(world, mob, Kind::Monophobia),
        Quirk::Narcolepsy => cure_type(world, mob, Kind::Narcolepsy { permanent: true }),
        Quirk::Gamer => {
            world.entity_mut(mob).remove::<GamerWithdrawal>();
        }
        Quirk::SocialAnxiety => {
            world.entity_mut(mob).remove::<ss13_chat::speech::Anxiety>();
        }
        Quirk::ClownEnjoyer => mood::clear_event(world, mob, "clown_enjoyer_pin"),
        Quirk::MimeFan => mood::clear_event(world, mob, "mime_fan_pin"),
        Quirk::Pyromania => {
            world.entity_mut(mob).remove::<LastFireSize>();
            mood::clear_event(world, mob, "pyromania_fire");
        }
        Quirk::MedicineAllergy | Quirk::FoodAllergy => {
            if let Some(mut allergies) = world.get_mut::<Allergies>(mob) {
                if quirk == Quirk::MedicineAllergy {
                    allergies.medicines.clear();
                } else {
                    allergies.foods = 0;
                }
            }
        }
        // `/datum/quirk/item_quirk/addict/remove`: every addiction goes.
        Quirk::Junkie | Quirk::Smoker | Quirk::Alcoholic => {
            if let Some(mut addicts) = world.get_mut::<AddictQuirks>(mob) {
                addicts.0.retain(|a| a.quirk != quirk);
            }
            for a in crate::addictions::Addiction::ALL {
                crate::addictions::remove_points(
                    world,
                    mob,
                    a,
                    crate::addictions::MAX_ADDICTION_POINTS,
                );
            }
        }
        Quirk::BodyPurist => {
            world.entity_mut(mob).remove::<Cybernetics>();
            mood::clear_event(world, mob, "body_purist");
        }
        Quirk::Bald => {
            mood::clear_event(world, mob, "bad_hair_day");
            let bald = world.entity_mut(mob).take::<BaldHead>();
            let restored = bald.is_some_and(|bald| {
                world
                    .get_mut::<crate::human::HumanLook>(mob)
                    .is_some_and(|mut look| {
                        let bald_now = look.hair_style.is_none();
                        if bald_now {
                            look.hair_style = bald.old_hair;
                        }
                        bald_now
                    })
            });
            if restored {
                crate::inventory::refresh_look(world, mob);
            }
        }
        // `chip_connector/remove`, `chipped/remove`: `qdel` of the implant or the chip.
        Quirk::ChipConnector | Quirk::Chipped => {
            let held = world.get::<QuirkChips>(mob).copied().unwrap_or_default();
            let gone = if quirk == Quirk::ChipConnector {
                held.connector
            } else {
                held.chip
            };
            if let Some(mut chips) = world.get_mut::<QuirkChips>(mob) {
                if quirk == Quirk::ChipConnector {
                    chips.connector = None;
                } else {
                    chips.chip = None;
                }
            }
            if let Some(e) = gone.filter(|&e| world.get_entity(e).is_ok()) {
                if quirk == Quirk::ChipConnector {
                    crate::medical::cyberimps::remove(world, e);
                } else {
                    crate::skillchips::remove(world, e, true);
                }
                world.despawn(e);
            }
        }
        // `remove_all_languages(LANGUAGE_QUIRK)`, `remove_all_partial_languages(LANGUAGE_QUIRK)`.
        Quirk::Bilingual => {
            if let Some(mut holder) = world.get_mut::<ss13_chat::language::LanguageHolder>(mob) {
                holder.remove_all(Some(ss13_chat::language::LanguageSource::Quirk));
            }
        }
        _ => {}
    }
    if let Some(lose) = quirk.def().lose {
        tell_mob(world, mob, lose);
    }
    true
}

/// `photographer/add_unique`: the personal photo album with the holder's name and a camera.
// shortcut: the album keeps no photos between rounds (`persistence_load`, persistence is done
// last).
pub(super) fn photographer(world: &mut World, mob: Entity) {
    if let Some(album) = spawn_item(world, PHOTO_ALBUM) {
        let name = format!("Фотоальбом {}", crate::security::name_of(world, mob));
        if let Some(mut dm) = world.get_mut::<ss13_mapload::DmName>(album) {
            dm.name = name;
        }
        place_item(world, mob, album, &[Location::Backpack, Location::Hands]);
    }
    give_item(
        world,
        mob,
        CAMERA,
        &[
            Location::Neck,
            Location::LeftPocket,
            Location::RightPocket,
            Location::Backpack,
            Location::Hands,
        ],
    );
}

/// `chip_connector/add_unique`: a connector implant goes in (`special`).
pub(super) fn chip_connector(world: &mut World, mob: Entity) {
    use crate::medical::cyberimps::{ImplantSlot, insert, spawn_implant};
    let Some(implant) = spawn_implant(world, crate::skillchips::CHIP_CONNECTOR) else {
        return;
    };
    if !insert(world, implant, mob, ImplantSlot::Cns) {
        world.despawn(implant);
        return;
    }
    let mut chips = world.get::<QuirkChips>(mob).copied().unwrap_or_default();
    chips.connector = Some(implant);
    world.entity_mut(mob).insert(chips);
}

/// `chipped/add_unique`: the chosen chip of `GLOB.quirk_chipped_choice` (a random one for
/// "Random" or no client), forced in and activated with its message.
pub(super) fn chipped(world: &mut World, mob: Entity) {
    use crate::skillchips::{CHIPPED_CHOICES, Skillchip, def_of, implant, try_activate};
    let last = (CHIPPED_CHOICES.len() - 1) as u32;
    let index = chosen_index(world, mob, "chipped")
        .unwrap_or_else(|| world.get_resource_or_init::<CombatRng>().range(0, last) as usize);
    let path = CHIPPED_CHOICES[index];
    let Some(chip) = crate::construction::spawn_detached(world, path) else {
        return;
    };
    if world.get::<Skillchip>(chip).is_none()
        && let Some(def) = def_of(path)
    {
        world.entity_mut(chip).insert(Skillchip::new(def));
    }
    if implant(world, mob, chip, true).is_err() {
        world.despawn(chip);
        return;
    }
    try_activate(world, chip, false, true);
    let mut chips = world.get::<QuirkChips>(mob).copied().unwrap_or_default();
    chips.chip = Some(chip);
    world.entity_mut(mob).insert(chips);
}
