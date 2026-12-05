//! Supply pods (server), after tg `/obj/structure/closet/supplypod` and `/obj/effect/pod_landingzone`
//! (`code/modules/cargo/supplypod.dm`) as BandaStation delivers them: every delivery is the
//! teleporter pod (`supplypod/teleporter`, `modular_bandastation/aesthetics/supply_pods`), a
//! portal without explosion, smoke or damage.
//!
//! - [`launch`]: the pod lands on the tile after `POD_TRANSIT` + `POD_FALLING` (3.4 s), opens
//!   after `POD_OPENING` (3 s; the cargo appears on its tile: an order's crate via
//!   `supply::generate`, or loose items) and leaves after `POD_LEAVING` (3 s; `bluespace`: it is
//!   deleted).
//! - [`launch_stray`]: the Stray Cargo Pod event's plain pod (`/obj/structure/closet/supplypod`,
//!   not bluespace): it explodes on landing (BandaStation `explosionSize = list(1,2,3,3)`,
//!   before the cargo is out, as tg's `PREVENT_CONTENTS_EXPLOSION_1`) and stays on its tile.
//!
//! The landing zone (`/obj/effect/pod_landingzone`) shows from the launch: the "LZ" marker
//! (lit, turning 90 degrees) and the shrinking "LZ_Slider" (`pod_landingzone_effect`). After
//! `POD_TRANSIT` the pod appears at the edge of the smoke circle above (`begin_launch`, every
//! pod made indestructible); the teleporter does not fall and is put back on its tile when it
//! lands (BandaStation `end_launch`), the stray pod falls onto it in `POD_FALLING`.
//!
//! [`launch_syndicate`]: BandaStation's syndicate portal (`supplypod/teleporter/syndicate`,
//! `portal1`) that brings the uplink's surplus crates.
// shortcut: the stray pod has no smoke trail, engine glow or rubble; no reverse pods or mobs in
// pods (the admin pod launcher and its styles are their own entry).

use bevy::prelude::*;
use ss13_mapload::IconIndex;
use ss13_mapload::cargo::SUPPLY_POD;
use ss13_shared::TilePos;

use super::supply::SupplyOrder;

/// `delays`, seconds: `POD_TRANSIT` + `POD_FALLING`.
pub const TRANSIT_SECS: f64 = 3.0 + FALLING_SECS;
const FALLING_SECS: f64 = 0.4;
pub const OPENING_SECS: f64 = 3.0;
pub const LEAVING_SECS: f64 = 3.0;
/// The teleporter pod's look (`set_style`).
const PORTAL: (&str, &str) = ("icons/obj/anomaly.dmi", "portal");
/// `teleporter/syndicate/set_style`'s `icon_state` (same icon).
const SYNDICATE_PORTAL: &str = "portal1";
/// The teleporter pod's `landingSound`, `openingSound`, `leavingSound`.
const SFX_PORTAL_CREATED: &str = "portal_created";
const SFX_PORTAL_ENTER: &str = "portal_enter";
const SFX_PORTAL_CLOSE: &str = "portal_closed";
/// `soundVolume`.
const SOUND_VOLUME: f32 = 80.0;
/// The landing zone's marker and slider.
const LZ_DMI: &str = "icons/obj/supplypods_32x32.dmi";
/// `PROJECTILE_HIT_THRESHHOLD_LAYER`, `FLY_LAYER`; `ABOVE_GAME_PLANE`.
const LZ_LAYER: f32 = 2.75;
const FLY_LAYER: f32 = 5.0;
const ABOVE_GAME_PLANE: i16 = -3;
/// `length(smoke_effects) * 32`: how far out the pod starts its fall.
const FALL_RADIUS: f64 = 13.0 * 32.0;
/// `resistance_flags |= INDESTRUCTIBLE | LAVA_PROOF | FIRE_PROOF | UNACIDABLE | ACID_PROOF |
/// FREEZE_PROOF` of a launched pod.
const POD_RESISTANCE: u32 = crate::obj_damage::INDESTRUCTIBLE
    | crate::lava::LAVA_PROOF
    | crate::fire::FIRE_PROOF
    | (1 << 4)
    | (1 << 5)
    | crate::effects::frozen::FREEZE_PROOF;

