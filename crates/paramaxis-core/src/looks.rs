//! Which parts of a note are bold, italic or underlined, and which of its lines
//! are in lists. Both keep their place as the words round them change.

use std::ops::{Range, RangeInclusive};

use serde::{Deserialize, Serialize};

use crate::{Error, Note, Result};

/// How far in a line of a list can be, counted from 0.
const DEEPEST: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Lettering {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub capitals: bool,
    /// Small and high up, as in m².
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raised: bool,
    /// Small and low down. Not both.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lowered: bool,
}

/// Part of a text that looks other than usual, in bytes from its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: usize,
    pub to: usize,
    #[serde(flatten)]
    pub look: Lettering,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListKind {
    Bullets,
    Numbers,
    Capitals,
    Letters,
}

impl ListKind {
    pub const ALL: [Self; 4] = [Self::Bullets, Self::Numbers, Self::Capitals, Self::Letters];

    pub fn name(self) -> &'static str {
        match self {
            Self::Bullets => "Bullets",
            Self::Numbers => "Numbers",
            Self::Capitals => "A, B, C",
            Self::Letters => "a, b, c",
        }
    }

    /// What goes before the line that is so many along, from 1.
    fn mark(self, count: usize) -> String {
        let letters = |first: u8| {
            let (mut left, mut out) = (count, vec![]);
            while left > 0 {
                left -= 1;
                out.insert(0, char::from(first + (left % 26) as u8));
                left /= 26;
            }
            out.into_iter().collect::<String>()
        };
        match self {
            Self::Bullets => "•".into(),
            Self::Numbers => format!("{count}."),
            Self::Capitals => format!("{}.", letters(b'A')),
            Self::Letters => format!("{}.", letters(b'a')),
        }
    }
}

/// A line that is in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    /// Counted from 0, by where Enter was pressed.
    pub line: usize,
    pub kind: ListKind,
    /// How many lists it is inside.
    #[serde(default, skip_serializing_if = "is_outer")]
    pub depth: u8,
    /// What it starts from, if it does not go on from the line before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
}

/// The last number that a list can start from.
const MOST_COUNT: u32 = 9999;

fn is_outer(depth: &u8) -> bool {
    *depth == 0
}

impl Note {
    /// Writes other words in place of some, which look as those did. Words put
    /// in between look like what is before them.
    pub fn replace(&mut self, range: Range<usize>, with: &str) {
        let mut looks = self.looks_of_bytes();
        let like = match range.is_empty() {
            true => range.start.checked_sub(1),
            false => Some(range.start),
        };
        // Nothing carries on from one line to the next.
        let like = like.filter(|i| self.text.as_bytes()[*i] != b'\n');
        let look = like.map_or(Lettering::default(), |i| looks[i]);
        looks.splice(range.clone(), std::iter::repeat_n(look, with.len()));

        let breaks = |text: &str| text.matches('\n').count();
        let first = breaks(&self.text[..range.start]);
        let last = first + breaks(&self.text[range.clone()]);
        let added = breaks(with);
        let own = self.lists.iter().find(|l| l.line == first).copied();
        let mut lists: Vec<_> = self.lists.clone();
        lists.retain(|l| l.line <= first || l.line > last);
        for list in lists.iter_mut().filter(|l| l.line > last) {
            list.line = list.line + added - (last - first);
        }
        let more = own.into_iter().flat_map(|own| {
            (1..=added).map(move |n| Listed {
                line: first + n,
                start: None,
                ..own
            })
        });
        lists.extend(more);
        lists.sort_by_key(|l| l.line);
        self.lists = lists;
        self.text.replace_range(range, with);
        self.keep_looks(&looks);
    }

    /// Changes the words to others, as little as that takes. Returns where in
    /// them the new ones are.
    pub fn retype(&mut self, text: &str) -> Range<usize> {
        let old = &self.text;
        let same = old.chars().zip(text.chars());
        let start: usize = same
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let same = old[start..].chars().rev().zip(text[start..].chars().rev());
        let end: usize = same
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let (was, now) = (start..old.len() - end, start..text.len() - end);
        if !was.is_empty() || !now.is_empty() {
            self.replace(was, &text[now.clone()]);
        }
        now
    }

