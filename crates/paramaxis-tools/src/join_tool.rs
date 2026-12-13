//! Choosing how walls meet at a corner.

use paramaxis_core::{Document, ElementId, Point2, Result, WallJoin};

use crate::geometry::{nearest_on, vec};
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
    /// The walls, if it is where two cross and not a corner.
    pub crossing: Option<[ElementId; 2]>,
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

/// Where two walls cross, if one runs through the other there.
fn crossing_of(doc: &Document, [a, b]: [ElementId; 2]) -> Option<Point2> {
    doc.runs_through([a, b])?;
    let line = |id| doc.wall_geometry(id).ok().map(|g| g.centerline);
    let (a, b) = (line(a)?, line(b)?);
    a.crossing(b, a.start)
}

fn crossing_under(doc: &Document, walls: &[PlanWall], pointer: Pointer) -> Option<Corner> {
    let here = walls.iter().filter(|w| {
        let width = doc.wall_geometry(w.id).map_or(0.0, |g| g.width);
        let near = nearest_on(w.location_line, vec(pointer.at));
        near.distance(vec(pointer.at)) <= pointer.reach + width
    });
    let here: Vec<_> = here.map(|w| w.id).collect();
    let mut found = vec![];
    for (i, a) in here.iter().enumerate() {
        for b in &here[i + 1..] {
            if let Some(at) = crossing_of(doc, [*a, *b]) {
                let gap = vec(at).distance(vec(pointer.at));
                let widths = [a, b].map(|id| doc.wall_geometry(*id).map_or(0.0, |g| g.width));
                if gap <= pointer.reach.max(widths[0]).max(widths[1]) {
                    found.push((gap, at, [*a, *b]));
                }
            }
        }
    }
    let nearest = found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    nearest.map(|(_, at, walls)| Corner {
        at,
        ends: vec![],
        crossing: Some(walls),
    })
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
            None => "Click where walls meet or cross, or the end of a wall.",
            Some(Corner {
                crossing: Some(_), ..
            }) => "Choose which wall runs through, or click somewhere else.",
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
        if let Some(walls) = corner.crossing {
            let at = crossing_of(doc, walls)?;
            return (vec(at).distance(vec(corner.at)) <= TOLERANCE).then_some(corner);
        }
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
                crossing: None,
            };
            let there = corner.clone();
            corner.ends.retain(|end| there.is_here(doc, *end));
            corner
        });
        self.under = self
            .under
            .take()
            .or_else(|| crossing_under(doc, walls, pointer));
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

    /// Has the other of two walls that cross run through, or whichever usually
    /// does.
    pub fn cross(&self, doc: &mut Document, usual: bool) -> Result<()> {
        let Some(walls) = self.picked(doc).and_then(|c| c.crossing) else {
            return Ok(());
        };
        let now = doc.runs_through(walls);
        let other = walls.into_iter().find(|w| Some(*w) != now);
        let first = other.filter(|_| !usual);
        doc.transact("Wall Join", |t| t.set_crossing(walls, first))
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
