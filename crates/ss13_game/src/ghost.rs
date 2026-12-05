//! Ghosts (server), after tg `/mob/dead/observer` and `/client/Move`.
//!
//! A dead mob keeps its client until the player tries to move: then, as tg's `client/Move` calls
//! `ghostize()`, the client gets a ghost at the body. The ghost:
//! - is drawn as `icons/mob/simple/mob.dmi` `ghost` on `GHOST_PLANE`;
//! - has `INVISIBILITY_OBSERVER` and its client `SEE_INVISIBLE_OBSERVER`, so only ghosts are
//!   replicated it (living clients never learn it exists) and ghosts see each other;
//! - sees through walls (tg observer `sight`: `SEE_TURFS | SEE_MOBS | SEE_OBJS`), while a living
//!   mob's client gets only what BYOND `view()` shows it;
//! - moves one tile per tick in any direction, through walls (`abstract_move`), within the map;
//! - has no hands, no health and no clicks (it is not a living mob).
//!
//! A living player leaves its body through the escape menu's "Ghost" (tg `/mob/living/verb/ghost`,
//! [`ghost_verb`]): in crit it succumbs first; a dead mob ghosts as above, a living one only after
//! confirming, and that ghost can never re-enter ([`abandon_body`]: tg `ghostize(FALSE)`).
//! Revival attempts tell the body's ghost ([`notify_revival`]) with a link back in.
//!
//! The body stays where it died, without a client. A client that disconnects as a ghost loses the
//! ghost; its body stays. The windows the body had open close (tg `SStgui.on_logout`): a ghost
//! works none of its body's windows or buttons; back in the body, its HUD windows reopen.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::IconIndex;
use ss13_net::chat::server::SendChat;
use ss13_net::server::{ControlledEntity, Invisibility, Networked, SeeInvisible, Sight, Viewer};
use ss13_net::sound::server::SendSound;
use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
use ss13_shared::protocol::SoundEvent;
use ss13_shared::protocol::TICK_DURATION;
use ss13_shared::ui::UiStatus;
use ss13_shared::{Appearance, Dir, Facing, IconStateId, Layer, Overlay, TilePos};
use ss13_tgui::prompt::{Ask, PromptAnswer, PromptAnswered, PromptKind, PromptSystems, ask_world};
use ss13_tgui::server::{OpenUi, UiSystems, UiWindow};
use ss13_world::{SpatialIndex, WorldSystems};

use crate::examine::{ChatLinkClicked, ChatLinkSystems, chat_link};
use crate::health::Stat;
use crate::hud::{
    AlertHudData, AlertHudUi, HealthHudData, HealthHudUi, HudData, HungerHudData, HungerHudUi,
};
use crate::server::{MoveQueue, PlayerMob, Players};

/// `INVISIBILITY_OBSERVER` and `SEE_INVISIBLE_OBSERVER`.
pub const INVISIBILITY_OBSERVER: u8 = 60;
pub const SEE_INVISIBLE_OBSERVER: u8 = 60;
/// tg `GLOB.observer_default_invisibility`: what new ghosts get (the wizard's "G-G-G-Ghosts!"
/// sets 0, `crate::events::wizard_extra`). Absent: [`INVISIBILITY_OBSERVER`].
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverInvisibility(pub u8);

/// `GHOST_PLANE`.
pub const GHOST_PLANE: i16 = 5;
/// `/mob/dead/observer` `icon`, `icon_state`; `MOB_LAYER` (inherited).
pub const GHOST_ICON: (&str, &str) = ("icons/mob/simple/mob.dmi", "ghost");
const MOB_LAYER: f32 = 4.0;

/// On a ghost entity.
#[derive(Component, Clone, Copy, Debug)]
pub struct Ghost {
    /// The body it left; `None` for an observer from the lobby (tg `started_as_observer`).
    pub body: Option<Entity>,
}

/// On a ghost: it follows `target` onto its tile (tg `/datum/component/orbiter`; `ManualFollow`).
/// Its own step ends it (`crate::ghost_verbs`).
// shortcut: the ghost stands on the target's tile instead of circling it (tg's orbit animation);
// add the circling when the client animates offsets.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Orbiting {
    pub target: Entity,
}

