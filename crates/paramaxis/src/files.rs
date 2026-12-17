//! New, open, save, and the question about unsaved changes.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use iced::keyboard::{self, key};
use iced::widget::{column, opaque, row, space, text};
use iced::{Element, Fill, Task};
use paramaxis_core::Document;

use crate::app::App;
use crate::dialog;
use crate::exchange;
use crate::sample;

pub const EXTENSION: &str = "paramaxis";

#[derive(Debug, Clone)]
pub enum Message {
    New,
    /// The house to look round and learn with.
    Starter,
    Open,
    Save,
    SaveAs,
    Close,
    /// A file was read. `None` if the user changed their mind.
    Loaded(Result<Option<Box<Opened>>, String>),
    /// Where to save was chosen, or not.
    Chosen(Option<PathBuf>),
    Answered(Answer),
    /// The system asked for a file to be opened, such as one double-clicked.
    Given(PathBuf),
}

/// A file that was opened.
#[derive(Debug, Clone)]
pub struct Opened {
    pub path: PathBuf,
    pub doc: Document,
    /// What to know about it, if it was converted from something else.
    pub notes: exchange::Notes,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Answer {
    Save,
    Discard,
    Cancel,
}

/// What to do once the current document is safe to leave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leaving {
    New,
    Starter,
    Open,
    /// The file that the system asked for.
    Given,
    Close,
}

pub struct Files {
    path: Option<PathBuf>,
    /// What to call it before it is saved, if it came from another kind of file.
    title: Option<String>,
    /// When the file was last written, as of saving or opening it.
    written: Option<SystemTime>,
    /// State of the document when last saved or opened.
    saved: u64,
    /// Waiting on the unsaved-changes question, or on the save it led to.
    leaving: Option<Leaving>,
    /// A file the system asked to open, once the current one is safe to leave.
    given: Option<PathBuf>,
    asking: bool,
    /// A system dialog is open.
    busy: bool,
}

impl Files {
    pub fn new(doc: &Document) -> Self {
        Self {
            path: None,
            title: None,
            written: None,
            saved: doc.state(),
            leaving: None,
            given: None,
            asking: false,
            busy: false,
        }
    }

    pub fn name(&self) -> String {
        let stem = self.path.as_ref().and_then(|p| p.file_stem());
        let saved = stem.map(|s| s.to_string_lossy().into_owned());
        let name = saved.or_else(|| self.title.clone());
        name.unwrap_or("Untitled".into())
    }

    /// For something that has not been saved as itself yet.
    pub fn unsaved(doc: &Document, title: String) -> Self {
        Self {
            title: Some(title),
            saved: u64::MAX,
            ..Self::new(doc)
        }
    }

    /// For work that was not saved before the program stopped.
    pub fn recovered(title: String, path: Option<PathBuf>, written: Option<SystemTime>) -> Self {
        Self {
            path,
            title: Some(title),
            written,
            saved: u64::MAX,
            leaving: None,
            given: None,
            asking: false,
            busy: false,
        }
    }

    /// When the file was last written, as far as this knows.
    pub fn written(&self) -> Option<SystemTime> {
        self.written
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether something else has written to the file since.
    pub fn is_stale(&self) -> bool {
        let path = self.path.as_deref();
        path.and_then(written)
            .is_some_and(|w| self.written != Some(w))
    }

    /// Takes note that a document has been written somewhere.
    pub fn saved_as(&mut self, path: PathBuf, doc: &Document) {
        self.saved = doc.state();
        self.written = written(&path);
        self.path = Some(path);
    }

    pub fn is_modified(&self, doc: &Document) -> bool {
        self.saved != doc.state()
    }

    pub fn is_blocking(&self) -> bool {
        self.asking || self.busy
    }

    /// Covers the window while it must not be used.
    pub fn overlay(&self) -> Option<Element<'_, Message>> {
        if self.busy {
            return Some(opaque(space().width(Fill).height(Fill)));
        }
        self.asking.then(|| {
            let question = column![
                dialog::title(
                    format!("Save changes to {}?", self.name()),
                    Some(Message::Answered(Answer::Cancel)),
                    None
                ),
                text("Anything since the last save will be lost if you don't.").size(13),
                row![
                    dialog::cancel("Don't save", Message::Answered(Answer::Discard)),
                    space().width(Fill),
                    dialog::cancel("Cancel", Message::Answered(Answer::Cancel)),
                    dialog::main("Save", Some(Message::Answered(Answer::Save))),
                ]
                .spacing(8),
            ]
            .spacing(14);
            dialog::ask(question, 440.0)
        })
    }
}

