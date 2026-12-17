//! What elevations, sections and the 3D view leave out.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::model::{Record, Shape};
use crate::transaction::{Transaction, check_name};
use crate::{
    BuildingModel, Category, DetailLevel, Document, ElementId, Error, FilterUse, Graphics,
    PhaseFilter, Result, Side, ViewSettings, ViewTemplate, VisualStyle, Walk,
};

/// What one view leaves out, and how it shows the rest.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Upright {
    /// `None` for the usual 3D view.
    pub on: Option<Side>,
    /// What a 3D view other than the usual one goes by. No other view has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What the project's own parameters are on it.
    #[serde(
        with = "crate::model::pairs",
        default,
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub values: BTreeMap<crate::ParameterId, crate::Value>,
    pub hidden: BTreeSet<Category>,
    /// Categories drawn in some colour, or faded.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub graphics: BTreeMap<Category, Graphics>,
    /// The first has the last word.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<FilterUse>,
    /// What it takes what is hidden, the detail, the style and shadows from,
    /// if not its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<ElementId>,
    /// Hidden one by one.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub elements: BTreeSet<ElementId>,
    /// Elements drawn otherwise in it alone, over their category and filters.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub element_graphics: BTreeMap<ElementId, Graphics>,
    /// `None` for what is usual: shaded in 3D, and hidden lines elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<VisualStyle>,
    /// `None` for everything there is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<DetailLevel>,
    #[serde(default, skip_serializing_if = "is_off")]
    pub shadows: bool,
    /// Whether the sun's way across the sky is drawn, in 3D.
    #[serde(default, skip_serializing_if = "is_off")]
    pub sun_path: bool,
    /// Where the 3D view was last locked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<Orientation>,
    /// All that a 3D view shows, if not everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_box: Option<SectionBox>,
    /// The scope box that a 3D view is cut to, which then decides its section box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_box: Option<ElementId>,
    /// The edges that it is cut off at, if it has had any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<CropFrame>,
    /// The outline inside that, across and up, if it is not simply a rectangle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_shape: Option<crate::Loop>,
    /// Whether it can only be moved and zoomed, not turned.
    #[serde(default, skip_serializing_if = "is_off")]
    pub locked: bool,
    /// The way that it goes through the building, if it is a walkthrough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk: Option<Walk>,
    /// The stage of the work that it shows, if not the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<ElementId>,
    /// `None` for what is usual: the building as it is at the end of the phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_filter: Option<PhaseFilter>,
    /// The option that it shows of each option set that it does not leave to
    /// the one being edited or the primary.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "crate::model::id_pairs"
    )]
    pub options: BTreeMap<ElementId, ElementId>,
    /// Edges that it draws in its own way. No template says anything of those.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linework: Vec<crate::ViewEdge>,
    /// How many times smaller than life an elevation or section is drawn, if it
    /// has been said. See [`Document::scale_of`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<u32>,
}

pub(crate) fn is_off(on: &bool) -> bool {
    !on
}

/// What the 3D view looks at, and from where.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Orientation {
    /// In the middle of it, in millimetres.
    pub target: [f64; 3],
    /// From there to the eye.
    pub distance: f64,
    /// Radians round from along the plan, and up.
    pub yaw: f64,
    pub pitch: f64,
    /// How much it takes in across the shorter side of the view, in radians.
    #[serde(default = "usual_angle", skip_serializing_if = "is_usual")]
    pub angle: f64,
}

fn usual_angle() -> f64 {
    Orientation::USUAL
}

fn is_usual(angle: &f64) -> bool {
    *angle == Orientation::USUAL
}

/// The part of an upright view that is kept. In elevations and sections it is
/// millimetres across and up. In 3D it is a frame in front of the eye: across
/// and up from where it looks, for each unit ahead.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CropFrame {
    pub low: [f64; 2],
    pub high: [f64; 2],
    /// Whether it is kept for later, and cuts nothing off now.
    #[serde(default, skip_serializing_if = "is_off")]
    pub off: bool,
    /// Whether its edges are left out, though it still cuts.
    #[serde(default, skip_serializing_if = "is_off")]
    pub unseen: bool,
}

