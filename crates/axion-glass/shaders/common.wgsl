// Shared by glass.wgsl, shadow.wgsl and luma.wgsl: frame globals, shapes, containers, the
// container signed distance field, and colour helpers. Concatenated in front of each of them.

struct Globals {
    frame: vec4f,      // frame width, height (px), region origin x, y (px)
    tex: vec4f,        // sharp copy texture size (texels), blurred texture size (texels)
    valid: vec4f,      // valid sharp size (px), valid blurred size (texels)
    light_face: vec4f, // light floor OKLab L, a, b; floor weight
    dark_face: vec4f,  // dark floor OKLab L, a, b; floor weight
    face_misc: vec4f,  // chroma kept light, chroma kept dark, rim light, rim dark
    edge: vec4f,       // dark edge light, dark edge dark, edge width (px), contrast border (px)
    optics: vec4f,     // band small (px), band large (px), refraction, edge clarity
    optics2: vec4f,    // dispersion (px), rim width (px), specular, clear dim
    light: vec4f,      // direction toward the light (x, y), press glow, large glass extra opacity
    shadow_s: vec4f,   // small shadow: offset y (px), sigma (px), opacity, busy gain
    shadow_l: vec4f,   // large shadow: offset y (px), sigma (px), opacity; dark glass chroma at low lightness
    blur: vec4f,       // blurred texels per px, probe texels per px, fast interior on (1/0), band lightness reveal
    lens: vec4f,       // index of refraction, bevel profile exponent, thumb lens minify, lens rim lift
    lens2: vec4f,      // thumb lens: rim band (px), edge displacement (share of band), dispersion (px), body lift
    face_edge: vec4f,  // light glass: band lightness reveal, specular, lightness lift; text contrast ratio
    lens3: vec4f,      // thumb lens: end shade (OKLab L share), dark hairline opacity, its width (px); unused
};

struct Shape {
    center_half: vec4f, // centre (px), half size (px)
    corner: vec4f,      // corner extent (px), exponent, size mix (0 small, 1 large), lensing
    tint: vec4f,        // tint OKLab L, a, b; prominence
    press: vec4f,       // press point (px), strength, reach (px)
    misc: vec4f,        // clear variant (0/1), shorter half side (px), arrow tip radius, arrow fillet (px)
    arrow: vec4f,       // arrow's inner apex (px), tan of its half angle, signed depth to its base (0: none)
    lens: vec4f,        // thumb lens (0/1), unused, unused, unused (frost: misc.x = 2)
};

struct Container {
    quad: vec4f,   // composite quad min, max (px)
    shadow: vec4f, // shadow quad min, max (px)
    probe: vec4f,  // members' union min, max (px): where the luma probe looks
    info: vec4u,   // first shape, shape count, unused, unused
    geo: vec4f,    // merge radius k (px), face (0 dark, 1 light), size mix, lensing
    clip: vec4f,   // clip rectangle min, max (px)
    clip_info: vec4f, // clip corner radius (px), clip on (1/0), unused, unused
};

// Bindings 0–2 are shared; each shader declares its own from 3 on (stats, sampler, textures).
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<storage, read> shapes: array<Shape>;
@group(0) @binding(2) var<storage, read> containers: array<Container>;

// Coverage (0..1) of the container's clip at p: 1 without a clip, else the rounded rectangle.
fn clip_cover(p: vec2f, c: Container) -> f32 {
    if c.clip_info.y < 0.5 {
        return 1.0;
    }
    let half = 0.5 * (c.clip.zw - c.clip.xy);
    let q = abs(p - 0.5 * (c.clip.xy + c.clip.zw)) - (half - vec2f(c.clip_info.x));
    let d = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - c.clip_info.x;
    return clamp(0.5 - d, 0.0, 1.0);
}

// ---------------------------------------------------------------- distance fields