/// On a ghost: its client sees `target`'s HUD (tg `do_observe` / `observetarget`). Always comes
/// with [`Orbiting`] the same target, as tg's orbit menu `auto_observe`, so the view follows it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observing {
    pub target: Entity,
}

/// The client's dead mob asked to move: it becomes a ghost (tg `ghostize`).
#[derive(Message, Clone, Copy, Debug)]
pub struct Ghostize {
    pub client: Entity,
}

/// One step of a ghost, already taken from its client's queue.
#[derive(Message, Clone, Copy, Debug)]
pub struct GhostStep {
    pub ghost: Entity,
    pub dir: Dir,
}

pub struct GhostServerPlugin;

impl Plugin for GhostServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Ghostize>()
            .add_message::<GhostStep>()
            .add_systems(
                Update,
                (ghostize, move_ghosts)
                    .chain()
                    .in_set(WorldSystems::Movement),
            )
            .add_systems(Update, close_foreign_windows.in_set(UiSystems::StatusHook))
            .add_systems(
                Update,
                ghost_confirmations
                    .in_set(UiSystems::Handle)
                    .after(PromptSystems::Answer)
                    .run_if(resource_exists::<Messages<PromptAnswered>>),
            )
            .add_systems(Update, reenter_links.after(ChatLinkSystems));
    }
}

fn ghostize(world: &mut World, mut requests: Local<MessageCursor<Ghostize>>) {
    let clients: Vec<Entity> = requests
        .read(world.resource::<Messages<Ghostize>>())
        .map(|g| g.client)
        .collect();
    for client in clients {
        ghostize_client(world, client);
    }
}

/// tg `ghostize(can_reenter_corpse = TRUE)`: the client's mob (dead, or alive for an admin
/// ghost) keeps its place without a client and the client gets a ghost at it. `None` when the
/// client controls no body (already a ghost, in the lobby).
pub fn ghostize_client(world: &mut World, client: Entity) -> Option<Entity> {
    let body = world.resource::<Players>().mob(client)?;
    let entity = world.get_entity(body).ok()?;
    // Checked again here: the request may be stale (already a ghost, another body).
    if entity.contains::<Ghost>() || entity.get::<PlayerMob>().map(|p| p.client) != Some(client) {
        return None;
    }
    let (Some(&pos), Some(queue)) = (entity.get::<TilePos>(), entity.get::<MoveQueue>()) else {
        return None;
    };
    let queue = queue.continued();
    let facing = entity.get::<Facing>().copied().unwrap_or_default();
    let name = entity
        .get::<Name>()
        .cloned()
        .unwrap_or_else(|| Name::new("призрак"));
    let ghost = spawn_ghost(world, client, Some(body), pos, facing, name, queue);
    // The body has no client any more: its HUD windows close with these.
    world
        .entity_mut(body)
        .remove::<(PlayerMob, MoveQueue, HudData, HealthHudData)>();
    info!("client {client} ghosted from {body} at {pos:?} as {ghost}");
    Some(ghost)
}

/// tg `notify_revival` default message and sound.
pub const REVIVAL_MESSAGE: &str =
    "Кто-то пытается оживить вас. Вернитесь в свой труп, если хотите оживления!";
pub const REVIVAL_SOUND: &str = "sound/effects/genetics.ogg";
/// The chat link of [`notify_revival`] (tg `?src=ghost;reenter=1`).
const REENTER_TOPIC: &str = "ghost:reenter";

/// The confirmation of a living mob's "Ghost" (tg `tgui_alert` "Confirm Ghost Observe").
#[derive(Component, Clone, Copy, Debug)]
struct GhostConfirm {
    mob: Entity,
}

