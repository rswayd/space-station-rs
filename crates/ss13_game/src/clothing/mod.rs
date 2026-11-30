//! Clothing mechanics after tg `code/modules/clothing/`: what worn clothing hides ([`cover`]),
//! clothing that changes while worn ([`toggles`]: masks, jumpsuit styles, toggle suits, hoods),
//! clothing damage ([`damage`]), suit sensors and the crew monitoring console ([`sensors`]),
//! accessories on jumpsuits ([`accessories`]) and the ones with storage, holsters ([`holsters`]).
//!
//! This module holds what both halves share (the crew console window's data, tgui
//! `CrewConsole`), the server plugin and the entry points other modules call: the click chain
//! ([`attack_self`], [`item_interaction`], [`click_alt`], [`click_alt_secondary`]), examine
//! ([`examine_lines`]) and the worn look ([`WornLook`]).

use serde::{Deserialize, Serialize};
use ss13_tgui::UiInterface;

#[cfg(feature = "server")]
pub mod ablative;
#[cfg(feature = "server")]
pub mod accessories;
#[cfg(feature = "server")]
pub mod chameleon;
#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod collar_bomb;
#[cfg(feature = "server")]
pub mod cover;
#[cfg(feature = "server")]
pub mod damage;
#[cfg(feature = "server")]
pub mod envirosuit;
#[cfg(feature = "server")]
pub mod gear;
#[cfg(feature = "server")]
pub mod holsters;
#[cfg(feature = "server")]
pub mod laces;
#[cfg(feature = "server")]
pub mod lasertag;
#[cfg(feature = "server")]
pub mod muzzle;
#[cfg(feature = "server")]
pub mod polymorph_belt;
#[cfg(feature = "server")]
pub mod reactive;
#[cfg(feature = "server")]
pub mod reskin;
#[cfg(feature = "server")]
pub mod secgear;
#[cfg(feature = "server")]
pub mod sensors;
#[cfg(feature = "server")]
pub mod slowdown;
#[cfg(feature = "server")]
pub mod spacesuit;
#[cfg(feature = "server")]
pub mod special_helmets;
#[cfg(feature = "server")]
pub mod toggles;
#[cfg(feature = "server")]
pub mod traits;

#[cfg(feature = "server")]
pub use server::*;

/// tgui `CrewConsole` (`tgui/packages/tgui/interfaces/CrewConsole.tsx`) with BandaStation's map
/// tab (`CrewConsole220`, `mapData` in the static data).
pub struct CrewConsoleUi;

impl UiInterface for CrewConsoleUi {
    const NAME: &'static str = "CrewConsole";
    type Data = CrewConsoleData;
    type StaticData = crate::nanomap::MapUiData;
}

/// `/datum/crewmonitor/ui_data`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrewConsoleData {
    pub sensors: Vec<CrewSensor>,
    /// `HAS_AI_ACCESS(user)`: the tracking column (not ported: always false).
    pub link_allowed: bool,
}

/// One entry of `update_data`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CrewSensor {
    /// `ref`: the mob, for the list's keys.
    pub key: u64,
    /// The ID's `registered_name`, "Unknown" without one.
    pub name: String,
    pub assignment: Option<String>,
    /// The job's sort id (`jobs`); heads of staff are multiples of 10.
    pub ijob: u32,
    /// tg `stat` (`0` conscious .. `4` dead); "alive/dead" sensors give only 0 or 4.
    pub life_status: u8,
    /// Damage from "vitals" sensors and up.
    pub vitals: Option<CrewVitals>,
    /// The area from "tracking" sensors.
    pub area: Option<String>,
    /// BandaStation's `position` x, y, z from "tracking" sensors (the map tab's marker).
    pub pos: Option<ss13_shared::TilePos>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrewVitals {
    pub oxy: i32,
    pub tox: i32,
    pub burn: i32,
    pub brute: i32,
    pub health: i32,
}

#[cfg(feature = "server")]
mod server {
    use bevy::ecs::system::SystemParam;
    use bevy::prelude::*;
    use ss13_mapload::{DmAtom, DmClothing, DmItem, IconIndex};
    use ss13_shared::IconStateId;

