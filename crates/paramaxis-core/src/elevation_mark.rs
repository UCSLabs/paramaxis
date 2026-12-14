//! Elevations from a place in a plan, as of the walls of a room. Each is kept as
//! a section that goes with a mark. Up to four share one, a quarter turn apart.

use std::collections::BTreeSet;

use crate::model::{Section, Shape};
use crate::{
    BuildingModel, Category, CropFrame, Document, ElementId, Error, Line2, Point2, Result, Side,
    Transaction, Upright,
};

/// Marks closer together than this are one.
const SAME: f64 = 1.0;
/// How far past the nearest side of a wall one sees, so that its doors and
/// windows are seen whole, and past the building if it stands outside.
const PAST: f64 = 500.0;
const ROUND: f64 = 1000.0;
/// How far it sees where there is nothing, and how much of it is shown.
const NOTHING: f64 = 5000.0;
/// How high a room is taken to be with no level above it.
const STOREY: f64 = 3000.0;

type Way = (f64, f64);

/// How far something is ahead of a place and to the right of it.
fn seen_from(at: Point2, (x, y): Way, p: Point2) -> (f64, f64) {
    let (dx, dy) = (p.x - at.x, p.y - at.y);
    (dx * x + dy * y, dx * y - dy * x)
}

fn turned((x, y): Way, quarters: u8) -> Way {
    match quarters % 4 {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    }
}

/// The quarter turn clockwise from one way to another, if it is one.
fn quarters(from: Way, to: Way) -> Option<u8> {
    (0..4).find(|q| {
        let (x, y) = turned(from, *q);
        x * to.0 + y * to.1 > 0.99
    })
}

/// Both sides of a wall.
fn faces(wall: &crate::WallShape) -> [Line2; 2] {
    [wall.geometry.exterior_face, wall.geometry.interior_face]
}

fn way_of(line: Line2) -> Way {
    let (x, y) = line.direction_at(0.0);
    (-y, x)
}

impl Document {
    /// The mark that an elevation goes with, and which way it looks. `None` for
    /// plain sections and their callouts.
    pub fn elevation_mark(&self, id: ElementId) -> Option<(Point2, (f64, f64))> {
        let section = self.section(id).ok()?;
        Some((section.mark?, way_of(section.line)))
    }

    /// Every elevation that goes with the same mark as one, and that one.
    pub fn elevations_with(&self, id: ElementId) -> Vec<ElementId> {
        let Some((at, _)) = self.elevation_mark(id) else {
            return vec![];
        };
        self.elevations_at(at)
    }

    fn elevations_at(&self, at: Point2) -> Vec<ElementId> {
        let all = self.sections().into_iter();
        let here = |id: &ElementId| {
            let mark = self.elevation_mark(*id);
            mark.is_some_and(|(p, _)| (p.x - at.x).hypot(p.y - at.y) < SAME)
        };
        all.filter(here).collect()
    }

    /// The elevation with the same mark that looks so many quarter turns
    /// clockwise from one.
    pub fn elevation_beside(&self, id: ElementId, quarter: u8) -> Option<ElementId> {
        let (_, way) = self.elevation_mark(id)?;
        let mut all = self.elevations_with(id).into_iter();
        all.find(|other| {
            let to = self.elevation_mark(*other).map(|(_, to)| to);
            to.and_then(|to| quarters(way, to)) == Some(quarter % 4)
        })
    }

    /// Some things, and the other elevations of the marks among them, as those
    /// are moved together.
    pub(crate) fn with_marks(&self, ids: &BTreeSet<ElementId>) -> BTreeSet<ElementId> {
        let others = ids.iter().flat_map(|id| self.elevations_with(*id));
        others.chain(ids.iter().copied()).collect()
    }

    /// What an elevation is called: those with one mark share a number, and
    /// each has its own letter.
    pub(crate) fn elevation_name(&self, at: Point2) -> String {
        let all = self.sections().into_iter();
        let names: Vec<&str> = all.filter_map(|id| self.name(id).ok()).collect();
        let free = |number: &str| {
            let mut names_of = ["a", "b", "c", "d"]
                .map(|l| format!("{number} - {l}"))
                .into_iter();
            names_of.find(|n| !names.contains(&n.as_str()))
        };
        let beside = self.elevations_at(at).into_iter();
        let mut beside = beside.filter_map(|id| self.name(id).ok()?.rsplit_once(" - "));
        if let Some(name) = beside.find_map(|(number, _)| free(number)) {
            return name;
        }
        let mut numbers = (1..).map(|n| format!("Elevation {n}"));
        let number = numbers.find(|number| {
            let is_its = |n: &&str| n.rsplit_once(" - ").map_or(*n, |(n, _)| n) == number;
            !names.iter().any(is_its)
        });
        format!("{} - a", number.expect("there is always another number"))
    }

