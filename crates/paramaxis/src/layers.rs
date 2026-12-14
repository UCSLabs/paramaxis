//! The dialog for what a wall, floor, roof or ceiling type is made of.

use iced::widget::{
    checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Color, Element, Fill, FillPortion};
use paramaxis_core::{
    Category, DataType, Document, ElementId, Error, Layer, LayerFunction, Result, Value,
    WallStructure, Wrapping,
};

use crate::dialog::{self, action};
use crate::properties::{Choice, number, parse};

const TEXT_SIZE: f32 = 12.0;

/// A layer as typed, or one of the two edges of the core.
#[derive(Debug, Clone, PartialEq)]
enum Item {
    Layer {
        function: LayerFunction,
        material: Option<ElementId>,
        thickness: String,
        wraps: Option<bool>,
    },
    Core,
}

/// The dialog while it is open.
#[derive(Debug, Clone)]
pub struct Layers {
    pub type_id: ElementId,
    /// Where they turn the corner, which is set in Properties.
    wrapping: Wrapping,
    /// From the exterior or the top.
    items: Vec<Item>,
    pub material: String,
    /// Why it could not be applied.
    pub problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Function(usize, LayerFunction),
    Material(usize, Option<ElementId>),
    Thickness(usize, String),
    Wraps(usize, bool),
    /// Adds a layer after one, or before them all.
    Insert(Option<usize>),
    Remove(usize),
    /// Swaps one with the next.
    Swap(usize),
    MaterialTyped(String),
    AddMaterial,
    Ok,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Function(LayerFunction);

impl std::fmt::Display for Function {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

impl Layers {
    /// `None` for types without layers, or whose layers are not what is built.
    pub fn new(doc: &Document, type_id: ElementId) -> Option<Self> {
        if !has_layers(doc, type_id) {
            return None;
        }
        let structure = doc.structure(type_id).ok()?;
        let items = |layers: &[Layer]| {
            let layer = |l: &Layer| Item::Layer {
                function: l.function,
                material: l.material,
                thickness: number(l.thickness, " mm"),
                wraps: l.wraps,
            };
            layers.iter().map(layer).collect::<Vec<_>>()
        };
        let mut all = items(structure.exterior());
        all.push(Item::Core);
        all.extend(items(structure.core()));
        all.push(Item::Core);
        all.extend(items(structure.interior()));
        Some(Self {
            type_id,
            wrapping: structure.wrapping(),
            items: all,
            material: String::new(),
            problem: None,
        })
    }

    pub fn update(&mut self, message: Message) {
        self.problem = None;
        match message {
            Message::Help => {}
            Message::Function(i, to) => {
                if let Some(Item::Layer {
                    function,
                    thickness,
                    ..
                }) = self.items.get_mut(i)
                {
                    *function = to;
                    if to == LayerFunction::Membrane {
                        *thickness = number(0.0, " mm");
                    }
                }
            }
            Message::Material(i, to) => {
                if let Some(Item::Layer { material, .. }) = self.items.get_mut(i) {
                    *material = to;
                }
            }
            Message::Thickness(i, typed) => {
                if let Some(Item::Layer { thickness, .. }) = self.items.get_mut(i) {
                    *thickness = typed;
                }
            }
            Message::Wraps(i, on) => {
                if let Some(Item::Layer { wraps, .. }) = self.items.get_mut(i) {
                    *wraps = Some(on);
                }
            }
            Message::Insert(after) => {
                let layer = Item::Layer {
                    function: LayerFunction::Finish,
                    material: None,
                    thickness: number(10.0, " mm"),
                    wraps: None,
                };
                let at = after.map_or(0, |i| i + 1).min(self.items.len());
                self.items.insert(at, layer);
            }
            Message::Remove(i) => {
                if matches!(self.items.get(i), Some(Item::Layer { .. })) {
                    self.items.remove(i);
                }
            }
            Message::Swap(i) => {
                if i + 1 < self.items.len() {
                    self.items.swap(i, i + 1);
                }
            }
            Message::MaterialTyped(typed) => self.material = typed,
            Message::AddMaterial | Message::Ok | Message::Close => {}
        }
    }

    /// The layers as they are typed.
    pub fn structure(&self) -> Result<WallStructure> {
        let mut parts = [vec![], vec![], vec![]];
        let mut part = 0;
        for item in &self.items {
            match item {
                Item::Core => part += 1,
                Item::Layer {
                    function,
                    material,
                    thickness,
                    wraps,
                } => {
                    let Some(Value::Length(v)) = parse(DataType::Length, thickness) else {
                        let why = format!("\"{thickness}\" is not a thickness");
                        return Err(Error::InvalidValue(why));
                    };
                    let layer = Layer {
                        material: *material,
                        wraps: *wraps,
                        ..Layer::new(*function, v)
                    };
                    parts[part.min(2)].push(layer);
                }
            }
        }
        let [exterior, core, interior] = parts;
        Ok(WallStructure::new(exterior, core, interior)?.with_wrapping(self.wrapping))
    }

