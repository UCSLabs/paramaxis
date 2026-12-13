//! Slope arrows, and the soffits that use them.

mod common;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// 8 by 6 metres, sloping along an arrow.
fn sloping(from: Point2, to: Point2, tail: f64, head: f64) -> Boundary {
    let arrow = SlopeArrow {
        line: Line2::new(from, to),
        tail,
        head,
    };
    Boundary {
        profile: Some(arrow.into()),
        ..vec![vec![
            at(0.0, 0.0),
            at(8000.0, 0.0),
            at(8000.0, 6000.0),
            at(0.0, 6000.0),
        ]]
        .into()
    }
}

fn add(p: &mut Project, category: Category, boundary: Boundary) -> Result<ElementId> {
    let (kind, level) = (p.doc.types_in(category)[0], p.l1);
    p.doc
        .transact("Slab", |t| t.create_slab(kind, level, 1000.0, boundary))
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 0.01, "{a} is not {b}");
}

#[test]
fn an_arrow_slopes_all_of_a_floor() {
    let mut p = project();
    // Falls 100 in every 4 metres, from a tail that is not at an edge.
    let arrow = sloping(at(2000.0, 3000.0), at(6000.0, 3000.0), 0.0, -100.0);
    let floor = add(&mut p, Category::Floors, arrow.clone()).unwrap();
    let shape = p.doc.slab_shape(floor).unwrap();
    let top = |x: f64| shape.underside(at(x, 1000.0)).unwrap() + shape.thickness;
    // Its height is that of its top, at the tail.
    near(top(2000.0), 1000.0);
    near(top(6000.0), 900.0);
    near(top(1.0), 1049.975);
    near(shape.bottom + shape.thickness, 850.0);
    near(shape.top, 1050.0);
    // As thick as its type says, measured square to the slope.
    near(shape.thickness * (100f64 / 4000.0).atan().cos(), 200.0);
    assert_eq!(p.doc.slab_boundary(floor), Ok(arrow.clone()));
    assert_eq!(arrow.profile.unwrap().arrow().unwrap().head, -100.0);

    // It turns with the floor.
    let turn = Transform::rotation(at(0.0, 0.0), std::f64::consts::FRAC_PI_2);
    p.doc
        .transact("Rotate", |t| t.transform(&[floor].into(), &turn))
        .unwrap();
    let shape = p.doc.slab_shape(floor).unwrap();
    near(
        shape.underside(at(-3000.0, 6000.0)).unwrap() + shape.thickness,
        900.0,
    );
}

#[test]
fn everything_flat_can_slope_but_not_two_ways() {
    let mut p = project();
    let up = sloping(at(0.0, 0.0), at(0.0, 6000.0), 100.0, 700.0);
    for category in [Category::Ceilings, Category::Soffits, Category::Roofs] {
        let made = add(&mut p, category, up.clone()).unwrap();
        let shape = p.doc.slab_shape(made).unwrap();
        near(shape.underside(at(4000.0, 0.1)).unwrap(), 1100.01);
        near(shape.underside(at(4000.0, 3000.0)).unwrap(), 1400.0);
    }
    let both = Boundary {
        slopes: vec![vec![Some(0.5); 4]],
        ..up.clone()
    };
    assert!(add(&mut p, Category::Roofs, both).is_err());
    let steep = sloping(at(0.0, 0.0), at(100.0, 0.0), 0.0, 1000.0);
    assert!(add(&mut p, Category::Floors, steep).is_err());
    let nowhere = sloping(at(0.0, 0.0), at(0.0, 0.0), 0.0, 100.0);
    assert!(add(&mut p, Category::Floors, nowhere).is_err());
    // Only a roof has a shape drawn from the side.
    let mut bent = up;
    let profile = bent.profile.as_mut().unwrap();
    profile.points.insert(1, at(0.5, 2000.0));
    assert!(add(&mut p, Category::Floors, bent).is_err());
}

#[test]
fn walls_reach_up_to_what_slopes() {
    let mut p = project();
    let up = sloping(at(0.0, 0.0), at(0.0, 6000.0), 1000.0, 1600.0);
    let soffit = add(&mut p, Category::Soffits, up).unwrap();
    let kind = p.doc.default_wall_type();
    let (level, line) = (p.l1, Line2::new(at(4000.0, 0.0), at(4000.0, 6000.0)));
    let wall = p.doc.transact("Wall", |t| {
        let up = WallExtent::Up(3000.0);
        let wall = t.create_wall(&WallPlacement::new(kind, level, line, up))?;
        t.attach_top(wall, Some(soffit))?;
        Ok(wall)
    });
    let model = BuildingModel::new(&p.doc);
    near(model.walls()[&wall.unwrap()].top_at(3000.0), 2300.0);
}
