//! Choosing keynotes from the project's file of them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use iced::widget::{button, column, pick_list, row, scrollable, space, text, text_input};
use iced::{Center, Element, Fill, Task, Theme};
use paramaxis_core::{
    BuildingModel, Document, ElementId, Keynote, KeynoteOf, KeynoteTable, Point2, ProjectInfo,
    read_pairs,
};
use paramaxis_tools::{DraftKind, KeynoteFrom};

use crate::app::{App, Command, Message as AppMessage};
use crate::dialog::{action, cancel, main, title};
use crate::review;
use crate::tool::Tool;

const TEXT_SIZE: f32 = 12.0;
/// How many are listed. Typing part of one finds the rest.
const SHOWN: usize = 300;

/// What is being chosen, as the dialog has it.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// The keynote to change, if not those still to be drawn.
    of: Option<ElementId>,
    find: String,
    open: BTreeSet<String>,
    chosen: Option<String>,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Find(String),
    /// Opens a heading, or closes it.
    Open(String),
    Choose(String),
    Use,
    /// Asks for a file of them.
    Load,
    Loaded(Option<PathBuf>),
    Reload,
    /// Forgets the file, but not what is drawn.
    Remove,
    BySheet(bool),
    Cancel,
}

/// One in the list, with how far in it goes.
struct Line<'a> {
    key: &'a str,
    says: &'a str,
    depth: usize,
    /// Whether it is open, if there is anything under it.
    open: Option<bool>,
}

/// What there is to choose from: those typed into the project, then those in
/// its file, as far as they match what is looked for or are in open headings.
fn lines<'a>(typed: &'a [Keynote], table: &'a [Keynote], draft: &Draft) -> Vec<Line<'a>> {
    let all = || typed.iter().chain(table);
    let known: BTreeMap<&str, &Keynote> = table.iter().map(|n| (&*n.key, n)).collect();
    let mut under: BTreeMap<&str, Vec<&Keynote>> = BTreeMap::new();
    for note in all() {
        let heading = known.get(&*note.under).map_or("", |n| &*n.key);
        under.entry(heading).or_default().push(note);
    }
    let find = draft.find.trim().to_lowercase();
    // What matches, and the headings that those are under.
    let wanted = (!find.is_empty()).then(|| {
        let mut wanted = BTreeSet::new();
        let has = |n: &&Keynote| {
            n.key.to_lowercase().contains(&find) || n.says.to_lowercase().contains(&find)
        };
        for note in all().filter(has) {
            let mut at = Some(note);
            while let Some(one) = at.filter(|n| wanted.insert(&*n.key)) {
                at = known.get(&*one.under).copied();
            }
        }
        wanted
    });
    let mut found = vec![];
    let top = under.get("").into_iter().flatten();
    let mut left: Vec<(&Keynote, usize)> = top.rev().map(|n| (*n, 0)).collect();
    while let Some((note, depth)) = left.pop() {
        if found.len() == SHOWN {
            break;
        }
        if wanted.as_ref().is_some_and(|w| !w.contains(&*note.key)) {
            continue;
        }
        let inside = under.get(&*note.key).filter(|_| !note.key.is_empty());
        let open = wanted.is_some() || draft.open.contains(&note.key);
        found.push(Line {
            key: &note.key,
            says: &note.says,
            depth,
            open: inside.map(|_| open),
        });
        if open {
            let inside = inside.into_iter().flatten();
            left.extend(inside.rev().map(|n| (*n, depth + 1)));
        }
    }
    found
}

/// Those typed into the project, which are not under anything.
fn typed(doc: &Document) -> Vec<Keynote> {
    let pairs = read_pairs(&doc.project().keynotes).into_iter();
    let pairs = pairs.map(|(key, says)| Keynote {
        key,
        says,
        under: String::new(),
    });
    pairs.collect()
}

/// Something under a click: what, where that is in plan, and how high and
/// which way it was looked at if that was from the side.
type Under = (ElementId, Point2, Option<(f64, (f64, f64))>);

/// What a keynote that points there is about.
pub fn about(
    doc: &Document,
    model: &BuildingModel,
    from: KeynoteFrom,
    under: Option<Under>,
) -> Option<KeynoteOf> {
    let (of, at, side) = under?;
    match from {
        KeynoteFrom::User => None,
        KeynoteFrom::Element => Some(KeynoteOf::Element(of)),
        KeynoteFrom::Material => {
            let material = doc.material_at(model, of, at, side)?;
            Some(KeynoteOf::Material { of, material })
        }
    }
}

