//! Controls for sketch mode: the strip of drawing tools, and the palette.

use iced::widget::{button, checkbox, column, container, pick_list, row, text};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{BuiltIn, Category, Document, EdgeLine, ElementId, SlopeArrow};
use paramaxis_tools::{Sketch, SketchMode};

use crate::properties::{self, Choice};
use crate::tool_options::{self, Field, Texts};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone)]
pub enum Message {
    Mode(SketchMode),
    Sides(u32),
    Finish,
    Cancel,
    Type(ElementId),
    Offset(String),
    /// Whether the selected lines, or new ones, slope or make a gable.
    Slopes(bool),
    Slope(String),
    Overhang(String),
    /// How high the slope arrow is where it starts and where it ends.
    Tail(String),
    Head(String),
    /// The angle it rises at.
    Rise(String),
    RemoveArrow,
    /// Of the corners that are rounded.
    Radius(String),
    /// Whether corners are rounded as they are drawn.
    Rounds(bool),
    /// How far up a shaft goes.
    ToLevel(Option<ElementId>),
    /// Whether an opening in one thing is square to its slope.
    Square(bool),
    Height(String),
    /// What the selected edges of a region are drawn in.
    Look(EdgeLine),
    Submitted,
}

pub fn strip<'a>(sketch: &Sketch, texts: &Texts) -> Element<'a, Message> {
    let mode = |label, mode| {
        button(text(label).size(TEXT_SIZE))
            .padding([4, 10])
            .style(if sketch.mode() == mode {
                button::primary
            } else {
                button::subtle
            })
            .on_press(Message::Mode(mode))
    };
    let walls = sketch.side().is_none();
    let walls = walls.then(|| mode("Pick walls", SketchMode::PickWalls));
    let radius = (sketch.mode() == SketchMode::Fillet).then(|| {
        let input = tool_options::length(Field::Radius, sketch.settings.radius, texts)
            .on_input(Message::Radius)
            .on_submit(Message::Submitted);
        row![text("Radius").size(TEXT_SIZE), container(input).width(80)]
            .spacing(6)
            .align_y(Center)
    });
    let rounding = matches!(sketch.mode(), SketchMode::Draw(_)).then(|| {
        let input = tool_options::length(Field::Radius, sketch.settings.radius, texts)
            .on_input(Message::Radius)
            .on_submit(Message::Submitted);
        tool_options::rounding(sketch.settings.rounds, input, Message::Rounds)
    });
    row![
        mode("Select lines", SketchMode::Select),
        tool_options::shapes(
            match sketch.mode() {
                SketchMode::Draw(shape) => Some(shape),
                _ => None,
            },
            sketch.settings.sides,
            true,
            |shape| Message::Mode(SketchMode::Draw(shape)),
            Message::Sides,
        ),
        rounding,
        // Only a plan has walls to pick one side of.
        walls,
        tool_options::pick_lines(
            sketch.mode() == SketchMode::PickLines,
            Message::Mode(SketchMode::PickLines),
        ),
        (sketch.takes_arrow()).then(|| mode("Slope arrow", SketchMode::Arrow)),
        mode("Trim", SketchMode::Trim),
        mode("Fillet", SketchMode::Fillet),
        radius,
        button(text("✓ Finish").size(TEXT_SIZE))
            .padding([4, 10])
            .style(button::success)
            .on_press(Message::Finish),
        button(text("✗ Cancel").size(TEXT_SIZE))
            .padding([4, 10])
            .style(button::danger)
            .on_press(Message::Cancel),
    ]
    .spacing(6)
    .align_y(Center)
    .into()
}

