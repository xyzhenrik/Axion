// The kit's instanced primitives: filled and stroked rounded rectangles with continuous
// (superellipse) corners, analytic soft shadows and icon masks, each clipped to a rounded
// rectangle. Colours are straight sRGB and blend in sRGB space (as macOS and the web do): the
// target is a linear-format view of the frame.

struct Frame {
    size: vec2f,
    _pad: vec2f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct Instance {
    // x, y, width, height (px).
    @location(0) rect: vec4f,
    // Straight sRGB colour.
    @location(1) color: vec4f,
    // Corner extent (px), superellipse exponent, kind (0 fill, 1 stroke, 2 shadow, 3 icon),
    // stroke width or shadow sigma (px).
    @location(2) shape: vec4f,
    // Icon: atlas texel min, max. Shadow: the part of the frame (min, max, px) it covers (an
    // empty one: all of its quad).
    @location(3) uv: vec4f,
    // Clip rectangle min, max (px).
    @location(4) clip: vec4f,
    // Clip corner extent (px), exponent; arrow tip radius, arrow fillet (px).
    @location(5) clip_shape: vec4f,
    // A popover's arrow: inner apex (px), tan of its half angle, signed depth to its base
    // (0: none). See axion_glass::Arrow::gpu.
    @location(6) arrow: vec4f,
}

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) rect: vec4f,
    @location(2) @interpolate(flat) color: vec4f,
    @location(3) @interpolate(flat) shape: vec4f,
    @location(4) uv: vec2f,
    @location(5) @interpolate(flat) clip: vec4f,
    @location(6) @interpolate(flat) clip_shape: vec4f,
    @location(7) @interpolate(flat) arrow: vec4f,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let kind = inst.shape.z;
    // Room for anti-aliasing, the stroke's outer half and the shadow's tail.
    var pad = 1.0;
    if kind > 0.5 && kind < 1.5 {
        pad = 0.5 * inst.shape.w + 1.0;
    } else if kind > 1.5 && kind < 2.5 {
        pad = 3.0 * inst.shape.w + 1.0;
    } else if kind > 2.5 {
        pad = 0.0;
    }
    var lo = inst.rect.xy - vec2f(pad);
    var hi = inst.rect.xy + inst.rect.zw + vec2f(pad);
    if inst.arrow.w != 0.0 {
        // The arrow's tip lies about its tip radius past the inner apex.
        let reach = inst.clip_shape.z + pad;
        lo.y = min(lo.y, inst.arrow.y - reach);
        hi.y = max(hi.y, inst.arrow.y + reach);
    }
    // A shadow can be asked to cover only a part of its quad.
    if kind > 1.5 && kind < 2.5 && inst.uv.z > inst.uv.x && inst.uv.w > inst.uv.y {
        lo = max(lo, inst.uv.xy);
        hi = min(hi, inst.uv.zw);
    }
    // Never cover more than the clip.
    lo = max(lo, inst.clip.xy);
    hi = max(min(hi, inst.clip.zw), lo);
    let p = mix(lo, hi, corner);
    var out: VsOut;
    out.pos = vec4f(p / frame.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.p = p;
    out.rect = inst.rect;
    out.color = inst.color;
    out.shape = inst.shape;
    let t = (p - inst.rect.xy) / max(inst.rect.zw, vec2f(1e-3));
    out.uv = mix(inst.uv.xy, inst.uv.zw, t) / vec2f(textureDimensions(atlas));
    out.clip = inst.clip;
    out.clip_shape = inst.clip_shape;
    out.arrow = inst.arrow;
    return out;
}

