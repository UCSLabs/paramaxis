struct Globals {
    view_projection: mat4x4<f32>,
    eye: vec3<f32>,
    // 1 for white with black edges, 2 more if that is dark, 4 more for
    // colours without light, 32 more for what things really look like,
    // and from 64 on the bits of what the view looks at.
    style: u32,
    // Of the image, in pixels.
    size: vec2<f32>,
    // How many corners there are round the only shadows to draw, with nothing
    // else, or 0 to draw everything.
    only_shadows: f32,
    // How many of those a millimetre on paper is.
    per_mm: f32,
    // Back from the image to the scene.
    inverse: mat4x4<f32>,
    // Where the scene is, for patterns, and how far what fades does.
    origin: vec4<f32>,
    // From the scene to the map of what the sun sees.
    light: mat4x4<f32>,
    // Towards the sun, and how much of the scene a texel of the map covers.
    sun: vec3<f32>,
    texel: f32,
    // The middle of the ground, and how far it goes each way.
    ground: vec4<f32>,
    // Those corners in order, two to each.
    within: array<vec4<f32>, 32>,
    // Where the scene is, for patterns on faces, and how many metres there a
    // millimetre on paper is, or 0 to draw none.
    hatching: vec4<f32>,
    // For a section that jogs: from which pixel to which each part goes, and
    // the greatest depth to show there, with 1 last if there is one.
    steps: array<vec4<f32>, 8>,
}

@group(0) @binding(0) var<uniform> globals: Globals;
// For each pattern on faces where its families of lines start, how many there
// are, and whether their sizes are real. Then the families: each has its way,
// spacing and offset, then where it starts, how much further on the next one
// does, the length of its dashes and how many those are, then the dashes.
@group(0) @binding(2) var<uniform> hatches: array<vec4<f32>, 1024>;
@group(1) @binding(0) var sun_map: texture_depth_2d;
@group(1) @binding(1) var sun_sampler: sampler_comparison;

// Whether a place is in front of where its part of a section cuts.
fn is_cut_away(at: vec4<f32>) -> bool {
    for (var i = 0u; i < 8u; i++) {
        let step = globals.steps[i];
        if step.w == 0.0 {
            return false;
        }
        if at.x >= step.x && at.x < step.y {
            return at.z > step.z;
        }
    }
    return false;
}

// The same for edges, which are pulled in front of their faces.
fn is_edge_cut_away(at: vec4<f32>) -> bool {
    return is_cut_away(vec4(at.xy, at.z / 1.0005, at.w));
}

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) material: u32,
    // Views that leave it out.
    @location(3) skip: u32,
}

struct Fragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
    // What a view says about it: 1 if it is faded, 2 more if it is a line that
    // belongs to nothing with faces.
    @location(3) @interpolate(flat) paint: u32,
    // The number of the pattern on it, from 1, or 0 if it is plain.
    @location(4) @interpolate(flat) hatch: u32,
}

// Part way to the background, if a view fades it.
fn faded(colour: vec4<f32>, in: Fragment) -> vec4<f32> {
    if (in.paint & 1u) == 0u {
        return colour;
    }
    let paper = select(vec3(0.96), vec3(0.130, 0.138, 0.155), is_dark());
    return vec4(mix(colour.rgb, paper, globals.origin.w), colour.a);
}

fn is_flat() -> bool {
    return (globals.style & 1u) != 0u;
}

fn is_dark() -> bool {
    return (globals.style & 2u) != 0u;
}

fn has_shadows() -> bool {
    return (globals.style & 16u) != 0u;
}

fn is_real() -> bool {
    return (globals.style & 32u) != 0u;
}

fn is_glass(material: u32) -> bool {
    return material == 3u || (material >> 24u) == 0x8bu;
}

