//! How each view shows things: how much of them, how they are filled in, and
//! what is out of sight, for good or for a while.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use iced::widget::{column, container, pick_list, space, stack, text};
use iced::{Element, Fill, Theme};
use paramaxis_core::{
    BuildingModel, Category, CategoryKind, DetailLevel, Document, EdgeView, ElementId, Moment,
    Side, Upright, ViewSettings, VisualStyle,
};
use paramaxis_view::Scene;

use crate::app::{App, Command, Message, model_in};
use crate::dock::Panel;
use crate::plan::Plan;

/// What can be done about what a view leaves out for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Temporary {
    Hide,
    /// Leaves out everything but the selection.
    Isolate,
    HideCategory,
    IsolateCategory,
    Reset,
    /// Goes on leaving it out, and saves that.
    Apply,
}

impl fmt::Display for Temporary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Hide => "Hide selected (HH)",
            Self::Isolate => "Isolate selected (HI)",
            Self::HideCategory => "Hide category (HC)",
            Self::IsolateCategory => "Isolate category (IC)",
            Self::Reset => "Reset (HR)",
            Self::Apply => "Keep it hidden",
        })
    }
}

pub fn is_view(panel: Panel) -> bool {
    matches!(
        panel,
        Panel::View | Panel::Saved(_) | Panel::Plan(_) | Panel::Elevation(_)
    )
}

/// `None` for a plan, or anything else that is not an upright view.
pub fn side_of(panel: Panel) -> Option<Option<Side>> {
    match panel {
        Panel::View => Some(None),
        Panel::Saved(id) => Some(Some(Side::Model(id))),
        Panel::Elevation(source) => Some(source.side()),
        _ => None,
    }
}

/// A model and its scene as an upright view shows them, less some things that
/// are away. `None` if that is all of it, as it is.
pub fn as_shown(
    doc: &Document,
    model: &BuildingModel,
    scene: &Scene,
    upright: &Upright,
    away: BTreeSet<ElementId>,
) -> Option<(BuildingModel, Arc<Scene>)> {
    if matches!(upright.on, Some(Side::Section(id)) if doc.is_drafting_view(id)) {
        let nothing = BuildingModel::default();
        let scene = Arc::new(Scene::new(&nothing));
        return Some((nothing, scene));
    }
    let is_plain = !upright.hides() && !doc.paints(upright) && !upright.has_linework();
    if is_plain && away.is_empty() && !doc.has_parts() {
        return None;
    }
    let painted = doc.painted_solid(upright, model);
    let mut elements = away;
    elements.extend(&upright.elements);
    elements.extend(painted.gone);
    let edges = doc.view_edges(EdgeView::Upright(upright.on), model);
    let (model, gone) = model.hiding(doc, &upright.hidden, &elements);
    let mut scene = scene.updated(&model, &gone);
    if !painted.paints.is_empty() {
        scene = scene.painted(&painted.paints);
    }
    if !edges.is_empty() {
        scene = scene.relined(&edges);
    }
    Some((model, Arc::new(scene)))
}

/// The building at another moment than when it is finished, and its scene.
pub fn at_moment(
    doc: &Document,
    moment: Moment,
    finished: &BuildingModel,
    scene: &Scene,
) -> (BuildingModel, Arc<Scene>) {
    let model = BuildingModel::at(doc, Some(moment));
    let scene = scene_of(&model, finished, scene);
    (model, scene)
}

/// All that an upright view shows, whether or not it is open, less what it is
/// cut down to. `None` if that is all there is, as it is.
pub fn all_shown(
    doc: &Document,
    model: &BuildingModel,
    scene: &Arc<Scene>,
    upright: &Upright,
) -> Option<(BuildingModel, Arc<Scene>)> {
    let own = doc.moment_on(upright);
    let own = own.map(|m| at_moment(doc, m, model, scene));
    let (model, scene) = own.as_ref().map_or((model, scene), |(m, s)| (m, s));
    as_shown(doc, model, scene, upright, Default::default()).or(own)
}

/// With the same origin, so that cameras look at the same things in either.
fn scene_of(model: &BuildingModel, finished: &BuildingModel, scene: &Scene) -> Arc<Scene> {
    let ids = [model, finished].into_iter().flat_map(|m| {
        let ids = m.walls().keys().chain(m.slabs().keys());
        ids.chain(m.components().keys()).copied()
    });
    Arc::new(scene.updated(model, &ids.collect()))
}

