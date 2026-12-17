//! The ribbon: buttons with pictures, in titled panels.

use iced::widget::{
    Column, button, column, container, mouse_area, row, rule, space, text, tooltip,
};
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
    /// Whether a button here does what `does` says, or is called `name`.
    pub fn runs(&self, does: impl Fn(&M) -> bool, name: &str) -> bool {
        let mut all = self.large.iter().chain(&self.small);
        all.any(|b| b.message.as_ref().is_some_and(&does) || b.label == name)
    }

    /// Finds a button by its name.
    pub fn take(self, label: &str) -> Option<Button<M>> {
        let mut all = self.large.into_iter().chain(self.small);
        all.find(|b| b.label == label)
    }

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
    let more = crate::button_help::says(&label);
    let said = match keys {
        "" => label,
        keys => format!("{label} ({keys})"),
    };
    let side = match below {
        true => tooltip::Position::Bottom,
        false => tooltip::Position::Top,
    };
    let more = more.map(|m| text(m).size(11).style(text::secondary));
    let card = container(
        column![text(said).size(12)]
            .push(more)
            .spacing(2)
            .max_width(280),
    )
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
    let height = BODY / STACK as f32 - 1.0;
    let pressed = button(content)
        .padding([0, 5])
        .height(height)
        .style(flat(b.active))
        .on_press_maybe(b.message);
    // Types to start with open from beside it.
    let choose = b.choices.map(|message| {
        let arrow = container(text("▾").size(10)).center_y(Fill);
        button(arrow)
            .padding([0, 2])
            .height(height)
            .style(flat(false))
            .on_press(message)
    });
    row![hint(pressed, b.label, &b.keys, true)]
        .push(choose)
        .into()
}

/// How much of a panel there is room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Full,
    /// The small buttons are pictures alone.
    Compact,
    /// One button that opens the panel.
    Folded,
}

/// Messages for what is done to the ribbon itself.
pub struct About<M> {
    /// A button of this name was pressed with the other mouse button.
    pub menu: fn(String) -> M,
    /// The panel of this title is to be opened.
    pub open: fn(&'static str) -> M,
}

impl<M> Clone for About<M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M> Copy for About<M> {}

fn small_width(b: &Button<impl Sized>) -> f32 {
    let arrow = if b.choices.is_some() { 12.0 } else { 0.0 };
    b.label.chars().count() as f32 * 6.2 + 32.0 + arrow
}

impl<M> Panel<'_, M> {
    /// About how wide it is.
    fn width(&self, room: Room) -> f32 {
        let wide = match room {
            Room::Folded => width_of(self.title) + 2.0,
            _ => {
                let large = self.large.iter().map(|b| width_of(&b.label) + 1.0);
                let stacks = self.small.chunks(STACK).map(|stack| {
                    let widths = stack.iter().map(|b| match room {
                        Room::Full => small_width(b),
                        _ => 27.0,
                    });
                    widths.fold(0.0, f32::max) + 1.0
                });
                let more = self.more.as_ref().map_or(0.0, |_| MORE);
                large.sum::<f32>() + stacks.sum::<f32>() + more
            }
        };
        // Its title is never cut off, and there is a line after it.
        let title = self.title.chars().count() as f32 * 5.6;
        wide.max(title) + 11.0
    }
}

/// About as wide as anything but buttons is.
const MORE: f32 = 130.0;

