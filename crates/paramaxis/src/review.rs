//! The dialogs that look for trouble, and that share a project out.

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, FillPortion};
use paramaxis_core::{
    Analysis, Branches, BuildingModel, Category, Clash, Climate, ConcreteGrade, Document,
    ElementId, EnergyModel, EnergySettings, EnergyYear, Fault, Grade, Joints, LoadDirection,
    LoadKind, MemberCheck, MemberRules, RoomLoad, Setting, Side, TimberGrade, Unsound,
};

use crate::dialog::{self, action};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Clashes,
    Faults,
    /// Flow and pressure in each system.
    Flows,
    Panels,
    /// Every column drawn against the levels.
    Columns,
    /// Heating and cooling for each room.
    Loads,
    /// The energy model, and what it needs in a year.
    Energy,
    /// Loads on the structure, and what they do.
    Frame,
    /// What elevations, sections and the 3D view show.
    Shown,
    /// Linked projects, and copies that no longer match them.
    Links,
    /// Which layers of an imported drawing show.
    DrawingLayers,
    Worksets,
    /// Earlier versions of the central file.
    Backups,
    /// A property line from its sides.
    Bearings,
    /// Where the project is in the world.
    Coordinates,
    /// How the browser is sorted.
    Browsing,
    /// What lines are drawn on.
    WorkPlane,
    /// Where the sun is.
    Sun,
    ModelText,
    Note,
    /// Which views something is in.
    Referring,
    /// How large the section box is.
    BoxSize,
    /// Which levels to put copies on.
    Paste,
    Templates,
    Parameters,
    Globals,
    Materials,
    ColorSchemes,
    /// The project's own patterns.
    Patterns,
    /// How much plans show at each scale.
    Detail,
    /// Choosing views of another project to bring in.
    Bring,
    Standards,
    /// How rooms are measured, and the ways of dividing up areas.
    Measuring,
    /// Ways of writing DWG and DXF files.
    CadSetups,
    /// Tagging everything that has no tag.
    Tags,
    Underlay,
    Ifc,
    Styles,
    LinePatterns,
    LineWeights,
    /// What is selected, drawn otherwise in one view.
    ElementGraphics,
    /// What nothing uses, to take out.
    Purge,
    /// The keys typed for commands.
    Shortcuts,
    Revisions,
    /// Choosing one, and the file that they are from.
    Keynotes,
    Print,
}

/// What the dialogs remember, whether or not one is open.
#[derive(Debug, Clone)]
pub struct Review {
    pub page: Option<Page>,
    /// What is compared with what.
    pub sides: [BTreeSet<Category>; 2],
    /// `None` until it has been looked for.
    pub clashes: Option<Vec<Clash>>,
    pub faults: Vec<Fault>,
    pub flows: Vec<Branches>,
    /// The view whose categories are being chosen. `None` is the 3D view.
    pub shown: Option<Side>,
    /// What is typed for the climate, in the order of [`FIELDS`].
    pub climate: Vec<String>,
    /// The same for the energy model, in the order of [`ENERGY`] and then the
    /// temperatures and sunshine of each month.
    pub energy: Vec<String>,
    /// The energy model as it is now, if the project has one.
    pub year: Option<(EnergyModel, EnergyYear)>,
    pub loads: Vec<RoomLoad>,
    pub frame: FrameDraft,
    /// What goes in the log with the next synchronising.
    pub comment: String,
    pub user: String,
    pub workset: String,
    pub backups: Vec<std::path::PathBuf>,
    pub bearings: crate::bearings::Draft,
    /// The imported drawing whose layers are being chosen.
    pub drawing: Option<ElementId>,
    pub browsing: crate::browsing::Draft,
    pub plane: crate::work_plane::Draft,
    pub sun: crate::sun::Draft,
    pub text: crate::model_text::Draft,
    pub note: crate::notes::Draft,
    pub referring: crate::referring::Draft,
    pub box_size: crate::box_size::Draft,
    pub coordinates: crate::coordinates::Draft,
    pub pasting: crate::pasting::Draft,
    pub templates: crate::templates::Draft,
    pub materials: crate::materials::Draft,
    pub colors: crate::color_schemes::Draft,
    pub patterns: crate::patterns::Draft,
    pub detail: crate::detail_levels::Draft,
    pub bring: crate::bring::Draft,
    pub standards: crate::standards::Draft,
    pub underlay: crate::underlay::Draft,
    pub measuring: crate::measuring::Draft,
    pub cad: crate::cad_setups::Draft,
    pub tags: crate::tag_all::Draft,
    pub parameters: crate::project_parameters::Draft,
    pub globals: crate::global_parameters::Draft,
    pub ifc: crate::ifc_export::Draft,
    pub styles: crate::object_styles::Draft,
    pub line_patterns: crate::line_patterns::Draft,
    pub line_weights: crate::line_weights::Draft,
    pub element_graphics: crate::element_graphics::Draft,
    pub purge: crate::purge::Draft,
    pub shortcuts: crate::shortcuts::Draft,
    pub revisions: crate::revisions::Draft,
    pub keynotes: crate::keynotes::Draft,
    pub print: crate::print::Draft,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Browsing(crate::browsing::Message),
    WorkPlane(crate::work_plane::Message),
    Sun(crate::sun::Message),
    Materials(crate::materials::Message),
    ColorSchemes(crate::color_schemes::Message),
    Patterns(crate::patterns::Message),
    Detail(crate::detail_levels::Message),
    Bring(crate::bring::Message),
    Standards(crate::standards::Message),
    Measuring(crate::measuring::Message),
    Cad(crate::cad_setups::Message),
    Tags(crate::tag_all::Message),
    Parameters(crate::project_parameters::Message),
    Globals(crate::global_parameters::Message),
    Underlay(crate::underlay::Message),
    Ifc(crate::ifc_export::Message),
    Styles(crate::object_styles::Message),
    LinePatterns(crate::line_patterns::Message),
    LineWeights(crate::line_weights::Message),
    ElementGraphics(crate::element_graphics::Message),
    Purge(crate::purge::Message),
    Shortcuts(crate::shortcuts::Message),
    Revisions(crate::revisions::Message),
    Keynotes(crate::keynotes::Message),
    Print(crate::print::Message),
    ModelText(crate::model_text::Message),
    Note(crate::notes::Message),
    Referring(crate::referring::Message),
    BoxSize(crate::box_size::Message),
    Coordinates(crate::coordinates::Message),
    Paste(crate::pasting::Message),
    Templates(crate::templates::Message),
    Compare(usize, Category, bool),
    Look,
    Show(Vec<ElementId>),
    Export,
    ExportFlows,
    ExportPanels,
    Climate(usize, String),
    WorkOutLoads,
    Energy(usize, String),
    /// Makes an energy model, or brings its settings up to date.
    CreateEnergy,
    DeleteEnergy,
    ExportEnergy,
    ExportGbxml,
    Frame(FrameMessage),
    ExportFrame,
    /// Chooses which view to set up.
    Choose(Option<Side>),
    ShowCategory(Category, bool),
    /// Gives every upright view what the chosen one has.
    SameEverywhere,
    /// Asks for a project to link.
    Link,
    Linked(Option<std::path::PathBuf>),
    ReloadLinks,
    OpenLinks,
    DrawingLayers(ElementId),
    ShowLayer(ElementId, String, bool),
    CopyDatums(ElementId),
    /// Puts a link where its coordinates say, or takes them for this project.
    PlaceBySurvey(ElementId),
    TakeSurvey(ElementId),
    Unlink(ElementId),
    Accept(ElementId),
    AcceptAll,
    /// Stops watching a copy.
    Unwatch(ElementId),
    ExportLoads,
    /// Writes the flows found on the runs.
    SetFlows,
    Comment(String),
    User(String),
    Workset(String),
    Bearings(crate::bearings::Message),
    DrawBearings,
    AddWorkset,
    /// Gives the active workset the name typed.
    RenameWorkset,
    Work(ElementId),
    /// Puts what is selected in a workset.
    Assign(ElementId),
    /// Keeps a workset to oneself, or gives it up.
    Claim(ElementId, bool),
    Share,
    Copy,
    Synchronise,
    /// Keeps what is selected until the next synchronising.
    Borrow,
    /// Leaves a workset out of everything shown, or brings it back.
    CloseWorkset(ElementId, bool),
    ListBackups,
    OpenBackup(std::path::PathBuf),
    Reload,
    Close,
}

/// What is typed and chosen about loads on the structure.
#[derive(Debug, Clone)]
pub struct FrameDraft {
    pub joints: Joints,
    pub rules: MemberRules,
    pub case: Option<ElementId>,
    pub direction: LoadDirection,
    /// At a point rather than all along.
    pub point: bool,
    pub force: String,
    /// How far along, in hundredths.
    pub at: String,
    pub combination: String,
    pub factors: String,
    /// The combination whose results are listed.
    pub shown: Option<ElementId>,
    pub analysis: Option<Analysis>,
}

impl Default for FrameDraft {
    fn default() -> Self {
        Self {
            joints: Joints::default(),
            rules: MemberRules::default(),
            case: None,
            direction: LoadDirection::Down,
            point: false,
            force: "5".into(),
            at: "50".into(),
            combination: String::new(),
            factors: String::new(),
            shown: None,
            analysis: None,
        }
    }
}

impl FrameDraft {
    pub fn kind(&self) -> Option<LoadKind> {
        let number = |t: &str| t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let force = number(&self.force)?;
        Some(match self.point {
            true => LoadKind::Point {
                force,
                at: number(&self.at)? / 100.0,
            },
            false => LoadKind::Spread(force),
        })
    }
}

