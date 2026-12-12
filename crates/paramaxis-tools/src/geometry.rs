use glam::DVec2;
use paramaxis_core::{Line2, Point2};

pub(crate) fn vec(p: Point2) -> DVec2 {
    DVec2::new(p.x, p.y)
}

pub(crate) fn point(v: DVec2) -> Point2 {
    Point2::new(v.x, v.y)
}

/// Unit direction of a line, or zero if it has no length.
pub(crate) fn direction(line: Line2) -> DVec2 {
    (vec(line.end) - vec(line.start)).normalize_or_zero()
}

/// Where two straight lines cross if extended for ever. `None` if nearly parallel.
pub(crate) fn crossing(a: Line2, b: Line2) -> Option<DVec2> {
    if a.is_arc() || b.is_arc() {
        return None;
    }
    let (u, v) = (direction(a), direction(b));
    let sine = u.perp_dot(v);
    if sine.abs() < 1e-6 {
        return None;
    }
    let start = vec(a.start);
    Some(start + u * ((vec(b.start) - start).perp_dot(v) / sine))
}

/// The closest point to `at` on the segment itself.
pub(crate) fn nearest_on(line: Line2, at: DVec2) -> DVec2 {
    if line.is_arc() {
        return vec(line.nearest(point(at)));
    }
    let start = vec(line.start);
    let side = vec(line.end) - start;
    let length = side.length_squared();
    if length == 0.0 {
        return start;
    }
    start + side * ((at - start).dot(side) / length).clamp(0.0, 1.0)
}

/// Whether `at`, which lies on the endless line, is within the segment.
pub(crate) fn is_within(line: Line2, at: DVec2) -> bool {
    nearest_on(line, at).distance(at) < 1e-3
}

/// `line` from `meet` to its end on the side of `kept`, in its own direction.
pub(crate) fn keep(line: Line2, kept: Point2, meet: DVec2) -> Line2 {
    if line.is_arc() {
        let forward = line.distance_along(kept) > line.distance_along(point(meet));
        return line.with_end(if forward { 0 } else { 1 }, point(meet));
    }
    let along = direction(line);
    let forward = (vec(kept) - meet).dot(along) > 0.0;
    if forward {
        Line2::new(point(meet), line.end)
    } else {
        Line2::new(line.start, point(meet))
    }
}
