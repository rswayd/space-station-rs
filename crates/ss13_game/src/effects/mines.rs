//! Landmines, after tg `/obj/effect/mine` (`code/game/objects/effects/mines.dm`): whatever
//! steps on an armed mine presses its plate (`*click*`); the mine goes off when that one steps
//! off it (`on_entered` / `on_exited` -> `triggermine`), with sparks, then is gone. A border
//! object (a pushed window pane) sets it off by passing over it facing the way it moves. A
//! projectile fired at the mine sets it off too (`bullet_act` -> `take_damage` ->
//! `triggermine`; effects use no integrity, so neither melee nor blasts do).
//!
//! - explosive (and its light, incendiary and blinding kinds): `explosion()` with the subtype's
//!   ranges;
//! - stun: `Paralyze(8 s)` on the one who set it off, if still next to it;
//! - kick: the one who set it off, next to it, loses their connection;
//! - gas (oxygen, plasma, N2O, chilled vapor): `atmos_spawn_air` of the subtype's gas;
//! - sound (honkblaster, bwoink): a loud sound;
//! - shrapnel (shrapnel, stinger, AP): `pellet_cloud` blast pellets at every tile of the ring
//!   `shrapnel_magnitude` out; the AP mine also fires that many at whoever set it off. The AP
//!   mine comes online `arm_delay` (3 s) after it appears (`-inactive` sprite until then); the
//!   landmine deployment device (`/obj/item/minespawner`) drops one 3 s after it is used.
//!
//! Flying and phasing things do not press the plate (only the one already on it, who took off,
//! still sets it off); effects, anchored things and ghosts never do.
//! Whatever leaves a pressed plate without a step (a teleport, a throw; tg `on_exited` fires on
//! `forceMove` too) sets it off as well (`forced_off_plates`).
// shortcut: arriving on a mine without a step (a teleport) does not press it (tg `on_entered`
// fires on `forceMove`): `ss13_world` reports only steps; upgrade when it reports `forceMove`.
//
// Cost: per step, one look at the two tiles' contents; per tick, one look at each pressed mine.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::{DmItem, DmObj, DmTrigger, EmbedData, ProjectileData};
use ss13_shared::chat::Span;
use ss13_shared::{Dir, TilePos};
use ss13_world::{Border, Moved, Relocated};

use crate::health::Health;
use crate::obj_damage::is_under;

pub const MINE: &str = "/obj/effect/mine";
const EFFECT: &str = "/obj/effect";
/// `COMBAT_MESSAGE_RANGE`-free `visible_message`: `DEFAULT_MESSAGE_RANGE`.
const MESSAGE_RANGE: u32 = 7;
/// `COMBAT_MESSAGE_RANGE`.
const COMBAT_MESSAGE_RANGE: u32 = 3;
const CLICK_SOUND: &str = "sound/machines/click.ogg";
/// `stun_time = 80` (deciseconds).
const STUN_SECS: f32 = 8.0;
/// `/obj/effect/mine/shrapnel/capspawn`: the AP mine, the only one with an `arm_delay`.
pub const AP_MINE: &str = ss13_mapload::runtime::AP_MINE;
/// `arm_delay = 3 SECONDS`.
const AP_ARM_DELAY: f64 = 3.0;
/// `/obj/projectile/bullet/pellet/capmine`.
const CAPMINE_PELLET: &str = ss13_mapload::runtime::CAPMINE_PELLET;
pub const MINESPAWNER: &str = "/obj/item/minespawner";
/// `addtimer(deploy_mine, 3 SECONDS)`.
const DEPLOY_DELAY: f64 = 3.0;

/// tg `foot_on_mine`: who is standing on the pressure plate.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MinePlate(pub Entity);

/// tg `armed = FALSE` until `now_armed` at this game time (`arm_delay`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MineArming(pub f64);

/// A used landmine deployment device (`active`): it drops its mine at this game time.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MineDeploying(pub f64);

/// The projectile of a shrapnel mine (`shrapnel_type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinePellet {
    Shrapnel,
    Stingball,
    /// `/obj/projectile/bullet/pellet/capmine`.
    ArmorPiercing,
}

