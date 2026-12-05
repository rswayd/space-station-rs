//! `/datum/component/seethrough` (`seethrough.dm`, `see_through_maps.dm`): a big object (trees,
//! billboards, shipping containers, giant bones, the necropolis gate and arch, the Ratvar wreck,
//! BandaStation's station map statues) fades to `target_alpha` 100 for a player standing in its
//! "behind" area, and only for that player: an alternate appearance seen by the mob (tg's
//! `override` image in `client.images`). With `clickthrough` (all but the necropolis gate) clicks
//! pass through the faded object. Leaving the area fades it back, then the image goes. A mob
//! without a client is tricked once it has one; losing the client drops its images. The object
//! moving drops every image and its area is set up again after 2 s still
//! (`perimeter_reset_timer`).
//!
//! The 0.5 s fades (`animate(alpha)`) are stepped by the server every 0.05 s: an alternate
//! appearance carries no animation.
//!
//! Cost: per player step, one map lookup of the new tile; per tick, one pass over the live
//! images (players behind big objects) and the objects waiting to set their area up again.

use std::collections::HashMap;

use bevy::prelude::*;
use ss13_mapload::DmObj;
use ss13_mapload::fidelity::is_under;
use ss13_net::server::{AltAppearance, AltAppearances, Seers};
use ss13_shared::{Appearance, MouseOpacity, TilePos};

use crate::server::PlayerMob;

/// `target_alpha`.
const TARGET_ALPHA: u8 = 100;
/// `animation_time`.
const FADE_SECS: f64 = 0.5;
/// How often the server steps a fade.
const FADE_STEP_SECS: f64 = 0.05;
/// `perimeter_reset_timer`.
const RESET_SECS: f64 = 2.0;

/// `GLOB.see_through_maps` entry: tiles relative to the object (`x`, `y`; +y north).
pub type Offsets = &'static [(i32, i32)];

/// `SEE_THROUGH_MAP_DEFAULT`.
const DEFAULT: Offsets = &[(0, 1), (0, 0)];
/// `SEE_THROUGH_MAP_THREE_X_THREE`.
const THREE_X_THREE: Offsets = &[
    (-1, 3),
    (0, 3),
    (1, 3),
    (-1, 2),
    (0, 2),
    (1, 2),
    (-1, 1),
    (0, 1),
    (1, 1),
];
/// `SEE_THROUGH_MAP_DEFAULT_TWO_TALL`.
const DEFAULT_TWO_TALL: Offsets = &[(0, 2), (0, 1), (0, 0)];
/// `SEE_THROUGH_MAP_THREE_X_TWO`.
const THREE_X_TWO: Offsets = &[(-1, 2), (0, 2), (1, 2), (-1, 1), (0, 1), (1, 1)];
/// `SEE_THROUGH_MAP_BILLBOARD`.
const BILLBOARD: Offsets = &[(0, 1), (1, 1), (2, 1)];
/// `SEE_THROUGH_MAP_SHIPPING_CONTAINER`.
const SHIPPING_CONTAINER: Offsets = &[(0, 1), (1, 1), (2, 1), (0, 0), (1, 0), (2, 0)];
/// BandaStation's `SEE_THROUGH_MAP_STATION_STATUE`.
const STATION_STATUE: Offsets = &[
    (-1, 1),
    (0, 1),
    (1, 1),
    (-1, 0),
    (0, 0),
    (1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
/// `SEE_THROUGH_MAP_RATVAR_WRECK`.
const RATVAR_WRECK: Offsets = &[
    (3, 5),
    (4, 5),
    (5, 5),
    (6, 5),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 4),
    (7, 4),
    (9, 4),
    (3, 3),
    (4, 3),
    (5, 3),
    (6, 3),
    (8, 3),
    (9, 3),
    (0, 2),
    (1, 2),
    (2, 2),
    (3, 2),
    (4, 2),
    (5, 2),
    (6, 2),
    (7, 2),
    (8, 2),
    (9, 2),
    (10, 2),
    (11, 2),
    (12, 2),
    (0, 1),
    (1, 1),
    (2, 1),
    (3, 1),
    (4, 1),
    (5, 1),
    (6, 1),
    (7, 1),
    (8, 1),
    (9, 1),
    (10, 1),
    (11, 1),
    (12, 1),
    (0, 0),
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 0),
    (12, 0),
    (13, 0),
];

