use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use glam::{DVec3, Mat4, Vec2, Vec3};
use paramaxis_core::{ElementId, Patterns, PlacedCloud, SectionBox, Sight, VisualStyle};
use wgpu::util::DeviceExt;

use crate::scene::{Chunk, Vertex};
use crate::strokes::{Lines, Marks, Sorted, Stroke, Table};
use crate::{Projection, Scene};

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const BACKGROUND: wgpu::Color = wgpu::Color {
    r: 0.955,
    g: 0.965,
    b: 0.975,
    a: 1.0,
};

/// As [`BACKGROUND`], for light on dark.
const DARK_BACKGROUND: wgpu::Color = wgpu::Color {
    r: 0.130,
    g: 0.138,
    b: 0.155,
    a: 1.0,
};

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_projection: [[f32; 4]; 4],
    eye: [f32; 3],
    /// 1 to draw white faces with black edges, 2 more for light on dark, and 4
    /// more for colours that no light falls on.
    style: u32,
    /// Of the image, in pixels.
    size: [f32; 2],
    /// How many corners there are round the only shadows to draw, or 0 to draw
    /// everything.
    only_shadows: f32,
    /// How many of those a millimetre on paper is, where lines have a width.
    per_mm: f32,
    /// Back from the image to the scene.
    inverse: [[f32; 4]; 4],
    /// Where the scene's origin is, as far as patterns that repeat need to know,
    /// and then how far things fade that do.
    origin: [f32; 4],
    light: [[f32; 4]; 4],
    sun: [f32; 3],
    texel: f32,
    ground: [f32; 4],
    /// Those corners, two to each.
    within: [[f32; 4]; paramaxis_core::MOST_CROP_CORNERS / 2],
    /// Where the scene is, for patterns on faces, and how many metres there a
    /// millimetre on paper is, or 0 to draw none.
    hatching: [f32; 4],
    /// Where a section cuts further on.
    steps: [[f32; 4]; paramaxis_core::MOST_STEPS],
}

/// What a pass draws besides faces and edges, and how.
#[derive(Clone, Copy)]
struct Shades {
    see_through: bool,
    on_ground: bool,
    is_real: bool,
    has_sky: bool,
    has_edges: bool,
    has_dots: bool,
}

/// How far apart the same places in every pattern are, in metres. All their
/// sizes in the shader go into it.
const PERIOD: f64 = 3.6;

/// A sun that casts shadows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sunlight {
    /// Towards it, of unit length.
    pub direction: Vec3,
    /// How high ground that takes shadows is in the scene, if there is any.
    pub ground: Option<f32>,
}

/// How many texels the map of what the sun sees has each way.
const MAP: u32 = 4096;

/// The depth of everything as the sun sees it.
struct SunMap {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
    size: u32,
    /// What it was last drawn from, with the scene of then.
    drawn: Option<([[f32; 4]; 4], Sight)>,
}

/// Everything one image depends on.
#[derive(Debug, Clone)]
pub struct Frame {
    /// Which of the host's views this is. Each keeps an image of its own.
    pub key: u64,
    pub scene: Arc<Scene>,
    pub projection: Projection,
    pub selected: Arc<BTreeSet<ElementId>>,
    pub style: VisualStyle,
    /// Which parts of families it shows.
    pub sight: Sight,
    /// On a dark background.
    pub dark: bool,
    /// With no background at all, nor edges if those of the style are lines.
    pub on_paper: bool,
    /// What casts shadows, if anything does.
    pub sun: Option<Sunlight>,
    /// Draws nothing but those, and only inside an outline seen from above.
    pub only_shadows: Option<Arc<[Vec2]>>,
    /// Lines in the sky, as pairs of points.
    pub sky: Arc<Vec<[f32; 3]>>,
    /// How edges are drawn that have a pen or pattern.
    pub lines: Lines,
    /// Size in physical pixels.
    pub size: (u32, u32),
}

