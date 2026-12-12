//! Application state. Every change to the model is one transaction here.

use std::sync::Arc;
use std::time::Instant;

use iced::keyboard::{self, key};
use iced::widget::{
    button, column, container, mouse_area, pane_grid, pin, row, rule, sensor, space, stack, text,
};
use iced::{Element, Event, Fill, Subscription, Task, Theme, event, mouse, window};
use paramaxis_core::{Document, ElementId, Result};
use paramaxis_view::{Camera, Scene};

use crate::bench::Bench;
use crate::dock::{self, Dock, Panel};
use crate::properties::{self, Drafts};
use crate::schedule::{self, Schedule};
use crate::viewport::{self, View};
use crate::{history, sample};

#[derive(Debug, Clone)]
pub enum Message {
    Dock(dock::Message),
    View(viewport::Message),
    Properties(properties::Message),
    Schedule(schedule::Message),
    History(history::Message),
    Fit,
    ClearSelection,
    Frame(Instant),
    Captured(window::Screenshot),
}

pub struct App {
    pub doc: Document,
    pub view: View,
    pub schedule: Schedule,
    dock: Dock,
    drafts: Drafts,
    status: String,
    bench: Option<Bench>,
}

impl App {
    pub fn new(floors: usize, bench: bool) -> Self {
        let doc = sample::floors(floors).expect("the sample building is valid");
        Self::with_document(doc, bench)
    }

    pub fn with_document(doc: Document, bench: bool) -> Self {
        let scene = Arc::new(Scene::new(&doc));
        Self {
            view: View {
                camera: Camera::fit(scene.radius()),
                scene,
                selected: None,
            },
            schedule: Schedule::new(&doc),
            dock: Dock::new(),
            drafts: Drafts::new(),
            status: "Ready".into(),
            bench: bench.then(Bench::new),
            doc,
        }
    }

    pub fn title(&self) -> String {
        format!("{} - iced trial", paramaxis_core::APP_NAME)
    }

