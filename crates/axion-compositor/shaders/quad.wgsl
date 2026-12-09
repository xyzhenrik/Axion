// Instanced rounded rectangles: solid fills (anti-aliased) and soft shadows.

struct Viewport {
    size: vec2f,
    // Corner smoothing of every rounded rectangle (0 = circular arcs), then unused.
    smoothing: f32,
    _pad: f32,
}

@group(0) @binding(0) var<uniform> viewport: Viewport;

struct Instance {
    // x, y, width, height in physical pixels.
    @location(0) rect: vec4f,
    @location(1) color: vec4f,
    // corner radius, softness (0 = crisp edge, > 0 = shadow blur radius), ring width (0 = filled),
    // knockout (1 = a shadow trimmed under its own shape).
    @location(2) params: vec4f,
}

struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) local: vec2f,
    @location(1) half_size: vec2f,
    @location(2) color: vec4f,
    @location(3) params: vec4f,
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let corner = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
    // Grow the quad so soft edges and anti-aliasing aren't clipped.
    let pad = inst.params.y + 1.0;
    let p = inst.rect.xy - vec2f(pad) + corner * (inst.rect.zw + vec2f(2.0 * pad));
    var out: VsOut;
    out.pos = vec4f(p / viewport.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    out.half_size = inst.rect.zw * 0.5;
    out.local = p - (inst.rect.xy + out.half_size);
    out.color = inst.color;
    out.params = inst.params;
    return out;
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
    let d = sd_squircle(in.local, in.half_size, in.params.x, viewport.smoothing);
    let softness = in.params.y;
    var coverage: f32;
    if (softness > 0.0) {
        coverage = 1.0 - smoothstep(-softness * 0.5, softness, d);
        if (in.params.w > 0.5) {
            // Not under the card itself: a translucent card must not look darker for its shadow.
            coverage = coverage * clamp(d + 0.5, 0.0, 1.0);
        }
    } else {
        coverage = clamp(0.5 - d, 0.0, 1.0);
        let ring = in.params.z;
        if (ring > 0.0) {
            // Only the band between the edge and `ring` px inside it.
            coverage = coverage * clamp(d + ring + 0.5, 0.0, 1.0);
        }
    }
    return vec4f(in.color.rgb, in.color.a * coverage);
}
