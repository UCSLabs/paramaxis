//! Stairs made of treads on strings or beams, rather than in one piece.

use serde::{Deserialize, Serialize};

use crate::geometry::MIN_SIZE;
use crate::slab::signed_area;
use crate::stair::{Frame, STEEL, Stair, StairRules, prism};
use crate::stair_run::RunSides;
use crate::structure::Stuff;
use crate::{
    Color, Document, ElementId, Error, Line2, Loop, Point2, Prism, Result, Texture, Transaction,
};

/// What holds the steps of a stair up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StairSupport {
    /// Each step is solid, with the structure under it.
    #[default]
    Solid,
    /// A string on each side, which the treads are let into.
    Strings,
    TwoBeams,
    OneBeam,
}

impl StairSupport {
    pub const ALL: [Self; 4] = [Self::Solid, Self::Strings, Self::TwoBeams, Self::OneBeam];

    pub fn name(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::Strings => "Strings at the Sides",
            Self::TwoBeams => "Two Beams Underneath",
            Self::OneBeam => "One Beam Underneath",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }
}

/// What a stair is put together from.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StairParts {
    pub support: StairSupport,
    /// Of each string or beam, across and down square to its slope.
    pub width: f64,
    pub depth: f64,
    pub tread: f64,
    /// Whether boards close the gaps between treads.
    pub boards: bool,
    /// Of the treads and the boards, and of the whole of a solid one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tread_material: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support_material: Option<ElementId>,
}

impl Default for StairParts {
    fn default() -> Self {
        Self {
            support: StairSupport::Solid,
            width: 50.0,
            depth: 280.0,
            tread: 40.0,
            boards: true,
            tread_material: None,
            support_material: None,
        }
    }
}

impl StairParts {
    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn check(&self) -> Result<()> {
        let sizes = [self.width, self.depth, self.tread];
        match sizes.iter().all(|v| v.is_finite() && *v >= MIN_SIZE) {
            true => Ok(()),
            false => Err(Error::InvalidValue("stairs need sizes above zero".into())),
        }
    }

    pub(crate) fn materials(&mut self) -> [&mut Option<ElementId>; 2] {
        [&mut self.tread_material, &mut self.support_material]
    }
}

/// How thick boards between treads are.
const BOARD: f64 = 18.0;
/// How far strings stand over the nosings.
const OVER: f64 = 40.0;
const NEWEL: f64 = 90.0;

/// How treads look, and what holds them up.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Looks {
    tread: (Color, Texture),
    support: (Color, Texture),
    /// What its rails are like.
    pub rail: crate::rails::RailingMake,
    /// And made of, if not steel.
    pub rail_coat: Option<(Color, Texture)>,
}

impl Looks {
    pub(crate) fn coat_rails(&self, mut rails: Vec<Prism>) -> Vec<Prism> {
        if let Some((color, texture)) = self.rail_coat {
            for part in &mut rails {
                (part.color, part.texture) = (color, texture);
            }
        }
        rails
    }
}

/// Part of a stair with a sloping top: where its ends are and how high.
struct Slope {
    ends: [(Point2, f64); 2],
    /// How far along it starts and ends past those.
    past: [f64; 2],
    half: f64,
    /// Upright, from top to bottom.
    drop: f64,
}

/// Gathers the parts of one storey of a stair.
pub(crate) struct Builder<'a> {
    rules: &'a StairRules,
    looks: Looks,
    /// Nothing goes below the floor that it starts from.
    floor: f64,
    pub prisms: Vec<Prism>,
}

impl<'a> Builder<'a> {
    pub fn new(rules: &'a StairRules, looks: Looks, floor: f64) -> Self {
        Self {
            rules,
            looks,
            floor,
            prisms: vec![],
        }
    }

