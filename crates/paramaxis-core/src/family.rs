//! What loadable families are made of: parts whose sizes are formulas of the
//! family's own parameters. Also families as files.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::family_plane::{self, FamilyPlane};
use crate::formula::{Formula, Symbol};
use crate::geometry::MIN_SIZE;
use crate::model::{Component, Record, Shape};
use crate::parameter::Binding;
use crate::slab::signed_area;
use crate::transaction::Transaction;
use crate::{
    BuiltIn, Category, Color, DataType, Design, DetailLevel, Document, ElementId, Error,
    FamilyKind, Levels, Line2, Loop, Mesh, NewParameter, ParameterScope, PlacedMesh, Point2,
    Result, Sides, Sight, Texture, Value,
};

/// One part of a family. Its sizes are formulas, in which a number without a
/// unit is in millimetres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Solid {
    pub name: String,
    pub shape: SolidShape,
    pub color: Color,
    /// The parameter of its family that says what material it is of, if one
    /// does. Where that is no material, it is of its colour.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// A condition for it to be there at all. Always, if blank.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub visible: String,
    /// Whether plans show it.
    pub in_plan: bool,
    /// Whether those that cut through it show it even so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub when_cut: bool,
    /// Whether elevations and sections show it that look at the front or back
    /// of what is placed. Those in between go by the nearer side.
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    pub in_front: bool,
    /// The same for those that look at its left or right.
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    pub in_side: bool,
    /// How detailed a view has to be, or not be, to show it.
    #[serde(default, skip_serializing_if = "Levels::is_all")]
    pub levels: Levels,
    /// Whether it is taken out of the parts before it, rather than added.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub void: bool,
    /// The subcategory of its family's category that it is drawn as, if any,
    /// by its name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub part: String,
}

fn yes() -> bool {
    true
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

/// All shapes stand upright. In doors and windows, x runs along the wall from
/// the middle of the opening, y towards the exterior from the middle of the
/// wall, and z up from the sill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SolidShape {
    Box {
        from: [String; 3],
        to: [String; 3],
    },
    Cylinder {
        centre: [String; 2],
        radius: String,
        from: String,
        to: String,
    },
    /// A closed outline, with its corners in order.
    Extrusion {
        corners: Vec<[String; 2]>,
        from: String,
        to: String,
    },
    /// From one outline at the bottom to another at the top. Each corner goes
    /// straight to the one in the same place in the other list.
    Blend {
        corners: Vec<[String; 2]>,
        top: Vec<[String; 2]>,
        from: String,
        to: String,
    },
    /// Turned about an upright axis, as on a lathe.
    Turned {
        centre: [String; 2],
        /// Its radius at each height, from the bottom up.
        profile: Vec<[String; 2]>,
    },
    /// So wide and high all along a path in plan. It is closed if the path ends
    /// where it starts.
    Strip {
        path: Vec<[String; 2]>,
        width: String,
        from: String,
        to: String,
    },
    /// A closed profile carried along a path in plan, as a moulding or a rail
    /// is. The profile's corners are across, to the left of the way the path
    /// goes, and up. It is closed if the path ends where it starts.
    Sweep {
        path: Vec<[String; 2]>,
        profile: Vec<[String; 2]>,
        /// How far the profile is moved across and up.
        offset: [String; 2],
        /// How far the profile is turned, anticlockwise, in degrees.
        #[serde(default, skip_serializing_if = "is_zero")]
        angle: f64,
        /// Whether the profile is turned over, left for right.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip: bool,
    },
    /// A closed profile turned about an upright axis, from one angle to
    /// another. The profile's corners are a radius and a height, and one that
    /// keeps off the axis leaves a hollow.
    Revolve {
        centre: [String; 2],
        profile: Vec<[String; 2]>,
        /// Degrees anticlockwise from east, where it starts and ends.
        start: f64,
        end: f64,
    },
    /// Not solid: lines that only plans show, from each point to the next.
    Line {
        path: Vec<[String; 2]>,
    },
    /// The same, round a centre from one point to the direction of another,
    /// the shorter way.
    Arc {
        centre: [String; 2],
        from: [String; 2],
        to: [String; 2],
    },
    /// Writing, with its middle at a point. Only symbols and detail items have
    /// it. Names of parameters between braces stand for their values.
    Words {
        at: [String; 2],
        /// How tall its capitals are.
        height: String,
        says: String,
    },
    /// Any shape at all, as another program made it. It has no formulas.
    Mesh(Arc<Mesh>),
}

/// A line that plans show for something placed, where it was drawn as part of
/// its family.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SymbolLine {
    pub line: Line2,
    /// The elevation of what it is for.
    pub at: f64,
    pub levels: Levels,
    /// The object style of the subcategory that it is drawn as, if any.
    pub part: Option<ElementId>,
}

/// An upright solid with the same outline all the way up. Its bottom and top
/// may slope, both alike.
#[derive(Debug, Clone, PartialEq)]
pub struct Prism {
    pub outline: Loop,
    /// Heights of the bottom and top at the first corner.
    pub low: f64,
    pub high: f64,
    /// How much both rise for each millimetre east and north.
    pub tilt: (f64, f64),
    /// Corners of the top, each over the same one of the outline, if it leans
    /// or tapers. Its bottom and top are then level.
    pub top: Option<Loop>,
    pub color: Color,
    pub in_plan: bool,
    /// Whether plans that cut through it show it even so.
    pub when_cut: bool,
    pub sides: Sides,
    /// Its sides stand for a curve, so the edges between them are not shown.
    pub is_round: bool,
    /// None of its edges are shown, as lines that go with it are there instead.
    pub is_bare: bool,
    /// What it looks like close to.
    pub texture: Texture,
    /// How the sides that face one way look, if not like the rest.
    pub inside: Option<Inside>,
    /// The levels of detail that show it.
    pub levels: Levels,
    /// The object style of the subcategory that it is drawn as, if any.
    pub part: Option<ElementId>,
    /// Its real shape, if it is not upright. The rest is then what that covers
    /// as seen from above, between its lowest and highest points.
    pub mesh: Option<PlacedMesh>,
}

/// The look of the sides of a solid that face one way in plan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Inside {
    /// One unit long.
    pub way: (f64, f64),
    pub color: Color,
    pub texture: Texture,
}

impl Prism {
    /// The bits of the views that do not show it, as [`Sight::bits`] gives them.
    pub fn unseen(&self) -> u32 {
        self.levels.missing() | self.sides.missing()
    }

    /// Whether plans cut at an elevation show it.
    pub fn is_on_plan(&self, cut: f64) -> bool {
        let (low, high) = self.extent();
        self.in_plan || self.when_cut && low <= cut && high >= cut
    }

    pub fn volume(&self) -> f64 {
        if let Some(mesh) = &self.mesh {
            return mesh.mesh.volume();
        }
        let (low, high) = self.extent();
        signed_area(&self.outline).abs() * (high - low)
    }

    /// What a plan cut at an elevation shows of it, holes included.
    pub fn in_plan_at(&self, cut: f64) -> Vec<Loop> {
        let Some(mesh) = &self.mesh else {
            return vec![self.outline.clone()];
        };
        let (low, high) = self.extent();
        match low < cut && cut < high {
            // What is lower can be wider, as a desk with a screen on it.
            true => mesh.between(low, cut),
            false => mesh.from_above(),
        }
    }

    /// How much higher a point in plan is than the first corner.
    pub fn rise_at(&self, p: Point2) -> f64 {
        let from = self.outline[0];
        self.tilt.0 * (p.x - from.x) + self.tilt.1 * (p.y - from.y)
    }

