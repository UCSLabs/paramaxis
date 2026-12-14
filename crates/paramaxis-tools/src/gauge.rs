//! Distances from what is selected to what is either side of it, for typing a
//! new one into.

use paramaxis_core::{
    Category, DimensionShape, Document, ElementId, Line2, Part, Point2, Reference,
};

use crate::plan::PlanWall;

/// What distances are measured to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Measures {
    /// The middles of walls, and not their faces.
    pub wall_centres: bool,
    /// The middles of doors and windows, and not their edges.
    pub opening_centres: bool,
}

/// One distance that moves an element when it is changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Gauge {
    pub element: ElementId,
    /// With one length only.
    pub shape: DimensionShape,
    /// The way the element goes to make it longer.
    away: (f64, f64),
    /// What a dimension that stays would measure between, if there can be one.
    pub references: Option<[Reference; 2]>,
    /// The dimension that it is part of, if it was there already.
    pub dimension: Option<ElementId>,
    /// Whether that holds it as it is.
    pub locked: bool,
}

impl Gauge {
    pub fn length(&self) -> f64 {
        self.shape.lengths[0]
    }

    /// How far the element has to move for another length.
    pub fn shift(&self, length: f64) -> (f64, f64) {
        let by = length - self.length();
        (self.away.0 * by, self.away.1 * by)
    }

    /// Between a point on the element and one on something else, with the
    /// places that the lines to each start from.
    fn between(
        element: ElementId,
        [own, other]: [Point2; 2],
        feet: [Point2; 2],
        references: Option<[Reference; 2]>,
    ) -> Option<Self> {
        let (x, y) = (own.x - other.x, own.y - other.y);
        let length = x.hypot(y);
        (length > 1.0).then(|| Self {
            element,
            shape: DimensionShape {
                points: vec![own, other],
                witnesses: vec![Line2::new(feet[0], own), Line2::new(feet[1], other)],
                lengths: vec![length],
                references: references.map_or(vec![], |r| r.to_vec()),
                locked: vec![],
                is_equal: false,
                says_equal: false,
                style: Default::default(),
            },
            away: (x / length, y / length),
            references,
            dimension: None,
            locked: false,
        })
    }
}

fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

fn sub(a: Point2, b: Point2) -> (f64, f64) {
    (a.x - b.x, a.y - b.y)
}

fn along(p: Point2, way: (f64, f64), by: f64) -> Point2 {
    Point2::new(p.x + way.0 * by, p.y + way.1 * by)
}

fn is_parallel(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 * b.1 - a.1 * b.0).abs() < 1e-4
}

/// Where a line starts and ends along a direction from a point.
fn range(line: Line2, from: Point2, way: (f64, f64)) -> [f64; 2] {
    let [a, b] = [line.start, line.end].map(|p| dot(sub(p, from), way));
    [a.min(b), a.max(b)]
}

