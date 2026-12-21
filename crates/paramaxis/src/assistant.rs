//! Lets AI assistants on this computer work on the project that is open.

use std::collections::BTreeSet;

use iced::futures::channel::mpsc;
use iced::futures::{SinkExt, Stream, StreamExt};
use iced::widget::{column, row, space, text};
use iced::{Element, Fill, Task};
use paramaxis_core::{Document, Point2};
use paramaxis_mcp::live::{self, Call};
use paramaxis_mcp::{Open, Pictured, Question, Server, Wants, pdf, result_of, wants, write};
use serde_json::json;

use crate::app::{App, Message as AppMessage};
use crate::dialog;
use crate::{files, sheet};

#[derive(Debug, Clone)]
pub enum Message {
    /// Lets assistants in, or stops.
    Toggle,
    Ready,
    Failed(String),
    Asked(Call),
    /// What the person said to a question.
    Answered(bool),
}

/// Whether assistants are let in, and what one is waiting to hear.
#[derive(Debug, Default)]
pub struct Assistant {
    pub on: bool,
    question: Option<(Question, Call)>,
}

impl Assistant {
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
    }

    /// The question, over everything else.
    pub fn view(&self) -> Option<Element<'_, Message>> {
        let (question, _) = self.question.as_ref()?;
        let asks = match question {
            Question::Save => "An assistant wants to save this project.".into(),
            Question::Export(path) => {
                format!("An assistant wants to write to a file:\n{}", path.display())
            }
        };
        let card = column![
            dialog::title("An Assistant Asks", None, None),
            text(asks).size(13),
            row![
                space().width(Fill),
                dialog::cancel("Don't allow", Message::Answered(false)),
                dialog::main("Allow", Some(Message::Answered(true))),
            ]
            .spacing(8),
        ]
        .spacing(14);
        Some(dialog::ask(card, 440.0))
    }
}

/// Everything that assistants ask, for as long as this is listened to.
pub fn listening() -> impl Stream<Item = Message> {
    iced::stream::channel(16, async |mut out: mpsc::Sender<Message>| {
        let (heard, mut calls) = mpsc::unbounded();
        let folder = live::folder().ok_or("there is nowhere to keep its key".to_string());
        let listener = folder.and_then(|folder| {
            live::listen(&folder, move |call| heard.unbounded_send(call).is_ok())
                .map_err(|e| e.to_string())
        });
        // Kept until nobody listens here any more, and then it closes.
        let _listener = match listener {
            Ok(listener) => {
                let _ = out.send(Message::Ready).await;
                listener
            }
            Err(problem) => {
                let _ = out.send(Message::Failed(problem)).await;
                return;
            }
        };
        while let Some(call) = calls.next().await {
            if out.send(Message::Asked(call)).await.is_err() {
                return;
            }
        }
    })
}

impl App {
    pub fn update_assistant(&mut self, message: Message) -> Task<AppMessage> {
        match message {
            Message::Toggle => {
                self.assistant.on = !self.assistant.on;
                if !self.assistant.on {
                    self.notice = Some("Assistants are shut out.".into());
                    let _ = self.answer(false);
                }
            }
            Message::Ready => {
                self.notice = Some(
                    "Assistants on this computer can work on this project. Give yours the \
                     command: paramaxis-cli mcp"
                        .into(),
                );
            }
            Message::Failed(problem) => {
                self.assistant.on = false;
                self.notice = Some(format!("Assistants cannot be let in: {problem}"));
            }
            Message::Asked(call) => self.hear(call),
            Message::Answered(yes) => return self.answer(yes),
        }
        Task::none()
    }

    fn hear(&mut self, call: Call) {
        let refuse = |call: &Call, why: &str| call.answer(result_of(&call.line, Err(why.into())));
        match wants(&call.line) {
            Wants::Ask(_) if self.assistant.question.is_some() => {
                refuse(
                    &call,
                    "the person is already being asked something: try again later",
                );
            }
            Wants::Ask(Question::Save) if self.files.path().is_none() => {
                refuse(
                    &call,
                    "the project has never been saved, so the person has to choose where: ask \
                     them to save it",
                );
            }
            Wants::Ask(question) => self.assistant.question = Some((question, call)),
            Wants::Change if self.is_in_the_middle() => refuse(
                &call,
                "the person is in the middle of something that this would spoil: try again \
                 in a moment",
            ),
            _ => match paramaxis_mcp::picture(&call.line, &self.doc) {
                Some(asked) => {
                    let answer = match asked.and_then(|a| self.picture(a)) {
                        Ok((png, said)) => paramaxis_mcp::with_picture(&call.line, &png, &said),
                        Err(why) => result_of(&call.line, Err(why)),
                    };
                    call.answer(answer);
                }
                None => {
                    let answer = self.serve(&call.line);
                    call.answer(answer);
                }
            },
        }
    }

