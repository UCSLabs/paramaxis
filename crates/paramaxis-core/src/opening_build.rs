//! The frames, leaves and glass that doors and windows are built of, where
//! their families have no parts of their own.

use crate::{BuiltIn, Design, Document, ElementId, Error, Result, Value, WallOpening, WallShape};

/// How wide the bars between panes are.
const BAR: f64 = 25.0;
/// How wide the edge of a glazed door is, at most.
const STILE: f64 = 100.0;
const MOST_PANES: i64 = 12;

/// The sizes of a frame, and how what is in it is divided.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpeningMake {
    /// How wide it looks from the front.
    pub frame_width: f64,
    /// From its outside to its inside. 0 is three fifths of the wall.
    pub frame_depth: f64,
    /// How far it is behind the outside of the wall. 0 is in the middle.
    pub setback: f64,
    /// How many panes there are across each sash, and up it.
    pub panes: [u32; 2],
}

impl Default for OpeningMake {
    fn default() -> Self {
        Self {
            frame_width: 50.0,
            frame_depth: 0.0,
            setback: 0.0,
            panes: [1, 1],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Frame,
    /// A leaf, or the edges of a sash.
    Panel,
    Glass,
}

/// A box that is part of a door or window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpeningPart {
    pub piece: Piece,
    pub along: [f64; 2],
    pub up: [f64; 2],
    /// Through the wall, from 0 at its outside to 1 at its inside.
    pub depth: [f64; 2],
}

impl OpeningMake {
    /// Which part of the thickness of a wall the frame takes up.
    pub fn depths(&self, thickness: f64) -> [f64; 2] {
        let deep = match self.frame_depth > 0.0 {
            true => (self.frame_depth / thickness).min(1.0),
            false => 0.6,
        };
        let from = match self.setback > 0.0 {
            true => (self.setback / thickness).min(1.0 - deep),
            false => (1.0 - deep) / 2.0,
        };
        [from, from + deep]
    }
}

/// Puts boxes together.
struct Builder {
    make: OpeningMake,
    depths: [f64; 2],
    parts: Vec<OpeningPart>,
}

impl Builder {
    /// Adds a box, at a depth from 0 to 1 within the frame.
    fn add(&mut self, piece: Piece, along: [f64; 2], up: [f64; 2], within: [f64; 2]) {
        if along[1] - along[0] < 0.1 || up[1] - up[0] < 0.1 {
            return;
        }
        let [from, to] = self.depths;
        self.parts.push(OpeningPart {
            piece,
            along,
            up,
            depth: within.map(|t| from + (to - from) * t),
        });
    }

    /// Glass, with the bars that divide it.
    fn glass(&mut self, [a, b]: [f64; 2], [low, high]: [f64; 2], within: [f64; 2], bars: Piece) {
        let [near, far] = within;
        let part = |t: f64| near + (far - near) * t;
        self.add(Piece::Glass, [a, b], [low, high], [part(0.4), part(0.6)]);
        let between = |from: f64, to: f64, panes: u32| -> Vec<[f64; 2]> {
            let step = (to - from) / f64::from(panes);
            // Too many would leave no glass.
            let wide = BAR.min(step / 2.0) / 2.0;
            let at = (1..panes).map(|i| from + step * f64::from(i));
            at.map(|x| [x - wide, x + wide]).collect()
        };
        let [across, up] = self.make.panes;
        let posts = between(a, b, across);
        // The others stop at those that stand up, so that no two overlap.
        let mut starts = vec![a];
        starts.extend(posts.iter().map(|p| p[1]));
        let mut ends: Vec<f64> = posts.iter().map(|p| p[0]).collect();
        ends.push(b);
        for post in &posts {
            self.add(bars, *post, [low, high], within);
        }
        for rail in between(low, high, up) {
            for (from, to) in starts.iter().zip(&ends) {
                self.add(bars, [*from, *to], rail, within);
            }
        }
    }

