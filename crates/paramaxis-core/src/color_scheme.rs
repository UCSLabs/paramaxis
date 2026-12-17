//! Colours that rooms or areas are filled with in plans, for each value of one
//! of their parameters or for ranges of them.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::model::Record;
use crate::schedule::{compare, number};
use crate::transaction::{Transaction, check_name};
use crate::{
    BuildingModel, Category, Color, Column, DataType, Document, ElementId, Error, Hatch,
    ParameterId, Result, RoomShape, Value,
};

/// How one value or range is filled.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorRow {
    /// The value, which can be that there is none. For a range this is where it
    /// starts, and the first has no start. Each goes on as far as the next.
    pub value: Option<Value>,
    pub color: Color,
    #[serde(default, skip_serializing_if = "is_plain")]
    pub hatch: Hatch,
    /// Left as it would be without a scheme.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

fn is_plain(hatch: &Hatch) -> bool {
    *hatch == Hatch::None
}

/// A way of colouring rooms, or the areas of one area scheme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorScheme {
    pub name: String,
    /// What its key has over it, if anything.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// The area scheme that it is for, if not for rooms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub areas: Option<ElementId>,
    pub by: ParameterId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ranges: bool,
    pub rows: Vec<ColorRow>,
}

/// Rooms or areas that are filled alike.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorFill {
    /// What they have in common, in words.
    pub says: String,
    pub color: Color,
    pub hatch: Hatch,
    pub ids: Vec<ElementId>,
}

/// The fills of a view, and what goes over the key to them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ColorKey {
    pub title: String,
    pub fills: Vec<ColorFill>,
    pub corner: KeyCorner,
}

/// The corner of a plan that the key to its colours is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum KeyCorner {
    #[default]
    LowerLeft,
    LowerRight,
    UpperLeft,
    UpperRight,
}

impl KeyCorner {
    pub const ALL: [Self; 4] = [
        Self::LowerLeft,
        Self::LowerRight,
        Self::UpperLeft,
        Self::UpperRight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::LowerLeft => "Lower left",
            Self::LowerRight => "Lower right",
            Self::UpperLeft => "Upper left",
            Self::UpperRight => "Upper right",
        }
    }

    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    pub fn is_right(self) -> bool {
        matches!(self, Self::LowerRight | Self::UpperRight)
    }

    pub fn is_upper(self) -> bool {
        matches!(self, Self::UpperLeft | Self::UpperRight)
    }
}

impl std::fmt::Display for KeyCorner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// How many ranges a scheme starts with, or just about.
const RANGES: f64 = 4.0;

impl Color {
    /// A light colour for the nth of a set, as different as can be from the last.
    pub fn nth(n: usize) -> Self {
        // Steps round the colour wheel by the golden ratio never land close together.
        let hue = (0.08 + n as f32 * 0.618_034).fract() * 6.0;
        let part = |shift: f32| {
            let from_peak = ((hue + shift).rem_euclid(6.0) - 3.0).abs() - 1.0;
            let part = 1.0 - 0.24 * (1.0 - from_peak.clamp(0.0, 1.0));
            (part * 255.0).round() as u8
        };
        Self {
            r: part(0.0),
            g: part(4.0),
            b: part(2.0),
        }
    }

    /// From light to dark, for the nth of so many ranges.
    fn step(n: usize, of: usize) -> Self {
        let along = n as f64 / (of.max(2) - 1) as f64;
        let part = |a: f64, b: f64| (a + (b - a) * along).round() as u8;
        Self {
            r: part(232.0, 128.0),
            g: part(242.0, 178.0),
            b: part(251.0, 222.0),
        }
    }

    /// As it is written on the web.
    pub fn hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Reads one that is written so.
    pub fn read_hex(typed: &str) -> Option<Self> {
        let digits = typed.trim().trim_start_matches('#');
        let all = digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit());
        let whole = all.then(|| u32::from_str_radix(digits, 16).ok());
        let [_, r, g, b] = whole.flatten()?.to_be_bytes();
        Some(Self { r, g, b })
    }
}

