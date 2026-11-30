// `SpriteFx` (fx.rs): a sprite masked by another icon state's alpha (BYOND `alpha` filter with an
// icon) and distorted by waves (`wave` filters), the outline of a sprite (`outline` filter), or
// rays (`rays` filter). Looping animations run off `globals.time`; the math mirrors fx.rs
// (`cycle_at`, `pulse_at`, `wave_shift`, `rays_alpha`), whose tests check it. Pixel lookups use `textureLoad`:
// atlas pages are pixel art, and a neighbour icon in the page must never bleed in.
// Non-bindless only: the extension has no bindless layout, so Bevy binds the sprite material
// the plain way.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
import bevy_sprite_render::mesh2d::view_bindings::{view, globals};
import bevy_sprite_render::sprite_mesh::functions::{get_final_uv, get_final_color};
import bevy_sprite_render::sprite_mesh::bindings::texture;

@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping;
@if(SRGB_OUTPUT)
import bevy_render::color_operations::linear_to_srgb;
@if(OKLAB_OUTPUT)
import bevy_render::color_operations::linear_rgb_to_oklab;

struct FxParams {
    mask_rect: vec4<f32>,
    outline_color: vec4<f32>,
    mask_offset: vec2<f32>,
    outline_size: f32,
    flags: u32,
    pulse: vec4<f32>,
    center_shift: vec2<f32>,
    wave_count: u32,
    waves: array<vec4<f32>, 10>,
    wave_offsets: array<vec4<f32>, 10>,
    rays_color: vec4<f32>,
    rays: vec4<f32>,
    rays_offset: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(20) var<uniform> fx: FxParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var mask_page: texture_2d<f32>;

const FLAG_MASK: u32 = 1u;
const FLAG_INVERSE: u32 = 2u;
const FLAG_OUTLINE: u32 = 4u;
const FLAG_MASK_FIRST: u32 = 8u;
const FLAG_PULSE: u32 = 16u;
const FLAG_RAYS: u32 = 32u;
const TAU: f32 = 6.283185307;

// A looping offset (from, to, cycle seconds) now.
fn cycle_at(c: vec4<f32>) -> f32 {
    if !(c.z > 0.0) {
        return c.x;
    }
    return c.x + (c.y - c.x) * fract(globals.time / c.z);
}

// The outline's alpha multiplier now.
fn pulse_at() -> f32 {
    let p = fx.pulse;
    let total = p.z + p.w;
    if !(total > 0.0) {
        return p.y;
    }
    let ph = globals.time - floor(globals.time / total) * total;
    if ph < p.z {
        return p.y + (p.x - p.y) * ph / p.z;
    }
    return p.x + (p.y - p.x) * (ph - p.z) / p.w;
}

// BYOND's wave equation summed over the waves, at `pos` (pixels from the atom's icon center,
// +y up).
fn wave_shift(pos: vec2<f32>) -> vec2<f32> {
    var shift = vec2(0.0);
    for (var i = 0u; i < fx.wave_count; i++) {
        let w = fx.waves[i];
        let len2 = dot(w.xy, w.xy);
        let d = dot(pos, w.xy) / len2;
        let amp = w.z * sin(TAU * (d - cycle_at(fx.wave_offsets[i])));
        var dir = w.xy / sqrt(len2);
        if w.w > 0.5 {
            dir = vec2(-dir.y, dir.x);
        }
        shift += dir * amp;
    }
    return shift;
}

// The sprite at continuous point `q` (pixels from the frame's top-left), bilinear over
// premultiplied alpha so transparent neighbours do not darken the edge.
fn sprite_bilinear(origin: vec2<f32>, size: vec2<f32>, q: vec2<f32>) -> vec4<f32> {
    let c = q - 0.5;
    let i = floor(c);
    let f = c - i;
    let t00 = sprite_texel(origin, size, i);
    let t10 = sprite_texel(origin, size, i + vec2(1.0, 0.0));
    let t01 = sprite_texel(origin, size, i + vec2(0.0, 1.0));
    let t11 = sprite_texel(origin, size, i + vec2(1.0, 1.0));
    let pm = mix(
        mix(vec4(t00.rgb * t00.a, t00.a), vec4(t10.rgb * t10.a, t10.a), f.x),
        mix(vec4(t01.rgb * t01.a, t01.a), vec4(t11.rgb * t11.a, t11.a), f.x),
        f.y,
    );
    if pm.a <= 0.0 {
        return vec4(0.0);
    }
    return vec4(pm.rgb / pm.a, pm.a);
}

// lowbias32, as fx.rs `hash`.
fn hash(v: u32) -> u32 {
    var x = v;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    return x ^ (x >> 16u);
}

fn ease(f: f32) -> f32 {
    return f * f * (3.0 - 2.0 * f);
}

fn noise(c: u32, k: u32) -> f32 {
    return f32(hash(c ^ hash(k))) / 4294967295.0;
}

// The rays' alpha at `pos` (pixels from their center).
fn rays_alpha(pos: vec2<f32>) -> f32 {
    let size = fx.rays.x;
    let density = fx.rays.y;
    let threshold = fx.rays.z;
    let factor = fx.rays.w;
    let n = u32(density);
    var turn = atan2(pos.y, pos.x) / TAU;
    turn = turn - floor(turn);
    let a = turn * density;
    let cell = u32(floor(a));
    let fa = ease(fract(a));
    let c0 = cell % n;
    let c1 = (cell + 1u) % n;
    var t = cycle_at(fx.rays_offset);
    t = t - floor(t / 1000.0) * 1000.0;
    let t0 = u32(floor(t));
    let ft = ease(fract(t));
    let t1 = (t0 + 1u) % 1000u;
    let s0 = mix(noise(c0, t0), noise(c1, t0), fa);
    let s1 = mix(noise(c0, t1), noise(c1, t1), fa);
    let strength = mix(s0, s1, ft);
    var s = 0.0;
    if threshold < 1.0 {
        s = clamp((strength - threshold) / (1.0 - threshold), 0.0, 1.0);
    }
    let len = size * (1.0 - factor + factor * s);
    if len <= 0.0 {
        return 0.0;
    }
    return s * clamp(1.0 - length(pos) / len, 0.0, 1.0);
}

// The sprite's pixel `p` (column from the left, row from the top of a `size` frame at `origin`
// in its page); transparent outside the frame.
fn sprite_texel(origin: vec2<f32>, size: vec2<f32>, p: vec2<f32>) -> vec4<f32> {
    if any(p < vec2(0.0)) || any(p >= size) {
        return vec4(0.0);
    }
    return textureLoad(texture, vec2<i32>(origin + p), 0);
}

// The mask's alpha over the sprite's pixel `p`: the mask frame shares the sprite's bottom-left
// corner, moved by `mask_offset` (+y up).
fn mask_alpha(p: vec2<f32>, size: vec2<f32>) -> f32 {
    if (fx.flags & FLAG_MASK) == 0u {
        return 1.0;
    }
    let mask_size = fx.mask_rect.zw - fx.mask_rect.xy;
    let q = vec2(p.x - fx.mask_offset.x, p.y + fx.mask_offset.y + mask_size.y - size.y);
    var a = 0.0;
    if all(q >= vec2(0.0)) && all(q < mask_size) {
        a = textureLoad(mask_page, vec2<i32>(fx.mask_rect.xy + q), 0).a;
    }
    if (fx.flags & FLAG_INVERSE) != 0u {
        return 1.0 - a;
    }
    return a;
}

fn shade(color: vec4<f32>) -> vec4<f32> {
    var out = color;
@if(TONEMAP_IN_SHADER)
    out = tonemapping::tone_mapping(out, view.color_grading);
@if(SRGB_OUTPUT)
    out = vec4(linear_to_srgb(out.rgb), out.a);
@if(OKLAB_OUTPUT)
    out = vec4(linear_rgb_to_oklab(out.rgb), out.a);
    return out;
}

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    let i = mesh.instance_index;
    if (fx.flags & FLAG_RAYS) != 0u {
        // The quad spans the rays' reach around their center; uv runs down.
        let half = fx.rays.x;
        let pos = vec2(mesh.uv.x - 0.5, 0.5 - mesh.uv.y) * 2.0 * min(half, 512.0);
        var color = fx.rays_color;
        color.a *= rays_alpha(pos);
        return shade(get_final_color(color, i));
    }
    let page = vec2<f32>(textureDimensions(texture));
    let rect_min = get_final_uv(vec2(0.0), i) * page;
    let rect_size = get_final_uv(vec2(1.0), i) * page - rect_min;
    let outline = (fx.flags & FLAG_OUTLINE) != 0u;
    // An outline sprite's frame is the source's grown by `pad` on each side.
    var pad = 0.0;
    if outline {
        pad = ceil(fx.outline_size);
    }
    let origin = rect_min + pad;
    let size = rect_size - 2.0 * pad;
    let p = min(floor(mesh.uv * rect_size), rect_size - 1.0) - pad;

