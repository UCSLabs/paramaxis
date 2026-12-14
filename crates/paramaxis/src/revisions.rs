//! The dialog for the project's revisions, and what a cloud and a sheet have to
//! choose from them.

use std::fmt;

use iced::widget::{
    button, checkbox, column, container, pick_list, row, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill};
use paramaxis_core::{CloudShow, Document, Numbering, Revision, Revisions, Sheet};

use crate::app::App;
use crate::dialog::{self, action};

const TEXT_SIZE: f32 = 12.0;

/// The list as it has been changed, but not yet kept.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    list: Revisions,
    selected: Option<usize>,
    /// Which have become part of which.
    merged: Vec<(u32, u32)>,
    /// Whether it shows the ways of numbering instead.
    numbering: bool,
    /// The lists of their own that those have, as typed.
    lists: Vec<String>,
    problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Date,
    Description,
    To,
    By,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Name,
    Prefix,
    Suffix,
    List,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Show(bool),
    Select(usize),
    Add,
    Delete,
    /// Past the one before it, or the one after.
    Move(bool),
    /// Makes it part of the one before it, or the one after.
    Merge(bool),
    Typed(usize, Slot, String),
    Issued(usize, bool),
    Numbered(usize, Option<String>),
    Shown(usize, CloudShow),
    PerSheet(bool),
    Arc(u32),
    NewNumbering,
    DeleteNumbering(usize),
    Named(usize, Part, String),
    Letters(usize, bool),
    Start(usize, String),
    Digits(usize, usize),
    Apply,
    Cancel,
}

impl Draft {
    pub fn new(doc: &Document) -> Self {
        let mut list = doc.revisions();
        // So that there is something to fill in.
        if list.all.is_empty() {
            list.add();
        }
        Self {
            selected: list.all.len().checked_sub(1),
            lists: list.numberings.iter().map(|n| n.list.join(", ")).collect(),
            list,
            ..Self::default()
        }
    }

    fn open(&self, i: usize) -> Option<&Revision> {
        self.list.all.get(i).filter(|r| !r.issued)
    }

    /// Where the selected one would go, if it and what is there can change.
    fn beside(&self, later: bool) -> Option<(usize, usize)> {
        let from = self.selected?;
        let to = match later {
            true => from + 1,
            false => from.checked_sub(1)?,
        };
        (self.open(from).is_some() && self.open(to).is_some()).then_some((from, to))
    }

    fn update(&mut self, message: Message) {
        self.problem = None;
        match message {
            Message::Show(numbering) => self.numbering = numbering,
            Message::Select(i) => self.selected = Some(i),
            Message::Add => {
                self.list.add();
                self.selected = Some(self.list.all.len() - 1);
            }
            Message::Delete => {
                if let Some(i) = self.selected.filter(|i| self.open(*i).is_some()) {
                    self.list.all.remove(i);
                    self.selected = self.list.all.len().checked_sub(1).map(|last| last.min(i));
                }
            }
            Message::Move(later) => {
                if let Some((from, to)) = self.beside(later) {
                    self.list.all.swap(from, to);
                    self.selected = Some(to);
                }
            }
            Message::Merge(later) => {
                if let Some((from, to)) = self.beside(later) {
                    self.merged
                        .push((self.list.all[from].id, self.list.all[to].id));
                    self.list.all.remove(from);
                    self.selected = Some(from.min(to));
                }
            }
            Message::Issued(i, issued) => {
                if let Some(r) = self.list.all.get_mut(i) {
                    r.issued = issued;
                }
            }
            Message::Typed(i, slot, typed) => self.alter(i, |r| {
                *match slot {
                    Slot::Date => &mut r.date,
                    Slot::Description => &mut r.description,
                    Slot::To => &mut r.issued_to,
                    Slot::By => &mut r.issued_by,
                } = typed;
            }),
            Message::Numbered(i, numbering) => self.alter(i, |r| r.numbering = numbering),
            Message::Shown(i, show) => self.alter(i, |r| r.show = show),
            Message::PerSheet(on) => self.list.per_sheet = on,
            Message::Arc(length) => self.list.arc = f64::from(length),
            Message::NewNumbering => {
                let taken = |n: &String| self.list.numberings.iter().any(|o| o.name == *n);
                let mut names = (1..).map(|n| format!("Numbering {n}"));
                let name = names.find(|n| !taken(n));
                let mut one = Numbering::usual().remove(0);
                one.name = name.expect("there is always another number");
                self.list.numberings.push(one);
                self.lists.push(String::new());
            }
            Message::DeleteNumbering(i) if i < self.list.numberings.len() => {
                let gone = self.list.numberings.remove(i).name;
                self.lists.remove(i);
                self.rename(&gone, None);
            }
            Message::Named(i, part, typed) => {
                let Some(one) = self.list.numberings.get_mut(i) else {
                    return;
                };
                match part {
                    Part::Name => {
                        let old = std::mem::replace(&mut one.name, typed.clone());
                        self.rename(&old, Some(typed));
                    }
                    Part::Prefix => one.prefix = typed,
                    Part::Suffix => one.suffix = typed,
                    Part::List => {
                        let all = typed.split(',').map(str::trim).filter(|w| !w.is_empty());
                        one.list = all.map(String::from).collect();
                        self.lists[i] = typed;
                    }
                }
            }
            Message::Letters(i, on) => {
                if let Some(one) = self.list.numberings.get_mut(i) {
                    one.letters = on;
                }
            }
            Message::Start(i, typed) => {
                if let Some(one) = self.list.numberings.get_mut(i) {
                    let digits: String = typed.chars().filter(char::is_ascii_digit).collect();
                    one.start = digits.parse().unwrap_or(0).min(1_000_000);
                }
            }
            Message::Digits(i, digits) => {
                if let Some(one) = self.list.numberings.get_mut(i) {
                    one.digits = digits;
                }
            }
            Message::DeleteNumbering(_) | Message::Help | Message::Apply | Message::Cancel => {}
        }
    }

