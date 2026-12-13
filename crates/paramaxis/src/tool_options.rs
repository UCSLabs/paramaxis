//! Options for the wall tool: the strip beside the toolbar, and what the
//! Properties palette shows for walls not yet drawn.

use std::collections::BTreeMap;

use iced::widget::{
    TextInput, button, checkbox, column, container, pick_list, row, scrollable, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{
    BuiltIn, Category, DataType, Document, ElementId, LocationLine, RunKind, Value,
};
use paramaxis_tools::{
    ComponentSettings, Direction, HoleSettings, OpeningSettings, Pen, RunSettings, Shape, SiteKind,
    SiteTool, StairSettings, StructureKind, StructureSettings, WallSettings,
};

use crate::library::{self, Entry, LIBRARY};
use crate::properties::{self, Choice};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Field {
    /// How far the Offset tool moves a wall.
    Distance,
    /// How wide a note can be.
    Wrap,
    /// Of the corners that Fillet makes.
    Radius,
    Offset,
    Height,
    BaseOffset,
    TopOffset,
    Sill,
    SlabOffset,
    /// Angle of a roof, in degrees.
    Slope,
    Overhang,
    /// How high a slope arrow is at each end.
    Tail,
    Head,
    /// Width of a stair.
    Run,
}

#[derive(Debug, Clone)]
pub enum Message {
    Shape(Shape),
    PickLines,
    Sides(u32),
    Chain(bool),
    Rounds(bool),
    Joins(bool),
    Direction(Direction),
    ToLevel(Option<ElementId>),
    Type(ElementId),
    LocationLine(LocationLine),
    RoomBounding(bool),
    Structural(bool),
    Typed(Field, String),
    /// Enter was pressed in a field.
    Submitted,
}

/// What is being typed in each field. Valid text takes effect at once.
pub type Texts = BTreeMap<Field, String>;

pub fn update(settings: &mut WallSettings, texts: &mut Texts, message: Message) {
    match message {
        Message::Shape(shape) => (settings.shape, settings.picking) = (shape, false),
        Message::PickLines => settings.picking = true,
        Message::Sides(sides) => settings.sides = sides,
        Message::Chain(chain) => settings.chain = chain,
        Message::Rounds(on) => settings.rounds = on,
        Message::Joins(on) => settings.joins = on,
        Message::Direction(direction) => settings.direction = direction,
        Message::ToLevel(level) => settings.to_level = level,
        Message::Type(id) => settings.wall_type = id,
        Message::LocationLine(line) => settings.location_line = line,
        Message::RoomBounding(on) => settings.room_bounding = on,
        Message::Structural(on) => settings.structural = on,
        Message::Submitted => texts.clear(),
        Message::Typed(field, typed) => {
            if let Some(v) = length_of(&typed) {
                match field {
                    Field::Distance
                    | Field::Wrap
                    | Field::Sill
                    | Field::SlabOffset
                    | Field::Slope
                    | Field::Overhang
                    | Field::Tail
                    | Field::Head
                    | Field::Run => {}
                    Field::Offset => settings.offset = v,
                    Field::Radius if v > 0.0 => settings.radius = v,
                    Field::Radius => {}
                    Field::Height if v > 0.0 => settings.unconnected_height = v,
                    Field::Height => {}
                    Field::BaseOffset => settings.base_offset = v,
                    Field::TopOffset => settings.top_offset = v,
                }
            }
            texts.insert(field, typed);
        }
    }
}

pub fn length_of(typed: &str) -> Option<f64> {
    match properties::parse(DataType::Length, typed) {
        Some(Value::Length(v)) if v.is_finite() => Some(v),
        _ => None,
    }
}

/// A field for a length, outlined in red while what is typed makes no sense.
pub fn length<'a, M: Clone + 'a>(field: Field, value: f64, texts: &Texts) -> TextInput<'a, M> {
    number_field(field, value, " mm", texts, |t| length_of(t).is_some())
}

/// Reads an angle in degrees, as radians.
pub fn angle_of(typed: &str) -> Option<f64> {
    match properties::parse(DataType::Angle, typed) {
        Some(Value::Angle(v)) if v.is_finite() => Some(v),
        _ => None,
    }
}

/// Like [`length`], for an angle in radians.
pub fn angle<'a, M: Clone + 'a>(field: Field, value: f64, texts: &Texts) -> TextInput<'a, M> {
    number_field(field, value.to_degrees(), "°", texts, |t| {
        angle_of(t).is_some()
    })
}

