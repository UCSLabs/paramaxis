//! Issues of the drawings: one list for the whole project, which clouds round
//! what has changed and sheets take theirs from.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::drafting::{Draft, Drafting, Drawn};
use crate::model::Shape;
use crate::slab::Loop;
use crate::transaction::Transaction;
use crate::{Document, ElementId, Error, Line2, Placed, Point2, Result, Sheet, Side, read_pairs};

/// How long each bump of a cloud is, in millimetres on paper.
pub const USUAL_ARC: f64 = 8.0;

/// What is drawn for the clouds of a revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CloudShow {
    None,
    Tag,
    #[default]
    Both,
}

impl CloudShow {
    pub const ALL: [Self; 3] = [Self::Both, Self::Tag, Self::None];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Tag => "Tag",
            Self::Both => "Cloud and tag",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Revision {
    /// Stays the same wherever it goes in the list.
    pub id: u32,
    /// The name of what numbers it. It has no number if there is none.
    pub numbering: Option<String>,
    pub date: String,
    pub description: String,
    /// Once it is, its clouds cannot be changed.
    pub issued: bool,
    pub issued_to: String,
    pub issued_by: String,
    pub show: CloudShow,
}

/// A way to number revisions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Numbering {
    pub name: String,
    /// A, B, C and so on, instead of 1, 2, 3.
    #[serde(default)]
    pub letters: bool,
    /// What the first is. One is A.
    pub start: u32,
    /// Numbers have noughts before them to be as long as this.
    pub digits: usize,
    pub prefix: String,
    pub suffix: String,
    /// Used instead of any of that, as far as it goes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<String>,
}

impl Numbering {
    fn plain(name: &str, prefix: &str, digits: usize) -> Self {
        Self {
            name: name.into(),
            letters: false,
            start: 1,
            digits,
            prefix: prefix.into(),
            suffix: String::new(),
            list: vec![],
        }
    }

    /// Those that there are until they are changed.
    pub fn usual() -> Vec<Self> {
        vec![
            Self::plain("Preliminary", "P", 2),
            Self::plain("Contractual", "C", 2),
            Self::plain("Numbers", "", 1),
            Self {
                letters: true,
                ..Self::plain("Letters", "", 1)
            },
        ]
    }

    /// What the one after so many others is called.
    pub fn at(&self, i: usize) -> String {
        if let Some(own) = self.list.get(i) {
            return own.clone();
        }
        let n = i - self.list.len() + self.start as usize;
        let n = match self.letters {
            false => format!("{n:0digits$}", digits = self.digits),
            true => {
                let (mut n, mut out) = (n.max(1), vec![]);
                while n > 0 {
                    out.push(b'A' + ((n - 1) % 26) as u8);
                    n = (n - 1) / 26;
                }
                out.iter().rev().map(|c| char::from(*c)).collect()
            }
        };
        format!("{}{n}{}", self.prefix, self.suffix)
    }
}

/// All the revisions of a project, the latest last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Revisions {
    pub all: Vec<Revision>,
    pub numberings: Vec<Numbering>,
    /// Whether each sheet counts its own from the start.
    pub per_sheet: bool,
    /// How long each bump of a cloud is, in millimetres on paper.
    pub arc: f64,
}

impl Default for Revisions {
    fn default() -> Self {
        Self {
            all: vec![],
            numberings: Numbering::usual(),
            per_sheet: false,
            arc: USUAL_ARC,
        }
    }
}

impl Revisions {
    pub fn get(&self, id: u32) -> Option<&Revision> {
        self.all.iter().find(|r| r.id == id)
    }

    /// The latest that has not been issued.
    pub(crate) fn open(&self) -> Option<u32> {
        let mut latest = self.all.iter().rev();
        latest.find(|r| !r.issued).map(|r| r.id)
    }

    /// Adds one after the rest, numbered like the last, and gives its id.
    pub fn add(&mut self) -> u32 {
        let id = self.all.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        let numbering = match self.all.last() {
            Some(last) => last.numbering.clone(),
            None => self.numberings.first().map(|n| n.name.clone()),
        };
        self.all.push(Revision {
            id,
            numbering,
            ..Revision::default()
        });
        id
    }

