// Luma probe (plan §4.2 step 5): one workgroup per container samples an 8 x 8 grid of the
// half-resolution blurred backdrop (OKLab) under the container's members and reduces it to the mean OKLab
// lightness and its variance. The shadow pass reads the result directly; small glass reads it
// back on the CPU for its light/dark flip (with hysteresis).

@group(0) @binding(3) var<storage, read_write> stats: array<vec4f>;
@group(0) @binding(4) var samp: sampler;
@group(0) @binding(5) var probe_src: texture_2d<f32>;

var<workgroup> sums: array<vec2f, 64>;

@compute @workgroup_size(64)
fn cs_luma(@builtin(workgroup_id) wg: vec3u, @builtin(local_invocation_index) li: u32) {
    let c = containers[wg.x];
    let cell = vec2f(f32(li % 8u), f32(li / 8u)) + vec2f(0.5);
    let px = mix(c.probe.xy, c.probe.zw, cell / 8.0);
    let local = clamp((px - globals.frame.zw) * globals.blur.y, vec2f(0.5), globals.valid.zw - vec2f(0.5));
    let dims = vec2f(textureDimensions(probe_src));
    // The final blur holds OKLab: its first channel is the lightness.
    let l = textureSampleLevel(probe_src, samp, local / dims, 0.0).x;
    sums[li] = vec2f(l, l * l);
    workgroupBarrier();
    for (var stride = 32u; stride > 0u; stride = stride >> 1u) {
        if li < stride {
            sums[li] = sums[li] + sums[li + stride];
        }
        workgroupBarrier();
    }
    if li == 0u {
        let mean = sums[0].x / 64.0;
        let variance = max(sums[0].y / 64.0 - mean * mean, 0.0);
        stats[wg.x] = vec4f(mean, variance, 0.0, 0.0);
    }
}