pub fn nothing_there(from: KeynoteFrom) -> &'static str {
    match from {
        KeynoteFrom::Material => {
            "Click a wall, floor, ceiling or roof with a material. Edit type sets what its layers are."
        }
        _ => "Click something that the keynote can be about.",
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Source(KeynoteFrom);

impl Source {
    const ALL: [Self; 3] = [
        Self(KeynoteFrom::User),
        Self(KeynoteFrom::Element),
        Self(KeynoteFrom::Material),
    ];
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            KeynoteFrom::User => "Typed or chosen",
            KeynoteFrom::Element => "From its type",
            KeynoteFrom::Material => "From its material",
        })
    }
}

impl App {
    /// Asks what something is, if a keynote was just put on it and it has none.
    pub fn ask_for_key(&mut self, id: ElementId) {
        let draft = self.doc.draft(id);
        if draft.and_then(|d| self.doc.key_of(d)).as_deref() == Some("") {
            self.open_review(review::Page::Keynotes);
            self.review.keynotes.of = Some(id);
        }
    }

    /// The key of the one keynote that is selected.
    fn selected_key(&self) -> Option<(ElementId, String)> {
        let mut selected = self.view.selected.iter();
        let (Some(id), None) = (selected.next().copied(), selected.next()) else {
            return None;
        };
        Some((id, self.doc.key_of(self.doc.draft(id)?)?))
    }

    pub fn open_keynotes(&mut self) {
        let drawing = matches!(&self.tool, Some(Tool::Draft(t, _)) if t.kind == DraftKind::Keynote);
        let selected = self.selected_key().filter(|_| !drawing);
        let of = selected.as_ref().map(|(id, _)| *id);
        let chosen = selected.map(|(_, key)| key).filter(|key| !key.is_empty());
        // So that the one there is can be seen.
        let mut open = BTreeSet::new();
        let table = self.doc.keynote_table();
        let notes = table.map_or(&[][..], |t| &t.notes);
        let find = |key: &str| notes.iter().find(|n| n.key == key);
        let mut at = chosen.as_deref().and_then(find);
        while let Some(heading) = at.and_then(|n| find(&n.under)) {
            open.insert(heading.key.clone());
            at = Some(heading);
        }
        self.review.keynotes = Draft {
            of,
            chosen,
            open,
            ..Draft::default()
        };
    }

    fn set_table(&mut self, name: &str, table: KeynoteTable) {
        let project = ProjectInfo {
            keynote_table: table,
            ..self.doc.project()
        };
        self.notice = None;
        if project != self.doc.project() {
            self.change(name, |t| t.set_project(project));
        }
        self.review.keynotes.problem = self.notice.clone();
    }

    /// Reads the file again, or another one.
    fn read_keynotes(&mut self, name: &str, file: String) {
        let path = self.files.path().map(std::path::Path::to_path_buf);
        match paramaxis_exchange::read_keynote_file(&file, path.as_deref()) {
            Ok(notes) => {
                let count = notes.len();
                let table = KeynoteTable {
                    file,
                    notes: notes.into(),
                    ..self.doc.project().keynote_table
                };
                self.set_table(name, table);
                if self.notice.is_none() {
                    self.notice = Some(format!("{count} keynotes read."));
                }
            }
            Err(problem) => {
                self.review.keynotes.problem = Some(format!("Not read: {problem}."));
            }
        }
    }

