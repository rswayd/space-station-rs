//! Cyborgs (server), after tg `/mob/living/silicon/robot` (`code/modules/mob/living/silicon/robot/`),
//! `/obj/item/robot_model` and `/obj/machinery/recharge_station`
//! (`code/game/machinery/rechargestation.dm`).
//!
//! - The Cyborg job spawns a "Default Cyborg-NNN" on a cyborg start with a high-capacity cell,
//!   the round's laws, and links to the AI with the fewest cyborgs (tg `try_connect_to_ai`),
//!   whose laws it then follows (`lawsync`: `ai_to_cyborg`).
//! - Model choice (tg `pick_model`'s radial menu, here tgui's `tgui_input_list` window): the
//!   models tg offers with BandaStation's config (no security), giving the model's sprite, radio
//!   channels and `basic_modules`. A model with skins (`borg_skins`, BandaStation's added ones
//!   among them) asks which one in a radial around the cyborg; then the cyborg is locked down
//!   for the transform: four tool sounds 0.7 s apart, each with sparks (BandaStation). The modules sit in the model, worn in the back slot as a
//!   storage: clicking it opens it, a module goes to a hand from there, dropping one (Q) puts it
//!   back (tg `uneq_active`). A cyborg picks nothing up and puts no module down or into other
//!   storages. Three modules can be out at once ([`ModuleSlots`]); swap (X) cycles them
//!   (`cycle_modules`). Clicking the back slot before a model is chosen asks again.
//! - Cutting the reset-model wire resets the cyborg ([`reset_model`], `ResetModel`): modules
//!   back, what its bags hold on the floor, boards dropped, the default model and the choice
//!   again; a model is refused while that wire is cut or the cyborg is locked down.
//! - The cell (tg `handle_robot_cell`): every second the lamp's 5 W per intensity, at least
//!   `BORG_MINIMUM_POWER_CONSUMPTION`, while awake; at 1% of a standard cell the modules drop
//!   back into the model, at 0 the cyborg is in low power mode (no modules, the lamp off) until
//!   charged. The player has tg's `ALERT_CHARGE` (`lowcell` 1-3, `emptycell`, `nocell`).
//!   Silicon access opens every door (`allowed()` is TRUE for silicons): an internal ID with
//!   every job's access.
//! - The headlamp ([`Headlamp`], tg `toggle_headlamp`): the "headlamp" button switches it while
//!   it works and the cyborg is awake, powered and not an empty shell; white at
//!   `lamp_intensity` 3. Death and low power switch it off; a light eater smashes a lit one
//!   (`on_light_eater`), a flashlight on the open chassis replaces it (`super::chassis`). The
//!   cyborgs of an AI running its doomsday device shine red (`lamp_doom`), dimly while off.
//! - Damage (tg `updatehealth`): slot 3 breaks at 50% health, 2 at 0, 1 (all modules) at -50%
//!   with an alarm, the module in it back into the model ([`break_slot`]); healing past those
//!   marks repairs them ([`repair_slot`]). Death (tg robot `death`) logs "FATAL -- SYSTEM HALT",
//!   unlocks the cover, puts the modules back and the lamp out.
//! - Model traits: the engineering and saboteur models negate gravity
//!   (`crate::spacemove::negates_gravity`; `TRAIT_PUSHIMMUNE` is `crate::bump`), the engineering
//!   and mining ones get "Toggle Meson Vision" (`borg_meson`: the player sees turfs through
//!   walls and dark areas tinted green, `lighting_color_cutoffs` 5/15/5); the janitor one the
//!   auto-wash (`super::auto_wash`).
//! - The recharging station: a click with an empty hand opens or closes it (tg `toggle_open`);
//!   closing takes the cyborg or human on its tile in, and while closed and powered it charges
//!   a cyborg's cell by tg's `recharge_speed` (`5e-3 * capacitor tiers * cell maxcharge`; a
//!   mapped one has two tier 1 capacitors and a high-capacity cell: 1 kW), an ethereal's
//!   stomach at 1/3.5 of it and a worn MODsuit's standard core. Its servos above tier 1 repair
//!   a cyborg (`repairs` brute and burn per machine tick). Each tick 0.5% of the cyborg's
//!   charge refills its consumables (`respawn_consumable`: flashes, the janitor's soap, light
//!   replacer and sprays, the service enzyme, energy guns' shots, the security taser) and is
//!   used up when something was refilled. A right click (or the AI's) toggles restocking from
//!   the ore silo on its z-level (on by default when it closes). Walking out opens it (tg
//!   `relaymove`).
//! - A cyborg built around an MMI or a posibrain (`super::mmi`) starts the same way
//!   ([`spawn_borg`], [`activate`]).
// shortcut: no cyborg HUD (the human slots are shown; only the hands and the back slot work;
// the third module slot shares the right hand's cell, see `ModuleSlots`; the lamp and the
// tablet are action buttons), no eye lights overlay, ion thrusters, transform flick or
// smoke, tipping; the syndicate models have no thermal vision, chameleon projector, syndicate
// access or factions.

use bevy::ecs::message::MessageCursor;
use bevy::prelude::*;
use ss13_mapload::silicon::{BorgSkin, ROBOT_SYNDICATE_CELL, ROBOT_TYPE, RobotModel};
use ss13_mapload::{DmObj, IconIndex};
use ss13_shared::chat::Span;
use ss13_shared::{Appearance, IconStateId, LightSource, Optics, TilePos};
use ss13_tgui::prompt::{PromptAnswer, PromptAnswered};
use ss13_tgui::server::{OpenUi, UiActed, UiSystems};
use ss13_world::Mover;

use super::ai::AiCore;
use super::laws::{Laws, round_default};
use super::ui::ListInputStatic;
use super::{ListInput, ListInputWindow, Silicon, Silicons, attach_client, give_radio, notice};
use crate::breath::{AlertCategory, Alerts};
use crate::click::{ClickResolved, ResolveClicks};
use crate::health::{Health, HealthSystems, Stat, living_bundle};
use crate::hud::HudData;
use crate::inventory::{CarriedBy, IdCard, Inventory};
use crate::jobs::{Jobs, PlayerJob};
use crate::power::Unpowered;
use crate::radio::{Radio, SiliconRadio};
use crate::server::SpawnPoints;
use crate::storage::{Storage, Stored, StoredIn};

/// tg `STANDARD_CELL_CHARGE`, joules.
pub const STANDARD_CELL_CHARGE: f64 = 10_000.0;
/// `/obj/item/stock_parts/power_store/cell/high` `maxcharge`.
pub const HIGH_CELL_CHARGE: f64 = STANDARD_CELL_CHARGE * 10.0;
/// tg `BORG_MINIMUM_POWER_CONSUMPTION`, watts.
pub const BORG_MINIMUM_POWER_CONSUMPTION: f64 = 1.0;
/// tg `BORG_LAMP_POWER_CONSUMPTION`, watts per `lamp_intensity`.
pub const BORG_LAMP_POWER_CONSUMPTION: f64 = 5.0;
/// tg `recharge_speed` of a stock station: `5e-3 * 2 capacitors * high cell maxcharge`.
pub const RECHARGE_SPEED: f64 = 5e-3 * 2.0 * HIGH_CELL_CHARGE;
const ROBOTS_DMI: &str = "icons/mob/silicon/robots.dmi";
const STATION: &str = "/obj/machinery/recharge_station";
const STATION_DMI: &str = "icons/obj/machines/borg_charger.dmi";
/// `/obj/item/stock_parts/power_store/cell/hyper` `maxcharge`.
pub const HYPER_CELL_CHARGE: f64 = STANDARD_CELL_CHARGE * 30.0;
/// tg `/obj/item/robot_model/syndicate`, `syndicate_medical`, `saboteur`: what the operatives'
/// beacons build, with the mob's `playstyle_string`; `ResetModel` does nothing for them.
pub(crate) const SYNDICATE_MODELS: [(&str, &str); 3] = [
    (
        "/obj/item/robot_model/syndicate",
        "You are a Syndicate assault cyborg! You are armed with powerful offensive tools to aid \
         you in your mission: help the operatives secure the nuclear authentication disk. Your \
         cyborg LMG will slowly produce ammunition from your power supply, and your operative \
         pinpointer will find and locate fellow nuclear operatives. Help the operatives secure \
         the disk at all costs!",
    ),
    (
        "/obj/item/robot_model/syndicate_medical",
        "You are a Syndicate medical cyborg! You are armed with powerful medical tools to aid \
         you in your mission: help the operatives secure the nuclear authentication disk. Your \
         hypospray will produce Restorative Nanites, a wonder-drug that will heal most types of \
         bodily damages, including brain damage. It also produces morphine for offense. Your \
         defibrillator paddles can revive operatives through their suits, or can be used on \
         harm intent to shock enemies! Your energy saw functions as a circular saw, but can be \
         activated to deal more damage, and your operative pinpointer will find and locate \
         fellow nuclear operatives. Help the operatives secure the disk at all costs!",
    ),
    (
        "/obj/item/robot_model/saboteur",
        "You are a Syndicate saboteur cyborg! You are armed with robust engineering tools to \
         aid you in your mission: help the operatives secure the nuclear authentication disk. \
         Your destination tagger will allow you to stealthily traverse the disposal network \
         across the station. Your welder will allow you to repair the operatives' exosuits, but \
         also yourself and your fellow cyborgs. Your cyborg chameleon projector allows you to \
         assume the appearance and registered name of a Nanotrasen engineering borg, and \
         undertake covert actions on the station. Be aware that almost any physical contact or \
         incidental damage will break your camouflage. Help the operatives secure the disk at \
         all costs!",
    ),
];
/// tg `get_radio_information`.
const RADIO_INFO: &str = "Prefix your message with :b to speak with other cyborgs and AI.";

/// A cyborg's state (tg `/mob/living/silicon/robot` vars).
#[derive(Component, Clone, Debug)]
pub struct Cyborg {
    /// Index into [`Silicons`] models; `None`: the default model, not chosen yet.
    pub model: Option<usize>,
    /// The model item holding the modules (worn in the back slot).
    pub model_item: Option<Entity>,
    /// Cell charge and capacity, joules.
    pub charge: f64,
    pub max_charge: f64,
    pub low_power: bool,
    pub connected_ai: Option<Entity>,
    /// tg `lawupdate`.
    pub lawupdate: bool,
}

/// On a module item (tg `basic_modules` entries): it belongs to its cyborg's model.
#[derive(Component, Clone, Copy, Debug)]
pub struct RobotModule;

/// tg `held_items` has three cyborg slots, [`Inventory::hands`] two. Slot 1 is the left hand;
/// slots 2 and 3 are the right hand and `spare`, swapped by [`Self::third_shown`] when slot 3
/// is selected, so everything that reads the active hand just works.
// shortcut: slots 2 and 3 share the right hand's HUD cell and slot 3 is reached by cycling
// only, until a cyborg HUD exists.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModuleSlots {
    pub spare: Option<Entity>,
    pub third_shown: bool,
}

/// tg `/obj/machinery/recharge_station`: `state_open` and its occupant.
#[derive(Component, Clone, Copy, Debug)]
pub struct RechargeStation {
    pub open: bool,
    pub occupant: Option<Entity>,
}

pub struct CyborgPlugin;

impl Plugin for CyborgPlugin {
    fn build(&self, app: &mut App) {
        super::auto_wash::build(app);
        super::borg_upgrades::build(app);
        // Click chain hooks (`crate::click_handlers`).
        use crate::click_handlers::{AddClickHandler, ClickPhase};
        // tg `attack_robot`: a cyborg's empty hand picks nothing up.
        app.add_click_handler(ClickPhase::EmptyHand, 200, |w, c| {
            crate::silicon::cyborg::inventory_action(
                w,
                c.client,
                c.mob,
                crate::silicon::cyborg::CyborgAction::EmptyHandClick,
            )
        });
        app.add_systems(ss13_world::MapInit, init_stations)
            .add_systems(
                Update,
                (
                    choose_model.in_set(UiSystems::Handle),
                    skin_answers
                        .in_set(UiSystems::Handle)
                        .after(ss13_tgui::prompt::PromptSystems::Answer),
                    transform_steps.run_if(any_with_component::<Transforming>),
                    station_clicks.after(ResolveClicks),
                    (cell_drain, charge_occupants, station_looks)
                        .chain()
                        .after(station_clicks),
                    (headlamp_lights, cell_alerts, borg_sight).after(cell_drain),
                    (slot_damage, cyborg_deaths).after(HealthSystems),
                    sync_laws.after(HealthSystems),
                ),
            )
            .add_observer(forget_borg)
            .add_observer(forget_ai)
            .add_observer(forget_module);
    }
}