/// Every `AddComponent(/datum/component/seethrough, ...)` of the reference, most specific type
/// first: the map (`None`: the subtype opts out) and `clickthrough`.
const RULES: &[(&str, Option<Offsets>, bool)] = &[
    // `tree/stump/get_seethrough_map()`: FALSE.
    ("/obj/structure/flora/tree/stump", None, true),
    (
        "/obj/structure/flora/tree/jungle/small",
        Some(THREE_X_TWO),
        true,
    ),
    (
        "/obj/structure/flora/tree/jungle",
        Some(THREE_X_THREE),
        true,
    ),
    (
        "/obj/structure/flora/tree/pine",
        Some(DEFAULT_TWO_TALL),
        true,
    ),
    ("/obj/structure/flora/tree", Some(DEFAULT), true),
    (
        "/obj/structure/flora/rock/siderite_growth",
        Some(DEFAULT),
        true,
    ),
    ("/obj/structure/statue/bone", Some(DEFAULT), true),
    ("/obj/structure/dead_ratvar", Some(RATVAR_WRECK), true),
    (
        "/obj/structure/necropolis_gate",
        Some(DEFAULT_TWO_TALL),
        false,
    ),
    (
        "/obj/structure/necropolis_arch",
        Some(DEFAULT_TWO_TALL),
        true,
    ),
    ("/obj/structure/billboard", Some(BILLBOARD), true),
    (
        "/obj/structure/shipping_container",
        Some(SHIPPING_CONTAINER),
        true,
    ),
    (
        "/obj/structure/statue/station_map/cyberiad/nw",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/cyberiad/north",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/cyberiad/ne",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/cyberiad/w",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/cyberiad/c",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/cyberiad/e",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/delta/nw",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/delta/north",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/delta/ne",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/delta/w",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/delta/c",
        Some(STATION_STATUE),
        true,
    ),
    (
        "/obj/structure/statue/station_map/delta/e",
        Some(STATION_STATUE),
        true,
    ),
];

/// The see-through map and `clickthrough` of the object type `path`, if it has the component.
pub fn see_through_map(path: &str) -> Option<(Offsets, bool)> {
    let &(_, offsets, clickthrough) = RULES.iter().find(|(root, ..)| is_under(path, root))?;
    offsets.map(|o| (o, clickthrough))
}

/// The component on its object.
#[derive(Component, Clone, Debug)]
pub struct SeeThrough {
    pub offsets: Offsets,
    pub clickthrough: bool,
    /// Where the watched tiles were set up from (`None`: waiting, [`Self::reset_at`]).
    pub origin: Option<TilePos>,
    /// When to set the watched tiles up again after the object moved.
    pub reset_at: Option<f64>,
}

/// One faded image: its alpha animation.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fade {
    from: u8,
    to: u8,
    start: f64,
    shown: u8,
}

impl Fade {
    /// The alpha at `now`, stepped every [`FADE_STEP_SECS`].
    fn alpha(&self, now: f64) -> u8 {
        let steps = ((now - self.start) / FADE_STEP_SECS).floor();
        let t = (steps * FADE_STEP_SECS / FADE_SECS).clamp(0.0, 1.0);
        (f64::from(self.from) + (f64::from(self.to) - f64::from(self.from)) * t).round() as u8
    }

    fn done(&self, now: f64) -> bool {
        now - self.start >= FADE_SECS
    }
}

#[derive(Resource, Default)]
pub struct SeeThroughState {
    /// Watched tile -> the objects watching it (`watched_turfs`).
    tiles: HashMap<TilePos, Vec<Entity>>,
    /// Mob -> the objects faded for it (`tricked_mobs`, by mob).
    viewers: HashMap<Entity, Vec<Entity>>,
    /// (object, mob) -> the image's fade.
    images: HashMap<(Entity, Entity), Fade>,
    /// Player mobs that stepped or got a client this tick.
    moved: Vec<(Entity, TilePos)>,
    /// Objects that moved this tick (`dismantle_perimeter`).
    dismantled: Vec<Entity>,
    /// Objects waiting for `perimeter_reset_timer`.
    resetting: Vec<Entity>,
}

pub(super) fn build(app: &mut App) {
    app.init_resource::<SeeThroughState>().add_systems(
        Update,
        (watch_objects, note_viewers, see_through)
            .chain()
            .after(ss13_world::WorldSystems::Movement),
    );
}

