//! The dialog for colour schemes: what rooms and areas are coloured by, and the
//! colour and pattern of each value or range.

use std::fmt;

use iced::widget::{button, checkbox, column, container, pick_list, row, rule, scrollable, space};
use iced::widget::{text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    BuiltIn, Color as Tint, ColorRow, ColorScheme, DataType, Document, ElementId, Hatch,
    ParameterId, Value,
};

use crate::app::App;
use crate::dialog::{action, main, title};
use crate::materials::patch;
use crate::properties;

const TEXT_SIZE: f32 = 12.0;

/// Colours to choose from, besides any that is typed.
const TINTS: usize = 16;

/// The boxes that are typed in. What is in them counts once Enter is pressed,
/// or when something else is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Title,
    Color,
    Start,
}

#[derive(Debug, Clone, Default)]
pub struct Draft {
    chosen: Option<ElementId>,
    /// The plan in front when it was opened.
    plan: Option<ElementId>,
    /// The row that the boxes below are about.
    row: usize,
    typed: [String; 4],
    /// Where a range to be added starts.
    added: String,
    /// How many are in each row, and how many values are in none.
    uses: Vec<usize>,
    missing: usize,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Choose(ElementId),
    New,
    Duplicate,
    Delete,
    Typed(Field, String),
    Enter,
    Of(Option<ElementId>),
    By(ParameterId),
    Ranges(bool),
    Row(usize),
    Tint(Tint),
    Hatch(Hatch),
    Shown(bool),
    /// Up the list, or down it.
    Move(bool),
    Remove,
    AddValues,
    Added(String),
    AddRange,
    /// Colours the plan in front by it, or no longer.
    Use(ElementId, bool),
    Close,
}

/// Something to choose, and its name.
#[derive(Debug, Clone, PartialEq)]
struct Named<T>(T, String);

impl<T> fmt::Display for Named<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// A name that no scheme has yet.
fn free_name(doc: &Document, like: &str) -> String {
    let all = doc.color_schemes();
    let taken = |name: &str| all.iter().any(|s| doc.name(*s) == Ok(name));
    let mut names = (2..).map(|n| format!("{like} {n}"));
    match taken(like) {
        false => like.into(),
        true => names.find(|n| !taken(n)).unwrap_or_default(),
    }
}

fn kind_of(doc: &Document, scheme: &ColorScheme) -> DataType {
    let all = doc.coloring_parameters(scheme.areas).into_iter();
    let mut kinds = all.filter(|(id, ..)| *id == scheme.by);
    kinds.next().map_or(DataType::Text, |(.., kind)| kind)
}

impl App {
    /// Opens it on the scheme of the plan in front, or the one it had last.
    pub fn open_color_schemes(&mut self) {
        let plan = self.front_plan();
        let own = plan.and_then(|view| self.doc.view_scheme(view));
        let last = self.review.colors.chosen;
        let last = last.filter(|id| self.doc.color_scheme(*id).is_ok());
        let first = self.doc.color_schemes().first().copied();
        self.review.colors = Draft {
            plan,
            ..Draft::default()
        };
        self.choose_colors(own.or(last).or(first));
    }

    fn choose_colors(&mut self, id: Option<ElementId>) {
        let draft = &mut self.review.colors;
        if draft.chosen != id {
            draft.row = 0;
            draft.added.clear();
        }
        draft.chosen = id;
        draft.typed = Default::default();
        (draft.uses, draft.missing) = (vec![], 0);
        let Some(scheme) = id.and_then(|id| self.doc.color_scheme(id).ok()) else {
            return;
        };
        let (uses, missing) = self.doc.scheme_uses(scheme, &self.model);
        (draft.uses, draft.missing) = (uses, missing.len());
        draft.row = draft.row.min(scheme.rows.len().saturating_sub(1));
        let row = scheme.rows.get(draft.row);
        draft.typed = [
            scheme.name.clone(),
            scheme.title.clone(),
            row.map(|r| r.color.hex()).unwrap_or_default(),
            properties::shown(&self.doc, row.and_then(|r| r.value.as_ref())),
        ];
    }

