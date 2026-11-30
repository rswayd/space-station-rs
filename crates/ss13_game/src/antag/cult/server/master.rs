//! The cult master's abilities (`cult_comms.dm` `/datum/action/innate/cult/master/*`), the blood
//! mark (`/datum/team/cult/set_blood_target`) and the master's death rattle
//! (`/datum/antagonist/cult/deathrattle`).

use ss13_net::server::{Invisibility, Networked, SeeGroups, VisibleToGroups};
use ss13_shared::{Appearance, Dir, Facing, Layer, MouseOpacity};

use super::*;
use crate::click::{ClickIntercept, InterceptedClick};
use crate::effects::temp_visual::{self, ABOVE_MOB_LAYER, GAME_PLANE, Visual};
use crate::server::Players;
use crate::sound::{PlaySound, playsound};
use crate::teleport::{Channel, Tele, do_teleport};

/// The [`VisibleToGroups`] bit of what only cultists see (the blood mark image).
pub const CULT_SIGHT: u32 = 1 << 2;

pub(super) const RECKONING_ID: &str = "cult_master_reckoning";
pub(super) const MARK_ID: &str = "cult_master_mark";
pub(super) const PULSE_ID: &str = "cult_master_pulse";
pub(super) const PASS_ID: &str = "cult_master_pass";

/// `cult_mark_duration`, `cult_mark_cooldown_duration`.
const MARK_SECS: f64 = 90.0;
const MARK_COOLDOWN_SECS: f64 = 120.0;
/// `pulse_cooldown_duration`; the pulse reaches less than 16 tiles from the seized thing.
const PULSE_COOLDOWN_SECS: f64 = 15.0;
const PULSE_RANGE: u32 = 16;
/// `view(7, clicker_turf)` of the clicked abilities.
const MASTER_VIEW: u32 = 7;
/// Final Reckoning's `do_after(owner, 3 SECONDS)` per chant, deciseconds.
const RECKONING_DS: f32 = 30.0;
/// `SHORT_RANGE_SOUND_EXTRARANGE`.
const SHORT_RANGE: f32 = -7.0;

const CULT_FX_DMI: &str = "icons/effects/cult.dmi";
const CULT_TARGET_DMI: &str = "icons/effects/mouse_pointers/cult_target.dmi";
const SPELLS_DMI: &str = "icons/mob/actions/actions_spells.dmi";
const NARSIE_ATTACK: &str = "sound/effects/magic/clockwork/narsie_attack.ogg";
const EXIT_BLOOD: &str = "sound/effects/magic/exit_blood.ogg";
const THUDSWOOSH: &str = "sound/items/weapons/thudswoosh.ogg";
const MAGIC: &str = "sound/effects/magic.ogg";
const VERYFAR_NOISE: &str = "sound/effects/hallucinations/veryfar_noise.ogg";
/// `SFX_HALLUCINATION_OVER_HERE`.
const OVER_HERE: [&str; 2] = [
    "sound/effects/hallucinations/over_here2.ogg",
    "sound/effects/hallucinations/over_here3.ogg",
];
/// `SFX_SPARKS`, `SFX_PORTAL_ENTER`.
const SFX_SPARKS: &str = "sparks";
const SFX_PORTAL_ENTER: &str = "portal_enter";

/// `/obj/effect/temp_visual/cult/sparks` (random dir), `cult/blood`, `cult/blood/out`,
/// `dir_setting/cult/phase` and `phase/out`.
const SPARKS: Visual = Visual::new(CULT_FX_DMI, "bloodsparkles", 1.0);
const BLOOD_IN: Visual = Visual::new(CULT_FX_DMI, "bloodin", 1.2);
const BLOOD_OUT: Visual = Visual::new(CULT_FX_DMI, "bloodout", 1.2);
const PHASE_IN: Visual = Visual::new(CULT_FX_DMI, "cultin", 0.7);
const PHASE_OUT: Visual = Visual::new(CULT_FX_DMI, "cultout", 0.7);

/// The master's abilities, on the cult's leader (`make_cult_leader` grants them).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct CultMaster {
    pub mark_ready_at: f64,
    pub pulse_ready_at: f64,
    /// The clicked ability waiting for its target (tg `click_intercept`).
    pub aim: Option<MasterAim>,
    /// Not dead at the last check: the death rattle sounds on the change.
    pub alive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MasterAim {
    Mark,
    /// `throwee_ref`: the cultist or structure seized by the first click.
    Pulse {
        throwee: Option<Entity>,
    },
}

