//! Legends: blank views that say what things on the other drawings are. They can
//! be on any number of sheets, and can show types without any of them being built.

use crate::document::wrong_kind;
use crate::drafting::{Drawn, RegionFill, arc};
use crate::hatch::Sizes;
use crate::opening_build::{OpeningMake, OpeningPart, Piece};
use crate::{
    Category, Color, Design, Document, Draft, ElementId, Error, Loop, Placed, Point2, Prism,
    Result, Side, Transaction,
};
use serde::{Deserialize, Serialize};

/// What layers are filled with where nothing says what they are made of.
const PLAIN: Color = Color {
    r: 222,
    g: 222,
    b: 226,
};
const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
};
/// Not quite white, which is for hiding things and has no edges.
const PALE: Color = Color {
    r: 250,
    g: 250,
    b: 250,
};
const GLASS: Color = Color {
    r: 214,
    g: 232,
    b: 245,
};
/// How thick the wall is that doors and windows are shown in.
const WALL: f64 = 200.0;

/// Which way a type is looked at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymbolView {
    #[default]
    Plan,
    Front,
    Side,
}

impl SymbolView {
    pub const ALL: [Self; 3] = [Self::Plan, Self::Front, Self::Side];

    pub fn name(self) -> &'static str {
        match self {
            Self::Plan => "Plan",
            Self::Front => "Front",
            Self::Side => "Side",
        }
    }
}

/// A type shown on a legend.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Symbol {
    pub kind: ElementId,
    /// The middle of its foot, or of all of it in plan.
    pub at: Point2,
    pub view: SymbolView,
    /// How much is shown of what can be as long as it likes, and of the wall
    /// round a door or window in plan.
    pub length: f64,
}

impl Symbol {
    pub const USUAL: f64 = 1000.0;
}

