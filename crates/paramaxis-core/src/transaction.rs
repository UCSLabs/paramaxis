//! Every change to a document goes through a named transaction.
//!
//! Each method checks its input before writing anything, so a failed call
//! leaves the transaction as it was. Geometric consistency is checked once, on
//! commit, so intermediate states may be temporarily impossible.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::Arc;

use crate::WallJoin;
use crate::document::{Change, Step, not_applicable, wrong_kind};
use crate::formula::{Formula, Symbol, is_referable};
use crate::model::{
    Component, Design, Dimension, Family, FamilyType, GlobalParameter, Grid, Instance, Level,
    Opening, OpeningSize, Record, RefPlane, Room, Section, Separator, Shaft, Shape, Slab, Style,
    Tag, Values, View, ViewKind,
};
use crate::parameter::{Binding, UserParameter};
use crate::wall::Wall;
use crate::{
    Boundary, BuiltIn, Category, DataType, DeletionImpact, Document, ElementId, Error, FamilyKind,
    Line2, LocationLine, Loop, NewParameter, ObjectStyle, ParameterId, ParameterScope, Point2,
    Reference, Result, Schedule, TopConstraint, Value, WallExtent, WallPlacement, WallStructure,
};

/// Where to set a door or window.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningPlacement {
    pub type_id: ElementId,
    pub host: ElementId,
    pub level: ElementId,
    pub along: f64,
    pub sill: f64,
    pub opens_out: bool,
    pub hinge_far: bool,
}

/// An open change to a [`Document`]. Derefs to the document for reading.
///
/// Dropping it without [`commit`](Self::commit) rolls everything back.
#[derive(Debug)]
pub struct Transaction<'a> {
    doc: &'a mut Document,
    name: String,
    /// State of each touched record when the transaction began.
    before: BTreeMap<ElementId, Option<Arc<Record>>>,
}

impl Deref for Transaction<'_> {
    type Target = Document;

    fn deref(&self) -> &Document {
        self.doc
    }
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        for (id, record) in std::mem::take(&mut self.before) {
            self.doc.restore(id, record);
        }
    }
}

impl<'a> Transaction<'a> {
    pub(crate) fn new(doc: &'a mut Document, name: &str) -> Self {
        Self {
            doc,
            name: name.into(),
            before: BTreeMap::new(),
        }
    }

    /// Checks the result and adds it to the undo history, or rolls back.
    /// A transaction that changed nothing leaves no history.
    pub fn commit(mut self) -> Result<()> {
        self.settle_dimensions()?;
        self.settle_slabs()?;
        self.settle_lines()?;
        self.settle_dormers()?;
        let mut changes = vec![];
        for (id, before) in &self.before {
            let after = self.doc.records.get(id).cloned();
            if *before != after {
                changes.push(Change {
                    id: *id,
                    before: before.clone(),
                    after,
                });
            }
        }
        self.doc.check_ownership(&changes)?;
        if !self.doc.has_free_numbers() {
            return Err(Error::InUse(
                "every number for new elements, until this copy is synchronised".into(),
            ));
        }
        self.doc.validate(&changes)?;
        self.before.clear();
        if !changes.is_empty() {
            self.doc.redo.clear();
            self.doc.changed.extend(changes.iter().map(|c| c.id));
            let name = std::mem::take(&mut self.name);
            let id = self.doc.next_step;
            self.doc.next_step += 1;
            self.doc.undo.push(Step { id, name, changes });
        }
        Ok(())
    }

    /// What has been written to, with how it was before.
    pub(crate) fn touched(&self) -> impl Iterator<Item = (ElementId, Option<&Record>)> {
        self.before.iter().map(|(id, r)| (*id, r.as_deref()))
    }

    // ---- Recording ----

    pub(crate) fn write(&mut self, id: ElementId, record: Option<Record>) {
        let current = self.doc.records.get(&id).cloned();
        self.before.entry(id).or_insert(current);
        self.doc.restore(id, record.map(Arc::new));
    }

    /// A number for a record that is written later.
    pub(crate) fn new_number(&mut self) -> ElementId {
        self.doc.allocate()
    }

    pub(crate) fn add(&mut self, mut record: Record) -> ElementId {
        // Everything new comes by here, copies among them, and it is not what
        // another program knows by the same identifier.
        if let Record::Instance(i) = &mut record
            && let Some(received) = &mut i.received
        {
            received.for_copy();
        }
        let id = self.doc.allocate();
        self.write(id, Some(record));
        id
    }

    fn update_type(&mut self, id: ElementId, edit: impl FnOnce(&mut FamilyType)) -> Result<()> {
        let mut record = self.type_record(id)?.clone();
        edit(&mut record);
        self.write(id, Some(Record::Type(record)));
        Ok(())
    }

