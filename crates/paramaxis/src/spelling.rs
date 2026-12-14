//! The palette that checks the spelling of text notes.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::sync::OnceLock;

use iced::widget::{button, checkbox, column, pick_list, row, scrollable, text, text_input};
use iced::{Center, Element, Fill, Theme};
use paramaxis_core::{Category, Document, ElementId};
use spellbook::Dictionary;

use crate::app::App;
use crate::dock::Panel;
use crate::find::{Found, LISTED, Scope, around, panel_of};

const TEXT_SIZE: f32 = 12.0;
/// No more than this many words are offered for one.
const OFFERED: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    British,
    American,
}

impl Language {
    const ALL: [Self; 2] = [Self::British, Self::American];

    fn dictionary(self) -> &'static Dictionary {
        static BRITISH: OnceLock<Dictionary> = OnceLock::new();
        static AMERICAN: OnceLock<Dictionary> = OnceLock::new();
        let (kept, rules, words) = match self {
            Self::British => (
                &BRITISH,
                include_str!("../words/british.aff"),
                include_str!("../words/british.dic"),
            ),
            Self::American => (
                &AMERICAN,
                include_str!("../words/american.aff"),
                include_str!("../words/american.dic"),
            ),
        };
        kept.get_or_init(|| {
            let mut made = Dictionary::new(rules, words).expect("the dictionary is part of us");
            let building = include_str!("../words/building.txt").lines();
            let building = building.filter(|line| !line.starts_with('#'));
            for word in building.flat_map(str::split_whitespace) {
                // Those that it has already are no matter.
                let _ = made.add(word);
                let _ = made.add(&format!("{word}s"));
            }
            made
        })
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::British => "British English",
            Self::American => "American English",
        })
    }
}

/// How spelling is checked, for whoever is at this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    pub language: Language,
    /// Whether words all in capitals, and those with numbers in them, are passed.
    pub skip_capitals: bool,
    pub skip_numbers: bool,
    pub find_repeated: bool,
    /// Words that are right whatever the dictionary says, in small letters.
    pub words: BTreeSet<String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            language: Language::default(),
            skip_capitals: true,
            skip_numbers: true,
            find_repeated: true,
            words: BTreeSet::new(),
        }
    }
}

#[derive(Debug, Default)]
pub struct State {
    scope: Scope,
    /// What was selected when looking only there was chosen.
    among: BTreeSet<ElementId>,
    /// The note and the place in it that is being looked at.
    at: Option<(ElementId, usize)>,
    with: String,
    offered: Vec<String>,
    /// Words passed until the program is closed, and single places.
    ignored: HashSet<String>,
    passed: HashSet<(ElementId, usize, String)>,
    /// Whether words are right, as the same ones are asked about over and over.
    known: RefCell<HashMap<String, bool>>,
    says: Option<String>,
    shows_own: bool,
}

#[derive(Debug, Clone)]
pub enum Message {
    Scope(Scope),
    Language(Language),
    SkipCapitals(bool),
    SkipNumbers(bool),
    FindRepeated(bool),
    With(String),
    Show(ElementId, usize),
    /// To one of the words offered.
    Use(String),
    Change,
    ChangeAll,
    Ignore,
    IgnoreAll,
    Add,
    /// Shows or hides the words that have been added.
    Own,
    Forget(String),
}

/// A word that looks wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct Wrong {
    found: Found,
    /// It is only wrong for being there twice. It is found with the space before it.
    repeated: bool,
}

impl Wrong {
    fn word(&self) -> &str {
        &self.found.text[self.found.range.clone()]
    }

    fn key(&self) -> (ElementId, usize) {
        (self.found.id, self.found.range.start)
    }
}

/// Where each word of a text is, leaving out addresses and the like.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut all = vec![];
    let start_of = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
    for part in text.split_whitespace() {
        let is_address = ["@", "://", "www.", "\\", "{"].iter();
        if is_address.clone().any(|mark| part.contains(mark)) {
            continue;
        }
        let pieces = part.split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '’'));
        for piece in pieces {
            let piece = piece.trim_matches(['\'', '’']);
            if !piece.is_empty() {
                let start = start_of(piece);
                all.push(start..start + piece.len());
            }
        }
    }
    all
}