    /// Changes one, unless it has been issued.
    fn alter(&mut self, i: usize, edit: impl FnOnce(&mut Revision)) {
        self.selected = Some(i);
        if let Some(r) = self.list.all.get_mut(i).filter(|r| !r.issued) {
            edit(r);
        }
    }

    fn rename(&mut self, old: &str, new: Option<String>) {
        // Two can have the same name while one is being typed.
        if self.list.numberings.iter().any(|n| n.name == old) {
            return;
        }
        for r in &mut self.list.all {
            if r.numbering.as_deref() == Some(old) {
                r.numbering.clone_from(&new);
            }
        }
    }
}

impl App {
    pub fn update_revisions(&mut self, message: Message) {
        match message {
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                let draft = self.review.revisions.clone();
                let mut list = draft.list;
                // One that was only there to fill in, and was not.
                let blank = Revision {
                    id: 1,
                    numbering: list.numberings.first().map(|n| n.name.clone()),
                    ..Revision::default()
                };
                if self.doc.revisions().all.is_empty() && list.all == [blank] {
                    list.all.clear();
                }
                self.notice = None;
                if list != self.doc.revisions() {
                    self.change("Revisions", |t| t.set_revisions(list, &draft.merged));
                    self.sheets.values_mut().for_each(|s| s.stale = true);
                }
                match &self.notice {
                    None => self.review.page = None,
                    problem => self.review.revisions.problem = problem.clone(),
                }
            }
            message => self.review.revisions.update(message),
        }
    }
}

/// One of some things, or none, by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick<T>(pub T, pub String);

impl<T> fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// What a revision is called in a list of them.
fn title(list: &Revisions, revision: &Revision) -> String {
    let number = list.number(revision.id, |_| true);
    let parts = [&number, &revision.description, &revision.date];
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    match parts[..] {
        [] => format!("Revision {}", revision.id),
        _ => parts
            .iter()
            .map(|p| p.as_str())
            .collect::<Vec<_>>()
            .join("  "),
    }
}

/// Which revision a cloud is for.
pub fn strip(doc: &Document, current: Option<u32>) -> Element<'static, Option<u32>> {
    let list = doc.revisions();
    let known = list.get(current.unwrap_or(0));
    if let Some(issued) = known.filter(|r| r.issued) {
        let says = format!("Revision: {}, issued", title(&list, issued));
        return text(says).size(TEXT_SIZE).into();
    }
    let mut all = vec![Pick(None, "(none)".to_string())];
    let open = list.all.iter().filter(|r| !r.issued);
    all.extend(open.map(|r| Pick(Some(r.id), title(&list, r))));
    let shown = all.iter().find(|p| p.0 == known.map(|r| r.id)).cloned();
    let pick = pick_list(all, shown, |p| p.0)
        .text_size(TEXT_SIZE)
        .padding([3, 8]);
    row![text("Revision").size(TEXT_SIZE), pick]
        .spacing(8)
        .align_y(Center)
        .into()
}