    /// Corners of the top as seen from above.
    pub fn top_outline(&self) -> &[Point2] {
        self.top.as_deref().unwrap_or(&self.outline)
    }

    /// Its outline at an elevation between its bottom and its top.
    pub fn outline_at(&self, elevation: f64) -> Loop {
        let Some(top) = &self.top else {
            return self.outline.clone();
        };
        let t = ((elevation - self.low) / (self.high - self.low).max(1e-9)).clamp(0.0, 1.0);
        let pairs = self.outline.iter().zip(top);
        pairs
            .map(|(a, b)| Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t))
            .collect()
    }

    /// Elevations of its lowest and highest points.
    pub fn extent(&self) -> (f64, f64) {
        let rises = || self.outline.iter().map(|p| self.rise_at(*p));
        let least = rises().fold(f64::INFINITY, f64::min);
        let most = rises().fold(f64::NEG_INFINITY, f64::max);
        (self.low + least, self.high + most)
    }
}

/// Something made of parts, as built: from a family, or a stair and the like.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentShape {
    pub id: ElementId,
    pub category: Category,
    pub position: Point2,
    pub prisms: Vec<Prism>,
    /// Lines that plans show on top, such as the way up a stair.
    pub symbol: Vec<Line2>,
    /// Lines by themselves, by the ends of each in plan and their elevations.
    pub strokes: Vec<[(Point2, f64); 2]>,
    /// Lines in plans that were drawn as parts of its family.
    pub lines: Vec<SymbolLine>,
    /// What a scanner measured, in place of any of those.
    pub cloud: Option<crate::PlacedCloud>,
}

impl ComponentShape {
    /// Its parts that a view shows, if it is not a plan that leaves them out.
    pub fn parts_at(&self, sight: impl Into<Sight>) -> impl Iterator<Item = &Prism> + Clone {
        let sight = sight.into().bits();
        self.prisms.iter().filter(move |p| p.unseen() & sight == 0)
    }

    /// What it really is, rather than something simpler that stands for it.
    pub fn real_parts(&self) -> impl Iterator<Item = &Prism> + Clone {
        self.parts_at(DetailLevel::Fine)
    }

    /// Elevations of its lowest and highest points.
    pub fn extent(&self) -> (f64, f64) {
        if let Some(cloud) = &self.cloud {
            return cloud.extent();
        }
        let ends = || {
            let lines = self.lines.iter().map(|l| l.at);
            self.strokes.iter().flatten().map(|(_, z)| *z).chain(lines)
        };
        let low = self.prisms.iter().map(|p| p.extent().0).chain(ends());
        let high = self.prisms.iter().map(|p| p.extent().1).chain(ends());
        (
            low.fold(f64::INFINITY, f64::min),
            high.fold(f64::NEG_INFINITY, f64::max),
        )
    }
}

/// What building many components in a row can share.
pub(crate) struct Built {
    /// Parts by type, thickness of wall, and what each has of its own that they
    /// may depend on.
    prisms: HashMap<(ElementId, u64, String), Vec<Prism>>,
    varying: BTreeSet<ElementId>,
}

impl Built {
    pub fn new(doc: &Document) -> Self {
        Self {
            prisms: HashMap::new(),
            varying: doc.varying_families(),
        }
    }
}

/// Stand-ins for the built-in sizes that parts of doors and windows can use.
pub(crate) const WIDTH: ElementId = ElementId(u64::MAX);
pub(crate) const HEIGHT: ElementId = ElementId(u64::MAX - 1);
const DEPTH: ElementId = ElementId(u64::MAX - 2);

/// How finely round parts are divided.
const SIDES: u32 = 24;

impl SolidShape {
    /// Whether it is only for plans, and nothing that is really there.
    pub fn is_line(&self) -> bool {
        matches!(
            self,
            Self::Line { .. } | Self::Arc { .. } | Self::Words { .. }
        )
    }

    fn is_drawn(&self) -> bool {
        matches!(self, Self::Line { .. } | Self::Arc { .. })
    }

    /// Parameters that it has the names of in what it says.
    fn mentions(&self) -> impl Iterator<Item = &str> {
        let says = match self {
            Self::Words { says, .. } => says,
            _ => "",
        };
        crate::symbols::names_in(says)
    }

    /// Its lines, from the values of its formulas.
    fn drawn(&self, v: &[f64]) -> Vec<Line2> {
        let at = |i: usize| Point2::new(v[2 * i], v[2 * i + 1]);
        match self {
            Self::Line { path } => {
                let lines = (1..path.len()).map(|i| Line2::new(at(i - 1), at(i)));
                lines.filter(|l| l.length() >= MIN_SIZE).collect()
            }
            Self::Arc { .. } => {
                let (centre, from, to) = (at(0), at(1), at(2));
                let far = |p: Point2| (p.x - centre.x).hypot(p.y - centre.y);
                if far(from) < MIN_SIZE || far(to) < MIN_SIZE {
                    return vec![];
                }
                let left = Line2::new(centre, from).left_of(to) >= 0.0;
                let arc = Line2::around(centre, from, to, left);
                // Right round to where it starts would be nothing.
                let drawn = arc.length() >= MIN_SIZE && arc.bulge.is_finite();
                drawn.then_some(arc).into_iter().collect()
            }
            _ => vec![],
        }
    }

    /// Its formulas, all of which give lengths.
    pub fn formulas(&self) -> Vec<&String> {
        match self {
            Self::Box { from, to } => from.iter().chain(to).collect(),
            Self::Cylinder {
                centre,
                radius,
                from,
                to,
            } => centre.iter().chain([radius, from, to]).collect(),
            Self::Extrusion { corners, from, to } => {
                corners.iter().flatten().chain([from, to]).collect()
            }
            Self::Blend {
                corners,
                top,
                from,
                to,
            } => {
                let both = corners.iter().chain(top);
                both.flatten().chain([from, to]).collect()
            }
            Self::Turned { centre, profile } => {
                centre.iter().chain(profile.iter().flatten()).collect()
            }
            Self::Strip {
                path,
                width,
                from,
                to,
            } => path.iter().flatten().chain([width, from, to]).collect(),
            Self::Sweep {
                path,
                profile,
                offset,
                ..
            } => path
                .iter()
                .chain(profile)
                .chain([offset])
                .flatten()
                .collect(),
            Self::Revolve {
                centre, profile, ..
            } => centre.iter().chain(profile.iter().flatten()).collect(),
            Self::Line { path } => path.iter().flatten().collect(),
            Self::Arc { centre, from, to } => centre.iter().chain(from).chain(to).collect(),
            Self::Words { at, height, .. } => at.iter().chain([height]).collect(),
            Self::Mesh(_) => vec![],
        }
    }

