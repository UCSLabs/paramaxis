//! What is drawn on one view besides the model: angles, radii, spot heights,
//! lines and hatched regions. What they say is worked out from the model.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::annotation::Reference;
use crate::document::wrong_kind;
use crate::geometry::{MIN_SIZE, carry_run, check_run, run, run_points};
use crate::model::{Shape, Values};
use crate::slab::check_loops;
use crate::transaction::{Transaction, check_points};
use crate::{
    BuildingModel, Category, Color, Dashes, Document, ElementId, Error, Facing, Graphics, Line2,
    Loop, Point2, RegionShape, RegionStyle, Result, SideEdge, SideReference, Transform,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Drafting {
    /// The plan it is on, unless it is on an upright view.
    pub view: Option<ElementId>,
    /// Where points are distances across and up instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
    pub kind: Draft,
}

/// An upright view of the building, or a sheet, which is drawn on in the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Facing(Facing),
    Section(ElementId),
    /// A 3D view with a name of its own. Nothing can be drawn on it.
    Model(ElementId),
    /// A sheet itself, in millimetres on paper from its bottom left corner.
    Sheet(ElementId),
}

/// What is measured of a curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CurveSays {
    #[default]
    Radius,
    Diameter,
    /// How long it is, along it.
    Length,
}

impl CurveSays {
    pub const ALL: [Self; 3] = [Self::Radius, Self::Diameter, Self::Length];

    fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Radius => "Radius",
            Self::Diameter => "Diameter",
            Self::Length => "Length of arc",
        }
    }
}

/// What is said about one place on a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpotSays {
    #[default]
    Height,
    /// How far across and up the plan it is from the origin of the project.
    Coordinates,
    /// How steep what is there is, and which way is down.
    Slope,
    /// That as a triangle, with how far it rises for every hundred along. Only
    /// on elevations and sections.
    Triangle,
    /// How far east and north it is on the survey's grid.
    Survey,
    /// How high it is by the survey.
    SurveyHeight,
}

impl SpotSays {
    /// What can be said on plans.
    pub const ALL: [Self; 5] = [
        Self::Height,
        Self::SurveyHeight,
        Self::Coordinates,
        Self::Survey,
        Self::Slope,
    ];
    /// What can be said on elevations and sections.
    pub const UPRIGHT: [Self; 6] = [
        Self::Height,
        Self::SurveyHeight,
        Self::Coordinates,
        Self::Survey,
        Self::Slope,
        Self::Triangle,
    ];

    fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Height => "Height",
            Self::Coordinates => "Coordinates",
            Self::Slope => "Slope",
            Self::Triangle => "Slope as a triangle",
            Self::Survey => "Survey coordinates",
            Self::SurveyHeight => "Survey height",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Draft {
    /// Between two straight things, in whichever of the four corners between
    /// them a point is.
    Angle {
        references: [Reference; 2],
        at: Point2,
    },
    /// Of a curved wall, written at a point.
    Radius {
        wall: ElementId,
        at: Point2,
        #[serde(default, skip_serializing_if = "CurveSays::is_usual")]
        says: CurveSays,
    },
    /// How high the floor or the ground is at a point, or where that is.
    Spot {
        at: Point2,
        #[serde(default, skip_serializing_if = "SpotSays::is_usual")]
        says: SpotSays,
    },
    /// How high something seen on an elevation or a section is.
    Height {
        /// The middle of the writing.
        at: Point2,
        /// What it points to: as high as that was when it was drawn, if it is
        /// about something.
        to: Point2,
        /// A place that stays as it is, if not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        of: Option<crate::SideReference>,
    },
    /// The angle between two edges seen on an elevation or a section, in the
    /// corner that a point is in.
    SideAngle {
        edges: [SideEdge; 2],
        at: Point2,
    },
    /// The same as a radius, of a curve that is seen there.
    SideRadius {
        edge: SideEdge,
        at: Point2,
        #[serde(default, skip_serializing_if = "CurveSays::is_usual")]
        says: CurveSays,
    },
    /// What is said about a place on an edge there.
    SideSpot {
        edge: SideEdge,
        /// How much of the way along the edge it is.
        share: f64,
        /// Where that was when `at` was chosen.
        to: Point2,
        /// Where the writing goes, or an arrow.
        at: Point2,
        #[serde(default, skip_serializing_if = "SpotSays::is_usual")]
        says: SpotSays,
    },
    Line {
        points: Vec<Point2>,
        dashed: bool,
        /// How each part curves, as [`Line2::bulge`]. Empty if all are straight.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bulges: Vec<f64>,
    },
    /// An area filled as its type says.
    Region(RegionShape),
    Text(crate::Note),
    /// A key beside what it points to, explained in a list of them.
    Keynote {
        at: Point2,
        to: Point2,
        /// Empty if it is about something that has one.
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<crate::KeynoteOf>,
    },
    /// Round what has changed since the last issue.
    Cloud {
        outline: Loop,
        /// The one of the project's revisions that it is for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u32>,
        /// The middle of its number. By a corner of it, if not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number_at: Option<Point2>,
    },
    /// Where one part of a plan leaves off and the next goes on.
    Matchline {
        points: Vec<Point2>,
        /// Whether it is on every plan, rather than only where it was drawn.
        #[serde(default, skip_serializing_if = "crate::upright::is_off")]
        everywhere: bool,
    },
    /// Says which sheet to look at for another view.
    Reference {
        at: Point2,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<crate::Placed>,
        /// How it marks what that view is of. It starts where it is, instead
        /// of being written there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mark: Option<ViewMark>,
    },
    /// Numbers up the steps of a stair.
    Steps {
        stair: ElementId,
        /// How far to the left of the middle they are, going up, as a share
        /// of the way to the edge.
        aside: f64,
        /// On the risers, rather than the treads.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        risers: bool,
        /// What the lowest is.
        first: i64,
    },
    /// Which way a floor or a bay of beams spans, or a stair goes.
    Way {
        of: ElementId,
        at: Point2,
    },
    /// Points north, so many radians anticlockwise from up the page.
    North {
        at: Point2,
        turn: f64,
        /// Whether it keeps to true north instead, wherever that is.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_true: bool,
    },
    /// One of a type of detail item.
    Item {
        kind: ElementId,
        at: Point2,
        /// Anticlockwise, in radians.
        turn: f64,
        mirrored: bool,
    },
    /// As many of a type of detail item as fit in a row.
    Row {
        kind: ElementId,
        from: Point2,
        to: Point2,
        /// From the middle of one to the next. As wide as they are, if not given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing: Option<f64>,
    },
    /// One of a type of symbol, as large on paper at any scale.
    Sign {
        kind: ElementId,
        at: Point2,
        /// Anticlockwise, in radians.
        turn: f64,
        mirrored: bool,
    },
    /// A bar that shows the scale of the view, from its left end.
    ScaleBar {
        at: Point2,
    },
    /// A quilt along a line, so wide to its left, or to its right if negative.
    Insulation {
        from: Point2,
        to: Point2,
        width: f64,
    },
    /// The distance between two points, written on a line through a third.
    Length {
        from: Point2,
        to: Point2,
        at: Point2,
    },
    /// A string of dimensions between things in the model, on an upright view.
    Dimension {
        references: Vec<SideReference>,
        at: Point2,
    },
    /// A type, on a legend.
    Symbol(crate::Symbol),
    /// Says something about an element, on an upright view.
    Tag {
        target: ElementId,
        at: Point2,
        leader: bool,
        #[serde(default, skip_serializing_if = "crate::TagTurn::is_usual")]
        turn: crate::TagTurn,
        #[serde(default, skip_serializing_if = "crate::TagLine::is_usual")]
        line: crate::TagLine,
        /// What else it is about.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        also: Vec<crate::TagHost>,
    },
}

/// What stands for a view that was made some other way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkShape {
    /// An outline round what it shows larger, between opposite corners.
    Callout,
    /// A line that it is cut along, and looks to the left of.
    Section,
    /// A place that it looks from, towards another.
    Elevation,
}

