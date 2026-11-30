//! tg `/datum/proc/add_filter` / `remove_filter` (`code/datums/datum.dm`): an atom's named
//! filters, applied in priority order. They live in [`AtomFilters`], apart from the
//! [`Appearance`] that many systems rebuild from scratch (a human's look on every inventory
//! change); [`sync_filters`] puts them back into `Appearance::filters` after those rebuilds.

use bevy::prelude::*;
use ss13_mapload::DmItem;
use ss13_mapload::fidelity::is_under;
use ss13_net::server::NetServerSystems;
use ss13_shared::{Appearance, Filter};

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
