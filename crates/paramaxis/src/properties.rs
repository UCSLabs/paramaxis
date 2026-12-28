//! The Properties palette: the selected element's parameters, grouped and editable.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use iced::widget::{
    Column as Rows, button, checkbox, column, container, mouse_area, pick_list, row, scrollable,
    text, text_input, tooltip,
};
use iced::{Element, Fill, FillPortion};
use paramaxis_core::browse::Listed;
use paramaxis_core::{
    BuiltIn, Category, CurveSays, DataType, Document, ElementId, Hold, Parameter, ParameterGroup,
    ParameterId, PhaseFilter, Reference, Setting, Side, SpotSays, SymbolView, Underlay, Value,
    ViewKind,
};
use paramaxis_tools::Sketch;

use crate::dock::Panel;
use crate::review::Page;
use crate::viewing::Named;

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone)]
pub enum Message {
    Typed(ParameterId, String),
    Submitted,
    /// The pointer left the palette, which applies edits as Enter does.
    Left,
    Chose(ParameterId, Value),
    TypeChose(ElementId),
    /// Shows the selected elements' type instead of the elements.
    EditType(ElementId),
    DuplicateType,
    /// Opens the dialog for what a type is made of.
    Layers(ElementId),
    EditBoundary(ElementId),
    /// Opens the dialog for what some text says.
    EditText(Page),
    UprightTemplate(Option<Side>, Option<ElementId>),
    UprightPhase(Option<Side>, ElementId),
    UprightPhaseFilter(Option<Side>, PhaseFilter),
    SaveUprightTemplate(Panel),
    /// Opens the editor of a family.
    EditFamily(ElementId),
    /// Makes walls rise to the roof above them, or stops them.
    AttachTop(bool),
    /// What the tops of the walls selected follow, and then their feet.
    FollowTop(Option<ElementId>),
    FollowBase(Option<ElementId>),
    /// How many an array is to have, as it is typed.
    ArrayCount(String),
    /// Has stairs built again as far as a level.
    ContinueStair(Option<ElementId>),
    /// Adds an elevation that looks so many quarter turns clockwise from one, or
    /// deletes it.
    ElevationBeside(ElementId, u8, bool),
    /// Changes what a legend shows, which way and how much of it.
    Symbol(ElementId, (ElementId, SymbolView, f64)),
    /// Draws a stair or ramp again.
    RedrawStair(ElementId),
    /// Has railings go up and down with something.
    HostRailing(Option<ElementId>),
    /// Gives a stair its usual landings again.
    UsualLandings(ElementId),
    /// Has the outline of one of its runs drawn, counted from zero.
    EditRun(ElementId, usize),
    StraightRuns(ElementId),
    /// Makes a wall a rectangle again.
    ResetProfile(ElementId),
    /// Whether a length of a dimension is free, locked or driven.
    HoldLength(ElementId, [Reference; 2], Hold),
    /// Says something else about the same thing.
    Measured(ElementId, Measured),
    /// The roof that the roofs selected stop at.
    JoinRoof(Option<ElementId>),
    TypeNamed(String),
    /// Colours the rooms or areas of a view by a parameter.
    ViewColor(ElementId, Option<ParameterId>),
    /// Colours a plan by a colour scheme.
    ViewScheme(ElementId, ElementId),
    KeyCorner(ElementId, paramaxis_core::KeyCorner),
    /// Opens those to change them.
    ColorSchemes,
    /// Sets how many times smaller than life a view prints.
    ViewScale(ElementId, u32),
    /// Whether true north is up the sheet for a plan.
    ViewNorth(ElementId, bool),
    ViewJoins(ElementId, bool),
    /// The same for an elevation or section.
    SideScale(Side, u32),
    ViewNamed(String),
    ViewCut(String),
    ViewTemplate(ElementId, Option<ElementId>),
    /// Makes a template from how a view is set up.
    SaveTemplate(ElementId),
    /// Sets the phase that a view shows, or the last of them.
    ViewPhase(ElementId, ElementId),
    /// The scope box a plan is cropped to, or none.
    ViewScopeBox(ElementId, Option<ElementId>),
    /// The same for a 3D view, which is cut to it.
    UprightScopeBox(Option<Side>, Option<ElementId>),
    /// How wide a 3D view sees across its shorter side, in degrees.
    UprightAngle(Option<Side>, u32),
    /// How wide a 3D view sees, as typed so far.
    AngleTyped(Option<Side>, String),
    ViewPhaseFilter(ElementId, PhaseFilter),
    /// Shows another level under that of a plan, or none.
    ViewUnderlay(ElementId, Option<Underlay>),
    /// Opens the dialog for what a view shows.
    Visibility,
    /// Folds a group of parameters away, or brings it back.
    Fold(ParameterGroup),
    /// Goes on with only one category of those selected.
    Only(Category),
    /// Copies a view, with or without what is written in it.
    DuplicateView(ElementId, bool),
    /// Adds a view of part of one, with the same writing.
    PartView(ElementId),
    /// Makes one of those a view in its own right.
    OwnView(ElementId),
    DeleteView(ElementId),
    /// Starts drawing the only part of the plan to show.
    Crop,
    /// Shows all of a view again.
    Uncrop(ElementId),
    /// Asks for an outline to crop a plan to.
    CropShape,
    /// Types in or chooses one of the project's parameters for a view, sheet or
    /// schedule.
    Own(Listed, Box<Message>),
    /// Goes back to the elements.
    Done,
}

/// What something measured can say.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measured {
    Curve(CurveSays),
    Spot(SpotSays),
    /// Whether an arrow keeps to true north.
    North(bool),
}

/// Text typed but not yet applied.
pub type Drafts = BTreeMap<ParameterId, String>;

/// An entry in a dropdown of elements.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: Option<ElementId>,
    pub name: String,
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// Which way an underlay is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LooksUp(bool);

impl fmt::Display for LooksUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0 { "Up, at ceilings" } else { "Down" })
    }
}

/// Whether walls that meet in a plan keep a line between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Joins(bool);

impl fmt::Display for Joins {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0 { "Shown" } else { "Clean" })
    }
}

/// What is up the sheet for a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WayUp(bool);

impl fmt::Display for WayUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0 { "True north" } else { "As drawn" })
    }
}