    fn parts(&self) -> &'a StairParts {
        &self.rules.parts
    }

    fn is_solid(&self) -> bool {
        self.parts().support == StairSupport::Solid
    }

    fn push(&mut self, mut outline: Loop, low: f64, high: f64, look: (Color, Texture), plan: bool) {
        let low = low.max(self.floor);
        if high - low < 1.0 {
            return;
        }
        if signed_area(&outline) < 0.0 {
            outline.reverse();
        }
        self.prisms.push(Prism {
            texture: look.1,
            in_plan: plan,
            ..prism(outline, low, high, look.0)
        });
    }

    /// A step that is solid, or only a tread.
    pub fn step(&mut self, outline: Loop, high: f64, rise: f64) {
        let low = match self.is_solid() {
            true => high - rise - self.rules.thickness,
            false => high - self.parts().tread,
        };
        self.push(outline, low, high, self.looks.tread, true);
    }

    pub fn landing(&mut self, outline: Loop, high: f64) {
        if self.is_solid() {
            let low = high - self.rules.thickness;
            return self.push(outline, low, high, self.looks.tread, true);
        }
        let StairParts {
            width,
            depth,
            tread,
            ..
        } = *self.parts();
        let mut outline = outline;
        if signed_area(&outline) < 0.0 {
            outline.reverse();
        }
        // A beam inside each edge.
        let inner = crate::stair_landing::moved_in(&outline, width);
        for (i, a) in outline.iter().enumerate() {
            let edge = Line2::new(*a, outline[(i + 1) % outline.len()]);
            if edge.length() > 1.0 {
                let beam = vec![edge.start, edge.end, inner[(i + 1) % inner.len()], inner[i]];
                let top = high - tread;
                self.push(beam, top - depth, top, self.looks.support, false);
            }
        }
        self.push(outline, high - tread, high, self.looks.tread, true);
    }

    /// A board from one tread up to the underside of the next.
    fn board(&mut self, across: Line2, top: f64, rise: f64) {
        if self.parts().boards && !self.is_solid() {
            let outline = Frame::new(across).strip(0.0, across.length(), BOARD / 2.0);
            let high = top - self.parts().tread;
            self.push(outline, top - rise, high, self.looks.tread, false);
        }
    }

    /// Strings and beams are cut off level where they come to the floor.
    fn sloping(&mut self, slope: Slope, plan: bool) {
        let [(a, za), (b, zb)] = slope.ends;
        let line = Line2::new(a, b);
        let length = line.length();
        if length < 1.0 {
            return;
        }
        let frame = Frame::new(line);
        let climb = (zb - za) / length;
        let top = |along: f64| za + climb * along;
        let (mut from, to) = (-slope.past[0], length + slope.past[1]);
        let look = self.looks.support;
        if climb > 1e-6 {
            // Where its top and its underside come out of the floor.
            from = from.max((self.floor + 1.0 - za) / climb);
            let clear = ((self.floor + slope.drop - za) / climb).min(to);
            if clear - from > 1.0 {
                let foot = frame.strip(from, clear, slope.half);
                self.push(foot.clone(), self.floor, top(from), look, plan);
                // The wedge on that, up to the rest of it.
                let high = top(clear);
                self.prisms.push(Prism {
                    texture: look.1,
                    in_plan: false,
                    top: Some(frame.strip(clear - 1.0, clear, slope.half)),
                    ..prism(foot, top(from), high, look.0)
                });
                from = clear;
            }
        }
        if to - from < 1.0 {
            return;
        }
        let outline = frame.strip(from, to, slope.half);
        if climb.abs() <= 1e-6 {
            return self.push(outline, za - slope.drop, za, look, plan);
        }
        self.prisms.push(Prism {
            texture: look.1,
            in_plan: plan,
            tilt: (frame.along.0 * climb, frame.along.1 * climb),
            ..prism(outline, top(from) - slope.drop, top(from), look.0)
        });
    }

    /// The treads of a straight run, and what is at their edges and under them.
    pub fn run(&mut self, frame: Frame, sides: &RunSides, (from, to): (f64, f64), risers: u32) {
        let length = frame.line.length();
        let rise = (to - from) / f64::from(risers);
        let going = length / f64::from(risers - 1);
        let parts = *self.parts();
        let half = sides.narrowest();
        let beam = parts.width.min(half / 2.0);
        // Treads stop at the strings.
        let clear = match parts.support {
            StairSupport::Strings => beam,
            _ => 0.0,
        };
        for step in 0..risers {
            let along = going * f64::from(step);
            let high = from + rise * f64::from(step + 1);
            // The last is under the edge of the landing or the floor.
            let face = match step + 1 == risers {
                true => along - BOARD / 2.0,
                false => along + BOARD / 2.0,
            };
            let is_last = step + 1 == risers;
            self.board(sides.across(&frame, face, !is_last, clear), high, rise);
            if !is_last {
                let tread = sides.part(&frame, along, along + going, clear);
                self.step(tread, high, rise);
            }
        }
        let climb = rise / going;
        let drop = parts.depth * climb.hypot(1.0);
        let lines = |sides: &[f64], z: f64| {
            let ends = |side: f64| {
                [(0.0, 0.0), (length, climb * length)].map(|(s, up)| (frame.at(s, side), z + up))
            };
            sides.iter().map(|side| ends(*side)).collect::<Vec<_>>()
        };
        if parts.support == StairSupport::Strings {
            let middles = sides.moved_in(beam / 2.0);
            for side in [&middles.right, &middles.left] {
                self.string(&frame, side, beam / 2.0, (from + rise + OVER, climb));
            }
            return;
        }
        let (found, plan) = match parts.support {
            StairSupport::Solid | StairSupport::Strings => return,
            StairSupport::TwoBeams => {
                (lines(&[-half / 2.0, half / 2.0], from - parts.tread), false)
            }
            StairSupport::OneBeam => (lines(&[0.0], from - parts.tread), false),
        };
        if !plan {
            // Between the slope of each beam and the treads over it.
            for [(start, _), _] in &found {
                let on = Frame {
                    line: Line2::new(*start, frame.line.end),
                    along: frame.along,
                };
                for step in 0..risers - 1 {
                    let along = going * f64::from(step);
                    let block = on.strip(along, along + going, beam / 2.0);
                    let low = from + rise * f64::from(step) - parts.tread;
                    self.push(block, low, low + rise, self.looks.support, false);
                }
            }
        }
        for ends in found {
            let slope = Slope {
                ends,
                past: [0.0; 2],
                half: beam / 2.0,
                drop,
            };
            self.sloping(slope, plan);
        }
    }

    /// A string along the side of a run, given its middle. It starts at a height, and climbs so much for each unit along the run.
    fn string(
        &mut self,
        frame: &Frame,
        side: &[(f64, f64)],
        half: f64,
        (start, climb): (f64, f64),
    ) {
        let count = side.len() - 1;
        for (i, w) in side.windows(2).enumerate() {
            let place = |(s, out): (f64, f64)| (frame.at(s, out), start + climb * s);
            // Far enough to close the corners between lengths.
            let past = |is_end: bool| if is_end { 0.0 } else { half * 0.5 };
            let slope = Slope {
                ends: [place(w[0]), place(w[1])],
                past: [past(i == 0), past(i + 1 == count)],
                half,
                drop: self.parts().depth * climb.hypot(1.0),
            };
            self.sloping(slope, true);
        }
    }

    /// Steps round a corner. `edges` are from the inner corner to the outer
    /// side, between each step and the next, and `outer` is round the outside.
    pub fn winders(
        &mut self,
        steps: Vec<Loop>,
        edges: &[Line2],
        outer: &[Point2],
        [first, next, after]: [f64; 3],
    ) {
        let rise = (next - first) / f64::from(steps.len() as u32 - 1);
        let mut high = first;
        for (i, outline) in steps.into_iter().enumerate() {
            high = first + rise * i as f64;
            if let Some(edge) = i.checked_sub(1).and_then(|i| edges.get(i)) {
                self.board(*edge, high, rise);
            }
            self.step(outline, high, rise);
        }
        let parts = *self.parts();
        if parts.support == StairSupport::Solid {
            return;
        }
        if let Some(edge) = edges.first() {
            // Square to the run that comes up to it.
            let (dx, dy) = (outer[1].x - outer[0].x, outer[1].y - outer[0].y);
            let at = edge.start;
            let along = Point2::new(at.x + dx, at.y + dy);
            let post = Frame::new(Line2::new(at, along));
            let outline = post.strip(-NEWEL / 2.0, NEWEL / 2.0, NEWEL / 2.0);
            self.push(
                outline,
                first - parts.depth,
                high + OVER,
                self.looks.support,
                true,
            );
        }
        // A string round the outside, whatever holds the runs up.
        let sides = outer.windows(2).map(|w| Line2::new(w[0], w[1]).length());
        let sides: Vec<_> = sides.collect();
        let climb = (after - first) / sides.iter().sum::<f64>().max(1.0);
        let past = parts.width / 2.0;
        let mut from = first + OVER;
        for (i, length) in sides.iter().enumerate() {
            let to = from + climb * length;
            self.sloping(
                Slope {
                    ends: [(outer[i], from), (outer[i + 1], to)],
                    past: [
                        if i == 0 { 0.0 } else { -past },
                        if i + 1 == sides.len() { 0.0 } else { past },
                    ],
                    half: parts.width / 2.0,
                    drop: parts.depth * climb.hypot(1.0),
                },
                true,
            );
            from = to;
        }
    }

    /// What holds up one tread of a spiral, between two places round it.
    /// `at` gives a point some share of the way over the tread, and so far out.
    pub fn round(
        &mut self,
        at: impl Fn(f64, f64) -> Point2,
        [inner, outer]: [f64; 2],
        has_pole: bool,
        high: f64,
        rise: f64,
    ) {
        let parts = *self.parts();
        if parts.support == StairSupport::Solid {
            return;
        }
        self.board(Line2::new(at(0.0, inner), at(0.0, outer)), high, rise);
        let (middle, beam) = (
            (inner + outer) / 2.0,
            parts.width.min((outer - inner) / 4.0),
        );
        let apart = (outer - inner) / 4.0;
        let (sides, plan) = match parts.support {
            StairSupport::Strings if has_pole => (vec![outer - beam / 2.0], true),
            StairSupport::Strings => (vec![inner + beam / 2.0, outer - beam / 2.0], true),
            // The pole does that.
            _ if has_pole => (vec![], false),
            StairSupport::TwoBeams => (vec![middle - apart, middle + apart], false),
            _ => (vec![middle], false),
        };
        for radius in sides {
            let line = Line2::new(at(0.0, radius), at(1.0, radius));
            let climb = rise / line.length().max(1.0);
            let top = match plan {
                true => high + OVER,
                false => high - rise - parts.tread,
            };
            if !plan {
                let (a, b) = (radius - beam / 2.0, radius + beam / 2.0);
                let block = vec![at(0.0, a), at(0.0, b), at(1.0, b), at(1.0, a)];
                self.push(block, top, top + rise, self.looks.support, false);
            }
            let slope = Slope {
                ends: [(line.start, top), (line.end, top + rise)],
                past: [0.0; 2],
                half: beam / 2.0,
                drop: parts.depth * climb.hypot(1.0),
            };
            self.sloping(slope, plan);
        }
    }
}