    pub fn theme(&self) -> Theme {
        Theme::Light
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Dock(message) => {
                if self.dock.update(message) {
                    return self.schedule.restore();
                }
            }
            Message::View(message) => {
                if let Some(picked) = self.view.update(message) {
                    self.select(picked);
                    if let Some(wall) = picked {
                        return self.schedule.reveal(wall);
                    }
                }
            }
            Message::Schedule(schedule::Message::Scrolled(v)) => self.schedule.scrolled(v),
            Message::Schedule(schedule::Message::Selected(id)) => self.select(Some(id)),
            Message::Properties(message) => self.edit_properties(message),
            Message::History(history::Message::Undo(count)) => {
                self.drafts.clear();
                self.doc.undo(count);
                self.model_changed();
            }
            Message::History(history::Message::Redo(count)) => {
                self.drafts.clear();
                self.doc.redo(count);
                self.model_changed();
            }
            Message::Fit => self.view.camera = Camera::fit(self.view.scene.radius()),
            Message::ClearSelection => self.select(None),
            Message::Frame(now) => {
                if let Some(mut bench) = self.bench.take() {
                    let task = bench.frame(now, self);
                    self.bench = Some(bench);
                    return task;
                }
            }
            Message::Captured(shot) => {
                crate::bench::save(&shot);
                return iced::exit();
            }
        }
        Task::none()
    }

    pub fn select(&mut self, id: Option<ElementId>) {
        // Anything half-typed belongs to the old selection.
        self.apply_drafts();
        self.view.selected = id;
    }

    fn edit_properties(&mut self, message: properties::Message) {
        use properties::Message as M;
        let Some(element) = self.view.selected else {
            return;
        };
        match message {
            M::Typed(parameter, typed) => {
                self.drafts.insert(parameter, typed);
            }
            M::Submitted | M::Left => self.apply_drafts(),
            M::Chose(parameter, value) => {
                self.apply_drafts();
                let name = self.doc.parameter(element, parameter).map(|p| p.name);
                self.change(&format!("Change {}", name.unwrap_or_default()), |t| {
                    t.set_parameter(element, parameter, value)
                });
            }
            M::TypeChose(id) => self.change("Change type", |t| t.change_type(element, id)),
        }
    }

    /// Applies each edited field as its own undo step.
    fn apply_drafts(&mut self) {
        let Some(element) = self.view.selected else {
            return;
        };
        for (id, typed) in std::mem::take(&mut self.drafts) {
            let Ok(parameter) = self.doc.parameter(element, id) else {
                continue;
            };
            match properties::parse(parameter.data_type, &typed) {
                Some(value) if parameter.value.as_ref() == Some(&value) => {}
                Some(value) => self.change(&format!("Change {}", parameter.name), |t| {
                    t.set_parameter(element, id, value)
                }),
                None => {
                    self.status = format!("{typed:?} is not a valid {}", parameter.name);
                }
            }
        }
    }

    /// Runs one transaction, then refreshes what depends on the model.
    pub fn change<T>(
        &mut self,
        name: &str,
        edit: impl FnOnce(&mut paramaxis_core::Transaction<'_>) -> Result<T>,
    ) {
        let started = Instant::now();
        match self.doc.transact(name, edit) {
            Ok(_) => {
                self.model_changed();
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                self.status = format!("{name} ({ms:.1} ms)");
            }
            Err(error) => self.status = format!("Not changed: {error}"),
        }
    }

    fn model_changed(&mut self) {
        // ponytail: rebuilds the whole scene; update only changed elements once models outgrow this.
        self.view.scene = Arc::new(Scene::new(&self.doc));
        self.schedule.refresh(&self.doc);
        if let Some(id) = self.view.selected
            && self.doc.category(id).is_err()
        {
            self.view.selected = None;
        }
        self.status = "Ready".into();
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let input = event::listen_with(global_input);
        if self.bench.is_some() {
            Subscription::batch([input, window::frames().map(Message::Frame)])
        } else {
            input
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let tool = |label, message: Option<Message>| {
            button(text(label).size(12))
                .padding([4, 10])
                .style(button::subtle)
                .on_press_maybe(message)
        };
        let can_undo = self.doc.undo_names().next().is_some();
        let can_redo = self.doc.redo_names().next().is_some();
        let toolbar = row![
            tool(
                "Undo",
                can_undo.then_some(Message::History(history::Message::Undo(1)))
            ),
            tool(
                "Redo",
                can_redo.then_some(Message::History(history::Message::Redo(1)))
            ),
            tool("Zoom to fit", Some(Message::Fit)),
        ]
        .padding(4)
        .spacing(2);
        let status = row![
            text(&self.status).size(12),
            space().width(Fill),
            text(format!("{} walls", self.schedule.walls.len())).size(12),
        ]
        .padding([4, 10]);
        column![toolbar, rule::horizontal(1), self.dock_area(), status].into()
    }

    fn dock_area(&self) -> Element<'_, Message> {
        let grid = pane_grid(&self.dock.panes, |pane, tabs, _| {
            let labels = tabs.panels.iter().map(|&panel| {
                let active = panel == tabs.active();
                let label = container(text(panel.title()).size(12))
                    .padding([4, 10])
                    .style(move |theme: &Theme| tab_style(theme, active));
                mouse_area(label)
                    .on_press(Message::Dock(dock::Message::Pressed(pane, panel)))
                    .into()
            });
            let bar = pane_grid::TitleBar::new(row(labels)).style(|theme: &Theme| {
                container::background(theme.extended_palette().background.weak.color)
            });
            pane_grid::Content::new(self.panel(tabs.active()))
                .title_bar(bar)
                .style(container::bordered_box)
        })
        .spacing(dock::SPACING)
        .min_size(dock::MIN_PANE)
        .on_drag(|e| Message::Dock(dock::Message::PaneDragged(e)))
        .on_resize(6, |e| Message::Dock(dock::Message::Resized(e)));

        let mut area = mouse_area(grid);
        // Only listen while a tab is held, so idle pointer movement costs nothing.
        if self.dock.is_pressed() {
            area = area.on_move(|p| Message::Dock(dock::Message::Moved(p)));
        }
        let mut layers = stack![area];
        if let Some(r) = self.dock.drop_preview() {
            let preview =
                container(space())
                    .width(r.width)
                    .height(r.height)
                    .style(|theme: &Theme| {
                        let color = theme.palette().primary;
                        container::background(color.scale_alpha(0.25))
                            .border(iced::border::width(2).color(color))
                    });
            layers = layers.push(pin(preview).position(r.position()));
        }
        let resized = |size| Message::Dock(dock::Message::AreaChanged(size));
        sensor(layers.width(Fill).height(Fill))
            .on_show(resized)
            .on_resize(resized)
            .into()
    }

    fn panel(&self, panel: Panel) -> Element<'_, Message> {
        let selected = self.view.selected;
        match panel {
            Panel::View => self.view.view().map(Message::View),
            Panel::Properties => {
                properties::view(&self.doc, selected, &self.drafts).map(Message::Properties)
            }
            Panel::Schedule => self
                .schedule
                .view(&self.doc, selected)
                .map(Message::Schedule),
            Panel::History => history::view(&self.doc).map(Message::History),
        }
    }
}

