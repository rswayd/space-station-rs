//! BYOND `flick` and `animate` on drawn entities ([`ss13_shared::animation`]).
//!
//! A [`Flick`] swaps the base sprite's state in [`crate::sprites::sync_appearance`] until it
//! ends. [`TransformAnims`] moves, turns and scales the whole entity (overlays are children):
//! its pose is put on the `Transform` after everything else placed the sprite this frame
//! (tile, glide, appearance turn, camera follow), and taken off again at the start of the next,
//! so no other system ever sees it and the camera does not shake with its target. A `Transform`
//! cannot shear, so a pose with a skew is put on the `GlobalTransform` of the entity and its
//! children after transform propagation ([`shear`]). Its alpha
//! multiplies the sprite's and its overlays' colors the same way, and the alpha a finished
//! animation ends on is held (BYOND `animate` leaves it) until [`TransformAnims::stop`].

use bevy::math::Affine3A;
use bevy::prelude::*;
use ss13_shared::animation::{
    AnimationStep, EaseCurve, EaseMode, Easing, MAX_ANIMATION_STEPS, TransformAnimation,
};
use ss13_shared::{Appearance, IconStateId, TILE_SIZE};

/// tg `flick`: the base sprite shows `state` until `until` (`Time::elapsed_secs_f64`).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Flick {
    pub state: IconStateId,
    pub until: f64,
}

impl Flick {
    /// The state to draw at `now`, while it runs.
    pub fn state_at(&self, now: f64) -> Option<IconStateId> {
        (now < self.until).then_some(self.state)
    }
}

/// Most transform animations an entity runs at once; the oldest goes first.
const MAX_TRACKS: usize = 8;
/// Longest step the client plays, deciseconds.
const MAX_STEP_DS: f32 = 600.0;

/// Running transform animations of an entity.
#[derive(Component, Clone, Debug)]
pub struct TransformAnims {
    tracks: Vec<Track>,
    /// The rest transform while a pose is on the entity's `Transform`.
    rest: Option<Transform>,
    /// The alpha finished animations ended on, multiplied.
    held_alpha: f32,
    /// Sprites (the entity's, its overlays') and their alpha before the pose's was put on.
    rest_alpha: Vec<(Entity, f32)>,
    /// The posed world affine while the pose shears.
    sheared: Option<Affine3A>,
}

impl Default for TransformAnims {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            rest: None,
            held_alpha: 1.0,
            rest_alpha: Vec::new(),
            sheared: None,
        }
    }
}

#[derive(Clone, Debug)]
struct Track {
    anim: TransformAnimation,
    start: f64,
}

impl TransformAnims {
    /// Starts `anim` at `now`, alongside the running ones. Over-long or empty animations are
    /// dropped and times are bounded: a bad message cannot freeze a sprite off its tile.
    pub fn play(&mut self, mut anim: TransformAnimation, now: f64) {
        if anim.steps.is_empty() || anim.steps.len() > MAX_ANIMATION_STEPS {
            return;
        }
        for step in &mut anim.steps {
            step.time_ds = if step.time_ds.is_finite() {
                step.time_ds.clamp(0.0, MAX_STEP_DS)
            } else {
                0.0
            };
        }
        if self.tracks.len() >= MAX_TRACKS {
            self.tracks.remove(0);
        }
        self.tracks.push(Track { anim, start: now });
    }

    /// BYOND `animate(atom)`: every animation ends, the entity is back at rest.
    pub fn stop(&mut self) {
        self.tracks.clear();
        self.held_alpha = 1.0;
    }

    /// Nothing runs and nothing is held: the component can go.
    fn idle(&self) -> bool {
        self.tracks.is_empty() && self.held_alpha == 1.0
    }