fn block([x0, x1]: [f64; 2], [y0, y1]: [f64; 2]) -> Loop {
    [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
        .map(|(x, y)| Point2::new(x, y))
        .to_vec()
}

fn closed(mut points: Loop) -> Loop {
    points.extend(points.first().copied());
    points
}

impl Document {
    /// Whether a view is a legend, which is a drafting view too.
    pub fn is_legend(&self, id: ElementId) -> bool {
        self.section(id).is_ok_and(|s| s.legend)
    }

    /// Every legend, in order of creation.
    pub fn legends(&self) -> Vec<ElementId> {
        let mut all = self.sections();
        all.retain(|id| self.is_legend(*id));
        all
    }

    /// Whether a view can be on several sheets at once.
    pub fn repeats(&self, view: Placed) -> bool {
        view.repeats() || matches!(view, Placed::Section(id) if self.is_legend(id))
    }

    /// Every type that a legend can show, by category.
    pub fn legend_types(&self) -> Vec<ElementId> {
        let layered = [
            Category::Walls,
            Category::Floors,
            Category::Roofs,
            Category::Ceilings,
        ];
        let loaded = self.loaded_families().into_iter().map(|(_, c)| c);
        let mut categories = layered.to_vec();
        for category in loaded {
            if !categories.contains(&category) {
                categories.push(category);
            }
        }
        let types = categories.into_iter().flat_map(|c| self.types_in(c));
        types.filter(|t| self.has_symbol(*t)).collect()
    }

    fn has_symbol(&self, kind: ElementId) -> bool {
        self.structure(kind).is_ok()
            || self.opening_size(kind).is_ok()
            || self
                .family_of(kind)
                .is_ok_and(|f| self.has_solids(f) || self.has_own_symbol(f))
    }

    pub(crate) fn check_symbol(&self, symbol: &Symbol) -> Result<()> {
        crate::transaction::check_points(&[symbol.at])?;
        if !self.has_symbol(symbol.kind) {
            return Err(wrong_kind(symbol.kind, "type that a legend can show"));
        }
        if !(symbol.length.is_finite() && (10.0..=100_000.0).contains(&symbol.length)) {
            return Err(Error::InvalidValue("that length is out of range".into()));
        }
        Ok(())
    }

    /// A type as a legend shows it, where each millimetre on paper is so many.
    pub(crate) fn symbol_drawn(&self, symbol: &Symbol, paper: f64) -> Option<Drawn> {
        let mut drawn = if self.structure(symbol.kind).is_ok() {
            self.layers_drawn(symbol, paper)?
        } else {
            let parts = self.prisms(symbol.kind, None, WALL).ok()?;
            let size = self.opening_size(symbol.kind).ok();
            let family = self.family_of(symbol.kind).ok()?;
            let own = match symbol.view {
                SymbolView::Plan => self.has_own_symbol(family),
                _ => false,
            };
            let mut drawn = match (parts.is_empty(), size) {
                (false, _) => parts_drawn(parts, symbol.view),
                (true, Some(size)) => {
                    let design = self.design_of(self.family_of(symbol.kind).ok()?)?;
                    let make = self.opening_make(symbol.kind);
                    plain_opening(design, (size.width, size.height), &make, symbol.view)
                }
                (true, None) if own => Drawn::default(),
                (true, None) => return None,
            };
            if let (Some(size), SymbolView::Plan) = (size, symbol.view) {
                let design = self.design_of(family).filter(|_| !own);
                in_a_wall(&mut drawn, design, size.width, symbol.length);
            }
            if own {
                let lines = self.symbol_lines(symbol.kind, None, WALL).ok()?;
                let lines = lines
                    .iter()
                    .filter(|l| l.levels.has(crate::DetailLevel::Fine));
                drawn.lines.extend(lines.map(|l| (l.line.points(), false)));
            }
            drawn
        };
        let place = |p: &mut Point2| *p = Point2::new(p.x + symbol.at.x, p.y + symbol.at.y);
        for (outline, _) in &mut drawn.fills {
            outline.iter_mut().for_each(place);
        }
        for (points, _) in &mut drawn.lines {
            points.iter_mut().for_each(place);
        }
        for region in &mut drawn.region {
            region.loops.iter_mut().flatten().for_each(place);
            region.lines.iter_mut().flatten().for_each(place);
        }
        Some(drawn)
    }

    /// A length of something made of layers, cut through. Walls lie along the
    /// plan with their exterior up, or stand with it to the left.
    fn layers_drawn(&self, symbol: &Symbol, paper: f64) -> Option<Drawn> {
        let width = self.structure(symbol.kind).ok()?.width();
        let is_wall = self.category(symbol.kind).ok()? == Category::Walls;
        let stands = is_wall && symbol.view != SymbolView::Plan;
        let half = symbol.length / 2.0;
        let sizes = Sizes::model(paper);
        let mut drawn = Drawn::default();
        let mut from = 0.0;
        for &(to, coat) in self.made_of(symbol.kind).iter() {
            let outline = match stands {
                true => {
                    let across = [from, to].map(|d| (d - 0.5) * width);
                    block(across, [0.0, symbol.length])
                }
                false => {
                    let foot = if is_wall { width / 2.0 } else { width };
                    block([-half, half], [to, from].map(|d| foot - d * width))
                }
            };
            let hatch = coat.map(|c| c.hatch).unwrap_or_default();
            let patterns = self.patterns_for(hatch);
            drawn.region.push(RegionFill {
                lines: patterns.lines(hatch, &[&outline], sizes),
                spacing: patterns.closest(hatch, sizes) / paper,
                color: Some(if coat.is_some() { WHITE } else { PLAIN }),
                is_open: false,
                loops: vec![outline.clone()],
            });
            drawn.lines.push((closed(outline), false));
            from = to;
        }
        Some(drawn)
    }
}

/// The parts of a family as they are seen one way, the nearest over the rest.
fn parts_drawn(mut parts: Vec<Prism>, view: SymbolView) -> Drawn {
    let mut drawn = Drawn::default();
    if view == SymbolView::Plan {
        parts.retain(|p| p.in_plan);
        parts.sort_by(|a, b| a.high.total_cmp(&b.high));
        let fills = parts.into_iter().map(|p| (p.outline, p.color));
        drawn.fills = fills.collect();
        return drawn;
    }
    parts.retain(|p| p.unseen() & crate::Sight::from(crate::DetailLevel::Fine).bits() == 0);
    // From the front one looks along y, and from the side along x.
    let turn = |p: &Point2| match view {
        SymbolView::Side => (-p.y, p.x),
        _ => (p.x, p.y),
    };
    let reach = |part: &Prism| {
        let points = part.outline.iter().chain(part.top_outline()).map(turn);
        points.fold(
            ([f64::MAX, f64::MIN], f64::MAX),
            |([a, b], near), (x, deep)| ([a.min(x), b.max(x)], near.min(deep)),
        )
    };
    let mut parts: Vec<_> = parts.iter().map(|p| (reach(p), p)).collect();
    parts.sort_by(|a, b| b.0.1.total_cmp(&a.0.1));
    let fills = parts.into_iter().map(|((across, _), part)| {
        let outline = match &part.top {
            // One that leans or tapers.
            Some(top) => {
                let ends = |points: &[Point2]| {
                    let xs = points.iter().map(|p| turn(p).0);
                    xs.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)])
                };
                let ([a, b], [c, d]) = (ends(&part.outline), ends(top));
                let corners = [(a, part.low), (b, part.low), (d, part.high), (c, part.high)];
                corners.map(|(x, y)| Point2::new(x, y)).to_vec()
            }
            None => {
                let (low, high) = part.extent();
                block(across, [low, high])
            }
        };
        (outline, part.color)
    });
    drawn.fills = fills.collect();
    drawn
}

