// Draws boxes with round or cut corners, borders and blur, forms with any corners, and
// letters and pictures from textures. All lengths are in pixels, from the top left of the target.

struct Shape {
    @location(0) center_half: vec4f,
    // Cosine and sine of the angle, border width, blur.
    @location(1) turn_border_blur: vec4f,
    // Top left, top right, bottom right, bottom left. Negative means cut.
    @location(2) corners: vec4f,
    @location(3) clip: vec4f,
    @location(4) spot: vec4f,
    @location(5) fill: vec4f,
    @location(6) border_color: vec4f,
    @location(7) source: u32,
    @location(8) glow: f32,
}

// What a shape is made of. The same numbers as in `shape.rs`.
const BOX = 0u;
const LETTER = 1u;
const PIXEL_PICTURE = 2u;
const SMOOTH_PICTURE = 3u;
const PIXEL_TILE = 4u;
const SMOOTH_TILE = 5u;
const FORM = 6u;
const SMOOTH_SIGN = 7u;
const SIGN_LINE = 8u;
const PIXEL_SIGN = 9u;
const RIBBON = 10u;
// A small picture of a part of a map, which can be slanted.
const CHART = 11u;
// Added to one of the numbers above if the edges are not blended.
const HARD = 256u;
// And this one if a picture that is drawn small stays made of sharp pixels.
const SHARP_SMALL = 512u;
// The page of a picture is above what the source says otherwise. The same as in `shape.rs`.
const PAGE_SHIFT = 16u;
// And from this one on it has a texture of its own. The same as in `textures.rs`.
const OWN_TEXTURE = 256u;
// How many smaller copies the pictures have. The same number as in `renderer.rs`.
const SMALLER_PICTURES = 6u;

// How far the picture of a smooth sign reaches out from its edge, in its own pixels.
const SIGN_REACH = 12.0;

struct Corner {
    @builtin(position) position: vec4f,
    // From the center of the shape, before it is turned.
    @location(0) local: vec2f,
    @location(1) @interpolate(flat) half: vec2f,
    @location(2) @interpolate(flat) border_blur: vec2f,
    @location(3) @interpolate(flat) corners: vec4f,
    @location(4) @interpolate(flat) clip: vec4f,
    @location(5) @interpolate(flat) spot: vec4f,
    @location(6) @interpolate(flat) fill: vec4f,
    @location(7) @interpolate(flat) border_color: vec4f,
    @location(8) @interpolate(flat) source: u32,
    @location(9) @interpolate(flat) is_hard: u32,
    @location(10) @interpolate(flat) glow: f32,
    @location(11) @interpolate(flat) is_sharp_small: u32,
    // Which of the layers a picture is in.
    @location(12) @interpolate(flat) layer: u32,
}

@group(0) @binding(0) var<uniform> target_size: vec4f;
@group(0) @binding(1) var letters: texture_2d<f32>;
// The atlases of pictures, one layer for each, or a single picture that is too large for them.
@group(0) @binding(2) var pictures: texture_2d_array<f32>;
// The corners of all forms, one after the other, row by row.
@group(0) @binding(3) var form_corners: texture_2d<f32>;
// The letters of games.
@group(0) @binding(4) var signs: texture_2d<f32>;
// Small pictures of parts of maps.
@group(0) @binding(5) var charts: texture_2d<f32>;

fn is_smooth_sign(source: u32) -> bool {
    return source == SMOOTH_SIGN || source == SIGN_LINE;
}

@vertex
fn vertex(@builtin(vertex_index) index: u32, shape: Shape) -> Corner {
    return cornered(index, shape);
}

// Where the tiles of a map are, which are placed here and not as shapes. The same as in
// `tiles.rs`. Lengths are in the units of the world until they are made into pixels.
struct Placing {
    // From the camera to where the steps are counted from, and the length of a step.
    offset_step: vec4f,
    // Cosine and sine of the angle of the rows, and the middle of the view in pixels.
    turn_middle: vec4f,
    // Pixels for a unit of the world.
    scale: vec4f,
    // The steps to the first cell, from one column to the next, and from one row to the next.
    first_across_down: vec4i,
    // Columns, the steps by which every second row is further on, and the place of the first
    // texel of `places`.
    columns_shift_from: vec4i,
}

