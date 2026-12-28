//! The family editor: a family's types, parameters and parts beside a view of
//! it. Changes reach everything placed from the family at once.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use iced::widget::{
    Column, button, checkbox, column, container, pick_list, row, rule, scrollable, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{
    BuiltIn, Category, Color, ComponentShape, DataType, Design, DetailLevel, Document, ElementId,
    Error, FamilyAxis, FamilyPlane, NewParameter, ParameterId, ParameterScope, Point2, Result,
    Solid, SolidShape, Transaction, Value,
};
use paramaxis_view::{Camera, Scene};

use crate::family_plan::{self, Draws, Plan, Spot};
use crate::properties::{self, Choice};
use crate::viewport::{self, View};

/// A part drawn as the rest of its category, rather than as a subcategory.
const WHOLE: &str = "No subcategory";
const TEXT_SIZE: f32 = 12.0;

/// A field that is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    FamilyName,
    TypeName,
    /// A parameter's value in the type shown.
    Value(ParameterId),
    Formula(ElementId),
    NewName,
    PlaneName(usize),
    /// Where a reference plane is.
    PlaneAt(usize),
    PartName(usize),
    /// One of a part's formulas, in the order that it lists them.
    Part(usize, usize),
    /// A list of corners, all together. A blend has two: its bottom and top.
    /// A sweep has two as well: its path and its profile.
    Corners(usize, usize),
    /// An angle of a part, in degrees: that of a sweep's profile, or where a
    /// revolve starts (0) and ends (1).
    Angle(usize, usize),
    Visible(usize),
    /// What a part that is writing says.
    Says(usize),
}

/// One of the designs that a door or window can look like in plans.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look(pub Design);

impl std::fmt::Display for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PartKind {
    Box,
    Cylinder,
    Extrusion,
    Blend,
    Turned,
    Strip,
    Sweep,
    Revolve,
    Line,
    Arc,
    Words,
}

#[derive(Debug, Clone)]
pub enum Message {
    View(viewport::Message),
    Typed(Slot, String),
    Submitted,
    ShowType(Choice),
    NewType,
    DeleteType,
    YesNo(ElementId, bool),
    NewKind(Kind),
    Looks(Look),
    Material(ElementId, Option<ElementId>),
    /// Which parameter says what a part is made of, or none.
    OfMaterial(usize, String),
    PerInstance(bool),
    AddParameter,
    DeleteParameter(ElementId),
    AddPlane(FamilyAxis),
    RemovePlane(usize),
    AddPart(PartKind),
    CopyPart(usize),
    RemovePart(usize),
    Paint(usize, Paint),
    InPlan(usize, bool),
    /// The subcategory that a part is drawn as, or none.
    Subcategory(usize, String),
    WhenCut(usize, bool),
    InFront(usize, bool),
    InSide(usize, bool),
    Level(usize, DetailLevel, bool),
    /// Looks at it as a view with this much detail would.
    Show(DetailLevel),
    Void(usize, bool),
    /// Whether a sweep's profile is turned over.
    Flip(usize, bool),
    /// Starts drawing a part, or stops.
    Draw(Option<Draws>),
    /// Ends an outline or a strip.
    Finish,
    Plan(family_plan::Message),
    /// Saves the family as a file of its own.
    Save,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind(pub DataType);

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            DataType::Length => "Length",
            DataType::YesNo => "Yes/No",
            DataType::Number => "Number",
            DataType::Integer => "Whole number",
            DataType::Angle => "Angle",
            DataType::Material => "Material",
            _ => "Text",
        })
    }
}

const KINDS: [Kind; 7] = [
    Kind(DataType::Length),
    Kind(DataType::YesNo),
    Kind(DataType::Number),
    Kind(DataType::Integer),
    Kind(DataType::Angle),
    Kind(DataType::Text),
    Kind(DataType::Material),
];

