//! Another level drawn faintly under a plan, and the dialog for how.

use std::collections::BTreeSet;

use iced::widget::canvas::{Frame, Path};
use iced::widget::{checkbox, column, row, slider, space, text};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    BuildingModel, CategoryKind, DetailLevel, Document, ElementId, Graphics, Point2, Underlay,
    UnderlayStyle,
};
use paramaxis_tools::{
    CEILING_CUT, CUT_HEIGHT, PlanSlab, PlanWall, Pointer, ceilings_on, components_on, elements_in,
    pick_all, slabs_on, walls_on, with_symbols,
};

use crate::app::App;
use crate::dialog::{self, action};
use crate::drawing::{Drawing, p};
use crate::plan::{Ink, SHEET, Transform, add_line, add_outline, opening_lines, tone};
use crate::visibility::{line_patterns, pens};

const TEXT_SIZE: f32 = 12.0;

/// What a plan shows of another level.
pub struct Under {
    pub walls: Vec<PlanWall>,
    pub slabs: Vec<PlanSlab>,
    /// The plan's own walls and these, for tools to snap to.
    pub all: Vec<PlanWall>,
    ink: Ink,
}

impl Under {
    /// `own` is what the plan shows anyway.
    pub fn new(
        doc: &Document,
        model: &BuildingModel,
        Underlay { level, up }: Underlay,
        (scale, detail): (u32, DetailLevel),
        own: &BTreeSet<ElementId>,
    ) -> Self {
        let cut = if up { CEILING_CUT } else { CUT_HEIGHT };
        let walls = walls_on(doc, model.walls(), level, cut).unwrap_or_default();
        let details = paramaxis_core::Details::all(detail);
        let mut walls = with_symbols(doc, model, walls, level, cut, &details);
        let slabs = match up {
            true => {
                walls.retain(|w| w.is_cut);
                ceilings_on(doc, model, level, cut).unwrap_or_default()
            }
            false => {
                let mut slabs = slabs_on(doc, model, level, cut).unwrap_or_default();
                let placed = components_on(doc, model, level, cut, &details);
                slabs.extend(placed.unwrap_or_default());
                slabs
            }
        };
        walls.retain(|w| !own.contains(&w.id));
        let style = doc.underlay_style().graphics;
        Self {
            walls,
            slabs: slabs.into_iter().filter(|s| !own.contains(&s.id)).collect(),
            all: vec![],
            ink: Ink::new(style, &doc.pens(scale), CategoryKind::Model),
        }
    }

    pub fn keep(&mut self, mut shown: impl FnMut(ElementId) -> bool) {
        self.walls.retain_mut(|w| {
            w.openings.retain(|o| shown(o.id));
            shown(w.id)
        });
        self.slabs.retain(|s| shown(s.id));
    }

    pub fn at(&self, pointer: Pointer) -> Vec<ElementId> {
        let reach = pointer.reach / 2.0;
        pick_all(&self.walls, &self.slabs, &[], pointer.at, reach)
    }

    pub fn within(&self, a: Point2, b: Point2, crossing: bool) -> Vec<ElementId> {
        elements_in(&self.walls, &self.slabs, &[], a, b, crossing)
    }

    /// Walls that are not made of panels, which are drawn by themselves.
    fn solid(&self) -> impl Iterator<Item = &PlanWall> {
        self.walls.iter().filter(|w| !w.is_curtain)
    }

    /// Every other line, with whether it goes round.
    fn lines(&self) -> Vec<(Vec<Point2>, bool)> {
        let loops = self.slabs.iter().flat_map(|s| &s.loops);
        let mut lines: Vec<_> = loops.map(|l| (l.clone(), true)).collect();
        let ridges = self.slabs.iter().flat_map(|s| &s.ridges);
        lines.extend(ridges.map(|r| (r.points(), false)));
        lines
    }

    fn openings(&self) -> impl Iterator<Item = Vec<Point2>> {
        let openings = self.walls.iter().flat_map(|w| &w.openings);
        openings.filter(|o| o.is_cut).flat_map(opening_lines)
    }

