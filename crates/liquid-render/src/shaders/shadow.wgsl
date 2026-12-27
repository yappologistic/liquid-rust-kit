// The shadow that a window casts from within a transparent border.
struct Window {
    size: vec2f,
    margin: f32,
    radius: f32,
    scale: f32,
    strength: f32,
    pad: vec2f,
}
@group(0) @binding(0) var<uniform> w: Window;

struct V {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
}
// Four strips around the content, wide enough for what its round corners leave out.
@vertex fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) side: u32) -> V {
    let wide = ceil(w.margin + 0.3 * w.radius) + 1.0;
    var r = vec4f(0.0, 0.0, w.size.x, wide);
    switch side {
        case 0u: {}
        case 1u: { r.y = w.size.y - wide; }
        case 2u: { r = vec4f(0.0, wide, wide, w.size.y - 2.0 * wide); }
        default: { r = vec4f(w.size.x - wide, wide, wide, w.size.y - 2.0 * wide); }
    }
    let p = r.xy + r.zw * corner(array(0u, 1u, 2u, 2u, 1u, 3u)[i]);
    return V(vec4f(p.x / w.size.x * 2.0 - 1.0, 1.0 - p.y / w.size.y * 2.0, 0.0, 1.0), p);
}

// About what a Gaussian blur makes of the distance from an edge.
fn soft(d: f32, sigma: f32) -> f32 {
    return 1.0 / (1.0 + exp(1.7 * d / sigma));
}
@fragment fn fs(in: V) -> @location(0) vec4f {
    let half = w.size * 0.5;
    let own = half - w.margin;
    let q = in.p - half;
    let outside = 1.0 - cov(sd_rrect(q, own, vec4f(w.radius)).x);
    if outside < 0.002 {
        return vec4f(0.0);
    }
    let k = w.scale;
    // A wide one for height, and a small one that sets the edge off from what is behind it.
    // Blurring makes corners rounder.
    let wide = sd_rrect(q - vec2f(0.0, 5.0 * k), own, vec4f(w.radius + 6.0 * k)).x;
    let small = sd_rrect(q - vec2f(0.0, 1.0 * k), own, vec4f(w.radius)).x;
    let a = 0.34 * soft(wide, 11.0 * k) + 0.16 * soft(small, 2.5 * k);
    // Nothing may be left where the window ends.
    let e = min(min(in.p.x, in.p.y), min(w.size.x - in.p.x, w.size.y - in.p.y));
    let end = smoothstep(0.0, 0.4 * w.margin, e);
    return vec4f(0.0, 0.0, 0.0, max(a * end * w.strength * outside + noise(in.p) / 255.0 * end, 0.0));
}