fn arrow_options<'a>(arrow: SlopeArrow, texts: &Texts) -> Element<'a, Message> {
    let field = |label, input: Element<'a, Message>| {
        let label = text(label).size(TEXT_SIZE).width(FillPortion(5));
        row![label, container(input).width(FillPortion(6))]
            .spacing(6)
            .align_y(Center)
    };
    let tail = tool_options::length(Field::Tail, arrow.tail, texts).on_input(Message::Tail);
    let head = tool_options::length(Field::Head, arrow.head, texts).on_input(Message::Head);
    let rise = tool_options::angle(Field::Slope, arrow.angle(), texts).on_input(Message::Rise);
    let run = arrow.line.length() / (arrow.head - arrow.tail).abs();
    let fall = match run.is_finite() && run < 10_000.0 {
        true => format!("Slopes 1 in {:.1}, up towards its head.", run),
        false => "It is level.".into(),
    };
    let fall = match arrow.head < arrow.tail {
        true => fall.replace("up towards", "down towards"),
        false => fall,
    };
    column![
        text("Slope arrow").size(13).style(text::primary),
        field("Height at tail", tail.on_submit(Message::Submitted).into()),
        field("Height at head", head.on_submit(Message::Submitted).into()),
        field("Slope", rise.on_submit(Message::Submitted).into()),
        text(fall).size(TEXT_SIZE).style(text::secondary),
        button(text("Remove arrow").size(TEXT_SIZE))
            .padding([3, 10])
            .style(button::secondary)
            .on_press(Message::RemoveArrow),
    ]
    .spacing(4)
    .into()
}

fn slope_options<'a>(sketch: &Sketch, texts: &Texts) -> Element<'a, Message> {
    let slope = sketch.current_slope();
    let title = match sketch.selected_count() {
        0 => "New lines".to_string(),
        1 => "Selected line".to_string(),
        n => format!("{n} selected lines"),
    };
    let field = |label, input: Element<'a, Message>| {
        let label = text(label).size(TEXT_SIZE).width(FillPortion(5));
        row![label, container(input).width(FillPortion(6))]
            .spacing(6)
            .align_y(Center)
    };
    let angle = slope.map(|slope| {
        let input = tool_options::angle(Field::Slope, slope, texts)
            .on_input(Message::Slope)
            .on_submit(Message::Submitted);
        field("Slope", input.into())
    });
    let overhang = tool_options::length(Field::Overhang, sketch.settings.overhang, texts)
        .on_input(Message::Overhang)
        .on_submit(Message::Submitted);
    column![
        text(title).size(13).style(text::primary),
        checkbox(slope.is_some())
            .label("Roof slopes up from it")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Slopes),
    ]
    .push(angle)
    .push(text("Picking walls").size(13).style(text::primary))
    .push(field("Overhang", overhang.into()))
    .spacing(4)
    .into()
}

#[derive(Debug, Clone, PartialEq)]
pub struct LookChoice(pub EdgeLine, String);

impl std::fmt::Display for LookChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Every way to draw an edge, with what the usual way is called.
pub fn looks(doc: &Document, usual: &str) -> Vec<LookChoice> {
    let styles = doc.line_styles().into_iter();
    let styles = styles.map(|id| {
        let name = doc.name(id).unwrap_or_default();
        LookChoice(EdgeLine::Style(id), name.into())
    });
    let first = [
        LookChoice(EdgeLine::Usual, usual.into()),
        LookChoice(EdgeLine::Invisible, "Invisible lines".into()),
    ];
    first.into_iter().chain(styles).collect()
}

fn look_options<'a>(doc: &Document, sketch: &Sketch) -> Element<'a, Message> {
    let Some(look) = sketch.current_look() else {
        return text("Select a line to choose its line style.")
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into();
    };
    let all = looks(doc, "As the region");
    let shown = all.iter().find(|c| c.0 == look).cloned();
    column![
        text(match sketch.selected_count() {
            1 => "Selected line",
            _ => "Selected lines",
        })
        .size(13)
        .style(text::primary),
        pick_list(all, shown, |c| Message::Look(c.0))
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill),
    ]
    .spacing(4)
    .into()
}

