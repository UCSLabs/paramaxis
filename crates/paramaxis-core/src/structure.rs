//! What holds a building up: beams, braces, structural columns, trusses,
//! footings, the bars inside concrete, and the plates that join steel.

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::edging::{EdgeProfile, Edging};
use crate::geometry::MIN_SIZE;
use crate::model::{Record, Shape};
use crate::slab::{edges, signed_area};
use crate::stair::{Frame, prism};
use crate::transaction::{Transaction, check_line, check_points, check_straight};
use crate::trim::Trim;
use crate::{
    BuiltIn, Category, Color, ComponentShape, Document, ElementId, Enclosure, Error, Line2, Loop,
    Point2, Prism, Result, Texture, TopConstraint, Transform, Value,
};

// ---- Sections ----

/// The shape of a member seen end on, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Profile {
    Rectangle {
        width: f64,
        height: f64,
    },
    Round {
        diameter: f64,
    },
    I {
        width: f64,
        height: f64,
        web: f64,
        flange: f64,
    },
    Channel {
        width: f64,
        height: f64,
        web: f64,
        flange: f64,
    },
    Angle {
        width: f64,
        height: f64,
        web: f64,
    },
    Tube {
        width: f64,
        height: f64,
        web: f64,
    },
}

/// Part of a section: left and right of its middle, then below and above.
pub(crate) type Strip = [f64; 4];

impl Profile {
    pub fn size(&self) -> (f64, f64) {
        match *self {
            Self::Round { diameter } => (diameter, diameter),
            Self::Rectangle { width, height }
            | Self::I { width, height, .. }
            | Self::Channel { width, height, .. }
            | Self::Angle { width, height, .. }
            | Self::Tube { width, height, .. } => (width, height),
        }
    }

    pub fn area(&self) -> f64 {
        match self {
            Self::Round { diameter } => diameter * diameter * TAU / 8.0,
            _ => {
                let strips = self.strips().into_iter();
                strips.map(|[l, r, b, t]| (r - l) * (t - b)).sum()
            }
        }
    }

    /// Whether it has no hollows or re-entrant corners, and so could be cast.
    fn is_solid(&self) -> bool {
        matches!(self, Self::Rectangle { .. } | Self::Round { .. })
    }

    /// Rectangles that make it up.
    pub(crate) fn strips(&self) -> Vec<Strip> {
        let (w, h) = self.size();
        let (w, h) = (w / 2.0, h / 2.0);
        match *self {
            Self::Rectangle { .. } => vec![[-w, w, -h, h]],
            Self::Round { .. } => {
                // Near enough when lying down, where its sides cannot be round.
                const SLICES: i32 = 8;
                let slices = (0..SLICES).map(|i| {
                    let edge = |i: i32| h * (f64::from(i) * 2.0 / f64::from(SLICES) - 1.0);
                    let (low, high) = (edge(i), edge(i + 1));
                    let middle = (low + high) / 2.0;
                    let half = (h * h - middle * middle).sqrt();
                    [-half, half, low, high]
                });
                slices.collect()
            }
            Self::I { web, flange, .. } => vec![
                [-w, w, -h, flange - h],
                [-web / 2.0, web / 2.0, flange - h, h - flange],
                [-w, w, h - flange, h],
            ],
            Self::Channel { web, flange, .. } => vec![
                [-w, w, -h, flange - h],
                [-w, web - w, flange - h, h - flange],
                [-w, w, h - flange, h],
            ],
            Self::Angle { web, .. } => vec![[-w, w, -h, web - h], [-w, web - w, web - h, h]],
            Self::Tube { web, .. } => vec![
                [-w, w, -h, web - h],
                [-w, web - w, web - h, h - web],
                [w - web, w, web - h, h - web],
                [-w, w, h - web, h],
            ],
        }
    }

    fn check(&self) -> Result<()> {
        let usable = |v: f64| v.is_finite() && v >= 0.5;
        let (w, h) = self.size();
        let fits = usable(w)
            && usable(h)
            && match *self {
                Self::Rectangle { .. } | Self::Round { .. } => w >= MIN_SIZE && h >= MIN_SIZE,
                Self::I { web, flange, .. } | Self::Channel { web, flange, .. } => {
                    usable(web) && usable(flange) && web < w && flange * 2.0 < h
                }
                Self::Angle { web, .. } => usable(web) && web < w && web < h,
                Self::Tube { web, .. } => usable(web) && web * 2.0 < w.min(h),
            };
        match fits {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "the parts of that section do not fit together".into(),
            )),
        }
    }

    fn part(&mut self, b: BuiltIn) -> Option<&mut f64> {
        match (b, self) {
            (BuiltIn::Diameter, Self::Round { diameter }) => Some(diameter),
            (
                BuiltIn::Width,
                Self::Rectangle { width, .. }
                | Self::I { width, .. }
                | Self::Channel { width, .. }
                | Self::Angle { width, .. }
                | Self::Tube { width, .. },
            ) => Some(width),
            (
                BuiltIn::Height,
                Self::Rectangle { height, .. }
                | Self::I { height, .. }
                | Self::Channel { height, .. }
                | Self::Angle { height, .. }
                | Self::Tube { height, .. },
            ) => Some(height),
            (
                BuiltIn::WebThickness,
                Self::I { web, .. }
                | Self::Channel { web, .. }
                | Self::Angle { web, .. }
                | Self::Tube { web, .. },
            ) => Some(web),
            (BuiltIn::FlangeThickness, Self::I { flange, .. } | Self::Channel { flange, .. }) => {
                Some(flange)
            }
            _ => None,
        }
    }
}

/// What a member is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stuff {
    Steel,
    Concrete,
    Timber,
}

impl Stuff {
    pub const ALL: [Self; 3] = [Self::Steel, Self::Concrete, Self::Timber];

    pub fn name(self) -> &'static str {
        match self {
            Self::Steel => "Steel",
            Self::Concrete => "Concrete",
            Self::Timber => "Timber",
        }
    }

    /// Kilograms in a cubic metre.
    pub(crate) fn density(self) -> f64 {
        match self {
            Self::Steel => 7850.0,
            Self::Concrete => 2400.0,
            Self::Timber => 450.0,
        }
    }

    pub(crate) fn texture(self) -> Texture {
        match self {
            Self::Steel => Texture::Metal,
            Self::Concrete => Texture::Concrete,
            Self::Timber => Texture::Timber,
        }
    }

    pub(crate) fn color(self) -> Color {
        let (r, g, b) = match self {
            Self::Steel => (122, 134, 150),
            Self::Concrete => (190, 188, 180),
            Self::Timber => (205, 170, 125),
        };
        Color { r, g, b }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionKind {
    /// Welded across the end of a beam.
    EndPlate,
    /// Beside the web of a beam.
    FinPlate,
    /// Under the foot of a column.
    BasePlate,
}

/// What everything of one structural type has in common.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StructuralType {
    /// Beams, braces, columns and the members of beam systems.
    Member {
        profile: Profile,
        stuff: Stuff,
    },
    Truss {
        height: f64,
        panels: u32,
        /// Has verticals as well as diagonals.
        verticals: bool,
        chord: Profile,
        web: Profile,
    },
    /// A footing under a column.
    Pad {
        width: f64,
        length: f64,
        depth: f64,
    },
    /// A footing under a wall.
    Strip {
        width: f64,
        depth: f64,
    },
    Rebar {
        diameter: f64,
    },
    Connection {
        kind: ConnectionKind,
        thickness: f64,
        bolt: f64,
    },
    /// Runs along the edge of a roof or a floor.
    Edge {
        profile: EdgeProfile,
        stuff: Stuff,
    },
}

impl StructuralType {
    pub(crate) fn suits(&self, category: Category) -> bool {
        match category {
            Category::StructuralFraming | Category::StructuralColumns | Category::BeamSystems => {
                matches!(self, Self::Member { .. })
            }
            Category::Trusses => matches!(self, Self::Truss { .. }),
            Category::Foundations => matches!(self, Self::Pad { .. } | Self::Strip { .. }),
            Category::Rebar => matches!(self, Self::Rebar { .. }),
            Category::Connections => matches!(self, Self::Connection { .. }),
            _ => matches!(self, Self::Edge { profile, .. } if profile.suits(category)),
        }
    }

