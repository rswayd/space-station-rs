//! Fancy storage (server), after tg `/obj/item/storage/fancy`
//! (`code/game/objects/items/storage/fancy.dm`): donut, egg, candle and cigarette boxes whose
//! sprite shows how many items are left.
//!
//! - Used in hand, a box opens or closes; taking something out or putting something in opens
//!   a closed one (`Entered`/`Exited`).
//! - Open, its sprite is `[base_icon_state][contents.len]` (`update_icon_state`) and the
//!   examine counts what is left; closed, `base_icon_state`.
//! - An empty box used in hand folds into its `foldable_result` (cardboard), which lands in
//!   the same hands; so does a plain cardboard box (`/obj/item/storage/box/attack_self`).
//! - A can ring (`/obj/item/storage/cans`, `sixpack.dm`) shows its count the same way:
//!   `[initial(icon_state)][contents.len]`, always.
//! - `update_overlays`: an open donut box draws each donut (`in_box_sprite`, 4 px apart) under
//!   its lid; an open, non-empty cigarette pack its `_open` inside and each cigarette or lighter
//!   by position, a cigar case each cigar's `icon_off`; an empty rolling paper pack its
//!   `_empty`; the coffee condiments display one overlay per kind it holds.
//! - A belt with `content_overlays` (utility, security, abductor, botany) draws each item
//!   inside: its `inside_belt_icon_state` or current state in `belt_overlays.dmi`, or in its
//!   rendered `greyscale_config_belt` (`get_belt_overlay`).
//! - A cigarette pack (`/datum/storage/cigarette_box`, `display_contents = FALSE`) shows no
//!   grid: a right click gives a cigarette, alt-click the lighter first, and used on oneself the
//!   pack puts a cigarette straight into the mouth (`quick_remove_item`).

use bevy::prelude::*;
use ss13_mapload::fidelity::is_under;
use ss13_mapload::{DmAtom, DmFancy, DmItem, DmSmokable, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::protocol::InventorySlot;
use ss13_shared::{Appearance, IconStateId, Overlay, TilePos};

use crate::inventory::{CarriedBy, Inventory};
use crate::storage::{Storage, Stored, StoredIn};
use crate::tools::tell;

/// `open_status` of a box that is not `FANCY_CONTAINER_ALWAYS_OPEN`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FancyOpen(pub bool);

const ALWAYS_OPEN: u8 = 2;

const CANS: &str = "/obj/item/storage/cans";
const DONUT_BOX: &str = "/obj/item/storage/fancy/donut_box";
const CIGARETTES: &str = "/obj/item/storage/fancy/cigarettes";
const CIGARS: &str = "/obj/item/storage/fancy/cigarettes/cigars";
const HAVANA: &str = "/obj/item/storage/fancy/cigarettes/cigars/havana";
const CANDY_PACK: &str = "/obj/item/storage/fancy/cigarettes/cigpack_candy";
const ROLLING_PAPERS: &str = "/obj/item/storage/fancy/rollingpapers";
const CONDI_DISPLAY: &str = "/obj/item/storage/fancy/coffee_condi_display";
const CIGARETTE: &str = "/obj/item/cigarette";
const CIGAR: &str = "/obj/item/cigarette/cigar";
const LIGHTER: &str = "/obj/item/lighter";
const GREY_LIGHTER: &str = "/obj/item/lighter/greyscale";
/// `/obj/item/storage/belt::content_overlays`, the most specific type first.
const CONTENT_OVERLAYS: [(&str, bool); 5] = [
    ("/obj/item/storage/belt/security/webbing", false),
    ("/obj/item/storage/belt/security", true),
    ("/obj/item/storage/belt/utility", true),
    ("/obj/item/storage/belt/military/abductor", true),
    ("/obj/item/storage/belt/plant", true),
];
/// `get_belt_overlay`'s default file.
const BELT_OVERLAYS: &str = "icons/obj/clothing/belt_overlays.dmi";
/// The `get_belt_overlay` overrides: a fixed state.
const BELT_OVERRIDES: [(&str, &str); 2] = [
    ("/obj/item/screwdriver/abductor", "screwdriver_alien"),
    ("/obj/item/screwdriver/nuke", "screwdriver_nuke"),
];
/// `DONUT_INBOX_SPRITE_WIDTH`.
const DONUT_INBOX_SPRITE_WIDTH: i16 = 4;
/// `coffee_condi_display/update_overlays`, in its order.
const CONDIMENTS: [(&str, &str); 4] = [
    (
        "/obj/item/reagent_containers/condiment/pack/sugar",
        "condi_display_sugar",
    ),
    (
        "/obj/item/reagent_containers/condiment/pack/astrotame",
        "condi_display_sweetener",
    ),
    (
        "/obj/item/reagent_containers/condiment/creamer",
        "condi_display_creamer",
    ),
    (
        "/obj/item/reagent_containers/condiment/chocolate",
        "condi_display_chocolate",
    ),
];

pub struct FancyPlugin;

impl Plugin for FancyPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        app.add_click_handler(ClickPhase::AttackSelf, 2993, |w, c| {
            attack_self(w, c.client, c.mob, c.target)
        })
        .add_click_handler(ClickPhase::EmptyHand, 3603, |w, c| {
            c.modifiers.right && attack_hand_secondary(w, c.mob, c.target)
        })
        .add_click_handler(ClickPhase::HeldOnTarget, 4723, |w, c| {
            c.target == c.mob
                && c.held
                    .is_some_and(|pack| interact_with_self(w, c.mob, pack))
        })
        .add_systems(Update, contents_changed);
    }
}

