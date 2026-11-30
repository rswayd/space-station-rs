//! What the stock sprite shader cannot draw: BYOND `alpha` masks (an overlay's `mask`, an
//! [`Filter::AlphaMask`]), the outline filter ([`Filter::Outline`], pulsing or steady), wave
//! distortion ([`Filter::Wave`]) and rays ([`Filter::Rays`]).
//!
//! Atlas pages live only on the GPU, so masking happens in a fragment shader: a sprite with an
//! [`Fx`] keeps its `Sprite` (frames, tint, anchors and mouse picking stay as they are) and gets
//! a `SpriteMaterial<SpriteFx>`, Bevy's extension of the sprite's own material, which reads the
//! mask's atlas page next to the sprite's. Sprites without effects never see any of it.
//!
//! An outline is its own sprite ([`OutlineOf`]): the source's frame grown by the outline's size,
//! drawn in the outline colour where a source pixel lies within reach, under the whole atom
//! ([`OUTLINE_Z`](crate::order::OUTLINE_Z)). The outlines of the base and of each overlay
//! together then outline their union, as BYOND outlines the atom's flattened icon.
//!
//! Rays are one more sprite of the atom ([`RAYS_OVER_Z`] / [`RAYS_UNDER_Z`]), a quad around
//! the rays' center drawn by the shader alone.
//!
//! Looping filter animations (a wave's or the rays' `offset`, an outline's alpha pulse) run in
//! the shader off the global shader clock: no CPU work and no material update per frame, so an
//! animated filter costs what a steady one does.
use bevy::asset::embedded_asset;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite::Anchor;
use bevy::sprite_render::{MaterialExtension2d, SpriteMaterial, SpriteMaterialPlugin};
use ss13_shared::{AlphaPulse, Dir, Filter, FilterCycle, IconStateId};

use crate::atlas::{IconAtlas, frame_rect};
use crate::sprites::{Animated, IconSprite};

pub struct SpriteFxPlugin;

impl Plugin for SpriteFxPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "sprite_fx.wesl");
        // Headless apps (tests, tools) have no sprite renderer: the assets still exist, so the
        // components stay inspectable.
        if app.is_plugin_added::<bevy::sprite_render::SpriteRenderPlugin>() {
            app.add_plugins(SpriteMaterialPlugin::<SpriteFx>::default());
            app.add_systems(Startup, warm_up);
        } else {
            app.init_asset::<SpriteFx>();
        }
    }
}

/// Bevy compiles a material's pipeline in the background the first time a sprite needs it,
/// which takes longer than the sprites that need this one live (a closing closet's content
/// clones: 0.15 s): until then they are not drawn. A transparent sprite that is always drawn
/// gets the pipeline compiled at startup.
fn warm_up(mut commands: Commands) {
    commands.spawn((
        Name::new("sprite fx warm-up"),
        Sprite {
            color: Color::NONE,
            custom_size: Some(Vec2::ONE),
            ..default()
        },
        Fx::default(),
        bevy::camera::visibility::NoFrustumCulling,
    ));
}

/// A mask on a sprite: drawn only where `state` is opaque (or, `inverse`, where it is not).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mask {
    pub state: IconStateId,
    /// Pixels the mask is moved by from the sprite's bottom-left corner, +y up.
    pub offset: Vec2,
    pub inverse: bool,
    /// The sprite's direction and frame (an overlay's mask); else facing south, first frame
    /// (a filter's).
    pub follow: bool,
}

/// The effects of a sprite; present only on sprites that have one.
#[derive(Component, Clone, Debug, PartialEq, Default)]
pub struct Fx {
    pub mask: Option<Mask>,
    /// Outline sprites only: the outline's size in pixels and its colour.
    pub outline: Option<(f32, [u8; 4])>,
    /// The mask comes first in the filter list: the outline is of the masked image (else the
    /// mask cuts the outline too).
    pub mask_first: bool,
    /// Outline sprites only: the outline's alpha pulse.
    pub pulse: Option<AlphaPulse>,
    /// Wave filters, at most [`MAX_WAVES`].
    pub waves: Vec<Wave>,
    /// Where the atom's icon center lies from this sprite's, pixels, +y up (minus an overlay's
    /// offset): waves run from the atom's center.
    pub center_shift: Vec2,
    /// Rays sprites only.
    pub rays: Option<Rays>,
}

