//! The dialog that says what a view shows, and how. Changes apply at once.

use std::fmt;

use iced::widget::{
    checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    Category, CategoryKind, Color, Document, ElementId, FilterUse, Graphics, LinePattern, PENS,
    Result, Schedule, Side, Transaction, Upright, ViewFilter, ViewSettings,
};

use crate::dialog::{self, action};
use crate::schedule_options;

const TEXT_SIZE: f32 = 12.0;

/// What plans can show, in the order listed.
pub const CATEGORIES: [Category; 73] = [
    Category::Walls,
    Category::Doors,
    Category::Windows,
    Category::WallOpenings,
    Category::Floors,
    Category::Roofs,
    Category::Ceilings,
    Category::Soffits,
    Category::Shafts,
    Category::Stairs,
    Category::Ramps,
    Category::Railings,
    Category::WallSweeps,
    Category::WallReveals,
    Category::Fascias,
    Category::Gutters,
    Category::SlabEdges,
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
    Category::GroundAreas,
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
    Category::ScopeBoxes,
    Category::Dimensions,
    Category::Tags,
    Category::TextNotes,
    Category::SpotElevations,
    Category::ContourLabels,
    Category::Lines,
    Category::ModelText,
    Category::DetailLines,
    Category::FilledRegions,
    Category::DetailItems,
    Category::Symbols,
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

/// Whose settings the dialog changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A plan, or the template that a view of any kind follows.
    Named(ElementId),
    /// An elevation, section or 3D view.
    Upright(Option<Side>),
}

impl Target {
    pub fn settings(self, doc: &Document) -> Option<ViewSettings> {
        match self {
            Self::Named(id) => match doc.template(id) {
                Ok(template) => Some(template.settings.clone()),
                Err(_) => doc.view_settings(id).ok().map(|s| s.into_owned()),
            },
            Self::Upright(side) => Some(doc.upright(side).settings()),
        }
    }

    pub fn set(self, t: &mut Transaction<'_>, settings: ViewSettings) -> Result<()> {
        match self {
            Self::Named(id) => t.set_view_settings(id, settings),
            Self::Upright(side) => {
                let upright = Upright {
                    hidden: settings.hidden,
                    graphics: settings.graphics,
                    filters: settings.filters,
                    options: settings.options,
                    ..t.upright(side)
                };
                t.set_upright(upright)
            }
        }
    }

    fn is_upright(self, doc: &Document) -> bool {
        match self {
            Self::Named(id) => doc.template(id).is_ok_and(|t| t.upright),
            Self::Upright(_) => true,
        }
    }
}

/// The dialog while it is open.
#[derive(Debug, Clone)]
pub struct Visibility {
    pub target: Target,
    /// The filter whose rules are being edited.
    pub filter: Option<ElementId>,
    /// What has the pens of its lines being chosen.
    pub lines: Option<Lines>,
    pub texts: schedule_options::Texts,
}

/// What lines belong to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lines {
    Of(Category),
    /// What a filter finds, by its place in the list.
    Found(usize),
}

impl Lines {
    fn graphics(self, settings: &ViewSettings) -> Option<Graphics> {
        Some(match self {
            Self::Of(category) => settings
                .graphics
                .get(&category)
                .copied()
                .unwrap_or_default(),
            Self::Found(i) => settings.filters.get(i)?.graphics,
        })
    }

