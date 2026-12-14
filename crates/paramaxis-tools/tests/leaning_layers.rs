//! Layers that lean, where sections and plans cut them.

use paramaxis_core::{BuildingModel, Category, Document, Line2, Point2, WallExtent, WallPlacement};
use paramaxis_tools::{Plane, cut_layers};

/// Two walls 200 mm thick and 3 m high running north, at x = 0 and 5 m,
/// with a floor under both that has a hole between them.
fn building() -> Document {
    let mut doc = Document::new();
    let wall_type = doc.default_wall_type();
    let floor_type = doc.types_in(Category::Floors)[0];
    doc.transact("Building", |t| {
        let level = t.create_level(None, 0.0)?;
        for x in [0.0, 5000.0] {
            let line = Line2::new(Point2::new(x, 0.0), Point2::new(x, 4000.0));
            let up = WallExtent::Up(3000.0);
            t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
        }
        let square = |a: f64, b: f64, c: f64, d: f64| {
            vec![
                Point2::new(a, b),
                Point2::new(c, b),
                Point2::new(c, d),
                Point2::new(a, d),
            ]
        };
        let loops = vec![
            square(-100.0, 0.0, 5100.0, 4000.0),
            square(2000.0, 1000.0, 3000.0, 3000.0),
        ];
        t.create_slab(floor_type, level, 0.0, loops)
    })
    .unwrap();
    doc
}

#[test]
fn layers_lean_with_their_wall() {
    use paramaxis_core::{BuiltIn, Layer, LayerFunction, Value, WallStructure};
    let mut doc = building();
    let kind = doc.default_wall_type();
    let wall = doc.instances_of(kind)[0];
    doc.transact("Lean", |t| {
        let usual = t.add_usual_materials()?;
        let layer = |function, thickness, i: usize| Layer {
            material: Some(usual[i]),
            ..Layer::new(function, thickness)
        };
        let outer = layer(LayerFunction::Finish, 50.0, 0);
        let core = layer(LayerFunction::Structure, 150.0, 1);
        t.set_structure(kind, WallStructure::new(vec![outer], vec![core], vec![])?)?;
        t.set_parameter(wall, BuiltIn::Slant, Value::Angle(0.4))
    })
    .unwrap();
    let model = BuildingModel::new(&doc);
    assert!(model.walls()[&wall].is_leaning());
    let (a, b) = (Point2::new(-5000.0, 2000.0), Point2::new(4000.0, 2000.0));
    let plane = Plane::section(Line2::new(a, b));
    let found = cut_layers(&model, &plane);
    let area = |outline: &[(f64, f64)]| {
        let next = outline.iter().cycle().skip(1);
        let twice = outline.iter().zip(next);
        let twice: f64 = twice.map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
        twice.abs() / 2.0
    };
    let all = found.faces.iter().filter(|(f, _)| f.id == wall);
    let (mut areas, mut count) = ([0.0; 2], 0);
    let first = all.clone().next().unwrap().1;
    for (face, coat) in all {
        areas[usize::from(*coat != first)] += area(&face.outline);
        count += 1;
    }
    assert!((areas[0] - 50.0 * 3000.0).abs() < 1.0, "{areas:?}");
    assert!((areas[1] - 150.0 * 3000.0).abs() < 1.0, "{areas:?}");
    // One meets the other all the way up.
    let joints = found.joints.iter().filter(|(id, _)| *id == wall);
    assert_eq!(joints.clone().count() * 2, count);
    let up: f64 = joints.map(|(_, [a, b])| (a.1 - b.1).abs()).sum();
    assert!((up - 3000.0).abs() < 1.0);

    // A plan shows them where they are at the height of its cut.
    let level = doc.levels()[0];
    let walls = paramaxis_tools::walls_on(&doc, model.walls(), level, 1200.0).unwrap();
    let layers = paramaxis_tools::layer_shapes_on(&doc, model.walls(), &walls, level, 1200.0);
    let layers: Vec<_> = layers.iter().filter(|l| l.id == wall).collect();
    let whole = &model.walls()[&wall].outlines_at(1200.0)[0];
    let range = |points: &[Point2]| {
        let xs = points.iter().map(|p| p.x);
        xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
    };
    let (low, high) = range(whole);
    let spans: Vec<_> = layers.iter().map(|l| range(&l.outlines[0])).collect();
    assert_eq!(spans.len(), 2);
    let least = spans.iter().map(|s| s.0).fold(f64::MAX, f64::min);
    let most = spans.iter().map(|s| s.1).fold(f64::MIN, f64::max);
    assert!((least - low).abs() < 1e-6 && (most - high).abs() < 1e-6);
    assert!((low + 100.0).abs() > 400.0, "well away from its foot");
}
