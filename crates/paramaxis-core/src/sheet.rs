//! Sheets: pieces of paper with views on them and a title block.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::model::Record;
use crate::transaction::{Transaction, check_name, check_points, increment};
use crate::{Document, ElementId, Error, Point2, Result};

/// A direction the whole building is seen from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Facing {
    North,
    East,
    South,
    West,
}

impl Facing {
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    pub fn name(self) -> &'static str {
        match self {
            Self::North => "North",
            Self::East => "East",
            Self::South => "South",
            Self::West => "West",
        }
    }
}

/// A paper size. Sheets can have either side of it across.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PaperSize {
    A0,
    #[default]
    A1,
    A2,
    A3,
    A4,
}

impl PaperSize {
    pub const ALL: [Self; 5] = [Self::A0, Self::A1, Self::A2, Self::A3, Self::A4];

    pub fn name(self) -> &'static str {
        match self {
            Self::A0 => "A0",
            Self::A1 => "A1",
            Self::A2 => "A2",
            Self::A3 => "A3",
            Self::A4 => "A4",
        }
    }

    /// Width and height in millimetres.
    pub fn size(self) -> (f64, f64) {
        match self {
            Self::A0 => (1189.0, 841.0),
            Self::A1 => (841.0, 594.0),
            Self::A2 => (594.0, 420.0),
            Self::A3 => (420.0, 297.0),
            Self::A4 => (297.0, 210.0),
        }
    }
}

/// What a viewport looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placed {
    Plan(ElementId),
    Elevation(Facing),
    Section(ElementId),
    Schedule(ElementId),
    /// The whole model, as the usual 3D view was last saved. If it never was,
    /// from above one corner.
    Model,
    /// The same from where a 3D view with a name looks.
    Saved(ElementId),
    /// What each keynote used anywhere stands for.
    Keynotes,
}

impl Placed {
    pub(crate) fn element(self) -> Option<ElementId> {
        match self {
            Self::Plan(id) | Self::Section(id) | Self::Schedule(id) | Self::Saved(id) => Some(id),
            Self::Elevation(_) | Self::Model | Self::Keynotes => None,
        }
    }

    /// Whether it can be on several sheets at once.
    pub(crate) fn repeats(self) -> bool {
        matches!(self, Self::Schedule(_) | Self::Model | Self::Keynotes)
    }

    /// Whether it is a drawing, which has a number on its sheet. Tables do not.
    fn is_numbered(self) -> bool {
        !matches!(self, Self::Schedule(_) | Self::Keynotes)
    }

    /// Whether the viewport says how large to draw it. Plans have a scale of
    /// their own, and schedules have none.
    pub fn is_scaled_here(self) -> bool {
        !matches!(self, Self::Plan(_) | Self::Schedule(_) | Self::Keynotes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub view: Placed,
    /// Its middle, in millimetres from the bottom left corner of the sheet. Part
    /// of a schedule has its top left corner there instead, so that those
    /// beside each other stay level however many rows there are.
    pub at: Point2,
    /// Used only if [`Placed::is_scaled_here`].
    pub scale: u32,
    /// Which part of a schedule it shows, if not all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<SchedulePart>,
}

/// One of several parts of a schedule that is too long to be in one piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulePart {
    /// From 1 up.
    pub nth: u8,
    /// How many there are, all with about as many rows.
    pub of: u8,
}

impl SchedulePart {
    /// The most that a schedule can be split into.
    pub const MOST: u8 = 12;

