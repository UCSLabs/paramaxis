//! Line drawings with hidden lines removed.

use glam::{Vec2, Vec3};
use paramaxis_core::{BuildingModel, Document, Line2, Point2, WallExtent, WallPlacement};
use paramaxis_view::{Scene, Viewpoint};

/// Walls running east, 200 mm thick, given as start, length, distance north
/// and height in metres.
fn lines(walls: &[(f64, f64, f64, f64)], start: f64, depth: f32) -> Vec<[Vec2; 2]> {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    doc.transact("Walls", |t| {
        let level = t.create_level(None, 0.0)?;
        for &(x, length, y, height) in walls {
            let p = |x: f64| Point2::new(x * 1000.0, y * 1000.0);
            let up = WallExtent::Up(height * 1000.0);
            let line = Line2::new(p(x), p(x + length));
            t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
        }
        Ok(())
    })
    .unwrap();
    let scene = Scene::new(&BuildingModel::new(&doc));
    scene.outline(&Viewpoint {
        origin: scene.locate(Point2::new(0.0, start * 1000.0), 0.0),
        forward: Vec3::Y,
        up: Vec3::Z,
        depth,
        sight: paramaxis_core::DetailLevel::Fine.into(),
        see_through: false,
        crop: None,
    })
}

/// Total length of the level lines at a height.
fn at_height(lines: &[[Vec2; 2]], height: f32) -> f32 {
    let level = lines
        .iter()
        .filter(|l| l.iter().all(|p| (p.y - height).abs() < 0.01));
    // Edges behind one another are drawn twice, so count places and not lines.
    let mut spans: Vec<_> = level.map(|[a, b]| (a.x.min(b.x), a.x.max(b.x))).collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = f32::NEG_INFINITY;
    spans.into_iter().fold(0.0, |sum, (a, b)| {
        let seen = (b - a.max(end)).max(0.0);
        end = end.max(b);
        sum + seen
    })
}

#[test]
fn walls_hide_what_is_behind_them() {
    // A low wall in front of the middle of a tall one.
    let drawn = lines(&[(2.0, 3.0, 0.0, 2.0), (0.0, 8.0, 5.0, 3.0)], -1.0, 50.0);
    assert!((at_height(&drawn, 3.0) - 8.0).abs() < 0.02);
    assert!((at_height(&drawn, 2.0) - 3.0).abs() < 0.02);
    // Along the ground, the two make one line between them.
    assert!((at_height(&drawn, 0.0) - 8.0).abs() < 0.05);
    // Lower walls behind are out of sight altogether.
    let drawn = lines(&[(0.0, 8.0, 0.0, 3.0), (2.0, 3.0, 5.0, 2.0)], -1.0, 50.0);
    assert!(at_height(&drawn, 2.0) < 0.02, "{}", at_height(&drawn, 2.0));
}

#[test]
fn sections_leave_out_what_is_nearer_or_too_far() {
    let walls = [
        (0.0, 4.0, 0.0, 2.0),
        (0.0, 4.0, 5.0, 2.5),
        (0.0, 4.0, 20.0, 3.0),
    ];
    let drawn = lines(&walls, 2.0, 10.0);
    assert_eq!(at_height(&drawn, 2.0), 0.0);
    assert!((at_height(&drawn, 2.5) - 4.0).abs() < 0.02);
    assert_eq!(at_height(&drawn, 3.0), 0.0);
}

#[test]
fn lines_keep_the_colours_a_view_gives_them() {
    use paramaxis_core::{Color, Graphics, LinePattern, SectionBox};
    let mut doc = Document::new();
    let kind = doc.default_wall_type();
    let mut walls = vec![];
    doc.transact("Walls", |t| {
        let level = t.create_level(None, 0.0)?;
        for x in [0.0, 8000.0] {
            let line = Line2::new(Point2::new(x, 0.0), Point2::new(x + 4000.0, 0.0));
            let up = WallExtent::Up(3000.0);
            walls.push(t.create_wall(&WallPlacement::new(kind, level, line, up))?);
        }
        Ok(())
    })
    .unwrap();
    let paint = Graphics {
        color: Some(Color { r: 1, g: 2, b: 3 }),
        halftone: true,
        weight: Some(7),
        cut_weight: Some(9),
        pattern: Some(LinePattern::Centre),
    };
    let scene = Scene::new(&BuildingModel::new(&doc)).painted(&[(walls[1], paint)].into());
    let within = SectionBox {
        low: [-1000.0, -1000.0, 500.0],
        high: [20_000.0, 1000.0, 2000.0],
        turn: 0.0,
        off: false,
    };
    // Cut or not, each wall's lines are its own colour. Those round what is cut
    // through have the pen for that.
    for (scene, pens) in [(scene.cut(&within), vec![7, 9]), (scene, vec![7])] {
        let lines = scene.painted_outline(&Viewpoint {
            origin: scene.locate(Point2::new(0.0, -2000.0), 0.0),
            forward: Vec3::Y,
            up: Vec3::Z,
            depth: 10.0,
            sight: paramaxis_core::DetailLevel::Fine.into(),
            see_through: false,
            crop: None,
        });
        assert!(lines.len() >= 8);
        for ([a, _], found) in lines {
            if a.x < 6.0 {
                assert_eq!(found, Graphics::default(), "{a}");
                continue;
            }
            let expected = Graphics {
                weight: found.weight,
                cut_weight: None,
                ..paint
            };
            assert_eq!(found, expected, "{a}");
            assert!(pens.contains(&found.weight.unwrap()), "{a}");
        }
    }
}