@group(1) @binding(0) var<uniform> placing: Placing;
// Which tile is in each place, row by row: 0 for none.
@group(1) @binding(1) var places: texture_2d<u32>;
// What the tiles look like, each as a shape at the middle of its cell, in six texels.
@group(1) @binding(2) var looks: texture_2d<u32>;

// How many places and looks are next to each other. The same as in `tiles.rs`.
const PLACES_IN_ROW = 2048u;
const LOOKS_IN_ROW = 256u;

fn color_of(packed: u32) -> vec4f {
    let bytes = vec4u(packed, packed >> 8u, packed >> 16u, packed >> 24u) & vec4u(255u);
    return vec4f(bytes) / 255.0;
}

fn look_of(number: u32) -> Shape {
    let at = vec2i(vec2u((number % LOOKS_IN_ROW) * 6u, number / LOOKS_IN_ROW));
    var shape: Shape;
    shape.center_half = bitcast<vec4f>(textureLoad(looks, at, 0));
    shape.turn_border_blur = bitcast<vec4f>(textureLoad(looks, at + vec2i(1, 0), 0));
    shape.corners = bitcast<vec4f>(textureLoad(looks, at + vec2i(2, 0), 0));
    shape.clip = bitcast<vec4f>(textureLoad(looks, at + vec2i(3, 0), 0));
    shape.spot = bitcast<vec4f>(textureLoad(looks, at + vec2i(4, 0), 0));
    let rest = textureLoad(looks, at + vec2i(5, 0), 0);
    shape.fill = color_of(rest.x);
    shape.border_color = color_of(rest.y);
    shape.source = rest.z;
    shape.glow = bitcast<f32>(rest.w);
    return shape;
}

// Six vertices for each place.
@vertex
fn tile_vertex(@builtin(vertex_index) index: u32) -> Corner {
    let place = index / 6u;
    let first = u32(placing.columns_shift_from.z);
    let local = place - first;
    let number = textureLoad(places, vec2u(local % PLACES_IN_ROW, local / PLACES_IN_ROW), 0).r;
    if number == 0u {
        // All its corners are at the same spot, so nothing is drawn.
        var nothing: Corner;
        return nothing;
    }
    let columns = u32(placing.columns_shift_from.x);
    let row = i32(place / columns);
    let column = i32(place % columns);
    let steps = vec2i(
        placing.first_across_down.x + column * placing.first_across_down.z
            + (row & 1) * placing.columns_shift_from.y,
        placing.first_across_down.y - row * placing.first_across_down.w,
    );
    let at = vec2f(steps) * placing.offset_step.zw;
    let turn = placing.turn_middle.xy;
    let turned = vec2f(at.x * turn.x - at.y * turn.y, at.x * turn.y + at.y * turn.x);
    let pixel = placing.turn_middle.zw + (placing.offset_step.xy + turned) * placing.scale.xy;
    var shape = look_of(number - 1u);
    shape.center_half = vec4f(shape.center_half.xy + pixel, shape.center_half.zw);
    return cornered(index % 6u, shape);
}

fn cornered(index: u32, shape: Shape) -> Corner {
    // Two triangles that cover the shape.
    let right = index == 1u || index == 2u || index == 4u;
    let bottom = index == 2u || index == 4u || index == 5u;
    let side = vec2f(select(-1.0, 1.0, right), select(-1.0, 1.0, bottom));

    let source = shape.source % HARD;
    let blur = shape.turn_border_blur.w;
    // Room for the soft edge. Smooth letters have theirs in the texture. Tiles have none,
    // and overlap a little, because rounding could leave gaps between them.
    let is_tile = source == PIXEL_TILE || source == SMOOTH_TILE;
    let is_letter = source == LETTER || is_smooth_sign(source);
    let hard_margin = select(0.0, 0.005, is_tile);
    let margin = select(1.0 + blur, hard_margin, is_tile || is_letter);
    var local = side * (abs(shape.center_half.zw) + margin);
    let turn = shape.turn_border_blur.xy;
    var offset = vec2f(local.x * turn.x - local.y * turn.y, local.x * turn.y + local.y * turn.x);
    if source == CHART {
        // Its corners are the two directions from its center. A little more than that, or
        // rounding could leave gaps between two.
        local = side * shape.center_half.zw;
        offset = shape.corners.xy * side.x + shape.corners.zw * side.y;
        offset += normalize(offset) * 0.01;
    }
    let point = (shape.center_half.xy + offset) / target_size.xy;

    var corner: Corner;
    corner.position = vec4f(point.x * 2.0 - 1.0, 1.0 - point.y * 2.0, 0.0, 1.0);
    corner.local = local;
    corner.half = shape.center_half.zw;
    corner.border_blur = shape.turn_border_blur.zw;
    corner.corners = shape.corners;
    corner.clip = shape.clip;
    corner.spot = shape.spot;
    corner.fill = shape.fill;
    corner.border_color = shape.border_color;
    corner.source = source;
    corner.is_hard = (shape.source / HARD) % 2u;
    corner.is_sharp_small = (shape.source / SHARP_SMALL) % 2u;
    let page = shape.source >> PAGE_SHIFT;
    corner.layer = select(page, 0u, page >= OWN_TEXTURE);
    corner.glow = shape.glow;
    return corner;
}

