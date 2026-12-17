//! Keyboard shortcuts: the letters typed for commands, which can be changed.
//!
//! Each command is known by the keys it usually has, such as `WA` for Wall,
//! so that what is chosen still means the same after commands are added.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use iced::widget::{
    button, column, container, pick_list, row, scrollable, space, text, text_input,
};
use iced::{Center, Element, Fill, Task};

use crate::app::{App, Command, Message as AppMessage, SHORTCUTS, Tab};
use crate::dialog::{self, action};
use crate::review;

const TEXT_SIZE: f32 = 12.0;

/// The longest a shortcut can be.
const LONGEST: usize = 4;

/// The keys chosen for commands, keyed by their usual keys. A command not
/// here has its usual keys; one here with none has no shortcut.
pub type Chosen = BTreeMap<String, Vec<String>>;

thread_local! {
    /// What is chosen now, so that menus and buttons can say it.
    static CHOSEN: RefCell<Chosen> = RefCell::default();
}

/// Uses `chosen` from now on.
pub fn choose(chosen: &Chosen) {
    CHOSEN.with(|c| *c.borrow_mut() = chosen.clone());
}

/// The keys of the command usually given `usual`, in `chosen`.
fn keys_in(chosen: &Chosen, usual: &str) -> Vec<String> {
    chosen
        .get(usual)
        .cloned()
        .unwrap_or_else(|| vec![usual.into()])
}

/// Every shortcut there is now, with the command it starts.
pub fn current() -> Vec<(String, Command)> {
    CHOSEN.with(|c| all(&c.borrow()))
}

fn all(chosen: &Chosen) -> Vec<(String, Command)> {
    let each = SHORTCUTS.iter().flat_map(|(usual, command, _)| {
        keys_in(chosen, usual)
            .into_iter()
            .map(|keys| (keys, *command))
    });
    each.collect()
}

/// What a command's keys are, as menus and buttons say them.
pub fn keys_of(command: Command) -> String {
    CHOSEN.with(|c| {
        let chosen = c.borrow();
        let found = SHORTCUTS.iter().find(|(_, c, _)| *c == command);
        found.map_or_else(String::new, |(usual, _, _)| {
            keys_in(&chosen, usual).join(", ")
        })
    })
}

/// Leaves out what is as usual, so only changes are kept.
fn changes(assigned: &Chosen) -> Chosen {
    let changed = assigned
        .iter()
        .filter(|(usual, keys)| **keys != [usual.to_string()]);
    changed.map(|(u, k)| (u.clone(), k.clone())).collect()
}

/// Whether `keys` can be a shortcut, as capitals.
fn check(keys: &str) -> Result<String, String> {
    let keys = keys.trim().to_uppercase();
    if keys.is_empty() {
        return Err("Type the keys first.".into());
    }
    if !keys.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!(
            "{keys} cannot be a shortcut: they are letters and numbers typed one after \
             another, with no other key held. Esc, Enter, Delete and keys held with Ctrl, \
             Cmd, Alt or Shift are kept for what they always do."
        ));
    }
    if keys.chars().count() > LONGEST {
        return Err(format!("A shortcut is at most {LONGEST} keys."));
    }
    Ok(keys)
}

/// What is said about a choice of keys, and which command had them before.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub search: String,
    pub filter: String,
    /// Which of [`SHORTCUTS`] is chosen.
    pub chosen: Option<usize>,
    pub keys: String,
    /// Every command's keys, by its usual ones.
    pub assigned: Chosen,
    /// Where each command is on the ribbon.
    pub paths: Vec<String>,
    pub said: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Search(String),
    Filter(String),
    Choose(usize),
    Keys(String),
    Assign,
    Remove(String),
    Usual,
    Export,
    Exported(Option<PathBuf>),
    Import,
    Imported(Option<PathBuf>),
    Cancel,
    Apply,
}

const ALL: &str = "All";
const DEFINED: &str = "Defined";
const NOT_DEFINED: &str = "Not defined";

impl Draft {
    fn filters(&self) -> Vec<String> {
        let tabs = Tab::ALL.iter().map(|t| t.name().to_string());
        let mut filters = vec![ALL.into(), DEFINED.into(), NOT_DEFINED.into()];
        filters.extend(tabs.filter(|tab| self.paths.iter().any(|p| p.starts_with(tab))));
        filters
    }

