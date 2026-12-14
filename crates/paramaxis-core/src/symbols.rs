//! Symbols of one's own for drawings, which are as large on paper at any scale,
//! and bars that show a scale.

use std::cell::RefCell;

use crate::family::SolidShape;
use crate::formula::Formula;
use crate::{
    Color, DataType, Document, Draft, Drawn, ElementId, Error, Line2, Point2, Result, Solid, Value,
};

/// Something written as part of a drawing, with its middle at a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub at: Point2,
    /// How tall its capitals are, in millimetres on paper.
    pub height: f64,
    /// Anticlockwise, in radians.
    pub angle: f64,
    pub says: String,
}

/// How many parts a bar has, and how long one is on paper at most.
const PARTS: u32 = 5;
const LONGEST: f64 = 20.0;
const BAR: f64 = 2.0;

/// How long one part of a bar is for a scale: 1, 2 or 5 of something round.
fn part_of_bar(scale: f64) -> f64 {
    let most = LONGEST * scale;
    let ten = 10f64.powf(most.log10().floor());
    let round = [5.0, 2.0, 1.0].map(|n| n * ten);
    round.into_iter().find(|v| *v <= most + 1e-6).unwrap_or(ten)
}

/// A bar that shows a scale, from its left end.
pub(crate) fn scale_bar(at: Point2, paper: f64) -> Drawn {
    let part = part_of_bar(paper);
    let whole = part * f64::from(PARTS);
    let (unit, size) = if whole < 1000.0 {
        ("mm", 1.0)
    } else {
        ("m", 1000.0)
    };
    let mut drawn = Drawn::default();
    for i in 0..PARTS {
        let (from, to) = (part * f64::from(i), part * f64::from(i + 1));
        let high = BAR * paper;
        let corners = [(from, 0.0), (to, 0.0), (to, high), (from, high)];
        let corners = corners.map(|(x, y)| Point2::new(at.x + x, at.y + y));
        let shade = if i % 2 == 0 { 0 } else { 255 };
        let color = Color {
            r: shade,
            g: shade,
            b: shade,
        };
        drawn.fills.push((corners.to_vec(), color));
        // White has no edge of its own.
        let [a, b, c, d] = corners;
        drawn.lines.push((vec![a, b, c, d, a], false));
    }
    for i in 0..=PARTS {
        let along = part * f64::from(i);
        let mut says = format!("{}", (along / size * 1000.0).round() / 1000.0);
        if i == PARTS {
            says = format!("{says} {unit}");
        }
        let over = Point2::new(at.x + along, at.y + (BAR + 2.0) * paper);
        drawn.numbers.push((over, says));
    }
    drawn
}

/// Names between braces in what is written.
pub(crate) fn names_in(says: &str) -> impl Iterator<Item = &str> {
    let parts = says.split('{').skip(1);
    parts.filter_map(|p| p.split_once('}').map(|(name, _)| name.trim()))
}

/// The same writing with what each name between braces stands for.
fn filled(says: &str, mut stands_for: impl FnMut(&str) -> Result<String>) -> Result<String> {
    let mut out = String::new();
    let mut rest = says;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((name, after)) = after.split_once('}') else {
            break;
        };
        out += before;
        out += &stands_for(name.trim())?;
        rest = after;
    }
    Ok(out + rest)
}

/// As it can be read from below or from the right.
fn readable(angle: f64) -> f64 {
    let turn = angle.rem_euclid(std::f64::consts::TAU);
    let quarter = std::f64::consts::FRAC_PI_2;
    match turn {
        t if t <= quarter + 1e-6 => t,
        t if t <= quarter * 3.0 + 1e-6 => t - quarter * 2.0,
        t => t - quarter * 4.0,
    }
}

impl Document {
    /// What is written in a family, for one of its types or for one thing
    /// placed from it, about its own middle and in its own millimetres.
    pub fn family_words(
        &self,
        type_id: ElementId,
        instance: Option<ElementId>,
    ) -> Result<Vec<Words>> {
        let family = self.type_record(type_id)?.family;
        let parts = self.solids(family)?.iter();
        let mut parts = parts.filter(|s| matches!(s.shape, SolidShape::Words { .. }));
        let Some(first) = parts.next() else {
            return Ok(vec![]);
        };
        let symbols = self.part_symbols(family, self.family_planes(family)?)?;
        let cache = RefCell::default();
        let resolve = |id| self.part_value(type_id, instance, 0.0, id, &cache);
        let read = |part: &Solid, text: &str, kind| {
            let formula = Formula::parse_in_family(text, &symbols, kind);
            let value = formula.and_then(|f| f.evaluate(kind, &resolve));
            value.map_err(|e| e.within(&part.name))
        };
        let mut words = vec![];
        for part in std::iter::once(first).chain(parts) {
            let SolidShape::Words { at, height, says } = &part.shape else {
                continue;
            };
            let hidden = !part.visible.trim().is_empty()
                && read(part, &part.visible, DataType::YesNo)? == Value::YesNo(false);
            if hidden {
                continue;
            }
            let length = |text: &str| match read(part, text, DataType::Length)? {
                Value::Length(v) => Ok(v),
                _ => Err(Error::Formula("the result is not a length".into())),
            };
            let height = length(height)?;
            if !(0.5..=10_000.0).contains(&height) {
                return Err(Error::InvalidValue(format!(
                    "the writing of {:?} has to be 0.5 to 10000 mm high",
                    part.name
                )));
            }
            let says = filled(says, |name| {
                let symbol = symbols.iter().find(|s| s.name == name);
                let symbol = symbol.ok_or_else(|| unknown(name, &part.name))?;
                let value = self.named(Some(resolve(symbol.id)?));
                Ok(value.map_or(String::new(), |v| crate::schedule::plain(&v)))
            })?;
            words.push(Words {
                at: Point2::new(length(&at[0])?, length(&at[1])?),
                height,
                angle: 0.0,
                says,
            });
        }
        Ok(words)
    }

