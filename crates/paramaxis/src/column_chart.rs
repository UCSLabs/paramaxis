//! The graphical column schedule: every column drawn against the levels,
//! under the grid crossing where it stands.

use iced::widget::{canvas, column, rule, space, text};
use iced::{Element, Fill, Point, Rectangle, Renderer, Size, Theme, mouse};
use paramaxis_core::{ColumnBar, Document};

use crate::dialog;
use crate::review::Message;

const TEXT_SIZE: f32 = 12.0;

/// Room for the level names on the left.
const NAMES: f32 = 110.0;
/// Room for the places above.
const ABOVE: f32 = 28.0;
/// The most room for each column.
const WIDEST: f32 = 70.0;

/// What is drawn: the columns, and the levels as (name, elevation).
pub struct Chart {
    bars: Vec<ColumnBar>,
    levels: Vec<(String, f64)>,
}

impl Chart {
    pub fn new(doc: &Document) -> Self {
        let levels = doc
            .levels()
            .into_iter()
            .filter_map(|l| Some((doc.name(l).ok()?.to_string(), doc.elevation(l).ok()?)));
        Self {
            bars: doc.column_schedule(),
            levels: levels.collect(),
        }
    }

    /// The lowest and highest heights drawn.
    fn range(&self) -> (f64, f64) {
        let heights = self.levels.iter().map(|(_, e)| *e);
        let heights = heights.chain(self.bars.iter().flat_map(|b| [b.bottom, b.top]));
        let (low, high) = heights.fold((f64::MAX, f64::MIN), |(lo, hi), h| (lo.min(h), hi.max(h)));
        match low <= high {
            true if high - low > 1.0 => (low, high),
            true => (low - 1500.0, high + 1500.0),
            false => (0.0, 3000.0),
        }
    }
}

impl<M> canvas::Program<M> for Chart {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let palette = theme.extended_palette();
        let ink = palette.background.base.text;
        let faint = palette.background.strong.color;
        let (low, high) = self.range();
        let bottom = bounds.height - 14.0;
        let y = |h: f64| bottom - ((h - low) / (high - low)) as f32 * (bottom - ABOVE - 10.0);
        let label = |frame: &mut canvas::Frame, at: Point, words: &str, centred: bool| {
            frame.fill_text(canvas::Text {
                content: words.to_string(),
                position: at,
                color: ink,
                size: TEXT_SIZE.into(),
                align_x: match centred {
                    true => iced::alignment::Horizontal::Center.into(),
                    false => iced::alignment::Horizontal::Left.into(),
                },
                align_y: iced::alignment::Vertical::Center,
                ..canvas::Text::default()
            });
        };
        let level_line = canvas::Stroke::default().with_color(faint);
        let level_line = canvas::Stroke {
            line_dash: canvas::LineDash {
                segments: &[6.0, 4.0],
                offset: 0,
            },
            ..level_line
        };
        for (name, elevation) in &self.levels {
            let at = y(*elevation);
            let line =
                canvas::Path::line(Point::new(NAMES - 6.0, at), Point::new(bounds.width, at));
            frame.stroke(&line, level_line);
            label(&mut frame, Point::new(4.0, at), name, false);
        }
        let each = ((bounds.width - NAMES) / self.bars.len().max(1) as f32).min(WIDEST);
        let bar = canvas::Stroke::default().with_color(ink).with_width(1.0);
        let fill = palette.primary.base.color;
        let mut last = None;
        for (i, column) in self.bars.iter().enumerate() {
            let x = NAMES + each * (i as f32 + 0.5);
            let (top, foot) = (y(column.top), y(column.bottom));
            let size = Size::new(10.0, (foot - top).max(1.0));
            let at = Point::new(x - 5.0, top);
            frame.fill_rectangle(at, size, fill);
            frame.stroke(&canvas::Path::rectangle(at, size), bar);
            // A place is named once, over its first column.
            if last != Some(&column.location) {
                let place = match column.location.is_empty() {
                    true => "off grid",
                    false => &column.location,
                };
                label(&mut frame, Point::new(x, ABOVE / 2.0), place, true);
                last = Some(&column.location);
            }
        }
        vec![frame.into_geometry()]
    }
}

pub fn view<'a>(doc: &Document) -> Element<'a, Message> {
    let chart = Chart::new(doc);
    let places: std::collections::BTreeSet<_> = chart.bars.iter().map(|b| &b.location).collect();
    let summary = match chart.bars.len() {
        0 => "There are no structural columns yet.".to_string(),
        1 => "1 column.".to_string(),
        n => format!("{n} columns at {} places.", places.len()),
    };
    column![
        dialog::title(
            "Graphical Column Schedule",
            Some(Message::Close),
            Some(Message::Help)
        ),
        text(summary).size(TEXT_SIZE),
        rule::horizontal(1),
        canvas(chart).width(Fill).height(Fill),
        iced::widget::row![
            space().width(Fill),
            dialog::main("Done", Some(Message::Close))
        ],
    ]
    .spacing(10)
    .into()
}
