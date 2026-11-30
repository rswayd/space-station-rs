//! Ghosts, the faithless and the netherworld's creatures (server), after tg
//! `space_fauna/ghost.dm`, `space_fauna/faithless.dm` and `space_fauna/netherworld/`. Their
//! trees are `crate::mobs::ai::trees` (`ghost`, `faithless`, `simple_hostile_obstacles`).
//!
//! - Ghost (`give_identity`): a random hairstyle and hair colour (half the time a beard of the
//!   same colour) as translucent overlays and the name "ghost of <first> <last>"; the vengeful
//!   spirit (`/swarm`) keeps its own. It glows (`light_range` 2.5, `light_power` 0.6) and leaves
//!   ectoplasm (`death_drops`) when it disintegrates.
//! - Faithless: `TRAIT_SPACEWALK` (steps in space without a backup, `crate::spacemove`); its
//!   landed blow knocks the living down 12% of the time (`Paralyze` 2 s); a blow on someone in
//!   crit or worse that nobody pulls grabs them instead (`mob_grabber`, `steal_from_others`
//!   off); its player pries airlocks open out of combat mode (`door_pryer`, 10 s,
//!   `crate::doors::door_pryer`).
//! - Creature, mi-go, blank body (`health_scaling_effects`): from full health down to a quarter
//!   their blows grow (creature +15..30, blank body +8..14) and the creature and the mi-go get
//!   faster (-1.5 ds a tile). The hatchling is smaller (`initial_size` 0.85).
//! - Mi-go: a random noise from `migo_sounds` when it speaks and 5% a second while conscious
//!   (the hatsune mi-go has its own); an AI step swerves 45 degrees either way with `dodge_prob`
//!   (10% at full health to 50% at a quarter); one in a thousand is a hatsune mi-go, which drops
//!   a piano synth.
//! - A player's ghost, faithless or netherworld creature attacks the living it clicks
//!   (`UnarmedAttack` -> `melee_attack`).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::{IconIndex, is_under};
use ss13_mapload::mobs::MobDef;
use ss13_mapload::sound::files;
use ss13_shared::appearance::Overlay;
use ss13_shared::chat::{ChatChannel, Span};
use ss13_shared::{Appearance, Dir, LightSource, Optics, TilePos};
use ss13_world::{Mover, SpatialIndex};

use super::BasicMob;
use crate::combat::CombatRng;
use crate::health::{Health, Stat};
use crate::pull::{GrabState, PullSlowdown, PulledBy, Pulling};
use crate::server::PlayerMob;
use crate::status_effects::Incap;

pub const GHOST: &str = "/mob/living/basic/ghost";
const GHOST_SWARM: &str = "/mob/living/basic/ghost/swarm";
pub const FAITHLESS: &str = "/mob/living/basic/faithless";
const CREATURE: &str = "/mob/living/basic/creature";
const HATCHLING: &str = "/mob/living/basic/creature/hatchling";
const BLANKBODY: &str = "/mob/living/basic/blankbody";
const MIGO: &str = "/mob/living/basic/migo";
const HATSUNE: &str = "/mob/living/basic/migo/hatsune";
const ECTOPLASM: &str = "/obj/item/ectoplasm";
const PIANO_SYNTH: &str = "/obj/item/instrument/piano_synth";
const HAIR_DMI: &str = "icons/mob/human/human_face.dmi";
/// `ghost_hair.alpha`.
const HAIR_ALPHA: u8 = 200;
/// The faithless' `paralyze_chance` (percent) and `paralyze_duration`.
const PARALYZE_CHANCE: f32 = 12.0;
const PARALYZE_SECS: f32 = 2.0;
/// `door_pryer` default `pry_time`, deciseconds.
const PRY_DS: f32 = 100.0;
/// The mi-go's `prob(0.1)` hatsune roll and its `SPT_PROB(5)` noise (percent a second).
const HATSUNE_CHANCE: f32 = 0.1;
const NOISE_CHANCE: f64 = 5.0;
/// `migo_sounds` is [`files::MIGO`] but its last entry, the hatsune mi-go's own sound.
const MIGO_SOUNDS: usize = files::MIGO.len() - 1;
/// The ghost's `light_range`, `light_power` (`OVERLAY_LIGHT`, white).
const GHOST_LIGHT: LightSource = LightSource {
    range: 2.5,
    power: 0.6,
    color: [255, 255, 255],
    height: 1.0,
    angle: 360,
    dir: Dir::South,
    offset: [0, 0],
};

