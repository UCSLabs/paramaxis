//! What keynotes stand for, as read from a file that an office shares.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::{Draft, Drafting};
use crate::model::{Record, Shape};
use crate::transaction::{Transaction, check_name};
use crate::{BuildingModel, BuiltIn, Document, ElementId, Placed, Point2, Result, Side, Value};

/// One line of a keynote file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keynote {
    pub key: String,
    pub says: String,
    /// The key of the heading that it is under. Empty at the top.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub under: String,
}

/// More than any published list has.
const MOST: usize = 50_000;
/// How many headings one can be under.
const DEEPEST: usize = 20;

/// The keynotes that a project chooses from, besides those typed into it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct KeynoteTable {
    /// Where they were read from.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default)]
    pub notes: Arc<Vec<Keynote>>,
    /// Numbered from 1 on each sheet, rather than showing their keys.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_sheet: bool,
}

/// What a keynote is about, if it says whatever that has for its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeynoteOf {
    /// Its type has the key.
    Element(ElementId),
    /// The material of one layer of it has the key.
    Material { of: ElementId, material: ElementId },
    /// What the material of one layer of it is, in words. This is no keynote,
    /// though it looks and is placed like one.
    Description { of: ElementId, material: ElementId },
}

impl KeynoteOf {
    /// What it points to.
    pub fn element(self) -> ElementId {
        match self {
            Self::Element(id)
            | Self::Material { of: id, .. }
            | Self::Description { of: id, .. } => id,
        }
    }

    pub(crate) fn element_mut(&mut self) -> &mut ElementId {
        match self {
            Self::Element(id)
            | Self::Material { of: id, .. }
            | Self::Description { of: id, .. } => id,
        }
    }
}

impl KeynoteTable {
    pub(crate) fn problem(&self) -> Option<&'static str> {
        check(&self.notes).err()
    }
}

/// What is wrong with a list of keynotes, if anything.
fn check(notes: &[Keynote]) -> std::result::Result<(), &'static str> {
    if notes.len() > MOST {
        return Err("there are too many keynotes");
    }
    let mut under = BTreeMap::new();
    for note in notes {
        if check_name(&note.key).is_err() || note.says.contains(char::is_control) {
            return Err("a keynote has a key or words that cannot be used");
        }
        if under.insert(&*note.key, &*note.under).is_some() {
            return Err("two keynotes have the same key");
        }
    }
    for note in notes {
        let mut at = &*note.key;
        let mut steps = 0;
        while let Some(next) = under.get(at) {
            (at, steps) = (next, steps + 1);
            if steps > DEEPEST {
                return Err("keynotes are under each other in a circle, or too deep");
            }
        }
    }
    Ok(())
}

/// Reads a keynote file: a key, what it stands for, and the key of its heading
/// if it has one, with tabs between them and one to a line.
pub fn read_keynotes(text: &str) -> std::result::Result<Vec<Keynote>, String> {
    let mut notes: Vec<Keynote> = vec![];
    let mut seen = BTreeSet::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split('\t').map(str::trim);
        let key = parts.next().unwrap_or_default().to_string();
        let Some(says) = parts.next() else {
            return Err(format!("line {} has no tab after its key", i + 1));
        };
        if !seen.insert(key.clone()) {
            return Err(format!("line {}: {key} is there twice", i + 1));
        }
        notes.push(Keynote {
            key,
            says: says.into(),
            under: parts.next().unwrap_or_default().into(),
        });
    }
    if notes.is_empty() {
        return Err("there are no keynotes in it".into());
    }
    check(&notes)?;
    Ok(notes)
}

impl Document {
    fn project_info(&self) -> Option<&crate::ProjectInfo> {
        self.others().find_map(|(_, r)| match r {
            Record::Project(project) => Some(&**project),
            _ => None,
        })
    }

    pub fn keynote_table(&self) -> Option<&KeynoteTable> {
        self.project_info().map(|p| &p.keynote_table)
    }

