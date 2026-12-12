//! Finds the regions that a set of lines divides the plan into.

use std::collections::{BTreeMap, HashMap};

use crate::slab::{Loop, contains, signed_area};
use crate::{Line2, Point2};

/// Points closer than this, in millimetres, are one.
const GRID: f64 = 0.5;

/// An area with lines all round it, and any islands inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Enclosure {
    /// Runs anticlockwise.
    pub outline: Loop,
    /// Run clockwise.
    pub islands: Vec<Loop>,
}

impl Enclosure {
    pub fn area(&self) -> f64 {
        let islands: f64 = self.islands.iter().map(|l| signed_area(l)).sum();
        signed_area(&self.outline) + islands
    }

    pub fn perimeter(&self) -> f64 {
        let loops = std::iter::once(&self.outline).chain(&self.islands);
        let edges = loops.flat_map(|l| crate::slab::edges(l));
        edges.map(|e| e.length()).sum()
    }

    /// A point well inside, for a label. It is the middle of the widest gap
    /// across one of several lines, so it copes with any shape.
    pub fn middle(&self) -> Option<Point2> {
        let loops = || std::iter::once(&self.outline).chain(&self.islands);
        let ys = || self.outline.iter().map(|p| p.y);
        let (low, high) = (ys().fold(f64::MAX, f64::min), ys().fold(f64::MIN, f64::max));
        let across = |y: f64| -> Option<(f64, Point2)> {
            let mut at: Vec<f64> = loops()
                .flat_map(|l| crate::slab::edges(l))
                .filter(|e| (e.start.y > y) != (e.end.y > y))
                .map(|e| {
                    let part = (y - e.start.y) / (e.end.y - e.start.y);
                    e.start.x + (e.end.x - e.start.x) * part
                })
                .collect();
            at.sort_by(f64::total_cmp);
            let (pairs, _) = at.as_chunks::<2>();
            let gaps = pairs
                .iter()
                .map(|[a, b]| (b - a, Point2::new((a + b) / 2.0, y)));
            gaps.max_by(|a, b| a.0.total_cmp(&b.0))
        };
        // The middle height first, so that simple rooms are labelled centrally.
        let heights = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8, 0.1, 0.9];
        let best = heights
            .iter()
            .filter_map(|part| across(low + (high - low) * part));
        let best = best.reduce(|a, b| if b.0 > a.0 * 1.2 { b } else { a });
        best.map(|(_, p)| p).filter(|p| self.contains(*p))
    }

    pub fn contains(&self, p: Point2) -> bool {
        contains(&self.outline, p) && !self.islands.iter().any(|l| contains(l, p))
    }
}

type Node = (i64, i64);

fn node(p: Point2) -> Node {
    ((p.x / GRID).round() as i64, (p.y / GRID).round() as i64)
}

/// Every region with lines all round it, ignoring lines that lead nowhere.
pub(crate) fn enclosures(lines: &[Line2]) -> Vec<Enclosure> {
    let mut graph = Graph::new(lines);
    graph.prune();
    let cycles = graph.cycles();

    // Anticlockwise cycles are outlines. Clockwise ones are the outsides of
    // groups of lines, and so islands in whatever region holds them.
    let (outlines, outsides): (Vec<Loop>, Vec<Loop>) =
        cycles.into_iter().partition(|c| signed_area(c) > 0.0);
    let mut found: Vec<Enclosure> = outlines
        .into_iter()
        .map(|outline| Enclosure {
            outline,
            islands: vec![],
        })
        .collect();
    let corners: Vec<std::collections::HashSet<Node>> = found
        .iter()
        .map(|e| e.outline.iter().map(|p| node(*p)).collect())
        .collect();
    for island in outsides {
        let holders = found.iter().enumerate().filter(|(i, e)| {
            let own = island.iter().any(|p| corners[*i].contains(&node(*p)));
            !own && contains(&e.outline, island[0])
        });
        let size = |(_, e): &(usize, &Enclosure)| signed_area(&e.outline);
        let smallest = holders.min_by(|a, b| size(a).total_cmp(&size(b)));
        if let Some((i, _)) = smallest {
            found[i].islands.push(island);
        }
    }
    found
}

/// Lines cut wherever they meet, as links between points.
struct Graph {
    points: HashMap<Node, Point2>,
    links: BTreeMap<Node, Vec<Node>>,
}

