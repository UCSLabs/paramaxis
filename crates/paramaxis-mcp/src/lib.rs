//! An MCP server for Paramaxis projects. Everything it changes goes through
//! named transactions, so all of a change happens or none does, and any can
//! be undone.

mod args;
mod edit;
mod read;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use paramaxis_core::{BuildingModel, Document, starter};
use paramaxis_exchange::{read_ifc, timestamp, write_ifc};
use serde_json::{Value as Json, json};

use args::Args;

/// Versions of the protocol that this can speak, the latest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "\
Reads and edits building models. Start with open_project or new_project, then \
overview. Lengths and coordinates are in millimetres, x east, y north and z up; \
areas are in m², volumes in m³ and angles in degrees, anticlockwise from east. \
Elements are known by number. All changes go through edit, which takes a list of \
operations and does all of them or none. Nothing is written to disk until \
save_project or export_ifc. The desktop app does not see changes until the file \
is saved and opened there again.";

type Outcome = Result<Json, String>;

struct Project {
    doc: Document,
    model: BuildingModel,
    path: Option<PathBuf>,
    /// When the file was last written, as of opening or saving it.
    written: Option<SystemTime>,
    saved: u64,
}

impl Project {
    fn new(doc: Document) -> Self {
        Self {
            model: BuildingModel::new(&doc),
            saved: doc.state(),
            doc,
            path: None,
            written: None,
        }
    }

    fn refresh(&mut self) {
        let changes = self.doc.take_changes();
        self.model.update(&self.doc, Some(&changes));
    }
}

/// One session, with at most one project open.
#[derive(Default)]
pub struct Server {
    project: Option<Project>,
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn written(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Replaces a file in one step, so that a failure leaves the old one whole.
fn write(path: &Path, text: &str) -> Result<(), String> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    let done = fs::File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())?;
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
                    "instructions": INSTRUCTIONS,
                })
            }
            "ping" => json!({}),
            "tools/list" => json!({"tools": tools()}),
            "tools/call" => {
                let name = parameters["name"].as_str().unwrap_or_default();
                if !tools().iter().any(|t| t["name"] == name) {
                    return Some(failure(id, -32602, &format!("there is no tool {name:?}")));
                }
                let given = parameters.get("arguments").unwrap_or(&Json::Null);
                let (text, wrong) = match self.call(name, given) {
                    Ok(result) => (result.to_string(), false),
                    Err(problem) => (problem, true),
                };
                json!({"content": [{"type": "text", "text": text}], "isError": wrong})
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
            "save_project" => self.save(&args),
            "export_ifc" => self.export(&args),
            "overview" => read::overview(self.project()?),
            "list_elements" => read::list(self.project()?, &args),
            "get_elements" => read::get(self.project()?, &args),
            "list_types" => read::types(self.project()?, &args),
            "get_schedule" => read::schedule(self.project()?, &args),
            "check_model" => read::check(self.project()?, &args),
            "get_room_loads" => read::loads(self.project()?, &args),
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
                return Err(format!(
                    "{} is already there: set overwrite if the user agrees to replace it",
                    path.display()
                ));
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
        write(&path, &project.doc.to_file())?;
        project.saved = project.doc.state();
        project.written = written(&path);
        project.path = Some(path.clone());
        Ok(json!({"saved": path.display().to_string()}))
    }

    fn export(&mut self, args: &Args<'_>) -> Outcome {
        let path = PathBuf::from(args.text("path")?);
        let overwrite = args.flag("overwrite")?;
        let project = self.project()?;
        if !has_extension(&path, "ifc") {
            return Err("IFC models are saved as .ifc files".into());
        }
        if path.exists() && !overwrite {
            return Err(format!(
                "{} is already there: set overwrite if the user agrees to replace it",
                path.display()
            ));
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let when = timestamp(SystemTime::now());
        write(
            &path,
            &write_ifc(&project.doc, &project.model, &name, &when),
        )?;
        Ok(json!({"exported": path.display().to_string()}))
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
            "Writes the whole model as an IFC4 file for other BIM programs.",
            false,
            json!({"path": text("Full path, ending in .ifc."), "overwrite": overwrite}),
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
            "A steady-state estimate of the heating and cooling that each enclosed room needs, \
             in watts, with areas in square metres. For early sizing only. Types with a number \
             parameter called U-Value use that. Anything left out has a usual value.",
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
            "analyse_structure",
            "Linear elastic forces, stresses and movements in the beams, columns, braces, trusses \
             and beam systems, under each combination of load cases. Dead counts their own \
             weight. Steel I and hollow sections are checked by EN 1993-1-1, and solid concrete \
             beams and columns that have reinforcement by EN 1992-1-1, and rectangular timber by EN 1995-1-1, and end, fin and base plates by EN 1993-1-8, \
             with the UK annexes: \
             a strength_used share over 1 fails. For early sizing only, and an engineer must confirm it.",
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
