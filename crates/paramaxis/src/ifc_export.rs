//! The dialog for what goes in an IFC file.

use std::borrow::Cow;
use std::time::SystemTime;

use iced::widget::{checkbox, column, container, pick_list, row, scrollable, space, text};
use iced::{Center, Element, Fill, Task};
use paramaxis_core::{BuildingModel, Document, ElementId, Moment};
use paramaxis_exchange::{left_out, timestamp, write_ifc};

use crate::app::{App, Message as AppMessage};
use crate::dialog;
use crate::schedule_options::named_phases;
use crate::sheet;

const TEXT_SIZE: f32 = 12.0;

#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// The last, if none.
    phase: Option<ElementId>,
    demolition: bool,
    /// What came with a shape and does not go out, as things are then.
    pub left_out: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Phase(ElementId),
    Demolition(bool),
    Export,
    Cancel,
}

impl App {
    pub fn update_ifc(&mut self, message: Message) -> Task<AppMessage> {
        let draft = &mut self.review.ifc;
        match message {
            Message::Help => {}
            Message::Phase(phase) => {
                draft.phase = Some(phase);
                self.find_left_out();
            }
            Message::Demolition(on) => {
                draft.demolition = on;
                self.find_left_out();
            }
            Message::Cancel => self.review.page = None,
            Message::Export => {
                self.review.page = None;
                let name = self.files.name();
                let text = self.ifc_text(&name);
                return sheet::save(name, "IFC model", "ifc", text.into_bytes())
                    .map(AppMessage::Exported);
            }
        }
        Task::none()
    }

    /// The model as a file, as the dialog says.
    pub fn ifc_text(&self, name: &str) -> String {
        let when = timestamp(SystemTime::now());
        write_ifc(&self.doc, &self.ifc_model(), name, &when)
    }

    pub fn find_left_out(&mut self) {
        self.review.ifc.left_out = left_out(&self.doc, &self.ifc_model());
    }

    /// What stands in the phase that was chosen.
    fn ifc_model(&self) -> Cow<'_, BuildingModel> {
        let Draft {
            phase, demolition, ..
        } = self.review.ifc;
        let phase = phase.filter(|p| self.doc.phase(*p).is_ok());
        let last = self.doc.phases().last().copied();
        match phase.or(last).filter(|p| demolition || Some(*p) != last) {
            Some(phase) => {
                let moment = Moment {
                    phase,
                    demolition,
                    options: Default::default(),
                };
                Cow::Owned(BuildingModel::at(&self.doc, Some(moment)))
            }
            None => Cow::Borrowed(&self.model),
        }
    }
}

pub fn view<'a>(doc: &Document, draft: &Draft) -> Element<'a, Message> {
    let note = |words: &'static str| text(words).size(TEXT_SIZE).style(text::secondary);
    let mut lost = doc.project().received.map_or(vec![], |r| r.lost);
    lost.extend(draft.left_out.clone());
    let phases = named_phases(doc);
    let phase = draft.phase.or_else(|| doc.phases().last().copied());
    let phase = phases.iter().find(|p| Some(p.0) == phase).cloned();
    let phases = pick_list(phases, phase, |p| Message::Phase(p.0))
        .text_size(TEXT_SIZE)
        .padding([4, 6])
        .width(220);
    column![
        dialog::title("Export IFC", Some(Message::Cancel), Some(Message::Help)),
        note("Writes everything that stands at the end of a phase."),
        row![text("Phase").size(TEXT_SIZE).width(60), phases].align_y(Center),
        checkbox(draft.demolition)
            .label("Also what is taken down during it")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Demolition),
        note("Walls, floors, doors and so on say whether they are new, existing or to come down."),
        doc.goes_back_newer().map(|was| {
            text(format!(
                "This project came from {was}. It goes back as IFC4."
            ))
            .size(TEXT_SIZE)
        }),
        (!lost.is_empty()).then(|| {
            let lost = format!("Not all of it goes back as it came: {}.", lost.join("; "));
            let lost = text(lost).size(TEXT_SIZE).width(Fill);
            container(scrollable(lost)).max_height(70)
        }),
        space().height(Fill),
        row![
            space().width(Fill),
            dialog::cancel("Cancel", Message::Cancel),
            dialog::main("Export…", Some(Message::Export)),
        ]
        .spacing(8),
    ]
    .spacing(11)
    .into()
}