    /// The line across all that an elevation shows, how far it sees, and how
    /// low and high that is if it is in a room.
    fn elevation_reach(
        &self,
        model: &BuildingModel,
        level: ElementId,
        at: Point2,
        way: Way,
    ) -> Result<(Line2, f64, Option<[f64; 2]>)> {
        let regions = model.regions_on(self, level, None).into_iter();
        let mut rooms = regions.filter(|e| {
            crate::is_inside(&e.outline, at) && !e.islands.iter().any(|i| crate::is_inside(i, at))
        });
        let room = rooms.next();
        let is_room = room.is_some();
        let corners: Vec<_> = match room {
            Some(room) => room.outline,
            None => {
                let walls = model.walls().values();
                walls.flat_map(faces).flat_map(Line2::points).collect()
            }
        };
        let seen = corners.into_iter().map(|p| seen_from(at, way, p));
        let seen: Vec<_> = seen.filter(|(ahead, _)| *ahead > 0.0).collect();
        let most = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::MIN, f64::max);
        let (left, right, far) = match seen.is_empty() {
            true => (-NOTHING / 2.0, NOTHING / 2.0, NOTHING),
            false => {
                let round = if is_room { 0.0 } else { ROUND };
                let left = -most(&mut seen.iter().map(|s| -s.1)) - round;
                let right = most(&mut seen.iter().map(|s| s.1)) + round;
                let far = most(&mut seen.iter().map(|s| s.0));
                (
                    left.min(-ROUND / 10.0),
                    right.max(ROUND / 10.0),
                    far + PAST + round,
                )
            }
        };
        let (x, y) = turned(way, 1);
        let end = |across: f64| Point2::new(at.x + x * across, at.y + y * across);
        let low = self.elevation(level)?;
        let above = self
            .levels()
            .into_iter()
            .filter_map(|l| self.elevation(l).ok());
        let above = above.filter(|z| *z > low + ROUND).fold(f64::MAX, f64::min);
        let high = if above == f64::MAX {
            low + STOREY
        } else {
            above
        };
        let line = Line2::new(end(left), end(right));
        Ok((line, far, is_room.then_some([low, high])))
    }
}

impl Transaction<'_> {
    /// Adds an elevation that looks from a place towards another. In a room it
    /// shows the wall on that side of it, from floor to ceiling. Elsewhere it
    /// shows all that there is that way. Without anywhere to look it faces the
    /// nearest wall.
    pub fn create_elevation(
        &mut self,
        level: ElementId,
        at: Point2,
        towards: Option<Point2>,
    ) -> Result<ElementId> {
        crate::transaction::check_points(&[at])?;
        let model = BuildingModel::new(self);
        let nearest = || {
            let walls = model.walls().values();
            let sides = walls.flat_map(faces);
            let near = sides.map(|side| side.nearest(at));
            let gap = |p: &Point2| (p.x - at.x).hypot(p.y - at.y);
            near.min_by(|a, b| gap(a).total_cmp(&gap(b)))
        };
        let to = towards.or_else(nearest);
        let to = to.unwrap_or(Point2::new(at.x, at.y + ROUND));
        crate::transaction::check_points(&[to])?;
        let (dx, dy) = (to.x - at.x, to.y - at.y);
        let length = dx.hypot(dy);
        if length < SAME {
            return Err(Error::InvalidValue(
                "an elevation needs to look somewhere other than where it is".into(),
            ));
        }
        self.add_elevation(&model, level, at, (dx / length, dy / length))
    }

    fn add_elevation(
        &mut self,
        model: &BuildingModel,
        level: ElementId,
        at: Point2,
        way: Way,
    ) -> Result<ElementId> {
        let (line, depth, heights) = self.elevation_reach(model, level, at, way)?;
        let section = Section {
            name: self.elevation_name(at),
            line,
            depth,
            jogs: vec![],
            of: None,
            mark: Some(at),
            level: Some(level),
            blank: false,
            legend: false,
            is_copy: false,
        };
        section.check()?;
        let id = self.add_named(Category::Sections, Shape::Section(section))?;
        if let Some([low, high]) = heights {
            let upright = Upright {
                on: Some(Side::Section(id)),
                crop: Some(CropFrame {
                    low: [0.0, low],
                    high: [line.length(), high],
                    off: false,
                    unseen: false,
                }),
                ..Upright::default()
            };
            self.check_upright(&upright)?;
            self.write_upright(upright);
        }
        Ok(id)
    }

    /// Adds or deletes the elevation that looks so many quarter turns clockwise
    /// from one, from the same mark.
    pub fn set_elevation_beside(&mut self, id: ElementId, quarter: u8, on: bool) -> Result<()> {
        let Some((at, way)) = self.elevation_mark(id) else {
            return Err(crate::document::wrong_kind(id, "elevation with a mark"));
        };
        match (self.elevation_beside(id, quarter), on) {
            (Some(other), false) => self.delete(other).map(|_| ()),
            (None, true) => {
                let level = self.section(id)?.level;
                let level = level.filter(|l| self.elevation(*l).is_ok());
                let level = level.or(self.levels().first().copied());
                let level = level.ok_or(Error::NotFound(id))?;
                let model = BuildingModel::new(self);
                self.add_elevation(&model, level, at, turned(way, quarter))
                    .map(|_| ())
            }
            _ => Ok(()),
        }
    }
}
