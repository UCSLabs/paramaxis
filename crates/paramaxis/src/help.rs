//! Help inside the program. What it says is the table in the readme, so that
//! there is only one description of everything to keep right.

use std::sync::LazyLock;

use iced::widget::{button, column, rich_text, row, scrollable, space, span, text, text_input};
use iced::{Center, Element, Fill, Font};
use paramaxis_core::Category;
use paramaxis_core::notices::{self, Notice};
use paramaxis_tools::{DraftKind, LineKind, Op};

use crate::app::App;
use crate::dialog::{self, action, main, title};
use crate::manage;
use crate::review::Page;
use crate::tool::Tool;

static README: &str = include_str!("../../../README.md");
static CHANGES: &str = include_str!("../../../CHANGES.md");
static FIRST_HOUR: &str = include_str!("../../../docs/first-hour.md");

/// Pictures of the starter house for some topics, made by the test
/// `help_pictures`.
const PICTURES: [(&str, &[u8]); 8] = [
    (
        "First hour",
        include_bytes!("../../../docs/help/first-hour.png"),
    ),
    (
        "Draw walls",
        include_bytes!("../../../docs/help/draw-walls.png"),
    ),
    (
        "Doors, windows",
        include_bytes!("../../../docs/help/doors-windows.png"),
    ),
    ("Rooms", include_bytes!("../../../docs/help/rooms.png")),
    ("Site", include_bytes!("../../../docs/help/site.png")),
    (
        "Schedules",
        include_bytes!("../../../docs/help/schedules.png"),
    ),
    (
        "Elevations",
        include_bytes!("../../../docs/help/elevations.png"),
    ),
    ("Sheets", include_bytes!("../../../docs/help/sheets.png")),
];

/// The picture for a topic, if it has one, read the first time it is needed.
fn picture(topic: &str) -> Option<iced::widget::image::Handle> {
    static READ: LazyLock<Vec<(&str, iced::widget::image::Handle)>> = LazyLock::new(|| {
        let read = PICTURES.iter().filter_map(|(topic, bytes)| {
            let pixels = image::load_from_memory(bytes).ok()?.to_rgba8();
            let (wide, high) = pixels.dimensions();
            let handle = iced::widget::image::Handle::from_rgba(wide, high, pixels.into_raw());
            Some((*topic, handle))
        });
        read.collect()
    });
    let found = READ.iter().find(|(name, _)| *name == topic);
    found.map(|(_, handle)| handle.clone())
}

/// The version that is running.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What is new in the version that is running, as its lines, or nothing if
/// the notes do not say.
pub fn whats_new() -> &'static [String] {
    static NEW: LazyLock<Vec<String>> = LazyLock::new(read_whats_new);
    &NEW
}

fn read_whats_new() -> Vec<String> {
    let mut lines = CHANGES.lines().skip_while(|line| {
        let version = line
            .strip_prefix("## ")
            .and_then(|l| l.split_whitespace().next());
        version != Some(VERSION)
    });
    if lines.next().is_none() {
        return vec![];
    }
    let notes = lines.take_while(|line| !line.starts_with("## "));
    // A point that goes on over several lines is one line here.
    let mut joined: Vec<String> = vec![];
    for line in notes {
        let line = line.trim_end();
        match joined.last_mut() {
            Some(last) if !last.is_empty() && line.starts_with("  ") => {
                last.push(' ');
                last.push_str(line.trim());
            }
            Some(last) if !last.is_empty() && !line.is_empty() && !line.starts_with("- ") => {
                last.push(' ');
                last.push_str(line.trim());
            }
            _ => joined.push(line.into()),
        }
    }
    let joined = joined.into_iter().map(|l| l.replace("**", ""));
    joined.filter(|l| !l.is_empty()).collect()
}

/// What there is help about, by name, and what it says.
static TOPICS: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| {
    let rows = README.lines().filter_map(|line| {
        let row = line.strip_prefix("| ")?.strip_suffix(" |")?;
        row.split_once(" | ")
    });
    rows.filter(|(name, _)| !name.is_empty()).collect()
});