/// What a part is of where no parameter says.
const COLOUR: &str = "Its colour";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Paint(&'static str, Color);

impl fmt::Display for Paint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

const fn paint(name: &'static str, r: u8, g: u8, b: u8) -> Paint {
    Paint(name, Color { r, g, b })
}

const PAINTS: [Paint; 12] = [
    paint("Black", 0, 0, 0),
    paint("Blank paper", 255, 255, 255),
    paint("Oak", 176, 137, 92),
    paint("Walnut", 120, 86, 58),
    paint("White", 244, 244, 242),
    paint("Stone", 205, 205, 200),
    paint("Steel", 150, 153, 158),
    paint("Slate", 92, 98, 110),
    paint("Blue", 96, 124, 160),
    paint("Green", 112, 146, 104),
    paint("Red", 172, 78, 66),
    paint("Glass", 160, 204, 228),
];

pub struct FamilyEditor {
    id: ElementId,
    type_id: Option<ElementId>,
    view: View,
    texts: BTreeMap<Slot, String>,
    kind: Kind,
    per_instance: bool,
    plan: Plan,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Shown(DetailLevel);

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

impl FamilyEditor {
    pub fn new(doc: &Document, id: ElementId) -> Self {
        let mut editor = Self {
            id,
            type_id: None,
            view: View {
                style: paramaxis_core::VisualStyle::Shaded,
                detail: DetailLevel::Fine,
                sun: None,
                sky: Arc::default(),
                pens: Arc::default(),
                locked: false,
                on_foot: false,
                skip: Arc::default(),
                drags: None,
                carried: None,
                sketch: None,
                plane_grid: None,
                // No other view has a number this large.
                key: 1 << 40 | id.number(),
                scene: Arc::default(),
                whole: Arc::default(),
                section_box: None,
                crop: None,
                square: 0.0,
                camera: Camera::fit(Default::default(), 1.0),
                selected: Arc::default(),
            },
            texts: BTreeMap::new(),
            kind: Kind(DataType::Length),
            per_instance: false,
            plan: Plan::default(),
        };
        editor.refresh(doc);
        let scene = &editor.view.scene;
        editor.view.camera = Camera::fit(scene.centre(), scene.radius());
        editor
    }

    pub fn refresh(&mut self, doc: &Document) {
        let types = doc.types_of(self.id);
        if !self.type_id.is_some_and(|t| types.contains(&t)) {
            self.type_id = types.first().copied();
        }
        let prisms = self.type_id.and_then(|t| doc.prisms(t, None, 200.0).ok());
        let shape = ComponentShape {
            id: self.id,
            category: doc.category(self.id).unwrap_or(Category::GenericModels),
            position: Point2::new(0.0, 0.0),
            prisms: prisms.unwrap_or_default(),
            symbol: vec![],
            strokes: vec![],
            lines: vec![],
            cloud: None,
        };
        let scene = Arc::new(Scene::of_components(&[shape]));
        self.view.show(scene, None);
        self.plan.refresh(doc, self.id, self.type_id);
    }

    /// What has been typed, as a change to make. `None` if nothing has.
    pub fn typed(&mut self) -> Option<impl FnOnce(&mut Transaction<'_>) -> Result<()> + use<>> {
        let texts = std::mem::take(&mut self.texts);
        let changes = texts.keys().any(|slot| *slot != Slot::NewName);
        if let Some(name) = texts.get(&Slot::NewName) {
            // This one is for the button beside it.
            self.texts.insert(Slot::NewName, name.clone());
        }
        let (family, type_id) = (self.id, self.type_id);
        changes.then_some(move |t: &mut Transaction<'_>| apply(t, family, type_id, texts))
    }

    /// Makes one change that a button asks for. Returns whether to look again
    /// at a different type.
    pub fn act(&mut self, t: &mut Transaction<'_>, message: &Message) -> Result<()> {
        let family = self.id;
        let mut solids = t.solids(family)?.to_vec();
        let on_paper = t.category(family) == Ok(Category::Symbols);
        match message {
            Message::NewType => {
                let names: Vec<_> = t.types_of(family).into_iter().collect();
                let taken = |n: &String| names.iter().any(|id| t.name(*id) == Ok(n.as_str()));
                let free = (1..).map(|n| format!("Type {n}")).find(|n| !taken(n));
                let name = free.expect("there is always another number");
                self.type_id = Some(match self.type_id {
                    Some(like) => t.duplicate_type(like, &name)?,
                    None => t.create_type(family, &name)?,
                });
                return Ok(());
            }
            Message::DeleteType => {
                if let Some(id) = self.type_id.take() {
                    t.delete(id)?;
                }
                return Ok(());
            }
            Message::Material(id, to) => {
                return set_value(t, self.type_id, *id, Value::Material(*to));
            }
            Message::YesNo(id, on) => return set_value(t, self.type_id, *id, Value::YesNo(*on)),
            Message::AddParameter => {
                let name = self.texts.remove(&Slot::NewName).unwrap_or_default();
                let scope = match self.per_instance {
                    true => ParameterScope::Instance,
                    false => ParameterScope::Type,
                };
                let start = match self.kind.0 {
                    DataType::Length => Value::Length(100.0),
                    DataType::YesNo => Value::YesNo(true),
                    DataType::Number => Value::Number(1.0),
                    DataType::Integer => Value::Integer(1),
                    DataType::Angle => Value::Angle(0.0),
                    DataType::Material => Value::Material(None),
                    _ => Value::Text(String::new()),
                };
                let def = NewParameter::new(name.trim(), self.kind.0, scope);
                return t.add_family_parameter(family, def, start).map(|_| ());
            }
            Message::Looks(look) => return t.set_design(family, look.0),
            Message::DeleteParameter(id) => return t.delete(*id).map(|_| ()),
            Message::AddPlane(axis) => {
                return t.add_family_plane(family, new_plane(t, family, *axis, "0"));
            }
            Message::RemovePlane(i) => return t.remove_family_plane(family, *i),
            Message::Plan(family_plan::Message::PlaneDragged(i, to)) => {
                let plane = t.family_planes(family)?.get(*i);
                let numbered = plane.is_some_and(|p| p.at.trim().parse::<f64>().is_ok());
                return match self.type_id {
                    Some(type_id) if !numbered => t.move_family_plane(family, type_id, *i, to.at),
                    _ => t.set_family_plane(family, *i, &to.formula),
                };
            }
            Message::AddPart(kind) => {
                solids.push(new_part(*kind, solids.len() + 1, on_paper));
            }
            Message::CopyPart(i) => {
                let mut copy = solids[*i].clone();
                copy.name.push_str(" copy");
                solids.insert(i + 1, copy);
            }
            Message::RemovePart(i) => drop(solids.remove(*i)),
            Message::Paint(i, paint) => solids[*i].color = paint.1,
            Message::OfMaterial(i, name) => solids[*i].material = name.clone(),
            Message::InPlan(i, on) => solids[*i].in_plan = *on,
            Message::Subcategory(i, name) => solids[*i].part = name.clone(),
            Message::WhenCut(i, on) => solids[*i].when_cut = *on,
            Message::InFront(i, on) => solids[*i].in_front = *on,
            Message::InSide(i, on) => solids[*i].in_side = *on,
            Message::Level(i, level, on) => {
                solids[*i].levels = solids[*i].levels.with(*level, *on);
            }
            Message::Void(i, on) => solids[*i].void = *on,
            Message::Flip(i, on) => {
                if let SolidShape::Sweep { flip, .. } = &mut solids[*i].shape {
                    *flip = *on;
                }
            }
            Message::Finish | Message::Plan(family_plan::Message::Clicked(_)) => {
                let has_height = t.category(family).is_ok_and(Category::is_hosted)
                    || family_plan::has_length(t, family, "Height");
                let top = match (has_height, on_paper) {
                    (true, _) => "Height",
                    (_, true) => "1",
                    _ => "500",
                };
                let corners = std::mem::take(&mut self.plan.corners);
                let drawn = self.plan.draws.take();
                if let (Some(Draws::Plane), [a, b]) = (drawn, &corners[..]) {
                    let axis = family_plan::runs(a.point(), b.point());
                    let [x, y] = a.formulas();
                    let at = if axis == FamilyAxis::X { x } else { y };
                    return t.add_family_plane(family, new_plane(t, family, axis, &at));
                }
                let Some(shape) = drawn.and_then(|d| drawn_shape(d, &corners, top)) else {
                    return Ok(());
                };
                let n = solids.len() + 1;
                let mut part = Solid {
                    shape,
                    ..new_part(PartKind::Box, n, on_paper)
                };
                if let SolidShape::Strip { width, .. } = &mut part.shape
                    && on_paper
                {
                    *width = "1".into();
                }
                if let SolidShape::Words { height, .. } = &mut part.shape
                    && on_paper
                {
                    *height = "2.5".into();
                }
                solids.push(part);
            }
            Message::Plan(family_plan::Message::Dragged(handle, to)) => {
                let (x, y) = handle.formulas;
                let gone = |to: &Spot| {
                    let at = to.point();
                    (at.x - handle.at.x).hypot(at.y - handle.at.y) > 0.01
                };
                let kept = handle.kept(to);
                if gone(to) && !gone(&kept) {
                    let names: Vec<_> = handle.tied.iter().flatten().map(String::as_str).collect();
                    return Err(Error::InvalidValue(format!(
                        "that corner is tied to {}: drag the plane, or type another place",
                        names.join(" and ")
                    )));
                }
                let to = &kept;
                let mut formulas = solids[handle.solid].shape.formulas_mut();
                let [to_x, to_y] = to.formulas();
                // Only what moved, so that the other stays as it was typed.
                if (to.x.at - handle.at.x).abs() > 0.01 {
                    *formulas[x] = to_x;
                }
                if (to.y.at - handle.at.y).abs() > 0.01 {
                    *formulas[y] = to_y;
                }
            }
            _ => return Ok(()),
        }
        t.set_solids(family, solids)
    }

    /// Handles what changes nothing in the document. Returns whether it did.
    pub fn look(&mut self, doc: &Document, message: &Message) -> bool {
        match message {
            Message::View(message) => {
                self.view.update(message.clone());
            }
            Message::Typed(slot, typed) => {
                self.texts.insert(*slot, typed.clone());
            }
            Message::ShowType(choice) => {
                self.type_id = choice.id;
                self.refresh(doc);
            }
            Message::NewKind(kind) => self.kind = *kind,
            Message::PerInstance(on) => self.per_instance = *on,
            Message::Draw(draws) => self.plan.start(*draws),
            Message::Show(detail) => self.view.detail = *detail,
            Message::Plan(family_plan::Message::ViewChanged(view)) => {
                self.plan.view = Some(*view);
            }
            Message::Plan(family_plan::Message::Pointer(spot)) => {
                self.plan.pointer = Some(spot.clone());
            }
            // Until it is complete, what is drawn is only here.
            Message::Plan(family_plan::Message::Clicked(spot)) => {
                return !self.plan.click(spot.clone());
            }
            Message::Finish => return !self.plan.can_finish(),
            _ => return false,
        }
        true
    }

    pub fn view<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let settings = container(scrollable(self.settings(doc)).height(Fill));
        // There is nothing to see of a symbol in 3D.
        let solid = (!self.is_symbol(doc))
            .then(|| container(self.view.view().map(Message::View)).height(FillPortion(4)));
        row![
            Column::new()
                .push(solid)
                .push(self.tools(doc))
                .push(container(self.plan.view().map(Message::Plan)).height(FillPortion(5)))
                .push(text(self.plan.prompt()).size(11).style(text::secondary))
                .width(FillPortion(5)),
            settings.width(FillPortion(5)),
        ]
        .into()
    }

    /// What can be drawn in the plan under the 3D view.
    fn tools(&self, doc: &Document) -> Element<'_, Message> {
        let drawing = self.plan.draws;
        let draw = |label, kind| {
            let active = drawing == Some(kind);
            let style = if active {
                button::primary
            } else {
                button::subtle
            };
            button(text(label).size(TEXT_SIZE))
                .padding([3, 8])
                .style(style)
                .on_press(Message::Draw((!active).then_some(kind)))
                .into()
        };
        let mut tools: Vec<Element<'_, Message>> = vec![
            text("Draw").size(TEXT_SIZE).into(),
            draw("Box", Draws::Box),
            draw("Cylinder", Draws::Cylinder),
            draw("Outline", Draws::Outline),
            draw("Strip", Draws::Strip),
            draw("Plane", Draws::Plane),
            draw("Line", Draws::Line),
            draw("Arc", Draws::Arc),
        ];
        if self.has_writing(doc) {
            tools.push(draw("Writing", Draws::Words));
        }
        let levels = DetailLevel::ALL.map(Shown);
        let shown = pick_list(levels, Some(Shown(self.view.detail)), |s| {
            Message::Show(s.0)
        });
        let shown = shown.text_size(TEXT_SIZE).padding([2, 6]);
        let shown = row![text("Detail").size(TEXT_SIZE), shown];
        if !self.is_symbol(doc) {
            tools.push(shown.spacing(4).align_y(Center).into());
        }
        if self.plan.can_finish() {
            tools.push(small_button("Finish", Message::Finish));
        }
        let tools = row(tools).spacing(4).align_y(Center).wrap();
        container(tools).padding(4).into()
    }

    fn is_symbol(&self, doc: &Document) -> bool {
        doc.category(self.id) == Ok(Category::Symbols)
    }

    /// Whether parts of it can be writing.
    fn has_writing(&self, doc: &Document) -> bool {
        doc.category(self.id).is_ok_and(Category::is_for_drawings)
    }

    fn input<'a>(&self, slot: Slot, id: String, current: &str) -> Element<'a, Message> {
        let shown = self.texts.get(&slot).map_or(current, |t| t);
        text_input("", shown)
            .id(id)
            .size(TEXT_SIZE)
            .padding([2, 6])
            .width(Fill)
            .on_input(move |typed| Message::Typed(slot, typed))
            .on_submit(Message::Submitted)
            .into()
    }

    fn settings<'a>(&'a self, doc: &'a Document) -> Column<'a, Message> {
        let name = |id| doc.name(id).unwrap_or_default();
        let category = doc.category(self.id).map_or("", |c| c.name());
        let heading = |title: &'a str| {
            let title = text(title).size(13).style(text::primary);
            column![title, rule::horizontal(1)].spacing(2)
        };
        let types = doc.types_of(self.id).into_iter().map(|id| Choice {
            id: Some(id),
            name: name(id).into(),
        });
        let types: Vec<_> = types.collect();
        let current = types.iter().find(|c| c.id == self.type_id).cloned();
        let type_name = self.type_id.map_or("", name);
        let mut rows = column![
            text(format!("{category} family"))
                .size(TEXT_SIZE)
                .style(text::secondary),
            row![
                self.input(Slot::FamilyName, "Family Name".into(), name(self.id)),
                small_button("Save as file…", Message::Save),
            ]
            .spacing(6)
            .align_y(Center),
            heading("Types"),
            row![
                pick_list(types, current, Message::ShowType)
                    .text_size(TEXT_SIZE)
                    .padding([2, 6])
                    .width(Fill),
                small_button("New", Message::NewType),
                small_button("Delete", Message::DeleteType),
            ]
            .spacing(4)
            .align_y(Center),
            self.input(Slot::TypeName, "Family Type Name".into(), type_name),
        ]
        .spacing(6)
        .padding(iced::Padding::new(10.0).right(20.0));

        rows = rows.push(heading("Parameters"));
        if doc.category(self.id).is_ok_and(Category::is_hosted) {
            let hint = "Parts can also use Width, Height and Wall Thickness.";
            rows = rows.push(text(hint).size(TEXT_SIZE).style(text::secondary));
            for size in [BuiltIn::Width, BuiltIn::Height] {
                if let Some(Value::Length(v)) = self
                    .type_id
                    .and_then(|t| doc.parameter(t, size).ok()?.value)
                {
                    let shown = properties::number(v, " mm");
                    let input = self.input(Slot::Value(size.into()), size.name().into(), &shown);
                    rows = rows.push(
                        row![
                            text(size.name()).size(TEXT_SIZE).width(FillPortion(3)),
                            input
                        ]
                        .spacing(4)
                        .align_y(Center),
                    );
                }
            }
        }
        for id in doc.family_parameters(self.id) {
            rows = rows.push(self.parameter(doc, id));
        }
        rows = rows.push(
            row![
                self.input(Slot::NewName, "New Parameter".into(), ""),
                pick_list(KINDS, Some(self.kind), Message::NewKind)
                    .text_size(TEXT_SIZE)
                    .padding([2, 6]),
                checkbox(self.per_instance)
                    .label("Each its own")
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle(Message::PerInstance),
                small_button("Add", Message::AddParameter),
            ]
            .spacing(6)
            .align_y(Center),
        );

        rows = rows.push(heading("Reference planes"));
        let planes = doc.family_planes(self.id).unwrap_or_default();
        for (i, plane) in planes.iter().enumerate() {
            let axis = match plane.axis {
                FamilyAxis::X => "X",
                FamilyAxis::Y => "Y",
                FamilyAxis::Z => "Height",
            };
            let (name, at) = (
                format!("Plane {} name", i + 1),
                format!("Plane {} at", i + 1),
            );
            rows = rows.push(
                row![
                    container(self.input(Slot::PlaneName(i), name, &plane.name))
                        .width(FillPortion(4)),
                    text(axis).size(TEXT_SIZE).width(FillPortion(2)),
                    text("=").size(TEXT_SIZE),
                    container(self.input(Slot::PlaneAt(i), at, &plane.at)).width(FillPortion(4)),
                    small_button("×", Message::RemovePlane(i)),
                ]
                .spacing(4)
                .align_y(Center),
            );
        }
        rows = rows.push(
            row![
                small_button("Add X plane", Message::AddPlane(FamilyAxis::X)),
                small_button("Add Y plane", Message::AddPlane(FamilyAxis::Y)),
                small_button("Add height plane", Message::AddPlane(FamilyAxis::Z)),
            ]
            .spacing(2),
        );

        if let Some(design) = doc.design_of(self.id) {
            let category = design.category();
            let looks = Design::ALL.into_iter().filter(|d| d.category() == category);
            let looks: Vec<_> = looks.map(Look).collect();
            rows = rows.push(heading("In plans"));
            rows = rows.push(match doc.has_own_symbol(self.id) {
                true => {
                    Element::from(text("The lines and arcs among the parts below.").size(TEXT_SIZE))
                }
                false => row![
                    text("Looks like").size(TEXT_SIZE).width(FillPortion(2)),
                    pick_list(looks, Some(Look(design)), Message::Looks)
                        .text_size(TEXT_SIZE)
                        .padding([2, 6])
                        .width(FillPortion(5)),
                ]
                .spacing(4)
                .align_y(Center)
                .into(),
            });
        }
        rows = rows.push(heading(match doc.category(self.id) {
            Ok(Category::Symbols) => "Parts, in millimetres on paper or formulas",
            _ => "Parts, in millimetres or formulas",
        }));
        let names = doc.material_parameters(self.id).into_iter();
        let names: Vec<String> = std::iter::once(COLOUR.into())
            .chain(names.map(|(_, name)| name))
            .collect();
        let parts = doc
            .category(self.id)
            .map(|c| doc.subcategories(c))
            .unwrap_or_default();
        let mut parts: Vec<String> = parts.into_iter().map(String::from).collect();
        parts.sort_by_key(|p| p.to_lowercase());
        parts.insert(0, WHOLE.into());
        for (i, solid) in doc.solids(self.id).unwrap_or_default().iter().enumerate() {
            let flat = self.has_writing(doc);
            rows = rows.push(self.part(i, solid, (&names, &parts), flat));
        }
        rows.push(
            row![
                small_button("Add box", Message::AddPart(PartKind::Box)),
                small_button("Add cylinder", Message::AddPart(PartKind::Cylinder)),
                small_button("Add extrusion", Message::AddPart(PartKind::Extrusion)),
                small_button("Add blend", Message::AddPart(PartKind::Blend)),
                small_button("Add turned", Message::AddPart(PartKind::Turned)),
                small_button("Add strip", Message::AddPart(PartKind::Strip)),
                small_button("Add sweep", Message::AddPart(PartKind::Sweep)),
                small_button("Add revolve", Message::AddPart(PartKind::Revolve)),
                small_button("Add plan line", Message::AddPart(PartKind::Line)),
                small_button("Add plan arc", Message::AddPart(PartKind::Arc)),
            ]
            .push(
                self.has_writing(doc)
                    .then(|| small_button("Add writing", Message::AddPart(PartKind::Words))),
            )
            .spacing(2)
            .wrap(),
        )
    }

    fn parameter<'a>(&self, doc: &'a Document, id: ElementId) -> Element<'a, Message> {
        let name = doc.name(id).unwrap_or_default();
        // One that each thing has its own of shows what it starts with.
        let value = self.type_id.and_then(|t| doc.parameter(t, id).ok());
        let value = value
            .and_then(|p| p.value)
            .or_else(|| doc.parameter_default(id));
        let formula = doc.formula(id).ok().flatten().unwrap_or("");
        let editor = match &value {
            Some(Value::YesNo(on)) if formula.is_empty() => checkbox(*on)
                .size(14)
                .on_toggle(move |on| Message::YesNo(id, on))
                .into(),
            Some(Value::Material(current)) if formula.is_empty() => {
                let options = properties::materials(doc);
                let current = options.iter().find(|o| o.id == *current).cloned();
                pick_list(options, current, move |c| Message::Material(id, c.id))
                    .text_size(TEXT_SIZE)
                    .padding([2, 6])
                    .width(Fill)
                    .into()
            }
            value if formula.is_empty() => {
                let shown = properties::shown(doc, value.as_ref());
                self.input(Slot::Value(id.into()), format!("{name} value"), &shown)
            }
            value => text(properties::shown(doc, value.as_ref()))
                .size(TEXT_SIZE)
                .style(text::secondary)
                .into(),
        };
        row![
            text(name).size(TEXT_SIZE).width(FillPortion(3)),
            container(editor).width(FillPortion(3)),
            text("=").size(TEXT_SIZE),
            container(self.input(Slot::Formula(id), format!("{name} formula"), formula))
                .width(FillPortion(4)),
            small_button("×", Message::DeleteParameter(id)),
        ]
        .spacing(4)
        .align_y(Center)
        .into()
    }

    fn part<'a>(
        &self,
        i: usize,
        solid: &'a Solid,
        (names, parts): (&[String], &[String]),
        is_flat: bool,
    ) -> Element<'a, Message> {
        let made = match solid.material.is_empty() {
            true => COLOUR.to_string(),
            false => solid.material.clone(),
        };
        let current = PAINTS.into_iter().find(|p| p.1 == solid.color);
        let field = |n: usize, label: &'a str| {
            let formulas = solid.shape.formulas();
            let current = formulas.get(n).map_or("", |f| f);
            row![
                text(label).size(TEXT_SIZE).width(FillPortion(2)),
                container(self.input(Slot::Part(i, n), format!("Part {} {label}", i + 1), current))
                    .width(FillPortion(5)),
            ]
            .spacing(4)
            .align_y(Center)
        };
        let list = |which: usize, label: &'a str, corners: &[[String; 2]]| {
            let id = match which {
                0 => format!("Part {} corners", i + 1),
                _ => format!("Part {} top corners", i + 1),
            };
            let written = write_corners(corners);
            column![
                text(label).size(TEXT_SIZE),
                self.input(Slot::Corners(i, which), id, &written),
            ]
            .spacing(4)
        };
        let shape = match &solid.shape {
            SolidShape::Line { path } => column![list(
                0,
                "A line that plans show: each point as x, y and then a semicolon",
                path
            )],
            SolidShape::Arc { .. } => column![
                text("An arc that plans show").size(TEXT_SIZE),
                row![field(0, "Centre X"), field(1, "Y")].spacing(8),
                row![field(2, "From X"), field(3, "Y")].spacing(8),
                row![field(4, "Towards X"), field(5, "Y")].spacing(8),
            ],
            SolidShape::Mesh(mesh) => column![
                text(format!(
                    "A shape from another program, with {} faces. It stays as it is.",
                    mesh.faces().len()
                ))
                .size(TEXT_SIZE)
            ],
            SolidShape::Words { says, .. } => column![
                text("Writing. {Letter} stands for the value of a parameter called Letter.")
                    .size(TEXT_SIZE),
                self.input(Slot::Says(i), format!("Part {} writing", i + 1), says),
                row![field(0, "X"), field(1, "Y"), field(2, "Height")].spacing(8),
            ],
            SolidShape::Box { .. } => column![
                row![field(0, "Left"), field(3, "Right")].spacing(8),
                row![field(1, "Front"), field(4, "Back")].spacing(8),
                row![field(2, "Bottom"), field(5, "Top")].spacing(8),
            ],
            SolidShape::Cylinder { .. } => column![
                row![field(0, "X"), field(1, "Y"), field(2, "Radius")].spacing(8),
                row![field(3, "Bottom"), field(4, "Top")].spacing(8),
            ],
            SolidShape::Extrusion { corners, .. } => {
                let n = corners.len() * 2;
                column![
                    list(0, "Corners, each as x, y and then a semicolon", corners),
                    row![field(n, "Bottom"), field(n + 1, "Top")].spacing(8),
                ]
            }
            SolidShape::Blend { corners, top, .. } => {
                let n = (corners.len() + top.len()) * 2;
                column![
                    list(
                        0,
                        "Corners at the bottom, each as x, y and then a semicolon",
                        corners
                    ),
                    list(1, "Corners at the top, as many and in the same order", top),
                    row![field(n, "Bottom"), field(n + 1, "Top")].spacing(8),
                ]
            }
            SolidShape::Turned { profile, .. } => column![
                row![field(0, "X"), field(1, "Y")].spacing(8),
                list(
                    0,
                    "Radius, height and then a semicolon, from the bottom up",
                    profile
                ),
            ],
            SolidShape::Sweep {
                path,
                profile,
                angle,
                flip,
                ..
            } => {
                let n = (path.len() + profile.len()) * 2;
                let degrees = |which: usize, label: &'a str, value: f64| {
                    row![
                        text(label).size(TEXT_SIZE).width(FillPortion(2)),
                        container(self.input(
                            Slot::Angle(i, which),
                            format!("Part {} {label}", i + 1),
                            &format!("{value}"),
                        ))
                        .width(FillPortion(5)),
                    ]
                    .spacing(4)
                    .align_y(Center)
                };
                column![
                    list(0, "Path in plan, each as x, y and then a semicolon", path),
                    list(
                        1,
                        "Profile, round its outline: across (to the left of the path) and up",
                        profile
                    ),
                    row![field(n, "Across"), field(n + 1, "Up")].spacing(8),
                    row![
                        degrees(0, "Turned", *angle),
                        checkbox(*flip)
                            .label("Flipped")
                            .size(14)
                            .text_size(TEXT_SIZE)
                            .on_toggle(move |on| Message::Flip(i, on)),
                    ]
                    .spacing(8)
                    .align_y(Center),
                ]
            }
            SolidShape::Revolve {
                profile,
                start,
                end,
                ..
            } => {
                let degrees = |which: usize, label: &'a str, value: f64| {
                    row![
                        text(label).size(TEXT_SIZE).width(FillPortion(2)),
                        container(self.input(
                            Slot::Angle(i, which),
                            format!("Part {} {label}", i + 1),
                            &format!("{value}"),
                        ))
                        .width(FillPortion(5)),
                    ]
                    .spacing(4)
                    .align_y(Center)
                };
                column![
                    row![field(0, "Axis X"), field(1, "Y")].spacing(8),
                    list(
                        0,
                        "Profile, round its outline: radius and height. Keep it off the axis for a hollow.",
                        profile
                    ),
                    row![degrees(0, "From °", *start), degrees(1, "To °", *end)].spacing(8),
                ]
            }
            SolidShape::Strip { path, .. } => {
                let n = path.len() * 2;
                column![
                    list(0, "Path, each as x, y and then a semicolon", path),
                    row![
                        field(n, "Width"),
                        field(n + 1, "Bottom"),
                        field(n + 2, "Top")
                    ]
                    .spacing(8),
                ]
            }
        };
        let levels = DetailLevel::ALL.map(|level| {
            checkbox(solid.levels.has(level))
                .label(level.name())
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| Message::Level(i, level, on))
                .into()
        });
        let view = |label: &'static str, on: bool, message: fn(usize, bool) -> Message| {
            checkbox(on)
                .label(label)
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| message(i, on))
        };
        let is_line = solid.shape.is_line();
        let views = row![
            text("Shows in").size(TEXT_SIZE),
            view("Plans", solid.in_plan, Message::InPlan),
        ]
        // Shown in all of them, it is in those that cut it as well.
        .push((!solid.in_plan).then(|| view("If cut", solid.when_cut, Message::WhenCut)))
        .push(view("Front", solid.in_front, Message::InFront))
        .push(view("Sides", solid.in_side, Message::InSide))
        .push((parts.len() > 1).then(|| {
            let shown = match solid.part.is_empty() {
                true => WHOLE.to_string(),
                false => solid.part.clone(),
            };
            pick_list(parts.to_vec(), Some(shown), move |name| {
                let name = if name == WHOLE { String::new() } else { name };
                Message::Subcategory(i, name)
            })
            .text_size(TEXT_SIZE)
            .padding([2, 6])
        }))
        .spacing(8)
        .align_y(Center)
        .wrap();
        let contents = column![
            row![self.input(
                Slot::PartName(i),
                format!("Part {} name", i + 1),
                &solid.name
            ),]
            .push((!is_line).then(|| {
                pick_list(PAINTS, current, move |p| Message::Paint(i, p))
                    .placeholder("Colour")
                    .text_size(TEXT_SIZE)
                    .padding([2, 6])
            }))
            .push((names.len() > 1 && !is_line).then(|| {
                pick_list(names.to_vec(), Some(made), move |name| {
                    let name = if name == COLOUR { String::new() } else { name };
                    Message::OfMaterial(i, name)
                })
                .text_size(TEXT_SIZE)
                .padding([2, 6])
            }))
            .push(row![
                small_button("Copy", Message::CopyPart(i)),
                small_button("×", Message::RemovePart(i)),
            ])
            .spacing(6)
            .align_y(Center),
            shape.spacing(4),
            row![
                text("Only if").size(TEXT_SIZE).width(FillPortion(2)),
                container(self.input(
                    Slot::Visible(i),
                    format!("Part {} condition", i + 1),
                    &solid.visible
                ))
                .width(FillPortion(8)),
            ]
            .push((!is_line).then(|| {
                checkbox(solid.void)
                    .label("Void")
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle(move |on| Message::Void(i, on))
            }))
            .spacing(4)
            .align_y(Center),
        ]
        // A void is wherever the parts that it cuts are.
        .push((!solid.void && !is_line).then_some(views))
        // Nor do drawings leave any out for their detail.
        .push((!is_flat).then(|| {
            row![text("Shows at").size(TEXT_SIZE), row(levels).spacing(12)]
                .spacing(12)
                .align_y(Center)
        }))
        .spacing(4);
        container(contents)
            .padding(8)
            .width(Fill)
            .style(container::bordered_box)
            .into()
    }
}

