//! Fish items (server), after tg `/obj/item/fish` (`code/modules/fishing/fish/_fish.dm`): size
//! and weight with the weight class they give, hunger, health in and out of water, death.
//! Out of an aquarium a fish breathes only if it is an air breather or amphibious, in air within
//! its `safe_air_limits`, temperatures and pressures; the water its sources stock it from keeps
//! it alive, and it swims off into that water after 100 s (20 s starving). Eating, cooking,
//! grinding, fillets and its weapon stats are [`super::edible`].
// shortcut: no growth, breeding, petting, flopping or electrogenesis.

use bevy::prelude::*;
use ss13_mapload::fishing::DmFish;
use ss13_mapload::{DmAtom, DmItem, DmTurfBuild, DmWeight, IconIndex};
use ss13_shared::TilePos;
use ss13_shared::chat::{ChatChannel, Span};

use super::aquarium::{Aquarium, AquariumMode, fluid_compatible};
use crate::combat::CombatRng;
use crate::inventory::CarriedBy;
use crate::storage::StoredIn;

/// `MAX_FISH_DEVIATION_COEFF`.
const MAX_DEVIATION: f32 = 2.5;
/// `FISH_STARVING_THRESHOLD`.
const STARVING_THRESHOLD: f64 = 1.0;
/// `NEW_FISH_LAST_FEEDING_MULT`: new fish start a third hungry.
const NEW_FISH_HUNGER: f64 = 0.33;
/// Health above `integrity_failure` (`max_integrity` 200, failure at half): the fish dies at 0.
pub const MAX_HEALTH: f32 = 100.0;
/// How often fish are processed, seconds (rates are per second).
const PROCESS_SECS: f64 = 1.0;
/// `FISH_SUBMERGING_THRESHOLD`, `STARVING_FISH_SUBMERGING_THRESHOLD`, seconds.
const SUBMERGING_SECS: f32 = 100.0;
const STARVING_SUBMERGING_SECS: f32 = 20.0;
/// `check_gases` `extraneous_gas_limit`, moles.
const EXTRANEOUS_GAS_LIMIT: f64 = 0.1;
const SPLASH: &str = "sound/effects/splash.ogg";

/// A live fish item.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Fish {
    /// Centimetres, "kiloclams".
    pub size: f32,
    pub weight: f32,
    pub alive: bool,
    pub health: f32,
    /// `last_feeding`, as `Time` seconds.
    pub last_fed: f64,
    /// `bites_amount`: bites taken and not grown back.
    pub bites: f32,
    /// `time_passed_on_safe_turf`, seconds.
    pub safe_turf_secs: f32,
}

