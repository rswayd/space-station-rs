//! The Path of Void's own things (`knowledge/void_lore.dm`): the cold its rituals want, the void
//! prison (`items/voidballd.dm`), the seeking blade's leap at a marked target, the void conduit
//! (`structures/void_conduit.dm`) and what the Waltz at the End of Time adds to the storm in
//! [`crate::antag::heretic::paths`]: doors, windows and air battered, the station-wide void
//! storm and deflected projectiles.
//!
//! - The prison smashed in hand puts every unmarked non-heretic in view (3) in stasis for 10 s:
//!   a second after the ball opens they are inside it (out of reach, unhurt, whispering), then
//!   it closes and leaves a stack of chill.
//! - A sickly blade on a space, snow or airless floor at or below 0 °C opens a conduit after
//!   5 s (the blade shatters): for a minute it pulses every 2 s, the wave reaching a tile a
//!   second per tile of distance (8), chilling the crew, shielding heretics from low pressure
//!   for 15 s and wearing down doors, windows and grilles.
// Cost: the conduit's view (17x17 tiles) once per pulse and its wave tiles when they land; the
// storm's 21x21 tiles once per 2 s for the one ascended heretic.

use bevy::ecs::message::MessageCursor;

use super::*;
use crate::animation::play as play_animation;
use crate::effects::temp_visual::{self, TempVisual, Visual};
use crate::looping_sound::{BASE, LoopDef};
use crate::sound::PlaySound;
use ss13_shared::animation::{Animation, AnimationStep, Easing, TransformAnimation};

pub const VOID_PRISON: &str = "/obj/item/void_prison";
pub const VOID_CONDUIT: &str = "/obj/structure/void_conduit";
const VOID_START: &str = "/datum/heretic_knowledge/limited_amount/starting/base_void";
const VOID_ARMOR: &str = "/datum/heretic_knowledge/armor/void";
const VOID_PRISON_KNOWLEDGE: &str = "/datum/heretic_knowledge/void_prison";
const VOID_UPGRADE: &str = "/datum/heretic_knowledge/blade_upgrade/void";
const CONDUIT_KNOWLEDGE: &str = "/datum/heretic_knowledge/void_conduit";
const VOID_FINAL: &str = crate::antag::heretic::paths::VOID_FINAL;
/// `T0C`.
const T0C: f64 = 273.15;
/// `void_prison` `closet_blacklist`.
const CLOSET_BLACKLIST: [&str; 4] = [
    "/obj/structure/closet/crate",
    "/obj/structure/closet/body_bag",
    "/obj/structure/closet/cardboard",
    "/obj/structure/closet/infinite",
];
const CLOSET: &str = "/obj/structure/closet";
/// `/datum/status_effect/void_prison` `duration`; `enter_prison` a second in.
const PRISON_SECS: f64 = 10.0;
const PRISON_ENTER_SECS: f64 = 1.0;
/// `QDEL_IN(stasis_overlay, 1.1 SECONDS)`.
const PRISON_CLOSE_SECS: f64 = 1.1;
/// `/datum/status_effect/void_conduit` `duration`.
const CONDUIT_BUFF_SECS: f64 = 15.0;
/// The conduit's `effect_range`, lifetime and `SSobj` period.
const CONDUIT_RANGE: u32 = 8;
const CONDUIT_SECS: f64 = 60.0;
const CONDUIT_PULSE_SECS: f64 = 2.0;
/// `create_conduit`'s `do_after(5 SECONDS)`, deciseconds.
const CONDUIT_OPEN_DS: f32 = 50.0;
/// `ABOVE_ALL_MOB_LAYER`; turf overlays sit on the floor plane.
const ABOVE_ALL_MOB_LAYER: f32 = 4.7;
const FLOOR_PLANE: i16 = -6;
const EFFECTS_DMI: &str = "icons/effects/effects.dmi";
const DOOR: &str = "/obj/machinery/door";
const DOOR_ASSEMBLY: &str = "/obj/structure/door_assembly";
const WINDOW: &str = "/obj/structure/window";
const GRILLE: &str = "/obj/structure/grille";
const HARVESTER: &str = "/mob/living/basic/construct/harvester";

/// `/datum/looping_sound/void_conduit`.
const CONDUIT_LOOP: LoopDef = LoopDef {
    path: "/datum/looping_sound/void_conduit",
    mid_sounds: &[("sound/ambience/misc/ambiatm1.ogg", 1)],
    mid_length: 1.0,
    extra_range: 10.0,
    volume: 40.0,
    falloff_distance: 5.0,
    falloff_exponent: 20.0,
    ..BASE
};

/// `/datum/status_effect/void_prison` on a mob.
#[derive(Component, Clone, Debug)]
pub struct VoidPrisoned {
    pub until: f64,
    pub enter_at: f64,
    /// `stasis_overlay`: the ball the mob goes into.
    pub ball: Entity,
    /// `TRAIT_GODMODE` while inside: the health it went in with.
    pub held: Option<(Health, Stat)>,
}

