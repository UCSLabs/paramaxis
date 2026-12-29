//! The document: storage, read-only queries, undo history and commit checks.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::formula::Formula;
use crate::geometry::MIN_SIZE;
use crate::model::{
    Design, Dimension, Family, FamilyType, GlobalParameter, Instance, Level, Opening, OpeningSize,
    Record, RefPlane, Room, Section, Separator, Shaft, Shape, Slab, Style, Tag, Values, ViewKind,
};
use crate::parameter::{Binding, UserParameter};
use crate::roof::roof_faces;
use crate::wall::Wall;
use crate::{
    Boundary, BuildingModel, BuiltIn, Category, DataType, ElementId, Error, FamilyKind, Graphics,
    Line2, ObjectStyle, Parameter, ParameterId, ParameterScope, ParameterSource, Result,
    ShaftShape, SlabShape, StairRules, TopConstraint, Transaction, Upright, Value, WallGeometry,
    WallStructure,
};

/// One record's state on either side of a transaction.
#[derive(Debug, Clone)]
pub(crate) struct Change {
    pub id: ElementId,
    pub before: Option<Arc<Record>>,
    pub after: Option<Arc<Record>>,
}

#[derive(Debug, Clone)]
pub(crate) struct Step {
    /// Never reused, so it identifies the state this step led to.
    pub id: u64,
    pub name: String,
    pub changes: Vec<Change>,
}

/// What deleting an element would also do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionImpact {
    /// Everything removed, including the element itself.
    pub deleted: Vec<ElementId>,
    /// Elements that survive but lose a reference, such as a wall whose top
    /// level goes and which becomes unconnected at the same height.
    pub changed: Vec<ElementId>,
}

/// Records to remove, and replacements for the survivors that referred to them.
type DeletionPlan = (BTreeSet<ElementId>, Vec<(ElementId, Record)>);

/// Whether where beams stop can depend on something: all but most elements.
fn alters_framing(record: &Record) -> bool {
    match record {
        Record::Instance(i) => matches!(i.shape, Shape::Structural(_) | Shape::Level(_)),
        _ => true,
    }
}

/// The family that a record is a type or a parameter of.
fn family_with(record: &Record) -> Option<ElementId> {
    match record {
        Record::Type(t) => Some(t.family),
        Record::Parameter(p) => match p.binding {
            Binding::Family(family) => Some(family),
            Binding::Categories(_) => None,
        },
        _ => None,
    }
}

/// A building model.
#[derive(Debug, Clone)]
pub struct Document {
    pub(crate) records: BTreeMap<ElementId, Arc<Record>>,
    /// Those that are not elements, such as types and views. What came with
    /// elements is not among them, as there can be thousands.
    pub(crate) others: BTreeSet<ElementId>,
    /// Each family with a type or parameter of its own, as there can be thousands.
    pub(crate) in_families: BTreeSet<(ElementId, ElementId)>,
    pub(crate) next_id: u64,
    pub(crate) undo: Vec<Step>,
    pub(crate) redo: Vec<Step>,
    /// Records changed since [`Self::take_changes`] was last called.
    pub(crate) changed: BTreeSet<ElementId>,
    pub(crate) next_step: u64,
    /// State of the document before the oldest step that can be undone.
    pub(crate) base_state: u64,
    pub(crate) wall_family: ElementId,
    pub(crate) wall_type: ElementId,
    pub(crate) level_type: ElementId,
    pub(crate) working: Working,
    pub(crate) sharing: Option<crate::Sharing>,
    /// Worksets that are left out of everything while working.
    pub(crate) closed: BTreeSet<ElementId>,
    /// What has been read from linked files, by where they are.
    pub(crate) linked: BTreeMap<String, Arc<crate::Linked>>,
    /// Columns and beams, worked out when they are first wanted.
    pub(crate) framing: std::sync::OnceLock<Arc<crate::framing::Framing>>,
}

