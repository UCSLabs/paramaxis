//! Copying types, styles and settings from another project, as an office keeps
//! them in one to start others from.

use std::collections::BTreeSet;

use crate::adopt::Found;
use crate::model::{FamilyType, Record};
use crate::parameter::Binding;
use crate::{Category, Document, ElementId, FamilyKind, ProjectParameter, Result, Transaction};

/// One kind of thing that can be copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Standard {
    Types(Category),
    Materials,
    Patterns,
    LinePatterns,
    LineWeights,
    ObjectStyles,
    ProjectParameters,
    GlobalParameters,
    ColorSchemes,
    Filters,
    Templates,
}

/// What came of copying some, by name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Copied {
    /// There were none of those names.
    pub new: Vec<String>,
    /// There were, and they were different. They are like the others now only
    /// if that was asked for.
    pub different: Vec<String>,
    /// What cannot be copied, as this project has something else of the name.
    pub left: Vec<String>,
}

impl Copied {
    pub fn is_empty(&self) -> bool {
        self.new.is_empty() && self.different.is_empty() && self.left.is_empty()
    }
}

impl Standard {
    pub fn name(self) -> String {
        match self {
            Self::Types(category) => format!("Types: {}", category.name()),
            Self::Materials => "Materials".into(),
            Self::Patterns => "Patterns".into(),
            Self::LinePatterns => "Line patterns".into(),
            Self::LineWeights => "Line weights".into(),
            Self::ObjectStyles => "Object and line styles".into(),
            Self::ProjectParameters => "Project parameters".into(),
            Self::GlobalParameters => "Global parameters".into(),
            Self::ColorSchemes => "Colour schemes".into(),
            Self::Filters => "Filters".into(),
            Self::Templates => "View templates".into(),
        }
    }

    /// Every kind there is.
    pub fn all() -> impl Iterator<Item = Self> {
        let others = [
            Self::Materials,
            Self::Patterns,
            Self::LinePatterns,
            Self::LineWeights,
            Self::ObjectStyles,
            Self::ProjectParameters,
            Self::GlobalParameters,
            Self::ColorSchemes,
            Self::Filters,
            Self::Templates,
        ];
        let types = Category::ALL.iter().map(|c| Self::Types(*c));
        others.into_iter().chain(types)
    }
}

impl Document {
    /// Everything of a kind that can be copied to another project.
    fn standards_of(&self, kind: Standard) -> Vec<ElementId> {
        if let Standard::Types(category) = kind {
            let mut types = self.types_in(category);
            types.retain(|id| {
                let family = self.family_of(*id).and_then(|f| self.family_record(f));
                family.is_ok_and(|f| f.kind != FamilyKind::InPlace)
            });
            return types;
        }
        let all = self.others().filter(|(_, record)| match (kind, record) {
            (Standard::Materials, Record::Material(_))
            | (Standard::Patterns, Record::Pattern(_))
            | (Standard::LinePatterns, Record::LinePattern(_))
            | (Standard::ObjectStyles, Record::Style(_))
            | (Standard::GlobalParameters, Record::Global(_))
            | (Standard::ColorSchemes, Record::ColorScheme(_))
            | (Standard::Filters, Record::Filter(_))
            | (Standard::Templates, Record::Template(_)) => true,
            (Standard::ProjectParameters, Record::Parameter(p)) => {
                matches!(p.binding, Binding::Categories(_))
            }
            _ => false,
        });
        all.map(|(id, _)| id).collect()
    }

    /// What copying each kind from another project would do here, leaving out
    /// those that would do nothing.
    pub fn compare_standards(&self, source: &Document) -> Vec<(Standard, Copied)> {
        let mut trial = self.clone();
        let mut found = vec![];
        for kind in Standard::all() {
            let mut t = trial.begin("Compare");
            let copied = t.copy_standards(source, &BTreeSet::from([kind]), false);
            // Dropped without being kept, so it is as it was.
            drop(t);
            if let Ok(copied) = copied
                && !copied.is_empty()
            {
                found.push((kind, copied));
            }
        }
        found
    }

    fn standard_name(&self, id: ElementId) -> String {
        let name = self.name(id).unwrap_or_default();
        match self.record(id) {
            Ok(Record::Type(t)) => {
                format!("{}: {name}", self.name(t.family).unwrap_or_default())
            }
            Ok(Record::Style(s)) => match &s.subcategory {
                Some(sub) => format!("{}: {sub}", s.category.name()),
                None => s.category.name().into(),
            },
            _ => name.into(),
        }
    }
}

/// Whether one type can become like another without upsetting what is of it.
fn can_become(now: &FamilyType, new: &FamilyType) -> bool {
    now.curtain.is_some() == new.curtain.is_some()
        && now.structure.is_some() == new.structure.is_some()
        && now.stair.is_some_and(|s| s.is_ramp()) == new.stair.is_some_and(|s| s.is_ramp())
}

