//! How the ends of rafters are cut: upright, or square to the slope.

use serde::{Deserialize, Serialize};

use crate::{Line2, Point2, SlabShape};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RafterCut {
    #[default]
    Plumb,
    Square,
}

impl RafterCut {
    pub const ALL: [Self; 2] = [Self::Plumb, Self::Square];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plumb => "Plumb Cut",
            Self::Square => "Square Cut",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// How far out a line square to a slope goes for each millimetre up.
fn out(pitch: f64) -> f64 {
    pitch / (1.0 + pitch * pitch)
}

/// How far the top of the corner between two eaves is from its foot, for each
/// millimetre up. Each edge has the solid on its left, and how steeply the roof
/// rises from it: not at all at a gable.
fn corner(a: (Line2, f64), b: (Line2, f64)) -> (f64, f64) {
    let (ax, ay) = a.0.direction_at(0.0);
    let (bx, by) = b.0.direction_at(0.0);
    let turn = ax * by - ay * bx;
    // A hip stays in both slopes, so the corner drops as far down each. If they
    // are not alike neither can be quite square, so it is half way between.
    let falls: Vec<f64> = [a.1, b.1].into_iter().filter(|p| *p > 0.0).collect();
    let fall = falls.iter().map(|p| p * out(*p)).sum::<f64>() / falls.len().max(1) as f64;
    let away = |pitch: f64| if pitch > 0.0 { fall / pitch } else { 0.0 };
    let (p, q) = (away(a.1), away(b.1));
    if turn.abs() < 0.01 {
        // Straight on, or near enough.
        let far = p.max(q);
        return (ay * far, -ax * far);
    }
    // Outwards is to the right of each: so far from one line and from the other.
    ((q * ax - p * bx) / turn, (q * ay - p * by) / turn)
}

impl SlabShape {
    /// Cuts its eaves square to its slopes, going by the slope of each edge of
    /// its outline.
    pub(crate) fn cut_square(&mut self) {
        let mut corners: Vec<(Point2, (f64, f64))> = vec![];
        let rise = |edge: &Line2| {
            let middle = edge.at(edge.length() / 2.0);
            let mut faces = self.faces.iter();
            let on = |p: Point2, e: &Line2| {
                let along = e.distance_along(p);
                e.left_of(p).abs() < 0.5 && along > -0.5 && along < e.length() + 0.5
            };
            let found = faces.find(|f| on(middle, &f.edge) && f.pitch > 0.0);
            found.map(|f| (f.edge.direction_at(0.0), f.pitch))
        };
        for outline in &self.loops {
            let edges: Vec<Line2> = crate::slab::edges(outline).collect();
            let found: Vec<_> = edges.iter().map(rise).collect();
            // Faces have the solid on their left, whichever way the loop goes.
            let hole = crate::slab::is_hole(&self.loops, {
                let mut all = self.loops.iter();
                all.position(|l| std::ptr::eq(l, outline)).unwrap_or(0)
            });
            let backwards = (crate::slab::signed_area(outline) < 0.0) != hole;
            let faced = |i: usize| {
                let edge = edges[i];
                let edge = match backwards {
                    true => Line2::new(edge.end, edge.start),
                    false => edge,
                };
                (edge, found[i].map_or(0.0, |(_, pitch)| pitch))
            };
            for i in 0..edges.len() {
                let before = faced((i + edges.len() - 1) % edges.len());
                let lean = corner(before, faced(i));
                // A spike where two almost turn back would be no use to anyone.
                let far = lean.0.hypot(lean.1);
                let lean = match far > 2.0 {
                    true => (lean.0 / far, lean.1 / far),
                    false => lean,
                };
                corners.push((edges[i].start, lean));
            }
        }
        for face in &mut self.faces {
            let lean = |(p, _): &(Point2, f64)| {
                let near = |(q, _): &&(Point2, _)| (p.x - q.x).hypot(p.y - q.y) < 0.1;
                corners.iter().find(near).map_or((0.0, 0.0), |(_, l)| *l)
            };
            face.leans = face.corners.iter().map(lean).collect();
            if face.leans.iter().all(|l| *l == (0.0, 0.0)) {
                face.leans.clear();
            }
        }
    }

    /// Its outline as it is seen from above, which goes further than its
    /// underside where its eaves are cut square.
    pub fn top_loops(&self) -> Vec<crate::Loop> {
        match self.faces.iter().all(|f| f.leans.is_empty()) {
            true => self.loops.clone(),
            false => self.sliced([0.0, 0.0]).loops,
        }
    }
}