pub fn view<'a>(
    doc: &'a Document,
    selected: &BTreeSet<ElementId>,
    common: &[Parameter],
    drafts: &'a Drafts,
    here: Option<Panel>,
    typed: &ViewDraft,
    folded: &BTreeSet<ParameterGroup>,
) -> Element<'a, Message> {
    let Some(first) = selected.first() else {
        let plan = |p| Some((p, doc.view_kind(p).ok()?));
        return match here {
            Some(Panel::Plan(p)) if let Some((view, kind)) = plan(p) => {
                view_palette(doc, view, kind, typed, folded)
            }
            Some(panel) if let Some(side) = crate::viewing::side_of(panel) => {
                upright_palette(doc, panel, side, typed, folded)
            }
            _ => container(text("Select something to see its properties.").size(TEXT_SIZE))
                .padding(8)
                .into(),
        };
    };
    let category = doc.category(*first).map_or("", |c| c.name());
    let kinds = kinds(doc, selected);
    let mut title = match kinds.len() {
        0 | 1 => format!("{category} ({})", selected.len()),
        _ => format!("Several kinds ({})", selected.len()),
    };
    // Where they belong, if it is all the same place.
    let option = shared(selected.iter().map(|id| doc.option_of(*id)));
    let group = shared(selected.iter().map(|id| doc.group_of(*id)));
    let assembly = shared(selected.iter().map(|id| doc.assembly_of(*id)));
    for (kind, id) in [("", option), ("group ", group), ("assembly ", assembly)] {
        if let Some(name) = id.and_then(|id| doc.name(id).ok()) {
            title += &format!(", in {kind}{name}");
        }
    }
    let one = (kinds.len() == 1).then(|| kinds[0].category);
    let art = one.map_or(crate::icons::FILTER, crate::icons::of);
    let several = (kinds.len() > 1).then(|| {
        // Parameters that differ show blank, and these narrow it down.
        pick_list(kinds, None::<Kinds>, |k| Message::Only(k.category))
            .placeholder("Choose one kind")
            .text_size(TEXT_SIZE)
            .padding([3, 7])
            .width(Fill)
    });
    let header = row![
        picture(art),
        column![
            text(title).size(TEXT_SIZE).style(text::secondary),
            type_selector(doc, selected)
        ]
        .push(several)
        .spacing(3),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let rows = column![header]
        .push(
            shared(selected.iter().map(|id| doc.type_of(*id).ok())).map(|id| {
                let boundary = selected.len() == 1 && Sketch::can_edit(doc, *first);
                let family = doc.family_of(*first).ok();
                let loaded = doc.loaded_families();
                let editable = family.filter(|f| loaded.iter().any(|(id, _)| id == f));
                let attached = selected.iter().map(|id| doc.attached_to(*id));
                let walls = attached.clone().all(|a| a.is_ok());
                let one = selected.len() == 1;
                let words = match doc.category(*first) {
                    Ok(Category::TextNotes) if one => Some(Page::Note),
                    Ok(Category::ModelText) if one => Some(Page::ModelText),
                    _ => None,
                };
                let any = attached.flatten().any(|a| a.is_some());
                let stair = one && doc.stair_goes_on_to(*first).is_ok();
                let shaped = one && doc.has_wall_profile(*first);
                row![small_button("Edit type", Message::EditType(id))]
                    .push(stair.then(|| small_button("Redraw", Message::RedrawStair(*first))))
                    .push(boundary.then(|| {
                        small_button(edit_label(doc, *first), Message::EditBoundary(*first))
                    }))
                    .push(
                        shaped
                            .then(|| small_button("Reset profile", Message::ResetProfile(*first))),
                    )
                    .push(words.map(|page| small_button("Edit text…", Message::EditText(page))))
                    .push(editable.map(|f| small_button("Edit family", Message::EditFamily(f))))
                    .push(walls.then(|| small_button("Attach top", Message::AttachTop(true))))
                    .push(any.then(|| small_button("Detach top", Message::AttachTop(false))))
                    .spacing(6)
            }),
        )
        .push(
            (selected.len() == 1)
                .then(|| stair_shapes(doc, *first))
                .flatten(),
        )
        .push((selected.len() == 1).then(|| circuits(doc, *first)))
        .push(
            (selected.len() == 1)
                .then(|| elevation_ways(doc, *first))
                .flatten(),
        )
        .push(
            (selected.len() == 1)
                .then(|| symbol_shown(doc, *first))
                .flatten(),
        )
        .push(
            (selected.len() == 1)
                .then(|| measured(doc, *first))
                .flatten(),
        )
        .push(
            (selected.len() == 1)
                .then(|| held_lengths(doc, *first))
                .flatten(),
        )
        .push(group.and_then(|group| {
            let count = doc.array_of(group).len();
            (count > 0).then(|| {
                let shown = typed.count.clone().unwrap_or(count.to_string());
                row![
                    text("Number in array")
                        .size(TEXT_SIZE)
                        .width(FillPortion(5)),
                    text_input("", &shown)
                        .id("array-count")
                        .size(TEXT_SIZE)
                        .padding([2, 6])
                        .width(FillPortion(6))
                        .on_input(Message::ArrayCount)
                        .on_submit(Message::Submitted),
                ]
                .spacing(6)
                .padding([0, 5])
                .align_y(iced::Center)
            })
        }))
        .push(followed(doc, selected))
        .spacing(3)
        .padding(8);
    let rows = parameter_rows(rows, doc, common, drafts, folded);
    let rows = rows.push(
        (selected.len() == 1)
            .then(|| received(doc, *first))
            .flatten(),
    );
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Message::Left)
        .into()
}

/// What an element came with from another program, which is only to be read.
fn received<'a>(doc: &Document, id: ElementId) -> Option<Element<'a, Message>> {
    let sets = doc.received_shown(id);
    if sets.is_empty() {
        return None;
    }
    let quiet = |words: String| text(words).size(TEXT_SIZE).style(text::secondary);
    let title = "Received from another program. It may no longer be right if this was edited.";
    let mut rows = column![quiet(title.into())].spacing(4).padding([6, 5]);
    for (set, values) in sets {
        rows = rows.push(text(set).size(TEXT_SIZE));
        for (name, value) in values {
            let name = container(quiet(name)).width(FillPortion(5));
            let value = container(text(value).size(TEXT_SIZE)).width(FillPortion(6));
            rows = rows.push(row![name, value].spacing(6));
        }
    }
    Some(rows.into())
}

/// So many of a category, among what is selected.
#[derive(Debug, Clone, PartialEq)]
struct Kinds {
    category: Category,
    count: usize,
}

impl fmt::Display for Kinds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.category.name(), self.count)
    }
}

fn kinds(doc: &Document, selected: &BTreeSet<ElementId>) -> Vec<Kinds> {
    let mut counts: BTreeMap<Category, usize> = BTreeMap::new();
    for category in selected.iter().filter_map(|id| doc.category(*id).ok()) {
        *counts.entry(category).or_default() += 1;
    }
    let kinds = counts.into_iter();
    kinds
        .map(|(category, count)| Kinds { category, count })
        .collect()
}