    pub(crate) fn update_instance(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Instance),
    ) -> Result<()> {
        let mut record = self.instance(id)?.clone();
        edit(&mut record);
        self.write(id, Some(Record::Instance(record)));
        Ok(())
    }

    pub(crate) fn update_wall(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Wall),
    ) -> Result<()> {
        let mut wall = self.wall(id)?.clone();
        edit(&mut wall);
        self.update_instance(id, |i| i.shape = Shape::Wall(wall))
    }

    pub(crate) fn update_level(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Level),
    ) -> Result<()> {
        let mut level = self.level(id)?.clone();
        edit(&mut level);
        self.update_instance(id, |i| i.shape = Shape::Level(level))
    }

    // ---- Materials and object styles ----

    pub fn add_material(&mut self, name: &str) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Material(_)))?;
        Ok(self.add(Record::Material(crate::Material::named(name))))
    }

    /// Adds a user subcategory drawn as usual.
    pub fn add_subcategory(&mut self, category: Category, name: &str) -> Result<ElementId> {
        self.check_unique(
            name,
            None,
            |r| matches!(r, Record::Style(s) if s.category == category && s.subcategory.is_some()),
        )?;
        Ok(self.add(Record::Style(Style {
            category,
            subcategory: Some(name.into()),
            built_in: false,
            style: ObjectStyle::default(),
        })))
    }

    pub fn set_object_style(
        &mut self,
        category: Category,
        subcategory: Option<&str>,
        style: ObjectStyle,
    ) -> Result<()> {
        style.validate(category)?;
        self.check_graphics(&style.graphics)?;
        self.check_material(style.material)?;
        let Some((id, current)) = self.style(category, subcategory) else {
            return Err(Error::InvalidName(subcategory.unwrap_or_default().into()));
        };
        let updated = Style {
            style,
            ..current.clone()
        };
        self.write(id, Some(Record::Style(updated)));
        Ok(())
    }

    // ---- Families and types ----

    /// Loads an externally authored family, with no types yet.
    pub fn load_family(&mut self, name: &str, category: Category) -> Result<ElementId> {
        if category.is_system() {
            return Err(Error::Locked(format!(
                "{} are system families, which cannot be loaded",
                category.name()
            )));
        }
        self.add_family(name, category, FamilyKind::Loadable)
    }

    /// Adds a door or window family that looks a certain way.
    pub fn load_design(&mut self, name: &str, design: Design) -> Result<ElementId> {
        let id = self.load_family(name, design.category())?;
        let mut family = self.family_record(id)?.clone();
        family.design = Some(design);
        self.write(id, Some(Record::Family(family)));
        Ok(id)
    }

    /// Makes a door or window family look another way, where it has no parts and
    /// no lines of its own for that.
    pub fn set_design(&mut self, id: ElementId, design: Design) -> Result<()> {
        let mut family = self.family_record(id)?.clone();
        if family.kind != FamilyKind::Loadable || design.category() != family.category {
            return Err(Error::InvalidValue(format!(
                "{:?} cannot look like a {}",
                family.name,
                design.name().to_lowercase()
            )));
        }
        family.design = Some(design);
        self.write(id, Some(Record::Family(family)));
        Ok(())
    }

    /// Creates a one-off family inside the project. Returns the family and its only type.
    pub fn create_in_place_family(
        &mut self,
        name: &str,
        category: Category,
    ) -> Result<(ElementId, ElementId)> {
        if category.kind() != crate::CategoryKind::Model {
            return Err(Error::InvalidValue(
                "in-place families need a model category".into(),
            ));
        }
        let family = self.add_family(name, category, FamilyKind::InPlace)?;
        let only_type = self.add(new_type(family, name, None));
        Ok((family, only_type))
    }

    fn add_family(
        &mut self,
        name: &str,
        category: Category,
        kind: FamilyKind,
    ) -> Result<ElementId> {
        self.check_unique(
            name,
            None,
            |r| matches!(r, Record::Family(f) if f.category == category),
        )?;
        Ok(self.add(Record::Family(Family {
            name: name.into(),
            category,
            kind,
            design: None,
            solids: vec![],
            planes: vec![],
        })))
    }

    /// Adds a type to a loadable family. System types are made by duplicating one.
    /// Door and window types start at a common size, set by their Width and Height.
    pub fn create_type(&mut self, family: ElementId, name: &str) -> Result<ElementId> {
        let record = self.family_record(family)?;
        if record.kind != FamilyKind::Loadable {
            return Err(Error::Locked(format!("family {:?}", record.name)));
        }
        let category = record.category;
        self.check_type_name(family, name, None)?;
        let mut record = new_type(family, name, None);
        if let Record::Type(t) = &mut record {
            t.size = default_size(category);
        }
        Ok(self.add(record))
    }

    /// Copies a type, with all its parameter values, under a new name.
    pub fn duplicate_type(&mut self, source: ElementId, name: &str) -> Result<ElementId> {
        let mut copy = self.type_record(source)?.clone();
        if self.family_kind(copy.family)? == FamilyKind::InPlace {
            return Err(Error::Locked("an in-place family's single type".into()));
        }
        self.check_type_name(copy.family, name, None)?;
        copy.name = name.into();
        Ok(self.add(Record::Type(copy)))
    }

    /// Renames a type, level, grid, section, loaded family or material.
    pub fn rename(&mut self, id: ElementId, name: &str) -> Result<()> {
        let mut record = self.record(id)?.clone();
        match &mut record {
            Record::Type(t) => {
                self.check_type_name(t.family, name, Some(id))?;
                t.name = name.into();
            }
            Record::Family(f) if f.kind == FamilyKind::System => {
                return Err(Error::Locked(format!("system family {:?}", f.name)));
            }
            Record::Family(f) => {
                let category = f.category;
                self.check_unique(
                    name,
                    Some(id),
                    |r| matches!(r, Record::Family(f) if f.category == category),
                )?;
                f.name = name.into();
            }
            Record::Material(current) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Material(_)))?;
                current.name = name.into();
            }
            Record::Instance(i) if i.shape.name().is_some() => {
                self.check_unique(name, Some(id), same_kind(&i.shape))?;
                i.shape.set_name(name);
            }
            Record::View(view) => {
                self.check_view_name(view.kind, name, Some(id))?;
                view.name = Some(name.into());
            }
            Record::Template(template) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Template(_)))?;
                template.name = name.into();
            }
            Record::Parameter(_) => {
                let new = crate::ProjectParameter {
                    name: name.into(),
                    ..self.project_parameter(id)?
                };
                return self.edit_project_parameter(id, new);
            }
            Record::Global(_) => return self.rename_global(id, name),
            Record::Phase(phase) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Phase(_)))?;
                phase.name = name.into();
            }
            Record::System(system) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::System(_)))?;
                system.name = name.into();
            }
            Record::LinePattern(pattern) => {
                let mut pattern = pattern.clone();
                pattern.name = name.into();
                return self.set_line_pattern(id, pattern);
            }
            Record::PhaseFilter(filter) => {
                let mut filter = filter.clone();
                filter.name = name.into();
                return self.set_phase_filter(id, filter);
            }
            Record::LoadCase(case) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::LoadCase(_)))?;
                case.name = name.into();
            }
            Record::Combination(combination) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Combination(_)))?;
                combination.name = name.into();
            }
            Record::Workset(workset) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Workset(_)))?;
                workset.name = name.into();
            }
            Record::OptionSet(set) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::OptionSet(_)))?;
                set.name = name.into();
            }
            Record::DesignOption(option) => {
                let set = option.set;
                self.check_unique(
                    name,
                    Some(id),
                    |r| matches!(r, Record::DesignOption(o) if o.set == set),
                )?;
                option.name = name.into();
            }
            Record::Upright(view) if view.name.is_some() => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Upright(_)))?;
                view.name = Some(name.into());
            }
            Record::AreaScheme(current) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::AreaScheme(_)))?;
                *current = name.into();
            }
            Record::ColorScheme(scheme) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::ColorScheme(_)))?;
                scheme.name = name.into();
            }
            Record::GroupKind(current) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::GroupKind(_)))?;
                *current = name.into();
            }
            Record::Style(s) if s.built_in => {
                return Err(Error::Locked("a built-in object style".into()));
            }
            Record::Style(style) if style.subcategory.is_some() => {
                let category = style.category;
                self.check_unique(
                    name,
                    Some(id),
                    |r| matches!(r, Record::Style(s) if s.category == category && s.subcategory.is_some()),
                )?;
                let was = style.subcategory.replace(name.into());
                let was = was.unwrap_or_default();
                // The parts of families that are drawn as it still are.
                let of =
                    |f: &&Family| f.category == category && f.solids.iter().any(|s| s.part == was);
                let families: Vec<_> = self
                    .others()
                    .filter_map(|(id, r)| match r {
                        Record::Family(f) if of(&f) => Some((id, f.clone())),
                        _ => None,
                    })
                    .collect();
                for (family, mut f) in families {
                    for solid in f.solids.iter_mut().filter(|s| s.part == was) {
                        solid.part = name.into();
                    }
                    self.write(family, Some(Record::Family(f)));
                }
            }
            Record::Assembly(assembly) => {
                self.check_unique(name, Some(id), |r| matches!(r, Record::Assembly(_)))?;
                assembly.name = name.into();
            }
            _ => return Err(wrong_kind(id, "element with a name of its own")),
        }
        self.write(id, Some(record));
        Ok(())
    }

    /// Switches an instance to another type of the same category. Values of
    /// family parameters that the new family lacks are dropped.
    pub fn change_type(&mut self, instance: ElementId, type_id: ElementId) -> Result<()> {
        let new = self.type_record(type_id)?;
        let old = self.type_record(self.type_of(instance)?)?;
        let (new_family, old_family) = (new.family, old.family);
        if self.category(type_id)? != self.category(instance)?
            || new.structure.is_some() != old.structure.is_some()
        {
            return Err(wrong_kind(type_id, "compatible type"));
        }
        let mut record = self.instance(instance)?.clone();
        if record.type_id == type_id {
            return Ok(());
        }
        self.check_in_place_is_free(type_id)?;
        record.type_id = type_id;
        if let Shape::Drafting(drafting) = &mut record.shape {
            drafting.kind.set_item(type_id);
        }
        if new_family != old_family {
            record.values.retain(|p, _| match p {
                ParameterId::User(id) => !self
                    .user_parameter(*id)
                    .is_ok_and(|p| p.binding == Binding::Family(old_family)),
                ParameterId::BuiltIn(_) => true,
            });
        }
        self.write(instance, Some(Record::Instance(record)));
        Ok(())
    }

    fn check_in_place_is_free(&self, type_id: ElementId) -> Result<()> {
        if self.family_kind(self.family_of(type_id)?)? == FamilyKind::InPlace
            && !self.instances_of(type_id).is_empty()
        {
            return Err(Error::Locked("an in-place family's single instance".into()));
        }
        Ok(())
    }

    /// Replaces the layers of a wall, floor, roof or ceiling type. Everything
    /// of the type follows.
    pub fn set_structure(&mut self, type_id: ElementId, structure: WallStructure) -> Result<()> {
        self.structure(type_id)?;
        let layers = [structure.exterior(), structure.core(), structure.interior()];
        for layer in layers.into_iter().flatten() {
            self.check_material(layer.material)?;
        }
        self.update_type(type_id, |t| t.structure = Some(structure))
    }

    // ---- Levels ----

    /// Adds a level. Without a name, the latest level's name is incremented.
    pub fn create_level(&mut self, name: Option<&str>, elevation: f64) -> Result<ElementId> {
        check_finite(elevation, "elevation")?;
        let name = match name {
            Some(name) => name.to_string(),
            None => self.next_name(&Shape::Level(Level::new(String::new(), elevation))),
        };
        let shape = Shape::Level(Level::new(name, elevation));
        let level = self.add_named(Category::Levels, shape)?;
        self.add_plans(level);
        Ok(level)
    }

    /// Gives a level its floor plan and ceiling plan.
    pub(crate) fn add_plans(&mut self, level: ElementId) {
        for kind in [
            ViewKind::FloorPlan { level },
            ViewKind::CeilingPlan { level },
        ] {
            self.add(Record::View(View::new(kind)));
        }
    }

    /// Cuts a hole through every floor, ceiling and roof from `base_offset`
    /// above a level up to `top`.
    pub fn create_shaft(
        &mut self,
        level: ElementId,
        base_offset: f64,
        top: TopConstraint,
        boundary: impl Into<Boundary>,
    ) -> Result<ElementId> {
        let boundary = boundary.into();
        self.level(level)?;
        check_finite(base_offset, "base offset")?;
        self.check_top(top)?;
        boundary.check_edges()?;
        let shape = Shape::Shaft(Shaft {
            level,
            base_offset,
            top,
            loops: boundary.loops,
            bulges: boundary.bulges,
            through: None,
            dormer: None,
            walls: vec![],
        });
        self.add_to(Category::Shafts, shape)
    }

    /// Cuts a hole through one floor, ceiling, roof or soffit. The outline is
    /// where it comes out on top.
    pub fn create_opening_through(
        &mut self,
        through: crate::Through,
        boundary: impl Into<Boundary>,
    ) -> Result<ElementId> {
        let boundary = boundary.into();
        let level = self.slab(through.host)?.level;
        boundary.check_edges()?;
        self.check_through(through, &boundary.loops, &boundary.bulges)?;
        let shape = Shape::Shaft(Shaft {
            level,
            base_offset: 0.0,
            top: TopConstraint::Unconnected { height: 1000.0 },
            loops: boundary.loops,
            bulges: boundary.bulges,
            through: Some(through),
            dormer: None,
            walls: vec![],
        });
        self.add_to(Category::Shafts, shape)
    }

    /// Cuts an opening in one thing square to its slope, or straight down.
    fn set_square(&mut self, opening: ElementId, is_square: bool) -> Result<()> {
        let shaft = self.shaft(opening)?.clone();
        let Some(through) = shaft.through else {
            return Err(Error::InvalidValue("shafts go straight up".into()));
        };
        let through = crate::Through {
            is_square,
            ..through
        };
        self.check_through(through, &shaft.loops, &shaft.bulges)?;
        self.update_instance(opening, |i| {
            if let Shape::Shaft(shaft) = &mut i.shape {
                shaft.through = Some(through);
            }
        })
    }

    pub fn set_shaft_boundary(
        &mut self,
        shaft: ElementId,
        boundary: impl Into<Boundary>,
    ) -> Result<()> {
        let boundary = boundary.into();
        let through = self.shaft(shaft)?.through;
        boundary.check_edges()?;
        if let Some(through) = through {
            self.check_through(through, &boundary.loops, &boundary.bulges)?;
        }
        self.update_instance(shaft, |i| {
            if let Shape::Shaft(shaft) = &mut i.shape {
                // One that is drawn by hand no longer follows a dormer.
                if (&shaft.loops, &shaft.bulges) != (&boundary.loops, &boundary.bulges) {
                    shaft.dormer = None;
                }
                if (&shaft.loops, &shaft.bulges) != (&boundary.loops, &boundary.bulges) {
                    shaft.walls.clear();
                }
                shaft.loops = boundary.loops;
                shaft.bulges = boundary.bulges;
            }
        })
    }

    pub(crate) fn update_shaft(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Shaft),
    ) -> Result<()> {
        let mut shaft = self.shaft(id)?.clone();
        edit(&mut shaft);
        self.update_instance(id, |i| i.shape = Shape::Shaft(shaft))
    }

    /// Adds an element that is known by its name, which must be unused.
    pub(crate) fn add_named(&mut self, category: Category, shape: Shape) -> Result<ElementId> {
        let name = shape.name().unwrap_or_default().to_string();
        self.check_unique(&name, None, same_kind(&shape))?;
        self.add_to(category, shape)
    }

    /// Adds an element to the phase and the option being worked in.
    pub(crate) fn add_new(
        &mut self,
        type_id: ElementId,
        shape: Shape,
        values: Values,
    ) -> ElementId {
        let phased = crate::phase::is_phased(&shape);
        let (created, option) = match phased {
            true => (self.working_phase(), self.active_option()),
            false => (None, None),
        };
        let workset = match crate::sharing::is_shared(&shape) {
            true => self.working_workset(),
            false => None,
        };
        self.add(Record::Instance(Instance {
            type_id,
            shape,
            created,
            demolished: None,
            option,
            workset,
            line_style: None,
            pinned: false,
            values,
            received: None,
        }))
    }

    pub(crate) fn add_instance(&mut self, type_id: ElementId, shape: Shape) -> ElementId {
        self.add_new(type_id, shape, Values::new())
    }

    /// Adds an element of a built-in family, with its first type.
    pub(crate) fn add_to(&mut self, category: Category, shape: Shape) -> Result<ElementId> {
        let family = self.system_family(category);
        let types = family.map(|f| self.types_of(f)).unwrap_or_default();
        let type_id = *types
            .first()
            .ok_or(Error::InUse("a built-in family".into()))?;
        Ok(self.add_new(type_id, shape, Values::new()))
    }

    /// The next unused name for an element like `shape`, following on from the
    /// last one made.
    pub(crate) fn next_name(&self, shape: &Shape) -> String {
        if let Shape::Section(Section { mark: Some(at), .. }) = shape {
            return self.elevation_name(*at);
        }
        let is_alike = same_kind(shape);
        let taken: Vec<&str> = self
            .iter()
            .filter(|(_, r)| is_alike(r))
            .filter_map(|(id, _)| self.name(id).ok())
            .collect();
        // Callouts are named after what they are of, and elevations by number.
        let is_plain = |id| {
            let is_other = self.is_side_callout(id) || self.is_drafting_view(id);
            // Nor does a copy say how the numbers go on.
            let is_other = is_other || self.name(id).is_ok_and(|n| n.ends_with(')'));
            !is_other && self.elevation_mark(id).is_none()
        };
        let last = self.iter().filter(|(id, r)| is_alike(r) && is_plain(*id));
        let last = last.filter_map(|(id, _)| self.name(id).ok()).last();
        let first = match shape {
            Shape::Level(_) => "L0",
            Shape::Section(_) => "Section 0",
            Shape::Plane(_) => "Plane 0",
            Shape::Scope(_) => "Scope Box 0",
            _ => "0",
        };
        // Only grids run through the alphabet: a level after GF is not GG.
        let letters = matches!(shape, Shape::Grid(_));
        let mut name = increment(last.unwrap_or(first), letters);
        while taken.contains(&name.as_str()) {
            name = increment(&name, letters);
        }
        name
    }

    /// Adds a grid line. Without a name, it follows on from the last one.
    pub fn create_grid(&mut self, name: Option<&str>, line: Line2) -> Result<ElementId> {
        self.create_jointed_grid(name, &[line])
    }

    /// Adds a grid of several lines and arcs, each from the end of the last.
    pub fn create_jointed_grid(
        &mut self,
        name: Option<&str>,
        parts: &[Line2],
    ) -> Result<ElementId> {
        check_jointed(parts)?;
        let mut shape = Shape::Grid(Grid {
            name: String::new(),
            line: parts[0],
            bubbles: Grid::usual(),
            elbows: [0.0; 2],
            more: parts[1..].to_vec(),
            scope_box: None,
        });
        let name = name.map_or_else(|| self.next_name(&shape), String::from);
        shape.set_name(&name);
        self.add_named(Category::Grids, shape)
    }

    /// Adds an upright plane through `line`. Without a name, it is numbered.
    pub fn create_reference_plane(&mut self, name: Option<&str>, line: Line2) -> Result<ElementId> {
        check_straight(line)?;
        let mut shape = Shape::Plane(RefPlane {
            name: String::new(),
            line,
            heights: None,
        });
        let name = name.map_or_else(|| self.next_name(&shape), String::from);
        shape.set_name(&name);
        self.add_named(Category::ReferencePlanes, shape)
    }

    /// Adds a plane that is level, or slopes one way only: along `line`, from
    /// one height at its start to another at its end.
    pub fn create_sloping_plane(
        &mut self,
        name: Option<&str>,
        line: Line2,
        heights: [f64; 2],
    ) -> Result<ElementId> {
        for height in heights {
            check_finite(height, "height")?;
        }
        let plane = self.create_reference_plane(name, line)?;
        self.update_instance(plane, |i| {
            if let Shape::Plane(plane) = &mut i.shape {
                plane.heights = Some(heights);
            }
        })?;
        Ok(plane)
    }

    /// Puts a level reference plane at another height.
    fn move_plane_to(&mut self, id: ElementId, height: f64) -> Result<()> {
        check_finite(height, "height")?;
        self.update_instance(id, |i| {
            if let Shape::Plane(plane) = &mut i.shape {
                plane.heights = Some([height; 2]);
            }
        })
    }

    /// Adds a section looking to the left of `line`, as far as `depth` beyond it.
    pub fn create_section(&mut self, line: Line2, depth: f64) -> Result<ElementId> {
        check_straight(line)?;
        check_depth(depth)?;
        let mut shape = Shape::Section(Section {
            name: String::new(),
            line,
            depth,
            jogs: vec![],
            of: None,
            mark: None,
            level: None,
            blank: false,
            legend: false,
            is_copy: false,
        });
        let name = self.next_name(&shape);
        shape.set_name(&name);
        self.add_named(Category::Sections, shape)
    }

    /// Adds a room to whatever region is round a point. Its number follows on
    /// from the last one's.
    pub fn create_room(&mut self, level: ElementId, position: Point2) -> Result<ElementId> {
        self.create_space(level, None, position)
    }

    /// As for a room, but given a scheme, an area of it.
    pub fn create_space(
        &mut self,
        level: ElementId,
        scheme: Option<ElementId>,
        position: Point2,
    ) -> Result<ElementId> {
        scheme.map_or(Ok(()), |s| self.area_scheme(s))?;
        let (category, name) = match scheme {
            Some(_) => (Category::Areas, "Area"),
            None => (Category::Rooms, "Room"),
        };
        self.level(level)?;
        check_points(&[position])?;
        let shape = Shape::Room(Room {
            name: name.into(),
            number: self.next_room_number(scheme.is_some()),
            level,
            position,
            base_offset: 0.0,
            limit_offset: 2700.0,
            upper: None,
            scheme,
        });
        self.add_to(category, shape)
    }

    /// Adds a line that bounds rooms on a level as a wall would.
    pub fn create_separator(&mut self, level: ElementId, line: Line2) -> Result<ElementId> {
        self.create_boundary(level, None, line)
    }

    /// As for a room separator, but given a scheme, a boundary of its areas.
    pub fn create_boundary(
        &mut self,
        level: ElementId,
        scheme: Option<ElementId>,
        line: Line2,
    ) -> Result<ElementId> {
        scheme.map_or(Ok(()), |s| self.area_scheme(s))?;
        self.level(level)?;
        check_straight(line)?;
        let shape = Shape::Separator(Separator {
            level,
            line,
            scheme,
            walls: Default::default(),
        });
        let category = match scheme {
            Some(_) => Category::AreaBoundaries,
            None => Category::RoomSeparation,
        };
        self.add_to(category, shape)
    }

    /// Adds a plan of the areas on a level, with boundaries along `outline`.
    pub fn create_area_plan(
        &mut self,
        level: ElementId,
        scheme: ElementId,
        outline: &[Loop],
    ) -> Result<ElementId> {
        self.level(level)?;
        self.area_scheme(scheme)?;
        let kind = ViewKind::AreaPlan { level, scheme };
        if self.view_of(kind).is_some() {
            return Err(Error::DuplicateName(format!(
                "{} area plan of {}",
                self.name(scheme)?,
                self.name(level)?
            )));
        }
        for line in outline.iter().flat_map(|l| crate::slab::edges(l)) {
            self.create_boundary(level, Some(scheme), line)?;
        }
        Ok(self.add(Record::View(View::new(kind))))
    }

    /// Adds a string of dimensions to a view, with its line through a point.
    pub fn create_dimension(
        &mut self,
        view: ElementId,
        references: Vec<Reference>,
        at: Point2,
    ) -> Result<ElementId> {
        self.view_kind(view)?;
        check_points(&[at])?;
        if self.measure(&references, at, None).is_none() {
            return Err(Error::InvalidValue(
                "a dimension needs two parallel things to measure between".into(),
            ));
        }
        let view = self.whole_view(view);
        let shape = Shape::Dimension(Dimension {
            view,
            references,
            at,
            locks: vec![],
            equal: false,
            says_equal: false,
        });
        match self.next_dimension_type() {
            Some(kind) => Ok(self.add_new(kind, shape, Values::new())),
            None => self.add_to(Category::Dimensions, shape),
        }
    }

    pub fn create_tag(
        &mut self,
        view: ElementId,
        target: ElementId,
        at: Point2,
        leader: bool,
    ) -> Result<ElementId> {
        self.view_kind(view)?;
        self.instance(target)?;
        check_points(&[at])?;
        let view = self.whole_view(view);
        let shape = Shape::Tag(Tag {
            view,
            target,
            at,
            leader,
            turn: Default::default(),
            line: Default::default(),
            also: vec![],
        });
        let kind = self.tag_type_for(target);
        match kind {
            Some(kind) => Ok(self.add_new(kind, shape, Values::new())),
            None => self.add_to(Category::Tags, shape),
        }
    }

    /// Gives one view everything that is written in another.
    pub(crate) fn copy_annotations(&mut self, from: ElementId, to: ElementId) {
        let revisions = self.revisions();
        let copies: Vec<_> = self
            .instances()
            .filter_map(|(_, i)| {
                let mut copy = i.clone();
                if let Shape::Drafting(d) = &mut copy.shape {
                    // It is in the other already.
                    let there = matches!(
                        d.kind,
                        crate::Draft::Matchline {
                            everywhere: true,
                            ..
                        }
                    );
                    if d.view != Some(from) || there {
                        return None;
                    }
                    d.view = Some(to);
                    d.kind.reopen(&revisions);
                    copy.values = i.values.clone();
                    return Some(copy);
                }
                let view = match &mut copy.shape {
                    Shape::Dimension(d) => {
                        // The one it is copied from holds them already.
                        d.locks.clear();
                        d.equal = false;
                        &mut d.view
                    }
                    Shape::Tag(t) => &mut t.view,
                    Shape::Note(n) => &mut n.view,
                    _ => return None,
                };
                if *view != from {
                    return None;
                }
                *view = to;
                Some(copy)
            })
            .collect();
        for copy in copies {
            self.add(Record::Instance(copy));
        }
    }

    /// The next unused mark for a category, counting up from 1.
    fn next_mark(&self, category: Category) -> String {
        let types: BTreeSet<_> = self.types_in(category).into_iter().collect();
        let marks = self.instances().filter(|(_, i)| types.contains(&i.type_id));
        let marks = marks.filter_map(|(_, i)| match i.values.get(&BuiltIn::Mark.into()) {
            Some(Value::Text(mark)) => mark.parse::<u64>().ok(),
            _ => None,
        });
        (marks.max().unwrap_or(0) + 1).to_string()
    }

    /// Colours the rooms or areas in a view by a parameter of theirs.
    pub fn set_view_color(&mut self, view: ElementId, by: Option<ParameterId>) -> Result<()> {
        if let Some(ParameterId::User(id)) = by {
            self.user_parameter(id)?;
        }
        self.update_view(view, |v| (v.color_by, v.color_scheme) = (by, None))
    }

    pub(crate) fn next_room_number(&self, areas: bool) -> String {
        let rooms = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Room(room) if room.scheme.is_some() == areas => Some(room.number.as_str()),
            _ => None,
        });
        let taken: Vec<&str> = rooms.collect();
        let mut number = increment(taken.last().copied().unwrap_or("0"), false);
        while taken.contains(&number.as_str()) {
            number = increment(&number, false);
        }
        number
    }

    pub fn create_schedule(&mut self, schedule: Schedule) -> Result<ElementId> {
        self.check_unique(&schedule.name, None, |r| r.as_schedule().is_some())?;
        schedule.check(self)?;
        self.check_calculations(&schedule)?;
        Ok(self.add(Record::Schedule(schedule)))
    }

    /// Replaces a schedule's settings.
    pub fn set_schedule(&mut self, id: ElementId, mut schedule: Schedule) -> Result<()> {
        let old = self.schedule(id)?.clone();
        self.follow_headings(&old, &mut schedule)?;
        self.check_unique(&schedule.name, Some(id), |r| r.as_schedule().is_some())?;
        schedule.check(self)?;
        self.check_calculations(&schedule)?;
        self.write(id, Some(Record::Schedule(schedule)));
        Ok(())
    }

    /// Turns a section to look the other way.
    pub fn flip_section(&mut self, id: ElementId) -> Result<()> {
        let mut section = self.cutting(id)?.clone();
        section.turn(true);
        section.line = Line2::new(section.line.end, section.line.start);
        self.put_section(id, section)
    }

    /// Moves a level, and with it everything constrained to it.
    pub fn move_level(&mut self, level: ElementId, elevation: f64) -> Result<()> {
        check_finite(elevation, "elevation")?;
        self.check_unpinned([&level])?;
        self.update_level(level, |l| l.elevation = elevation)
    }

    // ---- Instances ----

    /// Places a loadable or in-place family instance at an offset from a level.
    pub fn place_component(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        offset: f64,
        position: Point2,
    ) -> Result<ElementId> {
        self.level(level)?;
        check_finite(offset, "offset")?;
        check_points(&[position])?;
        if self.family_kind(self.type_record(type_id)?.family)? == FamilyKind::System {
            return Err(wrong_kind(type_id, "loadable or in-place type"));
        }
        if self.type_record(type_id)?.size.is_some() {
            return Err(wrong_kind(type_id, "type that stands by itself"));
        }
        if self.category(type_id)?.is_for_drawings() {
            return Err(wrong_kind(
                type_id,
                "type for the model rather than for drawings",
            ));
        }
        self.check_in_place_is_free(type_id)?;
        Ok(self.add_new(
            type_id,
            Shape::Component(Component {
                level,
                offset,
                position,
                rotation: 0.0,
                mirrored: false,
            }),
            Values::new(),
        ))
    }

    /// Sets a door or window into a wall. `along` is how far its middle is
    /// from the start of the wall's location line.
    pub fn place_opening(&mut self, placement: &OpeningPlacement) -> Result<ElementId> {
        let p = placement;
        self.opening_size(p.type_id)?;
        self.wall(p.host)?;
        self.level(p.level)?;
        check_finite(p.along, "position")?;
        check_finite(p.sill, "sill height")?;
        let mark = self.next_mark(self.category(p.type_id)?);
        Ok(self.add_new(
            p.type_id,
            Shape::Opening(Opening {
                host: p.host,
                level: p.level,
                along: p.along,
                sill: p.sill,
                opens_out: p.opens_out,
                hinge_far: p.hinge_far,
                size: None,
            }),
            Values::from([(BuiltIn::Mark.into(), Value::Text(mark))]),
        ))
    }

    /// Cuts a plain rectangular opening in a wall. `along` is how far its
    /// middle is from the start of the wall, and `sill` its height above the level.
    pub fn create_wall_opening(
        &mut self,
        host: ElementId,
        level: ElementId,
        along: f64,
        sill: f64,
        [width, height]: [f64; 2],
    ) -> Result<ElementId> {
        self.wall(host)?;
        self.level(level)?;
        check_finite(along, "position")?;
        check_finite(sill, "sill height")?;
        check_size(width, "width")?;
        check_size(height, "height")?;
        let shape = Shape::Opening(Opening {
            host,
            level,
            along,
            sill,
            opens_out: false,
            hinge_far: false,
            size: Some(OpeningSize { width, height }),
        });
        self.add_to(Category::WallOpenings, shape)
    }

    /// Adds a floor, ceiling or roof. `offset` is the height above the
    /// level of a floor's top, or of the underside of the others.
    pub fn create_slab(
        &mut self,
        type_id: ElementId,
        level: ElementId,
        offset: f64,
        boundary: impl Into<Boundary>,
    ) -> Result<ElementId> {
        self.structure(type_id)?;
        let category = self.category(type_id)?;
        if !category.is_slab() {
            return Err(wrong_kind(type_id, "floor, roof or ceiling type"));
        }
        self.level(level)?;
        check_finite(offset, "offset")?;
        let boundary = boundary.into();
        boundary.check(category)?;
        Ok(self.add_new(
            type_id,
            Shape::Slab(Slab {
                level,
                offset,
                loops: boundary.loops,
                slopes: boundary.slopes,
                bulges: boundary.bulges,
                profile: boundary.profile,
                walls: vec![],
                pattern: Default::default(),
                span: Default::default(),
                joined: None,
                rafters: Default::default(),
            }),
            Values::new(),
        ))
    }

    /// Replaces the boundary of a floor, ceiling or roof.
    pub fn set_slab_boundary(
        &mut self,
        slab: ElementId,
        boundary: impl Into<Boundary>,
    ) -> Result<()> {
        let boundary = boundary.into();
        boundary.check(self.category(slab)?)?;
        self.follow_edges(slab, &boundary)?;
        self.update_slab(slab, |s| {
            s.loops = boundary.loops;
            s.slopes = boundary.slopes;
            s.bulges = boundary.bulges;
            s.profile = boundary.profile;
            s.walls.clear();
        })
    }

    /// Makes a wall's top follow the underside of a roof, floor or ceiling
    /// wherever it passes beneath, or go back to its own height.
    pub fn attach_top(&mut self, wall: ElementId, to: Option<ElementId>) -> Result<()> {
        if let Some(to) = to {
            self.slab(to)?;
        }
        self.update_wall(wall, |w| w.attached = to)
    }

    /// Makes a wall's foot follow the top of a roof, floor or ceiling wherever
    /// that is in line with it, or the ground, or go back to its own base. What
    /// is below such a roof is left out, and the wall goes down to one that is
    /// lower.
    pub fn attach_base(&mut self, wall: ElementId, to: Option<ElementId>) -> Result<()> {
        if let Some(to) = to
            && self.slab(to).is_err()
            && self.ground_slab(to).is_none()
        {
            let why = "a wall stands on a roof, a floor, a ceiling or the ground";
            return Err(Error::InvalidValue(why.into()));
        }
        self.update_wall(wall, |w| w.standing = to)
    }

    /// Moves a floor, ceiling or flat roof up or down.
    pub fn set_slab_offset(&mut self, slab: ElementId, offset: f64) -> Result<()> {
        check_finite(offset, "offset")?;
        self.update_slab(slab, |s| s.offset = offset)
    }

    pub(crate) fn update_room(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Room),
    ) -> Result<()> {
        let mut room = self.room(id)?.clone();
        edit(&mut room);
        self.update_instance(id, |i| i.shape = Shape::Room(room))
    }

    pub(crate) fn update_slab(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Slab),
    ) -> Result<()> {
        let mut slab = self.slab(id)?.clone();
        edit(&mut slab);
        self.update_instance(id, |i| i.shape = Shape::Slab(slab))
    }

    pub(crate) fn update_opening(
        &mut self,
        id: ElementId,
        edit: impl FnOnce(&mut Opening),
    ) -> Result<()> {
        let mut opening = self.opening(id)?.clone();
        edit(&mut opening);
        self.update_instance(id, |i| i.shape = Shape::Opening(opening))
    }

    /// Turns a door or window to open on the other side of its wall.
    pub fn flip_facing(&mut self, opening: ElementId) -> Result<()> {
        self.update_opening(opening, |o| o.opens_out = !o.opens_out)
    }

    /// Moves a door's hinge to its other side.
    pub fn flip_hand(&mut self, opening: ElementId) -> Result<()> {
        self.update_opening(opening, |o| o.hinge_far = !o.hinge_far)
    }

    /// Draws one wall, straight or curved.
    pub fn create_wall(&mut self, p: &WallPlacement) -> Result<ElementId> {
        self.wall_structure(p.wall_type)?;
        self.level(p.level)?;
        check_line(p.line)?;
        check_finite(p.base_offset, "base offset")?;
        check_finite(p.top_offset, "top offset")?;
        check_finite(p.offset, "offset")?;

        let to_level = |level| TopConstraint::Level {
            level,
            offset: p.top_offset,
        };
        let (base_level, base_offset, top) = match p.extent {
            WallExtent::UpToLevel(level) => (p.level, p.base_offset, to_level(level)),
            WallExtent::DownToLevel(level) => (level, p.base_offset, to_level(p.level)),
            WallExtent::Up(height) => (
                p.level,
                p.base_offset,
                TopConstraint::Unconnected { height },
            ),
            WallExtent::Down(height) => (
                p.level,
                p.base_offset - height,
                TopConstraint::Unconnected { height },
            ),
        };
        self.level(base_level)?;
        self.check_top(top)?;
        if matches!(top, TopConstraint::Unconnected { .. }) && p.top_offset != 0.0 {
            return Err(Error::ReadOnly {
                parameter: BuiltIn::TopOffset.name().into(),
            });
        }

        let mut wall = Wall {
            slant: 0.0,
            line: p.line,
            location_line: p.location_line,
            flipped: p.flipped,
            base_level,
            base_offset,
            top,
            room_bounding: p.room_bounding,
            structural: p.structural,
            attached: None,
            standing: None,
            joins: match p.joins {
                true => [WallJoin::Miter; 2],
                false => [WallJoin::Free; 2],
            },
            through: BTreeSet::new(),
            glazing: None,
            profile: None,
        };
        wall.line = wall.towards_exterior(p.line, p.offset);
        Ok(self.add_new(p.wall_type, Shape::Wall(wall), Values::new()))
    }

    /// Moves a wall's location line.
    ///
    /// If the wall only grows or shrinks, doors and windows in it stay where
    /// they are. Otherwise they keep their distance from its start.
    pub fn set_wall_line(&mut self, wall: ElementId, line: Line2) -> Result<()> {
        check_line(line)?;
        self.check_unpinned([&wall])?;
        let old = self.wall(wall)?.line;
        self.update_wall(wall, |w| w.line = line)?;
        if let (Some((a, r)), Some((b, s))) = (old.circle(), line.circle()) {
            let same = Line2::new(a, b).length() < 1e-3 && (r - s).abs() < 1e-3;
            if !same || old.bulge.signum() != line.bulge.signum() {
                return Ok(());
            }
            return self.slide_openings(wall, old.distance_along(line.start));
        }
        if old.is_arc() || line.is_arc() {
            return Ok(());
        }
        let (dx, dy) = (old.end.x - old.start.x, old.end.y - old.start.y);
        let (sx, sy) = (line.start.x - old.start.x, line.start.y - old.start.y);
        let (ex, ey) = (line.end.x - old.start.x, line.end.y - old.start.y);
        let length = old.length();
        let strays = |x: f64, y: f64| (x * dy - y * dx).abs() / length > 1e-3;
        let reversed = (ex - sx) * dx + (ey - sy) * dy < 0.0;
        if strays(sx, sy) || strays(ex, ey) || reversed {
            return Ok(());
        }
        self.slide_openings(wall, (sx * dx + sy * dy) / length)
    }

    /// Keeps openings where they are after the start of their wall moves along it.
    fn slide_openings(&mut self, wall: ElementId, shift: f64) -> Result<()> {
        if shift != 0.0 {
            let hosted = self.openings().filter(|(_, o)| o.host == wall);
            for id in hosted.map(|(id, _)| id).collect::<Vec<_>>() {
                self.update_opening(id, |o| o.along -= shift)?;
            }
            self.regrid(wall, |g| g.shift(shift))?;
            self.reprofile(wall, |p| p.shift(shift))?;
        }
        Ok(())
    }

    /// Swaps a wall's exterior and interior sides about its location line.
    pub fn flip_wall(&mut self, wall: ElementId) -> Result<()> {
        self.update_wall(wall, |w| w.flipped = !w.flipped)
    }

    /// Chooses how the start (0) or the end (1) of a wall joins others.
    pub fn set_wall_join(&mut self, wall: ElementId, end: usize, join: WallJoin) -> Result<()> {
        if end > 1 {
            return Err(Error::InvalidValue("a wall has two ends".into()));
        }
        self.update_wall(wall, |w| w.joins[end] = join)
    }

    /// Has one of two walls that cross run through the other: `first` if that is
    /// given, or else whichever usually does.
    pub fn set_crossing(&mut self, walls: [ElementId; 2], first: Option<ElementId>) -> Result<()> {
        if first.is_some_and(|first| !walls.contains(&first)) {
            return Err(Error::InvalidValue("that is not one of the walls".into()));
        }
        for (wall, other) in [(walls[0], walls[1]), (walls[1], walls[0])] {
            self.update_wall(wall, |w| {
                w.through.remove(&other);
                if first == Some(wall) {
                    w.through.insert(other);
                }
            })?;
        }
        if first.is_some() && self.runs_through(walls) != first {
            let why = "that wall cannot run through the other, because of what it stands on, the roof over it or how it is built";
            return Err(Error::InvalidValue(why.into()));
        }
        Ok(())
    }

    /// Sets what the top of a wall or shaft follows.
    pub fn set_wall_top(&mut self, wall: ElementId, top: TopConstraint) -> Result<()> {
        self.top_of(wall)?;
        self.check_top(top)?;
        self.update_instance(wall, |i| match &mut i.shape {
            Shape::Wall(w) => w.top = top,
            Shape::Shaft(s) => s.top = top,
            Shape::Stair(s) => s.top = top,
            Shape::Structural(crate::structure::Structural::Post(p)) => p.top = top,
            _ => {}
        })
    }

    pub(crate) fn check_top(&self, top: TopConstraint) -> Result<()> {
        match top {
            TopConstraint::Level { level, offset } => {
                self.level(level)?;
                check_finite(offset, "top offset")
            }
            TopConstraint::Unconnected { height } if height.is_finite() && height > 0.0 => Ok(()),
            TopConstraint::Unconnected { .. } => {
                Err(Error::InvalidValue("wall height must be positive".into()))
            }
        }
    }

    /// Re-anchors the location line without moving the wall itself.
    pub fn set_location_line(&mut self, wall: ElementId, to: LocationLine) -> Result<()> {
        let structure = self.wall_structure(self.type_of(wall)?)?;
        let from = self.wall(wall)?.location_line;
        let shift = structure.location_offset(to) - structure.location_offset(from);
        self.update_wall(wall, |w| {
            w.line = w.towards_exterior(w.line, shift);
            w.location_line = to;
        })
    }

    // ---- Parameters ----

    /// Adds a project or shared parameter to every element of `categories`.
    pub fn add_project_parameter(
        &mut self,
        def: NewParameter,
        categories: &[Category],
    ) -> Result<ElementId> {
        if categories.is_empty() {
            return Err(Error::InvalidValue(
                "a project parameter needs at least one category".into(),
            ));
        }
        let binding = Binding::Categories(categories.iter().copied().collect());
        self.add_parameter(def, binding, None)
    }

    /// Adds a parameter to a loadable or in-place family.
    pub fn add_family_parameter(
        &mut self,
        family: ElementId,
        def: NewParameter,
        default: Value,
    ) -> Result<ElementId> {
        let record = self.family_record(family)?;
        if record.kind == FamilyKind::System {
            return Err(Error::Locked(format!("system family {:?}", record.name)));
        }
        if !is_referable(&def.name) {
            return Err(Error::InvalidName(def.name));
        }
        self.check_value(&default, def.data_type, &def.name)?;
        self.add_parameter(def, Binding::Family(family), Some(default))
    }

    fn add_parameter(
        &mut self,
        def: NewParameter,
        binding: Binding,
        default: Option<Value>,
    ) -> Result<ElementId> {
        self.check_parameter(&def, &binding, None)?;
        Ok(self.add(Record::Parameter(UserParameter {
            def,
            binding,
            default,
            formula: None,
        })))
    }

    /// Checks that nothing else that could be on the same element has the name.
    pub(crate) fn check_parameter(
        &self,
        def: &NewParameter,
        binding: &Binding,
        except: Option<ElementId>,
    ) -> Result<()> {
        check_name(&def.name)?;
        if def.about.chars().count() > crate::MOST_ABOUT || def.about.contains(['\n', '\r', '\t']) {
            return Err(Error::InvalidValue(format!(
                "what is said about a parameter is one line of up to {} letters",
                crate::MOST_ABOUT
            )));
        }
        if def.data_type == DataType::Choice {
            return Err(Error::InvalidValue(
                "only built-in parameters can be a choice".into(),
            ));
        }
        if let Binding::Categories(on) = binding
            && def.scope == crate::ParameterScope::Type
            && let Some(listed) = on.iter().find(|c| c.is_listed())
        {
            return Err(Error::InvalidValue(format!(
                "{} are not of any type, so each needs a value of its own",
                listed.name().to_lowercase()
            )));
        }
        let taken = match binding {
            // A desk can have a width of its own, where a door already has one.
            Binding::Family(family) => {
                let category = self.category(*family)?;
                let mut planes = self.family_planes(*family)?.iter();
                Document::built_ins_of(category).any(|b| b.name() == def.name)
                    || planes.any(|p| p.name == def.name)
            }
            Binding::Categories(_) => BuiltIn::ALL.iter().any(|b| b.name() == def.name),
        };
        if taken {
            return Err(Error::DuplicateName(def.name.clone()));
        }
        for (_, other) in self.user_parameters().filter(|(id, _)| Some(*id) != except) {
            if def.shared.is_some()
                && def.shared == other.def.shared
                && (&def.name, def.data_type) != (&other.def.name, other.def.data_type)
            {
                return Err(Error::InvalidValue(format!(
                    "this shared parameter is already defined as {:?}",
                    other.def.name
                )));
            }
            if def.name == other.def.name && self.bindings_overlap(binding, &other.binding)? {
                return Err(Error::DuplicateName(def.name.clone()));
            }
        }
        Ok(())
    }

    /// Whether some element could carry parameters with both bindings.
    fn bindings_overlap(&self, a: &Binding, b: &Binding) -> Result<bool> {
        Ok(match (a, b) {
            (Binding::Categories(a), Binding::Categories(b)) => !a.is_disjoint(b),
            (Binding::Family(a), Binding::Family(b)) => a == b,
            (Binding::Categories(c), Binding::Family(f))
            | (Binding::Family(f), Binding::Categories(c)) => c.contains(&self.category(*f)?),
        })
    }

    /// Adds a named value that belongs to the document as a whole.
    pub fn add_global_parameter(&mut self, name: &str, value: Value) -> Result<ElementId> {
        self.check_unique(name, None, |r| matches!(r, Record::Global(_)))?;
        if !is_referable(name) {
            return Err(Error::InvalidName(name.into()));
        }
        let data_type = value.data_type();
        if data_type == DataType::Choice {
            return Err(Error::InvalidValue(
                "only built-in parameters can be a choice".into(),
            ));
        }
        self.check_value(&value, data_type, name)?;
        Ok(self.add(Record::Global(GlobalParameter {
            name: name.into(),
            data_type,
            value,
            formula: None,
            group: crate::ParameterGroup::Other,
            order: self.next_place(crate::ParameterGroup::Other),
            reports: None,
        })))
    }

    pub fn set_global_value(&mut self, global: ElementId, value: Value) -> Result<()> {
        let mut record = self.global_record(global)?.clone();
        self.check_value(&value, record.data_type, &record.name)?;
        if record.formula.is_some() || record.reports.is_some() {
            return Err(Error::ReadOnly {
                parameter: record.name,
            });
        }
        record.value = value;
        self.write(global, Some(Record::Global(record)));
        Ok(())
    }

    /// Sets or clears the formula driving a family or global parameter.
    ///
    /// Family formulas may use the family's other parameters, and global ones
    /// other globals. Clearing a formula returns to the last value entered.
    pub fn set_formula(&mut self, parameter: ElementId, text: Option<&str>) -> Result<()> {
        let mut record = self.record(parameter)?.clone();
        let (slot, data_type) = match &mut record {
            Record::Parameter(p) => {
                if matches!(p.binding, Binding::Categories(_)) {
                    return Err(Error::Locked(
                        "a project parameter, which cannot have a formula,".into(),
                    ));
                }
                (&mut p.formula, p.def.data_type)
            }
            Record::Global(g) if g.reports.is_some() && text.is_some() => {
                return Err(Error::ReadOnly {
                    parameter: g.name.clone(),
                });
            }
            Record::Global(g) => (&mut g.formula, g.data_type),
            _ => return Err(wrong_kind(parameter, "parameter")),
        };
        *slot = match text {
            None => None,
            Some(text) => {
                let symbols = self.formula_symbols(parameter)?;
                let formula = Formula::parse(text, &symbols, data_type)?;
                self.check_not_circular(parameter, &formula)?;
                Some(formula)
            }
        };
        self.write(parameter, Some(record));
        Ok(())
    }

    /// Parameters that the formula of `parameter` may refer to.
    pub(crate) fn formula_symbols(&self, parameter: ElementId) -> Result<Vec<Symbol>> {
        let symbol = |id, name: &String, data_type| Symbol {
            id,
            name: name.clone(),
            data_type,
        };
        Ok(match self.record(parameter)? {
            Record::Parameter(target) => self
                .user_parameters()
                .filter(|(_, p)| p.binding == target.binding)
                // A type cannot depend on something that differs per instance.
                .filter(|(_, p)| {
                    target.def.scope == ParameterScope::Instance
                        || p.def.scope == ParameterScope::Type
                })
                .map(|(id, p)| symbol(id, &p.def.name, p.def.data_type))
                .collect(),
            _ => self
                .iter()
                .filter_map(|(id, r)| match r {
                    Record::Global(g) => Some(symbol(id, &g.name, g.data_type)),
                    _ => None,
                })
                .collect(),
        })
    }

    fn check_not_circular(&self, parameter: ElementId, formula: &Formula) -> Result<()> {
        let mut seen = BTreeSet::new();
        let mut pending: Vec<_> = formula.references().into_iter().collect();
        while let Some(id) = pending.pop() {
            if id == parameter {
                return Err(Error::CircularReference(self.name(parameter)?.into()));
            }
            if seen.insert(id)
                && let Some(next) = self.formula_of(id)?
            {
                pending.extend(next.references());
            }
        }
        Ok(())
    }

    /// Sets a parameter on a type (reaching all its instances) or on one instance.
    pub fn set_parameter(
        &mut self,
        target: ElementId,
        parameter: impl Into<ParameterId>,
        value: Value,
    ) -> Result<()> {
        let current = self.parameter(target, parameter)?;
        self.check_value(&value, current.data_type, &current.name)?;
        if current.read_only {
            return Err(Error::ReadOnly {
                parameter: current.name,
            });
        }
        if let (ParameterId::BuiltIn(BuiltIn::TagLabel), Value::Text(label)) = (current.id, &value)
        {
            crate::annotation::check_label(self, label)?;
        }
        if let ParameterId::BuiltIn(b) = current.id {
            crate::opening_build::check_make(b, &value)?;
        }
        match current.id {
            ParameterId::BuiltIn(b) if !is_stored(b) => self.set_built_in(target, b, value),
            id if current.scope == ParameterScope::Type => self.update_type(target, |t| {
                t.values.insert(id, value);
            }),
            id => self.update_instance(target, |i| {
                i.values.insert(id, value);
            }),
        }
    }

    /// Writes a built-in that maps onto the element's own state. The caller
    /// has checked that it applies, is writable and has the right type.
    fn set_built_in(&mut self, target: ElementId, b: BuiltIn, value: Value) -> Result<()> {
        use BuiltIn as B;
        if let (Ok(sheet), Value::Text(text)) = (self.sheet(target), &value) {
            let mut sheet = sheet.clone();
            let text = text.to_string();
            match b {
                B::SheetNumber => sheet.number = text,
                B::SheetName => sheet.name = text,
                B::DrawnBy => sheet.drawn_by = text,
                B::CheckedBy => sheet.checked_by = text,
                B::SheetIssueDate => sheet.date = text,
                _ => {
                    return Err(Error::ReadOnly {
                        parameter: b.name().into(),
                    });
                }
            }
            return self.set_sheet(target, sheet);
        }
        if let (B::ViewName, Value::Text(text)) = (b, &value) {
            return self.rename(target, text);
        }
        if self.structural(target).is_ok() && self.set_structural_value(target, b, &value)? {
            return Ok(());
        }
        if self.run(target).is_ok() && self.set_run_value(target, b, &value)? {
            return Ok(());
        }
        if self.site(target).is_ok() && self.set_site_value(target, b, &value)? {
            return Ok(());
        }
        if self.category(target) == Ok(Category::FilledRegions)
            && self.type_record(target).is_ok()
            && self.set_region_value(target, b, &value)?
        {
            return Ok(());
        }
        if self.category(target) == Ok(Category::Dimensions)
            && self.type_record(target).is_ok()
            && self.set_dimension_value(target, b, &value)?
        {
            return Ok(());
        }
        if self.category(target) == Ok(Category::TextNotes)
            && self.set_note_value(target, b, &value)?
        {
            return Ok(());
        }
        if self.category(target) == Ok(Category::ModelText)
            && self.set_text_value(target, b, &value)?
        {
            return Ok(());
        }
        if let Some(kind) = self.structural_type(target) {
            let kind = kind.with(b, &value);
            let kind = kind
                .ok_or_else(|| Error::InvalidValue(format!("that is no use as {:?}", b.name())))?;
            return self.set_structural_type(target, kind);
        }
        match (b, value) {
            (B::Name, Value::Text(name)) if self.room(target).is_ok() => {
                // Many rooms can share a name.
                check_name(&name)?;
                self.update_room(target, |r| r.name = name)
            }
            (B::Number, Value::Text(number)) => {
                check_name(&number)?;
                self.update_room(target, |r| r.number = number)
            }
            (B::PhaseCreated, Value::Element(Some(created))) => {
                let demolished = self.instance(target)?.demolished;
                self.set_phases(target, created, demolished)
            }
            (B::PhaseDemolished, Value::Element(demolished)) => {
                let created = self.instance(target)?.created;
                let created = created.ok_or_else(|| not_applicable(b.name()))?;
                self.set_phases(target, created, demolished)
            }
            (B::RunWidth, Value::Length(v)) => {
                check_size(v, "run width")?;
                self.update_stair(target, |s| s.width = v)
            }
            (B::LineStyle, Value::Element(style)) => self.style_lines(&[target].into(), style),
            (B::IsDashed, Value::YesNo(on)) => self.set_line_dashed(target, on),
            (B::HasRailings, Value::YesNo(on)) => self.update_stair(target, |s| s.railings = on),
            (B::StairRailing, Value::Element(kind)) => {
                if let Some(kind) = kind {
                    let family = self.system_family(Category::Railings);
                    let is_railing = self
                        .type_record(kind)
                        .is_ok_and(|t| Some(t.family) == family);
                    if !is_railing {
                        return Err(Error::InvalidValue("that is not a type of railing".into()));
                    }
                }
                self.update_stair(target, |s| s.railing_type = kind)
            }
            (B::SquareToSlope, Value::YesNo(on)) => self.set_square(target, on),
            (B::HasWinders, Value::YesNo(on)) => self.update_stair(target, |s| s.winders = on),
            (B::CutsFloors, Value::YesNo(on)) => self.update_stair(target, |s| s.cuts = on),
            (B::RailHeight, Value::Length(v)) => {
                check_size(v, "rail height")?;
                self.railing(target)?;
                self.update_instance(target, |i| {
                    if let Shape::Railing(railing) = &mut i.shape {
                        railing.height = v;
                    }
                })
            }
            (B::MaxRiser | B::TreadDepth | B::Thickness, Value::Length(v))
                if let Ok(mut rules) = self.stair_rules(target) =>
            {
                match b {
                    B::MaxRiser => rules.max_riser = v,
                    B::TreadDepth => rules.tread = v,
                    _ => rules.thickness = v,
                }
                self.set_stair_rules(target, rules)
            }
            (
                B::StairSupport
                | B::SupportWidth
                | B::SupportDepth
                | B::TreadThickness
                | B::RiserBoards
                | B::TreadMaterial
                | B::SupportMaterial,
                value,
            ) => {
                let mut rules = self.stair_rules(target)?;
                let parts = &mut rules.parts;
                match (b, value) {
                    (B::StairSupport, Value::Choice(name)) => {
                        let support = crate::StairSupport::from_name(&name);
                        parts.support = support.ok_or_else(|| {
                            Error::InvalidValue(format!("there is no support called {name:?}"))
                        })?;
                    }
                    (B::SupportWidth, Value::Length(v)) => parts.width = v,
                    (B::SupportDepth, Value::Length(v)) => parts.depth = v,
                    (B::TreadThickness, Value::Length(v)) => parts.tread = v,
                    (B::RiserBoards, Value::YesNo(on)) => parts.boards = on,
                    (B::TreadMaterial, Value::Material(id)) => parts.tread_material = id,
                    (B::SupportMaterial, Value::Material(id)) => parts.support_material = id,
                    _ => return Err(not_applicable(b.name())),
                }
                self.set_stair_rules(target, rules)
            }
            (B::RampSlope, Value::Number(v)) => {
                let mut rules = self.stair_rules(target)?;
                if !(v.is_finite() && v >= 1.0) {
                    return Err(Error::InvalidValue(
                        "a ramp needs to be longer than that".into(),
                    ));
                }
                rules.run_per_rise = v;
                self.set_stair_rules(target, rules)
            }
            (B::PanelWidth | B::PanelHeight | B::MullionWidth, Value::Length(v)) => {
                let grid = self.curtain_grid(target);
                let mut grid = grid.ok_or_else(|| not_applicable(b.name()))?;
                match b {
                    B::PanelWidth => grid.width = v,
                    B::PanelHeight => grid.height = v,
                    _ => grid.mullion = v,
                }
                self.set_curtain_grid(target, Some(grid))
            }
            (B::Rotation, Value::Angle(v)) => self.set_rotation(target, v),
            (B::TagOrientation, Value::Choice(name)) => {
                let found = crate::TagTurn::ALL.into_iter().find(|t| t.name() == name);
                let unknown = || Error::InvalidValue(format!("there is no {name:?}"));
                let to = match found.ok_or_else(unknown)? {
                    // It starts from how it is.
                    crate::TagTurn::Angle(_) => match self.parameter(target, B::TagAngle)?.value {
                        Some(Value::Angle(now)) => crate::TagTurn::Angle(now),
                        _ => crate::TagTurn::Angle(0.0),
                    },
                    to => to,
                };
                self.set_tag_turn(target, to)
            }
            (B::FreeEnd, Value::YesNo(on)) => self.free_tag_line(target, on),
            (B::TagAngle, Value::Angle(v)) => self.set_tag_turn(target, crate::TagTurn::Angle(v)),
            (b @ (B::NumberRisers | B::FirstNumber), value) => {
                if matches!(value, Value::Integer(n) if !(0..=9999).contains(&n)) {
                    return Err(Error::InvalidValue(
                        "steps are numbered from 0 to 9999".into(),
                    ));
                }
                self.update_instance(target, |i| {
                    if let Shape::Drafting(d) = &mut i.shape
                        && let crate::Draft::Steps { risers, first, .. } = &mut d.kind
                    {
                        match (b, value) {
                            (B::NumberRisers, Value::YesNo(on)) => *risers = on,
                            (_, Value::Integer(n)) => *first = n,
                            _ => {}
                        }
                    }
                })
            }
            (B::RowSpacing, Value::Length(v)) => {
                if !matches!(self.draft(target), Some(crate::Draft::Row { .. })) {
                    return Err(not_applicable(b.name()));
                }
                self.update_instance(target, |i| {
                    if let Shape::Drafting(d) = &mut i.shape
                        && let crate::Draft::Row { spacing, .. } = &mut d.kind
                    {
                        *spacing = Some(v);
                    }
                })?;
                let draft = self.draft(target).cloned();
                draft.map_or(Ok(()), |d| d.check())
            }
            (B::EqualityDisplay, Value::YesNo(on)) => self.update_instance(target, |i| {
                if let Shape::Dimension(d) = &mut i.shape {
                    d.says_equal = on;
                }
            }),
            (B::Leader, Value::YesNo(on)) => self.update_instance(target, |i| match &mut i.shape {
                Shape::Tag(tag) => tag.leader = on,
                Shape::Drafting(d) => {
                    if let crate::Draft::Tag { leader, .. } = &mut d.kind {
                        *leader = on;
                    }
                }
                _ => {}
            }),
            (B::UpperLimit, Value::Element(Some(level))) => {
                let room = self.room(target)?.clone();
                let own = self.level(room.level)?.elevation;
                self.level(level)?;
                let (upper, limit_offset) = match (level == room.level, room.upper) {
                    // As tall as it was.
                    (true, _) => (None, self.room_top(&room)? - own),
                    // Up to the level itself, until something else is asked for.
                    (false, None) => (Some(level), 0.0),
                    (false, Some(_)) => (Some(level), room.limit_offset),
                };
                self.update_room(target, |r| {
                    (r.upper, r.limit_offset) = (upper, limit_offset)
                })
            }
            (B::LimitOffset, Value::Length(v)) => self.update_room(target, |r| r.limit_offset = v),
            (B::BaseOffset, Value::Length(v)) if self.room(target).is_ok() => {
                self.update_room(target, |r| r.base_offset = v)
            }
            (B::Level, Value::Element(Some(level))) if self.room(target).is_ok() => {
                self.level(level)?;
                self.update_room(target, |r| r.level = level)
            }
            (B::Name, Value::Text(name)) => self.rename(target, &name),
            (B::ScopeHeight, Value::Length(height)) => self.set_scope_box_height(target, height),
            (B::ScopeBox, Value::Element(scope)) => self.set_grid_scope_box(target, scope),
            (B::Elevation, Value::Length(v)) if self.plane_height(target).is_some() => {
                self.move_plane_to(target, v)
            }
            (B::Elevation, Value::Length(v)) => self.move_level(target, v),
            (B::FarClip, Value::Length(v)) => {
                check_depth(v)?;
                let section = self.cutting(target)?.clone();
                self.put_section(
                    target,
                    Section {
                        depth: v,
                        ..section
                    },
                )
            }
            (B::BaseConstraint, Value::Element(Some(level))) => {
                self.level(level)?;
                self.update_instance(target, |i| match &mut i.shape {
                    Shape::Wall(w) => w.base_level = level,
                    Shape::Component(c) => c.level = level,
                    Shape::Shaft(s) => s.level = level,
                    Shape::Stair(s) => s.level = level,
                    Shape::Railing(s) => s.level = level,
                    _ => {}
                })
            }
            (B::BaseConstraint, _) => Err(Error::InvalidValue(
                "a base constraint must be a level".into(),
            )),
            (B::BaseOffset, Value::Length(v)) => {
                self.update_instance(target, |i| match &mut i.shape {
                    Shape::Wall(w) => w.base_offset = v,
                    Shape::Component(c) => c.offset = v,
                    Shape::Shaft(s) => s.base_offset = v,
                    Shape::Stair(s) => s.base_offset = v,
                    Shape::Railing(s) => s.offset = v,
                    _ => {}
                })
            }
            (B::TopConstraint, Value::Element(Some(level))) => {
                let offset = match self.top_of(target)?.0 {
                    TopConstraint::Level { offset, .. } => offset,
                    TopConstraint::Unconnected { .. } => 0.0,
                };
                self.set_wall_top(target, TopConstraint::Level { level, offset })
            }
            // Disconnecting keeps the wall at its present height.
            (B::TopConstraint, _) => {
                let height = self.top_of(target)?.1;
                self.set_wall_top(target, TopConstraint::Unconnected { height })
            }
            (B::TopOffset, Value::Length(offset)) => match self.top_of(target)?.0 {
                TopConstraint::Level { level, .. } => {
                    self.set_wall_top(target, TopConstraint::Level { level, offset })
                }
                TopConstraint::Unconnected { .. } => Err(not_applicable(b.name())),
            },
            (B::UnconnectedHeight, Value::Length(height)) => {
                self.set_wall_top(target, TopConstraint::Unconnected { height })
            }
            (B::LocationLine, Value::Choice(name)) => match LocationLine::from_name(&name) {
                Some(line) => self.set_location_line(target, line),
                None => Err(Error::InvalidValue(format!("no location line {name:?}"))),
            },
            (B::PatternAcross, Value::Length(v)) => {
                self.update_slab(target, |s| s.pattern.start[0] = v)
            }
            (B::PatternUp, Value::Length(v)) => {
                self.update_slab(target, |s| s.pattern.start[1] = v)
            }
            (B::SpanDirection, Value::Angle(v)) => {
                check_finite(v, "angle")?;
                self.update_slab(target, |s| s.span.turn = Some(v))
            }
            (B::SpansBothWays, Value::YesNo(on)) => self.update_slab(target, |s| s.span.both = on),
            (B::PatternTurn, Value::Angle(v)) => self.update_slab(target, |s| s.pattern.turn = v),
            (B::HeightOffset, Value::Length(v)) => self.update_slab(target, |s| s.offset = v),
            (B::Level, Value::Element(Some(level))) => {
                self.level(level)?;
                if self.slab(target).is_ok() {
                    return self.update_slab(target, |s| s.level = level);
                }
                self.update_opening(target, |o| o.level = level)
            }
            (B::Level, _) => Err(Error::InvalidValue("this needs a level".into())),
            (B::OpeningWidth | B::OpeningHeight, Value::Length(v)) => {
                let mut size = self.size_of(target)?;
                check_size(v, &b.name().to_lowercase())?;
                match b {
                    B::OpeningWidth => size.width = v,
                    _ => size.height = v,
                }
                self.update_opening(target, |o| o.size = Some(size))
            }
            (B::SillHeight, Value::Length(v)) => self.update_opening(target, |o| o.sill = v),
            (B::HeadHeight, Value::Length(v)) => {
                let height = self.size_of(target)?.height;
                self.update_opening(target, |o| o.sill = v - height)
            }
            (B::Width | B::Thickness, Value::Length(v))
                if self.type_record(target)?.size.is_none() =>
            {
                let mut structure = self.structure(target)?.clone();
                for layer in structure.layers_mut() {
                    layer.thickness = v;
                }
                // Built again, so that the new thickness is checked.
                let layers = |l: &[crate::Layer]| l.to_vec();
                let structure = WallStructure::new(
                    layers(structure.exterior()),
                    layers(structure.core()),
                    layers(structure.interior()),
                )?
                .with_wrapping(structure.wrapping());
                self.set_structure(target, structure)
            }
            (B::Width | B::Height, Value::Length(v)) => {
                let mut size = self.opening_size(target)?;
                check_size(v, &b.name().to_lowercase())?;
                match b {
                    B::Width => size.width = v,
                    _ => size.height = v,
                }
                self.update_type(target, |t| t.size = Some(size))
            }
            (B::RafterCut, Value::Choice(name)) => {
                let cut = crate::RafterCut::from_name(&name).ok_or_else(|| {
                    Error::InvalidValue(format!("rafters cannot have a \"{name}\""))
                })?;
                self.update_slab(target, |s| s.rafters = cut)
            }
            (B::WrapsAtOpenings | B::WrapsAtEnds, Value::Choice(name)) => {
                let wrap = crate::Wrap::from_name(&name).ok_or_else(|| {
                    Error::InvalidValue(format!("layers cannot wrap at \"{name}\""))
                })?;
                let structure = self.wall_structure(target)?.clone();
                let mut wrapping = structure.wrapping();
                match b {
                    B::WrapsAtOpenings => wrapping.openings = wrap,
                    _ => wrapping.ends = wrap,
                }
                self.set_structure(target, structure.with_wrapping(wrapping))
            }
            (B::RoomBounding, Value::YesNo(v)) => self.update_wall(target, |w| w.room_bounding = v),
            (B::Slant, Value::Angle(v)) => {
                // More than this is a roof.
                if v.abs() > 60.0_f64.to_radians() {
                    return Err(Error::InvalidValue(
                        "a wall can slant by up to 60 degrees".into(),
                    ));
                }
                self.update_wall(target, |w| w.slant = v)
            }
            (B::Structural, Value::YesNo(v)) => self.update_wall(target, |w| w.structural = v),
            _ => Err(not_applicable(b.name())),
        }
    }

    // ---- Deletion ----

    /// Deletes an element and everything that cannot exist without it.
    /// [`Document::deletion_impact`] gives the same answer in advance.
    pub fn delete(&mut self, id: ElementId) -> Result<DeletionImpact> {
        self.check_unpinned([&id])?;
        let (deleted, changed) = self.plan_deletion(id)?;
        let impact = DeletionImpact {
            deleted: deleted.into_iter().collect(),
            changed: changed.iter().map(|(id, _)| *id).collect(),
        };
        for (id, record) in changed {
            self.write(id, Some(record));
        }
        for &id in &impact.deleted {
            self.write(id, None);
        }
        Ok(impact)
    }

    // ---- Names ----

    fn check_type_name(
        &self,
        family: ElementId,
        name: &str,
        except: Option<ElementId>,
    ) -> Result<()> {
        self.check_unique(
            name,
            except,
            |r| matches!(r, Record::Type(t) if t.family == family),
        )
    }

    /// Checks that `name` is usable and that no other record in `scope` has it.
    pub(crate) fn check_unique(
        &self,
        name: &str,
        except: Option<ElementId>,
        scope: impl Fn(&Record) -> bool,
    ) -> Result<()> {
        check_name(name)?;
        let taken = self.iter().any(|(id, r)| {
            Some(id) != except && scope(r) && self.name(id).is_ok_and(|other| other == name)
        });
        if taken {
            return Err(Error::DuplicateName(name.into()));
        }
        Ok(())
    }
}