/// Draws a [`Scene`] into an antialiased image for each view, then copies that
/// image into the host's pass. Nothing is redrawn while a frame stays the same.
pub struct Renderer {
    format: wgpu::TextureFormat,
    faces: wgpu::RenderPipeline,
    selected_faces: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    backdrop: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    selected_edges: wgpu::RenderPipeline,
    strokes: wgpu::RenderPipeline,
    patterns_layout: wgpu::BindGroupLayout,
    /// What edges were last sorted by, with their patterns on the GPU.
    drawn_with: Option<(Lines, Table, wgpu::BindGroup)>,
    sky: wgpu::RenderPipeline,
    ground: wgpu::RenderPipeline,
    sunlit: wgpu::RenderPipeline,
    sun_layout: wgpu::BindGroupLayout,
    sun_map: SunMap,
    dots: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    globals_layout: wgpu::BindGroupLayout,
    /// Patterns on faces, with what they were last, and how many there were.
    hatches: wgpu::Buffer,
    hatched_with: Option<(Patterns, usize)>,
    /// The scene on the GPU, and its chunks by key.
    scene: Option<Arc<Scene>>,
    meshes: BTreeMap<u64, Mesh>,
    clouds: Vec<Cloud>,
    selected: Arc<BTreeSet<ElementId>>,
    highlights: Vec<Highlight>,
    views: HashMap<u64, View>,
}

/// One view's image and what it was last drawn from.
struct View {
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    target: Target,
    drawn: Option<Globals>,
    /// The scene that was drawn, and what was selected in it.
    from: Option<(Arc<Scene>, Arc<BTreeSet<ElementId>>, Lines)>,
    /// Lines in the sky, on the GPU.
    sky: Option<(Arc<Vec<[f32; 3]>>, wgpu::Buffer)>,
    used: bool,
}

struct Mesh {
    chunk: Arc<Chunk>,
    vertices: wgpu::Buffer,
    triangles: wgpu::Buffer,
    edges: Edges,
}

/// The edges of a mesh, with how many corners or lines each buffer has.
struct Edges {
    thin: (wgpu::Buffer, usize),
    /// Only those of things that are nothing but lines.
    loose: (wgpu::Buffer, usize),
    /// Those with a pen or pattern. The loose ones are first.
    strokes: (wgpu::Buffer, usize),
    loose_strokes: usize,
}

/// A point of a scan.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Dot {
    position: [f32; 3],
    color: [u8; 4],
}

/// A scan on the GPU. It is large, so it stays while views that do and do not
/// show it take turns.
struct Cloud {
    placed: PlacedCloud,
    origin: DVec3,
    within: Option<SectionBox>,
    dots: wgpu::Buffer,
    /// How many scenes have gone by without it. It is drawn if that is none.
    idle: u32,
}

/// How many scenes a scan is kept for after it is last shown.
const IDLE: u32 = 8;

/// Selected triangles of one chunk.
struct Highlight {
    chunk: u64,
    /// Indices of the corners, and how many there are.
    triangles: (wgpu::Buffer, usize),
    /// The same for things that are only lines.
    lines: (wgpu::Buffer, usize),
}

