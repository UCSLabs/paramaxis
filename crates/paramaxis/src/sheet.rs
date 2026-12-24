//! A sheet on screen, its settings in the Properties palette, and its PDF.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use iced::widget::canvas::{self, Frame, Path, Text};
use iced::widget::{
    button, column, container, mouse_area, pick_list, row, rule, scrollable, text, text_input,
};
use iced::{
    Center, Element, Event, Fill, FillPortion, Point, Rectangle, Renderer, Size, Task, Theme,
    alignment, keyboard, mouse,
};
use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, Facing, GuideGrid, Line2, PaperSize, ParameterId,
    PasteOn, Placed, Point2, ProjectInfo, SchedulePart, Sheet, SheetRevision, SheetShape, Side,
    Viewport,
};
use paramaxis_exchange::CadFormat;
use paramaxis_view::Scene;

use crate::drawing::{self, Align, Drawing, HAIR, Item, MEDIUM, Picture, TEXT, THICK, THIN, p};
// Sheets are paper, and white whatever the window is.
use crate::notes;
use crate::{pictures, viewing};
use paramaxis_tools::Pointer;

use crate::plan::{ACCENT, Choice as Picking, INK, Mark, SHEET, Transform, pen, tone};

const TEXT_SIZE: f32 = 12.0;
/// From the edge of the paper to the border.
const MARGIN: f64 = 10.0;
/// How far the pointer must move to drag a view, in pixels.
const THRESHOLD: f32 = 4.0;
/// How near a guide grid pulls it in, in pixels.
const REACH: f64 = 8.0;

#[derive(Debug, Clone)]
pub enum Message {
    ViewChanged(Transform),
    Picked(Option<usize>),
    /// A viewport was dragged by so many millimetres.
    Moved(usize, f64, f64),
    /// A view being dragged from the browser was let go at a place on it.
    Dropped(Point2),
    /// The pointer moved or clicked while drawing, and how far is near it.
    Drawing(Point2, f64),
    Drew(Point2, f64),
    /// Something drawn on the sheet itself was clicked, or dragged so far.
    PickedMark(ElementId, Picking),
    MovedMark(ElementId, f64, f64),
    /// What a box was drawn round.
    Boxed(Vec<ElementId>, Picking),
    /// The pointer moved or clicked while the lines of something are changed.
    Sketching(Pointer),
    Sketched(Pointer, Picking),
    /// Part of a note or a cloud was dragged, which makes it this.
    NoteTo(ElementId, crate::notes::Reshaped),
}

/// What is being drawn on a sheet.
#[derive(Default)]
pub struct Drafting {
    /// How it looks so far.
    pub preview: Option<Mark>,
    /// The place that the next one is drawn from.
    pub from: Option<Point2>,
    /// Whether it wants just where is pointed at, as it looks for lines itself.
    pub is_exact: bool,
}

/// What a sheet is shown with.
pub struct Shown<'a> {
    /// Whether something is being dragged that could go on it.
    pub catching: bool,
    pub selected: &'a BTreeSet<ElementId>,
    /// `None` unless something is being drawn.
    pub drafting: Option<Drafting>,
    /// What was copied, on its way to being put down.
    pub pasting: Option<&'a crate::pasting::Pasting>,
    /// What is being moved, turned or the like.
    /// What has its lines changed on it.
    pub sketch: Option<&'a paramaxis_tools::Sketch>,
    pub modifying: Option<(&'a Document, &'a paramaxis_tools::ModifyTool)>,
}

/// A sheet that has a tab.
pub struct SheetView {
    pub id: ElementId,
    /// Whether the sheet or anything on it may have changed.
    pub stale: bool,
    /// Whether the model itself may have, so that its drawings are out of date.
    pub outdated: bool,
    /// Where every view is on sheets, as drawings quote that.
    places: Vec<(Placed, String)>,
    size: (f64, f64),
    frame: Drawing,
    guide: Option<GuideGrid>,
    parts: Vec<(Viewport, Drawing)>,
    /// What is drawn on the sheet itself, how that looks, and where its lines end.
    marks: Vec<(ElementId, Mark)>,
    written: Drawing,
    ends: Vec<Point2>,
    pub selected: Option<usize>,
    view: Option<Transform>,
    /// How large it was when last drawn.
    pub seen: Cell<Size>,
    cache: canvas::Cache,
    /// A view being dragged, and how far in pixels. The paper is drawn apart
    /// from what takes the input, and shows its picture there meanwhile.
    lifted: Cell<Option<(usize, iced::Vector)>>,
}

impl SheetView {
    /// How some things that are drawn on it look.
    pub fn marks_of(&self, ids: &BTreeSet<ElementId>) -> impl Iterator<Item = (ElementId, &Mark)> {
        let marks = self.marks.iter().filter(|(id, _)| ids.contains(id));
        marks.map(|(id, mark)| (*id, mark))
    }

    pub fn new(id: ElementId) -> Self {
        Self {
            id,
            stale: true,
            outdated: true,
            places: vec![],
            size: PaperSize::A1.size(),
            frame: Drawing::default(),
            guide: None,
            parts: vec![],
            marks: vec![],
            written: Drawing::default(),
            ends: vec![],
            selected: None,
            view: None,
            seen: Cell::new(Size::new(800.0, 600.0)),
            cache: canvas::Cache::new(),
            lifted: Cell::new(None),
        }
    }

    pub fn refresh(&mut self, doc: &Document, model: &BuildingModel, scene: &Arc<Scene>) {
        let Ok(sheet) = doc.sheet(self.id) else {
            return;
        };
        let places = doc.places_on_sheets();
        self.outdated |= places != self.places;
        self.places = places;
        let old = std::mem::take(&mut self.parts);
        let parts = sheet.viewports.iter().map(|viewport| {
            // Moving a view on the sheet does not change the drawing of it.
            let same = |(v, _): &&(Viewport, Drawing)| {
                // These go by what else is on the sheet.
                let alone = match v.view {
                    Placed::Keynotes => false,
                    Placed::Schedule(id) => doc.schedule(id).is_ok_and(|s| !s.by_sheet),
                    _ => true,
                };
                alone
                    && (v.view, v.scale, v.part) == (viewport.view, viewport.scale, viewport.part)
                    && !self.outdated
            };
            let drawing = match old.iter().find(same) {
                Some((_, drawing)) => drawing.clone(),
                None => centred(
                    doc,
                    drawing::of(doc, model, scene, sheet, viewport),
                    viewport,
                    sheet.number_of(viewport.view),
                ),
            };
            (*viewport, drawing)
        });
        self.parts = parts.collect();
        let on = Side::Sheet(self.id);
        let marks = doc.written_on(on, 1.0, model).into_iter();
        self.marks = marks.map(|(id, a)| (id, Mark::new(doc, a))).collect();
        self.written = Drawing::default();
        for (_, mark) in &self.marks {
            self.written.layer = mark.layer();
            mark.add_to(&mut self.written, 1.0, INK);
        }
        let lines = doc.detail_lines_at(on).into_iter();
        self.ends = lines.flat_map(|(_, l)| [l.start, l.end]).collect();
        self.size = doc.sheet_size(sheet);
        self.frame = title_block(doc, sheet);
        self.guide = doc.guide_of(sheet);
        self.selected = self.selected.filter(|i| *i < self.parts.len());
        self.stale = false;
        self.outdated = false;
        self.cache.clear();
    }

    /// Draws it again in whatever colours are now in use.
    pub fn redraw(&self) {
        self.cache.clear();
    }

    /// How it is looked at, unless it shows everything by itself.
    pub fn looked_at(&self) -> Option<Transform> {
        self.view
    }

    pub fn set_view(&mut self, view: Option<Transform>) {
        self.view = view;
        self.cache.clear();
    }

    /// Everything written on its views.
    #[cfg(test)]
    pub fn words(&self) -> Vec<String> {
        let items = self.parts.iter().flat_map(|(_, part)| &part.items);
        let items = items.chain(&self.written.items);
        let words = items.filter_map(|item| match item {
            drawing::Item::Text { text, .. } => Some(text.clone()),
            _ => None,
        });
        words.collect()
    }

    /// The whole sheet as one drawing.
    fn whole(&self) -> Drawing {
        let mut whole = self.frame.clone();
        for (viewport, part) in &self.parts {
            let mut part = part.clone();
            part.shift(viewport.at.x, viewport.at.y);
            whole.append(part);
        }
        whole.append(self.written.clone());
        whole
    }