impl Stair {
    /// Round the outside of a corner, half a string in from the edge.
    pub(crate) fn outside(&self, from: Frame, to: Frame, way: f64, inset: f64) -> Vec<Point2> {
        let left = -way * (self.width / 2.0 - inset);
        let (start, end) = (from.at(from.line.length(), left), to.at(0.0, left));
        let (a, b) = (from.along, to.along);
        let cross = a.0 * b.1 - a.1 * b.0;
        // Right back: along the far edge, as deep as the stair is wide.
        if a.0 * b.0 + a.1 * b.1 < -0.99 {
            let far = self.width - inset;
            let corner = from.at(from.line.length() + far, left);
            return vec![start, corner, to.at(-far, left), end];
        }
        let on = ((end.x - start.x) * b.1 - (end.y - start.y) * b.0) / cross;
        vec![
            start,
            Point2::new(start.x + a.0 * on, start.y + a.1 * on),
            end,
        ]
    }
}

impl Document {
    pub(crate) fn stair_looks(&self, rules: &StairRules) -> Looks {
        let stuff = |s: Stuff| (s.color(), s.texture());
        let (tread, support) = match rules.parts.support {
            StairSupport::Solid => (
                (crate::stair::CONCRETE, Texture::Concrete),
                stuff(Stuff::Concrete),
            ),
            StairSupport::Strings => (stuff(Stuff::Timber), stuff(Stuff::Timber)),
            _ => (stuff(Stuff::Timber), (STEEL, Texture::Metal)),
        };
        let chosen = |id: Option<ElementId>, usual| {
            let coat = id.and_then(|id| Some(self.material(id).ok()?.coat));
            coat.map_or(usual, |c| (c.color, c.texture))
        };
        Looks {
            tread: chosen(rules.parts.tread_material, tread),
            support: chosen(rules.parts.support_material, support),
            rail: crate::rails::RailingMake::default(),
            rail_coat: None,
        }
    }
}