    /// What is asked to be seen as a PNG, and what is said of it.
    fn picture(
        &mut self,
        asked: paramaxis_mcp::Picture,
    ) -> Result<(Vec<u8>, serde_json::Value), String> {
        let Some((of, name)) = asked.of else {
            return self.picture_of_3d(asked.width);
        };
        self.apply_drafts();
        let (corners, drawing, scale) = match of {
            Pictured::Sheet(id) => {
                let ((across, up), drawing) =
                    crate::sheet::on_paper(&self.doc, &self.model, &self.scene, id);
                let corners = [Point2::new(0.0, 0.0), Point2::new(across, up)];
                (Some(corners), drawing, None)
            }
            Pictured::View(view) => {
                let scale = self.doc.scale_of(view);
                let viewport = paramaxis_core::Viewport {
                    view,
                    at: Point2::new(0.0, 0.0),
                    scale,
                    part: None,
                };
                let sheet = paramaxis_core::Sheet::default();
                let drawing =
                    crate::drawing::of(&self.doc, &self.model, &self.scene, &sheet, &viewport);
                let corners = crate::raster::extent(&drawing).map(|[low, high]| {
                    // A margin round it, of a twentieth of its larger side.
                    let margin = (high.x - low.x).max(high.y - low.y) / 20.0 + 1.0;
                    [
                        Point2::new(low.x - margin, low.y - margin),
                        Point2::new(high.x + margin, high.y + margin),
                    ]
                });
                (corners, drawing, Some(scale))
            }
        };
        let [low, high] = corners.ok_or("there is nothing drawn in that view yet")?;
        let (across, up) = (high.x - low.x, high.y - low.y);
        // As wide as asked, unless that makes it more than twice as high.
        let width = f64::from(asked.width);
        let millimetre = (width / across).min(2.0 * width / up);
        let png = crate::raster::png(&drawing, [low, high], millimetre)?;
        let mut said = json!({
            "view": name,
            "width": (across * millimetre).round(),
            "height": (up * millimetre).round(),
            "millimetres_on_paper_per_pixel": 1.0 / millimetre,
        });
        if let Some(scale) = scale {
            said["scale"] = json!(format!("1:{scale}"));
        }
        Ok((png, said))
    }

    /// The 3D view as a PNG, as wide as is asked, and what is said of it.
    fn picture_of_3d(&mut self, width: u32) -> Result<(Vec<u8>, serde_json::Value), String> {
        self.apply_drafts();
        let mut shot = self.shot();
        shot.size = (width, (width * 9 / 16).max(1));
        let pixels = shot
            .take()
            .ok_or("there is no graphics processor to draw it")?;
        let mut png = vec![];
        crate::walk::encode(&mut png, shot.size, &pixels).map_err(|e| e.to_string())?;
        let view = self.panel_3d().title(&self.doc);
        let said = json!({"view": view, "width": shot.size.0, "height": shot.size.1,
            "style": format!("{:?}", shot.style)});
        Ok((png, said))
    }

    /// Whether a sketch or a question is open, which a change could pull the
    /// ground from under.
    fn is_in_the_middle(&mut self) -> bool {
        self.is_sketching() || self.files.is_blocking()
    }

    /// Answers one message from the project that is open.
    fn serve(&mut self, line: &str) -> Option<String> {
        // What is being typed counts, as it does when saving.
        self.apply_drafts();
        let before = self.view.selected.clone();
        let state = self.doc.state();
        let path = self.files.path().map(Into::into);
        let unsaved = self.files.is_modified(&self.doc);
        let mut server = Server::for_app(Open {
            doc: std::mem::replace(&mut self.doc, Document::new()),
            model: std::mem::take(&mut self.model),
            selected: (*before).clone(),
            changed: BTreeSet::new(),
            path,
            unsaved,
        });
        let answer = server.handle(line);
        let open = server.into_app().expect("it was given a project");
        (self.doc, self.model) = (open.doc, open.model);
        if self.doc.state() != state {
            // Everything else in the window follows the same changes.
            self.doc.give_changes(open.changed);
            if let Some(tool) = &mut self.tool {
                tool.restart();
            }
            self.notice = None;
            self.model_changed();
            if self.notice.is_none() {
                let last = self.doc.undo_names().next().unwrap_or("undone");
                self.notice = Some(format!("Assistant: {last}. Undo takes it back."));
            }
        }
        if open.selected != *before {
            self.set_selection(open.selected);
        }
        answer
    }

    fn answer(&mut self, yes: bool) -> Task<AppMessage> {
        let Some((question, call)) = self.assistant.question.take() else {
            return Task::none();
        };
        if !yes {
            let no = "the person did not allow it".to_string();
            call.answer(result_of(&call.line, Err(no)));
            return Task::none();
        }
        match question {
            Question::Save => {
                let task = self.update_file(files::Message::Save);
                let said = self.notice.clone().unwrap_or_default();
                let outcome = match self.files.is_modified(&self.doc) {
                    true => Err(said),
                    false => Ok(json!({"saved": true})),
                };
                call.answer(result_of(&call.line, outcome));
                task.map(AppMessage::File)
            }
            Question::Export(_) => {
                self.apply_drafts();
                let answer = match pdf(&call.line, &self.doc) {
                    Some(wanted) => {
                        let outcome = wanted.and_then(|wanted| {
                            let pages =
                                sheet::pdf(&self.doc, &self.model, &self.scene, &wanted.sheets);
                            write(&wanted.path, &pages)?;
                            let path = wanted.path.display().to_string();
                            Ok(json!({"exported": path, "pages": wanted.sheets.len()}))
                        });
                        result_of(&call.line, outcome)
                    }
                    None => self.serve(&call.line),
                };
                call.answer(answer);
                Task::none()
            }
        }
    }
}
