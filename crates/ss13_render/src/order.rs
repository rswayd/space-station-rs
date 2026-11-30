//! Draw order. Bevy 2D sorts transparent sprites only by `GlobalTransform` z (stable sort),
//! so `(plane, layer, tiebreak, overlay index)` is packed into an integer z that `f32`
//! holds exactly (< 2^24):
//!
//! `z = rank(plane, layer) * 2^14 + (entity index % 512) * 32 + slot`
//!
//! Slots of one atom, bottom to top: outlines ([`OUTLINE_Z`]), underlays, the base sprite
//! ([`BASE_SLOT`]), overlays, maptext ([`MAPTEXT_Z`]).
//!
//! `rank` is the position of `(plane, layer)` among all pairs seen so far, so arbitrary
//! BYOND layers (`2.01`, `4.11`, ...) keep their order without quantization.

use bevy::prelude::*;

const RANKS: u32 = 1 << 10;
const TIEBREAKS: u32 = 1 << 9;
/// Slots of one atom.
pub const OVERLAY_SLOTS: u32 = 1 << 5;
/// Underlays take `1..BASE_SLOT`, the outline filter slot 0.
const UNDERLAY_SLOTS: u32 = 2;
/// The base sprite's slot; [`DrawOrder::z`] is its z.
pub const BASE_SLOT: u32 = UNDERLAY_SLOTS + 1;
/// Local z of outline sprites relative to the base: under the whole atom, so the outlines of
/// the base and its overlays together outline their union.
pub const OUTLINE_Z: f32 = -(BASE_SLOT as f32);
/// Local z of maptext: over every overlay.
pub const MAPTEXT_Z: f32 = (OVERLAY_SLOTS - 1 - BASE_SLOT) as f32;
/// Exclusive upper bound of every z produced here; the camera's depth range covers it.
pub const Z_RANGE: f32 = (RANKS * TIEBREAKS * OVERLAY_SLOTS) as f32;

#[derive(Resource, Default, Debug)]
pub struct DrawOrder {
    /// Sorted, distinct `(plane, layer)` pairs.
    keys: Vec<(i16, f32)>,
}

fn cmp(a: &(i16, f32), b: &(i16, f32)) -> std::cmp::Ordering {
    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
}

impl DrawOrder {
    /// Registers a pair; `true` when it is new, which shifts the ranks after it,
    /// so every z must be recomputed (rare: new layer values stop appearing after map load).
    pub fn insert(&mut self, plane: i16, layer: f32) -> bool {
        match self.keys.binary_search_by(|k| cmp(k, &(plane, layer))) {
            Ok(_) => false,
            Err(i) => {
                self.keys.insert(i, (plane, layer));
                if self.keys.len() as u32 == RANKS + 1 {
                    warn!(
                        "more than {RANKS} distinct (plane, layer) pairs; the top ones share a rank"
                    );
                }
                true
            }
        }
    }

    /// Reserves a rank for a full-screen effect drawn at [`Self::plane_z`] of `plane`. Without
    /// it two effects on different planes with no sprite between them (the lighting and the
    /// camera static) share a z, and their order flips from frame to frame.
    pub fn insert_plane(&mut self, plane: i16) -> bool {
        self.insert(plane, f32::NEG_INFINITY)
    }

    fn rank(&self, plane: i16, layer: f32) -> u32 {
        let i = match self.keys.binary_search_by(|k| cmp(k, &(plane, layer))) {
            Ok(i) | Err(i) => i as u32,
        };
        // shortcut: ranks above 1023 collapse; widen z packing (or sort ourselves) if a codebase needs more.
        i.min(RANKS - 1)
    }

    /// z between the sprites of planes below `plane` and those of `plane` and above: where a
    /// full-screen plane effect (lighting) is drawn.
    pub fn plane_z(&self, plane: i16) -> f32 {
        let rank = self.keys.partition_point(|k| k.0 < plane) as u32;
        (rank.min(RANKS) * TIEBREAKS * OVERLAY_SLOTS) as f32 - 0.5
    }

    /// z of a base sprite. `tiebreak` (the entity index) keeps equal layers in a fixed order;
    /// two sprites collide only with the same rank and the same index modulo 512.
    pub fn z(&self, plane: i16, layer: f32, tiebreak: u32) -> f32 {
        let rank = self.rank(plane, layer);
        ((rank * TIEBREAKS + tiebreak % TIEBREAKS) * OVERLAY_SLOTS + BASE_SLOT) as f32
    }
}

/// Local z of overlay `i` relative to its base sprite: just above the base, in list order.
pub fn overlay_z(i: usize) -> f32 {
    (i as u32 + 1).min(OVERLAY_SLOTS - 2 - BASE_SLOT) as f32
}