impl ColorRow {
    pub fn new(value: Option<Value>, color: Color) -> Self {
        Self {
            value,
            color,
            hatch: Hatch::None,
            hidden: false,
        }
    }
}

impl ColorScheme {
    /// What it is about.
    pub fn category(&self) -> Category {
        category_of(self.areas)
    }

    /// Puts ranges in order.
    fn sort(&mut self) {
        if self.ranges {
            self.rows.sort_by(|a, b| match (&a.value, &b.value) {
                (Some(a), Some(b)) => compare(a, b),
                (a, b) => a.is_some().cmp(&b.is_some()),
            });
        }
    }

    /// Without anything that is gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        let is_gone = |v: &Option<Value>| matches!(v, Some(Value::Element(Some(id)) | Value::Material(Some(id))) if gone(*id));
        self.rows.retain(|r| !is_gone(&r.value));
        for row in &mut self.rows {
            if matches!(row.hatch, Hatch::Own(id) if gone(id)) {
                row.hatch = Hatch::None;
            }
        }
    }

    pub(crate) fn needs(&self, gone: impl Fn(ElementId) -> bool) -> bool {
        let by = matches!(self.by, ParameterId::User(id) if gone(id));
        by || self.areas.is_some_and(gone)
    }
}

fn category_of(areas: Option<ElementId>) -> Category {
    match areas {
        Some(_) => Category::Areas,
        None => Category::Rooms,
    }
}

impl Document {
    /// Every colour scheme, by name.
    pub fn color_schemes(&self) -> Vec<ElementId> {
        let all = self.others();
        let all = all.filter(|(_, r)| matches!(r, Record::ColorScheme(_)));
        let mut all: Vec<_> = all.map(|(id, _)| id).collect();
        all.sort_by_key(|id| self.name(*id).unwrap_or_default().to_lowercase());
        all
    }

    pub fn color_scheme(&self, id: ElementId) -> Result<&ColorScheme> {
        match self.record(id)? {
            Record::ColorScheme(scheme) => Ok(scheme),
            _ => Err(wrong_kind(id, "colour scheme")),
        }
    }

    /// Which corner of a plan the key to its colours is in.
    pub fn key_corner(&self, view: ElementId) -> KeyCorner {
        self.view(view).map(|v| v.key_corner).unwrap_or_default()
    }

    /// The colour scheme that a view has, if it has one.
    pub fn view_scheme(&self, view: ElementId) -> Option<ElementId> {
        self.view(view).ok()?.color_scheme
    }

    /// What rooms, or the areas of a scheme, can be coloured by.
    pub fn coloring_parameters(
        &self,
        areas: Option<ElementId>,
    ) -> Vec<(ParameterId, String, DataType)> {
        let columns = self.schedule_columns(category_of(areas)).into_iter();
        let own = columns.filter_map(|(column, name, kind)| match column {
            Column::Parameter(id) => Some((id, name, kind)),
            _ => None,
        });
        own.filter(|(id, ..)| match id {
            ParameterId::BuiltIn(b) => b.scope() != crate::ParameterScope::Type,
            ParameterId::User(_) => true,
        })
        .collect()
    }

    /// Whether ranges of values like this can be coloured.
    pub fn has_ranges(kind: DataType) -> bool {
        matches!(
            kind,
            DataType::Length
                | DataType::Area
                | DataType::Volume
                | DataType::Angle
                | DataType::Number
                | DataType::Integer
                | DataType::Currency
        )
    }

    fn says(&self, value: Option<&Value>) -> String {
        let words = value.map(|v| self.in_words(v)).unwrap_or_default();
        match words.is_empty() {
            true => "(none)".into(),
            false => words,
        }
    }

