//! Other projects shown in this one, and levels and grids copied from them
//! that are watched for changes.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::{Grid, Record, Shape};
use crate::site::Site;
use crate::stair::prism;
use crate::transaction::Transaction;
use crate::{
    BuildingModel, Category, Color, ComponentShape, Document, ElementId, Error, Line2, Loop,
    PlacedCloud, Point2, PointCloud, Prism, Result, Sides, Texture,
};

/// Where another project is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Link {
    pub level: ElementId,
    pub offset: f64,
    /// Where its own origin goes.
    pub position: Point2,
    pub rotation: f64,
    #[serde(default)]
    pub mirrored: bool,
    /// Where its file is.
    pub path: String,
}

/// A level or grid here that is watched against the one it was copied from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Monitor {
    pub link: ElementId,
    /// Its number in the other project.
    pub source: ElementId,
    pub copy: ElementId,
}

/// What this project needs to know of another. It is read from the other's
/// file each time, and never saved here.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Linked {
    prisms: Vec<Prism>,
    levels: Vec<(ElementId, String, f64)>,
    grids: Vec<(ElementId, String, Vec<Line2>)>,
    cloud: Option<Arc<PointCloud>>,
    /// What of it could not be read, if another program made it.
    lost: Vec<String>,
    /// Where it says that it is, if it does.
    pub(crate) survey: Option<crate::Survey>,
}

/// A copy that no longer matches what it was copied from.
#[derive(Debug, Clone, PartialEq)]
pub struct Drift {
    pub monitor: ElementId,
    pub copy: ElementId,
    pub change: String,
}

/// Faint, so that what belongs to this project stands out.
fn faded(color: Color) -> Color {
    let part = |v: u8| ((u16::from(v) + 3 * 250) / 4) as u8;
    Color {
        r: part(color.r),
        g: part(color.g),
        b: part(color.b),
    }
}

impl Linked {
    /// Everything built in a project, apart from what it links to itself.
    pub fn new(doc: &Document) -> Self {
        let model = BuildingModel::new(doc);
        let grey = |v| Color { r: v, g: v, b: v };
        let mut prisms = vec![];
        for wall in model.walls().values().filter(|w| !w.is_in_parts()) {
            let pieces = match wall.courses() {
                Some(courses) => courses.iter().flat_map(crate::WallShape::pieces).collect(),
                None => wall.pieces(),
            };
            for piece in pieces {
                let solid = piece.solid.iter();
                let blocks = solid.map(|(a, b)| prism(piece.outline(), *a, *b, grey(215)));
                prisms.extend(blocks);
            }
        }
        for slab in model.slabs().values() {
            let color = grey(200);
            if slab.faces.is_empty() {
                let parts = crate::cut::pieces(&slab.loops, &[], false).into_iter();
                prisms.extend(parts.map(|p| prism(p, slab.bottom, slab.top, color)));
                continue;
            }
            for face in &slab.faces {
                let (o, rise) = face.corners_up(slab.thickness / 2.0)[0];
                let rise_at = |p: Point2| face.height_at(p) - face.height_at(o);
                let tilt = (
                    rise_at(Point2::new(o.x + 1.0, o.y)),
                    rise_at(Point2::new(o.x, o.y + 1.0)),
                );
                let middle = face.corners_up(slab.thickness / 2.0);
                let outline: Loop = middle.iter().map(|(p, _)| *p).collect();
                let low = slab.bottom + rise;
                prisms.push(Prism {
                    tilt,
                    ..prism(outline, low, low + slab.thickness, color)
                });
            }
        }
        let mine = |c: &&ComponentShape| !matches!(c.category, Category::Links | Category::Mass);
        let parts = model.components().values().filter(mine);
        prisms.extend(parts.flat_map(|c| c.real_parts().cloned()));
        for prism in &mut prisms {
            prism.color = faded(prism.color);
            prism.texture = Texture::Plain;
            prism.inside = None;
        }
        let levels = doc.levels().into_iter().filter_map(|id| {
            let name = doc.name(id).ok()?.to_string();
            Some((id, name, doc.elevation(id).ok()?))
        });
        let grids: BTreeSet<_> = doc.grids().into_iter().map(|(id, _)| id).collect();
        let grids = grids.into_iter().filter_map(|id| {
            let parts = doc.grid_parts(id).ok()?;
            Some((id, doc.name(id).ok()?.into(), parts))
        });
        Self {
            prisms,
            levels: levels.collect(),
            grids: grids.collect(),
            cloud: None,
            lost: doc.project().received.map_or(vec![], |r| r.lost),
            survey: doc.survey_point().map(|_| doc.survey()),
        }
    }

