// Analytic soft shadow under each container (plan §4.2 step 3): erf of the container's distance
// field, no blur pass. It grows a little over busy (high-variance) backdrops and fades over plain
// light ones, from the luma probe's statistics. Drawn before the glass composite.

@group(0) @binding(3) var<storage, read> stats: array<vec4f>;

struct Varyings {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) container: u32,
};

// 24 vertices per container: four quads around the part a single member covers completely
// (where the glass hides the shadow anyway), so that interior is never rasterised. Containers
// with several members draw the whole quad (their union has no simple covered core).
@vertex
fn vs_shadow(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> Varyings {
    let c = containers[ii];
    let outer = c.shadow;
    var hole = vec4f(0.0);
    if c.info.y == 1u {
        let s = shapes[c.info.x];
        let inset = s.center_half.zw - vec2f(max(s.corner.x, 1.0));
        if all(inset > vec2f(0.0)) {
            hole = vec4f(s.center_half.xy - inset, s.center_half.xy + inset);
        }
    }
    let quad = vi / 6u;
    var r = outer;
    let has_hole = hole.z > hole.x;
    if has_hole {
        switch quad {
            case 0u: { r = vec4f(outer.xy, outer.z, hole.y); }
            case 1u: { r = vec4f(outer.x, hole.w, outer.zw); }
            case 2u: { r = vec4f(outer.x, hole.y, hole.x, hole.w); }
            default: { r = vec4f(hole.z, hole.y, outer.z, hole.w); }
        }
    } else if quad > 0u {
        r = vec4f(0.0);
    }
    // Two triangles: (0,0) (1,0) (0,1) / (0,1) (1,0) (1,1).
    let k = vi % 6u;
    let corners = array<vec2f, 6>(vec2f(0.0, 0.0), vec2f(1.0, 0.0), vec2f(0.0, 1.0), vec2f(0.0, 1.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0));
    let px = mix(r.xy, r.zw, corners[k]);
    var out: Varyings;
    out.pos = vec4f(px.x / globals.frame.x * 2.0 - 1.0, 1.0 - px.y / globals.frame.y * 2.0, 0.0, 1.0);
    out.container = ii;
    return out;
}

@fragment
fn fs_shadow(v: Varyings) -> @location(0) vec4f {
    let c = containers[v.container];
    let cover = clip_cover(v.pos.xy, c);
    if cover <= 0.0 {
        discard;
    }
    let size = c.geo.z;
    let offset_y = mix(globals.shadow_s.x, globals.shadow_l.x, size);
    let sigma = mix(globals.shadow_s.y, globals.shadow_l.y, size);
    let opacity = mix(globals.shadow_s.z, globals.shadow_l.z, size);
    if opacity <= 0.0 || shapes[c.info.x].misc.x > 1.5 {
        return vec4f(0.0);
    }
    // Under the glass the shadow is hidden (the glass samples the backdrop captured before it).
    if deep_member(v.pos.xy, c, 1.0, 0.0) >= 0 {
        discard;
    }
    let d = field_distance(v.pos.xy - vec2f(0.0, offset_y), c);
    // Contact darkening equals `opacity` at the (offset) edge and falls off like a blurred edge.
    var a = opacity * min(1.0, 2.0 * (1.0 - phi(d, sigma)));
    let s = stats[v.container];
    let busy = smoothstep(0.02, 0.12, sqrt(max(s.y, 0.0)));
    let plain_light = smoothstep(0.85, 0.98, s.x) * (1.0 - busy);
    a *= (1.0 + globals.shadow_s.w * busy) * (1.0 - 0.3 * plain_light) * c.geo.w;
    return vec4f(0.0, 0.0, 0.0, clamp(a, 0.0, 1.0) * cover);
}