impl CropFrame {
    /// The least that it can be across in 3D, and in other views.
    pub const LEAST: f64 = 0.01;
    pub const LEAST_FLAT: f64 = 100.0;

    pub fn holds(&self, at: [f64; 2]) -> bool {
        (0..2).all(|i| (self.low[i]..=self.high[i]).contains(&at[i]))
    }

    fn check(&self, least: f64) -> Result<()> {
        let all = self.low.iter().chain(&self.high);
        let is_open = (0..2).all(|i| self.high[i] - self.low[i] >= least * 0.99);
        match all.into_iter().all(|v| v.is_finite()) && is_open {
            true => Ok(()),
            false => Err(Error::InvalidValue("a crop needs a size".into())),
        }
    }
}

/// A box that a 3D view shows the inside of, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SectionBox {
    /// Along each of its [axes](Self::axes), from the origin of the project.
    pub low: [f64; 3],
    pub high: [f64; 3],
    /// Radians round from along the plan.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: f64,
    /// Whether it is kept for later, and cuts nothing now.
    #[serde(default, skip_serializing_if = "is_off")]
    pub off: bool,
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl SectionBox {
    /// The least that it can be across.
    pub const LEAST: f64 = 100.0;

    /// The directions of its sides, the last of which is up.
    pub fn axes(&self) -> [[f64; 3]; 3] {
        let (sin, cos) = self.turn.sin_cos();
        [[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]]
    }

    /// Whether a place in the project is in it.
    pub fn holds(&self, p: [f64; 3]) -> bool {
        let axes = self.axes();
        (0..3).all(|i| {
            let at: f64 = axes[i].iter().zip(p).map(|(a, p)| a * p).sum();
            (self.low[i]..=self.high[i]).contains(&at)
        })
    }

    /// Where something that far along each of its axes is in the project.
    pub fn place(&self, at: [f64; 3]) -> [f64; 3] {
        let axes = self.axes();
        std::array::from_fn(|i| (0..3).map(|a| axes[a][i] * at[a]).sum())
    }

    /// How far it goes along each of its axes.
    pub fn size(&self) -> [f64; 3] {
        std::array::from_fn(|i| self.high[i] - self.low[i])
    }

    /// One of another size and turned another way, with the same middle on
    /// plan. It is on, whether or not this one is.
    pub fn resized(&self, size: [f64; 3], bottom: f64, turn: f64) -> Self {
        let middle = std::array::from_fn(|i| (self.low[i] + self.high[i]) / 2.0);
        let middle = self.place(middle);
        let turned = Self {
            turn: turn.rem_euclid(std::f64::consts::TAU),
            off: false,
            ..*self
        };
        let axes = turned.axes();
        let along = |i: usize| -> f64 { axes[i].iter().zip(middle).map(|(a, p)| a * p).sum() };
        let low = [along(0) - size[0] / 2.0, along(1) - size[1] / 2.0, bottom];
        Self {
            low,
            high: std::array::from_fn(|i| low[i] + size[i]),
            ..turned
        }
    }

    /// The same box with more room on every side.
    pub fn grown(&self, by: f64) -> Self {
        Self {
            low: self.low.map(|v| v - by),
            high: self.high.map(|v| v + by),
            ..*self
        }
    }
}

impl Orientation {
    /// How much a view from outside takes in.
    pub const USUAL: f64 = std::f64::consts::FRAC_PI_4;

    /// Which way round and up it looks from, as cameras take it.
    pub fn turned(&self) -> [f32; 2] {
        [self.yaw, self.pitch].map(|v| v as f32)
    }
}

impl Upright {
    /// The same view shown the way that a template says.
    pub fn styled(self, like: &ViewSettings) -> Self {
        Self {
            hidden: like.hidden.clone(),
            graphics: like.graphics.clone(),
            filters: like.filters.clone(),
            style: Some(like.style),
            detail: like.detail,
            shadows: like.shadows,
            phase_filter: Some(like.phase_filter).filter(|f| *f != PhaseFilter::ShowComplete),
            options: like.options.clone(),
            ..self
        }
    }

    /// The same view with what a template says, and the rest as it is.
    pub fn following(self, template: &ViewTemplate) -> Self {
        let shown = template.over(&self.settings());
        self.styled(&shown)
    }

