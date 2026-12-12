//! Schedules: tables of the elements in a category.

use std::cmp::Ordering;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::document::Derived;
use crate::transaction::check_name;
use crate::{
    BuildingModel, BuiltIn, Category, DataType, Document, ElementId, Error, ParameterId,
    ParameterScope, Result, Value,
};

/// What a column shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Column {
    /// Of the element, or of its type.
    Parameter(ParameterId),
    Family,
    Type,
    /// How many elements the row stands for.
    Count,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleField {
    pub column: Column,
    pub heading: String,
    /// Add its values up in footers, and in rows that stand for several elements.
    pub total: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Test {
    Equals,
    DoesNotEqual,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Contains,
    DoesNotContain,
    BeginsWith,
    EndsWith,
    HasValue,
    HasNoValue,
}

impl Test {
    pub const ALL: [Self; 12] = [
        Self::Equals,
        Self::DoesNotEqual,
        Self::Greater,
        Self::GreaterOrEqual,
        Self::Less,
        Self::LessOrEqual,
        Self::Contains,
        Self::DoesNotContain,
        Self::BeginsWith,
        Self::EndsWith,
        Self::HasValue,
        Self::HasNoValue,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Equals => "equals",
            Self::DoesNotEqual => "does not equal",
            Self::Greater => "is greater than",
            Self::GreaterOrEqual => "is at least",
            Self::Less => "is less than",
            Self::LessOrEqual => "is at most",
            Self::Contains => "contains",
            Self::DoesNotContain => "does not contain",
            Self::BeginsWith => "begins with",
            Self::EndsWith => "ends with",
            Self::HasValue => "has a value",
            Self::HasNoValue => "has no value",
        }
    }

    /// Whether it compares with anything.
    pub fn needs_value(self) -> bool {
        !matches!(self, Self::HasValue | Self::HasNoValue)
    }

    fn passes(self, value: Option<&Value>, than: &Value) -> bool {
        let text = |v: &Value| match v {
            Value::Text(t) | Value::Url(t) | Value::Choice(t) => t.to_lowercase(),
            _ => String::new(),
        };
        let blank = value.is_none_or(is_blank);
        match self {
            Self::HasValue => return !blank,
            Self::HasNoValue => return blank,
            _ => {}
        }
        let Some(value) = value else {
            return matches!(self, Self::DoesNotEqual | Self::DoesNotContain);
        };
        let order = compare(value, than);
        match self {
            Self::Equals => order.is_eq(),
            Self::DoesNotEqual => order.is_ne(),
            Self::Greater => order.is_gt(),
            Self::GreaterOrEqual => order.is_ge(),
            Self::Less => order.is_lt(),
            Self::LessOrEqual => order.is_le(),
            Self::Contains => text(value).contains(&text(than)),
            Self::DoesNotContain => !text(value).contains(&text(than)),
            Self::BeginsWith => text(value).starts_with(&text(than)),
            Self::EndsWith => text(value).ends_with(&text(than)),
            Self::HasValue | Self::HasNoValue => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleFilter {
    pub column: Column,
    pub test: Test,
    /// Ignored by tests that need none. Levels are compared by name.
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleSort {
    pub column: Column,
    pub descending: bool,
    /// Put the value in a row of its own above each group.
    pub header: bool,
    /// Put a count and totals below each group.
    pub footer: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub name: String,
    pub category: Category,
    pub fields: Vec<ScheduleField>,
    /// All must pass.
    pub filters: Vec<ScheduleFilter>,
    /// Most important first.
    pub sorting: Vec<ScheduleSort>,
    /// A row for each element, rather than one for all that sort alike.
    pub itemize: bool,
    pub grand_total: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleRow {
    /// One element, or several alike.
    Elements(Vec<ElementId>),
    Header(String),
    /// The count, and the total of each field that has one.
    Footer {
        title: String,
        count: usize,
        totals: Vec<Option<Value>>,
    },
}

/// Most filters and levels of sorting that a schedule can have.
const MAX_RULES: usize = 8;

fn is_blank(value: &Value) -> bool {
    match value {
        Value::Text(t) | Value::Url(t) | Value::Choice(t) => t.is_empty(),
        Value::Element(id) | Value::Material(id) => id.is_none(),
        _ => false,
    }
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Length(v)
        | Value::Area(v)
        | Value::Volume(v)
        | Value::Angle(v)
        | Value::Number(v)
        | Value::Currency(v) => Some(*v),
        Value::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

/// Orders values of the same kind, with numbers inside text in number order.
fn compare(a: &Value, b: &Value) -> Ordering {
    if let (Some(a), Some(b)) = (number(a), number(b)) {
        // Closer than a thousandth is the same, as that is all that is shown.
        return if (a - b).abs() < 1e-3 {
            Ordering::Equal
        } else {
            a.total_cmp(&b)
        };
    }
    match (a, b) {
        (
            Value::Text(a) | Value::Url(a) | Value::Choice(a),
            Value::Text(b) | Value::Url(b) | Value::Choice(b),
        ) => natural(a, b),
        (Value::YesNo(a), Value::YesNo(b)) => a.cmp(b),
        (Value::Element(a) | Value::Material(a), Value::Element(b) | Value::Material(b)) => {
            a.cmp(b)
        }
        _ => Ordering::Less,
    }
}

/// Compares text so that 2 comes before 10, ignoring case.
pub(crate) fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    let digits = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
        let mut found = String::new();
        while let Some(c) = chars.next_if(char::is_ascii_digit) {
            found.push(c);
        }
        let trimmed = found.trim_start_matches('0');
        (trimmed.len(), trimmed.to_string())
    };
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let order = digits(&mut a).cmp(&digits(&mut b));
                if order.is_ne() {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order.is_ne() {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Adds values of one kind together.
fn sum(values: impl Iterator<Item = Option<Value>>) -> Option<Value> {
    let mut total: Option<Value> = None;
    for value in values.flatten() {
        total = match (total, value) {
            (None, v) => number(&v).map(|_| v),
            (Some(Value::Length(a)), Value::Length(b)) => Some(Value::Length(a + b)),
            (Some(Value::Area(a)), Value::Area(b)) => Some(Value::Area(a + b)),
            (Some(Value::Volume(a)), Value::Volume(b)) => Some(Value::Volume(a + b)),
            (Some(Value::Angle(a)), Value::Angle(b)) => Some(Value::Angle(a + b)),
            (Some(Value::Number(a)), Value::Number(b)) => Some(Value::Number(a + b)),
            (Some(Value::Currency(a)), Value::Currency(b)) => Some(Value::Currency(a + b)),
            (Some(Value::Integer(a)), Value::Integer(b)) => {
                Some(Value::Integer(a.saturating_add(b)))
            }
            (total, _) => total,
        };
    }
    total
}

impl Schedule {
    /// A useful starting point for a category.
    pub fn standard(category: Category) -> Self {
        use BuiltIn as B;
        let columns: &[(Column, &str, bool)] = &match category {
            Category::Walls => vec![
                (Column::Parameter(B::Mark.into()), "Mark", false),
                (
                    Column::Parameter(B::BaseConstraint.into()),
                    "Base level",
                    false,
                ),
                (Column::Type, "Type", false),
                (Column::Parameter(B::Length.into()), "Length", true),
                (
                    Column::Parameter(B::UnconnectedHeight.into()),
                    "Height",
                    false,
                ),
                (Column::Parameter(B::Area.into()), "Area", true),
                (Column::Parameter(B::Volume.into()), "Volume", true),
            ],
            Category::Doors | Category::Windows => vec![
                (Column::Parameter(B::Mark.into()), "Mark", false),
                (Column::Parameter(B::Level.into()), "Level", false),
                (Column::Type, "Type", false),
                (Column::Parameter(B::Width.into()), "Width", false),
                (Column::Parameter(B::Height.into()), "Height", false),
                (
                    Column::Parameter(B::SillHeight.into()),
                    "Sill height",
                    false,
                ),
                (Column::Parameter(B::Comments.into()), "Comments", false),
            ],
            Category::Rooms => vec![
                (Column::Parameter(B::Number.into()), "Number", false),
                (Column::Parameter(B::Name.into()), "Name", false),
                (Column::Parameter(B::Level.into()), "Level", false),
                (Column::Parameter(B::Area.into()), "Area", true),
                (Column::Parameter(B::Perimeter.into()), "Perimeter", false),
                (Column::Parameter(B::Department.into()), "Department", false),
            ],
            Category::Areas => vec![
                (Column::Parameter(B::Number.into()), "Number", false),
                (Column::Parameter(B::Name.into()), "Name", false),
                (Column::Parameter(B::Level.into()), "Level", false),
                (Column::Parameter(B::Area.into()), "Area", true),
                (Column::Parameter(B::Comments.into()), "Comments", false),
            ],
            Category::Floors | Category::Roofs | Category::Ceilings => vec![
                (Column::Parameter(B::Mark.into()), "Mark", false),
                (Column::Parameter(B::Level.into()), "Level", false),
                (Column::Type, "Type", false),
                (Column::Parameter(B::Area.into()), "Area", true),
                (Column::Parameter(B::Volume.into()), "Volume", true),
            ],
            _ => vec![
                (Column::Type, "Type", false),
                (Column::Count, "Count", false),
            ],
        };
        let singular = category.name().strip_suffix('s').unwrap_or(category.name());
        let fields = columns
            .iter()
            .map(|(column, heading, total)| ScheduleField {
                column: *column,
                heading: (*heading).into(),
                total: *total,
            });
        Self {
            name: format!("{singular} Schedule"),
            category,
            fields: fields.collect(),
            filters: vec![],
            sorting: vec![],
            itemize: true,
            grand_total: false,
        }
    }

    pub(crate) fn columns(&self) -> impl Iterator<Item = Column> {
        let fields = self.fields.iter().map(|f| f.column);
        let filters = self.filters.iter().map(|f| f.column);
        let sorting = self.sorting.iter().map(|s| s.column);
        fields.chain(filters).chain(sorting)
    }

    /// Removes whatever refers to a parameter that has gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        let keep = |column: &Column| !matches!(column, Column::Parameter(ParameterId::User(id)) if gone(*id));
        self.fields.retain(|f| keep(&f.column));
        self.filters.retain(|f| keep(&f.column));
        self.sorting.retain(|s| keep(&s.column));
    }

    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        check_name(&self.name)?;
        check_rules(doc, &self.filters)?;
        if self.filters.len() > MAX_RULES || self.sorting.len() > MAX_RULES {
            return Err(Error::InvalidValue(format!(
                "a schedule can have up to {MAX_RULES} filters, and as many levels of sorting"
            )));
        }
        for column in self.columns() {
            if let Column::Parameter(ParameterId::User(id)) = column {
                doc.user_parameter(id)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn check_rules(doc: &Document, rules: &[ScheduleFilter]) -> Result<()> {
    for rule in rules {
        if let Column::Parameter(ParameterId::User(id)) = rule.column {
            doc.user_parameter(id)?;
        }
        if rule.test.needs_value() {
            // Fails only for NaN and the like, as the value is of its own type.
            rule.value.check(rule.value.data_type(), "filter")?;
        }
    }
    Ok(())
}

impl Document {
    /// Every schedule, in order of creation.
    pub fn schedules(&self) -> Vec<ElementId> {
        let schedules = self.others().filter(|(_, r)| r.as_schedule().is_some());
        schedules.map(|(id, _)| id).collect()
    }

    /// The columns that a schedule of a category can have, with their names
    /// and what they hold.
    pub fn schedule_columns(&self, category: Category) -> Vec<(Column, String, DataType)> {
        let mut columns = vec![
            (Column::Family, "Family".to_string(), DataType::Text),
            (Column::Type, "Type".to_string(), DataType::Text),
            (Column::Count, "Count".to_string(), DataType::Integer),
        ];
        let built_in = Self::built_ins_of(category);
        columns.extend(built_in.map(|b| {
            let column = Column::Parameter(b.into());
            (column, b.name().to_string(), b.data_type())
        }));
        columns.extend(self.parameters_of(category).map(|(id, p)| {
            let column = Column::Parameter(id.into());
            (column, p.def.name.clone(), p.def.data_type)
        }));
        columns
    }

    /// What a column holds for some elements, if they agree. Numbers are added
    /// up if `total`.
    pub fn schedule_value(
        &self,
        elements: &[ElementId],
        column: Column,
        total: bool,
        model: &BuildingModel,
    ) -> Option<Value> {
        let derived = Derived::new(self, Some(model), false);
        self.combined(elements, column, total, &derived)
    }

    fn combined(
        &self,
        elements: &[ElementId],
        column: Column,
        total: bool,
        derived: &Derived<'_>,
    ) -> Option<Value> {
        if column == Column::Count {
            return Some(Value::Integer(elements.len() as i64));
        }
        let mut values = elements
            .iter()
            .map(|id| self.value_in(*id, column, derived));
        if total && elements.len() > 1 {
            return sum(values);
        }
        let first = values.next()??;
        values.all(|v| v.as_ref() == Some(&first)).then_some(first)
    }

    /// One element's value. Levels come as they are, to be shown by name.
    fn value_in(&self, id: ElementId, column: Column, derived: &Derived<'_>) -> Option<Value> {
        let name = |id| self.name(id).ok().map(|n| Value::Text(n.into()));
        match column {
            Column::Count => Some(Value::Integer(1)),
            Column::Family => name(self.family_of(id).ok()?),
            Column::Type => name(self.type_of(id).ok()?),
            Column::Parameter(parameter) => {
                let scope = match parameter {
                    ParameterId::BuiltIn(b) => b.scope(),
                    ParameterId::User(p) => self.user_parameter(p).ok()?.def.scope,
                };
                let target = match scope {
                    ParameterScope::Type => self.type_of(id).ok()?,
                    ParameterScope::Instance => id,
                };
                self.value_with(target, parameter, derived).ok()?
            }
        }
    }

    /// A value to sort and filter by: elements by name, or for levels by height.
    fn named(&self, value: Option<Value>) -> Option<Value> {
        match value {
            Some(Value::Element(Some(id)) | Value::Material(Some(id))) => {
                Some(Value::Text(self.name(id).unwrap_or_default().into()))
            }
            other => other,
        }
    }

    pub(crate) fn passes(
        &self,
        id: ElementId,
        rules: &[ScheduleFilter],
        derived: &Derived<'_>,
    ) -> bool {
        rules.iter().all(|f| {
            let value = self.named(self.value_in(id, f.column, derived));
            f.test.passes(value.as_ref(), &f.value)
        })
    }

    /// The rows of a schedule.
    pub fn schedule_rows(&self, id: ElementId, model: &BuildingModel) -> Result<Vec<ScheduleRow>> {
        let schedule = self.schedule(id)?;
        let derived = Derived::new(self, Some(model), false);
        let types: HashSet<_> = self.types_in(schedule.category).into_iter().collect();
        let instances = self.instances().filter(|(_, i)| types.contains(&i.type_id));
        let instances = instances.filter(|(id, i)| model.includes_instance(self, *id, i));
        let passes = |id: &ElementId| self.passes(*id, &schedule.filters, &derived);
        let elements: Vec<_> = instances.map(|(id, _)| id).filter(passes).collect();

        // Values to sort by are worked out once each, not at every comparison.
        let mut rows: Vec<(Vec<Option<Value>>, ElementId)> = elements
            .into_iter()
            .map(|id| {
                let keys = schedule.sorting.iter();
                let keys = keys.map(|s| self.named(self.value_in(id, s.column, &derived)));
                (keys.collect(), id)
            })
            .collect();
        let order = |a: &Option<Value>, b: &Option<Value>| match (a, b) {
            (Some(a), Some(b)) => compare(a, b),
            (a, b) => a.is_some().cmp(&b.is_some()),
        };
        rows.sort_by(|(a, _), (b, _)| {
            let mut keys = a.iter().zip(b).zip(&schedule.sorting);
            keys.find_map(|((a, b), sort)| {
                let order = order(a, b);
                let order = if sort.descending {
                    order.reverse()
                } else {
                    order
                };
                order.is_ne().then_some(order)
            })
            .unwrap_or(Ordering::Equal)
        });

        let mut out = vec![];
        self.group_rows(schedule, &rows, 0, &derived, &mut out);
        if schedule.grand_total {
            let all: Vec<_> = rows.iter().map(|(_, id)| *id).collect();
            out.push(self.footer(schedule, "Grand total".into(), &all, &derived));
        }
        Ok(out)
    }

    /// Adds rows that agree on the first `depth` sort keys.
    fn group_rows(
        &self,
        schedule: &Schedule,
        rows: &[(Vec<Option<Value>>, ElementId)],
        depth: usize,
        derived: &Derived<'_>,
        out: &mut Vec<ScheduleRow>,
    ) {
        let ids = || rows.iter().map(|(_, id)| *id);
        let Some(sort) = schedule.sorting.get(depth) else {
            if schedule.itemize {
                out.extend(ids().map(|id| ScheduleRow::Elements(vec![id])));
            } else if !rows.is_empty() {
                out.push(ScheduleRow::Elements(ids().collect()));
            }
            return;
        };
        let same = |a: &Option<Value>, b: &Option<Value>| match (a, b) {
            (Some(a), Some(b)) => compare(a, b).is_eq(),
            (a, b) => a.is_none() && b.is_none(),
        };
        for group in rows.chunk_by(|(a, _), (b, _)| same(&a[depth], &b[depth])) {
            let value = group[0].0[depth].as_ref();
            let title = value.map_or(String::new(), plain);
            if sort.header {
                out.push(ScheduleRow::Header(title.clone()));
            }
            self.group_rows(schedule, group, depth + 1, derived, out);
            if sort.footer {
                let all: Vec<_> = group.iter().map(|(_, id)| *id).collect();
                out.push(self.footer(schedule, title, &all, derived));
            }
        }
    }

    fn footer(
        &self,
        schedule: &Schedule,
        title: String,
        elements: &[ElementId],
        derived: &Derived<'_>,
    ) -> ScheduleRow {
        let total = |f: &ScheduleField| {
            let values = elements
                .iter()
                .map(|id| self.value_in(*id, f.column, derived));
            if f.total { sum(values) } else { None }
        };
        ScheduleRow::Footer {
            title,
            count: elements.len(),
            totals: schedule.fields.iter().map(total).collect(),
        }
    }
}

/// A value as the title of a group.
fn plain(value: &Value) -> String {
    match value {
        Value::Text(t) | Value::Url(t) | Value::Choice(t) => t.clone(),
        Value::YesNo(v) => if *v { "Yes" } else { "No" }.into(),
        Value::Area(v) => format!("{:.2} m²", v / 1e6),
        Value::Volume(v) => format!("{:.3} m³", v / 1e9),
        Value::Length(v) => format!("{v:.0} mm"),
        other => number(other).map_or(String::new(), |v| v.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_sorts_as_people_expect() {
        let mut names = ["D10", "d2", "D1", "A", "D02b", "D2a", ""];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["", "A", "D1", "d2", "D2a", "D02b", "D10"]);
        assert_eq!(
            natural("99999999999999999999999", "100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn only_like_is_added_to_like() {
        let values = [
            Some(Value::Area(2.0)),
            None,
            Some(Value::Text("x".into())),
            Some(Value::Area(3.0)),
        ];
        assert_eq!(sum(values.into_iter()), Some(Value::Area(5.0)));
        assert_eq!(sum([Some(Value::Text("x".into()))].into_iter()), None);
    }
}
