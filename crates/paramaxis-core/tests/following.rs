//! Floors and the like that follow the walls they were picked from.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

/// Walls round a room 5 m by 4 m, 200 mm thick, with a slab out to `out`
/// beyond their outer faces that follows all four.
struct House {
    p: Project,
    walls: Vec<ElementId>,
    slab: ElementId,
}

const CORNERS: [(f64, f64); 4] = [(0.0, 0.0), (5000.0, 0.0), (5000.0, 4000.0), (0.0, 4000.0)];

fn square(out: f64) -> Vec<Point2> {
    let at = |(x, y): (f64, f64)| {
        let shift = |v: f64| if v > 0.0 { v + out } else { -out };
        Point2::new(shift(x), shift(y))
    };
    CORNERS.map(at).to_vec()
}

fn edges(points: &[Point2]) -> Vec<Line2> {
    let next = points.iter().cycle().skip(1);
    points
        .iter()
        .zip(next)
        .map(|(a, b)| Line2::new(*a, *b))
        .collect()
}

fn house(category: Category, out: f64, slopes: Vec<Vec<Option<f64>>>) -> House {
    let mut p = project();
    let walls = edges(&CORNERS.map(|(x, y)| Point2::new(x, y)));
    let walls: Vec<_> = walls
        .into_iter()
        .map(|line| {
            let mut placement = p.placement(WallExtent::Up(3000.0));
            placement.line = line;
            p.wall(&placement)
        })
        .collect();
    let half = p.doc.wall_geometry(walls[0]).unwrap().width / 2.0;
    let points = square(half + out);
    let picked: Vec<_> = edges(&points).into_iter().zip(walls.clone()).collect();
    let (kind, level) = (p.doc.types_in(category)[0], p.l1);
    let slab = p
        .doc
        .transact("Slab", |t| {
            let boundary = Boundary {
                loops: vec![points],
                slopes,
                ..Boundary::default()
            };
            let id = t.create_slab(kind, level, 0.0, boundary)?;
            t.follow_walls(id, &picked)?;
            Ok(id)
        })
        .unwrap();
    House { p, walls, slab }
}

impl House {
    fn floor() -> Self {
        house(Category::Floors, 0.0, vec![])
    }

    fn slide(&mut self, ids: &[ElementId], dx: f64, dy: f64) {
        let ids: BTreeSet<_> = ids.iter().copied().collect();
        self.p
            .doc
            .transact("Move", |t| t.move_joined(&ids, dx, dy))
            .unwrap();
    }

    fn corners(&self, slab: ElementId) -> Vec<(i64, i64)> {
        let all = self.p.doc.slab_boundary(slab).unwrap().loops;
        let round = |p: &Point2| (p.x.round() as i64, p.y.round() as i64);
        all[0].iter().map(round).collect()
    }

    fn followed(&self, slab: ElementId) -> usize {
        let walls = self.p.doc.slab_walls(slab).unwrap();
        walls.iter().flatten().flatten().count()
    }
}

#[test]
fn a_floor_follows_its_walls() {
    let mut h = House::floor();
    assert_eq!(h.followed(h.slab), 4);
    let before = h.corners(h.slab);
    h.slide(&[h.walls[2]], 0.0, 1000.0);
    let half = -before[0].0;
    assert_eq!(h.corners(h.slab)[2], (5000 + half, 5000 + half));
    assert_eq!(h.corners(h.slab)[3], (-half, 5000 + half));
    assert_eq!(h.corners(h.slab)[..2], before[..2]);
    h.p.doc.undo(1);
    assert_eq!(h.corners(h.slab), before);

    // Files keep which walls they follow.
    h.p.doc = Document::from_file(&h.p.doc.to_file()).unwrap();
    h.slide(&[h.walls[1]], 500.0, 0.0);
    assert_eq!(h.corners(h.slab)[1], (5500 + half, -half));
}

#[test]
fn edges_drawn_by_hand_only_stretch() {
    let mut h = House::floor();
    let points = h.p.doc.slab_boundary(h.slab).unwrap().loops[0].clone();
    let (slab, wall) = (h.slab, h.walls[2]);
    h.p.doc
        .transact("Edit", |t| {
            t.set_slab_boundary(slab, vec![points.clone()])?;
            t.follow_walls(slab, &[(edges(&points)[2], wall)])
        })
        .unwrap();
    assert_eq!(h.followed(slab), 1);
    let before = h.corners(slab);
    h.slide(&h.walls.clone()[1..2], 700.0, 0.0);
    assert_eq!(h.corners(slab), before);
    h.slide(&[wall], 0.0, -300.0);
    let after = h.corners(slab);
    assert_eq!((after[0], after[1]), (before[0], before[1]));
    assert_eq!(after[2], (before[2].0, before[2].1 - 300));
}