/// One [`Filter::Wave`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    /// Direction and period, pixels.
    pub period: Vec2,
    pub size: f32,
    pub offset: FilterCycle,
    pub sideways: bool,
}

/// A [`Filter::Rays`] as its sprite draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rays {
    pub size: f32,
    pub color: [u8; 4],
    pub density: f32,
    pub threshold: f32,
    pub factor: f32,
    pub offset: FilterCycle,
}

/// Waves one shader pass sums (BYOND stacks up to 10 in one pass as well).
pub const MAX_WAVES: usize = 10;
/// Local z of rays drawn over the atom: over its overlays, under its maptext.
pub const RAYS_OVER_Z: f32 = crate::order::MAPTEXT_Z - 1.0;
/// Local z of rays drawn under the atom: in the outline slot, under every sprite of it.
pub const RAYS_UNDER_Z: f32 = crate::order::OUTLINE_Z;

/// An outline sprite of `source` (the atom's base sprite or one of its overlays).
#[derive(Component, Clone, Copy, Debug)]
pub struct OutlineOf {
    pub source: Entity,
    /// Pixels the frame is grown by on each side.
    pub pad: f32,
}

/// Entities drawn with an atom besides its overlays (outlines, maptext): children of its base
/// sprite, rebuilt with it.
#[derive(Component, Default, Debug)]
pub struct Extras(pub Vec<Entity>);

/// The sprite material extension; layout mirrored in `sprite_fx.wesl`.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default, PartialEq)]
pub struct SpriteFx {
    #[uniform(20)]
    pub params: FxParams,
    /// The atlas page of the mask's state.
    #[texture(21)]
    pub mask_page: Option<Handle<Image>>,
}

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct FxParams {
    /// The mask frame's rect in its page, pixels: min x, min y (top), max x, max y.
    pub mask_rect: Vec4,
    /// Linear RGBA.
    pub outline_color: Vec4,
    pub mask_offset: Vec2,
    pub outline_size: f32,
    pub flags: u32,
    /// The outline's alpha pulse: alpha 0, alpha 1 (multipliers, 0..1), seconds to each.
    pub pulse: Vec4,
    /// [`Fx::center_shift`].
    pub center_shift: Vec2,
    pub wave_count: u32,
    /// Per wave: period x, y, size, sideways (0 or 1).
    pub waves: [Vec4; MAX_WAVES],
    /// Per wave: its offset's from, to, cycle seconds.
    pub wave_offsets: [Vec4; MAX_WAVES],
    /// Linear RGBA.
    pub rays_color: Vec4,
    /// Size, density, threshold, factor.
    pub rays: Vec4,
    /// The rays' offset: from, to, cycle seconds.
    pub rays_offset: Vec4,
}

const FLAG_MASK: u32 = 1;
const FLAG_INVERSE: u32 = 2;
const FLAG_OUTLINE: u32 = 4;
const FLAG_MASK_FIRST: u32 = 8;
const FLAG_PULSE: u32 = 16;
const FLAG_RAYS: u32 = 32;

impl MaterialExtension2d for SpriteFx {
    fn fragment_shader() -> Option<ShaderRef> {
        Some("embedded://ss13_render/sprite_fx.wesl".into())
    }
}

/// Pixels an outline of `size` grows its sprite by on each side (the shader's `ceil` too).
pub fn outline_pad(size: f32) -> f32 {
    size.clamp(0.0, MAX_OUTLINE).ceil()
}

/// Outlines wider than this are drawn this wide: the shader samples a `(2 * size + 1)^2` square.
const MAX_OUTLINE: f32 = 8.0;