/// A module deleted out of the spare slot (boards remove modules, `SetEmagged(FALSE)`).
fn forget_module(remove: On<Remove<RobotModule>>, mut slots: Query<&mut ModuleSlots>) {
    for mut slots in &mut slots {
        if slots.spare == Some(remove.entity) {
            slots.spare = None;
        }
    }
}

/// A deleted cyborg leaves its AI's `connected_robots` (tg `Destroy` → `set_connected_ai(null)`).
fn forget_borg(remove: On<Remove<Cyborg>>, borgs: Query<&Cyborg>, mut cores: Query<&mut AiCore>) {
    let Some(ai) = borgs.get(remove.entity).ok().and_then(|b| b.connected_ai) else {
        return;
    };
    if let Ok(mut core) = cores.get_mut(ai) {
        core.connected_robots.retain(|&b| b != remove.entity);
    }
}

/// A deleted AI unlinks its cyborgs (tg `/mob/living/silicon/ai/Destroy`).
fn forget_ai(remove: On<Remove<AiCore>>, cores: Query<&AiCore>, mut borgs: Query<&mut Cyborg>) {
    let Ok(core) = cores.get(remove.entity) else {
        return;
    };
    for &borg in &core.connected_robots {
        if let Ok(mut cyborg) = borgs.get_mut(borg)
            && cyborg.connected_ai == Some(remove.entity)
        {
            cyborg.connected_ai = None;
        }
    }
}

/// tg `select_active_ai_with_fewest_borgs`.
pub(crate) fn fewest_borgs_ai(world: &mut World) -> Option<Entity> {
    let mut ais = world.query::<(Entity, &AiCore, &Stat)>();
    ais.iter(world)
        .filter(|(_, _, s)| **s != Stat::Dead)
        .min_by_key(|(_, core, _)| core.connected_robots.len())
        .map(|(e, ..)| e)
}

/// tg `set_connected_ai`, then `lawsync`.
pub(crate) fn connect(world: &mut World, borg: Entity, ai: Entity) {
    let Some(mut cyborg) = world.get_mut::<Cyborg>(borg) else {
        return;
    };
    let old = cyborg.connected_ai.replace(ai);
    if let Some(old) = old.filter(|&o| o != ai)
        && let Some(mut core) = world.get_mut::<AiCore>(old)
    {
        core.connected_robots.retain(|&b| b != borg);
    }
    if let Some(mut core) = world.get_mut::<AiCore>(ai)
        && !core.connected_robots.contains(&borg)
    {
        core.connected_robots.push(borg);
    }
    lawsync(world, borg);
}

/// tg `lawsync`: a linked cyborg with `lawupdate` takes its AI's laws. True when they changed.
pub(crate) fn lawsync(world: &mut World, borg: Entity) -> bool {
    let Some(cyborg) = world.get::<Cyborg>(borg) else {
        return false;
    };
    let Some(ai) = cyborg.connected_ai.filter(|_| cyborg.lawupdate) else {
        return false;
    };
    let Some(laws) = world.get::<Laws>(ai).map(Laws::for_cyborg) else {
        return false;
    };
    if world.get::<Laws>(borg) == Some(&laws) {
        return false;
    }
    world.entity_mut(borg).insert(laws);
    true
}

/// tg `set_connected_ai(null)`: the cyborg leaves its AI's `connected_robots`.
pub(crate) fn disconnect(world: &mut World, borg: Entity) {
    let Some(ai) = world
        .get_mut::<Cyborg>(borg)
        .and_then(|mut c| c.connected_ai.take())
    else {
        return;
    };
    if let Some(mut core) = world.get_mut::<AiCore>(ai) {
        core.connected_robots.retain(|&b| b != borg);
    }
}

/// Cyborgs without an AI link to `ai` (tg `/datum/job/ai/after_spawn` -> `try_connect_to_ai`:
/// linked, synced, `lawupdate` on). Emagged and scrambled ones stay free.
pub(crate) fn link_orphans(world: &mut World, ai: Entity) {
    let mut borgs = world.query::<(Entity, &Cyborg, Option<&super::chassis::Chassis>)>();
    let orphans: Vec<Entity> = borgs
        .iter(world)
        .filter(|(_, c, chassis)| {
            c.connected_ai.is_none() && !chassis.is_some_and(|ch| ch.emagged || ch.scrambledcodes)
        })
        .map(|(e, ..)| e)
        .collect();
    for borg in orphans {
        if let Some(mut cyborg) = world.get_mut::<Cyborg>(borg) {
            cyborg.lawupdate = true;
        }
        connect(world, borg, ai);
        super::chassis::show_laws(world, borg);
    }
}

/// The Cyborg job's body. `None` without the cyborg's prototype.
pub(crate) fn join(
    world: &mut World,
    client: Entity,
    job: usize,
    latejoin: bool,
) -> Option<Entity> {
    let forced = crate::server::dev_spawn(world, client).or(world.resource::<SpawnPoints>().forced);
    let pos = forced
        .or_else(|| crate::jobs::job_spawn(world, "Cyborg"))
        .unwrap_or_else(|| crate::server::pick_latejoin(world));
    let borg = spawn_borg(world, pos, "Cyborg")?;
    world.entity_mut(borg).insert(PlayerJob(job));
    world.resource_mut::<Jobs>().add_position(job);
    activate(world, borg, client, pos);
    info!(
        "{} ({client}) joined as Cyborg at {pos:?}{}",
        super::chassis::name_of(world, borg),
        if latejoin { " (latejoin)" } else { "" }
    );
    Some(borg)
}

/// tg `/mob/living/silicon/robot/Initialize` on `pos`, without a player: the default model,
/// the round's laws, a high-capacity cell. `braintype` names it (tg `get_standard_name`:
/// "[designation] [braintype]-[identifier]"). `None` without the cyborg's prototype.
pub(crate) fn spawn_borg(world: &mut World, pos: TilePos, braintype: &str) -> Option<Entity> {
    let borg = crate::construction::spawn_obj(world, ROBOT_TYPE, pos)?;
    let id = world
        .resource_mut::<crate::combat::CombatRng>()
        .range(1, 999);
    let name = format!("Default {braintype}-{id}");
    let card = all_access_card(world, borg);
    let laws = round_default(&world.resource::<Silicons>().0);
    let choices = model_choices(world);
    world.entity_mut(borg).insert((
        Name::new(name),
        Silicon,
        ss13_tgui::server::RemoteActor,
        Cyborg {
            model: None,
            model_item: None,
            charge: HIGH_CELL_CHARGE,
            max_charge: HIGH_CELL_CHARGE,
            low_power: false,
            connected_ai: None,
            lawupdate: true,
        },
        laws,
        living_bundle(),
        Mover::new(crate::RUN_DELAY_SECS),
        HudData::default(),
        Inventory {
            id: Some(card),
            ..default()
        },
        ModuleSlots::default(),
        ListInput(choices),
    ));
    let health = world.get::<Health>(borg).map_or(0.0, Health::health);
    world.entity_mut(borg).insert((
        super::alarms::AlertListener::silicon(false),
        super::alarms::AlarmQueue::default(),
        Headlamp::default(),
        SlotDamage {
            disabled: 0,
            previous_health: health,
        },
        Alerts::default(),
        crate::hud::AlertHudData::default(),
    ));
    super::chassis::setup(world, borg);
    crate::modpc::silicon::logevent(world, borg, "System brought online.");
    Some(borg)
}

/// `client` takes a new cyborg (the job's, or one built around its MMI): its radio and buttons,
/// the AI with the fewest cyborgs (tg `Initialize` without an AI: no lawsync, the first law
/// rack), the model choice and the laws.
pub(crate) fn activate(world: &mut World, borg: Entity, client: Entity, pos: TilePos) {
    attach_client(world, client, borg, pos);
    give_radio(world, borg, &[]);
    super::ai_hud::give_borg_buttons(world, borg);
    match fewest_borgs_ai(world) {
        Some(ai) => connect(world, borg, ai),
        None => {
            if let Some(mut cyborg) = world.get_mut::<Cyborg>(borg) {
                cyborg.lawupdate = false;
            }
            super::law_rack::link_to_first_rack(world, borg);
        }
    }
    open_model_choice(world, client, borg);
    super::chassis::show_laws(world, borg);
    notice(world, client, Span::BoldNotice, RADIO_INFO);
}

/// `/mob/living/silicon/robot/model/syndicate/Initialize` with `client` in it: no AI, no law
/// sync, SyndOS, a hyper cell, a syndicate radio and the beacon's model from the start.
/// `None` without the prototype or the model.
pub(crate) fn spawn_syndicate(
    world: &mut World,
    client: Entity,
    pos: TilePos,
    model_path: &str,
) -> Option<Entity> {
    let (index, model) = world
        .resource::<Silicons>()
        .0
        .models
        .iter()
        .enumerate()
        .find(|(_, m)| m.path == model_path)
        .map(|(i, m)| (i, m.clone()))?;
    let playstyle = SYNDICATE_MODELS
        .iter()
        .find(|(p, _)| *p == model_path)
        .map(|&(_, text)| text);
    let borg = spawn_borg(world, pos, "Cyborg")?;
    attach_client(world, client, borg, pos);
    give_radio(world, borg, &[]);
    super::ai_hud::give_borg_buttons(world, borg);
    transform_to(world, borg, index, &model);
    world.entity_mut(borg).remove::<ListInput>();
    if let Some(&SiliconRadio(radio)) = world.get::<SiliconRadio>(borg)
        && let Some(mut radio) = world.get_mut::<Radio>(radio)
    {
        // `/obj/item/radio/borg/syndicate`: `syndie`, a syndicate encryption key.
        radio.frequency = ss13_chat::radio::FREQ_SYNDICATE;
        radio.special_channels |= ss13_chat::radio::RADIO_SPECIAL_SYNDIE;
        radio
            .channels
            .push((ss13_chat::radio::RADIO_CHANNEL_SYNDICATE.to_owned(), true));
    }
    let old_cell = world
        .get::<super::chassis::Chassis>(borg)
        .and_then(|c| c.cell);
    if let Some(cell) = old_cell {
        world.entity_mut(cell).despawn();
    }
    let cell = crate::mecha::core::spawn_inside(world, ROBOT_SYNDICATE_CELL, borg);
    if let Some(mut chassis) = world.get_mut::<super::chassis::Chassis>(borg) {
        chassis.cell = cell;
        chassis.scrambledcodes = true;
    }
    if let Some(mut cyborg) = world.get_mut::<Cyborg>(borg) {
        cyborg.lawupdate = false;
        cyborg.charge = HYPER_CELL_CHARGE;
        cyborg.max_charge = HYPER_CELL_CHARGE;
    }
    let laws = world
        .resource::<Silicons>()
        .0
        .lawset(super::chassis::SYNDICATE_LAWS)
        .map(Laws::from_lawset);
    if let Some(laws) = laws {
        world.entity_mut(borg).insert(laws);
    }
    super::chassis::show_laws(world, borg);
    if let Some(text) = playstyle {
        notice(world, client, Span::BoldNotice, text);
    }
    notice(world, client, Span::BoldNotice, RADIO_INFO);
    Some(borg)
}

/// tg `pick_model`'s refusals, told to `client`. True when the model may not be picked now.
fn pick_refused(world: &mut World, client: Entity, borg: Entity) -> bool {
    use crate::device_wires::WIRE_RESET_MODEL;
    if world
        .get::<crate::wires::Wires>(borg)
        .is_some_and(|w| w.is_cut(WIRE_RESET_MODEL))
    {
        notice(
            world,
            client,
            Span::UserDanger,
            "ERROR: Model installer reply timeout. Please check internal connections.",
        );
        return true;
    }
    if world
        .get::<super::chassis::Chassis>(borg)
        .is_some_and(|c| c.lockcharge)
    {
        notice(
            world,
            client,
            Span::UserDanger,
            "ERROR: Lockdown is engaged. Please disengage lockdown to pick module.",
        );
        return true;
    }
    false
}