#[derive(Debug, Clone)]
pub enum FrameMessage {
    BeamsPinned(bool),
    FeetFixed(bool),
    Grade(Grade),
    Concrete(ConcreteGrade),
    Timber(TimberGrade),
    Restrained(bool),
    Case(ElementId),
    Direction(LoadDirection),
    Point(bool),
    Force(String),
    At(String),
    /// Puts the load on what is selected.
    Add,
    Remove(ElementId),
    Combination(String),
    Factors(String),
    SetCombination,
    /// Adds a load case with the name typed for a combination.
    AddCase,
    Show(ElementId),
    WorkOut,
}

/// How many results are listed. More would only be scrolled past.
const SHOWN: usize = 300;

/// That results are only indicative, where it is seen first.
fn indicative<'a>(label: &'static str) -> Element<'a, Message> {
    text(label).size(12).style(text::warning).into()
}

/// The same at the top of a report.
fn indicative_html(label: &str) -> String {
    format!("<p class=\"indicative\"><b>{}</b></p>\n", safe(label))
}

fn faint<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(label).size(11).style(text::secondary).into()
}

/// What to call something in a list.
pub fn title(doc: &Document, id: ElementId) -> String {
    let category = doc.category(id).map_or("", Category::name);
    let kind = doc.type_of(id).and_then(|t| doc.name(t));
    format!("{category} : {} : {id}", kind.unwrap_or_default())
}