impl App {
    /// `None` for a plan, or anything else that is not an upright view.
    pub fn side_of(&self, panel: Panel) -> Option<Option<Side>> {
        side_of(panel)
    }

    /// The view last worked in, or else a plan that is in sight.
    pub fn active_view(&self) -> Option<Panel> {
        let usable = |p: &Panel| is_view(*p) && self.dock.is_visible(*p);
        let last = self.last_view.filter(usable);
        last.or_else(|| self.active_plan().map(Panel::Plan))
    }

    fn away(&self, panel: Panel) -> BTreeSet<ElementId> {
        let found = self.temporary.iter().find(|(p, _)| *p == panel);
        found.map(|(_, ids)| ids.clone()).unwrap_or_default()
    }

    pub fn is_temporary(&self, panel: Panel) -> bool {
        self.temporary.iter().any(|(p, _)| *p == panel)
    }

    /// The model as an upright view shows it, unless it shows all of it.
    pub fn without(&self, panel: Panel) -> Option<(BuildingModel, Arc<Scene>)> {
        let upright = self.doc.upright(self.side_of(panel)?);
        let Some(moment) = self.doc.moment_on(&upright) else {
            let (model, scene) = (&self.model, &self.scene);
            return as_shown(&self.doc, model, scene, &upright, self.away(panel));
        };
        let (model, scene) = match (self.moments.get(&moment), self.moment_scenes.get(&moment)) {
            (Some(model), Some(scene)) => (model.clone(), scene.clone()),
            _ => at_moment(&self.doc, moment, &self.model, &self.scene),
        };
        let shown = as_shown(&self.doc, &model, &scene, &upright, self.away(panel));
        Some(shown.unwrap_or((model, scene)))
    }

    /// The model that an upright view shows, before it leaves anything out.
    pub fn model_on(&self, side: Option<Side>) -> &BuildingModel {
        let moment = self.doc.moment_on(&self.doc.upright(side));
        let model = moment.and_then(|m| self.moments.get(&m));
        model.unwrap_or(&self.model)
    }

    /// What an open schedule is of.
    pub fn model_listed(&self, id: paramaxis_core::ElementId) -> &BuildingModel {
        let moment = self.doc.moment_listed(id);
        let model = moment.and_then(|m| self.moments.get(&m));
        model.unwrap_or(&self.model)
    }

    /// The moments that the open elevations, sections and 3D views show.
    pub fn upright_moments(&self) -> BTreeSet<Moment> {
        let elevations = self
            .dock
            .open_elevations()
            .into_iter()
            .map(Panel::Elevation);
        let waiting = self.waiting.keys().copied();
        let views = waiting
            .chain([self.saved_view])
            .map(crate::views_3d::panel_of);
        let seen = self.dock.visible().into_iter();
        let sides = elevations.chain(views).chain(seen).filter_map(side_of);
        let uprights = sides.map(|side| self.doc.upright(side));
        uprights.filter_map(|u| self.doc.moment_on(&u)).collect()
    }

    /// Works out the building at those moments, where that is not known yet.
    pub fn keep_moments(&mut self) {
        for moment in self.upright_moments() {
            if self.moment_scenes.contains_key(&moment) {
                continue;
            }
            let scene = match self.moments.get(&moment) {
                Some(model) => scene_of(model, &self.model, &self.scene),
                None => {
                    let at = at_moment(&self.doc, moment.clone(), &self.model, &self.scene);
                    let (model, scene) = at;
                    self.moments.insert(moment.clone(), model);
                    scene
                }
            };
            self.moment_scenes.insert(moment, scene);
        }
    }

    fn selected_categories(&self) -> BTreeSet<Category> {
        let selected = self.view.selected.iter();
        selected
            .filter_map(|id| self.doc.category(*id).ok())
            .collect()
    }

    pub fn hide_for_now(&mut self, what: Temporary) {
        let Some(panel) = self.active_view() else {
            return;
        };
        let selected = (*self.view.selected).clone();
        let mut away = self.away(panel);
        match what {
            Temporary::Reset => away.clear(),
            Temporary::Apply => {
                self.keep_hidden(panel, away);
                return;
            }
            _ if selected.is_empty() => {
                self.notice = Some("Select something in the view first.".into());
                return;
            }
            Temporary::Hide => away.extend(self.doc.with_tags(selected)),
            Temporary::Isolate => away.extend(self.doc.all_but(&selected)),
            Temporary::HideCategory => {
                away.extend(self.doc.all_in(&self.selected_categories()));
            }
            Temporary::IsolateCategory => {
                let alike = self.doc.all_in(&self.selected_categories());
                away.extend(self.doc.all_but(&alike));
            }
        }
        self.set_away(panel, away);
        if matches!(what, Temporary::Hide | Temporary::HideCategory) {
            self.select(None);
        }
        self.notice = match what {
            Temporary::Reset => None,
            _ => Some("Hidden for now, in this view only. Type HR to bring it back.".into()),
        };
    }