    pub fn lost(&self) -> &[String] {
        &self.lost
    }

    /// What a scanner measured.
    pub fn of_cloud(cloud: Arc<PointCloud>) -> Self {
        Self {
            cloud: Some(cloud),
            ..Self::default()
        }
    }
}

impl Link {
    fn place_line(&self, line: &Line2) -> Line2 {
        let bulge = match self.mirrored {
            true => -line.bulge,
            false => line.bulge,
        };
        Line2::arc(self.place(line.start), self.place(line.end), bulge)
    }

    pub(crate) fn place(&self, p: Point2) -> Point2 {
        let (sin, cos) = self.rotation.sin_cos();
        let x = if self.mirrored { -p.x } else { p.x };
        Point2::new(
            self.position.x + x * cos - p.y * sin,
            self.position.y + x * sin + p.y * cos,
        )
    }

    fn placed(&self, cloud: Arc<PointCloud>, base: f64) -> PlacedCloud {
        PlacedCloud {
            cloud,
            position: self.position,
            rotation: self.rotation,
            mirrored: self.mirrored,
            up: base + self.offset,
        }
    }

    /// The other project as it appears here.
    pub fn shape(&self, id: ElementId, base: f64, linked: &Linked) -> ComponentShape {
        let up = base + self.offset;
        let cloud = linked.cloud.clone().map(|cloud| self.placed(cloud, base));
        let prisms = linked.prisms.iter().map(|p| {
            let placed = |l: &Loop| -> Loop { l.iter().map(|q| self.place(*q)).collect() };
            let mut outline = placed(&p.outline);
            let mut top = p.top.as_ref().map(placed);
            let (sin, cos) = self.rotation.sin_cos();
            let east = if self.mirrored { -p.tilt.0 } else { p.tilt.0 };
            let tilt = (east * cos - p.tilt.1 * sin, east * sin + p.tilt.1 * cos);
            if self.mirrored {
                // The other way round again, keeping the corner that heights go by.
                outline[1..].reverse();
                if let Some(top) = &mut top {
                    top[1..].reverse();
                }
            }
            Prism {
                outline,
                top,
                mesh: (p.mesh.as_ref())
                    .map(|m| m.placed(self.position, up, (cos, sin), self.mirrored)),
                low: p.low + up,
                high: p.high + up,
                tilt,
                sides: Sides {
                    turn: match self.mirrored {
                        true => std::f64::consts::PI - p.sides.turn,
                        false => p.sides.turn,
                    } + self.rotation,
                    ..p.sides
                },
                ..p.clone()
            }
        });
        ComponentShape {
            id,
            category: match &cloud {
                Some(_) => Category::PointClouds,
                None => Category::Links,
            },
            position: self.position,
            prisms: prisms.collect(),
            symbol: vec![],
            strokes: vec![],
            lines: vec![],
            cloud,
        }
    }
}

impl Document {
    pub(crate) fn link(&self, id: ElementId) -> Result<&Link> {
        match self.site(id)? {
            Site::Link(link) => Ok(link),
            _ => Err(wrong_kind(id, "linked project")),
        }
    }