fn number_field<'a, M: Clone + 'a>(
    field: Field,
    value: f64,
    unit: &str,
    texts: &Texts,
    is_valid: impl Fn(&str) -> bool,
) -> TextInput<'a, M> {
    let typed = texts.get(&field);
    let valid = typed.is_none_or(|t| is_valid(t));
    let shown = typed
        .cloned()
        .unwrap_or_else(|| properties::number(value, unit));
    text_input("", &shown)
        .id(format!("{field:?}"))
        .size(TEXT_SIZE)
        .padding([2, 6])
        .style(move |theme: &iced::Theme, status| {
            let mut style = text_input::default(theme, status);
            if !valid {
                style.border.color = theme.palette().danger;
            }
            style
        })
}

fn setting<'a>(settings: &WallSettings, texts: &Texts, field: Field) -> Element<'a, Message> {
    let value = match field {
        Field::Height => settings.unconnected_height,
        Field::BaseOffset => settings.base_offset,
        Field::TopOffset => settings.top_offset,
        _ => settings.offset,
    };
    length(field, value, texts)
        .on_input(move |typed| Message::Typed(field, typed))
        .on_submit(Message::Submitted)
        .into()
}

/// The button for drawing along lines that are there already.
pub fn pick_lines<'a, M: Clone + 'a>(on: bool, message: M) -> Element<'a, M> {
    button(text("Pick lines").size(TEXT_SIZE))
        .padding([4, 10])
        .style(if on { button::primary } else { button::subtle })
        .on_press(message)
        .into()
}

/// Buttons for the usual shapes to draw, and a list of the rest. `current` is
/// `None` if nothing is being drawn.
pub fn shapes<'a, M: Clone + 'a>(
    current: Option<Shape>,
    sides: u32,
    splines: bool,
    shape: fn(Shape) -> M,
    change_sides: fn(u32) -> M,
) -> Element<'a, M> {
    let usual = [Shape::Line, Shape::Rectangle, Shape::Circle];
    let buttons = usual.map(|s| {
        button(text(s.name()).size(TEXT_SIZE))
            .padding([4, 10])
            .style(if current == Some(s) {
                button::primary
            } else {
                button::subtle
            })
            .on_press(shape(s))
            .into()
    });
    let names = |s: Shape| s.name().to_string();
    let others = Shape::ALL.into_iter().filter(|s| !usual.contains(s));
    let others = others.filter(|s| splines || *s != Shape::Spline);
    let others: Vec<_> = others.map(names).collect();
    let chosen = current.filter(|s| !usual.contains(s)).map(names);
    let others = pick_list(others, chosen, move |name| {
        let found = Shape::ALL.into_iter().find(|s| s.name() == name);
        shape(found.unwrap_or(Shape::Line))
    })
    .placeholder("More shapes")
    .text_size(TEXT_SIZE)
    .padding([2, 6]);
    let polygon = current.is_some_and(Shape::is_polygon);
    let sides = polygon.then(|| {
        let counts: Vec<u32> = (3..=24).collect();
        let list = pick_list(counts, Some(sides), change_sides)
            .text_size(TEXT_SIZE)
            .padding([2, 6]);
        row![text("Sides").size(TEXT_SIZE), list]
            .spacing(6)
            .align_y(Center)
    });
    row(buttons)
        .push(others)
        .push(sides)
        .spacing(8)
        .align_y(Center)
        .into()
}

/// Reads how much to round corners by.
pub fn radius_of(typed: &str) -> Option<f64> {
    length_of(typed).filter(|v| *v > 0.0)
}

/// Whether corners are rounded as they are drawn, and by how much if so.
pub fn rounding<'a, M: Clone + 'a>(
    on: bool,
    radius: TextInput<'a, M>,
    toggle: fn(bool) -> M,
) -> Element<'a, M> {
    let check = checkbox(on)
        .label("Radius")
        .size(14)
        .text_size(TEXT_SIZE)
        .on_toggle(toggle);
    row![check]
        .push(on.then(|| container(radius).width(80)))
        .spacing(6)
        .align_y(Center)
        .into()
}

/// Changes to how detail and model lines are drawn.
#[derive(Debug, Clone)]
pub enum PenEdit {
    Shape(Shape),
    PickLines,
    Sides(u32),
    Chain(bool),
    Offset(String),
    Rounds(bool),
    Radius(String),
}

