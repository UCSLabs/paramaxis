//! The palette that finds words in text notes, and changes them to others.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{Document, ElementId, Note, NoteOn, Point2, Side};

use crate::app::{App, Command};
use crate::dock::Panel;
use crate::elevation::Source;

const TEXT_SIZE: f32 = 12.0;
/// No more than this many are listed, though all are counted and changed.
pub const LISTED: usize = 500;
/// How many searches are kept to choose from again.
const KEPT: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scope {
    Selection,
    View,
    #[default]
    Project,
}

impl Scope {
    pub const ALL: [Self; 3] = [Self::Selection, Self::View, Self::Project];
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Selection => "What was selected",
            Self::View => "This view",
            Self::Project => "The whole project",
        })
    }
}

/// What is being looked for.
#[derive(Debug, Clone, Default)]
pub struct State {
    what: String,
    with: String,
    scope: Scope,
    /// What was selected when looking only there was chosen, as each one found
    /// is selected in turn.
    among: BTreeSet<ElementId>,
    case: bool,
    whole: bool,
    /// The note and the place in it that was last shown.
    at: Option<(ElementId, usize)>,
    recent: Vec<String>,
    says: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    What(String),
    With(String),
    Scope(Scope),
    Case(bool),
    Whole(bool),
    Next,
    Show(ElementId, usize),
    Replace,
    ReplaceAll,
}

/// Words that were found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: ElementId,
    /// Where in the text, in bytes.
    pub range: Range<usize>,
    pub text: String,
    pub panel: Panel,
}

/// Everywhere in a text that has some words, none overlapping.
fn matches(text: &str, what: &str, case: bool, whole: bool) -> Vec<Range<usize>> {
    let same = |a: char, b: char| a == b || (!case && a.to_lowercase().eq(b.to_lowercase()));
    let in_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut found = vec![];
    let mut from = 0;
    while let Some(first) = text[from..].chars().next().filter(|_| !what.is_empty()) {
        let mut rest = text[from..].chars();
        let fits = what
            .chars()
            .all(|w| rest.next().is_some_and(|c| same(c, w)));
        let to = text.len() - rest.as_str().len();
        let apart =
            || !in_word(text[..from].chars().next_back()) && !in_word(text[to..].chars().next());
        if fits && (!whole || apart()) {
            found.push(from..to);
            from = to;
        } else {
            from += first.len_utf8();
        }
    }
    found
}

pub fn panel_of(on: NoteOn) -> Option<Panel> {
    match on {
        NoteOn::Plan(view) => Some(Panel::Plan(view)),
        NoteOn::Side(Side::Sheet(sheet)) => Some(Panel::Sheet(sheet)),
        NoteOn::Side(side) => Source::of(side).map(Panel::Elevation),
    }
}

impl State {
    /// All there is to find now, in the order it is gone through.
    fn found(&self, doc: &Document, view: Option<Panel>) -> Vec<Found> {
        if self.what.is_empty() {
            return vec![];
        }
        let notes = doc.notes().into_iter();
        let notes = notes.filter_map(|(id, on, note)| Some((id, panel_of(on)?, note)));
        let notes = notes.filter(|(id, panel, _)| match self.scope {
            Scope::Selection => self.among.contains(id),
            Scope::View => Some(*panel) == view,
            Scope::Project => true,
        });
        let found = notes.flat_map(|(id, panel, note)| {
            let places = matches(&note.text, &self.what, self.case, self.whole);
            places.into_iter().map(move |range| Found {
                id,
                range,
                text: note.text.clone(),
                panel,
            })
        });
        found.collect()
    }

    fn is_at(&self, found: &Found) -> bool {
        self.at == Some((found.id, found.range.start))
    }

    /// Keeps what was looked for, to choose it again.
    fn remember(&mut self) {
        let what = self.what.clone();
        self.recent.retain(|r| *r != what);
        self.recent.insert(0, what);
        self.recent.truncate(KEPT);
    }
}

impl App {
    /// Opens the palette, or brings it in front.
    pub fn open_find(&mut self) {
        self.dock.open(Panel::Find);
        self.find.says = None;
    }

    pub fn found(&self) -> Vec<Found> {
        self.find.found(&self.doc, self.active_view())
    }