/// What it is, at the head of the palette. In colours that show on light and
/// dark alike.
fn picture<'a>(art: &'static str) -> Element<'a, Message> {
    let ink = iced::Color::from_rgb8(118, 126, 138);
    let accent = iced::Color::from_rgb8(58, 134, 218);
    crate::icons::show(art, 34.0, ink, accent)
}

/// What the tops and the feet of walls follow, to choose from all that is in
/// line with the first of them, or the roof that roofs stop at.
fn followed<'a>(doc: &Document, selected: &BTreeSet<ElementId>) -> Option<Element<'a, Message>> {
    let first = *selected.first()?;
    let are_roofs = || {
        let mut all = selected.iter();
        all.all(|id| doc.joined_to(*id).is_ok() && doc.category(*id) == Ok(Category::Roofs))
    };
    if are_roofs() {
        let roofs = doc.types_in(Category::Roofs).into_iter();
        let others = roofs
            .flat_map(|kind| doc.instances_of(kind))
            .filter(|id| !selected.contains(id) && doc.joined_to(*id) != Ok(Some(first)));
        return follow_row(
            doc,
            "Stops at",
            "(nothing)",
            others.collect(),
            shared(selected.iter().map(|id| doc.joined_to(*id).ok())),
            |c| Message::JoinRoof(c.id),
        );
    }
    if selected.iter().all(|id| doc.railing_host(*id).is_ok()) {
        return follow_row(
            doc,
            "Goes along",
            "(its level)",
            doc.hosts_under(first),
            shared(selected.iter().map(|id| doc.railing_host(*id).ok())),
            |c| Message::HostRailing(c.id),
        );
    }
    if selected.iter().all(|id| doc.stair_goes_on_to(*id).is_ok()) {
        let mut all = doc.levels_over_stair(first);
        let now = shared(selected.iter().map(|id| doc.stair_goes_on_to(*id).ok()));
        if let Some(id) = now.flatten().filter(|id| !all.contains(id)) {
            all.push(id);
        }
        let choice = |id| Choice {
            id: Some(id),
            name: doc.name(id).unwrap_or_default().into(),
        };
        let nothing = Choice {
            id: None,
            name: "(no further)".into(),
        };
        let shown = now.map(|id| id.map_or(nothing.clone(), choice));
        let choices = std::iter::once(nothing).chain(all.into_iter().map(choice));
        return choose_row("Goes on up to", choices.collect(), shown, |c| {
            Message::ContinueStair(c.id)
        });
    }
    if !selected.iter().all(|id| doc.attached_to(*id).is_ok()) {
        return None;
    }
    let top = follow_row(
        doc,
        "Top follows",
        "(its own height)",
        doc.slabs_in_line(first),
        shared(selected.iter().map(|id| doc.attached_to(*id).ok())),
        |c| Message::FollowTop(c.id),
    );
    let mut under = doc.slabs_in_line(first);
    under.extend(doc.ground_under_wall(first));
    let base = follow_row(
        doc,
        "Base follows",
        "(its own base)",
        under,
        shared(selected.iter().map(|id| doc.stands_on(*id).ok())),
        |c| Message::FollowBase(c.id),
    );
    (top.is_some() || base.is_some()).then(|| column![].push(top).push(base).spacing(3).into())
}

/// A dropdown of floors, ceilings and roofs, with what they all have now if
/// they agree. None if there is nothing to choose.
fn follow_row<'a>(
    doc: &Document,
    label: &'a str,
    nothing: &str,
    mut all: Vec<ElementId>,
    now: Option<Option<ElementId>>,
    choose: fn(Choice) -> Message,
) -> Option<Element<'a, Message>> {
    let choice = |id| {
        let kind = doc.type_of(id).and_then(|t| doc.name(t)).unwrap_or("");
        let what = doc.category(id).map_or("", |c| c.name());
        let height = doc.elevation(id).unwrap_or_default();
        Choice {
            id: Some(id),
            name: format!("{} at {height:.0}, {kind}", what.trim_end_matches('s')),
        }
    };
    let nothing = Choice {
        id: None,
        name: nothing.into(),
    };
    if let Some(id) = now.flatten().filter(|id| !all.contains(id)) {
        all.push(id);
    }
    let shown = now.map(|id| id.map_or(nothing.clone(), choice));
    let choices: Vec<_> = std::iter::once(nothing)
        .chain(all.into_iter().map(choice))
        .collect();
    choose_row(label, choices, shown, choose)
}

fn choose_row<'a>(
    label: &'a str,
    choices: Vec<Choice>,
    shown: Option<Choice>,
    choose: fn(Choice) -> Message,
) -> Option<Element<'a, Message>> {
    (choices.len() > 1).then(|| {
        row![
            text(label).size(TEXT_SIZE).width(FillPortion(5)),
            pick_list(choices, shown, choose)
                .placeholder("(several)")
                .text_size(TEXT_SIZE)
                .padding([2, 6])
                .width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(iced::Center)
        .into()
    })
}

/// The circuits that a panel feeds, or the one that feeds a device.
fn circuits<'a>(doc: &Document, id: ElementId) -> Element<'a, Message> {
    let mut rows = column![].spacing(2);
    for (_, circuit) in doc.circuits() {
        if circuit.panel != id && !circuit.members().contains(&id) {
            continue;
        }
        let load = doc.circuit_load(circuit);
        // At the usual voltage, as that is all there is to go by.
        let amps = load / 230.0;
        let over = if amps > circuit.rating {
            ", overloaded"
        } else {
            ""
        };
        let count = circuit.members().len();
        let said = format!(
            "Circuit {}: {count} devices, {load:.0} VA, {amps:.1} of {} A{over}",
            circuit.number, circuit.rating
        );
        rows = rows.push(text(said).size(TEXT_SIZE));
    }
    rows.into()
}

/// Something to colour by.
#[derive(Debug, Clone, PartialEq)]
struct ColorBy(Option<ParameterId>, Option<ElementId>, String);

impl fmt::Display for ColorBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.2)
    }
}

/// What is typed for a view but not yet applied.
#[derive(Debug, Clone, Default)]
pub struct ViewDraft {
    pub name: Option<String>,
    pub cut: Option<String>,
    /// How wide a 3D view sees, in degrees.
    pub angle: Option<(Option<Side>, String)>,
    /// How many there are to be in the array that is selected.
    pub count: Option<String>,
    /// One of the project's parameters, for whatever it was typed for.
    pub own: Option<(Listed, ParameterId, String)>,
}