fn open_model_choice(world: &mut World, client: Entity, borg: Entity) {
    world.write_message(OpenUi::new::<ListInputWindow>(
        client,
        borg,
        borg,
        "Выбор модели",
    ));
}

/// tg silicons pass `allowed()`: an internal card with every job's access.
fn all_access_card(world: &mut World, borg: Entity) -> Entity {
    let mut access: Vec<String> = world
        .get_resource::<Jobs>()
        .map(|j| {
            j.data
                .jobs
                .iter()
                .flat_map(|job| job.access.clone())
                .collect()
        })
        .unwrap_or_default();
    access.sort();
    access.dedup();
    world
        .spawn((IdCard { access }, CarriedBy(borg), ChildOf(borg)))
        .id()
}

fn model_choices(world: &World) -> ListInputStatic {
    ListInputStatic {
        title: "Выбор модели".into(),
        message: "Выберите модель киборга".into(),
        items: world
            .resource::<Silicons>()
            .0
            .models
            .iter()
            .filter(|m| !m.hidden)
            .map(|m| m.name.clone())
            .collect(),
    }
}

/// tg `pick_model` -> `transform_to`: only from the default model.
fn choose_model(world: &mut World, mut acts: Local<MessageCursor<UiActed<ListInputWindow>>>) {
    let acts: Vec<(Entity, Entity, String)> = acts
        .read(world.resource::<Messages<UiActed<ListInputWindow>>>())
        .map(|a| (a.client, a.source, a.act.clone()))
        .collect();
    for (client, borg, choice) in acts {
        let Some(cyborg) = world.get::<Cyborg>(borg) else {
            continue;
        };
        if cyborg.model.is_some()
            || world.get::<Stat>(borg) == Some(&Stat::Dead)
            || pick_refused(world, client, borg)
        {
            continue;
        }
        let Some((index, model)) = world
            .resource::<Silicons>()
            .0
            .models
            .iter()
            .enumerate()
            .find(|(_, m)| !m.hidden && m.name == choice)
            .map(|(i, m)| (i, m.clone()))
        else {
            continue;
        };
        if model.skins.is_empty() {
            finish_pick(world, client, borg, index, &model, None);
        } else {
            ask_skin(world, client, borg, index, &model);
        }
    }
}

/// On the radial of [`ask_skin`]: the model being picked.
#[derive(Component, Clone, Copy, Debug)]
struct SkinPrompt {
    borg: Entity,
    model: usize,
}

/// The sprite of a skin (tg `image(icon = SKIN_ICON || robots.dmi, icon_state)`).
fn skin_icon(world: &World, model: &RobotModel, skin: &BorgSkin) -> Option<IconStateId> {
    let dmi = skin.icon.as_deref().unwrap_or(ROBOTS_DMI);
    let state = skin
        .icon_state
        .as_deref()
        .unwrap_or(&model.cyborg_base_icon);
    world.get_resource::<IconIndex>()?.get(dmi, state)
}

/// tg `be_transformed_to`: a model with `borg_skins` asks which one first (a radial around the
/// cyborg); closing it keeps the default model.
fn ask_skin(world: &mut World, client: Entity, borg: Entity, index: usize, model: &RobotModel) {
    let choices = model
        .skins
        .iter()
        .map(|skin| ss13_tgui::prompt::RadialChoice {
            name: skin.name.clone(),
            icon: skin_icon(world, model, skin),
        })
        .collect();
    let prompt = crate::radial::show(
        world,
        crate::radial::RadialMenu {
            client,
            actor: borg,
            anchor: borg,
            title: model.name.clone(),
            choices,
            require_near: true,
        },
    );
    if let Some(prompt) = prompt {
        world
            .entity_mut(prompt)
            .insert(SkinPrompt { borg, model: index });
    }
}

/// The skin picked: the model is taken again with every check of [`choose_model`].
fn skin_answers(world: &mut World, mut answers: Local<MessageCursor<PromptAnswered>>) {
    let pending: Vec<(Entity, Entity, Option<PromptAnswer>)> = answers
        .read(world.resource::<Messages<PromptAnswered>>())
        .map(|a| (a.prompt, a.client, a.answer.clone()))
        .collect();
    for (prompt, client, answer) in pending {
        let Some(asked) = world.get::<SkinPrompt>(prompt).copied() else {
            continue;
        };
        let Some(PromptAnswer::Item(choice)) = answer else {
            continue;
        };
        let borg = asked.borg;
        if world.get::<Cyborg>(borg).is_none_or(|c| c.model.is_some())
            || world.get::<Stat>(borg) != Some(&Stat::Conscious)
            || world
                .get::<crate::server::PlayerMob>(borg)
                .map(|p| p.client)
                != Some(client)
            || pick_refused(world, client, borg)
        {
            continue;
        }
        let Some(model) = world
            .resource::<Silicons>()
            .0
            .models
            .get(asked.model)
            .cloned()
        else {
            continue;
        };
        let Some(skin) = model.skins.get(choice).cloned() else {
            continue;
        };
        finish_pick(world, client, borg, asked.model, &model, Some(&skin));
    }
}

/// `transform_to` with the picked skin's sprite, then the transform sequence.
fn finish_pick(
    world: &mut World,
    client: Entity,
    borg: Entity,
    index: usize,
    model: &RobotModel,
    skin: Option<&BorgSkin>,
) {
    transform_to(world, borg, index, model);
    if let Some(skin) = skin
        && let Some(id) = skin_icon(world, model, skin)
        && let Some(mut appearance) = world.get_mut::<Appearance>(borg)
    {
        appearance.icon_state = id;
    }
    world.entity_mut(borg).remove::<ListInput>();
    notice(
        world,
        client,
        Span::Notice,
        format!("Выбрана модель: {}.", model.name),
    );
    start_transform(world, borg, &model.name);
}

/// The tool sounds of `do_transform_delay`.
pub(crate) const TRANSFORM_SOUNDS: [&str; 5] = [
    "sound/items/tools/drill_use.ogg",
    "sound/items/tools/jaws_cut.ogg",
    "sound/items/tools/jaws_pry.ogg",
    "sound/items/tools/welder.ogg",
    "sound/items/tools/ratchet.ogg",
];
/// `for(var/i in 1 to 4)`, `sleep(0.7 SECONDS)` apart, after `sleep(0.1 SECONDS)` twice.
const TRANSFORM_STEPS: u8 = 4;
const TRANSFORM_STEP_SECS: f64 = 0.7;
const TRANSFORM_START_SECS: f64 = 0.2;

/// tg `do_transform_animation` running: the step to come and when.
#[derive(Component, Clone, Copy, Debug)]
pub struct Transforming {
    step: u8,
    next_at: f64,
}

/// tg `do_transform_delay` (`locked_transform`): the cyborg is locked down by "the AI" (no
/// self override) while four tool sounds play, each with BandaStation's sparks.
pub fn start_transform(world: &mut World, borg: Entity, model_name: &str) {
    if let Some(mut chassis) = world.get_mut::<super::chassis::Chassis>(borg) {
        chassis.ai_lockdown = true;
    }
    super::chassis::set_lockdown(world, borg, true);
    crate::modpc::silicon::logevent(
        world,
        borg,
        &format!("Chassis model has been set to {model_name}."),
    );
    let next_at = crate::tools::now(world) + TRANSFORM_START_SECS;
    world
        .entity_mut(borg)
        .insert(Transforming { step: 0, next_at });
}

fn transform_steps(world: &mut World) {
    let time = crate::tools::now(world);
    let due: Vec<(Entity, Transforming)> = world
        .query::<(Entity, &Transforming)>()
        .iter(world)
        .filter(|(_, t)| t.next_at <= time)
        .map(|(e, t)| (e, *t))
        .collect();
    for (borg, state) in due {
        if state.step >= TRANSFORM_STEPS {
            world.entity_mut(borg).remove::<Transforming>();
            super::chassis::set_lockdown(world, borg, false);
            if let Some(mut chassis) = world.get_mut::<super::chassis::Chassis>(borg) {
                chassis.ai_lockdown = false;
            }
            continue;
        }
        if let Some(&pos) = world.get::<TilePos>(borg) {
            let i = world
                .resource_mut::<crate::combat::CombatRng>()
                .range(0, TRANSFORM_SOUNDS.len() as u32 - 1) as usize;
            crate::sound::playsound(
                world,
                crate::sound::PlaySound::new(pos, TRANSFORM_SOUNDS[i], 80.0, true),
            );
            crate::effects::particles::do_sparks(world, 2, false, pos);
        }
        world.entity_mut(borg).insert(Transforming {
            step: state.step + 1,
            next_at: time + TRANSFORM_STEP_SECS,
        });
    }
}

/// tg `transform_to`: the model's sprite, modules (and `emag_modules` when emagged) and radio
/// channels; the old model and its modules go.
pub fn transform_to(world: &mut World, borg: Entity, index: usize, model: &RobotModel) {
    let Some(&pos) = world.get::<TilePos>(borg) else {
        return;
    };
    let old_name = designation(world, borg);
    remove_model_item(world, borg);
    set_designation(world, borg, &old_name, &model.name);
    if let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(ROBOTS_DMI, &model.cyborg_base_icon))
        && let Some(mut appearance) = world.get_mut::<Appearance>(borg)
    {
        appearance.icon_state = id;
    }
    let item = crate::construction::spawn_obj(world, &model.path, pos);
    if let Some(item) = item {
        world.entity_mut(item).remove::<TilePos>().insert((
            CarriedBy(borg),
            Storage {
                max_slots: u32::MAX,
                max_specific_storage: u8::MAX,
                max_total_storage: u32::MAX,
            },
        ));
        for path in &model.basic_modules {
            if let Some(module) = crate::construction::spawn_obj(world, path, pos) {
                world.entity_mut(module).insert(RobotModule);
                crate::storage::put_inside(world, module, item);
            }
        }
        if let Some(mut inventory) = world.get_mut::<Inventory>(borg) {
            inventory.back = Some(item);
        }
    }
    if let Some(&SiliconRadio(radio)) = world.get::<SiliconRadio>(borg)
        && let Some(mut radio) = world.get_mut::<Radio>(radio)
    {
        radio.channels = model
            .radio_channels
            .iter()
            .map(|c| (c.clone(), true))
            .collect();
    }
    if let Some(mut cyborg) = world.get_mut::<Cyborg>(borg) {
        cyborg.model = Some(index);
        cyborg.model_item = item;
    }
    if model.path == super::auto_wash::JANITOR {
        super::auto_wash::grant(world, borg);
    }
    if MESON_MODELS.contains(&model.path.as_str()) {
        super::malf_modules::add_button(
            world,
            borg,
            MESON_BUTTON,
            "Toggle Meson Vision",
            ("icons/mob/actions/actions_mecha.dmi", "meson"),
        );
    }
    if world
        .get::<super::chassis::Chassis>(borg)
        .is_some_and(|c| c.emagged)
    {
        super::chassis::add_emag_modules(world, borg);
    }
}

/// `drop_all_held_items`, then `qdel(src)` with its modules.
fn remove_model_item(world: &mut World, borg: Entity) {
    let Some(old) = world.get::<Cyborg>(borg).and_then(|c| c.model_item) else {
        return;
    };
    stow_held(world, borg, false);
    if let Some(mut inventory) = world.get_mut::<Inventory>(borg)
        && inventory.back == Some(old)
    {
        inventory.back = None;
    }
    world.entity_mut(old).despawn();
    // The model's actions go with it (`borg_meson/Remove`).
    super::malf_modules::remove_button(world, borg, MESON_BUTTON);
    world.entity_mut(borg).remove::<MesonVision>();
    super::auto_wash::revoke(world, borg);
}

/// tg `designation`: the current model's name, "Default" before one is chosen.
fn designation(world: &World, borg: Entity) -> String {
    world
        .get::<Cyborg>(borg)
        .and_then(|c| c.model)
        .and_then(|i| world.resource::<Silicons>().0.models.get(i))
        .map_or_else(|| "Default".to_owned(), |m| m.name.clone())
}

