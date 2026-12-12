//! Controls for sketch mode: the strip of drawing tools, and the palette.

use iced::widget::{button, checkbox, column, container, pick_list, row, text};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{BuiltIn, Category, Document, ElementId};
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
    /// How far up a shaft goes.
    ToLevel(Option<ElementId>),
    Height(String),
    Submitted,
}

pub fn strip(sketch: &Sketch) -> Element<'_, Message> {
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
    row![
        mode("Select lines", SketchMode::Select),
        tool_options::shapes(
            match sketch.mode() {
                SketchMode::Draw(shape) => Some(shape),
                _ => None,
            },
            sketch.settings.sides,
            |shape| Message::Mode(SketchMode::Draw(shape)),
            Message::Sides,
        ),
        mode("Pick walls", SketchMode::PickWalls),
        mode("Trim", SketchMode::Trim),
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
    let shaft = (sketch.category == Category::Shafts).then(|| {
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
    let title = if sketch.editing().is_some() {
        format!("{}: editing boundary", sketch.category.name())
    } else {
        format!("New {}", sketch.category.name())
    };
    column![
        text(title).size(13).style(text::primary),
        pick_list(types, Some(choice(sketch.settings.type_id)), |c| {
            Message::Type(c.id.expect("types always have an id"))
        })
        .text_size(13)
        .width(Fill),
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
    .push(shaft)
    .push(roof.then(|| slope_options(sketch, texts)))
    .spacing(4)
    .padding(8)
    .into()
}