fn middle_of(wall: &PlanWall) -> Line2 {
    let [a, b] = wall.faces;
    let middle = |p: Point2, q: Point2| Point2::new((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
    match dot(a.direction_at(0.0), b.direction_at(0.0)) < 0.0 {
        true => Line2::new(middle(a.start, b.end), middle(a.end, b.start)),
        false => Line2::new(middle(a.start, b.start), middle(a.end, b.end)),
    }
}

/// The lines of a straight wall that are measured to.
fn sides(wall: &PlanWall, to: Measures) -> Vec<(Reference, Line2)> {
    let element = wall.id;
    let lines = match to.wall_centres {
        true => vec![(Part::Centre, middle_of(wall))],
        false => vec![
            (Part::Exterior, wall.faces[0]),
            (Part::Interior, wall.faces[1]),
        ],
    };
    let lines = lines.into_iter();
    lines
        .map(|(part, line)| (Reference { element, part }, line))
        .collect()
}

fn straight_sides(walls: &[PlanWall], to: Measures) -> impl Iterator<Item = (Reference, Line2)> {
    let straight = walls.iter().filter(|w| !w.location_line.is_arc());
    straight.flat_map(move |w| sides(w, to))
}

/// Distances from one element to what is next to it on each side. `clear` is
/// how far from a wall to write those along it.
pub fn gauges(
    doc: &Document,
    walls: &[PlanWall],
    id: ElementId,
    clear: f64,
    to: Measures,
) -> Vec<Gauge> {
    if let Some(wall) = walls.iter().find(|w| w.id == id) {
        return match wall.location_line.is_arc() {
            true => vec![],
            false => beside_wall(doc, walls, wall, to),
        };
    }
    let host = walls.iter().find(|w| w.openings.iter().any(|o| o.id == id));
    if let Some(host) = host {
        return match host.location_line.is_arc() {
            true => vec![],
            false => along_wall(walls, host, id, clear, to),
        };
    }
    let guides = doc
        .straight_grids()
        .into_iter()
        .chain(doc.reference_planes());
    if let Some((_, line)) = guides.into_iter().find(|(other, _)| *other == id) {
        return beside_guide(doc, walls, (id, line), to);
    }
    beside_component(doc, walls, id, to)
}

/// What is nearest to a line on one side of it, among those level with part of
/// it. Gives the distance, and where along the line the two are side by side.
fn nearest(
    line: Line2,
    out: (f64, f64),
    others: impl Iterator<Item = (Reference, Line2)>,
    is_endless: bool,
) -> Option<(Reference, f64, f64)> {
    let way = line.direction_at(0.0);
    let own = range(line, line.start, way);
    let found = others.filter_map(|(reference, other)| {
        if other.is_arc() || !is_parallel(way, other.direction_at(0.0)) {
            return None;
        }
        let gap = dot(sub(other.start, line.start), out);
        let theirs = match is_endless {
            true => own,
            false => range(other, line.start, way),
        };
        let shared = [own[0].max(theirs[0]), own[1].min(theirs[1])];
        (gap > 1.0 && shared[1] - shared[0] > 1.0)
            .then(|| (reference, gap, (shared[0] + shared[1]) / 2.0))
    });
    found.min_by(|a, b| a.1.total_cmp(&b.1))
}

fn guide_lines(doc: &Document, but: ElementId) -> impl Iterator<Item = (Reference, Line2)> {
    let all = doc
        .straight_grids()
        .into_iter()
        .chain(doc.reference_planes());
    all.filter(move |(id, _)| *id != but)
        .map(|(element, line)| {
            let part = Part::Centre;
            (Reference { element, part }, line)
        })
}

fn beside_wall(doc: &Document, walls: &[PlanWall], wall: &PlanWall, to: Measures) -> Vec<Gauge> {
    let own = sides(wall, to);
    let (_, face) = own[0];
    let way = face.direction_at(0.0);
    let mut out = (-way.1, way.0);
    if dot(sub(face.start, wall.faces[1].start), out) < 0.0 {
        out = (-out.0, -out.1);
    }
    // Outwards from the first face, and the other way from the last.
    let ways = [(own[0], out), (own[own.len() - 1], (-out.0, -out.1))];
    let sides = ways.into_iter().filter_map(|((from, face), out)| {
        let way = face.direction_at(0.0);
        let others = straight_sides(walls, to).filter(|(r, _)| r.element != wall.id);
        let found = nearest(face, out, others, false)
            .or_else(|| nearest(face, out, guide_lines(doc, wall.id), true));
        let (reference, gap, at) = found?;
        let own = along(face.start, way, at);
        let ends = [own, along(own, out, gap)];
        Gauge::between(wall.id, ends, ends, Some([from, reference]))
    });
    sides.collect()
}

fn beside_guide(
    doc: &Document,
    walls: &[PlanWall],
    (id, line): (ElementId, Line2),
    to: Measures,
) -> Vec<Gauge> {
    if line.is_arc() {
        return vec![];
    }
    let (x, y) = line.direction_at(0.0);
    let sides = [(-y, x), (y, -x)].into_iter().filter_map(|out| {
        let found = nearest(line, out, guide_lines(doc, id), true)
            .or_else(|| nearest(line, out, straight_sides(walls, to), false));
        let (reference, gap, _) = found?;
        // Clear of the building, near the end with the name.
        let own = along(line.start, (x, y), line.length() * 0.1);
        let part = Part::Centre;
        let ends = [own, along(own, out, gap)];
        Gauge::between(
            id,
            ends,
            ends,
            Some([Reference { element: id, part }, reference]),
        )
    });
    sides.collect()
}

/// A door or window, measured to the next one, the next wall or the end of its
/// own wall.
fn along_wall(
    walls: &[PlanWall],
    host: &PlanWall,
    id: ElementId,
    clear: f64,
    to: Measures,
) -> Vec<Gauge> {
    let line = host.location_line;
    let way = line.direction_at(0.0);
    let place = |p: Point2| dot(sub(p, line.start), way);
    let edges = |o: &crate::PlanOpening| {
        let [near, far] = o.ends.map(|[a, _]| place(a));
        match to.opening_centres {
            true => vec![(Part::Centre, (near + far) / 2.0)],
            false => vec![(Part::Near, near), (Part::Far, far)],
        }
    };
    let Some(opening) = host.openings.iter().find(|o| o.id == id) else {
        return vec![];
    };
    let own = edges(opening);
    let face = host.faces[0];
    let width = face.left_of(host.faces[1].start).abs();
    let out = (-way.1, way.0);
    let side = dot(sub(face.start, host.faces[1].start), out).signum();
    let out = (out.0 * side, out.1 * side);
    let off = dot(sub(face.start, line.start), out);

    // Everything there is along the wall, as places along it.
    let mut marks: Vec<(f64, Option<Reference>)> = vec![(0.0, None), (line.length(), None)];
    for other in host.openings.iter().filter(|o| o.id != id) {
        for (part, at) in edges(other) {
            let element = other.id;
            marks.push((at, Some(Reference { element, part })));
        }
    }
    for (reference, other) in straight_sides(walls, to).filter(|(r, _)| r.element != host.id) {
        let reaches = || {
            let [a, b] = range(other, line.start, out);
            a <= off + 10.0 && b >= off - width - 10.0
        };
        if dot(other.direction_at(0.0), way).abs() < 1e-4 && reaches() {
            marks.push((place(other.start), Some(reference)));
        }
    }
    let (first, last) = (own[0], own[own.len() - 1]);
    // Where the wall ends at another, it is the other that is measured to.
    marks.sort_by_key(|(_, reference)| reference.is_none());
    let nearest = |from: f64, way: f64| {
        let gap = |at: f64| (at - from) * way;
        let there = marks.iter().filter(|(at, _)| gap(*at) > 1.0);
        there.min_by(|a, b| gap(a.0).total_cmp(&gap(b.0)))
    };
    let sides = [
        (first.0, first.1, nearest(first.1, -1.0)),
        (last.0, last.1, nearest(last.1, 1.0)),
    ];
    let gauges = sides.into_iter().filter_map(|(part, from, to)| {
        let (to, reference) = to?;
        let on = |at: f64, up: f64| along(along(line.start, way, at), out, off + up);
        let element = id;
        Gauge::between(
            id,
            [on(from, clear), on(*to, clear)],
            [on(from, 0.0), on(*to, 0.0)],
            reference.map(|r| [Reference { element, part }, r]),
        )
    });
    gauges.collect()
}

/// Furniture, columns and the like, from their middles to the nearest wall and
/// the nearest square to that.
fn beside_component(doc: &Document, walls: &[PlanWall], id: ElementId, to: Measures) -> Vec<Gauge> {
    use Category as C;
    let stands = doc.category(id).is_ok_and(|c| {
        !c.is_slab()
            && !matches!(
                c,
                C::Rooms | C::Areas | C::Stairs | C::Ramps | C::Railings | C::Shafts | C::Levels
            )
    });
    let Some(middle) = doc.anchor(id).filter(|_| stands && doc.is_component(id)) else {
        return vec![];
    };
    // Only faces that it is in front of.
    let facing = straight_sides(walls, to).filter_map(|(_, face)| {
        let way = face.direction_at(0.0);
        let at = dot(sub(middle, face.start), way);
        let foot = along(face.start, way, at);
        let gap = (middle.x - foot.x).hypot(middle.y - foot.y);
        (at >= 0.0 && at <= face.length() && gap > 1.0).then_some((gap, foot, way))
    });
    let mut facing: Vec<_> = facing.collect();
    facing.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(first) = facing.first() else {
        return vec![];
    };
    let mut rest = facing.iter();
    let second = rest.find(|(_, _, way)| dot(*way, first.2).abs() < 1e-4);
    let both = [Some(first), second].into_iter().flatten();
    both.filter_map(|(_, foot, _)| {
        let ends = [middle, *foot];
        Gauge::between(id, ends, ends, None)
    })
    .collect()
}

/// The lengths in a dimension between one element and others, if any are.
pub fn gauges_in(
    doc: &Document,
    dimension: ElementId,
    shape: &DimensionShape,
    id: ElementId,
) -> Vec<Gauge> {
    // A door goes with its wall, so how far it is along that stays the same.
    let is_own = |r: &Reference| r.element == id || doc.host_of(r.element) == Ok(id);
    let lengths = (0..shape.lengths.len()).filter_map(|i| {
        let pair = [shape.references.get(i)?, shape.references.get(i + 1)?];
        let (own, other) = match pair.map(is_own) {
            [true, false] => (i, i + 1),
            [false, true] => (i + 1, i),
            _ => return None,
        };
        // What is between the ends is put back, and an end stretches them all.
        let count = shape.lengths.len();
        if shape.is_equal && own != 0 && own != count {
            return None;
        }
        let gauge = Gauge::between(
            id,
            [shape.points[own], shape.points[other]],
            [shape.witnesses[own].start, shape.witnesses[other].start],
            Some([shape.references[own], shape.references[other]]),
        )?;
        let times = if shape.is_equal { count as f64 } else { 1.0 };
        Some(Gauge {
            dimension: Some(dimension),
            locked: shape.locked.get(i) == Some(&true),
            away: (gauge.away.0 * times, gauge.away.1 * times),
            shape: DimensionShape {
                says_equal: shape.says_equal,
                style: shape.style.clone(),
                ..gauge.shape
            },
            ..gauge
        })
    });
    lengths.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::walls_on;
    use paramaxis_core::{BuildingModel, OpeningPlacement, WallExtent, WallPlacement, starter};

    const CLEAR: f64 = 500.0;

    /// 6 × 4 m to the centres of walls 200 mm thick, with a door and a window in
    /// the lower one.
    fn building() -> (Document, Vec<ElementId>, [ElementId; 2]) {
        let mut doc = starter::empty().unwrap();
        let at = Point2::new;
        let (kind, level) = (doc.default_wall_type(), doc.levels()[0]);
        let (doors, windows) = (
            doc.types_in(Category::Doors)[0],
            doc.types_in(Category::Windows)[0],
        );
        let corners = [at(0.0, 0.0), at(6e3, 0.0), at(6e3, 4e3), at(0.0, 4e3)];
        let (walls, openings) = doc
            .transact("Room", |t| {
                let mut walls = vec![];
                for i in 0..4 {
                    let line = Line2::new(corners[i], corners[(i + 1) % 4]);
                    let extent = WallExtent::Up(3000.0);
                    walls.push(t.create_wall(&WallPlacement::new(kind, level, line, extent))?);
                }
                let mut place = |type_id, along| {
                    t.place_opening(&OpeningPlacement {
                        type_id,
                        host: walls[0],
                        level,
                        along,
                        sill: 0.0,
                        opens_out: false,
                        hinge_far: false,
                    })
                };
                let openings = [place(doors, 1500.0)?, place(windows, 4000.0)?];
                Ok((walls, openings))
            })
            .unwrap();
        (doc, walls, openings)
    }

    fn found(doc: &Document, id: ElementId) -> Vec<Gauge> {
        let model = BuildingModel::new(doc);
        let walls = walls_on(doc, model.walls(), doc.levels()[0], 1200.0).unwrap();
        gauges(doc, &walls, id, CLEAR, Measures::default())
    }

    fn width(doc: &Document, id: ElementId) -> f64 {
        let shape = doc.wall_shape(doc.host_of(id).unwrap()).unwrap();
        let opening = shape.openings().iter().find(|o| o.id == id).unwrap();
        opening.to - opening.from
    }

    fn set(doc: &mut Document, gauge: &Gauge, length: f64) {
        let (dx, dy) = gauge.shift(length);
        let ids = [gauge.element].into();
        doc.transact("Move", |t| t.move_joined(&ids, dx, dy))
            .unwrap();
    }

    #[test]
    fn walls_are_measured_to_the_face_of_the_next() {
        let (mut doc, walls, _) = building();
        let sides = found(&doc, walls[1]);
        assert_eq!(sides.len(), 1, "there is nothing outside it");
        let thick = doc.wall_geometry(walls[1]).unwrap().width;
        assert!((sides[0].length() - 6e3 + thick).abs() < 1e-6);
        set(&mut doc, &sides[0], 5000.0);
        let moved = &found(&doc, walls[1])[0];
        assert!((moved.length() - 5000.0).abs() < 1e-6);
        // From the other end, it is the other wall that moves.
        let other = found(&doc, walls[3]).remove(0);
        set(&mut doc, &other, 5500.0);
        assert!((found(&doc, walls[1])[0].length() - 5500.0).abs() < 1e-6);
        let x = |id| doc.wall_geometry(id).unwrap().location_line.start.x;
        assert!((x(walls[3]) + 500.0).abs() < 1e-6);
    }

    #[test]
    fn doors_are_measured_along_their_wall() {
        let (mut doc, walls, [door, window]) = building();
        let thick = doc.wall_geometry(walls[0]).unwrap().width;
        let half = |id| width(&doc, id) / 2.0;
        let (a, b) = (half(door), half(window));
        let sides = found(&doc, door);
        let lengths: Vec<_> = sides.iter().map(Gauge::length).collect();
        let expected = [1500.0 - a - thick / 2.0, 2500.0 - a - b];
        assert_eq!(lengths.len(), 2);
        for (got, want) in lengths.iter().zip(expected) {
            assert!((got - want).abs() < 1e-6, "{lengths:?} {expected:?}");
        }
        assert!(sides.iter().all(|g| g.references.is_some()));
        // Written clear of the wall.
        assert!(sides[0].shape.points.iter().all(|p| p.y.abs() > CLEAR));
        set(&mut doc, &sides[0], 100.0);
        let sides = found(&doc, door);
        assert!((sides[0].length() - 100.0).abs() < 1e-6);
        assert!((sides[1].length() - expected[1] - expected[0] + 100.0).abs() < 1e-6);
    }

    #[test]
    fn a_wall_by_itself_has_ends_to_measure_to() {
        let (mut doc, walls, [door, _]) = building();
        doc.transact("Alone", |t| {
            for wall in &walls[1..] {
                t.delete(*wall)?;
            }
            Ok(())
        })
        .unwrap();
        let sides = found(&doc, door);
        let a = width(&doc, door) / 2.0;
        assert!((sides[0].length() - 1500.0 + a).abs() < 1e-6);
        assert!(sides[0].references.is_none() && sides[1].references.is_some());
        assert!(found(&doc, walls[0]).is_empty());
    }

    #[test]
    fn grids_and_furniture_are_measured_too() {
        let (mut doc, _, _) = building();
        let chairs = doc.types_in(Category::Furniture);
        let level = doc.levels()[0];
        let (grids, chair) = doc
            .transact("More", |t| {
                let mut grid = |x: f64| {
                    t.create_grid(None, Line2::new(Point2::new(x, -2e3), Point2::new(x, 6e3)))
                };
                let grids = [grid(0.0)?, grid(5000.0)?, grid(9000.0)?];
                let kind = match chairs.first() {
                    Some(kind) => *kind,
                    None => {
                        let family = t.load_family("Stool", Category::Furniture)?;
                        t.create_type(family, "Plain")?
                    }
                };
                let chair = t.place_component(kind, level, 0.0, Point2::new(1000.0, 1500.0))?;
                Ok((grids, chair))
            })
            .unwrap();
        let lengths = |doc: &Document, id| {
            let mut lengths: Vec<_> = found(doc, id).iter().map(Gauge::length).collect();
            lengths.sort_by(f64::total_cmp);
            lengths
        };
        assert_eq!(lengths(&doc, grids[1]), [4000.0, 5000.0]);
        let thick = 2.0 * 100.0;
        assert_eq!(
            lengths(&doc, chair),
            [1000.0 - thick / 2.0, 1500.0 - thick / 2.0]
        );
        let nearest = found(&doc, chair).remove(0);
        set(&mut doc, &nearest, 400.0);
        assert!((lengths(&doc, chair)[0] - 400.0).abs() < 1e-6);
    }

    #[test]
    fn only_lengths_to_other_things_change_a_dimension() {
        let (doc, walls, [door, _]) = building();
        let reference = |element, part| Reference { element, part };
        let references = [
            reference(walls[3], Part::Interior),
            reference(walls[3], Part::Exterior),
            reference(door, Part::Near),
            reference(door, Part::Far),
            reference(walls[1], Part::Interior),
        ];
        let shape = doc
            .measure(&references, Point2::new(0.0, -1e3), None)
            .unwrap();
        assert_eq!(shape.references, references);
        let count = |id| gauges_in(&doc, walls[0], &shape, id).len();
        // Its own thickness and the width of the door are not for this.
        assert_eq!([walls[3], door, walls[1]].map(count), [1, 2, 1]);
        // The door goes with its wall, and so do both of its distances.
        assert_eq!(count(walls[0]), 2);
        // Equally spaced, only the ends can be moved, and take the rest along.
        let equal = DimensionShape {
            is_equal: true,
            ..shape
        };
        let of = |id| gauges_in(&doc, walls[0], &equal, id);
        assert!(of(door).is_empty());
        let [end] = &of(walls[1])[..] else { panic!() };
        assert!((end.shift(end.length() + 10.0).0 - 40.0).abs() < 1e-6);
    }

    #[test]
    fn middles_are_measured_to_if_wanted() {
        let (doc, walls, [door, window]) = building();
        let model = BuildingModel::new(&doc);
        let plan = walls_on(&doc, model.walls(), doc.levels()[0], 1200.0).unwrap();
        let to = Measures {
            wall_centres: true,
            opening_centres: true,
        };
        let lengths = |id| {
            let all = gauges(&doc, &plan, id, CLEAR, to);
            assert!(all.iter().all(|g| g.references.is_some()));
            let lengths = all.iter().map(|g| g.length().round());
            lengths.collect::<Vec<_>>()
        };
        assert_eq!(lengths(walls[1]), [6000.0]);
        assert_eq!(lengths(door), [1500.0, 2500.0]);
        assert_eq!(lengths(window), [2500.0, 2000.0]);
        // Only one of the two.
        let to = Measures {
            opening_centres: false,
            ..to
        };
        let half = width(&doc, door) / 2.0;
        let first = gauges(&doc, &plan, door, CLEAR, to).remove(0);
        assert!((first.length() - 1500.0 + half).abs() < 1e-6);
    }
}
