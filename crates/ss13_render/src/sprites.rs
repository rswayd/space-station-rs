//! `Appearance` + `Facing` + `TilePos` -> Bevy sprites. Driven by change detection: an unchanged
//! entity costs one change-tick check per frame, nothing is rebuilt.
//!
//! The sprite `Transform` sits exactly on the tile; BYOND pixel offsets go into each sprite's
//! `Anchor`, so tile movement and z ordering never have to know about them.

use bevy::camera::visibility::RenderLayers;
use bevy::ecs::entity::EntityHashSet;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::sprite_render::SpriteMaterial;
use bevy::text::{
    FontSize, FontSource, Justify, LineBreak, TextBounds, TextLayout, TextLayoutInfo,
};
use ss13_shared::{
    Appearance, Dir, EMISSIVE_PLANE, Facing, Filter, IconStateId, LevelStack, Maptext,
    MaptextVAlign, Overlay, TILE_SIZE, TilePos,
};

use crate::ActiveZ;
use crate::order::Z_RANGE;

/// Space (`PLANE_SPACE` and below) of every drawn level, under the parallax: z in
/// `[-2 * Z_RANGE - 4, -Z_RANGE - 4)` (f32 steps of 2 there; space is flat).
pub const SPACE_BAND: f32 = -2.0 * Z_RANGE - 4.0;
/// The level below the camera's: z in `[-Z_RANGE, 0)`, over the parallax
/// ([`PARALLAX_Z`]), under the camera's level.
pub const BELOW_BAND: f32 = -Z_RANGE;
/// The parallax quad: between space and the level below.
pub const PARALLAX_Z: f32 = -Z_RANGE - 2.0;
/// tg `TRANSPARENT_FLOOR_PLANE`: open space.
pub const TRANSPARENT_FLOOR_PLANE: i16 = -10;
/// How bright the level below is drawn (tg darkens what is seen through open space).
const BELOW_BRIGHTNESS: f32 = 0.8;

/// Where a sprite is drawn relative to [`DrawOrder`]'s z: the camera's level as is, the level
/// below it (seen through open space and glass floors, tg's z-mimic; the server sends only
/// what lies under those) in [`BELOW_BAND`], space of both in [`SPACE_BAND`] so the parallax
/// stays over it; `None` for other levels, hidden.
pub fn level_offset(z: u16, plane: i16, active: u16, stack: Option<&LevelStack>) -> Option<f32> {
    let below = stack.and_then(|s| s.below(active)) == Some(z);
    // tg `plane_master/transparent_floor`: open space is drawn into the light mask only, never
    // onto the screen (its `pure_white` state would hide the level below).
    if (z != active && !below) || plane == TRANSPARENT_FLOOR_PLANE {
        return None;
    }
    Some(if plane <= crate::parallax::PLANE_SPACE {
        SPACE_BAND
    } else if below {
        BELOW_BAND
    } else {
        0.0
    })
}

/// The [`DrawOrder`] z of a sprite drawn at `z` ([`level_offset`] taken off).
fn order_z(z: f32) -> f32 {
    if z < BELOW_BAND {
        z - SPACE_BAND
    } else if z < 0.0 {
        z - BELOW_BAND
    } else {
        z
    }
}

/// The level below is drawn darker.
fn shade(color: Color, offset: f32) -> Color {
    if offset != BELOW_BAND {
        return color;
    }
    let c = color.to_srgba();
    Color::srgba(
        c.red * BELOW_BRIGHTNESS,
        c.green * BELOW_BRIGHTNESS,
        c.blue * BELOW_BRIGHTNESS,
        c.alpha,
    )
}
use crate::anim::frame_at;
use crate::atlas::{IconAtlas, frame_count, frame_rect};
use crate::fx::{
    Extras, Fx, Mask, Outline, OutlineOf, RAYS_OVER_Z, RAYS_UNDER_Z, SpriteFx, filter_fx,
    outline_filter, outline_pad, outline_sprite, rays_filter, rays_sprite,
};
use crate::order::{DrawOrder, MAPTEXT_Z, OUTLINE_Z, overlay_z, underlay_z};

/// The icon state a sprite entity (base or overlay) currently shows.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct IconSprite {
    pub state: IconStateId,
    pub dir: Dir,
}

