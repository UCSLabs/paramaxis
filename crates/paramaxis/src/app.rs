//! Application state. Every change to the model is one transaction here.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use iced::keyboard::{self, key};
use iced::widget::{
    button, column, container, mouse_area, pane_grid, pin, row, rule, sensor, space, stack, text,
};
use iced::{Center, Element, Event, Fill, Subscription, Task, Theme, event, mouse, window};
use paramaxis_core::{Document, ElementId, Result};
use paramaxis_tools::{Clicked, SnapKind, SnapOverride, WallSettings, WallTool, pick};
use paramaxis_view::{Camera, Scene};

use crate::bench::Bench;
use crate::dock::{self, Dock, Panel};
use crate::files::{self, Files};
use crate::plan::{self, Plan, Shapes};
use crate::properties::{self, Drafts};
use crate::schedule::{self, Schedule};
use crate::tool_options::{self, Texts};
use crate::viewport::{self, View};
use crate::{browser, history, sample};

#[derive(Debug, Clone)]
pub enum Message {
    Dock(dock::Message),
    File(files::Message),
    Open(browser::Open),
    View(viewport::Message),
    Plan(ElementId, plan::Message),
    ToolOptions(tool_options::Message),
    Properties(properties::Message),
    Schedule(schedule::Message),
    History(history::Message),
    Run(Command),
    Key(keyboard::Key, keyboard::Modifiers),
    Frame(Instant),
    Captured(window::Screenshot),
}

/// Something a button or a typed shortcut can do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Wall,
    Modify,
    Fit,
    Delete,
    Snap(SnapOverride),
}

/// Shortcuts are typed one letter after another, with no modifier key.
const SHORTCUTS: [(&str, Command); 10] = [
    ("WA", Command::Wall),
    ("MD", Command::Modify),
    ("ZF", Command::Fit),
    ("DE", Command::Delete),
    ("SE", Command::Snap(SnapOverride::Only(SnapKind::Endpoint))),
    ("SM", Command::Snap(SnapOverride::Only(SnapKind::Midpoint))),
    (
        "SI",
        Command::Snap(SnapOverride::Only(SnapKind::Intersection)),
    ),
    (
        "SP",
        Command::Snap(SnapOverride::Only(SnapKind::Perpendicular)),
    ),
    ("SN", Command::Snap(SnapOverride::Only(SnapKind::Nearest))),
    ("SO", Command::Snap(SnapOverride::Off)),
];

pub struct App {
    pub doc: Document,
    pub files: Files,
    pub view: View,
    /// Whether the 3D view still frames the whole model by itself.
    auto_fit: bool,
    /// Every wall after joining, kept up to date with the document.
    pub shapes: Shapes,
    pub plans: BTreeMap<ElementId, Plan>,
    pub schedule: Schedule,
    dock: Dock,
    /// The active tool, if not simply selecting.
    tool: Option<WallTool>,
    /// The wall tool's options while it is not active.
    settings: WallSettings,
    texts: Texts,
    drafts: Drafts,
    /// The start of a typed shortcut.
    keys: String,
    /// Something to tell the user, until they do something else.
    pub notice: Option<String>,
    bench: Option<Bench>,
}

impl App {
    /// Starts a new project, or a sample building of `floors`.
    pub fn new(floors: Option<usize>, bench: bool) -> Self {
        let doc = match floors {
            Some(floors) => sample::floors(floors),
            None => sample::empty(),
        };
        Self::with_document(doc.expect("the starting model is valid"), bench)
    }

    /// Starts with a file if one is given, and otherwise as [`Self::new`].
    pub fn start(
        floors: Option<usize>,
        file: Option<std::path::PathBuf>,
        bench: bool,
    ) -> (Self, Task<Message>) {
        let app = Self::new(floors, bench);
        let task = file.map_or_else(Task::none, |path| files::read(path).map(Message::File));
        (app, task)
    }

    /// Replaces the document, keeping only the window itself.
    pub fn replace_document(&mut self, doc: Document, files: Files) {
        *self = Self::with_document(doc, false);
        self.files = files;
    }