impl MarkShape {
    pub const ALL: [Self; 3] = [Self::Callout, Self::Section, Self::Elevation];

    pub fn name(self) -> &'static str {
        match self {
            Self::Callout => "Callout",
            Self::Section => "Section",
            Self::Elevation => "Elevation",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewMark {
    pub shape: MarkShape,
    /// The other corner, the end of the line, or what it looks towards.
    pub end: Point2,
}

impl ViewMark {
    /// The lines of it, and the middle of what is written with it, from where
    /// it starts. That is so many millimetres across on paper.
    pub fn drawn(self, start: Point2, says: String, paper: f64) -> Drawn {
        let half = says.chars().count() as f64 * 0.75;
        let end = self.end;
        let (dx, dy) = match away(start, end) > 0.0 {
            true => Line2::new(start, end).direction_at(0.0),
            false => (1.0, 0.0),
        };
        // So far on paper ahead of a place, and to the left of that.
        let from = |p: Point2, ahead: f64, left: f64| {
            let (x, y) = (ahead * paper, left * paper);
            Point2::new(p.x + dx * x - dy * y, p.y + dy * x + dx * y)
        };
        let (lines, at) = match self.shape {
            MarkShape::Callout => {
                let corners = [
                    start,
                    Point2::new(end.x, start.y),
                    end,
                    Point2::new(start.x, end.y),
                    start,
                ];
                let at = Point2::new(
                    start.x.min(end.x) + half * paper,
                    start.y.max(end.y) + paper * 2.5,
                );
                (vec![(corners.to_vec(), true)], at)
            }
            MarkShape::Section => {
                let arrow = |p| {
                    let arrow = [(-2.5, 0.0), (0.0, 4.0), (2.5, 0.0), (-2.5, 0.0)];
                    (arrow.map(|(x, y)| from(p, x, y)).to_vec(), false)
                };
                let lines = vec![(vec![start, end], true), arrow(start), arrow(end)];
                // Writing is level, so it needs more room beside a level line.
                (lines, from(start, -4.0 - half * dx.abs(), 0.0))
            }
            MarkShape::Elevation => {
                let round = arc(start, 3.0 * paper, 0.0, TAU);
                let arrow = [(1.5, 2.6), (6.0, 0.0), (1.5, -2.6)];
                let arrow = arrow.map(|(x, y)| from(start, x, y)).to_vec();
                let at = from(start, 8.5 + half * dx.abs(), 0.0);
                (vec![(round, false), (arrow, false)], at)
            }
        };
        Drawn {
            lines,
            label: Some((at, says)),
            mark: Some((start, self)),
            ..Drawn::default()
        }
    }
}

/// A region filled in, as it looks at one scale.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionFill {
    /// With curves divided up. One inside another is a hole.
    pub loops: Vec<Loop>,
    /// What is under the pattern, if it is not seen through.
    pub color: Option<Color>,
    pub lines: Vec<[Point2; 2]>,
    /// How close the lines are, in millimetres on paper.
    pub spacing: f64,
    /// Whether some of its edges are not drawn.
    pub is_open: bool,
}

impl RegionFill {
    pub fn contains(&self, p: Point2) -> bool {
        let around = self.loops.iter().filter(|l| crate::is_inside(l, p));
        around.count() % 2 == 1
    }
}

/// Edges of a region that have a line style.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnEdge {
    pub points: Vec<Point2>,
    pub graphics: Graphics,
    /// In millimetres on paper, if that is not as usual.
    pub width: Option<f64>,
    pub pattern: Option<Dashes>,
}

/// Lines and writing to show on a plan.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawn {
    /// RegionFill shapes, under everything else.
    pub fills: Vec<(Loop, Color)>,
    /// Regions, under those.
    pub region: Vec<RegionFill>,
    /// Each with whether it is dashed.
    pub lines: Vec<(Vec<Point2>, bool)>,
    /// Those that have a style of their own.
    pub edges: Vec<DrawnEdge>,
    /// Written with its middle at a point.
    pub label: Option<(Point2, String)>,
    /// How tall that is in millimetres on paper, if not as usual.
    pub height: Option<f64>,
    /// More of those.
    pub numbers: Vec<(Point2, String)>,
    /// Those that are part of a symbol or a detail item.
    pub words: Vec<crate::Words>,
    pub note: Option<Box<crate::NoteShape>>,
    /// Whether the label can be moved, with the last line, which is round it.
    pub is_loose: bool,
    /// What it stands for another view by, and where that starts.
    pub mark: Option<(Point2, ViewMark)>,
}

pub(crate) fn away(a: Point2, b: Point2) -> f64 {
    Line2::new(a, b).length()
}

pub(crate) fn arc(centre: Point2, radius: f64, from: f64, to: f64) -> Vec<Point2> {
    let steps = ((to - from).abs() / TAU * 72.0).ceil().max(2.0);
    (0..=steps as u32)
        .map(|i| {
            let (sin, cos) = (from + (to - from) * f64::from(i) / steps).sin_cos();
            Point2::new(centre.x + cos * radius, centre.y + sin * radius)
        })
        .collect()
}

/// How far the middle of what says a height is over the line under it, on paper.
pub const HEIGHT_OVER: f64 = 2.2;

/// Writing with a line under it, that goes on to point at a place.
/// That has the mark of a height there, or else a cross.
pub(crate) fn flagged(
    (at, to): (Point2, Point2),
    says: String,
    paper: f64,
    is_height: bool,
) -> Drawn {
    let half = says.chars().count() as f64 * paper * 0.9 + paper * 0.5;
    let under = at.y - paper * HEIGHT_OVER;
    let side = if to.x < at.x { -half } else { half };
    let place = |x: f64, y: f64| Point2::new(x, y);
    let tip = |x: f64| place(to.x + paper * x, to.y + paper * 2.4);
    let arm = |x: f64, y: f64| place(to.x + paper * x, to.y + paper * y);
    let marks = match is_height {
        true => vec![(vec![to, tip(-1.4), tip(1.4), to], false)],
        false => vec![
            (vec![arm(-1.2, -1.2), arm(1.2, 1.2)], false),
            (vec![arm(-1.2, 1.2), arm(1.2, -1.2)], false),
        ],
    };
    let line = vec![to, place(at.x + side, under), place(at.x - side, under)];
    Drawn {
        lines: marks.into_iter().chain([(line, false)]).collect(),
        label: Some((at, says)),
        ..Drawn::default()
    }
}

/// A height in metres, from zero.
pub(crate) fn said(z: f64) -> String {
    format!("{:+.3}", in_metres(z))
}

/// Not less than nothing by less than is written.
/// How far east and north something is.
pub(crate) fn placed_at(p: Point2) -> String {
    format!("E {:.3}  N {:.3}", in_metres(p.x), in_metres(p.y))
}

/// A height as surveys write it.
pub(crate) fn in_survey(v: f64) -> String {
    format!("{:.3} m", in_metres(v))
}

pub(crate) fn in_metres(v: f64) -> f64 {
    if v.abs() < 0.5 { 0.0 } else { v / 1000.0 }
}

