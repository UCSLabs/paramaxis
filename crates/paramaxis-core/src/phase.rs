//! When things are built and taken down, and what views make of that.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::{Instance, Record, Shape};
use crate::transaction::{Transaction, check_name};
use crate::{BuildingModel, Color, Document, ElementId, Error, Graphics, Result, Upright};

/// A stage of the work. Everything belongs to the one it is built in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Later ones are greater.
    pub(crate) order: u32,
}

/// How something stands in relation to a phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PhaseStatus {
    New,
    Existing,
    Demolished,
    /// Built and taken down in the same phase.
    Temporary,
}

impl PhaseStatus {
    pub const ALL: [Self; 4] = [Self::New, Self::Existing, Self::Demolished, Self::Temporary];

    pub fn name(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Existing => "Existing",
            Self::Demolished => "Demolished",
            Self::Temporary => "Temporary",
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// How things that a view overrides are drawn, unless the project says
    /// otherwise.
    pub fn usual_graphics(self) -> Graphics {
        let color = |r, g, b| Some(Color { r, g, b });
        match self {
            Self::New => Graphics::default(),
            Self::Existing => Graphics {
                color: None,
                halftone: true,
                ..Graphics::default()
            },
            Self::Demolished => Graphics {
                color: color(200, 45, 35),
                halftone: false,
                ..Graphics::default()
            },
            Self::Temporary => Graphics {
                color: color(25, 90, 210),
                halftone: false,
                ..Graphics::default()
            },
        }
    }
}

/// What a phase filter does with things of one status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown {
    /// As their category is drawn.
    Usual,
    /// As the project draws things of that status.
    Overridden,
    Hidden,
}

impl Shown {
    pub const ALL: [Self; 3] = [Self::Usual, Self::Overridden, Self::Hidden];

    pub fn name(self) -> &'static str {
        match self {
            Self::Usual => "By category",
            Self::Overridden => "Overridden",
            Self::Hidden => "Not displayed",
        }
    }
}

/// A phase filter of the project's own: what it does with new, existing,
/// demolished and temporary things, in that order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OwnPhaseFilter {
    pub name: String,
    pub shows: [Shown; 4],
}

impl OwnPhaseFilter {
    pub fn shows(&self, status: PhaseStatus) -> Shown {
        self.shows[status.index()]
    }
}

/// Which stages of a building's life a view shows, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PhaseFilter {
    #[default]
    ShowAll,
    ShowComplete,
    ShowDemolitionAndNew,
    ShowNew,
    ShowPrevious,
    ShowPreviousAndDemolition,
    ShowPreviousAndNew,
    /// One of the project's own.
    Own(ElementId),
}

impl PhaseFilter {
    pub const ALL: [Self; 7] = [
        Self::ShowAll,
        Self::ShowComplete,
        Self::ShowDemolitionAndNew,
        Self::ShowNew,
        Self::ShowPrevious,
        Self::ShowPreviousAndDemolition,
        Self::ShowPreviousAndNew,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ShowAll => "Show All",
            Self::ShowComplete => "Show Complete",
            Self::ShowDemolitionAndNew => "Show Demo + New",
            Self::ShowNew => "Show New",
            Self::ShowPrevious => "Show Previous Phase",
            Self::ShowPreviousAndDemolition => "Show Previous + Demo",
            Self::ShowPreviousAndNew => "Show Previous + New",
            Self::Own(_) => "Own",
        }
    }

    /// What one that every project has does with things of each status.
    pub fn built_in(self) -> Option<[Shown; 4]> {
        (!matches!(self, Self::Own(_))).then(|| PhaseStatus::ALL.map(|status| self.shown(status)))
    }

    fn shown(self, status: PhaseStatus) -> Shown {
        use Shown::{Hidden, Overridden, Usual};
        let [new, existing, demolished, temporary] = match self {
            Self::ShowAll => [Usual, Overridden, Overridden, Overridden],
            Self::ShowComplete => [Usual, Usual, Hidden, Hidden],
            Self::ShowDemolitionAndNew => [Usual, Hidden, Overridden, Overridden],
            Self::ShowNew => [Usual, Hidden, Hidden, Hidden],
            Self::ShowPrevious => [Hidden, Overridden, Hidden, Hidden],
            Self::ShowPreviousAndDemolition => [Hidden, Overridden, Overridden, Hidden],
            Self::ShowPreviousAndNew => [Usual, Overridden, Hidden, Hidden],
            Self::Own(_) => [Usual; 4],
        };
        match status {
            PhaseStatus::New => new,
            PhaseStatus::Existing => existing,
            PhaseStatus::Demolished => demolished,
            PhaseStatus::Temporary => temporary,
        }
    }
}