impl Fish {
    fn new(size: f32, weight: f32, last_fed: f64) -> Self {
        Self {
            size,
            weight,
            alive: true,
            health: MAX_HEALTH,
            last_fed,
            bites: 0.0,
            safe_turf_secs: 0.0,
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_observer(add_fish).add_systems(Update, process_fish);
}

/// `Initialize`: the average size and weight, a third hungry.
fn add_fish(add: On<Add<DmFish>>, mut commands: Commands) {
    let e = add.entity;
    commands.queue(move |world: &mut World| {
        let Some(def) = world.get::<DmFish>(e).cloned() else {
            return;
        };
        if world.get::<Fish>(e).is_some() {
            return;
        }
        let now = world.resource::<Time>().elapsed_secs_f64();
        world.entity_mut(e).insert(Fish::new(
            def.average_size,
            def.average_weight,
            now - f64::from(def.feeding_frequency) * NEW_FISH_HUNGER,
        ));
        update_weight_class(world, e);
        super::edible::make_edible(world, e);
    });
}

/// `update_size_and_weight`'s `w_class` by size.
pub fn weight_class(size: f32) -> u8 {
    match size {
        s if s <= 30.0 => 1,
        s if s <= 50.0 => 2,
        s if s <= 80.0 => 3,
        s if s <= 120.0 => 4,
        s if s <= 165.0 => 5,
        _ => 6,
    }
}

fn update_weight_class(world: &mut World, e: Entity) {
    let Some(size) = world.get::<Fish>(e).map(|f| f.size) else {
        return;
    };
    let w_class = weight_class(size);
    if let Some(mut w) = world.get_mut::<DmWeight>(e)
        && w.w_class != w_class
    {
        w.w_class = w_class;
    }
}

/// `gaussian(mean, deviation)` from two uniforms (Box-Muller).
fn gaussian(rng: &mut CombatRng, mean: f32, deviation: f32) -> f32 {
    let u1 = rng.unit().max(f32::MIN_POSITIVE);
    let u2 = rng.unit();
    mean + deviation * (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
}

/// `randomize_size_and_weight`: a caught fish, 20% around the average, within 2.5x of it.
pub fn randomize_size_and_weight(world: &mut World, e: Entity) {
    // A fish spawned just now: its `Initialize` first.
    world.flush();
    let Some(def) = world.get::<DmFish>(e).cloned() else {
        return;
    };
    let (size, weight) = {
        let mut res = world.resource_mut::<CombatRng>();
        let rng: &mut CombatRng = &mut res;
        let roll = |rng: &mut CombatRng, avg: f32| {
            gaussian(rng, avg, 0.2 * avg)
                .clamp(avg / MAX_DEVIATION, avg * MAX_DEVIATION)
                .round()
        };
        let size = roll(&mut *rng, def.average_size);
        (size, roll(&mut *rng, def.average_weight))
    };
    let Some(old_weight) = world.get::<Fish>(e).map(|f| f.weight) else {
        return;
    };
    if let Some(mut fish) = world.get_mut::<Fish>(e) {
        fish.size = size;
        fish.weight = weight;
    }
    update_weight_class(world, e);
    super::edible::resized(world, e, old_weight);
}

/// `get_hunger` (0 fed .. `cap`).
pub fn hunger(fish: &Fish, def: &DmFish, now: f64, cap: f64) -> f64 {
    ((now - fish.last_fed) / f64::from(def.feeding_frequency.max(1.0))).clamp(0.0, cap)
}

/// `proper_environment`: in an aquarium of the right fluid and temperature; out of one, only
/// air breathers and amphibious fish.
pub fn proper_environment(def: &DmFish, aquarium: Option<&Aquarium>) -> bool {
    let amphibious = def
        .fish_traits
        .iter()
        .any(|t| t == "/datum/fish_trait/amphibious");
    match aquarium {
        Some(a) => {
            let fluid = fluid_compatible(&def.required_fluid_type, &a.fluid)
                || (a.fluid == "Air" && amphibious);
            fluid
                && (def.required_temperature_min..=def.required_temperature_max)
                    .contains(&a.temperature)
        }
        None => def.required_fluid_type == "Air" || amphibious,
    }
}

/// `process_health`'s change per second.
pub fn health_change(proper: bool, hunger: f64) -> f32 {
    let mut change = 0.0;
    if !proper {
        change -= 2.5;
    }
    if hunger >= STARVING_THRESHOLD {
        change -= 0.25 * hunger as f32;
    } else {
        change += 0.5;
    }
    change
}

/// `get_happiness_value` without petting or bites.
pub fn happiness(fish: &Fish, def: &DmFish, aquarium: Option<&Aquarium>, now: f64) -> i32 {
    let mut value = 0;
    if hunger(fish, def, now, STARVING_THRESHOLD) < 0.5 {
        value += 1;
    }
    if proper_environment(def, aquarium) {
        value += 2;
    }
    if fish.health / MAX_HEALTH < 0.6 {
        value -= 1;
    }
    value.clamp(-1, 4)
}

/// `proper_environment` out of an aquarium: the water its sources stock it from, else only
/// air breathers and amphibious fish in air within `safe_air_limits`, its temperatures and
/// pressures. Held or bagged, the air of the tile it is on.
pub fn safe_out_of_water(world: &World, e: Entity, def: &DmFish, path: &str) -> bool {
    if on_safe_turf(world, e, path).is_some() {
        return true;
    }
    let amphibious = def
        .fish_traits
        .iter()
        .any(|t| t == "/datum/fish_trait/amphibious");
    if def.required_fluid_type != "Air" && !amphibious {
        return false;
    }
    let Some(pos) = crate::chem::map_pos(world, e) else {
        return true;
    };
    // No atmos simulation: air everywhere.
    let Some(atmos) = world.get_resource::<ss13_atmos::Atmos>() else {
        return true;
    };
    atmos.air(pos).is_some_and(|air| air_ok(def, air))
}

/// The air checks of `proper_environment` (`check_gases`, temperature, pressure).
pub fn air_ok(def: &DmFish, air: &ss13_atmos::GasMixture) -> bool {
    if !def.safe_air_limits.is_empty() {
        let limits: Vec<(usize, f64, f64)> = def
            .safe_air_limits
            .iter()
            .filter_map(|l| {
                let id = ss13_atmos::GasId::parse(&l.gas)?;
                Some((usize::from(id.0), f64::from(l.min), f64::from(l.max)))
            })
            .collect();
        for (i, &moles) in air.moles.iter().enumerate() {
            let ok = match limits.iter().find(|l| l.0 == i) {
                Some(&(_, min, max)) => (min..=max).contains(&moles),
                None => moles <= EXTRANEOUS_GAS_LIMIT,
            };
            if !ok {
                return false;
            }
        }
    }
    let temperature = air.temperature as f32;
    let pressure = air.pressure() as f32;
    (def.required_temperature_min..=def.required_temperature_max).contains(&temperature)
        && (def.min_pressure..=def.max_pressure).contains(&pressure)
}

/// The turf a fish lies on when it is one of the water its sources keep it in.
fn on_safe_turf(world: &World, e: Entity, path: &str) -> Option<(Entity, String)> {
    if world.get::<CarriedBy>(e).is_some() || world.get::<StoredIn>(e).is_some() {
        return None;
    }
    let pos = *world.get::<TilePos>(e)?;
    let turf = crate::construction::turf_at(world, pos)?;
    let turf_path = world.get::<DmTurfBuild>(turf)?.path.clone();
    ss13_mapload::fishing::safe_turf(path, &turf_path).then_some((turf, turf_path))
}

/// `process`: hunger and health of every live fish, once a second.
fn process_fish(world: &mut World, mut next: Local<f64>) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    if now < *next {
        return;
    }
    let dt = if *next == 0.0 {
        PROCESS_SECS
    } else {
        now - *next + PROCESS_SECS
    };
    *next = now + PROCESS_SECS;
    let fish: Vec<(Entity, DmFish, String, Option<Entity>)> = world
        .query::<(Entity, &Fish, &DmFish, Option<&DmItem>, Option<&StoredIn>)>()
        .iter(world)
        .filter(|(_, f, ..)| f.alive)
        .map(|(e, _, d, i, s)| {
            (
                e,
                d.clone(),
                i.map(|i| i.path.clone()).unwrap_or_default(),
                s.map(|s| s.0),
            )
        })
        .collect();
    for (e, def, path, container) in fish {
        let aquarium = container.and_then(|c| world.get::<Aquarium>(c)).cloned();
        // Stasis (`TRAIT_STOP_FISH_REPRODUCTION_AND_GROWTH`): hunger waits, nothing hurts.
        if aquarium
            .as_ref()
            .is_some_and(|a| a.mode == AquariumMode::Stasis)
        {
            if let Some(mut f) = world.get_mut::<Fish>(e) {
                f.last_fed += dt;
            }
            continue;
        }
        // Inside something that is not an aquarium (a bag, a rod): as out of water.
        let proper = match &aquarium {
            Some(a) => proper_environment(&def, Some(a)),
            None => safe_out_of_water(world, e, &def, &path),
        };
        let Some(f) = world.get::<Fish>(e) else {
            continue;
        };
        let old = f.health;
        let change = health_change(proper, hunger(f, &def, now, STARVING_THRESHOLD * 2.0));
        let health = (old + change * dt as f32).min(MAX_HEALTH);
        if health <= 0.0 {
            damage(world, e, old);
            continue;
        }
        if let Some(mut f) = world.get_mut::<Fish>(e) {
            f.health = health;
        }
        if health > old {
            super::edible::regrow_bites(world, e, health - old, MAX_HEALTH - old);
        }
        submerge(world, e, &def, &path, now, dt as f32);
    }
}

/// `process`'s `time_passed_on_safe_turf`: a live fish left in its water swims off.
fn submerge(world: &mut World, e: Entity, def: &DmFish, path: &str, now: f64, dt: f32) {
    let Some(f) = world.get::<Fish>(e) else {
        return;
    };
    let starving = hunger(f, def, now, STARVING_THRESHOLD * 2.0) >= STARVING_THRESHOLD;
    let Some((turf, turf_path)) = on_safe_turf(world, e, path) else {
        if let Some(mut f) = world.get_mut::<Fish>(e) {
            f.safe_turf_secs = 0.0;
        }
        return;
    };
    let Some(mut f) = world.get_mut::<Fish>(e) else {
        return;
    };
    f.safe_turf_secs += dt;
    let limit = if starving {
        STARVING_SUBMERGING_SECS
    } else {
        SUBMERGING_SECS
    };
    if f.safe_turf_secs < limit {
        return;
    }
    // `released(loc)`.
    let Some(&pos) = world.get::<TilePos>(e) else {
        return;
    };
    let (name, water) = (
        crate::chem::name_of(world, e),
        crate::chem::name_of(world, turf),
    );
    let lines = crate::pull::visible_message(
        world,
        pos,
        ChatChannel::Local,
        (Span::Notice, format!("{name} disperses into the {water}")),
        &[],
    );
    for line in lines {
        world.write_message(line);
    }
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, SPLASH, 50.0, false),
    );
    // `readd_fish` of the turf's source: a limited fish counts again.
    if let Some(source) = ss13_mapload::fishing::turf_source(&turf_path) {
        world
            .resource_mut::<super::server::FishCounts>()
            .readd(source, path);
    }
    world.despawn(e);
    crate::construction::tile_changed(world, pos);
}