/// `/datum/status_effect/void_conduit`: `TRAIT_RESISTLOWPRESSURE` until then
/// ([`crate::antag::heretic::paths::grants`]).
#[derive(Component, Clone, Copy, Debug)]
pub struct VoidConduitBuff {
    pub until: f64,
}

/// `/obj/structure/void_conduit`.
#[derive(Component, Clone, Debug, Default)]
pub struct VoidConduit {
    pub until: f64,
    pub next_pulse: f64,
    /// The `voidtile` overlays on the open tiles it sees.
    pub overlays: Vec<(TilePos, Entity)>,
    /// Waves still travelling: when they land and on which tiles.
    pub waves: Vec<(f64, Vec<TilePos>)>,
}

/// `/obj/effect/temp_visual/void_conduit_opening` while its heretic drives the blade in.
#[derive(Component, Clone, Copy, Debug)]
pub struct ConduitOpening {
    pub started: f64,
}

/// A sickly blade at work on a floor (`create_conduit`'s `do_after` target): the opening visual.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct OpeningOf(Entity);

/// The ascended Void heretic's station-wide storm (`void_final` `storm`).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct VoidWeather {
    pub running: bool,
}

pub(super) fn build(app: &mut App) {
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    // `COMSIG_HERETIC_BLADE_PREATTACK` of the void conduit knowledge: a sickly blade on a cold
    // space, snow or airless floor (before the other heretic item clicks).
    app.add_click_handler(ClickPhase::HeldOnTarget, 1390, |w, c| {
        c.held
            .is_some_and(|h| blade_on_floor(w, c.client, c.mob, h, c.target, c.pos))
    });
    app.init_resource::<VoidWeather>()
        .add_systems(
            Update,
            blade_leaps
                .after(crate::click::ResolveClicks)
                .before(crate::combat::MeleeSystems),
        )
        .add_systems(Update, void_tick.before(crate::health::HealthSystems));
}

fn living_path(world: &World, e: Entity) -> Option<String> {
    world
        .get::<crate::mobs::BasicMob>(e)
        .map(|b| b.def.path.clone())
}

fn has_mark(world: &World, e: Entity) -> bool {
    let t = now(world);
    world.get::<AshMark>(e).is_some_and(|m| m.until > t)
        || world
            .get::<crate::antag::heretic::paths::PathMark>(e)
            .is_some_and(|m| m.until > t)
}

// ---------------------------------------------------------------------------------------------
// Rituals

/// `recipe_snowflake_check` of the Void rituals that want the cold (the start, the armor and
/// the ascension): an open turf at or below `T0C`.
pub(super) fn cold_check(world: &mut World, client: Entity, path: &str, loc: TilePos) -> bool {
    let (place, cold) = match path {
        VOID_START => (
            "ритуал провален, неподходящая локация!",
            "ритуал провален, не достаточно холодно!",
        ),
        VOID_ARMOR => (
            "ритуал провален, неподходящее место!",
            "ритуал провален, недостаточно холодно!",
        ),
        VOID_FINAL => (
            "ритуал провален, неподходящее место!",
            "ритуал провален, не достаточно холодно!",
        ),
        _ => return true,
    };
    let temperature = world
        .get_resource::<ss13_atmos::Atmos>()
        .and_then(|a| a.temperature(loc));
    match temperature {
        None => {
            tell(world, client, Span::Warning, place);
            false
        }
        Some(t) if t > T0C => {
            tell(world, client, Span::Warning, cold);
            false
        }
        Some(_) => true,
    }
}

/// `void_prison/recipe_snowflake_check`: crates, body bags, boxes and infinite closets do not
/// count.
pub(super) fn prison_atoms(path: &str, atoms: &mut Vec<Candidate<Entity>>) {
    if path != VOID_PRISON_KNOWLEDGE {
        return;
    }
    atoms.retain(|c| {
        !knowledge::is_type(&c.path, CLOSET)
            || !CLOSET_BLACKLIST
                .iter()
                .any(|root| knowledge::is_type(&c.path, root))
    });
}

