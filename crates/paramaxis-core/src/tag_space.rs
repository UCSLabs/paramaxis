//! Tags that keep off each other and off whatever else is written on a view.

use std::collections::{BTreeMap, BTreeSet};

use crate::drafting::{Drafting, away, long};
use crate::model::Shape;
use crate::{
    Annotation, BuildingModel, Category, Document, Draft, Drawn, ElementId, Line2, NoteShape,
    PasteOn, Point2, Result, TextAlign, Transaction, Value,
};

/// How tall the letters of tags are, in millimetres on paper.
const LETTERS: f64 = 2.5;
/// How far each line of writing is from the next, in heights of its letters.
const LINES: f64 = 1.6;
/// How far apart writing is kept, in millimetres on paper.
const GAP: f64 = 0.6;
/// The furthest that a tag is moved, in millimetres on paper.
const FURTHEST: i32 = 50;
/// One whose edge is further than this from where it was needs a line to what
/// it is about.
const LOOSE: f64 = 5.0;
/// How far apart the places that are tried for it are.
const STEP: i32 = 1;

/// Room that something takes up: a rectangle, which may be turned.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Space {
    at: Point2,
    /// Half of how wide and how high it is.
    half: [f64; 2],
    angle: f64,
}

impl Space {
    fn axes(&self) -> [(f64, f64); 2] {
        let (sin, cos) = self.angle.sin_cos();
        [(cos, sin), (-sin, cos)]
    }

    fn reach(&self) -> f64 {
        self.half[0].hypot(self.half[1])
    }

    /// How far a place is from its edge, or nothing if it is inside.
    fn gap(&self, p: Point2) -> f64 {
        let (x, y) = (p.x - self.at.x, p.y - self.at.y);
        let [(a, b), (c, d)] = self.axes();
        let [wide, tall] = self.half;
        let across = (x * a + y * b).abs() - wide;
        let up = (x * c + y * d).abs() - tall;
        across.max(0.0).hypot(up.max(0.0))
    }

    /// Whether two are nearer to each other than a gap.
    fn meets(&self, other: &Self, gap: f64) -> bool {
        let (x, y) = (other.at.x - self.at.x, other.at.y - self.at.y);
        if x.hypot(y) > self.reach() + other.reach() + gap {
            return false;
        }
        // They are apart if they are so along an edge of either.
        let width = |s: &Self, (u, v): (f64, f64)| {
            let parts = s.axes().into_iter().zip(s.half);
            parts
                .map(|((a, b), half)| (a * u + b * v).abs() * half)
                .sum::<f64>()
        };
        let mut ways = self.axes().into_iter().chain(other.axes());
        ways.all(|way| {
            let between = (x * way.0 + y * way.1).abs();
            between < width(self, way) + width(other, way) + gap - 1e-6
        })
    }
}

/// The space of a line, which takes up no width.
fn along(line: Line2) -> Space {
    let (x, y) = line.direction_at(0.0);
    Space {
        at: line.at(line.length() / 2.0),
        half: [line.length() / 2.0, 0.0],
        angle: y.atan2(x),
    }
}

/// How wide and high some lines of writing are, halved, for letters of some
/// height. A little more than they need, as nothing here knows the font.
fn half_of(text: &str, letters: f64) -> [f64; 2] {
    let widest = text.lines().map(long).fold(0.0, f64::max);
    let lines = text.lines().count().max(1) as f64;
    // Letters are as tall as their capitals here, and wider than that for it.
    [
        widest * letters * 1.4 / 2.0,
        letters * (LINES / 2.0 * (lines - 1.0) + 0.7),
    ]
}

/// About how a value is written.
fn written(value: Option<&Value>) -> String {
    match value {
        Some(value) => crate::schedule::plain(value),
        None => "?".into(),
    }
}

fn of_note(shape: &NoteShape, paper: f64) -> Space {
    let (note, letters) = (&shape.note, shape.height);
    let mut half = half_of(&note.text, letters);
    if let Some(width) = note.width {
        let lines = note.text.lines().map(|l| {
            let long = long(l) * letters * 1.4;
            (long / width).ceil().max(1.0)
        });
        let lines = lines.sum::<f64>().max(1.0);
        half = [
            half[0].min(width / 2.0),
            letters * (LINES / 2.0 * (lines - 1.0) + 0.7),
        ];
    }
    let aside = match note.align {
        TextAlign::Left => half[0],
        TextAlign::Center => 0.0,
        TextAlign::Right => -half[0],
    };
    // It hangs from its first line.
    let down = half[1] - letters * 0.7;
    Space {
        at: Point2::new(note.at.x + aside * paper, note.at.y - down * paper),
        half: half.map(|v| v * paper),
        angle: 0.0,
    }
}

