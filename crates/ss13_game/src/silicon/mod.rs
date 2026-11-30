//! Silicons and cameras, after tg `/mob/living/silicon` (`code/modules/mob/living/silicon/`):
//!
//! - [`cameras`] (server): security cameras, `SScameras` chunks, the camera console;
//!   [`camera_advanced`] (server): the advanced camera console and its eye; [`mob_cameras`]
//!   (server): cameras carried by mobs (bodycams, a live broadcast camera);
//! - [`ai`] (server): the AI in its core, its eye, AI clicks on doors and APCs; [`ai_power`]
//!   (server): the core's power loss and restore routine; [`ai_hud`] (server): the AI's and
//!   cyborgs' HUD buttons, VOX announcements, the core display; [`ai_track`] (server): camera
//!   tracking; [`ai_shell`] (server): AI shells; [`ai_upgrades`] (server): rack upgrade modules; [`ai_status`] (server): the AI's Status tab lines and its connected cyborgs;
//! - [`alarms`] (server): station alarms, their silicon listeners and the alert console;
//! - [`cyborg`] (server): cyborgs, their models, cell and the recharging station;
//!   [`chassis`] (server): the cover and its lock, the cell slot, emags, lockdown, the
//!   cyborg's law display; [`auto_wash`] (server): the janitor cyborg's auto-wash;
//!   [`borg_upgrades`] (server): upgrade boards; [`robotics`] (server):
//!   the robotics control console;
//! - [`laws`] (server): lawsets, the round default, lawsync; [`law_rack`] (server): law racks,
//!   their modules and the silicons linked to them; [`state_laws`] (server): stating laws aloud,
//!   the automatic announcement channel; [`law_change`] (server): BandaStation's AI law change
//!   request to the admins;
//! - [`malf`] (server): the malfunctioning AI, its APC hacks and shunting; [`malf_modules`]
//!   (server): its module picker and modules;
//! - [`ai_core`] (server): the AI core structure, its construction around a brain processor;
//!   [`ai_defense`] (server): tools, emags, blobs and blasts on the AI mob itself;
//!   [`aicard`] (server): the intelliCard; [`ai_fixer`] (server): the AI integrity restorer; [`ai_slipper`] (server): the foam dispenser;
//!   [`holopad`] (server): holopads, the AI's hologram;
//! - [`interact`] (server): silicons opening machine windows (`attack_ai`), their window
//!   status; [`airlock`] (server): the airlock's `AiAirlock` window;
//! - [`ui`]: the windows' data both halves share; [`client`] (client) draws the camera view's
//!   static, the camera console and the list input.
//!
//! What every silicon shares (here): no lungs, stomach or reagents (`crate::breath`,
//! `crate::hunger`, `crate::chem` skip [`Silicon`]), brute and burn only, no crit: tg
//! `/mob/living/silicon/robot/update_stat` and the AI's die at `-maxHealth` and are conscious
//! until then; the binary chat (`:b`, tg `robot_talk`); a built-in radio
//! (`crate::radio::BuiltInRadio`).
//! - [`mmi`] (server): brain processors (the MMI, positronic brains) and cyborgs built from an
//!   endoskeleton around one.
//! - [`pai`] (server): personal AIs, their cards, holochassis, software and door jack.
//! - [`drones`] (server): maintenance drones, their shells, laws and drone chat;
//!   [`drone_dispenser`] (server): the drone shell dispensers.
// shortcut: a dead cyborg stays where it died, inert; no gibbing, debris or MMI ejection (the
// AI's: [`ai_defense`]), see docs/parity/silicon/cyborgs.md. The deathgasp (`message_AI`,
// `message_robot`, `death_sound`): `crate::health`. EMPs: `crate::emp::mobs`.

