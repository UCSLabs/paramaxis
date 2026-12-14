//! Copying elements to the clipboard, and putting them down again.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use iced::widget::canvas::Frame;
use iced::widget::{checkbox, column, row, scrollable, space, text};
use iced::{Element, Fill};
use paramaxis_core::{
    BuildingModel, Clip, Document, ElementId, PasteOn, Point2, Result, Side, Transform as Turned,
};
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
    /// What another window has copied.
    fn read(text: &str) -> Result<Self> {
        Ok(Self::of(Clip::from_text(text)?))
    }

    /// Something copied as it looks by itself.
    fn of(clip: Clip) -> Self {
        let ids = clip.built() | clip.drawn();
        let marks = marks_on(clip.source(), clip.was_on(), &ids);
        Self { clip, marks }
    }

    #[cfg(test)]
    pub fn look(&self) -> &[Mark] {
        &self.marks
    }

    /// The same once another project is open.
    pub fn elsewhere(&self) -> Arc<Self> {
        Arc::new(Self {
            clip: self.clip.clone().from_elsewhere(),
            marks: self.marks.clone(),
        })
    }
}

/// What is written or drawn on a view, as it looks there.
fn marks_on(doc: &Document, on: Option<PasteOn>, ids: &BTreeSet<ElementId>) -> Vec<Mark> {
    match on {
        Some(PasteOn::Plan(view)) => {
            let plan = plan::Plan::new(doc, &BuildingModel::new(doc), view);
            let marks = plan.iter().flat_map(|plan| plan.marks_of(ids));
            marks.map(|(_, mark)| mark.clone()).collect()
        }
        Some(PasteOn::Side(side)) => {
            let paper = f64::from(doc.side_scale(side));
            let all = doc.drawn_on(side, paper).into_iter();
            let all = all.filter(|(id, ..)| ids.contains(id));
            all.map(|(_, category, drawn)| Mark::Drawn(category, drawn))
                .collect()
        }
        None => vec![],
    }
}

/// Where windows leave what was copied for each other.
#[derive(Debug, Clone, Default)]
pub struct Shared {
    file: Option<PathBuf>,
    /// When what this window has was left there.
    known: Option<SystemTime>,
    /// Whether another has left something since.
    pub is_newer: bool,
}

impl Shared {
    /// In the folder of one's own that the settings are in.
    pub fn usual() -> Self {
        Self::at(paramaxis_mcp::live::folder().map(|f| f.join("copied.json")))
    }

    pub fn at(file: Option<PathBuf>) -> Self {
        let mut shared = Self {
            file,
            ..Self::default()
        };
        shared.look();
        shared
    }

    fn written(&self) -> Option<SystemTime> {
        let file = self.file.as_ref()?;
        std::fs::metadata(file).ok()?.modified().ok()
    }

    /// Sees whether another window has copied something since this one did.
    pub fn look(&mut self) {
        let written = self.written();
        self.is_newer = written.is_some() && written != self.known;
    }

    fn leave(&mut self, clip: &Clip) -> std::result::Result<(), String> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        let text = clip.to_text().map_err(|e| e.to_string())?;
        let done = paramaxis_mcp::write_private(file, text.as_bytes());
        // What is there now is this, or is older than this.
        self.known = self.written();
        self.is_newer = false;
        done
    }

    fn take(&mut self) -> Option<Result<Copied>> {
        self.look();
        if !self.is_newer {
            return None;
        }
        (self.known, self.is_newer) = (self.written(), false);
        let text = std::fs::read_to_string(self.file.as_ref()?).ok()?;
        Some(Copied::read(&text))
    }
}

/// Copied elements on their way to being put down.
#[derive(Debug)]
pub struct Pasting {
    copied: Arc<Copied>,
    /// The project that they are from, to work out how they look.
    source: Document,
    /// What they are there, which is copies of them once they are turned.
    shown: BTreeSet<ElementId>,
    marks: Vec<Mark>,
    /// Which of their corners they are held by, if not the middle.
    corner: Option<usize>,
    corners: Vec<Point2>,
    quarters: u8,
    mover: ModifyTool,
    /// Where they are over now.
    over: Option<(PasteOn, Point2)>,
}

