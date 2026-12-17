//! Draws angles, radii, spot heights, detail lines and hatched regions.

use paramaxis_core::{
    BuildingModel, Category, CurveSays, Document, Draft, Drawn, ElementId, Error, HEIGHT_OVER,
    KeynoteOf, Line2, MarkShape, NearEdge, Placed, Plane, Point2, Reference, Result, Side,
    SideReference, SpotSays, Symbol, SymbolView, Transaction, ViewMark, angle_between,
    profile_lines,
};

use crate::annotate::straight_under;
use crate::pen::{Pen, run_of};
use crate::pick::lines_on;
use crate::plan::{PlanWall, pick_wall};
use crate::shapes::{Shape, tangent_at};
use crate::snap::{Snap, SnapOverride};
use crate::stair_tool::find_snap_with;
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftKind {
    Angle,
    Radius,
    Diameter,
    ArcLength,
    Spot,
    /// Where a place on a plan is.
    Coordinates,
    /// How steep it is there.
    Slope,
    Line,
    Region,
    /// A region that hides what is under it.
    Mask,
    /// Between any two points.
    Measure,
    Keynote,
    /// Says what something is made of.
    Material,
    /// Numbers up a stair.
    Steps,
    /// Which way something spans or goes.
    Way,
    Cloud,
    Matchline,
    /// To another view.
    Reference,
    North,
    /// A roof shaped from the side.
    Roof,
    /// The only part of a plan to show.
    Crop,
    /// The only part of a view to show, with any number of straight sides.
    CropShape,
    /// A part of a plan to show larger, in a view of its own.
    Callout,
    /// A named rectangle that plans can be cropped to.
    ScopeBox,
    /// One detail item, such as a brick.
    Item,
    /// A row of them.
    Row,
    Insulation,
    /// A type, on a legend.
    Symbol,
    /// One of a family of symbols, as large on paper at any scale.
    Sign,
    ScaleBar,
}

impl DraftKind {
    /// Whether it can be drawn in a line style.
    pub fn has_style(self) -> bool {
        matches!(self, Self::Line | Self::Region)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Angle => "Angle",
            Self::Radius => "Radius",
            Self::Diameter => "Diameter",
            Self::ArcLength => "Arc length",
            Self::Spot => "Spot height",
            Self::Coordinates => "Spot coordinates",
            Self::Slope => "Spot slope",
            Self::Line => "Detail line",
            Self::Region => "Hatched region",
            Self::Mask => "Masking region",
            Self::Measure => "Measure",
            Self::Keynote => "Keynote",
            Self::Material => "Material tag",
            Self::Steps => "Tread numbers",
            Self::Way => "Span or way up",
            Self::Cloud => "Revision cloud",
            Self::Matchline => "Matchline",
            Self::Reference => "View reference",
            Self::North => "North arrow",
            Self::Roof => "Extruded roof",
            Self::Crop => "Crop view",
            Self::ScopeBox => "Scope box",
            Self::CropShape => "Crop to a shape",
            Self::Callout => "Callout",
            Self::Item => "Detail item",
            Self::Row => "Row of items",
            Self::Insulation => "Insulation",
            Self::Symbol => "Legend component",
            Self::Sign => "Symbol",
            Self::ScaleBar => "Scale bar",
        }
    }

    /// What it says about a curve, if it measures one.
    fn curve(self) -> Option<CurveSays> {
        match self {
            Self::Radius => Some(CurveSays::Radius),
            Self::Diameter => Some(CurveSays::Diameter),
            Self::ArcLength => Some(CurveSays::Length),
            _ => None,
        }
    }

    /// What it says about a place on a plan, if it is for that.
    fn spot(self) -> Option<SpotSays> {
        match self {
            Self::Spot => Some(SpotSays::Height),
            Self::Coordinates => Some(SpotSays::Coordinates),
            Self::Slope => Some(SpotSays::Slope),
            _ => None,
        }
    }

    /// Whether it picks out part of a view with two corners.
    pub fn is_box(self) -> bool {
        matches!(self, Self::Crop | Self::Callout | Self::ScopeBox)
    }

    /// Whether it can go on a sheet itself.
    pub fn is_for_sheets(self) -> bool {
        matches!(
            self,
            Self::Line | Self::Region | Self::Mask | Self::Cloud | Self::Sign
        )
    }

    /// Whether it can go on elevations and sections too.
    pub fn is_flat(self) -> bool {
        matches!(
            self,
            Self::Line
                | Self::Region
                | Self::Mask
                | Self::Measure
                | Self::Keynote
                | Self::Material
                | Self::Cloud
                | Self::Spot
                | Self::Roof
                | Self::Item
                | Self::Row
                | Self::Insulation
                | Self::Symbol
                | Self::Sign
                | Self::ScaleBar
                | Self::Callout
                | Self::CropShape
                | Self::Reference
        ) || self.picks_edges()
    }

    /// Whether it is about edges on elevations and sections.
    pub fn picks_edges(self) -> bool {
        self == Self::Angle || self.curve().is_some() || self.spot().is_some()
    }
}

/// Where the key of a keynote is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeynoteFrom {
    /// It is typed, or chosen.
    #[default]
    User,
    /// The type of what it points to has it.
    Element,
    /// What that is made of has it.
    Material,
}

/// Gives a region the type it is to have, if it is not the usual one.
fn retype(
    t: &mut Transaction<'_>,
    made: ElementId,
    kind: DraftKind,
    region: Option<ElementId>,
) -> Result<ElementId> {
    match (kind, region) {
        (DraftKind::Region | DraftKind::Mask, Some(to)) if t.region_style(to).is_ok() => {
            t.change_type(made, to)?;
        }
        (DraftKind::Mask, _) => {
            let mask = t.masking_type()?;
            t.change_type(made, mask)?;
        }
        _ => {}
    }
    Ok(made)
}