/// Present only on sprites whose state has more than one frame.
#[derive(Component, Clone, Copy, Debug)]
pub struct Animated {
    /// `Time::elapsed_secs_f64` when the state was first shown.
    pub start: f64,
    pub frame: usize,
    /// Nothing to do before this time; `INFINITY` once a finite animation has ended.
    pub next_change: f64,
}

/// Overlay sprite entities of a base sprite, in `Appearance::overlays` order.
/// They are children (`ChildOf`) of the base, so they move, hide and despawn with it.
#[derive(Component, Default, Debug)]
pub struct Overlays(pub Vec<Entity>);

/// Render layer of emissive masks: only the lighting's emissive camera draws them
/// ([`crate::lighting`]).
pub const EMISSIVE_LAYER: usize = 1;

/// Local z of each overlay relative to the base sprite: underlays (`below`) under it, the
/// others over it, each kind in list order.
pub fn overlay_slots(overlays: &[Overlay]) -> Vec<f32> {
    let under = overlays.iter().filter(|o| o.below).count();
    let (mut u, mut o) = (0, 0);
    overlays
        .iter()
        .map(|overlay| {
            if overlay.below {
                u += 1;
                underlay_z(u - 1, under)
            } else {
                o += 1;
                overlay_z(o - 1)
            }
        })
        .collect()
}

/// Local z of an overlay in `slot` of a base sprite at `base_z`. An overlay on another plane
/// than its parent (above the lighting) is ordered as a sprite of that plane at the parent's
/// layer.
fn overlay_local_z(
    order: &DrawOrder,
    appearance: &Appearance,
    overlay: &Overlay,
    slot: f32,
    base_z: f32,
    tiebreak: u32,
) -> f32 {
    match overlay.plane {
        Some(plane) if plane != appearance.plane && plane != EMISSIVE_PLANE => {
            order.z(plane, appearance.layer.0, tiebreak) - base_z + slot
        }
        _ => slot,
    }
}

/// The family `ss13_ui_kit` registers (DejaVu Sans: the bundled face with Cyrillic).
pub const MAPTEXT_FONT_FAMILY: &str = "DejaVu Sans";
/// tg `MAPTEXT`'s small pixel font, icon pixels (as runechat's).
const MAPTEXT_PX: f32 = 7.0;
/// Text is laid out this many times larger and scaled down, so the camera's zoom magnifies
/// sharp glyphs.
const MAPTEXT_SUPERSAMPLE: f32 = 4.0;

/// A maptext entity's box ([`fit_maptext`]): its height in pixels and where its lines sit.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct MaptextBox {
    pub height: f32,
    pub valign: MaptextVAlign,
}

/// Pixels from a `height`-pixel box's top down to the top of `text` pixels of lines placed
/// by `valign`; negative when they overflow a middle or bottom box (their top is cut).
pub fn maptext_drop(valign: MaptextVAlign, text: f32, height: f32) -> f32 {
    match valign {
        MaptextVAlign::Top => 0.0,
        MaptextVAlign::Middle => (height - text) / 2.0,
        MaptextVAlign::Bottom => height - text,
    }
}

/// Places maptext lines in their box by `valign` and drops the glyphs outside it, right after
/// Bevy lays the text out. Runs only for texts laid out this frame.
// shortcut: a glyph is cut whole, kept when its center is in the box; BYOND clips pixels, a
// line half out of the box shows its half.
pub fn fit_maptext(mut texts: Query<(&MaptextBox, &mut TextLayoutInfo), Changed<TextLayoutInfo>>) {
    for (bx, mut layout) in &mut texts {
        // Layout pixels per icon pixel.
        let px = layout.scale_factor * MAPTEXT_SUPERSAMPLE;
        if px <= 0.0 || layout.glyphs.is_empty() {
            continue;
        }
        let drop = maptext_drop(bx.valign, layout.size.y / px, bx.height);
        // Not a change for the next frame: this system only finishes the layout.
        let layout = layout.bypass_change_detection();
        layout.glyphs.retain_mut(|g| {
            g.position.y += drop * px;
            g.position.y > 0.0 && g.position.y < bx.height * px
        });
    }
}

