//! Bringing in and sending out files that other programs use.

use iced::Task;
use paramaxis_core::CadSetup;
use paramaxis_core::{ElementId, Point2};
use paramaxis_exchange::{
    CadDimension, CadDrawing, CadFile, CadFormat, CadItem, CadOptions, CadShape, Imported,
    read_cad, write_cad_with,
};

use crate::app::{App, Message as AppMessage};
use crate::drawing::{Align, Drawing, Item, width_in};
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
    /// The plan, elevation or section in front, at its real size.
    ExportView(CadFormat),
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
#[cfg(test)]
pub fn cad_items(drawing: &Drawing) -> Vec<CadItem> {
    let items = drawing.items.iter().zip(drawing.layers());
    items
        .flat_map(|(item, layer)| cad_of(item, layer))
        .collect()
}

/// One thing that is drawn, in those terms.
fn cad_of(item: &Item, layer: &str) -> Vec<CadItem> {
    {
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
                        pattern: paramaxis_core::Dashes::SOLID,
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
                look,
            } => {
                let width = width_in(text, *height, *look);
                let back = match align {
                    Align::Left => 0.0,
                    Align::Centre => width / 2.0,
                    Align::Right => width,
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
                    bold: look.bold,
                    italic: look.italic,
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
    }
}

fn kind(format: CadFormat) -> &'static str {
    match format {
        CadFormat::Dwg => "DWG drawing",
        CadFormat::Dxf => "DXF drawing",
    }
}

/// A drawing as a CAD file has it, on the layers that a setup says, with its
/// dimensions kept whole.
pub fn cad_file(drawing: &Drawing, setup: &CadSetup) -> CadFile {
    let mut items = vec![];
    let mut parts = vec![];
    let all = drawing
        .items
        .iter()
        .zip(drawing.layers())
        .zip(drawing.parts());
    for ((item, layer), part) in all {
        for mut made in cad_of(item, layer) {
            made.layer = setup.layer(&made.layer).to_string();
            items.push(made);
            parts.push(part);
        }
    }
    // Only those with something left to show, as cropping can take it all.
    let mut kept: Vec<Option<usize>> = vec![None; drawing.dimensions.len()];
    let mut dimensions = vec![];
    for (i, part) in parts.iter_mut().enumerate() {
        let Some(p) = *part else { continue };
        let Some(dimension) = drawing.dimensions.get(p) else {
            *part = None;
            continue;
        };
        let at = *kept[p].get_or_insert_with(|| {
            dimensions.push(CadDimension {
                ends: dimension.ends,
                line: dimension.line,
                text: dimension.text.clone(),
                length: dimension.length,
                height: crate::drawing::TEXT,
                layer: items[i].layer.clone(),
                color: items[i].color,
            });
            dimensions.len() - 1
        });
        if let CadShape::Text { height, .. } = items[i].shape {
            dimensions[at].height = height;
        }
        *part = Some(at);
    }
    CadFile {
        items,
        parts,
        dimensions,
    }
}

/// How a setup says to write files, besides their layers.
pub fn cad_options(setup: &CadSetup) -> CadOptions {
    let colored = setup
        .layers
        .values()
        .filter_map(|l| Some((l.name.clone(), l.color?)));
    CadOptions {
        colors: setup.colors,
        unit: setup.unit,
        version: setup.version,
        layer_colors: colored.collect(),
    }
}

/// Asks where to save a drawing, at so many times its size on paper.
pub fn save_cad(
    name: String,
    drawing: &Drawing,
    scale: f64,
    format: CadFormat,
    setup: &CadSetup,
) -> Task<Result<Option<std::path::PathBuf>, String>> {
    match write_cad_with(
        &cad_file(drawing, setup),
        scale,
        format,
        &cad_options(setup),
    ) {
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
                self.open_review(crate::review::Page::Ifc);
            }
            Message::ExportGbxml => {
                self.open_review(crate::review::Page::Energy);
                if self.doc.energy().created {
                    return self.update_review(crate::review::Message::ExportGbxml);
                }
                self.notice = Some("Create an energy model first, to export it.".into());
            }
            Message::ExportView(format) => {
                self.apply_drafts();
                let Some((panel, drawing, scale)) = self.view_to_export() else {
                    self.notice = Some("Open a plan, elevation or section to export.".into());
                    return Task::none();
                };
                let title = panel.title(&self.doc);
                let name = format!("{} {title}", self.files.name());
                let setup = self.doc.cad_setup();
                return save_cad(name, &drawing, scale, format, &setup).map(AppMessage::Exported);
            }
        }
        Task::none()
    }

    /// The view in front that can be written to a CAD file, as it is drawn on
    /// paper, and how many times smaller than life that is.
    pub fn view_to_export(&self) -> Option<(crate::dock::Panel, Drawing, f64)> {
        use crate::dock::Panel;
        use crate::elevation::Source;
        use paramaxis_core::Placed;
        let upright = match self.last_view {
            Some(Panel::Elevation(source)) if self.dock.is_visible(Panel::Elevation(source)) => {
                match source {
                    Source::Facing(facing) => Some(Placed::Elevation(facing)),
                    Source::Section(id) => Some(Placed::Section(id)),
                    Source::WorkPlane => None,
                }
            }
            _ => None,
        };
        if let Some(view) = upright {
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
            let panel = self.last_view?;
            return Some((panel, drawing, f64::from(scale)));
        }
        let view = self.front_plan()?;
        let plan = self.plans.get(&view)?;
        Some((
            crate::dock::Panel::Plan(view),
            plan.drawing(),
            f64::from(plan.scale),
        ))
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