impl State {
    fn is_right(&self, word: &str, rules: &Rules) -> bool {
        let mut letters = word.chars().filter(|c| c.is_alphabetic());
        let count = letters.clone().count();
        if count < 2
            || rules.skip_numbers && word.chars().any(char::is_numeric)
            || rules.skip_capitals && letters.all(char::is_uppercase)
        {
            return true;
        }
        if let Some(right) = self.known.borrow().get(word) {
            return *right;
        }
        let small = word.to_lowercase();
        let right = self.ignored.contains(&small)
            || rules.words.contains(&small)
            || rules.language.dictionary().check(word);
        self.known.borrow_mut().insert(word.into(), right);
        right
    }

    /// Everything that looks wrong in a text.
    fn wrong_in(&self, text: &str, rules: &Rules) -> Vec<(Range<usize>, bool)> {
        let mut wrong = vec![];
        let mut last: Option<Range<usize>> = None;
        for range in words(text) {
            let word = &text[range.clone()];
            let before = last.replace(range.clone());
            let repeats = before.filter(|b| {
                let between = &text[b.end..range.start];
                rules.find_repeated
                    && between.chars().all(char::is_whitespace)
                    && !between.contains('\n')
                    && word.chars().all(char::is_alphabetic)
                    && text[b.clone()].to_lowercase() == word.to_lowercase()
            });
            if let Some(before) = repeats {
                wrong.push((before.end..range.end, true));
            } else if !self.is_right(word, rules) {
                wrong.push((range, false));
            }
        }
        wrong
    }

    fn wrong(&self, doc: &Document, view: Option<Panel>, rules: &Rules) -> Vec<Wrong> {
        let notes = doc.notes().into_iter();
        let notes = notes.filter_map(|(id, on, note)| Some((id, panel_of(on)?, note)));
        let notes = notes.filter(|(id, panel, _)| match self.scope {
            Scope::Selection => self.among.contains(id),
            Scope::View => Some(*panel) == view,
            Scope::Project => true,
        });
        let all = notes.flat_map(|(id, panel, note)| {
            let wrong = self.wrong_in(&note.text, rules).into_iter();
            wrong.map(move |(range, repeated)| Wrong {
                found: Found {
                    id,
                    range,
                    text: note.text.clone(),
                    panel,
                },
                repeated,
            })
        });
        let passed = |w: &Wrong| {
            let (id, start) = w.key();
            !self.passed.is_empty() && self.passed.contains(&(id, start, w.word().into()))
        };
        all.filter(|w| !passed(w)).collect()
    }

    /// What to call them when there are so many.
    fn counted(count: usize) -> String {
        match count {
            1 => "1 word to look at.".into(),
            n if n > LISTED => format!("{n} words to look at. The first {LISTED} are listed."),
            n => format!("{n} words to look at."),
        }
    }
}

impl App {
    /// Opens the palette at the first word that looks wrong.
    pub fn open_spelling(&mut self) {
        self.dock.open(Panel::Spelling);
        let selected = self.view.selected.as_ref().clone();
        let mut notes = selected.iter();
        let any = notes.any(|id| self.doc.category(*id) == Ok(Category::TextNotes));
        let state = &mut self.spelling;
        state.scope = if any {
            Scope::Selection
        } else {
            Scope::Project
        };
        state.among = selected;
        self.show_wrong(0);
    }

    pub fn misspelt(&self) -> Vec<Wrong> {
        let rules = &self.preferences.spelling;
        self.spelling.wrong(&self.doc, self.active_view(), rules)
    }

    /// Goes to one of the words that look wrong, or the first if it was the last.
    fn show_wrong(&mut self, which: usize) {
        let all = self.misspelt();
        let one = all.get(which).or(all.first()).cloned();
        let language = self.preferences.spelling.language;
        let state = &mut self.spelling;
        (state.at, state.offered) = (one.as_ref().map(Wrong::key), vec![]);
        state.with = String::new();
        let Some(one) = one else { return };
        if !one.repeated {
            language
                .dictionary()
                .suggest(one.word(), &mut state.offered);
            state.offered.truncate(OFFERED);
            state.with = state.offered.first().cloned().unwrap_or_default();
        }
        self.go_to(&one.found);
    }