    /// What a template can say, as this view has it.
    pub fn settings(&self) -> ViewSettings {
        ViewSettings {
            hidden: self.hidden.clone(),
            graphics: self.graphics.clone(),
            filters: self.filters.clone(),
            style: self.visual_style(),
            detail: self.detail.filter(|d| *d != DetailLevel::Fine),
            shadows: self.shadows,
            phase_filter: self.filter_of_phases(),
            options: self.options.clone(),
            ..Default::default()
        }
    }

    pub fn visual_style(&self) -> VisualStyle {
        self.style.unwrap_or(match self.on {
            None | Some(Side::Model(_)) => VisualStyle::Shaded,
            Some(_) => VisualStyle::HiddenLine,
        })
    }

    /// What it shows of each stage of the work.
    pub fn filter_of_phases(&self) -> PhaseFilter {
        self.phase_filter.unwrap_or(PhaseFilter::ShowComplete)
    }

    pub fn detail_level(&self) -> DetailLevel {
        self.detail.unwrap_or(DetailLevel::Fine)
    }

    /// What it is cut down to now, if anything.
    pub fn cut_to(&self) -> Option<SectionBox> {
        self.section_box.filter(|b| !b.off)
    }

    /// What it is cut off at now, if anything.
    pub fn cropped_to(&self) -> Option<CropFrame> {
        self.crop.filter(|c| !c.off)
    }

    /// Whether it leaves anything out.
    pub fn hides(&self) -> bool {
        !self.hidden.is_empty() || !self.elements.is_empty()
    }

    /// Whether it draws any edges in a way of their own.
    pub fn has_linework(&self) -> bool {
        !self.linework.is_empty()
    }

    /// Whether it draws anything other than as usual, or may leave it out by
    /// a filter.
    fn paints(&self) -> bool {
        !self.graphics.is_empty() || !self.filters.is_empty() || !self.element_graphics.is_empty()
    }

    /// Stops using filters and patterns that have gone.
    pub(crate) fn forget_graphics(&mut self, gone: impl Fn(ElementId) -> bool) {
        let mut settings = ViewSettings {
            graphics: std::mem::take(&mut self.graphics),
            filters: std::mem::take(&mut self.filters),
            ..ViewSettings::default()
        };
        settings.forget(&gone);
        (self.graphics, self.filters) = (settings.graphics, settings.filters);
        self.options
            .retain(|set, option| !gone(*set) && !gone(*option));
        if matches!(self.phase_filter, Some(PhaseFilter::Own(id)) if gone(id)) {
            self.phase_filter = None;
        }
    }

    pub(crate) fn section(&self) -> Option<ElementId> {
        match self.on {
            Some(Side::Section(id)) => Some(id),
            _ => None,
        }
    }
}

impl Document {
    fn uprights(&self) -> impl Iterator<Item = (ElementId, &Upright)> {
        self.others().filter_map(|(id, r)| match r {
            Record::Upright(upright) => Some((id, upright)),
            _ => None,
        })
    }

    /// The 3D views that have names, in order of those.
    pub fn named_views(&self) -> Vec<ElementId> {
        let named = self
            .uprights()
            .filter_map(|(id, u)| Some((id, u.name.as_ref()?)));
        let mut named: Vec<_> = named.collect();
        named.sort_by(|a, b| crate::schedule::natural(a.1, b.1));
        named.into_iter().map(|(id, _)| id).collect()
    }

    /// Whether there is such a 3D view, with a name of its own.
    pub fn is_named_view(&self, id: ElementId) -> bool {
        matches!(self.record(id), Ok(Record::Upright(u)) if u.name.is_some())
    }

    pub(crate) fn check_named_view(&self, id: ElementId) -> Result<()> {
        match self.is_named_view(id) {
            true => Ok(()),
            false => Err(wrong_kind(id, "3D view")),
        }
    }

    /// How an elevation or section is shown, or the 3D view if `None`, with
    /// the template that it follows taken into account.
    pub fn upright(&self, view: Option<Side>) -> Upright {
        let own = self.own_upright(view);
        let mut upright = match own.template.and_then(|t| self.template(t).ok()) {
            Some(template) => own.following(template),
            None => own,
        };
        if let Some(mut cut) = upright.scope_box.and_then(|id| self.scope_section_box(id)) {
            // It can still be turned off for now.
            cut.off = upright.section_box.is_some_and(|b| b.off);
            upright.section_box = Some(cut);
        }
        upright
    }

