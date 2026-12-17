//! Moving, copying and splitting elements in plan.

use std::collections::BTreeSet;

use crate::WallJoin;
use crate::document::wrong_kind;
use crate::model::{Dimension, Instance, Record, Shape};
use crate::transaction::{Transaction, check_points};
use crate::{BuiltIn, ElementId, Error, FamilyKind, Line2, Point2, Result};

/// A rigid change of position in plan, possibly mirrored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Images of the x and y unit vectors.
    x: (f64, f64),
    y: (f64, f64),
    shift: (f64, f64),
}

impl Transform {
    /// Whether it neither turns nor mirrors anything.
    fn is_shift(&self) -> bool {
        self.x == (1.0, 0.0) && self.y == (0.0, 1.0)
    }

    /// From one place something can be to another, each a position, an angle
    /// and whether it is mirrored.
    pub(crate) fn between(from: (Point2, f64, bool), to: (Point2, f64, bool)) -> Self {
        // Where the x and y of something in a place point.
        let axes = |(_, angle, mirrored): (Point2, f64, bool)| {
            let (sin, cos) = f64::sin_cos(angle);
            let x = if mirrored { (-cos, -sin) } else { (cos, sin) };
            (x, (-sin, cos))
        };
        let ((ax, ay), (bx, by)) = (axes(from), axes(to));
        // Exact where it ought to be, so that square things stay square.
        let round = |v: f64| match v.round() {
            whole if (v - whole).abs() < 1e-12 => whole,
            _ => v,
        };
        let image = |v: (f64, f64)| {
            let (x, y) = (v.0 * ax.0 + v.1 * ax.1, v.0 * ay.0 + v.1 * ay.1);
            (round(bx.0 * x + by.0 * y), round(bx.1 * x + by.1 * y))
        };
        let turned = Self {
            x: image((1.0, 0.0)),
            y: image((0.0, 1.0)),
            shift: (0.0, 0.0),
        };
        let moved = turned.apply(from.0);
        Self {
            shift: (to.0.x - moved.x, to.0.y - moved.y),
            ..turned
        }
    }

    pub const fn translation(dx: f64, dy: f64) -> Self {
        Self {
            x: (1.0, 0.0),
            y: (0.0, 1.0),
            shift: (dx, dy),
        }
    }

    /// The same, and then so far from there.
    pub fn shifted(self, dx: f64, dy: f64) -> Self {
        Self {
            shift: (self.shift.0 + dx, self.shift.1 + dy),
            ..self
        }
    }

    pub(crate) fn scaling(about: Point2, by: f64) -> Self {
        Self {
            x: (by, 0.0),
            y: (0.0, by),
            shift: (about.x * (1.0 - by), about.y * (1.0 - by)),
        }
    }

    /// Anticlockwise by `radians`.
    pub fn rotation(centre: Point2, radians: f64) -> Self {
        // Quarter turns are exact, so that square buildings stay square.
        let quarters = radians / std::f64::consts::FRAC_PI_2;
        let (sin, cos) = if (quarters - quarters.round()).abs() < 1e-12 {
            match quarters.round().rem_euclid(4.0) as u8 {
                0 => (0.0, 1.0),
                1 => (1.0, 0.0),
                2 => (0.0, -1.0),
                _ => (-1.0, 0.0),
            }
        } else {
            radians.sin_cos()
        };
        Self::about(centre, (cos, sin), (-sin, cos))
    }

    /// Reflection in a line, which must have some length.
    pub fn mirror(axis: Line2) -> Result<Self> {
        let (dx, dy) = (axis.end.x - axis.start.x, axis.end.y - axis.start.y);
        let square = dx * dx + dy * dy;
        if !(square.is_finite() && square > 0.0) {
            return Err(Error::InvalidValue("the mirror axis has no length".into()));
        }
        let cos = (dx * dx - dy * dy) / square;
        let sin = 2.0 * dx * dy / square;
        Ok(Self::about(axis.start, (cos, sin), (sin, -cos)))
    }

    /// Leaves `fixed` where it is.
    fn about(fixed: Point2, x: (f64, f64), y: (f64, f64)) -> Self {
        Self {
            x,
            y,
            shift: (
                fixed.x - x.0 * fixed.x - y.0 * fixed.y,
                fixed.y - x.1 * fixed.x - y.1 * fixed.y,
            ),
        }
    }