/// Where new elements go. It is how the project is being worked on, rather
/// than part of it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Working {
    pub phase: Option<ElementId>,
    pub option: Option<ElementId>,
    pub workset: Option<ElementId>,
    /// Masses are only for working out a building's shape.
    pub hides_masses: bool,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// A document with the system families and default object styles, and no levels.
    pub fn new() -> Self {
        let mut doc = Self {
            framing: Default::default(),
            records: BTreeMap::new(),
            others: BTreeSet::new(),
            in_families: BTreeSet::new(),
            next_id: 1,
            undo: vec![],
            redo: vec![],
            changed: BTreeSet::new(),
            next_step: 1,
            base_state: 0,
            wall_family: ElementId(0),
            wall_type: ElementId(0),
            level_type: ElementId(0),
            working: Working::default(),
            sharing: None,
            closed: BTreeSet::new(),
            linked: BTreeMap::new(),
        };
        doc.add_missing_styles();
        let system = |name: &str, category| {
            Record::Family(Family {
                name: name.into(),
                category,
                kind: FamilyKind::System,
                design: None,
                solids: vec![],
                planes: vec![],
            })
        };
        let system_type = |family, name: &str, structure| {
            Record::Type(FamilyType {
                family,
                name: name.into(),
                structure,
                size: None,
                stair: None,
                curtain: None,
                structural: None,
                run: None,
                region: None,
                dimension: None,
                values: Values::new(),
            })
        };
        doc.wall_family = doc.seed(system("Basic Wall", Category::Walls));
        let structure = WallStructure::single(200.0).expect("a valid default wall");
        doc.wall_type = doc.seed(system_type(
            doc.wall_family,
            "Generic - 200mm",
            Some(structure),
        ));
        let level_family = doc.seed(system("Level", Category::Levels));
        doc.level_type = doc.seed(system_type(level_family, "Level", None));
        doc.add_missing_families();
        doc.add_missing_phases();
        doc
    }

    /// The element with a number, if there is one.
    pub fn element(&self, number: u64) -> Option<ElementId> {
        let id = ElementId(number);
        self.records.contains_key(&id).then_some(id)
    }

    /// The number that the next element will have.
    pub fn next_number(&self) -> u64 {
        self.next_id
    }

    /// Adds default graphics for any category or subcategory without them,
    /// as happens with files from before it existed.
    pub(crate) fn add_missing_styles(&mut self) {
        for &category in Category::ALL {
            let subcategories = category.built_in_subcategories().iter();
            let names = subcategories.map(|s| Some(s.to_string()));
            for subcategory in std::iter::once(None).chain(names) {
                if self.style(category, subcategory.as_deref()).is_none() {
                    let style = ObjectStyle::initial(category, subcategory.as_deref());
                    self.seed(Record::Style(Style {
                        category,
                        subcategory,
                        built_in: true,
                        style,
                    }));
                }
            }
        }
    }

    /// Adds the built-in families that older files lack.
    pub(crate) fn add_missing_families(&mut self) {
        if self.area_schemes().is_empty() {
            for name in ["Gross Building", "Rentable"] {
                self.seed(Record::AreaScheme(name.into()));
            }
        }
        for (category, name) in [
            (Category::Grids, "Grid"),
            (Category::Sections, "Section"),
            (Category::ReferencePlanes, "Reference Plane"),
            (Category::Rooms, "Room"),
            (Category::RoomSeparation, "Room Separator"),
            (Category::WallOpenings, "Rectangular Opening"),
            (Category::Shafts, "Shaft Opening"),
            (Category::Areas, "Area"),
            (Category::AreaBoundaries, "Area Boundary"),
            (Category::Dimensions, "Linear Dimension"),
            (Category::Tags, "Tag"),
            (Category::TextNotes, "Text"),
            (Category::SpotElevations, "Spot Elevation"),
            (Category::DetailLines, "Detail Line"),
            (Category::FilledRegions, "Hatched Region"),
            (Category::ImportedDrawings, "Imported Drawing"),
            (Category::Topography, "Ground"),
            (Category::GroundAreas, "Ground Area"),
            (Category::ContourLabels, "Contour Label"),
            (Category::Mass, "Mass"),
            (Category::Links, "Linked Project"),
            (Category::PointClouds, "Point Cloud"),
            (Category::PropertyLines, "Property Line"),
            (Category::PathsOfTravel, "Path of Travel"),
            (Category::Parts, "Part"),
            (Category::Lines, "Model Line"),
            (Category::ModelText, "Model Text"),
            (Category::ScopeBoxes, "Scope Box"),
        ] {
            if self.system_family(category).is_none() {
                let family = self.seed(Record::Family(Family {
                    name: name.into(),
                    category,
                    kind: FamilyKind::System,
                    design: None,
                    solids: vec![],
                    planes: vec![],
                }));
                self.seed(Record::Type(FamilyType {
                    family,
                    name: name.into(),
                    structure: None,
                    size: None,
                    stair: None,
                    curtain: None,
                    structural: None,
                    run: None,
                    region: None,
                    dimension: None,
                    values: Values::new(),
                }));
            }
        }
        for (category, family, name, rules) in [
            (
                Category::Stairs,
                "Stair",
                "Concrete Stair",
                Some(StairRules::stair()),
            ),
            (
                Category::Ramps,
                "Ramp",
                "Concrete Ramp",
                Some(StairRules::ramp()),
            ),
            (Category::Railings, "Railing", "Post and Rail", None),
        ] {
            if self.system_family(category).is_none() {
                let family = self.seed(Record::Family(Family {
                    name: family.into(),
                    category,
                    kind: FamilyKind::System,
                    design: None,
                    solids: vec![],
                    planes: vec![],
                }));
                self.seed(Record::Type(FamilyType {
                    family,
                    name: name.into(),
                    structure: None,
                    size: None,
                    stair: rules,
                    curtain: None,
                    structural: None,
                    run: None,
                    region: None,
                    dimension: None,
                    values: Values::new(),
                }));
            }
        }
        for (category, family, types) in crate::structure::usual_types() {
            if self.system_family(category).is_some() {
                continue;
            }
            let family = self.seed(Record::Family(Family {
                name: family.into(),
                category,
                kind: FamilyKind::System,
                design: None,
                solids: vec![],
                planes: vec![],
            }));
            for (name, structural) in types {
                self.seed(Record::Type(FamilyType {
                    family,
                    name: name.into(),
                    structure: None,
                    size: None,
                    stair: None,
                    curtain: None,
                    structural: Some(structural),
                    run: None,
                    region: None,
                    dimension: None,
                    values: Values::new(),
                }));
            }
        }
        for (category, family, types) in crate::services::usual_types() {
            if self.system_family(category).is_some() {
                continue;
            }
            let family = self.seed(Record::Family(Family {
                name: family.into(),
                category,
                kind: FamilyKind::System,
                design: None,
                solids: vec![],
                planes: vec![],
            }));
            for (name, run) in types {
                self.seed(Record::Type(FamilyType {
                    family,
                    name: (*name).into(),
                    structure: None,
                    size: None,
                    stair: None,
                    curtain: None,
                    structural: None,
                    run: Some(*run),
                    region: None,
                    dimension: None,
                    values: Values::new(),
                }));
            }
        }
        if self.systems().is_empty() {
            for system in crate::services::usual_systems() {
                self.seed(Record::System(system));
            }
        }
        if self.load_cases().is_empty() {
            let cases = crate::analysis::usual_cases();
            let cases = cases.map(|case| self.seed(Record::LoadCase(case)));
            for combination in crate::analysis::usual_combinations(cases) {
                self.seed(Record::Combination(combination));
            }
        }
        for (category, family, name, thickness) in [
            (Category::Floors, "Floor", "Generic - 200mm", 200.0),
            (Category::Roofs, "Basic Roof", "Generic - 250mm", 250.0),
            (
                Category::Ceilings,
                "Compound Ceiling",
                "Generic - 50mm",
                50.0,
            ),
            (Category::Soffits, "Roof Soffit", "Generic - 20mm", 20.0),
        ] {
            if self.system_family(category).is_some() {
                continue;
            }
            let family = self.seed(Record::Family(Family {
                name: family.into(),
                category,
                kind: FamilyKind::System,
                design: None,
                solids: vec![],
                planes: vec![],
            }));
            let structure = WallStructure::single(thickness).expect("a valid default slab");
            self.seed(Record::Type(FamilyType {
                family,
                name: name.into(),
                structure: Some(structure),
                size: None,
                stair: None,
                curtain: None,
                structural: None,
                run: None,
                region: None,
                dimension: None,
                values: Values::new(),
            }));
        }
    }

    /// The built-in family of a category, if it has one.
    pub fn system_family(&self, category: Category) -> Option<ElementId> {
        self.others().find_map(|(id, r)| match r {
            Record::Family(f) if f.kind == FamilyKind::System && f.category == category => Some(id),
            _ => None,
        })
    }

    pub(crate) fn seed(&mut self, record: Record) -> ElementId {
        let id = self.allocate();
        self.put(id, Arc::new(record));
        id
    }

    pub(crate) fn allocate(&mut self) -> ElementId {
        let id = ElementId(self.next_id);
        self.next_id += 1;
        id
    }

    // ---- Transactions and history ----

    /// Opens a transaction. Dropping it without committing rolls it back.
    pub fn begin(&mut self, name: &str) -> Transaction<'_> {
        Transaction::new(self, name)
    }

    /// Runs `edit` as one transaction: committed if it succeeds, rolled back if not.
    pub fn transact<T>(
        &mut self,
        name: &str,
        edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        let mut transaction = self.begin(name);
        let value = edit(&mut transaction)?;
        transaction.commit()?;
        Ok(value)
    }

    /// Names of the transactions that can be undone, most recent first.
    pub fn undo_names(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().rev().map(|s| s.name.as_str())
    }

    /// Names of the transactions that can be redone, next first.
    pub fn redo_names(&self) -> impl Iterator<Item = &str> {
        self.redo.iter().rev().map(|s| s.name.as_str())
    }

    /// Undoes up to `count` transactions, as when picking the nth history entry.
    /// Returns how many were undone.
    pub fn undo(&mut self, count: usize) -> usize {
        let count = count.min(self.undo.len());
        for step in self
            .undo
            .split_off(self.undo.len() - count)
            .into_iter()
            .rev()
        {
            for change in &step.changes {
                self.changed.insert(change.id);
                self.restore(change.id, change.before.clone());
            }
            self.redo.push(step);
        }
        count
    }

    /// Redoes up to `count` transactions. Returns how many were redone.
    pub fn redo(&mut self, count: usize) -> usize {
        let count = count.min(self.redo.len());
        for step in self
            .redo
            .split_off(self.redo.len() - count)
            .into_iter()
            .rev()
        {
            for change in &step.changes {
                self.changed.insert(change.id);
                self.restore(change.id, change.after.clone());
            }
            self.undo.push(step);
        }
        count
    }

    /// Identifies the current contents. Undoing or redoing back to a state gives
    /// the same number again, which tells whether there is anything to save.
    pub fn state(&self) -> u64 {
        self.undo.last().map_or(self.base_state, |step| step.id)
    }

    /// Forgets all undo and redo steps, as after creating or opening a model.
    pub fn clear_history(&mut self) {
        self.base_state = self.state();
        self.undo.clear();
        self.redo.clear();
    }

    /// What has been created, changed or deleted since this was last called,
    /// whether by editing, undoing or redoing.
    pub fn take_changes(&mut self) -> BTreeSet<ElementId> {
        std::mem::take(&mut self.changed)
    }

    /// Puts back what [`take_changes`](Self::take_changes) gave, for something
    /// else to follow as well.
    pub fn give_changes(&mut self, changes: BTreeSet<ElementId>) {
        self.changed.extend(changes);
    }

    pub(crate) fn restore(&mut self, id: ElementId, record: Option<Arc<Record>>) {
        match record {
            Some(record) => self.put(id, record),
            None => {
                let old = self.records.remove(&id);
                if let Some(family) = old.as_deref().and_then(family_with) {
                    self.in_families.remove(&(family, id));
                }
                if old.is_some_and(|r| alters_framing(&r)) {
                    self.framing.take();
                }
                self.others.remove(&id);
            }
        }
    }

    /// Every record is written here, to keep count of what is not an element.
    pub(crate) fn put(&mut self, id: ElementId, record: Arc<Record>) {
        match *record {
            Record::Instance(_) | Record::Received(_) => self.others.remove(&id),
            _ => self.others.insert(id),
        };
        let is_framing = alters_framing(&record);
        let family = family_with(&record);
        let old = self.records.insert(id, record);
        if let Some(before) = old.as_deref().and_then(family_with) {
            self.in_families.remove(&(before, id));
        }
        if let Some(family) = family {
            self.in_families.insert((family, id));
        }
        if is_framing || old.is_some_and(|r| alters_framing(&r)) {
            self.framing.take();
        }
    }

    /// Every record but the elements, of which there are far fewer.
    pub(crate) fn others(&self) -> impl Iterator<Item = (ElementId, &Record)> {
        let others = self.others.iter();
        others.filter_map(|id| Some((*id, &**self.records.get(id)?)))
    }

    /// The types and parameters of a family, in order of their numbers.
    pub(crate) fn in_family(
        &self,
        family: ElementId,
    ) -> impl Iterator<Item = (ElementId, &Record)> {
        let all = (family, ElementId(0))..=(family, ElementId(u64::MAX));
        let own = self.in_families.range(all);
        own.filter_map(|(_, id)| Some((*id, &**self.records.get(id)?)))
    }

    /// Becomes another version of the same project, with what differs counted
    /// as changed. How it is being worked on stays the same.
    pub fn replace_with(&mut self, other: Self) {
        let ids = self.records.keys().chain(other.records.keys());
        let differs = |id: &&ElementId| self.records.get(id) != other.records.get(id);
        let mut changed: BTreeSet<_> = ids.filter(differs).copied().collect();
        changed.append(&mut self.changed);
        let (working, linked) = (self.working, std::mem::take(&mut self.linked));
        let closed = std::mem::take(&mut self.closed);
        *self = other;
        self.closed = closed;
        (self.changed, self.working, self.linked) = (changed, working, linked);
    }

    /// Every category that something in the project is in.
    pub fn categories_used(&self) -> BTreeSet<Category> {
        let types: BTreeSet<_> = self.instances().map(|(_, i)| i.type_id).collect();
        let categories = types.into_iter().filter_map(|t| self.category(t).ok());
        categories.collect()
    }

    /// Whether both documents hold the same elements, ignoring undo history.
    pub fn same_contents(&self, other: &Self) -> bool {
        self.records == other.records
    }

    // ---- Typed record access ----

    pub(crate) fn record(&self, id: ElementId) -> Result<&Record> {
        self.records
            .get(&id)
            .map(|r| &**r)
            .ok_or(Error::NotFound(id))
    }

    pub(crate) fn family_record(&self, id: ElementId) -> Result<&Family> {
        match self.record(id)? {
            Record::Family(family) => Ok(family),
            _ => Err(wrong_kind(id, "family")),
        }
    }

    pub(crate) fn type_record(&self, id: ElementId) -> Result<&FamilyType> {
        match self.record(id)? {
            Record::Type(t) => Ok(t),
            _ => Err(wrong_kind(id, "type")),
        }
    }

    pub(crate) fn instance(&self, id: ElementId) -> Result<&Instance> {
        match self.record(id)? {
            Record::Instance(instance) => Ok(instance),
            _ => Err(wrong_kind(id, "instance")),
        }
    }

    pub(crate) fn level(&self, id: ElementId) -> Result<&Level> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Level(level),
                ..
            }) => Ok(level),
            _ => Err(wrong_kind(id, "level")),
        }
    }

    pub(crate) fn wall(&self, id: ElementId) -> Result<&Wall> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Wall(wall),
                ..
            }) => Ok(wall),
            _ => Err(wrong_kind(id, "wall")),
        }
    }

    pub(crate) fn opening(&self, id: ElementId) -> Result<&Opening> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Opening(opening),
                ..
            }) => Ok(opening),
            _ => Err(wrong_kind(id, "door or window")),
        }
    }

    /// The wall that a door or window is set into.
    pub fn host_of(&self, opening: ElementId) -> Result<ElementId> {
        Ok(self.opening(opening)?.host)
    }

    pub(crate) fn openings(&self) -> impl Iterator<Item = (ElementId, &Opening)> {
        self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Opening(opening) => Some((id, opening)),
            _ => None,
        })
    }

    /// Points that mark where an element is in plan: the ends of a wall, or
    /// the middle of a door or window.
    pub fn plan_extent(&self, id: ElementId) -> Vec<crate::Point2> {
        if let Ok(Shape::Dimension(Dimension { at, .. }) | Shape::Tag(Tag { at, .. })) =
            self.instance(id).map(|i| &i.shape)
        {
            return vec![*at];
        }
        if let Ok(Shape::Note(n)) = self.instance(id).map(|i| &i.shape) {
            return vec![n.note.at];
        }
        if let Ok(Shape::Drafting(d)) = self.instance(id).map(|i| &i.shape) {
            // Those on upright views are nowhere in plan.
            return d.view.map_or(vec![], |_| d.kind.points());
        }
        if let Ok(component) = self.component(id) {
            return vec![component.position];
        }
        if let Ok(run) = self.run(id) {
            return vec![run.from, run.to];
        }
        if let Ok(structural) = self.structural(id) {
            return match structural.host() {
                Some(host) => self.plan_extent(host),
                None => structural.points(),
            };
        }
        if let Ok(site) = self.site(id) {
            return site.points().to_vec();
        }
        if let Ok(points) = self.model_line_points(id) {
            return points.into_iter().map(|(p, _)| p).collect();
        }
        if let Some(shape) = self.model_text_shape(id) {
            return shape.strokes.iter().flatten().map(|(p, _)| *p).collect();
        }
        if let Ok(import) = self.placed_drawing(id) {
            return import.extent();
        }
        if let Ok(opening) = self.opening(id) {
            let host = self.wall_geometry(opening.host);
            let middle = host.map(|g| g.centerline.at(opening.along));
            return middle.into_iter().collect();
        }
        if let Ok(parts) = self.grid_parts(id) {
            return parts.into_iter().flat_map(Line2::points).collect();
        }
        if let Ok(
            Shape::Section(Section { line, .. })
            | Shape::Separator(Separator { line, .. })
            | Shape::Plane(RefPlane { line, .. }),
        ) = self.instance(id).map(|i| &i.shape)
        {
            return line.points();
        }
        if let Ok(room) = self.room(id) {
            return vec![room.position];
        }
        if let Ok(stair) = self.stair(id) {
            return stair.runs.iter().flat_map(|r| [r.start, r.end]).collect();
        }
        if let Ok(railing) = self.railing(id) {
            return railing.path.clone();
        }
        if let Ok(shaft) = self.shaft(id) {
            return shaft.loops.iter().flatten().copied().collect();
        }
        if let Ok(slab) = self.slab(id) {
            return slab.loops.iter().flatten().copied().collect();
        }
        let wall = self.wall_geometry(id).map(|g| g.centerline);
        wall.map_or(vec![], Line2::points)
    }

    /// Size of a door or window type.
    pub(crate) fn opening_size(&self, type_id: ElementId) -> Result<OpeningSize> {
        let size = self.type_record(type_id)?.size;
        size.ok_or_else(|| wrong_kind(type_id, "door or window type"))
    }

    /// Size of a door, window or plain opening.
    pub(crate) fn size_of(&self, id: ElementId) -> Result<OpeningSize> {
        match self.opening(id)?.size {
            Some(size) => Ok(size),
            None => self.opening_size(self.type_of(id)?),
        }
    }

    fn is_glazed(&self, family: ElementId) -> bool {
        self.design_of(family).is_some_and(Design::is_glazed)
    }

    /// What a door or window family looks like. `None` for anything else.
    pub fn design_of(&self, family: ElementId) -> Option<Design> {
        let family = self.family_record(family).ok()?;
        family.design.or_else(|| Design::usual(family.category))
    }

    /// Whether a parameter is of types or of each instance.
    pub fn scope_of(&self, parameter: crate::ParameterId) -> Result<crate::ParameterScope> {
        match parameter {
            crate::ParameterId::BuiltIn(b) => Ok(b.scope()),
            crate::ParameterId::User(p) => Ok(self.user_parameter(p)?.def.scope),
        }
    }

    pub(crate) fn user_parameter(&self, id: ElementId) -> Result<&UserParameter> {
        match self.record(id)? {
            Record::Parameter(p) => Ok(p),
            _ => Err(wrong_kind(id, "parameter")),
        }
    }

    pub(crate) fn global_record(&self, id: ElementId) -> Result<&GlobalParameter> {
        match self.record(id)? {
            Record::Global(g) => Ok(g),
            _ => Err(wrong_kind(id, "global parameter")),
        }
    }

    // ponytail: these listings scan every record; add per-kind indexes if large models need them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (ElementId, &Record)> {
        self.records.iter().map(|(id, r)| (*id, &**r))
    }

    pub(crate) fn instances(&self) -> impl Iterator<Item = (ElementId, &Instance)> {
        self.iter().filter_map(|(id, r)| match r {
            Record::Instance(instance) => Some((id, instance)),
            _ => None,
        })
    }

    pub(crate) fn user_parameters(&self) -> impl Iterator<Item = (ElementId, &UserParameter)> {
        self.others().filter_map(|(id, r)| match r {
            Record::Parameter(p) => Some((id, p)),
            _ => None,
        })
    }

    // ---- Category > family > type > instance ----

    /// The built-in wall family.
    pub fn wall_family(&self) -> ElementId {
        self.wall_family
    }

    /// The wall type every document starts with. It may since have been deleted.
    pub fn default_wall_type(&self) -> ElementId {
        self.wall_type
    }

    /// Family, type, level, material or parameter name.
    pub fn name(&self, id: ElementId) -> Result<&str> {
        match self.record(id)? {
            Record::Family(f) => Ok(&f.name),
            Record::Type(t) => Ok(&t.name),
            Record::Material(material) => Ok(&material.name),
            Record::Pattern(pattern) => Ok(&pattern.name),
            Record::LinePattern(pattern) => Ok(&pattern.name),
            Record::PhaseFilter(filter) => Ok(&filter.name),
            Record::Parameter(p) => Ok(&p.def.name),
            Record::Global(g) => Ok(&g.name),
            Record::Schedule(s) => Ok(&s.name),
            Record::AreaScheme(name) => Ok(name),
            Record::ColorScheme(scheme) => Ok(&scheme.name),
            Record::Template(template) => Ok(&template.name),
            Record::Filter(filter) => Ok(&filter.name),
            Record::Sheet(sheet) => Ok(&sheet.number),
            Record::View(view) => match &view.name {
                Some(name) => Ok(name),
                None => self.name(view.kind.level()),
            },
            Record::Style(Style {
                subcategory: Some(name),
                ..
            }) => Ok(name),
            Record::Instance(Instance {
                shape: Shape::Room(room),
                ..
            }) => Ok(&room.name),
            Record::Instance(i) => i
                .shape
                .name()
                .ok_or_else(|| wrong_kind(id, "named element")),
            Record::Phase(phase) => Ok(&phase.name),
            Record::OptionSet(set) => Ok(&set.name),
            Record::DesignOption(option) => Ok(&option.name),
            Record::GroupKind(name) => Ok(name),
            Record::Group(group) => self.name(group.kind),
            Record::Assembly(assembly) => Ok(&assembly.name),
            Record::System(system) => Ok(&system.name),
            Record::Workset(workset) => Ok(&workset.name),
            Record::LoadCase(case) => Ok(&case.name),
            Record::Combination(combination) => Ok(&combination.name),
            Record::Upright(Upright {
                name: Some(name), ..
            }) => Ok(name),
            Record::Circuit(_) | Record::Load(_) | Record::Monitor(_) | Record::Upright(_) => {
                Err(wrong_kind(id, "named element"))
            }
            Record::Style(_) | Record::Project(_) | Record::Received(_) => {
                Err(wrong_kind(id, "named element"))
            }
        }
    }

    /// Category of a family, type or instance.
    pub fn category(&self, id: ElementId) -> Result<Category> {
        Ok(self.family_record(self.family_of(id)?)?.category)
    }

    pub fn family_kind(&self, family: ElementId) -> Result<FamilyKind> {
        Ok(self.family_record(family)?.kind)
    }

    /// Family that a type or instance belongs to. A family returns itself.
    pub fn family_of(&self, id: ElementId) -> Result<ElementId> {
        match self.record(id)? {
            Record::Family(_) => Ok(id),
            Record::Type(t) => Ok(t.family),
            Record::Instance(i) => Ok(self.type_record(i.type_id)?.family),
            _ => Err(wrong_kind(id, "family, type or instance")),
        }
    }

    pub fn type_of(&self, instance: ElementId) -> Result<ElementId> {
        Ok(self.instance(instance)?.type_id)
    }

    pub fn families(&self) -> Vec<ElementId> {
        self.others()
            .filter(|(_, r)| matches!(r, Record::Family(_)))
            .map(|(id, _)| id)
            .collect()
    }

    pub fn materials(&self) -> Vec<ElementId> {
        let all = self.others();
        all.filter(|(_, r)| matches!(r, Record::Material(_)))
            .map(|(id, _)| id)
            .collect()
    }

    pub fn types_of(&self, family: ElementId) -> Vec<ElementId> {
        self.in_family(family)
            .filter(|(_, r)| matches!(r, Record::Type(_)))
            .map(|(id, _)| id)
            .collect()
    }

    /// Types of every family in a category.
    pub fn types_in(&self, category: Category) -> Vec<ElementId> {
        self.others()
            .filter(|(id, r)| matches!(r, Record::Type(_)) && self.category(*id) == Ok(category))
            .map(|(id, _)| id)
            .collect()
    }

    pub fn instances_of(&self, type_id: ElementId) -> Vec<ElementId> {
        self.instances()
            .filter(|(_, i)| i.type_id == type_id)
            .map(|(id, _)| id)
            .collect()
    }

    /// Layers of a wall type.
    pub fn wall_structure(&self, wall_type: ElementId) -> Result<&WallStructure> {
        let structure = self.structure(wall_type)?;
        if self.type_record(wall_type)?.family != self.wall_family {
            return Err(wrong_kind(wall_type, "wall type"));
        }
        Ok(structure)
    }

    /// Layers of a wall, floor, roof or ceiling type. For all but walls the
    /// exterior is the top.
    pub fn structure(&self, type_id: ElementId) -> Result<&WallStructure> {
        let structure = self.type_record(type_id)?.structure.as_ref();
        structure.ok_or_else(|| wrong_kind(type_id, "type with layers"))
    }

    pub(crate) fn section(&self, id: ElementId) -> Result<&Section> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Section(section),
                ..
            }) => Ok(section),
            _ => Err(wrong_kind(id, "section")),
        }
    }

    /// Where a section cuts, and how far it sees. It looks to the left of the line.
    pub fn section_cut(&self, id: ElementId) -> Result<(Line2, f64)> {
        let section = self.section(id)?;
        Ok(match section.of {
            Some(crate::Side::Section(of)) => {
                let of = self.cutting(of)?;
                (of.line, of.depth)
            }
            _ => (section.line, section.depth),
        })
    }

    /// Every section, in order of creation.
    pub fn sections(&self) -> Vec<ElementId> {
        let sections = self
            .instances()
            .filter(|(_, i)| matches!(i.shape, Shape::Section(_)));
        sections.map(|(id, _)| id).collect()
    }

    /// Every grid line, in order of creation.
    /// One that turns is there once for each of its parts.
    pub fn grids(&self) -> Vec<(ElementId, Line2)> {
        let parts = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Grid(grid) => Some(grid.parts().map(move |line| (id, line))),
            _ => None,
        });
        parts.flatten().collect()
    }

    /// The grids that are a single straight line.
    pub fn straight_grids(&self) -> Vec<(ElementId, Line2)> {
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Grid(grid) => Some((id, grid.straight()?)),
            _ => None,
        });
        all.collect()
    }

    /// The lines and arcs that a grid is made of, from its start to its end.
    pub fn grid_parts(&self, id: ElementId) -> Result<Vec<Line2>> {
        match &self.instance(id)?.shape {
            Shape::Grid(grid) => Ok(grid.parts().collect()),
            _ => Err(wrong_kind(id, "grid")),
        }
    }

    /// Every upright reference plane, with the part of it that is shown in plan.
    pub fn reference_planes(&self) -> Vec<(ElementId, Line2)> {
        self.instances()
            .filter_map(|(id, i)| match &i.shape {
                Shape::Plane(plane) if plane.heights.is_none() => Some((id, plane.line)),
                _ => None,
            })
            .collect()
    }

    /// Every reference plane that is level or slopes, with the line in plan
    /// that it does so along and the heights of the ends of that.
    pub fn sloping_planes(&self) -> Vec<(ElementId, Line2, [f64; 2])> {
        self.instances()
            .filter_map(|(id, i)| match &i.shape {
                Shape::Plane(plane) => Some((id, plane.line, plane.heights?)),
                _ => None,
            })
            .collect()
    }

    /// How high a reference plane is, if it is level.
    pub fn plane_height(&self, id: ElementId) -> Option<f64> {
        match &self.instance(id).ok()?.shape {
            Shape::Plane(plane) => plane.height(),
            _ => None,
        }
    }

    pub(crate) fn room(&self, id: ElementId) -> Result<&Room> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Room(room),
                ..
            }) => Ok(room),
            _ => Err(wrong_kind(id, "room")),
        }
    }

    /// Every room separator on a level, or every boundary of areas in a scheme.
    pub fn separators(
        &self,
        level: ElementId,
        scheme: Option<ElementId>,
    ) -> Vec<(ElementId, Line2)> {
        self.instances()
            .filter_map(|(id, i)| match &i.shape {
                Shape::Separator(s) if s.level == level && s.scheme == scheme => Some((id, s.line)),
                _ => None,
            })
            .collect()
    }

    /// Ways of dividing a building into areas.
    /// What an area scheme is for, if that has been said.
    pub fn scheme_about(&self, scheme: ElementId) -> String {
        let about = self.project().schemes_about.remove(&scheme);
        about.unwrap_or_default()
    }

    pub fn area_schemes(&self) -> Vec<ElementId> {
        let schemes = self.others();
        let schemes = schemes.filter(|(_, r)| matches!(r, Record::AreaScheme(_)));
        schemes.map(|(id, _)| id).collect()
    }

    pub(crate) fn area_scheme(&self, id: ElementId) -> Result<()> {
        match self.record(id)? {
            Record::AreaScheme(_) => Ok(()),
            _ => Err(wrong_kind(id, "area scheme")),
        }
    }

    /// The parameter that a view colours rooms or areas by.
    pub fn view_color(&self, view: ElementId) -> Option<ParameterId> {
        match self.record(view) {
            Ok(Record::View(view)) => view.color_by,
            _ => None,
        }
    }

    /// Rooms or areas of a view by what they are coloured for: each value, in
    /// the order it first came up, with everything that has it.
    pub fn color_groups(
        &self,
        view: ElementId,
        model: &BuildingModel,
    ) -> Vec<(Option<Value>, Vec<ElementId>)> {
        let Ok(kind) = self.view_kind(view) else {
            return vec![];
        };
        let shown = |r: &&crate::RoomShape| r.level == kind.level() && r.scheme == kind.scheme();
        self.color_groups_of(view, model.rooms().values().filter(shown), model)
    }

    /// The same for the rooms that it is known to show.
    pub fn color_groups_of<'a>(
        &self,
        view: ElementId,
        rooms: impl Iterator<Item = &'a crate::RoomShape>,
        model: &BuildingModel,
    ) -> Vec<(Option<Value>, Vec<ElementId>)> {
        let Some(parameter) = self.view_color(view) else {
            return vec![];
        };
        let mut groups: Vec<(Option<Value>, Vec<ElementId>)> = vec![];
        for room in rooms {
            let column = crate::Column::Parameter(parameter);
            let value = self.schedule_value(&[room.id], column, false, model);
            let alike = |v: &Option<Value>| {
                // What reads the same is not told apart.
                let says = |v: &Option<Value>| v.as_ref().map(|v| self.in_words(v));
                *v == value || says(v).unwrap_or_default() == says(&value).unwrap_or_default()
            };
            match groups.iter_mut().find(|(v, _)| alike(v)) {
                Some((_, ids)) => ids.push(room.id),
                None => groups.push((value, vec![room.id])),
            }
        }
        groups
    }

    pub(crate) fn slab(&self, id: ElementId) -> Result<&Slab> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Slab(slab),
                ..
            }) => Ok(slab),
            _ => Err(wrong_kind(id, "floor, roof or ceiling")),
        }
    }

    /// The level a floor, roof or ceiling is on.
    pub fn slab_level(&self, id: ElementId) -> Result<ElementId> {
        if let Ok(shaft) = self.shaft(id) {
            return match shaft.through {
                Some(through) => Ok(self.slab(through.host)?.level),
                None => Ok(shaft.level),
            };
        }
        Ok(self.slab(id)?.level)
    }

    /// How far a floor, roof or ceiling is above its level.
    pub fn slab_offset(&self, id: ElementId) -> Result<f64> {
        Ok(self.slab(id)?.offset)
    }

    /// A floor, roof or ceiling as built.
    pub fn slab_shape(&self, id: ElementId) -> Result<SlabShape> {
        let shafts: Vec<_> = self.shafts().collect();
        let mut shape = self.trimmed_slab(id)?;
        shape.cut(&shafts);
        Ok(shape)
    }

    /// The roof that a roof stops at.
    pub fn joined_to(&self, roof: ElementId) -> Result<Option<ElementId>> {
        Ok(self.slab(roof)?.joined)
    }

    /// Without any openings, but only as far as the roof that it stops at.
    pub(crate) fn trimmed_slab(&self, id: ElementId) -> Result<SlabShape> {
        let mut shape = self.uncut_slab(id)?;
        if let Some(main) = shape.joined {
            shape.stop_at(&self.uncut_slab(main)?);
        }
        Ok(shape)
    }

    pub(crate) fn shaft(&self, id: ElementId) -> Result<&Shaft> {
        match self.record(id)? {
            Record::Instance(Instance {
                shape: Shape::Shaft(shaft),
                ..
            }) => Ok(shaft),
            _ => Err(wrong_kind(id, "shaft")),
        }
    }

    pub fn shaft_shape(&self, id: ElementId) -> Result<ShaftShape> {
        let shaft = self.shaft(id)?;
        let [bottom, top] = match shaft.through {
            Some(through) => {
                let host = self.uncut_slab(through.host)?;
                [host.bottom, host.top]
            }
            None => {
                let bottom = self.elevation(id)?;
                [bottom, bottom + self.top_of(id)?.1]
            }
        };
        Ok(ShaftShape {
            id,
            loops: crate::slab::flatten(&shaft.loops, &shaft.bulges),
            bottom,
            top,
            through: shaft.through,
        })
    }

    /// What an opening goes through, if it is only one thing.
    pub fn opening_through(&self, id: ElementId) -> Option<crate::Through> {
        self.shaft(id).ok()?.through
    }

    /// The small roof of the dormer that an opening is the inside of and follows.
    pub fn dormer_of(&self, opening: ElementId) -> Option<ElementId> {
        self.shaft(opening).ok()?.dormer
    }

    /// The openings that are in some floors, ceilings or roofs and no others.
    pub(crate) fn openings_in(&self, hosts: &BTreeSet<ElementId>) -> BTreeSet<ElementId> {
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Shaft(shaft) => Some((id, shaft.through?.host)),
            _ => None,
        });
        all.filter(|(_, host)| hosts.contains(host))
            .map(|(id, _)| id)
            .collect()
    }

    /// Says why an opening cannot go where it is meant to.
    pub(crate) fn check_through(
        &self,
        through: crate::Through,
        loops: &[crate::Loop],
        bulges: &[Vec<f64>],
    ) -> Result<()> {
        let host = self.uncut_slab(through.host)?;
        let loops = crate::slab::flatten(loops, bulges);
        let problem = if !host.meets(&loops) {
            "the opening misses what it is meant to go through"
        } else if through.is_square && !host.faces.is_empty() && host.squared(&loops).is_none() {
            "an opening cut square to a slope has to be all within one slope, \
             underneath as well as on top"
        } else {
            return Ok(());
        };
        Err(Error::InvalidValue(problem.into()))
    }

    pub(crate) fn shafts(&self) -> impl Iterator<Item = ShaftShape> {
        let shafts = self
            .instances()
            .filter(|(_, i)| matches!(i.shape, Shape::Shaft(_)));
        let shafts = shafts.filter_map(|(id, _)| self.shaft_shape(id).ok());
        let stairs = self
            .instances()
            .filter(|(_, i)| matches!(i.shape, Shape::Stair(_)));
        shafts.chain(stairs.filter_map(|(id, _)| self.stair_well(id)))
    }

    /// Every plan, from the lowest level up.
    pub fn views(&self) -> Vec<(ElementId, ViewKind)> {
        let views = self.others().filter_map(|(id, r)| match r {
            Record::View(view) => Some((id, view.kind)),
            _ => None,
        });
        let mut views: Vec<_> = views.collect();
        let height = |kind: ViewKind| self.elevation(kind.level()).unwrap_or_default();
        views.sort_by(|a, b| height(a.1).total_cmp(&height(b.1)));
        views
    }

    pub fn view_kind(&self, view: ElementId) -> Result<ViewKind> {
        match self.record(view)? {
            Record::View(view) => Ok(view.kind),
            _ => Err(wrong_kind(view, "view")),
        }
    }

    /// The first view of a kind.
    pub fn view_of(&self, kind: ViewKind) -> Option<ElementId> {
        let mut views = self.views().into_iter();
        views
            .find(|(id, k)| *k == kind && self.whole_view(*id) == *id)
            .map(|(id, _)| id)
    }

    /// A floor, ceiling or roof before any shafts are taken out.
    pub(crate) fn uncut_slab(&self, id: ElementId) -> Result<SlabShape> {
        let slab = self.slab(id)?;
        let category = self.category(id)?;
        let type_id = self.type_of(id)?;
        let thickness = self.structure(type_id)?.width();
        let layers = self.made_of(type_id);
        let coats = crate::material::coats(&layers);
        let at = self.elevation(id)?;
        if let Some(profile) = &slab.profile {
            let loops = crate::slab::flatten(&slab.loops, &slab.bulges);
            let mut faces = profile.faces(&loops)?;
            let corners = || faces.iter().flat_map(|f| &f.corners);
            let lowest = corners().map(|(_, z)| *z).fold(0.0, f64::min);
            if lowest < 0.0 {
                // Everything relies on no part being below the bottom.
                for face in &mut faces {
                    face.base -= lowest;
                    face.corners.iter_mut().for_each(|(_, z)| *z -= lowest);
                }
            }
            let flattest = faces.iter().map(|f| f.pitch).fold(f64::MAX, f64::min);
            let corners = faces.iter().flat_map(|f| &f.corners);
            let highest = corners.map(|(_, z)| *z).fold(0.0, f64::max);
            // Measured straight up, as everywhere. Curves would be far too
            // thick at the crown if it were right for where they are steepest.
            let thickness = thickness / flattest.atan().cos();
            // It is the top of a floor that its height is given for.
            let at = match category {
                Category::Floors => at - thickness + lowest,
                _ => at + lowest,
            };
            return Ok(SlabShape {
                id,
                category,
                loops,
                bottom: at,
                top: at + highest + thickness,
                faces,
                thickness,
                coats,
                layers,
                joined: slab.joined,
            });
        }
        if !slab.slopes.is_empty() {
            let faces = roof_faces(&slab.loops, &slab.slopes)?;
            let steepest = faces.iter().map(|f| f.pitch).fold(0.0, f64::max);
            let corners = faces.iter().flat_map(|f| &f.corners);
            let ridge = corners.map(|(_, z)| *z).fold(0.0, f64::max);
            // The same everywhere, so that the top meets at hips and ridges.
            let thickness = thickness / steepest.atan().cos();
            let mut shape = SlabShape {
                id,
                category,
                loops: crate::slab::flatten(&slab.loops, &slab.bulges),
                bottom: at,
                top: at + ridge + thickness,
                faces,
                thickness,
                coats,
                layers,
                joined: slab.joined,
            };
            if slab.rafters == crate::RafterCut::Square {
                shape.cut_square();
            }
            return Ok(shape);
        }
        let (bottom, top) = if category == Category::Floors {
            (at - thickness, at)
        } else {
            (at, at + thickness)
        };
        Ok(SlabShape {
            id,
            category,
            loops: crate::slab::flatten(&slab.loops, &slab.bulges),
            bottom,
            top,
            faces: vec![],
            thickness,
            coats,
            layers,
            joined: slab.joined,
        })
    }

    /// The outline and slopes of a floor, roof or ceiling.
    pub fn slab_boundary(&self, id: ElementId) -> Result<Boundary> {
        if let Ok(shaft) = self.shaft(id) {
            return Ok(Boundary {
                loops: shaft.loops.clone(),
                bulges: shaft.bulges.clone(),
                slopes: vec![],
                profile: None,
            });
        }
        let slab = self.slab(id)?;
        Ok(Boundary {
            loops: slab.loops.clone(),
            slopes: slab.slopes.clone(),
            bulges: slab.bulges.clone(),
            profile: slab.profile.clone(),
        })
    }

    /// How the start and the end of a wall join others.
    pub fn wall_joins(&self, wall: ElementId) -> Result<[crate::WallJoin; 2]> {
        Ok(self.wall(wall)?.joins)
    }

    /// Whether it was chosen which of two walls runs through the other.
    pub fn is_crossing_chosen(&self, [a, b]: [ElementId; 2]) -> bool {
        let runs = |one, other| self.wall(one).is_ok_and(|w| w.through.contains(&other));
        runs(a, b) || runs(b, a)
    }

    /// The roof that a wall's top follows.
    pub fn attached_to(&self, wall: ElementId) -> Result<Option<ElementId>> {
        Ok(self.wall(wall)?.attached)
    }

    /// Floors, ceilings and roofs that a wall is over, under or through, the
    /// lowest first.
    pub fn slabs_in_line(&self, wall: ElementId) -> Vec<ElementId> {
        let Ok(line) = self.wall_geometry(wall).map(|g| g.centerline) else {
            return vec![];
        };
        let points = [0.02, 0.25, 0.5, 0.75, 0.98].map(|part| line.at(line.length() * part));
        let all = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Slab(slab) => {
                let loops = crate::slab::flatten(&slab.loops, &slab.bulges);
                let meets = points.iter().any(|p| {
                    let around = loops.iter().filter(|l| crate::slab::contains(l, *p));
                    around.count() % 2 == 1
                });
                meets.then(|| Some((id, self.elevation(id).ok()?)))?
            }
            _ => None,
        });
        let mut all: Vec<_> = all.collect();
        all.sort_by(|a, b| a.1.total_cmp(&b.1));
        all.into_iter().map(|(id, _)| id).collect()
    }

    /// The roof or floor that a wall's foot follows.
    pub fn stands_on(&self, wall: ElementId) -> Result<Option<ElementId>> {
        Ok(self.wall(wall)?.standing)
    }

    /// Default graphics of a category, or of one of its subcategories.
    pub fn object_style(
        &self,
        category: Category,
        subcategory: Option<&str>,
    ) -> Option<&ObjectStyle> {
        self.style(category, subcategory).map(|(_, s)| &s.style)
    }

    /// An object style by its id: its category, its subcategory if it is of
    /// one, and what it says.
    pub fn object_style_of(&self, id: ElementId) -> Option<(Category, Option<&str>, &ObjectStyle)> {
        match self.record(id).ok()? {
            Record::Style(s) => Some((s.category, s.subcategory.as_deref(), &s.style)),
            _ => None,
        }
    }

    /// The id of the object style of a category or a subcategory of it.
    pub fn object_style_id(
        &self,
        category: Category,
        subcategory: Option<&str>,
    ) -> Option<ElementId> {
        self.style(category, subcategory).map(|(id, _)| id)
    }

    pub(crate) fn style(
        &self,
        category: Category,
        subcategory: Option<&str>,
    ) -> Option<(ElementId, &Style)> {
        self.others().find_map(|(id, r)| match r {
            Record::Style(s)
                if s.category == category && s.subcategory.as_deref() == subcategory =>
            {
                Some((id, s))
            }
            _ => None,
        })
    }

    /// Subcategories that the whole project draws other than as usual, by
    /// their object styles.
    pub fn restyled_parts(&self) -> BTreeMap<ElementId, (Category, Graphics)> {
        let styles = self.others().filter_map(|(id, r)| match r {
            // Line styles are drawn as lines say, not as parts of things.
            Record::Style(s)
                if s.subcategory.is_some() && !s.is_of_lines() && !s.style.graphics.is_usual() =>
            {
                Some((id, (s.category, s.style.graphics)))
            }
            _ => None,
        });
        styles.collect()
    }

    /// The object style of a subcategory, and its name.
    pub fn subcategory_styles(&self, category: Category) -> Vec<(ElementId, &str)> {
        let all = self.others().filter_map(|(id, r)| match r {
            // Line styles have a page of their own.
            Record::Style(s) if s.category == category && !s.is_of_lines() => {
                Some((id, s.subcategory.as_deref()?))
            }
            _ => None,
        });
        let mut all: Vec<_> = all.collect();
        all.sort_by_key(|(_, name)| name.to_lowercase());
        all
    }

    /// Whether a subcategory is one that every project has.
    pub fn is_built_in_style(&self, id: ElementId) -> bool {
        matches!(self.record(id), Ok(Record::Style(s)) if s.built_in)
    }

    /// Categories that the whole project draws other than as usual.
    pub fn restyled(&self) -> BTreeMap<Category, Graphics> {
        let styles = self.others().filter_map(|(_, r)| match r {
            Record::Style(s) if s.subcategory.is_none() && !s.style.graphics.is_usual() => {
                Some((s.category, s.style.graphics))
            }
            _ => None,
        });
        styles.collect()
    }

    pub fn subcategories(&self, category: Category) -> Vec<&str> {
        self.others()
            .filter_map(|(_, r)| match r {
                Record::Style(s) if s.category == category => s.subcategory.as_deref(),
                _ => None,
            })
            .collect()
    }

    // ---- Levels and geometry ----

    /// Every level, lowest first.
    pub fn levels(&self) -> Vec<ElementId> {
        let mut levels: Vec<_> = self
            .instances()
            .filter_map(|(id, i)| match &i.shape {
                Shape::Level(level) => Some((level.elevation, id)),
                _ => None,
            })
            .collect();
        levels.sort_by(|a, b| a.0.total_cmp(&b.0));
        levels.into_iter().map(|(_, id)| id).collect()
    }

    /// Elevation of a level, or of the base of a wall or component.
    pub fn elevation(&self, instance: ElementId) -> Result<f64> {
        match &self.instance(instance)?.shape {
            Shape::Level(level) => Ok(level.elevation),
            Shape::Import(i) => Ok(self.level(i.level)?.elevation),
            Shape::Run(r) => Ok(self.level(r.level)?.elevation + r.ends[0]),
            Shape::Site(s) => Ok(self.level(s.level())?.elevation + s.offset()),
            Shape::Structural(s) => match (s.host(), s.level()) {
                (Some(host), _) => self.elevation(host),
                (None, Some(level)) => Ok(self.level(level)?.elevation + s.offset()),
                (None, None) => Err(wrong_kind(instance, "element with a height")),
            },
            Shape::Wall(w) => Ok(self.level(w.base_level)?.elevation + w.base_offset),
            Shape::Component(c) => Ok(self.level(c.level)?.elevation + c.offset),
            Shape::Opening(o) => Ok(self.level(o.level)?.elevation + o.sill),
            Shape::Slab(s) => Ok(self.level(s.level)?.elevation + s.offset),
            Shape::Shaft(s) => match s.through {
                Some(through) => self.elevation(through.host),
                None => Ok(self.level(s.level)?.elevation + s.base_offset),
            },
            Shape::Stair(s) => Ok(self.level(s.level)?.elevation + s.base_offset),
            Shape::Railing(s) => Ok(self.level(s.level)?.elevation + s.offset),
            Shape::Room(room) => Ok(self.level(room.level)?.elevation + room.base_offset),
            Shape::Line(line) if let crate::Surface::Flat(z) = self.surface(&line.plane)? => Ok(z),
            Shape::Text(text) => Ok(self.surface(&text.plane)?.locate(text.at).1),
            Shape::Grid(_)
            | Shape::Line(_)
            | Shape::Section(_)
            | Shape::Separator(_)
            | Shape::Dimension(_)
            | Shape::Tag(_)
            | Shape::Drafting(_)
            | Shape::Plane(_)
            | Shape::Scope(_)
            | Shape::Part(_)
            | Shape::Note(_) => Err(wrong_kind(instance, "element with a height")),
        }
    }

    /// The level that an element stands on.
    pub(crate) fn base_level(&self, id: ElementId) -> Option<ElementId> {
        match &self.instance(id).ok()?.shape {
            Shape::Wall(w) => Some(w.base_level),
            Shape::Component(c) => Some(c.level),
            Shape::Opening(o) => Some(o.level),
            Shape::Slab(s) => Some(s.level),
            Shape::Shaft(_) => self.slab_level(id).ok(),
            Shape::Stair(s) => Some(s.level),
            Shape::Railing(r) => Some(r.level),
            Shape::Room(r) => Some(r.level),
            Shape::Separator(s) => Some(s.level),
            Shape::Import(i) => Some(i.level),
            Shape::Run(r) => Some(r.level),
            Shape::Site(s) => Some(s.level()),
            Shape::Line(_) | Shape::Text(_) => match self.plane_under(id) {
                Some(crate::WorkPlane::Level(level)) => Some(*level),
                _ => None,
            },
            Shape::Structural(s) => match s.host() {
                Some(host) => self.base_level(host),
                None => s.level(),
            },
            _ => None,
        }
    }

    pub(crate) fn wall_height(&self, wall: &Wall) -> Result<f64> {
        self.height_to(wall.base_level, wall.base_offset, wall.top)
    }

    pub(crate) fn height_to(
        &self,
        level: ElementId,
        offset: f64,
        top: TopConstraint,
    ) -> Result<f64> {
        let base = self.level(level)?.elevation + offset;
        match top {
            TopConstraint::Unconnected { height } => Ok(height),
            TopConstraint::Level { level, offset } => {
                Ok(self.level(level)?.elevation + offset - base)
            }
        }
    }

    /// How high up a room goes, if nothing is over it.
    pub(crate) fn room_top(&self, room: &Room) -> Result<f64> {
        let level = room.upper.unwrap_or(room.level);
        Ok(self.level(level)?.elevation + room.limit_offset)
    }

    /// What the top of a wall or shaft follows, and how far up it is.
    pub(crate) fn top_of(&self, id: ElementId) -> Result<(TopConstraint, f64)> {
        let (level, offset, top) = match &self.instance(id)?.shape {
            Shape::Shaft(s) => (s.level, s.base_offset, s.top),
            Shape::Stair(s) => (s.level, s.base_offset, s.top),
            Shape::Structural(crate::structure::Structural::Post(p)) => {
                (p.level, p.base_offset, p.top)
            }
            _ => {
                let wall = self.wall(id)?;
                (wall.base_level, wall.base_offset, wall.top)
            }
        };
        Ok((top, self.height_to(level, offset, top)?))
    }

    /// Where a wall is, worked out from its type, levels and location line.
    pub fn wall_geometry(&self, wall: ElementId) -> Result<WallGeometry> {
        let data = self.wall(wall)?;
        let structure = self.wall_structure(self.type_of(wall)?)?;
        let base = self.elevation(wall)?;
        let top = base + self.wall_height(data)?;
        Ok(WallGeometry::resolve(data, structure, base, top))
    }

    /// What the top of a wall or shaft follows.
    pub fn wall_top(&self, wall: ElementId) -> Result<TopConstraint> {
        Ok(self.top_of(wall)?.0)
    }

    // ---- Parameters ----

    /// Every parameter on a type or instance, built-in ones first.
    pub fn parameters(&self, target: ElementId) -> Result<Vec<Parameter>> {
        self.common_parameters(&BTreeSet::from([target]), None)
    }

    fn parameter_ids(&self, target: ElementId) -> Result<Vec<ParameterId>> {
        let built_in = self.built_ins_on(target)?.iter();
        let mut ids: Vec<_> = built_in.map(|&b| ParameterId::BuiltIn(b)).collect();
        for (id, p) in self.user_parameters() {
            if self.applies_to(p, target)? {
                ids.push(ParameterId::User(id));
            }
        }
        Ok(ids)
    }

    /// One parameter of a type or instance.
    pub fn parameter(
        &self,
        target: ElementId,
        parameter: impl Into<ParameterId>,
    ) -> Result<Parameter> {
        self.parameter_with(target, parameter.into(), &Derived::new(self, None, false))
    }

    /// Parameters that all the targets have, in the order of the first one's.
    ///
    /// A value is `None` where they differ, and one that is read-only on any
    /// of them is read-only here. `model` saves working out shapes again if
    /// the caller has one that is up to date.
    pub fn common_parameters(
        &self,
        targets: &BTreeSet<ElementId>,
        model: Option<&BuildingModel>,
    ) -> Result<Vec<Parameter>> {
        let Some(first) = targets.first() else {
            return Ok(vec![]);
        };
        let derived = Derived::new(self, model, targets.len() > 4);
        let mut common = vec![];
        for id in self.parameter_ids(*first)? {
            common.push(self.parameter_with(*first, id, &derived)?);
        }
        for &target in targets.iter().skip(1) {
            let mut kept = Vec::with_capacity(common.len());
            for mut shared in common {
                let own = match self.parameter_with(target, shared.id, &derived) {
                    Ok(own) => own,
                    Err(Error::NotApplicable { .. }) => continue,
                    Err(error) => return Err(error),
                };
                if own.value != shared.value {
                    shared.value = None;
                }
                shared.read_only |= own.read_only;
                kept.push(shared);
            }
            common = kept;
        }
        Ok(common)
    }

    fn parameter_with(
        &self,
        target: ElementId,
        id: ParameterId,
        derived: &Derived<'_>,
    ) -> Result<Parameter> {
        match id {
            ParameterId::BuiltIn(b) => {
                if !self.built_ins_on(target)?.contains(&b) {
                    return Err(not_applicable(b.name()));
                }
                Ok(Parameter {
                    id,
                    name: b.name().into(),
                    data_type: b.data_type(),
                    group: b.group(),
                    scope: b.scope(),
                    source: ParameterSource::BuiltIn,
                    value: Some(self.built_in_value(target, b, derived)?),
                    read_only: self.is_read_only(target, b)?,
                })
            }
            ParameterId::User(user) => {
                let p = self.user_parameter(user)?;
                if !self.applies_to(p, target)? {
                    return Err(not_applicable(&p.def.name));
                }
                Ok(Parameter {
                    id,
                    name: p.def.name.clone(),
                    data_type: p.def.data_type,
                    group: p.def.group,
                    scope: p.def.scope,
                    source: p.source(),
                    value: self.user_value(target, user, &RefCell::default())?,
                    read_only: p.formula.is_some(),
                })
            }
        }
    }

    /// In the order that they are listed.
    pub fn global_parameters(&self) -> Vec<ElementId> {
        let globals = self.others().filter_map(|(id, r)| match r {
            Record::Global(g) => Some((g.group, g.order, id)),
            _ => None,
        });
        let mut globals: Vec<_> = globals.collect();
        globals.sort_unstable();
        globals.into_iter().map(|(_, _, id)| id).collect()
    }

    pub fn schedule(&self, id: ElementId) -> Result<&crate::Schedule> {
        let schedule = self.record(id)?.as_schedule();
        schedule.ok_or_else(|| wrong_kind(id, "schedule"))
    }

    /// A parameter's value alone, which is quicker than [`Self::parameter`].
    pub(crate) fn value_with(
        &self,
        target: ElementId,
        parameter: ParameterId,
        derived: &Derived<'_>,
    ) -> Result<Option<Value>> {
        match parameter {
            ParameterId::BuiltIn(b) => self.built_in_value(target, b, derived).map(Some),
            ParameterId::User(id) => {
                if !self.applies_to(self.user_parameter(id)?, target)? {
                    return Ok(None);
                }
                self.user_value(target, id, &RefCell::default())
            }
        }
    }

    /// Current value of a global parameter, computed if it has a formula.
    pub fn global_value(&self, global: ElementId) -> Result<Value> {
        self.cached_global_value(global, &RefCell::default())
    }

    /// Formula text of a family or global parameter.
    pub fn formula(&self, parameter: ElementId) -> Result<Option<&str>> {
        Ok(self.formula_of(parameter)?.map(|f| f.text.as_str()))
    }

    pub(crate) fn formula_of(&self, parameter: ElementId) -> Result<Option<&Formula>> {
        match self.record(parameter)? {
            Record::Parameter(p) => Ok(p.formula.as_ref()),
            Record::Global(g) => Ok(g.formula.as_ref()),
            _ => Err(wrong_kind(parameter, "parameter")),
        }
    }

    fn cached_global_value(
        &self,
        id: ElementId,
        cache: &RefCell<BTreeMap<ElementId, Value>>,
    ) -> Result<Value> {
        let global = self.global_record(id)?;
        if let Some(length) = global.reports.and_then(|r| self.reported_length(&r)) {
            return Ok(Value::Length(length));
        }
        let Some(formula) = &global.formula else {
            return Ok(global.value.clone());
        };
        if let Some(value) = cache.borrow().get(&id) {
            return Ok(value.clone());
        }
        let value =
            formula.evaluate(global.data_type, &|id| self.cached_global_value(id, cache))?;
        cache.borrow_mut().insert(id, value.clone());
        Ok(value)
    }

    /// Value of a user parameter seen from `target`. Instances can see their
    /// type's parameters, which is what lets instance formulas refer to them.
    pub(crate) fn user_value(
        &self,
        target: ElementId,
        id: ElementId,
        cache: &RefCell<BTreeMap<ElementId, Value>>,
    ) -> Result<Option<Value>> {
        let p = self.user_parameter(id)?;
        if let Some(formula) = &p.formula {
            if let Some(value) = cache.borrow().get(&id) {
                return Ok(Some(value.clone()));
            }
            let value = formula.evaluate(p.def.data_type, &|id| {
                self.user_value(target, id, cache)?
                    .ok_or_else(|| Error::Formula("a referenced parameter has no value".into()))
            })?;
            cache.borrow_mut().insert(id, value.clone());
            return Ok(Some(value));
        }
        let values = match (self.record(target)?, p.def.scope) {
            (Record::Type(t), ParameterScope::Type) => &t.values,
            (Record::Instance(i), ParameterScope::Instance) => &i.values,
            (Record::Instance(i), ParameterScope::Type) => &self.type_record(i.type_id)?.values,
            _ => return Err(not_applicable(&p.def.name)),
        };
        Ok(values
            .get(&ParameterId::User(id))
            .or(p.default.as_ref())
            .cloned())
    }

    pub(crate) fn applies_to(&self, p: &UserParameter, target: ElementId) -> Result<bool> {
        let scope = match self.record(target)? {
            Record::Type(_) => ParameterScope::Type,
            Record::Instance(_) => ParameterScope::Instance,
            _ => return Err(wrong_kind(target, "type or instance")),
        };
        Ok(p.def.scope == scope
            && match &p.binding {
                Binding::Categories(categories) => categories.contains(&self.category(target)?),
                Binding::Family(family) => *family == self.family_of(target)?,
            })
    }

    /// Built-in parameters of the elements in a category.
    pub(crate) fn instance_built_ins(category: Category) -> &'static [BuiltIn] {
        use BuiltIn::*;
        match category {
            Category::Levels => &[Elevation, Name],
            Category::ElectricalCircuits => &[
                CircuitNumber,
                CircuitPanel,
                LoadName,
                ApparentLoad,
                CircuitCurrent,
                CircuitRating,
            ],
            Category::Sheets => &[
                SheetNumber,
                SheetName,
                SheetSize,
                DrawnBy,
                CheckedBy,
                SheetIssueDate,
            ],
            Category::Views => &[
                ViewName,
                ViewType,
                AssociatedLevel,
                ViewScale,
                ViewDetail,
                ViewPhase,
                ViewTemplate,
                SheetNumber,
                SheetName,
            ],
            Category::Grids => &[Name, ScopeBox],
            Category::ReferencePlanes => &[Name],
            Category::ScopeBoxes => &[Name, ScopeHeight],
            Category::Sections => &[Name, FarClip],
            Category::RoomSeparation | Category::AreaBoundaries => &[],
            Category::Parts => &[
                PartMaterial,
                PartThickness,
                Area,
                Volume,
                PartOf,
                Mark,
                Comments,
            ],
            Category::Lines => &[
                WorkPlane,
                LineStyle,
                IsDashed,
                Length,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::ModelText => &[
                WorkPlane,
                Rotation,
                Contents,
                TextAlign,
                TextDepth,
                TextFinish,
                TextMaterial,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Dimensions
            | Category::SpotElevations
            | Category::DetailLines
            | Category::DetailItems
            | Category::FilledRegions => &[Comments],
            Category::Symbols => &[ViewName, Comments],
            Category::Tags => &[Leader, FreeEnd, TagOrientation, TagAngle],
            Category::TextNotes => &[Contents, Comments, TextAlign, TextWidth],
            Category::ImportedDrawings => &[Level, Comments],
            Category::Areas => &[Level, Area, Perimeter, Number, Name, Comments],
            Category::Rooms => &[
                Level,
                BaseOffset,
                UpperLimit,
                LimitOffset,
                Area,
                Perimeter,
                Volume,
                Number,
                Name,
                Department,
                Occupancy,
                Comments,
                PhaseCreated,
            ],
            Category::Walls => &[
                LocationLine,
                BaseConstraint,
                BaseOffset,
                TopConstraint,
                UnconnectedHeight,
                TopOffset,
                Slant,
                RoomBounding,
                Structural,
                Length,
                Area,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Stairs => &[
                BaseConstraint,
                BaseOffset,
                TopConstraint,
                UnconnectedHeight,
                TopOffset,
                RunWidth,
                RiserCount,
                RiserHeight,
                HasRailings,
                StairRailing,
                CutsFloors,
                HasWinders,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Ramps => &[
                BaseConstraint,
                BaseOffset,
                TopConstraint,
                UnconnectedHeight,
                TopOffset,
                RunWidth,
                HasRailings,
                StairRailing,
                CutsFloors,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Railings => &[
                BaseConstraint,
                BaseOffset,
                RailHeight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Shafts => &[
                BaseConstraint,
                BaseOffset,
                TopConstraint,
                UnconnectedHeight,
                TopOffset,
                Perimeter,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Doors | Category::Windows => &[
                Level,
                SillHeight,
                HeadHeight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::WallOpenings => &[
                Level,
                SillHeight,
                HeadHeight,
                OpeningWidth,
                OpeningHeight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Floors => &[
                Level,
                HeightOffset,
                PatternAcross,
                PatternUp,
                PatternTurn,
                SpanDirection,
                SpansBothWays,
                Perimeter,
                Area,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Roofs => &[
                RafterCut,
                Level,
                HeightOffset,
                PatternAcross,
                PatternUp,
                PatternTurn,
                Perimeter,
                Area,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Ceilings | Category::Soffits => &[
                Level,
                HeightOffset,
                PatternAcross,
                PatternUp,
                PatternTurn,
                Perimeter,
                Area,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Topography => crate::site::GROUND_BUILT_INS,
            Category::GroundAreas => crate::site::AREA_BUILT_INS,
            Category::ContourLabels => crate::site::LABEL_BUILT_INS,
            Category::Links | Category::PointClouds => crate::site::LINK_BUILT_INS,
            Category::Mass => crate::site::MASS_BUILT_INS,
            Category::PropertyLines => crate::site::PROPERTY_BUILT_INS,
            Category::PathsOfTravel => crate::site::TRAVEL_BUILT_INS,
            Category::Ducts | Category::CableTrays => crate::services::Run::BUILT_INS,
            Category::Pipes | Category::Conduits => crate::services::Run::ROUND_BUILT_INS,
            Category::StructuralFraming => &[
                Level,
                StartOffset,
                EndOffset,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::StructuralColumns => &[
                BaseConstraint,
                BaseOffset,
                TopConstraint,
                TopOffset,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::BeamSystems => &[
                Level,
                Spacing,
                Quantity,
                TotalLength,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Trusses => &[
                Level,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Foundations => &[Volume, Mark, Comments, PhaseCreated, PhaseDemolished],
            Category::Rebar => &[
                Spacing,
                Cover,
                Quantity,
                TotalLength,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Connections => &[Weight, Mark, Comments, PhaseCreated, PhaseDemolished],
            Category::WallSweeps => &[
                BaseOffset,
                WallOffset,
                OnInterior,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::WallReveals => &[
                BaseOffset,
                OnInterior,
                Length,
                Volume,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            Category::Fascias | Category::Gutters | Category::SlabEdges => &[
                UpOffset,
                EdgeOffset,
                ReturnLength,
                Length,
                Volume,
                Weight,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
            _ => &[
                BaseConstraint,
                BaseOffset,
                Rotation,
                Mark,
                Comments,
                PhaseCreated,
                PhaseDemolished,
            ],
        }
    }

    /// Built-in parameters of a category's elements and of their types.
    pub(crate) fn built_ins_of(category: Category) -> impl Iterator<Item = BuiltIn> {
        use BuiltIn::*;
        let types: &[BuiltIn] = match category {
            Category::Walls => &[
                Width,
                WrapsAtOpenings,
                WrapsAtEnds,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Doors | Category::Windows => &[
                Width,
                Height,
                FrameWidth,
                FrameDepth,
                FrameSetback,
                PanesAcross,
                PanesUp,
                FrameMaterial,
                PanelMaterial,
                GlassMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            _ if category.is_slab() => &[Thickness, TypeMark, TypeComments, Keynote],
            Category::Stairs => &[
                MaxRiser,
                TreadDepth,
                Thickness,
                StairSupport,
                SupportWidth,
                SupportDepth,
                TreadThickness,
                RiserBoards,
                TreadMaterial,
                SupportMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Ramps => &[RampSlope, Thickness, TypeMark, TypeComments, Keynote],
            Category::Railings => &[
                PostSpacing,
                PostWidth,
                LowerRails,
                BalusterSpacing,
                GlassPanels,
                RailMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::StructuralFraming | Category::StructuralColumns | Category::BeamSystems => &[
                Width,
                Height,
                StructuralMaterial,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Trusses => &[
                Height,
                Panels,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::WallReveals => &[Width, Height, TypeMark, TypeComments, Keynote],
            Category::Fascias | Category::SlabEdges | Category::WallSweeps => &[
                Width,
                Height,
                StructuralMaterial,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Gutters => &[
                Width,
                Height,
                Thickness,
                StructuralMaterial,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Foundations => &[
                Width,
                PlanLength,
                Thickness,
                FinishMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Rebar => &[Diameter, TypeMark, TypeComments, Keynote],
            Category::Sheets | Category::Views => &[],
            Category::ModelText => &[
                TextHeight,
                TextBold,
                TextItalic,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::TextNotes => &[TextHeight, TypeMark, TypeComments],
            Category::Dimensions => &[
                TickMark,
                WitnessGap,
                WitnessExtension,
                LineExtension,
                TextHeight,
                LengthUnits,
                DecimalPlaces,
                LengthPrefix,
                LengthSuffix,
                AlternateUnits,
                AlternateBelow,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Category::Tags => &[TagLabel, TagArrow, TypeMark, TypeComments, Keynote],
            Category::Connections => &[Thickness, Diameter, TypeMark, TypeComments, Keynote],
            Category::FilledRegions => &[
                FillPattern,
                Background,
                Masking,
                Outlined,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            _ => &[TypeMark, TypeComments, Keynote],
        };
        let instances = Self::instance_built_ins(category).iter();
        instances.chain(types).copied()
    }

    /// Project parameters on a category, and those of its families.
    pub(crate) fn parameters_of(
        &self,
        category: Category,
    ) -> impl Iterator<Item = (ElementId, &UserParameter)> {
        self.user_parameters()
            .filter(move |(_, p)| match &p.binding {
                Binding::Categories(categories) => categories.contains(&category),
                Binding::Family(family) => self.category(*family) == Ok(category),
            })
    }

    pub(crate) fn built_ins_on(&self, target: ElementId) -> Result<&'static [BuiltIn]> {
        use BuiltIn::*;
        Ok(match self.record(target)? {
            Record::Type(t) if t.stair.is_some_and(|s| s.is_ramp()) => {
                &[RampSlope, Thickness, TypeMark, TypeComments, Keynote]
            }
            Record::Type(t)
                if t.stair
                    .is_some_and(|s| s.parts.support != crate::StairSupport::Solid) =>
            {
                &[
                    MaxRiser,
                    TreadDepth,
                    StairSupport,
                    SupportWidth,
                    SupportDepth,
                    TreadThickness,
                    RiserBoards,
                    TreadMaterial,
                    SupportMaterial,
                    TypeMark,
                    TypeComments,
                    Keynote,
                ]
            }
            Record::Type(t) if t.stair.is_some() => &[
                MaxRiser,
                TreadDepth,
                Thickness,
                StairSupport,
                TreadMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if t.curtain.is_some() => &[
                Width,
                PanelWidth,
                PanelHeight,
                MullionWidth,
                FrameMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if t.family == self.wall_family => &[
                Width,
                WrapsAtOpenings,
                WrapsAtEnds,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if t.structure.is_some() => {
                &[Thickness, TypeMark, TypeComments, Keynote]
            }
            // Where it has parts, each says what it is of.
            Record::Type(t) if t.size.is_some() && self.has_solids(t.family) => {
                &[Width, Height, TypeMark, TypeComments, Keynote]
            }
            Record::Type(t) if t.size.is_some() && !self.is_glazed(t.family) => &[
                Width,
                Height,
                FrameWidth,
                FrameDepth,
                FrameSetback,
                FrameMaterial,
                PanelMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if t.size.is_some() => &[
                Width,
                Height,
                FrameWidth,
                FrameDepth,
                FrameSetback,
                PanesAcross,
                PanesUp,
                FrameMaterial,
                PanelMaterial,
                GlassMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if let Some(structural) = &t.structural => structural.built_ins(),
            Record::Type(t) if self.category(t.family) == Ok(Category::ModelText) => &[
                TextHeight,
                TextBold,
                TextItalic,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if self.category(t.family) == Ok(Category::Railings) => &[
                PostSpacing,
                PostWidth,
                LowerRails,
                BalusterSpacing,
                GlassPanels,
                RailMaterial,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if self.category(t.family) == Ok(Category::TextNotes) => {
                &[TextHeight, TypeMark, TypeComments]
            }
            Record::Type(t) if self.category(t.family) == Ok(Category::Dimensions) => &[
                TickMark,
                WitnessGap,
                WitnessExtension,
                LineExtension,
                TextHeight,
                LengthUnits,
                DecimalPlaces,
                LengthPrefix,
                LengthSuffix,
                AlternateUnits,
                AlternateBelow,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if self.category(t.family) == Ok(Category::FilledRegions) => &[
                FillPattern,
                Background,
                Masking,
                Outlined,
                TypeMark,
                TypeComments,
                Keynote,
            ],
            Record::Type(t) if self.category(t.family) == Ok(Category::Tags) => {
                &[TagLabel, TagArrow, TypeMark, TypeComments, Keynote]
            }
            Record::Type(_) => &[TypeMark, TypeComments, Keynote],
            Record::Instance(i) => match i.shape {
                Shape::Level(_) => Self::instance_built_ins(Category::Levels),
                Shape::Plane(ref plane) if plane.height().is_some() => {
                    Self::instance_built_ins(Category::Levels)
                }
                Shape::Grid(_) => Self::instance_built_ins(Category::Grids),
                Shape::Plane(_) => Self::instance_built_ins(Category::ReferencePlanes),
                Shape::Scope(_) => Self::instance_built_ins(Category::ScopeBoxes),
                // A callout sees as far as what it is of.
                Shape::Section(Section { of: Some(_), .. }) => &[Name],
                Shape::Section(_) => Self::instance_built_ins(Category::Sections),
                Shape::Part(_) => Self::instance_built_ins(Category::Parts),
                Shape::Line(_) => Self::instance_built_ins(Category::Lines),
                Shape::Text(_) => Self::instance_built_ins(Category::ModelText),
                Shape::Separator(_) => Self::instance_built_ins(Category::RoomSeparation),
                Shape::Room(Room {
                    scheme: Some(_), ..
                }) => Self::instance_built_ins(Category::Areas),
                Shape::Room(_) => Self::instance_built_ins(Category::Rooms),
                Shape::Wall(_) => Self::instance_built_ins(Category::Walls),
                Shape::Opening(Opening { size: None, .. }) => {
                    Self::instance_built_ins(Category::Doors)
                }
                Shape::Opening(_) => Self::instance_built_ins(Category::WallOpenings),
                // Only floors span.
                Shape::Slab(ref s) if !s.slopes.is_empty() && s.profile.is_none() => {
                    Self::instance_built_ins(Category::Roofs)
                }
                Shape::Slab(_) if self.category(target)? != Category::Floors => {
                    Self::instance_built_ins(Category::Ceilings)
                }
                Shape::Slab(_) => Self::instance_built_ins(Category::Floors),
                Shape::Shaft(ref s) if s.through.is_some() => &[
                    BuiltIn::SquareToSlope,
                    BuiltIn::Perimeter,
                    BuiltIn::Comments,
                    BuiltIn::PhaseCreated,
                    BuiltIn::PhaseDemolished,
                ],
                Shape::Shaft(_) => Self::instance_built_ins(Category::Shafts),
                Shape::Railing(_) => Self::instance_built_ins(Category::Railings),
                Shape::Stair(_) => Self::instance_built_ins(self.category(target)?),
                Shape::Dimension(_) => &[BuiltIn::EqualityDisplay, BuiltIn::Comments],
                Shape::Tag(_) => Self::instance_built_ins(Category::Tags),
                Shape::Note(_) => Self::instance_built_ins(Category::TextNotes),
                Shape::Drafting(_) if i.shape.tagged().is_some() => {
                    Self::instance_built_ins(Category::Tags)
                }
                Shape::Drafting(_) if self.note(target).is_ok() => {
                    Self::instance_built_ins(Category::TextNotes)
                }
                Shape::Drafting(ref d) if matches!(d.kind, crate::Draft::Steps { .. }) => &[
                    BuiltIn::NumberRisers,
                    BuiltIn::FirstNumber,
                    BuiltIn::Comments,
                ],
                Shape::Drafting(ref d) if matches!(d.kind, crate::Draft::Row { .. }) => {
                    &[BuiltIn::RowSpacing, BuiltIn::Comments]
                }
                Shape::Drafting(_) if i.shape.is_drawn_line() => {
                    &[BuiltIn::LineStyle, BuiltIn::Comments]
                }
                Shape::Drafting(ref d) if matches!(d.kind, crate::Draft::Sign { .. }) => {
                    Self::instance_built_ins(Category::Symbols)
                }
                Shape::Drafting(_) => Self::instance_built_ins(Category::DetailLines),
                Shape::Import(_) => Self::instance_built_ins(Category::ImportedDrawings),
                Shape::Structural(ref s) => s.built_ins(),
                Shape::Site(ref s) => Self::instance_built_ins(s.category()),
                Shape::Run(_) => match self.run_kind(i.type_id).is_some_and(|k| k.is_round()) {
                    true => crate::services::Run::ROUND_BUILT_INS,
                    false => crate::services::Run::BUILT_INS,
                },
                Shape::Component(_) => Self::instance_built_ins(Category::GenericModels),
            },
            Record::Sheet(_) => Self::instance_built_ins(Category::Sheets),
            Record::Circuit(_) => Self::instance_built_ins(Category::ElectricalCircuits),
            Record::View(_) => Self::instance_built_ins(Category::Views),
            Record::Upright(u) if u.name.is_some() => Self::instance_built_ins(Category::Views),
            _ => return Err(wrong_kind(target, "type or instance")),
        })
    }

    fn is_read_only(&self, target: ElementId, parameter: BuiltIn) -> Result<bool> {
        use BuiltIn::*;
        if self
            .type_record(target)
            .is_ok_and(|t| t.structural.is_some())
        {
            return Ok(false);
        }
        Ok(match parameter {
            Quantity | TotalLength | Weight | Slope | Velocity | WalkingTime => true,
            Excavation | GrossFloorArea => true,
            // What a sheet says of itself, and what a view is called.
            SheetNumber | SheetName | DrawnBy | CheckedBy | SheetIssueDate => {
                self.sheet(target).is_err()
            }
            ViewName => self.listed_as(target).is_none(),
            // Worked out from the devices on it.
            CircuitNumber | CircuitPanel | LoadName | ApparentLoad | CircuitCurrent
            | CircuitRating => true,
            SheetSize | ViewType | AssociatedLevel | ViewScale | ViewDetail | ViewPhase
            | ViewTemplate => true,
            Length | Area | Volume | Perimeter | RiserCount | RiserHeight => true,
            PartMaterial | PartThickness | PartOf | WorkPlane => true,
            // Its style says.
            IsDashed => self.style_of_line(target).is_some(),
            // On an upright plane it is always level.
            Rotation if let Ok(text) = self.model_text(target) => {
                !self.surface(&text.plane)?.is_flat()
            }
            Level if self.import(target).is_ok() => true,
            // A wall type's width can be set only if it is clear which layer should change.
            Width | Thickness => {
                let structure = self.type_record(target)?.structure.as_ref();
                structure.is_some_and(|s| s.single_layer().is_none())
            }
            UnconnectedHeight => {
                matches!(self.top_of(target)?.0, crate::TopConstraint::Level { .. })
            }
            TopOffset => matches!(
                self.top_of(target)?.0,
                crate::TopConstraint::Unconnected { .. }
            ),
            _ => false,
        })
    }

    /// `parameter` must be one that [`Self::built_ins_on`] lists for `target`.
    fn built_in_value(
        &self,
        target: ElementId,
        parameter: BuiltIn,
        derived: &Derived<'_>,
    ) -> Result<Value> {
        use BuiltIn as B;
        if self.structural(target).is_ok()
            && let Some(value) = self.structural_value(target, parameter)?
        {
            return Ok(value);
        }
        if self.run(target).is_ok()
            && let Some(value) = self.run_value(target, parameter)?
        {
            return Ok(value);
        }
        if parameter == B::Excavation {
            return Ok(Value::Volume(derived.model().dug_from(target)));
        }
        if self.site(target).is_ok()
            && let Some(value) = self.site_value(target, parameter)?
        {
            return Ok(value);
        }
        if self.category(target) == Ok(Category::FilledRegions)
            && let Some(value) = self.region_value(target, parameter)
        {
            return Ok(value);
        }
        if self.category(target) == Ok(Category::Dimensions)
            && let Some(value) = self.dimension_value(target, parameter)
        {
            return Ok(value);
        }
        if self.category(target) == Ok(Category::TextNotes)
            && let Some(value) = self.note_value(target, parameter)
        {
            return Ok(value);
        }
        if self.category(target) == Ok(Category::ModelText)
            && let Some(value) = self.text_value(target, parameter)
        {
            return Ok(value);
        }
        if let Some(value) = self
            .structural_type(target)
            .and_then(|t| t.value(parameter))
        {
            return Ok(value);
        }
        Ok(match parameter {
            B::SheetNumber
            | B::SheetName
            | B::SheetSize
            | B::DrawnBy
            | B::CheckedBy
            | B::SheetIssueDate
            | B::ViewName
            | B::ViewType
            | B::AssociatedLevel
            | B::ViewScale
            | B::ViewDetail
            | B::ViewPhase
            | B::ViewTemplate => {
                let said = self.listed_value(target, parameter);
                // What is drawn in a view says which.
                let said = said.or_else(|| match (parameter, &self.instance(target).ok()?.shape) {
                    (B::ViewName, Shape::Drafting(d)) => Some(self.name(d.view?).ok()?.to_string()),
                    _ => None,
                });
                let said = said.unwrap_or_default();
                Value::Text(said)
            }
            B::Mark | B::Comments | B::Department | B::Occupancy => {
                text_value(&self.instance(target)?.values, parameter)
            }
            B::TagLabel | B::TypeMark | B::TypeComments | B::Keynote => {
                text_value(&self.type_record(target)?.values, parameter)
            }
            B::TagArrow => Value::YesNo(self.tag_arrow(Some(target))),
            B::Width => Value::Length(match self.type_record(target)?.size {
                Some(size) => size.width,
                None => self.wall_structure(target)?.width(),
            }),
            B::FrameWidth => Value::Length(self.opening_make(target).frame_width),
            B::PostSpacing => Value::Length(self.railing_make(target).apart),
            B::PostWidth => Value::Length(self.railing_make(target).post),
            B::LowerRails => Value::Integer(self.railing_make(target).lower.into()),
            B::BalusterSpacing => Value::Length(self.railing_make(target).balusters),
            B::GlassPanels => Value::YesNo(self.railing_make(target).glass),
            B::FrameDepth => Value::Length(self.opening_make(target).frame_depth),
            B::FrameSetback => Value::Length(self.opening_make(target).setback),
            B::PanesAcross => Value::Integer(self.opening_make(target).panes[0].into()),
            B::PanesUp => Value::Integer(self.opening_make(target).panes[1].into()),
            B::FrameMaterial
            | B::PanelMaterial
            | B::GlassMaterial
            | B::FinishMaterial
            | B::RailMaterial => {
                let values = &self.type_record(target)?.values;
                let chosen = values.get(&parameter.into()).cloned();
                chosen.unwrap_or(Value::Material(None))
            }
            B::WrapsAtOpenings => Value::Choice(
                self.wall_structure(target)?
                    .wrapping()
                    .openings
                    .name()
                    .into(),
            ),
            B::RafterCut => Value::Choice(self.slab(target)?.rafters.name().into()),
            B::WrapsAtEnds => {
                Value::Choice(self.wall_structure(target)?.wrapping().ends.name().into())
            }
            B::Height => Value::Length(self.opening_size(target)?.height),
            B::Thickness if let Ok(rules) = self.stair_rules(target) => {
                Value::Length(rules.thickness)
            }
            B::MaxRiser => Value::Length(self.stair_rules(target)?.max_riser),
            B::TreadDepth => Value::Length(self.stair_rules(target)?.tread),
            B::StairSupport
            | B::SupportWidth
            | B::SupportDepth
            | B::TreadThickness
            | B::RiserBoards
            | B::TreadMaterial
            | B::SupportMaterial => {
                let parts = self.stair_rules(target)?.parts;
                match parameter {
                    B::StairSupport => Value::Choice(parts.support.name().into()),
                    B::SupportWidth => Value::Length(parts.width),
                    B::SupportDepth => Value::Length(parts.depth),
                    B::TreadThickness => Value::Length(parts.tread),
                    B::RiserBoards => Value::YesNo(parts.boards),
                    B::TreadMaterial => Value::Material(parts.tread_material),
                    _ => Value::Material(parts.support_material),
                }
            }
            B::RampSlope => Value::Number(self.stair_rules(target)?.run_per_rise),
            B::PanelWidth | B::PanelHeight | B::MullionWidth => {
                let grid = self.curtain_grid(target);
                let grid = grid.ok_or_else(|| not_applicable(parameter.name()))?;
                Value::Length(match parameter {
                    B::PanelWidth => grid.width,
                    B::PanelHeight => grid.height,
                    _ => grid.mullion,
                })
            }
            B::PhaseCreated => Value::Element(self.instance(target)?.created),
            B::PhaseDemolished => Value::Element(self.instance(target)?.demolished),
            B::RunWidth => Value::Length(self.stair(target)?.width),
            B::HasRailings => Value::YesNo(self.stair(target)?.railings),
            B::StairRailing => Value::Element(self.stair(target)?.railing_type),
            B::CutsFloors => Value::YesNo(self.stair(target)?.cuts),
            B::SquareToSlope => {
                let through = self.shaft(target)?.through;
                Value::YesNo(through.is_some_and(|t| t.is_square))
            }
            B::HasWinders => Value::YesNo(self.stair(target)?.winders),
            B::RiserCount => Value::Integer(i64::from(self.risers(target)?.0)),
            B::RiserHeight => Value::Length(self.risers(target)?.1),
            B::RailHeight => Value::Length(self.railing(target)?.height),
            B::Thickness => Value::Length(self.structure(target)?.width()),
            B::Level if self.import(target).is_ok() => {
                Value::Element(Some(self.import(target)?.level))
            }
            B::Level => Value::Element(Some(match self.slab(target) {
                Ok(slab) => slab.level,
                Err(_) => match self.room(target) {
                    Ok(room) => room.level,
                    Err(_) => self.opening(target)?.level,
                },
            })),
            B::HeightOffset => Value::Length(self.slab(target)?.offset),
            B::PatternAcross => Value::Length(self.slab(target)?.pattern.start[0]),
            B::PatternUp => Value::Length(self.slab(target)?.pattern.start[1]),
            B::SpanDirection => Value::Angle(self.floor_span(target)?.0),
            B::SpansBothWays => Value::YesNo(self.floor_span(target)?.1),
            B::PatternTurn => Value::Angle(self.slab(target)?.pattern.turn),
            B::PartMaterial => Value::Text(self.part_material(target)?),
            B::WorkPlane => {
                let plane = self.plane_under(target);
                let plane = plane.ok_or_else(|| not_applicable(parameter.name()))?;
                Value::Text(self.plane_name(plane))
            }
            B::LineStyle => Value::Element(self.instance(target)?.line_style),
            B::IsDashed => Value::YesNo(self.model_line(target)?.dashed),
            B::Length if let Ok(line) = self.model_line(target) => Value::Length(line.length()),
            B::PartOf => {
                let host = self.host_of_part(target)?;
                Value::Text(self.name(self.type_of(host)?)?.into())
            }
            // One that has nothing left, or is excluded, has no size.
            B::PartThickness => Value::Length(derived.part(target)?.map_or(0.0, |p| p.thickness())),
            B::Area if self.part(target).is_ok() => {
                Value::Area(derived.part(target)?.map_or(0.0, |p| p.area()))
            }
            B::Volume if self.part(target).is_ok() => {
                Value::Volume(derived.part(target)?.map_or(0.0, |p| p.volume()))
            }
            B::Area if self.room(target).is_ok() => Value::Area(derived.room(target)?.area()),
            B::Perimeter if self.room(target).is_ok() => {
                Value::Length(derived.room(target)?.perimeter())
            }
            B::Volume if self.room(target).is_ok() => Value::Volume(derived.room(target)?.volume()),
            B::NumberRisers | B::FirstNumber => match self.draft(target) {
                Some(crate::Draft::Steps { risers, .. }) if parameter == B::NumberRisers => {
                    Value::YesNo(*risers)
                }
                Some(crate::Draft::Steps { first, .. }) => Value::Integer(*first),
                _ => return Err(wrong_kind(target, "numbers of steps")),
            },
            B::RowSpacing => match self.draft(target) {
                Some(crate::Draft::Row { spacing, kind, .. }) => {
                    let usual = || self.item_width(*kind).unwrap_or(0.0);
                    Value::Length(spacing.unwrap_or_else(usual))
                }
                _ => return Err(wrong_kind(target, "row")),
            },
            B::EqualityDisplay => Value::YesNo(self.dimension(target)?.says_equal),
            B::Leader => Value::YesNo(self.tag_has_leader(target)?),
            B::FreeEnd => Value::YesNo(self.tag_line(target)?.end.is_some()),
            B::TagOrientation => Value::Choice(self.tag_turn(target)?.name().into()),
            B::TagAngle => {
                let about = self.instance(target)?.shape.tagged();
                let turn = self.tag_turn(target)?;
                Value::Angle(self.tag_angle(turn, about.unwrap_or(target)))
            }
            B::Rotation => Value::Angle(self.component(target)?.rotation),
            B::UpperLimit => {
                let room = self.room(target)?;
                Value::Element(Some(room.upper.unwrap_or(room.level)))
            }
            B::LimitOffset => Value::Length(self.room(target)?.limit_offset),
            B::Number => Value::Text(self.room(target)?.number.clone()),
            B::Perimeter if self.shaft(target).is_ok() => {
                let shape = self.shaft_shape(target)?;
                let edges = shape.loops.iter();
                let edges = edges.flat_map(|l| crate::slab::edges(l));
                Value::Length(edges.map(|e| e.length()).sum())
            }
            B::Perimeter => Value::Length(derived.slab(target)?.perimeter()),
            B::Area if self.slab(target).is_ok() => Value::Area(derived.slab(target)?.area()),
            B::Volume if self.slab(target).is_ok() => Value::Volume(derived.slab(target)?.volume()),
            B::OpeningWidth => Value::Length(self.size_of(target)?.width),
            B::OpeningHeight => Value::Length(self.size_of(target)?.height),
            B::SillHeight => Value::Length(self.opening(target)?.sill),
            B::HeadHeight => {
                let size = self.size_of(target)?;
                Value::Length(self.opening(target)?.sill + size.height)
            }
            B::Elevation => Value::Length(match self.plane_height(target) {
                Some(height) => height,
                None => self.level(target)?.elevation,
            }),
            B::Name => Value::Text(self.name(target)?.into()),
            B::ScopeHeight => Value::Length(self.scope_box_height(target)?),
            B::ScopeBox => Value::Element(self.grid_scope_box(target)),
            B::CircuitNumber => Value::Integer(i64::from(self.circuit(target)?.number)),
            B::CircuitPanel => Value::Text(self.panel_name(self.circuit(target)?.panel)),
            B::LoadName => Value::Text(self.circuit_feeds(self.circuit(target)?)),
            B::ApparentLoad => Value::Number(self.circuit_load(self.circuit(target)?)),
            B::CircuitCurrent => {
                Value::Number(self.circuit_load(self.circuit(target)?) / crate::flows::VOLTS)
            }
            B::CircuitRating => Value::Number(self.circuit(target)?.rating),
            // Only structure, services and sites have these.
            B::GroundDepth
            | B::Excavated
            | B::Excavation
            | B::MassHeight
            | B::TopSize
            | B::GrossFloorArea
            | B::ContourInterval
            | B::GroundMaterial
            | B::WalkingTime
            | B::StartOffset
            | B::EndOffset
            | B::ZJustification
            | B::StartExtension
            | B::EndExtension
            | B::StartCutback
            | B::EndCutback
            | B::Spacing
            | B::Cover
            | B::EdgeOffset
            | B::ReturnLength
            | B::UpOffset
            | B::WallOffset
            | B::OnInterior
            | B::Quantity
            | B::TotalLength
            | B::Weight
            | B::PlanLength
            | B::Diameter
            | B::WebThickness
            | B::FlangeThickness
            | B::Panels
            | B::System
            | B::RunDiameter
            | B::Slope
            | B::Flow
            | B::Velocity
            | B::TextDepth
            | B::TextAlign
            | B::TextWidth
            | B::Contents
            | B::TextFinish
            | B::TextMaterial
            | B::TextHeight
            | B::TextBold
            | B::TextItalic
            | B::FillPattern
            | B::TickMark
            | B::LengthUnits
            | B::DecimalPlaces
            | B::LengthPrefix
            | B::LengthSuffix
            | B::AlternateUnits
            | B::AlternateBelow
            | B::WitnessGap
            | B::WitnessExtension
            | B::LineExtension
            | B::Background
            | B::Masking
            | B::Outlined
            | B::StructuralMaterial => return Err(not_applicable(parameter.name())),
            B::FarClip => Value::Length(self.section(target)?.depth),
            B::BaseOffset if self.room(target).is_ok() => {
                Value::Length(self.room(target)?.base_offset)
            }
            B::BaseConstraint | B::BaseOffset => {
                let (level, offset) = match &self.instance(target)?.shape {
                    Shape::Wall(w) => (w.base_level, w.base_offset),
                    Shape::Component(c) => (c.level, c.offset),
                    Shape::Shaft(s) => (s.level, s.base_offset),
                    Shape::Stair(s) => (s.level, s.base_offset),
                    Shape::Railing(s) => (s.level, s.offset),
                    _ => {
                        return Err(not_applicable(parameter.name()));
                    }
                };
                if parameter == B::BaseConstraint {
                    Value::Element(Some(level))
                } else {
                    Value::Length(offset)
                }
            }
            B::LocationLine => Value::Choice(self.wall(target)?.location_line.name().into()),
            B::RoomBounding => Value::YesNo(self.wall(target)?.room_bounding),
            B::Slant => Value::Angle(self.wall(target)?.slant),
            B::Structural => Value::YesNo(self.wall(target)?.structural),
            B::TopConstraint => Value::Element(match self.top_of(target)?.0 {
                TopConstraint::Level { level, .. } => Some(level),
                TopConstraint::Unconnected { .. } => None,
            }),
            B::TopOffset => Value::Length(match self.top_of(target)?.0 {
                TopConstraint::Level { offset, .. } => offset,
                TopConstraint::Unconnected { .. } => 0.0,
            }),
            B::UnconnectedHeight => Value::Length(self.top_of(target)?.1),
            B::Length => Value::Length(self.wall_geometry(target)?.length()),
            B::Area => Value::Area(derived.wall(target)?.area()),
            B::Volume => Value::Volume(derived.wall(target)?.volume()),
        })
    }

    /// Checks a value's type and that any element it points at exists.
    pub(crate) fn check_value(&self, value: &Value, data_type: DataType, name: &str) -> Result<()> {
        value.check(data_type, name)?;
        match value {
            Value::Material(Some(id)) => self.check_material(Some(*id)),
            Value::Element(Some(id)) => self.record(*id).map(|_| ()),
            _ => Ok(()),
        }
    }

    pub(crate) fn check_material(&self, material: Option<ElementId>) -> Result<()> {
        match material {
            Some(id) if !matches!(self.record(id)?, Record::Material(_)) => {
                Err(wrong_kind(id, "material"))
            }
            _ => Ok(()),
        }
    }

    // ---- Deletion ----

    /// What [`Transaction::delete`] would do, so a user can be asked first.
    pub fn deletion_impact(&self, id: ElementId) -> Result<DeletionImpact> {
        let (deleted, changed) = self.plan_deletion(id)?;
        Ok(DeletionImpact {
            deleted: deleted.into_iter().collect(),
            changed: changed.into_iter().map(|(id, _)| id).collect(),
        })
    }

    pub(crate) fn plan_deletion(&self, id: ElementId) -> Result<DeletionPlan> {
        match self.record(id)? {
            Record::Family(f) if f.kind == FamilyKind::System => {
                return Err(Error::Locked(format!("system family {:?}", f.name)));
            }
            Record::Type(t) if self.types_of(t.family).len() == 1 => {
                return Err(Error::InUse(format!(
                    "{:?} is the last type in its family",
                    t.name
                )));
            }
            Record::Style(s) if s.built_in => {
                return Err(Error::Locked("a built-in object style".into()));
            }
            Record::Phase(_) => {
                return Err(Error::Locked(
                    "a phase, which can only be combined with another,".into(),
                ));
            }
            Record::Workset(_) if self.instances().any(|(_, i)| i.workset == Some(id)) => {
                return Err(Error::InUse("a workset with elements in it".into()));
            }
            Record::AreaScheme(_) => crate::measure::check_scheme_can_go(self, id)?,
            Record::LoadCase(_) if self.load_cases().len() == 1 => {
                return Err(Error::InUse("the last load case".into()));
            }
            Record::Workset(_) if self.worksets().len() == 1 => {
                return Err(Error::InUse("the last workset".into()));
            }
            Record::System(_)
                if self
                    .instances()
                    .any(|(_, i)| matches!(&i.shape, Shape::Run(run) if run.system == id)) =>
            {
                return Err(Error::InUse("a system that has runs in it".into()));
            }
            Record::DesignOption(option) if self.option_set(option.set)?.primary == id => {
                return Err(Error::InUse("the primary option of its set".into()));
            }
            _ => {}
        }

        let mut deleted = BTreeSet::from([id]);
        if let Ok(host) = self.host_of_part(id) {
            // Without some of its parts, there would be a hole in the building.
            deleted.extend(self.parts_of(host));
        }
        loop {
            let more: Vec<_> = self
                .iter()
                .filter(|(id, r)| !deleted.contains(id) && r.depends_on(&deleted))
                .map(|(id, _)| id)
                .collect();
            let more: Vec<_> = more.into_iter().chain(self.emptied(&deleted)).collect();
            if more.is_empty() {
                break;
            }
            deleted.extend(more);
        }

        let mut changed = vec![];
        for (id, record) in self.iter().filter(|(id, _)| !deleted.contains(id)) {
            let formula = match record {
                Record::Parameter(p) => p.formula.as_ref(),
                Record::Global(g) => g.formula.as_ref(),
                _ => None,
            };
            if formula.is_some_and(|f| !f.references().is_disjoint(&deleted)) {
                return Err(Error::InUse(format!(
                    "the formula for {:?} refers to it",
                    self.name(id)?
                )));
            }
            if matches!(record, Record::Family(f) if !f.solids.is_empty() || !f.planes.is_empty())
                && deleted.iter().any(|gone| self.solids_use(id, *gone))
            {
                return Err(Error::InUse(format!(
                    "parts or planes of {:?} refer to it",
                    self.name(id)?
                )));
            }
            let scrubbed = self.without_references(record, &deleted)?;
            if scrubbed != *record {
                changed.push((id, scrubbed));
            }
        }
        Ok((deleted, changed))
    }

    /// Collections that are left with nothing in them.
    fn emptied(&self, deleted: &BTreeSet<ElementId>) -> Vec<ElementId> {
        let all_gone = |ids: &BTreeSet<ElementId>| !ids.is_empty() && ids.is_subset(deleted);
        let emptied = self.others().filter(|(id, r)| {
            let empty = match r {
                Record::Group(group) => all_gone(group.members()),
                Record::Assembly(assembly) => all_gone(assembly.members()),
                Record::Circuit(circuit) => all_gone(circuit.members()),
                Record::GroupKind(_) => all_gone(&self.copies_of(*id).into_iter().collect()),
                _ => false,
            };
            empty && !deleted.contains(id)
        });
        // What is written with a group goes with it.
        let with = |(id, r): (ElementId, &Record)| match r {
            Record::Group(group) => group.written.iter().copied().chain([id]).collect(),
            _ => vec![id],
        };
        emptied.flat_map(with).collect()
    }

    /// `record` with every reference to a `deleted` element cleared.
    pub(crate) fn without_references(
        &self,
        record: &Record,
        deleted: &BTreeSet<ElementId>,
    ) -> Result<Record> {
        let gone = |id: &Option<ElementId>| id.is_some_and(|id| deleted.contains(&id));
        let clear = |value: &mut Value| match value {
            Value::Material(id) | Value::Element(id) if gone(id) => *id = None,
            _ => {}
        };
        let clear_all = |values: &mut Values| {
            values.retain(|p, _| !matches!(p, ParameterId::User(id) if deleted.contains(id)));
            values.values_mut().for_each(clear);
        };
        let mut record = record.clone();
        if let Some((_, values)) = crate::own_values::own_values(&mut record) {
            clear_all(values);
        }
        match &mut record {
            Record::Type(t) => {
                clear_all(&mut t.values);
                if let Some(region) = &mut t.region {
                    if gone(&region.background) {
                        region.background = None;
                    }
                    if matches!(region.hatch, crate::Hatch::Own(id) if deleted.contains(&id)) {
                        region.hatch = crate::Hatch::None;
                    }
                }
                for material in t.stair.iter_mut().flat_map(|s| s.parts.materials()) {
                    if gone(material) {
                        *material = None;
                    }
                }
                for layer in t.structure.iter_mut().flat_map(WallStructure::layers_mut) {
                    if gone(&layer.material) {
                        layer.material = None;
                    }
                }
            }
            Record::Instance(i) => {
                clear_all(&mut i.values);
                if gone(&i.workset) {
                    i.workset = None;
                }
                if gone(&i.line_style) {
                    i.line_style = None;
                }
                if let Shape::Drafting(d) = &mut i.shape
                    && let crate::Draft::Region(shape) = &mut d.kind
                {
                    shape.forget(|id| deleted.contains(id));
                }
                if let Shape::Drafting(d) = &mut i.shape
                    && let crate::Draft::Dimension { references, .. } = &mut d.kind
                {
                    references.retain(|r| !deleted.contains(&r.element));
                }
                if let Shape::Drafting(d) = &mut i.shape
                    && let crate::Draft::Reference { to, .. } = &mut d.kind
                    && gone(&to.and_then(crate::Placed::element))
                {
                    *to = None;
                }
                let mut hosts = i.shape.tag_hosts();
                hosts.retain(|h| !deleted.contains(&h.of));
                i.shape.set_tag_hosts(&hosts);
                if let Shape::Slab(slab) = &mut i.shape
                    && gone(&slab.joined)
                {
                    slab.joined = None;
                }
                if let Shape::Railing(railing) = &mut i.shape
                    && gone(&railing.host)
                {
                    railing.host = None;
                }
                if let Shape::Shaft(shaft) = &mut i.shape
                    && gone(&shaft.dormer)
                {
                    shaft.dormer = None;
                }
                if let Shape::Site(crate::site::Site::Region { material, .. }) = &mut i.shape
                    && gone(material)
                {
                    *material = None;
                }
                if let Shape::Stair(stair) = &mut i.shape
                    && gone(&stair.railing_type)
                {
                    stair.railing_type = None;
                }
                if let Shape::Text(text) = &mut i.shape
                    && gone(&text.material)
                {
                    text.material = None;
                }
                if let Shape::Wall(wall) = &mut i.shape {
                    if gone(&wall.attached) {
                        wall.attached = None;
                    }
                    if gone(&wall.standing) {
                        wall.standing = None;
                    }
                    wall.through.retain(|id| !deleted.contains(id));
                    if let Some(glazing) = &mut wall.glazing {
                        glazing.forget(|id| deleted.contains(&id));
                    }
                }
                if let Shape::Dimension(dimension) = &mut i.shape {
                    let references = &mut dimension.references;
                    references.retain(|r| !deleted.contains(&r.element));
                    let is_left = |r: &crate::Reference| !deleted.contains(&r.element);
                    dimension.locks.retain(|l| l.between.iter().all(is_left));
                    // Without what drove it, it is free.
                    let is_driven = |l: &crate::lock::Lock| l.by.is_some_and(|id| deleted.contains(&id));
                    dimension.locks.retain(|l| !is_driven(l));
                }
                if let Shape::Stair(stair) = &mut i.shape
                    && let TopConstraint::Level { level, .. } = stair.top
                    && deleted.contains(&level)
                {
                    let height = self.height_to(stair.level, stair.base_offset, stair.top)?;
                    stair.top = TopConstraint::Unconnected { height };
                }
                if let Shape::Stair(stair) = &mut i.shape
                    && gone(&stair.on_to)
                {
                    stair.on_to = self.next_stop_down(stair, deleted)?;
                }
                if let Shape::Structural(crate::structure::Structural::Post(post)) = &mut i.shape
                    && let TopConstraint::Level { level, .. } = post.top
                    && deleted.contains(&level)
                {
                    let height = self.height_to(post.level, post.base_offset, post.top)?;
                    post.top = TopConstraint::Unconnected { height };
                }
                if let Shape::Shaft(shaft) = &mut i.shape
                    && let TopConstraint::Level { level, .. } = shaft.top
                    && deleted.contains(&level)
                {
                    let height = self.height_to(shaft.level, shaft.base_offset, shaft.top)?;
                    shaft.top = TopConstraint::Unconnected { height };
                }
                if let Shape::Room(room) = &mut i.shape
                    && gone(&room.upper)
                {
                    room.limit_offset =
                        self.room_top(room)? - self.level(room.level)?.elevation;
                    room.upper = None;
                }
                if let Shape::Wall(wall) = &mut i.shape
                    && let TopConstraint::Level { level, .. } = wall.top
                    && deleted.contains(&level)
                {
                    wall.top = TopConstraint::Unconnected {
                        height: self.wall_height(wall)?,
                    };
                }
            }
            Record::Parameter(p) => p.default.iter_mut().for_each(clear),
            Record::Global(g) => {
                clear(&mut g.value);
                let is_gone = |r: &crate::model::Report| {
                    let ends = r.between.iter().map(|e| e.element);
                    ends.chain([r.dimension]).any(|id| deleted.contains(&id))
                };
                // It goes on as long as that last was.
                if let Some(report) = g.reports.filter(is_gone) {
                    let length = self.reported_length(&report).map(Value::Length);
                    g.value = length.unwrap_or(g.value.clone());
                    g.reports = None;
                }
            }
            Record::Style(s) => {
                if gone(&s.style.material) {
                    s.style.material = None;
                }
                s.style.graphics.forget(|id| deleted.contains(&id));
            }
            Record::Schedule(s) => s.forget(|id| deleted.contains(&id)),
            Record::ColorScheme(s) => s.forget(|id| deleted.contains(&id)),
            Record::View(view) => {
                let gone =
                    |p: &ParameterId| matches!(p, ParameterId::User(id) if deleted.contains(id));
                view.color_by = view.color_by.filter(|p| !gone(p));
                view.color_scheme = view.color_scheme.filter(|s| !deleted.contains(s));
                view.hidden_elements.retain(|id| !deleted.contains(id));
                view.element_graphics.retain(|id, _| !deleted.contains(id));
                for graphics in view.element_graphics.values_mut() {
                    graphics.forget(|id| deleted.contains(&id));
                }
                // It stays cropped where its scope box was.
                if let Some(scope) = view.scope_box.filter(|s| deleted.contains(s)) {
                    view.crop = self.scope_box(scope).ok().map(|b| b.corners).or(view.crop);
                    view.scope_box = None;
                }
                crate::linework::forget(&mut view.linework, |id| deleted.contains(id));
                // It goes on as a view in its own right.
                view.callout_of = view.callout_of.filter(|id| !deleted.contains(id));
                view.underlay = view.underlay.filter(|u| !deleted.contains(&u.level));
                view.settings.forget(|id| deleted.contains(&id));
                if let Some(template) = view.template.filter(|t| deleted.contains(t)) {
                    // Looks the same without it.
                    view.settings = self.template(template)?.over(&view.settings);
                    view.settings.forget(|id| deleted.contains(&id));
                    view.template = None;
                }
            }
            Record::Template(t) => t.settings.forget(|id| deleted.contains(&id)),
            Record::Project(p) => {
                p.schemes_about.retain(|id, _| !deleted.contains(id));
                for one in &mut p.browsing {
                    one.forget(|id| deleted.contains(&id));
                }
                if let Some(style) = &mut p.underlay {
                    style.graphics.forget(|id| deleted.contains(&id));
                }
            }
            Record::Sheet(s) => s.forget(|id| deleted.contains(&id)),
            Record::Filter(f) => f.rules.retain(|rule| {
                let column = rule.column;
                !matches!(column, crate::Column::Parameter(ParameterId::User(id)) if deleted.contains(&id))
            }),
            Record::Family(f) => {
                // Parts drawn as a subcategory that is gone are as the rest.
                let gone = deleted.iter().filter_map(|id| match self.record(*id) {
                    Ok(Record::Style(s)) if s.category == f.category => s.subcategory.clone(),
                    _ => None,
                });
                let gone: Vec<_> = gone.collect();
                for solid in f.solids.iter_mut().filter(|s| gone.contains(&s.part)) {
                    solid.part.clear();
                }
            }
            Record::Material(m) => {
                if matches!(m.coat.hatch, crate::Hatch::Own(id) if deleted.contains(&id)) {
                    m.coat.hatch = crate::Hatch::None;
                }
                if matches!(m.coat.face, crate::Hatch::Own(id) if deleted.contains(&id)) {
                    m.coat.face = crate::Hatch::None;
                }
            }
            Record::Upright(u) => {
                u.elements.retain(|id| !deleted.contains(id));
                u.element_graphics.retain(|id, _| !deleted.contains(id));
                // It stays cut where its scope box was.
                if let Some(scope) = u.scope_box.filter(|s| deleted.contains(s)) {
                    u.section_box = self.scope_section_box(scope).or(u.section_box);
                    u.scope_box = None;
                }
                for graphics in u.element_graphics.values_mut() {
                    graphics.forget(|id| deleted.contains(&id));
                }
                crate::linework::forget(&mut u.linework, |id| deleted.contains(id));
                u.forget_graphics(|id| deleted.contains(&id));
                if let Some(template) = u.template.filter(|t| deleted.contains(t)) {
                    // Looks the same without it.
                    *u = Upright {
                        template: None,
                        ..u.clone().following(self.template(template)?)
                    };
                    u.forget_graphics(|id| deleted.contains(&id));
                }
            }
            Record::Group(g) => {
                g.members.retain(|id| !deleted.contains(id));
                g.written.retain(|id| !deleted.contains(id));
                g.numbers.retain(|id, _| !deleted.contains(id));
            }
            Record::Assembly(a) => a.members.retain(|id| !deleted.contains(id)),
            Record::Circuit(c) => c.members.retain(|id| !deleted.contains(id)),
            Record::Combination(c) => c.factors.retain(|(id, _)| !deleted.contains(id)),
            Record::Pattern(_)
            | Record::LinePattern(_)
            | Record::PhaseFilter(_)
            | Record::AreaScheme(_)
            | Record::Phase(_)
            | Record::OptionSet(_)
            | Record::DesignOption(_)
            | Record::GroupKind(_)
            | Record::System(_)
            | Record::Workset(_)
            | Record::LoadCase(_)
            | Record::Load(_)
            | Record::Monitor(_)
            | Record::Received(_)
            => {}
        }
        Ok(record)
    }

    // ---- Commit checks ----

    /// Confirms that everything `changes` could have affected can still be built.
    pub(crate) fn validate(&self, changes: &[Change]) -> Result<()> {
        // Walls and what stands in them have no dependants but each other; any
        // other change can reach elements that the transaction never touched.
        let contained = changes.iter().all(|c| {
            let leaf = |r: &Option<Arc<Record>>| match r.as_deref() {
                Some(Record::Instance(i)) => !matches!(i.shape, Shape::Level(_)),
                None => true,
                _ => false,
            };
            leaf(&c.before) && leaf(&c.after)
        });
        if !contained {
            return self.validate_everything();
        }
        let live = |id: &ElementId| self.records.contains_key(id);
        let mut instances: Vec<_> = changes.iter().map(|c| c.id).filter(live).collect();
        let touched: BTreeSet<_> = instances.iter().copied().collect();
        let hosted = self
            .openings()
            .filter(|(id, o)| touched.contains(&o.host) && !touched.contains(id));
        instances.extend(hosted.map(|(id, _)| id));
        self.validate_instances(&instances, false)
    }

    pub(crate) fn validate_everything(&self) -> Result<()> {
        debug_assert!(
            self.others()
                .filter_map(|(id, r)| Some((family_with(r)?, id)))
                .collect::<BTreeSet<_>>()
                == self.in_families
        );
        let instances: Vec<_> = self.instances().map(|(id, _)| id).collect();
        self.validate_instances(&instances, true)
    }

    /// Whether something has a size that can be built and, in a wall, is where
    /// there is wall. A change that leaves anything otherwise is refused.
    pub fn is_sound(&self, id: ElementId) -> Result<bool> {
        Ok(match &self.instance(id)?.shape {
            Shape::Wall(_) => {
                let g = self.wall_geometry(id)?;
                let (length, height) = (g.length(), g.height());
                // An arc can be too tight for the thickness of the wall.
                let faces = [g.exterior_face, g.interior_face];
                let fits = faces.iter().all(|f| f.length() >= MIN_SIZE);
                let wall = self.wall(id)?;
                wall.glazing.as_ref().map_or(Ok(()), |g| g.check())?;
                if wall.slant != 0.0
                    && (wall.line.is_arc()
                        || wall.attached.is_some()
                        || wall.standing.is_some()
                        || self.curtain_grid(self.type_of(id)?).is_some())
                {
                    return Err(Error::InvalidValue(
                        "curved walls, curtain walls and walls attached to a roof cannot slant"
                            .into(),
                    ));
                }
                self.check_wall_profile(id)?;
                length >= MIN_SIZE && height >= MIN_SIZE && fits && g.volume().is_finite()
            }
            Shape::Opening(_) => self.opening_fits(id)?,
            Shape::Level(_) | Shape::Component(_) | Shape::Slab(_) => {
                self.elevation(id)?.is_finite()
            }
            Shape::Room(room) => self.room_top(room)? > self.elevation(id)?,
            Shape::Shaft(s) if s.through.is_some() => true,
            Shape::Shaft(_) => self.top_of(id)?.1 >= MIN_SIZE,
            Shape::Stair(_) => self.check_stair(id)?,
            Shape::Railing(r) => r.height >= MIN_SIZE,
            Shape::Structural(_) => self.check_structural(id)?,
            Shape::Run(run) => run.check().is_ok(),
            Shape::Site(site) => site.check().is_ok(),
            Shape::Dimension(_)
            | Shape::Tag(_)
            | Shape::Note(_)
            | Shape::Drafting(_)
            | Shape::Import(_) => true,
            Shape::Part(part) => part.check().is_ok(),
            Shape::Line(line) => line.check().is_ok() && self.surface(&line.plane).is_ok(),
            Shape::Text(_) => self.check_text(id)?,
            Shape::Separator(separator) => separator.line.length() >= MIN_SIZE,
            Shape::Grid(grid) => grid.parts().all(|line| line.length() >= MIN_SIZE),
            Shape::Section(Section { line, .. }) | Shape::Plane(RefPlane { line, .. }) => {
                line.length() >= MIN_SIZE
            }
            Shape::Scope(scope) => crate::view::check_crop(scope.corners).is_ok(),
        })
    }

    fn validate_instances(&self, instances: &[ElementId], all: bool) -> Result<()> {
        let mut bad = vec![];
        for &id in instances {
            if !self.is_sound(id)? {
                bad.push(id);
            }
        }
        if !bad.is_empty() {
            return Err(Error::Unsatisfiable {
                elements: bad,
                reason: "these elements would have no valid size, or no longer fit in their wall"
                    .into(),
            });
        }
        self.validate_formulas(instances, all)
    }

    /// Whether a door or window is between the ends of its wall, and at least
    /// partly between its top and bottom.
    fn opening_fits(&self, id: ElementId) -> Result<bool> {
        let opening = self.opening(id)?;
        let size = self.size_of(id)?;
        let wall = self.wall_geometry(opening.host)?;
        let half = size.width / 2.0;
        let bottom = self.elevation(id)?;
        let (foot, top) = match &self.wall(opening.host)?.profile {
            Some(profile) => {
                let [foot, top] = profile.at(opening.along, wall.length(), wall.height());
                let base = wall.base_elevation;
                (base + foot, base + top)
            }
            None => (wall.base_elevation, wall.top_elevation),
        };
        Ok(opening.along - half >= -1e-6
            && opening.along + half <= wall.length() + 1e-6
            && bottom < top - MIN_SIZE
            && bottom + size.height > foot + MIN_SIZE)
    }

    fn validate_formulas(&self, instances: &[ElementId], all: bool) -> Result<()> {
        if all {
            for (family, _) in self.loaded_families() {
                self.check_family(family)?;
            }
        }
        // Those of a type alone have been checked already. Worked out once, as
        // it looks through the whole project.
        let varying = self.varying_families();
        if !varying.is_empty() {
            // Only one of those that are the same in all that matters.
            let mut checked = std::collections::HashSet::new();
            for &id in instances {
                if varying.contains(&self.family_of(id)?) {
                    let kind = self.type_of(id)?;
                    if checked.insert((kind, self.instance(id)?.own_values())) {
                        self.prisms(kind, Some(id), 200.0)?;
                    }
                }
            }
        }
        let driven: Vec<_> = self
            .user_parameters()
            .filter(|(_, p)| p.formula.is_some())
            .collect();
        let types = self
            .iter()
            .filter(|(_, r)| all && matches!(r, Record::Type(_)));
        for target in types.map(|(id, _)| id).chain(instances.iter().copied()) {
            let cache = RefCell::default();
            for (id, p) in &driven {
                if self.applies_to(p, target)? {
                    self.user_value(target, *id, &cache)?;
                }
            }
        }
        if all {
            let cache = RefCell::default();
            for (id, _) in self
                .others()
                .filter(|(_, r)| matches!(r, Record::Global(_)))
            {
                self.cached_global_value(id, &cache)?;
            }
        }
        Ok(())
    }
}

/// Shapes that some parameters are measured from, worked out only if needed.
pub(crate) struct Derived<'a> {
    doc: &'a Document,
    model: Option<&'a BuildingModel>,
    own: std::cell::OnceCell<BuildingModel>,
    /// Working out everything at once is quicker past a few elements.
    many: bool,
}

impl<'a> Derived<'a> {
    pub(crate) fn new(doc: &'a Document, model: Option<&'a BuildingModel>, many: bool) -> Self {
        Self {
            doc,
            model,
            own: std::cell::OnceCell::new(),
            many,
        }
    }

    fn model(&self) -> &BuildingModel {
        match self.model {
            Some(model) => model,
            None => self.own.get_or_init(|| BuildingModel::new(self.doc)),
        }
    }

    fn wall(&self, id: ElementId) -> Result<crate::WallShape> {
        if self.model.is_none() && !self.many {
            return self.doc.wall_shape(id);
        }
        let shape = self.model().walls().get(&id);
        shape.cloned().ok_or(Error::NotFound(id))
    }

    fn slab(&self, id: ElementId) -> Result<SlabShape> {
        match self.model.and_then(|m| m.slabs().get(&id)) {
            Some(slab) => Ok(slab.clone()),
            None => self.doc.slab_shape(id),
        }
    }

    fn part(&self, id: ElementId) -> Result<Option<crate::PartShape>> {
        let part = self.doc.part(id)?;
        if part.excluded {
            return Ok(None);
        }
        let (wall, slab) = (self.wall(part.host).ok(), self.slab(part.host).ok());
        Ok(self.doc.part_shape(id, part, wall.as_ref(), slab.as_ref()))
    }

    fn room(&self, id: ElementId) -> Result<&crate::RoomShape> {
        self.model().rooms().get(&id).ok_or(Error::NotFound(id))
    }
}

impl Record {
    /// Whether this record cannot exist without one of `ids`.
    pub(crate) fn depends_on(&self, ids: &BTreeSet<ElementId>) -> bool {
        match self {
            Self::Type(t) => ids.contains(&t.family),
            Self::Instance(i) => {
                ids.contains(&i.type_id)
                    || i.option.is_some_and(|o| ids.contains(&o))
                    || match &i.shape {
                        Shape::Level(_) | Shape::Grid(_) | Shape::Plane(_) | Shape::Scope(_) => {
                            false
                        }
                        Shape::Section(section) => {
                            matches!(section.of, Some(crate::Side::Section(of)) if ids.contains(&of))
                        }
                        Shape::Part(part) => ids.contains(&part.host),
                        Shape::Line(crate::ModelLine { plane, .. })
                        | Shape::Text(crate::ModelText { plane, .. }) => match plane {
                            crate::WorkPlane::Level(id) | crate::WorkPlane::Datum(id) => {
                                ids.contains(id)
                            }
                            _ => false,
                        },
                        Shape::Room(room) => {
                            let scheme = room.scheme.is_some_and(|s| ids.contains(&s));
                            ids.contains(&room.level) || scheme
                        }
                        Shape::Separator(separator) => {
                            let scheme = separator.scheme.is_some_and(|s| ids.contains(&s));
                            ids.contains(&separator.level) || scheme
                        }
                        Shape::Wall(w) => ids.contains(&w.base_level),
                        Shape::Component(c) => ids.contains(&c.level),
                        Shape::Opening(o) => ids.contains(&o.host) || ids.contains(&o.level),
                        Shape::Slab(s) => ids.contains(&s.level),
                        Shape::Shaft(s) => match s.through {
                            Some(through) => ids.contains(&through.host),
                            None => ids.contains(&s.level),
                        },
                        Shape::Stair(s) => ids.contains(&s.level),
                        Shape::Railing(s) => ids.contains(&s.level),
                        Shape::Run(r) => ids.contains(&r.level) || ids.contains(&r.system),
                        Shape::Site(s) => {
                            ids.contains(&s.level())
                                || s.terrain().is_some_and(|t| ids.contains(&t))
                        }
                        Shape::Structural(s) => {
                            let needs = [s.host(), s.level()];
                            needs.into_iter().flatten().any(|id| ids.contains(&id))
                        }
                        Shape::Dimension(d) => {
                            // One end alone measures nothing.
                            let left = d.references.iter();
                            let left = left.filter(|r| !ids.contains(&r.element)).count();
                            ids.contains(&d.view) || left < 2
                        }
                        Shape::Tag(t) => {
                            // It is still about the rest.
                            let mut about = i.shape.tag_hosts().into_iter();
                            ids.contains(&t.view) || about.all(|h| ids.contains(&h.of))
                        }
                        Shape::Note(n) => ids.contains(&n.view),
                        Shape::Drafting(d) => {
                            let section = match d.side {
                                Some(crate::Side::Section(id) | crate::Side::Sheet(id)) => Some(id),
                                _ => None,
                            };
                            let mut on = [d.view, section].into_iter().flatten();
                            on.any(|n| ids.contains(&n)) || d.kind.goes_with(ids)
                        }
                        Shape::Import(i) => ids.contains(&i.level),
                    }
            }
            Self::View(view) => {
                let needs = [
                    view.kind.scheme(),
                    view.only,
                    view.part_of,
                    Some(view.kind.level()),
                ];
                needs.into_iter().flatten().any(|id| ids.contains(&id))
            }
            Self::ColorScheme(scheme) => scheme.needs(|id| ids.contains(&id)),
            Self::DesignOption(option) => ids.contains(&option.set),
            Self::Circuit(circuit) => ids.contains(&circuit.panel),
            Self::Upright(u) => u.section().is_some_and(|id| ids.contains(&id)),
            Self::Monitor(m) => ids.contains(&m.link) || ids.contains(&m.copy),
            Self::Load(load) => ids.contains(&load.member) || ids.contains(&load.case),
            Self::Group(group) => ids.contains(&group.kind) || ids.contains(&group.level),
            Self::Parameter(p) => {
                matches!(&p.binding, Binding::Family(family) if ids.contains(family))
            }
            _ => false,
        }
    }
}

fn text_value(values: &Values, parameter: BuiltIn) -> Value {
    values
        .get(&parameter.into())
        .cloned()
        .unwrap_or_else(|| Value::Text(String::new()))
}

pub(crate) fn wrong_kind(id: ElementId, expected: &'static str) -> Error {
    Error::WrongKind { id, expected }
}

pub(crate) fn not_applicable(parameter: &str) -> Error {
    Error::NotApplicable {
        parameter: parameter.into(),
    }
}