    fn set_away(&mut self, panel: Panel, away: BTreeSet<ElementId>) {
        self.temporary.retain(|(p, _)| *p != panel);
        if let Panel::Plan(view) = panel
            && let Some(plan) = self.plans.get_mut(&view)
        {
            plan.temporary = away.clone();
            let model = model_in(&self.doc, &self.model, &self.moments, view);
            plan.refresh(&self.doc, model);
        }
        self.cast_shadows();
        if !away.is_empty() {
            self.temporary.push((panel, away));
        }
        if self.side_of(panel).is_some() {
            self.refresh_partial();
            if let Panel::Elevation(source) = panel
                && let Some(elevation) = self.elevations.get_mut(&source)
            {
                let model = self.partial.get(&source).map_or(&self.model, |(m, _)| m);
                elevation.refresh(&self.doc, model);
            }
        }
    }

    /// Goes on hiding in a view what was hidden in it for a while.
    fn keep_hidden(&mut self, panel: Panel, mut away: BTreeSet<ElementId>) {
        if away.is_empty() {
            return;
        }
        // Only what the view would show, as isolating hides the whole project.
        match panel {
            Panel::Plan(view) => {
                let model = model_in(&self.doc, &self.model, &self.moments, view);
                let whole = Plan::new(&self.doc, model, view);
                let shown = whole.map(|p| p.ids()).unwrap_or_default();
                away.retain(|id| shown.contains(id));
            }
            _ => away.retain(|id| {
                let kind = self.doc.category(*id).map(|c| c.kind());
                kind == Ok(CategoryKind::Model)
            }),
        }
        self.notice = None;
        self.hide(panel, away);
        if self.notice.is_none() {
            self.set_away(panel, BTreeSet::new());
        }
    }

    fn hide(&mut self, panel: Panel, ids: BTreeSet<ElementId>) {
        if let Panel::Plan(view) = panel {
            self.change("Hide in View", |t| t.set_hidden(view, &ids, true));
        } else if let Some(side) = self.side_of(panel) {
            let mut upright = self.doc.upright(side);
            upright.elements.extend(ids);
            self.change("Hide in View", |t| t.set_upright(upright));
        }
    }

    pub fn hide_selection(&mut self, hidden: bool) {
        let selected = (*self.view.selected).clone();
        let Some(panel) = self.active_view().filter(|_| !selected.is_empty()) else {
            return;
        };
        match panel {
            Panel::Plan(view) if !hidden => {
                self.change("Unhide in View", |t| t.set_hidden(view, &selected, false));
            }
            _ => self.hide(panel, selected),
        }
        self.select(None);
    }

    pub fn hide_categories(&mut self) {
        let more = self.selected_categories();
        let Some(panel) = self.active_view().filter(|_| !more.is_empty()) else {
            return;
        };
        if let Panel::Plan(view) = panel {
            if let Ok(mut settings) = self.doc.view_settings(view).map(|s| s.into_owned()) {
                settings.hidden.extend(more);
                self.change("Hide Category", |t| t.set_view_settings(view, settings));
            }
        } else if let Some(side) = self.side_of(panel) {
            let mut hidden = self.doc.hidden_on(side);
            hidden.extend(more);
            self.change("Hide Category", |t| t.set_hidden_on(side, hidden));
        }
        self.select(None);
    }

    /// Brings back everything hidden one by one in an upright view.
    pub fn show_again(&mut self) {
        let Some(side) = self.active_view().and_then(|p| self.side_of(p)) else {
            return;
        };
        let upright = self.doc.upright(side);
        let n = upright.elements.len();
        if n == 0 {
            self.notice = Some("Nothing is hidden by itself in this view.".into());
            return;
        }
        let shown = Upright {
            elements: BTreeSet::new(),
            ..upright
        };
        self.change("Unhide in View", |t| t.set_upright(shown));
        if self.notice.is_none() {
            self.notice = Some(format!("{n} shown again."));
        }
    }

