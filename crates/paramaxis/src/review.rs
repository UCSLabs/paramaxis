//! The dialogs that look for trouble, and that share a project out.

use std::collections::{BTreeMap, BTreeSet};

use iced::widget::{
    button, center, checkbox, column, container, opaque, row, rule, scrollable, space, text,
    text_input,
};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{Category, Clash, Document, ElementId, Fault};

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Clashes,
    Faults,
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

/// The clashes as a page for a browser.
pub fn report(doc: &Document, project: &str, when: &str, clashes: &[Clash]) -> String {
    let safe = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut page = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Clashes</title>\
         <style>body{{font:14px sans-serif;margin:2em}}td,th{{border:1px solid #ccc;\
         padding:4px 8px;text-align:left}}table{{border-collapse:collapse}}</style></head><body>\n\
         <h1>Clashes in {}</h1>\n<p>{} found, {}.</p>\n",
        safe(project),
        clashes.len(),
        safe(when),
    );
    for ([a, b], clashes) in grouped(doc, clashes) {
        page += &format!(
            "<h2>{a} and {b}</h2>\n<table><tr><th>First</th><th>Second</th><th>x (mm)</th>\
             <th>y (mm)</th><th>Elevation (mm)</th><th>Overlap (m³)</th></tr>\n"
        );
        for clash in clashes {
            let [first, second] = clash.pair.map(|id| safe(&title(doc, id)));
            page += &format!(
                "<tr><td>{first}</td><td>{second}</td><td>{:.0}</td><td>{:.0}</td>\
                 <td>{:.0}</td><td>{:.4}</td></tr>\n",
                clash.at.x,
                clash.at.y,
                clash.elevation,
                clash.volume / 1e9
            );
        }
        page += "</table>\n";
    }
    page + "</body></html>\n"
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
