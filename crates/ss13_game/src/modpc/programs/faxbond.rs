//! FaxBond (`/datum/computer_file/program/faxbond`, `faxnotif.dm`) on a PDA:
//!
//! - the PDA, FaxBond in front, used on a fax subscribes to it (`tap` -> `connect_fax`);
//! - a fax that receives a message tells the messenger of every computer subscribed to it and
//!   not muted (`fax/alert_listeners`): an automated message from "Fax Notificator" through
//!   telecomms ([`super::messenger::deliver_automated`]);
//! - the screen lists the subscriptions with mute and unsubscribe;
//! - a head's PDA comes subscribed to its office fax (`heads/Initialize` with `fax_type`).

use bevy::prelude::*;
use ss13_mapload::DmObj;
use ss13_shared::TilePos;
use ss13_tgui::server::{UiParams, UiReject};

use super::ProgramKind;
use super::station_kinds::StationProgram;
use crate::modpc::pda::ModularComputer;
use crate::modpc::station_ui::{FAXBOND_MUTE, FAXBOND_UNSUBSCRIBE, FaxRow};
use crate::obj_damage::is_under;
use crate::service::{Fax, fax_name};

const PROGRAM: ProgramKind = ProgramKind::Station(StationProgram::FaxBond);

/// `fax_type` of the heads' PDAs.
const HEAD_FAXES: [(&str, &str); 7] = [
    (
        "/obj/item/modular_computer/pda/crew/heads/captain",
        "/obj/machinery/fax/heads/captain",
    ),
    (
        "/obj/item/modular_computer/pda/crew/heads/hop",
        "/obj/machinery/fax/heads/hop",
    ),
    (
        "/obj/item/modular_computer/pda/crew/heads/hos",
        "/obj/machinery/fax/heads/hos",
    ),
    (
        "/obj/item/modular_computer/pda/crew/heads/ce",
        "/obj/machinery/fax/heads/ce",
    ),
    (
        "/obj/item/modular_computer/pda/crew/heads/cmo",
        "/obj/machinery/fax/heads/cmo",
    ),
    (
        "/obj/item/modular_computer/pda/crew/heads/rd",
        "/obj/machinery/fax/heads/rd",
    ),
    (
        "/obj/item/modular_computer/pda/crew/heads/quartermaster",
        "/obj/machinery/fax/heads/qm",
    ),
];

/// One of `connected_faxes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaxLink {
    pub fax: Entity,
    /// `fax_id`.
    pub id: String,
    pub name: String,
    pub area_name: String,
    pub muted: bool,
}

/// `connected_faxes` of the computer's FaxBond.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct FaxBond(pub Vec<FaxLink>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaxBondAct {
    /// `unsubscribe`: a `fax_id`.
    Unsubscribe(String),
    /// `mute`: a `fax_id`.
    Mute(String),
}

pub fn parse(action: &str, params: &UiParams) -> Option<Result<FaxBondAct, UiReject>> {
    let id = || params.get("id").unwrap_or_default().to_owned();
    match action {
        FAXBOND_UNSUBSCRIBE => Some(Ok(FaxBondAct::Unsubscribe(id()))),
        FAXBOND_MUTE => Some(Ok(FaxBondAct::Mute(id()))),
        _ => None,
    }
}

/// `connect_fax`: `fax` joins (or, already there, refreshes) the subscriptions of `pc`.
pub fn connect(world: &mut World, pc: Entity, fax: Entity) -> bool {
    let Some(id) = world.get::<Fax>(fax).map(|f| f.id.clone()) else {
        return false;
    };
    let area_name = world
        .get::<TilePos>(fax)
        .map(|&p| crate::bots::area_name(world, p))
        .unwrap_or_default();
    let link = FaxLink {
        fax,
        id,
        name: fax_name(world, fax),
        area_name,
        muted: false,
    };
    let mut bond = world.get::<FaxBond>(pc).cloned().unwrap_or_default();
    match bond.0.iter_mut().find(|l| l.id == link.id) {
        Some(old) => *old = link,
        None => bond.0.push(link),
    }
    world.entity_mut(pc).insert(bond);
    true
}

/// `tap`: the PDA, FaxBond in front, used on a fax.
pub fn tap(world: &mut World, pda: Entity, target: Entity) -> bool {
    let running = world
        .get::<ModularComputer>(pda)
        .is_some_and(|c| c.enabled && c.active == Some(PROGRAM));
    running && world.get::<Fax>(target).is_some() && connect(world, pda, target)
}

/// `heads/Initialize`: a head's PDA subscribes to its office fax (`fax_type`, exactly that
/// type; the first if a map has several).
pub fn connect_head_fax(world: &mut World, pda: Entity) {
    let Some(computer) = world.get::<ModularComputer>(pda) else {
        return;
    };
    if !computer.programs.contains(&PROGRAM) {
        return;
    }
    let Some(fax_type) = HEAD_FAXES
        .iter()
        .find(|(p, _)| is_under(&computer.path, p))
        .map(|&(_, f)| f)
    else {
        return;
    };
    let mut faxes = world.query_filtered::<(Entity, &DmObj), With<Fax>>();
    let mut found: Vec<Entity> = faxes
        .iter(world)
        .filter(|(_, o)| o.path == fax_type)
        .map(|(e, _)| e)
        .collect();
    found.sort_unstable();
    if let Some(&fax) = found.first() {
        connect(world, pda, fax);
    }
}