/// The outline of the sprite `source`: the same frame grown by `pad` on each side, centred on
/// the same point; `None` for a sprite without a frame (the magenta missing tile).
pub fn outline_sprite(source: &Sprite, anchor: &Anchor, pad: f32) -> Option<(Sprite, Anchor)> {
    let rect = source.rect?;
    let size = rect.size();
    let grown = size + 2.0 * pad;
    let sprite = Sprite {
        image: source.image.clone(),
        rect: Some(Rect::from_corners(rect.min - pad, rect.max + pad)),
        color: Color::WHITE.with_alpha(source.color.alpha()),
        ..default()
    };
    // Bevy centres a sprite on `-anchor * size`: keep that point.
    Some((sprite, Anchor(anchor.0 * size / grown)))
}

/// The effects BYOND filters put on one sprite of an atom drawn `pixel_offset` from the atom's
/// own icon (an overlay's offset; zero for the base): the first alpha mask filter, unless the
/// sprite has a mask of its own, and the wave filters.
// shortcut: the waves distort each sprite inside its own frame (BYOND's `WAVE_BOUNDED`) and
// after the mask; unbounded waves spill a few pixels out, which needs a grown frame as the
// outline's. Outlines of a waving atom do not wave.
pub fn filter_fx(filters: &[Filter], own: Option<Mask>, pixel_offset: Vec2) -> Option<Fx> {
    let mut fx = Fx {
        mask: own,
        center_shift: -pixel_offset,
        ..default()
    };
    // shortcut: one mask per sprite (an overlay's own wins over a filter's) and one outline
    // (the first); a second one is ignored until a codebase stacks them.
    let mut outline_seen = false;
    for filter in filters {
        match *filter {
            Filter::AlphaMask {
                mask,
                offset,
                inverse,
            } if fx.mask.is_none() => {
                fx.mask = Some(Mask {
                    state: mask,
                    offset: Vec2::new(f32::from(offset[0]), f32::from(offset[1])) - pixel_offset,
                    inverse,
                    follow: false,
                });
                fx.mask_first = !outline_seen;
            }
            Filter::Outline { .. } => outline_seen = true,
            Filter::Wave {
                x,
                y,
                size,
                offset,
                sideways,
            } if fx.waves.len() < MAX_WAVES
                && size.is_finite()
                && size != 0.0
                && (x != 0.0 || y != 0.0) =>
            {
                fx.waves.push(Wave {
                    period: Vec2::new(x, y),
                    size,
                    offset,
                    sideways,
                });
            }
            Filter::AlphaMask { .. } | Filter::Wave { .. } | Filter::Rays { .. } => {}
        }
    }
    (fx.mask.is_some() || !fx.waves.is_empty()).then_some(fx)
}

/// An atom's outline filter: size, color and pulse.
pub type Outline = (f32, [u8; 4], Option<AlphaPulse>);

/// The atom's first outline filter with a visible size.
pub fn outline_filter(filters: &[Filter]) -> Option<Outline> {
    filters.iter().find_map(|f| match *f {
        Filter::Outline { size, color, pulse } if size.is_finite() && size > 0.0 => {
            Some((size, color, pulse))
        }
        _ => None,
    })
}

/// The atom's first rays filter with a visible size, and whether it is drawn under the atom.
// shortcut: one rays filter per atom; tg puts at most one on an atom.
pub fn rays_filter(filters: &[Filter]) -> Option<(Rays, [f32; 2], bool)> {
    filters.iter().find_map(|f| match *f {
        Filter::Rays {
            size,
            color,
            density,
            threshold,
            factor,
            center,
            offset,
            underlay,
        } if size.is_finite() && size > 0.0 => Some((
            Rays {
                size,
                color,
                density,
                threshold,
                factor,
                offset,
            },
            center,
            underlay,
        )),
        _ => None,
    })
}