/// Clashes by the two categories in them.
fn grouped<'a>(
    doc: &Document,
    clashes: &'a [Clash],
) -> BTreeMap<[&'static str; 2], Vec<&'a Clash>> {
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for clash in clashes {
        let mut names = clash
            .pair
            .map(|id| doc.category(id).map_or("", Category::name));
        names.sort_unstable();
        groups.entry(names).or_default().push(clash);
    }
    groups
}

fn safe(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The start of a page for a browser.
fn page(heading: &str) -> String {
    let heading = safe(heading);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <title>{heading}</title><style>body{{font:14px sans-serif;margin:2em}}\
         td,th{{border:1px solid #ccc;padding:4px 8px;text-align:left}}\
         table{{border-collapse:collapse}}\
         .indicative{{border:2px solid #c80;background:#fff4dd;padding:8px 12px}}</style></head><body>\n<h1>{heading}</h1>\n"
    )
}

fn table(headings: &[&str], rows: impl Iterator<Item = Vec<String>>) -> String {
    let headings = headings.iter().map(|h| format!("<th>{h}</th>"));
    let mut table = format!("<table><tr>{}</tr>\n", headings.collect::<String>());
    for row in rows {
        let cells = row.iter().map(|c| format!("<td>{}</td>", safe(c)));
        table += &format!("<tr>{}</tr>\n", cells.collect::<String>());
    }
    table + "</table>\n"
}

/// The clashes as a page for a browser.
pub fn report(doc: &Document, project: &str, when: &str, clashes: &[Clash]) -> String {
    let mut out = page(&format!("Clashes in {project}"));
    out += &format!("<p>{} found, {}.</p>\n", clashes.len(), safe(when));
    for ([a, b], clashes) in grouped(doc, clashes) {
        out += &format!("<h2>{a} and {b}</h2>\n");
        let rows = clashes.into_iter().map(|clash| {
            let [first, second] = clash.pair.map(|id| title(doc, id));
            vec![
                first,
                second,
                format!("{:.0}", clash.at.x),
                format!("{:.0}", clash.at.y),
                format!("{:.0}", clash.elevation),
                format!("{:.4}", clash.volume / 1e9),
            ]
        });
        out += &table(
            &[
                "First",
                "Second",
                "x (mm)",
                "y (mm)",
                "Elevation (mm)",
                "Overlap (m³)",
            ],
            rows,
        );
    }
    out + "</body></html>\n"
}

/// What a set of runs is called: its system, and what drives it.
fn branches_title(doc: &Document, branches: &Branches) -> String {
    let system = doc.name(branches.system).unwrap_or_default();
    match branches.source {
        Some(source) => format!("{system} from {}", title(doc, source)),
        None => format!("{system}, {} runs", branches.runs.len()),
    }
}

/// Flow and pressure, with every section on the way to the worst place.
pub fn flow_report(doc: &Document, project: &str, when: &str, flows: &[Branches]) -> String {
    let mut out = page(&format!("Flow and pressure in {project}"));
    out += &format!(
        "<p>{}. Friction is by the Darcy-Weisbach formula, and fittings by typical \
         coefficients. The height that water is raised is not included, nor is the \
         pressure that equipment needs unless it has a Pressure Drop.</p>\n",
        safe(when)
    );
    for branches in flows {
        out += &format!("<h2>{}</h2>\n", safe(&branches_title(doc, branches)));
        if let Some(problem) = branches.problem {
            out += &format!("<p>Not worked out: {problem}.</p>\n");
            continue;
        }
        out += &format!(
            "<p>{:.2} L/s in all, losing {:.1} Pa on the way to the worst place.</p>\n",
            branches.flow(),
            branches.loss()
        );
        let rows = branches.terminals.iter().map(|t| {
            vec![
                title(doc, t.element),
                format!("{:.2}", t.flow),
                format!("{:.1}", t.loss),
            ]
        });
        out += &table(&["Terminal", "Flow (L/s)", "Pressure lost (Pa)"], rows);
        if let Some(worst) = branches.terminals.first() {
            out += "<h3>The way to the worst</h3>\n";
            let rows = branches.way_to(worst).into_iter().map(|i| {
                let s = &branches.sections[i];
                vec![
                    title(doc, s.run),
                    format!("{:.2}", s.length / 1000.0),
                    format!("{:.2}", s.flow),
                    format!("{:.2}", s.velocity),
                    format!("{:.1}", s.friction),
                    format!("{:.1}", s.fitting),
                ]
            });
            out += &table(
                &[
                    "Run",
                    "Length (m)",
                    "Flow (L/s)",
                    "Velocity (m/s)",
                    "Friction (Pa)",
                    "Fittings (Pa)",
                ],
                rows,
            );
        }
    }
    out + "</body></html>\n"
}

/// What each panel feeds, as a page for a browser.
pub fn panel_report(doc: &Document, project: &str, when: &str) -> String {
    let mut out = page(&format!("Panel schedules for {project}"));
    out += &format!(
        "<p>{}. Currents are at 230 V, single phase.</p>\n",
        safe(when)
    );
    for (panel, rows) in doc.panels() {
        out += &format!("<h2>{}</h2>\n", safe(&title(doc, panel)));
        let total: f64 = rows.iter().map(|r| r.load).sum();
        let rows = rows.iter().map(|r| {
            vec![
                r.number.to_string(),
                r.feeds.clone(),
                format!("{:.0}", r.load),
                format!("{:.1}", r.amps),
                format!("{:.0}", r.rating),
            ]
        });
        out += &table(
            &["Circuit", "Feeds", "Load (VA)", "Current (A)", "Rating (A)"],
            rows,
        );
        out += &format!("<p>{total:.0} VA in all, {:.1} A.</p>\n", total / 230.0);
    }
    out + "</body></html>\n"
}

/// A name for a number in a [`Climate`], and where it is.
type Field = (&'static str, fn(&mut Climate) -> &mut f64);

/// What the user can change about the climate.
pub const FIELDS: [Field; 12] = [
    ("Winter outside, °C", |c| &mut c.winter_outside),
    ("Winter inside, °C", |c| &mut c.winter_inside),
    ("Summer outside, °C", |c| &mut c.summer_outside),
    ("Summer inside, °C", |c| &mut c.summer_inside),
    ("Air changes an hour", |c| &mut c.air_changes),
    ("People and equipment, W/m²", |c| &mut c.gains),
    ("Wall U-value, W/m²K", |c| &mut c.wall),
    ("Window U-value, W/m²K", |c| &mut c.window),
    ("Door U-value, W/m²K", |c| &mut c.door),
    ("Roof U-value, W/m²K", |c| &mut c.roof),
    ("Ground floor U-value, W/m²K", |c| &mut c.floor),
    ("Share of sun through glass", |c| &mut c.solar_share),
];

/// The same for an energy model, beyond what the climate has.
type EnergyField = (&'static str, fn(&mut EnergySettings) -> &mut f64);

pub const ENERGY: [EnergyField; 8] = [
    ("Latitude, °", |s| &mut s.latitude),
    ("Longitude, °", |s| &mut s.longitude),
    ("True north, ° clockwise", |s| &mut s.north),
    ("Hours in use a week", |s| &mut s.hours),
    ("Air changes when empty", |s| &mut s.leakage),
    ("Heat stored, kJ/m²K", |s| &mut s.storage),
    ("Heating efficiency", |s| &mut s.heating_efficiency),
    ("Cooling efficiency", |s| &mut s.cooling_efficiency),
];

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A number for each month, as typed in one line.
fn twelve(name: &str, typed: &str) -> Result<[f64; 12], String> {
    let parts = typed.split([' ', ',', ';']).filter(|p| !p.is_empty());
    let read: Option<Vec<f64>> = parts.map(|p| p.parse().ok()).collect();
    let read = read.and_then(|v| <[f64; 12]>::try_from(v).ok());
    read.ok_or_else(|| format!("{name} needs twelve numbers, from January"))
}

/// The energy model and its year, as a page for a browser.
pub fn energy_report(
    doc: &Document,
    project: &str,
    when: &str,
    settings: &EnergySettings,
    (model, year): &(EnergyModel, EnergyYear),
) -> String {
    let mut out = page(&format!("Energy in {project}"));
    out += &indicative_html(paramaxis_core::indicative::ENERGY);
    out += &format!(
        "<p>{}. An estimate by the monthly method of ISO 13790, for comparing designs early \
         on. It is not a simulation and not for showing that rules are met. Shading, \
         thermal bridges, hot water and lighting are not counted.</p>\n",
        safe(when)
    );
    let mut settings = *settings;
    let mut assumed: Vec<Vec<String>> = vec![];
    for (name, field) in &FIELDS {
        assumed.push(vec![
            (*name).into(),
            field(&mut settings.climate).to_string(),
        ]);
    }
    for (name, field) in &ENERGY {
        assumed.push(vec![(*name).into(), field(&mut settings).to_string()]);
    }
    out += &table(&["Assumed", "Value"], assumed.into_iter());
    out += "<h2>Envelope</h2>\n";
    let names = ["Walls", "Glass", "Doors", "Roofs", "Floors"];
    let areas = names.iter().zip(model.envelope());
    out += &table(
        &["Part", "Area (m²)"],
        areas.map(|(n, a)| vec![(*n).to_string(), format!("{a:.1}")]),
    );
    out += "<h2>Months</h2>\n";
    let rows = year.months.iter().enumerate().map(|(i, m)| {
        let watts = [m.loss, m.sun, m.inside, m.heating, m.cooling].map(|v| format!("{v:.0}"));
        let given = [settings.temperatures[i], settings.sunshine[i]].map(|v| format!("{v:.1}"));
        let first = std::iter::once(MONTHS[i].to_string());
        first.chain(given).chain(watts).collect()
    });
    out += &table(
        &[
            "Month",
            "Outside (°C)",
            "Sun on the level (kWh/m² a day)",
            "Lost (kWh)",
            "Sun (kWh)",
            "Inside gains (kWh)",
            "Heating (kWh)",
            "Cooling (kWh)",
        ],
        rows,
    );
    out += "<h2>Spaces</h2>\n";
    let rows = year.spaces.iter().map(|(room, heating, cooling)| {
        let space = model.spaces.iter().find(|s| s.room == *room);
        let name = space.map_or_else(|| title(doc, *room), |s| s.name.clone());
        let area = space.map_or(0.0, |s| s.area);
        vec![
            name,
            format!("{area:.1}"),
            format!("{heating:.0}"),
            format!("{cooling:.0}"),
        ]
    });
    out += &table(
        &["Space", "Area (m²)", "Heating (kWh)", "Cooling (kWh)"],
        rows,
    );
    out += &format!("<p>{}</p>\n", safe(&energy_summary(&settings, model, year)));
    out + "</body></html>\n"
}

fn energy_summary(settings: &EnergySettings, model: &EnergyModel, year: &EnergyYear) -> String {
    let area: f64 = model.spaces.iter().map(|s| s.area).sum();
    let (heating, cooling) = (year.heating(), year.cooling());
    let bought = heating / settings.heating_efficiency + cooling / settings.cooling_efficiency;
    format!(
        "In a year: heating {heating:.0} kWh and cooling {cooling:.0} kWh, for which {bought:.0} \
         kWh is bought, or {:.0} kWh/m².",
        bought / area.max(1e-9)
    )
}

/// What a room is called, with its number.
fn room_title(doc: &Document, load: &RoomLoad) -> String {
    let value = |b| {
        let room = load.room?;
        match doc.parameter(room, b).ok()?.value? {
            paramaxis_core::Value::Text(text) => Some(text),
            _ => None,
        }
    };
    let [number, name] = [
        paramaxis_core::BuiltIn::Number,
        paramaxis_core::BuiltIn::Name,
    ]
    .map(value);
    format!(
        "{} {}",
        number.unwrap_or_default(),
        name.unwrap_or_default()
    )
}

/// Heating and cooling for each room, as a page for a browser.
pub fn load_report(
    doc: &Document,
    project: &str,
    when: &str,
    climate: &Climate,
    loads: &[RoomLoad],
) -> String {
    let mut out = page(&format!("Heating and cooling in {project}"));
    out += &indicative_html(paramaxis_core::indicative::LOADS);
    out += &format!(
        "<p>{}. A steady-state estimate, for early sizing only: nothing warms up or cools \
         down, every room has its most sun at once, and neither thermal bridges nor \
         unheated neighbours are counted.</p>\n",
        safe(when)
    );
    let mut climate = *climate;
    let settings = FIELDS
        .iter()
        .map(|(name, field)| vec![(*name).to_string(), field(&mut climate).to_string()]);
    out += &table(&["Assumed", "Value"], settings);
    out += "<h2>Rooms</h2>\n";
    let whole = |v: f64| format!("{v:.0}");
    let rows = loads.iter().map(|l| {
        let areas = [l.area, l.walls, l.windows, l.doors, l.roof, l.floor];
        let watts = [
            l.fabric,
            l.air,
            l.heating(),
            l.warm_fabric,
            l.warm_air,
            l.sun,
            l.gains,
            l.cooling(),
        ];
        let areas = areas.map(|v| format!("{v:.1}")).into_iter();
        let cells = areas.chain(watts.map(whole));
        std::iter::once(room_title(doc, l)).chain(cells).collect()
    });
    out += &table(
        &[
            "Room",
            "Area (m²)",
            "Outside wall (m²)",
            "Window (m²)",
            "Door (m²)",
            "Roof (m²)",
            "Ground floor (m²)",
            "Fabric loss (W)",
            "Air loss (W)",
            "Heating (W)",
            "Fabric gain (W)",
            "Air gain (W)",
            "Sun (W)",
            "Inside gains (W)",
            "Cooling (W)",
        ],
        rows,
    );
    let total = |of: fn(&RoomLoad) -> f64| loads.iter().map(of).sum::<f64>() / 1000.0;
    out += &format!(
        "<p>In all: heating {:.1} kW, cooling {:.1} kW.</p>\n",
        total(RoomLoad::heating),
        total(RoomLoad::cooling)
    );
    out + "</body></html>\n"
}

/// What a load is, in words.
fn load_text(doc: &Document, load: &paramaxis_core::Load) -> String {
    let case = doc.name(load.case).unwrap_or_default();
    let way = load.direction.name().to_lowercase();
    let is_bay = doc.category(load.member) == Ok(Category::BeamSystems);
    match load.kind {
        LoadKind::Spread(v) if is_bay => format!("{case}: {v} kN/m² {way}"),
        LoadKind::Spread(v) => format!("{case}: {v} kN/m {way}"),
        LoadKind::Point { force, at } => {
            format!("{case}: {force} kN {way}, {:.0}% along", at * 100.0)
        }
    }
}

const CAUTION: &str = "Linear elastic forces, for early sizing. Steel I and hollow sections are \
                       checked by EN 1993-1-1, and solid concrete with rebar by EN 1992-1-1, \
                       rectangular timber by EN 1995-1-1, and simple connections by EN 1993-1-8, with \
                       the UK annexes. An engineer must confirm it.";

/// Forces in every member under every combination, as a page for a browser.
pub fn frame_report(
    doc: &Document,
    project: &str,
    when: &str,
    (joints, rules): (&Joints, &MemberRules),
    analysis: &Analysis,
) -> String {
    let mut out = page(&format!("Structural analysis of {project}"));
    out += &indicative_html(paramaxis_core::indicative::STRUCTURE);
    out += &format!("<p>{}. {CAUTION}</p>\n", safe(when));
    out += &format!(
        "<p>Beams are taken as {} at their ends, and columns as {} at their feet.</p>\n",
        if joints.beams_pinned {
            "pinned"
        } else {
            "rigidly joined"
        },
        if joints.feet_fixed { "fixed" } else { "pinned" },
    );
    out += &format!(
        "<p>Concrete is taken as {} with B500 bars, timber as dry {} and steel as {}, with beams {} along their length and every member free to \
         buckle over the whole of its own. Use is the share of its strength that is needed; \
         over 100% fails. Plates are taken as S275 with grade 8.8 bolts. Welds, sag, cracking and fire are not checked.</p>\n",
        rules.concrete.name(),
        rules.timber.name(),
        rules.steel.grade.name(),
        if rules.steel.restrained {
            "held from twisting"
        } else {
            "not held"
        },
    );
    for Unsound { members, problem } in &analysis.unsound {
        let names: Vec<_> = members.iter().map(|m| title(doc, *m)).collect();
        out += &format!(
            "<p><b>Not worked out:</b> {problem}. {}</p>\n",
            safe(&names.join("; "))
        );
    }
    out += "<h2>Loads</h2>\n";
    let loads = doc.loads().into_iter();
    let rows = loads.map(|(_, l)| vec![title(doc, l.member), load_text(doc, l)]);
    out += &table(&["Member", "Load"], rows);
    for result in &analysis.results {
        let combinations = doc.combinations();
        let mut found = combinations
            .iter()
            .filter(|(id, _)| *id == result.combination);
        let Some((_, combination)) = found.next() else {
            continue;
        };
        out += &format!(
            "<h2>{}: {}</h2>\n",
            safe(&combination.name),
            safe(&doc.combination_text(combination))
        );
        let checks = doc.check_strength(result, rules);
        let rows = result.members.iter().zip(checks).map(|(m, check)| {
            vec![
                title(doc, m.element),
                format!("{:.2}", m.length / 1000.0),
                format!("{:.1}", m.moment),
                format!("{:.1}", m.minor_moment),
                format!("{:.1}", m.shear),
                format!("{:.1} / {:.1}", m.axial[0], m.axial[1]),
                format!("{:.0}", m.stress),
                format!("{:.1}", m.sag),
                format!("{:.1}", m.moved),
                check_text(check),
            ]
        });
        out += &table(
            &[
                "Member",
                "Length (m)",
                "Moment (kNm)",
                "Minor moment (kNm)",
                "Shear (kN)",
                "Push / pull (kN)",
                "Stress (N/mm²)",
                "Sag (mm)",
                "Moved (mm)",
                "Use",
            ],
            rows,
        );
        let checks = doc.check_connections(result, joints, rules);
        if !checks.is_empty() {
            out += "<h3>Connections</h3>\n";
            let rows = checks.into_iter().map(|(id, member, check)| {
                vec![title(doc, id), title(doc, member), check_text(check)]
            });
            out += &table(&["Connection", "On", "Use"], rows);
        }
        out += "<h3>Held up by</h3>\n";
        let rows = result.reactions.iter().map(|r| {
            vec![
                title(doc, r.element),
                format!("{:.0}, {:.0}, {:.0}", r.at.x, r.at.y, r.elevation),
                format!("{:.1}", r.force[0]),
                format!("{:.1}", r.force[1]),
                format!("{:.1}", r.force[2]),
            ]
        });
        out += &table(
            &["Member", "At (mm)", "East (kN)", "North (kN)", "Up (kN)"],
            rows,
        );
    }
    out + "</body></html>\n"
}

/// How hard a member is worked, and by what.
fn check_text(check: MemberCheck) -> String {
    match check {
        MemberCheck::Used { share, by } => format!("{:.0}% {by}", share * 100.0),
        MemberCheck::NoBars => "no rebar in it".into(),
        MemberCheck::NotCovered => "not checked".into(),
    }
}

/// An upright view, or the 3D view, by name.
#[derive(Debug, Clone, PartialEq)]
pub struct UprightView(pub Option<Side>, String);

impl std::fmt::Display for UprightView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// What an elevation, section or 3D view goes by.
pub fn side_name(doc: &Document, side: Option<Side>) -> String {
    let found = uprights(doc).into_iter().find(|v| v.0 == side);
    found.map(|v| v.1).unwrap_or_default()
}

pub fn uprights(doc: &Document) -> Vec<UprightView> {
    let sides = paramaxis_core::Facing::ALL.into_iter();
    let sides =
        sides.map(|f| UprightView(Some(Side::Facing(f)), format!("{} elevation", f.name())));
    let sections = doc.sections().into_iter().map(|id| {
        let name = doc.name(id).unwrap_or_default().to_string();
        UprightView(Some(Side::Section(id)), name)
    });
    let named = doc.named_views().into_iter().map(|id| {
        let name = doc.name(id).unwrap_or_default();
        UprightView(Some(Side::Model(id)), format!("3D view: {name}"))
    });
    let model = UprightView(None, "3D view".into());
    std::iter::once(model)
        .chain(named)
        .chain(sides)
        .chain(sections)
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
struct Named(ElementId, String);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn links<'a>(doc: &Document) -> Element<'a, Message> {
    let links = doc.links();
    let drawings = doc.drawings();
    let none = links.is_empty() && drawings.iter().all(|(_, path)| path.is_none());
    let rows = links.into_iter().map(|(id, path)| {
        let loaded = doc.is_linked(id);
        let watched = doc.monitors().iter().filter(|(_, m)| m.link == id).count();
        let scan = doc.cloud(id);
        let is_scan = paramaxis_core::is_cloud(path);
        let state = match loaded {
            true if is_scan => scan.map_or_else(String::new, |c| match c.len() as u64 == c.total {
                true => format!("{} points", c.total),
                false => format!("{} of {} points", c.len(), c.total),
            }),
            false if is_scan => "not loaded, or still being read".into(),
            true => format!("loaded, {watched} copies watched"),
            false => "not found".into(),
        };
        let lost = doc.lost_in_link(id);
        let lost = (!lost.is_empty())
            .then(|| text(format!("Not all as in its file: {}.", lost.join("; "))).size(TEXT_SIZE));
        let row = row![
            cell(path.to_string(), 6),
            cell(state, 3),
            action("Show", Some(Message::Show(vec![id]))),
            action(
                "Copy levels and grids",
                (loaded && !is_scan).then_some(Message::CopyDatums(id))
            ),
            action(
                "Place by survey",
                doc.shares_coordinates(id)
                    .then_some(Message::PlaceBySurvey(id))
            ),
            action(
                "Take its survey",
                doc.survey_of_link(id).map(|_| Message::TakeSurvey(id))
            ),
            action("Remove", Some(Message::Unlink(id))),
        ]
        .spacing(6)
        .align_y(Center);
        column![row, lost].spacing(2).into()
    });
    let drawings = drawings.into_iter().map(|(id, path)| {
        let name = doc.placed_drawing(id).map(|d| d.drawing.name.clone());
        let (shown, state) = match path {
            Some(path) => (path.to_string(), "linked drawing"),
            None => (name.unwrap_or_default(), "imported, not linked"),
        };
        row![
            cell(shown, 6),
            cell(state.into(), 3),
            action("Show", Some(Message::Show(vec![id]))),
            action("Layers…", Some(Message::DrawingLayers(id))),
            action("Remove", Some(Message::Unlink(id))),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    });
    let rows = rows.chain(drawings);
    let drifts = doc.drifts();
    let any = !drifts.is_empty();
    let summary = match any {
        true => "These were copied from a link, and have changed there since.",
        false => "Every watched copy matches what it was copied from.",
    };
    let drifts = drifts.into_iter().map(|d| {
        row![
            cell(d.change, 6),
            action("Accept", Some(Message::Accept(d.monitor))),
            action("Stop watching", Some(Message::Unwatch(d.monitor))),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    });
    column![
        dialog::title("Links", Some(Message::Close), Some(Message::Help)),
        text(match none {
            true =>
                "Projects, IFC models and DWG or DXF drawings can be shown in this one, each at its \
                 own place, and stay in their own files.",
            false => "Links are read again when this project is opened, or on Reload.",
        })
        .size(TEXT_SIZE),
        scrollable(column(rows).spacing(4).padding([0, 14])).height(Fill),
        row![
            action("Link a file…", Some(Message::Link)),
            action("Reload", (!none).then_some(Message::ReloadLinks)),
        ]
        .spacing(6),
        rule::horizontal(1),
        text("Changes to review").size(13).style(text::primary),
        text(summary).size(TEXT_SIZE),
        scrollable(column(drifts).spacing(4).padding([0, 14])).height(Fill),
        row![
            action("Accept all", any.then_some(Message::AcceptAll)),
            space().width(Fill),
            dialog::main("Done", Some(Message::Close)),
        ],
    ]
    .spacing(10)
    .into()
}

fn drawing_layers<'a>(doc: &Document, id: ElementId) -> Element<'a, Message> {
    let Ok(placed) = doc.placed_drawing(id) else {
        return column![
            text("The drawing is not there any more.").size(TEXT_SIZE),
            action("Back", Some(Message::OpenLinks)),
        ]
        .into();
    };
    let layers = placed.drawing.layers.iter().zip(&placed.hidden);
    let rows = layers.map(|(name, hidden)| {
        let layer = name.clone();
        checkbox(!hidden)
            .label(name.clone())
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(move |on| Message::ShowLayer(id, layer.clone(), on))
            .into()
    });
    column![
        dialog::title(
            format!("Layers of {}", placed.drawing.name),
            Some(Message::Close),
            Some(Message::Help)
        ),
        text("Those ticked show in plans.").size(TEXT_SIZE),
        scrollable(column(rows).spacing(6).padding([0, 14])).height(Fill),
        row![
            action("Back", Some(Message::OpenLinks)),
            space().width(Fill),
            dialog::main("Done", Some(Message::Close)),
        ],
    ]
    .spacing(10)
    .into()
}

/// What elevations, sections and 3D views can leave out, as far as there is any.
pub fn upright_categories(doc: &Document, hidden: &BTreeSet<Category>) -> Vec<Category> {
    let solid = |c: &Category| {
        let usual = c.kind() == paramaxis_core::CategoryKind::Model || *c == Category::Links;
        let flat = matches!(
            c,
            Category::Rooms
                | Category::Areas
                | Category::RoomSeparation
                | Category::AreaBoundaries
                | Category::PropertyLines
                | Category::Lines
                | Category::Shafts
                | Category::WallOpenings
        );
        usual && !flat
    };
    let mut used = doc.categories_used();
    // Even if nothing is left of them, so that they can be shown again.
    used.extend(hidden);
    used.into_iter().filter(solid).collect()
}

/// Text in a column of a given share of the width.
fn cell<'a>(shown: String, share: u16) -> Element<'a, Message> {
    text(shown)
        .size(TEXT_SIZE)
        .width(iced::FillPortion(share))
        .into()
}

fn panels<'a>(doc: &Document) -> Element<'a, Message> {
    let panels = doc.panels();
    let none = panels.is_empty();
    let mut rows = column![].spacing(4);
    for (panel, circuits) in panels {
        let load: f64 = circuits.iter().map(|c| c.load).sum();
        let heading = format!("{}: {load:.0} VA, {:.1} A", title(doc, panel), load / 230.0);
        rows = rows.push(text(heading).size(13).style(text::primary));
        for c in circuits {
            rows = rows.push(
                row![
                    cell(format!("Circuit {}", c.number), 2),
                    cell(c.feeds, 6),
                    cell(format!("{:.0} VA", c.load), 2),
                    cell(format!("{:.1} of {:.0} A", c.amps, c.rating), 2),
                ]
                .spacing(8),
            );
        }
    }
    let summary = match none {
        true => {
            "There are no circuits yet. Select a distribution board with devices, and press \
                 Circuit under Systems."
        }
        false => "Currents are at 230 V, single phase.",
    };
    column![
        dialog::title("Panel Schedules", Some(Message::Close), Some(Message::Help)),
        text(summary).size(TEXT_SIZE),
        rule::horizontal(1),
        scrollable(rows.width(Fill).padding([0, 14])).height(Fill),
        row![
            action("Save report…", (!none).then_some(Message::ExportPanels)),
            space().width(Fill),
            dialog::main("Done", Some(Message::Close)),
        ],
    ]
    .spacing(10)
    .into()
}

impl Review {
    pub fn new() -> Self {
        let structure = [
            Category::Walls,
            Category::Floors,
            Category::Ceilings,
            Category::Roofs,
            Category::Soffits,
            Category::StructuralFraming,
            Category::StructuralColumns,
            Category::Foundations,
        ];
        let services = [
            Category::Ducts,
            Category::Pipes,
            Category::CableTrays,
            Category::Conduits,
        ];
        let user = ["USER", "USERNAME"].map(std::env::var);
        Self {
            styles: Default::default(),
            line_patterns: Default::default(),
            line_weights: Default::default(),
            element_graphics: Default::default(),
            purge: Default::default(),
            shortcuts: Default::default(),
            underlay: Default::default(),
            ifc: Default::default(),
            page: None,
            sides: [structure.into(), services.into()],
            clashes: None,
            faults: vec![],
            flows: vec![],
            shown: None,
            climate: vec![],
            energy: vec![],
            year: None,
            loads: vec![],
            frame: FrameDraft::default(),
            comment: String::new(),
            user: user.into_iter().flatten().next().unwrap_or_default(),
            workset: String::new(),
            backups: vec![],
            bearings: Default::default(),
            drawing: None,
            browsing: Default::default(),
            revisions: Default::default(),
            keynotes: Default::default(),
            print: Default::default(),
            sun: crate::sun::Draft::default(),
            text: Default::default(),
            note: Default::default(),
            referring: Default::default(),
            box_size: Default::default(),
            coordinates: Default::default(),
            pasting: Default::default(),
            templates: Default::default(),
            materials: Default::default(),
            colors: Default::default(),
            patterns: Default::default(),
            detail: Default::default(),
            bring: Default::default(),
            measuring: Default::default(),
            cad: Default::default(),
            tags: Default::default(),
            parameters: Default::default(),
            globals: Default::default(),
            standards: Default::default(),
            plane: Default::default(),
        }
    }

    pub fn view<'a>(
        &'a self,
        doc: &'a Document,
        model: &BuildingModel,
        selected: usize,
    ) -> Option<Element<'a, Message>> {
        let contents = match self.page? {
            Page::Clashes => self.clashes(doc),
            Page::Faults => self.faults(doc),
            Page::Flows => self.flows(doc),
            Page::Panels => panels(doc),
            Page::Columns => crate::column_chart::view(doc),
            Page::Loads => self.loads(doc),
            Page::Energy => self.energy_page(doc),
            Page::Frame => self.frame(doc, selected),
            Page::Links => links(doc),
            Page::DrawingLayers => match self.drawing {
                Some(id) => drawing_layers(doc, id),
                None => links(doc),
            },
            Page::Shown => self.shown(doc),
            Page::Worksets => self.worksets(doc, selected),
            Page::Bearings => self.bearings(),
            Page::Backups => self.backups(),
            Page::Browsing => crate::browsing::view(doc, &self.browsing).map(Message::Browsing),
            Page::WorkPlane => crate::work_plane::view(doc, &self.plane).map(Message::WorkPlane),
            Page::Sun => crate::sun::view(doc, &self.sun).map(Message::Sun),
            Page::ColorSchemes => {
                crate::color_schemes::view(doc, &self.colors).map(Message::ColorSchemes)
            }
            Page::Materials => crate::materials::view(doc, &self.materials).map(Message::Materials),
            Page::Patterns => crate::patterns::view(doc, &self.patterns).map(Message::Patterns),
            Page::Detail => crate::detail_levels::view(&self.detail).map(Message::Detail),
            Page::Bring => crate::bring::view(&self.bring).map(Message::Bring),
            Page::Standards => crate::standards::view(&self.standards).map(Message::Standards),
            Page::Measuring => crate::measuring::view(doc, &self.measuring).map(Message::Measuring),
            Page::CadSetups => crate::cad_setups::view(doc, &self.cad).map(Message::Cad),
            Page::Tags => crate::tag_all::view(doc, &self.tags).map(Message::Tags),
            Page::Underlay => crate::underlay::view(doc, &self.underlay).map(Message::Underlay),
            Page::Ifc => crate::ifc_export::view(doc, model, &self.ifc).map(Message::Ifc),
            Page::Styles => crate::object_styles::view(doc, &self.styles).map(Message::Styles),
            Page::LinePatterns => {
                crate::line_patterns::view(doc, &self.line_patterns).map(Message::LinePatterns)
            }
            Page::Revisions => crate::revisions::view(&self.revisions).map(Message::Revisions),
            Page::Keynotes => crate::keynotes::view(doc, &self.keynotes).map(Message::Keynotes),
            Page::Print => crate::print::view(doc, &self.print).map(Message::Print),
            Page::LineWeights => {
                crate::line_weights::view(&self.line_weights).map(Message::LineWeights)
            }
            Page::Shortcuts => column![
                dialog::title(
                    "Keyboard Shortcuts",
                    Some(Message::Close),
                    Some(Message::Help)
                ),
                crate::shortcuts::view(&self.shortcuts).map(Message::Shortcuts),
            ]
            .spacing(12)
            .into(),
            Page::Purge => column![
                dialog::title("Purge Unused", Some(Message::Close), Some(Message::Help)),
                crate::purge::view(&self.purge, doc).map(Message::Purge),
            ]
            .spacing(12)
            .into(),
            Page::ElementGraphics => column![
                dialog::title(
                    "Override Graphics",
                    Some(Message::Close),
                    Some(Message::Help)
                ),
                crate::element_graphics::view(&self.element_graphics, doc)
                    .map(Message::ElementGraphics),
            ]
            .spacing(12)
            .into(),
            Page::ModelText => crate::model_text::view(doc, &self.text).map(Message::ModelText),
            Page::Note => crate::notes::view(doc, &self.note).map(Message::Note),
            Page::Referring => crate::referring::view(doc, &self.referring).map(Message::Referring),
            Page::BoxSize => crate::box_size::view(&self.box_size).map(Message::BoxSize),
            Page::Coordinates => {
                crate::coordinates::view(doc, &self.coordinates).map(Message::Coordinates)
            }
            Page::Paste => crate::pasting::view(doc, &self.pasting).map(Message::Paste),
            Page::Templates => crate::templates::view(doc, &self.templates).map(Message::Templates),
            Page::Globals => {
                crate::global_parameters::view(doc, &self.globals).map(Message::Globals)
            }
            Page::Parameters => {
                crate::project_parameters::view(doc, &self.parameters).map(Message::Parameters)
            }
        };
        // As large as what is in it needs.
        let (width, height) = match self.page? {
            Page::Bearings => (720.0, 420.0),
            Page::WorkPlane => (560.0, 290.0),
            Page::Sun => (640.0, 500.0),
            Page::Materials => (760.0, 560.0),
            Page::ColorSchemes => (860.0, 560.0),
            Page::Patterns => (700.0, 500.0),
            Page::Detail => (560.0, 380.0),
            Page::Bring => (480.0, 480.0),
            Page::Standards => (600.0, 520.0),
            Page::Measuring => (480.0, 440.0),
            Page::CadSetups => (820.0, 640.0),
            Page::Tags => (560.0, 460.0),
            Page::Underlay => (480.0, 330.0),
            Page::Ifc => (500.0, 300.0),
            Page::Styles => (980.0, 640.0),
            Page::LinePatterns => (720.0, 480.0),
            Page::LineWeights => (720.0, 640.0),
            Page::ElementGraphics => (560.0, 330.0),
            Page::Purge => (560.0, 560.0),
            Page::Shortcuts => (720.0, 600.0),
            Page::Revisions => (980.0, 460.0),
            Page::Keynotes => (680.0, 600.0),
            Page::Print => (860.0, 560.0),
            Page::ModelText => (600.0, 400.0),
            Page::Note => (640.0, 540.0),
            Page::Referring => (600.0, 460.0),
            Page::BoxSize => (460.0, 300.0),
            Page::Coordinates => (540.0, 400.0),
            Page::Paste => (420.0, 380.0),
            Page::Templates => (700.0, 520.0),
            Page::Parameters => (700.0, 580.0),
            Page::Globals => (940.0, 500.0),
            Page::Worksets if doc.sharing().is_none() => (560.0, 270.0),
            Page::Shown | Page::Backups => (560.0, 560.0),
            _ => (820.0, 620.0),
        };
        Some(dialog::show(contents, width, height))
    }

    fn clashes<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let solid = |c: &Category| {
            !matches!(
                c,
                Category::Rooms
                    | Category::Areas
                    | Category::WallOpenings
                    | Category::Shafts
                    | Category::RoomSeparation
                    | Category::AreaBoundaries
                    | Category::PropertyLines
                    | Category::Lines
            ) && (c.kind() == paramaxis_core::CategoryKind::Model || *c == Category::Links)
        };
        let side = |i: usize, label| {
            let choices = doc
                .categories_used()
                .into_iter()
                .filter(solid)
                .map(move |c| {
                    checkbox(self.sides[i].contains(&c))
                        .label(c.name())
                        .size(14)
                        .text_size(TEXT_SIZE)
                        .on_toggle(move |on| Message::Compare(i, c, on))
                        .into()
                });
            column![
                text(label).size(TEXT_SIZE),
                scrollable(column(choices).spacing(4).width(Fill)).height(Fill),
            ]
            .spacing(4)
            .width(Fill)
        };
        let mut rows = column![].spacing(4);
        let found = self.clashes.as_deref().unwrap_or_default();
        let mut left = SHOWN;
        for ([a, b], clashes) in grouped(doc, found) {
            if left == 0 {
                break;
            }
            let heading = format!("{a} and {b}: {}", clashes.len());
            rows = rows.push(text(heading).size(13).style(text::primary));
            for clash in clashes.into_iter().take(left) {
                left -= 1;
                let [first, second] = clash.pair.map(|id| title(doc, id));
                rows = rows.push(
                    row![
                        text(first).size(TEXT_SIZE).width(Fill),
                        text(second).size(TEXT_SIZE).width(Fill),
                        action("Show", Some(Message::Show(clash.pair.to_vec()))),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }
        let summary = match &self.clashes {
            None => "Choose what to compare, then look.".into(),
            Some(found) if found.is_empty() => "Nothing clashes.".into(),
            Some(found) if found.len() > SHOWN => {
                format!(
                    "{} clashes. The first {SHOWN} are listed; the report has them all.",
                    found.len()
                )
            }
            Some(found) => format!("{} clashes.", found.len()),
        };
        column![
            dialog::title("Clashes", Some(Message::Close), Some(Message::Help)),
            row![side(0, "Any of these"), side(1, "with any of these")].spacing(16),
            row![
                action("Look for clashes", Some(Message::Look)),
                text(summary).size(TEXT_SIZE),
            ]
            .spacing(10)
            .align_y(Center),
            rule::horizontal(1),
            scrollable(rows.width(Fill).padding([0, 14])).height(FillPortion(2)),
            row![
                action(
                    "Save report…",
                    self.clashes.is_some().then_some(Message::Export)
                ),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close)),
            ],
        ]
        .spacing(10)
        .into()
    }

    fn faults<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let rows = self.faults.iter().take(SHOWN).map(|fault| {
            row![
                text(title(doc, fault.element)).size(TEXT_SIZE).width(Fill),
                text(&fault.problem).size(TEXT_SIZE).width(Fill),
                action("Show", Some(Message::Show(vec![fault.element]))),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        let summary = match self.faults.len() {
            0 => "Every run leads somewhere, and every device has a circuit.".into(),
            1 => "1 thing to look at.".into(),
            n => format!("{n} things to look at."),
        };
        column![
            dialog::title("Check Services", Some(Message::Close), Some(Message::Help)),
            text(summary).size(TEXT_SIZE),
            rule::horizontal(1),
            scrollable(column(rows).spacing(4).padding([0, 14])).height(Fill),
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(10)
        .into()
    }

    fn flows<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let mut rows = column![].spacing(4);
        let mut left = SHOWN;
        for branches in &self.flows {
            let heading = branches_title(doc, branches);
            rows = rows.push(text(heading).size(13).style(text::primary));
            if let Some(problem) = branches.problem {
                let runs = branches.runs.iter().copied().collect();
                rows = rows.push(
                    row![
                        text(format!("Not worked out: {problem}."))
                            .size(TEXT_SIZE)
                            .width(Fill),
                        action("Show", Some(Message::Show(runs))),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
                continue;
            }
            let summary = format!(
                "{:.2} L/s in all, losing {:.1} Pa on the way to the worst place.",
                branches.flow(),
                branches.loss()
            );
            rows = rows.push(text(summary).size(TEXT_SIZE));
            for t in branches.terminals.iter().take(left) {
                left -= 1;
                let mut way: Vec<_> = branches.way_to(t).into_iter().collect();
                way.dedup_by_key(|s| branches.sections[*s].run);
                let mut ids: Vec<_> = way.iter().map(|s| branches.sections[*s].run).collect();
                ids.insert(0, t.element);
                rows = rows.push(
                    row![
                        cell(title(doc, t.element), 6),
                        cell(format!("{:.2} L/s", t.flow), 2),
                        cell(format!("{:.1} Pa", t.loss), 2),
                        action("Show the way", Some(Message::Show(ids))),
                    ]
                    .spacing(8)
                    .align_y(Center),
                );
            }
        }
        let summary = match self.flows.is_empty() {
            true => "There are no ducts or pressurised pipes yet.",
            false => {
                "Equipment with a Flow takes that much; equipment without one drives its system."
            }
        };
        let any = self.flows.iter().any(|b| !b.sections.is_empty());
        column![
            dialog::title(
                "Flow and Pressure",
                Some(Message::Close),
                Some(Message::Help)
            ),
            text(summary).size(TEXT_SIZE),
            rule::horizontal(1),
            scrollable(rows.width(Fill).padding([0, 14])).height(Fill),
            row![
                action("Save report…", any.then_some(Message::ExportFlows)),
                action("Put flows on runs", any.then_some(Message::SetFlows)),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close)),
            ]
            .spacing(6),
        ]
        .spacing(10)
        .into()
    }

    /// Shows the settings that a project has.
    pub fn fill_energy(&mut self, mut settings: EnergySettings) {
        let climate = FIELDS
            .iter()
            .map(|(_, f)| f(&mut settings.climate).to_string());
        self.climate = climate.collect();
        let line = |v: [f64; 12]| v.map(|n| n.to_string()).join(" ");
        let lines = [settings.temperatures, settings.sunshine].map(line);
        let fields = ENERGY.iter().map(|(_, f)| f(&mut settings).to_string());
        self.energy = fields.chain(lines).collect();
    }

    /// The settings of the energy model as typed. The climate is the project's.
    pub fn energy_settings(&self, project: EnergySettings) -> Result<EnergySettings, String> {
        let mut settings = project;
        for ((name, field), typed) in ENERGY.iter().zip(&self.energy) {
            let typed = typed.trim();
            let value = typed.parse::<f64>().ok().filter(|v| v.is_finite());
            *field(&mut settings) =
                value.ok_or_else(|| format!("{typed:?} is no use as {name:?}"))?;
        }
        if let [.., temperatures, sunshine] = &self.energy[..] {
            settings.temperatures = twelve("Outside temperature", temperatures)?;
            settings.sunshine = twelve("Sunshine", sunshine)?;
        }
        match settings.problem() {
            Some(problem) => Err(problem.into()),
            None => Ok(settings),
        }
    }

    fn energy_page<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let input = |i: usize, id: &'static str, width: iced::Length| {
            text_input("", self.energy.get(i).map_or("", String::as_str))
                .id(id)
                .size(TEXT_SIZE)
                .width(width)
                .padding([3, 6])
                .on_input(move |t| Message::Energy(i, t))
                .on_submit(Message::CreateEnergy)
        };
        let mut columns = vec![vec![], vec![]];
        for (i, (name, _)) in ENERGY.iter().enumerate() {
            let field = row![
                text(*name).size(TEXT_SIZE).width(Fill),
                input(i, name, 70.into())
            ];
            columns[i / 4].push(field.spacing(6).align_y(Center).into());
        }
        let columns = columns
            .into_iter()
            .map(|c: Vec<Element<'a, Message>>| column(c).spacing(4).width(Fill).into());
        let months = |i, name: &'static str| {
            row![text(name).size(TEXT_SIZE).width(230), input(i, name, Fill)]
                .spacing(6)
                .align_y(Center)
        };
        let settings = doc.energy();
        let results: Element<'a, Message> = match &self.year {
            None => column![faint(
                "There is no energy model yet. Create one to see what the rooms need in a year."
            )]
            .height(Fill)
            .into(),
            Some((model, year)) => {
                let line = |cells: [String; 6]| row(cells.map(|c| cell(c, 1))).spacing(8).into();
                let headings = ["", "Lost", "Sun", "Inside", "Heating", "Cooling"];
                let mut rows: Vec<Element<'a, Message>> = vec![line(headings.map(String::from))];
                for (name, m) in MONTHS.iter().zip(&year.months) {
                    let [a, b, c, d, e] = [m.loss, m.sun, m.inside, m.heating, m.cooling]
                        .map(|v| format!("{v:.0} kWh"));
                    rows.push(line([(*name).into(), a, b, c, d, e]));
                }
                column![
                    text(energy_summary(&settings, model, year)).size(TEXT_SIZE),
                    faint(format!(
                        "{} spaces and {} surfaces. An estimate for comparing designs, not a simulation.",
                        model.spaces.len(),
                        model.surfaces.len()
                    )),
                    scrollable(column(rows).spacing(3).padding([0, 14])).height(Fill),
                ]
                .spacing(6)
                .height(Fill)
                .into()
            }
        };
        let made = self.year.is_some();
        let create = if made { "Update" } else { "Create" };
        let when = |message: Message| made.then_some(message);
        column![
            dialog::title("Energy Model", Some(Message::Close), Some(Message::Help)),
            indicative(paramaxis_core::indicative::ENERGY),
            row(columns).spacing(24),
            months(ENERGY.len(), "Outside each month, °C"),
            months(ENERGY.len() + 1, "Sun on level ground, kWh/m² a day"),
            faint("Temperatures inside, gains and U-values are those of Heating and cooling."),
            row![
                action(create, Some(Message::CreateEnergy)),
                action("Delete model", when(Message::DeleteEnergy)),
            ]
            .spacing(8),
            rule::horizontal(1),
            results,
            row![
                action("Save report…", when(Message::ExportEnergy)),
                action("Export gbXML…", when(Message::ExportGbxml)),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close)),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .into()
    }

    /// The climate as typed.
    pub fn climate(&self) -> Result<Climate, String> {
        let mut climate = Climate::default();
        for ((name, field), typed) in FIELDS.iter().zip(&self.climate) {
            let typed = typed.trim();
            let value = typed.parse::<f64>().ok().filter(|v| v.is_finite());
            *field(&mut climate) =
                value.ok_or_else(|| format!("{typed:?} is no use as {name:?}"))?;
        }
        match climate.problem() {
            Some(problem) => Err(problem.into()),
            None => Ok(climate),
        }
    }

    fn loads<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let fields = FIELDS.iter().zip(&self.climate).enumerate();
        let fields: Vec<_> = fields
            .map(|(i, ((name, _), typed))| {
                let input = text_input("", typed)
                    .id(*name)
                    .size(TEXT_SIZE)
                    .width(70)
                    .padding([3, 6])
                    .on_input(move |t| Message::Climate(i, t))
                    .on_submit(Message::WorkOutLoads);
                row![text(*name).size(TEXT_SIZE).width(Fill), input]
                    .spacing(6)
                    .align_y(Center)
                    .into()
            })
            .collect();
        let mut columns = vec![vec![], vec![]];
        for (i, field) in fields.into_iter().enumerate() {
            columns[i / 6].push(field);
        }
        let columns = columns
            .into_iter()
            .map(|c: Vec<Element<'a, Message>>| column(c).spacing(4).width(Fill).into());
        let rows = self.loads.iter().take(SHOWN).map(|l| {
            row![
                cell(room_title(doc, l), 5),
                cell(format!("{:.1} m²", l.area), 2),
                cell(format!("heating {:.0} W", l.heating()), 3),
                cell(format!("cooling {:.0} W", l.cooling()), 3),
                action("Show", Some(Message::Show(l.room.into_iter().collect()))),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        let total = |of: fn(&RoomLoad) -> f64| self.loads.iter().map(of).sum::<f64>() / 1000.0;
        let summary = match self.loads.is_empty() {
            true => "There are no enclosed rooms yet.".into(),
            false => format!(
                "In all: heating {:.1} kW, cooling {:.1} kW. An estimate for early sizing.",
                total(RoomLoad::heating),
                total(RoomLoad::cooling)
            ),
        };
        column![
            dialog::title(
                "Heating and Cooling",
                Some(Message::Close),
                Some(Message::Help)
            ),
            indicative(paramaxis_core::indicative::LOADS),
            row(columns).spacing(24),
            faint("A type with a number parameter called U-Value uses its own."),
            row![
                action("Work out", Some(Message::WorkOutLoads)),
                text(summary).size(TEXT_SIZE),
            ]
            .spacing(10)
            .align_y(Center),
            rule::horizontal(1),
            scrollable(column(rows).spacing(4).padding([0, 14])).height(Fill),
            row![
                action(
                    "Save report…",
                    (!self.loads.is_empty()).then_some(Message::ExportLoads)
                ),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close)),
            ],
        ]
        .spacing(10)
        .into()
    }

    fn frame<'a>(&'a self, doc: &'a Document, selected: usize) -> Element<'a, Message> {
        use FrameMessage as F;
        let draft = &self.frame;
        let tick = |label, on, message: fn(bool) -> F| {
            checkbox(on)
                .label(label)
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| Message::Frame(message(on)))
        };
        let field = |id, hint, typed: &str, width: f32, message: fn(String) -> F| {
            text_input(hint, typed)
                .id(id)
                .size(TEXT_SIZE)
                .padding([4, 6])
                .width(width)
                .on_input(move |t| Message::Frame(message(t)))
        };
        let cases = doc.load_cases().into_iter();
        let cases: Vec<_> = cases.map(|(id, c)| Named(id, c.name.clone())).collect();
        let case = cases.iter().find(|c| Some(c.0) == draft.case);
        let case = case.or(cases.get(1)).or(cases.first()).cloned();
        let case = pick_list(cases, case, |c| Message::Frame(F::Case(c.0)))
            .text_size(TEXT_SIZE)
            .padding([4, 6]);
        let directions = LoadDirection::ALL.map(|d| d.name()).to_vec();
        let direction = pick_list(directions, Some(draft.direction.name()), |name| {
            let mut all = LoadDirection::ALL.into_iter();
            let found = all.find(|d| d.name() == name);
            Message::Frame(F::Direction(found.unwrap_or(LoadDirection::Down)))
        })
        .text_size(TEXT_SIZE)
        .padding([4, 6]);
        let add = row![
            case,
            field("force", "Force", &draft.force, 60.0, F::Force),
            text(if draft.point { "kN" } else { "kN/m" }).size(TEXT_SIZE),
            direction,
            tick("At a point", draft.point, F::Point),
        ]
        .push(
            draft
                .point
                .then(|| field("at", "50", &draft.at, 50.0, F::At)),
        )
        .push(draft.point.then(|| text("% along").size(TEXT_SIZE)))
        .push(space().width(Fill))
        .push(action(
            "Load selection",
            (selected > 0 && draft.kind().is_some()).then_some(Message::Frame(F::Add)),
        ))
        .spacing(6)
        .align_y(Center);
        let loads = doc.loads().into_iter().take(SHOWN).map(|(id, load)| {
            row![
                cell(title(doc, load.member), 5),
                cell(load_text(doc, load), 4),
                action("Show", Some(Message::Show(vec![load.member]))),
                action("Remove", Some(Message::Frame(F::Remove(id)))),
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        });
        let combinations = doc.combinations();
        let shown = draft.shown.or(combinations.first().map(|(id, _)| *id));
        let tabs = combinations.iter().map(|(id, c)| {
            let style = if shown == Some(*id) {
                button::primary
            } else {
                dialog::plain
            };
            let label = format!("{}: {}", c.name, doc.combination_text(c));
            button(text(label).size(11))
                .padding([4, 8])
                .style(style)
                .on_press(Message::Frame(F::Show(*id)))
                .into()
        });
        let mut results = column![].spacing(4);
        if let Some(analysis) = &draft.analysis {
            for Unsound { members, problem } in &analysis.unsound {
                results = results.push(
                    row![
                        text(format!(
                            "{} members not worked out: {problem}.",
                            members.len()
                        ))
                        .size(TEXT_SIZE)
                        .style(text::danger)
                        .width(Fill),
                        action(
                            "Show",
                            Some(Message::Show(members.iter().copied().collect()))
                        ),
                    ]
                    .align_y(Center),
                );
            }
            let found = analysis
                .results
                .iter()
                .find(|r| Some(r.combination) == shown);
            let connections = found.map(|r| doc.check_connections(r, &draft.joints, &draft.rules));
            let checked = found.map(|r| r.members.iter().zip(doc.check_strength(r, &draft.rules)));
            for (m, check) in checked.into_iter().flatten().take(SHOWN) {
                results = results.push(
                    row![
                        cell(title(doc, m.element), 6),
                        cell(format!("{:.1} kNm", m.moment.max(m.minor_moment)), 2),
                        cell(format!("{:.1} kN shear", m.shear), 2),
                        cell(format!("{:.0} N/mm²", m.stress), 2),
                        cell(format!("sags {:.1} mm", m.sag), 2),
                        {
                            let (over, shown) = (check.fails(), check_text(check));
                            let shown = text(shown).size(TEXT_SIZE).width(iced::FillPortion(3));
                            if over {
                                shown.style(text::danger)
                            } else {
                                shown
                            }
                        },
                        action("Show", Some(Message::Show(vec![m.element]))),
                    ]
                    .spacing(6)
                    .align_y(Center),
                );
            }
            for (id, member, check) in connections.into_iter().flatten().take(SHOWN) {
                let (over, shown) = (check.fails(), check_text(check));
                let shown = text(shown).size(TEXT_SIZE).width(iced::FillPortion(5));
                results = results.push(
                    row![
                        cell(title(doc, id), 6),
                        cell(format!("on {}", title(doc, member)), 6),
                        match over {
                            true => shown.style(text::danger),
                            false => shown,
                        },
                        action("Show", Some(Message::Show(vec![id]))),
                    ]
                    .spacing(6)
                    .align_y(Center),
                );
            }
        }
        column![
            dialog::title(
                "Structural Analysis",
                Some(Message::Close),
                Some(Message::Help)
            ),
            indicative(paramaxis_core::indicative::STRUCTURE),
            add,
            scrollable(column(loads).spacing(3).padding([0, 14])).height(FillPortion(1)),
            rule::horizontal(1),
            row![
                field(
                    "combination",
                    "Combination",
                    &draft.combination,
                    150.0,
                    F::Combination
                ),
                field(
                    "factors",
                    "1.35 Dead + 1.5 Live",
                    &draft.factors,
                    300.0,
                    F::Factors
                )
                .on_submit(Message::Frame(F::SetCombination)),
                action("Set combination", Some(Message::Frame(F::SetCombination))),
                action(
                    "Add as load case",
                    (!draft.combination.trim().is_empty()).then_some(Message::Frame(F::AddCase))
                ),
            ]
            .spacing(6),
            row(tabs).spacing(6).wrap(),
            row![
                tick("Beams pinned", draft.joints.beams_pinned, F::BeamsPinned),
                tick("Column feet fixed", draft.joints.feet_fixed, F::FeetFixed),
                pick_list(
                    Grade::ALL.map(Grade::name).to_vec(),
                    Some(draft.rules.steel.grade.name()),
                    |name| {
                        let mut all = Grade::ALL.into_iter();
                        let found = all.find(|g| g.name() == name);
                        Message::Frame(F::Grade(found.unwrap_or(Grade::S355)))
                    }
                )
                .text_size(TEXT_SIZE)
                .padding([3, 6]),
                pick_list(
                    ConcreteGrade::ALL.map(ConcreteGrade::name).to_vec(),
                    Some(draft.rules.concrete.name()),
                    |name| {
                        let mut all = ConcreteGrade::ALL.into_iter();
                        let found = all.find(|g| g.name() == name);
                        Message::Frame(F::Concrete(found.unwrap_or(ConcreteGrade::C30)))
                    }
                )
                .text_size(TEXT_SIZE)
                .padding([3, 6]),
                pick_list(
                    TimberGrade::ALL.map(TimberGrade::name).to_vec(),
                    Some(draft.rules.timber.name()),
                    |name| {
                        let mut all = TimberGrade::ALL.into_iter();
                        let found = all.find(|g| g.name() == name);
                        Message::Frame(F::Timber(found.unwrap_or(TimberGrade::C24)))
                    }
                )
                .text_size(TEXT_SIZE)
                .padding([3, 6]),
                tick(
                    "Floors hold beams",
                    draft.rules.steel.restrained,
                    F::Restrained
                ),
                action("Work out", Some(Message::Frame(F::WorkOut))),
            ]
            .spacing(12)
            .align_y(Center),
            scrollable(results.width(Fill).padding([0, 14])).height(FillPortion(3)),
            faint(CAUTION),
            row![
                action(
                    "Save report…",
                    draft.analysis.is_some().then_some(Message::ExportFrame)
                ),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close)),
            ],
        ]
        .spacing(8)
        .into()
    }

    fn backups(&self) -> Element<'_, Message> {
        let rows = self.backups.iter().map(|path| {
            let name = path.file_stem().unwrap_or_default();
            row![
                cell(name.to_string_lossy().into_owned(), 6),
                action(
                    "Open as a new project",
                    Some(Message::OpenBackup(path.clone()))
                ),
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        });
        let summary = match self.backups.is_empty() {
            true => "There are none yet. One is kept each time somebody synchronises.",
            false => "The central file as it was before each synchronising, in universal time.",
        };
        column![
            dialog::title("Backups", Some(Message::Close), Some(Message::Help)),
            text(summary).size(TEXT_SIZE),
            scrollable(column(rows).spacing(4).padding([0, 14])).height(Fill),
            faint("One opens on its own, apart from the shared project, which is left as it is."),
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(10)
        .into()
    }

    fn shown<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let views = uprights(doc);
        let current = views.iter().find(|v| v.0 == self.shown).cloned();
        let picker = pick_list(views, current, |v| Message::Choose(v.0))
            .text_size(TEXT_SIZE)
            .padding([4, 8])
            .width(260);
        let hidden = doc.hidden_on(self.shown);
        let template = doc.upright(self.shown).template;
        let template = template.filter(|t| doc.governs(Some(*t), Setting::Visibility));
        let follows = template.and_then(|id| doc.name(id).ok());
        let note = match follows {
            Some(name) => format!(
                "It follows {name:?}, so what is changed here changes in every view that does."
            ),
            None => {
                "For elevations, sections and 3D. Plans have their own, under Visibility.".into()
            }
        };
        let used = upright_categories(doc, &hidden);
        let rows = used.into_iter().map(move |c| {
            checkbox(!hidden.contains(&c))
                .label(c.name())
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(move |on| Message::ShowCategory(c, on))
                .into()
        });
        column![
            dialog::title("What Views Show", Some(Message::Close), Some(Message::Help)),
            row![
                picker,
                space().width(Fill),
                action("Same in every view here", Some(Message::SameEverywhere)),
            ]
            .align_y(Center),
            text(note).size(TEXT_SIZE).style(text::secondary),
            rule::horizontal(1),
            scrollable(column(rows).spacing(6).width(Fill)).height(Fill),
            row![
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(10)
        .into()
    }

    fn bearings(&self) -> Element<'_, Message> {
        let (about, done) = match self.bearings.editing {
            Some(_) => ("Its sides, from where it starts.", "OK"),
            None => (
                "A new one starts where the plan's axes cross. If the sides do not meet, the \
                 gap is closed straight.",
                "Draw it",
            ),
        };
        column![
            dialog::title("Property Lines", Some(Message::Close), Some(Message::Help)),
            text(
                "Each side's distance in metres, and its bearing from north or south \
                  toward east or west, such as N 45°30'00\" E."
            )
            .size(TEXT_SIZE),
            crate::bearings::view(&self.bearings).map(Message::Bearings),
            faint(about),
            row![
                space().width(Fill),
                dialog::cancel("Cancel", Message::Close),
                dialog::main(done, Some(Message::DrawBearings)),
            ]
            .spacing(6),
        ]
        .spacing(10)
        .into()
    }

    fn worksets<'a>(&'a self, doc: &'a Document, selected: usize) -> Element<'a, Message> {
        let name = text_input("Your name", &self.user)
            .id("user")
            .size(TEXT_SIZE)
            .width(220)
            .on_input(Message::User);
        let Some(sharing) = doc.sharing() else {
            return column![
                dialog::title(
                    "Share This Project",
                    Some(Message::Close),
                    Some(Message::Help)
                ),
                text(
                    "Several people can work on a shared project at once. This file becomes the \
                     central one, which nobody works in directly. Everyone makes a copy of it, and \
                     synchronises that with it."
                )
                .size(TEXT_SIZE),
                text("Keep it in a folder that everyone can reach, such as on a server.")
                    .size(TEXT_SIZE),
                row![text("Your name").size(TEXT_SIZE), name]
                    .spacing(8)
                    .align_y(Center),
                space().height(Fill),
                row![
                    space().width(Fill),
                    dialog::cancel("Cancel", Message::Close),
                    dialog::main("Share and start a copy", Some(Message::Share)),
                ]
                .spacing(6),
            ]
            .spacing(10)
            .into();
        };
        let local = sharing.local.as_ref();
        let working = doc.working_workset();
        let worksets = doc.worksets().into_iter().filter_map(|id| {
            let workset = doc.workset(id).ok()?;
            let mine = local.is_some() && workset.owner.as_deref() == doc.user();
            let owner = match &workset.owner {
                Some(owner) => format!("Kept by {owner}"),
                None => "Open to all".into(),
            };
            let free = workset.owner.is_none() || mine;
            let keep = (local.is_some() && free).then_some(Message::Claim(id, !mine));
            let active = working == Some(id);
            Some(
                row![
                    text(&workset.name).size(TEXT_SIZE).width(Fill),
                    text(owner).size(TEXT_SIZE).width(120),
                    container(action(
                        if active { "Active" } else { "Make active" },
                        (!active).then_some(Message::Work(id))
                    ))
                    .width(90),
                    action(
                        "Put selection in",
                        (selected > 0).then_some(Message::Assign(id))
                    ),
                    action(
                        if doc.is_closed(id) { "Open" } else { "Close" },
                        Some(Message::CloseWorkset(id, !doc.is_closed(id)))
                    ),
                    container(action(
                        if mine { "Give up" } else { "Keep to myself" },
                        keep
                    ))
                    .width(115),
                ]
                .spacing(6)
                .align_y(Center)
                .into(),
            )
        });
        let log = sharing.log.iter().rev().take(50).map(|s| {
            let changes = match s.changes {
                1 => "1 change".into(),
                n => format!("{n} changes"),
            };
            let comment = if s.comment.is_empty() {
                String::new()
            } else {
                format!(" – {}", s.comment)
            };
            text(format!("{}  {}  {changes}{comment}", s.when, s.user))
                .size(TEXT_SIZE)
                .into()
        });
        let place: Element<'_, _> = match local {
            Some(local) => column![
                text(format!("{}'s copy of {}", local.user, local.central)).size(TEXT_SIZE),
                row![
                    text_input("What you have done (optional)", &self.comment)
                        .id("comment")
                        .size(TEXT_SIZE)
                        .on_input(Message::Comment)
                        .on_submit(Message::Synchronise),
                    action("Synchronise", Some(Message::Synchronise)),
                    action("Only reload", Some(Message::Reload)),
                ]
                .spacing(6)
                .align_y(Center),
            ]
            .spacing(8)
            .into(),
            None => row![
                text("This is the central file. Work in a copy of it.")
                    .size(TEXT_SIZE)
                    .width(Fill),
                name,
                action("Start a copy", Some(Message::Copy)),
            ]
            .spacing(8)
            .align_y(Center)
            .into(),
        };
        column![
            dialog::title("Worksharing", Some(Message::Close), Some(Message::Help)),
            place,
            rule::horizontal(1),
            faint("WORKSETS"),
            scrollable(column(worksets).spacing(4)).height(Fill),
            row![
                text_input("New workset", &self.workset)
                    .id("workset")
                    .size(TEXT_SIZE)
                    .on_input(Message::Workset)
                    .on_submit(Message::AddWorkset),
                action("Add", Some(Message::AddWorkset)),
                action(
                    "Rename active",
                    (!self.workset.trim().is_empty()).then_some(Message::RenameWorkset)
                ),
                action(
                    "Borrow selection",
                    (local.is_some() && selected > 0).then_some(Message::Borrow)
                ),
            ]
            .spacing(6)
            .align_y(Center),
            rule::horizontal(1),
            faint("HISTORY"),
            scrollable(column(log).spacing(3).width(Fill)).height(Fill),
            row![
                action("Backups…", Some(Message::ListBackups)),
                space().width(Fill),
                dialog::main("Done", Some(Message::Close))
            ],
        ]
        .spacing(8)
        .into()
    }
}
