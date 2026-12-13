//! Patterns of lines that drawings fill cut materials with.

use serde::{Deserialize, Serialize};

use crate::{Point2, Texture};

/// What a material is filled with where a drawing cuts it. Sizes are on paper,
/// so it looks the same at every scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Hatch {
    #[default]
    None,
    Diagonal,
    /// Diagonal lines two by two.
    Double,
    Crossed,
    /// Close diagonal lines.
    Close,
    /// Whole diagonal lines and broken ones in turn.
    Broken,
    /// Nearly upright lines, as the end of a plank has.
    Grain,
    Diamonds,
    Dots,
    /// Specks at every angle, as concrete has.
    Specks,
}

/// Lines side by side, with sizes in millimetres on paper.
struct Family {
    /// Anticlockwise from the right, in degrees.
    angle: f64,
    spacing: f64,
    /// How far across the first is.
    offset: f64,
    dash: Option<Dash>,
}

struct Dash {
    on: f64,
    off: f64,
    /// How much further along it starts on each line than on the last.
    stagger: f64,
}

const fn whole(angle: f64, spacing: f64, offset: f64) -> Family {
    Family {
        angle,
        spacing,
        offset,
        dash: None,
    }
}

const fn broken(angle: f64, spacing: f64, offset: f64, [on, off, stagger]: [f64; 3]) -> Family {
    Family {
        angle,
        spacing,
        offset,
        dash: Some(Dash { on, off, stagger }),
    }
}

/// More lines than this would only be a solid colour.
const MOST: f64 = 4000.0;

impl Hatch {
    pub const ALL: [Self; 10] = [
        Self::None,
        Self::Diagonal,
        Self::Double,
        Self::Crossed,
        Self::Close,
        Self::Broken,
        Self::Grain,
        Self::Diamonds,
        Self::Dots,
        Self::Specks,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Diagonal => "Diagonal",
            Self::Double => "Double diagonal",
            Self::Crossed => "Crosshatch",
            Self::Close => "Close diagonal",
            Self::Broken => "Broken diagonal",
            Self::Grain => "Grain",
            Self::Diamonds => "Diamonds",
            Self::Dots => "Dots",
            Self::Specks => "Specks",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }

    /// What drawings mostly have for something that looks like this.
    pub fn usual(texture: Texture) -> Self {
        match texture {
            Texture::Brick | Texture::RoofTiles | Texture::Tiles => Self::Diagonal,
            Texture::Block => Self::Crossed,
            Texture::Stone => Self::Broken,
            Texture::Concrete | Texture::Gravel => Self::Specks,
            Texture::Timber | Texture::Boards => Self::Grain,
            Texture::Plaster => Self::Dots,
            Texture::Metal => Self::Close,
            Texture::Plain | Texture::Glass | Texture::Grass | Texture::Carpet => Self::None,
        }
    }

    fn families(self) -> &'static [Family] {
        match self {
            Self::None => &[],
            Self::Diagonal => const { &[whole(45.0, 2.0, 0.0)] },
            Self::Double => const { &[whole(45.0, 3.0, 0.0), whole(45.0, 3.0, 0.7)] },
            Self::Crossed => const { &[whole(45.0, 2.5, 0.0), whole(135.0, 2.5, 0.0)] },
            Self::Close => const { &[whole(45.0, 0.8, 0.0)] },
            Self::Broken => {
                const {
                    &[
                        whole(45.0, 3.0, 0.0),
                        broken(45.0, 3.0, 1.5, [1.5, 0.8, 0.0]),
                    ]
                }
            }
            Self::Grain => const { &[whole(70.0, 1.2, 0.0)] },
            Self::Diamonds => const { &[whole(60.0, 2.4, 0.0), whole(120.0, 2.4, 0.0)] },
            Self::Dots => const { &[broken(0.0, 0.7, 0.35, [0.15, 1.1, 0.57])] },
            Self::Specks => {
                const {
                    &[
                        broken(20.0, 2.6, 0.4, [0.7, 4.3, 1.9]),
                        broken(80.0, 3.1, 1.1, [0.6, 5.1, 2.3]),
                        broken(140.0, 3.7, 0.2, [0.7, 4.7, 1.7]),
                        broken(0.0, 1.9, 0.9, [0.15, 2.7, 1.1]),
                    ]
                }
            }
        }
    }

    /// The least distance between its lines, in millimetres on paper.
    pub fn closest(self) -> f64 {
        let families = self.families().iter().map(|f| f.spacing);
        families.fold(f64::INFINITY, f64::min)
    }

    /// Its lines inside some loops, where one inside another is a hole. `paper`
    /// is how many millimetres there each one on paper stands for. They carry
    /// on from one shape to the next.
    pub fn lines(self, loops: &[&[Point2]], paper: f64) -> Vec<[Point2; 2]> {
        let mut found = vec![];
        for family in self.families() {
            family.add(loops, paper, &mut found);
        }
        found
    }
}

