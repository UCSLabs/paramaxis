//! Moving things as seen from the side: across a view and up it.

use std::collections::BTreeSet;

use crate::document::wrong_kind;
use crate::model::{Record, Shape};
use crate::plane::WorkPlane;
use crate::site::Site;
use crate::structure::Structural;
use crate::transaction::{Transaction, check_points};
use crate::{ElementId, Error, Point2, Result, Side, TopConstraint, Transform};

impl TopConstraint {
    /// What it becomes when all that it belongs to goes up.
    fn raised(self, by: f64) -> Self {
        match self {
            Self::Level { level, offset } => Self::Level {
                level,
                offset: offset + by,
            },
            // That is from the base, which goes up too.
            Self::Unconnected { .. } => self,
        }
    }
}

impl Transaction<'_> {
    /// Moves elements up, or down if negative, by changing how far they are
    /// from their levels. Walls bring their doors and windows with them. What
    /// has no height of its own, such as a grid, stays.
    pub fn raise(&mut self, ids: &BTreeSet<ElementId>, by: f64) -> Result<()> {
        self.check_unpinned(ids)?;
        check_points(&[Point2::new(0.0, by)])?;
        let openings = self.openings();
        let carried = openings.filter(|(_, o)| ids.contains(&o.host));
        let mut all: BTreeSet<_> = carried.map(|(id, _)| id).collect();
        all.extend(ids);
        for id in all {
            let shape = self.raised(id, ids, by)?;
            self.update_instance(id, |i| i.shape = shape)?;
        }
        Ok(())
    }

    fn raised(&self, id: ElementId, ids: &BTreeSet<ElementId>, by: f64) -> Result<Shape> {
        let mut shape = self.instance(id)?.shape.clone();
        // Whether what is on a plane is up or down by its second coordinate.
        let is_upright = |plane: &WorkPlane| self.surface(plane).is_ok_and(|s| !s.is_flat());
        match &mut shape {
            Shape::Wall(wall) => {
                wall.base_offset += by;
                wall.top = wall.top.raised(by);
            }
            Shape::Component(c) => c.offset += by,
            Shape::Opening(opening) => opening.sill += by,
            Shape::Slab(slab) => slab.offset += by,
            Shape::Room(room) => {
                room.base_offset += by;
                room.limit_offset += by;
            }
            // It goes with what it is in.
            Shape::Shaft(shaft) if shaft.through.is_some() => {}
            Shape::Shaft(shaft) => {
                shaft.base_offset += by;
                shaft.top = shaft.top.raised(by);
            }
            Shape::Stair(stair) => {
                stair.base_offset += by;
                stair.top = stair.top.raised(by);
            }
            Shape::Railing(railing) => railing.offset += by,
            Shape::Run(run) => run.ends.iter_mut().for_each(|z| *z += by),
            Shape::Site(Site::Terrain(terrain)) => terrain.offset += by,
            Shape::Site(Site::Mass(mass)) => mass.offset += by,
            Shape::Site(Site::Link(link)) => link.offset += by,
            // It goes with what it is on, if that is going too.
            Shape::Structural(s) if s.host().is_some_and(|h| ids.contains(&h)) => {}
            Shape::Structural(structural) => match structural {
                Structural::Beam(beam) => beam.ends.iter_mut().for_each(|z| *z += by),
                Structural::Post(post) => {
                    post.base_offset += by;
                    post.top = post.top.raised(by);
                }
                Structural::System(system) => system.offset += by,
                Structural::Truss(truss) => truss.offset += by,
                Structural::Pad(pad) => pad.offset += by,
                Structural::Trim(trim) => trim.up += by,
                Structural::Edging(edging) => edging.up += by,
                Structural::Strip { .. } | Structural::Rebar(_) | Structural::Connection(_) => {
                    return Err(wrong_kind(id, "element with a height of its own"));
                }
            },
            Shape::Line(line) => match &mut line.plane {
                WorkPlane::Flat(z) => *z += by,
                plane if is_upright(plane) => line.points.iter_mut().for_each(|p| p.y += by),
                _ => {}
            },
            Shape::Text(text) => match &mut text.plane {
                WorkPlane::Flat(z) => *z += by,
                plane if is_upright(plane) => text.at.y += by,
                _ => {}
            },
            Shape::Level(_) | Shape::Part(_) => {
                return Err(wrong_kind(id, "element that can move up with others"));
            }
            // It reaches up from the lowest level whatever is moved.
            Shape::Scope(_) => {}
            // Upright ones are as high as they are low.
            Shape::Plane(plane) => {
                for height in plane.heights.iter_mut().flatten() {
                    *height += by;
                }
            }
            Shape::Grid(_)
            | Shape::Section(_)
            | Shape::Separator(_)
            | Shape::Dimension(_)
            | Shape::Tag(_)
            | Shape::Note(_)
            | Shape::Import(_)
            | Shape::Site(_)
            | Shape::Drafting(_) => {}
        }
        Ok(shape)
    }

    /// Moves what is drawn on an elevation or a section, across it and up.
    pub fn move_drawn(
        &mut self,
        side: Side,
        ids: &BTreeSet<ElementId>,
        across: f64,
        up: f64,
    ) -> Result<()> {
        self.check_unpinned(ids)?;
        let by = Transform::translation(across, up);
        let points = self.are_only_pointers(ids);
        for id in ids {
            let mut instance = self.instance(*id)?.clone();
            let Shape::Drafting(drafting) = &mut instance.shape else {
                return Err(wrong_kind(*id, "drawing on an elevation or a section"));
            };
            if drafting.side != Some(side) {
                return Err(Error::InvalidValue("that is drawn on another view".into()));
            }
            let was = points.then(|| drafting.kind.clone());
            drafting.kind.transform(&by);
            if let Some(was) = was {
                drafting.kind.point_as(&was);
            }
            check_points(&drafting.kind.points())?;
            self.write(*id, Some(Record::Instance(instance)));
        }
        Ok(())
    }
}