// How much of the sun reaches a place on a face, from none to 1.
fn sunlight(world: vec3<f32>, normal: vec3<f32>) -> f32 {
    let facing = dot(normal, globals.sun);
    if facing <= 0.0 || globals.sun.z <= 0.0 {
        return 0.0;
    }
    // Off the face a little, more where light grazes it, or it would shade itself.
    let off = normal * globals.texel * (1.0 + 2.0 * (1.0 - facing));
    let seen = (globals.light * vec4(world + off, 1.0)).xyz;
    let at = vec2(0.5 + 0.5 * seen.x, 0.5 - 0.5 * seen.y);
    if any(at < vec2(0.0)) || any(at > vec2(1.0)) {
        return 1.0;
    }
    // Further than the map goes is still behind all that is in it.
    let depth = min(seen.z, 1.0);
    let step = 1.0 / f32(textureDimensions(sun_map).x);
    var light = 0.0;
    for (var x = -1; x <= 1; x++) {
        for (var y = -1; y <= 1; y++) {
            let beside = at + vec2(f32(x), f32(y)) * step;
            light += textureSampleCompareLevel(sun_map, sun_sampler, beside, depth);
        }
    }
    return light / 9.0;
}

// What the sun sees, for the map.
@vertex
fn sun_vertex(in: Vertex) -> Fragment {
    var out = project(in);
    out.clip = globals.light * vec4(in.position, 1.0);
    if is_left_out(in) {
        out.clip = NOWHERE;
    }
    return out;
}

@fragment
fn sun_face(in: Fragment) {
    // Light goes through glass.
    if is_glass(in.material) {
        discard;
    }
}

// How dark a shadow drawn over something else is.
fn corner_within(i: u32) -> vec2<f32> {
    let two = globals.within[i / 2u];
    return select(two.zw, two.xy, i % 2u == 0u);
}

