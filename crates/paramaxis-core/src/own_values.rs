//! Parameters of the project's own on views, sheets and schedules.

use crate::browse::{Arrangement, Fact, Listed, Shelf};
use crate::model::{Record, Values};
use crate::parameter::Binding;
use crate::{
    Category, Document, ElementId, Error, Parameter, ParameterId, ParameterScope, Result, Side,
    Transaction, Value,
};

impl Category {
    /// Those of views, sheets and schedules, which are nothing built.
    pub const LISTED: [Self; 3] = [Self::Views, Self::Sheets, Self::Schedules];

    /// Whether what is in it is listed in the browser rather than built.
    pub fn is_listed(self) -> bool {
        Self::LISTED.contains(&self)
    }
}

impl Shelf {
    /// What its contents are given parameters as.
    pub fn category(self) -> Category {
        match self {
            Self::Views => Category::Views,
            Self::Sheets => Category::Sheets,
            Self::Schedules => Category::Schedules,
        }
    }
}

impl Listed {
    pub fn category(self) -> Category {
        match self {
            Self::Sheet(_) | Self::Upright(Some(Side::Sheet(_))) => Category::Sheets,
            Self::Schedule(_) => Category::Schedules,
            Self::Plan(_) | Self::Upright(_) => Category::Views,
        }
    }
}

/// What a record holds of these, if it is of a view, sheet or schedule.
pub(crate) fn own_values(record: &mut Record) -> Option<(Category, &mut Values)> {
    Some(match record {
        Record::View(v) => (Category::Views, &mut v.values),
        Record::Upright(u) => (Category::Views, &mut u.values),
        Record::Sheet(s) => (Category::Sheets, &mut s.values),
        Record::Schedule(s) => (Category::Schedules, &mut s.values),
        _ => return None,
    })
}

impl Arrangement {
    /// Goes by something else than a parameter that has gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        let keep = |fact: Fact| !matches!(fact, Fact::Own(id) if gone(id));
        self.rules.retain(|r| keep(r.fact));
        self.groups.retain(|g| keep(g.by));
        if !keep(self.sort) {
            self.sort = Self::new(self.shelf, "").sort;
        }
    }
}

impl Document {
    /// Those of the project's parameters that are for a category of views,
    /// sheets or schedules, by name.
    pub fn parameters_for(&self, category: Category) -> Vec<ElementId> {
        let mut all = self.project_parameters();
        all.retain(|id| {
            let binding = self.user_parameter(*id).map(|p| &p.binding);
            matches!(binding, Ok(Binding::Categories(on)) if on.contains(&category))
        });
        all
    }

    /// What a view, sheet or schedule has been given, or nothing if there is no
    /// such thing.
    fn values_on(&self, of: Listed) -> Option<&Values> {
        let record = match of {
            Listed::Upright(Some(Side::Sheet(id)))
            | Listed::Plan(id)
            | Listed::Sheet(id)
            | Listed::Schedule(id) => self.record(id).ok()?,
            Listed::Upright(side) => {
                let mut all = self.others();
                all.find(|(_, r)| matches!(r, Record::Upright(u) if u.on == side))?
                    .1
            }
        };
        match record {
            Record::View(v) => Some(&v.values),
            Record::Upright(u) => Some(&u.values),
            Record::Sheet(s) => Some(&s.values),
            Record::Schedule(s) => Some(&s.values),
            _ => None,
        }
    }

    /// What a view, sheet or schedule has for one of the project's parameters.
    pub fn own_value(&self, of: Listed, parameter: ElementId) -> Option<Value> {
        let found = self.values_on(of)?.get(&ParameterId::User(parameter));
        found.cloned()
    }

    /// The project's parameters that a view, sheet or schedule has.
    pub fn own_parameters(&self, of: Listed) -> Vec<Parameter> {
        let all = self.parameters_for(of.category()).into_iter();
        let all = all.filter_map(|id| {
            let p = self.user_parameter(id).ok()?;
            Some(Parameter {
                id: ParameterId::User(id),
                name: p.def.name.clone(),
                data_type: p.def.data_type,
                group: p.def.group,
                scope: p.def.scope,
                source: p.source(),
                value: self.own_value(of, id),
                read_only: false,
            })
        });
        all.collect()
    }

