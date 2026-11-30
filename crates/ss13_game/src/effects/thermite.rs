//! Thermite on turfs (server), after tg `/datum/component/thermite` (`datums/components/
//! thermite.dm`), put there by `/datum/reagent/thermite/expose_turf` (`crate::pyrotechnics`).
//!
//! - At least 1 u of thermite coats a turf ([`add`]) with the `thermite` overlay; more adds up.
//!   Lava, space, water and chasms take none; diamond walls and indestructible turfs never
//!   burn through; it takes 50 u on a reinforced wall, 30 u elsewhere.
//! - A hot item (`get_temperature() >= FIRE_MINIMUM_TEMPERATURE_TO_EXIST`, after the turf's own
//!   tool acts: a welder slices a wall instead) or a 1922 K fire ignites it: a fire on the turf
//!   for `min(amount * 0.35, 20)` s, then a turf with enough thermite melts (`ScrapeAway`) and
//!   the new one burns; the coat is gone either way. More thermite on a burning turf restarts
//!   the timer with its own amount.
//! - Burning, it sears the hand of a carbon touching the turf (5 burn) and cannot be washed
//!   off; unlit, any wash cleans it.
// Diamond walls keep their coat but no amount (tg adds later thermite to an immune turf's
// amount and then melts it against a null `burn_require`).

use bevy::prelude::*;
use ss13_atmos::reactions::FIRE_MINIMUM_TEMPERATURE_TO_EXIST;
use ss13_mapload::IconIndex;
use ss13_mapload::fidelity::is_under;
use ss13_shared::chat::Span;
use ss13_shared::{Overlay, TilePos};

use super::temp_visual::{self, TempVisual, Visual};
use crate::health::DamageType;

const OVERLAY_DMI: &str = "icons/effects/effects.dmi";
const OVERLAY_STATE: &str = "thermite";
/// `/obj/effect/overlay/thermite`: `icons/effects/fire.dmi` "medium", `FLY_LAYER` on
/// `ABOVE_GAME_PLANE`.
const FIRE_DMI: &str = "icons/effects/fire.dmi";
const FIRE_STATE: &str = "medium";
const FLY_LAYER: f32 = 5.0;
const ABOVE_GAME_PLANE: i16 = -3;
const WELDER_SOUND: &str = "sound/items/tools/welder.ogg";
/// `SFX_SEAR`.
const SEAR_SOUND: &str = "sound/items/weapons/sear.ogg";
/// "roughly the real life requirement to ignite thermite".
const IGNITION_TEMPERATURE: f64 = 1922.0;

const BLACKLIST: [&str; 4] = [
    "/turf/open/lava",
    "/turf/open/space",
    "/turf/open/water",
    "/turf/open/chasm",
];
const IMMUNE: [&str; 3] = [
    "/turf/closed/wall/mineral/diamond",
    "/turf/closed/indestructible",
    "/turf/open/indestructible",
];
const RESIST: &str = "/turf/closed/wall/r_wall";

/// `/datum/component/thermite` on a turf.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Thermite {
    pub amount: f32,
    /// `burn_require`; `None` on an immune turf.
    pub burn_require: Option<f32>,
    /// Burning: when it is done, who lit it and the fake fire.
    pub burn: Option<Burn>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burn {
    pub at: f64,
    pub user: Option<Entity>,
    pub fire: Option<Entity>,
}

pub(crate) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    // `attackby_react`: after the turf's tools (`construction::item_interaction`).
    app.add_click_handler(ClickPhase::HeldOnTarget, 4508, |w, c| {
        c.held.is_some_and(|h| attackby(w, c.mob, h, c.target))
    });
    // `on_attack_hand`: the burning coat sears the hand first.
    app.add_click_handler(ClickPhase::EmptyHand, 98, |w, c| {
        attack_hand(w, c.mob, c.target)
    });
    app.add_systems(Update, burn_down.run_if(any_with_component::<Thermite>));
}

fn now(world: &World) -> f64 {
    world.resource::<Time>().elapsed_secs_f64()
}

fn overlay_id(world: &World) -> Option<ss13_shared::IconStateId> {
    world
        .get_resource::<IconIndex>()?
        .get(OVERLAY_DMI, OVERLAY_STATE)
}

/// `/datum/reagent/thermite/expose_turf` with at least 1 u: `AddComponent(thermite, volume)`.
pub fn add(world: &mut World, pos: TilePos, volume: f32) {
    let Some(turf) = crate::construction::turf_at(world, pos) else {
        return;
    };
    let path = crate::construction::path_of(world, turf).unwrap_or_default();
    if BLACKLIST.iter().any(|r| is_under(&path, r)) {
        return;
    }
    // `InheritComponent`.
    if let Some(mut t) = world.get::<Thermite>(turf).copied() {
        if t.burn_require.is_some() {
            t.amount += volume;
        }
        // "prevent people from skipping a longer timer".
        if let Some(burn) = t.burn.as_mut() {
            burn.at = now(world) + burn_secs(volume);
            if let Some(fire) = burn.fire
                && let Some(mut v) = world.get_mut::<TempVisual>(fire)
            {
                v.until = burn.at;
            }
        }
        world.entity_mut(turf).insert(t);
        return;
    }
    let immune = IMMUNE.iter().any(|r| is_under(&path, r));
    let thermite = Thermite {
        amount: if immune { 0.0 } else { volume },
        burn_require: (!immune).then(|| if is_under(&path, RESIST) { 50.0 } else { 30.0 }),
        burn: None,
    };
    world.entity_mut(turf).insert(thermite);
    if let Some(id) = overlay_id(world)
        && let Some(mut appearance) = world.get_mut::<ss13_shared::Appearance>(turf)
    {
        appearance.overlays.push(Overlay::new(id));
    }
}