    pub fn formulas_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Box { from, to } => from.iter_mut().chain(to).collect(),
            Self::Cylinder {
                centre,
                radius,
                from,
                to,
            } => centre.iter_mut().chain([radius, from, to]).collect(),
            Self::Extrusion { corners, from, to } => {
                corners.iter_mut().flatten().chain([from, to]).collect()
            }
            Self::Blend {
                corners,
                top,
                from,
                to,
            } => {
                let both = corners.iter_mut().chain(top);
                both.flatten().chain([from, to]).collect()
            }
            Self::Turned { centre, profile } => centre
                .iter_mut()
                .chain(profile.iter_mut().flatten())
                .collect(),
            Self::Strip {
                path,
                width,
                from,
                to,
            } => path.iter_mut().flatten().chain([width, from, to]).collect(),
            Self::Sweep {
                path,
                profile,
                offset,
                ..
            } => path
                .iter_mut()
                .chain(profile)
                .chain([offset])
                .flatten()
                .collect(),
            Self::Revolve {
                centre, profile, ..
            } => centre
                .iter_mut()
                .chain(profile.iter_mut().flatten())
                .collect(),
            Self::Line { path } => path.iter_mut().flatten().collect(),
            Self::Arc { centre, from, to } => centre.iter_mut().chain(from).chain(to).collect(),
            Self::Words { at, height, .. } => at.iter_mut().chain([height]).collect(),
            Self::Mesh(_) => vec![],
        }
    }

    /// Places of its formulas that are an x and a y, such as those of a corner.
    pub fn points(&self) -> Vec<(usize, usize)> {
        let pairs = |count: usize| (0..count).map(|i| (2 * i, 2 * i + 1)).collect();
        match self {
            Self::Box { .. } => vec![(0, 1), (3, 1), (3, 4), (0, 4)],
            Self::Cylinder { .. }
            | Self::Turned { .. }
            | Self::Revolve { .. }
            | Self::Words { .. } => vec![(0, 1)],
            Self::Extrusion { corners, .. } => pairs(corners.len()),
            Self::Blend { corners, top, .. } => pairs(corners.len() + top.len()),
            Self::Strip { path, .. } | Self::Sweep { path, .. } | Self::Line { path } => {
                pairs(path.len())
            }
            Self::Arc { .. } => pairs(3),
            Self::Mesh(_) => vec![],
        }
    }

    /// Builds it from the values of its formulas, in order: each part of it as
    /// an outline, that of its top if it differs, its bottom and its height.
    fn build(&self, v: &[f64]) -> Vec<(Loop, Option<Loop>, f64, f64)> {
        let pairs = |from: usize, count: usize| -> Loop {
            let at = |i: usize| Point2::new(v[from + 2 * i], v[from + 2 * i + 1]);
            (0..count).map(at).collect()
        };
        let round = |centre: Point2, radius: f64| -> Loop {
            let corner = |i| {
                let turn = std::f64::consts::TAU * f64::from(i) / f64::from(SIDES);
                Point2::new(
                    centre.x + radius * turn.cos(),
                    centre.y + radius * turn.sin(),
                )
            };
            (0..SIDES).map(corner).collect()
        };
        match self {
            Self::Blend { corners, top, .. } => {
                let mut low = pairs(0, corners.len());
                let mut high = pairs(corners.len() * 2, top.len());
                if low.len() > 2 && signed_area(&low) < 0.0 {
                    low.reverse();
                    high.reverse();
                }
                vec![(low, Some(high), v[v.len() - 2], v[v.len() - 1])]
            }
            Self::Turned { profile, .. } => {
                let centre = Point2::new(v[0], v[1]);
                let steps = pairs(2, profile.len());
                // A point would have no area to draw.
                let ring = |p: Point2| round(centre, p.x.max(0.5));
                let steps = steps.windows(2).filter(|w| w[1].y - w[0].y > 0.01);
                steps
                    .map(|w| (ring(w[0]), Some(ring(w[1])), w[0].y, w[1].y))
                    .collect()
            }
            Self::Sweep {
                path,
                profile,
                angle,
                flip,
                ..
            } => {
                let path = pairs(0, path.len());
                let (dx, dy) = (v[v.len() - 2], v[v.len() - 1]);
                let (sin, cos) = angle.to_radians().sin_cos();
                let corner = |p: Point2| {
                    let (x, y) = (p.x * cos - p.y * sin, p.x * sin + p.y * cos);
                    let x = if *flip { -x } else { x };
                    Point2::new(x + dx, y + dy)
                };
                let shape: Loop = pairs(path.len() * 2, profile.len())
                    .into_iter()
                    .map(corner)
                    .collect();
                let mut built = vec![];
                for Slice {
                    low,
                    high,
                    near,
                    far,
                } in bands(&shape)
                {
                    let below = band(&path, near.0, far.0);
                    let above = band(&path, near.1, far.1);
                    for (bottom, top) in below.into_iter().zip(above) {
                        built.push((bottom, Some(top), low, high));
                    }
                }
                built
            }
            Self::Revolve {
                profile,
                start,
                end,
                ..
            } => {
                let centre = Point2::new(v[0], v[1]);
                let shape = pairs(2, profile.len());
                let mut span = end - start;
                if span <= 0.0 {
                    span += 360.0;
                }
                let span = span.min(360.0);
                // Pieces of half a turn at most, so that each is one outline.
                let pieces = (span / 180.0).ceil().max(1.0) as usize;
                let mut built = vec![];
                for Slice {
                    low,
                    high,
                    near: inner,
                    far: outer,
                } in bands(&shape)
                {
                    for k in 0..pieces {
                        let from = start + span * k as f64 / pieces as f64;
                        let to = start + span * (k + 1) as f64 / pieces as f64;
                        let solid = inner.0.max(0.0) < 0.5 && inner.1.max(0.0) < 0.5;
                        let bottom = sector(centre, inner.0, outer.0, from, to, solid);
                        let top = sector(centre, inner.1, outer.1, from, to, solid);
                        built.push((bottom, Some(top), low, high));
                    }
                }
                built
            }
            Self::Strip { path, .. } => {
                let path = pairs(0, path.len());
                let half = v[v.len() - 3] / 2.0;
                let parts = strip(&path, half).into_iter();
                parts
                    .map(|outline| (outline, None, v[v.len() - 2], v[v.len() - 1]))
                    .collect()
            }
            _ => {
                let (outline, low, high) = self.upright(v);
                vec![(outline, None, low, high)]
            }
        }
    }

    fn check_lists(&self) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        match self {
            Self::Blend { corners, top, .. } if corners.len() != top.len() => {
                invalid("the top of a blend needs as many corners as its bottom")
            }
            Self::Turned { profile, .. } if profile.len() < 2 => {
                invalid("a turned part needs its radius at two heights or more")
            }
            Self::Strip { path, .. } if path.len() < 2 => {
                invalid("a strip needs a path of two points or more")
            }
            Self::Sweep { path, .. } if path.len() < 2 => {
                invalid("a sweep needs a path of two points or more")
            }
            Self::Sweep { profile, .. } | Self::Revolve { profile, .. } if profile.len() < 3 => {
                invalid("a profile needs three corners or more")
            }
            Self::Revolve { start, end, .. } if !start.is_finite() || !end.is_finite() => {
                invalid("the angles of a revolve have to be numbers")
            }
            Self::Sweep { angle, .. } if !angle.is_finite() => {
                invalid("the angle of a profile has to be a number")
            }
            _ => Ok(()),
        }
    }

    /// Those with one outline from top to bottom.
    fn upright(&self, v: &[f64]) -> (Loop, f64, f64) {
        match self {
            Self::Box { .. } => {
                let (x, y) = (
                    [v[0].min(v[3]), v[0].max(v[3])],
                    [v[1].min(v[4]), v[1].max(v[4])],
                );
                let corners = [(x[0], y[0]), (x[1], y[0]), (x[1], y[1]), (x[0], y[1])];
                (corners.map(|(x, y)| Point2::new(x, y)).to_vec(), v[2], v[5])
            }
            Self::Cylinder { .. } => {
                let corner = |i| {
                    let turn = std::f64::consts::TAU * f64::from(i) / f64::from(SIDES);
                    Point2::new(v[0] + v[2] * turn.cos(), v[1] + v[2] * turn.sin())
                };
                ((0..SIDES).map(corner).collect(), v[3], v[4])
            }
            Self::Extrusion { corners, .. } => {
                let mut outline: Loop = (0..corners.len())
                    .map(|i| Point2::new(v[2 * i], v[2 * i + 1]))
                    .collect();
                if outline.len() > 2 && signed_area(&outline) < 0.0 {
                    outline.reverse();
                }
                (outline, v[v.len() - 2], v[v.len() - 1])
            }
            _ => (vec![], 0.0, 0.0),
        }
    }
}