    pub fn transform(&self, size: Size) -> Transform {
        self.seen.set(size);
        self.view.unwrap_or_else(|| {
            let (w, h) = self.size;
            Transform::fit(&[p(-5.0, -5.0), p(w + 5.0, h + 5.0)], size)
        })
    }

    /// What a sketch on it snaps to: places, and lines of its guide grid.
    pub fn guides(&self) -> (&[Point2], Vec<Line2>) {
        let lines = self.guide.iter().flat_map(|g| {
            let up = g
                .across()
                .map(|x| Line2::new(p(x, g.low.y), p(x, g.high.y)));
            let across = g.up().map(|y| Line2::new(p(g.low.x, y), p(g.high.x, y)));
            up.chain(across).collect::<Vec<_>>()
        });
        (&self.ends, lines.collect())
    }

    /// What is drawn on the sheet itself at a place, the last one first.
    fn mark_at(&self, at: Point2, reach: f64) -> Option<ElementId> {
        let mut marks = self.marks.iter().rev();
        let found = marks.find(|(_, mark)| mark.is_at(at, crate::plan::PAPER_TEXT, reach));
        found.map(|(id, _)| *id)
    }

    /// What is drawn on the sheet itself inside a box, or also what it touches
    /// if it was drawn leftwards.
    fn caught(&self, from: Point, to: Point, size: Size) -> Vec<ElementId> {
        let view = self.transform(size);
        let (a, b) = (view.to_model(from, size), view.to_model(to, size));
        let low = p(a.x.min(b.x), a.y.min(b.y));
        let high = p(a.x.max(b.x), a.y.max(b.y));
        let is_in = |mark: &Mark| {
            let seen = crate::elevation::mark_box(mark);
            seen.is_some_and(|s| crate::elevation::is_within(&s, [low, high], to.x < from.x))
        };
        let marks = self.marks.iter().filter(|(_, mark)| is_in(mark));
        marks.map(|(id, _)| *id).collect()
    }

    /// Where a point goes when it is drawn near a place: to the end of a line,
    /// or else level with the last point or on the guide grid.
    fn drawn_at(&self, at: Point2, drafting: &Drafting, reach: f64) -> Point2 {
        match drafting.is_exact {
            true => at,
            false => self.snapped(at, drafting.from, reach),
        }
    }

    /// What can be drawn along near a place. Lines that are drawn on the sheet
    /// can follow each other.
    pub fn pickable(&self, doc: &Document, at: Point2, reach: f64) -> Vec<(usize, Line2)> {
        let drawn = doc.detail_lines_at(Side::Sheet(self.id));
        let drawn = drawn.into_iter().map(|(_, line)| (0, line));
        let shown = self.lines_in(&[&self.frame], at, reach).into_iter();
        drawn.chain(shown.map(|line| (1, line))).collect()
    }

    /// Straight lines near a place: in what is drawn on the sheet and on its
    /// views, in its title block, and of its guide grid.
    pub fn lines_near(&self, at: Point2, reach: f64) -> Vec<Line2> {
        self.lines_in(&[&self.written, &self.frame], at, reach)
    }

    /// Those of its guide grid, its views and some other drawings.
    fn lines_in(&self, others: &[&Drawing], at: Point2, reach: f64) -> Vec<Line2> {
        let mut found = self.guides().1;
        let mut look = |drawing: &Drawing, by: Point2| {
            let on = p(at.x - by.x, at.y - by.y);
            for item in &drawing.items {
                let Item::Line { points, closed, .. } = item else {
                    continue;
                };
                let last = points.last().filter(|_| *closed).into_iter();
                let around = last
                    .chain(points)
                    .zip(points.iter().skip(usize::from(!closed)));
                for (a, b) in around {
                    let line = Line2::new(*a, *b);
                    let near = line.nearest(on);
                    if (near.x - on.x).hypot(near.y - on.y) <= reach {
                        let [a, b] = [a, b].map(|q| p(q.x + by.x, q.y + by.y));
                        found.push(Line2::new(a, b));
                    }
                }
            }
        };
        for drawing in others {
            look(drawing, p(0.0, 0.0));
        }
        for (viewport, part) in &self.parts {
            look(part, viewport.at);
        }
        found
    }

    fn snapped(&self, at: Point2, from: Option<Point2>, reach: f64) -> Point2 {
        let gap = |q: &&Point2| (q.x - at.x).hypot(q.y - at.y);
        let end = self.ends.iter().min_by(|a, b| gap(a).total_cmp(&gap(b)));
        if let Some(end) = end.filter(|q| gap(q) <= reach) {
            return *end;
        }
        let onto = |v: f64, last: Option<f64>, lines: Vec<f64>| {
            let near = last.into_iter().chain(lines);
            let near = near.filter(|l| (l - v).abs() <= reach);
            near.min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
                .unwrap_or(v)
        };
        let guide = self.guide.as_ref();
        p(
            onto(
                at.x,
                from.map(|q| q.x),
                guide.map_or(vec![], |g| g.across().collect()),
            ),
            onto(
                at.y,
                from.map(|q| q.y),
                guide.map_or(vec![], |g| g.up().collect()),
            ),
        )
    }

    /// How far a viewport goes when dragged so many millimetres: on to the
    /// guide grid, if a line of it is within reach of one of its own.
    pub fn carried(&self, i: usize, by: (f64, f64), reach: f64) -> (f64, f64) {
        let (Some(guide), Some((viewport, part))) = (&self.guide, self.parts.get(i)) else {
            return by;
        };
        let settle = |marks: &[f64], lines: Vec<f64>, at: f64| {
            let offs = marks
                .iter()
                .flat_map(|m| lines.iter().map(move |line| line - (m + at)));
            let nearest = offs.min_by(|a, b| a.abs().total_cmp(&b.abs()));
            nearest.filter(|off| off.abs() <= reach).unwrap_or(0.0)
        };
        let [across, up] = &part.marks;
        let x = settle(across, guide.across().collect(), viewport.at.x + by.0);
        let y = settle(up, guide.up().collect(), viewport.at.y + by.1);
        (by.0 + x, by.1 + y)
    }

    /// Corners of a viewport on the sheet.
    fn corners(&self, i: usize) -> Option<(Point2, Point2)> {
        let (viewport, drawing) = self.parts.get(i)?;
        let (a, b) = drawing.bounds()?;
        let at = viewport.at;
        Some((p(at.x + a.x, at.y + a.y), p(at.x + b.x, at.y + b.y)))
    }

    pub fn view<'a>(&'a self, shown: Shown<'a>) -> Element<'a, Message> {
        // What is in one canvas has its pictures over its lines.
        iced::widget::stack![
            canvas::Canvas::new(Under(self)).width(Fill).height(Fill),
            canvas::Canvas::new(Paper(self, shown))
                .width(Fill)
                .height(Fill),
        ]
        .into()
    }
}

/// Moves a drawing to have its middle at zero, with its title underneath.
fn centred(
    doc: &Document,
    mut drawing: Drawing,
    viewport: &Viewport,
    number: Option<String>,
) -> Drawing {
    let Some((a, b)) = drawing.bounds() else {
        drawing.text(p(0.0, 0.0), TEXT, "(nothing to show)", INK, Align::Centre);
        return drawing;
    };
    // Whatever has nothing better is lined up by its edges.
    for (marks, edges) in drawing.marks.iter_mut().zip([[a.x, b.x], [a.y, b.y]]) {
        if marks.is_empty() {
            marks.extend(edges);
        }
    }
    if viewport.part.is_some() {
        drawing.shift(-a.x, -b.y);
        return drawing;
    }
    drawing.shift(-(a.x + b.x) / 2.0, -(a.y + b.y) / 2.0);
    let (left, bottom) = ((a.x - b.x) / 2.0, (a.y - b.y) / 2.0 - 8.0);
    if let Placed::Schedule(_) = viewport.view {
        return drawing;
    }
    let (name, scale) = drawing::title(doc, viewport);
    let shown = match scale {
        Some(scale) => format!("{name}    1 : {scale}"),
        None => name,
    };
    let mut left = left;
    if let Some(number) = number {
        // In a ring before its name, wide enough for what is in it.
        let radius = (drawing::width_of(&number, TEXT * 1.4) / 2.0 + 1.5).max(4.0);
        let middle = p(left + radius, bottom - radius + 4.0);
        drawing.circle(middle, radius, MEDIUM, INK);
        drawing.text(middle, TEXT * 1.4, &number, INK, Align::Centre);
        left += radius * 2.0 + 2.0;
    }
    let width = drawing::width_of(&shown, TEXT * 1.4);
    drawing.text(p(left, bottom), TEXT * 1.4, &shown, INK, Align::Left);
    let under = bottom - 3.5;
    drawing.line(vec![p(left, under), p(left + width, under)], MEDIUM, INK);
    drawing
}

