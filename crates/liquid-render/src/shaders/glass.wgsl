struct Glass {
    tint: vec4f,
    shadow: vec4f,
    a: vec4f, // blur lod, bezel, thickness, dispersion
    b: vec4f, // saturation, adapt, rim, edge
    c: vec4f, // shadow sigma, shadow y, merge, opacity
    d: vec4f, // glow x, y, radius, intensity
    e: vec4u, // first shape, shape count, mode, edge or the number of blurred levels
    f: vec4f, // edge blur rectangle, or middle and scale of what is seen through a lens
    plain: vec4f, // the colour behind it, if there is only one and the lod is negative
}
@group(0) @binding(1) var<storage, read> glasses: array<Glass>;
@group(0) @binding(2) var<storage, read> shapes: array<Shape>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var back: texture_2d<f32>;

struct V {
    @builtin(position) pos: vec4f,
    @location(0) p: vec2f,
    @location(1) @interpolate(flat) clip: vec4f,
    @location(2) @interpolate(flat) misc: vec4f, // clip radius, glass index
}
@vertex fn vs(
    @builtin(vertex_index) i: u32,
    @location(0) bounds: vec4f,
    @location(1) clip: vec4f,
    @location(2) misc: vec4f,
) -> V {
    var o: V;
    o.p = bounds.xy + bounds.zw * corner(i);
    o.pos = to_clip(o.p);
    o.clip = clip;
    o.misc = misc;
    return o;
}

fn tap(p: vec2f, l: f32) -> vec4f {
    // Stay half a texel of this level inside the window.
    let m = exp2(l) * 0.5;
    return textureSampleLevel(back, samp, clamp(p, vec2f(m), g.size - m) / g.pyramid, l - g.base);
}
// B-spline sampling hides the texel grid of the small blur levels.
fn cubic(p: vec2f, l: f32) -> vec4f {
    let s = exp2(l);
    let t = p / s - 0.5;
    let f = fract(t);
    let i = floor(t);
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let a = (i - 0.5 + w1 / g0) * s;
    let b = (i + 1.5 + w3 / g1) * s;
    return (tap(a, l) * g0.x + tap(vec2f(b.x, a.y), l) * g1.x) * g0.y
        + (tap(vec2f(a.x, b.y), l) * g0.x + tap(b, l) * g1.x) * g1.y;
}
fn blurred(p: vec2f, lod: f32, plain: vec4f) -> vec4f {
    if lod < 0.0 {
        return plain;
    }
    if lod < 0.05 {
        return tap(p, 0.0);
    }
    let l = floor(lod);
    let f = lod - l;
    let a = cubic(p, l);
    if f < 0.01 {
        return a;
    }
    return mix(a, cubic(p, l + 1.0), f);
}

fn field(p: vec2f, id: u32) -> vec3f {
    let first = glasses[id].e.x;
    let n = glasses[id].e.y;
    let k = glasses[id].c.z;
    var d = sd_rrect(p - shapes[first].c.xy, shapes[first].c.zw, shapes[first].r);
    for (var i = 1u; i < n; i++) {
        let s = shapes[first + i];
        let e = sd_rrect(p - s.c.xy, s.c.zw, s.r);
        let h = select(0.0, max(k - abs(d.x - e.x), 0.0) / max(k, 0.001), k > 0.0);
        let near = select(e, d, d.x < e.x);
        let far = select(d, e, d.x < e.x);
        d = vec3f(near.x - h * h * k * 0.25, mix(near.yz, far.yz, h * 0.5));
    }
    return d;
}
fn luma(c: vec3f) -> f32 {
    return dot(c, vec3f(0.299, 0.587, 0.114));
}

// How far the backdrop is displaced for each unit of thickness. `u` is 1 at the rim and 0
// where the glass is flat. The height of its surface follows a squircle, so the slope is steep
// at the rim and flows into the flat middle without a visible seam.
fn bend(u: f32) -> f32 {
    let u4 = u * u * u * u;
    let h = sqrt(sqrt(max(1.0 - u4, 0.0)));
    let theta = atan(min(u * u * u / max(h * h * h, 0.02), 6.0));
    return tan(theta - asin(sin(theta) / 1.5)) * (h * 0.6 + 0.4);
}