fn new_type(family: ElementId, name: &str, structure: Option<WallStructure>) -> Record {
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
}

pub(crate) fn check_size(v: f64, what: &str) -> Result<()> {
    if v.is_finite() && v >= crate::geometry::MIN_SIZE {
        return Ok(());
    }
    Err(Error::InvalidValue(format!("{what} must be positive")))
}

/// Doors and windows have a size from the start, since they cannot be placed without one.
fn default_size(category: Category) -> Option<OpeningSize> {
    let (width, height) = match category {
        Category::Doors => (926.0, 2040.0),
        Category::Windows => (1200.0, 1200.0),
        _ => return None,
    };
    Some(OpeningSize { width, height })
}

/// Tells whether a record is the same kind of element as `shape`.
pub(crate) fn same_kind(shape: &Shape) -> impl Fn(&Record) -> bool + use<> {
    let kind = std::mem::discriminant(shape);
    move |record| matches!(record, Record::Instance(i) if std::mem::discriminant(&i.shape) == kind)
}

/// The name after `name`: L1 to L2, 09 to 10, Roof to Roof2, and if `letters`
/// then A to B and Z to AA.
pub(crate) fn increment(name: &str, letters: bool) -> String {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &name[stem.len()..];
    if letters
        && digits.is_empty()
        && !name.is_empty()
        && name.chars().all(|c| c.is_ascii_uppercase())
        && name.len() <= 2
    {
        let mut letters = name.as_bytes().to_vec();
        for letter in letters.iter_mut().rev() {
            if *letter < b'Z' {
                *letter += 1;
                return String::from_utf8_lossy(&letters).into_owned();
            }
            *letter = b'A';
        }
        return format!("A{}", String::from_utf8_lossy(&letters));
    }
    // A name with no number, or an absurdly long one, starts again from 2.
    let number = digits.parse::<u64>().map_or(2, |n| n.saturating_add(1));
    if number == u64::MAX {
        return format!("{name} 2");
    }
    format!("{stem}{number:0width$}", width = digits.len())
}