/// The dialog while it is open.
#[derive(Debug, Clone, Default)]
pub struct Help {
    pub topic: &'static str,
    /// What it was opened about, which heads the list.
    about: &'static str,
    search: String,
    /// Which of the notices is read, if those are shown instead.
    notice: Option<usize>,
    /// Whether the version and what is new in it are shown instead.
    about_paramaxis: bool,
    /// Whether the guide to the first hour is shown instead.
    first_hour: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// About whatever is being done, or everything.
    Open,
    Choose(&'static str),
    Search(String),
    /// Goes to the notices, or back from them.
    Notices(bool),
    Notice(usize),
    /// Shows the version and what is new in it, or goes back from them.
    About(bool),
    /// Shows the guide to the first hour, or goes back from it.
    FirstHour(bool),
    /// Opens the starter house that the guide is about.
    Starter,
    Close,
}

impl Help {
    fn about(topic: &str) -> Self {
        let mut names = TOPICS.iter().map(|(name, _)| *name);
        let topic = names.find(|name| *name == topic);
        let topic = topic.unwrap_or(TOPICS[0].0);
        Self {
            topic,
            about: topic,
            search: String::new(),
            notice: None,
            about_paramaxis: false,
            first_hour: false,
        }
    }

    /// Those that mention every word looked for, the ones named after it first,
    /// and before those the ones whose names begin with it.
    fn found(&self) -> Vec<(&'static str, &'static str)> {
        let words: Vec<_> = self
            .search
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let named = |name: &str| {
            let name = name.to_lowercase();
            words.iter().all(|w| name.contains(w))
        };
        let mentions = |(name, says): &&(&str, &str)| {
            let all = format!("{name} {says}").to_lowercase();
            words.iter().all(|w| all.contains(w))
        };
        let mut found: Vec<_> = TOPICS.iter().filter(mentions).copied().collect();
        let begins = |name: &str| {
            let first = words.first();
            first.is_some_and(|w| name.to_lowercase().starts_with(w))
        };
        found.sort_by_key(|(name, _)| match words.is_empty() {
            true => (*name != self.about, false),
            false => (!named(name), !begins(name)),
        });
        found
    }

    /// The notices whose names or licences have every word looked for.
    fn noticed(&self) -> Vec<(usize, &'static Notice)> {
        let search = self.search.to_lowercase();
        let all = notices::EACH.iter().enumerate();
        let has = |(_, n): &(usize, &Notice)| {
            let all = format!("{} {}", n.name, n.licence).to_lowercase();
            search.split_whitespace().all(|w| all.contains(w))
        };
        all.filter(has).collect()
    }