    pub fn update_spelling(&mut self, message: Message) {
        use Message as M;
        let changes = matches!(
            message,
            M::Show(..) | M::Use(_) | M::Change | M::ChangeAll | M::Ignore | M::IgnoreAll | M::Add
        );
        if changes && self.is_sketching() {
            self.spelling.says = Some("Finish or cancel the sketch first.".into());
            return;
        }
        let all = self.misspelt();
        let state = &mut self.spelling;
        state.says = None;
        let i = all.iter().position(|w| Some(w.key()) == state.at);
        let rules = &mut self.preferences.spelling;
        let mut is_new_rule = true;
        match message {
            M::Language(language) => rules.language = language,
            M::SkipCapitals(on) => rules.skip_capitals = on,
            M::SkipNumbers(on) => rules.skip_numbers = on,
            M::FindRepeated(on) => rules.find_repeated = on,
            M::Forget(ref word) => drop(rules.words.remove(word)),
            _ => is_new_rule = false,
        }
        if is_new_rule {
            state.known.borrow_mut().clear();
            self.preferences.save();
            return self.show_wrong(i.unwrap_or(0));
        }
        match message {
            M::Scope(scope) => {
                state.scope = scope;
                state.among = self.view.selected.as_ref().clone();
                return self.show_wrong(0);
            }
            M::With(with) => {
                state.with = with;
                return;
            }
            M::Own => {
                state.shows_own = !state.shows_own;
                return;
            }
            M::Show(id, start) => {
                let which = all.iter().position(|w| w.key() == (id, start));
                return self.show_wrong(which.unwrap_or(0));
            }
            _ => {}
        }
        // It may have been changed or deleted since it was shown.
        let Some(i) = i else {
            return self.show_wrong(0);
        };
        let one = all[i].clone();
        let small = one.word().to_lowercase();
        let is_same = |w: &Wrong| w.word() == one.word();
        // How many of those before it are dealt with too.
        let mut sooner = 0;
        match message {
            M::Ignore => {
                let (id, start) = one.key();
                state.passed.insert((id, start, one.word().into()));
            }
            M::IgnoreAll | M::Add => {
                sooner = all[..i]
                    .iter()
                    .filter(|w| w.word().to_lowercase() == small)
                    .count();
                state.known.borrow_mut().clear();
                if matches!(message, M::Add) {
                    self.preferences.spelling.words.insert(small);
                    self.preferences.save();
                } else {
                    state.ignored.insert(small);
                }
            }
            M::Use(_) | M::Change | M::ChangeAll => {
                let to = match message {
                    M::Use(ref to) => to.clone(),
                    _ if one.repeated => String::new(),
                    M::ChangeAll => {
                        sooner = all[..i].iter().filter(|w| is_same(w)).count();
                        state.with.trim().to_string()
                    }
                    _ => state.with.trim().to_string(),
                };
                if to.is_empty() && !one.repeated {
                    state.says = Some("Type what it should say, or ignore it.".into());
                    return;
                }
                let found: Vec<_> = match matches!(message, M::ChangeAll) {
                    true => all.iter().filter(|w| is_same(w)).collect(),
                    false => vec![&all[i]],
                };
                let found: Vec<_> = found.into_iter().map(|w| w.found.clone()).collect();
                if let Err(problem) = self.put_in_place(&found, &to, "Check Spelling") {
                    self.spelling.says = Some(problem);
                    return;
                }
            }
            _ => {}
        }
        self.show_wrong(i - sooner);
    }
}