/// The burn time of `amount` thermite: `min(amount * 0.35 SECONDS, 20 SECONDS)`.
fn burn_secs(amount: f32) -> f64 {
    f64::from((amount * 0.35).min(20.0))
}

/// `thermite_melt(user)`: the welder sound, the fake fire, the timer.
fn melt(world: &mut World, turf: Entity, user: Option<Entity>) {
    let Some(t) = world.get::<Thermite>(turf).copied() else {
        return;
    };
    if t.burn.is_some() {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(turf) else {
        return;
    };
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, WELDER_SOUND, 100.0, true),
    );
    let secs = burn_secs(t.amount);
    let mut visual = Visual::new(FIRE_DMI, FIRE_STATE, secs);
    visual.layer = FLY_LAYER;
    visual.plane = ABOVE_GAME_PLANE;
    visual.dir = Some(ss13_shared::Dir::South);
    let fire = temp_visual::spawn(world, pos, visual);
    let at = now(world) + secs;
    if let Some(mut t) = world.get_mut::<Thermite>(turf) {
        t.burn = Some(Burn { at, user, fire });
    }
}

/// `attackby_react`: a hot item lights an unlit coat; the click goes on.
fn attackby(world: &mut World, mob: Entity, held: Entity, target: Entity) -> bool {
    if world
        .get::<Thermite>(target)
        .is_none_or(|t| t.burn.is_some())
    {
        return false;
    }
    let temperature =
        f64::from(crate::medical::surgery::ToolInfo::read(world, Some(held)).temperature);
    if temperature >= FIRE_MINIMUM_TEMPERATURE_TO_EXIST {
        melt(world, target, Some(mob));
    }
    false
}

/// `on_fire_act`: a fire hot enough lights an unlit coat (`crate::fire::fire_act`).
pub fn fire_act(world: &mut World, turf: Entity, temperature: f64) -> bool {
    if world.get::<Thermite>(turf).is_none_or(|t| t.burn.is_some()) {
        return false;
    }
    if temperature >= IGNITION_TEMPERATURE {
        melt(world, turf, None);
    }
    true
}

/// `clean_react`: "just some loose powder"; a burning coat is past washing.
pub fn clean_act(world: &mut World, turf: Entity) -> bool {
    if world.get::<Thermite>(turf).is_none_or(|t| t.burn.is_some()) {
        return false;
    }
    remove(world, turf);
    true
}

/// `on_attack_hand`: a carbon without `TRAIT_RESISTHEAT` touching a burning coat (no
/// `TRAIT_RESISTHEATHANDS` source is ported).
fn attack_hand(world: &mut World, mob: Entity, target: Entity) -> bool {
    if world
        .get::<Thermite>(target)
        .is_none_or(|t| t.burn.is_none())
        || world.get::<crate::chem::MobReagents>(mob).is_none()
        || crate::species::has_trait(world, mob, crate::species::Trait::ResistHeat)
    {
        return false;
    }
    if let Some(zone) = crate::martial::active_arm(world, mob) {
        crate::medical::hurt_limb(world, mob, zone, DamageType::Burn, 5.0);
    }
    let what = crate::chem::name_of(world, target);
    crate::chem::tell_mob(
        world,
        mob,
        Span::UserDanger,
        &format!("The ignited thermite on the {what} burns your hand!"),
    );
    crate::speech::run_emote(world, mob, "scream");
    if let Some(&pos) = world.get::<TilePos>(target) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, SEAR_SOUND, 50.0, true),
        );
    }
    true
}

/// `on_examine`.
pub fn examine_lines(world: &World, target: Entity, lines: &mut Vec<crate::examine::Line>) {
    if world.get::<Thermite>(target).is_some() {
        lines.push((Span::Warning, "It's covered in thermite.".into()));
    }
}

/// The coat and its overlay go (`UnregisterFromParent`).
fn remove(world: &mut World, turf: Entity) {
    let Some(t) = world.entity_mut(turf).take::<Thermite>() else {
        return;
    };
    if let Some(fire) = t.burn.and_then(|b| b.fire)
        && world.get_entity(fire).is_ok()
    {
        world.despawn(fire);
    }
    if let Some(id) = overlay_id(world)
        && let Some(mut appearance) = world.get_mut::<ss13_shared::Appearance>(turf)
        && let Some(i) = appearance.overlays.iter().position(|o| o.icon_state == id)
    {
        appearance.overlays.remove(i);
    }
}

/// `burn_parent`: enough thermite melts the turf and burns the new one.
// Cost: only while a coat exists; one pass over the coated turfs a tick.
fn burn_down(world: &mut World) {
    let now = now(world);
    let mut q = world.query::<(Entity, &Thermite, &TilePos)>();
    let due: Vec<(Entity, Thermite, TilePos)> = q
        .iter(world)
        .filter(|(_, t, _)| t.burn.is_some_and(|b| now >= b.at))
        .map(|(e, t, p)| (e, *t, *p))
        .collect();
    for (turf, t, pos) in due {
        let user = t.burn.and_then(|b| b.user);
        remove(world, turf);
        if let Some(user) = user {
            crate::forensics::server::add_hiddenprint(world, turf, user);
        }
        if t.burn_require.is_some_and(|need| t.amount >= need) {
            crate::construction::scrape_away(world, pos, true);
            crate::turf_damage::burn_tile(world, pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burn_time_is_capped_at_20_seconds() {
        assert!((burn_secs(30.0) - 10.5).abs() < 1e-6);
        assert_eq!(burn_secs(100.0), 20.0);
    }
}
