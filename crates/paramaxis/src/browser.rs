//! Project Browser: every view, table, sheet and family, as a tree.

use std::collections::BTreeSet;
use std::fmt;

use iced::widget::{
    button, column, container, mouse_area, pick_list, row, scrollable, space, text, text_input,
};
use iced::widget::{operation, selector};
use iced::{Center, Element, Fill, Task, Theme, padding};
use paramaxis_core::browse::{Branch, Shelf};
use paramaxis_core::{Category, CategoryKind, Document, ElementId, Placed, ViewKind};
use paramaxis_tools::Facing;

use crate::browsing::{folder, opens};
use crate::dock::{Dock, Panel};
use crate::elevation::Source;
use crate::icons;

const TEXT_SIZE: f32 = 12.0;
/// What the row of something found is known by, and what holds all the rows.
pub const FOUND: &str = "found in browser";
const ROWS: &str = "browser rows";
/// The box that a name is typed in.
const NAMING: &str = "rename";

/// Scrolls to what was found, once it is drawn.
pub fn reveal<T: Send + 'static>() -> Task<T> {
    reveal_row(FOUND)
}

/// Has what is being named ready to type, wherever it is in the list.
pub fn start_typing<T: Send + 'static>() -> Task<T> {
    Task::batch([operation::focus(NAMING), reveal_row(NAMING)])
}

fn reveal_row<T: Send + 'static>(row: &'static str) -> Task<T> {
    let bounds = |of: &'static str| selector::find(selector::id(of));
    bounds(ROWS).then(move |rows| {
        bounds(row).then(move |found| {
            let top = |t: Option<selector::Target>| t.map(|t| t.bounds());
            match (top(rows.clone()), top(found)) {
                (Some(rows), Some(found)) => {
                    let y = (found.y - rows.y - rows.height / 3.0).max(0.0);
                    operation::scroll_to(ROWS, operation::AbsoluteOffset { x: 0.0, y })
                }
                _ => Task::none(),
            }
        })
    })
}

/// Something in the tree that a menu can be opened on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Node {
    View(Panel),
    Family(ElementId),
    Type(ElementId),
}

impl Node {
    /// What its name belongs to, if it can be given another here.
    pub fn named(self) -> Option<ElementId> {
        match self {
            Self::Family(id) | Self::Type(id) => Some(id),
            Self::View(
                Panel::Plan(id) | Panel::Schedule(id) | Panel::Elevation(Source::Section(id)),
            ) => Some(id),
            Self::View(Panel::Saved(id)) => Some(id),
            Self::View(_) => None,
        }
    }
}

