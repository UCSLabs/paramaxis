//! The dialog for values of the project as a whole, which can drive
//! dimensions. Changes apply at once.

use std::collections::BTreeMap;

use iced::widget::{
    checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{DataType, Document, ElementId, GLOBAL_KINDS, ParameterGroup, Value};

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
    /// Only those with this in their names are shown.
    sought: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            typed: BTreeMap::new(),
            name: String::new(),
            kind: DataType::Length,
            sought: String::new(),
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
    Sought(String),
    Group(ElementId, ParameterGroup),
    /// Up or down one place under its heading.
    Move(ElementId, bool),
    /// By name, from the end if `true`.
    Sort(bool),
    /// Selects the dimensions that one drives, or that it takes its length from.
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
            Message::Sought(sought) => self.review.globals.sought = sought,
            Message::Group(id, group) => {
                self.keep_globals();
                self.change("Parameter Heading", |t| t.set_global_group(id, group));
            }
            Message::Move(id, up) => {
                self.keep_globals();
                self.change("Move Parameter", |t| t.move_global(id, up));
            }
            Message::Sort(descending) => {
                self.keep_globals();
                self.change("Sort Parameters", |t| t.sort_globals(descending));
            }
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
                let mut driven = self.doc.driven_by(id);
                driven.extend(self.doc.reported_by(id));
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
    let all = doc.global_parameters();
    let sought = draft.sought.trim().to_lowercase();
    let group = |id: &ElementId| doc.global_group(*id).unwrap_or(ParameterGroup::Other);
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
    let mut rows: Vec<Element<'a, Message>> = vec![];
    let mut last = None;
    for (i, id) in all.iter().enumerate() {
        let name = doc.name(*id).unwrap_or_default().to_lowercase();
        if !name.contains(&sought) {
            continue;
        }
        let under = group(id);
        if last != Some(under) {
            last = Some(under);
            rows.push(text(under.name()).size(13).style(text::primary).into());
        }
        // Places mean nothing while some are not shown.
        let beside = |j: Option<usize>| {
            let other = j.and_then(|j| all.get(j));
            sought.is_empty() && other.is_some_and(|o| group(o) == under)
        };
        let (up, down) = (beside(i.checked_sub(1)), beside(Some(i + 1)));
        let id = *id;
        let is_told = doc.reported_by(id).is_some();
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
            _ if has_formula || is_told => text(shown(doc, id, Slot::Value))
                .size(TEXT_SIZE)
                .style(text::secondary)
                .width(FillPortion(3))
                .into(),
            _ => input(id, Slot::Value, "value").into(),
        };
        let drives = is_told || !doc.driven_by(id).is_empty();
        let formula: Element<'a, Message> = match is_told {
            true => faint("How long a dimension is")
                .width(FillPortion(3))
                .into(),
            false => input(id, Slot::Formula, "formula").into(),
        };
        let groups = ParameterGroup::OPEN.map(|g| Named(g, g.name().into()));
        let line = row![
            input(id, Slot::Name, "name"),
            value,
            formula,
            pick_list(groups, Some(Named(under, under.name().into())), move |g| {
                Message::Group(id, g.0)
            })
            .text_size(TEXT_SIZE)
            .padding([3, 6])
            .width(130),
            action("↑", up.then_some(Message::Move(id, true))),
            action("↓", down.then_some(Message::Move(id, false))),
            action("Show", drives.then_some(Message::Show(id))),
            action("Delete", Some(Message::Delete(id))),
        ]
        .spacing(6)
        .align_y(Center);
        rows.push(line.into());
    }
    let head = |words: &'a str| faint(words).width(FillPortion(3));
    let kinds = GLOBAL_KINDS.map(|k| Named(k, k.name().into()));
    let kind = Named(draft.kind, draft.kind.name().into());
    column![
        title(
            "Global Parameters",
            Some(Message::Close),
            Some(Message::Help)
        ),
        faint("Values for the whole project. To drive a dimension with a length, or have it say how long one is, select the dimension and choose it in Properties."),
        row![
            text_input("Find a parameter", &draft.sought)
                .id("Find a parameter")
                .size(TEXT_SIZE)
                .padding([3, 6])
                .width(220)
                .on_input(Message::Sought),
            space().width(Fill),
            action("Sort A–Z", (all.len() > 1).then_some(Message::Sort(false))),
            action("Sort Z–A", (all.len() > 1).then_some(Message::Sort(true))),
        ]
        .spacing(8)
        .align_y(Center),
        row![
            head("Name"),
            head("Value"),
            head("Formula, which can use the others"),
            faint("Heading").width(130),
            space().width(192),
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
