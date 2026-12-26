// The present takes the place of the past in a circle that grows, with a wide and soft edge.
// All of the picture blended at once would make its words illegible for a moment.
struct Wipe {
    center: vec2f,
    radius: f32,
    soft: f32, // 0 to blend everything evenly, of which `radius` is then the share that is left
}
struct V {
    @builtin(position) pos: vec4f,
    @location(0) at: vec2f, // 0 to 1 across the viewport, which is as large as the textures
}
@group(0) @binding(0) var past: texture_2d<f32>;
@group(0) @binding(1) var present: texture_2d<f32>;
@group(0) @binding(2) var<uniform> wipe: Wipe;

@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let c = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0), c);
}
@fragment fn fs(in: V) -> @location(0) vec4f {
    let p = in.at * vec2f(textureDimensions(past));
    let away = (distance(p, wipe.center) - wipe.radius) / max(wipe.soft, 1.0);
    let left = select(wipe.radius, smoothstep(0.0, 1.0, away), wipe.soft > 0.0);
    return mix(textureLoad(present, vec2i(p), 0), textureLoad(past, vec2i(p), 0), left);
}
