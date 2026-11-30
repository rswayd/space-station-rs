use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::Dir;

/// Index of an icon state in the asset manifest that server and client both load
/// (built by `ss13_assets`). Replicated instead of `"icons/obj/doors.dmi" + state` strings.
#[derive(Reflect, Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IconStateId(pub u32);

/// Draw order inside a plane, BYOND `layer` semantics (higher draws on top).
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Layer(pub f32);

/// What a client needs to draw an entity, except its direction, which is the separate
/// [`Facing`](crate::Facing) component (absent = south). Replicated; kept small on purpose:
/// extend it through the coordinator when a rendering feature needs a new field.
#[derive(Component, Reflect, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    pub icon_state: IconStateId,
    pub layer: Layer,
    /// Render plane, BYOND `plane` semantics; planes are composited separately (lighting etc.).
    pub plane: i16,
    /// RGBA multiply, `None` = untinted. BYOND `alpha` folds into the 4th byte.
    pub color: Option<[u8; 4]>,
    /// BYOND `pixel_x`/`pixel_y`: sprite offset from the tile in pixels, +y up.
    pub pixel_offset: [i16; 2],
    /// BYOND `transform` turned clockwise by this many degrees around the icon's center, with
    /// overlays (tg `lying_angle`: 90 or 270 for a mob lying down); 0 = upright.
    pub rotation: u16,
    /// BYOND `transform` scaled by this around the icon's center, with overlays (`[1, 1]` =
    /// as drawn; tg grown produce: `potency / 100 + 0.5`). Applied before the rotation.
    pub scale: [f32; 2],
    /// Drawn above the base sprite in list order.
    pub overlays: Vec<Overlay>,
    /// BYOND `mouse_opacity`: whether clicks stop at this atom.
    pub mouse_opacity: MouseOpacity,
    /// BYOND `glide_size` (an appearance var there too), icon pixels per second; 0 = the client's
    /// default step glide. Nonzero: the drawn point, tile plus `pixel_offset`, moves as one at
    /// this rate (tg projectiles: `animate_movement = NO_STEPS`, `pixel_x`/`pixel_y` animated
    /// every tick).
    pub glide: u16,
    /// BYOND `filters`, applied in list order to the base sprite and its overlays as one image.
    pub filters: Vec<Filter>,
    /// BYOND `maptext`, drawn over the sprite; `None` = none.
    pub maptext: Option<Maptext>,
}

/// One BYOND filter of an [`Appearance`].
#[derive(Reflect, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Filter {
    /// `type = "outline"`: a `size`-pixel border of `color` (RGBA) around the opaque pixels
    /// (tg `outline_filter`: heretic blades, cursed mobs, rusted walls).
    Outline {
        size: f32,
        color: [u8; 4],
        /// `animate(filter, alpha = ...)` with `loop = -1`; `None` = steady.
        pulse: Option<AlphaPulse>,
    },
    /// `type = "alpha"` with an icon: drawn only where `mask` (its first frame, facing south)
    /// is opaque, the mask moved by `offset` pixels (+y up); `inverse` (`MASK_INVERSE`): only
    /// where it is not (tg closet contents clipped to the closet while its door closes).
    AlphaMask {
        mask: IconStateId,
        offset: [i16; 2],
        inverse: bool,
    },
    /// `type = "wave"` (tg `wave_filter`, `apply_wibbly_filters`): pixels displaced by a sine
    /// wave of amplitude `size` pixels running along `(x, y)`, whose length is the wavelength
    /// in pixels; `offset` is the phase in wavelengths. `flags & WAVE_SIDEWAYS`: `sideways`.
    Wave {
        x: f32,
        y: f32,
        size: f32,
        offset: FilterCycle,
        sideways: bool,
    },
    /// `type = "rays"` (tg `rays_filter`): `density` rays of `color` (RGBA) and length `size`
    /// pixels out of `center` (pixels from the icon's center, +y up), cut below `threshold`
    /// and shaped by `factor` (BYOND's defaults: `density` 10, `threshold` 0.5, `factor` 0);
    /// `offset` turns the pattern. Drawn over the atom (`FILTER_OVERLAY`, BYOND's default)
    /// unless `underlay`.
    Rays {
        size: f32,
        color: [u8; 4],
        density: f32,
        threshold: f32,
        factor: f32,
        center: [f32; 2],
        offset: FilterCycle,
        underlay: bool,
    },
}

/// A filter's `offset` and its looping `animate`: from `from` to `to` over `cycle_ds`
/// deciseconds, then from `from` again (`loop = -1`); `cycle_ds` 0 = stays at `from`.
#[derive(Reflect, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilterCycle {
    pub from: f32,
    pub to: f32,
    pub cycle_ds: f32,
}

impl FilterCycle {
    pub const fn fixed(offset: f32) -> Self {
        Self {
            from: offset,
            to: offset,
            cycle_ds: 0.0,
        }
    }
}

/// A filter's alpha (a multiplier of its color's, 255 = as is) looping between two values:
/// to `alpha[0]` over `time_ds[0]` deciseconds, then to `alpha[1]` over `time_ds[1]`, again
/// and again (tg `animate(filter, alpha = 110, time = 1.5 SECONDS, loop = -1)` then
/// `animate(alpha = 40, time = 2.5 SECONDS)`).
#[derive(Reflect, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AlphaPulse {
    pub alpha: [u8; 2],
    pub time_ds: [f32; 2],
}

