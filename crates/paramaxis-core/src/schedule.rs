//! Schedules: tables of the elements in a category.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::document::Derived;
use crate::formula::{Formula, Symbol, is_referable};
use crate::transaction::check_name;
use crate::{
    BuildingModel, BuiltIn, Category, Color, DataType, Document, ElementId, Error, Moment,
    ParameterId, ParameterScope, PhaseFilter, Result, Value,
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
    /// Worked out from the others, by its place in [`Schedule::calculations`].
    Calculated(usize),
}

/// A column worked out from others.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calculation {
    /// Such as `Area * 2`, with columns by name. With braces it is text to fill
    /// in instead, such as `{Mark} ({Type})`.
    pub formula: String,
    /// Shows that as a percentage of what it comes to in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<Share>,
}

/// What a percentage is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Share {
    /// Of those that have the same in this column, or of everything listed.
    pub by: Option<Column>,
}

impl Calculation {
    pub fn new(formula: impl Into<String>) -> Self {
        Self {
            formula: formula.into(),
            share: None,
        }
    }
}

/// Cells to pick out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Highlight {
    pub test: Test,
    pub value: Value,
    pub color: Color,
}

/// A calculation ready to use.
#[derive(Debug, Clone)]
enum Ready {
    Formula(Formula, DataType),
    /// Text, and the columns that go between its parts.
    Template(Vec<String>, Vec<Column>),
}

/// Every calculation of a schedule, worked out as far as can be without
/// looking at one element.
#[derive(Debug, Clone, Default)]
pub struct Worked {
    ready: Vec<Result<Ready>>,
    /// What formulas refer to by number.
    columns: Vec<Column>,
    /// For each that shows percentages, those of the elements listed.
    shares: Vec<Option<HashMap<ElementId, f64>>>,
}

impl Ready {
    fn kind(&self) -> DataType {
        match self {
            Self::Formula(_, kind) => *kind,
            Self::Template(..) => DataType::Text,
        }
    }
}

type Known = [(Column, String, DataType)];

fn is_taken(known: &Known, name: &str) -> bool {
    known.iter().any(|(_, n, _)| n.eq_ignore_ascii_case(name))
}

/// Makes sense of a formula, or of text with columns in braces.
fn get_ready(text: &str, known: &Known) -> Result<Ready> {
    if !text.contains('{') {
        let symbols = Document::column_symbols(known);
        // Whatever kind of value it makes, the column is of that.
        let mut problem = None;
        for kind in [
            DataType::Number,
            DataType::Length,
            DataType::Area,
            DataType::Volume,
            DataType::Angle,
            DataType::Currency,
            DataType::YesNo,
            DataType::Text,
        ] {
            match Formula::parse(text, &symbols, kind) {
                Ok(formula) => return Ok(Ready::Formula(formula, kind)),
                Err(error) => {
                    problem.get_or_insert(error);
                }
            }
        }
        return Err(problem.unwrap_or(Error::Formula("it is empty".into())));
    }
    let (mut parts, mut columns) = (vec![], vec![]);
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after
            .split_once('}')
            .ok_or(Error::Formula("expected '}'".into()))?;
        let wanted = name.trim();
        let found = known
            .iter()
            .find(|(_, n, _)| n.eq_ignore_ascii_case(wanted));
        let found = found.ok_or_else(|| Error::Formula(format!("there is no {wanted:?}")))?;
        parts.push(before.to_string());
        columns.push(found.0);
        rest = after;
    }
    parts.push(rest.to_string());
    Ok(Ready::Template(parts, columns))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleField {
    pub column: Column,
    pub heading: String,
    /// Add its values up in footers, and in rows that stand for several elements.
    pub total: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Highlight>,
    /// In millimetres on paper, or as wide as it needs to be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Numbers go to the right and the rest to the left, unless it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<CellAlign>,
    /// Whether it is only there to filter, sort or work things out by.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Another heading above its own, which goes across all the columns side
    /// by side that have the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
}