/// Each length of a strip along a path, cut to meet the next.
fn strip(path: &[Point2], half: f64) -> Vec<Loop> {
    band(path, -half, half)
}

/// Each length of a band along a path, from one distance to the left of it to
/// another, cut to meet the next. Distances to the right are less than 0.
fn band(path: &[Point2], right: f64, left: f64) -> Vec<Loop> {
    let mut path = path.to_vec();
    path.dedup_by(|a, b| (a.x - b.x).hypot(a.y - b.y) < 0.01);
    let count = path.len();
    if count < 2 {
        return vec![];
    }
    let near = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y) < 0.01;
    let closed = count > 3 && near(path[0], path[count - 1]);
    let way = |i: usize| Line2::new(path[i], path[i + 1]).direction_at(0.0);
    // From the middle to the left edge, where one length meets another.
    let reach = |before: Option<(f64, f64)>, after: Option<(f64, f64)>| {
        let (a, b) = match (before, after) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) | (None, Some(a)) => (a, a),
            (None, None) => ((1.0, 0.0), (1.0, 0.0)),
        };
        let (x, y) = (-a.1 - b.1, a.0 + b.0);
        let size = (x * x + y * y) / 2.0;
        // Doubling back on itself would make a spike without end.
        let k = 1.0 / size.max(0.1);
        (x * k, y * k)
    };
    let lengths = (0..count - 1).map(|i| {
        let previous = match i {
            0 if closed => Some(way(count - 2)),
            0 => None,
            _ => Some(way(i - 1)),
        };
        let next = match i + 2 == count {
            true if closed => Some(way(0)),
            true => None,
            false => Some(way(i + 1)),
        };
        let (a, b) = (path[i], path[i + 1]);
        let (p, q) = (reach(previous, Some(way(i))), reach(Some(way(i)), next));
        vec![
            Point2::new(a.x + p.0 * right, a.y + p.1 * right),
            Point2::new(b.x + q.0 * right, b.y + q.1 * right),
            Point2::new(b.x + q.0 * left, b.y + q.1 * left),
            Point2::new(a.x + p.0 * left, a.y + p.1 * left),
        ]
    });
    lengths.collect()
}

/// One piece of a slice of a profile, between the heights of two corners.
struct Slice {
    low: f64,
    high: f64,
    /// How far across its near and far sides are, at the bottom and the top.
    near: (f64, f64),
    far: (f64, f64),
}

/// A closed profile in slices between the heights of its corners, each in as
/// many pieces as it is there.
fn bands(profile: &[Point2]) -> Vec<Slice> {
    let count = profile.len();
    if count < 3 {
        return vec![];
    }
    let mut heights: Vec<f64> = profile.iter().map(|p| p.y).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let edges = (0..count).map(|i| (profile[i], profile[(i + 1) % count]));
    let edges: Vec<(Point2, Point2)> = edges.collect();
    let across = |(a, b): (Point2, Point2), y: f64| {
        let t = (y - a.y) / (b.y - a.y);
        a.x + (b.x - a.x) * t
    };
    let mut slices = vec![];
    for w in heights.windows(2) {
        let (low, high) = (w[0], w[1]);
        let middle = (low + high) / 2.0;
        // The sides that cross the middle of the slice cross all of it.
        let mut sides: Vec<(f64, (f64, f64))> = edges
            .iter()
            .filter(|(a, b)| (a.y - middle) * (b.y - middle) < 0.0)
            .map(|&e| (across(e, middle), (across(e, low), across(e, high))))
            .collect();
        sides.sort_by(|a, b| a.0.total_cmp(&b.0));
        for [near, far] in sides.as_chunks::<2>().0 {
            slices.push(Slice {
                low,
                high,
                near: near.1,
                far: far.1,
            });
        }
    }
    slices
}

/// An outline in plan between two radii about a centre, from one angle to
/// another in degrees, anticlockwise. If it is solid, it comes to the centre.
fn sector(centre: Point2, inner: f64, outer: f64, from: f64, to: f64, solid: bool) -> Loop {
    let steps = ((to - from).abs() / 360.0 * f64::from(SIDES))
        .ceil()
        .max(1.0) as usize;
    let at = |radius: f64, i: usize| {
        let turn = (from + (to - from) * i as f64 / steps as f64).to_radians();
        Point2::new(
            centre.x + radius * turn.cos(),
            centre.y + radius * turn.sin(),
        )
    };
    // A point would have no area to draw.
    let outer = outer.max(inner + 0.5).max(0.5);
    let mut outline: Loop = (0..=steps).map(|i| at(outer, i)).collect();
    match solid {
        true => outline.push(centre),
        false => outline.extend((0..=steps).rev().map(|i| at(inner.max(0.25), i))),
    }
    outline
}

/// Takes one upright solid out of another.
fn hollowed(from: Prism, void: &Prism) -> Vec<Prism> {
    let (low, high) = (from.low.max(void.low), from.high.min(void.high));
    let (solid, hole) = ([from.outline.clone()], [void.outline.clone()]);
    let apart = high - low < 1e-6 || crate::cut::pieces(&solid, &hole, true).is_empty();
    // Those whose tops are not over their bottoms stay whole.
    if apart || from.top.is_some() || from.mesh.is_some() {
        return vec![from];
    }
    let between = |low: f64, high: f64| {
        let part = Prism {
            low,
            high,
            ..from.clone()
        };
        (high - low > 1e-6).then_some(part)
    };
    let left = crate::cut::pieces(&solid, &hole, false).into_iter();
    let left = left.filter_map(|outline| {
        Some(Prism {
            outline,
            is_round: false,
            ..between(low, high)?
        })
    });
    let left: Vec<_> = left.collect();
    let below = between(from.low, low);
    below
        .into_iter()
        .chain(left)
        .chain(between(high, from.high))
        .collect()
}

impl Document {
    /// What some formulas come to in a type of a family, or `None` for any that
    /// cannot be worked out.
    pub fn family_lengths(&self, type_id: ElementId, formulas: &[String]) -> Vec<Option<f64>> {
        let Ok(kind) = self.type_record(type_id) else {
            return vec![None; formulas.len()];
        };
        let symbols = (self.family_planes(kind.family))
            .and_then(|planes| self.part_symbols(kind.family, planes))
            .unwrap_or_default();
        let cache = RefCell::default();
        let resolve = |id| self.part_value(type_id, None, 200.0, id, &cache);
        let length = |text: &String| {
            let formula = Formula::parse_in_family(text, &symbols, DataType::Length).ok()?;
            match formula.evaluate(DataType::Length, &resolve).ok()? {
                Value::Length(v) => Some(v),
                _ => None,
            }
        };
        formulas.iter().map(length).collect()
    }