/// Puts a schedule that is on a sheet there in so many parts, side by side from
/// where it is. Returns which of its views is the first of them.
pub fn split(
    doc: &Document,
    model: &BuildingModel,
    scene: &Arc<Scene>,
    sheet: &mut Sheet,
    (which, of): (usize, u8),
) -> Option<usize> {
    /// From one to the next, on paper.
    const APART: f64 = 8.0;
    let was = *sheet.viewports.get(which)?;
    let extent = |sheet: &Sheet, v: &Viewport| drawing::of(doc, model, scene, sheet, v).bounds();
    // Where its top left corner is, or that of the first of those it is in.
    let others = |v: &Viewport| v.view == was.view && v.part.is_some();
    let corner = match was.part {
        None => {
            let (a, b) = extent(sheet, &was)?;
            p(was.at.x - (b.x - a.x) / 2.0, was.at.y + (b.y - a.y) / 2.0)
        }
        Some(_) => {
            let parts = sheet.viewports.iter().filter(|v| others(v));
            parts.min_by(|a, b| a.at.x.total_cmp(&b.at.x))?.at
        }
    };
    let before = sheet.viewports[..which].iter();
    let at = before.filter(|v| !others(v)).count();
    let mut i = 0..;
    sheet
        .viewports
        .retain(|v| i.next() != Some(which) && !others(v));
    let mut left = corner.x;
    for nth in 1..=of {
        let part = (of > 1).then_some(SchedulePart { nth, of });
        let mut made = Viewport {
            at: p(left, corner.y),
            part,
            ..was
        };
        let (a, b) = extent(sheet, &made)?;
        if part.is_none() {
            made.at = p(corner.x + (b.x - a.x) / 2.0, corner.y - (b.y - a.y) / 2.0);
        }
        left += b.x - a.x + APART;
        sheet.viewports.insert(at + usize::from(nth) - 1, made);
    }
    Some(at)
}

/// The scale of what is on a sheet, if it is all the same.
fn scale_of(doc: &Document, sheet: &Sheet) -> String {
    let views = sheet.viewports.iter();
    let mut scales: Vec<u32> = views.filter_map(|v| drawing::title(doc, v).1).collect();
    scales.sort_unstable();
    scales.dedup();
    match scales[..] {
        [] => String::new(),
        [scale] => format!("1 : {scale}"),
        _ => "As shown".into(),
    }
}

/// Words that a title block can have in it, and what they stand for. The
/// project's own parameters of sheets come last, by name.
fn fields(doc: &Document, sheet: &Sheet, project: &ProjectInfo) -> Vec<(String, String)> {
    let last = doc.sheet_revisions(sheet).pop().unwrap_or_default();
    let own = doc.parameters_for(Category::Sheets).into_iter().map(|id| {
        let value = sheet.values.get(&ParameterId::User(id));
        let says = value.map(|v| doc.in_words(v)).unwrap_or_default();
        (format!("{{{}}}", doc.name(id).unwrap_or_default()), says)
    });
    let usual = [
        ("{number}", sheet.number.clone()),
        ("{name}", sheet.name.clone()),
        ("{date}", sheet.date.clone()),
        ("{drawn}", sheet.drawn_by.clone()),
        ("{checked}", sheet.checked_by.clone()),
        ("{scale}", scale_of(doc, sheet)),
        ("{revision}", last.number),
        ("{reason}", last.description),
        ("{revised}", last.date),
        ("{project}", project.name.clone()),
        ("{project number}", project.number.clone()),
        ("{client}", project.client.clone()),
        ("{address}", project.address.clone()),
        ("{status}", project.status.clone()),
    ];
    let usual = usual.into_iter().map(|(word, says)| (word.into(), says));
    usual.chain(own).collect()
}

/// What a word such as `{revision 2}` or `{reason 2}` stands for, which is the
/// one before the latest. Nothing, if there have not been so many.
fn earlier<'a>(word: &str, revisions: &'a [SheetRevision]) -> Option<&'a str> {
    let word = word.trim_matches(['{', '}']).to_ascii_lowercase();
    let (kind, back) = word.split_once(' ')?;
    let back: usize = back.trim().parse().ok().filter(|n| *n > 0)?;
    let pair = revisions.len().checked_sub(back).map(|i| &revisions[i]);
    match kind {
        "revision" => Some(pair.map_or("", |r| &r.number)),
        "reason" => Some(pair.map_or("", |r| &r.description)),
        "revised" => Some(pair.map_or("", |r| &r.date)),
        _ => None,
    }
}

/// Puts what words in braces stand for in place of them, whatever their case.
/// What is put in is not looked through again.
fn fill_in(text: &str, fields: &[(String, String)], revisions: &[SheetRevision]) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(start) = rest.find('{') {
        out += &rest[..start];
        rest = &rest[start..];
        let end = rest.find('}').map_or(rest.len(), |i| i + 1);
        let (word, after) = rest.split_at(end);
        let known = fields
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(word));
        out += match (known, earlier(word, revisions)) {
            (Some((_, says)), _) => says,
            (None, Some(says)) => says,
            (None, None) => word,
        };
        rest = after;
    }
    out + rest
}

/// A title block from a CAD file. If it would not fit where its file has it, it
/// goes in the middle of the sheet.
fn own_block(
    doc: &Document,
    sheet: &Sheet,
    project: &ProjectInfo,
    block: &paramaxis_core::ImportedDrawing,
) -> Drawing {
    let mut drawing = Drawing::on(Category::TitleBlocks.name());
    let ink = |c: paramaxis_core::Color| iced::Color::from_rgb8(c.r, c.g, c.b);
    for fill in &block.fills {
        drawing.fill(fill.loops.clone(), ink(fill.color));
    }
    for (picture, [low, high]) in block.pictures.iter().filter_map(pictures::placed) {
        drawing.push(Item::Picture {
            low,
            high,
            within: [low, high],
            over: true,
            picture,
        });
    }
    for path in &block.paths {
        let mut points = vec![path.points[0]];
        let parts = path.lines().flat_map(|l| l.points().into_iter().skip(1));
        points.extend(parts);
        drawing.line(points, path.width.unwrap_or(MEDIUM), ink(path.color));
    }
    let lines = block.border().map(|[a, b]| (a, b));
    let fields = fields(doc, sheet, project);
    let revisions = doc.sheet_revisions(sheet);
    for text in &block.texts {
        // From its baseline to the middle of its height.
        let (sin, cos) = text.angle.sin_cos();
        let says = fill_in(&text.text, &fields, &revisions);
        let mut height = text.height;
        if says != text.text {
            // Long names are written smaller rather than run over the next line.
            let wide = drawing::width_of(&says, height);
            let room = room_for(text, block, wide);
            height *= (room / wide.max(1e-6)).clamp(LEAST_FIT, 1.0);
        }
        let up = text.height / 2.0;
        drawing.push(Item::Text {
            at: p(text.at.x - sin * up, text.at.y + cos * up),
            angle: text.angle,
            height,
            text: says,
            color: ink(text.color),
            align: Align::Left,
            look: Default::default(),
        });
    }
    let (w, h) = doc.sheet_size(sheet);
    if let Some((a, b)) = lines.or(drawing.bounds()) {
        let fits = a.x >= -1.0 && a.y >= -1.0 && b.x <= w + 1.0 && b.y <= h + 1.0;
        if !fits {
            drawing.shift((w - a.x - b.x) / 2.0, (h - a.y - b.y) / 2.0);
        }
    }
    drawing
}

/// How small writing that fills in a title block can get, as part of what it was.
/// A line nearer than that leaves is not the edge of its box.
const LEAST_FIT: f64 = 0.35;

