struct Paint {
    geo: vec4f,
    info: vec4f, // kind, count, start angle
    offsets: array<vec4f, 2>,
    colors: array<vec4f, 8>,
}
@group(0) @binding(1) var<storage, read> paints: array<Paint>;
@group(0) @binding(2) var atlas_mask: texture_2d<f32>;
@group(0) @binding(3) var atlas_color: texture_2d<f32>;
@group(0) @binding(4) var samp: sampler;
@group(0) @binding(5) var<storage, read> shapes: array<Shape>;
@group(1) @binding(0) var image: texture_2d<f32>;

struct In {
    @location(0) bounds: vec4f,
    @location(1) shape: vec4f,
    @location(2) radii: vec4f,
    @location(3) color: vec4f,
    @location(4) params: vec4f,
    @location(5) uv: vec4f,
    @location(6) clip: vec4f,
    @location(7) misc: vec4f, // kind, clip radius, opacity, paint
}
struct V {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) uv: vec2f,
    @location(2) @interpolate(flat) shape: vec4f,
    @location(3) @interpolate(flat) radii: vec4f,
    @location(4) @interpolate(flat) color: vec4f,
    @location(5) @interpolate(flat) params: vec4f,
    @location(6) @interpolate(flat) clip: vec4f,
    @location(7) @interpolate(flat) misc: vec4f,
}

@vertex fn vs(@builtin(vertex_index) i: u32, in: In) -> V {
    let c = corner(i);
    var o: V;
    let p = in.bounds.xy + in.bounds.zw * c;
    // What is clipped away need not reach the fragment shader.
    o.p = clamp(p, in.clip.xy, in.clip.zw);
    o.pos = to_clip(o.p);
    o.uv = in.uv.xy + in.uv.zw * select((o.p - in.bounds.xy) / in.bounds.zw, c, o.p == p);
    o.shape = in.shape;
    o.radii = in.radii;
    o.color = in.color;
    o.params = in.params;
    o.clip = in.clip;
    o.misc = in.misc;
    return o;
}

fn stops(i: i32, t: f32) -> vec4f {
    let n = i32(paints[i].info.y);
    var c = paints[i].colors[0];
    var prev = paints[i].offsets[0].x;
    for (var k = 1; k < n; k++) {
        let o = paints[i].offsets[k >> 2u][k & 3];
        c = mix(c, paints[i].colors[k], clamp((t - prev) / max(o - prev, 1e-5), 0.0, 1.0));
        prev = o;
    }
    return c;
}
fn paint(in: V) -> vec4f {
    let i = i32(in.misc.w);
    if i < 0 {
        return in.color;
    }
    // Unit coordinates of the painted rectangle.
    let u = (in.p - in.shape.xy) / max(in.shape.zw, vec2f(0.001)) * 0.5 + 0.5;
    let geo = paints[i].geo;
    var t = 0.0;
    switch i32(paints[i].info.x) {
        case 0: {
            let d = geo.zw - geo.xy;
            t = dot(u - geo.xy, d) / max(dot(d, d), 1e-6);
        }
        case 1: {
            let px = (u - geo.xy) * in.shape.zw * 2.0;
            t = length(px) / max(geo.z * min(in.shape.z, in.shape.w) * 2.0, 0.001);
        }
        default: {
            let d = (u - geo.xy) * in.shape.zw;
            t = fract((atan2(d.y, d.x) - paints[i].info.z) / 6.2831853);
        }
    }
    return stops(i, t);
}

fn erf2(x: vec2f) -> vec2f {
    let s = sign(x);
    let a = abs(x);
    let r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    let q = r * r;
    return s - s / (q * q);
}
// Gaussian blur of a rounded box, exact across and sampled down.
fn shadow(p: vec2f, half: vec2f, r: f32, sigma: f32) -> f32 {
    let lo = max(p.y - half.y, -3.0 * sigma);
    let hi = min(p.y + half.y, 3.0 * sigma);
    if hi <= lo {
        return 0.0;
    }
    let step = (hi - lo) / 8.0;
    var y = lo + step * 0.5;
    var v = 0.0;
    for (var i = 0; i < 8; i++) {
        let d = min(half.y - r - abs(p.y - y), 0.0);
        let w = half.x - r + sqrt(max(0.0, r * r - d * d));
        let e = erf2((p.x + vec2f(w, -w)) * (0.70710678 / sigma));
        v += (e.x - e.y) * 0.5 * exp(-y * y / (2.0 * sigma * sigma)) * step;
        y += step;
    }
    return v / (sigma * 2.5066283);
}