    /// Takes away any space round the words.
    pub fn tidy(&mut self) {
        let kept = self.text.trim_end().len();
        self.replace(kept..self.text.len(), "");
        let lead = self.text.len() - self.text.trim_start().len();
        // Lines before the first words go with whatever lists they were in.
        let gone = self.text[..lead].matches('\n').count();
        let first = self.lists.iter().find(|l| l.line == gone).copied();
        self.replace(0..lead, "");
        if gone > 0 {
            self.lists.retain(|l| l.line != 0);
            self.lists
                .splice(0..0, first.map(|l| Listed { line: 0, ..l }));
        }
    }

    fn looks_of_bytes(&self) -> Vec<Lettering> {
        let mut all = vec![Lettering::default(); self.text.len()];
        for s in &self.looks {
            all[s.from..s.to].fill(s.look);
        }
        all
    }

    fn keep_looks(&mut self, all: &[Lettering]) {
        let mut kept: Vec<Stretch> = vec![];
        for (i, look) in all.iter().enumerate() {
            if *look == Lettering::default() {
                continue;
            }
            match kept.last_mut() {
                Some(last) if last.to == i && last.look == *look => last.to += 1,
                _ => kept.push(Stretch {
                    from: i,
                    to: i + 1,
                    look: *look,
                }),
            }
        }
        self.looks = kept;
    }

    /// Changes how some of the words look.
    pub fn set_look(&mut self, range: Range<usize>, edit: impl Fn(&mut Lettering)) {
        let mut all = self.looks_of_bytes();
        all[range].iter_mut().for_each(edit);
        self.keep_looks(&all);
    }

    /// What is so in all of some words. Where there are none, how they would
    /// look if typed there.
    pub fn look_of(&self, range: Range<usize>) -> Lettering {
        let all = self.looks_of_bytes();
        let range = match range.is_empty() {
            true => {
                let before = range.start.checked_sub(1);
                match before.filter(|i| self.text.as_bytes()[*i] != b'\n') {
                    Some(i) => i..i + 1,
                    None => return Lettering::default(),
                }
            }
            false => range,
        };
        let has = |what: fn(&Lettering) -> bool| all[range.clone()].iter().all(what);
        Lettering {
            bold: has(|l| l.bold),
            italic: has(|l| l.italic),
            underline: has(|l| l.underline),
            capitals: has(|l| l.capitals),
            raised: has(|l| l.raised),
            lowered: has(|l| l.lowered),
        }
    }

    /// Some of the words, divided up where they begin to look different.
    pub fn stretches(&self, range: Range<usize>) -> Vec<(Range<usize>, Lettering)> {
        let mut out = vec![];
        let mut at = range.start;
        for s in &self.looks {
            let (from, to) = (s.from.max(range.start), s.to.min(range.end));
            if from >= to {
                continue;
            }
            if from > at {
                out.push((at..from, Lettering::default()));
            }
            out.push((from..to, s.look));
            at = to;
        }
        if at < range.end {
            out.push((at..range.end, Lettering::default()));
        }
        out
    }

    pub fn list_of(&self, line: usize) -> Option<Listed> {
        self.lists.iter().find(|l| l.line == line).copied()
    }

    /// Puts lines in a list, or takes them out.
    pub fn set_list(&mut self, lines: RangeInclusive<usize>, kind: Option<ListKind>) {
        let old = std::mem::take(&mut self.lists);
        let was = |line| old.iter().find(|l| l.line == line);
        let new = kind.into_iter().flat_map(|kind| {
            lines.clone().map(move |line| Listed {
                line,
                kind,
                depth: 0,
                start: None,
            })
        });
        let new = new.map(|l| Listed {
            depth: was(l.line).map_or(0, |l| l.depth),
            start: was(l.line).and_then(|l| l.start),
            ..l
        });
        let new: Vec<_> = new.collect();
        self.lists = old;
        self.lists.retain(|l| !lines.contains(&l.line));
        self.lists.extend(new);
        self.lists.sort_by_key(|l| l.line);
    }

    /// Moves lines of lists further in, or out again.
    pub fn indent(&mut self, lines: RangeInclusive<usize>, further: bool) {
        for list in &mut self.lists {
            if lines.contains(&list.line) {
                list.depth = match further {
                    true => (list.depth + 1).min(DEEPEST),
                    false => list.depth.saturating_sub(1),
                };
            }
        }
    }

