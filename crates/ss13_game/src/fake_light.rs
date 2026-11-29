//! BandaStation's fake lights (server), after `modular_bandastation/objects/code/structures/
//! fake_light.dm`: unpowered decorative fixtures whose light and glow mask come from their type
//! (`ss13_mapload::light`, `ss13_mapload::look`). A hit that does damage breaks a whole one with
//! `damage * 5`% (the glass sound and sparks, the light and glow off, the `-broken` sprite); a
//! conductive item hitting a lit one shocks its wielder from the area's power 12% of the time; a
//! broken one refuses a new bulb; the glass sounds of their hits; examine tells their state.

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmItem, DmObj};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Optics, TilePos};

use crate::combat::CombatRng;
use crate::health::DamageType;
use crate::obj_damage::CONDUCTS_ELECTRICITY;
use crate::sound::{PlaySound, playsound};

const ROOT: &str = "/obj/structure/light_fake";
const LIGHT_ITEM: &str = "/obj/item/light";
const GLASS_HIT: &str = "sound/effects/glass/glasshit.ogg";
const SHATTERED_HIT: &str = "sound/effects/hit_on_shattered_glass.ogg";
const WELDER: &str = "sound/items/tools/welder.ogg";
/// `attacked_by`: `prob(12)`, `electrocute_mob(..., 0.3, TRUE)`.
const SHOCK_CHANCE: f32 = 12.0;
const SHOCK_SIEMENS: f32 = 0.3;

/// A fixture broken in play (`status = LIGHT_BROKEN`); mapped broken ones are their subtype.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrokenTube;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Ok,
    Broken,
    Burned,
}

fn path(world: &World, e: Entity) -> Option<&str> {
    world
        .get::<DmObj>(e)
        .map(|o| o.path.as_str())
        .filter(|p| is_under(p, ROOT))
}

fn status(world: &World, e: Entity) -> Option<Status> {
    let path = path(world, e)?;
    Some(
        if world.get::<BrokenTube>(e).is_some() || path.ends_with("/broken") {
            Status::Broken
        } else if path.ends_with("/burned") {
            Status::Burned
        } else {
            Status::Ok
        },
    )
}

/// `base_state`: the sprite without its status suffix (`tube-burned`, `tube_emergency`, `tube2`).
fn base_state(icon_state: &str) -> &str {
    ["-broken", "-burned", "_emergency", "2"]
        .iter()
        .find_map(|s| icon_state.strip_suffix(s))
        .unwrap_or(icon_state)
}

/// `break_light_tube`.
fn break_tube(world: &mut World, e: Entity) {
    if status(world, e) == Some(Status::Broken) {
        return;
    }
    if let Some(&pos) = world.get::<TilePos>(e) {
        playsound(world, PlaySound::new(pos, GLASS_HIT, 75.0, true));
        crate::effects::particles::do_sparks(world, 3, true, pos);
    }
    world.entity_mut(e).insert(BrokenTube);
    if let Some(mut optics) = world.get_mut::<Optics>(e)
        && optics.light.is_some()
    {
        optics.light = None;
    }
    let base = world
        .get::<DmAtom>(e)
        .map(|a| base_state(&a.icon_state).to_owned())
        .unwrap_or_default();
    crate::obj_damage::set_icon_state(world, e, &format!("{base}-broken"));
    // `update_overlays`: no glow once off.
    if let Some(mut appearance) = world.get_mut::<Appearance>(e)
        && !appearance.overlays.is_empty()
    {
        appearance.overlays.clear();
    }
}

/// `take_damage`: a hit that did `damage` breaks it with `damage * 5`%.
pub fn damaged(world: &mut World, e: Entity, damage: f32) {
    if damage <= 0.0 || status(world, e).is_none_or(|s| s == Status::Broken) {
        return;
    }
    if world.resource_mut::<CombatRng>().chance(damage * 5.0) {
        break_tube(world, e);
    }
}

/// `attackby`: a bulb cannot go into a broken one. True when refused.
pub fn refuse_bulb(world: &mut World, client: Entity, item: Entity, e: Entity) -> bool {
    let bulb = world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, LIGHT_ITEM));
    if !bulb || status(world, e) != Some(Status::Broken) {
        return false;
    }
    crate::tools::tell(
        world,
        client,
        Span::Warning,
        "В этом осветительном приборе невозможно заменить лампу!",
    );
    true
}

/// `attacked_by`: a conductive item on a lit fixture may shock its wielder.
pub fn attacked_by(world: &mut World, mob: Entity, item: Entity, e: Entity) {
    let lit = status(world, e) == Some(Status::Ok)
        && world.get::<Optics>(e).is_some_and(|o| o.light.is_some());
    let conductive = world
        .get::<DmObj>(item)
        .is_some_and(|o| o.obj_flags & CONDUCTS_ELECTRICITY != 0);
    if lit && conductive && world.resource_mut::<CombatRng>().chance(SHOCK_CHANCE) {
        crate::wires::electrocute_from_area(world, mob, e, SHOCK_SIEMENS);
    }
}

/// `play_attack_sound`. True when `e` is a fake light.
pub fn play_attack_sound(world: &mut World, e: Entity, damtype: DamageType) -> bool {
    let Some(status) = status(world, e) else {
        return false;
    };
    let Some(&pos) = world.get::<TilePos>(e) else {
        return true;
    };
    let sound = match damtype {
        DamageType::Brute if status == Status::Broken => Some((SHATTERED_HIT, 90.0)),
        DamageType::Brute => Some((GLASS_HIT, 90.0)),
        DamageType::Burn => Some((WELDER, 100.0)),
        _ => None,
    };
    if let Some((file, volume)) = sound {
        playsound(world, PlaySound::new(pos, file, volume, true));
    }
    true
}

/// `examine`: its state.
pub fn examine_lines(world: &World, e: Entity, lines: &mut Vec<(Span, String)>) {
    let Some(status) = status(world, e) else {
        return;
    };
    let name = ss13_shared::capitalize(&crate::medical::name_of(world, e));
    lines.push(match status {
        Status::Broken => (Span::Danger, format!("{name} разбит.")),
        Status::Burned => (Span::Danger, format!("{name} сгорел.")),
        Status::Ok => (Span::Notice, format!("{name} работает исправно.")),
    });
}

#[cfg(test)]
mod tests {
    use super::base_state;

    #[test]
    fn base_state_drops_the_status_suffix() {
        assert_eq!(base_state("tube"), "tube");
        assert_eq!(base_state("tube-burned"), "tube");
        assert_eq!(base_state("bulb_emergency"), "bulb");
        assert_eq!(base_state("floodlight2"), "floodlight");
    }
}