impl Graph {
    fn new(lines: &[Line2]) -> Self {
        let mut lines: Vec<Line2> = lines
            .iter()
            .copied()
            .filter(|l| l.length() > GRID)
            .collect();
        let low = |l: &Line2| l.start.x.min(l.end.x);
        let high = |l: &Line2| l.start.x.max(l.end.x);
        lines.sort_by(|a, b| low(a).total_cmp(&low(b)));
        let mut cuts: Vec<Vec<f64>> = lines.iter().map(|l| vec![0.0, l.length()]).collect();
        for i in 0..lines.len() {
            let reach = high(&lines[i]) + GRID;
            // Sorted from the left, so nothing after the first beyond reach can meet it.
            for j in i + 1..lines.len() {
                if low(&lines[j]) > reach {
                    break;
                }
                meet(lines[i], lines[j], &mut |a, b| {
                    cuts[i].extend(a);
                    cuts[j].extend(b);
                });
            }
        }
        let mut graph = Self {
            points: HashMap::new(),
            links: BTreeMap::new(),
        };
        for (line, mut at) in lines.into_iter().zip(cuts) {
            at.sort_by(f64::total_cmp);
            let points = at.iter().map(|d| line.at(d.clamp(0.0, line.length())));
            let mut last: Option<Node> = None;
            for p in points {
                let here = node(p);
                graph.points.entry(here).or_insert(p);
                if let Some(last) = last.filter(|l| *l != here) {
                    graph.link(last, here);
                    graph.link(here, last);
                }
                last = Some(here);
            }
        }
        graph
    }

    fn link(&mut self, from: Node, to: Node) {
        let links = self.links.entry(from).or_default();
        if !links.contains(&to) {
            links.push(to);
        }
    }

    /// Removes lines with a loose end, and any that this leaves loose.
    fn prune(&mut self) {
        let loose = |links: &BTreeMap<Node, Vec<Node>>| -> Vec<Node> {
            let ends = links.iter().filter(|(_, to)| to.len() == 1);
            ends.map(|(n, _)| *n).collect()
        };
        let mut ends = loose(&self.links);
        while let Some(end) = ends.pop() {
            let Some(to) = self.links.remove(&end).and_then(|l| l.first().copied()) else {
                continue;
            };
            if let Some(links) = self.links.get_mut(&to) {
                links.retain(|n| *n != end);
                match links.len() {
                    0 => drop(self.links.remove(&to)),
                    1 => ends.push(to),
                    _ => {}
                }
            }
        }
    }

    /// Walks round every region, keeping it on the left.
    fn cycles(&self) -> Vec<Loop> {
        // Links out of each point, in order of direction.
        let mut sorted: HashMap<Node, Vec<Node>> = HashMap::new();
        for (from, to) in &self.links {
            let p = self.points[from];
            let angle = |n: &Node| {
                let q = self.points[n];
                (q.y - p.y).atan2(q.x - p.x)
            };
            let mut to = to.clone();
            to.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
            sorted.insert(*from, to);
        }
        let mut walked = std::collections::HashSet::new();
        let mut cycles = vec![];
        for (from, links) in &self.links {
            for to in links {
                if walked.contains(&(*from, *to)) {
                    continue;
                }
                let (mut a, mut b) = (*from, *to);
                let mut cycle = vec![];
                while walked.insert((a, b)) {
                    cycle.push(self.points[&a]);
                    // Turn as far left as possible: the link just clockwise
                    // of the way back.
                    let links = &sorted[&b];
                    let back = links.iter().position(|n| *n == a).unwrap_or(0);
                    let next = links[(back + links.len() - 1) % links.len()];
                    (a, b) = (b, next);
                }
                if cycle.len() >= 3 {
                    cycles.push(straighten(cycle));
                }
            }
        }
        cycles.retain(|c| c.len() >= 3 && signed_area(c).abs() > 1.0);
        cycles
    }
}

/// Drops corners that are not corners, left by lines meeting on the other side.
fn straighten(cycle: Loop) -> Loop {
    let count = cycle.len();
    let is_corner = |i: &usize| {
        let (a, b, c) = (
            cycle[(i + count - 1) % count],
            cycle[*i],
            cycle[(i + 1) % count],
        );
        let turn = (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x);
        let size = (b.x - a.x).hypot(b.y - a.y) * (c.x - b.x).hypot(c.y - b.y);
        turn.abs() > 1e-5 * size
    };
    (0..count).filter(is_corner).map(|i| cycle[i]).collect()
}

