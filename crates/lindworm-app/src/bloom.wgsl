// Spreads light: a picture is made smaller in steps, and then larger again, which blurs it
// more with each step.

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_edges: sampler;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) at: vec2f,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    // One triangle that is twice as large as the target.
    let at = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Corner(vec4f(at.x * 2.0 - 1.0, 1.0 - at.y * 2.0, 0.0, 1.0), at);
}

fn light(at: vec2f) -> vec3f {
    return textureSampleLevel(picture, smooth_edges, at, 0.0).rgb;
}

// The mean of four places around this one.
fn square(at: vec2f, side: vec2f) -> vec3f {
    return (light(at + side * vec2f(-1.0, -1.0)) + light(at + side * vec2f(1.0, -1.0))
        + light(at + side * vec2f(-1.0, 1.0)) + light(at + side * vec2f(1.0, 1.0))) / 4.0;
}

// Overlapping squares, so that small lights do not flicker when they move. This is the way of
// Jorge Jimenez in "Next Generation Post Processing in Call of Duty: Advanced Warfare".
@fragment
fn shrink(corner: Corner) -> @location(0) vec4f {
    return vec4f(shrunk(corner), 1.0);
}

// The first step. From here on, the numbers are about as strong as real light, of which the
// eye still sees a tenth quite well. Otherwise most of what is spread would be too dark.
@fragment
fn gather(corner: Corner) -> @location(0) vec4f {
    let found = shrunk(corner);
    return vec4f(found * found, 1.0);
}

fn shrunk(corner: Corner) -> vec3f {
    let half = vec2f(dpdx(corner.at.x), dpdy(corner.at.y)) / 2.0;
    var sum = square(corner.at, half) * 0.5;
    sum += square(corner.at + half * vec2f(-1.0, -1.0), half) * 0.125;
    sum += square(corner.at + half * vec2f(1.0, -1.0), half) * 0.125;
    sum += square(corner.at + half * vec2f(-1.0, 1.0), half) * 0.125;
    sum += square(corner.at + half * vec2f(1.0, 1.0), half) * 0.125;
    return sum;
}

fn widened(at: vec2f) -> vec3f {
    let pixel = 1.0 / vec2f(textureDimensions(picture));
    var sum = light(at) * 4.0;
    sum += light(at + pixel * vec2f(-1.0, 0.0)) * 2.0;
    sum += light(at + pixel * vec2f(1.0, 0.0)) * 2.0;
    sum += light(at + pixel * vec2f(0.0, -1.0)) * 2.0;
    sum += light(at + pixel * vec2f(0.0, 1.0)) * 2.0;
    return (sum + square(at, pixel) * 4.0) / 16.0;
}

// How much of the light comes from the wider steps.
const WIDE = 0.6;

@fragment
fn widen(corner: Corner) -> @location(0) vec4f {
    return vec4f(widened(corner.at) * WIDE, WIDE);
}

// How bright the light is at full strength.
const GAIN = 6.0;
// Lets the light run out gently. The root alone would end it with an edge.
const TOE = 0.002;

// Adds the light to the picture, a little uneven, because even steps between dark colors
// would show as rings.
@fragment
fn shine(corner: Corner) -> @location(0) vec4f {
    let place = floor(corner.position.xy);
    let uneven = fract(52.9829189 * fract(dot(place, vec2f(0.06711056, 0.00583715)))) - 0.5;
    let seen = sqrt(widened(corner.at) * GAIN + TOE) - sqrt(TOE);
    return vec4f(seen + uneven / 255.0, 0.0);
}
