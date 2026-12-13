//! How hatched regions of a type look, and those that hide what is under them.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::{Draft, Drafting, Drawn, DrawnEdge, RegionFill};
use crate::model::{Record, Shape};
use crate::slab::{Boundary, Loop};
use crate::{
    BuiltIn, Category, Color, Document, ElementId, Error, Hatch, Line2, Point2, Result, Sizes,
    Transaction, Transform, Value,
};

/// What regions of a type are filled with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RegionStyle {
    pub hatch: Hatch,
    /// A material whose colour goes under the pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ElementId>,
    /// Whether it hides what is under it, as blank paper would.
    pub masks: bool,
    pub outlined: bool,
}

impl Default for RegionStyle {
    fn default() -> Self {
        Self {
            hatch: Hatch::Diagonal,
            background: None,
            masks: false,
            outlined: true,
        }
    }
}

/// How one edge is drawn, of a region or of what is built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EdgeLine {
    /// As the region or the view says.
    #[default]
    Usual,
    Invisible,
    /// In a line style.
    Style(ElementId),
}

/// Where a region is.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RegionShape {
    pub outline: Loop,
    /// More of them. One inside another is a hole.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<Loop>,
    /// How each edge of each loop curves, with the outline first. Empty if all
    /// are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<Vec<f64>>,
    /// What each edge is drawn in. Empty if all are as usual.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<Vec<EdgeLine>>,
}

impl From<Loop> for RegionShape {
    fn from(outline: Loop) -> Self {
        Self {
            outline,
            ..Self::default()
        }
    }
}

impl RegionShape {
    pub fn loops(&self) -> impl Iterator<Item = &Loop> {
        std::iter::once(&self.outline).chain(&self.others)
    }

    /// Every edge of every loop, with what it is drawn in.
    pub fn edges(&self) -> Vec<Vec<(Line2, EdgeLine)>> {
        let loops = self.loops().enumerate().map(|(l, points)| {
            let edges = points.iter().enumerate().map(|(i, a)| {
                let b = points[(i + 1) % points.len()];
                let bulge = self.bulges.get(l).and_then(|b| b.get(i));
                let line = self.lines.get(l).and_then(|b| b.get(i));
                let edge = Line2::arc(*a, b, bulge.copied().unwrap_or_default());
                (edge, line.copied().unwrap_or_default())
            });
            edges.collect()
        });
        loops.collect()
    }

    /// The loops with their curves divided up.
    pub(crate) fn flat(&self) -> Vec<Loop> {
        let loops: Vec<_> = self.loops().cloned().collect();
        crate::slab::flatten(&loops, &self.bulges)
    }

    /// The edges that are drawn alike, joined where they follow each other.
    fn runs(&self) -> Vec<(EdgeLine, Vec<Point2>)> {
        let mut runs: Vec<(EdgeLine, Vec<Point2>)> = vec![];
        for mut edges in self.edges() {
            let count = edges.len();
            // Not from the middle of a run.
            let first = (0..count).find(|i| edges[*i].1 != edges[(i + count - 1) % count].1);
            edges.rotate_left(first.unwrap_or(0));
            let start = runs.len();
            for (edge, line) in edges {
                let points = edge.points();
                match runs[start..].last_mut().filter(|r| r.0 == line) {
                    Some(run) => run.1.extend_from_slice(&points[1..]),
                    None => runs.push((line, points)),
                }
            }
        }
        runs
    }

    pub(crate) fn check(&self) -> Result<()> {
        let boundary = Boundary {
            loops: self.loops().cloned().collect(),
            bulges: self.bulges.clone(),
            ..Boundary::default()
        };
        boundary.check_edges()?;
        let counts = self.lines.iter().map(Vec::len);
        match self.lines.is_empty() || counts.eq(self.loops().map(Vec::len)) {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "every edge of a region needs a line, or none".into(),
            )),
        }
    }

    pub(crate) fn transform(&mut self, by: &Transform) {
        let points = self.others.iter_mut().chain([&mut self.outline]).flatten();
        points.for_each(|p| *p = by.apply(*p));
        if by.is_mirrored() {
            self.bulges.iter_mut().flatten().for_each(|b| *b = -*b);
        }
    }

    /// Stops using line styles that have gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(&ElementId) -> bool) {
        for line in self.lines.iter_mut().flatten() {
            if matches!(line, EdgeLine::Style(id) if gone(id)) {
                *line = EdgeLine::Usual;
            }
        }
    }
}

const PAPER: Color = Color {
    r: 255,
    g: 255,
    b: 255,
};

const MASK: &str = "Masking Region";

impl Document {
    /// How regions of a type look.
    pub fn region_style(&self, type_id: ElementId) -> Result<RegionStyle> {
        if self.category(type_id)? != Category::FilledRegions {
            return Err(wrong_kind(type_id, "type of region"));
        }
        Ok(self.type_record(type_id)?.region.unwrap_or_default())
    }

    /// The outline of a region, with how each edge of it is drawn.
    pub fn region_shape(&self, id: ElementId) -> Result<&RegionShape> {
        match &self.instance(id)?.shape {
            Shape::Drafting(Drafting {
                kind: Draft::Region(shape),
                ..
            }) => Ok(shape),
            _ => Err(wrong_kind(id, "region")),
        }
    }

    /// The plan that a region is on, unless it is on an upright view.
    pub fn region_plan(&self, id: ElementId) -> Option<ElementId> {
        self.region_shape(id).ok()?;
        match &self.instance(id).ok()?.shape {
            Shape::Drafting(d) => d.view,
            _ => None,
        }
    }