/// BYOND maptext of an atom whose base sprite is drawn `offset` from its corner: its box's
/// top-left corner is the text's, [`fit_maptext`] moves the lines down from there.
fn maptext_bundle(maptext: &Maptext, offset: Vec2, color: Color) -> impl Bundle {
    let height = f32::from(maptext.height);
    let top_left = offset + pixels(maptext.offset) + Vec2::new(0.0, height);
    let justify = if maptext.centered {
        Justify::Center
    } else {
        Justify::Left
    };
    (
        Text2d::new(maptext.text.clone()),
        TextFont {
            font: FontSource::Family(MAPTEXT_FONT_FAMILY.into()),
            font_size: FontSize::Px(MAPTEXT_PX * MAPTEXT_SUPERSAMPLE),
            ..default()
        },
        TextColor(color),
        TextLayout::new(justify, LineBreak::WordBoundary),
        TextBounds::new_horizontal(f32::from(maptext.width) * MAPTEXT_SUPERSAMPLE),
        MaptextBox {
            height,
            valign: maptext.valign,
        },
        Anchor::TOP_LEFT,
        Transform::from_translation(top_left.extend(MAPTEXT_Z)).with_scale(Vec3::new(
            1.0 / MAPTEXT_SUPERSAMPLE,
            1.0 / MAPTEXT_SUPERSAMPLE,
            1.0,
        )),
    )
}

/// Puts the effects on a sprite entity, or takes them off.
fn set_fx(entity: &mut EntityCommands, fx: Option<Fx>) {
    match fx {
        Some(fx) => entity.insert(fx),
        None => entity.remove::<(Fx, SpriteMaterial<SpriteFx>)>(),
    };
}

/// An outline sprite of a source sprite built as `built`, drawn `pixel_offset` from the atom's
/// icon and turned by `rotation` in the base's frame (`placement`).
fn spawn_outline(
    commands: &mut Commands,
    base: Entity,
    source: Entity,
    (sprite, anchor): (&Sprite, &Anchor),
    filters: &[Filter],
    (size, color, pulse): Outline,
    (pixel_offset, rotation): (Vec2, Quat),
) -> Option<Entity> {
    let pad = outline_pad(size);
    let (sprite, anchor) = outline_sprite(sprite, anchor, pad)?;
    let filtered = filter_fx(filters, None, pixel_offset).unwrap_or_default();
    Some(
        commands
            .spawn((
                sprite,
                anchor,
                OutlineOf { source, pad },
                Fx {
                    outline: Some((size, color)),
                    pulse,
                    // An outline does not wave (`filter_fx`).
                    waves: Vec::new(),
                    ..filtered
                },
                Transform::from_xyz(0.0, 0.0, OUTLINE_Z).with_rotation(rotation),
                ChildOf(base),
            ))
            .id(),
    )
}

/// Overlays on another plane than their parent (emissive masks aside).
fn crosses_planes(appearance: &Appearance) -> bool {
    appearance.overlays.iter().any(|o| {
        o.plane
            .is_some_and(|p| p != appearance.plane && p != EMISSIVE_PLANE)
    })
}

pub fn tile_translation(pos: TilePos) -> Vec2 {
    Vec2::new(pos.x as f32, pos.y as f32) * TILE_SIZE as f32
}

fn tint(color: Option<[u8; 4]>) -> Color {
    color.map_or(Color::WHITE, |[r, g, b, a]| Color::srgba_u8(r, g, b, a))
}

/// An overlay's color: its own, or the parent's; BYOND multiplies the parent's alpha into it
/// either way (without `RESET_ALPHA`), so a faded mob fades its colored overlays too.
fn overlay_color(own: Option<[u8; 4]>, parent: Option<[u8; 4]>) -> Option<[u8; 4]> {
    match (own, parent) {
        (Some([r, g, b, a]), Some([.., pa])) => {
            Some([r, g, b, (u16::from(a) * u16::from(pa) / 255) as u8])
        }
        (own, parent) => own.or(parent),
    }
}

fn pixels([x, y]: [i16; 2]) -> Vec2 {
    Vec2::new(f32::from(x), f32::from(y))
}