    /// Every link, with where its file is.
    pub fn links(&self) -> Vec<(ElementId, &str)> {
        let links = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Site(Site::Link(link)) => Some((id, link.path.as_str())),
            _ => None,
        });
        links.collect()
    }

    /// What was read of a linked scan.
    pub fn cloud(&self, link: ElementId) -> Option<&PointCloud> {
        self.linked_to(link)?.cloud.as_deref()
    }

    /// Every scan that has been read, where it is.
    pub fn clouds(&self) -> Vec<PlacedCloud> {
        let links = self.links().into_iter();
        let clouds = links.filter_map(|(id, _)| {
            let link = self.link(id).ok()?;
            let cloud = self.linked_to(id)?.cloud.clone()?;
            Some(link.placed(cloud, self.elevation(link.level).ok()?))
        });
        clouds.collect()
    }

    /// Gives what was read from a linked file, or `None` if it could not be.
    /// This is no change to the project, but what shows it has to be updated.
    pub fn set_linked(&mut self, path: &str, linked: Option<Linked>) {
        let shown: Vec<_> = self
            .links()
            .into_iter()
            .filter(|(_, p)| *p == path)
            .collect();
        let shown: BTreeSet<_> = shown.into_iter().map(|(id, _)| id).collect();
        self.changed.extend(shown);
        match linked {
            Some(linked) => drop(self.linked.insert(path.into(), Arc::new(linked))),
            None => drop(self.linked.remove(path)),
        }
    }

    /// What of a link could not be read as it is, if another program made it.
    pub fn lost_in_link(&self, link: ElementId) -> &[String] {
        self.linked_to(link).map_or(&[], |l| &l.lost)
    }

    /// Whether the file of a link has been read.
    pub fn is_linked(&self, link: ElementId) -> bool {
        self.linked_to(link).is_some()
    }

    pub(crate) fn linked_to(&self, link: ElementId) -> Option<&Linked> {
        Some(self.linked.get(&self.link(link).ok()?.path)?)
    }

    pub fn monitors(&self) -> Vec<(ElementId, &Monitor)> {
        let others = self.others().filter_map(|(id, r)| match r {
            Record::Monitor(monitor) => Some((id, monitor)),
            _ => None,
        });
        others.collect()
    }

    pub(crate) fn check_monitor(&self, monitor: &Monitor) -> Result<()> {
        self.link(monitor.link)?;
        match &self.instance(monitor.copy)?.shape {
            Shape::Level(_) | Shape::Grid(_) => Ok(()),
            _ => Err(wrong_kind(monitor.copy, "level or grid")),
        }
    }

    /// What a watched copy should now be. `Err` if its link has not been read,
    /// and `None` if what it was copied from has gone.
    fn should_be(&self, monitor: &Monitor) -> Result<Option<Shape>> {
        let link = self.link(monitor.link)?;
        let linked = self.linked_to(monitor.link);
        let linked = linked.ok_or_else(|| Error::InvalidValue("that link is not loaded".into()))?;
        let up = self.level(link.level)?.elevation + link.offset;
        let level = linked.levels.iter().find(|(id, ..)| *id == monitor.source);
        if let Some((_, name, elevation)) = level {
            return Ok(Some(Shape::Level(crate::model::Level::new(
                name.clone(),
                elevation + up,
            ))));
        }
        let grid = linked.grids.iter().find(|(id, ..)| *id == monitor.source);
        Ok(grid.map(|(_, name, parts)| {
            let parts: Vec<_> = parts.iter().map(|line| link.place_line(line)).collect();
            Shape::Grid(Grid {
                name: name.clone(),
                line: parts[0],
                more: parts[1..].to_vec(),
                bubbles: self.grid_bubbles(monitor.copy).unwrap_or(Grid::usual()),
                elbows: self.grid_elbows(monitor.copy).unwrap_or_default(),
                scope_box: self.grid_scope_box(monitor.copy),
            })
        }))
    }

    /// Watched copies that no longer match. Those of links that have not been
    /// read are left out, as there is no telling.
    pub fn drifts(&self) -> Vec<Drift> {
        let drifts = self.monitors().into_iter().filter_map(|(id, monitor)| {
            let wanted = self.should_be(monitor).ok()?;
            let now = &self.instance(monitor.copy).ok()?.shape;
            let name = now.name().unwrap_or_default();
            let change = match (now, wanted) {
                (_, None) => format!("{name} has been deleted there"),
                (Shape::Level(now), Some(Shape::Level(to))) => {
                    let by = to.elevation - now.elevation;
                    match by.abs() < 0.01 {
                        true => return None,
                        false => format!("{name} has moved by {by:+.0} mm there"),
                    }
                }
                (Shape::Grid(now), Some(Shape::Grid(to)))
                    if !(now.more.is_empty() && to.more.is_empty()) =>
                {
                    let apart = |p, q| Line2::new(p, q).length();
                    let parts = now.parts().zip(to.parts());
                    let by = parts.map(|(a, b)| {
                        let half = |l: Line2| l.at(l.length() / 2.0);
                        let ends = apart(a.start, b.start).max(apart(a.end, b.end));
                        ends.max(apart(half(a), half(b)))
                    });
                    let by = by.fold(0.0, f64::max);
                    match now.more.len() == to.more.len() {
                        true if by < 0.5 => return None,
                        true => format!("{name} has moved by up to {by:.0} mm there"),
                        false => format!("{name} turns in other places there"),
                    }
                }
                (Shape::Grid(now), Some(Shape::Grid(to))) => {
                    let off = |p| Line2::new(to.line.nearest(p), p).length();
                    let ends = [now.line.start, now.line.end].map(|p| {
                        let (a, b) = (to.line.start, to.line.end);
                        // Grids can be drawn longer or shorter without moving.
                        let (dx, dy) = to.line.direction_at(0.0);
                        let along = (p.x - a.x) * dx + (p.y - a.y) * dy;
                        match (0.0..=Line2::new(a, b).length()).contains(&along) {
                            true => off(p),
                            false => ((p.x - a.x) * dy - (p.y - a.y) * dx).abs(),
                        }
                    });
                    let by = ends[0].max(ends[1]);
                    match by < 0.5 {
                        true => return None,
                        false => format!("{name} has moved by up to {by:.0} mm there"),
                    }
                }
                _ => format!("{name} is not the same kind of thing there"),
            };
            Some(Drift {
                monitor: id,
                copy: monitor.copy,
                change,
            })
        });
        drifts.collect()
    }
}