/// tg `/mob/living/verb/ghost` of `client`'s mob: a mob in crit succumbs; a dead one ghosts and
/// may come back; a living one is asked first and its ghost never may. False when the client's
/// mob is no living mob (a ghost, the lobby, a silicon eye without `Stat`).
pub fn ghost_verb(world: &mut World, client: Entity) -> bool {
    let Some(mob) = world.resource::<Players>().mob(client) else {
        return false;
    };
    if world.get::<Ghost>(mob).is_some() {
        return false;
    }
    let Some(&stat) = world.get::<Stat>(mob) else {
        return false;
    };
    if stat != Stat::Conscious && stat != Stat::Dead {
        crate::death::succumb(world, mob, false);
    }
    if world.get::<Stat>(mob) == Some(&Stat::Dead) {
        return ghostize_client(world, client).is_some();
    }
    let prompt = ask_world(
        world,
        Ask::new(
            client,
            mob,
            "Confirm Ghost Observe",
            "Are you sure you want to ghost? You won't be able to re-enter your body!",
            PromptKind::Alert {
                buttons: vec!["Ghost".to_owned(), "Stay in Body".to_owned()],
                autofocus: true,
            },
        ),
    );
    world.entity_mut(prompt).insert(GhostConfirm { mob });
    true
}

/// "Ghost" pressed: the client still controls that mob (checked again, the prompt may be old).
fn ghost_confirmations(world: &mut World, mut cursor: Local<MessageCursor<PromptAnswered>>) {
    let answers: Vec<(Entity, Entity, Option<PromptAnswer>)> = cursor
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.answer.clone()))
        .collect();
    for (prompt, client, answer) in answers {
        let Some(confirm) = world.get::<GhostConfirm>(prompt).copied() else {
            continue;
        };
        if answer == Some(PromptAnswer::Button(0))
            && world.resource::<Players>().mob(client) == Some(confirm.mob)
        {
            abandon_body(world, client);
        }
    }
}

/// tg `ghostify_color`: brighter and a little greyer, still coloured (HSL in BYOND's 0..100).
pub fn ghostify_color(rgb: [u8; 3]) -> [u8; 3] {
    use crate::events::aurora_caelus::{hsl_to_rgb, rgb_to_hsl};
    let (h, s, l) = rgb_to_hsl(rgb);
    let (s, l) = (s * 100.0, l * 100.0);
    let mut sat = s - 15.0;
    if sat < 30.0 {
        sat = s.min(30.0);
    }
    let mut lum = l + 15.0;
    if lum > 80.0 {
        lum = l.max(80.0);
    }
    hsl_to_rgb(h, sat / 100.0, lum / 100.0)
}

/// tg observer `update_icon` of the `ghost` form with `GHOST_ACCS_FULL`: the facial hair, then
/// the hair of `look` at alpha 200 in [`ghostify_color`]s, when its species has hair
/// (`HEAD_HAIR`).
// shortcut: no `ghost_form`, `ghost_accs` or `ghost_others` preferences: the form is BYOND
// members only (`unlock_content`, which the port has no notion of); the other two need a
// preferences page.
pub fn ghost_hair(world: &World, look: &crate::human::HumanLook) -> Vec<Overlay> {
    if !look.species.def().limbs.hair {
        return Vec::new();
    }
    let Some(icons) = world.get_resource::<IconIndex>() else {
        return Vec::new();
    };
    [
        (&look.facial_hair_style, look.facial_hair_color),
        (&look.hair_style, look.hair_color),
    ]
    .into_iter()
    .filter_map(|(style, color)| {
        let id = icons.get(crate::human::HAIR_DMI, style.as_deref()?)?;
        let [r, g, b] = ghostify_color(color);
        Some(Overlay {
            color: Some([r, g, b, 200]),
            ..Overlay::new(id)
        })
    })
    .collect()
}

/// tg `set_ghost_appearance`: the hair of the client's character preferences. False without
/// them.
pub fn set_ghost_appearance(world: &mut World, ghost: Entity) -> bool {
    let Some(client) = world.get::<PlayerMob>(ghost).map(|p| p.client) else {
        return false;
    };
    let Some(prefs) = world.get::<crate::human::AppearancePrefs>(client).copied() else {
        return false;
    };
    let overlays = ghost_hair(world, &prefs.body());
    let Some(mut appearance) = world.get_mut::<Appearance>(ghost) else {
        return false;
    };
    appearance.overlays = overlays;
    true
}

/// tg `ghostize(can_reenter_corpse = FALSE)`: the ghost keeps no tie to the body (its mind is
/// `null`), so nothing brings it back; its time of death is now.
pub fn abandon_body(world: &mut World, client: Entity) -> Option<Entity> {
    let ghost = ghostize_client(world, client)?;
    let now = world.resource::<Time>().elapsed_secs_f64();
    world.get_mut::<Ghost>(ghost)?.body = None;
    if let Some(mut settings) = world.get_mut::<crate::ghost_verbs::GhostSettings>(ghost) {
        settings.died_at = now;
    }
    Some(ghost)
}

