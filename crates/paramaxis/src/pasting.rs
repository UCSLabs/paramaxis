//! Copying elements to the clipboard, and putting them down again.

use std::collections::BTreeSet;
use std::sync::Arc;

use iced::widget::canvas::Frame;
use iced::widget::{checkbox, column, row, scrollable, space, text};
use iced::{Element, Fill};
use paramaxis_core::{Clip, Document, ElementId, PasteOn, Point2, Result, Side};
use paramaxis_tools::{ModifyTool, Outcome, PlanWall, Pointer};

use crate::app::{App, Command};
use crate::dialog::{cancel, main, title};
use crate::dock::Panel;
use crate::plan::{self, ACCENT, Mark, Transform};
use crate::tool::Tool;

const TEXT_SIZE: f32 = 12.0;

/// What was copied, and how it looks.
#[derive(Debug, Clone)]
pub struct Copied {
    pub clip: Clip,
    marks: Vec<Mark>,
}

impl Copied {
    /// The same once another project is open.
    pub fn elsewhere(&self) -> Arc<Self> {
        Arc::new(Self {
            clip: self.clip.clone().from_elsewhere(),
            marks: self.marks.clone(),
        })
    }
}

/// Copied elements on their way to being put down.
#[derive(Debug)]
pub struct Pasting {
    copied: Arc<Copied>,
    /// The project that they are from, to work out how they look.
    source: Document,
    mover: ModifyTool,
    /// Where they are over now.
    over: Option<(PasteOn, Point2)>,
}

impl Pasting {
    pub fn new(copied: Arc<Copied>) -> Self {
        Self {
            source: copied.clip.source().clone(),
            mover: ModifyTool::holding(copied.clip.middle()),
            over: None,
            copied,
        }
    }

    /// Whether some of them can be on an elevation or a section, or on a sheet.
    pub fn is_drawn(&self) -> bool {
        self.copied.clip.built().is_empty()
    }

    pub fn plan_pointer(&mut self, view: ElementId, walls: &[PlanWall], pointer: Pointer) {
        let pointer = Pointer {
            orthogonal: false,
            ..pointer
        };
        let built = self.copied.clip.built();
        self.mover.pointer(&mut self.source, walls, built, pointer);
        let at = self.mover.snap().map_or(pointer.at, |s| s.point);
        self.over = Some((PasteOn::Plan(view), at));
    }

    pub fn side_pointer(&mut self, side: Side, at: Point2) {
        self.over = Some((PasteOn::Side(side), at));
    }

    fn by(&self, at: Point2) -> (f64, f64) {
        let from = self.copied.clip.middle();
        (at.x - from.x, at.y - from.y)
    }

    /// Puts them down where the pointer last was.
    pub fn place(&self, doc: &mut Document) -> Result<BTreeSet<ElementId>> {
        match self.over {
            Some((on, at)) => {
                doc.transact("Paste", |t| t.paste(&self.copied.clip, self.by(at), on))
            }
            None => Ok(BTreeSet::new()),
        }
    }

    pub fn plan_click(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Outcome> {
        self.plan_pointer(view, walls, pointer);
        self.place(doc).map(|made| Outcome::Changed {
            select: Some(made.into_iter().collect()),
            finished: true,
        })
    }

    /// Shows them where they would go, if that is on this view.
    pub fn draw(&self, frame: &mut Frame, view: Transform, on: PasteOn, paper: u32) {
        let Some((_, at)) = self.over.filter(|(over, _)| *over == on) else {
            return;
        };
        if matches!(on, PasteOn::Plan(_)) {
            plan::draw_carried(frame, &self.mover, view);
        }
        let (dx, dy) = self.by(at);
        let by = iced::Vector::new((dx / view.scale()) as f32, (-dy / view.scale()) as f32);
        for mark in &self.copied.marks {
            mark.draw(frame, view.panned(by), paper, ACCENT);
        }
    }
}

/// The levels to put copies on.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    chosen: BTreeSet<ElementId>,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Level(ElementId, bool),
    Ok,
    Cancel,
}

impl App {
    /// The view that things would be put on if not told where.
    fn paste_place(&self) -> Option<PasteOn> {
        if let Some(sheet) = self.sheet_in_hand() {
            return Some(PasteOn::Side(Side::Sheet(sheet)));
        }
        match self.active_view()? {
            Panel::Plan(view) => Some(PasteOn::Plan(view)),
            Panel::Elevation(source) => source.side().map(PasteOn::Side),
            _ => None,
        }
    }