    /// Its number among those that count together, such as all on one sheet.
    /// Nothing if it has none.
    pub fn number(&self, id: u32, counts: impl Fn(u32) -> bool) -> String {
        let Some(revision) = self.get(id) else {
            return String::new();
        };
        let before = self.all.iter().take_while(|r| r.id != id);
        let before = before.filter(|r| r.numbering == revision.numbering && counts(r.id));
        let before = before.count();
        let mut numberings = self.numberings.iter();
        let numbering = numberings.find(|n| Some(&n.name) == revision.numbering.as_ref());
        numbering.map_or(String::new(), |n| n.at(before))
    }

    pub(crate) fn problem(&self) -> Option<&'static str> {
        let names: BTreeSet<_> = self.numberings.iter().map(|n| n.name.trim()).collect();
        let ids: BTreeSet<_> = self.all.iter().map(|r| r.id).collect();
        if names.len() < self.numberings.len() || names.contains("") {
            return Some("every way of numbering needs a name of its own");
        }
        if self
            .numberings
            .iter()
            .any(|n| n.digits > 9 || n.start > 1_000_000)
        {
            return Some("revision numbers cannot be so long");
        }
        if ids.len() < self.all.len() {
            return Some("two revisions are the same one");
        }
        if !(self.arc >= 1.0 && self.arc <= 100.0) {
            return Some("the bumps of clouds are from 1 to 100 mm long on paper");
        }
        None
    }
}

/// A revision as a title block lists it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SheetRevision {
    pub number: String,
    pub date: String,
    pub description: String,
}

impl Document {
    pub fn revisions(&self) -> Revisions {
        self.project().revisions.unwrap_or_default()
    }