/// tg `notify_revival(message)` -> `send_revival_notification`: the ghost that left `body` (not a
/// DNR one) is told, gets a link back in and hears [`REVIVAL_SOUND`]. Returns that ghost.
// shortcut: no `/atom/movable/screen/alert/revival` (a ghost has no alert HUD of its own; the
// chat link does its click) and no window flash; add them with the ghost's own alerts.
pub fn notify_revival(world: &mut World, body: Entity, message: &str) -> Option<Entity> {
    let ghost = crate::medical::brainmob::ghost_of(world, body)?;
    let client = world.get::<PlayerMob>(ghost)?.client;
    let link = chat_link(world, client, REENTER_TOPIC);
    for segment in [
        ChatSegment::new(Span::GhostAlert, message),
        ChatSegment::new(Span::Link(link), "(Нажмите, чтобы вернуться в тело)"),
    ] {
        world.write_message(SendChat {
            clients: vec![client],
            message: ChatMessage {
                channel: ChatChannel::System,
                segments: vec![segment],
            },
        });
    }
    if world.contains_resource::<Messages<SendSound>>() {
        world.write_message(SendSound {
            client,
            sound: SoundEvent {
                file: REVIVAL_SOUND.into(),
                volume: 100.0,
                speed: 1.0,
                offset: None,
            },
        });
    }
    Some(ghost)
}

/// tg observer `Topic(reenter)`: the link re-enters the corpse, checked as the verb.
fn reenter_links(world: &mut World, mut cursor: Local<MessageCursor<ChatLinkClicked>>) {
    let Some(messages) = world.get_resource::<Messages<ChatLinkClicked>>() else {
        return;
    };
    let clients: Vec<Entity> = cursor
        .read(messages)
        .filter(|c| c.topic == REENTER_TOPIC)
        .map(|c| c.client)
        .collect();
    for client in clients {
        let Some(ghost) = world.resource::<Players>().mob(client) else {
            continue;
        };
        if world.get::<Ghost>(ghost).is_some() {
            crate::ghost_verbs::reenter_corpse(world, ghost);
        }
    }
}

/// A ghost for `client` at `pos`, which the client now controls and sees through (its view box
/// moves there, it sees other ghosts).
pub(crate) fn spawn_ghost(
    world: &mut World,
    client: Entity,
    body: Option<Entity>,
    pos: TilePos,
    facing: Facing,
    name: Name,
    queue: MoveQueue,
) -> Entity {
    let icon = world
        .get_resource::<IconIndex>()
        .and_then(|icons| icons.get(GHOST_ICON.0, GHOST_ICON.1));
    if icon.is_none() {
        warn!("no {GHOST_ICON:?} icon state; the ghost is drawn as a missing state");
    }
    let invisibility = world
        .get_resource::<ObserverInvisibility>()
        .map_or(INVISIBILITY_OBSERVER, |i| i.0);
    // tg observer `Initialize`: the hair of a human body.
    let overlays = body
        .and_then(|b| world.get::<crate::human::HumanLook>(b))
        .map(|look| ghost_hair(world, look))
        .unwrap_or_default();
    let ghost = world
        .spawn((
            Ghost { body },
            pos,
            facing,
            Appearance {
                icon_state: icon.unwrap_or(IconStateId(u32::MAX)),
                layer: Layer(MOB_LAYER),
                plane: GHOST_PLANE,
                color: None,
                pixel_offset: [0, 0],
                rotation: 0,
                mouse_opacity: Default::default(),
                glide: 0,
                overlays,
                scale: [1.0, 1.0],
                filters: Vec::new(),
                maptext: None,
            },
            Invisibility(invisibility),
            Networked,
            PlayerMob { client },
            queue,
            name,
            HealthHudData {
                health: None,
                combat_mode: false,
                move_delay: TICK_DURATION.as_secs_f32(),
                phasing: true,
                ..default()
            },
        ))
        .id();
    world.entity_mut(client).insert((
        ControlledEntity(ghost),
        SeeInvisible(SEE_INVISIBLE_OBSERVER),
        // tg observer `sight`: through walls.
        Sight::XRAY,
        Viewer::new(pos),
    ));
    world.resource_mut::<Players>().set_mob(client, ghost);
    world.write_message(OpenUi::new::<HealthHudUi>(client, ghost, ghost, ""));
    ghost
}