    pub fn with_document(doc: Document, bench: bool) -> Self {
        let shapes = doc.wall_shapes();
        let scene = Arc::new(Scene::new(&shapes));
        let level = *doc.levels().first().expect("a project has a level");
        Self {
            view: View {
                camera: Camera::fit(scene.centre(), scene.radius()),
                scene,
                selected: None,
            },
            auto_fit: true,
            plans: BTreeMap::from([(level, Plan::new(&doc, &shapes, level))]),
            shapes,
            schedule: Schedule::new(&doc),
            dock: Dock::new(level),
            tool: None,
            settings: WallSettings::new(doc.default_wall_type()),
            texts: Texts::new(),
            drafts: Drafts::new(),
            keys: String::new(),
            notice: None,
            bench: bench.then(Bench::new),
            files: Files::new(&doc),
            doc,
        }
    }

    pub fn title(&self) -> String {
        let changed = if self.files.is_modified(&self.doc) {
            "*"
        } else {
            ""
        };
        format!(
            "{}{changed} - {}",
            self.files.name(),
            paramaxis_core::APP_NAME
        )
    }

    pub fn theme(&self) -> Theme {
        Theme::Light
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::File(message) => return self.update_file(message).map(Message::File),
            Message::Dock(message) => {
                if self.dock.update(message) {
                    self.sync_plans();
                    return self.schedule.restore();
                }
            }
            Message::Open(browser::Open(panel)) => {
                self.dock.open(panel);
                self.sync_plans();
                return self.schedule.restore();
            }
            Message::View(message) => {
                self.auto_fit &= matches!(message, viewport::Message::Pick { .. });
                if let Some(picked) = self.view.update(message) {
                    return self.pick(picked);
                }
            }
            Message::Plan(level, message) => return self.update_plan(level, message),
            Message::ToolOptions(message) => {
                if let Some(tool) = &mut self.tool {
                    tool_options::update(&mut tool.settings, &mut self.texts, message);
                    tool.refresh_preview(&mut self.doc);
                }
            }
            Message::Schedule(schedule::Message::Scrolled(v)) => self.schedule.scrolled(v),
            Message::Schedule(schedule::Message::Selected(id)) => {
                self.run(Command::Modify);
                self.select(Some(id));
            }
            Message::Properties(message) => self.edit_properties(message),
            Message::History(message) => self.travel(message),
            Message::Run(command) => self.run(command),
            Message::Key(key, modifiers) => {
                if let Some(message) = files::shortcut(&key, modifiers, &self.files) {
                    return self.update(Message::File(message));
                }
                // Nothing behind a prompt responds.
                if !self.files.is_blocking() {
                    self.key(&key, modifiers);
                }
            }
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

    /// Keeps a drawing for each plan that has a tab, and no others.
    fn sync_plans(&mut self) {
        let open = self.dock.open_plans();
        self.plans.retain(|level, _| open.contains(level));
        for level in open {
            let plan = || Plan::new(&self.doc, &self.shapes, level);
            self.plans.entry(level).or_insert_with(plan);
        }
    }

    fn update_plan(&mut self, level: ElementId, message: plan::Message) -> Task<Message> {
        let Some(plan) = self.plans.get_mut(&level) else {
            return Task::none();
        };
        match message {
            plan::Message::ViewChanged(view) => plan.set_view(Some(view)),
            plan::Message::Hovered(id) => plan.hovered = id,
            plan::Message::Pointer(pointer) => {
                if let Some(tool) = &mut self.tool {
                    tool.pointer(&mut self.doc, level, &plan.walls, pointer);
                }
            }
            plan::Message::Clicked(pointer, view) => {
                self.notice = None;
                self.keys.clear();
                let Some(tool) = &mut self.tool else {
                    let picked = pick(&plan.walls, pointer.at, pointer.reach / 2.0);
                    return self.pick(picked);
                };
                // Otherwise the plan would refit, and move under the pointer, as walls appear.
                plan.set_view(Some(view));
                let clicked = tool.click(&mut self.doc, level, &plan.walls, pointer);
                self.drawn(level, clicked);
            }
        }
        Task::none()
    }

    /// Starts drawing at a point, for benchmarking.
    pub fn start_wall(&mut self, level: ElementId, pointer: paramaxis_tools::Pointer) {
        if let (Some(tool), Some(plan)) = (&mut self.tool, self.plans.get(&level)) {
            let started = tool.click(&mut self.doc, level, &plan.walls, pointer);
            self.drawn(level, started);
        }
    }

    /// Follows up a click or Enter in the wall tool.
    fn drawn(&mut self, level: ElementId, result: Result<Clicked>) {
        match result {
            Ok(Clicked::Placed(ids)) => {
                self.model_changed();
                let shown = |id| {
                    self.plans
                        .get(&level)
                        .is_some_and(|p| p.walls.iter().any(|w| w.id == id))
                };
                if !ids.iter().any(|id| shown(*id)) {
                    self.notice = Some("The new wall is outside the range this plan shows.".into());
                }
            }
            Ok(Clicked::Started | Clicked::Ignored) => {}
            Err(error) => self.notice = Some(format!("Not drawn: {error}")),
        }
    }

    pub fn run(&mut self, command: Command) {
        self.notice = None;
        self.keys.clear();
        match command {
            Command::Wall => {
                self.select(None);
                match &mut self.tool {
                    Some(tool) => tool.restart(),
                    None => self.tool = Some(WallTool::new(self.settings.clone())),
                }
                if !self
                    .plans
                    .keys()
                    .any(|l| self.dock.is_visible(Panel::Plan(*l)))
                {
                    self.notice = Some("Open a floor plan to draw walls in.".into());
                }
            }
            Command::Modify => {
                if let Some(tool) = self.tool.take() {
                    self.settings = tool.settings;
                }
                self.texts.clear();
            }
            Command::Fit => {
                self.auto_fit = true;
                self.fit_scene();
                for plan in self.plans.values_mut() {
                    plan.set_view(None);
                }
            }
            Command::Delete => {
                if let Some(id) = self.view.selected {
                    // Edits still being typed go with the element.
                    self.drafts.clear();
                    self.change("Delete Selection", |t| t.delete(id));
                }
            }
            Command::Snap(mode) => {
                if let Some(tool) = &mut self.tool {
                    tool.override_snap(mode);
                }
            }
        }
    }

    fn travel(&mut self, message: history::Message) {
        self.notice = None;
        self.drafts.clear();
        match message {
            history::Message::Undo(count) => self.doc.undo(count),
            history::Message::Redo(count) => self.doc.redo(count),
        };
        // The chain may have lost the wall it was continuing from.
        if let Some(tool) = &mut self.tool {
            tool.restart();
        }
        self.model_changed();
    }

    /// Handles a key that no text field wanted.
    fn key(&mut self, key: &keyboard::Key, modifiers: keyboard::Modifiers) {
        use key::{Key, Named};
        match key.as_ref() {
            Key::Character(c) if modifiers.command() => match c.to_lowercase().as_str() {
                "z" if modifiers.shift() => self.travel(history::Message::Redo(1)),
                "z" => self.travel(history::Message::Undo(1)),
                "y" => self.travel(history::Message::Redo(1)),
                _ => {}
            },
            Key::Named(Named::Escape) => {
                self.keys.clear();
                self.notice = None;
                match self.tool.as_mut().map(WallTool::escape) {
                    // The first Esc only ends the chain.
                    Some(true) => {}
                    Some(false) => self.run(Command::Modify),
                    None => self.select(None),
                }
            }
            Key::Named(Named::Enter) => {
                if let Some(tool) = &mut self.tool
                    && let Some(level) = tool.level()
                {
                    let placed = tool.enter(&mut self.doc);
                    self.notice = None;
                    self.drawn(level, placed);
                }
            }
            Key::Named(Named::Space) => {
                if let Some(tool) = &mut self.tool {
                    tool.flip(&mut self.doc);
                }
            }
            Key::Named(Named::Backspace) if self.tool.is_some() => {
                if let Some(tool) = &mut self.tool {
                    tool.backspace(&mut self.doc);
                }
            }
            Key::Named(Named::Delete | Named::Backspace) => self.run(Command::Delete),
            Key::Character(c) if !modifiers.alt() && !modifiers.control() => {
                for c in c.chars() {
                    self.character(c);
                }
            }
            _ => {}
        }
    }

    fn character(&mut self, c: char) {
        if let Some(tool) = &mut self.tool
            && tool.type_char(&mut self.doc, c)
        {
            self.keys.clear();
            return;
        }
        self.keys.extend(c.to_uppercase());
        let starts = |keys: &str| SHORTCUTS.iter().any(|(s, _)| s.starts_with(keys));
        if !starts(&self.keys) {
            // Not a shortcut after all; this key may begin another.
            self.keys = c.to_uppercase().collect();
            if !starts(&self.keys) {
                self.keys.clear();
            }
        }
        if let Some((_, command)) = SHORTCUTS.iter().find(|(s, _)| *s == self.keys) {
            self.run(*command);
        }
    }

    /// Selects what was clicked in a view, and shows it in the schedule.
    fn pick(&mut self, picked: Option<ElementId>) -> Task<Message> {
        if self.tool.is_some() {
            return Task::none();
        }
        self.notice = None;
        self.select(picked);
        picked.map_or_else(Task::none, |wall| self.schedule.reveal(wall))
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
    pub fn apply_drafts(&mut self) {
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
                    let name = parameter.name;
                    self.notice = Some(format!("{typed:?} is not a valid {name}"));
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
        match self.doc.transact(name, edit) {
            Ok(_) => self.model_changed(),
            Err(error) => self.notice = Some(format!("Not changed: {error}")),
        }
    }

    fn model_changed(&mut self) {
        // ponytail: rebuilds every view in full; update only changed elements once models outgrow this.
        self.shapes = self.doc.wall_shapes();
        if self.auto_fit {
            self.fit_scene();
        } else {
            self.view.scene = Arc::new(self.view.scene.updated(&self.shapes));
        }
        for (level, plan) in &mut self.plans {
            plan.refresh(&self.doc, &self.shapes, *level);
        }
        self.schedule.refresh(&self.doc);
        if let Some(id) = self.view.selected
            && self.doc.category(id).is_err()
        {
            self.view.selected = None;
        }
    }

    fn fit_scene(&mut self) {
        // A fresh origin keeps precision if the model has moved far.
        let scene = Scene::new(&self.shapes);
        self.view.camera = Camera::fit(scene.centre(), scene.radius());
        self.view.scene = Arc::new(scene);
    }

    fn status(&self) -> String {
        if let Some(notice) = &self.notice {
            return notice.clone();
        }
        if let Some(tool) = &self.tool {
            return tool.prompt().into();
        }
        let hovered = self.plans.values().find_map(|p| p.hovered);
        hovered
            .and_then(|id| self.describe(id))
            .unwrap_or_else(|| "Ready".into())
    }

    /// Category, family and type, as shown while hovering.
    fn describe(&self, id: ElementId) -> Option<String> {
        let category = self.doc.category(id).ok()?.name();
        let family = self.doc.name(self.doc.family_of(id).ok()?).ok()?;
        let kind = self.doc.name(self.doc.type_of(id).ok()?).ok()?;
        Some(format!("{category} : {family} : {kind}"))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let close = window::close_requests().map(|_| Message::File(files::Message::Close));
        let input = Subscription::batch([event::listen_with(global_input), close]);
        if self.bench.is_some() {
            Subscription::batch([input, window::frames().map(Message::Frame)])
        } else {
            input
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let tool = |label, active, message: Option<Message>| {
            button(text(label).size(12))
                .padding([4, 10])
                .style(if active {
                    button::primary
                } else {
                    button::subtle
                })
                .on_press_maybe(message)
        };
        let drawing = self.tool.is_some();
        let can_undo = self.doc.undo_names().next().is_some();
        let can_redo = self.doc.redo_names().next().is_some();
        let file = |message| Some(Message::File(message));
        let toolbar = row![
            tool("New", false, file(files::Message::New)),
            tool("Open", false, file(files::Message::Open)),
            tool("Save", false, file(files::Message::Save)),
            rule::vertical(1),
            tool(
                "Undo",
                false,
                can_undo.then_some(Message::History(history::Message::Undo(1)))
            ),
            tool(
                "Redo",
                false,
                can_redo.then_some(Message::History(history::Message::Redo(1)))
            ),
            tool("Zoom to fit", false, Some(Message::Run(Command::Fit))),
            rule::vertical(1),
            tool("Modify", !drawing, Some(Message::Run(Command::Modify))),
            tool("Wall", drawing, Some(Message::Run(Command::Wall))),
        ]
        .push(self.tool.as_ref().map(|_| rule::vertical(1)))
        .push(self.tool.as_ref().map(|tool| {
            tool_options::strip(&self.doc, &tool.settings, &self.texts).map(Message::ToolOptions)
        }))
        .height(34)
        .align_y(Center)
        .padding(4)
        .spacing(4);
        let status = row![
            text(self.status()).size(12),
            space().width(Fill),
            text(format!("{} walls", self.schedule.walls.len())).size(12),
        ]
        .padding([4, 10]);
        let page = column![toolbar, rule::horizontal(1), self.dock_area(), status];
        stack![page]
            .push(self.files.overlay().map(|o| o.map(Message::File)))
            .into()
    }

    fn dock_area(&self) -> Element<'_, Message> {
        let grid = pane_grid(&self.dock.panes, |pane, tabs, _| {
            let labels = tabs.panels.iter().map(|&panel| {
                let active = panel == tabs.active();
                let label = container(text(panel.title(&self.doc)).size(12)).padding([4, 8]);
                let close = button(text("×").size(13))
                    .padding([2, 6])
                    .style(button::text)
                    .on_press(Message::Dock(dock::Message::Closed(panel)));
                let grab =
                    mouse_area(label).on_press(Message::Dock(dock::Message::Pressed(pane, panel)));
                container(row![grab, close].align_y(Center))
                    .style(move |theme: &Theme| tab_style(theme, active))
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
            Panel::Plan(level) => match self.plans.get(&level) {
                Some(plan) => plan
                    .view(selected, self.tool.as_ref())
                    .map(move |m| Message::Plan(level, m)),
                None => space().into(),
            },
            Panel::Browser => browser::view(&self.doc, &self.dock).map(Message::Open),
            Panel::Properties if self.tool.is_some() => {
                let settings = self.tool.as_ref().map_or(&self.settings, |t| &t.settings);
                tool_options::palette(&self.doc, settings, &self.texts).map(Message::ToolOptions)
            }
            Panel::Properties => {
                properties::view(&self.doc, selected, &self.drafts).map(Message::Properties)
            }
            Panel::Schedule => self
                .schedule
                .view(&self.doc, &self.shapes, selected)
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
            Some(Message::Key(key, modifiers))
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
            Self::with(sample::floors(2).unwrap())
        }

        fn with(doc: Document) -> Self {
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
            self.press_key(key::Key::Character(key.into()), modifiers);
        }

        fn named(&mut self, key: key::Named) {
            self.press_key(key::Key::Named(key), keyboard::Modifiers::empty());
        }

        fn type_keys(&mut self, keys: &str) {
            for c in keys.chars() {
                self.key(&c.to_string(), keyboard::Modifiers::empty());
            }
        }

        fn press_key(&mut self, key: key::Key, modifiers: keyboard::Modifiers) {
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

        /// Moves to a point and clicks, as a hand would.
        fn click(&mut self, at: Point) {
            self.move_to(at);
            self.press(at, mouse::Button::Left);
            self.release(at, mouse::Button::Left);
        }

        fn walls(&self) -> Vec<paramaxis_core::WallGeometry> {
            let walls = self.0.schedule.walls.iter();
            walls
                .map(|w| self.0.doc.wall_geometry(*w).unwrap())
                .collect()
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
        assert!(ui.0.status().contains("not a valid Base Offset"));
        // Valid to type, but it would turn the wall upside down.
        ui.enter("Base Offset", "5 m");
        assert!(
            ui.0.status().starts_with("Not changed"),
            "{}",
            ui.0.status()
        );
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

    /// Points in the empty part of the default layout's plan and 3D panes.
    const PLAN: Point = Point::new(700.0, 400.0);
    const VIEW_3D: Point = Point::new(1330.0, 400.0);

    #[test]
    fn clicking_a_wall_in_the_3d_view_selects_it() {
        let mut ui = Ui::new();
        ui.press(VIEW_3D, mouse::Button::Left);
        assert!(ui.0.view.selected.is_some());
        ui.press(Point::new(1100.0, 75.0), mouse::Button::Left);
        assert_eq!(ui.0.view.selected, None);
    }

    #[test]
    fn hovering_and_clicking_in_a_plan_finds_walls() {
        let mut ui = Ui::new();
        let found = (0..60)
            .map(|i| Point::new(PLAN.x + i as f32 * 2.0, PLAN.y + 7.0))
            .find(|at| {
                ui.move_to(*at);
                ui.0.plans.values().any(|p| p.hovered.is_some())
            })
            .expect("a wall within a room's width");
        assert_eq!(ui.0.status(), "Walls : Basic Wall : Generic - 200mm");
        ui.click(found);
        let wall = ui.0.view.selected.unwrap();
        assert_eq!(ui.0.doc.category(wall), Ok(paramaxis_core::Category::Walls));
    }

    #[test]
    fn walls_are_drawn_with_the_mouse_and_typed_lengths() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        assert!(ui.0.tool.is_some());
        ui.click(PLAN);
        assert!(ui.0.status().starts_with("Click the end"));
        // Nearly level, so it snaps level. The first click also fixed the zoom.
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 2.0));
        let first = ui.walls()[0].location_line;
        assert_eq!(first.start.y, first.end.y);
        assert!(first.end.x > first.start.x);

        // Straight down, to an exact length.
        ui.move_to(Point::new(PLAN.x + 151.0, PLAN.y + 90.0));
        ui.type_keys("1234");
        ui.named(key::Named::Enter);
        let second = ui.walls()[1].location_line;
        assert_eq!(second.start, first.end);
        assert!((second.length() - 1234.0).abs() < 1e-6);
        assert_eq!(second.end.x, second.start.x);
        assert!(second.end.y < second.start.y, "down the screen is south");
        assert_eq!(
            ui.0.doc.undo_names().collect::<Vec<_>>(),
            ["Wall - Line", "Wall - Line"]
        );

        // Esc ends the chain, then the tool. Undo works throughout.
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_some());
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert_eq!(ui.walls().len(), 1);
    }

    #[test]
    fn the_view_holds_still_while_drawing() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        let points = [
            (0.0, 0.0),
            (150.0, 0.0),
            (150.0, 120.0),
            (0.0, 120.0),
            (0.0, 0.0),
        ];
        for (x, y) in points {
            ui.click(Point::new(PLAN.x + x, PLAN.y + y));
        }
        let walls = ui.walls();
        assert_eq!(walls.len(), 4);
        // The last click landed back on the first, so the scale never moved.
        let (first, last) = (walls[0].location_line, walls[3].location_line);
        assert_eq!(first.start, last.end);
        assert!((walls[1].length() / walls[0].length() - 0.8).abs() < 0.05);
    }

    #[test]
    fn tool_options_apply_to_the_next_wall_and_persist() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        ui.enter("Height", "2700");
        ui.enter("BaseOffset", "150");
        ui.act(|s| drop(s.click("Rectangle").unwrap()));
        ui.click(PLAN);
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 100.0));
        assert_eq!(ui.walls().len(), 4);
        assert!(
            ui.walls()
                .iter()
                .all(|g| g.base_elevation == 150.0 && g.height() == 2700.0)
        );
        ui.type_keys("md");
        assert!(ui.0.tool.is_none());
        ui.type_keys("wa");
        assert_eq!(
            ui.0.tool.as_ref().unwrap().settings.unconnected_height,
            2700.0
        );
    }

