//! Named ways to draw lines. Each is a subcategory of lines, and both model and
//! detail lines can have one.

use std::collections::BTreeSet;

use crate::document::wrong_kind;
use crate::model::{Record, Shape, Style};
use crate::{
    Category, Document, Draft, EdgeLine, ElementId, Error, Graphics, LinePattern, ObjectStyle,
    Result, Transaction,
};

impl ObjectStyle {
    /// How a built-in category or subcategory starts out.
    pub(crate) fn initial(category: Category, subcategory: Option<&str>) -> Self {
        let (weight, pattern) = match subcategory.filter(|_| category == Category::Lines) {
            Some("Thin Lines") => (2, LinePattern::Solid),
            Some("Medium Lines") => (4, LinePattern::Solid),
            Some("Wide Lines") => (6, LinePattern::Solid),
            Some("Hidden") => (2, LinePattern::Dashed),
            Some("Centreline") => (2, LinePattern::Centre),
            Some("Overhead") => (2, LinePattern::LongDashed),
            Some("Beyond") => (1, LinePattern::Solid),
            Some("Demolished") => (1, LinePattern::Dashed),
            _ => return Self::default(),
        };
        Self {
            graphics: Graphics {
                weight: Some(weight),
                pattern: Some(pattern),
                ..Graphics::default()
            },
            material: None,
        }
    }
}

impl Document {
    /// Every line style, with those that are built in first.
    pub fn line_styles(&self) -> Vec<ElementId> {
        let mut styles: Vec<_> = self
            .others()
            .filter_map(|(id, r)| match r {
                Record::Style(s) if s.is_of_lines() => Some((!s.built_in, id)),
                _ => None,
            })
            .collect();
        styles.sort();
        styles.into_iter().map(|(_, id)| id).collect()
    }

    fn line_style_record(&self, id: ElementId) -> Result<&Style> {
        match self.record(id)? {
            Record::Style(s) if s.is_of_lines() => Ok(s),
            _ => Err(wrong_kind(id, "line style")),
        }
    }

    pub fn line_style(&self, id: ElementId) -> Result<Graphics> {
        Ok(self.line_style_record(id)?.style.graphics)
    }

    /// Whether a line style came with the project, so that its name stays.
    pub fn is_built_in_line_style(&self, id: ElementId) -> bool {
        self.line_style_record(id).is_ok_and(|s| s.built_in)
    }

    /// The style of a model or detail line, if it has one.
    pub fn style_of_line(&self, id: ElementId) -> Option<ElementId> {
        self.instance(id).ok()?.line_style
    }

    /// How many lines have a style, with regions that have one for their
    /// edges and edges that are in it in some view.
    pub fn lines_with(&self, style: ElementId) -> usize {
        let lines = self.instances();
        lines
            .filter(|(_, i)| i.line_style == Some(style) || i.shape.has_edge_in(style))
            .count()
            + self.view_edges_in(style)
    }

    pub(crate) fn has_styled_lines(&self) -> bool {
        self.instances().any(|(_, i)| i.line_style.is_some())
    }

    pub(crate) fn check_line_style(&self, shape: &Shape, style: Option<ElementId>) -> Result<()> {
        let Some(style) = style else {
            return Ok(());
        };
        self.line_style_record(style)?;
        match shape.is_drawn_line() {
            true => Ok(()),
            false => Err(Error::InvalidValue(
                "only model lines, detail lines and regions have a line style".into(),
            )),
        }
    }
}

impl Style {
    pub(crate) fn is_of_lines(&self) -> bool {
        self.category == Category::Lines && self.subcategory.is_some()
    }
}

impl Shape {
    pub(crate) fn is_drawn_line(&self) -> bool {
        match self {
            Self::Line(_) => true,
            Self::Drafting(d) => matches!(d.kind, Draft::Line { .. } | Draft::Region(_)),
            _ => false,
        }
    }

    fn has_edge_in(&self, style: ElementId) -> bool {
        match self {
            Self::Drafting(d) => match &d.kind {
                Draft::Region(shape) => {
                    let mut lines = shape.lines.iter().flatten();
                    lines.any(|l| *l == EdgeLine::Style(style))
                }
                _ => false,
            },
            _ => false,
        }
    }
}

impl Transaction<'_> {
    /// Adds a style that draws lines as one does already, or as usual.
    pub fn create_line_style(&mut self, name: &str, like: Option<ElementId>) -> Result<ElementId> {
        let graphics = like.map(|id| self.line_style(id)).transpose()?;
        let id = self.add_subcategory(Category::Lines, name)?;
        self.set_line_style(id, graphics.unwrap_or_default())?;
        Ok(id)
    }

    pub fn set_line_style(&mut self, id: ElementId, graphics: Graphics) -> Result<()> {
        let name = self.line_style_record(id)?.subcategory.clone();
        let style = ObjectStyle {
            graphics,
            material: None,
        };
        self.set_object_style(Category::Lines, name.as_deref(), style)
    }

    /// Makes things the same type as another, and lines the same style.
    pub fn match_type(&mut self, from: ElementId, ids: &[ElementId]) -> Result<()> {
        let (type_id, style) = (self.type_of(from)?, self.style_of_line(from));
        let mut lines = BTreeSet::new();
        for id in ids {
            self.change_type(*id, type_id)?;
            if matches!(self.category(*id)?, Category::DetailLines | Category::Lines)
                && self.style_of_line(*id) != style
            {
                lines.insert(*id);
            }
        }
        match lines.is_empty() {
            true => Ok(()),
            false => self.style_lines(&lines, style),
        }
    }

    /// Draws some lines in a style, or as usual.
    pub fn style_lines(
        &mut self,
        lines: &BTreeSet<ElementId>,
        style: Option<ElementId>,
    ) -> Result<()> {
        for &id in lines {
            self.check_line_style(&self.instance(id)?.shape, style)?;
            self.update_instance(id, |i| i.line_style = style)?;
        }
        Ok(())
    }
}