/// tg `grab_ghost` -> `reenter_corpse`: the ghost that left `body` goes back into it (its
/// client controls and sees through the body again). Nothing when nobody ghosted from it.
pub fn return_to_body(world: &mut World, body: Entity) {
    let Some((ghost, client)) = world
        .query::<(Entity, &Ghost, &PlayerMob)>()
        .iter(world)
        .find(|(_, g, _)| g.body == Some(body))
        .map(|(e, _, p)| (e, p.client))
    else {
        return;
    };
    let Some(&pos) = world.get::<TilePos>(body) else {
        return;
    };
    if world.get_entity(client).is_err() {
        return;
    }
    let queue = world
        .get::<MoveQueue>(ghost)
        .map(MoveQueue::continued)
        .unwrap_or_default();
    world.entity_mut(body).insert((
        PlayerMob { client },
        queue,
        HudData::default(),
        HealthHudData::default(),
    ));
    if let Some(mut inventory) = world.get_mut::<crate::inventory::Inventory>(body) {
        inventory.set_changed();
    }
    world
        .entity_mut(client)
        .remove::<(SeeInvisible, Sight)>()
        .insert((ControlledEntity(body), Viewer::new(pos)));
    world.resource_mut::<Players>().set_mob(client, body);
    world.despawn(ghost);
    reopen_body_huds(world, client, body);
    info!("client {client} re-entered {body}");
}

/// tgui `on_logout` / `on_transfer`: a window whose actor is no longer the client's mob (the body
/// it ghosted from) closes. Lobby windows act as the client itself. An observer keeps the HUD
/// windows of the mob it observes (`crate::ghost_verbs`), which it sees but cannot work.
// Cost: one pass over the open windows per tick, like tgui's default status.
fn close_foreign_windows(
    mut windows: Query<&mut UiWindow>,
    players: Res<Players>,
    observing: Query<&Observing>,
) {
    for mut window in &mut windows {
        let mob = players.mob(window.client);
        if window.actor == window.client || mob == Some(window.actor) {
            continue;
        }
        let observed = mob
            .and_then(|m| observing.get(m).ok())
            .is_some_and(|o| o.target == window.actor);
        window.cap_status(if observed {
            UiStatus::Update
        } else {
            UiStatus::Close
        });
    }
}

/// The body's HUD windows that closed with the ghostize and do not reopen by themselves (opened
/// once, or only when their data changes); the inventory is marked changed above and the health
/// HUD follows its data.
pub(crate) fn reopen_body_huds(world: &mut World, client: Entity, body: Entity) {
    let Ok(e) = world.get_entity(body) else {
        return;
    };
    let mut open = Vec::new();
    if e.contains::<crate::actions::ActionButtons>() {
        open.push(OpenUi::new::<crate::actions::ActionButtonsUi>(
            client, body, body, "",
        ));
    }
    if e.contains::<crate::antag::AntagHudData>() {
        open.push(OpenUi::new::<crate::antag::AntagHudUi>(
            client, body, body, "",
        ));
    }
    if e.contains::<crate::antag::vampire::VampireHudData>() {
        open.push(OpenUi::new::<crate::antag::vampire::VampireHudUi>(
            client, body, body, "",
        ));
    }
    if e.contains::<crate::antag::changeling::ChangelingHudData>() {
        open.push(OpenUi::new::<crate::antag::changeling::ChangelingHudUi>(
            client, body, body, "",
        ));
    }
    if e.contains::<crate::records::DataHudData>() {
        open.push(OpenUi::new::<crate::records::DataHudUi>(
            client, body, body, "",
        ));
    }
    if e.contains::<AlertHudData>() {
        open.push(OpenUi::new::<AlertHudUi>(client, body, body, ""));
    }
    if e.contains::<HungerHudData>() {
        open.push(OpenUi::new::<HungerHudUi>(client, body, body, ""));
    }
    if e.contains::<crate::hud::MoodHudData>() {
        open.push(OpenUi::new::<crate::hud::MoodHudUi>(client, body, body, ""));
    }
    if e.contains::<crate::hud::FullscreenHudData>() {
        open.push(OpenUi::new::<crate::hud::FullscreenHudUi>(
            client, body, body, "",
        ));
    }
    for message in open {
        world.write_message(message);
    }
}

