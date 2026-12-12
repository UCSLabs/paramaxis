struct Globals {
    view_projection: mat4x4<f32>,
    eye: vec3<f32>,
    flat_style: u32,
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
    if globals.flat_style == 1u {
        // Glass keeps a tint, so that windows read at a glance.
        return vec4(select(vec3(1.0), vec3(0.87, 0.93, 0.97), in.material == 3u), 1.0);
    }
    if (in.material & 0x80000000u) != 0u {
        let parts = vec3(in.material >> 16u, in.material >> 8u, in.material) & vec3(0xffu);
        return lit(pow(vec3<f32>(parts) / 255.0, vec3(0.9)), in);
    }
    return lit(colours[min(in.material, 6u)], in);
}

@fragment
fn selected_face(in: Fragment) -> @location(0) vec4<f32> {
    if globals.flat_style == 1u {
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

@fragment
fn edge(in: Fragment) -> @location(0) vec4<f32> {
    return vec4(0.23, 0.25, 0.28, 1.0);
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
