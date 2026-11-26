//! The monkey recycler (server): tg `/obj/machinery/monkey_recycler`
//! (`food_and_drinks/machinery/monkeyrecycler.dm`).
//!
//! - A monkey dragged onto it (`mouse_drop_receive`) while unconscious, in crit or dead and not
//!   buckled is gone into it: `active_power_usage`, `stored_matter += cube_production`, the
//!   juicer sound and the new total told to the stuffer.
//! - An empty hand on a powered recycler (`interact`) with at least one monkey's worth of matter
//!   makes `floor(stored_matter)` monkey cubes on its tile, with the hiss.
//! - `RefreshParts`: `cube_production = 0.1 × (servo tiers + matter bin tiers)`, 0.2 to 0.8;
//!   the xenobiology console recycles at this rate too (`crate::science::xenobio_console`).
//! - A multitool keeps it in its buffer; a crowbar on a closed, unpowered recycler pries it
//!   open (`default_pry_open`, closed at once: nothing is kept inside); open, the crowbar takes
//!   it apart (`crate::machine_frame`). The panel shows as `grinder_open`.
// shortcut: tg's shaking `animate` is reset by a zero-delay timer in the same tick, so nothing
// is drawn for it here either.

use bevy::prelude::*;
use ss13_mapload::{DmAtom, DmPower, IconIndex};
use ss13_reagents::is_under;
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, Overlay, TilePos};

use crate::chem::name_of;
use crate::construction::PanelOpen;
use crate::health::Stat;
use crate::stock_parts::PartKind;
use crate::tools::{Actor, ToolKind, tell};

pub const RECYCLER: &str = "/obj/machinery/monkey_recycler";
const MONKEY_CUBE: &str = "/obj/item/food/monkeycube";
const JUICER: &str = "sound/machines/juicer.ogg";
const HISS: &str = "sound/machines/hiss.ogg";

/// `stored_matter`: monkeys' worth of matter.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct MonkeyRecycler {
    pub stored_matter: f32,
}

pub struct MonkeyRecyclerPlugin;

impl Plugin for MonkeyRecyclerPlugin {
    fn build(&self, app: &mut App) {
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // `interact`: the cubes out.
        app.add_click_handler(ClickPhase::EmptyHand, 804, |w, c| {
            !c.modifiers.right && crate::monkey_recycler::interact(w, c.client, c.target)
        });
        // `multitool_act`, `crowbar_act` (`default_pry_open`), before `machine_frame`.
        app.add_click_handler(ClickPhase::HeldOnTarget, 1594, |w, c| {
            c.held
                .is_some_and(|h| crate::monkey_recycler::tool_act(w, c.client, c.mob, h, c.target))
        });
        app.add_systems(Update, refresh_looks);
    }
}

fn is_recycler(world: &World, e: Entity) -> bool {
    world
        .get::<DmPower>(e)
        .is_some_and(|p| is_under(&p.path, RECYCLER))
}

/// `RefreshParts`: `cube_production`.
pub fn cube_production(world: &World, e: Entity) -> f32 {
    let r = crate::stock_parts::ratings(world, e);
    (r.sum(PartKind::Servo) + r.sum(PartKind::MatterBin)) as f32 * 0.1
}

fn stored(world: &World, e: Entity) -> f32 {
    world
        .get::<MonkeyRecycler>(e)
        .map_or(0.0, |r| r.stored_matter)
}

fn set_stored(world: &mut World, e: Entity, matter: f32) {
    // Tenths, as the matter is only ever added in tenths (DM floats print them exactly).
    let stored_matter = (matter * 10.0).round() / 10.0;
    world.entity_mut(e).insert(MonkeyRecycler { stored_matter });
}

fn play(world: &mut World, e: Entity, sound: &str) {
    if let Some(&pos) = world.get::<TilePos>(e) {
        crate::sound::playsound(world, crate::sound::PlaySound::new(pos, sound, 50.0, true));
    }
}

/// `mouse_drop_receive` -> `stuff_monkey_in`. True when `over` is a recycler and `dragged` a
/// monkey (refused or not).
pub fn mouse_drop_receive(world: &mut World, actor: Actor, over: Entity, dragged: Entity) -> bool {
    if !is_recycler(world, over) || !crate::science::xenobio_console::is_monkey(world, dragged) {
        return false;
    }
    let client = actor.client;
    // `IS_UNCONSCIOUS_OR_CRIT`.
    let down = world
        .get::<Stat>(dragged)
        .is_some_and(|s| *s != Stat::Conscious)
        || crate::status_effects::knocked_out(world, dragged);
    if !down {
        tell(
            world,
            client,
            Span::Warning,
            "Обезьяна слишком сильно сопротивляется, чтобы поместить её в утилизатор.",
        );
        return true;
    }
    if world
        .get::<crate::medical::surgery::Buckled>(dragged)
        .is_some()
        || world.get::<crate::vehicles::Rider>(dragged).is_some()
        || world.get::<crate::bots::mule::Riding>(dragged).is_some()
    {
        tell(
            world,
            client,
            Span::Warning,
            "Тело обезьяны к чему-то пристегнуто.",
        );
        return true;
    }
    // `qdel(target)`: the monkey and what it carries; its player becomes a ghost.
    crate::health::ghostize_gone(world, dragged);
    let carried = crate::health::carried_items(world, dragged);
    crate::health::despawn_all(world, carried);
    world.despawn(dragged);
    tell(
        world,
        client,
        Span::Notice,
        "Вы засовываете обезьяну в машину.",
    );
    play(world, over, JUICER);
    let watts = world
        .get::<DmPower>(over)
        .map_or(0.0, |p| p.active_power_usage);
    crate::kitchen::machine_use_energy(world, over, watts);
    let matter = stored(world, over) + cube_production(world, over);
    set_stored(world, over, matter);
    let total = crate::chem::dm_num(stored(world, over));
    tell(
        world,
        client,
        Span::Notice,
        format!("Теперь машина имеет материалов для обезьян: {total}."),
    );
    true
}