    /// What something that a part's formula refers to is.
    pub(crate) fn part_value(
        &self,
        type_id: ElementId,
        instance: Option<ElementId>,
        depth: f64,
        id: ElementId,
        cache: &RefCell<BTreeMap<ElementId, Value>>,
    ) -> Result<Value> {
        match (id, self.type_record(type_id)?.size) {
            (WIDTH, Some(size)) => return Ok(Value::Length(size.width)),
            (HEIGHT, Some(size)) => return Ok(Value::Length(size.height)),
            (DEPTH, _) => return Ok(Value::Length(depth)),
            _ => {}
        }
        let kind = self.type_record(type_id)?;
        let planes = self.family_planes(kind.family)?;
        if let Some(index) = family_plane::plane_of(id, planes.len()) {
            if let Some(value) = cache.borrow().get(&id) {
                return Ok(value.clone());
            }
            let before = self.part_symbols(kind.family, &planes[..index])?;
            let plane = &planes[index];
            let resolve = |id| self.part_value(type_id, instance, depth, id, cache);
            let value = Formula::parse_in_family(&plane.at, &before, DataType::Length)
                .and_then(|f| f.evaluate(DataType::Length, &resolve))
                .map_err(|e| e.within(&plane.name))?;
            cache.borrow_mut().insert(id, value.clone());
            return Ok(value);
        }
        let parameter = self.user_parameter(id)?;
        let value = match (parameter.def.scope, instance) {
            // Before anything is placed, there is only the usual value.
            (ParameterScope::Instance, None) => parameter.default.clone(),
            (ParameterScope::Type, _) => self.user_value(type_id, id, cache)?,
            (ParameterScope::Instance, Some(placed)) => self.user_value(placed, id, cache)?,
        };
        value.ok_or_else(|| Error::Formula("a referenced parameter has no value".into()))
    }

    /// The parts of a family, in the order they were added.
    pub fn solids(&self, family: ElementId) -> Result<&[Solid]> {
        Ok(&self.family_record(family)?.solids)
    }

    pub(crate) fn has_solids(&self, family: ElementId) -> bool {
        let mut solids = self.solids(family).into_iter().flatten();
        solids.any(|s| !s.shape.is_line())
    }

    /// Whether what plans show of a family was drawn for them.
    pub fn has_own_symbol(&self, family: ElementId) -> bool {
        let mut solids = self.solids(family).into_iter().flatten();
        solids.any(|s| s.shape.is_drawn())
    }

    /// Parameters of a family, in the order they were added.
    pub fn family_parameters(&self, family: ElementId) -> Vec<ElementId> {
        let parameters = self.user_parameters();
        let own = parameters.filter(|(_, p)| p.binding == Binding::Family(family));
        own.map(|(id, _)| id).collect()
    }

    /// What a family parameter is where nothing else is said.
    pub fn parameter_default(&self, id: ElementId) -> Option<Value> {
        self.user_parameter(id).ok()?.default.clone()
    }

    pub fn parameter_type(&self, id: ElementId) -> Result<DataType> {
        Ok(self.user_parameter(id)?.def.data_type)
    }

    pub fn parameter_scope(&self, id: ElementId) -> Result<ParameterScope> {
        Ok(self.user_parameter(id)?.def.scope)
    }

    /// What formulas in a family's parts can refer to, given its planes.
    pub(crate) fn part_symbols(
        &self,
        family: ElementId,
        planes: &[FamilyPlane],
    ) -> Result<Vec<Symbol>> {
        let own = self.user_parameters();
        let own = own.filter(|(_, p)| p.binding == Binding::Family(family));
        let mut symbols: Vec<_> = own
            .map(|(id, p)| Symbol {
                id,
                name: p.def.name.clone(),
                data_type: p.def.data_type,
            })
            .collect();
        if self.family_record(family)?.category.is_hosted() {
            let sizes = [
                (WIDTH, "Width"),
                (HEIGHT, "Height"),
                (DEPTH, "Wall Thickness"),
            ];
            symbols.extend(sizes.map(|(id, name)| Symbol {
                id,
                name: name.into(),
                data_type: DataType::Length,
            }));
        }
        symbols.extend(family_plane::symbols(planes));
        Ok(symbols)
    }

    /// Parameters that the parts of a family depend on.
    pub(crate) fn solids_use(&self, family: ElementId, parameter: ElementId) -> bool {
        let Ok(record) = self.family_record(family) else {
            return false;
        };
        let (solids, planes) = (&record.solids, &record.planes);
        let Ok(symbols) = self.part_symbols(family, planes) else {
            return false;
        };
        let uses = |text: &str, kind| {
            let formula = Formula::parse_in_family(text, &symbols, kind);
            formula.is_ok_and(|f| f.references().contains(&parameter))
        };
        planes.iter().any(|p| uses(&p.at, DataType::Length))
            || solids.iter().any(|s| {
                s.shape.formulas().iter().any(|f| uses(f, DataType::Length))
                    || uses(&s.visible, DataType::YesNo)
                    || s.shape.mentions().any(|n| self.name(parameter) == Ok(n))
                    || !s.material.is_empty() && self.name(parameter) == Ok(&s.material)
            })
    }

    /// The lines that plans show of a family, for one of its types or for one
    /// thing placed from it, about its own middle.
    pub fn symbol_lines(
        &self,
        type_id: ElementId,
        instance: Option<ElementId>,
        depth: f64,
    ) -> Result<Vec<SymbolLine>> {
        let kind = self.type_record(type_id)?;
        let family = self.family_record(kind.family)?;
        if !self.has_own_symbol(kind.family) {
            return Ok(vec![]);
        }
        let symbols = self.part_symbols(kind.family, &family.planes)?;
        let cache = RefCell::default();
        let resolve = |id| self.part_value(type_id, instance, depth, id, &cache);
        let mut lines = vec![];
        for part in family.solids.iter().filter(|s| s.shape.is_drawn()) {
            let named = |e: Error| Error::Formula(format!("{}: {e}", part.name));
            let read = |text: &String, kind| {
                let formula = Formula::parse_in_family(text, &symbols, kind).map_err(named)?;
                formula.evaluate(kind, &resolve).map_err(named)
            };
            let there = part.visible.trim().is_empty()
                || read(&part.visible, DataType::YesNo)? != Value::YesNo(false);
            if !there {
                continue;
            }
            let values =
                part.shape
                    .formulas()
                    .into_iter()
                    .map(|text| match read(text, DataType::Length)? {
                        Value::Length(v) => Ok(v),
                        _ => Err(named(Error::Formula("the result is not a length".into()))),
                    });
            let drawn = part.shape.drawn(&values.collect::<Result<Vec<_>>>()?);
            if drawn.is_empty() {
                return Err(Error::InvalidValue(format!(
                    "{:?} would have no length in type {:?}",
                    part.name, kind.name
                )));
            }
            lines.extend(drawn.into_iter().map(|line| SymbolLine {
                line,
                at: 0.0,
                levels: part.levels,
                part: self.part_style(family.category, &part.part),
            }));
        }
        Ok(lines)
    }

