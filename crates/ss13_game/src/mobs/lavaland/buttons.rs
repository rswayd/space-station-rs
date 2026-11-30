//! A player's lavaland mob uses its abilities through action buttons (tg `grant_actions_by_list`
//! of its `mob_cooldown` actions, which are `click_to_activate`): a button arms its ability, and
//! the next click (on anything the player sees, at any distance: `click_intercept`) uses it on
//! what was clicked. Pressing the armed button again disarms it.
//!
//! - Goliath `Unleash Tentacles` (7 tiles), legion `Launch Legion`, hivelord `Spawn Brood`,
//!   brimdemon `Brimstone Blast` (it turns to the click first, `face_atom`), lobstrosity
//!   `Lobster Rush`, bileworm `Spew Bile`, `Resurface` and `Devour`. A player's bileworm
//!   resurfaces whenever it is off cooldown (its AI waits until it is scared or the target is
//!   close) and devours any knocked-out living thing it clicks on a misc floor.
//! - An ability whose tg `Activate` returns nothing (skulls, brood, spew, resurface, devour)
//!   stays armed after a use; the others (tentacles, beam, rush) disarm (`InterceptClickOn`'s
//!   `unset_after_click` runs only on a true return). A use sets the click cooldown
//!   (`CLICK_CD_CLICK_ABILITY`).
//! - A player goliath's far click digs its tentacles there too (`goliath/RangedAttack`).
//! - The bileworm's `Adjust Vision` cycles off, low, medium and high (low at first). Every
//!   player's mining mob sees the dark with its colour cutoffs (25, 15, 35); the bileworm's level
//!   is blended over them (`blend_cutoff_colors`).

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use ss13_mapload::fidelity::IconIndex;
use ss13_shared::{Dir, Facing, TilePos};
use ss13_tgui::server::{OpenUi, UiActed, UiSystems};

use crate::actions::{ActionButton, ActionButtons, ActionButtonsUi, set_buttons};
use crate::click::{ClickIntercept, InterceptedClick, RangedClick};
use crate::combat::NextMove;
use crate::health::Stat;
use crate::hud::{FullscreenHudData, FullscreenHudUi};
use crate::server::PlayerMob;

use super::MiningMob;
use super::abilities::{self, Brimbeam, BroodLauncher, Rush, Spew, Tentacles, now};
use super::bileworm::{self, Bileworm};

