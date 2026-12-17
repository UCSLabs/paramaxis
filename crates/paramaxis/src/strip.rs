//! The tabs of the ribbon, and what happens when there is no room for it all:
//! what is folded away, and what opens over the rest.

use std::collections::BTreeSet;
use std::sync::Arc;

use iced::widget::{
    button, column, container, mouse_area, opaque, pin, responsive, row, space, stack, text,
};
use iced::{Element, Fill, Point, Theme};

use crate::app::{App, Message, Tab};
use crate::menu::{self, Item};
use crate::settings::{Selecting, Settings, Switch};
use crate::{icons, ribbon};

/// Down to the bottom of the tabs.
const TOP: f32 = 58.0;

/// Something open from the ribbon.
#[derive(Debug, Clone, PartialEq)]
pub enum Strip {
    Close,
    /// The tabs that there is no room for.
    Tabs(Vec<Tab>),
    /// A panel that there is no room for.
    Panel(&'static str),
    /// Which tabs to have at all.
    Choose,
    /// What can be done with a button on the ribbon.
    Button(String),
    /// The same for one of those added along the top.
    Quick(usize),
}

/// A change to what is remembered from one time to the next.
#[derive(Debug, Clone, PartialEq)]
pub enum Preference {
    /// Folds the ribbon away, or brings it back.
    Fold,
    ShowTab(Tab, bool),
    /// Puts a panel of a tab away, or brings it back.
    ShowPanel(Tab, String, bool),
    AddQuick(String),
    RemoveQuick(usize),
    /// Swaps a button of the top bar with the one after it.
    SwapQuick(usize),
    Switch(Switch),
    Measures(paramaxis_tools::Measures),
}

impl Settings {
    fn shows(&self, tab: Tab) -> bool {
        // What is selected always needs somewhere to say what can be done.
        tab == Tab::Modify || !self.hidden.iter().any(|name| name == tab.name())
    }

    pub fn shows_panel(&self, tab: Tab, panel: &str) -> bool {
        let hidden = |(t, p): &(String, String)| t == tab.name() && p == panel;
        !self.hidden_panels.iter().any(hidden)
    }
}

fn named(name: &str) -> Option<Tab> {
    Tab::ALL.into_iter().find(|t| t.name() == name)
}

/// Splits tabs, each with its width, into those that there is room for and the
/// rest. The one in use is always among the first.
fn split(tabs: &[(Tab, f32)], used: Tab, width: f32) -> (Vec<Tab>, Vec<Tab>) {
    let own = tabs.iter().find(|(t, _)| *t == used).map_or(0.0, |t| t.1);
    let mut left = width - own;
    let mut full = false;
    let (shown, rest): (Vec<_>, Vec<_>) = tabs.iter().partition(|(tab, wide)| {
        if *tab == used {
            return true;
        }
        left -= wide;
        // Once one is left out, so are all after it.
        full |= left < 0.0;
        !full
    });
    let only = |all: Vec<(Tab, f32)>| all.into_iter().map(|(t, _)| t).collect();
    (only(shown), only(rest))
}

impl App {
    fn tab_name(&self, tab: Tab) -> (String, bool) {
        match tab {
            Tab::Modify => self.modify_name(),
            tab => (tab.name().into(), false),
        }
    }

    fn about() -> ribbon::About<Message> {
        ribbon::About {
            menu: |name| Message::Strip(Strip::Button(name)),
            open: |title| Message::Strip(Strip::Panel(title)),
        }
    }

    pub fn ribbon(&self) -> Element<'_, Message> {
        let fitted = responsive(|size| {
            let mut panels = self.panels(self.tab);
            panels.retain(|p| self.preferences.shows_panel(self.tab, p.title));
            ribbon::view(&self.theme(), panels, size.width, Self::about())
        });
        container(fitted).height(ribbon::HEIGHT).into()
    }

