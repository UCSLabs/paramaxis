//! The outlines on a plan of the views that enlarge parts of it: choosing one,
//! dragging it about, and opening its view.

use paramaxis_core::{Category, ElementId, Line2, Point2};
use paramaxis_tools::Pointer;

use crate::app::App;
use crate::dock::Panel;
use crate::elevation::Source;
use crate::plan::Plan;

/// What is held when all of one is dragged, after its four edges.
pub const WHOLE: usize = 4;

/// Part of a plan that another view shows larger.
#[derive(Debug, Clone, PartialEq)]
pub struct Callout {
    pub id: ElementId,
    pub name: String,
    pub part: [Point2; 2],
}

/// The corners of a part, in order round it.
fn corners([a, b]: [Point2; 2]) -> [Point2; 4] {
    [a, Point2::new(b.x, a.y), b, Point2::new(a.x, b.y)]
}

impl Callout {
    /// How far a place is from its outline.
    fn gap(&self, at: Point2) -> f64 {
        let c = corners(self.part);
        let sides = (0..4).map(|i| Line2::new(c[i], c[(i + 1) % 4]));
        let gaps = sides.map(|side| Line2::new(side.nearest(at), at).length());
        gaps.fold(f64::INFINITY, f64::min)
    }

    /// The part once an edge, or all of it, has been dragged.
    pub fn dragged(&self, edge: usize, from: Point2, to: Point2) -> [Point2; 2] {
        match edge {
            WHOLE => {
                let by = (to.x - from.x, to.y - from.y);
                self.part.map(|q| Point2::new(q.x + by.0, q.y + by.1))
            }
            edge => crate::cropping::moved(self.part, edge, to),
        }
    }
}

impl Plan {
    /// The callout whose outline is under the pointer.
    pub fn callout_at(&self, pointer: Pointer) -> Option<&Callout> {
        let reach = pointer.reach / 2.0;
        let near = self.callouts.iter().map(|c| (c.gap(pointer.at), c));
        let near = near.filter(|(gap, _)| *gap <= reach && self.is_shown(pointer.at));
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, c)| c)
    }

    /// The one that has been clicked.
    pub fn chosen_callout(&self) -> Option<&Callout> {
        self.callouts.iter().find(|c| Some(c.id) == self.chosen)
    }
}

impl App {
    /// The callout that was clicked last in the plan in hand, unless something
    /// else has been selected since.
    pub fn callout_in_hand(&self) -> Option<ElementId> {
        if !self.view.selected.is_empty() || self.tool.is_some() {
            return None;
        }
        let Some(Panel::Plan(plan)) = self.active_view() else {
            return None;
        };
        Some(self.plans.get(&plan)?.chosen_callout()?.id)
    }

    pub fn choose_callout(&mut self, view: ElementId, id: Option<ElementId>) {
        let Some(plan) = self.plans.get_mut(&view) else {
            return;
        };
        plan.chosen = id;
        if let Some(callout) = plan.chosen_callout() {
            self.notice = Some(format!(
                "{}: drag its dots or its outline, or double-click to open it.",
                callout.name
            ));
        }
    }

    /// What can be opened of what is in hand: the view of a callout or section.
    pub fn view_in_hand(&self) -> Option<Panel> {
        if let Some(callout) = self.callout_in_hand() {
            return Some(Panel::Plan(callout));
        }
        let mut selected = self.view.selected.iter();
        let (Some(id), None) = (selected.next(), selected.next()) else {
            return None;
        };
        self.view_of_mark(*id)
    }

    /// The view that something on a plan stands for.
    pub fn view_of_mark(&self, id: ElementId) -> Option<Panel> {
        if self.doc.view_kind(id).is_ok() {
            return Some(Panel::Plan(id));
        }
        let is_section = self.doc.category(id) == Ok(Category::Sections);
        is_section.then_some(Panel::Elevation(Source::Section(id)))
    }

    /// Shows more or less in a callout, as its outline was dragged.
    pub fn keep_callout(&mut self, view: ElementId) {
        let plan = self.plans.get(&view);
        let Some(Callout { id, part, .. }) = plan.and_then(|p| p.chosen_callout()).cloned() else {
            return;
        };
        if self.doc.stored_crop(id) == Some(part) {
            return;
        }
        let is_off = self.doc.crop(id).is_none();
        self.change("Move Callout", |t| {
            t.set_crop(id, Some(part))?;
            t.set_crop_off(id, is_off)
        });
    }
}