    fn draw(self, graphics: Graphics) -> Message {
        match self {
            Self::Of(category) => Message::Draw(category, graphics),
            Self::Found(i) => Message::DrawFilter(i, graphics),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Show(Category, bool),
    Draw(Category, Graphics),
    /// How much of a category a plan shows, or `None` for as much as the rest.
    Detail(Category, Option<paramaxis_core::DetailLevel>),
    /// Uses a filter that exists, or a new one for a category.
    AddFilter(FilterChoice),
    ShowFilter(usize, bool),
    DrawFilter(usize, Graphics),
    RemoveFilter(usize),
    /// The option that it shows of an option set, or `None` for the one
    /// being edited or the primary.
    ShowOption(ElementId, Option<ElementId>),
    EditFilter(ElementId),
    EditLines(Lines),
    /// A change to the rules of the filter being edited.
    Rules(schedule_options::Message),
    /// Goes back from a filter or lines to the view.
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

/// A pen, with how thick it draws at the largest and smallest scales.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PenChoice(Option<u8>, Option<(f64, f64)>);

impl fmt::Display for PenChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.0, self.1) {
            (Some(n), Some((low, high))) if low == high => write!(f, "{n}: {low} mm"),
            (Some(n), Some((low, high))) => write!(f, "{n}: {low}–{high} mm"),
            _ => f.write_str("Usual"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PatternChoice(Option<LinePattern>, &'static str);

impl fmt::Display for PatternChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.1)
    }
}

/// Applies a change that concerns the settings alone.
/// An option to show, by its name, or none for what is usual.
#[derive(Debug, Clone, PartialEq)]
struct OptionChoice(Option<ElementId>, String);

impl fmt::Display for OptionChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// Which option of each set it shows, if the project has any.
fn design_options<'a>(doc: &'a Document, settings: &ViewSettings) -> Option<Element<'a, Message>> {
    let sets = doc.option_sets();
    if sets.is_empty() {
        return None;
    }
    let rows = sets.into_iter().map(|set| {
        let usual = OptionChoice(None, "Automatic".into());
        let options = doc
            .options_in(set)
            .into_iter()
            .map(|o| OptionChoice(Some(o), doc.name(o).unwrap_or_default().into()));
        let choices: Vec<_> = std::iter::once(usual).chain(options).collect();
        let now = settings.options.get(&set).copied();
        let shown = choices.iter().find(|c| c.0 == now).cloned();
        row![
            text(doc.name(set).unwrap_or_default())
                .size(TEXT_SIZE)
                .width(Fill),
            pick_list(choices, shown, move |c| Message::ShowOption(set, c.0))
                .text_size(TEXT_SIZE)
                .padding([2, 6])
                .width(180),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    });
    let column = column![
        text("Design options").size(13).style(text::primary),
        text("Automatic is the option being edited, or else the primary one.")
            .size(11)
            .style(text::secondary),
        column(rows).spacing(6),
    ];
    Some(column.spacing(6).into())
}

pub fn apply(settings: &mut ViewSettings, message: &Message) {
    match message {
        Message::Show(category, true) => drop(settings.hidden.remove(category)),
        Message::Show(category, false) => drop(settings.hidden.insert(*category)),
        Message::Draw(category, graphics) => settings.set_graphics(*category, *graphics),
        Message::Detail(category, Some(level)) => drop(settings.details.insert(*category, *level)),
        Message::Detail(category, None) => drop(settings.details.remove(category)),
        Message::ShowFilter(i, on) => settings.filters[*i].visible = *on,
        Message::DrawFilter(i, graphics) => settings.filters[*i].graphics = *graphics,
        Message::RemoveFilter(i) => drop(settings.filters.remove(*i)),
        Message::ShowOption(set, Some(option)) => drop(settings.options.insert(*set, *option)),
        Message::ShowOption(set, None) => drop(settings.options.remove(set)),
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

pub fn colors<'a, M: Clone + 'a>(
    current: Option<Color>,
    change: impl Fn(Option<Color>) -> M + 'a,
) -> Element<'a, M> {
    let mut colors = vec![ColorChoice(None, "Usual colour")];
    colors.extend(COLORS.map(|(name, color)| ColorChoice(Some(color), name)));
    let shown = colors.iter().find(|c| c.0 == current).copied();
    pick_list(colors, shown, move |c| change(c.0))
        .placeholder("Other colour")
        .text_size(TEXT_SIZE)
        .padding([1, 6])
        .width(125)
        .into()
}

pub fn pens<'a, M: Clone + 'a>(
    doc: &Document,
    kind: CategoryKind,
    current: Option<u8>,
    change: impl Fn(Option<u8>) -> M + 'a,
) -> Element<'a, M> {
    let weights = doc.line_weights();
    let choice = |n: Option<u8>| PenChoice(n, n.and_then(|n| weights.range(n, kind)));
    let numbers = (1..=PENS.len()).map(|n| Some(n as u8));
    let all: Vec<_> = std::iter::once(None).chain(numbers).map(choice).collect();
    pick_list(all, Some(choice(current)), move |c| change(c.0))
        .text_size(TEXT_SIZE)
        .padding([1, 6])
        .width(115)
        .into()
}

pub fn line_patterns<'a, M: Clone + 'a>(
    doc: &Document,
    current: Option<LinePattern>,
    change: impl Fn(Option<LinePattern>) -> M + 'a,
) -> Element<'a, M> {
    let all = doc.line_patterns().into_iter();
    let all = all.map(|(p, d)| PatternChoice(Some(p), d.name));
    let all: Vec<_> = std::iter::once(PatternChoice(None, "Usual"))
        .chain(all)
        .collect();
    let shown = all.iter().find(|c| c.0 == current).copied();
    pick_list(all, shown, move |c| change(c.0))
        .text_size(TEXT_SIZE)
        .padding([1, 6])
        .width(115)
        .into()
}

