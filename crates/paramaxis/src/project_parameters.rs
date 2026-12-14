//! The dialog for parameters that the project gives to whole categories.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion, Task};
use paramaxis_core::{
    Category, DataType, Document, ElementId, MOST_ABOUT, NewParameter, ParameterGroup,
    ParameterScope, ProjectParameter, SharedGuid,
};
use paramaxis_exchange::{Definition, DefinitionChange};

use crate::app::{App, Message as AppMessage};
use crate::dialog::{action, main, title};
use crate::review;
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
    /// What is in the shared file, while that is listed instead.
    file: Option<Vec<Definition>>,
    path: Option<PathBuf>,
    /// A heading of the file, as it is typed.
    heading: String,
    /// Whether taking one out of the file has been asked for once.
    sure: bool,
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
                shared: None,
                about: String::new(),
            },
            search: String::new(),
            among: String::new(),
            file: None,
            path: None,
            heading: String::new(),
            sure: false,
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
    About(String),
    Kind(DataType),
    Scope(ParameterScope),
    Group(ParameterGroup),
    Has(Category, bool),
    /// Ticks or clears every category that is listed.
    All(bool),
    /// Adds it, or keeps the changes to it.
    Keep,
    Delete,
    /// Lists those of the project, or those in the shared file.
    FromFile(bool),
    /// Asks which shared file to use.
    Find,
    /// Asks where to make one.
    Make,
    Found(Result<Option<PathBuf>, String>),
    /// Takes one that the file defines.
    Take(SharedGuid),
    /// Puts the one that is chosen into the file.
    Share,
    Heading(String),
    /// Puts the one that is chosen under the heading that was typed.
    Move,
    /// Calls the heading that it is under that instead.
    Retitle,
    /// Asks whether to take it out of the file, and then does.
    TakeOut,
    Close,
}

fn read(path: &Path) -> Result<Vec<Definition>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    paramaxis_exchange::read_definitions(&bytes)
}

fn found(task: Task<Result<Option<PathBuf>, String>>) -> Task<AppMessage> {
    task.map(|file| AppMessage::Review(review::Message::Parameters(Message::Found(file))))
}

impl App {
    pub fn update_project_parameters(&mut self, message: Message) -> Task<AppMessage> {
        self.notice = None;
        let draft = &mut self.review.parameters;
        let sure = std::mem::take(&mut draft.sure);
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
                let (file, path) = (draft.file.take(), draft.path.take());
                *draft = Draft {
                    search,
                    file,
                    path,
                    ..Draft::default()
                };
            }
            Message::Name(name) => draft.now.name = name,
            Message::About(about) => {
                draft.now.about = about.chars().take(MOST_ABOUT).collect();
            }
            Message::Kind(kind) => draft.now.data_type = kind,
            Message::Scope(scope) => {
                draft.now.scope = scope;
                let open = |c: &Category| is_open(*c, scope);
                draft.now.categories.retain(open);
            }
            Message::Group(group) => draft.now.group = group,
            Message::Has(category, on) => draft.has(category, on),
            Message::All(on) => {
                for category in listed(&draft.among, draft.now.scope) {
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
            Message::FromFile(false) => draft.file = None,
            Message::FromFile(true) => self.list_shared_file(),
            Message::Find => {
                let dialog = rfd::AsyncFileDialog::new().add_filter("Shared parameters", &["txt"]);
                return found(Task::future(async move {
                    let file = dialog.pick_file().await;
                    Ok(file.map(|f| f.path().to_path_buf()))
                }));
            }
            Message::Make => {
                let empty = paramaxis_exchange::no_definitions();
                let name = "Shared parameters".to_string();
                return found(crate::sheet::save(name, "Shared parameters", "txt", empty));
            }
            Message::Found(Ok(None)) => {}
            Message::Found(Ok(Some(path))) => {
                // One that cannot be read does not take the place of one that can.
                match read(&path) {
                    Ok(all) => {
                        draft.file = Some(all);
                        draft.path = Some(path.clone());
                        self.preferences.shared = Some(path);
                        self.preferences.save();
                    }
                    Err(problem) => self.notice = Some(format!("Not used: {problem}.")),
                }
            }
            Message::Found(Err(problem)) => self.notice = Some(format!("Not made: {problem}")),
            Message::Take(guid) => self.take_shared(guid),
            Message::Share => self.share_parameter(),
            Message::Heading(typed) => draft.heading = typed,
            Message::Move => {
                let to = draft.heading.clone();
                self.change_file(|one| DefinitionChange::Move(one.guid, to));
            }
            Message::Retitle => {
                let to = draft.heading.clone();
                let from = |one: &Definition| one.group.clone();
                self.change_file(|one| DefinitionChange::Retitle {
                    from: from(one),
                    to,
                });
            }
            Message::TakeOut if !sure => draft.sure = true,
            Message::TakeOut => self.change_file(|one| DefinitionChange::Remove(one.guid)),
            Message::Close => self.review.page = None,
        }
        Task::none()
    }