struct Target {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    image: wgpu::TextureView,
    copy_group: wgpu::BindGroup,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let mesh_layout = [wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32, 3 => Uint32],
        }];
        // Shared by both scene pipelines, so one bind group serves them.
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[0, 2].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }),
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
        });
        let sun_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sun"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let lit_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("lit scene"),
            bind_group_layouts: &[&globals_layout, &sun_layout],
            push_constant_ranges: &[],
        });
        // One for each point, drawn as two triangles.
        let dot_layout = [wgpu::VertexBufferLayout {
            array_stride: size_of::<Dot>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4],
        }];
        let patterns_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("line patterns"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let stroke_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("strokes"),
            bind_group_layouts: &[&globals_layout, &patterns_layout],
            push_constant_ranges: &[],
        });
        // The same for edges with a width.
        let stroke_buffer = [wgpu::VertexBufferLayout {
            array_stride: size_of::<Stroke>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Uint32x3],
        }];
        let pipeline = |vertex, fragment, topology, buffers: &[wgpu::VertexBufferLayout<'_>]| {
            let scene_pass = !buffers.is_empty();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: match fragment {
                    "face" | "selected_face" => Some(&lit_layout),
                    "stroke" => Some(&stroke_layout),
                    _ => scene_pass.then_some(&scene_layout),
                },
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: scene_pass.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: true,
                    // Equal too, so that highlights can go over the faces they match.
                    depth_compare: wgpu::CompareFunction::GreaterEqual,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: if scene_pass { SAMPLES } else { 1 },
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // An image may have nothing in places.
                        blend: (fragment == "copy")
                            .then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        use wgpu::PrimitiveTopology as Topology;
        let faces = pipeline("vertex", "face", Topology::TriangleList, &mesh_layout);
        let selected_faces = pipeline(
            "vertex",
            "selected_face",
            Topology::TriangleList,
            &mesh_layout,
        );
        let edges = pipeline("edge_vertex", "edge", Topology::LineList, &mesh_layout);
        let selected_edges = pipeline(
            "edge_vertex",
            "selected_edge",
            Topology::LineList,
            &mesh_layout,
        );
        let strokes = pipeline(
            "stroke_vertex",
            "stroke",
            Topology::TriangleStrip,
            &stroke_buffer,
        );
        let dots = pipeline(
            "dot_vertex",
            "dot_face",
            Topology::TriangleStrip,
            &dot_layout,
        );
        let sky = pipeline("edge_vertex", "sky", Topology::LineList, &mesh_layout);
        // Things blended over what is there already, without hiding each other.
        let over = |vertex, fragment, topology, buffers: &[wgpu::VertexBufferLayout<'_>], depth| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&lit_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: false,
                    depth_compare: depth,
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        use wgpu::CompareFunction::{Always, Greater};
        let ground = over(
            "ground_vertex",
            "ground",
            Topology::TriangleStrip,
            &[],
            Greater,
        );
        let glass = over(
            "vertex",
            "glass",
            Topology::TriangleList,
            &mesh_layout,
            Greater,
        );
        let backdrop = over(
            "backdrop_vertex",
            "backdrop",
            Topology::TriangleStrip,
            &[],
            Always,
        );
        let sunlit = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sun map"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("sun_vertex"),
                compilation_options: Default::default(),
                buffers: &mesh_layout,
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("sun_face"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview: None,
            cache: None,
        });
        let copy = pipeline("copy_vertex", "copy", Topology::TriangleStrip, &[]);

        Self {
            format,
            faces,
            selected_faces,
            glass,
            backdrop,
            edges,
            selected_edges,
            strokes,
            patterns_layout,
            drawn_with: None,
            sky,
            ground,
            sunlit,
            // As small as can be until there is a sun.
            sun_map: SunMap::new(device, &sun_layout, 1),
            sun_layout,
            dots,
            copy,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            globals_layout,
            hatches: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("patterns on faces"),
                size: (crate::hatching::ROWS * size_of::<[f32; 4]>()) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            hatched_with: None,
            scene: None,
            meshes: BTreeMap::new(),
            clouds: vec![],
            selected: Arc::default(),
            highlights: vec![],
            views: HashMap::new(),
        }
    }

    /// Brings the image up to date with `frame`.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) {
        let limit = device.limits().max_texture_dimension_2d;
        let size = (frame.size.0.clamp(1, limit), frame.size.1.clamp(1, limit));
        let current = self.views.get(&frame.key);
        if current.is_none_or(|v| v.target.size != size) {
            let view = self.create_view(device, size);
            self.views.insert(frame.key, view);
        }

        // Nothing seen through keeps off the sun.
        let sun = frame.sun.filter(|_| frame.style != VisualStyle::Wireframe);
        let (centre, radius) = (frame.scene.centre(), frame.scene.radius().max(1.0));
        let light = sun.map_or(Mat4::IDENTITY, |sun| {
            let up = match sun.direction.z.abs() > 0.99 {
                true => Vec3::Y,
                false => Vec3::Z,
            };
            let eye = centre + sun.direction * radius;
            Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, 2.0 * radius)
                * Mat4::look_to_rh(eye, -sun.direction, up)
        });
        if sun.is_some() && self.sun_map.size == 1 {
            self.sun_map = SunMap::new(device, &self.sun_layout, MAP.min(limit));
        }
        let ground = sun.and_then(|s| s.ground);
        let ground = ground.filter(|z| frame.projection.eye().z > *z);
        // Just under what stands on it. A low sun casts shadows a long way.
        let ground = ground.map(|z| [centre.x, centre.y, z - 0.01, radius * 12.0]);
        let view = Vec2::new(size.0 as f32, size.1 as f32);
        let matrix = frame.projection.matrix(view.x / view.y);
        let is_real = frame.style == VisualStyle::Realistic;
        let outline = frame.only_shadows.as_deref().unwrap_or_default();
        let outline = &outline[..outline.len().min(paramaxis_core::MOST_CROP_CORNERS)];
        let globals = Globals {
            view_projection: matrix.to_cols_array_2d(),
            eye: frame.projection.eye().to_array(),
            style: u32::from(!frame.style.is_colored())
                + 2 * u32::from(frame.dark)
                + 4 * u32::from(frame.style == VisualStyle::Consistent)
                + 8 * u32::from(frame.style == VisualStyle::Wireframe)
                + 16 * u32::from(sun.is_some())
                + 32 * u32::from(is_real)
                + 64 * frame.sight.bits(),
            size: view.to_array(),
            only_shadows: outline.len() as f32,
            per_mm: frame.lines.pixels,
            inverse: matrix.inverse().to_cols_array_2d(),
            origin: {
                // Every pattern repeats in this many metres.
                let o = frame.scene.origin().rem_euclid(DVec3::splat(PERIOD));
                o.as_vec3().extend(crate::fade()).to_array()
            },
            light: light.to_cols_array_2d(),
            sun: sun.map_or(Vec3::Z, |s| s.direction).to_array(),
            texel: 2.0 * radius / self.sun_map.size as f32,
            ground: ground.unwrap_or_default(),
            within: {
                let mut within = [[0.0; 4]; paramaxis_core::MOST_CROP_CORNERS / 2];
                for (i, at) in outline.iter().enumerate() {
                    within[i / 2][i % 2 * 2..][..2].copy_from_slice(&at.to_array());
                }
                within
            },
            hatching: {
                let is_shown = !frame.on_paper && !is_real && frame.only_shadows.is_none();
                let scale = frame.lines.pens.scale() as f32 / 1000.0;
                let from = frame.scene.hatched_from().as_vec3();
                from.extend(if is_shown { scale } else { 0.0 }).to_array()
            },
            steps: frame.projection.steps(view),
        };
        if let Some(view) = self.views.get_mut(&frame.key)
            && view.sky.as_ref().map(|(lines, _)| lines) != Some(&frame.sky)
        {
            view.drawn = None;
            let corner = |p: &[f32; 3]| Vertex {
                position: *p,
                normal: [0.0; 3],
                material: 0,
                skip: 0,
            };
            let corners: Vec<_> = frame.sky.iter().map(corner).collect();
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("sky"),
                contents: bytemuck::cast_slice(&corners),
                usage: wgpu::BufferUsages::VERTEX,
            });
            view.sky = Some((frame.sky.clone(), buffer));
        }
        let view = &self.views[&frame.key];
        let is_same = view.from.as_ref().is_some_and(|(scene, selected, lines)| {
            Arc::ptr_eq(scene, &frame.scene) && *selected == frame.selected && *lines == frame.lines
        });
        if view.drawn != Some(globals) || !is_same {
            // Only now, as several views of different scenes can be open, and
            // those that stay the same have no need of theirs.
            self.load(device, frame);
            let patterns = (frame.scene.patterns.clone(), crate::hatching::count());
            if self.hatched_with.as_ref() != Some(&patterns) {
                let table = crate::hatching::table(&patterns.0);
                queue.write_buffer(&self.hatches, 0, bytemuck::cast_slice(&table));
                self.hatched_with = Some(patterns);
            }
            let view = &self.views[&frame.key];
            queue.write_buffer(&view.globals, 0, bytemuck::bytes_of(&globals));
            let is_flat = matches!(frame.projection, Projection::Flat(_));
            let background = match (is_flat || !frame.style.is_colored(), frame.dark) {
                (true, false) => wgpu::Color::WHITE,
                (false, false) => BACKGROUND,
                // As dark as a dark plan, which is beside it.
                (_, true) => DARK_BACKGROUND,
            };
            let background = match frame.on_paper || frame.only_shadows.is_some() {
                true => wgpu::Color::TRANSPARENT,
                false => background,
            };
            let see_through = frame.style == VisualStyle::Wireframe;
            if sun.is_some() && self.sun_map.drawn != Some((globals.light, frame.sight)) {
                self.draw_sun_map(device, queue, view);
                self.sun_map.drawn = Some((globals.light, frame.sight));
            }
            let view = &self.views[&frame.key];
            let shades = Shades {
                see_through,
                on_ground: ground.is_some(),
                is_real,
                // The sky is only there to be seen by eye.
                has_sky: is_real && !is_flat,
                has_edges: frame.only_shadows.is_none() && (is_real || !frame.on_paper),
                has_dots: frame.only_shadows.is_none(),
            };
            self.draw_scene(device, queue, view, background, shades);
        }
        if let Some(view) = self.views.get_mut(&frame.key) {
            view.drawn = Some(globals);
            view.from = Some((
                frame.scene.clone(),
                frame.selected.clone(),
                frame.lines.clone(),
            ));
            view.used = true;
        }
    }

    /// Sends a frame's scene to the GPU, unless it is there.
    fn load(&mut self, device: &wgpu::Device, frame: &Frame) {
        let lines = &frame.lines;
        let same = |(held, ..): &(Lines, _, _)| {
            held.on_paper == lines.on_paper
                && (Arc::ptr_eq(&held.pens, &lines.pens) || held.pens == lines.pens)
        };
        // Shadows alone have no edges, so any will do.
        let will_do = |held| frame.only_shadows.is_some() || same(held);
        if !self.drawn_with.as_ref().is_some_and(will_do) {
            let table = Table::new(&lines.pens);
            let marks: Vec<Marks> = table.marks(lines.on_paper);
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("line patterns"),
                contents: bytemuck::cast_slice(&marks),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("line patterns"),
                layout: &self.patterns_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 2,
                    resource: buffer.as_entire_binding(),
                }],
            });
            for mesh in self.meshes.values_mut() {
                mesh.edges = Edges::new(device, &mesh.chunk, lines, &table);
            }
            self.drawn_with = Some((lines.clone(), table, group));
        }
        let uploaded = self.scene.as_ref();
        let is_new = uploaded.is_none_or(|scene| !Arc::ptr_eq(scene, &frame.scene));
        if is_new {
            self.upload(device, &frame.scene);
            self.scene = Some(frame.scene.clone());
            self.sun_map.drawn = None;
        }
        if is_new || self.selected != frame.selected {
            self.selected = frame.selected.clone();
            self.highlight(device);
        }
    }

    /// Frees the images of views not drawn since this was last called. Call
    /// it once each frame.
    pub fn trim(&mut self) {
        self.views.retain(|_, view| std::mem::take(&mut view.used));
    }

    fn create_view(&self, device: &wgpu::Device, size: (u32, u32)) -> View {
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &self.globals_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.hatches.as_entire_binding(),
                },
            ],
        });
        View {
            globals,
            globals_group,
            target: self.create_target(device, size),
            drawn: None,
            sky: None,
            from: None,
            used: true,
        }
    }

    /// Sends the chunks that are not on the GPU already.
    fn upload(&mut self, device: &wgpu::Device, scene: &Scene) {
        self.meshes.retain(|key, mesh| {
            let current = scene.chunks.get(key);
            current.is_some_and(|chunk| Arc::ptr_eq(chunk, &mesh.chunk))
        });
        for (key, chunk) in &scene.chunks {
            let Some((lines, table, _)) = &self.drawn_with else {
                continue;
            };
            let mesh = || Mesh::new(device, chunk.clone(), lines, table);
            self.meshes.entry(*key).or_insert_with(mesh);
        }
        self.clouds.iter_mut().for_each(|c| c.idle += 1);
        for placed in scene.clouds() {
            let mut held = self.clouds.iter_mut();
            let held = held.find(|c| {
                c.origin == scene.origin() && c.within == scene.within && c.placed == *placed
            });
            match held {
                Some(held) => held.idle = 0,
                None => {
                    let dots: Vec<Dot> = placed
                        .points()
                        .filter(|(p, z, _)| {
                            let within = scene.within.as_ref();
                            within.is_none_or(|b| b.holds([p.x, p.y, *z]))
                        })
                        .map(|(p, z, c)| Dot {
                            position: scene.locate(p, z).to_array(),
                            color: [c.r, c.g, c.b, 255],
                        })
                        .collect();
                    self.clouds.push(Cloud {
                        placed: placed.clone(),
                        origin: scene.origin(),
                        within: scene.within,
                        dots: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("scan"),
                            contents: bytemuck::cast_slice(&dots),
                            usage: wgpu::BufferUsages::VERTEX,
                        }),
                        idle: 0,
                    });
                }
            }
        }
        self.clouds.retain(|c| c.idle < IDLE);
    }

    fn highlight(&mut self, device: &wgpu::Device) {
        self.highlights.clear();
        if self.selected.is_empty() {
            return;
        }
        for (key, mesh) in &self.meshes {
            let triangles = mesh.chunk.triangles_of(&self.selected);
            let lines = mesh.chunk.lines_of(&self.selected);
            if triangles.is_empty() && lines.is_empty() {
                continue;
            }
            let indices = |contents: &[u32]| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("highlight"),
                    contents: bytemuck::cast_slice(contents),
                    usage: wgpu::BufferUsages::INDEX,
                })
            };
            self.highlights.push(Highlight {
                chunk: *key,
                triangles: (indices(&triangles), triangles.len()),
                lines: (indices(&lines), lines.len()),
            });
        }
    }

    /// Draws how far from the sun everything is.
    fn draw_sun_map(&self, device: &wgpu::Device, queue: &wgpu::Queue, view: &View) {
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sun map"),
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.sun_map.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &view.globals_group, &[]);
            pass.set_pipeline(&self.sunlit);
            for mesh in self.meshes.values() {
                mesh.draw(&mut pass, &mesh.triangles, mesh.chunk.triangles.len());
            }
        }
        queue.submit([encoder.finish()]);
    }

    fn draw_scene(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view: &View,
        background: wgpu::Color,
        shades: Shades,
    ) {
        let target = &view.target;
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: Some(&target.image),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(background),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &view.globals_group, &[]);
            pass.set_bind_group(1, &self.sun_map.group, &[]);
            if shades.has_sky {
                pass.set_pipeline(&self.backdrop);
                pass.draw(0..4, 0..1);
            }
            if !shades.see_through {
                pass.set_pipeline(&self.faces);
                for mesh in self.meshes.values() {
                    mesh.draw(&mut pass, &mesh.triangles, mesh.chunk.triangles.len());
                }
            }
            pass.set_pipeline(&self.selected_faces);
            for highlight in &self.highlights {
                let mesh = &self.meshes[&highlight.chunk];
                let (indices, count) = &highlight.triangles;
                mesh.draw(&mut pass, indices, *count);
            }
            if shades.on_ground {
                pass.set_pipeline(&self.ground);
                pass.draw(0..4, 0..1);
            }
            pass.set_pipeline(&self.edges);
            for mesh in self.meshes.values().filter(|_| shades.has_edges) {
                let (indices, count) = match shades.is_real {
                    true => &mesh.edges.loose,
                    false => &mesh.edges.thin,
                };
                mesh.draw(&mut pass, indices, *count);
            }
            if let Some((_, _, patterns)) = &self.drawn_with
                && shades.has_edges
            {
                pass.set_pipeline(&self.strokes);
                pass.set_bind_group(1, patterns, &[]);
                for Mesh { edges, .. } in self.meshes.values() {
                    let count = match shades.is_real {
                        true => edges.loose_strokes,
                        false => edges.strokes.1,
                    };
                    if count > 0 {
                        pass.set_vertex_buffer(0, edges.strokes.0.slice(..));
                        pass.draw(0..4, 0..count as u32);
                    }
                }
                pass.set_bind_group(1, &self.sun_map.group, &[]);
            }
            pass.set_pipeline(&self.selected_edges);
            for highlight in &self.highlights {
                let mesh = &self.meshes[&highlight.chunk];
                let (indices, count) = &highlight.lines;
                mesh.draw(&mut pass, indices, *count);
            }
            if let Some((lines, buffer)) = view.sky.as_ref().filter(|(l, _)| !l.is_empty()) {
                pass.set_pipeline(&self.sky);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..lines.len() as u32, 0..1);
            }
            pass.set_pipeline(&self.dots);
            for cloud in self
                .clouds
                .iter()
                .filter(|c| shades.has_dots && c.idle == 0)
            {
                pass.set_vertex_buffer(0, cloud.dots.slice(..));
                pass.draw(0..4, 0..cloud.placed.cloud.len() as u32);
            }
            // Last, so that all that is behind it shows through.
            if shades.is_real {
                pass.set_pipeline(&self.glass);
                for mesh in self.meshes.values() {
                    mesh.draw(&mut pass, &mesh.triangles, mesh.chunk.triangles.len());
                }
            }
        }
        queue.submit([encoder.finish()]);
    }

    /// Copies a view's prepared image over the pass's current viewport.
    pub fn draw(&self, key: u64, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(view) = self.views.get(&key) {
            pass.set_pipeline(&self.copy);
            pass.set_bind_group(0, &view.target.copy_group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn create_target(&self, device: &wgpu::Device, size: (u32, u32)) -> Target {
        let texture = |label, format, sample_count, extra| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | extra,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let none = wgpu::TextureUsages::empty();
        let image = texture(
            "image",
            self.format,
            1,
            wgpu::TextureUsages::TEXTURE_BINDING,
        );
        Target {
            size,
            color: texture("color", self.format, SAMPLES, none),
            depth: texture("depth", DEPTH, SAMPLES, none),
            copy_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("copy"),
                layout: &self.copy.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&image),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }),
            image,
        }
    }
}

