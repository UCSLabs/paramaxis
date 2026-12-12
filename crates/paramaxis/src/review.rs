//! The dialogs that look for trouble, and that share a project out.

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{
    button, center, checkbox, column, container, opaque, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{Branches, Category, Clash, Document, ElementId, Fault};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Clashes,
    Faults,
    /// Flow and pressure in each system.
    Flows,
    Panels,
    Worksets,
    /// A property line from its sides.
    Bearings,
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
    /// What goes in the log with the next synchronising.
    pub comment: String,
    pub user: String,
    pub workset: String,
    pub bearings: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    Compare(usize, Category, bool),
    Look,
    Show(Vec<ElementId>),
    Export,
    ExportFlows,
    ExportPanels,
    /// Writes the flows found on the runs.
    SetFlows,
    Comment(String),
    User(String),
    Workset(String),
    Bearings(String),
    DrawBearings,
    AddWorkset,
    Work(ElementId),
    /// Puts what is selected in a workset.
    Assign(ElementId),
    /// Keeps a workset to oneself, or gives it up.
    Claim(ElementId, bool),
    Share,
    Copy,
    Synchronise,
    Reload,
    Close,
}

/// How many results are listed. More would only be scrolled past.
const SHOWN: usize = 300;

fn action<'a>(label: &'a str, message: Option<Message>) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([4, 10])
        .style(button::secondary)
        .on_press_maybe(message)
        .into()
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
         table{{border-collapse:collapse}}</style></head><body>\n<h1>{heading}</h1>\n"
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
                 Circuit under SERVICES."
        }
        false => "Currents are at 230 V, single phase.",
    };
    column![
        text("Panel Schedules").size(16),
        text(summary).size(TEXT_SIZE),
        rule::horizontal(1),
        scrollable(rows.width(Fill).padding([0, 14])).height(Fill),
        row![
            action("Save report…", (!none).then_some(Message::ExportPanels)),
            space().width(Fill),
            action("Done", Some(Message::Close)),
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
            page: None,
            sides: [structure.into(), services.into()],
            clashes: None,
            faults: vec![],
            flows: vec![],
            comment: String::new(),
            user: user.into_iter().flatten().next().unwrap_or_default(),
            workset: String::new(),
            bearings: String::new(),
        }
    }

    pub fn view<'a>(&'a self, doc: &'a Document, selected: usize) -> Option<Element<'a, Message>> {
        let contents = match self.page? {
            Page::Clashes => self.clashes(doc),
            Page::Faults => self.faults(doc),
            Page::Flows => self.flows(doc),
            Page::Panels => panels(doc),
            Page::Worksets => self.worksets(doc, selected),
            Page::Bearings => self.bearings(),
        };
        let card = container(contents)
            .width(820)
            .height(620)
            .padding(18)
            .style(container::bordered_box);
        let shade = |theme: &Theme| container::background(theme.palette().text.scale_alpha(0.35));
        Some(opaque(center(card).style(shade)))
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
            ) && c.kind() == paramaxis_core::CategoryKind::Model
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
                scrollable(column(choices).spacing(4).width(Fill)).height(150),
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
            text("Clashes").size(16),
            row![side(0, "Any of these"), side(1, "with any of these")].spacing(16),
            row![
                action("Look for clashes", Some(Message::Look)),
                text(summary).size(TEXT_SIZE),
            ]
            .spacing(10)
            .align_y(Center),
            rule::horizontal(1),
            scrollable(rows.width(Fill).padding([0, 14])).height(Fill),
            row![
                action(
                    "Save report…",
                    self.clashes.is_some().then_some(Message::Export)
                ),
                space().width(Fill),
                action("Done", Some(Message::Close)),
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
            text("Check Services").size(16),
            text(summary).size(TEXT_SIZE),
            rule::horizontal(1),
            scrollable(column(rows).spacing(4).padding([0, 14])).height(Fill),
            row![space().width(Fill), action("Done", Some(Message::Close))],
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
            text("Flow and Pressure").size(16),
            text(summary).size(TEXT_SIZE),
            rule::horizontal(1),
            scrollable(rows.width(Fill).padding([0, 14])).height(Fill),
            row![
                action("Save report…", any.then_some(Message::ExportFlows)),
                action("Put flows on runs", any.then_some(Message::SetFlows)),
                space().width(Fill),
                action("Done", Some(Message::Close)),
            ]
            .spacing(6),
        ]
        .spacing(10)
        .into()
    }

    fn bearings(&self) -> Element<'_, Message> {
        column![
            text("Property Line from Bearings").size(16),
            text(
                "Type each side as its length in metres, @ and its bearing in degrees clockwise \
                 from north. Put ; between sides."
            )
            .size(TEXT_SIZE),
            text_input("30 @ 90; 20 @ 180; 30 @ 270; 20 @ 0", &self.bearings)
                .id("bearings")
                .size(TEXT_SIZE)
                .on_input(Message::Bearings)
                .on_submit(Message::DrawBearings),
            faint(
                "It starts where the plan's axes cross. If the sides do not meet, the gap is \
                 closed and its length reported."
            ),
            space().height(Fill),
            row![
                space().width(Fill),
                action("Draw it", Some(Message::DrawBearings)),
                action("Cancel", Some(Message::Close)),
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
                text("Share This Project").size(16),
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
                    action("Share and start a copy", Some(Message::Share)),
                    action("Cancel", Some(Message::Close)),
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
                    text(owner).size(TEXT_SIZE).width(140),
                    container(action(
                        if active { "Active" } else { "Make active" },
                        (!active).then_some(Message::Work(id))
                    ))
                    .width(90),
                    action(
                        "Put selection in",
                        (selected > 0).then_some(Message::Assign(id))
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
            text("Worksharing").size(16),
            place,
            rule::horizontal(1),
            faint("WORKSETS"),
            scrollable(column(worksets).spacing(4)).height(190),
            row![
                text_input("New workset", &self.workset)
                    .id("workset")
                    .size(TEXT_SIZE)
                    .on_input(Message::Workset)
                    .on_submit(Message::AddWorkset),
                action("Add", Some(Message::AddWorkset)),
            ]
            .spacing(6)
            .align_y(Center),
            rule::horizontal(1),
            faint("HISTORY"),
            scrollable(column(log).spacing(3).width(Fill)).height(Fill),
            row![space().width(Fill), action("Done", Some(Message::Close))],
        ]
        .spacing(8)
        .into()
    }
}
