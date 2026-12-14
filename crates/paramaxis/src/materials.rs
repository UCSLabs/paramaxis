//! The dialog for what things are made of: how each material looks, and where
//! it is used.

use std::fmt;

use iced::widget::{
    button, canvas, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Color, Element, Fill, Theme};
use paramaxis_core::{Coat, Color as Tint, Document, ElementId, Hatch, Material, Texture};

use crate::app::App;
use crate::dialog::{action, main, title};
use crate::patterns::Sample;
use crate::review::Page;

const TEXT_SIZE: f32 = 12.0;

/// Colours to choose from, besides any that is typed.
const TINTS: [(u8, u8, u8); 14] = [
    (244, 244, 242),
    (206, 194, 170),
    (200, 200, 198),
    (158, 163, 170),
    (88, 96, 108),
    (45, 46, 50),
    (166, 88, 68),
    (164, 88, 64),
    (205, 170, 125),
    (176, 137, 92),
    (108, 76, 54),
    (106, 142, 74),
    (70, 124, 120),
    (52, 98, 160),
];

/// The boxes that are typed in. What is in them counts once Enter is pressed,
/// or when something else is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Color,
    Description,
    Manufacturer,
    Keynote,
}

#[derive(Debug, Clone, Default)]
pub struct Draft {
    search: String,
    chosen: Option<ElementId>,
    typed: [String; 5],
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Search(String),
    Choose(ElementId),
    Typed(Field, String),
    Tint(Tint),
    Texture(Texture),
    Hatch(Hatch),
    /// What it is filled with where it is not cut.
    Face(Hatch),
    /// Opens the project's own patterns.
    Patterns,
    Enter,
    New,
    Duplicate,
    Delete,
    AddUsual,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Named(Texture);

/// A pattern and its name.
#[derive(Debug, Clone, PartialEq)]
struct Filling(Hatch, String);

impl fmt::Display for Filling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.name())
    }
}

fn hex(c: Tint) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

/// Reads a colour as it is written on the web.
fn read_hex(typed: &str) -> Option<Tint> {
    let digits = typed.trim().trim_start_matches('#');
    let all = digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit());
    let whole = all
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()?;
    let [_, r, g, b] = whole.to_be_bytes();
    Some(Tint { r, g, b })
}

impl Draft {
    pub fn new(doc: &Document, chosen: Option<ElementId>) -> Self {
        let there = chosen.filter(|id| doc.material(*id).is_ok());
        let mut draft = Self::default();
        draft.choose(doc, there.or_else(|| sorted(doc).first().copied()));
        draft
    }

    fn choose(&mut self, doc: &Document, id: Option<ElementId>) {
        self.chosen = id;
        self.typed = match id.and_then(|id| doc.material(id).ok()) {
            Some(m) => [
                m.name.clone(),
                hex(m.coat.color),
                m.description.clone(),
                m.manufacturer.clone(),
                m.keynote.clone(),
            ],
            None => Default::default(),
        };
    }
}

/// Materials by name.
fn sorted(doc: &Document) -> Vec<ElementId> {
    let mut all = doc.materials();
    all.sort_by_key(|id| doc.name(*id).unwrap_or_default().to_lowercase());
    all
}

/// A name that no material has yet.
fn free_name(doc: &Document, like: &str) -> String {
    let taken = |name: &str| {
        let mut all = doc.materials().into_iter();
        all.any(|m| doc.name(m).is_ok_and(|n| n.eq_ignore_ascii_case(name)))
    };
    let mut names = (2..).map(|n| format!("{like} {n}"));
    match taken(like) {
        false => like.into(),
        true => names.find(|n| !taken(n)).unwrap_or_default(),
    }
}

impl App {
    pub fn open_materials(&mut self) {
        self.review.materials = Draft::new(&self.doc, self.review.materials.chosen);
    }

    /// Keeps what is typed. Gives whether it could be.
    fn keep_material(&mut self) -> bool {
        let draft = &self.review.materials;
        let Some(id) = draft.chosen else {
            return true;
        };
        let Ok(now) = self.doc.material(id).cloned() else {
            return true;
        };
        let [name, color, description, manufacturer, keynote] = draft.typed.clone();
        let Some(color) = read_hex(&color) else {
            let why = "A colour is six digits, such as #A65844.";
            self.review.materials.problem = Some(why.into());
            return false;
        };
        let mut new = Material {
            name: name.trim().into(),
            description: description.trim().into(),
            manufacturer: manufacturer.trim().into(),
            keynote: keynote.trim().into(),
            ..now.clone()
        };
        new.coat.color = color;
        self.set_material(id, &now, new)
    }

    fn set_material(&mut self, id: ElementId, now: &Material, new: Material) -> bool {
        if *now == new {
            return true;
        }
        self.notice = None;
        self.change("Edit Material", |t| t.set_material(id, new));
        self.review.materials.problem = self.notice.take();
        let kept = self.review.materials.problem.is_none();
        if kept {
            self.review.materials.choose(&self.doc, Some(id));
        }
        kept
    }