fn small_button<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([3, 8])
        .style(button::subtle)
        .on_press(message)
        .into()
}

fn write_corners(corners: &[[String; 2]]) -> String {
    let corners: Vec<_> = corners.iter().map(|[x, y]| format!("{x}, {y}")).collect();
    corners.join("; ")
}

fn read_corners(typed: &str) -> Option<Vec<[String; 2]>> {
    let corners = typed.split(';').filter(|c| !c.trim().is_empty());
    let corners = corners.map(|corner| {
        let (x, y) = corner.split_once(',')?;
        Some([x.trim().to_string(), y.trim().to_string()])
    });
    corners.collect()
}

/// What has been drawn, as high as `top`.
fn drawn_shape(draws: Draws, corners: &[Spot], top: &str) -> Option<SolidShape> {
    let (from, to) = ("0".to_string(), top.to_string());
    let all = || corners.iter().map(Spot::formulas).collect::<Vec<_>>();
    Some(match (draws, corners) {
        (Draws::Box, [a, b]) => {
            let ([ax, ay], [bx, by]) = (a.formulas(), b.formulas());
            SolidShape::Box {
                from: [ax, ay, from],
                to: [bx, by, to],
            }
        }
        (Draws::Cylinder, [centre, edge]) => SolidShape::Cylinder {
            centre: centre.formulas(),
            radius: family_plan::radius(centre, edge),
            from,
            to,
        },
        (Draws::Outline, [_, _, _, ..]) => SolidShape::Extrusion {
            corners: all(),
            from,
            to,
        },
        (Draws::Line, [_, _, ..]) => SolidShape::Line { path: all() },
        (Draws::Arc, [centre, a, b]) => SolidShape::Arc {
            centre: centre.formulas(),
            from: a.formulas(),
            to: b.formulas(),
        },
        (Draws::Words, [at]) => SolidShape::Words {
            at: at.formulas(),
            height: "50".into(),
            says: "Text".into(),
        },
        (Draws::Strip, [_, _, ..]) => SolidShape::Strip {
            path: all(),
            width: "50".into(),
            from,
            to,
        },
        _ => return None,
    })
}

