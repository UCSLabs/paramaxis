//! The grid lines, mullions and panels of a curtain wall: even ones that its
//! type lays out, or those that were put there by hand.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::Shape;
use crate::slab::signed_area;
use crate::stair::{STEEL, prism};
use crate::{
    Category, Color, ComponentShape, CurtainGrid, Document, ElementId, Error, Loop, Point2, Prism,
    Result, Transaction, WallShape,
};

/// The least between two grid lines, or between one and an edge.
pub const CLOSEST: f64 = 100.0;
/// Past any wall, so that what is said of the last of something goes on being
/// so when the wall is made longer.
const FAR: f64 = 1.0e6;
/// Left between panels that meet without a mullion.
const JOINT: f64 = 10.0;

const BOARD: Color = Color {
    r: 196,
    g: 200,
    b: 204,
};

/// How a wall looks if no material says.
const PLAIN: (Color, crate::Texture) = (crate::slant::BODY, crate::Texture::Plaster);

/// What fills a hole between grid lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Panel {
    #[default]
    Glass,
    Solid,
    Empty,
    /// As thick as a wall of some type, and what that is made of.
    Wall(ElementId),
}

/// What the panels of a curtain wall that are of wall types are: how thick they
/// are, and their layers.
pub type Fillings = std::collections::BTreeMap<ElementId, (f64, crate::Layers)>;

impl Panel {
    /// Those that need no wall type.
    pub const ALL: [Self; 3] = [Self::Glass, Self::Solid, Self::Empty];

    pub fn name(self) -> &'static str {
        match self {
            Self::Glass => "Glass",
            Self::Solid => "Solid",
            Self::Empty => "Empty",
            Self::Wall(_) => "Wall",
        }
    }
}

/// What is along a grid line, between two that cross it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bar {
    #[default]
    Mullion,
    /// Panels meet there without one.
    Joint,
    /// The line does not go there, and the panel goes on across it.
    Gone,
}

/// One of the edges of a curtain wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rim {
    Start,
    End,
    Foot,
    Top,
}

impl Rim {
    pub const ALL: [Self; 4] = [Self::Start, Self::End, Self::Foot, Self::Top];

    /// The one that a grid line going one way would be, at the first or the
    /// last place.
    fn of(way: Way, first: bool) -> Self {
        match (way, first) {
            (Way::Upright, true) => Self::Start,
            (Way::Upright, false) => Self::End,
            (Way::Level, true) => Self::Foot,
            (Way::Level, false) => Self::Top,
        }
    }
}

/// Which way a grid line goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Upright,
    Level,
}

