//! Where the line from a tag to what it is about bends and ends.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::Drafting;
use crate::model::Shape;
use crate::transaction::{Transaction, check_points};
use crate::{BuildingModel, Document, Draft, ElementId, Point2, Result, Transform};

/// How the line of a tag goes, if it has one.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct TagLine {
    /// Where it ends, if that is not in the middle of what it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Point2>,
    /// Where it bends on the way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<Point2>,
}

impl TagLine {
    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn check(&self) -> Result<()> {
        check_points(&self.points())
    }

    pub(crate) fn points(&self) -> Vec<Point2> {
        [self.corner, self.end].into_iter().flatten().collect()
    }

    pub(crate) fn transform(&mut self, by: &Transform) {
        let points = [&mut self.corner, &mut self.end];
        points.into_iter().flatten().for_each(|p| *p = by.apply(*p));
    }

    /// From a tag to where it ends, which is at `anchor` if it is not said.
    pub fn path(&self, at: Point2, anchor: Point2) -> Vec<Point2> {
        let points = [Some(at), self.corner, Some(self.end.unwrap_or(anchor))];
        points.into_iter().flatten().collect()
    }
}

impl Document {
    pub fn tag_line(&self, id: ElementId) -> Result<TagLine> {
        match &self.instance(id)?.shape {
            Shape::Tag(tag) => Ok(tag.line),
            Shape::Drafting(Drafting {
                kind: Draft::Tag { line, .. },
                ..
            }) => Ok(*line),
            _ => Err(wrong_kind(id, "tag")),
        }
    }
}

impl Transaction<'_> {
    /// Has the line of a tag go another way.
    pub fn set_tag_line(&mut self, id: ElementId, to: TagLine) -> Result<()> {
        self.tag_line(id)?;
        to.check()?;
        self.update_instance(id, |i| match &mut i.shape {
            Shape::Tag(tag) => tag.line = to,
            Shape::Drafting(d) => {
                if let Draft::Tag { line, .. } = &mut d.kind {
                    *line = to;
                }
            }
            _ => {}
        })
    }

    /// Lets the line of a tag end anywhere, starting from where it does, or
    /// has it end at what it is about again.
    pub(crate) fn free_tag_line(&mut self, id: ElementId, is_free: bool) -> Result<()> {
        let mut line = self.tag_line(id)?;
        if line.end.is_some() == is_free {
            return Ok(());
        }
        line.end = match &self.instance(id)?.shape {
            _ if !is_free => None,
            Shape::Tag(tag) => self.anchor(tag.target),
            Shape::Drafting(Drafting {
                side: Some(side),
                kind: Draft::Tag { target, .. },
                ..
            }) => self.side_anchor(*side, *target, &BuildingModel::new(self)),
            _ => None,
        };
        self.set_tag_line(id, line)
    }
}