    if !outline {
        var color: vec4<f32>;
        if fx.wave_count == 0u {
            color = sprite_texel(origin, size, p);
        } else {
            // The pixel's center, +y up from the frame's bottom-left; the atom's icon center.
            let up = vec2(p.x + 0.5, size.y - p.y - 0.5);
            let center = size / 2.0 + fx.center_shift;
            let src = up - wave_shift(up - center);
            color = sprite_bilinear(origin, size, vec2(src.x, size.y - src.y));
        }
        color.a *= mask_alpha(p, size);
        return shade(get_final_color(color, i));
    }

    let mask_first = (fx.flags & FLAG_MASK_FIRST) != 0u;
    let r = i32(pad);
    let reach = fx.outline_size * fx.outline_size;
    var near = 0.0;
    for (var dy = -r; dy <= r; dy++) {
        for (var dx = -r; dx <= r; dx++) {
            if f32(dx * dx + dy * dy) > reach {
                continue;
            }
            let q = p + vec2(f32(dx), f32(dy));
            var a = sprite_texel(origin, size, q).a;
            if mask_first {
                a *= mask_alpha(q, size);
            }
            near = max(near, a);
        }
    }
    var color = fx.outline_color;
    color.a *= near;
    if (fx.flags & FLAG_PULSE) != 0u {
        color.a *= pulse_at();
    }
    if !mask_first {
        color.a *= mask_alpha(p, size);
    }
    return shade(get_final_color(color, i));
}