    use super::accessories::{self, Accessories};
    use super::{
        chameleon, cover, damage, envirosuit, muzzle, reactive, reskin, secgear, sensors, slowdown,
        toggles,
    };
    use crate::click_handlers::{AddClickHandler, ClickPhase};
    use crate::human::layers::{FACEMASK_LAYER, GLOVES_LAYER, UNIFORM_LAYER};
    use crate::inventory::Inventory;

    pub use super::damage::ClothingJob;

    /// `icons/effects/item_damage.dmi`: the worn damage overlays.
    const ITEM_DAMAGE_DMI: &str = "icons/effects/item_damage.dmi";

    pub struct ClothingPlugin;

    impl Plugin for ClothingPlugin {
        fn build(&self, app: &mut App) {
            app.add_observer(super::holsters::gun_entered)
                .add_observer(super::holsters::gun_exited);
            // Click chain hooks (`crate::click_handlers`).
            app.add_click_handler(ClickPhase::AttackSelf, 3155, |w, c| {
                toggles::attack_self(w, c.client, c.mob, c.target)
                    || super::spacesuit::attack_self(w, c.client, c.mob, c.target)
            })
            // Before the core storage step: a jumpsuit with a holster takes accessories too.
            .add_click_handler(ClickPhase::OtherHand, 480, |w, c| {
                c.held
                    .is_some_and(|held| accessories::attach(w, c.client, c.mob, held, c.target))
            })
            .add_click_handler(ClickPhase::OtherHand, 1255, |w, c| {
                c.held
                    .is_some_and(|held| item_interaction(w, c.client, c.mob, held, c.target))
            })
            .add_click_handler(ClickPhase::HeldOnTarget, 3455, |w, c| {
                c.held
                    .is_some_and(|held| item_interaction(w, c.client, c.mob, held, c.target))
            })
            .add_click_handler(ClickPhase::EmptyHand, 3455, |w, c| {
                sensors::interact(w, c.client, c.mob, c.target)
            })
            .add_click_handler(ClickPhase::AttackSelf, 3159, |w, c| {
                reactive::attack_self(w, c.client, c.mob, c.target)
            })
            .add_click_handler(ClickPhase::OtherHand, 1259, |w, c| {
                c.held.is_some_and(|held| {
                    reactive::shell_interaction(w, c.client, c.mob, held, c.target)
                })
            })
            // Before attacks: the chameleon scanner scans a human in range.
            .add_click_handler(ClickPhase::HeldOnTarget, 219, chameleon::scanner_click)
            .add_click_handler(ClickPhase::HeldOnTarget, 1579, |w, c| {
                c.held.is_some_and(|held| {
                    reactive::shell_interaction(w, c.client, c.mob, held, c.target)
                })
            })
            // The security helmet's straps.
            .add_click_handler(ClickPhase::AttackSelf, 3345, |w, c| {
                secgear::attack_self(w, c.client, c.mob, c.target)
            })
            // A screwdriver or wirecutters on a security mask's restrictor.
            .add_click_handler(ClickPhase::OtherHand, 1495, |w, c| {
                c.held
                    .is_some_and(|held| secgear::tool_act(w, c.client, held, c.target))
            })
            .add_click_handler(ClickPhase::HeldOnTarget, 4275, |w, c| {
                c.held
                    .is_some_and(|held| secgear::tool_act(w, c.client, held, c.target))
            });
            muzzle::build(app);
            reactive::build(app);
            envirosuit::build(app);
            super::collar_bomb::build(app);
            sensors::build(app);
            slowdown::build(app);
            chameleon::build(app);
            toggles::build(app);
            crate::clothing::gear::build(app);
            reskin::build(app);
            super::laces::build(app);
            super::polymorph_belt::build(app);
            super::special_helmets::build(app);
            super::spacesuit::build(app);
        }
    }

