// `SpriteFx` (fx.rs): a sprite masked by another icon state's alpha (BYOND `alpha` filter with an
// icon), or the outline of a sprite (BYOND `outline` filter). Pixel lookups use `textureLoad`:
// atlas pages are pixel art, and a neighbour icon in the page must never bleed in.
// Non-bindless only: the extension has no bindless layout, so Bevy binds the sprite material
// the plain way.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
import bevy_sprite_render::mesh2d::view_bindings::view;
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
};

@group(constants::MATERIAL_BIND_GROUP) @binding(20) var<uniform> fx: FxParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var mask_page: texture_2d<f32>;

const FLAG_MASK: u32 = 1u;
const FLAG_INVERSE: u32 = 2u;
const FLAG_OUTLINE: u32 = 4u;
const FLAG_MASK_FIRST: u32 = 8u;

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
        var color = sprite_texel(origin, size, p);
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
    if !mask_first {
        color.a *= mask_alpha(p, size);
    }
    return shade(get_final_color(color, i));
}
