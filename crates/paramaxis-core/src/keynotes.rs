//! What keynotes stand for, as read from a file that an office shares.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::drafting::{Draft, Drafting};
use crate::model::{Record, Shape};
use crate::transaction::{Transaction, check_name};
use crate::{Document, ElementId, Placed, Result, Side};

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
    pub fn keynotes_on(&self, views: &[Placed]) -> Vec<(String, String)> {
        self.explain_keys(&self.keys_where(|d| {
            views.iter().any(|v| match *v {
                Placed::Plan(id) => d.view == Some(self.whole_view(id)),
                Placed::Elevation(facing) => d.side == Some(Side::Facing(facing)),
                Placed::Section(id) => d.side == Some(Side::Section(id)),
                _ => false,
            })
        }))
    }

    fn keys_where(&self, wanted: impl Fn(&Drafting) -> bool) -> BTreeSet<String> {
        let used = self.instances().filter_map(|(_, i)| match &i.shape {
            Shape::Drafting(d) if wanted(d) => match &d.kind {
                Draft::Keynote { key, .. } => Some(key.clone()),
                _ => None,
            },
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
pub(crate) fn numbered(draft: &Draft, numbers: &BTreeMap<String, String>) -> Option<Draft> {
    let Draft::Keynote { at, to, key } = draft else {
        return None;
    };
    Some(Draft::Keynote {
        at: *at,
        to: *to,
        key: numbers.get(key)?.clone(),
    })
}

impl Transaction<'_> {
    /// Makes keynotes say something else.
    pub fn set_key(&mut self, id: ElementId, to: &str) -> Result<()> {
        check_name(to)?;
        let mut instance = self.instance(id)?.clone();
        match &mut instance.shape {
            Shape::Drafting(Drafting {
                kind: Draft::Keynote { key, .. },
                ..
            }) => *key = to.into(),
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
