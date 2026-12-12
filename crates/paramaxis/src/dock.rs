//! Tabbed, dockable palettes on top of iced's pane grid.
//!
//! The pane grid supplies splitting and resizing. Tabs, and dragging a tab
//! between panes, are ours.

use iced::widget::pane_grid::{self, Axis, Configuration, Edge, Pane, Region};
use iced::{Point, Rectangle, Size};

pub const SPACING: f32 = 4.0;
pub const MIN_PANE: f32 = 120.0;
/// Pointer travel that turns a click on a tab into a drag.
const DRAG_THRESHOLD: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    View,
    Properties,
    Schedule,
    History,
}

impl Panel {
    pub fn title(self) -> &'static str {
        match self {
            Self::View => "3D View",
            Self::Properties => "Properties",
            Self::Schedule => "Wall Schedule",
            Self::History => "History",
        }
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
}

pub struct Dock {
    pub panes: pane_grid::State<Tabs>,
    drag: Option<Drag>,
    area: Size,
}

impl Dock {
    pub fn new() -> Self {
        let pane = |panels| Box::new(Configuration::Pane(Tabs::new(panels)));
        let split = |axis, ratio, a, b| Box::new(Configuration::Split { axis, ratio, a, b });
        let left = split(
            Axis::Horizontal,
            0.65,
            pane(&[Panel::Properties]),
            pane(&[Panel::History]),
        );
        let right = split(
            Axis::Horizontal,
            0.65,
            pane(&[Panel::View]),
            pane(&[Panel::Schedule]),
        );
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
        }
        false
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

    fn dock() -> Dock {
        let mut dock = Dock::new();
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
            drag(&mut dock, Panel::Schedule, Panel::View, x, y);
            let (_, moved) = find(&dock, Panel::Schedule);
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