/// The blood mark's image over `target`.
#[derive(Component, Clone, Copy, Debug)]
pub struct BloodMark {
    pub target: Entity,
}

/// A yes/no prompt of Pass the Mantle, on the prompt entity.
#[derive(Component, Clone, Copy, Debug)]
pub enum MantleAlert {
    /// The master is asked to confirm `to`.
    Confirm { to: Entity },
    /// `to` is asked whether they take the role from `from`.
    Accept { from: Entity, to: Entity },
}

// ---------------------------------------------------------------------------------------------
// Leadership

/// `make_cult_leader`'s grants: the abilities and the death rattle.
pub(super) fn grant_master(world: &mut World, mob: Entity) {
    let alive = world.get::<Stat>(mob) != Some(&Stat::Dead);
    world
        .entity_mut(mob)
        .insert(CultMaster { alive, ..default() });
    refresh(world, mob);
}

/// `demote_from_leader`.
pub fn demote_from_leader(world: &mut World, mob: Entity) -> bool {
    if world.resource::<CultTeam>().leader != Some(mob) {
        return false;
    }
    world.resource_mut::<CultTeam>().leader = None;
    let hud_icon = icon(world, ANTAG_HUD_DMI, "cult");
    if let Some(mut hud) = world.get_mut::<AntagHudData>(mob) {
        hud.hud_icon = hud_icon;
    }
    drop_master(world, mob);
    refresh(world, mob);
    chat_to(
        world,
        mob,
        Span::CultLarge,
        "Вы были понижены с Мастера культа. Теперь вы послушник!",
    );
    true
}

/// The abilities go (demotion, deconversion).
pub(super) fn drop_master(world: &mut World, mob: Entity) {
    let aiming = world
        .get::<CultMaster>(mob)
        .is_some_and(|m| m.aim.is_some());
    world.entity_mut(mob).remove::<CultMaster>();
    if aiming {
        world.entity_mut(mob).remove::<ClickIntercept>();
    }
}

/// The master's buttons after Communion and blood magic: Final Reckoning until it is used,
/// Mark Target, Eldritch Pulse, Pass the Mantle until the role was passed once. Unavailable
/// while Nar'Sie stands (`GLOB.cult_narsie`).
pub(super) fn master_buttons(
    world: &World,
    master: CultMaster,
    background: Option<ss13_shared::IconStateId>,
    border: Option<ss13_shared::IconStateId>,
) -> Vec<(ActionButton, f64)> {
    let team = world.resource::<CultTeam>();
    let available = team.narsie.is_none();
    let button = |id: &str, name: &str, icon, active: bool, ready_at: f64| {
        (
            ActionButton {
                id: id.to_owned(),
                name: name.to_owned(),
                icon,
                background,
                border,
                available,
                cooldown: 0.0,
                active,
                maptext: None,
            },
            ready_at,
        )
    };
    let mut out = Vec::new();
    if !team.reckoning_complete {
        out.push(button(
            RECKONING_ID,
            "Final Reckoning",
            super::icon(world, ACTIONS_DMI, "sintouch"),
            false,
            0.0,
        ));
    }
    out.push(button(
        MARK_ID,
        "Mark Target",
        super::icon(world, ACTIONS_DMI, "cult_mark"),
        master.aim == Some(MasterAim::Mark),
        master.mark_ready_at,
    ));
    out.push(button(
        PULSE_ID,
        "Eldritch Pulse",
        super::icon(world, SPELLS_DMI, "arcane_barrage"),
        matches!(master.aim, Some(MasterAim::Pulse { .. })),
        master.pulse_ready_at,
    ));
    if !team.leader_passed_on {
        out.push(button(
            PASS_ID,
            "Pass the Mantle",
            super::icon(world, ACTIONS_DMI, "cultvote"),
            false,
            0.0,
        ));
    }
    out
}

/// `/datum/action/innate/cult/master/IsAvailable`: the leader, Nar'Sie not on this plane, and
/// the base checks (`AB_CHECK_HANDS_BLOCKED`, and `AB_CHECK_IMMOBILE` but for Pass the Mantle).
fn master_available(world: &World, mob: Entity, mobile: bool) -> bool {
    let Some(team) = world.get_resource::<CultTeam>() else {
        return false;
    };
    if team.leader != Some(mob) || team.narsie.is_some() || world.get::<CultMaster>(mob).is_none() {
        return false;
    }
    let incap = crate::status_effects::incapacitation(world, mob);
    can_act(world, mob) && !incap.hands_blocked && (!mobile || !incap.immobilized)
}