impl Document {
    /// A phase filter of the project's own.
    pub fn own_phase_filter(&self, id: ElementId) -> Result<&OwnPhaseFilter> {
        match self.record(id)? {
            Record::PhaseFilter(filter) => Ok(filter),
            _ => Err(wrong_kind(id, "phase filter")),
        }
    }

    /// Every phase filter, with its name: those of every project, then the
    /// project's own.
    pub fn phase_filters(&self) -> Vec<(PhaseFilter, String)> {
        let built_in = PhaseFilter::ALL
            .into_iter()
            .map(|f| (f, f.name().to_string()));
        let mut own: Vec<_> = self
            .others()
            .filter_map(|(id, r)| match r {
                Record::PhaseFilter(f) => Some((PhaseFilter::Own(id), f.name.clone())),
                _ => None,
            })
            .collect();
        own.sort_by_key(|(_, name)| name.to_lowercase());
        built_in.chain(own).collect()
    }

    pub fn phase_filter_name(&self, filter: PhaseFilter) -> &str {
        match filter {
            PhaseFilter::Own(id) => self.own_phase_filter(id).map_or("Show All", |f| &f.name),
            filter => filter.name(),
        }
    }

    /// What a phase filter does with things of each status.
    pub fn phase_shows(&self, filter: PhaseFilter) -> [Shown; 4] {
        match filter {
            PhaseFilter::Own(id) => self.own_phase_filter(id).map_or(
                PhaseFilter::ShowAll.built_in().expect("it is built in"),
                |f| f.shows,
            ),
            filter => filter.built_in().expect("it is built in"),
        }
    }

    /// How things of a status are drawn where a filter overrides them.
    pub fn status_graphics(&self, status: PhaseStatus) -> Graphics {
        let own = self.project().phase_graphics.get(&status).copied();
        own.unwrap_or(status.usual_graphics())
    }

    /// How something is drawn under a phase filter, or `None` if it is hidden.
    pub fn phase_graphics(&self, filter: PhaseFilter, status: PhaseStatus) -> Option<Graphics> {
        match self.phase_shows(filter)[status.index()] {
            Shown::Usual => Some(Graphics::default()),
            Shown::Overridden => Some(self.status_graphics(status)),
            Shown::Hidden => None,
        }
    }

    fn shows_demolition(&self, filter: PhaseFilter) -> bool {
        let shows = self.phase_shows(filter);
        let shown = |s: PhaseStatus| shows[s.index()] != Shown::Hidden;
        shown(PhaseStatus::Demolished) || shown(PhaseStatus::Temporary)
    }

    /// The options that a view or template is set to show, in place of the
    /// usual ones of their sets, as long as they are there.
    pub(crate) fn chosen_options(
        &self,
        chosen: &BTreeMap<ElementId, ElementId>,
    ) -> BTreeSet<ElementId> {
        let there = chosen
            .iter()
            .filter(|(set, option)| self.design_option(**option).is_ok_and(|o| o.set == **set));
        there.map(|(_, option)| *option).collect()
    }
}

