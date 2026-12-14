//! Tools for writing on plans: dimensions, tags and text.

use paramaxis_core::{
    BuildingModel, Category, CategoryKind, DimensionShape, Document, Draft, Edge, ElementId, Error,
    Lettering, Line2, Note, Part, Point2, Reference, Result, Side, SideReference, TextAlign,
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
        .straight_grids()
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
    /// The elevation or section that it measures on instead, and what there.
    side: Option<(Side, Vec<SideReference>)>,
    side_under: Option<(SideReference, Line2)>,
    /// The one that the pointer is over, if not a plan.
    over: Option<Side>,
}

impl DimensionTool {
    pub fn new(prefer: Prefer) -> Self {
        Self {
            prefer,
            references: vec![],
            under: None,
            preview: None,
            at: None,
            side: None,
            side_under: None,
            over: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        let on_side = self.side.as_ref().map_or(0, |(_, all)| all.len());
        match self.references.len() + on_side {
            0 if self.over.is_some() => "Click the first level, grid or edge to measure from.",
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
        (self.at, self.over, self.side_under) = (Some(pointer.at), None, None);
        if self.side.is_some() {
            // It is being measured on another view.
            (self.under, self.preview) = (None, None);
            return;
        }
        self.under = self.reference_under(doc, walls, pointer);
        self.preview = doc.measure(&self.references, pointer.at, None);
        self.dress(doc);
    }

    /// Has what is shown look as what is made will.
    fn dress(&mut self, doc: &Document) {
        if let Some(shape) = &mut self.preview {
            shape.style = doc.next_dimension_style();
        }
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
        for (id, line) in doc
            .straight_grids()
            .into_iter()
            .chain(doc.reference_planes())
        {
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
        if self.side.is_some() {
            return Err(begun_elsewhere());
        }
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
        self.preview = None;
        if let Some((side, references)) = self.side.take() {
            let measured = Draft::Dimension { references, at };
            let made = doc.transact("Dimension", |t| t.create_draft_on(side, measured));
            return made.map(Some);
        }
        let references = std::mem::take(&mut self.references);
        doc.transact("Dimension", |t| t.create_dimension(view, references, at))
            .map(Some)
    }

    /// The pointer is over an elevation or a section, at a place across and up,
    /// with some things there that could be measured to, the likeliest first.
    pub fn side_pointer(
        &mut self,
        (doc, model): (&Document, &BuildingModel),
        (side, ids): (Side, &[ElementId]),
        (at, reach): (Point2, f64),
    ) {
        (self.at, self.over) = (Some(at), Some(side));
        (self.under, self.side_under, self.preview) = (None, None, None);
        let is_elsewhere = self.side.as_ref().is_some_and(|(on, _)| *on != side);
        if is_elsewhere || !self.references.is_empty() {
            return;
        }
        let picked = self.side.as_ref().map_or(&[][..], |(_, all)| all);
        let lines = |ids: &[ElementId]| doc.side_references(side, ids, at, model);
        let first = picked.first().and_then(|first| {
            let mut own = lines(&[first.element]).into_iter();
            own.find(|(r, _)| r == first)
        });
        let is_flat = |l: &Line2| l.direction_at(0.0).1.abs() < 0.5;
        let all = lines(ids);
        let has_middle = |id| {
            let is_wall = doc.category(id) == Ok(Category::Walls);
            is_wall
                && all
                    .iter()
                    .any(|(r, _)| r.element == id && r.edge == Edge::Line)
        };
        let fits = |(r, line): &&(SideReference, Line2)| {
            let wanted = match (r.edge, self.prefer) {
                (Edge::Line, Prefer::Faces) => !has_middle(r.element),
                (Edge::Left | Edge::Right, Prefer::Centrelines) => !has_middle(r.element),
                _ => true,
            };
            wanted && first.is_none_or(|(_, f)| is_flat(&f) == is_flat(line))
        };
        let gap = |line: &Line2| nearest_on(*line, vec(at)).distance(vec(at));
        let near = all.iter().filter(fits).filter(|(_, l)| gap(l) <= reach);
        self.side_under = near.min_by(|a, b| gap(&a.1).total_cmp(&gap(&b.1))).copied();
        self.preview = doc.side_measure(side, picked, at, model);
        self.dress(doc);
    }

    /// Returns the dimension once it has been put somewhere.
    pub fn side_click(
        &mut self,
        doc: &mut Document,
        model: &BuildingModel,
        (side, ids): (Side, &[ElementId]),
        (at, reach): (Point2, f64),
    ) -> Result<Option<ElementId>> {
        self.side_pointer((doc, model), (side, ids), (at, reach));
        if !self.references.is_empty() || self.side.as_ref().is_some_and(|(on, _)| *on != side) {
            return Err(begun_elsewhere());
        }
        let Some((reference, _)) = self.side_under else {
            return self.place(doc, doc.views()[0].0);
        };
        let (_, all) = self.side.get_or_insert((side, vec![]));
        match all.iter().position(|r| *r == reference) {
            Some(i) => drop(all.remove(i)),
            None => all.push(reference),
        }
        if all.is_empty() {
            self.side = None;
        }
        Ok(None)
    }

    /// Whether it is an elevation or a section that the pointer is over.
    pub fn is_over(&self, side: Side) -> bool {
        self.over == Some(side)
    }

    /// Lines to show on that: those measured to, and what a click would take.
    pub fn side_picked(
        &self,
        doc: &Document,
        model: &BuildingModel,
        side: Side,
    ) -> Vec<(SideReference, Line2)> {
        let picked = match &self.side {
            Some((on, all)) if *on == side => &all[..],
            _ => &[],
        };
        let near = self.at.unwrap_or(Point2::new(0.0, 0.0));
        let lines = picked.iter().filter_map(|r| {
            let own = doc.side_references(side, &[r.element], near, model);
            own.into_iter().find(|(known, _)| known == r)
        });
        let under = self.side_under.filter(|_| self.is_over(side));
        lines.chain(under).collect()
    }

    /// Forgets what was picked. Returns false if there was nothing.
    pub fn escape(&mut self) -> bool {
        let busy = !self.references.is_empty() || self.side.is_some();
        *self = Self::new(self.prefer);
        busy
    }
}

fn begun_elsewhere() -> Error {
    Error::InvalidValue("this was started on another view".into())
}

/// Whether it is usual to tag a category of element.
pub fn can_tag(category: Category) -> bool {
    use Category as C;
    let has_no_shape = matches!(
        category,
        C::Shafts
            | C::Rooms
            | C::RoomSeparation
            | C::Areas
            | C::AreaBoundaries
            | C::Topography
            | C::PropertyLines
            | C::Lines
            | C::ModelText
    );
    category.kind() == CategoryKind::Model && !has_no_shape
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

/// Writes on a view. What the writing points to is clicked first, if anything.
#[derive(Debug, Clone)]
pub struct NoteTool {
    /// The type of note to make, or the first there is.
    pub kind: Option<ElementId>,
    pub align: TextAlign,
    /// How wide it can be, in millimetres on paper.
    pub width: Option<f64>,
    /// How many clicks come before the one for the writing: one for what it
    /// points to, and another for a corner on the way.
    corners: usize,
    curved: bool,
    leader: Vec<Point2>,
    at: Option<Point2>,
    hover: Option<Point2>,
    /// Each letter with how it looks.
    typed: Vec<(char, Lettering)>,
    /// How the next one will look.
    pub look: Lettering,
    /// The upright view it is on, if not a plan.
    side: Option<Side>,
}

impl Default for NoteTool {
    fn default() -> Self {
        Self {
            kind: None,
            align: TextAlign::Left,
            width: None,
            corners: 0,
            curved: false,
            leader: vec![],
            at: None,
            hover: None,
            typed: vec![],
            look: Lettering::default(),
            side: None,
        }
    }
}

impl NoteTool {
    pub fn prompt(&self) -> &'static str {
        match (self.at, self.corners - self.leader.len()) {
            (Some(_), _) => {
                "Type the text, then press Enter. Shift and Enter together start a new line."
            }
            (None, 0) => "Click where the text should go.",
            (None, _) if self.leader.is_empty() => "Click what the text is about.",
            (None, _) => "Click where its leader should turn.",
        }
    }

    pub fn corners(&self) -> usize {
        self.corners
    }

    pub fn curved(&self) -> bool {
        self.curved
    }

    /// Whether there is a leader, whether it has a corner, and whether it bends
    /// round that.
    pub fn set_corners(&mut self, corners: usize, curved: bool) {
        self.escape();
        (self.corners, self.curved) = (corners.min(2), curved);
    }

    /// The note as it would be, with a bar where the next letter goes.
    pub fn writing(&self) -> Option<Note> {
        let at = match self.at {
            Some(at) => at,
            None => self.hover.filter(|_| !self.leader.is_empty())?,
        };
        let bar = [('|', self.look)];
        Some(self.note(at, self.typed.iter().copied().chain(bar)))
    }

    /// Whether what is typed goes into a note.
    pub fn is_writing(&self) -> bool {
        self.at.is_some()
    }

    fn note(&self, at: Point2, letters: impl Iterator<Item = (char, Lettering)>) -> Note {
        let letters: Vec<_> = letters.collect();
        let text: String = letters.iter().map(|(c, _)| c).collect();
        let mut note = Note {
            align: self.align,
            width: self.width,
            leader: self.leader.clone(),
            curved: self.curved && self.corners == 2,
            ..Note::new(at, &text)
        };
        let mut from = 0;
        for alike in letters.chunk_by(|a, b| a.1 == b.1) {
            let to = from + alike.iter().map(|(c, _)| c.len_utf8()).sum::<usize>();
            let look = alike[0].1;
            if look != Lettering::default() {
                note.set_look(from..to, |l| *l = look);
            }
            from = to;
        }
        note
    }

    /// The pointer has moved over a plan, or over an upright view.
    pub fn pointer(&mut self, side: Option<Side>, at: Point2) {
        self.hover = (self.side == side).then_some(at);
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
            self.put(None, at);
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
            self.put(Some(side), at);
        }
        Ok(made)
    }

    fn put(&mut self, side: Option<Side>, at: Point2) {
        // Nothing has been typed if it already has a place.
        if self.side != side || (self.at.is_some() && self.corners > 0) {
            self.escape();
        }
        (self.side, self.hover) = (side, Some(at));
        match self.leader.len() < self.corners {
            true => self.leader.push(at),
            false => self.at = Some(at),
        }
    }

    pub fn side(&self) -> Option<Side> {
        self.side
    }

    pub fn enter(&mut self, doc: &mut Document, view: ElementId) -> Result<Option<ElementId>> {
        let mut words = &self.typed[..];
        while let [(c, _), rest @ ..] = words
            && c.is_whitespace()
        {
            words = rest;
        }
        while let [rest @ .., (c, _)] = words
            && c.is_whitespace()
        {
            words = rest;
        }
        let Some(at) = self.at.filter(|_| !words.is_empty()) else {
            return Ok(None);
        };
        let note = self.note(at, words.iter().copied());
        let (side, kind) = (self.side, self.kind);
        self.escape();
        let made = doc.transact("Text", |t| {
            let id = match side {
                Some(side) => t.create_draft_on(side, Draft::Text(note))?,
                None => t.create_note(view, note)?,
            };
            if let Some(kind) = kind {
                t.change_type(id, kind)?;
            }
            Ok(id)
        });
        made.map(Some)
    }

    pub fn type_char(&mut self, c: char) -> bool {
        if self.at.is_some() {
            self.typed.push((c, self.look));
        }
        self.at.is_some()
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    /// Returns false if nothing was begun.
    pub fn escape(&mut self) -> bool {
        let begun = self.at.is_some() || !self.leader.is_empty();
        self.typed.clear();
        self.leader.clear();
        (self.at, self.hover) = (None, None);
        self.look = Lettering::default();
        begun
    }
}
