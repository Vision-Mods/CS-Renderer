// Cards as quads in the window's space, drawn in colours: the headset renderer (headset.rs).

struct Frame {
    view_proj: mat4x4<f32>,
    // The viewport on the window (flat metres): left, right, bottom, top
    rect: vec4<f32>,
    // 1 when the target is sRGB (the palette's bytes are, and are written as linear)
    srgb: u32,
    // How far nearer each card is than the one before, in metres: later cards win ties
    order: f32,
}

struct Card {
    corner: array<vec4<f32>, 4>, // top-left, top-right, bottom-right, bottom-left; xyz in the window's space
    flat_xy: array<vec4<f32>, 4>, // the same on the window's surface (xy)
    atlas: vec4<u32>,            // x, y, width, height in the atlas
    fold: vec4<i32>,             // the half of a folded ground tile it keeps: x s + y t + z >= 0 (sprite pixels)
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> cards: array<Card>;
@group(0) @binding(2) var atlas: texture_2d<u32>;
@group(0) @binding(3) var<uniform> palette: array<vec4<f32>, 256>;

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) card: u32,
    @location(2) flat_xy: vec2<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) card_index: u32) -> Vertex {
    var corners = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    var uvs = array<vec2<f32>, 4>(vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let corner = corners[vertex];
    let card = cards[card_index];
    var out: Vertex;
    let at = card.corner[corner].xyz + vec3<f32>(0.0, 0.0, f32(card_index) * frame.order);
    out.position = frame.view_proj * vec4<f32>(at, 1.0);
    out.uv = uvs[corner];
    out.card = card_index;
    out.flat_xy = card.flat_xy[corner].xy;
    return out;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(c / 12.92, pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c > vec3<f32>(0.04045));
}

@fragment
fn fs(in: Vertex) -> @location(0) vec4<f32> {
    let card = cards[in.card];
    if in.flat_xy.x < frame.rect.x || in.flat_xy.x >= frame.rect.y || in.flat_xy.y < frame.rect.z || in.flat_xy.y >= frame.rect.w {
        discard;
    }
    let size = vec2<f32>(f32(card.atlas.z), f32(card.atlas.w));
    let texel = min(vec2<u32>(floor(in.uv * size)), card.atlas.zw - vec2<u32>(1u, 1u));
    if card.fold.x * i32(texel.x) + card.fold.y * i32(texel.y) + card.fold.z < 0 {
        discard;
    }
    let index = textureLoad(atlas, vec2<i32>(i32(card.atlas.x + texel.x), i32(card.atlas.y + texel.y)), 0).r;
    if index == 0u {
        discard;
    }
    var colour = palette[index].rgb;
    if frame.srgb != 0u {
        colour = to_linear(colour);
    }
    return vec4<f32>(colour, 1.0);
}
