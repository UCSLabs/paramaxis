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

/// Two straight lines cut back from where they meet, and the arc of some radius
/// between them. `None` if there is no room for it.
pub(crate) fn fillet(
    [(a, a_at), (b, b_at)]: [(Line2, Point2); 2],
    meet: DVec2,
    radius: f64,
) -> Option<([Line2; 2], Line2)> {
    if a.is_arc() || b.is_arc() {
        return None;
    }
    let lines = [keep(a, a_at, meet), keep(b, b_at, meet)];
    // Each line's far end, and whether it starts at the corner.
    let sides = lines.map(|l| {
        let starts = vec(l.start).distance(meet) < vec(l.end).distance(meet);
        (starts, vec(if starts { l.end } else { l.start }) - meet)
    });
    let [u, v] = sides.map(|(_, side)| side.normalize_or_zero());
    let angle = u.angle_to(v).abs();
    let back = radius / (angle / 2.0).tan();
    if sides.iter().any(|(_, side)| side.length() <= back + 1.0) {
        return None;
    }
    let [p, q] = [u, v].map(|way| point(meet + way * back));
    let turn = (-u).perp_dot(v).signum() * (std::f64::consts::PI - angle);
    let arc = Line2::arc(p, q, (turn / 4.0).tan());
    let cut = |line: Line2, starts: bool, to| line.with_end(usize::from(!starts), to);
    let [a, b] = lines;
    Some(([cut(a, sides[0].0, p), cut(b, sides[1].0, q)], arc))
}

/// The corner where one straight line ends and another starts, rounded.
/// `None` if it cannot be.
pub(crate) fn rounded(a: Line2, b: Line2, radius: f64) -> Option<([Line2; 2], Line2)> {
    let halves = [a, b].map(|l| (l, l.at(l.length() / 2.0)));
    let turn = direction(a).perp_dot(direction(b));
    if a.is_arc() || b.is_arc() || turn.abs() < 1e-3 {
        return None;
    }
    fillet(halves, vec(a.end), radius)
}

/// Rounds every corner that it can of lines that follow each other.
pub(crate) fn rounded_run(mut lines: Vec<Line2>, radius: f64) -> Vec<Line2> {
    let Some((first, last)) = lines.first().copied().zip(lines.last().copied()) else {
        return lines;
    };
    let meets = |a: Line2, b: Line2| vec(a.end).distance(vec(b.start)) < 1e-6;
    let closing = lines.len() > 2 && meets(last, first);
    let mut arcs = vec![];
    for i in 0..lines.len() - usize::from(!closing) {
        let next = (i + 1) % lines.len();
        if !meets(lines[i], lines[next]) {
            continue;
        }
        if let Some(([a, b], arc)) = rounded(lines[i], lines[next], radius) {
            (lines[i], lines[next]) = (a, b);
            arcs.push((i, arc));
        }
    }
    for (i, arc) in arcs.into_iter().rev() {
        lines.insert(i + 1, arc);
    }
    lines
}
