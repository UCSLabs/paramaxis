//! An MCP server for Paramaxis projects. Everything it changes goes through
//! named transactions, so all of a change happens or none does, and any can
//! be undone.

mod args;
mod edit;
pub mod live;
mod read;
mod sheets;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use paramaxis_core::{BuildingModel, Document, ElementId, Moment, starter};
use paramaxis_exchange::{left_out, read_ifc, timestamp, write_gbxml, write_ifc};
use serde_json::{Value as Json, json};

use args::Args;
pub use sheets::Pictured;

/// Versions of the protocol that this can speak, the latest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
Reads and edits building models. Start with open_project or new_project, then \
overview. Lengths and coordinates are in millimetres, x east, y north and z up; \
areas are in m², volumes in m³ and angles in degrees, anticlockwise from east. \
Elements are known by number. Drawings are made with edit too, and list_views \
gives the views and sheets that there are. All changes go through edit, which takes a list of \
operations and does all of them or none. Nothing is written to disk until \
save_project or export_ifc. The desktop app does not see changes until the file \
is saved and opened there again.";

const LIVE: &str = "\
Reads and edits the building model that is open in Paramaxis, while the person \
using it watches and works on it too. Start with overview, and get_selection to \
see what they have picked. Lengths and coordinates are in millimetres, x east, y \
north and z up; areas are in m², volumes in m³ and angles in degrees, anticlockwise \
from east. Elements are known by number. Drawings are made with edit too, and list_views \
gives the views and sheets that there are. All changes go through edit, which takes a \
list of operations and does all of them or none. They show at once, and the person \
can undo them. undo also takes back what the person did, so use it only for your own \
last change. Saving and exporting ask the person first.";

/// Tools that are for when nobody is at the app, who would choose files there.
const ALONE: [&str; 4] = [
    "new_project",
    "open_project",
    "insert_views",
    "copy_standards",
];
/// And those that need them to be there.
const TOGETHER: [&str; 4] = [
    "get_selection",
    "select_elements",
    "export_pdf",
    "get_picture",
];

type Outcome = Result<Json, String>;

struct Project {
    doc: Document,
    model: BuildingModel,
    path: Option<PathBuf>,
    /// When the file was last written, as of opening or saving it.
    written: Option<SystemTime>,
    saved: u64,
    /// Everything changed so far.
    changed: BTreeSet<ElementId>,
}

impl Project {
    fn new(doc: Document) -> Self {
        let model = BuildingModel::new(&doc);
        Self::new_with(doc, model)
    }

    fn new_with(doc: Document, model: BuildingModel) -> Self {
        Self {
            model,
            saved: doc.state(),
            doc,
            path: None,
            written: None,
            changed: BTreeSet::new(),
        }
    }

    fn refresh(&mut self) {
        let changes = self.doc.take_changes();
        self.model.update(&self.doc, Some(&changes));
        self.changed.extend(changes);
    }
}

/// One session, with at most one project open.
#[derive(Default)]
pub struct Server {
    project: Option<Project>,
    /// What is selected in the app, if this is for the project open there.
    selected: Option<BTreeSet<ElementId>>,
}

/// What the app gives a server for one message, and gets back.
#[derive(Debug)]
pub struct Open {
    pub doc: Document,
    pub model: BuildingModel,
    pub selected: BTreeSet<ElementId>,
    /// What the message changed.
    pub changed: BTreeSet<ElementId>,
    /// Where it was last saved.
    pub path: Option<PathBuf>,
    pub unsaved: bool,
}

/// Something that only the person at the app can agree to.
#[derive(Debug, Clone, PartialEq)]
pub enum Question {
    Save,
    Export(PathBuf),
}

/// What a message wants to do, as far as the app has to know beforehand.
#[derive(Debug, Clone, PartialEq)]
pub enum Wants {
    Read,
    Change,
    Ask(Question),
}

pub fn wants(line: &str) -> Wants {
    let Ok(message) = serde_json::from_str::<Json>(line) else {
        return Wants::Read;
    };
    if message["method"] != "tools/call" {
        return Wants::Read;
    }
    let given = &message["params"]["arguments"];
    match message["params"]["name"].as_str() {
        Some("edit" | "undo" | "redo" | "insert_views" | "copy_standards") => Wants::Change,
        Some("save_project") => Wants::Ask(Question::Save),
        Some("export_ifc" | "export_gbxml" | "export_pdf") => {
            let path = given["path"].as_str().unwrap_or_default();
            Wants::Ask(Question::Export(path.into()))
        }
        _ => Wants::Read,
    }
}

