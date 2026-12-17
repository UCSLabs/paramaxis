//! Tabbed, dockable palettes on top of iced's pane grid.
//!
//! The pane grid supplies splitting and resizing. Tabs, and dragging a tab
//! between panes, are ours.

use iced::widget::pane_grid::{self, Axis, Configuration, Edge, Pane, Region};
use iced::{Point, Rectangle, Size};
use paramaxis_core::{Document, ElementId, ViewKind};

use crate::elevation::Source;

pub const SPACING: f32 = 4.0;
pub const MIN_PANE: f32 = 120.0;
/// Pointer travel that turns a click on a tab into a drag.
const DRAG_THRESHOLD: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Panel {
    /// Whichever 3D view is open.
    View,
    /// A 3D view with a name of its own.
    Saved(ElementId),
    /// A floor plan or ceiling plan.
    Plan(ElementId),
    /// An elevation or a section.
    Elevation(Source),
    Browser,
    Properties,
    Schedule(ElementId),
    Sheet(ElementId),
    /// The editor of a family.
    Family(ElementId),
    History,
    /// Finds words in text notes.
    Find,
    Spelling,
}

impl Panel {
    pub fn title(self, doc: &Document) -> String {
        let name = match self {
            Self::Plan(id) => {
                let name = doc.name(id).unwrap_or_default();
                return match doc.view_kind(id) {
                    Ok(ViewKind::CeilingPlan { .. }) => format!("Ceiling Plan: {name}"),
                    Ok(ViewKind::AreaPlan { scheme, .. }) => {
                        format!("{}: {name}", doc.name(scheme).unwrap_or_default())
                    }
                    _ => format!("Floor Plan: {name}"),
                };
            }
            Self::Elevation(Source::Facing(facing)) => {
                return format!("Elevation: {}", facing.name());
            }
            Self::Elevation(Source::WorkPlane) => "Work Plane Viewer",
            Self::Elevation(Source::Section(id)) => {
                let name = doc.name(id).unwrap_or_default();
                return match doc.elevation_mark(id) {
                    // Its name says what it is, unless it has been given another.
                    Some(_) if name.starts_with("Elevation ") => name.into(),
                    Some(_) => format!("Elevation: {name}"),
                    None if doc.is_legend(id) => format!("Legend: {name}"),
                    None if doc.is_drafting_view(id) => format!("Drafting View: {name}"),
                    None if doc.is_elevation_copy(id) => format!("Elevation: {name}"),
                    None if doc.is_side_callout(id) => format!("Callout: {name}"),
                    None => format!("Section: {name}"),
                };
            }
            Self::Saved(id) => {
                return format!("3D View: {}", doc.name(id).unwrap_or_default());
            }
            Self::Schedule(id) => return doc.name(id).unwrap_or_default().into(),
            Self::Sheet(id) => {
                return match doc.sheet(id) {
                    Ok(sheet) => format!("{}: {}", sheet.number, sheet.name),
                    Err(_) => String::new(),
                };
            }
            Self::Family(id) => {
                return format!("Family: {}", doc.name(id).unwrap_or_default());
            }
            Self::Browser => "Project Browser",
            Self::View => "3D View",
            Self::Properties => "Properties",
            Self::History => "History",
            Self::Find => "Find/Replace",
            Self::Spelling => "Check Spelling",
        };
        name.into()
    }
}

#[derive(Debug, Clone)]
pub struct Tabs {
    pub panels: Vec<Panel>,
    pub active: usize,
}

impl Tabs {
    fn new(panels: &[Panel]) -> Self {
        Self {
            panels: panels.to_vec(),
            active: 0,
        }
    }

    pub fn active(&self) -> Panel {
        self.panels[self.active]
    }
}

#[derive(Debug, Clone)]
struct Drag {
    panel: Panel,
    from: Pane,
    /// Where the pointer was first seen after the press.
    start: Option<Point>,
    pointer: Point,
    moving: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    Pressed(Pane, Panel),
    Moved(Point),
    Released,
    PaneDragged(pane_grid::DragEvent),
    Resized(pane_grid::ResizeEvent),
    AreaChanged(Size),
    Closed(Panel),
    /// Brings a panel to the front of its pane.
    Front(Panel),
}