/// A mob of this module: its player's clicks attack (`UnarmedAttack`).
#[derive(Component, Clone, Copy, Debug)]
pub struct Nether;

/// The faithless: `mob_grabber`, `door_pryer`, the knockdown.
#[derive(Component, Clone, Copy, Debug)]
pub struct Faithless;

/// `TRAIT_SPACEWALK`: `Process_Spacemove` always lets it step (`crate::spacemove`).
#[derive(Component, Clone, Copy, Debug)]
pub struct Spacewalk;

/// A ghost's `give_identity` hair: `(icon_state, colour)` of its hair and beard.
#[derive(Component, Clone, Debug, Default)]
pub struct GhostHair {
    hair: Option<(&'static str, [u8; 3])>,
    facial: Option<(&'static str, [u8; 3])>,
}

/// `/datum/component/health_scaling_effects` with tg's default thresholds (full effect at a
/// quarter of the health, none at full) and only the "min health" ends these mobs set.
#[derive(Component, Clone, Copy, Debug)]
pub struct HealthScaling {
    /// `min_health_attack_modifier_lower`/`_upper`.
    attack: (f32, f32),
    /// `min_health_slowdown`, deciseconds a tile.
    slowdown: f32,
    /// `initial(melee_damage_lower)`, `initial(melee_damage_upper)`, `speed`.
    base: (f32, f32, f32),
}

/// A mi-go: its `dodge_prob` (percent), the hatsune one's sound.
#[derive(Component, Clone, Copy, Debug)]
pub struct Migo {
    pub dodge_prob: f32,
    hatsune: bool,
}

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            nether_clicks
                .after(crate::click::ResolveClicks)
                .before(crate::health::HealthSystems),
            scale_with_health.after(crate::health::HealthSystems),
            (migo_noises, migo_speech),
        ),
    );
}

/// `Initialize` of the ghosts, the faithless and the netherworld creatures.
pub(super) fn attach(world: &mut World, mob: Entity, def: &MobDef) {
    let path = def.path.as_str();
    if is_under(path, GHOST) {
        world.entity_mut(mob).insert(Nether);
        if !is_under(path, GHOST_SWARM) {
            give_identity(world, mob);
        }
        match world.get_mut::<Optics>(mob) {
            Some(mut optics) if optics.light.is_none() => optics.light = Some(GHOST_LIGHT),
            Some(_) => {}
            None => {
                world.entity_mut(mob).insert(Optics {
                    light: Some(GHOST_LIGHT),
                    ..default()
                });
            }
        }
    } else if is_under(path, FAITHLESS) {
        world.entity_mut(mob).insert((Nether, Faithless, Spacewalk));
    } else if is_under(path, CREATURE) {
        world.entity_mut(mob).insert(Nether);
        // `health_scaling = FALSE` of the hatchling.
        if !is_under(path, HATCHLING) {
            world
                .entity_mut(mob)
                .insert(HealthScaling::new(def, (15.0, 30.0), -1.5));
        } else if let Some(mut appearance) = world.get_mut::<Appearance>(mob) {
            // `update_transform(initial_size)`: scaled, and lowered by
            // `get_transform_translation_size` to keep its feet on the floor.
            appearance.scale = [0.85, 0.85];
            appearance.pixel_offset[1] -= 2;
        }
    } else if is_under(path, BLANKBODY) {
        world
            .entity_mut(mob)
            .insert((Nether, HealthScaling::new(def, (8.0, 14.0), 0.0)));
    } else if is_under(path, MIGO) {
        let hatsune = is_under(path, HATSUNE);
        world.entity_mut(mob).insert((
            Nether,
            Migo {
                dodge_prob: 10.0,
                hatsune,
            },
            HealthScaling::new(def, (0.0, 0.0), -1.5),
        ));
        // `prob(0.1)`: a hatsune mi-go in its place.
        if !hatsune && world.resource_mut::<CombatRng>().chance(HATSUNE_CHANCE) {
            world.commands().queue(move |world: &mut World| {
                let Some(&pos) = world.get::<TilePos>(mob) else {
                    return;
                };
                if super::spawn::spawn_mob(world, HATSUNE, pos).is_some() {
                    world.despawn(mob);
                }
            });
        }
    }
}