impl Transaction<'_> {
    /// Adds types of stair made of treads, unless there are some of those names.
    pub fn add_stair_types(&mut self) -> Result<()> {
        let types = self.types_in(crate::Category::Stairs);
        let Some(solid) = types.first().copied() else {
            return Ok(());
        };
        let materials = self.materials();
        let find = |name: &str| {
            materials
                .iter()
                .copied()
                .find(|m| self.name(*m) == Ok(name))
        };
        let (oak, steel) = (find("Oak"), find("Steel"));
        let timber = StairParts {
            support: StairSupport::Strings,
            tread: 32.0,
            tread_material: oak,
            support_material: oak,
            ..Default::default()
        };
        let open = StairParts {
            support: StairSupport::TwoBeams,
            width: 80.0,
            depth: 200.0,
            boards: false,
            support_material: steel,
            ..timber
        };
        for (name, parts) in [("Timber Stair", timber), ("Open Steel Stair", open)] {
            let types = self.types_in(crate::Category::Stairs);
            if types.iter().any(|t| self.name(*t) == Ok(name)) {
                continue;
            }
            let made = self.duplicate_type(solid, name)?;
            let rules = StairRules {
                parts,
                ..self.stair_rules(made)?
            };
            self.set_stair_rules(made, rules)?;
        }
        Ok(())
    }
}