/// How far writing so wide can go before it meets a line of its title block, or
/// other writing on the same line.
fn room_for(
    text: &paramaxis_core::ImportedText,
    block: &paramaxis_core::ImportedDrawing,
    wide: f64,
) -> f64 {
    let (sin, cos) = text.angle.sin_cos();
    // Along the writing, and up from its baseline.
    let seen = |q: Point2| {
        let (x, y) = (q.x - text.at.x, q.y - text.at.y);
        (x * cos + y * sin, y * cos - x * sin)
    };
    let middle = text.height / 2.0;
    let least = wide * LEAST_FIT;
    let lines = block.paths.iter().flat_map(|p| p.lines());
    let lines = lines.flat_map(|l| {
        let points = l.points();
        let pairs: Vec<_> = points.windows(2).map(|w| [w[0], w[1]]).collect();
        pairs
    });
    let met = lines.filter_map(|ends| {
        let [(x0, y0), (x1, y1)] = ends.map(seen);
        let crosses = (y0 > middle) != (y1 > middle);
        crosses.then_some(x0 + (x1 - x0) * (middle - y0) / (y1 - y0))
    });
    let others = block.texts.iter().filter(|t| !std::ptr::eq(*t, text));
    let others = others.map(|t| seen(t.at));
    let others = others.filter(|(_, y)| y.abs() < middle).map(|(x, _)| x);
    let gap = (text.height * 0.4).min(1.0);
    let met = met.chain(others).map(|x| x - gap);
    met.filter(|x| *x > least).fold(f64::INFINITY, f64::min)
}

/// The border, and what it says in the corner.
fn title_block(doc: &Document, sheet: &Sheet) -> Drawing {
    let project = doc.project();
    if let Some(block) = doc.title_block_of(sheet) {
        return own_block(doc, sheet, &project, &block);
    }
    let mut drawing = Drawing::on(Category::TitleBlocks.name());
    let (w, h) = doc.sheet_size(sheet);
    let rectangle =
        |x0: f64, y0: f64, x1: f64, y1: f64| vec![p(x0, y0), p(x1, y0), p(x1, y1), p(x0, y1)];
    drawing.outline(
        rectangle(MARGIN, MARGIN, w - MARGIN, h - MARGIN),
        THICK,
        INK,
    );
    let (right, bottom) = (w - MARGIN, MARGIN);
    let (left, top) = (right - 170.0, bottom + 50.0);
    drawing.fill(vec![rectangle(left, bottom, right, top)], SHEET);
    drawing.outline(rectangle(left, bottom, right, top), THICK, INK);

    // Revisions stack up over the block, the latest nearest to it.
    let revisions = doc.sheet_revisions(sheet);
    for (i, revision) in revisions.iter().rev().enumerate() {
        let low = top + 6.0 * i as f64;
        drawing.fill(vec![rectangle(left, low, right, low + 6.0)], SHEET);
        drawing.outline(rectangle(left, low, right, low + 6.0), THIN, INK);
        drawing.text(
            p(left + 1.5, low + 3.0),
            TEXT,
            &revision.number,
            INK,
            Align::Left,
        );
        let dated = !revision.date.is_empty();
        let across = if dated { 44.0 } else { 22.0 };
        drawing.text(
            p(left + 22.0, low + 3.0),
            TEXT,
            &revision.date,
            INK,
            Align::Left,
        );
        let says = &revision.description;
        let room = right - left - across - 1.5;
        let fit = room / drawing::width_of(says, 1.0).max(1e-6);
        let at = p(left + across, low + 3.0);
        drawing.text(at, TEXT.min(fit), says, INK, Align::Left);
    }
    let scale = scale_of(doc, sheet);
    let mut cell = |x0: f64, y0: f64, x1: f64, y1: f64, label: &str, value: &str, height: f64| {
        drawing.outline(rectangle(x0, y0, x1, y1), THIN, INK);
        drawing.text(p(x0 + 1.5, y1 - 2.2), 1.6, label, INK, Align::Left);
        // Long names are written smaller rather than run over the edge.
        let room = x1 - x0 - 3.0;
        let fit = room / drawing::width_of(value, 1.0).max(1e-6);
        let at = p(x0 + 1.5, (y0 + y1) / 2.0 - 1.2);
        drawing.text(at, height.min(fit), value, INK, Align::Left);
    };
    let wide = left + 120.0;
    cell(left, top - 14.0, right, top, "Project", &project.name, 4.0);
    let client = match (&project.client[..], &project.address[..]) {
        ("", address) => address.to_string(),
        (client, "") => client.to_string(),
        (client, address) => format!("{client}, {address}"),
    };
    cell(left, top - 24.0, right, top - 14.0, "Client", &client, TEXT);
    cell(
        left,
        top - 38.0,
        wide,
        top - 24.0,
        "Drawing",
        &sheet.name,
        4.0,
    );
    cell(
        wide,
        top - 38.0,
        right,
        top - 24.0,
        "Number",
        &sheet.number,
        5.0,
    );
    let fields = [
        ("Scale", &scale),
        ("Date", &sheet.date),
        ("Drawn", &sheet.drawn_by),
        ("Checked", &sheet.checked_by),
        ("Status", &project.status),
        ("Project no.", &project.number),
    ];
    let step = (right - left) / fields.len() as f64;
    for (i, (label, value)) in fields.into_iter().enumerate() {
        let x = left + step * i as f64;
        cell(x, bottom, x + step, top - 38.0, label, value, TEXT);
    }
    drawing
}

/// Draws a picture between its lowest and highest corners.
fn draw_picture(frame: &mut Frame, picture: &Picture, [low, high]: [Point; 2]) {
    let size = Size::new(high.x - low.x, low.y - high.y);
    let dark = picture.dark.as_ref().filter(|_| crate::plan::is_dark());
    let within = Rectangle::new(Point::new(low.x, high.y), size);
    frame.draw_image(within, dark.unwrap_or(&picture.handle));
}

fn draw(frame: &mut Frame, drawing: &Drawing, view: Transform, (dx, dy): (f64, f64)) {
    let size = frame.size();
    let screen = |q: &Point2| view.to_screen(p(q.x + dx, q.y + dy), size);
    let zoom = 1.0 / view.scale();
    let follow = |points: &[Point2], closed: bool| {
        Path::new(|path| {
            let mut points = points.iter().map(screen);
            if let Some(first) = points.next() {
                path.move_to(first);
                points.for_each(|p| path.line_to(p));
            }
            if closed {
                path.close();
            }
        })
    };
    for item in &drawing.items {
        match item {
            Item::Picture {
                low,
                high,
                over: true,
                picture,
                ..
            } => draw_picture(frame, picture, [screen(low), screen(high)]),
            // On the paper, under all of this.
            Item::Picture { .. } => {}
            Item::Line {
                points,
                closed,
                width,
                color,
                pattern,
            } => {
                let mut line = pen(tone(*color), ((width * zoom) as f32).max(0.5));
                let dashes = pattern.paper.iter();
                let dashes: Vec<_> = dashes.map(|d| (d * zoom as f32).max(0.5)).collect();
                line.line_dash = canvas::LineDash {
                    segments: &dashes,
                    offset: 0,
                };
                frame.stroke(&follow(points, *closed), line);
            }
            // Closer than this they would only be grey.
            Item::Hatch { spacing, .. } if spacing * zoom < 2.5 => {}
            Item::Hatch { lines, .. } => {
                let path = Path::new(|path| {
                    for [a, b] in lines {
                        path.move_to(screen(a));
                        path.line_to(screen(b));
                    }
                });
                let width = ((HAIR * zoom) as f32).max(0.5);
                frame.stroke(&path, pen(tone(crate::plan::HATCH), width));
            }
            Item::Fill { loops, color } => {
                let path = Path::new(|path| {
                    for points in loops {
                        let mut points = points.iter().map(screen);
                        if let Some(first) = points.next() {
                            path.move_to(first);
                            points.for_each(|p| path.line_to(p));
                            path.close();
                        }
                    }
                });
                let fill = canvas::Fill {
                    rule: canvas::fill::Rule::EvenOdd,
                    ..tone(*color).into()
                };
                frame.fill(&path, fill);
            }
            Item::Text {
                at,
                angle,
                height,
                text,
                color,
                align,
                look,
            } => {
                let height = (height * zoom) as f32;
                // Too small to read.
                if height < 1.5 {
                    continue;
                }
                frame.with_save(|frame| {
                    frame.translate(screen(at) - Point::ORIGIN);
                    if *angle != 0.0 {
                        frame.rotate(-*angle as f32);
                    }
                    frame.fill_text(Text {
                        content: text.clone(),
                        position: Point::ORIGIN,
                        color: tone(*color),
                        size: (height / crate::pdf::CAPITALS as f32).into(),
                        align_x: match align {
                            Align::Left => iced::widget::text::Alignment::Left,
                            Align::Centre => iced::widget::text::Alignment::Center,
                            Align::Right => iced::widget::text::Alignment::Right,
                        },
                        align_y: alignment::Vertical::Center,
                        font: crate::notes::font(*look),
                        ..Text::default()
                    });
                });
            }
        }
    }
}