    /// A family's parts for one of its types, or for one thing placed from it.
    /// `depth` is the thickness of the wall that a door or window is in.
    pub fn prisms(
        &self,
        type_id: ElementId,
        instance: Option<ElementId>,
        depth: f64,
    ) -> Result<Vec<Prism>> {
        let kind = self.type_record(type_id)?;
        let family = self.family_record(kind.family)?;
        if family.solids.is_empty() {
            return Ok(vec![]);
        }
        let symbols = self.part_symbols(kind.family, &family.planes)?;
        let cache = RefCell::default();
        let resolve = |id| self.part_value(type_id, instance, depth, id, &cache);
        let length = |text: &String| -> Result<f64> {
            let formula = Formula::parse_in_family(text, &symbols, DataType::Length)?;
            match formula.evaluate(DataType::Length, &resolve)? {
                Value::Length(v) => Ok(v),
                _ => Err(Error::Formula("the result is not a length".into())),
            }
        };
        let mut prisms: Vec<Prism> = vec![];
        for solid in &family.solids {
            if solid.levels.is_none() {
                return Err(Error::InvalidValue(format!(
                    "{:?} has to show at one level of detail at least",
                    solid.name
                )));
            }
            if solid.shape.is_line() {
                continue;
            }
            let named = |e: Error| Error::Formula(format!("{}: {e}", solid.name));
            if !solid.visible.trim().is_empty() {
                let shown = Formula::parse_in_family(&solid.visible, &symbols, DataType::YesNo)
                    .and_then(|f| f.evaluate(DataType::YesNo, &resolve))
                    .map_err(named)?;
                if shown == Value::YesNo(false) {
                    continue;
                }
            }
            let values = solid.shape.formulas().into_iter().map(length);
            let values: Vec<f64> = values.collect::<Result<_>>().map_err(named)?;
            solid.shape.check_lists().map_err(named)?;
            let mesh = match &solid.shape {
                SolidShape::Mesh(mesh) => Some(PlacedMesh::new(mesh.clone())),
                _ => None,
            };
            let built = match &mesh {
                Some(m) => {
                    let [low, high] = m.mesh.heights();
                    vec![(m.outline(), None, low, high)]
                }
                None => solid.shape.build(&values),
            };
            let solid_enough = |(outline, top, low, high): &(Loop, Option<Loop>, f64, f64)| {
                let areas = [Some(outline), top.as_ref()].into_iter().flatten();
                let mut areas = areas.map(|l| match l.len() {
                    3.. => signed_area(l).abs(),
                    _ => 0.0,
                });
                // Turned parts, sweeps and revolves are in slices, which can be
                // thin, and come to a point.
                let sliced = matches!(
                    solid.shape,
                    SolidShape::Turned { .. }
                        | SolidShape::Sweep { .. }
                        | SolidShape::Revolve { .. }
                );
                let least = if sliced { 0.01 } else { MIN_SIZE };
                // What another program made can be a sheet with no thickness.
                mesh.is_some() || areas.any(|a| a >= MIN_SIZE * MIN_SIZE) && high - low >= least
            };
            if built.is_empty() || !built.iter().all(solid_enough) {
                return Err(Error::InvalidValue(format!(
                    "{:?} would have no size in type {:?}",
                    solid.name, kind.name
                )));
            }
            let mut made = symbols.iter().filter(|s| s.data_type == DataType::Material);
            let made = made.find(|s| s.name == solid.material);
            let made = match made.map(|s| resolve(s.id)) {
                Some(Ok(Value::Material(Some(id)))) => Some(id),
                // Otherwise that of its subcategory, or of its category.
                _ => self.style_material(family.category, &solid.part),
            };
            let coat = made.and_then(|id| self.material(id).ok()).map(|m| m.coat);
            let round = matches!(
                solid.shape,
                SolidShape::Cylinder { .. }
                    | SolidShape::Turned { .. }
                    | SolidShape::Revolve { .. }
            );
            let built = built.into_iter().map(|(outline, top, low, high)| Prism {
                inside: None,
                mesh: mesh.clone(),
                top,
                outline,
                low,
                high,
                tilt: (0.0, 0.0),
                color: coat.map_or(solid.color, |c| c.color),
                in_plan: solid.in_plan,
                when_cut: solid.when_cut,
                sides: Sides {
                    front: solid.in_front,
                    side: solid.in_side,
                    ..Sides::default()
                },
                is_round: round,
                is_bare: false,
                levels: solid.levels,
                part: self.part_style(family.category, &solid.part),
                texture: coat.map_or(crate::finish::texture_of(solid.color), |c| c.texture),
            });
            if !solid.void {
                prisms.extend(built);
                continue;
            }
            for void in built {
                if void.top.is_some() || void.mesh.is_some() {
                    return Err(Error::InvalidValue(format!(
                        "{:?} cannot be a void, as its sides are not upright",
                        solid.name
                    )));
                }
                let cut = std::mem::take(&mut prisms).into_iter();
                prisms = cut
                    .flat_map(|p| {
                        // Where the void is not seen, neither is its hole.
                        let (cut, whole) = (p.levels.both(void.levels), p.levels.but(void.levels));
                        let at = |levels: Levels| {
                            let part = p.clone();
                            (!levels.is_none()).then_some(Prism { levels, ..part })
                        };
                        let cut = at(cut).into_iter().flat_map(|p| hollowed(p, &void));
                        at(whole).into_iter().chain(cut).collect::<Vec<_>>()
                    })
                    .collect();
            }
        }
        if prisms.is_empty() && family.solids.iter().any(|s| s.void) {
            return Err(Error::InvalidValue(format!(
                "voids would leave nothing of type {:?}",
                kind.name
            )));
        }
        Ok(prisms)
    }

    /// What parts of a category or subcategory are made of where their family
    /// does not say.
    pub fn style_material(&self, category: Category, part: &str) -> Option<ElementId> {
        let part = Some(part).filter(|n| !n.is_empty());
        let own = part.and_then(|p| self.style(category, Some(p))?.1.style.material);
        own.or_else(|| self.style(category, None)?.1.style.material)
    }

    /// The object style of a subcategory, by its name.
    pub fn part_style(&self, category: Category, name: &str) -> Option<ElementId> {
        let name = Some(name).filter(|n| !n.is_empty())?;
        self.style(category, Some(name)).map(|(id, _)| id)
    }

    /// Families with parts whose parameters can differ between things of one type.
    pub(crate) fn varying_families(&self) -> BTreeSet<ElementId> {
        let own = self.user_parameters();
        let own = own.filter(|(_, p)| p.def.scope == ParameterScope::Instance);
        let families = own.filter_map(|(_, p)| match p.binding {
            Binding::Family(family) => Some(family),
            Binding::Categories(_) => None,
        });
        families
            .filter(|f| self.solids(*f).is_ok_and(|s| !s.is_empty()))
            .collect()
    }

    /// Checks that every type of a family can be built.
    pub(crate) fn check_family(&self, family: ElementId) -> Result<()> {
        let count = self.family_planes(family)?.len();
        let types = self.types_of(family).into_iter();
        for type_id in types {
            let cache = RefCell::default();
            for id in (0..count).map(family_plane::stand_in) {
                self.part_value(type_id, None, 200.0, id, &cache)?;
            }
            self.prisms(type_id, None, 200.0)?;
            self.symbol_lines(type_id, None, 200.0)?;
            self.family_words(type_id, None)?;
        }
        Ok(())
    }

    /// A shaft as lines round where it is: its outline at the bottom and the
    /// top, and up each corner. Openings in one thing have none.
    pub(crate) fn shaft_lines(&self, id: ElementId) -> Option<ComponentShape> {
        let shape = self.shaft_shape(id).ok().filter(|s| s.through.is_none())?;
        let (low, high) = (shape.bottom, shape.top);
        let mut strokes = vec![];
        for points in &shape.loops {
            for (i, a) in points.iter().enumerate() {
                let b = points[(i + 1) % points.len()];
                strokes.push([(*a, low), (b, low)]);
                strokes.push([(*a, high), (b, high)]);
                strokes.push([(*a, low), (*a, high)]);
            }
        }
        Some(ComponentShape {
            id,
            category: Category::Shafts,
            position: *shape.loops.first()?.first()?,
            prisms: vec![],
            symbol: vec![],
            lines: vec![],
            strokes,
            cloud: None,
        })
    }