/// tg `update_module_innate` -> `updatename`: the new designation replaces the old one in a
/// standard name ("[designation] [braintype]-[identifier]"); another name stays.
fn set_designation(world: &mut World, borg: Entity, old: &str, new: &str) {
    let Some(rest) = world
        .get::<Name>(borg)
        .and_then(|n| n.as_str().strip_prefix(old).map(str::to_owned))
    else {
        return;
    };
    world
        .entity_mut(borg)
        .insert(Name::new(format!("{new}{rest}")));
}

/// tg `ResetModel`: the model's modules go, what its bags hold drops, upgrade boards fall out,
/// and the cyborg is back on the default model, picking again. False when there is nothing to
/// reset or the cyborg is a syndicate one (`/model/syndicate/ResetModel` does nothing).
pub fn reset_model(world: &mut World, borg: Entity) -> bool {
    let Some(&pos) = world.get::<TilePos>(borg) else {
        return false;
    };
    let Some(item) = world.get::<Cyborg>(borg).and_then(|c| c.model_item) else {
        return false;
    };
    let path = world
        .get::<Cyborg>(borg)
        .and_then(|c| c.model)
        .and_then(|i| world.resource::<Silicons>().0.models.get(i))
        .map(|m| m.path.clone())
        .unwrap_or_default();
    if SYNDICATE_MODELS.iter().any(|(p, _)| *p == path) {
        return false;
    }
    stow_held(world, borg, false);
    // `for(var/obj/item/storage/bag in model.contents)`: the bags' contents on the floor.
    let modules: Vec<Entity> = world
        .get::<Stored>(item)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    for module in modules {
        let held: Vec<Entity> = world
            .get::<Stored>(module)
            .map(|s| s.items().to_vec())
            .unwrap_or_default();
        for inner in held {
            crate::storage::take_out(world, inner, pos);
        }
    }
    // `remove_from_upgrades` of the boards about to drop, while the model still exists.
    let boards = world
        .get::<super::chassis::Chassis>(borg)
        .map(|c| c.upgrades.clone())
        .unwrap_or_default();
    for &board in &boards {
        super::borg_upgrades::deactivate(world, borg, board);
    }
    let old_name = designation(world, borg);
    remove_model_item(world, borg);
    set_designation(world, borg, &old_name, "Default");
    if let Some(id) = world
        .get_resource::<IconIndex>()
        .and_then(|i| i.get(ROBOTS_DMI, "robot"))
        && let Some(mut appearance) = world.get_mut::<Appearance>(borg)
    {
        appearance.icon_state = id;
    }
    if let Some(&SiliconRadio(radio)) = world.get::<SiliconRadio>(borg)
        && let Some(mut radio) = world.get_mut::<Radio>(radio)
    {
        radio.channels.clear();
    }
    let boards = world
        .get_mut::<super::chassis::Chassis>(borg)
        .map(|mut c| std::mem::take(&mut c.upgrades))
        .unwrap_or_default();
    for board in boards {
        // Installed one-use boards are spent; the others sit inside the cyborg.
        if world.get_entity(board).is_ok() {
            crate::storage::take_out(world, board, pos);
        }
    }
    if let Some(mut cyborg) = world.get_mut::<Cyborg>(borg) {
        cyborg.model = None;
        cyborg.model_item = None;
    }
    super::borg_upgrades::revert_shell(world, borg);
    let choices = model_choices(world);
    world.entity_mut(borg).insert(ListInput(choices));
    crate::modpc::silicon::logevent(world, borg, "Chassis model has been reset.");
    if let Some(client) = world
        .get::<crate::server::PlayerMob>(borg)
        .map(|p| p.client)
    {
        open_model_choice(world, client, borg);
    }
    true
}

/// tg `model.modules`: what the model holds, the modules out in the slots included.
pub fn model_modules(world: &World, borg: Entity) -> Vec<Entity> {
    let Some(model) = world.get::<Cyborg>(borg).and_then(|c| c.model_item) else {
        return Vec::new();
    };
    let mut modules: Vec<Entity> = world
        .get::<Stored>(model)
        .map(|s| s.items().to_vec())
        .unwrap_or_default();
    if let Some(inventory) = world.get::<Inventory>(borg) {
        modules.extend(inventory.hands.iter().flatten().copied());
    }
    modules.extend(world.get::<ModuleSlots>(borg).and_then(|s| s.spare));
    modules
}

/// A cyborg's slot items in slot order: the left hand, then the right hand and the spare slot.
fn slot_items(inventory: &Inventory, slots: ModuleSlots) -> [Option<Entity>; 3] {
    if slots.third_shown {
        [inventory.hands[0], slots.spare, inventory.hands[1]]
    } else {
        [inventory.hands[0], inventory.hands[1], slots.spare]
    }
}

fn has_free_slot(world: &World, borg: Entity) -> bool {
    match (world.get::<Inventory>(borg), world.get::<ModuleSlots>(borg)) {
        (Some(inventory), Some(&slots)) => slot_items(inventory, slots).contains(&None),
        _ => false,
    }
}

/// tg `activate_module`: the module goes to the first free slot of three. False when it is
/// already out or there is no free slot.
pub fn activate_module(world: &mut World, borg: Entity, module: Entity) -> bool {
    let (Some(inventory), Some(&slots)) =
        (world.get::<Inventory>(borg), world.get::<ModuleSlots>(borg))
    else {
        return false;
    };
    let items = slot_items(inventory, slots);
    if items.contains(&Some(module)) {
        super::chassis::tell_mob(
            world,
            borg,
            Span::Warning,
            "That module is already activated.",
        );
        return false;
    }
    let disabled = world.get::<SlotDamage>(borg).map_or(0, |d| d.disabled);
    if disabled & MODULE_ALL_DISABLED != 0 {
        super::chassis::tell_mob(world, borg, Span::Warning, "All modules are disabled!");
        return false;
    }
    // `is_invalid_module_number(first_free_slot)`: a broken slot counts as no slot.
    let Some(free) = items
        .iter()
        .position(Option::is_none)
        .filter(|&free| free < usable_slots(disabled))
    else {
        super::chassis::tell_mob(world, borg, Span::Warning, "Deactivate a module first!");
        return false;
    };
    world
        .entity_mut(module)
        .remove::<(StoredIn, TilePos)>()
        .insert(CarriedBy(borg));
    // `free` is a slot number; where that slot physically is depends on `third_shown`.
    let in_right_hand = free == if slots.third_shown { 2 } else { 1 };
    if free == 0 || in_right_hand {
        let hand = usize::from(in_right_hand);
        world.get_mut::<Inventory>(borg).expect("checked").hands[hand] = Some(module);
    } else {
        world.get_mut::<ModuleSlots>(borg).expect("checked").spare = Some(module);
    }
    true
}

/// tg `cycle_modules` (swap): the next slot with a module out; none: no change.
pub fn cycle_modules(world: &mut World, borg: Entity) {
    let (Some(inventory), Some(&slots)) =
        (world.get::<Inventory>(borg), world.get::<ModuleSlots>(borg))
    else {
        return;
    };
    let current = match (inventory.active, slots.third_shown) {
        (0, _) => 0,
        (_, false) => 1,
        (_, true) => 2,
    };
    let items = slot_items(inventory, slots);
    if let Some(next) = (1..=2)
        .map(|step| (current + step) % 3)
        .find(|&slot| items[slot].is_some())
    {
        show_slot(world, borg, next);
    }
}

/// tg `toggle_module(module_num)` (keys 1, 2, 3; `slot` from 0): the module out in that slot
/// becomes the active one. An empty slot: no change.
// shortcut: the selected slot's key keeps it selected (tg `deselect_module` leaves no active
// module, which the two-hand `Inventory` cannot express), until a cyborg HUD exists.
pub fn toggle_module(world: &mut World, borg: Entity, slot: usize) {
    let (Some(inventory), Some(&slots)) =
        (world.get::<Inventory>(borg), world.get::<ModuleSlots>(borg))
    else {
        return;
    };
    if slot_items(inventory, slots)
        .get(slot)
        .is_some_and(Option::is_some)
    {
        show_slot(world, borg, slot);
    }
}

/// Makes module slot `next` (0..3) the active hand, moving slot 3 into the right hand when
/// it is the one picked.
fn show_slot(world: &mut World, borg: Entity, next: usize) {
    let (Some(inventory), Some(&slots)) =
        (world.get::<Inventory>(borg), world.get::<ModuleSlots>(borg))
    else {
        return;
    };
    let right = inventory.hands[1];
    let spare = slots.spare;
    if next != 0 && (next == 2) != slots.third_shown {
        world.get_mut::<Inventory>(borg).expect("checked").hands[1] = spare;
        let mut slots = world.get_mut::<ModuleSlots>(borg).expect("checked");
        slots.spare = right;
        slots.third_shown = next == 2;
    }
    world.get_mut::<Inventory>(borg).expect("checked").active = usize::from(next != 0);
}

/// tg `uneq_active` / `drop_all_held_items` for a cyborg: held modules go back into the model.
pub fn stow_held(world: &mut World, borg: Entity, only_active: bool) {
    let Some(model) = world.get::<Cyborg>(borg).and_then(|c| c.model_item) else {
        return;
    };
    let Some(inventory) = world.get::<Inventory>(borg).cloned() else {
        return;
    };
    let hands: Vec<usize> = if only_active {
        vec![inventory.active]
    } else {
        vec![0, 1]
    };
    for hand in hands {
        let Some(item) = inventory.hands[hand] else {
            continue;
        };
        if let Some(mut inv) = world.get_mut::<Inventory>(borg) {
            inv.hands[hand] = None;
        }
        crate::storage::put_inside(world, item, model);
    }
    if only_active {
        return;
    }
    let spare = world.get_mut::<ModuleSlots>(borg).and_then(|mut slots| {
        slots.third_shown = false;
        slots.spare.take()
    });
    if let Some(item) = spare {
        crate::storage::put_inside(world, item, model);
    }
}

/// What a cyborg's inventory action does instead of a human's (`crate::inventory`). `true`:
/// handled (nothing else happens).
pub fn inventory_action(
    world: &mut World,
    client: Entity,
    borg: Entity,
    action: CyborgAction,
) -> bool {
    if world.get::<Cyborg>(borg).is_none() {
        return false;
    }
    let low_power = world.get::<Cyborg>(borg).is_some_and(|c| c.low_power);
    match action {
        CyborgAction::Drop => stow_held(world, borg, true),
        CyborgAction::Back => {
            let model = world.get::<Inventory>(borg).and_then(|i| i.back);
            if let Some(model) = model {
                let held = world
                    .get::<Inventory>(borg)
                    .and_then(Inventory::active_item);
                match held {
                    Some(_) if !has_free_slot(world, borg) => stow_held(world, borg, true),
                    // tg `activate_module` needs charge. The module list opens with a module
                    // out too (a held one would go back with `click_storage`).
                    _ if !low_power => crate::storage::open_view(world, client, borg, model),
                    _ => {}
                }
            } else if world.get::<ListInput>(borg).is_some() && !pick_refused(world, client, borg) {
                // tg's module button (`pick_model`) before a model is chosen.
                open_model_choice(world, client, borg);
            }
        }
        CyborgAction::OtherSlot | CyborgAction::EmptyHandClick => {}
    }
    true
}

/// The inventory actions a cyborg handles itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CyborgAction {
    /// Q: the active module back into the model.
    Drop,
    /// The back slot: the model's storage.
    Back,
    /// Any other equipment slot: a cyborg has none.
    OtherSlot,
    /// An empty-handed click on something: a cyborg picks nothing up (tg `attack_robot`).
    EmptyHandClick,
}