    /// Makes a line of a list start from the number after its own, or before
    /// it. Those after it go on from there.
    pub fn count(&mut self, line: usize, further: bool) {
        let number = |note: &Self| note.numbers().get(line).copied().flatten();
        let Some(now) = number(self) else {
            return;
        };
        let to = match further {
            true => (now + 1).min(MOST_COUNT as usize),
            false => now.saturating_sub(1).max(1),
        };
        let mut put = |start| {
            if let Some(list) = self.lists.iter_mut().find(|l| l.line == line) {
                list.start = start;
            }
        };
        put(None);
        if number(self) != Some(to) {
            let start = u32::try_from(to).ok();
            self.lists
                .iter_mut()
                .filter(|l| l.line == line)
                .for_each(|l| l.start = start);
        }
    }

    /// The number or bullet of each line, with how many lists it is inside.
    pub fn marks(&self) -> Vec<Option<(String, u8)>> {
        let numbers = self.numbers().into_iter().enumerate();
        numbers
            .map(|(line, count)| {
                let list = self.list_of(line)?;
                Some((list.kind.mark(count?), list.depth))
            })
            .collect()
    }

    /// How far along its list each line is, from 1.
    fn numbers(&self) -> Vec<Option<usize>> {
        // The list at each depth that the next line could go on with.
        let mut open: Vec<Option<(ListKind, usize)>> = vec![];
        let lines = self.text.split('\n').enumerate();
        lines
            .map(|(line, _)| {
                let Some(list) = self.list_of(line) else {
                    open.clear();
                    return None;
                };
                let depth = usize::from(list.depth);
                open.resize(depth + 1, None);
                let count = match open[depth] {
                    _ if list.start.is_some() => list.start.map_or(1, |n| n as usize),
                    Some((kind, count)) if kind == list.kind => count + 1,
                    _ => 1,
                };
                open[depth] = Some((list.kind, count));
                Some(count)
            })
            .collect()
    }

