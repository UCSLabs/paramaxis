//! The dialog for how the whole project draws each category. Views can still say
//! otherwise. Changes apply at once.

use iced::widget::{button, column, container, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{Category, CategoryKind, Document, ElementId, Graphics, ObjectStyle};

use std::collections::BTreeMap;

use crate::app::App;
use crate::dialog::{self, action};
use crate::visibility::{CATEGORIES, colors, line_patterns, pens};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    search: String,
    /// Whether line styles are shown, rather than categories.
    lines: bool,
    /// Names typed and not yet applied.
    names: BTreeMap<ElementId, String>,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Search(String),
    Draw(Category, Graphics),
    /// Puts everything back.
    Reset,
    /// Shows line styles, or categories.
    Lines(bool),
    DrawLines(ElementId, Graphics),
    NewStyle,
    Named(ElementId, String),
    Enter,
    DeleteStyle(ElementId),
    Close,
}

impl App {
    pub fn update_object_styles(&mut self, message: Message) {
        let typing = matches!(message, Message::Named(..) | Message::Help);
        if !typing && !self.name_line_styles() {
            return;
        }
        match message {
            Message::Lines(on) => self.review.styles.lines = on,
            Message::DrawLines(id, graphics) => {
                self.change("Line Styles", |t| t.set_line_style(id, graphics));
            }
            Message::NewStyle => {
                let used: Vec<_> = self.doc.line_styles();
                let used: Vec<_> = used.iter().filter_map(|s| self.doc.name(*s).ok()).collect();
                let mut names = (1..).map(|n| format!("Line Style {n}"));
                let name = names.find(|n| !used.contains(&n.as_str()));
                let name = name.expect("there is always another number");
                self.change("New Line Style", |t| t.create_line_style(&name, None));
            }
            Message::Named(id, name) => {
                self.review.styles.problem = None;
                self.review.styles.names.insert(id, name);
            }
            Message::Enter => {}
            Message::DeleteStyle(id) => {
                self.change("Delete Line Style", |t| t.delete(id));
            }
            Message::Help => {}
            Message::Search(search) => self.review.styles.search = search,
            Message::Close => self.review.page = None,
            Message::Draw(category, graphics) => self.draw_categories(vec![(category, graphics)]),
            Message::Reset => {
                let all = self.doc.restyled().into_keys();
                self.draw_categories(all.map(|c| (c, Graphics::default())).collect());
            }
        }
    }

    /// Applies the names that were typed. False if one cannot be used.
    fn name_line_styles(&mut self) -> bool {
        for (id, name) in std::mem::take(&mut self.review.styles.names) {
            let name = name.trim();
            if self.doc.name(id).is_ok_and(|n| n != name)
                && let Err(error) = self.doc.transact("Rename", |t| t.rename(id, name))
            {
                self.review.styles.problem = Some(error.to_string());
                self.review.styles.names.insert(id, name.into());
                return false;
            }
        }
        self.review.styles.problem = None;
        true
    }

