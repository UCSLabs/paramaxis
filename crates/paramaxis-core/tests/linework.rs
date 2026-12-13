//! Edges that one view draws in a way of its own.

mod common;

use common::{Project, line, project};
use paramaxis_core::*;

const ON: EdgeView = EdgeView::Upright(Some(Side::Facing(Facing::South)));

fn found(p: &Project, view: EdgeView, wall: ElementId) -> Vec<Relined> {
    let model = BuildingModel::new(&p.doc);
    let mut all = p.doc.view_edges(view, &model);
    all.remove(&wall).unwrap_or_default()
}

fn set(p: &mut Project, view: EdgeView, of: ElementId, edge: [Place; 2], line: EdgeLine) {
    let model = BuildingModel::new(&p.doc);
    let done = p.doc.transact("Linework", |t| {
        t.set_view_edges(view, &model, of, &[edge], line)
    });
    done.unwrap();
}

/// A wall 4 m long and the bottom edge of its south face.
fn start() -> (Project, ElementId, [Place; 2]) {
    let mut p = project();
    let wall = p.wall_to_l2();
    let g = p.doc.wall_geometry(wall).unwrap();
    let line = g.interior_face;
    let z = g.base_elevation;
    let edge = [line.start, line.end].map(|q| [q.x, q.y, z]);
    (p, wall, edge)
}

fn is_near(a: [Place; 2], b: [Place; 2]) -> bool {
    let all = a.iter().flatten().zip(b.iter().flatten());
    all.into_iter().all(|(a, b)| (a - b).abs() < 1e-6)
}

#[test]
fn edges_go_with_what_they_are_part_of() {
    let (mut p, wall, edge) = start();
    let plan = EdgeView::Plan(p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap());
    set(&mut p, ON, wall, edge, EdgeLine::Invisible);
    set(&mut p, plan, wall, edge, EdgeLine::Invisible);
    assert!(is_near(found(&p, ON, wall)[0].ends, edge));
    assert_eq!(found(&p, ON, wall)[0].graphics, None);
    // Only in those two views.
    assert!(found(&p, EdgeView::Upright(None), wall).is_empty());

    let before = p.doc.wall_geometry(wall).unwrap().interior_face;
    let turned = Transform::rotation(Point2::new(500.0, 900.0), 0.7);
    let all = [wall].into();
    p.doc
        .transact("Turn", |t| t.transform(&all, &turned))
        .unwrap();
    p.doc
        .transact("Raise", |t| t.move_level(p.l1, 400.0))
        .unwrap();
    let face = p.doc.wall_geometry(wall).unwrap().interior_face;
    assert_ne!(face, before);
    let at = |z| [face.start, face.end].map(|q| [q.x, q.y, z]);
    assert!(is_near(found(&p, ON, wall)[0].ends, at(400.0)));
    assert!(is_near(found(&p, plan, wall)[0].ends, at(0.0)));

    let mirror = Transform::mirror(line(0.0, 0.0, 0.0, 1000.0)).unwrap();
    p.doc
        .transact("Mirror", |t| t.transform(&all, &mirror))
        .unwrap();
    let face = p.doc.wall_geometry(wall).unwrap().interior_face;
    let ends = found(&p, plan, wall)[0].ends;
    let on = |q: Place| face.left_of(Point2::new(q[0], q[1])).abs() < 1e-6;
    assert!(ends.into_iter().all(on), "{ends:?} is not on {face:?}");
}

#[test]
fn part_of_an_edge_can_go_back_to_usual() {
    let (mut p, wall, [a, b]) = start();
    let made = p
        .doc
        .transact("Style", |t| t.create_line_style("Fence", None));
    let style = made.unwrap();
    let at = |share: f64| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share);
    set(&mut p, ON, wall, [a, b], EdgeLine::Invisible);
    set(&mut p, ON, wall, [at(0.25), at(0.5)], EdgeLine::Usual);
    set(&mut p, ON, wall, [at(0.75), b], EdgeLine::Style(style));
    let edges = found(&p, ON, wall);
    let runs = divide(&edges, &[a, b]);
    let lines: Vec<_> = runs.iter().map(|(e, _)| e.map(|e| e.line)).collect();
    use EdgeLine::{Invisible, Style};
    let wanted = [Some(Invisible), None, Some(Invisible), Some(Style(style))];
    assert_eq!(lines, wanted);
    let share = |q: &Place| (q[0] - a[0]).hypot(q[1] - a[1]) / (b[0] - a[0]).hypot(b[1] - a[1]);
    let ends: Vec<_> = runs.iter().map(|(_, run)| share(&run[1])).collect();
    let wanted = [0.25, 0.5, 0.75, 1.0];
    assert!(ends.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-9));
    assert_eq!(p.doc.lines_with(style), 1);

    // A line that is not on it is not changed.
    let beside = [a, b].map(|q| [q[0], q[1] + 5.0, q[2]]);
    assert_eq!(divide(&edges, &beside).len(), 1);

    // Without its style, that part is as usual again. Undone, it is not.
    p.doc.transact("Delete", |t| t.delete(style)).unwrap();
    assert!(
        found(&p, ON, wall)
            .iter()
            .all(|e| e.line == EdgeLine::Invisible)
    );
    p.doc.undo(1);
    assert_eq!(found(&p, ON, wall).len(), edges.len());
    p.doc.transact("Delete", |t| t.delete(wall)).unwrap();
    assert!(found(&p, ON, wall).is_empty());
    assert!(Document::from_file(&p.doc.to_file()).is_ok());
}

#[test]
fn a_curve_is_one_edge_and_a_corner_is_not() {
    let points = Line2::arc(Point2::new(0.0, 0.0), Point2::new(4000.0, 0.0), 0.5).points();
    let mut lines: Vec<_> = points
        .windows(2)
        .map(|w| [w[0], w[1]].map(|q| [q.x, q.y, 0.0]))
        .collect();
    let curve = lines.len();
    assert!(curve > 3);
    let end = lines[curve - 1][1];
    // Straight up from its end, and one that only crosses it.
    lines.push([end, [end[0], end[1], 2500.0]]);
    lines.push([[2000.0, -5000.0, 0.0], [2000.0, 5000.0, 0.0]]);
    assert_eq!(whole_edge(&lines, 1).len(), curve);
    assert_eq!(whole_edge(&lines, curve).len(), 1);
}

#[test]
fn templates_have_no_say_in_it() {
    let (mut p, wall, edge) = start();
    let south = Some(Side::Facing(Facing::South));
    let made = p.doc.transact("Template", |t| {
        let template = t.create_upright_template("Outside", None)?;
        t.set_upright_template(south, Some(template))
    });
    made.unwrap();
    set(&mut p, ON, wall, edge, EdgeLine::Invisible);
    assert_eq!(found(&p, ON, wall).len(), 1);
}
