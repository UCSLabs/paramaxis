//! What a floor plan shows.

use std::collections::{BTreeMap, BTreeSet};

use glam::DVec2;
use paramaxis_core::{
    BuildingModel, CLOUD_SLICE, Category, Coat, Design, Details, Document, ElementId, Line2,
    Placed, Point2, Prism, Result, ShaftShape, SlabShape, Surface, WallOpening, WallShape,
};

use crate::geometry::{nearest_on, point, vec};
use crate::layers::LayerJoins;
use crate::wall_tool::Pointer;
use crate::wrap::Wraps;

/// Height above the level at which a plan cuts through the model.
pub const CUT_HEIGHT: f64 = 1200.0;

/// A door or window as it appears in a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanOpening {
    pub id: ElementId,
    pub category: Category,
    pub design: Option<Design>,
    /// Across the wall at its near end, then at its far end: each exterior first.
    pub ends: [[Point2; 2]; 2],
    /// Whether the cut plane passes through it.
    pub is_cut: bool,
    pub opens_out: bool,
    pub hinge_far: bool,
    /// What its family shows in plans instead of what is usual.
    pub own: Option<Vec<Vec<Point2>>>,
    /// The subcategory that each of those is drawn as, if any.
    pub own_parts: Vec<Option<ElementId>>,
}

/// What a line of a door or window in plan stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpeningPart {
    Frame,
    Glass,
    /// The way a leaf swings.
    Swing,
    /// A leaf, open.
    Leaf,
    /// Drawn as part of its family, as a subcategory or not.
    Own(Option<ElementId>),
}

impl OpeningPart {
    /// The subcategory that every project has for it, if it is one.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::Frame => Some("Frame/Mullion"),
            Self::Glass => Some("Glass"),
            Self::Swing => Some("Opening"),
            Self::Leaf => Some("Panel"),
            Self::Own(_) => None,
        }
    }

    pub const NAMED: [Self; 4] = [Self::Frame, Self::Glass, Self::Swing, Self::Leaf];
}

impl PlanOpening {
    /// An opening in `shape`, in a plan cut at an elevation.
    pub fn new(shape: &WallShape, o: &WallOpening, cut: f64) -> Self {
        Self {
            id: o.id,
            category: o.category,
            design: o.design,
            ends: [shape.across(o.from), shape.across(o.to)].map(|side| {
                let (x, y) = shape.lean_at(cut);
                side.map(|p| Point2::new(p.x + x, p.y + y))
            }),
            is_cut: o.bottom <= cut && cut < o.top,
            opens_out: o.opens_out,
            hinge_far: o.hinge_far,
            own: None,
            own_parts: vec![],
        }
    }

    pub fn outline(&self) -> [Point2; 4] {
        let [near, far] = self.ends;
        [near[0], far[0], far[1], near[1]]
    }

    /// For each leaf of a door that swings: its hinge, its tip when open, and
    /// where the tip closes to.
    pub fn swings(&self) -> Vec<[Point2; 3]> {
        if self.own.is_some() {
            return vec![];
        }
        let side = usize::from(!self.opens_out);
        let ends = [vec(self.ends[0][side]), vec(self.ends[1][side])];
        let outwards = (ends[0] - vec(self.ends[0][1 - side])).normalize_or_zero();
        let leaf = |hinge: DVec2, shut: DVec2| {
            let tip = hinge + outwards * hinge.distance(shut);
            [hinge, tip, shut].map(point)
        };
        match self.design {
            Some(Design::SingleDoor | Design::GlazedDoor) if self.hinge_far => {
                vec![leaf(ends[1], ends[0])]
            }
            Some(Design::SingleDoor | Design::GlazedDoor) => vec![leaf(ends[0], ends[1])],
            Some(Design::DoubleDoor | Design::GlazedDoubleDoor) => {
                let middle = (ends[0] + ends[1]) / 2.0;
                vec![leaf(ends[0], middle), leaf(ends[1], middle)]
            }
            _ => vec![],
        }
    }

    /// Lines for glass, and for leaves that do not swing.
    /// Every line that shows it, and what each stands for.
    pub fn lines(&self) -> Vec<(OpeningPart, Vec<Point2>)> {
        let [near, far] = self.ends;
        let edges = [vec![near[0], far[0]], vec![near[1], far[1]]];
        let mut lines: Vec<_> = edges.into_iter().map(|l| (OpeningPart::Frame, l)).collect();
        for [hinge, tip, shut] in self.swings() {
            lines.push((OpeningPart::Leaf, vec![hinge, tip]));
            let left = Line2::new(hinge, tip).left_of(shut) > 0.0;
            let swing = Line2::around(hinge, tip, shut, left).points();
            lines.push((OpeningPart::Swing, swing));
        }
        match &self.own {
            Some(own) => {
                let parts = (0..own.len()).map(|i| self.own_parts.get(i).copied().flatten());
                let own = parts.zip(own.iter().cloned());
                lines.extend(own.map(|(part, l)| (OpeningPart::Own(part), l)));
            }
            None => lines.extend(self.panes().into_iter().map(|l| (OpeningPart::Glass, l))),
        }
        lines
    }

