//! The dialog for parameters that the project gives to whole categories.

use std::collections::BTreeSet;

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{
    Category, DataType, Document, ElementId, NewParameter, ParameterGroup, ParameterScope,
    ProjectParameter,
};

use crate::app::App;
use crate::dialog::{action, main, title};
use crate::viewing::Named;

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone)]
pub struct Draft {
    /// The one being changed, or none for a new one.
    chosen: Option<ElementId>,
    /// As it will be once that is asked for.
    now: ProjectParameter,
    search: String,
    /// Narrows the list of categories.
    among: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            chosen: None,
            now: ProjectParameter {
                name: String::new(),
                data_type: DataType::Text,
                scope: ParameterScope::Instance,
                group: ParameterGroup::IdentityData,
                categories: BTreeSet::new(),
            },
            search: String::new(),
            among: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Search(String),
    Among(String),
    Choose(ElementId),
    New,
    Name(String),
    Kind(DataType),
    Scope(ParameterScope),
    Group(ParameterGroup),
    Has(Category, bool),
    /// Ticks or clears every category that is listed.
    All(bool),
    /// Adds it, or keeps the changes to it.
    Keep,
    Delete,
    Close,
}

impl App {
    pub fn update_project_parameters(&mut self, message: Message) {
        self.notice = None;
        let draft = &mut self.review.parameters;
        match message {
            Message::Help => {}
            Message::Search(typed) => draft.search = typed,
            Message::Among(typed) => draft.among = typed,
            Message::Choose(id) => {
                if let Ok(now) = self.doc.project_parameter(id) {
                    draft.chosen = Some(id);
                    draft.now = now;
                }
            }
            Message::New => {
                let search = std::mem::take(&mut draft.search);
                *draft = Draft {
                    search,
                    ..Draft::default()
                };
            }
            Message::Name(name) => draft.now.name = name,
            Message::Kind(kind) => draft.now.data_type = kind,
            Message::Scope(scope) => draft.now.scope = scope,
            Message::Group(group) => draft.now.group = group,
            Message::Has(category, on) => draft.has(category, on),
            Message::All(on) => {
                for category in listed(&draft.among) {
                    draft.has(category, on);
                }
            }
            Message::Keep => self.keep_project_parameter(),
            Message::Delete => {
                if let Some(id) = draft.chosen {
                    self.change("Delete Parameter", |t| t.delete(id).map(drop));
                    if self.doc.project_parameter(id).is_err() {
                        self.review.parameters = Draft::default();
                    }
                }
            }
            Message::Close => self.review.page = None,
        }
    }

    fn keep_project_parameter(&mut self) {
        let Draft { chosen, now, .. } = self.review.parameters.clone();
        let now = ProjectParameter {
            name: now.name.trim().into(),
            ..now
        };
        let mut kept = None;
        match chosen {
            Some(id) => self.change("Edit Parameter", |t| {
                t.edit_project_parameter(id, now)?;
                kept = Some(id);
                Ok(())
            }),
            None => self.change("Add Parameter", |t| {
                let def = NewParameter {
                    group: now.group,
                    ..NewParameter::new(&now.name, now.data_type, now.scope)
                };
                let categories: Vec<_> = now.categories.iter().copied().collect();
                kept = Some(t.add_project_parameter(def, &categories)?);
                Ok(())
            }),
        };
        if let Some(id) = kept
            && let Ok(now) = self.doc.project_parameter(id)
        {
            self.review.parameters.chosen = Some(id);
            self.review.parameters.now = now;
        }
    }
}

impl Draft {
    fn has(&mut self, category: Category, on: bool) {
        match on {
            true => self.now.categories.insert(category),
            false => self.now.categories.remove(&category),
        };
    }
}

/// Whether a name has what was typed in it.
fn matches(name: &str, typed: &str) -> bool {
    name.to_lowercase().contains(&typed.trim().to_lowercase())
}

fn listed(among: &str) -> Vec<Category> {
    let mut all: Vec<_> = ProjectParameter::open_to()
        .filter(|c| matches(c.name(), among))
        .collect();
    all.sort_by_key(|c| c.name());
    all
}