/// What a pod brings.
#[derive(Clone, Debug, PartialEq)]
pub enum PodCargo {
    /// A supply order: its crate (`supply_order/generate`).
    Order(SupplyOrder),
    /// Items by type (the order consoles' express orders).
    Items(Vec<String>),
    /// A pack's crate without an order (no manifest), unlocked (`stray_cargo/get_contents`).
    Pack(usize),
    /// Things taken out of the world (`podspawn`'s `spawn` list of atoms): the supply shuttle's
    /// blacklisted passengers sent home.
    Things(Vec<Entity>),
}

#[derive(Clone, Debug)]
struct Pod {
    pos: TilePos,
    land_at: f64,
    pod: Option<Entity>,
    cargo: Option<PodCargo>,
    /// [`launch_stray`]'s pod.
    stray: bool,
    /// `end_launch` ran: the pod is down on its tile.
    landed: bool,
    /// The portal's `icon_state` in [`PORTAL`]'s icon.
    portal: &'static str,
}

/// BandaStation's stray pod `explosionSize` (devastation, heavy, light, flame).
pub const STRAY_EXPLOSION: [i32; 4] = [1, 2, 3, 3];

/// The pods on their way.
#[derive(Resource, Default)]
pub struct SupplyPods(Vec<Pod>);

impl SupplyPods {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub struct SupplyPodPlugin;

impl Plugin for SupplyPodPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SupplyPods>()
            .add_systems(Update, tick.run_if(|p: Res<SupplyPods>| !p.is_empty()));
    }
}

/// `new /obj/effect/pod_landingzone(turf, pod, order)`.
pub fn launch(world: &mut World, pos: TilePos, cargo: PodCargo) {
    start(world, pos, cargo, false, PORTAL.1);
}

/// `podspawn(list("target" = turf, "path" = /obj/structure/closet/supplypod/teleporter/syndicate,
/// "spawn" = ...))`: the syndicate portal.
pub fn launch_syndicate(world: &mut World, pos: TilePos, cargo: PodCargo) {
    start(world, pos, cargo, false, SYNDICATE_PORTAL);
}

fn start(world: &mut World, pos: TilePos, cargo: PodCargo, stray: bool, portal: &'static str) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    landing_zone(world, pos);
    world.resource_mut::<SupplyPods>().0.push(Pod {
        pos,
        land_at: now + TRANSIT_SECS,
        pod: None,
        cargo: Some(cargo),
        stray,
        landed: false,
        portal,
    });
}

/// `pod_landingzone/Initialize` (not `effectStealth`): the marker turning to 90 degrees and the
/// slider shrinking from 1.5x to nothing, both until the pod lands.
fn landing_zone(world: &mut World, pos: TilePos) {
    use crate::effects::temp_visual::{GAME_PLANE, Visual, spawn};
    use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
    let visual = |state| Visual {
        layer: LZ_LAYER,
        plane: GAME_PLANE,
        dir: Some(ss13_shared::Dir::South),
        ..Visual::new(LZ_DMI, state, TRANSIT_SECS)
    };
    let time_ds = (TRANSIT_SECS * 10.0) as f32;
    if let Some(marker) = spawn(world, pos, visual("LZ")) {
        world.entity_mut(marker).insert((
            Name::new("Landing Zone Indicator"),
            ss13_shared::Optics {
                light: Some(ss13_shared::LightSource {
                    range: 2.0,
                    power: 1.0,
                    color: [255, 255, 255],
                    height: 1.0,
                    angle: 360,
                    dir: ss13_shared::Dir::South,
                    offset: [0, 0],
                }),
                ..default()
            },
        ));
        let turn = AnimationStep {
            turn: 90.0,
            ..AnimationStep::rest(time_ds)
        };
        crate::animation::play(
            world,
            marker,
            Animation::Transform(TransformAnimation {
                steps: vec![turn],
                loops: 1,
            }),
        );
    }
    if let Some(slider) = spawn(world, pos, visual("LZ_Slider")) {
        if let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(slider) {
            look.scale = [1.5, 1.5];
        }
        let shrink = AnimationStep {
            scale: [0.01 / 1.5, 0.01 / 1.5],
            ..AnimationStep::rest(time_ds)
        };
        crate::animation::play(
            world,
            slider,
            Animation::Transform(TransformAnimation {
                steps: vec![shrink],
                loops: 1,
            }),
        );
    }
}