impl Transaction<'_> {
    /// Adds a phase filter of the project's own.
    pub fn create_phase_filter(&mut self, name: &str, shows: [Shown; 4]) -> Result<ElementId> {
        let filter = OwnPhaseFilter {
            name: name.trim().into(),
            shows,
        };
        self.check_phase_filter(&filter, None)?;
        Ok(self.add(Record::PhaseFilter(filter)))
    }

    pub fn set_phase_filter(&mut self, id: ElementId, filter: OwnPhaseFilter) -> Result<()> {
        self.own_phase_filter(id)?;
        let filter = OwnPhaseFilter {
            name: filter.name.trim().into(),
            ..filter
        };
        self.check_phase_filter(&filter, Some(id))?;
        self.write(id, Some(Record::PhaseFilter(filter)));
        Ok(())
    }

    fn check_phase_filter(&self, filter: &OwnPhaseFilter, except: Option<ElementId>) -> Result<()> {
        check_name(&filter.name)?;
        if PhaseFilter::ALL
            .iter()
            .any(|f| f.name().eq_ignore_ascii_case(&filter.name))
        {
            return Err(Error::DuplicateName(filter.name.clone()));
        }
        self.check_unique(&filter.name, except, |r| {
            matches!(r, Record::PhaseFilter(_))
        })
    }

    /// How things of a status are drawn where a filter overrides them, or
    /// `None` for the usual way.
    pub fn set_status_graphics(
        &mut self,
        status: PhaseStatus,
        graphics: Option<Graphics>,
    ) -> Result<()> {
        if let Some(graphics) = &graphics {
            self.check_graphics(graphics)?;
        }
        let mut project = self.project();
        match graphics.filter(|g| *g != status.usual_graphics()) {
            Some(graphics) => project.phase_graphics.insert(status, graphics),
            None => project.phase_graphics.remove(&status),
        };
        self.set_project(project)
    }
}

/// A point in a building's life to work out its shape for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment {
    pub phase: ElementId,
    /// Include what is taken down during the phase.
    pub demolition: bool,
    /// Options that stand in for the usual ones of their sets.
    pub options: BTreeSet<ElementId>,
}

/// Which elements there are for a model to be made of.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Era {
    orders: BTreeMap<ElementId, u32>,
    /// The phase it is, by its order, if the project has any.
    at: Option<u32>,
    phase: Option<ElementId>,
    demolition: bool,
    /// Options that stand in for their sets.
    options: std::collections::BTreeSet<ElementId>,
    hides_masses: bool,
    closed: std::collections::BTreeSet<ElementId>,
}

impl Era {
    pub fn new(doc: &Document, moment: Option<&Moment>) -> Self {
        let phases = doc.others().filter_map(|(id, r)| match r {
            Record::Phase(phase) => Some((id, phase.order)),
            _ => None,
        });
        let orders: BTreeMap<_, _> = phases.collect();
        let last = orders.values().max().copied();
        let given = moment.and_then(|m| orders.get(&m.phase).copied());
        let at = given.or(last);
        let mut phase = orders.iter();
        Self {
            at,
            phase: phase.find(|(_, o)| Some(**o) == at).map(|(id, _)| *id),
            demolition: moment.is_some_and(|m| m.demolition),
            orders,
            options: {
                let mut standing = doc.standing_options();
                let chosen = moment.into_iter().flat_map(|m| &m.options);
                for option in chosen {
                    let set = doc.design_option(*option).map(|o| o.set).ok();
                    standing.retain(|o| doc.design_option(*o).map(|o| o.set).ok() != set);
                    standing.insert(*option);
                }
                standing
            },
            hides_masses: doc.working.hides_masses,
            closed: doc.closed.clone(),
        }
    }

    fn life(&self, doc: &Document, id: ElementId) -> Option<(u32, Option<u32>)> {
        let i = doc.instance(id).ok()?;
        let order = |id: Option<ElementId>| id.and_then(|id| self.orders.get(&id).copied());
        let (mut from, mut to) = (order(i.created)?, order(i.demolished));
        if let Some(host) = doc.support_of(id)
            && let Some((built, gone)) = self.life(doc, host)
        {
            // It cannot outlive what it depends on, nor come before it.
            from = from.max(built);
            to = [to, gone].into_iter().flatten().min();
        }
        Some((from, to))
    }