pub fn edit_pen(pen: &mut Pen, texts: &mut Texts, edit: PenEdit) {
    match edit {
        PenEdit::Shape(shape) => pen.set_shape(shape),
        PenEdit::PickLines => pen.start_picking(),
        PenEdit::Sides(sides) => pen.sides = sides,
        PenEdit::Chain(chain) => pen.chain = chain,
        PenEdit::Rounds(on) => pen.rounds = on,
        PenEdit::Radius(typed) => {
            pen.radius = radius_of(&typed).unwrap_or(pen.radius);
            texts.insert(Field::Radius, typed);
        }
        PenEdit::Offset(typed) => {
            pen.offset = length_of(&typed).unwrap_or(pen.offset);
            texts.insert(Field::Offset, typed);
        }
    }
}

pub fn pen<'a>(pen: &Pen, texts: &Texts) -> Element<'a, PenEdit> {
    let offset = length(Field::Offset, pen.offset, texts).on_input(PenEdit::Offset);
    row![
        shapes(
            (!pen.picking).then_some(pen.shape()),
            pen.sides,
            true,
            PenEdit::Shape,
            PenEdit::Sides
        ),
        pick_lines(pen.picking, PenEdit::PickLines),
        checkbox(pen.chain)
            .label("Chain")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(PenEdit::Chain),
        text("Offset").size(TEXT_SIZE),
        container(offset).width(80),
        rounding(
            pen.rounds,
            length(Field::Radius, pen.radius, texts).on_input(PenEdit::Radius),
            PenEdit::Rounds
        ),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

pub fn strip<'a>(
    doc: &'a Document,
    settings: &WallSettings,
    texts: &Texts,
) -> Element<'a, Message> {
    let label = |label| text(label).size(TEXT_SIZE);
    let direction = |d| match d {
        Direction::Height => "Height".to_string(),
        Direction::Depth => "Depth".to_string(),
    };
    let directions = [Direction::Height, Direction::Depth].map(direction);
    let levels = properties::levels(doc, true);
    let to = levels.iter().find(|c| c.id == settings.to_level).cloned();
    let mut strip = row![
        shapes(
            (!settings.picking).then_some(settings.shape),
            settings.sides,
            // Walls cannot follow one.
            false,
            Message::Shape,
            Message::Sides,
        ),
        pick_lines(settings.picking, Message::PickLines),
        checkbox(settings.chain)
            .label("Chain")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Chain),
        checkbox(settings.joins)
            .label("Join ends")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Joins),
        label("Offset"),
        container(setting(settings, texts, Field::Offset)).width(80),
        rounding(
            settings.rounds,
            length(Field::Radius, settings.radius, texts)
                .on_input(|typed| Message::Typed(Field::Radius, typed))
                .on_submit(Message::Submitted),
            Message::Rounds
        ),
        pick_list(directions, Some(direction(settings.direction)), |name| {
            Message::Direction(if name == "Depth" {
                Direction::Depth
            } else {
                Direction::Height
            })
        })
        .text_size(TEXT_SIZE)
        .padding([2, 6]),
        pick_list(levels, to, |c| Message::ToLevel(c.id))
            .text_size(TEXT_SIZE)
            .padding([2, 6]),
    ]
    .spacing(8)
    .align_y(Center);
    if settings.to_level.is_none() {
        strip = strip.push(container(setting(settings, texts, Field::Height)).width(90));
    }
    strip.into()
}

