//! Bringing in and sending out files that other programs use.

use std::time::SystemTime;

use iced::Task;
use paramaxis_core::{ElementId, Point2};
use paramaxis_exchange::{
    CadDrawing, CadFormat, CadItem, CadShape, Imported, read_cad, timestamp, write_cad, write_ifc,
};

use crate::app::{App, Message as AppMessage};
use crate::drawing::{Align, Drawing, Item, width_of};
use crate::sheet;

#[derive(Debug, Clone)]
pub enum Message {
    ImportCad,
    /// Makes ground from a list of places and heights.
    ImportSurvey,
    Surveyed(Result<Option<String>, String>),
    /// A drawing was read. `None` if the user changed their mind.
    Read(Result<Option<CadDrawing>, String>),
    /// The whole model.
    ExportIfc,
    /// The energy model, which there has to be.
    ExportGbxml,
    /// The plan in front, at its real size.
    ExportPlan(CadFormat),
}

/// What an IFC file became, or nothing if it was one of our own.
pub type Notes = Option<Vec<String>>;

pub fn summary(what: &str, notes: &[String]) -> String {
    match notes {
        [] => format!("{what}."),
        notes => format!("{what}. Note: {}.", notes.join("; ")),
    }
}

/// Opens an IFC file as a new project, with the usual things to work with.
pub fn convert(text: &str) -> Result<Imported, String> {
    let mut imported = paramaxis_exchange::read_ifc(text)?;
    let furnished = imported
        .doc
        .transact("Create project", crate::sample::furnish);
    furnished.map_err(|e| e.to_string())?;
    imported.doc.clear_history();
    Ok(imported)
}

/// A drawing in the terms that CAD files have.
pub fn cad_items(drawing: &Drawing) -> Vec<CadItem> {
    let items = drawing.items.iter().zip(drawing.layers());
    let items = items.flat_map(|(item, layer)| {
        let (color, shape) = match item {
            // CAD files keep those beside them, not in them.
            Item::Picture { .. } => return vec![],
            Item::Hatch { lines, .. } => {
                let [r, g, b, _] = crate::plan::HATCH.into_rgba8();
                let line = |ends: &[Point2; 2]| CadItem {
                    layer: "Patterns".into(),
                    color: paramaxis_core::Color { r, g, b },
                    shape: CadShape::Line {
                        points: ends.to_vec(),
                        closed: false,
                        width: crate::drawing::HAIR,
                        pattern: paramaxis_core::LinePattern::Solid,
                    },
                };
                return lines.iter().map(line).collect();
            }
            Item::Line {
                points,
                closed,
                width,
                color,
                pattern,
            } => {
                let shape = CadShape::Line {
                    points: points.clone(),
                    closed: *closed,
                    width: *width,
                    pattern: *pattern,
                };
                (color, shape)
            }
            Item::Fill { loops, color } => (
                color,
                CadShape::Fill {
                    loops: loops.clone(),
                },
            ),
            Item::Text {
                at,
                angle,
                height,
                text,
                color,
                align,
            } => {
                let back = match align {
                    Align::Left => 0.0,
                    Align::Centre => width_of(text, *height) / 2.0,
                    Align::Right => width_of(text, *height),
                };
                let (sin, cos) = angle.sin_cos();
                let shape = CadShape::Text {
                    at: Point2::new(
                        at.x - back * cos + height / 2.0 * sin,
                        at.y - back * sin - height / 2.0 * cos,
                    ),
                    height: *height,
                    angle: *angle,
                    text: text.clone(),
                };
                (color, shape)
            }
        };
        let [r, g, b, _] = color.into_rgba8();
        vec![CadItem {
            layer: layer.to_string(),
            color: paramaxis_core::Color { r, g, b },
            shape,
        }]
    });
    items.collect()
}

fn kind(format: CadFormat) -> &'static str {
    match format {
        CadFormat::Dwg => "DWG drawing",
        CadFormat::Dxf => "DXF drawing",
    }
}

