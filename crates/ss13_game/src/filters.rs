//! tg `/datum/proc/add_filter` / `remove_filter` (`code/datums/datum.dm`): an atom's named
//! filters, applied in priority order. They live in [`AtomFilters`], apart from the
//! [`Appearance`] that many systems rebuild from scratch (a human's look on every inventory
//! change); [`sync_filters`] puts them back into `Appearance::filters` after those rebuilds.

use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_net::server::NetServerSystems;
use ss13_shared::{AlphaPulse, Appearance, Filter, FilterCycle};

/// tg `filter_data`: (name, priority, filter).
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct AtomFilters(Vec<(&'static str, f32, Filter)>);

impl AtomFilters {
    /// The filters in drawing order (tg `update_filters` sorts by priority, ascending).
    pub fn list(&self) -> Vec<Filter> {
        self.0.iter().map(|(_, _, f)| f.clone()).collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(n, ..)| *n == name)
    }
}

/// tg `add_filter(name, priority, params)`: replaces a filter of the same name.
pub fn add_filter(
    world: &mut World,
    atom: Entity,
    name: &'static str,
    priority: f32,
    filter: Filter,
) {
    let Ok(mut e) = world.get_entity_mut(atom) else {
        return;
    };
    // A process loop re-adding the same filter (the supermatter's rays) changes nothing.
    if e.get::<AtomFilters>().is_some_and(|f| {
        f.0.iter()
            .any(|(n, p, f)| *n == name && *p == priority && *f == filter)
    }) {
        return;
    }
    let mut filters = e.take::<AtomFilters>().unwrap_or_default();
    filters.0.retain(|(n, ..)| *n != name);
    let at = filters.0.partition_point(|(_, p, _)| *p <= priority);
    filters.0.insert(at, (name, priority, filter));
    e.insert(filters);
}

/// tg `remove_filter(name)`.
pub fn remove_filter(world: &mut World, atom: Entity, name: &str) {
    if !world.get::<AtomFilters>(atom).is_some_and(|f| f.has(name)) {
        return;
    }
    let mut e = world.entity_mut(atom);
    let mut filters = e.take::<AtomFilters>().unwrap_or_default();
    filters.0.retain(|(n, ..)| *n != name);
    if !filters.0.is_empty() {
        e.insert(filters);
    }
}

/// tg `outline_filter(size, color)`.
pub fn outline(size: f32, color: [u8; 4]) -> Filter {
    Filter::Outline {
        size,
        color,
        pulse: None,
    }
}

/// tg `outline_filter(size, color)` whose alpha then loops `animate(filter, alpha = a0,
/// time = t0, loop = -1)`, `animate(alpha = a1, time = t1)` (times in deciseconds).
pub fn pulsing_outline(size: f32, color: [u8; 4], alpha: [u8; 2], time_ds: [f32; 2]) -> Filter {
    Filter::Outline {
        size,
        color,
        pulse: Some(AlphaPulse { alpha, time_ds }),
    }
}

/// tg `rays_filter(size, color, density)` with BYOND's other defaults (`threshold` 0.5,
/// `factor` 0, centered, drawn over the atom), its `offset` looping from 0 to `offset_to` over
/// `cycle_ds` (0: still).
pub fn rays(size: f32, color: [u8; 4], density: f32, offset_to: f32, cycle_ds: f32) -> Filter {
    Filter::Rays {
        size,
        color,
        density,
        threshold: 0.5,
        factor: 0.0,
        center: [0.0, 0.0],
        offset: FilterCycle {
            from: 0.0,
            to: offset_to,
            cycle_ds,
        },
        underlay: false,
    }
}

/// tg `apply_wibbly_filters`' filter names.
const WIBBLY: [&str; 7] = [
    "wibbly-1", "wibbly-2", "wibbly-3", "wibbly-4", "wibbly-5", "wibbly-6", "wibbly-7",
];

/// tg `apply_wibbly_filters(atom)`: seven wave filters (priority 5) along random directions
/// 10 to 30 pixels long, each 0.5 to 3 pixels deep, their phases running a wavelength back
/// every 1 to 3 seconds.
pub fn apply_wibbly_filters(world: &mut World, atom: Entity) {
    for name in WIBBLY {
        let wave = {
            let mut rng = world.get_resource_or_init::<crate::combat::CombatRng>();
            // tg's rejection loop: a direction 10 to 30 pixels long.
            let (x, y) = loop {
                let x = 60.0 * rng.unit() - 30.0;
                let y = 60.0 * rng.unit() - 30.0;
                let rsq = x * x + y * y;
                if (100.0..=900.0).contains(&rsq) {
                    break (x, y);
                }
            };
            let size = rng.unit() * 2.5 + 0.5;
            let roll = rng.unit();
            Filter::Wave {
                x,
                y,
                size,
                offset: FilterCycle {
                    from: roll,
                    to: roll - 1.0,
                    cycle_ds: rng.unit() * 20.0 + 10.0,
                },
                sideways: false,
            }
        };
        add_filter(world, atom, name, 5.0, wave);
    }
}

/// tg `remove_wibbly_filters(atom, remove_duration)`.
// shortcut: with a `remove_duration` the waves stay as they are until it ends; tg fades their
// size and offset to 0 over it (no one-shot filter animation in `Filter`), and a wave re-added
// in the meantime goes with them. Add a fade to `Filter` if it shows.
pub fn remove_wibbly_filters(world: &mut World, atom: Entity, remove_secs: f64) {
    for name in WIBBLY {
        if remove_secs > 0.0 {
            remove_filter_in(world, atom, name, remove_secs);
        } else {
            remove_filter(world, atom, name);
        }
    }
}

/// tg `/obj/proc/gender_reveal(outline_color, ray_color)` without the float and the layer
/// (`do_float`, `do_layer` FALSE): a pulsing outline and turning rays for `anim_time`.
pub fn gender_reveal(
    world: &mut World,
    atom: Entity,
    outline_color: Option<[u8; 4]>,
    ray_color: Option<[u8; 4]>,
    anim_secs: f64,
) {
    if let Some(color) = outline_color {
        let outline = pulsing_outline(0.5, color, [110, 40], [15.0, 25.0]);
        add_filter(world, atom, "gender_reveal_outline", 3.0, outline);
    }
    if let Some(color) = ray_color {
        let ray = rays(45.0, color, 6.0, 100.0, 300.0);
        add_filter(world, atom, "gender_reveal_ray", 1.0, ray);
    }
    remove_filter_in(world, atom, "gender_reveal_outline", anim_secs);
    remove_filter_in(world, atom, "gender_reveal_ray", anim_secs);
}

/// Items that outline themselves in `Initialize`: (type, filter name, priority, size, color).
const INIT_OUTLINES: &[(&str, &str, f32, f32, [u8; 4])] = &[
    // `/obj/item/knife/kitchen/magic` (the blade heretic's robes' knives).
    (
        "/obj/item/knife/kitchen/magic",
        "dio_knife",
        2.0,
        1.0,
        [0xec, 0xec, 0xff, 255],
    ),
];

fn init_outlines(add: On<Add<DmItem>>, items: Query<&DmItem>, mut commands: Commands) {
    let Ok(item) = items.get(add.entity) else {
        return;
    };
    let atom = add.entity;
    for &(path, name, priority, size, color) in INIT_OUTLINES {
        if is_under(&item.path, path) {
            commands.queue(move |world: &mut World| {
                add_filter(world, atom, name, priority, outline(size, color));
            });
        }
    }
}

/// tg `addtimer(CALLBACK(atom, remove_filter, name), delay)`: (name, game time).
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct FilterTimers(Vec<(&'static str, f64)>);

/// [`remove_filter`] of `name` in `secs` seconds.
pub fn remove_filter_in(world: &mut World, atom: Entity, name: &'static str, secs: f64) {
    let at = crate::tools::now(world) + secs;
    let Ok(mut e) = world.get_entity_mut(atom) else {
        return;
    };
    let mut timers = e.take::<FilterTimers>().unwrap_or_default();
    timers.0.push((name, at));
    e.insert(timers);
}

pub struct FiltersPlugin;

impl Plugin for FiltersPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(init_outlines)
            .add_systems(Update, expire_filters)
            .add_systems(PostUpdate, sync_filters.before(NetServerSystems::Send));
    }
}

/// The [`FilterTimers`] due.
// Cost: per tick, the atoms with a pending removal (a handful).
fn expire_filters(world: &mut World) {
    let t = crate::tools::now(world);
    let due: Vec<(Entity, Vec<&'static str>)> = world
        .query::<(Entity, &FilterTimers)>()
        .iter(world)
        .filter(|(_, timers)| timers.0.iter().any(|&(_, at)| at <= t))
        .map(|(e, timers)| {
            let names = timers.0.iter().filter(|&&(_, at)| at <= t).map(|&(n, _)| n);
            (e, names.collect())
        })
        .collect();
    for (atom, names) in due {
        for name in names {
            remove_filter(world, atom, name);
        }
        let mut e = world.entity_mut(atom);
        let empty = e.get_mut::<FilterTimers>().map(|mut timers| {
            timers.0.retain(|&(_, at)| at > t);
            timers.0.is_empty()
        });
        if empty == Some(true) {
            e.remove::<FilterTimers>();
        }
    }
}

/// `Appearance::filters` from [`AtomFilters`], after this tick's appearance rebuilds.
// Cost: change detection only, over the few atoms with filters; writes only on a difference.
fn sync_filters(
    mut atoms: Query<
        (&AtomFilters, &mut Appearance),
        Or<(Changed<AtomFilters>, Changed<Appearance>)>,
    >,
    mut removed: RemovedComponents<AtomFilters>,
    mut bare: Query<&mut Appearance, Without<AtomFilters>>,
) {
    for (filters, mut appearance) in &mut atoms {
        let wanted = filters.list();
        if appearance.filters != wanted {
            appearance.filters = wanted;
        }
    }
    for atom in removed.read() {
        if let Ok(mut appearance) = bare.get_mut(atom)
            && !appearance.filters.is_empty()
        {
            appearance.filters.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss13_shared::{IconStateId, Layer};

    fn look() -> Appearance {
        Appearance {
            icon_state: IconStateId(1),
            layer: Layer(3.0),
            plane: 0,
            color: None,
            pixel_offset: [0, 0],
            rotation: 0,
            scale: [1.0, 1.0],
            overlays: Vec::new(),
            mouse_opacity: default(),
            glide: 0,
            filters: Vec::new(),
            maptext: None,
        }
    }

    #[test]
    fn filters_keep_priority_order_and_survive_a_rebuilt_appearance() {
        let mut app = App::new();
        app.add_systems(PostUpdate, sync_filters);
        let atom = app.world_mut().spawn(look()).id();
        let red = outline(1.0, [255, 0, 0, 255]);
        let blue = outline(2.0, [0, 0, 255, 255]);
        add_filter(app.world_mut(), atom, "b", 3.0, blue.clone());
        add_filter(app.world_mut(), atom, "a", 2.0, red.clone());
        app.update();
        let filters = |app: &App| app.world().get::<Appearance>(atom).unwrap().filters.clone();
        assert_eq!(filters(&app), vec![red.clone(), blue.clone()]);

        // A system drawing the atom again from scratch (a human's inventory change).
        app.world_mut().entity_mut(atom).insert(look());
        app.update();
        assert_eq!(filters(&app), vec![red.clone(), blue.clone()]);

        // Same name: replaced in place of priority.
        let green = outline(1.0, [0, 255, 0, 255]);
        add_filter(app.world_mut(), atom, "a", 4.0, green.clone());
        app.update();
        assert_eq!(filters(&app), vec![blue.clone(), green]);

        remove_filter(app.world_mut(), atom, "a");
        remove_filter(app.world_mut(), atom, "b");
        app.update();
        assert!(filters(&app).is_empty());
        assert!(app.world().get::<AtomFilters>(atom).is_none());
    }

    #[test]
    fn wibbly_filters_are_seven_looping_waves_and_go_together() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let atom = world.spawn_empty().id();
        apply_wibbly_filters(&mut world, atom);
        let list = world.get::<AtomFilters>(atom).unwrap().list();
        assert_eq!(list.len(), 7);
        for f in &list {
            let Filter::Wave {
                x,
                y,
                size,
                offset,
                sideways,
            } = *f
            else {
                panic!("{f:?}");
            };
            assert!((100.0..=900.0).contains(&(x * x + y * y)), "{f:?}");
            assert!((0.5..3.0).contains(&size), "{f:?}");
            assert_eq!(offset.to, offset.from - 1.0);
            assert!((10.0..30.0).contains(&offset.cycle_ds), "{f:?}");
            assert!(!sideways);
        }
        // Re-applying replaces them by name.
        apply_wibbly_filters(&mut world, atom);
        assert_eq!(world.get::<AtomFilters>(atom).unwrap().list().len(), 7);
        remove_wibbly_filters(&mut world, atom, 0.0);
        assert!(world.get::<AtomFilters>(atom).is_none());

        apply_wibbly_filters(&mut world, atom);
        remove_wibbly_filters(&mut world, atom, 0.25);
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(300));
        expire_filters(&mut world);
        assert!(world.get::<AtomFilters>(atom).is_none());
    }

    #[test]
    fn gender_reveal_pulses_and_turns_for_its_time() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let atom = world.spawn_empty().id();
        let green = [0xc1, 0xff, 0xc9, 255];
        gender_reveal(&mut world, atom, Some(green), Some(green), 10.0);
        let list = world.get::<AtomFilters>(atom).unwrap().list();
        // Priority order: the rays (1) under the outline (3).
        assert_eq!(
            list,
            vec![
                Filter::Rays {
                    size: 45.0,
                    color: green,
                    density: 6.0,
                    threshold: 0.5,
                    factor: 0.0,
                    center: [0.0, 0.0],
                    offset: FilterCycle {
                        from: 0.0,
                        to: 100.0,
                        cycle_ds: 300.0
                    },
                    underlay: false,
                },
                Filter::Outline {
                    size: 0.5,
                    color: green,
                    pulse: Some(AlphaPulse {
                        alpha: [110, 40],
                        time_ds: [15.0, 25.0]
                    }),
                },
            ]
        );
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(11));
        expire_filters(&mut world);
        assert!(world.get::<AtomFilters>(atom).is_none());
    }

    #[test]
    fn re_adding_the_same_filter_changes_nothing() {
        let mut app = App::new();
        app.add_systems(PostUpdate, sync_filters);
        let atom = app.world_mut().spawn(look()).id();
        add_filter(app.world_mut(), atom, "a", 1.0, outline(1.0, [255; 4]));
        app.update();
        let tick = app
            .world()
            .entity(atom)
            .get_ref::<AtomFilters>()
            .unwrap()
            .last_changed();
        app.update();
        add_filter(app.world_mut(), atom, "a", 1.0, outline(1.0, [255; 4]));
        let again = app
            .world()
            .entity(atom)
            .get_ref::<AtomFilters>()
            .unwrap()
            .last_changed();
        assert_eq!(tick, again);
    }

    #[test]
    fn timed_removal_takes_the_filter_off_when_due() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let atom = world.spawn_empty().id();
        add_filter(&mut world, atom, "curse", 2.0, outline(1.0, [255; 4]));
        remove_filter_in(&mut world, atom, "curse", 5.0);
        let advance = |world: &mut World, secs: u64| {
            world
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs(secs));
        };
        advance(&mut world, 4);
        expire_filters(&mut world);
        assert!(
            world
                .get::<AtomFilters>(atom)
                .is_some_and(|f| f.has("curse"))
        );
        advance(&mut world, 2);
        expire_filters(&mut world);
        assert!(world.get::<AtomFilters>(atom).is_none());
        assert!(world.get::<FilterTimers>(atom).is_none());
    }
}