    pub fn panes(&self) -> Vec<Vec<Point2>> {
        if let Some(own) = &self.own {
            return own.clone();
        }
        let [near, far] = self.ends.map(|end| end.map(vec));
        let at = |along: f64, depth: f64| {
            let across = |end: [DVec2; 2]| end[0].lerp(end[1], depth);
            point(across(near).lerp(across(far), along))
        };
        let line = |from: f64, to: f64, depth: f64| vec![at(from, depth), at(to, depth)];
        // As seen from the side that its leaves go to.
        let from_hinge = |t: f64| if self.hinge_far { 1.0 - t } else { t };
        let face = if self.opens_out { 0.0 } else { 1.0 };
        match self.design {
            Some(
                Design::FixedWindow
                | Design::CasementWindow
                | Design::DoubleCasementWindow
                | Design::TopHungWindow
                | Design::SashWindow,
            ) => vec![line(0.0, 1.0, 0.5)],
            Some(Design::SlidingDoor | Design::SlidingWindow) => {
                vec![line(0.0, 0.53, 0.4), line(0.47, 1.0, 0.6)]
            }
            Some(Design::GarageDoor) => vec![line(0.0, 1.0, 0.8)],
            // Half way into the wall beside it.
            Some(Design::PocketDoor) => {
                vec![line(from_hinge(-0.6), from_hinge(0.4), 0.5)]
            }
            Some(Design::FoldingDoor) => {
                let wide = near[0].distance(far[0]).max(1.0);
                let count = Design::folds(wide);
                let thick = near[0].distance(near[1]).max(1.0);
                // Half open: each leaf leans one way and then the other.
                let leaf = wide / count as f64;
                let out = leaf * 0.75_f64.sqrt() / thick;
                let away = if self.opens_out { -out } else { out };
                let points = (0..=count).map(|i| {
                    let along = i as f64 * 0.5 / count as f64;
                    let depth = if i % 2 == 0 { face } else { face + away };
                    at(from_hinge(along), depth)
                });
                vec![points.collect()]
            }
            _ => vec![],
        }
    }
}

/// A wall as it appears in a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanWall {
    pub id: ElementId,
    /// Its outline, or several where openings divide it.
    pub outlines: Vec<Vec<Point2>>,
    pub openings: Vec<PlanOpening>,
    /// Exterior and interior faces, as far as their joins.
    pub faces: [Line2; 2],
    pub location_line: Line2,
    /// Whether the cut plane passes through it, or it is seen from above.
    pub is_cut: bool,
    /// Drawn as its panels and mullions, which are among the components.
    pub is_curtain: bool,
}

impl PlanWall {
    pub(crate) fn edges(&self) -> impl Iterator<Item = Line2> {
        self.outlines.iter().flat_map(|outline| edges(outline))
    }

    pub(crate) fn contains(&self, at: DVec2) -> bool {
        self.outlines.iter().any(|outline| contains(outline, at))
    }
}

fn edges(outline: &[Point2]) -> impl Iterator<Item = Line2> {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(a, b)| Line2::new(*a, *b))
}

fn contains(outline: &[Point2], at: DVec2) -> bool {
    // Counts how many edges a line running right from the point crosses.
    let crossings = edges(outline).filter(|e| {
        let (a, b) = (vec(e.start), vec(e.end));
        (a.y > at.y) != (b.y > at.y) && {
            let along = (at.y - a.y) / (b.y - a.y);
            at.x < a.x + (b.x - a.x) * along
        }
    });
    crossings.count() % 2 == 1
}

/// Walls between `level` and a cut plane above it, out of all the document's
/// [`wall_shapes`](Document::wall_shapes).
pub fn walls_on(
    doc: &Document,
    shapes: &BTreeMap<ElementId, WallShape>,
    level: ElementId,
    cut_height: f64,
) -> Result<Vec<PlanWall>> {
    let bottom = doc.elevation(level)?;
    let cut = bottom + cut_height;
    let shown = shapes
        .iter()
        .filter(|(_, s)| s.geometry.base_elevation <= cut && s.geometry.top_elevation > bottom);
    let walls = shown.map(|(id, s)| {
        let is_cut = s.geometry.top_elevation > cut;
        PlanWall {
            id: *id,
            // A wall below the cut is seen from above, so as a whole.
            outlines: if s.is_divided() {
                vec![]
            } else if is_cut {
                s.outlines_at(cut.max(s.geometry.base_elevation))
            } else {
                vec![s.outline()]
            },
            openings: s
                .openings()
                .iter()
                // They are shown once, with the whole wall.
                .filter(|_| !s.is_part())
                .map(|o| PlanOpening::new(s, o, cut))
                .collect(),
            faces: [s.exterior_face(), s.interior_face()],
            location_line: s.geometry.location_line,
            is_cut,
            is_curtain: s.curtain.is_some() || s.is_divided(),
        }
    });
    Ok(walls.collect())
}

