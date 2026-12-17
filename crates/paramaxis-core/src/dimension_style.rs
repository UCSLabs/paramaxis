//! How types of dimension look, and how they say lengths.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::away;
use crate::model::{Record, Shape};
use crate::transaction::{Transaction, check_size};
use crate::{
    BuiltIn, Category, DimensionShape, Document, Draft, Drawn, ElementId, Error, Point2, Result,
    Value,
};

/// What is drawn where a line of dimensions meets what it measures to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TickMark {
    /// A short slanting line.
    #[default]
    Slash,
    Arrow,
    Dot,
    Nothing,
}

impl TickMark {
    pub const ALL: [Self; 4] = [Self::Slash, Self::Arrow, Self::Dot, Self::Nothing];

    pub fn name(self) -> &'static str {
        match self {
            Self::Slash => "Slash",
            Self::Arrow => "Arrow",
            Self::Dot => "Dot",
            Self::Nothing => "None",
        }
    }
}

/// What lengths are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LengthUnit {
    #[default]
    Millimetres,
    Centimetres,
    Metres,
    /// With fractions down to a sixteenth.
    FeetAndInches,
    Inches,
}

/// What a second unit is called where there is none.
const NONE: &str = "None";

impl LengthUnit {
    pub const ALL: [Self; 5] = [
        Self::Millimetres,
        Self::Centimetres,
        Self::Metres,
        Self::FeetAndInches,
        Self::Inches,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Millimetres => "Millimetres",
            Self::Centimetres => "Centimetres",
            Self::Metres => "Metres",
            Self::FeetAndInches => "Feet and inches",
            Self::Inches => "Inches",
        }
    }

    /// How many decimal places are enough to be right to the millimetre.
    fn usual_places(self) -> u8 {
        match self {
            Self::Millimetres | Self::FeetAndInches => 0,
            Self::Centimetres => 1,
            Self::Metres => 3,
            Self::Inches => 2,
        }
    }

    /// A length in millimetres, as it is written in this.
    pub fn says(self, length: f64, places: u8) -> String {
        let places = usize::from(places);
        let one = match self {
            Self::Millimetres => 1.0,
            Self::Centimetres => 10.0,
            Self::Metres => 1000.0,
            Self::Inches => return format!("{:.places$}\"", length / 25.4),
            Self::FeetAndInches => return feet_and_inches(length),
        };
        format!("{:.places$}", length / one)
    }
}

/// To the nearest sixteenth, such as `12' - 6 1/2"`.
fn feet_and_inches(length: f64) -> String {
    let all = (length.abs() / 25.4 * 16.0).round();
    let sign = if length < 0.0 && all > 0.0 { "-" } else { "" };
    let feet = (all / 192.0).floor();
    let rest = all - feet * 192.0;
    let (whole, mut over) = ((rest / 16.0).floor(), (rest % 16.0) as u32);
    let mut under = 16;
    while over > 0 && over.is_multiple_of(2) {
        (over, under) = (over / 2, under / 2);
    }
    let part = match over {
        0 => String::new(),
        _ => format!(" {over}/{under}"),
    };
    format!("{sign}{feet:.0}' - {whole:.0}{part}\"")
}

/// Sizes are in millimetres on paper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DimensionStyle {
    pub tick: TickMark,
    /// How tall its capitals are.
    pub height: f64,
    pub unit: LengthUnit,
    /// How many decimal places lengths have. Feet and inches have fractions.
    pub places: u8,
    /// Written before and after each length.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    /// What lengths are said in as well, in brackets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub also: Option<LengthUnit>,
    /// Whether those go under the line of dimensions, rather than after.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub under: bool,
    /// How far the lines from what is measured to stay off it.
    pub gap: f64,
    /// How far those go on past the line of dimensions.
    pub past: f64,
    /// How far that goes on past its ends.
    pub beyond: f64,
}