    pub fn view<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let is_wall = doc.category(self.type_id) == Ok(Category::Walls);
        let [first, last] = match is_wall {
            true => ["EXTERIOR", "INTERIOR"],
            false => ["TOP", "BOTTOM"],
        };
        let faint = |label| text(label).size(11).style(text::secondary);
        let mut materials = vec![Choice {
            id: None,
            name: "(none)".into(),
        }];
        materials.extend(doc.materials().into_iter().map(|id| Choice {
            id: Some(id),
            name: doc.name(id).unwrap_or_default().into(),
        }));
        let count = self.items.len();
        let rows = self.items.iter().enumerate().map(|(i, item)| {
            let up = action("Up", i.checked_sub(1).map(Message::Swap));
            let down = action("Down", (i + 1 < count).then_some(Message::Swap(i)));
            let Item::Layer {
                function,
                material,
                thickness,
                wraps,
            } = item
            else {
                return row![
                    faint("Core boundary"),
                    container(rule::horizontal(1)).width(Fill),
                    up,
                    down,
                    action("Insert after", Some(Message::Insert(Some(i)))),
                    space().width(63),
                ]
                .spacing(6)
                .align_y(Center)
                .into();
            };
            let functions = LayerFunction::ALL.map(Function);
            let functions = pick_list(functions, Some(Function(*function)), move |f| {
                Message::Function(i, f.0)
            });
            let current = materials.iter().find(|m| m.id == *material).cloned();
            let material = pick_list(materials.clone(), current, move |m| {
                Message::Material(i, m.id)
            });
            // Only what is outside the core goes round it.
            let before = self.items[..i].iter().filter(|i| **i == Item::Core);
            let turns: Element<'_, Message> = match is_wall && before.count() != 1 {
                true => {
                    let layer = Layer {
                        wraps: *wraps,
                        ..Layer::new(*function, 1.0)
                    };
                    checkbox(layer.wraps())
                        .label("Wraps")
                        .size(14)
                        .text_size(TEXT_SIZE)
                        .on_toggle(move |on| Message::Wraps(i, on))
                        .width(66)
                        .into()
                }
                false if is_wall => space().width(66).into(),
                false => space().into(),
            };
            row![
                functions
                    .text_size(TEXT_SIZE)
                    .padding([3, 6])
                    .width(FillPortion(3)),
                material
                    .text_size(TEXT_SIZE)
                    .padding([3, 6])
                    .width(FillPortion(4)),
                text_input("Thickness", thickness)
                    .id(format!("thickness {i}"))
                    .size(TEXT_SIZE)
                    .padding([3, 6])
                    .width(FillPortion(2))
                    .on_input(move |typed| Message::Thickness(i, typed))
                    .on_submit(Message::Ok),
                turns,
                up,
                down,
                action("Insert after", Some(Message::Insert(Some(i)))),
                action("Remove", Some(Message::Remove(i))),
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        });
        let wraps = self.wrapping != Wrapping::default();
        let hint = (is_wall && !wraps).then(|| {
            faint("Nothing wraps yet. Choose where under Wrapping at Openings and at Ends, in Edit type.")
        });
        let said = match (&self.problem, self.structure()) {
            (Some(problem), _) => text(problem.clone()).style(text::danger),
            (None, Err(problem)) => text(problem.to_string()).style(text::danger),
            (None, Ok(s)) => text(format!("{} thick in all", number(s.width(), " mm"))),
        };
        let used = doc.instances_of(self.type_id).len();
        let name = doc.name(self.type_id).unwrap_or_default();
        let contents = column![
            dialog::title(
                format!("Layers of {name}"),
                Some(Message::Close),
                Some(Message::Help)
            ),
            text(format!("Everything of this type changes: {used} so far.")).size(TEXT_SIZE),
            self.preview(),
            row![
                faint(first),
                space().width(Fill),
                action("Insert first", Some(Message::Insert(None))),
            ]
            .align_y(Center),
            scrollable(column(rows).spacing(6).padding([0, 14])).height(Fill),
            faint(last),
            hint,
            row![
                text_input("New material", &self.material)
                    .id("new material")
                    .size(TEXT_SIZE)
                    .padding([3, 6])
                    .width(200)
                    .on_input(Message::MaterialTyped)
                    .on_submit(Message::AddMaterial),
                action(
                    "Add material",
                    (!self.material.trim().is_empty()).then_some(Message::AddMaterial)
                ),
            ]
            .spacing(6),
            row![
                said.size(TEXT_SIZE).width(Fill),
                dialog::cancel("Cancel", Message::Close),
                dialog::main("OK", self.structure().is_ok().then_some(Message::Ok)),
            ]
            .spacing(6)
            .align_y(Center),
        ]
        .spacing(10);
        dialog::show(contents, 780.0, 540.0)
    }

    /// Every layer side by side, as thick as it is beside the others.
    fn preview(&self) -> Element<'_, Message> {
        let Ok(structure) = self.structure() else {
            return space().height(40).into();
        };
        let (outer, core) = (structure.exterior(), structure.core());
        let layers = outer.iter().chain(core).chain(structure.interior());
        let strips = layers.map(|l| {
            let share = (l.thickness / structure.width() * 1000.0).round() as u16;
            let color = match l.function {
                LayerFunction::Structure => Color::from_rgb8(150, 152, 158),
                LayerFunction::Substrate => Color::from_rgb8(205, 180, 140),
                LayerFunction::ThermalAir => Color::from_rgb8(240, 214, 120),
                LayerFunction::Finish => Color::from_rgb8(198, 120, 96),
                LayerFunction::Membrane => Color::from_rgb8(60, 90, 180),
            };
            let strip = container(space()).height(40);
            let strip = match l.function {
                LayerFunction::Membrane => strip.width(2),
                _ => strip.width(FillPortion(share.max(1))),
            };
            strip
                .style(move |_| {
                    container::background(color)
                        .border(iced::border::width(0.5).color(Color::BLACK))
                })
                .into()
        });
        row(strips).into()
    }
}

/// Whether the layers of a type can be edited.
pub fn has_layers(doc: &Document, type_id: ElementId) -> bool {
    doc.structure(type_id).is_ok() && doc.curtain_grid(type_id).is_none()
}