    /// The summed pose of the running animations at `now`; finished ones are dropped.
    fn pose(&mut self, now: f64) -> Pose {
        let mut total = Pose::REST;
        let mut held = self.held_alpha;
        self.tracks
            .retain(|t| match sample(&t.anim, (now - t.start) as f32) {
                Some(p) => {
                    total = total.then(p);
                    true
                }
                None => {
                    held *= final_alpha(&t.anim);
                    false
                }
            });
        self.held_alpha = held;
        total.alpha *= held;
        total
    }
}

/// A pose relative to rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub offset: Vec2,
    /// Clockwise degrees.
    pub turn: f32,
    pub scale: Vec2,
    /// Shear before the scale: `x += skew.x * y`, `y += skew.y * x`.
    pub skew: Vec2,
    /// Multiplies the sprite's alpha; 1 = as drawn.
    pub alpha: f32,
}

impl Pose {
    pub const REST: Self = Self {
        offset: Vec2::ZERO,
        turn: 0.0,
        scale: Vec2::ONE,
        skew: Vec2::ZERO,
        alpha: 1.0,
    };

    /// The pose `step` reaches; `alpha` is the previous step's, kept when the step sets none.
    fn of(step: &AnimationStep, alpha: f32) -> Self {
        Self {
            offset: Vec2::from(step.offset),
            turn: step.turn,
            scale: Vec2::from(step.scale),
            skew: Vec2::from(step.skew),
            alpha: step.alpha.map_or(alpha, |a| f32::from(a) / 255.0),
        }
    }

    fn lerp(self, to: Self, t: f32) -> Self {
        Self {
            offset: self.offset.lerp(to.offset, t),
            turn: self.turn + (to.turn - self.turn) * t,
            scale: self.scale.lerp(to.scale, t),
            skew: self.skew.lerp(to.skew, t),
            alpha: self.alpha + (to.alpha - self.alpha) * t,
        }
    }

    /// Parallel animations: offsets, turns and skews add, scales and alphas multiply.
    fn then(self, other: Self) -> Self {
        Self {
            offset: self.offset + other.offset,
            turn: self.turn + other.turn,
            scale: self.scale * other.scale,
            skew: self.skew + other.skew,
            alpha: self.alpha * other.alpha,
        }
    }
}

/// The alpha `anim` ends on: its last step that sets one.
fn final_alpha(anim: &TransformAnimation) -> f32 {
    anim.steps
        .iter()
        .rev()
        .find_map(|s| s.alpha)
        .map_or(1.0, |a| f32::from(a) / 255.0)
}

/// The pose of `anim` `elapsed` seconds after it started; `None` once it is over.
pub fn sample(anim: &TransformAnimation, elapsed: f32) -> Option<Pose> {
    let cycle: f32 = anim.steps.iter().map(|s| s.time_ds).sum::<f32>() / 10.0;
    let elapsed = elapsed.max(0.0);
    if cycle <= 0.0 || (anim.loops > 0 && elapsed >= cycle * f32::from(anim.loops)) {
        return None;
    }
    let mut t = elapsed % cycle;
    let mut from = Pose::REST;
    for step in &anim.steps {
        let to = Pose::of(step, from.alpha);
        let secs = step.time_ds / 10.0;
        if t < secs {
            return Some(from.lerp(to, ease(step.easing, t / secs)));
        }
        t -= secs;
        from = to;
    }
    Some(from)
}

/// BYOND easing of progress `t` in `[0, 1]`.
pub fn ease(easing: Easing, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let f = |t: f32| ease_in(easing.curve, t);
    match easing.mode {
        EaseMode::In => f(t),
        EaseMode::Out => 1.0 - f(1.0 - t),
        EaseMode::InOut if t < 0.5 => f(2.0 * t) / 2.0,
        EaseMode::InOut => 1.0 - f(2.0 - 2.0 * t) / 2.0,
    }
}

