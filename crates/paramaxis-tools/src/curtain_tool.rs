//! Changes the grid lines, mullions and panels of a curtain wall, in a view
//! that it is seen upright in.

use paramaxis_core::{
    Bar, CLOSEST, Document, ElementId, Error, Glazing, Panel, Point2, Result, Way,
};

use crate::snap::length_increment;
use crate::wall_tool::parse_length;
use paramaxis_core::Plane;

/// What a click does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurtainJob {
    Add(Way),
    Move,
    /// Takes lines out, or puts back parts of them.
    Remove,
    /// Takes mullions off lines, or puts them back.
    Mullion,
    Panel(Panel),
}

impl CurtainJob {
    /// Those to choose from. What a panel is made is chosen after that.
    pub const ALL: [Self; 6] = [
        Self::Add(Way::Upright),
        Self::Add(Way::Level),
        Self::Move,
        Self::Remove,
        Self::Mullion,
        Self::Panel(Panel::Glass),
    ];

    /// Whether it can be done to part of a line.
    pub fn has_parts(self) -> bool {
        matches!(self, Self::Add(_) | Self::Remove | Self::Mullion)
    }
}

impl std::fmt::Display for CurtainJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Add(Way::Upright) => "Add upright line",
            Self::Add(Way::Level) => "Add level line",
            Self::Move => "Move line",
            Self::Remove => "Remove or restore line",
            Self::Mullion => "Mullion on or off",
            Self::Panel(_) => "Change panel",
        })
    }
}

/// A curtain wall as it is seen in a view.
#[derive(Debug, Clone)]
struct Seen {
    wall: ElementId,
    size: Point2,
    grid: Glazing,
    /// Where its two ends are across the view, and the height of its foot.
    ends: [f64; 2],
    foot: f64,
    /// The place on it that is pointed at.
    at: Point2,
    reach: f64,
}

impl Seen {
    fn on_view(&self, p: Point2) -> Point2 {
        let share = p.x / self.size.x;
        let x = self.ends[0] + (self.ends[1] - self.ends[0]) * share;
        Point2::new(x, self.foot + p.y)
    }

    /// Whether its start is on the right.
    fn is_reversed(&self) -> bool {
        self.ends[1] < self.ends[0]
    }

    /// A place along it, for a distance from the line that looks to be before it.
    fn after(&self, way: Way, [low, high]: [f64; 2], by: f64) -> f64 {
        match way == Way::Upright && self.is_reversed() {
            true => high - by,
            false => low + by,
        }
    }
}

/// A line to show over a view, from one place to another.
pub struct Shown {
    pub ends: [Point2; 2],
    pub bar: Bar,
}

/// What the tool would do where the pointer is.
#[derive(Default)]
pub struct CurtainPreview {
    /// Every line of the grid, with what is along each part.
    pub grid: Vec<Shown>,
    /// What a click is about.
    pub lines: Vec<[Point2; 2]>,
    pub panels: Vec<[Point2; 2]>,
    /// Distances, and where to say them.
    pub says: Vec<(Point2, String)>,
}

#[derive(Debug)]
pub struct CurtainTool {
    pub job: CurtainJob,
    /// Whether only the part of a line between two others is meant.
    pub part: bool,
    /// The last wall that was changed or pointed at.
    pub wall: Option<ElementId>,
    seen: Option<Seen>,
    /// The line that was picked up to be moved.
    held: Option<(ElementId, Way, f64)>,
    typed: String,
}

impl CurtainTool {
    pub fn new(job: CurtainJob, part: bool) -> Self {
        Self {
            job,
            part,
            wall: None,
            seen: None,
            held: None,
            typed: String::new(),
        }
    }

    pub fn set_job(&mut self, job: CurtainJob) {
        self.job = job;
        self.escape();
    }

