//! Draws a real image on the GPU and checks what can be seen and picked.

use std::sync::Arc;

use glam::Vec2;
use paramaxis_core::*;
use paramaxis_view::{Camera, FlatView, Frame, Lines, Projection, Renderer, Scene, Sunlight};

const SIZE: (u32, u32) = (256, 256);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn model() -> (Document, [ElementId; 2]) {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let walls = doc
        .transact("Walls", |t| {
            let level = t.create_level(None, 0.0)?;
            let mut wall = |y: f64| {
                // Far from the origin, where f32 millimetres would be too coarse.
                let at = |x: f64| Point2::new(500_000_000.0 + x, 180_000_000.0 + y);
                let line = Line2::new(at(0.0), at(6000.0));
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(wall_type, level, line, up))
            };
            Ok([wall(0.0)?, wall(4000.0)?])
        })
        .unwrap();
    (doc, walls)
}

#[test]
fn picking_returns_the_nearest_wall_or_nothing() {
    let (doc, walls) = model();
    let scene = Scene::new(&BuildingModel::new(&doc));
    assert_eq!(scene.len(), 2);
    let camera = Camera::fit(scene.centre(), scene.radius());
    let pick = |x, y| scene.pick(camera.ray(Vec2::new(x, y), 1.0));
    assert_eq!(pick(-0.98, 0.98), None);
    // Every wall can be reached from somewhere in the default view.
    let hits: Vec<_> = (-20..=20)
        .flat_map(|x| (-20..=20).map(move |y| (x as f32 / 20.0, y as f32 / 20.0)))
        .filter_map(|(x, y)| pick(x, y))
        .collect();
    assert!(walls.iter().all(|w| hits.contains(w)));
}

#[test]
fn an_updated_scene_keeps_the_camera_on_the_same_wall() {
    let (mut doc, walls) = model();
    let scene = Scene::new(&BuildingModel::new(&doc));
    let camera = Camera::fit(scene.centre(), scene.radius());
    let at = (-20..=20)
        .flat_map(|x| (-20..=20).map(move |y| Vec2::new(x as f32, y as f32) / 20.0))
        .find(|at| scene.pick(camera.ray(*at, 1.0)) == Some(walls[0]))
        .unwrap();
    // Removing the other wall moves the middle of the model.
    doc.transact("Delete", |t| t.delete(walls[1])).unwrap();
    let updated = scene.updated(&BuildingModel::new(&doc), &walls.into());
    assert_ne!(updated.centre(), scene.centre());
    assert_eq!(updated.pick(camera.ray(at, 1.0)), Some(walls[0]));
}

#[test]
fn flat_views_cut_away_what_is_nearer_and_stop_at_their_depth() {
    let (doc, walls) = model();
    let scene = Scene::new(&BuildingModel::new(&doc));
    // Looking north from between the two walls, which run east to west at y = 0 and 4 m.
    let view = |y: f64, depth: f32| FlatView {
        steps: paramaxis_view::NO_STEPS,
        centre: scene.locate(Point2::new(500_003_000.0, 180_000_000.0 + y), 1500.0),
        forward: glam::Vec3::Y,
        half_height: 3.0,
        depth,
    };
    let pick = |view: FlatView, x: f32, y: f32| scene.pick(view.ray(Vec2::new(x, y), 1.0));
    assert_eq!(pick(view(-1000.0, 20.0), 0.0, 0.0), Some(walls[0]));
    assert_eq!(pick(view(2000.0, 20.0), 0.0, 0.0), Some(walls[1]));
    assert_eq!(pick(view(2000.0, 1.0), 0.0, 0.0), None, "too far");
    // 3 m either way and 3 m high, so the wall fills the width but not the height.
    assert_eq!(pick(view(2000.0, 20.0), 0.99, 0.49), Some(walls[1]));
    assert_eq!(pick(view(2000.0, 20.0), 0.0, 0.51), None);

    let projection = Projection::Flat(view(2000.0, 20.0));
    let right = projection
        .matrix(1.0)
        .project_point3(scene.locate(Point2::new(500_006_000.0, 180_004_000.0), 3000.0));
    assert!(
        (right.x - 1.0).abs() < 1e-3 && (right.y - 0.5).abs() < 1e-3,
        "{right}"
    );
    assert!((0.0..1.0).contains(&right.z));
}

