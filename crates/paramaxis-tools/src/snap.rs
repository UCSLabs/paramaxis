//! Object, angle and length snapping.

use glam::DVec2;
use paramaxis_core::{ElementId, Line2, Point2};

use crate::geometry::{is_within, nearest_on, point, vec};
use crate::plan::PlanWall;

/// What the pointer has snapped to, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SnapKind {
    Endpoint,
    Intersection,
    Midpoint,
    /// Of an arc.
    Centre,
    Perpendicular,
    Nearest,
    /// The nearest point that a scanner measured.
    Scanned,
    /// In line with the end or a face of another wall.
    Aligned,
    /// A round angle from the start point, or a forced horizontal or vertical.
    Angle,
    Free,
}

impl SnapKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Endpoint => "Endpoint",
            Self::Intersection => "Intersection",
            Self::Midpoint => "Midpoint",
            Self::Centre => "Centre",
            Self::Perpendicular => "Perpendicular",
            Self::Nearest => "Nearest",
            Self::Scanned => "Scanned point",
            Self::Aligned => "Aligned",
            Self::Angle => "Angle",
            Self::Free => "",
        }
    }
}

/// A choice of snapping for the next click only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapOverride {
    Only(SnapKind),
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snap {
    pub point: Point2,
    pub kind: SnapKind,
    /// The wall snapped to.
    pub wall: Option<ElementId>,
    /// What it is in line with: from there to the point.
    pub guides: [Option<Line2>; 2],
}

pub(crate) struct Request<'a> {
    pub at: Point2,
    /// Where the segment being drawn starts.
    pub from: Option<Point2>,
    /// Reach of object snaps.
    pub tolerance: f64,
    /// Keep the segment horizontal or vertical.
    pub orthogonal: bool,
    /// `from` is the opposite corner of a rectangle, not the start of a line.
    pub rectangle: bool,
    pub mode: Option<SnapOverride>,
    /// Further endpoints, such as the start of the chain.
    pub points: &'a [Point2],
    /// Further lines to snap to, such as those of a sketch.
    pub lines: &'a [Line2],
}

/// Angles that a segment is drawn towards, and how close it must be.
const ANGLE_STEP: f64 = 15.0;
const ANGLE_REACH: f64 = 2.5;

pub(crate) fn snap(walls: &[PlanWall], request: &Request<'_>) -> Snap {
    let found = snap_alone(walls, request);
    // Something that the pointer is on says more than what it is in line with.
    let loose = matches!(found.kind, SnapKind::Angle | SnapKind::Free) && found.wall.is_none();
    match loose && request.mode.is_none() {
        true => aligned(walls, request, found),
        false => found,
    }
}

/// A line that places can be in line with: where it starts, and its direction.
#[derive(Clone, Copy)]
struct Guide {
    from: DVec2,
    along: DVec2,
}

impl Guide {
    fn foot(&self, p: DVec2) -> DVec2 {
        self.from + self.along * (p - self.from).dot(self.along)
    }

    fn crossing(&self, other: &Self) -> Option<DVec2> {
        let sine = self.along.perp_dot(other.along);
        // Nearly in line, they would meet a long way off, or nowhere.
        (sine.abs() > 0.2).then(|| {
            let t = (other.from - self.from).perp_dot(other.along) / sine;
            self.from + self.along * t
        })
    }

    /// From where it starts to a place on it.
    fn to(&self, p: DVec2) -> Line2 {
        Line2::new(point(self.from), point(p))
    }
}