fn check_depth(depth: f64) -> Result<()> {
    if depth.is_finite() && depth >= crate::geometry::MIN_SIZE {
        Ok(())
    } else {
        Err(Error::InvalidValue(
            "a section must see some distance".into(),
        ))
    }
}

/// Built-ins kept in the element's value table rather than in its own fields.
pub(crate) fn is_stored(b: BuiltIn) -> bool {
    matches!(
        b,
        BuiltIn::Mark
            | BuiltIn::Comments
            | BuiltIn::Department
            | BuiltIn::Occupancy
            | BuiltIn::TagLabel
            | BuiltIn::TagArrow
            | BuiltIn::FrameWidth
            | BuiltIn::FrameDepth
            | BuiltIn::FrameSetback
            | BuiltIn::PanesAcross
            | BuiltIn::PanesUp
            | BuiltIn::FrameMaterial
            | BuiltIn::PanelMaterial
            | BuiltIn::GlassMaterial
            | BuiltIn::FinishMaterial
            | BuiltIn::PostSpacing
            | BuiltIn::PostWidth
            | BuiltIn::LowerRails
            | BuiltIn::BalusterSpacing
            | BuiltIn::GlassPanels
            | BuiltIn::RailMaterial
            | BuiltIn::TypeMark
            | BuiltIn::TypeComments
            | BuiltIn::Keynote
    )
}

