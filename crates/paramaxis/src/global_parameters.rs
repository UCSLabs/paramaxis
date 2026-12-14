//! The dialog for values of the project as a whole, which can drive
//! dimensions. Changes apply at once.

use std::collections::BTreeMap;

use iced::widget::{
    checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{DataType, Document, ElementId, GLOBAL_KINDS, Value};

use crate::app::App;
use crate::dialog::{action, main, title};
use crate::properties;
use crate::viewing::Named;

const TEXT_SIZE: f32 = 12.0;

/// What can be typed about one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    Name,
    Value,
    Formula,
}

#[derive(Debug, Clone)]
pub struct Draft {
    /// As typed, until Enter or the dialog closes.
    typed: BTreeMap<(ElementId, Slot), String>,
    name: String,
    kind: DataType,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            typed: BTreeMap::new(),
            name: String::new(),
            kind: DataType::Length,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Typed(ElementId, Slot, String),
    Enter,
    YesNo(ElementId, bool),
    NewName(String),
    NewKind(DataType),
    Add,
    Delete(ElementId),
    /// Selects the dimensions that one drives.
    Show(ElementId),
    Close,
}

impl App {
    pub fn update_global_parameters(&mut self, message: Message) {
        match message {
            Message::Help => {}
            Message::Typed(id, slot, typed) => {
                self.review.globals.typed.insert((id, slot), typed);
            }
            Message::NewName(name) => self.review.globals.name = name,
            Message::NewKind(kind) => self.review.globals.kind = kind,
            Message::Enter => drop(self.keep_globals()),
            Message::YesNo(id, on) => {
                self.keep_globals();
                self.change("Global Parameter", |t| {
                    t.set_global_value(id, Value::YesNo(on))
                });
            }
            Message::Add => {
                self.keep_globals();
                let Draft { name, kind, .. } = self.review.globals.clone();
                let mut is_made = false;
                self.change("Add Global Parameter", |t| {
                    t.add_global_parameter(name.trim(), Value::starting(kind))?;
                    is_made = true;
                    Ok(())
                });
                if is_made {
                    self.review.globals.name.clear();
                }
            }
            Message::Delete(id) => {
                self.review.globals.typed.retain(|(of, _), _| *of != id);
                self.keep_globals();
                self.change("Delete Global Parameter", |t| t.delete(id).map(drop));
            }
            Message::Show(id) => {
                self.keep_globals();
                let driven = self.doc.driven_by(id);
                self.review.page = None;
                self.set_selection(driven.into_iter().collect());
            }
            Message::Close => {
                if self.keep_globals() {
                    self.review.page = None;
                }
            }
        }
    }

    /// Keeps what has been typed, and gives whether all of it made sense.
    fn keep_globals(&mut self) -> bool {
        self.notice = None;
        for ((id, slot), typed) in std::mem::take(&mut self.review.globals.typed) {
            let typed = typed.trim().to_string();
            if typed == shown(&self.doc, id, slot) {
                continue;
            }
            match slot {
                Slot::Name => self.change("Rename Parameter", |t| t.rename(id, &typed)),
                Slot::Formula => {
                    let formula = (!typed.is_empty()).then_some(&*typed);
                    self.change("Parameter Formula", |t| t.set_formula(id, formula));
                }
                Slot::Value => {
                    let kind = self.doc.global_kind(id).unwrap_or(DataType::Text);
                    match properties::parse(kind, &typed) {
                        Some(value) => {
                            self.change("Global Parameter", |t| t.set_global_value(id, value));
                        }
                        None => self.notice = Some(format!("{typed:?} is not valid here")),
                    }
                }
            }
            if self.notice.is_some() {
                return false;
            }
        }
        true
    }
}

fn shown(doc: &Document, id: ElementId, slot: Slot) -> String {
    match slot {
        Slot::Name => doc.name(id).unwrap_or_default().into(),
        Slot::Value => properties::shown(doc, doc.global_value(id).ok().as_ref()),
        Slot::Formula => doc.formula(id).ok().flatten().unwrap_or_default().into(),
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |words: &'a str| text(words).size(TEXT_SIZE).style(text::secondary);
    let mut all = doc.global_parameters();
    all.sort_by_key(|id| doc.name(*id).unwrap_or_default().to_lowercase());
    let input = |id: ElementId, slot: Slot, what: &str| {
        let typed = draft.typed.get(&(id, slot)).cloned();
        let name = doc.name(id).unwrap_or_default();
        text_input("", &typed.unwrap_or_else(|| shown(doc, id, slot)))
            .id(format!("{name} {what}"))
            .size(TEXT_SIZE)
            .padding([3, 6])
            .width(FillPortion(3))
            .on_input(move |typed| Message::Typed(id, slot, typed))
            .on_submit(Message::Enter)
    };
    let rows = all.iter().map(|id| {
        let id = *id;
        let has_formula = matches!(doc.formula(id), Ok(Some(_)));
        let value: Element<'a, Message> = match doc.global_value(id) {
            Ok(Value::YesNo(on)) => container(
                checkbox(on)
                    .size(14)
                    .on_toggle_maybe((!has_formula).then_some(move |on| Message::YesNo(id, on))),
            )
            .width(FillPortion(3))
            .into(),
            // Its formula says what it is.
            _ if has_formula => text(shown(doc, id, Slot::Value))
                .size(TEXT_SIZE)
                .style(text::secondary)
                .width(FillPortion(3))
                .into(),
            _ => input(id, Slot::Value, "value").into(),
        };
        let drives = !doc.driven_by(id).is_empty();
        row![
            input(id, Slot::Name, "name"),
            value,
            input(id, Slot::Formula, "formula"),
            action("Show", drives.then_some(Message::Show(id))),
            action("Delete", Some(Message::Delete(id))),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    });
    let head = |words: &'a str| faint(words).width(FillPortion(3));
    let kinds = GLOBAL_KINDS.map(|k| Named(k, k.name().into()));
    let kind = Named(draft.kind, draft.kind.name().into());
    column![
        title(
            "Global Parameters",
            Some(Message::Close),
            Some(Message::Help)
        ),
        faint("Values for the whole project. To drive a dimension with a length, select the dimension and choose it in Properties."),
        row![
            head("Name"),
            head("Value"),
            head("Formula, which can use the others"),
            space().width(124),
        ]
        .spacing(6),
        scrollable(column(rows).spacing(6).width(Fill)).height(Fill),
        rule::horizontal(1),
        row![
            text_input("New parameter", &draft.name)
                .id("New parameter")
                .size(TEXT_SIZE)
                .padding([3, 6])
                .width(220)
                .on_input(Message::NewName)
                .on_submit(Message::Add),
            pick_list(kinds, Some(kind), |k| Message::NewKind(k.0))
                .text_size(TEXT_SIZE)
                .padding([3, 8]),
            action(
                "Add",
                (!draft.name.trim().is_empty()).then_some(Message::Add)
            ),
            space().width(Fill),
            main("Done", Some(Message::Close)),
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}