/// A picture asked for: how wide, and of what if not the person's 3D view.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub of: Option<(Pictured, String)>,
}

/// What picture is asked for, if a message is for one.
pub fn picture(line: &str, doc: &Document) -> Option<Result<Picture, String>> {
    let message: Json = serde_json::from_str(line).ok()?;
    if message["params"]["name"] != "get_picture" {
        return None;
    }
    let read = || {
        let given = message["params"]["arguments"].as_object();
        let empty = serde_json::Map::new();
        let args = Args::new(given.unwrap_or(&empty));
        args.check(|key| ["width", "view"].contains(&key))?;
        let width = args.number_or("width", 1280.0)?;
        if !(200.0..=1920.0).contains(&width) || width.fract() != 0.0 {
            return Err("width must be a whole number from 200 to 1920".to_string());
        }
        let of = match args.get("view") {
            Some(_) => Some(sheets::shown(doc, &args)?),
            None => None,
        };
        Ok(Picture {
            width: width as u32,
            of,
        })
    };
    Some(read())
}

/// The answer to a call for a picture: the PNG itself, with what is said of it.
pub fn with_picture(line: &str, png: &[u8], said: &Json) -> Option<String> {
    use base64::Engine;
    let message: Json = serde_json::from_str(line).ok()?;
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    let content = json!([
        {"type": "image", "data": data, "mimeType": "image/png"},
        {"type": "text", "text": said.to_string()},
    ]);
    let result = json!({"content": content, "isError": false});
    Some(json!({"jsonrpc": "2.0", "id": message.get("id")?, "result": result}).to_string())
}

/// Sheets for the app to write as a PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct Pdf {
    pub path: PathBuf,
    pub sheets: Vec<ElementId>,
}

/// What to write if a message is for a PDF, or why it cannot be.
pub fn pdf(line: &str, doc: &Document) -> Option<Result<Pdf, String>> {
    let message: Json = serde_json::from_str(line).ok()?;
    if message["params"]["name"] != "export_pdf" {
        return None;
    }
    let read = || {
        let given = message["params"]["arguments"].as_object();
        let args = Args::new(given.ok_or("the arguments must be an object")?);
        args.check(|key| ["path", "overwrite", "sheets"].contains(&key))?;
        let path = PathBuf::from(args.text("path")?);
        if !has_extension(&path, "pdf") {
            return Err("sheets are written to .pdf files".into());
        }
        if path.exists() && !args.flag("overwrite")? {
            return Err(already_there(&path));
        }
        let sheets = sheets::chosen(doc, &args)?;
        Ok(Pdf { path, sheets })
    };
    Some(read())
}

fn already_there(path: &Path) -> String {
    format!(
        "{} is already there: set overwrite if the user agrees to replace it",
        path.display()
    )
}

/// The answer to a call of a tool that the app has dealt with itself.
pub fn result_of(line: &str, outcome: Result<Json, String>) -> Option<String> {
    let message: Json = serde_json::from_str(line).ok()?;
    Some(told(message.get("id")?, outcome))
}