/// tg `handle_robot_cell` -> `use_energy`, per second of the tick: the lamp's
/// `lamp_power_consumption × lamp_intensity` or at least `BORG_MINIMUM_POWER_CONSUMPTION`, not
/// while knocked out; an empty cell turns the lamp off.
fn cell_drain(
    time: Res<Time>,
    mut borgs: Query<(
        Entity,
        &mut Cyborg,
        &Stat,
        Option<&Headlamp>,
        Option<&crate::status_effects::Incapacitation>,
    )>,
    mut stow: Local<Vec<(Entity, bool)>>,
    mut commands: Commands,
) {
    let dt = time.delta_secs_f64();
    for (borg, mut cyborg, stat, lamp, knocked_out) in &mut borgs {
        if *stat == Stat::Dead {
            continue;
        }
        if cyborg.low_power {
            if cyborg.charge > 0.0 {
                cyborg.low_power = false;
            }
            continue;
        }
        if *stat != Stat::Conscious {
            continue;
        }
        if knocked_out.is_some_and(|i| i.knocked_out) {
            continue;
        }
        if cyborg.charge > 0.0 {
            if cyborg.charge <= 0.01 * STANDARD_CELL_CHARGE {
                stow.push((borg, false));
            }
            let lamp = lamp.map_or(0.0, |l| {
                if l.enabled {
                    BORG_LAMP_POWER_CONSUMPTION * f64::from(l.intensity)
                } else {
                    0.0
                }
            });
            let used = (lamp * dt).max(BORG_MINIMUM_POWER_CONSUMPTION * dt);
            cyborg.charge = (cyborg.charge - used).max(0.0);
        } else {
            stow.push((borg, true));
            cyborg.low_power = true;
        }
    }
    for (borg, lamp_off) in stow.drain(..) {
        commands.queue(move |world: &mut World| {
            stow_held(world, borg, false);
            if lamp_off {
                toggle_headlamp(world, borg, true);
            }
        });
    }
}

/// tg `lamp_enabled`, `lamp_functional` and `lamp_intensity` (`toggle_headlamp`), with the
/// light this put on the cyborg's [`Optics`] (another light there is left alone).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Headlamp {
    pub enabled: bool,
    pub functional: bool,
    pub intensity: u8,
    shown: Option<LightSource>,
}

impl Default for Headlamp {
    fn default() -> Self {
        Self {
            enabled: false,
            functional: true,
            intensity: 3,
            shown: None,
        }
    }
}

/// tg `toggle_headlamp(turn_off)`: it switches on only when it works and the cyborg is awake,
/// powered and not an empty shell; anything else switches it off.
pub fn toggle_headlamp(world: &mut World, borg: Entity, turn_off: bool) {
    let Some(lamp) = world.get::<Headlamp>(borg).copied() else {
        return;
    };
    let awake = world.get::<Stat>(borg) == Some(&Stat::Conscious)
        && !crate::status_effects::incapacitation(world, borg).knocked_out;
    let low_power = world.get::<Cyborg>(borg).is_some_and(|c| c.low_power);
    let empty_shell = world
        .get::<super::ai_shell::AiShell>(borg)
        .is_some_and(|s| s.mainframe.is_none());
    let on = !(turn_off || lamp.enabled || !lamp.functional || !awake || low_power || empty_shell);
    if let Some(mut lamp) = world.get_mut::<Headlamp>(borg) {
        lamp.enabled = on;
    }
    super::ai_hud::refresh_lamp_button(world, borg, on);
}

/// tg `smash_headlamp`.
pub fn smash_headlamp(world: &mut World, borg: Entity) {
    let Some(mut lamp) = world.get_mut::<Headlamp>(borg) else {
        return;
    };
    if !lamp.functional {
        return;
    }
    lamp.functional = false;
    if let Some(&pos) = world.get::<TilePos>(borg) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/effects/footstep/glass_step.ogg", 50.0, false),
        );
    }
    toggle_headlamp(world, borg, true);
    super::chassis::tell_mob(
        world,
        borg,
        Span::Danger,
        "Your headlamp is broken! You'll need a human to help replace it.",
    );
}

/// tg robot `on_light_eater` (`COMPONENT_BLOCK_LIGHT_EATER`): a lit headlamp is smashed and
/// nothing else of a cyborg is eaten. True for a cyborg.
pub fn on_light_eater(world: &mut World, food: Entity) -> bool {
    let Some(lamp) = world.get::<Headlamp>(food).copied() else {
        return false;
    };
    if lamp.enabled {
        smash_headlamp(world, food);
    }
    true
}

/// tg `MINIMUM_USEFUL_LIGHT_RANGE`.
const MINIMUM_USEFUL_LIGHT_RANGE: f32 = 1.4;

/// The headlamp's light (tg `toggle_headlamp`'s `set_light_*`): white at `lamp_intensity`
/// while on; a doomsday AI's cyborgs (`lamp_doom`) shine red, and while off still at range 1
/// unless the lamp is broken or the cyborg dead.
fn lamp_light(lamp: &Headlamp, doom: bool, dead: bool) -> Option<LightSource> {
    let range = if lamp.enabled {
        f32::from(lamp.intensity).max(MINIMUM_USEFUL_LIGHT_RANGE)
    } else if lamp.functional && !dead && doom {
        1.0
    } else {
        return None;
    };
    Some(LightSource {
        range,
        power: 1.0,
        color: if doom || !lamp.enabled {
            [0xFF, 0, 0]
        } else {
            [0xFF, 0xFF, 0xFF]
        },
        height: 1.0,
        angle: 360,
        dir: ss13_shared::Dir::South,
        offset: [0, 0],
    })
}

/// The headlamp's light follows its state and the connected AI's doomsday device.
// Cost: per tick one pass over the cyborgs; the light is written only when it changes.
fn headlamp_lights(
    mut borgs: Query<(Entity, &Cyborg, &Stat, &mut Headlamp, Option<&mut Optics>)>,
    dooms: Query<(), With<super::malf_doomsday::Doomsday>>,
    mut commands: Commands,
) {
    for (borg, cyborg, stat, mut lamp, optics) in &mut borgs {
        let doom = cyborg.connected_ai.is_some_and(|ai| dooms.contains(ai));
        let want = lamp_light(&lamp, doom, *stat == Stat::Dead);
        let shown = lamp.shown;
        match optics {
            Some(mut optics) => {
                if optics.light == want {
                    if shown != want {
                        lamp.shown = want;
                    }
                } else if optics.light.is_none() || optics.light == shown {
                    optics.light = want;
                    lamp.shown = want;
                }
            }
            None if want.is_some() => {
                commands.entity(borg).insert(Optics {
                    light: want,
                    ..default()
                });
                lamp.shown = want;
            }
            None => {}
        }
    }
}

/// tg `disabled_modules` and `previous_health` (`updatehealth`, `break_cyborg_slot`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct SlotDamage {
    pub disabled: u8,
    pub previous_health: f32,
}

/// tg `BORG_MODULE_ALL_DISABLED`, `BORG_MODULE_TWO_DISABLED`, `BORG_MODULE_THREE_DISABLED`.
pub const MODULE_ALL_DISABLED: u8 = 1;
pub const MODULE_TWO_DISABLED: u8 = 2;
pub const MODULE_THREE_DISABLED: u8 = 4;

/// tg `is_invalid_module_number(n)`: the slots 1 to this one are usable.
pub fn usable_slots(disabled: u8) -> usize {
    if disabled & MODULE_ALL_DISABLED != 0 {
        0
    } else if disabled & MODULE_TWO_DISABLED != 0 {
        1
    } else if disabled & MODULE_THREE_DISABLED != 0 {
        2
    } else {
        3
    }
}

/// tg `updatehealth`: the slots (1 to 3) that break as health falls to 50%, 0 and -50%, or
/// come back as it rises to them.
pub fn slot_changes(percent: f32, losing: bool) -> Vec<u8> {
    let marks = [(3, 0.5), (2, 0.0), (1, -0.5)];
    marks
        .into_iter()
        .filter(|&(_, mark)| {
            if losing {
                percent <= mark
            } else {
                percent >= mark
            }
        })
        .map(|(slot, _)| slot)
        .collect()
}

fn slot_bit(slot: u8) -> u8 {
    match slot {
        1 => MODULE_ALL_DISABLED,
        2 => MODULE_TWO_DISABLED,
        _ => MODULE_THREE_DISABLED,
    }
}

/// tg `break_cyborg_slot(module_num)`: the module out in it goes back, an alarm. False when it
/// was broken already.
pub fn break_slot(world: &mut World, borg: Entity, slot: u8) -> bool {
    let bit = slot_bit(slot);
    if world
        .get::<SlotDamage>(borg)
        .is_none_or(|d| d.disabled & bit != 0)
    {
        return false;
    }
    stow_slot(world, borg, usize::from(slot - 1));
    if let Some(mut damage) = world.get_mut::<SlotDamage>(borg) {
        damage.disabled |= bit;
    }
    let (alarm, volume) = if slot == 1 {
        ("CRITICAL ERROR: ALL modules OFFLINE.".to_owned(), 75.0)
    } else {
        (
            format!("SYSTEM ERROR: Module {slot} OFFLINE."),
            if slot == 2 { 60.0 } else { 50.0 },
        )
    };
    if let Some(&pos) = world.get::<TilePos>(borg) {
        crate::sound::playsound(
            world,
            crate::sound::PlaySound::new(pos, "sound/machines/warning-buzzer.ogg", volume, true),
        );
    }
    let name = super::chassis::name_of(world, borg);
    crate::medical::visible(
        world,
        borg,
        "",
        &format!("{name} sounds an alarm! \"{alarm}\""),
        Span::Warning,
    );
    super::chassis::tell_mob(world, borg, Span::UserDanger, alarm);
    true
}

/// tg `repair_cyborg_slot(module_num)`.
pub fn repair_slot(world: &mut World, borg: Entity, slot: u8) -> bool {
    let bit = slot_bit(slot);
    let Some(mut damage) = world.get_mut::<SlotDamage>(borg) else {
        return false;
    };
    if damage.disabled & bit == 0 {
        return false;
    }
    damage.disabled &= !bit;
    super::chassis::tell_mob(
        world,
        borg,
        Span::Notice,
        format!("ERROR CLEARED: Module {slot} back online."),
    );
    true
}

/// The module out in slot `slot` (0..3) goes back into the model (tg `deactivate_module`).
fn stow_slot(world: &mut World, borg: Entity, slot: usize) {
    let (Some(model), Some(inventory), Some(&slots)) = (
        world.get::<Cyborg>(borg).and_then(|c| c.model_item),
        world.get::<Inventory>(borg),
        world.get::<ModuleSlots>(borg),
    ) else {
        return;
    };
    let Some(item) = slot_items(inventory, slots)[slot] else {
        return;
    };
    if let Some(mut inventory) = world.get_mut::<Inventory>(borg) {
        for hand in &mut inventory.hands {
            if *hand == Some(item) {
                *hand = None;
            }
        }
    }
    if let Some(mut slots) = world.get_mut::<ModuleSlots>(borg)
        && slots.spare == Some(item)
    {
        slots.spare = None;
    }
    crate::storage::put_inside(world, item, model);
}

/// tg robot `updatehealth`: slots break as the cyborg loses health and are fixed as it heals.
fn slot_damage(
    mut borgs: Query<(Entity, &Health, &mut SlotDamage), (With<Cyborg>, Changed<Health>)>,
    mut commands: Commands,
) {
    for (borg, health, mut damage) in &mut borgs {
        let hp = health.health();
        if hp == damage.previous_health {
            continue;
        }
        let losing = hp < damage.previous_health;
        damage.previous_health = hp;
        let slots = slot_changes(hp / health.max.max(1.0), losing);
        if slots.is_empty() {
            continue;
        }
        commands.queue(move |world: &mut World| {
            for slot in slots {
                if losing {
                    break_slot(world, borg, slot);
                } else {
                    repair_slot(world, borg, slot);
                }
            }
        });
    }
}

/// Marks a cyborg whose `death()` ran.
#[derive(Component, Clone, Copy, Debug)]
pub struct Halted;

/// tg robot `death()`: the journal's "FATAL -- SYSTEM HALT", the cover unlocks, the headlamp
/// goes off and the modules go back.
fn cyborg_deaths(
    borgs: Query<(Entity, &Stat, Has<Halted>), (With<Cyborg>, Changed<Stat>)>,
    mut commands: Commands,
) {
    for (borg, stat, halted) in &borgs {
        if *stat != Stat::Dead {
            if halted {
                commands.entity(borg).remove::<Halted>();
            }
            continue;
        }
        if halted {
            continue;
        }
        commands.queue(move |world: &mut World| {
            if world.get_entity(borg).is_err() {
                return;
            }
            world.entity_mut(borg).insert(Halted);
            crate::modpc::silicon::append_log(world, borg, "FATAL -- SYSTEM HALT");
            if let Some(mut chassis) = world.get_mut::<super::chassis::Chassis>(borg) {
                chassis.locked = false;
            }
            toggle_headlamp(world, borg, true);
            stow_held(world, borg, false);
        });
    }
}