/// The revisions that a sheet can have, ticked if it does. Those of clouds on
/// it cannot be taken off.
pub fn on_sheet(doc: &Document, sheet: &Sheet) -> Vec<Element<'static, (u32, bool)>> {
    let list = doc.revisions();
    let clouded = doc.clouded(sheet);
    let rows = list.all.iter().map(|r| {
        let id = r.id;
        let fixed = clouded.contains(&id);
        checkbox(fixed || sheet.revised.contains(&id))
            .label(title(&list, r))
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle_maybe((!fixed).then_some(move |on| (id, on)))
            .into()
    });
    rows.collect()
}

fn input<'a>(
    id: String,
    value: &str,
    width: impl Into<iced::Length>,
    message: Option<impl Fn(String) -> Message + 'a>,
) -> Element<'a, Message> {
    text_input("", value)
        .id(id)
        .size(TEXT_SIZE)
        .padding([3, 6])
        .width(width)
        .on_input_maybe(message)
        .into()
}

const WIDTHS: [f32; 5] = [52.0, 112.0, 88.0, 46.0, 92.0];

fn revisions<'a>(draft: &'a Draft) -> Element<'a, Message> {
    let list = &draft.list;
    let head = |label: &'static str| text(label).size(11).style(text::secondary);
    let [number, numbering, date, issued, people] = WIDTHS;
    let heads = row![
        head("Number").width(number),
        head("Numbering").width(numbering),
        head("Date").width(date),
        head("Description").width(Fill),
        head("Issued").width(issued),
        head("Issued to").width(people),
        head("Issued by").width(people),
        head("Show").width(numbering),
    ]
    .spacing(6);
    let rows = list.all.iter().enumerate().map(|(i, r)| {
        let typed = |slot, value: &str, name: &str, width: iced::Length| {
            let change = move |typed| Message::Typed(i, slot, typed);
            input(
                format!("{name} {i}"),
                value,
                width,
                (!r.issued).then_some(change),
            )
        };
        let called = match list.number(r.id, |_| true) {
            none if none.is_empty() => "–".into(),
            called => called,
        };
        let called = button(text(called).size(TEXT_SIZE))
            .padding([4, 8])
            .width(number)
            .style(crate::ribbon::flat(draft.selected == Some(i)))
            .on_press(Message::Select(i));
        let mut ways = vec![Pick(None, "(none)".to_string())];
        let names = list.numberings.iter().map(|n| n.name.clone());
        ways.extend(names.map(|n| Pick(Some(n.clone()), n)));
        let way = ways.iter().find(|p| p.0 == r.numbering).cloned();
        let shows = CloudShow::ALL.map(|s| Pick(s, s.name().into()));
        let show = Pick(r.show, r.show.name().into());
        // What has been issued only says what it is.
        let fixed = |says: String| {
            container(text(says).size(TEXT_SIZE))
                .padding([4, 8])
                .width(numbering)
                .into()
        };
        let (way, show): (Element<'a, Message>, Element<'a, Message>) = match r.issued {
            true => (
                fixed(r.numbering.clone().unwrap_or_else(|| "(none)".into())),
                fixed(show.1),
            ),
            false => (
                pick_list(ways, way, move |p| Message::Numbered(i, p.0))
                    .text_size(TEXT_SIZE)
                    .padding([3, 8])
                    .width(numbering)
                    .into(),
                pick_list(shows, Some(show), move |p| Message::Shown(i, p.0))
                    .text_size(TEXT_SIZE)
                    .padding([3, 8])
                    .width(numbering)
                    .into(),
            ),
        };
        let tick = checkbox(r.issued)
            .size(15)
            .on_toggle(move |on| Message::Issued(i, on));
        row![
            called,
            way,
            typed(Slot::Date, &r.date, "revision date", date.into()),
            typed(Slot::Description, &r.description, "revision", Fill),
            container(tick).center_x(issued),
            typed(Slot::To, &r.issued_to, "issued to", people.into()),
            typed(Slot::By, &r.issued_by, "issued by", people.into()),
            show,
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    });
    let beside = |later| draft.beside(later).map(|_| later);
    let chosen = draft.selected.filter(|i| draft.open(*i).is_some());
    let buttons = row![
        action("Add", Some(Message::Add)),
        action("Delete", chosen.map(|_| Message::Delete)),
        action("Move up", beside(false).map(Message::Move)),
        action("Move down", beside(true).map(Message::Move)),
        action("Merge up", beside(false).map(Message::Merge)),
        action("Merge down", beside(true).map(Message::Merge)),
    ]
    .spacing(6);
    let arcs = [4, 5, 6, 8, 10, 12, 15, 20].map(|n: u32| Pick(n, format!("{n} mm")));
    let arc = list.arc.round() as u32;
    let arcs = pick_list(arcs, Some(Pick(arc, format!("{arc} mm"))), |p| {
        Message::Arc(p.0)
    })
    .text_size(TEXT_SIZE)
    .padding([3, 8]);
    let counted = checkbox(list.per_sheet)
        .label("Number from the start on each sheet")
        .size(15)
        .text_size(TEXT_SIZE)
        .on_toggle(Message::PerSheet);
    column![
        heads,
        scrollable(column(rows).spacing(5).width(Fill)).height(Fill),
        buttons,
        row![
            counted,
            space().width(Fill),
            text("Bumps of clouds, on paper").size(TEXT_SIZE),
            arcs
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(8)
    .height(Fill)
    .into()
}

fn numberings<'a>(draft: &'a Draft) -> Element<'a, Message> {
    let head = |label: &'static str| text(label).size(11).style(text::secondary);
    let heads = row![
        head("Name").width(130),
        head("Prefix").width(64),
        head("Starts at").width(64),
        head("Digits").width(64),
        head("Suffix").width(64),
        head("Letters").width(52),
        head("List of its own, with commas").width(Fill),
        head("Gives").width(150),
        head("").width(64),
    ]
    .spacing(6);
    let rows = draft.list.numberings.iter().enumerate().map(|(i, n)| {
        let typed = |part, value: &str, name: &str, width: iced::Length| {
            let change = move |typed| Message::Named(i, part, typed);
            input(format!("{name} {i}"), value, width, Some(change))
        };
        let digits = pick_list([1, 2, 3, 4], Some(n.digits), move |d| Message::Digits(i, d))
            .text_size(TEXT_SIZE)
            .padding([3, 8])
            .width(64);
        let letters = checkbox(n.letters)
            .size(15)
            .on_toggle(move |on| Message::Letters(i, on));
        let gives: Vec<_> = (0..4).map(|k| n.at(k)).collect();
        let start = n.start.to_string();
        let start = input(
            format!("numbering start {i}"),
            &start,
            64,
            Some(move |typed| Message::Start(i, typed)),
        );
        row![
            typed(Part::Name, &n.name, "numbering", 130.into()),
            typed(Part::Prefix, &n.prefix, "numbering prefix", 64.into()),
            start,
            digits,
            typed(Part::Suffix, &n.suffix, "numbering suffix", 64.into()),
            container(letters).center_x(52),
            typed(Part::List, &draft.lists[i], "numbering list", Fill),
            text(gives.join(", "))
                .size(TEXT_SIZE)
                .width(150)
                .wrapping(text::Wrapping::None),
            action("Delete", Some(Message::DeleteNumbering(i))),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    });
    column![
        heads,
        scrollable(column(rows).spacing(5).width(Fill)).height(Fill),
        row![action("New numbering", Some(Message::NewNumbering))],
    ]
    .spacing(8)
    .height(Fill)
    .into()
}

pub fn view(draft: &Draft) -> Element<'_, Message> {
    let tab = |label, on: bool| {
        button(text(label).size(TEXT_SIZE))
            .padding([5, 14])
            .style(crate::ribbon::flat(on == draft.numbering))
            .on_press(Message::Show(on))
    };
    column![
        dialog::title(
            "Sheet Issues/Revisions",
            Some(Message::Cancel),
            Some(Message::Help)
        ),
        row![tab("Revisions", false), tab("Numbering", true)].spacing(4),
        match draft.numbering {
            true => numberings(draft),
            false => revisions(draft),
        },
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