/// The paper itself and the pictures on it.
struct Under<'a>(&'a SheetView);

impl canvas::Program<Message> for Under<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let (sheet, size) = (self.0, bounds.size());
        let view = sheet.transform(size);
        let mut frame = Frame::new(renderer, size);
        let behind = theme.extended_palette().background.weak.color;
        frame.fill_rectangle(Point::ORIGIN, size, behind);
        let (w, h) = sheet.size;
        let corner = view.to_screen(p(0.0, h), size);
        let paper = Size::new((w / view.scale()) as f32, (h / view.scale()) as f32);
        frame.fill_rectangle(corner, paper, tone(SHEET));
        for (i, (viewport, part)) in sheet.parts.iter().enumerate() {
            let lifted = sheet.lifted.get().filter(|(held, _)| *held == i);
            let by = lifted.map_or(iced::Vector::ZERO, |(_, by)| by);
            for item in &part.items {
                let Item::Picture {
                    low,
                    high,
                    over: false,
                    picture,
                    ..
                } = item
                else {
                    continue;
                };
                let screen = |q: Point2| {
                    let on = p(q.x + viewport.at.x, q.y + viewport.at.y);
                    view.to_screen(on, size) + by
                };
                draw_picture(&mut frame, picture, [screen(*low), screen(*high)]);
            }
        }
        vec![frame.into_geometry()]
    }
}

struct Paper<'a>(&'a SheetView, Shown<'a>);

#[derive(Default)]
struct State {
    pan: Option<(mouse::Button, Point)>,
    /// A viewport being dragged: where the pointer started and is, and whether
    /// it has gone far enough to mean it.
    drag: Option<(usize, Point, Point, bool)>,
    /// The same of something drawn on the sheet itself.
    held: Option<(ElementId, Point, Point, bool)>,
    note: Option<notes::Held>,
    /// Where a box was begun.
    press: Option<Point>,
    modifiers: keyboard::Modifiers,
}

fn sketching(state: &State, at: Point2, reach: f64) -> Pointer {
    Pointer {
        at,
        reach,
        orthogonal: state.modifiers.shift(),
    }
}

/// How far a viewport goes on the sheet when the pointer goes so far.
fn dragged(sheet: &SheetView, i: usize, by: iced::Vector, view: Transform) -> (f64, f64) {
    let scale = view.scale();
    let by = (f64::from(by.x) * scale, f64::from(-by.y) * scale);
    sheet.carried(i, by, REACH * scale)
}

impl State {
    /// How far the viewport being dragged has gone, in pixels.
    fn moved(&self, i: usize, sheet: &SheetView, view: Transform) -> iced::Vector {
        match self.drag {
            Some((held, from, to, true)) if held == i => {
                let (x, y) = dragged(sheet, i, to - from, view);
                let scale = view.scale();
                iced::Vector::new((x / scale) as f32, (-y / scale) as f32)
            }
            _ => iced::Vector::ZERO,
        }
    }
}