impl Transaction<'_> {
    /// Copies every one of some kinds of thing from another project, with what
    /// they need. Those that are here by the same name are made the same if
    /// `overwrite`, and else are left as they are.
    pub fn copy_standards(
        &mut self,
        source: &Document,
        kinds: &BTreeSet<Standard>,
        overwrite: bool,
    ) -> Result<Copied> {
        let mut copied = Copied::default();
        let mut found = Found::for_standards();
        let present: BTreeSet<_> = self.others().map(|(id, _)| id).collect();
        if kinds.contains(&Standard::LineWeights) && self.line_weights() != source.line_weights() {
            copied.different.push("Line weights".into());
            if overwrite {
                self.set_line_weights(source.line_weights())?;
            }
        }
        // Others can need these, so their categories come first.
        if kinds.contains(&Standard::ProjectParameters) {
            for id in source.standards_of(Standard::ProjectParameters) {
                self.match_parameter(source, id, overwrite, &mut copied)?;
            }
        }
        let wanted: Vec<_> = kinds.iter().flat_map(|k| source.standards_of(*k)).collect();
        for id in &wanted {
            self.try_bringing(&mut found, |t, found| t.bring(source, *id, found));
        }
        let mut formulas = vec![];
        for id in wanted {
            let name = source.standard_name(id);
            let Some(here) = found.here(id) else {
                copied.left.push(name);
                continue;
            };
            if !present.contains(&here) {
                copied.new.push(name);
                continue;
            }
            let record = source.record(id)?;
            if matches!(record, Record::Parameter(_)) {
                continue;
            }
            let mut record = record.clone();
            let mut formula = None;
            if let Record::Global(g) = &mut record {
                g.report_ended(source, id);
                formula = g.formula.take().map(|f| f.text);
            }
            let new = self.try_bringing(&mut found, |t, found| {
                t.brought_over(source, &record, found)
            });
            let Some(mut new) = new else {
                copied.left.push(name);
                continue;
            };
            let mut now = self.record(here)?.clone();
            let mut is_same = true;
            match (&mut now, &mut new) {
                (Record::Global(now), Record::Global(new)) => {
                    new.order = now.order;
                    if now.reports.is_some() {
                        // What it says is how long something is here.
                        (new.reports, new.value) = (now.reports, now.value.clone());
                    }
                    let text = now.formula.take().map(|f| f.text);
                    is_same = text == formula;
                    // What it was before it had one makes no difference.
                    if is_same && formula.is_some() {
                        new.value = now.value.clone();
                    }
                }
                (Record::Type(now), Record::Type(new)) if !can_become(now, new) => {
                    copied.left.push(name);
                    continue;
                }
                (Record::Template(now), Record::Template(new)) if now.upright != new.upright => {
                    copied.left.push(name);
                    continue;
                }
                _ => {}
            }
            if is_same && now == new {
                continue;
            }
            copied.different.push(name);
            if overwrite {
                self.write(here, Some(new));
                formulas.extend(formula.map(|text| (here, text)));
            }
        }
        self.add_formulas(&found)?;
        // Only now, as until then they could seem to go round in a circle.
        for (id, text) in formulas {
            self.set_formula(id, Some(&text))?;
        }
        Ok(copied)
    }

    /// Does something that may add what is needed, and takes all of that away
    /// again if it comes to nothing, so that one failure does not stop the rest.
    fn try_bringing<T>(
        &mut self,
        found: &mut Found,
        bring: impl FnOnce(&mut Self, &mut Found) -> Result<T>,
    ) -> Option<T> {
        let before = found.clone();
        let present: BTreeSet<_> = self.others().map(|(id, _)| id).collect();
        let made = bring(self, found).ok();
        if made.is_none() {
            let added = self.others().map(|(id, _)| id);
            let added: Vec<_> = added.filter(|id| !present.contains(id)).collect();
            for id in added {
                self.write(id, None);
            }
            *found = before;
        }
        made
    }

    /// Gives a parameter of this project the categories that another has it on
    /// as well, if it is the same otherwise.
    fn match_parameter(
        &mut self,
        source: &Document,
        id: ElementId,
        overwrite: bool,
        copied: &mut Copied,
    ) -> Result<()> {
        let theirs = source.project_parameter(id)?;
        let here = self.project_parameters().into_iter().find_map(|id| {
            let ours = self.project_parameter(id).ok()?;
            let alike = (ours.data_type, ours.scope) == (theirs.data_type, theirs.scope);
            (alike && ours.name == theirs.name).then_some((id, ours))
        });
        let Some((here, ours)) = here else {
            return Ok(());
        };
        let both = ProjectParameter {
            group: theirs.group,
            shared: ours.shared.or(theirs.shared),
            about: match theirs.about.is_empty() {
                true => ours.about.clone(),
                false => theirs.about.clone(),
            },
            categories: &ours.categories | &theirs.categories,
            ..ours.clone()
        };
        if both == ours {
            return Ok(());
        }
        copied.different.push(theirs.name);
        if overwrite {
            self.edit_project_parameter(here, both)?;
        }
        Ok(())
    }
}