    /// Copies what is selected, and deletes it if it is cut. Returns whether
    /// there was anything.
    pub fn copy_selection(&mut self, cut: bool) {
        if self.blocked_by_sketch() {
            return;
        }
        self.notice = None;
        self.apply_drafts();
        let selected = self.view.selected.clone();
        if selected.is_empty() {
            self.notice = Some("Select something to copy first.".into());
            return;
        }
        let clip = match self.doc.clip(&selected, self.active_plan()) {
            Ok(clip) => clip,
            Err(error) => {
                self.notice = Some(format!("Not copied: {error}"));
                return;
            }
        };
        let count = clip.len();
        let copied = Copied {
            marks: self.marks_of(&selected),
            clip,
        };
        if cut {
            self.run(Command::Select);
            let steps = self.doc.undo_names().count();
            self.delete_selection();
            if self.doc.undo_names().count() == steps {
                // It is pinned, or somebody else's.
                return;
            }
        }
        self.clip = Some(Arc::new(copied));
        let things = match count {
            1 => "1 element".into(),
            n => format!("{n} elements"),
        };
        let done = if cut { "Cut" } else { "Copied" };
        let also = self.notice.take().filter(|_| cut);
        let also = also.map_or(String::new(), |also| format!(" {also}"));
        self.notice = Some(format!("{done} {things}.{also}"));
    }

    /// Starts putting down what was copied.
    pub fn paste(&mut self) {
        self.run(Command::Select);
        self.notice = None;
        let Some(copied) = self.copied() else {
            return;
        };
        let pasting = Pasting::new(copied);
        let is_drawn = pasting.is_drawn();
        self.tool = Some(Tool::Paste(Box::new(pasting)));
        self.expect_view(is_drawn);
    }

    fn copied(&mut self) -> Option<Arc<Copied>> {
        if self.clip.is_none() {
            self.notice = Some("Nothing has been copied yet.".into());
        }
        self.clip.clone()
    }

    /// Puts what was copied just where it was, on the view in front.
    pub fn paste_in_place(&mut self) {
        self.run(Command::Select);
        self.notice = None;
        let Some(copied) = self.copied() else {
            return;
        };
        let Some(on) = self.paste_place() else {
            self.notice =
                Some("Open a plan, an elevation, a section or a sheet to paste on.".into());
            return;
        };
        let made = self
            .doc
            .transact("Paste", |t| t.paste(&copied.clip, (0.0, 0.0), on));
        self.pasted(made);
    }

    /// Follows up putting things down.
    pub fn pasted(&mut self, made: Result<BTreeSet<ElementId>>) {
        match made {
            Ok(made) if made.is_empty() => {}
            Ok(made) => {
                self.run(Command::Select);
                self.model_changed();
                self.set_selection(made);
            }
            Err(error) => self.notice = Some(format!("Not pasted: {error}")),
        }
    }

    pub fn update_pasting(&mut self, message: Message) {
        self.review.pasting.problem = None;
        match message {
            Message::Help => {}
            Message::Cancel => self.review.page = None,
            Message::Level(level, on) => {
                let chosen = &mut self.review.pasting.chosen;
                if on {
                    chosen.insert(level);
                } else {
                    chosen.remove(&level);
                }
            }
            Message::Ok => {
                let Some(copied) = self.copied() else {
                    return;
                };
                let levels = std::mem::take(&mut self.review.pasting.chosen);
                let made = self
                    .doc
                    .transact("Paste", |t| t.paste_on_levels(&copied.clip, &levels));
                match made {
                    Ok(made) => {
                        self.review.page = None;
                        self.pasted(Ok(made));
                    }
                    Err(error) => {
                        self.review.pasting = Draft {
                            chosen: levels,
                            problem: Some(format!("Not pasted: {error}.")),
                        };
                    }
                }
            }
        }
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    // As they are stacked.
    let levels = doc.levels().into_iter().rev().map(|level| {
        let name = doc.name(level).unwrap_or_default();
        checkbox(draft.chosen.contains(&level))
            .label(name)
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(move |on| Message::Level(level, on))
            .into()
    });
    column![
        title(
            "Paste on Levels",
            Some(Message::Cancel),
            Some(Message::Help)
        ),
        text("What was copied goes on each of these levels, above or below where it was.")
            .size(TEXT_SIZE)
            .style(text::secondary),
        scrollable(column(levels).spacing(8).width(Fill)).height(Fill),
    ]
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(
        row![
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            main("Paste", (!draft.chosen.is_empty()).then_some(Message::Ok)),
        ]
        .spacing(8),
    )
    .spacing(12)
    .into()
}