    /// The licences of what the program is built with.
    fn notices(&self, at: usize) -> Element<'_, Message> {
        let found = self.noticed();
        let shown = found.iter().find(|(i, _)| *i == at);
        let shown = shown.or(found.first()).copied();
        let names = found.iter().map(|(i, notice)| {
            let here = shown.is_some_and(|(at, _)| at == *i);
            button(text(notice.name).size(12))
                .width(Fill)
                .padding([4, 8])
                .style(crate::ribbon::flat(here))
                .on_press(Message::Notice(*i))
                .into()
        });
        let side = column![
            text_input("Search notices", &self.search)
                .id("Search notices")
                .size(12)
                .padding([5, 8])
                .on_input(Message::Search),
            scrollable(column(names).padding(iced::Padding::ZERO.right(12))).height(Fill),
        ]
        .spacing(8)
        .width(210);
        let page: Element<'_, Message> = match shown {
            None => text("Nothing is called that.")
                .size(13)
                .style(text::secondary)
                .into(),
            Some((_, notice)) => column![
                text(notice.name).size(16),
                text(format!("{}\n{}", notice.licence, notice.address))
                    .size(12)
                    .style(text::secondary),
                text(notice.text).size(12).width(Fill),
            ]
            .spacing(10)
            .padding(iced::Padding::ZERO.right(14))
            .into(),
        };
        let body = column![
            title("Licences and notices", Some(Message::Close), None),
            text("Paramaxis is built with the work of others. These are their terms.")
                .size(12)
                .style(text::secondary),
            row![side, scrollable(page).width(Fill).height(Fill)]
                .spacing(18)
                .height(Fill),
            row![
                action("Back to help", Some(Message::Notices(false))),
                space().width(Fill),
                main("Done", Some(Message::Close)),
            ]
            .align_y(Center),
        ];
        dialog::show(body.spacing(12), 760.0, 520.0)
    }

    pub fn view(&self) -> Element<'_, Message> {
        if let Some(at) = self.notice {
            return self.notices(at);
        }
        if self.about_paramaxis {
            return about_paramaxis();
        }
        if self.first_hour {
            return first_hour();
        }
        let found = self.found();
        // What is read stays among what was looked for.
        let shown = found.iter().find(|(name, _)| *name == self.topic);
        let shown = shown.or(found.first()).copied();
        let names = found.iter().map(|(name, _)| {
            let here = shown.is_some_and(|(topic, _)| topic == *name);
            button(text(*name).size(12))
                .width(Fill)
                .padding([4, 8])
                .style(crate::ribbon::flat(here))
                .on_press(Message::Choose(name))
                .into()
        });
        let side = column![
            text_input("Search help", &self.search)
                .id("Search help")
                .size(12)
                .padding([5, 8])
                .on_input(Message::Search),
            scrollable(column(names).padding(iced::Padding::ZERO.right(12))).height(Fill),
        ]
        .spacing(8)
        .width(210);
        let page: Element<'_, Message> = match shown {
            None => text("Nothing mentions that.")
                .size(13)
                .style(text::secondary)
                .into(),
            Some((name, says)) => column![text(name).size(16), written(says)]
                .push(picture(name).map(|handle| {
                    iced::widget::image(handle)
                        .width(Fill)
                        .content_fit(iced::ContentFit::Contain)
                }))
                .spacing(10)
                .padding(iced::Padding::ZERO.right(14))
                .into(),
        };
        let body = column![
            title("Help", Some(Message::Close), None),
            row![side, scrollable(page).width(Fill).height(Fill)]
                .spacing(18)
                .height(Fill),
            row![
                text("F1 opens this about whatever you are doing.")
                    .size(12)
                    .style(text::secondary),
                space().width(Fill),
                action("First-hour guide", Some(Message::FirstHour(true))),
                action("About Paramaxis", Some(Message::About(true))),
                action("Licences and notices", Some(Message::Notices(true))),
                main("Done", Some(Message::Close)),
            ]
            .spacing(8)
            .align_y(Center),
        ];
        dialog::show(body.spacing(12), 760.0, 520.0)
    }
}

/// The guide to the first hour: its parts as headings and its steps as
/// numbered lines, with what to type standing out.
fn first_hour<'a>() -> Element<'a, Message> {
    let mut lines: Vec<String> = vec![];
    for line in FIRST_HOUR.lines().skip_while(|l| l.starts_with("# ")) {
        match lines.last_mut() {
            Some(last) if line.starts_with("   ") => {
                last.push(' ');
                last.push_str(line.trim());
            }
            _ => lines.push(line.into()),
        }
    }
    let shown = lines
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let line = line.replace("**", "");
            match line.strip_prefix("## ") {
                Some(heading) => text(heading.to_string()).size(15).into(),
                None => written_owned(line),
            }
        });
    let body = column![
        title("First hour", Some(Message::Close), None),
        scrollable(
            column(shown)
                .spacing(8)
                .padding(iced::Padding::ZERO.right(14))
        )
        .height(Fill),
        row![
            action("Back to help", Some(Message::FirstHour(false))),
            space().width(Fill),
            action("Open the starter house", Some(Message::Starter)),
            main("Done", Some(Message::Close)),
        ]
        .spacing(8)
        .align_y(Center),
    ];
    dialog::show(body.spacing(12), 760.0, 520.0)
}

/// The same as [`written`], for words made here.
fn written_owned<'a>(says: String) -> Element<'a, Message> {
    let parts: Vec<_> = says
        .split('`')
        .enumerate()
        .map(|(i, part)| {
            let words = span(part.to_string());
            match i % 2 {
                1 => words.font(Font::MONOSPACE),
                _ => words,
            }
        })
        .collect();
    rich_text::<(), Message, _, _>(parts)
        .size(13)
        .line_height(1.5)
        .width(Fill)
        .into()
}