    /// Which rows are in it. The heading of a group goes with what is under
    /// it, and no part starts or ends with an empty row.
    pub fn rows(self, all: &[crate::ScheduleRow]) -> std::ops::Range<usize> {
        use crate::ScheduleRow as Row;
        let starts = |nth: u8| {
            if nth >= self.of {
                return all.len();
            }
            // Any that are left over go in the first of them.
            let mut at = (all.len() * usize::from(nth)).div_ceil(usize::from(self.of).max(1));
            while at > 0 && matches!(all[at - 1], Row::Header(_)) {
                at -= 1;
            }
            while at < all.len() && all[at] == Row::Blank {
                at += 1;
            }
            at
        };
        let (from, mut to) = (starts(self.nth.saturating_sub(1)), starts(self.nth));
        while to > from && all[to - 1] == Row::Blank {
            to -= 1;
        }
        from..to.max(from)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Sheet {
    pub number: String,
    pub name: String,
    pub size: PaperSize,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub shape: crate::SheetShape,
    pub drawn_by: String,
    pub checked_by: String,
    /// What the project's own parameters are on it.
    #[serde(
        with = "crate::model::pairs",
        default,
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    pub values: std::collections::BTreeMap<crate::ParameterId, crate::Value>,
    pub date: String,
    pub viewports: Vec<Viewport>,
    /// What each view on it is numbered, as in "2 / A101". Any without a
    /// number gets the next one when the sheet is changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<(Placed, String)>,
    /// Any from before the project's list of them, such as
    /// `P1 = First issue; P2 = Doors moved`, the latest last.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revisions: String,
    /// Those of the project that it has whether or not there are clouds on it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub revised: BTreeSet<u32>,
    /// Which of the project's title blocks is round it, by name. The usual one
    /// if it has none, or that has gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_block: Option<String>,
    /// The name of the guide grid shown on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<String>,
}

/// Something drawn round sheets in place of the usual title block, at its size
/// on paper. Words in it such as `{number}` stand for what they name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TitleBlock {
    pub name: String,
    pub drawing: Arc<crate::ImportedDrawing>,
}

/// There was only one at first, for every sheet, and it had no name.
fn title_blocks<'de, D>(from: D) -> std::result::Result<Vec<TitleBlock>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Many(Vec<TitleBlock>),
        One(Arc<crate::ImportedDrawing>),
    }
    Ok(match Saved::deserialize(from)? {
        Saved::Many(all) => all,
        Saved::One(drawing) => vec![TitleBlock {
            name: "Title block".into(),
            drawing,
        }],
    })
}

/// What every title block says about the project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub name: String,
    pub number: String,
    pub client: String,
    pub address: String,
    pub status: String,
    /// What keynotes stand for, such as `F10 = Facing brick; P20 = Skirting`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keynotes: String,
    /// The file that others are from.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub keynote_table: crate::KeynoteTable,
    /// What sheets can have round them, besides the usual title block.
    #[serde(
        default,
        alias = "title_block",
        deserialize_with = "title_blocks",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub title_blocks: Vec<TitleBlock>,
    /// What sheets can have to line views up with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<crate::GuideGrid>,
    /// Once there are any, or how they are numbered is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revisions: Option<crate::Revisions>,
    /// What the energy model and heat loads go by, once they are changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub energy: Option<crate::EnergySettings>,
    /// Where the project is, once a survey has said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub survey: Option<crate::SurveyPoint>,
    /// What it came with from another program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received: Option<Box<crate::ReceivedProject>>,
    /// The sun that casts shadows, once it is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun: Option<crate::SunSettings>,
    /// Other suns, kept to go back to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suns: Vec<crate::SunPreset>,
    /// Ways to sort what the browser lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub browsing: Vec<crate::browse::Arrangement>,
    /// How detailed views are at each scale, once that is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<crate::DetailScales>,
    /// How wide pens draw, once that is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weights: Option<crate::LineWeights>,
    /// How underlays are drawn, once that is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<crate::UnderlayStyle>,
    /// How rooms are measured, once that is changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<crate::RoomSums>,
    /// What each area scheme is for, where that has been said.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub schemes_about: std::collections::BTreeMap<crate::ElementId, String>,
    /// Sheets and views to print together.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub print_sets: Vec<crate::PrintSet>,
    /// Ways to print them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub print_setups: Vec<crate::NamedSetup>,
    /// How phase filters draw what they override, where that is not usual.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub phase_graphics: std::collections::BTreeMap<crate::PhaseStatus, crate::Graphics>,
    /// Ways of writing DWG and DXF files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cad_setups: Vec<crate::CadSetup>,
    /// The one of those that is used, if not the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cad_setup: Option<String>,
}