/// `interact`: the cubes, when powered (`can_interact`). True when it was a recycler.
pub fn interact(world: &mut World, client: Entity, e: Entity) -> bool {
    if !is_recycler(world, e) {
        return false;
    }
    if world.get::<crate::power::Unpowered>(e).is_some() {
        return true;
    }
    let matter = stored(world, e);
    if matter < 1.0 {
        tell(
            world,
            client,
            Span::Danger,
            format!(
                "Чтобы изготовить кубик обезьяны, машине требуется материал стоимостью не менее \
                 1 обезьяны. В настоящее время у нее есть {}.",
                crate::chem::dm_num(matter)
            ),
        );
        return true;
    }
    tell(
        world,
        client,
        Span::Notice,
        "Машина громко шипит, сжимая измельченное обезьянье мясо. Через мгновение она выдает \
         совершенно новый обезьяний кубик.",
    );
    play(world, e, HISS);
    if let Some(&pos) = world.get::<TilePos>(e) {
        for _ in 0..matter.floor() as u32 {
            crate::construction::spawn_obj(world, MONKEY_CUBE, pos);
        }
    }
    set_stored(world, e, matter - matter.floor());
    let left = crate::chem::dm_num(stored(world, e));
    tell(
        world,
        client,
        Span::Notice,
        format!(
            "На дисплее машины мигает сообщение о том, что материалов осталось на {left} обезьян."
        ),
    );
    true
}

/// `multitool_act` and the crowbar's `default_pry_open` on a closed, unpowered recycler. True
/// when the click was theirs.
pub fn tool_act(world: &mut World, _client: Entity, mob: Entity, held: Entity, e: Entity) -> bool {
    if !is_recycler(world, e)
        || world
            .get::<crate::combat::CombatMode>(mob)
            .is_some_and(|c| c.0)
    {
        return false;
    }
    match crate::tools::tool_of(world, held).map(|t| t.0) {
        Some(ToolKind::Multitool) => {
            crate::tools::set_multitool_buffer(world, held, e);
            crate::balloon::balloon_alert(world, mob, e, "сохранено в буфер multitool");
            true
        }
        // `can_crowbar_pry_open`: `!state_open && !panel_open && !is_operational`.
        Some(ToolKind::Crowbar)
            if !crate::machine_frame::panel_open(world, e)
                && world.get::<crate::power::Unpowered>(e).is_some() =>
        {
            play(world, e, "sound/items/tools/crowbar.ogg");
            let (who, name) = (
                ss13_chat::capitalize(&name_of(world, mob)),
                name_of(world, e),
            );
            crate::chem::visible(
                world,
                mob,
                &format!("Вы вскрываете {name}."),
                &format!("{who} вскрывает {name}."),
                Span::Notice,
            );
            true
        }
        _ => false,
    }
}

/// `examine`: the status display, in range.
pub fn examine_lines(world: &World, e: Entity, lines: &mut Vec<(Span, String)>) {
    if !is_recycler(world, e) {
        return;
    }
    let production = cube_production(world, e);
    let word = if production == 1.0 {
        "кубик"
    } else {
        // DM `declension_ru` on a fraction: never 1, 2-4 only for whole 2-4.
        crate::science::experiments::declension_ru(
            if production.fract() == 0.0 {
                production as u32
            } else {
                0
            },
            "кубик",
            "кубика",
            "кубиков",
        )
    };
    lines.push((
        Span::Notice,
        format!(
            "На дисплее состояния отображается: Производит {} {word} за каждую вставленную \
             обезьяну.",
            crate::chem::dm_num(production)
        ),
    ));
}

/// `update_icon_state` (the open panel) and the `grinder_monkey` overlay of `Initialize`.
// Cost: only recyclers whose panel changed or that just appeared (one or two a map).
fn refresh_looks(
    world: &mut World,
    changed: &mut QueryState<Entity, (With<DmPower>, Or<(Changed<PanelOpen>, Added<DmPower>)>)>,
) {
    let found: Vec<Entity> = changed
        .iter(world)
        .filter(|&e| is_recycler(world, e))
        .collect();
    for e in found {
        let open = crate::machine_frame::panel_open(world, e);
        let icon = |world: &World, state: &str| {
            world
                .get::<DmAtom>(e)
                .zip(world.get_resource::<IconIndex>())
                .and_then(|(atom, icons)| icons.get(&atom.icon, state))
        };
        let base = icon(world, if open { "grinder_open" } else { "grinder" });
        let overlays: Vec<Overlay> = icon(world, "grinder_monkey")
            .map(Overlay::new)
            .into_iter()
            .collect();
        let Some(mut look) = world.get_mut::<Appearance>(e) else {
            continue;
        };
        if let Some(id) = base
            && look.icon_state != id
        {
            look.icon_state = id;
        }
        if look.overlays != overlays {
            look.overlays = overlays;
        }
    }
}