impl Transaction<'_> {
    /// Shows another project in this one, with its origin at a place.
    pub fn create_link(
        &mut self,
        level: ElementId,
        position: Point2,
        path: &str,
    ) -> Result<ElementId> {
        self.add_site(Site::Link(Link {
            level,
            offset: 0.0,
            position,
            rotation: 0.0,
            mirrored: false,
            path: path.into(),
        }))
    }

    /// Copies every level and grid of a link, and watches them for changes.
    /// One that is here already is watched rather than copied again. Returns
    /// how many are newly watched.
    pub fn copy_and_monitor(&mut self, link: ElementId) -> Result<usize> {
        let linked = self.linked_to(link);
        let linked = linked.ok_or_else(|| Error::InvalidValue("that link is not loaded".into()))?;
        let sources = linked.levels.iter().map(|(id, ..)| *id);
        let sources: Vec<_> = sources
            .chain(linked.grids.iter().map(|(id, ..)| *id))
            .collect();
        let mut count = 0;
        for source in sources {
            let all = self.monitors();
            let known = |m: &Monitor| m.link == link && m.source == source;
            if all.iter().any(|(_, m)| known(m)) {
                continue;
            }
            let mut monitor = Monitor {
                link,
                source,
                copy: link,
            };
            let Some(wanted) = self.should_be(&monitor)? else {
                continue;
            };
            let here = self.instances().find(|(_, i)| match (&i.shape, &wanted) {
                (Shape::Level(a), Shape::Level(b)) => (a.elevation - b.elevation).abs() < 1.0,
                (Shape::Grid(a), Shape::Grid(b)) => {
                    let near = |p, q| Line2::new(p, q).length() < 1.0;
                    let is_same =
                        |(a, b): (Line2, Line2)| near(a.start, b.start) && near(a.end, b.end);
                    a.more.len() == b.more.len() && a.parts().zip(b.parts()).all(is_same)
                }
                _ => false,
            });
            let here = here.map(|(id, _)| id);
            monitor.copy = match (here, wanted) {
                (Some(id), _) => id,
                (None, Shape::Level(level)) => {
                    let name = self.free_datum_name(&level.name);
                    self.create_level(Some(&name), level.elevation)?
                }
                (None, Shape::Grid(grid)) => {
                    let name = self.free_datum_name(&grid.name);
                    self.create_jointed_grid(Some(&name), &grid.parts().collect::<Vec<_>>())?
                }
                _ => continue,
            };
            self.add(Record::Monitor(monitor));
            count += 1;
        }
        Ok(count)
    }

    /// The name itself, or with a number after it if a level or grid has it.
    fn free_datum_name(&self, name: &str) -> String {
        let taken: BTreeSet<_> = self
            .instances()
            .filter_map(|(_, i)| i.shape.name())
            .collect();
        let mut names = (2..).map(|n| format!("{name} ({n})"));
        match taken.contains(name) {
            true => names
                .find(|n| !taken.contains(n.as_str()))
                .unwrap_or_default(),
            false => name.into(),
        }
    }

    /// Makes a watched copy match again: moved, or deleted if the other has gone.
    pub fn accept_drift(&mut self, monitor: ElementId) -> Result<()> {
        let Record::Monitor(found) = self.record(monitor)?.clone() else {
            return Err(wrong_kind(monitor, "watched copy"));
        };
        match self.should_be(&found)? {
            None => self.delete(found.copy).map(|_| ()),
            Some(Shape::Level(level)) => self.move_level(found.copy, level.elevation),
            Some(shape) => {
                let name = self.name(found.copy)?.to_string();
                self.update_instance(found.copy, |i| {
                    i.shape = shape;
                    i.shape.set_name(&name);
                })
            }
        }
    }
}
