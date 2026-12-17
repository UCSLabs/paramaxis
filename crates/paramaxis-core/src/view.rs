//! What views show, and how: scale, cut height, hidden things and colours.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::document::{Derived, wrong_kind};
use crate::model::{Record, View, ViewKind};
use crate::phase::Era;
use crate::transaction::{Transaction, check_name};
use crate::{
    BuildingModel, Category, CategoryKind, Color, Document, ElementId, Error, LinePattern,
    PhaseFilter, Point2, Result, ScheduleFilter,
};

/// How something is drawn, where that differs from usual.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Graphics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Faded into the background.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub halftone: bool,
    /// Which of the [pens](PENS) draws it, from 1, where it is not cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<u8>,
    /// The same for the outline of what is cut through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_weight: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<LinePattern>,
}

impl Graphics {
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    /// Takes what `over` says in place of its own. Anything singled out is no
    /// longer faded, unless that is how it is singled out.
    fn under(self, over: Self) -> Self {
        if over.is_usual() {
            return self;
        }
        Self {
            color: over.color.or(self.color),
            halftone: over.halftone,
            weight: over.weight.or(self.weight),
            cut_weight: over.cut_weight.or(self.cut_weight),
            pattern: over.pattern.or(self.pattern),
        }
    }
}

/// A filter as one view uses it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterUse {
    pub filter: ElementId,
    /// Whether what it finds is shown.
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Graphics::is_usual")]
    pub graphics: Graphics,
}

/// How much of everything a view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DetailLevel {
    Coarse,
    /// With the layers of walls.
    Medium,
    /// With pipes and conduits as wide as they are.
    Fine,
}

/// How much of each category a view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Details {
    pub usual: DetailLevel,
    pub by: BTreeMap<Category, DetailLevel>,
}

impl Details {
    /// The same for everything.
    pub fn all(usual: DetailLevel) -> Self {
        Self {
            usual,
            by: BTreeMap::new(),
        }
    }

    pub fn of(&self, category: Category) -> DetailLevel {
        self.by.get(&category).copied().unwrap_or(self.usual)
    }
}

impl DetailLevel {
    pub const ALL: [Self; 3] = [Self::Coarse, Self::Medium, Self::Fine];

    pub fn name(self) -> &'static str {
        match self {
            Self::Coarse => "Coarse",
            Self::Medium => "Medium",
            Self::Fine => "Fine",
        }
    }

    /// A number with one bit, different for each.
    pub fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// Which level of detail suits each scale. Scales are how many times smaller
/// than life things are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailScales {
    /// The last that is fine.
    pub fine: u32,
    /// The last that is medium. Any beyond it are coarse.
    pub medium: u32,
}

impl Default for DetailScales {
    fn default() -> Self {
        Self {
            fine: 20,
            medium: 50,
        }
    }
}

impl DetailScales {
    pub fn at(self, scale: u32) -> DetailLevel {
        if scale <= self.fine {
            DetailLevel::Fine
        } else if scale <= self.medium {
            DetailLevel::Medium
        } else {
            DetailLevel::Coarse
        }
    }

    /// What is wrong with it, if anything.
    pub(crate) fn problem(self) -> Option<&'static str> {
        (self.fine > self.medium).then_some("fine scales cannot go on past the medium ones")
    }
}

/// The levels of detail at which part of a family is seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "BTreeSet<DetailLevel>", into = "BTreeSet<DetailLevel>")]
pub struct Levels(u8);

impl Default for Levels {
    fn default() -> Self {
        Self::ALL
    }
}

impl Levels {
    pub const ALL: Self = Self(0b111);

    pub fn new(levels: impl IntoIterator<Item = DetailLevel>) -> Self {
        let bits = levels.into_iter().map(|l| l.bit() as u8);
        Self(bits.fold(0, |all, bit| all | bit))
    }

    pub fn has(self, level: DetailLevel) -> bool {
        self.0 & level.bit() as u8 != 0
    }

    pub fn with(self, level: DetailLevel, on: bool) -> Self {
        let bit = level.bit() as u8;
        Self(if on { self.0 | bit } else { self.0 & !bit })
    }

    pub fn is_all(&self) -> bool {
        *self == Self::ALL
    }

    pub fn is_none(&self) -> bool {
        self.0 == 0
    }