#[test]
fn the_image_shows_walls_and_highlights_the_one_picked() {
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no GPU available");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
    let (doc, walls) = model();
    let scene = Arc::new(Scene::new(&BuildingModel::new(&doc)));
    let camera = Camera::fit(scene.centre(), scene.radius());
    let mut renderer = Renderer::new(&device, FORMAT);
    let mut image = |selected: &[ElementId], style: VisualStyle| {
        let frame = Frame {
            key: 7,
            scene: scene.clone(),
            projection: Projection::Perspective(camera),
            selected: Arc::new(selected.iter().copied().collect()),
            style,
            dark: false,
            on_paper: false,
            only_shadows: None,
            sun: None,
            sky: Arc::default(),
            lines: Default::default(),
            sight: DetailLevel::Fine.into(),
            size: SIZE,
        };
        renderer.prepare(&device, &queue, &frame);
        read(&device, &queue, &renderer)
    };

    let plain = image(&[], VisualStyle::Shaded);
    let picked = image(&[walls[1]], VisualStyle::Shaded);
    let pixel = |image: &[u8], x: u32, y: u32| -> [u8; 3] {
        let i = ((y * SIZE.0 + x) * 4) as usize;
        [image[i], image[i + 1], image[i + 2]]
    };
    let blue = |p: [u8; 3]| i32::from(p[2]) - i32::from(p[0]) > 60;

    let (mut agreed, mut empty) = (0, 0);
    for y in (2..SIZE.1).step_by(5) {
        for x in (2..SIZE.0).step_by(5) {
            let ndc = |v: u32, size: u32| (v as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let at = Vec2::new(ndc(x, SIZE.0), -ndc(y, SIZE.1));
            let hit = scene.pick(camera.ray(at, 1.0));
            assert!(!blue(pixel(&plain, x, y)));
            // What is drawn blue must be what picking finds there, edges aside.
            if blue(pixel(&picked, x, y)) {
                assert_eq!(hit, Some(walls[1]), "at {x},{y}");
                agreed += 1;
            }
            // An outline covers about a pixel either side of the silhouette.
            let near = 2.0 * 2.0 / SIZE.0 as f32;
            let clear = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (0.0, 0.0)]
                .iter()
                .all(|&(dx, dy)| {
                    let at = at + Vec2::new(dx, dy) * near;
                    scene.pick(camera.ray(at, 1.0)).is_none()
                });
            if clear {
                assert_eq!(pixel(&plain, x, y), pixel(&plain, 0, 0), "at {x},{y}");
                empty += 1;
            }
        }
    }
    assert!(empty > 20, "only {empty} background samples");
    let both = image(&walls, VisualStyle::Shaded);
    let blues = |image: &[u8]| {
        (0..SIZE.0 * SIZE.1)
            .filter(|i| blue(pixel(image, i % SIZE.0, i / SIZE.0)))
            .count()
    };
    assert!(blues(&both) > blues(&picked) + 100);
    assert!(agreed > 20, "only {agreed} highlighted samples");

    // How many pixels are white, and how many colours there are.
    let mut look = |style| {
        let image = image(&[], style);
        let pixels = (0..SIZE.0 * SIZE.1).map(|i| pixel(&image, i % SIZE.0, i / SIZE.0));
        let white = pixels.clone().filter(|p| *p == [255; 3]).count();
        (
            white,
            pixels.collect::<std::collections::BTreeSet<_>>().len(),
        )
    };
    let [wire, lines, shaded, even, real] = VisualStyle::ALL.map(&mut look);
    // More edges are seen when faces do not hide them.
    assert!(wire.0 < lines.0 && wire.0 > 1000, "{wire:?} {lines:?}");
    assert_eq!((shaded.0, even.0), (0, 0));
    // Without light, sides that face different ways are alike.
    assert!(even.1 < shaded.1, "{even:?} {shaded:?}");
    // Surfaces and the sky are never one colour all over.
    assert!(real.1 > shaded.1 * 2, "{real:?} {shaded:?}");
}

