//! The dialog for how rooms are measured, and for the ways of dividing a
//! building into areas.

use std::collections::BTreeMap;

use iced::widget::{checkbox, column, pick_list, row, rule, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{Document, ElementId, RoomEdge, RoomSums};

use crate::app::App;
use crate::dialog::{self, action};

const TEXT_SIZE: f32 = 12.0;

/// Names, and what each is for, as they are typed, until Enter or the dialog
/// closes.
#[derive(Debug, Clone, Default)]
pub struct Draft(BTreeMap<ElementId, String>, BTreeMap<ElementId, String>);

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Volumes(bool),
    Edge(Edge),
    Named(ElementId, String),
    Described(ElementId, String),
    Enter,
    Add,
    Delete(ElementId),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge(pub RoomEdge);

impl std::fmt::Display for Edge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

impl App {
    pub fn update_measuring(&mut self, message: Message) {
        let sums = self.doc.room_sums();
        match message {
            Message::Help => {}
            Message::Volumes(on) => {
                let sums = RoomSums {
                    areas_only: !on,
                    ..sums
                };
                self.change("Room Volumes", |t| t.set_room_sums(sums));
            }
            Message::Edge(Edge(edge)) => {
                self.change("Room Areas", |t| t.set_room_sums(RoomSums { edge, ..sums }));
            }
            Message::Named(scheme, name) => {
                self.review.measuring.0.insert(scheme, name);
            }
            Message::Described(scheme, about) => {
                self.review.measuring.1.insert(scheme, about);
            }
            Message::Enter => self.name_schemes(),
            Message::Add => {
                self.name_schemes();
                let names = self.doc.area_schemes().into_iter();
                let names: Vec<_> = names
                    .filter_map(|s| self.doc.name(s).ok().map(str::to_string))
                    .collect();
                let mut free = (1..).map(|n| format!("Area Scheme {n}"));
                if let Some(name) = free.find(|n| !names.contains(n)) {
                    self.change("Area Scheme", |t| t.create_area_scheme(&name).map(drop));
                }
            }
            Message::Delete(scheme) => {
                self.review.measuring.0.remove(&scheme);
                self.review.measuring.1.remove(&scheme);
                self.change("Delete Area Scheme", |t| t.delete(scheme).map(drop));
            }
            Message::Close => {
                self.name_schemes();
                self.review.page = None;
            }
        }
    }

    /// Keeps the names that have been typed.
    fn name_schemes(&mut self) {
        for (scheme, name) in std::mem::take(&mut self.review.measuring.0) {
            if self.doc.name(scheme) != Ok(name.trim()) {
                self.change("Rename Area Scheme", |t| t.rename(scheme, name.trim()));
            }
        }
        for (scheme, about) in std::mem::take(&mut self.review.measuring.1) {
            if self.doc.scheme_about(scheme) != about.trim() {
                let say = |t: &mut paramaxis_core::Transaction<'_>| {
                    t.describe_area_scheme(scheme, &about)
                };
                self.change("Describe Area Scheme", say);
            }
        }
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let sums = doc.room_sums();
    let note = |shown| text(shown).size(TEXT_SIZE).style(text::secondary);
    let schemes = doc.area_schemes().into_iter().enumerate();
    let schemes = schemes.map(|(i, id)| {
        let name = doc.name(id).unwrap_or_default();
        let name = draft.0.get(&id).map_or(name, String::as_str);
        let about = draft
            .1
            .get(&id)
            .cloned()
            .unwrap_or_else(|| doc.scheme_about(id));
        row![
            text_input("Name", name)
                .id(format!("Area Scheme {}", i + 1))
                .size(TEXT_SIZE)
                .padding([3, 8])
                .width(iced::FillPortion(2))
                .on_input(move |typed| Message::Named(id, typed))
                .on_submit(Message::Enter),
            text_input("What it is for", &about)
                .id(format!("About Area Scheme {}", i + 1))
                .size(TEXT_SIZE)
                .padding([3, 8])
                .width(iced::FillPortion(3))
                .on_input(move |typed| Message::Described(id, typed))
                .on_submit(Message::Enter),
            action("Delete", (i > 0).then_some(Message::Delete(id))),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    });
    let edges = RoomEdge::ALL.map(Edge);
    column![
        dialog::title("Areas and Volumes", Some(Message::Close), Some(Message::Help)),
        row![
            text("Rooms are measured to").size(TEXT_SIZE),
            pick_list(edges, Some(Edge(sums.edge)), Message::Edge)
                .text_size(TEXT_SIZE)
                .padding([3, 8]),
        ]
        .spacing(10)
        .align_y(Center),
        checkbox(!sums.areas_only)
            .label("Volumes stop at ceilings, floors and roofs")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Volumes),
        note("Otherwise they are the floor area times the height. Either way, none go above the room's Limit Offset."),
        rule::horizontal(1),
        text("Area schemes").size(13),
        note("Each is a way of dividing the building into areas, with plans of its own. Deleting one deletes its areas and plans."),
        scrollable(column(schemes).spacing(6).width(Fill)).height(Fill),
        row![
            action("New scheme", Some(Message::Add)),
            space().width(Fill),
            dialog::main("Close", Some(Message::Close)),
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}