/// The Properties palette while the tool is active.
pub fn palette<'a>(
    doc: &'a Document,
    settings: &WallSettings,
    texts: &Texts,
) -> Element<'a, Message> {
    let choice = |id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    };
    let types: Vec<_> = doc
        .types_of(doc.wall_family())
        .into_iter()
        .map(choice)
        .collect();
    let field = |b: BuiltIn, editor: Element<'a, Message>| {
        let name = text(b.name()).size(TEXT_SIZE).width(FillPortion(5));
        row![name, container(editor).width(FillPortion(6))]
            .spacing(6)
            .align_y(Center)
    };
    let check = |on, message: fn(bool) -> Message| checkbox(on).size(14).on_toggle(message).into();
    let lines = LocationLine::ALL.map(|l| l.name());
    let line = pick_list(lines, Some(settings.location_line.name()), |name| {
        let found = LocationLine::ALL.into_iter().find(|l| l.name() == name);
        Message::LocationLine(found.unwrap_or_default())
    });
    let mut rows = column![
        text("New Walls").size(13).style(text::primary),
        pick_list(types, Some(choice(settings.wall_type)), |c| {
            Message::Type(c.id.expect("types always have an id"))
        })
        .text_size(13)
        .width(Fill),
        field(
            BuiltIn::LocationLine,
            line.text_size(TEXT_SIZE).padding([2, 6]).width(Fill).into()
        ),
        field(
            BuiltIn::BaseOffset,
            setting(settings, texts, Field::BaseOffset)
        ),
    ]
    .spacing(4)
    .padding(8);
    if settings.to_level.is_some() {
        rows = rows.push(field(
            BuiltIn::TopOffset,
            setting(settings, texts, Field::TopOffset),
        ));
    }
    rows = rows
        .push(field(
            BuiltIn::RoomBounding,
            check(settings.room_bounding, Message::RoomBounding),
        ))
        .push(field(
            BuiltIn::Structural,
            check(settings.structural, Message::Structural),
        ));
    scrollable(rows).width(Fill).height(Fill).into()
}

#[derive(Debug, Clone)]
pub enum OpeningMessage {
    Type(ElementId),
    Sill(String),
    Submitted,
    /// Loads the standard families that the project lacks.
    LoadFamilies,
}

pub fn update_opening(settings: &mut OpeningSettings, texts: &mut Texts, message: OpeningMessage) {
    match message {
        OpeningMessage::Type(id) => settings.type_id = id,
        OpeningMessage::Submitted => texts.clear(),
        // Done by the app, as it changes the document.
        OpeningMessage::LoadFamilies => {}
        OpeningMessage::Sill(typed) => {
            settings.sill = length_of(&typed).unwrap_or(settings.sill);
            texts.insert(Field::Sill, typed);
        }
    }
}

/// The Properties palette while placing doors or windows.
pub fn opening_palette<'a>(
    doc: &'a Document,
    category: Category,
    settings: &OpeningSettings,
    texts: &Texts,
    can_load: bool,
) -> Element<'a, OpeningMessage> {
    let name = |id| doc.name(id).unwrap_or_default();
    let choice = |id| Choice {
        id: Some(id),
        name: format!("{} : {}", doc.family_of(id).map_or("", name), name(id)),
    };
    let types: Vec<_> = doc.types_in(category).into_iter().map(choice).collect();
    let sill = length(Field::Sill, settings.sill, texts)
        .on_input(OpeningMessage::Sill)
        .on_submit(OpeningMessage::Submitted);
    column![
        text(format!("New {}", category.name()))
            .size(13)
            .style(text::primary),
        pick_list(types, Some(choice(settings.type_id)), |c| {
            OpeningMessage::Type(c.id.expect("types always have an id"))
        })
        .text_size(13)
        .width(Fill),
        row![
            text(BuiltIn::SillHeight.name())
                .size(TEXT_SIZE)
                .width(FillPortion(5)),
            container(sill).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center),
    ]
    .push(can_load.then(|| {
        button(text("Load more designs").size(TEXT_SIZE))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(OpeningMessage::LoadFamilies)
    }))
    .spacing(4)
    .padding(8)
    .into()
}

#[derive(Debug, Clone)]
pub enum StairMessage {
    Type(ElementId),
    NextLevel(bool),
    Spiral(bool),
    Clockwise(bool),
    Winders(bool),
    Typed(Field, String),
    Submitted,
}

pub fn update_stair(settings: &mut StairSettings, texts: &mut Texts, message: StairMessage) {
    match message {
        StairMessage::Type(id) => settings.type_id = id,
        StairMessage::NextLevel(on) => settings.to_next_level = on,
        StairMessage::Spiral(on) => settings.spiral = on,
        StairMessage::Clockwise(on) => settings.clockwise = on,
        StairMessage::Winders(on) => settings.winders = on,
        StairMessage::Submitted => texts.clear(),
        StairMessage::Typed(field, typed) => {
            if let Some(v) = length_of(&typed).filter(|v| *v > 0.0) {
                match field {
                    Field::Run => settings.width = v,
                    _ => settings.height = v,
                }
            }
            texts.insert(field, typed);
        }
    }
}

