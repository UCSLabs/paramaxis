//! Other levels shown faintly under a plan, to line things up with.

use serde::{Deserialize, Serialize};

use crate::upright::is_off;
use crate::{Document, ElementId, Error, Graphics, Result, Transaction};

/// Another level that a plan shows under its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Underlay {
    pub level: ElementId,
    /// Whether it is as its ceiling plan shows it, rather than its floor plan.
    #[serde(default, skip_serializing_if = "is_off")]
    pub up: bool,
}

/// How underlays are drawn in every plan, and how far anything fades.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UnderlayStyle {
    /// Only its pen, pattern and whether it fades.
    #[serde(default, skip_serializing_if = "Graphics::is_usual")]
    pub graphics: Graphics,
    /// How much of the way to white things that fade go, out of 100.
    pub brightness: u8,
}

impl Default for UnderlayStyle {
    fn default() -> Self {
        Self {
            graphics: Graphics {
                halftone: true,
                ..Graphics::default()
            },
            brightness: 65,
        }
    }
}

impl UnderlayStyle {
    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        if self.brightness > 100 {
            return Err(Error::InvalidValue("brightness is from 0 to 100".into()));
        }
        doc.check_graphics(&self.graphics)
    }
}

impl Document {
    /// What a plan shows under its own level, if anything.
    pub fn underlay(&self, view: ElementId) -> Option<Underlay> {
        self.view(view).ok()?.underlay
    }

    pub fn underlay_style(&self) -> UnderlayStyle {
        self.project().underlay.unwrap_or_default()
    }

    pub(crate) fn check_underlay(&self, of: ElementId, underlay: Underlay) -> Result<()> {
        self.level(underlay.level)?;
        match underlay.level == of {
            true => Err(Error::InvalidValue("a plan shows its own level".into())),
            false => Ok(()),
        }
    }
}

impl Transaction<'_> {
    pub fn set_underlay(&mut self, view: ElementId, underlay: Option<Underlay>) -> Result<()> {
        let of = self.view_kind(view)?.level();
        underlay.map_or(Ok(()), |u| self.check_underlay(of, u))?;
        self.update_view(view, |v| v.underlay = underlay)
    }

    pub fn set_underlay_style(&mut self, style: UnderlayStyle) -> Result<()> {
        let mut project = self.project();
        project.underlay = Some(style).filter(|s| *s != UnderlayStyle::default());
        self.set_project(project)
    }
}