/// Whether a view is an elevation, or enlarges part of one, and is listed with
/// those.
fn is_of_elevation(doc: &Document, id: ElementId) -> bool {
    match doc.whole_side(paramaxis_core::Side::Section(id)) {
        paramaxis_core::Side::Section(id) => doc.elevation_mark(id).is_some(),
        _ => true,
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Open(Panel),
    NewSchedule(Category),
    NewAreaPlan(AreaPlan),
    NewSheet,
    /// A 3D view like the one that is open.
    New3d,
    NewDrafting,
    NewLegend,
    /// Folds or unfolds the group under a heading.
    Fold(&'static str),
    /// The same for a folder, by all the names down to it.
    FoldFolder(String),
    FoldCategory(Category),
    FoldFamily(ElementId),
    /// Folds everything away, or the other way.
    FoldAll(bool),
    Search(String),
    Menu(Node),
    /// Starts giving something another name.
    Rename(ElementId),
    Renaming(String),
    Renamed,
    /// Shows a type in Properties.
    Type(ElementId),
    /// The pointer left something, which drags it if the button is down.
    Left(Panel),
}

/// What the browser remembers.
#[derive(Debug, Clone)]
pub struct State {
    /// Headings of the groups that are folded away.
    pub folded: BTreeSet<&'static str>,
    /// Unlike groups, these start folded away.
    categories: BTreeSet<Category>,
    families: BTreeSet<ElementId>,
    /// Folders that are folded away.
    folders: BTreeSet<String>,
    pub search: String,
    /// What is getting another name, as far as it is typed.
    pub renaming: Option<(ElementId, String)>,
    /// What was looked for from somewhere else.
    pub found: Option<Node>,
}

const GROUPS: [&str; 12] = [
    "Views",
    "Floor Plans",
    "Ceiling Plans",
    "Area Plans",
    "Elevations",
    "Sections",
    "Drafting Views",
    "3D Views",
    "Legends",
    "Schedules",
    "Sheets",
    "Families",
];

impl Default for State {
    fn default() -> Self {
        Self {
            folded: BTreeSet::from(["Ceiling Plans", "Area Plans", "Families"]),
            categories: BTreeSet::new(),
            families: BTreeSet::new(),
            folders: BTreeSet::new(),
            search: String::new(),
            renaming: None,
            found: None,
        }
    }
}

fn toggle<T: Ord>(set: &mut BTreeSet<T>, item: T) {
    if !set.remove(&item) {
        set.insert(item);
    }
}

impl State {
    /// Unfolds all that something is in, and marks it.
    pub fn find(&mut self, doc: &Document, node: Node) {
        self.found = Some(node);
        self.search.clear();
        let group = match node {
            Node::View(Panel::Plan(id)) => match doc.view_kind(id) {
                Ok(ViewKind::CeilingPlan { .. }) => "Ceiling Plans",
                Ok(ViewKind::AreaPlan { .. }) => "Area Plans",
                _ => "Floor Plans",
            },
            Node::View(Panel::Elevation(Source::Section(id))) if doc.is_legend(id) => "Legends",
            Node::View(Panel::Elevation(Source::Section(id))) if doc.is_drafting_view(id) => {
                "Drafting Views"
            }
            Node::View(Panel::Elevation(Source::Section(id))) if !is_of_elevation(doc, id) => {
                "Sections"
            }
            Node::View(Panel::Elevation(_)) => "Elevations",
            Node::View(Panel::Schedule(_)) => "Schedules",
            Node::View(Panel::Sheet(_)) => "Sheets",
            Node::View(_) => "3D Views",
            Node::Family(_) | Node::Type(_) => "Families",
        };
        self.folded.remove(group);
        if group != "Families" {
            // However they are sorted.
            self.folded.remove("Views");
            self.folders.clear();
        }
        if let Node::Family(id) | Node::Type(id) = node {
            let family = match node {
                Node::Type(_) => doc.family_of(id).ok(),
                _ => None,
            };
            self.families.extend(family);
            let category = doc.category(id);
            self.categories.extend(category.ok());
        }
    }

    /// Handles what only changes how the tree looks. Returns whether it did.
    pub fn look(&mut self, message: &Message) -> bool {
        match message {
            Message::Fold(group) => toggle(&mut self.folded, *group),
            Message::FoldFolder(path) => toggle(&mut self.folders, path.clone()),
            Message::FoldCategory(category) => toggle(&mut self.categories, *category),
            Message::FoldFamily(family) => toggle(&mut self.families, *family),
            Message::FoldAll(true) => {
                self.folded = GROUPS.into();
                self.categories.clear();
                self.families.clear();
            }
            Message::FoldAll(false) => {
                self.folded.clear();
                self.folders.clear();
            }
            Message::Search(typed) => self.search.clone_from(typed),
            Message::Renaming(typed) => {
                if let Some((_, name)) = &mut self.renaming {
                    name.clone_from(typed);
                }
            }
            _ => return false,
        }
        true
    }
}

/// An area plan that could be made.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaPlan {
    pub level: ElementId,
    pub scheme: ElementId,
    name: String,
}

impl fmt::Display for AreaPlan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// Every level and scheme that has no area plan yet.
fn area_plans(doc: &Document, views: &[(ElementId, ViewKind)]) -> Vec<AreaPlan> {
    let name = |id| doc.name(id).unwrap_or_default();
    // Each of these looks through the whole project, so only once.
    let all_levels = doc.levels();
    let schemes = doc.area_schemes().into_iter();
    let plans = schemes.flat_map(|scheme| {
        let levels = all_levels.clone().into_iter();
        levels.map(move |level| AreaPlan {
            level,
            scheme,
            name: format!("{}: {}", name(scheme), name(level)),
        })
    });
    plans
        .filter(|p| {
            let (level, scheme) = (p.level, p.scheme);
            let kind = ViewKind::AreaPlan { level, scheme };
            !views.iter().any(|(_, k)| *k == kind)
        })
        .collect()
}

/// A category that can be scheduled.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scheduled(Category);

impl fmt::Display for Scheduled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Category::Sheets => "Sheet List",
            Category::Views => "View List",
            Category::Symbols => "Note Block",
            other => other.name(),
        })
    }
}