    /// Which commands are listed, in order.
    fn shown(&self) -> Vec<usize> {
        let search = self.search.trim().to_lowercase();
        let filter = self.filter.as_str();
        (0..SHORTCUTS.len())
            .filter(|i| {
                let (usual, _, name) = SHORTCUTS[*i];
                let keys = keys_in(&self.assigned, usual);
                let path = self.paths.get(*i).map_or("", |p| p.as_str());
                let found = search.is_empty()
                    || name.to_lowercase().contains(&search)
                    || keys.iter().any(|k| k.to_lowercase() == search)
                    || path.to_lowercase().contains(&search);
                let kept = match filter {
                    "" | ALL => true,
                    DEFINED => !keys.is_empty(),
                    NOT_DEFINED => keys.is_empty(),
                    tab => path.starts_with(tab),
                };
                found && kept
            })
            .collect()
    }

    /// Gives the chosen command the keys typed, taking them from any other.
    fn assign(&mut self) {
        let Some(i) = self.chosen else {
            self.said = Some("Choose a command first.".into());
            return;
        };
        let keys = match check(&self.keys) {
            Ok(keys) => keys,
            Err(problem) => {
                self.said = Some(problem);
                return;
            }
        };
        let (usual, _, name) = SHORTCUTS[i];
        // One that starts another could never be finished typing.
        let clash = all(&self.assigned).into_iter().find(|(other, _)| {
            other != &keys && (other.starts_with(&keys) || keys.starts_with(other.as_str()))
        });
        if let Some((other, command)) = clash {
            let whose = SHORTCUTS.iter().find(|(_, c, _)| *c == command);
            let whose = whose.map_or("another command", |(_, _, n)| n);
            self.said = Some(format!(
                "{keys} cannot be used: typing it and {other}, for {whose}, would be confused. \
                 Remove {other} first, or choose other keys."
            ));
            return;
        }
        let mut said = None;
        for (other_usual, _, other_name) in SHORTCUTS {
            if other_usual == usual {
                continue;
            }
            let mut theirs = keys_in(&self.assigned, other_usual);
            if theirs.contains(&keys) {
                theirs.retain(|k| *k != keys);
                self.assigned.insert(other_usual.into(), theirs);
                said = Some(format!(
                    "{keys} was for {other_name}; it is now for {name}."
                ));
            }
        }
        let mut mine = keys_in(&self.assigned, usual);
        if !mine.contains(&keys) {
            mine.push(keys.clone());
        }
        self.assigned.insert(usual.into(), mine);
        self.keys.clear();
        self.said = said;
    }

    fn remove(&mut self, keys: &str) {
        let Some(i) = self.chosen else {
            return;
        };
        let usual = SHORTCUTS[i].0;
        let mut mine = keys_in(&self.assigned, usual);
        mine.retain(|k| k != keys);
        self.assigned.insert(usual.into(), mine);
        self.said = None;
    }
}

/// The shortcuts as a file other programs and people can read.
fn to_xml(assigned: &Chosen) -> String {
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<Shortcuts>\n");
    for (usual, _, name) in SHORTCUTS {
        let keys = keys_in(assigned, usual).join("#");
        let name = name
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        xml += &format!(
            "  <ShortcutItem Id=\"{usual}\" CommandName=\"{name}\" Shortcuts=\"{keys}\" />\n"
        );
    }
    xml + "</Shortcuts>\n"
}

/// Reads shortcuts written by [`to_xml`]: commands not given keep their keys.
fn from_xml(xml: &str, mut assigned: Chosen) -> Result<(Chosen, usize), String> {
    let attribute = |item: &str, name: &str| -> Option<String> {
        let start = item.find(&format!("{name}=\""))? + name.len() + 2;
        let end = item[start..].find('"')? + start;
        Some(item[start..end].to_string())
    };
    if !xml.contains("<Shortcuts") {
        return Err("it is not a file of shortcuts".into());
    }
    let mut count = 0;
    for item in xml.split("<ShortcutItem").skip(1) {
        let item = item.split("/>").next().unwrap_or_default();
        let Some(usual) = attribute(item, "Id") else {
            continue;
        };
        if !SHORTCUTS.iter().any(|(u, _, _)| *u == usual) {
            continue;
        }
        let keys = attribute(item, "Shortcuts").unwrap_or_default();
        let keys: Result<Vec<_>, _> = keys
            .split('#')
            .filter(|k| !k.is_empty())
            .map(check)
            .collect();
        assigned.insert(usual, keys?);
        count += 1;
    }
    Ok((assigned, count))
}