/// A view of part of an elevation or section, named after it.
fn side_callout(doc: &mut Document, side: Side, corners: [Point2; 2]) -> Result<ElementId> {
    let of = match doc.whole_side(side) {
        Side::Section(id) => doc.name(id)?.to_string(),
        Side::Facing(facing) => facing.name().into(),
        _ => String::new(),
    };
    let sections = doc.sections();
    let taken = |n: &String| sections.iter().any(|id| doc.name(*id) == Ok(n));
    let mut names = (1..).map(|n| format!("{of} - Callout {n}"));
    let name = names.find(|n| !taken(n));
    let name = name.expect("there is always another number");
    doc.transact("Callout", |t| t.create_side_callout(side, &name, corners))
}

fn seen_from(doc: &Document, side: Side) -> Result<Plane> {
    Ok(match side {
        Side::Facing(facing) => Plane::facing(facing),
        Side::Section(id) => Plane::section(doc.section_cut(id)?.0),
        Side::Model(_) => {
            return Err(Error::InvalidValue(
                "nothing can be drawn on a 3D view".into(),
            ));
        }
        Side::Sheet(_) => return Err(Error::InvalidValue("that cannot go on a sheet".into())),
    })
}

/// Whether a view is only to draw on.
fn is_blank(doc: &Document, side: Side) -> bool {
    matches!(side, Side::Section(id) if doc.is_drafting_view(id))
}

/// The reference planes and grids that face an upright view squarely.
pub fn planes_facing(doc: &Document, side: Side) -> Result<Vec<(ElementId, Line2)>> {
    if is_blank(doc, side) {
        return Ok(vec![]);
    }
    let plane = seen_from(doc, side)?;
    let (x, y) = plane.forward();
    let mut all = doc.reference_planes();
    all.extend(doc.straight_grids());
    all.retain(|(_, line)| {
        let (dx, dy) = line.direction_at(0.0);
        !line.is_arc() && (dx * x + dy * y).abs() < 1e-6
    });
    Ok(all)
}