fn told(id: &Json, outcome: Outcome) -> String {
    let (text, wrong) = match outcome {
        Ok(result) => (result.to_string(), false),
        Err(problem) => (problem, true),
    };
    let result = json!({"content": [{"type": "text", "text": text}], "isError": wrong});
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn written(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Replaces a file in one step, so that a failure leaves the old one whole.
pub fn write(path: &Path, contents: &[u8]) -> Result<(), String> {
    write_as(path, contents, false)
}

/// The same for what nobody else who uses the computer should read.
pub fn write_private(path: &Path, contents: &[u8]) -> Result<(), String> {
    write_as(path, contents, true)
}

fn write_as(path: &Path, contents: &[u8], is_private: bool) -> Result<(), String> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if is_private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // Folders of one's own are private there.
    #[cfg(not(unix))]
    let _ = is_private;
    let done = options
        .open(&temporary)
        .and_then(|mut file| {
            file.write_all(contents)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, path));
    if done.is_err() {
        // The error that matters is the one being returned.
        let _ = fs::remove_file(&temporary);
    }
    done.map_err(|e| format!("{}: {e}", path.display()))
}

impl Server {
    /// For one message about the project that is open in the app.
    pub fn for_app(open: Open) -> Self {
        let mut project = Project::new_with(open.doc, open.model);
        project.changed = open.changed;
        project.path = open.path;
        if open.unsaved {
            project.saved = u64::MAX;
        }
        Self {
            project: Some(project),
            selected: Some(open.selected),
        }
    }

    /// Gives back what [`for_app`](Self::for_app) took.
    pub fn into_app(self) -> Option<Open> {
        let project = self.project?;
        Some(Open {
            unsaved: project.saved != project.doc.state(),
            doc: project.doc,
            model: project.model,
            selected: self.selected?,
            changed: project.changed,
            path: project.path,
        })
    }

    fn tools(&self) -> Vec<Json> {
        let without: &[&str] = match self.selected {
            Some(_) => &ALONE,
            None => &TOGETHER,
        };
        let mut tools = tools();
        tools.retain(|t| !without.iter().any(|name| t["name"] == *name));
        tools
    }

    /// Answers one message. Notifications get no answer.
    pub fn handle(&mut self, line: &str) -> Option<String> {
        let Ok(message) = serde_json::from_str::<Json>(line) else {
            return Some(failure(&Json::Null, -32700, "that is not JSON"));
        };
        let id = message.get("id")?;
        let Some(method) = message.get("method").and_then(Json::as_str) else {
            // An answer to something, though nothing was asked.
            let answer = message.get("result").or(message.get("error"));
            return answer
                .is_none()
                .then(|| failure(id, -32600, "there is no method"));
        };
        let parameters = message.get("params").unwrap_or(&Json::Null);
        let result = match method {
            "initialize" => {
                let asked = parameters["protocolVersion"].as_str();
                let version = asked
                    .filter(|v| VERSIONS.contains(v))
                    .unwrap_or(VERSIONS[0]);
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {
                        "name": "paramaxis",
                        "title": paramaxis_core::APP_NAME,
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": match self.selected {
                        Some(_) => LIVE,
                        None => INSTRUCTIONS,
                    },
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": self.tools()}),
            "tools/call" => {
                let name = parameters["name"].as_str().unwrap_or_default();
                if !self.tools().iter().any(|t| t["name"] == name) {
                    return Some(failure(id, -32602, &format!("there is no tool {name:?}")));
                }
                let given = parameters.get("arguments").unwrap_or(&Json::Null);
                return Some(told(id, self.call(name, given)));
            }
            _ => return Some(failure(id, -32601, "there is no such method")),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())
    }

    fn project(&mut self) -> Result<&mut Project, String> {
        self.project
            .as_mut()
            .ok_or_else(|| "no project is open: use open_project or new_project first".into())
    }

    fn call(&mut self, name: &str, given: &Json) -> Outcome {
        let empty = serde_json::Map::new();
        let map = match given {
            Json::Null => &empty,
            Json::Object(map) => map,
            _ => return Err("the arguments must be an object".into()),
        };
        let args = Args::new(map);
        let tools = tools();
        let tool = tools.iter().find(|t| t["name"] == name);
        let known = tool.and_then(|t| t["inputSchema"]["properties"].as_object());
        args.check(|key| known.is_some_and(|k| k.contains_key(key)))?;
        match name {
            "new_project" => {
                self.leave(&args)?;
                let doc = starter::empty().map_err(|e| e.to_string())?;
                self.project = Some(Project::new(doc));
                read::overview(self.project()?)
            }
            "open_project" => {
                self.leave(&args)?;
                let notes = self.open(args.text("path")?)?;
                let mut result = read::overview(self.project()?)?;
                if !notes.is_empty() {
                    result["import_notes"] = json!(notes);
                }
                Ok(result)
            }
            "insert_views" => self.insert_views(&args),
            "copy_standards" => self.copy_standards(&args),
            "get_selection" => {
                let selected = self.selected.iter().flatten();
                let ids: Vec<_> = selected.map(|id| id.number()).collect();
                Ok(json!({"ids": ids}))
            }
            "select_elements" => {
                let doc = &self.project()?.doc;
                let found: BTreeSet<_> = args
                    .ids(doc, &Names::new(), "ids")?
                    .into_iter()
                    .filter(|id| doc.type_of(*id).is_ok())
                    .collect();
                let count = found.len();
                self.selected = Some(found);
                Ok(json!({"selected": count}))
            }
            "save_project" => self.save(&args),
            "export_ifc" | "export_gbxml" => self.export(&args, name == "export_gbxml"),
            // Only the app can draw.
            "export_pdf" => Err("open the project in the app to make PDFs".into()),
            "get_picture" => Err("open the project in the app to see pictures of it".into()),
            "overview" => read::overview(self.project()?),
            "list_views" => sheets::views(self.project()?),
            "list_elements" => read::list(self.project()?, &args),
            "get_elements" => read::get(self.project()?, &args),
            "list_types" => read::types(self.project()?, &args),
            "get_schedule" => read::schedule(self.project()?, &args),
            "check_model" => read::check(self.project()?, &args),
            "get_room_loads" => read::loads(self.project()?, &args),
            "get_energy" => read::energy(self.project()?),
            "analyse_structure" => read::structure(self.project()?, &args),
            "get_flows" => read::flows(self.project()?),
            "edit" => edit::edit(self.project()?, &args),
            "undo" | "redo" => {
                let count = args.number_or("count", 1.0)?;
                if !(1.0..=1000.0).contains(&count) {
                    return Err("count must be at least 1".into());
                }
                let project = self.project()?;
                let done = match name {
                    "undo" => project.doc.undo(count as usize),
                    _ => project.doc.redo(count as usize),
                };
                project.refresh();
                Ok(json!({
                    "steps": done,
                    "can_undo": project.doc.undo_names().take(10).collect::<Vec<_>>(),
                    "can_redo": project.doc.redo_names().take(10).collect::<Vec<_>>(),
                }))
            }
            _ => Err(format!("there is no tool {name:?}")),
        }
    }

    /// Brings views in from another project, or says which it has.
    fn insert_views(&mut self, args: &Args<'_>) -> Outcome {
        let project = self.project()?;
        let path = PathBuf::from(args.text("path")?);
        let wrong = |e: String| format!("{}: {e}", path.display());
        if !has_extension(&path, "paramaxis") {
            return Err(wrong("it is not a .paramaxis project".into()));
        }
        let text = fs::read_to_string(&path).map_err(|e| wrong(e.to_string()))?;
        let other = Document::from_file(&text).map_err(|e| wrong(e.to_string()))?;
        let all = other.copied_whole();
        let name = |id: ElementId| other.name(id).unwrap_or_default();
        let Some(wanted) = args.get("views") else {
            let names: Vec<_> = all.iter().map(|id| name(*id)).collect();
            return Ok(json!({"can_be_inserted": names}));
        };
        let wanted = wanted.as_array().ok_or("\"views\" must be a list")?;
        let find = |n: &Json| {
            let n = n.as_str().unwrap_or_default();
            let found = all.iter().find(|id| name(**id) == n);
            found.copied().ok_or(format!("it has no view called {n:?}"))
        };
        let wanted = wanted.iter().map(find).collect::<Result<Vec<_>, _>>()?;
        let mut made = vec![];
        let done = project.doc.transact("Views from File", |t| {
            made = t.bring_views(&other, &wanted)?;
            Ok(())
        });
        done.map_err(|e| e.to_string())?;
        project.refresh();
        let views = made.into_iter().map(|id| {
            let name = project.doc.name(id).unwrap_or_default();
            json!({"view": id.number(), "name": name})
        });
        Ok(json!({"inserted": views.collect::<Vec<_>>()}))
    }

    /// Copies kinds of thing, such as types and materials, from another project,
    /// or without any kinds says what there are and how they differ.
    fn copy_standards(&mut self, args: &Args<'_>) -> Outcome {
        use paramaxis_core::Standard;
        let project = self.project()?;
        let path = PathBuf::from(args.text("path")?);
        let wrong = |e: String| format!("{}: {e}", path.display());
        if !has_extension(&path, "paramaxis") {
            return Err(wrong("it is not a .paramaxis project".into()));
        }
        let text = fs::read_to_string(&path).map_err(|e| wrong(e.to_string()))?;
        let other = Document::from_file(&text).map_err(|e| wrong(e.to_string()))?;
        let said = |c: &paramaxis_core::Copied| json!({"new": c.new, "different": c.different, "cannot_be_copied": c.left});
        let Some(wanted) = args.get("kinds") else {
            let found = project.doc.compare_standards(&other).into_iter();
            let found = found.filter(|(_, c)| !c.is_empty());
            let kinds = found.map(|(kind, c)| json!({"kind": kind.name(), "names": said(&c)}));
            return Ok(json!({"can_be_copied": kinds.collect::<Vec<_>>()}));
        };
        let wanted = wanted.as_array().ok_or("\"kinds\" must be a list")?;
        let find = |n: &Json| {
            let n = n.as_str().unwrap_or_default().trim();
            let found = Standard::all().find(|k| k.name().eq_ignore_ascii_case(n));
            found.ok_or_else(|| {
                let names: Vec<_> = Standard::all().map(|k| format!("{:?}", k.name())).collect();
                format!("there is no kind {n:?}. There are: {}", names.join(", "))
            })
        };
        let kinds = wanted
            .iter()
            .map(find)
            .collect::<Result<BTreeSet<_>, _>>()?;
        let overwrite = args.flag("overwrite")?;
        let mut copied = paramaxis_core::Copied::default();
        let done = project.doc.transact("Transfer Project Standards", |t| {
            copied = t.copy_standards(&other, &kinds, overwrite)?;
            Ok(())
        });
        done.map_err(|e| e.to_string())?;
        project.refresh();
        Ok(json!({"copied": said(&copied), "overwritten": overwrite}))
    }

    /// Refuses to leave changes behind unless told to.
    fn leave(&self, args: &Args<'_>) -> Result<(), String> {
        let changed = self.project.as_ref();
        let changed = changed.is_some_and(|p| p.doc.state() != p.saved);
        match changed && !args.flag("discard_changes")? {
            true => Err("the open project has unsaved changes: save it, or set \
                         discard_changes if the user agrees to lose them"
                .into()),
            false => Ok(()),
        }
    }

    /// Opens a project or an IFC file. Gives anything to know about the latter.
    pub fn open(&mut self, path: &str) -> Result<Vec<String>, String> {
        let path = PathBuf::from(path);
        let wrong = |e: String| format!("{}: {e}", path.display());
        let bytes = fs::read(&path).map_err(|e| wrong(e.to_string()))?;
        if has_extension(&path, "ifc") {
            let imported = read_ifc(&String::from_utf8_lossy(&bytes)).map_err(wrong)?;
            let mut doc = imported.doc;
            doc.transact("Create project", starter::furnish)
                .map_err(|e| wrong(e.to_string()))?;
            doc.clear_history();
            let mut project = Project::new(doc);
            // It has not been saved as a project yet.
            project.saved = u64::MAX;
            self.project = Some(project);
            return Ok(imported.notes);
        }
        let text = String::from_utf8(bytes).map_err(|_| wrong("it is not a project".into()))?;
        let mut doc = Document::from_file(&text).map_err(|e| wrong(e.to_string()))?;
        let problems = paramaxis_exchange::read_links(&mut doc, Some(&path));
        if doc.levels().is_empty() {
            return Err(wrong("it has no levels".into()));
        }
        let mut project = Project::new(doc);
        project.written = written(&path);
        project.path = Some(path);
        self.project = Some(project);
        Ok(problems)
    }

    fn save(&mut self, args: &Args<'_>) -> Outcome {
        let overwrite = args.flag("overwrite")?;
        let given = args.optional("path")?.map(PathBuf::from);
        let project = self.project()?;
        let path = given.or_else(|| project.path.clone());
        let path = path.ok_or("say where to save it, with path")?;
        if !has_extension(&path, "paramaxis") {
            return Err("projects are saved as .paramaxis files".into());
        }
        if !overwrite && path.exists() {
            if project.path.as_ref() != Some(&path) {
                return Err(already_there(&path));
            }
            if written(&path) != project.written {
                return Err(
                    "something else has saved this file since it was opened. Saving now \
                     would lose that: open it again, save under another name, or set \
                     overwrite if the user agrees"
                        .into(),
                );
            }
        }
        write(&path, project.doc.to_file().as_bytes())?;
        project.saved = project.doc.state();
        project.written = written(&path);
        project.path = Some(path.clone());
        Ok(json!({"saved": path.display().to_string()}))
    }

    fn export(&mut self, args: &Args<'_>, energy: bool) -> Outcome {
        let path = PathBuf::from(args.text("path")?);
        let overwrite = args.flag("overwrite")?;
        let project = self.project()?;
        if energy && !has_extension(&path, "xml") && !has_extension(&path, "gbxml") {
            return Err("energy models are saved as .xml or .gbxml files".into());
        }
        if !energy && !has_extension(&path, "ifc") {
            return Err("IFC models are saved as .ifc files".into());
        }
        if path.exists() && !overwrite {
            return Err(already_there(&path));
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let mut edited = None;
        let text = match energy {
            true => {
                let settings = project.doc.energy();
                let model = project.doc.energy_model(&project.model, &settings);
                if model.spaces.is_empty() {
                    return Err("there are no enclosed rooms to make an energy model from".into());
                }
                write_gbxml(&project.doc, &model, &settings, &name)
            }
            false => {
                let when = timestamp(SystemTime::now());
                let doc = &project.doc;
                let demolition = args.flag("demolished")?;
                let phases = doc.phases();
                let phase = match args.optional("phase")? {
                    None => phases.last().copied(),
                    Some(name) => {
                        let named = |p: &&ElementId| {
                            doc.name(**p).is_ok_and(|n| n.eq_ignore_ascii_case(name))
                        };
                        let found = phases.iter().find(named).copied();
                        Some(found.ok_or_else(|| {
                            let all = phases.iter().filter_map(|p| doc.name(*p).ok());
                            let all: Vec<_> = all.collect();
                            format!("there is no phase {name:?}. There are: {}", all.join(", "))
                        })?)
                    }
                };
                let moment = phase.map(|phase| Moment {
                    phase,
                    demolition,
                    options: Default::default(),
                });
                let model = BuildingModel::at(doc, moment);
                edited = left_out(doc, &model);
                write_ifc(doc, &model, &name, &when)
            }
        };
        let newer = project.doc.goes_back_newer().filter(|_| !energy);
        write(&path, text.as_bytes())?;
        let mut done = json!({"exported": path.display().to_string()});
        let mut lost = project.doc.project().received.map_or(vec![], |r| r.lost);
        lost.extend(edited);
        if !energy && !lost.is_empty() {
            done["not_as_it_came"] = lost.into();
        }
        if let Some(was) = newer {
            done["note"] = format!("this project came from {was}, and goes back as IFC4").into();
        }
        Ok(done)
    }
}

fn failure(id: &Json, code: i32, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

/// What each tool is for and what it takes.
fn tools() -> Vec<Json> {
    let tool = |name: &str, about: &str, reads: bool, properties: Json, required: &[&str]| {
        json!({
            "name": name,
            "description": about,
            "inputSchema": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": reads, "openWorldHint": false},
        })
    };
    let text = |about: &str| json!({"type": "string", "description": about});
    let flag = |about: &str| json!({"type": "boolean", "description": about});
    let count = |about: &str| json!({"type": "integer", "minimum": 0, "description": about});
    let number = |about: &str| json!({"type": "number", "description": about});
    let discard = flag("Lose any unsaved changes to the project now open. Ask the user first.");
    let overwrite = flag("Replace a file that is already there. Ask the user first.");
    vec![
        tool(
            "new_project",
            "Starts an empty project with two levels, 3 m apart, and the usual door and \
             window types. Returns its overview.",
            false,
            json!({"discard_changes": discard}),
            &[],
        ),
        tool(
            "open_project",
            "Opens a .paramaxis project, or an .ifc file as a new project. Returns its overview.",
            false,
            json!({"path": text("Full path of the file."), "discard_changes": discard}),
            &["path"],
        ),
        tool(
            "insert_views",
            "Copies drafting views, legends and schedules from another .paramaxis project into \
             the open one, with the types that they need. Without views it only says which \
             there are.",
            false,
            json!({
                "path": text("Full path of the other project."),
                "views": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "The names of those to copy.",
                },
            }),
            &["path"],
        ),
        tool(
            "copy_standards",
            "Copies whole kinds of thing from another .paramaxis project into the open one, \
             such as \"Materials\" or \"Types: Walls\", with what they need. Those here by \
             the same name stay as they are unless overwrite is set. Without kinds it only \
             says which there are and what is new or different.",
            false,
            json!({
                "path": text("Full path of the other project."),
                "kinds": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "The names of the kinds to copy, as listed without them.",
                },
                "overwrite": flag("Make those of the same name like the other project's."),
            }),
            &["path"],
        ),
        tool(
            "save_project",
            "Writes the project to disk as a .paramaxis file.",
            false,
            json!({
                "path": text("Full path to save to. Where it was opened from, if left out."),
                "overwrite": overwrite,
            }),
            &[],
        ),
        tool(
            "export_ifc",
            "Writes the model as an IFC4 file for other BIM programs, as it is at the end \
             or in an earlier phase.",
            false,
            json!({
                "path": text("Full path, ending in .ifc."),
                "overwrite": overwrite,
                "phase": text("The name of the phase to write it in. The last, if not given."),
                "demolished": {
                    "type": "boolean",
                    "description": "Include what is taken down during that phase.",
                },
            }),
            &["path"],
        ),
        tool(
            "export_gbxml",
            "Writes an energy model of the enclosed rooms as gbXML 6.01, for energy analysis \
             programs.",
            false,
            json!({"path": text("Full path, ending in .xml or .gbxml."), "overwrite": overwrite}),
            &["path"],
        ),
        tool(
            "overview",
            "Describes the open project: levels with their elevations, how many elements \
             there are of each category, its schedules, the families that can be loaded, and \
             whether there are unsaved changes.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "export_pdf",
            "Writes sheets as a PDF, one to a page at their true size.",
            false,
            json!({
                "path": text("Full path, ending in .pdf."),
                "overwrite": overwrite,
                "sheets": {
                    "type": "array", "items": {"type": ["string", "integer"]},
                    "description": "Such as \"A101\", in the order wanted. All if left out.",
                },
            }),
            &["path"],
        ),
        tool(
            "list_views",
            "The plans, sections, elevations, 3D views and schedules, the sheets with what is \
             on them, and the revisions. Also how far the walls reach, to work out what fits: \
             a building 20 m wide is 200 mm on paper at 1:100.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "list_elements",
            "Lists elements, each with its type, level and where it is in plan. Narrow it \
             down by category, level, type or area.",
            true,
            json!({
                "category": text("Such as Walls, Doors, Rooms or Furniture."),
                "level": args::id_schema("A level, by number or name."),
                "type": args::id_schema("A type, by number."),
                "within": {
                    "type": "array", "minItems": 2, "maxItems": 2,
                    "items": args::point_schema(""),
                    "description": "Opposite corners of a rectangle in plan, to find only \
                                    what is in it.",
                },
                "offset": count("How many to skip."),
                "limit": count("The most to return. 100 if left out, and at most 1000."),
            }),
            &[],
        ),
        tool(
            "get_elements",
            "Everything about some elements or types: all their parameters, which of those \
             can be set, and their geometry.",
            true,
            json!({"ids": {
                "type": "array", "items": {"type": "integer"}, "minItems": 1, "maxItems": 100,
                "description": "Numbers of elements or types.",
            }}),
            &["ids"],
        ),
        tool(
            "list_types",
            "Lists the types that elements can be, with their sizes or layers. Look here \
             before placing doors, windows or components.",
            true,
            json!({"category": text("Only those in one category.")}),
            &[],
        ),
        tool(
            "get_schedule",
            "The rows of a schedule, such as a door or room schedule, as shown in the app.",
            true,
            json!({"name": text("What the schedule is called.")}),
            &["name"],
        ),
        tool(
            "check_model",
            "Finds things that take up the same space, if given two lists of categories to \
             compare, and always: ducts, pipes and the like that lead nowhere, electrical \
             devices without a circuit, and circuits that are overloaded.",
            true,
            json!({
                "any_of": {"type": "array", "items": {"type": "string"},
                           "description": "Categories, such as Walls."},
                "with_any_of": {"type": "array", "items": {"type": "string"},
                                "description": "Categories, such as Ducts."},
                "limit": count("How many of each to list. 100 if left out."),
            }),
            &[],
        ),
        tool(
            "get_room_loads",
            "Indicative only. A steady-state estimate of the heating and cooling that each enclosed room needs, \
             in watts, with areas in square metres. For early sizing only. Types with a number \
             parameter called U-Value use that. Anything left out is as the project has it.",
            true,
            json!({
                "winter_outside": number("In °C, as are the next three."),
                "winter_inside": number(""),
                "summer_outside": number(""),
                "summer_inside": number(""),
                "air_changes": number("An hour."),
                "gains": number("People and equipment, in W/m²."),
                "wall_u": number("In W/m²K, as are the next four."),
                "window_u": number(""),
                "door_u": number(""),
                "roof_u": number(""),
                "floor_u": number("Of floors on the ground."),
            }),
            &[],
        ),
        tool(
            "get_energy",
            "Indicative only. An estimate of the heating and cooling that the enclosed rooms need in a year, in \
             kWh by month, by the monthly method of ISO 13790. For comparing early designs, \
             not for showing that rules are met. set_energy_settings, an operation of edit, \
             changes what it assumes.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "analyse_structure",
            "Indicative only, not a structural design. Linear elastic forces, stresses and movements in the beams, columns, braces, trusses \
             and beam systems, under each combination of load cases. Dead counts their own \
             weight. Steel I and hollow sections are checked by EN 1993-1-1, and solid concrete \
             beams and columns that have reinforcement by EN 1992-1-1, and rectangular timber by EN 1995-1-1, and end, fin and base plates by EN 1993-1-8, \
             with the UK annexes: \
             a strength_used share over 1 fails. For early sizing only, and an engineer must confirm it. Each answer says so in \"indicative\", \
             which should be passed on with any of its numbers.",
            true,
            json!({
                "beams_pinned": flag("Beams turn freely at their ends. True if left out."),
                "feet_fixed": flag("Columns cannot turn at their feet. True if left out."),
                "grade": text("Of steel: S275 or S355. S355 if left out."),
                "concrete": text("C25/30, C30/37, C35/45 or C40/50. C30/37 if left out."),
                "timber": text("C16, C24 or GL24h. C24 if left out."),
                "beams_restrained": flag("Floors stop beams twisting."),
            }),
            &[],
        ),
        tool(
            "get_flows",
            "Flow in litres a second and pressure lost in pascals along each system of ducts \
             and pressurised pipes. Equipment with a Flow parameter takes that much; equipment \
             without one drives the system. Says what is wrong where it cannot be worked out.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "edit",
            "Changes the model. Operations run in order as one step that can be undone: if \
             any fails, none of them happen. Give an operation \"as\": \"name\" to use what \
             it made in later ones, as \"$name\". Anything that takes a level also takes the \
             level's name. Returns the numbers of what each operation made.",
            false,
            json!({
                "name": text("What the whole change is, for the undo list, such as 'Add porch'."),
                "operations": {"type": "array", "minItems": 1, "items": edit::schema()},
                "dry_run": flag("Only check that it would work, and change nothing."),
            }),
            &["name", "operations"],
        ),
        tool(
            "get_picture",
            "A picture of the project, to see what has been made. Without a view it is the \
             person's 3D view, from where their camera is, in their visual style. With one it \
             is that view or sheet as it is drawn on paper.",
            true,
            json!({
                "width": {"type": "integer", "minimum": 200, "maximum": 1920,
                    "description": "How wide, in pixels: 1280 if left out. The 3D view is 16 \
                        by 9; a view or sheet is as high as its shape needs."},
                "view": {"type": ["string", "integer"],
                    "description": "A view or sheet, as list_views gives it: the number of a \
                        plan, section, schedule or saved 3D view, the name of a level for its \
                        floor plan, an elevation such as \"North\", \"3D\", \"Keynotes\", or \
                        a sheet's number."},
            }),
            &[],
        ),
        tool(
            "get_selection",
            "The numbers of the elements that the person has selected in the app.",
            true,
            json!({}),
            &[],
        ),
        tool(
            "select_elements",
            "Selects elements in the app in place of what is selected, to show them to the \
             person.",
            true,
            json!({"ids": {"type": "array", "items": {"type": "integer"},
                "description": "Their numbers. None to select nothing."}}),
            &["ids"],
        ),
        tool(
            "undo",
            "Takes back the latest changes made since the project was opened.",
            false,
            json!({"count": count("How many steps. One if left out.")}),
            &[],
        ),
        tool(
            "redo",
            "Puts back changes that were undone.",
            false,
            json!({"count": count("How many steps. One if left out.")}),
            &[],
        ),
    ]
}

/// Names that operations gave to what they made.
type Names = BTreeMap<String, Vec<paramaxis_core::ElementId>>;
