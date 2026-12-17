//! Parameters that a project gives to whole categories, such as a fire rating
//! for every door.

use std::collections::BTreeSet;

use crate::formula::{Formula, is_referable};
use crate::model::Record;
use crate::parameter::{Binding, UserParameter};
use crate::{
    BuiltIn, Category, CategoryKind, Column, DataType, Document, ElementId, Error, ParameterGroup,
    ParameterId, ParameterScope, Result, Schedule, SharedGuid, Transaction, Value,
};

/// One of them, as it is set up.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectParameter {
    pub name: String,
    /// What it holds and whose it is stay as they were made.
    pub data_type: DataType,
    pub scope: ParameterScope,
    /// What it is listed under.
    pub group: ParameterGroup,
    pub categories: BTreeSet<Category>,
    /// What makes it the same one in other projects, if it is shared.
    pub shared: Option<SharedGuid>,
    /// What it is for, to show beside it.
    pub about: String,
}

impl DataType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Length => "Length",
            Self::Area => "Area",
            Self::Volume => "Volume",
            Self::Angle => "Angle",
            Self::Number => "Number",
            Self::Integer => "Whole number",
            Self::Text => "Text",
            Self::YesNo => "Yes/No",
            Self::Material => "Material",
            Self::Url => "Link",
            Self::Element => "Element",
            Self::Currency => "Money",
            Self::Choice => "Choice",
        }
    }
}

impl ParameterGroup {
    /// Those that a parameter of one's own can be put under.
    pub const OPEN: [Self; 7] = [
        Self::IdentityData,
        Self::Constraints,
        Self::Construction,
        Self::Dimensions,
        Self::Graphics,
        Self::Structural,
        Self::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Constraints => "Constraints",
            Self::Construction => "Construction",
            Self::Graphics => "Graphics",
            Self::Structural => "Structural",
            Self::Dimensions => "Dimensions",
            Self::IdentityData => "Identity Data",
            Self::Phasing => "Phasing",
            Self::Other => "Other",
        }
    }
}

impl ProjectParameter {
    /// What one can hold.
    pub const KINDS: [DataType; 11] = [
        DataType::Text,
        DataType::Number,
        DataType::Integer,
        DataType::YesNo,
        DataType::Length,
        DataType::Area,
        DataType::Volume,
        DataType::Angle,
        DataType::Currency,
        DataType::Url,
        DataType::Material,
    ];

    /// What one can be given to.
    pub fn open_to() -> impl Iterator<Item = Category> {
        let all = Category::ALL.iter().copied();
        all.filter(|c| {
            let is_model = c.kind() == CategoryKind::Model;
            let is_datum = matches!(c, Category::Levels | Category::Grids | Category::Wires);
            is_model || is_datum || c.is_listed()
        })
    }
}

impl Document {
    /// What a parameter is for, if it is one of the project's or of a family
    /// and that was said.
    pub fn about_parameter(&self, id: ParameterId) -> Option<&str> {
        let ParameterId::User(id) = id else {
            return None;
        };
        let about = self.user_parameter(id).ok()?.def.about.as_str();
        (!about.is_empty()).then_some(about)
    }

    /// Those of this project, by name.
    pub fn project_parameters(&self) -> Vec<ElementId> {
        let own = self.user_parameters();
        let own = own.filter(|(_, p)| matches!(p.binding, Binding::Categories(_)));
        let mut own: Vec<_> = own.map(|(id, p)| (p.def.name.to_lowercase(), id)).collect();
        own.sort();
        own.into_iter().map(|(_, id)| id).collect()
    }

    pub fn project_parameter(&self, id: ElementId) -> Result<ProjectParameter> {
        let p = self.user_parameter(id)?;
        match &p.binding {
            Binding::Categories(categories) => Ok(ProjectParameter {
                name: p.def.name.clone(),
                data_type: p.def.data_type,
                scope: p.def.scope,
                group: p.def.group,
                categories: categories.clone(),
                shared: p.def.shared,
                about: p.def.about.clone(),
            }),
            Binding::Family(_) => Err(Error::InvalidValue(
                "that parameter belongs to a family".into(),
            )),
        }
    }
}