/// Local z of underlay `i` of `n`: under the base, in list order.
// shortcut: more than 2 underlays share the lowest slot (their order then flickers); widen
// `UNDERLAY_SLOTS` if an atom ever stacks more.
pub fn underlay_z(i: usize, n: usize) -> f32 {
    -((n - i).min(UNDERLAY_SLOTS as usize) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_then_layer_then_tiebreak_then_overlay() {
        let mut o = DrawOrder::default();
        let pairs = [
            (0, 4.11),
            (-2, 10.0),
            (0, 2.0),
            (0, 2.01),
            (5, 1.0),
            (0, 4.1),
        ];
        for (p, l) in pairs {
            assert!(o.insert(p, l));
        }
        assert!(!o.insert(0, 2.0));
        let mut sorted = pairs.to_vec();
        sorted.sort_by(|a, b| o.z(a.0, a.1, 0).total_cmp(&o.z(b.0, b.1, 0)));
        assert_eq!(
            sorted,
            vec![
                (-2, 10.0),
                (0, 2.0),
                (0, 2.01),
                (0, 4.1),
                (0, 4.11),
                (5, 1.0)
            ]
        );

        // Tiebreak and overlays never cross into the next rank.
        let top_of_rank = o.z(0, 2.0, TIEBREAKS - 1) + overlay_z(1000);
        assert!(top_of_rank < o.z(0, 2.01, 0));
        assert!(o.z(0, 2.0, 7) < o.z(0, 2.0, 8));
        assert!(o.z(0, 2.0, 7) + overlay_z(0) < o.z(0, 2.0, 7) + overlay_z(1));
    }

    #[test]
    fn underlays_go_under_the_base_and_outlines_under_everything() {
        let mut o = DrawOrder::default();
        o.insert(0, 2.0);
        o.insert(0, 3.0);
        let base = o.z(0, 3.0, 7);
        let local = [
            OUTLINE_Z,
            underlay_z(0, 2),
            underlay_z(1, 2),
            0.0,
            overlay_z(0),
            overlay_z(1000),
            MAPTEXT_Z,
        ];
        assert!(local.windows(2).all(|w| w[0] < w[1]), "{local:?}");
        // The whole atom stays between its neighbours in the order.
        assert!(o.z(0, 3.0, 6) + MAPTEXT_Z < base + OUTLINE_Z);
        assert!(base + MAPTEXT_Z < o.z(0, 3.0, 8) + OUTLINE_Z);
        assert!(o.z(0, 2.0, TIEBREAKS - 1) + MAPTEXT_Z < o.z(0, 3.0, 0) + OUTLINE_Z);
        // A third underlay shares the lowest slot, never the outline's.
        assert_eq!(underlay_z(0, 3), underlay_z(1, 3));
        assert!(OUTLINE_Z < underlay_z(0, 3));
    }

    #[test]
    fn plane_z_splits_planes() {
        let mut o = DrawOrder::default();
        for (p, l) in [(-6, 2.0), (-4, 4.1), (10, 1.0), (25, 3.0)] {
            o.insert(p, l);
        }
        let z = o.plane_z(10);
        assert!(o.z(-4, 4.1, TIEBREAKS - 1) + overlay_z(1000) < z);
        assert!(z < o.z(10, 1.0, 0));
    }

    #[test]
    fn effect_planes_never_share_a_z() {
        let mut o = DrawOrder::default();
        o.insert(-4, 4.1);
        // No sprite between planes 10 and 31: both effects would sit at the same z.
        assert_eq!(o.plane_z(10), o.plane_z(31));
        o.insert_plane(10);
        o.insert_plane(31);
        assert!(o.plane_z(10) < o.plane_z(31));
        assert!(o.z(-4, 4.1, TIEBREAKS - 1) + overlay_z(1000) < o.plane_z(10));
        // A sprite of plane 10 is drawn above the effect of its own plane.
        o.insert(10, 1.0);
        assert!(o.plane_z(10) < o.z(10, 1.0, 0) + OUTLINE_Z);
        assert!(o.z(10, 1.0, TIEBREAKS - 1) < o.plane_z(31));
    }

    #[test]
    fn z_is_exact_in_f32_and_in_range() {
        let mut o = DrawOrder::default();
        for i in 0..2000 {
            o.insert(0, i as f32);
        }
        let max = o.z(0, 1999.0, u32::MAX) + MAPTEXT_Z;
        assert!(max < Z_RANGE);
        assert_eq!(max as u32 as f32, max);
        assert_eq!(max + 1.0 - 1.0, max);
    }
}