// Rounded box distance and outward normal. Corners are superellipses with exponent `n`
// (2 = circular, ~2.8 = Apple's continuous corner); `r` is the corner's extent along each edge.
// The superellipse value is divided by its gradient length, which keeps it a true distance near
// the edge. Inside the straight part the normal is softened across the diagonal (`soft` px) so
// the bevel has no crease at the corners. (From axion-liquid, see NOTICE.)
fn sdg_rrect(p: vec2f, half: vec2f, r: f32, n: f32, soft: f32) -> vec3f {
    let sg = select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
    let w = abs(p) - (half - vec2f(r));
    let g = max(w.x, w.y);
    if g > 0.0 {
        let q = max(w, vec2f(1e-7));
        if n <= 2.001 {
            let l = length(q);
            return vec3f(l - r, sg * q / l);
        }
        let l = pow(pow(q.x, n) + pow(q.y, n), 1.0 / n);
        let grad = pow(q / l, vec2f(n - 1.0));
        let gl = length(grad);
        return vec3f((l - r) / gl, sg * grad / gl);
    }
    let e = exp((w - vec2f(g)) / max(soft, 1e-3));
    return vec3f(g - r, sg * normalize(e));
}

// Signed distance and outward normal of the segment-bounded triangle a, b, c.
fn sdg_triangle(p: vec2f, a: vec2f, b: vec2f, c: vec2f) -> vec3f {
    var best = 1e9;
    var closest = a;
    let verts = array<vec2f, 3>(a, b, c);
    var inside = true;
    let orient = sign((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x));
    for (var i = 0u; i < 3u; i++) {
        let e0 = verts[i];
        let e1 = verts[(i + 1u) % 3u];
        let e = e1 - e0;
        let t = clamp(dot(p - e0, e) / max(dot(e, e), 1e-6), 0.0, 1.0);
        let q = e0 + e * t;
        let d = length(p - q);
        if d < best {
            best = d;
            closest = q;
        }
        if orient * (e.x * (p.y - e0.y) - e.y * (p.x - e0.x)) < 0.0 {
            inside = false;
        }
    }
    let v = p - closest;
    let l = max(length(v), 1e-5);
    if inside {
        return vec3f(-best, -v / l);
    }
    return vec3f(best, v / l);
}

// A popover's arrow: the inner triangle rounded by the tip radius.
fn sdg_arrow(p: vec2f, s: Shape) -> vec3f {
    let apex = s.arrow.xy;
    let depth = s.arrow.w;
    let half = s.arrow.z * abs(depth);
    let base = apex.y + depth;
    let t = sdg_triangle(p, apex, vec2f(apex.x - half, base), vec2f(apex.x + half, base));
    return vec3f(t.x - s.misc.z, t.yz);
}

fn sdg_shape(p: vec2f, s: Shape) -> vec3f {
    let soft = max(s.misc.y * 0.35, 1.0);
    // The frost variant (misc.x = 2) has square left corners.
    let radius = select(s.corner.x, 0.0, s.misc.x > 1.5 && p.x < s.center_half.x);
    let body = sdg_rrect(p - s.center_half.xy, s.center_half.zw, radius, s.corner.y, soft);
    if s.arrow.w == 0.0 {
        return body;
    }
    // The arrow is part of the outline: a smooth union whose fillet joins it to the edge.
    let tip = sdg_arrow(p, s);
    let w = smin_w(body.x, tip.x, s.misc.w);
    let g = mix(body.yz, tip.yz, w.y);
    return vec3f(w.x, g / max(length(g), 1e-4));
}

// The frost variant's blur share at p: 1 at the member's top edge, 0 at its bottom edge.
fn frost_ramp(p: vec2f, s: Shape) -> f32 {
    let t = clamp((p.y - (s.center_half.y - s.center_half.w)) / max(2.0 * s.center_half.w, 1.0), 0.0, 1.0);
    return 1.0 - smoothstep(0.4, 1.0, t);
}

// Cubic smooth minimum (Inigo Quilez): the blended distance and how much of `b` to carry along.
// No kink where the blend starts, so a neck between two merging drops thins into a rounded waist.
fn smin_w(a: f32, b: f32, k: f32) -> vec2f {
    if k <= 0.0 {
        return vec2f(min(a, b), select(1.0, 0.0, a < b));
    }
    let kc = k * 1.5;
    let h = max(kc - abs(a - b), 0.0) / kc;
    let n = 0.5 * h * h * h;
    return vec2f(min(a, b) - n * kc / 3.0, select(1.0 - n, n, a < b));
}

struct Field {
    dg: vec3f,    // distance (field units) and gradient
    size: f32,    // size mix, blended
    lensing: f32, // lensing, blended
    tint: vec4f,  // tint, blended
    clear: f32,   // clear variant share
    half: f32,    // shorter half side (px), blended
    lens: f32,    // thumb lens share
    center: vec2f, // member centre (px), blended
    halves: vec2f, // member half size (px), blended
};

