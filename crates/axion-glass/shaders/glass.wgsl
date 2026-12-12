// Liquid Glass composite: one instanced quad per container. The container's members are
// smooth-unioned into one distance field; per pixel, in order (plan §4.2 step 4):
//   refraction (sharp backdrop in the edge band, blurred toward the interior)
//   -> desaturate -> mix to the neutral floor -> tint (prominence)
//   -> rim / specular (fixed key light) -> press glow -> contrast border -> lensing ramp
//   outside the shape: the Golden Gate dark hairline.
// Colour work happens in OKLab (the blur is stored as OKLab). Output is premultiplied.
//
// The flat interior of each member (past the edge band) depends only on the blurred backdrop, so
// `fs_interior` computes it once at half resolution and the composite just fetches it there.

@group(0) @binding(4) var samp: sampler;
@group(0) @binding(5) var sharp: texture_2d<f32>;
@group(0) @binding(6) var blurred: texture_2d<f32>;
@group(0) @binding(7) var interior: texture_2d<f32>;

// Snell refraction through the squircle bevel h(t) = (1 - (1 - t)^n)^(1/n), with the index of
// refraction and n from `globals.lens`.
// Tinted glass: the tint's lightness follows the glass's own lightness around this value.
const TINT_FOLLOW_AT: f32 = 0.8;
const TINT_FOLLOW: f32 = 0.2;
// The fast interior starts this far (px) past the widest edge band.
const DEEP_MARGIN: f32 = 2.0;
// The most the lightness reveal (see `material`) may darken / lighten the glass at its edge.
const REVEAL_DARKEN_MAX: f32 = 0.006;
const REVEAL_LIGHTEN_MAX: f32 = 0.012;

struct Varyings {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) container: u32,
};