/// How steep something is, from how far it rises for each unit across: as a
/// fall where it is slight, and an angle where it is not.
pub(crate) fn steepness(rise: f64) -> String {
    match 1.0 / rise {
        run if run >= 4.95 => {
            let run = format!("{run:.1}");
            format!("1:{}", run.strip_suffix(".0").unwrap_or(&run))
        }
        _ => {
            let angle = format!("{:.1}°", rise.atan().to_degrees());
            angle.replace(".0°", "°")
        }
    }
}

impl Draft {
    /// Whether it can be on a sheet itself. There is nothing there to measure,
    /// and whatever has a size of its own would be as large as it really is.
    fn suits_sheets(&self) -> bool {
        matches!(
            self,
            Self::Line { .. }
                | Self::Region(_)
                | Self::Text(_)
                | Self::Cloud { .. }
                | Self::Sign { .. }
        )
    }

    pub fn category(&self) -> Category {
        match self {
            Self::Angle { .. } | Self::Radius { .. } | Self::Length { .. } => Category::Dimensions,
            Self::SideAngle { .. } | Self::SideRadius { .. } => Category::Dimensions,
            Self::Text(_) => Category::TextNotes,
            Self::Spot { .. } | Self::Height { .. } | Self::SideSpot { .. } => {
                Category::SpotElevations
            }
            Self::Dimension { .. } => Category::Dimensions,
            Self::Keynote { .. }
            | Self::Tag { .. }
            | Self::Reference { .. }
            | Self::Steps { .. } => Category::Tags,
            Self::Line { .. }
            | Self::Cloud { .. }
            | Self::Matchline { .. }
            | Self::Way { .. }
            | Self::North { .. } => Category::DetailLines,
            Self::Region(_) => Category::FilledRegions,
            Self::Item { .. } | Self::Row { .. } => Category::DetailItems,
            Self::Insulation { .. } | Self::Symbol(_) | Self::ScaleBar { .. } => {
                Category::DetailLines
            }
            Self::Sign { .. } => Category::Symbols,
        }
    }

    pub(crate) fn points(&self) -> Vec<Point2> {
        match self {
            Self::Angle { at, .. }
            | Self::Radius { at, .. }
            | Self::SideAngle { at, .. }
            | Self::SideRadius { at, .. }
            | Self::Spot { at, .. }
            | Self::Way { at, .. }
            | Self::North { at, .. }
            | Self::Dimension { at, .. }
            | Self::Tag { at, .. }
            | Self::Item { at, .. }
            | Self::Sign { at, .. }
            | Self::ScaleBar { at } => vec![*at],
            Self::Reference { at, mark, .. } => {
                let end = mark.map(|m| m.end);
                [Some(*at), end].into_iter().flatten().collect()
            }
            Self::Symbol(symbol) => vec![symbol.at],
            // They are where their stair is.
            Self::Steps { .. } => vec![],
            Self::Text(note) => note.points(),
            Self::Row { from, to, .. } | Self::Insulation { from, to, .. } => vec![*from, *to],
            Self::Keynote { at, to, .. }
            | Self::Height { at, to, .. }
            | Self::SideSpot { at, to, .. } => {
                vec![*at, *to]
            }
            Self::Length { from, to, at } => vec![*from, *to, *at],
            Self::Line { points, bulges, .. } => run_points(points, bulges),
            Self::Cloud { outline, .. } => outline.clone(),
            Self::Matchline { points, .. } => points.clone(),
            Self::Region(shape) => shape.flat().concat(),
        }
    }

