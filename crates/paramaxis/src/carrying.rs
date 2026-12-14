//! Dragging things about in the 3D view: along the level that they are taken
//! hold of at, or up and down.

use std::collections::{BTreeMap, BTreeSet};

use glam::{Vec2, Vec3};
use iced::widget::canvas::{Frame, Path};
use iced::{Point, Size};
use paramaxis_core::{BuildingModel, Document, ElementId, Point2};
use paramaxis_tools::{SideBox, SideDrag, SideMove};
use paramaxis_view::{Camera, Ray};

use crate::app::App;
use crate::plan::{ACCENT, REACH, dashed, label, stroke};
use crate::viewport::View;

/// Where the pointer has taken something, as the view sends it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pull {
    /// Where it was taken hold of, and where the pointer is now.
    pub from: Vec2,
    pub at: Vec2,
    pub size: Size,
    /// Up and down, and not along the level.
    pub up: bool,
    /// One way only.
    pub straight: bool,
    /// How far it is to go, if that has been typed.
    pub length: Option<f64>,
}

/// Looking flatter along the level than this, the pointer says little of how
/// far off a place is.
const FLAT: f32 = 0.12;
/// More lines than this are not drawn on the way, but a box round each thing.
const MOST: usize = 4000;

/// Something on its way elsewhere in the 3D view.
#[derive(Debug, Clone)]
pub struct Carried {
    ids: BTreeSet<ElementId>,
    /// Where it was taken hold of, in the scene.
    grab: Vec3,
    /// The same in the model.
    place: [f64; 3],
    /// The ways along the level that it keeps to: right, and away.
    ways: [Point2; 2],
    /// What edges can line up with, along the level and in height.
    level: SideDrag,
    height: SideDrag,
    /// What it looks like, from point to point.
    lines: Vec<[Vec3; 2]>,
    /// How far it has gone.
    pub by: SideMove,
    pub up: bool,
    pull: Pull,
    has_moved: bool,
}

fn dot(a: Point2, b: Point2) -> f64 {
    a.x * b.x + a.y * b.y
}

/// How far each thing goes along a level, with its heights.
type Extent = ([f64; 2], [f64; 2], [f64; 2]);

fn extents(model: &BuildingModel, ways: [Point2; 2]) -> BTreeMap<ElementId, Extent> {
    let right = model.seen_boxes(|p| dot(p, ways[0]), None);
    let away = model.seen_boxes(|p| dot(p, ways[1]), None);
    let both = right.into_iter().filter_map(|(id, [a, b])| {
        let [c, d] = away.get(&id)?;
        Some((id, ([a.x, b.x], [c.x, d.x], [a.y, b.y])))
    });
    both.collect()
}