fn field(p: vec2f, c: Container) -> Field {
    let first = shapes[c.info.x];
    var f: Field;
    f.dg = sdg_shape(p, first);
    f.size = first.corner.z;
    f.lensing = first.corner.w;
    f.tint = first.tint;
    f.clear = first.misc.x;
    f.half = first.misc.y;
    f.lens = first.lens.x;
    f.center = first.center_half.xy;
    f.halves = first.center_half.zw;
    for (var i = 1u; i < c.info.y; i++) {
        let s = shapes[c.info.x + i];
        let b = sdg_shape(p, s);
        let w = smin_w(f.dg.x, b.x, c.geo.x);
        f.dg = vec3f(w.x, mix(f.dg.yz, b.yz, w.y));
        f.size = mix(f.size, s.corner.z, w.y);
        f.lensing = mix(f.lensing, s.corner.w, w.y);
        f.tint = mix(f.tint, s.tint, w.y);
        f.clear = mix(f.clear, s.misc.x, w.y);
        f.half = mix(f.half, s.misc.y, w.y);
        f.lens = mix(f.lens, s.lens.x, w.y);
        f.center = mix(f.center, s.center_half.xy, w.y);
        f.halves = mix(f.halves, s.center_half.zw, w.y);
    }
    return f;
}

// The member `p` lies deep inside (at least `margin` px past its straight edges and clear of its
// corners, then grown by `grow` px), or -1. There the container's surface is flat glass and the
// field is not needed.
fn deep_member(p: vec2f, c: Container, margin: f32, grow: f32) -> i32 {
    for (var i = 0u; i < c.info.y; i++) {
        let s = shapes[c.info.x + i];
        // A thumb lens has no flat interior: it is evaluated everywhere.
        if s.lens.x > 0.5 {
            continue;
        }
        let inner = s.center_half.zw - vec2f(max(s.corner.x, margin) - grow);
        if all(abs(p - s.center_half.xy) < inner) {
            return i32(c.info.x + i);
        }
    }
    return -1;
}

// Distance only (shadows): the same union without the attributes.
fn field_distance(p: vec2f, c: Container) -> f32 {
    var d = sdg_shape(p, shapes[c.info.x]);
    for (var i = 1u; i < c.info.y; i++) {
        let b = sdg_shape(p, shapes[c.info.x + i]);
        let w = smin_w(d.x, b.x, c.geo.x);
        d = vec3f(w.x, mix(d.yz, b.yz, w.y));
    }
    // Where fused shapes' normals oppose (the saddle of a neck) the gradient vanishes.
    return d.x / max(length(d.yz), 0.4);
}

// ---------------------------------------------------------------- maths

fn erf_approx(x: f32) -> f32 {
    let c = clamp(x, -4.0, 4.0);
    return tanh(c * (1.1283792 + 0.1003 * c * c));
}

// Fraction of a Gaussian-blurred half-plane that lies outside at signed distance x.
fn phi(x: f32, sigma: f32) -> f32 {
    return 0.5 + 0.5 * erf_approx(x / (max(sigma, 1e-3) * 1.4142135));
}

fn luminance(c: vec3f) -> f32 {
    return dot(c, vec3f(0.2126, 0.7152, 0.0722));
}

fn oklab(c: vec3f) -> vec3f {
    let lms = pow(max(vec3f(
        dot(c, vec3f(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(c, vec3f(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(c, vec3f(0.0883024619, 0.2817188376, 0.6299787005)),
    ), vec3f(0.0)), vec3f(1.0 / 3.0));
    return vec3f(
        dot(lms, vec3f(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(lms, vec3f(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(lms, vec3f(0.0259040371, 0.7827717662, -0.8086757660)),
    );
}

fn oklab_to_linear(lab: vec3f) -> vec3f {
    let l = lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z;
    let m = lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z;
    let s = lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z;
    let lms = vec3f(l * l * l, m * m * m, s * s * s);
    return vec3f(
        dot(lms, vec3f(4.0767416621, -3.3077115913, 0.2309699292)),
        dot(lms, vec3f(-1.2684380046, 2.6097574011, -0.3413193965)),
        dot(lms, vec3f(-0.0041960863, -0.7034186147, 1.7076147010)),
    );
}