    /// The same as it would be without its template.
    pub(crate) fn own_upright(&self, view: Option<Side>) -> Upright {
        let found = self.uprights().find(|(_, u)| u.on == view);
        found.map_or_else(|| self.plain_upright(view), |(_, u)| u.clone())
    }

    /// The same as it would be had nothing been changed.
    pub(crate) fn plain_upright(&self, view: Option<Side>) -> Upright {
        Upright {
            on: view,
            ..Default::default()
        }
    }

    /// The categories that an elevation, section or the 3D view leaves out.
    pub fn hidden_on(&self, view: Option<Side>) -> BTreeSet<Category> {
        self.upright(view).hidden
    }

    /// Everything placed that is in some categories, and its tags.
    pub fn all_in(&self, categories: &BTreeSet<Category>) -> BTreeSet<ElementId> {
        let placed = self.instances().map(|(id, _)| id);
        let found = placed.filter(|id| self.category(*id).is_ok_and(|c| categories.contains(&c)));
        self.with_tags(found.collect())
    }

    /// Everything placed but some things and what they cannot be seen without,
    /// such as the wall that a door is in. Levels are never among it.
    pub fn all_but(&self, kept: &BTreeSet<ElementId>) -> BTreeSet<ElementId> {
        let hosts = kept.iter().filter_map(|id| {
            let host = self.host_of(*id).ok();
            host.or_else(|| self.host_of_part(*id).ok())
        });
        let seen: BTreeSet<_> = hosts.chain(kept.iter().copied()).collect();
        let others = self.instances().filter(|(id, i)| match &i.shape {
            Shape::Level(_) => false,
            Shape::Part(_) => {
                let host = self.host_of_part(*id);
                !seen.contains(id) && !host.is_ok_and(|h| kept.contains(&h))
            }
            shape => {
                let about = shape.tag_hosts();
                !seen.contains(id) && !about.iter().any(|h| kept.contains(&h.of))
            }
        });
        others.map(|(id, _)| id).collect()
    }

    /// Some things, and the tags that say something about them.
    pub fn with_tags(&self, mut ids: BTreeSet<ElementId>) -> BTreeSet<ElementId> {
        let tags = self.instances();
        let tags = tags.filter(|(_, i)| i.shape.tag_hosts().iter().any(|h| ids.contains(&h.of)));
        let tags: Vec<_> = tags.map(|(id, _)| id).collect();
        ids.extend(tags);
        ids
    }