    /// Something placed from a family with parts. `None` for anything else.
    /// `built` remembers parts that are the same for everything of a type.
    pub(crate) fn component_shape(
        &self,
        id: ElementId,
        built: &mut Built,
    ) -> Option<ComponentShape> {
        let instance = self.instance(id).ok()?;
        if matches!(instance.shape, Shape::Stair(_) | Shape::Railing(_)) {
            return self.stair_shape(id);
        }
        if matches!(instance.shape, Shape::Run(_)) {
            let network = crate::services::Network::new(self, |_| true);
            return self.run_shape(id, &network);
        }
        if matches!(instance.shape, Shape::Site(_)) {
            return self.site_shape(id, &[]).map(|(shape, _)| shape);
        }
        if matches!(instance.shape, Shape::Line(_)) {
            return self.model_line_shape(id);
        }
        if matches!(instance.shape, Shape::Shaft(_)) {
            return self.shaft_lines(id);
        }
        if matches!(instance.shape, Shape::Text(_)) {
            return self.model_text_shape(id);
        }
        if matches!(instance.shape, Shape::Structural(_)) {
            return self.structural_shape(id);
        }
        let family = self.family_of(id).ok()?;
        if self.solids(family).ok()?.is_empty() {
            return None;
        }
        let (position, along, mirrored, bottom, depth) = match &instance.shape {
            Shape::Component(c) => {
                let (sin, cos) = c.rotation.sin_cos();
                (
                    c.position,
                    (cos, sin),
                    c.mirrored,
                    self.elevation(id).ok()?,
                    0.0,
                )
            }
            Shape::Opening(o) => {
                let g = self.wall_geometry(o.host).ok()?;
                // Across the opening, from one side to the other.
                let half = self.size_of(id).ok()?.width / 2.0;
                let share = g.centerline.length() / g.length();
                let ends = [-half, half].map(|x| g.centerline.at((o.along + x) * share));
                let across = Line2::new(ends[0], ends[1]);
                let (mut dx, mut dy) = across.direction_at(0.0);
                let exterior_left = across.left_of(g.exterior_face.at(0.0)) > 0.0;
                // Towards the way it opens, with its hinge where it was put.
                let turned = exterior_left != o.opens_out;
                if turned {
                    (dx, dy) = (-dx, -dy);
                }
                let mirrored = o.hinge_far != turned;
                let middle = across.at(across.length() / 2.0);
                (
                    middle,
                    (dx, dy),
                    mirrored,
                    self.elevation(id).ok()?,
                    g.width,
                )
            }
            _ => return None,
        };
        // Most have the usual values, or the same as others.
        let own = match built.varying.contains(&family) {
            true => instance.own_values(),
            false => String::new(),
        };
        let key = (instance.type_id, depth.to_bits(), own);
        let local = match built.prisms.get(&key) {
            Some(prisms) => prisms.clone(),
            None => {
                let prisms = self.prisms(instance.type_id, Some(id), depth).ok()?;
                built.prisms.insert(key, prisms.clone());
                prisms
            }
        };
        let place = |p: &Point2| {
            let x = if mirrored { -p.x } else { p.x };
            Point2::new(
                position.x + x * along.0 - p.y * along.1,
                position.y + x * along.1 + p.y * along.0,
            )
        };
        let lines = match self.has_own_symbol(family) {
            true => self.symbol_lines(instance.type_id, Some(id), depth).ok()?,
            false => vec![],
        };
        let lines = lines.into_iter().map(|l| SymbolLine {
            line: Line2 {
                start: place(&l.line.start),
                end: place(&l.line.end),
                bulge: if mirrored {
                    -l.line.bulge
                } else {
                    l.line.bulge
                },
            },
            at: bottom,
            ..l
        });
        let turn = along.1.atan2(along.0);
        let prisms = local.into_iter().map(|prism| {
            let placed = |outline: &Loop| {
                let mut outline: Loop = outline.iter().map(place).collect();
                if mirrored {
                    outline.reverse();
                }
                outline
            };
            Prism {
                outline: placed(&prism.outline),
                top: prism.top.as_ref().map(placed),
                mesh: (prism.mesh.as_ref()).map(|m| m.placed(position, bottom, along, mirrored)),
                low: prism.low + bottom,
                high: prism.high + bottom,
                sides: Sides {
                    turn: prism.sides.turn + turn,
                    ..prism.sides
                },
                ..prism
            }
        });
        Some(ComponentShape {
            id,
            category: self.category(id).ok()?,
            position,
            prisms: prisms.collect(),
            symbol: vec![],
            strokes: vec![],
            lines: lines.collect(),
            cloud: None,
        })
    }

    /// Where the origin of what something was placed from is: in plan, its
    /// elevation, which way its x runs, and whether that is turned over.
    pub fn component_place(&self, id: ElementId) -> Option<(Point2, f64, f64, bool)> {
        let c = self.component(id).ok()?;
        Some((c.position, self.elevation(id).ok()?, c.rotation, c.mirrored))
    }

    /// One thing placed from a family with parts, as built.
    pub fn component_as_built(&self, id: ElementId) -> Option<ComponentShape> {
        self.component_shape(id, &mut Built::new(self))
    }

    pub(crate) fn component(&self, id: ElementId) -> Result<&Component> {
        match &self.instance(id)?.shape {
            Shape::Component(c) => Ok(c),
            _ => Err(wrong_kind(id, "component")),
        }
    }

    /// Every family that can be loaded, with its category.
    pub fn loaded_families(&self) -> Vec<(ElementId, Category)> {
        let families = self.iter().filter_map(|(id, r)| match r {
            Record::Family(f) if f.kind == FamilyKind::Loadable => Some((id, f.category)),
            _ => None,
        });
        families.collect()
    }
}

impl Transaction<'_> {
    /// Replaces the parts of a family.
    pub fn set_solids(&mut self, family: ElementId, solids: Vec<Solid>) -> Result<()> {
        let planes = self.family_planes(family)?.to_vec();
        self.set_parts(family, planes, solids)
    }

    pub fn set_parameter_default(&mut self, id: ElementId, value: Value) -> Result<()> {
        let mut parameter = self.user_parameter(id)?.clone();
        value.check(parameter.def.data_type, &parameter.def.name)?;
        parameter.default = Some(value);
        self.write(id, Some(Record::Parameter(parameter)));
        Ok(())
    }

    /// Turns a component by an angle in radians about its own position.
    pub fn set_rotation(&mut self, id: ElementId, rotation: f64) -> Result<()> {
        if !rotation.is_finite() {
            return Err(Error::InvalidValue("rotation must be finite".into()));
        }
        self.component(id)?;
        self.update_instance(id, |i| {
            if let Shape::Component(c) = &mut i.shape {
                c.rotation = rotation;
            }
        })
    }
}

// ---- Files ----

const FORMAT: &str = "paramaxis-family";
/// 2 has blends, turned parts, strips and voids, 3 reference
/// planes, 4 parts that only show at some levels of detail, 5
/// parts that some sides or plans do not show, 6 materials and frames, 7
/// lines for plans, 8 writing, 9 parts drawn as subcategories, and 10
/// sweeps and revolves.
const VERSION: u32 = 10;

#[derive(Serialize, Deserialize)]
struct FamilyFile {
    format: String,
    version: u32,
    name: String,
    category: Category,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design: Option<Design>,
    #[serde(default)]
    parameters: Vec<SavedParameter>,
    #[serde(default)]
    solids: Vec<Solid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    planes: Vec<FamilyPlane>,
    types: Vec<SavedType>,
}