    fn list_shared_file(&mut self) {
        let Some(path) = &self.preferences.shared else {
            self.review.parameters.file = Some(vec![]);
            return;
        };
        let all = read(path).unwrap_or_else(|problem| {
            let path = path.display();
            self.notice = Some(format!("{path} was not read: {problem}."));
            vec![]
        });
        self.review.parameters.path = self.preferences.shared.clone();
        self.review.parameters.file = Some(all);
    }

    /// Changes the shared file, as it is by now, about the one that is chosen.
    fn change_file(&mut self, change: impl FnOnce(&Definition) -> DefinitionChange) {
        let draft = &self.review.parameters;
        let (Some(one), Some(path)) = (draft.in_file(), draft.path.clone()) else {
            return;
        };
        let change = change(one);
        let changed = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| paramaxis_exchange::with_change(&bytes, &change))
            .and_then(|bytes| crate::files::write(&path, bytes).map_err(|e| e.to_string()));
        if let Err(problem) = changed {
            self.notice = Some(format!("The file was not changed: {problem}."));
            return;
        }
        self.list_shared_file();
        let draft = &mut self.review.parameters;
        match draft.in_file() {
            Some(one) => draft.heading = one.group.clone(),
            None if draft.chosen.is_none() => {
                draft.now = Draft::default().now;
            }
            None => {}
        }
    }

    /// Gets ready to add one that the file defines, or chooses it if the
    /// project has it.
    fn take_shared(&mut self, guid: SharedGuid) {
        let draft = &mut self.review.parameters;
        let mut all = draft.file.iter().flatten();
        let Some(one) = all.find(|d| d.guid == guid) else {
            return;
        };
        let Some(data_type) = one.kind else {
            return;
        };
        draft.heading = one.group.clone();
        let here = self.doc.project_parameters().into_iter();
        let mut here = here.filter_map(|id| Some((id, self.doc.project_parameter(id).ok()?)));
        match here.find(|(_, p)| p.shared == Some(guid)) {
            Some((id, now)) => (draft.chosen, draft.now) = (Some(id), now),
            None => {
                draft.chosen = None;
                draft.now = ProjectParameter {
                    name: one.name.clone(),
                    data_type,
                    shared: Some(guid),
                    about: one.about.chars().take(MOST_ABOUT).collect(),
                    // Often the next one is for the same things.
                    ..draft.now.clone()
                };
            }
        }
    }

    /// Puts the one that is chosen into the shared file, and from then on it
    /// is the same one as there.
    fn share_parameter(&mut self) {
        let Some(id) = self.review.parameters.chosen else {
            return;
        };
        let Some(path) = self.preferences.shared.clone() else {
            self.review.parameters.file = Some(vec![]);
            self.notice = Some("Choose or make a shared file first.".into());
            return;
        };
        let Ok(now) = self.doc.project_parameter(id) else {
            return;
        };
        let shared = self.put_in_file(&path, &now);
        match shared {
            Ok(guid) => {
                if now.shared != Some(guid) {
                    self.change("Share Parameter", |t| {
                        let shared = Some(guid);
                        t.edit_project_parameter(
                            id,
                            ProjectParameter {
                                shared,
                                ..now.clone()
                            },
                        )
                    });
                }
                if let Ok(now) = self.doc.project_parameter(id) {
                    self.review.parameters.now = now;
                }
                if self.notice.is_none() {
                    let file = path.file_name().unwrap_or_default().display();
                    self.notice = Some(format!("{} is in {file}.", now.name));
                }
            }
            Err(problem) => self.notice = Some(format!("Not shared: {problem}.")),
        }
    }

    /// Gives what it is known by there.
    fn put_in_file(&self, path: &Path, now: &ProjectParameter) -> Result<SharedGuid, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let there = paramaxis_exchange::read_definitions(&bytes)?;
        let twin = there.iter().find(|d| d.name == now.name);
        if let (None, Some(twin)) = (now.shared, twin)
            && twin.kind == Some(now.data_type)
        {
            return Ok(twin.guid);
        }
        let guid = match now.shared {
            Some(guid) => guid,
            None => {
                let mut bits = [0; 16];
                getrandom::fill(&mut bits).map_err(|e| e.to_string())?;
                SharedGuid::random(bits)
            }
        };
        let new = Definition {
            guid,
            name: now.name.clone(),
            kind: Some(now.data_type),
            holds: String::new(),
            group: now.group.name().into(),
            about: now.about.clone(),
        };
        let more = paramaxis_exchange::with_definition(&bytes, &new)?;
        if more != bytes {
            crate::files::write(path, more).map_err(|e| e.to_string())?;
        }
        Ok(guid)
    }

    fn keep_project_parameter(&mut self) {
        let Draft { chosen, now, .. } = self.review.parameters.clone();
        let now = ProjectParameter {
            name: now.name.trim().into(),
            about: now.about.trim().into(),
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
                    shared: now.shared,
                    about: now.about.clone(),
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
    /// The one that is chosen, as the shared file has it.
    fn in_file(&self) -> Option<&Definition> {
        let guid = self.now.shared?;
        self.file.iter().flatten().find(|d| d.guid == guid)
    }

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

/// Views, sheets and schedules are of no type.
fn is_open(category: Category, scope: ParameterScope) -> bool {
    scope == ParameterScope::Instance || !category.is_listed()
}

fn listed(among: &str, scope: ParameterScope) -> Vec<Category> {
    let mut all: Vec<_> = ProjectParameter::open_to()
        .filter(|c| is_open(*c, scope) && matches(c.name(), among))
        .collect();
    all.sort_by_key(|c| c.name());
    all
}

/// Those in the shared file, under their headings there.
fn from_file<'a>(
    doc: &'a Document,
    draft: &'a Draft,
    defined: &'a [Definition],
) -> iced::widget::Column<'a, Message> {
    let here: BTreeSet<_> = doc
        .project_parameters()
        .into_iter()
        .filter_map(|id| doc.project_parameter(id).ok()?.shared)
        .collect();
    let mut groups: Vec<&str> = vec![];
    for one in defined {
        if !groups.contains(&one.group.as_str()) {
            groups.push(&one.group);
        }
    }
    let mut list = column![].spacing(2);
    for group in groups {
        let under = defined.iter().filter(|d| d.group == group);
        let mut under = under.filter(|d| matches(&d.name, &draft.search)).peekable();
        if under.peek().is_none() {
            continue;
        }
        list = list.push(text(group).size(TEXT_SIZE).style(text::secondary));
        for one in under {
            let says = match (one.kind, here.contains(&one.guid)) {
                (None, _) => format!(
                    "{} ({}, not known here)",
                    one.name,
                    one.holds.to_lowercase()
                ),
                (_, true) => format!("{} ✓", one.name),
                _ => one.name.clone(),
            };
            let style = match draft.now.shared == Some(one.guid) {
                true => button::primary,
                false => button::text,
            };
            list = list.push(
                button(text(says).size(TEXT_SIZE))
                    .width(Fill)
                    .padding([3, 8])
                    .style(style)
                    .on_press_maybe(one.kind.map(|_| Message::Take(one.guid))),
            );
        }
    }
    list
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
    let is_file = draft.file.is_some();
    if let Some(defined) = &draft.file {
        list = from_file(doc, draft, defined);
    }
    let tab = |label, on: bool, file| {
        button(text(label).size(TEXT_SIZE))
            .padding([3, 8])
            .style(if on { button::primary } else { button::text })
            .on_press(Message::FromFile(file))
    };
    let below = match is_file {
        true => row![
            action("Choose file…", Some(Message::Find)),
            action("New file…", Some(Message::Make)),
        ],
        false => row![
            action("New", draft.chosen.map(|_| Message::New)),
            action("Delete", draft.chosen.map(|_| Message::Delete)),
        ],
    };
    let which = is_file.then(|| match &draft.path {
        Some(path) => text(path.display().to_string()),
        None => {
            text("A text file of parameters that many projects use. Choose yours, or make one.")
        }
    });
    let about_file = draft.in_file().map(|one| {
        let typed = draft.heading.trim();
        let is_new = !typed.is_empty() && typed != one.group;
        column![
            input("Heading in the file", &draft.heading).on_input(Message::Heading),
            row![
                action("Move to it", is_new.then_some(Message::Move)),
                action("Rename heading", is_new.then_some(Message::Retitle)),
            ]
            .spacing(6),
            action(
                match draft.sure {
                    true => "Take it out for everyone?",
                    false => "Take out of file",
                },
                Some(Message::TakeOut)
            ),
        ]
        .spacing(6)
    });
    let left = column![
        row![
            tab("This project", !is_file, false),
            tab("Shared file", is_file, true)
        ]
        .spacing(4),
        which.map(|t| t.size(TEXT_SIZE).style(text::secondary)),
        input("Find a parameter", &draft.search).on_input(Message::Search),
        scrollable(list).height(Fill),
        about_file,
        below.spacing(6),
    ]
    .spacing(8);

    let now = &draft.now;
    let field = |label: &'a str, input: Element<'a, Message>| {
        row![text(label).size(TEXT_SIZE).width(90), input]
            .spacing(6)
            .align_y(Center)
    };
    // Other projects know a shared one by its name, and by what it holds.
    let name: Element<'a, Message> = match now.shared {
        Some(_) => text(&now.name).size(TEXT_SIZE).into(),
        None => input("Parameter name", &now.name)
            .on_input(Message::Name)
            .on_submit(Message::Keep)
            .into(),
    };
    // These are settled when it is made.
    let kind: Element<'a, Message> = match (draft.chosen, now.shared) {
        (Some(_), _) | (_, Some(_)) => text(now.data_type.name()).size(TEXT_SIZE).into(),
        (None, None) => {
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
    let categories = listed(&draft.among, now.scope).into_iter().map(|category| {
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
        field("Name", name),
        field("Holds", kind),
        field("A value for", scope),
        field("Listed under", group.into()),
        field(
            "What it is for",
            input("Shown beside it in Properties", &now.about)
                .on_input(Message::About)
                .on_submit(Message::Keep)
                .into()
        ),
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
            action(
                "Put in shared file",
                (draft.chosen.is_some() && !changed).then_some(Message::Share)
            ),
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
        faint("Your own, for everything in the categories you choose. They show in Properties and can be put in schedules and tags. The browser can be sorted by those of views, sheets and schedules."),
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
