//! The brain lying around as an item, after tg `brain_item.dm`: its examine (whether a mind is
//! still in it, the mannitol hint, its size), mannitol poured on it from an open container
//! (2 damage healed per unit, the solution used up in proportion), anything with force hitting
//! it (it fails: "they're pretty fragile"), and a brain pushed into a carbon's empty head.
// The `brain_damage` moodlet from 60 damage is [`damage_mood`].
// The damage filter is a tint of the brain's colour ([`look`]).
// shortcut: no out-of-step blinking from 60 damage (eyelid animation is the eyes'); the brainmob of a bare brain takes no damage, so "far
// too damaged" never comes up. Washing a brain smooth is the washing machine's.

use bevy::prelude::*;
use ss13_shared::chat::Span;

use super::organs::{self, Organ, OrganOf, Slot};
use crate::chem::{Chem, Reagents};
use crate::examine::Line;
use crate::obj_damage::is_under;
use crate::tools::{Actor, tell_mob};

const MANNITOL: &str = "/datum/reagent/medicine/mannitol";
/// "Repair via mannitol": the pour takes 3 s.
const POUR_DS: f32 = 30.0;

/// The brain types' `brain_size`.
fn brain_size(path: &str) -> f32 {
    if is_under(path, "/obj/item/organ/brain/felinid") {
        0.8
    } else if is_under(path, "/obj/item/organ/brain/abductor") {
        1.3
    } else {
        1.0
    }
}

/// The brain types' `shade_color` (the pour's "slightly brighter shade").
fn shade_color(path: &str) -> Option<&'static str> {
    const SHADES: [(&str, Option<&str>); 4] = [
        ("/obj/item/organ/brain/alien", Some("green")),
        ("/obj/item/organ/brain/golem", Some("teal")),
        ("/obj/item/organ/brain/lustrous", None),
        ("/obj/item/organ/brain/abductor", Some("grey")),
    ];
    SHADES
        .iter()
        .find(|(root, _)| is_under(path, root))
        .map_or(Some("pink"), |&(_, shade)| shade)
}

fn loose_brain(world: &World, target: Entity) -> Option<&Organ> {
    world
        .get::<Organ>(target)
        .filter(|o| o.slot == Slot::Brain && world.get::<OrganOf>(target).is_none())
}

/// `brainmob && (brainmob.client || brainmob.get_ghost())`: a mind is still in the brain.
fn has_mind(world: &World, brain: Entity) -> bool {
    let Some(mob) = world.get::<super::brainmob::Occupant>(brain).map(|o| o.0) else {
        return false;
    };
    if world.get::<crate::server::PlayerMob>(mob).is_some() {
        return true;
    }
    let mut ghosts = world.try_query::<&crate::ghost::Ghost>();
    ghosts
        .as_mut()
        .is_some_and(|q| q.iter(world).any(|g| g.body == Some(mob)))
}

/// `brain/examine` past the skillchips (`crate::skillchips`): `brain_damage_examine` and the size.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<Line>) {
    let Some(brain) = loose_brain(world, target) else {
        return;
    };
    let text = if world.get::<crate::round::Suicided>(target).is_some() {
        "It's started turning slightly grey. They must not have been able to handle the stress \
         of it all."
    } else if has_mind(world, target) {
        if brain.failing {
            "It seems to still have a bit of energy within it, but it's rather damaged... You may \
             be able to restore it with some mannitol."
        } else if brain.damage >= organs::BRAIN_DAMAGE_DEATH * 0.5 {
            "You can feel the small spark of life still left in this one, but it's got some \
             bruises. You may be able to restore it with some mannitol."
        } else {
            "You can feel the small spark of life still left in this one."
        }
    } else {
        "This one is completely devoid of life."
    };
    lines.push((Span::Info, text.to_owned()));
    let size = brain_size(&brain.path);
    if size < 1.0 {
        lines.push((
            Span::Notice,
            "It is a bit on the smaller side...".to_owned(),
        ));
    } else if size > 1.0 {
        lines.push((Span::Notice, "It is bigger than average...".to_owned()));
    }
}