    pub(crate) fn check_looks(&self) -> Result<()> {
        let mut at = 0;
        for s in &self.looks {
            let fits = s.from >= at
                && s.from < s.to
                && self.text.is_char_boundary(s.from)
                && self.text.is_char_boundary(s.to)
                && !(s.look.raised && s.look.lowered);
            if !fits {
                return Err(Error::InvalidValue(
                    "the look of some text is not on any of it".into(),
                ));
            }
            at = s.to;
        }
        let count = self.text.split('\n').count();
        let mut next = 0;
        for list in &self.lists {
            if list.line < next
                || list.line >= count
                || list.depth > DEEPEST
                || list.start.is_some_and(|n| n == 0 || n > MOST_COUNT)
            {
                return Err(Error::InvalidValue(
                    "a list has a line that is not there".into(),
                ));
            }
            next = list.line + 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point2;

    fn note(text: &str) -> Note {
        Note::new(Point2::new(0.0, 0.0), text)
    }

    fn bold(note: &Note) -> Vec<&str> {
        let bold = note.looks.iter().filter(|s| s.look.bold);
        bold.map(|s| &note.text[s.from..s.to]).collect()
    }

    #[test]
    fn looks_stay_with_their_words() {
        let mut n = note("Fire door – keep shut");
        n.set_look(0..9, |l| l.bold = true);
        assert_eq!(bold(&n), ["Fire door"]);
        // Inside it, before it, after it, and over the end of it.
        n.retype("Fire exit door – keep shut");
        assert_eq!(bold(&n), ["Fire exit door"]);
        n.retype("No Fire exit door – keep shut");
        assert_eq!(bold(&n), ["Fire exit door"]);
        n.retype("No Fire exit door – keep it shut");
        assert_eq!(bold(&n), ["Fire exit door"]);
        n.retype("No Fire shut");
        assert_eq!(bold(&n), ["Fire "]);
        assert!(n.check_looks().is_ok());
        // Typing straight on is in the same look, but not on a new line.
        let mut n = note("Note");
        n.set_look(0..4, |l| l.bold = true);
        n.retype("Notes");
        assert_eq!(bold(&n), ["Notes"]);
        assert!(n.look_of(5..5).bold && !n.look_of(0..0).bold);
        n.retype("Notes\n");
        n.retype("Notes\nx");
        assert_eq!(bold(&n), ["Notes\n"]);
        n.retype("");
        assert!(n.looks.is_empty());
    }

    #[test]
    fn looks_divide_text_up() {
        let mut n = note("one two three");
        n.set_look(4..7, |l| l.italic = true);
        n.set_look(6..9, |l| l.underline = true);
        let parts = n.stretches(2..13);
        let words: Vec<_> = parts.iter().map(|(r, _)| &n.text[r.clone()]).collect();
        assert_eq!(words, ["e ", "tw", "o", " t", "hree"]);
        assert!(parts[2].1.italic && parts[2].1.underline);
        assert!(n.look_of(4..7).italic && !n.look_of(4..8).italic);
        n.set_look(0..13, |l| *l = Lettering::default());
        assert!(n.looks.is_empty());
    }

    #[test]
    fn lists_are_numbered_and_follow_their_lines() {
        let mut n = note("Notes\nfirst\nsecond\ninner\nthird\nend");
        n.set_list(1..=4, Some(ListKind::Numbers));
        n.set_list(3..=3, Some(ListKind::Letters));
        n.indent(3..=3, true);
        let marks = |n: &Note| -> Vec<String> {
            let marks = n.marks().into_iter();
            marks.map(|m| m.map_or("".into(), |m| m.0)).collect()
        };
        assert_eq!(marks(&n), ["", "1.", "2.", "a.", "3.", ""]);
        // A new line in the list is numbered too, and the rest move down.
        n.retype("Notes\nfirst\nextra\nsecond\ninner\nthird\nend");
        assert_eq!(marks(&n), ["", "1.", "2.", "3.", "a.", "4.", ""]);
        n.retype("Notes\nfirst\nthird\nend");
        assert_eq!(marks(&n), ["", "1.", "2.", ""]);
        n.set_list(1..=1, None);
        assert_eq!(marks(&n), ["", "", "1.", ""]);
        n.retype("  \nNotes\nfirst\nthird\nend");
        n.retype("  \nNotes\nfirst\nthird\nend \n");
        n.tidy();
        assert_eq!(n.text, "Notes\nfirst\nthird\nend");
        assert_eq!(marks(&n), ["", "", "1.", ""]);
        assert_eq!(ListKind::Capitals.mark(26), "Z.");
        assert_eq!(ListKind::Letters.mark(28), "ab.");
    }

    #[test]
    fn lists_start_from_other_numbers() {
        let mut n = note("one\ntwo\nthree");
        n.set_list(0..=2, Some(ListKind::Numbers));
        let marks = |n: &Note| -> Vec<String> {
            let marks = n.marks().into_iter();
            marks.map(|m| m.unwrap().0).collect()
        };
        n.count(0, false);
        assert_eq!(marks(&n), ["1.", "2.", "3."]);
        (0..4).for_each(|_| n.count(0, true));
        assert_eq!(marks(&n), ["5.", "6.", "7."]);
        n.count(1, true);
        assert_eq!(marks(&n), ["5.", "7.", "8."]);
        // Back where it would be anyway, it goes by the line before.
        n.count(1, false);
        assert_eq!(n.list_of(1).unwrap().start, None);
        // A line put in after the first goes on from it.
        n.retype("one\nmore\ntwo\nthree");
        assert_eq!(marks(&n), ["5.", "6.", "7.", "8."]);
        n.set_list(0..=0, Some(ListKind::Capitals));
        assert_eq!(marks(&n)[0], "E.");
        n.lists[0].start = Some(0);
        assert!(n.check_looks().is_err());
    }

    #[test]
    fn what_fits_nothing_is_refused() {
        let mut n = note("é one");
        let look = Lettering {
            bold: true,
            ..Lettering::default()
        };
        for (from, to) in [(0, 1), (3, 3), (0, 99)] {
            n.looks = vec![Stretch { from, to, look }];
            assert!(n.check_looks().is_err());
        }
        n.looks.clear();
        n.lists = vec![Listed {
            line: 1,
            kind: ListKind::Bullets,
            depth: 0,
            start: None,
        }];
        assert!(n.check_looks().is_err());
    }
}