    pub fn set_style(&mut self, panel: Panel, style: VisualStyle) {
        if let Panel::Plan(view) = panel {
            self.change_settings(view, |s| s.style = style);
        } else if let Some(side) = self.side_of(panel) {
            let upright = Upright {
                style: Some(style),
                ..self.doc.upright(side)
            };
            self.change("Visual Style", |t| t.set_upright(upright));
        }
    }

    pub fn set_detail(&mut self, view: ElementId, detail: Option<DetailLevel>) {
        self.change_settings(view, |s| s.detail = detail);
    }

    pub fn set_upright_detail(&mut self, panel: Panel, detail: DetailLevel) {
        if let Some(side) = self.side_of(panel) {
            let upright = Upright {
                detail: Some(detail).filter(|d| *d != DetailLevel::Fine),
                ..self.doc.upright(side)
            };
            self.change("Detail Level", |t| t.set_upright(upright));
        }
    }

    fn change_settings(&mut self, view: ElementId, edit: impl FnOnce(&mut ViewSettings)) {
        if let Ok(mut settings) = self.doc.view_settings(view).map(|s| s.into_owned()) {
            edit(&mut settings);
            self.change("View Settings", |t| t.set_view_settings(view, settings));
        }
    }
}

/// Something to pick from a list, by the name it has there.
#[derive(Debug, Clone, PartialEq)]
pub struct Named<T>(pub T, pub String);

impl<T> fmt::Display for Named<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

/// A list of how much a plan can show.
pub fn details<'a>(
    doc: &Document,
    view: ElementId,
    settings: &ViewSettings,
) -> Element<'a, Message> {
    let suits = doc.detail_scales().at(settings.scale).name().to_lowercase();
    let mut choices = vec![Named(None, format!("By scale: {suits}"))];
    choices.extend(DetailLevel::ALL.map(|d| Named(Some(d), d.name().into())));
    let current = choices.iter().find(|c| c.0 == settings.detail).cloned();
    pick_list(choices, current, move |c| Message::Detail(view, c.0))
        .text_size(11)
        .padding([1, 6])
        .into()
}

/// The same for elevations, sections and the 3D view, which have no scale.
pub fn upright_details<'a>(
    panel: Panel,
    current: DetailLevel,
    locked: bool,
) -> Element<'a, Message> {
    if locked {
        return text(current.name()).size(11).style(text::secondary).into();
    }
    let choices = DetailLevel::ALL.map(|d| Named(d, d.name().into()));
    let current = Named(current, current.name().into());
    pick_list(choices, Some(current), move |c| {
        Message::UprightDetail(panel, c.0)
    })
    .text_size(11)
    .padding([1, 6])
    .into()
}

/// A list of the ways to fill a view in, unless its template says which.
pub fn styles<'a>(panel: Panel, current: VisualStyle, locked: bool) -> Element<'a, Message> {
    if locked {
        return text(current.name()).size(11).style(text::secondary).into();
    }
    let choices = VisualStyle::ALL.map(|s| Named(s, s.name().into()));
    let current = Named(current, current.name().into());
    pick_list(choices, Some(current), move |c| {
        Message::InView(panel, Command::Style(c.0))
    })
    .text_size(11)
    .padding([1, 6])
    .into()
}

/// A list of ways to leave things out for a while.
pub fn temporary<'a>(panel: Panel, is_on: bool) -> Element<'a, Message> {
    use Temporary as T;
    let mut choices = vec![T::Hide, T::Isolate, T::HideCategory, T::IsolateCategory];
    if is_on {
        choices.extend([T::Reset, T::Apply]);
    }
    let pick = move |t| Message::InView(panel, Command::Temporary(t));
    pick_list(choices, None::<Temporary>, pick)
        .placeholder("Hide for now")
        .text_size(11)
        .padding([1, 6])
        .into()
}

/// A view with a border and a caption that say something is missing from it.
pub fn marked(view: Element<'_, Message>) -> Element<'_, Message> {
    let color = |theme: &Theme| theme.extended_palette().warning.base.color;
    let caption = container(text("Some things are hidden for now").size(11))
        .padding([2, 8])
        .style(move |theme: &Theme| {
            container::background(color(theme)).color(theme.extended_palette().warning.base.text)
        });
    let border = container(space())
        .width(Fill)
        .height(Fill)
        .style(move |theme: &Theme| {
            container::Style::default().border(iced::border::width(2).color(color(theme)))
        });
    stack![view, border, column![caption]].into()
}