#[cfg(feature = "server")]
pub mod ai;
#[cfg(feature = "server")]
pub mod ai_core;
#[cfg(feature = "server")]
pub mod ai_defense;
#[cfg(feature = "server")]
pub mod ai_fixer;
#[cfg(feature = "server")]
pub mod ai_hud;
#[cfg(feature = "server")]
pub mod ai_power;
#[cfg(feature = "server")]
pub mod ai_shell;
#[cfg(feature = "server")]
pub mod ai_slipper;
#[cfg(feature = "server")]
pub mod ai_status;
#[cfg(feature = "server")]
pub mod ai_track;
#[cfg(feature = "server")]
pub mod ai_upgrades;
#[cfg(feature = "server")]
pub mod aicard;
#[cfg(feature = "server")]
pub mod airlock;
#[cfg(feature = "server")]
pub mod alarms;
#[cfg(feature = "server")]
pub mod auto_wash;
#[cfg(feature = "server")]
pub mod borg_upgrades;
#[cfg(feature = "server")]
pub mod camera_advanced;
#[cfg(feature = "server")]
pub mod cameras;
#[cfg(feature = "server")]
pub mod chassis;
#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod cyborg;
#[cfg(feature = "server")]
pub mod drone_dispenser;
#[cfg(feature = "server")]
pub mod drones;
#[cfg(feature = "server")]
pub mod holopad;
#[cfg(feature = "server")]
pub mod interact;
#[cfg(feature = "server")]
pub mod law_change;
#[cfg(feature = "server")]
pub mod law_rack;
#[cfg(feature = "server")]
pub mod laws;
#[cfg(feature = "server")]
pub mod malf;
#[cfg(feature = "server")]
pub mod malf_doomsday;
#[cfg(feature = "server")]
pub mod malf_modules;
#[cfg(feature = "server")]
pub mod mmi;
#[cfg(feature = "server")]
pub mod mob_cameras;
#[cfg(feature = "server")]
pub mod pai;
#[cfg(feature = "server")]
pub mod robotics;
#[cfg(feature = "server")]
pub mod state_laws;
pub mod ui;

#[cfg(feature = "server")]
pub use server::*;

#[cfg(feature = "server")]
mod server {
    use bevy::prelude::*;
    use ss13_chat::server::{Listeners, SaySystems, Spoke};
    use ss13_chat::speech::{BinaryCapable, EarsWorn, RadioTarget};
    use ss13_mapload::MapLoadPlugin;
    use ss13_mapload::jobs::Job;
    use ss13_mapload::silicon::{SILICON_FILE, SiliconData};
    use ss13_net::chat::server::SendChat;
    use ss13_net::server::{ControlledEntity, SeeInvisible, Sight, Viewer};
    use ss13_shared::TilePos;
    use ss13_shared::chat::{ChatChannel, ChatMessage, ChatSegment, Span};
    use ss13_tgui::server::{AppTguiExt, ServerUi, UiParams, UiReject};

    use super::laws::Laws;
    use super::ui::{ListInputStatic, ListInputUi, SUBMIT};
    use crate::ghost::Ghost;
    use crate::health::{Health, HealthSystems, Stat};
    use crate::radio::{BuiltInRadio, Radio, RadioKind, SiliconRadio};
    use crate::server::{MoveQueue, PlayerMob, Players};

    /// tg `issilicon`: on AIs and cyborgs.
    #[derive(Component, Clone, Copy, Debug, Default)]
    pub struct Silicon;

    /// The lawsets and cyborg models from `ss13-mapload convert` (`<assets>/silicon.ron`).
    #[derive(Resource, Clone, Debug, Default)]
    pub struct Silicons(pub SiliconData);

    pub struct SiliconServerPlugin;

    impl Plugin for SiliconServerPlugin {
        fn build(&self, app: &mut App) {
            app.init_resource::<Silicons>()
                .register_ui::<ListInputWindow>()
                .add_plugins((
                    super::cameras::CamerasPlugin,
                    super::ai::AiPlugin,
                    super::ai_power::AiPowerPlugin,
                    super::alarms::AlarmsPlugin,
                    super::ai_hud::AiHudPlugin,
                    super::cyborg::CyborgPlugin,
                    super::chassis::ChassisPlugin,
                    super::robotics::RoboticsPlugin,
                    super::interact::SiliconInteractPlugin,
                    super::airlock::AiAirlockPlugin,
                    super::law_rack::LawRackPlugin,
                    super::ai_track::AiTrackPlugin,
                    super::malf::MalfPlugin,
                    super::mmi::MmiPlugin,
                ))
                .add_plugins((
                    super::ai_core::AiCorePlugin,
                    super::ai_defense::AiDefensePlugin,
                    super::aicard::AiCardPlugin,
                    super::ai_fixer::AiFixerPlugin,
                    super::ai_upgrades::AiUpgradesPlugin,
                    super::ai_shell::AiShellPlugin,
                    super::ai_slipper::AiSlipperPlugin,
                    super::holopad::HolopadPlugin,
                    super::pai::PaiPlugin,
                    super::camera_advanced::CameraAdvancedPlugin,
                    super::mob_cameras::MobCamerasPlugin,
                    super::state_laws::StateLawsPlugin,
                    super::law_change::LawChangePlugin,
                    super::drones::DronesPlugin,
                    super::drone_dispenser::DroneDispenserPlugin,
                ))
                .add_systems(PreStartup, load_data)
                .add_systems(
                    Update,
                    (
                        silicon_stat.before(HealthSystems),
                        binary_chat.after(SaySystems),
                    ),
                );
        }
    }