/// The Properties palette while drawing stairs or ramps.
pub fn stair_palette<'a>(
    doc: &'a Document,
    category: Category,
    settings: &StairSettings,
    texts: &Texts,
) -> Element<'a, StairMessage> {
    let types = doc.types_in(category).into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    let types: Vec<_> = types.collect();
    let current = types
        .iter()
        .find(|c| c.id == Some(settings.type_id))
        .cloned();
    let field = |name: &'a str, field, value| {
        let input = length(field, value, texts)
            .on_input(move |typed| StairMessage::Typed(field, typed))
            .on_submit(StairMessage::Submitted);
        row![
            text(name).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center)
    };
    let height = (!settings.to_next_level).then(|| {
        field(
            BuiltIn::UnconnectedHeight.name(),
            Field::Height,
            settings.height,
        )
    });
    column![
        text(format!("New {}", category.name()))
            .size(13)
            .style(text::primary),
        pick_list(types, current, |c| {
            StairMessage::Type(c.id.expect("types always have an id"))
        })
        .text_size(13)
        .width(Fill),
        field(BuiltIn::RunWidth.name(), Field::Run, settings.width),
        checkbox(settings.to_next_level)
            .label("Up to the next level")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(StairMessage::NextLevel),
    ]
    .push(height)
    .push((category == Category::Stairs).then(|| {
        checkbox(settings.spiral)
            .label("Spiral")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(StairMessage::Spiral)
    }))
    .push((category == Category::Stairs && !settings.spiral).then(|| {
        checkbox(settings.winders)
            .label("Winders at turns")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(StairMessage::Winders)
    }))
    .push(settings.spiral.then(|| {
        checkbox(settings.clockwise)
            .label("Clockwise going up")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(StairMessage::Clockwise)
    }))
    .spacing(6)
    .padding(8)
    .into()
}

#[derive(Debug, Clone)]
pub enum SiteMessage {
    Height(String),
    Submitted,
}

pub fn update_site(tool: &mut SiteTool, texts: &mut Texts, message: SiteMessage) {
    match message {
        SiteMessage::Submitted => texts.clear(),
        SiteMessage::Height(typed) => {
            tool.height = length_of(&typed).unwrap_or(tool.height);
            texts.insert(Field::Height, typed);
        }
    }
}

/// The Properties palette while drawing ground and the like.
pub fn site_palette<'a>(tool: &SiteTool, texts: &Texts) -> Element<'a, SiteMessage> {
    let height = tool.kind.has_height().then(|| {
        let input = length(Field::Height, tool.height, texts)
            .id("site height")
            .on_input(SiteMessage::Height)
            .on_submit(SiteMessage::Submitted);
        row![
            text(match tool.kind {
                SiteKind::Mass => "Height",
                _ => "Height above level",
            })
            .size(TEXT_SIZE)
            .width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center)
    });
    let heading = format!("New {}", tool.kind.name().to_lowercase());
    column![text(heading).size(13).style(text::primary)]
        .push(height)
        .spacing(8)
        .padding(8)
        .into()
}

#[derive(Debug, Clone)]
pub enum RunMessage {
    Type(ElementId),
    System(ElementId),
    Typed(Field, String),
    Submitted,
}

pub fn update_run(settings: &mut RunSettings, texts: &mut Texts, message: RunMessage) {
    match message {
        RunMessage::Type(id) => settings.type_id = id,
        RunMessage::System(id) => settings.system = id,
        RunMessage::Submitted => texts.clear(),
        RunMessage::Typed(field, typed) => {
            if field == Field::Slope {
                let slope = typed.trim().trim_end_matches('%').trim().parse::<f64>();
                let slope = slope.ok().filter(|v| v.abs() <= 100.0);
                settings.slope = slope.unwrap_or(settings.slope);
            } else if let Some(v) = length_of(&typed) {
                match field {
                    Field::BaseOffset => settings.offset = v,
                    Field::Run if v >= 1.0 => settings.size[0] = v,
                    Field::Height if v >= 1.0 => settings.size[1] = v,
                    _ => {}
                }
            }
            texts.insert(field, typed);
        }
    }
}

