//! Collections of elements: groups, whose copies can be kept alike, and
//! assemblies, which have views of their own.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::{Record, Shape, View, ViewKind};
use crate::phase::is_phased;
use crate::transaction::{Transaction, check_name, check_points};
use crate::{
    Document, ElementId, Error, Placed, Point2, Result, Sheet, TopConstraint, Transform, Viewport,
};

/// One copy of a group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    /// What it is a copy of.
    pub kind: ElementId,
    /// The level it was placed on.
    pub level: ElementId,
    pub position: Point2,
    pub rotation: f64,
    pub mirrored: bool,
    pub(crate) members: BTreeSet<ElementId>,
    /// Text, tags, dimensions and drawing on one plan that go with it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) written: BTreeSet<ElementId>,
    /// A number for each member, the same in every copy, to know which is which.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) numbers: BTreeMap<ElementId, u32>,
    /// Its place in an array, if it is in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub array: Option<crate::InArray>,
}

impl Group {
    pub fn members(&self) -> &BTreeSet<ElementId> {
        &self.members
    }

    /// The text, tags, dimensions and drawing that go with it.
    pub fn written(&self) -> &BTreeSet<ElementId> {
        &self.written
    }

    /// All that is in it and on it.
    pub fn whole(&self) -> BTreeSet<ElementId> {
        &self.members | &self.written
    }

    /// Makes this hold the copies of what another does.
    fn hold_copies(&mut self, of: &Self, pairs: &BTreeMap<ElementId, ElementId>) {
        let copies = |ids: &BTreeSet<ElementId>| -> BTreeSet<ElementId> {
            ids.iter().filter_map(|id| pairs.get(id)).copied().collect()
        };
        (self.members, self.written) = (copies(&of.members), copies(&of.written));
        let numbers = of.numbers.iter();
        self.numbers = numbers
            .filter_map(|(id, n)| Some((*pairs.get(id)?, *n)))
            .collect();
    }

    pub(crate) fn transform_to(&self, other: &Self) -> Transform {
        Transform::between(
            (self.position, self.rotation, self.mirrored),
            (other.position, other.rotation, other.mirrored),
        )
    }
}

/// Elements looked at together, on sheets of their own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assembly {
    pub name: String,
    pub(crate) members: BTreeSet<ElementId>,
}

impl Assembly {
    pub fn members(&self) -> &BTreeSet<ElementId> {
        &self.members
    }
}

impl Document {
    pub fn groups(&self) -> impl Iterator<Item = (ElementId, &Group)> {
        self.others().filter_map(|(id, r)| match r {
            Record::Group(group) => Some((id, group)),
            _ => None,
        })
    }

    pub fn group(&self, id: ElementId) -> Result<&Group> {
        match self.record(id)? {
            Record::Group(group) => Ok(group),
            _ => Err(wrong_kind(id, "group")),
        }
    }

    /// What groups there are copies of.
    pub fn group_kinds(&self) -> Vec<ElementId> {
        let kinds = self
            .others()
            .filter(|(_, r)| matches!(r, Record::GroupKind(_)));
        kinds.map(|(id, _)| id).collect()
    }

    /// The copies of a group.
    pub fn copies_of(&self, kind: ElementId) -> Vec<ElementId> {
        let groups = self.groups().filter(|(_, g)| g.kind == kind);
        groups.map(|(id, _)| id).collect()
    }

    /// The group that an element is in.
    pub fn group_of(&self, element: ElementId) -> Option<ElementId> {
        let mut groups = self.groups();
        groups
            .find(|(_, g)| g.members.contains(&element) || g.written.contains(&element))
            .map(|(id, _)| id)
    }

    /// Elements numbered from `first` on that a group could take in and none has.
    pub fn loose_since(&self, first: u64) -> Vec<ElementId> {
        let new = self.instances().filter(|(id, i)| {
            let alone = self.support_of(*id).is_none();
            id.number() >= first && alone && is_phased(&i.shape)
        });
        new.map(|(id, _)| id)
            .filter(|id| self.group_of(*id).is_none())
            .collect()
    }