impl canvas::Program<Message> for Paper<'_> {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let view = self.0.transform(size);
        let publish = |message| Some(canvas::Action::publish(message));
        let reach = REACH * view.scale();
        match *event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = modifiers;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_in(bounds)?;
                let on = view.to_model(at, size);
                if self.1.sketch.is_some() {
                    let pointer = sketching(state, on, reach);
                    let choice = Picking::from(state.modifiers);
                    return publish(Message::Sketched(pointer, choice))
                        .map(canvas::Action::and_capture);
                }
                if let Some(drafting) = &self.1.drafting {
                    let on = self.0.drawn_at(on, drafting, reach);
                    return publish(Message::Drew(on, reach)).map(canvas::Action::and_capture);
                }
                if let Some((_, shape)) = notes::chosen(&self.0.marks, self.1.selected)
                    && let Some(held) = notes::held_at(shape, 1.0, (view, size), at)
                {
                    state.note = Some(held);
                    return Some(canvas::Action::capture());
                }
                if let Some(mark) = self.0.mark_at(on, reach / 2.0) {
                    state.held = Some((mark, at, at, false));
                    let choice = Picking::from(state.modifiers);
                    // Dragging one of several takes them all.
                    if choice == Picking::Replace && self.1.selected.contains(&mark) {
                        return Some(canvas::Action::capture());
                    }
                    return publish(Message::PickedMark(mark, choice))
                        .map(canvas::Action::and_capture);
                }
                let choice = Picking::from(state.modifiers);
                if choice != Picking::Replace {
                    // Over a view too, which would otherwise be dragged.
                    state.press = Some(at);
                    return Some(canvas::Action::capture());
                }
                let under = (0..self.0.parts.len()).rev().find(|i| {
                    let corners = self.0.corners(*i);
                    corners.is_some_and(|(a, b)| {
                        a.x <= on.x && on.x <= b.x && a.y <= on.y && on.y <= b.y
                    })
                });
                state.drag = under.map(|i| (i, at, at, false));
                state.press = under.is_none().then_some(at);
                publish(Message::Picked(under)).map(canvas::Action::and_capture)
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                cursor.position_in(bounds)?;
                state.pan = Some((button, cursor.position()?));
                Some(canvas::Action::capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                if state.pan.is_some_and(|(held, _)| held == button) {
                    state.pan = None;
                    return Some(canvas::Action::capture());
                }
                if self.1.catching
                    && button == mouse::Button::Left
                    && let Some(at) = cursor.position_in(bounds)
                {
                    return publish(Message::Dropped(view.to_model(at, size)));
                }
                if let Some(start) = state.press.take() {
                    let end = cursor.position_from(bounds.position())?;
                    if start.distance(end) < crate::plan::BOX_THRESHOLD {
                        return Some(canvas::Action::request_redraw());
                    }
                    let caught = self.0.caught(start, end, size);
                    return publish(Message::Boxed(caught, Picking::from(state.modifiers)));
                }
                if let Some(held) = state.note.take() {
                    let (id, shape) = notes::chosen(&self.0.marks, self.1.selected)?;
                    return match held.done(shape, 1.0) {
                        Some(note) => publish(Message::NoteTo(id, note)),
                        None => Some(canvas::Action::request_redraw()),
                    };
                }
                if let Some((mark, from, to, moved)) = state.held.take() {
                    let by = to - from;
                    let (x, y) = (f64::from(by.x), f64::from(-by.y));
                    let scale = view.scale();
                    return match moved {
                        true => publish(Message::MovedMark(mark, x * scale, y * scale)),
                        false => None,
                    };
                }
                let (i, from, to, moved) = state.drag.take()?;
                self.0.lifted.set(None);
                let (x, y) = dragged(self.0, i, to - from, view);
                moved.then(|| publish(Message::Moved(i, x, y))).flatten()
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some((_, last)) = &mut state.pan {
                    let moved = position - *last;
                    *last = position;
                    return publish(Message::ViewChanged(view.panned(moved)));
                }
                if self.1.sketch.is_some() {
                    let on = view.to_model(cursor.position_in(bounds)?, size);
                    return publish(Message::Sketching(sketching(state, on, reach)));
                }
                if let Some(drafting) = &self.1.drafting {
                    let on = view.to_model(cursor.position_in(bounds)?, size);
                    let on = self.0.drawn_at(on, drafting, reach);
                    return publish(Message::Drawing(on, reach));
                }
                if state.press.is_some() {
                    return Some(canvas::Action::request_redraw());
                }
                if let Some(held) = &mut state.note {
                    let at = cursor.position_from(bounds.position())?;
                    held.drag(at, view.to_model(at, size));
                    return Some(canvas::Action::request_redraw());
                }
                if let Some((_, from, to, moved)) = &mut state.held {
                    *to = cursor.position_from(bounds.position())?;
                    *moved |= from.distance(*to) > THRESHOLD;
                    return Some(canvas::Action::request_redraw());
                }
                let (i, from, to, moved) = state.drag.as_mut()?;
                *to = cursor.position_from(bounds.position())?;
                *moved |= from.distance(*to) > THRESHOLD;
                let i = *i;
                self.0.lifted.set(None);
                if *moved {
                    let by = state.moved(i, self.0, view);
                    self.0.lifted.set(Some((i, by)));
                }
                Some(canvas::Action::request_redraw())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let view = view.scrolled(delta, cursor.position_in(bounds)?, size);
                publish(Message::ViewChanged(view)).map(canvas::Action::and_capture)
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let view = self.0.transform(size);
        let sheet = self.0;
        let dragging = state.drag.filter(|(.., moved)| *moved).map(|(i, ..)| i);
        let paint = |frame: &mut Frame| {
            if let Some(guide) = &sheet.guide {
                let (low, high) = (guide.low, guide.high);
                let path = Path::new(|path| {
                    let mut line = |a: Point2, b: Point2| {
                        path.move_to(view.to_screen(a, size));
                        path.line_to(view.to_screen(b, size));
                    };
                    guide.across().for_each(|x| line(p(x, low.y), p(x, high.y)));
                    guide.up().for_each(|y| line(p(low.x, y), p(high.x, y)));
                });
                frame.stroke(&path, pen(ACCENT.scale_alpha(0.35), 1.0));
            }
            draw(frame, &sheet.frame, view, (0.0, 0.0));
            for (i, (viewport, part)) in sheet.parts.iter().enumerate() {
                if dragging != Some(i) {
                    draw(frame, part, view, (viewport.at.x, viewport.at.y));
                }
            }
            draw(frame, &sheet.written, view, (0.0, 0.0));
        };
        let still = if dragging.is_some() {
            let mut frame = Frame::new(renderer, size);
            paint(&mut frame);
            frame.into_geometry()
        } else {
            sheet.cache.draw(renderer, size, paint)
        };
        let mut overlay = Frame::new(renderer, size);
        if let Some(i) = sheet.selected
            && let Some((a, b)) = sheet.corners(i)
        {
            let by = state.moved(i, sheet, view);
            let corner = view.to_screen(p(a.x, b.y), size) + by;
            let other = view.to_screen(p(b.x, a.y), size) + by;
            if let Some((viewport, part)) = sheet.parts.get(i)
                && dragging == Some(i)
            {
                let mm = (
                    f64::from(by.x) * view.scale(),
                    f64::from(-by.y) * view.scale(),
                );
                let at = (viewport.at.x + mm.0, viewport.at.y + mm.1);
                draw(&mut overlay, part, view, at);
            }
            let frame = Path::rectangle(
                corner - iced::Vector::new(4.0, 4.0),
                Size::new(other.x - corner.x + 8.0, other.y - corner.y + 8.0),
            );
            overlay.stroke(&frame, pen(ACCENT, 1.5));
        }
        let by = state.held.filter(|(.., moved)| *moved);
        let by = by.map_or(iced::Vector::ZERO, |(_, from, to, _)| to - from);
        for (id, mark) in &sheet.marks {
            if self.1.selected.contains(id) {
                mark.draw(&mut overlay, view.panned(by), 1, ACCENT);
            }
        }
        let is_still = self.1.drafting.is_none() && by == iced::Vector::ZERO;
        let note = notes::chosen(&sheet.marks, self.1.selected).filter(|_| is_still);
        if let Some((_, shape)) = note {
            notes::draw_holds(&mut overlay, shape, 1, view, state.note.as_ref());
        }
        if let Some(preview) = self.1.drafting.as_ref().and_then(|d| d.preview.as_ref()) {
            preview.draw(&mut overlay, view, 1, ACCENT);
        }
        if let Some(pasting) = self.1.pasting {
            let on = PasteOn::Side(Side::Sheet(sheet.id));
            pasting.draw(&mut overlay, view, on, 1);
        }
        if let Some(sketch) = self.1.sketch {
            crate::plan::draw_sketch(&mut overlay, sketch, view);
        }
        if let Some((doc, tool)) = self.1.modifying {
            let on = Some(Side::Sheet(sheet.id));
            crate::plan::draw_modify_on(&mut overlay, tool, on, (doc, view, 1));
        }
        if let (Some(start), Some(end)) = (state.press, cursor.position_from(bounds.position()))
            && start.distance(end) >= crate::plan::BOX_THRESHOLD
        {
            crate::plan::draw_box(&mut overlay, start, end);
        }
        vec![still, overlay.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &State,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let dragging = state.drag.is_some_and(|(.., moved)| moved);
        if state.pan.is_some() || dragging || state.held.is_some_and(|(.., moved)| moved) {
            mouse::Interaction::Grabbing
        } else if self.1.drafting.is_some() || self.1.sketch.is_some() {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}

// ---- Settings ----

/// A field that is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    Number,
    Name,
    Date,
    Drawn,
    Checked,
    Revisions,
    Project,
    ProjectNumber,
    Client,
    Address,
    Status,
    Keynotes,
    /// About the guide grid of the sheet.
    Guide(GuidePart),
    /// The number on it of one of its views, by where that is in the list.
    ViewNumber(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GuidePart {
    Name,
    Spacing,
    Left,
    Bottom,
    Width,
    Height,
}

impl GuidePart {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Name, "Guide Name"),
        (Self::Spacing, "Guide Spacing"),
        (Self::Left, "From the Left"),
        (Self::Bottom, "From the Bottom"),
        (Self::Width, "Width"),
        (Self::Height, "Height"),
    ];

    fn says(self, guide: &GuideGrid) -> String {
        let (low, high) = (guide.low, guide.high);
        let length = match self {
            Self::Name => return guide.name.clone(),
            Self::Spacing => guide.spacing,
            Self::Left => low.x,
            Self::Bottom => low.y,
            Self::Width => high.x - low.x,
            Self::Height => high.y - low.y,
        };
        format!("{}", (length * 100.0).round() / 100.0)
    }
}

/// A guide grid with what has been typed about it. Moving it keeps its size.
pub fn guide_typed(guide: &GuideGrid, texts: &Texts) -> Result<GuideGrid, String> {
    let mut new = guide.clone();
    for (field, typed) in texts {
        let Field::Guide(part) = *field else {
            continue;
        };
        let typed = typed.trim();
        // What was not changed is as exact as it was.
        if typed == part.says(guide) {
            continue;
        }
        if part == GuidePart::Name {
            new.name = typed.into();
            continue;
        }
        let length: f64 = typed
            .trim_end_matches("mm")
            .trim()
            .parse()
            .map_err(|_| format!("{typed:?} is not a length"))?;
        match part {
            GuidePart::Name => {}
            GuidePart::Spacing => new.spacing = length,
            GuidePart::Left => {
                new.high.x += length - new.low.x;
                new.low.x = length;
            }
            GuidePart::Bottom => {
                new.high.y += length - new.low.y;
                new.low.y = length;
            }
            GuidePart::Width => new.high.x = new.low.x + length,
            GuidePart::Height => new.high.y = new.low.y + length,
        }
    }
    Ok(new)
}

/// One that fills a sheet inside its border.
pub fn new_guide(doc: &Document, sheet: &Sheet) -> GuideGrid {
    let all = doc.project().guides;
    let mut names = (1..).map(|n| format!("Guide grid {n}"));
    let name = names.find(|n| !all.iter().any(|g| g.name == *n));
    let (w, h) = doc.sheet_size(sheet);
    GuideGrid {
        name: name.expect("there is always another number"),
        spacing: 25.0,
        low: p(MARGIN, MARGIN),
        high: p(w - MARGIN, h - MARGIN),
    }
}

impl Field {
    const SHEET: [(Self, &'static str); 6] = [
        (Self::Number, "Sheet Number"),
        (Self::Name, "Sheet Name"),
        (Self::Date, "Date"),
        (Self::Drawn, "Drawn By"),
        (Self::Checked, "Checked By"),
        (Self::Revisions, "Earlier Revisions"),
    ];
    const PROJECT: [(Self, &'static str); 6] = [
        (Self::Project, "Project Name"),
        (Self::ProjectNumber, "Project Number"),
        (Self::Client, "Client"),
        (Self::Address, "Address"),
        (Self::Status, "Status"),
        (Self::Keynotes, "Keynotes"),
    ];

    /// Where its text is kept.
    fn of<'a>(self, sheet: &'a mut Sheet, project: &'a mut ProjectInfo) -> Option<&'a mut String> {
        Some(match self {
            Self::Guide(_) | Self::ViewNumber(_) => return None,
            Self::Number => &mut sheet.number,
            Self::Name => &mut sheet.name,
            Self::Date => &mut sheet.date,
            Self::Drawn => &mut sheet.drawn_by,
            Self::Checked => &mut sheet.checked_by,
            Self::Revisions => &mut sheet.revisions,
            Self::Keynotes => &mut project.keynotes,
            Self::Project => &mut project.name,
            Self::ProjectNumber => &mut project.number,
            Self::Client => &mut project.client,
            Self::Address => &mut project.address,
            Self::Status => &mut project.status,
        })
    }
}

/// Text typed but not yet applied.
pub type Texts = BTreeMap<Field, String>;

pub fn apply_texts(sheet: &mut Sheet, project: &mut ProjectInfo, texts: Texts) {
    for (field, typed) in texts {
        if let Field::ViewNumber(i) = field {
            if let Some(view) = sheet.viewports.get(i).map(|v| v.view) {
                sheet.renumber(view, &typed);
            }
        } else if let Some(text) = field.of(sheet, project) {
            *text = typed.trim().into();
        }
    }
}

#[derive(Debug, Clone)]
pub enum Edit {
    Typed(Field, String),
    Submitted,
    Left,
    /// Something about the project's own parameters.
    Own(Box<crate::properties::Message>),
    Size(PaperSize, SheetShape),
    Place(Choice),
    Scale(u32),
    /// How many parts a schedule is in, side by side.
    Split(u8),
    /// Which of them is shown.
    Part(u8),
    /// Takes the selected view off the sheet.
    Remove,
    DeleteSheet,
    /// Saves this sheet, or all of them, as a PDF.
    Export(bool),
    /// This one as a drawing for CAD programs, the size that it prints.
    Cad(CadFormat),
    /// Opens it as a PDF to print from.
    Print,
    /// Asks for a CAD file to use as the title block.
    TitleBlock,
    /// Has another of the project's title blocks, or the usual one.
    Block(Option<String>),
    /// Has the same one on every sheet.
    BlockEverywhere,
    /// Whether it has one of the project's revisions.
    Revised(u32, bool),
    /// Takes the one it has out of the project.
    RemoveBlock,
    /// Shows one of the guide grids, or none.
    Guide(Option<String>),
    NewGuide,
    /// Takes the one it has out of the project.
    RemoveGuide,
}

/// A view that could go on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub view: Placed,
    name: String,
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// One of the project's title blocks by its name, or the usual one.
#[derive(Debug, Clone, PartialEq)]
struct Block(Option<String>);

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or("Usual"))
    }
}