pub(crate) fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.trim() != name || name.contains(char::is_control) {
        return Err(Error::InvalidName(name.into()));
    }
    Ok(())
}

pub(crate) fn check_finite(value: f64, what: &str) -> Result<()> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(Error::InvalidValue(format!(
            "{what} must be a finite number"
        )))
    }
}

pub(crate) fn check_points(points: &[Point2]) -> Result<()> {
    if points.iter().all(|p| p.is_finite()) {
        Ok(())
    } else {
        Err(Error::InvalidValue("coordinates must be finite".into()))
    }
}

pub(crate) fn check_line(line: Line2) -> Result<()> {
    check_points(&[line.start, line.end])?;
    if !(line.bulge.is_finite() && line.bulge.abs() <= crate::geometry::MAX_BULGE) {
        return Err(Error::InvalidValue("an arc turns too far".into()));
    }
    if line.length() < crate::geometry::MIN_SIZE {
        return Err(Error::InvalidValue("the line is too short".into()));
    }
    Ok(())
}

/// For grids, whose parts follow on from each other.
pub(crate) fn check_jointed(parts: &[Line2]) -> Result<()> {
    if parts.is_empty() {
        return Err(Error::InvalidValue("a grid has to have a line".into()));
    }
    parts.iter().try_for_each(|line| check_line(*line))?;
    let is_joined = |w: &[Line2]| Line2::new(w[0].end, w[1].start).length() < 0.01;
    match parts.windows(2).all(is_joined) {
        true => Ok(()),
        false => Err(Error::InvalidValue(
            "each part of a grid has to start where the last one ends".into(),
        )),
    }
}

/// For elements that cannot curve.
pub(crate) fn check_straight(line: Line2) -> Result<()> {
    if line.is_arc() {
        return Err(Error::InvalidValue("this has to be a straight line".into()));
    }
    check_line(line)
}