/// `check_for_repair`: a damaged organic brain and a drainable container with mannitol start
/// the 3 s pour. True when the click is taken.
pub fn start_repair(world: &mut World, actor: Actor, held: Entity, target: Entity) -> bool {
    let Some(brain) = loose_brain(world, target) else {
        return false;
    };
    if brain.damage <= 0.0 || brain.robotic {
        return false;
    }
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return false;
    };
    let has_mannitol = chem.id(MANNITOL).is_some_and(|id| {
        world.get::<Reagents>(held).is_some_and(|r| {
            r.0.flags & ss13_reagents::flags::DRAINABLE != 0 && r.0.amount(id) > 0.0
        })
    });
    if !has_mannitol {
        return false;
    }
    let (user, brain_name, tool) = (
        super::name_of(world, actor.mob),
        crate::examine::name_of(world, target),
        crate::examine::name_of(world, held),
    );
    super::visible(
        world,
        actor.mob,
        &format!("You start to slowly pour the contents of {tool} onto {brain_name}."),
        &format!("{user} starts to slowly pour the contents of {tool} onto {brain_name}."),
        Span::Notice,
    );
    crate::tools::do_after(
        world,
        actor,
        target,
        POUR_DS,
        0,
        crate::construction::Job::Medical(super::MedJob::PourMannitol),
    );
    true
}

/// The end of the pour: 2 damage healed per unit of mannitol, and only as much of the solution
/// used as that took.
pub fn finish_repair(world: &mut World, actor: Actor, brain: Entity) {
    let Some(held) = actor.item else {
        return;
    };
    let Some(state) = loose_brain(world, brain).cloned() else {
        return;
    };
    let Some(chem) = world.get_resource::<Chem>().map(|c| c.0.clone()) else {
        return;
    };
    let Some(id) = chem.id(MANNITOL) else {
        return;
    };
    let Some(mut holder) = world.get::<Reagents>(held).map(|r| r.0.clone()) else {
        return;
    };
    let amount = holder.amount(id);
    if amount <= 0.0 || state.damage <= 0.0 {
        return;
    }
    let (user, name, tool) = (
        super::name_of(world, actor.mob),
        crate::examine::name_of(world, brain),
        crate::examine::name_of(world, held),
    );
    let shade = shade_color(&state.path)
        .map(|s| format!(" and turn a slightly brighter shade of {s}"))
        .unwrap_or_default();
    super::visible(
        world,
        actor.mob,
        &format!(
            "You pour the contents of {tool} onto {name}, causing it to reform its original \
             shape{shade}."
        ),
        &format!(
            "{user} pours the contents of {tool} onto {name}, causing it to reform its original \
             shape{shade}."
        ),
        Span::Notice,
    );
    let heal_to = (state.damage - amount * 2.0).max(0.0);
    let used = (holder.total_volume / amount * (state.damage - heal_to) * 0.5).ceil();
    holder.remove_all(used);
    world.entity_mut(held).insert(Reagents(holder));
    if let Some(mut organ) = world.get::<Organ>(brain).cloned() {
        organ.set_damage(heal_to);
        world.entity_mut(brain).insert(organ);
    }
}