    pub fn update_find(&mut self, message: Message) {
        let is_typing = matches!(message, Message::What(_) | Message::With(_));
        if self.is_sketching() && !is_typing {
            self.find.says = Some("Finish or cancel the sketch first.".into());
            return;
        }
        let state = &mut self.find;
        state.says = None;
        match message {
            Message::What(what) => (state.what, state.at) = (what, None),
            Message::With(with) => state.with = with,
            Message::Case(on) => state.case = on,
            Message::Whole(on) => state.whole = on,
            Message::Scope(scope) => {
                (state.scope, state.at) = (scope, None);
                state.among = self.view.selected.as_ref().clone();
            }
            Message::Next => {
                state.remember();
                let found = self.found();
                let next = found.iter().position(|f| self.find.is_at(f));
                let next = next.map_or(0, |i| (i + 1) % found.len());
                self.show_found(found.get(next));
            }
            Message::Show(id, start) => {
                state.remember();
                let found = self.found();
                let one = found.iter().find(|f| (f.id, f.range.start) == (id, start));
                self.show_found(one);
            }
            Message::Replace => {
                state.remember();
                let found = self.found();
                let Some(i) = found.iter().position(|f| self.find.is_at(f)) else {
                    // The first is shown before it is changed.
                    self.show_found(found.first());
                    return;
                };
                let one = &found[i];
                let after = one.range.start + self.find.with.len();
                if !self.replace_found(std::slice::from_ref(one), "Replace") {
                    return;
                }
                // Not what has just been put there, even if it fits.
                let left = self.found();
                let later = left
                    .iter()
                    .find(|f| f.id == one.id && f.range.start >= after);
                let follows = found[i..].iter().find(|f| f.id != one.id);
                let next =
                    later.or_else(|| left.iter().find(|f| Some(f.id) == follows.map(|f| f.id)));
                match next {
                    Some(_) => self.show_found(next),
                    None => {
                        self.find.at = None;
                        self.find.says = Some("That was the last one.".into());
                    }
                }
            }
            Message::ReplaceAll => {
                state.remember();
                let found = self.found();
                if found.is_empty() {
                    self.show_found(None);
                } else if self.replace_found(&found, "Replace All") {
                    let notes: BTreeSet<_> = found.iter().map(|f| f.id).collect();
                    let count = |n: usize, what: &str| match n {
                        1 => format!("1 {what}"),
                        _ => format!("{n} {what}s"),
                    };
                    self.find.at = None;
                    self.find.says = Some(format!(
                        "Changed {} in {}.",
                        count(found.len(), "place"),
                        count(notes.len(), "note")
                    ));
                }
            }
        }
    }

    /// Puts other words where some were found. Returns whether it could.
    fn replace_found(&mut self, found: &[Found], name: &str) -> bool {
        let with = self.find.with.clone();
        let done = self.put_in_place(found, &with, name);
        self.find.says = done.as_ref().err().cloned();
        done.is_ok()
    }

    /// The same for any words, or why it could not. Those found are in the order
    /// that they are in their notes.
    pub fn put_in_place(&mut self, found: &[Found], with: &str, name: &str) -> Result<(), String> {
        let mut notes: Vec<(ElementId, Note)> = vec![];
        // The last first, so that those before stay where they are.
        for one in found.iter().rev() {
            if notes.last().is_none_or(|(id, _)| *id != one.id) {
                let note = self.doc.note(one.id).map_err(|e| e.to_string())?;
                notes.push((one.id, note.clone()));
            }
            if let Some((_, note)) = notes.last_mut() {
                note.replace(one.range.clone(), with);
            }
        }
        for (_, note) in &mut notes {
            note.tidy();
            if note.text.is_empty() {
                let why = "That would leave a note with nothing in it. Delete the note instead.";
                return Err(why.into());
            }
        }
        self.notice = None;
        self.change(name, |t| {
            let mut notes = notes.into_iter();
            notes.try_for_each(|(id, note)| t.set_note(id, note))
        });
        match self.notice.take() {
            Some(problem) => Err(problem),
            None => Ok(()),
        }
    }

    /// Opens the view of a note that was found, with the note in the middle.
    fn show_found(&mut self, found: Option<&Found>) {
        let Some(found) = found else {
            self.find.at = None;
            self.find.says = Some("Nothing was found.".into());
            return;
        };
        self.find.at = Some((found.id, found.range.start));
        self.go_to(found);
    }

    pub fn go_to(&mut self, found: &Found) {
        let place: Option<Point2> = self.doc.note(found.id).ok().map(|n| n.at);
        self.run(Command::Select);
        self.dock.open(found.panel);
        self.sync_views();
        self.select(Some(found.id));
        if let Some(place) = place {
            self.centre_on(found.panel, place);
        }
    }
}

/// The line of a text that something is in, shortened either side of it.
pub fn around(text: &str, range: &Range<usize>) -> [String; 3] {
    const MOST: usize = 24;
    let before = text[..range.start].rsplit('\n').next().unwrap_or_default();
    let after = text[range.end..].split('\n').next().unwrap_or_default();
    let skip = before.chars().count().saturating_sub(MOST);
    let mut start: String = before.chars().skip(skip).collect();
    if skip > 0 {
        start.insert(0, '…');
    }
    let mut end: String = after.chars().take(MOST).collect();
    if after.chars().count() > MOST {
        end.push('…');
    }
    [start, text[range.clone()].replace('\n', " "), end]
}