    /// Glass in a thin frame of its own.
    fn sash(&mut self, [a, b]: [f64; 2], [low, high]: [f64; 2], within: [f64; 2], edge: f64) {
        let edge = edge.min((b - a) / 4.0).min((high - low) / 4.0);
        let (from, to) = (a + edge, b - edge);
        self.add(Piece::Panel, [a, from], [low, high], within);
        self.add(Piece::Panel, [to, b], [low, high], within);
        self.add(Piece::Panel, [from, to], [low, low + edge], within);
        self.add(Piece::Panel, [from, to], [high - edge, high], within);
        let glass = [low + edge, high - edge];
        self.glass([from, to], glass, within, Piece::Panel);
    }
}

impl Design {
    /// Whether there is glass in it.
    pub fn is_glazed(self) -> bool {
        !matches!(
            self,
            Self::SingleDoor
                | Self::DoubleDoor
                | Self::Doorway
                | Self::GarageDoor
                | Self::PocketDoor
        )
    }

    /// How many leaves one that folds has.
    pub fn folds(width: f64) -> usize {
        ((width / 800.0).round() as usize).clamp(2, 10)
    }

    /// What one is built of in an opening, shut. `thickness` is of the wall.
    pub fn parts(
        self,
        along: [f64; 2],
        up: [f64; 2],
        thickness: f64,
        opens_out: bool,
        make: &OpeningMake,
    ) -> Vec<OpeningPart> {
        let ([start, end], [low, high]) = (along, up);
        let frame = make
            .frame_width
            .min((end - start) / 4.0)
            .min((high - low) / 4.0);
        let (from, to, head) = (start + frame, end - frame, high - frame);
        let mut b = Builder {
            make: *make,
            depths: make.depths(thickness),
            parts: vec![],
        };
        let all = [0.0, 1.0];
        b.add(Piece::Frame, [start, from], up, all);
        b.add(Piece::Frame, [to, end], up, all);
        b.add(Piece::Frame, [from, to], [head, high], all);
        // Doors reach the floor, and windows have a frame under them.
        let foot = match self.category() {
            crate::Category::Doors => low,
            _ => {
                b.add(Piece::Frame, [from, to], [low, low + frame], all);
                low + frame
            }
        };
        // Leaves sit towards the face they open from.
        let leaf = match opens_out {
            true => [0.0, 1.0 / 3.0],
            false => [2.0 / 3.0, 1.0],
        };
        let (middle, width, tall) = ((from + to) / 2.0, to - from, [foot, head]);
        let edge = frame * 0.8;
        // Far enough apart to see where two leaves meet.
        let gap = 2.0;
        let halves = [[from, middle - gap], [middle + gap, to]];
        let behind = [[1.0 / 6.0, 7.0 / 15.0], [8.0 / 15.0, 5.0 / 6.0]];
        match self {
            Self::Doorway => {}
            Self::SingleDoor => b.add(Piece::Panel, [from, to], tall, leaf),
            Self::PocketDoor => b.add(Piece::Panel, [from, to], tall, [1.0 / 3.0, 2.0 / 3.0]),
            Self::DoubleDoor => {
                for half in halves {
                    b.add(Piece::Panel, half, tall, leaf);
                }
            }
            Self::GarageDoor => {
                // Level sections, each about as tall as the next.
                let count = ((head - foot) / 550.0).round().max(1.0);
                let step = (head - foot) / count;
                for i in 0..count as usize {
                    let at = foot + step * i as f64;
                    let above = if i + 1 == count as usize { 0.0 } else { 6.0 };
                    let up = [at, at + step - above];
                    b.add(Piece::Panel, [from, to], up, [2.0 / 3.0, 1.0]);
                }
            }
            Self::GlazedDoor => b.sash([from, to], tall, leaf, STILE),
            Self::GlazedDoubleDoor => {
                for half in halves {
                    b.sash(half, tall, leaf, STILE);
                }
            }
            Self::FoldingDoor => {
                let count = Self::folds(end - start);
                let step = width / count as f64;
                for i in 0..count {
                    let at = from + step * i as f64;
                    let half = [at + gap / 2.0, at + step - gap / 2.0];
                    b.sash(half, tall, leaf, STILE * 0.7);
                }
            }
            Self::FixedWindow => {
                b.glass([from, to], tall, [1.0 / 6.0, 5.0 / 6.0], Piece::Frame);
            }
            Self::CasementWindow | Self::TopHungWindow => b.sash([from, to], tall, leaf, edge),
            Self::DoubleCasementWindow => {
                for half in halves {
                    b.sash(half, tall, leaf, edge);
                }
            }
            Self::SlidingDoor | Self::SlidingWindow => {
                // The halves overlap a little, one in front of the other.
                let lap = width * 0.03;
                b.sash([from, middle + lap], tall, behind[0], edge);
                b.sash([middle - lap, to], tall, behind[1], edge);
            }
            Self::SashWindow => {
                // The one at the top is outside, so that rain runs off.
                let (middle, lap) = ((foot + head) / 2.0, edge / 2.0);
                b.sash([from, to], [middle - lap, head], behind[0], edge);
                b.sash([from, to], [foot, middle + lap], behind[1], edge);
            }
        }
        b.parts
    }
}

impl WallOpening {
    /// What it is built of, in its wall: distances along that, and elevations.
    pub fn parts(&self, wall: &WallShape) -> Vec<OpeningPart> {
        let Some(design) = self.design else {
            return vec![];
        };
        let up = [
            self.bottom.max(wall.geometry.base_elevation),
            self.top.min(wall.highest()),
        ];
        if up[1] <= up[0] {
            return vec![];
        }
        let [out, inside] = wall.across(self.from);
        let thick = (out.x - inside.x).hypot(out.y - inside.y).max(1.0);
        design.parts([self.from, self.to], up, thick, self.opens_out, &self.make)
    }
}

impl Document {
    /// The sizes that a type of door or window gives its frame.
    pub fn opening_make(&self, type_id: ElementId) -> OpeningMake {
        let usual = OpeningMake::default();
        let Ok(kind) = self.type_record(type_id) else {
            return usual;
        };
        let get = |b: BuiltIn| {
            let value = kind.values.get(&b.into());
            value.filter(|v| check_make(b, v).is_ok())
        };
        let length = |b, usual| match get(b) {
            Some(Value::Length(v)) => *v,
            _ => usual,
        };
        let count = |b| match get(b) {
            Some(Value::Integer(v)) => *v as u32,
            _ => 1,
        };
        OpeningMake {
            frame_width: length(BuiltIn::FrameWidth, usual.frame_width),
            frame_depth: length(BuiltIn::FrameDepth, usual.frame_depth),
            setback: length(BuiltIn::FrameSetback, usual.setback),
            panes: [count(BuiltIn::PanesAcross), count(BuiltIn::PanesUp)],
        }
    }
}

/// Whether one of those sizes will do.
pub(crate) fn check_make(b: BuiltIn, value: &Value) -> Result<()> {
    let is_fine = match (b, value) {
        (BuiltIn::FrameWidth, Value::Length(v)) => (5.0..=500.0).contains(v),
        (BuiltIn::FrameDepth | BuiltIn::FrameSetback, Value::Length(v)) => {
            (0.0..=2000.0).contains(v)
        }
        (BuiltIn::PanesAcross | BuiltIn::PanesUp, Value::Integer(v)) => {
            (1..=MOST_PANES).contains(v)
        }
        (BuiltIn::PostSpacing, Value::Length(v)) => (100.0..=5000.0).contains(v),
        (BuiltIn::PostWidth, Value::Length(v)) => (10.0..=200.0).contains(v),
        (BuiltIn::BalusterSpacing, Value::Length(v)) => *v == 0.0 || (50.0..=500.0).contains(v),
        (BuiltIn::LowerRails, Value::Integer(v)) => (0..=crate::rails::MOST_RAILS).contains(v),
        _ => true,
    };
    if is_fine {
        return Ok(());
    }
    let limits = match b {
        BuiltIn::FrameWidth => "from 5 to 500 mm",
        BuiltIn::PanesAcross | BuiltIn::PanesUp => "from 1 to 12",
        BuiltIn::PostSpacing => "from 100 to 5000 mm",
        BuiltIn::PostWidth => "from 10 to 200 mm",
        BuiltIn::LowerRails => "from 0 to 8",
        BuiltIn::BalusterSpacing => "from 50 to 500 mm, or is 0 for none",
        _ => "from 0 to 2000 mm",
    };
    Err(Error::InvalidValue(format!("{} goes {limits}", b.name())))
}