    /// Moves something that has a position and faces some way.
    pub(crate) fn carry(&self, position: &mut Point2, rotation: &mut f64, mirrored: &mut bool) {
        *position = self.apply(*position);
        // Turned as the way it faces is. Mirroring swaps only left and right.
        let (sin, cos) = rotation.sin_cos();
        let y = (-sin, cos);
        let turned = (
            self.x.0 * y.0 + self.y.0 * y.1,
            self.x.1 * y.0 + self.y.1 * y.1,
        );
        *mirrored ^= self.is_mirrored();
        *rotation = (-turned.0).atan2(turned.1);
    }

    pub fn apply(&self, p: Point2) -> Point2 {
        Point2::new(
            self.x.0 * p.x + self.y.0 * p.y + self.shift.0,
            self.x.1 * p.x + self.y.1 * p.y + self.shift.1,
        )
    }

    pub(crate) fn apply_line(&self, line: Line2) -> Line2 {
        let bulge = match self.is_mirrored() {
            true => -line.bulge,
            false => line.bulge,
        };
        Line2::arc(self.apply(line.start), self.apply(line.end), bulge)
    }

    pub(crate) fn is_mirrored(&self) -> bool {
        self.x.0 * self.y.1 - self.x.1 * self.y.0 < 0.0
    }
}

fn near(a: Point2, b: Point2) -> bool {
    Line2::new(a, b).length() <= 1.0
}

/// Distance of a point from a segment.
fn gap(line: Line2, p: Point2) -> f64 {
    Line2::new(line.nearest(p), p).length()
}

fn ends(line: Line2) -> [Point2; 2] {
    [line.start, line.end]
}

pub(crate) fn unmarked(mut record: Record) -> Record {
    if let Record::Instance(instance) = &mut record {
        instance.values.remove(&BuiltIn::Mark.into());
    }
    record
}

impl crate::Document {
    /// Whether something is held where it is.
    pub fn is_pinned(&self, id: ElementId) -> bool {
        self.instance(id).is_ok_and(|i| i.pinned)
    }

    /// All that is linked or pinned, for views that are not to pick those.
    pub fn held_back(&self, links: bool, pinned: bool) -> BTreeSet<ElementId> {
        let is_link = |id| {
            let category = self.category(id);
            category.is_ok_and(|c| {
                use crate::Category::{ImportedDrawings, Links, PointClouds};
                matches!(c, Links | ImportedDrawings | PointClouds)
            })
        };
        let held = self.instances();
        let held = held.filter(|(id, i)| pinned && i.pinned || links && is_link(*id));
        held.map(|(id, _)| id).collect()
    }

    pub(crate) fn check_unpinned<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a ElementId>,
    ) -> Result<()> {
        for id in ids {
            if self.is_pinned(*id) {
                return Err(Error::Locked(format!("element {id} is pinned, so it")));
            }
            if self.is_issued(*id) {
                let why = "a cloud of a revision that has been issued";
                return Err(Error::Locked(why.into()));
            }
        }
        Ok(())
    }
}