impl HealthScaling {
    fn new(def: &MobDef, attack: (f32, f32), slowdown: f32) -> Self {
        Self {
            attack,
            slowdown,
            base: (def.melee_damage_lower, def.melee_damage_upper, def.speed),
        }
    }
}

/// `ghost/give_identity` with `random_identity`.
fn give_identity(world: &mut World, mob: Entity) {
    use crate::human::{FACIAL_HAIR_STYLES, HAIR_COLORS, HAIR_STYLES};
    let mut rng = CombatRng(world.resource::<CombatRng>().0);
    let mut pick = |n: usize| rng.range(0, n as u32 - 1) as usize;
    let c = HAIR_COLORS[pick(HAIR_COLORS.len())];
    let color = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
    let hair = Some((HAIR_STYLES[pick(HAIR_STYLES.len())], color));
    let facial =
        (pick(2) == 0).then(|| (FACIAL_HAIR_STYLES[pick(FACIAL_HAIR_STYLES.len())], color));
    let name = world.get_resource::<crate::jobs::Jobs>().and_then(|jobs| {
        let names = &jobs.data.names;
        let firsts = if pick(2) == 0 {
            &names.first_male
        } else {
            &names.first_female
        };
        if firsts.is_empty() || names.last.is_empty() {
            return None;
        }
        Some(format!(
            "ghost of {} {}",
            firsts[pick(firsts.len())],
            names.last[pick(names.last.len())]
        ))
    });
    world.resource_mut::<CombatRng>().0 = rng.0;
    let mut e = world.entity_mut(mob);
    e.insert(GhostHair { hair, facial });
    if let Some(name) = name {
        e.insert(Name::new(name));
    }
}

/// The ghost's hair overlays (beard under the hair), for `crate::mobs::set_look`.
pub fn overlays(world: &World, mob: Entity) -> Vec<Overlay> {
    let (Some(hair), Some(index)) = (
        world.get::<GhostHair>(mob),
        world.get_resource::<IconIndex>(),
    ) else {
        return Vec::new();
    };
    [hair.facial, hair.hair]
        .into_iter()
        .flatten()
        .filter_map(|(state, [r, g, b])| {
            let mut overlay = Overlay::new(index.get(HAIR_DMI, state)?);
            overlay.color = Some([r, g, b, HAIR_ALPHA]);
            Some(overlay)
        })
        .collect()
}

/// `death_drops`: the ghost's ectoplasm, the hatsune mi-go's piano synth.
pub(super) fn on_death(world: &mut World, def: &MobDef, pos: TilePos) {
    if is_under(&def.path, GHOST) {
        crate::construction::spawn_obj(world, ECTOPLASM, pos);
    } else if is_under(&def.path, HATSUNE) {
        crate::construction::spawn_obj(world, PIANO_SYNTH, pos);
    }
}

/// `mob_grabber/grab_mob` (`COMSIG_HOSTILE_PRE_ATTACKINGTARGET`) of the faithless: someone in
/// crit or worse whom nobody pulls is grabbed (`grabbedby` -> `start_pulling`) instead of hit.
pub fn pre_melee(world: &mut World, attacker: Entity, target: Entity) -> bool {
    if world.get::<Faithless>(attacker).is_none()
        || world
            .get::<Stat>(target)
            .is_none_or(|s| *s == Stat::Conscious)
        || world.get::<PulledBy>(target).is_some()
        || !crate::pull::can_be_pulled(world, attacker, target)
    {
        return false;
    }
    world
        .entity_mut(attacker)
        .insert((Pulling(target), GrabState::Passive, PullSlowdown(0.0)));
    crate::medical::diseases::touch(world, attacker, target);
    let Some(&pos) = world.get::<TilePos>(target) else {
        return true;
    };
    let (user, victim) = (
        ss13_chat::capitalize(&super::defense::name_of(world, attacker)),
        super::defense::name_of(world, target),
    );
    let chat = crate::pull::visible_message(
        world,
        pos,
        ChatChannel::Combat,
        (Span::Warning, format!("{user} пассивно хватает {victim}!")),
        &[(
            target,
            Span::Warning,
            format!("{user} пассивно хватает вас!"),
        )],
    );
    for message in chat {
        world.write_message(message);
    }
    true
}