/// File shortcuts, and the keys that answer the question.
pub fn shortcut(
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
    files: &Files,
) -> Option<Message> {
    if files.busy {
        return None;
    }
    if files.asking {
        return match key.as_ref() {
            key::Key::Named(key::Named::Escape) => Some(Message::Answered(Answer::Cancel)),
            key::Key::Named(key::Named::Enter) => Some(Message::Answered(Answer::Save)),
            _ => None,
        };
    }
    let key::Key::Character(c) = key.as_ref() else {
        return None;
    };
    if !modifiers.command() {
        return None;
    }
    match c.to_lowercase().as_str() {
        "n" => Some(Message::New),
        "o" => Some(Message::Open),
        "s" if modifiers.shift() => Some(Message::SaveAs),
        "s" => Some(Message::Save),
        _ => None,
    }
}

impl App {
    pub fn update_file(&mut self, message: Message) -> Task<Message> {
        // What is being typed counts as a change, and belongs in the file.
        self.apply_drafts();
        match message {
            Message::New => self.leave(Leaving::New),
            Message::Starter => self.leave(Leaving::Starter),
            Message::Open => self.leave(Leaving::Open),
            Message::Close => self.leave(Leaving::Close),
            Message::Given(path) => {
                let same = |a: &Path| a.canonicalize().ok() == path.canonicalize().ok();
                if self.files.path.as_deref().is_some_and(same) {
                    return Task::none();
                }
                self.files.given = Some(path);
                self.leave(Leaving::Given)
            }
            Message::Save => match self.files.path.clone() {
                Some(_) if self.files.is_stale() => {
                    // An assistant, or another window, has been at work on it.
                    self.files.leaving = None;
                    self.notice = Some(
                        "Not saved: something else has changed this file since it was opened. \
                         Use Save As, or open it again."
                            .into(),
                    );
                    Task::none()
                }
                Some(path) => self.save_to(path),
                None => self.choose_path(),
            },
            Message::SaveAs => self.choose_path(),
            Message::Chosen(path) => {
                self.files.busy = false;
                match path {
                    Some(path) => self.save_to(path),
                    None => {
                        self.files.leaving = None;
                        Task::none()
                    }
                }
            }
            Message::Answered(answer) => {
                self.files.asking = false;
                let leaving = self.files.leaving;
                match (answer, leaving) {
                    (Answer::Save, _) => self.update_file(Message::Save),
                    (Answer::Discard, Some(leaving)) => {
                        self.files.leaving = None;
                        self.go(leaving)
                    }
                    _ => {
                        self.files.leaving = None;
                        Task::none()
                    }
                }
            }
            Message::Loaded(result) => {
                self.files.busy = false;
                match result {
                    Ok(Some(opened)) => {
                        let Opened { path, doc, notes } = *opened;
                        let mut files = Files::new(&doc);
                        match &notes {
                            None => {
                                files.written = written(&path);
                                files.path = Some(path);
                            }
                            Some(_) => {
                                // Saving it makes a new file, and it has not been yet.
                                let stem = path.file_stem().unwrap_or_default();
                                files.title = Some(stem.to_string_lossy().into_owned());
                                files.saved = u64::MAX;
                            }
                        }
                        self.replace_document(doc, files);
                        let links = self.reload_links();
                        let shared = self.doc.sharing();
                        let broken = (!links.is_empty())
                            .then(|| format!("Links not loaded: {}", links.join("; ")));
                        let central = shared.is_some_and(|s| s.local.is_none());
                        self.notice = match notes {
                            Some(n) => Some(exchange::summary("Opened as a new project", &n)),
                            None => central.then(|| {
                                "This is a central file. Start a copy of it, under Collaborate, to \
                                 work in."
                                    .into()
                            }),
                        };
                        self.notice = broken.or(self.notice.take());
                    }
                    Ok(None) => {}
                    Err(error) => self.notice = Some(format!("Not opened: {error}")),
                }
                Task::none()
            }
        }
    }