#[test]
fn a_roof_keeps_its_overhang_and_slopes() {
    let slope = Some(0.5);
    let slopes = vec![vec![slope, None, slope, None]];
    let mut h = house(Category::Roofs, 300.0, slopes.clone());
    let before = h.corners(h.slab);
    h.slide(&[h.walls[0]], 0.0, -800.0);
    assert_eq!(h.corners(h.slab)[0], (before[0].0, before[0].1 - 800));
    assert_eq!(h.p.doc.slab_boundary(h.slab).unwrap().slopes, slopes);
}

#[test]
fn walls_in_line_that_part_leave_a_step() {
    let mut h = House::floor();
    let front = h.walls[0];
    let rest =
        h.p.doc
            .transact("Split", |t| t.split_wall(front, Point2::new(2000.0, 0.0)))
            .unwrap();
    // The whole edge follows the first part, until the floor is picked again.
    let half = -h.corners(h.slab)[0].0;
    let mut points = square(half as f64);
    points.insert(1, Point2::new(2000.0, -half as f64));
    let walls = [front, rest, h.walls[1], h.walls[2], h.walls[3]];
    let picked: Vec<_> = edges(&points).into_iter().zip(walls).collect();
    let slab = h.slab;
    h.p.doc
        .transact("Edit", |t| {
            t.set_slab_boundary(slab, vec![points])?;
            t.follow_walls(slab, &picked)
        })
        .unwrap();
    let ids = [rest].into();
    h.p.doc
        .transact("Move", |t| {
            t.transform(&ids, &Transform::translation(0.0, -600.0))
        })
        .unwrap();
    let corners = h.corners(slab);
    assert_eq!(corners.len(), 6);
    assert!(corners.contains(&(2000, -half)) && corners.contains(&(2000, -half - 600)));
    assert_eq!(h.followed(slab), 5);
}

#[test]
fn it_lets_go_of_walls_that_it_leaves() {
    let mut h = House::floor();
    let before = h.corners(h.slab);
    // A copy of everything follows the copies, and a copy alone nothing.
    let all: BTreeSet<_> = h.walls.iter().copied().chain([h.slab]).collect();
    let (slab, alone) = (h.slab, BTreeSet::from([h.slab]));
    let away = Transform::translation(0.0, 20_000.0);
    let (copies, lone) =
        h.p.doc
            .transact("Copy", |t| {
                Ok((t.copy(&all, &away)?, t.copy(&alone, &away)?))
            })
            .unwrap();
    let copy = *copies
        .iter()
        .find(|id| h.p.doc.slab_walls(**id).is_ok())
        .unwrap();
    assert_eq!((h.followed(copy), h.followed(lone[0])), (4, 0));
    let theirs = h.p.doc.slab_walls(copy).unwrap();
    assert!(theirs[0].iter().all(|w| copies.contains(&w.unwrap())));

    // Turned over with its walls, it is still against the same faces.
    let axis = Transform::mirror(line(0.0, -3000.0, 1.0, -3000.0)).unwrap();
    h.p.doc
        .transact("Mirror", |t| t.transform(&all, &axis))
        .unwrap();
    assert_eq!(h.followed(slab), 4);
    let mirrored = h.corners(slab);
    assert_eq!(mirrored[0], (before[0].0, -6000 - before[0].1));
    h.p.doc.undo(1);

    h.slide(&[slab], 100.0, 0.0);
    assert_eq!(h.followed(slab), 0);
    h.p.doc.undo(1);
    let wall = h.walls[2];
    h.p.doc.transact("Delete", |t| t.delete(wall)).unwrap();
    assert_eq!((h.followed(slab), h.corners(slab)), (3, before));
}

#[test]
fn it_follows_the_face_of_a_thicker_wall() {
    let mut h = House::floor();
    let half = -h.corners(h.slab)[0].0;
    let (kind, wall) = (h.p.doc.type_of(h.walls[0]).unwrap(), h.walls[0]);
    h.p.doc
        .transact("Thicker", |t| {
            let thick = t.duplicate_type(kind, "Thick")?;
            let layer = Layer::new(LayerFunction::Structure, 2.0 * half as f64 + 100.0);
            t.set_structure(thick, WallStructure::new(vec![], vec![layer], vec![])?)?;
            t.change_type(wall, thick)
        })
        .unwrap();
    assert_eq!(h.corners(h.slab)[0], (-half, -half - 50));
    // Turned inside out, it is still on the same side.
    h.p.doc.transact("Flip", |t| t.flip_wall(wall)).unwrap();
    assert_eq!(h.corners(h.slab)[0], (-half, -half - 50));
}