    /// The scheme that is chosen, with what is typed. Gives nothing if that
    /// makes no sense, having said so.
    fn read_colors(&mut self) -> Option<(ElementId, ColorScheme)> {
        let draft = &self.review.colors;
        let id = draft.chosen?;
        let mut scheme = self.doc.color_scheme(id).ok()?.clone();
        let kind = kind_of(&self.doc, &scheme);
        let [name, title, color, start] = draft.typed.clone();
        scheme.name = name.trim().into();
        scheme.title = title.trim().into();
        let mut problem = None;
        if let Some(row) = scheme.rows.get_mut(draft.row) {
            match Tint::read_hex(&color) {
                Some(color) => row.color = color,
                None => problem = Some("A colour is six digits, such as #A65844.".into()),
            }
            let now = properties::shown(&self.doc, row.value.as_ref());
            if scheme.ranges && start != now {
                match properties::parse(kind, &start) {
                    Some(value) if row.value.is_some() => row.value = Some(value),
                    Some(_) => {}
                    None => problem = Some(format!("“{start}” is not where a range can start.")),
                }
            }
        }
        if problem.is_some() {
            self.review.colors.problem = problem;
            return None;
        }
        Some((id, scheme))
    }

    /// Keeps a scheme as it is now. Gives whether it could be.
    fn set_colors(&mut self, id: ElementId, scheme: ColorScheme) -> bool {
        if self.doc.color_scheme(id) != Ok(&scheme) {
            self.notice = None;
            self.change("Colour Scheme", |t| t.set_color_scheme(id, scheme));
            self.review.colors.problem = self.notice.take();
        }
        let kept = self.review.colors.problem.is_none();
        if kept {
            self.choose_colors(Some(id));
        }
        kept
    }

    /// Keeps what is typed. Gives whether it could be.
    fn keep_colors(&mut self) -> bool {
        let chosen = self.review.colors.chosen;
        if chosen.is_none_or(|id| self.doc.color_scheme(id).is_err()) {
            return true;
        }
        match self.read_colors() {
            Some((id, scheme)) => self.set_colors(id, scheme),
            None => false,
        }
    }

    /// Changes the scheme that is chosen, along with whatever is typed.
    fn change_colors(&mut self, change: impl FnOnce(&Self, &mut ColorScheme, usize)) {
        if let Some((id, mut scheme)) = self.read_colors() {
            let row = self.review.colors.row;
            change(self, &mut scheme, row);
            self.set_colors(id, scheme);
        }
    }

    fn change_row(&mut self, change: impl FnOnce(&mut ColorRow)) {
        self.change_colors(|_, scheme, row| {
            if let Some(row) = scheme.rows.get_mut(row) {
                change(row);
            }
        });
    }

    pub fn update_color_schemes(&mut self, message: Message) {
        self.review.colors.problem = None;
        match message {
            Message::Help => {}
            Message::Typed(field, typed) => self.review.colors.typed[field as usize] = typed,
            Message::Added(typed) => self.review.colors.added = typed,
            Message::Enter => {
                self.keep_colors();
            }
            Message::Choose(id) => {
                if self.keep_colors() {
                    self.choose_colors(Some(id));
                }
            }
            Message::Row(row) => {
                if self.keep_colors() {
                    self.review.colors.row = row;
                    self.choose_colors(self.review.colors.chosen);
                }
            }
            Message::New => {
                if self.keep_colors() {
                    let plan = self.front_plan();
                    let kind = plan.and_then(|view| self.doc.view_kind(view).ok());
                    let mut scheme = ColorScheme {
                        name: free_name(&self.doc, "Colour scheme"),
                        title: String::new(),
                        areas: kind.and_then(|k| k.scheme()),
                        by: BuiltIn::Name.into(),
                        ranges: false,
                        rows: vec![],
                    };
                    self.doc.add_values(&mut scheme, &self.model);
                    self.add_colors(scheme);
                }
            }
            Message::Duplicate => {
                if self.keep_colors()
                    && let Some(id) = self.review.colors.chosen
                    && let Ok(scheme) = self.doc.color_scheme(id)
                {
                    let name = free_name(&self.doc, &scheme.name);
                    let scheme = scheme.clone();
                    self.add_colors(ColorScheme { name, ..scheme });
                }
            }
            Message::Delete => {
                if let Some(id) = self.review.colors.chosen {
                    self.change("Delete Colour Scheme", |t| t.delete(id));
                    let next = self.doc.color_schemes().first().copied();
                    self.choose_colors(next);
                }
            }
            Message::Of(areas) => self.change_colors(|app, scheme, _| {
                scheme.areas = areas;
                let all = app.doc.coloring_parameters(areas);
                if all.iter().all(|(id, ..)| *id != scheme.by) {
                    scheme.by = BuiltIn::Name.into();
                }
                app.fill_colors(scheme);
            }),
            Message::By(by) => self.change_colors(|app, scheme, _| {
                if scheme.by != by {
                    scheme.by = by;
                    app.fill_colors(scheme);
                }
            }),
            Message::Ranges(ranges) => self.change_colors(|app, scheme, _| {
                if scheme.ranges != ranges {
                    scheme.ranges = ranges;
                    app.fill_colors(scheme);
                }
            }),
            Message::Tint(color) => {
                self.review.colors.typed[Field::Color as usize] = color.hex();
                self.keep_colors();
            }
            Message::Hatch(hatch) => self.change_row(|row| row.hatch = hatch),
            Message::Shown(shown) => self.change_row(|row| row.hidden = !shown),
            Message::Move(up) => {
                let row = self.review.colors.row;
                let to = if up {
                    row.checked_sub(1)
                } else {
                    Some(row + 1)
                };
                self.change_colors(|_, scheme, row| {
                    if let Some(to) = to.filter(|to| *to < scheme.rows.len()) {
                        scheme.rows.swap(row, to);
                    }
                });
                if self.review.colors.problem.is_none()
                    && let Some(to) = to
                {
                    self.review.colors.row = to;
                    self.choose_colors(self.review.colors.chosen);
                }
            }
            Message::Remove => self.change_colors(|_, scheme, row| {
                if row < scheme.rows.len() {
                    scheme.rows.remove(row);
                }
                if scheme.ranges
                    && let Some(first) = scheme.rows.first_mut()
                {
                    // What was under it goes with the next.
                    first.value = None;
                }
            }),
            Message::AddValues => {
                self.change_colors(|app, scheme, _| app.doc.add_values(scheme, &app.model));
            }
            Message::AddRange => self.add_range(),
            Message::Use(view, on) => {
                if self.keep_colors() {
                    let scheme = self.review.colors.chosen.filter(|_| on);
                    self.change("Colour Fill", |t| t.set_view_scheme(view, scheme));
                }
            }
            Message::Close => {
                if self.keep_colors() {
                    self.review.page = None;
                }
            }
        }
    }

