//! Copies of unsaved work, kept in case the program or the computer stops. They
//! are beside the settings, never beside the project, and go once it is saved.
//!
//! Each running copy of the program holds a lock on a file of its own. Systems
//! let go of locks however a program ends, so work whose lock can be had is left
//! from one that is gone.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::keyboard::key;
use iced::widget::{column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill, Task};
use paramaxis_core::Document;
use serde_json::{Value as Json, json};

use crate::app::App;
use crate::dialog;
use crate::files::Files;

/// How often to see whether there is anything new to keep.
const EVERY: Duration = Duration::from_secs(30);

const KEPT: &str = "recovery";
const LOCK: &str = "lock";

#[derive(Debug, Clone)]
pub enum Message {
    /// Time to keep whatever is not saved.
    Tick,
    Kept(Result<(), String>),
    /// Opens one that was left.
    Open(usize),
    /// Asks whether to delete one, and then does.
    Delete(usize),
    Later,
}

/// Work that was left unsaved.
#[derive(Debug)]
struct Found {
    path: PathBuf,
    lock_path: PathBuf,
    /// Held so that nothing else offers it at the same time.
    _lock: File,
    title: String,
    when: SystemTime,
    problem: Option<String>,
}

#[derive(Debug, Default)]
pub struct Recovery {
    /// Where to keep them. Nothing is kept without one.
    folder: Option<PathBuf>,
    /// The file for this copy of the program, and its lock.
    own: Option<(PathBuf, File)>,
    /// The state of the document that was last kept, or is being.
    kept: Option<u64>,
    is_writing: bool,
    has_failed: bool,
    /// Goes up when what was kept is no longer wanted, so that nothing that is
    /// still being written turns up after that.
    turn: Arc<Mutex<u64>>,
    found: Vec<Found>,
    /// The one that is about to be deleted.
    sure: Option<usize>,
}

impl Recovery {
    /// Keeps things in a folder, and looks there for what others left.
    pub fn at(folder: PathBuf) -> Self {
        let found = left_in(&folder);
        Self {
            folder: Some(folder),
            found,
            ..Self::default()
        }
    }

    /// The usual one for whoever uses the computer.
    pub fn usual() -> Self {
        let folder = paramaxis_mcp::live::folder();
        folder.map_or_else(Self::default, |f| Self::at(f.join("Recovery")))
    }

    pub fn is_on(&self) -> bool {
        self.folder.is_some()
    }

    pub fn is_offering(&self) -> bool {
        !self.found.is_empty()
    }

    /// Whether there may be something kept for this window.
    pub fn has_kept(&self) -> bool {
        self.kept.is_some()
    }

    /// Where this copy of the program keeps its own.
    fn own(&mut self) -> Result<PathBuf, String> {
        if let Some((path, _)) = &self.own {
            return Ok(path.clone());
        }
        let folder = self.folder.as_ref().ok_or("there is nowhere for it")?;
        let wrong = |e: std::io::Error| format!("{}: {e}", folder.display());
        fs::create_dir_all(folder).map_err(wrong)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.unwrap_or_default().as_nanos();
        let name = format!("{}-{now}", std::process::id());
        let lock = File::create_new(folder.join(&name).with_extension(LOCK)).map_err(wrong)?;
        lock.try_lock().map_err(|e| wrong(e.into()))?;
        let path = folder.join(name).with_extension(KEPT);
        self.own = Some((path.clone(), lock));
        Ok(path)
    }