fn scheduled() -> Vec<Scheduled> {
    let categories = Category::ALL.iter().filter(|c| {
        (c.kind() == CategoryKind::Model
            && !matches!(c, Category::RoomSeparation | Category::AreaBoundaries))
            || matches!(c, Category::Levels | Category::Grids)
    });
    let mut categories: Vec<_> = categories.copied().map(Scheduled).collect();
    categories.sort_by_key(|c| c.0.name());
    // Lists of the drawings themselves come first.
    let lists = [Category::Sheets, Category::Views, Category::Symbols].map(Scheduled);
    lists.into_iter().chain(categories).collect()
}

/// Where in a name what is searched for is, whatever its case.
fn found(name: &str, search: &str) -> Option<std::ops::Range<usize>> {
    if search.is_empty() {
        return Some(0..0);
    }
    let fits = |start: usize| {
        let mut rest = name[start..].char_indices();
        for wanted in search.chars() {
            let (_, c) = rest.next()?;
            if !c.to_lowercase().eq(wanted.to_lowercase()) {
                return None;
            }
        }
        let end = rest.next().map_or(name.len(), |(i, _)| start + i);
        Some(start..end)
    };
    name.char_indices().find_map(|(i, _)| fits(i))
}

/// Draws the tree.
struct Tree<'a> {
    doc: &'a Document,
    dock: &'a Dock,
    state: &'a State,
    theme: &'a Theme,
    /// What is searched for, without space round it.
    search: &'a str,
}