    /// Changes how the chosen material looks, along with whatever is typed.
    fn change_coat(&mut self, change: impl Fn(&mut Coat)) {
        let id = self.review.materials.chosen;
        if self.keep_material()
            && let Some(id) = id
            && let Ok(now) = self.doc.material(id).cloned()
        {
            let mut new = now.clone();
            change(&mut new.coat);
            self.set_material(id, &now, new);
        }
    }

    pub fn update_materials(&mut self, message: Message) {
        self.review.materials.problem = None;
        match message {
            Message::Help => {}
            Message::Search(typed) => self.review.materials.search = typed,
            Message::Typed(field, typed) => self.review.materials.typed[field as usize] = typed,
            Message::Choose(id) => {
                if self.keep_material() {
                    self.review.materials.choose(&self.doc, Some(id));
                }
            }
            Message::Enter => {
                self.keep_material();
            }
            Message::Tint(color) => {
                self.review.materials.typed[Field::Color as usize] = hex(color);
                self.keep_material();
            }
            Message::Texture(texture) => self.change_coat(|coat| coat.set_texture(texture)),
            Message::Hatch(hatch) => self.change_coat(|coat| coat.hatch = hatch),
            Message::Face(face) => {
                if self.keep_material()
                    && let Some(id) = self.review.materials.chosen
                    && let Ok(material) = self.doc.material(id).cloned()
                {
                    let material = Material { face, ..material };
                    self.change("Change Material", |t| t.set_material(id, material));
                }
            }
            Message::Patterns => {
                if self.keep_material() {
                    let id = self.review.materials.chosen;
                    let material = id.and_then(|id| self.doc.material(id).ok());
                    let own = material.and_then(|m| match m.coat.hatch {
                        Hatch::Own(id) => Some(id),
                        _ => None,
                    });
                    self.open_patterns(own, Some(Page::Materials));
                    self.review.page = Some(Page::Patterns);
                }
            }
            Message::New => self.add_material(None),
            Message::Duplicate => {
                let chosen = self.review.materials.chosen;
                self.add_material(chosen);
            }
            Message::Delete => {
                if let Some(id) = self.review.materials.chosen {
                    self.change("Delete Material", |t| t.delete(id));
                    let next = sorted(&self.doc).first().copied();
                    self.review.materials.choose(&self.doc, next);
                }
            }
            Message::AddUsual => {
                if self.keep_material() {
                    self.change("Add Materials", |t| t.add_usual_materials());
                    self.open_materials();
                }
            }
            Message::Close => {
                if self.keep_material() {
                    self.review.page = None;
                }
            }
        }
    }

    /// Adds a material, like another if one is given.
    fn add_material(&mut self, like: Option<ElementId>) {
        if !self.keep_material() {
            return;
        }
        let like = like.and_then(|id| self.doc.material(id).ok()).cloned();
        let name = like.as_ref().map_or("New Material", |m| &m.name);
        let name = free_name(&self.doc, name);
        self.change("New Material", |t| {
            let id = t.add_material(&name)?;
            match like {
                Some(like) => t.set_material(id, Material { name, ..like }),
                None => Ok(()),
            }
        });
        let before = self.review.materials.chosen;
        let newest = self.doc.materials().into_iter().max();
        self.review.materials.search.clear();
        self.review.materials.choose(&self.doc, newest.or(before));
    }
}