@vertex
fn vs_glass(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Varyings {
    let b = containers[ii].quad;
    let corner = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let px = mix(b.xy, b.zw, corner);
    var out: Varyings;
    out.pos = vec4f(px.x / globals.frame.x * 2.0 - 1.0, 1.0 - px.y / globals.frame.y * 2.0, 0.0, 1.0);
    out.container = ii;
    return out;
}

// The same quads, drawn into the half-resolution interior texture (viewport = its valid part).
@vertex
fn vs_interior(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Varyings {
    let b = containers[ii].quad;
    let corner = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let half_px = (mix(b.xy, b.zw, corner) - globals.frame.zw) * globals.blur.x;
    let ndc = half_px / globals.valid.zw;
    var out: Varyings;
    out.pos = vec4f(ndc.x * 2.0 - 1.0, 1.0 - ndc.y * 2.0, 0.0, 1.0);
    out.container = ii;
    return out;
}

fn bevel_slope(t: f32) -> f32 {
    let n = globals.lens.y;
    let u = max(1.0 - t, 1e-5);
    return pow(u, n - 1.0) * pow(max(1.0 - pow(u, n), 1e-5), 1.0 / n - 1.0);
}

// Lateral travel (in units of glass thickness) of a vertical ray through a surface tilted by
// atan(slope). atan rather than asin(slope / sqrt(1 + slope²)): the ratio rounds above 1 at the
// very edge and made asin NaN.
fn refract_offset(slope: f32, eta: f32) -> f32 {
    let theta = atan(slope);
    return tan(theta - asin(clamp(sin(theta) / eta, -1.0, 1.0)));
}

// The sharp backdrop at frame position q (px), clamped to the captured region. Linear RGB.
fn sharp_at(q: vec2f) -> vec3f {
    let local = clamp(q - globals.frame.zw, vec2f(0.5), globals.valid.xy - vec2f(0.5));
    return textureSampleLevel(sharp, samp, local / globals.tex.xy, 0.0).rgb;
}

// The blurred backdrop at q, in OKLab.
fn frost_at(q: vec2f) -> vec3f {
    let local = clamp((q - globals.frame.zw) * globals.blur.x, vec2f(0.5), globals.valid.zw - vec2f(0.5));
    return textureSampleLevel(blurred, samp, local / globals.tex.zw, 0.0).rgb;
}

fn coverage(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

// The rim line (`rim_w` px wide just inside the edge: flat across its width, then a quick
// falloff), box-filtered over the pixel: the mean over four sub-pixel taps across the pixel
// along the edge normal that lie inside the shape. Sampled only at the pixel's centre, a line about one pixel wide stair-stepped along a
// curved edge (the visible pixels on small round buttons).
fn rim_line(d: f32, rim_w: f32) -> f32 {
    var sum = 0.0;
    var inside = 0.0;
    for (var i = 0; i < 4; i++) {
        let x = -d + (f32(i) + 0.5) * 0.25 - 0.5;
        if x > 0.0 {
            sum += 1.0 - smoothstep(0.35 * rim_w, rim_w, x);
            inside += 1.0;
        }
    }
    // The pixel's centre may lie just outside while some of it is covered.
    return select(1.0, sum / inside, inside > 0.0);
}

// Large glass keeps this much less of the colour per unit of its extra opacity.
const LARGE_CHROMA_LOSS: f32 = 0.3;
// How much less light glass is pulled toward its white floor over a vivid colour (share).
const LIGHT_VIVID_RELIEF: f32 = 0.35;
// Relative luminance of the dark label colour on light glass (about #1D1D1F).
const INK_LIGHT_LUMA: f32 = 0.012;

// The colour with its chroma scaled down (hue and lightness kept) until it fits sRGB: a vivid
// colour at high lightness fades toward a pastel instead of clipping channel by channel.
fn gamut_fit(lab_in: vec3f) -> vec3f {
    let lab = vec3f(clamp(lab_in.x, 0.0, 1.0), lab_in.yz);
    let eps = 0.002;
    var rgb = oklab_to_linear(lab);
    if all(rgb >= vec3f(-eps)) && all(rgb <= vec3f(1.0 + eps)) {
        return lab;
    }
    var lo = 0.0;
    var hi = 1.0;
    for (var i = 0; i < 6; i++) {
        let mid = 0.5 * (lo + hi);
        rgb = oklab_to_linear(vec3f(lab.x, lab.yz * mid));
        if all(rgb >= vec3f(-eps)) && all(rgb <= vec3f(1.0 + eps)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    return vec3f(lab.x, lab.yz * lo);
}

// Moves the lightness (chroma kept) until the face's luminance meets the contrast ratio against
// its labels: dark labels on light glass need at least `ratio * (ink + 0.05) - 0.05`, white
// labels on dark glass at most `1.05 / ratio - 0.05`.
fn keep_contrast(lab_in: vec3f, face: f32) -> vec3f {
    var lab = lab_in;
    let ratio = max(globals.face_edge.w, 1.0);
    // The limits fade with the flip (`face` between 0 and 1), so the guard never pops.
    let y_min = face * (ratio * (INK_LIGHT_LUMA + 0.05) - 0.05);
    let y_max = mix(1.0, 1.05 / ratio - 0.05, 1.0 - face);
    for (var i = 0; i < 2; i++) {
        // Luminance of the colour as shown (out-of-gamut channels clip).
        let y = max(luminance(clamp(oklab_to_linear(lab), vec3f(0.0), vec3f(1.0))), 1e-4);
        if y < y_min {
            lab.x = min(lab.x * pow(y_min / y, 0.33), 1.0);
        } else if y > y_max {
            lab.x = lab.x * pow(y_max / y, 0.33);
        }
    }
    return lab;
}

// The material (spec §1.2) for a backdrop colour `lab` (OKLab), `crisp` = 1 at the very edge,
// 0 from the end of the edge band inward.
fn material(lab_in: vec3f, crisp: f32, size: f32, tint: vec4f, clear: f32, face: f32) -> vec3f {
    var lab = lab_in;
    if clear > 1.5 {
        // Frost: the plain blurred backdrop.
        return lab;
    }
    if clear < 0.5 {
        // Regular: colour passes through. Lightness mixes toward the face's neutral floor (the
        // tint), chroma is the backdrop's own scaled by the colour transmission, so the hue is
        // exact (no desaturate-to-grey, no blend toward black: darkening lowers OKLab L only).
        // Large glass is more opaque (spec §1.1). In the edge band the lightness of the refracted
        // backdrop shows through more: a luminance-only reveal of the lensing.
        let kept = mix(globals.face_misc.y, globals.face_misc.x, face) * (1.0 - LARGE_CHROMA_LOSS * globals.light.w * size);
        let floor = mix(globals.dark_face, globals.light_face, face);
        let weight = floor.w + (1.0 - floor.w) * globals.light.w * size;
        let under_l = lab.x;
        // Light glass over a vivid colour is pulled less toward white: near white sRGB has no room
        // for chroma, so the colour would fade to a pale grey tint instead of showing.
        let vivid = smoothstep(0.0, 0.15, length(lab.yz) * kept);
        let weight_l = weight * (1.0 - LIGHT_VIVID_RELIEF * vivid * face);
        lab = vec3f(mix(lab.x, floor.x, weight_l), lab.yz * kept + floor.yz * weight);
        // Light glass reveals less (none by default): it reads as one piece up to its rim.
        // The shift is capped: a bright line of content beyond a dark panel's edge lit a band
        // along that edge, and a dark page beyond it dug a dark one just inside the rim (most
        // visible on the unlit bottom edge, where no specular hides it).
        let reveal = mix(globals.blur.w, globals.face_edge.x, face);
        let shift = (under_l - lab.x) * reveal * crisp * weight;
        lab.x += clamp(shift, -REVEAL_DARKEN_MAX, REVEAL_LIGHTEN_MAX);
        // Small light glass (the toolbar's capsules) is lifted toward white, lightness only, as
        // much more as the glass is tinted (the slider): lighter than the grey chrome it lies
        // on, clear glass stays clear. Large glass (menus, popovers) keeps the colour behind.
        lab.x += (1.0 - lab.x) * globals.face_edge.z * floor.w * (1.0 - size) * face;
        // Dark glass: a vivid colour at low lightness turns muddy, so its chroma is compressed
        // there (the hue is untouched).
        let compress = mix(globals.shadow_l.w, 1.0, smoothstep(0.15, 0.6, lab.x));
        lab = vec3f(lab.x, lab.yz * mix(compress, 1.0, face));
    } else {
        // Clear: highly translucent, hue kept but never boosted; dimmed over bright content and
        // lifted a little over dark (Control Center: brighter, hue kept).
        let dim = globals.optics2.w * smoothstep(0.55, 0.9, lab.x);
        lab = vec3f(lab.x + 0.12 * (1.0 - lab.x), lab.yz * 0.8);
        lab = vec3f(lab.x * (1.0 - dim), lab.yz * (1.0 - dim));
    }
    // Tinted glass: the tint's hue, lightness following the glass (never a solid fill).
    let prom = clamp(tint.w, 0.0, 1.0);
    if prom > 0.0 {
        let l = clamp(tint.x + (lab.x - TINT_FOLLOW_AT) * TINT_FOLLOW, 0.2, 0.95);
        lab = mix(lab, vec3f(l, tint.yz), prom);
    }
    // Labels stay readable: if the face's contrast against its label colour fell below the
    // threshold, the lightness moves (never the chroma), then the chroma is fitted into sRGB.
    if clear < 0.5 {
        lab = keep_contrast(lab, face);
    }
    return gamut_fit(lab);
}

// Press glow: light from within at the press point, spreading over the container.
fn glow_at(p: vec2f, c: Container) -> f32 {
    var glow = 0.0;
    for (var i = 0u; i < c.info.y; i++) {
        let s = shapes[c.info.x + i];
        if s.press.z > 0.0 {
            let r = max(s.press.w, 1.0);
            let dp = p - s.press.xy;
            glow += s.press.z * (exp(-dot(dp, dp) / (r * r)) + 0.12);
        }
    }
    return globals.light.z * clamp(glow, 0.0, 1.5);
}

// The flat interior of a member at frame position p, as linear RGB (before the lensing ramp).
fn interior_color(p: vec2f, c: Container, s: Shape) -> vec3f {
    var lab = material(frost_at(p), 0.0, s.corner.z, s.tint, s.misc.x, c.geo.y);
    lab.x += glow_at(p, c) * (1.0 - lab.x);
    return clamp(oklab_to_linear(lab), vec3f(0.0), vec3f(1.0));
}

// Taps across the backdrop span one rim pixel covers: the bevel compresses the backdrop there,
// and a single tap aliased the edges of the content under the lens into thin bright slivers that
// broke off where the rim turns around the capsule's ends.
const LENS_TAPS: i32 = 4;
// The most the rim's colour split may move a pixel's OKLab chroma (a, b) away from the unsplit
// backdrop: a faint spectral edge, never a pink or cyan line along an edge of the content.
const LENS_SPLIT_CHROMA: f32 = 0.012;

// The mean of the sharp backdrop over the segment `span` (px) centred on q. Linear RGB.
fn lens_sample(q: vec2f, span: vec2f) -> vec3f {
    var acc = vec3f(0.0);
    for (var i = 0; i < LENS_TAPS; i++) {
        let k = (f32(i) + 0.5) / f32(LENS_TAPS) - 0.5;
        acc += sharp_at(q + span * k);
    }
    return acc / f32(LENS_TAPS);
}

// The thumb lens (Variant::Lens): no blur and no material. The sharp backdrop is minified about
// the member's centre (the content under the lens looks smaller; outside it nothing changes), the
// rim band bends it further outward through the bevel (filtered over the span each pixel covers)
// with a faint colour split, and a thin specular rim lights the edge facing the key light. The
// body keeps the backdrop's colour (the per-appearance lift aside): only the rim refracts.
fn lens_pixel(p: vec2f, f: Field, d: f32, n: vec2f, contour: f32, lensing: f32, cov: f32, edge_a: f32) -> vec4f {
    let band = max(min(globals.lens2.x, 0.8 * f.half), 1.0);
    let t = clamp(-d / band, 0.0, 1.0);
    let crisp = 1.0 - t * t * (3.0 - 2.0 * t);
    // Zoom out: the lens shows a margin of `minify` times its shorter half side more of the
    // backdrop on every side (iPadOS: the same margin along both axes, so a capsule minifies
    // more across than along).
    let margin = globals.lens.z * f.half * lensing;
    var q = f.center + (p - f.center) * (vec2f(1.0) + margin / max(f.halves, vec2f(1.0)));
    var rgb: vec3f;
    var span = vec2f(0.0);
    if t < 1.0 {
        let eta = globals.lens.x;
        let reach = globals.lens2.y * band * lensing / sqrt(eta * eta - 1.0);
        let off = refract_offset(bevel_slope(t), eta);
        q += n * (reach * off);
        // The displacement's change over one px inward: the backdrop span this px covers.
        let t_in = clamp((-d + 1.0) / band, 0.0, 1.0);
        let step = abs(off - refract_offset(bevel_slope(t_in), eta)) * reach;
        span = n * min(step, band);
        rgb = lens_sample(q, span);
    } else {
        rgb = sharp_at(q);
    }
    var lab = oklab(rgb);
    let disp = globals.lens2.z * crisp * lensing;
    if disp > 0.01 {
        // The split moves only the chroma, and only a little; the lightness stays the backdrop's.
        let split = oklab(vec3f(lens_sample(q + n * disp, span).r, rgb.g, lens_sample(q - n * disp, span).b));
        var dab = split.yz - lab.yz;
        let len = length(dab);
        if len > LENS_SPLIT_CHROMA {
            dab *= LENS_SPLIT_CHROMA / len;
        }
        lab = vec3f(lab.x, lab.yz + dab);
    }
    lab.x += globals.lens2.w * lensing * (1.0 - lab.x);
    // iPadOS' thumb lens is lit along its long sides and shaded at its ends: the rim band
    // darkens where it faces sideways (the content bending into the ends dims toward them, most
    // at the edge), and the thin specular rim lights where it faces up or down.
    let side = n.x * n.x;
    let level = n.y * n.y;
    lab.x *= 1.0 - globals.lens3.x * crisp * side * lensing;
    if t < 1.0 {
        let facing = dot(n, globals.light.xy);
        let rim_w = max(globals.optics2.y, 1.0);
        let rim = rim_line(d, rim_w) * level * mix(1.0, contour, 0.7);
        // The broad specular stays close to the edge: a wide lit patch on the tight curve of a
        // capsule end read as a bright stub.
        let spec = globals.optics2.z * pow(max(facing, 0.0), 3.0) * crisp * crisp * crisp * contour * level;
        let lift = clamp((globals.lens.w * rim + spec) * lensing, 0.0, 1.0);
        // A white rim: lighter, the chroma under it fading with it (never a hue of its own).
        lab = vec3f(lab.x + (1.0 - lab.x) * lift, lab.yz * (1.0 - min(lift, 0.8)));
    }
    rgb = clamp(oklab_to_linear(lab), vec3f(0.0), vec3f(1.0));
    if lensing < 1.0 {
        rgb = mix(sharp_at(p), rgb, lensing);
    }
    return vec4f(rgb * cov, cov + edge_a * (1.0 - cov));
}

@fragment
fn fs_interior(v: Varyings) -> @location(0) vec4f {
    // Back from the half-resolution texel to frame px.
    let p = v.pos.xy / globals.blur.x + globals.frame.zw;
    let c = containers[v.container];
    // A little wider than the composite's fast region, so its bilinear taps all land here.
    let deep = deep_member(p, c, max(globals.optics.x, globals.optics.y) + DEEP_MARGIN, 3.0 / globals.blur.x);
    if deep < 0 {
        discard;
    }
    return vec4f(interior_color(p, c, shapes[u32(deep)]), 1.0);
}

@fragment
fn fs_glass(v: Varyings) -> @location(0) vec4f {
    let c = containers[v.container];
    let cover = clip_cover(v.pos.xy, c);
    if cover <= 0.0 {
        discard;
    }
    return glass_pixel(v) * cover;
}

fn glass_pixel(v: Varyings) -> vec4f {
    let p = v.pos.xy;
    let c = containers[v.container];
    let face = c.geo.y;

    // Deep inside one member (past the band and its corners) the glass is the precomputed
    // half-resolution interior: most of a large panel's pixels.
    var deep = -1;
    if globals.blur.z > 0.5 {
        deep = deep_member(p, c, max(globals.optics.x, globals.optics.y) + DEEP_MARGIN, 0.0);
    }
    if deep >= 0 {
        let local = clamp((p - globals.frame.zw) * globals.blur.x, vec2f(0.5), globals.valid.zw - vec2f(0.5));
        var rgb = textureSampleLevel(interior, samp, local / globals.tex.zw, 0.0).rgb;
        var lensing = clamp(shapes[u32(deep)].corner.w, 0.0, 1.0);
        if shapes[u32(deep)].misc.x > 1.5 {
            lensing *= frost_ramp(p, shapes[u32(deep)]);
        }
        if lensing < 1.0 {
            rgb = mix(sharp_at(p), rgb, lensing);
        }
        return vec4f(rgb, 1.0);
    }

    let f = field(p, c);
    let glen = length(f.dg.yz);
    let d = f.dg.x / max(glen, 0.4);
    let n = f.dg.yz / max(glen, 1e-3);
    // Where the normal is ill-defined (the saddle of a neck) light fades instead of flashing.
    let contour = smoothstep(0.08, 0.45, glen);
    let cov = coverage(d);
    let lensing = clamp(f.lensing, 0.0, 1.0);

    // Outside: Golden Gate's dark hairline just beyond the edge.
    var edge_a = 0.0;
    if cov < 1.0 {
        let w = max(globals.edge.z, 1.0);
        let ring = clamp(coverage(d - w) - cov, 0.0, 1.0);
        edge_a = mix(globals.edge.y, globals.edge.x, face) * ring * lensing * (1.0 - f.clear * 0.5);
        if f.lens > 0.5 {
            // The thumb lens has its own, darker and wider hairline.
            let lens_ring = clamp(coverage(d - max(globals.lens3.z, 1.0)) - cov, 0.0, 1.0);
            edge_a = globals.lens3.y * lens_ring * lensing;
        }
    }
    if cov <= 0.0 {
        return vec4f(0.0, 0.0, 0.0, edge_a);
    }
    if f.lens > 0.5 {
        return lens_pixel(p, f, d, n, contour, lensing, cov, edge_a);
    }
    if f.clear > 1.5 {
        // Frost: the blurred backdrop fading to the sharp one toward the bottom; no edge, rim
        // or refraction.
        let t = clamp((p.y - (f.center.y - f.halves.y)) / max(2.0 * f.halves.y, 1.0), 0.0, 1.0);
        let k = lensing * (1.0 - smoothstep(0.4, 1.0, t));
        let rgb = mix(sharp_at(p), clamp(oklab_to_linear(frost_at(p)), vec3f(0.0), vec3f(1.0)), k);
        return vec4f(rgb * cov, cov);
    }

    // Refraction: the edge band bends the backdrop beyond the edge into the rim (spec §1.2: the
    // wallpaper is lensed into the rim band); the centre stays calm. The band bends the *blurred*
    // backdrop, so the glass is frosted the same all the way to the rim: one material, no sharper
    // or lighter ring. `crisp` eases out to the band's end with zero slope (no Mach band there).
    let band = max(min(mix(globals.optics.x, globals.optics.y, f.size), 0.6 * f.half), 1.0);
    let t = clamp(-d / band, 0.0, 1.0);
    let crisp = 1.0 - t * t * (3.0 - 2.0 * t);
    var col: vec3f;
    if t < 1.0 {
        // refract_offset at the very edge (slope -> infinity) is sqrt(eta² - 1): normalised, so
        // the outer edge moves by exactly `refraction` x band.
        let eta = globals.lens.x;
        let reach = globals.optics.z * band * lensing / sqrt(eta * eta - 1.0);
        let q = p + n * (reach * refract_offset(bevel_slope(t), eta));
        let disp = globals.optics2.x * crisp * lensing;
        if disp > 0.01 {
            // Dispersion splits the blurred backdrop's channels, never the sharp one.
            let r = oklab_to_linear(frost_at(q + n * disp)).r;
            let b = oklab_to_linear(frost_at(q - n * disp)).b;
            col = frost_at(q);
            col = oklab(vec3f(r, oklab_to_linear(col).g, b));
        } else {
            col = frost_at(q);
        }
        // Optional edge clarity (`glass.edge_clarity`, default 0): some of the sharp backdrop.
        if globals.optics.w > 0.0 {
            col = mix(col, oklab(sharp_at(q)), globals.optics.w * crisp);
        }
    } else {
        col = frost_at(p);
    }
    var lab = material(col, crisp, f.size, f.tint, f.clear, face);

    // Rim and specular: a crisp ~1 pt line inside the edge, brightest facing the key light,
    // weaker on the opposite side; a broad soft specular across the lit band.
    if t < 1.0 {
        let facing = dot(n, globals.light.xy);
        // One continuous weight all round: a faint rim on every edge, stronger toward the key
        // light. The unlit half has no extra term of its own: one that peaked at the bottom
        // centre drew a band there, stronger than the rim at the corners either side of it.
        let dir = 0.3 + 0.7 * pow(max(facing, 0.0), 2.0);
        let rim_w = max(globals.optics2.y, 1.0);
        // A crisp line about `rim_w` wide, filtered over the pixel (`rim_line`).
        let rim = rim_line(d, rim_w) * dir * mix(1.0, contour, 0.7);
        let rim_lift = mix(globals.face_misc.w, globals.face_misc.z, face) * rim;
        let spec = mix(globals.optics2.z, globals.face_edge.y, face) * pow(max(facing, 0.0), 3.0) * crisp * crisp * contour;
        let lift = clamp(rim_lift + spec, 0.0, 1.0);
        lab = vec3f(lab.x + (1.0 - lab.x) * lift, lab.yz * (1.0 - min(lift * 2.0, 0.8)));
    }

    lab.x += glow_at(p, c) * (1.0 - lab.x);

    // Increase Contrast / Show Borders: a contrasting line just inside the edge.
    if globals.edge.w > 0.0 && t < 1.0 {
        let border = 1.0 - smoothstep(globals.edge.w - 0.5, globals.edge.w + 0.5, -d);
        lab = mix(lab, vec3f(select(0.92, 0.15, face > 0.5), 0.0, 0.0), border * 0.75);
    }

    var rgb = clamp(oklab_to_linear(lab), vec3f(0.0), vec3f(1.0));
    // Fade in/out ramps the lensing and material, not the opacity: at 0 the glass is exactly the
    // untouched backdrop.
    if lensing < 1.0 {
        rgb = mix(sharp_at(p), rgb, lensing);
    }
    return vec4f(rgb * cov, cov + edge_a * (1.0 - cov));
}