fn count(world: &World, item: Entity) -> usize {
    world.get::<Stored>(item).map_or(0, |s| s.items().len())
}

/// `update_icon_state` and `update_overlays`.
fn refresh(world: &mut World, item: Entity) {
    let Some(dm) = world.get::<DmFancy>(item).cloned() else {
        return;
    };
    let open = dm.open_status == ALWAYS_OPEN
        || world
            .get::<FancyOpen>(item)
            .map_or(dm.open_status == 1, |o| o.0);
    let path = world
        .get::<DmItem>(item)
        .map(|i| i.path.clone())
        .unwrap_or_default();
    let n = count(world, item);
    let base = dm.base_icon_state.clone();
    let under = |root: &str| is_under(&path, root);
    // The types with their own `update_icon_state`.
    if !base.is_empty() && dm.open_status != ALWAYS_OPEN {
        let state = if under(DONUT_BOX) {
            if open {
                format!("{base}_inner")
            } else {
                base.clone()
            }
        } else if under(CIGARS) {
            base.clone()
        } else if under(CIGARETTES) {
            if n == 0 {
                format!("{base}_empty")
            } else {
                base.clone()
            }
        } else if under("/obj/item/storage/fancy/pickles_jar") {
            match n {
                0 => format!("{base}_empty"),
                1..=4 => format!("{base}_{n}"),
                _ => base.clone(),
            }
        } else if dm.has_open_closed_states && open {
            format!("{base}{n}")
        } else {
            base.clone()
        };
        crate::obj_damage::set_icon_state(world, item, &state);
    }
    let states = overlay_states(world, item, &path, &base, open);
    set_overlays(world, item, &states);
}

