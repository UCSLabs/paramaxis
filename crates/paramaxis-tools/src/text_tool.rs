//! Places solid text on the work plane, in any view that sees it.

use std::f64::consts::{FRAC_PI_2, TAU};

use paramaxis_core::{
    ComponentShape, Document, ElementId, Error, ModelText, Point2, Result, Surface, WorkPlane,
};

use crate::elevation::Plane;
use crate::plan::PlanWall;
use crate::plane_tool::place_in;
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap;
use crate::wall_tool::Pointer;

#[derive(Debug)]
pub struct TextTool {
    /// What to place it on. Without one, plans place it on their own level.
    pub plane: Option<WorkPlane>,
    pub type_id: ElementId,
    /// What to place. Its plane and place are those of the pointer.
    text: ModelText,
    /// Where it would go, while the pointer is over somewhere that it can.
    shape: Option<ComponentShape>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
}

impl TextTool {
    pub fn new(plane: Option<WorkPlane>, type_id: ElementId, text: ModelText) -> Self {
        Self {
            plane,
            type_id,
            text,
            shape: None,
            snap: None,
            override_next: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        "Click where the text goes. Space turns it on a level surface. Esc exits the tool."
    }

    pub fn text(&self) -> &ModelText {
        &self.text
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    /// The text as it would be placed.
    pub fn preview(&self) -> Option<&ComponentShape> {
        self.shape.as_ref()
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    /// Turns it a quarter of the way round.
    pub fn turn(&mut self) {
        self.text.rotation = (self.text.rotation + FRAC_PI_2) % TAU;
    }

    fn show(&mut self, doc: &Document) {
        let style = doc.text_style(self.type_id);
        // It has no number of its own until it is placed.
        let shape = style.and_then(|s| doc.text_as_built(self.type_id, &self.text, s));
        self.shape = shape.ok();
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        (self.shape, self.snap) = (None, None);
        let plane = self.plane.unwrap_or(WorkPlane::Level(level));
        if !doc.surface(&plane).is_ok_and(|s| s.is_flat()) {
            return;
        }
        let snap = find_snap(doc, level, walls, pointer, None, self.override_next);
        self.snap = Some(snap);
        (self.text.plane, self.text.at) = (plane, snap.point);
        self.show(doc);
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, level, walls, pointer);
        self.override_next = None;
        if self.shape.is_none() {
            return Err(Error::InvalidValue(
                "the work plane is upright, so place text on it in a section, an elevation or the \
                 viewer"
                    .into(),
            ));
        }
        self.place(doc).map(Some)
    }

    fn lay(&mut self, doc: &Document, view: &Plane, at: Point2) -> Result<()> {
        let (plane, place) = place_in(doc, self.plane, view, at)?;
        (self.text.plane, self.text.at) = (plane, place);
        // So that it reads from left to right in this view.
        if let Surface::Upright(line) = doc.surface(&plane)? {
            let next = view.meets(line, at.x + 1.0);
            self.text.backwards = next.is_some_and(|along| along < place.x);
        }
        self.show(doc);
        Ok(())
    }

    /// The pointer has moved over an upright view, to a place across and up.
    pub fn side_pointer(&mut self, doc: &Document, view: &Plane, at: Point2) {
        self.snap = None;
        if self.lay(doc, view, at).is_err() {
            self.shape = None;
        }
    }

    pub fn side_click(
        &mut self,
        doc: &mut Document,
        view: &Plane,
        at: Point2,
    ) -> Result<Option<ElementId>> {
        self.snap = None;
        self.lay(doc, view, at)?;
        self.place(doc).map(Some)
    }

    fn place(&self, doc: &mut Document) -> Result<ElementId> {
        let mut text = self.text.clone();
        if !doc.surface(&text.plane)?.is_flat() {
            text.rotation = 0.0;
        }
        doc.transact("Model Text", |t| t.create_model_text(self.type_id, text))
    }
}