/// The Properties palette while drawing ducts, pipes and the like.
pub fn run_palette<'a>(
    doc: &'a Document,
    kind: RunKind,
    settings: &RunSettings,
    texts: &Texts,
) -> Element<'a, RunMessage> {
    let choice = |id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    };
    let list = |ids: Vec<ElementId>, current, message: fn(ElementId) -> RunMessage| {
        let all: Vec<_> = ids.into_iter().map(choice).collect();
        let current = all.iter().find(|c| c.id == Some(current)).cloned();
        pick_list(all, current, move |c| {
            message(c.id.expect("these always have an id"))
        })
        .text_size(13)
        .width(Fill)
    };
    let mut types = doc.types_in(kind.category());
    types.retain(|t| doc.run_kind(*t) == Some(kind));
    let labelled = |name: &'a str, input: TextInput<'a, RunMessage>| {
        row![
            text(name).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center)
    };
    let field = |name: &'a str, field, value| {
        let input = length(field, value, texts)
            .on_input(move |typed| RunMessage::Typed(field, typed))
            .on_submit(RunMessage::Submitted);
        labelled(name, input)
    };
    let slope = number_field(Field::Slope, settings.slope, " %", texts, |t| {
        t.trim().trim_end_matches('%').trim().parse::<f64>().is_ok()
    })
    .on_input(|typed| RunMessage::Typed(Field::Slope, typed))
    .on_submit(RunMessage::Submitted);
    let round = kind.is_round();
    column![
        text(format!("New {}", kind.category().name().to_lowercase()))
            .size(13)
            .style(text::primary),
        list(types, settings.type_id, RunMessage::Type),
        text("System").size(TEXT_SIZE),
        list(doc.systems_for(kind), settings.system, RunMessage::System),
        field(
            if round { "Diameter" } else { "Width" },
            Field::Run,
            settings.size[0]
        ),
    ]
    .push((!round).then(|| field("Height", Field::Height, settings.size[1])))
    .push(field(
        "Middle above level",
        Field::BaseOffset,
        settings.offset,
    ))
    .push(labelled("Slope", slope))
    .spacing(6)
    .padding(8)
    .into()
}

#[derive(Debug, Clone)]
pub enum StructureMessage {
    Type(ElementId),
    NextLevel(bool),
    Chain(bool),
    Typed(Field, String),
    Submitted,
}

pub fn update_structure(
    settings: &mut StructureSettings,
    texts: &mut Texts,
    message: StructureMessage,
) {
    match message {
        StructureMessage::Type(id) => settings.type_id = id,
        StructureMessage::NextLevel(on) => settings.to_next_level = on,
        StructureMessage::Chain(on) => settings.chain = on,
        StructureMessage::Submitted => texts.clear(),
        StructureMessage::Typed(field, typed) => {
            if let Some(v) = length_of(&typed) {
                match field {
                    Field::Distance if v >= 10.0 => settings.spacing = v,
                    Field::Height if v >= 1.0 => settings.height = v,
                    Field::BaseOffset => settings.offset = v,
                    _ => {}
                }
            }
            texts.insert(field, typed);
        }
    }
}

/// The Properties palette while placing structure.
pub fn structure_palette<'a>(
    doc: &'a Document,
    kind: StructureKind,
    settings: &StructureSettings,
    texts: &Texts,
) -> Element<'a, StructureMessage> {
    let types = kind.types(doc).into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    let types: Vec<_> = types.collect();
    let current = types.iter().find(|c| c.id == Some(settings.type_id));
    let current = current.cloned();
    let field = |name: &'a str, field, value| {
        let input = length(field, value, texts)
            .on_input(move |typed| StructureMessage::Typed(field, typed))
            .on_submit(StructureMessage::Submitted);
        row![
            text(name).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center)
    };
    let tick = |on, label, message: fn(bool) -> StructureMessage| {
        checkbox(on)
            .label(label)
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(message)
    };
    let rises = matches!(kind, StructureKind::Column | StructureKind::Brace);
    let line = matches!(
        kind,
        StructureKind::Beam | StructureKind::Brace | StructureKind::Truss
    );
    column![
        text(format!("New {}", kind.name().to_lowercase()))
            .size(13)
            .style(text::primary),
        pick_list(types, current, |c| {
            StructureMessage::Type(c.id.expect("types always have an id"))
        })
        .text_size(13)
        .width(Fill),
    ]
    .push((kind != StructureKind::Column && !kind.is_trim()).then(|| {
        let name = match kind {
            StructureKind::Brace => "Start offset",
            kind if kind.is_edge() => "Vertical offset",
            _ => "Height offset",
        };
        field(name, Field::BaseOffset, settings.offset)
    }))
    .push(
        (kind == StructureKind::System)
            .then(|| field("Spacing, at most", Field::Distance, settings.spacing)),
    )
    .push(rises.then(|| {
        tick(
            settings.to_next_level,
            "Up to the next level",
            StructureMessage::NextLevel,
        )
    }))
    .push((rises && !settings.to_next_level).then(|| {
        field(
            BuiltIn::UnconnectedHeight.name(),
            Field::Height,
            settings.height,
        )
    }))
    .push(line.then(|| tick(settings.chain, "Chain", StructureMessage::Chain)))
    .spacing(6)
    .padding(8)
    .into()
}

