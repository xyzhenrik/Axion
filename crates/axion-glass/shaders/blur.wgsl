// Blur pyramid (plan §4.2 step 2): dual-Kawase filter (Bjørge, SIGGRAPH 2015). Each down pass
// halves the resolution, each up pass doubles it; the chain goes down to 1/2^n and back up to
// 1/2 (that last step stores OKLab). All sampling is clamped to the valid part of the source (textures are reused and may be
// larger than the captured region), so the region's edge repeats instead of reading stale texels.

struct Pass {
    src_origin: vec2f, // where the region starts in the source (texels): the frame or a copy
    src_valid: vec2f,  // valid size of the source region (texels)
    offset: f32,       // tap distance (source texels)
    pad: f32,
    pad2: vec2f,
};

@group(0) @binding(0) var<uniform> pass_: Pass;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var src: texture_2d<f32>;

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let xy = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(xy * 2.0 - 1.0, 0.0, 1.0);
}

fn tap(c: vec2f) -> vec3f {
    let dims = vec2f(textureDimensions(src));
    let q = clamp(c, vec2f(0.5), pass_.src_valid - vec2f(0.5)) + pass_.src_origin;
    return textureSampleLevel(src, samp, q / dims, 0.0).rgb;
}

// Target texel centre `pos` (half-resolution of the source): 4 x centre + 4 diagonal taps.
fn down(pos: vec4f) -> vec3f {
    let c = pos.xy * 2.0;
    let o = pass_.offset;
    var sum = tap(c) * 4.0;
    sum += tap(c + vec2f(-o, -o));
    sum += tap(c + vec2f(o, -o));
    sum += tap(c + vec2f(-o, o));
    sum += tap(c + vec2f(o, o));
    return sum / 8.0;
}

@fragment
fn fs_down(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return vec4f(down(pos), 1.0);
}

@fragment
fn fs_down_lab(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return vec4f(oklab(down(pos)), 1.0);
}

// Target texel centre `pos` (double the source's resolution): a tent of 8 taps.
fn up(pos: vec4f) -> vec3f {
    let c = pos.xy * 0.5;
    let o = pass_.offset;
    var sum = tap(c + vec2f(-2.0 * o, 0.0));
    sum += tap(c + vec2f(2.0 * o, 0.0));
    sum += tap(c + vec2f(0.0, -2.0 * o));
    sum += tap(c + vec2f(0.0, 2.0 * o));
    sum += tap(c + vec2f(-o, -o)) * 2.0;
    sum += tap(c + vec2f(o, -o)) * 2.0;
    sum += tap(c + vec2f(-o, o)) * 2.0;
    sum += tap(c + vec2f(o, o)) * 2.0;
    return sum / 12.0;
}

@fragment
fn fs_up(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return vec4f(up(pos), 1.0);
}

// The final step stores OKLab: the composite then works in OKLab without converting the
// (quarter-size) blur per output pixel.
@fragment
fn fs_up_lab(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return vec4f(oklab(up(pos)), 1.0);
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