impl Carried {
    pub fn new(
        doc: &Document,
        model: &BuildingModel,
        view: &View,
        ids: &BTreeSet<ElementId>,
        pull: Pull,
    ) -> Option<Self> {
        let aspect = pull.size.width / pull.size.height;
        let (grab, under) = view.hit(pull.from, aspect)?;
        if !ids.contains(&under) {
            return None;
        }
        let turn = view.square;
        let ways = [
            Point2::new(turn.cos(), turn.sin()),
            Point2::new(-turn.sin(), turn.cos()),
        ];
        // Its own doors and windows go with a wall.
        let walls = model.walls().iter().filter(|(id, _)| ids.contains(id));
        let openings = walls.flat_map(|(_, w)| w.openings().iter().map(|o| o.id));
        let whole: BTreeSet<_> = ids.iter().copied().chain(openings).collect();

        let all = extents(model, ways);
        let (own, others): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|(id, _)| whole.contains(id));
        let own: Vec<_> = own
            .into_iter()
            .filter(|(id, _)| ids.contains(id))
            .map(|(_, extent)| extent)
            .collect();
        let low = own.iter().map(|e| e.2[0]).fold(f64::MAX, f64::min);
        let high = own.iter().map(|e| e.2[1]).fold(f64::MIN, f64::max);
        // Only with what is beside it, as the rest can be floors away.
        let others = others.into_iter().map(|(_, extent)| extent);
        let beside: Vec<_> = others.filter(|e| e.2[0] < high && e.2[1] > low).collect();
        let seen =
            |(x, y, _): &Extent| -> SideBox { [Point2::new(x[0], y[0]), Point2::new(x[1], y[1])] };
        let upright =
            |(_, _, z): &Extent| -> SideBox { [Point2::new(0.0, z[0]), Point2::new(0.0, z[1])] };
        // Grids that lie one way or the other.
        let mut grids = [vec![], vec![]];
        for (id, line) in doc.straight_grids() {
            let (a, b) = (line.start, line.end);
            for i in 0..2 {
                if !ids.contains(&id) && (dot(a, ways[i]) - dot(b, ways[i])).abs() < 0.01 {
                    grids[i].push(dot(a, ways[i]));
                }
            }
        }
        let [across, along] = grids;
        let heights = doc.levels().into_iter().filter(|l| !ids.contains(l));
        let heights = heights.filter_map(|l| doc.elevation(l).ok());
        let mut lines = view.whole.outlines_of(&whole, view.detail);
        if lines.len() > MOST {
            let corner = |(x, y, z): &Extent, i: usize| {
                let (u, v) = (x[i & 1], y[i >> 1 & 1]);
                let p = Point2::new(ways[0].x * u + ways[1].x * v, ways[0].y * u + ways[1].y * v);
                view.whole.locate(p, z[i >> 2 & 1])
            };
            let sides = (0..8).flat_map(|i| [1, 2, 4].map(|axis| (i, i | axis)));
            let sides: Vec<_> = sides.filter(|(a, b)| a != b).collect();
            let boxes = own.iter().take(MOST / 12);
            lines = boxes
                .flat_map(|e| {
                    sides
                        .iter()
                        .map(move |(a, b)| [corner(e, *a), corner(e, *b)])
                })
                .collect();
        }
        Some(Self {
            grab,
            place: view.whole.place(grab),
            ways,
            level: SideDrag::new(
                own.iter().map(seen).collect(),
                beside.iter().map(seen),
                across,
                along,
            ),
            height: SideDrag::new(
                own.iter().map(upright).collect(),
                beside.iter().map(upright),
                [],
                heights,
            ),
            lines,
            by: SideMove::default(),
            up: pull.up,
            pull,
            has_moved: false,
            ids: ids.clone(),
        })
    }

    pub fn ids(&self) -> &BTreeSet<ElementId> {
        &self.ids
    }

    /// Goes where the pointer is, if that can be told.
    pub fn follow(&mut self, camera: &Camera, pull: Pull) {
        let aspect = pull.size.width / pull.size.height;
        let ray = camera.ray(pull.at, aspect);
        let far = self.grab.distance(camera.eye());
        // As far off as it was taken hold of, how much so many pixels are.
        let aside = pull.from + Vec2::new(0.0, 2.0 * REACH / pull.size.height);
        let place = |at: Vec2| camera.ray(at, aspect).direction * far;
        let reach = f64::from(place(aside).distance(place(pull.from))) * 1000.0;
        self.pull = pull;
        self.up = pull.up;
        let gone = match pull.up {
            true => self.raised(ray).map(|up| (0.0, up)),
            false => self.shifted(camera, ray).map(|by| {
                let by = Point2::new(f64::from(by.x) * 1000.0, f64::from(by.y) * 1000.0);
                (dot(by, self.ways[0]), dot(by, self.ways[1]))
            }),
        };
        let Some(by) = gone else {
            return;
        };
        self.has_moved = true;
        let drag = if pull.up { &self.height } else { &self.level };
        self.by = match pull.length {
            // That far, the way that the pointer has mostly gone.
            Some(length) if by.0.abs() >= by.1.abs() => SideMove {
                across: length.copysign(length * by.0),
                ..SideMove::default()
            },
            Some(length) => SideMove {
                up: length.copysign(length * by.1),
                ..SideMove::default()
            },
            None => drag.moved(by, reach, pull.straight || pull.up),
        };
    }

    /// How far along the level a ray has gone from where it was taken.
    fn shifted(&self, camera: &Camera, ray: Ray) -> Option<Vec3> {
        let aspect = self.pull.size.width / self.pull.size.height;
        let first = camera.ray(self.pull.from, aspect).direction;
        // Looked at from the side, it only goes across the view.
        let normal = match first.z.abs() >= FLAT {
            true => Vec3::Z,
            false => first.with_z(0.0).try_normalize()?,
        };
        let slant = ray.direction.dot(normal);
        let along = (self.grab - ray.origin).dot(normal) / slant;
        let far = self.grab.distance(ray.origin);
        // Near the horizon, a pixel would be a mile.
        let is_there = along.is_finite() && along > 0.0 && along < far * 20.0;
        let by = ray.origin + ray.direction * along - self.grab;
        is_there.then_some(by.with_z(0.0))
    }

    /// How far up it has gone, in millimetres.
    fn raised(&self, ray: Ray) -> Option<f64> {
        let slant = ray.direction.z;
        let spread = 1.0 - slant * slant;
        // From straight above, there is no telling.
        if spread < 0.01 {
            return None;
        }
        let from = self.grab - ray.origin;
        let up = (from.dot(ray.direction) * slant - from.z) / spread;
        Some(f64::from(up) * 1000.0)
    }

    /// How far it goes in the model, right, away and up.
    pub fn distance(&self) -> (f64, f64, f64) {
        if self.up {
            return (0.0, 0.0, self.by.up);
        }
        let [a, b] = self.ways;
        let (u, v) = (self.by.across, self.by.up);
        (a.x * u + b.x * v, a.y * u + b.y * v, 0.0)
    }

    pub fn draw(&self, view: &View, frame: &mut Frame) {
        if !self.has_moved {
            return;
        }
        let size = frame.size();
        let screen = |p: Vec3| {
            let at = view.camera.see(p, size.width / size.height)?;
            let at = (at + Vec2::ONE) / 2.0;
            Some(Point::new(at.x * size.width, (1.0 - at.y) * size.height))
        };
        let (x, y, z) = self.distance();
        let by = Vec3::new(x as f32, y as f32, z as f32) / 1000.0;
        let path = Path::new(|path| {
            for [a, b] in &self.lines {
                if let (Some(a), Some(b)) = (screen(*a + by), screen(*b + by)) {
                    path.move_to(a);
                    path.line_to(b);
                }
            }
        });
        frame.stroke(&path, stroke(ACCENT, 1.4));
        self.draw_lined_up(frame, &screen, by);

        let number = |v: f64| crate::properties::number(v.abs(), "");
        let said = match (self.up, self.by.across, self.by.up) {
            (true, _, 0.0) | (false, 0.0, 0.0) => return,
            (true, _, up) if up < 0.0 => format!("{} down", number(up)),
            (true, _, up) => format!("{} up", number(up)),
            (false, a, 0.0) | (false, 0.0, a) => number(a),
            (false, a, b) => format!("{}, {}", number(a), number(b)),
        };
        if let Some(at) = screen(self.grab + by) {
            label(frame, said, Point::new(at.x, at.y - 22.0), ACCENT);
        }
    }

    /// Shows what its edges have lined up with.
    fn draw_lined_up(&self, frame: &mut Frame, screen: &impl Fn(Vec3) -> Option<Point>, by: Vec3) {
        let mut line = |at: Vec3, way: Point2| {
            let way = Vec3::new(way.x as f32, way.y as f32, 0.0);
            // Long enough to reach whatever it is, without going behind the eye.
            for end in [way * 12.0, way * -12.0] {
                let steps = (1..=12).rev().map(|i| at + end * (i as f32 / 12.0));
                if let (Some(a), Some(b)) = (screen(at), steps.into_iter().find_map(screen)) {
                    frame.stroke(&Path::line(a, b), dashed(ACCENT));
                }
            }
        };
        let at = self.grab + by;
        let [right, away] = self.ways;
        match (self.up, self.by.on) {
            (true, [_, Some(height)]) => {
                let lifted = at.with_z(0.0);
                let z = self.grab.z + ((height - self.place[2]) / 1000.0) as f32;
                line(lifted.with_z(z), right);
                line(lifted.with_z(z), away);
            }
            (true, _) => {}
            (false, on) => {
                let (x, y, _) = self.distance();
                let mine = Point2::new(self.place[0] + x, self.place[1] + y);
                for (i, (way, other)) in [(right, away), (away, right)].into_iter().enumerate() {
                    if let Some(to) = on[i] {
                        let off = (to - dot(mine, way)) / 1000.0;
                        let way = Vec3::new(way.x as f32, way.y as f32, 0.0);
                        line(at + way * off as f32, other);
                    }
                }
            }
        }
    }
}

