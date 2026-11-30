//! Server helpers for BYOND `maptext` ([`Maptext`] on [`Appearance`]): tg's `MAPTEXT()` text and
//! the two lines of a status display (`/obj/machinery/status_display`, `update_message`).
//!
//! Writers set the text through [`set`], which touches the `Appearance` only when the text
//! differs, so replication sees a change only when the shown value changes.
// shortcut: a status display line wider than its screen (`MAX_STATIC_WIDTH`) does not scroll as
// tg's marquee; both lines share one colour (tg colours a `-header-` line apart); add per-line
// spans and an animated offset to `Maptext` if the long messages matter.

use bevy::prelude::*;
use ss13_shared::{Appearance, Maptext, MaptextVAlign};

/// The `.maptext` class colour (white).
pub const WHITE: [u8; 4] = [255, 255, 255, 255];
/// BYOND's default `maptext_width`.
pub const DEFAULT_WIDTH: u16 = 32;
/// `COLOR_DISPLAY_BLUE`, `COLOR_DISPLAY_PURPLE`: a status display's `text_color` and
/// `header_text_color`.
pub const DISPLAY_BLUE: [u8; 4] = [0x22, 0xCC, 0xFF, 0xFF];
pub const DISPLAY_PURPLE: [u8; 4] = [0x5D, 0x5D, 0xFC, 0xFF];
/// `LINE1_X`, `LINE1_Y`: the first line's box; the second (`LINE2_Y`, 7 pixels lower) is the
/// next line of the same text.
const LINES_OFFSET: [i16; 2] = [1, -4];
/// BYOND's default `maptext_height`.
pub const DEFAULT_HEIGHT: u16 = 32;

/// tg `MAPTEXT(text)`: white, left-aligned at the top of a `width` x 32 box at `offset`
/// (`maptext_x`, `maptext_y`).
pub fn plain(text: impl Into<String>, offset: [i16; 2], width: u16) -> Maptext {
    Maptext {
        text: text.into(),
        color: WHITE,
        offset,
        width,
        centered: false,
        height: DEFAULT_HEIGHT,
        valign: MaptextVAlign::Top,
    }
}

/// `status_display/update_overlays` for `set_messages(line1, line2)`: both lines upper-cased
/// and centred in the screen; `None` when both are empty (the screen goes dark).
/// `header` colours the lines when the first one is a `-header-` (`header_regex`).
pub fn status_lines(line1: &str, line2: &str, text: [u8; 4], header: [u8; 4]) -> Option<Maptext> {
    if line1.is_empty() && line2.is_empty() {
        return None;
    }
    let is_header = line1.len() > 1 && line1.starts_with('-') && line1.ends_with('-');
    Some(Maptext {
        text: format!("{}\n{}", line1.to_uppercase(), line2.to_uppercase()),
        color: if is_header { header } else { text },
        offset: LINES_OFFSET,
        width: DEFAULT_WIDTH,
        centered: true,
        height: DEFAULT_HEIGHT,
        // `generate_text`'s `valign="top"`.
        valign: MaptextVAlign::Top,
    })
}

/// Sets `e`'s maptext, touching its `Appearance` only on a change. False without one.
pub fn set(world: &mut World, e: Entity, maptext: Option<Maptext>) -> bool {
    let Some(mut appearance) = world.get_mut::<Appearance>(e) else {
        return false;
    };
    set_on(&mut appearance, maptext);
    true
}

/// [`set`] on a borrowed `Appearance`: written (and marked changed) only when it differs.
pub fn set_on(appearance: &mut Mut<Appearance>, maptext: Option<Maptext>) {
    if appearance.maptext != maptext {
        appearance.maptext = maptext;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lines_are_upper_case_and_blank_when_empty() {
        assert_eq!(status_lines("", "", DISPLAY_BLUE, DISPLAY_PURPLE), None);
        let m = status_lines("Cell 1", "04:59", DISPLAY_BLUE, DISPLAY_PURPLE).unwrap();
        assert_eq!(m.text, "CELL 1\n04:59");
        assert_eq!(m.color, DISPLAY_BLUE);
        assert!(m.centered);
        // The first line's `maptext_y = LINE1_Y`, top-aligned in BYOND's 32-pixel box.
        assert_eq!(m.offset, [1, -4]);
        assert_eq!((m.height, m.valign), (32, MaptextVAlign::Top));
        let h = status_lines("-ETA-", "01:00", DISPLAY_BLUE, DISPLAY_PURPLE).unwrap();
        assert_eq!(h.color, DISPLAY_PURPLE);
    }
}