pub fn view(draft: &Draft) -> Element<'_, Message> {
    let header = |label: &'static str, width| text(label).size(TEXT_SIZE).width(width);
    let mut grid = column![
        row![
            header("Command", Fill),
            header("Shortcuts", iced::Length::Fixed(110.0)),
            header("Paths", iced::Length::Fixed(190.0))
        ]
        .padding([2, 6])
    ];
    for i in draft.shown() {
        let (usual, _, name) = SHORTCUTS[i];
        let keys = keys_in(&draft.assigned, usual).join(", ");
        let path = draft.paths.get(i).cloned().unwrap_or_default();
        let chosen = draft.chosen == Some(i);
        grid = grid.push(
            button(
                row![
                    text(name).size(TEXT_SIZE).width(Fill),
                    text(keys).size(TEXT_SIZE).width(110.0),
                    text(path).size(TEXT_SIZE).width(190.0),
                ]
                .align_y(Center),
            )
            .padding([2, 6])
            .width(Fill)
            .style(crate::ribbon::flat(chosen))
            .on_press(Message::Choose(i)),
        );
    }
    let mut keys = row![].spacing(6).align_y(Center);
    if let Some(i) = draft.chosen {
        let (usual, _, name) = SHORTCUTS[i];
        keys = keys.push(text(format!("{name}:")).size(TEXT_SIZE));
        let mine = keys_in(&draft.assigned, usual);
        if mine.is_empty() {
            keys = keys.push(text("no shortcut").size(TEXT_SIZE));
        }
        for k in mine {
            keys = keys.push(action_owned(format!("Remove {k}"), Message::Remove(k)));
        }
    }
    let said = draft.said.as_deref().unwrap_or_default();
    column![
        row![
            text_input("Search", &draft.search)
                .id("shortcut search")
                .on_input(Message::Search)
                .size(TEXT_SIZE)
                .width(Fill),
            pick_list(
                draft.filters(),
                Some(if draft.filter.is_empty() {
                    ALL.into()
                } else {
                    draft.filter.clone()
                }),
                Message::Filter
            )
            .text_size(TEXT_SIZE)
            .padding([3, 7]),
        ]
        .spacing(6)
        .align_y(Center),
        container(scrollable(grid).height(Fill).width(Fill))
            .height(Fill)
            .style(container::bordered_box),
        keys,
        row![
            text("Press new keys").size(TEXT_SIZE),
            text_input("Such as WA", &draft.keys)
                .id("shortcut keys")
                .on_input(Message::Keys)
                .on_submit(Message::Assign)
                .size(TEXT_SIZE)
                .width(120),
            action("Assign", draft.chosen.map(|_| Message::Assign)),
            space().width(Fill),
            action("As usual", Some(Message::Usual)),
        ]
        .spacing(6)
        .align_y(Center),
        text(said).size(TEXT_SIZE).style(text::danger),
        row![
            action("Import…", Some(Message::Import)),
            action("Export…", Some(Message::Export)),
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("OK", Some(Message::Apply)),
        ]
        .spacing(6),
    ]
    .spacing(8)
    .into()
}

fn action_owned<'a>(label: String, message: Message) -> Element<'a, Message> {
    button(text(label).size(TEXT_SIZE))
        .padding([3, 8])
        .style(button::secondary)
        .on_press(message)
        .into()
}

impl App {
    pub fn open_shortcuts(&mut self) {
        let chosen = &self.preferences.shortcuts;
        let assigned = SHORTCUTS
            .iter()
            .map(|(usual, _, _)| (usual.to_string(), keys_in(chosen, usual)))
            .collect();
        let paths = SHORTCUTS
            .iter()
            .map(|(_, command, name)| self.path_of(*command, name))
            .collect();
        self.review.shortcuts = Draft {
            assigned,
            paths,
            ..Draft::default()
        };
    }

    /// Where a command is on the ribbon, such as "Architecture > Build".
    fn path_of(&self, command: Command, name: &str) -> String {
        let mut paths = vec![];
        for tab in Tab::ALL {
            for panel in self.panels(tab) {
                let title = panel.title;
                if panel.runs(|m| matches!(m, AppMessage::Run(c) if *c == command), name) {
                    paths.push(format!("{} > {title}", tab.name()));
                }
            }
        }
        paths.dedup();
        paths.join("; ")
    }