/// A plane with a name that nothing else has.
fn new_plane(t: &Transaction<'_>, family: ElementId, axis: FamilyAxis, at: &str) -> FamilyPlane {
    let planes = t.family_planes(family).unwrap_or_default().iter();
    let mut taken: Vec<&str> = planes.map(|p| p.name.as_str()).collect();
    let own = t.family_parameters(family).into_iter();
    taken.extend(own.filter_map(|id| t.name(id).ok()));
    let free = (1..).map(|n| format!("Plane {n}"));
    let name = free.into_iter().find(|n| !taken.contains(&n.as_str()));
    FamilyPlane {
        name: name.expect("there is always another number"),
        axis,
        at: at.into(),
    }
}

/// A part to start from, which is much smaller if it is for paper.
fn new_part(kind: PartKind, n: usize, on_paper: bool) -> Solid {
    let s = |v: &str| v.to_string();
    let (from, to) = (s("0"), s("500"));
    let list = |points: &[[&str; 2]]| points.iter().map(|c| c.map(String::from)).collect();
    let mut shape = match kind {
        PartKind::Blend => SolidShape::Blend {
            corners: list(&[
                ["-250", "-250"],
                ["250", "-250"],
                ["250", "250"],
                ["-250", "250"],
            ]),
            top: list(&[
                ["-150", "-150"],
                ["150", "-150"],
                ["150", "150"],
                ["-150", "150"],
            ]),
            from,
            to,
        },
        PartKind::Line => SolidShape::Line {
            path: list(&[["-250", "0"], ["250", "0"]]),
        },
        PartKind::Arc => SolidShape::Arc {
            centre: [s("0"), s("0")],
            from: [s("0"), s("500")],
            to: [s("500"), s("0")],
        },
        PartKind::Words => SolidShape::Words {
            at: [s("0"), s("0")],
            height: s("125"),
            says: s("Text"),
        },
        PartKind::Turned => SolidShape::Turned {
            centre: [s("0"), s("0")],
            profile: list(&[["200", "0"], ["60", "80"], ["60", "400"], ["250", "500"]]),
        },
        PartKind::Sweep => SolidShape::Sweep {
            path: list(&[["-250", "-250"], ["250", "-250"], ["250", "250"]]),
            // A moulding: a flat back, a step and a slope.
            profile: list(&[
                ["0", "0"],
                ["60", "0"],
                ["60", "20"],
                ["30", "50"],
                ["0", "50"],
            ]),
            offset: [s("0"), s("0")],
            angle: 0.0,
            flip: false,
        },
        // A bowl, hollow above its base.
        PartKind::Revolve => SolidShape::Revolve {
            centre: [s("0"), s("0")],
            profile: list(&[
                ["0", "0"],
                ["250", "0"],
                ["250", "300"],
                ["220", "300"],
                ["220", "30"],
                ["0", "30"],
            ]),
            start: 0.0,
            end: 360.0,
        },
        PartKind::Strip => SolidShape::Strip {
            path: list(&[["-250", "-250"], ["250", "-250"], ["250", "250"]]),
            width: s("50"),
            from,
            to,
        },
        PartKind::Box => SolidShape::Box {
            from: ["-250", "-250", "0"].map(String::from),
            to: ["250", "250", "500"].map(String::from),
        },
        PartKind::Cylinder => SolidShape::Cylinder {
            centre: [s("0"), s("0")],
            radius: s("250"),
            from,
            to,
        },
        PartKind::Extrusion => SolidShape::Extrusion {
            corners: [["-250", "-250"], ["250", "-250"], ["0", "250"]]
                .map(|c| c.map(String::from))
                .to_vec(),
            from,
            to,
        },
    };
    if on_paper {
        for formula in shape.formulas_mut() {
            if let Ok(size) = formula.parse::<f64>() {
                *formula = format!("{}", size / 50.0);
            }
        }
    }
    Solid {
        name: format!("Part {n}"),
        shape,
        color: PAINTS[2].1,
        material: String::new(),
        visible: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    }
}

