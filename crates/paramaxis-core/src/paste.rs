//! Copying elements to put down somewhere else, as often as wanted.

use std::collections::{BTreeMap, BTreeSet};

use crate::drafting::{Draft, Drafting};
use crate::model::{Instance, Record, Shape, ViewNote};
use crate::transaction::same_kind;
use crate::{Document, ElementId, Error, Point2, Result, Side, Transaction, Transform};

/// What elements are put down on.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PasteOn {
    Plan(ElementId),
    /// An elevation, a section or a sheet.
    Side(Side),
}

/// Elements as they were when they were copied, whatever becomes of them.
#[derive(Debug, Clone)]
pub struct Clip {
    pub(crate) source: Box<Document>,
    /// What can be on any level, and tags and dimensions with it.
    pub(crate) built: BTreeSet<ElementId>,
    /// What is only drawn on a view.
    pub(crate) drawn: BTreeSet<ElementId>,
    /// Whatever has to be there for those to be copied.
    pub(crate) with: BTreeSet<ElementId>,
    pub(crate) level: Option<ElementId>,
    /// Where they were, if that is one view.
    pub(crate) on: Option<PasteOn>,
    pub(crate) middle: Point2,
    /// Whether it was copied in another project.
    pub(crate) is_foreign: bool,
}

impl Clip {
    /// The project as it was, for showing them while they are put down.
    pub fn source(&self) -> &Document {
        &self.source
    }

    pub fn built(&self) -> &BTreeSet<ElementId> {
        &self.built
    }

    pub fn drawn(&self) -> &BTreeSet<ElementId> {
        &self.drawn
    }

    /// The middle of them all, which is what they are held by.
    pub fn middle(&self) -> Point2 {
        self.middle
    }

