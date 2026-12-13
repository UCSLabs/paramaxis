//! What every dialog has in common: its frame, its title and its buttons.

use iced::widget::{button, center, column, container, opaque, row, rule, space, text, tooltip};
use iced::{Center, Color, Element, Fill, Shadow, Theme, Vector};

const TEXT_SIZE: f32 = 12.0;

/// A button that is not the main one: light, with a line round it.
pub fn plain(theme: &Theme, status: button::Status) -> button::Style {
    let ink = theme.palette().text;
    let (fill, line, words) = match status {
        button::Status::Active => (0.05, 0.22, 1.0),
        button::Status::Hovered => (0.11, 0.35, 1.0),
        button::Status::Pressed => (0.17, 0.35, 1.0),
        button::Status::Disabled => (0.0, 0.1, 0.35),
    };
    button::Style {
        background: Some(ink.scale_alpha(fill).into()),
        text_color: ink.scale_alpha(words),
        border: iced::border::rounded(4)
            .width(1)
            .color(ink.scale_alpha(line)),
        ..button::Style::default()
    }
}

/// One that does something and leaves the dialog open.
pub fn action<'a, M: Clone + 'a>(label: &'a str, message: Option<M>) -> Element<'a, M> {
    button(text(label).size(TEXT_SIZE).wrapping(text::Wrapping::None))
        .padding([4, 10])
        .style(plain)
        .on_press_maybe(message)
        .into()
}

/// One that closes it without keeping anything.
pub fn cancel<'a, M: Clone + 'a>(label: &'a str, message: M) -> Element<'a, M> {
    button(text(label).size(TEXT_SIZE))
        .padding([5, 16])
        .style(plain)
        .on_press(message)
        .into()
}

/// The main one, which finishes.
pub fn main<'a, M: Clone + 'a>(label: &'a str, message: Option<M>) -> Element<'a, M> {
    button(text(label).size(TEXT_SIZE))
        .padding([5, 20])
        .style(|theme: &Theme, status| button::Style {
            border: iced::border::rounded(4),
            ..button::primary(theme, status)
        })
        .on_press_maybe(message)
        .into()
}

/// What it is called, with a cross to close it, and a way to help about it.
pub fn title<'a, M: Clone + 'a>(
    name: impl text::IntoFragment<'a>,
    close: Option<M>,
    help: Option<M>,
) -> Element<'a, M> {
    let corner = |sign: &'static str, message: M| {
        button(text(sign).size(18).line_height(1.0))
            .padding([2, 8])
            .style(crate::ribbon::flat(false))
            .on_press(message)
    };
    let tip = |of: Element<'a, M>| {
        tooltip(
            of,
            container(text("Help (F1)").size(11))
                .padding([4, 8])
                .style(container::rounded_box),
            tooltip::Position::Bottom,
        )
    };
    let help = help.map(|message| tip(corner("?", message).into()));
    let cross = close.map(|message| corner("×", message));
    column![
        row![text(name).size(15), space().width(Fill)]
            .push(help)
            .push(cross)
            .height(24)
            .align_y(Center),
        rule::horizontal(1),
    ]
    .spacing(8)
    .into()
}

fn card(theme: &Theme) -> container::Style {
    let style = container::bordered_box(theme);
    container::Style {
        border: style.border.rounded(8),
        ..style
    }
    .shadow(Shadow {
        color: Color::BLACK.scale_alpha(0.35),
        offset: Vector::new(0.0, 6.0),
        blur_radius: 24.0,
    })
}

fn over<'a, M: 'a>(card: impl Into<Element<'a, M>>) -> Element<'a, M> {
    // As dark whichever theme it is, so that all else falls back.
    let shade = |_: &Theme| container::background(Color::BLACK.scale_alpha(0.4));
    opaque(center(card).padding(12).style(shade))
}

/// Puts a dialog over everything else, no larger than there is room for.
pub fn show<'a, M: 'a>(
    contents: impl Into<Element<'a, M>>,
    width: f32,
    height: f32,
) -> Element<'a, M> {
    let framed = container(contents)
        .width(Fill)
        .max_width(width)
        .height(Fill)
        .max_height(height)
        .padding(16)
        .style(card);
    over(framed)
}

/// The same for a question, which is as tall as it has to be.
pub fn ask<'a, M: 'a>(contents: impl Into<Element<'a, M>>, width: f32) -> Element<'a, M> {
    let framed = container(contents)
        .width(Fill)
        .max_width(width)
        .padding(16)
        .style(card);
    over(framed)
}