/// What plans are usually drawn at.
pub const SCALES: [u32; 8] = [5, 10, 20, 50, 100, 200, 500, 1000];

/// How many times smaller than life something is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale(pub u32);

impl fmt::Display for Scale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "1 : {}", self.0)
    }
}

/// The same for an elevation, section or 3D view.
fn upright_palette<'a>(
    doc: &'a Document,
    panel: Panel,
    side: Option<Side>,
    typed: &ViewDraft,
    folded: &BTreeSet<ParameterGroup>,
) -> Element<'a, Message> {
    let field = |label: &'a str, input: Element<'a, Message>| {
        row![
            text(label).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(iced::Center)
    };
    let upright = doc.upright(side);
    let templates = crate::templates::choices(doc, true);
    let current = templates.iter().find(|c| c.0 == upright.template).cloned();
    let templates = pick_list(templates, current, move |c| {
        Message::UprightTemplate(side, c.0)
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let shown = doc.phase_on(&upright);
    let choices = phases(doc, false);
    let current = choices.iter().find(|c| c.id == shown).cloned();
    let phase = pick_list(choices, current, move |c| {
        Message::UprightPhase(side, c.id.expect("a phase always has an id"))
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let filter = upright.filter_of_phases();
    let filter: Element<'a, Message> = if doc.governs(upright.template, Setting::PhaseFilter) {
        let name = text(doc.phase_filter_name(filter)).size(TEXT_SIZE);
        name.style(text::secondary).into()
    } else {
        pick_list(
            phase_filters(doc),
            Some(FilterChoice::of(doc, filter)),
            move |f| Message::UprightPhaseFilter(side, f.0),
        )
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill)
        .into()
    };
    // Only 3D views are cut to scope boxes.
    let scope = matches!(side, None | Some(Side::Model(_))).then(|| {
        let boxes = scope_boxes(doc);
        let current = doc.upright_scope_box(side);
        let current = boxes.iter().find(|c| c.id == current).cloned();
        let list = pick_list(boxes, current, move |c| {
            Message::UprightScopeBox(side, c.id)
        });
        field(
            "Scope box",
            list.text_size(TEXT_SIZE).padding([2, 6]).width(Fill).into(),
        )
    });
    let angle = matches!(side, None | Some(Side::Model(_))).then(|| {
        let saved = upright
            .saved
            .map_or(paramaxis_core::Orientation::USUAL, |s| s.angle);
        let now = format!("{}°", saved.to_degrees().round() as u32);
        let shown = match &typed.angle {
            Some((at, typed)) if *at == side => typed.clone(),
            _ => now,
        };
        let input = text_input("", &shown)
            .id("Field of view")
            .size(TEXT_SIZE)
            .padding([2, 6])
            .on_input(move |t| Message::AngleTyped(side, t))
            .on_submit(Message::Submitted);
        field("Field of view", input.into())
    });
    let rows = column![
        text(panel.title(doc))
            .size(TEXT_SIZE)
            .style(text::secondary),
        field("Template", templates.into()),
        field("Phase", phase.into()),
        field("Phase filter", filter),
        scope,
        angle,
        row![
            small_button("Visibility…", Message::Visibility),
            small_button("Save as template", Message::SaveUprightTemplate(panel)),
        ],
    ]
    .push(own_rows(doc, Listed::Upright(side), typed, folded))
    .spacing(4)
    .padding(8);
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Message::Left)
        .into()
}

/// The project's parameters of a view, sheet or schedule, if it has any.
pub fn own_rows<'a>(
    doc: &'a Document,
    of: Listed,
    typed: &ViewDraft,
    folded: &BTreeSet<ParameterGroup>,
) -> Option<Element<'a, Message>> {
    let mut all = doc.own_parameters(of);
    if all.is_empty() {
        return None;
    }
    for parameter in &mut all {
        // Not ticked, until it is.
        if parameter.data_type == DataType::YesNo && parameter.value.is_none() {
            parameter.value = Some(Value::YesNo(false));
        }
    }
    let typed = typed.own.iter().filter(|(on, ..)| *on == of);
    let drafts = typed.map(|(_, id, typed)| (*id, typed.clone())).collect();
    let rows = parameter_rows(column![].spacing(2), doc, &all, &drafts, folded);
    Some(Element::from(rows).map(move |message| match message {
        Message::Typed(..) | Message::Chose(..) => Message::Own(of, Box::new(message)),
        message => message,
    }))
}