/// Gives doors and windows what their families show in plans, where those have
/// lines of their own for that: these, and those of their parts that plans show.
pub fn with_symbols(
    doc: &Document,
    model: &BuildingModel,
    mut walls: Vec<PlanWall>,
    level: ElementId,
    cut_height: f64,
    details: &Details,
) -> Vec<PlanWall> {
    let cut = doc.elevation(level).unwrap_or(0.0) + cut_height;
    for opening in walls.iter_mut().flat_map(|w| &mut w.openings) {
        let Some(shape) = model.components().get(&opening.id) else {
            continue;
        };
        if shape.lines.is_empty() {
            continue;
        }
        let detail = details.of(shape.category);
        let lines = shape.lines.iter().filter(|l| l.levels.has(detail));
        let parts = shape.parts_at(detail).filter(|p| {
            let (low, high) = p.extent();
            p.is_on_plan(cut) && low <= cut && high >= cut
        });
        let parts = parts.map(|p| {
            let mut outline = p.outline.clone();
            outline.extend(outline.first().copied());
            (outline, p.part)
        });
        let lines = lines.map(|l| (l.line.points(), l.part));
        let (own, parts) = lines.chain(parts).unzip();
        (opening.own, opening.own_parts) = (Some(own), parts);
    }
    walls
}

/// Where the layers of the walls that a plan cuts through meet each other.
pub fn layers_on(
    doc: &Document,
    shapes: &BTreeMap<ElementId, WallShape>,
    walls: &[PlanWall],
    level: ElementId,
    cut_height: f64,
) -> Vec<(ElementId, Line2)> {
    let Ok(bottom) = doc.elevation(level) else {
        return vec![];
    };
    let cut = walls.iter().filter(|w| w.is_cut && !w.is_curtain);
    let lines = cut.filter_map(|w| {
        let joints = doc.structure(doc.type_of(w.id).ok()?).ok()?.joints();
        let shape = shapes.get(&w.id).filter(|_| !joints.is_empty())?;
        let at = (bottom + cut_height).max(shape.geometry.base_elevation);
        let lines = shape.lines_at(at, &joints).into_iter();
        Some(lines.map(|l| (w.id, l)).collect::<Vec<_>>())
    });
    let lines = LayerJoins::new(doc, shapes, walls).mend_lines(lines.flatten().collect());
    Wraps::new(doc, shapes, walls).mend_lines(lines)
}

/// The layers of the walls that a plan cuts through, as shapes, with how each
/// looks if a material says.
pub fn layer_shapes_on(
    doc: &Document,
    shapes: &BTreeMap<ElementId, WallShape>,
    walls: &[PlanWall],
    level: ElementId,
    cut_height: f64,
) -> Vec<LayerShape> {
    let bottom = doc.elevation(level).unwrap_or_default();
    let cut = walls.iter().filter(|w| w.is_cut && !w.is_curtain);
    let joins = &LayerJoins::new(doc, shapes, walls);
    let wraps = &Wraps::new(doc, shapes, walls);
    let layers = cut.filter_map(|w| {
        let shape = shapes.get(&w.id)?;
        let at = (bottom + cut_height).max(shape.geometry.base_elevation);
        let layers = shape.each_layer();
        let ends = || shape.layers.iter().map(|(to, _)| *to);
        let shares: Vec<_> = std::iter::once(0.0).chain(ends()).zip(ends()).collect();
        let layers = layers.into_iter().zip(shares);
        let layers = layers.filter_map(move |((layer, coat), (from, to))| {
            let outlines = joins.mend_layer(w.id, [from, to], layer.outlines_at(at));
            Some(LayerShape {
                id: w.id,
                outlines: wraps.mend_layer(w.id, [from, to], outlines),
                coat: coat?,
            })
        });
        Some(layers)
    });
    let own = joins.own_layers().chain(wraps.own_layers());
    layers.flatten().chain(own).collect()
}

/// One layer of a wall that a plan cuts through.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerShape {
    pub id: ElementId,
    /// One, or several where openings divide it.
    pub outlines: Vec<Vec<Point2>>,
    pub coat: Coat,
}

fn cut_openings(walls: &[PlanWall]) -> impl Iterator<Item = &PlanOpening> {
    walls.iter().flat_map(|w| &w.openings).filter(|o| o.is_cut)
}

/// The edges of a floor, ceiling or roof as they appear in a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanSlab {
    pub id: ElementId,
    pub category: Category,
    pub loops: Vec<Vec<Point2>>,
    /// Hips, valleys and ridges of a sloping roof.
    pub ridges: Vec<Line2>,
    /// The subcategory of each loop and ridge, by its object style, where
    /// any has one.
    pub parts: Vec<Option<ElementId>>,
    pub ridge_parts: Vec<Option<ElementId>>,
}

impl PlanSlab {
    /// The subcategory of a loop, if it has one.
    pub fn part(&self, loop_at: usize) -> Option<ElementId> {
        self.parts.get(loop_at).copied().flatten()
    }