pub fn view<'a>(
    doc: &Document,
    state: &'a State,
    rules: &'a Rules,
    all: &[Wrong],
) -> Element<'a, Message> {
    let faint = |words: String| text(words).size(11).style(text::secondary);
    let press = |label: &'static str, message: Option<Message>| {
        button(text(label).size(TEXT_SIZE))
            .padding([4, 8])
            .style(button::secondary)
            .on_press_maybe(message)
    };
    let check = |label: &'static str, on: bool, message: fn(bool) -> Message| {
        checkbox(on)
            .label(label)
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(message)
    };
    let one = all.iter().find(|w| Some(w.key()) == state.at);
    let says = match &state.says {
        Some(says) => says.clone(),
        None if state.scope == Scope::Selection && state.among.is_empty() => {
            "Nothing was selected. Select notes, then choose this again.".into()
        }
        None if all.is_empty() => "Nothing looks wrong. Only text notes are checked.".into(),
        None => State::counted(all.len()),
    };
    let current = one.map(|one| {
        let is_spelling = !one.repeated;
        let only = |message: Message| is_spelling.then_some(message);
        let title = match one.repeated {
            true => format!("“{}” is there twice", one.word().trim()),
            false => format!("“{}”", one.word()),
        };
        let offered = state.offered.iter().map(|word| {
            button(text(word).size(TEXT_SIZE))
                .padding([3, 8])
                .style(button::text)
                .on_press(Message::Use(word.clone()))
                .into()
        });
        let field = is_spelling.then(|| {
            text_input("Change to", &state.with)
                .id("Change To")
                .size(TEXT_SIZE)
                .padding([4, 8])
                .on_input(Message::With)
                .on_submit(Message::Change)
        });
        let change = if is_spelling { "Change" } else { "Delete one" };
        column![text(title).size(14)]
            .push(row(offered).spacing(2).wrap())
            .push(field)
            .push(
                row![
                    press(change, Some(Message::Change)),
                    press("Change all", only(Message::ChangeAll)),
                    press("Ignore", Some(Message::Ignore)),
                    press("Ignore all", only(Message::IgnoreAll)),
                    press("Add to my words", only(Message::Add)),
                ]
                .spacing(6)
                .wrap(),
            )
            .spacing(6)
    });
    let rows = all.iter().take(LISTED).map(|w| {
        let here = Some(w.key()) == state.at;
        let [before, what, after] = around(&w.found.text, &w.found.range);
        let part = |words: String| text(words).size(TEXT_SIZE).wrapping(text::Wrapping::None);
        button(column![
            row![part(before), part(what).style(text::danger), part(after)],
            faint(w.found.panel.title(doc)),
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
        .on_press(Message::Show(w.found.id, w.found.range.start))
        .into()
    });
    let own = (!rules.words.is_empty()).then(|| {
        let label = format!("My words ({})", rules.words.len());
        let words = state.shows_own.then(|| {
            let words = rules.words.iter().map(|word| {
                button(text(format!("{word}  ×")).size(TEXT_SIZE))
                    .padding([2, 8])
                    .style(button::secondary)
                    .on_press(Message::Forget(word.clone()))
                    .into()
            });
            row(words).spacing(4).wrap()
        });
        column![
            button(text(label).size(TEXT_SIZE))
                .padding([2, 0])
                .style(button::text)
                .on_press(Message::Own)
        ]
        .push(words)
    });
    column![
        row![
            text("In").size(TEXT_SIZE),
            pick_list(Scope::ALL, Some(state.scope), Message::Scope)
                .text_size(TEXT_SIZE)
                .padding([4, 8])
                .width(Fill),
            pick_list(Language::ALL, Some(rules.language), Message::Language)
                .text_size(TEXT_SIZE)
                .padding([4, 8])
                .width(Fill),
        ]
        .spacing(6)
        .align_y(Center),
        faint(says),
    ]
    .push(current)
    .push(scrollable(column(rows).width(Fill)).height(Fill))
    .push(
        row![
            check("Skip CAPITALS", rules.skip_capitals, Message::SkipCapitals),
            check(
                "Skip words with numbers",
                rules.skip_numbers,
                Message::SkipNumbers
            ),
            check(
                "Find words there twice",
                rules.find_repeated,
                Message::FindRepeated
            ),
        ]
        .spacing(10)
        .wrap(),
    )
    .push(own)
    .spacing(8)
    .padding(8)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(text: &str, rules: &Rules) -> Vec<String> {
        let wrong = State::default().wrong_in(text, rules).into_iter();
        wrong.map(|(range, _)| text[range].to_string()).collect()
    }

    #[test]
    fn words_that_are_wrong_are_found() {
        let usual = Rules::default();
        let right = "Softwood battens at 400mm centres, DPC lapped 150 mm under the sill. \
                     Don’t fix plasterboard to the soffit until it's dry; see www.exampel.org \
                     and mail offfice@exampel.org.\nU-value 0.18 W/m²K, café, pre-cast lintols.";
        assert_eq!(wrong(right, &usual), [""; 0]);
        let text = "Plasterbord and insualtion to the the rafters. FIREE door, 30min2x colour";
        assert_eq!(wrong(text, &usual), ["Plasterbord", "insualtion", " the"]);
        let strict = Rules {
            skip_capitals: false,
            find_repeated: false,
            language: Language::American,
            words: ["insualtion".to_string()].into(),
            ..usual
        };
        assert_eq!(wrong(text, &strict), ["Plasterbord", "FIREE", "colour"]);
        // Not from one line to the next.
        assert_eq!(wrong("Oak door\nDoor frame", &Rules::default()), [""; 0]);
    }
}
