//! The brain lying around as an item, after tg `brain_item.dm`: its examine (whether a mind is
//! still in it, the mannitol hint, its size), mannitol poured on it from an open container
//! (2 damage healed per unit, the solution used up in proportion), anything with force hitting
//! it (it fails: "they're pretty fragile"), and a brain pushed into a carbon's empty head.
// shortcut: no washing machine smoothing (`machine_wash`: the washer does not wash organs), no
// damage colour filter (no filter on items); the brainmob of a bare brain takes no damage, so
// "far too damaged" never comes up.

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

#[cfg(test)]
mod tests {
    use super::*;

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