    /// Those that both have.
    pub(crate) fn both(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Those that another lacks.
    pub(crate) fn but(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The bits of those that it lacks, as [`DetailLevel::bit`] gives them.
    pub fn missing(self) -> u32 {
        u32::from(Self::ALL.0 & !self.0)
    }
}

impl From<BTreeSet<DetailLevel>> for Levels {
    fn from(levels: BTreeSet<DetailLevel>) -> Self {
        Self::new(levels)
    }
}

impl From<Levels> for BTreeSet<DetailLevel> {
    fn from(levels: Levels) -> Self {
        let all = DetailLevel::ALL.into_iter();
        all.filter(|l| levels.has(*l)).collect()
    }
}

/// Level views are told apart by which of these they look along, as axes: each
/// is the next 9 degrees round from along the plan.
const AXES: u32 = 20;

/// What decides which parts of families a view shows: how detailed it is, and
/// which way it looks if it is an elevation or a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sight(u32);

impl Sight {
    /// For a view that looks level, along a direction in plan.
    pub fn along(detail: DetailLevel, (x, y): (f64, f64)) -> Self {
        let turn = y.atan2(x) / std::f64::consts::PI * f64::from(AXES);
        let axis = turn.round().rem_euclid(f64::from(AXES)) as u32;
        Self(detail.bit() | 1 << (DetailLevel::ALL.len() as u32 + axis))
    }

    /// As numbers whose bits are compared with those of [`Prism::unseen`].
    ///
    /// [`Prism::unseen`]: crate::Prism::unseen
    pub fn bits(self) -> u32 {
        self.0
    }
}

/// For 3D views and plans.
impl From<DetailLevel> for Sight {
    fn from(detail: DetailLevel) -> Self {
        Self(detail.bit())
    }
}

/// Whether part of a family shows in elevations and sections, by the side of
/// the family that they look at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sides {
    /// From the front and the back.
    pub front: bool,
    /// From the left and the right.
    pub side: bool,
    /// The way from its front to its back, anticlockwise from along the plan.
    pub turn: f64,
}

impl Default for Sides {
    fn default() -> Self {
        Self {
            front: true,
            side: true,
            turn: std::f64::consts::FRAC_PI_2,
        }
    }
}

impl Sides {
    /// The bits of the views that do not show it.
    pub(crate) fn missing(self) -> u32 {
        if self.front && self.side {
            return 0;
        }
        let hides = |axis: &u32| {
            let along = f64::from(*axis) * std::f64::consts::PI / f64::from(AXES);
            // Half way between the two counts as the front.
            let is_front = (along - self.turn).cos().abs() >= 0.5_f64.sqrt() - 1e-6;
            !(if is_front { self.front } else { self.side })
        };
        let axes = (0..AXES).filter(hides);
        axes.fold(0, |all, axis| {
            all | 1 << (DetailLevel::ALL.len() as u32 + axis)
        })
    }
}

/// How a view fills in what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VisualStyle {
    /// Edges alone, so that everything is seen through.
    Wireframe,
    /// Edges, and white faces that hide what is behind them.
    #[default]
    HiddenLine,
    /// Coloured, with light falling on it.
    Shaded,
    /// Each colour the same whichever way it faces.
    Consistent,
    /// As what it is made of would look, without its edges.
    Realistic,
}

impl VisualStyle {
    pub const ALL: [Self; 5] = [
        Self::Wireframe,
        Self::HiddenLine,
        Self::Shaded,
        Self::Consistent,
        Self::Realistic,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Wireframe => "Wireframe",
            Self::HiddenLine => "Hidden line",
            Self::Shaded => "Shaded",
            Self::Consistent => "Consistent colours",
            Self::Realistic => "Realistic",
        }
    }

    /// Whether things have colours of their own.
    pub fn is_colored(self) -> bool {
        matches!(self, Self::Shaded | Self::Consistent | Self::Realistic)
    }

    fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// The settings that a template can share between views.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewSettings {
    /// How many times smaller than life it is when printed.
    #[serde(default = "usual_scale")]
    pub scale: u32,
    /// Height of the cut above the level, if not the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_height: Option<f64>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden: BTreeSet<Category>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub graphics: BTreeMap<Category, Graphics>,
    /// The first has the last word.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<FilterUse>,
    #[serde(default, skip_serializing_if = "is_usual_filter")]
    pub phase_filter: PhaseFilter,
    /// `None` for what suits the scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<DetailLevel>,
    /// Categories shown in more or less detail than the rest, in plans.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<Category, DetailLevel>,
    #[serde(default, skip_serializing_if = "VisualStyle::is_usual")]
    pub style: VisualStyle,
    /// Whether the sun casts them, on plans that look down.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shadows: bool,
    /// Whether true north is up the sheet for a plan. No template says this.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub to_north: bool,
    /// Whether walls drawn alike that meet keep a line between them, rather
    /// than reading as one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joins_shown: bool,
    /// The option that it shows of each option set that it does not leave to
    /// the one being edited or the primary.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "crate::model::id_pairs"
    )]
    pub options: BTreeMap<ElementId, ElementId>,
}

fn is_usual_filter(filter: &PhaseFilter) -> bool {
    *filter == PhaseFilter::default()
}

fn usual_scale() -> u32 {
    100
}