/// The version, and what is new in it.
fn about_paramaxis<'a>() -> Element<'a, Message> {
    let notes = whats_new()
        .iter()
        .map(|line| match line.strip_prefix("- ") {
            Some(point) => row![text("•").size(13), written(point)].spacing(8).into(),
            None => written(line),
        });
    let body = column![
        title("About Paramaxis", Some(Message::Close), None),
        text(format!(
            "Paramaxis {VERSION}, saving projects as file format {}",
            paramaxis_core::FORMAT_VERSION
        ))
        .size(16),
        text("What is new").size(13).style(text::secondary),
        scrollable(
            column(notes)
                .spacing(8)
                .padding(iced::Padding::ZERO.right(14))
        )
        .height(Fill),
        row![
            action("Back to help", Some(Message::About(false))),
            space().width(Fill),
            main("Done", Some(Message::Close)),
        ]
        .align_y(Center),
    ];
    dialog::show(body.spacing(12), 760.0, 520.0)
}

/// Words, with what is to be typed between backticks made to stand out.
fn written(says: &str) -> Element<'_, Message> {
    let parts = says.split('`').enumerate().map(|(i, part)| {
        let words = span(part);
        match i % 2 {
            1 => words.font(Font::MONOSPACE),
            _ => words,
        }
    });
    rich_text::<(), Message, _, _>(parts.collect::<Vec<_>>())
        .size(13)
        .line_height(1.5)
        .width(Fill)
        .into()
}

impl App {
    pub fn update_help(&mut self, message: Message) {
        match (message, &mut self.help) {
            (Message::Open, _) => self.help = Some(Help::about(self.topic())),
            (Message::Close, _) => self.help = None,
            (Message::Starter, _) => {
                self.help = None;
                // Leaving the project either asks first or is done at once,
                // so there is nothing for it to wait on here.
                let _ = self.update_file(crate::files::Message::Starter);
            }
            (Message::Choose(topic), Some(help)) => help.topic = topic,
            (Message::Search(search), Some(help)) => help.search = search,
            (Message::Notices(on), Some(help)) => {
                help.notice = on.then_some(0);
                help.search.clear();
            }
            (Message::Notice(at), Some(help)) => help.notice = Some(at),
            (Message::About(on), Some(help)) => help.about_paramaxis = on,
            (Message::FirstHour(on), Some(help)) => help.first_hour = on,
            _ => {}
        }
    }

    /// What the dialog in front, the tool or else the selection is about.
    fn topic(&self) -> &'static str {
        if self.filter.is_some() {
            return "Right-click";
        }
        if let Some(manage) = &self.manage {
            return match manage.page {
                manage::Page::Phases => "Phases",
                manage::Page::Options => "Design options",
            };
        }
        if self.layers.is_some() {
            return "Layers";
        }
        if self.visibility.is_some() {
            return "What a plan shows";
        }
        if let Some(page) = self.review.page {
            return match page {
                Page::Clashes | Page::Faults | Page::Flows | Page::Panels => "Checks",
                Page::Columns => "Schedules",
                Page::Loads | Page::Energy | Page::Frame => "Checks",
                Page::Shown => "What views show",
                Page::Links => "Links",
                Page::DrawingLayers => "Linked drawings",
                Page::Worksets | Page::Backups => "Worksharing",
                Page::Bearings => "Site",
                Page::Coordinates => "True north and survey points",
                Page::Browsing => "Sorting the browser",
                Page::WorkPlane => "Work planes",
                Page::Sun => "Sun and shadows",
                Page::Materials => "Materials",
                Page::ColorSchemes => "Colour fills",
                Page::Patterns => "Patterns",
                Page::Revisions => "Revisions",
                Page::Detail => "Detail levels",
                Page::Bring => "Views from another project",
                Page::Standards => "Project standards",
                Page::Measuring => "Areas and volumes",
                Page::Underlay => "Underlays",
                Page::Ifc => "IFC",
                Page::CadSetups => "DWG and DXF",
                Page::Styles => "Object styles",
                Page::LinePatterns | Page::LineWeights => "Line weights and patterns",
                Page::ElementGraphics => "What views show",
                Page::Purge => "Purge unused",
                Page::Shortcuts => "Keyboard shortcuts",
                Page::ModelText => "Model text",
                Page::Note | Page::Tags => "Tags, text",
                Page::Keynotes => "Keynotes",
                Page::Print => "Printing",
                Page::Referring => "Find what is where",
                Page::BoxSize => "Section box",
                Page::Paste => "Copy and paste",
                Page::Templates => "View templates",
                Page::Parameters => "Project parameters",
                Page::Globals => "Global parameters",
            };
        }
        if self.matching.is_some() {
            return "Match type";
        }
        if let Some(tool) = &self.tool {
            return about_tool(&self.doc, tool);
        }
        let selected = self.view.selected.first();
        let selected = selected.and_then(|id| self.doc.category(*id).ok());
        selected.map_or("The window", about_category)
    }
}