    /// What writes the work down, to be done away from the interface.
    fn keep(
        &mut self,
        doc: &Document,
        files: &Files,
    ) -> Result<impl FnOnce() -> Result<(), String> + Send + 'static, String> {
        let path = self.own()?;
        self.kept = Some(doc.state());
        let about = about(files).to_string();
        let (doc, turn) = (doc.clone(), self.turn.clone());
        let mine = *turn.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(move || {
            let text = format!("{about}\n{}", doc.to_file());
            let now = turn.lock().unwrap_or_else(PoisonError::into_inner);
            match *now == mine {
                true => paramaxis_mcp::write_private(&path, text.as_bytes()),
                false => Ok(()),
            }
        })
    }

    /// Lets go of what was kept, as it is saved or not wanted.
    pub fn clear(&mut self) {
        self.kept = None;
        let mut turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        *turn += 1;
        if let Some((path, _)) = &self.own {
            // There may be nothing there yet.
            let _ = fs::remove_file(path);
        }
    }

    /// Leaves nothing behind, as the program ends as it should.
    pub fn close(&mut self) {
        self.clear();
        if let Some((path, lock)) = self.own.take() {
            drop(lock);
            let _ = fs::remove_file(path.with_extension(LOCK));
        }
    }

    pub fn view(&self) -> Option<Element<'_, Message>> {
        if self.found.is_empty() {
            return None;
        }
        let rows = self.found.iter().enumerate().map(|(i, found)| {
            let is_sure = self.sure == Some(i);
            let about = match &found.problem {
                Some(problem) => format!("It cannot be opened: {problem}"),
                None => format!("As it was {}", ago(found.when)),
            };
            let open = match found.problem {
                Some(_) => None,
                None => Some(Message::Open(i)),
            };
            let delete = if is_sure { "Delete for good" } else { "Delete" };
            row![
                column![
                    text(&found.title).size(13),
                    text(about).size(12).style(text::secondary)
                ]
                .spacing(2)
                .width(Fill),
                dialog::action(delete, Some(Message::Delete(i))),
                dialog::main("Open", open),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        let rows = column(rows)
            .spacing(12)
            .padding(iced::Padding::ZERO.right(14));
        let card = column![
            dialog::title("Unsaved work was kept", None, None),
            text("Paramaxis stopped before these were saved. Opening one does not change your file until you save.")
                .size(13),
            container(scrollable(rows)).max_height(300),
            row![
                space().width(Fill),
                dialog::cancel("Decide later", Message::Later),
            ],
        ]
        .spacing(14);
        Some(dialog::ask(card, 520.0))
    }

    pub fn shortcut(&self, key: &key::Key) -> Option<Message> {
        let is_escape = matches!(key, key::Key::Named(key::Named::Escape));
        is_escape.then_some(Message::Later)
    }
}

/// What has to be known besides the project itself.
fn about(files: &Files) -> Json {
    let since = |t: SystemTime| t.duration_since(UNIX_EPOCH).ok();
    let written = files.written().and_then(since);
    json!({
        "title": files.name(),
        "path": files.path().and_then(Path::to_str),
        "written": written.map(|t| [t.as_secs(), t.subsec_nanos().into()]),
    })
}

/// Work in a folder that no running program looks after.
fn left_in(folder: &Path) -> Vec<Found> {
    let Ok(entries) = fs::read_dir(folder) else {
        return vec![];
    };
    let mut found = vec![];
    for lock_path in entries.flatten().map(|e| e.path()) {
        if lock_path.extension().is_none_or(|e| e != LOCK) {
            continue;
        }
        let Ok(lock) = File::open(&lock_path) else {
            continue;
        };
        if lock.try_lock().is_err() {
            continue;
        }
        let path = lock_path.with_extension(KEPT);
        let Ok(when) = fs::metadata(&path).and_then(|m| m.modified()) else {
            // It had nothing to keep. One that has only just started might yet.
            let made = fs::metadata(&lock_path).and_then(|m| m.modified()).ok();
            let age = made.and_then(|m| m.elapsed().ok()).unwrap_or_default();
            if age > Duration::from_secs(24 * 60 * 60) {
                let _ = fs::remove_file(&lock_path);
            }
            continue;
        };
        let (title, problem) = match read(&path) {
            Ok((about, _)) => {
                let title = about["title"].as_str().unwrap_or("Untitled");
                let at = about["path"].as_str().map(|p| format!(" ({p})"));
                (format!("{title}{}", at.unwrap_or_default()), None)
            }
            Err(problem) => ("Untitled".into(), Some(problem)),
        };
        found.push(Found {
            path,
            lock_path,
            _lock: lock,
            title,
            when,
            problem,
        });
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.when));
    found
}

/// What is said of the work, and the project itself as text.
fn read(path: &Path) -> Result<(Json, String), String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let (about, project) = text.split_once('\n').ok_or("it is not whole")?;
    let about = serde_json::from_str(about).map_err(|_| "it is damaged")?;
    Ok((about, project.into()))
}