    /// What one row of a scheme is for, in words.
    pub fn row_says(&self, scheme: &ColorScheme, row: usize) -> String {
        let at = |i: usize| scheme.rows.get(i).and_then(|r| r.value.as_ref());
        if !scheme.ranges {
            return self.says(at(row));
        }
        match (at(row), at(row + 1)) {
            (None, None) => "Any".into(),
            (None, Some(to)) => format!("Less than {}", self.in_words(to)),
            (Some(from), None) => format!("{} or more", self.in_words(from)),
            (Some(from), Some(to)) => {
                format!("{} to {}", self.in_words(from), self.in_words(to))
            }
        }
    }

    /// Which row of a scheme a value is in.
    fn row_of(&self, scheme: &ColorScheme, value: Option<&Value>) -> Option<usize> {
        let rows = &scheme.rows;
        if scheme.ranges {
            let value = value.filter(|v| number(v).is_some())?;
            let starts = |r: &ColorRow| {
                let from = r.value.as_ref();
                from.is_none_or(|from| compare(from, value) != Ordering::Greater)
            };
            return rows.iter().rposition(starts);
        }
        // Those that read the same are the same.
        let says = self.says(value);
        rows.iter()
            .position(|r| self.says(r.value.as_ref()) == says)
    }

    fn color_value(&self, by: ParameterId, id: ElementId, model: &BuildingModel) -> Option<Value> {
        self.schedule_value(&[id], Column::Parameter(by), false, model)
    }