#[test]
fn a_split_wall_is_followed_by_both_parts() {
    let mut h = House::floor();
    let before = h.corners(h.slab);
    let half = -before[0].0;
    let wall = h.walls[0];
    let rest =
        h.p.doc
            .transact("Split", |t| t.split_wall(wall, Point2::new(2000.0, 0.0)))
            .unwrap();
    // The edge along it is in two, each following its own part.
    assert_eq!(h.followed(h.slab), 5);
    let followed = h.p.doc.slab_walls(h.slab).unwrap();
    assert_eq!(followed[0][..2], [Some(wall), Some(rest)]);
    let corners = h.corners(h.slab);
    assert_eq!(corners.len(), 5);
    assert_eq!(corners[1], (2000, -half));
    // And it still goes along with the other walls.
    h.slide(&[h.walls[2]], 0.0, 1000.0);
    assert_eq!(h.corners(h.slab)[3], (5000 + half, 5000 + half));
    // Undone, it is one edge again.
    h.p.doc.undo(2);
    assert_eq!(h.corners(h.slab), before);
    assert_eq!(h.followed(h.slab), 4);
}

#[test]
fn a_shaft_follows_its_walls() {
    let mut h = House::floor();
    // Inside the walls, against their inner faces.
    let half = h.p.doc.wall_geometry(h.walls[0]).unwrap().width / 2.0;
    let points = square(-half);
    let picked: Vec<_> = edges(&points).into_iter().zip(h.walls.clone()).collect();
    let (l1, l2) = (h.p.l1, h.p.l2);
    let top = TopConstraint::Level {
        level: l2,
        offset: 0.0,
    };
    let shaft =
        h.p.doc
            .transact("Shaft", |t| {
                let id = t.create_shaft(l1, 0.0, top, vec![points])?;
                t.follow_walls(id, &picked)?;
                Ok(id)
            })
            .unwrap();
    let corners = |h: &House| {
        let loops = h.p.doc.shaft_shape(shaft).unwrap().loops;
        let round = |p: &Point2| (p.x.round() as i64, p.y.round() as i64);
        loops[0].iter().map(round).collect::<Vec<_>>()
    };
    let before = corners(&h);
    let half = half as i64;
    h.slide(&[h.walls[2]], 0.0, 1000.0);
    assert_eq!(corners(&h)[2], (5000 - half, 5000 - half));
    assert_eq!(corners(&h)[..2], before[..2]);
    // A split wall is followed by both parts.
    let wall = h.walls[0];
    let rest =
        h.p.doc
            .transact("Split", |t| t.split_wall(wall, Point2::new(2000.0, 0.0)))
            .unwrap();
    assert_eq!(corners(&h).len(), 5);
    assert_eq!(corners(&h)[1], (2000, half));
    h.slide(&[rest], 0.0, -300.0);
    assert_eq!(corners(&h)[2], (2000, half - 300), "{:?}", corners(&h));
    h.p.doc.undo(2);
    assert_eq!(corners(&h).len(), 4);
    // Kept in files, and forgotten when drawn again by hand.
    h.p.doc = Document::from_file(&h.p.doc.to_file()).unwrap();
    h.slide(&[h.walls[1]], 500.0, 0.0);
    assert_eq!(corners(&h)[1], (5500 - half, half));
    let by_hand = vec![square(-1000.0)];
    h.p.doc
        .transact("Edit", |t| t.set_shaft_boundary(shaft, by_hand.clone()))
        .unwrap();
    h.slide(&[h.walls[1]], 500.0, 0.0);
    assert_eq!(corners(&h)[1], (4000, 1000), "it stays where it was drawn");
}

#[test]
fn what_walls_leave_no_room_is_said_to_be_left_behind() {
    let mut h = House::floor();
    let all: BTreeSet<_> = h.walls.iter().copied().collect();
    assert!(h.p.doc.left_behind(&all).is_empty());
    let before = h.corners(h.slab);
    // The east wall turns to run along the north one, which leaves no corner
    // between them.
    let east = h.walls[1];
    let was = h.p.doc.wall_geometry(east).unwrap().centerline;
    let along = Line2::new(Point2::new(5000.0, 4000.0), Point2::new(0.0, 4000.0));
    let moved = h.p.doc.transact("Turn", |t| t.set_wall_line(east, along));
    moved.unwrap();
    assert_eq!(h.corners(h.slab), before, "it stays as it was");
    assert_eq!(h.p.doc.left_behind(&[east].into()), [h.slab]);
    // And is not once there is room again.
    let back = h.p.doc.transact("Back", |t| t.set_wall_line(east, was));
    back.unwrap();
    assert!(h.p.doc.left_behind(&all).is_empty());
}