/// The rays sprite of an atom whose icon is `icon_size` pixels drawn `offset` from its corner,
/// with `alpha` (the atom's): a quad covering the rays' reach around their center, and its
/// local translation.
pub fn rays_sprite(
    rays: &Rays,
    center: [f32; 2],
    icon_size: Vec2,
    offset: Vec2,
    alpha: f32,
) -> (Sprite, Vec2) {
    let sprite = Sprite {
        custom_size: Some(Vec2::splat(2.0 * rays.size.min(MAX_RAYS))),
        color: Color::WHITE.with_alpha(alpha),
        ..default()
    };
    (sprite, offset + icon_size / 2.0 + Vec2::from(center))
}

/// Longer rays are drawn this long: the quad covers `2 * size` squared pixels.
const MAX_RAYS: f32 = 512.0;

/// A looping filter `offset` at `t` seconds (mirrored in `sprite_fx.wesl`, `cycle_at`).
pub fn cycle_at(c: FilterCycle, t: f32) -> f32 {
    let secs = c.cycle_ds / 10.0;
    if secs.is_nan() || secs <= 0.0 {
        return c.from;
    }
    c.from + (c.to - c.from) * (t / secs).fract()
}

/// An outline's alpha multiplier (0..1) at `t` seconds: from `alpha[1]` to `alpha[0]` over
/// `time_ds[0]`, back over `time_ds[1]` (mirrored in `sprite_fx.wesl`, `pulse_at`).
// shortcut: the loop runs on the client clock rather than from the moment the filter was
// added; BYOND starts from the filter's alpha then. Only the first cycle differs.
pub fn pulse_at(p: AlphaPulse, t: f32) -> f32 {
    let [a0, a1] = p.alpha.map(|a| f32::from(a) / 255.0);
    let [t0, t1] = p.time_ds.map(|d| (d / 10.0).max(0.0));
    let total = t0 + t1;
    if total.is_nan() || total <= 0.0 {
        return a1;
    }
    let ph = t.rem_euclid(total);
    if ph < t0 {
        a1 + (a0 - a1) * ph / t0
    } else {
        a0 + (a1 - a0) * (ph - t0) / t1
    }
}

/// BYOND's wave equation: the displacement of the pixel at `pos` (pixels from the atom's
/// icon center, +y up) by `waves` at `t` seconds, each `size * sin(2π(d - offset))` with `d`
/// the periods from the center along `(x, y)`, along the wave or (`sideways`) across it
/// (mirrored in `sprite_fx.wesl`, `wave_shift`).
pub fn wave_shift(waves: &[Wave], pos: Vec2, t: f32) -> Vec2 {
    waves
        .iter()
        .map(|w| {
            let len2 = w.period.length_squared();
            let d = pos.dot(w.period) / len2;
            let amp = w.size * (std::f32::consts::TAU * (d - cycle_at(w.offset, t))).sin();
            let dir = w.period / len2.sqrt();
            (if w.sideways { dir.perp() } else { dir }) * amp
        })
        .sum()
}

/// The 32-bit integer hash both sides share (lowbias32).
pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn smooth(f: f32) -> f32 {
    f * f * (3.0 - 2.0 * f)
}

/// The rays' alpha (0..1) at `pos` (pixels from their center) at `offset` "time": a smooth
/// noise over the angle, `density` cells around, a new pattern every unit of `offset`,
/// repeating after 1000; cut below `threshold` and rescaled, then fading linearly to the ray's
/// length, which `factor` ties to the strength (mirrored in `sprite_fx.wesl`, `rays_alpha`).
pub fn rays_alpha(r: &Rays, pos: Vec2, offset: f32) -> f32 {
    let density = r.density.round().max(1.0);
    let n = density as u32;
    let turn = (pos.y.atan2(pos.x) / std::f32::consts::TAU).rem_euclid(1.0);
    let a = turn * density;
    let (cell, fa) = (a.floor(), smooth(a.fract()));
    let (c0, c1) = (cell as u32 % n, (cell as u32 + 1) % n);
    let t = offset.rem_euclid(1000.0);
    let (t0, ft) = (t.floor() as u32, smooth(t.fract()));
    let t1 = (t0 + 1) % 1000;
    let v = |c: u32, k: u32| hash(c ^ hash(k)) as f32 / u32::MAX as f32;
    let at = |k: u32| v(c0, k) + (v(c1, k) - v(c0, k)) * fa;
    let strength = at(t0) + (at(t1) - at(t0)) * ft;
    let s = if r.threshold >= 1.0 {
        0.0
    } else {
        ((strength - r.threshold) / (1.0 - r.threshold)).clamp(0.0, 1.0)
    };
    let len = r.size * (1.0 - r.factor + r.factor * s);
    if len <= 0.0 {
        return 0.0;
    }
    s * (1.0 - pos.length() / len).clamp(0.0, 1.0)
}

