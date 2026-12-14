//! Where the line from a tag to what it is about bends and ends.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::Drafting;
use crate::model::Shape;
use crate::transaction::{Transaction, check_points};
use crate::{
    BuildingModel, BuiltIn, Document, Draft, ElementId, Error, PasteOn, Point2, Result, Transform,
    Value,
};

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

/// Something that a tag is about, and how its line goes there.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TagHost {
    pub of: ElementId,
    #[serde(default, skip_serializing_if = "TagLine::is_usual")]
    pub line: TagLine,
}

/// The line from a tag to one thing that it is about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagEnd {
    pub of: ElementId,
    /// The middle of that.
    pub anchor: Point2,
    pub line: TagLine,
}

/// What a tag says of things that do not all say the same.
const VARIES: &str = "<varies>";

impl Shape {
    /// What it is about, if it is a tag.
    pub(crate) fn tag_hosts(&self) -> Vec<TagHost> {
        let (of, line, also) = match self {
            Self::Tag(tag) => (tag.target, tag.line, &tag.also),
            Self::Drafting(Drafting {
                kind: Draft::Tag {
                    target, line, also, ..
                },
                ..
            }) => (*target, *line, also),
            _ => return vec![],
        };
        let first = TagHost { of, line };
        [first].into_iter().chain(also.iter().copied()).collect()
    }

    /// Nothing changes if there are none, or if it is no tag.
    pub(crate) fn set_tag_hosts(&mut self, to: &[TagHost]) {
        let Some((first, rest)) = to.split_first() else {
            return;
        };
        match self {
            Self::Tag(tag) => {
                (tag.target, tag.line, tag.also) = (first.of, first.line, rest.to_vec());
            }
            Self::Drafting(Drafting {
                kind: Draft::Tag {
                    target, line, also, ..
                },
                ..
            }) => (*target, *line, *also) = (first.of, first.line, rest.to_vec()),
            _ => {}
        }
    }
}

impl Document {
    /// What a tag is about, with how its lines go there.
    pub fn tag_hosts(&self, id: ElementId) -> Result<Vec<TagHost>> {
        let hosts = self.instance(id)?.shape.tag_hosts();
        match hosts.is_empty() {
            true => Err(wrong_kind(id, "tag")),
            false => Ok(hosts),
        }
    }

    /// How the line of a tag goes to the first thing that it is about.
    pub fn tag_line(&self, id: ElementId) -> Result<TagLine> {
        Ok(self.tag_hosts(id)?[0].line)
    }