fn scope_name(scope: ParameterScope) -> &'static str {
    match scope {
        ParameterScope::Instance => "Each element",
        ParameterScope::Type => "Each type",
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |words: &'a str| text(words).size(TEXT_SIZE).style(text::secondary);
    let input = |hint: &'static str, value: &'a str| {
        text_input(hint, value)
            .id(hint)
            .size(TEXT_SIZE)
            .padding([3, 6])
    };
    let all = doc.project_parameters();
    let mut list = column![].spacing(2);
    for id in all {
        let Ok(name) = doc.name(id) else { continue };
        if !matches(name, &draft.search) {
            continue;
        }
        let style = match draft.chosen == Some(id) {
            true => button::primary,
            false => button::text,
        };
        list = list.push(
            button(text(name).size(TEXT_SIZE))
                .width(Fill)
                .padding([3, 8])
                .style(style)
                .on_press(Message::Choose(id)),
        );
    }
    let left = column![
        input("Find a parameter", &draft.search).on_input(Message::Search),
        scrollable(list).height(Fill),
        row![
            action("New", draft.chosen.map(|_| Message::New)),
            action("Delete", draft.chosen.map(|_| Message::Delete)),
        ]
        .spacing(6),
    ]
    .spacing(8);

    let now = &draft.now;
    let field = |label: &'a str, input: Element<'a, Message>| {
        row![text(label).size(TEXT_SIZE).width(90), input]
            .spacing(6)
            .align_y(Center)
    };
    let name = input("Parameter name", &now.name)
        .on_input(Message::Name)
        .on_submit(Message::Keep);
    // These are settled when it is made.
    let kind: Element<'a, Message> = match draft.chosen {
        Some(_) => text(now.data_type.name()).size(TEXT_SIZE).into(),
        None => {
            let kinds = ProjectParameter::KINDS.map(|k| Named(k, k.name().into()));
            let current = Named(now.data_type, now.data_type.name().into());
            pick_list(kinds, Some(current), |k| Message::Kind(k.0))
                .text_size(TEXT_SIZE)
                .padding([3, 8])
                .into()
        }
    };
    let scope: Element<'a, Message> = match draft.chosen {
        Some(_) => text(scope_name(now.scope)).size(TEXT_SIZE).into(),
        None => {
            let scopes = [ParameterScope::Instance, ParameterScope::Type];
            let scopes = scopes.map(|s| Named(s, scope_name(s).into()));
            let current = Named(now.scope, scope_name(now.scope).into());
            pick_list(scopes, Some(current), |s| Message::Scope(s.0))
                .text_size(TEXT_SIZE)
                .padding([3, 8])
                .into()
        }
    };
    let groups = ParameterGroup::OPEN.map(|g| Named(g, g.name().into()));
    let group = Named(now.group, now.group.name().into());
    let group = pick_list(groups, Some(group), |g| Message::Group(g.0))
        .text_size(TEXT_SIZE)
        .padding([3, 8]);
    let categories = listed(&draft.among).into_iter().map(|category| {
        checkbox(now.categories.contains(&category))
            .label(category.name())
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(move |on| Message::Has(category, on))
            .into()
    });
    let (keep, changed) = match draft.chosen {
        Some(id) => (
            "Keep changes",
            doc.project_parameter(id).is_ok_and(|old| old != *now),
        ),
        None => ("Add", true),
    };
    let ready = changed && !now.name.trim().is_empty() && !now.categories.is_empty();
    let right = column![
        field("Name", name.into()),
        field("Holds", kind),
        field("A value for", scope),
        field("Listed under", group.into()),
        row![
            input("Find a category", &draft.among).on_input(Message::Among),
            action("All", Some(Message::All(true))),
            action("None", Some(Message::All(false))),
        ]
        .spacing(6)
        .align_y(Center),
        scrollable(column(categories).spacing(4).width(Fill)).height(Fill),
        faint("Anything in a category that is cleared loses its value."),
        row![
            space().width(Fill),
            action(keep, ready.then_some(Message::Keep))
        ],
    ]
    .spacing(8);
    column![
        title(
            "Project Parameters",
            Some(Message::Close),
            Some(Message::Help)
        ),
        faint("Your own, for everything in the categories you choose. They show in Properties and can be put in schedules."),
        row![
            container(left).width(FillPortion(2)).height(Fill),
            rule::vertical(1),
            container(right).width(FillPortion(3)).height(Fill),
        ]
        .spacing(12)
        .height(Fill),
        row![
            space().width(Fill),
            main("Done", Some(Message::Close))
        ],
    ]
    .spacing(10)
    .into()
}