#[test]
fn the_sun_casts_shadows_on_walls_and_the_ground() {
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no GPU available");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
    // Two walls 3 m high and running east, the second 4 m north of the first.
    let (doc, _) = model();
    let scene = Arc::new(Scene::new(&BuildingModel::new(&doc)));
    let place =
        |x: f64, y: f64, z: f64| scene.locate(Point2::new(500_000_000.0 + x, 180_000_000.0 + y), z);
    let mut renderer = Renderer::new(&device, FORMAT);
    // From the south, 30° up, so that shadows reach 0.75 m up the second.
    let sun = Sunlight {
        direction: glam::Vec3::new(0.0, -(30f32.to_radians().cos()), 0.5),
        ground: Some(place(0.0, 0.0, 0.0).z),
    };
    let mut bright = |projection: Projection, sun, style, places: &[glam::Vec3]| -> Vec<i32> {
        let frame = Frame {
            key: 7,
            scene: scene.clone(),
            projection,
            selected: Arc::default(),
            style,
            dark: false,
            lines: Default::default(),
            on_paper: false,
            only_shadows: None,
            sun,
            sky: Arc::new(vec![[0.0; 3]; 2]),
            sight: DetailLevel::Fine.into(),
            size: SIZE,
        };
        renderer.prepare(&device, &queue, &frame);
        let image = read(&device, &queue, &renderer);
        let places = places.iter().map(|place| {
            let at = projection.matrix(1.0).project_point3(*place);
            let x = ((at.x + 1.0) / 2.0 * SIZE.0 as f32) as u32;
            let y = ((1.0 - at.y) / 2.0 * SIZE.1 as f32) as u32;
            image[((y * SIZE.0 + x) * 4) as usize].into()
        });
        places.collect()
    };
    let between = Projection::Flat(FlatView {
        steps: paramaxis_view::NO_STEPS,
        centre: place(3000.0, 2000.0, 1500.0),
        forward: glam::Vec3::Y,
        half_height: 3.0,
        depth: 20.0,
    });
    let face = [place(2000.0, 3900.0, 350.0), place(2000.0, 3900.0, 1500.0)];
    for style in [
        VisualStyle::Shaded,
        VisualStyle::HiddenLine,
        VisualStyle::Consistent,
        VisualStyle::Realistic,
    ] {
        let with = bright(between, Some(sun), style, &face);
        assert!(with[0] + 30 < with[1], "{style:?}: {with:?}");
        let without = bright(between, None, style, &face);
        // Plaster is a little uneven.
        assert!(
            (without[0] - without[1]).abs() < 12,
            "{style:?}: {without:?}"
        );
    }

    // From high in the north-east, the ground behind the second wall is in its
    // shadow for about 5 m, and that beyond is not.
    let camera = Camera::from_parts(scene.centre(), 25.0, [1.0, 1.0]);
    let ground = [place(3000.0, 6000.0, 0.0), place(3000.0, 11_000.0, 0.0)];
    let camera = Projection::Perspective(camera);
    let with = bright(camera, Some(sun), VisualStyle::Shaded, &ground);
    assert!(with[0] + 30 < with[1], "{with:?}");
    let bare = Sunlight {
        ground: None,
        ..sun
    };
    let without = bright(camera, Some(bare), VisualStyle::Shaded, &ground);
    assert_eq!(without, [with[1], with[1]]);
}

/// Copies the renderer's image through a host pass, as a UI would, and reads it.
fn read(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &Renderer) -> Vec<u8> {
    let extent = wgpu::Extent3d {
        width: SIZE.0,
        height: SIZE.1,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(SIZE.0 * SIZE.1 * 4),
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
        renderer.draw(7, &mut pass);
    }
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE.0 * 4),
                rows_per_image: None,
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    buffer.slice(..).get_mapped_range().to_vec()
}

#[test]
fn openings_are_holes_with_something_in_them() {
    let (mut doc, walls) = model();
    let door = doc
        .transact("Door", |t| {
            let family = t.load_family("Door", Category::Doors)?;
            let type_id = t.create_type(family, "A")?;
            t.place_opening(&OpeningPlacement {
                type_id,
                host: walls[0],
                level: t.levels()[0],
                along: 3000.0,
                sill: 0.0,
                opens_out: false,
                hinge_far: false,
            })
        })
        .unwrap();
    let scene = Scene::new(&BuildingModel::new(&doc));
    assert_eq!(scene.len(), 3);
    let camera = Camera::fit(scene.centre(), scene.radius());
    let hits: Vec<_> = (-40..=40)
        .flat_map(|x| (-40..=40).map(move |y| Vec2::new(x as f32, y as f32) / 40.0))
        .filter_map(|at| scene.pick(camera.ray(at, 1.0)))
        .collect();
    let count = |id| hits.iter().filter(|h| **h == id).count();
    assert!(count(door) > 20, "{}", count(door));
    // The door is 0.926 × 2.04 m of a wall 6 × 3 m.
    let share = count(door) as f64 / (count(door) + count(walls[0])) as f64;
    assert!((0.05..0.2).contains(&share), "{share}");
}