/// On from the ends and faces of walls, and square to them.
fn guides(walls: &[PlanWall], request: &Request<'_>) -> Vec<Guide> {
    let at = vec(request.at);
    let mut near: Vec<(f64, Guide)> = vec![];
    let mut offer = |from: DVec2, along: DVec2| {
        let guide = Guide { from, along };
        let off = guide.foot(at).distance(at);
        let far = from.distance(at);
        // About a screen away is as far as anyone could tell.
        if off <= request.tolerance && far <= request.tolerance * 120.0 && far > 1e-3 {
            near.push((off, guide));
        }
    };
    for wall in walls.iter().filter(|w| !w.location_line.is_arc()) {
        let line = wall.location_line;
        let along = (vec(line.end) - vec(line.start)).normalize_or_zero();
        let [exterior, interior] = wall.faces;
        let width = vec(interior.start).distance(nearest_on(exterior, vec(interior.start)));
        // As with other snaps, faces count once they can be told apart.
        let lines = [exterior, interior, line];
        let lines = if width < request.tolerance {
            &lines[2..]
        } else {
            &lines[..]
        };
        for end in lines.iter().flat_map(|l| [l.start, l.end]) {
            offer(vec(end), along);
            offer(vec(end), along.perp());
        }
    }
    for p in request.points {
        offer(vec(*p), DVec2::X);
        offer(vec(*p), DVec2::Y);
    }
    near.sort_by(|a, b| {
        let far = |g: &Guide| g.from.distance(at);
        a.0.total_cmp(&b.0).then(far(&a.1).total_cmp(&far(&b.1)))
    });
    near.into_iter().map(|(_, guide)| guide).collect()
}

/// Moves what nothing else holds to be in line with walls nearby.
fn aligned(walls: &[PlanWall], request: &Request<'_>, found: Snap) -> Snap {
    let at = vec(request.at);
    let guides = guides(walls, request);
    let with = |p: DVec2, first: &Guide, second: Option<&Guide>| Snap {
        point: point(p),
        kind: match found.kind {
            SnapKind::Angle => SnapKind::Angle,
            _ => SnapKind::Aligned,
        },
        guides: [Some(first.to(p)), second.map(|g| g.to(p))],
        ..found
    };
    // A line held to an angle keeps it, and only its length changes.
    if let (SnapKind::Angle, Some(from)) = (found.kind, request.from.map(vec)) {
        let line = Guide {
            from,
            along: (vec(found.point) - from).normalize_or_zero(),
        };
        let ends = guides.iter().filter_map(|g| Some((g, g.crossing(&line)?)));
        // Held upright or level, the pointer can be well off the line.
        let here = line.foot(at);
        let mut ends = ends.filter(|(_, p)| {
            p.distance(here) <= request.tolerance && (*p - from).dot(line.along) > 1.0
        });
        return ends.next().map_or(found, |(g, p)| with(p, g, None));
    }
    let Some(first) = guides.first() else {
        return found;
    };
    let crossings = guides[1..]
        .iter()
        .filter_map(|g| Some((g, g.crossing(first)?)));
    let mut crossings = crossings.filter(|(_, p)| p.distance(at) <= request.tolerance * 1.5);
    let moved = match crossings.next() {
        Some((second, p)) => with(p, first, Some(second)),
        None => with(first.foot(vec(found.point)), first, None),
    };
    // Nothing can end where it starts.
    match request.from {
        Some(from) if vec(from).distance(vec(moved.point)) < 1.0 => found,
        _ => moved,
    }
}

fn snap_alone(walls: &[PlanWall], request: &Request<'_>) -> Snap {
    let at = vec(request.at);
    let free = Snap {
        point: request.at,
        kind: SnapKind::Free,
        wall: None,
        guides: [None; 2],
    };
    let object = match request.mode {
        Some(SnapOverride::Off) => return free,
        _ => object_snap(walls, request),
    };
    let Some(from) = request.from.map(vec) else {
        return object.unwrap_or(free);
    };
    if request.orthogonal {
        // An object still counts, but only to say how far along the axis to go.
        let axis = if (at - from).x.abs() >= (at - from).y.abs() {
            DVec2::X
        } else {
            DVec2::Y
        };
        let along = match object {
            Some(found) => (vec(found.point) - from).dot(axis),
            None => round_length((at - from).dot(axis), request.tolerance),
        };
        return Snap {
            point: point(from + axis * along),
            kind: SnapKind::Angle,
            wall: object.and_then(|s| s.wall),
            guides: [None; 2],
        };
    }
    if let Some(found) = object {
        return found;
    }
    if matches!(request.mode, Some(SnapOverride::Only(_))) {
        return free;
    }

    let offset = at - from;
    if request.rectangle {
        // Each side rounds by itself, and the diagonal's angle means nothing.
        let round = |v| round_length(v, request.tolerance);
        let corner = from + DVec2::new(round(offset.x), round(offset.y));
        return Snap {
            point: point(corner),
            ..free
        };
    }
    let length = round_length(offset.length(), request.tolerance);
    let angle = offset.y.atan2(offset.x).to_degrees();
    let round = (angle / ANGLE_STEP).round() * ANGLE_STEP;
    if (angle - round).abs() <= ANGLE_REACH {
        let quarter = |a: f64| DVec2::new(exact_cos(a), exact_cos(a - 90.0));
        Snap {
            point: point(from + quarter(round) * length),
            kind: SnapKind::Angle,
            wall: None,
            guides: [None; 2],
        }
    } else {
        Snap {
            point: point(from + offset.normalize_or_zero() * length),
            ..free
        }
    }
}

