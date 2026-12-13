//! Choosing how walls meet at a corner.

use paramaxis_core::{Document, ElementId, Point2, Result, WallJoin};

use crate::geometry::vec;
use crate::plan::PlanWall;
use crate::wall_tool::Pointer;

/// How close ends have to be to share a corner, as in the joins themselves.
const TOLERANCE: f64 = 1.0;

/// The ends of walls that meet at one point.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    pub at: Point2,
    /// Each wall, and whether it is its start (0) or its end (1) that is here.
    pub ends: Vec<(ElementId, usize)>,
}

impl Corner {
    fn end_of(doc: &Document, (wall, end): (ElementId, usize)) -> Option<Point2> {
        let line = doc.wall_geometry(wall).ok()?.location_line;
        Some([line.start, line.end][end])
    }

    fn is_here(&self, doc: &Document, end: (ElementId, usize)) -> bool {
        Self::end_of(doc, end).is_some_and(|p| vec(p).distance(vec(self.at)) <= TOLERANCE)
    }

    /// How it is joined, and which of the ends that is about. An even corner
    /// is about none in particular.
    pub fn join(&self, doc: &Document) -> (WallJoin, usize) {
        let joins = self.ends.iter().map(|(wall, end)| {
            let joins = doc.wall_joins(*wall).unwrap_or_default();
            joins[*end]
        });
        let mut special = joins.enumerate().filter(|(_, j)| *j != WallJoin::Miter);
        special
            .next()
            .map_or((WallJoin::Miter, 0), |(i, join)| (join, i))
    }
}

/// Picks a corner, whose join can then be changed as often as is wanted.
#[derive(Debug, Default)]
pub struct JoinTool {
    under: Option<Corner>,
    picked: Option<Corner>,
}

impl JoinTool {
    pub fn prompt(&self) -> &'static str {
        match self.picked {
            None => "Click where walls meet, or the end of a wall.",
            Some(_) => "Choose how they join, or click another corner.",
        }
    }

    /// The corner that a click would pick.
    pub fn under(&self) -> Option<&Corner> {
        self.under.as_ref()
    }

    /// The corner being changed, as long as walls still meet there.
    pub fn picked(&self, doc: &Document) -> Option<Corner> {
        let mut corner = self.picked.clone()?;
        let there = corner.clone();
        corner.ends.retain(|end| there.is_here(doc, *end));
        (!corner.ends.is_empty()).then_some(corner)
    }

    pub fn pointer(&mut self, doc: &Document, walls: &[PlanWall], pointer: Pointer) {
        let ends = || walls.iter().flat_map(|w| [(w, 0), (w, 1)]);
        let point =
            |(w, end): (&PlanWall, usize)| [w.location_line.start, w.location_line.end][end];
        // Anywhere on a corner will do, however far in the plan is zoomed.
        let reach = |w: &PlanWall| {
            let width = doc.wall_geometry(w.id).map_or(0.0, |g| g.width);
            pointer.reach.max(width)
        };
        let away = |e: (&PlanWall, usize)| vec(point(e)).distance(vec(pointer.at));
        let near = ends().filter(|e| away(*e) <= reach(e.0));
        let nearest = near.min_by(|a, b| away(*a).total_cmp(&away(*b)));
        self.under = nearest.map(|nearest| {
            let mut corner = Corner {
                at: point(nearest),
                ends: ends().map(|(w, end)| (w.id, end)).collect(),
            };
            let there = corner.clone();
            corner.ends.retain(|end| there.is_here(doc, *end));
            corner
        });
    }

    pub fn click(&mut self, doc: &Document, walls: &[PlanWall], pointer: Pointer) {
        self.pointer(doc, walls, pointer);
        self.picked = self.under.clone();
    }

    /// Joins the picked corner in another way, keeping which wall it is about.
    pub fn set(&self, doc: &mut Document, join: WallJoin) -> Result<()> {
        let Some(corner) = self.picked(doc) else {
            return Ok(());
        };
        let (_, about) = corner.join(doc);
        Self::apply(doc, &corner, join, about)
    }

    /// Makes it about the next wall round, or the one before.
    pub fn turn(&self, doc: &mut Document, forwards: bool) -> Result<()> {
        let Some(corner) = self.picked(doc) else {
            return Ok(());
        };
        let (join, about) = corner.join(doc);
        let count = corner.ends.len();
        let step = if forwards { 1 } else { count - 1 };
        Self::apply(doc, &corner, join, (about + step) % count)
    }

    fn apply(doc: &mut Document, corner: &Corner, join: WallJoin, about: usize) -> Result<()> {
        if corner.join(doc) == (join, about) {
            return Ok(());
        }
        doc.transact("Wall Join", |t| {
            for (i, (wall, end)) in corner.ends.iter().enumerate() {
                let join = if i == about { join } else { WallJoin::Miter };
                t.set_wall_join(*wall, *end, join)?;
            }
            Ok(())
        })
    }

    pub fn escape(&mut self) -> bool {
        self.picked.take().is_some()
    }
}