    pub fn ridge_part(&self, at: usize) -> Option<ElementId> {
        self.ridge_parts.get(at).copied().flatten()
    }
}

/// What has been placed from families, as a plan cut at a height shows it: the
/// outlines of its parts, lowest first.
pub fn components_on(
    doc: &Document,
    model: &BuildingModel,
    level: ElementId,
    cut_height: f64,
    details: &Details,
) -> Result<Vec<PlanSlab>> {
    let bottom = doc.elevation(level)?;
    // Services are mostly overhead, but shown in the plan of their level.
    let overhead = |c: &paramaxis_core::ComponentShape| {
        (c.category.is_run() || c.category.is_equipment()) && doc.level_of(c.id) == Some(level)
    };
    let shown = model.components().values().filter(|c| {
        let (low, high) = c.extent();
        overhead(c) || low <= bottom + cut_height && high >= bottom - DEPTH
    });
    let shown = shown.map(|c| {
        let mut parts: Vec<_> = {
            let cut = bottom + cut_height;
            c.parts_at(details.of(c.category))
                .filter(|p| p.is_on_plan(cut))
                .collect()
        };
        // Only as much of a stair as is below the cut, and not far down.
        parts.retain(|p| {
            let (low, high) = p.extent();
            overhead(c) || low <= bottom + cut_height && high >= bottom - DEPTH
        });
        parts.sort_by(|a, b| a.high.total_cmp(&b.high));
        let (loops, parts) = match doc.terrain_outline(c.id) {
            // Its contours say the rest.
            Some(outline) => (vec![outline], vec![]),
            None => {
                let climbs = matches!(c.category, Category::Stairs | Category::Ramps);
                let cut = bottom + cut_height;
                let outlines = |p: &Prism| match climbs {
                    true => vec![below_cut(p, cut)],
                    false => p.in_plan_at(cut),
                };
                let loops = parts.into_iter();
                let loops = loops.flat_map(|p| outlines(p).into_iter().map(|l| (l, p.part)));
                loops.filter(|(l, _)| l.len() > 2).unzip()
            }
        };
        let lines = c
            .lines
            .iter()
            .filter(|l| l.levels.has(details.of(c.category)));
        let lines = lines.map(|l| (l.line, l.part));
        let symbol = c.symbol.iter().map(|l| (*l, None));
        let (ridges, ridge_parts) = symbol.chain(lines).unzip();
        PlanSlab {
            id: c.id,
            category: c.category,
            loops,
            ridges,
            parts,
            ridge_parts,
        }
    });
    // Doors and windows are drawn with their walls.
    let shown = shown.filter(|c| {
        let is_there = !c.loops.is_empty() || !c.ridges.is_empty();
        !c.category.is_hosted() && is_there
    });
    let mut shown: Vec<_> = shown.collect();
    // What is higher up covers what is lower, as a column does its footing.
    // Everything stands on the ground, however high it rises elsewhere.
    shown.sort_by(|a, b| {
        let top = |c: &PlanSlab| match c.category {
            Category::Topography => f64::NEG_INFINITY,
            _ => model.components()[&c.id].extent().1,
        };
        top(a).total_cmp(&top(b))
    });
    Ok(shown)
}

/// As much of a ramp, or of a string of a stair, as has its top below a cut.
/// Rails are thin, and go on as far as each length of them does.
fn below_cut(part: &Prism, cut: f64) -> Vec<Point2> {
    if part.tilt == (0.0, 0.0) || part.high - part.low < 100.0 {
        return part.outline.clone();
    }
    let under = |p: Point2| cut - part.high - part.rise_at(p);
    let mut kept = vec![];
    for (i, a) in part.outline.iter().enumerate() {
        let b = part.outline[(i + 1) % part.outline.len()];
        let (from, to) = (under(*a), under(b));
        if from >= 0.0 {
            kept.push(*a);
        }
        if from * to < 0.0 {
            let t = from / (from - to);
            kept.push(Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
        }
    }
    kept
}

/// Whether something in a plan is solid, and not just seen by its edges.
fn is_solid(slab: &PlanSlab) -> bool {
    !slab.category.is_slab()
        && !matches!(
            slab.category,
            Category::Shafts | Category::Topography | Category::Mass
        )
}

/// A grid line or section mark in a plan.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanLine {
    pub id: ElementId,
    pub category: Category,
    pub name: String,
    pub line: Line2,
    pub dashed: bool,
    /// Whether its name is at its start, and at its end.
    pub bubbles: [bool; 2],
    /// How far to its left they are, in millimetres on paper.
    pub elbows: [f64; 2],
    /// Its corners, if it is a section that jogs.
    pub path: Vec<Point2>,
    /// What it goes on to after `line`, if it is a grid that turns.
    pub more: Vec<Line2>,
    /// Whether it is the mark of an elevation, and `line` goes from that the way
    /// that it looks. How long that is depends on the scale.
    pub is_mark: bool,
}