fn patch<'a>(tint: Tint, size: f32) -> Element<'a, Message> {
    let fill = Color::from_rgb8(tint.r, tint.g, tint.b);
    container(space())
        .width(size)
        .height(size)
        .style(move |theme: &Theme| container::Style {
            background: Some(fill.into()),
            border: iced::border::rounded(2)
                .width(1)
                .color(theme.palette().text.scale_alpha(0.35)),
            ..container::Style::default()
        })
        .into()
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary).width(90);
    let sought = draft.search.trim().to_lowercase();
    let all = sorted(doc);
    let none = all.is_empty();
    let shown = all.into_iter().filter_map(|id| {
        let material = doc.material(id).ok()?;
        let fits = material.name.to_lowercase().contains(&sought);
        fits.then(|| {
            let line = row![
                patch(material.coat.color, 14.0),
                text(&material.name)
                    .size(TEXT_SIZE)
                    .wrapping(text::Wrapping::None),
            ];
            button(line.spacing(8).align_y(Center))
                .padding([4, 8])
                .width(Fill)
                .style(crate::ribbon::flat(draft.chosen == Some(id)))
                .on_press(Message::Choose(id))
                .into()
        })
    });
    let shown: Vec<Element<_>> = shown.collect();
    let list: Element<_> = match shown.is_empty() {
        true => text(match none {
            true => "There are no materials yet.",
            false => "None has that in its name.",
        })
        .size(TEXT_SIZE)
        .style(text::secondary)
        .into(),
        false => column(shown).into(),
    };
    let left = column![
        text_input("Search", &draft.search)
            .id("Material Search")
            .size(TEXT_SIZE)
            .padding([4, 8])
            .on_input(Message::Search),
        scrollable(list).height(Fill).width(Fill),
        row![
            action("New", Some(Message::New)),
            action("Duplicate", draft.chosen.map(|_| Message::Duplicate)),
            action("Delete", draft.chosen.map(|_| Message::Delete)),
        ]
        .spacing(6),
        action("Add the usual ones", Some(Message::AddUsual)),
    ];
    let field = |id: &'static str, field: Field| {
        text_input("", &draft.typed[field as usize])
            .id(id)
            .size(TEXT_SIZE)
            .padding([4, 8])
            .on_input(move |typed| Message::Typed(field, typed))
            .on_submit(Message::Enter)
    };
    let chosen = draft
        .chosen
        .and_then(|id| Some((id, doc.material(id).ok()?)));
    let right: Element<_> = match chosen {
        None => text("Choose a material, or add one.")
            .size(TEXT_SIZE)
            .style(text::secondary)
            .into(),
        Some((id, material)) => {
            let tints = TINTS.map(|(r, g, b)| {
                let tint = Tint { r, g, b };
                button(patch(tint, 18.0))
                    .padding(1)
                    .style(crate::ribbon::flat(material.coat.color == tint))
                    .on_press(Message::Tint(tint))
                    .into()
            });
            let hatch = material.coat.hatch;
            let all = doc.hatches().into_iter();
            let fillings: Vec<_> = all.map(|(h, name)| Filling(h, name)).collect();
            let faces = fillings.clone();
            let sample = Sample {
                patterns: doc.patterns(),
                hatch,
            };
            let uses = doc.uses_of_material(id);
            let used: Element<_> = match uses.is_empty() {
                true => text("No type of wall, floor, ceiling or roof has it yet.")
                    .size(TEXT_SIZE)
                    .style(text::secondary)
                    .into(),
                false => {
                    let uses = uses.into_iter().map(|(kind, count)| {
                        let name = doc.name(kind).unwrap_or_default();
                        let what = doc.category(kind).map_or("", |c| c.name());
                        let said = format!("{what}: {name} ({count} placed)");
                        text(said).size(TEXT_SIZE).into()
                    });
                    scrollable(column(uses).spacing(4).width(Fill))
                        .height(Fill)
                        .into()
                }
            };
            column![
                row![faint("Name"), field("Material Name", Field::Name)].align_y(Center),
                row![
                    faint("Surface"),
                    pick_list(
                        Texture::ALL.map(Named),
                        Some(Named(material.coat.texture)),
                        |t| Message::Texture(t.0)
                    )
                    .text_size(TEXT_SIZE)
                    .padding([4, 8])
                    .width(170),
                ]
                .align_y(Center),
                row![
                    faint("Where cut"),
                    pick_list(
                        fillings,
                        Some(Filling(hatch, doc.hatch_name(hatch).into())),
                        |h| Message::Hatch(h.0)
                    )
                    .text_size(TEXT_SIZE)
                    .padding([4, 8])
                    .width(170),
                    container(canvas(sample).width(80).height(26))
                        .padding(iced::Padding::ZERO.left(10).right(10)),
                    action("Patterns…", Some(Message::Patterns)),
                ]
                .align_y(Center),
                row![
                    faint("On its face"),
                    pick_list(
                        faces,
                        Some(Filling(material.face, doc.hatch_name(material.face).into())),
                        |h| Message::Face(h.0)
                    )
                    .text_size(TEXT_SIZE)
                    .padding([4, 8])
                    .width(170),
                ]
                .align_y(Center),
                row![
                    faint("Colour"),
                    patch(material.coat.color, 24.0),
                    field("Material Colour", Field::Color).width(90),
                ]
                .spacing(0)
                .align_y(Center),
                row![faint(""), row(tints).spacing(2)],
                row![
                    faint("Description"),
                    field("Material Description", Field::Description)
                ]
                .align_y(Center),
                row![
                    faint("Manufacturer"),
                    field("Material Manufacturer", Field::Manufacturer)
                ]
                .align_y(Center),
                row![faint("Keynote"), field("Material Keynote", Field::Keynote)].align_y(Center),
                rule::horizontal(1),
                text("Used by").size(TEXT_SIZE),
                used,
            ]
            .spacing(10)
            .into()
        }
    };
    let said = draft.problem.as_ref();
    column![
        title("Materials", Some(Message::Close), Some(Message::Help)),
        row![
            left.spacing(8).width(250),
            rule::vertical(1),
            container(right).width(Fill).height(Fill),
        ]
        .spacing(14)
        .height(Fill),
        row![
            text(said.map_or("", String::as_str))
                .size(TEXT_SIZE)
                .style(text::danger)
                .width(Fill),
            main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ]
    .spacing(12)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_as_they_are_written() {
        let brick = Tint {
            r: 166,
            g: 88,
            b: 68,
        };
        assert_eq!(hex(brick), "#A65844");
        assert_eq!(read_hex(" a65844 "), Some(brick));
        for wrong in ["", "red", "#12345", "#1234567", "+12345"] {
            assert_eq!(read_hex(wrong), None, "{wrong}");
        }
    }
}
