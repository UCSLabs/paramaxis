//! Match Type: one thing is clicked, and then others that are to be of the
//! same type. It works wherever things can be clicked.

use paramaxis_core::{Category, ElementId};

use crate::app::{App, Command};

/// Where that has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Matching {
    /// What the rest are to be like, once it has been clicked.
    from: Option<ElementId>,
}

impl App {
    /// Starts from what is selected, if that is one thing.
    pub fn start_matching(&mut self) {
        self.run(Command::Select);
        let mut chosen = self.view.selected.iter().copied();
        let from = match (chosen.next(), chosen.next()) {
            (Some(id), None) => Some(id).filter(|id| self.doc.type_of(*id).is_ok()),
            _ => None,
        };
        // Nothing stays selected, so that nothing is dragged by mistake.
        self.select(None);
        self.matching = Some(Matching { from });
    }

    /// Goes back a step. Returns false if it was not under way.
    pub fn stop_matching(&mut self) -> bool {
        match &mut self.matching {
            Some(Matching { from }) if from.is_some() => *from = None,
            Some(_) => self.matching = None,
            None => return false,
        }
        true
    }

    pub fn matching_prompt(&self) -> Option<String> {
        Some(match self.matching?.from {
            None => "Click something of the type that others are to be.".into(),
            Some(id) => {
                let like = self.describe(id).unwrap_or_default();
                format!("Click or box what is to be like {like}. Esc to start from another.")
            }
        })
    }

    /// Takes what was clicked, or is in a box.
    pub fn match_to(&mut self, ids: &[ElementId]) {
        self.notice = None;
        let from = self.matching.and_then(|m| m.from);
        // It may have been deleted, or undone.
        let from = from.filter(|id| self.doc.type_of(*id).is_ok());
        let Some(from) = from else {
            let mut first = ids.iter().copied();
            let first = first.find(|id| self.doc.type_of(*id).is_ok());
            self.matching = Some(Matching { from: first });
            return;
        };
        let category = |id| self.doc.category(id).ok();
        let of_kind = category(from);
        let suits = |id: &ElementId| *id != from && category(*id) == of_kind;
        let like: Vec<_> = ids.iter().copied().filter(suits).collect();
        if like.is_empty() {
            if ids.iter().any(|id| *id != from) {
                let name = of_kind.map_or("", Category::name);
                self.notice = Some(format!("Only {name} can be matched to that."));
            }
            return;
        }
        self.change("Match Type", |t| t.match_type(from, &like));
        if self.notice.is_none() && like.len() > 1 {
            self.notice = Some(format!("Matched {}.", like.len()));
        }
    }
}