    /// The plan that something is written or drawn on.
    pub(crate) fn plan_written_on(&self, id: ElementId) -> Option<ElementId> {
        match &self.instance(id).ok()?.shape {
            Shape::Dimension(d) => Some(d.view),
            Shape::Tag(t) => Some(t.view),
            Shape::Note(n) => Some(n.view),
            Shape::Drafting(d) => d.view,
            _ => None,
        }
    }

    /// Whether something written is about nothing but some elements.
    fn is_about(&self, id: ElementId, members: &BTreeSet<ElementId>) -> bool {
        let Ok(record) = self.record(id) else {
            return false;
        };
        let needs = crate::adopt::carried(record, &BTreeMap::new());
        needs.is_ok_and(|(_, ids)| {
            let mut ids = ids.iter().filter(|id| self.instance(**id).is_ok());
            ids.all(|id| members.contains(id))
        })
    }

    /// What has been written about a group since `first`, on its own plan or
    /// on the one given, and is not in any.
    pub fn writing_about(
        &self,
        group: ElementId,
        first: u64,
        plan: Option<ElementId>,
    ) -> BTreeSet<ElementId> {
        let Ok(group) = self.group(group) else {
            return BTreeSet::new();
        };
        let own = group
            .written
            .iter()
            .find_map(|id| self.plan_written_on(*id));
        let mut plan = own.or(plan);
        let is_on_level = |view| {
            let kind = self.view_kind(view);
            kind.is_ok_and(|kind| kind.level() == group.level)
        };
        let taken: BTreeSet<_> = self.groups().flat_map(|(_, g)| g.written.clone()).collect();
        let mut found = BTreeSet::new();
        for (id, _) in self.instances().filter(|(id, _)| id.number() >= first) {
            let Some(view) = self.plan_written_on(id).filter(|v| is_on_level(*v)) else {
                continue;
            };
            if plan.is_none_or(|p| p == view)
                && !taken.contains(&id)
                && self.is_about(id, &group.members)
            {
                plan = Some(view);
                found.insert(id);
            }
        }
        found
    }

    pub fn assemblies(&self) -> Vec<ElementId> {
        let all = self
            .others()
            .filter(|(_, r)| matches!(r, Record::Assembly(_)));
        all.map(|(id, _)| id).collect()
    }

    pub fn assembly(&self, id: ElementId) -> Result<&Assembly> {
        match self.record(id)? {
            Record::Assembly(assembly) => Ok(assembly),
            _ => Err(wrong_kind(id, "assembly")),
        }
    }

    pub fn assembly_of(&self, element: ElementId) -> Option<ElementId> {
        let mut all = self.assemblies().into_iter();
        all.find(|a| {
            self.assembly(*a)
                .is_ok_and(|a| a.members.contains(&element))
        })
    }

    /// Elements with whatever is set into them, if they can all be collected.
    pub(crate) fn collect_members(&self, ids: &BTreeSet<ElementId>) -> Result<BTreeSet<ElementId>> {
        for id in ids {
            let shape = &self.instance(*id)?.shape;
            if !is_phased(shape) {
                return Err(Error::InvalidValue(format!(
                    "element {id} cannot be collected with others"
                )));
            }
            if self
                .support_of(*id)
                .is_some_and(|host| !ids.contains(&host))
            {
                let what = match shape {
                    Shape::Opening(_) => "a door or window can only be collected with its wall",
                    _ => {
                        "bars, plates and wall footings can only be collected with what they belong to"
                    }
                };
                return Err(Error::InvalidValue(what.into()));
            }
        }
        if ids.is_empty() {
            return Err(Error::InvalidValue("there is nothing to collect".into()));
        }
        let mut all = ids.clone();
        let hosted = self.openings().filter(|(_, o)| ids.contains(&o.host));
        all.extend(hosted.map(|(id, _)| id));
        loop {
            let more: Vec<_> = self
                .supported()
                .filter(|(id, host)| all.contains(host) && !all.contains(id))
                .map(|(id, _)| id)
                .collect();
            if more.is_empty() {
                return Ok(all);
            }
            all.extend(more);
        }
    }