    /// How an element stands now. `None` if it is not there, or phases do
    /// not concern it.
    pub fn status(&self, doc: &Document, id: ElementId) -> Option<PhaseStatus> {
        let at = self.at?;
        let (from, to) = self.life(doc, id)?;
        match (from.cmp(&at), to == Some(at)) {
            (std::cmp::Ordering::Greater, _) => None,
            _ if to.is_some_and(|to| to < at) => None,
            (std::cmp::Ordering::Equal, true) => Some(PhaseStatus::Temporary),
            (std::cmp::Ordering::Equal, false) => Some(PhaseStatus::New),
            (std::cmp::Ordering::Less, true) => Some(PhaseStatus::Demolished),
            (std::cmp::Ordering::Less, false) => Some(PhaseStatus::Existing),
        }
    }

    /// Whether an element is part of the building at all.
    pub fn includes(&self, doc: &Document, id: ElementId) -> bool {
        let found = doc.instance(id);
        found.is_ok_and(|i| self.includes_instance(doc, id, i))
    }

    pub fn includes_instance(&self, doc: &Document, id: ElementId, i: &Instance) -> bool {
        if self.hides_masses && matches!(i.shape, Shape::Site(crate::site::Site::Mass(_))) {
            return false;
        }
        if !self.closed.is_empty() && i.workset.is_some_and(|w| self.closed.contains(&w)) {
            return false;
        }
        // Nearly everything is new and in the main model, which is soon seen.
        let alone = !matches!(i.shape, Shape::Opening(_) | Shape::Structural(_));
        let usual = i.option.is_none() && i.demolished.is_none() && i.created == self.phase;
        if alone && usual && self.phase.is_some() {
            return true;
        }
        if doc
            .option_of(id)
            .is_some_and(|option| !self.options.contains(&option))
        {
            return false;
        }
        if i.created.is_none() || self.at.is_none() {
            return true;
        }
        match self.status(doc, id) {
            // A room is of one phase only, as the walls round it may go.
            Some(PhaseStatus::Existing) => !matches!(i.shape, Shape::Room(_)),
            Some(PhaseStatus::New) => true,
            Some(PhaseStatus::Demolished | PhaseStatus::Temporary) => self.demolition,
            None => false,
        }
    }
}

/// Whether phases concern something.
pub(crate) fn is_phased(shape: &Shape) -> bool {
    match shape {
        Shape::Wall(_)
        | Shape::Component(_)
        | Shape::Opening(_)
        | Shape::Slab(_)
        | Shape::Shaft(_)
        | Shape::Stair(_)
        | Shape::Structural(_)
        | Shape::Run(_)
        | Shape::Railing(_)
        | Shape::Text(_)
        | Shape::Line(_)
        | Shape::Site(crate::site::Site::Terrain(_) | crate::site::Site::Mass(_)) => true,
        Shape::Room(room) => room.scheme.is_none(),
        _ => false,
    }
}

impl Document {
    /// Every phase, the earliest first.
    pub fn phases(&self) -> Vec<ElementId> {
        let phases = self.others().filter_map(|(id, r)| match r {
            Record::Phase(phase) => Some((phase.order, id)),
            _ => None,
        });
        let mut phases: Vec<_> = phases.collect();
        phases.sort();
        phases.into_iter().map(|(_, id)| id).collect()
    }

    pub fn phase(&self, id: ElementId) -> Result<&Phase> {
        match self.record(id)? {
            Record::Phase(phase) => Ok(phase),
            _ => Err(wrong_kind(id, "phase")),
        }
    }

    /// Adds the usual phases to a project with none, and puts everything in
    /// the last.
    pub(crate) fn add_missing_phases(&mut self) {
        let mut last = self.phases().last().copied();
        if last.is_none() {
            for (order, name) in ["Existing", "New Construction"].into_iter().enumerate() {
                last = Some(self.seed(Record::Phase(Phase {
                    name: name.into(),
                    description: String::new(),
                    order: order as u32,
                })));
            }
        }
        let unplaced = self.instances();
        let unplaced = unplaced.filter(|(_, i)| i.created.is_none() && is_phased(&i.shape));
        let unplaced: Vec<_> = unplaced.map(|(id, i)| (id, i.clone())).collect();
        for (id, instance) in unplaced {
            let record = Record::Instance(Instance {
                created: last,
                ..instance
            });
            self.put(id, std::sync::Arc::new(record));
        }
    }