    /// The elevation or section that a region is on, if it is not on a plan.
    pub fn region_side(&self, id: ElementId) -> Option<crate::Side> {
        self.region_shape(id).ok()?;
        match &self.instance(id).ok()?.shape {
            Shape::Drafting(d) => d.side,
            _ => None,
        }
    }

    /// A region as it looks on a view where each millimetre on paper is so
    /// many. Edges are in its line style if they have none of their own.
    pub(crate) fn region_drawn(
        &self,
        shape: &RegionShape,
        style: RegionStyle,
        line_style: Option<ElementId>,
        paper: f64,
    ) -> Drawn {
        let sizes = Sizes::model(paper);
        let patterns = self.patterns_for(style.hatch);
        let spacing = patterns.closest(style.hatch, sizes);
        let color = style.background.and_then(|m| self.material(m).ok());
        let color = color.map(|m| m.coat.color);
        let loops = shape.flat();
        let inside: Vec<&[_]> = loops.iter().map(Vec::as_slice).collect();
        let mut drawn = Drawn::default();
        let mut is_open = false;
        let mut pens = None;
        for (line, points) in shape.runs() {
            let own = match line {
                EdgeLine::Usual => line_style,
                EdgeLine::Style(id) => Some(id),
                EdgeLine::Invisible => {
                    is_open = true;
                    continue;
                }
            };
            match own.and_then(|id| self.line_style(id).ok()) {
                Some(graphics) => {
                    let pens = pens.get_or_insert_with(|| self.pens(paper as u32));
                    let kind = Category::DetailLines.kind();
                    drawn.edges.push(DrawnEdge {
                        points,
                        width: pens.width(&graphics, kind, false),
                        pattern: graphics.pattern.map(|p| pens.dashes(p)),
                        graphics,
                    });
                }
                None if style.outlined => drawn.lines.push((points, false)),
                None => is_open = true,
            }
        }
        drawn.region = Some(RegionFill {
            color: color.or(style.masks.then_some(PAPER)),
            lines: patterns.lines(style.hatch, &inside, sizes),
            spacing: spacing / paper,
            is_open,
            loops,
        });
        drawn
    }

    pub(crate) fn check_region_lines(&self, shape: &RegionShape) -> Result<()> {
        for line in shape.lines.iter().flatten() {
            if let EdgeLine::Style(id) = line {
                self.line_style(*id)?;
            }
        }
        Ok(())
    }

    pub(crate) fn check_region_style(&self, style: &RegionStyle) -> Result<()> {
        self.check_hatch(style.hatch)?;
        self.check_material(style.background)
    }

    pub(crate) fn region_value(&self, type_id: ElementId, parameter: BuiltIn) -> Option<Value> {
        let style = self.region_style(type_id).ok()?;
        Some(match parameter {
            BuiltIn::FillPattern => Value::Choice(self.hatch_name(style.hatch).into()),
            BuiltIn::Background => Value::Material(style.background),
            BuiltIn::Masking => Value::YesNo(style.masks),
            BuiltIn::Outlined => Value::YesNo(style.outlined),
            _ => return None,
        })
    }
}

impl Transaction<'_> {
    pub fn set_region_shape(&mut self, id: ElementId, shape: RegionShape) -> Result<()> {
        self.region_shape(id)?;
        shape.check()?;
        self.check_region_lines(&shape)?;
        self.update_instance(id, |i| {
            if let Shape::Drafting(d) = &mut i.shape {
                d.kind = Draft::Region(shape);
            }
        })
    }

    pub fn set_region_style(&mut self, type_id: ElementId, style: RegionStyle) -> Result<()> {
        self.region_style(type_id)?;
        self.check_region_style(&style)?;
        let mut kind = self.type_record(type_id)?.clone();
        kind.region = Some(style);
        self.write(type_id, Some(Record::Type(kind)));
        Ok(())
    }

    /// Changes one of the values that only types of region have. Returns
    /// whether it was one of them.
    pub(crate) fn set_region_value(
        &mut self,
        type_id: ElementId,
        parameter: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        let mut style = self.region_style(type_id)?;
        match (parameter, value) {
            (BuiltIn::FillPattern, Value::Choice(name)) => {
                let unknown = || Error::InvalidValue(format!("there is no pattern {name:?}"));
                style.hatch = self.hatch_named(name).ok_or_else(unknown)?;
            }
            (BuiltIn::Background, Value::Material(id)) => style.background = *id,
            (BuiltIn::Masking, Value::YesNo(on)) => style.masks = *on,
            (BuiltIn::Outlined, Value::YesNo(on)) => style.outlined = *on,
            _ => return Ok(false),
        }
        self.set_region_style(type_id, style)?;
        Ok(true)
    }

    /// The type of region that only hides what is under it, adding it if the
    /// project has none.
    pub fn masking_type(&mut self) -> Result<ElementId> {
        let types = self.types_in(Category::FilledRegions);
        let mut plain = types.iter().copied().filter(|t| {
            let style = self.region_style(*t);
            style.is_ok_and(|s| s.masks && s.hatch == Hatch::None && s.background.is_none())
        });
        if let Some(found) = plain.next() {
            return Ok(found);
        }
        let like = *types
            .first()
            .ok_or(Error::InUse("a built-in family".into()))?;
        let mut names = (2..).map(|n| format!("{MASK} {n}"));
        let taken = |n: &str| types.iter().any(|t| self.name(*t) == Ok(n));
        let name = match taken(MASK) {
            false => MASK.into(),
            true => names.find(|n| !taken(n)).unwrap_or_default(),
        };
        let made = self.duplicate_type(like, &name)?;
        let style = RegionStyle {
            hatch: Hatch::None,
            masks: true,
            ..RegionStyle::default()
        };
        self.set_region_style(made, style)?;
        Ok(made)
    }
}