    fn load_data(world: &mut World) {
        let Some(path) = world
            .get_resource::<MapLoadPlugin>()
            .map(|m| m.assets.join(SILICON_FILE))
        else {
            return;
        };
        match SiliconData::read(&path) {
            Ok(data) => {
                info!(
                    "silicons: {} lawsets, {} cyborg models",
                    data.lawsets.len(),
                    data.models.len()
                );
                world.insert_resource(Silicons(data));
            }
            Err(e) if ss13_data::exists(&path) => error!("{e:#}"),
            Err(_) => warn!("no {SILICON_FILE} (rerun `ss13-mapload convert`): default laws only"),
        }
    }

    /// tg `/datum/job/ai`, `/datum/job/cyborg`: their bodies are silicons. `None` for other
    /// jobs.
    pub(crate) fn join(
        world: &mut World,
        client: Entity,
        job: usize,
        def: &Job,
        name: &str,
        latejoin: bool,
    ) -> Option<Entity> {
        match def.path.as_str() {
            "/datum/job/ai" => super::ai::join(world, client, job, name, latejoin),
            "/datum/job/cyborg" => super::cyborg::join(world, client, job, latejoin),
            _ => None,
        }
    }

    /// `client` now controls `mob` at `pos` (the replication viewer and the step numbering
    /// follow); its previous body is despawned.
    pub(crate) fn attach_client(world: &mut World, client: Entity, mob: Entity, pos: TilePos) {
        let old = world.resource::<Players>().mob(client);
        let queue = old
            .and_then(|o| world.get::<MoveQueue>(o))
            .map(MoveQueue::continued)
            .unwrap_or_default();
        world.entity_mut(mob).insert((PlayerMob { client }, queue));
        world
            .entity_mut(client)
            // A ghost's sight does not come along into a body.
            .remove::<(SeeInvisible, Sight)>()
            .insert((Viewer::new(pos), ControlledEntity(mob)));
        world.resource_mut::<Players>().set_mob(client, mob);
        if let Some(old) = old.filter(|&o| o != mob) {
            world.try_despawn(old).ok();
        }
    }

    /// A built-in radio for `listener` (tg `/obj/item/radio/headset/silicon/ai`,
    /// `/obj/item/radio/borg`): Common plus `channels`, all listened to.
    pub(crate) fn give_radio(world: &mut World, listener: Entity, channels: &[String]) {
        let radio = world
            .spawn((
                Radio {
                    kind: RadioKind::Headset,
                    on: true,
                    frequency: ss13_chat::radio::FREQ_COMMON,
                    broadcasting: true,
                    listening: true,
                    canhear_range: 0,
                    special_channels: 0,
                    channels: channels.iter().map(|c| (c.clone(), true)).collect(),
                    tx_cut: false,
                },
                BuiltInRadio { listener },
                Name::new("integrated radio"),
                ChildOf(listener),
            ))
            .id();
        world
            .entity_mut(listener)
            .insert((SiliconRadio(radio), EarsWorn, BinaryCapable));
        give_languages(world, listener);
    }

    /// `initial_language_holder = /datum/language_holder/synthetic/silicon`: Common, Uncommon
    /// and Encoded Audio Language, and 66% of every roundstart species language.
    pub(crate) fn give_languages(world: &mut World, body: Entity) {
        use ss13_chat::language::{LanguageHolder, LanguageSource, Preset};
        let preset =
            Preset::of_path("/datum/language_holder/synthetic/silicon").unwrap_or_default();
        let mut holder = LanguageHolder::from_preset(&preset, LanguageSource::Atom);
        for language in crate::species::uncommon_roundstart_languages() {
            holder.grant_partial(language, 66, LanguageSource::Atom);
        }
        world.entity_mut(body).insert(holder);
    }

    /// tg `/mob/living/silicon/proc/show_laws`.
    pub fn laws_message(laws: &Laws) -> ChatMessage {
        let mut text = String::new();
        for line in laws.law_list(true) {
            text.push('\n');
            text.push_str(&line);
        }
        ChatMessage {
            channel: ChatChannel::Local,
            segments: vec![
                ChatSegment::new(Span::Bold, "Подчиняйтесь этим законам:"),
                ChatSegment::new(Span::Plain, text),
            ],
        }
    }