#[derive(Serialize, Deserialize)]
struct SavedParameter {
    name: String,
    kind: DataType,
    /// Each thing placed has its own, rather than sharing its type's.
    #[serde(default)]
    per_instance: bool,
    default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    formula: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedType {
    name: String,
    /// Width and height, for doors and windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    values: BTreeMap<String, Value>,
    /// The frame of a door or window, and what that is of.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    frame: BTreeMap<String, Value>,
}

/// What a type of door or window says of its frame.
const OF_FRAMES: [BuiltIn; 8] = [
    BuiltIn::FrameWidth,
    BuiltIn::FrameDepth,
    BuiltIn::FrameSetback,
    BuiltIn::PanesAcross,
    BuiltIn::PanesUp,
    BuiltIn::FrameMaterial,
    BuiltIn::PanelMaterial,
    BuiltIn::GlassMaterial,
];

impl Document {
    /// A value as files of families have it, where materials go by name.
    fn to_save(&self, value: Value) -> Value {
        match value {
            Value::Material(Some(id)) => Value::Text(self.name(id).unwrap_or_default().into()),
            value => value,
        }
    }

    /// The text of a file holding one family, to load into other projects.
    pub fn family_to_file(&self, id: ElementId) -> Result<String> {
        let family = self.family_record(id)?;
        if family.kind != FamilyKind::Loadable {
            return Err(wrong_kind(id, "loadable family"));
        }
        let parameters = self.family_parameters(id);
        let saved = parameters.iter().map(|p| {
            let p = self.user_parameter(*p)?;
            Ok(SavedParameter {
                name: p.def.name.clone(),
                kind: p.def.data_type,
                per_instance: p.def.scope == ParameterScope::Instance,
                default: self.to_save(p.default.clone().ok_or_else(|| wrong_kind(id, "family"))?),
                formula: p.formula.as_ref().map(|f| f.text.clone()),
            })
        });
        let types = self.types_of(id).into_iter().map(|t| {
            let kind = self.type_record(t)?;
            let mut values = BTreeMap::new();
            for p in &parameters {
                let parameter = self.user_parameter(*p)?;
                let own =
                    parameter.def.scope == ParameterScope::Type && parameter.formula.is_none();
                if let Some(value) = kind.values.get(&(*p).into()).filter(|_| own) {
                    values.insert(parameter.def.name.clone(), self.to_save(value.clone()));
                }
            }
            let frame = OF_FRAMES.into_iter().filter_map(|b| {
                let value = kind.values.get(&b.into())?.clone();
                let is_none = value == Value::Material(None);
                (!is_none).then(|| (b.name().to_string(), self.to_save(value)))
            });
            Ok(SavedType {
                name: kind.name.clone(),
                size: kind.size.map(|s| [s.width, s.height]),
                values,
                frame: frame.collect(),
            })
        });
        let file = FamilyFile {
            format: FORMAT.into(),
            version: VERSION,
            name: family.name.clone(),
            category: family.category,
            design: family.design,
            parameters: saved.collect::<Result<_>>()?,
            solids: family.solids.clone(),
            planes: family.planes.clone(),
            types: types.collect::<Result<_>>()?,
        };
        Ok(serde_json::to_string_pretty(&file).expect("families are always valid JSON"))
    }
}

impl Transaction<'_> {
    /// A value from a file, with a material found by its name or else made.
    fn read_saved(&mut self, kind: DataType, value: &Value) -> Result<Value> {
        let Value::Text(name) = value else {
            return Ok(value.clone());
        };
        if kind != DataType::Material {
            return Ok(value.clone());
        }
        let mut known = self.materials().into_iter();
        let known = known.find(|m| self.name(*m) == Ok(name));
        Ok(Value::Material(Some(match known {
            Some(id) => id,
            None => self.add_material(name)?,
        })))
    }

    /// Loads a family from a file. One that the project already has, by name,
    /// is brought up to date: everything placed from it changes to match.
    pub fn load_family_file(&mut self, text: &str) -> Result<ElementId> {
        let file: FamilyFile =
            serde_json::from_str(text).map_err(|e| Error::BadFile(e.to_string()))?;
        if file.format != FORMAT {
            return Err(Error::BadFile("it does not hold a family".into()));
        }
        if file.version > VERSION {
            return Err(Error::NewerFormat(file.version));
        }
        let mut families = self.loaded_families().into_iter();
        let old = families
            .find(|(id, c)| *c == file.category && self.name(*id).is_ok_and(|n| n == file.name));
        if let (Some((id, _)), Some(design)) = (old, file.design) {
            self.set_design(id, design)?;
        }
        let family = match (old, file.design) {
            (Some((id, _)), _) => id,
            (None, Some(design)) if design.category() == file.category => {
                self.load_design(&file.name, design)?
            }
            (None, _) => self.load_family(&file.name, file.category)?,
        };
        // Parts come last, as they may refer to any of the parameters.
        let mut parameters = BTreeMap::new();
        let known = self.family_parameters(family);
        for p in &file.parameters {
            let same = known.iter().copied().find(|id| {
                let old = self.user_parameter(*id);
                old.is_ok_and(|o| o.def.name == p.name && o.def.data_type == p.kind)
            });
            let id = match same {
                Some(id) => id,
                None => {
                    let scope = match p.per_instance {
                        true => ParameterScope::Instance,
                        false => ParameterScope::Type,
                    };
                    let def = NewParameter::new(&p.name, p.kind, scope);
                    let start = self.read_saved(p.kind, &p.default)?;
                    self.add_family_parameter(family, def, start)?
                }
            };
            parameters.insert(p.name.clone(), id);
        }
        for p in &file.parameters {
            self.set_formula(parameters[&p.name], p.formula.as_deref())?;
        }
        for saved in &file.types {
            let mut types = self.types_of(family).into_iter();
            let old = types.find(|t| self.name(*t).is_ok_and(|n| n == saved.name));
            let kind = match old {
                Some(id) => id,
                None => self.create_type(family, &saved.name)?,
            };
            if let Some([width, height]) = saved.size {
                self.set_parameter(kind, BuiltIn::Width, Value::Length(width))?;
                self.set_parameter(kind, BuiltIn::Height, Value::Length(height))?;
            }
            for b in OF_FRAMES {
                let Some(value) = saved.frame.get(b.name()) else {
                    continue;
                };
                // One with parts of its own has no use for them.
                if self.parameter(kind, b).is_ok() {
                    let value = self.read_saved(b.data_type(), value)?;
                    self.set_parameter(kind, b, value)?;
                }
            }
            for (name, value) in &saved.values {
                let id = parameters.get(name).ok_or_else(|| {
                    Error::BadFile(format!("type {:?} has a value for {name:?}", saved.name))
                })?;
                let data_type = self.user_parameter(*id)?.def.data_type;
                let value = self.read_saved(data_type, value)?;
                self.set_parameter(kind, *id, value)?;
            }
        }
        // Subcategories that its parts are drawn as come along, drawn as usual.
        let mut wanted: Vec<_> = file.solids.iter().map(|s| s.part.as_str()).collect();
        wanted.retain(|p| !p.is_empty());
        wanted.dedup();
        for part in wanted {
            if self.part_style(file.category, part).is_none() {
                self.add_subcategory(file.category, part)?;
            }
        }
        self.set_parts(family, file.planes, file.solids)?;
        Ok(family)
    }
}