impl Transaction<'_> {
    /// Changes what one is called, what it is listed under and what has it.
    /// Whatever no longer has it loses its values, and formulas in schedules
    /// go on using it by its new name.
    pub fn edit_project_parameter(&mut self, id: ElementId, new: ProjectParameter) -> Result<()> {
        let old = self.project_parameter(id)?;
        if (new.data_type, new.scope) != (old.data_type, old.scope) {
            return Err(Error::InvalidValue(
                "what a parameter holds cannot be changed once it is made".into(),
            ));
        }
        if old.shared.is_some() && (&new.name, new.shared) != (&old.name, old.shared) {
            return Err(Error::InvalidValue(
                "other projects know a shared parameter by its name, so that stays".into(),
            ));
        }
        if new.categories.is_empty() {
            return Err(Error::InvalidValue(
                "a project parameter needs at least one category".into(),
            ));
        }
        if new == old {
            return Ok(());
        }
        let mut record = self.user_parameter(id)?.clone();
        record.def.name = new.name.clone();
        record.def.group = new.group;
        record.def.shared = new.shared;
        record.def.about = new.about;
        record.binding = Binding::Categories(new.categories.clone());
        self.check_parameter(&record.def, &record.binding, Some(id))?;
        if new.name != old.name {
            self.respell(id, &new.name)?;
        }
        self.write_parameter(id, record);
        self.take_from(id, &new.categories);
        Ok(())
    }

    fn write_parameter(&mut self, id: ElementId, parameter: UserParameter) {
        self.write(id, Some(Record::Parameter(parameter)));
    }

    /// Puts a new name for a parameter into the formulas that use it.
    fn respell(&mut self, id: ElementId, name: &str) -> Result<()> {
        let old = self.user_parameter(id)?.def.name.clone();
        for kind in self.types_in(Category::Tags) {
            let mut record = self.type_record(kind)?.clone();
            if let Some(Value::Text(label)) = record.values.get_mut(&BuiltIn::TagLabel.into()) {
                let new = in_template(label, &old, name);
                if new != *label {
                    *label = new;
                    self.write(kind, Some(Record::Type(record)));
                }
            }
        }
        for schedule in self.schedules() {
            let mut changed = self.schedule(schedule)?.clone();
            let column = Column::Parameter(ParameterId::User(id));
            let known = self.schedule_columns(changed.category);
            let Some(at) = known.iter().position(|(c, ..)| *c == column) else {
                continue;
            };
            let old = known[at].1.as_str();
            for calculation in &mut changed.calculations {
                calculation.formula = respelled(&calculation.formula, &known, at, name)?;
            }
            for field in &mut changed.fields {
                if field.column == column && field.heading == old {
                    field.heading = name.into();
                }
            }
            if changed != *self.schedule(schedule)? {
                self.write(schedule, Some(Record::Schedule(changed)));
            }
        }
        Ok(())
    }

    /// Removes it from whatever is in none of these categories.
    fn take_from(&mut self, id: ElementId, kept: &BTreeSet<Category>) {
        let key = ParameterId::User(id);
        let mut records = vec![];
        for (holder, record) in self.iter() {
            let mut record = record.clone();
            if let Some((category, values)) = crate::own_values::own_values(&mut record)
                && !kept.contains(&category)
                && values.remove(&key).is_some()
            {
                // A schedule may also list what no longer has it.
                if let Record::Schedule(s) = &mut record
                    && !kept.contains(&s.category)
                {
                    s.forget(|p| p == id);
                }
                records.push((holder, record));
                continue;
            }
            if let Record::Project(project) = &mut record {
                let mut sorted = false;
                for one in &mut project.browsing {
                    if !kept.contains(&one.shelf.category()) {
                        one.forget(|p| p == id);
                        sorted = true;
                    }
                }
                if sorted {
                    records.push((holder, record));
                }
                continue;
            }
            match &mut record {
                Record::Schedule(s) if !kept.contains(&s.category) => s.forget(|p| p == id),
                Record::Type(t) if t.values.contains_key(&key) => drop(t.values.remove(&key)),
                Record::Instance(i) if i.values.contains_key(&key) => drop(i.values.remove(&key)),
                _ => continue,
            }
            let still = self.category(holder).is_ok_and(|c| kept.contains(&c));
            if !still {
                records.push((holder, record));
            }
        }
        for (holder, record) in records {
            self.write(holder, Some(record));
        }
    }
}

/// A formula or template with another name for one of the columns it can use.
fn respelled(
    text: &str,
    known: &[(Column, String, DataType)],
    at: usize,
    name: &str,
) -> Result<String> {
    let new = match text.contains('{') {
        true => in_template(text, &known[at].1, name),
        // One that makes no sense is left as it is.
        false => {
            let symbols = Document::column_symbols(known);
            Formula::respelled(text, &symbols, ElementId(at as u64), name)
                .unwrap_or_else(|_| text.into())
        }
    };
    if new != *text && !new.contains('{') && !is_referable(name) {
        return Err(Error::InvalidValue(format!(
            "a schedule works things out from it, so {name:?} will not do: \
             it has to start with a letter and have no signs such as + or - in it"
        )));
    }
    Ok(new)
}

impl Document {
    /// Has formulas go on using calculated columns whose headings change,
    /// unless they were changed as well.
    pub(crate) fn follow_headings(&self, old: &Schedule, new: &mut Schedule) -> Result<()> {
        if old.calculations.len() != new.calculations.len() {
            return Ok(());
        }
        let pairs = old.calculations.iter().zip(&new.calculations);
        let kept: Vec<_> = pairs.map(|(a, b)| a.formula == b.formula).collect();
        let mut known = self.formula_columns(old);
        let others = self.schedule_columns(new.category);
        for at in 0..known.len() {
            let column = known[at].0;
            if !matches!(column, Column::Calculated(_)) {
                continue;
            }
            let Some(field) = new.fields.iter().find(|f| f.column == column) else {
                continue;
            };
            let name = field.heading.clone();
            if name == known[at].1 {
                continue;
            }
            let kept = new.calculations.iter_mut().zip(&kept).filter(|(_, k)| **k);
            for (new, _) in kept {
                let formula = respelled(&new.formula, &known, at, &name)?;
                if formula != new.formula && others.iter().any(|(_, n, _)| *n == name) {
                    return Err(Error::DuplicateName(name));
                }
                new.formula = formula;
            }
            known[at].1 = name;
        }
        Ok(())
    }
}

/// Text with columns by name in braces, with another name for one of them.
fn in_template(text: &str, old: &str, new: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        let name = match name.trim().eq_ignore_ascii_case(old) {
            true => new,
            false => name,
        };
        out += &format!("{before}{{{name}}}");
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_braces_are_changed() {
        let text = "{Mark}: { rate } {Rates";
        assert_eq!(in_template(text, "Rate", "Cost"), "{Mark}: {Cost} {Rates");
    }
}