impl Transaction<'_> {
    fn transformed(&self, id: ElementId, transform: &Transform) -> Result<Record> {
        let mut instance = self.instance(id)?.clone();
        match &mut instance.shape {
            Shape::Wall(wall) => {
                wall.line = transform.apply_line(wall.line);
                wall.flipped ^= transform.is_mirrored();
                check_points(&ends(wall.line))?;
            }
            Shape::Component(c) => {
                transform.carry(&mut c.position, &mut c.rotation, &mut c.mirrored);
                check_points(&[c.position])?;
            }
            Shape::Import(i) => {
                transform.carry(&mut i.position, &mut i.rotation, &mut i.mirrored);
                check_points(&[i.position])?;
            }
            Shape::Opening(opening) => {
                // It can only slide along its wall, to the nearest place.
                let line = self.wall(opening.host)?.line;
                let to = transform.apply(line.at(opening.along));
                check_points(&[to])?;
                opening.along = line.distance_along(to);
                opening.hinge_far ^= transform.is_mirrored();
            }
            Shape::Run(run) => {
                run.transform(transform);
                check_points(&[run.from, run.to])?;
            }
            Shape::Site(site) => {
                site.transform(transform);
                check_points(site.points())?;
            }
            Shape::Structural(structural) => {
                structural.transform(transform);
                check_points(&structural.points())?;
            }
            Shape::Stair(stair) => {
                for run in &mut stair.runs {
                    *run = transform.apply_line(*run);
                    check_points(&ends(*run))?;
                }
                if transform.is_mirrored()
                    && let Some(sweep) = &mut stair.sweep
                {
                    *sweep = -*sweep;
                }
                for landing in stair.landings.iter_mut().chain(&mut stair.sketched_runs) {
                    landing.transform(transform);
                    check_points(&landing.outline)?;
                }
            }
            Shape::Railing(railing) => {
                for point in &mut railing.path {
                    *point = transform.apply(*point);
                }
                check_points(&railing.path)?;
            }
            Shape::Shaft(shaft) => {
                if transform.is_mirrored() {
                    for bulge in shaft.bulges.iter_mut().flatten() {
                        *bulge = -*bulge;
                    }
                }
                for point in shaft.loops.iter_mut().flatten() {
                    *point = transform.apply(*point);
                    check_points(&[*point])?;
                }
            }
            Shape::Slab(slab) => {
                if transform.is_mirrored() {
                    for bulge in slab.bulges.iter_mut().flatten() {
                        *bulge = -*bulge;
                    }
                }
                let place = &mut slab.pattern;
                let mut is_mirrored = false;
                transform.carry(
                    &mut Point2::new(0.0, 0.0),
                    &mut place.turn,
                    &mut is_mirrored,
                );
                if is_mirrored {
                    place.start[0] = -place.start[0];
                }
                if let Some(turn) = &mut slab.span.turn {
                    transform.carry(&mut Point2::new(0.0, 0.0), turn, &mut false);
                }
                slab.refollow(|w| {
                    let swaps = transform.is_mirrored();
                    Some(crate::follow::EdgeWall {
                        left: w.left ^ swaps,
                        out: if swaps { -w.out } else { w.out },
                        ..w
                    })
                });
                if let Some(profile) = &mut slab.profile {
                    profile.across = transform.apply_line(profile.across);
                }
                for point in slab.loops.iter_mut().flatten() {
                    *point = transform.apply(*point);
                    check_points(&[*point])?;
                }
            }
            Shape::Grid(grid) => {
                grid.line = transform.apply_line(grid.line);
                if transform.is_mirrored() {
                    grid.elbows = grid.elbows.map(|e| if e == 0.0 { e } else { -e });
                }
                for line in &mut grid.more {
                    *line = transform.apply_line(*line);
                }
                for line in grid.parts() {
                    check_points(&ends(line))?;
                }
            }
            Shape::Plane(crate::model::RefPlane { line, .. }) => {
                *line = transform.apply_line(*line);
                check_points(&ends(*line))?;
            }
            // It stays square to the plan, around wherever its corners go.
            Shape::Scope(scope) => {
                let [a, b] = scope.corners;
                let all = [a, b, Point2::new(a.x, b.y), Point2::new(b.x, a.y)];
                let all = all.map(|p| transform.apply(p));
                check_points(&all)?;
                let (xs, ys) = (all.map(|p| p.x), all.map(|p| p.y));
                let least = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
                let most = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
                scope.corners = [
                    Point2::new(least(xs), least(ys)),
                    Point2::new(most(xs), most(ys)),
                ];
            }
            Shape::Line(line) => *line = self.transformed_line(line, transform)?,
            Shape::Text(text) => *text = self.transformed_text(text, transform)?,
            Shape::Part(_) => return Err(wrong_kind(id, "element that can move by itself")),
            Shape::Tag(tag) => {
                tag.at = transform.apply(tag.at);
                check_points(&[tag.at])?;
                let also = tag.also.iter_mut().map(|h| &mut h.line);
                for line in also.chain([&mut tag.line]) {
                    line.transform(transform);
                    line.check()?;
                }
            }
            Shape::Dimension(Dimension { at, .. }) => {
                *at = transform.apply(*at);
                check_points(&[*at])?;
            }
            Shape::Note(n) => {
                n.note.transform(transform);
                check_points(&n.note.points())?;
            }
            Shape::Drafting(drafting) => {
                drafting.kind.transform(transform);
                check_points(&drafting.kind.points())?;
            }
            Shape::Separator(separator) => {
                separator.line = transform.apply_line(separator.line);
                check_points(&ends(separator.line))?;
            }
            Shape::Room(room) => {
                room.position = transform.apply(room.position);
                check_points(&[room.position])?;
            }
            Shape::Section(section) => {
                let line = transform.apply_line(section.line);
                let by = line.length() / section.line.length();
                for value in section.jogs.iter_mut().flatten() {
                    *value *= by;
                }
                section.line = line;
                section.mark = section.mark.map(|at| transform.apply(at));
                // Turned round if mirrored, as it looks to the left.
                if transform.is_mirrored() {
                    section.turn(false);
                    section.line = Line2::new(line.end, line.start);
                }
                section.check()?;
                check_points(&ends(line))?;
            }
            Shape::Level(_) => return Err(wrong_kind(id, "element that can move in plan")),
        }
        Ok(Record::Instance(instance))
    }

    /// Checks that what is drawn on an elevation, a section or a sheet is by
    /// itself, as across and up there are nothing like they are in plan.
    fn check_one_side(&self, ids: &BTreeSet<ElementId>) -> Result<()> {
        let mut sides = ids.iter().map(|id| self.drafted_side(*id));
        let first = sides.next().flatten();
        match sides.all(|side| side == first) {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "what is drawn on an elevation, a section or a sheet changes by itself".into(),
            )),
        }
    }

    /// Whether these are all notes and tags, which then move without what they point to.
    pub(crate) fn are_only_pointers(&self, ids: &BTreeSet<ElementId>) -> bool {
        ids.iter().all(|id| {
            let is_one = match self.instance(*id).map(|i| &i.shape) {
                Ok(Shape::Note(_) | Shape::Tag(_)) => true,
                Ok(Shape::Drafting(d)) => {
                    matches!(
                        d.kind,
                        crate::Draft::Text(_)
                            | crate::Draft::Keynote { .. }
                            | crate::Draft::Tag { .. }
                    )
                }
                _ => false,
            };
            // Copies of a group have to stay the same as each other.
            is_one && self.group_of(*id).is_none()
        })
    }

    /// Moves elements, without regard to what they were joined to. Notes that
    /// are moved by themselves still point to what they did.
    pub fn transform(&mut self, ids: &BTreeSet<ElementId>, transform: &Transform) -> Result<()> {
        self.check_one_side(ids)?;
        let ids = &self.with_marks(ids);
        self.check_unpinned(ids)?;
        // Openings in roofs and the like go with them.
        let inside = self.openings_in(ids);
        let points = transform.is_shift() && self.are_only_pointers(ids);
        let mut records = vec![];
        for id in ids.union(&inside) {
            // What is set into a moving wall goes with it, and lines with their plane.
            let datum = self.datum_under(*id);
            let carried = self.host_of(*id).ok().or(datum);
            if !carried.is_some_and(|host| ids.contains(&host)) {
                let mut record = self.transformed(*id, transform)?;
                if points && let Record::Instance(new) = &mut record {
                    match (&mut new.shape, &self.instance(*id)?.shape) {
                        (Shape::Note(new), Shape::Note(was)) => new.note.point_as(&was.note),
                        (new @ Shape::Tag(_), was) => {
                            let mut hosts = new.tag_hosts();
                            for (new, was) in hosts.iter_mut().zip(was.tag_hosts()) {
                                new.line.end = was.line.end;
                            }
                            new.set_tag_hosts(&hosts);
                        }
                        (Shape::Drafting(new), Shape::Drafting(was)) => {
                            new.kind.point_as(&was.kind);
                        }
                        _ => {}
                    }
                }
                records.push((*id, record));
            }
        }
        for (id, record) in records {
            self.write(id, Some(record));
        }
        self.carry_parts(ids, transform)?;
        self.leave_walls(ids)?;
        self.leave_dormers(ids)?;
        self.carry_groups(ids, transform);
        Ok(())
    }

    /// Places copies of elements. Walls bring their doors and windows with
    /// them, and whole groups make another copy of the group.
    ///
    /// Copies keep every value except their mark, which is meant to identify
    /// one element.
    pub fn copy(
        &mut self,
        ids: &BTreeSet<ElementId>,
        transform: &Transform,
    ) -> Result<Vec<ElementId>> {
        let pairs = self.copy_pairs(ids, transform)?;
        self.copy_groups(&pairs, transform);
        Ok(pairs.into_values().collect())
    }

    /// The same without regard to groups.
    pub(crate) fn copy_pairs(
        &mut self,
        ids: &BTreeSet<ElementId>,
        transform: &Transform,
    ) -> Result<std::collections::BTreeMap<ElementId, ElementId>> {
        self.check_one_side(ids)?;
        let ids = &(ids | &self.openings_in(ids));
        let hosted: Vec<_> = self
            .openings()
            .filter(|(_, o)| ids.contains(&o.host))
            .map(|(id, o)| (id, o.host))
            .collect();
        // Footings, bars and plates come along with what they belong to too,
        // however far removed.
        let mut resting = vec![];
        let mut carried: BTreeSet<_> = ids.iter().copied().collect();
        let supported: Vec<_> = self.supported().collect();
        loop {
            let before = resting.len();
            for (id, host) in &supported {
                if carried.contains(host) && !resting.contains(&(*id, *host)) {
                    resting.push((*id, *host));
                    carried.insert(*id);
                }
            }
            if resting.len() == before {
                break;
            }
        }
        let alone = ids.iter().filter(|id| {
            !hosted.iter().any(|(h, _)| h == *id)
                // By itself, it would be there twice.
                && !supported.iter().any(|(s, _)| s == *id)
        });
        let mut records = vec![];
        for id in alone {
            if self.family_kind(self.family_of(*id)?)? == FamilyKind::InPlace {
                return Err(Error::Locked("an in-place family's single instance".into()));
            }
            records.push((*id, unmarked(self.transformed(*id, transform)?)));
        }
        let hosted = hosted
            .into_iter()
            .map(|(id, host)| Ok((id, host, unmarked(self.record(id)?.clone()))))
            .collect::<Result<Vec<_>>>()?;

        let mut copies = std::collections::BTreeMap::new();
        let (phase, option) = (self.working_phase(), self.active_option());
        let revisions = self.revisions();
        let fresh = |record: &mut Record| {
            // Built when and where everything else now is.
            if let Record::Instance(i) = record
                && crate::phase::is_phased(&i.shape)
            {
                (i.created, i.demolished, i.option) = (phase, None, option);
            }
            if let Record::Instance(i) = record {
                i.pinned = false;
                if let Shape::Drafting(d) = &mut i.shape {
                    d.kind.reopen(&revisions);
                }
                // It still measures what the other does, which holds that.
                if let Shape::Dimension(d) = &mut i.shape {
                    d.locks.clear();
                    d.equal = false;
                }
            }
        };
        for (id, mut record) in records {
            fresh(&mut record);
            if let Record::Instance(Instance {
                shape: Shape::Room(room),
                ..
            }) = &mut record
            {
                room.number = self.next_room_number(room.scheme.is_some());
            }
            if let Record::Instance(i) = &mut record
                && i.shape.name().is_some()
            {
                let name = self.next_name(&i.shape);
                i.shape.set_name(&name);
            }
            let is_section =
                matches!(&record, Record::Instance(i) if matches!(i.shape, Shape::Section(_)));
            let copy = self.add(record);
            copies.insert(id, copy);
            if is_section {
                // It is cropped and shown in the same way.
                let side = crate::Side::Section;
                let shown = self.own_upright(Some(side(id)));
                if shown != self.plain_upright(Some(side(id))) {
                    self.write_upright(crate::Upright {
                        on: Some(side(copy)),
                        ..shown
                    });
                }
            }
        }
        for copy in copies.values() {
            // Walls copied with the roof over or under them follow the new one.
            if let Ok(wall) = self.wall(*copy) {
                let new = |old: Option<ElementId>| old.map(|id| *copies.get(&id).unwrap_or(&id));
                let (top, foot) = (new(wall.attached), new(wall.standing));
                if (top, foot) != (wall.attached, wall.standing) {
                    self.update_wall(*copy, |w| (w.attached, w.standing) = (top, foot))?;
                }
            }
            if let Ok(host) = self.railing(*copy).map(|r| r.host)
                && let Some(new) = host.and_then(|id| copies.get(&id))
            {
                self.host_railing(*copy, Some(*new))?;
            }
            // Of two that cross, the same one runs through. What is said of
            // walls that were not copied is not of this one.
            if let Ok(wall) = self.wall(*copy)
                && !wall.through.is_empty()
            {
                let through = wall.through.iter().filter_map(|id| copies.get(id));
                let through = through.copied().collect();
                self.update_wall(*copy, |w| w.through = through)?;
            }
            if let Ok(joined) = self.slab(*copy).map(|s| s.joined)
                && let Some(main) = joined.and_then(|id| copies.get(&id))
            {
                self.update_slab(*copy, |s| s.joined = Some(*main))?;
            }
            if let Ok(through) = self.shaft(*copy).map(|s| s.through)
                && let Some(host) = through.and_then(|t| copies.get(&t.host))
            {
                self.update_instance(*copy, |i| {
                    if let Shape::Shaft(shaft) = &mut i.shape
                        && let Some(through) = &mut shaft.through
                    {
                        through.host = *host;
                    }
                })?;
            }
            if let Some(small) = self.dormer_of(*copy) {
                self.set_dormer(*copy, copies.get(&small).copied())?;
            }
        }
        self.follow_planes(&copies)?;
        self.follow_copies(&copies)?;
        for (id, host, mut record) in hosted {
            fresh(&mut record);
            if let Record::Instance(i) = &mut record
                && let Shape::Opening(opening) = &mut i.shape
            {
                opening.host = copies[&host];
            }
            copies.insert(id, self.add(record));
        }
        for (id, host) in resting {
            let mut record = unmarked(self.record(id)?.clone());
            fresh(&mut record);
            if let Record::Instance(i) = &mut record
                && let Shape::Structural(structural) = &mut i.shape
            {
                structural.set_host(copies[&host]);
            }
            copies.insert(id, self.add(record));
        }
        crate::paste::repoint(self, &copies)?;
        Ok(copies)
    }

    /// Moves elements, with the walls joined to them following.
    ///
    /// Neighbours stay on their own lines and grow or shrink to the new
    /// corner. Those at the ends of a wall that moves along itself go with it,
    /// or stretch if they are in line with it or curved, while an end that is on
    /// the side of another stays there. Where that is impossible the join is
    /// simply left behind.
    pub fn move_joined(&mut self, ids: &BTreeSet<ElementId>, dx: f64, dy: f64) -> Result<()> {
        let walls: Vec<(ElementId, Line2)> = self
            .instances()
            .filter_map(|(id, i)| match &i.shape {
                Shape::Wall(wall) => Some((id, wall.line)),
                _ => None,
            })
            .collect();
        let transform = Transform::translation(dx, dy);
        let is_along = |line: Line2| {
            let (x, y) = (line.end.x - line.start.x, line.end.y - line.start.y);
            // An arc always moves across itself somewhere.
            !line.is_arc() && (x * dy - y * dx).abs() / line.length() < 1e-6
        };
        let mut ids = ids.clone();
        let sliding: Vec<_> = walls
            .iter()
            .filter(|(id, l)| ids.contains(id) && is_along(*l))
            .flat_map(|(_, l)| ends(*l).map(|at| (*l, at)))
            .collect();
        for (mate, l) in &walls {
            let turns = |(line, at): &(Line2, Point2)| {
                let meets = !l.is_arc() && ends(*l).iter().any(|e| near(*e, *at));
                meets && l.crossing(*line, *at).is_some()
            };
            if !self.is_pinned(*mate) && sliding.iter().any(turns) {
                ids.insert(*mate);
            }
        }
        let ids = &ids;
        self.transform(ids, &transform)?;

        let still: Vec<_> = walls.iter().filter(|(id, _)| !ids.contains(id)).collect();
        for (id, old) in walls.iter().filter(|(id, _)| ids.contains(id)) {
            let moved = transform.apply_line(*old);
            let mut line = moved;
            for (end, at) in ends(*old).into_iter().enumerate() {
                if is_along(*old) {
                    for (mate, l) in &still {
                        let met = ends(*l).into_iter().position(|e| near(e, at));
                        if let Some(mate_end) = met {
                            let to = transform.apply(at);
                            if l.is_arc() {
                                self.bend_wall_end(*mate, mate_end, to)?;
                                continue;
                            }
                            if l.crossing(*old, at).is_some() {
                                continue;
                            }
                            let turned = l.with_end(mate_end, to);
                            let (a, b) = (l.direction_at(0.0), turned.direction_at(0.0));
                            if a.0 * b.0 + a.1 * b.1 <= 0.0 {
                                let why = "there is no room for the wall in line with it";
                                return Err(Error::InvalidValue(why.into()));
                            }
                            self.move_wall_end(*mate, mate_end, to)?;
                        }
                    }
                    let is_side = |l: &Line2| {
                        let ends = ends(*l).iter().any(|e| near(*e, at));
                        !ends && gap(*l, at) <= 1.0 && l.crossing(*old, at).is_some()
                    };
                    if still.iter().any(|(_, l)| is_side(l)) {
                        let held = line.with_end(end, at);
                        let (a, b) = (old.direction_at(0.0), held.direction_at(0.0));
                        if held.length() > 1.0 && a.0 * b.0 + a.1 * b.1 > 0.0 {
                            line = held;
                        }
                    }
                    continue;
                }
                // Another moving wall at this corner carries it along unchanged.
                let shared = walls.iter().any(|(other, l)| {
                    other != id && ids.contains(other) && ends(*l).iter().any(|e| near(*e, at))
                });
                if shared {
                    continue;
                }
                let mates: Vec<_> = still
                    .iter()
                    .flat_map(|(mate, l)| ends(*l).map(|e| (*mate, *l, e)))
                    .enumerate()
                    .filter(|(_, (_, _, e))| near(*e, at))
                    .map(|(i, (mate, l, _))| (mate, l, i % 2))
                    .collect();
                if let Some((_, first, _)) = mates.first() {
                    let corner = moved.crossing(*first, at);
                    let in_line = |l: &Line2| {
                        !l.is_arc() && !first.is_arc() && l.crossing(*first, at).is_none()
                    };
                    let straight = mates.len() == 1 || mates.iter().all(|(_, l, _)| in_line(l));
                    if let Some(corner) = corner.filter(|_| straight) {
                        line = line.with_end(end, corner);
                        for (mate, _, mate_end) in &mates {
                            self.move_wall_end(*mate, *mate_end, corner)?;
                        }
                    } else if let [(mate, l, mate_end)] = mates[..]
                        && corner.is_none()
                        && l.is_arc()
                    {
                        // Out of reach of its circle.
                        self.bend_wall_end(mate, mate_end, transform.apply(at))?;
                    }
                } else if let Some((_, host)) = still.iter().find(|(_, l)| gap(*l, at) <= 1.0) {
                    // It ran into the side of a wall that is staying put.
                    let meet = moved.crossing(*host, at).filter(|p| gap(*host, *p) <= 1.0);
                    line = meet.map_or(line, |p| line.with_end(end, p));
                }
            }
            if line != moved {
                self.set_wall_line(*id, line)?;
            }
            // Walls that ran into the side of this one.
            for (mate, l) in &still {
                for (end, at) in ends(*l).into_iter().enumerate() {
                    let at_corner = ends(*old).iter().any(|e| near(*e, at));
                    if !at_corner
                        && gap(*old, at) <= 1.0
                        && let Some(meet) = l.crossing(line, at).filter(|p| gap(line, *p) <= 1.0)
                    {
                        self.move_wall_end(*mate, end, meet)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Takes one end of a curved wall somewhere else. It turns through as much
    /// as it did, on another circle.
    fn bend_wall_end(&mut self, wall: ElementId, end: usize, to: Point2) -> Result<()> {
        if self.is_pinned(wall) {
            return Ok(());
        }
        let mut line = self.wall(wall)?.line;
        let way = |l: Line2| (l.end.x - l.start.x, l.end.y - l.start.y);
        let old = way(line);
        match end {
            0 => line.start = to,
            _ => line.end = to,
        }
        let new = way(line);
        if old.0 * new.0 + old.1 * new.1 <= 0.0 {
            return Err(Error::InvalidValue(
                "there is no room for the curved wall at its end".into(),
            ));
        }
        self.set_wall_line(wall, line)
    }

    fn move_wall_end(&mut self, wall: ElementId, end: usize, to: Point2) -> Result<()> {
        if self.is_pinned(wall) {
            // The join is left behind instead.
            return Ok(());
        }
        let line = self.wall(wall)?.line;
        self.set_wall_line(wall, line.with_end(end, to))
    }

    /// Adds a wall like another, but along another line and with nothing in it.
    pub fn create_wall_like(&mut self, wall: ElementId, line: Line2) -> Result<ElementId> {
        crate::transaction::check_line(line)?;
        self.wall(wall)?;
        let mut record = unmarked(self.record(wall)?.clone());
        if let Record::Instance(i) = &mut record
            && let Shape::Wall(w) = &mut i.shape
        {
            w.line = line;
        }
        if let Record::Instance(i) = &mut record {
            i.pinned = false;
        }
        Ok(self.add(record))
    }

    /// Holds elements where they are, or lets them go.
    pub fn set_pinned(&mut self, ids: &BTreeSet<ElementId>, pinned: bool) -> Result<()> {
        for id in ids {
            self.update_instance(*id, |i| i.pinned = pinned)?;
        }
        Ok(())
    }

    /// Makes elements larger or smaller in plan about a point that stays put.
    /// What has a size of its own, such as a door or a desk, only moves.
    pub fn scale(&mut self, ids: &BTreeSet<ElementId>, about: Point2, by: f64) -> Result<()> {
        if !by.is_finite() || by <= 0.0 {
            return Err(Error::InvalidValue(
                "a scale must be more than nothing".into(),
            ));
        }
        self.transform(ids, &Transform::scaling(about, by))?;
        let hosted: Vec<_> = self
            .openings()
            .filter(|(_, o)| ids.contains(&o.host))
            .map(|(id, _)| id)
            .collect();
        for id in hosted {
            self.update_opening(id, |o| o.along *= by)?;
        }
        for id in ids {
            if self.wall(*id).is_ok() {
                self.regrid(*id, |g| g.stretch(by))?;
                self.reprofile(*id, |p| p.stretch(by))?;
            }
        }
        Ok(())
    }

    /// Cuts a wall in two with a gap between, centred on a point.
    pub fn split_with_gap(&mut self, wall: ElementId, at: Point2, gap: f64) -> Result<ElementId> {
        let line = self.wall(wall)?.line;
        let cut = line.distance_along(at);
        let (from, to) = (cut - gap / 2.0, cut + gap / 2.0);
        if !gap.is_finite() || gap <= 0.0 || from <= 0.0 || to >= line.length() {
            return Err(Error::InvalidValue(
                "there is no room there for that gap".into(),
            ));
        }
        let openings: Vec<_> = self.openings().filter(|(_, o)| o.host == wall).collect();
        for (id, o) in openings.iter().map(|(id, o)| (*id, o.along)) {
            let half = self.size_of(id)?.width / 2.0;
            if o + half > from && o - half < to {
                return Err(Error::InvalidValue(
                    "a wall cannot be split through an opening".into(),
                ));
            }
        }
        let rest = self.split_wall(wall, at)?;
        // Both lines are worked out from the whole, so that arcs stay true.
        self.set_wall_line(wall, line.part(0.0, from))?;
        self.set_wall_line(rest, line.part(to, line.length()))?;
        Ok(rest)
    }

    /// Cuts a wall in two at the point of its location line nearest to `at`.
    /// The original keeps its start. Returns the new wall, which has the rest.
    pub fn split_wall(&mut self, wall: ElementId, at: Point2) -> Result<ElementId> {
        let line = self.wall(wall)?.line;
        check_points(&[at])?;
        let cut = line.distance_along(at);
        let at = line.at(cut);
        if !(0.0..=line.length()).contains(&cut) || near(at, line.start) || near(at, line.end) {
            return Err(Error::InvalidValue(
                "a wall can only be split between its ends".into(),
            ));
        }
        let mut beyond = vec![];
        for (id, o) in self.openings().filter(|(_, o)| o.host == wall) {
            let half = self.size_of(id)?.width / 2.0;
            if (o.along - cut).abs() < half {
                return Err(Error::InvalidValue(
                    "a wall cannot be split through an opening".into(),
                ));
            }
            if o.along > cut {
                beyond.push(id);
            }
        }
        let rest = self.create_wall_like(wall, line.with_end(0, at))?;
        for id in beyond {
            self.update_opening(id, |o| {
                o.host = rest;
                o.along -= cut;
            })?;
        }
        self.regrid(rest, |g| g.shift(cut))?;
        self.reprofile(rest, |p| p.shift(cut))?;
        // The new ends meet in the usual way. Only the old ones keep theirs.
        self.set_wall_join(rest, 0, WallJoin::Miter)?;
        self.set_wall_join(wall, 1, WallJoin::Miter)?;
        self.set_wall_line(wall, line.with_end(1, at))?;
        self.split_edges(wall, rest, line, cut)?;
        Ok(rest)
    }
}