    /// How rooms that a view is known to show are filled in it.
    pub fn color_key<'a>(
        &self,
        view: ElementId,
        rooms: impl Iterator<Item = &'a RoomShape>,
        model: &BuildingModel,
    ) -> ColorKey {
        let scheme = self.view_scheme(view);
        let Some(scheme) = scheme.and_then(|id| self.color_scheme(id).ok()) else {
            let groups = self.color_groups_of(view, rooms, model).into_iter();
            let fills = groups.enumerate().map(|(i, (value, ids))| ColorFill {
                says: self.says(value.as_ref()),
                color: Color::nth(i),
                hatch: Hatch::None,
                ids,
            });
            return ColorKey {
                title: String::new(),
                fills: fills.collect(),
                corner: self.key_corner(view),
            };
        };
        let mut listed: Vec<Vec<ElementId>> = vec![vec![]; scheme.rows.len()];
        let mut others: Vec<(String, Vec<ElementId>)> = vec![];
        for room in rooms {
            let value = self.color_value(scheme.by, room.id, model);
            if let Some(row) = self.row_of(scheme, value.as_ref()) {
                listed[row].push(room.id);
            } else if !scheme.ranges {
                let says = self.says(value.as_ref());
                match others.iter_mut().find(|(s, _)| *s == says) {
                    Some((_, ids)) => ids.push(room.id),
                    None => others.push((says, vec![room.id])),
                }
            }
        }
        let listed = listed.into_iter().enumerate();
        let listed = listed.filter(|(i, ids)| !ids.is_empty() && !scheme.rows[*i].hidden);
        let listed = listed.map(|(i, ids)| ColorFill {
            says: self.row_says(scheme, i),
            color: scheme.rows[i].color,
            hatch: scheme.rows[i].hatch,
            ids,
        });
        // New values get a colour of their own until they are given one.
        let others = others.into_iter().enumerate();
        let others = others.map(|(i, (says, ids))| ColorFill {
            says,
            color: Color::nth(scheme.rows.len() + i),
            hatch: Hatch::None,
            ids,
        });
        ColorKey {
            title: scheme.title.clone(),
            fills: listed.chain(others).collect(),
            corner: self.key_corner(view),
        }
    }

    /// How many rooms or areas are in each row of a scheme, and the values that
    /// are in none.
    pub fn scheme_uses(
        &self,
        scheme: &ColorScheme,
        model: &BuildingModel,
    ) -> (Vec<usize>, Vec<Option<Value>>) {
        let mut uses = vec![0; scheme.rows.len()];
        let mut missing: Vec<(String, Option<Value>)> = vec![];
        let rooms = model.rooms().values();
        for room in rooms.filter(|r| r.scheme == scheme.areas) {
            let value = self.color_value(scheme.by, room.id, model);
            match self.row_of(scheme, value.as_ref()) {
                Some(row) => uses[row] += 1,
                None => {
                    let says = self.says(value.as_ref());
                    if missing.iter().all(|(s, _)| *s != says) {
                        missing.push((says, value));
                    }
                }
            }
        }
        missing.sort_by(|(_, a), (_, b)| match (a, b) {
            (Some(a), Some(b)) => compare(a, b),
            (a, b) => b.is_some().cmp(&a.is_some()),
        });
        (uses, missing.into_iter().map(|(_, v)| v).collect())
    }

    /// Gives a scheme a row for every value that has none yet.
    pub fn add_values(&self, scheme: &mut ColorScheme, model: &BuildingModel) {
        for value in self.scheme_uses(scheme, model).1 {
            let color = Color::nth(scheme.rows.len());
            scheme.rows.push(ColorRow::new(value, color));
        }
    }

    /// Has a scheme colour ranges of about the same size, between round
    /// numbers, which what there is now is spread over.
    pub fn usual_ranges(&self, scheme: &mut ColorScheme, model: &BuildingModel) {
        let rooms = model.rooms().values();
        let rooms = rooms.filter(|r| r.scheme == scheme.areas);
        let values = rooms.filter_map(|r| self.color_value(scheme.by, r.id, model));
        let values: Vec<_> = values.collect();
        let found = values.iter().filter_map(number);
        let low = found.clone().fold(f64::INFINITY, f64::min);
        let high = found.fold(f64::NEG_INFINITY, f64::max);
        let mut starts = vec![];
        if high > low {
            let rough = (high - low) / RANGES;
            let ten = 10f64.powf(rough.log10().floor());
            let sizes = [1.0, 2.0, 5.0, 10.0].map(|n| n * ten);
            let mut step = sizes.into_iter().find(|s| *s >= rough).unwrap_or(rough);
            let like = &values[0];
            if matches!(like, Value::Integer(_)) {
                step = step.max(1.0);
            }
            let first = (low / step).floor() + 1.0;
            let edges = (0..10).map(|i| (first + f64::from(i)) * step);
            let edges = edges.take_while(|edge| *edge <= high);
            starts.extend(edges.map(|edge| of_kind(like, edge)));
        }
        let count = starts.len() + 1;
        let starts = std::iter::once(None).chain(starts.into_iter().map(Some));
        let rows = starts.enumerate();
        let rows = rows.map(|(i, value)| ColorRow::new(value, Color::step(i, count)));
        scheme.rows = rows.collect();
        scheme.ranges = true;
    }

    /// Whether what it refers to is there, and it makes sense.
    pub(crate) fn check_color_scheme(&self, scheme: &ColorScheme) -> Result<()> {
        check_name(&scheme.name)?;
        scheme.areas.map_or(Ok(()), |s| self.area_scheme(s))?;
        if let ParameterId::User(id) = scheme.by {
            self.user_parameter(id)?;
        }
        for (i, row) in scheme.rows.iter().enumerate() {
            self.check_hatch(row.hatch)?;
            if let Some(Value::Element(Some(id)) | Value::Material(Some(id))) = row.value {
                self.record(id)?;
            }
            let before = &scheme.rows[..i];
            if !scheme.ranges {
                let says = self.says(row.value.as_ref());
                if before.iter().any(|r| self.says(r.value.as_ref()) == says) {
                    return Err(Error::InvalidValue(format!("{says} is there twice")));
                }
                continue;
            }
            let start = row.value.as_ref().map(number);
            if start.is_some_and(|n| !n.is_some_and(f64::is_finite)) {
                let why = "a range has to start at a number";
                return Err(Error::InvalidValue(why.into()));
            }
            let is_after = |last: &ColorRow| match (&last.value, &row.value) {
                (None, Some(_)) => true,
                (Some(a), Some(b)) => compare(a, b) == Ordering::Less,
                (_, None) => false,
            };
            if !before.last().is_none_or(is_after) {
                let why = "two ranges start at the same place";
                return Err(Error::InvalidValue(why.into()));
            }
        }
        Ok(())
    }
}