/// The `EASE_IN` form of each curve (Penner's equations); the others mirror it.
fn ease_in(curve: EaseCurve, t: f32) -> f32 {
    use core::f32::consts::{FRAC_PI_2, TAU};
    match curve {
        EaseCurve::Linear => t,
        EaseCurve::Sine => 1.0 - (t * FRAC_PI_2).cos(),
        EaseCurve::Quad => t * t,
        EaseCurve::Cubic => t * t * t,
        EaseCurve::Circular => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
        EaseCurve::Back => {
            const C1: f32 = 1.70158;
            (C1 + 1.0) * t * t * t - C1 * t * t
        }
        EaseCurve::Bounce => 1.0 - bounce_out(1.0 - t),
        EaseCurve::Elastic if t <= 0.0 || t >= 1.0 => t,
        EaseCurve::Elastic => {
            -(2f32.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * (TAU / 3.0)).sin()
        }
        // Stays at the start, then jumps to the end.
        EaseCurve::Jump => {
            if t >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
    }
}

fn bounce_out(t: f32) -> f32 {
    const N: f32 = 7.5625;
    const D: f32 = 2.75;
    if t < 1.0 / D {
        N * t * t
    } else if t < 2.0 / D {
        let t = t - 1.5 / D;
        N * t * t + 0.75
    } else if t < 2.5 / D {
        let t = t - 2.25 / D;
        N * t * t + 0.9375
    } else {
        let t = t - 2.625 / D;
        N * t * t + 0.984375
    }
}

/// `rest` with `pose` on it: turned and scaled around the tile's center, then offset in screen
/// pixels. z stays, so draw order does not change.
// shortcut: turns and scales around the 32x32 tile center like `sprites::turn`; the scale is in
// the sprite's own frame, which for a sprite already turned by its appearance (a lying mob) and
// a non-uniform scale differs from BYOND's screen-space matrix. Compose full 2D matrices if
// squash animations of lying mobs ever show it.
pub fn posed(rest: &Transform, pose: Pose) -> Transform {
    let (transform, _) = posed_parts(rest, pose);
    transform
}

/// [`posed`] as a full affine, with the pose's skew (applied first, in the sprite's frame, so
/// a BYOND `matrix(a, b, 0, d, e, 0)` = shear, then scale, then turn).
pub fn posed_affine(rest: &Transform, pose: Pose) -> Affine3A {
    posed_parts(rest, pose).1
}

fn posed_parts(rest: &Transform, pose: Pose) -> (Transform, Affine3A) {
    let center = Vec3::splat(TILE_SIZE as f32 / 2.0).with_z(0.0);
    let turn = Quat::from_rotation_z(-pose.turn.to_radians());
    let rotation = turn * rest.rotation;
    let scale = rest.scale * pose.scale.extend(1.0);
    // The tile center in the entity's local frame at rest, and where it must land now.
    let pivot = (rest.rotation.inverse() * center) / rest.scale;
    let target = rest.translation.with_z(0.0) + center + pose.offset.extend(0.0);
    let translation = (target - rotation * (scale * pivot)).with_z(rest.translation.z);
    let transform = Transform {
        translation,
        rotation,
        scale,
    };
    let shear = Mat3::from_cols(
        Vec3::new(1.0, pose.skew.y, 0.0),
        Vec3::new(pose.skew.x, 1.0, 0.0),
        Vec3::Z,
    );
    let linear = Mat3::from_quat(rotation) * Mat3::from_diagonal(scale) * shear;
    let affine = Affine3A::from_mat3_translation(
        linear,
        (target - linear * pivot).with_z(rest.translation.z),
    );
    (transform, affine)
}

/// `First`: takes last frame's poses off, so this frame's systems see the rest transform.
pub fn unpose(
    mut posed: Query<(&mut TransformAnims, &mut Transform)>,
    mut sprites: Query<&mut Sprite>,
) {
    for (mut anims, mut transform) in &mut posed {
        if let Some(rest) = anims.rest.take() {
            *transform = rest;
        }
        for (e, alpha) in anims.rest_alpha.drain(..) {
            if let Ok(mut sprite) = sprites.get_mut(e) {
                sprite.color.set_alpha(alpha);
            }
        }
    }
}

/// `PostUpdate`, after the sprite is placed: puts the current pose on; drops the component
/// once nothing runs.
pub fn pose(
    time: Res<Time>,
    mut anims: Query<(
        Entity,
        &mut TransformAnims,
        &mut Transform,
        Option<&crate::sprites::Overlays>,
    )>,
    mut sprites: Query<&mut Sprite>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, mut anim, mut transform, overlays) in &mut anims {
        let pose = anim.pose(now);
        if anim.idle() {
            commands.entity(entity).try_remove::<TransformAnims>();
            continue;
        }
        anim.rest = Some(*transform);
        let (posed, affine) = posed_parts(&transform, pose);
        *transform = posed;
        anim.sheared = (pose.skew != Vec2::ZERO).then_some(affine);
        if pose.alpha != 1.0 {
            let children = overlays.map_or(&[][..], |o| &o.0);
            for &e in std::iter::once(&entity).chain(children) {
                if let Ok(mut sprite) = sprites.get_mut(e) {
                    let alpha = sprite.color.alpha();
                    anim.rest_alpha.push((e, alpha));
                    sprite.color.set_alpha(alpha * pose.alpha.clamp(0.0, 1.0));
                }
            }
        }
    }
}

