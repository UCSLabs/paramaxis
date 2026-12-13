//! The ribbon: buttons with pictures, in titled panels.

use iced::widget::{Column, button, column, container, row, rule, space, text, tooltip};
use iced::{Center, Color, Element, Fill, Shrink, Theme, alignment};

use crate::icons;

/// Of the buttons alone, then with the titles of the panels under them.
const BODY: f32 = 70.0;
pub const HEIGHT: f32 = BODY + 22.0;
/// How many small buttons go one above another.
const STACK: usize = 3;

/// Something to press.
pub struct Button<M> {
    art: &'static str,
    label: String,
    active: bool,
    /// `None` if it cannot be done now.
    message: Option<M>,
    /// The keys that do the same.
    keys: String,
    /// Opens a list of kinds to choose from.
    choices: Option<M>,
}

impl<M> Button<M> {
    pub fn new(art: &'static str, label: impl Into<String>, message: Option<M>) -> Self {
        Self {
            art,
            label: label.into(),
            active: false,
            message,
            keys: String::new(),
            choices: None,
        }
    }

    pub fn active(self, active: bool) -> Self {
        Self { active, ..self }
    }

    pub fn keys(self, keys: String) -> Self {
        Self { keys, ..self }
    }

    /// With an arrow under it. Large ones only, as small ones have no room.
    pub fn choices(self, message: M) -> Self {
        Self {
            choices: Some(message),
            ..self
        }
    }
}

/// Buttons that belong together. The ones used most are large.
pub struct Panel<'a, M> {
    pub title: &'static str,
    pub large: Vec<Button<M>>,
    pub small: Vec<Button<M>>,
    /// Anything else, after the buttons.
    pub more: Option<Element<'a, M>>,
}

impl<M> Panel<'_, M> {
    pub fn new(title: &'static str, large: Vec<Button<M>>, small: Vec<Button<M>>) -> Self {
        Self {
            title,
            large,
            small,
            more: None,
        }
    }
}

/// The colours that pictures are drawn in on something.
fn inks(theme: &Theme, usable: bool) -> (Color, Color) {
    let palette = theme.palette();
    match usable {
        true => (palette.text.scale_alpha(0.85), palette.primary),
        false => (palette.text.scale_alpha(0.3), palette.text.scale_alpha(0.3)),
    }
}

/// Flat until the pointer is over it, and tinted while it is in use.
pub fn flat(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let palette = theme.palette();
        let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let fill = match (active, over) {
            (true, _) => palette.primary.scale_alpha(0.18),
            (false, true) => palette.text.scale_alpha(0.08),
            (false, false) => Color::TRANSPARENT,
        };
        let disabled = status == button::Status::Disabled;
        button::Style {
            background: Some(fill.into()),
            text_color: palette.text.scale_alpha(if disabled { 0.35 } else { 1.0 }),
            border: iced::border::rounded(4)
                .width(if active { 1 } else { 0 })
                .color(palette.primary.scale_alpha(0.55)),
            ..button::Style::default()
        }
    }
}

fn hint<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    label: String,
    keys: &str,
    below: bool,
) -> Element<'a, M> {
    let said = match keys {
        "" => label,
        keys => format!("{label} ({keys})"),
    };
    let side = match below {
        true => tooltip::Position::Bottom,
        false => tooltip::Position::Top,
    };
    let card = container(text(said).size(12))
        .padding([5, 9])
        .style(container::bordered_box);
    tooltip(content, card, side)
        .gap(4)
        .delay(std::time::Duration::from_millis(450))
        .into()
}

/// A picture alone, with what it does on hovering.
pub fn icon<'a, M: Clone + 'a>(theme: &Theme, b: Button<M>, below: bool) -> Element<'a, M> {
    let (ink, accent) = inks(theme, b.message.is_some());
    let picture = button(icons::show(b.art, 17.0, ink, accent))
        .padding(4)
        .style(flat(b.active))
        .on_press_maybe(b.message);
    hint(picture, b.label, &b.keys, below)
}

/// Wide enough for the longest word, and for two lines of the label.
fn width_of(label: &str) -> f32 {
    let size = |s: &str| s.chars().count() as f32 * 6.1;
    let longest = label.split(' ').map(size).fold(0.0, f32::max);
    (longest.max(size(label) / 1.8) + 12.0).max(48.0)
}

fn large<'a, M: Clone + 'a>(theme: &Theme, b: Button<M>) -> Element<'a, M> {
    let (ink, accent) = inks(theme, b.message.is_some());
    let width = width_of(&b.label);
    let label = text(b.label.clone())
        .size(11)
        .line_height(1.15)
        .width(Fill)
        .align_x(Center);
    let content = column![icons::show(b.art, 30.0, ink, accent), label]
        .spacing(3)
        .width(Fill)
        .align_x(Center);
    let pressed = button(content)
        .padding([4, 3])
        .width(width)
        .height(match b.choices {
            Some(_) => BODY - 14.0,
            None => BODY - 2.0,
        })
        .style(flat(b.active))
        .on_press_maybe(b.message);
    let choose = b.choices.map(|message| {
        let arrow = text("▾").size(10).width(Fill).align_x(Center);
        button(arrow)
            .padding(0)
            .width(width)
            .height(12)
            .style(flat(false))
            .on_press(message)
    });
    column![hint(pressed, b.label, &b.keys, true)]
        .push(choose)
        .into()
}

fn small<'a, M: Clone + 'a>(theme: &Theme, b: Button<M>) -> Element<'a, M> {
    let (ink, accent) = inks(theme, b.message.is_some());
    let label = text(b.label.clone())
        .size(11)
        .wrapping(text::Wrapping::None);
    let content = row![icons::show(b.art, 16.0, ink, accent), label]
        .spacing(5)
        .height(Fill)
        .align_y(Center);
    let pressed = button(content)
        .padding([0, 5])
        .height(BODY / STACK as f32 - 1.0)
        .style(flat(b.active))
        .on_press_maybe(b.message);
    hint(pressed, b.label, &b.keys, true)
}

pub fn view<'a, M: Clone + 'a>(theme: &Theme, panels: Vec<Panel<'a, M>>) -> Element<'a, M> {
    let mut ribbon = row![].height(HEIGHT);
    for panel in panels {
        let mut body = row![].spacing(1).align_y(Center).height(BODY);
        for b in panel.large {
            body = body.push(large(theme, b));
        }
        let mut rest = panel.small.into_iter().peekable();
        while rest.peek().is_some() {
            let stack = rest.by_ref().take(STACK).map(|b| small(theme, b));
            body = body.push(Column::with_children(stack).height(BODY).spacing(1));
        }
        body = body.push(panel.more);
        let title = text(panel.title)
            .size(10)
            .wrapping(text::Wrapping::None)
            .style(text::secondary);
        let title = container(title).center_x(Shrink).height(14);
        let whole = column![body, title]
            .align_x(alignment::Horizontal::Center)
            .spacing(2)
            .padding(iced::Padding::new(0.0).left(5.0).right(5.0).top(3.0));
        ribbon = ribbon
            .push(whole)
            .push(container(rule::vertical(1)).padding([6, 0]));
    }
    let shade =
        |theme: &Theme| container::background(theme.extended_palette().background.weakest.color);
    container(ribbon.push(space().width(Fill)))
        .width(Fill)
        .height(HEIGHT)
        .clip(true)
        .style(shade)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_have_room_for_their_longest_word() {
        assert_eq!(width_of("Wall"), 48.0);
        assert!(width_of("Component") > 60.0);
        assert!(width_of("Heating and cooling…") < width_of("Heatingandcooling…"));
    }
}