/// The `update_overlays` of the boxes that draw their contents: states of the box's own icon
/// with their `pixel_w`.
fn overlay_states(
    world: &World,
    item: Entity,
    path: &str,
    base: &str,
    open: bool,
) -> Vec<(String, i16)> {
    let under = |root: &str| is_under(path, root);
    let contents: Vec<Entity> = world
        .get::<Stored>(item)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    let path_of = |e: Entity| world.get::<DmItem>(e).map_or("", |i| i.path.as_str());
    let mut out = Vec::new();
    if under(DONUT_BOX) {
        if !open {
            return out;
        }
        let donuts = contents
            .iter()
            .filter_map(|&d| crate::food_items::donut_in_box_state(world, d));
        for (i, state) in donuts.enumerate() {
            out.push((state, i as i16 * DONUT_INBOX_SPRITE_WIDTH));
        }
        out.push((format!("{base}_top"), 0));
    } else if under(CIGARETTES) {
        if open && !contents.is_empty() {
            // `open_icon_state`: `[icon_state]_open`, the Havana case borrows the Cohiba's.
            let lid = if under(HAVANA) {
                "cohibacase_open".to_owned()
            } else {
                format!("{base}_open")
            };
            out.push((lid, 0));
            // `display_cigs`: off for cigar cases, which draw their cigars below.
            if !under(CIGARS) {
                let candy = under(CANDY_PACK);
                for (i, &c) in contents.iter().enumerate() {
                    let p = path_of(c);
                    let kind = if is_under(p, GREY_LIGHTER) {
                        "lighter_in"
                    } else if is_under(p, LIGHTER) {
                        "zippo_in"
                    } else if candy {
                        "candy"
                    } else {
                        "cigarette"
                    };
                    out.push((format!("{kind}_{}", i + 1), 0));
                }
            }
        }
        if under(CIGARS) && open {
            let cigars = contents
                .iter()
                .filter(|&&c| is_under(path_of(c), CIGAR))
                .filter_map(|&c| world.get::<DmSmokable>(c).map(|s| s.icon_off.clone()));
            for (i, off) in cigars.enumerate() {
                out.push((format!("{off}_{}", i + 1), 0));
            }
        }
    } else if under(ROLLING_PAPERS) {
        if contents.is_empty() {
            out.push((format!("{base}_empty"), 0));
        }
    } else if under(CONDI_DISPLAY) {
        for (root, state) in CONDIMENTS {
            if contents.iter().any(|&c| is_under(path_of(c), root)) {
                out.push((state.to_owned(), 0));
            }
        }
    }
    out
}

/// What [`overlay_states`] put on the box last, so a refresh replaces only its own overlays.
#[derive(Component, Default)]
struct FancyOverlays(Vec<Overlay>);

fn set_overlays(world: &mut World, item: Entity, states: &[(String, i16)]) {
    let Some(icon) = world.get::<DmAtom>(item).map(|a| a.icon.clone()) else {
        return;
    };
    let Some(index) = world.get_resource::<IconIndex>() else {
        return;
    };
    let shown: Vec<Overlay> = states
        .iter()
        .filter_map(|(state, x)| {
            let mut overlay = Overlay::new(index.get(&icon, state)?);
            overlay.pixel_offset = [*x, 0];
            Some(overlay)
        })
        .collect();
    replace_overlays(world, item, shown);
}

/// Swaps the overlays this module put on `item` for `shown`.
fn replace_overlays(world: &mut World, item: Entity, shown: Vec<Overlay>) {
    let old = world
        .get::<FancyOverlays>(item)
        .map(|o| o.0.clone())
        .unwrap_or_default();
    if old == shown {
        return;
    }
    let Some(mut appearance) = world.get_mut::<Appearance>(item) else {
        return;
    };
    appearance.overlays.retain(|o| !old.contains(o));
    appearance.overlays.extend(shown.iter().cloned());
    world.entity_mut(item).insert(FancyOverlays(shown));
}

/// `/obj/item/storage/cans/update_icon_state`.
fn refresh_cans(world: &mut World, item: Entity) {
    if !world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, CANS))
    {
        return;
    }
    let base = world
        .get::<DmAtom>(item)
        .map(|a| a.icon_state.clone())
        .unwrap_or_default();
    let n = count(world, item);
    crate::obj_damage::set_icon_state(world, item, &format!("{base}{n}"));
}

fn shows_contents(path: &str) -> bool {
    CONTENT_OVERLAYS
        .iter()
        .find(|(root, _)| is_under(path, root))
        .is_some_and(|&(_, on)| on)
}

/// `IconStateId` -> state name, built from [`IconIndex`] the first time a belt needs it.
#[derive(Resource)]
struct StateNames(std::collections::HashMap<IconStateId, String>);

fn state_name(world: &mut World, id: IconStateId) -> Option<String> {
    if !world.contains_resource::<StateNames>() {
        let names = world
            .get_resource::<IconIndex>()?
            .0
            .iter()
            .map(|((_, state), &id)| (id, state.clone()))
            .collect();
        world.insert_resource(StateNames(names));
    }
    world.resource::<StateNames>().0.get(&id).cloned()
}