/// The palette for a plan, while nothing is selected.
fn view_palette<'a>(
    doc: &'a Document,
    view: ElementId,
    kind: ViewKind,
    typed: &ViewDraft,
    folded: &BTreeSet<ParameterGroup>,
) -> Element<'a, Message> {
    let field = |label: &'a str, input: Element<'a, Message>| {
        row![
            text(label).size(TEXT_SIZE).width(FillPortion(5)),
            container(input).width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(iced::Center)
    };
    let template = doc.template_of(view);
    let settings = doc
        .view_settings(view)
        .map(|s| s.into_owned())
        .unwrap_or_default();
    let name = doc.name(view).unwrap_or_default();
    let name = text_input("", typed.name.as_deref().unwrap_or(name))
        .id("View Name")
        .size(13)
        .on_input(Message::ViewNamed)
        .on_submit(Message::Submitted);

    let mut templates = vec![Choice {
        id: None,
        name: "(its own settings)".into(),
    }];
    templates.extend(doc.templates_for(false).into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    }));
    let current = templates.iter().find(|c| c.id == template).cloned();
    let templates = pick_list(templates, current, move |c| {
        Message::ViewTemplate(view, c.id)
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);

    let usual = if kind.is_ceiling() {
        paramaxis_tools::CEILING_CUT
    } else {
        paramaxis_tools::CUT_HEIGHT
    };
    let cut = number(settings.cut_height.unwrap_or(usual), " mm");
    // Settings that come from a template are changed there.
    let locked = |setting| doc.governs(template, setting);
    let plain = |shown: String| text(shown).size(TEXT_SIZE).style(text::secondary);
    let scale: Element<'a, Message> = if locked(Setting::Scale) {
        plain(Scale(settings.scale).to_string()).into()
    } else {
        let scales = SCALES.map(Scale);
        pick_list(scales, Some(Scale(settings.scale)), move |s| {
            Message::ViewScale(view, s.0)
        })
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill)
        .into()
    };
    let cut: Element<'a, Message> = if locked(Setting::CutHeight) {
        plain(cut).into()
    } else {
        text_input("", typed.cut.as_deref().unwrap_or(&cut))
            .id("Cut Height")
            .size(TEXT_SIZE)
            .padding([2, 6])
            .on_input(Message::ViewCut)
            .on_submit(Message::Submitted)
            .into()
    };
    let phase = doc.phase_of(view);
    let choices = phases(doc, false);
    let current = choices.iter().find(|c| c.id == phase).cloned();
    let phase = pick_list(choices, current, move |c| {
        Message::ViewPhase(view, c.id.expect("a phase always has an id"))
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let phase_filter: Element<'a, Message> = if locked(Setting::PhaseFilter) {
        let name = doc.phase_filter_name(settings.phase_filter);
        text(name).size(TEXT_SIZE).style(text::secondary).into()
    } else {
        let current = FilterChoice::of(doc, settings.phase_filter);
        pick_list(phase_filters(doc), Some(current), move |f| {
            Message::ViewPhaseFilter(view, f.0)
        })
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill)
        .into()
    };
    let under = doc.underlay(view);
    let levels = doc.levels().into_iter().filter(|l| *l != kind.level());
    let mut levels: Vec<_> = levels
        .map(|id| Choice {
            id: Some(id),
            name: doc.name(id).unwrap_or_default().into(),
        })
        .collect();
    levels.insert(
        0,
        Choice {
            id: None,
            name: "(none)".into(),
        },
    );
    let current = levels.iter().find(|c| c.id == under.map(|u| u.level));
    let current = current.cloned();
    // Looked at the way that the plan is, unless something else is chosen.
    let up = under.map_or(kind.is_ceiling(), |u| u.up);
    let underlay = pick_list(levels, current, move |c| {
        Message::ViewUnderlay(view, c.id.map(|level| Underlay { level, up }))
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let looking = under.map(|under| {
        let ways = [LooksUp(false), LooksUp(true)];
        let way = pick_list(ways, Some(LooksUp(under.up)), move |way| {
            Message::ViewUnderlay(view, Some(Underlay { up: way.0, ..under }))
        });
        field(
            "Underlay looks",
            way.text_size(TEXT_SIZE).padding([2, 6]).width(Fill).into(),
        )
    });
    let boxes = scope_boxes(doc);
    let current = doc.view_scope_box(view);
    let current = boxes.iter().find(|c| c.id == current).cloned();
    let scope_box = pick_list(boxes, current, move |c| Message::ViewScopeBox(view, c.id))
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(Fill);
    let ways = [WayUp(false), WayUp(true)];
    let way_up = pick_list(ways, Some(WayUp(settings.to_north)), move |way| {
        Message::ViewNorth(view, way.0)
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let joins = [Joins(false), Joins(true)];
    let joins = pick_list(joins, Some(Joins(settings.joins_shown)), move |j| {
        Message::ViewJoins(view, j.0)
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let title = crate::dock::Panel::Plan(view).title(doc);
    let rows = column![
        text(title).size(TEXT_SIZE).style(text::secondary),
        name,
        row![
            small_button("Duplicate", Message::DuplicateView(view, false)),
            small_button("with writing", Message::DuplicateView(view, true)),
            small_button("Delete", Message::DeleteView(view)),
        ],
        field("Template", templates.into()),
        field("Scale", scale),
        field("Cut height", cut),
        field("Up the sheet", way_up.into()),
        field("Wall joins", joins.into()),
        field("Underlay", underlay.into()),
        looking,
        field("Phase", phase.into()),
        field("Phase filter", phase_filter),
        row![
            small_button("Visibility…", Message::Visibility),
            small_button("Save as template", Message::SaveTemplate(view)),
        ],
        field("Scope box", scope_box.into()),
        row![
            small_button("Crop…", Message::Crop),
            small_button("to a shape…", Message::CropShape)
        ]
        .push(
            doc.crop(view)
                .map(|_| small_button("Show all of it", Message::Uncrop(view)))
        ),
    ]
    .spacing(4)
    .padding(8);
    let own = own_rows(doc, Listed::Plan(view), typed, folded);
    let palette = |rows: Rows<'a, Message>| {
        let rows = rows.push(own);
        mouse_area(iced::widget::scrollable(rows).height(Fill))
            .on_exit(Message::Left)
            .into()
    };
    if kind.is_ceiling() {
        return palette(rows);
    }
    let label = match kind.scheme() {
        Some(_) => "Colour areas by",
        None => "Colour rooms by",
    };
    let parameters = doc.coloring_parameters(kind.scheme()).into_iter();
    let parameters = parameters.map(|(id, name, _)| ColorBy(Some(id), None, name));
    let schemes = doc.color_schemes().into_iter().filter_map(|id| {
        let scheme = doc.color_scheme(id).ok()?;
        let fits = scheme.areas == kind.scheme();
        fits.then(|| ColorBy(None, Some(id), format!("Scheme: {}", scheme.name)))
    });
    let mut choices = vec![ColorBy(None, None, "(not coloured)".into())];
    choices.extend(schemes.chain(parameters));
    let current = (doc.view_color(view), doc.view_scheme(view));
    let mut found = choices.iter().filter(|c| (c.0, c.1) == current);
    let current = found.next().cloned();
    let is_coloured = current
        .as_ref()
        .is_some_and(|c| c.0.is_some() || c.1.is_some());
    let list = pick_list(choices, current, move |c| match c.1 {
        Some(scheme) => Message::ViewScheme(view, scheme),
        None => Message::ViewColor(view, c.0),
    })
    .text_size(TEXT_SIZE)
    .padding([2, 6])
    .width(Fill);
    let schemes = small_button("Colour schemes…", Message::ColorSchemes);
    let rows = rows.push(field(label, list.into()));
    let rows = match is_coloured {
        true => {
            let corners = paramaxis_core::KeyCorner::ALL;
            let corner = pick_list(corners, Some(doc.key_corner(view)), move |c| {
                Message::KeyCorner(view, c)
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill);
            rows.push(field("Key in", corner.into()))
        }
        false => rows,
    };
    palette(rows.push(schemes))
}

/// The palette while editing a type. Changes reach everything of that type.
pub fn type_view<'a>(
    doc: &'a Document,
    type_id: ElementId,
    name: Option<&'a str>,
    common: &[Parameter],
    drafts: &'a Drafts,
    folded: &BTreeSet<ParameterGroup>,
) -> Element<'a, Message> {
    let count = doc.instances_of(type_id).len();
    let current = doc.name(type_id).unwrap_or_default();
    let rows = column![
        text(format!("Type, used by {count}"))
            .size(TEXT_SIZE)
            .style(text::secondary),
        text_input("Type name", name.unwrap_or(current))
            .id("Type Name")
            .size(13)
            .on_input(Message::TypeNamed)
            .on_submit(Message::Submitted),
        row![
            small_button("Duplicate", Message::DuplicateType),
            small_button("Done", Message::Done),
        ]
        .push(
            crate::layers::has_layers(doc, type_id)
                .then(|| small_button("Layers…", Message::Layers(type_id)))
        )
        .spacing(6),
    ]
    .spacing(4)
    .padding(8);
    let rows = parameter_rows(rows, doc, common, drafts, folded);
    mouse_area(scrollable(rows).width(Fill).height(Fill))
        .on_exit(Message::Left)
        .into()
}

/// What to call sketching something again.
pub fn edit_label(doc: &Document, id: ElementId) -> &'static str {
    match doc.category(id) {
        Ok(Category::DetailLines | Category::Lines) => "Edit line",
        Ok(Category::Stairs | Category::Ramps) => "Edit landings",
        Ok(Category::Walls) => "Edit profile",
        _ => "Edit boundary",
    }
}

/// Ways to give the runs and landings of a stair outlines of their own.
fn stair_shapes<'a>(doc: &Document, id: ElementId) -> Option<Element<'a, Message>> {
    let runs = doc.stair_run_count(id);
    let label = |run: usize| match runs {
        1 => "Edit run".into(),
        _ => format!("Edit run {}", run + 1),
    };
    let edit = (0..runs).map(|run| {
        button(text(label(run)).size(TEXT_SIZE))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(Message::EditRun(id, run))
            .into()
    });
    let straight = doc
        .has_sketched_runs(id)
        .then(|| small_button("Straight runs", Message::StraightRuns(id)));
    let usual = doc
        .has_sketched_landings(id)
        .then(|| small_button("Usual landings", Message::UsualLandings(id)));
    let all = edit.chain(straight).chain(usual);
    let all = iced::widget::Row::from_iter(all).spacing(6).wrap();
    (runs > 0).then(|| all.into())
}

/// The other ways that elevations can look from the mark of one.
fn elevation_ways<'a>(doc: &Document, id: ElementId) -> Option<Element<'a, Message>> {
    let (_, (x, y)) = doc.elevation_mark(id)?;
    // Which way it looks, clockwise from up the plan.
    let up = (x.atan2(y) / std::f64::consts::FRAC_PI_2).round() as i32;
    let ways = (0..4).map(|way| {
        let quarter = (way - up).rem_euclid(4) as u8;
        let is_on = doc.elevation_beside(id, quarter).is_some();
        let change = (quarter != 0).then_some(move |on| Message::ElevationBeside(id, quarter, on));
        checkbox(is_on)
            .label(["Up", "Right", "Down", "Left"][way as usize])
            .on_toggle_maybe(change)
            .size(14)
            .text_size(TEXT_SIZE)
            .into()
    });
    let looks = text("Looks").size(TEXT_SIZE).style(text::secondary);
    let ways = iced::widget::Row::from_iter(ways).spacing(10);
    Some(column![looks, ways].spacing(4).padding([0, 5]).into())
}

/// What each length of a dimension does, to choose from.
fn held_lengths<'a>(doc: &Document, id: ElementId) -> Option<Element<'a, Message>> {
    let lengths = doc.held_lengths(id);
    lengths.first()?;
    let globals = doc.global_parameters().into_iter();
    let globals = globals.filter(|g| doc.global_kind(*g) == Ok(DataType::Length));
    let mut ways = vec![
        Named(Hold::Free, "Free".to_string()),
        Named(Hold::Locked, "Locked".into()),
    ];
    let named = |g| doc.name(g).unwrap_or_default();
    for global in globals {
        // One that already says how long something is cannot drive anything.
        let is_told = doc.reported_by(global).is_some();
        let has_formula = matches!(doc.formula(global), Ok(Some(_)));
        if !is_told {
            ways.push(Named(Hold::By(global), named(global).into()));
        }
        if !has_formula {
            let says = format!("{} says this", named(global));
            ways.push(Named(Hold::Tells(global), says));
        }
    }
    let rows = lengths.into_iter().map(|length| {
        let current = ways.iter().find(|w| w.0 == length.hold).cloned();
        let shown = text(number(length.length.round(), " mm")).size(TEXT_SIZE);
        row![
            shown.width(FillPortion(5)),
            pick_list(ways.clone(), current, move |w| {
                Message::HoldLength(id, length.between, w.0)
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(FillPortion(6)),
        ]
        .spacing(6)
        .align_y(iced::Center)
        .into()
    });
    let heading = text("Lengths").size(TEXT_SIZE).style(text::secondary);
    let rows = iced::widget::Column::from_iter(rows).spacing(4);
    Some(column![heading, rows].spacing(4).padding([0, 5]).into())
}

/// What is said about a curve or a place, to choose from.
fn measured<'a>(doc: &Document, id: ElementId) -> Option<Element<'a, Message>> {
    let (ways, now) = match doc.draft(id)? {
        paramaxis_core::Draft::Radius { says, .. }
        | paramaxis_core::Draft::SideRadius { says, .. } => {
            let ways = CurveSays::ALL.map(|s| Named(Measured::Curve(s), s.name().into()));
            (ways.to_vec(), Measured::Curve(*says))
        }
        paramaxis_core::Draft::Spot { says, .. } => {
            let ways = SpotSays::ALL.map(|s| Named(Measured::Spot(s), s.name().into()));
            (ways.to_vec(), Measured::Spot(*says))
        }
        paramaxis_core::Draft::SideSpot { says, .. } => {
            let ways = SpotSays::UPRIGHT.map(|s| Named(Measured::Spot(s), s.name().into()));
            (ways.to_vec(), Measured::Spot(*says))
        }
        paramaxis_core::Draft::North { is_true, .. } => {
            let ways = [(false, "North as drawn"), (true, "True north")];
            let ways = ways.map(|(to, name)| Named(Measured::North(to), name.into()));
            (ways.to_vec(), Measured::North(*is_true))
        }
        _ => return None,
    };
    let current = ways.iter().find(|w| w.0 == now).cloned();
    let list = pick_list(ways, current, move |w| Message::Measured(id, w.0))
        .text_size(TEXT_SIZE)
        .padding([2, 6])
        .width(FillPortion(6));
    let label = text("Shows").size(TEXT_SIZE).width(FillPortion(5));
    let line = row![label, list].spacing(6).align_y(iced::Center);
    Some(line.padding([0, 5]).into())
}

/// What a legend shows, with the ways to change that one under another.
fn symbol_shown<'a>(doc: &Document, id: ElementId) -> Option<Element<'a, Message>> {
    let Some(paramaxis_core::Draft::Symbol(now)) = doc.draft(id) else {
        return None;
    };
    let shown = symbol_fields(doc, (now.kind, now.view, now.length));
    let shown = iced::widget::Column::from_iter(shown)
        .spacing(4)
        .padding([0, 5]);
    Some(Element::from(shown).map(move |to| Message::Symbol(id, to)))
}

/// A length to choose from a list.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Long(f64);

impl fmt::Display for Long {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&number(self.0, " mm"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen(SymbolView);

impl fmt::Display for Seen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

/// Lists of what a legend can show, which way to look at it, and how much of it.
pub fn symbol_fields<'a>(
    doc: &Document,
    now: (ElementId, SymbolView, f64),
) -> Vec<Element<'a, (ElementId, SymbolView, f64)>> {
    let name = |id| doc.name(id).unwrap_or_default();
    let choice = |id| Choice {
        id: Some(id),
        name: match doc.family_of(id) {
            Ok(family) => format!("{} : {}", name(family), name(id)),
            Err(_) => name(id).into(),
        },
    };
    let types: Vec<_> = doc.legend_types().into_iter().map(choice).collect();
    let types = pick_list(types, Some(choice(now.0)), move |c: Choice| {
        (c.id.unwrap_or(now.0), now.1, now.2)
    });
    let views = SymbolView::ALL.map(Seen);
    let views = pick_list(views, Some(Seen(now.1)), move |v| (now.0, v.0, now.2));
    let mut lengths = vec![500.0, 1000.0, 1500.0, 2000.0, 3000.0];
    if !lengths.contains(&now.2) {
        lengths.push(now.2);
    }
    let lengths: Vec<_> = lengths.into_iter().map(Long).collect();
    let lengths = pick_list(lengths, Some(Long(now.2)), move |l| (now.0, now.1, l.0));
    vec![
        types.text_size(TEXT_SIZE).padding([3, 8]).into(),
        views.text_size(TEXT_SIZE).padding([3, 8]).into(),
        lengths.text_size(TEXT_SIZE).padding([3, 8]).into(),
    ]
}

fn small_button<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([3, 8])
        .style(button::subtle)
        .on_press(message)
        .into()
}

/// Those of each heading together, whoever's they are, with the headings in
/// the order that they first come in.
pub fn by_group(common: &[Parameter]) -> Vec<&Parameter> {
    let mut groups: Vec<ParameterGroup> = vec![];
    for p in common {
        if !groups.contains(&p.group) {
            groups.push(p.group);
        }
    }
    let all = groups.into_iter();
    all.flat_map(|g| common.iter().filter(move |p| p.group == g))
        .collect()
}

fn parameter_rows<'a>(
    mut rows: Rows<'a, Message>,
    doc: &'a Document,
    common: &[Parameter],
    drafts: &Drafts,
    folded: &BTreeSet<ParameterGroup>,
) -> Rows<'a, Message> {
    let mut group = None;
    for parameter in by_group(common) {
        let open = !folded.contains(&parameter.group);
        if group != Some(parameter.group) {
            group = Some(parameter.group);
            rows = rows.push(group_heading(parameter.group, open));
        }
        if !open {
            continue;
        }
        let name = text(parameter.name.clone()).size(TEXT_SIZE);
        let name: Element<'a, Message> = match doc.about_parameter(parameter.id) {
            Some(about) => {
                let card = container(text(about).size(TEXT_SIZE))
                    .padding([5, 9])
                    .max_width(260)
                    .style(container::bordered_box);
                tooltip(name, card, tooltip::Position::Top)
                    .gap(4)
                    .delay(std::time::Duration::from_millis(450))
                    .into()
            }
            None => name.into(),
        };
        let line = row![
            container(name).width(FillPortion(5)),
            container(editor(doc, parameter, drafts)).width(FillPortion(6)),
        ]
        .spacing(6)
        .padding([0, 4])
        .align_y(iced::Center);
        rows = rows.push(container(line).center_y(24));
    }
    rows
}