/// `ui_data`'s `faxes_info`.
pub fn rows(bond: Option<&FaxBond>) -> Vec<FaxRow> {
    bond.map(|b| {
        b.0.iter()
            .map(|l| FaxRow {
                id: l.id.clone(),
                name: l.name.clone(),
                location: l.area_name.clone(),
                muted: l.muted,
            })
            .collect()
    })
    .unwrap_or_default()
}

/// `ui_act`: unknown ids do nothing (`disconnect_fax`, `if (!fax_info)`).
pub fn apply(world: &mut World, pc: Entity, act: FaxBondAct) -> Result<(), &'static str> {
    let mut bond = world.get::<FaxBond>(pc).cloned().unwrap_or_default();
    match act {
        FaxBondAct::Unsubscribe(id) => bond.0.retain(|l| l.id != id),
        FaxBondAct::Mute(id) => {
            let Some(link) = bond.0.iter_mut().find(|l| l.id == id) else {
                return Err("not a connected fax");
            };
            link.muted = !link.muted;
        }
    }
    world.entity_mut(pc).insert(bond);
    Ok(())
}

/// `fax/alert_listeners`: every FaxBond subscribed to `fax`, not muted, on a computer with a
/// messenger gets the automated message.
pub fn fax_received(world: &mut World, fax: Entity, sender: &str) {
    let mut q = world.query::<(Entity, &ModularComputer, &FaxBond)>();
    let mut targets: Vec<Entity> = q
        .iter(world)
        .filter(|(_, c, b)| {
            c.programs.contains(&PROGRAM)
                && c.programs.contains(&ProgramKind::Messenger)
                && b.0.iter().any(|l| l.fax == fax && !l.muted)
        })
        .map(|(e, _, _)| e)
        .collect();
    if targets.is_empty() {
        return;
    }
    targets.sort_unstable();
    let text = format!(
        "Your fax {} has received a new message from {sender}",
        fax_name(world, fax)
    );
    for pda in targets {
        super::messenger::deliver_automated(
            world,
            fax,
            pda,
            "Fax Notificator",
            "PDA Program",
            &text,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modpc::programs::messenger::Messenger;

    const CAPTAIN_PDA: &str = "/obj/item/modular_computer/pda/crew/heads/captain";
    const CAPTAIN_FAX: &str = "/obj/machinery/fax/heads/captain";

    fn fax(world: &mut World, id: &str, path: &str) -> Entity {
        world
            .spawn((
                Fax {
                    id: id.to_owned(),
                    loaded: None,
                    visible: true,
                },
                DmObj {
                    path: path.to_owned(),
                    ..default()
                },
            ))
            .id()
    }

    fn captain_pda(world: &mut World) -> Entity {
        let mut pc = ModularComputer::pda(CAPTAIN_PDA, "PDA");
        pc.enabled = true;
        world.spawn((pc, Messenger::default())).id()
    }

    fn notices(world: &World, pda: Entity) -> Vec<String> {
        world
            .get::<Messenger>(pda)
            .unwrap()
            .chats
            .iter()
            .flat_map(|c| c.messages.iter().map(|m| m.message.clone()))
            .collect()
    }

    #[test]
    fn a_head_pda_subscribes_to_its_fax_and_hears_of_its_messages() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let other = fax(&mut world, "1", "/obj/machinery/fax");
        let office = fax(&mut world, "2", CAPTAIN_FAX);
        let pda = captain_pda(&mut world);
        assert!(
            world
                .get::<ModularComputer>(pda)
                .unwrap()
                .programs
                .contains(&PROGRAM)
        );
        connect_head_fax(&mut world, pda);
        let bond = world.get::<FaxBond>(pda).unwrap().clone();
        assert_eq!(bond.0.len(), 1);
        assert_eq!(bond.0[0].fax, office);

        // A message to another fax says nothing; one to the office fax notifies.
        fax_received(&mut world, other, "Central Command");
        assert!(notices(&world, pda).is_empty());
        fax_received(&mut world, office, "Central Command");
        assert_eq!(
            notices(&world, pda),
            ["Your fax Unregistered fax 2 has received a new message from Central Command"]
        );

        // Muted: nothing more; unsubscribed: gone.
        apply(&mut world, pda, FaxBondAct::Mute("2".into())).unwrap();
        assert!(rows(world.get::<FaxBond>(pda))[0].muted);
        fax_received(&mut world, office, "Central Command");
        assert_eq!(notices(&world, pda).len(), 1);
        assert!(apply(&mut world, pda, FaxBondAct::Mute("9".into())).is_err());
        apply(&mut world, pda, FaxBondAct::Unsubscribe("2".into())).unwrap();
        assert!(rows(world.get::<FaxBond>(pda)).is_empty());
    }

    #[test]
    fn tap_subscribes_only_with_faxbond_in_front() {
        let mut world = World::new();
        world.init_resource::<Time>();
        let target = fax(&mut world, "5", "/obj/machinery/fax");
        let pda = captain_pda(&mut world);
        assert!(!tap(&mut world, pda, target));
        world.get_mut::<ModularComputer>(pda).unwrap().active = Some(PROGRAM);
        assert!(!tap(&mut world, pda, pda), "not a fax");
        assert!(tap(&mut world, pda, target));
        // Tapped again: still one subscription.
        assert!(tap(&mut world, pda, target));
        assert_eq!(rows(world.get::<FaxBond>(pda)).len(), 1);
        assert_eq!(rows(world.get::<FaxBond>(pda))[0].id, "5");
    }
}
