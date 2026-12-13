//! Sections that jog: one line cut into parts, each some way in front of the
//! rest or beyond it.

use crate::document::wrong_kind;
use crate::model::{Section, Shape};
use crate::{Document, ElementId, Error, Line2, Point2, Result, Transaction};

/// No part of a section is shorter than this, and none sees less far.
const SHORTEST: f64 = 100.0;
/// As many parts as views can be drawn with.
pub const MOST_STEPS: usize = 8;

/// Part of a section, which cuts some way beyond its line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionStep {
    /// How far along the line it goes.
    pub from: f64,
    pub to: f64,
    /// Less than 0 in front of it.
    pub beyond: f64,
}

fn refuse<T>(why: &str) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}

/// The way along a line, and the way that a section on it looks.
fn ways(line: Line2) -> [(f64, f64); 2] {
    let (x, y) = line.direction_at(0.0);
    [(x, y), (-y, x)]
}

fn place(line: Line2, along: f64, beyond: f64) -> Point2 {
    let [(x, y), (u, v)] = ways(line);
    let from = line.start;
    Point2::new(
        from.x + x * along + u * beyond,
        from.y + y * along + v * beyond,
    )
}

/// How far along a line a point is, and how far beyond it.
fn measure(line: Line2, p: Point2) -> (f64, f64) {
    let [along, beyond] = ways(line);
    let (x, y) = (p.x - line.start.x, p.y - line.start.y);
    (x * along.0 + y * along.1, x * beyond.0 + y * beyond.1)
}

impl Section {
    pub fn steps(&self) -> Vec<SectionStep> {
        let length = self.line.length();
        let starts = match self.jogs.first() {
            Some([along, _]) if *along <= 0.0 => vec![],
            _ => vec![[0.0, 0.0]],
        };
        let starts: Vec<_> = starts
            .into_iter()
            .chain(self.jogs.iter().copied())
            .collect();
        let ends = starts.iter().skip(1).map(|[along, _]| *along);
        let ends = ends.chain([length]);
        let steps = starts.iter().zip(ends);
        let steps = steps.map(|([from, beyond], to)| SectionStep {
            from: *from,
            to,
            beyond: *beyond,
        });
        steps.collect()
    }

    fn set_steps(&mut self, steps: &[SectionStep]) {
        self.jogs = match steps {
            [only] if only.beyond == 0.0 => vec![],
            _ => steps.iter().map(|s| [s.from, s.beyond]).collect(),
        };
    }

    /// Turns round what is along it, when its line is.
    pub fn turn(&mut self, also_beyond: bool) {
        let length = self.line.length();
        let steps = self.steps().into_iter().rev().map(|s| SectionStep {
            from: length - s.to,
            to: length - s.from,
            beyond: if also_beyond { -s.beyond } else { s.beyond },
        });
        self.set_steps(&steps.collect::<Vec<_>>());
    }

    pub fn check(&self) -> Result<()> {
        let sound = |[along, beyond]: &[f64; 2]| along.is_finite() && beyond.is_finite();
        let steps = self.steps();
        if !self.jogs.iter().all(sound) || steps.iter().any(|s| s.to - s.from < SHORTEST - 0.01) {
            return refuse("every part of a section needs some length");
        }
        if steps.len() > MOST_STEPS {
            return refuse("a section can have eight parts at most");
        }
        if steps.iter().any(|s| s.beyond > self.depth - SHORTEST) {
            return refuse("part of the section would be beyond what it sees");
        }
        Ok(())
    }
}

impl Document {
    /// The parts of a section, of which there is one if it is straight.
    pub fn section_steps(&self, id: ElementId) -> Result<Vec<SectionStep>> {
        self.section(id).map(Section::steps)
    }

    /// A section as it is drawn in plan, from corner to corner.
    pub fn section_path(&self, id: ElementId) -> Result<Vec<Point2>> {
        let section = self.section(id)?;
        Ok(path(section.line, &section.steps()))
    }

