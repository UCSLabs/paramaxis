//! Controls for sketch mode: the strip of drawing tools, and the palette.

use iced::widget::{button, column, container, pick_list, row, text};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{BuiltIn, Document, ElementId};
use paramaxis_tools::{Sketch, SketchMode};

use crate::properties::Choice;
use crate::tool_options::{self, Field, Texts};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone)]
pub enum Message {
    Mode(SketchMode),
    Finish,
    Cancel,
    Type(ElementId),
    Offset(String),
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
        mode("Line", SketchMode::Line),
        mode("Rectangle", SketchMode::Rectangle),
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
    .spacing(4)
    .padding(8)
    .into()
}
