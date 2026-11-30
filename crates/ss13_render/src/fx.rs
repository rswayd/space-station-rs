//! What the stock sprite shader cannot draw: BYOND `alpha` masks (an overlay's `mask`, an
//! [`Filter::AlphaMask`]) and the outline filter ([`Filter::Outline`]).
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

use bevy::asset::embedded_asset;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::sprite::Anchor;
use bevy::sprite_render::{MaterialExtension2d, SpriteMaterial, SpriteMaterialPlugin};
use ss13_shared::{Dir, Filter, IconStateId};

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
}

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
}

const FLAG_MASK: u32 = 1;
const FLAG_INVERSE: u32 = 2;
const FLAG_OUTLINE: u32 = 4;
const FLAG_MASK_FIRST: u32 = 8;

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
/// sprite has a mask of its own.
pub fn filter_fx(filters: &[Filter], own: Option<Mask>, pixel_offset: Vec2) -> Option<Fx> {
    let mut fx = Fx {
        mask: own,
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
            Filter::AlphaMask { .. } => {}
            // shortcut: wave and rays filters are not drawn yet; the render wave adds them.
            Filter::Wave { .. } | Filter::Rays { .. } => {}
        }
    }
    fx.mask.is_some().then_some(fx)
}

/// The atom's first outline filter with a visible size.
pub fn outline_filter(filters: &[Filter]) -> Option<(f32, [u8; 4])> {
    filters.iter().find_map(|f| match *f {
        Filter::Outline { size, color, .. } if size.is_finite() && size > 0.0 => {
            Some((size, color))
        }
        _ => None,
    })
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
    if let Some((size, [r, g, b, a])) = fx.outline {
        flags |= FLAG_OUTLINE;
        p.outline_size = size.clamp(0.0, MAX_OUTLINE);
        p.outline_color = Color::srgba_u8(r, g, b, a).to_linear().to_vec4();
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
        assert_eq!(outline_filter(&filters), Some((1.0, [0, 0, 0, 255])));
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
}
