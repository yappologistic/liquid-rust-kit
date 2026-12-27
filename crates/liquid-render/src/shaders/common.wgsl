struct Globals {
    size: vec2f,
    atlas: vec2f,
    scale: f32,
    base: f32, // first level of the pyramid
    pyramid: vec2f,
}
@group(0) @binding(0) var<uniform> g: Globals;

fn to_clip(p: vec2f) -> vec4f {
    return vec4f(p.x / g.size.x * 2.0 - 1.0, 1.0 - p.y / g.size.y * 2.0, 0.0, 1.0);
}
struct Shape {
    c: vec4f, // centre, half size
    r: vec4f, // radii; for a clip, its radius and how many there are
}
// A negative radius says where in `shapes` to find several rounded clips.
fn clip_cov(p: vec2f, clip: vec4f, radius: f32) -> f32 {
    let half = (clip.zw - clip.xy) * 0.5;
    let c = (clip.zw + clip.xy) * 0.5;
    if radius > 0.0 {
        return cov(sd_rrect(p - c, half, vec4f(radius)).x);
    }
    let q = half - abs(p - c) + 0.5;
    let sharp = clamp(q.x, 0.0, 1.0) * clamp(q.y, 0.0, 1.0);
    if radius == 0.0 || sharp == 0.0 {
        return sharp;
    }
    let first = u32(-radius) - 1u;
    var d = -1.0;
    for (var i = 0u; i < u32(shapes[first].r.y); i++) {
        let s = shapes[first + i];
        d = max(d, sd_rrect(p - s.c.xy, s.c.zw, vec4f(s.r.x)).x);
    }
    return sharp * cov(d);
}