/// A master button pressed (`Activate`, or the clicked abilities' toggle).
pub(super) fn trigger_master(world: &mut World, client: Entity, mob: Entity, id: &str) -> bool {
    let mobile = id != PASS_ID;
    if ![RECKONING_ID, MARK_ID, PULSE_ID, PASS_ID].contains(&id) {
        return false;
    }
    if !master_available(world, mob, mobile) {
        return true;
    }
    let Some(master) = world.get::<CultMaster>(mob).copied() else {
        return true;
    };
    let t = now(world);
    match id {
        RECKONING_ID => begin_reckoning(world, client, mob),
        MARK_ID => {
            if master.aim == Some(MasterAim::Mark) {
                set_aim(world, mob, None);
                chat_to(world, mob, Span::Cult, "You cease the marking ritual.");
            } else if t >= master.mark_ready_at {
                set_aim(world, mob, Some(MasterAim::Mark));
                chat_to(
                    world,
                    mob,
                    Span::Cult,
                    "You prepare to mark a target for your cult. Click a target to mark them!",
                );
            }
        }
        PULSE_ID => {
            if matches!(master.aim, Some(MasterAim::Pulse { .. })) {
                set_aim(world, mob, None);
                chat_to(world, mob, Span::Cult, "You cease your preparations.");
            } else if t >= master.pulse_ready_at {
                set_aim(world, mob, Some(MasterAim::Pulse { throwee: None }));
                chat_to(
                    world,
                    mob,
                    Span::Cult,
                    "You prepare to tear through the fabric of reality... Click a target to \
                     sieze them!",
                );
            }
        }
        _ => open_pass_mantle(world, client, mob),
    }
    true
}

/// `set_ranged_ability` / `unset_ranged_ability`.
fn set_aim(world: &mut World, mob: Entity, aim: Option<MasterAim>) {
    if let Some(mut m) = world.get_mut::<CultMaster>(mob) {
        m.aim = aim;
    }
    if aim.is_some() {
        world.entity_mut(mob).insert(ClickIntercept);
    } else {
        world.entity_mut(mob).remove::<ClickIntercept>();
    }
    refresh(world, mob);
}