/// `PostUpdate`, after transform propagation: a pose that shears replaces the entity's
/// `GlobalTransform` (its `Transform` holds the pose without the shear) and its children's.
pub fn shear(
    mut posed: Query<(&TransformAnims, &mut GlobalTransform, Option<&Children>)>,
    mut children: Query<(&Transform, &mut GlobalTransform), Without<TransformAnims>>,
) {
    for (anims, mut global, kids) in &mut posed {
        let Some(affine) = anims.sheared else {
            continue;
        };
        *global = GlobalTransform::from(Mat4::from(affine));
        for &kid in kids.map_or(&[][..], |k| &k[..]) {
            if let Ok((local, mut kid_global)) = children.get_mut(kid) {
                *kid_global = GlobalTransform::from(Mat4::from(affine * local.compute_affine()));
            }
        }
    }
}

/// Ends flicks that ran out: the sprite is rebuilt with the appearance's own state.
pub fn end_flicks(
    time: Res<Time>,
    mut flicks: Query<(Entity, &Flick, Option<&mut Appearance>)>,
    mut commands: Commands,
) {
    let now = time.elapsed_secs_f64();
    for (entity, flick, appearance) in &mut flicks {
        if flick.state_at(now).is_none() {
            commands.entity(entity).try_remove::<Flick>();
            if let Some(mut a) = appearance {
                a.set_changed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(offset: [f32; 2], turn: f32, time_ds: f32) -> AnimationStep {
        AnimationStep {
            offset,
            turn,
            scale: [1.0, 1.0],
            time_ds,
            easing: Easing::LINEAR,
            alpha: None,
            skew: [0.0, 0.0],
        }
    }

    #[test]
    fn alpha_fades_holds_and_multiplies() {
        let fade = |alpha, time_ds| AnimationStep {
            alpha: Some(alpha),
            ..AnimationStep::rest(time_ds)
        };
        // `animate(alpha = 0, time = 2)`, then a step that leaves the alpha as it is.
        let anim = TransformAnimation {
            steps: vec![fade(0, 2.0), step([1.0, 0.0], 0.0, 2.0)],
            loops: 1,
        };
        let alpha = |secs: f32| sample(&anim, secs).map(|p| p.alpha);
        assert!((alpha(0.1).unwrap() - 0.5).abs() < 1e-4);
        assert!(
            alpha(0.3).unwrap().abs() < 1e-4,
            "kept by a step without alpha"
        );
        let mut anims = TransformAnims::default();
        anims.play(anim, 0.0);
        anims.play(
            TransformAnimation {
                steps: vec![fade(51, 10.0)],
                loops: 0,
            },
            0.0,
        );
        // A tenth of the way down to 0.2 (0.92), times the first's 0.5.
        assert!((anims.pose(0.1).alpha - 0.92 * 0.5).abs() < 1e-3);
        // The first is over: its 0 is held, the component stays.
        assert_eq!(anims.pose(0.5).alpha, 0.0);
        assert!(!anims.idle());
        anims.stop();
        assert!(anims.idle());
    }

    #[test]
    fn steps_go_from_pose_to_pose_and_loop_from_rest() {
        let anim = TransformAnimation {
            steps: vec![step([4.0, 0.0], 0.0, 2.0), step([0.0, 0.0], 0.0, 2.0)],
            loops: 2,
        };
        let at = |secs: f32| sample(&anim, secs).map(|p| p.offset.x);
        assert_eq!(at(0.0), Some(0.0));
        assert!((at(0.1).unwrap() - 2.0).abs() < 1e-4);
        assert!((at(0.2).unwrap() - 4.0).abs() < 1e-4);
        assert!((at(0.3).unwrap() - 2.0).abs() < 1e-4);
        // Second loop, from rest again.
        assert!((at(0.5).unwrap() - 2.0).abs() < 1e-4);
        assert_eq!(at(0.8), None);
        let forever = TransformAnimation { loops: 0, ..anim };
        assert!(sample(&forever, 1000.1).is_some());
    }

    #[test]
    fn parallel_animations_add_up_and_finished_ones_drop() {
        let mut anims = TransformAnims::default();
        anims.play(
            TransformAnimation {
                steps: vec![step([2.0, 0.0], 10.0, 1.0), step([2.0, 0.0], 10.0, 9.0)],
                loops: 1,
            },
            0.0,
        );
        anims.play(
            TransformAnimation {
                steps: vec![step([0.0, 3.0], 5.0, 1.0), step([0.0, 3.0], 5.0, 1.0)],
                loops: 1,
            },
            0.0,
        );
        let both = anims.pose(0.15);
        assert!((both.offset - Vec2::new(2.0, 3.0)).length() < 1e-4);
        assert!((both.turn - 15.0).abs() < 1e-4);
        let one = anims.pose(0.5);
        assert!((one.offset - Vec2::new(2.0, 0.0)).length() < 1e-4);
        assert_eq!(anims.tracks.len(), 1);
        anims.play(
            TransformAnimation {
                steps: vec![],
                loops: 1,
            },
            0.0,
        );
        assert_eq!(anims.tracks.len(), 1, "an empty animation is dropped");
    }

    #[test]
    fn easing_ends_where_it_should() {
        use EaseCurve::*;
        for curve in [
            Linear, Sine, Quad, Cubic, Circular, Back, Bounce, Elastic, Jump,
        ] {
            for mode in [EaseMode::In, EaseMode::Out, EaseMode::InOut] {
                let e = Easing::with(curve, mode);
                assert!(ease(e, 0.0).abs() < 1e-4, "{curve:?} {mode:?} starts at 0");
                assert!(
                    (ease(e, 1.0) - 1.0).abs() < 1e-4,
                    "{curve:?} {mode:?} ends at 1"
                );
            }
        }
        // `BACK_EASING|EASE_IN` first pulls back.
        assert!(ease(Easing::with(Back, EaseMode::In), 0.2) < 0.0);
        assert!((ease(Easing::of(Sine), 0.5) - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_pose_turns_around_the_tile_center_and_offsets_in_screen_space() {
        let center = Vec3::new(16.0, 16.0, 0.0);
        let rest = Transform::from_xyz(64.0, 32.0, 5.0);
        let pose = Pose {
            offset: Vec2::new(3.0, -2.0),
            turn: 90.0,
            scale: Vec2::splat(2.0),
            skew: Vec2::ZERO,
            alpha: 1.0,
        };
        let t = posed(&rest, pose);
        // The tile center lands offset, nothing else moves it; z is kept.
        let drawn = t.transform_point(center);
        assert!((drawn - Vec3::new(64.0 + 16.0 + 3.0, 32.0 + 16.0 - 2.0, 5.0)).length() < 1e-3);
        // Clockwise: the sprite's up points east.
        assert!((t.rotation * Vec3::Y - Vec3::X).length() < 1e-5);
        assert_eq!(t.scale, Vec3::new(2.0, 2.0, 1.0));
        assert_eq!(posed(&rest, Pose::REST), rest);
    }

    #[test]
    fn a_pose_on_a_turned_sprite_keeps_its_center() {
        // A lying mob: the entity sits on the tile corner, turned; its anchors put the local
        // point `rotation^-1 * center` on the tile center (`sprites::turn`).
        let rotation = Quat::from_rotation_z(-90f32.to_radians());
        let center = Vec3::new(16.0, 16.0, 0.0);
        let rest = Transform::from_xyz(0.0, 0.0, 1.0).with_rotation(rotation);
        let local_center = rotation.inverse() * center;
        let t = posed(
            &rest,
            Pose {
                offset: Vec2::new(1.0, 0.0),
                turn: 15.0,
                scale: Vec2::splat(1.5),
                skew: Vec2::ZERO,
                alpha: 1.0,
            },
        );
        let drawn = t.transform_point(local_center);
        assert!((drawn - Vec3::new(17.0, 16.0, 1.0)).length() < 1e-3);
    }

    #[test]
    fn a_closet_door_swings_on_its_hinge() {
        // tg `get_door_transform(angle)`: Translate(-hinge, 0), then
        // matrix(cos, 0, 0, -sin * squish, 1, 0), then Translate(hinge, 0), around the icon's
        // centre. As a pose: scale x by cos, skew y by -sin * squish, offset by what the hinge
        // translations leave.
        let (hinge, squish, angle) = (-12.0f32, 0.12f32, 50f32.to_radians());
        let (sin, cos) = angle.sin_cos();
        let d = -sin * squish;
        let pose = Pose {
            offset: Vec2::new(hinge * (1.0 - cos), -d * hinge),
            turn: 0.0,
            scale: Vec2::new(cos, 1.0),
            skew: Vec2::new(0.0, d),
            alpha: 1.0,
        };
        let rest = Transform::from_xyz(64.0, 32.0, 5.0);
        let affine = posed_affine(&rest, pose);
        let center = Vec3::new(16.0, 16.0, 0.0);
        let byond = |p: Vec2| Vec2::new(cos * p.x, d * p.x + p.y);
        for p in [
            Vec2::new(hinge, 0.0),
            Vec2::new(10.0, 7.0),
            Vec2::new(-3.0, -9.0),
        ] {
            // A point `p` from the icon's centre lands where BYOND's matrix puts it.
            let local = center + p.extend(0.0);
            let drawn = affine.transform_point3(local) - rest.translation - center;
            let expected = byond(p - Vec2::new(hinge, 0.0)) + Vec2::new(hinge, 0.0);
            assert!(
                (drawn.xy() - expected).length() < 1e-4,
                "{p} {drawn} {expected}"
            );
            assert_eq!(drawn.z, 0.0);
        }
        // Halfway through, the shear is halfway too.
        let half = Pose::REST.lerp(pose, 0.5);
        assert!((half.skew.y - d / 2.0).abs() < 1e-6);
    }

    #[test]
    fn an_unsheared_affine_is_the_transform() {
        let rest = Transform::from_xyz(64.0, 32.0, 5.0)
            .with_rotation(Quat::from_rotation_z(0.3))
            .with_scale(Vec3::new(1.5, 0.5, 1.0));
        let pose = Pose {
            offset: Vec2::new(1.0, 2.0),
            turn: 30.0,
            scale: Vec2::new(0.5, 2.0),
            skew: Vec2::ZERO,
            alpha: 1.0,
        };
        let a = posed_affine(&rest, pose);
        let b = posed(&rest, pose).compute_affine();
        assert!(a.abs_diff_eq(b, 1e-4), "{a:?} {b:?}");
    }
}