    /// Where the parts of a section can be taken hold of in plan: each part in
    /// its middle, and then each jog.
    pub fn section_grips(&self, id: ElementId) -> Result<Vec<Point2>> {
        let section = self.section(id)?;
        let (line, steps) = (section.line, section.steps());
        let parts = steps
            .iter()
            .map(|s| place(line, (s.from + s.to) / 2.0, s.beyond));
        let jogs = steps
            .windows(2)
            .map(|w| place(line, w[0].to, (w[0].beyond + w[1].beyond) / 2.0));
        Ok(parts.chain(jogs).collect())
    }

    /// A section with one of those dragged to a place. A part goes nearer or
    /// further, and a jog along. `step` is what distances are rounded to, and
    /// parts catch on those beside them.
    pub fn section_dragged(
        &self,
        id: ElementId,
        grip: usize,
        to: Point2,
        step: f64,
    ) -> Result<Vec<Point2>> {
        let section = self.dragged(id, grip, to, step)?;
        Ok(path(section.line, &section.steps()))
    }

    fn dragged(&self, id: ElementId, grip: usize, to: Point2, step: f64) -> Result<Section> {
        let mut section = self.section(id)?.clone();
        let mut steps = section.steps();
        let (along, beyond) = measure(section.line, to);
        let round = |v: f64| (v / step).round() * step;
        if let Some(jog) = grip.checked_sub(steps.len()) {
            let Some([before, after]) = steps.get_mut(jog..jog + 2) else {
                return Err(Error::NotFound(id));
            };
            let (low, high) = (before.from + SHORTEST, after.to - SHORTEST);
            let at = round(along).clamp(low, high.max(low));
            (before.to, after.from) = (at, at);
        } else {
            let sides = [grip.checked_sub(1), Some(grip + 1)];
            let sides = sides.into_iter().flatten().filter_map(|i| steps.get(i));
            let mut level = sides.map(|s| s.beyond).chain([0.0]);
            let caught = level.find(|b| (b - beyond).abs() <= step * 2.0);
            steps[grip].beyond = caught.unwrap_or_else(|| round(beyond));
            // Parts that are level again are one.
            let mut merged: Vec<SectionStep> = vec![];
            for (i, step) in steps.into_iter().enumerate() {
                let beside = i == grip || i == grip + 1;
                match merged.last_mut() {
                    Some(last) if beside && (last.beyond - step.beyond).abs() < 0.01 => {
                        last.to = step.to;
                    }
                    _ => merged.push(step),
                }
            }
            steps = merged;
        }
        section.set_steps(&steps);
        section.check()?;
        Ok(section)
    }
}

/// The corners of a section in plan.
fn path(line: Line2, steps: &[SectionStep]) -> Vec<Point2> {
    let ends = steps
        .iter()
        .flat_map(|s| [(s.from, s.beyond), (s.to, s.beyond)]);
    ends.map(|(along, beyond)| place(line, along, beyond))
        .collect()
}

impl Transaction<'_> {
    /// Cuts a section in two at the point nearest to `at`, so that each part
    /// can be moved by itself.
    pub fn split_section(&mut self, id: ElementId, at: Point2) -> Result<()> {
        let mut section = self.section(id)?.clone();
        let (along, _) = measure(section.line, at);
        let mut steps = section.steps();
        let Some(i) = steps.iter().position(|s| along > s.from && along < s.to) else {
            return refuse("that is not on the section");
        };
        let after = SectionStep {
            from: along,
            ..steps[i]
        };
        steps[i].to = along;
        steps.insert(i + 1, after);
        section.set_steps(&steps);
        self.put_section(id, section)
    }

    /// Drags part of a section, or a jog in it. See
    /// [`section_dragged`](Document::section_dragged).
    pub fn drag_section(
        &mut self,
        id: ElementId,
        grip: usize,
        to: Point2,
        step: f64,
    ) -> Result<()> {
        if self.is_pinned(id) {
            return refuse("it is pinned");
        }
        let section = self.dragged(id, grip, to, step)?;
        self.put_section(id, section)
    }

    pub(crate) fn put_section(&mut self, id: ElementId, section: Section) -> Result<()> {
        section.check()?;
        self.update_instance(id, |i| {
            if let Shape::Section(_) = &i.shape {
                i.shape = Shape::Section(section);
            }
        })?;
        self.section(id).map_err(|_| wrong_kind(id, "section"))?;
        Ok(())
    }
}