    pub fn prompt(&self) -> &'static str {
        match self.job {
            CurtainJob::Add(_) => {
                "Click where the line goes, or type how far it is from the one to its left or below."
            }
            CurtainJob::Move if self.held.is_some() => {
                "Click where the line goes, or type how far it is from the one to its left or below."
            }
            CurtainJob::Move => "Click the grid line to move.",
            CurtainJob::Remove => {
                "Click a grid line to take it out, or part of one to put it back."
            }
            CurtainJob::Mullion => {
                "Click a grid line or an edge to take its mullion off, or put it back."
            }
            CurtainJob::Panel(_) => "Click a panel to make it this kind.",
        }
    }

    /// Follows the pointer over what is seen there: the nearest wall, if any.
    pub fn side_pointer(
        &mut self,
        doc: &Document,
        plane: &Plane,
        on: Option<ElementId>,
        at: Point2,
        reach: f64,
    ) {
        // While a line is moved, it is that wall's wherever the pointer goes.
        let on = self.held.map(|h| h.0).or(on);
        self.seen = on.and_then(|wall| {
            let size = doc.curtain_size(wall).ok()?;
            let g = doc.wall_geometry(wall).ok()?;
            let line = g.centerline;
            if line.is_arc() {
                return None;
            }
            let along = plane.meets(line, at.x)?;
            Some(Seen {
                wall,
                size,
                grid: doc.glazing(wall).ok()?,
                ends: [line.start, line.end].map(|p| plane.across(p)),
                foot: g.base_elevation,
                at: Point2::new(along, at.y - g.base_elevation),
                reach,
            })
        });
        if let Some(seen) = &self.seen {
            self.wall = Some(seen.wall);
        }
    }

    pub fn is_on_wall(&self) -> bool {
        self.seen.is_some()
    }

    /// Why nothing can be done to what was clicked.
    pub fn refusal(doc: &Document, on: Option<ElementId>) -> &'static str {
        let curtain = on.is_some_and(|wall| doc.curtain_size(wall).is_ok());
        match curtain {
            false => "Click a curtain wall.",
            true => "Curved curtain walls, and those seen end on, cannot be changed by hand.",
        }
    }

    /// The line under the pointer, either way.
    fn line(&self, seen: &Seen) -> Option<(Way, f64)> {
        let ways = [Way::Upright, Way::Level];
        let found = ways.into_iter().filter_map(|way| {
            let (at, off) = seen.grid.nearest(seen.size, way, seen.at)?;
            (off <= seen.reach * 1.5).then_some((way, at, off))
        });
        let best = found.min_by(|a, b| a.2.total_cmp(&b.2));
        best.map(|(way, at, _)| (way, at))
    }

    /// Where a line that goes one way would be put.
    fn place(&self, seen: &Seen, way: Way) -> f64 {
        let at = coordinate(seen.at, way);
        let held = self.held.map(|h| h.2);
        let gap = gap(seen, way, at, held);
        if let Some(by) = parse_length(&self.typed) {
            return seen.after(way, gap, by);
        }
        let [low, high] = gap;
        let shares = [1.0 / 2.0, 1.0 / 3.0, 2.0 / 3.0].map(|s| low + (high - low) * s);
        let near = shares.into_iter().find(|s| (s - at).abs() <= seen.reach);
        let step = length_increment(seen.reach);
        // Rounded from the line before it, which is what is measured.
        let before = seen.after(way, gap, 0.0);
        let at = near.unwrap_or_else(|| before + ((at - before) / step).round() * step);
        match high - low >= CLOSEST * 2.0 {
            true => at.clamp(low + CLOSEST, high - CLOSEST),
            false => at,
        }
    }

    fn part_of(&self, seen: &Seen, way: Way) -> Option<f64> {
        self.part.then(|| coordinate(seen.at, way.other()))
    }

    pub fn side_click(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        let Some(seen) = self.seen.clone() else {
            return Ok(None);
        };
        let (wall, size) = (seen.wall, seen.size);
        let nothing = || Err(Error::InvalidValue("there is no grid line there".into()));
        match self.job {
            CurtainJob::Add(way) => {
                let (at, part) = (self.place(&seen, way), self.part_of(&seen, way));
                doc.transact("Add Grid Line", |t| {
                    t.edit_glazing(wall, |g, size| g.add(size, way, at, part))
                })?;
            }
            CurtainJob::Move => {
                let Some((_, way, from)) = self.held else {
                    let Some((way, at)) = self.line(&seen) else {
                        return nothing();
                    };
                    self.held = Some((wall, way, at));
                    return Ok(None);
                };
                let to = self.place(&seen, way);
                doc.transact("Move Grid Line", |t| {
                    t.edit_glazing(wall, |g, size| g.slide(size, way, from, to))
                })?;
            }
            CurtainJob::Remove => {
                let Some((way, at)) = self.line(&seen) else {
                    return nothing();
                };
                let part = self.part_of(&seen, way);
                let gone = part.is_some_and(|p| bar(&seen, way, at, p) == Bar::Gone);
                doc.transact("Remove Grid Line", |t| {
                    t.edit_glazing(wall, |g, _| match part {
                        None => g.remove(way, at),
                        Some(_) => {
                            let to = if gone { Bar::Mullion } else { Bar::Gone };
                            g.set_bar(size, (way, at), part, to)
                        }
                    })
                })?;
            }
            CurtainJob::Mullion => {
                // An edge, if that is nearer than any line.
                let (rim, off) = Glazing::nearest_rim(size, seen.at);
                let line = self
                    .line(&seen)
                    .filter(|(way, at)| (coordinate(seen.at, *way) - at).abs() <= off);
                if line.is_none() && off <= seen.reach * 1.5 {
                    let bare = !seen.grid.is_bare(rim);
                    doc.transact("Mullion", |t| {
                        t.edit_glazing(wall, |g, _| {
                            g.set_bare(rim, bare);
                            Ok(())
                        })
                    })?;
                    self.seen = None;
                    return Ok(Some(wall));
                }
                let Some((way, at)) = line else {
                    return nothing();
                };
                let here = bar(&seen, way, at, coordinate(seen.at, way.other()));
                let to = match here {
                    Bar::Mullion => Bar::Joint,
                    Bar::Joint | Bar::Gone => Bar::Mullion,
                };
                let part = self.part_of(&seen, way);
                doc.transact("Mullion", |t| {
                    t.edit_glazing(wall, |g, _| g.set_bar(size, (way, at), part, to))
                })?;
            }
            CurtainJob::Panel(panel) => {
                doc.transact("Curtain Panel", |t| {
                    t.edit_glazing(wall, |g, _| g.set_panel(size, seen.at, panel))
                })?;
            }
        }
        self.held = None;
        self.typed.clear();
        self.seen = None;
        Ok(Some(wall))
    }

    /// Puts the line at the distance that was typed.
    pub fn enter(&mut self, doc: &mut Document) -> Result<Option<ElementId>> {
        match self.typed.is_empty() {
            true => Ok(None),
            false if parse_length(&self.typed).is_none() => {
                Err(Error::InvalidValue("that is not a distance".into()))
            }
            false => self.side_click(doc),
        }
    }

    fn is_placing(&self) -> bool {
        matches!(self.job, CurtainJob::Add(_)) || self.held.is_some()
    }

    pub fn type_char(&mut self, c: char) -> bool {
        let unit = c == 'm' && !self.typed.is_empty();
        let used = self.is_placing() && (c.is_ascii_digit() || c == '.' || unit);
        if used {
            self.typed.push(c);
        }
        used
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    /// Steps back, or says that there is nothing to step back from.
    pub fn escape(&mut self) -> bool {
        let was = self.held.take().is_some() || !self.typed.is_empty();
        self.typed.clear();
        self.seen = None;
        was
    }

    pub fn preview(&self) -> CurtainPreview {
        let mut shown = CurtainPreview::default();
        let Some(seen) = &self.seen else {
            return shown;
        };
        for way in [Way::Upright, Way::Level] {
            for line in seen.grid.lines(way) {
                let most = coordinate(seen.size, way);
                if line.at <= 0.0 || line.at >= most {
                    continue;
                }
                let mut from = 0.0;
                let end = coordinate(seen.size, way.other());
                while from < end - 1.0 {
                    let [_, to] = seen.grid.between(seen.size, way.other(), from + 0.5);
                    let bar = line.bar((from + to) / 2.0);
                    let ends = [from, to].map(|v| seen.on_view(place(way, line.at, v)));
                    shown.grid.push(Shown { ends, bar });
                    from = to.max(from + 1.0);
                }
            }
        }
        let run = |way: Way, at: f64| {
            let along = coordinate(seen.at, way.other());
            let [from, to] = match self.part && self.job.has_parts() {
                true => seen.grid.between(seen.size, way.other(), along),
                false => [0.0, coordinate(seen.size, way.other())],
            };
            [from, to].map(|v| seen.on_view(place(way, at, v)))
        };
        let placing = match (self.job, self.held) {
            (CurtainJob::Add(way), _) | (CurtainJob::Move, Some((_, way, _))) => Some(way),
            _ => None,
        };
        if let Some(way) = placing {
            let at = self.place(seen, way);
            shown.lines.push(run(way, at));
            let held = self.held.map(|h| h.2);
            let [low, high] = gap(seen, way, at, held);
            let along = coordinate(seen.at, way.other());
            let along = along.clamp(0.0, coordinate(seen.size, way.other()));
            let typed = !self.typed.is_empty();
            let first = seen.after(way, [low, high], 0.0);
            for (from, to) in [(low, at), (at, high)] {
                let middle = seen.on_view(place(way, (from + to) / 2.0, along));
                let is_first = from == first || to == first;
                let says = match typed && is_first {
                    true => self.typed.clone(),
                    false => format!("{:.0}", to - from),
                };
                shown.says.push((middle, says));
            }
            return shown;
        }
        match self.job {
            CurtainJob::Panel(_) => {
                let pieces = seen.grid.panel_at(seen.size, seen.at);
                let pieces = pieces.map(|(_, pieces)| pieces).unwrap_or_default();
                let on = |[a, b]: [Point2; 2]| [seen.on_view(a), seen.on_view(b)];
                shown.panels = pieces.into_iter().map(on).collect();
            }
            _ => shown
                .lines
                .extend(self.line(seen).map(|(way, at)| run(way, at))),
        }
        shown
    }
}

/// A place as a line that goes one way would be.
fn coordinate(p: Point2, way: Way) -> f64 {
    match way {
        Way::Upright => p.x,
        Way::Level => p.y,
    }
}

/// A place on a line that goes one way, so far along it.
fn place(way: Way, at: f64, along: f64) -> Point2 {
    match way {
        Way::Upright => Point2::new(at, along),
        Way::Level => Point2::new(along, at),
    }
}

fn bar(seen: &Seen, way: Way, at: f64, along: f64) -> Bar {
    let line = seen.grid.lines(way).iter().find(|l| l.at == at);
    line.map_or(Bar::Mullion, |l| l.bar(along))
}

/// The lines either side of a place. One that is held stays between those
/// beside it, and is not one of them.
fn gap(seen: &Seen, way: Way, at: f64, held: Option<f64>) -> [f64; 2] {
    match held {
        None => seen.grid.between(seen.size, way, at),
        Some(held) => {
            let [low, _] = seen.grid.between(seen.size, way, held - 1.0);
            let [_, high] = seen.grid.between(seen.size, way, held + 1.0);
            [low, high]
        }
    }
}