/// tg `ALERT_CHARGE` of `update_cell_hud_icon`: `lowcell` by the fraction left, `emptycell`,
/// `nocell`.
pub fn charge_alert(has_cell: bool, charge: f64, max: f64) -> Option<(&'static str, u8)> {
    if !has_cell {
        return Some(("no_cell", 0));
    }
    let fraction = if max > 0.0 { charge / max } else { 0.0 };
    match fraction {
        f if f >= 0.75 => None,
        f if f >= 0.5 => Some(("low_cell", 1)),
        f if f >= 0.25 => Some(("low_cell", 2)),
        f if f >= 0.01 => Some(("low_cell", 3)),
        _ => Some(("empty_cell", 0)),
    }
}

/// tg `handle_robot_hud_updates` -> `update_cell_hud_icon`, for a cyborg with a player.
fn cell_alerts(
    mut borgs: Query<
        (&Cyborg, &super::chassis::Chassis, &mut Alerts),
        With<crate::server::PlayerMob>,
    >,
) {
    for (cyborg, chassis, mut alerts) in &mut borgs {
        let want = charge_alert(chassis.cell.is_some(), cyborg.charge, cyborg.max_charge);
        let shown = alerts
            .get(AlertCategory::Charge)
            .map(|a| (a.state, a.severity));
        if shown == want {
            continue;
        }
        match want {
            Some((state, severity)) => alerts.throw(AlertCategory::Charge, state, severity),
            None => alerts.clear(AlertCategory::Charge),
        }
    }
}

/// The engineering and saboteur models' `model_traits` hold `TRAIT_NEGATES_GRAVITY`
/// (`crate::spacemove::negates_gravity`).
pub fn model_negates_gravity(world: &World, borg: Entity) -> bool {
    model_path(world, borg).is_some_and(|p| GRAVITY_NEGATING_MODELS.contains(&p))
}

const GRAVITY_NEGATING_MODELS: [&str; 2] = [
    "/obj/item/robot_model/engineering",
    "/obj/item/robot_model/saboteur",
];
/// The models granting `/datum/action/cooldown/borg_meson` (`be_transformed_to`).
const MESON_MODELS: [&str; 2] = [
    "/obj/item/robot_model/engineering",
    "/obj/item/robot_model/miner",
];
/// The meson action's button id.
pub(crate) const MESON_BUTTON: &str = "borg_meson";

fn model_path(world: &World, borg: Entity) -> Option<&str> {
    let index = world.get::<Cyborg>(borg)?.model?;
    world
        .get_resource::<Silicons>()?
        .0
        .models
        .get(index)
        .map(|m| m.path.as_str())
}

/// `/datum/action/cooldown/borg_meson` toggled on: `TRAIT_MESON_VISION`.
#[derive(Component, Clone, Copy, Debug)]
pub struct MesonVision;

/// `borg_meson/Activate`.
pub fn toggle_meson(world: &mut World, borg: Entity) {
    if world.get::<MesonVision>(borg).is_some() {
        world.entity_mut(borg).remove::<MesonVision>();
    } else {
        world.entity_mut(borg).insert(MesonVision);
    }
}

/// `borg_meson/on_initial_sight`: `lighting_color_cutoffs` blended with (5, 15, 5).
const MESON_COLOR_CUTOFFS: [f32; 3] = [5.0, 15.0, 5.0];

/// What a cyborg sees (tg `update_sight` with `TRAIT_MESON_VISION`): turfs through walls, and
/// the meson action's green in the dark. The lighting cutoff stays `LIGHTING_CUTOFF_VISIBLE`:
/// `LIGHTING_CUTOFF_REAL_LOW` (4.5) minus the colour cutoffs' average is below it.
pub fn borg_vision(meson: bool, dead: bool) -> crate::hud::FullscreenHudData {
    if !meson || dead {
        return crate::hud::FullscreenHudData::default();
    }
    crate::hud::FullscreenHudData {
        cutoff: MESON_COLOR_CUTOFFS.map(|c| c / 100.0),
        see_behind: true,
        ..default()
    }
}

/// The player's sight and lighting cutoff follow the meson vision.
// Cost: per tick a few component reads per cyborg with a player.
fn borg_sight(
    mut borgs: Query<
        (
            Entity,
            &crate::server::PlayerMob,
            Has<MesonVision>,
            &Stat,
            Option<&mut crate::hud::FullscreenHudData>,
        ),
        With<Cyborg>,
    >,
    sights: Query<&ss13_net::server::Sight>,
    mut open: MessageWriter<OpenUi>,
    mut commands: Commands,
) {
    for (borg, player, meson, stat, hud) in &mut borgs {
        let dead = *stat == Stat::Dead;
        let data = borg_vision(meson, dead);
        let changed = match hud {
            Some(mut old) => old.set_if_neq(data),
            // The window opens on the first change, once the source exists.
            None => {
                commands
                    .entity(borg)
                    .insert(crate::hud::FullscreenHudData::default());
                false
            }
        };
        if changed {
            open.write(OpenUi::new::<crate::hud::FullscreenHudUi>(
                player.client,
                borg,
                borg,
                "",
            ));
        }
        let want = if meson && !dead {
            ss13_net::server::Sight::SEE_TURFS
        } else {
            0
        };
        if sights.get(player.client).map_or(0, |s| s.0) == want {
            continue;
        }
        if want == 0 {
            commands
                .entity(player.client)
                .try_remove::<ss13_net::server::Sight>();
        } else {
            commands
                .entity(player.client)
                .try_insert(ss13_net::server::Sight(want));
        }
    }
}

fn init_stations(world: &mut World) {
    let mut q = world.query_filtered::<(Entity, &DmObj), With<ss13_world::Mapped>>();
    let stations: Vec<Entity> = q
        .iter(world)
        .filter(|(_, o)| crate::obj_damage::is_under(&o.path, STATION))
        .map(|(e, _)| e)
        .collect();
    for e in stations {
        setup_station(world, e);
    }
}

/// A recharging station's state (map load and `crate::machine_frame`).
pub(crate) fn setup_station(world: &mut World, e: Entity) {
    world.entity_mut(e).insert(RechargeStation {
        open: true,
        occupant: None,
    });
}

/// tg `recharge_station/interact` -> `toggle_open` on an empty-handed click; `close_machine`
/// takes in a cyborg standing on it.
fn station_clicks(world: &mut World, mut clicks: Local<MessageCursor<ClickResolved>>) {
    let clicks: Vec<ClickResolved> = clicks
        .read(world.resource::<Messages<ClickResolved>>())
        .copied()
        .collect();
    for click in clicks {
        let Some(station) = world.get::<RechargeStation>(click.target).copied() else {
            continue;
        };
        if world
            .get::<Inventory>(click.mob)
            .is_some_and(|i| i.active_item().is_some())
        {
            continue;
        }
        // `attack_hand_secondary`: the restock toggle instead of the door.
        if click.modifiers.right {
            toggle_restock(world, click.target);
            continue;
        }
        let new = if station.open {
            // `close_machine`: the last cyborg or human on the tile (`occupant_typecache`).
            let occupant = world
                .resource::<ss13_world::SpatialIndex>()
                .on_tile(click.target_pos)
                .iter()
                .copied()
                .filter(|&e| {
                    world.get::<Cyborg>(e).is_some()
                        || world.get::<crate::human::HumanLook>(e).is_some()
                })
                .last();
            RechargeStation {
                open: false,
                occupant,
            }
        } else {
            RechargeStation {
                open: true,
                occupant: None,
            }
        };
        let mut e = world.entity_mut(click.target);
        e.insert(new);
        if new.open {
            e.remove::<(ss13_world::Density, Restocking)>();
        } else {
            e.insert(ss13_world::Density);
            // `toggle_open`: "defaults to enabled".
            toggle_restock(world, click.target);
        }
    }
}

/// tg `sendmats`: the station restocks its cyborg's material modules from the ore silo.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restocking;

/// The ore silo a station's `remote_materials` links to at map load (the station silo on its
/// z-level, as `crate::science::lathe` links the lathes).
fn station_silo(world: &mut World, station: Entity) -> Option<Entity> {
    let z = world.get::<TilePos>(station)?.z;
    let mut q = world.query_filtered::<(Entity, &TilePos), With<crate::science::lathe::OreSilo>>();
    q.iter(world).find(|(_, p)| p.z == z).map(|(e, _)| e)
}

/// tg `toggle_restock`: right-click (a human's or an AI's) and closing the station.
pub fn toggle_restock(world: &mut World, station: Entity) {
    let Some(state) = world.get::<RechargeStation>(station).copied() else {
        return;
    };
    let say = crate::atmos_machinery::machine_say;
    if world.get::<Restocking>(station).is_some() {
        world.entity_mut(station).remove::<Restocking>();
        say(world, station, "Restocking from ore silo: disabled.");
        return;
    }
    let Some(occupant) = state.occupant.filter(|_| !state.open) else {
        return;
    };
    if world.get::<Cyborg>(occupant).is_none() {
        return;
    }
    if station_silo(world, station).is_none() {
        say(world, station, "Error: ore silo connection offline.");
        return;
    }
    world.entity_mut(station).insert(Restocking);
    say(world, station, "Restocking from ore silo: enabled.");
}

/// `attack_ai_secondary`. True when `target` is a station.
pub fn station_ai_secondary(world: &mut World, target: Entity) -> bool {
    if world.get::<RechargeStation>(target).is_none() {
        return false;
    }
    toggle_restock(world, target);
    true
}

/// tg `recharge_station/RefreshParts`: `5e-3 * tier` per capacitor, times each cell's
/// `maxcharge`, watts.
pub fn recharge_speed(parts: &crate::stock_parts::PartRatings) -> f64 {
    let caps: f64 = parts
        .tiers(crate::stock_parts::PartKind::Capacitor)
        .map(|t| 5e-3 * f64::from(t))
        .sum();
    parts.cells.iter().fold(caps, |speed, max| speed * max)
}

/// tg `SSmachines` `wait`: what `process` gives per tick, here per second / this.
const MACHINE_TICK: f64 = 2.0;
/// `/obj/item/soap/nanotrasen` `uses`: the built-in soap refills up to it.
const BORG_SOAP_USES: u32 = 300;
/// `LIGHT_CHARGE_COEFF`: refill charge per light replacer use.
const LIGHT_CHARGE_COEFF: f64 = 30_000.0;

/// tg `recharge_station/RefreshParts` `repairs`: `servo.tier - 1` per servo.
pub fn station_repairs(parts: Option<&crate::stock_parts::PartRatings>) -> f32 {
    parts.map_or(0, |p| {
        p.tiers(crate::stock_parts::PartKind::Servo)
            .map(|t| t.saturating_sub(1))
            .sum::<u32>()
    }) as f32
}

/// tg `recharge_station/process` -> `COMSIG_PROCESS_BORGCHARGER_OCCUPANT`: a cyborg restocks,
/// is repaired and charged (`robot/charge`), a human's ethereal stomach (at 1/3.5 the rate)
/// and standard MOD core fill. An occupant who left opens the station (`relaymove`).
fn charge_occupants(world: &mut World) {
    let dt = world.resource::<Time>().delta_secs_f64();
    let mut q = world.query::<(
        Entity,
        &RechargeStation,
        &TilePos,
        Has<Unpowered>,
        Option<&crate::stock_parts::PartRatings>,
    )>();
    let stations: Vec<(Entity, Entity, TilePos, bool, f64, f32)> = q
        .iter(world)
        .filter_map(|(e, station, &pos, unpowered, parts)| {
            // A mapped station without refreshed parts has its board's defaults.
            let speed = parts.map_or(RECHARGE_SPEED, recharge_speed);
            Some((
                e,
                station.occupant?,
                pos,
                unpowered,
                speed,
                station_repairs(parts),
            ))
        })
        .collect();
    for (station, occupant, pos, unpowered, speed, repairs) in stations {
        let Some(&at) = world.get::<TilePos>(occupant) else {
            if let Some(mut s) = world.get_mut::<RechargeStation>(station) {
                s.occupant = None;
            }
            continue;
        };
        if at != pos {
            world.entity_mut(station).insert(RechargeStation {
                open: true,
                occupant: None,
            });
            continue;
        }
        if unpowered {
            continue;
        }
        if world.get::<Cyborg>(occupant).is_some() {
            charge_borg(world, occupant, speed, repairs, dt);
        } else {
            charge_human(world, occupant, speed, dt);
        }
    }
}