/// Reports where two lines meet, as distances along each.
fn meet(a: Line2, b: Line2, report: &mut impl FnMut(Vec<f64>, Vec<f64>)) {
    let overlap = a.start.y.max(a.end.y) + GRID < b.start.y.min(b.end.y)
        || b.start.y.max(b.end.y) + GRID < a.start.y.min(a.end.y);
    if overlap {
        return;
    }
    let off = |l: Line2, p: Point2| {
        let d = l.distance_along(p).clamp(0.0, l.length());
        Line2::new(l.at(d), p).length()
    };
    let (mut on_a, mut on_b) = (vec![], vec![]);
    // Ends that touch the other line, which also covers lines lying along each other.
    for p in [b.start, b.end] {
        if off(a, p) <= GRID {
            on_a.push(a.distance_along(p));
        }
    }
    for p in [a.start, a.end] {
        if off(b, p) <= GRID {
            on_b.push(b.distance_along(p));
        }
    }
    let (u, v) = (
        (
            (a.end.x - a.start.x) / a.length(),
            (a.end.y - a.start.y) / a.length(),
        ),
        (
            (b.end.x - b.start.x) / b.length(),
            (b.end.y - b.start.y) / b.length(),
        ),
    );
    let sine = u.0 * v.1 - u.1 * v.0;
    if sine.abs() > 1e-6 && on_a.is_empty() && on_b.is_empty() {
        let d = (b.start.x - a.start.x, b.start.y - a.start.y);
        let along_a = (d.0 * v.1 - d.1 * v.0) / sine;
        let along_b = (d.0 * u.1 - d.1 * u.0) / sine;
        if (0.0..=a.length()).contains(&along_a) && (0.0..=b.length()).contains(&along_b) {
            on_a.push(along_a);
            on_b.push(along_b);
        }
    }
    report(on_a, on_b);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: f64, b: f64, c: f64, d: f64) -> Line2 {
        Line2::new(Point2::new(a, b), Point2::new(c, d))
    }

    fn square(x: f64, y: f64, size: f64) -> Vec<Line2> {
        vec![
            line(x, y, x + size, y),
            line(x + size, y, x + size, y + size),
            line(x + size, y + size, x, y + size),
            line(x, y + size, x, y),
        ]
    }

    fn areas(lines: &[Line2]) -> Vec<f64> {
        let mut areas: Vec<_> = enclosures(lines).iter().map(|e| e.area().round()).collect();
        areas.sort_by(f64::total_cmp);
        areas
    }

    #[test]
    fn lines_divide_the_plan() {
        let mut lines = square(0.0, 0.0, 1000.0);
        assert_eq!(areas(&lines), [1e6]);
        lines.push(line(400.0, -200.0, 400.0, 1300.0)); // runs past both sides
        assert_eq!(areas(&lines), [4e5, 6e5]);
        lines.push(line(0.0, 500.0, 300.0, 500.0)); // leads nowhere
        assert_eq!(areas(&lines), [4e5, 6e5]);
        lines.push(line(0.0, 500.0, 1000.0, 500.0)); // lies over the last
        assert_eq!(areas(&lines), [2e5, 2e5, 3e5, 3e5]);
        assert!(areas(&lines[..3]).is_empty(), "open on one side");
    }

    #[test]
    fn islands_are_taken_out_and_are_regions_themselves() {
        let mut lines = square(0.0, 0.0, 3000.0);
        lines.extend(square(1000.0, 1000.0, 1000.0));
        lines.extend(square(1400.0, 1400.0, 200.0));
        assert_eq!(areas(&lines), [4e4, 96e4, 8e6]);
        let found = enclosures(&lines);
        let outer = found.iter().find(|e| e.area() > 5e6).unwrap();
        assert_eq!((outer.islands.len(), outer.perimeter()), (1, 16e3));
        assert!(outer.contains(Point2::new(500.0, 500.0)));
        assert!(!outer.contains(Point2::new(1500.0, 1500.0)));
    }

    #[test]
    fn touching_groups_and_corners_are_shared() {
        let mut lines = square(0.0, 0.0, 1000.0);
        lines.extend(square(1000.0, 1000.0, 1000.0)); // at one corner
        lines.extend(square(1000.0, 200.0, 500.0)); // along part of a side
        assert_eq!(areas(&lines), [25e4, 1e6, 1e6]);
        let found = enclosures(&lines);
        assert!(
            found
                .iter()
                .all(|e| e.outline.len() == 4 && e.islands.is_empty())
        );
    }

    #[test]
    fn large_coordinates_and_angles() {
        for turn in 0..12 {
            let (sin, cos) = (f64::from(turn) * 0.31).sin_cos();
            let mut lines = square(0.0, 0.0, 4000.0);
            lines.push(line(0.0, 1000.0, 4000.0, 1000.0));
            lines.push(line(2500.0, 1000.0, 2500.0, 4000.0));
            let turned =
                |p: Point2| Point2::new(5e8 + p.x * cos - p.y * sin, 1.8e8 + p.x * sin + p.y * cos);
            let lines: Vec<_> = lines
                .iter()
                .map(|l| Line2::new(turned(l.start), turned(l.end)))
                .collect();
            let found = areas(&lines);
            assert_eq!(found.len(), 3, "turn {turn}");
            for (a, b) in found.iter().zip([4e6, 45e5, 75e5]) {
                assert!((a - b).abs() < 2e3, "{found:?}");
            }
        }
    }
}