pub fn view<'a>(doc: &Document, state: &'a State, found: &[Found]) -> Element<'a, Message> {
    let any = !found.is_empty();
    let faint = |words: String| text(words).size(11).style(text::secondary);
    let press = |label: &'static str, on: bool, message: Message| {
        button(text(label).size(TEXT_SIZE))
            .padding([4, 8])
            .style(button::secondary)
            .on_press_maybe(on.then_some(message))
    };
    let field = |hint: &'static str, id: &'static str, value: &str| {
        text_input(hint, value)
            .id(id)
            .size(TEXT_SIZE)
            .padding([4, 8])
    };
    let recent = (!state.recent.is_empty()).then(|| {
        pick_list(state.recent.clone(), None::<String>, Message::What)
            .placeholder("Recent")
            .text_size(TEXT_SIZE)
            .padding([4, 6])
            .width(80)
    });
    let check = |label: &'static str, on: bool, message: fn(bool) -> Message| {
        checkbox(on)
            .label(label)
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(message)
    };
    let says = match &state.says {
        Some(says) => says.clone(),
        None if state.what.is_empty() => "Looks in text notes.".into(),
        None if state.scope == Scope::Selection && state.among.is_empty() => {
            "Nothing was selected. Select notes, then choose this again.".into()
        }
        None => match found.len() {
            0 => "Nothing found.".into(),
            n if n > LISTED => format!("{n} found. The first {LISTED} are listed."),
            n => format!("{n} found."),
        },
    };
    let rows = found.iter().take(LISTED).map(|f| {
        let here = state.is_at(f);
        let [before, what, after] = around(&f.text, &f.range);
        button(column![
            row![
                text(before).size(TEXT_SIZE).wrapping(text::Wrapping::None),
                text(what)
                    .size(TEXT_SIZE)
                    .wrapping(text::Wrapping::None)
                    .style(text::primary),
                text(after).size(TEXT_SIZE).wrapping(text::Wrapping::None),
            ],
            faint(f.panel.title(doc)),
        ])
        .padding([3, 8])
        .width(Fill)
        .clip(true)
        .style(move |theme: &Theme, status| {
            let palette = theme.extended_palette();
            let lit = here || status == button::Status::Hovered;
            button::Style {
                background: lit.then(|| palette.background.weak.color.into()),
                text_color: palette.background.base.text,
                ..Default::default()
            }
        })
        .on_press(Message::Show(f.id, f.range.start))
        .into()
    });
    column![
        row![
            field("Find", "Find What", &state.what)
                .on_input(Message::What)
                .on_submit(Message::Next)
        ]
        .push(recent)
        .spacing(6),
        field("Replace with", "Replace With", &state.with).on_input(Message::With),
        row![
            text("In").size(TEXT_SIZE),
            pick_list(Scope::ALL, Some(state.scope), Message::Scope)
                .text_size(TEXT_SIZE)
                .padding([4, 8])
                .width(Fill),
        ]
        .spacing(6)
        .align_y(Center),
        row![
            check("Match case", state.case, Message::Case),
            check("Whole words", state.whole, Message::Whole),
        ]
        .spacing(12),
        row![
            press("Find next", any, Message::Next),
            press("Replace", any, Message::Replace),
            press("Replace all", any, Message::ReplaceAll),
        ]
        .spacing(6),
        faint(says),
        scrollable(column(rows).width(Fill)).height(Fill),
    ]
    .spacing(8)
    .padding(8)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_found_as_asked() {
        let found = |text: &str, what: &str, case, whole| {
            let places = matches(text, what, case, whole).into_iter();
            places.map(|r| text[r].to_string()).collect::<Vec<_>>()
        };
        let text = "Door, door-set and outdoor DOORS";
        assert_eq!(found(text, "door", false, false).len(), 4);
        assert_eq!(found(text, "door", true, false), ["door", "door"]);
        assert_eq!(found(text, "door", false, true), ["Door", "door"]);
        assert_eq!(found(text, "", false, false), [""; 0]);
        assert_eq!(found("aaaa", "aa", true, false).len(), 2);
        // Letters that take more than one byte, or change length with case.
        assert_eq!(found("Café CAFÉ İx", "café", false, true), ["Café", "CAFÉ"]);
        assert_eq!(found("İx", "x", false, false), ["x"]);
    }

    #[test]
    fn results_show_the_words_round_them() {
        let text = "First line\nSeal all round the frame with mastic before boarding over";
        let place = matches(text, "mastic", false, false).remove(0);
        let [before, what, after] = around(text, &place);
        assert_eq!(
            (what.as_str(), after.as_str()),
            ("mastic", " before boarding over")
        );
        assert!(before.starts_with('…') && before.ends_with("with "));
    }
}