impl ViewSettings {
    /// The same but for some of them, which are as in another.
    fn with(&self, other: &Self, takes: impl Fn(Setting) -> bool) -> Self {
        let mut made = self.clone();
        if takes(Setting::Scale) {
            made.scale = other.scale;
        }
        if takes(Setting::CutHeight) {
            made.cut_height = other.cut_height;
        }
        if takes(Setting::Detail) {
            made.detail = other.detail;
        }
        if takes(Setting::Style) {
            made.style = other.style;
        }
        if takes(Setting::Shadows) {
            made.shadows = other.shadows;
        }
        if takes(Setting::PhaseFilter) {
            made.phase_filter = other.phase_filter;
        }
        if takes(Setting::Visibility) {
            made.hidden = other.hidden.clone();
            made.graphics = other.graphics.clone();
            made.details = other.details.clone();
            made.filters = other.filters.clone();
            made.options = other.options.clone();
        }
        made
    }
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            scale: usual_scale(),
            cut_height: None,
            hidden: BTreeSet::new(),
            graphics: BTreeMap::new(),
            filters: vec![],
            phase_filter: PhaseFilter::default(),
            detail: None,
            details: BTreeMap::new(),
            style: VisualStyle::default(),
            shadows: false,
            to_north: false,
            joins_shown: false,
            options: BTreeMap::new(),
        }
    }
}

impl ViewSettings {
    /// Sets how a category is drawn, forgetting it if that is the usual way.
    pub fn set_graphics(&mut self, category: Category, graphics: Graphics) {
        if graphics.is_usual() {
            self.graphics.remove(&category);
        } else {
            self.graphics.insert(category, graphics);
        }
    }

    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        if !(1..=100_000).contains(&self.scale) {
            return Err(Error::InvalidValue("that scale is out of range".into()));
        }
        if self.cut_height.is_some_and(|h| !(h.is_finite() && h > 0.0)) {
            return Err(Error::InvalidValue(
                "a plan is cut somewhere above its level".into(),
            ));
        }
        let used = self.filters.iter().map(|f| &f.graphics);
        used.chain(self.graphics.values())
            .try_for_each(|g| doc.check_graphics(g))?;
        self.filters
            .iter()
            .try_for_each(|f| doc.filter(f.filter).map(|_| ()))?;
        check_choices(doc, &self.options, self.phase_filter)
    }

    /// Stops using filters that have gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        self.filters.retain(|f| !gone(f.filter));
        self.options
            .retain(|set, option| !gone(*set) && !gone(*option));
        if matches!(self.phase_filter, PhaseFilter::Own(id) if gone(id)) {
            self.phase_filter = PhaseFilter::default();
        }
        let used = self.filters.iter_mut().map(|f| &mut f.graphics);
        used.chain(self.graphics.values_mut())
            .for_each(|g| g.forget(&gone));
        // One that said no more than that says nothing now.
        self.graphics.retain(|_, g| !g.is_usual());
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewTemplate {
    pub name: String,
    pub settings: ViewSettings,
    /// Whether it is for elevations, sections and 3D views, rather than plans.
    /// Those take from it what is hidden, the detail, the style and shadows, and
    /// elevations and sections their scale.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upright: bool,
    /// What it leaves to each view that follows it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub free: BTreeSet<Setting>,
}

/// Something that a template can say, or leave to each view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Setting {
    Scale,
    CutHeight,
    Detail,
    Style,
    Shadows,
    PhaseFilter,
    /// Categories and filters.
    Visibility,
}

impl ViewTemplate {
    /// Whether views cannot say this for themselves.
    pub fn governs(&self, setting: Setting) -> bool {
        !self.free.contains(&setting)
    }

    /// The settings of a view that follows this and has some of its own.
    pub fn over(&self, own: &ViewSettings) -> ViewSettings {
        own.with(&self.settings, |s| self.governs(s))
    }

    /// What a view keeps as its own when it is to look some way: what it can
    /// say for itself is new, and the rest as it was.
    pub(crate) fn keep(&self, own: &ViewSettings, new: &ViewSettings) -> ViewSettings {
        ViewSettings {
            to_north: new.to_north,
            ..own.with(new, |s| !self.governs(s))
        }
    }
}

/// Finds elements by category and by what their parameters hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewFilter {
    pub name: String,
    pub category: Category,
    /// All must pass.
    pub rules: Vec<ScheduleFilter>,
}