    /// Where a tag is, if that is on a plan or on an upright view.
    pub fn tag_at(&self, id: ElementId, on: PasteOn) -> Option<Point2> {
        match (&self.instance(id).ok()?.shape, on) {
            (Shape::Tag(tag), PasteOn::Plan(view)) => {
                (tag.view == self.whole_view(view)).then_some(tag.at)
            }
            (Shape::Drafting(d), PasteOn::Side(side)) if d.side == Some(side) => match d.kind {
                Draft::Tag { at, .. } => Some(at),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether the lines of a tag all bend at one place.
    pub fn is_tag_merged(&self, id: ElementId) -> bool {
        let hosts = self.tag_hosts(id).unwrap_or_default();
        let corner = hosts.first().and_then(|h| h.line.corner);
        corner.is_some() && hosts.iter().all(|h| h.line.corner == corner)
    }

    /// What a tag of some type says of all that it is about.
    pub(crate) fn tag_says_all(
        &self,
        hosts: &[TagHost],
        says: impl Fn(ElementId) -> Option<Value>,
    ) -> Option<Value> {
        let mut all = hosts.iter().map(|h| says(h.of));
        let first = all.next()?;
        match all.all(|other| other == first) {
            true => first,
            false => Some(Value::Text(VARIES.into())),
        }
    }

    fn tag_anchor(&self, id: ElementId, of: ElementId) -> Option<Point2> {
        match &self.instance(id).ok()?.shape {
            Shape::Drafting(Drafting {
                side: Some(side), ..
            }) => self.side_anchor(*side, of, &BuildingModel::new(self)),
            _ => self.anchor(of),
        }
    }
}

impl Transaction<'_> {
    /// Has a tag be about other things, all of one kind.
    pub fn set_tag_hosts(&mut self, id: ElementId, to: &[TagHost]) -> Result<()> {
        self.tag_hosts(id)?;
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        let Some(first) = to.first() else {
            return invalid("a tag is about something");
        };
        let kind = self.category(first.of)?;
        for (i, host) in to.iter().enumerate() {
            self.instance(host.of)?;
            host.line.check()?;
            if self.category(host.of)? != kind {
                return invalid("a tag is about things of one kind, such as doors");
            }
            if to[..i].iter().any(|h| h.of == host.of) {
                return invalid("a tag points to each thing once");
            }
        }
        self.update_instance(id, |i| i.shape.set_tag_hosts(to))
    }

    /// Has the line of a tag go another way to something that it is about.
    pub fn set_tag_line_to(&mut self, id: ElementId, of: ElementId, to: TagLine) -> Result<()> {
        let mut hosts = self.tag_hosts(id)?;
        match hosts.iter_mut().find(|h| h.of == of) {
            Some(host) => host.line = to,
            None => return Err(Error::InvalidValue("the tag is not about that".into())),
        }
        self.set_tag_hosts(id, &hosts)
    }

    /// The same for the first.
    pub fn set_tag_line(&mut self, id: ElementId, to: TagLine) -> Result<()> {
        let first = self.tag_hosts(id)?[0].of;
        self.set_tag_line_to(id, first, to)
    }

    /// Has a tag be about one more thing, with a line to each, or no longer
    /// about that if it was. It is always about something.
    pub fn toggle_tag_host(&mut self, id: ElementId, of: ElementId) -> Result<()> {
        let mut hosts = self.tag_hosts(id)?;
        match hosts.iter().position(|h| h.of == of) {
            Some(_) if hosts.len() == 1 => {
                let why = "that is all that the tag is about";
                return Err(Error::InvalidValue(why.into()));
            }
            Some(i) => drop(hosts.remove(i)),
            None => {
                // It bends with the others if they all do at one place.
                let merged = self.is_tag_merged(id) && hosts.len() > 1;
                let corner = hosts[0].line.corner.filter(|_| merged);
                let line = TagLine { end: None, corner };
                hosts.push(TagHost { of, line });
            }
        }
        self.set_tag_hosts(id, &hosts)?;
        match hosts.len() > 1 {
            true => self.set_parameter(id, BuiltIn::Leader, Value::YesNo(true)),
            false => Ok(()),
        }
    }

    /// Has the lines of a tag all bend at one place, as one line as far as
    /// that, or each go straight.
    pub fn merge_tag_lines(&mut self, id: ElementId, merged: bool) -> Result<()> {
        let mut hosts = self.tag_hosts(id)?;
        let mut corner = None;
        if merged {
            corner = hosts.iter().find_map(|h| h.line.corner);
            let ends = hosts
                .iter()
                .map(|h| h.line.end.or_else(|| self.tag_anchor(id, h.of)));
            let ends: Vec<_> = ends.flatten().collect();
            let at = match &self.instance(id)?.shape {
                Shape::Tag(tag) => Some(tag.at),
                Shape::Drafting(d) => d.kind.points().first().copied(),
                _ => None,
            };
            if let (None, Some(at), false) = (corner, at, ends.is_empty()) {
                // Halfway to the middle of them all.
                let count = ends.len() as f64;
                let x = ends.iter().map(|p| p.x).sum::<f64>() / count;
                let y = ends.iter().map(|p| p.y).sum::<f64>() / count;
                corner = Some(Point2::new((at.x + x) / 2.0, (at.y + y) / 2.0));
            }
        }
        hosts.iter_mut().for_each(|h| h.line.corner = corner);
        self.set_tag_hosts(id, &hosts)
    }

    /// Lets the lines of a tag end anywhere, starting from where they do, or
    /// has them end at what it is about again.
    pub(crate) fn free_tag_line(&mut self, id: ElementId, is_free: bool) -> Result<()> {
        let mut hosts = self.tag_hosts(id)?;
        for host in &mut hosts {
            host.line.end = match is_free {
                true => host.line.end.or_else(|| self.tag_anchor(id, host.of)),
                false => None,
            };
        }
        self.set_tag_hosts(id, &hosts)
    }
}