// Whether a place is inside those corners.
fn is_within(at: vec2<f32>) -> bool {
    let count = u32(globals.only_shadows);
    var inside = false;
    for (var i = 0u; i < count; i++) {
        let a = corner_within(i);
        let b = corner_within((i + 1u) % count);
        if (a.y > at.y) != (b.y > at.y) && at.x < a.x + (b.x - a.x) * (at.y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
    }
    return inside;
}

fn shadow_alone(in: Fragment) -> vec4<f32> {
    if globals.only_shadows > 0.0 && !is_within(in.world.xy) {
        return vec4(0.0);
    }
    let shade = 1.0 - sunlight(in.world, in.normal);
    return vec4(0.0, 0.0, 0.0, shade * select(0.24, 0.45, is_dark()));
}

// Level ground that shows only the shadows on it.
@vertex
fn ground_vertex(@builtin(vertex_index) i: u32) -> Fragment {
    let corner = vec2(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    let at = vec3(globals.ground.xy + corner * globals.ground.w, globals.ground.z);
    return project(Vertex(at, vec3(0.0, 0.0, 1.0), 0u, 0u));
}

@fragment
fn ground(in: Fragment) -> @location(0) vec4<f32> {
    let shadow = shadow_alone(in);
    if shadow.a <= 0.0 || globals.sun.z <= 0.0 {
        discard;
    }
    return shadow;
}

// Outside every view, so that what has all its corners here is not drawn.
const NOWHERE: vec4<f32> = vec4(2.0, 2.0, 2.0, 1.0);

// Whether the view does not show it.
fn is_left_out(in: Vertex) -> bool {
    return (in.skip & (globals.style >> 6u)) != 0u;
}

fn project(in: Vertex) -> Fragment {
    var out: Fragment;
    out.clip = globals.view_projection * vec4(in.position, 1.0);
    if is_left_out(in) {
        out.clip = NOWHERE;
    }
    out.normal = in.normal;
    out.world = in.position;
    out.material = in.material & 0x9fffffffu;
    out.hatch = in.skip >> 24u;
    out.paint = ((in.material >> 30u) & 1u) | ((in.material >> 28u) & 2u);
    return out;
}

@vertex
fn vertex(in: Vertex) -> Fragment {
    return project(in);
}

// A colour that only shadows change.
fn shaded(base: vec3<f32>, in: Fragment) -> vec4<f32> {
    if !has_shadows() {
        return vec4(base, 1.0);
    }
    let least = select(0.78, 0.6, is_flat() && is_dark());
    return vec4(base * mix(least, 1.0, sunlight(in.world, in.normal)), 1.0);
}

fn lit(base: vec3<f32>, in: Fragment) -> vec4<f32> {
    if (globals.style & 4u) != 0u {
        return shaded(base, in);
    }
    let to_eye = normalize(globals.eye - in.world);
    if has_shadows() {
        let sun = sunlight(in.world, in.normal) * max(dot(in.normal, globals.sun), 0.0);
        let sky = 0.06 * in.normal.z;
        let light = 0.50 + sky + 0.40 * sun + 0.10 * abs(dot(in.normal, to_eye));
        return vec4(base * light, 1.0);
    }
    let sun = max(dot(in.normal, normalize(vec3(-0.4, -0.7, 0.9))), 0.0);
    let light = 0.55 + 0.3 * sun + 0.15 * abs(dot(in.normal, to_eye));
    return vec4(base * light, 1.0);
}

// The colour of a material, between 0 and 1.
fn colour_of(material: u32) -> vec3<f32> {
    var colours = array(
        vec3(0.90, 0.89, 0.86), // wall
        vec3(0.97, 0.97, 0.97), // frame
        vec3(0.72, 0.53, 0.36), // leaf
        vec3(0.62, 0.80, 0.90), // glass
        vec3(0.80, 0.78, 0.74), // floor
        vec3(0.66, 0.48, 0.42), // roof
        vec3(0.95, 0.95, 0.93), // ceiling
    );
    if (material & 0x80000000u) != 0u {
        let parts = vec3(material >> 16u, material >> 8u, material) & vec3(0xffu);
        return vec3<f32>(parts) / 255.0;
    }
    return colours[min(material, 6u)];
}

@fragment
fn face(in: Fragment) -> @location(0) vec4<f32> {
    if is_cut_away(in.clip) {
        discard;
    }
    let at = laid_out(in.world + globals.hatching.xyz, in.normal);
    let right = dpdx(at);
    let down = dpdy(at);
    let colour = plain_face(in);
    if globals.only_shadows > 0.0 {
        return colour;
    }
    var line = 0.0;
    if in.hatch != 0u && globals.hatching.w > 0.0 && abs(in.normal.z) < 0.999 {
        line = hatched(in.hatch, at, right, down);
    }
    var ink = colour.rgb * 0.45;
    if is_flat() {
        ink = select(vec3(0.42), vec3(0.62, 0.64, 0.68), is_dark());
    }
    return faded(vec4(mix(colour.rgb, ink, line), colour.a), in);
}

// How much of a pixel the lines of a pattern cover, at a place on a face that
// changes by so much to the next pixel either way.
fn hatched(number: u32, at: vec2<f32>, right: vec2<f32>, down: vec2<f32>) -> f32 {
    let what = hatches[number];
    // Those that are not real have their sizes in millimetres on paper.
    let unit = select(globals.hatching.w, 1.0, what.z > 0.0);
    let width = max(globals.per_mm / 4.0, 1.0);
    var row = u32(what.x);
    var most = 0.0;
    var closest = 0.0;
    for (var i = 0u; i < u32(what.y); i++) {
        let a = hatches[row];
        let b = hatches[row + 1u];
        let dashes = u32(b.w);
        let first = row + 2u;
        row = first + (dashes + 3u) / 4u;
        let way = a.xy;
        let beside = vec2(-way.y, way.x);
        let apart = a.z * unit;
        // How large a pixel is across the lines and along them.
        let pixel = max(length(vec2(dot(right, beside), dot(down, beside))), 1.0e-7);
        closest = max(closest, pixel / apart);
        let out = dot(at, beside) - a.w * unit;
        let k = round(out / apart);
        var cover = clamp(0.5 * width + 0.5 - abs(out - k * apart) / pixel, 0.0, 1.0);
        if cover <= 0.0 {
            continue;
        }
        if dashes > 0u {
            let step = b.z * unit;
            let along = dot(at, way) - (b.x + k * b.y) * unit;
            let on = along - floor(along / step) * step;
            let grain = max(length(vec2(dot(right, way), dot(down, way))), 1.0e-7);
            var so_far = 0.0;
            var part = 0.0;
            for (var d = 0u; d < dashes; d++) {
                let dash = hatches[first + d / 4u][d % 4u] * unit;
                if dash >= 0.0 {
                    // Dots are as long as they are wide.
                    let half = 0.5 * max(dash, width * grain);
                    let middle = so_far + half;
                    let off = abs(on - middle);
                    let near = min(off, step - off);
                    part = max(part, clamp((half - near) / grain + 0.5, 0.0, 1.0));
                }
                so_far += abs(dash);
            }
            cover *= part;
        }
        most = max(most, cover);
    }
    // They would only be grey closer together than this. All of it goes at
    // once, as some of it would look like another.
    return most * (1.0 - smoothstep(0.22, 0.4, closest));
}

fn plain_face(in: Fragment) -> vec4<f32> {
    let at = flattened(in);
    // How much of the pattern one pixel covers.
    let blur = max(fwidth(at), vec2(0.0002));
    if globals.only_shadows > 0.0 {
        if is_glass(in.material) {
            discard;
        }
        return shadow_alone(in);
    }
    if is_real() {
        if is_glass(in.material) {
            discard;
        }
        return vec4(real(in, at, blur), 1.0);
    }
    if is_flat() {
        // Glass keeps a tint, so that windows read at a glance.
        let glass = is_glass(in.material);
        if is_dark() {
            return shaded(select(vec3(0.130, 0.138, 0.155), vec3(0.17, 0.25, 0.33), glass), in);
        }
        return shaded(select(vec3(1.0), vec3(0.87, 0.93, 0.97), glass), in);
    }
    let colour = colour_of(in.material);
    if (in.material & 0x80000000u) != 0u {
        return lit(pow(colour, vec3(0.9)), in);
    }
    return lit(colour, in);
}

// What things look like close to. Lengths are in metres, and every size that
// repeats goes into 3.6, so that patterns stay put wherever the scene is.

// A place on a face, across and up it.
fn flattened(in: Fragment) -> vec2<f32> {
    return laid_out(in.world + globals.origin.xyz, in.normal);
}

fn laid_out(at: vec3<f32>, normal: vec3<f32>) -> vec2<f32> {
    let n = normalize(normal);
    if abs(n.z) > 0.999 {
        return at.xy;
    }
    let across = normalize(vec3(-n.y, n.x, 0.0));
    return vec2(dot(at, across), dot(at, cross(n, across)));
}

// Between 0 and 1, the same each time for the same whole numbers.
fn chance(cell: vec2<f32>) -> f32 {
    let p = fract(cell * vec2(0.1031, 0.1137) + 0.17);
    let q = p + dot(p, p.yx + 33.33);
    return fract((q.x + q.y) * q.x * 7.31);
}

// The same, going smoothly from one to the next.
fn noise(at: vec2<f32>) -> f32 {
    let cell = floor(at);
    let part = at - cell;
    let t = part * part * (3.0 - 2.0 * part);
    let low = mix(chance(cell), chance(cell + vec2(1.0, 0.0)), t.x);
    let high = mix(chance(cell + vec2(0.0, 1.0)), chance(cell + vec2(1.0, 1.0)), t.x);
    return mix(low, high, t.y);
}

// Noise about nothing, gone where it is too fine to see.
fn grain(at: vec2<f32>, size: vec2<f32>, blur: vec2<f32>) -> f32 {
    let fine = max(blur.x / size.x, blur.y / size.y);
    return (noise(at / size) - 0.5) * (1.0 - smoothstep(0.4, 1.0, fine));
}

// How much of a pixel is on a joint, where they are so far apart and so wide.
fn joint(at: f32, apart: f32, wide: f32, blur: f32) -> f32 {
    let off = abs(fract(at / apart + 0.5) - 0.5) * apart;
    let soft = max(blur, 0.001);
    let near = 1.0 - smoothstep(wide * 0.5 - soft * 0.5, wide * 0.5 + soft * 0.5, off);
    // Only its share of the whole when they run together.
    return mix(near, wide / apart, smoothstep(0.25, 0.7, blur / apart));
}

// Pieces of a size laid in courses, each course half a piece along from the
// last. Gives how far each differs from the rest, and how much is joint.
fn courses(at: vec2<f32>, size: vec2<f32>, wide: f32, blur: vec2<f32>, half: f32) -> vec2<f32> {
    let row = floor(at.y / size.y);
    let x = at.x + (row - 2.0 * floor(row * 0.5)) * half * size.x;
    let fine = smoothstep(0.3, 0.9, max(blur.x / size.x, blur.y / size.y));
    let own = (chance(vec2(floor(x / size.x), row)) - 0.5) * (1.0 - fine);
    let gap = max(joint(x, size.x, wide, blur.x), joint(at.y, size.y, wide, blur.y));
    return vec2(own, gap);
}

// What a material is made to look like, and how much it shines.
fn patterned(material: u32, at: vec2<f32>, blur: vec2<f32>) -> vec4<f32> {
    // For wall, frame, leaf, glass, floor, roof and ceiling.
    var usual = array(1u, 0u, 6u, 11u, 2u, 9u, 1u);
    var texture = (material >> 24u) & 0x7fu;
    if (material & 0x80000000u) == 0u {
        texture = usual[min(material, 6u)];
    }
    let base = colour_of(material);
    let mortar = vec3(0.74, 0.72, 0.68);
    switch texture {
        case 1u: {
            let rough = grain(at, vec2(0.6), blur) * 0.04 + grain(at, vec2(0.012), blur) * 0.05;
            return vec4(base * (1.0 + rough), 0.0);
        }
        case 2u: {
            let blotch = grain(at, vec2(0.9), blur) * 0.12 + grain(at, vec2(0.15), blur) * 0.07;
            return vec4(base * (1.0 + blotch + grain(at, vec2(0.01), blur) * 0.10), 0.05);
        }
        case 3u: {
            let c = courses(at, vec2(0.225, 0.075), 0.010, blur, 0.5);
            let brick = base * (1.0 + c.x * 0.36 + grain(at, vec2(0.012), blur) * 0.18);
            return vec4(mix(brick, mortar, c.y), 0.0);
        }
        case 4u: {
            let c = courses(at, vec2(0.45, 0.225), 0.010, blur, 0.5);
            let block = base * (1.0 + c.x * 0.12 + grain(at, vec2(0.010), blur) * 0.16);
            return vec4(mix(block, mortar * 0.92, c.y), 0.0);
        }
        case 5u: {
            let c = courses(at, vec2(0.6, 0.3), 0.006, blur, 0.5);
            let veins = grain(at, vec2(0.25, 0.08), blur) * 0.12 + grain(at, vec2(0.02), blur) * 0.06;
            return vec4(mix(base * (1.0 + c.x * 0.16 + veins), base * 0.62, c.y), 0.03);
        }
        case 6u: {
            let lines = grain(at, vec2(0.012, 0.9), blur) * 0.22 + grain(at, vec2(0.05, 1.8), blur) * 0.16;
            return vec4(base * (1.0 + lines), 0.12);
        }
        case 7u: {
            // Long boards, across walls and along floors.
            let c = courses(at, vec2(3.6, 0.15), 0.005, blur, 0.5);
            let own = vec2(at.x, at.y + c.x * 7.0);
            let lines = grain(own, vec2(0.9, 0.010), blur) * 0.20;
            return vec4(mix(base * (1.0 + c.x * 0.26 + lines), base * 0.35, c.y), 0.08);
        }
        case 8u: {
            let c = courses(at, vec2(0.3, 0.3), 0.004, blur, 0.0);
            return vec4(mix(base * (1.0 + c.x * 0.05), base * 0.66, c.y), 0.35);
        }
        case 9u: {
            let size = vec2(0.3, 0.2);
            let c = courses(at, size, 0.006, blur, 0.5);
            // Each lies on the one below, so it is darkest just under an edge.
            let up = fract(at.y / size.y);
            let lap = mix(0.86 + 0.2 * (1.0 - up), 0.96, smoothstep(0.3, 0.9, blur.y / size.y));
            let tile = base * lap * (1.0 + c.x * 0.28);
            return vec4(mix(tile, base * 0.45, c.y), 0.06);
        }
        case 10u: {
            return vec4(base * (1.0 + grain(at, vec2(0.6, 0.004), blur) * 0.08), 0.7);
        }
        case 12u, 15u: {
            // Ground is drawn paler in other styles than grass ever is.
            let green = select(base, base * vec3(0.72, 0.82, 0.62), texture == 15u);
            let clumps = grain(at, vec2(1.8), blur) * 0.22 + grain(at, vec2(0.2), blur) * 0.22;
            let blades = grain(at, vec2(0.02), blur) * 0.5;
            return vec4(green * (1.0 + clumps + blades), 0.0);
        }
        case 13u: {
            let stones = grain(at, vec2(0.025), blur) * 0.55 + grain(at, vec2(0.06), blur) * 0.3;
            return vec4(base * (1.0 + stones), 0.0);
        }
        case 14u: {
            return vec4(base * (1.0 + grain(at, vec2(0.006), blur) * 0.4), 0.0);
        }
        default: {
            return vec4(base, 0.04);
        }
    }
}

// The sky in a direction, with the ground under it.
fn sky_in(way: vec3<f32>) -> vec3<f32> {
    let up = way.z;
    let sky = mix(vec3(0.86, 0.91, 0.96), vec3(0.40, 0.61, 0.86), smoothstep(0.0, 0.7, up));
    let land = mix(vec3(0.74, 0.75, 0.73), vec3(0.62, 0.63, 0.60), smoothstep(0.0, 0.6, -up));
    return mix(land, sky, smoothstep(-0.015, 0.015, up));
}

fn to_light(colour: vec3<f32>) -> vec3<f32> {
    return pow(max(colour, vec3(0.0)), vec3(2.2));
}

fn from_light(light: vec3<f32>) -> vec3<f32> {
    return pow(clamp(light, vec3(0.0), vec3(1.0)), vec3(1.0 / 2.2));
}

// Towards the sun, or where it is taken to be if none is set.
fn sunwards() -> vec3<f32> {
    if has_shadows() {
        return globals.sun;
    }
    return normalize(vec3(-0.4, -0.7, 0.9));
}

fn sun_on(in: Fragment) -> f32 {
    if has_shadows() {
        return sunlight(in.world, in.normal);
    }
    return 1.0;
}

// A face under the sun and the sky.
fn real(in: Fragment, at: vec2<f32>, blur: vec2<f32>) -> vec3<f32> {
    let made = patterned(in.material, at, blur);
    let n = normalize(in.normal);
    let to_eye = normalize(globals.eye - in.world);
    let sun = sunwards();
    let direct = sun_on(in) * max(dot(n, sun), 0.0);
    let around = mix(vec3(0.34, 0.32, 0.30), vec3(0.50, 0.55, 0.62), 0.5 + 0.5 * n.z);
    var light = to_light(made.rgb) * (around + vec3(0.86, 0.82, 0.74) * direct);
    // More of the sky shows in it the flatter it is looked along.
    let graze = pow(1.0 - clamp(dot(n, to_eye), 0.0, 1.0), 5.0);
    let mirrored = to_light(sky_in(reflect(-to_eye, n)));
    light = mix(light, mirrored * mix(vec3(1.0), made.rgb, 0.6), made.a * (0.25 + 0.6 * graze));
    let glint = pow(max(dot(n, normalize(sun + to_eye)), 0.0), 60.0);
    return from_light(light + glint * made.a * 0.6 * direct);
}

// Glass, over all that is behind it.
@fragment
fn glass(in: Fragment) -> @location(0) vec4<f32> {
    if is_cut_away(in.clip) {
        discard;
    }
    if !is_glass(in.material) {
        discard;
    }
    let n = normalize(in.normal);
    let to_eye = normalize(globals.eye - in.world);
    let graze = pow(1.0 - abs(dot(n, to_eye)), 4.0);
    let mirrored = sky_in(reflect(-to_eye, n));
    let colour = mix(colour_of(in.material) * 0.75, mirrored, 0.35 + 0.6 * graze);
    let glint = pow(max(dot(n, normalize(sunwards() + to_eye)), 0.0), 200.0) * sun_on(in);
    return vec4(colour + glint, clamp(0.28 + 0.6 * graze + glint, 0.0, 1.0));
}

// The sky behind everything.
@vertex
fn backdrop_vertex(@builtin(vertex_index) i: u32) -> Fragment {
    let corner = vec2(f32(i & 1u), f32(i >> 1u)) * 2.0 - 1.0;
    var out: Fragment;
    out.clip = vec4(corner, 0.5, 1.0);
    // Somewhere that this corner of the image looks at.
    let there = globals.inverse * vec4(corner, 1.0, 1.0);
    out.world = there.xyz / there.w;
    out.normal = vec3(0.0, 0.0, 1.0);
    return out;
}

@fragment
fn backdrop(in: Fragment) -> @location(0) vec4<f32> {
    return vec4(sky_in(normalize(in.world - globals.eye)), 1.0);
}

@fragment
fn selected_face(in: Fragment) -> @location(0) vec4<f32> {
    if is_cut_away(in.clip) {
        discard;
    }
    if is_flat() {
        if is_dark() {
            return shaded(vec3(0.16, 0.32, 0.56), in);
        }
        return shaded(vec3(0.66, 0.80, 0.99), in);
    }
    return lit(vec3(0.35, 0.62, 0.98), in);
}

@vertex
fn edge_vertex(in: Vertex) -> Fragment {
    var out = project(in);
    // Depth is reversed, so this pulls edges just in front of their own faces.
    out.clip.z *= 1.0005;
    return out;
}

// An edge of something selected that has no faces to show it by.
@fragment
fn selected_edge(in: Fragment) -> @location(0) vec4<f32> {
    if is_edge_cut_away(in.clip) {
        discard;
    }
    return vec4(0.16, 0.48, 0.98, 1.0);
}

// The sun's way across the sky.
@fragment
fn sky(in: Fragment) -> @location(0) vec4<f32> {
    return vec4(0.95, 0.62, 0.12, 1.0);
}

@fragment
fn edge(in: Fragment) -> @location(0) vec4<f32> {
    if is_edge_cut_away(in.clip) {
        discard;
    }
    return edge_colour(in);
}

fn edge_colour(in: Fragment) -> vec4<f32> {
    var ink = vec3(0.23, 0.25, 0.28);
    if is_flat() && is_dark() {
        ink = vec3(0.74, 0.77, 0.82);
    }
    // Where faces have the colour, edges of the same would be lost on them.
    let has_colour = (in.material & 0x80000000u) != 0u;
    if has_colour && (is_flat() || (in.paint & 2u) != 0u) {
        ink = colour_of(in.material);
        if is_dark() {
            ink = mix(ink, vec3(1.0), 0.35);
        }
    }
    return faded(vec4(ink, 1.0), in);
}

// Edges with a width or a pattern. Each is a strip of two triangles as wide on
// the screen wherever it is.

struct Marks {
    // The length of them all in millimetres, and how many there are.
    all: vec4<f32>,
    lengths: array<vec4<f32>, 8>,
}

@group(1) @binding(2) var<uniform> patterns: array<Marks, 255>;

struct Stroke {
    // The width is last.
    @location(0) start: vec4<f32>,
    // How far along a curve it starts is last.
    @location(1) end: vec4<f32>,
    // The material, the views that leave it out, and the pattern.
    @location(2) what: vec3<u32>,
}

struct StrokeFragment {
    @builtin(position) clip: vec4<f32>,
    // In millimetres on the screen, from where dashes start.
    @location(0) @interpolate(linear) along: f32,
    @location(1) @interpolate(flat) material: u32,
    @location(2) @interpolate(flat) paint: u32,
    @location(3) @interpolate(flat) pattern: u32,
}

// Nearer the eye than this, or behind it, lines have no place on the screen.
const NEAREST: f32 = 0.01;

@vertex
fn stroke_vertex(@builtin(vertex_index) i: u32, in: Stroke) -> StrokeFragment {
    var out: StrokeFragment;
    let ends = array(
        globals.view_projection * vec4(in.start.xyz, 1.0),
        globals.view_projection * vec4(in.end.xyz, 1.0),
    );
    let left_out = (in.what.y & (globals.style >> 6u)) != 0u;
    if left_out || max(ends[0].w, ends[1].w) <= NEAREST {
        out.clip = NOWHERE;
        return out;
    }
    // Only as much of it as is in front of the eye.
    let reach = (NEAREST - ends[0].w) / (ends[1].w - ends[0].w);
    let from_ = select(0.0, reach, ends[0].w < NEAREST);
    let to_ = select(1.0, reach, ends[1].w < NEAREST);
    let a = mix(ends[0], ends[1], from_);
    let b = mix(ends[0], ends[1], to_);
    let half_size = globals.size * 0.5;
    let between = (b.xy / b.w - a.xy / a.w) * half_size;
    let length = length(between);
    let way = select(vec2(1.0, 0.0), between / max(length, 1e-6), length > 1e-6);
    let half_width = max(in.start.w * globals.per_mm, 1.0) * 0.5;

    let is_end = (i & 1u) == 1u;
    let side = f32(i >> 1u) * 2.0 - 1.0;
    // Solid ones go on a little, so that corners are filled.
    let on = select(0.0, half_width, in.what.z == 0u);
    let off = vec2(-way.y, way.x) * side * half_width + way * select(-on, on, is_end);
    var clip = select(a, b, is_end);
    clip = vec4(clip.xy + off / half_size * clip.w, clip.zw);
    // As for thin ones.
    clip.z *= 1.0005;
    out.clip = clip;

    let metres = max(distance(in.start.xyz, in.end.xyz), 1e-6);
    let pixels = length / max(metres * (to_ - from_), 1e-6);
    let before = (in.end.w + metres * from_) * pixels;
    out.along = (before + select(0.0, length, is_end)) / globals.per_mm;
    out.material = in.what.x & 0x9fffffffu;
    out.paint = ((in.what.x >> 30u) & 1u) | ((in.what.x >> 28u) & 2u);
    out.pattern = in.what.z;
    return out;
}

@fragment
fn stroke(in: StrokeFragment) -> @location(0) vec4<f32> {
    if is_edge_cut_away(in.clip) {
        discard;
    }
    if in.pattern > 0u {
        let marks = &patterns[in.pattern - 1u];
        let total = (*marks).all.x;
        var at = in.along - floor(in.along / total) * total;
        for (var i = 0u; i < u32((*marks).all.y); i++) {
            let length = (*marks).lengths[i / 4u][i % 4u];
            if at < length {
                if i % 2u == 1u {
                    discard;
                }
                break;
            }
            at -= length;
        }
    }
    return edge_colour(Fragment(in.clip, vec3(0.0), vec3(0.0), in.material, in.paint, 0u));
}

// Points of a scan, each a small square that stays the same size on the screen.

const POINT: f32 = 3.0;

struct Dot {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec3<f32>,
}

@vertex
fn dot_vertex(
    @builtin(vertex_index) i: u32,
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
) -> Dot {
    var clip = globals.view_projection * vec4(position, 1.0);
    let corner = vec2(f32(i & 1u), f32(i >> 1u)) - 0.5;
    clip = vec4(clip.xy + corner * 2.0 * POINT / globals.size * clip.w, clip.zw);
    return Dot(clip, color.rgb);
}

@fragment
fn dot_face(in: Dot) -> @location(0) vec4<f32> {
    if is_cut_away(in.clip) {
        discard;
    }
    return vec4(in.color, 1.0);
}

// Copies the finished image into the host's render pass.

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

struct Copy {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn copy_vertex(@builtin(vertex_index) i: u32) -> Copy {
    let corner = vec2(f32((i << 1u) & 2u), f32(i & 2u));
    return Copy(vec4(corner * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0), corner);
}

@fragment
fn copy(in: Copy) -> @location(0) vec4<f32> {
    return textureSample(image, image_sampler, in.uv);
}