#[derive(Debug, Clone)]
pub enum ComponentMessage {
    Type(ElementId),
    Offset(String),
    Submitted,
    /// Loads a family that comes with the program.
    Library(Entry),
    FromFile,
    Edit,
    New(Category),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Named(Category);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

/// The Properties palette while placing components.
pub fn component_palette<'a>(
    doc: &'a Document,
    settings: &ComponentSettings,
    texts: &Texts,
) -> Element<'a, ComponentMessage> {
    let name = |id| doc.name(id).unwrap_or_default();
    let families = doc.loaded_families().into_iter();
    let families = families.filter(|(_, c)| !c.is_hosted() && *c != Category::DetailItems);
    let types: Vec<_> = families
        .flat_map(|(family, _)| doc.types_of(family).into_iter().map(move |t| (family, t)))
        .map(|(family, id)| Choice {
            id: Some(id),
            name: format!("{} : {}", name(family), name(id)),
        })
        .collect();
    let current = types
        .iter()
        .find(|c| c.id == Some(settings.type_id))
        .cloned();
    let offset = length(Field::BaseOffset, settings.offset, texts)
        .on_input(ComponentMessage::Offset)
        .on_submit(ComponentMessage::Submitted);
    let list = |placeholder: &str| placeholder.to_string();
    let small = |label, message| {
        button(text(label).size(TEXT_SIZE))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(message)
    };
    column![
        text("New Components").size(13).style(text::primary),
        pick_list(types, current, |c| {
            ComponentMessage::Type(c.id.expect("types always have an id"))
        })
        .text_size(13)
        .width(Fill),
        row![
            text(BuiltIn::BaseOffset.name())
                .size(TEXT_SIZE)
                .width(FillPortion(5)),
            container(offset).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center),
        small("Edit this family", ComponentMessage::Edit),
        text("More families").size(13).style(text::primary),
        pick_list(LIBRARY, None::<Entry>, ComponentMessage::Library)
            .placeholder(list("Load from the library…"))
            .text_size(TEXT_SIZE)
            .padding([3, 8])
            .width(Fill),
        pick_list(library::CATEGORIES.map(Named), None::<Named>, |c| {
            ComponentMessage::New(c.0)
        })
        .placeholder(list("Make a new family of…"))
        .text_size(TEXT_SIZE)
        .padding([3, 8])
        .width(Fill),
        small("Load from a file…", ComponentMessage::FromFile),
    ]
    .spacing(6)
    .padding(8)
    .into()
}

#[derive(Debug, Clone)]
pub enum HoleMessage {
    Typed(Field, String),
    Submitted,
}

pub fn update_hole(settings: &mut HoleSettings, texts: &mut Texts, message: HoleMessage) {
    match message {
        HoleMessage::Submitted => texts.clear(),
        HoleMessage::Typed(field, typed) => {
            match (field, length_of(&typed)) {
                (Field::Sill, Some(v)) => settings.sill = v,
                (Field::Height, Some(v)) if v > 0.0 => settings.height = v,
                _ => {}
            }
            texts.insert(field, typed);
        }
    }
}

/// The Properties palette while cutting plain openings.
pub fn hole_palette<'a>(settings: &HoleSettings, texts: &Texts) -> Element<'a, HoleMessage> {
    let field = |name: &'a str, field, value| {
        let input = length(field, value, texts)
            .on_input(move |typed| HoleMessage::Typed(field, typed))
            .on_submit(HoleMessage::Submitted);
        row![
            text(name).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(Center)
    };
    column![
        text("New Wall Openings").size(13).style(text::primary),
        field(BuiltIn::SillHeight.name(), Field::Sill, settings.sill),
        field(
            BuiltIn::OpeningHeight.name(),
            Field::Height,
            settings.height
        ),
    ]
    .spacing(4)
    .padding(8)
    .into()
}
