//! The dialog for how the whole project draws each category. Views can still say
//! otherwise. Changes apply at once.

use iced::widget::{column, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{Category, Document, Graphics, ObjectStyle};

use crate::app::App;
use crate::dialog::{self, action};
use crate::visibility::{CATEGORIES, colors, line_patterns, pens};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    search: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Search(String),
    Draw(Category, Graphics),
    /// Puts everything back.
    Reset,
    Close,
}

impl App {
    pub fn update_object_styles(&mut self, message: Message) {
        match message {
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
    let styles = doc.restyled();
    let wanted = draft.search.trim().to_lowercase();
    let found = CATEGORIES.into_iter();
    let found = found.filter(|c| c.name().to_lowercase().contains(&wanted));
    let rows: Vec<Element<'_, _>> = found
        .map(|category| {
            let now = styles.get(&category).copied().unwrap_or_default();
            let draw = move |graphics| Message::Draw(category, graphics);
            let cut: Element<'_, _> = match category.is_cuttable() {
                true => pens(now.cut_weight, move |cut_weight| {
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
                pens(now.weight, move |weight| draw(Graphics { weight, ..now })),
                cut,
                line_patterns(now.pattern, move |pattern| {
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