impl PlanLine {
    /// The straight or curved lines that it is made of.
    pub fn sides(&self) -> Vec<Line2> {
        match self.path.len() {
            0 => [self.line]
                .into_iter()
                .chain(self.more.iter().copied())
                .collect(),
            _ => self
                .path
                .windows(2)
                .map(|w| Line2::new(w[0], w[1]))
                .filter(|l| l.length() > 0.1)
                .collect(),
        }
    }
}

/// Every grid, reference plane and section, which show in all plans, and the lines on this level
/// between its rooms, or between the areas of a scheme.
pub fn lines_on(doc: &Document, level: ElementId, scheme: Option<ElementId>) -> Vec<PlanLine> {
    let plan_line = |id, category, line| PlanLine {
        id,
        category,
        name: doc.name(id).unwrap_or_default().into(),
        line,
        dashed: true,
        bubbles: doc.grid_bubbles(id).unwrap_or([false, true]),
        elbows: doc.grid_elbows(id).unwrap_or_default(),
        path: vec![],
        more: vec![],
        is_mark: false,
    };
    let mut grids: Vec<PlanLine> = vec![];
    for (id, line) in doc.grids_shown() {
        match grids.last_mut().filter(|last| last.id == id) {
            Some(last) => last.more.push(line),
            None => grids.push(plan_line(id, Category::Grids, line)),
        }
    }
    let planes = doc.reference_planes().into_iter();
    let planes = planes.map(|(id, line)| plan_line(id, Category::ReferencePlanes, line));
    let sections = doc.sections().into_iter().filter_map(|id| {
        let (line, _) = doc.section_cut(id).ok()?;
        // Callouts of elevations and sections are shown on those.
        let path = Some(doc.section_path(id).ok()?).filter(|p| p.len() > 2);
        let place = doc.place_on_sheet(Placed::Section(id));
        let name = doc.name(id).unwrap_or_default();
        if let Some((at, (x, y))) = doc.elevation_mark(id) {
            let tip = Point2::new(at.x + x * 1000.0, at.y + y * 1000.0);
            return Some(PlanLine {
                name: place.unwrap_or_else(|| name.into()),
                is_mark: true,
                ..plan_line(id, Category::Sections, Line2::new(at, tip))
            });
        }
        Some(PlanLine {
            path: path.unwrap_or_default(),
            name: match place {
                Some(place) => format!("{name}, {place}"),
                None => name.into(),
            },
            ..plan_line(id, Category::Sections, line)
        })
    });
    let separators = doc.separators(level, scheme).into_iter();
    let separators = separators.map(|(id, line)| PlanLine {
        id,
        category: match scheme {
            Some(_) => Category::AreaBoundaries,
            None => Category::RoomSeparation,
        },
        name: String::new(),
        line,
        dashed: scheme.is_none(),
        bubbles: [false; 2],
        elbows: [0.0; 2],
        path: vec![],
        more: vec![],
        is_mark: false,
    });
    // Those on the land mean nothing among the areas of a scheme.
    let site = doc.site_lines(level).into_iter();
    let site = site.filter(|_| scheme.is_none());
    let site = site.map(|(id, category, line)| PlanLine {
        id,
        category,
        name: String::new(),
        line,
        dashed: true,
        bubbles: [false; 2],
        elbows: [0.0; 2],
        path: vec![],
        more: vec![],
        is_mark: false,
    });
    // Each of its sides in turn, from the bottom.
    let boxes = doc.scope_boxes().into_iter().filter(|_| scheme.is_none());
    let boxes = boxes.map(|(id, [a, b])| {
        let corners = [a, Point2::new(b.x, a.y), b, Point2::new(a.x, b.y), a];
        let mut sides = corners.windows(2).map(|w| Line2::new(w[0], w[1]));
        let first = sides.next().expect("a rectangle has sides");
        PlanLine {
            more: sides.collect(),
            ..plan_line(id, Category::ScopeBoxes, first)
        }
    });
    grids
        .into_iter()
        .chain(planes)
        .chain(boxes)
        .chain(sections)
        .chain(separators)
        .chain(site)
        .collect()
}