/// How a view shows things, with its template and filters taken into account.
pub struct Look<'a> {
    doc: &'a Document,
    settings: Cow<'a, ViewSettings>,
    /// What the whole project says of each category.
    styles: BTreeMap<Category, Graphics>,
    /// And of subcategories, by their object styles.
    parts: BTreeMap<ElementId, (Category, Graphics)>,
    /// Whether any line has a style of its own.
    styled_lines: bool,
    hidden: &'a BTreeSet<ElementId>,
    /// Elements drawn otherwise one by one, which has the last word.
    own: &'a BTreeMap<ElementId, Graphics>,
    filters: Vec<(FilterUse, &'a ViewFilter)>,
    /// `None` if everything is new, and so drawn as usual.
    era: Option<Era>,
    only: Option<&'a BTreeSet<ElementId>>,
    derived: Derived<'a>,
}

impl Look<'_> {
    /// How an element is drawn, or `None` if it is hidden.
    pub fn of(&self, id: ElementId) -> Option<Graphics> {
        self.of_part(id, None)
    }

    /// Whether any subcategory is drawn other than as usual.
    pub fn has_parts(&self) -> bool {
        !self.parts.is_empty()
    }

    /// The same for a part of it that is drawn as a subcategory, by its object
    /// style.
    pub fn of_part(&self, id: ElementId, part: Option<ElementId>) -> Option<Graphics> {
        let category = self.doc.category(id).ok()?;
        if self.hidden.contains(&id) || self.settings.hidden.contains(&category) {
            return None;
        }
        let collected = |only: &BTreeSet<ElementId>| {
            let host = self.doc.host_of(id).or_else(|_| self.doc.host_of_part(id));
            only.contains(&id) || host.is_ok_and(|h| only.contains(&h))
        };
        if category.kind() == CategoryKind::Model && !self.only.is_none_or(collected) {
            return None;
        }
        let mut style = self.styles.get(&category).copied();
        let part = part
            .and_then(|p| self.parts.get(&p))
            .filter(|(of, _)| *of == category);
        if let Some((_, part)) = part {
            style = Some(style.unwrap_or_default().under(*part));
        }
        // That of a region is for its edges alone.
        if self.styled_lines
            && category != Category::FilledRegions
            && let Some(own) = self.doc.style_of_line(id)
        {
            let own = self.doc.line_style(own).unwrap_or_default();
            style = Some(style.unwrap_or_default().under(own));
        }
        let own = self.settings.graphics.get(&category).copied();
        let mut graphics = match (style, own) {
            (Some(style), Some(own)) => Some(style.under(own)),
            _ => own.or(style),
        };
        if let Some(era) = &self.era
            // Parts are as old as what they are part of.
            && let Some(status) = era.status(self.doc, self.doc.host_of_part(id).unwrap_or(id))
        {
            let phased = self
                .doc
                .phase_graphics(self.settings.phase_filter, status)?;
            graphics = Some(graphics.unwrap_or_default().under(phased));
        }
        for (used, filter) in self.filters.iter().rev() {
            if filter.category == category && self.doc.passes(id, &filter.rules, &self.derived) {
                if !used.visible {
                    return None;
                }
                graphics = Some(graphics.unwrap_or_default().under(used.graphics));
            }
        }
        // Parts are drawn as what they are part of is.
        let one = self.own.get(&id).or_else(|| {
            let host = self.doc.host_of_part(id).ok()?;
            self.own.get(&host)
        });
        if let Some(one) = one {
            graphics = Some(graphics.unwrap_or_default().under(*one));
        }
        Some(graphics.unwrap_or_default())
    }

    /// Whether everything is shown in the usual way.
    pub fn is_plain(&self) -> bool {
        self.hidden.is_empty()
            && self.own.is_empty()
            && self.era.is_none()
            && self.only.is_none()
            && self.filters.is_empty()
            && self.settings.hidden.is_empty()
            && self.settings.graphics.is_empty()
            && self.styles.is_empty()
            && self.parts.is_empty()
            && !self.styled_lines
    }

    /// Keeps the colours of lines that the project chose off faces.
    pub(crate) fn spare_faces(&mut self) {
        for (category, style) in &mut self.styles {
            if *category != Category::Lines {
                style.color = None;
            }
        }
    }
}

impl Document {
    pub(crate) fn view(&self, id: ElementId) -> Result<&View> {
        match self.record(id)? {
            Record::View(view) => Ok(view),
            _ => Err(wrong_kind(id, "view")),
        }
    }

    /// The view that another is part of, or that itself. What is written in
    /// any part of a view belongs to the whole of it.
    pub fn whole_view(&self, id: ElementId) -> ElementId {
        let whole = self.view(id).ok().and_then(|v| v.part_of);
        whole.unwrap_or(id)
    }

    /// The views that are parts of another, in order of their names.
    pub fn view_parts(&self, id: ElementId) -> Vec<ElementId> {
        let parts = self.others().filter_map(|(other, r)| match r {
            Record::View(v) if v.part_of == Some(id) => Some((v.name.as_deref()?, other)),
            _ => None,
        });
        let mut parts: Vec<_> = parts.collect();
        parts.sort_by(|a, b| crate::schedule::natural(a.0, b.0));
        parts.into_iter().map(|(_, id)| id).collect()
    }

