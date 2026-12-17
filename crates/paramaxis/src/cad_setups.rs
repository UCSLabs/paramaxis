//! The dialog for ways of writing DWG and DXF files: the layers that each kind
//! of thing goes on, their colours, units and the version of the format.

use std::collections::BTreeMap;

use iced::widget::{column, pick_list, row, rule, scrollable, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{CadColors, CadLayer, CadSetup, CadUnit, CadVersion, Document};

use crate::app::App;
use crate::dialog::{self, action};

const TEXT_SIZE: f32 = 12.0;

/// What is typed, until Enter or the dialog closes.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    name: Option<String>,
    /// By what is drawn: its layer and colour.
    layers: BTreeMap<String, (String, String)>,
    search: String,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    /// The setup to use, or the usual one.
    Choose(Named),
    New,
    /// One with layers named in the American way.
    NewAia,
    Duplicate,
    Delete,
    Named(String),
    Layer(String, String),
    Color(String, String),
    Reset(String),
    Colors(Choice<CadColors>),
    Unit(Choice<CadUnit>),
    Version(Choice<CadVersion>),
    Search(String),
    Enter,
    Close,
}

/// A setup in the list, by its name: the usual one has none.
#[derive(Debug, Clone, PartialEq)]
pub struct Named(pub Option<String>);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            self.0
                .as_deref()
                .unwrap_or("Usual (layers named after categories)"),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice<T>(pub T);

impl std::fmt::Display for Choice<CadColors> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

impl std::fmt::Display for Choice<CadUnit> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

impl std::fmt::Display for Choice<CadVersion> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

impl App {
    pub fn update_cad_setups(&mut self, message: Message) {
        let mut setups = self.doc.cad_setups();
        let chosen = self.doc.chosen_cad_setup();
        let at = setups.iter().position(|s| Some(&s.name) == chosen.as_ref());
        let free = |setups: &[CadSetup], name: &str| {
            let taken = |n: &String| setups.iter().any(|s| s.name == *n) || n == "Usual";
            let mut names =
                std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} {n}")));
            names.find(|n| !taken(n)).unwrap_or_default()
        };
        let add = |app: &mut Self, mut setup: CadSetup| {
            let mut setups = app.doc.cad_setups();
            setup.name = free(&setups, &setup.name);
            let name = setup.name.clone();
            setups.push(setup);
            app.review.cad.layers.clear();
            app.change("CAD Setup", |t| t.set_cad_setups(setups, Some(name)));
        };
        match message {
            Message::Help => {}
            Message::Choose(Named(name)) => {
                self.keep_cad_drafts();
                let setups = self.doc.cad_setups();
                self.change("CAD Setup", |t| t.set_cad_setups(setups, name));
            }
            Message::New => {
                self.keep_cad_drafts();
                add(
                    self,
                    CadSetup {
                        name: "Setup".into(),
                        ..CadSetup::usual()
                    },
                );
            }
            Message::NewAia => {
                self.keep_cad_drafts();
                add(self, CadSetup::aia("AIA layers"));
            }
            Message::Duplicate => {
                self.keep_cad_drafts();
                let setup = self.doc.cad_setup();
                let name = format!("{} copy", setup.name);
                add(self, CadSetup { name, ..setup });
            }
            Message::Delete => {
                if let Some(i) = at {
                    self.review.cad = Draft::default();
                    setups.remove(i);
                    self.change("Delete CAD Setup", |t| t.set_cad_setups(setups, None));
                }
            }
            Message::Named(name) => self.review.cad.name = Some(name),
            Message::Layer(what, layer) => {
                let setup = self.doc.cad_setup();
                let entry = self.review.cad.layers.entry(what.clone());
                let typed = entry.or_insert_with(|| typed_of(&setup, &what));
                typed.0 = layer;
            }
            Message::Color(what, color) => {
                let setup = self.doc.cad_setup();
                let entry = self.review.cad.layers.entry(what.clone());
                let typed = entry.or_insert_with(|| typed_of(&setup, &what));
                typed.1 = color;
            }
            Message::Reset(what) => {
                self.review.cad.layers.remove(&what);
                if let Some(i) = at {
                    setups[i].layers.remove(&what);
                    self.change("CAD Layer", |t| t.set_cad_setups(setups, chosen));
                }
            }
            Message::Colors(Choice(colors)) => self.change_cad(|s| s.colors = colors),
            Message::Unit(Choice(unit)) => self.change_cad(|s| s.unit = unit),
            Message::Version(Choice(version)) => self.change_cad(|s| s.version = version),
            Message::Search(search) => self.review.cad.search = search,
            Message::Enter => self.keep_cad_drafts(),
            Message::Close => {
                self.keep_cad_drafts();
                self.review.page = None;
            }
        }
    }

    /// Changes the setup in use, if it is not the usual one.
    fn change_cad(&mut self, change: impl FnOnce(&mut CadSetup)) {
        let mut setups = self.doc.cad_setups();
        let chosen = self.doc.chosen_cad_setup();
        if let Some(setup) = setups.iter_mut().find(|s| Some(&s.name) == chosen.as_ref()) {
            change(setup);
            self.change("CAD Setup", |t| t.set_cad_setups(setups, chosen));
        }
    }

    /// Keeps what has been typed.
    pub fn keep_cad_drafts(&mut self) {
        let draft = std::mem::take(&mut self.review.cad);
        let chosen = self.doc.chosen_cad_setup();
        let mut setups = self.doc.cad_setups();
        let Some(setup) = setups.iter_mut().find(|s| Some(&s.name) == chosen.as_ref()) else {
            return;
        };
        let mut problem = None;
        for (what, (layer, color)) in draft.layers {
            let layer = layer.trim();
            let color = match color.trim() {
                "" => None,
                number => match number.parse::<u8>() {
                    Ok(n @ 1..=255) => Some(n),
                    _ => {
                        problem = Some("Layer colours are numbered from 1 to 255.");
                        continue;
                    }
                },
            };
            if layer.is_empty() || (layer == what && color.is_none()) {
                setup.layers.remove(&what);
            } else {
                let name = layer.into();
                setup.layers.insert(what, CadLayer { name, color });
            }
        }
        let mut chosen = chosen;
        if let Some(name) = draft.name.map(|n| n.trim().to_string())
            && name != setup.name
        {
            setup.name = name.clone();
            chosen = Some(name);
        }
        self.change("CAD Setup", |t| t.set_cad_setups(setups, chosen));
        if let Some(problem) = problem {
            self.notice = Some(problem.into());
        }
    }
}