/// The model lines and the edges of solid text that a plan cut at a height shows, side by side. Those
/// that are upright in space can be no more than a point.
pub fn model_lines_on(
    doc: &Document,
    model: &BuildingModel,
    level: ElementId,
    cut_height: f64,
) -> Vec<PlanLine> {
    let Ok(bottom) = doc.elevation(level) else {
        return vec![];
    };
    let (low, high) = (bottom - DEPTH, bottom + cut_height);
    let shown = model.components().values();
    let (text, lines): (Vec<_>, Vec<_>) = shown
        .filter(|c| matches!(c.category, Category::Lines | Category::ModelText))
        .partition(|c| c.category == Category::ModelText);
    let text = text.into_iter().flat_map(|c| {
        // Of letters lying flat, only their tops, as the rest is under them.
        let flat = doc
            .plane_under(c.id)
            .and_then(|p| doc.surface(p).ok())
            .is_some_and(|s| s.is_flat());
        let least = if flat { c.extent().1 - 0.01 } else { f64::MIN };
        let sides = c.strokes.iter().filter(move |[(_, a), (_, b)]| {
            let (from, to) = (a.min(*b), a.max(*b));
            from >= least && from <= high && to >= low
        });
        sides.filter_map(move |[(a, _), (b, _)]| {
            let line = Line2::new(*a, *b);
            (line.length() >= 0.1).then(|| PlanLine {
                id: c.id,
                category: Category::ModelText,
                name: String::new(),
                line,
                dashed: false,
                bubbles: [false; 2],
                elbows: [0.0; 2],
                path: vec![],
                more: vec![],
                is_mark: false,
            })
        })
    });
    let lines = lines.into_iter().flat_map(|c| {
        let dashed = doc.model_line(c.id).is_ok_and(|l| l.dashed);
        let points = doc.model_line_points(c.id).unwrap_or_default();
        let sides: Vec<_> = points.windows(2).map(|w| [w[0], w[1]]).collect();
        let sides = sides
            .into_iter()
            .filter(move |[(_, a), (_, b)]| a.min(*b) <= high && a.max(*b) >= low);
        sides.filter_map(move |[(a, _), (b, _)]| {
            let line = Line2::new(a, b);
            (line.length() >= 1.0).then(|| PlanLine {
                id: c.id,
                category: Category::Lines,
                name: String::new(),
                line,
                dashed,
                bubbles: [false; 2],
                elbows: [0.0; 2],
                path: vec![],
                more: vec![],
                is_mark: false,
            })
        })
    });
    lines.chain(text).collect()
}

/// How far past its ends a reference plane can be snapped to.
const ENDLESS: f64 = 1e6;

/// Lines to snap to besides walls: grids, reference planes, and those of imported drawings near
/// the pointer. The nearest point of a scan is among them, as a line with no length.
pub(crate) fn guides(doc: &Document, level: Option<ElementId>, pointer: Pointer) -> Vec<Line2> {
    let mut lines: Vec<_> = doc.grids().into_iter().map(|(_, line)| line).collect();
    lines.extend(
        level
            .into_iter()
            .flat_map(|l| model_guides(doc, l, pointer)),
    );
    lines.extend(doc.reference_planes().into_iter().map(|(_, line)| {
        // They have no ends to speak of.
        let (x, y) = line.direction_at(0.0);
        let past = |p: Point2, by: f64| Point2::new(p.x + x * by, p.y + y * by);
        Line2::new(past(line.start, -ENDLESS), past(line.end, ENDLESS))
    }));
    lines.extend(level.map(|l| doc.beam_lines(l)).unwrap_or_default());
    lines.extend(level.map(|l| doc.run_lines(l)).unwrap_or_default());
    for drawing in level.map(|l| doc.drawings_on(l)).unwrap_or_default() {
        lines.extend(drawing.lines_near(pointer.at, pointer.reach));
    }
    let base = level.and_then(|l| doc.elevation(l).ok());
    for cloud in base.iter().flat_map(|_| doc.clouds()) {
        let cut = base.unwrap_or_default() + CUT_HEIGHT;
        let (low, high) = (cut - CLOUD_SLICE, cut + CLOUD_SLICE);
        // With no length, as it is only a place.
        let near = cloud.nearest(pointer.at, pointer.reach, low, high);
        lines.extend(near.map(|p| Line2::new(p, p)));
    }
    lines
}

/// Model lines near the pointer, if they are near a level too.
fn model_guides(doc: &Document, level: ElementId, pointer: Pointer) -> Vec<Line2> {
    let base = doc.elevation(level).unwrap_or_default();
    let mut found = vec![];
    for (id, line) in doc.model_lines() {
        // Those lying flat curve here as they do in their plane.
        if let Ok(Surface::Flat(z)) = doc.surface(&line.plane) {
            let near = |l: &Line2| {
                let at = vec(pointer.at);
                nearest_on(*l, at).distance(at) <= pointer.reach
            };
            if z >= base - DEPTH && z <= base + CUT_HEIGHT {
                found.extend(line.lines().into_iter().filter(near));
            }
            continue;
        }
        let points = doc.model_line_points(id).unwrap_or_default();
        let shown = |z: f64| z >= base - DEPTH && z <= base + CUT_HEIGHT;
        let sides = points
            .windows(2)
            .filter(|w| w.iter().any(|(_, z)| shown(*z)));
        let sides = sides.map(|w| Line2::new(w[0].0, w[1].0));
        found.extend(sides.filter(|line| {
            let at = vec(pointer.at);
            line.length() >= 1.0 && nearest_on(*line, at).distance(at) <= pointer.reach
        }));
    }
    found
}

/// How far below its level a plan still shows things, so that steps down in a
/// floor appear.
const DEPTH: f64 = 600.0;

/// Height above a level that its ceiling plan looks up from.
pub const CEILING_CUT: f64 = 2300.0;

