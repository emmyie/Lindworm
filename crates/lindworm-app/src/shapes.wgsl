struct Shape {
    @location(0) center: vec2f,
    @location(1) half_size: vec2f,
    @location(2) color: vec4f,
    @location(3) round: f32,
}

struct Corner {
    @builtin(position) position: vec4f,
    // From -1 to 1 across the shape.
    @location(0) inside: vec2f,
    @location(1) color: vec4f,
    @location(2) round: f32,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, shape: Shape) -> Corner {
    // Two triangles that cover the shape.
    let right = index == 1u || index == 2u || index == 4u;
    let top = index == 2u || index == 4u || index == 5u;
    let inside = vec2f(select(-1.0, 1.0, right), select(-1.0, 1.0, top));
    var corner: Corner;
    corner.position = vec4f(shape.center + inside * shape.half_size, 0.0, 1.0);
    corner.inside = inside;
    corner.color = shape.color;
    corner.round = shape.round;
    return corner;
}

@fragment
fn fragment(corner: Corner) -> @location(0) vec4f {
    // Distance past the rim of the circle, softened over one pixel.
    let past_rim = length(corner.inside) - 1.0;
    let softness = fwidth(past_rim);
    let circle = 1.0 - smoothstep(-softness, 0.0, past_rim);
    let opacity = corner.color.a * mix(1.0, circle, corner.round);
    return vec4f(corner.color.rgb * opacity, opacity);
}