/// `get_belt_overlay` of `item`: the file and the state.
fn belt_overlay(world: &mut World, item: Entity) -> Option<(String, String)> {
    let dm = world.get::<DmItem>(item)?.clone();
    if let Some(&(_, state)) = BELT_OVERRIDES
        .iter()
        .find(|(root, _)| is_under(&dm.path, root))
    {
        return Some((BELT_OVERLAYS.to_owned(), state.to_owned()));
    }
    let state = if dm.inside_belt_icon_state.is_empty() {
        let current = world.get::<Appearance>(item).map(|a| a.icon_state);
        match current.and_then(|id| state_name(world, id)) {
            Some(state) => state,
            None => world.get::<DmAtom>(item)?.icon_state.clone(),
        }
    } else {
        dm.inside_belt_icon_state
    };
    let icon = if dm.belt_icon.is_empty() {
        BELT_OVERLAYS.to_owned()
    } else {
        dm.belt_icon
    };
    Some((icon, state))
}

/// `/obj/item/storage/belt/update_overlays` of a belt with `content_overlays`.
fn refresh_belt(world: &mut World, item: Entity) {
    if !world
        .get::<DmItem>(item)
        .is_some_and(|i| shows_contents(&i.path))
    {
        return;
    }
    let contents: Vec<Entity> = world
        .get::<Stored>(item)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    let mut shown = Vec::new();
    for thing in contents {
        let Some((icon, state)) = belt_overlay(world, thing) else {
            continue;
        };
        let id = world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(&icon, &state));
        shown.extend(id.map(Overlay::new));
    }
    replace_overlays(world, item, shown);
}

/// `Entered`/`Exited` (the last item out removes `Stored`), and the first `Appearance` of a
/// mapped box, which arrives after its `PopulateContents`.
fn contents_changed(
    mut commands: Commands,
    filled: Query<Entity, Changed<Stored>>,
    mut emptied: RemovedComponents<Stored>,
    shown: Query<Entity, (Added<Appearance>, With<Storage>)>,
    sprinkled: Query<&StoredIn, Added<crate::food_items::Sprinkled>>,
) {
    let mut moved: Vec<Entity> = filled.iter().collect();
    moved.extend(emptied.read());
    for item in moved {
        commands.queue(move |world: &mut World| entered_or_exited(world, item));
    }
    // A donut sprinkled in its box changes the box's overlay.
    for box_ in &sprinkled {
        let item = box_.0;
        commands.queue(move |world: &mut World| {
            if world.get_entity(item).is_ok() {
                refresh(world, item);
            }
        });
    }
    for item in &shown {
        commands.queue(move |world: &mut World| {
            refresh(world, item);
            refresh_cans(world, item);
            refresh_belt(world, item);
        });
    }
}

/// A closed box opens, the sprite follows the count.
fn entered_or_exited(world: &mut World, item: Entity) {
    if world.get_entity(item).is_err() {
        return;
    }
    refresh_cans(world, item);
    refresh_belt(world, item);
    if !world.entity(item).contains::<DmFancy>() {
        return;
    }
    // The first sight of a mapped box is its `PopulateContents`, not a hand in it.
    let Some(open) = world.get::<FancyOpen>(item).copied() else {
        let start = world
            .get::<DmFancy>(item)
            .is_some_and(|d| d.open_status == 1);
        world.entity_mut(item).insert(FancyOpen(start));
        refresh(world, item);
        return;
    };
    if !open.0 {
        world.entity_mut(item).insert(FancyOpen(true));
    }
    refresh(world, item);
}

