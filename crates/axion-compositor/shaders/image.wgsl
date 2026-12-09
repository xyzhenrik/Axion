// One textured rectangle with rounded corners and opacity (page frames, thumbnails, blits).

struct Draw {
    // x, y, width, height in physical pixels.
    rect: vec4f,
    // Texture region to show: u, v, width, height in 0–1.
    uv: vec4f,
    viewport: vec2f,
    radius: f32,
    opacity: f32,
    // Corner smoothing (0 = circular arcs).
    smoothing: f32,
}

@group(0) @binding(0) var<uniform> draw: Draw;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var tex: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    let corner = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let p = draw.rect.xy + corner * draw.rect.zw;
    var out: VsOut;
    out.pos = vec4f(p / draw.viewport * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.uv = corner;
    return out;
}

fn texture_uv(corner: vec2f) -> vec2f {
    return draw.uv.xy + corner * draw.uv.zw;
}


// A rounded box with Apple's continuous (squircle) corners: the corner is a superellipse fitted
// to Figma's corner smoothing, the same outline `axion-liquid` gives glass, so plates, cards and
// clips lie exactly on the glass they back. `smoothing` 0 is a plain circular arc.
fn sd_squircle(p: vec2f, b: vec2f, r: f32, smoothing: f32) -> f32 {
    let budget = min(b.x, b.y);
    let rr = clamp(r, 0.0, budget);
    if (rr <= 0.0) {
        return length(max(abs(p) - b, vec2f(0.0))) + min(max(abs(p).x - b.x, abs(p).y - b.y), 0.0);
    }
    let s = min(clamp(smoothing, 0.0, 1.0), max(budget / rr - 1.0, 0.0));
    let extent = rr * (1.0 + 0.42 * s + 0.18 * s * s);
    let n = 2.0 + 0.95 * s + 0.6 * s * s;
    let w = abs(p) - (b - vec2f(extent));
    let g = max(w.x, w.y);
    if (g <= 0.0) {
        return g - extent;
    }
    let q = max(w, vec2f(1e-7));
    if (n <= 2.001) {
        return length(q) - extent;
    }
    let l = pow(pow(q.x, n) + pow(q.y, n), 1.0 / n);
    let grad = pow(q / l, vec2f(n - 1.0));
    return (l - extent) / length(grad);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4f {
    let color = textureSampleLevel(tex, samp, texture_uv(in.uv), 0.0);
    var alpha = color.a * draw.opacity;
    if (draw.radius > 0.0) {
        let half_size = draw.rect.zw * 0.5;
        let d = sd_squircle((in.uv - 0.5) * draw.rect.zw, half_size, draw.radius, draw.smoothing);
        alpha *= clamp(0.5 - d, 0.0, 1.0);
    }
    return vec4f(color.rgb, alpha);
}