/// Cosine of an angle in degrees, exactly zero at right angles so that
/// vertical walls are truly vertical.
fn exact_cos(degrees: f64) -> f64 {
    if degrees.rem_euclid(180.0) == 90.0 {
        0.0
    } else {
        degrees.to_radians().cos()
    }
}

/// The step that lengths round to at this zoom: a round number that stays
/// small on screen. `reach` is the snap distance, about 10 pixels.
pub fn length_increment(reach: f64) -> f64 {
    [1000.0, 100.0, 50.0, 10.0, 5.0]
        .into_iter()
        .find(|step| *step <= reach)
        .unwrap_or(1.0)
}

fn round_length(length: f64, reach: f64) -> f64 {
    let step = length_increment(reach);
    (length / step).round() * step
}

fn object_snap(walls: &[PlanWall], request: &Request<'_>) -> Option<Snap> {
    let at = vec(request.at);
    let allowed = |kind| match request.mode {
        Some(SnapOverride::Only(only)) => kind == only,
        _ => true,
    };
    let mut best: Option<(Snap, f64)> = None;
    let mut offer = |candidate: DVec2, kind, wall| {
        let distance = candidate.distance(at);
        if distance > request.tolerance || !allowed(kind) {
            return;
        }
        // Where the line begins is never somewhere to end it.
        if request
            .from
            .is_some_and(|f| vec(f).distance(candidate) < 1e-3)
        {
            return;
        }
        if best.is_none_or(|(b, d)| (kind, distance) < (b.kind, d)) {
            let point = point(candidate);
            let snap = Snap {
                point,
                kind,
                wall,
                guides: [None; 2],
            };
            best = Some((snap, distance));
        }
    };

    for p in request.points {
        offer(vec(*p), SnapKind::Endpoint, None);
    }
    let mut near: Vec<(Line2, Option<ElementId>)> = vec![];
    let walls = walls.iter().map(|w| (w.location_line, w.faces, Some(w.id)));
    let lines = request.lines.iter().map(|l| (*l, [*l; 2], None));
    for (line, [exterior, interior], id) in walls.chain(lines) {
        // A line with no length stands for a place in a scan.
        if id.is_none() && line.start == line.end {
            offer(vec(line.start), SnapKind::Scanned, None);
            continue;
        }
        // Faces only count once zoomed in enough to tell them from the location line.
        let across = vec(interior.start) - nearest_on(exterior, vec(interior.start));
        let width = across.length();
        let lines = if width < request.tolerance { 1 } else { 3 };
        for (i, line) in [line, exterior, interior]
            .into_iter()
            .take(lines)
            .enumerate()
        {
            if i == 0
                && let Some((centre, _)) = line.circle()
            {
                offer(vec(centre), SnapKind::Centre, id);
            }
            let closest = nearest_on(line, at);
            if closest.distance(at) > request.tolerance {
                continue;
            }
            offer(vec(line.start), SnapKind::Endpoint, id);
            offer(vec(line.end), SnapKind::Endpoint, id);
            if i == 0 {
                let middle = vec(line.at(line.length() / 2.0));
                offer(middle, SnapKind::Midpoint, id);
                near.push((line, id));
            }
            if let Some(from) = request.from.map(vec).filter(|_| !line.is_arc()) {
                // The foot of the perpendicular from the start point.
                let across = line.offset_left(1.0);
                let normal = vec(across.start) - vec(line.start);
                let foot = from - normal * (from - vec(line.start)).dot(normal);
                if is_within(line, foot) {
                    offer(foot, SnapKind::Perpendicular, id);
                }
            }
            offer(closest, SnapKind::Nearest, id);
        }
    }
    for (i, (a, id)) in near.iter().enumerate() {
        for (b, _) in &near[i + 1..] {
            if let Some(cross) = a.crossing(*b, request.at).map(vec)
                && is_within(*a, cross)
                && is_within(*b, cross)
            {
                offer(cross, SnapKind::Intersection, *id);
            }
        }
    }
    best.map(|(snap, _)| snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paramaxis_core::{Document, WallExtent, WallPlacement};

    /// Two 200 mm walls crossing at (2000, 0): one along x, one along y.
    fn cross() -> Vec<PlanWall> {
        let mut doc = Document::new();
        let wall_type = doc.default_wall_type();
        let level = doc
            .transact("Walls", |t| {
                let level = t.create_level(None, 0.0)?;
                for (a, b, c, d) in [(0.0, 0.0, 6000.0, 0.0), (2000.0, -1000.0, 2000.0, 4000.0)] {
                    let line = Line2::new(Point2::new(a, b), Point2::new(c, d));
                    let up = WallExtent::Up(3000.0);
                    t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
                }
                Ok(level)
            })
            .unwrap();
        crate::walls_on(&doc, &doc.wall_shapes(), level, crate::CUT_HEIGHT).unwrap()
    }

    fn request(x: f64, y: f64) -> Request<'static> {
        Request {
            at: Point2::new(x, y),
            from: None,
            tolerance: 100.0,
            orthogonal: false,
            rectangle: false,
            mode: None,
            points: &[],
            lines: &[],
        }
    }

    #[track_caller]
    fn check(request: Request<'_>, kind: SnapKind, x: f64, y: f64) {
        let found = snap(&cross(), &request);
        assert_eq!(found.kind, kind, "{found:?}");
        assert!(
            vec(found.point).distance(DVec2::new(x, y)) < 1e-6,
            "{found:?}"
        );
    }

    #[test]
    fn object_snaps() {
        check(request(30.0, 20.0), SnapKind::Endpoint, 0.0, 0.0);
        check(request(5960.0, 130.0), SnapKind::Endpoint, 6000.0, 100.0);
        check(request(2050.0, 40.0), SnapKind::Intersection, 2000.0, 0.0);
        check(request(3040.0, 10.0), SnapKind::Midpoint, 3000.0, 0.0);
        check(request(4321.0, 20.0), SnapKind::Nearest, 4321.0, 0.0);
        check(request(4321.0, 900.0), SnapKind::Free, 4321.0, 900.0);
    }

    #[test]
    fn zoomed_out_only_the_location_line_counts() {
        let far = Request {
            tolerance: 400.0,
            ..request(5990.0, 110.0)
        };
        check(far, SnapKind::Endpoint, 6000.0, 0.0);
    }

    #[test]
    fn perpendicular_needs_a_start_point() {
        let drawing = Request {
            from: Some(Point2::new(4500.0, 2000.0)),
            ..request(4460.0, 10.0)
        };
        check(drawing, SnapKind::Perpendicular, 4500.0, 0.0);
    }

    #[test]
    fn overrides_limit_or_disable_snapping() {
        let only = |kind| Some(SnapOverride::Only(kind));
        let with = |mode, x, y| Request {
            mode,
            ..request(x, y)
        };
        let nearest = only(SnapKind::Nearest);
        check(with(nearest, 30.0, 20.0), SnapKind::Nearest, 30.0, 0.0);
        let end = only(SnapKind::Endpoint);
        check(with(end, 3040.0, 10.0), SnapKind::Free, 3040.0, 10.0);
        let off = Some(SnapOverride::Off);
        check(with(off, 30.0, 20.0), SnapKind::Free, 30.0, 20.0);
    }

    #[test]
    fn angles_and_lengths_round() {
        let from = |x, y| Request {
            from: Some(Point2::new(0.0, 10_000.0)),
            ..request(x, y)
        };
        // Nearly horizontal, then nearly vertical: exactly so once snapped.
        let flat = snap(&cross(), &from(3456.0, 10_040.0));
        assert_eq!((flat.point.y, flat.kind), (10_000.0, SnapKind::Angle));
        assert_eq!(flat.point.x, 3500.0);
        let up = snap(&cross(), &from(40.0, 13_456.0));
        assert_eq!((up.point.x, up.point.y), (0.0, 13_500.0));
        // 37° is not near a multiple of 15°, so only the length rounds.
        let loose = snap(&cross(), &from(800.0, 10_602.8));
        assert_eq!(loose.kind, SnapKind::Free);
        let length = vec(loose.point).distance(DVec2::new(0.0, 10_000.0));
        assert!((length - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn walls_line_up_with_those_opposite() {
        // Nothing is under the pointer, but the far wall ends at x = 6000.
        let found = snap(&cross(), &request(6030.0, 3000.0));
        assert_eq!(found.kind, SnapKind::Aligned);
        assert_eq!((found.point.x, found.point.y), (6000.0, 3000.0));
        let guide = found.guides[0].unwrap();
        assert_eq!(guide.start.x, 6000.0);
        assert_eq!(guide.end, found.point);
        assert_eq!(found.guides[1], None);

        // In line with the end of one wall and the end of another.
        let both = snap(&cross(), &request(6030.0, 3970.0));
        assert_eq!((both.point.x, both.point.y), (6000.0, 4000.0));
        assert!(both.guides.iter().all(Option::is_some));

        // On from a face, which is 100 mm off the middle.
        let close = Request {
            tolerance: 40.0,
            ..request(7000.0, 110.0)
        };
        let face = snap(&cross(), &close);
        assert_eq!((face.point.x, face.point.y), (7000.0, 100.0));

        // Drawn level, a line stays level and stops opposite the end.
        let drawing = Request {
            from: Some(Point2::new(3000.0, 2500.0)),
            ..request(5950.0, 2530.0)
        };
        let end = snap(&cross(), &drawing);
        assert_eq!(end.kind, SnapKind::Angle);
        assert_eq!((end.point.x, end.point.y), (6000.0, 2500.0));
        assert!(end.guides[0].is_some());
        let off = Request {
            mode: Some(SnapOverride::Off),
            ..request(6030.0, 3000.0)
        };
        assert_eq!(snap(&cross(), &off).kind, SnapKind::Free);
    }

    #[test]
    fn orthogonal_drawing_can_still_line_up_with_a_wall() {
        let held = |x, y| Request {
            from: Some(Point2::new(0.0, 2000.0)),
            orthogonal: true,
            ..request(x, y)
        };
        check(held(3000.0, 2900.0), SnapKind::Angle, 3000.0, 2000.0);
        // The pointer is on the far wall's end, so the line stops level with it.
        check(held(5980.0, 20.0), SnapKind::Angle, 6000.0, 2000.0);
    }

    #[test]
    fn rectangles_round_each_side() {
        let corner = Request {
            from: Some(Point2::new(0.0, 10_000.0)),
            rectangle: true,
            ..request(4038.0, 14_012.0)
        };
        check(corner, SnapKind::Free, 4000.0, 14_000.0);
    }

    #[test]
    fn the_length_step_follows_the_zoom() {
        assert_eq!(length_increment(5000.0), 1000.0);
        assert_eq!(length_increment(120.0), 100.0);
        assert_eq!(length_increment(30.0), 10.0);
        assert_eq!(length_increment(0.5), 1.0);
    }

    #[test]
    fn scanned_points_give_way_to_walls() {
        let dot = |x, y| Line2::new(Point2::new(x, y), Point2::new(x, y));
        let dots = [dot(4320.0, 15.0), dot(5000.0, 1500.0)];
        let with = |x, y| Request {
            lines: &dots,
            ..request(x, y)
        };
        assert_eq!(snap(&cross(), &with(4321.0, 14.0)).kind, SnapKind::Nearest);
        let found = snap(&cross(), &with(5010.0, 1490.0));
        assert_eq!(found.kind, SnapKind::Scanned);
        assert_eq!(found.point, Point2::new(5000.0, 1500.0));
    }
}