    pub(crate) fn built_ins(&self) -> &'static [BuiltIn] {
        use BuiltIn::*;
        match self {
            Self::Member { profile, .. } => match profile {
                Profile::Rectangle { .. } => &[
                    Width,
                    Height,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
                Profile::Round { .. } => &[
                    Diameter,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
                Profile::I { .. } | Profile::Channel { .. } => &[
                    Width,
                    Height,
                    WebThickness,
                    FlangeThickness,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
                Profile::Angle { .. } | Profile::Tube { .. } => &[
                    Width,
                    Height,
                    WebThickness,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
            },
            Self::Truss { .. } => &[
                Height,
                Panels,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Self::Pad { .. } => &[
                Width,
                PlanLength,
                Thickness,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Self::Strip { .. } => &[
                Width,
                Thickness,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Self::Rebar { .. } => &[Diameter, TypeMark, TypeComments, Keynote],
            Self::Connection { .. } => &[Thickness, Diameter, TypeMark, TypeComments, Keynote],
            Self::Edge { profile, .. } => match profile {
                EdgeProfile::Groove { .. } => &[Width, Height, TypeMark, TypeComments, Keynote],
                EdgeProfile::Board { .. }
                | EdgeProfile::Under { .. }
                | EdgeProfile::Cornice { .. } => &[
                    Width,
                    Height,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
                EdgeProfile::Box { .. } => &[
                    Width,
                    Height,
                    Thickness,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
                EdgeProfile::HalfRound { .. } => &[
                    Width,
                    Thickness,
                    StructuralMaterial,
                    FinishMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ],
            },
        }
    }

    fn part(&mut self, b: BuiltIn) -> Option<&mut f64> {
        match (b, self) {
            (_, Self::Member { profile, .. }) => profile.part(b),
            (BuiltIn::Height, Self::Truss { height, .. }) => Some(height),
            (BuiltIn::Width, Self::Pad { width, .. } | Self::Strip { width, .. }) => Some(width),
            (BuiltIn::PlanLength, Self::Pad { length, .. }) => Some(length),
            (BuiltIn::Thickness, Self::Pad { depth, .. } | Self::Strip { depth, .. }) => {
                Some(depth)
            }
            (BuiltIn::Thickness, Self::Connection { thickness, .. }) => Some(thickness),
            (BuiltIn::Diameter, Self::Rebar { diameter }) => Some(diameter),
            (BuiltIn::Diameter, Self::Connection { bolt, .. }) => Some(bolt),
            (b, Self::Edge { profile, .. }) => match (b, profile) {
                (
                    BuiltIn::Width,
                    EdgeProfile::Board { width, .. }
                    | EdgeProfile::Box { width, .. }
                    | EdgeProfile::HalfRound { width, .. }
                    | EdgeProfile::Under { width, .. }
                    | EdgeProfile::Cornice { width, .. }
                    | EdgeProfile::Groove { width, .. },
                ) => Some(width),
                (
                    BuiltIn::Height,
                    EdgeProfile::Board { height, .. }
                    | EdgeProfile::Box { height, .. }
                    | EdgeProfile::Under { height, .. }
                    | EdgeProfile::Cornice { height, .. }
                    | EdgeProfile::Groove { height, .. },
                ) => Some(height),
                (
                    BuiltIn::Thickness,
                    EdgeProfile::Box { web, .. } | EdgeProfile::HalfRound { web, .. },
                ) => Some(web),
                _ => None,
            },
            _ => None,
        }
    }

    pub(crate) fn value(mut self, b: BuiltIn) -> Option<Value> {
        match (b, self) {
            (
                BuiltIn::StructuralMaterial,
                Self::Member { stuff, .. } | Self::Edge { stuff, .. },
            ) => Some(Value::Choice(stuff.name().into())),
            (BuiltIn::Panels, Self::Truss { panels, .. }) => {
                Some(Value::Integer(i64::from(panels)))
            }
            _ => self.part(b).map(|v| Value::Length(*v)),
        }
    }

    /// The same but for one value. `None` if it has no such thing.
    pub(crate) fn with(mut self, b: BuiltIn, value: &Value) -> Option<Self> {
        match (&mut self, value) {
            (Self::Member { stuff, .. } | Self::Edge { stuff, .. }, Value::Choice(name)) => {
                *stuff = Stuff::ALL.into_iter().find(|s| s.name() == name)?;
            }
            (Self::Truss { panels, .. }, Value::Integer(v)) => *panels = u32::try_from(*v).ok()?,
            (kind, Value::Length(v)) => *kind.part(b)? = *v,
            _ => return None,
        }
        Some(self)
    }

    pub(crate) fn check(&self) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        let usable = |all: &[f64]| all.iter().all(|v| v.is_finite() && *v >= MIN_SIZE);
        match self {
            Self::Member { profile, .. } => profile.check(),
            Self::Edge { profile, .. } => profile.check(),
            Self::Truss {
                height,
                panels,
                chord,
                web,
                ..
            } => {
                chord.check()?;
                web.check()?;
                if !usable(&[*height]) || *height <= chord.size().1 * 2.0 {
                    return invalid("a truss must be taller than its chords");
                }
                match (2..=100).contains(panels) {
                    true => Ok(()),
                    false => invalid("a truss has between 2 and 100 panels"),
                }
            }
            Self::Pad {
                width,
                length,
                depth,
            } if usable(&[*width, *length, *depth]) => Ok(()),
            Self::Strip { width, depth } if usable(&[*width, *depth]) => Ok(()),
            Self::Rebar { diameter } => match (4.0..=80.0).contains(diameter) {
                true => Ok(()),
                false => invalid("bars are between 4 and 80 mm across"),
            },
            Self::Connection {
                thickness, bolt, ..
            } if usable(&[*thickness, *bolt]) => Ok(()),
            _ => invalid("every size must be positive"),
        }
    }
}

// ---- Elements ----

/// Which part of a beam its line runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Justification {
    #[default]
    Top,
    Centre,
    Bottom,
}

impl Justification {
    pub const ALL: [Self; 3] = [Self::Top, Self::Centre, Self::Bottom];

    pub fn name(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Centre => "Center",
            Self::Bottom => "Bottom",
        }
    }
}

/// A beam, or a brace if its ends are at different levels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Beam {
    pub level: ElementId,
    pub line: Line2,
    /// Heights of its ends above the level.
    pub ends: [f64; 2],
    #[serde(default)]
    pub justification: Justification,
    /// How far it goes past each end, or stops short if negative.
    #[serde(default)]
    pub extensions: [f64; 2],
    /// The gap between each end and what holds it, if not the usual one.
    #[serde(default, skip_serializing_if = "are_usual")]
    pub cutbacks: [Option<f64>; 2],
}

fn are_usual(cutbacks: &[Option<f64>; 2]) -> bool {
    cutbacks.iter().all(Option::is_none)
}

/// A column that carries load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Post {
    pub level: ElementId,
    pub base_offset: f64,
    pub top: TopConstraint,
    pub position: Point2,
    pub rotation: f64,
}

/// Beams all alike across a bay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct BeamSystem {
    pub level: ElementId,
    pub offset: f64,
    pub outline: Loop,
    /// The way the beams run, in radians.
    pub direction: f64,
    /// The furthest apart that they may be.
    pub spacing: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Truss {
    pub level: ElementId,
    /// Height of its underside above the level.
    pub offset: f64,
    pub line: Line2,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pad {
    pub level: ElementId,
    /// Height of its top above the level.
    pub offset: f64,
    pub position: Point2,
    pub rotation: f64,
}

/// The bars in something made of concrete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rebar {
    pub host: ElementId,
    pub spacing: f64,
    pub cover: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Connection {
    pub member: ElementId,
    /// Which end of it: 0 is the start, or the foot.
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum Structural {
    Beam(Beam),
    Post(Post),
    System(BeamSystem),
    Truss(Truss),
    Pad(Pad),
    /// A footing that follows a wall.
    Strip {
        wall: ElementId,
    },
    Rebar(Rebar),
    Connection(Connection),
    Edging(Edging),
    Trim(Trim),
}

impl Structural {
    /// What it cannot exist without, if it has no place of its own.
    pub fn host(&self) -> Option<ElementId> {
        match self {
            Self::Strip { wall } => Some(*wall),
            Self::Rebar(rebar) => Some(rebar.host),
            Self::Connection(connection) => Some(connection.member),
            Self::Edging(edging) => Some(edging.host),
            Self::Trim(trim) => Some(trim.wall),
            _ => None,
        }
    }

    pub fn set_host(&mut self, to: ElementId) {
        match self {
            Self::Strip { wall } => *wall = to,
            Self::Rebar(rebar) => rebar.host = to,
            Self::Connection(connection) => connection.member = to,
            Self::Edging(edging) => edging.host = to,
            Self::Trim(trim) => trim.wall = to,
            _ => {}
        }
    }

    pub fn belongs_in(&self, category: Category) -> bool {
        let own = match self {
            Self::Beam(_) => Category::StructuralFraming,
            Self::Post(_) => Category::StructuralColumns,
            Self::System(_) => Category::BeamSystems,
            Self::Truss(_) => Category::Trusses,
            Self::Pad(_) | Self::Strip { .. } => Category::Foundations,
            Self::Rebar(_) => Category::Rebar,
            Self::Connection(_) => Category::Connections,
            Self::Trim(_) => {
                return matches!(category, Category::WallSweeps | Category::WallReveals);
            }
            Self::Edging(_) => {
                let all = [Category::Fascias, Category::Gutters, Category::SlabEdges];
                return all.contains(&category);
            }
        };
        own == category
    }

    pub fn level(&self) -> Option<ElementId> {
        self.clone().level_mut().copied()
    }

    pub fn level_mut(&mut self) -> Option<&mut ElementId> {
        match self {
            Self::Beam(b) => Some(&mut b.level),
            Self::Post(p) => Some(&mut p.level),
            Self::System(s) => Some(&mut s.level),
            Self::Truss(t) => Some(&mut t.level),
            Self::Pad(p) => Some(&mut p.level),
            _ => None,
        }
    }

    /// Height above its level of wherever it is placed by.
    fn offset_mut(&mut self) -> Option<&mut f64> {
        match self {
            Self::Beam(b) => Some(&mut b.ends[0]),
            Self::Post(p) => Some(&mut p.base_offset),
            Self::System(s) => Some(&mut s.offset),
            Self::Truss(t) => Some(&mut t.offset),
            Self::Pad(p) => Some(&mut p.offset),
            Self::Trim(t) => Some(&mut t.up),
            _ => None,
        }
    }

    pub fn offset(&self) -> f64 {
        self.clone().offset_mut().map_or(0.0, |v| *v)
    }

    /// Points that mark where it is.
    pub fn points(&self) -> Vec<Point2> {
        match self {
            Self::Beam(Beam { line, .. }) | Self::Truss(Truss { line, .. }) => {
                vec![line.start, line.end]
            }
            Self::Post(Post { position, .. }) | Self::Pad(Pad { position, .. }) => {
                vec![*position]
            }
            Self::System(system) => system.outline.clone(),
            _ => vec![],
        }
    }

    pub fn transform(&mut self, by: &Transform) {
        let turn = |rotation: &mut f64, position: &mut Point2| {
            by.carry(position, rotation, &mut false);
        };
        match self {
            Self::Beam(Beam { line, .. }) | Self::Truss(Truss { line, .. }) => {
                *line = by.apply_line(*line);
            }
            Self::Post(Post {
                position, rotation, ..
            })
            | Self::Pad(Pad {
                position, rotation, ..
            }) => turn(rotation, position),
            Self::System(system) => {
                for point in &mut system.outline {
                    *point = by.apply(*point);
                }
                if signed_area(&system.outline) < 0.0 {
                    system.outline.reverse();
                }
                turn(&mut system.direction, &mut Point2::new(0.0, 0.0));
            }
            _ => {}
        }
    }

    pub(crate) fn built_ins(&self) -> &'static [BuiltIn] {
        use BuiltIn::*;
        match self {
            Self::Trim(_) => &[
                BaseOffset,
                WallOffset,
                OnInterior,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Edging(_) => &[
                UpOffset,
                EdgeOffset,
                ReturnLength,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Beam(_) => &[
                Level,
                StartOffset,
                EndOffset,
                ZJustification,
                StartExtension,
                EndExtension,
                StartCutback,
                EndCutback,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Post(_) => &[
                BaseConstraint,
                BaseOffset,
                TopConstraint,
                UnconnectedHeight,
                TopOffset,
                Rotation,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::System(_) => &[
                Level,
                HeightOffset,
                Spacing,
                Rotation,
                Quantity,
                TotalLength,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Truss(_) => &[
                Level,
                HeightOffset,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Pad(_) => &[
                Level,
                HeightOffset,
                Rotation,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Strip { .. } => &[
                Length,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Rebar(_) => &[
                Spacing,
                Cover,
                Quantity,
                TotalLength,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Self::Connection(_) => &[Weight, Mark, Comments, PhaseCreated, PhaseDemolished],
        }
    }
}

// ---- Geometry ----

/// A straight length of a member at some height, with its section drawn
/// about its middle.
pub(crate) fn member(
    profile: &Profile,
    line: Line2,
    heights: [f64; 2],
    color: Color,
) -> Vec<Prism> {
    member_of(&profile.strips(), line, heights, color)
}

/// A straight line that goes so much further at each end.
fn lengthen(line: Line2, [before, after]: [f64; 2]) -> Line2 {
    let (dx, dy) = line.direction_at(0.0);
    let at = |p: Point2, by: f64| Point2::new(p.x + dx * by, p.y + dy * by);
    match before == 0.0 && after == 0.0 {
        true => line,
        false => Line2::new(at(line.start, -before), at(line.end, after)),
    }
}

/// The same for a section given as its parts.
pub(crate) fn member_of(
    strips: &[Strip],
    line: Line2,
    [from, to]: [f64; 2],
    color: Color,
) -> Vec<Prism> {
    let frame = Frame::new(line);
    let length = line.length();
    let slope = (to - from) / length;
    // Cut upright, a sloping member is deeper than it is square to itself.
    let deeper = slope.hypot(1.0);
    let tilt = (frame.along.0 * slope, frame.along.1 * slope);
    let part = |&[right, left, below, above]: &Strip| Prism {
        tilt,
        ..prism(
            vec![
                frame.at(0.0, right),
                frame.at(length, right),
                frame.at(length, left),
                frame.at(0.0, left),
            ],
            from + below * deeper,
            from + above * deeper,
            color,
        )
    };
    strips.iter().map(part).collect()
}

/// A member standing up.
pub(crate) fn upright(
    profile: &Profile,
    at: Point2,
    rotation: f64,
    [low, high]: [f64; 2],
    color: Color,
) -> Vec<Prism> {
    let (sin, cos) = rotation.sin_cos();
    let place = |x: f64, y: f64| Point2::new(at.x + x * cos - y * sin, at.y + x * sin + y * cos);
    if let Profile::Round { diameter } = profile {
        let corner = |i| {
            let (sin, cos) = (TAU * f64::from(i) / 24.0).sin_cos();
            place(diameter / 2.0 * cos, diameter / 2.0 * sin)
        };
        return vec![Prism {
            is_round: true,
            ..prism((0..24).map(corner).collect(), low, high, color)
        }];
    }
    let strips = profile.strips().into_iter();
    let part = |[left, right, below, above]: Strip| {
        let corners = [(left, below), (right, below), (right, above), (left, above)];
        prism(corners.map(|(x, y)| place(x, y)).to_vec(), low, high, color)
    };
    strips.map(part).collect()
}

/// The parts of a line inside an outline and outside its holes, as distances
/// along it.
pub(crate) fn inside(line: Line2, loops: &[&[Point2]]) -> Vec<[f64; 2]> {
    let mut at: Vec<f64> = loops
        .iter()
        .flat_map(|l| edges(l))
        .filter_map(|edge| {
            let (a, b) = (line.left_of(edge.start), line.left_of(edge.end));
            if (a > 0.0) == (b > 0.0) {
                return None;
            }
            let share = a / (a - b);
            let x = edge.start.x + (edge.end.x - edge.start.x) * share;
            let y = edge.start.y + (edge.end.y - edge.start.y) * share;
            let (dx, dy) = line.direction_at(0.0);
            Some((x - line.start.x) * dx + (y - line.start.y) * dy)
        })
        .collect();
    at.sort_by(f64::total_cmp);
    at.as_chunks::<2>().0.to_vec()
}

/// Lines all across an outline in one direction, no further apart than
/// `spacing` and `edge` in from the sides.
pub(crate) fn rows(outline: &[Point2], direction: f64, spacing: f64, edge: f64) -> Vec<Line2> {
    let (sin, cos) = direction.sin_cos();
    let across = |p: &Point2| p.y * cos - p.x * sin;
    let along = |p: &Point2| p.x * cos + p.y * sin;
    let range = |f: &dyn Fn(&Point2) -> f64| {
        let values = || outline.iter().map(f);
        (
            values().fold(f64::MAX, f64::min),
            values().fold(f64::MIN, f64::max),
        )
    };
    let ((low, high), (from, to)) = (range(&across), range(&along));
    let (low, high) = (low + edge, high - edge);
    if high <= low {
        return vec![];
    }
    let gaps = ((high - low) / spacing - 1e-6).ceil().clamp(1.0, 5000.0);
    let place = |x: f64, y: f64| Point2::new(x * cos - y * sin, x * sin + y * cos);
    let row = |i: u32| {
        let y = low + (high - low) * f64::from(i) / gaps;
        Line2::new(place(from - 1.0, y), place(to + 1.0, y))
    };
    (0..=gaps as u32).map(row).collect()
}

/// A straight piece of bar between two points.
type Bar = [(Point2, f64); 2];

fn bar_length([(a, za), (b, zb)]: &Bar) -> f64 {
    Line2::new(*a, *b).length().hypot(zb - za)
}

const BAR: Color = Color {
    r: 150,
    g: 85,
    b: 60,
};

fn bar_prism(bar: &Bar, diameter: f64) -> Vec<Prism> {
    let [(a, za), (b, zb)] = *bar;
    let half = diameter / 2.0;
    let line = Line2::new(a, b);
    let square = Profile::Rectangle {
        width: diameter,
        height: diameter,
    };
    if line.length() < MIN_SIZE {
        let round = Profile::Round { diameter };
        return upright(&round, a, 0.0, [za.min(zb) - half, za.max(zb) + half], BAR)
            .into_iter()
            .collect();
    }
    member(&square, line, [za, zb], BAR)
}

/// From one row of bolts to the next.
pub(crate) const BOLT_PITCH: f64 = 70.0;

/// How many rows of bolts there are at the end of a beam so high.
pub(crate) fn bolt_rows(height: f64) -> u32 {
    ((height - 60.0) / BOLT_PITCH).floor().clamp(1.0, 12.0) as u32
}

/// Bars round a rectangular or round column or beam, as places across it.
fn ring(profile: &Profile, inset: f64, spacing: f64) -> Vec<(f64, f64)> {
    let (w, h) = profile.size();
    let (w, h) = (w / 2.0 - inset, h / 2.0 - inset);
    if w <= 0.0 || h <= 0.0 {
        return vec![];
    }
    if let Profile::Round { .. } = profile {
        let count = (TAU * w / spacing).ceil().clamp(6.0, 60.0) as u32;
        let at = |i| {
            let (sin, cos) = (TAU * f64::from(i) / f64::from(count)).sin_cos();
            (w * cos, w * sin)
        };
        return (0..count).map(at).collect();
    }
    let corners = [(-w, -h), (w, -h), (w, h), (-w, h)];
    let mut places = vec![];
    for i in 0..4 {
        let (a, b): ((f64, f64), _) = (corners[i], corners[(i + 1) % 4]);
        let count = ((b.0 - a.0).hypot(b.1 - a.1) / spacing).ceil().max(1.0) as u32;
        places.extend((0..count).map(|n| {
            let t = f64::from(n) / f64::from(count);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        }));
    }
    places
}

/// Evenly spaced places between two ends, both included.
fn spread(from: f64, to: f64, spacing: f64) -> Vec<f64> {
    if to <= from {
        return vec![];
    }
    let gaps = ((to - from) / spacing - 1e-6).ceil().clamp(1.0, 5000.0);
    let at = |i| from + (to - from) * f64::from(i) / gaps;
    (0..=gaps as u32).map(at).collect()
}

impl Document {
    pub(crate) fn structural(&self, id: ElementId) -> Result<&Structural> {
        match &self.instance(id)?.shape {
            Shape::Structural(structural) => Ok(structural),
            _ => Err(wrong_kind(id, "structural element")),
        }
    }

    /// Where beams and trusses run on a level.
    pub fn beam_lines(&self, level: ElementId) -> Vec<Line2> {
        let lines = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Structural(Structural::Beam(b)) if b.level == level => Some(b.line),
            Shape::Structural(Structural::Truss(t)) if t.level == level => Some(t.line),
            _ => None,
        });
        lines.collect()
    }

    pub fn structural_type(&self, type_id: ElementId) -> Option<StructuralType> {
        self.type_record(type_id).ok()?.structural
    }

    /// How many of the solids of a truss or beam system make up each of its
    /// members, in order, and whether it is a chord. Empty for anything else.
    pub fn members_of(&self, id: ElementId) -> Vec<(usize, bool)> {
        let kind = self.type_of(id).ok().and_then(|t| self.structural_type(t));
        match (self.structural(id), kind) {
            (Ok(Structural::System(system)), Some(StructuralType::Member { profile, stuff })) => {
                let members = self.system_members(id, system, &profile, stuff);
                let count = members.map_or(0, |(lines, _)| lines.len());
                vec![(profile.strips().len(), false); count]
            }
            (
                Ok(Structural::Truss(_)),
                Some(StructuralType::Truss {
                    panels,
                    verticals,
                    chord,
                    web,
                    ..
                }),
            ) => {
                let mut members = vec![(chord.strips().len(), true); 2];
                members.extend((0..panels).map(|_| (web.strips().len(), false)));
                if verticals {
                    let count = match web {
                        Profile::Round { .. } => 1,
                        _ => web.strips().len(),
                    };
                    members.extend((0..=panels).map(|_| (count, false)));
                }
                members
            }
            _ => vec![],
        }
    }

    /// What something depends on for its place: a wall for a door or a strip
    /// footing, or whatever bars and plates belong to.
    pub fn support_of(&self, id: ElementId) -> Option<ElementId> {
        match &self.instance(id).ok()?.shape {
            Shape::Opening(opening) => Some(opening.host),
            Shape::Structural(structural) => structural.host(),
            _ => None,
        }
    }

    /// Heights of the ends of a beam's middle, its line, and its section.
    fn beam_middle(&self, id: ElementId) -> Option<(Line2, [f64; 2], Profile, Stuff)> {
        let Structural::Beam(beam) = self.structural(id).ok()? else {
            return None;
        };
        let StructuralType::Member { profile, stuff } =
            self.structural_type(self.type_of(id).ok()?)?
        else {
            return None;
        };
        let (line, heights) = self.whole_beam(beam, &profile)?;
        let held = self.held_beam(id, beam, &profile, stuff, (line, heights));
        let [before, after] = held.map(|cut| cut.unwrap_or(0.0));
        if before == 0.0 && after == 0.0 {
            return Some((line, heights, profile, stuff));
        }
        let slope = (heights[1] - heights[0]) / line.length();
        let heights = [heights[0] + slope * before, heights[1] - slope * after];
        Some((lengthen(line, [-before, -after]), heights, profile, stuff))
    }

    /// How far a beam is cut back at each end for what holds it there.
    fn held_beam(
        &self,
        id: ElementId,
        beam: &Beam,
        profile: &Profile,
        stuff: Stuff,
        (line, heights): (Line2, [f64; 2]),
    ) -> [Option<f64>; 2] {
        // An extension says where it ends whatever is there.
        let gaps = [0, 1].map(|end| {
            let is_free = beam.extensions[end] == 0.0;
            is_free.then(|| self.cutback(id, beam, stuff, end))
        });
        let held = crate::framing::Held {
            id,
            line,
            heights,
            profile,
            is_minor: false,
        };
        self.cuts(&held, gaps)
    }

    /// A beam's line and the heights of its middle before anything cuts it.
    pub(crate) fn whole_beam(&self, beam: &Beam, profile: &Profile) -> Option<(Line2, [f64; 2])> {
        let level = self.level(beam.level).ok()?.elevation;
        let length = beam.line.length();
        let slope = (beam.ends[1] - beam.ends[0]) / length;
        let deeper = slope.hypot(1.0);
        let shift = match beam.justification {
            Justification::Top => -profile.size().1 / 2.0 * deeper,
            Justification::Centre => 0.0,
            Justification::Bottom => profile.size().1 / 2.0 * deeper,
        };
        let [before, after] = beam.extensions;
        // Only straight ones can be made longer or shorter.
        let line = match beam.line.is_arc() {
            true => beam.line,
            false => lengthen(beam.line, beam.extensions),
        };
        let heights = match beam.line.is_arc() {
            true => beam.ends,
            false => [beam.ends[0] - slope * before, beam.ends[1] + slope * after],
        };
        Some((line, heights.map(|z| level + z + shift)))
    }

    /// The same as built, clear of what holds them.
    fn system_members(
        &self,
        id: ElementId,
        system: &BeamSystem,
        profile: &Profile,
        stuff: Stuff,
    ) -> Option<(Vec<Line2>, f64)> {
        let top = self.level(system.level).ok()?.elevation + system.offset;
        let middle = top - profile.size().1 / 2.0;
        let gap = if stuff == Stuff::Steel {
            crate::framing::GAP
        } else {
            0.0
        };
        let cut = |line: Line2| {
            let held = crate::framing::Held {
                id,
                line,
                heights: [middle; 2],
                profile,
                is_minor: true,
            };
            let cuts = self.cuts(&held, [Some(gap); 2]);
            lengthen(line, cuts.map(|c| -c.unwrap_or(0.0)))
        };
        let lines = self.system_lines(system).into_iter().map(cut);
        Some((lines.collect(), middle))
    }

    /// The members of a beam system as lines in plan.
    pub(crate) fn system_lines(&self, system: &BeamSystem) -> Vec<Line2> {
        let all = rows(&system.outline, system.direction, system.spacing, 0.0);
        // Those on the very edge stand on what bounds the bay.
        let between = all.len().saturating_sub(2);
        let lines = all.into_iter().skip(1).take(between);
        let parts = lines.flat_map(|line| {
            let spans = inside(line, &[&system.outline]);
            spans.into_iter().map(move |[a, b]| line.part(a, b))
        });
        parts.filter(|l| l.length() >= MIN_SIZE * 10.0).collect()
    }

    /// Elevations of the foot and top of a column.
    pub(crate) fn post_range(&self, id: ElementId, post: &Post) -> Option<[f64; 2]> {
        let base = self.level(post.level).ok()?.elevation + post.base_offset;
        let height = self.top_of(id).ok()?.1;
        Some([base, base + height])
    }

    /// What a structural element is made of.
    pub(crate) fn structural_shape(&self, id: ElementId) -> Option<ComponentShape> {
        let structural = self.structural(id).ok()?;
        if let Structural::Trim(_) = structural {
            return self.trim_shape(id, &|wall| self.wall_shape(wall).ok());
        }
        let kind = self.structural_type(self.type_of(id).ok()?)?;
        let mut symbol = vec![];
        let mut prisms: Vec<Prism> = match (structural, kind) {
            (Structural::Beam(_), _) => {
                let (line, [from, to], profile, stuff) = self.beam_middle(id)?;
                let points = line.points();
                let total = line.length();
                let mut done = 0.0;
                let lengths = points.windows(2).flat_map(|w| {
                    let part = Line2::new(w[0], w[1]);
                    let at = |d: f64| from + (to - from) * (d / total).min(1.0);
                    let heights = [at(done), at(done + part.length())];
                    done += part.length();
                    member(&profile, part, heights, stuff.color())
                });
                let prisms = lengths.collect();
                symbol.push(line);
                prisms
            }
            (Structural::Post(post), StructuralType::Member { profile, stuff }) => {
                let range = self.post_range(id, post)?;
                upright(&profile, post.position, post.rotation, range, stuff.color())
            }
            (Structural::System(system), StructuralType::Member { profile, stuff }) => {
                let (lines, middle) = self.system_members(id, system, &profile, stuff)?;
                symbol.extend(&lines);
                let members = lines.into_iter();
                members
                    .flat_map(|l| member(&profile, l, [middle; 2], stuff.color()))
                    .collect()
            }
            (
                Structural::Truss(truss),
                StructuralType::Truss {
                    height,
                    panels,
                    verticals,
                    chord,
                    web,
                },
            ) => {
                let base = self.level(truss.level).ok()?.elevation + truss.offset;
                let deep = chord.size().1;
                let (low, high) = (base + deep / 2.0, base + height - deep / 2.0);
                let color = Stuff::Steel.color();
                let mut prisms = member(&chord, truss.line, [low; 2], color);
                prisms.extend(member(&chord, truss.line, [high; 2], color));
                let step = truss.line.length() / f64::from(panels);
                for i in 0..panels {
                    let (from, to) = (step * f64::from(i), step * f64::from(i + 1));
                    let part = truss.line.part(from, to);
                    // Down towards the middle from each end, or in zigzags.
                    let rises = match verticals {
                        true => i >= panels.div_ceil(2),
                        false => i % 2 == 0,
                    };
                    let heights = if rises { [low, high] } else { [high, low] };
                    prisms.extend(member(&web, part, heights, color));
                }
                if verticals {
                    let (dx, dy) = truss.line.direction_at(0.0);
                    let range = [base + deep, base + height - deep];
                    for i in 0..=panels {
                        let at = truss.line.at(step * f64::from(i));
                        prisms.extend(upright(&web, at, dy.atan2(dx), range, color));
                    }
                }
                symbol.push(truss.line);
                prisms
            }
            (
                Structural::Pad(pad),
                StructuralType::Pad {
                    width,
                    length,
                    depth,
                },
            ) => {
                let top = self.level(pad.level).ok()?.elevation + pad.offset;
                let plan = Profile::Rectangle {
                    width,
                    height: length,
                };
                let range = [top - depth, top];
                upright(
                    &plan,
                    pad.position,
                    pad.rotation,
                    range,
                    Stuff::Concrete.color(),
                )
            }
            (Structural::Strip { wall }, StructuralType::Strip { width, depth }) => {
                let g = self.wall_geometry(*wall).ok()?;
                let range = [g.base_elevation - depth, g.base_elevation];
                let sides = [width / 2.0, -width / 2.0].map(|by| g.centerline.offset_left(by));
                let mut outline = sides[1].points();
                outline.extend(sides[0].points().into_iter().rev());
                vec![prism(outline, range[0], range[1], Stuff::Concrete.color())]
            }
            (Structural::Rebar(_), StructuralType::Rebar { diameter }) => {
                let bars = self.bars(id).ok()?;
                bars.iter().flat_map(|b| bar_prism(b, diameter)).collect()
            }
            (Structural::Connection(connection), StructuralType::Connection { .. }) => {
                self.plates(connection, kind)?
            }
            (Structural::Edging(edging), StructuralType::Edge { profile, stuff }) => {
                self.edging_prisms(edging, &profile, stuff.color())?
            }
            _ => return None,
        };
        let position = match structural.points()[..] {
            [first, ..] => first,
            [] => prisms.first()?.outline[0],
        };
        // Each material has a colour of its own.
        for prism in &mut prisms {
            let made = Stuff::ALL.into_iter().find(|s| s.color() == prism.color);
            prism.texture = made.map_or(Texture::Metal, Stuff::texture);
        }
        // Bars and bolts are seen only where nothing covers them.
        if let Some(coat) = self.finish(self.type_of(id).ok()?, BuiltIn::FinishMaterial) {
            prisms.iter_mut().for_each(|p| coat.put_on(p));
        }
        Some(ComponentShape {
            id,
            category: self.category(id).ok()?,
            position,
            prisms,
            symbol,
            strokes: vec![],
            lines: vec![],
            cloud: None,
        })
    }

    /// The plates and bolts of a connection.
    fn plates(&self, connection: &Connection, kind: StructuralType) -> Option<Vec<Prism>> {
        let StructuralType::Connection {
            kind,
            thickness,
            bolt,
        } = kind
        else {
            return None;
        };
        let steel = Stuff::Steel.color();
        let dark = Color {
            r: 70,
            g: 75,
            b: 85,
        };
        let block = |width, height| Profile::Rectangle { width, height };
        if let Ok(Structural::Post(post)) = self.structural(connection.member) {
            let StructuralType::Member { profile, .. } =
                self.structural_type(self.type_of(connection.member).ok()?)?
            else {
                return None;
            };
            let [base, _] = self.post_range(connection.member, post)?;
            let (w, h) = profile.size();
            let plate = block(w + 150.0, h + 150.0);
            let (at, turn) = (post.position, post.rotation);
            let mut prisms = upright(&plate, at, turn, [base - thickness, base], steel);
            let (sin, cos) = turn.sin_cos();
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let (x, y) = (x * (w / 2.0 + 37.5), y * (h / 2.0 + 37.5));
                let at = Point2::new(at.x + x * cos - y * sin, at.y + x * sin + y * cos);
                let range = [base - thickness - 12.0 * bolt, base + 2.0 * bolt];
                prisms.extend(upright(
                    &Profile::Round { diameter: bolt },
                    at,
                    0.0,
                    range,
                    dark,
                ));
            }
            return Some(prisms);
        }
        let (line, heights, profile, stuff) = self.beam_middle(connection.member)?;
        // Fin plates are fixed to what holds the beam, so they bridge the gap.
        let gap = match self.structural(connection.member) {
            Ok(Structural::Beam(beam)) => {
                let whole = self.whole_beam(beam, &profile)?;
                let cuts = self.held_beam(connection.member, beam, &profile, stuff, whole);
                let gap = || self.cutback(connection.member, beam, stuff, connection.end);
                cuts[connection.end].map_or(0.0, |_| gap().max(0.0))
            }
            _ => 0.0,
        };
        // As if the beam began where the plate is.
        let (line, height) = match connection.end {
            0 => (line, heights[0]),
            _ => (line.reversed(), heights[1]),
        };
        let (w, h) = profile.size();
        let rows = bolt_rows(h) as i32;
        let row = |i: i32| height + (f64::from(i) - f64::from(rows - 1) / 2.0) * BOLT_PITCH;
        let mut prisms = vec![];
        if kind == ConnectionKind::FinPlate {
            let web = match profile {
                Profile::I { web, .. } | Profile::Channel { web, .. } => web,
                _ => w,
            };
            let side = web / 2.0 + thickness / 2.0;
            let plate = lengthen(line.part(0.0, 100.0), [gap, 0.0]).offset_left(side);
            // With 40 mm past the bolts at each end.
            let tall = f64::from(rows - 1) * BOLT_PITCH + 80.0;
            prisms.extend(member(&block(thickness, tall), plate, [height; 2], steel));
            let across = Frame::new(line);
            let reach = side + thickness / 2.0 + bolt;
            for i in 0..rows {
                let through = Line2::new(across.at(55.0, -reach), across.at(55.0, reach));
                prisms.extend(member(&block(bolt, bolt), through, [row(i); 2], dark));
            }
            return Some(prisms);
        }
        let plate = block(w.max(120.0), h + 40.0);
        prisms.extend(member(
            &plate,
            line.part(0.0, thickness),
            [height; 2],
            steel,
        ));
        let frame = Frame::new(line);
        for i in 0..rows {
            for side in [-1.0, 1.0] {
                let y = side * (w.max(120.0) / 2.0 - 30.0);
                let through = Line2::new(
                    frame.at(-1.5 * bolt, y),
                    frame.at(thickness + 1.5 * bolt, y),
                );
                prisms.extend(member(&block(bolt, bolt), through, [row(i); 2], dark));
            }
        }
        Some(prisms)
    }

    pub(crate) fn connections(&self) -> Vec<(ElementId, &Connection)> {
        let found = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Structural(Structural::Connection(connection)) => Some((id, connection)),
            _ => None,
        });
        found.collect()
    }

    /// The bars in every column and beam that has them.
    pub(crate) fn cages(&self) -> std::collections::BTreeMap<ElementId, crate::concrete::Cage> {
        let cages = self.instances().filter_map(|(_, i)| {
            let Shape::Structural(Structural::Rebar(rebar)) = &i.shape else {
                return None;
            };
            let Some(StructuralType::Rebar { diameter }) = self.structural_type(i.type_id) else {
                return None;
            };
            let kind = self.structural_type(self.type_of(rebar.host).ok()?)?;
            let StructuralType::Member { profile, .. } = kind else {
                return None;
            };
            // As in `bars_in`, with main bars inside the links.
            let inset = rebar.cover + diameter * 1.5;
            let cage = crate::concrete::Cage {
                places: ring(&profile, inset, rebar.spacing),
                diameter,
                spacing: rebar.spacing,
            };
            Some((rebar.host, cage))
        });
        cages.collect()
    }

    /// Every straight piece of bar in some reinforcement. Links count each side.
    fn bars(&self, id: ElementId) -> Result<Vec<Bar>> {
        let Structural::Rebar(rebar) = self.structural(id)? else {
            return Err(wrong_kind(id, "reinforcement"));
        };
        let Some(StructuralType::Rebar { diameter }) = self.structural_type(self.type_of(id)?)
        else {
            return Err(wrong_kind(id, "reinforcement"));
        };
        self.bars_in(rebar, diameter)
    }

    fn bars_in(&self, rebar: &Rebar, diameter: f64) -> Result<Vec<Bar>> {
        let Rebar {
            host,
            spacing,
            cover,
        } = *rebar;
        let unsuitable = |why: &str| Err(Error::InvalidValue(format!("element {host} {why}")));
        // From a face to the middle of the outermost bar.
        let inset = cover + diameter / 2.0;
        let level = |a: Point2, b: Point2, z: f64| [(a, z), (b, z)];
        let mut bars: Vec<Bar> = vec![];
        let mut mat = |loops: &[&[Point2]], z: f64, up: f64| {
            for (layer, direction) in [(0.0, 0.0), (1.0, TAU / 4.0)] {
                let z = z + up * layer * diameter;
                for line in rows(loops[0], direction, spacing, inset) {
                    for [a, b] in inside(line, loops) {
                        if b - a > inset * 2.0 + MIN_SIZE {
                            let part = line.part(a + inset, b - inset);
                            bars.push(level(part.start, part.end, z));
                        }
                    }
                }
            }
        };
        match &self.instance(host)?.shape {
            Shape::Slab(_) => {
                let slab = self.slab_shape(host)?;
                if !slab.faces.is_empty() {
                    return unsuitable("slopes, and only level slabs can have bars");
                }
                if slab.thickness < inset * 2.0 + diameter * 4.0 {
                    return unsuitable("is too thin for bars and their cover");
                }
                for region in slab.regions() {
                    let loops = std::iter::once(region.outline).chain(region.holes.clone());
                    let loops: Vec<_> = loops.collect();
                    mat(&loops, slab.bottom + inset, 1.0);
                    mat(&loops, slab.top - inset, -1.0);
                }
            }
            Shape::Wall(_) => {
                let wall = self.wall_shape(host)?;
                let g = &wall.geometry;
                if wall.is_in_parts() {
                    return unsuitable("is a curtain wall, which has no concrete, or leans");
                }
                if g.width < inset * 2.0 + diameter * 2.0 {
                    return unsuitable("is too thin for bars and their cover");
                }
                let side = g.width / 2.0 - inset;
                let (length, share) = (g.length(), g.centerline.length() / g.length());
                // What is left of a span once openings, and cover to them, are out.
                let without = |span: [f64; 2], holes: Vec<[f64; 2]>| {
                    let mut left = vec![span];
                    for [a, b] in holes {
                        left = left
                            .into_iter()
                            .flat_map(|[from, to]| {
                                [[from, to.min(a - inset)], [from.max(b + inset), to]]
                            })
                            .filter(|[from, to]| to - from > MIN_SIZE)
                            .collect();
                    }
                    left
                };
                for (face, inner) in [(side, side - diameter), (-side, diameter - side)] {
                    for x in spread(inset, length - inset, spacing) {
                        let near = wall.openings().iter();
                        let near = near.filter(|o| x > o.from - inset && x < o.to + inset);
                        let holes = near.map(|o| [o.bottom, o.top]).collect();
                        let at = g.centerline.offset_left(face);
                        let at = at.at(x * share * at.length() / g.centerline.length());
                        let span = [wall.foot_at(x) + inset, wall.top_at(x) - inset];
                        for [low, high] in without(span, holes) {
                            bars.push([(at, low), (at, high)]);
                        }
                    }
                    let lowest = wall.top_at(0.0).min(wall.top_at(length));
                    let line = g.centerline.offset_left(inner);
                    let scale = line.length() / length;
                    let highest = wall.foot_at(0.0).max(wall.foot_at(length));
                    for z in spread(highest + inset, lowest - inset, spacing) {
                        let near = wall.openings().iter();
                        let near = near.filter(|o| z > o.bottom - inset && z < o.top + inset);
                        let holes = near.map(|o| [o.from, o.to]).collect();
                        for [from, to] in without([inset, length - inset], holes) {
                            let points = line.part(from * scale, to * scale).points();
                            bars.extend(points.windows(2).map(|w| level(w[0], w[1], z)));
                        }
                    }
                }
            }
            Shape::Structural(structural) => {
                let kind = self.structural_type(self.type_of(host)?);
                match (structural, kind) {
                    (
                        Structural::Post(post),
                        Some(StructuralType::Member {
                            profile,
                            stuff: Stuff::Concrete,
                        }),
                    ) if profile.is_solid() => {
                        let range = self.post_range(host, post);
                        let [low, high] = range.ok_or_else(|| wrong_kind(host, "column"))?;
                        let (sin, cos) = post.rotation.sin_cos();
                        let place = |(x, y): (f64, f64)| {
                            let p = post.position;
                            Point2::new(p.x + x * cos - y * sin, p.y + x * sin + y * cos)
                        };
                        // Main bars inside the links.
                        for at in ring(&profile, inset + diameter, spacing) {
                            let at = place(at);
                            bars.push([(at, low + inset), (at, high - inset)]);
                        }
                        let link = ring(&profile, inset, f64::MAX);
                        for z in spread(low + inset, high - inset, spacing) {
                            for (i, a) in link.iter().enumerate() {
                                let b = link[(i + 1) % link.len()];
                                bars.push(level(place(*a), place(b), z));
                            }
                        }
                    }
                    (
                        Structural::Beam(_),
                        Some(StructuralType::Member {
                            profile: profile @ Profile::Rectangle { .. },
                            stuff: Stuff::Concrete,
                        }),
                    ) => {
                        let middle = self.beam_middle(host);
                        let (line, [from, to], ..) =
                            middle.ok_or_else(|| wrong_kind(host, "beam"))?;
                        if line.is_arc() {
                            return unsuitable("is curved, and only straight beams can have bars");
                        }
                        let (frame, length) = (Frame::new(line), line.length());
                        let z = |x: f64| from + (to - from) * x / length;
                        let ends = [inset, length - inset];
                        for (y, up) in ring(&profile, inset + diameter, spacing) {
                            bars.push(ends.map(|x| (frame.at(x, y), z(x) + up)));
                        }
                        let link = ring(&profile, inset, f64::MAX);
                        for x in spread(inset, length - inset, spacing) {
                            for (i, (y, up)) in link.iter().enumerate() {
                                let (y2, up2) = link[(i + 1) % link.len()];
                                let a = (frame.at(x, *y), z(x) + up);
                                bars.push([a, (frame.at(x, y2), z(x) + up2)]);
                            }
                        }
                    }
                    (Structural::Pad(_) | Structural::Strip { .. }, Some(_)) => {
                        let shape = self.structural_shape(host);
                        let shape = shape.ok_or_else(|| wrong_kind(host, "footing"))?;
                        let footing = &shape.prisms[0];
                        mat(&[&footing.outline], footing.low + inset, 1.0);
                    }
                    _ => return unsuitable("is not something of concrete that can have bars"),
                }
            }
            _ => return unsuitable("cannot have bars"),
        }
        match bars.len() {
            0 => unsuitable("is too small for bars and their cover"),
            1..=50_000 => Ok(bars),
            _ => unsuitable("would have too many bars: space them further apart"),
        }
    }

    /// Whole volume, and the length and number of whatever it is counted in.
    fn quantities(&self, id: ElementId) -> Result<(f64, f64, usize)> {
        let odd = || wrong_kind(id, "structural element");
        let kind = self.structural_type(self.type_of(id)?).ok_or_else(odd)?;
        let built = || self.structural_shape(id).ok_or_else(odd);
        let solid = |shape: &ComponentShape| -> f64 {
            let parts = shape.prisms.iter();
            parts
                .map(|p| signed_area(&p.outline).abs() * (p.high - p.low))
                .sum()
        };
        Ok(match (self.structural(id)?, kind) {
            (Structural::Beam(_), StructuralType::Member { profile, .. }) => {
                let (line, [from, to], ..) = self.beam_middle(id).ok_or_else(odd)?;
                let length = line.length().hypot(to - from);
                (length * profile.area(), length, 1)
            }
            (Structural::Post(post), StructuralType::Member { profile, .. }) => {
                let [low, high] = self.post_range(id, post).ok_or_else(odd)?;
                ((high - low) * profile.area(), high - low, 1)
            }
            (Structural::System(system), StructuralType::Member { profile, stuff }) => {
                let members = self.system_members(id, system, &profile, stuff);
                let (lines, _) = members.ok_or_else(odd)?;
                let length: f64 = lines.iter().map(|l| l.length()).sum();
                (length * profile.area(), length, lines.len())
            }
            (Structural::Truss(truss), _) => (solid(&built()?), truss.line.length(), 1),
            (Structural::Strip { wall }, _) => {
                let length = self.wall_geometry(*wall)?.centerline.length();
                (solid(&built()?), length, 1)
            }
            (Structural::Rebar(_), StructuralType::Rebar { diameter }) => {
                let bars = self.bars(id)?;
                let length: f64 = bars.iter().map(bar_length).sum();
                (length * diameter * diameter * TAU / 8.0, length, bars.len())
            }
            (Structural::Trim(_), _) => {
                let (volume, long) = self.trim_size(id)?;
                (volume, long, 1)
            }
            (Structural::Edging(edging), _) => (solid(&built()?), self.edging_length(edging)?, 1),
            _ => (solid(&built()?), 0.0, 1),
        })
    }

    pub(crate) fn structural_value(&self, id: ElementId, b: BuiltIn) -> Result<Option<Value>> {
        use BuiltIn as B;
        let structural = self.structural(id)?;
        let length = Value::Length;
        Ok(Some(match (b, structural) {
            (B::Level | B::BaseConstraint, _) => Value::Element(structural.level()),
            (B::HeightOffset | B::BaseOffset | B::StartOffset, _) => length(structural.offset()),
            (B::EndOffset, Structural::Beam(beam)) => length(beam.ends[1]),
            (B::StartExtension, Structural::Beam(beam)) => length(beam.extensions[0]),
            (B::EndExtension, Structural::Beam(beam)) => length(beam.extensions[1]),
            (B::StartCutback | B::EndCutback, Structural::Beam(beam)) => {
                let Some(StructuralType::Member { stuff, .. }) =
                    self.structural_type(self.type_of(id)?)
                else {
                    return Ok(None);
                };
                length(self.cutback(id, beam, stuff, usize::from(b == B::EndCutback)))
            }
            (B::ZJustification, Structural::Beam(beam)) => {
                Value::Choice(beam.justification.name().into())
            }
            (B::Rotation, Structural::Post(Post { rotation, .. }))
            | (B::Rotation, Structural::Pad(Pad { rotation, .. })) => Value::Angle(*rotation),
            (B::Rotation, Structural::System(system)) => Value::Angle(system.direction),
            (B::Spacing, Structural::System(system)) => length(system.spacing),
            (B::Spacing, Structural::Rebar(rebar)) => length(rebar.spacing),
            (B::Cover, Structural::Rebar(rebar)) => length(rebar.cover),
            (B::WallOffset, Structural::Trim(trim)) => length(trim.out),
            (B::OnInterior, Structural::Trim(trim)) => Value::YesNo(trim.interior),
            (B::UpOffset, Structural::Edging(edging)) => length(edging.up),
            (B::EdgeOffset, Structural::Edging(edging)) => length(edging.out),
            (B::ReturnLength, Structural::Edging(edging)) => length(edging.returns),
            (B::Volume, _) => Value::Volume(self.quantities(id)?.0),
            (B::Length | B::TotalLength, _) => length(self.quantities(id)?.1),
            (B::Quantity, _) => Value::Integer(self.quantities(id)?.2 as i64),
            (B::Weight, _) => {
                let stuff = match self.structural_type(self.type_of(id)?) {
                    Some(
                        StructuralType::Member { stuff, .. } | StructuralType::Edge { stuff, .. },
                    ) => stuff,
                    _ => Stuff::Steel,
                };
                let weight = self.quantities(id)?.0 / 1e9 * stuff.density();
                Value::Number((weight * 100.0).round() / 100.0)
            }
            _ => return Ok(None),
        }))
    }

    /// What a choice can be, for a parameter that is one.
    pub fn choices(&self, parameter: BuiltIn) -> Vec<String> {
        let names = match parameter {
            BuiltIn::FillPattern => {
                return self.hatches().into_iter().map(|(_, name)| name).collect();
            }
            BuiltIn::LocationLine => crate::LocationLine::ALL.map(|l| l.name()).to_vec(),
            BuiltIn::WrapsAtOpenings | BuiltIn::WrapsAtEnds => {
                crate::Wrap::ALL.map(|w| w.name()).to_vec()
            }
            BuiltIn::RafterCut => crate::RafterCut::ALL.map(|c| c.name()).to_vec(),
            BuiltIn::StairSupport => crate::StairSupport::ALL.map(|s| s.name()).to_vec(),
            BuiltIn::ZJustification => Justification::ALL.map(|j| j.name()).to_vec(),
            BuiltIn::TagOrientation => crate::TagTurn::ALL.map(|t| t.name()).to_vec(),
            BuiltIn::TickMark => crate::TickMark::ALL.map(|t| t.name()).to_vec(),
            BuiltIn::LengthUnits => crate::LengthUnit::ALL.map(|u| u.name()).to_vec(),
            BuiltIn::AlternateUnits => crate::dimension_style::alternates(),
            BuiltIn::TextAlign => crate::TextAlign::ALL.map(|a| a.name()).to_vec(),
            BuiltIn::TextFinish => crate::TextFinish::ALL.map(|f| f.name()).to_vec(),
            BuiltIn::StructuralMaterial => Stuff::ALL.map(|s| s.name()).to_vec(),
            _ => vec![],
        };
        names.into_iter().map(String::from).collect()
    }

    /// Whether a structural element can still be built.
    pub(crate) fn check_structural(&self, id: ElementId) -> Result<bool> {
        let finite = |v: &f64| v.is_finite();
        let built = match self.structural(id)? {
            Structural::Beam(beam) => {
                beam.ends.iter().chain(&beam.extensions).all(finite)
                    && beam.line.length() >= MIN_SIZE
                    && beam.line.length() + beam.extensions[0] + beam.extensions[1] >= MIN_SIZE
            }
            Structural::Post(post) => post.rotation.is_finite() && self.top_of(id)?.1 >= MIN_SIZE,
            Structural::System(system) => {
                system.offset.is_finite()
                    && system.spacing >= MIN_SIZE * 10.0
                    && !self.system_lines(system).is_empty()
            }
            Structural::Truss(truss) => truss.offset.is_finite(),
            Structural::Pad(pad) => pad.offset.is_finite() && pad.rotation.is_finite(),
            Structural::Strip { wall } => self.wall(*wall).is_ok(),
            Structural::Rebar(rebar) => {
                let sensible = rebar.spacing >= 20.0 && rebar.cover >= 0.0;
                if !sensible || !rebar.spacing.is_finite() || !rebar.cover.is_finite() {
                    return Ok(false);
                }
                // Says what is wrong, rather than only that something is.
                self.bars(id)?;
                true
            }
            Structural::Connection(connection) => {
                let kind = self.structural_type(self.type_of(id)?);
                let base = matches!(
                    kind,
                    Some(StructuralType::Connection {
                        kind: ConnectionKind::BasePlate,
                        ..
                    })
                );
                let fits = match self.structural(connection.member)? {
                    Structural::Post(_) => base && connection.end == 0,
                    Structural::Beam(_) => !base && connection.end < 2,
                    _ => false,
                };
                fits && self.structural_shape(id).is_some()
            }
            Structural::Trim(trim) => [trim.up, trim.out].iter().all(|v| v.abs() <= 100_000.0),
            Structural::Edging(edging) => {
                [edging.up, edging.out].iter().all(|v| v.abs() <= 10_000.0)
                    && self.structural_shape(id).is_some()
            }
        };
        Ok(built)
    }

    /// Checks one as read from a file, by itself.
    pub(crate) fn check_structural_record(&self, structural: &Structural) -> Result<()> {
        structural
            .level()
            .map_or(Ok(()), |l| self.level(l).map(|_| ()))?;
        structural
            .host()
            .map_or(Ok(()), |h| self.instance(h).map(|_| ()))?;
        check_points(&structural.points())?;
        match structural {
            Structural::Beam(beam) => check_line(beam.line),
            Structural::Truss(truss) => check_straight(truss.line),
            Structural::Post(Post {
                top: TopConstraint::Level { level, .. },
                ..
            }) => self.level(*level).map(|_| ()),
            Structural::System(system) => {
                crate::slab::check_loops(std::slice::from_ref(&system.outline))
            }
            _ => Ok(()),
        }
    }

    /// The space between beams, trusses and walls on a level round a point,
    /// for a beam system.
    pub fn bay_at(&self, level: ElementId, at: Point2) -> Option<Enclosure> {
        let elevation = self.level(level).ok()?.elevation;
        let mut lines = vec![];
        for (id, instance) in self.instances() {
            match &instance.shape {
                Shape::Structural(Structural::Beam(beam)) => {
                    let base = self.level(beam.level).ok()?.elevation;
                    if beam
                        .ends
                        .iter()
                        .all(|z| (base + z - elevation).abs() < 1000.0)
                    {
                        lines.push(beam.line);
                    }
                }
                Shape::Structural(Structural::Truss(truss)) if truss.level == level => {
                    lines.push(truss.line);
                }
                Shape::Wall(_) => {
                    let g = self.wall_geometry(id).ok()?;
                    if g.base_elevation < elevation - 1.0 && g.top_elevation > elevation - 1000.0 {
                        lines.push(g.centerline);
                    }
                }
                _ => {}
            }
        }
        let bays = crate::regions::enclosures(&lines);
        bays.into_iter().find(|b| b.contains(at))
    }

    /// Everything that depends on others for its place, and what on.
    pub(crate) fn supported(&self) -> impl Iterator<Item = (ElementId, ElementId)> {
        self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Structural(structural) => Some((id, structural.host()?)),
            _ => None,
        })
    }
}

impl Transaction<'_> {
    pub(crate) fn set_structural(&mut self, id: ElementId, to: Structural) -> Result<()> {
        self.update_instance(id, |i| i.shape = Shape::Structural(to))
    }

    pub(crate) fn add_structural(
        &mut self,
        type_id: ElementId,
        category: Category,
        structural: Structural,
    ) -> Result<ElementId> {
        if self.category(type_id)? != category || self.structural_type(type_id).is_none() {
            return Err(wrong_kind(type_id, "type that suits"));
        }
        self.check_structural_record(&structural)?;
        Ok(self.add_instance(type_id, Shape::Structural(structural)))
    }

    /// Adds a beam along a line, with each end at a height above the level.
    /// One that slopes steeply is a brace.
    pub fn create_beam(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        line: Line2,
        ends: [f64; 2],
    ) -> Result<ElementId> {
        let beam = Beam {
            level,
            line,
            ends,
            justification: Justification::default(),
            extensions: [0.0; 2],
            cutbacks: [None; 2],
        };
        self.add_structural(type_id, Category::StructuralFraming, Structural::Beam(beam))
    }

    pub fn create_post(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        top: TopConstraint,
        position: Point2,
        rotation: f64,
    ) -> Result<ElementId> {
        let post = Post {
            level,
            base_offset: 0.0,
            top,
            position,
            rotation,
        };
        self.add_structural(type_id, Category::StructuralColumns, Structural::Post(post))
    }

    /// Fills the bay round a point with beams that run in some direction.
    pub fn create_beam_system(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        at: Point2,
        direction: f64,
        spacing: f64,
    ) -> Result<ElementId> {
        let bay = self.bay_at(level, at).ok_or(Error::InvalidValue(
            "there are no beams or walls all round that point on this level".into(),
        ))?;
        let system = BeamSystem {
            level,
            offset: 0.0,
            outline: bay.outline,
            direction,
            spacing,
        };
        self.add_structural(type_id, Category::BeamSystems, Structural::System(system))
    }

    pub fn create_truss(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        line: Line2,
    ) -> Result<ElementId> {
        let truss = Truss {
            level,
            offset: 0.0,
            line,
        };
        self.add_structural(type_id, Category::Trusses, Structural::Truss(truss))
    }

    /// Adds a footing with its top at a level.
    pub fn create_pad(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        position: Point2,
    ) -> Result<ElementId> {
        if !matches!(
            self.structural_type(type_id),
            Some(StructuralType::Pad { .. })
        ) {
            return Err(wrong_kind(type_id, "type of isolated footing"));
        }
        let pad = Pad {
            level,
            offset: 0.0,
            position,
            rotation: 0.0,
        };
        self.add_structural(type_id, Category::Foundations, Structural::Pad(pad))
    }

    /// Adds a footing under a wall, which follows it from then on.
    pub fn create_strip(&mut self, type_id: ElementId, wall: ElementId) -> Result<ElementId> {
        self.wall(wall)?;
        if !matches!(
            self.structural_type(type_id),
            Some(StructuralType::Strip { .. })
        ) {
            return Err(wrong_kind(type_id, "type of wall footing"));
        }
        self.alone_on(wall, |s| matches!(s, Structural::Strip { .. }))?;
        self.add_structural(type_id, Category::Foundations, Structural::Strip { wall })
    }

    /// Puts bars in something made of concrete.
    pub fn create_rebar(
        &mut self,
        type_id: ElementId,
        host: ElementId,
        spacing: f64,
        cover: f64,
    ) -> Result<ElementId> {
        self.alone_on(host, |s| matches!(s, Structural::Rebar(_)))?;
        let rebar = Rebar {
            host,
            spacing,
            cover,
        };
        self.add_structural(type_id, Category::Rebar, Structural::Rebar(rebar))
    }

    /// Adds plates and bolts to an end of a beam, or to the foot of a column.
    pub fn create_connection(
        &mut self,
        type_id: ElementId,
        member: ElementId,
        end: usize,
    ) -> Result<ElementId> {
        self.alone_on(
            member,
            |s| matches!(s, Structural::Connection(c) if c.end == end),
        )?;
        let connection = Connection { member, end };
        self.add_structural(
            type_id,
            Category::Connections,
            Structural::Connection(connection),
        )
    }

    /// Checks that nothing of the same kind is there already.
    fn alone_on(&self, host: ElementId, same: impl Fn(&Structural) -> bool) -> Result<()> {
        let mut there = self.supported().filter(|(_, h)| *h == host);
        match there.any(|(id, _)| self.structural(id).is_ok_and(&same)) {
            true => Err(Error::InUse(format!(
                "element {host}, which has one already,"
            ))),
            false => Ok(()),
        }
    }

    pub(crate) fn set_structural_value(
        &mut self,
        id: ElementId,
        b: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        use BuiltIn as B;
        if let (B::Level | B::BaseConstraint, Value::Element(level)) = (b, value) {
            let level = level.ok_or(Error::InvalidValue("this needs a level".into()))?;
            self.level(level)?;
        }
        let mut structural = self.structural(id)?.clone();
        let place = match (b, &mut structural) {
            (B::Level | B::BaseConstraint, s) => {
                if let (Some(level), Value::Element(Some(to))) = (s.level_mut(), value) {
                    *level = *to;
                }
                None
            }
            (B::HeightOffset | B::BaseOffset | B::StartOffset, s) => s.offset_mut(),
            (B::EndOffset, Structural::Beam(beam)) => Some(&mut beam.ends[1]),
            (B::StartExtension, Structural::Beam(beam)) => Some(&mut beam.extensions[0]),
            (B::EndExtension, Structural::Beam(beam)) => Some(&mut beam.extensions[1]),
            (B::StartCutback | B::EndCutback, Structural::Beam(beam)) => {
                if let Value::Length(v) = value {
                    if !(-1000.0..=1000.0).contains(v) {
                        return Err(Error::InvalidValue(
                            "a beam is cut back by 1 m at most".into(),
                        ));
                    }
                    beam.cutbacks[usize::from(b == B::EndCutback)] = Some(*v);
                }
                None
            }
            (B::ZJustification, Structural::Beam(beam)) => {
                let mut all = Justification::ALL.into_iter();
                let found = all.find(|j| *value == Value::Choice(j.name().into()));
                beam.justification = found.ok_or(Error::InvalidValue(
                    "a beam is justified by its Top, Center or Bottom".into(),
                ))?;
                None
            }
            (B::Rotation, Structural::Post(post)) => Some(&mut post.rotation),
            (B::Rotation, Structural::Pad(pad)) => Some(&mut pad.rotation),
            (B::Rotation, Structural::System(system)) => Some(&mut system.direction),
            (B::Spacing, Structural::System(system)) => Some(&mut system.spacing),
            (B::Spacing, Structural::Rebar(rebar)) => Some(&mut rebar.spacing),
            (B::Cover, Structural::Rebar(rebar)) => Some(&mut rebar.cover),
            (B::WallOffset, Structural::Trim(trim)) => Some(&mut trim.out),
            (B::OnInterior, Structural::Trim(trim)) => {
                if let Value::YesNo(on) = value {
                    trim.interior = *on;
                }
                None
            }
            (B::UpOffset, Structural::Edging(edging)) => Some(&mut edging.up),
            (B::EdgeOffset, Structural::Edging(edging)) => Some(&mut edging.out),
            (B::ReturnLength, Structural::Edging(edging)) => {
                if let Value::Length(v) = value
                    && !(0.0..=10_000.0).contains(v)
                {
                    return Err(Error::InvalidValue(
                        "returns go from 0 to 10 m round a corner".into(),
                    ));
                }
                Some(&mut edging.returns)
            }
            // The rest are shared with other kinds of element.
            _ => return Ok(false),
        };
        if let Some(place) = place
            && let Value::Length(v) | Value::Angle(v) = value
        {
            *place = *v;
        }
        self.update_instance(id, |i| i.shape = Shape::Structural(structural))?;
        Ok(true)
    }

    pub fn set_structural_type(&mut self, id: ElementId, to: StructuralType) -> Result<()> {
        to.check()?;
        let mut record = self.type_record(id)?.clone();
        if !record
            .structural
            .is_some_and(|old| std::mem::discriminant(&old) == std::mem::discriminant(&to))
        {
            return Err(wrong_kind(id, "structural type of that kind"));
        }
        record.structural = Some(to);
        self.write(id, Some(Record::Type(record)));
        Ok(())
    }

    /// Adds beams along grid lines, between each crossing and the next.
    pub fn create_beams_on_grids(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        grids: &BTreeSet<ElementId>,
    ) -> Result<Vec<ElementId>> {
        let mut made = vec![];
        for (line, at) in self.crossings(grids) {
            for pair in at.windows(2) {
                let line = line.part(pair[0], pair[1]);
                made.push(self.create_beam(type_id, level, line, [0.0; 2])?);
            }
        }
        Ok(made)
    }

    /// Adds a column wherever two grid lines cross.
    pub fn create_posts_at_grids(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        top: TopConstraint,
        grids: &BTreeSet<ElementId>,
    ) -> Result<Vec<ElementId>> {
        let mut places: Vec<Point2> = vec![];
        for (line, at) in self.crossings(grids) {
            for p in at.into_iter().map(|d| line.at(d)) {
                if !places.iter().any(|q| Line2::new(*q, p).length() < 1.0) {
                    places.push(p);
                }
            }
        }
        let posts = places.into_iter();
        posts
            .map(|p| self.create_post(type_id, level, top, p, 0.0))
            .collect()
    }

    /// Each grid line with where the others cross it, in order along it.
    fn crossings(&self, grids: &BTreeSet<ElementId>) -> Vec<(Line2, Vec<f64>)> {
        let lines: Vec<_> = self
            .grids()
            .into_iter()
            .filter(|(id, _)| grids.contains(id))
            .collect();
        let crossed = lines.iter().map(|(id, line)| {
            let others = lines.iter().filter(|(other, _)| other != id);
            let mut at: Vec<f64> = others
                .flat_map(|(_, other)| {
                    // A curve can be crossed twice.
                    let near = [0.0, 0.5, 1.0].map(|part| line.at(line.length() * part));
                    let met = near.map(|p| line.crossing(*other, p));
                    // Where they would only meet if the other went on is no crossing.
                    let reach = -1.0..=other.length() + 1.0;
                    met.into_iter()
                        .flatten()
                        .filter(move |p| reach.contains(&other.distance_along(*p)))
                })
                .map(|p| line.distance_along(p))
                .filter(|d| (-1.0..=line.length() + 1.0).contains(d))
                .collect();
            at.sort_by(f64::total_cmp);
            at.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            (*line, at)
        });
        crossed.collect()
    }
}

/// A category, the family in it, and that family's types.
type UsualFamily = (Category, &'static str, Vec<(&'static str, StructuralType)>);

/// Structural types that every project has, by category and family.
pub(crate) fn usual_types() -> Vec<UsualFamily> {
    let concrete = |width, height| StructuralType::Member {
        profile: Profile::Rectangle { width, height },
        stuff: Stuff::Concrete,
    };
    let steel = |profile| StructuralType::Member {
        profile,
        stuff: Stuff::Steel,
    };
    let i = |height, width, web, flange| {
        steel(Profile::I {
            width,
            height,
            web,
            flange,
        })
    };
    let channel = |height, width, web, flange| {
        steel(Profile::Channel {
            width,
            height,
            web,
            flange,
        })
    };
    let tube = |width, height, web| Profile::Tube { width, height, web };
    let angle = |width, web| Profile::Angle {
        width,
        height: width,
        web,
    };
    let timber = |width, height| StructuralType::Member {
        profile: Profile::Rectangle { width, height },
        stuff: Stuff::Timber,
    };
    let edge = |stuff, profile| StructuralType::Edge { profile, stuff };
    let plate = |kind, thickness, bolt| StructuralType::Connection {
        kind,
        thickness,
        bolt,
    };
    let truss = |verticals| StructuralType::Truss {
        height: 1500.0,
        panels: 8,
        verticals,
        chord: tube(150.0, 150.0, 8.0),
        web: tube(90.0, 90.0, 5.0),
    };
    vec![
        (
            Category::StructuralFraming,
            "Structural Framing",
            vec![
                ("UB 305 x 165 x 40", i(303.4, 165.0, 6.0, 10.2)),
                ("UB 203 x 133 x 25", i(203.2, 133.2, 5.7, 7.8)),
                ("UB 457 x 191 x 67", i(453.4, 189.9, 8.5, 12.7)),
                ("PFC 200 x 75 x 23", channel(200.0, 75.0, 6.0, 12.5)),
                ("SHS 100 x 100 x 6", steel(tube(100.0, 100.0, 6.0))),
                ("CHS 114", steel(Profile::Round { diameter: 114.3 })),
                ("Angle 100 x 100 x 10", steel(angle(100.0, 10.0))),
                ("Concrete 300 x 600", concrete(300.0, 600.0)),
                ("Timber 47 x 220", timber(47.0, 220.0)),
            ],
        ),
        (
            Category::StructuralColumns,
            "Structural Column",
            vec![
                ("UC 203 x 203 x 46", i(203.2, 203.6, 7.2, 11.0)),
                ("UC 254 x 254 x 73", i(254.1, 254.6, 8.6, 14.2)),
                ("SHS 150 x 150 x 8", steel(tube(150.0, 150.0, 8.0))),
                ("Concrete 400 x 400", concrete(400.0, 400.0)),
                (
                    "Concrete 450 round",
                    StructuralType::Member {
                        profile: Profile::Round { diameter: 450.0 },
                        stuff: Stuff::Concrete,
                    },
                ),
            ],
        ),
        (
            Category::BeamSystems,
            "Beam System",
            vec![
                ("Timber joists 47 x 220", timber(47.0, 220.0)),
                ("UB 203 x 133 x 25", i(203.2, 133.2, 5.7, 7.8)),
            ],
        ),
        (
            Category::Trusses,
            "Truss",
            vec![
                ("Pratt - 1500mm", truss(true)),
                ("Warren - 1500mm", truss(false)),
            ],
        ),
        (
            Category::Foundations,
            "Foundation",
            vec![
                (
                    "Pad 1500 x 1500 x 450",
                    StructuralType::Pad {
                        width: 1500.0,
                        length: 1500.0,
                        depth: 450.0,
                    },
                ),
                (
                    "Strip 600 x 250",
                    StructuralType::Strip {
                        width: 600.0,
                        depth: 250.0,
                    },
                ),
            ],
        ),
        (
            Category::Rebar,
            "Reinforcement",
            vec![
                ("H12", StructuralType::Rebar { diameter: 12.0 }),
                ("H10", StructuralType::Rebar { diameter: 10.0 }),
                ("H16", StructuralType::Rebar { diameter: 16.0 }),
                ("H20", StructuralType::Rebar { diameter: 20.0 }),
            ],
        ),
        (
            Category::Connections,
            "Connection",
            vec![
                ("End plate", plate(ConnectionKind::EndPlate, 10.0, 20.0)),
                ("Fin plate", plate(ConnectionKind::FinPlate, 10.0, 20.0)),
                ("Base plate", plate(ConnectionKind::BasePlate, 20.0, 24.0)),
            ],
        ),
        (
            Category::WallSweeps,
            "Wall Sweep",
            vec![
                (
                    "Skirting 20 x 150",
                    edge(
                        Stuff::Timber,
                        EdgeProfile::Board {
                            width: 20.0,
                            height: 150.0,
                        },
                    ),
                ),
                (
                    "Dado Rail 25 x 60",
                    edge(
                        Stuff::Timber,
                        EdgeProfile::Board {
                            width: 25.0,
                            height: 60.0,
                        },
                    ),
                ),
                (
                    "Cornice 120 x 120",
                    edge(
                        Stuff::Timber,
                        EdgeProfile::Cornice {
                            width: 120.0,
                            height: 120.0,
                        },
                    ),
                ),
                (
                    "String Course 75 x 225",
                    edge(
                        Stuff::Concrete,
                        EdgeProfile::Board {
                            width: 75.0,
                            height: 225.0,
                        },
                    ),
                ),
            ],
        ),
        (
            Category::WallReveals,
            "Reveal",
            vec![
                (
                    "Groove 20 x 20",
                    edge(
                        Stuff::Concrete,
                        EdgeProfile::Groove {
                            width: 20.0,
                            height: 20.0,
                        },
                    ),
                ),
                (
                    "Recess 40 x 150",
                    edge(
                        Stuff::Concrete,
                        EdgeProfile::Groove {
                            width: 40.0,
                            height: 150.0,
                        },
                    ),
                ),
            ],
        ),
        (
            Category::Fascias,
            "Fascia",
            vec![
                (
                    "Timber 25 x 225",
                    edge(
                        Stuff::Timber,
                        EdgeProfile::Board {
                            width: 25.0,
                            height: 225.0,
                        },
                    ),
                ),
                (
                    "Timber 25 x 300",
                    edge(
                        Stuff::Timber,
                        EdgeProfile::Board {
                            width: 25.0,
                            height: 300.0,
                        },
                    ),
                ),
            ],
        ),
        (
            Category::Gutters,
            "Gutter",
            vec![
                (
                    "Half round 125",
                    edge(
                        Stuff::Steel,
                        EdgeProfile::HalfRound {
                            width: 125.0,
                            web: 2.0,
                        },
                    ),
                ),
                (
                    "Box 125 x 100",
                    edge(
                        Stuff::Steel,
                        EdgeProfile::Box {
                            width: 125.0,
                            height: 100.0,
                            web: 2.0,
                        },
                    ),
                ),
            ],
        ),
        (
            Category::SlabEdges,
            "Slab Edge",
            vec![(
                "Thickened 300 x 300",
                edge(
                    Stuff::Concrete,
                    EdgeProfile::Under {
                        width: 300.0,
                        height: 300.0,
                    },
                ),
            )],
        ),
    ]
}
