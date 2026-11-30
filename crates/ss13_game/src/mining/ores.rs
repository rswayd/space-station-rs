//! Ore stacks' own behaviour (server), after tg `/obj/item/stack/ore` (`ores_coins.dm`),
//! bluespace crystals (`stacks/bscrystal.dm`), `/datum/component/storm_hating` and the ore
//! container (`code/game/objects/structures/ore_containers.dm`). Digging, the welder, the
//! satchel and the ore box: [`super::rocks`].
//!
//! - A new ore stack lies scattered on its tile (`pixel_x` `rand(-8, 8)`, `pixel_y`
//!   `rand(-8, 0)`; a bluespace crystal `rand(-5, 5)` instead) and shows one more chunk per unit
//!   up to 10 (`update_overlays`: each a copy of its sprite `rand(-8, 8)` pixels off, kept as
//!   the amount goes up, the newest dropped as it goes down).
//! - Fire (`fire_act`): an ore with a `refined_type` melts away, leaving
//!   `floor(rand(0, 100) / 100 × amount × sheets per unit)` sheets of it when that is over one.
//! - Sand (`/obj/item/stack/ore/glass`): any explosion blows it away; thrown into a human who
//!   does not catch it, it gets in the eyes (12 s blur, 15 stamina, 5 s confusion) and is gone,
//!   unless eye protection blocks it; on the ground of an area an ash, snow or void storm
//!   starts or ends in, it fades out over 2 s and is gone after 3 s (`storm_hating`).
//! - Plasma ore cannot be smelted with a welder.
//! - A thrown bluespace crystal not caught fizzles out on what it hits (or where it lands):
//!   sparks, the portal sound, a living target blinks away (`blink_mob`), one crystal used. A
//!   bluespace polycrystal in the other hand, clicked with the empty hand, breaks a refined
//!   crystal off into it.
//! - Ore containers (`/obj/structure/ore_container`: the raptor and gutlunch troughs, the mook
//!   village's material stand) take ore by hand out of combat mode; an empty hand opens the
//!   `OreContainer` window, whose `withdraw` puts a stack on the user's tile. A trough comes
//!   apart into 5 planks.
// shortcut: the troughs' and the material stand's ore overlays need a scaled overlay
// (`Overlay::scale`, a contract change); the animals eating from them are theirs.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::ecs::system::SystemParamItem;
use bevy::prelude::*;
use ss13_mapload::{Areas, DmItem, DmName, DmObj, DmOre};
use ss13_shared::animation::{Animation, AnimationStep, TransformAnimation};
use ss13_shared::chat::{ChatChannel, Span};
use ss13_shared::{Appearance, Overlay, TilePos};
use ss13_tgui::interfaces::vending::ProductIcon;
use ss13_tgui::server::{AppTguiExt, OpenUi, ServerUi, UiActed, UiParams, UiReject, UiSystems};

use super::{ORE_REFERENCE, OreContainerData, OreContainerEntry, OreContainerUi, WITHDRAW};
use crate::combat::CombatRng;
use crate::health::Health;
use crate::inventory::CarriedBy;
use crate::obj_damage::is_under;
use crate::sound::{PlaySound, playsound};
use crate::storage::{Stored, StoredIn, put_inside, take_out};
use crate::tools::{Stack, now, stack_amount, tell, use_stack};
use crate::weather::{ActiveWeather, Stage, WeatherKind};