/// Makes a roof from its shape on an upright view. It covers all the walls that
/// are behind that shape, or those beyond a reference plane to `start` at.
fn extruded_roof(
    doc: &mut Document,
    side: Side,
    points: &[Point2],
    curved: bool,
    start: Option<ElementId>,
) -> Result<ElementId> {
    let plane = seen_from(doc, side)?;
    let range = |of: fn(&Point2) -> f64| {
        let all = points.iter().map(of);
        all.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    let ((left, right), (low, _)) = (range(|p| p.x), range(|p| p.y));
    let model = BuildingModel::new(doc);
    let under = model.walls().values().filter_map(|w| {
        let outline = w.outline();
        let across = || outline.iter().map(|p| plane.across(*p));
        let seen = across().any(|x| x >= left) && across().any(|x| x <= right);
        // Not those of a storey further down.
        let high = w.highest() > low - 1500.0;
        (seen && high).then_some(outline)
    });
    let depths = under.flatten().map(|p| plane.beyond(p));
    let depths = depths.fold(None, |range: Option<(f64, f64)>, d| {
        let (a, b) = range.unwrap_or((d, d));
        Some((a.min(d), b.max(d)))
    });
    let (mut near, mut far) = depths.unwrap_or((0.0, 5000.0));
    if let Some(start) = start {
        let (_, line) = *planes_facing(doc, side)?
            .iter()
            .find(|(id, _)| *id == start)
            .ok_or_else(|| Error::InvalidValue("that plane does not face this view".into()))?;
        near = plane.beyond(line.start);
        if far < near + 1.0 {
            far = near + 5000.0;
        }
    }
    let levels = doc.levels().into_iter();
    let levels = levels.filter_map(|id| Some((id, doc.elevation(id).ok()?)));
    let mut levels: Vec<_> = levels.collect();
    levels.sort_by(|a, b| a.1.total_cmp(&b.1));
    let below = levels.iter().rev().find(|(_, z)| *z <= low + 1.0);
    let &(level, height) = below
        .or(levels.first())
        .ok_or_else(|| Error::InvalidValue("a roof needs a level".into()))?;
    let points: Vec<_> = points
        .iter()
        .map(|p| Point2::new(p.x, p.y - height))
        .collect();
    let across = Line2::new(plane.point(0.0, near), plane.point(1000.0, near));
    let kind = doc.types_in(Category::Roofs)[0];
    doc.transact("Extruded Roof", |t| {
        t.create_extruded_roof(kind, level, across, &points, far - near, curved)
    })
}

/// The pointer where nothing holds it straight.
pub(crate) fn pointer_at(at: Point2, reach: f64) -> Pointer {
    Pointer {
        at,
        reach,
        orthogonal: false,
    }
}

fn started_elsewhere() -> Error {
    Error::InvalidValue("this was started on another view".into())
}

#[derive(Debug)]
pub struct DraftTool {
    pub kind: DraftKind,
    /// Of detail lines.
    pub dashed: bool,
    pub pen: Pen,
    /// The line style of those, which has its own say on dashes.
    pub style: Option<ElementId>,
    /// Whether roofs curve through every second point.
    pub curved: bool,
    /// A plane for roofs to start at, rather than the nearest wall.
    pub start: Option<ElementId>,
    /// The type of detail item to draw, and which way up.
    pub item: Option<ElementId>,
    /// The type to show on a legend, which way and how much of it.
    pub symbol: Option<(ElementId, SymbolView, f64)>,
    /// The type of region to draw, if not the usual one.
    pub region: Option<ElementId>,
    /// What references to views are drawn as, if not only written.
    pub mark: Option<MarkShape>,
    /// The view that they are to. The next part of a plan, if not given.
    pub refers_to: Option<Placed>,
    turn: f64,
    references: Vec<(Reference, Line2)>,
    /// What a click on an upright view would give the height of, and that.
    pub height: Option<(SideReference, f64)>,
    of: Option<SideReference>,
    /// Whether it has cropped an upright view, and so is done.
    pub is_cropped: bool,
    /// The edge that a click on an upright view would be about, and those that
    /// have been picked.
    near: Option<NearEdge>,
    edges: Vec<NearEdge>,
    wall: Option<ElementId>,
    points: Vec<Point2>,
    snap: Option<Snap>,
    override_next: Option<SnapOverride>,
    preview: Option<Box<Drawn>>,
    under: Option<Line2>,
    /// The upright view it was started on, if not a plan.
    side: Option<Side>,
    /// How many times smaller than life that is drawn.
    paper: f64,
    /// Whether the project knows where it is in the world.
    surveyed: bool,
    /// The upright view that the pointer is over, if not a plan.
    over: Option<Side>,
    /// Numbers for the stair under the pointer.
    steps: Option<Box<Draft>>,
    /// What is under the pointer that goes some way.
    way: Option<ElementId>,
    /// The key being typed for a keynote.
    typed: String,
    /// The key that each is to have, rather than typing it.
    pub key: Option<String>,
    pub from: KeynoteFrom,
    /// What the keynote being drawn is about, if that has its key.
    pub about: Option<KeynoteOf>,
}

impl DraftTool {
    pub fn new(kind: DraftKind) -> Self {
        Self {
            kind,
            dashed: false,
            pen: Pen::default(),
            style: None,
            curved: false,
            start: None,
            item: None,
            symbol: None,
            region: None,
            mark: None,
            refers_to: None,
            turn: 0.0,
            references: vec![],
            height: None,
            of: None,
            is_cropped: false,
            near: None,
            edges: vec![],
            wall: None,
            points: vec![],
            snap: None,
            override_next: None,
            preview: None,
            under: None,
            side: None,
            paper: 100.0,
            surveyed: false,
            over: None,
            steps: None,
            way: None,
            typed: String::new(),
            key: None,
            from: match kind {
                DraftKind::Material => KeynoteFrom::Material,
                _ => KeynoteFrom::User,
            },
            about: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        if self.kind == DraftKind::Line {
            return self.pen.prompt();
        }
        match (self.kind, self.references.len(), self.points.len()) {
            (DraftKind::Angle, ..) if self.over.is_some() => match self.edges.len() {
                0 => "Click the first edge, level or grid.",
                1 => "Click another at an angle to it.",
                _ => "Click in the corner to measure.",
            },
            (DraftKind::Angle, 0, _) => "Click the first wall or grid.",
            (DraftKind::Angle, 1, _) => "Click another at an angle to it.",
            (DraftKind::Angle, ..) => "Click in the corner to measure.",
            (DraftKind::Radius | DraftKind::Diameter | DraftKind::ArcLength, ..)
                if self.over.is_some() =>
            {
                match self.edges.is_empty() {
                    true => "Click a curved edge.",
                    false => "Click where to write it.",
                }
            }
            (DraftKind::Radius | DraftKind::Diameter | DraftKind::ArcLength, ..) => match self.wall
            {
                None => "Click a curved wall.",
                Some(_) => "Click where to write it.",
            },
            (DraftKind::Steps, ..) => "Click the side of a stair to number its steps there.",
            (DraftKind::Way, ..) => {
                "Click a floor, a beam system or a stair to show which way it goes."
            }
            (DraftKind::Coordinates, _, 1) => "Click where to write it.",
            (DraftKind::Coordinates, ..) if self.over.is_some() => {
                "Click a place on the edge of something built."
            }
            (DraftKind::Coordinates, ..) => "Click a place on the plan.",
            (DraftKind::Slope, ..) if self.over.is_some() => {
                "Click an edge to say how steep it is."
            }
            (DraftKind::Slope, ..) => "Click a floor, a roof or the ground.",
            (DraftKind::Spot, _, 1) => "Click where to write it.",
            (DraftKind::Spot, ..) => {
                "Click a place on a floor or the ground, or an edge in an elevation or a section."
            }
            (DraftKind::Measure, _, 1) => "Click the point to measure to.",
            (DraftKind::Measure, _, 2..) => "Click where the dimension goes.",
            (DraftKind::Keynote, _, 0) => "Click what the keynote is about.",
            (DraftKind::Material, _, 0) => "Click a layer or a face to say what it is made of.",
            (DraftKind::Keynote | DraftKind::Material, _, 1) => "Click where to write it.",
            (DraftKind::Keynote | DraftKind::Material, ..) => "Type its key, then press Enter.",
            (DraftKind::Reference, _, placed) if self.mark.is_some() => match (self.mark, placed) {
                (Some(MarkShape::Callout), 0) => "Click one corner of what the view is of.",
                (Some(MarkShape::Callout), _) => "Click the opposite corner.",
                (Some(MarkShape::Section), 0) => "Click where the section line starts.",
                (Some(MarkShape::Section), _) => {
                    "Click where it ends. The arrows point to its left."
                }
                (_, 0) => "Click where the elevation is seen from.",
                _ => "Click towards what it looks at.",
            },
            (DraftKind::Reference, ..) => {
                "Click where to write which sheet the drawing goes on in."
            }
            (DraftKind::Matchline, _, 1..) => "Click the next point, or press Enter to finish.",
            (DraftKind::North, _, 0) => "Click where the arrow goes.",
            (DraftKind::North, ..) => "Click towards the north.",
            (DraftKind::Item | DraftKind::Sign, ..) => "Click where it goes. Space turns it.",
            (DraftKind::ScaleBar, ..) => "Click where the left end of the bar goes.",
            (DraftKind::Symbol, ..) => "On a legend, click where it goes.",
            (DraftKind::Row, _, 0) => "Click where the row starts.",
            (DraftKind::Row, ..) => "Click where it ends.",
            (DraftKind::Insulation, _, 0) => "Click where the insulation starts.",
            (DraftKind::Insulation, _, 1) => "Click where it ends.",
            (DraftKind::Insulation, ..) => "Click how wide it is.",
            (DraftKind::Crop, _, 0) => "Click one corner of what the plan should show.",
            (DraftKind::ScopeBox, _, 0) => {
                "Click one corner of the scope box. Plans can then be cropped to it."
            }
            (DraftKind::Callout, _, 0) => "Click one corner of what to enlarge.",
            (DraftKind::Crop | DraftKind::Callout | DraftKind::ScopeBox, ..) => {
                "Click the opposite corner."
            }
            (DraftKind::Roof, _, 0) => {
                "On an elevation or section, click where the underside of the roof starts."
            }
            (DraftKind::Roof, ..) if self.curved => {
                "Click on the curve, then at its end. Press Enter to finish."
            }
            (DraftKind::Roof, ..) => "Click the next point, or press Enter to finish.",
            (_, _, 0) => "Click the first point.",
            (
                DraftKind::Region
                | DraftKind::Mask
                | DraftKind::Cloud
                | DraftKind::CropShape
                | DraftKind::Line,
                ..,
            ) => "Click the next corner, or press Enter to close it.",
        }
    }

    /// Turns what is being placed by a quarter. Returns whether there is such.
    pub fn turn(&mut self) -> bool {
        let turns = matches!(self.kind, DraftKind::Item | DraftKind::Sign);
        if turns {
            self.turn = (self.turn + std::f64::consts::FRAC_PI_2) % std::f64::consts::TAU;
        }
        turns
    }

    /// One that hides things is only an outline until it is there.
    fn seen(&self, draft: &Draft) -> Option<Drawn> {
        (self.kind == DraftKind::Mask).then(|| draft.plainly(self.paper))?
    }

    pub fn preview(&self) -> Option<&Drawn> {
        self.preview.as_deref()
    }

    /// What a click would pick, and what has been.
    pub fn picked(&self) -> Vec<Line2> {
        let picked = self.references.iter().map(|(_, line)| *line);
        picked.chain(self.under).collect()
    }

    pub fn snap(&self) -> Option<Snap> {
        self.snap
    }

    pub fn override_snap(&mut self, mode: SnapOverride) {
        self.override_next = Some(mode);
    }

    fn line(&self, lines: &[Line2]) -> Option<Draft> {
        let (points, bulges) = run_of(lines);
        (!lines.is_empty()).then(|| Draft::Line {
            points,
            dashed: self.dashed && self.style.is_none(),
            bulges,
        })
    }

    /// The size of the line being drawn or what has been typed for it, and where.
    pub fn readout(&self) -> Option<(Point2, String)> {
        match self.kind {
            DraftKind::Line => self.pen.readout(),
            _ => None,
        }
    }

    /// What a click on an upright view would pick, and what has been.
    pub fn picked_edges(&self) -> impl Iterator<Item = Line2> {
        let picked = self.edges.iter().chain(&self.near);
        picked.map(|e| e.seen.line)
    }

    /// What it says about a place, which is by the survey once there is one.
    fn spot_says(&self) -> Option<SpotSays> {
        Some(match self.kind.spot()? {
            SpotSays::Coordinates if self.surveyed => SpotSays::Survey,
            says => says,
        })
    }

    /// Whether the next click on an upright view has to be on an edge.
    pub fn wants_edge(&self) -> bool {
        match self.kind {
            DraftKind::Angle => self.edges.len() < 2,
            kind if kind.curve().is_some() => self.edges.is_empty(),
            kind => kind.spot().is_some() && self.points.is_empty(),
        }
    }

    /// Says which edges are near a place on an upright view, the nearest first.
    pub fn offer_edges(&mut self, found: &[NearEdge]) {
        let suits = |e: &&NearEdge| match self.kind {
            DraftKind::Angle => self.edges.iter().all(|first| {
                let (a, b) = [first, *e].map(|e| e.seen.line.direction_at(0.0)).into();
                (a.0 * b.1 - a.1 * b.0).abs() > 1e-3
            }),
            // It can be anywhere on one that is there.
            DraftKind::Coordinates => e.seen.depths.is_some(),
            DraftKind::Spot | DraftKind::Slope => !e.seen.is_upright(),
            _ => e.curve.is_some(),
        };
        let near = found.iter().find(suits).copied();
        self.near = near.filter(|_| self.wants_edge());
    }

    /// Where writing goes, level with what it is about if it nearly is.
    fn beside(&self, to: Point2, at: Point2) -> Point2 {
        let over = self.paper * HEIGHT_OVER;
        let is_level = (at.y - to.y - over).abs() < self.paper * 3.0;
        Point2::new(at.x, if is_level { to.y + over } else { at.y })
    }

    /// The place on an edge that is written about, and where the writing goes.
    fn spot_on(&self, at: Point2) -> Option<(NearEdge, Point2, Point2)> {
        let paper = self.paper;
        if let ([edge], [to]) = (&self.edges[..], &self.points[..]) {
            return Some((*edge, *to, self.beside(*to, at)));
        }
        let edge = self.near?;
        let to = edge.seen.place(edge.seen.share(at));
        let at = match self.kind {
            DraftKind::Slope => edge.seen.over(to, paper),
            _ => Point2::new(to.x + paper * 10.0, to.y + paper * HEIGHT_OVER),
        };
        Some((edge, to, at))
    }

    /// What is about edges on an upright view, with a click at a point.
    fn about_edges(&self, at: Point2) -> Option<Draft> {
        match (self.kind, &self.edges[..]) {
            (DraftKind::Angle, [a, b]) => Some(Draft::SideAngle {
                edges: [a.of, b.of],
                at,
            }),
            (DraftKind::Angle, _) => None,
            (kind, edges) if kind.curve().is_some() => Some(Draft::SideRadius {
                edge: edges.first()?.of,
                at,
                says: kind.curve()?,
            }),
            _ => {
                let (edge, to, at) = self.spot_on(at)?;
                Some(Draft::SideSpot {
                    edge: edge.of,
                    share: edge.seen.share(to),
                    to,
                    at,
                    says: self.spot_says()?,
                })
            }
        }
    }

    /// What that would look like.
    fn seen_about(&self, doc: &Document, side: Side, at: Point2) -> Option<Drawn> {
        let paper = self.paper;
        match (self.kind, &self.edges[..]) {
            (DraftKind::Angle, [a, b]) => angle_between([a.seen.line, b.seen.line], at, paper),
            (DraftKind::Angle, _) => None,
            (kind, edges) if kind.curve().is_some() => {
                let curve = edges.first()?.curve?;
                Some(curve.measured(at, kind.curve()?, paper))
            }
            _ => {
                let (edge, to, at) = self.spot_on(at)?;
                let plane = doc.side_plane(side)?;
                edge.seen
                    .told((to, at), self.spot_says()?, (&plane, &doc.survey()), paper)
            }
        }
    }

    /// A height on an upright view, written beside it until that is clicked too.
    fn height_at(&self, at: Point2) -> Draft {
        let paper = self.paper;
        let over = paper * HEIGHT_OVER;
        match self.points[..] {
            [to] => Draft::Height {
                at: self.beside(to, at),
                to,
                of: self.of,
            },
            _ => {
                let to = Point2::new(at.x, self.height.map_or(at.y, |(_, z)| z));
                Draft::Height {
                    at: Point2::new(to.x + paper * 10.0, to.y + over),
                    to,
                    of: self.height.map(|(of, _)| of),
                }
            }
        }
    }

    /// Whether what is being done on an upright view is about edges, rather than
    /// a height that something as a whole has.
    fn is_about_edges(&self) -> bool {
        let is_whole = self.height.is_some() || self.of.is_some();
        match self.kind {
            DraftKind::Spot => !is_whole && (self.near.is_some() || !self.edges.is_empty()),
            kind => kind.picks_edges(),
        }
    }

    /// What there would be with a click at a point.
    fn draft(&self, at: Point2) -> Option<Draft> {
        if self.over.is_some() && self.is_about_edges() {
            return self.about_edges(at);
        }
        let mut points = self.points.clone();
        if points
            .last()
            .is_none_or(|p| Line2::new(*p, at).length() >= 1.0)
        {
            points.push(at);
        }
        Some(match self.kind {
            DraftKind::Angle => {
                let [(a, _), (b, _)] = self.references[..] else {
                    return None;
                };
                Draft::Angle {
                    references: [a, b],
                    at,
                }
            }
            DraftKind::Radius | DraftKind::Diameter | DraftKind::ArcLength => Draft::Radius {
                wall: self.wall?,
                at,
                says: self.kind.curve()?,
            },
            DraftKind::Spot if self.over.is_some() => return Some(self.height_at(at)),
            DraftKind::Spot | DraftKind::Coordinates | DraftKind::Slope => Draft::Spot {
                at,
                says: self.spot_says()?,
            },
            DraftKind::Measure => match self.points[..] {
                [from, to] => Draft::Length { from, to, at },
                [from] if Line2::new(from, at).length() >= 1.0 => Draft::Line {
                    points: vec![from, at],
                    dashed: false,
                    bulges: vec![],
                },
                _ => return None,
            },
            DraftKind::Keynote | DraftKind::Material => match self.points[..] {
                [to] => Draft::Keynote {
                    at,
                    to,
                    key: self.key.clone().unwrap_or("?".into()),
                    about: self.about,
                },
                [to, at] => Draft::Keynote {
                    at,
                    to,
                    key: match self.typed.trim() {
                        "" => "|".into(),
                        typed => typed.into(),
                    },
                    about: None,
                },
                _ => return None,
            },
            DraftKind::North => {
                let from = self.points.first()?;
                let (dx, dy) = (at.x - from.x, at.y - from.y);
                Draft::North {
                    at: *from,
                    turn: if dx.hypot(dy) < 1.0 {
                        0.0
                    } else {
                        (-dx).atan2(dy)
                    },
                    is_true: false,
                }
            }
            DraftKind::Cloud if points.len() > 2 => Draft::Cloud {
                outline: points,
                revision: None,
                number_at: None,
            },
            DraftKind::Matchline if points.len() > 1 => Draft::Matchline {
                points,
                everywhere: true,
            },
            DraftKind::Reference => {
                let (at, mark) = match self.mark {
                    None => (at, None),
                    Some(shape) => (*self.points.first()?, Some(ViewMark { shape, end: at })),
                };
                let to = self.refers_to;
                Draft::Reference { at, to, mark }
            }
            DraftKind::Region | DraftKind::Mask if points.len() > 2 => Draft::Region(points.into()),
            DraftKind::Line => return self.line(&self.pen.lines()),
            DraftKind::CropShape if points.len() > 1 => Draft::Line {
                points,
                dashed: true,
                bulges: vec![],
            },
            DraftKind::Region | DraftKind::Mask | DraftKind::Cloud if points.len() > 1 => {
                Draft::Line {
                    points,
                    dashed: false,
                    bulges: vec![],
                }
            }
            DraftKind::Roof if points.len() > 1 => {
                let lines = profile_lines(&points, self.curved);
                let rest = lines.iter().flat_map(|l| l.points().into_iter().skip(1));
                Draft::Line {
                    points: std::iter::once(points[0]).chain(rest).collect(),
                    dashed: false,
                    bulges: vec![],
                }
            }
            DraftKind::Item => Draft::Item {
                kind: self.item?,
                at,
                turn: self.turn,
                mirrored: false,
            },
            DraftKind::Sign => Draft::Sign {
                kind: self.item?,
                at,
                turn: self.turn,
                mirrored: false,
            },
            DraftKind::ScaleBar => Draft::ScaleBar { at },
            DraftKind::Symbol => {
                let (kind, view, length) = self.symbol?;
                Draft::Symbol(Symbol {
                    kind,
                    at,
                    view,
                    length,
                })
            }
            DraftKind::Steps => return self.steps.as_deref().cloned(),
            DraftKind::Way => Draft::Way { of: self.way?, at },
            DraftKind::Row => match (self.item, self.points.first()) {
                (Some(kind), Some(from)) if Line2::new(*from, at).length() >= 1.0 => Draft::Row {
                    kind,
                    from: *from,
                    to: at,
                    spacing: None,
                },
                _ => return None,
            },
            DraftKind::Insulation => match self.points[..] {
                [from, to] => {
                    let width = Line2::new(from, to).left_of(at);
                    if width.abs() < 5.0 {
                        return None;
                    }
                    Draft::Insulation { from, to, width }
                }
                [from] if Line2::new(from, at).length() >= 1.0 => Draft::Line {
                    points: vec![from, at],
                    dashed: false,
                    bulges: vec![],
                },
                _ => return None,
            },
            DraftKind::Crop | DraftKind::Callout | DraftKind::ScopeBox => {
                let from = *self.points.first()?;
                Draft::Line {
                    points: vec![
                        from,
                        Point2::new(at.x, from.y),
                        at,
                        Point2::new(from.x, at.y),
                        from,
                    ],
                    dashed: true,
                    bulges: vec![],
                }
            }
            DraftKind::Region
            | DraftKind::Mask
            | DraftKind::Cloud
            | DraftKind::Matchline
            | DraftKind::CropShape
            | DraftKind::Roof => {
                return None;
            }
        })
    }

    pub fn pointer(
        &mut self,
        doc: &Document,
        (view, level): (ElementId, ElementId),
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        (self.under, self.snap, self.over) = (None, None, None);
        self.surveyed = doc.survey_point().is_some();
        let mut at = pointer.at;
        match self.kind {
            DraftKind::Angle if self.references.len() < 2 => {
                let found = straight_under(doc, walls, pointer, |line| {
                    self.references.iter().all(|(_, first)| {
                        let (a, b) = (first.direction_at(0.0), line.direction_at(0.0));
                        (a.0 * b.1 - a.1 * b.0).abs() > 1e-3
                    })
                });
                self.under = found.map(|(_, line)| line);
            }
            DraftKind::Angle => {}
            DraftKind::Way => self.way = doc.way_under(level, pointer.at),
            DraftKind::Steps => self.steps = doc.steps_under(level, pointer.at).map(Box::new),
            kind if kind.curve().is_some() => {}
            _ => {
                let is_line = self.kind == DraftKind::Line;
                // Held level or upright with it, a box would have no area.
                let is_box = match is_line {
                    true => self.pen.shape() == Shape::Rectangle,
                    false => self.kind.is_box() || self.mark == Some(MarkShape::Callout),
                };
                let from = match is_line {
                    true => self.pen.from(),
                    false => self.points.last().copied(),
                };
                let from = from.filter(|_| !is_box);
                let pointer = Pointer {
                    orthogonal: pointer.orthogonal && !is_box,
                    ..pointer
                };
                let drawn = doc.detail_lines_on(view).into_iter().map(|(_, l)| l);
                let drawn: Vec<_> = drawn.chain(self.pen.placed().iter().copied()).collect();
                let with = (self.override_next, &drawn[..]);
                let snap = find_snap_with(doc, level, walls, pointer, from, with);
                at = snap.point;
                self.snap = Some(snap);
            }
        }
        self.pen.hover(self.side.is_none().then_some(at));
        if self.kind == DraftKind::Line && self.pen.picking {
            self.snap = None;
            let on = (Some(view), level);
            let found = lines_on(doc, on, walls, pointer, None);
            self.pen.offer(&found, pointer);
        }
        let draft = self.draft(at);
        // Heights need the whole model, so they are left until the click.
        let drawn = draft.and_then(|d| self.seen(&d).or_else(|| doc.drawn(view, &d, None)));
        self.preview = drawn.map(Box::new);
    }

    pub fn click(
        &mut self,
        doc: &mut Document,
        (view, level): (ElementId, ElementId),
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, (view, level), walls, pointer);
        self.override_next = None;
        if self.side.is_some() && self.is_begun() {
            return Err(started_elsewhere());
        }
        self.side = None;
        match self.kind {
            DraftKind::Roof => Err(Error::InvalidValue(
                "draw the shape of the roof on an elevation or section".into(),
            )),
            DraftKind::Angle if self.references.len() < 2 => {
                let fits = |line: &Line2| Some(*line) == self.under;
                let found = straight_under(doc, walls, pointer, fits);
                self.references.extend(found);
                Ok(None)
            }
            kind if kind.curve().is_some() && self.wall.is_none() => {
                let wall = pick_wall(walls, pointer.at, pointer.reach);
                let curved = |id: &ElementId| {
                    doc.wall_geometry(*id)
                        .is_ok_and(|g| g.location_line.is_arc())
                };
                self.wall = wall.filter(curved);
                Ok(None)
            }
            DraftKind::Line
            | DraftKind::Region
            | DraftKind::Mask
            | DraftKind::Measure
            | DraftKind::Keynote
            | DraftKind::Material
            | DraftKind::Cloud
            | DraftKind::Matchline
            | DraftKind::Crop
            | DraftKind::CropShape
            | DraftKind::Callout
            | DraftKind::ScopeBox
            | DraftKind::Reference
            | DraftKind::Row
            | DraftKind::Insulation
            | DraftKind::Symbol
            | DraftKind::Sign
            | DraftKind::ScaleBar
            | DraftKind::North => {
                let at = self.snap.map_or(pointer.at, |s| s.point);
                if self.kind == DraftKind::Line {
                    let drawn = doc.detail_lines_on(view).into_iter().map(|(_, l)| l);
                    let mut lines = walls.iter().map(|w| w.location_line).chain(drawn);
                    let tangent = lines.find_map(|l| tangent_at(l, at));
                    let done = self.pen.click(at, pointer.reach, tangent);
                    return done.map_or(Ok(None), |lines| self.draw(doc, view, &lines));
                }
                self.add(doc, view, at, pointer.reach)
            }
            _ => {
                let at = self.snap.map_or(pointer.at, |s| s.point);
                self.place(doc, view, at)
            }
        }
    }

    /// Whether anything has been clicked that the rest must be on the same view as.
    fn is_begun(&self) -> bool {
        let is_about = !self.references.is_empty() || !self.edges.is_empty();
        is_about || self.wall.is_some() || !self.points.is_empty() || self.pen.is_busy()
    }

    /// The place that the next one is drawn from, if there is one.
    pub fn from(&self) -> Option<Point2> {
        match self.kind {
            DraftKind::Line => self.pen.from(),
            _ => self.points.last().copied(),
        }
    }

    /// Leaves a line that has been finished.
    fn draw(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        lines: &[Line2],
    ) -> Result<Option<ElementId>> {
        match self.line(lines) {
            Some(draft) => self.leave(doc, view, draft),
            None => Ok(None),
        }
    }

    /// Takes another point of a region or a measurement.
    fn add(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        at: Point2,
        reach: f64,
    ) -> Result<Option<ElementId>> {
        let full = match self.kind {
            DraftKind::Item | DraftKind::Symbol | DraftKind::Sign | DraftKind::ScaleBar => true,
            DraftKind::Reference => self.mark.is_none() || self.points.len() == 1,
            DraftKind::Row | DraftKind::Spot | DraftKind::Coordinates => self.points.len() == 1,
            // Whatever it is about has been picked.
            kind if kind.picks_edges() => true,
            DraftKind::Measure | DraftKind::Insulation => self.points.len() == 2,
            DraftKind::North | DraftKind::Crop | DraftKind::Callout | DraftKind::ScopeBox => {
                self.points.len() == 1
            }
            DraftKind::Keynote | DraftKind::Material
                if self.key.is_some() || self.about.is_some() =>
            {
                self.points.len() == 1
            }
            // Now it needs typing.
            DraftKind::Keynote if self.points.len() == 2 => return Ok(None),
            _ => false,
        };
        if full {
            return self.place(doc, view, at);
        }
        let near = |p: &Point2| Line2::new(*p, at).length() <= reach;
        let closes = self.points.len() > 2 && near(&self.points[0]);
        if closes
            && matches!(
                self.kind,
                DraftKind::Region | DraftKind::Mask | DraftKind::Cloud | DraftKind::CropShape
            )
        {
            return self.finish(doc, view);
        }
        let again = self.points.last();
        if !again.is_some_and(|p| Line2::new(*p, at).length() < 1.0) {
            self.points.push(at);
        }
        Ok(None)
    }

    /// The pointer has moved over an upright view, to a place across and up.
    pub fn side_pointer(&mut self, doc: &Document, side: Side, at: Point2) {
        let here = !self.is_begun() || self.side == Some(side);
        (self.over, self.snap) = (Some(side), None);
        self.pen.hover(here.then_some(at));
        let is_sheet = matches!(side, Side::Sheet(_));
        self.paper = f64::from(doc.side_scale(side));
        self.surveyed = doc.survey_point().is_some();
        let paper = self.paper;
        let on_legend = matches!(side, Side::Section(id) if doc.is_legend(id));
        let suits = (self.kind != DraftKind::Symbol || on_legend)
            && self.kind.is_flat()
            && (!is_sheet || self.kind.is_for_sheets());
        self.preview = match here && suits {
            true if self.is_about_edges() => self.seen_about(doc, side, at).map(Box::new),
            true => self
                .draft(at)
                .and_then(|d| self.seen(&d).or_else(|| doc.drawn_plainly(&d, paper)))
                .map(Box::new),
            false => None,
        };
    }

    /// Says what there is to pick about a place on the view that the pointer
    /// was last over, or is about to click. Only those of the same number can
    /// follow each other.
    pub fn offer(&mut self, lines: &[(usize, Line2)], at: Point2, reach: f64) {
        if self.kind == DraftKind::Line && self.pen.picking {
            self.pen.offer(&lines.to_vec(), pointer_at(at, reach));
            self.show_line();
        }
    }

    /// Whether what is being drawn is to be seen on an upright view, or on
    /// plans if that is `None`.
    pub fn shows_on(&self, side: Option<Side>) -> bool {
        self.over == side && (self.side == side || !self.is_begun())
    }

    /// Where it is being drawn, if that is an upright view.
    pub fn side(&self) -> Option<Side> {
        self.side
    }

    pub fn side_click(
        &mut self,
        doc: &mut Document,
        side: Side,
        at: Point2,
        reach: f64,
    ) -> Result<Option<ElementId>> {
        if !self.kind.is_flat() {
            return Err(Error::InvalidValue("that can only go on a plan".into()));
        }
        if matches!(side, Side::Sheet(_)) && !self.kind.is_for_sheets() {
            return Err(Error::InvalidValue("that cannot go on a sheet".into()));
        }
        if self.kind.picks_edges() && is_blank(doc, side) {
            let why = "there is nothing to measure on a drafting view";
            return Err(Error::InvalidValue(why.into()));
        }
        if self.is_begun() && self.side != Some(side) {
            return Err(started_elsewhere());
        }
        self.side = Some(side);
        self.over = Some(side);
        let mut at = at;
        self.paper = f64::from(doc.side_scale(side));
        self.surveyed = doc.survey_point().is_some();
        if self.is_about_edges() && self.wants_edge() {
            let Some(near) = self.near.take() else {
                let why = match self.kind.curve() {
                    Some(_) => "there is no curved edge there",
                    None => "there is no edge there that this can be about",
                };
                return Err(Error::InvalidValue(why.into()));
            };
            if self.kind == DraftKind::Slope {
                self.near = Some(near);
                let made = self.place(doc, doc.views()[0].0, at);
                self.side_pointer(doc, side, at);
                return made;
            }
            self.edges.push(near);
            if self.kind.spot().is_some() {
                self.points.push(near.seen.place(near.seen.share(at)));
            }
            self.side_pointer(doc, side, at);
            return Ok(None);
        }
        if self.kind == DraftKind::Spot && self.points.is_empty() {
            self.of = self.height.map(|(of, _)| of);
            at.y = self.height.map_or(at.y, |(_, z)| z);
        }
        // No plan has to do with it.
        let none = doc.views()[0].0;
        let made = match self.kind {
            DraftKind::Line => match self.pen.click(at, reach, None) {
                Some(lines) => self.draw(doc, none, &lines),
                None => Ok(None),
            },
            _ => self.add(doc, none, at, reach),
        };
        self.side_pointer(doc, side, at);
        made
    }

    fn place(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        at: Point2,
    ) -> Result<Option<ElementId>> {
        if let (true, [from]) = (self.kind.is_box(), &self.points[..]) {
            let (corners, side) = ([*from, at], self.side);
            self.escape();
            if self.kind == DraftKind::Crop {
                doc.transact("Crop View", |t| t.set_crop(view, Some(corners)))?;
                return Ok(Some(view));
            }
            if self.kind == DraftKind::ScopeBox {
                return doc
                    .transact("Scope Box", |t| t.create_scope_box(None, corners))
                    .map(Some);
            }
            if let Some(side) = side {
                return side_callout(doc, side, corners).map(Some);
            }
            let name = doc.name(view)?.to_string();
            let names = (1..).map(|n| format!("{name} - Callout {n}"));
            let views = doc.views();
            let taken = |n: &String| views.iter().any(|(id, _)| doc.name(*id) == Ok(n));
            let mut names = names.filter(|n| !taken(n));
            let name = names.next().expect("there is always another number");
            return doc
                .transact("Callout", |t| t.create_callout(view, &name, corners))
                .map(Some);
        }
        if self.kind == DraftKind::CropShape {
            let (points, side) = (std::mem::take(&mut self.points), self.side);
            self.escape();
            return match side {
                Some(side) => {
                    doc.transact("Crop View", |t| t.set_side_crop_shape(side, points))?;
                    self.is_cropped = true;
                    Ok(None)
                }
                None => {
                    doc.transact("Crop View", |t| t.set_crop_shape(view, points))?;
                    Ok(Some(view))
                }
            };
        }
        if let (DraftKind::Roof, Some(side)) = (self.kind, self.side) {
            let (points, curved) = (std::mem::take(&mut self.points), self.curved);
            self.escape();
            let start = self.start;
            return extruded_roof(doc, side, &points, curved, start).map(Some);
        }
        match self.draft(at) {
            Some(Draft::Reference {
                at,
                to: None,
                mark: None,
            }) if self.side.is_none() => {
                let to = doc.next_part(view, at).map(Placed::Plan);
                self.leave(doc, view, Draft::Reference { at, to, mark: None })
            }
            Some(draft) => self.leave(doc, view, draft),
            None => Ok(None),
        }
    }

    /// Puts what was drawn on the view that it was drawn on.
    fn leave(
        &mut self,
        doc: &mut Document,
        view: ElementId,
        draft: Draft,
    ) -> Result<Option<ElementId>> {
        let (name, kind, region) = (self.kind.name(), self.kind, self.region);
        let style = self.style.filter(|_| kind.has_style());
        let style = style.filter(|s| doc.line_style(*s).is_ok());
        if let Some(side) = self.side {
            self.escape();
            return doc
                .transact(name, |t| {
                    let made = t.create_draft_on(side, draft)?;
                    t.style_lines(&[made].into(), style)?;
                    retype(t, made, kind, region)
                })
                .map(Some);
        }
        // Nothing is left behind that could not be shown.
        let model = kind.spot().map(|_| BuildingModel::new(doc));
        if doc.drawn(view, &draft, model.as_ref()).is_none() {
            return Ok(None);
        }
        self.escape();
        doc.transact(name, |t| {
            let made = t.create_draft(view, draft)?;
            t.style_lines(&[made].into(), style)?;
            retype(t, made, kind, region)
        })
        .map(Some)
    }

    /// Ends a line or places a typed length of one, or closes a region.
    pub fn finish(&mut self, doc: &mut Document, view: ElementId) -> Result<Option<ElementId>> {
        if self.kind == DraftKind::Line {
            let done = self.pen.enter()?;
            return done.map_or(Ok(None), |lines| self.draw(doc, view, &lines));
        }
        let least = match self.kind {
            DraftKind::Roof if self.side.is_some() => 2,
            DraftKind::Matchline => 2,
            DraftKind::Region | DraftKind::Mask | DraftKind::Cloud | DraftKind::CropShape => 3,
            DraftKind::Keynote if !self.typed.trim().is_empty() => 2,
            _ => return Ok(None),
        };
        match self.points.last() {
            Some(last) if self.points.len() >= least => self.place(doc, view, *last),
            _ => Ok(None),
        }
    }

    /// Adds to the key of a keynote or the length of a line. Returns whether it
    /// was wanted.
    pub fn type_char(&mut self, c: char) -> bool {
        if self.kind == DraftKind::Line {
            let used = self.pen.type_char(c);
            self.show_line();
            return used;
        }
        let typing = self.is_typing();
        if typing {
            self.typed.push(c);
            self.retype();
        }
        typing
    }

    /// Whether the next click has to be on something that has a key.
    pub fn wants_target(&self) -> bool {
        let is_about = matches!(self.kind, DraftKind::Keynote | DraftKind::Material);
        is_about && self.from != KeynoteFrom::User && self.points.is_empty()
    }

    /// What was found there. Returns whether that is any use.
    pub fn aim(&mut self, doc: &Document, about: Option<KeynoteOf>) -> bool {
        self.about = match (self.kind, about) {
            (DraftKind::Material, Some(KeynoteOf::Material { of, material })) => {
                // For while it is being placed.
                self.key = doc.described(material).map(String::from);
                Some(KeynoteOf::Description { of, material })
            }
            (_, about) => about,
        };
        self.about.is_some()
    }

    /// Has this key for the one being typed, or else for each from now on.
    /// Returns whether that finishes one.
    pub fn choose_key(&mut self, key: String) -> bool {
        if self.is_typing() {
            self.typed = key;
            self.retype();
            return true;
        }
        (self.key, self.from) = (Some(key), KeynoteFrom::User);
        false
    }

    pub fn backspace(&mut self) {
        if self.kind == DraftKind::Line {
            self.pen.backspace();
            self.show_line();
            return;
        }
        self.typed.pop();
        self.retype();
    }

    /// Draws the line again after a change to the pen.
    fn show_line(&mut self) {
        let line = self.line(&self.pen.lines());
        self.preview = line.and_then(|d| d.plainly(self.paper)).map(Box::new);
    }

    pub fn is_typing(&self) -> bool {
        if self.kind == DraftKind::Line {
            return !self.pen.typed().is_empty();
        }
        self.kind == DraftKind::Keynote && self.points.len() == 2
    }

    fn retype(&mut self) {
        if let Some(Draft::Keynote { at, key, .. }) =
            self.points.last().and_then(|p| self.draft(*p))
            && let Some(drawn) = &mut self.preview
            && let Some(label) = &mut drawn.label
        {
            *label = (at, key);
        }
    }

    /// Forgets what has been started. Returns false if nothing was.
    pub fn escape(&mut self) -> bool {
        let busy = self.is_begun();
        self.pen.escape();
        *self = Self {
            dashed: self.dashed,
            pen: self.pen.clone(),
            style: self.style,
            curved: self.curved,
            start: self.start,
            item: self.item,
            turn: self.turn,
            key: self.key.take(),
            from: self.from,
            mark: self.mark,
            refers_to: self.refers_to,
            ..Self::new(self.kind)
        };
        busy
    }
}