const BACKGROUNDS_DMI: &str = "icons/mob/actions/backgrounds.dmi";
const MONSTERS_DMI: &str = "icons/mob/simple/lavaland/lavaland_monsters.dmi";
/// `/datum/action/cooldown/mob_cooldown`'s own button.
const ITEMS_DMI: &str = "icons/mob/actions/actions_items.dmi";
const ANIMAL_DMI: &str = "icons/mob/actions/actions_animal.dmi";
/// `CLICK_CD_CLICK_ABILITY` (6 deciseconds).
const CLICK_CD_CLICK_ABILITY: f64 = 0.6;
const VISION_ID: &str = "bileworm_vision";
/// `/mob/living/basic/mining` `lighting_cutoff_red/green/blue`.
const MINING_CUTOFFS: [f32; 3] = [25.0, 15.0, 35.0];
/// `adjust_vision/bileworm`: off, `low_light_cutoff`, `medium_light_cutoff`,
/// `high_light_cutoff`.
const WORM_CUTOFFS: [[f32; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [18.0, 12.0, 0.0],
    [30.0, 20.0, 5.0],
    [45.0, 30.0, 10.0],
];
/// `adjust_vision/Grant`: `VISION_ACTION_LIGHT_LOW`.
const WORM_VISION_START: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ability {
    Tentacles,
    Skulls,
    Brood,
    Beam,
    Rush,
    Spew,
    Resurface,
    Devour,
}

impl Ability {
    const ALL: [Self; 8] = [
        Self::Tentacles,
        Self::Skulls,
        Self::Brood,
        Self::Beam,
        Self::Rush,
        Self::Spew,
        Self::Resurface,
        Self::Devour,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::Tentacles => "goliath_tentacles",
            Self::Skulls => "skull_launcher",
            Self::Brood => "hivelord_spawn",
            Self::Beam => "brimbeam",
            Self::Rush => "lobster_rush",
            Self::Spew => "bileworm_spew",
            Self::Resurface => "resurface",
            Self::Devour => "devour",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Tentacles => "Unleash Tentacles",
            Self::Skulls => "Launch Legion",
            Self::Brood => "Spawn Brood",
            Self::Beam => "Brimstone Blast",
            Self::Rush => "Lobster Rush",
            Self::Spew => "Spew Bile",
            Self::Resurface => "Resurface",
            Self::Devour => "Devour",
        }
    }

    /// `button_icon`, `button_icon_state`, and whether it sits on `bg_demon` (else
    /// `bg_default`).
    fn icon(self) -> (&'static str, &'static str, bool) {
        match self {
            Self::Tentacles => (MONSTERS_DMI, "goliath_tentacle_wiggle", true),
            Self::Skulls => (MONSTERS_DMI, "legion_head", true),
            Self::Brood => (MONSTERS_DMI, "hivelord_brood", true),
            Self::Beam => (MONSTERS_DMI, "brimdemon_firing", true),
            Self::Rush | Self::Spew | Self::Resurface | Self::Devour => {
                (ITEMS_DMI, "sniper_zoom", false)
            }
        }
    }

    /// tg `Activate` returns true, so `InterceptClickOn` unsets the click ability.
    fn disarms(self) -> bool {
        matches!(self, Self::Tentacles | Self::Beam | Self::Rush)
    }

    fn of(self, world: &World, mob: Entity) -> bool {
        let launcher = world.get::<BroodLauncher>(mob).map(|l| l.hivelord);
        match self {
            Self::Tentacles => world.get::<Tentacles>(mob).is_some(),
            Self::Skulls => launcher == Some(false),
            Self::Brood => launcher == Some(true),
            Self::Beam => world.get::<Brimbeam>(mob).is_some(),
            Self::Rush => world.get::<Rush>(mob).is_some(),
            Self::Spew => world.get::<Spew>(mob).is_some(),
            Self::Resurface | Self::Devour => world.get::<Bileworm>(mob).is_some(),
        }
    }

    /// When it is ready again; `None` while it runs or is locked (tg `StartCooldown(INFINITY)`
    /// or `360 SECONDS` until it ends).
    fn ready_at(self, world: &World, mob: Entity, now: f64) -> Option<f64> {
        // The `*_ready` checks at the cooldown's own end only ask whether it is idle.
        let idle = |ready: fn(&World, Entity, f64) -> bool, at: f64| {
            ready(world, mob, at.max(now)).then_some(at)
        };
        let at = match self {
            Self::Tentacles => world.get::<Tentacles>(mob).map(|t| t.ready_at),
            Self::Skulls | Self::Brood => world.get::<BroodLauncher>(mob).map(|l| l.ready_at),
            Self::Beam => world
                .get::<Brimbeam>(mob)
                .and_then(|b| idle(abilities::beam_ready, b.ready_at)),
            Self::Rush => world
                .get::<Rush>(mob)
                .and_then(|r| idle(abilities::rush_ready, r.ready_at)),
            Self::Spew => world
                .get::<Spew>(mob)
                .and_then(|s| idle(abilities::spew_ready, s.ready_at)),
            Self::Resurface | Self::Devour => world
                .get::<Bileworm>(mob)
                .filter(|_| !bileworm::channeling(world, mob))
                .map(|b| {
                    if self == Self::Resurface {
                        b.resurface_ready
                    } else {
                        b.devour_ready
                    }
                }),
        };
        at.filter(|t| t.is_finite())
    }

    /// `Activate(target)`: true when it went off.
    fn activate(self, world: &mut World, mob: Entity, target: Entity, at: TilePos) -> bool {
        match self {
            Self::Tentacles => abilities::unleash_tentacles(world, mob, target),
            Self::Skulls | Self::Brood => abilities::launch_brood(world, mob, target),
            Self::Beam => {
                let facing = world.get::<Facing>(mob).map_or(Dir::South, |f| f.0);
                let dir = world
                    .get::<TilePos>(mob)
                    .and_then(|&from| face_dir(from, at))
                    .unwrap_or(facing);
                abilities::start_beam(world, mob, dir)
            }
            Self::Rush => abilities::start_rush(world, mob, target),
            Self::Spew => abilities::start_spew(world, mob, target),
            Self::Resurface => bileworm::resurface(world, mob, target),
            Self::Devour => bileworm::player_devour(world, mob, target),
        }
    }
}