pub const SAND: &str = "/obj/item/stack/ore/glass";
pub const PLASMA_ORE: &str = "/obj/item/stack/ore/plasma";
const BLUESPACE_CRYSTAL: &str = "/obj/item/stack/ore/bluespace_crystal";
const POLYCRYSTAL: &str = "/obj/item/stack/sheet/bluespace_crystal";
/// `/obj/item/stack/sheet/bluespace_crystal::crystal_type`.
pub const REFINED_CRYSTAL: &str = "/obj/item/stack/ore/bluespace_crystal/refined";
pub const ORE_CONTAINER: &str = "/obj/structure/ore_container";
const FOOD_TROUGH: &str = "/obj/structure/ore_container/food_trough";
const WOOD: &str = "/obj/item/stack/sheet/mineral/wood";
/// `ORESTACK_OVERLAYS_MAX`.
const OVERLAYS_MAX: u32 = 10;
/// `storm_hating`'s `fade_into_nothing(life_time = 3 SECONDS, fade_time = 2 SECONDS)`.
const STORM_LIFE_SECS: f64 = 3.0;
const STORM_FADE_SECS: f64 = 2.0;
/// `/datum/component/storm_hating::stormy_weather` (exact types: the signal names the type).
const STORMY: [WeatherKind; 3] = [
    WeatherKind::AshStorm,
    WeatherKind::SnowStorm,
    WeatherKind::VoidStorm,
];

/// `stack_overlays`: the offsets of the extra chunks drawn.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct OreChunks(pub Vec<[i16; 2]>);

/// `fade_into_nothing`: the fade starts at the first time, the thing is gone at the second.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Fading {
    pub fade_at: f64,
    pub gone_at: f64,
    started: bool,
}

/// The stormy weathers seen past their telegraph: kind, levels and impacted areas (kept for
/// the `ENDED` signal, when the weather is gone).
#[derive(Resource, Default)]
struct StormsSeen(Vec<(WeatherKind, Vec<u16>, std::collections::HashSet<Entity>)>);

pub(super) struct OresPlugin;

impl Plugin for OresPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StormsSeen>()
            .register_ui::<OreContainerUi>()
            .add_systems(
                Update,
                (
                    scatter_new_ore,
                    chunk_overlays,
                    storm_events.run_if(resource_exists::<ActiveWeather>),
                    fade_out.run_if(any_with_component::<Fading>),
                    container_acts.in_set(UiSystems::Handle),
                ),
            );
    }
}

fn item_path(world: &World, e: Entity) -> Option<&str> {
    world.get::<DmItem>(e).map(|i| i.path.as_str())
}

fn is_sand(world: &World, e: Entity) -> bool {
    world.get::<DmOre>(e).is_some() && item_path(world, e).is_some_and(|p| is_under(p, SAND))
}

/// DM `rand(low, high)`.
fn rand_i16(rng: &mut CombatRng, low: i16, high: i16) -> i16 {
    low + rng.range(0, (high - low) as u32) as i16
}

/// `/obj/item/stack/ore/Initialize` (and `bluespace_crystal/Initialize`): the random pixel
/// offset. Cost: per new ore stack.
fn scatter_new_ore(
    new: Query<(Entity, &DmItem), Added<DmOre>>,
    mut looks: Query<&mut Appearance>,
    rng: Option<ResMut<CombatRng>>,
) {
    let Some(mut rng) = rng else {
        return;
    };
    for (ore, item) in &new {
        let Ok(mut look) = looks.get_mut(ore) else {
            continue;
        };
        let x = rand_i16(&mut rng, 0, 16) - 8;
        let y = rand_i16(&mut rng, 0, 8) - 8;
        // `bluespace_crystal/Initialize` sets its own after the ore's.
        look.pixel_offset = if is_under(&item.path, BLUESPACE_CRYSTAL) {
            [rand_i16(&mut rng, -5, 5), rand_i16(&mut rng, -5, 5)]
        } else {
            [x, y]
        };
    }
}

/// `/obj/item/stack/ore/update_overlays` of every ore stack whose amount changed. Cost: only
/// the changed stacks.
fn chunk_overlays(changed: Query<Entity, (Changed<Stack>, With<DmOre>)>, mut commands: Commands) {
    for ore in &changed {
        commands.queue(move |world: &mut World| refresh_chunks(world, ore));
    }
}