fn about_tool(doc: &paramaxis_core::Document, tool: &Tool) -> &'static str {
    let of = |id| doc.category(id).map_or("The window", about_category);
    match tool {
        Tool::Wall(_) => "Draw walls",
        Tool::Modify(tool) => match tool.op {
            Op::Array | Op::Scale => "Arrays and pins",
            Op::Fillet => "Other shapes",
            _ => "Change walls",
        },
        Tool::Opening(_) => "Doors, windows",
        Tool::Sketch(sketch) if sketch.settings.through.is_some() => "Openings in roofs and floors",
        Tool::Sketch(sketch) => about_category(sketch.category),
        Tool::Line(tool) => match tool.kind {
            LineKind::Plane => "Reference planes",
            LineKind::Separator => "Rooms",
            LineKind::Divider => "Parts",
            LineKind::Grid | LineKind::Section => "Grids, sections",
        },
        Tool::Level(_) => "Levels",
        Tool::Room(_) => "Rooms",
        Tool::Hole(..) => "Plain wall openings",
        Tool::Dimension(_) => "Dimensions",
        Tool::Tag(_) | Tool::Note(_) => "Tags, text",
        Tool::Through(pick) if pick.dormer => "Dormers",
        Tool::Through(_) => "Openings in roofs and floors",
        Tool::Draft(tool, _) => match tool.kind {
            DraftKind::Roof => "Extruded roof",
            DraftKind::Crop | DraftKind::CropShape | DraftKind::Callout | DraftKind::ScopeBox => {
                "Crops and callouts"
            }
            DraftKind::Matchline | DraftKind::Reference => "Matchlines",
            DraftKind::Item | DraftKind::Row | DraftKind::Insulation => "Details",
            DraftKind::Symbol => "Legends",
            DraftKind::Sign | DraftKind::ScaleBar => "Symbols, scale bars",
            _ => "Detailing",
        },
        Tool::Component(_) => "Furniture, columns, fittings",
        Tool::Stair(_) => "Stairs, ramps",
        Tool::Railing(_) => "Railings",
        Tool::Structure(tool) => of(tool.settings.type_id),
        Tool::Run(_) => "Services",
        Tool::Site(_) => "Site",
        Tool::ModelLine(_) => "Work planes",
        Tool::Eye(tool) if tool.kind == paramaxis_tools::EyeKind::Elevation => "Grids, sections",
        Tool::Eye(_) => "Cameras, walkthroughs",
        Tool::Text(_) => "Model text",
        Tool::Join(_) => "Wall corners",
        Tool::Linework(_) => "Linework",
        Tool::Curtain(_) => "Curtain walls",
        Tool::Group(_) => "Groups, assemblies",
        Tool::Paste(_) => "Copy and paste",
    }
}