    /// Where else they can be held: the places furthest out, one after another
    /// round them.
    pub fn corners(&self) -> Vec<Point2> {
        let mut points = vec![];
        for id in &self.built {
            points.extend(self.source.plan_extent(*id));
        }
        for id in &self.drawn {
            let of = self.source.instance(*id).ok().and_then(drawing);
            points.extend(of.into_iter().flat_map(|(kind, _)| kind.points()));
        }
        points.retain(|p| p.x.is_finite() && p.y.is_finite());
        points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        points.dedup_by(|a, b| (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01);
        if points.len() < 3 {
            return points;
        }
        // Along the bottom, and back along the top.
        let half = |points: &mut dyn Iterator<Item = Point2>| {
            let mut kept: Vec<Point2> = vec![];
            for p in points {
                while let [.., a, b] = kept[..]
                    && (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x) <= 0.01
                {
                    kept.pop();
                }
                kept.push(p);
            }
            kept.pop();
            kept
        };
        let mut round = half(&mut points.iter().copied());
        round.extend(half(&mut points.iter().rev().copied()));
        round
    }

    pub fn len(&self) -> usize {
        self.built.len() + self.drawn.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn invalid<T>(why: &str) -> Result<T> {
    Err(Error::InvalidValue(why.into()))
}

/// What something drawn on a view is, and the view.
fn drawing(instance: &Instance) -> Option<(Draft, PasteOn)> {
    match &instance.shape {
        Shape::Note(n) => Some((Draft::Text(n.note.clone()), PasteOn::Plan(n.view))),
        Shape::Drafting(d) => {
            let on = match (d.view, d.side) {
                (Some(view), _) => PasteOn::Plan(view),
                (None, side) => PasteOn::Side(side?),
            };
            Some((d.kind.clone(), on))
        }
        _ => None,
    }
}

fn is_sheet(on: PasteOn) -> bool {
    matches!(on, PasteOn::Side(Side::Sheet(_)))
}

impl Document {
    /// Takes a copy of elements. `plan` is the one being worked in, if any,
    /// and its level is the one that they go up or down from.
    pub fn clip(&self, ids: &BTreeSet<ElementId>, plan: Option<ElementId>) -> Result<Clip> {
        if ids.is_empty() {
            return invalid("nothing is selected");
        }
        let (mut built, mut drawn) = (BTreeSet::new(), BTreeSet::new());
        let (mut places, mut points) = (vec![], vec![]);
        for id in ids {
            let instance = self.instance(*id)?;
            match (&instance.shape, drawing(instance)) {
                (_, Some((kind, on))) => {
                    drawn.insert(*id);
                    places.push(on);
                    points.extend(kind.points());
                }
                (Shape::Level(_), _) => return invalid("levels are not copied"),
                (Shape::Part(_), _) => return invalid("parts are copied with what they are of"),
                (Shape::Dimension(_) | Shape::Tag(_), _) => {
                    built.insert(*id);
                    let view = match &instance.shape {
                        Shape::Dimension(d) => d.view,
                        Shape::Tag(t) => t.view,
                        _ => continue,
                    };
                    places.push(PasteOn::Plan(view));
                }
                _ => {
                    built.insert(*id);
                    points.extend(self.plan_extent(*id));
                }
            }
        }
        let alone = |on: &PasteOn| places.iter().all(|p| p == on);
        let on = places.first().copied().filter(|on| alone(on));
        if on.is_none() && !places.is_empty() {
            return invalid("those are on more than one view");
        }
        if matches!(on, Some(PasteOn::Side(_))) && !built.is_empty() {
            return invalid("copy what is drawn on a view by itself");
        }
        let middle = |pick: fn(&Point2) -> f64| {
            let low = points.iter().map(pick).fold(f64::MAX, f64::min);
            let high = points.iter().map(pick).fold(f64::MIN, f64::max);
            if points.is_empty() {
                0.0
            } else {
                (low + high) / 2.0
            }
        };
        // What was drawn says more of where it was than what is being looked at.
        let plan = match on {
            Some(PasteOn::Plan(view)) => Some(view),
            _ => plan,
        };
        let plan = plan.and_then(|p| Some(self.view_kind(p).ok()?.level()));
        let bases: BTreeSet<_> = built.iter().filter_map(|id| self.base_level(*id)).collect();
        let lowest = self.levels().into_iter().find(|l| bases.contains(l));
        let level = plan.filter(|l| bases.contains(l)).or(lowest);
        Ok(Clip {
            with: self.belonging(&built),
            level,
            on,
            middle: Point2::new(middle(|p| p.x), middle(|p| p.y)),
            built,
            drawn,
            is_foreign: false,
            source: Box::new(Self {
                undo: vec![],
                redo: vec![],
                ..self.clone()
            }),
        })
    }

    /// Elements with everything in and on them, and groups that are all there.
    fn belonging(&self, ids: &BTreeSet<ElementId>) -> BTreeSet<ElementId> {
        let mut all = ids | &self.openings_in(ids);
        loop {
            let before = all.len();
            let more = self.instances().filter(|(id, i)| {
                let host = match &i.shape {
                    Shape::Part(part) => Some(part.host),
                    _ => self.support_of(*id),
                };
                host.is_some_and(|host| all.contains(&host))
            });
            let more: Vec<_> = more.map(|(id, _)| id).collect();
            all.extend(more);
            if all.len() == before {
                break;
            }
        }
        let groups = self.groups().filter(|(_, g)| {
            let members = g.members();
            !members.is_empty() && members.is_subset(&all)
        });
        let groups: Vec<_> = groups.flat_map(|(id, g)| [id, g.kind]).collect();
        all.extend(groups);
        all
    }
}

impl Transaction<'_> {
    /// Puts copied elements down, so far from where they were. Those that were
    /// cut come back as they were the first time, and after that are copied.
    pub fn paste(
        &mut self,
        clip: &Clip,
        by: (f64, f64),
        on: PasteOn,
    ) -> Result<BTreeSet<ElementId>> {
        self.paste_turned(clip, by, 0.0, on)
    }

    /// The same, turned about their middle on the way, anticlockwise.
    pub fn paste_turned(
        &mut self,
        clip: &Clip,
        (dx, dy): (f64, f64),
        radians: f64,
        on: PasteOn,
    ) -> Result<BTreeSet<ElementId>> {
        let shift = Transform::rotation(clip.middle, radians).shifted(dx, dy);
        let stays = shift == Transform::translation(0.0, 0.0);
        let level = match on {
            PasteOn::Plan(view) => Some(self.view_kind(view)?.level()),
            PasteOn::Side(_) if clip.built.is_empty() => None,
            PasteOn::Side(_) => {
                return invalid("only what is drawn on a view can be pasted there");
            }
        };
        if clip.is_foreign {
            let clip = self.adopt(clip, Some(on), level)?;
            return self.paste_turned(&clip, (dx, dy), radians, on);
        }
        let same_level = clip.built.is_empty() || level == clip.level || clip.level.is_none();
        let same_view = clip.on.is_none_or(|was| was == on);
        if stays && same_level && same_view {
            self.check_gone(clip)?;
        }
        let mut pairs = self.paste_built(clip, &clip.built, &shift, level)?;
        let mut made: BTreeSet<_> = pairs.values().copied().collect();
        if let PasteOn::Plan(view) = on {
            let view = self.whole_view(view);
            for id in &made {
                self.update_instance(*id, |i| match &mut i.shape {
                    Shape::Dimension(d) => d.view = view,
                    Shape::Tag(t) => t.view = view,
                    _ => {}
                })?;
            }
        }
        let drawn = self.paste_drawn(clip, &shift, on)?;
        made.extend(drawn.values().copied());
        pairs.extend(drawn);
        self.write_with_groups(clip, &pairs)?;
        Ok(made)
    }

    /// Puts copied elements down where they were, but on other levels. What is
    /// only on one view is left out.
    pub fn paste_on_levels(
        &mut self,
        clip: &Clip,
        levels: &BTreeSet<ElementId>,
    ) -> Result<BTreeSet<ElementId>> {
        if clip.is_foreign {
            let level = levels.first().copied();
            let clip = self.adopt(&clip.only_built(), None, level)?;
            return self.paste_on_levels(&clip, levels);
        }
        let ids = clip.built.iter().copied();
        let ids: BTreeSet<_> = ids
            .filter(|id| {
                let shape = clip.source.instance(*id).map(|i| &i.shape);
                !matches!(shape, Ok(Shape::Dimension(_) | Shape::Tag(_)))
            })
            .collect();
        let Some(from) = clip.level.filter(|_| !ids.is_empty()) else {
            return invalid("nothing that was copied belongs to a level");
        };
        if levels.contains(&from) {
            self.check_gone(clip)?;
        }
        let nowhere = Transform::translation(0.0, 0.0);
        let mut made = BTreeSet::new();
        for level in levels {
            made.extend(
                self.paste_built(clip, &ids, &nowhere, Some(*level))?
                    .into_values(),
            );
        }
        Ok(made)
    }

    /// Refuses to put a second of something where the first still is.
    fn check_gone(&self, clip: &Clip) -> Result<()> {
        let mut ids = clip.built.iter().chain(&clip.drawn);
        let is_there = |id: &ElementId| self.record(*id) == clip.source.record(*id);
        match ids.any(is_there) {
            true => invalid("they are there already"),
            false => Ok(()),
        }
    }

    /// Checks that all that a copied record needs is still in the project.
    fn check_needs(&self, clip: &Clip, record: &Record) -> Result<()> {
        let had = clip.source.records.keys();
        let lost = had.filter(|id| {
            let is_here = clip.with.contains(id) || clip.drawn.contains(id);
            self.record(**id).is_err() && !is_here
        });
        match record.depends_on(&lost.copied().collect()) {
            true => invalid("something that it belongs to has been deleted"),
            false => Ok(()),
        }
    }

    fn paste_built(
        &mut self,
        clip: &Clip,
        ids: &BTreeSet<ElementId>,
        shift: &Transform,
        level: Option<ElementId>,
    ) -> Result<BTreeMap<ElementId, ElementId>> {
        if ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let is_whole = ids.len() == clip.built.len();
        let mut records = vec![];
        for id in &clip.with {
            let record = clip.source.record(*id)?.clone();
            records.push((*id, record));
        }
        for (id, record) in &records {
            let about = match record {
                Record::Instance(i) => match &i.shape {
                    // They go on another view.
                    Shape::Dimension(d) => d.references.iter().map(|r| r.element).collect(),
                    shape @ Shape::Tag(_) => shape.tag_hosts().into_iter().map(|h| h.of).collect(),
                    _ => vec![],
                },
                _ => vec![],
            };
            if about.is_empty() {
                self.check_needs(clip, record)?;
            }
            let is_lost = |e: &ElementId| self.record(*e).is_err() && !clip.with.contains(e);
            if ids.contains(id) && about.iter().any(is_lost) {
                return invalid("a tag or a dimension needs what it is of");
            }
            let elsewhere = level != clip.level && clip.level.is_some();
            let is_left = |e: &ElementId| !clip.with.contains(e);
            if elsewhere && ids.contains(id) && about.iter().any(is_left) {
                return invalid(
                    "a tag or a dimension goes to another level only with what it is of",
                );
            }
            let host = clip.source.support_of(*id).or_else(|| {
                let shaft = clip.source.shaft(*id).ok()?;
                Some(shaft.through?.host)
            });
            if elsewhere && host.is_some_and(|host| is_left(&host)) {
                return invalid("that goes to another level only with what it is in");
            }
        }
        let are_gone = records.iter().all(|(id, r)| {
            let is_element = matches!(r, Record::Instance(_));
            !is_element || self.record(*id).is_err()
        });
        let pairs: BTreeMap<ElementId, ElementId> = if are_gone && is_whole {
            let elements = records.iter().filter_map(|(id, r)| match r {
                Record::Instance(i) => Some((*id, i.shape.clone())),
                _ => None,
            });
            let elements: Vec<_> = elements.collect();
            for (id, record) in records {
                self.write(id, Some(record));
            }
            // Others may have taken their names since.
            for (id, shape) in &elements {
                if let Some(name) = shape.name()
                    && self
                        .check_unique(name, Some(*id), same_kind(shape))
                        .is_err()
                {
                    let name = self.next_name(shape);
                    self.update_instance(*id, |i| i.shape.set_name(&name))?;
                }
                if let Shape::Room(room) = shape {
                    let is_area = room.scheme.is_some();
                    let taken = self.instances().any(|(other, i)| match &i.shape {
                        Shape::Room(r) => {
                            other != *id && r.number == room.number && r.scheme.is_some() == is_area
                        }
                        _ => false,
                    });
                    if taken {
                        let number = self.next_room_number(is_area);
                        self.update_room(*id, |r| r.number = number)?;
                    }
                }
            }
            self.transform(ids, shift)?;
            elements.into_iter().map(|(id, _)| (id, id)).collect()
        } else {
            // Copied from what they were, and whatever they are now put back.
            let mut now = vec![];
            for (id, record) in records {
                let current = self.record(id).ok().cloned();
                if current.as_ref() != Some(&record) {
                    // A group needs its kind for as long as there is one of it.
                    if !matches!(record, Record::GroupKind(_)) {
                        now.push((id, current));
                    }
                    self.write(id, Some(record));
                }
            }
            let pairs = self.copy_pairs(ids, shift)?;
            self.copy_groups(&pairs, shift);
            for (id, record) in now {
                self.write(id, record);
            }
            pairs
        };
        let made: BTreeSet<_> = pairs.values().copied().collect();
        let levels = self.levels();
        let place = |id: Option<ElementId>| levels.iter().position(|l| Some(*l) == id);
        if let (Some(from), Some(to)) = (place(clip.level), place(level))
            && from != to
        {
            for id in &made {
                self.shift_levels(*id, &levels, to as isize - from as isize)?;
            }
            self.leave_hosts(&made)?;
            let groups = self.groups().filter(|(_, g)| g.members().is_subset(&made));
            let groups: Vec<_> = groups.map(|(id, g)| (id, g.clone())).collect();
            for (id, mut group) in groups {
                let at = place(Some(group.level))
                    .and_then(|at| levels.get(at.checked_add_signed(to as isize - from as isize)?));
                group.level = *at.unwrap_or(&group.level);
                self.write(id, Some(Record::Group(group)));
            }
        }
        Ok(pairs)
    }

    fn paste_drawn(
        &mut self,
        clip: &Clip,
        shift: &Transform,
        on: PasteOn,
    ) -> Result<BTreeMap<ElementId, ElementId>> {
        let revisions = self.revisions();
        let mut made = BTreeMap::new();
        for id in &clip.drawn {
            let mut instance = clip.source.instance(*id)?.clone();
            let Some((mut kind, was)) = drawing(&instance) else {
                continue;
            };
            let is_plain = matches!(&kind, Draft::Text(note) if note.leaders().next().is_none());
            if is_sheet(was) != is_sheet(on) && !is_plain {
                return invalid(
                    "only text without a leader goes between a sheet and a view, \
                     as everything else is a different size there",
                );
            }
            kind.transform(shift);
            kind.reopen(&revisions);
            let (view, side) = match on {
                PasteOn::Plan(view) => (Some(self.whole_view(view)), None),
                PasteOn::Side(side) => (None, Some(side)),
            };
            instance.pinned = false;
            instance.shape = match (kind, view) {
                (Draft::Text(note), Some(view)) => Shape::Note(ViewNote { view, note }),
                (kind, _) => {
                    let drafting = Drafting { view, side, kind };
                    drafting.kind.check()?;
                    self.check_drafting(&drafting)?;
                    Shape::Drafting(drafting)
                }
            };
            let record = Record::Instance(instance);
            self.check_needs(clip, &record)?;
            let new = match self.record(*id) {
                Ok(_) => self.add(record),
                Err(_) => {
                    self.write(*id, Some(record));
                    *id
                }
            };
            made.insert(*id, new);
        }
        Ok(made)
    }

    /// Puts what came along with groups that was written about them in the
    /// copies of those.
    fn write_with_groups(
        &mut self,
        clip: &Clip,
        pairs: &BTreeMap<ElementId, ElementId>,
    ) -> Result<()> {
        for (_, group) in clip
            .source
            .groups()
            .filter(|(id, _)| clip.with.contains(id))
        {
            let first = group.members.first().and_then(|m| pairs.get(m));
            let Some(copy) = first.and_then(|id| self.group_of(*id)) else {
                continue;
            };
            let written = group.written.iter().filter_map(|id| pairs.get(id));
            let written: BTreeSet<_> = written.copied().collect();
            let copied = self.group(copy)?.clone();
            let views: BTreeSet<_> = written.iter().map(|w| self.plan_written_on(*w)).collect();
            let is_there = views.iter().flatten().all(|view| {
                let kind = self.view_kind(*view);
                kind.is_ok_and(|kind| kind.level() == copied.level)
            });
            // It may have been put on a plan of another level.
            let written = if is_there { written } else { BTreeSet::new() };
            self.write(
                copy,
                Some(Record::Group(crate::Group { written, ..copied })),
            );
        }
        Ok(())
    }
}

/// Points tags and dimensions that were copied at copies of what they are of.
pub(crate) fn repoint(
    t: &mut Transaction<'_>,
    copies: &BTreeMap<ElementId, ElementId>,
) -> Result<()> {
    for copy in copies.values() {
        t.update_instance(*copy, |i| repoint_shape(&mut i.shape, copies, false))?;
    }
    Ok(())
}

/// The same for one of them. A dimension that measures between some that were
/// copied and some that were not stays as it is unless `some_will_do`.
pub(crate) fn repoint_shape(
    shape: &mut Shape,
    copies: &BTreeMap<ElementId, ElementId>,
    some_will_do: bool,
) {
    match shape {
        shape if !shape.tag_hosts().is_empty() => {
            let mut hosts = shape.tag_hosts();
            for host in &mut hosts {
                host.of = *copies.get(&host.of).unwrap_or(&host.of);
            }
            shape.set_tag_hosts(&hosts);
        }
        Shape::Drafting(Drafting {
            kind: Draft::Keynote {
                about: Some(about), ..
            },
            ..
        }) => {
            let of = about.element_mut();
            *of = *copies.get(of).unwrap_or(of);
        }
        Shape::Drafting(Drafting {
            kind:
                Draft::Radius { wall: of, .. } | Draft::Steps { stair: of, .. } | Draft::Way { of, .. },
            ..
        }) => *of = *copies.get(of).unwrap_or(of),
        // All of them or none, or it would measure from one to the other.
        Shape::Dimension(d)
            if some_will_do || d.references.iter().all(|r| copies.contains_key(&r.element)) =>
        {
            for reference in &mut d.references {
                let of = &mut reference.element;
                *of = *copies.get(of).unwrap_or(of);
            }
        }
        _ => {}
    }
}