    /// Points at what it did before it was moved, if it points at anything.
    pub(crate) fn point_as(&mut self, was: &Self) {
        match (self, was) {
            (Self::Text(note), Self::Text(was)) => note.point_as(was),
            (Self::Keynote { to, .. }, Self::Keynote { to: was, .. }) => *to = *was,
            (
                Self::Tag { line, also, .. },
                Self::Tag {
                    line: was,
                    also: others,
                    ..
                },
            ) => {
                line.end = was.end;
                for (new, was) in also.iter_mut().zip(others) {
                    new.line.end = was.line.end;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn transform(&mut self, by: &Transform) {
        match self {
            // What a place on an edge is about stays where it is.
            Self::Angle { at, .. }
            | Self::Radius { at, .. }
            | Self::SideAngle { at, .. }
            | Self::SideRadius { at, .. }
            | Self::SideSpot { at, .. }
            | Self::Spot { at, .. }
            | Self::Dimension { at, .. }
            | Self::Way { at, .. }
            | Self::ScaleBar { at }
            | Self::North { at, .. } => *at = by.apply(*at),
            Self::Tag { at, line, also, .. } => {
                *at = by.apply(*at);
                line.transform(by);
                also.iter_mut().for_each(|h| h.line.transform(by));
            }
            Self::Reference { at, mark, .. } => {
                let end = mark.iter_mut().map(|m| &mut m.end);
                end.chain([at]).for_each(|p| *p = by.apply(*p));
            }
            Self::Text(note) => note.transform(by),
            Self::Steps { .. } => {}
            Self::Symbol(symbol) => symbol.at = by.apply(symbol.at),
            Self::Item {
                at, turn, mirrored, ..
            }
            | Self::Sign {
                at, turn, mirrored, ..
            } => by.carry(at, turn, mirrored),
            Self::Row { from, to, .. } => {
                [from, to].into_iter().for_each(|p| *p = by.apply(*p));
            }
            Self::Insulation { from, to, width } => {
                [from, to].into_iter().for_each(|p| *p = by.apply(*p));
                if by.is_mirrored() {
                    *width = -*width;
                }
            }
            Self::Region(shape) => shape.transform(by),
            Self::Keynote { at, to, .. } => {
                [at, to].into_iter().for_each(|p| *p = by.apply(*p));
            }
            Self::Height { at, to, of } => {
                *at = by.apply(*at);
                let moved = by.apply(*to);
                // What it is about stays as high as it is.
                let y = if of.is_some() { to.y } else { moved.y };
                *to = Point2::new(moved.x, y);
            }
            Self::Length { from, to, at } => {
                [from, to, at].into_iter().for_each(|p| *p = by.apply(*p));
            }
            Self::Line { points, bulges, .. } => {
                carry_run(points, bulges, |p| by.apply(p));
            }
            Self::Cloud {
                outline, number_at, ..
            } => {
                let all = outline.iter_mut().chain(number_at);
                all.for_each(|p| *p = by.apply(*p));
            }
            Self::Matchline { points, .. } => {
                points.iter_mut().for_each(|p| *p = by.apply(*p));
            }
        }
    }

    /// The type of detail item that it shows.
    pub(crate) fn item(&self) -> Option<ElementId> {
        match self {
            Self::Item { kind, .. } | Self::Row { kind, .. } | Self::Sign { kind, .. } => {
                Some(*kind)
            }
            _ => None,
        }
    }

    pub(crate) fn set_item(&mut self, to: ElementId) {
        if let Self::Item { kind, .. } | Self::Row { kind, .. } | Self::Sign { kind, .. } = self {
            *kind = to;
        }
    }

    /// Elements that it is about, and cannot do without.
    pub(crate) fn needs(&self) -> Vec<ElementId> {
        match self {
            Self::Angle { references, .. } => references.map(|r| r.element).to_vec(),
            Self::Radius { wall, .. } => vec![*wall],
            Self::SideAngle { edges, .. } => edges.map(|e| e.element).to_vec(),
            Self::SideRadius { edge, .. } | Self::SideSpot { edge, .. } => vec![edge.element],
            Self::Steps { stair, .. } => vec![*stair],
            Self::Way { of, .. } => vec![*of],
            Self::Dimension { references, .. } => references.iter().map(|r| r.element).collect(),
            Self::Tag { target, also, .. } => {
                let also = also.iter().map(|h| h.of);
                [*target].into_iter().chain(also).collect()
            }
            Self::Height { of, .. } => of.iter().map(|r| r.element).collect(),
            Self::Keynote { about, .. } => about.iter().map(|a| a.element()).collect(),
            _ => vec![],
        }
    }

    /// Whether nothing is left of it without some elements.
    pub(crate) fn goes_with(&self, ids: &std::collections::BTreeSet<ElementId>) -> bool {
        let mut left = self.needs();
        match self {
            Self::Symbol(symbol) => ids.contains(&symbol.kind),
            // One end alone measures nothing.
            Self::Dimension { .. } => {
                left.retain(|id| !ids.contains(id));
                left.len() < 2
            }
            // It is still about the rest.
            Self::Tag { .. } => left.iter().all(|id| ids.contains(id)),
            _ => left.iter().any(|id| ids.contains(id)),
        }
    }

    /// What it looks like, if that depends on nothing else. `paper` is how many
    /// millimetres each one on paper stands for.
    pub fn plainly(&self, paper: f64) -> Option<Drawn> {
        Some(match self {
            Self::Line {
                points,
                dashed,
                bulges,
            } => Drawn {
                numbers: vec![],
                words: vec![],
                height: None,
                fills: vec![],
                region: vec![],
                edges: vec![],
                lines: vec![(run_points(points, bulges), *dashed)],
                label: None,
                note: None,
                is_loose: false,
                mark: None,
            },
            Self::Insulation { from, to, width } => {
                let line = Line2::new(*from, *to);
                let (dx, dy) = line.direction_at(0.0);
                let place = |along: f64, across: f64| {
                    let (x, y) = (dx * along - dy * across, dy * along + dx * across);
                    Point2::new(from.x + x, from.y + y)
                };
                // Loops about half as wide as they are deep, ending with whole ones.
                let length = line.length();
                let loops = (length / (width.abs() * 0.5)).round().max(1.0);
                let steps = (loops as u32).min(2000) * 12;
                let wave = (0..=steps).map(|i| {
                    let t = f64::from(i) / f64::from(steps);
                    let turn = t * loops.min(2000.0) * TAU;
                    place(t * length, width * (0.5 - 0.48 * turn.cos()))
                });
                let edge = |across: f64| (vec![place(0.0, across), place(length, across)], false);
                Drawn {
                    lines: vec![(wave.collect(), false), edge(0.0), edge(*width)],
                    ..Drawn::default()
                }
            }
            Self::Text(note) => Drawn {
                note: Some(Box::new(crate::NoteShape {
                    note: note.clone(),
                    height: crate::NOTE_HEIGHT,
                })),
                ..Drawn::default()
            },
            Self::Height { at, to, .. } => flagged((*at, *to), said(to.y), paper, true),
            // Words by themselves, that go on away from what they are about.
            Self::Keynote {
                at,
                to,
                key,
                about: Some(crate::KeynoteOf::Description { .. }),
            } => {
                let away = if to.x < at.x { 1.0 } else { -1.0 };
                let half = (long(key) * 3.5 / 2.0 + 0.8) * paper;
                Drawn {
                    lines: vec![(vec![*at, *to], false)],
                    label: Some((Point2::new(at.x + away * half, at.y), key.clone())),
                    ..Drawn::default()
                }
            }
            Self::Keynote { at, to, key, .. } => {
                let half = (key.chars().count() as f64 * paper * 1.0).max(paper * 2.5);
                let high = paper * 2.5;
                let corner = |x: f64, y: f64| Point2::new(at.x + half * x, at.y + high * y);
                let frame = [
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (1.0, 1.0),
                    (-1.0, 1.0),
                    (-1.0, -1.0),
                ];
                let frame = frame.map(|(x, y)| corner(x, y)).to_vec();
                // From whichever side is nearer.
                let side = if to.x < at.x { -1.0 } else { 1.0 };
                Drawn {
                    note: None,
                    fills: vec![],
                    region: vec![],
                    edges: vec![],
                    numbers: vec![],
                    words: vec![],
                    height: None,
                    lines: vec![(frame, false), (vec![corner(side, 0.0), *to], false)],
                    label: Some((*at, key.clone())),
                    is_loose: false,
                    mark: None,
                }
            }
            Self::Cloud { outline, .. } => Drawn {
                lines: vec![(
                    crate::revision::bumps(outline, paper * crate::revision::USUAL_ARC),
                    false,
                )],
                ..Drawn::default()
            },
            Self::Matchline { points, .. } => Drawn {
                edges: vec![DrawnEdge {
                    points: points.clone(),
                    graphics: Graphics::default(),
                    width: Some(0.7),
                    pattern: Some(Dashes::CENTRE),
                }],
                ..Drawn::default()
            },
            Self::North { at, turn, .. } => {
                let place = |across: f64, along: f64| {
                    let (sin, cos) = turn.sin_cos();
                    let (x, y) = (across * paper, along * paper);
                    Point2::new(at.x + x * cos - y * sin, at.y + x * sin + y * cos)
                };
                let arrow = [
                    (0.0, 9.0),
                    (4.0, -6.0),
                    (0.0, -3.0),
                    (-4.0, -6.0),
                    (0.0, 9.0),
                ];
                let arrow = arrow.map(|(x, y)| place(x, y)).to_vec();
                Drawn {
                    fills: vec![],
                    region: vec![],
                    edges: vec![],
                    numbers: vec![],
                    words: vec![],
                    height: None,
                    lines: vec![
                        (arrow, false),
                        (vec![place(0.0, 9.0), place(0.0, -3.0)], false),
                    ],
                    label: Some((place(0.0, 13.0), "N".into())),
                    note: None,
                    is_loose: false,
                    mark: None,
                }
            }
            Self::Length { from, to, at } => {
                let line = Line2::new(*from, *to);
                let (dx, dy) = line.direction_at(0.0);
                let off = line.left_of(*at);
                let shift = |p: &Point2, by: f64| Point2::new(p.x - dy * by, p.y + dx * by);
                let ends = [shift(from, off), shift(to, off)];
                let beyond = off + off.signum() * paper * 2.0;
                let tick = paper * 1.2;
                let mark = |p: Point2| {
                    let (x, y) = ((dx - dy) * tick, (dy + dx) * tick);
                    let end = |by: f64| Point2::new(p.x + x * by, p.y + y * by);
                    (vec![end(-1.0), end(1.0)], false)
                };
                let middle =
                    Point2::new((ends[0].x + ends[1].x) / 2.0, (ends[0].y + ends[1].y) / 2.0);
                Drawn {
                    note: None,
                    fills: vec![],
                    region: vec![],
                    edges: vec![],
                    numbers: vec![],
                    words: vec![],
                    height: None,
                    lines: vec![
                        (vec![*from, shift(from, beyond)], false),
                        (vec![*to, shift(to, beyond)], false),
                        (ends.to_vec(), false),
                        mark(ends[0]),
                        mark(ends[1]),
                    ],
                    label: Some((
                        // Writing is level, so it needs more room beside an upright line.
                        shift(&middle, off.signum() * paper * (3.0 + 4.0 * dy.abs())),
                        format!("{:.0}", line.length()),
                    )),
                    is_loose: false,
                    mark: None,
                }
            }
            _ => return None,
        })
    }

    pub(crate) fn check(&self) -> Result<()> {
        check_points(&self.points())?;
        match self {
            Self::Line { points, bulges, .. } => check_run(points, bulges),
            Self::Region(shape) => shape.check(),
            Self::Cloud {
                outline, number_at, ..
            } => {
                if number_at.is_some_and(|q| !(q.x.is_finite() && q.y.is_finite())) {
                    return Err(Error::InvalidValue("that is no place for a number".into()));
                }
                check_loops(std::slice::from_ref(outline))
            }
            Self::Matchline { points, .. } => check_run(points, &[]),
            Self::Reference {
                at,
                mark: Some(ViewMark { shape, end }),
                ..
            } => {
                let least = match shape {
                    MarkShape::Callout => (at.x - end.x).abs().min((at.y - end.y).abs()),
                    _ => away(*at, *end),
                };
                match least >= MIN_SIZE {
                    true => Ok(()),
                    false => Err(Error::InvalidValue(
                        "a mark for a view needs to be larger than that".into(),
                    )),
                }
            }
            Self::SideAngle { edges, .. } => edges.iter().try_for_each(SideEdge::check),
            Self::SideRadius { edge, .. } => edge.check(),
            Self::SideSpot { edge, share, .. } => {
                edge.check()?;
                match (0.0..=1.0).contains(share) {
                    true => Ok(()),
                    false => Err(Error::InvalidValue("that is not on the edge".into())),
                }
            }
            Self::Keynote { about: Some(_), .. } => Ok(()),
            Self::Keynote { key, .. } => crate::transaction::check_name(key),
            Self::North { turn, .. } if !turn.is_finite() => {
                Err(Error::InvalidValue("that is no direction".into()))
            }
            Self::Text(note) => note.check(),
            Self::Item { turn, .. } | Self::Sign { turn, .. } if !turn.is_finite() => {
                Err(Error::InvalidValue("that is no direction".into()))
            }
            Self::Insulation { from, to, width }
                if !(width.is_finite() && width.abs() >= 5.0) || away(*from, *to) < 5.0 =>
            {
                Err(Error::InvalidValue(
                    "insulation needs a length and a width".into(),
                ))
            }
            Self::Row {
                from, to, spacing, ..
            } => {
                let usable = spacing.is_none_or(|s| s.is_finite() && s >= MIN_SIZE);
                match usable && away(*from, *to) >= MIN_SIZE {
                    true => Ok(()),
                    false => Err(Error::InvalidValue(
                        "a row needs a length, and room for each in it".into(),
                    )),
                }
            }
            Self::Length { from, to, .. } if away(*from, *to) < MIN_SIZE => Err(
                Error::InvalidValue("there is no distance between those".into()),
            ),
            _ => Ok(()),
        }
    }
}

impl Document {
    pub(crate) fn check_drafting(&self, drafting: &Drafting) -> Result<()> {
        match (drafting.view, drafting.side) {
            (Some(view), None) => drop(self.view_kind(view)?),
            (None, Some(Side::Section(section))) => drop(self.section_cut(section)?),
            (None, Some(Side::Facing(_))) => {}
            (None, Some(Side::Sheet(sheet))) => {
                self.sheet(sheet)?;
                if !drafting.kind.suits_sheets() {
                    return Err(Error::InvalidValue(
                        "only text, lines, regions, symbols and revision clouds go on a sheet"
                            .into(),
                    ));
                }
            }
            _ => return Err(Error::InvalidValue("that is on no view".into())),
        }
        let flat = matches!(
            drafting.kind,
            Draft::Line { .. }
                | Draft::Region(_)
                | Draft::Text(_)
                | Draft::Length { .. }
                | Draft::Keynote { .. }
                | Draft::Cloud { .. }
                | Draft::Item { .. }
                | Draft::Sign { .. }
                | Draft::ScaleBar { .. }
                | Draft::Row { .. }
                | Draft::Insulation { .. }
                | Draft::Symbol(_)
                | Draft::Dimension { .. }
                | Draft::Tag { .. }
                | Draft::Height { .. }
                | Draft::SideAngle { .. }
                | Draft::SideRadius { .. }
                | Draft::SideSpot { .. }
                | Draft::Reference { .. }
        );
        let is_upright = matches!(
            drafting.kind,
            Draft::Dimension { .. }
                | Draft::Tag { .. }
                | Draft::Height { .. }
                | Draft::SideAngle { .. }
                | Draft::SideRadius { .. }
                | Draft::SideSpot { .. }
        );
        if drafting.side.is_none() && is_upright {
            return Err(Error::InvalidValue(
                "that can only go on an elevation or a section".into(),
            ));
        }
        if drafting.side.is_some() && !flat {
            return Err(Error::InvalidValue("that can only go on a plan".into()));
        }
        if let Draft::Symbol(symbol) = &drafting.kind {
            if !matches!(drafting.side, Some(Side::Section(id)) if self.is_legend(id)) {
                let why = "legend components only go on legends";
                return Err(Error::InvalidValue(why.into()));
            }
            self.check_symbol(symbol)?;
        }
        for id in drafting.kind.needs() {
            self.instance(id)?;
        }
        if let Some(kind) = drafting.kind.item()
            && self.category(kind)? != drafting.kind.category()
        {
            let what = match drafting.kind {
                Draft::Sign { .. } => "type of symbol",
                _ => "type of detail item",
            };
            return Err(wrong_kind(kind, what));
        }
        if let Draft::Reference { to: Some(to), .. } = &drafting.kind
            && let Some(id) = to.element()
        {
            self.record(id)?;
        }
        if let Draft::Region(shape) = &drafting.kind {
            self.check_region_lines(shape)?;
        }
        if let Draft::SideSpot { edge, says, .. } = &drafting.kind {
            let is_upright = edge.way.abs() > std::f64::consts::FRAC_PI_2 - 1e-6;
            let why = match says {
                SpotSays::Slope | SpotSays::Triangle if is_upright => {
                    Some("an upright edge has no slope to speak of")
                }
                SpotSays::Coordinates | SpotSays::Survey if self.is_datum(edge.element) => {
                    Some("that goes on for ever, so it is not at one place")
                }
                _ => None,
            };
            if let Some(why) = why {
                return Err(Error::InvalidValue(why.into()));
            }
        }
        if let Draft::Way { of, .. } = &drafting.kind
            && !self.has_way(*of)
        {
            return Err(wrong_kind(*of, "floor, beam system or stair"));
        }
        if let Draft::Tag {
            turn, line, also, ..
        } = &drafting.kind
        {
            turn.check()?;
            line.check()?;
            for host in also {
                host.line.check()?;
                self.instance(host.of)?;
            }
        }
        drafting.kind.check()
    }

    /// What something looks like if that depends on nothing in the model.
    /// `paper` is how many millimetres each one on paper stands for.
    pub fn drawn_plainly(&self, draft: &Draft, paper: f64) -> Option<Drawn> {
        match *draft {
            Draft::North {
                at, is_true: true, ..
            } => {
                let turn = -self.survey().turn.to_radians();
                let is_true = false;
                Draft::North { at, turn, is_true }.plainly(paper)
            }
            Draft::Reference {
                at,
                to,
                mark: Some(mark),
            } => {
                let says = to.map_or("?".into(), |to| {
                    let name = self.called(to);
                    let place = self.place_on_sheet(to);
                    place.map_or(name.into(), |place| format!("{name}, {place}"))
                });
                Some(mark.drawn(at, says, paper))
            }
            Draft::Reference { at, to, .. } => {
                let says = to.map_or("?".into(), |to| {
                    let place = self.place_on_sheet(to);
                    place.unwrap_or_else(|| self.called(to).into())
                });
                let says = format!("See {says}");
                let half = says.chars().count() as f64 * paper * 0.9 + paper * 1.5;
                let corner = |x: f64, y: f64| Point2::new(at.x + half * x, at.y + paper * 2.5 * y);
                let frame = [
                    (-1.0, -1.0),
                    (1.0, -1.0),
                    (1.0, 1.0),
                    (-1.0, 1.0),
                    (-1.0, -1.0),
                ];
                Some(Drawn {
                    lines: vec![(frame.map(|(x, y)| corner(x, y)).to_vec(), false)],
                    label: Some((at, says)),
                    ..Drawn::default()
                })
            }
            Draft::Region(ref shape) => {
                Some(self.region_drawn(shape, RegionStyle::default(), None, paper))
            }
            Draft::Item { .. } | Draft::Sign { .. } => self.item_as_placed(draft, paper, None),
            Draft::ScaleBar { at } => Some(crate::symbols::scale_bar(at, paper)),
            Draft::Symbol(ref symbol) => self.symbol_drawn(symbol, paper),
            Draft::Row {
                kind,
                from,
                to,
                spacing,
            } => {
                let line = Line2::new(from, to);
                let (dx, dy) = line.direction_at(0.0);
                let step = match spacing {
                    Some(step) => step,
                    None => self.item_width(kind)?.max(MIN_SIZE),
                };
                // The first starts where the line does, not half way over it.
                let half = if spacing.is_none() { step / 2.0 } else { 0.0 };
                let count = ((line.length() - half * 2.0) / step + 1e-6)
                    .floor()
                    .max(0.0);
                let each = (0..=(count as u32).min(5000))
                    .map(|i| (line.at(half + step * f64::from(i)), dy.atan2(dx), false));
                self.item_drawn(kind, None, &each.collect::<Vec<_>>(), (1.0, paper))
            }
            Draft::Keynote {
                at,
                to,
                about: about @ Some(crate::KeynoteOf::Description { material, .. }),
                ..
            } => {
                let key = self.described(material).unwrap_or("?").to_string();
                Draft::Keynote { at, to, key, about }.plainly(paper)
            }
            Draft::Keynote {
                at,
                to,
                about: Some(about),
                ..
            } => {
                let key = self.key_about(about);
                let key = if key.is_empty() { "?".into() } else { key };
                let about = None;
                Draft::Keynote { at, to, key, about }.plainly(paper)
            }
            _ => draft.plainly(paper),
        }
    }

    /// How high the top of the highest floor is at a point, up to somewhat
    /// above a level, or of the ground where there is no floor.
    fn surface_at(&self, level: ElementId, at: Point2, model: &BuildingModel) -> Option<f64> {
        let most = self.elevation(level).ok()? + 1200.0;
        let floors = model.slabs().values();
        let floors = floors.filter(|s| s.category == Category::Floors && s.covers(at));
        let tops = floors.filter_map(|s| Some(s.underside(at)? + s.thickness));
        let tops = tops.filter(|z| *z <= most);
        let top = tops.fold(f64::MIN, f64::max);
        if top > f64::MIN {
            return Some(top);
        }
        let here = |id: &ElementId| model.includes(self, *id);
        let ground = self.ground_under(at).filter(here)?;
        self.ground_at(ground, at).filter(|z| *z <= most)
    }

    /// How far up what slopes at a point goes for each unit across and up the
    /// plan: the highest such ramp, roof or floor seen from somewhat above a
    /// level, or the ground where there is none. Nothing if what is there is
    /// level, and `None` if nothing is there.
    fn slope_at(&self, level: ElementId, at: Point2, model: &BuildingModel) -> Option<(f64, f64)> {
        let most = self.elevation(level).ok()? + 1200.0;
        let is_level = |(x, y): &(f64, f64)| x.hypot(*y) < 1e-4;
        let over = model.slabs().values().filter_map(|s| {
            let is_one = match s.category {
                Category::Floors => true,
                // It can go up a long way from where it starts.
                Category::Roofs => s.bottom <= most,
                _ => false,
            };
            let top = s.underside(at).filter(|_| is_one)? + s.thickness;
            if s.category == Category::Floors && top > most {
                return None;
            }
            let face = s.faces.iter().find(|f| f.covers(at));
            let rise = face.map_or((0.0, 0.0), |f| {
                let here = f.height_at(at);
                let to = |x, y| f.height_at(Point2::new(at.x + x, at.y + y)) - here;
                (to(1.0, 0.0), to(0.0, 1.0))
            });
            Some((top, rise))
        });
        let mut over: Vec<_> = over.collect();
        // The sloping tops of ramps.
        let ramps = model.components().values();
        let ramps = ramps.filter(|c| c.category == Category::Ramps && model.includes(self, c.id));
        let parts = ramps.flat_map(|c| &c.prisms);
        let parts = parts.filter(|p| p.tilt != (0.0, 0.0) && crate::slab::contains(&p.outline, at));
        let tops = parts.map(|p| (p.high + p.rise_at(at), p.tilt));
        over.extend(tops.filter(|(top, _)| *top <= most));
        // And the line of the nosings of stairs.
        let stairs = model.components().values();
        let stairs =
            stairs.filter(|c| c.category == Category::Stairs && model.includes(self, c.id));
        let pitches = stairs.filter_map(|c| self.stair_pitch_at(c.id, at));
        over.extend(pitches.filter(|(top, _)| *top <= most));
        let highest = |among: &mut dyn Iterator<Item = &(f64, (f64, f64))>| {
            among.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, r)| *r)
        };
        let sloping = highest(&mut over.iter().filter(|(_, r)| !is_level(r)));
        if let Some(rise) = sloping.or(highest(&mut over.iter())) {
            return Some(rise);
        }
        let shown = |id: &ElementId| model.includes(self, *id);
        let ground = self.ground_under(at).filter(shown)?;
        let here = self.ground_at(ground, at).filter(|z| *z <= most)?;
        // Back from the other side at the edge of the ground.
        let along = |x: f64, y: f64| {
            let to = |by: f64| {
                let z = self.ground_at(ground, Point2::new(at.x + x * by, at.y + y * by))?;
                Some((z - here) / by)
            };
            to(1.0).or_else(|| to(-1.0))
        };
        Some((along(1.0, 0.0)?, along(0.0, 1.0)?))
    }

    /// How long something says that it is, and what that has in front.
    pub(crate) fn length_said(&self, draft: &Draft) -> Option<(&'static str, f64)> {
        match draft {
            Draft::Length { from, to, .. } => Some(("", away(*from, *to))),
            Draft::Radius { wall, says, .. } => {
                let line = self.wall_geometry(*wall).ok()?.location_line;
                line.circle()?;
                Some(crate::SeenCurve::from(line).length(*says))
            }
            _ => None,
        }
    }

    /// What something drawn on a view looks like now. `None` if what it is
    /// about has changed so that it means nothing.
    pub fn drawn(
        &self,
        view: ElementId,
        draft: &Draft,
        model: Option<&BuildingModel>,
    ) -> Option<Drawn> {
        let paper = f64::from(self.view_scale(view).unwrap_or(100));
        if let Some(drawn) = self.drawn_plainly(draft, paper) {
            return Some(drawn);
        }
        Some(match draft {
            Draft::Angle { references, at } => {
                let [a, b] = references.map(|r| self.reference_line(r, model));
                let (a, b) = (a?, b?);
                crate::angle_between([a, b], *at, paper)?
            }
            Draft::Steps {
                stair,
                aside,
                risers,
                first,
            } => {
                let numbers =
                    self.step_numbers(*stair, (*aside, *risers, *first), self.steps_shown(view)?);
                if numbers.is_empty() {
                    return None;
                }
                Drawn {
                    numbers,
                    ..Drawn::default()
                }
            }
            Draft::Way { of, at } => self.way_drawn(view, *of, *at, paper)?,
            Draft::Radius { wall, at, says } => {
                let line = self.wall_geometry(*wall).ok()?.location_line;
                line.circle()?;
                crate::SeenCurve::from(line).measured(*at, *says, paper)
            }
            Draft::Spot {
                at,
                says: SpotSays::Slope,
            } => {
                let level = self.view_kind(view).ok()?.level();
                let over = Point2::new(at.x, at.y + paper * 4.0);
                let Some((x, y)) = self.slope_at(level, *at, model?) else {
                    return Some(Drawn {
                        label: Some((over, "?".into())),
                        ..Drawn::default()
                    });
                };
                let rise = x.hypot(y);
                if rise < 1e-4 {
                    return Some(Drawn {
                        label: Some((over, "Level".into())),
                        ..Drawn::default()
                    });
                }
                // An arrow down the slope, with the writing to one side.
                let (x, y) = (-x / rise, -y / rise);
                let place = |along: f64, aside: f64| {
                    let (along, aside) = (along * paper, aside * paper);
                    Point2::new(at.x + x * along - y * aside, at.y + y * along + x * aside)
                };
                let side = if x < -1e-9 { -1.0 } else { 1.0 };
                let text = steepness(rise);
                // Clear of it however long that is, when it is beside it.
                let wide = text.chars().count() as f64 * 0.75;
                let clear = 2.5 + wide * y.abs();
                Drawn {
                    lines: vec![
                        (vec![place(-6.0, 0.0), place(6.0, 0.0)], false),
                        (
                            vec![place(3.5, 1.0), place(6.0, 0.0), place(3.5, -1.0)],
                            false,
                        ),
                    ],
                    label: Some((place(0.0, side * clear), text)),
                    ..Drawn::default()
                }
            }
            Draft::Spot { at, says } => {
                let level = self.view_kind(view).ok()?.level();
                let text = match says {
                    SpotSays::Coordinates => placed_at(*at),
                    SpotSays::Survey => placed_at(self.survey().of(*at)),
                    _ => match self.surface_at(level, *at, model?) {
                        None => "?".into(),
                        Some(z) if *says == SpotSays::SurveyHeight => {
                            in_survey(self.survey().height(z))
                        }
                        Some(z) => said(z),
                    },
                };
                let arm = paper * 1.5;
                let line = |dx: f64, dy: f64| {
                    let end = |by: f64| Point2::new(at.x + dx * by, at.y + dy * by);
                    (vec![end(-arm), end(arm)], false)
                };
                Drawn {
                    note: None,
                    fills: vec![],
                    region: vec![],
                    edges: vec![],
                    numbers: vec![],
                    words: vec![],
                    height: None,
                    lines: vec![line(1.0, 0.0), line(0.0, 1.0)],
                    label: Some((Point2::new(at.x, at.y + paper * 4.0), text)),
                    is_loose: false,
                    mark: None,
                }
            }
            // Those that need nothing from the model are drawn already.
            _ => return None,
        })
    }
}

impl Document {
    /// Everything drawn on an upright view, with points across and up, as
    /// it looks where each millimetre on paper is so many.
    pub fn drawn_on(&self, side: Side, paper: f64) -> Vec<(ElementId, Category, Drawn)> {
        let numbers = match side {
            Side::Facing(facing) => self.keynote_numbers(crate::Placed::Elevation(facing)),
            Side::Section(id) => self.keynote_numbers(crate::Placed::Section(id)),
            _ => Default::default(),
        };
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Drafting(d) if d.side == Some(side) => Some((
                id,
                d.kind.category(),
                match &d.kind {
                    // It needs to know how high that is now.
                    Draft::Height { of: Some(_), .. }
                    | Draft::SideAngle { .. }
                    | Draft::SideRadius { .. }
                    | Draft::SideSpot { .. } => return None,
                    Draft::Region(shape) => {
                        let style = self.region_style(i.type_id).ok()?;
                        self.region_drawn(shape, style, i.line_style, paper)
                    }
                    Draft::Text(note) => Drawn {
                        note: Some(Box::new(self.note_shape(note, i.type_id))),
                        ..Drawn::default()
                    },
                    cloud @ Draft::Cloud { .. } => {
                        let on = match side {
                            Side::Facing(facing) => self.sheet_of(crate::Placed::Elevation(facing)),
                            Side::Section(id) => self.sheet_of(crate::Placed::Section(id)),
                            Side::Sheet(id) => Some(id),
                            Side::Model(_) => None,
                        };
                        self.cloud_drawn(cloud, paper, on)?
                    }
                    kind @ (Draft::Item { .. } | Draft::Sign { .. }) => {
                        self.item_as_placed(kind, paper, Some(id))?
                    }
                    kind => {
                        let kind = crate::keynotes::numbered(self, kind, &numbers)
                            .map_or(std::borrow::Cow::Borrowed(kind), std::borrow::Cow::Owned);
                        let drawn = self.drawn_plainly(&kind, paper)?;
                        self.styled(&kind, i.type_id, drawn)
                    }
                },
            )),
            _ => None,
        });
        let mut all: Vec<_> = all.collect();
        // Under whatever else is drawn.
        all.sort_by_key(|(_, category, _)| *category != Category::FilledRegions);
        all
    }
}