/// Clicks of a master aiming Mark Target or Eldritch Pulse (`InterceptClickOn`, `do_ability`).
pub(super) fn master_clicks(world: &mut World, mut clicks: Local<MessageCursor<InterceptedClick>>) {
    let pending: Vec<InterceptedClick> = clicks
        .read(world.resource::<Messages<InterceptedClick>>())
        .copied()
        .filter(|c| {
            world
                .get::<CultMaster>(c.mob)
                .is_some_and(|m| m.aim.is_some())
        })
        .collect();
    for click in pending {
        if world.get::<PlayerMob>(click.mob).map(|p| p.client) != Some(click.client) {
            continue;
        }
        let Some(aim) = world.get::<CultMaster>(click.mob).and_then(|m| m.aim) else {
            continue;
        };
        if click
            .mob_pos
            .chebyshev(click.target_pos)
            .is_none_or(|d| d > MASTER_VIEW)
        {
            continue;
        }
        if !master_available(world, click.mob, true) {
            set_aim(world, click.mob, None);
            continue;
        }
        match aim {
            MasterAim::Mark => mark_clicked(world, click.mob, click.target),
            MasterAim::Pulse { throwee } => pulse_clicked(world, click, throwee),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Mark Target and the blood mark

fn mark_clicked(world: &mut World, mob: Entity, target: Entity) {
    if world.resource::<CultTeam>().blood_target.is_some() {
        chat_to(
            world,
            mob,
            Span::Cult,
            "The cult has already designated a target!",
        );
        return;
    }
    set_aim(world, mob, None);
    if set_blood_target(world, target, mob, MARK_SECS) {
        chat_to(
            world,
            mob,
            Span::Cult,
            format!(
                "The marking rite is complete! It will last for {} seconds.",
                crate::jobs::display_time_text(MARK_SECS)
            ),
        );
        let ready_at = now(world) + MARK_COOLDOWN_SECS;
        if let Some(mut m) = world.get_mut::<CultMaster>(mob) {
            m.mark_ready_at = ready_at;
        }
        refresh(world, mob);
    } else {
        chat_to(world, mob, Span::Cult, "The marking rite failed!");
    }
}

/// The cultists who hear the mark's news: alive, with a player.
fn living_cultists_with_players(world: &World) -> Vec<Entity> {
    world
        .resource::<CultTeam>()
        .members
        .iter()
        .copied()
        .filter(|&m| {
            world.get::<Stat>(m).is_some_and(|s| *s != Stat::Dead)
                && world.get::<PlayerMob>(m).is_some()
        })
        .collect()
}

/// `set_blood_target`: the target glows for the cultists for `duration` seconds; false while
/// another timed mark lasts.
pub fn set_blood_target(world: &mut World, target: Entity, marker: Entity, duration: f64) -> bool {
    let Some(pos) = crate::explosions::turf_of(world, target) else {
        return false;
    };
    if world.resource::<CultTeam>().blood_target_until.is_some() {
        return false;
    }
    if let Some(old) = world.resource_mut::<CultTeam>().blood_mark.take()
        && world.get_entity(old).is_ok()
    {
        world.despawn(old);
    }
    let glow = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(CULT_TARGET_DMI, "glow"));
    let image = glow.map(|icon_state| {
        world
            .spawn((
                Name::new("blood mark"),
                pos,
                Facing(Dir::South),
                Appearance {
                    icon_state,
                    layer: Layer(ABOVE_MOB_LAYER),
                    plane: GAME_PLANE,
                    color: None,
                    pixel_offset: [0, 0],
                    rotation: 0,
                    overlays: vec![],
                    mouse_opacity: MouseOpacity::Transparent,
                    glide: 0,
                    scale: [1.0, 1.0],
                    filters: Vec::new(),
                    maptext: None,
                },
                Networked,
                Invisibility(u8::MAX),
                VisibleToGroups(CULT_SIGHT),
                BloodMark { target },
            ))
            .id()
    });
    let until = now(world) + duration;
    {
        let mut team = world.resource_mut::<CultTeam>();
        team.blood_target = Some(target);
        team.blood_mark = image;
        team.blood_target_until = Some(until);
    }
    let (marker_name, target_name, area) = (
        name_of(world, marker),
        name_of(world, target),
        area_name(world, pos),
    );
    for m in living_cultists_with_players(world) {
        chat_to(
            world,
            m,
            Span::CultLarge,
            format!(
                "{marker_name} отмечает {target_name} в {area} как главный приоритет культа. \
                 Доберитесь туда немедленно!"
            ),
        );
        let file = crate::sound::pick_file(world, &OVER_HERE);
        send_sound(world, m, file, 100.0);
    }
    info!("{marker} set the cult's blood target on {target}");
    true
}

/// `unset_blood_target`: the image goes; `lost` when the target was deleted.
pub fn unset_blood_target(world: &mut World, lost: bool) {
    let text = if lost {
        "Цель кровавой метки потеряна!"
    } else {
        "Кровавая метка закончилась!"
    };
    for m in living_cultists_with_players(world) {
        chat_to(world, m, Span::CultLarge, text);
    }
    let image = {
        let mut team = world.resource_mut::<CultTeam>();
        team.blood_target = None;
        team.blood_target_until = None;
        team.blood_mark.take()
    };
    if let Some(image) = image
        && world.get_entity(image).is_ok()
    {
        world.despawn(image);
    }
}

/// Every tick while the cult exists: the blood mark ends (timer, deleted target, or one
/// nowhere on a turf) or follows its target; the master's death rattle.
// Cost: a few component reads per tick (one mark, one leader).
pub(super) fn tick_master(world: &mut World) {
    let team = world.resource::<CultTeam>();
    let (target, until, image, leader) = (
        team.blood_target,
        team.blood_target_until,
        team.blood_mark,
        team.leader,
    );
    if let Some(target) = target {
        if world.get_entity(target).is_err() {
            unset_blood_target(world, true);
        } else if until.is_some_and(|u| now(world) >= u) {
            unset_blood_target(world, false);
        } else {
            match crate::explosions::turf_of(world, target) {
                // `bloodsense/process`: a target with no turf ends the mark.
                None => unset_blood_target(world, false),
                Some(pos) => {
                    if let Some(image) = image
                        && world.get::<TilePos>(image).is_some_and(|p| *p != pos)
                    {
                        world.entity_mut(image).insert(pos);
                    }
                }
            }
        }
    }
    if let Some(leader) = leader {
        deathrattle(world, leader);
    }
    retarget_sacrifice(world);
}

/// `sacrifice/on_target_body_del` -> `find_target`: a target whose body is gone before the
/// sacrifice is replaced; with nobody left the objective counts as done ("WELP!").
pub(super) fn retarget_sacrifice(world: &mut World) {
    let lost = world.resource::<CultTeam>().objectives.iter().any(|o| {
        matches!(o, CultObjective::Sacrifice { target: Some(t), sacced: false, .. }
            if world.get_entity(*t).is_err())
    });
    if !lost {
        return;
    }
    let mut rng = rng(world, 0x5ac);
    let target = find_sacrifice_target(world, &mut rng);
    world.insert_resource(DynamicRng(rng));
    let (name, job) = target.map_or_else(Default::default, |t| {
        (name_of(world, t), job_name_ru(world, t))
    });
    let exists: Vec<bool> = world
        .resource::<CultTeam>()
        .objectives
        .iter()
        .map(|o| match o {
            CultObjective::Sacrifice {
                target: Some(t), ..
            } => world.get_entity(*t).is_ok(),
            _ => true,
        })
        .collect();
    for (o, exists) in world
        .resource_mut::<CultTeam>()
        .objectives
        .iter_mut()
        .zip(exists)
    {
        if let CultObjective::Sacrifice {
            target: t,
            name: n,
            job: j,
            sacced,
        } = o
            && !*sacced
            && !exists
        {
            *t = target;
            *n = name.clone();
            *j = job.clone();
            // `sacced = TRUE // Prevents another hypothetical softlock.`
            *sacced = target.is_none();
        }
    }
    info!("the cult's sacrifice target is now {target:?}");
    update_info(world);
}

/// `deathrattle` on `COMSIG_MOB_STATCHANGE`: the master's death is told to the cult unless
/// Nar'Sie stands.
fn deathrattle(world: &mut World, leader: Entity) {
    let Some(master) = world.get::<CultMaster>(leader).copied() else {
        return;
    };
    let alive = world.get::<Stat>(leader).is_some_and(|s| *s != Stat::Dead);
    if alive == master.alive {
        return;
    }
    if let Some(mut m) = world.get_mut::<CultMaster>(leader) {
        m.alive = alive;
    }
    if alive || world.resource::<CultTeam>().narsie.is_some() {
        return;
    }
    let name = name_of(world, leader);
    let area = world
        .get::<TilePos>(leader)
        .map(|&p| area_name(world, p))
        .unwrap_or_default();
    let members = world.resource::<CultTeam>().members.clone();
    for m in members {
        send_sound(world, m, VERYFAR_NOISE, 100.0);
        chat_to(
            world,
            m,
            Span::CultLarge,
            format!("Мастер культа, {name} пал в {area}!"),
        );
    }
}

/// Clients whose body is a cultist see [`CULT_SIGHT`]; others lose it.
// Cost: one pass over the cultists' players and the clients with groups per tick.
pub(super) fn sync_cult_sight(world: &mut World) {
    let mut cultists = world.query_filtered::<&PlayerMob, With<Cultist>>();
    let clients: Vec<Entity> = cultists.iter(world).map(|p| p.client).collect();
    for client in clients {
        if world
            .get::<SeeGroups>(client)
            .is_none_or(|g| g.0 & CULT_SIGHT == 0)
        {
            crate::hallucination::see_groups(world, client, CULT_SIGHT, true);
        }
    }
    let mut seeing = world.query::<(Entity, &SeeGroups)>();
    let seeing: Vec<Entity> = seeing
        .iter(world)
        .filter(|(_, g)| g.0 & CULT_SIGHT != 0)
        .map(|(e, _)| e)
        .collect();
    for client in seeing {
        let mob = world.get_resource::<Players>().and_then(|p| p.mob(client));
        if !mob.is_some_and(|m| is_cultist(world, m)) {
            crate::hallucination::see_groups(world, client, CULT_SIGHT, false);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Eldritch Pulse

fn pulse_clicked(world: &mut World, click: InterceptedClick, throwee: Option<Entity>) {
    let (mob, clicked) = (click.mob, click.target);
    if clicked == mob {
        return;
    }
    let Some(throwee) = throwee else {
        seize(world, mob, clicked);
        return;
    };
    if world.get_entity(throwee).is_err() {
        chat_to(world, mob, Span::Cult, "You lost your target!");
        set_aim(world, mob, Some(MasterAim::Pulse { throwee: None }));
        return;
    }
    let Some(from) = crate::explosions::turf_of(world, throwee) else {
        return;
    };
    let dest = click.target_pos;
    if from.chebyshev(dest).is_none_or(|d| d >= PULSE_RANGE) {
        let them = if world.get::<Health>(clicked).is_some() {
            "them"
        } else {
            "it"
        };
        chat_to(
            world,
            mob,
            Span::Cult,
            format!("You can't teleport {them} that far!"),
        );
        return;
    }
    let facing = world.get::<Facing>(mob).map_or(Dir::South, |f| f.0);
    playsound(world, PlaySound::new(from, EXIT_BLOOD, 50.0, false));
    temp_visual::spawn(
        world,
        from,
        Visual {
            dir: Some(facing),
            ..SPARKS
        },
    );
    let name = name_of(world, throwee);
    shown(
        world,
        throwee,
        "A pulse of blood magic whisks you away...",
        &format!("A pulse of magic whisks {name} away!"),
    );
    let tele = Tele {
        channel: Channel::Cult,
        ..default()
    };
    if !do_teleport(world, throwee, dest, tele) {
        chat_to(world, mob, Span::Cult, "The teleport fails!");
        shown(
            world,
            throwee,
            "...Except you don't appear to have moved very far.",
            "...Except they don't go very far",
        );
        return;
    }
    temp_visual::beam(world, from, dest, "sendbeam", 0.4);
    temp_visual::spawn(
        world,
        dest,
        Visual {
            dir: Some(facing),
            ..SPARKS
        },
    );
    shown(
        world,
        throwee,
        "...And you appear elsewhere.",
        &format!("{name} appears suddenly in a pulse of magic!"),
    );
    let ready_at = now(world) + PULSE_COOLDOWN_SECS;
    if let Some(mut m) = world.get_mut::<CultMaster>(mob) {
        m.pulse_ready_at = ready_at;
    }
    chat_to(
        world,
        mob,
        Span::Cult,
        format!(
            "A pulse of blood magic surges through you as you shift {name} through time and space."
        ),
    );
    set_aim(world, mob, None);
}

/// The pulse's first click: a cultist or a cult structure.
fn seize(world: &mut World, mob: Entity, clicked: Entity) {
    let name = name_of(world, clicked);
    if world.get::<Health>(clicked).is_some() {
        if !is_cultist(world, clicked) {
            return;
        }
        send_sound(world, mob, THUDSWOOSH, 100.0);
        chat_to(
            world,
            mob,
            Span::Cult,
            format!(
                "You reach through the veil with your mind's eye and seize {name}! Click anywhere \
                 nearby to teleport them!"
            ),
        );
    } else if path_of(world, clicked)
        .is_some_and(|p| crate::obj_damage::is_under(&p, "/obj/structure/destructible/cult"))
    {
        chat_to(
            world,
            mob,
            Span::Cult,
            format!(
                "You reach through the veil with your mind's eye and lift {name}! Click anywhere \
                 nearby to teleport it!"
            ),
        );
    } else {
        return;
    }
    set_aim(
        world,
        mob,
        Some(MasterAim::Pulse {
            throwee: Some(clicked),
        }),
    );
}

/// `visible_message(span_warning(others), span_cult(own))`.
fn shown(world: &mut World, mob: Entity, own: &str, others: &str) {
    visible(world, mob, "", others, Span::Warning);
    chat_to(world, mob, Span::Cult, own);
}

// ---------------------------------------------------------------------------------------------
// Final Reckoning

/// `finalreck/Activate`: not inside a summoning area.
fn begin_reckoning(world: &mut World, client: Entity, mob: Entity) {
    if world.resource::<CultTeam>().reckoning_complete {
        return;
    }
    let Some(&pos) = world.get::<TilePos>(mob) else {
        return;
    };
    let here = area_of(world, pos);
    let spots = world.resource::<CultTeam>().summon_spots();
    if here.is_some() && spots.iter().any(|(a, _)| Some(*a) == here) {
        chat_to(
            world,
            mob,
            Span::CultLarge,
            "The veil is too weak here! Move to an area where it is strong enough to support \
             this magic.",
        );
        return;
    }
    reckoning_chant(world, client, mob, 1);
}

/// `orange(1, owner)` turfs that are not `is_blocked_turf(TRUE)`.
fn reckoning_destinations(world: &World, mob: Entity) -> Vec<TilePos> {
    let Some(&at) = world.get::<TilePos>(mob) else {
        return Vec::new();
    };
    let index = world.resource::<ss13_world::SpatialIndex>();
    let mut out = Vec::new();
    for dy in -1..=1 {
        for dx in -1..=1 {
            let pos = TilePos::new(at.x + dx, at.y + dy, at.z);
            if (dx == 0 && dy == 0) || !index.in_bounds(pos) {
                continue;
            }
            let blocked = index
                .dense_on_tile(pos)
                .iter()
                .any(|&e| world.get::<ss13_world::Mover>(e).is_none());
            if !blocked {
                out.push(pos);
            }
        }
    }
    out
}

/// One loop of `finalreck/Activate`: the chant, then a 3 s `do_after`.
fn reckoning_chant(world: &mut World, client: Entity, mob: Entity, chant: u8) {
    let words = match chant {
        1 => "C'arta forbici!",
        2 => "Pleggh e'ntrath!",
        3 => "Barhah hra zar'garis!",
        _ => "N'ath reth sh'yro eth d'rekkathnor!!!",
    };
    say(world, mob, words);
    if chant >= 2
        && let Some(&pos) = world.get::<TilePos>(mob)
    {
        let vol = [50.0, 75.0, 100.0][usize::from(chant.min(4)) - 2];
        playsound(world, PlaySound::new(pos, NARSIE_ATTACK, vol, true));
    }
    if reckoning_destinations(world, mob).is_empty() {
        chat_to(
            world,
            mob,
            Span::Warning,
            "You need more space to summon your cult!",
        );
        return;
    }
    let item = world.get::<Inventory>(mob).and_then(Inventory::active_item);
    do_after(
        world,
        Actor { client, mob, item },
        mob,
        RECKONING_DS,
        0,
        Job::Cult(CultJob::Reckoning(chant)),
    );
}

/// A chant's `do_after` done: every living cultist feels it; the fourth calls them all.
pub(super) fn finish_reckoning(world: &mut World, mob: Entity, action: &DoAfter, chant: u8) {
    let Some(team) = world.get_resource::<CultTeam>() else {
        return;
    };
    if team.leader != Some(mob) || team.reckoning_complete {
        return;
    }
    let destinations = reckoning_destinations(world, mob);
    let members = world.resource::<CultTeam>().members.clone();
    for b in members {
        if world.get::<Stat>(b).is_none_or(|s| *s == Stat::Dead) {
            continue;
        }
        let Some(at) = crate::explosions::turf_of(world, b) else {
            continue;
        };
        let facing = world.get::<Facing>(b).map_or(Dir::South, |f| f.0);
        match chant {
            1 => {
                temp_visual::spawn(world, at, SPARKS);
                playsound(
                    world,
                    PlaySound::new(at, SFX_SPARKS, 50.0, true).extrarange(SHORT_RANGE),
                );
            }
            2 | 3 => {
                let (visual, vol) = if chant == 2 {
                    (PHASE_OUT, 75.0)
                } else {
                    (PHASE_IN, 100.0)
                };
                temp_visual::spawn(
                    world,
                    at,
                    Visual {
                        dir: Some(facing),
                        ..visual
                    },
                );
                playsound(
                    world,
                    PlaySound::new(at, SFX_PORTAL_ENTER, vol, true).extrarange(SHORT_RANGE),
                );
            }
            _ => {
                playsound(world, PlaySound::new(at, EXIT_BLOOD, 100.0, true));
                if b == mob || destinations.is_empty() {
                    continue;
                }
                let i = world
                    .resource_mut::<crate::combat::CombatRng>()
                    .range(0, destinations.len() as u32 - 1) as usize;
                let last = destinations[i];
                release_from_soulstone(world, b, mob);
                world.entity_mut(b).insert(Facing(Dir::South));
                temp_visual::spawn(world, last, BLOOD_IN);
                // `addtimer(CALLBACK(B.current, /mob/proc/reckon, final), 1 SECONDS)`.
                crate::hallucination::later(world, 1.0, move |world| reckon(world, b, last));
            }
        }
    }
    if chant < 4 {
        reckoning_chant(world, action.client, mob, chant + 1);
        return;
    }
    world.resource_mut::<CultTeam>().reckoning_complete = true;
    refresh(world, mob);
    info!("{mob} used the cult's Final Reckoning");
}

/// `/mob/proc/reckon`.
fn reckon(world: &mut World, mob: Entity, last: TilePos) {
    if world.get_entity(mob).is_err() {
        return;
    }
    if let Some(at) = crate::explosions::turf_of(world, mob) {
        temp_visual::spawn(world, at, BLOOD_OUT);
    }
    crate::closets::let_out(world, mob);
    world.entity_mut(mob).insert(last);
}

// ---------------------------------------------------------------------------------------------
// Pass the Mantle

/// `pass_role/Activate`: the living human cultists but the master.
fn open_pass_mantle(world: &mut World, client: Entity, mob: Entity) {
    let members = world.resource::<CultTeam>().members.clone();
    let mut values: Vec<Entity> = members
        .into_iter()
        .filter(|&m| {
            m != mob
                && world.get::<HumanLook>(m).is_some()
                && world.get::<Stat>(m).is_some_and(|s| *s != Stat::Dead)
        })
        .collect();
    values.sort();
    if values.is_empty() {
        return;
    }
    let items = values.iter().map(|&m| name_of(world, m)).collect();
    open_list(
        world,
        client,
        mob,
        CultPrompt {
            kind: PromptKind::PassMantle,
            title: "Pass the Mantle".into(),
            message: "Select another cult member to pass the cult's Master role onto.".into(),
            items,
            values,
            spell_ids: Vec::new(),
        },
    );
}

fn yes_no(world: &mut World, client: Entity, mob: Entity, title: &str, message: String) -> Entity {
    ask_world(
        world,
        Ask::new(
            client,
            mob,
            title,
            message,
            prompt::PromptKind::Alert {
                buttons: vec!["Yes".into(), "No".into()],
                autofocus: true,
            },
        ),
    )
}

/// The master picked `to` from the list: "Are you sure…".
pub(super) fn mantle_picked(world: &mut World, client: Entity, mob: Entity, to: Entity) {
    if !master_available(world, mob, false) || world.resource::<CultTeam>().leader_passed_on {
        return;
    }
    let name = name_of(world, to);
    let prompt = yes_no(
        world,
        client,
        mob,
        "Pass the Mantle",
        format!(
            "Are you sure that you want to make {name} the new Master? This can only be done once!"
        ),
    );
    world.entity_mut(prompt).insert(MantleAlert::Confirm { to });
}

/// The answers of Pass the Mantle's alerts.
pub(super) fn alert_acts(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.actor, a.answer.clone()))
        .collect();
    for (prompt, client, actor, answer) in pending {
        let Some(&alert) = world.get::<MantleAlert>(prompt) else {
            continue;
        };
        if !world.contains_resource::<CultTeam>() {
            continue;
        }
        let yes = answer == Some(PromptAnswer::Button(0));
        match alert {
            MantleAlert::Confirm { to } => {
                if world.resource::<CultTeam>().leader != Some(actor)
                    || !yes
                    || !available_to_pass(world, actor)
                {
                    continue;
                }
                offer_mantle(world, actor, to);
            }
            MantleAlert::Accept { from, to } => {
                if actor != to {
                    continue;
                }
                let name = name_of(world, to);
                if !yes {
                    chat_to(
                        world,
                        from,
                        Span::Cult,
                        format!("{name} has declined your offer."),
                    );
                    continue;
                }
                let client_ok = world.get::<PlayerMob>(to).map(|p| p.client) == Some(client);
                if !available_to_pass(world, from) || !is_cultist(world, to) || !client_ok {
                    chat_to(
                        world,
                        from,
                        Span::Cult,
                        format!("{name} can no longer take on the role of a Master."),
                    );
                    continue;
                }
                world.resource_mut::<CultTeam>().leader_passed_on = true;
                demote_from_leader(world, from);
                make_cult_leader(world, to);
                info!("{from} passed the cult's Master role to {to}");
            }
        }
    }
}

fn available_to_pass(world: &World, mob: Entity) -> bool {
    master_available(world, mob, false) && !world.resource::<CultTeam>().leader_passed_on
}

/// The confirmed offer: `to` (alive, with a player, a cultist of this cult) is asked.
fn offer_mantle(world: &mut World, from: Entity, to: Entity) {
    let name = name_of(world, to);
    let to_client = world.get::<PlayerMob>(to).map(|p| p.client);
    let alive = world.get::<Stat>(to).is_some_and(|s| *s != Stat::Dead);
    let (Some(to_client), true, true) = (to_client, alive, is_cultist(world, to)) else {
        chat_to(
            world,
            from,
            Span::Cult,
            format!("{name} can no longer take on the role of a Master."),
        );
        return;
    };
    send_sound(world, to, MAGIC, 33.0);
    let owner = name_of(world, from);
    let prompt = yes_no(
        world,
        to_client,
        to,
        "Take the Mantle",
        format!(
            "{owner} is offering their role as the cult's Master to you! Do you wish to accept it?"
        ),
    );
    world
        .entity_mut(prompt)
        .insert(MantleAlert::Accept { from, to });
}

/// Final Reckoning calls a shade out of its soulstone first (`release_shades(owner)`).
fn release_from_soulstone(world: &mut World, shade: Entity, owner: Entity) {
    let Some(stone) = world
        .get::<crate::closets::InCloset>(shade)
        .map(|c| c.closet)
    else {
        return;
    };
    if world.get::<Soulstone>(stone).is_some() {
        release_shades_of(world, owner, stone);
    }
}