    fn draw_categories(&mut self, styles: Vec<(Category, Graphics)>) {
        self.change("Object Styles", |t| {
            for (category, graphics) in styles {
                let current = t.object_style(category, None).cloned().unwrap_or_default();
                let style = ObjectStyle {
                    graphics,
                    ..current
                };
                t.set_object_style(category, None, style)?;
            }
            Ok(())
        });
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    if draft.lines {
        return line_styles(doc, draft);
    }
    let styles = doc.restyled();
    let wanted = draft.search.trim().to_lowercase();
    let found = CATEGORIES.into_iter();
    let found = found.filter(|c| c.name().to_lowercase().contains(&wanted));
    let rows: Vec<Element<'_, _>> = found
        .map(|category| {
            let now = styles.get(&category).copied().unwrap_or_default();
            let draw = move |graphics| Message::Draw(category, graphics);
            let cut: Element<'_, _> = match category.is_cuttable() {
                true => pens(doc, category.kind(), now.cut_weight, move |cut_weight| {
                    draw(Graphics { cut_weight, ..now })
                }),
                false => text("Never cut")
                    .size(TEXT_SIZE)
                    .width(115)
                    .style(text::secondary)
                    .into(),
            };
            row![
                text(category.name()).size(TEXT_SIZE).width(Fill),
                colors(now.color, move |color| draw(Graphics { color, ..now })),
                pens(doc, category.kind(), now.weight, move |weight| draw(
                    Graphics { weight, ..now }
                )),
                cut,
                line_patterns(doc, now.pattern, move |pattern| {
                    draw(Graphics { pattern, ..now })
                }),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        })
        .collect();
    let list: Element<'_, _> = match rows.is_empty() {
        true => text("No category has that in its name.")
            .size(TEXT_SIZE)
            .into(),
        false => column(rows).spacing(5).padding([0, 14]).into(),
    };
    let heading = |label, width| {
        text(label)
            .size(TEXT_SIZE)
            .width(width)
            .style(text::primary)
    };
    column![
        dialog::title("Object Styles", Some(Message::Close), Some(Message::Help)),
        tabs(false),
        text("How every view draws each category, unless it says otherwise under Visibility.")
            .size(TEXT_SIZE)
            .style(text::secondary),
        text_input("Search", &draft.search)
            .id("Object Styles Search")
            .size(TEXT_SIZE)
            .on_input(Message::Search),
        row![
            heading("Category", Fill),
            heading("Colour", 125.into()),
            heading("Thickness", 115.into()),
            heading("Where cut", 115.into()),
            heading("Pattern", 115.into()),
        ]
        .spacing(8)
        .padding([0, 14]),
        scrollable(list).height(Fill).width(Fill),
        row![
            action(
                "All as usual",
                (!styles.is_empty()).then_some(Message::Reset)
            ),
            space().width(Fill),
            dialog::main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}

/// The two pages of the dialog.
fn tabs<'a>(lines: bool) -> Element<'a, Message> {
    let tab = |label, on: bool| {
        button(text(label).size(13))
            .padding([4, 12])
            .style(if on { button::primary } else { button::text })
            .on_press(Message::Lines(label == LINES))
    };
    row![tab("Categories", !lines), tab(LINES, lines)]
        .spacing(4)
        .into()
}

const LINES: &str = "Line styles";

fn line_styles<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let rows = doc.line_styles().into_iter().map(|id| {
        let now = doc.line_style(id).unwrap_or_default();
        let name = doc.name(id).unwrap_or_default();
        let draw = move |graphics| Message::DrawLines(id, graphics);
        let built_in = doc.is_built_in_line_style(id);
        let called: Element<'_, _> = match built_in {
            true => text(name).size(TEXT_SIZE).width(Fill).into(),
            false => text_input("Name", draft.names.get(&id).map_or(name, |n| n))
                .id(format!("Line Style {}", id.number()))
                .size(TEXT_SIZE)
                .padding([2, 6])
                .on_input(move |name| Message::Named(id, name))
                .on_submit(Message::Enter)
                .into(),
        };
        let used = match doc.lines_with(id) {
            0 => "Not used".into(),
            1 => "1 line".into(),
            n => format!("{n} lines"),
        };
        row![
            container(called).width(Fill),
            text(used).size(TEXT_SIZE).width(70).style(text::secondary),
            colors(now.color, move |color| draw(Graphics { color, ..now })),
            pens(doc, CategoryKind::Model, now.weight, move |weight| draw(
                Graphics { weight, ..now }
            )),
            line_patterns(doc, now.pattern, move |pattern| {
                draw(Graphics { pattern, ..now })
            }),
            action("Delete", (!built_in).then_some(Message::DeleteStyle(id))),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    });
    let says = draft.problem.as_deref().unwrap_or(
        "For model lines and detail lines. Choose one while drawing a line, or in Properties.",
    );
    column![
        dialog::title("Object Styles", Some(Message::Close), Some(Message::Help)),
        tabs(true),
        text(says).size(TEXT_SIZE).style(match draft.problem {
            Some(_) => text::danger,
            None => text::secondary,
        }),
        scrollable(column(rows).spacing(5).padding([0, 14]))
            .height(Fill)
            .width(Fill),
        row![
            action("New line style", Some(Message::NewStyle)),
            space().width(Fill),
            dialog::main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}