fn cycle_vec(c: FilterCycle) -> Vec4 {
    Vec4::new(c.from, c.to, c.cycle_ds / 10.0, 0.0)
}

fn linear([r, g, b, a]: [u8; 4]) -> Vec4 {
    Color::srgba_u8(r, g, b, a).to_linear().to_vec4()
}

fn params(fx: &Fx, mask_rect: Option<Rect>) -> FxParams {
    let mut flags = 0;
    let mut p = FxParams::default();
    if let (Some(mask), Some(rect)) = (fx.mask, mask_rect) {
        flags |= FLAG_MASK;
        if mask.inverse {
            flags |= FLAG_INVERSE;
        }
        if fx.mask_first {
            flags |= FLAG_MASK_FIRST;
        }
        p.mask_rect = Vec4::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y);
        p.mask_offset = mask.offset;
    }
    if let Some((size, color)) = fx.outline {
        flags |= FLAG_OUTLINE;
        p.outline_size = size.clamp(0.0, MAX_OUTLINE);
        p.outline_color = linear(color);
    }
    if let Some(pulse) = fx.pulse {
        flags |= FLAG_PULSE;
        let [a0, a1] = pulse.alpha.map(|a| f32::from(a) / 255.0);
        let [t0, t1] = pulse.time_ds.map(|d| (d / 10.0).max(0.0));
        p.pulse = Vec4::new(a0, a1, t0, t1);
    }
    p.center_shift = fx.center_shift;
    p.wave_count = fx.waves.len().min(MAX_WAVES) as u32;
    for (i, w) in fx.waves.iter().take(MAX_WAVES).enumerate() {
        p.waves[i] = Vec4::new(
            w.period.x,
            w.period.y,
            w.size,
            f32::from(u8::from(w.sideways)),
        );
        p.wave_offsets[i] = cycle_vec(w.offset);
    }
    if let Some(r) = fx.rays {
        flags |= FLAG_RAYS;
        p.rays_color = linear(r.color);
        p.rays = Vec4::new(r.size, r.density.round().max(1.0), r.threshold, r.factor);
        p.rays_offset = cycle_vec(r.offset);
    }
    p.flags = flags;
    p
}

/// Keeps outline sprites on their source's frame, anchor and alpha (animation, fades).
pub fn follow_sources(
    mut outlines: Query<(Ref<OutlineOf>, &mut Sprite, &mut Anchor)>,
    sources: Query<(Ref<Sprite>, Ref<Anchor>), Without<OutlineOf>>,
) {
    for (outline, mut sprite, mut anchor) in &mut outlines {
        let Ok((src, src_anchor)) = sources.get(outline.source) else {
            continue;
        };
        if !outline.is_added() && !src.is_changed() && !src_anchor.is_changed() {
            continue;
        }
        if let Some((s, a)) = outline_sprite(&src, &src_anchor, outline.pad) {
            if sprite.rect != s.rect || sprite.color != s.color || sprite.image != s.image {
                *sprite = s;
            }
            anchor.set_if_neq(a);
        }
    }
}

type FxItem<'a> = (
    Entity,
    &'a Fx,
    Option<&'a IconSprite>,
    Option<&'a Animated>,
    Option<&'a SpriteMaterial<SpriteFx>>,
);

