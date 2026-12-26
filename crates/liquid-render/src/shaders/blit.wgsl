@group(0) @binding(0) var src: texture_2d<f32>;
struct V {
    @builtin(position) pos: vec4f,
    @location(0) at: vec2f, // 0 to 1 across the viewport, which is as large as the texture
}
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let c = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0), c);
}
@fragment fn fs(in: V) -> @location(0) vec4f {
    return textureLoad(src, vec2i(in.at * vec2f(textureDimensions(src))), 0);
}