/// The lines that something drawn on one view is made of, if any.
fn lines_of(kind: &Draft) -> Vec<Line2> {
    match kind {
        Draft::Line { points, bulges, .. } => run(points, bulges),
        Draft::Region(shape) => shape.edges().into_iter().flatten().map(|e| e.0).collect(),
        _ => vec![],
    }
}

impl Document {
    /// What was drawn on a view, if an element is that.
    pub fn draft(&self, id: ElementId) -> Option<&Draft> {
        self.drafting(id).map(|d| &d.kind)
    }

    /// What a view that something refers to is called.
    fn called(&self, view: crate::Placed) -> &str {
        match view {
            crate::Placed::Elevation(facing) => facing.name(),
            view => {
                let name = view.element().and_then(|id| self.name(id).ok());
                name.unwrap_or("?")
            }
        }
    }

    /// The part of the same plan that is nearest to a point, other than the
    /// one it is seen in.
    pub fn next_part(&self, view: ElementId, at: Point2) -> Option<ElementId> {
        let parts = self.view_parts(self.whole_view(view)).into_iter();
        let away = |id: &ElementId| {
            let [low, high] = self.stored_crop(*id)?;
            let x = (low.x - at.x).max(at.x - high.x).max(0.0);
            let y = (low.y - at.y).max(at.y - high.y).max(0.0);
            Some(x.hypot(y))
        };
        let parts = parts.filter(|id| *id != view);
        let parts = parts.filter_map(|id| Some((away(&id)?, id)));
        parts.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
    }

