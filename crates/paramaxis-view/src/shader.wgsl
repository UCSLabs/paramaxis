struct Globals {
    view_projection: mat4x4<f32>,
    eye: vec3<f32>,
    // 1 for white with black edges, 2 more if that is dark, and 4 more for
    // colours without light.
    style: u32,
    // Of the image, in pixels.
    size: vec2<f32>,
}

@group(0) @binding(0) var<uniform> globals: Globals;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) material: u32,
}

struct Fragment {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) material: u32,
}

fn is_flat() -> bool {
    return (globals.style & 1u) != 0u;
}

fn is_dark() -> bool {
    return (globals.style & 2u) != 0u;
}

fn project(in: Vertex) -> Fragment {
    var out: Fragment;
    out.clip = globals.view_projection * vec4(in.position, 1.0);
    out.normal = in.normal;
    out.world = in.position;
    out.material = in.material;
    return out;
}

@vertex
fn vertex(in: Vertex) -> Fragment {
    return project(in);
}

fn lit(base: vec3<f32>, in: Fragment) -> vec4<f32> {
    if (globals.style & 4u) != 0u {
        return vec4(base, 1.0);
    }
    let to_eye = normalize(globals.eye - in.world);
    let sun = max(dot(in.normal, normalize(vec3(-0.4, -0.7, 0.9))), 0.0);
    let light = 0.55 + 0.3 * sun + 0.15 * abs(dot(in.normal, to_eye));
    return vec4(base * light, 1.0);
}

@fragment
fn face(in: Fragment) -> @location(0) vec4<f32> {
    var colours = array(
        vec3(0.90, 0.89, 0.86), // wall
        vec3(0.97, 0.97, 0.97), // frame
        vec3(0.72, 0.53, 0.36), // leaf
        vec3(0.62, 0.80, 0.90), // glass
        vec3(0.80, 0.78, 0.74), // floor
        vec3(0.66, 0.48, 0.42), // roof
        vec3(0.95, 0.95, 0.93), // ceiling
    );
    if is_flat() {
        // Glass keeps a tint, so that windows read at a glance.
        let glass = in.material == 3u;
        if is_dark() {
            return vec4(select(vec3(0.130, 0.138, 0.155), vec3(0.17, 0.25, 0.33), glass), 1.0);
        }
        return vec4(select(vec3(1.0), vec3(0.87, 0.93, 0.97), glass), 1.0);
    }
    if (in.material & 0x80000000u) != 0u {
        let parts = vec3(in.material >> 16u, in.material >> 8u, in.material) & vec3(0xffu);
        return lit(pow(vec3<f32>(parts) / 255.0, vec3(0.9)), in);
    }
    return lit(colours[min(in.material, 6u)], in);
}

@fragment
fn selected_face(in: Fragment) -> @location(0) vec4<f32> {
    if is_flat() {
        if is_dark() {
            return vec4(0.16, 0.32, 0.56, 1.0);
        }
        return vec4(0.66, 0.80, 0.99, 1.0);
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
    return vec4(0.16, 0.48, 0.98, 1.0);
}

@fragment
fn edge(in: Fragment) -> @location(0) vec4<f32> {
    if is_flat() && is_dark() {
        return vec4(0.74, 0.77, 0.82, 1.0);
    }
    return vec4(0.23, 0.25, 0.28, 1.0);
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