impl Default for DimensionStyle {
    fn default() -> Self {
        Self {
            tick: TickMark::Slash,
            height: 2.5,
            unit: LengthUnit::Millimetres,
            places: 0,
            prefix: String::new(),
            suffix: String::new(),
            also: None,
            under: false,
            gap: 1.5,
            past: 2.0,
            beyond: 2.0,
        }
    }
}

/// How long and how wide arrows are.
const ARROW: (f64, f64) = (3.0, 1.0);

impl DimensionStyle {
    /// What is written over the line for a length, and under it.
    pub fn says_apart(&self, length: f64) -> (String, Option<String>) {
        let Some(unit) = self.also.filter(|_| self.under) else {
            return (self.says(length), None);
        };
        let (prefix, suffix) = (&self.prefix, &self.suffix);
        let says = self.unit.says(length, self.places);
        let also = unit.says(length, unit.usual_places());
        (format!("{prefix}{says}{suffix}"), Some(format!("[{also}]")))
    }

    /// What is written for a length.
    pub fn says(&self, length: f64) -> String {
        let says = self.unit.says(length, self.places);
        let also = self.also.map(|unit| {
            let says = unit.says(length, unit.usual_places());
            format!(" [{says}]")
        });
        let (prefix, suffix) = (&self.prefix, &self.suffix);
        format!("{prefix}{says}{suffix}{}", also.unwrap_or_default())
    }

    pub(crate) fn check(&self) -> Result<()> {
        check_size(self.height, "the height of the text")?;
        for (v, what) in [
            (self.gap, "the gap to what is measured"),
            (self.past, "how far witness lines go on"),
            (self.beyond, "how far the line goes on"),
        ] {
            if !(0.0..=100.0).contains(&v) {
                let why = format!("{what} is between 0 and 100 mm on paper");
                return Err(Error::InvalidValue(why));
            }
        }
        if self.places > 6 {
            let why = "lengths have up to 6 decimal places";
            return Err(Error::InvalidValue(why.into()));
        }
        for text in [&self.prefix, &self.suffix] {
            if text.chars().count() > 40 || text.contains(char::is_control) {
                let why = "what goes beside a length is one line of up to 40 letters";
                return Err(Error::InvalidValue(why.into()));
            }
        }
        Ok(())
    }
}

impl DimensionShape {
    /// The marks at its places at a scale, each with whether it is filled in.
    pub fn marks(&self, scale: f64) -> Vec<(Vec<Point2>, bool)> {
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else {
            return vec![];
        };
        let whole = (last.x - first.x).hypot(last.y - first.y).max(1e-9);
        let (x, y) = ((last.x - first.x) / whole, (last.y - first.y) / whole);
        let place = |p: &Point2, (along, up): (f64, f64)| {
            let (along, up) = (along * scale, up * scale);
            Point2::new(p.x + x * along - y * up, p.y + y * along + x * up)
        };
        let mut marks = vec![];
        for (i, p) in self.points.iter().enumerate() {
            match self.style.tick {
                TickMark::Nothing => {}
                TickMark::Slash => {
                    let ends = [(-1.2, -1.2), (1.2, 1.2)];
                    marks.push((ends.map(|e| place(p, e)).to_vec(), false));
                }
                TickMark::Dot => {
                    let round = (0..16).map(|i| {
                        let turn = f64::from(i) / 16.0 * std::f64::consts::TAU;
                        place(p, (turn.cos() * 0.75, turn.sin() * 0.75))
                    });
                    marks.push((round.collect(), true));
                }
                TickMark::Arrow => {
                    let before = i.checked_sub(1).map(|i| (self.lengths.get(i), -1.0));
                    let after = Some((self.lengths.get(i), 1.0));
                    for (length, way) in [before, after].into_iter().flatten() {
                        let Some(length) = length else { continue };
                        // From outside if two would not fit between.
                        let fits = *length >= ARROW.0 * 2.5 * scale;
                        let back = if fits { way } else { -way } * ARROW.0;
                        let half = ARROW.1 / 2.0;
                        let corners = [(0.0, 0.0), (back, half), (back, -half)];
                        marks.push((corners.map(|c| place(p, c)).to_vec(), true));
                    }
                }
            }
        }
        marks
    }
}

