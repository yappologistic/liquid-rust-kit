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
fn corner(i: u32) -> vec2f {
    return vec2f(f32(i & 1u), f32(i >> 1u));
}
fn cov(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

// Distance (x) and gradient (yz) of a rounded rectangle with continuous corners.
// Corners are superellipse arcs that start earlier than a circle of the same radius
// but pass through the same point on the diagonal. The exponent falls back to 2, a
// true circle, when there is no room to start earlier.
fn sd_rrect(p: vec2f, half: vec2f, radii: vec4f) -> vec3f {
    let s = select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
    let r2 = select(radii.xw, radii.yz, p.x >= 0.0);
    let m = min(half.x, half.y);
    let r = min(select(r2.x, r2.y, p.y >= 0.0), m);
    let a = abs(p);
    if r < 0.01 {
        let q = a - half;
        if q.x > 0.0 && q.y > 0.0 {
            let l = length(q);
            return vec3f(l, s * q / l);
        }
        return select(vec3f(q.y, 0.0, s.y), vec3f(q.x, s.x, 0.0), q.x > q.y);
    }
    let big = min(r * 1.28, m);
    let q = a - half + big;
    if q.x > 0.0 && q.y > 0.0 {
        let n = -1.0 / log2(1.0 - 0.29289 * r / big);
        let mx = max(q.x, q.y);
        let u = q / mx;
        let l = mx * pow(pow(u.x, n) + pow(u.y, n), 1.0 / n);
        let gr = pow(q / l, vec2f(n - 1.0));
        let len = max(length(gr), 0.001);
        return vec3f((l - big) / len, s * gr / len);
    }
    return select(vec3f(q.y - big, 0.0, s.y), vec3f(q.x - big, s.x, 0.0), q.x > q.y);
}

fn clip_cov(p: vec2f, clip: vec4f, radius: f32) -> f32 {
    let half = (clip.zw - clip.xy) * 0.5;
    let c = (clip.zw + clip.xy) * 0.5;
    if radius <= 0.0 {
        let q = half - abs(p - c) + 0.5;
        return clamp(q.x, 0.0, 1.0) * clamp(q.y, 0.0, 1.0);
    }
    return cov(sd_rrect(p - c, half, vec4f(radius)).x);
}
fn noise(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(0.06711056, 0.00583715)))) - 0.5;
}