/// What a mine does when it goes off (`mineEffect`).
#[derive(Clone, Debug, PartialEq)]
pub enum MineEffect {
    /// `explosive`: `(devastation, heavy, light, flame, flash)`.
    Explosive([i32; 5]),
    Stun,
    Kick,
    /// `gas`: the `atmos_spawn_air` text.
    Gas(&'static str),
    Sound(&'static str),
    /// `shrapnel`: the pellet, `shrapnel_magnitude` and `shred_triggerer`.
    Shrapnel(MinePellet, u32, bool),
    /// `dummy mine`: nothing.
    None,
}

/// The effect of the mine type `path` (most specific subtype first).
pub fn mine_effect(path: &str) -> MineEffect {
    const EXPLOSIVE: [(&str, [i32; 5]); 4] = [
        ("/obj/effect/mine/explosive/light", [0, 0, 3, 0, 2]),
        ("/obj/effect/mine/explosive/flame", [0, 0, 1, 3, 3]),
        ("/obj/effect/mine/explosive/flash", [0, 0, 1, 0, 6]),
        ("/obj/effect/mine/explosive", [0, 1, 2, 0, 3]),
    ];
    const GAS: [(&str, &str); 4] = [
        ("/obj/effect/mine/gas/plasma", "plasma=360"),
        ("/obj/effect/mine/gas/n2o", "n2o=360"),
        ("/obj/effect/mine/gas/water_vapor", "water_vapor=500"),
        ("/obj/effect/mine/gas", "o2=360"),
    ];
    const SHRAPNEL: [(&str, MinePellet, u32, bool); 3] = [
        (AP_MINE, MinePellet::ArmorPiercing, 4, true),
        (
            "/obj/effect/mine/shrapnel/sting",
            MinePellet::Stingball,
            3,
            false,
        ),
        ("/obj/effect/mine/shrapnel", MinePellet::Shrapnel, 3, false),
    ];
    if let Some((_, r)) = EXPLOSIVE.iter().find(|(root, _)| is_under(path, root)) {
        return MineEffect::Explosive(*r);
    }
    if let Some((_, gas)) = GAS.iter().find(|(root, _)| is_under(path, root)) {
        return MineEffect::Gas(gas);
    }
    if let Some(&(_, pellet, magnitude, shred)) =
        SHRAPNEL.iter().find(|(root, ..)| is_under(path, root))
    {
        return MineEffect::Shrapnel(pellet, magnitude, shred);
    }
    if is_under(path, "/obj/effect/mine/stun") {
        return MineEffect::Stun;
    }
    if is_under(path, "/obj/effect/mine/kickmine") {
        return MineEffect::Kick;
    }
    if is_under(path, "/obj/effect/mine/sound/bwoink") {
        return MineEffect::Sound("sound/effects/adminhelp.ogg");
    }
    if is_under(path, "/obj/effect/mine/sound") {
        return MineEffect::Sound("sound/items/bikehorn.ogg");
    }
    MineEffect::None
}

/// `/obj/projectile/bullet/pellet/capmine` with what it inherits from
/// `/obj/projectile/bullet/pellet`, `/obj/projectile/bullet` and `/obj/projectile`, and its
/// `/datum/embedding/capmine`.
pub fn capmine_data() -> ProjectileData {
    ProjectileData {
        path: CAPMINE_PELLET.to_owned(),
        damage: 8.0,
        stamina: 8.0,
        damage_type: "brute".into(),
        armor_flag: "bullet".into(),
        speed: 1.25,
        range: 7.0,
        pass_flags: crate::projectile::PASSTABLE,
        accurate_range: 100.0,
        accuracy_falloff: 7.0,
        ricochets_max: 2,
        ricochet_chance: 140.0,
        ricochet_decay_chance: 0.7,
        ricochet_decay_damage: 0.7,
        ricochet_incidence_leeway: 40.0,
        wound_bonus: 5.0,
        exposed_wound_bonus: 5.0,
        wound_falloff_tile: 0.0,
        embed_falloff_tile: 0.0,
        damage_falloff_tile: -0.25,
        // `SHARP_EDGED`.
        sharpness: 1,
        shrapnel_type: "/obj/item/shrapnel/capmine".into(),
        embed: EmbedData {
            path: "/datum/embedding/capmine".into(),
            embed_chance: 90.0,
            fall_chance: 3.0,
            pain_chance: 15.0,
            pain_mult: 5.0,
            impact_pain_mult: 4.0,
            remove_pain_mult: 6.0,
            rip_time: 15.0,
            ignore_throwspeed_threshold: true,
            jostle_chance: 7.0,
            jostle_pain_mult: 6.0,
            pain_stam_pct: 0.7,
            ..default()
        },
        ..default()
    }
}

/// Mapped mines are `/obj/effect`s: their path comes in [`ss13_mapload::DmTrigger`] (no `DmObj`).
fn mine_path(world: &World, e: Entity) -> Option<&str> {
    world
        .get::<DmTrigger>(e)
        .map(|t| t.path.as_str())
        .or_else(|| world.get::<DmObj>(e).map(|o| o.path.as_str()))
        .filter(|p| is_under(p, MINE))
}

pub fn is_mine(world: &World, e: Entity) -> bool {
    mine_path(world, e).is_some()
}

fn mines_on(world: &World, pos: TilePos) -> Vec<Entity> {
    super::on_tile(world, pos)
        .into_iter()
        .filter(|&e| is_mine(world, e))
        .collect()
}

/// Whoever is on the plate, if still there (a deleted or moved-away presser frees it).
fn plate(world: &World, mine: Entity) -> Option<Entity> {
    let presser = world.get::<MinePlate>(mine)?.0;
    let here = world.get::<TilePos>(mine)?;
    (world.get::<TilePos>(presser) == Some(here)).then_some(presser)
}

/// tg `can_trigger(on_who)`.
fn can_trigger(world: &World, mine: Entity, who: Entity, presser: Option<Entity>) -> bool {
    if world.get::<MineArming>(mine).is_some() {
        return false;
    }
    let Ok(entity) = world.get_entity(who) else {
        return false;
    };
    let path = entity
        .get::<DmObj>()
        .map(|o| (o.path.as_str(), o.anchored))
        .or_else(|| entity.get::<DmItem>().map(|i| (i.path.as_str(), false)));
    if let Some((path, anchored)) = path {
        let anchored = entity
            .get::<crate::obj_damage::Anchored>()
            .map_or(anchored, |a| a.0);
        if is_under(path, EFFECT) || anchored {
            return false;
        }
    } else if !entity.contains::<Health>() || entity.contains::<crate::ghost::Ghost>() {
        // Not living: ghosts, eyes.
        return false;
    }
    if crate::multiz::flies(world, who) {
        return presser == Some(who);
    }
    true
}

/// `arrived.flags_1 & ON_BORDER_1`: the cardinal it faces.
fn border_dir(world: &World, who: Entity) -> Option<u8> {
    world.get::<Border>(who).map(|b| b.edges)
}

/// `on_entered` and `on_exited` of the mines for every step.
pub(super) fn step_on_mines(
    world: &mut World,
    mut cursor: Local<MessageCursor<Moved>>,
    mut relocated: Local<MessageCursor<Relocated>>,
) {
    let moved: Vec<Moved> = cursor
        .read(world.resource::<Messages<Moved>>())
        .copied()
        .collect();
    for m in moved {
        for mine in mines_on(world, m.from) {
            exited(world, mine, m.entity, Some(m.dir));
        }
        for mine in mines_on(world, m.to) {
            entered(world, mine, m.entity, Some(m.dir));
        }
    }
    // `forceMove`: `Exited` without a direction, `Entered` from `old_loc`.
    let relocated: Vec<Relocated> = relocated
        .read(world.resource::<Messages<Relocated>>())
        .copied()
        .collect();
    for r in relocated {
        if let Some(from) = r.from {
            for mine in mines_on(world, from) {
                exited(world, mine, r.entity, None);
            }
        }
        let dir = r.from.and_then(|from| get_dir(from, r.to));
        for mine in mines_on(world, r.to) {
            entered(world, mine, r.entity, dir);
        }
    }
}

/// BYOND `get_dir` between two tiles of one z-level; `None` for the same tile or another level.
fn get_dir(from: TilePos, to: TilePos) -> Option<Dir> {
    if from.z != to.z {
        return None;
    }
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let bits = match dy.signum() {
        1 => Dir::North as u8,
        -1 => Dir::South as u8,
        _ => 0,
    } | match dx.signum() {
        1 => Dir::East as u8,
        -1 => Dir::West as u8,
        _ => 0,
    };
    Dir::from_bits(bits)
}

fn click(world: &mut World, pos: TilePos) {
    super::tell_near(world, pos, MESSAGE_RANGE, Span::Danger, "*щёлк*");
    crate::sound::playsound(
        world,
        crate::sound::PlaySound::new(pos, CLICK_SOUND, 60.0, true),
    );
}

/// `on_entered`: the first one on the plate presses it; a border object facing the way it
/// came passes over it and sets it off once its move is done.
fn entered(world: &mut World, mine: Entity, who: Entity, dir: Option<Dir>) {
    if world.get_entity(mine).is_err() || plate(world, mine).is_some() {
        return;
    }
    if !can_trigger(world, mine, who, None) {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(mine) else {
        return;
    };
    let border = border_dir(world, who);
    if border.is_some_and(|d| Some(d) != dir.map(|d| d as u8)) {
        // It did not actually touch the mine.
        return;
    }
    click(world, pos);
    if border.is_some() {
        trigger(world, mine, Some(who));
        return;
    }
    world.entity_mut(mine).insert(MinePlate(who));
}

/// `on_exited`: the one on the plate (or anyone, if nobody pressed it) stepping off sets it off;
/// a border object leaving with its back to the move passed over it.
fn exited(world: &mut World, mine: Entity, who: Entity, dir: Option<Dir>) {
    if world.get_entity(mine).is_err() {
        return;
    }
    // The presser has already left the tile when this runs: read the plate unvalidated.
    let presser = world.get::<MinePlate>(mine).map(|p| p.0);
    if !can_trigger(world, mine, who, presser) {
        return;
    }
    if presser.is_none()
        && let Some(facing) = border_dir(world, who)
    {
        // `gone.dir == REVERSE_DIR(direction)`.
        if dir.is_some_and(|d| facing == d.reverse() as u8)
            && let Some(&pos) = world.get::<TilePos>(mine)
        {
            click(world, pos);
            trigger(world, mine, None);
        }
        return;
    }
    // `foot_on_mine && !IS_WEAKREF_OF(gone, foot_on_mine)`: someone else still stands on it.
    if plate(world, mine).is_some() {
        return;
    }
    trigger(world, mine, Some(who));
}

/// `on_exited` of a presser that left the pressed plate without a step (`forceMove`: teleports,
/// throws, being deleted): `ss13_world` reports only steps ([`step_on_mines`] handles those).
pub(super) fn forced_off_plates(world: &mut World) {
    let pressed: Vec<(Entity, Entity, TilePos)> = world
        .query::<(Entity, &MinePlate, &TilePos)>()
        .iter(world)
        .map(|(e, p, &pos)| (e, p.0, pos))
        .collect();
    for (mine, presser, here) in pressed {
        if world.get::<TilePos>(presser) == Some(&here) {
            continue;
        }
        if world.get_entity(presser).is_err() {
            trigger(world, mine, None);
        } else if can_trigger(world, mine, presser, Some(presser)) {
            trigger(world, mine, Some(presser));
        } else {
            world.entity_mut(mine).remove::<MinePlate>();
        }
    }
}

/// `/obj/effect/mine/Initialize`: a mine with an `arm_delay` starts inactive.
pub(super) fn arm_delay(
    add: On<Add<DmTrigger>>,
    triggers: Query<&DmTrigger>,
    mut commands: Commands,
) {
    let mine = add.entity;
    if !triggers.get(mine).is_ok_and(|t| is_under(&t.path, AP_MINE)) {
        return;
    }
    commands.queue(move |world: &mut World| {
        if world.get_entity(mine).is_err() {
            return;
        }
        let at = crate::tools::now(world) + AP_ARM_DELAY;
        world.entity_mut(mine).insert(MineArming(at));
        crate::obj_damage::set_icon_state(world, mine, "landmine-inactive");
    });
}

/// `now_armed` of the mines whose `arm_delay` ran out.
pub(super) fn arm_mines(world: &mut World) {
    let now = crate::tools::now(world);
    let due: Vec<Entity> = world
        .query::<(Entity, &MineArming)>()
        .iter(world)
        .filter(|(_, a)| a.0 <= now)
        .map(|(e, _)| e)
        .collect();
    for mine in due {
        world.entity_mut(mine).remove::<MineArming>();
        crate::obj_damage::set_icon_state(world, mine, "landmine");
        let Some(&pos) = world.get::<TilePos>(mine) else {
            continue;
        };
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/machines/nuke/angry_beep.ogg", 40.0, false)
                .extrarange(-2.0),
        );
        let text = format!(
            "{} тихо пищит, сообщая, что теперь активна.",
            ss13_shared::capitalize(&crate::examine::name_of(world, mine))
        );
        super::tell_near(world, pos, COMBAT_MESSAGE_RANGE, Span::Danger, &text);
    }
}

/// `/obj/projectile/bullet_act` -> `take_damage` of a mine: it goes off. True for a mine.
pub fn bullet_act(world: &mut World, target: Entity) -> bool {
    if !is_mine(world, target) {
        return false;
    }
    trigger(world, target, None);
    true
}

/// `/obj/effect/mine/examine`.
pub fn examine_lines(
    world: &World,
    examiner: Entity,
    target: Entity,
    lines: &mut Vec<crate::examine::Line>,
) {
    if !is_mine(world, target) {
        return;
    }
    if world.get::<MineArming>(target).is_some() {
        lines.push((Span::Info, "Похоже, она неактивна...".to_owned()));
    }
    match plate(world, target) {
        Some(who) if who == examiner => lines.push((
            Span::Danger,
            "Нажимная пластина вдавлена. Любое ваше движение теперь приведёт её в действие."
                .to_owned(),
        )),
        Some(who) => lines.push((
            Span::Danger,
            format!(
                "Нажимная пластина вдавлена: на ней стоит {}. Любое движение — и она сработает.",
                crate::examine::name_of(world, who)
            ),
        )),
        None => {}
    }
}

/// tg `triggermine(triggerer)`.
pub fn trigger(world: &mut World, mine: Entity, triggerer: Option<Entity>) {
    let Some(path) = mine_path(world, mine).map(str::to_owned) else {
        return;
    };
    let Some(&pos) = world.get::<TilePos>(mine) else {
        return;
    };
    let name = crate::examine::name_of(world, mine);
    let text = match triggerer {
        Some(t) => format!("{} задевает {name}!", crate::examine::name_of(world, t)),
        None => format!("{} срабатывает!", ss13_shared::capitalize(&name)),
    };
    super::tell_near(world, pos, MESSAGE_RANGE, Span::Danger, &text);
    super::particles::do_sparks(world, 3, true, pos);
    let effect = mine_effect(&path);
    // The pellet cloud keeps the mine (`nullspace_parent`) as the pellets' firer.
    if let MineEffect::Shrapnel(pellet, magnitude, shred) = &effect {
        let victim = triggerer.filter(|_| *shred);
        fire_shrapnel(world, mine, pos, *pellet, *magnitude, victim);
    }
    // `qdel(src)` before the effect here, so the blast cannot set the same mine off again.
    world.despawn(mine);
    // `isliving(victim) && Adjacent(victim)`.
    let adjacent = triggerer.filter(|&t| {
        world.get::<Health>(t).is_some()
            && world.get::<TilePos>(t).is_some_and(|p| {
                p.z == pos.z && (p.x - pos.x).abs() <= 1 && (p.y - pos.y).abs() <= 1
            })
    });
    match effect {
        MineEffect::Explosive([dev, heavy, light, flame, flash]) => {
            let ex = crate::explosions::Explosion {
                cause: path,
                ..crate::explosions::Explosion::new(dev, heavy, light)
                    .flame(flame)
                    .flash(flash)
            };
            crate::explosions::explosion(world, pos, ex);
        }
        MineEffect::Stun => {
            if let Some(t) = adjacent {
                crate::status_effects::apply(
                    world,
                    t,
                    crate::status_effects::Incap::Paralyze,
                    STUN_SECS,
                );
            }
        }
        MineEffect::Kick => {
            if let Some(client) = adjacent.and_then(|t| crate::tools::client_of(world, t)) {
                crate::tools::tell(world, client, Span::Danger, "Вас кикнули БЕЗ ПРИЧИНЫ!");
                world.write_message(ss13_net::server::KickClient {
                    client,
                    reason: "Вас кикнули БЕЗ ПРИЧИНЫ!".to_owned(),
                });
            }
        }
        MineEffect::Gas(gas) => {
            if let Some(mut atmos) = world.get_resource_mut::<ss13_atmos::Atmos>() {
                let _ = atmos.spawn_air(pos, gas);
            }
        }
        MineEffect::Sound(sound) => {
            crate::sound::playsound(world, crate::sound::PlaySound::new(pos, sound, 100.0, true));
        }
        MineEffect::Shrapnel(..) | MineEffect::None => {}
    }
}

/// `pellet_cloud/create_blast_pellets` of a landmine: `magnitude` pellets straight into the
/// living one who set it off (`shred_triggerer`, `pew(triggerer, TRUE)`), then one at every tile
/// of the ring `magnitude` out.
fn fire_shrapnel(
    world: &mut World,
    mine: Entity,
    pos: TilePos,
    pellet: MinePellet,
    magnitude: u32,
    shred: Option<Entity>,
) {
    let data = match pellet {
        MinePellet::Shrapnel => crate::grenades::shrapnel_data(false),
        MinePellet::Stingball => crate::grenades::stingball_data(false),
        MinePellet::ArmorPiercing => capmine_data(),
    };
    let shot = |target: Option<Entity>, target_pos: TilePos| crate::projectile::Shot {
        data: &data,
        firer: mine,
        from: pos,
        target,
        target_pos,
        zone: crate::zone::BodyZone::Chest,
        hit_prone: true,
        pixel: [0, 0],
        deviation: 0.0,
        fired_from: Some(mine),
    };
    let victim = shred
        .filter(|&t| world.get::<Health>(t).is_some())
        .and_then(|t| world.get::<TilePos>(t).map(|&p| (t, p)));
    if let Some((victim, at)) = victim {
        for _ in 0..magnitude {
            crate::projectile::fire(world, shot(Some(victim), at));
        }
    }
    for target in crate::grenades::ring(pos, magnitude) {
        crate::projectile::fire(world, shot(None, target));
    }
}

/// `/obj/item/minespawner/attack_self`: armed, it drops its mine in 3 seconds.
pub fn minespawner_attack_self(world: &mut World, user: Entity, item: Entity) -> bool {
    if !world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, MINESPAWNER))
    {
        return false;
    }
    if world.get::<MineDeploying>(item).is_some() {
        return true;
    }
    if let Some(pos) = crate::explosions::turf_of(world, item) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/items/weapons/armbomb.ogg", 70.0, true),
        );
    }
    let name = crate::examine::name_of(world, item);
    crate::tools::tell_mob(
        world,
        user,
        Span::Warning,
        format!("Вы взводите {name}, и оно начинает трястись! Мина развернётся через 3 секунды."),
    );
    let at = crate::tools::now(world) + DEPLOY_DELAY;
    world.entity_mut(item).insert(MineDeploying(at));
    true
}