fn about_category(category: Category) -> &'static str {
    use Category as C;
    match category {
        C::Walls => "Change walls",
        C::Doors | C::Windows => "Doors, windows",
        C::WallOpenings => "Plain wall openings",
        C::Floors | C::Roofs | C::Ceilings => "Floors, roofs, ceilings",
        C::Shafts => "Shafts",
        C::Rooms | C::RoomSeparation => "Rooms",
        C::Areas | C::AreaBoundaries => "Area plans",
        C::Stairs | C::Ramps => "Stairs, ramps",
        C::Railings => "Railings",
        C::WallSweeps | C::WallReveals => "Wall sweeps, reveals",
        C::Soffits => "Soffits",
        C::Fascias | C::Gutters | C::SlabEdges => "Fascias, gutters, slab edges",
        C::StructuralFraming
        | C::StructuralColumns
        | C::BeamSystems
        | C::Trusses
        | C::Foundations
        | C::Rebar
        | C::Connections => "Structure",
        C::Ducts | C::Pipes | C::CableTrays | C::Conduits => "Services",
        C::Topography | C::Mass | C::PropertyLines | C::PathsOfTravel => "Site",
        C::Parts => "Parts",
        C::Lines => "Work planes",
        C::ModelText => "Model text",
        C::ReferencePlanes => "Reference planes",
        C::Grids | C::Sections => "Grids, sections",
        C::Levels => "Levels",
        C::Dimensions => "Dimensions",
        C::Tags | C::TextNotes => "Tags, text",
        C::DetailLines | C::FilledRegions | C::SpotElevations => "Detailing",
        C::DetailItems => "Details",
        C::Symbols => "Symbols, scale bars",
        C::Links => "Links",
        C::ImportedDrawings | C::PointClouds => "Linked drawings",
        C::Views | C::Sheets | C::Schedules => "Sorting the browser",
        _ => "Furniture, columns, fittings",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every topic that something leads to has to be in the readme by that name.
    #[test]
    fn everything_leads_to_a_topic_there_is() {
        let has = |topic: &str| TOPICS.iter().any(|(name, _)| *name == topic);
        for category in Category::ALL {
            assert!(has(about_category(*category)), "{category:?}");
        }
        // The rest are plain words in this file, between a `=>` or `return` and
        // the end of a line.
        let source = include_str!("help.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let named = source.lines().filter_map(|line| {
            let line = line.trim();
            let said = line.split_once("=> \"").or(line.split_once("return \""))?;
            said.1.split_once('"').map(|(topic, _)| topic)
        });
        let named: Vec<_> = named.collect();
        assert!(named.len() > 50);
        for topic in named {
            assert!(has(topic), "{topic}");
        }
        for (name, says) in TOPICS.iter() {
            assert_eq!(says.matches('`').count() % 2, 0, "{name}");
        }
    }

    #[test]
    fn the_notes_of_this_version_are_shown() {
        let new = whats_new();
        assert!(new.len() > 5, "{new:?}");
        assert!(new[0].starts_with("The first version"), "{new:?}");
        let modelling = new.iter().find(|l| l.starts_with("- Modelling."));
        let modelling = modelling.expect("a point of its own");
        assert!(
            modelling.ends_with("families drawn in Paramaxis."),
            "{modelling}"
        );
        assert!(
            new.iter()
                .all(|l| !l.contains("**") && !l.starts_with("##"))
        );
    }

    #[test]
    fn pictures_are_of_topics_that_there_are() {
        for (topic, _) in PICTURES {
            assert!(TOPICS.iter().any(|(name, _)| *name == topic), "{topic}");
            let shown = picture(topic).expect("it can be read");
            assert!(matches!(
                shown,
                iced::widget::image::Handle::Rgba { width: 100.., .. }
            ));
        }
        assert!(picture("Levels").is_none());
    }

    #[test]
    fn notices_are_found_by_name_or_licence() {
        let mut help = Help::about("Levels");
        assert_eq!(help.noticed().len(), notices::EACH.len());
        help.search = "mpl-2.0".into();
        let found = help.noticed();
        assert!(found.iter().any(|(_, n)| n.name.starts_with("acadrust ")));
        assert!(found.iter().all(|(_, n)| n.licence.contains("MPL")));
    }

    #[test]
    fn searching_finds_names_before_mentions() {
        let mut help = Help::about("Levels");
        help.search = "Levels".into();
        assert_eq!(help.found()[0].0, "Levels");
        help.search.clear();
        assert_eq!(help.found()[0].0, "Levels");
        assert_eq!(help.found().len(), TOPICS.len());
        help.search = "level".into();
        assert!(help.found().len() > 1);
        help.search = "gable FL".into();
        assert!(help.found().iter().any(|(n, _)| n.starts_with("Floors")));
        help.search = "zeppelin".into();
        assert!(help.found().is_empty());
    }
}