/// Gives sprites with an [`Fx`] their material and keeps a mask that follows the sprite on its
/// current frame. Runs only for sprites whose effects or frame changed.
pub fn sync_fx(
    mut commands: Commands,
    mut atlas: ResMut<IconAtlas>,
    mut materials: ResMut<Assets<SpriteFx>>,
    changed: Query<FxItem, Or<(Changed<Fx>, Changed<Sprite>)>>,
) {
    for (entity, fx, icon, anim, material) in &changed {
        let (mask_rect, mask_page) = match fx.mask {
            Some(mask) => {
                let (dir, frame) = match (mask.follow, icon) {
                    (true, Some(icon)) => (icon.dir, anim.map_or(0, |a| a.frame)),
                    _ => (Dir::South, 0),
                };
                match atlas.state(mask.state) {
                    Some((info, page)) => (frame_rect(info, dir, frame), Some(page)),
                    None => (None, None),
                }
            }
            None => (None, None),
        };
        let wanted = SpriteFx {
            params: params(fx, mask_rect),
            mask_page,
        };
        let current = material.and_then(|m| materials.get(&m.0).map(|a| (m, a)));
        match current {
            Some((_, current)) if *current == wanted => {}
            Some((m, _)) => {
                if let Some(mut current) = materials.get_mut(&m.0) {
                    *current = wanted;
                }
            }
            None => {
                let handle = materials.add(wanted);
                commands.entity(entity).insert(SpriteMaterial(handle));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_mask_each_sprite_in_the_atom_frame() {
        let state = IconStateId(7);
        let filters = [
            Filter::Outline {
                size: 1.0,
                color: [0, 0, 0, 255],
                pulse: None,
            },
            Filter::AlphaMask {
                mask: state,
                offset: [2, -3],
                inverse: true,
            },
        ];
        let fx = filter_fx(&filters, None, Vec2::new(4.0, 0.0)).unwrap();
        let mask = fx.mask.unwrap();
        // An overlay drawn 4 pixels right sees the mask 4 pixels further left.
        assert_eq!(mask.offset, Vec2::new(-2.0, -3.0));
        assert!(mask.inverse && !mask.follow);
        assert!(!fx.mask_first, "the outline comes first, the mask cuts it");
        // An overlay's own mask wins.
        let own = Mask {
            state: IconStateId(9),
            offset: Vec2::ZERO,
            inverse: false,
            follow: true,
        };
        assert_eq!(
            filter_fx(&filters, Some(own), Vec2::ZERO).unwrap().mask,
            Some(own)
        );
        assert_eq!(filter_fx(&filters[..1], None, Vec2::ZERO), None);
        assert_eq!(outline_filter(&filters), Some((1.0, [0, 0, 0, 255], None)));
    }

    #[test]
    fn an_outline_grows_the_frame_around_the_same_point() {
        let source = Sprite {
            rect: Some(Rect::new(32.0, 0.0, 64.0, 32.0)),
            ..default()
        };
        let anchor = Anchor(Anchor::BOTTOM_LEFT.0 - Vec2::new(3.0, 2.0) / 32.0);
        let (sprite, grown) = outline_sprite(&source, &anchor, 2.0).unwrap();
        assert_eq!(sprite.rect, Some(Rect::new(30.0, -2.0, 66.0, 34.0)));
        // The centre Bevy draws around stays: `-anchor * size`.
        assert!((grown.0 * 36.0 - anchor.0 * 32.0).length() < 1e-5);
        assert_eq!(outline_pad(1.5), 2.0);
        assert_eq!(outline_pad(100.0), MAX_OUTLINE);
    }

    fn wave(x: f32, y: f32, size: f32, offset: f32, sideways: bool) -> Wave {
        Wave {
            period: Vec2::new(x, y),
            size,
            offset: FilterCycle::fixed(offset),
            sideways,
        }
    }

    fn close(a: Vec2, b: Vec2) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn a_wave_follows_byond_size_sin_two_pi_d_minus_offset() {
        // Period 8 along x: a quarter period right of the center is the crest.
        let w = [wave(8.0, 0.0, 2.0, 0.0, false)];
        assert!(close(
            wave_shift(&w, Vec2::new(2.0, 5.0), 0.0),
            Vec2::new(2.0, 0.0)
        ));
        assert!(close(wave_shift(&w, Vec2::ZERO, 0.0), Vec2::ZERO));
        // Phase a quarter on: the crest moves a quarter period along.
        let w = [wave(8.0, 0.0, 2.0, 0.25, false)];
        assert!(close(
            wave_shift(&w, Vec2::new(4.0, 0.0), 0.0),
            Vec2::new(2.0, 0.0)
        ));
        // Sideways: across the wave, x -> +y.
        let w = [wave(8.0, 0.0, 2.0, 0.0, true)];
        assert!(close(
            wave_shift(&w, Vec2::new(2.0, 0.0), 0.0),
            Vec2::new(0.0, 2.0)
        ));
        // The period is the length of (x, y); waves add up.
        let w = [
            wave(0.0, 6.0, 1.0, 0.0, false),
            wave(0.0, 6.0, 1.0, 0.0, false),
        ];
        assert!(close(
            wave_shift(&w, Vec2::new(0.0, 1.5), 0.0),
            Vec2::new(0.0, 2.0)
        ));
    }

    #[test]
    fn looping_offsets_and_pulses() {
        // tg `apply_wibbly_filters`: from r to r - 1 over the cycle, again and again.
        let c = FilterCycle {
            from: 0.3,
            to: -0.7,
            cycle_ds: 20.0,
        };
        assert!((cycle_at(c, 0.0) - 0.3).abs() < 1e-6);
        assert!((cycle_at(c, 1.0) - -0.2).abs() < 1e-6);
        assert!((cycle_at(c, 3.0) - -0.2).abs() < 1e-5, "2 s cycle");
        assert_eq!(cycle_at(FilterCycle::fixed(0.4), 7.0), 0.4);

        // To 110 over 1.5 s, to 40 over 2.5 s.
        let p = AlphaPulse {
            alpha: [110, 40],
            time_ds: [15.0, 25.0],
        };
        let a = |t| pulse_at(p, t) * 255.0;
        assert!((a(0.0) - 40.0).abs() < 1e-3);
        assert!((a(1.5) - 110.0).abs() < 1e-3);
        assert!((a(0.75) - 75.0).abs() < 1e-3);
        assert!((a(4.0) - 40.0).abs() < 1e-3);
        assert!((a(1.5 + 1.25) - 75.0).abs() < 1e-3);
        assert!((a(5.5) - 110.0).abs() < 1e-3, "loops every 4 s");
    }

    #[test]
    fn rays_fade_out_to_their_length_and_cut_weak_ones() {
        let r = Rays {
            size: 40.0,
            color: [255; 4],
            density: 10.0,
            threshold: 0.0,
            factor: 0.0,
            offset: FilterCycle::fixed(0.0),
        };
        for angle in 0..36 {
            let dir = Vec2::from_angle((angle as f32 * 10.0).to_radians());
            let near = rays_alpha(&r, dir, 3.0);
            let mid = rays_alpha(&r, dir * 20.0, 3.0);
            assert!((0.0..=1.0).contains(&near));
            // Linear fade: half way out, half the alpha.
            assert!((mid - near * 0.5 / (1.0 - 1.0 / 40.0)).abs() < 1e-4);
            assert!(rays_alpha(&r, dir * 40.0, 3.0) < 1e-6);
        }
        // Rays differ around the circle and from one offset to the next; 1000 repeats.
        let around: Vec<f32> = (0..64)
            .map(|i| {
                rays_alpha(
                    &r,
                    Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU),
                    0.0,
                )
            })
            .collect();
        let (lo, hi) = around
            .iter()
            .fold((1.0f32, 0.0f32), |(l, h), &a| (l.min(a), h.max(a)));
        assert!(hi - lo > 0.3, "{lo}..{hi}");
        let p = Vec2::new(1.0, 2.0);
        assert_ne!(rays_alpha(&r, p, 0.0), rays_alpha(&r, p, 1.0));
        assert!((rays_alpha(&r, p, 0.5) - rays_alpha(&r, p, 1000.5)).abs() < 1e-3);
        // Threshold 1 culls every ray; factor 1 shortens the weak ones.
        let culled = Rays {
            threshold: 1.0,
            ..r
        };
        assert_eq!(rays_alpha(&culled, p, 0.0), 0.0);
        let tied = Rays { factor: 1.0, ..r };
        assert!(around.iter().enumerate().all(|(i, _)| {
            let d = Vec2::from_angle(i as f32 / 64.0 * std::f32::consts::TAU) * 20.0;
            rays_alpha(&tied, d, 0.0) <= rays_alpha(&r, d, 0.0) + 1e-6
        }));
    }

    #[test]
    fn waves_rays_and_pulses_reach_the_material() {
        let filters = [
            Filter::Wave {
                x: 3.0,
                y: 4.0,
                size: 2.0,
                offset: FilterCycle {
                    from: 0.5,
                    to: -0.5,
                    cycle_ds: 15.0,
                },
                sideways: true,
            },
            // A flat wave does nothing.
            Filter::Wave {
                x: 0.0,
                y: 0.0,
                size: 2.0,
                offset: FilterCycle::fixed(0.0),
                sideways: false,
            },
        ];
        let fx = filter_fx(&filters, None, Vec2::new(4.0, -2.0)).unwrap();
        assert_eq!(fx.waves.len(), 1);
        assert_eq!(fx.center_shift, Vec2::new(-4.0, 2.0));
        let p = params(&fx, None);
        assert_eq!(p.wave_count, 1);
        assert_eq!(p.waves[0], Vec4::new(3.0, 4.0, 2.0, 1.0));
        assert_eq!(p.wave_offsets[0], Vec4::new(0.5, -0.5, 1.5, 0.0));
        assert_eq!(p.flags, 0);
        // Eleven waves: the first ten are drawn.
        let many = vec![filters[0].clone(); 11];
        assert_eq!(
            filter_fx(&many, None, Vec2::ZERO).unwrap().waves.len(),
            MAX_WAVES
        );

        let rays = Filter::Rays {
            size: 30.0,
            color: [255, 255, 0, 128],
            density: 7.4,
            threshold: 0.4,
            factor: 0.2,
            center: [3.0, -1.0],
            offset: FilterCycle::fixed(2.0),
            underlay: true,
        };
        assert_eq!(
            filter_fx(std::slice::from_ref(&rays), None, Vec2::ZERO),
            None
        );
        let (r, center, underlay) = rays_filter(&[rays]).unwrap();
        assert!(underlay);
        let (sprite, at) = rays_sprite(&r, center, Vec2::splat(32.0), Vec2::new(0.0, 8.0), 1.0);
        assert_eq!(sprite.custom_size, Some(Vec2::splat(60.0)));
        assert_eq!(at, Vec2::new(19.0, 23.0));
        let p = params(
            &Fx {
                rays: Some(r),
                ..default()
            },
            None,
        );
        assert_eq!(p.flags, FLAG_RAYS);
        assert_eq!(p.rays, Vec4::new(30.0, 7.0, 0.4, 0.2));

        let pulse = AlphaPulse {
            alpha: [255, 51],
            time_ds: [10.0, 20.0],
        };
        let outline = Filter::Outline {
            size: 1.0,
            color: [0, 0, 0, 255],
            pulse: Some(pulse),
        };
        assert_eq!(
            outline_filter(&[outline]),
            Some((1.0, [0, 0, 0, 255], Some(pulse)))
        );
        let p = params(
            &Fx {
                outline: Some((1.0, [0, 0, 0, 255])),
                pulse: Some(pulse),
                ..default()
            },
            None,
        );
        assert_eq!(p.flags, FLAG_OUTLINE | FLAG_PULSE);
        assert!((p.pulse - Vec4::new(1.0, 0.2, 1.0, 2.0)).length() < 1e-6);
    }
}