/// Sets a type's value, or what things that have their own start with.
fn set_value(
    t: &mut Transaction<'_>,
    type_id: Option<ElementId>,
    id: ElementId,
    value: Value,
) -> Result<()> {
    if t.parameter_scope(id)? == ParameterScope::Instance {
        return t.set_parameter_default(id, value);
    }
    match type_id {
        Some(type_id) => t.set_parameter(type_id, id, value),
        None => t.set_parameter_default(id, value),
    }
}

fn apply(
    t: &mut Transaction<'_>,
    family: ElementId,
    type_id: Option<ElementId>,
    texts: BTreeMap<Slot, String>,
) -> Result<()> {
    let invalid = |typed: &str, what: &str| {
        Err(paramaxis_core::Error::InvalidValue(format!(
            "{typed:?} is not {what}"
        )))
    };
    // These can rewrite the formulas of parts, so go before them.
    for (slot, typed) in &texts {
        match *slot {
            Slot::PlaneName(i) => t.rename_family_plane(family, i, typed.trim())?,
            Slot::PlaneAt(i) => t.set_family_plane(family, i, typed.trim())?,
            _ => {}
        }
    }
    let mut solids = t.solids(family)?.to_vec();
    for (slot, typed) in &texts {
        let typed = typed.trim();
        match *slot {
            Slot::NewName | Slot::PlaneName(_) | Slot::PlaneAt(_) => {}
            Slot::FamilyName => t.rename(family, typed)?,
            Slot::TypeName => {
                if let Some(id) = type_id {
                    t.rename(id, typed)?;
                }
            }
            Slot::Value(parameter) => {
                let kind = match parameter {
                    ParameterId::BuiltIn(b) => b.data_type(),
                    ParameterId::User(id) => t.parameter_type(id)?,
                };
                let Some(value) = properties::parse(kind, typed) else {
                    return invalid(typed, "a value for that");
                };
                match (parameter, type_id) {
                    (ParameterId::User(id), _) => set_value(t, type_id, id, value)?,
                    (built_in, Some(type_id)) => t.set_parameter(type_id, built_in, value)?,
                    _ => {}
                }
            }
            Slot::Formula(id) => t.set_formula(id, (!typed.is_empty()).then_some(typed))?,
            Slot::PartName(i) => solids[i].name = typed.into(),
            Slot::Visible(i) => solids[i].visible = typed.into(),
            Slot::Says(i) => {
                if let SolidShape::Words { says, .. } = &mut solids[i].shape {
                    *says = typed.into();
                }
            }
            Slot::Part(i, n) => {
                if let Some(formula) = solids[i].shape.formulas_mut().into_iter().nth(n) {
                    *formula = typed.into();
                }
            }
            Slot::Angle(i, which) => {
                let Some(degrees) = typed.parse::<f64>().ok().filter(|d| d.is_finite()) else {
                    return invalid(typed, "an angle in degrees");
                };
                match (&mut solids[i].shape, which) {
                    (SolidShape::Sweep { angle, .. }, _)
                    | (SolidShape::Revolve { start: angle, .. }, 0)
                    | (SolidShape::Revolve { end: angle, .. }, _) => *angle = degrees,
                    _ => {}
                }
            }
            Slot::Corners(i, which) => {
                let Some(new) = read_corners(typed) else {
                    return invalid(typed, "a list of corners");
                };
                match (&mut solids[i].shape, which) {
                    (SolidShape::Extrusion { corners, .. }, _)
                    | (SolidShape::Blend { corners, .. }, 0)
                    | (SolidShape::Blend { top: corners, .. }, _)
                    | (
                        SolidShape::Turned {
                            profile: corners, ..
                        },
                        _,
                    )
                    | (SolidShape::Line { path: corners }, _)
                    | (SolidShape::Strip { path: corners, .. }, _)
                    | (SolidShape::Sweep { path: corners, .. }, 0)
                    | (
                        SolidShape::Sweep {
                            profile: corners, ..
                        },
                        _,
                    )
                    | (
                        SolidShape::Revolve {
                            profile: corners, ..
                        },
                        _,
                    ) => *corners = new,
                    (
                        SolidShape::Box { .. }
                        | SolidShape::Cylinder { .. }
                        | SolidShape::Arc { .. }
                        | SolidShape::Words { .. }
                        | SolidShape::Mesh(_),
                        _,
                    ) => {}
                }
            }
        }
    }
    t.set_solids(family, solids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_written_and_read() {
        let corners = read_corners("0, 0; Width, 0 ;Width/2,-Depth;").unwrap();
        assert_eq!(corners[2], ["Width/2", "-Depth"].map(String::from));
        assert_eq!(write_corners(&corners), "0, 0; Width, 0; Width/2, -Depth");
        assert_eq!(read_corners("0 0"), None);
    }
}