    /// The ribbon over everything else, while it is only wanted for a moment.
    pub fn peeked(&self) -> Option<Element<'_, Message>> {
        if !self.peek {
            return None;
        }
        let close = Message::Strip(Strip::Close);
        let below = opaque(
            mouse_area(space().width(Fill).height(Fill))
                .on_press(close.clone())
                .on_right_press(close),
        );
        // The tabs above can still be pressed.
        Some(column![space().height(TOP), opaque(self.ribbon()), below].into())
    }

    pub fn open_strip(&mut self, strip: Strip, at: Point) {
        match strip {
            Strip::Close => {
                // One thing at a time, if a panel is open over the ribbon.
                if self.strip.take().is_none() {
                    self.peek = false;
                }
            }
            strip => self.strip = Some((strip, at)),
        }
    }

    pub fn prefer(&mut self, change: Preference) {
        let preferences = &mut self.preferences;
        match change {
            Preference::Fold => {
                preferences.folded = !preferences.folded;
                self.peek = false;
            }
            Preference::ShowTab(tab, show) => {
                preferences.hidden.retain(|name| name != tab.name());
                if !show {
                    preferences.hidden.push(tab.name().into());
                }
                let shown = |tab: &Tab| preferences.shows(*tab);
                if !shown(&self.tab) {
                    self.tab = Tab::ALL.into_iter().find(shown).unwrap_or(Tab::Modify);
                }
            }
            Preference::ShowPanel(tab, panel, show) => {
                let pair = (tab.name().to_string(), panel);
                preferences.hidden_panels.retain(|p| *p != pair);
                if !show {
                    preferences.hidden_panels.push(pair);
                }
            }
            Preference::AddQuick(label) => {
                let button = (self.tab.name().into(), label);
                if !preferences.quick.contains(&button) {
                    preferences.quick.push(button);
                }
            }
            Preference::RemoveQuick(i) => {
                if i < preferences.quick.len() {
                    preferences.quick.remove(i);
                }
            }
            Preference::SwapQuick(i) => {
                if i + 1 < preferences.quick.len() {
                    preferences.quick.swap(i, i + 1);
                }
            }
            Preference::Measures(measures) => {
                preferences.measures = measures;
                self.hold_back();
            }
            Preference::Switch(switch) => {
                let on = preferences.selecting.of(switch);
                *on = !*on;
                self.type_menu = None;
                self.hold_back();
            }
        }
        self.preferences.save();
    }

    /// Has every view pick only what can be selected.
    pub fn hold_back(&mut self) {
        let now = self.preferences.selecting;
        let skip = match now.links && now.pinned {
            true => BTreeSet::new(),
            false => self.doc.held_back(!now.links, !now.pinned),
        };
        let skip = Arc::new(skip);
        for plan in self.plans.values_mut() {
            plan.selecting = now;
            plan.measures = self.preferences.measures;
            plan.skip = skip.clone();
        }
        for elevation in self.elevations.values_mut() {
            elevation.skip = skip.clone();
            elevation.drags = now.drags;
        }
        self.view.skip = skip.clone();
        self.view.drags = Some(now.drags);
        for waiting in self.waiting.values_mut() {
            waiting.view.skip = skip.clone();
            waiting.view.drags = Some(now.drags);
        }
    }

    /// What can be selected, as a list to turn on and off.
    pub fn switches(&self) -> Vec<Item<Message>> {
        let mut now = self.preferences.selecting;
        let items = Selecting::ALL.map(|switch| Item::Action {
            label: switch.name().into(),
            shortcut: if *now.of(switch) { "✓" } else { "" }.into(),
            message: Some(Message::Preference(Preference::Switch(switch))),
        });
        items.into()
    }

    /// The same as pictures, for along the bottom.
    pub fn switch_buttons(&self, theme: &Theme) -> Element<'_, Message> {
        let mut now = self.preferences.selecting;
        let shown = Selecting::ALL.map(|switch| {
            let art = match switch {
                Switch::Links => icons::IMPORT,
                Switch::Pinned => icons::PIN,
                Switch::Underlay => icons::LAYERS,
                Switch::Faces => icons::FLOOR,
                Switch::Drags => icons::MOVE,
            };
            let message = Message::Preference(Preference::Switch(switch));
            let button = ribbon::Button::new(art, switch.name(), Some(message));
            ribbon::icon(theme, button.active(*now.of(switch)), false)
        });
        row(shown).spacing(1).into()
    }

    /// The buttons that were added along the top, where they can be found now.
    pub fn quick_buttons(&self, theme: &Theme) -> Option<Element<'_, Message>> {
        let quick = &self.preferences.quick;
        let buttons = quick.iter().enumerate().filter_map(|(i, (tab, label))| {
            let mut panels = self.panels(named(tab)?).into_iter();
            let found = panels.find_map(|p| p.take(label))?;
            let shown = mouse_area(ribbon::icon(theme, found, true));
            let menu = Message::Strip(Strip::Quick(i));
            Some(shown.on_right_press(menu).into())
        });
        (!quick.is_empty()).then(|| row(buttons).spacing(1).into())
    }

    /// File, and then a tab for each kind of work.
    pub fn tabs(&self) -> Element<'_, Message> {
        let shade =
            |theme: &Theme| container::background(theme.extended_palette().background.weak.color);
        let bar = responsive(|size| self.tabs_in(size.width));
        let bar = mouse_area(bar).on_right_press(Message::Strip(Strip::Choose));
        container(bar)
            .padding(iced::Padding::new(0.0).left(6.0).right(6.0).top(2.0))
            .width(Fill)
            .height(28)
            .style(shade)
            .into()
    }

    fn tabs_in(&self, width: f32) -> Element<'_, Message> {
        const PADDING: f32 = 9.0;
        let sketching = self.is_sketching();
        let file = button(text("File").size(12))
            .padding([5, 14])
            .style(|theme: &Theme, status| button::Style {
                border: iced::border::rounded(3),
                ..button::primary(theme, status)
            })
            .on_press(Message::FileMenu(true));
        let wanted = Tab::ALL.into_iter().filter(|t| self.preferences.shows(*t));
        let wanted = wanted.map(|tab| {
            let letters = self.tab_name(tab).0.chars().count() as f32;
            (tab, letters * 6.8 + 2.0 * PADDING)
        });
        let wanted: Vec<_> = wanted.collect();
        // Less File, the list of others and what folds the ribbon away.
        let (shown, rest) = split(&wanted, self.tab, width - 62.0 - 62.0 - 30.0);
        let tabs = shown.into_iter().map(|tab| {
            let (name, special) = self.tab_name(tab);
            let active = tab == self.tab;
            button(text(name).size(12).wrapping(text::Wrapping::None))
                .padding([5.0, PADDING])
                .style(move |theme: &Theme, status| {
                    let palette = theme.extended_palette();
                    let mut style = button::text(theme, status);
                    let plain = theme.palette().text;
                    style.text_color = match (special, active) {
                        (true, _) => theme.palette().success,
                        (false, true) => theme.palette().primary,
                        (false, false) => plain.scale_alpha(0.8),
                    };
                    if active {
                        style.background = Some(palette.background.weakest.color.into());
                        let radius = iced::border::top(4);
                        style.border = iced::Border::default().rounded(radius);
                    }
                    style
                })
                // Nothing else can be started in the middle of a sketch.
                .on_press_maybe((!sketching).then_some(Message::Tab(tab)))
                .into()
        });
        let more = (!rest.is_empty()).then(|| {
            let open = Message::Strip(Strip::Tabs(rest));
            button(text("More ▾").size(12).wrapping(text::Wrapping::None))
                .padding([5.0, PADDING])
                .style(button::text)
                .on_press_maybe((!sketching).then_some(open))
        });
        let (art, label) = match self.preferences.folded {
            true => (icons::UNFOLD, "Keep the ribbon open"),
            false => (icons::FOLD, "Fold the ribbon away"),
        };
        let fold = Message::Preference(Preference::Fold);
        let fold = ribbon::Button::new(art, label, Some(fold));
        row![file, space().width(6), row(tabs)]
            .push(more)
            .push(space().width(Fill))
            .push(ribbon::icon(&self.theme(), fold, true))
            .align_y(iced::alignment::Vertical::Bottom)
            .into()
    }

    /// What is open from the ribbon, over everything else.
    pub fn strip_open(&self) -> Option<Element<'_, Message>> {
        let (strip, at) = self.strip.as_ref()?;
        let close = Message::Strip(Strip::Close);
        let action = |label: String, change| Item::Action {
            label,
            shortcut: String::new(),
            message: Some(change),
        };
        Some(match strip {
            Strip::Close => return None,
            Strip::Panel(title) => {
                let (title, x) = (*title, at.x);
                let placed = responsive(move |size| {
                    let mut panels = self.panels(self.tab).into_iter();
                    let Some(panel) = panels.find(|p| p.title == title) else {
                        return space().into();
                    };
                    let (width, card) = ribbon::opened(&self.theme(), panel, Self::about());
                    let x = (x - width / 2.0).min(size.width - width).max(0.0);
                    let at = Point::new(x, TOP + ribbon::HEIGHT);
                    pin(opaque(card)).position(at).into()
                });
                let outside = mouse_area(space().width(Fill).height(Fill))
                    .on_press(close.clone())
                    .on_right_press(close);
                opaque(stack![outside, placed])
            }
            Strip::Tabs(tabs) => {
                let items = move || {
                    let item = |t: &Tab| action(self.tab_name(*t).0, Message::Tab(*t));
                    tabs.iter().map(item).collect()
                };
                menu::overlay(Point::new(at.x, TOP), items, close)
            }
            Strip::Choose => {
                let items = move || {
                    let all = Tab::ALL.into_iter().filter(|t| *t != Tab::Modify);
                    let item = |tab: Tab| {
                        let shown = self.preferences.shows(tab);
                        let change = Preference::ShowTab(tab, !shown);
                        Item::Toggle(tab.name().into(), shown, Message::Preference(change))
                    };
                    let mut items: Vec<_> = all.map(item).collect();
                    // Panels put away come back from here.
                    let hidden = self.preferences.hidden_panels.iter();
                    let hidden = hidden.filter_map(|(tab, panel)| {
                        let change = Preference::ShowPanel(named(tab)?, panel.clone(), true);
                        let label = format!("{tab}: {panel}");
                        Some(Item::Toggle(label, false, Message::Preference(change)))
                    });
                    let hidden: Vec<_> = hidden.collect();
                    if !hidden.is_empty() {
                        items.push(Item::Rule);
                        items.extend(hidden);
                    }
                    items
                };
                menu::overlay(*at, items, close)
            }
            Strip::Button(label) => {
                let items = move || {
                    let add = Preference::AddQuick(label.clone());
                    let mut items = vec![action(
                        format!("Add {label} to the top bar"),
                        Message::Preference(add),
                    )];
                    let panels = self.panels(self.tab).into_iter();
                    let mut panels = panels.filter(|p| p.runs(|_| false, label));
                    if let Some(panel) = panels.next() {
                        let title = panel.title;
                        let hide = Preference::ShowPanel(self.tab, title.into(), false);
                        items.push(action(
                            format!("Put away the {title} panel"),
                            Message::Preference(hide),
                        ));
                    }
                    items
                };
                menu::overlay(*at, items, close)
            }
            Strip::Quick(i) => {
                let count = self.preferences.quick.len();
                let items = move || {
                    let remove = Preference::RemoveQuick(*i);
                    let mut items = vec![];
                    if *i > 0 {
                        let left = Preference::SwapQuick(*i - 1);
                        items.push(action("Move left".into(), Message::Preference(left)));
                    }
                    if *i + 1 < count {
                        let right = Preference::SwapQuick(*i);
                        items.push(action("Move right".into(), Message::Preference(right)));
                    }
                    items.push(action(
                        "Take off the top bar".into(),
                        Message::Preference(remove),
                    ));
                    items
                };
                menu::overlay(*at, items, close)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_in_use_is_kept_when_others_are_left_out() {
        let tabs = [Tab::Architecture, Tab::Structure, Tab::View, Tab::Manage].map(|t| (t, 50.0));
        let all = |used, width| split(&tabs, used, width);
        assert_eq!(all(Tab::View, 200.0).1, []);
        let (shown, rest) = all(Tab::Manage, 110.0);
        assert_eq!(shown, [Tab::Architecture, Tab::Manage]);
        assert_eq!(rest, [Tab::Structure, Tab::View]);
        assert_eq!(all(Tab::View, 0.0).0, [Tab::View]);
    }
}