// How much of a pixel is filled, if its middle is this far inside of an edge.
fn filled(corner: Corner, inside: f32) -> f32 {
    return select(clamp(inside + 0.5, 0.0, 1.0), step(0.0, inside), corner.is_hard != 0u);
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

// A corner of a form, seen from its center. In the list, `y` goes up.
fn form_corner(corner: Corner, place: f32) -> vec2f {
    return listed(corner.spot.x + place) * corner.half * vec2f(1.0, -1.0);
}

// Distance to the closest side of a form. Negative inside, which is where a line to the
// right crosses its sides an odd number of times.
fn distance_to_form(corner: Corner) -> f32 {
    let count = corner.spot.y;
    var closest = 1e18;
    var is_inside = false;
    var before = form_corner(corner, count - 1.0);
    for (var place = 0.0; place < count; place += 1.0) {
        let next = form_corner(corner, place);
        let side = next - before;
        let way = corner.local - before;
        let part = clamp(dot(way, side) / max(dot(side, side), 1e-9), 0.0, 1.0);
        let off = way - side * part;
        closest = min(closest, dot(off, off));
        let is_level = (before.y > corner.local.y) != (next.y > corner.local.y);
        if is_level && way.x < side.x * way.y / side.y {
            is_inside = !is_inside;
        }
        before = next;
    }
    return sqrt(closest) * select(1.0, -1.0, is_inside);
}

// Of two lines that are equally close, the first one counts. Another piece of the ribbon has to
// say the same, although its numbers are not exactly those of this one.
const CLOSER = 0.001;

// A number from the list of corners.
fn listed(place: f32) -> vec2f {
    let index = u32(place);
    let columns = textureDimensions(form_corners).x;
    return textureLoad(form_corners, vec2u(index % columns, index / columns), 0).xy;
}

// A bend of a ribbon: its place seen from the center, half its width, and its part of the
// color of the end.
fn ribbon_bend(corner: Corner, number: f32) -> vec4f {
    let first = corner.spot.x + number * 2.0;
    let at = listed(first) * corner.half * vec2f(1.0, -1.0);
    let more = listed(first + 1.0);
    return vec4f(at, more.x * corner.half.y, more.y);
}

// Distance to the edge of a ribbon, negative inside, and the part of the color of its end.
fn ribbon(corner: Corner) -> vec2f {
    var closest = 1e18;
    var part = 0.0;
    var is_own = false;
    var before = ribbon_bend(corner, 0.0);
    for (var number = 1.0; number < corner.spot.y; number += 1.0) {
        let next = ribbon_bend(corner, number);
        let side = next.xy - before.xy;
        let way = corner.local - before.xy;
        let along = clamp(dot(way, side) / max(dot(side, side), 1e-9), 0.0, 1.0);
        let bend = mix(before, next, along);
        let distance = length(way - side * along) - bend.z;
        if distance < closest - CLOSER {
            closest = distance;
            part = bend.w;
            is_own = number > corner.spot.z && number <= corner.spot.w;
        }
        before = next;
    }
    return vec2f(select(1e9, closest, is_own), part);
}

// One pixel of a picture, or of a letter made of squares. Beyond the edge of its frame,
// the last one goes on, so that nothing of the next frame shows.
fn picture_pixel(corner: Corner, place: vec2f) -> vec4f {
    let inside = clamp(place, vec2f(0.0), corner.spot.zw - 1.0);
    let at = vec2i(corner.spot.xy + inside);
    if corner.source == PIXEL_SIGN {
        return vec4f(textureLoad(signs, at, 0).r);
    }
    if corner.source == CHART {
        return textureLoad(charts, at, 0);
    }
    return textureLoad(pictures, at, corner.layer, 0);
}

// The first and the last pixel of a smaller copy whose whole square of the picture is in the
// frame. Every other one would show a bit of what is next to it. The copy number 0 is the
// picture itself.
fn first_in(spot: vec4f, copy: u32) -> vec2f {
    return ceil(spot.xy / f32(1u << copy));
}

fn last_in(spot: vec4f, copy: u32) -> vec2f {
    return floor((spot.xy + spot.zw) / f32(1u << copy)) - 1.0;
}

// The smaller copy to read: one in which a pixel of the screen covers about two of its pixels.
fn copy_for(corner: Corner, width: vec2f) -> u32 {
    if corner.source == PIXEL_SIGN || corner.source == CHART {
        return 0u;
    }
    let halvings = ceil(log2(max(min(width.x, width.y) / 2.0, 1.0)));
    var copy = u32(min(halvings, f32(SMALLER_PICTURES)));
    // A small frame has no whole pixel in the smallest ones.
    while copy > 0u && any(last_in(corner.spot, copy) < first_in(corner.spot, copy)) {
        copy -= 1u;
    }
    return copy;
}

// The mean of all the pixels of a picture that are within one pixel of the screen.
// Without it, large pictures would flicker when they are drawn small.
fn shrunk_color(corner: Corner, place: vec2f, width: vec2f) -> vec4f {
    let copy = copy_for(corner, width);
    let size = f32(1u << copy);
    let count = clamp(ceil(width / size * 2.0), vec2f(1.0), vec2f(8.0));
    let first = first_in(corner.spot, copy);
    let last = last_in(corner.spot, copy);
    var sum = vec4f(0.0);
    for (var y = 0.5; y < count.y; y += 1.0) {
        for (var x = 0.5; x < count.x; x += 1.0) {
            let shift = (vec2f(x, y) / count - 0.5) * width;
            let found = floor((corner.spot.xy + place + 0.5 + shift) / size);
            let at = vec2i(clamp(found, first, last));
            if corner.source == PIXEL_SIGN {
                sum += vec4f(textureLoad(signs, at, 0).r);
            } else if corner.source == CHART {
                sum += textureLoad(charts, at, 0);
            } else {
                sum += textureLoad(pictures, at, corner.layer, i32(copy));
            }
        }
    }
    return sum / (count.x * count.y);
}

// The color of a picture, already multiplied with its opacity.
fn picture_color(corner: Corner) -> vec4f {
    let spot = corner.spot;
    // From the middle of the first pixel. The half is negative if it is mirrored.
    let place = (corner.local / corner.half * 0.5 + 0.5) * spot.zw - 0.5;
    // How many of its pixels are within one of the screen.
    let width = max(spot.zw / (abs(corner.half) * 2.0), vec2f(0.0001));
    if width.x > 1.0 || width.y > 1.0 {
        if corner.is_sharp_small != 0u {
            return picture_pixel(corner, floor(place + 0.5));
        }
        return shrunk_color(corner, place, width);
    }
    let first = floor(place);
    var part = place - first;
    if corner.source != SMOOTH_PICTURE && corner.source != SMOOTH_TILE {
        // Blends over just one pixel of the screen, so that all squares look equally
        // large, and move without jumping. Hard edges are also between the squares.
        let past = (part - 0.5) / width;
        part = vec2f(filled(corner, past.x), filled(corner, past.y));
    }
    let top = mix(
        picture_pixel(corner, first),
        picture_pixel(corner, first + vec2f(1.0, 0.0)),
        part.x,
    );
    let bottom = mix(
        picture_pixel(corner, first + vec2f(0.0, 1.0)),
        picture_pixel(corner, first + vec2f(1.0, 1.0)),
        part.x,
    );
    return mix(top, bottom, part.y);
}

// How far a place in the picture of a smooth sign is inside of the letter, in pixels of
// the picture.
fn depth(spot: vec4f, place: vec2f) -> f32 {
    let first = floor(place);
    let part = place - first;
    let last = spot.zw - 1.0;
    let near = vec2i(spot.xy + clamp(first, vec2f(0.0), last));
    let far = vec2i(spot.xy + clamp(first + 1.0, vec2f(0.0), last));
    let top = mix(
        textureLoad(signs, near, 0).r,
        textureLoad(signs, vec2i(far.x, near.y), 0).r,
        part.x,
    );
    let bottom = mix(
        textureLoad(signs, vec2i(near.x, far.y), 0).r,
        textureLoad(signs, far, 0).r,
        part.x,
    );
    return (mix(top, bottom, part.y) - 0.5) * 2.0 * SIGN_REACH;
}

// How much of a pixel a smooth sign fills, or the line around it.
fn sign_ink(corner: Corner) -> f32 {
    let spot = corner.spot;
    let place = (corner.local / corner.half * 0.5 + 0.5) * spot.zw - 0.5;
    // How many pixels of its picture are within one of the screen. Small letters need a
    // closer look than one per pixel.
    let width = max(spot.w / (corner.half.y * 2.0), 0.0001);
    let count = clamp(ceil(width), 1.0, 4.0);
    var ink = 0.0;
    for (var y = 0.5; y < count; y += 1.0) {
        for (var x = 0.5; x < count; x += 1.0) {
            let shift = (vec2f(x, y) / count - 0.5) * width;
            let inside = depth(spot, place + shift) / width;
            var part = clamp((inside + corner.border_blur.x) * count + 0.5, 0.0, 1.0);
            if corner.source == SIGN_LINE {
                // It goes on a little below the letter, so that nothing shines through.
                part *= 1.0 - clamp((inside - 1.0) * count + 0.5, 0.0, 1.0);
            }
            ink += part;
        }
    }
    return ink / (count * count);
}

// The color at a pixel, not multiplied with its opacity.
fn look(corner: Corner) -> vec4f {
    let pixel = corner.position.xy;
    if any(pixel < corner.clip.xy) || any(pixel > corner.clip.zw) {
        discard;
    }
    var color = corner.fill;
    if corner.source == LETTER {
        let place = (corner.local / corner.half * 0.5 + 0.5) * corner.spot.zw;
        let inside = clamp(floor(place), vec2f(0.0), corner.spot.zw - 1.0);
        let ink = textureLoad(letters, vec2i(corner.spot.xy + inside), 0).r;
        // Light letters on a dark background look too thin without this.
        let light = dot(color.rgb, vec3f(0.299, 0.587, 0.114));
        color.a *= pow(ink, mix(1.0, 0.78, light));
    } else if is_smooth_sign(corner.source) {
        color.a *= sign_ink(corner);
    } else if corner.source == RIBBON {
        let found = ribbon(corner);
        color = mix(corner.fill, corner.border_color, found.y);
        color.a *= filled(corner, -found.x);
    } else if corner.source != BOX && corner.source != FORM {
        let found = picture_color(corner);
        let past = abs(corner.local) - abs(corner.half);
        let is_tile = corner.source == PIXEL_TILE || corner.source == SMOOTH_TILE
            || corner.source == CHART;
        let edge = select(filled(corner, -max(past.x, past.y)), 1.0, is_tile);
        color = vec4f(color.rgb * found.rgb / max(found.a, 0.0001), color.a * found.a * edge);
    } else {
        var distance = 0.0;
        if corner.source == FORM {
            distance = distance_to_form(corner);
        } else {
            distance = distance_to_edge(corner.local, corner.half, corner.corners);
        }
        let border = corner.border_blur.x;
        if border > 0.0 {
            let inner = filled(corner, -distance - border);
            let edge = corner.border_color;
            let opacity = mix(edge.a, color.a, inner);
            let blended = mix(edge.rgb * edge.a, color.rgb * color.a, inner);
            color = vec4f(blended / max(opacity, 0.0001), opacity);
        }
        let blur = corner.border_blur.y;
        let sharp = filled(corner, -distance);
        let soft = 1.0 - smoothstep(-blur, blur, distance);
        color.a *= select(sharp, soft, blur > 0.0);
    }
    return color;
}

// What covers less than its opacity says adds to the colors behind it.
fn mixed(color: vec4f, glow: f32) -> vec4f {
    return vec4f(color.rgb * color.a, color.a * (1.0 - glow));
}

@fragment
fn fragment(corner: Corner) -> @location(0) vec4f {
    return mixed(look(corner), corner.glow);
}

struct Lit {
    @location(0) color: vec4f,
    // Only what glows. Everything else is black there, and covers what is behind it.
    @location(1) light: vec4f,
}

@fragment
fn fragment_with_light(corner: Corner) -> Lit {
    let color = look(corner);
    let light = vec4f(color.rgb * color.a * corner.glow, color.a * (1.0 - corner.glow));
    return Lit(mixed(color, corner.glow), light);
}