/// tg `robot/charge`.
fn charge_borg(world: &mut World, borg: Entity, speed: f64, repairs: f32, dt: f64) {
    let Some(cyborg) = world.get::<Cyborg>(borg).cloned() else {
        return;
    };
    if cyborg.model.is_some() && cyborg.charge > 0.0 {
        // `respawn_consumable(src, cell.charge * 0.005)`, then `cell.use` of the same when
        // something was refilled; per machine tick.
        let coeff = cyborg.charge * 0.005 * dt / MACHINE_TICK;
        if respawn_consumable(world, borg, coeff)
            && let Some(mut c) = world.get_mut::<Cyborg>(borg)
        {
            c.charge = (c.charge - coeff).max(0.0);
        }
    }
    if cyborg.model.is_some()
        && let Some(station) = restocking_at(world, borg)
    {
        restock_consumable(world, borg, station);
    }
    // `heal_bodypart_damage(repairs, repairs)`.
    if repairs > 0.0
        && let Some(mut health) = world.get_mut::<Health>(borg)
    {
        let heal = repairs * (dt / MACHINE_TICK) as f32;
        health.adjust(crate::health::DamageType::Brute, -heal);
        health.adjust(crate::health::DamageType::Burn, -heal);
    }
    if let Some(mut c) = world.get_mut::<Cyborg>(borg) {
        c.charge = (c.charge + speed * dt).min(c.max_charge);
    }
}

/// The station restocking `borg`.
fn restocking_at(world: &mut World, borg: Entity) -> Option<Entity> {
    let mut q = world.query_filtered::<(Entity, &RechargeStation), With<Restocking>>();
    q.iter(world)
        .find(|(_, s)| s.occupant == Some(borg))
        .map(|(e, _)| e)
}

/// tg `robot_model/restock_consumable`: each non-renewable material storage takes from the
/// silo; when none needs anything the restock is complete.
// shortcut: cyborgs have no `/datum/robot_energy_storage` yet (their stacks are plain items,
// "Предметы-модули киборгов"), so there is never anything to take and the first tick
// completes; the storages bring the silo draw with them.
fn restock_consumable(world: &mut World, borg: Entity, station: Entity) {
    crate::balloon::balloon_alert(world, borg, station, "restock process complete");
    world.entity_mut(station).remove::<Restocking>();
}

/// The human signal handlers: `stomach/ethereal/charge`, `mod/core/standard/on_borg_charge`.
fn charge_human(world: &mut World, mob: Entity, speed: f64, dt: f64) {
    if let Some(stomach) = crate::power::ethereal::stomach(world, mob)
        && let Some(mut cell) = world.get_mut::<crate::power::ethereal::EtherealStomach>(stomach)
    {
        // "Ethereals don't have NT designed charging ports, so they charge slower."
        cell.adjust_charge(speed * dt / 3.5);
    }
    if let Some(control) = crate::modsuit::server::worn_suit(world, mob)
        && world
            .get::<crate::modsuit::server::ModSuit>(control)
            .and_then(|s| s.core)
            .and_then(|core| world.get::<crate::modsuit::server::ModCore>(core))
            .is_some_and(|c| c.standard)
    {
        crate::modsuit::server::add_charge(world, control, speed * dt);
    }
}

/// tg `robot_model/respawn_consumable` with the janitor, clown and service overrides: true
/// when something was refilled. `coeff` is per machine tick, scaled to this frame.
fn respawn_consumable(world: &mut World, borg: Entity, coeff: f64) -> bool {
    let modules = model_modules(world, borg);
    let path_of = |world: &World, e: Entity| {
        world
            .get::<ss13_mapload::DmItem>(e)
            .map(|i| i.path.clone())
            .unwrap_or_default()
    };
    // The flashes: only a burnt one counts as refilled.
    let mut refilled = modules.iter().any(|&m| {
        world
            .get::<crate::security::Flash>(m)
            .is_some_and(|f| f.burnt_out)
    });
    crate::security::restock_flashes(world, borg);
    for module in modules {
        let path = path_of(world, module);
        let is = |root: &str| crate::obj_damage::is_under(&path, root);
        if world
            .get::<crate::power::lighting::LightReplacer>(module)
            .is_some()
        {
            refilled |= charge_light_replacer(world, module, coeff);
        } else if is("/obj/item/soap/nanotrasen/cyborg") {
            if let Some(mut soap) = world.get_mut::<crate::janitor::Soap>(module)
                && soap.uses < BORG_SOAP_USES
            {
                // `ROUND_UP(initial(soap.uses) / 100) * coeff`, capped at the initial uses.
                let add = (f64::from(BORG_SOAP_USES.div_ceil(100)) * coeff).ceil() as u32;
                soap.uses = (soap.uses + add).min(BORG_SOAP_USES);
                refilled = true;
            }
        } else if is("/obj/item/reagent_containers/spray/cyborg_drying") {
            refilled |= refill(world, module, "/datum/reagent/drying_agent", 5.0 * coeff);
        } else if is("/obj/item/reagent_containers/spray/cyborg_lube") {
            refilled |= refill(world, module, "/datum/reagent/lube", 2.0 * coeff);
        } else if is("/obj/item/reagent_containers/condiment/enzyme") {
            refilled |= refill(
                world,
                module,
                "/datum/reagent/consumable/enzyme",
                2.0 * coeff,
            );
        } else if let Some((max, cost, charge)) = energy_gun(world, module) {
            // `if(!gun.chambered)`: an energy gun's shot is chambered while its cell pays for
            // it, so `recharge_newshot` has nothing more to load.
            refilled |= cost.is_none_or(|c| charge < c);
            // The security model's taser: `cell.give(shot.e_cost * coeff)` while not full.
            if is("/obj/item/gun/energy/e_gun/advtaser/cyborg")
                && let Some(cost) = cost
                && charge < max
                && let Some(mut gun) = world.get_mut::<crate::guns::Gun>(module)
            {
                gun.charge = (gun.charge + cost * coeff).min(max);
                refilled = true;
            }
        }
    }
    refilled
}

/// An energy gun's cell `maxcharge`, its fire mode's `e_cost` and its charge.
fn energy_gun(world: &World, gun: Entity) -> Option<(f64, Option<f64>, f64)> {
    let dm = world.get::<ss13_mapload::DmGun>(gun).filter(|d| d.energy)?;
    let state = world.get::<crate::guns::Gun>(gun)?;
    let cost = dm.shots.get(state.select).map(|s| s.e_cost);
    Some((dm.cell_maxcharge, cost, state.charge))
}

/// `reagents.add_reagent(reagent, amount)` while not full; true when it was not full.
fn refill(world: &mut World, item: Entity, reagent: &str, amount: f64) -> bool {
    let Some(chem) = world
        .get_resource::<crate::chem::Chem>()
        .map(|c| c.0.clone())
    else {
        return false;
    };
    let Some(id) = chem.id(reagent) else {
        return false;
    };
    let Some(mut reagents) = world.get_mut::<crate::chem::Reagents>(item) else {
        return false;
    };
    if reagents.0.total_volume >= reagents.0.maximum_volume {
        return false;
    }
    reagents.0.add_reagent(
        &chem,
        id,
        amount as f32,
        ss13_reagents::DEFAULT_REAGENT_TEMPERATURE,
        None,
        None,
        false,
        false,
    );
    true
}

/// The light replacer's refill charge (`/obj/item/lightreplacer` `charge`).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplacerCharge(pub f64);

/// `lightreplacer/Charge(coeff)` while not full: a use per `LIGHT_CHARGE_COEFF`.
fn charge_light_replacer(world: &mut World, replacer: Entity, coeff: f64) -> bool {
    let Some(state) = world
        .get::<crate::power::lighting::LightReplacer>(replacer)
        .copied()
    else {
        return false;
    };
    if state.uses >= state.max_uses {
        return false;
    }
    let charge = world.get::<ReplacerCharge>(replacer).map_or(0.0, |c| c.0) + coeff;
    let uses = (charge / LIGHT_CHARGE_COEFF).floor();
    world
        .entity_mut(replacer)
        .insert(ReplacerCharge(charge - uses * LIGHT_CHARGE_COEFF));
    if uses > 0.0
        && let Some(mut r) = world.get_mut::<crate::power::lighting::LightReplacer>(replacer)
    {
        // `add_uses`: `clamp(uses + amount, 0, max_uses)`.
        r.uses = (r.uses + uses as u32).min(r.max_uses);
    }
    true
}

/// tg `recharge_station/update_icon_state` and its density.
fn station_looks(
    mut stations: Query<
        (Entity, &RechargeStation, &mut Appearance, Has<Unpowered>),
        Or<(Changed<RechargeStation>, Added<Unpowered>)>,
    >,
    icons: Option<Res<IconIndex>>,
    mut commands: Commands,
) {
    let Some(icons) = icons else {
        return;
    };
    for (e, station, mut appearance, unpowered) in &mut stations {
        let state = if unpowered {
            format!("borgcharger-u{}", u8::from(!station.open))
        } else if station.open {
            "borgcharger0".into()
        } else if station.occupant.is_some() {
            "borgcharger1".into()
        } else {
            "borgcharger2".into()
        };
        if let Some(id) = icons.get(STATION_DMI, &state) {
            appearance.icon_state = id;
        }
        if station.open {
            // `open_machine`: `sendmats = FALSE`.
            commands
                .entity(e)
                .remove::<(ss13_world::Density, Restocking)>();
        }
    }
}

