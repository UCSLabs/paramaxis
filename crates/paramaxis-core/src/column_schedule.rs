//! The graphical column schedule: each column drawn as a bar against the
//! levels, under the grid crossing where it stands.

use crate::model::Shape;
use crate::structure::Structural;
use crate::{Document, ElementId, Point2};

/// Further than this from any grid crossing, a column is off the grid.
const NEAR: f64 = 600.0;

/// One column as the schedule draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnBar {
    pub id: ElementId,
    /// Such as "B-2", or empty when it stands off the grid.
    pub location: String,
    /// What type it is.
    pub kind: String,
    /// Where it starts and stops, as elevations.
    pub bottom: f64,
    pub top: f64,
}

impl Document {
    /// Every column, by where it stands and then how low it starts.
    pub fn column_schedule(&self) -> Vec<ColumnBar> {
        let posts = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Structural(Structural::Post(post)) => Some((id, post.position)),
            _ => None,
        });
        let mut bars: Vec<_> = posts
            .filter_map(|(id, at)| {
                let bottom = self.elevation(id).ok()?;
                let (_, height) = self.top_of(id).ok()?;
                let kind = self.type_of(id).ok().and_then(|t| self.name(t).ok());
                Some(ColumnBar {
                    id,
                    location: self.grid_location(at),
                    kind: kind.unwrap_or_default().to_string(),
                    bottom,
                    top: bottom + height,
                })
            })
            .collect();
        let off = |b: &ColumnBar| b.location.is_empty();
        bars.sort_by(|a, b| {
            let key = |b: &ColumnBar| (off(b), b.location.clone(), b.id);
            key(a).cmp(&key(b)).then(a.bottom.total_cmp(&b.bottom))
        });
        bars
    }

    /// The names of the two grids that cross nearest a place, such as "B-2",
    /// lettered grids first; empty if none cross near it.
    pub fn grid_location(&self, at: Point2) -> String {
        let grids = self.grids();
        let mut best: Option<(f64, [&str; 2])> = None;
        for (i, (a, one)) in grids.iter().enumerate() {
            for (b, other) in &grids[i + 1..] {
                if a == b {
                    continue;
                }
                let Some(meet) = one.crossing(*other, at) else {
                    continue;
                };
                let gap = (meet.x - at.x).hypot(meet.y - at.y);
                let names = [a, b].map(|id| self.name(*id).unwrap_or(""));
                if gap < NEAR && best.is_none_or(|(g, _)| gap < g) {
                    best = Some((gap, names));
                }
            }
        }
        let Some((_, mut names)) = best else {
            return String::new();
        };
        // Lettered before numbered.
        let numbered = |n: &str| n.starts_with(|c: char| c.is_ascii_digit());
        names.sort_by_key(|n| (numbered(n), n.to_string()));
        names.join("-")
    }
}