fn refresh_chunks(world: &mut World, ore: Entity) {
    let Some(amount) = world.get::<Stack>(ore).map(|s| s.amount) else {
        return;
    };
    let Some(base) = world.get::<Appearance>(ore).map(|a| a.icon_state) else {
        return;
    };
    let mut chunks = world.get::<OreChunks>(ore).cloned().unwrap_or_default();
    let wanted = amount.min(OVERLAYS_MAX).saturating_sub(1) as usize;
    if chunks.0.len() == wanted && world.get::<OreChunks>(ore).is_some() {
        return;
    }
    chunks.0.truncate(wanted);
    if chunks.0.len() < wanted
        && let Some(mut rng) = world.get_resource_mut::<CombatRng>()
    {
        while chunks.0.len() < wanted {
            let offset = [rand_i16(&mut rng, -8, 8), rand_i16(&mut rng, -8, 8)];
            chunks.0.push(offset);
        }
    }
    if let Some(mut look) = world.get_mut::<Appearance>(ore) {
        look.overlays.retain(|o| o.icon_state != base);
        look.overlays.extend(chunks.0.iter().map(|&offset| {
            let mut chunk = Overlay::new(base);
            chunk.pixel_offset = offset;
            chunk
        }));
    }
    world.entity_mut(ore).insert(chunks);
}

/// The sheets one unit of `ore` makes (`values_sum(mats_per_unit) / SHEET_MATERIAL_AMOUNT`).
/// Sand is not a silo material: a sheet per unit, as tg's `/datum/material/sand`.
pub fn sheets_per_unit(world: &World, ore: Entity) -> f64 {
    let path = item_path(world, ore).unwrap_or_default();
    let units: f64 = world
        .get_resource::<crate::science::techweb::ResearchDb>()
        .and_then(|db| db.stacks.get(path))
        .map_or(0.0, |m| m.iter().map(|(_, n)| n).sum());
    if units > 0.0 {
        units / ss13_mapload::research::SHEET_MATERIAL_AMOUNT
    } else {
        1.0
    }
}

/// `/obj/item/stack/ore/fire_act`: an ore with a `refined_type` melts, maybe into sheets. True
/// when `thing` was one.
pub fn fire_act(world: &mut World, thing: Entity) -> bool {
    let Some(refined) = world
        .get::<DmOre>(thing)
        .map(|o| o.refined_type.clone())
        .filter(|r| !r.is_empty())
    else {
        return false;
    };
    let probability = world
        .get_resource_mut::<CombatRng>()
        .map_or(0.0, |mut rng| f64::from(rng.range(0, 100)) / 100.0);
    let burned = probability * f64::from(stack_amount(world, thing));
    let refined_amount = (burned * sheets_per_unit(world, thing)).floor() as u32;
    if refined_amount > 1
        && let Some(pos) = crate::explosions::turf_of(world, thing)
    {
        crate::construction::spawn_stack(world, &refined, pos, refined_amount);
    }
    world.despawn(thing);
    true
}

/// `/obj/item/stack/ore/glass/ex_act`: sand is blown away by any explosion.
pub fn sand_ex_act(world: &mut World, item: Entity) -> bool {
    if !is_sand(world, item) {
        return false;
    }
    world.despawn(item);
    true
}

/// `/obj/item/stack/ore/plasma/welder_act`. True when `ore` is plasma ore (refused).
pub fn plasma_refuses_welder(world: &mut World, client: Entity, ore: Entity) -> bool {
    if !item_path(world, ore).is_some_and(|p| is_under(p, PLASMA_ORE)) {
        return false;
    }
    let name = crate::examine::name_of(world, ore);
    tell(
        world,
        client,
        Span::Warning,
        format!(
            "Не удаётся достичь достаточно высокой температуры, чтобы как следует расплавить {name}!"
        ),
    );
    true
}

