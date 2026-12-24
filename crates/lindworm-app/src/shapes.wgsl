// Draws boxes with round or cut corners, borders and blur, and letters from a
// texture. All lengths are in pixels, from the top left of the target.

struct Shape {
    @location(0) center_half: vec4f,
    // Cosine and sine of the angle, border width, blur.
    @location(1) turn_border_blur: vec4f,
    // Top left, top right, bottom right, bottom left. Negative means cut.
    @location(2) corners: vec4f,
    @location(3) clip: vec4f,
    @location(4) letter: vec4f,
    @location(5) fill: vec4f,
    @location(6) border_color: vec4f,
}

struct Corner {
    @builtin(position) position: vec4f,
    // From the center of the shape, before it is turned.
    @location(0) local: vec2f,
    @location(1) @interpolate(flat) half: vec2f,
    @location(2) @interpolate(flat) border_blur: vec2f,
    @location(3) @interpolate(flat) corners: vec4f,
    @location(4) @interpolate(flat) clip: vec4f,
    @location(5) @interpolate(flat) letter: vec4f,
    @location(6) @interpolate(flat) fill: vec4f,
    @location(7) @interpolate(flat) border_color: vec4f,
}

@group(0) @binding(0) var<uniform> target_size: vec4f;
@group(0) @binding(1) var letters: texture_2d<f32>;

// Whether the target turns linear colors into sRGB by itself.
override wants_linear: bool = false;

@vertex
fn vertex(@builtin(vertex_index) index: u32, shape: Shape) -> Corner {
    // Two triangles that cover the shape.
    let right = index == 1u || index == 2u || index == 4u;
    let bottom = index == 2u || index == 4u || index == 5u;
    let side = vec2f(select(-1.0, 1.0, right), select(-1.0, 1.0, bottom));

    let blur = shape.turn_border_blur.w;
    let is_letter = shape.letter.z > 0.0;
    // Room for the soft edge. Letters have theirs in the texture.
    let margin = select(1.0 + blur, 0.0, is_letter);
    let local = side * (shape.center_half.zw + margin);
    let turn = shape.turn_border_blur.xy;
    let offset = vec2f(local.x * turn.x - local.y * turn.y, local.x * turn.y + local.y * turn.x);
    let point = (shape.center_half.xy + offset) / target_size.xy;

    var corner: Corner;
    corner.position = vec4f(point.x * 2.0 - 1.0, 1.0 - point.y * 2.0, 0.0, 1.0);
    corner.local = local;
    corner.half = shape.center_half.zw;
    corner.border_blur = shape.turn_border_blur.zw;
    corner.corners = shape.corners;
    corner.clip = shape.clip;
    corner.letter = shape.letter;
    corner.fill = shape.fill;
    corner.border_color = shape.border_color;
    return corner;
}

// Distance to the edge of the box. Negative inside.
fn distance_to_edge(local: vec2f, half: vec2f, corners: vec4f) -> f32 {
    let left = select(corners.y, corners.x, local.x < 0.0);
    let left_below = select(corners.z, corners.w, local.x < 0.0);
    let size = select(left_below, left, local.y < 0.0);
    let radius = min(max(size, 0.0), min(half.x, half.y));
    let past = abs(local) - half + radius;
    let round = length(max(past, vec2f(0.0))) + min(max(past.x, past.y), 0.0) - radius;
    let cut = max(-size, 0.0);
    let straight = (abs(local.x) - half.x + abs(local.y) - half.y + cut) * 0.70710678;
    return select(round, max(round, straight), cut > 0.0);
}

fn to_linear(color: vec3f) -> vec3f {
    let low = color / 12.92;
    let high = pow((color + 0.055) / 1.055, vec3f(2.4));
    return select(high, low, color <= vec3f(0.04045));
}

@fragment
fn fragment(corner: Corner) -> @location(0) vec4f {
    let pixel = corner.position.xy;
    if any(pixel < corner.clip.xy) || any(pixel > corner.clip.zw) {
        discard;
    }
    var color = corner.fill;
    if corner.letter.z > 0.0 {
        let place = (corner.local / corner.half * 0.5 + 0.5) * corner.letter.zw;
        let inside = clamp(floor(place), vec2f(0.0), corner.letter.zw - 1.0);
        let ink = textureLoad(letters, vec2i(corner.letter.xy + inside), 0).r;
        // Light letters on a dark background look too thin without this.
        let light = dot(color.rgb, vec3f(0.299, 0.587, 0.114));
        color.a *= pow(ink, mix(1.0, 0.78, light));
    } else {
        let distance = distance_to_edge(corner.local, corner.half, corner.corners);
        let border = corner.border_blur.x;
        if border > 0.0 {
            let inner = clamp(0.5 - distance - border, 0.0, 1.0);
            let edge = corner.border_color;
            let opacity = mix(edge.a, color.a, inner);
            let blended = mix(edge.rgb * edge.a, color.rgb * color.a, inner);
            color = vec4f(blended / max(opacity, 0.0001), opacity);
        }
        let blur = corner.border_blur.y;
        let sharp = clamp(0.5 - distance, 0.0, 1.0);
        let soft = 1.0 - smoothstep(-blur, blur, distance);
        color.a *= select(sharp, soft, blur > 0.0);
    }
    if wants_linear {
        color = vec4f(to_linear(color.rgb), color.a);
    }
    return vec4f(color.rgb * color.a, color.a);
}
