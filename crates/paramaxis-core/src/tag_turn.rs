//! Which way the writing of tags runs.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::Drafting;
use crate::model::Shape;
use crate::transaction::Transaction;
use crate::{BuildingModel, Document, Draft, ElementId, Error, Line2, Result, Side};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum TagTurn {
    #[default]
    Horizontal,
    /// Read from the right.
    Vertical,
    /// The way that what it is about runs.
    Along,
    /// In radians, anticlockwise.
    Angle(f64),
}

impl TagTurn {
    /// What it can be, with no angle yet.
    pub const ALL: [Self; 4] = [
        Self::Horizontal,
        Self::Vertical,
        Self::Along,
        Self::Angle(0.0),
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Along => "Along it",
            Self::Angle(_) => "At an angle",
        }
    }

    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::Horizontal
    }

    pub(crate) fn check(self) -> Result<()> {
        match self {
            Self::Angle(by) if !by.is_finite() => {
                Err(Error::InvalidValue("an angle is a number".into()))
            }
            _ => Ok(()),
        }
    }
}

/// The same line of writing, but never upside down: from left to right, or
/// failing that upwards.
pub(crate) fn readable(angle: f64) -> f64 {
    use std::f64::consts::{FRAC_PI_2, PI};
    let turned = angle.rem_euclid(PI);
    // A little past upright still reads upwards.
    match turned > FRAC_PI_2 + 1e-6 {
        true => turned - PI,
        false => turned,
    }
}

impl Document {
    /// Which way a tag was told to run.
    pub fn tag_turn(&self, id: ElementId) -> Result<TagTurn> {
        match &self.instance(id)?.shape {
            Shape::Tag(tag) => Ok(tag.turn),
            Shape::Drafting(Drafting {
                kind: Draft::Tag { turn, .. },
                ..
            }) => Ok(*turn),
            _ => Err(wrong_kind(id, "tag")),
        }
    }

    /// The angle in plan that something runs at, if it runs any way.
    fn runs_at(&self, id: ElementId) -> Option<f64> {
        let of = |line: Line2| {
            let (x, y) = line.direction_at(line.length() / 2.0);
            (line.length() > 1.0).then(|| y.atan2(x))
        };
        if let Ok(opening) = self.opening(id) {
            let line = self.wall_geometry(opening.host).ok()?.location_line;
            let (x, y) = line.direction_at(opening.along);
            return Some(y.atan2(x));
        }
        if let Ok(wall) = self.wall_geometry(id) {
            return of(wall.location_line);
        }
        if let Ok(component) = self.component(id) {
            return Some(component.rotation);
        }
        match self.plan_extent(id)[..] {
            [a, b] => of(Line2::new(a, b)),
            _ => None,
        }
    }

    /// The angle that a tag about something is written at on a plan.
    pub fn tag_angle(&self, turn: TagTurn, target: ElementId) -> f64 {
        match turn {
            TagTurn::Horizontal => 0.0,
            TagTurn::Vertical => std::f64::consts::FRAC_PI_2,
            TagTurn::Angle(by) => readable(by),
            TagTurn::Along => readable(self.runs_at(target).unwrap_or_default()),
        }
    }

    /// The same on an upright view, where what is taller than it is wide runs
    /// upwards.
    pub(crate) fn side_tag_angle(
        &self,
        side: Side,
        turn: TagTurn,
        target: ElementId,
        model: &BuildingModel,
    ) -> f64 {
        if turn != TagTurn::Along {
            return self.tag_angle(turn, target);
        }
        let boxes = self
            .look_of(side)
            .map(|look| model.seen_boxes(|p| look.across(p), Some(&[target].into())));
        let is_tall = boxes
            .and_then(|b| b.get(&target).copied())
            .is_some_and(|[a, b]| b.y - a.y > b.x - a.x);
        match is_tall {
            true => std::f64::consts::FRAC_PI_2,
            false => 0.0,
        }
    }
}

impl Transaction<'_> {
    /// Has the writing of a tag run another way.
    pub fn set_tag_turn(&mut self, id: ElementId, to: TagTurn) -> Result<()> {
        self.tag_turn(id)?;
        to.check()?;
        self.update_instance(id, |i| match &mut i.shape {
            Shape::Tag(tag) => tag.turn = to,
            Shape::Drafting(d) => {
                if let Draft::Tag { turn, .. } = &mut d.kind {
                    *turn = to;
                }
            }
            _ => {}
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_is_never_upside_down() {
        let degrees = |by: f64| readable(by.to_radians()).to_degrees().round();
        let all = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, -45.0].map(degrees);
        assert_eq!(all, [0.0, 45.0, 90.0, -45.0, 0.0, 45.0, 90.0, -45.0]);
    }
}