/// A band across the palette that folds away what is under it.
fn group_heading<'a>(group: ParameterGroup, open: bool) -> Element<'a, Message> {
    let mark = if open { "▾" } else { "▸" };
    button(
        row![
            text(group.name()).size(TEXT_SIZE).width(Fill),
            text(mark).size(TEXT_SIZE),
        ]
        .align_y(iced::Center),
    )
    .padding([3, 6])
    .width(Fill)
    .style(|theme: &iced::Theme, status| {
        let mut style = crate::ribbon::flat(false)(theme, status);
        if status != button::Status::Hovered {
            let band = theme.extended_palette().background.weak.color;
            style.background = Some(band.into());
        }
        style
    })
    .on_press(Message::Fold(group))
    .into()
}

/// The one answer that all the elements give, if they agree.
fn shared<T: PartialEq + Copy>(mut ids: impl Iterator<Item = Option<T>>) -> Option<T> {
    let first = ids.next()??;
    ids.all(|id| id == Some(first)).then_some(first)
}

fn type_selector<'a>(doc: &'a Document, selected: &BTreeSet<ElementId>) -> Element<'a, Message> {
    let choice = |id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    };
    let family = shared(selected.iter().map(|id| doc.family_of(*id).ok()));
    let types: Vec<_> = family
        .map(|f| doc.types_of(f).into_iter().map(choice).collect())
        .unwrap_or_default();
    let current = shared(selected.iter().map(|id| doc.type_of(*id).ok())).map(choice);
    pick_list(types, current, |c| {
        Message::TypeChose(c.id.expect("types always have an id"))
    })
    .placeholder("Several types")
    .text_size(13)
    .width(Fill)
    .into()
}