    /// Checks that members exist and that no other collection has them.
    pub(crate) fn check_members(&self, id: ElementId, members: &BTreeSet<ElementId>) -> Result<()> {
        for member in members {
            self.instance(*member)?;
        }
        let in_group = matches!(self.record(id), Ok(Record::Group(_)));
        let clash = self.others().any(|(other, r)| match r {
            Record::Group(g) => in_group && other != id && !g.members.is_disjoint(members),
            Record::Assembly(a) => !in_group && other != id && !a.members.is_disjoint(members),
            _ => false,
        });
        match clash {
            true => Err(Error::InUse("an element in another collection".into())),
            false => Ok(()),
        }
    }
}

impl Transaction<'_> {
    /// Makes elements a group, with anything set into them. What is written
    /// about them on one plan of its level goes with it.
    pub fn create_group(&mut self, name: &str, ids: &BTreeSet<ElementId>) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::GroupKind(_)))?;
        let is_written = |id: &&ElementId| {
            use Shape::{Dimension, Drafting, Note, Tag};
            let shape = self.instance(**id).map(|i| &i.shape);
            matches!(shape, Ok(Dimension(_) | Tag(_) | Note(_) | Drafting(_)))
        };
        let written: BTreeSet<_> = ids.iter().filter(is_written).copied().collect();
        let members = self.collect_members(&(ids - &written))?;
        let on = written.iter().find_map(|id| self.plan_written_on(*id));
        let on = on.and_then(|view| Some(self.view_kind(view).ok()?.level()));
        let points: Vec<_> = members
            .iter()
            .flat_map(|id| self.plan_extent(*id))
            .collect();
        let range = |pick: fn(&Point2) -> f64| {
            let values = || points.iter().map(pick);
            (values().fold(f64::MAX, f64::min) + values().fold(f64::MIN, f64::max)) / 2.0
        };
        let position = Point2::new(range(|p| p.x), range(|p| p.y));
        let mut levels = members.iter().filter_map(|id| self.base_level(*id));
        // That of the plan which it is written on, if anything in it is there.
        let first = levels.next();
        let level = on.filter(|on| first == Some(*on) || levels.any(|l| l == *on));
        let level = level.or(first).ok_or(Error::InvalidValue(
            "a group needs something that is on a level".into(),
        ))?;
        let kind = self.add(Record::GroupKind(name.into()));
        let group = self.add(Record::Group(Group {
            kind,
            level,
            position,
            rotation: 0.0,
            mirrored: false,
            members: members.clone(),
            written: BTreeSet::new(),
            numbers: BTreeMap::new(),
            array: None,
        }));
        self.check_members(group, &members)?;
        self.number_members(group)?;
        self.set_group_writing(group, &written)?;
        Ok(group)
    }

    /// Chooses what is written that goes with a group.
    pub fn set_group_writing(
        &mut self,
        id: ElementId,
        written: &BTreeSet<ElementId>,
    ) -> Result<()> {
        let mut group = self.group(id)?.clone();
        let bad = |why: &str| Err(Error::InvalidValue(why.into()));
        let mut on = None;
        for item in written {
            let Some(view) = self.plan_written_on(*item) else {
                return bad("only what is written or drawn on a plan goes with a group");
            };
            if self.view_kind(view)?.level() != group.level || *on.get_or_insert(view) != view {
                return bad("what is written goes with a group from one plan of its own level");
            }
            if !self.is_about(*item, &group.members) {
                return bad("tags and dimensions go in a group only with all that they are of");
            }
            let mut others = self.groups().filter(|(other, _)| *other != id);
            if others.any(|(_, g)| g.written.contains(item)) {
                return Err(Error::InUse("something written with another group".into()));
            }
        }
        group.written = written.clone();
        self.write(id, Some(Record::Group(group)));
        Ok(())
    }

    /// Gives members that have none a number that no other copy has used.
    fn number_members(&mut self, id: ElementId) -> Result<()> {
        let mut group = self.group(id)?.clone();
        let copies = self.copies_of(group.kind);
        let used = copies.iter().filter_map(|g| self.group(*g).ok());
        let last = used.flat_map(|g| g.numbers.values()).max().copied();
        let mut next = last.map_or(0, |n| n + 1);
        group.numbers.retain(|id, _| group.members.contains(id));
        for member in &group.members {
            group.numbers.entry(*member).or_insert_with(|| {
                next += 1;
                next - 1
            });
        }
        self.write(id, Some(Record::Group(group)));
        Ok(())
    }

    /// Places another copy of a group.
    pub fn place_group(
        &mut self,
        kind: ElementId,
        level: ElementId,
        at: Point2,
    ) -> Result<ElementId> {
        self.level(level)?;
        check_points(&[at])?;
        let source = *self
            .copies_of(kind)
            .first()
            .ok_or_else(|| wrong_kind(kind, "kind of group"))?;
        let mut copy = Group {
            level,
            position: at,
            array: None,
            ..self.group(source)?.clone()
        };
        self.number_members(source)?;
        self.copy_members(source, &mut copy)?;
        Ok(self.add(Record::Group(copy)))
    }

    /// Copies what is in a group to where another copy of it is.
    pub(crate) fn copy_members(&mut self, from: ElementId, to: &mut Group) -> Result<()> {
        let source = self.group(from)?.clone();
        let hosted = |id: &ElementId| {
            self.support_of(*id)
                .is_some_and(|h| source.members.contains(&h))
        };
        let alone: BTreeSet<_> = source
            .members
            .iter()
            .copied()
            .filter(|m| !hosted(m))
            .chain(source.written.iter().copied())
            .collect();
        let pairs = self.copy_pairs(&alone, &source.transform_to(to))?;
        to.hold_copies(&source, &pairs);
        if source.level != to.level {
            let levels = self.levels();
            let place = |id| levels.iter().position(|l| *l == id);
            let (Some(a), Some(b)) = (place(source.level), place(to.level)) else {
                return Err(wrong_kind(to.level, "level"));
            };
            for id in &to.members {
                self.shift_levels(*id, &levels, b as isize - a as isize)?;
            }
            self.leave_hosts(&to.members)?;
            self.write_on_level(to)?;
        }
        Ok(())
    }

    /// Puts what is written with a group on a plan of its level that is like the
    /// one it was on. If there is none, it is left out.
    fn write_on_level(&mut self, group: &mut Group) -> Result<()> {
        for id in group.written.clone() {
            let Some(was) = self.plan_written_on(id) else {
                continue;
            };
            let was = self.view_kind(was)?;
            let is_like = |kind: ViewKind| {
                kind.level() == group.level
                    && kind.scheme() == was.scheme()
                    && std::mem::discriminant(&kind) == std::mem::discriminant(&was)
            };
            let mut views = self.views().into_iter();
            let Some((to, _)) = views.find(|(_, kind)| is_like(*kind)) else {
                group.written.remove(&id);
                self.delete(id)?;
                continue;
            };
            self.update_instance(id, |i| match &mut i.shape {
                Shape::Dimension(d) => d.view = to,
                Shape::Tag(t) => t.view = to,
                Shape::Note(n) => n.view = to,
                Shape::Drafting(d) => d.view = Some(to),
                _ => {}
            })?;
        }
        Ok(())
    }

    /// Moves an element up or down by a number of levels.
    pub(crate) fn shift_levels(
        &mut self,
        id: ElementId,
        levels: &[ElementId],
        by: isize,
    ) -> Result<()> {
        let shifted = |level: ElementId| {
            let from = levels.iter().position(|l| *l == level)?;
            levels.get(from.checked_add_signed(by)?).copied()
        };
        // Known before anything moves, for where there is no level to reach.
        let height = self.top_of(id).ok().map(|(_, height)| height);
        let mut shape = self.instance(id)?.shape.clone();
        if let Shape::Room(room) = &mut shape
            && let Some(upper) = room.upper
        {
            let tall = self.room_top(room)? - self.level(room.level)?.elevation;
            room.upper = shifted(upper);
            if room.upper.is_none() {
                room.limit_offset = tall;
            }
        }
        let (base, top) = match &mut shape {
            Shape::Wall(w) => (&mut w.base_level, Some(&mut w.top)),
            Shape::Shaft(s) if s.through.is_some() => return Ok(()),
            Shape::Shaft(s) => (&mut s.level, Some(&mut s.top)),
            Shape::Stair(s) => {
                s.on_to = s.on_to.and_then(shifted);
                (&mut s.level, Some(&mut s.top))
            }
            Shape::Component(c) => (&mut c.level, None),
            Shape::Opening(o) => (&mut o.level, None),
            Shape::Slab(s) => (&mut s.level, None),
            Shape::Railing(r) => (&mut r.level, None),
            Shape::Room(r) => (&mut r.level, None),
            Shape::Separator(s) => (&mut s.level, None),
            Shape::Import(i) => (&mut i.level, None),
            Shape::Run(r) => (&mut r.level, None),
            Shape::Site(s) => (s.level_mut(), None),
            Shape::Line(crate::ModelLine { plane, .. })
            | Shape::Text(crate::ModelText { plane, .. }) => match plane {
                crate::WorkPlane::Level(level) => (level, None),
                _ => return Ok(()),
            },
            Shape::Structural(crate::structure::Structural::Post(p)) => {
                (&mut p.level, Some(&mut p.top))
            }
            Shape::Structural(s) => match s.level_mut() {
                Some(level) => (level, None),
                None => return Ok(()),
            },
            _ => return Ok(()),
        };
        *base = shifted(*base).ok_or(Error::InvalidValue(
            "part of it would be above or below every level".into(),
        ))?;
        if let Some(top) = top
            && let TopConstraint::Level { level, offset } = *top
        {
            *top = match (shifted(level), height) {
                (Some(level), _) => TopConstraint::Level { level, offset },
                (None, Some(height)) => TopConstraint::Unconnected { height },
                (None, None) => return Err(wrong_kind(id, "element with a top")),
            };
        }
        self.update_instance(id, |i| i.shape = shape)
    }

    /// Changes what is in one copy of a group. The others follow once it is
    /// [finished](Self::finish_group).
    pub fn set_group_members(
        &mut self,
        id: ElementId,
        members: &BTreeSet<ElementId>,
    ) -> Result<()> {
        let group = Group {
            members: self.collect_members(members)?,
            ..self.group(id)?.clone()
        };
        self.check_members(id, &group.members)?;
        // What was about something that is no longer in it is left out too.
        let written = group.written.iter().copied();
        let written = written.filter(|w| self.is_about(*w, &group.members));
        let written = written.collect();
        self.write(id, Some(Record::Group(Group { written, ..group })));
        Ok(())
    }

    /// Makes every other copy of a group like this one. Returns how many
    /// there were. Tags and dimensions of their own stay on whatever is still
    /// there, as do marks and the numbers of rooms.
    pub fn finish_group(&mut self, id: ElementId) -> Result<usize> {
        let kind = self.group(id)?.kind;
        // Doors added to its walls since are part of it.
        let members = self.collect_members(&self.group(id)?.members.clone())?;
        self.set_group_members(id, &members)?;
        self.number_members(id)?;
        let others: Vec<_> = self
            .copies_of(kind)
            .into_iter()
            .filter(|g| *g != id)
            .collect();
        for other in &others {
            let mut group = self.group(*other)?.clone();
            let like = group.members.first().and_then(|m| self.instance(*m).ok());
            let like = like.map(|i| (i.created, i.demolished, i.option));
            let old = group.clone();
            self.copy_members(id, &mut group)?;
            // Written before the old ones go, so that it does not go with them.
            self.write(*other, Some(Record::Group(group.clone())));
            let new: BTreeMap<_, _> = group.numbers.iter().map(|(id, n)| (*n, *id)).collect();
            let pairs = old.numbers.iter();
            let pairs: BTreeMap<_, _> = pairs
                .filter_map(|(id, n)| Some((*id, *new.get(n)?)))
                .collect();
            self.point_at(&pairs, &old.written)?;
            let kept: Vec<_> = pairs
                .iter()
                .map(|(was, now)| (*now, self.told_apart(*was)))
                .collect();
            for gone in old.whole() {
                if self.instance(gone).is_ok() {
                    self.delete(gone)?;
                }
            }
            for (now, (mark, number)) in kept {
                if let Some(mark) = mark {
                    self.set_parameter(now, crate::BuiltIn::Mark, mark)?;
                }
                if let Some(number) = number {
                    self.update_room(now, |r| r.number = number)?;
                }
            }
            for member in group.members.clone() {
                let is_room = matches!(self.instance(member)?.shape, Shape::Room(_));
                self.update_instance(member, |i| {
                    if let Some((created, demolished, option)) = like {
                        i.created = created;
                        i.demolished = demolished.filter(|_| !is_room);
                        i.option = option;
                    }
                })?;
            }
        }
        Ok(others.len())
    }

    /// What says which of several alike an element is: its mark, or the number
    /// of a room.
    fn told_apart(&self, id: ElementId) -> (Option<crate::Value>, Option<String>) {
        let mark = self.parameter(id, crate::BuiltIn::Mark).ok();
        let mark = mark.and_then(|m| m.value);
        let mark = mark.filter(|m| !matches!(m, crate::Value::Text(t) if t.is_empty()));
        let number = match self.instance(id).map(|i| &i.shape) {
            Ok(Shape::Room(room)) => Some(room.number.clone()),
            _ => None,
        };
        (mark, number)
    }

    /// Points what is written about some elements at others in their place, all
    /// but some of it.
    fn point_at(
        &mut self,
        pairs: &BTreeMap<ElementId, ElementId>,
        but: &BTreeSet<ElementId>,
    ) -> Result<()> {
        let written = self.instances().filter(|(id, _)| !but.contains(id));
        let written = written.filter(|(id, _)| self.plan_written_on(*id).is_some());
        let written: Vec<_> = written.map(|(id, _)| id).collect();
        for id in written {
            let mut shape = self.instance(id)?.shape.clone();
            crate::paste::repoint_shape(&mut shape, pairs, true);
            if shape != self.instance(id)?.shape {
                self.update_instance(id, |i| i.shape = shape)?;
            }
        }
        Ok(())
    }

    /// Sets elements free from a group, leaving them where they are.
    pub fn ungroup(&mut self, id: ElementId) -> Result<()> {
        let kind = self.group(id)?.kind;
        self.write(id, None);
        if self.copies_of(kind).is_empty() {
            self.write(kind, None);
        }
        Ok(())
    }

    /// Copies whole groups along with their elements: `pairs` has each element
    /// copied and its copy.
    pub(crate) fn copy_groups(
        &mut self,
        pairs: &std::collections::BTreeMap<ElementId, ElementId>,
        transform: &Transform,
    ) {
        let whole = |g: &Group| g.members.iter().all(|m| pairs.contains_key(m));
        let groups: Vec<_> = self.groups().map(|(_, g)| g.clone()).collect();
        for mut group in groups
            .into_iter()
            .filter(|g| !g.members.is_empty() && whole(g))
        {
            let (position, rotation) = (&mut group.position, &mut group.rotation);
            transform.carry(position, rotation, &mut group.mirrored);
            group.hold_copies(&group.clone(), pairs);
            // A copy of one from an array is not in that as well.
            group.array = None;
            self.add(Record::Group(group));
        }
    }

    /// Moves the frames of groups whose elements have all moved.
    pub(crate) fn carry_groups(&mut self, ids: &BTreeSet<ElementId>, transform: &Transform) {
        let alone = |m: &ElementId| {
            // Doors go with their walls without being asked to.
            let mut at = Some(*m);
            while let Some(id) = at {
                if ids.contains(&id) {
                    return true;
                }
                at = self.support_of(id);
            }
            false
        };
        let moved = self.groups().filter(|(_, g)| g.members.iter().all(alone));
        let moved: Vec<_> = moved.map(|(id, g)| (id, g.clone())).collect();
        let whole: BTreeSet<_> = moved.iter().map(|(id, _)| *id).collect();
        for (id, mut group) in moved {
            // An array goes on the way it did, if it moves as one.
            let all = self.array_of(id);
            if all.iter().all(|g| whole.contains(g))
                && let Some(array) = &mut group.array
            {
                array.carry(transform);
            }
            let (position, rotation) = (&mut group.position, &mut group.rotation);
            transform.carry(position, rotation, &mut group.mirrored);
            self.write(id, Some(Record::Group(group)));
        }
    }

    pub fn create_assembly(&mut self, name: &str, ids: &BTreeSet<ElementId>) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Assembly(_)))?;
        let members = self.collect_members(ids)?;
        let id = self.add(Record::Assembly(Assembly {
            name: name.into(),
            members: members.clone(),
        }));
        self.check_members(id, &members)?;
        Ok(id)
    }

    /// Undoes an assembly, with its views, leaving its elements.
    pub fn disassemble(&mut self, id: ElementId) -> Result<()> {
        self.assembly(id)?;
        self.delete(id).map(|_| ())
    }

    /// Gives an assembly a plan that shows nothing else, and a sheet with
    /// that on. Returns both.
    pub fn create_assembly_views(&mut self, id: ElementId) -> Result<(ElementId, ElementId)> {
        let Assembly { name, members } = self.assembly(id)?.clone();
        let mut levels = members.iter().filter_map(|m| self.base_level(*m));
        let level = levels.next().ok_or(Error::InvalidValue(
            "nothing in the assembly is on a level".into(),
        ))?;
        let kind = ViewKind::FloorPlan { level };
        let names = std::iter::once(name.clone()).chain((2..).map(|n| format!("{name} ({n})")));
        let mut free = names.filter(|n| self.check_view_name(kind, n, None).is_ok());
        let view_name = free.next().expect("numbers do not run out");
        let mut view = View::new(kind);
        view.name = Some(view_name);
        view.only = Some(id);
        view.settings.scale = 50;
        let view = self.add(Record::View(view));
        let taken: Vec<_> = self.sheets().into_iter().collect();
        let taken: Vec<_> = taken.iter().filter_map(|s| self.name(*s).ok()).collect();
        let mut numbers = (1..).map(|n| format!("AS{n:02}"));
        let number = numbers.find(|n| !taken.contains(&n.as_str()));
        let mut sheet = Sheet {
            number: number.expect("numbers do not run out"),
            name,
            ..Default::default()
        };
        let (w, h) = self.sheet_size(&sheet);
        sheet.viewports.push(Viewport {
            view: Placed::Plan(view),
            at: Point2::new(w / 2.0, h / 2.0 + 20.0),
            scale: 50,
            part: None,
        });
        let sheet = self.create_sheet(sheet)?;
        Ok((view, sheet))
    }
}

impl Assembly {
    pub(crate) fn check(&self) -> Result<()> {
        check_name(&self.name)
    }
}