/// A number as the same kind of value as another.
fn of_kind(like: &Value, v: f64) -> Value {
    match like {
        Value::Length(_) => Value::Length(v),
        Value::Area(_) => Value::Area(v),
        Value::Volume(_) => Value::Volume(v),
        Value::Angle(_) => Value::Angle(v),
        Value::Currency(_) => Value::Currency(v),
        Value::Integer(_) => Value::Integer(v as i64),
        _ => Value::Number(v),
    }
}

impl Transaction<'_> {
    pub fn add_color_scheme(&mut self, mut scheme: ColorScheme) -> Result<ElementId> {
        scheme.sort();
        self.check_scheme(&scheme, None)?;
        Ok(self.add(Record::ColorScheme(scheme)))
    }

    pub fn set_color_scheme(&mut self, id: ElementId, mut scheme: ColorScheme) -> Result<()> {
        let was = self.color_scheme(id)?.areas;
        scheme.sort();
        self.check_scheme(&scheme, Some(id))?;
        if was != scheme.areas {
            // Those that have it show something else.
            let views: Vec<_> = self.views().into_iter().map(|(view, _)| view).collect();
            for view in views {
                if self.view_scheme(view) == Some(id) {
                    self.set_view_scheme(view, None)?;
                }
            }
        }
        self.write(id, Some(Record::ColorScheme(scheme)));
        Ok(())
    }

    /// What has to be so now, though it can stop being later.
    fn check_scheme(&self, scheme: &ColorScheme, except: Option<ElementId>) -> Result<()> {
        self.check_unique(&scheme.name, except, |r| {
            matches!(r, Record::ColorScheme(_))
        })?;
        let parameters = self.coloring_parameters(scheme.areas);
        let Some((_, name, kind)) = parameters.into_iter().find(|(id, ..)| *id == scheme.by) else {
            let of = scheme.category().name().to_lowercase();
            return Err(Error::InvalidValue(format!("{of} do not have that")));
        };
        if scheme.ranges && !Document::has_ranges(kind) {
            let why = format!("{name} is not a number, so it has no ranges");
            return Err(Error::InvalidValue(why));
        }
        let mut values = scheme.rows.iter().filter_map(|r| r.value.as_ref());
        if values.any(|v| v.data_type() != kind) {
            let why = format!("one of the values is not of the kind that {name} is");
            return Err(Error::InvalidValue(why));
        }
        self.check_color_scheme(scheme)
    }

    /// Puts the key to the colours of a plan in a corner of it.
    pub fn set_key_corner(&mut self, view: ElementId, corner: KeyCorner) -> Result<()> {
        if self.view_kind(view)?.is_ceiling() {
            let why = "ceiling plans are not coloured, so have no key";
            return Err(Error::InvalidValue(why.into()));
        }
        self.update_view(view, |v| v.key_corner = corner)
    }

    /// Colours a plan by a scheme, instead of by anything else.
    pub fn set_view_scheme(&mut self, view: ElementId, scheme: Option<ElementId>) -> Result<()> {
        let kind = self.view_kind(view)?;
        if let Some(id) = scheme
            && (self.color_scheme(id)?.areas != kind.scheme() || kind.is_ceiling())
        {
            let why = "that colour scheme is for another kind of plan";
            return Err(Error::InvalidValue(why.into()));
        }
        self.update_view(view, |v| (v.color_scheme, v.color_by) = (scheme, None))
    }
}