impl Document {
    /// How dimensions of a type look.
    pub fn dimension_style(&self, type_id: ElementId) -> Result<DimensionStyle> {
        if self.category(type_id)? != Category::Dimensions {
            return Err(wrong_kind(type_id, "type of dimension"));
        }
        let style = self.type_record(type_id)?.dimension.clone();
        Ok(style.unwrap_or_default())
    }

    /// The type that the next dimension has: that of the last one made.
    pub fn next_dimension_type(&self) -> Option<ElementId> {
        let made = self.instances().filter(|(_, i)| match &i.shape {
            Shape::Dimension(_) => true,
            Shape::Drafting(d) => d.kind.category() == Category::Dimensions,
            _ => false,
        });
        let last = made.last().map(|(_, i)| i.type_id);
        last.or_else(|| self.types_in(Category::Dimensions).first().copied())
    }

    /// How the next dimension will look.
    pub fn next_dimension_style(&self) -> DimensionStyle {
        let next = self.next_dimension_type();
        let style = next.and_then(|kind| self.dimension_style(kind).ok());
        style.unwrap_or_default()
    }

    /// Has something drawn say how long it is in the way of its type.
    pub(crate) fn styled(&self, draft: &Draft, type_id: ElementId, drawn: Drawn) -> Drawn {
        let mut drawn = self.styled_as(self.length_said(draft), type_id, drawn);
        let (Draft::Length { from, to, .. }, Ok(style)) = (draft, self.dimension_style(type_id))
        else {
            return drawn;
        };
        // Second units under the line, as far from it as the first are over.
        let (over, Some(under)) = style.says_apart(away(*from, *to)) else {
            return drawn;
        };
        let line = drawn.lines.get(2).map(|(points, _)| points.clone());
        let (Some(line), Some((at, label))) = (line, &mut drawn.label) else {
            return drawn;
        };
        let middle = Point2::new((line[0].x + line[1].x) / 2.0, (line[0].y + line[1].y) / 2.0);
        *label = over;
        drawn.words.push(crate::Words {
            at: Point2::new(2.0 * middle.x - at.x, 2.0 * middle.y - at.y),
            height: style.height,
            angle: 0.0,
            says: under,
        });
        drawn
    }

    /// The same with how long it says that it is, if it does, and what that has
    /// in front.
    pub(crate) fn styled_as(
        &self,
        says: Option<(&str, f64)>,
        type_id: ElementId,
        mut drawn: Drawn,
    ) -> Drawn {
        let Ok(style) = self.dimension_style(type_id) else {
            return drawn;
        };
        if let (Some((_, label)), Some((before, length))) = (&mut drawn.label, says) {
            *label = format!("{before}{}", style.says(length));
        }
        drawn.height = Some(style.height);
        drawn
    }

    pub(crate) fn dimension_value(&self, type_id: ElementId, parameter: BuiltIn) -> Option<Value> {
        let style = self.dimension_style(type_id).ok()?;
        Some(match parameter {
            BuiltIn::TickMark => Value::Choice(style.tick.name().into()),
            BuiltIn::TextHeight => Value::Length(style.height),
            BuiltIn::LengthUnits => Value::Choice(style.unit.name().into()),
            BuiltIn::DecimalPlaces => Value::Integer(style.places.into()),
            BuiltIn::LengthPrefix => Value::Text(style.prefix),
            BuiltIn::LengthSuffix => Value::Text(style.suffix),
            BuiltIn::AlternateUnits => {
                Value::Choice(style.also.map_or(NONE, LengthUnit::name).into())
            }
            BuiltIn::AlternateBelow => Value::YesNo(style.under),
            BuiltIn::WitnessGap => Value::Length(style.gap),
            BuiltIn::WitnessExtension => Value::Length(style.past),
            BuiltIn::LineExtension => Value::Length(style.beyond),
            _ => return None,
        })
    }
}