    /// Starts the rows of a scheme again, from what is in the project.
    fn fill_colors(&self, scheme: &mut ColorScheme) {
        scheme.rows.clear();
        scheme.ranges &= Document::has_ranges(kind_of(&self.doc, scheme));
        match scheme.ranges {
            true => self.doc.usual_ranges(scheme, &self.model),
            false => self.doc.add_values(scheme, &self.model),
        }
    }

    fn add_colors(&mut self, scheme: ColorScheme) {
        let name = scheme.name.clone();
        self.change("New Colour Scheme", |t| t.add_color_scheme(scheme));
        let all = self.doc.color_schemes().into_iter();
        let new = all.filter(|id| self.doc.name(*id) == Ok(&name)).max();
        self.choose_colors(new.or(self.review.colors.chosen));
    }

    fn add_range(&mut self) {
        let Some((id, mut scheme)) = self.read_colors() else {
            return;
        };
        let typed = self.review.colors.added.clone();
        let Some(start) = properties::parse(kind_of(&self.doc, &scheme), &typed) else {
            let why = format!("“{}” is not where a range can start.", typed.trim());
            self.review.colors.problem = Some(why);
            return;
        };
        let color = Tint::nth(scheme.rows.len());
        if scheme.rows.is_empty() {
            scheme.rows.push(ColorRow::new(None, color));
        }
        let color = Tint::nth(scheme.rows.len());
        scheme.rows.push(ColorRow::new(Some(start.clone()), color));
        if self.set_colors(id, scheme) {
            let rows = self.doc.color_scheme(id).map(|s| &s.rows[..]);
            let rows = rows.unwrap_or_default().iter();
            let row = rows
                .map(|r| r.value.as_ref())
                .position(|v| v == Some(&start));
            self.review.colors.added.clear();
            self.review.colors.row = row.unwrap_or_default();
            self.choose_colors(Some(id));
        }
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary).width(90);
    let shown = doc.color_schemes().into_iter().map(|id| {
        let scheme = doc.color_scheme(id);
        let of = scheme.map_or("", |s| s.category().name());
        let line = column![
            text(doc.name(id).unwrap_or_default()).size(TEXT_SIZE),
            text(of).size(10).style(text::secondary),
        ];
        button(line)
            .padding([4, 8])
            .width(Fill)
            .style(crate::ribbon::flat(draft.chosen == Some(id)))
            .on_press(Message::Choose(id))
            .into()
    });
    let list: Vec<Element<_>> = shown.collect();
    let list: Element<_> = match list.is_empty() {
        true => text("There are none yet.")
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into(),
        false => column(list).into(),
    };
    let left = column![
        scrollable(list).height(Fill).width(Fill),
        row![
            action("New", Some(Message::New)),
            action("Duplicate", draft.chosen.map(|_| Message::Duplicate)),
            action("Delete", draft.chosen.map(|_| Message::Delete)),
        ]
        .spacing(6),
    ];
    let chosen = draft.chosen;
    let chosen = chosen.and_then(|id| Some((id, doc.color_scheme(id).ok()?)));
    let right: Element<_> = match chosen {
        None => text("Add a scheme to choose the colours of rooms or areas.")
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into(),
        Some((id, scheme)) => {
            let of = doc.area_schemes().into_iter().map(|id| {
                let name = doc.name(id).unwrap_or_default();
                Named(Some(id), format!("Areas: {name}"))
            });
            let of: Vec<_> = std::iter::once(Named(None, "Rooms".into()))
                .chain(of)
                .collect();
            let now = of.iter().find(|o| o.0 == scheme.areas).cloned();
            let by = doc.coloring_parameters(scheme.areas).into_iter();
            let by: Vec<_> = by.map(|(id, name, _)| Named(id, name)).collect();
            let by_now = by.iter().find(|b| b.0 == scheme.by).cloned();
            let can_range = Document::has_ranges(kind_of(doc, scheme));
            let mode = |label, ranges: bool| {
                let is_on = scheme.ranges == ranges;
                let press = (!ranges || can_range).then_some(Message::Ranges(ranges));
                button(text(label).size(TEXT_SIZE))
                    .padding([4, 10])
                    .style(crate::ribbon::flat(is_on))
                    .on_press_maybe(press)
            };
            let plan = draft.plan.filter(|view| {
                let kind = doc.view_kind(*view);
                kind.is_ok_and(|k| k.scheme() == scheme.areas && !k.is_ceiling())
            });
            let used = plan.map(|view| {
                let name = doc.name(view).unwrap_or_default();
                checkbox(doc.view_scheme(view) == Some(id))
                    .label(format!("Colour {name} by it"))
                    .text_size(TEXT_SIZE)
                    .size(14)
                    .on_toggle(move |on| Message::Use(view, on))
            });
            column![
                row![
                    faint("Name"),
                    field(draft, "Scheme Name", Field::Name),
                    faint("Over its key").align_x(iced::Right),
                    field(draft, "Scheme Title", Field::Title),
                ]
                .spacing(8)
                .align_y(Center),
                row![
                    faint("Colours"),
                    pick_list(of, now, |o| Message::Of(o.0))
                        .text_size(TEXT_SIZE)
                        .padding([4, 8])
                        .width(Fill),
                    text("by").size(TEXT_SIZE),
                    pick_list(by, by_now, |b| Message::By(b.0))
                        .text_size(TEXT_SIZE)
                        .padding([4, 8])
                        .width(Fill),
                    mode("Each value", false),
                    mode("Ranges", true),
                ]
                .spacing(8)
                .align_y(Center),
                rule::horizontal(1),
                rows(doc, scheme, draft),
                rule::horizontal(1),
                chosen_row(doc, scheme, draft),
            ]
            .push(used)
            .spacing(10)
            .into()
        }
    };
    let said = draft.problem.as_ref();
    column![
        title("Colour schemes", Some(Message::Close), Some(Message::Help)),
        row![
            left.spacing(8).width(220),
            rule::vertical(1),
            container(right).width(Fill).height(Fill),
        ]
        .spacing(14)
        .height(Fill),
        row![
            text(said.map_or("", String::as_str))
                .size(TEXT_SIZE)
                .style(text::danger)
                .width(Fill),
            main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ]
    .spacing(12)
    .into()
}

fn field<'a>(draft: &'a Draft, id: &'static str, field: Field) -> Element<'a, Message> {
    text_input("", &draft.typed[field as usize])
        .id(id)
        .size(TEXT_SIZE)
        .padding([4, 8])
        .on_input(move |typed| Message::Typed(field, typed))
        .on_submit(Message::Enter)
        .into()
}

/// Every value or range, with how many there are of it.
fn rows<'a>(doc: &'a Document, scheme: &ColorScheme, draft: &'a Draft) -> Element<'a, Message> {
    let what = match scheme.areas {
        Some(_) => ("area", "areas"),
        None => ("room", "rooms"),
    };
    let lines = scheme.rows.iter().enumerate().map(|(i, r)| {
        let count = draft.uses.get(i).copied().unwrap_or_default();
        let count = match count {
            0 => "not in use".into(),
            1 => format!("1 {}", what.0),
            n => format!("{n} {}", what.1),
        };
        let hatch = match r.hatch {
            Hatch::None => "",
            hatch => doc.hatch_name(hatch),
        };
        let faint = |s: String| text(s).size(TEXT_SIZE).style(text::secondary);
        let line = row![
            patch(r.color, 14.0),
            text(doc.row_says(scheme, i)).size(TEXT_SIZE).width(Fill),
            faint(hatch.into()).width(110),
            faint(if r.hidden { "not shown" } else { "" }.into()).width(70),
            faint(count).width(80),
        ];
        button(line.spacing(8).align_y(Center))
            .padding([4, 8])
            .width(Fill)
            .style(crate::ribbon::flat(draft.row == i))
            .on_press(Message::Row(i))
            .into()
    });
    let lines: Vec<Element<_>> = lines.collect();
    if lines.is_empty() {
        let why = "There are no values yet. Rooms get colours by themselves as they come.";
        return container(text(why).size(TEXT_SIZE).style(text::secondary))
            .height(Fill)
            .into();
    }
    scrollable(column(lines)).height(Fill).width(Fill).into()
}

/// What can be changed of the row that is chosen, and what can be added.
fn chosen_row<'a>(
    doc: &'a Document,
    scheme: &ColorScheme,
    draft: &'a Draft,
) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary).width(90);
    let more: Element<_> = match scheme.ranges {
        true => row![
            faint("New range"),
            text("from").size(TEXT_SIZE),
            text_input("", &draft.added)
                .id("New Range")
                .size(TEXT_SIZE)
                .padding([4, 8])
                .width(110)
                .on_input(Message::Added)
                .on_submit(Message::AddRange),
            action(
                "Add",
                (!draft.added.trim().is_empty()).then_some(Message::AddRange)
            ),
        ]
        .spacing(8)
        .align_y(Center)
        .into(),
        false => {
            let label = match draft.missing {
                0 => "Every value in use is listed".into(),
                1 => "Add 1 value in use".into(),
                n => format!("Add {n} values in use"),
            };
            let press = (draft.missing > 0).then_some(Message::AddValues);
            button(text(label).size(TEXT_SIZE))
                .padding([4, 10])
                .style(button::secondary)
                .on_press_maybe(press)
                .into()
        }
    };
    let Some(r) = scheme.rows.get(draft.row) else {
        return more;
    };
    let tints = (0..TINTS).map(|n| {
        let tint = Tint::nth(n);
        button(patch(tint, 16.0))
            .padding(1)
            .style(crate::ribbon::flat(r.color == tint))
            .on_press(Message::Tint(tint))
            .into()
    });
    let hatches = doc.hatches().into_iter();
    let hatches: Vec<_> = hatches.map(|(h, name)| Named(h, name)).collect();
    let hatch = Named(r.hatch, doc.hatch_name(r.hatch).to_string());
    let in_use = draft.uses.get(draft.row).is_some_and(|n| *n > 0);
    let can_go = scheme.ranges || !in_use;
    let last = scheme.rows.len() - 1;
    let order = (!scheme.ranges).then(|| {
        row![
            action("Up", (draft.row > 0).then_some(Message::Move(true))),
            action("Down", (draft.row < last).then_some(Message::Move(false))),
        ]
        .spacing(6)
    });
    let start: Option<Element<_>> = match &r.value {
        Some(value) if scheme.ranges => Some(
            row![
                text("from").size(TEXT_SIZE),
                container(field(draft, "Range Start", Field::Start)).width(110),
                text(match value {
                    Value::Area(_) => "in m²",
                    Value::Volume(_) => "in m³",
                    Value::Length(_) => "in mm",
                    _ => "",
                })
                .size(TEXT_SIZE)
                .style(text::secondary),
            ]
            .spacing(8)
            .align_y(Center)
            .into(),
        ),
        _ => None,
    };
    column![
        row![
            faint("Colour"),
            patch(r.color, 22.0),
            container(field(draft, "Scheme Colour", Field::Color)).width(90),
            row(tints).spacing(2),
        ]
        .spacing(8)
        .align_y(Center),
        row![
            faint("Pattern"),
            pick_list(hatches, Some(hatch), |h| Message::Hatch(h.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8])
                .width(170),
            checkbox(!r.hidden)
                .label("Shown")
                .text_size(TEXT_SIZE)
                .size(14)
                .on_toggle(Message::Shown),
        ]
        .push(start)
        .spacing(8)
        .align_y(Center),
        row![more, space().width(Fill)]
            .push(order)
            .push(action("Remove", can_go.then_some(Message::Remove)))
            .spacing(6)
            .align_y(Center),
    ]
    .spacing(8)
    .into()
}