/// `/obj/item/minespawner/deploy_mine` of the devices whose timer ran out.
// shortcut: no `do_alert_animation` flick: the device is deleted in the same tick, so it never
// shows in tg either.
pub(super) fn deploy_mines(world: &mut World) {
    let now = crate::tools::now(world);
    let due: Vec<Entity> = world
        .query::<(Entity, &MineDeploying)>()
        .iter(world)
        .filter(|(_, d)| d.0 <= now)
        .map(|(e, _)| e)
        .collect();
    for item in due {
        let Some(pos) = crate::explosions::turf_of(world, item) else {
            world.entity_mut(item).remove::<MineDeploying>();
            continue;
        };
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/machines/chime.ogg", 30.0, false)
                .extrarange(-3.0),
        );
        let device = ss13_shared::capitalize(&crate::examine::name_of(world, item));
        let mine = crate::construction::spawn_obj(world, AP_MINE, pos);
        if let Some(mine) = mine {
            let text = format!(
                "{device} выпускает облачко дыма, открывая {}!",
                crate::examine::name_of(world, mine)
            );
            super::tell_near(world, pos, MESSAGE_RANGE, Span::Danger, &text);
        }
        // `poof.lifetime = 3`: one smoke node gone in 0.3 s.
        if let Some(group) =
            super::smoke::do_smoke(world, 0, pos, Some(1), super::smoke::SmokeKind::Basic)
        {
            for e in super::on_tile(world, pos) {
                if let Some(mut smoke) = world.get_mut::<super::smoke::Smoke>(e)
                    && smoke.group == group
                {
                    smoke.lifetime = 0.3;
                }
            }
        }
        // `qdel(src)`: off the holder first, so their hands are redrawn.
        if let Some(mob) = world.get::<crate::inventory::CarriedBy>(item).map(|c| c.0)
            && let Some(&at) = world.get::<TilePos>(mob)
        {
            crate::inventory::put_down(world, item, at);
        }
        world.despawn(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mine_effects_follow_the_subtype() {
        assert_eq!(
            mine_effect("/obj/effect/mine/explosive"),
            MineEffect::Explosive([0, 1, 2, 0, 3])
        );
        assert_eq!(
            mine_effect("/obj/effect/mine/explosive/flame"),
            MineEffect::Explosive([0, 0, 1, 3, 3])
        );
        assert_eq!(
            mine_effect("/obj/effect/mine/gas/water_vapor"),
            MineEffect::Gas("water_vapor=500")
        );
        assert_eq!(
            mine_effect("/obj/effect/mine/gas"),
            MineEffect::Gas("o2=360")
        );
        assert_eq!(mine_effect("/obj/effect/mine/stun"), MineEffect::Stun);
        assert_eq!(mine_effect("/obj/effect/mine/kickmine"), MineEffect::Kick);
        assert_eq!(
            mine_effect("/obj/effect/mine/sound/bwoink"),
            MineEffect::Sound("sound/effects/adminhelp.ogg")
        );
        assert_eq!(
            mine_effect("/obj/effect/mine/shrapnel/sting"),
            MineEffect::Shrapnel(MinePellet::Stingball, 3, false)
        );
        assert_eq!(
            mine_effect("/obj/effect/mine/shrapnel"),
            MineEffect::Shrapnel(MinePellet::Shrapnel, 3, false)
        );
        assert_eq!(
            mine_effect(AP_MINE),
            MineEffect::Shrapnel(MinePellet::ArmorPiercing, 4, true)
        );
        assert_eq!(mine_effect(MINE), MineEffect::None);
        // The gas strings parse.
        for gas in ["plasma=360", "n2o=360", "water_vapor=500", "o2=360"] {
            assert!(ss13_atmos::GasMixture::parse(gas).is_ok(), "{gas}");
        }
    }

    #[test]
    fn the_ap_pellet_embeds() {
        let data = capmine_data();
        assert!(data.embed.embeds());
        assert_eq!(data.range, 7.0);
        assert_eq!(data.shrapnel_type, "/obj/item/shrapnel/capmine");
    }
}