    /// Checks that everything written in a family is about something it has.
    pub(crate) fn check_words(&self, family: ElementId, solids: &[Solid]) -> Result<()> {
        let category = self.family_record(family)?.category;
        let symbols = self.part_symbols(family, &[])?;
        for part in solids {
            let SolidShape::Words { says, .. } = &part.shape else {
                continue;
            };
            if !category.is_for_drawings() {
                return Err(Error::InvalidValue(
                    "only symbols and detail items have writing as a part".into(),
                ));
            }
            if says.trim().is_empty() {
                return Err(Error::InvalidValue(format!("{:?} says nothing", part.name)));
            }
            if let Some(name) = names_in(says).find(|n| !symbols.iter().any(|s| s.name == *n)) {
                return Err(unknown(name, &part.name));
            }
        }
        Ok(())
    }

    /// A detail item or a symbol as it looks where it is. `id` is it, if it is
    /// there already, as it may have values of its own.
    pub(crate) fn item_as_placed(
        &self,
        draft: &Draft,
        paper: f64,
        id: Option<ElementId>,
    ) -> Option<Drawn> {
        match *draft {
            Draft::Item {
                kind,
                at,
                turn,
                mirrored,
            } => self.item_drawn(kind, id, &[(at, turn, mirrored)], (1.0, paper)),
            Draft::Sign {
                kind,
                at,
                turn,
                mirrored,
            } => self.item_drawn(kind, id, &[(at, turn, mirrored)], (paper, paper)),
            _ => None,
        }
    }

    /// The parts of a detail item or a symbol as seen from above, at each of
    /// some places: so many times their size, at a scale.
    pub(crate) fn item_drawn(
        &self,
        kind: ElementId,
        id: Option<ElementId>,
        places: &[(Point2, f64, bool)],
        (size, paper): (f64, f64),
    ) -> Option<Drawn> {
        let mut parts = self.prisms(kind, id, 0.0).ok()?;
        parts.retain(|p| p.in_plan);
        // What is higher covers what is lower.
        parts.sort_by(|a, b| a.high.total_cmp(&b.high));
        let lines = self.symbol_lines(kind, id, 0.0).ok()?;
        let lines: Vec<_> = lines.into_iter().map(|l| l.line.points()).collect();
        let words = self.family_words(kind, id).ok()?;
        let mut drawn = Drawn::default();
        for (at, turn, mirrored) in places {
            let (sin, cos) = turn.sin_cos();
            let place = |p: &Point2| {
                let x = if *mirrored { -p.x } else { p.x } * size;
                let y = p.y * size;
                Point2::new(at.x + x * cos - y * sin, at.y + x * sin + y * cos)
            };
            for part in &parts {
                let outline = part.outline.iter().map(place).collect();
                drawn.fills.push((outline, part.color));
            }
            for line in &lines {
                drawn.lines.push((line.iter().map(place).collect(), false));
            }
            drawn.words.extend(words.iter().map(|w| Words {
                at: place(&w.at),
                height: w.height * size / paper,
                angle: readable(*turn),
                says: w.says.clone(),
            }));
        }
        Some(drawn)
    }

    /// How wide one of a type of detail item is, if anything of it shows.
    pub(crate) fn item_width(&self, kind: ElementId) -> Option<f64> {
        let parts = self.prisms(kind, None, 0.0).ok()?;
        let parts = parts.iter().filter(|p| p.in_plan);
        let lines = self.symbol_lines(kind, None, 0.0).ok()?;
        let lines = lines.iter().flat_map(|l| Line2::points(l.line));
        let points = parts.flat_map(|p| p.outline.iter().copied()).chain(lines);
        let (a, b) = points.fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        (b > a).then_some(b - a)
    }
}

fn unknown(name: &str, part: &str) -> Error {
    Error::InvalidValue(format!(
        "the family has no {name:?}, which {part:?} mentions"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_have_round_parts_that_fit() {
        for (scale, part) in [
            (1.0, 20.0),
            (5.0, 100.0),
            (20.0, 200.0),
            (50.0, 1000.0),
            (100.0, 2000.0),
            (200.0, 2000.0),
            (1250.0, 20_000.0),
        ] {
            assert_eq!(part_of_bar(scale), part, "1:{scale}");
        }
        let bar = scale_bar(Point2::new(0.0, 0.0), 100.0);
        let says: Vec<_> = bar.numbers.iter().map(|n| n.1.as_str()).collect();
        assert_eq!(says, ["0", "2", "4", "6", "8", "10 m"]);
        let bar = scale_bar(Point2::new(0.0, 0.0), 5.0);
        assert_eq!(bar.numbers[5].1, "500 mm");
    }

    #[test]
    fn writing_is_never_upside_down() {
        let turns = [0.0, 90.0, 135.0, 180.0, 270.0, 300.0];
        let read = turns.map(|t: f64| readable(t.to_radians()).to_degrees().round());
        assert_eq!(read, [0.0, 90.0, -45.0, 0.0, 90.0, -60.0]);
    }

    #[test]
    fn names_are_found_and_filled() {
        let says = "{Letter} of { Sheet }, {";
        assert_eq!(names_in(says).collect::<Vec<_>>(), ["Letter", "Sheet"]);
        let text = filled(says, |name| Ok(name.to_lowercase()));
        assert_eq!(text.unwrap(), "letter of sheet, {");
    }
}