impl ProjectInfo {
    pub(crate) fn check_title_blocks(&self) -> Result<()> {
        for (i, block) in self.title_blocks.iter().enumerate() {
            check_name(&block.name)?;
            block.drawing.check()?;
            if self.title_blocks[..i].iter().any(|b| b.name == block.name) {
                return Err(Error::DuplicateName(block.name.clone()));
            }
        }
        Ok(())
    }

    /// What is wrong with the settings in it, if anything.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        let energy = self.energy.and_then(|e| e.problem());
        let sun = || self.sun.and_then(|s| s.problem());
        let detail = || self.detail.and_then(|d| d.problem());
        let weights = || self.weights.as_ref().and_then(|w| w.problem());
        let suns = || crate::sun::problem_of(&self.suns);
        energy
            .or_else(|| self.survey.as_ref().and_then(|s| s.problem()))
            .or_else(sun)
            .or_else(suns)
            .or_else(detail)
            .or_else(weights)
            .or_else(|| self.revisions.as_ref().and_then(|r| r.problem()))
            .or_else(|| self.keynote_table.problem())
            .or_else(|| crate::print::problem_of(&self.print_sets, &self.print_setups))
            .or_else(|| crate::cad_setup::problem_of(&self.cad_setups, self.cad_setup.as_deref()))
    }
}

fn is_usual<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The pairs in a list such as `P1 = First issue; P2 = Doors moved`.
pub fn read_pairs(text: &str) -> Vec<(String, String)> {
    let parts = text.split([';', '\n']).map(str::trim);
    let parts = parts.filter(|p| !p.is_empty());
    let pairs = parts.map(|part| {
        let (key, rest) = part.split_once('=').unwrap_or((part, ""));
        (key.trim().into(), rest.trim().into())
    });
    pairs.collect()
}

impl Sheet {
    /// Takes off views of things that have gone.
    pub(crate) fn forget(&mut self, gone: impl Fn(ElementId) -> bool) {
        self.viewports
            .retain(|v| !v.view.element().is_some_and(&gone));
        self.numbers
            .retain(|(v, _)| !v.element().is_some_and(&gone));
    }

    /// The numbers of everything on it, with the next ones for whatever has none.
    fn settled(&self) -> Vec<(Placed, String)> {
        let mut all: Vec<(Placed, String)> = vec![];
        let views = || self.viewports.iter().map(|v| v.view);
        let kept = self.numbers.iter().filter(|(v, n)| {
            v.is_numbered() && !n.trim().is_empty() && views().any(|view| view == *v)
        });
        all.extend(kept.map(|(v, n)| (*v, n.trim().to_string())));
        for view in views().filter(|v| v.is_numbered()) {
            if all.iter().any(|(v, _)| *v == view) {
                continue;
            }
            let mut free = (1..).map(|n: u32| n.to_string());
            let free = free.find(|n| !all.iter().any(|(_, other)| other == n));
            all.push((view, free.expect("there is always another number")));
        }
        all
    }

    /// What a view on it is numbered, unless it is a table.
    pub fn number_of(&self, view: Placed) -> Option<String> {
        let mut all = self.settled().into_iter();
        all.find(|(v, _)| *v == view).map(|(_, n)| n)
    }

    /// Gives a view another number. One that has it already gets the old one.
    pub fn renumber(&mut self, view: Placed, number: &str) {
        let mut all = self.settled();
        let Some(i) = all.iter().position(|(v, _)| *v == view) else {
            return;
        };
        let number = number.trim().to_string();
        let old = all[i].1.clone();
        if let Some(other) = all.iter().position(|(_, n)| *n == number) {
            all[other].1 = old;
        }
        all[i].1 = number;
        self.numbers = all;
    }