/// BYOND `transform` turn (clockwise degrees) as a rotation of the sprite entity, and the base
/// sprite's offset in the entity's (rotated) frame: the turn is around the tile's center instead
/// of the entity origin (the tile's bottom-left corner, where every sprite is anchored), and
/// `pixel_offset` stays a screen-space shift, as in BYOND.
// shortcut: turns around the 32x32 tile center; BYOND turns around the icon's center, which
// differs for larger icons. Use the base state's size once big sprites get rotated.
fn turn(degrees: u16, pixel_offset: Vec2) -> (Quat, Vec2) {
    if degrees.is_multiple_of(360) {
        return (Quat::IDENTITY, pixel_offset);
    }
    let rotation = Quat::from_rotation_z(-f32::from(degrees).to_radians());
    let center = Vec2::splat(TILE_SIZE as f32 / 2.0);
    let local = rotation.inverse() * (center + pixel_offset).extend(0.0);
    (rotation, local.xy() - center)
}

/// [`turn`] with a scale around the same center, applied before the turn (BYOND
/// `matrix().Scale(x, y).Turn(degrees)`). A zero or non-finite scale draws nothing rather than
/// a degenerate transform.
fn turn_scaled(degrees: u16, scale: Vec2, pixel_offset: Vec2) -> (Quat, Vec2) {
    if scale == Vec2::ONE {
        return turn(degrees, pixel_offset);
    }
    let scale = if scale.is_finite() && scale.x != 0.0 && scale.y != 0.0 {
        scale
    } else {
        Vec2::splat(f32::MIN_POSITIVE)
    };
    let rotation = if degrees.is_multiple_of(360) {
        Quat::IDENTITY
    } else {
        Quat::from_rotation_z(-f32::from(degrees).to_radians())
    };
    let center = Vec2::splat(TILE_SIZE as f32 / 2.0);
    let local = (rotation.inverse() * (center + pixel_offset).extend(0.0)).xy() / scale;
    (rotation, local - center)
}

/// Bottom-left anchor moved by `offset` pixels; `Anchor` is in units of the sprite size.
fn offset_anchor(offset: Vec2, size: Vec2) -> Anchor {
    Anchor(Anchor::BOTTOM_LEFT.0 - offset / size)
}

/// Builds the sprite for `state`, keeping the animation clock when the state did not change
/// (so turning or retinting does not restart an animation).
fn make_sprite(
    atlas: &mut IconAtlas,
    icon: IconSprite,
    color: Color,
    offset: Vec2,
    prev: Option<(&IconSprite, Option<&Animated>)>,
    now: f64,
) -> (Sprite, Anchor, Option<Animated>) {
    let Some((info, image)) = atlas.state(icon.state) else {
        // Missing state: draw a visible magenta tile instead of silently nothing.
        let size = Vec2::splat(TILE_SIZE as f32);
        let sprite = Sprite::from_color(Color::srgb(1.0, 0.0, 1.0), size);
        return (sprite, offset_anchor(offset, size), None);
    };
    let anim = (frame_count(info) > 1).then(|| {
        let start = match prev {
            Some((p, Some(a))) if p.state == icon.state => a.start,
            _ => now,
        };
        let (frame, next) = frame_at(info, (now - start) as f32);
        Animated {
            start,
            frame,
            next_change: next.map_or(f64::INFINITY, |n| now + f64::from(n)),
        }
    });
    let sprite = Sprite {
        image,
        rect: frame_rect(info, icon.dir, anim.map_or(0, |a| a.frame)),
        color,
        ..default()
    };
    let size = Vec2::new(info.width as f32, info.height as f32);
    (sprite, offset_anchor(offset, size), anim)
}

fn insert_sprite(
    entity: &mut EntityCommands,
    icon: IconSprite,
    (sprite, anchor, anim): (Sprite, Anchor, Option<Animated>),
) {
    entity.insert((sprite, anchor, icon));
    match anim {
        Some(a) => entity.insert(a),
        None => entity.remove::<Animated>(),
    };
}