    /// The phase that new elements are built in.
    pub fn working_phase(&self) -> Option<ElementId> {
        let set = self.working.phase.filter(|p| self.phase(*p).is_ok());
        set.or_else(|| self.phases().last().copied())
    }

    /// Chooses the phase for new elements, or the last if `None`. This is not
    /// part of the project, so it is neither saved nor undone.
    pub fn set_working_phase(&mut self, phase: Option<ElementId>) {
        self.working.phase = phase;
    }

    /// The phase that a view shows.
    pub fn phase_of(&self, view: ElementId) -> Option<ElementId> {
        let own = self.view(view).ok()?.phase;
        own.or_else(|| self.phases().last().copied())
    }

    /// The moment that a view shows, or `None` if it shows the building as it
    /// is when everything is done.
    pub fn moment_of(&self, view: ElementId) -> Option<Moment> {
        let settings = self.view_settings(view).ok()?;
        let options = self.chosen_options(&settings.options);
        self.moment_in(self.phase_of(view)?, settings.phase_filter, options)
    }

    /// The phase that an elevation, section or 3D view shows.
    pub fn phase_on(&self, upright: &Upright) -> Option<ElementId> {
        upright.phase.or_else(|| self.phases().last().copied())
    }

    /// The same as [`Self::moment_of`], for an elevation, section or 3D view.
    pub fn moment_on(&self, upright: &Upright) -> Option<Moment> {
        let options = self.chosen_options(&upright.options);
        self.moment_in(self.phase_on(upright)?, upright.filter_of_phases(), options)
    }

    /// When things stand as they do in such a view, if it draws any of them
    /// other than as usual for that.
    pub(crate) fn upright_era(&self, upright: &Upright) -> Option<Era> {
        // All that is there by then looks the same.
        if upright.filter_of_phases() == PhaseFilter::ShowComplete {
            return None;
        }
        self.era_in(self.phase_on(upright), upright.filter_of_phases())
    }

    /// When things stand as they do in a phase, or `None` if all there is is
    /// being built then, and so is drawn as usual.
    pub(crate) fn era_in(&self, phase: Option<ElementId>, filter: PhaseFilter) -> Option<Era> {
        let mut phased = self.instances().filter(|(_, i)| i.created.is_some());
        let usual = |i: &Instance| i.created == phase && i.demolished.is_none();
        let plain = self.phase_graphics(filter, PhaseStatus::New).is_some()
            && phased.all(|(_, i)| usual(i));
        let phase = phase.filter(|_| !plain)?;
        let moment = Moment {
            phase,
            demolition: true,
            options: BTreeSet::new(),
        };
        Some(Era::new(self, Some(&moment)))
    }

    pub(crate) fn moment_in(
        &self,
        phase: ElementId,
        filter: PhaseFilter,
        options: BTreeSet<ElementId>,
    ) -> Option<Moment> {
        let mut taken = self.instances();
        let demolition =
            self.shows_demolition(filter) && taken.any(|(_, i)| i.demolished == Some(phase));
        let is_last = self.phases().last() == Some(&phase);
        // Options that are those shown anyway change nothing.
        let mut options = options;
        options.retain(|o| !self.standing_options().contains(o));
        (demolition || !is_last || !options.is_empty()).then_some(Moment {
            phase,
            demolition,
            options,
        })
    }
}

