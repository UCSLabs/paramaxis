//! Bringing drafting views, legends and schedules in from another project.

use std::collections::BTreeSet;
use std::sync::Arc;

use iced::widget::{checkbox, column, row, scrollable, space, text};
use iced::{Center, Element, Fill, Task};
use paramaxis_core::{Document, ElementId};

use crate::app::{App, Message as AppMessage};
use crate::dialog::{self, action};
use crate::dock::Panel;
use crate::elevation::Source;
use crate::review::{self, Page};

const TEXT_SIZE: f32 = 12.0;

/// Another project, to choose views from.
#[derive(Debug)]
pub struct Other {
    pub name: String,
    pub doc: Document,
}

#[derive(Debug, Clone, Default)]
pub struct Draft {
    from: Option<Arc<Other>>,
    chosen: BTreeSet<ElementId>,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    /// Asks which file, and reads it.
    File,
    Read(Result<Option<Arc<Other>>, String>),
    Choose(ElementId, bool),
    All(bool),
    Insert,
    Cancel,
}

impl App {
    pub fn update_bring(&mut self, message: Message) -> Task<AppMessage> {
        let draft = &mut self.review.bring;
        match message {
            Message::Help | Message::Read(Ok(None)) => {}
            Message::File => {
                let dialog =
                    rfd::AsyncFileDialog::new().add_filter("Paramaxis project", &["paramaxis"]);
                let read = async move {
                    let Some(file) = dialog.pick_file().await else {
                        return Ok(None);
                    };
                    let name = file.path().file_stem().unwrap_or_default();
                    let name = name.to_string_lossy().into_owned();
                    let doc = crate::files::read_project(file.path())?;
                    Ok(Some(Arc::new(Other { name, doc })))
                };
                return Task::perform(read, |read| {
                    AppMessage::Review(review::Message::Bring(Message::Read(read)))
                });
            }
            Message::Read(Ok(Some(other))) => {
                *draft = Draft {
                    from: Some(other),
                    ..Default::default()
                };
                self.review.page = Some(Page::Bring);
            }
            Message::Read(Err(problem)) => self.notice = Some(format!("Not opened: {problem}")),
            Message::Choose(id, on) => {
                match on {
                    true => draft.chosen.insert(id),
                    false => draft.chosen.remove(&id),
                };
            }
            Message::All(on) => {
                let all = draft.from.iter().flat_map(|o| o.doc.copied_whole());
                draft.chosen = all.filter(|_| on).collect();
            }
            Message::Insert => self.insert_views(),
            Message::Cancel => {
                // The other project need not be kept in memory.
                *draft = Draft::default();
                self.review.page = None;
            }
        }
        Task::none()
    }

    fn insert_views(&mut self) {
        let draft = &self.review.bring;
        let Some(other) = draft.from.clone() else {
            return;
        };
        let mut views = other.doc.copied_whole();
        views.retain(|id| draft.chosen.contains(id));
        let mut made = vec![];
        self.notice = None;
        self.change("Views from File", |t| {
            made = t.bring_views(&other.doc, &views)?;
            Ok(())
        });
        let Some(first) = made.first() else {
            self.review.bring.problem = self.notice.take();
            return;
        };
        self.review.bring = Draft::default();
        self.review.page = None;
        self.open_view(match self.doc.schedule(*first) {
            Ok(_) => Panel::Schedule(*first),
            Err(_) => Panel::Elevation(Source::Section(*first)),
        });
        let what = match made.len() {
            1 => "1 view".to_string(),
            n => format!("{n} views"),
        };
        self.notice = Some(format!("Inserted {what} from {}.", other.name));
    }
}

pub fn view(draft: &Draft) -> Element<'_, Message> {
    let mut list = column![].spacing(6).width(Fill);
    let mut from = "";
    if let Some(other) = &draft.from {
        from = &other.name;
        let doc = &other.doc;
        let groups = [
            ("Drafting views", doc.drafting_views()),
            ("Legends", doc.legends()),
            ("Schedules", doc.schedules()),
        ];
        let mut any = false;
        for (heading, views) in groups.into_iter().filter(|(_, v)| !v.is_empty()) {
            any = true;
            list = list.push(text(heading).size(TEXT_SIZE).style(text::secondary));
            list = list.extend(views.into_iter().map(|id| {
                checkbox(draft.chosen.contains(&id))
                    .label(doc.name(id).unwrap_or_default())
                    .size(14)
                    .text_size(TEXT_SIZE)
                    .on_toggle(move |on| Message::Choose(id, on))
                    .into()
            }));
        }
        if !any {
            let none = "It has no drafting views, legends or schedules.";
            list = list.push(text(none).size(TEXT_SIZE));
        }
    }
    let about = format!(
        "From {from}, with the types that they need. Where this project has a type of the same \
         name, that is used."
    );
    column![
        dialog::title(
            "Views from File",
            Some(Message::Cancel),
            Some(Message::Help)
        ),
        text(about).size(TEXT_SIZE).style(text::secondary),
        scrollable(list).height(Fill),
    ]
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(
        row![
            action("Choose all", Some(Message::All(true))),
            action("Choose none", Some(Message::All(false))),
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main(
                "Insert",
                (!draft.chosen.is_empty()).then_some(Message::Insert)
            ),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .spacing(10)
    .into()
}