    pub(crate) fn check_own_values(&self, category: Category, values: &Values) -> Result<()> {
        for (id, value) in values {
            let ParameterId::User(id) = id else {
                return Err(Error::InvalidValue(
                    "views and sheets only have parameters of the project".into(),
                ));
            };
            let p = self.user_parameter(*id)?;
            let is_for = matches!(&p.binding, Binding::Categories(on) if on.contains(&category));
            if !is_for || p.def.scope != ParameterScope::Instance {
                return Err(Error::NotApplicable {
                    parameter: p.def.name.clone(),
                });
            }
            self.check_value(value, p.def.data_type, &p.def.name)?;
        }
        Ok(())
    }

    /// All that a shelf of the browser can be sorted by, and what to call it.
    pub fn facts_for(&self, shelf: Shelf) -> Vec<(Fact, String)> {
        let usual = shelf.facts().iter().map(|f| (*f, f.name().to_string()));
        let own = self.parameters_for(shelf.category()).into_iter();
        let own = own.filter_map(|id| Some((Fact::Own(id), self.name(id).ok()?.to_string())));
        usual.chain(own).collect()
    }

    /// A value the way that people write it, with its unit.
    pub fn in_words(&self, value: &Value) -> String {
        // Enough places to be exact for real buildings, without trailing noise.
        let number = |v: f64, unit: &str| format!("{}{unit}", (v * 1000.0).round() / 1000.0);
        match value {
            Value::Element(None) | Value::Material(None) => String::new(),
            Value::Length(v) => number(*v, " mm"),
            Value::Area(v) => number(v / 1e6, " m²"),
            Value::Volume(v) => number(v / 1e9, " m³"),
            Value::Angle(v) => number(v.to_degrees(), "°"),
            Value::Number(v) | Value::Currency(v) => number(*v, ""),
            Value::Integer(v) => v.to_string(),
            Value::YesNo(v) => if *v { "Yes" } else { "No" }.into(),
            Value::Text(v) | Value::Url(v) | Value::Choice(v) => v.clone(),
            Value::Element(Some(id)) | Value::Material(Some(id)) => {
                self.name(*id).unwrap_or_default().into()
            }
        }
    }
}

impl Transaction<'_> {
    /// Gives a view, sheet or schedule a value for one of the project's
    /// parameters, or takes it away.
    pub fn set_own_value(
        &mut self,
        of: Listed,
        parameter: ElementId,
        value: Option<Value>,
    ) -> Result<()> {
        let value = value.filter(|v| !matches!(v, Value::Text(t) | Value::Url(t) if t.is_empty()));
        let has = self.own_parameters(of);
        if !has.iter().any(|p| p.id == ParameterId::User(parameter)) {
            let name = self.user_parameter(parameter)?.def.name.clone();
            return Err(Error::NotApplicable { parameter: name });
        }
        if self.own_value(of, parameter) == value {
            return Ok(());
        }
        let put = |values: &mut Values| match value {
            Some(value) => drop(values.insert(ParameterId::User(parameter), value)),
            None => drop(values.remove(&ParameterId::User(parameter))),
        };
        match of {
            Listed::Upright(side) if !matches!(side, Some(Side::Sheet(_))) => {
                // Only views that there are.
                match side {
                    Some(Side::Section(id)) => drop(self.section(id)?),
                    Some(Side::Model(id)) => self.check_named_view(id)?,
                    _ => {}
                }
                self.update_upright(side, |u| put(&mut u.values))
            }
            Listed::Plan(id)
            | Listed::Sheet(id)
            | Listed::Schedule(id)
            | Listed::Upright(Some(Side::Sheet(id))) => {
                let mut record = self.record(id)?.clone();
                let Some((category, values)) =
                    own_values(&mut record).filter(|(c, _)| *c == of.category())
                else {
                    return Err(Error::InvalidValue(format!(
                        "{id} is not a view, sheet or schedule"
                    )));
                };
                put(values);
                let values = values.clone();
                self.check_own_values(category, &values)?;
                self.write(id, Some(record));
                Ok(())
            }
            Listed::Upright(_) => unreachable!("those were dealt with"),
        }
    }
}