    fn drafting(&self, id: ElementId) -> Option<&Drafting> {
        match &self.instance(id).ok()?.shape {
            Shape::Drafting(drafting) => Some(drafting),
            _ => None,
        }
    }

    /// The parts of a detail line.
    pub fn detail_line(&self, id: ElementId) -> Result<Vec<Line2>> {
        match self.drafting(id) {
            Some(d) if matches!(d.kind, Draft::Line { .. }) => Ok(lines_of(&d.kind)),
            _ => Err(wrong_kind(id, "detail line")),
        }
    }

    /// The lines of a detail line, a matchline or a revision cloud, the last of
    /// which go back to where they start.
    pub fn drawn_run(&self, id: ElementId) -> Result<Vec<Line2>> {
        match self.draft(id) {
            Some(Draft::Matchline { points, .. }) => Ok(run(points, &[])),
            Some(Draft::Cloud { outline, .. }) => {
                let mut points = outline.clone();
                points.extend(outline.first());
                Ok(run(&points, &[]))
            }
            _ => self.detail_line(id),
        }
    }

    /// The plan that a region or a detail line is on, unless it is on an
    /// upright view.
    pub fn drafted_plan(&self, id: ElementId) -> Option<ElementId> {
        self.drafting(id)?.view
    }

    /// The elevation, section or sheet that it is on, if it is not on a plan.
    pub fn drafted_side(&self, id: ElementId) -> Option<Side> {
        self.drafting(id)?.side
    }