impl SunMap {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, size: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sun map"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sun map"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sun map"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            view,
            group,
            size,
            drawn: None,
        }
    }
}

impl Mesh {
    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, indices: &wgpu::Buffer, count: usize) {
        if count == 0 {
            return;
        }
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..count as u32, 0, 0..1);
    }

    fn new(device: &wgpu::Device, chunk: Arc<Chunk>, lines: &Lines, table: &Table) -> Self {
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh"),
                contents,
                usage,
            })
        };
        Self {
            vertices: buffer(
                bytemuck::cast_slice(&chunk.vertices),
                wgpu::BufferUsages::VERTEX,
            ),
            triangles: buffer(
                bytemuck::cast_slice(&chunk.triangles),
                wgpu::BufferUsages::INDEX,
            ),
            edges: Edges::new(device, &chunk, lines, table),
            chunk,
        }
    }
}

impl Edges {
    fn new(device: &wgpu::Device, chunk: &Chunk, lines: &Lines, table: &Table) -> Self {
        let sorted = Sorted::new(chunk, &lines.pens, table);
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("edges"),
                contents,
                usage,
            })
        };
        let corners = |indices: &[u32]| {
            let contents = bytemuck::cast_slice(indices);
            (buffer(contents, wgpu::BufferUsages::INDEX), indices.len())
        };
        let strokes = bytemuck::cast_slice(&sorted.strokes);
        Self {
            thin: corners(&sorted.thin),
            loose: corners(&sorted.thin_loose),
            strokes: (
                buffer(strokes, wgpu::BufferUsages::VERTEX),
                sorted.strokes.len(),
            ),
            loose_strokes: sorted.loose,
        }
    }
}