/// Asks where to save a drawing, at so many times its size on paper.
pub fn save_cad(
    name: String,
    drawing: &Drawing,
    scale: f64,
    format: CadFormat,
) -> Task<Result<Option<std::path::PathBuf>, String>> {
    match write_cad(&cad_items(drawing), scale, format) {
        Ok(bytes) => sheet::save(name, kind(format), format.extension(), bytes),
        Err(problem) => Task::done(Err(problem)),
    }
}

impl App {
    pub fn exchange(&mut self, message: Message) -> Task<AppMessage> {
        self.notice = None;
        match message {
            Message::ImportCad => {
                if self.front_plan().is_none() {
                    self.notice = Some("Open a plan to put the drawing in.".into());
                    return Task::none();
                }
                let dialog = rfd::AsyncFileDialog::new().add_filter("CAD drawing", &["dwg", "dxf"]);
                let read = async move {
                    let Some(file) = dialog.pick_file().await else {
                        return Ok(None);
                    };
                    let name = file.path().file_stem().unwrap_or_default();
                    let name = name.to_string_lossy().into_owned();
                    let bytes = std::fs::read(file.path()).map_err(|e| e.to_string())?;
                    read_cad(bytes, &name).map(Some)
                };
                return Task::perform(read, |r| AppMessage::Exchange(Message::Read(r)));
            }
            Message::ImportSurvey => {
                let dialog =
                    rfd::AsyncFileDialog::new().add_filter("Survey", &["csv", "txt", "xyz"]);
                let read = async move {
                    let Some(file) = dialog.pick_file().await else {
                        return Ok(None);
                    };
                    let text = std::fs::read(file.path()).map_err(|e| e.to_string())?;
                    Ok(Some(String::from_utf8_lossy(&text).into_owned()))
                };
                return Task::perform(read, |r| AppMessage::Exchange(Message::Surveyed(r)));
            }
            Message::Surveyed(Ok(Some(text))) => self.place_survey(&text),
            Message::Surveyed(Err(problem)) => {
                self.notice = Some(format!("Not imported: {problem}"));
            }
            Message::Read(Ok(None)) | Message::Surveyed(Ok(None)) => {}
            Message::Read(Err(problem)) => {
                self.notice = Some(format!("Not imported: {problem}"));
            }
            Message::Read(Ok(Some(read))) => self.place_drawing(read),
            Message::ExportIfc => {
                self.apply_drafts();
                let name = self.files.name();
                let when = timestamp(SystemTime::now());
                let text = write_ifc(&self.doc, &self.model, &name, &when);
                return sheet::save(name, "IFC model", "ifc", text.into_bytes())
                    .map(AppMessage::Exported);
            }
            Message::ExportGbxml => {
                self.open_review(crate::review::Page::Energy);
                if self.doc.energy().created {
                    return self.update_review(crate::review::Message::ExportGbxml);
                }
                self.notice = Some("Create an energy model first, to export it.".into());
            }
            Message::ExportPlan(format) => {
                self.apply_drafts();
                let Some(view) = self.front_plan() else {
                    self.notice = Some("Open a plan to export.".into());
                    return Task::none();
                };
                let plan = &self.plans[&view];
                let title = crate::dock::Panel::Plan(view).title(&self.doc);
                let name = format!("{} {title}", self.files.name());
                let scale = f64::from(plan.scale);
                return save_cad(name, &plan.drawing(), scale, format).map(AppMessage::Exported);
            }
        }
        Task::none()
    }

    fn place_drawing(&mut self, read: CadDrawing) {
        let Some(plan) = self.front_plan() else {
            self.notice = Some("Not imported: there is no plan open to put it in.".into());
            return;
        };
        let level = self.plans[&plan].level();
        let CadDrawing { drawing, notes } = read;
        let what = format!("Imported {}", drawing.name);
        let mut made: Option<ElementId> = None;
        self.change("Import CAD", |t| {
            made = Some(t.import_drawing(level, Point2::new(0.0, 0.0), drawing)?);
            Ok(())
        });
        if made.is_some() {
            if let Some(plan) = self.plans.get_mut(&plan) {
                plan.set_view(None);
            }
            self.notice = Some(summary(&what, &notes));
        }
    }
}
