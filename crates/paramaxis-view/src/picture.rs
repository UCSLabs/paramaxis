//! Pictures of a scene for paper, drawn on a GPU device of their own, as no
//! window is needed for them.

use std::sync::{Arc, Mutex};

use glam::Vec2;
use paramaxis_core::{Sight, VisualStyle};

use crate::renderer::{Frame, Renderer, Sunlight};
use crate::{Lines, Projection, Scene};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// What to make a picture of. A flat one is for paper: it has no background,
/// and no edges where those are better drawn as lines, in all but the
/// realistic style.
#[derive(Debug, Clone)]
pub struct Shot {
    pub scene: Arc<Scene>,
    pub view: Projection,
    pub style: VisualStyle,
    pub sight: Sight,
    pub sun: Option<Sunlight>,
    /// Nothing but shadows, inside an outline seen from above.
    pub only_shadows: Option<Arc<[Vec2]>>,
    /// For paper that is shown dark.
    pub dark: bool,
    /// How edges are drawn that have a pen or pattern.
    pub lines: Lines,
    /// In pixels.
    pub size: (u32, u32),
}

struct Studio {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
}

/// `None` until it is first needed, and then `Some(None)` if there is no GPU.
static STUDIO: Mutex<Option<Option<Studio>>> = Mutex::new(None);

impl Studio {
    fn new() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let device = pollster::block_on(adapter.request_device(&Default::default()));
        let (device, queue) = device.ok()?;
        let renderer = Renderer::new(&device, FORMAT);
        Some(Self {
            device,
            queue,
            renderer,
        })
    }

    fn take(&mut self, shot: &Shot) -> Option<Vec<u8>> {
        const KEY: u64 = 0;
        let (device, queue) = (&self.device, &self.queue);
        let (width, height) = shot.size;
        let limit = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > limit || height > limit {
            return None;
        }
        let frame = Frame {
            key: KEY,
            scene: shot.scene.clone(),
            projection: shot.view,
            selected: Arc::default(),
            style: shot.style,
            sight: shot.sight,
            dark: shot.dark,
            on_paper: matches!(shot.view, Projection::Flat(_)),
            only_shadows: shot.only_shadows.clone(),
            sun: shot.sun,
            sky: Arc::default(),
            lines: shot.lines.clone(),
            size: shot.size,
        };
        self.renderer.prepare(device, queue, &frame);

        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("picture"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        // Rows start at multiples of this.
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("picture"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &texture.create_view(&Default::default()),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            self.renderer.draw(KEY, &mut pass);
        }
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mapped = slice.get_mapped_range();
        let rows = mapped.chunks_exact(row as usize);
        let mut pixels: Vec<u8> = rows
            .flat_map(|r| &r[..width as usize * 4])
            .copied()
            .collect();
        let (each, _) = pixels.as_chunks_mut::<4>();
        for [r, g, b, a] in each {
            // Blending leaves colours already multiplied by how solid they are.
            if *a > 0 && *a < 255 {
                for part in [r, g, b] {
                    *part = (u32::from(*part) * 255 / u32::from(*a)).min(255) as u8;
                }
            }
        }
        Some(pixels)
    }
}

impl Shot {
    /// Red, green, blue and solidity of each pixel, a row at a time from the
    /// top. `None` if there is no GPU to draw it.
    pub fn take(&self) -> Option<Vec<u8>> {
        let mut studio = STUDIO.lock().ok()?;
        let studio = studio.get_or_insert_with(Studio::new).as_mut()?;
        let taken = studio.take(self);
        // Its images are large, so they go once it is done: twice, as the
        // first only marks them as not used since.
        studio.renderer.trim();
        studio.renderer.trim();
        taken
    }

    /// One picture after another from different places and in different light, given in turn to
    /// `each` until it says to stop. False if there is no GPU to draw them.
    pub fn film(
        mut self,
        from: impl IntoIterator<Item = (Projection, Option<Sunlight>)>,
        mut each: impl FnMut(Vec<u8>) -> bool,
    ) -> bool {
        // One of its own, as this takes a while and others need theirs.
        let Some(mut studio) = Studio::new() else {
            return false;
        };
        for (view, sun) in from {
            (self.view, self.sun) = (view, sun);
            let Some(pixels) = studio.take(&self) else {
                return false;
            };
            if !each(pixels) {
                break;
            }
        }
        true
    }
}