/// Gives up the names of small buttons first, and then whole panels, starting
/// from the right, until the rest has room.
fn fit<M>(panels: &[Panel<'_, M>], width: f32) -> Vec<Room> {
    let mut rooms = vec![Room::Full; panels.len()];
    for next in [Room::Compact, Room::Folded] {
        for i in (0..panels.len()).rev() {
            let used = panels.iter().zip(&rooms).map(|(p, r)| p.width(*r));
            if used.sum::<f32>() <= width {
                return rooms;
            }
            if panels[i].width(next) < panels[i].width(rooms[i]) {
                rooms[i] = next;
            }
        }
    }
    rooms
}

fn folded<'a, M: Clone + 'a>(
    theme: &Theme,
    panel: &Panel<'a, M>,
    open: fn(&'static str) -> M,
) -> Element<'a, M> {
    let (ink, accent) = inks(theme, true);
    let first = panel.large.first().or(panel.small.first());
    let art = first.map_or(icons::UNFOLD, |b| b.art);
    let label = text(panel.title).size(11).line_height(1.15);
    let content = column![
        icons::show(art, 24.0, ink, accent),
        label.width(Fill).align_x(Center),
        text("▾").size(10).line_height(1.0),
    ]
    .spacing(2)
    .width(Fill)
    .align_x(Center);
    let pressed = button(content)
        .padding([4, 3])
        .width(width_of(panel.title))
        .height(HEIGHT - 8.0)
        .style(flat(false))
        .on_press(open(panel.title));
    container(pressed)
        .padding(iced::Padding::new(0.0).left(5.0).right(5.0).top(3.0))
        .into()
}

/// One panel by itself, under the button that it was folded into.
pub fn opened<'a, M: Clone + 'a>(
    theme: &Theme,
    panel: Panel<'a, M>,
    about: About<M>,
) -> (f32, Element<'a, M>) {
    let width = panel.width(Room::Full) + 8.0;
    let card = container(whole(theme, panel, Room::Full, about))
        .height(HEIGHT + 4.0)
        .style(container::bordered_box);
    (width, card.into())
}

/// The buttons of a panel with its title under them.
fn whole<'a, M: Clone + 'a>(
    theme: &Theme,
    panel: Panel<'a, M>,
    room: Room,
    about: About<M>,
) -> Element<'a, M> {
    // Pressing a button the other way offers to keep it at hand.
    let with_menu = |name: String, shown: Element<'a, M>| -> Element<'a, M> {
        mouse_area(shown).on_right_press((about.menu)(name)).into()
    };
    let mut body = row![].spacing(1).align_y(Center).height(BODY);
    for b in panel.large {
        body = body.push(with_menu(b.label.clone(), large(theme, b)));
    }
    let mut rest = panel.small.into_iter().peekable();
    while rest.peek().is_some() {
        let stack = rest.by_ref().take(STACK).map(|b| {
            let name = b.label.clone();
            let shown = match room {
                Room::Full => small(theme, b),
                _ => icon(theme, b, true),
            };
            with_menu(name, shown)
        });
        // Pictures alone are a little taller than their share.
        let gap = if room == Room::Full { 1.0 } else { 0.0 };
        body = body.push(Column::with_children(stack).height(BODY).spacing(gap));
    }
    body = body.push(panel.more);
    let title = text(panel.title)
        .size(10)
        .wrapping(text::Wrapping::None)
        .style(text::secondary);
    let title = container(title).center_x(Shrink).height(14);
    column![body, title]
        .align_x(alignment::Horizontal::Center)
        .spacing(2)
        .padding(iced::Padding::new(0.0).left(5.0).right(5.0).top(3.0))
        .into()
}

pub fn view<'a, M: Clone + 'a>(
    theme: &Theme,
    panels: Vec<Panel<'a, M>>,
    width: f32,
    about: About<M>,
) -> Element<'a, M> {
    let mut ribbon = row![].height(HEIGHT);
    let rooms = fit(&panels, width);
    for (panel, room) in panels.into_iter().zip(rooms) {
        let shown = match room {
            Room::Folded => folded(theme, &panel, about.open),
            _ => whole(theme, panel, room, about),
        };
        ribbon = ribbon
            .push(shown)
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
        let panel = |title| {
            let button = |label: &str| Button::new(icons::EYE, label, Some(()));
            Panel::new(
                title,
                vec![button("Large")],
                ["One", "Two and more", "Three"].map(button).into(),
            )
        };
        let panels = [panel("First"), panel("Second")];
        let wide = panels.iter().map(|p| p.width(Room::Full)).sum::<f32>();
        use Room::{Compact, Folded, Full};
        assert_eq!(fit(&panels, wide), [Full, Full]);
        assert_eq!(fit(&panels, wide - 1.0), [Full, Compact]);
        assert_eq!(fit(&panels, 10.0), [Folded, Folded]);
        assert!(width_of("Heating and cooling…") < width_of("Heatingandcooling…"));
    }
}