    pub fn filter(&self, id: ElementId) -> Result<&ViewFilter> {
        match self.record(id)? {
            Record::Filter(filter) => Ok(filter),
            _ => Err(wrong_kind(id, "filter")),
        }
    }

    pub fn filters(&self) -> Vec<ElementId> {
        let filters = self
            .others()
            .filter(|(_, r)| matches!(r, Record::Filter(_)));
        filters.map(|(id, _)| id).collect()
    }

    pub fn template(&self, id: ElementId) -> Result<&ViewTemplate> {
        match self.record(id)? {
            Record::Template(template) => Ok(template),
            _ => Err(wrong_kind(id, "view template")),
        }
    }

    pub fn templates(&self) -> Vec<ElementId> {
        let templates = self
            .others()
            .filter(|(_, r)| matches!(r, Record::Template(_)));
        templates.map(|(id, _)| id).collect()
    }

    /// The templates for plans, or those for all other views.
    pub fn templates_for(&self, upright: bool) -> Vec<ElementId> {
        let mut all = self.templates();
        all.retain(|id| self.template(*id).is_ok_and(|t| t.upright == upright));
        all
    }

    pub(crate) fn check_template(&self, id: ElementId, upright: bool) -> Result<()> {
        match self.template(id)?.upright == upright {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "that template is for another kind of view".into(),
            )),
        }
    }

    /// How many views follow a template.
    pub fn followers(&self, template: ElementId) -> usize {
        let follows = |(_, r): &(ElementId, &Record)| match r {
            Record::View(v) => v.template == Some(template),
            Record::Upright(u) => u.template == Some(template),
            _ => false,
        };
        self.others().filter(follows).count()
    }

    /// The elevations and sections that follow a template.
    fn sides_following(&self, template: ElementId) -> Vec<crate::Side> {
        let sides = self.others().filter_map(|(_, r)| match r {
            Record::Upright(u) if u.template == Some(template) => u.on,
            _ => None,
        });
        sides.collect()
    }

    /// The template that a view takes its settings from.
    pub fn template_of(&self, view: ElementId) -> Option<ElementId> {
        self.view(view).ok()?.template
    }

    /// The settings a view uses: what its template says if it has one, and
    /// otherwise its own.
    pub fn view_settings(&self, view: ElementId) -> Result<Cow<'_, ViewSettings>> {
        let view = self.view(view)?;
        let Some(template) = view.template else {
            return Ok(Cow::Borrowed(&view.settings));
        };
        let template = self.template(template)?;
        Ok(match template.free.is_empty() {
            true => Cow::Borrowed(&template.settings),
            false => Cow::Owned(template.over(&view.settings)),
        })
    }

    /// Whether a template, if there is one, says this for what follows it.
    pub fn governs(&self, template: Option<ElementId>, setting: Setting) -> bool {
        let template = template.and_then(|t| self.template(t).ok());
        template.is_some_and(|t| t.governs(setting))
    }

    pub fn detail_scales(&self) -> DetailScales {
        self.project().detail.unwrap_or_default()
    }

    /// The one chosen for a view, or else what suits its scale.
    pub fn detail_level(&self, settings: &ViewSettings) -> DetailLevel {
        let suits = || self.detail_scales().at(settings.scale);
        settings.detail.unwrap_or_else(suits)
    }

    /// That of a view, and of the categories that it shows otherwise.
    pub fn details(&self, settings: &ViewSettings) -> Details {
        Details {
            usual: self.detail_level(settings),
            by: settings.details.clone(),
        }
    }

    /// How many times smaller than life a view is when printed.
    pub fn view_scale(&self, view: ElementId) -> Result<u32> {
        Ok(self.view_settings(view)?.scale)
    }

    /// Opposite corners of the only part that a view shows, lowest first.
    pub fn crop(&self, view: ElementId) -> Option<[Point2; 2]> {
        self.stored_crop(view)
            .filter(|_| self.view(view).is_ok_and(|v| !v.crop_off))
    }

    /// The same whether or not it is on now: a scope box's, if it has one.
    pub fn stored_crop(&self, view: ElementId) -> Option<[Point2; 2]> {
        let scope = self.view_scope_box(view);
        let scope = scope.and_then(|id| Some(self.scope_box(id).ok()?.corners));
        scope.or(self.view(view).ok()?.crop)
    }

    /// Whether a view leaves out the edges of its crop.
    pub fn hides_crop(&self, view: ElementId) -> bool {
        self.view(view).is_ok_and(|v| v.crop_unseen)
    }

    /// The views that enlarge parts of another, and which parts.
    pub fn callouts_in(&self, view: ElementId) -> Vec<(ElementId, [Point2; 2])> {
        let view = self.whole_view(view);
        let views = self.others().filter_map(|(id, r)| match r {
            Record::View(v) if v.callout_of == Some(view) => Some((id, v.crop?)),
            _ => None,
        });
        views.collect()
    }

    /// Elements hidden one by one in a view.
    pub fn hidden_in(&self, view: ElementId) -> Result<&BTreeSet<ElementId>> {
        Ok(&self.view(view)?.hidden_elements)
    }

    /// Elements drawn otherwise in a plan, one by one.
    pub fn element_graphics_in(&self, view: ElementId) -> Result<&BTreeMap<ElementId, Graphics>> {
        Ok(&self.view(view)?.element_graphics)
    }

    /// How an elevation, section or 3D view shows things.
    pub fn upright_look<'a>(
        &'a self,
        upright: &'a crate::Upright,
        model: &'a BuildingModel,
    ) -> Result<Look<'a>> {
        let filters = upright.filters.iter();
        let filters = filters.map(|used| Ok((used.clone(), self.filter(used.filter)?)));
        Ok(Look {
            era: self.upright_era(upright),
            only: None,
            doc: self,
            hidden: &upright.elements,
            own: &upright.element_graphics,
            filters: filters.collect::<Result<_>>()?,
            settings: Cow::Owned(upright.settings()),
            styled_lines: self.has_styled_lines(),
            styles: self.restyled(),
            parts: self.restyled_parts(),
            derived: Derived::new(self, Some(model), false),
        })
    }

    pub fn look<'a>(&'a self, view: ElementId, model: &'a BuildingModel) -> Result<Look<'a>> {
        let settings = self.view_settings(view)?;
        let filters = settings.filters.clone().into_iter();
        let era = self.era_in(self.phase_of(view), settings.phase_filter);
        let only = match self.view(view)?.only {
            Some(assembly) => Some(self.assembly(assembly)?.members()),
            None => None,
        };
        Ok(Look {
            era,
            only,
            doc: self,
            settings,
            styled_lines: self.has_styled_lines(),
            styles: self.restyled(),
            parts: self.restyled_parts(),
            hidden: self.hidden_in(view)?,
            own: &self.view(view)?.element_graphics,
            filters: filters
                .map(|used| self.filter(used.filter).map(|f| (used, f)))
                .collect::<Result<_>>()?,
            derived: Derived::new(self, Some(model), false),
        })
    }
}