impl Family {
    fn add(&self, loops: &[&[Point2]], paper: f64, found: &mut Vec<[Point2; 2]>) {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let along = |p: &Point2| p.x * cos + p.y * sin;
        let across = |p: &Point2| p.y * cos - p.x * sin;
        let (spacing, offset) = (self.spacing * paper, self.offset * paper);
        let range = loops.iter().copied().flatten().map(across);
        let (low, high) = range.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
        let first = ((low - offset) / spacing).ceil();
        let last = ((high - offset) / spacing).floor();
        // Also not so if there is nothing to fill.
        let is_some = last - first < MOST && first <= last;
        if !is_some {
            return;
        }
        let mut at = vec![];
        for i in 0..=(last - first) as u32 {
            let k = first + f64::from(i);
            let level = k * spacing + offset;
            at.clear();
            for points in loops {
                for (i, a) in points.iter().enumerate() {
                    let b = &points[(i + 1) % points.len()];
                    let (p, q) = (across(a) - level, across(b) - level);
                    if (p > 0.0) != (q > 0.0) {
                        at.push(along(a) + (along(b) - along(a)) * p / (p - q));
                    }
                }
            }
            at.sort_by(f64::total_cmp);
            let mut add = |from: f64, to: f64| {
                let place = |t: f64| Point2::new(t * cos - level * sin, t * sin + level * cos);
                if to - from > 1e-6 {
                    found.push([place(from), place(to)]);
                }
            };
            for span in at.as_chunks::<2>().0 {
                let [from, to] = *span;
                let Some(Dash { on, off, stagger }) = &self.dash else {
                    add(from, to);
                    continue;
                };
                let step = (on + off) * paper;
                let start = (k * stagger * paper).rem_euclid(step);
                let before = ((from - start) / step).floor();
                if (to - from) / step > MOST {
                    continue;
                }
                for i in 0..=((to - from) / step).ceil() as u32 {
                    let begin = start + (before + f64::from(i)) * step;
                    add(begin.max(from), (begin + on * paper).min(to));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(low: f64, high: f64) -> Vec<Point2> {
        let corners = [(low, low), (high, low), (high, high), (low, high)];
        corners.map(|(x, y)| Point2::new(x, y)).to_vec()
    }

    fn length(lines: &[[Point2; 2]]) -> f64 {
        let each = lines.iter().map(|[a, b]| (a.x - b.x).hypot(a.y - b.y));
        each.sum()
    }

    #[test]
    fn lines_fill_what_is_inside_and_leave_holes() {
        for far in [0.0, 3.0e8] {
            let outer = square(far, far + 1000.0);
            let hole = square(far + 200.0, far + 800.0);
            let lines = Hatch::Diagonal.lines(&[&outer, &hole], 10.0);
            // As much line as there is area, for how far apart they are.
            let wanted = (1.0e6 - 0.36e6) / 20.0;
            assert!((length(&lines) / wanted - 1.0).abs() < 0.03);
            for [a, b] in &lines {
                let (x, y) = ((a.x + b.x) / 2.0 - far, (a.y + b.y) / 2.0 - far);
                let is_in = |low: f64, high: f64| [x, y].iter().all(|v| (low..high).contains(v));
                assert!(is_in(-0.1, 1000.1) && !is_in(200.1, 799.9), "{x} {y}");
                assert!(((b.x - a.x) - (b.y - a.y)).abs() < 1e-3, "at 45 degrees");
            }
        }
    }

    #[test]
    fn every_pattern_keeps_its_size_on_paper_and_has_an_end() {
        for hatch in Hatch::ALL {
            assert_eq!(Hatch::named(hatch.name()), Some(hatch));
            let shape = square(0.0, 2000.0);
            let [near, far] = [20.0, 40.0].map(|paper| hatch.lines(&[&shape], paper));
            if hatch == Hatch::None {
                assert!(near.is_empty());
                continue;
            }
            // Twice as far apart, so half as much.
            let ratio = length(&near) / length(&far);
            assert!((ratio - 2.0).abs() < 0.15, "{hatch:?} {ratio}");
            for p in near.iter().flatten() {
                assert!([p.x, p.y].iter().all(|v| (-0.01..2000.01).contains(v)));
            }
            assert!(hatch.lines(&[&square(0.0, 1.0e9)], 1.0).is_empty());
            assert!(hatch.lines(&[], 1.0).is_empty());
        }
    }
}
