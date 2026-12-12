//! Application state. Every change to the model is one transaction here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Instant;

use iced::keyboard::{self, key};
use iced::widget::{
    button, column, container, mouse_area, pane_grid, pin, row, rule, sensor, space, stack, text,
};
use iced::{Center, Element, Event, Fill, Subscription, Task, Theme, event, mouse, window};
use paramaxis_core::{Document, ElementId, Parameter, ParameterId, Result, Value};
use paramaxis_tools::{
    Clicked, ModifySettings, ModifyTool, Op, Outcome, Pointer, SnapKind, SnapOverride,
    WallSettings, WallTool, pick, walls_in,
};
use paramaxis_view::{Camera, Scene};

use crate::bench::Bench;
use crate::dock::{self, Dock, Panel};
use crate::files::{self, Files};
use crate::plan::{self, Choice, Plan, Shapes};
use crate::properties::{self, Drafts};
use crate::schedule::{self, Schedule};
use crate::tool::{self, Done, Tool};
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
    ModifyOptions(tool::Message),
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
    /// Returns to selecting.
    Select,
    Modify(Op),
    Fit,
    Delete,
    Snap(SnapOverride),
}

/// Shortcuts are typed one letter after another, with no modifier key.
const SHORTCUTS: [(&str, Command); 19] = [
    ("WA", Command::Wall),
    ("MD", Command::Select),
    ("MV", Command::Modify(Op::Move)),
    ("CO", Command::Modify(Op::Copy)),
    ("RO", Command::Modify(Op::Rotate)),
    ("MM", Command::Modify(Op::MirrorPick)),
    ("DM", Command::Modify(Op::MirrorDraw)),
    ("OF", Command::Modify(Op::Offset)),
    ("AL", Command::Modify(Op::Align)),
    ("TR", Command::Modify(Op::TrimCorner)),
    ("SL", Command::Modify(Op::Split)),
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
    pub tool: Option<Tool>,
    /// The tool is waiting for the user to select what it will act on.
    choosing: bool,
    /// Where the pointer last was while a tool was active.
    pointer: Option<(ElementId, Pointer)>,
    /// Parameters shared by everything selected.
    common: Vec<Parameter>,
    modify_settings: HashMap<Op, ModifySettings>,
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
                selected: Arc::default(),
            },
            auto_fit: true,
            plans: BTreeMap::from([(level, Plan::new(&doc, &shapes, level))]),
            shapes,
            schedule: Schedule::new(&doc),
            dock: Dock::new(level),
            tool: None,
            choosing: false,
            pointer: None,
            common: vec![],
            modify_settings: HashMap::new(),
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
                if let Some((picked, choice)) = self.view.update(message) {
                    return self.pick(picked, choice);
                }
            }
            Message::Plan(level, message) => return self.update_plan(level, message),
            Message::ToolOptions(message) => {
                if let Some(Tool::Wall(tool)) = &mut self.tool {
                    tool_options::update(&mut tool.settings, &mut self.texts, message);
                    tool.refresh_preview(&mut self.doc);
                }
            }
            Message::ModifyOptions(message) => {
                if let Some(Tool::Modify(tool)) = &mut self.tool {
                    tool::update(tool, &mut self.texts, message);
                }
            }
            Message::Schedule(schedule::Message::Scrolled(v)) => self.schedule.scrolled(v),
            Message::Schedule(schedule::Message::Selected(id)) => {
                self.run(Command::Select);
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
                self.pointer = Some((level, pointer));
                self.refresh_tool();
            }
            plan::Message::Boxed {
                from,
                to,
                crossing,
                choice,
            } => {
                let caught = walls_in(&plan.walls, from, to, crossing);
                self.notice = None;
                self.choose(caught, choice);
            }
            plan::Message::Clicked(pointer, view, choice) => {
                self.notice = None;
                self.keys.clear();
                let Some(tool) = self.tool.as_mut().filter(|_| !self.choosing) else {
                    let picked = pick(&plan.walls, pointer.at, pointer.reach / 2.0);
                    return self.pick(picked, choice);
                };
                // Otherwise the plan would refit, and move under the pointer, as walls appear.
                plan.set_view(Some(view));
                self.pointer = Some((level, pointer));
                let selected = &self.view.selected;
                let done = tool.click(&mut self.doc, level, &plan.walls, selected, pointer);
                self.finish(level, done);
            }
        }
        Task::none()
    }

    /// Brings the active tool's snap and preview up to date.
    fn refresh_tool(&mut self) {
        if let Some(tool) = self.tool.as_mut().filter(|_| !self.choosing)
            && let Some((level, pointer)) = self.pointer
            && let Some(plan) = self.plans.get(&level)
        {
            let selected = &self.view.selected;
            tool.pointer(&mut self.doc, level, &plan.walls, selected, pointer);
        }
    }

    /// Starts drawing at a point, for benchmarking.
    pub fn start_wall(&mut self, level: ElementId, pointer: Pointer) {
        if let (Some(tool), Some(plan)) = (&mut self.tool, self.plans.get(&level)) {
            let selected = &self.view.selected;
            let done = tool.click(&mut self.doc, level, &plan.walls, selected, pointer);
            self.finish(level, done);
        }
    }

    /// Follows up whatever a click or Enter did.
    fn finish(&mut self, level: ElementId, done: Done) {
        match done {
            Done::Drew(result) => self.drawn(level, result),
            Done::Modified(Ok(Outcome::Changed { select, finished })) => {
                if finished {
                    self.run(Command::Select);
                }
                if let Some(ids) = select {
                    self.view.selected = Arc::new(ids.into_iter().collect());
                }
                self.model_changed();
            }
            Done::Modified(Ok(Outcome::Nothing | Outcome::Picked)) => {}
            Done::Modified(Err(error)) => self.notice = Some(format!("Not changed: {error}")),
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
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Wall(WallTool::new(self.settings.clone())));
                self.expect_plan();
            }
            Command::Modify(op) => {
                self.run(Command::Select);
                self.apply_drafts();
                let mut tool = ModifyTool::new(op);
                if let Some(settings) = self.modify_settings.get(&op) {
                    tool.settings = settings.clone();
                }
                self.tool = Some(Tool::Modify(tool));
                self.choosing = op.needs_selection() && self.view.selected.is_empty();
                self.expect_plan();
            }
            Command::Select => {
                // Settings last until the program closes.
                match self.tool.take() {
                    Some(Tool::Wall(tool)) => self.settings = tool.settings,
                    Some(Tool::Modify(tool)) => {
                        self.modify_settings.insert(tool.op, tool.settings);
                    }
                    None => {}
                }
                self.choosing = false;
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
                if !self.view.selected.is_empty() && (self.tool.is_none() || self.choosing) {
                    // Edits still being typed go with the elements.
                    self.drafts.clear();
                    let selected = self.view.selected.clone();
                    self.change("Delete Selection", |t| {
                        for id in selected.iter() {
                            // Deleting one may already have taken another with it.
                            if t.category(*id).is_ok() {
                                t.delete(*id)?;
                            }
                        }
                        Ok(())
                    });
                }
            }
            Command::Snap(mode) => {
                if let Some(tool) = &mut self.tool {
                    tool.override_snap(mode);
                }
            }
        }
    }

    fn expect_plan(&mut self) {
        let mut levels = self.plans.keys();
        if !levels.any(|l| self.dock.is_visible(Panel::Plan(*l))) {
            self.notice = Some("Open a floor plan to use this tool in.".into());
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
                let choosing = self.choosing;
                match self.tool.as_mut().map(|tool| !choosing && tool.escape()) {
                    // The first Esc only ends the chain, or forgets what was picked.
                    Some(true) => {}
                    Some(false) => self.run(Command::Select),
                    None => self.select(None),
                }
            }
            Key::Named(Named::Enter) if self.choosing => {
                self.choosing = self.view.selected.is_empty();
            }
            Key::Named(Named::Enter) => {
                if let Some(tool) = &mut self.tool
                    && let Some((level, _)) = self.pointer
                {
                    let done = tool.enter(&mut self.doc, &self.view.selected);
                    self.notice = None;
                    self.finish(level, done);
                }
            }
            Key::Named(Named::Space) => {
                if let Some(Tool::Wall(tool)) = &mut self.tool {
                    tool.flip(&mut self.doc);
                }
            }
            Key::Named(Named::Backspace) if self.tool.is_some() && !self.choosing => {
                if let Some(tool) = &mut self.tool {
                    tool.backspace(&mut self.doc);
                }
                self.refresh_tool();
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
        if let Some(tool) = self.tool.as_mut().filter(|_| !self.choosing)
            && tool.type_char(&mut self.doc, c)
        {
            self.refresh_tool();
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
    fn pick(&mut self, picked: Option<ElementId>, choice: Choice) -> Task<Message> {
        if self.tool.is_some() && !self.choosing {
            return Task::none();
        }
        self.notice = None;
        self.choose(picked.into_iter().collect(), choice);
        match picked {
            Some(wall) if choice != Choice::Remove => self.schedule.reveal(wall),
            _ => Task::none(),
        }
    }

    fn choose(&mut self, ids: Vec<ElementId>, choice: Choice) {
        let mut selected = (*self.view.selected).clone();
        match choice {
            Choice::Replace => selected = ids.into_iter().collect(),
            Choice::Add => selected.extend(ids),
            Choice::Remove => selected.retain(|id| !ids.contains(id)),
        }
        self.set_selection(selected);
    }

    pub fn select(&mut self, id: Option<ElementId>) {
        self.set_selection(id.into_iter().collect());
    }

    fn set_selection(&mut self, selected: BTreeSet<ElementId>) {
        // Anything half-typed belongs to the old selection.
        self.apply_drafts();
        if selected != *self.view.selected {
            self.view.selected = Arc::new(selected);
            self.refresh_common();
        }
    }

    fn refresh_common(&mut self) {
        let shapes = Some(&self.shapes);
        let common = self.doc.common_parameters(&self.view.selected, shapes);
        self.common = common.unwrap_or_default();
    }

    fn edit_properties(&mut self, message: properties::Message) {
        use properties::Message as M;
        let selected = self.view.selected.clone();
        match message {
            M::Typed(parameter, typed) => {
                self.drafts.insert(parameter, typed);
            }
            M::Submitted | M::Left => self.apply_drafts(),
            M::Chose(parameter, value) => {
                self.apply_drafts();
                self.set_all(parameter, value);
            }
            M::TypeChose(id) => self.change("Change type", |t| {
                selected.iter().try_for_each(|e| t.change_type(*e, id))
            }),
        }
    }

    /// Sets a parameter on everything selected, as one undo step.
    fn set_all(&mut self, id: ParameterId, value: Value) {
        let selected = self.view.selected.clone();
        let name = self.common.iter().find(|p| p.id == id);
        let name = format!("Change {}", name.map_or("", |p| &p.name));
        self.change(&name, |t| {
            let mut elements = selected.iter();
            elements.try_for_each(|e| t.set_parameter(*e, id, value.clone()))
        });
    }

    /// Applies each edited field as its own undo step.
    pub fn apply_drafts(&mut self) {
        for (id, typed) in std::mem::take(&mut self.drafts) {
            let Some(parameter) = self.common.iter().find(|p| p.id == id).cloned() else {
                continue;
            };
            match properties::parse(parameter.data_type, &typed) {
                Some(value) if parameter.value.as_ref() == Some(&value) => {}
                Some(value) => self.set_all(id, value),
                // Values differed, and the field was left blank again.
                None if parameter.value.is_none() && typed.trim().is_empty() => {}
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
        let gone = |id: &ElementId| self.doc.category(*id).is_err();
        if self.view.selected.iter().any(gone) {
            let left = self.view.selected.iter().filter(|id| !gone(id));
            self.view.selected = Arc::new(left.copied().collect());
        }
        self.refresh_common();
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
        if self.choosing {
            return "Select what to change, then press Enter.".into();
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
        let wall = match &self.tool {
            Some(Tool::Wall(tool)) => Some(tool),
            _ => None,
        };
        let modify = match &self.tool {
            Some(Tool::Modify(tool)) => Some(tool),
            _ => None,
        };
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
            tool(
                "Select",
                self.tool.is_none(),
                Some(Message::Run(Command::Select))
            ),
            tool("Wall", wall.is_some(), Some(Message::Run(Command::Wall))),
        ]
        .push(wall.map(|_| rule::vertical(1)))
        .push(wall.map(|tool| {
            tool_options::strip(&self.doc, &tool.settings, &self.texts).map(Message::ToolOptions)
        }))
        .height(34)
        .align_y(Center)
        .padding(4)
        .spacing(4);
        let ops = Op::ALL.map(|op| {
            let label = match op {
                Op::MirrorPick => "Mirror",
                Op::MirrorDraw => "Mirror (draw axis)",
                Op::TrimCorner => "Trim to corner",
                Op::TrimSingle => "Trim",
                Op::TrimMultiple => "Trim several",
                Op::Split => "Split",
                _ => op.name(),
            };
            let active = modify.is_some_and(|tool| tool.op == op);
            tool(label, active, Some(Message::Run(Command::Modify(op)))).into()
        });
        let modify_bar = row(ops)
            .push(modify.map(|_| rule::vertical(1)))
            .push(modify.map(|tool| {
                tool::strip(tool.op, &tool.settings, &self.texts).map(Message::ModifyOptions)
            }))
            .height(34)
            .align_y(Center)
            .padding(4)
            .spacing(4);
        let chosen = match self.view.selected.len() {
            0 => String::new(),
            n => format!("{n} selected"),
        };
        let status = row![
            text(self.status()).size(12),
            space().width(Fill),
            text(chosen).size(12),
            text(format!("{} walls", self.schedule.walls.len())).size(12),
        ]
        .spacing(16)
        .padding([4, 10]);
        let page = column![
            toolbar,
            modify_bar,
            rule::horizontal(1),
            self.dock_area(),
            status
        ];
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
        let selected = &*self.view.selected;
        match panel {
            Panel::View => self.view.view().map(Message::View),
            Panel::Plan(level) => match self.plans.get(&level) {
                Some(plan) => plan
                    .view(selected, self.tool.as_ref().filter(|_| !self.choosing))
                    .map(move |m| Message::Plan(level, m)),
                None => space().into(),
            },
            Panel::Browser => browser::view(&self.doc, &self.dock).map(Message::Open),
            Panel::Properties => match &self.tool {
                Some(Tool::Wall(tool)) => {
                    tool_options::palette(&self.doc, &tool.settings, &self.texts)
                        .map(Message::ToolOptions)
                }
                _ => properties::view(&self.doc, selected, &self.common, &self.drafts)
                    .map(Message::Properties),
            },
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
            self.drag(at, at, keyboard::Modifiers::empty());
        }

        /// Presses at one point and releases at another, with keys held.
        /// All in one go, since widgets remember the press.
        fn drag(&mut self, from: Point, to: Point, held: keyboard::Modifiers) {
            let left = mouse::Button::Left;
            self.act(|s| {
                let keys = keyboard::Event::ModifiersChanged(held);
                s.point_at(from);
                s.simulate([Event::Keyboard(keys)]);
                s.simulate([Event::Mouse(mouse::Event::ButtonPressed(left))]);
                s.point_at(to);
                s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
                s.simulate([Event::Mouse(mouse::Event::ButtonReleased(left))]);
            });
            let _ = self.0.update(Message::Dock(dock::Message::Released));
        }

        fn selected(&self) -> usize {
            self.0.view.selected.len()
        }

        fn wall_tool(&mut self) -> &mut WallTool {
            match &mut self.0.tool {
                Some(Tool::Wall(tool)) => tool,
                _ => panic!("the wall tool is not active"),
            }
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
        assert_eq!(ui.selected(), 1);
        ui.press(Point::new(1100.0, 110.0), mouse::Button::Left);
        assert_eq!(ui.selected(), 0);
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
        let wall = *ui.0.view.selected.first().unwrap();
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
        assert_eq!(ui.wall_tool().settings.unconnected_height, 2700.0);
    }

    #[test]
    fn a_wall_the_plan_cannot_show_is_reported() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        ui.wall_tool().settings.direction = paramaxis_tools::Direction::Depth;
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
        assert_eq!(ui.selected(), 0);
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

    /// A plan with a room drawn in it, and the corners it was drawn between.
    fn room() -> (Ui, [Point; 2]) {
        let mut ui = Ui::with(sample::empty().unwrap());
        let corners = [PLAN, Point::new(PLAN.x + 150.0, PLAN.y + 120.0)];
        ui.type_keys("wa");
        ui.act(|s| drop(s.click("Rectangle").unwrap()));
        for corner in corners {
            ui.click(corner);
        }
        ui.type_keys("md");
        (ui, corners)
    }

    #[test]
    fn boxes_select_by_direction() {
        let (mut ui, [a, b]) = room();
        let none = keyboard::Modifiers::empty();
        let around = [
            Point::new(a.x - 20.0, a.y - 20.0),
            Point::new(b.x + 20.0, b.y + 20.0),
        ];
        ui.drag(around[0], around[1], none);
        assert_eq!(ui.selected(), 4);
        // Only part of the room: nothing is wholly inside, but two walls are touched.
        let inside = Point::new(b.x - 40.0, b.y - 40.0);
        ui.drag(around[0], inside, none);
        assert_eq!(ui.selected(), 0);
        ui.drag(inside, around[0], none);
        assert_eq!(ui.selected(), 2);
        // Shift takes away and Ctrl adds.
        ui.drag(around[0], around[1], keyboard::Modifiers::CTRL);
        assert_eq!(ui.selected(), 4);
        let top = Point::new(a.x + 60.0, a.y);
        ui.drag(top, top, keyboard::Modifiers::SHIFT);
        assert_eq!(ui.selected(), 3);
        ui.drag(top, top, keyboard::Modifiers::CTRL);
        assert_eq!(ui.selected(), 4);
    }

    #[test]
    fn properties_edit_everything_selected_in_one_step() {
        let (mut ui, _) = room();
        let walls: BTreeSet<_> = ui.0.schedule.walls.iter().copied().collect();
        ui.0.set_selection(walls);
        ui.centre_of("Walls (4)");
        let steps = ui.0.doc.undo_names().count();
        ui.enter("Unconnected Height", "2400");
        assert!(ui.walls().iter().all(|g| g.height() == 2400.0));
        assert_eq!(ui.0.doc.undo_names().count(), steps + 1);
        // Differing values show blank, and passing through leaves them alone.
        let first = ui.0.schedule.walls[0];
        ui.0.change("One", |t| {
            t.set_parameter(first, BuiltIn::UnconnectedHeight, Value::Length(2000.0))
        });
        let shared = ui.0.common.iter().find(|p| p.name == "Unconnected Height");
        assert_eq!(shared.unwrap().value, None);
        ui.act(|s| drop(s.click(Id::new("Unconnected Height")).unwrap()));
        ui.named(key::Named::Enter);
        assert_eq!(ui.walls()[0].height(), 2000.0);
        assert_eq!(ui.walls()[1].height(), 2400.0);
    }

    #[test]
    fn a_tool_asks_for_a_selection_if_there_is_none() {
        let (mut ui, [a, b]) = room();
        let length = |ui: &Ui| ui.walls().iter().map(|g| g.length()).sum::<f64>();
        let before = length(&ui);
        ui.type_keys("mv");
        assert!(ui.0.status().starts_with("Select"));
        ui.named(key::Named::Enter);
        assert!(ui.0.choosing, "nothing is selected yet");
        // The right-hand wall, moved outwards by 1 m.
        ui.click(Point::new(b.x, (a.y + b.y) / 2.0));
        assert_eq!(ui.selected(), 1);
        ui.named(key::Named::Enter);
        ui.click(Point::new(a.x, a.y - 100.0));
        ui.move_to(Point::new(a.x + 90.0, a.y - 101.0));
        ui.type_keys("1000");
        ui.named(key::Named::Enter);
        assert!((length(&ui) - before - 2000.0).abs() < 1e-6);
        assert!(ui.0.tool.is_none());
        assert_eq!(ui.selected(), 1);
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert!((length(&ui) - before).abs() < 1e-6);
    }

    #[test]
    fn copies_end_up_selected_and_settings_persist() {
        let (mut ui, [a, _]) = room();
        let walls: BTreeSet<_> = ui.0.schedule.walls.iter().copied().collect();
        ui.0.set_selection(walls.clone());
        ui.type_keys("co");
        ui.act(|s| drop(s.click("Constrain").unwrap()));
        ui.click(Point::new(a.x, a.y - 100.0));
        ui.click(Point::new(a.x + 200.0, a.y - 70.0));
        assert_eq!(ui.walls().len(), 8);
        assert_eq!(ui.selected(), 4);
        assert!(ui.0.view.selected.is_disjoint(&walls));
        // Constrained, so the copy is level with the original.
        let y = |i: usize| ui.walls()[i].location_line.start.y;
        assert_eq!(y(0), y(4));
        assert!(ui.0.modify_settings[&Op::Copy].constrain);
    }

    #[test]
    fn splitting_then_trimming_from_the_toolbar() {
        let (mut ui, [a, b]) = room();
        ui.act(|s| drop(s.click("Split").unwrap()));
        ui.click(Point::new(a.x + 60.0, a.y));
        assert_eq!(ui.walls().len(), 5);
        // Esc leaves at once, as nothing was picked.
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());
        ui.type_keys("of");
        ui.enter("Distance", "500");
        ui.click(Point::new(b.x + 8.0, (a.y + b.y) / 2.0));
        assert_eq!(ui.walls().len(), 6);
        assert!(ui.0.tool.is_some(), "Offset is ready to go again");
    }
}