/// What a kind of thing's layer and colour say, as they would be typed.
fn typed_of(setup: &CadSetup, what: &str) -> (String, String) {
    let color = setup.color(what).map(|c| c.to_string()).unwrap_or_default();
    (setup.layer(what).to_string(), color)
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let note = |shown| text(shown).size(TEXT_SIZE).style(text::secondary);
    let setup = doc.cad_setup();
    let chosen = doc.chosen_cad_setup();
    let is_own = chosen.is_some();
    let names = std::iter::once(Named(None));
    let names: Vec<_> = names
        .chain(doc.cad_setups().into_iter().map(|s| Named(Some(s.name))))
        .collect();
    let name = draft.name.clone().unwrap_or_else(|| setup.name.clone());
    let own = |message: Message| is_own.then_some(message);
    let search = draft.search.to_lowercase();
    let rows = paramaxis_core::cad_kinds().into_iter().filter(|what| {
        let layer = setup.layer(what).to_lowercase();
        search.is_empty() || what.to_lowercase().contains(&search) || layer.contains(&search)
    });
    let rows = rows.map(|what| {
        let (layer, color) = draft
            .layers
            .get(what)
            .cloned()
            .unwrap_or_else(|| typed_of(&setup, what));
        let changed = setup.layers.contains_key(what);
        let input =
            |hint: &str, value: &str| text_input(hint, value).size(TEXT_SIZE).padding([3, 8]);
        let mut layer_input = input("Layer", &layer).id(format!("CAD layer {what}"));
        let mut color_input = input("Own", &color).id(format!("CAD colour {what}"));
        if is_own {
            layer_input = layer_input
                .on_input(move |typed| Message::Layer(what.into(), typed))
                .on_submit(Message::Enter);
            color_input = color_input
                .on_input(move |typed| Message::Color(what.into(), typed))
                .on_submit(Message::Enter);
        }
        row![
            text(what).size(TEXT_SIZE).width(200),
            layer_input.width(Fill),
            color_input.width(70),
            action(
                "Reset",
                (is_own && changed).then(|| Message::Reset(what.into()))
            ),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    });
    let mut name_input = text_input("Name", &name)
        .id("CAD setup name")
        .size(TEXT_SIZE)
        .padding([3, 8])
        .width(220);
    if is_own {
        name_input = name_input
            .on_input(Message::Named)
            .on_submit(Message::Enter);
    }
    let picks = row![
        text("Colours").size(TEXT_SIZE),
        pick_list(
            CadColors::ALL.map(Choice),
            Some(Choice(setup.colors)),
            Message::Colors
        )
        .text_size(TEXT_SIZE)
        .padding([3, 8]),
        text("Unit").size(TEXT_SIZE),
        pick_list(
            CadUnit::ALL.map(Choice),
            Some(Choice(setup.unit)),
            Message::Unit
        )
        .text_size(TEXT_SIZE)
        .padding([3, 8]),
        text("Version").size(TEXT_SIZE),
        pick_list(
            CadVersion::ALL.map(Choice),
            Some(Choice(setup.version)),
            Message::Version
        )
        .text_size(TEXT_SIZE)
        .padding([3, 8]),
    ]
    .spacing(8)
    .align_y(Center);
    let picks: Element<'a, Message> = match is_own {
        true => picks.into(),
        false => note("Millimetres, true colours, for 2018 and later. Make a setup of your own to change those or the layers.").into(),
    };
    column![
        dialog::title("DWG and DXF Export Setups", Some(Message::Close), Some(Message::Help)),
        row![
            text("Export with").size(TEXT_SIZE),
            pick_list(names, Some(Named(chosen.clone())), Message::Choose)
                .text_size(TEXT_SIZE)
                .padding([3, 8]),
            space().width(Fill),
            action("New", Some(Message::New)),
            action("New with AIA layers", Some(Message::NewAia)),
            action("Duplicate", Some(Message::Duplicate)),
            action("Delete", own(Message::Delete)),
        ]
        .spacing(8)
        .align_y(Center),
        row![text("Name").size(TEXT_SIZE), name_input].spacing(8).align_y(Center),
        picks,
        rule::horizontal(1),
        row![
            text("Layers").size(13),
            space().width(Fill),
            text_input("Search", &draft.search)
                .id("CAD layer search")
                .size(TEXT_SIZE)
                .padding([3, 8])
                .width(220)
                .on_input(Message::Search),
        ]
        .spacing(8)
        .align_y(Center),
        note("Each kind of thing goes on the layer named here. A colour from 1 to 255 draws everything on the layer in that colour; left empty, things keep their own."),
        scrollable(column(rows).spacing(4).width(Fill).padding([0, 12])).height(Fill),
        row![
            note("Used by View to DWG or DXF, and by sheets."),
            space().width(Fill),
            dialog::main("Close", Some(Message::Close)),
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(10)
    .into()
}