    #[test]
    fn a_wall_the_plan_cannot_show_is_reported() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        ui.0.tool.as_mut().unwrap().settings.direction = paramaxis_tools::Direction::Depth;
        ui.click(PLAN);
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y));
        assert_eq!(ui.walls().len(), 1);
        assert!(ui.0.status().contains("outside the range"));
    }

    #[test]
    fn shortcuts_survive_a_false_start() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("xwwa");
        assert!(ui.0.tool.is_some());
    }

    #[test]
    fn delete_removes_the_selection() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        ui.named(key::Named::Delete);
        assert!(ui.0.doc.wall_geometry(wall).is_err());
        assert_eq!(ui.0.view.selected, None);
        assert_eq!(ui.0.doc.undo_names().next(), Some("Delete Selection"));
    }

    #[test]
    fn the_browser_opens_plans_that_closing_forgets() {
        let mut ui = Ui::with(sample::empty().unwrap());
        assert_eq!(ui.0.plans.len(), 1);
        ui.act(|s| drop(s.click("L2").unwrap()));
        assert_eq!(ui.0.plans.len(), 2);
        ui.centre_of("Floor Plan: L2");
        let l2 = ui.0.doc.levels()[1];
        let closed = dock::Message::Closed(Panel::Plan(l2));
        let _ = ui.0.update(Message::Dock(closed));
        assert_eq!(ui.0.plans.len(), 1);
    }

    #[test]
    fn dragging_a_tab_moves_its_panel() {
        let mut ui = Ui::new();
        let panes = ui.0.dock.panes.len();
        let history = ui.centre_of("History");
        // The middle of the Properties palette.
        let target = Point::new(175.0, 330.0);
        ui.press(history, mouse::Button::Left);
        ui.move_to(history);
        ui.move_to(target);
        assert!(ui.0.dock.drop_preview().is_some());
        ui.release(target, mouse::Button::Left);
        assert_eq!(ui.0.dock.panes.len(), panes);
        // It left the browser's tab bar for the one at the top.
        let (history, browser) = (ui.centre_of("History"), ui.centre_of("Project Browser"));
        assert!(history.y + 100.0 < browser.y);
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