#[test]
fn slabs_have_holes_that_can_be_seen_through() {
    let (mut doc, walls) = model();
    let square = |x: f64, y: f64, size: f64| -> Loop {
        let at = |dx, dy| Point2::new(500_000_000.0 + x + dx, 180_000_000.0 + y + dy);
        vec![at(0.0, 0.0), at(size, 0.0), at(size, size), at(0.0, size)]
    };
    let floor = doc
        .transact("Floor", |t| {
            for wall in walls {
                t.delete(wall)?;
            }
            let type_id = t.types_in(Category::Floors)[0];
            let loops = vec![square(0.0, 0.0, 6000.0), square(2000.0, 2000.0, 2000.0)];
            t.create_slab(type_id, t.levels()[0], 0.0, loops)
        })
        .unwrap();
    let scene = Scene::new(&BuildingModel::new(&doc));
    let mut camera = Camera::fit(scene.centre(), scene.radius());
    camera.orbit(Vec2::new(0.0, 200.0)); // looking almost straight down
    let pick = |x: f32, y: f32| scene.pick(camera.ray(Vec2::new(x, y), 1.0));
    assert_eq!(pick(0.0, 0.0), None, "through the hole");
    assert_eq!(pick(0.38, 0.0), Some(floor));
    assert_eq!(pick(0.0, -0.38), Some(floor));
}

#[test]
fn lines_by_themselves_are_drawn_and_picked() {
    let (mut doc, walls) = model();
    let at = |x: f64, y: f64| Point2::new(500_000_000.0 + x, 180_000_000.0 + y);
    let line = doc
        .transact("Line", |t| {
            t.create_model_line(
                WorkPlane::Upright(Line2::new(at(0.0, 2000.0), at(6000.0, 2000.0))),
                vec![Point2::new(0.0, 1000.0), Point2::new(6000.0, 1000.0)],
                false,
            )
        })
        .unwrap();
    let scene = Scene::new(&BuildingModel::new(&doc));
    assert_eq!(scene.len(), 3);
    // North from in front of everything: the first wall hides the line.
    let view = |y: f64| FlatView {
        steps: paramaxis_view::NO_STEPS,
        centre: scene.locate(at(3000.0, y), 1500.0),
        forward: glam::Vec3::Y,
        half_height: 3.0,
        depth: 20.0,
    };
    let pick = |y: f64, up: f32| scene.pick(view(y).ray(Vec2::new(0.0, up), 1.0));
    let there = -1.0 / 6.0;
    assert_eq!(pick(-1000.0, there), Some(walls[0]));
    assert_eq!(pick(1000.0, there), Some(line));
    assert_eq!(pick(1000.0, there + 0.1), Some(walls[1]));
}

#[test]
fn parts_are_seen_only_at_their_levels_of_detail() {
    use paramaxis_core::{Color, DetailLevel::*, Levels, Solid, SolidShape};
    let mut doc = Document::new();
    let part = |from: [&str; 3], to: [&str; 3], levels| Solid {
        name: "Part".into(),
        shape: SolidShape::Box {
            from: from.map(String::from),
            to: to.map(String::from),
        },
        color: Color::GLASS,
        visible: String::new(),
        material: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Levels::new(levels),
        void: false,
        part: String::new(),
    };
    // A plain block from afar, and a low box with a post on it from close to.
    let whole = part(["-500", "-500", "0"], ["500", "500", "1000"], vec![Coarse]);
    let low = part(
        ["-500", "-500", "0"],
        ["500", "500", "200"],
        vec![Medium, Fine],
    );
    let mut post = part(["-50", "-50", "200"], ["50", "50", "1000"], vec![Fine]);
    post.in_side = false;
    doc.transact("Thing", |t| {
        let level = t.create_level(None, 0.0)?;
        let family = t.load_family("Thing", paramaxis_core::Category::Furniture)?;
        t.set_solids(family, vec![whole, low, post])?;
        let kind = t.create_type(family, "Usual")?;
        t.place_component(kind, level, 0.0, Point2::new(0.0, 0.0))
    })
    .unwrap();
    let scene = Scene::new(&BuildingModel::new(&doc));
    let front = FlatView {
        steps: paramaxis_view::NO_STEPS,
        centre: scene.locate(Point2::new(0.0, -2000.0), 500.0),
        forward: glam::Vec3::Y,
        half_height: 1.0,
        depth: 10.0,
    };
    let seen = |x: f32, up: f32, detail| {
        let ray = front.ray(Vec2::new(x, up), 1.0);
        scene.pick_at(ray, detail).is_some()
    };
    // Beside the post, on it, and low down.
    for (x, up, shown) in [
        (0.3, 0.2, [true, false, false]),
        (0.0, 0.2, [true, false, true]),
        (0.3, -0.4, [true, true, true]),
    ] {
        assert_eq!([Coarse, Medium, Fine].map(|d| seen(x, up, d)), shown);
    }
    let other_way = paramaxis_core::Sight::along(Fine, (1.0, 0.0));
    let ray = front.ray(Vec2::new(0.0, 0.2), 1.0);
    assert!(scene.pick_at(ray, other_way).is_none(), "not from the side");
    let edges = [Coarse, Medium, Fine].map(|detail| {
        let lines = scene.outline(&paramaxis_view::Viewpoint {
            origin: front.centre,
            forward: front.forward,
            up: glam::Vec3::Z,
            depth: 10.0,
            sight: detail.into(),
            see_through: false,
            crop: None,
        });
        let heights = lines.iter().flatten().map(|p| p.y);
        (lines.len(), heights.fold(f32::MIN, f32::max))
    });
    assert!((edges[0].1 - 0.5).abs() < 0.01 && (edges[1].1 + 0.3).abs() < 0.01);
    assert!((edges[2].1 - 0.5).abs() < 0.01 && edges[2].0 > edges[1].0);

    // Drawn the same way.
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no GPU available");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
    let mut renderer = Renderer::new(&device, FORMAT);
    let scene = Arc::new(scene);
    let sights = [Coarse, Medium, Fine].map(paramaxis_core::Sight::from);
    let [coarse, medium, fine] = sights;
    let drawn = [coarse, medium, fine, other_way].map(|sight| {
        let frame = Frame {
            key: 7,
            scene: scene.clone(),
            projection: Projection::Flat(front),
            selected: Arc::default(),
            style: VisualStyle::Shaded,
            sight,
            dark: false,
            on_paper: false,
            only_shadows: None,
            sun: None,
            sky: Arc::default(),
            lines: Default::default(),
            size: SIZE,
        };
        renderer.prepare(&device, &queue, &frame);
        let image = read(&device, &queue, &renderer);
        let (pixels, _) = image.as_chunks::<4>();
        pixels.iter().filter(|p| p[..3] != [255; 3]).count()
    });
    assert_eq!(drawn[3], drawn[1], "without its post");
    assert!(
        drawn[0] > drawn[2] && drawn[2] > drawn[1] && drawn[1] > 100,
        "{drawn:?}"
    );
}