/// The armed ability (tg `click_intercept`).
#[derive(Component, Clone, Copy, Debug)]
struct Aiming(Ability);

/// A player's bileworm's `adjust_vision` level: 0 off to 3 high.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WormVision(pub u8);

/// The lavaland mobs that have buttons.
type Armed = Or<(
    With<Tentacles>,
    With<BroodLauncher>,
    With<Brimbeam>,
    With<Rush>,
    With<Spew>,
)>;

pub(super) fn build(app: &mut App) {
    app.add_systems(
        Update,
        (
            logins,
            (sync_buttons, sync_vision).after(crate::health::HealthSystems),
            trigger_buttons.in_set(UiSystems::Handle),
            (aimed_clicks, goliath_ranged).after(crate::click::ResolveClicks),
        ),
    );
}

/// A new player in the mob: the bileworm's vision starts low; windows the mob already has open
/// for the new client.
fn logins(
    new: Query<
        (
            Entity,
            &PlayerMob,
            Has<ActionButtons>,
            Has<FullscreenHudData>,
        ),
        (Added<PlayerMob>, With<MiningMob>),
    >,
    worms: Query<(), With<Bileworm>>,
    mut open: MessageWriter<OpenUi>,
    mut commands: Commands,
) {
    for (mob, player, buttons, hud) in &new {
        if worms.contains(mob) {
            commands
                .entity(mob)
                .insert_if_new(WormVision(WORM_VISION_START));
        }
        if buttons {
            open.write(OpenUi::new::<ActionButtonsUi>(player.client, mob, mob, ""));
        }
        if hud {
            open.write(OpenUi::new::<FullscreenHudUi>(player.client, mob, mob, ""));
        }
    }
}

/// `AB_CHECK_CONSCIOUS | AB_CHECK_INCAPACITATED`.
fn usable(world: &World, mob: Entity) -> bool {
    world.get::<Stat>(mob) == Some(&Stat::Conscious)
        && !crate::status_effects::incapacitation(world, mob).incapacitated
}

/// tg `face_atom`: the cardinal of the larger offset (east or west on a tie); none on the
/// mob's own tile.
fn face_dir(from: TilePos, to: TilePos) -> Option<Dir> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    match (dx, dy) {
        (0, 0) => None,
        _ if dx.abs() < dy.abs() => Some(if dy > 0 { Dir::North } else { Dir::South }),
        _ => Some(if dx > 0 { Dir::East } else { Dir::West }),
    }
}

/// tg `blend_cutoff_colors`: both lighten, as screens.
fn blend(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| (1.0 - (1.0 - a[i] / 100.0) * (1.0 - b[i] / 100.0)) * 100.0)
}

/// The mob's buttons as tg draws them: cooldowns, the armed one highlighted; other modules'
/// buttons are kept.
// Cost: per tick, per player in a lavaland mob (a handful): a few component reads and a
// compare; the HUD is sent only on a change.
fn sync_buttons(world: &mut World) {
    let mobs: Vec<Entity> = world
        .query_filtered::<Entity, (With<PlayerMob>, Armed)>()
        .iter(world)
        .collect();
    for mob in mobs {
        refresh(world, mob);
    }
}

