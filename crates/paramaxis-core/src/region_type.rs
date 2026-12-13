//! How hatched regions of a type look, and those that hide what is under them.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::{Drawn, RegionFill};
use crate::model::Record;
use crate::{
    BuiltIn, Category, Color, Document, ElementId, Error, Hatch, Result, Sizes, Transaction, Value,
};

/// What regions of a type are filled with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RegionStyle {
    pub hatch: Hatch,
    /// A material whose colour goes under the pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ElementId>,
    /// Whether it hides what is under it, as blank paper would.
    pub masks: bool,
    pub outlined: bool,
}

impl Default for RegionStyle {
    fn default() -> Self {
        Self {
            hatch: Hatch::Diagonal,
            background: None,
            masks: false,
            outlined: true,
        }
    }
}

const PAPER: Color = Color {
    r: 255,
    g: 255,
    b: 255,
};

const MASK: &str = "Masking Region";

impl Document {
    /// How regions of a type look.
    pub fn region_style(&self, type_id: ElementId) -> Result<RegionStyle> {
        if self.category(type_id)? != Category::FilledRegions {
            return Err(wrong_kind(type_id, "type of region"));
        }
        Ok(self.type_record(type_id)?.region.unwrap_or_default())
    }

    /// A region as it looks on a view where each millimetre on paper is so many.
    pub(crate) fn region_drawn(
        &self,
        outline: &[crate::Point2],
        style: RegionStyle,
        paper: f64,
    ) -> Drawn {
        let sizes = Sizes::model(paper);
        let patterns = self.patterns_for(style.hatch);
        let spacing = patterns.closest(style.hatch, sizes);
        let mut edge = outline.to_vec();
        edge.push(outline[0]);
        let color = style.background.and_then(|m| self.material(m).ok());
        let color = color.map(|m| m.coat.color);
        Drawn {
            region: Some(RegionFill {
                outline: outline.to_vec(),
                color: color.or(style.masks.then_some(PAPER)),
                lines: patterns.lines(style.hatch, &[outline], sizes),
                spacing: spacing / paper,
            }),
            lines: match style.outlined {
                true => vec![(edge, false)],
                false => vec![],
            },
            ..Drawn::default()
        }
    }

    pub(crate) fn check_region_style(&self, style: &RegionStyle) -> Result<()> {
        self.check_hatch(style.hatch)?;
        self.check_material(style.background)
    }

    pub(crate) fn region_value(&self, type_id: ElementId, parameter: BuiltIn) -> Option<Value> {
        let style = self.region_style(type_id).ok()?;
        Some(match parameter {
            BuiltIn::FillPattern => Value::Choice(self.hatch_name(style.hatch).into()),
            BuiltIn::Background => Value::Material(style.background),
            BuiltIn::Masking => Value::YesNo(style.masks),
            BuiltIn::Outlined => Value::YesNo(style.outlined),
            _ => return None,
        })
    }
}

impl Transaction<'_> {
    pub fn set_region_style(&mut self, type_id: ElementId, style: RegionStyle) -> Result<()> {
        self.region_style(type_id)?;
        self.check_region_style(&style)?;
        let mut kind = self.type_record(type_id)?.clone();
        kind.region = Some(style);
        self.write(type_id, Some(Record::Type(kind)));
        Ok(())
    }

    /// Changes one of the values that only types of region have. Returns
    /// whether it was one of them.
    pub(crate) fn set_region_value(
        &mut self,
        type_id: ElementId,
        parameter: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        let mut style = self.region_style(type_id)?;
        match (parameter, value) {
            (BuiltIn::FillPattern, Value::Choice(name)) => {
                let unknown = || Error::InvalidValue(format!("there is no pattern {name:?}"));
                style.hatch = self.hatch_named(name).ok_or_else(unknown)?;
            }
            (BuiltIn::Background, Value::Material(id)) => style.background = *id,
            (BuiltIn::Masking, Value::YesNo(on)) => style.masks = *on,
            (BuiltIn::Outlined, Value::YesNo(on)) => style.outlined = *on,
            _ => return Ok(false),
        }
        self.set_region_style(type_id, style)?;
        Ok(true)
    }

    /// The type of region that only hides what is under it, adding it if the
    /// project has none.
    pub fn masking_type(&mut self) -> Result<ElementId> {
        let types = self.types_in(Category::FilledRegions);
        let mut plain = types.iter().copied().filter(|t| {
            let style = self.region_style(*t);
            style.is_ok_and(|s| s.masks && s.hatch == Hatch::None && s.background.is_none())
        });
        if let Some(found) = plain.next() {
            return Ok(found);
        }
        let like = *types
            .first()
            .ok_or(Error::InUse("a built-in family".into()))?;
        let mut names = (2..).map(|n| format!("{MASK} {n}"));
        let taken = |n: &str| types.iter().any(|t| self.name(*t) == Ok(n));
        let name = match taken(MASK) {
            false => MASK.into(),
            true => names.find(|n| !taken(n)).unwrap_or_default(),
        };
        let made = self.duplicate_type(like, &name)?;
        let style = RegionStyle {
            hatch: Hatch::None,
            masks: true,
            ..RegionStyle::default()
        };
        self.set_region_style(made, style)?;
        Ok(made)
    }
}