/// `brain/attackby`: anything with force (not `NOBLUDGEON`) fails the brain lying around.
pub fn hit(world: &mut World, actor: Actor, held: Entity, target: Entity) -> bool {
    /// `NOBLUDGEON` of `item_flags`.
    const NOBLUDGEON: u32 = 1 << 6;
    if loose_brain(world, target).is_none() {
        return false;
    }
    let Some(item) = world.get::<ss13_mapload::DmItem>(held) else {
        return false;
    };
    if item.force == 0.0 || item.item_flags & NOBLUDGEON != 0 {
        return false;
    }
    if let Some(&at) = world.get::<ss13_shared::TilePos>(target) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(at, "sound/effects/meatslap.ogg", 50.0, true),
        );
    }
    if let Some(mut organ) = world.get::<Organ>(target).cloned() {
        let max = organ.spec().max_health;
        organ.set_damage(max);
        world.entity_mut(target).insert(organ);
    }
    let (user, brain, tool) = (
        super::name_of(world, actor.mob),
        crate::examine::name_of(world, target),
        crate::examine::name_of(world, held),
    );
    super::visible(
        world,
        actor.mob,
        &format!("You hit {brain} with {tool}!"),
        &format!("{user} hits {brain} with {tool}!"),
        Span::Danger,
    );
    true
}

/// `brain/attack`: aimed at the head of a carbon without a brain, the brain goes in (the eyes
/// must be uncovered).
pub fn push_into_head(world: &mut World, actor: Actor, held: Entity, target: Entity) -> bool {
    if world
        .get::<Organ>(held)
        .is_none_or(|o| o.slot != Slot::Brain)
        || world.get::<organs::OrganHost>(target).is_none()
        || organs::organ(world, target, Slot::Brain).is_some()
        || world
            .get::<crate::health::ZoneSelected>(actor.mob)
            .is_none_or(|z| z.0.check_zone() != crate::zone::BodyZone::Head)
    {
        return false;
    }
    if crate::clothing::cover::eyes_covered(world, target).is_some() {
        let text = "You're going to need to remove their head cover first!";
        tell_mob(world, actor.mob, Span::Warning, text);
        return true;
    }
    let has_head = world
        .get::<crate::health::Health>(target)
        .is_some_and(|h| h.has_part(crate::zone::BodyZone::Head));
    if !has_head {
        return false;
    }
    let (user, brain, victim) = (
        super::name_of(world, actor.mob),
        crate::examine::name_of(world, held),
        super::name_of(world, target),
    );
    let msg = if target == actor.mob {
        format!("{user} inserts {brain} into their head!")
    } else {
        format!("{victim} has {brain} inserted into their head by {user}.")
    };
    super::visible(world, target, &msg, &msg, Span::Danger);
    if target != actor.mob {
        tell_mob(
            world,
            target,
            Span::Notice,
            format!("{user} inserts {brain} into your head."),
        );
        tell_mob(
            world,
            actor.mob,
            Span::Notice,
            format!("You insert {brain} into {victim}'s head."),
        );
    } else {
        tell_mob(
            world,
            actor.mob,
            Span::Notice,
            "You insert the brain into your head.",
        );
    }
    organs::insert(world, held, target);
    true
}

fn actor(c: &crate::click_handlers::ClickCtx, held: Entity) -> Actor {
    Actor {
        client: c.client,
        mob: c.mob,
        item: Some(held),
    }
}

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    app.add_systems(Update, brain_looks);
    // tg `/obj/item/organ/brain/item_interaction` (`check_for_repair` before the skillchips),
    // `attackby` after them, and `attack` of a brain on a carbon's head.
    app.add_click_handler(ClickPhase::HeldOnTarget, 2625, |w, c| {
        c.held
            .is_some_and(|h| start_repair(w, actor(c, h), h, c.target))
    });
    app.add_click_handler(ClickPhase::HeldOnTarget, 2635, |w, c| {
        c.held.is_some_and(|h| hit(w, actor(c, h), h, c.target))
    });
    app.add_click_handler(ClickPhase::HeldOnTarget, 1755, |w, c| {
        c.held
            .is_some_and(|h| push_into_head(w, actor(c, h), h, c.target))
    });
}