fn editor<'a>(doc: &Document, p: &Parameter, drafts: &Drafts) -> Element<'a, Message> {
    let id = p.id;
    if p.read_only {
        return text(display(doc, p))
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into();
    }
    // There is only room to change one line here.
    if let Some(Value::Text(words)) = &p.value
        && let Some((first, _)) = words.split_once('\n')
    {
        return text(shortened(first))
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into();
    }
    match p.data_type {
        DataType::YesNo => {
            let on = matches!(p.value, Some(Value::YesNo(true)));
            let varies = p.value.is_none().then(|| text("varies").size(TEXT_SIZE));
            let toggle = checkbox(on)
                .size(14)
                .on_toggle(move |on| Message::Chose(id, Value::YesNo(on)));
            row![toggle].push(varies).spacing(6).into()
        }
        DataType::Choice => {
            let options = match id {
                ParameterId::BuiltIn(b) => doc.choices(b),
                ParameterId::User(_) => vec![],
            };
            let current = match &p.value {
                Some(Value::Choice(name)) => Some(name.clone()),
                _ => None,
            };
            pick_list(options, current, move |name| {
                Message::Chose(id, Value::Choice(name))
            })
            .placeholder("Varies")
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill)
            .into()
        }
        DataType::Element => {
            let options = elements_for(doc, id);
            let current = match &p.value {
                Some(Value::Element(current)) => options.iter().find(|o| o.id == *current).cloned(),
                _ => None,
            };
            pick_list(options, current, move |c| {
                Message::Chose(id, Value::Element(c.id))
            })
            .placeholder("Varies")
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill)
            .into()
        }
        DataType::Material => {
            let options = materials(doc);
            let current = match &p.value {
                Some(Value::Material(current)) => {
                    options.iter().find(|o| o.id == *current).cloned()
                }
                _ => None,
            };
            pick_list(options, current, move |c| {
                Message::Chose(id, Value::Material(c.id))
            })
            .placeholder("Varies")
            .text_size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill)
            .into()
        }
        _ => {
            let shown = drafts.get(&id).cloned().unwrap_or_else(|| display(doc, p));
            text_input("", &shown)
                .id(p.name.clone())
                .size(TEXT_SIZE)
                .padding([2, 6])
                .on_input(move |typed| Message::Typed(id, typed))
                .on_submit(Message::Submitted)
                .into()
        }
    }
}