    /// What each of some keys stands for: what was typed into the project, or
    /// else what its file says.
    pub fn explain_keys(&self, keys: &BTreeSet<String>) -> Vec<(String, String)> {
        let info = self.project_info();
        let mut known: BTreeMap<String, &str> = BTreeMap::new();
        let file = info.iter().flat_map(|p| p.keynote_table.notes.iter());
        for note in file {
            known.insert(note.key.to_lowercase(), &note.says);
        }
        let typed = info.map(|p| crate::read_pairs(&p.keynotes));
        let typed = typed.unwrap_or_default();
        for (key, says) in &typed {
            known.insert(key.to_lowercase(), says);
        }
        let explain = |key: &String| {
            let says = known.get(&key.to_lowercase());
            let says = says.copied().unwrap_or("(not in the list)");
            (key.clone(), says.to_string())
        };
        let mut all: Vec<_> = keys.iter().map(explain).collect();
        all.sort_by(|a, b| crate::schedule::natural(&a.0, &b.0));
        all
    }

    /// Every keynote in use, with what it stands for, in order.
    pub fn keynotes_used(&self) -> Vec<(String, String)> {
        self.explain_keys(&self.keys_where(|_| true))
    }

    /// The same for those on some views, such as all that are on one sheet.
    /// What a view is cropped to leaves out the others on it.
    pub fn keynotes_on(&self, views: &[Placed]) -> Vec<(String, String)> {
        let side = |side| {
            let crop = self.upright(Some(side)).cropped_to();
            let crop = crop.map(|c| [c.low, c.high].map(|[x, y]| Point2::new(x, y)));
            (None, Some(side), crop)
        };
        let views = views.iter().filter_map(|v| match *v {
            Placed::Plan(id) => Some((Some(self.whole_view(id)), None, self.crop(id))),
            Placed::Elevation(facing) => Some(side(Side::Facing(facing))),
            Placed::Section(id) => Some(side(Side::Section(id))),
            _ => None,
        });
        let views: Vec<_> = views.collect();
        self.explain_keys(&self.keys_where(|d| {
            let Draft::Keynote { at, .. } = d.kind else {
                return false;
            };
            views.iter().any(|(view, side, crop)| {
                let is_seen = crop.is_none_or(|[low, high]| {
                    (low.x..=high.x).contains(&at.x) && (low.y..=high.y).contains(&at.y)
                });
                (d.view, d.side) == (*view, *side) && is_seen
            })
        }))
    }

    /// The key that something has, which is empty if it has none.
    pub fn key_about(&self, about: KeynoteOf) -> String {
        match about {
            KeynoteOf::Element(id) => {
                let kind = self.type_of(id).and_then(|kind| self.type_record(kind));
                let key = kind
                    .ok()
                    .and_then(|k| k.values.get(&BuiltIn::Keynote.into()));
                match key {
                    Some(Value::Text(key)) => key.clone(),
                    _ => String::new(),
                }
            }
            KeynoteOf::Material { material, .. } => {
                let material = self.material(material);
                material.map_or(String::new(), |m| m.keynote.clone())
            }
            KeynoteOf::Description { .. } => String::new(),
        }
    }

    /// What a material is described as, or what it is called if it is not.
    pub fn described(&self, material: ElementId) -> Option<&str> {
        let material = self.material(material).ok()?;
        Some(match material.description.trim() {
            "" => &material.name,
            description => description,
        })
    }

    /// The key that a keynote shows, if it is one.
    pub fn key_of(&self, draft: &Draft) -> Option<String> {
        match draft {
            Draft::Keynote {
                about: Some(KeynoteOf::Description { .. }),
                ..
            } => None,
            Draft::Keynote {
                about: Some(about), ..
            } => Some(self.key_about(*about)),
            Draft::Keynote { key, .. } => Some(key.clone()),
            _ => None,
        }
    }

    /// What the part of a wall, floor, ceiling or roof at a place is made of,
    /// as far as its layers say. `up` is the height of that where it is seen
    /// from the side, and `looking` is the way that it is seen. From above, it
    /// is the layer that a wall has there and the top of anything else.
    pub fn material_at(
        &self,
        model: &BuildingModel,
        id: ElementId,
        at: Point2,
        side: Option<(f64, (f64, f64))>,
    ) -> Option<ElementId> {
        let layers = self.materials_in(self.type_of(id).ok()?);
        let only = || layers.iter().flatten().next().copied();
        if let Some(wall) = model.walls().get(&id) {
            let parts = wall.each_layer();
            let inside = parts
                .iter()
                .position(|(part, _)| crate::is_inside(&part.outline(), at));
            if parts.len() == layers.len()
                && let Some(i) = inside
            {
                return layers[i];
            }
            let Some((_, (x, y))) = side else {
                return only();
            };
            // Whichever face is towards whoever is looking.
            let geometry = wall.geometry;
            let (outer, inner) = (
                geometry.exterior_face.at(0.0),
                geometry.interior_face.at(0.0),
            );
            let inward = (inner.x - outer.x) * x + (inner.y - outer.y) * y;
            return match inward >= 0.0 {
                true => *layers.first()?,
                false => *layers.last()?,
            };
        }
        let slab = model.slabs().get(&id)?;
        let Some((up, _)) = side else {
            let from_below = slab.category == crate::Category::Ceilings;
            return match from_below {
                true => *layers.last()?,
                false => *layers.first()?,
            };
        };
        let bottom = slab.underside(at);
        let inside = bottom.and_then(|bottom| {
            let depth = 1.0 - (up - bottom) / slab.thickness;
            let made = self.made_of(self.type_of(id).ok()?);
            let i = made.iter().position(|(to, _)| depth <= *to)?;
            (depth >= 0.0).then(|| layers[i])
        });
        inside.unwrap_or_else(|| layers.first().copied().flatten())
    }