/// `damage_fish`: health lost; at none the fish dies.
pub fn damage(world: &mut World, e: Entity, amount: f32) {
    let Some(mut f) = world.get_mut::<Fish>(e) else {
        return;
    };
    if !f.alive || amount <= 0.0 {
        return;
    }
    f.health = (f.health - amount).max(0.0);
    if f.health > 0.0 {
        return;
    }
    f.alive = false;
    if let Some(def) = world.get::<DmFish>(e).cloned() {
        on_death(world, e, &def);
    }
}

/// `set_status(FISH_DEAD)` from outside the processing (a trophy that comes dead).
pub fn kill(world: &mut World, e: Entity) {
    let Some(def) = world.get::<DmFish>(e).cloned() else {
        return;
    };
    let Some(mut f) = world.get_mut::<Fish>(e) else {
        return;
    };
    if !f.alive {
        return;
    }
    f.alive = false;
    f.health = 0.0;
    on_death(world, e, &def);
}

/// `set_status(FISH_ALIVE)` of a dead fish: whole again, its bites grown back, fed now, its
/// live sprite.
pub fn revive(world: &mut World, e: Entity) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(mut f) = world.get_mut::<Fish>(e) else {
        return;
    };
    if f.alive {
        return;
    }
    let damage = MAX_HEALTH - f.health;
    f.alive = true;
    f.health = MAX_HEALTH;
    f.last_fed = now;
    super::edible::regrow_bites(world, e, damage, damage);
    let live_state = world
        .get::<DmAtom>(e)
        .map(|a| (a.icon.clone(), a.icon_state.clone()))
        .and_then(|(icon, state)| world.get_resource::<IconIndex>()?.get(&icon, &state));
    if let Some(id) = live_state
        && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(e)
    {
        look.icon_state = id;
    }
}