    pub(crate) fn show_laws(world: &mut World, client: Entity, laws: &Laws) {
        world.write_message(SendChat {
            clients: vec![client],
            message: laws_message(laws),
        });
    }

    pub(crate) fn notice(world: &mut World, client: Entity, span: Span, text: impl Into<String>) {
        world.write_message(SendChat {
            clients: vec![client],
            message: ChatMessage::simple(ChatChannel::Local, span, text),
        });
    }

    /// Silicons take no toxin damage, only the AI oxygen damage, and they have no crit (tg
    /// robot and AI `update_stat`: dead at `-maxHealth`, conscious above).
    fn silicon_stat(
        mut mobs: Query<
            (&mut Health, &mut Stat, Has<super::ai::AiCore>),
            (With<Silicon>, Or<(Changed<Health>, Changed<Stat>)>),
        >,
    ) {
        for (mut health, mut stat, ai) in &mut mobs {
            // tg `/mob/living/silicon/adjust_oxy_loss`: the AI takes it (a dead backup battery).
            if health.tox != 0.0 || (health.oxy != 0.0 && !ai) {
                health.tox = 0.0;
                if !ai {
                    health.oxy = 0.0;
                }
            }
            let wanted = if *stat == Stat::Dead || health.health() <= -health.max {
                Stat::Dead
            } else {
                Stat::Conscious
            };
            stat.set_if_neq(wanted);
        }
    }

    /// tg `robot_talk`: every binary-capable mob reads `Robotic Talk, Name "..."`, ghosts too.
    /// Drones have their own chat on `:b` (`super::drones`) and do not hear this one.
    fn binary_chat(
        mut spoken: MessageReader<Spoke>,
        hearers: Query<Entity, (With<BinaryCapable>, Without<super::drones::Drone>)>,
        drones: Query<(), With<super::drones::Drone>>,
        ghosts: Query<Entity, With<Ghost>>,
        designations: Query<&super::ai::AiEye>,
        listeners: Res<Listeners>,
        mut chat: MessageWriter<SendChat>,
    ) {
        for spoke in spoken.read() {
            if spoke.radio != Some(RadioTarget::Binary) || drones.contains(spoke.speaker) {
                continue;
            }
            let clients: Vec<Entity> = hearers
                .iter()
                .chain(ghosts.iter())
                .filter_map(|e| listeners.client_of(e))
                .collect();
            let job = if designations.contains(spoke.speaker) {
                "ИИ"
            } else {
                "Киборг"
            };
            info!(target: "say", "binary {} ({job}): {}", spoke.name, spoke.text);
            chat.write(SendChat {
                clients,
                message: binary_message(&spoke.name, spoke.verb, &spoke.text),
            });
        }
    }

    /// `span_binarysay("Robotic Talk, [name] [messagepart]")`, BandaStation's translation.
    pub fn binary_message(name: &str, verb: &str, text: &str) -> ChatMessage {
        ChatMessage {
            channel: ChatChannel::Radio,
            segments: vec![
                ChatSegment::new(Span::BinarySay, "Робоболтовня, "),
                ChatSegment::new(Span::Name, name),
                ChatSegment::new(Span::BinarySay, format!(" {verb}, \"")),
                ChatSegment::new(Span::BinarySay, text),
                ChatSegment::new(Span::BinarySay, "\""),
            ],
        }
    }

    /// The server side of `ListInputModal` (tg `tgui_input_list`): the source holds the
    /// choices, the act names one of them.
    pub struct ListInputWindow;

    impl ss13_tgui::UiInterface for ListInputWindow {
        const NAME: &'static str = ListInputUi::NAME;
        type Data = ();
        type StaticData = ListInputStatic;
    }

    /// On a window source: the list it offers.
    #[derive(Component, Clone, Debug, Default)]
    pub struct ListInput(pub ListInputStatic);

    impl ServerUi for ListInputWindow {
        type Source = &'static ListInput;
        type UserParam = ();
        type Act = String;

        fn static_data(source: &ListInput) -> ListInputStatic {
            source.0.clone()
        }

        fn data(_: &ListInput, _: Entity, _: &()) {}

        fn parse_act(action: &str, params: &UiParams) -> Result<String, UiReject> {
            if action != SUBMIT {
                return Err(UiReject::UnknownAction);
            }
            params
                .get("entry")
                .map(str::to_owned)
                .ok_or_else(|| UiReject::BadParams("entry: missing".into()))
        }
    }
}