pub struct Dock {
    pub panes: pane_grid::State<Tabs>,
    drag: Option<Drag>,
    area: Size,
}

impl Dock {
    /// Palettes on the left, `plan` beside the 3D view, and any schedule below.
    pub fn new(plan: ElementId, schedule: Option<ElementId>) -> Self {
        let pane = |panels: &[Panel]| Box::new(Configuration::Pane(Tabs::new(panels)));
        let split = |axis, ratio, a, b| Box::new(Configuration::Split { axis, ratio, a, b });
        let left = split(
            Axis::Horizontal,
            0.65,
            pane(&[Panel::Properties]),
            pane(&[Panel::Browser, Panel::History]),
        );
        let views = split(
            Axis::Vertical,
            0.58,
            pane(&[Panel::Plan(plan)]),
            pane(&[Panel::View]),
        );
        let right = match schedule {
            Some(id) => split(Axis::Horizontal, 0.75, views, pane(&[Panel::Schedule(id)])),
            None => views,
        };
        Self {
            panes: pane_grid::State::with_configuration(*split(Axis::Vertical, 0.22, left, right)),
            drag: None,
            area: Size::ZERO,
        }
    }

    /// Returns whether a panel may have been rebuilt in a new place.
    pub fn update(&mut self, message: Message) -> bool {
        match message {
            Message::Pressed(pane, panel) => {
                if let Some(tabs) = self.panes.get_mut(pane)
                    && let Some(i) = tabs.panels.iter().position(|p| *p == panel)
                {
                    tabs.active = i;
                    self.drag = Some(Drag {
                        panel,
                        from: pane,
                        start: None,
                        pointer: Point::ORIGIN,
                        moving: false,
                    });
                }
                return true;
            }
            Message::Moved(point) => {
                if let Some(drag) = &mut self.drag {
                    let start = *drag.start.get_or_insert(point);
                    drag.pointer = point;
                    drag.moving |= start.distance(point) > DRAG_THRESHOLD;
                }
            }
            Message::Released => {
                let target = self.drop_target();
                if let (Some(drag), Some((pane, region))) = (self.drag.take(), target) {
                    self.move_tab(drag.panel, drag.from, pane, region);
                    return true;
                }
            }
            Message::PaneDragged(pane_grid::DragEvent::Dropped { pane, target }) => {
                self.panes.drop(pane, target);
                return true;
            }
            Message::PaneDragged(_) => {}
            Message::Resized(event) => self.panes.resize(event.split, event.ratio),
            Message::AreaChanged(size) => self.area = size,
            Message::Closed(panel) => {
                self.close(panel);
                return true;
            }
            Message::Front(panel) => {
                self.open(panel);
                return true;
            }
        }
        false
    }

    fn find(&self, panel: Panel) -> Option<(Pane, usize)> {
        self.panes.iter().find_map(|(pane, tabs)| {
            let i = tabs.panels.iter().position(|p| *p == panel)?;
            Some((*pane, i))
        })
    }

    /// Brings a panel to the front, adding it beside the other views if closed.
    pub fn open(&mut self, panel: Panel) {
        if let Some((pane, i)) = self.find(panel) {
            if let Some(tabs) = self.panes.get_mut(pane) {
                tabs.active = i;
            }
            return;
        }
        let holds = |test: fn(&Panel) -> bool| {
            let mut panes = self.panes.iter();
            panes
                .find(|(_, t)| t.panels.iter().any(test))
                .map(|(p, _)| *p)
        };
        let schedule = matches!(panel, Panel::Schedule(_));
        let beside = schedule.then(|| holds(|p| matches!(p, Panel::Schedule(_))));
        // 3D views are beside each other, and dragged apart to see both.
        let is_3d = |p: &Panel| matches!(p, Panel::View | Panel::Saved(_));
        let solid = is_3d(&panel);
        // Clear of the views, which show what it finds.
        let finds = matches!(panel, Panel::Find | Panel::Spelling).then(|| holds(Self::is_palette));
        let home = beside
            .flatten()
            .or(finds.flatten())
            .or_else(|| solid.then(|| holds(is_3d)).flatten())
            .or_else(|| holds(|p| matches!(p, Panel::Plan(_))))
            .or_else(|| holds(is_3d))
            .or_else(|| self.panes.iter().next().map(|(p, _)| *p));
        if let Some(tabs) = home.and_then(|pane| self.panes.get_mut(pane)) {
            tabs.panels.push(panel);
            tabs.active = tabs.panels.len() - 1;
        }
    }

