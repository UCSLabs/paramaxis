//! Callouts of elevations and sections: views that enlarge part of another. They
//! are kept as sections which go by what they are of, with a crop of their own.

use crate::model::{Section, Shape};
use crate::side_note::rightwards;
use crate::{
    Category, CropFrame, Document, ElementId, Error, Facing, Line2, Placed, Point2, Result,
    Setting, Side, Transaction, Upright,
};

/// How long the line of a callout of an elevation is, which only says which way
/// it looks.
const LONG: f64 = 1e6;
const USUAL: u32 = 100;

/// The line of something that shows what an elevation does, and how far it sees.
pub(crate) fn endless(facing: Facing) -> (Line2, f64) {
    let (x, y) = rightwards(facing);
    let end = Point2::new(x * LONG, y * LONG);
    (Line2::new(Point2::new(0.0, 0.0), end), LONG)
}

impl Document {
    /// A section that cuts the building where its own line is.
    pub(crate) fn cutting(&self, id: ElementId) -> Result<&Section> {
        let section = self.section(id)?;
        match section.of {
            None if section.blank => Err(Error::InvalidValue(
                "a drafting view shows nothing of the building".into(),
            )),
            None => Ok(section),
            Some(_) => Err(Error::InvalidValue(
                "a callout shows what the view it is of does: change that instead".into(),
            )),
        }
    }

    /// Whether something is a callout of an elevation or a section.
    pub fn is_side_callout(&self, id: ElementId) -> bool {
        self.section(id).is_ok_and(|s| s.of.is_some() && !s.is_copy)
    }

    /// Whether something is another view of the same as one of the four
    /// elevations that there always are.
    pub fn is_elevation_copy(&self, id: ElementId) -> bool {
        self.section(id).is_ok_and(|s| s.is_copy)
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
            Shape::Section(section) if section.of == of && !section.is_copy => {
                let crop = self.own_upright(Some(Side::Section(id))).crop?;
                Some((id, [crop.low, crop.high].map(|[x, y]| Point2::new(x, y))))
            }
            _ => None,
        });
        found.collect()
    }

    /// The template that says how large an elevation or section is drawn, if
    /// one does.
    pub(crate) fn scaled_by(&self, side: Side) -> Option<&crate::ViewTemplate> {
        let template = self.own_upright(Some(side)).template?;
        let template = self.template(template).ok()?;
        template.governs(Setting::Scale).then_some(template)
    }

    /// How many times smaller than life a view is drawn: as its template says,
    /// or as on its sheet, if it
    /// is on one, or else as was said. Callouts were once always at 1:50.
    pub fn scale_of(&self, view: Placed) -> u32 {
        let side = match view {
            Placed::Plan(id) => return self.view_scale(id).unwrap_or(USUAL),
            Placed::Elevation(facing) => Side::Facing(facing),
            Placed::Section(id) => Side::Section(id),
            _ => return USUAL,
        };
        if let Some(template) = self.scaled_by(side) {
            return template.settings.scale;
        }
        let sheet = self.sheet_of(view).and_then(|id| self.sheet(id).ok());
        let on = sheet.and_then(|s| s.viewports.iter().find(|v| v.view == view));
        on.map(|v| v.scale)
            .or_else(|| self.own_upright(Some(side)).scale)
            .unwrap_or(match view {
                Placed::Section(id) if self.is_side_callout(id) => USUAL / 2,
                _ => USUAL,
            })
    }

    /// The same for what can be drawn on. A sheet is as large as it is.
    pub fn side_scale(&self, side: Side) -> u32 {
        match side {
            Side::Facing(facing) => self.scale_of(Placed::Elevation(facing)),
            Side::Section(id) => self.scale_of(Placed::Section(id)),
            Side::Model(_) => USUAL,
            Side::Sheet(_) => 1,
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
        let scale = crate::view::larger(self.side_scale(of));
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
            Side::Facing(facing) => endless(facing),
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
            blank: false,
            legend: false,
            is_copy: false,
        };
        let id = self.add_named(Category::Sections, Shape::Section(section))?;
        let upright = Upright {
            on: Some(Side::Section(id)),
            crop: Some(crop),
            template: None,
            scale: Some(scale),
            ..like
        };
        self.check_upright(&upright)?;
        self.write_upright(upright);
        Ok(id)
    }

    /// Changes how many times smaller than life an elevation or section is
    /// drawn, on its sheet too if it is on one.
    pub fn set_side_scale(&mut self, side: Side, scale: u32) -> Result<()> {
        let view = match side {
            Side::Facing(facing) => Placed::Elevation(facing),
            Side::Section(id) => Placed::Section(id),
            _ => {
                return Err(Error::InvalidValue("that has no scale of its own".into()));
            }
        };
        if let Some(template) = self.scaled_by(side) {
            return match template.settings.scale == scale {
                true => Ok(()),
                false => Err(crate::view::locked(template)),
            };
        }
        self.update_upright(Some(side), |u| u.scale = Some(scale))?;
        self.scale_on_sheets(view, scale)
    }

    /// Draws a view at a scale on every sheet that it is on.
    fn scale_on_sheets(&mut self, view: Placed, scale: u32) -> Result<()> {
        for id in self.sheets() {
            let mut sheet = self.sheet(id)?.clone();
            let on = sheet.viewports.iter_mut();
            let mut on = on.filter(|v| v.view == view && v.scale != scale).peekable();
            if on.peek().is_some() {
                on.for_each(|v| v.scale = scale);
                self.write(id, Some(crate::model::Record::Sheet(sheet)));
            }
        }
        Ok(())
    }

    /// Has sheets draw elevations and sections as large as templates now say,
    /// or as they were before they followed one.
    pub(crate) fn follow_scales(&mut self, sides: impl IntoIterator<Item = Side>) -> Result<()> {
        for side in sides {
            let view = match side {
                Side::Facing(facing) => Placed::Elevation(facing),
                Side::Section(id) => Placed::Section(id),
                _ => continue,
            };
            let said = self.scaled_by(side).map(|t| t.settings.scale);
            let own = || self.own_upright(Some(side)).scale;
            if let Some(scale) = said.or_else(own) {
                self.scale_on_sheets(view, scale)?;
            }
        }
        Ok(())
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