@fragment fn fs(in: V) -> @location(0) vec4f {
    let id = u32(in.misc.y);
    let clip = clip_cov(in.p, in.clip, in.misc.x);
    let G = glasses[id];

    if G.e.z == 1u { // progressive edge blur
        let u = (in.p - G.f.xy) / G.f.zw;
        var t = 0.0;
        switch G.e.w {
            case 0u: { t = 1.0 - u.y; }
            case 1u: { t = u.y; }
            case 2u: { t = 1.0 - u.x; }
            default: { t = u.x; }
        }
        t = clamp(t, 0.0, 1.0);
        let e = t * t * (3.0 - 2.0 * t);
        let c = blurred(in.p, G.a.x * sqrt(e), G.plain);
        let a = smoothstep(0.0, 0.25, t) * clip * G.c.w;
        // Titles stand half way in, so by then much of the colour is there to set them off.
        let tinted = mix(c, vec4f(G.tint.rgb, 1.0), G.tint.a * sqrt(e));
        return vec4f(tinted.rgb + noise(in.p) / 255.0, tinted.a) * a;
    }

    let f = field(in.p, id);
    let inside = cov(f.x);
    var out = vec4f(0.0);
    if inside < 1.0 && G.shadow.a > 0.0 {
        let d = field(in.p - vec2f(0.0, G.c.y), id).x;
        let x = d / G.c.x;
        // Close to the integral of a Gaussian, which is how a wide straight edge blurs.
        let s = 1.0 / (1.0 + exp(1.7 * x));
        out = vec4f(G.shadow.rgb, 1.0) * max(G.shadow.a * s + noise(in.p) / 255.0, 0.0);
    }
    if inside > 0.0 {
        let depth = max(-f.x, 0.0);
        let glen = length(f.yz);
        let n = f.yz / max(glen, 0.001);
        let u = 1.0 - clamp(depth / max(G.a.y, 0.01), 0.0, 1.0);
        let thickness = G.a.z * min(glen, 1.0);
        let shift = bend(u) * thickness;

        let at = G.f.xy + (in.p - n * shift - G.f.xy) * G.f.z;
        var lod = G.a.x;
        if lod >= 0.0 && shift > 0.5 {
            // Where the rim squeezes much of the backdrop into a pixel, a single point of it
            // would be a matter of luck. The pixels before and after tell how much.
            let step = 1.0 / max(G.a.y, 1.0);
            let near = vec2f(bend(min(u + step, 1.0)), bend(max(u - step, 0.0))) * thickness;
            let squeeze = abs(1.0 - vec2f(near.x - shift, shift - near.y) * (1.0 + G.a.w * 0.22));
            lod = clamp(log2(max(max(squeeze.x, squeeze.y), 1.0)), lod, max(lod, f32(G.e.w)));
        }
        var c = blurred(at, lod, G.plain);
        if G.a.w > 0.0 && shift > 0.5 && G.a.x >= 0.0 {
            let o = n * shift * G.a.w * 0.22;
            c.r = blurred(at - o, lod, G.plain).r;
            c.b = blurred(at + o, lod, G.plain).b;
        }
        // Colours come alive behind glass.
        let l = luma(c.rgb);
        var rgb = max(mix(vec3f(l), c.rgb, G.b.x), vec3f(0.0));
        // However much the backdrop works against the tint, it comes through only so far. The
        // first bit of it does as it is, and more of it always shows as more.
        let fight = abs(luma(G.tint.rgb) - l);
        var amount = G.tint.a;
        if G.b.y > 0.0 && fight > 0.001 {
            let most = 0.25 * (1.0 / G.b.y - 1.0) + 0.0001;
            amount = 1.0 - tanh(fight * (1.0 - amount) / most) * most / fight;
        }
        // What it hides of the light it leaves in colour, or it would be grey over everything.
        let hue = (rgb - luma(rgb)) * (amount - G.tint.a) * 0.6;
        rgb = max(mix(rgb, G.tint.rgb, amount) + hue, vec3f(0.0));
        let alpha = mix(c.a, 1.0, amount);

        if G.d.w > 0.0 {
            let v = (in.p - G.d.xy) / max(G.d.z, 1.0);
            let near = exp(-dot(v, v) * 2.0);
            // White cannot become any brighter, so there the light shows by what is around it.
            let white = smoothstep(0.7, 1.0, luma(rgb));
            rgb *= 1.0 - G.d.w * 0.32 * white * (1.0 - 0.5 * near);
            // On dark glass the ink is light, and has to stand out from it.
            let room = 1.0 - rgb * mix(1.7, 0.5, smoothstep(0.3, 0.6, luma(G.tint.rgb)));
            rgb += G.d.w * near * max(room, vec3f(0.0)) * (1.0 - white);
        }
        // Light comes from the top left; the far rim catches what passed through.
        let px = g.scale;
        let facing = dot(n, normalize(vec2f(-0.45, -0.9)));
        let lit = 0.16 + 0.84 * pow(abs(facing), 2.2) * select(0.62, 1.0, facing > 0.0);
        let line = smoothstep(1.3 * px, 0.3 * px, depth) * min(glen * 1.5, 1.0);
        let sheen = u * u * u * 0.16 * min(glen * 1.5, 1.0);
        let edge = smoothstep(1.4 * px, 0.0, depth) * abs(G.b.w) * (1.0 - lit * 0.6 * min(G.b.z, 1.0));
        rgb = mix(rgb, vec3f(select(0.0, 1.0, G.b.w < 0.0)), edge);
        // Mixes with white instead of adding it, which would turn blue glass cyan.
        rgb = mix(rgb, vec3f(1.0), min(G.b.z * lit * (line * 0.75 + sheen), 1.0));
        rgb = clamp(rgb + noise(in.p) / 255.0, vec3f(0.0), vec3f(1.0));
        out = mix(out, vec4f(rgb * alpha, alpha), inside);
    }
    return out * clip * G.c.w;
}