/// Shafts that pass a range of heights, crossed through if they have four sides.
/// Shafts that reach between two heights. The holes that stairs make are left
/// out, as the stair shows there itself.
fn shafts_between<'a>(
    doc: &'a Document,
    shafts: &'a BTreeMap<ElementId, ShaftShape>,
    low: f64,
    high: f64,
) -> impl Iterator<Item = PlanSlab> + use<'a> {
    let is_shaft = |s: &&ShaftShape| doc.category(s.id) == Ok(Category::Shafts);
    let shown = shafts
        .values()
        .filter(is_shaft)
        .filter(move |s| s.through.is_none() && s.bottom <= high && s.top >= low);
    shown.map(plan_shaft)
}

/// The openings that are in some floors, ceilings or roofs alone.
fn openings_in<'a>(
    model: &'a BuildingModel,
    hosts: &[PlanSlab],
) -> impl Iterator<Item = PlanSlab> + use<'a> {
    let hosts: BTreeSet<_> = hosts.iter().map(|s| s.id).collect();
    let shafts = model.shafts().values();
    let shown = shafts.filter(move |s| s.through.is_some_and(|t| hosts.contains(&t.host)));
    shown.map(plan_shaft)
}

fn plan_shaft(s: &ShaftShape) -> PlanSlab {
    PlanSlab {
        id: s.id,
        category: Category::Shafts,
        loops: s.loops.clone(),
        ridges: s
            .loops
            .iter()
            .filter_map(|l| <[Point2; 4]>::try_from(l.clone()).ok())
            .flat_map(|[a, b, c, d]| [Line2::new(a, c), Line2::new(b, d)])
            .collect(),
        parts: vec![],
        ridge_parts: vec![],
    }
}

/// What a ceiling plan shows above its cut plane: the ceilings and shafts below
/// the next level up.
pub fn ceilings_on(
    doc: &Document,
    model: &BuildingModel,
    level: ElementId,
    cut_height: f64,
) -> Result<Vec<PlanSlab>> {
    let bottom = doc.elevation(level)?;
    let levels = doc.levels().into_iter();
    let above = levels.filter_map(|l| doc.elevation(l).ok().filter(|z| *z > bottom + 1.0));
    let top = above.fold(f64::INFINITY, f64::min);
    let overhead = |s: &SlabShape| matches!(s.category, Category::Ceilings | Category::Soffits);
    let ceilings = model.slabs().values();
    let ceilings = ceilings.filter(|s| overhead(s) && s.bottom >= bottom && s.bottom < top);
    let ceilings: Vec<_> = ceilings.map(plan_slab).collect();
    let cut = bottom + cut_height;
    let openings = openings_in(model, &ceilings);
    Ok(ceilings
        .into_iter()
        .chain(openings)
        .chain(shafts_between(doc, model.shafts(), cut, cut))
        .collect())
}

fn plan_slab(s: &SlabShape) -> PlanSlab {
    PlanSlab {
        id: s.id,
        category: s.category,
        loops: s.top_loops(),
        ridges: s.ridges(),
        parts: vec![],
        ridge_parts: vec![],
    }
}

/// Floors, and any ceilings or roofs, between just under `level` and the cut
/// plane above it.
pub fn slabs_on(
    doc: &Document,
    model: &BuildingModel,
    level: ElementId,
    cut_height: f64,
) -> Result<Vec<PlanSlab>> {
    let bottom = doc.elevation(level)?;
    let shown = model
        .slabs()
        .values()
        .filter(|s| s.bottom <= bottom + cut_height && s.top >= bottom - DEPTH);
    let shafts = shafts_between(doc, model.shafts(), bottom, bottom + cut_height);
    let shown: Vec<_> = shown.map(plan_slab).collect();
    let openings = openings_in(model, &shown);
    Ok(shown.into_iter().chain(openings).chain(shafts).collect())
}

/// Everything under `at`, or within `tolerance` of it, in the order that
/// pressing Tab should go through them: doors and windows, then walls, then
/// grids and sections, then the edges of floors.
pub fn pick_all(
    walls: &[PlanWall],
    slabs: &[PlanSlab],
    lines: &[PlanLine],
    at: Point2,
    tolerance: f64,
) -> Vec<ElementId> {
    let under = cut_openings(walls).filter(|o| contains(&o.outline(), vec(at)));
    let mut found: Vec<_> = under.map(|o| o.id).collect();
    found.reverse();
    found.extend(walls_near(walls, at, tolerance));
    let near = |l: &&PlanLine| {
        let mut sides = l.sides().into_iter();
        sides.any(|l| nearest_on(l, vec(at)).distance(vec(at)) <= tolerance)
    };
    found.extend(lines.iter().filter(near).map(|l| l.id));
    let on = |s: &&PlanSlab| is_solid(s) && s.loops.iter().any(|l| contains(l, vec(at)));
    found.extend(slabs.iter().rev().filter(on).map(|s| s.id));
    let slabs = slabs.iter().filter(|s| !on(s));
    let gap = |slab: &PlanSlab| {
        let edges = slab.loops.iter().flat_map(|l| edges(l));
        let gaps = edges.map(|e| nearest_on(e, vec(at)).distance(vec(at)));
        gaps.fold(f64::INFINITY, f64::min)
    };
    let mut near: Vec<_> = slabs.map(|s| (gap(s), s.id)).collect();
    near.retain(|(gap, _)| *gap <= tolerance);
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    found.extend(near.into_iter().map(|(_, id)| id));
    found
}