/// The next of the usual scales that is larger than one.
pub(crate) fn larger(scale: u32) -> u32 {
    let all = [100, 50, 20, 10, 5, 2, 1].into_iter();
    all.filter(|s| *s < scale).max().unwrap_or(1)
}

pub(crate) fn ordered([a, b]: [Point2; 2]) -> [Point2; 2] {
    [
        Point2::new(a.x.min(b.x), a.y.min(b.y)),
        Point2::new(a.x.max(b.x), a.y.max(b.y)),
    ]
}

pub(crate) fn check_crop([a, b]: [Point2; 2]) -> Result<()> {
    crate::transaction::check_points(&[a, b])?;
    match b.x - a.x >= 100.0 && b.y - a.y >= 100.0 {
        true => Ok(()),
        false => Err(Error::InvalidValue(
            "what a view shows must be 100 mm across or more".into(),
        )),
    }
}

pub(crate) fn locked(by: &ViewTemplate) -> Error {
    Error::Locked(format!(
        "this view, which follows the template {:?},",
        by.name
    ))
}

impl View {
    /// This one, looking in every way as another does: all but what it is
    /// called and which part it shows.
    fn like(&self, other: &Self) -> Self {
        Self {
            name: self.name.clone(),
            crop: self.crop,
            crop_shape: self.crop_shape.clone(),
            crop_off: self.crop_off,
            crop_unseen: self.crop_unseen,
            callout_of: self.callout_of,
            part_of: self.part_of,
            values: self.values.clone(),
            ..other.clone()
        }
    }
}