/// BYOND `maptext`: plain text drawn with the atom (tg `MAPTEXT()`: the small pixel font),
/// in a `width` x `height` pixel box whose bottom-left corner is `offset` pixels from the
/// atom's (`maptext_x`/`maptext_y`, +y up; `maptext_width`/`maptext_height`, BYOND's default
/// 32 x 32). Lines wrap at the box's width; what overflows the box is cut.
#[derive(Reflect, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Maptext {
    pub text: String,
    /// RGBA of the text.
    pub color: [u8; 4],
    pub offset: [i16; 2],
    pub width: u16,
    pub height: u16,
    /// `<div align='center'>`: lines centered in the box; else left-aligned.
    pub centered: bool,
    /// `valign` (BYOND's default: top).
    pub valign: MaptextVAlign,
}

/// BYOND maptext `valign`: where the lines sit in the box.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaptextVAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// BYOND `mouse_opacity` (`MOUSE_OPACITY_TRANSPARENT` 0, `MOUSE_OPACITY_ICON` 1,
/// `MOUSE_OPACITY_OPAQUE` 2): a transparent atom is never clicked, clicks go to what is below.
#[derive(Reflect, Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseOpacity {
    Transparent,
    /// Clicked where its icon is opaque (BYOND's default).
    #[default]
    Icon,
    /// Clicked anywhere in its tile, transparent pixels included.
    Opaque,
}

impl MouseOpacity {
    /// The DM value (0, 1, 2); anything else is BYOND's default.
    pub fn from_dm(value: u8) -> Self {
        match value {
            0 => Self::Transparent,
            2 => Self::Opaque,
            _ => Self::Icon,
        }
    }
}

/// One BYOND overlay: an extra sprite drawn with its parent.
#[derive(Reflect, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    pub icon_state: IconStateId,
    /// `None` = the parent's facing.
    pub dir: Option<Dir>,
    /// RGBA multiply (alpha in the 4th byte), `None` = the parent's color.
    pub color: Option<[u8; 4]>,
    /// Pixels relative to the parent's `pixel_offset`, +y up.
    pub pixel_offset: [i16; 2],
    /// BYOND `plane`, `None` = the parent's. Planes from [`LIGHTING_PLANE`] up are not darkened;
    /// [`EMISSIVE_PLANE`] is a mask: where it covers, whatever is drawn below is shown unlit.
    pub plane: Option<i16>,
    /// BYOND direction bits of the parent's facings this overlay is drawn for, `0` = all (tg
    /// crops legs per facing with all-or-nothing masks, `icons/mob/leg_masks.dmi`).
    pub only_dirs: u8,
    /// Clockwise degrees around the tile's center on top of the parent's
    /// [`rotation`](Appearance::rotation) (tg turns a reflector's deflector overlay alone).
    pub rotation: u16,
    /// BYOND `alpha` filter with an icon on the overlay: drawn only where this state (same
    /// direction and frame as the overlay's, aligned at their bottom-left corners) is opaque
    /// (tg MOD modules' `mask_worn_overlay`: a module drawn only over the worn part).
    pub mask: Option<IconStateId>,
    /// BYOND `underlays`: drawn under the parent's base sprite instead of over it, in list order
    /// among the other underlays (tg shoji paper behind the window frame).
    pub below: bool,
}

/// tg `LIGHTING_PLANE`: sprites below it are multiplied by the light, from it up they are not.
pub const LIGHTING_PLANE: i16 = 10;
/// tg `EMISSIVE_PLANE` (`emissive_appearance()`): the overlay's alpha lights what is below it.
pub const EMISSIVE_PLANE: i16 = 13;
/// tg `ABOVE_LIGHTING_PLANE`: drawn as is, above the lighting.
pub const ABOVE_LIGHTING_PLANE: i16 = 25;

impl Overlay {
    /// A plain overlay: the parent's facing, color and plane, no offset.
    pub fn new(icon_state: IconStateId) -> Self {
        Self {
            icon_state,
            dir: None,
            color: None,
            pixel_offset: [0, 0],
            plane: None,
            only_dirs: 0,
            rotation: 0,
            mask: None,
            below: false,
        }
    }

    /// Drawn for facing `dir`. A diagonal counts as its east/west part, the frame BYOND draws for
    /// a 4-direction icon.
    pub fn shown_for(&self, dir: Dir) -> bool {
        let bits = dir as u8;
        let drawn = if bits & 0b1100 != 0 {
            bits & 0b1100
        } else {
            bits
        };
        self.only_dirs == 0 || self.only_dirs & drawn != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dirs_matches_the_drawn_frame() {
        let mut o = Overlay::new(IconStateId(1));
        assert!(Dir::DMI_ORDER.iter().all(|&d| o.shown_for(d)));
        // tg's `right_leg` mask: south, north and east.
        o.only_dirs = Dir::South as u8 | Dir::North as u8 | Dir::East as u8;
        assert!(o.shown_for(Dir::North) && o.shown_for(Dir::East));
        assert!(!o.shown_for(Dir::West));
        assert!(o.shown_for(Dir::NorthEast) && o.shown_for(Dir::SouthEast));
        assert!(!o.shown_for(Dir::NorthWest) && !o.shown_for(Dir::SouthWest));
    }
}