impl App {
    /// Takes hold of what is selected in the 3D view, or takes it further.
    pub fn carry(&mut self, pull: Pull) {
        if self.view.carried.is_none() {
            if self.tool.is_some() || self.picking_plane || self.matching.is_some() {
                return;
            }
            let ids = &self.view.selected;
            let square = self.squarely();
            self.view.square = square;
            let carried = Carried::new(&self.doc, &self.model, &self.view, ids, pull);
            let Some(carried) = carried else {
                return;
            };
            let key = if cfg!(target_os = "macos") {
                "Option"
            } else {
                "Alt"
            };
            self.notice = Some(format!(
                "Shift keeps it to one way, and {key} takes it up or down. Type a distance to go just that far."
            ));
            self.view.carried = Some(Box::new(carried));
        }
        let camera = self.view.camera;
        if let Some(carried) = &mut self.view.carried {
            carried.follow(&camera, pull);
        }
    }

    /// Puts it down where it is, or lets go of it.
    pub fn put_down(&mut self, keep: bool) {
        let Some(carried) = self.view.carried.take() else {
            return;
        };
        self.notice = None;
        let (x, y, z) = carried.distance();
        if !keep || (x, y, z) == (0.0, 0.0, 0.0) {
            return;
        }
        self.apply_drafts();
        let ids = carried.ids().clone();
        self.change("Move", |t| match z {
            0.0 => t.move_joined(&ids, x, y),
            up => t.raise(&ids, up),
        });
    }
}