/// `pick_list_replacements(BRAIN_DAMAGE_FILE, key)`: a random line of `key`, each `@pick(other)`
/// replaced by a random line of `other`.
pub fn pick_damage_line(rng: &mut crate::combat::CombatRng, key: &str) -> String {
    let pick = |rng: &mut crate::combat::CombatRng, key: &str| -> String {
        let Some((_, lines)) = super::brain_strings::TRAUMAS
            .iter()
            .find(|(k, _)| *k == key)
        else {
            return String::new();
        };
        if lines.is_empty() {
            return String::new();
        }
        lines[rng.range(0, lines.len() as u32 - 1) as usize].to_owned()
    };
    let line = pick(rng, key);
    let mut out = String::new();
    let mut rest = line.as_str();
    while let Some(start) = rest.find("@pick(") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "@pick(".len()..];
        let Some(end) = after.find(')') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        out.push_str(&pick(rng, &after[..end]));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `update_brain_color` and the `transform.Scale(brain_size)` of a brain lying around: greyer
/// the more damaged (white to `#7f7f7f`), bigger or smaller by its type.
pub fn look(organ: &Organ, atom: Option<&ss13_mapload::DmAtom>) -> (Option<[u8; 4]>, [f32; 2]) {
    let size = brain_size(&organ.path);
    let base = atom.and_then(|a| ss13_mapload::load::fold_color(a.color, a.alpha));
    if organ.damage <= 0.0 {
        return (base, [size, size]);
    }
    // `rgb_gradient(round(damage / maxHealth, 0.01), 0, "#ffffff", 1, "#7f7f7f")`.
    let fraction = (organ.damage / organ.spec().max_health * 100.0).round() / 100.0;
    let shade = 255.0 - 128.0 * fraction.clamp(0.0, 1.0);
    let [r, g, b, a] = base.unwrap_or([255, 255, 255, 255]);
    let tint = |c: u8| (f32::from(c) * shade / 255.0).round() as u8;
    (Some([tint(r), tint(g), tint(b), a]), [size, size])
}

/// [`look`] of every brain lying around whose state changed.
// Cost: only changed organs (brains out of a body decaying or being mended).
fn brain_looks(
    mut brains: Query<
        (
            &Organ,
            &mut ss13_shared::Appearance,
            Option<&ss13_mapload::DmAtom>,
        ),
        (Changed<Organ>, Without<OrganOf>),
    >,
) {
    for (organ, mut appearance, atom) in &mut brains {
        if organ.slot != Slot::Brain {
            continue;
        }
        let (color, scale) = look(organ, atom);
        if appearance.color != color {
            appearance.color = color;
        }
        if appearance.scale != scale {
            appearance.scale = scale;
        }
    }
}

const LUSTROUS: &str = "/obj/item/organ/brain/lustrous";
const ABDUCTOR: &str = "/obj/item/organ/brain/abductor";
const PEANUT_BUTTER: &str = "/datum/reagent/consumable/peanut_butter";

/// `/datum/mood_event/et_pieces`.
const ET_PIECES: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "et_pieces",
    description: "Ммм... Я люблю арахисовое масло...",
    mood_change: 50.0,
    timeout: 600.0,
    hidden: false,
};

/// `brain/lustrous/on_mob_insert`: a lustrous brain brings the bluespace prophet trauma.
pub(super) fn inserted(world: &mut World, brain: Entity) {
    let lustrous = world
        .get::<Organ>(brain)
        .is_some_and(|o| is_under(&o.path, LUSTROUS));
    if lustrous {
        use super::traumas::{Kind, Resilience, gain};
        gain(
            world,
            brain,
            Kind::BluespaceProphet,
            Some(Resilience::Absolute),
        );
    }
}

/// `brain/lustrous/on_mob_remove`: the trauma does not leave with it.
pub(super) fn removed(world: &mut World, brain: Entity) {
    let lustrous = world
        .get::<Organ>(brain)
        .is_some_and(|o| is_under(&o.path, LUSTROUS));
    if lustrous {
        super::traumas::remove_kind(world, brain, super::traumas::Kind::BluespaceProphet);
    }
}