/// `throw_impact` of sand and bluespace crystals that were not caught, on what they hit
/// (`None`: where they landed). True when the item is gone.
pub fn thrown(world: &mut World, item: Entity, hit: Option<Entity>) -> bool {
    if world.get_entity(item).is_err() || world.get::<CarriedBy>(item).is_some() {
        return false;
    }
    if is_sand(world, item) {
        return hit.is_some_and(|mob| sand_in_eyes(world, item, mob));
    }
    let Some(path) = item_path(world, item)
        .filter(|p| is_under(p, BLUESPACE_CRYSTAL))
        .map(str::to_owned)
    else {
        return false;
    };
    let Some(here) = crate::explosions::turf_of(world, item) else {
        return false;
    };
    let at = hit
        .and_then(|h| crate::explosions::turf_of(world, h))
        .unwrap_or(here);
    let thing = crate::examine::name_of(world, item);
    let chat = crate::pull::visible_message(
        world,
        here,
        ChatChannel::Local,
        (Span::Notice, format!("{thing} шипит и исчезает при ударе!")),
        &[],
    );
    for message in chat {
        world.write_message(message);
    }
    crate::emp::do_sparks(world, at);
    let mut sound = PlaySound::new(here, crate::sheets::SFX_PORTAL_ENTER, 50.0, true);
    sound.extrarange = crate::sound::SHORT_RANGE_SOUND_EXTRARANGE;
    playsound(world, sound);
    if let Some(living) = hit.filter(|&h| world.get::<Health>(h).is_some()) {
        crate::sheets::blink_mob(world, living, &path);
    }
    use_stack(world, item, 1);
    world.get_entity(item).is_err()
}

/// `/obj/item/stack/ore/glass/throw_impact` on a human. True when the sand is gone.
fn sand_in_eyes(world: &mut World, sand: Entity, mob: Entity) -> bool {
    if world.get::<crate::human::HumanLook>(mob).is_none() {
        return false;
    }
    let Some(&at) = world.get::<TilePos>(mob) else {
        return false;
    };
    let victim = crate::examine::name_of(world, mob);
    if crate::clothing::cover::eyes_covered(world, mob).is_some() {
        let chat = crate::pull::visible_message(
            world,
            at,
            ChatChannel::Combat,
            (
                Span::Danger,
                format!("Защита глаз {victim} блокирует песок!"),
            ),
            &[(
                mob,
                Span::Warning,
                "Ваша защита глаз блокирует песок!".to_owned(),
            )],
        );
        for message in chat {
            world.write_message(message);
        }
        return false;
    }
    crate::vision::adjust_eye_blur(world, mob, 12.0);
    crate::status_effects::adjust_stamina(world, mob, 15.0);
    crate::status_effects::adjust_timed(
        world,
        mob,
        crate::status_effects::Timed::Confusion,
        5.0,
        None,
    );
    let thing = ss13_shared::capitalize(&crate::examine::name_of(world, sand));
    crate::tools::tell_mob(
        world,
        mob,
        Span::BoldWarning,
        format!("{thing} попадает вам в глаза! Боль, как же жжёт!"),
    );
    world.despawn(sand);
    true
}

/// `/obj/item/stack/sheet/bluespace_crystal/attack_hand` from the other hand: a refined
/// crystal breaks off into the empty active hand. True when `poly` is a polycrystal.
pub fn break_off_crystal(
    world: &mut World,
    client: Entity,
    mob: Entity,
    poly: Entity,
    hand: usize,
) -> bool {
    if !item_path(world, poly).is_some_and(|p| is_under(p, POLYCRYSTAL))
        || world.get::<Stack>(poly).is_none()
    {
        return false;
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return false;
    };
    let Some(crystal) = crate::construction::spawn_detached(world, REFINED_CRYSTAL) else {
        return false;
    };
    world.entity_mut(crystal).insert(Stack { amount: 1 });
    take_out(world, crystal, pos);
    crate::inventory::pick_up(world, mob, crystal, hand);
    use_stack(world, poly, 1);
    let text = if world.get_entity(poly).is_err() {
        "Вы отламываете последний кристалл."
    } else {
        "Вы отламываете кристалл."
    };
    tell(world, client, Span::Notice, text);
    true
}

