//! Whichever tool is active, and the options strip for the Modify tools.

use std::collections::BTreeSet;

use iced::widget::{button, checkbox, container, row, text};
use iced::{Center, Element};
use paramaxis_core::{Document, ElementId, Result};
use paramaxis_tools::{
    Clicked, ModifySettings, ModifyTool, Op, OpeningTool, Outcome, PlanWall, Pointer, Sketch,
    SnapOverride, WallTool,
};

use crate::tool_options::{self, Field, Texts};

#[derive(Debug)]
pub enum Tool {
    Wall(WallTool),
    Modify(ModifyTool),
    Opening(OpeningTool),
    Sketch(Box<Sketch>),
}

/// What a click or Enter did.
pub enum Done {
    Drew(Result<Clicked>),
    Modified(Result<Outcome>),
    /// A door or window was placed, if there was a wall to put it in.
    Opened(Result<Option<ElementId>>),
    Sketched(Result<()>),
}

impl Tool {
    pub fn prompt(&self) -> &'static str {
        match self {
            Self::Wall(t) => t.prompt(),
            Self::Modify(t) => t.prompt(),
            Self::Opening(t) => t.prompt(),
            Self::Sketch(t) => t.prompt(),
        }
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        selection: &BTreeSet<ElementId>,
        pointer: Pointer,
    ) {
        match self {
            Self::Wall(t) => t.pointer(doc, level, walls, pointer),
            Self::Modify(t) => t.pointer(doc, walls, selection, pointer),
            Self::Opening(t) => t.pointer(doc, level, walls, pointer),
            Self::Sketch(t) => t.pointer(level, walls, pointer),
        }
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        selection: &BTreeSet<ElementId>,
        pointer: Pointer,
    ) -> Done {
        match self {
            Self::Wall(t) => Done::Drew(t.click(doc, level, walls, pointer)),
            Self::Modify(t) => Done::Modified(t.click(doc, walls, selection, pointer)),
            Self::Opening(t) => Done::Opened(t.click(doc, level, walls, pointer)),
            Self::Sketch(t) => Done::Sketched(t.click(level, walls, pointer)),
        }
    }

    pub fn enter(&mut self, doc: &mut Document, selection: &BTreeSet<ElementId>) -> Done {
        match self {
            Self::Wall(t) => Done::Drew(t.enter(doc)),
            Self::Modify(t) => Done::Modified(t.enter(doc, selection)),
            Self::Opening(_) => Done::Opened(Ok(None)),
            Self::Sketch(t) => Done::Sketched(t.enter()),
        }
    }

    pub fn type_char(&mut self, doc: &mut Document, c: char) -> bool {
        match self {
            Self::Wall(t) => t.type_char(doc, c),
            Self::Modify(t) => t.type_char(c),
            Self::Opening(_) => false,
            Self::Sketch(t) => t.type_char(c),
        }
    }

    pub fn backspace(&mut self, doc: &mut Document) {
        match self {
            Self::Wall(t) => t.backspace(doc),
            Self::Modify(t) => t.backspace(),
            Self::Opening(_) => {}
            Self::Sketch(t) => t.backspace(),
        }
    }

    pub fn escape(&mut self) -> bool {
        match self {
            Self::Wall(t) => t.escape(),
            Self::Modify(t) => t.escape(),
            // Every click is complete in itself, so there is nothing to step back from.
            Self::Opening(_) => false,
            // Esc never leaves a sketch, only Finish or Cancel.
            Self::Sketch(t) => {
                t.escape();
                true
            }
        }
    }

    pub fn restart(&mut self) {
        match self {
            Self::Wall(t) => t.restart(),
            Self::Modify(t) => t.restart(),
            Self::Opening(_) | Self::Sketch(_) => {}
        }
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        match self {
            Self::Wall(t) => t.override_snap(mode),
            Self::Modify(t) => t.override_snap(mode),
            Self::Opening(_) => {}
            Self::Sketch(t) => t.override_snap(mode),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Copy(bool),
    Constrain(bool),
    Disjoin(bool),
    Multiple(bool),
    PlaceCentre,
    Typed(String),
    Submitted,
}

pub fn update(tool: &mut ModifyTool, texts: &mut Texts, message: Message) {
    let settings = &mut tool.settings;
    match message {
        Message::Copy(on) => settings.copy = on,
        Message::Constrain(on) => settings.constrain = on,
        Message::Disjoin(on) => settings.disjoin = on,
        Message::Multiple(on) => settings.multiple = on,
        Message::PlaceCentre => tool.place_centre(),
        Message::Submitted => texts.clear(),
        Message::Typed(typed) => {
            if let Some(v) = tool_options::length_of(&typed).filter(|v| *v != 0.0) {
                settings.distance = v;
            }
            texts.insert(Field::Distance, typed);
        }
    }
}

pub fn strip<'a>(op: Op, settings: &ModifySettings, texts: &Texts) -> Element<'a, Message> {
    let check = |label, on, message: fn(bool) -> Message| {
        checkbox(on)
            .label(label)
            .size(14)
            .text_size(12)
            .on_toggle(message)
    };
    let moves = matches!(op, Op::Move | Op::Copy);
    row![]
        .push(
            op.can_copy()
                .then(|| check("Copy", settings.copy, Message::Copy)),
        )
        .push(moves.then(|| check("Constrain", settings.constrain, Message::Constrain)))
        .push((op == Op::Copy).then(|| check("Multiple", settings.multiple, Message::Multiple)))
        .push(
            matches!(op, Op::Move | Op::Offset | Op::Align)
                .then(|| check("Disjoin", settings.disjoin, Message::Disjoin)),
        )
        .push((op == Op::Offset).then(|| text("Distance").size(12)))
        .push((op == Op::Offset).then(|| {
            let input = tool_options::length(Field::Distance, settings.distance, texts)
                .on_input(Message::Typed)
                .on_submit(Message::Submitted);
            container(input).width(90)
        }))
        .push((op == Op::Rotate).then(|| {
            button(text("Place centre").size(12))
                .padding([4, 10])
                .style(button::subtle)
                .on_press(Message::PlaceCentre)
        }))
        .spacing(10)
        .align_y(Center)
        .into()
}