    /// tg `item_interaction` of clothing with `held`: an accessory pinned to a jumpsuit, a cable
    /// coil on broken sensors, cloth mending damage.
    pub fn item_interaction(
        world: &mut World,
        client: Entity,
        mob: Entity,
        held: Entity,
        target: Entity,
    ) -> bool {
        accessories::attach(world, client, mob, held, target)
            || sensors::item_interaction(world, client, mob, held, target)
            || damage::item_interaction(world, client, mob, held, target)
            || envirosuit::item_interaction(world, client, mob, held, target)
            || super::spacesuit::item_interaction(world, client, mob, held, target)
    }

    /// tg `click_alt` of clothing: a jumpsuit's style, a toggle suit, a breath mask.
    pub fn click_alt(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
        reskin::click_alt(world, client, mob, item)
            || secgear::click_alt(world, client, mob, item)
            || toggles::rolldown(world, client, mob, item)
            || toggles::toggle_suit(world, client, mob, item)
            || toggles::breath_alt(world, client, mob, item)
            || super::spacesuit::click_alt(world, client, mob, item)
    }

    /// tg `click_alt_secondary` of a jumpsuit: its first accessory comes off.
    pub fn click_alt_secondary(
        world: &mut World,
        client: Entity,
        mob: Entity,
        item: Entity,
    ) -> bool {
        accessories::pop(world, client, mob, item)
    }

    /// tg `attack_self` of clothing.
    pub fn attack_self(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
        toggles::attack_self(world, client, mob, item)
    }

    /// tg `attack_self_secondary` / `attack_hand_secondary` of a jumpsuit: the sensor mode.
    pub fn right_click_slot(world: &mut World, client: Entity, mob: Entity, item: Entity) -> bool {
        sensors::toggle_prompt(world, client, mob, item)
    }

    /// The examine lines of clothing (`/obj/item/clothing/examine` and its subtypes').
    pub fn examine_lines(world: &World, item: Entity, lines: &mut Vec<crate::examine::Line>) {
        // Not clothing in tg either (`/obj/item/polymorph_belt`).
        super::polymorph_belt::examine_lines(world, item, lines);
        if world.get::<DmClothing>(item).is_none() {
            return;
        }
        damage::examine_lines(world, item, lines);
        super::special_helmets::examine_lines(world, item, lines);
        toggles::examine_lines(world, item, lines);
        if accessories::is_jumpsuit(world, item) {
            sensors::examine_lines(world, item, lines);
        }
        accessories::examine_lines(world, item, lines);
        envirosuit::examine_lines(world, item, lines);
        super::spacesuit::examine_lines(world, item, lines);
        super::collar_bomb::examine_lines(world, item, lines);
        super::laces::examine_lines(world, item, lines);
    }

    /// What the worn look needs from the clothing (`crate::inventory`'s `refresh_mobs`).
    #[derive(SystemParam)]
    pub struct WornLook<'w, 's> {
        clothing: Query<'w, 's, &'static DmClothing>,
        accessories: Query<'w, 's, &'static Accessories>,
        items: Query<'w, 's, (&'static DmItem, Option<&'static DmAtom>)>,
        wear: Query<'w, 's, &'static damage::ClothingWear>,
        mod_overlays: Query<'w, 's, &'static crate::modsuit::modules::ModOverlays>,
        forensics: Query<'w, 's, &'static crate::forensics::server::Forensics>,
    }

    impl WornLook<'_, '_> {
        /// The mob's `obscured_slots` from what it wears.
        pub fn obscured(&self, inventory: &Inventory) -> u32 {
            cover::obscured_by(inventory, |e| {
                self.clothing.get(e).map_or(0, |c| c.flags_inv)
            })
        }

        /// The worn clothes' blood (`crate::forensics::server::blood_overlays`), tinted.
        pub fn blood(
            &self,
            shown: &Inventory,
            icons: &IconIndex,
        ) -> Vec<(f32, ss13_shared::Overlay)> {
            crate::forensics::server::blood_overlays(shown, &self.forensics, &self.clothing, icons)
        }