impl<'a> Tree<'a> {
    /// A row for something, unless the search leaves it out. A filled picture
    /// is on a sheet.
    fn item(
        &self,
        art: &'static str,
        name: &str,
        node: Node,
        placed: bool,
        press: Message,
    ) -> Option<Element<'a, Message>> {
        let found = found(name, self.search)?;
        let picture = self.picture(art, placed);
        if let Some((id, typed)) = &self.state.renaming
            && node.named() == Some(*id)
        {
            let input = text_input("Name", typed)
                .id(NAMING)
                .size(TEXT_SIZE)
                .padding([1, 4])
                .on_input(Message::Renaming)
                .on_submit(Message::Renamed);
            return Some(row![picture, input].spacing(6).align_y(Center).into());
        }
        let open = match node {
            Node::View(panel) => self.dock.is_visible(panel),
            _ => false,
        };
        let plain = |part: &str| {
            text(part.to_string())
                .size(TEXT_SIZE)
                .wrapping(text::Wrapping::None)
        };
        // Whole if there is nothing to pick out, so that it is one piece.
        let label = match found.is_empty() {
            true => row![plain(name)],
            false => row![
                plain(&name[..found.start]),
                container(plain(&name[found.clone()])).style(|theme: &Theme| {
                    container::background(theme.palette().primary.scale_alpha(0.3))
                }),
                plain(&name[found.end..]),
            ],
        };
        let pressed = button(row![picture, label].spacing(6).align_y(Center))
            .padding([2, 4])
            .width(Fill)
            .style(move |theme: &Theme, status| {
                let mut style = crate::ribbon::flat(false)(theme, status);
                if open {
                    style.text_color = theme.palette().primary;
                }
                style
            })
            .on_press(press);
        let is_found = self.state.found == Some(node);
        let pressed: Element<'a, Message> = match is_found {
            true => container(pressed)
                .id(FOUND)
                .style(|theme: &Theme| {
                    container::background(theme.palette().primary.scale_alpha(0.22))
                })
                .into(),
            false => pressed.into(),
        };
        let mut area = mouse_area(pressed).on_right_press(Message::Menu(node));
        if let Node::View(panel) = node {
            area = area.on_exit(Message::Left(panel));
        }
        Some(area.into())
    }

    fn picture(&self, art: &'static str, strong: bool) -> Element<'a, Message> {
        let palette = self.theme.palette();
        let faint = palette.text.scale_alpha(0.65);
        let (ink, accent) = match strong {
            true => (palette.text.scale_alpha(0.85), palette.primary),
            false => (faint, faint),
        };
        icons::show(art, 14.0, ink, accent)
    }

    fn view(&self, art: &'static str, name: &str, panel: Panel) -> Option<Element<'a, Message>> {
        let placed = match panel {
            Panel::Plan(id) => Some(Placed::Plan(id)),
            Panel::Elevation(Source::Facing(facing)) => Some(Placed::Elevation(facing)),
            Panel::Elevation(Source::Section(id)) => Some(Placed::Section(id)),
            Panel::Saved(id) => Some(Placed::Saved(id)),
            _ => None,
        };
        // Only these are drawings that a sheet should have once.
        let placed = placed.is_none_or(|view| self.doc.sheet_of(view).is_some());
        self.item(art, name, Node::View(panel), placed, Message::Open(panel))
    }

    fn heading(&self, label: String, open: bool, press: Message) -> Element<'a, Message> {
        let mark = if open { "▾" } else { "▸" };
        button(text(format!("{mark} {label}")).size(TEXT_SIZE))
            .padding([2, 2])
            .width(Fill)
            .style(|theme: &Theme, status| {
                let mut style = crate::ribbon::flat(false)(theme, status);
                style.text_color = style.text_color.scale_alpha(0.75);
                style
            })
            .on_press(press)
            .into()
    }

    /// A heading and what is under it. While searching, only those with
    /// something to show, and all of those open.
    fn group(
        &self,
        label: &'static str,
        contents: impl FnOnce() -> Vec<Element<'a, Message>>,
    ) -> Option<Element<'a, Message>> {
        self.group_called(label, label.into(), contents)
    }

    /// The same with more in its heading than what it is known by.
    fn group_called(
        &self,
        label: &'static str,
        heading: String,
        contents: impl FnOnce() -> Vec<Element<'a, Message>>,
    ) -> Option<Element<'a, Message>> {
        let searching = !self.search.is_empty();
        let open = searching || !self.state.folded.contains(label);
        // Looking through the project takes time, so not for what is not seen.
        let contents = if open { contents() } else { vec![] };
        if searching && contents.is_empty() {
            return None;
        }
        let heading = self.heading(heading, open, Message::Fold(label));
        let contents = column(contents).padding(padding::left(12));
        Some(column![heading].push(open.then_some(contents)).into())
    }

    /// The contents of a shelf that is sorted in a way of its own.
    fn branches(&self, branches: &[Branch], path: &str) -> Vec<Element<'a, Message>> {
        let mut out = vec![];
        for branch in branches {
            match branch {
                Branch::Item(listed) => {
                    let (panel, name) = opens(self.doc, *listed);
                    let art = match panel {
                        Panel::Plan(id) => match self.doc.view_kind(id) {
                            Ok(ViewKind::CeilingPlan { .. }) => icons::CEILING,
                            Ok(ViewKind::AreaPlan { .. }) => icons::ROOM,
                            _ => icons::PLAN,
                        },
                        Panel::Elevation(Source::Facing(_)) => icons::DOOR_FRONT,
                        Panel::Elevation(_) => icons::SECTION,
                        Panel::Sheet(_) => icons::SHEET,
                        Panel::Schedule(_) => icons::SCHEDULE,
                        _ => icons::MODEL,
                    };
                    out.extend(self.view(art, &name, panel));
                }
                Branch::Folder(name, inside) => {
                    // Two folders of one name are told apart by where they are.
                    let path = format!("{path}\n{name}");
                    let searching = !self.search.is_empty();
                    let open = searching || !self.state.folders.contains(&path);
                    let rows = match open {
                        true => self.branches(inside, &path),
                        false => vec![],
                    };
                    if searching && rows.is_empty() {
                        continue;
                    }
                    let heading = folder(name).to_string();
                    out.push(self.heading(heading, open, Message::FoldFolder(path)));
                    out.push(column(rows).padding(padding::left(12)).into());
                }
            }
        }
        out
    }

    /// A whole shelf, if it is sorted in a way of its own.
    fn shelf(
        &self,
        shelf: Shelf,
        more: impl FnOnce() -> Option<Element<'a, Message>>,
    ) -> Option<Option<Element<'a, Message>>> {
        let by = self.doc.arrangement(shelf)?;
        let heading = format!("{} ({})", shelf.name(), by.name);
        Some(self.group_called(shelf.name(), heading, || {
            let mut rows = self.branches(&self.doc.arranged(&by), shelf.name());
            rows.extend(more());
            rows
        }))
    }

    /// Families by category, and the types of each.
    fn families(&self) -> Vec<Element<'a, Message>> {
        let doc = self.doc;
        let searching = !self.search.is_empty();
        let name = |id| doc.name(id).unwrap_or_default();
        let mut out = vec![];
        for category in Category::ALL.iter().copied() {
            let types = doc.types_in(category);
            if types.is_empty() || category.kind() == CategoryKind::Imported {
                continue;
            }
            let open = searching || self.state.categories.contains(&category);
            let mut families: Vec<ElementId> = vec![];
            if open {
                for kind in &types {
                    let family = doc.family_of(*kind).ok();
                    families.extend(family.filter(|f| !families.contains(f)));
                }
            }
            let rows = families.into_iter().filter_map(|family| {
                let types = doc.types_of(family).into_iter();
                let open = searching || self.state.families.contains(&family);
                let types = types.filter(|_| open).filter_map(|kind| {
                    let show = Message::Type(kind);
                    self.item(
                        icons::of(category),
                        name(kind),
                        Node::Type(kind),
                        false,
                        show,
                    )
                });
                let types: Vec<_> = types.collect();
                let fold = Message::FoldFamily(family);
                let node = Node::Family(family);
                let row = self.item(icons::of(category), name(family), node, true, fold);
                let shown = row.is_some() || !types.is_empty();
                shown.then(|| {
                    // One that only has a type to show still says whose it is.
                    let row = row
                        .unwrap_or_else(|| text(name(family).to_string()).size(TEXT_SIZE).into());
                    column![row]
                        .push(column(types).padding(padding::left(14)))
                        .into()
                })
            });
            let rows: Vec<_> = rows.collect();
            if searching && rows.is_empty() {
                continue;
            }
            let heading = category.name().to_string();
            out.push(self.heading(heading, open, Message::FoldCategory(category)));
            out.push(column(rows).padding(padding::left(12)).into());
        }
        out
    }
}