/// How much of a category a plan shows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DetailChoice(Option<paramaxis_core::DetailLevel>);

impl fmt::Display for DetailChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.map_or("By view", |d| d.name()))
    }
}

fn detail_of<'a>(
    category: Category,
    current: Option<paramaxis_core::DetailLevel>,
) -> Element<'a, Message> {
    let levels = paramaxis_core::DetailLevel::ALL.map(Some);
    let all: Vec<_> = std::iter::once(None)
        .chain(levels)
        .map(DetailChoice)
        .collect();
    pick_list(all, Some(DetailChoice(current)), move |c| {
        Message::Detail(category, c.0)
    })
    .text_size(TEXT_SIZE)
    .padding([1, 6])
    .width(90)
    .into()
}

/// A colour and whether to fade, for a category or a filter, and a way to its lines.
fn graphics<'a>(current: Graphics, of: Lines) -> Element<'a, Message> {
    let change = move |graphics| of.draw(graphics);
    let colors = colors(current.color, move |color| {
        change(Graphics { color, ..current })
    });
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
    let is_set = [current.weight, current.cut_weight] != [None; 2] || current.pattern.is_some();
    // A dot says that there is something to find there.
    let lines = if is_set { "Lines… •" } else { "Lines…" };
    let lines = action(lines, Some(Message::EditLines(of)));
    row![colors, halftone, container(lines).width(72)]
        .spacing(8)
        .align_y(Center)
        .into()
}