    /// Leaves the document, first asking about any unsaved changes.
    fn leave(&mut self, leaving: Leaving) -> Task<Message> {
        if self.files.is_blocking() || self.blocked_by_sketch() {
            return Task::none();
        }
        if self.files.is_modified(&self.doc) {
            self.files.leaving = Some(leaving);
            self.files.asking = true;
            return Task::none();
        }
        self.go(leaving)
    }

    fn go(&mut self, leaving: Leaving) -> Task<Message> {
        match leaving {
            Leaving::New => {
                let doc = sample::empty().expect("the starting model is valid");
                let files = Files::new(&doc);
                self.replace_document(doc, files);
                Task::none()
            }
            Leaving::Starter => {
                let doc = paramaxis_core::starter::house().expect("the starter house is valid");
                let mut files = Files::new(&doc);
                files.title = Some("Starter house".into());
                self.replace_document(doc, files);
                Task::none()
            }
            Leaving::Open => {
                self.files.busy = true;
                system::ask_what_to_open()
            }
            Leaving::Given => match self.files.given.take() {
                Some(path) => {
                    self.files.busy = true;
                    read(path)
                }
                None => Task::none(),
            },
            Leaving::Close => {
                self.recovery.close();
                iced::exit()
            }
        }
    }

    fn choose_path(&mut self) -> Task<Message> {
        self.files.busy = true;
        let name = format!("{}.{EXTENSION}", self.files.name());
        let folder = self.files.path.as_ref().and_then(|p| p.parent());
        system::ask_where_to_save(&name, folder)
    }

    fn save_to(&mut self, path: PathBuf) -> Task<Message> {
        match write(&path, self.doc.to_file()) {
            Ok(()) => {
                self.notice = Some(format!("Saved {}", path.display()));
                self.files.saved_as(path, &self.doc);
                match self.files.leaving.take() {
                    Some(leaving) => self.go(leaving),
                    None => Task::none(),
                }
            }
            Err(error) => {
                // Stay here: leaving now would lose the changes.
                self.files.leaving = None;
                self.notice = Some(format!("Not saved: {error}"));
                Task::none()
            }
        }
    }
}

/// The operating system's own file dialogs.
#[cfg(not(test))]
mod system {
    use super::*;

    fn dialog() -> rfd::AsyncFileDialog {
        rfd::AsyncFileDialog::new().add_filter("Paramaxis project", &[EXTENSION])
    }

    pub fn ask_what_to_open() -> Task<Message> {
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Projects", &[EXTENSION, "ifc"])
            .add_filter("Paramaxis project", &[EXTENSION])
            .add_filter("IFC model", &["ifc"]);
        Task::future(dialog.pick_file()).then(|chosen| match chosen {
            Some(file) => read(file.path().to_path_buf()),
            None => Task::done(Message::Loaded(Ok(None))),
        })
    }

    pub fn ask_where_to_save(name: &str, folder: Option<&Path>) -> Task<Message> {
        let mut dialog = dialog().set_file_name(name);
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        Task::perform(dialog.save_file(), |chosen| {
            Message::Chosen(chosen.map(|file| with_extension(file.path())))
        })
    }
}

/// Tests send the answers themselves.
#[cfg(test)]
mod system {
    use super::*;

    pub fn ask_what_to_open() -> Task<Message> {
        Task::none()
    }

    pub fn ask_where_to_save(_: &str, _: Option<&Path>) -> Task<Message> {
        Task::none()
    }
}

pub fn with_extension(path: &Path) -> PathBuf {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
    {
        return path.into();
    }
    // Added rather than swapped, so that "Phase 1.2" keeps its ".2".
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{EXTENSION}"));
    name.into()
}

/// Opens a file away from the interface thread.
pub fn read(path: PathBuf) -> Task<Message> {
    Task::perform(
        async move { load(path).map(|o| Some(Box::new(o))) },
        Message::Loaded,
    )
}

