//! Tools for writing on plans: dimensions, tags and text.

use paramaxis_core::{
    Category, DimensionShape, Document, Draft, ElementId, Line2, Part, Point2, Reference, Result,
    Side,
};

use crate::geometry::{nearest_on, vec};
use crate::plan::{PlanWall, pick_wall};
use crate::wall_tool::Pointer;

/// What a dimension takes from a wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    Faces,
    Centrelines,
}

/// The nearest straight wall face or grid to a point that will do.
pub(crate) fn straight_under(
    doc: &Document,
    walls: &[PlanWall],
    pointer: Pointer,
    fits: impl Fn(&Line2) -> bool,
) -> Option<(Reference, Line2)> {
    let at = vec(pointer.at);
    let wall = pick_wall(walls, pointer.at, pointer.reach);
    let wall = walls.iter().filter(|w| Some(w.id) == wall);
    let faces = wall.flat_map(|w| {
        let parts = [Part::Exterior, Part::Interior];
        parts.into_iter().zip(w.faces).map(|(part, line)| {
            let element = w.id;
            (Reference { element, part }, line)
        })
    });
    let planes = doc.reference_planes();
    let grids = doc
        .grids()
        .into_iter()
        .chain(planes)
        .map(|(element, line)| {
            let part = Part::Centre;
            (Reference { element, part }, line)
        });
    let gap = |line: &Line2| nearest_on(*line, at).distance(at);
    let all = faces.chain(grids);
    let good = all.filter(|(_, l)| !l.is_arc() && fits(l) && gap(l) <= pointer.reach * 4.0);
    good.min_by(|a, b| gap(&a.1).total_cmp(&gap(&b.1)))
}

/// Measures between parallel things, clicked in turn.
#[derive(Debug)]
pub struct DimensionTool {
    pub prefer: Prefer,
    references: Vec<Reference>,
    /// What a click would add or take away.
    under: Option<(Reference, Line2)>,
    preview: Option<DimensionShape>,
    at: Option<Point2>,
}