/// `/obj/item/storage/fancy/attack_self`. True when `item` is a fancy box.
pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
    let Some(dm) = world.get::<DmFancy>(item).cloned() else {
        return false;
    };
    if dm.open_status != ALWAYS_OPEN {
        let open = world
            .get::<FancyOpen>(item)
            .map_or(dm.open_status == 1, |o| o.0);
        world.entity_mut(item).insert(FancyOpen(!open));
        refresh(world, item);
    }
    // `/obj/item/storage/box/attack_self`: a plain box says why it does not fold.
    let plain_box = dm.base_icon_state.is_empty() && dm.open_status == ALWAYS_OPEN;
    if dm.foldable_result.is_empty() {
        return !plain_box;
    }
    if count(world, item) > 0 {
        if plain_box {
            tell(world, client, Span::Warning, "внутри предметы!");
        }
        return true;
    }
    // Empty: it folds, and the cardboard takes its place in the hands.
    let Some(pos) = crate::explosions::turf_of(world, mob) else {
        return true;
    };
    if let Some(mut inventory) = world.get_mut::<Inventory>(mob) {
        for hand in &mut inventory.hands {
            if *hand == Some(item) {
                *hand = None;
            }
        }
    }
    world.entity_mut(item).despawn();
    if let Some(result) = crate::construction::spawn_stack(world, &dm.foldable_result, pos, 1)
        && let Some(inventory) = world.get::<Inventory>(mob).cloned()
    {
        crate::storage::put_in_hands(world, mob, &inventory, result);
    }
    tell(world, client, Span::Notice, "сложено");
    true
}

fn is_cigarette_pack(world: &World, item: Entity) -> bool {
    world
        .get::<DmItem>(item)
        .is_some_and(|i| is_under(&i.path, CIGARETTES))
        && world.get::<Storage>(item).is_some()
}

/// `/obj/item/storage/proc/quick_remove_item`: the first item under `root` in `pack` goes into
/// the hands, or into the mouth ("рот закрыт!" when it cannot).
fn quick_remove_item(world: &mut World, mob: Entity, pack: Entity, root: &str, to_mouth: bool) {
    let Some(item) = world.get::<Stored>(pack).and_then(|s| {
        s.items().iter().copied().find(|&e| {
            world
                .get::<DmItem>(e)
                .is_some_and(|i| is_under(&i.path, root))
        })
    }) else {
        return;
    };
    let Some(inventory) = world.get::<Inventory>(mob).cloned() else {
        return;
    };
    if !to_mouth {
        crate::storage::put_in_hands(world, mob, &inventory, item);
        return;
    }
    if inventory.slot(InventorySlot::Mask).is_none()
        && crate::inventory::can_equip(world, mob, &inventory, item, InventorySlot::Mask)
    {
        world
            .entity_mut(item)
            .remove::<(StoredIn, TilePos)>()
            .insert(CarriedBy(mob));
        if let Some(mut inventory) = world.get_mut::<Inventory>(mob) {
            *inventory.slot_mut(InventorySlot::Mask) = Some(item);
        }
        return;
    }
    crate::balloon::balloon_alert(world, mob, pack, "рот закрыт!");
}

/// `/obj/item/storage/fancy/cigarettes/attack_hand_secondary`: a cigarette into the hands.
/// True when `pack` is a cigarette pack.
pub fn attack_hand_secondary(world: &mut World, mob: Entity, pack: Entity) -> bool {
    if !is_cigarette_pack(world, pack) || !crate::storage::reachable(world, mob, pack) {
        return false;
    }
    quick_remove_item(world, mob, pack, CIGARETTE, false);
    true
}

/// `/obj/item/storage/fancy/cigarettes/click_alt`: the lighter out, else a cigarette. True when
/// `pack` is a cigarette pack.
pub fn click_alt(world: &mut World, mob: Entity, pack: Entity) -> bool {
    if !is_cigarette_pack(world, pack) || !crate::storage::reachable(world, mob, pack) {
        return false;
    }
    let lighter = world.get::<Stored>(pack).is_some_and(|s| {
        s.items().iter().any(|&e| {
            world
                .get::<DmItem>(e)
                .is_some_and(|i| is_under(&i.path, LIGHTER))
        })
    });
    let root = if lighter { LIGHTER } else { CIGARETTE };
    quick_remove_item(world, mob, pack, root, false);
    true
}

/// `/obj/item/storage/fancy/cigarettes/interact_with_atom` on oneself: a cigarette straight into
/// the mouth.
fn interact_with_self(world: &mut World, mob: Entity, pack: Entity) -> bool {
    if !is_cigarette_pack(world, pack) {
        return false;
    }
    quick_remove_item(world, mob, pack, CIGARETTE, true);
    true
}