/// Floors, roofs and the like with `at` anywhere within them, the newest first.
pub fn faces_at(slabs: &[PlanSlab], at: Point2) -> Vec<ElementId> {
    let within = |s: &&PlanSlab| {
        // Inside an odd number of loops is not in a hole.
        let loops = s.loops.iter().filter(|l| contains(l, vec(at)));
        loops.count() % 2 == 1
    };
    slabs.iter().rev().filter(within).map(|s| s.id).collect()
}

/// The wall under `at`, or failing that the nearest within `tolerance`.
pub(crate) fn pick_wall(walls: &[PlanWall], at: Point2, tolerance: f64) -> Option<ElementId> {
    walls_near(walls, at, tolerance).first().copied()
}

/// Walls under `at` or within `tolerance`, the best match first. Points in a
/// doorway count as under its wall.
fn walls_near(walls: &[PlanWall], at: Point2, tolerance: f64) -> Vec<ElementId> {
    let at = vec(at);
    let mut near: Vec<_> = walls
        .iter()
        .map(|wall| {
            // Beside a window is still beside the wall.
            let openings = wall.openings.iter().flat_map(|o| {
                let [a, b, c, d] = o.outline();
                [Line2::new(a, b), Line2::new(c, d)]
            });
            let edges = wall.edges().chain(openings);
            let gaps = edges.map(|e| nearest_on(e, at).distance(at));
            let gap = gaps.fold(f64::INFINITY, f64::min);
            let mut openings = wall.openings.iter();
            let inside = wall.contains(at) || openings.any(|o| contains(&o.outline(), at));
            (if inside { 0.0 } else { gap }, wall)
        })
        .filter(|(gap, _)| *gap <= tolerance)
        .collect();
    // Where walls overlap, a cut one is drawn on top, and then the newest.
    near.sort_by(|(a, x), (b, y)| {
        (a.total_cmp(b))
            .then(y.is_cut.cmp(&x.is_cut))
            .then(y.id.cmp(&x.id))
    });
    near.into_iter().map(|(_, wall)| wall.id).collect()
}

/// Everything caught by a box: entirely inside it, or also `crossing` its edge.
pub fn elements_in(
    walls: &[PlanWall],
    slabs: &[PlanSlab],
    lines: &[PlanLine],
    a: Point2,
    b: Point2,
    crossing: bool,
) -> Vec<ElementId> {
    let (low, high) = (vec(a).min(vec(b)), vec(a).max(vec(b)));
    let inside = |p: &Point2| vec(*p).cmpge(low).all() && vec(*p).cmple(high).all();
    let caught = |outline: &[Point2]| {
        if crossing {
            edges(outline).any(|e| meets_box(vec(e.start), vec(e.end), low, high))
                || contains(outline, (low + high) / 2.0)
        } else {
            outline.iter().all(inside)
        }
    };
    let whole = walls.iter().filter(|w| {
        let mut outlines = w.outlines.iter();
        if crossing {
            outlines.any(|o| caught(o))
        } else {
            !w.outlines.is_empty() && outlines.all(|o| caught(o))
        }
    });
    let openings = cut_openings(walls).filter(|o| caught(&o.outline()));
    let floors = slabs.iter().filter(|s| {
        let mut loops = s.loops.iter();
        if crossing {
            // Only the edges count, or every box inside a room would take the floor.
            loops.any(|l| edges(l).any(|e| meets_box(vec(e.start), vec(e.end), low, high)))
        } else {
            loops.all(|l| caught(l))
        }
    });
    let lines = lines.iter().filter(|l| {
        if crossing {
            let mut sides = l.sides().into_iter();
            sides.any(|l| meets_box(vec(l.start), vec(l.end), low, high))
        } else {
            let mut sides = l.sides().into_iter();
            sides.all(|l| inside(&l.start) && inside(&l.end))
        }
    });
    let walls = whole.map(|w| w.id).chain(openings.map(|o| o.id));
    let rest = lines.map(|l| l.id).chain(floors.map(|s| s.id));
    walls.chain(rest).collect()
}

/// Whether a segment passes through a box, by clipping it to each side in turn.
fn meets_box(start: DVec2, end: DVec2, low: DVec2, high: DVec2) -> bool {
    let side = end - start;
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for axis in 0..2 {
        if side[axis] == 0.0 {
            if start[axis] < low[axis] || start[axis] > high[axis] {
                return false;
            }
            continue;
        }
        let a = (low[axis] - start[axis]) / side[axis];
        let b = (high[axis] - start[axis]) / side[axis];
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far
}