pub fn view<'a>(
    doc: &'a Document,
    dock: &'a Dock,
    state: &'a State,
    theme: &'a Theme,
) -> Element<'a, Message> {
    let tree = Tree {
        doc,
        dock,
        state,
        theme,
        search: state.search.trim(),
    };
    let searching = !tree.search.is_empty();
    let all_views = doc.views();
    let name = |id| doc.name(id).unwrap_or_default();
    let plans = |art, shown: fn(ViewKind) -> bool| {
        let views = all_views.iter().copied();
        let views = views.filter(|(_, kind)| shown(*kind));
        // Parts of a view are under the whole of it.
        let views = views.filter(|(id, _)| doc.whole_view(*id) == *id);
        let views = views.flat_map(|(id, kind)| {
            let parts = doc.view_parts(id).into_iter();
            std::iter::once((id, kind)).chain(parts.map(move |part| (part, kind)))
        });
        let items = views.filter_map(|(id, kind)| {
            let name = match kind.scheme() {
                Some(scheme) => format!("{}: {}", name(scheme), name(id)),
                None => name(id).to_string(),
            };
            let row = tree.view(art, &name, Panel::Plan(id))?;
            Some(match doc.whole_view(id) == id {
                true => row,
                false => container(row).padding(padding::left(14)).into(),
            })
        });
        items.collect::<Vec<_>>()
    };
    // Adding things is out of place among what a search has found.
    let adding = |e: Element<'a, Message>| (!searching).then_some(e);
    let new_area = || {
        let new = area_plans(doc, &all_views);
        let new = pick_list(new, None::<AreaPlan>, Message::NewAreaPlan)
            .placeholder("New area plan…")
            .text_size(TEXT_SIZE)
            .padding([2, 8])
            .width(Fill);
        adding(container(new).into())
    };
    let new_schedule = || {
        let new = pick_list(scheduled(), None::<Scheduled>, |c| {
            Message::NewSchedule(c.0)
        });
        let new = new
            .placeholder("New schedule…")
            .text_size(TEXT_SIZE)
            .padding([2, 8])
            .width(Fill);
        adding(container(new).into())
    };
    let new_3d = || {
        let new = button(text("New 3D view").size(TEXT_SIZE))
            .padding([2, 8])
            .style(button::subtle)
            .on_press(Message::New3d);
        adding(new.into())
    };
    let new_drafting = || {
        let new = button(text("New drafting view").size(TEXT_SIZE))
            .padding([2, 8])
            .style(button::subtle)
            .on_press(Message::NewDrafting);
        adding(new.into())
    };
    let new_legend = || {
        let new = button(text("New legend").size(TEXT_SIZE))
            .padding([2, 8])
            .style(button::subtle)
            .on_press(Message::NewLegend);
        adding(new.into())
    };
    let new_sheet = || {
        let new = button(text("New sheet").size(TEXT_SIZE))
            .padding([2, 8])
            .style(button::subtle)
            .on_press(Message::NewSheet);
        adding(new.into())
    };
    let views = || {
        vec![
            tree.group("Floor Plans", || {
                plans(icons::PLAN, |k| matches!(k, ViewKind::FloorPlan { .. }))
            }),
            tree.group("Ceiling Plans", || {
                plans(icons::CEILING, ViewKind::is_ceiling)
            }),
            tree.group("Area Plans", || {
                let mut area = plans(icons::ROOM, |k| k.scheme().is_some());
                area.extend(new_area());
                area
            }),
            tree.group("Elevations", || {
                let elevations = Facing::ALL.into_iter().filter_map(|facing| {
                    let panel = Panel::Elevation(Source::Facing(facing));
                    tree.view(icons::DOOR_FRONT, facing.name(), panel)
                });
                let callouts = doc
                    .sections()
                    .into_iter()
                    .filter(|id| is_of_elevation(doc, *id));
                let callouts = callouts.filter_map(|id| {
                    let panel = Panel::Elevation(Source::Section(id));
                    let icon = match doc.is_side_callout(id) {
                        true => icons::CALLOUT,
                        false => icons::DOOR_FRONT,
                    };
                    tree.view(icon, name(id), panel)
                });
                elevations.chain(callouts).collect()
            }),
            tree.group("Sections", || {
                let sections = doc.sections().into_iter();
                let sections =
                    sections.filter(|id| !is_of_elevation(doc, *id) && !doc.is_drafting_view(*id));
                let sections = sections.filter_map(|id| {
                    let panel = Panel::Elevation(Source::Section(id));
                    let icon = match doc.is_side_callout(id) {
                        true => icons::CALLOUT,
                        false => icons::SECTION,
                    };
                    tree.view(icon, name(id), panel)
                });
                sections.collect()
            }),
            tree.group("Drafting Views", || {
                let views = doc.drafting_views().into_iter();
                let views = views.filter_map(|id| {
                    let panel = Panel::Elevation(Source::Section(id));
                    tree.view(icons::DETAIL_LINE, name(id), panel)
                });
                views.chain(new_drafting()).collect()
            }),
            tree.group("3D Views", || {
                let title = Panel::View.title(doc);
                let model = tree.view(icons::MODEL, &title, Panel::View);
                let named = doc.named_views().into_iter();
                let named =
                    named.filter_map(|id| tree.view(icons::MODEL, name(id), Panel::Saved(id)));
                model.into_iter().chain(named).chain(new_3d()).collect()
            }),
        ]
    };
    let schedules = || {
        tree.group("Schedules", || {
            let tables = doc.schedules().into_iter();
            let tables =
                tables.filter_map(|id| tree.view(icons::SCHEDULE, name(id), Panel::Schedule(id)));
            let mut tables: Vec<_> = tables.collect();
            tables.extend(new_schedule());
            tables
        })
    };
    let sheets = || {
        tree.group("Sheets", || {
            let sheets = doc.sheets().into_iter().filter_map(|id| {
                let panel = Panel::Sheet(id);
                tree.view(icons::SHEET, &panel.title(doc), panel)
            });
            let mut sheets: Vec<_> = sheets.collect();
            sheets.extend(new_sheet());
            sheets
        })
    };
    let mut groups = match tree.shelf(Shelf::Views, || {
        let both = column![].push(new_area()).push(new_3d());
        (!searching).then(|| both.into())
    }) {
        Some(sorted) => vec![sorted],
        None => views(),
    };
    if doc.arrangement(Shelf::Views).is_none() {
        groups.push(tree.group("Legends", || {
            let legends = doc.legends().into_iter();
            let legends = legends.filter_map(|id| {
                let panel = Panel::Elevation(Source::Section(id));
                tree.view(icons::LEGEND, name(id), panel)
            });
            legends.chain(new_legend()).collect()
        }));
    }
    groups.push(
        tree.shelf(Shelf::Schedules, new_schedule)
            .unwrap_or_else(schedules),
    );
    groups.push(tree.shelf(Shelf::Sheets, new_sheet).unwrap_or_else(sheets));
    groups.push(tree.group("Families", || tree.families()));
    let mut shown = column![].spacing(1).padding(6);
    let mut any = false;
    for group in groups.into_iter().flatten() {
        shown = shown.push(group);
        any = true;
    }
    if !any {
        let none = format!("Nothing is called {:?}.", tree.search);
        shown = shown.push(text(none).size(TEXT_SIZE).style(text::secondary));
    }
    let small = |label, message| {
        button(text(label).size(TEXT_SIZE))
            .padding([2, 7])
            .style(crate::ribbon::flat(false))
            .on_press(message)
    };
    let bar = row![
        text_input("Search", &state.search)
            .id("browser search")
            .size(TEXT_SIZE)
            .padding([3, 7])
            .on_input(Message::Search),
        match state.search.is_empty() {
            true => space().width(0).into(),
            false => Element::from(small("×", Message::Search(String::new()))),
        },
        small("+", Message::FoldAll(false)),
        small("–", Message::FoldAll(true)),
    ]
    .spacing(2)
    .align_y(Center)
    .padding([5, 6]);
    column![bar, scrollable(shown).id(ROWS).width(Fill).height(Fill)].into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searching_finds_part_of_a_name() {
        assert_eq!(found("Ground Floor", "floor"), Some(7..12));
        assert_eq!(found("Ground Floor", "GRO"), Some(0..3));
        assert_eq!(found("Ground Floor", "roof"), None);
        assert_eq!(found("Café 2", "É"), Some(3..5));
        assert_eq!(found("Anything", ""), Some(0..0));
    }
}