/// `/obj/item/storage/fancy/examine`: what is left in an open box.
pub fn examine_lines(world: &World, item: Entity, lines: &mut Vec<(Span, String)>) {
    let Some(dm) = world.get::<DmFancy>(item) else {
        return;
    };
    let open = dm.open_status == ALWAYS_OPEN
        || world
            .get::<FancyOpen>(item)
            .map_or(dm.open_status == 1, |o| o.0);
    if !open || dm.contents_tag.is_empty() {
        return;
    }
    let text = match count(world, item) {
        0 => format!("There are no {}s left.", dm.contents_tag),
        1 => format!("There is one {} left.", dm.contents_tag),
        n => format!("There are {n} {}s left.", dm.contents_tag),
    };
    lines.push((Span::Plain, text));
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::storage::StoredIn;

    fn look() -> Appearance {
        Appearance {
            icon_state: IconStateId(0),
            layer: ss13_shared::Layer(3.0),
            plane: -4,
            color: None,
            pixel_offset: [0, 0],
            rotation: 0,
            mouse_opacity: Default::default(),
            glide: 0,
            overlays: Vec::new(),
            scale: [1.0, 1.0],
            filters: Vec::new(),
            maptext: None,
        }
    }

    #[test]
    fn a_can_ring_shows_how_many_cans_it_holds() {
        let mut app = App::new();
        app.add_systems(Update, contents_changed);
        let states: HashMap<(String, String), IconStateId> = (0..=6)
            .map(|n| {
                (
                    ("s.dmi".to_owned(), format!("canholder{n}")),
                    IconStateId(10 + n),
                )
            })
            .collect();
        app.insert_resource(IconIndex(states));
        let ring = app
            .world_mut()
            .spawn((
                DmItem {
                    path: "/obj/item/storage/cans/sixbeer".into(),
                    ..default()
                },
                DmAtom {
                    icon: "s.dmi".into(),
                    icon_state: "canholder".into(),
                    ..default()
                },
                Storage {
                    max_slots: 6,
                    max_specific_storage: 2,
                    max_total_storage: 12,
                },
                look(),
            ))
            .id();
        let state = |app: &App| app.world().get::<Appearance>(ring).unwrap().icon_state;
        // `Initialize` -> `update_appearance`: an empty ring is `canholder0`.
        app.update();
        assert_eq!(state(&app), IconStateId(10));
        let cans: Vec<Entity> = (0..2)
            .map(|_| app.world_mut().spawn(StoredIn(ring)).id())
            .collect();
        app.update();
        assert_eq!(state(&app), IconStateId(12));
        // The last can out removes `Stored` itself.
        for can in cans {
            app.world_mut().entity_mut(can).despawn();
        }
        app.update();
        assert_eq!(state(&app), IconStateId(10));
    }

    fn index(states: &[&str]) -> IconIndex {
        IconIndex(
            states
                .iter()
                .enumerate()
                .map(|(i, s)| (("b.dmi".to_owned(), (*s).to_owned()), IconStateId(i as u32)))
                .collect(),
        )
    }

    fn fancy_box(world: &mut World, path: &str, base: &str) -> Entity {
        world
            .spawn((
                DmItem {
                    path: path.into(),
                    ..default()
                },
                DmAtom {
                    icon: "b.dmi".into(),
                    ..default()
                },
                DmFancy {
                    base_icon_state: base.into(),
                    has_open_closed_states: true,
                    ..default()
                },
                FancyOpen(true),
                look(),
            ))
            .id()
    }

    fn inside(world: &mut World, pack: Entity, path: &str) -> Entity {
        world
            .spawn((
                DmItem {
                    path: path.into(),
                    ..default()
                },
                StoredIn(pack),
            ))
            .id()
    }

    fn drawn(world: &World, item: Entity) -> Vec<(u32, i16)> {
        world
            .get::<Appearance>(item)
            .unwrap()
            .overlays
            .iter()
            .map(|o| (o.icon_state.0, o.pixel_offset[0]))
            .collect()
    }

    #[test]
    fn an_open_cigarette_pack_draws_what_it_holds() {
        let mut world = World::new();
        world.insert_resource(index(&[
            "cig",
            "cig_open",
            "cigarette_1",
            "cigarette_2",
            "zippo_in_3",
        ]));
        let pack = fancy_box(&mut world, "/obj/item/storage/fancy/cigarettes", "cig");
        inside(&mut world, pack, "/obj/item/cigarette/space_cigarette");
        inside(&mut world, pack, "/obj/item/cigarette/space_cigarette");
        let lighter = inside(&mut world, pack, "/obj/item/lighter");
        refresh(&mut world, pack);
        assert_eq!(drawn(&world, pack), [(1, 0), (2, 0), (3, 0), (4, 0)]);
        // Closed: nothing inside shows; the overlays it drew go away.
        world.entity_mut(pack).insert(FancyOpen(false));
        refresh(&mut world, pack);
        assert!(drawn(&world, pack).is_empty());
        world.entity_mut(pack).insert(FancyOpen(true));
        world.entity_mut(lighter).despawn();
        refresh(&mut world, pack);
        assert_eq!(drawn(&world, pack), [(1, 0), (2, 0), (3, 0)]);
    }

    #[test]
    fn an_open_donut_box_lines_its_donuts_up_under_the_lid() {
        let mut world = World::new();
        world.insert_resource(index(&[
            "donutbox_inner",
            "donut_inbox",
            "donut_pink_inbox",
            "donutbox_top",
        ]));
        let donut_box = fancy_box(&mut world, DONUT_BOX, "donutbox");
        let plain = inside(&mut world, donut_box, "/obj/item/food/donut/plain");
        let jelly = inside(&mut world, donut_box, "/obj/item/food/donut/jelly/berry");
        for (donut, state) in [(plain, "donut"), (jelly, "jelly_pink")] {
            world.entity_mut(donut).insert(DmAtom {
                icon_state: state.into(),
                ..default()
            });
        }
        refresh(&mut world, donut_box);
        assert_eq!(drawn(&world, donut_box), [(1, 0), (2, 4), (3, 0)]);
        assert_eq!(
            world.get::<Appearance>(donut_box).unwrap().icon_state,
            IconStateId(0)
        );
    }

    #[test]
    fn a_tool_belt_draws_its_tools() {
        let mut world = World::new();
        let mut states = index(&["utility"]).0;
        for (i, state) in ["screwdriver", "wrench", "screwdriver_alien"]
            .iter()
            .enumerate()
        {
            states.insert(
                (BELT_OVERLAYS.to_owned(), (*state).to_owned()),
                IconStateId(10 + i as u32),
            );
        }
        // The wrench's own sprite: its belt overlay is named after its current state.
        states.insert(("t.dmi".to_owned(), "wrench".to_owned()), IconStateId(20));
        world.insert_resource(IconIndex(states));
        let belt = fancy_box(&mut world, "/obj/item/storage/belt/utility/full", "");
        world.entity_mut(belt).remove::<DmFancy>();
        let screwdriver = inside(&mut world, belt, "/obj/item/screwdriver");
        world.entity_mut(screwdriver).insert(DmItem {
            path: "/obj/item/screwdriver".into(),
            inside_belt_icon_state: "screwdriver".into(),
            ..default()
        });
        let wrench = inside(&mut world, belt, "/obj/item/wrench");
        let mut wrench_look = look();
        wrench_look.icon_state = IconStateId(20);
        world.entity_mut(wrench).insert(wrench_look);
        inside(&mut world, belt, "/obj/item/screwdriver/abductor");
        refresh_belt(&mut world, belt);
        assert_eq!(drawn(&world, belt), [(10, 0), (11, 0), (12, 0)]);
        // A webbing draws nothing.
        let webbing = fancy_box(&mut world, "/obj/item/storage/belt/security/webbing", "");
        inside(&mut world, webbing, "/obj/item/wrench");
        refresh_belt(&mut world, webbing);
        assert!(drawn(&world, webbing).is_empty());
    }
}
