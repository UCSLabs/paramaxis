//! The dialog for sorting the Project Browser into folders.

use std::fmt;

use iced::widget::{button, checkbox, column, pick_list, row, rule, scrollable, space, text};
use iced::{Center, Element, Fill};
use paramaxis_core::Document;
use paramaxis_core::browse::{
    Arrangement, Branch, BrowseRule, Fact, Grouping, Listed, Shelf, Test,
};

use crate::app::App;
use crate::dialog::{self, action};
use crate::dock::Panel;
use crate::elevation::Source;

const TEXT_SIZE: f32 = 12.0;

/// All the ways to sort, as far as they have been changed.
#[derive(Debug, Clone)]
pub struct Draft {
    shelf: Shelf,
    all: Vec<Arrangement>,
    /// Why it could not be kept.
    problem: Option<String>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            shelf: Shelf::Views,
            all: vec![],
            problem: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Shelf(Shelf),
    /// Sorts by one of them, or as usual.
    Use(Option<usize>),
    New,
    Delete,
    Name(String),
    RuleFact(usize, Option<Fact>),
    RuleTest(usize, Test),
    RuleText(usize, String),
    GroupBy(usize, Option<Fact>),
    Leading(usize, String),
    Sort(Fact),
    Descending(bool),
    Apply,
    Cancel,
}

impl Draft {
    pub fn new(doc: &Document, shelf: Shelf) -> Self {
        Self {
            shelf,
            all: doc.project().browsing,
            problem: None,
        }
    }

    fn here(&self) -> impl Iterator<Item = (usize, &Arrangement)> {
        let all = self.all.iter().enumerate();
        all.filter(|(_, a)| a.shelf == self.shelf)
    }

    fn current(&self) -> Option<&Arrangement> {
        self.here().find(|(_, a)| a.active).map(|(_, a)| a)
    }

    fn activate(&mut self, wanted: Option<usize>) {
        let shelf = self.shelf;
        let all = self.all.iter_mut().enumerate();
        for (i, one) in all.filter(|(_, a)| a.shelf == shelf) {
            one.active = wanted == Some(i);
        }
    }

    /// Makes a change that is not yet kept.
    fn update(&mut self, message: Message) {
        let shelf = self.shelf;
        self.problem = None;
        match message {
            Message::Shelf(shelf) => self.shelf = shelf,
            Message::Use(wanted) => self.activate(wanted),
            Message::New => {
                let mut names = (1..).map(|n| format!("My {} {n}", shelf.name().to_lowercase()));
                let name = names.find(|n| !self.here().any(|(_, a)| a.name == *n));
                let name = name.expect("there is always another number");
                self.all.push(Arrangement::new(shelf, &name));
                self.activate(Some(self.all.len() - 1));
            }
            Message::Delete => self.all.retain(|a| a.shelf != shelf || !a.active),
            Message::Apply | Message::Cancel => {}
            message => {
                let mut all = self.all.iter_mut();
                if let Some(one) = all.find(|a| a.shelf == shelf && a.active) {
                    change(one, message);
                }
            }
        }
    }
}

fn change(one: &mut Arrangement, message: Message) {
    match message {
        Message::Name(name) => one.name = name,
        Message::RuleFact(i, fact) => match (fact, one.rules.get_mut(i)) {
            (Some(fact), Some(rule)) => rule.fact = fact,
            (Some(fact), None) => one.rules.push(BrowseRule {
                fact,
                test: Test::Contains,
                text: String::new(),
            }),
            (None, Some(_)) => drop(one.rules.remove(i)),
            (None, None) => {}
        },
        Message::RuleTest(i, test) => {
            if let Some(rule) = one.rules.get_mut(i) {
                rule.test = test;
            }
        }
        Message::RuleText(i, text) => {
            if let Some(rule) = one.rules.get_mut(i) {
                rule.text = text;
            }
        }
        Message::GroupBy(i, by) => match (by, one.groups.get_mut(i)) {
            // How many characters count goes with what they are of.
            (Some(by), Some(group)) if group.by != by => *group = Grouping { by, leading: None },
            (Some(_), Some(_)) => {}
            (Some(by), None) => one.groups.push(Grouping { by, leading: None }),
            (None, Some(_)) => drop(one.groups.remove(i)),
            (None, None) => {}
        },
        Message::Leading(i, typed) => {
            if let Some(group) = one.groups.get_mut(i) {
                // Nothing typed, or nothing that makes sense, is all of them.
                group.leading = typed.trim().parse().ok().filter(|n| *n > 0);
            }
        }
        Message::Sort(fact) => one.sort = fact,
        Message::Descending(on) => one.descending = on,
        _ => {}
    }
}