/// The Stray Cargo Pod's `new /obj/effect/pod_landingzone(turf, pod, container)`.
pub fn launch_stray(world: &mut World, pos: TilePos, cargo: PodCargo) {
    start(world, pos, cargo, true, PORTAL.1);
}

fn tick(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let pods = std::mem::take(&mut world.resource_mut::<SupplyPods>().0);
    let mut kept = Vec::new();
    for mut pod in pods {
        let since = now - pod.land_at;
        if pod.pod.is_none() && pod.cargo.is_some() && since >= -FALLING_SECS {
            let angle = world
                .resource_mut::<crate::combat::CombatRng>()
                .range(70, 110);
            let portal = (!pod.stray).then_some(pod.portal);
            pod.pod = begin_launch(world, pod.pos, portal, angle as f64);
        }
        if since < 0.0 {
            kept.push(pod);
            continue;
        }
        if !pod.landed {
            pod.landed = true;
            if let Some(e) = pod.pod {
                end_launch(world, e, !pod.stray);
            }
            if pod.stray {
                let [dev, heavy, light, flame] = STRAY_EXPLOSION;
                crate::explosions::explosion(
                    world,
                    pod.pos,
                    crate::explosions::Explosion::new(dev, heavy, light)
                        .flame(flame)
                        .cause("stray cargo pod"),
                );
            }
            portal_sound(world, &pod, SFX_PORTAL_CREATED);
        }
        if since >= OPENING_SECS
            && let Some(cargo) = pod.cargo.take()
        {
            portal_sound(world, &pod, SFX_PORTAL_ENTER);
            open(world, pod.pos, pod.pod, cargo);
        }
        if since >= OPENING_SECS + LEAVING_SECS {
            portal_sound(world, &pod, SFX_PORTAL_CLOSE);
            // Not bluespace: the stray pod stays.
            if let Some(e) = pod.pod.take().filter(|_| !pod.stray)
                && world.get_entity(e).is_ok()
            {
                world.despawn(e);
                crate::construction::tile_changed(world, pod.pos);
            }
            continue;
        }
        kept.push(pod);
    }
    // Pods launched while these were handled are already in the resource.
    world.resource_mut::<SupplyPods>().0.extend(kept);
}

/// The teleporter pod's sound on its tile (`playsound(turf, sound, soundVolume, FALSE, FALSE)`);
/// the stray pod has none.
fn portal_sound(world: &mut World, pod: &Pod, sound: &str) {
    if !pod.stray {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pod.pos, sound, SOUND_VOLUME, false),
        );
    }
}

/// `begin_launch`: the pod on its tile, drawn at the edge of the smoke circle at `angle`
/// degrees, turned along its path (`get_pixel_angle`) above the game; the stray pod falls in
/// `POD_FALLING` (the teleporter waits there, BandaStation).
fn begin_launch(
    world: &mut World,
    pos: TilePos,
    portal: Option<&str>,
    angle: f64,
) -> Option<Entity> {
    use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
    let pod = crate::construction::spawn_obj(world, SUPPLY_POD, pos)?;
    if let Some(mut dm) = world.get_mut::<ss13_mapload::DmObj>(pod) {
        dm.resistance_flags |= POD_RESISTANCE;
    }
    if let Some(portal) = portal {
        let state = world
            .get_resource::<IconIndex>()
            .and_then(|i| i.0.get(&(PORTAL.0.to_owned(), portal.to_owned())).copied());
        if let Some(state) = state
            && let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(pod)
        {
            look.icon_state = state;
        }
    }
    let (x, z) = (
        angle.to_radians().cos() * FALL_RADIUS,
        angle.to_radians().sin() * FALL_RADIUS,
    );
    let rotation = pixel_angle(z, x);
    let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(pod) else {
        return Some(pod);
    };
    let rest = look.pixel_offset;
    look.layer = ss13_shared::Layer(FLY_LAYER);
    look.plane = ABOVE_GAME_PLANE;
    look.rotation = (rotation.rem_euclid(360.0).round() as u16) % 360;
    if portal.is_some() {
        look.pixel_offset = [x.round() as i16, z.round() as i16];
        return Some(pod);
    }
    // `animate(pod, pixel_z = -abs(sin(rotation)) * 4, pixel_x = SUPPLYPOD_X_OFFSET +
    // sin(rotation) * 20)` from the circle's edge.
    let r = rotation.to_radians();
    let end = [rest[0] as f64 + r.sin() * 20.0, -(r.sin().abs()) * 4.0];
    look.pixel_offset = [end[0].round() as i16, end[1].round() as i16];
    let from = AnimationStep {
        offset: [(rest[0] as f64 + x - end[0]) as f32, (z - end[1]) as f32],
        ..AnimationStep::rest(0.0)
    };
    crate::animation::play(
        world,
        pod,
        Animation::Transform(TransformAnimation {
            steps: vec![from, AnimationStep::rest((FALLING_SECS * 10.0) as f32)],
            loops: 1,
        }),
    );
    Some(pod)
}