/// What a second unit can be.
pub(crate) fn alternates() -> Vec<&'static str> {
    let units = LengthUnit::ALL.map(LengthUnit::name);
    [NONE].into_iter().chain(units).collect()
}

impl Transaction<'_> {
    pub fn set_dimension_style(&mut self, type_id: ElementId, style: DimensionStyle) -> Result<()> {
        self.dimension_style(type_id)?;
        style.check()?;
        let mut kind = self.type_record(type_id)?.clone();
        kind.dimension = Some(style);
        self.write(type_id, Some(Record::Type(kind)));
        Ok(())
    }

    /// Changes one of the values that only types of dimension have. Returns
    /// whether it was one of them.
    pub(crate) fn set_dimension_value(
        &mut self,
        type_id: ElementId,
        parameter: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        let mut style = self.dimension_style(type_id)?;
        let unit = |name: &str| {
            let found = LengthUnit::ALL.into_iter().find(|u| u.name() == name);
            found.ok_or_else(|| Error::InvalidValue(format!("there is no unit {name:?}")))
        };
        match (parameter, value) {
            (BuiltIn::TickMark, Value::Choice(name)) => {
                let found = TickMark::ALL.into_iter().find(|t| t.name() == name);
                let unknown = || Error::InvalidValue(format!("there is no mark {name:?}"));
                style.tick = found.ok_or_else(unknown)?;
            }
            (BuiltIn::TextHeight, Value::Length(v)) => style.height = *v,
            (BuiltIn::LengthUnits, Value::Choice(name)) => {
                let to = unit(name)?;
                if to != style.unit {
                    // As many as say the same as the other did.
                    style.places = to.usual_places();
                }
                style.unit = to;
            }
            (BuiltIn::DecimalPlaces, Value::Integer(v)) => {
                style.places = u8::try_from(*v).unwrap_or(u8::MAX);
            }
            (BuiltIn::LengthPrefix, Value::Text(v)) => style.prefix.clone_from(v),
            (BuiltIn::LengthSuffix, Value::Text(v)) => style.suffix.clone_from(v),
            (BuiltIn::AlternateUnits, Value::Choice(name)) => {
                style.also = match name.as_str() {
                    NONE => None,
                    name => Some(unit(name)?),
                };
            }
            (BuiltIn::AlternateBelow, Value::YesNo(v)) => style.under = *v,
            (BuiltIn::WitnessGap, Value::Length(v)) => style.gap = *v,
            (BuiltIn::WitnessExtension, Value::Length(v)) => style.past = *v,
            (BuiltIn::LineExtension, Value::Length(v)) => style.beyond = *v,
            _ => return Ok(false),
        }
        self.set_dimension_style(type_id, style)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_said_in_each_unit() {
        let says = |unit: LengthUnit, length| unit.says(length, unit.usual_places());
        assert_eq!(says(LengthUnit::Millimetres, 2499.6), "2500");
        assert_eq!(says(LengthUnit::Centimetres, 1234.0), "123.4");
        assert_eq!(says(LengthUnit::Metres, 12345.0), "12.345");
        assert_eq!(says(LengthUnit::Inches, 25.4 * 8.5), "8.50\"");
        let feet = |inches: f64| says(LengthUnit::FeetAndInches, inches * 25.4);
        assert_eq!(feet(150.5), "12' - 6 1/2\"");
        assert_eq!(feet(7.0 / 16.0), "0' - 0 7/16\"");
        // It is never twelve inches.
        assert_eq!(feet(23.999), "2' - 0\"");
        assert_eq!(feet(-18.0), "-1' - 6\"");
        assert_eq!(feet(-0.001), "0' - 0\"");
    }
}
