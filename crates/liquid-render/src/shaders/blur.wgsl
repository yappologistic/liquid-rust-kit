// Each step halves the resolution with the 13-tap filter by Jorge Jimenez, which
// stays stable when small bright details move.
struct Step {
    texel: vec2f, // of the source level
    limit: vec2f, // last valid texel centre, as uv
    out_size: vec2f,
    pad: vec2f,
}
@group(0) @binding(0) var<uniform> s: Step;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}
fn tap(uv: vec2f, x: f32, y: f32) -> vec4f {
    return textureSampleLevel(src, samp, min(uv + vec2f(x, y) * s.texel, s.limit), 0.0);
}
@fragment fn fs(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let uv = p.xy / s.out_size;
    var c = tap(uv, 0.0, 0.0) * 0.125;
    c += (tap(uv, -1.0, -1.0) + tap(uv, 1.0, -1.0) + tap(uv, -1.0, 1.0) + tap(uv, 1.0, 1.0)) * 0.125;
    c += (tap(uv, 0.0, -2.0) + tap(uv, -2.0, 0.0) + tap(uv, 2.0, 0.0) + tap(uv, 0.0, 2.0)) * 0.0625;
    c += (tap(uv, -2.0, -2.0) + tap(uv, 2.0, -2.0) + tap(uv, -2.0, 2.0) + tap(uv, 2.0, 2.0)) * 0.03125;
    return c;
}
