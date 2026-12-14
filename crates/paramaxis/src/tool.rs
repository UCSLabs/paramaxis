//! Whichever tool is active, and the options strip for the Modify tools.

use std::collections::BTreeSet;

use iced::widget::{button, checkbox, container, row, text, text_input};
use iced::{Center, Element};
use paramaxis_core::{Document, ElementId, Enclosure, Error, PasteOn, Point2, Result, Side};
use paramaxis_tools::{
    Clicked, ComponentTool, CurtainTool, DimensionTool, DraftTool, EyeTool, HoleTool, JoinTool,
    LevelTool, LineTool, ModelLineTool, ModifySettings, ModifyTool, NoteTool, Op, OpeningTool,
    Outcome, PlanWall, Pointer, RailingTool, RunTool, SiteTool, Sketch, SnapOverride, StairTool,
    StructureTool, TextTool, WallTool,
};

use crate::linework::LineworkTool;
use crate::tool_options::{self, Field, Texts};

/// What [`Tool::Through`] has been given, and what it is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlabPick {
    pub dormer: bool,
    /// The main roof of a dormer, once that is picked.
    pub main: Option<ElementId>,
    /// What is under the pointer.
    pub over: Option<ElementId>,
}

impl SlabPick {
    pub fn new(dormer: bool) -> Self {
        Self {
            dormer,
            main: None,
            over: None,
        }
    }

    fn prompt(&self) -> &'static str {
        match (self.dormer, self.main) {
            (false, _) => "Click the floor, ceiling, roof or soffit to make an opening in.",
            (true, None) => "Click the main roof, away from the small one.",
            (true, Some(_)) => {
                "Click the small roof of the dormer. Its walls are found by themselves."
            }
        }
    }
}

#[derive(Debug)]
pub enum Tool {
    Wall(WallTool),
    Modify(ModifyTool),
    Opening(OpeningTool),
    Sketch(Box<Sketch>),
    /// Draws grids or sections.
    Line(LineTool),
    /// Used in elevations and sections, not plans.
    Level(LevelTool),
    Room(RoomTool),
    /// Cuts plain openings in walls.
    Hole(HoleTool, ElementId),
    Dimension(DimensionTool),
    Tag(TagTool),
    /// Picks the one floor, ceiling, roof or soffit to make an opening in, or
    /// the two roofs of a dormer.
    Through(SlabPick),
    Note(NoteTool),
    /// Angles, radii, spot heights, lines and hatching, on the view that the
    /// pointer was last in.
    Draft(DraftTool, Option<ElementId>),
    Component(ComponentTool),
    /// Draws stairs or ramps.
    Stair(StairTool),
    Railing(RailingTool),
    /// Beams, structural columns, footings and the like.
    Structure(StructureTool),
    /// Ducts, pipes, trays and conduits.
    Run(RunTool),
    /// Ground, property lines and ways to walk.
    Site(SiteTool),
    /// Lines on the work plane.
    ModelLine(ModelLineTool),
    Text(TextTool),
    /// How walls meet at a corner.
    Join(JoinTool),
    /// Puts cameras, and the ways they go.
    Eye(EyeTool),
    /// Draws edges in a line style, in one view only.
    Linework(LineworkTool),
    /// Changes the grids of curtain walls, in elevations and sections.
    Curtain(CurtainTool),
    /// Places copies of a group, each with one click.
    Group(ElementId),
    /// Puts down what was copied.
    Paste(Box<crate::pasting::Pasting>),
}

/// Puts tags beside elements.
#[derive(Debug, Default)]
pub struct TagTool {
    /// What a click would tag, and where the tag would go.
    pub target: Option<(ElementId, Point2)>,
    /// The same on an elevation or a section.
    pub on_side: Option<(Side, ElementId, Point2)>,
    pub leader: bool,
    /// Which way its writing runs.
    pub turn: paramaxis_core::TagTurn,
    /// The tag that what is clicked is added to, or taken off, rather than
    /// having one of its own.
    pub to: Option<ElementId>,
    /// Whether it is for the rooms that a section goes through, and not for
    /// what is built.
    pub rooms: bool,
}