impl Transaction<'_> {
    pub(crate) fn update_view(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut View),
    ) -> Result<()> {
        let mut view = self.view(id)?.clone();
        edit(&mut view);
        let whole = view.part_of.unwrap_or(id);
        self.write(id, Some(Record::View(view.clone())));
        // The rest of them look the same.
        for other in std::iter::once(whole).chain(self.view_parts(whole)) {
            let old = self.view(other)?;
            let new = old.like(&view);
            if new != *old {
                self.write(other, Some(Record::View(new)));
            }
        }
        Ok(())
    }

    /// Changes which detail level new views have at each scale. Views there
    /// already keep the level they have.
    pub fn set_detail_scales(&mut self, scales: DetailScales) -> Result<()> {
        let old = self.detail_scales();
        let following = self.views().into_iter().filter_map(|(id, _)| {
            let view = self.view(id).ok()?;
            let free = view.settings.detail.is_none();
            let own = free && !self.governs(view.template, Setting::Detail);
            let scale = self.view_settings(id).ok()?.scale;
            let level = old.at(scale);
            (own && level != scales.at(scale)).then(|| (id, view.clone(), level))
        });
        for (id, mut view, level) in following.collect::<Vec<_>>() {
            view.settings.detail = Some(level);
            self.write(id, Some(Record::View(view)));
        }
        let mut project = self.project();
        project.detail = Some(scales).filter(|s| *s != DetailScales::default());
        self.set_project(project)
    }

    /// Changes a view's settings, or those of a template. What its template
    /// says cannot be changed in a view.
    pub fn set_view_settings(&mut self, id: ElementId, settings: ViewSettings) -> Result<()> {
        settings.check(self)?;
        if let Ok(template) = self.template(id) {
            let template = ViewTemplate {
                settings,
                ..template.clone()
            };
            self.write(id, Some(Record::Template(template)));
            return self.follow_scales(self.sides_following(id));
        }
        let view = self.view(id)?;
        let settings = match view.template {
            Some(template) => {
                let template = self.template(template)?;
                if template.over(&settings) != settings {
                    return Err(locked(template));
                }
                template.keep(&view.settings, &settings)
            }
            None => settings,
        };
        self.update_view(id, |v| v.settings = settings)
    }

    /// Says what a template leaves to each view that follows it.
    pub fn set_template_free(&mut self, id: ElementId, free: BTreeSet<Setting>) -> Result<()> {
        let template = ViewTemplate {
            free,
            ..self.template(id)?.clone()
        };
        self.write(id, Some(Record::Template(template)));
        self.follow_scales(self.sides_following(id))
    }

    pub fn set_view_scale(&mut self, view: ElementId, scale: u32) -> Result<()> {
        let settings = ViewSettings {
            scale,
            ..self.view_settings(view)?.into_owned()
        };
        self.set_view_settings(view, settings)
    }

    /// Makes a view follow a template, or go back to settings of its own.
    pub fn set_view_template(&mut self, view: ElementId, to: Option<ElementId>) -> Result<()> {
        to.map_or(Ok(()), |t| self.check_template(t, false))?;
        self.update_view(view, |v| v.template = to)
    }

    /// Makes a template from the settings that a view has now.
    pub fn create_template(&mut self, name: &str, like: ElementId) -> Result<ElementId> {
        let settings = self.view_settings(like)?.into_owned();
        self.check_unique(name, None, |r| matches!(r, Record::Template(_)))?;
        Ok(self.add(Record::Template(ViewTemplate {
            name: name.into(),
            settings,
            upright: false,
            free: BTreeSet::new(),
        })))
    }

    /// Copies a template under another name.
    pub fn duplicate_template(&mut self, id: ElementId, name: &str) -> Result<ElementId> {
        let like = self.template(id)?.clone();
        self.check_unique(name, None, |r| matches!(r, Record::Template(_)))?;
        Ok(self.add(Record::Template(ViewTemplate {
            name: name.into(),
            ..like
        })))
    }

    /// Hides elements in one view, or shows them again.
    pub fn set_hidden(
        &mut self,
        view: ElementId,
        ids: &BTreeSet<ElementId>,
        hidden: bool,
    ) -> Result<()> {
        for id in ids {
            self.instance(*id)?;
        }
        self.update_view(view, |v| {
            if hidden {
                v.hidden_elements.extend(ids);
            } else {
                v.hidden_elements.retain(|id| !ids.contains(id));
            }
        })
    }

    /// Draws elements otherwise in one plan, or as usual again if the
    /// graphics are usual.
    pub fn set_element_graphics(
        &mut self,
        view: ElementId,
        ids: &BTreeSet<ElementId>,
        graphics: Graphics,
    ) -> Result<()> {
        for id in ids {
            self.instance(*id)?;
        }
        self.check_graphics(&graphics)?;
        self.update_view(view, |v| {
            for id in ids {
                match graphics.is_usual() {
                    true => drop(v.element_graphics.remove(id)),
                    false => drop(v.element_graphics.insert(*id, graphics)),
                }
            }
        })
    }

    /// Makes a view show only what is between two corners, or everything again.
    pub fn set_crop(&mut self, view: ElementId, corners: Option<[Point2; 2]>) -> Result<()> {
        let crop = corners.map(ordered);
        crop.map_or(Ok(()), check_crop)?;
        // A crop of its own is no longer a scope box's.
        self.update_view(view, |v| {
            (v.crop, v.crop_shape, v.crop_off, v.scope_box) = (crop, None, false, None);
        })
    }

    /// Has a view show everything for now, or no more than its crop again.
    pub fn set_crop_off(&mut self, view: ElementId, off: bool) -> Result<()> {
        self.update_view(view, |v| v.crop_off = off)
    }

    /// Leaves out the edges of a crop, or shows them.
    pub fn hide_crop(&mut self, view: ElementId, hidden: bool) -> Result<()> {
        self.update_view(view, |v| v.crop_unseen = hidden)
    }

    /// Adds a view of part of another, at the next larger scale.
    pub fn create_callout(
        &mut self,
        of: ElementId,
        name: &str,
        corners: [Point2; 2],
    ) -> Result<ElementId> {
        let crop = ordered(corners);
        check_crop(crop)?;
        self.check_view_name(self.view(of)?.kind, name, None)?;
        let mut settings = self.view_settings(of)?.into_owned();
        settings.scale = larger(settings.scale);
        let view = View {
            name: Some(name.into()),
            crop: Some(crop),
            crop_shape: None,
            crop_off: false,
            callout_of: Some(self.whole_view(of)),
            part_of: None,
            color_by: None,
            color_scheme: None,
            template: None,
            settings,
            ..self.view(of)?.clone()
        };
        Ok(self.add(Record::View(view)))
    }

    /// Copies a view under another name, with what is written in it if `detailing`.
    pub fn duplicate_view(
        &mut self,
        view: ElementId,
        name: &str,
        detailing: bool,
    ) -> Result<ElementId> {
        self.check_view_name(self.view(view)?.kind, name, None)?;
        let mut copy = self.view(view)?.clone();
        copy.name = Some(name.into());
        copy.part_of = None;
        let copy = self.add(Record::View(copy));
        if detailing {
            self.copy_annotations(self.whole_view(view), copy);
        }
        Ok(copy)
    }

    /// Adds a view of part of another, which shares what is written in it and
    /// how it looks. It starts by showing as much.
    pub fn create_part(&mut self, of: ElementId, name: &str) -> Result<ElementId> {
        self.check_view_name(self.view(of)?.kind, name, None)?;
        let part = View {
            name: Some(name.into()),
            part_of: Some(self.whole_view(of)),
            callout_of: None,
            ..self.view(of)?.clone()
        };
        Ok(self.add(Record::View(part)))
    }

    /// Gives a part of a view its own copy of what is written in the whole, so
    /// that they can differ from then on.
    pub fn make_independent(&mut self, view: ElementId) -> Result<()> {
        let Some(whole) = self.view(view)?.part_of else {
            return Err(Error::InvalidValue(
                "that is a view in its own right".into(),
            ));
        };
        let own = View {
            part_of: None,
            ..self.view(view)?.clone()
        };
        self.write(view, Some(Record::View(own)));
        self.copy_annotations(whole, view);
        Ok(())
    }

    /// Plans of one kind cannot share a name.
    pub(crate) fn check_view_name(
        &self,
        kind: ViewKind,
        name: &str,
        own: Option<ElementId>,
    ) -> Result<()> {
        check_name(name)?;
        let alike = |other: ViewKind| {
            std::mem::discriminant(&other) == std::mem::discriminant(&kind)
                && other.scheme() == kind.scheme()
        };
        let mut views = self.views().into_iter();
        let taken = views
            .any(|(id, k)| Some(id) != own && alike(k) && self.name(id).is_ok_and(|n| n == name));
        if taken {
            return Err(Error::DuplicateName(name.into()));
        }
        Ok(())
    }

    pub fn create_filter(&mut self, filter: ViewFilter) -> Result<ElementId> {
        self.check_unique(&filter.name, None, |r| matches!(r, Record::Filter(_)))?;
        filter.check(self)?;
        Ok(self.add(Record::Filter(filter)))
    }

    pub fn set_filter(&mut self, id: ElementId, filter: ViewFilter) -> Result<()> {
        self.filter(id)?;
        self.check_unique(&filter.name, Some(id), |r| matches!(r, Record::Filter(_)))?;
        filter.check(self)?;
        self.write(id, Some(Record::Filter(filter)));
        Ok(())
    }
}

impl ViewFilter {
    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        check_name(&self.name)?;
        crate::schedule::check_rules(doc, &self.rules)
    }
}

/// Checks that each option chosen is one of its set, and a phase filter of the
/// project's own is there.
pub(crate) fn check_choices(
    doc: &Document,
    options: &BTreeMap<ElementId, ElementId>,
    phase_filter: PhaseFilter,
) -> Result<()> {
    for (set, option) in options {
        if doc.design_option(*option)?.set != *set {
            return Err(Error::InvalidValue(
                "an option can only be shown in place of the others of its set".into(),
            ));
        }
    }
    match phase_filter {
        PhaseFilter::Own(id) => doc.own_phase_filter(id).map(drop),
        _ => Ok(()),
    }
}