    pub(crate) fn check_upright(&self, upright: &Upright) -> Result<()> {
        upright
            .phase
            .map_or(Ok(()), |p| self.phase(p).map(|_| ()))?;
        crate::view::check_choices(self, &upright.options, upright.filter_of_phases())?;
        self.check_view_edges(&upright.linework)?;
        self.check_own_values(Category::Views, &upright.values)?;
        for (id, graphics) in &upright.element_graphics {
            self.instance(*id)?;
            self.check_graphics(graphics)?;
        }
        if let Some(saved) = &upright.saved {
            let [x, y, z] = saved.target;
            let all = [x, y, z, saved.distance, saved.yaw, saved.pitch];
            let is_wide = (0.1..=2.5).contains(&saved.angle);
            if !all.iter().all(|v| v.is_finite()) || saved.distance <= 0.0 || !is_wide {
                return Err(Error::InvalidValue("a view must be from somewhere".into()));
            }
        }
        if let Some(within) = &upright.section_box {
            let [low, high] = [within.low, within.high];
            let all = low.iter().chain(&high).chain([&within.turn]);
            let is_open = low.iter().zip(high).all(|(a, b)| b - a >= MIN_SIZE);
            if !all.into_iter().all(|v| v.is_finite()) || !is_open {
                return Err(Error::InvalidValue("a section box needs a size".into()));
            }
            if matches!(upright.on, Some(Side::Facing(_) | Side::Section(_))) {
                return Err(Error::InvalidValue(
                    "only 3D views have a section box".into(),
                ));
            }
        }
        if let Some(crop) = &upright.crop {
            let is_flat = matches!(upright.on, Some(Side::Facing(_) | Side::Section(_)));
            crop.check(match is_flat {
                true => CropFrame::LEAST_FLAT,
                false => CropFrame::LEAST,
            })?;
            if !is_flat && upright.crop_shape.is_some() {
                let why = "3D views are only cropped to rectangles";
                return Err(Error::InvalidValue(why.into()));
            }
        }
        if let Some(shape) = &upright.crop_shape {
            let corner = |[x, y]: [f64; 2]| crate::Point2::new(x, y);
            let crop = upright.crop.map(|c| [c.low, c.high].map(corner));
            crate::crop_shape::check_shape(shape, crop)?;
        }
        if upright.scale == Some(0) {
            return Err(Error::InvalidValue("that scale is out of range".into()));
        }
        if let Some(walk) = &upright.walk {
            walk.check()?;
            if upright.name.is_none() {
                return Err(Error::InvalidValue(
                    "only a 3D view with a name goes anywhere".into(),
                ));
            }
        }
        if let Some(template) = upright.template {
            self.check_template(template, true)?;
        }
        upright.settings().check(self)?;
        for id in &upright.elements {
            self.instance(*id)?;
        }
        match (upright.on, &upright.name) {
            (Some(Side::Model(id)), Some(name)) => {
                check_name(name)?;
                self.check_named_view(id)
            }
            (Some(Side::Model(_)), None) | (_, Some(_)) => Err(Error::InvalidValue(
                "only a 3D view has a name of its own".into(),
            )),
            (Some(Side::Section(section)), None) => self.section_cut(section).map(|_| ()),
            (Some(Side::Sheet(_)), None) => {
                Err(Error::InvalidValue("a sheet is not a view".into()))
            }
            _ => Ok(()),
        }
    }
}

/// How a view draws some things, and what its filters leave out of it.
#[derive(Debug, Clone, Default)]
pub struct Painted {
    pub gone: BTreeSet<ElementId>,
    pub paints: BTreeMap<ElementId, Graphics>,
}

impl Document {
    /// Whether an elevation, section or 3D view may draw anything other than as
    /// usual, or leave it out by a filter.
    pub fn paints(&self, upright: &Upright) -> bool {
        upright.paints()
            || self.upright_era(upright).is_some()
            || !self.restyled().is_empty()
            || self.has_styled_lines()
    }

    /// What an elevation, section or 3D view draws other than as usual.
    /// The views that draw an element otherwise, by itself: plans by their
    /// number, and elevations, sections and 3D views by what they look at.
    pub fn drawn_otherwise(
        &self,
        id: ElementId,
    ) -> Vec<(std::result::Result<ElementId, Option<Side>>, Graphics)> {
        let plans = self.views().into_iter().filter_map(|(view, _)| {
            let own = self.element_graphics_in(view).ok()?.get(&id)?;
            Some((Ok(view), *own))
        });
        let uprights = self.uprights().filter_map(|(_, u)| {
            let own = u.element_graphics.get(&id)?;
            Some((Err(u.on), *own))
        });
        plans.chain(uprights).collect()
    }

    pub fn painted(&self, upright: &Upright, model: &BuildingModel) -> Painted {
        self.paint(upright, model, false)
    }

    /// The same for its solid picture. Where faces have colours, what the project
    /// says is for lines alone, while what the view says is for both.
    pub fn painted_solid(&self, upright: &Upright, model: &BuildingModel) -> Painted {
        self.paint(upright, model, upright.visual_style().is_colored())
    }

    fn paint(&self, upright: &Upright, model: &BuildingModel, spare_faces: bool) -> Painted {
        let mut painted = Painted::default();
        let look = self.upright_look(upright, model);
        let Some(mut look) = look.ok().filter(|_| self.paints(upright)) else {
            return painted;
        };
        if spare_faces {
            look.spare_faces();
        }
        let openings = model.walls().values().flat_map(|w| w.openings());
        let openings = openings.map(|o| &o.id);
        let ids = model.walls().keys().chain(model.slabs().keys());
        for id in ids.chain(model.components().keys()).chain(openings) {
            match look.of(*id) {
                None => {
                    painted.gone.insert(*id);
                }
                Some(graphics) if graphics != Graphics::default() => {
                    painted.paints.insert(*id, graphics);
                }
                Some(_) => {}
            }
        }
        painted
    }
}

