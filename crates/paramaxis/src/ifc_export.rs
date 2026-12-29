//! The dialog for what goes in an IFC file.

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
            Message::Phase(phase) => draft.phase = Some(phase),
            Message::Demolition(on) => draft.demolition = on,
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
        let Draft { phase, demolition } = self.review.ifc;
        let when = timestamp(SystemTime::now());
        let phase = phase.filter(|p| self.doc.phase(*p).is_ok());
        let last = self.doc.phases().last().copied();
        match phase.or(last).filter(|p| demolition || Some(*p) != last) {
            Some(phase) => {
                let moment = Moment {
                    phase,
                    demolition,
                    options: Default::default(),
                };
                let model = BuildingModel::at(&self.doc, Some(moment));
                write_ifc(&self.doc, &model, name, &when)
            }
            None => write_ifc(&self.doc, &self.model, name, &when),
        }
    }
}

pub fn view<'a>(doc: &Document, model: &BuildingModel, draft: &Draft) -> Element<'a, Message> {
    let note = |words: &'static str| text(words).size(TEXT_SIZE).style(text::secondary);
    let mut lost = doc.project().received.map_or(vec![], |r| r.lost);
    // lean: goes by what stands now, whichever phase is chosen.
    lost.extend(left_out(doc, model));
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