/// `storm_hating/on_storm_event`: the `COMSIG_WEATHER_BEGAN_IN_AREA` (main stage) and
/// `COMSIG_WEATHER_ENDED_IN_AREA` of the stormy weathers. Cost: per tick, the running weathers
/// (usually none); per storm start or end, one pass over the ore lying on tiles.
fn storm_events(world: &mut World) {
    let mut events: Vec<(Vec<u16>, std::collections::HashSet<Entity>)> = Vec::new();
    world.resource_scope(|world, mut seen: Mut<StormsSeen>| {
        let active = world.resource::<ActiveWeather>();
        let running = |kind: WeatherKind, levels: &Vec<u16>| {
            active
                .0
                .iter()
                .any(|w| w.kind == kind && w.stage != Stage::Telegraph && &w.levels == levels)
        };
        let mut i = 0;
        while i < seen.0.len() {
            if running(seen.0[i].0, &seen.0[i].1) {
                i += 1;
            } else {
                let (_, levels, areas) = seen.0.remove(i);
                events.push((levels, areas));
            }
        }
        for w in &active.0 {
            if !STORMY.contains(&w.kind) || w.stage == Stage::Telegraph {
                continue;
            }
            if !seen.0.iter().any(|s| s.0 == w.kind && s.1 == w.levels) {
                seen.0.push((w.kind, w.levels.clone(), w.areas.clone()));
                events.push((w.levels.clone(), w.areas.clone()));
            }
        }
    });
    for (levels, areas) in events {
        storm_hits(world, &levels, &areas);
    }
}

/// Every sand pile on the ground of `areas` starts fading out.
pub fn storm_hits(world: &mut World, levels: &[u16], areas: &std::collections::HashSet<Entity>) {
    let t = now(world);
    let mut q =
        world.query_filtered::<(Entity, &DmItem, &TilePos), (With<DmOre>, Without<Fading>)>();
    let candidates: Vec<(Entity, TilePos)> = q
        .iter(world)
        .filter(|(_, i, p)| is_under(&i.path, SAND) && levels.contains(&p.z))
        .map(|(e, _, p)| (e, *p))
        .collect();
    for (sand, pos) in candidates {
        let inside = world
            .get_resource::<Areas>()
            .and_then(|a| a.area_at(pos))
            .is_some_and(|a| areas.contains(&a));
        if inside {
            world.entity_mut(sand).insert(Fading {
                fade_at: t + STORM_LIFE_SECS - STORM_FADE_SECS,
                gone_at: t + STORM_LIFE_SECS,
                started: false,
            });
        }
    }
}

/// `fade_into_nothing`: the alpha animation, then gone.
fn fade_out(world: &mut World) {
    let t = now(world);
    let mut q = world.query::<(Entity, &Fading)>();
    let due: Vec<(Entity, Fading)> = q
        .iter(world)
        .filter(|(_, f)| t >= f.fade_at)
        .map(|(e, f)| (e, *f))
        .collect();
    for (e, fading) in due {
        if t >= fading.gone_at {
            world.despawn(e);
            continue;
        }
        if fading.started {
            continue;
        }
        if let Some(mut f) = world.get_mut::<Fading>(e) {
            f.started = true;
        }
        let fade = AnimationStep {
            alpha: Some(0),
            ..AnimationStep::rest((STORM_FADE_SECS * 10.0) as f32)
        };
        crate::animation::play(
            world,
            e,
            Animation::Transform(TransformAnimation {
                steps: vec![fade],
                loops: 1,
            }),
        );
    }
}

fn is_container(world: &World, e: Entity) -> bool {
    world
        .get::<DmObj>(e)
        .is_some_and(|o| is_under(&o.path, ORE_CONTAINER))
}