impl DimensionTool {
    pub fn new(prefer: Prefer) -> Self {
        Self {
            prefer,
            references: vec![],
            under: None,
            preview: None,
            at: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.references.len() {
            0 => "Click the first wall, opening or grid to measure from.",
            1 => "Click something parallel to measure to.",
            _ => "Click more to add them, or an empty place to put the dimension.",
        }
    }

    pub fn preview(&self) -> Option<&DimensionShape> {
        self.preview.as_ref()
    }

    pub fn under(&self) -> Option<Line2> {
        self.under.map(|(_, line)| line)
    }

    /// Lines already being measured to.
    pub fn picked(&self, doc: &Document) -> Vec<Line2> {
        let lines = self.references.iter();
        lines.filter_map(|r| doc.reference_line(*r, None)).collect()
    }

    pub fn pointer(&mut self, doc: &Document, walls: &[PlanWall], pointer: Pointer) {
        self.at = Some(pointer.at);
        self.under = self.reference_under(doc, walls, pointer);
        self.preview = doc.measure(&self.references, pointer.at, None);
    }

    fn reference_under(
        &self,
        doc: &Document,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Option<(Reference, Line2)> {
        let at = vec(pointer.at);
        let first = self.references.first();
        let first = first.and_then(|r| doc.reference_line(*r, None));
        let fits = |line: &Line2| {
            let parallel = first.is_none_or(|f| {
                let (a, b) = (f.direction_at(0.0), line.direction_at(0.0));
                (a.0 * b.1 - a.1 * b.0).abs() < 1e-4
            });
            !line.is_arc() && parallel
        };
        let gap = |line: &Line2| nearest_on(*line, at).distance(at);
        let mut found: Vec<(f64, Reference, Line2)> = vec![];
        let mut offer = |element, part, line: Line2| {
            if fits(&line) && gap(&line) <= pointer.reach {
                found.push((gap(&line), Reference { element, part }, line));
            }
        };
        for (id, line) in doc.grids().into_iter().chain(doc.reference_planes()) {
            offer(id, Part::Centre, line);
        }
        if let Some(host) = pick_wall(walls, pointer.at, pointer.reach)
            && let Some(wall) = walls.iter().find(|w| w.id == host)
        {
            match self.prefer {
                Prefer::Faces => {
                    offer(host, Part::Exterior, wall.faces[0]);
                    offer(host, Part::Interior, wall.faces[1]);
                }
                Prefer::Centrelines => {
                    let middle = Reference {
                        element: host,
                        part: Part::Centre,
                    };
                    if let Some(line) = doc.reference_line(middle, None) {
                        offer(host, Part::Centre, line);
                    }
                }
            }
            for opening in &wall.openings {
                let [near, far] = opening.ends.map(|[a, b]| Line2::new(a, b));
                offer(opening.id, Part::Near, near);
                offer(opening.id, Part::Far, far);
            }
        }
        let nearest = found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map(|(_, reference, line)| (reference, line))
    }

    /// Returns the dimension once it has been put somewhere.
    pub fn click(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, walls, pointer);
        if let Some((reference, _)) = self.under {
            // A second click takes it away again.
            match self.references.iter().position(|r| *r == reference) {
                Some(i) => drop(self.references.remove(i)),
                None => self.references.push(reference),
            }
            return Ok(None);
        }
        self.place(doc, view)
    }

    /// Puts the dimension where the pointer is.
    pub fn place(&mut self, doc: &mut Document, view: ElementId) -> Result<Option<ElementId>> {
        let (Some(_), Some(at)) = (&self.preview, self.at) else {
            return Ok(None);
        };
        let references = std::mem::take(&mut self.references);
        self.preview = None;
        doc.transact("Dimension", |t| t.create_dimension(view, references, at))
            .map(Some)
    }

    /// Forgets what was picked. Returns false if there was nothing.
    pub fn escape(&mut self) -> bool {
        let busy = !self.references.is_empty();
        *self = Self::new(self.prefer);
        busy
    }
}

/// Whether it is usual to tag a category of element.
pub fn can_tag(category: Category) -> bool {
    use Category as C;
    matches!(
        category,
        C::Walls | C::Doors | C::Windows | C::WallOpenings | C::Floors | C::Roofs | C::Ceilings
    )
}

/// Where a tag goes: beside its opening, on the side pointed at, or else just
/// where it was clicked. `clear` is how far from the wall.
pub fn tag_place(
    doc: &Document,
    walls: &[PlanWall],
    target: ElementId,
    towards: Point2,
    clear: f64,
) -> Point2 {
    let beside = || {
        let wall = walls
            .iter()
            .find(|w| Some(w.id) == doc.host_of(target).ok())?;
        let middle = doc.anchor(target)?;
        let line = wall.location_line;
        let (dx, dy) = line.direction_at(line.distance_along(middle));
        let side = line.left_of(towards).signum();
        let width = wall.faces[0].left_of(wall.faces[1].start).abs();
        let out = side * (width / 2.0 + clear);
        Some(Point2::new(middle.x - dy * out, middle.y + dx * out))
    };
    beside().unwrap_or(towards)
}

/// Writes text where it is clicked.
#[derive(Debug, Default)]
pub struct NoteTool {
    at: Option<Point2>,
    typed: String,
    /// The upright view it is on, if not a plan.
    side: Option<Side>,
}

impl NoteTool {
    pub fn prompt(&self) -> &'static str {
        match self.at {
            None => "Click where the text should start.",
            Some(_) => "Type the text, then press Enter.",
        }
    }

    /// Where the text will be, and as much as there is of it.
    pub fn writing(&self) -> Option<(Point2, &str)> {
        self.at.map(|at| (at, &self.typed[..]))
    }

    /// A click elsewhere finishes what is being written first.
    pub fn click(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        at: Point2,
    ) -> Result<Option<ElementId>> {
        let made = self.enter(doc, view)?;
        if made.is_none() {
            (self.at, self.side) = (Some(at), None);
        }
        Ok(made)
    }

    /// The same on an elevation or a section, at a place across and up.
    pub fn side_click(
        &mut self,
        doc: &mut Document,
        side: Side,
        at: Point2,
    ) -> Result<Option<ElementId>> {
        let none = doc.views()[0].0;
        let made = self.enter(doc, none)?;
        if made.is_none() {
            (self.at, self.side) = (Some(at), Some(side));
        }
        Ok(made)
    }

    pub fn side(&self) -> Option<Side> {
        self.side
    }

    pub fn enter(&mut self, doc: &mut Document, view: ElementId) -> Result<Option<ElementId>> {
        let text = self.typed.trim().to_string();
        let Some(at) = self.at.filter(|_| !text.is_empty()) else {
            return Ok(None);
        };
        let side = self.side;
        self.escape();
        if let Some(side) = side {
            return doc
                .transact("Text", |t| {
                    t.create_draft_on(side, Draft::Text { at, text })
                })
                .map(Some);
        }
        doc.transact("Text", |t| t.create_note(view, at, &text))
            .map(Some)
    }

    pub fn type_char(&mut self, c: char) -> bool {
        if self.at.is_some() {
            self.typed.push(c);
        }
        self.at.is_some()
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    /// Returns false if nothing was being written.
    pub fn escape(&mut self) -> bool {
        self.typed.clear();
        self.at.take().is_some()
    }
}