    pub fn update_keynotes(&mut self, message: Message) -> Task<AppMessage> {
        let draft = &mut self.review.keynotes;
        draft.problem = None;
        match message {
            Message::Help => {}
            Message::Cancel => self.review.page = None,
            Message::Find(find) => draft.find = find,
            Message::Open(key) => {
                if !draft.open.remove(&key) {
                    draft.open.insert(key);
                }
            }
            Message::Choose(key) => draft.chosen = Some(key),
            Message::Use => {
                let Some(key) = draft.chosen.clone() else {
                    return Task::none();
                };
                let of = draft.of;
                self.review.page = None;
                if let Some(id) = of {
                    self.change("Change Keynote", |t| t.set_key(id, &key));
                    return Task::none();
                }
                if !matches!(&self.tool, Some(Tool::Draft(t, _)) if t.kind == DraftKind::Keynote) {
                    self.run(Command::Draft(DraftKind::Keynote));
                }
                if let Some(Tool::Draft(tool, _)) = &mut self.tool
                    && tool.choose_key(key)
                {
                    self.finish_typing();
                }
            }
            Message::Load => {
                let dialog = rfd::AsyncFileDialog::new()
                    .add_filter("Keynote file", &["txt"])
                    .pick_file();
                return Task::perform(dialog, |file| {
                    let path = file.map(|f| f.path().to_path_buf());
                    AppMessage::Review(review::Message::Keynotes(Message::Loaded(path)))
                });
            }
            Message::Loaded(None) => {}
            Message::Loaded(Some(path)) => {
                self.read_keynotes("Load Keynotes", path.to_string_lossy().into_owned());
            }
            Message::Reload => {
                let file = self.doc.keynote_table().map(|t| t.file.clone());
                self.read_keynotes("Reload Keynotes", file.unwrap_or_default());
            }
            Message::Remove => {
                let by_sheet = self.doc.keynote_table().is_some_and(|t| t.by_sheet);
                let table = KeynoteTable {
                    by_sheet,
                    ..KeynoteTable::default()
                };
                self.set_table("Remove Keynote File", table);
            }
            Message::BySheet(by_sheet) => {
                let table = KeynoteTable {
                    by_sheet,
                    ..self.doc.project().keynote_table
                };
                self.set_table("Number Keynotes", table);
            }
        }
        Task::none()
    }