/// Laws follow the AI (tg `lawsync` whenever the AI's laws change), and the cyborg is shown
/// them (`post_lawchange` -> `show_laws`).
fn sync_laws(world: &mut World, mut changed: Local<Vec<Entity>>) {
    let mut ais = world.query_filtered::<&AiCore, Changed<Laws>>();
    changed.extend(ais.iter(world).flat_map(|c| c.connected_robots.clone()));
    for borg in std::mem::take(&mut *changed) {
        if lawsync(world, borg) {
            super::chassis::show_laws(world, borg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_borg(world: &mut World) -> Entity {
        world
            .spawn((
                Cyborg {
                    model: None,
                    model_item: None,
                    charge: 0.0,
                    max_charge: 0.0,
                    low_power: false,
                    connected_ai: None,
                    lawupdate: true,
                },
                Inventory::default(),
                ModuleSlots::default(),
            ))
            .id()
    }

    #[test]
    fn meson_vision_tints_the_dark_green() {
        assert_eq!(
            borg_vision(false, false),
            crate::hud::FullscreenHudData::default()
        );
        assert_eq!(
            borg_vision(true, true),
            crate::hud::FullscreenHudData::default()
        );
        let v = borg_vision(true, false);
        assert_eq!(v.cutoff, [0.05, 0.15, 0.05]);
        assert!(v.see_behind);
    }

    #[test]
    fn station_servos_repair_and_consumables_cost_charge() {
        use crate::stock_parts::{PartKind, PartRatings};
        assert_eq!(station_repairs(None), 0.0);
        let parts = PartRatings {
            parts: vec![(PartKind::Servo, 3), (PartKind::Capacitor, 4)],
            cells: vec![],
        };
        assert_eq!(station_repairs(Some(&parts)), 2.0);

        let mut world = World::new();
        let borg = test_borg(&mut world);
        let model = world.spawn_empty().id();
        let replacer = world
            .spawn(crate::power::lighting::LightReplacer {
                uses: 0,
                max_uses: 20,
                shards: 0,
            })
            .id();
        {
            let mut c = world.get_mut::<Cyborg>(borg).unwrap();
            c.model = Some(0);
            c.model_item = Some(model);
            c.charge = 100_000.0;
            c.max_charge = 200_000.0;
        }
        world.get_mut::<Inventory>(borg).unwrap().hands[0] = Some(replacer);
        let mut health = Health::default();
        health.adjust(crate::health::DamageType::Brute, 10.0);
        health.adjust(crate::health::DamageType::Burn, 10.0);
        world.entity_mut(borg).insert(health);
        // One machine tick: 0.5% of the charge refills the replacer and is used, the station
        // charges 2 s of 1 kW and the servos heal 2 of each.
        charge_borg(&mut world, borg, 1000.0, 2.0, MACHINE_TICK);
        assert_eq!(
            world.get::<Cyborg>(borg).unwrap().charge,
            100_000.0 - 500.0 + 2000.0
        );
        let health = world.get::<Health>(borg).unwrap();
        assert!((health.brute - 8.0).abs() < 0.01, "{}", health.brute);
        assert!((health.burn - 8.0).abs() < 0.01, "{}", health.burn);
        assert_eq!(
            world.get::<ReplacerCharge>(replacer),
            Some(&ReplacerCharge(500.0))
        );
        // A use per `LIGHT_CHARGE_COEFF`.
        assert!(charge_light_replacer(
            &mut world,
            replacer,
            LIGHT_CHARGE_COEFF
        ));
        let r = world
            .get::<crate::power::lighting::LightReplacer>(replacer)
            .unwrap();
        assert_eq!(r.uses, 1);
        assert_eq!(
            world.get::<ReplacerCharge>(replacer),
            Some(&ReplacerCharge(500.0))
        );
        // Full: nothing refilled, no charge used.
        world
            .get_mut::<crate::power::lighting::LightReplacer>(replacer)
            .unwrap()
            .uses = 20;
        let before = world.get::<Cyborg>(borg).unwrap().charge;
        charge_borg(&mut world, borg, 0.0, 0.0, MACHINE_TICK);
        assert_eq!(world.get::<Cyborg>(borg).unwrap().charge, before);
    }

    #[test]
    fn three_module_slots_fill_in_order_and_cycle() {
        let mut world = World::new();
        let borg = test_borg(&mut world);
        let modules: [Entity; 4] = std::array::from_fn(|_| world.spawn(RobotModule).id());
        let [one, two, three, four] = modules;
        for module in [one, two, three] {
            assert!(activate_module(&mut world, borg, module));
        }
        // tg `activate_module`: the first free slot; none left, the module stays stored.
        assert!(!activate_module(&mut world, borg, four));
        assert!(!activate_module(&mut world, borg, one), "already out");
        assert_eq!(
            world.get::<Inventory>(borg).unwrap().hands,
            [Some(one), Some(two)]
        );
        assert_eq!(world.get::<ModuleSlots>(borg).unwrap().spare, Some(three));

        let active = |w: &World| w.get::<Inventory>(borg).unwrap().active_item();
        assert_eq!(active(&world), Some(one));
        cycle_modules(&mut world, borg);
        assert_eq!(active(&world), Some(two));
        cycle_modules(&mut world, borg);
        assert_eq!(active(&world), Some(three), "the third slot is reachable");
        assert_eq!(world.get::<ModuleSlots>(borg).unwrap().spare, Some(two));
        cycle_modules(&mut world, borg);
        assert_eq!(active(&world), Some(one));
    }

    #[test]
    fn number_keys_select_their_module_slot() {
        let mut world = World::new();
        let borg = test_borg(&mut world);
        let one = world.spawn(RobotModule).id();
        let three = world.spawn(RobotModule).id();
        assert!(activate_module(&mut world, borg, one));
        let two = world.spawn(RobotModule).id();
        assert!(activate_module(&mut world, borg, two));
        assert!(activate_module(&mut world, borg, three));
        let active = |w: &World| w.get::<Inventory>(borg).unwrap().active_item();
        toggle_module(&mut world, borg, 2);
        assert_eq!(active(&world), Some(three));
        toggle_module(&mut world, borg, 1);
        assert_eq!(active(&world), Some(two));
        assert_eq!(world.get::<ModuleSlots>(borg).unwrap().spare, Some(three));
        toggle_module(&mut world, borg, 0);
        assert_eq!(active(&world), Some(one));
        // An empty slot (tg `select_module`: nothing there) and a slot past three change nothing.
        let empty = test_borg(&mut world);
        let only = world.spawn(RobotModule).id();
        assert!(activate_module(&mut world, empty, only));
        toggle_module(&mut world, empty, 1);
        toggle_module(&mut world, empty, 5);
        assert_eq!(world.get::<Inventory>(empty).unwrap().active, 0);
    }

    #[test]
    fn cycling_skips_empty_slots_and_a_deleted_spare_is_forgotten() {
        let mut world = World::new();
        world.add_observer(forget_module);
        let borg = test_borg(&mut world);
        let one = world.spawn(RobotModule).id();
        let three = world.spawn(RobotModule).id();
        {
            let mut inventory = world.get_mut::<Inventory>(borg).unwrap();
            inventory.hands[0] = Some(one);
        }
        world.get_mut::<ModuleSlots>(borg).unwrap().spare = Some(three);
        cycle_modules(&mut world, borg);
        assert_eq!(
            world.get::<Inventory>(borg).unwrap().active_item(),
            Some(three),
            "slot 2 is empty"
        );
        // Now slot 3 is in the right hand and the spare slot is slot 2's.
        let two = world.spawn(RobotModule).id();
        world.get_mut::<ModuleSlots>(borg).unwrap().spare = Some(two);
        world.despawn(two);
        assert_eq!(world.get::<ModuleSlots>(borg).unwrap().spare, None);
    }

    #[test]
    fn slots_break_at_half_zero_and_minus_half_health() {
        assert_eq!(slot_changes(0.6, true), Vec::<u8>::new());
        assert_eq!(slot_changes(0.5, true), [3]);
        assert_eq!(slot_changes(-0.2, true), [3, 2]);
        assert_eq!(slot_changes(-0.5, true), [3, 2, 1]);
        assert_eq!(slot_changes(0.0, false), [2, 1]);
        assert_eq!(slot_changes(-0.6, false), Vec::<u8>::new());
        assert_eq!(usable_slots(0), 3);
        assert_eq!(usable_slots(MODULE_THREE_DISABLED), 2);
        assert_eq!(usable_slots(MODULE_THREE_DISABLED | MODULE_TWO_DISABLED), 1);
        assert_eq!(usable_slots(MODULE_ALL_DISABLED), 0);
    }

    #[test]
    fn a_broken_slot_gives_its_module_back_and_takes_none() {
        let mut world = World::new();
        let borg = test_borg(&mut world);
        let model = world.spawn_empty().id();
        world.get_mut::<Cyborg>(borg).unwrap().model_item = Some(model);
        world.entity_mut(borg).insert(SlotDamage {
            disabled: 0,
            previous_health: 100.0,
        });
        let modules: [Entity; 3] = std::array::from_fn(|_| world.spawn(RobotModule).id());
        for module in modules {
            assert!(activate_module(&mut world, borg, module));
        }
        assert!(break_slot(&mut world, borg, 3));
        assert!(!break_slot(&mut world, borg, 3), "broken once");
        assert_eq!(world.get::<ModuleSlots>(borg).unwrap().spare, None);
        assert_eq!(world.get::<StoredIn>(modules[2]).map(|s| s.0), Some(model));
        assert!(
            !activate_module(&mut world, borg, modules[2]),
            "slot 3 is gone"
        );
        assert!(repair_slot(&mut world, borg, 3));
        assert!(activate_module(&mut world, borg, modules[2]));
        assert!(break_slot(&mut world, borg, 1));
        assert_eq!(world.get::<Inventory>(borg).unwrap().hands[0], None);
        assert!(
            !activate_module(&mut world, borg, modules[0]),
            "all modules are disabled"
        );
    }

    #[test]
    fn charge_alerts_follow_tg_thresholds() {
        assert_eq!(charge_alert(false, 0.0, 0.0), Some(("no_cell", 0)));
        assert_eq!(charge_alert(true, 80.0, 100.0), None);
        assert_eq!(charge_alert(true, 75.0, 100.0), None);
        assert_eq!(charge_alert(true, 60.0, 100.0), Some(("low_cell", 1)));
        assert_eq!(charge_alert(true, 30.0, 100.0), Some(("low_cell", 2)));
        assert_eq!(charge_alert(true, 1.0, 100.0), Some(("low_cell", 3)));
        assert_eq!(charge_alert(true, 0.5, 100.0), Some(("empty_cell", 0)));
    }

    #[test]
    fn the_headlamp_lights_only_when_it_can() {
        let mut world = World::new();
        let borg = test_borg(&mut world);
        world
            .entity_mut(borg)
            .insert((Headlamp::default(), Stat::Conscious));
        toggle_headlamp(&mut world, borg, false);
        assert!(world.get::<Headlamp>(borg).unwrap().enabled);
        let lamp = *world.get::<Headlamp>(borg).unwrap();
        let light = lamp_light(&lamp, false, false).unwrap();
        assert_eq!((light.range, light.color), (3.0, [0xFF, 0xFF, 0xFF]));
        toggle_headlamp(&mut world, borg, false);
        assert!(!world.get::<Headlamp>(borg).unwrap().enabled, "toggled off");
        // Low power, a broken lamp: it stays off.
        world.get_mut::<Cyborg>(borg).unwrap().low_power = true;
        toggle_headlamp(&mut world, borg, false);
        assert!(!world.get::<Headlamp>(borg).unwrap().enabled);
        world.get_mut::<Cyborg>(borg).unwrap().low_power = false;
        smash_headlamp(&mut world, borg);
        toggle_headlamp(&mut world, borg, false);
        assert!(!world.get::<Headlamp>(borg).unwrap().enabled);
        // Off: no light, unless the AI's doomsday device runs (red, range 1).
        let off = Headlamp::default();
        assert_eq!(lamp_light(&off, false, false), None);
        let doom = lamp_light(&off, true, false).unwrap();
        assert_eq!((doom.range, doom.color), (1.0, [0xFF, 0, 0]));
        assert_eq!(lamp_light(&off, true, true), None, "not when dead");
    }

    #[test]
    fn the_lamp_drains_the_cell_by_its_intensity() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<Time>();
        let borg = test_borg(&mut world);
        world.entity_mut(borg).insert((
            Stat::Conscious,
            Headlamp {
                enabled: true,
                ..default()
            },
        ));
        world.get_mut::<Cyborg>(borg).unwrap().charge = 1000.0;
        world
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs(1));
        world.run_system_once(cell_drain).unwrap();
        let charge = world.get::<Cyborg>(borg).unwrap().charge;
        assert!((charge - 985.0).abs() < 1e-6, "5 W x 3: {charge}");
    }

    #[test]
    fn the_choice_list_hides_the_other_models() {
        let mut world = World::new();
        let model = |name: &str, hidden| RobotModel {
            name: name.into(),
            hidden,
            ..default()
        };
        world.insert_resource(Silicons(ss13_mapload::silicon::SiliconData {
            models: vec![model("Engineering", false), model("Security", true)],
            ..default()
        }));
        assert_eq!(model_choices(&world).items, ["Engineering"]);
    }

    #[test]
    fn deleted_borgs_and_ais_unlink() {
        let mut world = World::new();
        world.add_observer(forget_borg);
        world.add_observer(forget_ai);
        let ai = world
            .spawn(AiCore {
                eye: Entity::PLACEHOLDER,
                control_disabled: false,
                connected_robots: Vec::new(),
            })
            .id();
        let borg = |world: &mut World| {
            let b = world
                .spawn(Cyborg {
                    model: None,
                    model_item: None,
                    charge: 0.0,
                    max_charge: 0.0,
                    low_power: false,
                    connected_ai: Some(ai),
                    lawupdate: true,
                })
                .id();
            world
                .get_mut::<AiCore>(ai)
                .unwrap()
                .connected_robots
                .push(b);
            b
        };
        let (gone, kept) = (borg(&mut world), borg(&mut world));
        world.despawn(gone);
        assert_eq!(world.get::<AiCore>(ai).unwrap().connected_robots, [kept]);
        world.despawn(ai);
        assert_eq!(world.get::<Cyborg>(kept).unwrap().connected_ai, None);
    }
}