pub fn palette<'a>(doc: &'a Document, sketch: &Sketch, texts: &Texts) -> Element<'a, Message> {
    let choice = |id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    };
    let family = doc.system_family(sketch.category);
    let types: Vec<_> = family
        .map(|f| doc.types_of(f).into_iter().map(choice).collect())
        .unwrap_or_default();
    let level = sketch.level().and_then(|l| doc.name(l).ok()).unwrap_or("");
    let offset = tool_options::length(Field::SlabOffset, sketch.settings.offset, texts)
        .on_input(Message::Offset)
        .on_submit(Message::Submitted);
    let roof = sketch.category == Category::Roofs;
    let through = sketch.settings.through.map(|through| {
        let name = doc.name(doc.type_of(through.host).unwrap_or(through.host));
        column![
            text(format!("Goes through: {}", name.unwrap_or_default())).size(TEXT_SIZE),
            checkbox(through.is_square)
                .label("Cut square to the slope")
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(Message::Square),
            text("Draw where it comes out on top, as seen from above.")
                .size(TEXT_SIZE)
                .style(text::secondary),
        ]
        .spacing(6)
    });
    let is_shaft = sketch.category == Category::Shafts && through.is_none();
    let shaft = is_shaft.then(|| {
        let levels = properties::levels(doc, true);
        let to = sketch.settings.to_level;
        let current = levels.iter().find(|c| c.id == to).cloned();
        let field = |b: BuiltIn, input: Element<'a, Message>| {
            let label = text(b.name()).size(TEXT_SIZE).width(FillPortion(5));
            row![label, container(input).width(FillPortion(6))]
                .spacing(6)
                .align_y(Center)
        };
        let top = pick_list(levels, current, |c| Message::ToLevel(c.id))
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill);
        let height = to.is_none().then(|| {
            let input = tool_options::length(Field::Height, sketch.settings.height, texts)
                .on_input(Message::Height)
                .on_submit(Message::Submitted);
            field(BuiltIn::UnconnectedHeight, input.into())
        });
        column![field(BuiltIn::TopConstraint, top.into())]
            .push(height)
            .spacing(4)
    });
    let name = |b: BuiltIn| text(b.name()).size(TEXT_SIZE).width(FillPortion(5));
    let is_line = sketch.is_of_lines();
    let is_region = sketch.category == Category::FilledRegions;
    let is_stair = sketch.is_of_stair();
    let is_wall = sketch.is_of_wall();
    let is_placed = !is_wall && !is_region && !is_stair && !is_line && through.is_none();
    let place = is_placed.then(|| {
        column![
            row![
                name(BuiltIn::Level),
                text(level).size(TEXT_SIZE).width(FillPortion(6))
            ]
            .spacing(6),
            row![
                name(BuiltIn::HeightOffset),
                container(offset).width(FillPortion(6))
            ]
            .spacing(6)
            .align_y(Center),
        ]
        .spacing(4)
    });
    let is_through = sketch.settings.through.is_some();
    let title = if is_through {
        match sketch.editing() {
            Some(_) => "Opening: editing boundary".into(),
            None => "New opening".into(),
        }
    } else if let Some(run) = sketch.stair_run() {
        format!("{}: editing run {}", sketch.category.name(), run + 1)
    } else if is_wall {
        "Wall: editing profile".into()
    } else if is_stair {
        format!("{}: editing landings", sketch.category.name())
    } else if is_line {
        format!("{}: editing", sketch.category.name())
    } else if sketch.editing().is_some() {
        format!("{}: editing boundary", sketch.category.name())
    } else {
        format!("New {}", sketch.category.name())
    };
    column![text(title).size(13).style(text::primary),]
        .push((!is_line && !is_through && !is_stair && !is_wall).then(|| {
            pick_list(types, Some(choice(sketch.settings.type_id)), |c| {
                Message::Type(c.id.expect("types always have an id"))
            })
            .text_size(13)
            .width(Fill)
        }))
        .push(place)
        .push(is_region.then(|| look_options(doc, sketch)))
        .push(shaft)
        .push(through)
        .push(sketch.arrow().map(|arrow| arrow_options(arrow, texts)))
        .push((roof && sketch.arrow().is_none()).then(|| slope_options(sketch, texts)))
        .spacing(4)
        .padding(8)
        .into()
}