impl Visibility {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            filter: None,
            lines: None,
            texts: Default::default(),
        }
    }

    pub fn view<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let contents = match self.filter.and_then(|id| doc.filter(id).ok()) {
            Some(filter) => self.filter_page(doc, filter),
            None => {
                let settings = self.target.settings(doc).unwrap_or_default();
                let lines = self.lines.and_then(|l| Some((l, l.graphics(&settings)?)));
                match lines {
                    Some((of, current)) => self.lines_page(doc, &settings, of, current),
                    None => self.settings_page(doc),
                }
            }
        };
        dialog::show(contents, 960.0, 620.0)
    }

    fn settings_page<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let settings = self.target.settings(doc).unwrap_or_default();
        let title = match self.target {
            Target::Named(id) => match doc.template(id) {
                Ok(template) => {
                    format!("Visibility in every view that follows {:?}", template.name)
                }
                Err(_) => format!("Visibility in {}", doc.name(id).unwrap_or_default()),
            },
            Target::Upright(side) => {
                format!("Visibility in {}", crate::review::side_name(doc, side))
            }
        };
        let mut categories = CATEGORIES.to_vec();
        if self.target.is_upright(doc) {
            // Only what there is to see in them.
            let all = crate::review::upright_categories(doc, &settings.hidden);
            categories.retain(|c| all.contains(c));
        }
        let upright = self.target.is_upright(doc);
        let categories = categories.into_iter().map(|category| {
            let current = settings.graphics.get(&category).copied();
            let show = checkbox(!settings.hidden.contains(&category))
                .label(category.name())
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| Message::Show(category, on));
            let detail = settings.details.get(&category).copied();
            row![container(show).width(Fill)]
                .push((!upright).then(|| detail_of(category, detail)))
                .push(graphics(current.unwrap_or_default(), Lines::Of(category)))
                .spacing(8)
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
                    action("Rules…", Some(Message::EditFilter(filter))),
                    action("×", Some(Message::RemoveFilter(i))),
                ]
                .spacing(4)
                .align_y(Center),
                graphics(current, Lines::Found(i)),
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
            dialog::title(title, Some(Message::Close), Some(Message::Help)),
            row![
                column![
                    heading("Categories"),
                    scrollable(column(categories).spacing(5).padding([0, 14])).height(Fill),
                ]
                .spacing(6)
                .width(iced::FillPortion(if upright { 1 } else { 3 })),
                rule::vertical(1),
                column![
                    heading("Filters, the first having the last word"),
                    column(filters).spacing(10),
                    add,
                ]
                .push(design_options(doc, &settings))
                .spacing(8)
                .width(iced::FillPortion(if upright { 1 } else { 2 })),
            ]
            .spacing(14)
            .height(Fill),
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(12)
        .into()
    }

    fn lines_page<'a>(
        &'a self,
        doc: &'a Document,
        settings: &ViewSettings,
        of: Lines,
        current: Graphics,
    ) -> Element<'a, Message> {
        let name = match of {
            Lines::Of(category) => category.name(),
            Lines::Found(i) => doc.name(settings.filters[i].filter).unwrap_or_default(),
        };
        let kind = match of {
            Lines::Of(category) => category.kind(),
            Lines::Found(i) => {
                let filter = doc.filter(settings.filters[i].filter);
                filter.map_or(CategoryKind::Model, |f| f.category.kind())
            }
        };
        let weight = pens(doc, kind, current.weight, move |weight| {
            of.draw(Graphics { weight, ..current })
        });
        let cut = pens(doc, kind, current.cut_weight, move |cut_weight| {
            of.draw(Graphics {
                cut_weight,
                ..current
            })
        });
        let pattern = line_patterns(doc, current.pattern, move |pattern| {
            of.draw(Graphics { pattern, ..current })
        });
        let line = |label| text(label).size(TEXT_SIZE).width(220);
        column![
            dialog::title(
                format!("Lines of {name}"),
                Some(Message::Close),
                Some(Message::Help)
            ),
            row![line("Thickness"), weight].align_y(Center),
            row![line("Thickness where cut through"), cut].align_y(Center),
            row![line("Pattern"), pattern].align_y(Center),
            text(
                "Thicknesses are on paper. Elevations, sections and 3D views show them on \
                 sheets and in PDFs; on the screen, only for what is cut through."
            )
            .size(TEXT_SIZE),
            space().height(Fill),
            row![
                action(
                    "As usual",
                    Some(of.draw(Graphics {
                        weight: None,
                        cut_weight: None,
                        pattern: None,
                        ..current
                    }))
                ),
                space().width(Fill),
                dialog::main("Back", Some(Message::Back))
            ],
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
            dialog::title(
                format!("A filter of {}", filter.category.name().to_lowercase()),
                Some(Message::Close),
                Some(Message::Help)
            ),
            text_input("Name", name)
                .id("Filter Name")
                .size(13)
                .on_input(named)
                .on_submit(Message::Rules(schedule_options::Message::Submitted)),
            text("It finds whatever passes all of these:").size(TEXT_SIZE),
            scrollable(rules.map(Message::Rules)).height(Fill),
            row![
                space().width(Fill),
                dialog::main("Back", Some(Message::Back))
            ],
        ]
        .spacing(12)
        .into()
    }
}