impl TagTool {
    /// Adds something to what its tag is about, or takes it off.
    pub fn add_to(
        &mut self,
        doc: &mut Document,
        on: PasteOn,
        target: ElementId,
    ) -> Result<Option<ElementId>> {
        let Some(tag) = self.to else {
            return Ok(None);
        };
        if doc.tag_at(tag, on).is_none() {
            let why = "the tag is on another view, so click there";
            return Err(Error::InvalidValue(why.into()));
        }
        doc.transact("Point Tag", |t| t.toggle_tag_host(tag, target))?;
        Ok(Some(tag))
    }
}

/// Puts rooms into enclosed regions.
#[derive(Debug, Default)]
pub struct RoomTool {
    /// The free region under the pointer.
    pub region: Option<Enclosure>,
    /// Of the plan, if it is an area plan. It then makes areas, not rooms.
    pub scheme: Option<ElementId>,
}

/// What a click or Enter did.
pub enum Done {
    Drew(Result<Clicked>),
    Modified(Result<Outcome>),
    /// A door or window was placed, if there was a wall to put it in.
    Opened(Result<Option<ElementId>>),
    Sketched(Result<()>),
    /// A grid, section or level was added, or only begun.
    Marked(Result<Option<ElementId>>),
}

impl Tool {
    /// Says which scheme of areas the plan being worked in shows, if any.
    pub fn set_scheme(&mut self, plan: Option<ElementId>) {
        match self {
            Self::Line(t) => t.scheme = plan,
            Self::Room(t) if t.scheme != plan => {
                *t = RoomTool {
                    region: None,
                    scheme: plan,
                };
            }
            _ => {}
        }
    }