impl Transaction<'_> {
    /// Adds a phase after another, or before them all.
    pub fn create_phase(&mut self, name: &str, after: Option<ElementId>) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Phase(_)))?;
        let mut phases = self.phases();
        let place = match after {
            Some(after) => {
                let found = phases.iter().position(|p| *p == after);
                found.ok_or_else(|| wrong_kind(after, "phase"))? + 1
            }
            None => 0,
        };
        let made = self.add(Record::Phase(Phase {
            name: name.into(),
            description: String::new(),
            order: 0,
        }));
        phases.insert(place, made);
        self.number_phases(&phases)?;
        Ok(made)
    }

    fn number_phases(&mut self, phases: &[ElementId]) -> Result<()> {
        for (order, id) in phases.iter().enumerate() {
            let phase = Phase {
                order: order as u32,
                ..self.phase(*id)?.clone()
            };
            if phase != *self.phase(*id)? {
                self.write(*id, Some(Record::Phase(phase)));
            }
        }
        Ok(())
    }

    pub fn set_phase_description(&mut self, id: ElementId, description: &str) -> Result<()> {
        let phase = Phase {
            description: description.into(),
            ..self.phase(id)?.clone()
        };
        self.write(id, Some(Record::Phase(phase)));
        Ok(())
    }

    /// Merges a phase into one next to it, which takes over all that was
    /// built or taken down in it.
    pub fn combine_phases(&mut self, phase: ElementId, into: ElementId) -> Result<()> {
        let mut phases = self.phases();
        let place = |id| {
            let found = phases.iter().position(|p| *p == id);
            found.ok_or_else(|| wrong_kind(id, "phase"))
        };
        if place(phase)?.abs_diff(place(into)?) != 1 {
            return Err(Error::InvalidValue(
                "only phases next to each other can be combined".into(),
            ));
        }
        let concerned: Vec<_> = self
            .instances()
            .filter(|(_, i)| i.created == Some(phase) || i.demolished == Some(phase))
            .map(|(id, _)| id)
            .collect();
        let moved = |at: Option<ElementId>| if at == Some(phase) { Some(into) } else { at };
        for id in concerned {
            self.update_instance(id, |i| {
                i.created = moved(i.created);
                i.demolished = moved(i.demolished);
            })?;
        }
        let views: Vec<_> = self.views().into_iter().map(|(id, _)| id).collect();
        for view in views {
            if self.view(view)?.phase == Some(phase) {
                self.set_view_phase(view, Some(into))?;
            }
        }
        for id in self.schedules() {
            let schedule = self.schedule(id)?;
            if schedule.phase == Some(phase) {
                let schedule = crate::Schedule {
                    phase: Some(into),
                    ..schedule.clone()
                };
                self.write(id, Some(Record::Schedule(schedule)));
            }
        }
        let uprights = self.others().filter_map(|(_, r)| match r {
            Record::Upright(u) if u.phase == Some(phase) => Some(u.on),
            _ => None,
        });
        for on in uprights.collect::<Vec<_>>() {
            self.update_upright(on, |u| u.phase = Some(into))?;
        }
        phases.retain(|p| *p != phase);
        self.write(phase, None);
        self.number_phases(&phases)
    }

    pub fn set_view_phase(&mut self, view: ElementId, phase: Option<ElementId>) -> Result<()> {
        phase.map_or(Ok(()), |p| self.phase(p).map(|_| ()))?;
        self.update_view(view, |v| v.phase = phase)
    }

    /// Sets when something is built and when it is taken down, if ever.
    pub fn set_phases(
        &mut self,
        id: ElementId,
        created: ElementId,
        demolished: Option<ElementId>,
    ) -> Result<()> {
        if self.instance(id)?.created.is_none() {
            return Err(Error::InvalidValue(format!(
                "phases do not concern element {id}"
            )));
        }
        let from = self.phase(created)?.order;
        if let Some(demolished) = demolished {
            if matches!(self.instance(id)?.shape, Shape::Room(_)) {
                return Err(Error::InvalidValue("rooms cannot be demolished".into()));
            }
            if self.phase(demolished)?.order < from {
                return Err(Error::InvalidValue(
                    "it would be demolished before it is built".into(),
                ));
            }
        }
        self.update_instance(id, |i| {
            (i.created, i.demolished) = (Some(created), demolished)
        })
    }
}

impl Phase {
    pub(crate) fn check(&self) -> Result<()> {
        check_name(&self.name)
    }
}

impl BuildingModel {
    /// The building as it is at some moment.
    pub fn at(doc: &Document, moment: Option<Moment>) -> Self {
        let mut model = Self::for_moment(moment);
        model.update(doc, None);
        model
    }
}
