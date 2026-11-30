//! The appendix's `on_life` (tg `appendix/_appendix.dm`): a failing appendix poisons, a healthy
//! one may become inflamed (spontaneous appendicitis, `APPENDICITIS_PROB`), and the inflammation
//! advances through three stages (coughing, stabbing pains with a stun, vomiting) until the
//! appendix is cut out or the body is fully healed. An inflamed appendix is "inflamed appendix"
//! with its `appendixinflamed` icon and shows on medical HUDs as a medium disease
//! (`TRAIT_DISEASELIKE_SEVERITY_MEDIUM`, `crate::records::hud`).

use bevy::prelude::*;
use ss13_mapload::DmName;
use ss13_shared::chat::Span;

use super::organs::{self, Organ, OrganOf, Slot};
use crate::health::DamageType;
use crate::obj_damage::is_under;
use crate::zone::BodyZone;

/// `APPENDICITIS_PROB`: one in 25 people within an hour, 10% of the time.
const APPENDICITIS_PROB: f32 = 100.0 * (0.1 * (1.0 / 25.0) / 3600.0);
/// `INFLAMATION_ADVANCEMENT_PROB`.
const INFLAMATION_ADVANCEMENT_PROB: f32 = 2.0;
/// `/obj/item/organ/appendix/pod`: `become_inflamed` does nothing.
const POD_APPENDIX: &str = "/obj/item/organ/appendix/pod";

/// On an appendix: its `inflamation_stage` (1-3).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inflamed(pub u8);

/// `TRAIT_DISEASELIKE_SEVERITY_MEDIUM` from an inflamed appendix inside `mob`.
pub fn inflamed(world: &World, mob: Entity) -> bool {
    organs::organ(world, mob, Slot::Appendix).is_some_and(|a| world.get::<Inflamed>(a).is_some())
}

/// `appendix/on_life`.
pub(super) fn on_life(world: &mut World, mob: Entity, appendix: Entity, secs: f32) {
    let Some(state) = world.get::<Organ>(appendix).cloned() else {
        return;
    };
    let mut rng = super::fork_rng(world);
    if state.failing {
        super::hurt_limb(world, mob, BodyZone::Chest, DamageType::Tox, 2.0 * secs);
        return;
    }
    if let Some(Inflamed(stage)) = world.get::<Inflamed>(appendix).copied() {
        let mut stage = stage;
        if stage < 3 && super::wounds::spt_prob(&mut rng, INFLAMATION_ADVANCEMENT_PROB, secs) {
            stage += 1;
            world.entity_mut(appendix).insert(Inflamed(stage));
        }
        match stage {
            1 if super::wounds::spt_prob(&mut rng, 2.5, secs) => {
                crate::speech::run_emote(world, mob, "cough");
            }
            2 if super::wounds::spt_prob(&mut rng, 1.5, secs) => {
                crate::tools::tell_mob(
                    world,
                    mob,
                    Span::Warning,
                    "You feel a stabbing pain in your abdomen!",
                );
                organs::adjust_organ_loss(world, mob, Slot::Appendix, 5.0);
                // `Stun(rand(40, 60))` deciseconds.
                let stun = rng.range(40, 60) as f32 / 10.0;
                crate::status_effects::apply(world, mob, crate::status_effects::Incap::Stun, stun);
                super::hurt_limb(world, mob, BodyZone::Chest, DamageType::Tox, 1.0);
            }
            3 if super::wounds::spt_prob(&mut rng, 0.5, secs) => {
                super::diseases::vomit(world, mob, 95.0, true, false, 1);
                organs::adjust_organ_loss(world, mob, Slot::Appendix, 15.0);
            }
            _ => {}
        }
        return;
    }
    // `TRAIT_TEMPORARY_BODY` is not ported: every body can get it.
    if super::wounds::spt_prob(&mut rng, APPENDICITIS_PROB, secs) {
        become_inflamed(world, appendix);
    }
}

/// `become_inflamed`: stage 1, the name and icon, and a line to the ghosts when the owner is
/// a player (`notify_ghosts`).
pub fn become_inflamed(world: &mut World, appendix: Entity) {
    let is_pod = world
        .get::<Organ>(appendix)
        .is_none_or(|o| is_under(&o.path, POD_APPENDIX));
    if is_pod {
        return;
    }
    world.entity_mut(appendix).insert(Inflamed(1));
    set_look(world, appendix, true);
    let Some(owner) = world.get::<OrganOf>(appendix).map(|o| o.0) else {
        return;
    };
    if world.get::<crate::server::PlayerMob>(owner).is_some() {
        let text = format!(
            "{} has developed spontaneous appendicitis!",
            super::name_of(world, owner)
        );
        for ghost in crate::ghost_poll::ghosts(world) {
            crate::tools::tell_mob(world, ghost, Span::GhostAlert, &text);
        }
    }
}

/// `on_fully_heal(HEAL_ORGANS)` (`organs::regenerate`): the inflammation is gone.
pub fn cure(world: &mut World, mob: Entity) {
    let Some(appendix) = organs::organ(world, mob, Slot::Appendix) else {
        return;
    };
    if world.get::<Inflamed>(appendix).is_some() {
        world.entity_mut(appendix).remove::<Inflamed>();
        set_look(world, appendix, false);
    }
}

/// `update_name` and `update_icon_state` (a fly's appendix keeps its odd look).
fn set_look(world: &mut World, appendix: Entity, inflamed: bool) {
    if world
        .get::<Organ>(appendix)
        .is_some_and(|o| is_under(&o.path, "/obj/item/organ/appendix/fly"))
    {
        return;
    }
    let name = if inflamed {
        "inflamed appendix"
    } else {
        "appendix"
    };
    if let Some(mut dm) = world.get_mut::<DmName>(appendix) {
        dm.name = name.into();
    }
    if world.get::<Name>(appendix).is_some() {
        world.entity_mut(appendix).insert(Name::new(name));
    }
    let state = if inflamed {
        "appendixinflamed"
    } else {
        "appendix"
    };
    crate::obj_damage::set_icon_state(world, appendix, state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appendicitis_is_rare() {
        // One in 25 people an hour, a tenth of the time: about 1.1e-4 % a second.
        assert!((APPENDICITIS_PROB - 1.111e-4).abs() < 1e-6);
    }

    #[test]
    fn an_inflamed_appendix_shows_and_full_healing_cures_it() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let mob = world
            .spawn((
                crate::health::Health::default(),
                crate::health::Stat::Conscious,
                organs::OrganHost,
            ))
            .id();
        let appendix = organs::spawn_organ(&mut world, "/obj/item/organ/appendix").unwrap();
        world.entity_mut(appendix).insert(OrganOf(mob));
        assert!(!inflamed(&world, mob));
        become_inflamed(&mut world, appendix);
        assert!(inflamed(&world, mob));
        assert_eq!(
            world.get::<Name>(appendix).map(|n| n.as_str()),
            Some("inflamed appendix")
        );
        cure(&mut world, mob);
        assert!(!inflamed(&world, mob));
        // A pod person's "appendix" never inflames.
        let pod = organs::spawn_organ(&mut world, POD_APPENDIX).unwrap();
        become_inflamed(&mut world, pod);
        assert!(world.get::<Inflamed>(pod).is_none());
    }
}