impl Way {
    pub fn other(self) -> Self {
        match self {
            Self::Upright => Self::Level,
            Self::Level => Self::Upright,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridLine {
    /// From the start of the wall, or up from its foot.
    pub at: f64,
    /// Where it has something other than a mullion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bars: Vec<([f64; 2], Bar)>,
}

impl GridLine {
    pub fn new(at: f64) -> Self {
        Self { at, bars: vec![] }
    }

    /// What is there, so far along it.
    pub fn bar(&self, along: f64) -> Bar {
        let mut bars = self.bars.iter();
        let found = bars.find(|([from, to], _)| (*from..*to).contains(&along));
        found.map_or(Bar::Mullion, |(_, bar)| *bar)
    }

    fn set([from, to]: [f64; 2], bar: Bar, bars: &mut Vec<([f64; 2], Bar)>) {
        let parts = bars.iter().flat_map(|([a, b], old)| {
            let before = [*a, b.min(from)];
            let after = [a.max(to), *b];
            [before, after]
                .into_iter()
                .filter(|[a, b]| b - a > 1e-6)
                .map(|part| (part, *old))
        });
        *bars = parts.collect();
        if bar != Bar::Mullion {
            bars.push(([from, to], bar));
        }
    }
}

/// The grid of one curtain wall, put there by hand.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Glazing {
    upright: Vec<GridLine>,
    level: Vec<GridLine>,
    /// What is not glass, by a place on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    panels: Vec<(Point2, Panel)>,
    /// The edges without mullions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bare: Vec<Rim>,
}

/// What is between two neighbouring lines each way, and whatever it is one
/// with: the columns and rows of them.
type Cells = Vec<(usize, usize)>;

impl Glazing {
    fn even(size: Point2, grid: &CurtainGrid) -> Self {
        let lines = |size: f64, most: f64| {
            let count = (size / most - 1e-6).ceil().max(1.0);
            let lines = (1..count as u32).map(|i| GridLine::new(size / count * f64::from(i)));
            lines.collect()
        };
        Self {
            upright: lines(size.x, grid.width),
            level: lines(size.y, grid.height),
            panels: vec![],
            bare: vec![],
        }
    }

    /// Whether an edge has no mullion.
    pub fn is_bare(&self, rim: Rim) -> bool {
        self.bare.contains(&rim)
    }

    /// Takes the mullion off an edge, or puts it back.
    pub fn set_bare(&mut self, rim: Rim, bare: bool) {
        self.bare.retain(|r| *r != rim);
        if bare {
            self.bare.push(rim);
            self.bare.sort();
        }
    }

    /// The edge nearest to a place, and how far off it is.
    pub fn nearest_rim(size: Point2, p: Point2) -> (Rim, f64) {
        let off = [p.x, size.x - p.x, p.y, size.y - p.y].map(f64::abs);
        let all = Rim::ALL.into_iter().zip(off);
        all.min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((Rim::Start, f64::MAX))
    }

    /// Every panel that is not glass, by a place on it.
    pub fn panels(&self) -> &[(Point2, Panel)] {
        &self.panels
    }

    /// The wall types that its panels are of.
    pub fn wall_types(&self) -> impl Iterator<Item = ElementId> {
        self.panels.iter().filter_map(|(_, panel)| match panel {
            Panel::Wall(id) => Some(*id),
            _ => None,
        })
    }

    /// Goes back to glass where panels were of types that are gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        self.panels
            .retain(|(_, panel)| !matches!(panel, Panel::Wall(id) if gone(*id)));
    }

    pub fn lines(&self, way: Way) -> &[GridLine] {
        match way {
            Way::Upright => &self.upright,
            Way::Level => &self.level,
        }
    }

    fn lines_mut(&mut self, way: Way) -> &mut Vec<GridLine> {
        match way {
            Way::Upright => &mut self.upright,
            Way::Level => &mut self.level,
        }
    }

    /// Those of the lines that are on a wall of this size.
    fn within(&self, size: Point2, way: Way) -> impl Iterator<Item = &GridLine> {
        let most = reach(size, way) - 1.0;
        let lines = self.lines(way).iter();
        lines.filter(move |l| l.at > 1.0 && l.at < most)
    }

    /// The edges of the wall with the lines between them.
    fn stops(&self, size: Point2, way: Way) -> Vec<f64> {
        let lines = self.within(size, way).map(|l| l.at);
        let all = std::iter::once(0.0).chain(lines);
        all.chain([reach(size, way)]).collect()
    }

    /// The line nearest to a place, where there is one, and how far off.
    pub fn nearest(&self, size: Point2, way: Way, p: Point2) -> Option<(f64, f64)> {
        let at = across(p, way);
        let lines = self.within(size, way).map(|l| (l.at, (l.at - at).abs()));
        lines.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// What is between the lines either side of a place: where they are.
    pub fn between(&self, size: Point2, way: Way, at: f64) -> [f64; 2] {
        let stops = self.stops(size, way);
        let i = stops
            .partition_point(|s| *s <= at)
            .clamp(1, stops.len() - 1);
        [stops[i - 1], stops[i]]
    }

    /// The same, going on past the edges of the wall.
    fn segment(&self, size: Point2, way: Way, at: f64) -> [f64; 2] {
        let [from, to] = self.between(size, way, at);
        let from = if from <= 0.0 { -FAR } else { from };
        let to = if to >= reach(size, way) { FAR } else { to };
        [from, to]
    }

    /// Whether a line can go somewhere, with `but` out of the way.
    pub fn has_room(&self, size: Point2, way: Way, at: f64, but: Option<f64>) -> bool {
        let stops = self.stops(size, way).into_iter();
        let mut others = stops.filter(|s| but.is_none_or(|but| (s - but).abs() > 1e-6));
        at > 0.0 && at < reach(size, way) && others.all(|s| (s - at).abs() >= CLOSEST - 1e-6)
    }

    fn find(&mut self, way: Way, at: f64) -> Result<&mut GridLine> {
        let mut lines = self.lines_mut(way).iter_mut();
        let found = lines.find(|l| (l.at - at).abs() < 0.5);
        found.ok_or_else(|| Error::InvalidValue("there is no grid line there".into()))
    }

    /// Adds a line, or only the part of one that `only` is beside.
    pub fn add(&mut self, size: Point2, way: Way, at: f64, only: Option<f64>) -> Result<()> {
        if !at.is_finite() || !self.has_room(size, way, at, None) {
            return Err(no_room());
        }
        let mut line = GridLine::new(at);
        if let Some(only) = only {
            let part = self.segment(size, way.other(), only);
            line.bars = vec![([-FAR, FAR], Bar::Gone)];
            GridLine::set(part, Bar::Mullion, &mut line.bars);
        }
        let lines = self.lines_mut(way);
        lines.push(line);
        lines.sort_by(|a, b| a.at.total_cmp(&b.at));
        Ok(())
    }

    /// Puts lines at these places in place of all that go the same way.
    pub fn set_lines(&mut self, size: Point2, way: Way, at: &[f64]) -> Result<()> {
        self.lines_mut(way).clear();
        at.iter().try_for_each(|at| self.add(size, way, *at, None))
    }

    pub fn remove(&mut self, way: Way, at: f64) -> Result<()> {
        let at = self.find(way, at)?.at;
        self.lines_mut(way).retain(|l| l.at != at);
        Ok(())
    }

    /// Moves a line. What is said of either side of it goes along.
    pub fn slide(&mut self, size: Point2, way: Way, from: f64, to: f64) -> Result<()> {
        let from = self.find(way, from)?.at;
        let stops = self.stops(size, way);
        let i = stops.iter().position(|s| *s == from).ok_or_else(no_room)?;
        let (low, high) = (stops[i - 1], stops[i + 1]);
        if !to.is_finite() || to < low + CLOSEST - 1e-6 || to > high - CLOSEST + 1e-6 {
            return Err(no_room());
        }
        let moved = |v: f64| match v {
            v if v <= low || v >= high => v,
            v if v <= from => low + (v - low) * (to - low) / (from - low),
            v => to + (v - from) * (high - to) / (high - from),
        };
        self.find(way, from)?.at = to;
        self.reckon(way, moved);
        Ok(())
    }

    /// Puts places along one way somewhere else, but not the lines.
    fn reckon(&mut self, way: Way, moved: impl Fn(f64) -> f64) {
        for line in self.lines_mut(way.other()) {
            for ([from, to], _) in &mut line.bars {
                let on = |v: f64| if v.abs() >= FAR { v } else { moved(v) };
                (*from, *to) = (on(*from), on(*to));
            }
        }
        for (p, _) in &mut self.panels {
            match way {
                Way::Upright => p.x = moved(p.x),
                Way::Level => p.y = moved(p.y),
            }
        }
    }

    /// For a wall whose start is `by` further along than it was.
    pub(crate) fn shift(&mut self, by: f64) {
        self.upright.iter_mut().for_each(|l| l.at -= by);
        self.reckon(Way::Upright, |v| v - by);
    }

    /// For a wall that is made that many times as long.
    pub(crate) fn stretch(&mut self, by: f64) {
        self.upright.iter_mut().for_each(|l| l.at *= by);
        self.reckon(Way::Upright, |v| v * by);
    }

    /// Says what is along a line, or along the part of it that `only` is beside.
    pub fn set_bar(
        &mut self,
        size: Point2,
        (way, at): (Way, f64),
        only: Option<f64>,
        bar: Bar,
    ) -> Result<()> {
        let part = only.map_or([-FAR, FAR], |only| self.segment(size, way.other(), only));
        GridLine::set(part, bar, &mut self.find(way, at)?.bars);
        Ok(())
    }

    /// Puts mullions wherever there are lines without.
    pub fn fill_bars(&mut self) {
        for line in self.upright.iter_mut().chain(&mut self.level) {
            line.bars.retain(|(_, bar)| *bar == Bar::Gone);
        }
    }

    /// The cells that are one with a cell, in order.
    fn joined(&self, [xs, ys]: [&[f64]; 2], from: (usize, usize)) -> Cells {
        let middle = |stops: &[f64], i: usize| (stops[i] + stops[i + 1]) / 2.0;
        let gone = |way: Way, at: f64, along: f64| {
            let line = self.lines(way).iter().find(|l| l.at == at);
            line.is_some_and(|l| l.bar(along) == Bar::Gone)
        };
        let (columns, rows) = (xs.len() - 1, ys.len() - 1);
        let mut found = vec![from];
        let mut next = 0;
        while let Some(&(i, j)) = found.get(next) {
            next += 1;
            let (x, y) = (middle(xs, i), middle(ys, j));
            let mut to = vec![];
            if i > 0 && gone(Way::Upright, xs[i], y) {
                to.push((i - 1, j));
            }
            if i + 1 < columns && gone(Way::Upright, xs[i + 1], y) {
                to.push((i + 1, j));
            }
            if j > 0 && gone(Way::Level, ys[j], x) {
                to.push((i, j - 1));
            }
            if j + 1 < rows && gone(Way::Level, ys[j + 1], x) {
                to.push((i, j + 1));
            }
            to.retain(|cell| !found.contains(cell));
            found.extend(to);
        }
        found.sort_unstable();
        found
    }

    fn cell_at([xs, ys]: [&[f64]; 2], p: Point2) -> Option<(usize, usize)> {
        let within = |stops: &[f64], v: f64| {
            let i = stops.partition_point(|s| *s <= v);
            (i > 0 && i < stops.len()).then(|| i - 1)
        };
        Some((within(xs, p.x)?, within(ys, p.y)?))
    }

    fn panel_of(&self, stops: [&[f64]; 2], cells: &Cells) -> Panel {
        let mut panels = self.panels.iter();
        let found =
            panels.find(|(p, _)| Self::cell_at(stops, *p).is_some_and(|c| cells.contains(&c)));
        found.map_or(Panel::Glass, |(_, panel)| *panel)
    }

    /// The panel at a place, and the corners of each piece of it.
    pub fn panel_at(&self, size: Point2, p: Point2) -> Option<(Panel, Vec<[Point2; 2]>)> {
        let (xs, ys) = (self.stops(size, Way::Upright), self.stops(size, Way::Level));
        let stops = [&xs[..], &ys[..]];
        let cells = self.joined(stops, Self::cell_at(stops, p)?);
        let corners =
            |(i, j): (usize, usize)| [Point2::new(xs[i], ys[j]), Point2::new(xs[i + 1], ys[j + 1])];
        let kind = self.panel_of(stops, &cells);
        Some((kind, cells.into_iter().map(corners).collect()))
    }

    pub fn set_panel(&mut self, size: Point2, p: Point2, panel: Panel) -> Result<()> {
        let Some((_, pieces)) = self.panel_at(size, p) else {
            return Err(Error::InvalidValue("there is no panel there".into()));
        };
        let is_on = |p: &Point2| {
            let mut pieces = pieces.iter();
            pieces.any(|[a, b]| p.x >= a.x && p.x < b.x && p.y >= a.y && p.y < b.y)
        };
        self.panels.retain(|(p, _)| !is_on(p));
        if panel != Panel::Glass {
            let [a, b] = pieces[0];
            let middle = Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            self.panels.push((middle, panel));
        }
        Ok(())
    }

    pub(crate) fn check(&self) -> Result<()> {
        let lines = || self.upright.iter().chain(&self.level);
        let bars = lines().flat_map(|l| l.bars.iter().flat_map(|(part, _)| *part));
        let panels = self.panels.iter().flat_map(|(p, _)| [p.x, p.y]);
        let mut all = lines().map(|l| l.at).chain(bars).chain(panels);
        let rising = |l: &[GridLine]| l.windows(2).all(|w| w[0].at < w[1].at);
        if all.all(f64::is_finite) && rising(&self.upright) && rising(&self.level) {
            return Ok(());
        }
        Err(Error::InvalidValue(
            "a curtain wall's grid is mixed up".into(),
        ))
    }
}

fn reach(size: Point2, way: Way) -> f64 {
    match way {
        Way::Upright => size.x,
        Way::Level => size.y,
    }
}

/// Where a place is, as a line that goes one way would be.
fn across(p: Point2, way: Way) -> f64 {
    match way {
        Way::Upright => p.x,
        Way::Level => p.y,
    }
}

fn no_room() -> Error {
    Error::InvalidValue(format!(
        "grid lines have to be {CLOSEST} mm apart and within the wall"
    ))
}

/// What is left of a piece, from one place to another along the wall and from
/// one height to another, around the openings in it.
fn around(piece: [f64; 4], holes: &[[f64; 4]], least: f64) -> Vec<[f64; 4]> {
    let mut left = vec![piece];
    for [from, to, low, high] in holes {
        left = left
            .into_iter()
            .flat_map(|[a, b, c, d]| {
                let (from, to) = (from.clamp(a, b), to.clamp(a, b));
                let (low, high) = (low.clamp(c, d), high.clamp(c, d));
                if to - from < 1e-6 || high - low < 1e-6 {
                    return vec![[a, b, c, d]];
                }
                let sides = [[a, from, c, d], [to, b, c, d]];
                let ends = [[from, to, c, low], [from, to, high, d]];
                let all = sides.into_iter().chain(ends);
                // Slivers beside a door are its frame.
                all.filter(|[a, b, c, d]| b - a >= least && d - c >= least)
                    .collect()
            })
            .collect();
    }
    left
}

/// The mullions and panels that a curtain wall is made of.
/// `frame` is what its mullions are made of, if not steel.
pub(crate) fn curtain(
    id: ElementId,
    wall: &WallShape,
    grid: &CurtainGrid,
    frame: Option<crate::Coat>,
) -> ComponentShape {
    let look = frame.map(|c| c.texture);
    let frame = frame.map_or(STEEL, |c| c.color);
    let g = &wall.geometry;
    let size = Point2::new(g.length(), wall.highest() - g.base_elevation);
    let even = wall.glazing.is_none();
    let glazing = match &wall.glazing {
        Some(glazing) => (**glazing).clone(),
        None => Glazing::even(size, grid),
    };
    let (xs, ys) = (
        glazing.stops(size, Way::Upright),
        glazing.stops(size, Way::Level),
    );
    let (columns, rows) = (xs.len() - 1, ys.len() - 1);
    let half = grid.mullion / 2.0;
    // How high a place is. Even rows are squeezed under a sloping roof, but
    // those put by hand keep level and are cut off.
    let rise = |from: usize, to: usize, y: f64| {
        let reach = || from..=to;
        let top = reach().map(|i| wall.top_at(xs[i])).fold(f64::MAX, f64::min);
        let foot = reach()
            .map(|i| wall.foot_at(xs[i]))
            .fold(f64::MIN, f64::max);
        match even {
            true => foot + (top - foot) * y / size.y,
            false if y <= 0.0 => foot,
            false if y >= size.y => top,
            false => (g.base_elevation + y).min(top).max(foot),
        }
    };
    let middle = |stops: &[f64], i: usize| (stops[i] + stops[i + 1]) / 2.0;
    // The edges of the wall have mullions unless they are bare.
    let bar = |way: Way, stops: &[f64], i: usize, along: f64| {
        if i == 0 || i + 1 == stops.len() {
            return match glazing.is_bare(Rim::of(way, i == 0)) {
                true => Bar::Joint,
                false => Bar::Mullion,
            };
        }
        let line = glazing.lines(way).iter().find(|l| l.at == stops[i]);
        line.map_or(Bar::Mullion, |l| l.bar(along))
    };
    let upright = |i: usize, j: usize| bar(Way::Upright, &xs, i, middle(&ys, j));
    let level = |j: usize, i: usize| bar(Way::Level, &ys, j, middle(&xs, i));

    let part = |from: f64, to: f64, depth: [f64; 2]| -> Loop {
        let corner = |along: f64, t: f64| {
            let [a, b] = wall.across(along.clamp(0.0, size.x));
            Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
        };
        let mut outline = vec![
            corner(from, depth[0]),
            corner(to, depth[0]),
            corner(to, depth[1]),
            corner(from, depth[1]),
        ];
        if signed_area(&outline) < 0.0 {
            outline.reverse();
        }
        outline
    };
    let holes = wall.openings().iter();
    let holes: Vec<_> = holes.map(|o| [o.from, o.to, o.bottom, o.top]).collect();
    let mut prisms: Vec<Prism> = vec![];
    let add =
        |prisms: &mut Vec<Prism>, piece: [f64; 4], depth: [f64; 2], color: Color, least: f64| {
            let [from, to, low, high] = piece;
            if to - from < 1.0 || high - low < 1.0 {
                return;
            }
            for [from, to, low, high] in around(piece, &holes, least) {
                let mut made = prism(part(from, to, depth), low, high, color);
                if let Some(look) = look.filter(|_| color == frame) {
                    made.texture = look;
                }
                prisms.push(made);
            }
        };
    let least = half.max(1.0);

    for (i, x) in xs.iter().copied().enumerate() {
        let (from, to) = ((x - half).max(0.0), (x + half).min(size.x));
        let mut j = 0;
        while j < rows {
            if upright(i, j) != Bar::Mullion {
                j += 1;
                continue;
            }
            let start = j;
            while j < rows && upright(i, j) == Bar::Mullion {
                j += 1;
            }
            // As far as the far side of a level one that it stops at.
            let low = rise(i, i, ys[start]) - if start == 0 { 0.0 } else { half };
            let high = rise(i, i, ys[j]) + if j == rows { 0.0 } else { half };
            let top = wall.top_at(x);
            add(
                &mut prisms,
                [from, to, low.min(top), high.min(top)],
                [0.0, 1.0],
                frame,
                least,
            );
        }
    }
    for i in 0..columns {
        for (j, y) in ys.iter().copied().enumerate() {
            if level(j, i) != Bar::Mullion {
                continue;
            }
            // Up to the uprights, or on to the next where there are none.
            let beside = |i: usize| {
                let rows = [j.checked_sub(1), Some(j).filter(|j| *j < rows)];
                let mut rows = rows.into_iter().flatten();
                if rows.any(|j| upright(i, j) == Bar::Mullion) {
                    half
                } else {
                    0.0
                }
            };
            let (from, to) = (xs[i] + beside(i), xs[i + 1] - beside(i + 1));
            let (foot, top) = (rise(i, i + 1, 0.0), rise(i, i + 1, size.y));
            let at = rise(i, i + 1, y);
            let (low, high) = match j {
                0 => (at, at + grid.mullion),
                _ if j == rows => (at - grid.mullion, at),
                _ => (at - half, at + half),
            };
            // One put by hand may be above the roof here.
            let there = j == 0 || j == rows || at > foot + half && at < top - half;
            if there {
                add(
                    &mut prisms,
                    [from, to, low.max(foot), high.min(top)],
                    [0.0, 1.0],
                    frame,
                    least,
                );
            }
        }
    }

    let stops = [&xs[..], &ys[..]];
    let mut done = std::collections::BTreeSet::new();
    for cell in (0..columns).flat_map(|i| (0..rows).map(move |j| (i, j))) {
        if done.contains(&cell) {
            continue;
        }
        let cells = glazing.joined(stops, cell);
        done.extend(cells.iter().copied());
        let (mut coats, mut texture) = ([None; 2], None);
        let (depth, color) = match glazing.panel_of(stops, &cells) {
            Panel::Glass => ([0.4, 0.6], Color::GLASS),
            Panel::Solid => ([0.3, 0.7], BOARD),
            Panel::Empty => continue,
            Panel::Wall(id) => match wall.fillings.get(&id) {
                Some((thickness, layers)) => {
                    // In the middle of the wall, and out past it if thicker.
                    let half = thickness / g.width / 2.0;
                    coats = crate::material::coats(layers);
                    let (color, look) = coats[0].map_or(PLAIN, |c| (c.color, c.texture));
                    texture = Some(look);
                    ([0.5 - half, 0.5 + half], color)
                }
                None => ([0.3, 0.7], BOARD),
            },
        };
        let first = prisms.len();
        let (a, b) = (cells[0], cells[cells.len() - 1]);
        let low = cells.iter().map(|c| c.1).min().unwrap_or(a.1);
        let high = cells.iter().map(|c| c.1).max().unwrap_or(b.1);
        let whole = (b.0 - a.0 + 1) * (high - low + 1) == cells.len();
        let blocks = match whole {
            true => vec![[a.0, b.0, low, high]],
            false => cells.iter().map(|(i, j)| [*i, *i, *j, *j]).collect(),
        };
        for [i, k, j, l] in blocks {
            let inset = |bar: Bar| match bar {
                Bar::Mullion => half,
                Bar::Joint => JOINT / 2.0,
                Bar::Gone => 0.0,
            };
            let from = xs[i] + inset(upright(i, j));
            let to = xs[k + 1] - inset(upright(k + 1, j));
            let rim = |rim: Rim| match glazing.is_bare(rim) {
                true => JOINT / 2.0,
                false => grid.mullion,
            };
            let foot = rise(i, k + 1, 0.0) + rim(Rim::Foot);
            let top = rise(i, k + 1, size.y) - rim(Rim::Top);
            let low = (rise(i, k + 1, ys[j]) + inset(level(j, i))).max(foot);
            let high = (rise(i, k + 1, ys[l + 1]) - inset(level(l + 1, i))).min(top);
            add(
                &mut prisms,
                [from, to, low, high],
                depth,
                color,
                grid.mullion,
            );
        }
        for made in &mut prisms[first..] {
            if let Some(texture) = texture {
                made.texture = texture;
            }
            if coats[0] != coats[1] && !g.centerline.is_arc() {
                // The sides towards the interior look like the last layer.
                let (x, y) = wall.normal();
                let (color, texture) = coats[1].map_or(PLAIN, |c| (c.color, c.texture));
                made.inside = Some(crate::Inside {
                    way: (-x, -y),
                    color,
                    texture,
                });
            }
        }
    }
    ComponentShape {
        id,
        category: Category::Walls,
        position: g.location_line.start,
        prisms,
        symbol: vec![],
        strokes: vec![],
        lines: vec![],
        cloud: None,
    }
}

impl Document {
    /// How long a curtain wall is, and how high from its foot.
    pub fn curtain_size(&self, wall: ElementId) -> Result<Point2> {
        if self.curtain_grid(self.type_of(wall)?).is_none() {
            return Err(wrong_kind(wall, "curtain wall"));
        }
        let shape = self.wall_shape(wall)?;
        let g = shape.geometry;
        Ok(Point2::new(g.length(), shape.highest() - g.base_elevation))
    }

    /// The grid of a curtain wall, whether its type laid it out or a person did.
    pub fn glazing(&self, wall: ElementId) -> Result<Glazing> {
        let size = self.curtain_size(wall)?;
        let grid = self.curtain_grid(self.type_of(wall)?);
        Ok(match (&self.wall(wall)?.glazing, grid) {
            (Some(glazing), _) => (**glazing).clone(),
            (None, Some(grid)) => Glazing::even(size, &grid),
            (None, None) => Glazing::default(),
        })
    }

    /// What the wall types of a grid's panels are like.
    pub(crate) fn fillings(&self, glazing: Option<&Glazing>) -> Fillings {
        let types = glazing.into_iter().flat_map(Glazing::wall_types);
        let each = types.filter_map(|id| {
            let width = self.structure(id).ok()?.width();
            Some((id, (width, self.made_of(id))))
        });
        each.collect()
    }

    /// Whether every panel of a wall type has one that can be a panel.
    pub(crate) fn check_panels(&self, glazing: &Glazing) -> Result<()> {
        for id in glazing.wall_types() {
            self.wall_structure(id)?;
            if self.curtain_grid(id).is_some() {
                return Err(Error::InvalidValue(
                    "a panel cannot be a curtain wall itself".into(),
                ));
            }
        }
        Ok(())
    }

    /// Whether a wall's grid was changed by hand, and no longer goes by its type.
    pub fn has_own_grid(&self, wall: ElementId) -> bool {
        let is_curtain = |t| self.curtain_grid(t).is_some();
        self.type_of(wall).is_ok_and(is_curtain)
            && self.wall(wall).is_ok_and(|w| w.glazing.is_some())
    }
}

impl Transaction<'_> {
    /// Changes the grid of one curtain wall by hand, given its length and
    /// height. From then on it no longer goes by the sizes of its type.
    pub fn edit_glazing(
        &mut self,
        wall: ElementId,
        edit: impl FnOnce(&mut Glazing, Point2) -> Result<()>,
    ) -> Result<()> {
        let mut glazing = self.glazing(wall)?;
        edit(&mut glazing, self.curtain_size(wall)?)?;
        glazing.check()?;
        self.check_panels(&glazing)?;
        self.set_glazing(wall, Some(glazing))
    }

    /// Lays a wall's grid out by its type again.
    pub fn reset_glazing(&mut self, wall: ElementId) -> Result<()> {
        self.curtain_size(wall)?;
        self.set_glazing(wall, None)
    }

    fn set_glazing(&mut self, wall: ElementId, to: Option<Glazing>) -> Result<()> {
        self.update_instance(wall, |i| {
            if let Shape::Wall(wall) = &mut i.shape {
                wall.glazing = to.map(Box::new);
            }
        })
    }

    /// Changes a wall's own grid, if it has one.
    pub(crate) fn regrid(
        &mut self,
        wall: ElementId,
        edit: impl FnOnce(&mut Glazing),
    ) -> Result<()> {
        let Some(mut glazing) = self.wall(wall)?.glazing.clone() else {
            return Ok(());
        };
        edit(&mut glazing);
        self.set_glazing(wall, Some(*glazing))
    }
}