    fn keys_where(&self, wanted: impl Fn(&Drafting) -> bool) -> BTreeSet<String> {
        let used = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Drafting(d) if wanted(d) => self.key_of(&d.kind).filter(|key| !key.is_empty()),
            _ => None,
        });
        used.collect()
    }

    /// The number that each keynote has on the sheet that a view is on. Empty
    /// where they show their keys instead.
    pub(crate) fn keynote_numbers(&self, view: Placed) -> BTreeMap<String, String> {
        if !self.keynote_table().is_some_and(|t| t.by_sheet) {
            return BTreeMap::new();
        }
        let sheet = self.sheet_of(view).and_then(|id| self.sheet(id).ok());
        let views = sheet.map_or(vec![], |s| s.viewports.iter().map(|v| v.view).collect());
        let keys = self.keynotes_on(&views).into_iter().enumerate();
        keys.map(|(i, (key, _))| (key, (i + 1).to_string()))
            .collect()
    }
}

/// A keynote with its number in place of its key, if it has one.
pub(crate) fn numbered(
    doc: &Document,
    draft: &Draft,
    numbers: &BTreeMap<String, String>,
) -> Option<Draft> {
    let Draft::Keynote { at, to, .. } = draft else {
        return None;
    };
    Some(Draft::Keynote {
        at: *at,
        to: *to,
        key: numbers.get(&doc.key_of(draft)?)?.clone(),
        about: None,
    })
}

impl Transaction<'_> {
    /// Makes a keynote say something else. One that is about a type or a
    /// material changes that, and so all that are about the same.
    pub fn set_key(&mut self, id: ElementId, to: &str) -> Result<()> {
        check_name(to)?;
        let mut instance = self.instance(id)?.clone();
        match &mut instance.shape {
            Shape::Drafting(Drafting {
                kind: Draft::Keynote { key, about, .. },
                ..
            }) => match *about {
                None => *key = to.into(),
                Some(KeynoteOf::Element(id)) => {
                    let kind = self.type_of(id)?;
                    return self.set_parameter(kind, BuiltIn::Keynote, Value::Text(to.into()));
                }
                Some(KeynoteOf::Material { material, .. }) => {
                    let mut new = self.material(material)?.clone();
                    new.keynote = to.into();
                    return self.set_material(material, new);
                }
                Some(KeynoteOf::Description { .. }) => return Err(wrong_kind(id, "keynote")),
            },
            _ => return Err(wrong_kind(id, "keynote")),
        }
        self.write(id, Some(Record::Instance(instance)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_with_their_headings() {
        let text =
            "# Ours\nF\tMasonry\t\nF10\tFacing brick\tF\n\nF10.1\tSoldier course\tF10\r\nZ\tOther";
        let notes = read_keynotes(text).unwrap();
        assert_eq!(notes.len(), 4);
        assert_eq!(
            (&*notes[2].says, &*notes[2].under),
            ("Soldier course", "F10")
        );
        assert_eq!((&*notes[3].says, &*notes[3].under), ("Other", ""));
    }

    #[test]
    fn files_that_make_no_sense_are_refused() {
        let wrong = |text: &str| read_keynotes(text).unwrap_err();
        assert!(wrong("A letter about bricks").contains("line 1 has no tab"));
        assert!(wrong("A\tx\nA\ty").contains("line 2: A is there twice"));
        assert!(wrong("A\tx\tB\nB\ty\tA").contains("circle"));
        assert!(wrong("\n# nothing\n").contains("no keynotes"));
    }
}