    pub(crate) fn check(&self, doc: &Document) -> Result<()> {
        check_name(&self.number)?;
        doc.check_own_values(crate::Category::Sheets, &self.values)?;
        check_name(&self.name)?;
        for (i, (_, number)) in self.numbers.iter().enumerate() {
            check_name(number)?;
            if self.numbers[..i].iter().any(|(_, n)| n == number) {
                return Err(Error::DuplicateName(number.clone()));
            }
        }
        for viewport in &self.viewports {
            check_points(&[viewport.at])?;
            if viewport.scale < MIN_SIZE as u32 {
                return Err(Error::InvalidValue("that scale is out of range".into()));
            }
            if let Some(SchedulePart { nth, of }) = viewport.part {
                if !matches!(viewport.view, Placed::Schedule(_)) {
                    return Err(Error::InvalidValue("only schedules are split".into()));
                }
                if !(2..=SchedulePart::MOST).contains(&of) || !(1..=of).contains(&nth) {
                    return Err(Error::InvalidValue("there is no such part".into()));
                }
            }
            match viewport.view {
                Placed::Plan(id) => drop(doc.view_kind(id)?),
                Placed::Section(id) => drop(doc.section_cut(id)?),
                Placed::Schedule(id) => drop(doc.schedule(id)?.name.len()),
                Placed::Saved(id) => doc.check_named_view(id)?,
                Placed::Elevation(_) | Placed::Model | Placed::Keynotes => {}
            }
        }
        Ok(())
    }
}

impl Document {
    pub fn sheet(&self, id: ElementId) -> Result<&Sheet> {
        match self.record(id)? {
            Record::Sheet(sheet) => Ok(sheet),
            _ => Err(wrong_kind(id, "sheet")),
        }
    }

    /// Every sheet, in order of their numbers.
    pub fn sheets(&self) -> Vec<ElementId> {
        let sheets = self.others().filter_map(|(id, r)| match r {
            Record::Sheet(sheet) => Some((id, &sheet.number)),
            _ => None,
        });
        let mut sheets: Vec<_> = sheets.collect();
        sheets.sort_by(|a, b| crate::schedule::natural(a.1, b.1));
        sheets.into_iter().map(|(id, _)| id).collect()
    }

    /// The sheet that a view is already on, if it can only be on one.
    pub fn sheet_of(&self, view: Placed) -> Option<ElementId> {
        let mut sheets = self.sheets().into_iter();
        sheets.find(|id| {
            let sheet = self.sheet(*id);
            !self.repeats(view) && sheet.is_ok_and(|s| s.viewports.iter().any(|v| v.view == view))
        })
    }

    /// Every view that is on a sheet, with its number and that of the sheet.
    pub fn places_on_sheets(&self) -> Vec<(Placed, String)> {
        let sheets = self.sheets().into_iter();
        let sheets = sheets.filter_map(|id| self.sheet(id).ok());
        let all = sheets.flat_map(|sheet| {
            let numbers = sheet.settled().into_iter();
            numbers.map(|(view, number)| (view, format!("{number} / {}", sheet.number)))
        });
        all.collect()
    }

    /// The number of a view and that of its sheet, such as "2 / A101", once
    /// it is on one.
    pub fn place_on_sheet(&self, view: Placed) -> Option<String> {
        let sheet = self.sheet(self.sheet_of(view)?).ok()?;
        Some(match sheet.number_of(view) {
            Some(number) => format!("{number} / {}", sheet.number),
            None => sheet.number.clone(),
        })
    }

    pub fn project(&self) -> ProjectInfo {
        let mut records = self.others();
        let found = records.find_map(|(_, r)| match r {
            Record::Project(project) => Some((**project).clone()),
            _ => None,
        });
        found.unwrap_or_default()
    }

    /// The title block that a sheet has, unless it is the usual one.
    pub fn title_block_of(&self, sheet: &Sheet) -> Option<Arc<crate::ImportedDrawing>> {
        let name = sheet.title_block.as_ref()?;
        let mut blocks = self.project().title_blocks.into_iter();
        Some(blocks.find(|b| b.name == *name)?.drawing)
    }

    /// The number after that of the last sheet.
    pub fn next_sheet_number(&self) -> String {
        let last = self.sheets().last().and_then(|id| self.sheet(*id).ok());
        last.map_or("A101".into(), |s| increment(&s.number, false))
    }
}