// Distance to a rounded box whose corners are superellipses of exponent n with extent r along
// each edge (n = 2: circular). Divided by the gradient length: a true distance near the edge.
fn sd_rrect(p: vec2f, half: vec2f, r_in: f32, n: f32) -> f32 {
    let r = clamp(r_in, 0.0, min(half.x, half.y));
    let w = abs(p) - (half - vec2f(r));
    let g = max(w.x, w.y);
    if g > 0.0 && r > 0.0 {
        // Along a straight edge (past the inner box in one axis only) the corner profile is
        // flat: the same value as below, without the powers (most of an edge's rim).
        if min(w.x, w.y) <= 0.0 {
            return g - r;
        }
        let q = max(w, vec2f(1e-7));
        if n <= 2.001 {
            return length(q) - r;
        }
        let l = pow(pow(q.x, n) + pow(q.y, n), 1.0 / n);
        let grad = pow(q / l, vec2f(n - 1.0));
        return (l - r) / length(grad);
    }
    if r <= 0.0 {
        return length(max(w, vec2f(0.0))) + min(g, 0.0);
    }
    return g - r;
}

// Signed distance to the triangle a, b, c.
fn sd_triangle(p: vec2f, a: vec2f, b: vec2f, c: vec2f) -> f32 {
    let verts = array<vec2f, 3>(a, b, c);
    let orient = sign((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x));
    var best = 1e9;
    var inside = true;
    for (var i = 0u; i < 3u; i++) {
        let e0 = verts[i];
        let e = verts[(i + 1u) % 3u] - e0;
        let t = clamp(dot(p - e0, e) / max(dot(e, e), 1e-6), 0.0, 1.0);
        best = min(best, length(p - e0 - e * t));
        if orient * (e.x * (p.y - e0.y) - e.y * (p.x - e0.x)) < 0.0 {
            inside = false;
        }
    }
    return select(best, -best, inside);
}

// The rounded box joined with its arrow (the same outline as the glass's, common.wgsl).
fn sd_callout(p: vec2f, box_d: f32, arrow: vec4f, tip_r: f32, k: f32) -> f32 {
    let half = arrow.z * abs(arrow.w);
    let base = arrow.y + arrow.w;
    let t = sd_triangle(p, arrow.xy, vec2f(arrow.x - half, base), vec2f(arrow.x + half, base)) - tip_r;
    if k <= 0.0 {
        return min(box_d, t);
    }
    // Cubic smooth minimum, as the glass's smin_w.
    let kc = 1.5 * k;
    let h = max(kc - abs(box_d - t), 0.0) / kc;
    return min(box_d, t) - 0.5 * h * h * h * kc / 3.0;
}

fn erf_approx(x: f32) -> f32 {
    let c = clamp(x, -4.0, 4.0);
    return tanh(c * (1.1283792 + 0.1003 * c * c));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4f {
    let half = 0.5 * in.rect.zw;
    let centre = in.rect.xy + half;
    let kind = in.shape.z;
    var coverage = 1.0;
    if kind < 2.5 {
        var d = sd_rrect(in.p - centre, half, in.shape.x, in.shape.y);
        if in.arrow.w != 0.0 {
            d = sd_callout(in.p, d, in.arrow, in.clip_shape.z, in.clip_shape.w);
        }
        if kind < 0.5 {
            coverage = clamp(0.5 - d, 0.0, 1.0);
        } else if kind < 1.5 {
            // The share of the pixel (one px across the edge, box filter) the stroke's band
            // [-w/2, w/2] covers: exact for hairlines thinner than a pixel too.
            let hw = 0.5 * in.shape.w;
            coverage = max(min(d + 0.5, hw) - max(d - 0.5, -hw), 0.0);
        } else {
            // A Gaussian-blurred shape: the share of the kernel inside.
            let sigma = max(in.shape.w, 1e-3);
            coverage = 0.5 - 0.5 * erf_approx(d / (sigma * 1.4142135));
        }
    } else {
        coverage = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0).r;
    }
    // The rounded clip.
    let clip_half = 0.5 * (in.clip.zw - in.clip.xy);
    let clip_centre = in.clip.xy + clip_half;
    let dc = sd_rrect(in.p - clip_centre, clip_half, in.clip_shape.x, in.clip_shape.y);
    coverage *= clamp(0.5 - dc, 0.0, 1.0);
    let a = in.color.a * coverage;
    if a <= 0.0 {
        discard;
    }
    return vec4f(in.color.rgb, a);
}