    /// What the selected keynote says, or those still to be drawn will.
    pub fn keynote_bar(&self) -> Option<Element<'_, AppMessage>> {
        let mut from = None;
        let key = match &self.tool {
            Some(Tool::Draft(tool, _)) if tool.kind == DraftKind::Keynote => {
                from = Some(tool.from);
                tool.key.clone()
            }
            None => Some(self.selected_key()?.1),
            _ => return None,
        };
        let says = match (from, key) {
            (Some(KeynoteFrom::Element), _) => "Click something, then where to write it".into(),
            (Some(KeynoteFrom::Material), _) => {
                "Click a layer or a face, then where to write it".into()
            }
            (_, Some(key)) if key.is_empty() => "It has no key yet".into(),
            (_, Some(key)) => {
                let said = self.doc.explain_keys(&[key.clone()].into());
                format!("{key}: {}", said[0].1)
            }
            (_, None) => "Its key is typed after the second click".into(),
        };
        let chosen = from.is_none_or(|from| from == KeynoteFrom::User);
        let open = AppMessage::Run(Command::Review(review::Page::Keynotes));
        let says = text(says).size(TEXT_SIZE).wrapping(text::Wrapping::None);
        Some(
            row![]
                .push(from.map(|from| {
                    pick_list(Source::ALL, Some(Source(from)), |f| {
                        AppMessage::KeynoteFrom(f.0)
                    })
                    .text_size(TEXT_SIZE)
                    .padding([3, 8])
                }))
                .push(chosen.then(|| action("Choose…", Some(open))))
                .push(says)
                .spacing(12)
                .align_y(Center)
                .into(),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Numbering(bool);

impl std::fmt::Display for Numbering {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            false => "Their keys",
            true => "Numbers, from 1 on each sheet",
        })
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let table = doc.keynote_table();
    let notes = table.map_or(&[][..], |t| &t.notes);
    let file = table.map_or("", |t| &t.file);
    let by_sheet = table.is_some_and(|t| t.by_sheet);
    let typed = typed(doc);
    let found = lines(&typed, notes, draft);
    let (is_empty, is_full) = (found.is_empty(), found.len() == SHOWN);
    let rows = found.into_iter().map(|line| {
        let is_chosen = draft.chosen.as_deref() == Some(line.key);
        // Further in, with what they say still lined up.
        let indent = 16.0 * line.depth as f32;
        let sign: Element<'a, Message> = match line.open {
            Some(open) => button(text(if open { "▾" } else { "▸" }).size(TEXT_SIZE))
                .padding([3, 4])
                .width(20)
                .style(button::text)
                .on_press(Message::Open(line.key.into()))
                .into(),
            None => space().width(20).into(),
        };
        let words = row![
            text(line.key.to_string())
                .size(TEXT_SIZE)
                .width((130.0 - indent).max(60.0)),
            text(line.says.to_string()).size(TEXT_SIZE).width(Fill),
        ]
        .spacing(8);
        let choose = button(words)
            .padding([3, 6])
            .width(Fill)
            .style(move |theme: &Theme, status| match is_chosen {
                true => button::primary(theme, status),
                false => button::text(theme, status),
            })
            .on_press(Message::Choose(line.key.into()));
        row![space().width(indent), sign, choose]
            .align_y(Center)
            .into()
    });
    let list = scrollable(column(rows).width(Fill)).height(Fill);
    let says = match (is_empty, notes.is_empty() && typed.is_empty()) {
        (_, true) => Some(
            "There are none yet. Load a keynote file, or type some under Keynotes in the properties of a sheet.",
        ),
        (true, _) => Some("None of them match."),
        _ if is_full => Some("There are more. Type part of one to find it."),
        _ => None,
    };
    let faint = |says: String| text(says).size(TEXT_SIZE).style(text::secondary);
    let shown = match file {
        "" => "No file".to_string(),
        file => file.to_string(),
    };
    let has_file = !file.is_empty();
    // What else changes with it.
    let about = match draft.of.and_then(|id| doc.draft(id)) {
        Some(paramaxis_core::Draft::Keynote { about, .. }) => *about,
        _ => None,
    };
    let about = about.map(|about| {
        let name = match about {
            KeynoteOf::Element(id) => doc.type_of(id).and_then(|kind| doc.name(kind)),
            KeynoteOf::Material { material, .. } | KeynoteOf::Description { material, .. } => {
                doc.name(material)
            }
        };
        let name = name.unwrap_or_default();
        let says =
            format!("What you choose is kept with {name}, so every keynote about that changes.");
        text(says).size(TEXT_SIZE).style(text::secondary)
    });
    column![title(
        "Keynotes",
        Some(Message::Cancel),
        Some(Message::Help)
    )]
    .push(about)
    .push(
        text_input("Find", &draft.find)
            .on_input(Message::Find)
            .size(TEXT_SIZE)
            .id("Find keynote"),
    )
    .push(list)
    .push(says.map(|s| faint(s.into())))
    .push(
        row![
            action("Load file…", Some(Message::Load)),
            action("Reload", has_file.then_some(Message::Reload)),
            action("Remove", has_file.then_some(Message::Remove)),
            faint(shown),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .push(
        row![
            text("Drawings on sheets show").size(TEXT_SIZE),
            pick_list(
                [false, true].map(Numbering),
                Some(Numbering(by_sheet)),
                |n| Message::BySheet(n.0)
            )
            .text_size(TEXT_SIZE)
            .padding([3, 8]),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(
        row![
            space().width(Fill),
            cancel("Close", Message::Cancel),
            main("Use", draft.chosen.is_some().then_some(Message::Use)),
        ]
        .spacing(8),
    )
    .spacing(10)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_open_and_finding_opens_them() {
        let table = paramaxis_core::read_keynotes(
            "F\tMasonry\nF10\tFacing brick\tF\nF30\tTies\tF\nP\tTrims\nP20\tSkirting\tP",
        )
        .unwrap();
        let keys = |draft: &Draft| -> Vec<(String, usize)> {
            let found = lines(&[], &table, draft).into_iter();
            found.map(|l| (l.key.to_string(), l.depth)).collect()
        };
        let of = |all: &[(&str, usize)]| -> Vec<(String, usize)> {
            all.iter().map(|(k, d)| (k.to_string(), *d)).collect()
        };
        let mut draft = Draft::default();
        assert_eq!(keys(&draft), of(&[("F", 0), ("P", 0)]));
        draft.open.insert("F".into());
        let opened = [("F", 0), ("F10", 1), ("F30", 1), ("P", 0)];
        assert_eq!(keys(&draft), of(&opened));
        draft.find = "skirt".into();
        assert_eq!(keys(&draft), of(&[("P", 0), ("P20", 1)]));
        draft.find = "nothing like it".into();
        assert!(keys(&draft).is_empty());
    }
}