impl App {
    pub fn update_browsing(&mut self, message: Message) {
        match message {
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                let project = paramaxis_core::ProjectInfo {
                    browsing: self.review.browsing.all.clone(),
                    ..self.doc.project()
                };
                self.notice = None;
                if project != self.doc.project() {
                    self.change("Browser Organisation", |t| t.set_project(project));
                }
                // What is wrong has to be put right first.
                match &self.notice {
                    None => self.review.page = None,
                    problem => self.review.browsing.problem = problem.clone(),
                }
            }
            message => self.review.browsing.update(message),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Pick<T>(T, String);

impl<T> fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

fn facts<'a>(
    all: &[(Fact, String)],
    current: Option<Fact>,
    message: impl Fn(Option<Fact>) -> Message + 'a,
) -> Element<'a, Message> {
    let mut choices = vec![Pick(None, "(none)".into())];
    choices.extend(all.iter().map(|(f, name)| Pick(Some(*f), name.clone())));
    let current = choices.iter().find(|c| c.0 == current).cloned();
    pick_list(choices, current, move |c| message(c.0))
        .text_size(TEXT_SIZE)
        .padding([3, 8])
        .width(170)
        .into()
}

fn input<'a>(
    id: String,
    value: &str,
    width: f32,
    message: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    iced::widget::text_input("", value)
        .id(id)
        .size(TEXT_SIZE)
        .padding([3, 8])
        .width(width)
        .on_input(message)
        .into()
}

/// What something listed opens, and what to call it.
pub fn opens(doc: &Document, listed: Listed) -> (Panel, String) {
    use paramaxis_core::Side;
    let panel = match listed {
        Listed::Plan(id) => Panel::Plan(id),
        Listed::Sheet(id) => Panel::Sheet(id),
        Listed::Schedule(id) => Panel::Schedule(id),
        Listed::Upright(None) => Panel::View,
        Listed::Upright(Some(Side::Model(id))) => Panel::Saved(id),
        Listed::Upright(Some(Side::Facing(f))) => Panel::Elevation(Source::Facing(f)),
        Listed::Upright(Some(Side::Section(id))) => Panel::Elevation(Source::Section(id)),
        Listed::Upright(Some(Side::Sheet(id))) => Panel::Sheet(id),
    };
    let name = match panel {
        Panel::Sheet(_) => panel.title(doc),
        _ => doc.fact(listed, Fact::Name),
    };
    (panel, name)
}

/// The name of a folder, which says so if it is for what has no value.
pub fn folder(name: &str) -> &str {
    if name.is_empty() { "(none)" } else { name }
}

