use std::collections::BTreeSet;
use std::sync::Arc;

use glam::Vec2;
use paramaxis_core::ElementId;
use wgpu::util::DeviceExt;

use crate::scene::Vertex;
use crate::{Camera, Scene};

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const BACKGROUND: wgpu::Color = wgpu::Color {
    r: 0.955,
    g: 0.965,
    b: 0.975,
    a: 1.0,
};

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_projection: [[f32; 4]; 4],
    eye: [f32; 3],
    padding: u32,
}

/// Everything one image depends on.
#[derive(Debug, Clone)]
pub struct Frame {
    pub scene: Arc<Scene>,
    pub camera: Camera,
    pub selected: Arc<BTreeSet<ElementId>>,
    /// Size in physical pixels.
    pub size: (u32, u32),
}

/// Draws a [`Scene`] into its own antialiased image, then copies that image
/// into the host's pass. Nothing is redrawn while the frame stays the same.
pub struct Renderer {
    format: wgpu::TextureFormat,
    faces: wgpu::RenderPipeline,
    selected_faces: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    globals_group: wgpu::BindGroup,
    mesh: Option<Mesh>,
    highlight: Option<Highlight>,
    target: Option<Target>,
    drawn: Option<Globals>,
}

struct Mesh {
    scene: Arc<Scene>,
    vertices: wgpu::Buffer,
    triangles: wgpu::Buffer,
    lines: wgpu::Buffer,
}

struct Highlight {
    selected: Arc<BTreeSet<ElementId>>,
    triangles: wgpu::Buffer,
    count: u32,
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
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32],
        }];
        // Shared by both scene pipelines, so one bind group serves them.
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[&globals_layout],
            push_constant_ranges: &[],
        });
        let pipeline = |vertex, fragment, topology| {
            let scene_pass = topology != wgpu::PrimitiveTopology::TriangleStrip;
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: scene_pass.then_some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: if scene_pass { &mesh_layout } else { &[] },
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
                    targets: &[Some(format.into())],
                }),
                multiview: None,
                cache: None,
            })
        };
        use wgpu::PrimitiveTopology as Topology;
        let faces = pipeline("vertex", "face", Topology::TriangleList);
        let selected_faces = pipeline("vertex", "selected_face", Topology::TriangleList);
        let edges = pipeline("edge_vertex", "edge", Topology::LineList);
        let copy = pipeline("copy_vertex", "copy", Topology::TriangleStrip);

        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        Self {
            format,
            faces,
            selected_faces,
            edges,
            copy,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            globals,
            globals_group,
            mesh: None,
            highlight: None,
            target: None,
            drawn: None,
        }
    }

    /// Brings the image up to date with `frame`.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) {
        let limit = device.limits().max_texture_dimension_2d;
        let size = (frame.size.0.clamp(1, limit), frame.size.1.clamp(1, limit));
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            self.target = Some(self.create_target(device, size));
            self.drawn = None;
        }
        let uploaded = self.mesh.as_ref().map(|m| &m.scene);
        if uploaded.is_none_or(|scene| !Arc::ptr_eq(scene, &frame.scene)) {
            self.mesh = Some(Mesh::new(device, frame.scene.clone()));
            self.highlight = None;
            self.drawn = None;
        }
        let highlighted = self.highlight.as_ref().map(|h| &h.selected);
        if highlighted.is_none_or(|selected| **selected != *frame.selected) {
            let triangles = frame.scene.triangles_of(&frame.selected);
            self.highlight = Some(Highlight {
                selected: frame.selected.clone(),
                count: triangles.len() as u32,
                triangles: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("highlight"),
                    contents: bytemuck::cast_slice(&triangles),
                    usage: wgpu::BufferUsages::INDEX,
                }),
            });
            self.drawn = None;
        }

        let view = Vec2::new(size.0 as f32, size.1 as f32);
        let globals = Globals {
            view_projection: frame
                .camera
                .view_projection(view.x / view.y)
                .to_cols_array_2d(),
            eye: frame.camera.eye().to_array(),
            padding: 0,
        };
        if self.drawn != Some(globals) {
            queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
            self.draw_scene(device, queue);
            self.drawn = Some(globals);
        }
    }

    fn draw_scene(&self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let (Some(target), Some(mesh)) = (&self.target, &self.mesh) else {
            return;
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: Some(&target.image),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(BACKGROUND),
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
            if !mesh.scene.is_empty() {
                pass.set_bind_group(0, &self.globals_group, &[]);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                let count = |indices: &[u32]| indices.len() as u32;
                let mut passes = vec![
                    (&self.faces, &mesh.triangles, count(&mesh.scene.triangles)),
                    (&self.edges, &mesh.lines, count(&mesh.scene.lines)),
                ];
                if let Some(h) = self.highlight.as_ref().filter(|h| h.count > 0) {
                    passes.insert(1, (&self.selected_faces, &h.triangles, h.count));
                }
                for (pipeline, indices, count) in passes {
                    pass.set_pipeline(pipeline);
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..count, 0, 0..1);
                }
            }
        }
        queue.submit([encoder.finish()]);
    }

    /// Copies the prepared image over the pass's current viewport.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if let Some(target) = &self.target {
            pass.set_pipeline(&self.copy);
            pass.set_bind_group(0, &target.copy_group, &[]);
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

impl Mesh {
    fn new(device: &wgpu::Device, scene: Arc<Scene>) -> Self {
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh"),
                contents,
                usage,
            })
        };
        Self {
            vertices: buffer(
                bytemuck::cast_slice(&scene.vertices),
                wgpu::BufferUsages::VERTEX,
            ),
            triangles: buffer(
                bytemuck::cast_slice(&scene.triangles),
                wgpu::BufferUsages::INDEX,
            ),
            lines: buffer(
                bytemuck::cast_slice(&scene.lines),
                wgpu::BufferUsages::INDEX,
            ),
            scene,
        }
    }
}
