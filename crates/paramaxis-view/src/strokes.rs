//! Edges that a view draws in a pen or pattern of its own. The GPU has no lines
//! but thin ones, so each of these is two triangles that face the viewer.

use std::sync::Arc;

use glam::Vec3;
use paramaxis_core::{CategoryKind, Dashes, Graphics, LinePattern, Pens};

use crate::scene::{Chunk, paint_of};

/// How wide pens draw, and what their patterns are.
#[derive(Debug, Clone, PartialEq)]
pub struct Lines {
    pub pens: Arc<Pens>,
    /// How many pixels a millimetre on paper is.
    pub pixels: f32,
    /// Whether it is for paper. On a screen dashes are shorter.
    pub on_paper: bool,
}

/// How wide lines are on a screen beside what they are on paper, in pixels for
/// each millimetre.
pub const ON_SCREEN: f32 = 4.0;

impl Default for Lines {
    fn default() -> Self {
        Self::on_screen(Arc::default(), 1.0)
    }
}

impl Lines {
    /// For a screen that has so many pixels where others have one.
    pub fn on_screen(pens: Arc<Pens>, scale: f32) -> Self {
        Self {
            pens,
            pixels: ON_SCREEN * scale,
            on_paper: false,
        }
    }

    pub fn on_paper(pens: Arc<Pens>, pixels: f32) -> Self {
        Self {
            pens,
            pixels,
            on_paper: true,
        }
    }
}

/// How many patterns there is room for. Lines in any more are solid.
pub(crate) const MOST_PATTERNS: usize = 255;

/// How many dashes and gaps a pattern has at most.
const MARKS: usize = 32;

/// A pattern as the shader has it, in millimetres.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Marks {
    /// The length of them all, and how many there are.
    total: f32,
    count: f32,
    unused: [f32; 2],
    lengths: [f32; MARKS],
}

/// An edge, with everything that the shader needs to draw it.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Stroke {
    start: [f32; 3],
    /// In millimetres, or 0 for the thinnest there is.
    width: f32,
    end: [f32; 3],
    /// How far along a curve it starts, in metres, for dashes to carry on.
    along: f32,
    material: u32,
    skip: u32,
    /// Which pattern, from 1, or 0 if it is solid.
    pattern: u32,
}

/// Every pattern that a project has, as `LinePattern`s in the same order.
pub(crate) struct Table {
    patterns: Vec<(LinePattern, Dashes)>,
}

impl Table {
    pub fn new(pens: &Pens) -> Self {
        let mut patterns = pens.patterns();
        patterns.retain(|(_, d)| !d.is_solid() && d.paper.len() <= MARKS);
        patterns.truncate(MOST_PATTERNS);
        Self { patterns }
    }

    /// What the shader looks them up in.
    pub fn marks(&self, on_paper: bool) -> Vec<Marks> {
        let mut all = vec![bytemuck::Zeroable::zeroed(); MOST_PATTERNS];
        for (marks, (_, dashes)) in all.iter_mut().zip(&self.patterns) {
            let mut lengths = [0.0; MARKS];
            let from: Vec<f32> = match on_paper {
                true => dashes.paper.to_vec(),
                false => dashes.screen.iter().map(|v| v / ON_SCREEN).collect(),
            };
            lengths[..from.len()].copy_from_slice(&from);
            *marks = Marks {
                total: from.iter().sum(),
                count: from.len() as f32,
                unused: [0.0; 2],
                lengths,
            };
        }
        all
    }

    fn number(&self, pattern: Option<LinePattern>) -> u32 {
        let found = self.patterns.iter().position(|(p, _)| Some(*p) == pattern);
        found.map_or(0, |i| i as u32 + 1)
    }
}

/// A chunk's edges, by how they are drawn.
pub(crate) struct Sorted {
    /// The usual thin ones, as corners.
    pub thin: Vec<u32>,
    /// The same, of only the things that are nothing but lines.
    pub thin_loose: Vec<u32>,
    /// The rest, with those of the same things first.
    pub strokes: Vec<Stroke>,
    pub loose: usize,
}

fn is_usual(paint: &Graphics) -> bool {
    paint.weight.is_none() && matches!(paint.pattern, None | Some(LinePattern::Solid))
}

impl Sorted {
    pub fn new(chunk: &Chunk, pens: &Pens, table: &Table) -> Self {
        let (pairs, _) = chunk.lines.as_chunks::<2>();
        let mut is_loose = vec![false; pairs.len()];
        for element in &chunk.elements {
            is_loose[element.lines.start / 2..element.lines.end / 2].fill(true);
        }
        let mut sorted = Self {
            thin: Vec::with_capacity(chunk.lines.len()),
            thin_loose: vec![],
            strokes: vec![],
            loose: 0,
        };
        let mut others = vec![];
        // Where the last one ended, which way it went, and how far along.
        let mut last: Option<(Vec3, Vec3, f32)> = None;
        for (pair, is_loose) in pairs.iter().zip(is_loose) {
            let [a, b] = pair.map(|i| chunk.vertices[i as usize]);
            let paint = paint_of(&a);
            if is_usual(&paint) {
                sorted.thin.extend(pair);
                if is_loose {
                    sorted.thin_loose.extend(pair);
                }
                last = None;
                continue;
            }
            let (start, end) = (Vec3::from(a.position), Vec3::from(b.position));
            let way = (end - start).normalize_or_zero();
            let along = match last {
                // Round a curve, but not round a corner.
                Some((at, before, along))
                    if at.distance_squared(start) < 1e-8 && before.dot(way) > 0.8 =>
                {
                    along
                }
                _ => 0.0,
            };
            last = Some((end, way, along + start.distance(end)));
            let width = pens.width(&paint, CategoryKind::Model, false);
            let stroke = Stroke {
                start: a.position,
                width: width.unwrap_or(0.0) as f32,
                end: b.position,
                along,
                material: a.material,
                skip: a.skip,
                pattern: table.number(paint.pattern),
            };
            match is_loose {
                true => sorted.strokes.push(stroke),
                false => others.push(stroke),
            }
        }
        sorted.loose = sorted.strokes.len();
        sorted.strokes.extend(others);
        sorted
    }
}