/// `void_prison/cleanup_atoms`: the closet's contents are dumped before it goes.
pub(super) fn dump_closets(world: &mut World, path: &str, atoms: &[Entity]) {
    if path != VOID_PRISON_KNOWLEDGE {
        return;
    }
    for &closet in atoms {
        if world.get::<crate::closets::Closet>(closet).is_none() {
            continue;
        }
        let Some(&pos) = world.get::<TilePos>(closet) else {
            continue;
        };
        let items: Vec<Entity> = world
            .get::<crate::storage::Stored>(closet)
            .map(|s| s.items().to_vec())
            .unwrap_or_default();
        for item in items {
            crate::storage::take_out(world, item, pos);
        }
        let mut q = world.query::<(Entity, &crate::closets::InCloset)>();
        let mobs: Vec<Entity> = q
            .iter(world)
            .filter(|(_, c)| c.closet == closet)
            .map(|(e, _)| e)
            .collect();
        for mob in mobs {
            crate::closets::let_out(world, mob);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The void prison

/// `/obj/item/void_prison/attack_self`.
pub fn smash_prison(world: &mut World, client: Entity, mob: Entity, item: Entity) {
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::sound::playsound(world, PlaySound::new(pos, "shatter", 50.0, true));
        crate::sound::playsound(
            world,
            PlaySound::new(pos, "sound/effects/magic/voidblink.ogg", 50.0, false),
        );
    }
    let name = name_of(world, item);
    if is_heretic_or_monster(world, mob) {
        tell(
            world,
            client,
            Span::Mansus,
            format!("You smash {name}, releasing its power around you!"),
        );
        let seen: Vec<Entity> = crate::medical::fear::in_view(world, mob, 3)
            .into_iter()
            .filter(|&e| is_living(world, e) && world.get::<crate::closets::InCloset>(e).is_none())
            .collect();
        for victim in seen {
            if is_heretic_or_monster(world, victim) || has_mark(world, victim) {
                continue;
            }
            let victim_name = name_of(world, victim);
            if crate::spells::can_block_magic(world, victim, crate::spells::MAGIC_RESISTANCE) {
                crate::medical::visible(
                    world,
                    victim,
                    "Перед вами начинает открываться зияющая Пустота, но огромная волна жара \
                     разрывает её на части! Вы защищены!!",
                    &format!(
                        "Вихрящаяся холодная пустота окутывает {victim_name}, но {victim_name} \
                         вырывается на свободу во вспышке жара!"
                    ),
                    Span::Danger,
                );
                continue;
            }
            swallowed(world, victim, &victim_name);
        }
    } else if crate::spells::can_block_magic(world, mob, crate::spells::MAGIC_RESISTANCE) {
        tell(
            world,
            client,
            Span::Hypnophrase,
            format!("You smash {name}, but its power begins to encompass you!"),
        );
        let user = name_of(world, mob);
        crate::medical::visible(
            world,
            mob,
            "A yawning void begins to open before you, but a great wave of heat bursts it apart! \
             You are protected!!",
            &format!(
                "A swirling, cold void wraps around {user}, but they burst free in a wave of heat!"
            ),
            Span::Danger,
        );
    } else {
        tell(
            world,
            client,
            Span::Hypnophrase,
            format!("You smash {name}, but its power begins to encompass you!"),
        );
        let user = name_of(world, mob);
        swallowed(world, mob, &user);
    }
    despawn_held(world, mob, item);
}

fn swallowed(world: &mut World, victim: Entity, name: &str) {
    crate::medical::visible(
        world,
        victim,
        "A yawning void opens before you! You are swallowed by the darkness, and find yourself in \
         complete nothingness...",
        &format!("A swirling, cold void wraps around {name}!"),
        Span::Danger,
    );
    apply_prison(world, victim);
}

/// `apply_status_effect(/datum/status_effect/void_prison)`: the ball opens around the mob, the
/// mob goes in a second later.
fn apply_prison(world: &mut World, mob: Entity) {
    if world.get::<VoidPrisoned>(mob).is_some() {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let t = now(world);
    let mut visual = Visual::new(ECULT_DMI, "voidball_effect", PRISON_SECS + 5.0);
    visual.layer = ABOVE_ALL_MOB_LAYER;
    visual.dir = Some(ss13_shared::Dir::South);
    // Without the sprite the ball is still the container.
    let ball = temp_visual::spawn(world, pos, visual).unwrap_or_else(|| {
        world
            .spawn((
                pos,
                TempVisual {
                    until: t + PRISON_SECS + 5.0,
                },
            ))
            .id()
    });
    flick_state(world, ball, "voidball_opening");
    world.entity_mut(mob).insert(VoidPrisoned {
        until: t + PRISON_SECS,
        enter_at: t + PRISON_ENTER_SECS,
        ball,
        held: None,
    });
    if let Some(mut alerts) = world.get_mut::<crate::breath::Alerts>(mob) {
        alerts.throw(
            crate::breath::AlertCategory::VoidPrison,
            "heretic_template",
            0,
        );
    }
}

/// `flick(state, ball)` of a state of the ball's own dmi.
fn flick_state(world: &mut World, e: Entity, state: &str) {
    let Some(id) = icon(world, ECULT_DMI, state) else {
        return;
    };
    play_animation(
        world,
        e,
        Animation::Flick {
            state: id,
            duration_ds: None,
        },
    );
}

/// `enter_prison`: into the ball, `TRAIT_GODMODE`, `TRAIT_NO_TRANSFORM`, `TRAIT_FORCE_WHISPER`.
fn enter_prison(world: &mut World, mob: Entity, prison: &mut VoidPrisoned) {
    if world.get_entity(prison.ball).is_err() {
        return;
    }
    if let Some(&pos) = world.get::<TilePos>(mob) {
        world.entity_mut(prison.ball).insert(pos);
    }
    crate::closets::put_mob_inside(world, mob, prison.ball);
    prison.held = world
        .get::<Health>(mob)
        .cloned()
        .zip(world.get::<Stat>(mob).copied());
    world.entity_mut(mob).insert(prison.clone());
    crate::medical::traumas::refresh(world, mob);
}

/// `void_prison/on_remove`: a stack of chill for non-heretics, out of the ball, which closes.
fn leave_prison(world: &mut World, mob: Entity, prison: VoidPrisoned) {
    world.entity_mut(mob).remove::<VoidPrisoned>();
    if let Some(mut alerts) = world.get_mut::<crate::breath::Alerts>(mob) {
        alerts.clear(crate::breath::AlertCategory::VoidPrison);
    }
    if !is_heretic(world, mob) {
        crate::antag::heretic::paths::apply_chill(world, mob, 1);
    }
    if prison.held.is_some() {
        crate::closets::let_out(world, mob);
        crate::medical::traumas::refresh(world, mob);
    }
    if world.get_entity(prison.ball).is_ok() {
        flick_state(world, prison.ball, "voidball_closing");
        if let Some(id) = icon(world, ECULT_DMI, "voidball_closed")
            && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(prison.ball)
        {
            look.icon_state = id;
        }
        let t = now(world);
        world.entity_mut(prison.ball).insert(TempVisual {
            until: t + PRISON_CLOSE_SECS,
        });
    }
}

/// `TRAIT_FORCE_WHISPER` of the prison (read by [`crate::medical::traumas::refresh`]).
pub fn imprisoned(world: &World, mob: Entity) -> bool {
    world
        .get::<VoidPrisoned>(mob)
        .is_some_and(|p| p.held.is_some())
}

fn tick_prisons(world: &mut World, t: f64) {
    let mut q = world.query::<(Entity, &VoidPrisoned)>();
    let all: Vec<(Entity, VoidPrisoned)> = q.iter(world).map(|(e, p)| (e, p.clone())).collect();
    for (mob, mut prison) in all {
        if world.get_entity(mob).is_err() {
            continue;
        }
        if prison.until <= t {
            leave_prison(world, mob, prison);
            continue;
        }
        if prison.held.is_none() && prison.enter_at <= t {
            enter_prison(world, mob, &mut prison);
        }
        // `TRAIT_GODMODE`: nothing that happens to it inside sticks.
        if let Some((health, stat)) = &prison.held {
            if world.get::<Health>(mob) != Some(health) {
                world.entity_mut(mob).insert(health.clone());
            }
            if world.get::<Stat>(mob) != Some(stat) {
                world.entity_mut(mob).insert(*stat);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The seeking blade

/// `blade_upgrade/void/do_ranged_effects`: a sickly blade clicked on a marked living mob at
/// range puts the heretic next to it on its side and strikes (`melee_attack_chain`).
fn blade_leaps(world: &mut World, mut clicks: Local<MessageCursor<crate::click::RangedClick>>) {
    let clicks: Vec<crate::click::RangedClick> = clicks
        .read(world.resource::<Messages<crate::click::RangedClick>>())
        .copied()
        .collect();
    for click in clicks {
        let (mob, target) = (click.mob, click.target);
        if !world
            .get::<Heretic>(mob)
            .is_some_and(|h| h.has(VOID_UPGRADE))
            || !is_living(world, target)
            || !has_mark(world, target)
        {
            continue;
        }
        let Some(held) = world.get::<Inventory>(mob).and_then(Inventory::active_item) else {
            continue;
        };
        if !is_blade(world, held) {
            continue;
        }
        let Some(dir) = crate::mobs::ai::movement::dir_towards(click.target_pos, click.mob_pos)
        else {
            continue;
        };
        let landing = click.target_pos.step(dir);
        // Never into a wall (tg's `forceMove` would put the heretic inside one).
        let walled = crate::construction::turf_at(world, landing)
            .is_none_or(|t| world.get::<ss13_world::Density>(t).is_some());
        if walled {
            continue;
        }
        world.entity_mut(mob).insert(landing);
        world.write_message(crate::click::ClickOn {
            client: click.client,
            target,
            modifiers: ss13_shared::protocol::ClickModifiers::default(),
        });
    }
}

// ---------------------------------------------------------------------------------------------
// The void conduit

/// `void_conduit/is_valid_turf`: space, snow, or any floor in a vacuum.
fn conduit_turf(world: &World, turf: Entity, pos: TilePos) -> bool {
    let Some(path) = world
        .get::<ss13_mapload::DmTurfBuild>(turf)
        .map(|b| b.path.as_str())
    else {
        return false;
    };
    if !knowledge::is_type(path, "/turf/open") {
        return false;
    }
    if knowledge::is_type(path, "/turf/open/space")
        || knowledge::is_type(path, "/turf/open/misc/snow")
    {
        return true;
    }
    world
        .get_resource::<ss13_atmos::Atmos>()
        .and_then(|a| a.pressure(pos))
        .is_none_or(|p| p <= 0.0)
}

fn turf_temperature(world: &World, pos: TilePos) -> Option<f64> {
    world
        .get_resource::<ss13_atmos::Atmos>()
        .and_then(|a| a.temperature(pos))
}

/// `void_conduit/on_blade_preattack`.
fn blade_on_floor(
    world: &mut World,
    client: Entity,
    mob: Entity,
    held: Entity,
    target: Entity,
    pos: TilePos,
) -> bool {
    if !world
        .get::<Heretic>(mob)
        .is_some_and(|h| h.has(CONDUIT_KNOWLEDGE))
        || !is_blade(world, held)
        || crate::construction::turf_at(world, pos) != Some(target)
        || !conduit_turf(world, target, pos)
    {
        return false;
    }
    let blade = name_of(world, held);
    if turf_temperature(world, pos).is_none_or(|t| t > T0C) {
        let floor = name_of(world, target);
        tell(
            world,
            client,
            Span::Mansus,
            format!(
                "{} гудит от силы, но {floor} недостаточно холоден, чтобы создать поток!",
                capitalize(&blade)
            ),
        );
        return false;
    }
    if world.get::<DoAfter>(mob).is_some() {
        return true;
    }
    // `create_conduit`.
    if let Some(&at) = world.get::<TilePos>(mob) {
        crate::sound::playsound(
            world,
            PlaySound::new(at, "sound/effects/cloth_rip.ogg", 50.0, true),
        );
    }
    let floor = name_of(world, target);
    tell(
        world,
        client,
        Span::Mansus,
        format!("Вы вонзаете {blade} глубоко в {floor}, пытаясь прорвать поток в Пустоту!"),
    );
    let user = name_of(world, mob);
    let space = world
        .get::<ss13_mapload::DmTurfBuild>(target)
        .is_some_and(|b| knowledge::is_type(&b.path, "/turf/open/space"));
    let surface = if space {
        "внешнюю оболочку станции"
    } else {
        "напольное покрытие"
    };
    crate::medical::visible(
        world,
        mob,
        "",
        &format!(
            "{user} вонзает {blade} в {floor} - {surface}, и оттуда начинает раздаваться пустотный \
             гул!"
        ),
        Span::Hypnophrase,
    );
    let actor = Actor {
        client,
        mob,
        item: Some(held),
    };
    if !do_after(
        world,
        actor,
        target,
        CONDUIT_OPEN_DS,
        0,
        Job::Heretic(HereticJob::Conduit),
    ) {
        return true;
    }
    if let Some(opening) = spawn_opening(world, pos) {
        world.entity_mut(target).insert(OpeningOf(opening));
    }
    true
}

/// `/obj/effect/temp_visual/void_conduit_opening`: a tenth of the size and invisible, growing
/// in over its 5 s.
fn spawn_opening(world: &mut World, pos: TilePos) -> Option<Entity> {
    let mut visual = Visual::new(EFFECTS_DMI, "void_conduit", CONDUIT_OPEN_DS as f64 / 10.0);
    visual.dir = Some(ss13_shared::Dir::South);
    let e = temp_visual::spawn(world, pos, visual)?;
    if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(e) {
        look.scale = [0.1, 0.1];
    }
    let step = |scale: f32, alpha: u8, time_ds: f32| AnimationStep {
        offset: [0.0, 0.0],
        turn: 0.0,
        scale: [scale, scale],
        alpha: Some(alpha),
        time_ds,
        easing: Easing::LINEAR,
        skew: [0.0, 0.0],
    };
    play_animation(
        world,
        e,
        Animation::Transform(TransformAnimation {
            steps: vec![step(1.0, 0, 0.0), step(10.0, 255, CONDUIT_OPEN_DS)],
            loops: 1,
        }),
    );
    let t = now(world);
    world.entity_mut(e).insert(ConduitOpening { started: t });
    Some(e)
}

/// The opening visual of the floor `action` worked on, taken off it.
fn take_opening(world: &mut World, floor: Entity) -> Option<Entity> {
    let opening = world.entity_mut(floor).take::<OpeningOf>()?.0;
    world.get_entity(opening).is_ok().then_some(opening)
}

/// `is_valid_turf_callback`, the `do_after`'s `extra_checks`: the blade still in hand, the
/// floor still valid and cold.
pub fn conduit_valid(world: &World, mob: Entity, action: &DoAfter) -> bool {
    action
        .item
        .is_some_and(|b| hands(world, mob).contains(&b) && is_blade(world, b))
        && conduit_turf(world, action.target, action.target_pos)
        && turf_temperature(world, action.target_pos).is_some_and(|t| t <= T0C)
}

/// `create_conduit` after the `do_after`.
pub(super) fn finish_conduit(world: &mut World, mob: Entity, action: &DoAfter) {
    let opening = take_opening(world, action.target);
    let pos = action.target_pos;
    let valid = conduit_valid(world, mob, action);
    let Some(blade) = action.item.filter(|_| valid) else {
        if let Some(opening) = opening {
            fade_opening(world, opening);
        }
        return;
    };
    if let Some(opening) = opening {
        world.despawn(opening);
    }
    let name = name_of(world, blade);
    tell(
        world,
        action.client,
        Span::Mansus,
        format!(
            "Поток открывается, высвобождая бурю энергии Пустоты! {} разлетается на миллион \
             мелких осколков!",
            capitalize(&name)
        ),
    );
    crate::medical::visible(
        world,
        mob,
        "",
        "Поток в Пустоту открывается, высвобождая бурю пустотной энергии!",
        Span::Hypnophrase,
    );
    spawn_conduit(world, pos);
    despawn_held(world, mob, blade);
    if let Some(&at) = world.get::<TilePos>(mob) {
        crate::sound::playsound(world, PlaySound::new(at, "shatter", 50.0, false));
    }
}

/// The `do_after` broke: `animate(animation, alpha = 0, time = 1 SECONDS)`, gone a second later.
pub(super) fn conduit_interrupted(world: &mut World, action: &DoAfter) {
    if let Some(opening) = take_opening(world, action.target) {
        fade_opening(world, opening);
    }
}

fn fade_opening(world: &mut World, opening: Entity) {
    let t = now(world);
    let grown = world.get::<ConduitOpening>(opening).map_or(1.0, |o| {
        ((t - o.started) / (CONDUIT_OPEN_DS as f64 / 10.0)).clamp(0.0, 1.0)
    });
    let scale = 1.0 + 9.0 * grown as f32;
    play_animation(
        world,
        opening,
        Animation::Transform(TransformAnimation {
            steps: vec![
                AnimationStep {
                    offset: [0.0, 0.0],
                    turn: 0.0,
                    scale: [scale, scale],
                    alpha: None,
                    time_ds: 0.0,
                    easing: Easing::LINEAR,
                    skew: [0.0, 0.0],
                },
                AnimationStep {
                    offset: [0.0, 0.0],
                    turn: 0.0,
                    scale: [scale, scale],
                    alpha: Some(0),
                    time_ds: 10.0,
                    easing: Easing::LINEAR,
                    skew: [0.0, 0.0],
                },
            ],
            loops: 1,
        }),
    );
    world
        .entity_mut(opening)
        .insert(TempVisual { until: t + 1.0 });
}

/// `new /obj/structure/void_conduit(turf)`: its sound, a minute of pulses.
pub fn spawn_conduit(world: &mut World, pos: TilePos) -> Option<Entity> {
    let conduit = crate::construction::spawn_obj(world, VOID_CONDUIT, pos)?;
    let t = now(world);
    world.entity_mut(conduit).insert(VoidConduit {
        until: t + CONDUIT_SECS,
        next_pulse: t,
        ..default()
    });
    crate::looping_sound::start(world, conduit, &CONDUIT_LOOP);
    Some(conduit)
}

/// The tiles BYOND `view(range, center)` sees.
fn view_tiles(world: &World, center: TilePos, range: u32) -> Vec<TilePos> {
    let index = world.resource::<ss13_world::SpatialIndex>();
    let opaque = |p: TilePos| {
        index
            .on_tile(p)
            .iter()
            .any(|&e| world.get::<ss13_mapload::Opaque>(e).is_some())
    };
    let mut tiles: Vec<TilePos> =
        crate::sound::hearing_view(center, range as f32, opaque, |p| index.in_bounds(p))
            .into_iter()
            .collect();
    tiles.sort_by_key(|p| (p.y, p.x));
    tiles
}

/// `build_view_turfs`: the `voidtile` overlay (alpha 180) on the open tiles in view.
fn overlay_view(world: &mut World, conduit: Entity, center: TilePos, state: &mut VoidConduit) {
    let open: Vec<TilePos> = view_tiles(world, center, CONDUIT_RANGE)
        .into_iter()
        .filter(|&p| {
            crate::construction::turf_at(world, p)
                .and_then(|t| world.get::<ss13_mapload::DmTurfBuild>(t))
                .is_some_and(|b| knowledge::is_type(&b.path, "/turf/open"))
        })
        .collect();
    let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut state.overlays)
        .into_iter()
        .partition(|(p, _)| open.contains(p));
    for (_, e) in gone {
        if world.get_entity(e).is_ok() {
            world.despawn(e);
        }
    }
    state.overlays = kept;
    for p in open {
        if state.overlays.iter().any(|(q, _)| *q == p) {
            continue;
        }
        let mut visual = Visual::new("icons/turf/overlays.dmi", "voidtile", CONDUIT_SECS + 5.0);
        visual.layer = 2.1;
        visual.plane = FLOOR_PLANE;
        visual.color = Some([255, 255, 255, 180]);
        visual.dir = Some(ss13_shared::Dir::South);
        if let Some(e) = temp_visual::spawn(world, p, visual) {
            world.entity_mut(e).insert(ConduitOverlay(conduit));
            state.overlays.push((p, e));
        }
    }
}

/// A `voidtile` overlay of a conduit.
#[derive(Component, Clone, Copy, Debug)]
pub struct ConduitOverlay(pub Entity);

/// `do_conduit_pulse`: the tiles in view by distance, each ring a second later; the black
/// circle wave.
fn conduit_pulse(world: &mut World, center: TilePos, state: &mut VoidConduit, t: f64) {
    let seen = view_tiles(world, center, CONDUIT_RANGE);
    for distance in 0..=CONDUIT_RANGE {
        let ring: Vec<TilePos> = seen
            .iter()
            .copied()
            .filter(|p| center.chebyshev(*p) == Some(distance))
            .collect();
        if !ring.is_empty() {
            state.waves.push((t + f64::from(distance), ring));
        }
    }
    let mut wave = Visual::new("icons/effects/64x64.dmi", "circle_wave", 12.0);
    wave.offset = [-16, -16];
    wave.color = Some([0x10, 0x10, 0x10, 255]);
    wave.dir = Some(ss13_shared::Dir::South);
    if let Some(e) = temp_visual::spawn(world, center, wave) {
        if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(e) {
            look.scale = [0.1, 0.1];
        }
        crate::filters::apply_wibbly_filters(world, e);
        // `transform` 0.1 -> 12 over the 12 s, the alpha up in 60% of it and down after.
        let step = |scale: f32, alpha: u8, time_ds: f32| AnimationStep {
            offset: [0.0, 0.0],
            turn: 0.0,
            scale: [scale, scale],
            alpha: Some(alpha),
            time_ds,
            easing: Easing::LINEAR,
            skew: [0.0, 0.0],
        };
        play_animation(
            world,
            e,
            Animation::Transform(TransformAnimation {
                steps: vec![step(1.0 + 119.0 * 0.6, 255, 72.0), step(120.0, 0, 48.0)],
                loops: 1,
            }),
        );
    }
}

/// `handle_effects` of a wave landing: chill or shield the living, wear down doors and glass.
fn conduit_wave(world: &mut World, tiles: &[TilePos]) {
    let index = world.resource::<ss13_world::SpatialIndex>();
    let things: Vec<Entity> = tiles
        .iter()
        .flat_map(|&p| index.on_tile(p).iter().copied())
        .collect();
    for e in things {
        if world.get_entity(e).is_err() {
            continue;
        }
        if is_living(world, e) {
            if crate::spells::can_block_magic(world, e, crate::spells::MAGIC_RESISTANCE) {
                continue;
            }
            let touched = is_heretic_or_monster(world, e)
                || living_path(world, e).is_some_and(|p| knowledge::is_type(&p, HARVESTER));
            if touched {
                buff(world, e);
            } else {
                crate::antag::heretic::paths::apply_chill(world, e, 1);
            }
            continue;
        }
        wear_down(world, e, (15, 30), (15, 30));
    }
}

/// `take_damage(rand(...))` of a door or door assembly, a window or a grille.
// shortcut: doors and door assemblies have no integrity yet (`crate::obj_damage`), so only the
// glass and grilles break.
fn wear_down(world: &mut World, e: Entity, doors: (u32, u32), glass: (u32, u32)) {
    let Some(path) = path_of(world, e) else {
        return;
    };
    let range = if knowledge::is_type(&path, DOOR) || knowledge::is_type(&path, DOOR_ASSEMBLY) {
        doors
    } else if knowledge::is_type(&path, WINDOW) || knowledge::is_type(&path, GRILLE) {
        glass
    } else {
        return;
    };
    let amount = world.resource_mut::<CombatRng>().range(range.0, range.1) as f32;
    crate::obj_damage::take_damage_flagless(world, e, amount);
}

/// `apply_status_effect(/datum/status_effect/void_conduit)`.
fn buff(world: &mut World, mob: Entity) {
    let t = now(world);
    world.entity_mut(mob).insert(VoidConduitBuff {
        until: t + CONDUIT_BUFF_SECS,
    });
}

fn tick_conduits(world: &mut World, t: f64) {
    let mut q = world.query::<(Entity, &VoidConduit)>();
    let all: Vec<(Entity, VoidConduit)> = q.iter(world).map(|(e, c)| (e, c.clone())).collect();
    for (conduit, mut state) in all {
        let Some(&center) = world.get::<TilePos>(conduit) else {
            continue;
        };
        if state.until <= t {
            crate::looping_sound::stop(world, conduit, CONDUIT_LOOP.path);
            for (_, e) in std::mem::take(&mut state.overlays) {
                if world.get_entity(e).is_ok() {
                    world.despawn(e);
                }
            }
            if world.get_entity(conduit).is_ok() {
                world.despawn(conduit);
                crate::construction::tile_changed(world, center);
            }
            continue;
        }
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut state.waves)
            .into_iter()
            .partition(|(at, _)| *at <= t);
        state.waves = later;
        for (_, tiles) in due {
            conduit_wave(world, &tiles);
        }
        if state.next_pulse <= t {
            state.next_pulse = t + CONDUIT_PULSE_SECS;
            overlay_view(world, conduit, center, &mut state);
            conduit_pulse(world, center, &mut state, t);
        }
        if world.get_entity(conduit).is_ok() {
            world.entity_mut(conduit).insert(state);
        }
    }
    // `Destroy`: a broken conduit's overlays go with it.
    let mut q = world.query::<(Entity, &ConduitOverlay)>();
    let orphans: Vec<Entity> = q
        .iter(world)
        .filter(|(_, o)| world.get::<VoidConduit>(o.0).is_none())
        .map(|(e, _)| e)
        .collect();
    for e in orphans {
        world.despawn(e);
    }
}

fn tick_buffs(world: &mut World, t: f64) {
    let mut q = world.query::<(Entity, &VoidConduitBuff)>();
    let expired: Vec<Entity> = q
        .iter(world)
        .filter(|(_, b)| b.until <= t)
        .map(|(e, _)| e)
        .collect();
    for e in expired {
        world.entity_mut(e).remove::<VoidConduitBuff>();
    }
}

/// The prisons, conduits and conduit buffs.
fn void_tick(world: &mut World) {
    let t = now(world);
    tick_prisons(world, t);
    tick_conduits(world, t);
    tick_buffs(world, t);
}

/// The conduit takes damage (`max_integrity = 150`), see [`crate::obj_damage`].
pub fn breakable(path: &str) -> bool {
    path == VOID_CONDUIT
}

// ---------------------------------------------------------------------------------------------
// The Waltz at the End of Time

/// `void_final/on_life`'s part outside the crew: heretics and their monsters are shielded,
/// doors and glass battered, the air cooled by a tenth; the storm telegraphed on the station
/// once.
pub fn storm_life(world: &mut World, center: TilePos) {
    let index = world.resource::<ss13_world::SpatialIndex>();
    let things: Vec<Entity> = index
        .in_rect(
            center.z,
            (center.x - 10, center.y - 10),
            (center.x + 10, center.y + 10),
        )
        .collect();
    for e in things {
        if world.get_entity(e).is_err() {
            continue;
        }
        if world.get::<HumanLook>(e).is_some() && is_living(world, e) {
            if is_heretic_or_monster(world, e)
                && !crate::spells::can_block_magic(world, e, crate::spells::MAGIC_RESISTANCE)
            {
                buff(world, e);
            }
            continue;
        }
        wear_down(world, e, (60, 80), (20, 40));
    }
    if let Some(mut atmos) = world.get_resource_mut::<ss13_atmos::Atmos>() {
        for y in center.y - 10..=center.y + 10 {
            for x in center.x - 10..=center.x + 10 {
                atmos.modify_air(TilePos::new(x, y, center.z), |air| {
                    air.temperature *= 0.9;
                });
            }
        }
    }
    if !world.resource::<VoidWeather>().running {
        world.resource_mut::<VoidWeather>().running = true;
        crate::weather::run_weather(world, crate::weather::WeatherKind::VoidStorm, None);
    }
}

/// `void_final/on_death`: the storm ends.
pub fn storm_end(world: &mut World) {
    if std::mem::take(&mut world.resource_mut::<VoidWeather>().running) {
        crate::weather::end_weather(world, crate::weather::WeatherKind::VoidStorm);
    }
}

/// `void_final/hit_by_projectile`: an ascended Void heretic that can use its hands sends the
/// projectile back, as its own, at the gun (75%) or anywhere.
pub fn deflect_projectile(
    world: &mut World,
    mob: Entity,
    projectile: Entity,
    p: &mut crate::projectile::Projectile,
) -> bool {
    if !world
        .get::<Heretic>(mob)
        .is_some_and(|h| h.ascended && h.has(VOID_FINAL))
        || world.get::<Stat>(mob) != Some(&Stat::Conscious)
        || world.get::<crate::closets::InCloset>(mob).is_some()
    {
        return false;
    }
    let inc = crate::status_effects::incapacitation(world, mob);
    if inc.incapacitated || inc.hands_blocked {
        return false;
    }
    let (user, bullet) = (name_of(world, mob), name_of(world, projectile));
    crate::medical::visible(
        world,
        mob,
        "",
        &format!("Буря Пустоты, окружающая {user} отклоняет {bullet}!"),
        Span::Danger,
    );
    crate::tools::tell_mob(
        world,
        mob,
        Span::UserDanger,
        format!("Буря Пустоты защитила вас от {bullet}!"),
    );
    if let Some(&pos) = world.get::<TilePos>(mob) {
        crate::sound::playsound(world, PlaySound::new(pos, "void_deflect", 75.0, true));
    }
    p.firer = mob;
    p.original = None;
    let gun_at = p.fired_from.and_then(|gun| {
        world.get::<TilePos>(gun).copied().or_else(|| {
            world
                .get::<CarriedBy>(gun)
                .and_then(|c| world.get::<TilePos>(c.0).copied())
        })
    });
    let from = world.get::<TilePos>(mob).copied();
    let aimed = world.resource_mut::<CombatRng>().chance(75.0);
    p.angle = match (aimed, gun_at, from) {
        (true, Some(to), Some(from)) if to != from => {
            let (dx, dy) = ((to.x - from.x) as f32, (to.y - from.y) as f32);
            dx.atan2(dy).to_degrees().rem_euclid(360.0)
        }
        _ => world.resource_mut::<CombatRng>().range(0, 359) as f32,
    };
    let (sin, cos) = p.angle.to_radians().sin_cos();
    p.dx = sin;
    p.dy = cos;
    true
}