impl Pasting {
    pub fn new(copied: Arc<Copied>) -> Self {
        Self {
            source: copied.clip.source().clone(),
            shown: copied.clip.built().clone(),
            marks: copied.marks.clone(),
            corner: None,
            corners: copied.clip.corners(),
            quarters: 0,
            mover: ModifyTool::holding(copied.clip.middle()),
            over: None,
            copied,
        }
    }

    fn angle(&self) -> f64 {
        f64::from(self.quarters) * std::f64::consts::FRAC_PI_2
    }

    /// What they are held by, once they are turned.
    fn held_by(&self) -> Point2 {
        let middle = self.copied.clip.middle();
        let corner = self.corner.and_then(|i| self.corners.get(i));
        Turned::rotation(middle, self.angle()).apply(*corner.unwrap_or(&middle))
    }

    /// Takes hold of them by their next corner, or the middle after the last.
    pub fn next_corner(&mut self) {
        let next = self.corner.map_or(0, |i| i + 1);
        self.corner = (next < self.corners.len()).then_some(next);
        self.mover = ModifyTool::holding(self.held_by());
    }

    /// A quarter turn.
    pub fn turn(&mut self) {
        self.quarters = (self.quarters + 1) % 4;
        let clip = &self.copied.clip;
        self.source = clip.source().clone();
        self.shown = clip.built().clone();
        self.marks = self.copied.marks.clone();
        if self.quarters != 0 {
            let all = clip.built() | clip.drawn();
            let turn = Turned::rotation(clip.middle(), self.angle());
            let made = self.source.transact("Turn", |t| t.copy(&all, &turn));
            // Those that cannot be are said to be so once they are put down.
            let made: BTreeSet<_> = made.unwrap_or_default().into_iter().collect();
            self.marks = marks_on(&self.source, clip.was_on(), &made);
            self.shown = match self.is_drawn() {
                true => BTreeSet::new(),
                false => made,
            };
        }
        self.mover = ModifyTool::holding(self.held_by());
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
        self.mover
            .pointer(&mut self.source, walls, &self.shown, pointer);
        let at = self.mover.snap().map_or(pointer.at, |s| s.point);
        self.over = Some((PasteOn::Plan(view), at));
    }

    pub fn side_pointer(&mut self, side: Side, at: Point2) {
        self.over = Some((PasteOn::Side(side), at));
    }

    fn by(&self, at: Point2) -> (f64, f64) {
        let from = self.held_by();
        (at.x - from.x, at.y - from.y)
    }

    /// Puts them down where the pointer last was.
    pub fn place(&self, doc: &mut Document) -> Result<BTreeSet<ElementId>> {
        match self.over {
            Some((on, at)) => doc.transact("Paste", |t| {
                t.paste_turned(&self.copied.clip, self.by(at), self.angle(), on)
            }),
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
        for mark in &self.marks {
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
        let left = self.shared.leave(&copied.clip);
        self.clip = Some(Arc::new(copied));
        let things = match count {
            1 => "1 element".into(),
            n => format!("{n} elements"),
        };
        let done = if cut { "Cut" } else { "Copied" };
        let also = self.notice.take().filter(|_| cut);
        let mut also = also.map_or(String::new(), |also| format!(" {also}"));
        if let Err(error) = left {
            also += &format!(" Other windows cannot paste it: {error}.");
        }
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

    /// Starts putting something down that was not copied from here.
    pub fn paste_this(&mut self, clip: Clip) {
        let pasting = Pasting::new(Arc::new(Copied::of(clip)));
        self.tool = Some(Tool::Paste(Box::new(pasting)));
        self.expect_view(false);
    }

    /// Whether there is anything to paste.
    pub fn has_copied(&self) -> bool {
        self.clip.is_some() || self.shared.is_newer
    }

    /// The last thing copied, in this window or another.
    fn copied(&mut self) -> Option<Arc<Copied>> {
        match self.shared.take() {
            Some(Ok(copied)) => self.clip = Some(Arc::new(copied)),
            Some(Err(error)) => {
                self.notice = Some(format!(
                    "What another window copied cannot be read: {error}"
                ));
                return None;
            }
            None => {}
        }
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