fn preview<'a>(doc: &Document, branches: &[Branch], depth: f32) -> Vec<Element<'a, Message>> {
    let mut out = vec![];
    for branch in branches {
        let (name, inside) = match branch {
            Branch::Folder(name, inside) => (format!("▾ {}", folder(name)), &inside[..]),
            Branch::Item(listed) => (opens(doc, *listed).1, &[][..]),
        };
        let line = row![space().width(depth * 14.0), text(name).size(TEXT_SIZE)];
        out.push(line.into());
        out.extend(preview(doc, inside, depth + 1.0));
    }
    out
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary);
    let shelves = Shelf::ALL.into_iter().map(|shelf| {
        button(text(shelf.name()).size(TEXT_SIZE))
            .padding([5, 14])
            .style(crate::ribbon::flat(shelf == draft.shelf))
            .on_press(Message::Shelf(shelf))
            .into()
    });
    let mut choices = vec![Pick(None, "As usual".into())];
    let all = draft.here();
    choices.extend(all.map(|(i, a)| Pick(Some(i), a.name.clone())));
    let used = draft.here().find(|(_, a)| a.active).map(|(i, _)| i);
    let used = choices.iter().find(|c| c.0 == used).cloned();
    let which = pick_list(choices, used, |c| Message::Use(c.0))
        .text_size(TEXT_SIZE)
        .padding([4, 8])
        .width(220);
    let current = draft.current();
    let top = row![
        faint("Sort by"),
        which,
        action("New", Some(Message::New)),
        action("Delete", current.map(|_| Message::Delete)),
    ]
    .spacing(8)
    .align_y(Center);

    let body: Element<'a, Message> = match current {
        None => column![faint(
            "Sorted as usual. Press New to filter, group and sort it another way."
        )]
        .height(Fill)
        .into(),
        Some(one) => {
            let known = doc.facts_for(one.shelf);
            let tests = Test::ALL.map(|t| Pick(t, t.name().into()));
            let rules = (0..Arrangement::MOST_RULES).take(one.rules.len() + 1);
            let rules = rules.map(|i| {
                let rule = one.rules.get(i);
                let fact = facts(&known, rule.map(|r| r.fact), move |f| {
                    Message::RuleFact(i, f)
                });
                let rest = rule.map(|r| {
                    let test = Pick(r.test, r.test.name().into());
                    let test = pick_list(tests.clone(), Some(test), move |t| {
                        Message::RuleTest(i, t.0)
                    });
                    let id = format!("rule {i}");
                    let text = input(id, &r.text, 110.0, move |t| Message::RuleText(i, t));
                    row![test.text_size(TEXT_SIZE).padding([3, 8]).width(130)]
                        .push(r.test.needs_text().then_some(text))
                        .spacing(6)
                });
                row![fact].push(rest).spacing(6).into()
            });
            let groups = (0..Arrangement::MOST_GROUPS).take(one.groups.len() + 1);
            let groups = groups.map(|i| {
                let group = one.groups.get(i);
                let by = facts(&known, group.map(|g| g.by), move |f| Message::GroupBy(i, f));
                let leading = group.map(|g| {
                    let count = g.leading.map(|n| n.to_string()).unwrap_or_default();
                    let id = format!("leading {i}");
                    let count = input(id, &count, 44.0, move |t| Message::Leading(i, t));
                    row![faint("by the first"), count, faint("characters")]
                        .spacing(6)
                        .align_y(Center)
                });
                row![by].push(leading).spacing(8).align_y(Center).into()
            });
            let sorts = known.iter().map(|(f, name)| Pick(*f, name.clone()));
            let sorts: Vec<_> = sorts.collect();
            let sort = sorts.iter().find(|s| s.0 == one.sort).cloned();
            let sort = pick_list(sorts, sort, |c| Message::Sort(c.0))
                .text_size(TEXT_SIZE)
                .padding([3, 8])
                .width(170);
            let down = checkbox(one.descending)
                .label("Last first")
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(Message::Descending);
            let name = input("arrangement".into(), &one.name, 220.0, Message::Name);
            let settings = column![
                row![faint("Name"), name].spacing(8).align_y(Center),
                text("Show only where").size(13),
                column(rules).spacing(5),
                text("Put in folders by").size(13),
                column(groups).spacing(5),
                faint("Leave the number empty to go by the whole of it."),
                text("Then sort by").size(13),
                row![sort, down].spacing(10).align_y(Center),
            ]
            .spacing(8);
            let shown = doc.arranged(one);
            let shown = match shown.is_empty() {
                true => vec![faint("Nothing passes.").into()],
                false => preview(doc, &shown, 0.0),
            };
            let shown = column![
                faint("What it will look like"),
                scrollable(column(shown).spacing(3).width(Fill)).height(Fill),
            ]
            .spacing(6)
            .width(Fill);
            row![scrollable(settings).width(450).height(Fill), shown]
                .spacing(16)
                .height(Fill)
                .into()
        }
    };
    column![
        dialog::title(
            "Browser Organisation",
            Some(Message::Cancel),
            Some(Message::Help)
        ),
        row(shelves).spacing(4),
        rule::horizontal(1),
        top,
        body,
        row![
            text(draft.problem.as_deref().unwrap_or_default())
                .size(TEXT_SIZE)
                .style(text::danger)
                .width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("OK", Some(Message::Apply)),
        ]
        .spacing(8),
    ]
    .spacing(10)
    .into()
}
