// One textured rectangle with continuous corners, opacity and a rounded clip (page cards,
// images the app registered, and the present blit). Writes sRGB-encoded colour into a
// linear-format view (blending in sRGB space).

struct Draw {
    // x, y, width, height (px).
    rect: vec4f,
    // Texture region: u, v, width, height in 0–1.
    uv: vec4f,
    // Clip min, max (px).
    clip: vec4f,
    // Corner extent (px), exponent, opacity, transfer (0: none, the texture holds sRGB-encoded
    // values in a linear format, e.g. CEF frames; 1: encode, an sRGB-format view samples linear
    // values; 2: decode, for a blit onto an sRGB-format surface).
    shape: vec4f,
    // Clip corner extent (px), exponent, frame width, frame height.
    clip_shape: vec4f,
}

@group(0) @binding(0) var<uniform> draw: Draw;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let corner = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let lo = max(draw.rect.xy, draw.clip.xy);
    let hi = max(min(draw.rect.xy + draw.rect.zw, draw.clip.zw), lo);
    let p = mix(lo, hi, corner);
    var out: VsOut;
    out.pos = vec4f(p / draw.clip_shape.zw * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.p = p;
    return out;
}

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

fn srgb_to_linear(c: vec3f) -> vec3f {
    let lo = c / 12.92;
    let hi = pow((c + vec3f(0.055)) / 1.055, vec3f(2.4));
    return select(hi, lo, c <= vec3f(0.04045));
}

fn linear_to_srgb(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    let lo = x * 12.92;
    let hi = 1.055 * pow(x, vec3f(1.0 / 2.4)) - vec3f(0.055);
    return select(hi, lo, x <= vec3f(0.0031308));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4f {
    let t = (in.p - draw.rect.xy) / max(draw.rect.zw, vec2f(1e-3));
    let color = textureSampleLevel(tex, samp, draw.uv.xy + t * draw.uv.zw, 0.0);
    var rgb = color.rgb;
    if draw.shape.w > 1.5 {
        rgb = srgb_to_linear(rgb);
    } else if draw.shape.w > 0.5 {
        rgb = linear_to_srgb(rgb);
    }
    let half = 0.5 * draw.rect.zw;
    let d = sd_rrect(in.p - (draw.rect.xy + half), half, draw.shape.x, draw.shape.y);
    let clip_half = 0.5 * (draw.clip.zw - draw.clip.xy);
    let dc = sd_rrect(in.p - (draw.clip.xy + clip_half), clip_half, draw.clip_shape.x, draw.clip_shape.y);
    let a = color.a * draw.shape.z * clamp(0.5 - d, 0.0, 1.0) * clamp(0.5 - dc, 0.0, 1.0);
    return vec4f(rgb, a);
}