fn ago(when: SystemTime) -> String {
    let minutes = when.elapsed().unwrap_or_default().as_secs() / 60;
    let (n, what) = match minutes {
        0 => return "less than a minute ago".into(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{n} {what}{} ago", if n == 1 { "" } else { "s" })
}

/// A tick now and then, for as long as this is listened to.
pub fn ticking() -> impl Stream<Item = Message> {
    iced::stream::channel(1, async |mut out: mpsc::Sender<Message>| {
        let (beat, mut beats) = mpsc::unbounded();
        std::thread::spawn(move || {
            while beat.unbounded_send(()).is_ok() {
                std::thread::sleep(EVERY);
            }
        });
        while beats.next().await.is_some() {
            if out.send(Message::Tick).await.is_err() {
                return;
            }
        }
    })
}

impl App {
    pub fn update_recovery(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                let state = self.doc.state();
                if !self.recovery.is_on()
                    || self.recovery.is_writing
                    || self.recovery.kept == Some(state)
                    || !self.files.is_modified(&self.doc)
                {
                    return Task::none();
                }
                match self.recovery.keep(&self.doc, &self.files) {
                    Ok(write) => {
                        self.recovery.is_writing = true;
                        return Task::perform(async move { write() }, Message::Kept);
                    }
                    Err(problem) => self.not_kept(&problem),
                }
            }
            Message::Kept(done) => {
                self.recovery.is_writing = false;
                match done {
                    Ok(()) => self.recovery.has_failed = false,
                    Err(problem) => self.not_kept(&problem),
                }
            }
            Message::Open(i) => self.recover(i),
            Message::Delete(i) => {
                if self.recovery.sure == Some(i) && i < self.recovery.found.len() {
                    self.recovery.sure = None;
                    remove(self.recovery.found.remove(i));
                } else {
                    self.recovery.sure = Some(i);
                }
            }
            Message::Later => {
                self.recovery.sure = None;
                self.recovery.found.clear();
            }
        }
        Task::none()
    }

    /// Says so once, and goes on trying.
    fn not_kept(&mut self, problem: &str) {
        self.recovery.kept = None;
        if !self.recovery.has_failed {
            self.recovery.has_failed = true;
            self.notice = Some(format!(
                "Unsaved work is not being kept in case of a crash, so save often: {problem}"
            ));
        }
    }

    fn recover(&mut self, i: usize) {
        if self.files.is_modified(&self.doc) || self.files.is_blocking() {
            self.notice = Some("Save what is open first.".into());
            return;
        }
        let Some(found) = self.recovery.found.get_mut(i) else {
            return;
        };
        let opened = read(&found.path).and_then(|(about, project)| {
            let doc = Document::from_file(&project).map_err(|e| e.to_string())?;
            match doc.levels().is_empty() {
                true => Err("it has no levels".into()),
                false => Ok((about, doc)),
            }
        });
        let (about, doc) = match opened {
            Ok(opened) => opened,
            Err(problem) => {
                found.problem = Some(problem);
                return;
            }
        };
        let when = ago(found.when);
        let written = about["written"].as_array().and_then(|t| {
            let nanos = u32::try_from(t.get(1)?.as_u64()?).ok()?;
            UNIX_EPOCH.checked_add(Duration::new(t.first()?.as_u64()?, nanos))
        });
        let title = about["title"].as_str().unwrap_or("Untitled").to_string();
        let path = about["path"].as_str().map(PathBuf::from);
        let files = Files::recovered(title, path, written);
        let found = self.recovery.found.remove(i);
        let others = std::mem::take(&mut self.recovery.found).len();
        self.replace_document(doc, files);
        let _ = self.reload_links();
        let mut told = format!("This is your work as it was {when}. Save it to keep it.");
        if others > 0 {
            told += " The others will be offered next time.";
        }
        // What was left goes only once this copy of the program has kept it too.
        let kept = self.recovery.keep(&self.doc, &self.files);
        match kept.and_then(|write| write()) {
            Ok(()) => remove(found),
            Err(problem) => {
                self.recovery.kept = None;
                told += &format!(" It is still in {} ({problem}).", found.path.display());
            }
        }
        self.notice = Some(told);
    }
}