impl ScheduleField {
    pub fn new(column: Column, heading: impl Into<String>) -> Self {
        Self {
            column,
            heading: heading.into(),
            total: false,
            highlight: None,
            width: None,
            align: None,
            hidden: false,
            over: None,
        }
    }
}

/// Which side of its column something is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CellAlign {
    Left,
    Centre,
    Right,
}

/// How a schedule is laid out, besides its columns.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleLook {
    /// Leaves out the name above it on sheets.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_title: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_headings: bool,
    /// Every other row on a tint.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stripes: bool,
    /// An empty row under the headings.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gap: bool,
    /// Leaves out the lines between rows and between columns.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_lines: bool,
    /// What stripes are, if not grey.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tint: Option<Color>,
    /// The least that a row is, in millimetres on paper. One is never too low
    /// for what is in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<f64>,
    /// How tall capitals are in the title, in headings and in the rest, in
    /// millimetres on paper.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headings: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<f64>,
    /// The least that a row of headings is, if not as for the rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading_row: Option<f64>,
    /// Whether the title, the headings and the rest are bold, italic or
    /// underlined.
    #[serde(skip_serializing_if = "is_plain")]
    pub title_look: crate::Lettering,
    #[serde(skip_serializing_if = "is_plain")]
    pub headings_look: crate::Lettering,
    #[serde(skip_serializing_if = "is_plain")]
    pub text_look: crate::Lettering,
}

fn is_plain(look: &crate::Lettering) -> bool {
    *look == crate::Lettering::default()
}

impl ScheduleLook {
    fn check(&self) -> Result<()> {
        let [least, most] = [1.0, 50.0];
        let mut sizes = [self.title, self.headings, self.text].into_iter().flatten();
        if sizes.any(|s| !(least..=most).contains(&s)) {
            return Err(Error::InvalidValue(format!(
                "lettering in a schedule is between {least} and {most} mm on paper"
            )));
        }
        let [least, most] = [2.0, 200.0];
        let mut rows = [self.row, self.heading_row].into_iter().flatten();
        if rows.any(|r| !(least..=most).contains(&r)) {
            return Err(Error::InvalidValue(format!(
                "a row is between {least} and {most} mm on paper"
            )));
        }
        let looks = [self.title_look, self.headings_look, self.text_look];
        if looks.iter().any(|l| l.raised || l.lowered || l.capitals) {
            return Err(Error::InvalidValue(
                "lettering in a schedule can be bold, italic or underlined only".into(),
            ));
        }
        Ok(())
    }
}

fn is_usual(look: &ScheduleLook) -> bool {
    *look == ScheduleLook::default()
}

/// The narrowest and widest that a column can be, in millimetres on paper.
pub const COLUMN_WIDTHS: (f64, f64) = (4.0, 500.0);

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
    /// Leave an empty row after each group.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blank: bool,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calculations: Vec<Calculation>,
    /// The phase it lists things in, or the last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<ElementId>,
    /// Which of them, by how they stand then.
    #[serde(default = "complete", skip_serializing_if = "is_complete")]
    pub phase_filter: PhaseFilter,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub look: ScheduleLook,
    /// Whether it lists, on a sheet, only what the views there show.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_sheet: bool,
    /// What the project's own parameters are on it.
    #[serde(
        with = "crate::model::pairs",
        default,
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    pub values: std::collections::BTreeMap<crate::ParameterId, crate::Value>,
}

impl Document {
    /// Whether lists of views or sheets have a parameter.
    fn lists_have(parameter: BuiltIn) -> bool {
        let both = [Category::Views, Category::Sheets];
        both.iter()
            .any(|c| Self::instance_built_ins(*c).contains(&parameter))
    }
}

/// What a schedule of views or sheets lists, rather than elements.
pub(crate) fn lists(category: Category) -> Option<crate::browse::Shelf> {
    match category {
        Category::Views => Some(crate::browse::Shelf::Views),
        Category::Sheets => Some(crate::browse::Shelf::Sheets),
        _ => None,
    }
}

fn complete() -> PhaseFilter {
    PhaseFilter::ShowComplete
}

fn is_complete(filter: &PhaseFilter) -> bool {
    *filter == complete()
}