    pub fn update_shortcuts(&mut self, message: Message) -> Task<AppMessage> {
        let draft = &mut self.review.shortcuts;
        let wrap = |m| AppMessage::Review(review::Message::Shortcuts(m));
        match message {
            Message::Search(search) => draft.search = search,
            Message::Filter(filter) => draft.filter = filter,
            Message::Choose(i) => {
                draft.chosen = Some(i);
                draft.said = None;
            }
            Message::Keys(keys) => draft.keys = keys.to_uppercase(),
            Message::Assign => draft.assign(),
            Message::Remove(keys) => draft.remove(&keys),
            Message::Usual => {
                draft.assigned = SHORTCUTS
                    .iter()
                    .map(|(u, _, _)| (u.to_string(), vec![u.to_string()]))
                    .collect();
                draft.said = Some("Every command has its usual keys again.".into());
            }
            Message::Export => {
                let dialog = rfd::AsyncFileDialog::new()
                    .add_filter("Shortcuts", &["xml"])
                    .set_file_name("Keyboard Shortcuts.xml");
                let pick = async move { dialog.save_file().await.map(|f| f.path().to_path_buf()) };
                return Task::perform(pick, move |path| wrap(Message::Exported(path)));
            }
            Message::Import => {
                let dialog = rfd::AsyncFileDialog::new().add_filter("Shortcuts", &["xml"]);
                let pick = async move { dialog.pick_file().await.map(|f| f.path().to_path_buf()) };
                return Task::perform(pick, move |path| wrap(Message::Imported(path)));
            }
            Message::Exported(None) | Message::Imported(None) => {}
            Message::Exported(Some(path)) => {
                draft.said = Some(match std::fs::write(&path, to_xml(&draft.assigned)) {
                    Ok(()) => format!("Written to {}.", path.display()),
                    Err(problem) => format!("Not written: {problem}"),
                });
            }
            Message::Imported(Some(path)) => {
                let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
                let read = read.and_then(|xml| from_xml(&xml, draft.assigned.clone()));
                draft.said = Some(match read {
                    Ok((assigned, count)) => {
                        draft.assigned = assigned;
                        format!("Read the keys of {count} commands. OK keeps them.")
                    }
                    Err(problem) => format!("Not read: {problem}"),
                });
            }
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                let chosen = changes(&draft.assigned);
                choose(&chosen);
                self.preferences.shortcuts = chosen;
                self.preferences.save();
                self.review.page = None;
                self.notice = Some("Keyboard shortcuts saved.".into());
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usual() -> Chosen {
        SHORTCUTS
            .iter()
            .map(|(u, _, _)| (u.to_string(), vec![u.to_string()]))
            .collect()
    }

    fn at(usual: &str) -> usize {
        SHORTCUTS.iter().position(|(u, _, _)| *u == usual).unwrap()
    }

    #[test]
    fn keys_are_given_taken_and_refused() {
        let mut draft = Draft {
            assigned: usual(),
            chosen: Some(at("WA")),
            ..Draft::default()
        };
        draft.keys = "w2".into();
        draft.assign();
        assert_eq!(draft.assigned["WA"], ["WA", "W2"]);
        assert!(draft.said.is_none());
        // Taken from another, which is said.
        draft.keys = "DR".into();
        draft.assign();
        assert!(draft.assigned["DR"].is_empty());
        assert!(draft.said.as_ref().unwrap().contains("was for Door"));
        // Ones that start another, or are not letters, are refused.
        for keys in ["W", "WALL1", "W-", "MAX"] {
            draft.keys = keys.into();
            draft.assign();
            assert!(
                draft.said.as_ref().unwrap().contains("cannot") || keys == "WALL1",
                "{keys}"
            );
            assert_eq!(draft.assigned["WA"], ["WA", "W2", "DR"], "{keys}");
        }
        draft.remove("WA");
        assert_eq!(draft.assigned["WA"], ["W2", "DR"]);
        // Only what differs from usual is kept.
        let kept = changes(&draft.assigned);
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["DR", "WA"]);
        // Written out and read back.
        let (back, count) = from_xml(&to_xml(&draft.assigned), usual()).unwrap();
        assert_eq!((back, count), (draft.assigned.clone(), SHORTCUTS.len()));
        assert!(from_xml("<html/>", usual()).is_err());
        assert!(
            from_xml(
                "<Shortcuts><ShortcutItem Id=\"WA\" Shortcuts=\"W A\" /></Shortcuts>",
                usual()
            )
            .is_err()
        );
    }

    #[test]
    fn commands_are_found_by_name_keys_and_whether_they_have_any() {
        let mut assigned = usual();
        assigned.insert("DR".into(), vec![]);
        let mut draft = Draft {
            assigned,
            ..Draft::default()
        };
        draft.search = "wall".into();
        let names: Vec<_> = draft.shown().iter().map(|i| SHORTCUTS[*i].2).collect();
        assert!(names.contains(&"Wall"), "{names:?}");
        draft.search = "mv".into();
        assert_eq!(draft.shown(), [at("MV")]);
        draft.search.clear();
        draft.filter = NOT_DEFINED.into();
        assert_eq!(draft.shown(), [at("DR")]);
        draft.filter = DEFINED.into();
        assert_eq!(draft.shown().len(), SHORTCUTS.len() - 1);
    }
}
