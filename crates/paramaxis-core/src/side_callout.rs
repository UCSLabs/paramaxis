//! Callouts of elevations and sections: views that enlarge part of another. They
//! are kept as sections which go by what they are of, with a crop of their own.

use crate::model::{Section, Shape};
use crate::side_note::rightwards;
use crate::{
    Category, CropFrame, Document, ElementId, Error, Line2, Placed, Point2, Result, Side,
    Transaction, Upright,
};

/// How long the line of a callout of an elevation is, which only says which way
/// it looks.
const LONG: f64 = 1e6;

impl Document {
    /// A section that cuts the building where its own line is.
    pub(crate) fn cutting(&self, id: ElementId) -> Result<&Section> {
        let section = self.section(id)?;
        match section.of {
            None => Ok(section),
            Some(_) => Err(Error::InvalidValue(
                "a callout shows what the view it is of does: change that instead".into(),
            )),
        }
    }

    /// Whether something is a callout of an elevation or a section.
    pub fn is_side_callout(&self, id: ElementId) -> bool {
        self.section(id).is_ok_and(|s| s.of.is_some())
    }

    /// The elevation or section that a callout is of, or the same view if it is
    /// not one. Places across and up are the same on both.
    pub fn whole_side(&self, side: Side) -> Side {
        let of = match side {
            Side::Section(id) => self.section(id).ok().and_then(|s| s.of),
            _ => None,
        };
        of.unwrap_or(side)
    }

    /// The callouts of an elevation or section, and the part that each shows.
    pub fn side_callouts(&self, side: Side) -> Vec<(ElementId, [Point2; 2])> {
        let of = Some(self.whole_side(side));
        let found = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Section(section) if section.of == of => {
                let crop = self.own_upright(Some(Side::Section(id))).crop?;
                Some((id, [crop.low, crop.high].map(|[x, y]| Point2::new(x, y))))
            }
            _ => None,
        });
        found.collect()
    }

    /// How small a view is drawn on a sheet to begin with, if it has no scale of
    /// its own: what is enlarged is twice as large as the rest.
    pub fn usual_scale(&self, view: Placed) -> u32 {
        match view {
            Placed::Section(id) if self.is_side_callout(id) => 50,
            _ => 100,
        }
    }

    /// Callouts are of elevations and of sections that cut, and nothing else.
    pub(crate) fn check_callout(&self, of: Side) -> Result<()> {
        match of {
            Side::Facing(_) => Ok(()),
            Side::Section(id) => self.cutting(id).map(|_| ()),
            _ => Err(Error::InvalidValue(
                "only plans, elevations and sections have callouts".into(),
            )),
        }
    }
}

impl Transaction<'_> {
    /// Adds a view of part of an elevation or section, which looks as that does
    /// to begin with. A callout of a callout is of the same whole view.
    pub fn create_side_callout(
        &mut self,
        of: Side,
        name: &str,
        corners: [Point2; 2],
    ) -> Result<ElementId> {
        let like = self.upright(Some(of));
        let of = self.whole_side(of);
        self.check_callout(of)?;
        let [a, b] = corners;
        let crop = CropFrame {
            low: [a.x.min(b.x), a.y.min(b.y)],
            high: [a.x.max(b.x), a.y.max(b.y)],
            off: false,
            unseen: false,
        };
        let (line, depth) = match of {
            Side::Section(id) => self.section_cut(id)?,
            Side::Facing(facing) => {
                let (x, y) = rightwards(facing);
                let end = Point2::new(x * LONG, y * LONG);
                (Line2::new(Point2::new(0.0, 0.0), end), LONG)
            }
            _ => unreachable!("that has been checked"),
        };
        let section = Section {
            name: name.into(),
            line,
            depth,
            jogs: vec![],
            of: Some(of),
            mark: None,
            level: None,
        };
        let id = self.add_named(Category::Sections, Shape::Section(section))?;
        let upright = Upright {
            on: Some(Side::Section(id)),
            crop: Some(crop),
            template: None,
            ..like
        };
        self.check_upright(&upright)?;
        self.write_upright(upright);
        Ok(id)
    }

    /// Changes which part a callout shows.
    pub fn set_side_callout(&mut self, id: ElementId, [low, high]: [Point2; 2]) -> Result<()> {
        if !self.is_side_callout(id) {
            return Err(crate::document::wrong_kind(id, "callout"));
        }
        self.update_upright(Some(Side::Section(id)), |u| {
            if let Some(crop) = &mut u.crop {
                (crop.low, crop.high) = ([low.x, low.y], [high.x, high.y]);
            }
        })
    }
}
