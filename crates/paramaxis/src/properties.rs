//! The Properties palette: the selected element's parameters, grouped and editable.

use std::collections::BTreeMap;
use std::fmt;

use iced::widget::{
    checkbox, column, container, mouse_area, pick_list, row, rule, scrollable, text, text_input,
};
use iced::{Element, Fill, FillPortion};
use paramaxis_core::{
    BuiltIn, DataType, Document, ElementId, LocationLine, Parameter, ParameterGroup, ParameterId,
    Value,
};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone)]
pub enum Message {
    Typed(ParameterId, String),
    Submitted,
    /// The pointer left the palette, which applies edits as Enter does.
    Left,
    Chose(ParameterId, Value),
    TypeChose(ElementId),
}

/// Text typed but not yet applied.
pub type Drafts = BTreeMap<ParameterId, String>;

/// An entry in a dropdown of elements.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: Option<ElementId>,
    pub name: String,
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

pub fn view<'a>(
    doc: &'a Document,
    selected: Option<ElementId>,
    drafts: &'a Drafts,
) -> Element<'a, Message> {
    let Some(element) = selected else {
        return container(text("Select a wall to see its properties.").size(TEXT_SIZE))
            .padding(8)
            .into();
    };
    let mut rows = column![type_selector(doc, element)].spacing(3).padding(8);
    let mut group = None;
    for parameter in doc.parameters(element).unwrap_or_default() {
        if group != Some(parameter.group) {
            group = Some(parameter.group);
            let heading = text(heading(parameter.group)).style(text::primary);
            rows = rows.push(column![heading.size(13), rule::horizontal(1)].spacing(2));
        }
        let name = text(parameter.name.clone()).size(TEXT_SIZE);
        rows = rows.push(
            row![
                name.width(FillPortion(5)),
                container(editor(doc, &parameter, drafts)).width(FillPortion(6)),
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    }
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Message::Left)
        .into()
}

fn heading(group: ParameterGroup) -> &'static str {
    match group {
        ParameterGroup::Constraints => "Constraints",
        ParameterGroup::Construction => "Construction",
        ParameterGroup::Graphics => "Graphics",
        ParameterGroup::Structural => "Structural",
        ParameterGroup::Dimensions => "Dimensions",
        ParameterGroup::IdentityData => "Identity Data",
        ParameterGroup::Phasing => "Phasing",
        ParameterGroup::Other => "Other",
    }
}

fn type_selector(doc: &Document, element: ElementId) -> Element<'_, Message> {
    let choice = |id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    };
    let family = doc.family_of(element);
    let types: Vec<_> = family
        .map(|f| doc.types_of(f).into_iter().map(choice).collect())
        .unwrap_or_default();
    let current = doc.type_of(element).ok().map(choice);
    pick_list(types, current, |c| {
        Message::TypeChose(c.id.expect("types always have an id"))
    })
    .text_size(13)
    .width(Fill)
    .into()
}

fn editor<'a>(doc: &Document, p: &Parameter, drafts: &Drafts) -> Element<'a, Message> {
    let id = p.id;
    if p.read_only {
        return text(display(doc, p))
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into();
    }
    match (&p.value, id) {
        (Some(Value::YesNo(on)), _) => checkbox(*on)
            .size(14)
            .on_toggle(move |on| Message::Chose(id, Value::YesNo(on)))
            .into(),
        (Some(Value::Choice(current)), _) => {
            let options = LocationLine::ALL.map(|l| l.name().to_string());
            pick_list(options, Some(current.clone()), move |name| {
                Message::Chose(id, Value::Choice(name))
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill)
            .into()
        }
        (Some(Value::Element(current)), _) => {
            let options = levels(doc, id == BuiltIn::TopConstraint.into());
            let current = options.iter().find(|o| o.id == *current).cloned();
            pick_list(options, current, move |c| {
                Message::Chose(id, Value::Element(c.id))
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill)
            .into()
        }
        _ => {
            let shown = drafts.get(&id).cloned().unwrap_or_else(|| display(doc, p));
            text_input("", &shown)
                .id(p.name.clone())
                .size(TEXT_SIZE)
                .padding([2, 6])
                .on_input(move |typed| Message::Typed(id, typed))
                .on_submit(Message::Submitted)
                .into()
        }
    }
}

/// Every level as a choice, optionally after "Unconnected".
pub fn levels(doc: &Document, or_unconnected: bool) -> Vec<Choice> {
    let unconnected = or_unconnected.then(|| Choice {
        id: None,
        name: "Unconnected".into(),
    });
    let levels = doc.levels().into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    unconnected.into_iter().chain(levels).collect()
}

/// Enough places to be exact for real buildings, without trailing noise.
pub fn number(v: f64, unit: &str) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    format!("{rounded}{unit}")
}

fn display(doc: &Document, p: &Parameter) -> String {
    match &p.value {
        None | Some(Value::Element(None) | Value::Material(None)) => String::new(),
        Some(Value::Length(v)) => number(*v, " mm"),
        Some(Value::Area(v)) => number(v / 1e6, " m²"),
        Some(Value::Volume(v)) => number(v / 1e9, " m³"),
        Some(Value::Angle(v)) => number(v.to_degrees(), "°"),
        Some(Value::Number(v) | Value::Currency(v)) => number(*v, ""),
        Some(Value::Integer(v)) => v.to_string(),
        Some(Value::YesNo(v)) => if *v { "Yes" } else { "No" }.into(),
        Some(Value::Text(v) | Value::Url(v) | Value::Choice(v)) => v.clone(),
        Some(Value::Element(Some(id)) | Value::Material(Some(id))) => {
            doc.name(*id).unwrap_or_default().into()
        }
    }
}

/// Reads what was typed. Lengths are in millimetres unless `m` is given.
pub fn parse(data_type: DataType, typed: &str) -> Option<Value> {
    let typed = typed.trim();
    let number = |text: &str| text.trim().parse::<f64>().ok();
    Some(match data_type {
        DataType::Text => Value::Text(typed.into()),
        DataType::Url => Value::Url(typed.into()),
        DataType::Integer => Value::Integer(typed.parse().ok()?),
        DataType::Number => Value::Number(number(typed)?),
        DataType::Currency => Value::Currency(number(typed)?),
        DataType::Length => Value::Length(if let Some(mm) = typed.strip_suffix("mm") {
            number(mm)?
        } else if let Some(m) = typed.strip_suffix('m') {
            number(m)? * 1000.0
        } else {
            number(typed)?
        }),
        DataType::Area => Value::Area(number(typed.trim_end_matches("m²"))? * 1e6),
        DataType::Volume => Value::Volume(number(typed.trim_end_matches("m³"))? * 1e9),
        DataType::Angle => Value::Angle(number(typed.trim_end_matches('°'))?.to_radians()),
        DataType::YesNo | DataType::Material | DataType::Element | DataType::Choice => {
            return None;
        }
    })
}
