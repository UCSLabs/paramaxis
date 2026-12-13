//! The dialog that says what a view shows, and how. Changes apply at once.

use std::fmt;

use iced::widget::{
    button, center, checkbox, column, container, opaque, pick_list, row, rule, scrollable, space,
    text, text_input,
};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{
    Category, Color, Document, ElementId, FilterUse, Graphics, Schedule, ViewFilter, ViewSettings,
};

use crate::schedule_options;

const TEXT_SIZE: f32 = 12.0;

/// What plans can show, in the order listed.
const CATEGORIES: [Category; 61] = [
    Category::Walls,
    Category::Doors,
    Category::Windows,
    Category::WallOpenings,
    Category::Floors,
    Category::Roofs,
    Category::Ceilings,
    Category::Shafts,
    Category::Stairs,
    Category::Ramps,
    Category::Railings,
    Category::StructuralFraming,
    Category::StructuralColumns,
    Category::BeamSystems,
    Category::Trusses,
    Category::Foundations,
    Category::Rebar,
    Category::Connections,
    Category::Columns,
    Category::Furniture,
    Category::Casework,
    Category::PlumbingFixtures,
    Category::LightingFixtures,
    Category::Ducts,
    Category::Pipes,
    Category::CableTrays,
    Category::Conduits,
    Category::AirTerminals,
    Category::MechanicalEquipment,
    Category::PlumbingEquipment,
    Category::Sprinklers,
    Category::ElectricalEquipment,
    Category::ElectricalFixtures,
    Category::Wires,
    Category::Equipment,
    Category::GenericModels,
    Category::Topography,
    Category::Mass,
    Category::PropertyLines,
    Category::PathsOfTravel,
    Category::Parts,
    Category::Site,
    Category::Planting,
    Category::Parking,
    Category::Rooms,
    Category::RoomSeparation,
    Category::Areas,
    Category::AreaBoundaries,
    Category::Grids,
    Category::Sections,
    Category::ReferencePlanes,
    Category::Dimensions,
    Category::Tags,
    Category::TextNotes,
    Category::SpotElevations,
    Category::DetailLines,
    Category::FilledRegions,
    Category::DetailItems,
    Category::ImportedDrawings,
    Category::Links,
    Category::PointClouds,
];

const COLORS: [(&str, Color); 8] = [
    ("Black", rgb(0, 0, 0)),
    ("Grey", rgb(130, 130, 130)),
    ("Red", rgb(205, 35, 35)),
    ("Orange", rgb(225, 120, 0)),
    ("Green", rgb(20, 140, 60)),
    ("Blue", rgb(25, 90, 210)),
    ("Purple", rgb(130, 50, 170)),
    ("Brown", rgb(130, 80, 40)),
];

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color { r, g, b }
}

/// The dialog while it is open.
#[derive(Debug, Clone)]
pub struct Visibility {
    /// A view, or the template it follows.
    pub target: ElementId,
    /// The filter whose rules are being edited.
    pub filter: Option<ElementId>,
    pub texts: schedule_options::Texts,
}

#[derive(Debug, Clone)]
pub enum Message {
    Show(Category, bool),
    Draw(Category, Graphics),
    /// Uses a filter that exists, or a new one for a category.
    AddFilter(FilterChoice),
    ShowFilter(usize, bool),
    DrawFilter(usize, Graphics),
    RemoveFilter(usize),
    EditFilter(ElementId),
    /// A change to the rules of the filter being edited.
    Rules(schedule_options::Message),
    /// Goes back from a filter to the view.
    Back,
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FilterChoice {
    Existing(ElementId, String),
    New(Category),
}

impl fmt::Display for FilterChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Existing(_, name) => f.write_str(name),
            Self::New(category) => write!(f, "New filter of {}", category.name().to_lowercase()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ColorChoice(Option<Color>, &'static str);

impl fmt::Display for ColorChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.1)
    }
}

/// Applies a change that concerns the settings alone.
pub fn apply(settings: &mut ViewSettings, message: &Message) {
    match message {
        Message::Show(category, true) => drop(settings.hidden.remove(category)),
        Message::Show(category, false) => drop(settings.hidden.insert(*category)),
        Message::Draw(category, graphics) => settings.set_graphics(*category, *graphics),
        Message::ShowFilter(i, on) => settings.filters[*i].visible = *on,
        Message::DrawFilter(i, graphics) => settings.filters[*i].graphics = *graphics,
        Message::RemoveFilter(i) => drop(settings.filters.remove(*i)),
        _ => {}
    }
}

/// A filter, as the schedule with the same rules, so that they are edited alike.
pub fn as_schedule(filter: &ViewFilter) -> Schedule {
    Schedule {
        name: filter.name.clone(),
        filters: filter.rules.clone(),
        ..Schedule::standard(filter.category)
    }
}

pub fn unused(settings: &ViewSettings, doc: &Document) -> Vec<FilterChoice> {
    let used = |id: &ElementId| settings.filters.iter().any(|f| f.filter == *id);
    let existing = doc.filters().into_iter().filter(|id| !used(id));
    let existing = existing.map(|id| {
        let name = doc.name(id).unwrap_or_default().to_string();
        FilterChoice::Existing(id, name)
    });
    let usual = [
        Category::Walls,
        Category::Doors,
        Category::Windows,
        Category::Rooms,
        Category::Floors,
    ];
    existing.chain(usual.map(FilterChoice::New)).collect()
}