    /// Closes a panel. The very last one stays, so there is always somewhere to dock.
    pub fn close(&mut self, panel: Panel) {
        let Some((pane, _)) = self.find(panel) else {
            return;
        };
        match self.panes.get_mut(pane) {
            Some(tabs) if tabs.panels.len() > 1 => {
                tabs.panels.retain(|p| *p != panel);
                tabs.active = tabs.active.min(tabs.panels.len() - 1);
            }
            _ => drop(self.panes.close(pane)),
        }
    }

    pub fn is_open(&self, panel: Panel) -> bool {
        self.find(panel).is_some()
    }

    pub fn is_visible(&self, panel: Panel) -> bool {
        self.panes.iter().any(|(_, t)| t.active() == panel)
    }

    /// What is in front in each pane.
    pub fn visible(&self) -> Vec<Panel> {
        self.panes.iter().map(|(_, t)| t.active()).collect()
    }

    /// Closes views of things that no longer exist.
    pub fn close_missing(&mut self, doc: &Document) {
        let missing = |panel: &Panel| match panel {
            Panel::Plan(id)
            | Panel::Schedule(id)
            | Panel::Sheet(id)
            | Panel::Family(id)
            | Panel::Elevation(Source::Section(id)) => doc.name(*id).is_err(),
            Panel::Saved(id) => !doc.is_named_view(*id),
            _ => false,
        };
        let panels = self.panes.iter().flat_map(|(_, t)| &t.panels);
        let gone: Vec<_> = panels.copied().filter(missing).collect();
        for panel in gone {
            self.close(panel);
        }
    }

    /// Elevations and sections with a tab.
    pub fn open_elevations(&self) -> Vec<Source> {
        let panels = self.panes.iter().flat_map(|(_, t)| &t.panels);
        panels
            .filter_map(|p| match p {
                Panel::Elevation(source) => Some(*source),
                _ => None,
            })
            .collect()
    }