/// A guide grid by its name, or none.
#[derive(Debug, Clone, PartialEq)]
struct Guide(Option<String>);

impl fmt::Display for Guide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or("(none)"))
    }
}

/// Every view that is not on a sheet yet, or can be on several.
pub fn choices(doc: &Document, sheet: &Sheet) -> Vec<Choice> {
    let views = doc.views().into_iter().map(|(id, _)| Placed::Plan(id));
    let views = views
        .chain(Facing::ALL.map(Placed::Elevation))
        .chain(doc.sections().into_iter().map(Placed::Section))
        .chain([Placed::Model])
        .chain(doc.named_views().into_iter().map(Placed::Saved))
        .chain([Placed::Keynotes])
        .chain(doc.schedules().into_iter().map(Placed::Schedule));
    let free = views.filter(|view| {
        doc.sheet_of(*view).is_none() && !sheet.viewports.iter().any(|v| v.view == *view)
    });
    free.map(|view| Choice::new(doc, view)).collect()
}

impl Choice {
    fn new(doc: &Document, view: Placed) -> Self {
        let viewport = Viewport {
            view,
            at: p(0.0, 0.0),
            scale: 100,
            part: None,
        };
        Self {
            view,
            name: drawing::title(doc, &viewport).0,
        }
    }
}

/// Every view that a drawing can refer to.
pub fn referable(doc: &Document) -> Vec<Choice> {
    let views = doc.views().into_iter().map(|(id, _)| Placed::Plan(id));
    let views = views
        .chain(Facing::ALL.map(Placed::Elevation))
        .chain(doc.sections().into_iter().map(Placed::Section))
        .chain(doc.named_views().into_iter().map(Placed::Saved));
    views.map(|view| Choice::new(doc, view)).collect()
}