/// The faithless' `melee_attack`: `prob(paralyze_chance)` knocks the living target down.
pub fn after_melee(world: &mut World, attacker: Entity, target: Entity) {
    if world.get::<Faithless>(attacker).is_none()
        || world.get::<Health>(target).is_none()
        || !world.resource_mut::<CombatRng>().chance(PARALYZE_CHANCE)
    {
        return;
    }
    crate::status_effects::apply(world, target, Incap::Paralyze, PARALYZE_SECS);
    let Some(&pos) = world.get::<TilePos>(target) else {
        return;
    };
    let (user, victim) = (
        ss13_chat::capitalize(&super::defense::name_of(world, attacker)),
        super::defense::name_of(world, target),
    );
    let chat = crate::pull::visible_message(
        world,
        pos,
        ChatChannel::Combat,
        (Span::Danger, format!("{user} сбивает {victim} с ног!")),
        &[(
            target,
            Span::UserDanger,
            format!("{user} сбивает вас с ног!"),
        )],
    );
    for message in chat {
        world.write_message(message);
    }
}

/// `health_scaling_effects/on_health_changed` -> `update_stats` (and the mi-go's
/// `update_dodge_chance`).
// Cost: only mobs whose health changed this tick.
fn scale_with_health(
    mut mobs: Query<
        (
            &Health,
            &HealthScaling,
            &mut BasicMob,
            &mut Mover,
            Option<&mut Migo>,
        ),
        Changed<Health>,
    >,
) {
    for (health, scaling, mut basic, mut mover, migo) in &mut mobs {
        let percentage = health.health() / health.max.max(f32::EPSILON);
        // `INVERSE_LERP(min_health_threshold, max_health_threshold, ...)` of 0.25 and 1.
        let ratio = ((percentage - 0.25) / 0.75).clamp(0.0, 1.0);
        let (lower, upper, speed) = scaling.base;
        // `LERP(min, max = 0, ratio)`.
        let towards_min = 1.0 - ratio;
        let (attack_lower, attack_upper) = (
            lower + scaling.attack.0 * towards_min,
            upper + scaling.attack.1 * towards_min,
        );
        if basic.def.melee_damage_lower != attack_lower
            || basic.def.melee_damage_upper != attack_upper
        {
            let def = std::sync::Arc::make_mut(&mut basic.def);
            def.melee_damage_lower = attack_lower;
            def.melee_damage_upper = attack_upper;
        }
        if scaling.slowdown != 0.0 {
            let delay = (speed + scaling.slowdown * towards_min).max(0.0) / 10.0;
            if mover.delay != delay {
                mover.delay = delay;
            }
        }
        if let Some(mut migo) = migo {
            // `LERP(50, 10, health_ratio)`.
            migo.dodge_prob = 50.0 - 40.0 * ratio;
        }
    }
}

/// `make_migo_sound`.
fn migo_noise(world: &mut World, migo: Entity) {
    let (Some(&pos), Some(hatsune)) = (
        world.get::<TilePos>(migo),
        world.get::<Migo>(migo).map(|m| m.hatsune),
    ) else {
        return;
    };
    let sound = if hatsune {
        files::MIGO[MIGO_SOUNDS]
    } else {
        let i = world
            .resource_mut::<CombatRng>()
            .range(0, MIGO_SOUNDS as u32 - 1);
        files::MIGO[i as usize]
    };
    crate::sound::playsound(world, crate::sound::PlaySound::new(pos, sound, 50.0, true));
}

/// `migo/Life`: `SPT_PROB(5, seconds_per_tick)` while conscious.
// Cost: per tick, one roll per mi-go (a handful on a map).
fn migo_noises(world: &mut World) {
    let dt = world.resource::<Time>().delta_secs_f64();
    let chance = ((1.0 - (1.0 - NOISE_CHANCE / 100.0).powf(dt)) * 100.0) as f32;
    let migos: Vec<Entity> = world
        .query_filtered::<(Entity, &Stat), With<Migo>>()
        .iter(world)
        .filter(|(_, s)| **s == Stat::Conscious)
        .map(|(e, _)| e)
        .collect();
    for migo in migos {
        if world.resource_mut::<CombatRng>().chance(chance) {
            migo_noise(world, migo);
        }
    }
}