/// `AddComponent(/datum/component/seethrough)` of the objects' `Initialize`; `COMSIG_MOVABLE_MOVED`
/// -> `dismantle_perimeter`.
#[allow(clippy::type_complexity)]
fn watch_objects(
    new: Query<
        (Entity, &DmObj, &TilePos),
        (Without<SeeThrough>, Or<(Added<DmObj>, Added<TilePos>)>),
    >,
    mut moved: Query<(Entity, &TilePos, &mut SeeThrough), Changed<TilePos>>,
    mut state: ResMut<SeeThroughState>,
    mut commands: Commands,
) {
    for (obj, dm, &pos) in &new {
        let Some((offsets, clickthrough)) = see_through_map(&dm.path) else {
            continue;
        };
        let st = SeeThrough {
            offsets,
            clickthrough,
            origin: Some(pos),
            reset_at: None,
        };
        state.watch(obj, &st, pos);
        commands.entity(obj).insert(st);
    }
    for (obj, &pos, mut st) in &mut moved {
        if st.origin == Some(pos) {
            continue;
        }
        // Moving again while waiting restarts the timer (`TIMER_OVERRIDE`).
        if let Some(origin) = st.origin.take() {
            state.unwatch(obj, st.offsets, origin);
        }
        state.dismantled.push(obj);
        if !state.resetting.contains(&obj) {
            state.resetting.push(obj);
        }
    }
}

/// Player mobs entering a tile (`COMSIG_ATOM_ENTERED`/`EXITED` of the watched turfs) or getting a
/// client (`COMSIG_MOB_LOGIN`).
#[allow(clippy::type_complexity)]
fn note_viewers(
    players: Query<(Entity, &TilePos), (With<PlayerMob>, Or<(Changed<TilePos>, Added<PlayerMob>)>)>,
    mut state: ResMut<SeeThroughState>,
) {
    for (mob, &pos) in &players {
        state.moved.push((mob, pos));
    }
}

impl SeeThroughState {
    fn watched(offsets: Offsets, origin: TilePos) -> impl Iterator<Item = TilePos> {
        offsets
            .iter()
            .map(move |&(dx, dy)| TilePos::new(origin.x + dx, origin.y + dy, origin.z))
    }

    /// `setup_perimeter`.
    fn watch(&mut self, obj: Entity, st: &SeeThrough, origin: TilePos) {
        for tile in Self::watched(st.offsets, origin) {
            let list = self.tiles.entry(tile).or_default();
            if !list.contains(&obj) {
                list.push(obj);
            }
        }
    }

    fn unwatch(&mut self, obj: Entity, offsets: Offsets, origin: TilePos) {
        for tile in Self::watched(offsets, origin) {
            if let Some(list) = self.tiles.get_mut(&tile) {
                list.retain(|&o| o != obj);
                if list.is_empty() {
                    self.tiles.remove(&tile);
                }
            }
        }
    }

    fn drop_image(&mut self, obj: Entity, mob: Entity) {
        self.images.remove(&(obj, mob));
        if let Some(list) = self.viewers.get_mut(&mob) {
            list.retain(|&o| o != obj);
            if list.is_empty() {
                self.viewers.remove(&mob);
            }
        }
    }
}

fn image_key(mob: Entity) -> String {
    format!("seethrough:{}", mob.to_bits())
}

/// The object's look with `alpha`, for `mob` only (tg's image: the parent's appearance,
/// `SEETHROUGH_PLANE` when clickthrough).
fn show_image(world: &mut World, obj: Entity, mob: Entity, alpha: u8) {
    let Some(mut look) = world.get::<Appearance>(obj).cloned() else {
        return;
    };
    let clickthrough = world.get::<SeeThrough>(obj).is_none_or(|s| s.clickthrough);
    let [r, g, b, _] = look.color.unwrap_or([255; 4]);
    look.color = Some([r, g, b, alpha]);
    if clickthrough {
        look.mouse_opacity = MouseOpacity::Transparent;
    }
    let key = image_key(mob);
    let Ok(mut entity) = world.get_entity_mut(obj) else {
        return;
    };
    let mut alts = entity.get::<AltAppearances>().cloned().unwrap_or_default();
    match alts.0.iter_mut().find(|a| a.key == key) {
        Some(alt) => alt.appearance = look,
        None => alts.0.push(AltAppearance {
            key,
            seers: Seers::mob(mob),
            appearance: look,
        }),
    }
    entity.insert(alts);
}

/// `clear_image`.
fn hide_image(world: &mut World, obj: Entity, mob: Entity) {
    crate::alt_appearance::remove_alt_appearance(world, obj, &image_key(mob));
}