/// tg `/mob/dead/observer/Move` -> `abstract_move`: straight to the next tile, density ignored,
/// diagonals in one step, never off the map. A step stops orbiting and observing (tg's orbiter
/// ends when the orbiter moves itself).
fn move_ghosts(
    mut steps: MessageReader<GhostStep>,
    index: Res<SpatialIndex>,
    mut ghosts: Query<(&TilePos, &mut Facing, Has<Orbiting>), With<Ghost>>,
    mut commands: Commands,
) {
    for &GhostStep { ghost, dir } in steps.read() {
        let Ok((&pos, mut facing, orbiting)) = ghosts.get_mut(ghost) else {
            continue;
        };
        if orbiting {
            commands.entity(ghost).remove::<(Orbiting, Observing)>();
        }
        facing.set_if_neq(Facing(dir));
        let to = pos.step(dir);
        if index.in_bounds(to) {
            commands.entity(ghost).insert(to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Players>();
        world.init_resource::<Time>();
        world.init_resource::<Messages<OpenUi>>();
        world.init_resource::<Messages<SendChat>>();
        world.init_resource::<Messages<SendSound>>();
        world
    }

    /// A client in a mob of `stat`.
    fn player(world: &mut World, stat: Stat) -> (Entity, Entity) {
        let client = world.spawn_empty().id();
        let mob = world
            .spawn((
                Name::new("mob"),
                stat,
                TilePos::new(2, 2, 1),
                PlayerMob { client },
                MoveQueue::default(),
            ))
            .id();
        world.resource_mut::<Players>().set_mob(client, mob);
        (client, mob)
    }

    #[test]
    fn a_dead_mob_ghosts_at_once_and_may_come_back() {
        let mut world = world();
        let (client, body) = player(&mut world, Stat::Dead);
        assert!(ghost_verb(&mut world, client));
        let ghost = world.resource::<Players>().mob(client).unwrap();
        assert_eq!(world.get::<Ghost>(ghost).and_then(|g| g.body), Some(body));
        assert!(!ghost_verb(&mut world, client), "a ghost has no ghost verb");
    }

    #[test]
    fn a_living_mob_is_asked_and_its_ghost_never_comes_back() {
        let mut world = world();
        let (client, body) = player(&mut world, Stat::Conscious);
        assert!(ghost_verb(&mut world, client));
        assert_eq!(
            world.resource::<Players>().mob(client),
            Some(body),
            "asked first"
        );
        let mut asked = world.query::<&GhostConfirm>();
        assert_eq!(
            asked.iter(&world).map(|c| c.mob).collect::<Vec<_>>(),
            [body]
        );
        let ghost = abandon_body(&mut world, client).unwrap();
        assert!(world.get::<Ghost>(ghost).unwrap().body.is_none());
        assert!(world.get::<PlayerMob>(body).is_none());
        assert!(notify_revival(&mut world, body, REVIVAL_MESSAGE).is_none());
    }

    #[test]
    fn the_ghost_of_a_body_hears_of_its_revival_with_a_link_back() {
        let mut world = world();
        let (client, body) = player(&mut world, Stat::Dead);
        let ghost = ghostize_client(&mut world, client).unwrap();
        assert_eq!(
            notify_revival(&mut world, body, REVIVAL_MESSAGE),
            Some(ghost)
        );
        let chats = world.resource::<Messages<SendChat>>();
        let segments: Vec<Span> = chats
            .iter_current_update_messages()
            .flat_map(|c| c.message.segments.iter().map(|s| s.span))
            .collect();
        assert!(segments.contains(&Span::GhostAlert));
        assert!(segments.iter().any(|s| matches!(s, Span::Link(_))));
        let sounds = world.resource::<Messages<SendSound>>();
        assert!(
            sounds
                .iter_current_update_messages()
                .any(|s| s.client == client && s.sound.file == REVIVAL_SOUND)
        );
    }
}