#[test]
fn pictures_for_paper_have_no_background() {
    let (doc, _) = model();
    let scene = Arc::new(Scene::new(&BuildingModel::new(&doc)));
    let shot = |style, sun, size| paramaxis_view::Shot {
        scene: scene.clone(),
        view: Projection::Flat(FlatView {
            steps: paramaxis_view::NO_STEPS,
            // Twice as high as the wall, whose foot is in the middle.
            centre: scene.locate(Point2::new(500_003_000.0, 179_999_000.0), 0.0),
            forward: glam::Vec3::Y,
            half_height: 3.0,
            depth: 20.0,
        }),
        style,
        sight: DetailLevel::Fine.into(),
        sun,
        only_shadows: None,
        dark: false,
        lines: Default::default(),
        size,
    };
    let sun = Sunlight {
        direction: glam::Vec3::new(0.0, 0.7, 0.7).normalize(),
        ground: None,
    };
    // Not a multiple of what rows are padded to.
    let Some(pixels) = shot(VisualStyle::Shaded, None, (101, 101)).take() else {
        eprintln!("skipped: no GPU available");
        return;
    };
    assert_eq!(pixels.len(), 101 * 101 * 4);
    let at = |pixels: &[u8], x: usize, y: usize| {
        let i = (y * 101 + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    assert_eq!(at(&pixels, 50, 80), [0; 4], "nothing under the wall");
    let wall = at(&pixels, 50, 25);
    assert!(wall[3] == 255 && wall[0] > 120, "{wall:?}");
    // Its edges are left to be drawn as lines.
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[3] == 0 || p[0] > 100)
    );
    // White is in shade with the sun behind it.
    let flat = |sun| {
        shot(VisualStyle::HiddenLine, sun, (101, 101))
            .take()
            .unwrap()
    };
    assert_eq!(at(&flat(None), 50, 25), [255; 4]);
    let shaded = at(&flat(Some(sun)), 50, 25);
    assert!(shaded[3] == 255 && shaded[0] < 220, "{shaded:?}");
    assert!(shot(VisualStyle::Shaded, None, (0, 9)).take().is_none());
}

