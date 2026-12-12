//! Elevations and sections: what lies on their planes, and levels in them.

use glam::DVec2;
use paramaxis_core::{BuildingModel, ElementId, Line2, Point2};

use crate::geometry::{direction, point, vec};

/// A direction the whole building is seen from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Facing {
    North,
    East,
    South,
    West,
}

impl Facing {
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    pub fn name(self) -> &'static str {
        match self {
            Self::North => "North",
            Self::East => "East",
            Self::South => "South",
            Self::West => "West",
        }
    }
}

/// An upright plane that a view is drawn on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// Where the view's horizontal coordinate is zero.
    origin: DVec2,
    /// Direction the view looks in.
    forward: DVec2,
}

impl Plane {
    /// The named elevation: the south one looks north, at the south side.
    pub fn facing(facing: Facing) -> Self {
        let forward = match facing {
            Facing::North => DVec2::NEG_Y,
            Facing::East => DVec2::NEG_X,
            Facing::South => DVec2::Y,
            Facing::West => DVec2::X,
        };
        Self {
            origin: DVec2::ZERO,
            forward,
        }
    }

    /// A section along a line, looking to the left of it.
    pub fn section(line: Line2) -> Self {
        Self {
            origin: vec(line.start),
            forward: direction(line).perp(),
        }
    }

    fn right(&self) -> DVec2 {
        -self.forward.perp()
    }

    /// Direction the view looks in, as a plan vector.
    pub fn forward(&self) -> (f64, f64) {
        self.forward.into()
    }

    /// How far right a point appears.
    pub fn across(&self, p: Point2) -> f64 {
        (vec(p) - self.origin).dot(self.right())
    }

    /// How far beyond the plane a point is.
    pub fn beyond(&self, p: Point2) -> f64 {
        (vec(p) - self.origin).dot(self.forward)
    }

    /// The point in plan that is `across` to the right and `beyond` the plane.
    pub fn point(&self, across: f64, beyond: f64) -> Point2 {
        point(self.origin + self.right() * across + self.forward * beyond)
    }

    /// Where the plane crosses an outline in plan, as pairs of entry and exit.
    fn crossings(&self, outlines: &[&[Point2]]) -> Vec<(f64, f64)> {
        let mut at: Vec<f64> = vec![];
        for outline in outlines {
            let next = outline.iter().cycle().skip(1);
            for (a, b) in outline.iter().zip(next) {
                let (p, q) = (self.beyond(*a), self.beyond(*b));
                if (p > 0.0) != (q > 0.0) {
                    let part = p / (p - q);
                    at.push(self.across(*a) * (1.0 - part) + self.across(*b) * part);
                }
            }
        }
        at.sort_by(f64::total_cmp);
        let (pairs, _) = at.as_chunks::<2>();
        pairs.iter().map(|[a, b]| (*a, *b)).collect()
    }
}

/// Part of an element where a section cuts through it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutFace {
    pub id: ElementId,
    /// Left and right edges, across the view.
    pub across: (f64, f64),
    /// Bottom and top elevations.
    pub heights: (f64, f64),
}

/// Everything solid that a section passes through.
pub fn cut_faces(model: &BuildingModel, plane: &Plane) -> Vec<CutFace> {
    let mut faces = vec![];
    for (id, wall) in model.walls() {
        for piece in wall.pieces() {
            for across in plane.crossings(&[&piece.outline()]) {
                let solid = piece.solid.iter();
                faces.extend(solid.map(|heights| CutFace {
                    id: *id,
                    across,
                    heights: *heights,
                }));
            }
        }
    }
    for (id, slab) in model.slabs() {
        let loops: Vec<_> = slab.loops.iter().map(|l| &l[..]).collect();
        for across in plane.crossings(&loops) {
            faces.push(CutFace {
                id: *id,
                across,
                heights: (slab.bottom, slab.top),
            });
        }
    }
    faces
}

/// Left and right, then bottom and top, of everything built, as seen on a plane.
pub fn extent(model: &BuildingModel, plane: &Plane) -> Option<[(f64, f64); 2]> {
    let walls = model.walls().values().flat_map(|w| {
        let g = &w.geometry;
        let heights = [g.base_elevation, g.top_elevation];
        w.outline().into_iter().zip(heights.into_iter().cycle())
    });
    let slabs = model.slabs().values().flat_map(|s| {
        let points = s.loops.iter().flatten().copied();
        points.zip([s.bottom, s.top].into_iter().cycle())
    });
    walls.chain(slabs).fold(None, |extent, (p, z)| {
        let x = plane.across(p);
        Some(match extent {
            None => [(x, x), (z, z)],
            Some([(a, b), (c, d)]) => [(a.min(x), b.max(x)), (c.min(z), d.max(z))],
        })
    })
}

