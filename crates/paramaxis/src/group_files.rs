//! Saving groups to files of their own, and putting them down from there.

use std::path::PathBuf;
use std::sync::Arc;

use iced::Task;

use crate::app::{App, Command, Message as AppMessage};
use crate::bring::{Other, pick_project};

#[derive(Debug, Clone)]
pub enum Message {
    /// Asks where the selected group goes.
    Save,
    SaveAt(Option<PathBuf>),
    /// Asks which project to put down as a group.
    Load,
    Read(Result<Option<Arc<Other>>, String>),
}

impl App {
    fn chosen_group(&self) -> Option<paramaxis_core::ElementId> {
        let mut selected = self.view.selected.iter();
        let group = selected.next().and_then(|id| self.doc.group_of(*id))?;
        selected
            .all(|id| self.doc.group_of(*id) == Some(group))
            .then_some(group)
    }

    pub fn update_group_files(&mut self, message: Message) -> Task<AppMessage> {
        match message {
            Message::Save => {
                let Some(group) = self.chosen_group() else {
                    self.notice = Some("Select one group to save.".into());
                    return Task::none();
                };
                let name = self.doc.name(group).unwrap_or("Group").replace('/', "-");
                let dialog = rfd::AsyncFileDialog::new()
                    .add_filter("Paramaxis project", &[crate::files::EXTENSION])
                    .set_file_name(name);
                return Task::perform(dialog.save_file(), |chosen| {
                    let path = chosen.map(|file| crate::files::with_extension(file.path()));
                    AppMessage::GroupFile(Message::SaveAt(path))
                });
            }
            Message::SaveAt(None) | Message::Read(Ok(None)) => {}
            Message::SaveAt(Some(path)) => {
                let Some(group) = self.chosen_group() else {
                    return Task::none();
                };
                let file = self.doc.group_file(group).map_err(|e| e.to_string());
                let saved = file.and_then(|doc| crate::files::write_project(&path, &doc));
                self.notice = Some(match saved {
                    Ok(()) => format!("Saved the group to {}.", path.display()),
                    Err(problem) => format!("Not saved: {problem}."),
                });
            }
            Message::Load => {
                return Task::perform(pick_project(), |read| {
                    AppMessage::GroupFile(Message::Read(read))
                });
            }
            Message::Read(Err(problem)) => self.notice = Some(format!("Not opened: {problem}")),
            Message::Read(Ok(Some(other))) => {
                if self.blocked_by_sketch() {
                    return Task::none();
                }
                match other.doc.clone().into_group(&other.name) {
                    Ok(clip) => {
                        self.run(Command::Select);
                        self.paste_this(clip);
                        self.notice = Some(
                            "Click in a plan to place the group. Then it is in the list.".into(),
                        );
                    }
                    Err(problem) => self.notice = Some(format!("Not loaded: {problem}.")),
                }
            }
        }
        Task::none()
    }
}
