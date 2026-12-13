//! The dialog for solid text: what it says and what it is like.

use std::fmt;

use iced::widget::{checkbox, column, pick_list, row, space, text, text_editor, text_input};
use iced::{Center, Element, Fill, Length};
use paramaxis_core::{
    BuiltIn, Category, Document, ElementId, ModelText, TextAlign, TextFinish, Value, WorkPlane,
};
use paramaxis_tools::TextTool;

use crate::app::{App, Command};
use crate::dialog::{cancel, main, title};
use crate::properties;
use crate::tool::Tool;

const TEXT_SIZE: f32 = 12.0;

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    words: text_editor::Content,
    /// The text that is being changed, or none for some that is new.
    changes: Option<ElementId>,
    kind: Option<ElementId>,
    depth: String,
    align: TextAlign,
    finish: TextFinish,
    /// How tall the letters are and what they are like, which is for every
    /// text of the type.
    height: String,
    bold: bool,
    italic: bool,
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Words(text_editor::Action),
    Kind(ElementId),
    Depth(String),
    Align(TextAlign),
    Finish(TextFinish),
    Height(String),
    Bold(bool),
    Italic(bool),
    Apply,
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
struct Named<T>(T, String);

impl<T> fmt::Display for Named<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

impl Draft {
    /// For some text in the project, or for more like the last.
    pub fn new(doc: &Document, changes: Option<ElementId>, last: Option<&TextTool>) -> Self {
        let there = changes.and_then(|id| Some((doc.model_text(id).ok()?, doc.type_of(id).ok()?)));
        let last = last.map(|t| (t.text(), t.type_id));
        let usual = ModelText::new(
            WorkPlane::Flat(0.0),
            paramaxis_core::Point2::new(0.0, 0.0),
            "Model Text",
        );
        let first = doc.types_in(Category::ModelText).first().copied();
        let (like, kind) = match there.or(last) {
            Some((like, kind)) => (like, Some(kind)),
            None => (&usual, first),
        };
        let mut draft = Self {
            words: text_editor::Content::with_text(&like.text),
            changes: there.and(changes),
            kind,
            depth: properties::number(like.depth, " mm"),
            align: like.align,
            finish: like.finish,
            ..Self::default()
        };
        draft.take_style(doc);
        draft
    }

    fn take_style(&mut self, doc: &Document) {
        let style = self.kind.and_then(|k| doc.text_style(k).ok());
        let style = style.unwrap_or_default();
        self.height = properties::number(style.height, " mm");
        (self.bold, self.italic) = (style.bold, style.italic);
    }

    fn words(&self) -> String {
        self.words.text().trim_end().to_string()
    }
}

impl App {
    /// Opens the dialog for the text selected, or for some to place.
    pub fn edit_model_text(&mut self) {
        let mut selected = self.view.selected.iter().copied();
        let one = selected.next().filter(|_| self.view.selected.len() == 1);
        let one = one.filter(|id| self.doc.model_text(*id).is_ok());
        let last = match &self.tool {
            Some(Tool::Text(tool)) => Some(tool),
            _ => self.last_text.as_ref(),
        };
        self.review.text = Draft::new(&self.doc, one, last);
    }

    pub fn update_model_text(&mut self, message: Message) {
        let draft = &mut self.review.text;
        draft.problem = None;
        match message {
            Message::Help => {}
            Message::Words(action) => draft.words.perform(action),
            Message::Kind(kind) => {
                draft.kind = Some(kind);
                draft.take_style(&self.doc);
            }
            Message::Depth(typed) => draft.depth = typed,
            Message::Align(align) => draft.align = align,
            Message::Finish(finish) => draft.finish = finish,
            Message::Height(typed) => draft.height = typed,
            Message::Bold(on) => draft.bold = on,
            Message::Italic(on) => draft.italic = on,
            Message::Cancel => self.review.page = None,
            Message::Apply => {
                if let Err(problem) = self.apply_model_text() {
                    self.review.text.problem = Some(problem);
                }
            }
        }
    }