    pub fn draw(&self, frame: &mut Frame, view: Transform) {
        let size = frame.size();
        let line = self.ink.stroke(1.0);
        for (points, round) in self.lines() {
            let path = Path::new(|path| {
                add_line(path, &points, view, size);
                if round {
                    path.close();
                }
            });
            frame.stroke(&path, line);
        }
        let walls = Path::new(|path| {
            for outline in self.solid().flat_map(|w| &w.outlines) {
                let points = outline.iter().map(|q| view.to_screen(*q, size));
                add_outline(path, &points.collect::<Vec<_>>());
            }
        });
        // Half of it goes under the fill, which makes walls that meet read as one.
        let mut wide = line;
        wide.width *= 2.0;
        frame.stroke(&walls, wide);
        frame.fill(&walls, tone(SHEET));
        for points in self.openings() {
            frame.stroke(&Path::new(|path| add_line(path, &points, view, size)), line);
        }
    }

    pub fn draw_on_paper(&self, d: &mut Drawing, scale: f64, thin: f64) {
        let on = |points: &[Point2]| -> Vec<_> {
            points.iter().map(|q| p(q.x / scale, q.y / scale)).collect()
        };
        d.layer = "Underlay";
        d.pen = self.ink.pen;
        let ink = self.ink.color();
        for (points, round) in self.lines() {
            match round {
                true => d.outline(on(&points), thin, ink),
                false => d.line(on(&points), thin, ink),
            }
        }
        d.pen = self.ink.pen.covered();
        for outline in self.solid().flat_map(|w| &w.outlines) {
            d.outline(on(outline), thin * 2.0, ink);
        }
        for wall in self.solid() {
            d.fill(wall.outlines.iter().map(|o| on(o)).collect(), SHEET);
        }
        d.pen = self.ink.pen;
        for points in self.openings() {
            d.line(on(&points), thin, ink);
        }
        d.pen = Default::default();
    }
}

/// How underlays will be drawn, but not yet kept.
#[derive(Debug, Clone, Copy, Default)]
pub struct Draft(pub UnderlayStyle);

#[derive(Debug, Clone, Copy)]
pub enum Message {
    Help,
    Draw(Graphics),
    Brightness(u8),
    Default,
    Apply,
    Cancel,
}

impl App {
    pub fn update_underlay(&mut self, message: Message) {
        let style = &mut self.review.underlay.0;
        match message {
            Message::Help => {}
            Message::Draw(graphics) => style.graphics = graphics,
            Message::Brightness(brightness) => style.brightness = brightness,
            Message::Default => *style = UnderlayStyle::default(),
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                let style = *style;
                if style != self.doc.underlay_style() {
                    self.change("Halftone / Underlay", |t| t.set_underlay_style(style));
                }
                self.review.page = None;
            }
        }
    }

    /// Has everything fade as the project says.
    pub fn follow_fade(&self) {
        paramaxis_view::set_fade(self.doc.underlay_style().brightness);
    }
}

pub fn view<'a>(doc: &Document, draft: &Draft) -> Element<'a, Message> {
    let UnderlayStyle {
        graphics,
        brightness,
    } = draft.0;
    let label = |words: &'static str| text(words).size(TEXT_SIZE).width(130);
    let field = |name, input: Element<'a, Message>| row![label(name), input].align_y(Center);
    let weight = pens(doc, CategoryKind::Model, graphics.weight, move |weight| {
        Message::Draw(Graphics { weight, ..graphics })
    });
    let pattern = line_patterns(doc, graphics.pattern, move |pattern| {
        Message::Draw(Graphics {
            pattern,
            ..graphics
        })
    });
    let faded = checkbox(graphics.halftone)
        .label("Faded")
        .size(14)
        .text_size(TEXT_SIZE)
        .on_toggle(move |halftone| {
            Message::Draw(Graphics {
                halftone,
                ..graphics
            })
        });
    let note = |words: &'static str| text(words).size(TEXT_SIZE).style(text::secondary);
    let brightness = row![
        note("Dark"),
        slider(0..=100, brightness, Message::Brightness),
        note("Light"),
        text(brightness.to_string()).size(TEXT_SIZE).width(24),
    ]
    .spacing(8)
    .align_y(Center);
    column![
        dialog::title(
            "Halftone / Underlay",
            Some(Message::Cancel),
            Some(Message::Help)
        ),
        note("How other levels look under a plan. Choose one for a plan in Properties."),
        field("Line weight", weight),
        field("Line pattern", pattern),
        field("", faded.into()),
        note("How light everything is that a view fades, underlays or not."),
        field("Halftone brightness", brightness.into()),
        space().height(Fill),
        row![
            action("Default", Some(Message::Default)),
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("OK", Some(Message::Apply)),
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}