/// `brain/abductor/handle_peanut_butter`: a grey brain loves peanut butter.
pub(super) fn metabolized(
    world: &mut World,
    chem: &ss13_reagents::Chemistry,
    mob: Entity,
    list: &[ss13_reagents::metabolism::Metabolized],
    secs: f32,
) {
    let grey = organs::state(world, mob, Slot::Brain).is_some_and(|o| is_under(&o.path, ABDUCTOR));
    if !grey {
        return;
    }
    for m in list.iter().filter(|m| chem.is_type(m.id, PEANUT_BUTTER)) {
        crate::mood::add_event(world, mob, "ET_pieces", &ET_PIECES);
        crate::status_effects::set_timed(
            world,
            mob,
            crate::status_effects::Timed::Drugginess,
            15.0 * m.ratio * secs,
            true,
        );
    }
}

/// The brain damage at which the `brain_damage` moodlet comes (and blinking goes out of step).
const BRAIN_DAMAGE_ASYNC_BLINKING: f32 = 60.0;

/// `/datum/mood_event/brain_damage`.
const BRAIN_DAMAGE_MOOD: crate::mood::MoodEvent = crate::mood::MoodEvent {
    id: "brain_damage",
    description: "",
    mood_change: -3.0,
    timeout: 0.0,
    hidden: false,
};

/// `brain/check_damage_thresholds`' moodlet, each `Life()` of the brain's owner: from 60 damage
/// "Ээмээ бээ..." and a dumb line, gone below it.
pub(super) fn damage_mood(world: &mut World, mob: Entity, damage: f32) {
    let has = world
        .get::<crate::mood::Mood>(mob)
        .is_some_and(|m| m.get("brain_damage").is_some());
    if damage >= BRAIN_DAMAGE_ASYNC_BLINKING && !has {
        let line = pick_damage_line(&mut super::fork_rng(world), "brain_damage");
        let mut mood = crate::mood::ActiveMood::new("brain_damage", &BRAIN_DAMAGE_MOOD);
        mood.description = format!("Ээмээ бээ... {line}");
        let now = world.resource::<Time>().elapsed_secs_f64();
        if let Some(mut m) = world.get_mut::<crate::mood::Mood>(mob) {
            m.add_instance(now, mood);
        }
    } else if damage < BRAIN_DAMAGE_ASYNC_BLINKING && has {
        crate::mood::clear_event(world, mob, "brain_damage");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_brain_greys() {
        let mut brain = Organ::new(Slot::Brain, "/obj/item/organ/brain/felinid");
        assert_eq!(look(&brain, None), (None, [0.8, 0.8]));
        brain.damage = organs::BRAIN_DAMAGE_DEATH;
        assert_eq!(look(&brain, None).0, Some([127, 127, 127, 255]));
    }

    #[test]
    fn dumb_lines_fill_in_their_picks() {
        let mut rng = crate::combat::CombatRng(7);
        for _ in 0..50 {
            let line = pick_damage_line(&mut rng, "brain_damage");
            assert!(!line.is_empty() && !line.contains("@pick("), "{line}");
        }
    }

    #[test]
    fn brain_types_differ_in_size_and_shade() {
        assert_eq!(brain_size("/obj/item/organ/brain/felinid"), 0.8);
        assert_eq!(brain_size("/obj/item/organ/brain"), 1.0);
        assert_eq!(shade_color("/obj/item/organ/brain"), Some("pink"));
        assert_eq!(shade_color("/obj/item/organ/brain/lustrous"), None);
    }

    #[test]
    fn a_brain_without_a_mind_is_devoid_of_life() {
        let mut world = World::new();
        let brain = organs::spawn_organ(&mut world, "/obj/item/organ/brain/abductor").unwrap();
        let mut lines = Vec::new();
        examine_lines(&world, brain, &mut lines);
        assert_eq!(lines[0].1, "This one is completely devoid of life.");
        assert_eq!(lines[1].1, "It is bigger than average...");
    }
}