    /// The outline and the revision of a cloud.
    fn change_cloud(&self, id: ElementId) -> Option<(&Drafting, Option<u32>)> {
        match &self.instance(id).ok()?.shape {
            Shape::Drafting(d) => match d.kind {
                Draft::Cloud { revision, .. } => Some((d, revision)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Which revision a cloud is for. `None` if it is not a cloud.
    pub fn cloud_revision(&self, id: ElementId) -> Option<Option<u32>> {
        self.change_cloud(id).map(|(_, revision)| revision)
    }

    /// Whether the number of a cloud has been put somewhere of its own.
    pub fn is_number_moved(&self, id: ElementId) -> bool {
        let cloud = self.draft(id);
        matches!(cloud, Some(Draft::Cloud { number_at, .. }) if number_at.is_some())
    }

    /// Whether something is a cloud that has been issued as it is.
    pub(crate) fn is_issued(&self, id: ElementId) -> bool {
        let revision = self.change_cloud(id).and_then(|(_, r)| r);
        revision.is_some_and(|r| self.revisions().get(r).is_some_and(|r| r.issued))
    }

    /// The revisions of the clouds on a sheet and on what is on it.
    pub fn clouded(&self, sheet: &Sheet) -> BTreeSet<u32> {
        // No two sheets have the same number.
        let mut all = self.sheets().into_iter();
        let own = all.find(|id| self.sheet(*id).is_ok_and(|s| s.number == sheet.number));
        let own = own.map(Side::Sheet);
        let on = |d: &Drafting, outline: &Loop| {
            (own.is_some() && d.side == own)
                || sheet.viewports.iter().any(|v| match v.view {
                    // Of those on a plan, only what is in its crop is on the sheet.
                    Placed::Plan(id) => {
                        let seen = self.crop(id).is_none_or(|[low, high]| {
                            let reach = |of: fn(&Point2) -> f64| {
                                let all = outline.iter().map(of);
                                let least = all.clone().fold(f64::MAX, f64::min);
                                (least, all.fold(f64::MIN, f64::max))
                            };
                            let (x, y) = (reach(|q| q.x), reach(|q| q.y));
                            let is_near =
                                x.0 < high.x && x.1 > low.x && y.0 < high.y && y.1 > low.y;
                            let shape = self.crop_shape(id).filter(|_| is_near);
                            shape.map_or(is_near, |s| {
                                let cloud = std::slice::from_ref(outline);
                                !crate::within(cloud, s).is_empty()
                            })
                        });
                        seen && d.view == Some(self.whole_view(id))
                    }
                    Placed::Elevation(facing) => d.side == Some(Side::Facing(facing)),
                    Placed::Section(id) => d.side == Some(Side::Section(id)),
                    _ => false,
                })
        };
        let clouds = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Drafting(
                d @ Drafting {
                    kind:
                        Draft::Cloud {
                            revision, outline, ..
                        },
                    ..
                },
            ) if on(d, outline) => *revision,
            _ => None,
        });
        clouds.collect()
    }

    /// What a sheet has been through, the latest last: what is typed on it,
    /// then those of the project that it has.
    pub fn sheet_revisions(&self, sheet: &Sheet) -> Vec<SheetRevision> {
        let typed = read_pairs(&sheet.revisions).into_iter();
        let typed = typed.map(|(number, description)| SheetRevision {
            number,
            description,
            ..SheetRevision::default()
        });
        let revisions = self.revisions();
        let on: BTreeSet<u32> = self.clouded(sheet).union(&sheet.revised).copied().collect();
        let here = revisions.all.iter().filter(|r| on.contains(&r.id));
        let here = here.map(|r| SheetRevision {
            number: revisions.number(r.id, |id| !revisions.per_sheet || on.contains(&id)),
            date: r.date.clone(),
            description: r.description.clone(),
        });
        typed.chain(here).collect()
    }

    /// What a cloud looks like on a view, with what its revision is called in
    /// a corner. `None` if it is not shown.
    pub(crate) fn cloud_drawn(
        &self,
        cloud: &Draft,
        paper: f64,
        sheet: Option<ElementId>,
    ) -> Option<Drawn> {
        let Draft::Cloud {
            outline,
            revision,
            number_at,
        } = cloud
        else {
            return None;
        };
        let revisions = self.revisions();
        let known = revision.and_then(|r| revisions.get(r));
        let show = known.map_or(CloudShow::Both, |r| r.show);
        if show == CloudShow::None {
            return None;
        }
        let mut drawn = Drawn::default();
        if show == CloudShow::Both {
            drawn
                .lines
                .push((bumps(outline, revisions.arc * paper), false));
        }
        let number = known.map_or(String::new(), |r| {
            let sheet = sheet.filter(|_| revisions.per_sheet);
            let sheet = sheet.and_then(|id| self.sheet(id).ok());
            let here = sheet.map(|s| &self.clouded(s) | &s.revised);
            revisions.number(r.id, |id| here.as_ref().is_none_or(|h| h.contains(&id)))
        });
        if !number.is_empty() {
            let wide = 4.5 + number.chars().count() as f64 * 1.2;
            let high = wide * 1.2;
            let usual = || {
                // Off the corner furthest up and to the right.
                let corner = outline.iter().copied();
                let corner = corner.max_by(|a, b| (a.x + a.y).total_cmp(&(b.x + b.y)))?;
                let (x, y) = (wide + 1.0, 3.0 + high * 0.36);
                Some(Point2::new(corner.x + x * paper, corner.y + y * paper))
            };
            let middle = number_at.or_else(usual)?;
            let at = |x: f64, y: f64| {
                let y = y - high * 0.36;
                Point2::new(middle.x + x * paper, middle.y + y * paper)
            };
            if show == CloudShow::Both && number_at.is_some() {
                // A line from the cloud, if it is too far off to tell whose it is.
                let edges = crate::slab::edges(outline).map(|e| e.nearest(middle));
                let off = |q: &Point2| Line2::new(*q, middle).length();
                let from = edges.min_by(|a, b| off(a).total_cmp(&off(b)))?;
                let corners = [at(-wide, 0.0), at(wide, 0.0), at(0.0, high * 1.3)];
                let gap = |q: &Point2| Line2::new(from, *q).length();
                let sides = [at(0.0, 0.0)].into_iter().chain(corners);
                let to = sides.min_by(|a, b| gap(a).total_cmp(&gap(b)))?;
                let is_inside = crate::slab::contains(outline, middle);
                if !is_inside && gap(&to) > 8.0 * paper {
                    drawn.lines.push((vec![from, to], false));
                }
            }
            let round = vec![
                at(-wide, 0.0),
                at(wide, 0.0),
                at(0.0, high * 1.3),
                at(-wide, 0.0),
            ];
            drawn.lines.push((round, false));
            drawn.label = Some((middle, number));
            drawn.is_loose = true;
        }
        Some(drawn)
    }
}

impl Draft {
    /// Makes a copy of a cloud be for a revision that can still change.
    pub(crate) fn reopen(&mut self, revisions: &Revisions) {
        if let Self::Cloud { revision, .. } = self
            && let Some(old) = revision.and_then(|r| revisions.get(r))
            && old.issued
        {
            *revision = revisions.open();
        }
    }
}

/// A line of bumps round an outline, all outwards whichever way it was drawn.
pub(crate) fn bumps(outline: &Loop, length: f64) -> Vec<Point2> {
    let mut points: Vec<Point2> = vec![];
    let out = match crate::slab::signed_area(outline) > 0.0 {
        true => -1.0,
        false => 1.0,
    };
    for edge in crate::slab::edges(outline) {
        let bumps = (edge.length() / length).round().max(1.0);
        let step = edge.length() / bumps;
        for i in 0..bumps as u32 {
            let ends = [0, 1].map(|n| edge.at(step * f64::from(i + n)));
            points.extend(Line2::arc(ends[0], ends[1], -out * 0.6).points());
        }
    }
    points.push(outline[0]);
    points
}

impl Transaction<'_> {
    /// Keeps a changed list. `merged` says which have become part of which, and
    /// clouds of any others that have gone are for none.
    pub fn set_revisions(&mut self, revisions: Revisions, merged: &[(u32, u32)]) -> Result<()> {
        let becomes = |mut id: u32| {
            for (from, to) in merged {
                if id == *from {
                    id = *to;
                }
            }
            revisions.get(id).map(|r| r.id)
        };
        let clouds: Vec<_> = self
            .instances()
            .filter_map(|(id, _)| Some((id, self.change_cloud(id)?.1?)))
            .collect();
        for (id, old) in clouds {
            let new = becomes(old);
            if new != Some(old) {
                self.point_cloud(id, new)?;
            }
        }
        for id in self.sheets() {
            let mut sheet = self.sheet(id)?.clone();
            let revised = sheet.revised.iter().filter_map(|r| becomes(*r)).collect();
            if sheet.revised != revised {
                sheet.revised = revised;
                self.set_sheet(id, sheet)?;
            }
        }
        let mut project = self.project();
        project.revisions = (revisions != Revisions::default()).then_some(revisions);
        self.set_project(project)
    }

    fn point_cloud(&mut self, id: ElementId, to: Option<u32>) -> Result<()> {
        self.update_instance(id, |i| {
            if let Shape::Drafting(Drafting {
                kind: Draft::Cloud { revision, .. },
                ..
            }) = &mut i.shape
            {
                *revision = to;
            }
        })
    }

    /// Says which revision a cloud is for.
    pub fn set_cloud_revision(&mut self, id: ElementId, revision: Option<u32>) -> Result<()> {
        if self.change_cloud(id).is_none() {
            return Err(crate::document::wrong_kind(id, "revision cloud"));
        }
        self.check_unpinned([&id])?;
        self.check_open(revision)?;
        self.point_cloud(id, revision)
    }

    /// Puts the number of a cloud somewhere, or back by its corner.
    pub fn set_cloud_number(&mut self, id: ElementId, at: Option<Point2>) -> Result<()> {
        if self.change_cloud(id).is_none() {
            return Err(crate::document::wrong_kind(id, "revision cloud"));
        }
        self.check_unpinned([&id])?;
        if self.is_issued(id) {
            return Err(Error::Locked("a revision that has been issued".into()));
        }
        if at.is_some_and(|q| !(q.x.is_finite() && q.y.is_finite())) {
            return Err(Error::InvalidValue("that is no place for a number".into()));
        }
        self.update_instance(id, |i| {
            if let Shape::Drafting(Drafting {
                kind: Draft::Cloud { number_at, .. },
                ..
            }) = &mut i.shape
            {
                *number_at = at;
            }
        })
    }

    /// Nothing can be added to a revision once it has been issued.
    pub(crate) fn check_open(&self, revision: Option<u32>) -> Result<()> {
        let Some(id) = revision else {
            return Ok(());
        };
        match self.revisions().get(id) {
            None => Err(Error::InvalidValue("there is no such revision".into())),
            Some(r) if r.issued => Err(Error::Locked("a revision that has been issued".into())),
            Some(_) => Ok(()),
        }
    }

    /// The revision that new clouds are for: the latest not yet issued.
    pub(crate) fn open_revision(&self) -> Option<u32> {
        self.revisions().open()
    }
}