/// tg `get_pixel_angle(y, x)`: degrees clockwise from north.
fn pixel_angle(y: f64, x: f64) -> f64 {
    if y == 0.0 {
        return if x >= 0.0 { 90.0 } else { 270.0 };
    }
    let mut angle = (x / y).atan().to_degrees();
    if y < 0.0 {
        angle += 180.0;
    } else if x < 0.0 {
        angle += 360.0;
    }
    angle
}

/// `end_launch`: back on the game layer; BandaStation puts the teleporter back on its tile.
fn end_launch(world: &mut World, pod: Entity, portal: bool) {
    let initial = world
        .get::<ss13_mapload::DmAtom>(pod)
        .map(|a| (a.layer, a.plane));
    let Some(mut look) = world.get_mut::<ss13_shared::Appearance>(pod) else {
        return;
    };
    if let Some((layer, plane)) = initial {
        look.layer = ss13_shared::Layer(layer);
        look.plane = plane;
    }
    if portal {
        look.pixel_offset = [0, 0];
        look.rotation = 0;
    }
}

/// `open_pod`: the cargo out onto the tile.
fn open(world: &mut World, pos: TilePos, pod: Option<Entity>, cargo: PodCargo) {
    match cargo {
        // `generateCombo(pod, ...)`: a goody order (an emagged express console's) comes loose in
        // the pod with its manifest.
        PodCargo::Order(order)
            if world.resource::<super::supply::SupplyPacks>().packs[order.pack]
                .crate_type
                .is_none() =>
        {
            let Some(pod) = pod else {
                return;
            };
            super::supply::generate_combo(world, &order, pod);
            let inside: Vec<Entity> = world
                .get::<crate::storage::Stored>(pod)
                .map(|s| s.items().to_vec())
                .unwrap_or_default();
            for item in inside {
                crate::storage::take_out(world, item, pos);
            }
        }
        PodCargo::Order(order) => {
            if super::supply::generate(world, &order, pos).is_none() {
                warn!("cargo: express order #{} had no crate to deliver", order.id);
            }
        }
        PodCargo::Items(paths) => {
            for path in paths {
                crate::construction::spawn_obj(world, &path, pos);
            }
        }
        PodCargo::Things(things) => {
            for thing in things {
                if world.get_entity(thing).is_ok() {
                    crate::storage::take_out(world, thing, pos);
                }
            }
        }
        PodCargo::Pack(pack) => {
            // `crate.locked = FALSE`: secure crates come unlocked.
            let Some((crate_entity, _)) = super::supply::generate_pack(world, pack, pos) else {
                warn!("cargo: stray pod pack {pack} had no crate to deliver");
                return;
            };
            if let Some(mut closet) = world.get_mut::<crate::closets::Closet>(crate_entity) {
                closet.locked = false;
            }
            crate::closets::refresh_look(world, crate_entity);
        }
    }
    crate::construction::tile_changed(world, pos);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pod_delays_are_tgs() {
        assert!((TRANSIT_SECS - 3.4).abs() < 1e-9);
        assert_eq!(OPENING_SECS + LEAVING_SECS, 6.0);
    }

    #[test]
    fn pixel_angle_is_tgs() {
        assert_eq!(pixel_angle(0.0, 5.0), 90.0);
        assert_eq!(pixel_angle(0.0, -5.0), 270.0);
        assert!((pixel_angle(10.0, 10.0) - 45.0).abs() < 1e-9);
        assert!((pixel_angle(-10.0, 0.0) - 180.0).abs() < 1e-9);
        assert!((pixel_angle(10.0, -10.0) - 315.0).abs() < 1e-9);
    }
}