        /// Overlays on top of the worn items of `shown` (the inventory as drawn): the
        /// jumpsuit's accessories and damage, rings on the gloves, a damaged mask.
        pub fn overlays(&self, shown: &Inventory, icons: &IconIndex) -> Vec<(f32, IconStateId)> {
            let mut out = Vec::new();
            let damaged = |e: Entity| {
                self.wear
                    .get(e)
                    .is_ok_and(|w| w.state != damage::Wear::Pristine)
            };
            if let Some(uniform) = shown.uniform {
                if damaged(uniform)
                    && let Some(id) = icons.get(ITEM_DAMAGE_DMI, "damageduniform")
                {
                    out.push((UNIFORM_LAYER - 0.2, id));
                }
                let suit_flags = shown
                    .suit
                    .and_then(|s| self.clothing.get(s).ok())
                    .map_or(0, |c| c.flags_inv);
                let pinned = self
                    .accessories
                    .get(uniform)
                    .map(|a| a.items().to_vec())
                    .unwrap_or_default();
                let states = accessories::worn_states(&pinned, suit_flags, |a| {
                    let (dm, atom) = self.items.get(a).ok()?;
                    Some((dm, atom, self.clothing.get(a).ok()))
                });
                for (dmi, state) in states {
                    if let Some(id) = icons.get(&dmi, &state) {
                        out.push((UNIFORM_LAYER - 0.5, id));
                    }
                }
            }
            // BandaStation `gloves/worn_overlays`: the accessory overlay.
            if let Some(gloves) = shown.gloves {
                let pinned = self
                    .accessories
                    .get(gloves)
                    .map(|a| a.items().to_vec())
                    .unwrap_or_default();
                let states = accessories::worn_states(&pinned, 0, |a| {
                    let (dm, atom) = self.items.get(a).ok()?;
                    Some((dm, atom, self.clothing.get(a).ok()))
                });
                for (dmi, state) in states {
                    if let Some(id) = icons.get(&dmi, &state) {
                        out.push((GLOVES_LAYER - 0.5, id));
                    }
                }
            }
            if let Some(mask) = shown.mask
                && damaged(mask)
                && let Some(id) = icons.get(ITEM_DAMAGE_DMI, "damagedmask")
            {
                out.push((FACEMASK_LAYER - 0.2, id));
            }
            out
        }

        /// MOD module overlays over their part or unit (`standing.layer + 0.1`); a
        /// `mask_worn_overlay` one masked by the item's worn sprite.
        pub fn mod_overlays(
            &self,
            shown: &Inventory,
            icons: &IconIndex,
        ) -> Vec<(f32, ss13_shared::Overlay)> {
            use crate::human::layers::{
                BACK_LAYER, BELT_LAYER, HEAD_LAYER, SHOES_LAYER, SUIT_LAYER,
            };
            use crate::inventory::{BACK_WORN_DMI, SHOES_WORN_DMI};
            let mut out = Vec::new();
            for (item, layer, default_dmi) in [
                (shown.back, BACK_LAYER, BACK_WORN_DMI),
                (shown.belt, BELT_LAYER, "icons/mob/clothing/belt.dmi"),
                (
                    shown.suit,
                    SUIT_LAYER,
                    "icons/mob/clothing/suits/default.dmi",
                ),
                (
                    shown.head,
                    HEAD_LAYER,
                    "icons/mob/clothing/head/default.dmi",
                ),
                (shown.gloves, GLOVES_LAYER, "icons/mob/clothing/hands.dmi"),
                (shown.shoes, SHOES_LAYER, SHOES_WORN_DMI),
            ] {
                let Some(e) = item else {
                    continue;
                };
                let Ok(list) = self.mod_overlays.get(e) else {
                    continue;
                };
                let mask = self.items.get(e).ok().and_then(|(dm, atom)| {
                    crate::inventory::worn_sprite(dm, atom, default_dmi, icons)
                });
                for o in &list.0 {
                    if o.masked && mask.is_none() {
                        continue;
                    }
                    let mut overlay = ss13_shared::Overlay::new(o.icon_state);
                    overlay.color = o.color;
                    overlay.mask = mask.filter(|_| o.masked);
                    out.push((layer - 0.1, overlay));
                }
            }
            out
        }
    }
}