@fragment fn fs(in: V) -> @location(0) vec4f {
    let q = in.p - in.shape.xy;
    let k = clip_cov(in.p, in.clip, in.misc.y) * in.misc.z;
    var c: vec4f;
    var shape = 0.0; // coverage of what may be a gradient
    switch i32(in.misc.x) {
        case 0: { // fill
            c = paint(in);
            shape = cov(sd_rrect(q, in.shape.zw, in.radii).x);
            c.a *= shape;
        }
        case 1: { // stroke
            c = paint(in);
            let d = sd_rrect(q, in.shape.zw, in.radii).x;
            shape = cov(d) - cov(d + in.params.x);
            c.a *= shape;
        }
        case 2: { // shadow: sigma, offset, knockout
            c = in.color;
            let outside = select(1.0, 1.0 - cov(sd_rrect(q, in.shape.zw, in.radii).x), in.params.w > 0.5);
            // The middle of a card is the largest part of it, and the blur is costly.
            var a = 0.0;
            if outside > 0.0 {
                let m = min(in.shape.z, in.shape.w);
                a = shadow(q - in.params.yz, in.shape.zw, min(in.radii.x, m), in.params.x) * outside;
            }
            c.a = max(c.a * a + noise(in.p) / 255.0, 0.0);
        }
        case 3: { // coverage mask
            c = in.color;
            c.a *= textureSampleLevel(atlas_mask, samp, in.uv, 0.0).r;
        }
        case 4: { // colour bitmap
            c = textureSampleLevel(atlas_color, samp, in.uv, 0.0);
            c.a *= in.color.a;
        }
        case 5: { // image
            let lod = in.params.x;
            c = textureSampleLevel(image, samp, in.uv, lod);
            c = vec4f(c.rgb / max(c.a, 1e-4), c.a * cov(sd_rrect(q, in.shape.zw, in.radii).x));
        }
        case 6: { // arc: radius, width, middle angle, half sweep
            c = paint(in);
            // Rotate so the arc is symmetric around +y.
            let a = in.params.z - 1.5707963;
            let ca = cos(a);
            let sa = sin(a);
            let l = vec2f(abs(q.x * ca + q.y * sa), -q.x * sa + q.y * ca);
            let h = in.params.w;
            let e = vec2f(sin(h), cos(h));
            var d: f32;
            if h >= 3.1415 || e.y * l.x < e.x * l.y {
                d = abs(length(l) - in.params.x);
            } else {
                d = length(l - e * in.params.x);
            }
            shape = cov(d - in.params.y * 0.5);
            c.a *= shape;
        }
        case 7: { // line
            c = in.color;
            let ab = in.params.zw - in.params.xy;
            let ap = in.p - in.params.xy;
            let t = clamp(dot(ap, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
            c.a *= cov(length(ap - ab * t) - in.radii.x * 0.5);
        }
        default: { // mesh gradient
            let i = i32(in.misc.w);
            let n = i32(paints[i].info.y);
            let t = in.params.x;
            let asp = in.shape.zw / max(min(in.shape.z, in.shape.w), 0.001);
            var u = q / max(in.shape.zw, vec2f(0.001)) * asp;
            u += 0.22 * vec2f(sin(u.y * 1.7 + t * 0.31), cos(u.x * 1.5 - t * 0.27));
            u += 0.12 * vec2f(sin(u.y * 3.1 - t * 0.23 + 1.0), cos(u.x * 2.9 + t * 0.19 + 2.0));
            var sum = paints[i].colors[0].rgb * 0.02;
            var w = 0.02;
            for (var j = 0; j < n; j++) {
                let a = f32(j) * 2.399963 + t * 0.07;
                let rad = 0.35 + 0.65 * fract(f32(j) * 0.618034 + 0.2);
                let c0 = vec2f(cos(a), sin(a)) * rad * asp;
                let d = u - c0;
                let e = exp(-dot(d, d) * 2.4);
                sum += paints[i].colors[j].rgb * e;
                w += e;
            }
            shape = cov(sd_rrect(q, in.shape.zw, in.radii).x);
            c = vec4f(sum / w, shape);
        }
    }
    let a = c.a * k;
    // Gradients are dithered, as strongly where they are faint, or bands would show.
    let grain = select(0.0, noise(in.p) / 255.0 * shape * k, in.misc.w >= 0.0);
    return vec4f(c.rgb * a + grain, a);
}