    /// Families with a tab, whether or not in front.
    pub fn open_families(&self) -> Vec<ElementId> {
        let panels = self.panes.iter().flat_map(|(_, t)| &t.panels);
        panels
            .filter_map(|p| match p {
                Panel::Family(id) => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// Sheets with a tab, whether or not in front.
    pub fn open_sheets(&self) -> Vec<ElementId> {
        let panels = self.panes.iter().flat_map(|(_, t)| &t.panels);
        panels
            .filter_map(|p| match p {
                Panel::Sheet(id) => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// Schedules with a tab, whether or not in front.
    pub fn open_schedules(&self) -> Vec<ElementId> {
        let panels = self.panes.iter().flat_map(|(_, t)| &t.panels);
        panels
            .filter_map(|p| match p {
                Panel::Schedule(id) => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// Plans with a tab, whether or not in front.
    pub fn open_plans(&self) -> Vec<ElementId> {
        let panels = self.panes.iter().flat_map(|(_, t)| &t.panels);
        panels
            .filter_map(|p| match p {
                Panel::Plan(view) => Some(*view),
                _ => None,
            })
            .collect()
    }

    pub fn is_pressed(&self) -> bool {
        self.drag.is_some()
    }

    fn drop_target(&self) -> Option<(Pane, Region)> {
        let drag = self.drag.as_ref().filter(|d| d.moving)?;
        let regions = self.regions();
        let (pane, area) = regions.iter().find(|(_, r)| r.contains(drag.pointer))?;
        Some((*pane, region_at(*area, drag.pointer)))
    }

    /// How wide a pane is, once the dock knows its own size.
    pub fn width_of(&self, pane: Pane) -> Option<f32> {
        let known = self.area.width > 0.0;
        known
            .then(|| self.regions().get(&pane).map(|r| r.width))
            .flatten()
    }

    fn regions(&self) -> std::collections::BTreeMap<Pane, Rectangle> {
        self.panes
            .layout()
            .pane_regions(SPACING, MIN_PANE, self.area)
    }

    /// The area a dragged tab would take if released now.
    pub fn drop_preview(&self) -> Option<Rectangle> {
        let (pane, region) = self.drop_target()?;
        let r = *self.regions().get(&pane)?;
        let (w, h) = (r.width / 2.0, r.height / 2.0);
        Some(match region {
            Region::Center => r,
            Region::Edge(Edge::Left) => Rectangle { width: w, ..r },
            Region::Edge(Edge::Right) => Rectangle {
                x: r.x + w,
                width: w,
                ..r
            },
            Region::Edge(Edge::Top) => Rectangle { height: h, ..r },
            Region::Edge(Edge::Bottom) => Rectangle {
                y: r.y + h,
                height: h,
                ..r
            },
        })
    }

    fn is_project_view(panel: Panel) -> bool {
        !Self::is_palette(&panel)
    }

    fn is_palette(panel: &Panel) -> bool {
        matches!(
            panel,
            Panel::Browser | Panel::Properties | Panel::History | Panel::Find | Panel::Spelling
        )
    }

    /// Views in the order of their tabs, with the panes they are in.
    fn views(&self) -> Vec<(Pane, Panel)> {
        let panes = self.panes.iter();
        let all = panes.flat_map(|(pane, t)| t.panels.iter().map(|p| (*pane, *p)));
        all.filter(|(_, p)| Self::is_project_view(*p)).collect()
    }

    /// Gives every view a pane of its own, each time halving the largest
    /// that has any to spare.
    pub fn tile(&mut self) {
        loop {
            let regions = self.regions();
            let size = |pane: &Pane| regions.get(pane).map_or(0.0, |r| r.width * r.height);
            let views = self.views();
            let spare = views.iter().filter(|(pane, _)| {
                let tabs = self.panes.get(*pane);
                tabs.is_some_and(|t| t.panels.len() > 1)
            });
            // Not the one in front, which stays where it is.
            let mut spare: Vec<_> = spare
                .filter(|(_, panel)| !self.is_visible(*panel))
                .collect();
            spare.sort_by(|a, b| size(&b.0).total_cmp(&size(&a.0)));
            let Some((_, panel)) = spare.first() else {
                return;
            };
            if !self.split_off(*panel) {
                return;
            }
        }
    }

    /// Brings every view into one pane as tabs, with one of them in front.
    pub fn tab(&mut self, front: Panel) {
        let Some((home, _)) = self.find(front) else {
            return;
        };
        for (pane, panel) in self.views() {
            if pane != home {
                self.move_tab(panel, pane, home, Region::Center);
            }
        }
        self.open(front);
    }

    /// Closes the views that are behind others.
    pub fn close_behind(&mut self) -> usize {
        let behind = self.views().into_iter().map(|(_, p)| p);
        let behind: Vec<_> = behind.filter(|p| !self.is_visible(*p)).collect();
        behind.iter().for_each(|p| self.close(*p));
        behind.len()
    }

    /// Gives a tab a pane of its own beside the others it is with, or under
    /// them where there is more room. False if it has no others with it.
    pub fn split_off(&mut self, panel: Panel) -> bool {
        let Some((pane, _)) = self.find(panel) else {
            return false;
        };
        if self.panes.get(pane).is_none_or(|t| t.panels.len() < 2) {
            return false;
        }
        let area = self.regions().get(&pane).copied().unwrap_or_default();
        let edge = match area.height > area.width {
            true => Edge::Bottom,
            false => Edge::Right,
        };
        self.move_tab(panel, pane, pane, Region::Edge(edge));
        true
    }

    fn move_tab(&mut self, panel: Panel, from: Pane, to: Pane, region: Region) {
        let alone = self.panes.get(from).is_some_and(|t| t.panels.len() == 1);
        // Dropping a tab on its own pane only means something if it splits off.
        if from == to && (alone || matches!(region, Region::Center)) {
            return;
        }
        match region {
            Region::Center => {
                let Some(tabs) = self.panes.get_mut(to) else {
                    return;
                };
                tabs.panels.push(panel);
                tabs.active = tabs.panels.len() - 1;
            }
            Region::Edge(edge) => {
                let axis = match edge {
                    Edge::Left | Edge::Right => Axis::Vertical,
                    Edge::Top | Edge::Bottom => Axis::Horizontal,
                };
                let Some((new, _)) = self.panes.split(axis, to, Tabs::new(&[panel])) else {
                    return;
                };
                // A split always puts the new pane second.
                if matches!(edge, Edge::Left | Edge::Top) {
                    self.panes.swap(new, to);
                }
            }
        }
        if alone {
            self.panes.close(from);
        } else if let Some(tabs) = self.panes.get_mut(from) {
            tabs.panels.retain(|p| *p != panel);
            tabs.active = tabs.active.min(tabs.panels.len() - 1);
        }
    }
}

/// The outer quarter on each side docks beside the pane; the middle adds a tab.
/// Which of some tabs, each so wide, there is room for: the one in front
/// always, then the rest in order while they fit. The others are left over.
pub fn fitting(widths: &[f32], front: usize, room: f32) -> (Vec<usize>, Vec<usize>) {
    let mut left = room - widths.get(front).copied().unwrap_or_default();
    let (mut shown, mut rest) = (vec![], vec![]);
    for (i, wide) in widths.iter().enumerate() {
        if i == front {
            shown.push(i);
        } else if rest.is_empty() && *wide <= left {
            left -= wide;
            shown.push(i);
        } else {
            rest.push(i);
        }
    }
    (shown, rest)
}

fn region_at(area: Rectangle, point: Point) -> Region {
    let x = (point.x - area.x) / area.width;
    let y = (point.y - area.y) / area.height;
    let (nearest, edge) = [
        (x, Edge::Left),
        (1.0 - x, Edge::Right),
        (y, Edge::Top),
        (1.0 - y, Edge::Bottom),
    ]
    .into_iter()
    .min_by(|a, b| a.0.total_cmp(&b.0))
    .expect("four edges");
    if nearest < 0.25 {
        Region::Edge(edge)
    } else {
        Region::Center
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paramaxis_core::{Category, Schedule};

    fn document() -> Document {
        let mut doc = Document::new();
        let walls = Schedule::standard(Category::Walls);
        doc.transact("Start", |t| {
            t.create_level(None, 0.0)?;
            t.create_schedule(walls)
        })
        .unwrap();
        doc
    }

    fn schedule() -> Panel {
        Panel::Schedule(document().schedules()[0])
    }

    fn dock() -> Dock {
        let doc = document();
        let plan = doc.views()[0].0;
        let mut dock = Dock::new(plan, Some(doc.schedules()[0]));
        // Start from four panes with one tab each.
        dock.close(Panel::Plan(plan));
        dock.close(Panel::Browser);
        dock.update(Message::AreaChanged(Size::new(1600.0, 900.0)));
        dock
    }

    fn find(dock: &Dock, panel: Panel) -> (Pane, Rectangle) {
        let (pane, _) = dock
            .panes
            .iter()
            .find(|(_, t)| t.panels.contains(&panel))
            .expect("every panel stays somewhere");
        (*pane, dock.regions()[pane])
    }

    /// Drags `panel` to a fraction of the way across the pane holding `to`.
    fn drag(dock: &mut Dock, panel: Panel, to: Panel, x: f32, y: f32) {
        let (from, start) = find(dock, panel);
        let (_, r) = find(dock, to);
        dock.update(Message::Pressed(from, panel));
        dock.update(Message::Moved(start.center()));
        let end = Point::new(r.x + r.width * x, r.y + r.height * y);
        dock.update(Message::Moved(end));
        assert!(dock.drop_preview().is_some());
        dock.update(Message::Released);
        assert!(!dock.is_pressed());
    }

    #[test]
    fn tabs_that_do_not_fit_are_left_over() {
        assert_eq!(
            fitting(&[50.0, 50.0, 50.0], 0, 200.0),
            (vec![0, 1, 2], vec![])
        );
        // The one in front stays, even last; once one is left out, so is the rest.
        assert_eq!(
            fitting(&[50.0, 90.0, 20.0, 50.0], 3, 160.0),
            (vec![0, 3], vec![1, 2])
        );
        assert_eq!(fitting(&[300.0], 0, 100.0), (vec![0], vec![]));
    }

    #[test]
    fn dropping_in_the_middle_joins_the_tabs() {
        let mut dock = dock();
        drag(&mut dock, Panel::History, Panel::Properties, 0.5, 0.5);
        assert_eq!(dock.panes.len(), 3);
        let (pane, _) = find(&dock, Panel::History);
        let tabs = dock.panes.get(pane).unwrap();
        assert_eq!(tabs.panels, [Panel::Properties, Panel::History]);
        assert_eq!(tabs.active(), Panel::History);
    }

    #[test]
    fn dropping_on_an_edge_docks_on_that_side() {
        for (x, y) in [(0.05, 0.5), (0.95, 0.5), (0.5, 0.05), (0.5, 0.95)] {
            let mut dock = dock();
            drag(&mut dock, schedule(), Panel::View, x, y);
            let (_, moved) = find(&dock, schedule());
            let (_, view) = find(&dock, Panel::View);
            let offset = moved.center() - view.center();
            let expected = if x == 0.5 {
                (0.0, y - 0.5)
            } else {
                (x - 0.5, 0.0)
            };
            assert!(offset.x * expected.0 >= 0.0 && offset.y * expected.1 >= 0.0);
            let along = if x == 0.5 { offset.y } else { offset.x };
            assert!(along.abs() > 100.0, "{x},{y} gave {offset:?}");
            assert_eq!(dock.panes.len(), 4);
        }
    }

    #[test]
    fn a_tab_can_be_split_back_out() {
        let mut dock = dock();
        drag(&mut dock, Panel::History, Panel::View, 0.5, 0.5);
        drag(&mut dock, Panel::History, Panel::View, 0.95, 0.5);
        assert_eq!(dock.panes.len(), 4);
        let (history, view) = (find(&dock, Panel::History).0, find(&dock, Panel::View).0);
        assert_ne!(history, view);
    }

    #[test]
    fn closed_panels_reopen_beside_the_views() {
        let mut dock = dock();
        dock.update(Message::Closed(Panel::History));
        assert!(dock.find(Panel::History).is_none());
        dock.open(Panel::History);
        assert_eq!(find(&dock, Panel::History).0, find(&dock, Panel::View).0);
        for panel in [Panel::History, schedule(), Panel::Properties, Panel::View] {
            dock.close(panel);
        }
        assert!(
            dock.is_visible(Panel::View),
            "the last panel cannot be closed"
        );
    }

    #[test]
    fn a_click_selects_without_moving() {
        let mut dock = dock();
        drag(&mut dock, Panel::History, Panel::View, 0.5, 0.5);
        let (pane, area) = find(&dock, Panel::View);
        dock.update(Message::Pressed(pane, Panel::View));
        dock.update(Message::Moved(area.center()));
        dock.update(Message::Released);
        assert_eq!(dock.panes.get(pane).unwrap().active(), Panel::View);
        assert_eq!(dock.panes.len(), 3);
    }
}