/// The object's own alpha (where a new image starts).
fn own_alpha(world: &World, obj: Entity) -> u8 {
    world
        .get::<Appearance>(obj)
        .and_then(|a| a.color)
        .map_or(255, |c| c[3])
}

/// `on_entered`/`on_exited`, `trick_mob`, the fades and `clear_all_images`.
fn see_through(world: &mut World) {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let mut state = std::mem::take(&mut *world.resource_mut::<SeeThroughState>());

    // `dismantle_perimeter`: `clear_all_images` (no fade), then the reset timer.
    for obj in std::mem::take(&mut state.dismantled) {
        let mobs: Vec<Entity> = state
            .images
            .keys()
            .filter(|(o, _)| *o == obj)
            .map(|&(_, m)| m)
            .collect();
        for mob in mobs {
            hide_image(world, obj, mob);
            state.drop_image(obj, mob);
        }
        if let Some(mut st) = world.get_mut::<SeeThrough>(obj) {
            st.reset_at = Some(now + RESET_SECS);
        }
    }
    let resetting = std::mem::take(&mut state.resetting);
    for obj in resetting {
        let Some(st) = world.get::<SeeThrough>(obj).cloned() else {
            continue;
        };
        if st.reset_at.is_some_and(|at| now < at) || st.origin.is_some() {
            if st.origin.is_none() {
                state.resetting.push(obj);
            }
            continue;
        }
        let Some(&pos) = world.get::<TilePos>(obj) else {
            continue;
        };
        state.watch(obj, &st, pos);
        if let Some(mut st) = world.get_mut::<SeeThrough>(obj) {
            st.origin = Some(pos);
            st.reset_at = None;
        }
    }

    // A viewer gone or without its client: the image goes with the client (`on_client_disconnect`).
    let lost: Vec<Entity> = state
        .viewers
        .keys()
        .copied()
        .filter(|&m| world.get::<PlayerMob>(m).is_none())
        .collect();
    for mob in lost {
        for obj in state.viewers.get(&mob).cloned().unwrap_or_default() {
            hide_image(world, obj, mob);
            state.drop_image(obj, mob);
        }
    }

    for (mob, pos) in std::mem::take(&mut state.moved) {
        let mut watchers = state.tiles.get(&pos).cloned().unwrap_or_default();
        // Objects gone since: forget their tiles here.
        watchers.retain(|&o| world.get_entity(o).is_ok());
        if let Some(list) = state.tiles.get_mut(&pos) {
            list.retain(|o| watchers.contains(o));
        }
        let tricked = state.viewers.get(&mob).cloned().unwrap_or_default();
        // `on_exited`: off every watched tile of the object, fade back in.
        for &obj in tricked.iter().filter(|o| !watchers.contains(o)) {
            if let Some(fade) = state.images.get_mut(&(obj, mob))
                && fade.to != 255
            {
                *fade = Fade {
                    from: fade.shown,
                    to: 255,
                    start: now,
                    shown: fade.shown,
                };
            }
        }
        // `on_entered` -> `trick_mob`; fading back in turns around.
        for obj in watchers {
            match state.images.get_mut(&(obj, mob)) {
                Some(fade) if fade.to == TARGET_ALPHA => {}
                Some(fade) => {
                    *fade = Fade {
                        from: fade.shown,
                        to: TARGET_ALPHA,
                        start: now,
                        shown: fade.shown,
                    };
                }
                None => {
                    let start = own_alpha(world, obj);
                    state.images.insert(
                        (obj, mob),
                        Fade {
                            from: start,
                            to: TARGET_ALPHA,
                            start: now,
                            shown: start,
                        },
                    );
                    state.viewers.entry(mob).or_default().push(obj);
                    show_image(world, obj, mob, start);
                }
            }
        }
    }

    // The fades; a faded-back image goes (`clear_image` after `animation_time`).
    let images: Vec<((Entity, Entity), Fade)> =
        state.images.iter().map(|(&k, &f)| (k, f)).collect();
    for ((obj, mob), fade) in images {
        if world.get_entity(obj).is_err() {
            state.drop_image(obj, mob);
            continue;
        }
        if fade.to == 255 && fade.done(now) {
            hide_image(world, obj, mob);
            state.drop_image(obj, mob);
            continue;
        }
        let alpha = fade.alpha(now);
        if alpha != fade.shown {
            show_image(world, obj, mob, alpha);
            if let Some(f) = state.images.get_mut(&(obj, mob)) {
                f.shown = alpha;
            }
        }
    }

    *world.resource_mut::<SeeThroughState>() = state;
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_shared::{IconStateId, Layer};

    #[test]
    fn maps_by_type() {
        assert_eq!(
            see_through_map("/obj/structure/flora/tree/pine/xmas").map(|m| m.0.len()),
            Some(3)
        );
        assert_eq!(
            see_through_map("/obj/structure/flora/tree/jungle/small").map(|m| m.0),
            Some(THREE_X_TWO)
        );
        assert!(see_through_map("/obj/structure/flora/tree/stump").is_none());
        assert_eq!(
            see_through_map("/obj/structure/necropolis_gate/locked").map(|m| m.1),
            Some(false)
        );
        assert!(see_through_map("/obj/structure/statue/station_map/cyberiad/sw").is_none());
        assert!(see_through_map("/obj/structure/table").is_none());
    }

    fn look() -> Appearance {
        Appearance {
            icon_state: IconStateId(5),
            layer: Layer(4.0),
            plane: 0,
            color: None,
            pixel_offset: [-16, 0],
            rotation: 0,
            mouse_opacity: Default::default(),
            glide: 0,
            overlays: Vec::new(),
            scale: [1.0, 1.0],
            filters: Vec::new(),
            maptext: None,
        }
    }

    fn alpha_for(world: &World, obj: Entity, mob: Entity) -> Option<u8> {
        crate::alt_appearance::alt_appearance(world, obj, &image_key(mob))
            .map(|a| a.appearance.color.unwrap()[3])
    }

    #[test]
    fn a_tree_fades_for_the_player_behind_it_only() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<SeeThroughState>()
            .add_systems(Update, (watch_objects, note_viewers, see_through).chain());
        let tree = app
            .world_mut()
            .spawn((
                DmObj {
                    path: "/obj/structure/flora/tree/pine".into(),
                    ..Default::default()
                },
                TilePos::new(5, 5, 1),
                look(),
            ))
            .id();
        let client = app.world_mut().spawn_empty().id();
        let mob = app
            .world_mut()
            .spawn((PlayerMob { client }, TilePos::new(5, 4, 1)))
            .id();
        app.update();
        assert!(app.world().get::<SeeThrough>(tree).is_some());
        assert_eq!(alpha_for(app.world(), tree, mob), None, "in front: solid");

        // Two tiles behind (`DEFAULT_TWO_TALL`).
        app.world_mut()
            .entity_mut(mob)
            .insert(TilePos::new(5, 7, 1));
        app.update();
        assert_eq!(
            alpha_for(app.world(), tree, mob),
            Some(255),
            "the fade starts"
        );
        let mut state = std::mem::take(&mut *app.world_mut().resource_mut::<SeeThroughState>());
        for fade in state.images.values_mut() {
            fade.start -= FADE_SECS;
        }
        *app.world_mut().resource_mut::<SeeThroughState>() = state;
        app.update();
        assert_eq!(alpha_for(app.world(), tree, mob), Some(TARGET_ALPHA));
        let alt =
            crate::alt_appearance::alt_appearance(app.world(), tree, &image_key(mob)).unwrap();
        assert_eq!(alt.seers, Seers::mob(mob));
        assert_eq!(alt.appearance.mouse_opacity, MouseOpacity::Transparent);
        assert_eq!(alt.appearance.pixel_offset, [-16, 0]);
        assert_eq!(app.world().get::<Appearance>(tree).unwrap().color, None);

        // Leaving fades it back, then the image goes.
        app.world_mut()
            .entity_mut(mob)
            .insert(TilePos::new(8, 8, 1));
        app.update();
        assert_eq!(alpha_for(app.world(), tree, mob), Some(TARGET_ALPHA));
        let mut state = std::mem::take(&mut *app.world_mut().resource_mut::<SeeThroughState>());
        for fade in state.images.values_mut() {
            fade.start -= FADE_SECS;
        }
        *app.world_mut().resource_mut::<SeeThroughState>() = state;
        app.update();
        assert_eq!(alpha_for(app.world(), tree, mob), None);
    }

    #[test]
    fn fades_step() {
        let fade = Fade {
            from: 255,
            to: 100,
            start: 1.0,
            shown: 255,
        };
        assert_eq!(fade.alpha(1.0), 255);
        assert_eq!(fade.alpha(1.31), 162);
        assert_eq!(fade.alpha(1.6), 100);
        assert!(fade.done(1.5));
    }
}