/// A colour and whether to fade, for a category or a filter.
fn graphics<'a>(
    current: Graphics,
    change: impl Fn(Graphics) -> Message + Copy + 'a,
) -> Element<'a, Message> {
    let mut colors = vec![ColorChoice(None, "Usual colour")];
    colors.extend(COLORS.map(|(name, color)| ColorChoice(Some(color), name)));
    let shown = colors.iter().find(|c| c.0 == current.color).copied();
    let colors = pick_list(colors, shown, move |c| {
        change(Graphics {
            color: c.0,
            ..current
        })
    })
    .placeholder("Other colour")
    .text_size(TEXT_SIZE)
    .padding([1, 6])
    .width(125);
    let halftone = checkbox(current.halftone)
        .label("Faded")
        .size(14)
        .text_size(TEXT_SIZE)
        .on_toggle(move |halftone| {
            change(Graphics {
                halftone,
                ..current
            })
        });
    row![colors, halftone].spacing(8).align_y(Center).into()
}

fn action<'a>(label: &'a str, message: Message) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([4, 10])
        .style(button::secondary)
        .on_press(message)
        .into()
}

impl Visibility {
    pub fn new(target: ElementId) -> Self {
        Self {
            target,
            filter: None,
            texts: Default::default(),
        }
    }

    pub fn view<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let contents = match self.filter.and_then(|id| doc.filter(id).ok()) {
            Some(filter) => self.filter_page(doc, filter),
            None => self.settings_page(doc),
        };
        let card = container(contents)
            .width(820)
            .height(620)
            .padding(18)
            .style(container::bordered_box);
        opaque(
            center(card).style(|theme: &Theme| {
                container::background(theme.palette().text.scale_alpha(0.35))
            }),
        )
    }

    fn settings_page<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let (title, settings) = match doc.template(self.target) {
            Ok(template) => (
                format!("Visibility in every view that follows {:?}", template.name),
                template.settings.clone(),
            ),
            Err(_) => (
                format!(
                    "Visibility in {}",
                    doc.name(self.target).unwrap_or_default()
                ),
                doc.view_settings(self.target).cloned().unwrap_or_default(),
            ),
        };
        let categories = CATEGORIES.map(|category| {
            let current = settings.graphics.get(&category).copied();
            let show = checkbox(!settings.hidden.contains(&category))
                .label(category.name())
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| Message::Show(category, on));
            row![
                container(show).width(Fill),
                graphics(current.unwrap_or_default(), move |g| Message::Draw(
                    category, g
                )),
            ]
            .align_y(Center)
            .into()
        });
        let filters = settings.filters.iter().enumerate().map(|(i, used)| {
            let FilterUse {
                filter,
                visible,
                graphics: current,
            } = *used;
            let name = doc.name(filter).unwrap_or_default();
            column![
                row![
                    checkbox(visible)
                        .label(name)
                        .size(14)
                        .text_size(TEXT_SIZE)
                        .on_toggle(move |on| Message::ShowFilter(i, on)),
                    space().width(Fill),
                    action("Rules…", Message::EditFilter(filter)),
                    action("×", Message::RemoveFilter(i)),
                ]
                .spacing(4)
                .align_y(Center),
                graphics(current, move |g| Message::DrawFilter(i, g)),
            ]
            .spacing(4)
            .into()
        });
        let add = pick_list(
            unused(&settings, doc),
            None::<FilterChoice>,
            Message::AddFilter,
        )
        .placeholder("Add a filter…")
        .text_size(TEXT_SIZE)
        .padding([3, 8])
        .width(Fill);
        let heading = |label| text(label).size(13).style(text::primary);
        column![
            text(title).size(16),
            row![
                column![
                    heading("Categories"),
                    scrollable(column(categories).spacing(5).padding([0, 14])).height(Fill),
                ]
                .spacing(6)
                .width(Fill),
                rule::vertical(1),
                column![
                    heading("Filters, the first having the last word"),
                    column(filters).spacing(10),
                    add,
                ]
                .spacing(8)
                .width(Fill),
            ]
            .spacing(14)
            .height(Fill),
            row![space().width(Fill), action("Done", Message::Close)],
        ]
        .spacing(12)
        .into()
    }

    fn filter_page<'a>(
        &'a self,
        doc: &'a Document,
        filter: &'a ViewFilter,
    ) -> Element<'a, Message> {
        let name = self.texts.get(&schedule_options::Slot::Name);
        let name = name.unwrap_or(&filter.name);
        let named = |typed| {
            Message::Rules(schedule_options::Message::Typed(
                schedule_options::Slot::Name,
                typed,
            ))
        };
        let rules = schedule_options::rules(doc, &as_schedule(filter), &self.texts);
        column![
            text(format!(
                "A filter of {}",
                filter.category.name().to_lowercase()
            ))
            .size(16),
            text_input("Name", name)
                .id("Filter Name")
                .size(13)
                .on_input(named)
                .on_submit(Message::Rules(schedule_options::Message::Submitted)),
            text("It finds whatever passes all of these:").size(TEXT_SIZE),
            scrollable(rules.map(Message::Rules)).height(Fill),
            row![space().width(Fill), action("Back", Message::Back)],
        ]
        .spacing(12)
        .into()
    }
}