fn of_drawn(drawn: &Drawn, paper: f64) -> Vec<Space> {
    let letters = drawn.height.unwrap_or(LETTERS);
    let words = drawn.label.iter().chain(&drawn.numbers);
    let words = words.map(|(at, text)| Space {
        at: *at,
        half: half_of(text, letters).map(|v| v * paper),
        angle: 0.0,
    });
    let own = drawn.words.iter().map(|w| Space {
        at: w.at,
        half: half_of(&w.says, w.height).map(|v| v * paper),
        angle: w.angle,
    });
    let note = drawn.note.iter().map(|n| of_note(n, paper));
    words.chain(own).chain(note).collect()
}

/// The room that something written takes up.
fn spaces(annotation: &Annotation, paper: f64) -> Vec<Space> {
    match annotation {
        Annotation::Tag {
            at,
            value,
            category,
            angle,
            ..
        } => vec![of_tag((*at, *angle), value.as_ref(), *category, paper)],
        Annotation::Note(note) => vec![of_note(note, paper)],
        Annotation::Drawn(_, drawn) => of_drawn(drawn, paper),
        Annotation::Dimension(shape) => {
            let letters = shape.style.height;
            let parts = shape.points.windows(2).zip(&shape.lengths);
            let parts = parts.filter(|(ends, _)| away(ends[0], ends[1]) > 1e-3);
            let parts = parts.flat_map(|(ends, length)| {
                let line = along(Line2::new(ends[0], ends[1]));
                let (sin, cos) = line.angle.sin_cos();
                let above = letters * 1.1 * paper;
                let words = Space {
                    at: Point2::new(line.at.x - sin * above, line.at.y + cos * above),
                    half: half_of(&shape.text(*length), letters).map(|v| v * paper),
                    angle: line.angle,
                };
                [line, words]
            });
            parts.collect()
        }
    }
}

fn of_tag(
    (at, angle): (Point2, f64),
    value: Option<&Value>,
    category: Category,
    paper: f64,
) -> Space {
    let [wide, tall] = half_of(&written(value), LETTERS);
    // It has a frame, and is round for some.
    let wide = wide.max(LETTERS / 2.0) + 1.2;
    let tall = match category {
        Category::Doors => wide.max(tall),
        _ => tall.max(LETTERS),
    };
    Space {
        at,
        half: [wide * paper, tall * paper],
        angle,
    }
}

/// What came of keeping tags apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TagsApart {
    pub moved: usize,
    /// Those on something else still, as there is no room near them.
    pub left: usize,
}

impl Document {
    /// How many millimetres each one on paper stands for, on a view.
    fn paper_on(&self, on: PasteOn) -> f64 {
        f64::from(match on {
            PasteOn::Plan(view) => self.view_scale(view).unwrap_or(100),
            PasteOn::Side(side) => self.side_scale(side),
        })
    }

    /// All that is written on a view, and the room that it takes up.
    fn spaces_on(&self, on: PasteOn, model: &BuildingModel) -> Vec<(ElementId, Vec<Space>)> {
        let paper = self.paper_on(on);
        let all = match on {
            PasteOn::Plan(view) => self.annotations(view, model),
            PasteOn::Side(side) => self.written_on(side, paper, model),
        };
        let all = all.iter().map(|(id, a)| (*id, spaces(a, paper)));
        let mut all: Vec<_> = all.filter(|(_, s)| !s.is_empty()).collect();
        if let PasteOn::Plan(view) = on
            && let Ok(kind) = self.view_kind(view)
        {
            // Rooms say what they are by themselves until they have a tag.
            let tagged: BTreeSet<_> = self.tagged(view).into_iter().collect();
            let rooms = model.rooms().values();
            let rooms = rooms.filter(|r| r.level == kind.level() && !tagged.contains(&r.id));
            all.extend(rooms.map(|r| {
                let space = Space {
                    at: r.position,
                    half: half_of(&r.says().join("\n"), LETTERS).map(|v| v * paper),
                    angle: 0.0,
                };
                (r.id, vec![space])
            }));
        }
        all
    }