    /// Places that something drawn on one view goes through, on that view.
    pub fn drafted_points(&self, id: ElementId) -> Vec<Point2> {
        self.drafting(id).map_or(vec![], |d| d.kind.points())
    }

    /// The detail lines of a plan and the edges of its regions, with what each
    /// is part of.
    pub fn detail_lines_on(&self, view: ElementId) -> Vec<(ElementId, Line2)> {
        let view = self.whole_view(view);
        self.drafted_lines(|d| d.view == Some(view))
    }

    /// The same of an elevation or a section.
    pub fn detail_lines_at(&self, side: Side) -> Vec<(ElementId, Line2)> {
        self.drafted_lines(|d| d.side == Some(side))
    }

    fn drafted_lines(&self, wanted: impl Fn(&Drafting) -> bool) -> Vec<(ElementId, Line2)> {
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Drafting(drafting) if wanted(drafting) => Some((id, drafting)),
            _ => None,
        });
        all.flat_map(|(id, d)| lines_of(&d.kind).into_iter().map(move |l| (id, l)))
            .collect()
    }
}

impl Transaction<'_> {
    pub(crate) fn edit_draft(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Draft),
    ) -> Result<()> {
        self.check_unpinned([&id])?;
        let mut instance = self.instance(id)?.clone();
        if let Shape::Drafting(drafting) = &mut instance.shape {
            edit(&mut drafting.kind);
            self.check_drafting(drafting)?;
        }
        self.write(id, Some(crate::model::Record::Instance(instance)));
        Ok(())
    }

    /// Shows a matchline on every plan, or only on the one it was drawn on.
    pub fn set_matchline(&mut self, id: ElementId, on_all: bool) -> Result<()> {
        if !matches!(self.draft(id), Some(Draft::Matchline { .. })) {
            return Err(wrong_kind(id, "matchline"));
        }
        self.edit_draft(id, |d| {
            if let Draft::Matchline { everywhere, .. } = d {
                *everywhere = on_all;
            }
        })
    }

    /// Says which view a reference is to.
    pub fn set_reference(&mut self, id: ElementId, view: Option<crate::Placed>) -> Result<()> {
        if !matches!(self.draft(id), Some(Draft::Reference { .. })) {
            return Err(wrong_kind(id, "view reference"));
        }
        self.edit_draft(id, |d| {
            if let Draft::Reference { to, .. } = d {
                *to = view;
            }
        })
    }

    /// Has one that marks what its view is of start and end elsewhere.
    pub fn move_mark(&mut self, id: ElementId, start: Point2, end: Point2) -> Result<()> {
        if !matches!(self.draft(id), Some(Draft::Reference { mark: Some(_), .. })) {
            return Err(wrong_kind(id, "mark for a view"));
        }
        self.edit_draft(id, |d| {
            if let Draft::Reference {
                at,
                mark: Some(mark),
                ..
            } = d
            {
                (*at, mark.end) = (start, end);
            }
        })
    }

    /// Draws something on one view.
    pub fn create_draft(&mut self, view: ElementId, kind: Draft) -> Result<ElementId> {
        let category = kind.category();
        let drafting = Drafting {
            view: Some(self.whole_view(view)),
            side: None,
            kind,
        };
        self.add_drafting(category, drafting)
    }

    fn add_drafting(&mut self, category: Category, mut drafting: Drafting) -> Result<ElementId> {
        self.check_drafting(&drafting)?;
        if let Draft::Cloud { revision, .. } = &mut drafting.kind {
            self.check_open(*revision)?;
            *revision = revision.or(self.open_revision());
        }
        let alike = match drafting.kind {
            Draft::Tag { target, .. } => self.tag_type_for(target),
            _ if category == Category::Dimensions => self.next_dimension_type(),
            _ => None,
        };
        match drafting.kind.item().or(alike) {
            Some(kind) => Ok(self.add_new(kind, Shape::Drafting(drafting), Values::new())),
            None => self.add_to(category, Shape::Drafting(drafting)),
        }
    }

    /// Has what measures a curve say something else about it.
    pub fn set_curve_says(&mut self, id: ElementId, to: CurveSays) -> Result<()> {
        if !matches!(
            self.draft(id),
            Some(Draft::Radius { .. } | Draft::SideRadius { .. })
        ) {
            return Err(wrong_kind(id, "radius"));
        }
        self.edit_draft(id, |d| {
            if let Draft::Radius { says, .. } | Draft::SideRadius { says, .. } = d {
                *says = to;
            }
        })
    }

    /// Has an arrow keep to true north, or else point as it was drawn.
    pub fn set_north_true(&mut self, id: ElementId, to: bool) -> Result<()> {
        if !matches!(self.draft(id), Some(Draft::North { .. })) {
            return Err(wrong_kind(id, "north arrow"));
        }
        self.edit_draft(id, |d| {
            if let Draft::North { is_true, .. } = d {
                *is_true = to;
            }
        })
    }

    /// Has what is written about a place say something else about it.
    pub fn set_spot_says(&mut self, id: ElementId, to: SpotSays) -> Result<()> {
        if !matches!(
            self.draft(id),
            Some(Draft::Spot { .. } | Draft::SideSpot { .. })
        ) {
            return Err(wrong_kind(id, "spot height"));
        }
        if to == SpotSays::Triangle && matches!(self.draft(id), Some(Draft::Spot { .. })) {
            let why = "triangles for slopes only go on elevations and sections";
            return Err(Error::InvalidValue(why.into()));
        }
        self.edit_draft(id, |d| {
            if let Draft::Spot { says, .. } | Draft::SideSpot { says, .. } = d {
                *says = to;
            }
        })
    }

    /// Draws something on an elevation or a section.
    pub fn create_draft_on(&mut self, side: Side, kind: Draft) -> Result<ElementId> {
        let category = kind.category();
        let drafting = Drafting {
            view: None,
            side: Some(side),
            kind,
        };
        self.add_drafting(category, drafting)
    }
}

/// Roughly how long words are in plain writing, for writing one high from one
/// line to the next. Nothing here knows the letters that they are drawn with.
pub(crate) fn long(words: &str) -> f64 {
    let one = |c: char| match c {
        'i' | 'j' | 'l' | 'I' | ' ' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' => 0.26,
        'f' | 'r' | 't' | '(' | ')' | '-' | '/' => 0.32,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.85,
        c if c.is_uppercase() => 0.7,
        _ => 0.54,
    };
    words.chars().map(one).sum()
}