    fn apply_model_text(&mut self) -> Result<(), String> {
        let draft = &self.review.text;
        let length = |typed: &str, what: &str| {
            let read = properties::parse(paramaxis_core::DataType::Length, typed);
            match read {
                Some(Value::Length(v)) if v >= 1.0 => Ok(v),
                _ => Err(format!("{what} needs a length of 1 mm or more.")),
            }
        };
        let (depth, height) = (
            length(&draft.depth, "Depth")?,
            length(&draft.height, "Height")?,
        );
        let kind = draft.kind.ok_or("There is no type of text to use.")?;
        let words = draft.words();
        if words.trim().is_empty() {
            return Err("Type what it says.".into());
        }
        let (changes, align, finish) = (draft.changes, draft.align, draft.finish);
        let (bold, italic) = (draft.bold, draft.italic);
        let like = |text: &ModelText| ModelText {
            text: words.clone(),
            depth,
            align,
            finish,
            ..text.clone()
        };
        let style = self.doc.text_style(kind).map_err(|e| e.to_string())?;
        let restyled = (style.height, style.bold, style.italic) != (height, bold, italic);
        self.notice = None;
        if restyled || changes.is_some() {
            self.change("Edit Text", |t| {
                if restyled {
                    t.set_parameter(kind, BuiltIn::TextHeight, Value::Length(height))?;
                    t.set_parameter(kind, BuiltIn::TextBold, Value::YesNo(bold))?;
                    t.set_parameter(kind, BuiltIn::TextItalic, Value::YesNo(italic))?;
                }
                if let Some(id) = changes {
                    t.set_model_text(id, like(t.model_text(id)?))?;
                    t.change_type(id, kind)?;
                }
                Ok(())
            });
            if let Some(problem) = self.notice.take() {
                return Err(problem);
            }
        }
        self.review.page = None;
        if changes.is_none() {
            let usual = ModelText::new(
                WorkPlane::Flat(0.0),
                paramaxis_core::Point2::new(0.0, 0.0),
                "",
            );
            self.run(Command::Select);
            self.select(None);
            self.tool = Some(Tool::Text(TextTool::new(
                self.work_plane,
                kind,
                like(&usual),
            )));
            self.expect_view(true);
        }
        Ok(())
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let faint = |label: &'static str| text(label).size(TEXT_SIZE).style(text::secondary).width(64);
    let field = |id: &'static str, value: &str, message: fn(String) -> Message| {
        text_input("", value)
            .id(id)
            .size(TEXT_SIZE)
            .padding([4, 8])
            .width(90)
            .on_input(message)
            .on_submit(Message::Apply)
    };
    let check = |label: &'static str, on: bool, message: fn(bool) -> Message| {
        checkbox(on)
            .label(label)
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(message)
    };
    let kinds = doc.types_in(Category::ModelText).into_iter();
    let kinds: Vec<_> = kinds
        .map(|id| Named(id, doc.name(id).unwrap_or_default().to_string()))
        .collect();
    let kind = kinds.iter().find(|k| Some(k.0) == draft.kind).cloned();
    let aligns = TextAlign::ALL.map(|a| Named(a, a.name().into()));
    let finishes = TextFinish::ALL.map(|f| Named(f, f.name().into()));
    let align = Named(draft.align, draft.align.name().into());
    let finish = Named(draft.finish, draft.finish.name().into());
    let name = match draft.changes {
        Some(_) => "Edit Text",
        None => "Model Text",
    };
    let used = draft.kind.map_or(0, |k| doc.instances_of(k).len());
    let shared = match used {
        0 => String::new(),
        1 => "Used by 1 text.".into(),
        _ => format!("Used by {used} texts."),
    };
    let body = column![
        title(name, Some(Message::Cancel), Some(Message::Help)),
        text_editor(&draft.words)
            .id("Model Text Words")
            .size(14)
            .height(Length::Fixed(110.0))
            .on_action(Message::Words),
        row![
            faint("Depth"),
            field("Model Text Depth", &draft.depth, Message::Depth),
            faint("Align"),
            pick_list(aligns, Some(align), |a| Message::Align(a.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8]),
            faint("Material"),
            pick_list(finishes, Some(finish), |f| Message::Finish(f.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8]),
        ]
        .spacing(8)
        .align_y(Center),
        row![
            faint("Type"),
            pick_list(kinds, kind, |k| Message::Kind(k.0))
                .text_size(TEXT_SIZE)
                .padding([4, 8])
                .width(Fill),
            text(shared).size(TEXT_SIZE).style(text::secondary),
        ]
        .spacing(8)
        .align_y(Center),
        row![
            faint("Height"),
            field("Model Text Height", &draft.height, Message::Height),
            check("Bold", draft.bold, Message::Bold),
            check("Italic", draft.italic, Message::Italic),
            text("These three change every text of the type.")
                .size(TEXT_SIZE)
                .style(text::secondary),
        ]
        .spacing(12)
        .align_y(Center),
    ]
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(space().height(Fill))
    .push(
        row![
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            main("OK", Some(Message::Apply)),
        ]
        .spacing(8),
    );
    body.spacing(12).into()
}