fn remove(found: Found) {
    let _ = fs::remove_file(&found.path);
    let _ = fs::remove_file(&found.lock_path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Message as AppMessage;
    use crate::files;

    /// A folder of its own for one test, removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("paramaxis-recovery-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn count(&self, kind: &str) -> usize {
            let all = fs::read_dir(&self.0).unwrap().flatten();
            all.filter(|e| e.path().extension().is_some_and(|x| x == kind))
                .count()
        }

        fn app(&self) -> App {
            let mut app = App::new(Some(1), false);
            app.recovery = Recovery::at(self.0.clone());
            app
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn edit(app: &mut App) {
        let level = app.doc.levels()[1];
        let z = app.doc.elevation(level).unwrap();
        let _ = app.update(AppMessage::Recovery(Message::Tick));
        app.change("Move level", |t| t.move_level(level, z + 100.0));
    }

    /// What a tick does, without waiting for it to be done elsewhere.
    fn keep(app: &mut App) {
        let write = app.recovery.keep(&app.doc, &app.files).unwrap();
        write().unwrap();
    }

    fn send(app: &mut App, message: Message) {
        let _ = app.update(AppMessage::Recovery(message));
    }

    #[test]
    fn work_left_by_a_crash_is_offered_and_opened() {
        let folder = Folder::new("crash");
        let file = folder.0.join("House.paramaxis");
        let mut app = folder.app();
        let save = files::Message::Chosen(Some(file.clone()));
        let _ = app.update(AppMessage::File(save));
        edit(&mut app);
        keep(&mut app);
        let was = app.doc.clone();
        // Not while its own program is running.
        assert!(!folder.app().recovery.is_offering());
        // Dropping it without closing is all that is left of a crash.
        drop(app);

        let mut next = folder.app();
        assert!(next.recovery.is_offering() && next.recovery.view().is_some());
        // Only one copy of the program offers it at a time.
        assert!(!folder.app().recovery.is_offering());
        send(&mut next, Message::Later);
        assert!(!next.recovery.is_offering());
        drop(next);

        let mut next = folder.app();
        send(&mut next, Message::Open(0));
        assert!(next.doc.same_contents(&was));
        assert_eq!(next.title(), "House* - Paramaxis");
        // Still safe until it is saved, and then nothing is left to offer.
        assert_eq!(folder.count(KEPT), 1);
        let _ = next.update(AppMessage::File(files::Message::Save));
        assert_eq!(next.title(), "House - Paramaxis", "{:?}", next.notice);
        assert_eq!(folder.count(KEPT), 0);
        drop(next);
        assert!(!folder.app().recovery.is_offering());
    }

    #[test]
    fn a_file_that_changed_since_is_not_written_over() {
        let folder = Folder::new("stale");
        let file = folder.0.join("House.paramaxis");
        let mut app = folder.app();
        let save = files::Message::Chosen(Some(file.clone()));
        let _ = app.update(AppMessage::File(save));
        edit(&mut app);
        keep(&mut app);
        drop(app);
        let later = SystemTime::now() + Duration::from_secs(60);
        let other = File::options().write(true).open(&file).unwrap();
        other.set_modified(later).unwrap();
        let before = fs::read(&file).unwrap();

        let mut next = folder.app();
        send(&mut next, Message::Open(0));
        let _ = next.update(AppMessage::File(files::Message::Save));
        assert!(next.notice.as_ref().unwrap().starts_with("Not saved"));
        assert_eq!(fs::read(&file).unwrap(), before);
        assert_eq!(folder.count(KEPT), 1, "still kept");
    }

    #[test]
    fn nothing_is_left_after_saving_undoing_or_closing() {
        let folder = Folder::new("tidy");
        let mut app = folder.app();
        edit(&mut app);
        keep(&mut app);
        assert_eq!(folder.count(KEPT), 1);
        let undo = crate::history::Message::Undo(1);
        let _ = app.update(AppMessage::History(undo));
        assert_eq!(folder.count(KEPT), 0);

        // One still being written when it stops being wanted does not turn up.
        edit(&mut app);
        let write = app.recovery.keep(&app.doc, &app.files).unwrap();
        app.recovery.clear();
        write().unwrap();
        assert_eq!(folder.count(KEPT), 0);

        edit(&mut app);
        keep(&mut app);
        let _ = app.update(AppMessage::File(files::Message::Close));
        let discard = files::Message::Answered(files::Answer::Discard);
        let _ = app.update(AppMessage::File(discard));
        assert_eq!((folder.count(KEPT), folder.count(LOCK)), (0, 0));
    }

    #[test]
    fn damaged_work_is_explained_and_can_be_deleted() {
        let folder = Folder::new("damaged");
        let mut app = folder.app();
        edit(&mut app);
        keep(&mut app);
        let path = app.recovery.own().unwrap();
        drop(app);
        let text = fs::read(&path).unwrap();
        fs::write(&path, &text[..text.len() / 2]).unwrap();
        let mut next = folder.app();
        let was = next.doc.clone();
        send(&mut next, Message::Open(0));
        assert!(next.recovery.found[0].problem.is_some());
        assert!(next.doc.same_contents(&was));
        send(&mut next, Message::Delete(0));
        assert!(next.recovery.is_offering(), "asks first");
        send(&mut next, Message::Delete(0));
        assert!(!next.recovery.is_offering());
        assert_eq!((folder.count(KEPT), folder.count(LOCK)), (0, 0));
    }

    #[test]
    fn times_are_told_in_words() {
        let told = |s| ago(SystemTime::now() - Duration::from_secs(s));
        assert_eq!(told(5), "less than a minute ago");
        assert_eq!(told(61), "1 minute ago");
        assert_eq!(told(7300), "2 hours ago");
        assert_eq!(told(200_000), "2 days ago");
    }
}