pub fn palette<'a>(
    doc: &'a Document,
    id: ElementId,
    selected: Option<usize>,
    texts: &Texts,
    parameters: Option<Element<'a, crate::properties::Message>>,
) -> Element<'a, Edit> {
    let Ok(sheet) = doc.sheet(id) else {
        return text("This sheet has gone.").size(TEXT_SIZE).into();
    };
    let field = |label: &'a str, input: Element<'a, Edit>| {
        row![
            text(label).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    };
    let (mut own, mut project) = (sheet.clone(), doc.project());
    let guide = doc.guide_of(sheet);
    let mut typed = |(which, label): (Field, &'static str)| {
        let current = match which {
            Field::Guide(part) => guide.as_ref().map(|g| part.says(g)),
            Field::ViewNumber(i) => {
                let view = sheet.viewports.get(i);
                view.and_then(|v| sheet.number_of(v.view))
            }
            _ => which.of(&mut own, &mut project).map(|t| t.clone()),
        };
        let current = current.unwrap_or_default();
        let shown = texts.get(&which).cloned().unwrap_or(current);
        let input = text_input("", &shown)
            .id(label)
            .size(TEXT_SIZE)
            .padding([2, 6])
            .on_input(move |typed| Edit::Typed(which, typed))
            .on_submit(Edit::Submitted);
        field(label, input.into())
    };
    let small = |label: &'a str, message: Edit| {
        button(text(label).size(TEXT_SIZE))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(message)
    };
    let heading = |title: &'a str| {
        let title = text(title).size(13).style(text::primary);
        column![title, rule::horizontal(1)].spacing(2)
    };
    let ways = [SheetShape::Wide, SheetShape::Upright];
    let sizes = ways.into_iter().flat_map(|shape| {
        PaperSize::ALL.map(|size| {
            let (w, h) = size.turned(shape);
            viewing::Named((size, shape), paramaxis_core::paper_name(w, h))
        })
    });
    let as_block = doc.title_block_of(sheet).and_then(|b| b.as_sheet());
    let as_block = as_block.map(|(w, h)| {
        let name = format!("As title block: {}", paramaxis_core::paper_name(w, h));
        viewing::Named((sheet.size, SheetShape::AsBlock), name)
    });
    let sizes: Vec<_> = sizes.chain(as_block).collect();
    let current = sizes.iter().find(|s| s.0 == (sheet.size, sheet.shape));
    // As wide as usual, if it has no title block to go by.
    let current = current.or_else(|| sizes.iter().find(|s| s.0.0 == sheet.size));
    let current = current.cloned();
    let sizes = pick_list(sizes, current, |s| Edit::Size(s.0.0, s.0.1))
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill);
    let blocks = doc.project().title_blocks.into_iter();
    let blocks: Vec<_> = [Block(None)]
        .into_iter()
        .chain(blocks.map(|b| Block(Some(b.name))))
        .collect();
    let current = blocks.iter().find(|b| b.0 == sheet.title_block);
    let current = current.unwrap_or(&Block(None)).clone();
    let own_block = current.0.is_some();
    let other = doc.sheets().into_iter().any(|id| {
        let its = doc.sheet(id).map(|s| s.title_block.clone());
        its.is_ok_and(|b| b != sheet.title_block)
    });
    let blocks = pick_list(blocks, Some(current), |b| Edit::Block(b.0))
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill);
    let place = pick_list(choices(doc, sheet), None::<Choice>, Edit::Place)
        .placeholder("Place a view…")
        .text_size(TEXT_SIZE)
        .padding([3, 8])
        .width(Fill);
    let number = selected.and_then(|i| {
        sheet.number_of(sheet.viewports.get(i)?.view)?;
        Some(typed((Field::ViewNumber(i), "Number on Sheet")))
    });
    let chosen = selected.and_then(|i| sheet.viewports.get(i)).map(|v| {
        let name = drawing::title(doc, v).0;
        let scale = v.view.is_scaled_here().then(|| {
            let scales: Vec<u32> = vec![5, 10, 20, 50, 100, 200, 500];
            let scales = pick_list(scales, Some(v.scale), Edit::Scale)
                .text_size(TEXT_SIZE)
                .padding([2, 6])
                .width(Fill);
            field("Scale 1 :", scales.into())
        });
        let split = matches!(v.view, Placed::Schedule(_)).then(|| {
            let of = v.part.map_or(1, |p| p.of);
            let counts: Vec<u8> = (1..=SchedulePart::MOST).collect();
            let counts = pick_list(counts, Some(of), Edit::Split)
                .text_size(TEXT_SIZE)
                .padding([2, 6])
                .width(Fill);
            let nth = v.part.map(|part| {
                let all: Vec<u8> = (1..=part.of).collect();
                let all = pick_list(all, Some(part.nth), Edit::Part)
                    .text_size(TEXT_SIZE)
                    .padding([2, 6])
                    .width(Fill);
                field("This is part", all.into())
            });
            column![field("Parts", counts.into())].push(nth).spacing(4)
        });
        column![heading("Selected view"), text(name).size(TEXT_SIZE)]
            .push(number)
            .push(scale)
            .push(split)
            .push(small("Take off the sheet", Edit::Remove))
            .spacing(4)
    });
    let revisions = crate::revisions::on_sheet(doc, sheet).into_iter();
    let revisions = revisions.map(|e| e.map(|(id, on)| Edit::Revised(id, on)));
    let revisions: Vec<_> = revisions.collect();
    let guides = doc.project().guides.into_iter();
    let guides: Vec<_> = std::iter::once(Guide(None))
        .chain(guides.map(|g| Guide(Some(g.name))))
        .collect();
    let shown = Guide(guide.as_ref().map(|g| g.name.clone()));
    let guides = pick_list(guides, Some(shown), |g| Edit::Guide(g.0))
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill);
    let parts = GuidePart::ALL.into_iter().filter(|_| guide.is_some());
    let parts = parts.map(|(part, label)| typed((Field::Guide(part), label)));
    let parts: Vec<_> = parts.collect();
    let guide_rows = column![
        heading("Guide grid"),
        field("Shown", guides.into()),
        column(parts).spacing(4),
        row![small("New guide grid", Edit::NewGuide)]
            .push(
                guide
                    .is_some()
                    .then(|| small("Delete it", Edit::RemoveGuide))
            )
            .spacing(4),
    ]
    .spacing(4);
    let sheet_fields: Vec<_> = Field::SHEET.into_iter().map(&mut typed).collect();
    let project_fields: Vec<_> = Field::PROJECT.into_iter().map(&mut typed).collect();
    let rows =
        column![
            heading("Sheet"),
            column(sheet_fields).spacing(4),
            field("Size", sizes.into()),
            field("Title block", blocks.into()),
            row![small("Title block from a file…", Edit::TitleBlock)]
                .push(other.then(|| small("On all sheets", Edit::BlockEverywhere)))
                .push(own_block.then(|| small("Remove", Edit::RemoveBlock)))
                .spacing(4),
            place,
        ]
        .push(parameters.map(|rows| rows.map(|m| Edit::Own(Box::new(m)))))
        .push((!revisions.is_empty()).then(|| {
            column![heading("Revisions on sheet"), column(revisions).spacing(4)].spacing(4)
        }))
        .push(chosen)
        .push(guide_rows)
        .push(heading("Output"))
        .push(
            row![
                small("PDF…", Edit::Export(false)),
                small("All sheets…", Edit::Export(true)),
                small("Print…", Edit::Print),
            ]
            .spacing(4),
        )
        .push(
            row![
                small("DWG…", Edit::Cad(CadFormat::Dwg)),
                small("DXF…", Edit::Cad(CadFormat::Dxf)),
            ]
            .spacing(4),
        )
        .push(small("Delete this sheet", Edit::DeleteSheet))
        .push(heading("Project"))
        .push(column(project_fields).spacing(4))
        .spacing(6)
        .padding(iced::Padding::new(8.0).right(16.0));
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Edit::Left)
        .into()
}

// ---- Output ----

/// A whole sheet as one drawing.
pub fn drawing(
    doc: &Document,
    model: &BuildingModel,
    scene: &Arc<Scene>,
    id: ElementId,
) -> Drawing {
    let mut view = SheetView::new(id);
    view.refresh(doc, model, scene);
    view.whole()
}

/// How large a sheet is, and all that is on it.
pub fn on_paper(
    doc: &Document,
    model: &BuildingModel,
    scene: &Arc<Scene>,
    id: ElementId,
) -> ((f64, f64), Drawing) {
    let mut view = SheetView::new(id);
    view.refresh(doc, model, scene);
    (view.size, view.whole())
}

/// Some sheets as a PDF, a page each.
pub fn pdf(
    doc: &Document,
    model: &BuildingModel,
    scene: &Arc<Scene>,
    ids: &[ElementId],
) -> Vec<u8> {
    let pages = ids.iter().map(|id| on_paper(doc, model, scene, *id));
    let pages: Vec<_> = pages.collect();
    let project = doc.project().name;
    let title = if project.is_empty() {
        "Sheets"
    } else {
        &project
    };
    crate::pdf::write(title, &pages)
}

/// Asks where to save something and writes it. Gives where it went, or `None` if
/// the user thought better of it.
pub fn save(
    name: String,
    kind: &str,
    extension: &str,
    bytes: Vec<u8>,
) -> Task<Result<Option<PathBuf>, String>> {
    let dialog = rfd::AsyncFileDialog::new()
        .add_filter(kind, &[extension])
        .set_file_name(format!("{name}.{extension}"));
    Task::future(async move {
        let Some(file) = dialog.save_file().await else {
            return Ok(None);
        };
        let path = file.path().to_path_buf();
        match std::fs::write(&path, bytes) {
            Ok(()) => Ok(Some(path)),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    })
}

/// Opens a PDF in whatever the computer usually reads them with.
pub fn print(name: &str, bytes: &[u8]) -> Result<(), String> {
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let path = std::env::temp_dir().join(format!("paramaxis-{safe}.pdf"));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut command = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(target_os = "windows") {
        std::process::Command::new("explorer")
    } else {
        std::process::Command::new("xdg-open")
    };
    let opened = command.arg(&path).spawn();
    opened
        .map(drop)
        .map_err(|e| format!("could not open {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_braces_are_filled_in() {
        let fields = [("{number}", "A101"), ("{name}", "{number}")]
            .map(|(word, says)| (word.to_string(), says.to_string()));
        let filled = |text| fill_in(text, &fields, &[]);
        assert_eq!(filled("No. {number} rev"), "No. A101 rev");
        assert_eq!(filled("{NUMBER}{Number}"), "A101A101");
        // Neither what is put in, nor what is not known, is touched.
        assert_eq!(filled("{name} {other} {number"), "{number} {other} {number");
    }

    #[test]
    fn title_blocks_say_the_parameters_of_sheets() {
        use paramaxis_core::{DataType, NewParameter, ParameterScope, Value, browse::Listed};
        let mut doc = crate::sample::empty().unwrap();
        let def = NewParameter::new("Stage", DataType::Text, ParameterScope::Instance);
        let made = doc.transact("Add", |t| {
            let stage = t.add_project_parameter(def, &[Category::Sheets])?;
            let sheet = Sheet {
                number: "A1".into(),
                name: "Plans".into(),
                ..Default::default()
            };
            let id = t.create_sheet(sheet)?;
            let value = Value::Text("Tender".into());
            t.set_own_value(Listed::Sheet(id), stage, Some(value))?;
            Ok(id)
        });
        let sheet = doc.sheet(made.unwrap()).unwrap();
        let all = fields(&doc, sheet, &doc.project());
        assert_eq!(fill_in("{number} for {STAGE}", &all, &[]), "A1 for Tender");
    }
}