/// `/obj/item/fish/expose_reagents`: a dead fish splashed with at least `2 × w_class` units of
/// strange reagent comes back; with less it only twitches.
pub fn expose_reagents(
    world: &mut World,
    target: Entity,
    holder: &ss13_reagents::Holder,
    modifier: f32,
) {
    if world.get::<Fish>(target).is_none_or(|f| f.alive) {
        return;
    }
    let Some(chem) = world
        .get_resource::<crate::chem::Chem>()
        .map(|c| c.0.clone())
    else {
        return;
    };
    let Some(volume) = holder
        .reagents
        .iter()
        .find(|r| chem.is_type(r.id, crate::medical::strange_reagent::STRANGE_REAGENT))
        .map(|r| r.volume * modifier)
    else {
        return;
    };
    let w_class = world.get::<DmWeight>(target).map_or(3, |w| w.w_class);
    if volume >= 2.0 * f32::from(w_class) {
        revive(world, target);
    } else {
        crate::balloon::balloon_alert_to_viewers(
            world,
            target,
            "twitches for a moment!",
            None,
            &[],
        );
    }
}

/// The lazarus injector on a fish (`use_lazarus`): `Some(true)` when it revived one (the
/// injector is spent), `Some(false)` when the fish is alive; `None` for other targets.
pub fn use_lazarus(world: &mut World, user: Entity, target: Entity) -> Option<bool> {
    if world.get::<Fish>(target)?.alive {
        crate::balloon::balloon_alert(world, user, target, "it's not dead!");
        return Some(false);
    }
    revive(world, target);
    Some(true)
}