/// Every scope box as a choice, after none.
pub fn scope_boxes(doc: &Document) -> Vec<Choice> {
    let mut boxes = vec![Choice {
        id: None,
        name: "(none)".into(),
    }];
    boxes.extend(doc.scope_boxes().into_iter().map(|(id, _)| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    }));
    boxes
}

/// The elements that a parameter can be.
pub fn elements_for(doc: &Document, id: ParameterId) -> Vec<Choice> {
    if id == BuiltIn::ScopeBox.into() {
        scope_boxes(doc)
    } else if id == BuiltIn::PhaseCreated.into() {
        phases(doc, false)
    } else if id == BuiltIn::System.into() {
        let systems = doc.systems().into_iter().map(|id| Choice {
            id: Some(id),
            name: doc.name(id).unwrap_or_default().into(),
        });
        systems.collect()
    } else if id == BuiltIn::PhaseDemolished.into() {
        phases(doc, true)
    } else if id == BuiltIn::LineStyle.into() {
        line_styles(doc)
    } else if id == BuiltIn::StairRailing.into() {
        let usual = Choice {
            id: None,
            name: "Usual".into(),
        };
        let family = doc.system_family(paramaxis_core::Category::Railings);
        let kinds = family.map(|f| doc.types_of(f)).unwrap_or_default();
        let kinds = kinds.into_iter().map(|id| Choice {
            id: Some(id),
            name: doc.name(id).unwrap_or_default().into(),
        });
        std::iter::once(usual).chain(kinds).collect()
    } else {
        levels(doc, id == BuiltIn::TopConstraint.into())
    }
}

/// Every material as a choice, after none in particular.
pub fn materials(doc: &Document) -> Vec<Choice> {
    let none = Choice {
        id: None,
        name: "As usual".into(),
    };
    let all = doc.materials().into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    std::iter::once(none).chain(all).collect()
}

/// Every level as a choice, optionally after "Unconnected".
pub fn levels(doc: &Document, or_unconnected: bool) -> Vec<Choice> {
    let unconnected = or_unconnected.then(|| Choice {
        id: None,
        name: "Unconnected".into(),
    });
    let levels = doc.levels().into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    unconnected.into_iter().chain(levels).collect()
}

/// Every line style as a choice, after the usual one.
pub fn line_styles(doc: &Document) -> Vec<Choice> {
    let usual = Choice {
        id: None,
        name: "Usual".into(),
    };
    let styles = doc.line_styles().into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    std::iter::once(usual).chain(styles).collect()
}

/// Every phase as a choice, optionally after "None".
fn phases(doc: &Document, or_none: bool) -> Vec<Choice> {
    let none = or_none.then(|| Choice {
        id: None,
        name: "None".into(),
    });
    let phases = doc.phases().into_iter().map(|id| Choice {
        id: Some(id),
        name: doc.name(id).unwrap_or_default().into(),
    });
    none.into_iter().chain(phases).collect()
}

/// A phase filter by its name.
#[derive(Debug, Clone, PartialEq)]
pub struct FilterChoice(pub PhaseFilter, String);

impl FilterChoice {
    pub fn of(doc: &Document, filter: PhaseFilter) -> Self {
        Self(filter, doc.phase_filter_name(filter).into())
    }
}

impl fmt::Display for FilterChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// Every phase filter, those of the project's own last.
pub fn phase_filters(doc: &Document) -> Vec<FilterChoice> {
    let all = doc.phase_filters().into_iter();
    all.map(|(filter, name)| FilterChoice(filter, name))
        .collect()
}

/// Enough places to be exact for real buildings, without trailing noise.
pub fn number(v: f64, unit: &str) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    format!("{rounded}{unit}")
}

fn display(doc: &Document, p: &Parameter) -> String {
    shown(doc, p.value.as_ref())
}

/// The first line of a long text, as much as there is room for.
fn shortened(line: &str) -> String {
    let start: String = line.chars().take(24).collect();
    format!("{} …", start.trim_end())
}

/// A value as text, with its unit.
pub fn shown(doc: &Document, value: Option<&Value>) -> String {
    value.map(|v| doc.in_words(v)).unwrap_or_default()
}

/// Reads what was typed. Lengths are in millimetres unless `m` is given.
pub fn parse(data_type: DataType, typed: &str) -> Option<Value> {
    let typed = typed.trim();
    let number = |text: &str| text.trim().parse::<f64>().ok();
    Some(match data_type {
        DataType::Text => Value::Text(typed.into()),
        DataType::Url => Value::Url(typed.into()),
        DataType::Integer => Value::Integer(typed.parse().ok()?),
        DataType::Number => Value::Number(number(typed)?),
        DataType::Currency => Value::Currency(number(typed)?),
        DataType::Length => Value::Length(if let Some(mm) = typed.strip_suffix("mm") {
            number(mm)?
        } else if let Some(m) = typed.strip_suffix('m') {
            number(m)? * 1000.0
        } else {
            number(typed)?
        }),
        DataType::Area => Value::Area(number(typed.trim_end_matches("m²"))? * 1e6),
        DataType::Volume => Value::Volume(number(typed.trim_end_matches("m³"))? * 1e9),
        DataType::Angle => Value::Angle(number(typed.trim_end_matches('°'))?.to_radians()),
        DataType::YesNo | DataType::Material | DataType::Element | DataType::Choice => {
            return None;
        }
    })
}