    /// Every tag on a view.
    pub fn tags_on(&self, on: PasteOn) -> Vec<ElementId> {
        let tags = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Tag(_) | Shape::Drafting(_) => self.tag_at(id, on).map(|_| id),
            _ => None,
        });
        tags.collect()
    }

    /// The part of a view that shows, if it is cropped.
    fn shown_of(&self, on: PasteOn) -> Option<[Point2; 2]> {
        match on {
            PasteOn::Plan(view) => self.crop(view),
            PasteOn::Side(side) => {
                let crop = self.upright(Some(side)).cropped_to()?;
                Some([crop.low, crop.high].map(|[x, y]| Point2::new(x, y)))
            }
        }
    }
}

impl Transaction<'_> {
    /// Moves those of some tags that are on other writing to the nearest place
    /// that is clear. One that goes far gets a line to what it is about. Those
    /// that are pinned or in groups stay.
    pub fn keep_tags_apart(
        &mut self,
        on: PasteOn,
        tags: &BTreeSet<ElementId>,
        model: &BuildingModel,
    ) -> Result<TagsApart> {
        let paper = self.paper_on(on);
        let gap = GAP * paper;
        let all = self.spaces_on(on, model);
        let is_free = |id: &ElementId| {
            tags.contains(id)
                && self.tag_at(*id, on).is_some()
                && !self.is_pinned(*id)
                && self.group_of(*id).is_none()
        };
        let (free, fixed): (Vec<_>, Vec<_>) = all.into_iter().partition(|(id, _)| is_free(id));
        let mut settled: Vec<Space> = fixed.into_iter().flat_map(|(_, s)| s).collect();
        let mut waiting: BTreeMap<ElementId, Space> =
            free.into_iter().map(|(id, s)| (id, s[0])).collect();
        let mut order: Vec<_> = waiting.iter().map(|(id, s)| (*id, s.at)).collect();
        // From the top, and from left to right, as they are read.
        order.sort_by(|(_, a), (_, b)| b.y.total_cmp(&a.y).then(a.x.total_cmp(&b.x)));
        let offsets = offsets();
        let shown = self.shown_of(on);
        let is_shown = |p: Point2| {
            shown.is_none_or(|[a, b]| p.x >= a.x && p.x <= b.x && p.y >= a.y && p.y <= b.y)
        };
        let mut done = TagsApart::default();
        for (id, at) in order {
            let Some(space) = waiting.remove(&id) else {
                continue;
            };
            if !settled.iter().any(|s| space.meets(s, gap)) {
                settled.push(space);
                continue;
            }
            let furthest = f64::from(FURTHEST) * 1.5 * paper + space.reach() + gap;
            let near = settled.iter().chain(waiting.values());
            let near = near.filter(|s| away(s.at, at) <= furthest + s.reach());
            let near: Vec<_> = near.copied().collect();
            let [(x, y), (u, v)] = space.axes();
            let place = |&(along, across): &(f64, f64)| {
                let (along, across) = (along * paper, across * paper);
                Point2::new(at.x + x * along + u * across, at.y + y * along + v * across)
            };
            let was_shown = is_shown(at);
            let clear = offsets.iter().map(place).find(|at| {
                let space = Space { at: *at, ..space };
                (is_shown(*at) || !was_shown) && !near.iter().any(|s| space.meets(s, gap))
            });
            let Some(to) = clear else {
                done.left += 1;
                settled.push(space);
                continue;
            };
            let moved = Space { at: to, ..space };
            settled.push(moved);
            done.moved += 1;
            self.put_tag(id, to, moved.gap(at) > LOOSE * paper)?;
        }
        Ok(done)
    }

    /// Puts a tag somewhere, and gives it a line if it is to have one. Where
    /// that goes stays as it is.
    fn put_tag(&mut self, id: ElementId, to: Point2, has_line: bool) -> Result<()> {
        self.update_instance(id, |i| match &mut i.shape {
            Shape::Tag(tag) => {
                tag.at = to;
                tag.leader |= has_line;
            }
            Shape::Drafting(Drafting {
                kind: Draft::Tag { at, leader, .. },
                ..
            }) => {
                *at = to;
                *leader |= has_line;
            }
            _ => {}
        })
    }
}

/// The places to try, as millimetres on paper along a tag and across it, the
/// nearest first. Beside what it is about is better than further off from it.
fn offsets() -> Vec<(f64, f64)> {
    let steps = || (-FURTHEST / STEP..=FURTHEST / STEP).map(|i| f64::from(i * STEP));
    let mut all: Vec<_> = steps()
        .flat_map(|x| steps().map(move |y| (x, y)))
        .filter(|(x, y)| (*x, *y) != (0.0, 0.0))
        .collect();
    let far = |(x, y): &(f64, f64)| x.hypot(y * 1.2);
    all.sort_by(|a, b| far(a).total_cmp(&far(b)));
    all
}