fn refresh(world: &mut World, mob: Entity) {
    let now = now(world);
    let ours: Vec<&str> = Ability::ALL
        .iter()
        .map(|a| a.id())
        .chain([VISION_ID])
        .collect();
    let mut buttons: Vec<(ActionButton, f64)> = world
        .get::<ActionButtons>(mob)
        .map(|b| {
            b.0.iter()
                .filter(|(button, _)| !ours.contains(&button.id.as_str()))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let icon = |dmi: &str, state: &str| {
        world
            .get_resource::<IconIndex>()
            .and_then(|i| i.get(dmi, state))
    };
    let usable = usable(world, mob);
    let aiming = world.get::<Aiming>(mob).map(|a| a.0);
    let button = |id: &str, name: &str, (dmi, state, demon): (&str, &str, bool)| {
        let bg = if demon { "bg_demon" } else { "bg_default" };
        ActionButton {
            id: id.to_owned(),
            name: name.to_owned(),
            icon: icon(dmi, state),
            background: icon(BACKGROUNDS_DMI, bg),
            border: icon(BACKGROUNDS_DMI, &format!("{bg}_border")),
            available: usable,
            cooldown: 0.0,
            active: false,
            maptext: None,
        }
    };
    for ability in Ability::ALL {
        if !ability.of(world, mob) {
            continue;
        }
        let ready = ability.ready_at(world, mob, now);
        let mut b = button(ability.id(), ability.name(), ability.icon());
        b.available &= ready.is_some();
        b.active = aiming == Some(ability);
        buttons.push((b, ready.unwrap_or(0.0)));
    }
    if world.get::<WormVision>(mob).is_some() {
        let mut b = button(
            VISION_ID,
            "Adjust Vision",
            (ANIMAL_DMI, "adjust_vision", false),
        );
        // `adjust_vision` has no `check_flags`.
        b.available = true;
        buttons.push((b, 0.0));
    }
    set_buttons(world, mob, buttons);
}

/// What a player's mining mob sees in the dark (tg `update_sight` with its
/// `lighting_cutoff_*` and the bileworm's `on_update_sight`).
// Cost: per tick, per player in a mining mob: two component reads and a compare.
fn sync_vision(world: &mut World) {
    let mobs: Vec<(Entity, Entity)> = world
        .query_filtered::<(Entity, &PlayerMob), With<MiningMob>>()
        .iter(world)
        .map(|(e, p)| (e, p.client))
        .collect();
    for (mob, client) in mobs {
        let data = if world.get::<Stat>(mob) == Some(&Stat::Dead) {
            FullscreenHudData::default()
        } else {
            let level = world.get::<WormVision>(mob).map_or(0, |v| v.0);
            let cutoffs = blend(MINING_CUTOFFS, WORM_CUTOFFS[usize::from(level.min(3))]);
            FullscreenHudData {
                cutoff: cutoffs.map(|c| c / 100.0),
                ..default()
            }
        };
        let mut entity = world.entity_mut(mob);
        let changed = match entity.get_mut::<FullscreenHudData>() {
            Some(mut old) => old.set_if_neq(data),
            None => {
                entity.insert(data);
                true
            }
        };
        if changed {
            world.write_message(OpenUi::new::<FullscreenHudUi>(client, mob, mob, ""));
        }
    }
}

/// tg `Trigger`: an available button arms its ability (or disarms it when armed); the vision
/// button steps to the next level.
fn trigger_buttons(world: &mut World, mut acts: Local<MessageCursor<UiActed<ActionButtonsUi>>>) {
    let pending: Vec<(Entity, Entity, Entity, String)> = acts
        .read(world.resource::<Messages<UiActed<ActionButtonsUi>>>())
        .map(|a| (a.client, a.actor, a.source, a.act.clone()))
        .collect();
    for (client, mob, source, id) in pending {
        if mob != source || world.get::<PlayerMob>(mob).map(|p| p.client) != Some(client) {
            continue;
        }
        if id == VISION_ID {
            if let Some(mut v) = world.get_mut::<WormVision>(mob) {
                v.0 = (v.0 + 1) % WORM_CUTOFFS.len() as u8;
            }
            continue;
        }
        let Some(ability) = Ability::ALL.into_iter().find(|a| a.id() == id) else {
            continue;
        };
        let now = now(world);
        if !ability.of(world, mob)
            || !usable(world, mob)
            || ability.ready_at(world, mob, now).is_none_or(|t| now < t)
        {
            continue;
        }
        if world.get::<Aiming>(mob).map(|a| a.0) == Some(ability) {
            disarm(world, mob);
        } else {
            world
                .entity_mut(mob)
                .insert((Aiming(ability), ClickIntercept));
        }
    }
}

fn disarm(world: &mut World, mob: Entity) {
    world.entity_mut(mob).remove::<(Aiming, ClickIntercept)>();
}

/// `InterceptClickOn`: the armed ability on what was clicked, checked again now.
fn aimed_clicks(world: &mut World, mut clicks: Local<MessageCursor<InterceptedClick>>) {
    let pending: Vec<InterceptedClick> = clicks
        .read(world.resource::<Messages<InterceptedClick>>())
        .copied()
        .filter(|c| world.get::<Aiming>(c.mob).is_some())
        .collect();
    for click in pending {
        let Some(Aiming(ability)) = world.get::<Aiming>(click.mob).copied() else {
            continue;
        };
        if !ability.of(world, click.mob) {
            disarm(world, click.mob);
            continue;
        }
        if !usable(world, click.mob)
            || !ability.activate(world, click.mob, click.target, click.target_pos)
        {
            continue;
        }
        if ability.disarms() {
            disarm(world, click.mob);
        }
        let next = now(world) + CLICK_CD_CLICK_ABILITY;
        world.entity_mut(click.mob).insert(NextMove(next));
    }
}

/// `goliath/RangedAttack`: a player goliath's far click digs its tentacles there
/// (`tentacles.Trigger(target)`, in range and off cooldown).
fn goliath_ranged(world: &mut World, mut clicks: Local<MessageCursor<RangedClick>>) {
    let pending: Vec<RangedClick> = clicks
        .read(world.resource::<Messages<RangedClick>>())
        .copied()
        .filter(|c| !c.modifiers.right && world.get::<Tentacles>(c.mob).is_some())
        .collect();
    for click in pending {
        if world.get::<PlayerMob>(click.mob).map(|p| p.client) != Some(click.client)
            || !usable(world, click.mob)
        {
            continue;
        }
        abilities::unleash_tentacles(world, click.mob, click.target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_dir_follows_the_larger_offset() {
        let at = TilePos::new(5, 5, 1);
        assert_eq!(face_dir(at, at), None);
        assert_eq!(face_dir(at, TilePos::new(6, 9, 1)), Some(Dir::North));
        assert_eq!(face_dir(at, TilePos::new(4, 1, 1)), Some(Dir::South));
        assert_eq!(face_dir(at, TilePos::new(8, 7, 1)), Some(Dir::East));
        // A tie goes sideways.
        assert_eq!(face_dir(at, TilePos::new(2, 2, 1)), Some(Dir::West));
    }

    #[test]
    fn worm_vision_blends_over_the_mining_cutoffs() {
        let off = blend(MINING_CUTOFFS, WORM_CUTOFFS[0]);
        assert!((0..3).all(|i| (off[i] - MINING_CUTOFFS[i]).abs() < 1e-3));
        let low = blend(MINING_CUTOFFS, WORM_CUTOFFS[1]);
        // 1 - 0.75 × 0.82 = 0.385; 1 - 0.85 × 0.88 = 0.252.
        assert!((low[0] - 38.5).abs() < 1e-3 && (low[1] - 25.2).abs() < 1e-3);
        assert!((low[2] - 35.0).abs() < 1e-3);
    }

    #[test]
    fn only_the_tentacles_beam_and_rush_disarm() {
        let disarming: Vec<Ability> = Ability::ALL.into_iter().filter(|a| a.disarms()).collect();
        assert_eq!(
            disarming,
            [Ability::Tentacles, Ability::Beam, Ability::Rush]
        );
    }

    #[test]
    fn a_bileworm_has_its_three_buttons() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let worm = world.spawn_empty().id();
        super::super::abilities::attach(&mut world, worm, super::super::BILEWORM);
        super::super::bileworm::attach(&mut world, worm, super::super::BILEWORM);
        let mine: Vec<Ability> = Ability::ALL
            .into_iter()
            .filter(|a| a.of(&world, worm))
            .collect();
        assert_eq!(mine, [Ability::Spew, Ability::Resurface, Ability::Devour]);
        // The spew is locked until the first resurface.
        assert_eq!(Ability::Spew.ready_at(&world, worm, 0.0), None);
        assert_eq!(Ability::Resurface.ready_at(&world, worm, 0.0), Some(0.0));
    }
}