#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleRow {
    /// One element, or several alike.
    Elements(Vec<ElementId>),
    Header(String),
    /// An empty one, between groups.
    Blank,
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

pub(crate) fn number(value: &Value) -> Option<f64> {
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
pub(crate) fn compare(a: &Value, b: &Value) -> Ordering {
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
            Category::Floors | Category::Roofs | Category::Ceilings | Category::Soffits => vec![
                (Column::Parameter(B::Mark.into()), "Mark", false),
                (Column::Parameter(B::Level.into()), "Level", false),
                (Column::Type, "Type", false),
                (Column::Parameter(B::Area.into()), "Area", true),
                (Column::Parameter(B::Volume.into()), "Volume", true),
            ],
            Category::ElectricalCircuits => vec![
                (Column::Parameter(B::CircuitNumber.into()), "Circuit", false),
                (Column::Parameter(B::LoadName.into()), "Load Name", false),
                (Column::Parameter(B::ApparentLoad.into()), "Load (VA)", true),
                (
                    Column::Parameter(B::CircuitCurrent.into()),
                    "Current (A)",
                    true,
                ),
                (
                    Column::Parameter(B::CircuitRating.into()),
                    "Rating (A)",
                    false,
                ),
            ],
            Category::Symbols => vec![
                (Column::Type, "Type", false),
                (Column::Parameter(B::ViewName.into()), "View Name", false),
                (Column::Count, "Count", false),
            ],
            Category::Sheets => vec![
                (
                    Column::Parameter(B::SheetNumber.into()),
                    "Sheet Number",
                    false,
                ),
                (Column::Parameter(B::SheetName.into()), "Sheet Name", false),
                (Column::Parameter(B::SheetIssueDate.into()), "Date", false),
            ],
            Category::Views => vec![
                (Column::Parameter(B::ViewName.into()), "View Name", false),
                (Column::Parameter(B::ViewType.into()), "View Type", false),
                (Column::Parameter(B::ViewScale.into()), "Scale", false),
                (
                    Column::Parameter(B::SheetNumber.into()),
                    "Sheet Number",
                    false,
                ),
                (Column::Parameter(B::SheetName.into()), "Sheet Name", false),
            ],
            _ => vec![
                (Column::Type, "Type", false),
                (Column::Count, "Count", false),
            ],
        };
        let singular = category.name().strip_suffix('s').unwrap_or(category.name());
        let name = match category {
            Category::Sheets => "Sheet List".into(),
            Category::Views => "View List".into(),
            Category::Symbols => "Note Block".into(),
            Category::ElectricalCircuits => "Panel Schedule".into(),
            _ => format!("{singular} Schedule"),
        };
        let first = |b: BuiltIn| ScheduleSort {
            column: Column::Parameter(b.into()),
            descending: false,
            header: false,
            footer: false,
            blank: false,
        };
        let sorting = match category {
            Category::Sheets => vec![first(B::SheetNumber)],
            Category::ElectricalCircuits => vec![first(B::CircuitPanel), first(B::CircuitNumber)],
            Category::Views => vec![first(B::ViewType), first(B::ViewName)],
            _ => vec![],
        };
        let fields = columns
            .iter()
            .map(|(column, heading, total)| ScheduleField {
                total: *total,
                ..ScheduleField::new(*column, *heading)
            });
        // A panel's load is added up below its circuits.
        let grand_total = category == Category::ElectricalCircuits;
        Self {
            name,
            category,
            fields: fields.collect(),
            filters: vec![],
            sorting,
            itemize: true,
            grand_total,
            calculations: vec![],
            phase: None,
            phase_filter: complete(),
            look: ScheduleLook::default(),
            by_sheet: false,
            values: Default::default(),
        }
    }

    pub(crate) fn columns(&self) -> impl Iterator<Item = Column> {
        let fields = self.fields.iter().map(|f| f.column);
        let filters = self.filters.iter().map(|f| f.column);
        let sorting = self.sorting.iter().map(|s| s.column);
        fields.chain(filters).chain(sorting)
    }

    /// Whether a column shows percentages.
    pub fn is_share(&self, column: Column) -> bool {
        let Column::Calculated(i) = column else {
            return false;
        };
        self.calculations.get(i).is_some_and(|c| c.share.is_some())
    }

    /// What a calculated column is called, by the first field that shows it.
    /// The headings above those of its columns, if it has any: each with how
    /// many of the columns that show it goes across, from the first to the
    /// last. Columns without one are by themselves.
    pub fn headings_over(&self) -> Vec<(Option<&str>, usize)> {
        let shown = self.fields.iter().filter(|f| !f.hidden);
        let mut spans: Vec<(Option<&str>, usize)> = vec![];
        for over in shown.map(|f| f.over.as_deref()) {
            match spans.last_mut() {
                Some((last, count)) if over.is_some() && *last == over => *count += 1,
                _ => spans.push((over, 1)),
            }
        }
        match spans.iter().any(|(over, _)| over.is_some()) {
            true => spans,
            false => vec![],
        }
    }

    fn heading_of(&self, column: Column) -> String {
        let field = self.fields.iter().find(|f| f.column == column);
        match (field, column) {
            (Some(field), _) => field.heading.clone(),
            (None, Column::Calculated(i)) => format!("Calculation {}", i + 1),
            _ => String::new(),
        }
    }

    /// Drops calculations that no column, filter or sorting uses any more.
    pub fn drop_unused(&mut self) {
        let mut i = 0;
        while i < self.calculations.len() {
            let gone = Column::Calculated(i);
            let mut by = self.calculations.iter().filter_map(|c| c.share?.by);
            if self.columns().any(|c| c == gone) || by.any(|c| c == gone) {
                i += 1;
                continue;
            }
            self.calculations.remove(i);
            let fields = self.fields.iter_mut().map(|f| &mut f.column);
            let filters = self.filters.iter_mut().map(|f| &mut f.column);
            let sorting = self.sorting.iter_mut().map(|s| &mut s.column);
            let shares = self.calculations.iter_mut();
            let shares = shares.filter_map(|c| c.share.as_mut()?.by.as_mut());
            for column in fields.chain(filters).chain(sorting).chain(shares) {
                if let Column::Calculated(n) = column
                    && *n > i
                {
                    *n -= 1;
                }
            }
            // One before it may have been kept only for this.
            i = 0;
        }
    }

    /// Removes whatever refers to a parameter that has gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        let keep = |column: &Column| !matches!(column, Column::Parameter(ParameterId::User(id)) if gone(*id));
        self.fields.retain(|f| keep(&f.column));
        self.filters.retain(|f| keep(&f.column));
        self.sorting.retain(|s| keep(&s.column));
        for calculation in &mut self.calculations {
            if let Some(share) = &mut calculation.share {
                share.by = share.by.filter(&keep);
            }
        }
    }

    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        check_name(&self.name)?;
        doc.check_own_values(Category::Schedules, &self.values)?;
        check_rules(doc, &self.filters)?;
        self.phase.map_or(Ok(()), |p| doc.phase(p).map(|_| ()))?;
        if self.filters.len() > MAX_RULES || self.sorting.len() > MAX_RULES {
            return Err(Error::InvalidValue(format!(
                "a schedule can have up to {MAX_RULES} filters, and as many levels of sorting"
            )));
        }
        self.look.check()?;
        let (least, most) = COLUMN_WIDTHS;
        let mut widths = self.fields.iter().filter_map(|f| f.width);
        if widths.any(|w| !(least..=most).contains(&w)) {
            return Err(Error::InvalidValue(format!(
                "a column is between {least} and {most} mm wide on paper"
            )));
        }
        for column in self.columns() {
            match column {
                Column::Parameter(ParameterId::User(id)) => drop(doc.user_parameter(id)?),
                Column::Calculated(i) if i >= self.calculations.len() => {
                    return Err(Error::InvalidValue("a calculated column is missing".into()));
                }
                _ => {}
            }
        }
        if self.filters.iter().any(|f| self.is_share(f.column)) {
            return Err(Error::InvalidValue(
                "a schedule cannot be filtered by a percentage, which depends on what it lists"
                    .into(),
            ));
        }
        for by in self.calculations.iter().filter_map(|c| c.share?.by) {
            match by {
                Column::Parameter(ParameterId::User(id)) => drop(doc.user_parameter(id)?),
                Column::Calculated(i) if i >= self.calculations.len() || self.is_share(by) => {
                    return Err(Error::InvalidValue(
                        "a percentage cannot be within that column".into(),
                    ));
                }
                _ => {}
            }
        }
        for highlight in self.fields.iter().filter_map(|f| f.highlight.as_ref()) {
            highlight
                .value
                .check(highlight.value.data_type(), "highlight")?;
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
        // Views, sheets and circuits have no families.
        if lists(category).is_some() || category == Category::ElectricalCircuits {
            columns.drain(..2);
        }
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

    /// The same for a schedule, with what it works out itself.
    pub fn columns_of(&self, schedule: &Schedule) -> Vec<(Column, String, DataType)> {
        let mut columns = self.schedule_columns(schedule.category);
        let calculations = self.calculations(schedule);
        for (i, ready) in calculations.ready.iter().enumerate() {
            let column = Column::Calculated(i);
            let kind = match (&schedule.calculations[i].share, ready) {
                (Some(_), _) => DataType::Number,
                (None, Ok(ready)) => ready.kind(),
                (None, Err(_)) => DataType::Text,
            };
            columns.push((column, schedule.heading_of(column), kind));
        }
        columns
    }

    /// Those of them that formulas can use.
    pub(crate) fn formula_columns(&self, schedule: &Schedule) -> Vec<(Column, String, DataType)> {
        let usable = self.calculations(schedule).columns;
        let all = self.columns_of(schedule).into_iter();
        all.filter(|(c, ..)| usable.contains(c)).collect()
    }

    /// What is wrong with a schedule's formulas, if anything.
    pub(crate) fn check_calculations(&self, schedule: &Schedule) -> Result<()> {
        let mut ready = self.calculations(schedule).ready.into_iter();
        ready.try_for_each(|r| r.map(|_| ()))
    }

    /// Columns as formulas refer to them, with their places as numbers.
    pub(crate) fn column_symbols(known: &[(Column, String, DataType)]) -> Vec<Symbol> {
        let named = known.iter().enumerate();
        let named = named.filter(|(_, (_, name, _))| is_referable(name));
        let symbol = |(i, (_, name, kind)): (usize, &(Column, String, DataType))| Symbol {
            id: ElementId(i as u64),
            name: name.clone(),
            data_type: *kind,
        };
        named.map(symbol).collect()
    }

    fn calculations(&self, schedule: &Schedule) -> Worked {
        let mut known = self.schedule_columns(schedule.category);
        if schedule.calculations.is_empty() {
            return Worked::default();
        }
        let mut ready: Vec<Option<Ready>> = schedule.calculations.iter().map(|_| None).collect();
        // Each can use those that are settled already, whatever their order.
        loop {
            let before = known.len();
            let waiting: Vec<_> = (0..ready.len()).filter(|i| ready[*i].is_none()).collect();
            let mut settled = 0;
            for i in waiting {
                let Ok(found) = get_ready(&schedule.calculations[i].formula, &known) else {
                    continue;
                };
                let kind = found.kind();
                ready[i] = Some(found);
                settled += 1;
                // Percentages depend on every row, so nothing is made of them.
                let name = schedule.heading_of(Column::Calculated(i));
                if schedule.calculations[i].share.is_none() && !is_taken(&known, &name) {
                    known.push((Column::Calculated(i), name, kind));
                }
            }
            if settled == 0 || known.len() == before {
                break;
            }
        }
        let left = (0..ready.len()).filter(|i| ready[*i].is_none());
        let left = left.map(|i| {
            let column = Column::Calculated(i);
            (column, schedule.heading_of(column), DataType::Number)
        });
        let with_left: Vec<_> = known.iter().cloned().chain(left).collect();
        let settle = |(i, ready): (usize, Option<Ready>)| {
            let text = &schedule.calculations[i].formula;
            let ready = match ready {
                Some(ready) => ready,
                None => {
                    let found = get_ready(text, &known);
                    if found.is_err() && get_ready(text, &with_left).is_ok() {
                        return Err(Error::Formula(
                            "it needs a column that cannot be worked out first".into(),
                        ));
                    }
                    found?
                }
            };
            let adds_up = !matches!(ready.kind(), DataType::Text | DataType::YesNo);
            if schedule.calculations[i].share.is_some() && !adds_up {
                return Err(Error::Formula(
                    "only numbers can be shown as a percentage".into(),
                ));
            }
            Ok(ready)
        };
        Worked {
            ready: ready.into_iter().enumerate().map(settle).collect(),
            columns: known.iter().map(|(c, ..)| *c).collect(),
            shares: schedule
                .calculations
                .iter()
                .map(|c| c.share.map(|_| HashMap::new()))
                .collect(),
        }
    }

    /// What a schedule works out, for the rows that it has.
    pub fn schedule_worked(
        &self,
        schedule: &Schedule,
        rows: &[ScheduleRow],
        model: &BuildingModel,
    ) -> Worked {
        let mut worked = self.calculations(schedule);
        let elements = rows.iter().flat_map(|row| match row {
            ScheduleRow::Elements(ids) => &ids[..],
            _ => &[],
        });
        let elements: Vec<_> = elements.copied().collect();
        let derived = Derived::new(self, Some(model), false);
        self.share_out(schedule, &mut worked, &elements, &derived);
        worked
    }

    /// Works out percentages, which need everything that is listed.
    fn share_out(
        &self,
        schedule: &Schedule,
        worked: &mut Worked,
        elements: &[ElementId],
        derived: &Derived<'_>,
    ) {
        for (i, calculation) in schedule.calculations.iter().enumerate() {
            let Some(share) = calculation.share else {
                continue;
            };
            let mut totals: HashMap<Option<String>, f64> = HashMap::new();
            let mut values = vec![];
            for id in elements {
                let value = self.worked_for(*id, i, worked, derived);
                let Some(value) = value.as_ref().and_then(number) else {
                    continue;
                };
                let group = share.by.and_then(|column| {
                    let value = self.value_for(*id, column, worked, derived);
                    self.named(value).as_ref().map(plain)
                });
                *totals.entry(group.clone()).or_default() += value;
                values.push((*id, value, group));
            }
            let values = values.into_iter();
            let values = values.map(|(id, value, group)| (id, value / totals[&group] * 100.0));
            // There is no saying what part of nothing something is.
            worked.shares[i] = Some(values.filter(|(_, v)| v.is_finite()).collect());
        }
    }

    /// One element's value, worked out if need be. Nothing if any part of it
    /// is missing.
    fn value_for(
        &self,
        id: ElementId,
        column: Column,
        calculations: &Worked,
        derived: &Derived<'_>,
    ) -> Option<Value> {
        let Column::Calculated(i) = column else {
            return self.value_in(id, column, derived);
        };
        if let Some(Some(shares)) = calculations.shares.get(i) {
            return shares.get(&id).map(|share| Value::Number(*share));
        }
        self.worked_for(id, i, calculations, derived)
    }

    /// What a formula comes to for an element.
    fn worked_for(
        &self,
        id: ElementId,
        calculation: usize,
        calculations: &Worked,
        derived: &Derived<'_>,
    ) -> Option<Value> {
        match calculations.ready.get(calculation)?.as_ref().ok()? {
            Ready::Formula(formula, kind) => {
                let resolve = |symbol: ElementId| {
                    let column = calculations.columns.get(symbol.0 as usize).copied();
                    let value = column.and_then(|c| self.value_for(id, c, calculations, derived));
                    value.ok_or_else(|| Error::Formula("a value is missing".into()))
                };
                formula.evaluate(*kind, &resolve).ok()
            }
            Ready::Template(parts, columns) => {
                let mut out = parts[0].clone();
                for (column, part) in columns.iter().zip(&parts[1..]) {
                    let value = self.named(self.value_for(id, *column, calculations, derived));
                    out += &value.as_ref().map_or(String::new(), plain);
                    out += part;
                }
                Some(Value::Text(out))
            }
        }
    }

    /// What a field of a schedule holds for the elements of a row, if they
    /// agree, or their total if it is added up.
    pub fn schedule_cell(
        &self,
        schedule: &Schedule,
        field: &ScheduleField,
        elements: &[ElementId],
        model: &BuildingModel,
        worked: &Worked,
    ) -> Option<Value> {
        if !matches!(field.column, Column::Calculated(_)) {
            return self.schedule_value(elements, field.column, field.total, model);
        }
        let derived = Derived::new(self, Some(model), false);
        let of = |id: &ElementId| self.value_for(*id, field.column, worked, &derived);
        let mut values = elements.iter().map(of);
        // Parts of a whole are always added up.
        if (field.total || schedule.is_share(field.column)) && elements.len() > 1 {
            return sum(values);
        }
        let first = values.next()??;
        values.all(|v| v.as_ref() == Some(&first)).then_some(first)
    }

    /// The colour to pick a cell out in, if it should be.
    pub fn highlight_of(&self, field: &ScheduleField, value: Option<&Value>) -> Option<Color> {
        let highlight = field.highlight.as_ref()?;
        let value = self.named(value.cloned());
        let passes = highlight.test.passes(value.as_ref(), &highlight.value);
        passes.then_some(highlight.color)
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
            // Only its schedule can say.
            Column::Calculated(_) => None,
            Column::Family => name(self.family_of(id).ok()?),
            Column::Type => name(self.type_of(id).ok()?),
            Column::Parameter(ParameterId::BuiltIn(b))
                if self.listed_as(id).is_some() && Self::lists_have(b) =>
            {
                self.listed_value(id, b).map(Value::Text)
            }
            Column::Parameter(parameter) => {
                let target = match self.scope_of(parameter).ok()? {
                    ParameterScope::Type => self.type_of(id).ok()?,
                    ParameterScope::Instance => id,
                };
                self.value_with(target, parameter, derived).ok()?
            }
        }
    }

    /// A value to sort and filter by: elements by name, or for levels by height.
    pub(crate) fn named(&self, value: Option<Value>) -> Option<Value> {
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

    /// The moment that a schedule lists things at, or `None` for the building
    /// as it is when everything is done.
    pub fn moment_listed(&self, id: ElementId) -> Option<Moment> {
        let schedule = self.schedule(id).ok()?;
        let phase = schedule.phase.or_else(|| self.phases().last().copied())?;
        self.moment_in(phase, schedule.phase_filter, Default::default())
    }

    /// The model that a schedule is worked out from, given the finished one.
    pub fn model_listed<'a>(
        &self,
        id: ElementId,
        finished: &'a BuildingModel,
    ) -> Cow<'a, BuildingModel> {
        match self.moment_listed(id) {
            Some(moment) => Cow::Owned(BuildingModel::at(self, Some(moment))),
            None => Cow::Borrowed(finished),
        }
    }

    /// The rows of a schedule, from the model at [`Self::moment_listed`].
    pub fn schedule_rows(&self, id: ElementId, model: &BuildingModel) -> Result<Vec<ScheduleRow>> {
        self.schedule_rows_of(id, model, None)
    }

    /// The same with only some of what it would list, if any are given.
    pub fn schedule_rows_of(
        &self,
        id: ElementId,
        model: &BuildingModel,
        only: Option<&BTreeSet<ElementId>>,
    ) -> Result<Vec<ScheduleRow>> {
        let schedule = self.schedule(id)?;
        let derived = Derived::new(self, Some(model), false);
        let candidates = match lists(schedule.category) {
            None if schedule.category == Category::ElectricalCircuits => {
                let all = self.circuits().into_iter().map(|(id, _)| id);
                all.filter(|id| only.is_none_or(|only| only.contains(id)))
                    .collect()
            }
            Some(shelf) => {
                let all = self.listable(shelf).into_iter();
                all.filter(|id| only.is_none_or(|only| only.contains(id)))
                    .collect()
            }
            None => self.instances_listed(schedule, model, only),
        };
        let calculations = self.calculations(schedule);
        let passes = |id: &ElementId| {
            schedule.filters.iter().all(|f| {
                let value = self.value_for(*id, f.column, &calculations, &derived);
                f.test.passes(self.named(value).as_ref(), &f.value)
            })
        };
        let elements: Vec<_> = candidates.into_iter().filter(passes).collect();
        self.rows_of(schedule, calculations, elements, &derived)
    }

    /// The elements of a schedule's category there are in the model.
    fn instances_listed(
        &self,
        schedule: &Schedule,
        model: &BuildingModel,
        only: Option<&BTreeSet<ElementId>>,
    ) -> Vec<ElementId> {
        let types: HashSet<_> = self.types_in(schedule.category).into_iter().collect();
        let instances = self.instances().filter(|(_, i)| types.contains(&i.type_id));
        let instances = instances.filter(|(id, i)| model.includes_instance(self, *id, i));
        let instances = instances.filter(|(id, _)| only.is_none_or(|only| only.contains(id)));
        // The model has just what is complete, so that needs no more looking at.
        let all = is_complete(&schedule.phase_filter);
        let instances = instances.filter(|(id, _)| {
            let status = || model.status_of(self, *id);
            all || status().is_none_or(|s| self.phase_graphics(schedule.phase_filter, s).is_some())
        });
        // Only the parts that are there, of what is there.
        let parts = (schedule.category == Category::Parts).then(|| model.parts(self));
        let parts = parts.map(|all| -> HashSet<ElementId> {
            let shown = all
                .into_values()
                .flatten()
                .filter(|(_, shape)| shape.is_some());
            shown.map(|(id, _)| id).collect()
        });
        let instances = instances.filter(|(id, _)| parts.as_ref().is_none_or(|p| p.contains(id)));
        instances.map(|(id, _)| id).collect()
    }

    /// Rows of what passes a schedule's filters, sorted and grouped.
    fn rows_of(
        &self,
        schedule: &Schedule,
        mut calculations: Worked,
        elements: Vec<ElementId>,
        derived: &Derived<'_>,
    ) -> Result<Vec<ScheduleRow>> {
        self.share_out(schedule, &mut calculations, &elements, derived);

        // Values to sort by are worked out once each, not at every comparison.
        let mut rows: Vec<(Vec<Option<Value>>, ElementId)> = elements
            .into_iter()
            .map(|id| {
                let keys = schedule.sorting.iter();
                let keys =
                    keys.map(|s| self.named(self.value_for(id, s.column, &calculations, derived)));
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
        self.group_rows((schedule, &calculations), &rows, 0, derived, &mut out);
        // One is between things, not after them all.
        if !schedule.grand_total && out.last() == Some(&ScheduleRow::Blank) {
            out.pop();
        }
        if schedule.grand_total {
            let all: Vec<_> = rows.iter().map(|(_, id)| *id).collect();
            out.push(self.footer(
                (schedule, &calculations),
                "Grand total".into(),
                &all,
                derived,
            ));
        }
        Ok(out)
    }

    /// Adds rows that agree on the first `depth` sort keys.
    fn group_rows(
        &self,
        (schedule, calculations): (&Schedule, &Worked),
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
            self.group_rows((schedule, calculations), group, depth + 1, derived, out);
            if sort.footer {
                let all: Vec<_> = group.iter().map(|(_, id)| *id).collect();
                out.push(self.footer((schedule, calculations), title, &all, derived));
            }
            if sort.blank && out.last() != Some(&ScheduleRow::Blank) {
                out.push(ScheduleRow::Blank);
            }
        }
    }

    fn footer(
        &self,
        (schedule, calculations): (&Schedule, &Worked),
        title: String,
        elements: &[ElementId],
        derived: &Derived<'_>,
    ) -> ScheduleRow {
        let total = |f: &ScheduleField| {
            let values = elements
                .iter()
                .map(|id| self.value_for(*id, f.column, calculations, derived));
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
pub(crate) fn plain(value: &Value) -> String {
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