fn load(path: PathBuf) -> Result<Opened, String> {
    let wrong = |e: String| format!("{}: {e}", path.display());
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ifc"))
    {
        // Some programs write accents as they please, which is no reason to refuse.
        let bytes = fs::read(&path).map_err(|e| wrong(e.to_string()))?;
        let imported = exchange::convert(&String::from_utf8_lossy(&bytes)).map_err(wrong)?;
        return Ok(Opened {
            path,
            doc: imported.doc,
            notes: Some(imported.notes),
        });
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let doc = Document::from_file(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if doc.levels().is_empty() {
        return Err(format!("{}: it has no levels", path.display()));
    }
    Ok(Opened {
        path,
        doc,
        notes: None,
    })
}

/// One of our own files, for other parts of the program.
pub fn read_project(path: &Path) -> Result<Document, String> {
    load(path.to_path_buf()).map(|opened| opened.doc)
}

pub fn write_project(path: &Path, doc: &Document) -> Result<(), String> {
    write(path, doc.to_file()).map_err(|e| format!("{}: {e}", path.display()))
}

fn written(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Replaces a file in one step, so a crash or a full disk leaves the old one whole.
pub fn write(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    let written = File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(text.as_ref())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // Best effort: the error that matters is the one being returned.
        let _ = fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Message as AppMessage;

    /// A folder of its own for one test, removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("paramaxis-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn files(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.0).unwrap();
            entries
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn app() -> App {
        App::new(Some(1), false)
    }

    fn edit(app: &mut App) {
        let level = app.doc.levels()[1];
        let z = app.doc.elevation(level).unwrap();
        app.change("Move level", |t| t.move_level(level, z + 100.0));
    }

    fn send(app: &mut App, message: Message) {
        let _ = app.update(AppMessage::File(message));
    }

    #[test]
    fn saving_and_opening_round_trips() {
        let folder = Folder::new("round-trip");
        let path = folder.0.join("House.paramaxis");
        let mut app = app();
        assert_eq!(app.title(), "Untitled - Paramaxis");
        edit(&mut app);
        assert_eq!(app.title(), "Untitled* - Paramaxis");
        send(&mut app, Message::Chosen(Some(path.clone())));
        assert_eq!(app.title(), "House - Paramaxis");
        assert_eq!(
            folder.files(),
            ["House.paramaxis"],
            "no temporary file left"
        );

        // Undoing a change made since the save leaves nothing to save.
        edit(&mut app);
        assert!(app.files.is_modified(&app.doc));
        let _ = app.update(AppMessage::History(crate::history::Message::Undo(1)));
        assert!(!app.files.is_modified(&app.doc));

        let opened = load(path.clone()).unwrap();
        assert_eq!(opened.path, path);
        assert!(opened.doc.same_contents(&app.doc));
        let mut other = App::new(None, false);
        send(&mut other, Message::Loaded(Ok(Some(Box::new(opened)))));
        assert_eq!(other.title(), "House - Paramaxis");
        assert_eq!(other.model.walls().len(), 512);
    }

    #[test]
    fn unsaved_changes_are_asked_about() {
        let mut app = app();
        edit(&mut app);
        let kept = app.doc.clone();
        send(&mut app, Message::New);
        assert!(app.files.is_blocking());
        send(&mut app, Message::Answered(Answer::Cancel));
        assert!(app.doc.same_contents(&kept) && !app.files.is_blocking());

        send(&mut app, Message::New);
        send(&mut app, Message::Answered(Answer::Discard));
        assert!(app.model.walls().is_empty());
        // Nothing to lose this time, so nothing to ask.
        send(&mut app, Message::New);
        assert!(!app.files.is_blocking());
    }

    #[test]
    fn files_the_system_gives_are_opened_once_the_last_is_safe() {
        let folder = Folder::new("given");
        let path = folder.0.join("Given.paramaxis");
        let mut app = app();
        send(&mut app, Message::Chosen(Some(path.clone())));
        // The one already open is left as it is.
        edit(&mut app);
        send(&mut app, Message::Given(path.clone()));
        assert!(!app.files.is_blocking() && app.files.given.is_none());

        let other = folder.0.join("Other.paramaxis");
        send(&mut app, Message::Given(other.clone()));
        assert!(app.files.asking, "the changes are asked about first");
        assert_eq!(app.files.given.as_ref(), Some(&other));
        send(&mut app, Message::Answered(Answer::Cancel));
        assert!(app.files.is_modified(&app.doc));
        send(&mut app, Message::Given(other.clone()));
        send(&mut app, Message::Answered(Answer::Discard));
        assert!(
            app.files.busy && app.files.given.is_none(),
            "it is being read"
        );
        send(
            &mut app,
            Message::Loaded(Ok(Some(Box::new(load(path).unwrap())))),
        );
        assert_eq!(app.title(), "Given - Paramaxis");
    }

    #[test]
    fn saving_from_the_question_then_carries_on() {
        let folder = Folder::new("question");
        let path = folder.0.join("A.paramaxis");
        let mut app = app();
        edit(&mut app);
        send(&mut app, Message::New);
        send(&mut app, Message::Answered(Answer::Save));
        // Cancelling the save dialog abandons the whole thing.
        send(&mut app, Message::Chosen(None));
        assert!(!app.model.walls().is_empty());

        send(&mut app, Message::New);
        send(&mut app, Message::Answered(Answer::Save));
        send(&mut app, Message::Chosen(Some(path.clone())));
        assert!(app.model.walls().is_empty());
        assert!(load(path).is_ok());
    }

    #[test]
    fn a_failed_save_keeps_the_changes_and_the_old_file() {
        let folder = Folder::new("failed");
        let mut app = app();
        edit(&mut app);
        send(&mut app, Message::New);
        send(&mut app, Message::Answered(Answer::Save));
        let missing = folder.0.join("missing/A.paramaxis");
        send(&mut app, Message::Chosen(Some(missing)));
        assert!(app.files.is_modified(&app.doc));
        assert!(!app.model.walls().is_empty());
        assert!(app.notice.as_ref().unwrap().starts_with("Not saved"));
    }

    #[test]
    fn ifc_files_open_as_new_projects() {
        let folder = Folder::new("ifc");
        let path = folder.0.join("Office.ifc");
        let app = app();
        let text = paramaxis_exchange::write_ifc(&app.doc, &app.model, "Office", "now");
        fs::write(&path, text).unwrap();
        let mut other = App::new(None, false);
        let opened = load(path.clone()).unwrap();
        send(&mut other, Message::Loaded(Ok(Some(Box::new(opened)))));
        assert_eq!(other.model.walls().len(), 512);
        assert_eq!(other.title(), "Office* - Paramaxis");
        assert!(
            other
                .notice
                .as_ref()
                .unwrap()
                .starts_with("Opened as a new")
        );
        // It must not be saved over the file that it came from.
        assert!(other.files.path.is_none());
        send(&mut other, Message::New);
        assert!(other.files.is_blocking());
    }

    #[test]
    fn changes_made_by_others_are_not_saved_over() {
        let folder = Folder::new("others");
        let path = folder.0.join("A.paramaxis");
        let mut app = app();
        send(&mut app, Message::Chosen(Some(path.clone())));
        edit(&mut app);
        send(&mut app, Message::Save);
        assert!(!app.files.is_modified(&app.doc));
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&path, "theirs").unwrap();
        edit(&mut app);
        send(&mut app, Message::Save);
        assert!(app.notice.as_ref().unwrap().contains("something else"));
        assert!(app.files.is_modified(&app.doc));
        assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
        // Save As is a decision to replace it.
        send(&mut app, Message::Chosen(Some(path.clone())));
        assert!(load(path).is_ok());
    }

    #[test]
    fn a_bad_file_leaves_the_document_alone() {
        let folder = Folder::new("bad");
        let path = folder.0.join("A.paramaxis");
        fs::write(&path, "nonsense").unwrap();
        let mut app = app();
        let error = load(path).unwrap_err();
        send(&mut app, Message::Loaded(Err(error)));
        assert!(app.notice.as_ref().unwrap().starts_with("Not opened"));
        assert_eq!(app.model.walls().len(), 512);
    }

    #[test]
    fn the_extension_is_added_once() {
        let with = |p: &str| with_extension(Path::new(p));
        assert_eq!(with("Phase 1.2"), Path::new("Phase 1.2.paramaxis"));
        assert_eq!(with("A.PARAMAXIS"), Path::new("A.PARAMAXIS"));
    }
}