/// `set_status(FISH_DEAD)`: the dead sprite and the death line.
fn on_death(world: &mut World, e: Entity, def: &DmFish) {
    let dead_state = (!def.icon_state_dead.is_empty())
        .then(|| world.get::<DmAtom>(e).map(|a| a.icon.clone()))
        .flatten()
        .and_then(|icon| {
            world
                .get_resource::<IconIndex>()?
                .get(&icon, &def.icon_state_dead)
        });
    if let Some(id) = dead_state
        && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(e)
    {
        look.icon_state = id;
    }
    let name = crate::chem::name_of(world, e);
    let text = def.death_text.replace("%SRC", &name);
    if let Some(at) = crate::chem::map_pos(world, e) {
        let lines =
            crate::pull::visible_message(world, at, ChatChannel::Local, (Span::Warning, text), &[]);
        for line in lines {
            world.write_message(line);
        }
    }
}

/// `examine`: size and weight for `TRAIT_EXAMINE_FISH` (a Novice angler, or the fish on a
/// trophy mount), health for `TRAIT_EXAMINE_DEEPER_FISH` (an Apprentice).
pub fn examine_lines(
    world: &World,
    examiner: Entity,
    target: Entity,
    lines: &mut Vec<(Span, String)>,
) {
    let Some(fish) = world.get::<Fish>(target) else {
        return;
    };
    let on_mount = world
        .get::<StoredIn>(target)
        .is_some_and(|s| world.get::<super::mount::FishMount>(s.0).is_some());
    if on_mount || crate::skills::fishing_insight(world, examiner, crate::skills::EXAMINE_FISH) {
        lines.push((Span::Notice, format!("It's {} cm long.", fish.size)));
        lines.push((
            Span::Notice,
            format!("It weighs {} kiloclams.", fish.weight),
        ));
    }
    if !crate::skills::fishing_insight(world, examiner, crate::skills::EXAMINE_DEEPER_FISH) {
        return;
    }
    if !fish.alive {
        lines.push((Span::Warning, "It's dead.".to_owned()));
        return;
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    let Some(def) = world.get::<DmFish>(target) else {
        return;
    };
    let aquarium = world
        .get::<StoredIn>(target)
        .and_then(|s| world.get::<Aquarium>(s.0));
    let mut warnings = Vec::new();
    if hunger(fish, def, now, STARVING_THRESHOLD * 2.0) >= STARVING_THRESHOLD {
        warnings.push("starving");
    }
    let proper = match aquarium {
        Some(_) => proper_environment(def, aquarium),
        None => {
            let path = world.get::<DmItem>(target).map_or("", |i| i.path.as_str());
            safe_out_of_water(world, target, def, path)
        }
    };
    if !proper {
        warnings.push("drowning");
    }
    match fish.health / MAX_HEALTH {
        r if r <= 0.25 => warnings.push("dying"),
        r if r <= 0.5 => warnings.push("very unhealthy"),
        r if r <= 0.75 => warnings.push("unhealthy"),
        r if r <= 0.9 => warnings.push("mostly healthy"),
        _ => {}
    }
    if !warnings.is_empty() {
        lines.push((Span::Warning, format!("It's {}.", warnings.join(", "))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_sets_the_weight_class() {
        assert_eq!(weight_class(20.0), 1);
        assert_eq!(weight_class(30.0), 1);
        assert_eq!(weight_class(31.0), 2);
        assert_eq!(weight_class(100.0), 4);
        assert_eq!(weight_class(140.0), 5);
        assert_eq!(weight_class(300.0), 6);
    }

    #[test]
    fn fish_out_of_water_die_and_fed_ones_heal() {
        let goldfish = DmFish {
            required_fluid_type: "Freshwater".into(),
            required_temperature_min: 291.15,
            required_temperature_max: 299.15,
            feeding_frequency: 300.0,
            ..default()
        };
        assert!(!proper_environment(&goldfish, None));
        // Out of water and fed: 100 health in 50 s.
        assert_eq!(health_change(false, 0.3), -2.0);
        assert_eq!(health_change(true, 0.3), 0.5);
        assert_eq!(health_change(true, 2.0), -0.5);
        let tank = Aquarium {
            fluid: "Freshwater".into(),
            temperature: 297.15,
            ..Aquarium::default()
        };
        assert!(proper_environment(&goldfish, Some(&tank)));
        let salty = Aquarium {
            fluid: "Saltwater".into(),
            ..tank.clone()
        };
        assert!(!proper_environment(&goldfish, Some(&salty)));
        let fish = Fish::new(20.0, 200.0, 0.0);
        assert_eq!(hunger(&fish, &goldfish, 150.0, 1.0), 0.5);
        assert_eq!(happiness(&fish, &goldfish, Some(&tank), 0.0), 3);
    }

    #[test]
    fn air_breathers_need_their_gases_and_pressure() {
        use ss13_atmos::{GasId, GasMixture};
        let lungfish = DmFish {
            required_fluid_type: "Air".into(),
            required_temperature_min: 273.15,
            required_temperature_max: 373.15,
            safe_air_limits: vec![
                ss13_mapload::fishing::SafeGas {
                    gas: "/datum/gas/oxygen".into(),
                    min: 12.0,
                    max: 100.0,
                },
                ss13_mapload::fishing::SafeGas {
                    gas: "/datum/gas/nitrogen".into(),
                    min: 0.0,
                    max: ss13_mapload::fishing::DM_INFINITY,
                },
            ],
            min_pressure: 50.0,
            max_pressure: 550.0,
            ..default()
        };
        // Station air: ~22 mol O2, ~82 mol N2 at 293 K, ~101 kPa.
        let mut air = GasMixture::vacuum();
        air.temperature = 293.15;
        air.set(GasId::O2, 22.0);
        air.set(GasId::N2, 82.0);
        assert!(air_ok(&lungfish, &air));
        // Plasma is not on the list.
        air.set(GasId::PLASMA, 1.0);
        assert!(!air_ok(&lungfish, &air));
        air.set(GasId::PLASMA, 0.0);
        // Too little oxygen.
        air.set(GasId::O2, 5.0);
        assert!(!air_ok(&lungfish, &air));
        assert!(!air_ok(&lungfish, &GasMixture::vacuum()));
    }
}