impl Transaction<'_> {
    pub fn set_hidden_on(&mut self, view: Option<Side>, hidden: BTreeSet<Category>) -> Result<()> {
        let upright = self.upright(view);
        self.set_upright(Upright { hidden, ..upright })
    }

    /// Adds a 3D view that looks like another, under a name of its own.
    pub fn create_named_view(&mut self, name: &str, like: Upright) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Upright(_)))?;
        let mut view = Upright {
            on: None,
            name: Some(name.into()),
            ..like
        };
        let id = self.add(Record::Upright(view.clone()));
        view.on = Some(Side::Model(id));
        self.check_upright(&view)?;
        self.write(id, Some(Record::Upright(view)));
        Ok(id)
    }

    /// Changes how a view is shown. What its template says cannot be changed
    /// this way, and what it had of its own is kept for when it has none.
    pub fn set_upright(&mut self, mut upright: Upright) -> Result<()> {
        self.check_upright(&upright)?;
        if let Some(id) = upright.template {
            let template = self.template(id)?;
            let new = upright.settings();
            if upright.clone().following(template).settings() != new {
                return Err(crate::view::locked(template));
            }
            let own = self.own_upright(upright.on).settings();
            upright = upright.styled(&template.keep(&own, &new));
        }
        self.write_upright(upright);
        Ok(())
    }

    /// Makes an elevation, section or 3D view follow a template, or go back
    /// to how it was without one.
    pub fn set_upright_template(
        &mut self,
        view: Option<Side>,
        to: Option<ElementId>,
    ) -> Result<()> {
        let upright = Upright {
            template: to,
            ..self.own_upright(view)
        };
        self.check_upright(&upright)?;
        self.write_upright(upright);
        self.follow_scales(view)
    }

    /// Makes a template from how an elevation, section or 3D view is shown.
    pub fn create_upright_template(&mut self, name: &str, like: Option<Side>) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Template(_)))?;
        let mut settings = self.upright(like).settings();
        let mut free = BTreeSet::new();
        match like {
            Some(side @ (Side::Facing(_) | Side::Section(_))) => {
                settings.scale = self.side_scale(side);
            }
            // 3D views have none to give it.
            _ => drop(free.insert(crate::Setting::Scale)),
        }
        Ok(self.add(Record::Template(ViewTemplate {
            name: name.into(),
            settings,
            upright: true,
            free,
        })))
    }

    /// Changes what no template has a say in.
    pub(crate) fn update_upright(
        &mut self,
        view: Option<Side>,
        change: impl FnOnce(&mut Upright),
    ) -> Result<()> {
        let mut upright = self.own_upright(view);
        change(&mut upright);
        self.check_upright(&upright)?;
        self.write_upright(upright);
        Ok(())
    }

    pub(crate) fn write_upright(&mut self, upright: Upright) {
        let found = self.uprights().find(|(_, u)| u.on == upright.on);
        match found.map(|(id, _)| id) {
            Some(id) => self.write(id, Some(Record::Upright(upright))),
            None => drop(self.add(Record::Upright(upright))),
        }
    }
}

impl BuildingModel {
    /// A copy to show without some categories and elements, and what differs in it. Doors and
    /// windows leave their holes behind. Parts are shown in place of what they
    /// are part of, unless they are hidden.
    pub fn hiding(
        &self,
        doc: &Document,
        hidden: &BTreeSet<Category>,
        elements: &BTreeSet<ElementId>,
    ) -> (Self, BTreeSet<ElementId>) {
        let mut model = self.clone();
        let mut gone = BTreeSet::new();
        if !hidden.contains(&Category::Parts) {
            model.divide(doc, &mut gone);
        }
        // Parts go with what they are part of.
        let host = |id: &ElementId| doc.host_of_part(*id);
        let hides = |id: &ElementId| {
            doc.category(*id).is_ok_and(|c| hidden.contains(&c))
                || elements.contains(id)
                || !elements.is_empty() && host(id).is_ok_and(|h| elements.contains(&h))
        };
        model.leave_out(&hides, &mut gone);
        (model, gone)
    }
}