/// `/obj/structure/ore_container/item_interaction`: ore goes in, out of combat mode. True when
/// handled.
pub fn container_interaction(world: &mut World, mob: Entity, held: Entity, target: Entity) -> bool {
    if !is_container(world, target)
        || world.get::<DmOre>(held).is_none()
        || world
            .get::<crate::combat::CombatMode>(mob)
            .is_some_and(|c| c.0)
    {
        return false;
    }
    put_inside(world, held, target);
    true
}

/// `/obj/structure/ore_container/ui_interact` from an empty hand. True when handled.
pub fn container_interact(world: &mut World, client: Entity, mob: Entity, target: Entity) -> bool {
    if !is_container(world, target) {
        return false;
    }
    let name = world
        .get::<DmName>(target)
        .map(|n| crate::vending::plain_name(&n.name).to_owned())
        .unwrap_or_default();
    world.write_message(OpenUi::new::<OreContainerUi>(client, mob, target, name));
    true
}

/// `food_trough/atom_deconstruct`: 5 planks. True when `obj` is a trough.
pub fn deconstruct(world: &mut World, obj: &DmObj, pos: TilePos) -> bool {
    if !is_under(&obj.path, FOOD_TROUGH) {
        return false;
    }
    crate::construction::spawn_stack(world, WOOD, pos, 5);
    true
}

type ContainerUser = (
    Query<'static, 'static, &'static DmName>,
    Query<'static, 'static, &'static Stack>,
    Query<'static, 'static, &'static Appearance, With<DmOre>>,
);

impl ServerUi for OreContainerUi {
    type Source = Option<&'static Stored>;
    type UserParam = ContainerUser;
    type Act = u64;

    fn static_data(_: Option<&Stored>) {}

    fn data(
        stored: Option<&Stored>,
        _: Entity,
        (names, stacks, ores): &SystemParamItem<'_, '_, ContainerUser>,
    ) -> OreContainerData {
        let ores = stored
            .map(Stored::items)
            .unwrap_or_default()
            .iter()
            .filter_map(|&item| {
                let look = ores.get(item).ok()?;
                Some(OreContainerEntry {
                    id: item.to_bits().to_string(),
                    name: names.get(item).map(|n| n.name.clone()).unwrap_or_default(),
                    amount: stacks.get(item).map_or(1, |s| s.amount),
                    icon: Some(ProductIcon {
                        icon_state: look.icon_state,
                        color: look.color,
                    }),
                })
            })
            .collect();
        OreContainerData { ores }
    }

    fn parse_act(action: &str, params: &UiParams) -> Result<u64, UiReject> {
        match action {
            WITHDRAW => params
                .get(ORE_REFERENCE)
                .and_then(|r| r.parse::<u64>().ok())
                .ok_or_else(|| UiReject::BadParams(format!("{ORE_REFERENCE}: expected an ore"))),
            _ => Err(UiReject::UnknownAction),
        }
    }
}

/// `ui_act` `withdraw`: the stack onto the (living) user's tile.
fn container_acts(world: &mut World, mut acts: Local<MessageCursor<UiActed<OreContainerUi>>>) {
    let acts: Vec<(Entity, Entity, u64)> = acts
        .read(world.resource::<Messages<UiActed<OreContainerUi>>>())
        .map(|a| (a.source, a.actor, a.act))
        .collect();
    for (container, user, reference) in acts {
        withdraw(world, container, user, reference);
    }
}

/// `withdraw`: the stored stack `reference` names onto `user`'s tile.
pub fn withdraw(world: &mut World, container: Entity, user: Entity, reference: u64) {
    if world.get::<Health>(user).is_none() {
        return;
    }
    let Some(pos) = crate::explosions::turf_of(world, user) else {
        return;
    };
    let item = world
        .get::<Stored>(container)
        .and_then(|s| s.items().iter().copied().find(|e| e.to_bits() == reference));
    if let Some(item) = item
        && world.get::<StoredIn>(item).map(|s| s.0) == Some(container)
    {
        take_out(world, item, pos);
    }
}