    /// Picks a whole run of lines rather than one, or goes back to one. Returns
    /// false if no lines are being picked.
    pub fn switch_run(&mut self) -> bool {
        match self {
            Self::Wall(tool) => tool.switch_run(),
            Self::Sketch(tool) => tool.switch_run(),
            Self::ModelLine(tool) => tool.pen.switch_run(),
            Self::Draft(tool, _) => tool.pen.switch_run(),
            _ => false,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self {
            Self::Wall(t) => t.prompt(),
            Self::Modify(t) => t.prompt(),
            Self::Opening(t) => t.prompt(),
            Self::Sketch(t) => t.prompt(),
            Self::Line(t) => t.prompt(),
            Self::Level(t) => t.prompt(),
            Self::Room(_) => "Click inside an enclosed space to make it a room.",
            Self::Hole(t, _) => t.prompt(),
            Self::Dimension(t) => t.prompt(),
            Self::Tag(tag) if tag.rooms => "Click a room that the section goes through.",
            Self::Tag(tag) if tag.to.is_some() => {
                "Click what else the tag is about, or what it points to already to leave that out."
            }
            Self::Tag(_) => "Click an element to tag it.",
            Self::Through(pick) => pick.prompt(),
            Self::Group(_) => "Click where the middle of the group goes.",
            Self::Paste(_) => {
                "Click where it goes. Space turns it, and Tab holds it by its next corner."
            }
            Self::Note(t) => t.prompt(),
            Self::Draft(t, _) => t.prompt(),
            Self::Component(t) => t.prompt(),
            Self::Stair(t) => t.prompt(),
            Self::Railing(t) => t.prompt(),
            Self::Structure(t) => t.prompt(),
            Self::Run(t) => t.prompt(),
            Self::Site(t) => t.prompt(),
            Self::Join(t) => t.prompt(),
            Self::ModelLine(t) => t.prompt(),
            Self::Eye(t) => t.prompt(),
            Self::Text(t) => t.prompt(),
            Self::Linework(_) => LineworkTool::PROMPT,
            Self::Curtain(t) => t.prompt(),
        }
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        selection: &BTreeSet<ElementId>,
        pointer: Pointer,
    ) {
        match self {
            Self::Wall(t) => t.pointer(doc, level, walls, pointer),
            Self::Modify(t) => {
                t.level = Some(level);
                t.pointer(doc, walls, selection, pointer);
            }
            Self::Opening(t) => t.pointer(doc, level, walls, pointer),
            Self::Sketch(t) => t.pointer(doc, level, walls, pointer),
            Self::Line(t) => t.pointer(doc, level, walls, pointer),
            Self::Hole(t, on) => {
                *on = level;
                t.pointer(doc, level, walls, pointer);
            }
            Self::Dimension(t) => t.pointer(doc, walls, pointer),
            Self::Component(t) => t.pointer(doc, level, walls, pointer),
            Self::Draft(t, view) => {
                if let Some(view) = *view {
                    t.pointer(doc, (view, level), walls, pointer);
                }
            }
            Self::Stair(t) => t.pointer(doc, level, walls, pointer),
            Self::Railing(t) => t.pointer(doc, level, walls, pointer),
            Self::Structure(t) => t.pointer(doc, level, walls, pointer),
            Self::Run(t) => t.pointer(doc, level, walls, pointer),
            Self::Site(t) => t.pointer(doc, level, walls, pointer),
            Self::Join(t) => t.pointer(doc, walls, pointer),
            Self::ModelLine(t) => t.pointer(doc, level, walls, pointer),
            Self::Eye(t) => t.pointer(doc, level, walls, pointer),
            Self::Text(t) => t.pointer(doc, level, walls, pointer),
            Self::Note(t) => t.pointer(None, pointer.at),
            // Handled by the app, which has the regions, the edges and what can
            // be tagged.
            Self::Level(_)
            | Self::Room(_)
            | Self::Through(_)
            | Self::Tag(_)
            | Self::Linework(_)
            | Self::Curtain(_)
            | Self::Group(_)
            | Self::Paste(_) => {}
        }
    }

    /// Whether other levels under a plan are nothing to it, as it changes the
    /// walls it is given, fills them, or writes about them.
    pub fn only_own(&self) -> bool {
        match self {
            Self::Modify(t) => !matches!(t.op, Op::Move | Op::Copy | Op::Rotate | Op::Array),
            Self::Opening(_) | Self::Join(_) | Self::Dimension(_) | Self::Draft(..) => true,
            _ => false,
        }
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        (view, level): (ElementId, ElementId),
        walls: &[PlanWall],
        selection: &BTreeSet<ElementId>,
        pointer: Pointer,
    ) -> Done {
        match self {
            Self::Wall(t) => Done::Drew(t.click(doc, level, walls, pointer)),
            Self::Modify(t) => Done::Modified(t.click(doc, walls, selection, pointer)),
            Self::Opening(t) => Done::Opened(t.click(doc, level, walls, pointer)),
            Self::Sketch(t) => Done::Sketched(t.click(doc, level, walls, pointer)),
            Self::Line(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Hole(t, _) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Dimension(t) => Done::Marked(t.click(doc, view, walls, pointer)),
            Self::Note(t) => Done::Marked(t.click(doc, view, pointer.at)),
            Self::Draft(t, on) => {
                *on = Some(view);
                Done::Marked(t.click(doc, (view, level), walls, pointer))
            }
            Self::Component(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Stair(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Railing(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Structure(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Run(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Site(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::ModelLine(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Eye(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Text(t) => Done::Marked(t.click(doc, level, walls, pointer)),
            Self::Join(t) => {
                t.click(doc, walls, pointer);
                Done::Marked(Ok(None))
            }
            Self::Paste(t) => Done::Modified(t.plan_click(doc, view, walls, pointer)),
            Self::Group(kind) => {
                let placed =
                    doc.transact("Place Group", |t| t.place_group(*kind, level, pointer.at));
                Done::Marked(placed.map(Some))
            }
            Self::Tag(t) => {
                let Some((target, at)) = t.target.take() else {
                    return Done::Marked(Ok(None));
                };
                if t.to.is_some() {
                    return Done::Marked(t.add_to(doc, PasteOn::Plan(view), target));
                }
                let leader = t.leader;
                let turn = t.turn;
                let made = doc.transact("Tag", |t| {
                    let tag = t.create_tag(view, target, at, leader)?;
                    t.set_tag_turn(tag, turn)?;
                    Ok(tag)
                });
                Done::Marked(made.map(Some))
            }
            Self::Level(_) | Self::Linework(_) | Self::Curtain(_) | Self::Through(_) => {
                Done::Marked(Ok(None))
            }
            Self::Room(t) => {
                let scheme = t.scheme;
                let name = if scheme.is_some() { "Area" } else { "Room" };
                let made = doc.transact(name, |t| t.create_space(level, scheme, pointer.at));
                Done::Marked(made.map(Some))
            }
        }
    }

    pub fn enter(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        selection: &BTreeSet<ElementId>,
    ) -> Done {
        match self {
            Self::Wall(t) => Done::Drew(t.enter(doc)),
            Self::Modify(t) => Done::Modified(t.enter(doc, selection)),
            Self::Opening(_) => Done::Opened(Ok(None)),
            Self::Sketch(t) => Done::Sketched(t.enter()),
            Self::Line(t) => Done::Marked(t.enter(doc)),
            Self::Curtain(t) => Done::Marked(t.enter(doc)),
            Self::Level(t) => Done::Marked(t.enter(doc)),
            Self::Hole(t, level) => Done::Marked(t.enter(doc, *level)),
            Self::Room(_)
            | Self::Tag(_)
            | Self::Through(_)
            | Self::Component(_)
            | Self::Group(_)
            | Self::Paste(_)
            | Self::Join(_)
            | Self::Structure(_)
            | Self::Text(_)
            | Self::Linework(_)
            | Self::Run(_) => Done::Marked(Ok(None)),
            Self::Dimension(t) => Done::Marked(t.place(doc, view)),
            Self::Stair(t) => Done::Marked(t.finish(doc)),
            Self::Railing(t) => Done::Marked(t.finish(doc)),
            Self::Site(t) => Done::Marked(t.finish(doc)),
            Self::ModelLine(t) => Done::Marked(t.finish(doc)),
            Self::Eye(t) => Done::Marked(t.finish(doc)),
            Self::Note(t) => Done::Marked(t.enter(doc, view)),
            Self::Draft(t, _) => Done::Marked(t.finish(doc, view)),
        }
    }

    pub fn type_char(&mut self, doc: &mut Document, c: char) -> bool {
        match self {
            Self::Wall(t) => t.type_char(doc, c),
            Self::Modify(t) => t.type_char(c),
            Self::Opening(_) => false,
            Self::Sketch(t) => t.type_char(c),
            Self::Line(t) => t.type_char(c),
            Self::Curtain(t) => t.type_char(c),
            Self::Level(t) => t.type_char(c),
            Self::Note(t) => t.type_char(c),
            Self::Draft(t, _) => t.type_char(c),
            Self::Dimension(_)
            | Self::Tag(_)
            | Self::Through(_)
            | Self::Component(_)
            | Self::Group(_)
            | Self::Paste(_)
            | Self::Structure(_)
            | Self::Run(_)
            | Self::Stair(_)
            | Self::Site(_)
            | Self::Join(_)
            | Self::Eye(_)
            | Self::Text(_)
            | Self::Linework(_)
            | Self::Railing(_) => false,
            Self::ModelLine(t) => t.pen.type_char(c),
            Self::Hole(t, level) => {
                let used = t.type_char(c);
                t.refresh(doc, *level);
                used
            }
            Self::Room(_) => false,
        }
    }

    pub fn backspace(&mut self, doc: &mut Document) {
        match self {
            Self::Wall(t) => t.backspace(doc),
            Self::Modify(t) => t.backspace(),
            Self::Opening(_) => {}
            Self::Sketch(t) => t.backspace(),
            Self::Line(t) => t.backspace(),
            Self::Curtain(t) => t.backspace(),
            Self::Level(t) => t.backspace(),
            Self::Note(t) => t.backspace(),
            Self::Draft(t, _) => t.backspace(),
            Self::ModelLine(t) => t.pen.backspace(),
            Self::Dimension(_)
            | Self::Tag(_)
            | Self::Through(_)
            | Self::Component(_)
            | Self::Group(_)
            | Self::Paste(_)
            | Self::Structure(_)
            | Self::Run(_)
            | Self::Stair(_)
            | Self::Site(_)
            | Self::Join(_)
            | Self::Eye(_)
            | Self::Text(_)
            | Self::Linework(_)
            | Self::Railing(_) => {}
            Self::Hole(t, level) => {
                t.backspace();
                t.refresh(doc, *level);
            }
            Self::Room(_) => {}
        }
    }

    pub fn escape(&mut self) -> bool {
        match self {
            Self::Wall(t) => t.escape(),
            Self::Modify(t) => t.escape(),
            // Every click is complete in itself, so there is nothing to step back from.
            Self::Opening(_) => false,
            // Esc never leaves a sketch, only Finish or Cancel.
            Self::Sketch(t) => {
                t.escape();
                true
            }
            Self::Line(t) => t.escape(),
            Self::Curtain(t) => t.escape(),
            Self::Level(t) => t.escape(),
            Self::Note(t) => t.escape(),
            Self::Draft(t, _) => t.escape(),
            Self::Dimension(t) => t.escape(),
            Self::Stair(t) => t.escape(),
            Self::Railing(t) => t.escape(),
            Self::Structure(t) => t.escape(),
            Self::Run(t) => t.escape(),
            Self::Site(t) => t.escape(),
            Self::Join(t) => t.escape(),
            Self::ModelLine(t) => t.escape(),
            Self::Eye(t) => t.escape(),
            Self::Tag(_)
            | Self::Through(_)
            | Self::Component(_)
            | Self::Group(_)
            | Self::Paste(_)
            | Self::Linework(_)
            | Self::Text(_) => false,
            Self::Hole(t, _) => t.escape(),
            Self::Room(_) => false,
        }
    }

    pub fn restart(&mut self) {
        match self {
            Self::Wall(t) => t.restart(),
            Self::Modify(t) => t.restart(),
            Self::Opening(_) | Self::Sketch(_) => {}
            Self::Line(t) => drop(t.escape()),
            Self::Curtain(t) => drop(t.escape()),
            Self::Level(t) => drop(t.escape()),
            Self::Note(t) => drop(t.escape()),
            Self::Draft(t, _) => drop(t.escape()),
            Self::Dimension(t) => drop(t.escape()),
            Self::Stair(t) => drop(t.escape()),
            Self::Railing(t) => drop(t.escape()),
            Self::Structure(t) => drop(t.escape()),
            Self::Run(t) => drop(t.escape()),
            Self::Site(t) => drop(t.escape()),
            Self::ModelLine(t) => drop(t.escape()),
            Self::Eye(t) => drop(t.escape()),
            // It looks again whether the walls still meet there.
            Self::Join(_) => {}
            Self::Tag(_)
            | Self::Through(_)
            | Self::Component(_)
            | Self::Group(_)
            | Self::Paste(_)
            | Self::Linework(_)
            | Self::Text(_) => {}
            Self::Hole(t, _) => drop(t.escape()),
            Self::Room(_) => {}
        }
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        match self {
            Self::Wall(t) => t.override_snap(mode),
            Self::Modify(t) => t.override_snap(mode),
            Self::Opening(_) => {}
            Self::Sketch(t) => t.override_snap(mode),
            Self::Line(t) => t.override_snap(mode),
            Self::Component(t) => t.override_snap(mode),
            Self::Draft(t, _) => t.override_snap(mode),
            Self::Stair(t) => t.override_snap(mode),
            Self::Railing(t) => t.override_snap(mode),
            Self::Structure(t) => t.override_snap(mode),
            Self::Run(t) => t.override_snap(mode),
            Self::Site(t) => t.override_snap(mode),
            Self::ModelLine(t) => t.override_snap(mode),
            Self::Eye(t) => t.override_snap(mode),
            Self::Text(t) => t.override_snap(mode),
            Self::Level(_)
            | Self::Room(_)
            | Self::Hole(..)
            | Self::Dimension(_)
            | Self::Tag(_)
            | Self::Through(_)
            | Self::Group(_)
            | Self::Paste(_)
            | Self::Join(_)
            | Self::Linework(_)
            | Self::Curtain(_)
            | Self::Note(_) => {}
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Copy(bool),
    Constrain(bool),
    Disjoin(bool),
    Multiple(bool),
    PlaceCentre,
    ToLast(bool),
    Radial(bool),
    Associate(bool),
    Graphical(bool),
    Typed(String),
    Submitted,
}

pub fn update(tool: &mut ModifyTool, texts: &mut Texts, message: Message) {
    let settings = &mut tool.settings;
    match message {
        Message::Copy(on) => settings.copy = on,
        Message::Constrain(on) => settings.constrain = on,
        Message::Disjoin(on) => settings.disjoin = on,
        Message::Multiple(on) => settings.multiple = on,
        Message::Associate(on) => settings.associate = on,
        Message::ToLast(on) => settings.to_last = on,
        Message::Radial(on) => {
            settings.radial = on;
            tool.restart();
        }
        Message::Graphical(on) => {
            settings.graphical = on;
            texts.clear();
            tool.restart();
        }
        Message::PlaceCentre => tool.place_centre(),
        Message::Submitted => texts.clear(),
        Message::Typed(typed) => {
            let v = tool_options::length_of(&typed).filter(|v| *v != 0.0);
            let number = typed.trim().parse::<f64>().ok().filter(|v| *v > 0.0);
            if tool.op == Op::Array {
                let count = typed.trim().parse().ok().filter(|n| (2..=200).contains(n));
                settings.count = count.unwrap_or(settings.count);
                texts.insert(Field::Distance, typed);
            } else if tool.op == Op::Scale {
                settings.factor = number.unwrap_or(settings.factor);
                texts.insert(Field::Distance, typed);
            } else if tool.op == Op::Split {
                let gap = tool_options::length_of(&typed).filter(|v| *v >= 0.0);
                settings.gap = gap.unwrap_or(settings.gap);
                texts.insert(Field::Distance, typed);
            } else if tool.op == Op::Fillet {
                settings.radius = v.filter(|v| *v > 0.0).unwrap_or(settings.radius);
                texts.insert(Field::Radius, typed);
            } else {
                settings.distance = v.unwrap_or(settings.distance);
                texts.insert(Field::Distance, typed);
            }
        }
    }
}

pub fn strip<'a>(op: Op, settings: &ModifySettings, texts: &Texts) -> Element<'a, Message> {
    let check = |label, on, message: fn(bool) -> Message| {
        checkbox(on)
            .label(label)
            .size(14)
            .text_size(12)
            .on_toggle(message)
    };
    let moves = matches!(op, Op::Move | Op::Copy);
    let number = match op {
        Op::Array => Some(("Number", settings.count.to_string())),
        Op::Scale if !settings.graphical => Some(("Multiply by", settings.factor.to_string())),
        Op::Split => Some(("Gap", format!("{} mm", settings.gap))),
        _ => None,
    };
    row![]
        .push(
            op.can_copy()
                .then(|| check("Copy", settings.copy, Message::Copy)),
        )
        .push(moves.then(|| check("Constrain", settings.constrain, Message::Constrain)))
        .push((op == Op::Copy).then(|| check("Multiple", settings.multiple, Message::Multiple)))
        .push(
            matches!(op, Op::Move | Op::Offset | Op::Align)
                .then(|| check("Disjoin", settings.disjoin, Message::Disjoin)),
        )
        .push((op == Op::Array).then(|| check("Round a centre", settings.radial, Message::Radial)))
        .push(
            (op == Op::Array)
                .then(|| check("Click sets the last", settings.to_last, Message::ToLast)),
        )
        .push(
            (op == Op::Array)
                .then(|| check("Keep as an array", settings.associate, Message::Associate)),
        )
        .push(
            matches!(op, Op::Offset | Op::Scale)
                .then(|| check("By clicks", settings.graphical, Message::Graphical)),
        )
        .push(number.map(|(label, value)| {
            let shown = texts.get(&Field::Distance).cloned().unwrap_or(value);
            let input = text_input("", &shown)
                .id("amount")
                .size(12)
                .padding([4, 6])
                .width(80)
                .on_input(Message::Typed)
                .on_submit(Message::Submitted);
            row![text(label).size(12), input].spacing(6).align_y(Center)
        }))
        .push((op == Op::Offset && !settings.graphical).then(|| text("Distance").size(12)))
        .push((op == Op::Offset && !settings.graphical).then(|| {
            let input = tool_options::length(Field::Distance, settings.distance, texts)
                .on_input(Message::Typed)
                .on_submit(Message::Submitted);
            container(input).width(90)
        }))
        .push((op == Op::Fillet).then(|| text("Radius").size(12)))
        .push((op == Op::Fillet).then(|| {
            let input = tool_options::length(Field::Radius, settings.radius, texts)
                .on_input(Message::Typed)
                .on_submit(Message::Submitted);
            container(input).width(90)
        }))
        .push((op == Op::Rotate).then(|| {
            button(text("Place centre").size(12))
                .padding([4, 10])
                .style(button::subtle)
                .on_press(Message::PlaceCentre)
        }))
        .spacing(10)
        .align_y(Center)
        .into()
}