impl Transaction<'_> {
    fn check_sheet(&self, sheet: &Sheet, own: Option<ElementId>) -> Result<()> {
        sheet.check(self)?;
        self.check_unique(&sheet.number, own, |r| matches!(r, Record::Sheet(_)))?;
        for (i, viewport) in sheet.viewports.iter().enumerate() {
            let view = viewport.view;
            let twice = sheet.viewports[..i].iter().any(|v| v.view == view);
            let elsewhere = self.sheet_of(view).is_some_and(|id| Some(id) != own);
            if !self.repeats(view) && (twice || elsewhere) {
                return Err(Error::InvalidValue(
                    "that view is already on a sheet".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn create_sheet(&mut self, mut sheet: Sheet) -> Result<ElementId> {
        sheet.numbers = sheet.settled();
        self.check_sheet(&sheet, None)?;
        self.scale_by_templates(None, &mut sheet)?;
        self.match_legends(None, &mut sheet)?;
        self.keep_scales(&sheet.viewports)?;
        Ok(self.add(Record::Sheet(sheet)))
    }

    /// Has views be as large as their templates say. Refuses to change that of
    /// one which was there already.
    fn scale_by_templates(&self, own: Option<ElementId>, sheet: &mut Sheet) -> Result<()> {
        let was = own.and_then(|id| self.sheet(id).ok());
        for viewport in &mut sheet.viewports {
            let side = match viewport.view {
                Placed::Elevation(facing) => crate::Side::Facing(facing),
                Placed::Section(id) => crate::Side::Section(id),
                _ => continue,
            };
            let Some(template) = self.scaled_by(side) else {
                continue;
            };
            let scale = template.settings.scale;
            let there = was.is_some_and(|s| s.viewports.iter().any(|v| v.view == viewport.view));
            if there && viewport.scale != scale {
                return Err(crate::view::locked(template));
            }
            viewport.scale = scale;
        }
        Ok(())
    }

    /// Has each legend be as large on every sheet as it is on one that changes.
    fn match_legends(&mut self, own: Option<ElementId>, sheet: &mut Sheet) -> Result<()> {
        let views = sheet.viewports.iter().map(|v| v.view);
        let views: Vec<_> = views
            .filter(|v| matches!(v, Placed::Section(id) if self.is_legend(*id)))
            .collect();
        for view in views {
            let was = self.scale_of(view);
            let mut changed = sheet.viewports.iter().filter(|v| v.view == view);
            let scale = changed.find(|v| v.scale != was).map_or(was, |v| v.scale);
            let on = sheet.viewports.iter_mut().filter(|v| v.view == view);
            on.for_each(|v| v.scale = scale);
            for other in self.sheets().into_iter().filter(|id| Some(*id) != own) {
                let mut other_sheet = self.sheet(other)?.clone();
                let on = other_sheet.viewports.iter_mut();
                let mut on = on.filter(|v| v.view == view && v.scale != scale).peekable();
                if on.peek().is_some() {
                    on.for_each(|v| v.scale = scale);
                    self.write(other, Some(Record::Sheet(other_sheet)));
                }
            }
        }
        Ok(())
    }

    /// Views stay as large as they are on a sheet once they are off it, or it
    /// is deleted.
    fn keep_scales(&mut self, viewports: &[Viewport]) -> Result<()> {
        for viewport in viewports {
            let side = match viewport.view {
                Placed::Elevation(facing) => crate::Side::Facing(facing),
                Placed::Section(id) if self.section(id).is_ok() => crate::Side::Section(id),
                _ => continue,
            };
            // What it had of its own is kept for when it has no template.
            let own = self.own_upright(Some(side)).scale;
            if self.scaled_by(side).is_none() && own != Some(viewport.scale) {
                self.update_upright(Some(side), |u| u.scale = Some(viewport.scale))?;
            }
        }
        Ok(())
    }

    pub fn set_sheet(&mut self, id: ElementId, mut sheet: Sheet) -> Result<()> {
        sheet.numbers = sheet.settled();
        let was = self.sheet_size(self.sheet(id)?);
        let now = self.sheet_size(&sheet);
        keep_on(&mut sheet, was, now);
        self.sheet(id)?;
        self.check_sheet(&sheet, Some(id))?;
        self.scale_by_templates(Some(id), &mut sheet)?;
        self.match_legends(Some(id), &mut sheet)?;
        let left = self.sheet(id)?.viewports.iter();
        let left = left.filter(|v| !sheet.viewports.iter().any(|on| on.view == v.view));
        let left: Vec<_> = left.copied().collect();
        self.keep_scales(&left)?;
        self.keep_scales(&sheet.viewports)?;
        self.write(id, Some(Record::Sheet(sheet)));
        Ok(())
    }

    /// Adds a title block for sheets to have, or changes the one with that name
    /// wherever it is.
    pub fn set_title_block(
        &mut self,
        name: &str,
        drawing: Arc<crate::ImportedDrawing>,
    ) -> Result<()> {
        let mut project = self.project();
        let name = name.trim().to_string();
        let mut blocks = project.title_blocks.iter_mut();
        let sheets: Vec<_> = self
            .sheets()
            .into_iter()
            .map(|id| (id, self.sheet(id).cloned()))
            .collect();
        let sizes: Vec<_> = sheets
            .iter()
            .map(|(_, s)| s.as_ref().ok().map(|s| self.sheet_size(s)))
            .collect();
        match blocks.find(|b| b.name == name) {
            Some(block) => block.drawing = drawing,
            None => project.title_blocks.push(TitleBlock { name, drawing }),
        }
        self.set_project(project)?;
        // Sheets as large as it are made smaller with it.
        for ((id, sheet), was) in sheets.into_iter().zip(sizes) {
            let (Ok(mut sheet), Some(was)) = (sheet, was) else {
                continue;
            };
            let before = sheet.viewports.clone();
            let now = self.sheet_size(&sheet);
            keep_on(&mut sheet, was, now);
            if sheet.viewports != before {
                self.write(id, Some(Record::Sheet(sheet)));
            }
        }
        Ok(())
    }

    /// Takes a title block away. Sheets that had it have the usual one.
    pub fn remove_title_block(&mut self, name: &str) -> Result<()> {
        let mut project = self.project();
        project.title_blocks.retain(|b| b.name != name);
        self.set_project(project)?;
        for id in self.sheets() {
            let sheet = self.sheet(id)?;
            if sheet.title_block.as_deref() == Some(name) {
                let sheet = Sheet {
                    title_block: None,
                    ..sheet.clone()
                };
                self.write(id, Some(Record::Sheet(sheet)));
            }
        }
        Ok(())
    }

    pub fn set_project(&mut self, project: ProjectInfo) -> Result<()> {
        project.check_title_blocks()?;
        crate::guide::check_guides(&project.guides)?;
        if let Some(problem) = project.problem() {
            return Err(Error::InvalidValue(problem.into()));
        }
        crate::browse::check_arrangements(self, &project.browsing)?;
        project.underlay.map_or(Ok(()), |u| u.check(self))?;
        let id = {
            let mut records = self.others();
            records.find_map(|(id, r)| matches!(r, Record::Project(_)).then_some(id))
        };
        match id {
            Some(id) => self.write(id, Some(Record::Project(Box::new(project)))),
            None => drop(self.add(Record::Project(Box::new(project)))),
        }
        Ok(())
    }
}

/// Moves in the views that a sheet getting smaller would leave beyond its
/// right or top edge, by as much as it got smaller, so that those near that
/// edge stay as near it.
fn keep_on(sheet: &mut Sheet, (was_w, was_h): (f64, f64), (w, h): (f64, f64)) {
    for viewport in &mut sheet.viewports {
        if w < was_w && viewport.at.x > w {
            viewport.at.x = (viewport.at.x - (was_w - w)).max(0.0);
        }
        if h < was_h && viewport.at.y > h {
            viewport.at.y = (viewport.at.y - (was_h - h)).max(0.0);
        }
    }
}