/// `migo/send_speech`: a conscious mi-go that speaks makes a noise.
fn migo_speech(world: &mut World, mut cursor: Local<MessageCursor<ss13_chat::server::Spoke>>) {
    let Some(messages) = world.get_resource::<Messages<ss13_chat::server::Spoke>>() else {
        return;
    };
    let speakers: Vec<Entity> = cursor.read(messages).map(|s| s.speaker).collect();
    for speaker in speakers {
        if world.get::<Migo>(speaker).is_some()
            && world.get::<Stat>(speaker) == Some(&Stat::Conscious)
        {
            migo_noise(world, speaker);
        }
    }
}

/// `migo/Move` -> `dodge` of an AI-driven mi-go: with `dodge_prob` the step swerves 45 degrees
/// either way, if that step is free; else the step stays.
pub fn dodge(world: &mut World, mob: Entity, from: TilePos, dir: Dir) -> Dir {
    let Some(prob) = world.get::<Migo>(mob).map(|m| m.dodge_prob) else {
        return dir;
    };
    if world.get::<PlayerMob>(mob).is_some() {
        return dir;
    }
    let steps = {
        let mut rng = world.resource_mut::<CombatRng>();
        if !rng.chance(prob) {
            return dir;
        }
        if rng.range(0, 1) == 0 { 1 } else { -1 }
    };
    let swerve = super::ai::movement::turn(dir, steps);
    if super::ai::movement::can_step(world.resource::<SpatialIndex>(), mob, from, swerve) {
        swerve
    } else {
        dir
    }
}

/// A player's netherworld mob clicking: the faithless pries an airlock (`door_pryer`), every
/// one of them attacks the living next to it.
fn nether_clicks(world: &mut World, mut clicks: Local<MessageCursor<crate::click::ClickResolved>>) {
    let clicks: Vec<crate::click::ClickResolved> = clicks
        .read(world.resource::<Messages<crate::click::ClickResolved>>())
        .copied()
        .collect();
    for click in clicks {
        let (mob, target) = (click.mob, click.target);
        if world.get::<Nether>(mob).is_none()
            || mob == target
            || click.modifiers.right
            || world.get::<Stat>(mob) != Some(&Stat::Conscious)
            || click
                .mob_pos
                .chebyshev(click.target_pos)
                .is_none_or(|d| d > 1)
        {
            continue;
        }
        if world.get::<Faithless>(mob).is_some()
            && crate::doors::door_pryer(
                world,
                crate::tools::Actor {
                    client: click.client,
                    mob,
                    item: None,
                },
                target,
                PRY_DS,
            )
        {
            continue;
        }
        if world.get::<Health>(target).is_some() {
            super::defense::melee_attack(world, mob, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    fn world_with(health: f32) -> (World, Entity) {
        let mut world = World::new();
        let def = MobDef {
            path: CREATURE.into(),
            max_health: 100.0,
            melee_damage_lower: 20.0,
            melee_damage_upper: 30.0,
            speed: 2.0,
            ..default()
        };
        let mut h = Health::basic(100.0, [1.0; 5]);
        h.adjust(crate::health::DamageType::Brute, 100.0 - health);
        let scaling = HealthScaling::new(&def, (15.0, 30.0), -1.5);
        let mob = world
            .spawn((
                h,
                scaling,
                BasicMob {
                    def: std::sync::Arc::new(def),
                    icon_living: String::new(),
                    icon_dead: String::new(),
                    mouth: false,
                },
                Mover::new(0.2),
                Migo {
                    dodge_prob: 10.0,
                    hatsune: false,
                },
            ))
            .id();
        (world, mob)
    }

    #[test]
    fn hurt_creatures_hit_harder_and_move_faster() {
        let (mut world, mob) = world_with(25.0);
        world.run_system_once(scale_with_health).unwrap();
        let basic = world.get::<BasicMob>(mob).unwrap();
        assert_eq!(
            (basic.def.melee_damage_lower, basic.def.melee_damage_upper),
            (35.0, 60.0)
        );
        assert!((world.get::<Mover>(mob).unwrap().delay - 0.05).abs() < 1e-6);
        assert_eq!(world.get::<Migo>(mob).unwrap().dodge_prob, 50.0);

        let (mut world, mob) = world_with(100.0);
        world.run_system_once(scale_with_health).unwrap();
        let basic = world.get::<BasicMob>(mob).unwrap();
        assert_eq!(basic.def.melee_damage_lower, 20.0);
        assert!((world.get::<Mover>(mob).unwrap().delay - 0.2).abs() < 1e-6);
        assert_eq!(world.get::<Migo>(mob).unwrap().dodge_prob, 10.0);
    }
}