fn tab_style(theme: &Theme, active: bool) -> container::Style {
    let palette = theme.extended_palette();
    if active {
        container::background(palette.background.base.color).color(palette.background.base.text)
    } else {
        container::Style::default().color(palette.background.strongest.color)
    }
}

fn global_input(event: Event, status: event::Status, _: window::Id) -> Option<Message> {
    match event {
        // A tab drag ends wherever the button comes up, whoever else handled it.
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(Message::Dock(dock::Message::Released))
        }
        // A text field being edited keeps its own keys.
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
            if status == event::Status::Ignored =>
        {
            match key.as_ref() {
                key::Key::Named(key::Named::Escape) => Some(Message::ClearSelection),
                key::Key::Character("z") if modifiers.command() => {
                    Some(Message::History(if modifiers.shift() {
                        history::Message::Redo(1)
                    } else {
                        history::Message::Undo(1)
                    }))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::Id;
    use iced::{Point, Rectangle, Settings, Size};
    use iced_test::simulator::{self, Simulator};
    use paramaxis_core::{BuiltIn, Value};

    const SIZE: Size = Size::new(1600.0, 1000.0);

    /// Drives the app as the iced runtime does: events go through the real
    /// widgets, and the messages they produce go to `update`.
    struct Ui(App);

    impl Ui {
        fn new() -> Self {
            let doc = sample::floors(2).unwrap();
            let mut ui = Self(App::with_document(doc, false));
            let redraw = window::Event::RedrawRequested(Instant::now());
            ui.act(|s| drop(s.simulate([Event::Window(redraw)])));
            assert!(ui.0.dock.drop_preview().is_none());
            ui
        }

        fn act(&mut self, run: impl FnOnce(&mut Simulator<'_, Message>)) {
            let messages: Vec<_> = {
                let mut simulator = Simulator::with_size(Settings::default(), SIZE, self.0.view());
                run(&mut simulator);
                simulator.into_messages().collect()
            };
            for message in messages {
                let _ = self.0.update(message);
            }
        }

        /// Sends one event with the pointer at `at`, then offers it to the app's
        /// own subscription, as the runtime would.
        fn event(&mut self, at: Point, event: Event) {
            let mut status = event::Status::Ignored;
            self.act(|s| {
                s.point_at(at);
                status = s.simulate([event.clone()])[0];
            });
            if let Some(message) = global_input(event, status, window::Id::unique()) {
                let _ = self.0.update(message);
            }
        }

        fn press(&mut self, at: Point, button: mouse::Button) {
            self.event(at, Event::Mouse(mouse::Event::ButtonPressed(button)));
        }

        fn release(&mut self, at: Point, button: mouse::Button) {
            self.event(at, Event::Mouse(mouse::Event::ButtonReleased(button)));
        }

        fn move_to(&mut self, at: Point) {
            self.event(at, Event::Mouse(mouse::Event::CursorMoved { position: at }));
        }

        fn key(&mut self, key: &str, modifiers: keyboard::Modifiers) {
            let key = key::Key::Character(key.into());
            self.event(
                Point::ORIGIN,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: key.clone(),
                    modified_key: key,
                    physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                    location: keyboard::Location::Standard,
                    modifiers,
                    text: None,
                    repeat: false,
                }),
            );
        }

        fn centre_of(&mut self, label: &str) -> Point {
            let mut bounds = Rectangle::default();
            self.act(|s| bounds = s.find(label).expect(label).bounds());
            bounds.center()
        }

        /// Replaces a field's contents and presses Enter.
        fn enter(&mut self, field: &'static str, typed: &str) {
            self.act(|s| {
                s.click(Id::new(field)).expect(field);
                // Two more clicks make a triple click, which selects everything.
                s.simulate(simulator::click());
                s.simulate(simulator::click());
                s.typewrite(typed);
                s.tap_key(key::Named::Enter);
            });
        }

        fn select_first_wall(&mut self) -> ElementId {
            let wall = self.0.schedule.walls[0];
            let _ = self
                .0
                .update(Message::Schedule(schedule::Message::Selected(wall)));
            wall
        }

        fn base_offset(&self, wall: ElementId) -> Value {
            let p = self.0.doc.parameter(wall, BuiltIn::BaseOffset).unwrap();
            p.value.unwrap()
        }
    }

    #[test]
    fn typing_in_properties_edits_the_model_and_undo_reverts_it() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        let before = ui.0.doc.clone();
        ui.enter("Base Offset", "150");
        assert_eq!(ui.base_offset(wall), Value::Length(150.0));
        assert_eq!(ui.0.doc.undo_names().next(), Some("Change Base Offset"));

        ui.key("z", keyboard::Modifiers::COMMAND);
        assert!(ui.0.doc.same_contents(&before));
        ui.key(
            "z",
            keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
        );
        assert_eq!(ui.base_offset(wall), Value::Length(150.0));
    }

    #[test]
    fn bad_input_changes_nothing_and_says_why() {
        let mut ui = Ui::new();
        ui.select_first_wall();
        let before = ui.0.doc.clone();
        ui.enter("Base Offset", "tall");
        assert!(ui.0.status.contains("not a valid Base Offset"));
        // Valid to type, but it would turn the wall upside down.
        ui.enter("Base Offset", "5 m");
        assert!(ui.0.status.starts_with("Not changed"), "{}", ui.0.status);
        assert!(ui.0.doc.same_contents(&before));
    }

    #[test]
    fn leaving_the_palette_applies_what_was_typed() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        ui.act(|s| {
            s.click(Id::new("Mark")).unwrap();
            s.typewrite("W1");
        });
        assert_eq!(ui.0.drafts.len(), 1);
        let inside = ui.centre_of("Base Offset");
        ui.act(|s| {
            let moved = |position| Event::Mouse(mouse::Event::CursorMoved { position });
            s.point_at(inside);
            s.simulate([moved(inside)]);
            s.point_at(Point::new(1200.0, 300.0));
            s.simulate([moved(Point::new(1200.0, 300.0))]);
        });
        let mark = ui.0.doc.parameter(wall, BuiltIn::Mark).unwrap().value;
        assert_eq!(mark, Some(Value::Text("W1".into())));
        assert!(ui.0.drafts.is_empty());
    }

    #[test]
    fn clicking_a_wall_in_the_view_selects_it() {
        let mut ui = Ui::new();
        ui.press(Point::new(975.0, 340.0), mouse::Button::Left);
        assert!(ui.0.view.selected.is_some());
        ui.press(Point::new(370.0, 70.0), mouse::Button::Left);
        assert_eq!(ui.0.view.selected, None);
    }

    #[test]
    fn dragging_a_tab_moves_its_panel() {
        let mut ui = Ui::new();
        let history = ui.centre_of("History");
        let target = Point::new(175.0, 350.0);
        ui.press(history, mouse::Button::Left);
        ui.move_to(history);
        ui.move_to(target);
        assert!(ui.0.dock.drop_preview().is_some());
        ui.release(target, mouse::Button::Left);
        assert_eq!(ui.0.dock.panes.len(), 3);
        // Both tabs now share a bar.
        let (a, b) = (ui.centre_of("Properties"), ui.centre_of("History"));
        assert_eq!(a.y, b.y);
        assert!(a.x < b.x);
    }

    #[test]
    fn only_rows_on_screen_are_built() {
        let mut ui = Ui::new();
        let mut rows = 0;
        ui.act(|s| {
            // Counts cells showing the type name, of which each row has one.
            let _ = s.find(|c: iced_test::selector::Candidate<'_>| {
                if let iced_test::selector::Candidate::Text { content, .. } = c {
                    rows += usize::from(content == "Generic - 200mm");
                }
                None::<iced_test::selector::Text>
            });
        });
        assert!(
            (5..60).contains(&rows),
            "{rows} of {}",
            ui.0.schedule.walls.len()
        );
    }
}