#[test]
fn shadows_can_be_drawn_by_themselves_from_above() {
    let (doc, _) = model();
    let scene = Arc::new(Scene::new(&BuildingModel::new(&doc)));
    let at = |x: f64, y: f64| Point2::new(500_000_000.0 + x, 180_000_000.0 + y);
    // Ten metres high, in a hundred rows, with north at the top.
    let inside = |outline: &[Point2]| {
        paramaxis_view::Shot {
            scene: scene.clone(),
            view: Projection::Flat(FlatView {
                steps: paramaxis_view::NO_STEPS,
                centre: scene.locate(at(3000.0, 2000.0), 4000.0),
                forward: -glam::Vec3::Z,
                half_height: 5.0,
                depth: 10.0,
            }),
            style: VisualStyle::HiddenLine,
            sight: DetailLevel::Fine.into(),
            sun: Some(Sunlight {
                direction: glam::Vec3::new(0.0, 0.7, 0.7).normalize(),
                ground: Some(scene.locate(at(0.0, 0.0), 0.0).z),
            }),
            only_shadows: Some({
                let corners = outline.iter();
                corners.map(|p| scene.locate(*p, 0.0).truncate()).collect()
            }),
            dark: false,
            lines: Default::default(),
            size: (100, 100),
        }
        .take()
    };
    let far = 1.0e6;
    let seen = |low: Point2| {
        let high = at(far, far);
        let (right, left) = (Point2::new(high.x, low.y), Point2::new(low.x, high.y));
        inside(&[low, right, high, left])
    };
    let Some(all) = seen(at(-1.0e6, -1.0e6)) else {
        eprintln!("skipped: no GPU available");
        return;
    };
    let pixel = |pixels: &[u8], x: usize, y: f64| {
        let row = ((7000.0 - y) / 100.0) as usize;
        let i = (row * 100 + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    // The sun is in the north, so they are south of each wall.
    for (y, is_shaded) in [
        (6000.0, false),
        (4000.0, false),
        (2000.0, true),
        (500.0, false),
        (-1500.0, true),
    ] {
        let [r, g, b, a] = pixel(&all, 50, y);
        assert_eq!([r, g, b], [0; 3], "no colour at {y}");
        assert_eq!(a > 40, is_shaded, "{a} at {y}");
        assert!(a < 100, "what is under it still shows");
    }
    assert_eq!(pixel(&all, 5, 2000.0)[3], 0, "past the end of the wall");
    let cropped = seen(at(-1.0e6, -1000.0)).unwrap();
    assert_eq!(pixel(&cropped, 50, -1500.0)[3], 0);
    assert!(pixel(&cropped, 50, 2000.0)[3] > 40);
    // With a corner that points inwards.
    let corners = [
        (-far, -far),
        (far, -far),
        (far, 1000.0),
        (4000.0, 1000.0),
        (4000.0, far),
        (-far, far),
    ];
    let notched = inside(&corners.map(|(x, y)| at(x, y))).unwrap();
    assert!(pixel(&all, 70, 2000.0)[3] > 40);
    assert_eq!(pixel(&notched, 70, 2000.0)[3], 0);
    assert!(pixel(&notched, 50, 2000.0)[3] > 40);
    assert!(pixel(&notched, 70, -1500.0)[3] > 40);
}

/// A picture of one level line 4 m long, 100 pixels to the metre, seen from
/// above or by eye.
fn one_line(
    points: Vec<Point2>,
    paint: Graphics,
    lines: Lines,
    view: Projection,
) -> Option<Vec<u8>> {
    let mut doc = Document::new();
    let id = doc
        .transact("Line", |t| {
            let level = t.create_level(None, 0.0)?;
            t.create_model_line(WorkPlane::Level(level), points, false)
        })
        .unwrap();
    let scene = Scene::new(&BuildingModel::new(&doc)).painted(&[(id, paint)].into());
    let shot = paramaxis_view::Shot {
        // Realistic ones have these lines even on paper.
        style: VisualStyle::Realistic,
        scene: Arc::new(scene),
        view,
        sight: DetailLevel::Fine.into(),
        sun: None,
        only_shadows: None,
        dark: false,
        lines,
        size: (500, 500),
    };
    shot.take()
}

#[test]
fn edges_are_as_wide_and_as_dashed_as_their_pens() {
    let from_above = Projection::Flat(FlatView {
        steps: paramaxis_view::NO_STEPS,
        centre: glam::Vec3::Z,
        forward: -glam::Vec3::Z,
        half_height: 2.5,
        depth: 5.0,
    });
    let red = Graphics {
        color: Some(Color { r: 255, g: 0, b: 0 }),
        ..Graphics::default()
    };
    let is_there = |pixels: &[u8], x: usize, y: usize| pixels[(y * 500 + x) * 4 + 3] > 128;
    let across = |pixels: &[u8]| (0..500).filter(|y| is_there(pixels, 250, *y)).count();
    // Lengths of what is and is not drawn, from left to right.
    let along = |pixels: &[u8]| {
        let y = (0..500).max_by_key(|y| (0..500).filter(|x| is_there(pixels, *x, *y)).count());
        let mut runs: Vec<(bool, usize)> = vec![];
        for x in 0..500 {
            let on = is_there(pixels, x, y.unwrap());
            match runs.last_mut().filter(|r| r.0 == on) {
                Some(run) => run.1 += 1,
                None => runs.push((on, 1)),
            }
        }
        runs
    };
    let p = Point2::new;
    let level = || vec![p(-2000.0, 0.0), p(2000.0, 0.0)];
    let paper = || Lines::on_paper(Arc::default(), 10.0);

    let Some(thin) = one_line(level(), red, paper(), from_above) else {
        eprintln!("skipped: no GPU available");
        return;
    };
    assert!(across(&thin) <= 2, "{}", across(&thin));
    // Pen 8 is 1 mm wide, which is 10 pixels.
    let heavy = Graphics {
        weight: Some(8),
        ..red
    };
    let wide = one_line(level(), heavy, paper(), from_above).unwrap();
    assert!((9..=11).contains(&across(&wide)), "{}", across(&wide));
    let [(false, _), (true, length), (false, _)] = along(&wide)[..] else {
        panic!("{:?}", along(&wide));
    };
    // With half its width more at each end.
    assert!((408..=412).contains(&length), "{length}");

    // Dashes of 21 pixels with 10 and a half between.
    let dashed = Graphics {
        pattern: Some(LinePattern::Dashed),
        ..heavy
    };
    let check = |pixels: &[u8]| {
        let runs = along(pixels);
        let inner = &runs[1..runs.len() - 2];
        assert!(inner.len() > 20, "{runs:?}");
        for (on, length) in inner {
            let expected = if *on { 20..=22 } else { 9..=12 };
            assert!(expected.contains(length), "{runs:?}");
        }
    };
    check(&one_line(level(), dashed, paper(), from_above).unwrap());
    // Pieces shorter than a dash carry on from each other.
    let pieces = (0..=80).map(|i| p(-2000.0 + 50.0 * f64::from(i), 0.0));
    check(&one_line(pieces.collect(), dashed, paper(), from_above).unwrap());

    // One that starts behind the eye is drawn from where it comes into view.
    let camera = Camera::from_parts(glam::Vec3::ZERO, 1.0, [0.0, 0.3]);
    let eye = camera.eye();
    let way = -eye.truncate().normalize() * 20_000.0;
    let ends = vec![
        p(f64::from(-way.x), f64::from(-way.y)),
        p(f64::from(way.x), f64::from(way.y)),
    ];
    let seen = one_line(ends, heavy, paper(), Projection::Perspective(camera)).unwrap();
    let is_red = |i: usize| seen[i * 4] > 150 && seen[i * 4 + 1] < 90;
    let red = (0..250_000).filter(|i| is_red(*i)).count();
    assert!((1000..12_000).contains(&red), "{red}");
}

/// A wall 3 m long and 3 m high of bricks, and maybe another in front of its
/// left half.
fn bricks(has_other: bool) -> Document {
    let mut doc = Document::new();
    let kind = doc.default_wall_type();
    doc.transact("Walls", |t| {
        let mut layer = Layer::new(LayerFunction::Structure, 100.0);
        layer.material = Some(t.add_material("Facing Brick")?);
        t.set_structure(kind, WallStructure::new(vec![], vec![layer], vec![])?)?;
        let level = t.create_level(None, 0.0)?;
        let mut wall = |x: f64, y: f64| {
            let line = Line2::new(Point2::new(0.0, y), Point2::new(x, y));
            let up = WallExtent::Up(3000.0);
            t.create_wall(&WallPlacement::new(kind, level, line, up))
        };
        wall(3000.0, 0.0)?;
        if has_other {
            wall(1500.0, -2000.0)?;
        }
        Ok(())
    })
    .unwrap();
    doc
}

fn from_the_south(scene: &Scene) -> paramaxis_view::Viewpoint {
    paramaxis_view::Viewpoint {
        origin: scene.locate(Point2::new(0.0, -5000.0), 0.0),
        forward: glam::Vec3::Y,
        up: glam::Vec3::Z,
        depth: 20.0,
        sight: DetailLevel::Fine.into(),
        see_through: false,
        crop: None,
    }
}

#[test]
fn courses_of_bricks_are_lines_where_they_can_be_seen() {
    let ruled = |doc: &Document, least: f64| {
        let scene = Scene::new(&BuildingModel::new(doc));
        scene.hatching(&from_the_south(&scene), 50.0, least)
    };
    let length = |lines: &[[Vec2; 2]]| -> f32 { lines.iter().map(|[a, b]| a.distance(*b)).sum() };
    let one = bricks(false);
    let all = ruled(&one, 0.0);
    // Level ones 75 mm apart, and the ends of bricks between them.
    assert_eq!(all.len(), 1);
    assert!((all[0].spacing - 0.075).abs() < 1e-6);
    let sorted = |all: &[paramaxis_view::Ruled]| -> [Vec<[Vec2; 2]>; 2] {
        let lines = all.iter().flat_map(|r| r.lines.iter().copied());
        let (level, upright) = lines.partition(|[a, b]| (a.y - b.y).abs() < 1e-4);
        [level, upright]
    };
    let [courses, ends] = sorted(&all);
    assert!((39..=41).contains(&courses.len()));
    assert!((length(&courses) / courses.len() as f32 - 3.0).abs() < 0.01);
    for [a, _] in &courses {
        let k = a.y / 0.075;
        assert!((k - k.round()).abs() < 1e-2, "{a}");
    }
    assert!((length(&ends) - 40.0).abs() < 3.0, "{}", length(&ends));
    assert!(
        ends.iter()
            .all(|[a, b]| (a.distance(*b) - 0.075).abs() < 1e-3)
    );
    // All of it goes when some of it is too close for the scale.
    assert!(ruled(&one, 0.08).is_empty());

    // What stands in front hides them, and has its own.
    let two = bricks(true);
    let [both, _] = sorted(&ruled(&two, 0.0));
    assert!((length(&both) - length(&courses)).abs() < 3.5);
    let across = |x: f32| {
        let lines = both.iter();
        let over = lines.filter(|[a, b]| a.x.min(b.x) < x && a.x.max(b.x) > x);
        over.count()
    };
    assert!(across(0.75) <= 41 && across(2.25) <= 41);

    // One that is see-through has none.
    let scene = Scene::new(&BuildingModel::new(&one));
    let through = paramaxis_view::Viewpoint {
        see_through: true,
        ..from_the_south(&scene)
    };
    assert!(scene.hatching(&through, 50.0, 0.0).is_empty());
}

#[test]
fn the_image_has_the_same_courses_of_bricks() {
    let instance = wgpu::Instance::default();
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("skipped: no GPU available");
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
    let doc = bricks(false);
    let scene = Arc::new(Scene::new(&BuildingModel::new(&doc)));
    let mut renderer = Renderer::new(&device, FORMAT);
    // So much of the middle of the wall across the whole image.
    let mut image = |half_height: f32, style: VisualStyle, on_paper: bool| {
        let frame = Frame {
            key: 7,
            scene: scene.clone(),
            projection: Projection::Flat(FlatView {
                centre: scene.locate(Point2::new(1500.0, -5000.0), 1500.0),
                forward: glam::Vec3::Y,
                half_height,
                depth: 20.0,
                steps: paramaxis_view::NO_STEPS,
            }),
            selected: Arc::default(),
            style,
            dark: false,
            on_paper,
            only_shadows: None,
            sun: None,
            sky: Arc::default(),
            lines: Lines::default(),
            sight: DetailLevel::Fine.into(),
            size: SIZE,
        };
        renderer.prepare(&device, &queue, &frame);
        read(&device, &queue, &renderer)
    };
    let grey = |image: &[u8], x: u32, y: u32| i32::from(image[((y * SIZE.0 + x) * 4) as usize]);
    // 0.6 m over 256 pixels, so that courses are 32 of them apart.
    for style in [VisualStyle::HiddenLine, VisualStyle::Shaded] {
        let plain = image(0.3, style, true);
        let ruled = image(0.3, style, false);
        let dark: Vec<u32> = (0..SIZE.1)
            .filter(|y| grey(&ruled, 100, *y) + 20 < grey(&plain, 100, *y))
            .collect();
        // Where a joint of the bricks is not, at any rate.
        let heights = dark.iter().map(|y| 1.8 - (*y as f32 + 0.5) / 256.0 * 0.6);
        let off = heights.map(|h| (h / 0.075 - (h / 0.075).round()).abs() * 0.075);
        assert!((8..=20).contains(&dark.len()), "{dark:?}");
        assert!(off.into_iter().all(|off| off < 0.004), "{dark:?}");
    }
    // From far off they would only be grey, so there are none.
    let style = VisualStyle::HiddenLine;
    let far = image(8.0, style, false);
    assert_eq!(grey(&far, 128, 128), 255);
    // What is realistic has its bricks already.
    let real = VisualStyle::Realistic;
    let [a, b] = [true, false].map(|on_paper| image(0.3, real, on_paper));
    assert!(a == b);
}
