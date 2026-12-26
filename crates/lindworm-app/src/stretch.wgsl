// Stretches a picture over the window, or over a part of it.

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var pixels: sampler;
// The first number is what all colors are raised to. 1 leaves them as they are.
@group(0) @binding(2) var<uniform> look: vec4<f32>;

// Whether the window turns linear colors into sRGB by itself.
override wants_linear: bool = false;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    // One triangle that is twice as large as the window.
    let at = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Corner(vec4<f32>(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), at);
}

@fragment
fn fragment(corner: Corner) -> @location(0) vec4<f32> {
    let color = textureSample(picture, pixels, corner.at);
    // Black and white stay what they are.
    let bright = pow(max(color.rgb, vec3<f32>(0.0)), vec3<f32>(look.x));
    return vec4<f32>(select(bright, to_linear(bright), wants_linear), color.a);
}

fn to_linear(color: vec3<f32>) -> vec3<f32> {
    let low = color / 12.92;
    let high = pow((color + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, color <= vec3<f32>(0.04045));
}