/// A door or window with no parts of its own, as its design says.
fn plain_opening(
    design: Design,
    (width, height): (f64, f64),
    make: &OpeningMake,
    view: SymbolView,
) -> Drawn {
    let half = width / 2.0;
    let mut parts = design.parts([-half, half], [0.0, height], WALL, false, make);
    // Those nearest to who looks at them come last.
    parts.sort_by(|a, b| b.depth[0].total_cmp(&a.depth[0]));
    let through = |p: &OpeningPart| p.depth.map(|t| WALL * (t - 0.5));
    if view == SymbolView::Plan {
        // Cut half way up, or under what is there.
        let cut = height * 0.45;
        let swings = matches!(
            design,
            Design::SingleDoor | Design::DoubleDoor | Design::GlazedDoor | Design::GlazedDoubleDoor
        );
        parts.retain(|p| {
            let moves = swings && p.piece != Piece::Frame;
            p.up[0] <= cut && cut < p.up[1] && !moves
        });
    }
    let fills = parts.iter().map(|p| {
        let outline = match view {
            SymbolView::Plan => block(p.along, through(p)),
            SymbolView::Side => block(through(p), p.up),
            SymbolView::Front => block(p.along, p.up),
        };
        let color = match p.piece {
            Piece::Glass => GLASS,
            _ => PALE,
        };
        (outline, color)
    });
    Drawn {
        fills: fills.collect(),
        ..Drawn::default()
    }
}

/// Adds the wall on both sides of a door or window in plan, and how it swings.
fn in_a_wall(drawn: &mut Drawn, design: Option<Design>, width: f64, length: f64) {
    let (half, end, deep) = (width / 2.0, length / 2.0, WALL / 2.0);
    if end > half + 1.0 {
        for across in [[-end, -half], [half, end]] {
            let outline = block(across, [-deep, deep]);
            drawn.fills.insert(0, (outline, PLAIN));
        }
    }
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut leaf = |hinge: f64, width: f64| {
        let at = Point2::new(hinge, deep);
        let tip = Point2::new(hinge, deep + width.abs());
        let shut = if width > 0.0 { 0.0 } else { quarter * 2.0 };
        drawn.lines.push((vec![at, tip], false));
        drawn
            .lines
            .push((arc(at, width.abs(), shut, quarter), false));
    };
    match design {
        Some(Design::SingleDoor | Design::GlazedDoor) => leaf(-half, width),
        Some(Design::DoubleDoor | Design::GlazedDoubleDoor) => {
            leaf(-half, half);
            leaf(half, -half);
        }
        _ => {}
    }
}

impl Transaction<'_> {
    /// Adds a legend, to draw on at a scale. Without a name it is numbered.
    pub fn create_legend(&mut self, name: Option<&str>, scale: u32) -> Result<ElementId> {
        self.create_blank(name, scale, true)
    }

    /// Shows a type on a legend.
    pub fn create_symbol(&mut self, legend: ElementId, symbol: Symbol) -> Result<ElementId> {
        self.create_draft_on(Side::Section(legend), Draft::Symbol(symbol))
    }

    /// Changes which type is shown on a legend, or how.
    pub fn set_symbol(&mut self, id: ElementId, to: Symbol) -> Result<()> {
        if !matches!(self.draft(id), Some(Draft::Symbol(_))) {
            return Err(wrong_kind(id, "legend component"));
        }
        self.edit_draft(id, |d| *d = Draft::Symbol(to))
    }
}