type AppearanceItem<'a> = (
    Entity,
    Ref<'a, Appearance>,
    Ref<'a, TilePos>,
    Option<Ref<'a, Facing>>,
    Option<&'a IconSprite>,
    Option<&'a Animated>,
    Option<&'a mut Transform>,
    Option<&'a Overlays>,
    Option<&'a crate::animate::Flick>,
    Option<&'a Extras>,
);

/// Rebuilds the sprite and overlays of every entity whose `Appearance` or `Facing` changed (or
/// lost its `Facing`), or that just got a `TilePos`. Recomputes every z only when a new
/// `(plane, layer)` pair shifted the ranks.
// shortcut: a turn rebuilds all sprites of the entity (a handful of inserts); add a rect-only
// path if profiling shows turning crowds as a hot spot.
pub fn sync_appearance(
    mut commands: Commands,
    mut atlas: ResMut<IconAtlas>,
    mut order: ResMut<DrawOrder>,
    time: Res<Time>,
    changed: Query<&Appearance, (With<TilePos>, Or<(Changed<Appearance>, Added<TilePos>)>)>,
    turned: Query<(), (With<Appearance>, With<TilePos>, Changed<Facing>)>,
    mut lost_facing: RemovedComponents<Facing>,
    mut entities: Query<AppearanceItem>,
    overlay_state: Query<(&IconSprite, Option<&Animated>)>,
    mut overlay_transforms: Query<&mut Transform, Without<Appearance>>,
    (active_z, stack): (Res<ActiveZ>, Option<Res<LevelStack>>),
) {
    let mut rekey = false;
    for a in &changed {
        rekey |= order.insert(a.plane, a.layer.0);
        for o in &a.overlays {
            if let Some(plane) = o.plane.filter(|&p| p != a.plane && p != EMISSIVE_PLANE) {
                rekey |= order.insert(plane, a.layer.0);
            }
        }
    }
    let lost_facing: EntityHashSet = lost_facing.read().collect();
    if changed.is_empty() && turned.is_empty() && lost_facing.is_empty() {
        return;
    }
    let now = time.elapsed_secs_f64();
    for (entity, appearance, pos, facing, icon, anim, transform, overlays, flick, extras) in
        &mut entities
    {
        let dirty = appearance.is_changed()
            || pos.is_added()
            || facing.as_ref().is_some_and(Ref::is_changed)
            || lost_facing.contains(&entity);
        if !dirty && !rekey {
            continue;
        }
        let tiebreak = entity.index_u32();
        let level =
            level_offset(pos.z, appearance.plane, active_z.0, stack.as_deref()).unwrap_or(0.0);
        let z = order.z(appearance.plane, appearance.layer.0, tiebreak) + level;
        let scale = Vec2::from(appearance.scale);
        let (rotation, offset) =
            turn_scaled(appearance.rotation, scale, pixels(appearance.pixel_offset));
        let scale = scale.extend(1.0);
        match transform {
            Some(mut t) => {
                t.translation.z = z;
                t.rotation = rotation;
                t.scale = scale;
            }
            None => {
                let xy = tile_translation(*pos);
                commands.entity(entity).insert(
                    Transform::from_xyz(xy.x, xy.y, z)
                        .with_rotation(rotation)
                        .with_scale(scale),
                );
            }
        }
        if !dirty {
            // Rekeyed: overlays on other planes follow their plane's new rank.
            if crosses_planes(&appearance) {
                let children = overlays.map_or(&[][..], |o| &o.0);
                let slots = overlay_slots(&appearance.overlays);
                for ((o, &child), slot) in appearance.overlays.iter().zip(children).zip(slots) {
                    if let Ok(mut t) = overlay_transforms.get_mut(child) {
                        t.translation.z =
                            overlay_local_z(&order, &appearance, o, slot, z, tiebreak);
                    }
                }
            }
            continue;
        }

        let dir = facing.map_or(Dir::South, |f| f.0);
        // Overlays are children: they inherit the rotation, their offsets are in its frame.
        let base = IconSprite {
            state: flick
                .and_then(|f| f.state_at(now))
                .unwrap_or(appearance.icon_state),
            dir,
        };
        let built = make_sprite(
            &mut atlas,
            base,
            shade(tint(appearance.color), level),
            offset,
            icon.zip(Some(anim)),
            now,
        );
        let filters = &appearance.filters;
        let outline = outline_filter(filters);
        let mut new_extras = Vec::new();
        for &e in extras.map_or(&[][..], |x| &x.0) {
            commands.entity(e).despawn();
        }
        if let Some(outline) = outline {
            new_extras.extend(spawn_outline(
                &mut commands,
                entity,
                entity,
                (&built.0, &built.1),
                filters,
                outline,
                (Vec2::ZERO, Quat::IDENTITY),
            ));
        }
        if let Some((rays, center, underlay)) = rays_filter(filters) {
            let icon_size = built
                .0
                .rect
                .map(|r| r.size())
                .or(built.0.custom_size)
                .unwrap_or(Vec2::splat(TILE_SIZE as f32));
            let (sprite, at) = rays_sprite(&rays, center, icon_size, offset, built.0.color.alpha());
            let z = if underlay { RAYS_UNDER_Z } else { RAYS_OVER_Z };
            let id = commands
                .spawn((
                    sprite,
                    Fx {
                        rays: Some(rays),
                        ..default()
                    },
                    Transform::from_translation(at.extend(z)),
                    ChildOf(entity),
                ))
                .id();
            new_extras.push(id);
        }
        if let Some(maptext) = &appearance.maptext {
            let color = shade(tint(Some(maptext.color)), level);
            let text = commands
                .spawn((maptext_bundle(maptext, offset, color), ChildOf(entity)))
                .id();
            new_extras.push(text);
        }
        insert_sprite(&mut commands.entity(entity), base, built);
        set_fx(
            &mut commands.entity(entity),
            filter_fx(filters, None, Vec2::ZERO),
        );

        let old: &[Entity] = overlays.map_or(&[], |o| &o.0);
        let slots = overlay_slots(&appearance.overlays);
        let mut kept = Vec::with_capacity(appearance.overlays.len());
        for (i, overlay) in appearance.overlays.iter().enumerate() {
            let icon = IconSprite {
                state: overlay.icon_state,
                dir: overlay.dir.unwrap_or(dir),
            };
            let prev = old.get(i).and_then(|&e| overlay_state.get(e).ok());
            // An overlay's own turn is around the tile center in the parent's frame, as the
            // parent's is in the world's.
            let (own_turn, overlay_offset) =
                turn(overlay.rotation, offset + pixels(overlay.pixel_offset));
            let built = make_sprite(
                &mut atlas,
                icon,
                shade(tint(overlay_color(overlay.color, appearance.color)), level),
                overlay_offset,
                prev,
                now,
            );
            let local_z = overlay_local_z(&order, &appearance, overlay, slots[i], z, tiebreak);
            let child = match old.get(i) {
                Some(&e) => {
                    if let Ok(mut t) = overlay_transforms.get_mut(e) {
                        t.translation.z = local_z;
                        t.rotation = own_turn;
                    }
                    e
                }
                None => commands
                    .spawn((
                        Transform::from_xyz(0.0, 0.0, local_z).with_rotation(own_turn),
                        ChildOf(entity),
                    ))
                    .id(),
            };
            let shown = overlay.shown_for(dir);
            let emissive = overlay.plane == Some(EMISSIVE_PLANE);
            if let Some(outline) = outline.filter(|_| shown && !emissive) {
                new_extras.extend(spawn_outline(
                    &mut commands,
                    entity,
                    child,
                    (&built.0, &built.1),
                    filters,
                    outline,
                    (pixels(overlay.pixel_offset), own_turn),
                ));
            }
            let own_mask = overlay.mask.map(|state| Mask {
                state,
                offset: Vec2::ZERO,
                inverse: false,
                follow: true,
            });
            let mut child_commands = commands.entity(child);
            insert_sprite(&mut child_commands, icon, built);
            set_fx(
                &mut child_commands,
                filter_fx(filters, own_mask, pixels(overlay.pixel_offset)),
            );
            child_commands.insert(if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if emissive {
                child_commands.insert(RenderLayers::layer(EMISSIVE_LAYER));
            } else {
                child_commands.remove::<RenderLayers>();
            }
            kept.push(child);
        }
        for &extra in old.iter().skip(kept.len()) {
            commands.entity(extra).despawn();
        }
        if !kept.is_empty() || overlays.is_some() {
            commands.entity(entity).insert(Overlays(kept));
        }
        if !new_extras.is_empty() || extras.is_some() {
            commands.entity(entity).insert(Extras(new_extras));
        }
    }
}

/// Stops drawing entities that lost `Appearance` or `TilePos` (e.g. picked up into a hand).
pub fn strip_removed(
    mut commands: Commands,
    mut lost_appearance: RemovedComponents<Appearance>,
    mut lost_pos: RemovedComponents<TilePos>,
    drawn: Query<(Option<&Overlays>, Option<&Extras>), With<IconSprite>>,
) {
    for entity in lost_appearance.read().chain(lost_pos.read()) {
        // Despawned entities fail the query; their overlays went with them.
        let Ok((overlays, extras)) = drawn.get(entity) else {
            continue;
        };
        let overlays = overlays.map_or(&[][..], |o| &o.0);
        for &o in overlays.iter().chain(extras.map_or(&[][..], |x| &x.0)) {
            commands.entity(o).despawn();
        }
        commands.entity(entity).remove::<(
            Sprite,
            IconSprite,
            Animated,
            Overlays,
            Extras,
            Fx,
            SpriteMaterial<SpriteFx>,
        )>();
    }
}

/// Moves sprites to their tile and shows only the camera's z-level and the one below it
/// ([`level_offset`]).
pub fn sync_tile_pos(
    active_z: Res<ActiveZ>,
    stack: Option<Res<LevelStack>>,
    mut moved: Query<(
        Ref<TilePos>,
        Ref<IconSprite>,
        &mut Transform,
        &mut Visibility,
        Option<Mut<Appearance>>,
    )>,
) {
    let all = active_z.is_changed() || stack.as_ref().is_some_and(|s| s.is_changed());
    for (pos, icon, mut transform, mut visibility, appearance) in &mut moved {
        if !all && !pos.is_changed() && !icon.is_added() {
            continue;
        }
        let xy = tile_translation(*pos);
        if transform.translation.xy() != xy {
            transform.translation.x = xy.x;
            transform.translation.y = xy.y;
        }
        let plane = appearance.as_ref().map_or(0, |a| a.plane);
        let offset = level_offset(pos.z, plane, active_z.0, stack.as_deref());
        let old = transform.translation.z;
        let z = order_z(old) + offset.unwrap_or(0.0);
        if old != z {
            transform.translation.z = z;
            // Into or out of the level below: rebuilt next frame with or without its shade.
            let was_below = (BELOW_BAND..0.0).contains(&old);
            if was_below != (offset == Some(BELOW_BAND))
                && let Some(mut a) = appearance
            {
                a.set_changed();
            }
        }
        let wanted = if offset.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(wanted);
    }
}

/// Advances frames. Each sprite is touched only when its current frame runs out.
pub fn animate(
    atlas: Res<IconAtlas>,
    time: Res<Time>,
    mut sprites: Query<(&IconSprite, &mut Animated, &mut Sprite)>,
) {
    let now = time.elapsed_secs_f64();
    sprites
        .par_iter_mut()
        .for_each(|(icon, mut anim, mut sprite)| {
            if now < anim.next_change {
                return;
            }
            let Some(info) = atlas.manifest.get(icon.state) else {
                return;
            };
            let (frame, next) = frame_at(info, (now - anim.start) as f32);
            anim.next_change = next.map_or(f64::INFINITY, |n| now + f64::from(n));
            if frame != anim.frame {
                anim.frame = frame;
                sprite.rect = frame_rect(info, icon.dir, frame);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maptext_lines_sit_by_valign_and_the_box_cuts_the_rest() {
        use bevy::text::{GlyphAtlasInfo, PositionedGlyph};
        assert_eq!(maptext_drop(MaptextVAlign::Top, 10.0, 32.0), 0.0);
        assert_eq!(maptext_drop(MaptextVAlign::Middle, 10.0, 32.0), 11.0);
        assert_eq!(maptext_drop(MaptextVAlign::Bottom, 10.0, 32.0), 22.0);
        assert_eq!(maptext_drop(MaptextVAlign::Bottom, 40.0, 32.0), -8.0);

        // Five 8-pixel lines (a glyph each, centered in its line) in a 20-pixel box, laid out
        // at scale 2: 2 * 4 layout pixels per icon pixel.
        let mut world = World::new();
        let px = 2.0 * MAPTEXT_SUPERSAMPLE;
        let layout = |valign| {
            let glyphs = (0..5)
                .map(|line| PositionedGlyph {
                    position: Vec2::new(0.0, (line as f32 * 8.0 + 4.0) * px),
                    atlas_info: GlyphAtlasInfo {
                        texture: AssetId::default(),
                        rect: Rect::default(),
                        offset: Vec2::ZERO,
                        is_alpha_mask: true,
                    },
                    section_index: 0,
                    line_index: line,
                })
                .collect();
            let info = TextLayoutInfo {
                scale_factor: 2.0,
                size: Vec2::new(10.0, 40.0) * px,
                glyphs,
                ..default()
            };
            (
                MaptextBox {
                    height: 20.0,
                    valign,
                },
                info,
            )
        };
        let top = world.spawn(layout(MaptextVAlign::Top)).id();
        let bottom = world.spawn(layout(MaptextVAlign::Bottom)).id();
        world.run_system_cached(fit_maptext).unwrap();
        let lines = |world: &World, e| -> Vec<(u32, f32)> {
            world
                .get::<TextLayoutInfo>(e)
                .unwrap()
                .glyphs
                .iter()
                .map(|g| (g.line_index, g.position.y / px))
                .collect()
        };
        // Top: the first lines; the third, cut half way, is dropped.
        assert_eq!(lines(&world, top), vec![(0, 4.0), (1, 12.0)]);
        // Bottom: the last lines, moved up so the block's bottom is the box's; the third is cut.
        assert_eq!(lines(&world, bottom), vec![(3, 8.0), (4, 16.0)]);
        // Laid out once: a second run leaves the glyphs as they are.
        world.run_system_cached(fit_maptext).unwrap();
        assert_eq!(lines(&world, top), vec![(0, 4.0), (1, 12.0)]);
    }

    #[test]
    fn overlays_take_the_parent_alpha() {
        let faded = Some([255, 255, 255, 40]);
        assert_eq!(overlay_color(None, faded), faded);
        assert_eq!(
            overlay_color(Some([10, 20, 30, 255]), faded),
            Some([10, 20, 30, 40])
        );
        assert_eq!(
            overlay_color(Some([10, 20, 30, 255]), None),
            Some([10, 20, 30, 255])
        );
        // A parent tint without alpha leaves the overlay's own color as it was.
        let tint = Some([100, 0, 0, 255]);
        assert_eq!(
            overlay_color(Some([1, 2, 3, 128]), tint),
            Some([1, 2, 3, 128])
        );
    }

    #[test]
    fn scaled_sprites_grow_around_the_tile_center() {
        let center = Vec2::splat(TILE_SIZE as f32 / 2.0);
        for (degrees, scale) in [(0, Vec2::splat(0.5)), (90, Vec2::new(1.5, 0.75))] {
            let pixel = Vec2::new(3.0, -6.0);
            let (rotation, offset) = turn_scaled(degrees, scale, pixel);
            let drawn = rotation * (scale * (offset + center)).extend(0.0);
            assert!((drawn.xy() - (center + pixel)).length() < 1e-4, "{degrees}");
        }
    }

    #[test]
    fn turned_sprites_turn_around_the_tile_center_with_a_screen_space_offset() {
        let center = Vec2::splat(TILE_SIZE as f32 / 2.0);
        for degrees in [0, 90, 180, 270] {
            let pixel = Vec2::new(0.0, -6.0);
            let (rotation, offset) = turn(degrees, pixel);
            // The sprite's center in world space, relative to the tile's corner.
            let drawn = rotation * (offset + center).extend(0.0);
            assert!((drawn.xy() - (center + pixel)).length() < 1e-4, "{degrees}");
        }
        let (rotation, _) = turn(90, Vec2::ZERO);
        // Clockwise, as BYOND `Turn`: the sprite's top (+y) points east (+x).
        let up = rotation * Vec3::Y;
        assert!((up - Vec3::X).length() < 1e-5);
    }
}