/// How far beyond a plane the nearest and furthest parts of the building are.
pub fn depths(model: &BuildingModel, plane: &Plane) -> Option<(f64, f64)> {
    let walls = model.walls().values().flat_map(|w| w.outline());
    let slabs = model.slabs().values().flat_map(|s| &s.loops);
    let points = walls.chain(slabs.flatten().copied());
    points.map(|p| plane.beyond(p)).fold(None, |range, d| {
        let (a, b) = range.unwrap_or((d, d));
        Some((a.min(d), b.max(d)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paramaxis_core::{Category, Document, WallExtent, WallPlacement};

    /// Two walls 200 mm thick and 3 m high running north, at x = 0 and 5 m,
    /// with a floor under both that has a hole between them.
    fn building() -> Document {
        let mut doc = Document::new();
        let wall_type = doc.default_wall_type();
        let floor_type = doc.types_in(Category::Floors)[0];
        doc.transact("Building", |t| {
            let level = t.create_level(None, 0.0)?;
            for x in [0.0, 5000.0] {
                let line = Line2::new(Point2::new(x, 0.0), Point2::new(x, 4000.0));
                let up = WallExtent::Up(3000.0);
                t.create_wall(&WallPlacement::new(wall_type, level, line, up))?;
            }
            let square = |a: f64, b: f64, c: f64, d: f64| {
                vec![
                    Point2::new(a, b),
                    Point2::new(c, b),
                    Point2::new(c, d),
                    Point2::new(a, d),
                ]
            };
            let loops = vec![
                square(-100.0, 0.0, 5100.0, 4000.0),
                square(2000.0, 1000.0, 3000.0, 3000.0),
            ];
            t.create_slab(floor_type, level, 0.0, loops)
        })
        .unwrap();
        doc
    }

    #[test]
    fn sections_cut_walls_and_floors() {
        let model = BuildingModel::new(&building());
        let at = |x, y| Point2::new(x, y);
        let spans = |line| {
            let faces = cut_faces(&model, &Plane::section(line));
            let mut spans: Vec<_> = faces.iter().map(|f| (f.across, f.heights)).collect();
            spans.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.1.0.total_cmp(&b.1.0)));
            spans
        };
        // West to east through the hole, looking north, starting 1 m outside.
        assert_eq!(
            spans(Line2::new(at(-1000.0, 2000.0), at(6000.0, 2000.0))),
            [
                ((900.0, 3000.0), (-200.0, 0.0)),
                ((900.0, 1100.0), (0.0, 3000.0)),
                ((4000.0, 6100.0), (-200.0, 0.0)),
                ((5900.0, 6100.0), (0.0, 3000.0)),
            ]
        );
        // The other way round, right and left change places.
        let back = spans(Line2::new(at(6000.0, 2000.0), at(-1000.0, 2000.0)));
        assert_eq!(back[0].0, (900.0, 3000.0));
        assert_eq!(spans(Line2::new(at(0.0, 9000.0), at(1.0, 9000.0))), []);
    }

    #[test]
    fn planes_place_points_as_they_are_seen() {
        let p = Point2::new(1000.0, 7000.0);
        let seen = |facing| {
            let plane = Plane::facing(facing);
            (plane.across(p), plane.beyond(p))
        };
        // Facing north from the south, east is to the right.
        assert_eq!(seen(Facing::South), (1000.0, 7000.0));
        assert_eq!(seen(Facing::North), (-1000.0, -7000.0));
        assert_eq!(seen(Facing::West), (-7000.0, 1000.0));
        assert_eq!(seen(Facing::East), (7000.0, -1000.0));
        for facing in Facing::ALL {
            let plane = Plane::facing(facing);
            assert_eq!(plane.point(plane.across(p), plane.beyond(p)), p);
        }
    }

    #[test]
    fn the_extent_covers_everything() {
        let model = BuildingModel::new(&building());
        let south = extent(&model, &Plane::facing(Facing::South)).unwrap();
        assert_eq!(south, [(-100.0, 5100.0), (-200.0, 3000.0)]);
        let empty = BuildingModel::new(&Document::new());
        assert_eq!(extent(&empty, &Plane::facing(Facing::South)), None);
    }
}
