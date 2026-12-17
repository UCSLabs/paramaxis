//! The command line, and the way in for AI assistants.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use paramaxis_mcp::Server;
use paramaxis_mcp::live::{self, Bridge};
use serde_json::{Value as Json, json};

const HELP: &str = "\
Paramaxis on the command line

  paramaxis-cli info FILE                 What is in a project
  paramaxis-cli check FILE                Services that clash with structure or lead
                                          nowhere. Fails if there are any
  paramaxis-cli export FILE OUT           Writes the model for other programs, as .ifc,
                                          or its energy model as .xml (gbXML)
  paramaxis-cli convert IN.ifc OUT.paramaxis
  paramaxis-cli edit FILE OPERATIONS.json [--save OUT] [--dry-run]
                                          Makes a list of changes, or none of them
  paramaxis-cli call TOOL [JSON] [--file FILE]
                                          Uses any tool that assistants have
  paramaxis-cli tools [TOOL]              Lists them, or what one takes
  paramaxis-cli mcp [FILE] [--alone]      Serves them to an assistant (MCP)
  paramaxis-cli notices                   The licences of what this is built with
  paramaxis-cli --version                 Which version this is

FILE is a .paramaxis project or an .ifc model. Without one, call works on the
project that is open in the app, as mcp does if the app is open to assistants:
choose Assistant, under Collaborate. With --alone, or a FILE, mcp needs no app.

Answers are JSON. Nothing is replaced unless you say --overwrite.
";

/// What was typed: words, and options that start with two dashes.
struct Typed {
    words: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

impl Typed {
    fn read(all: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut typed = Self {
            words: vec![],
            options: vec![],
        };
        let mut all = all.peekable();
        while let Some(word) = all.next() {
            let Some(name) = word.strip_prefix("--") else {
                typed.words.push(word);
                continue;
            };
            let value = match name {
                "save" | "file" => Some(
                    all.next()
                        .ok_or_else(|| format!("--{name} needs a file after it"))?,
                ),
                "overwrite" | "dry-run" | "alone" | "help" | "version" => None,
                _ => return Err(format!("there is no option --{name}")),
            };
            typed.options.push((name.into(), value));
        }
        Ok(typed)
    }

    fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        let mut found = self.options.iter().filter(|(n, _)| n == name);
        found.next()?.1.as_deref()
    }

    /// The word in a place after the command.
    fn word(&self, i: usize, what: &str) -> Result<&str, String> {
        let word = self.words.get(i);
        word.map(String::as_str).ok_or(format!("say {what}"))
    }
}

/// Uses a tool, wherever it is.
fn call(
    mut ask: impl FnMut(&str) -> Result<Option<String>, String>,
    tool: &str,
    given: &Json,
) -> Result<Json, String> {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": tool, "arguments": given}});
    let answer = ask(&message.to_string())?.ok_or("there was no answer")?;
    let answer: Json = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
    if let Some(error) = answer["error"]["message"].as_str() {
        return Err(error.into());
    }
    let text = answer["result"]["content"][0]["text"].as_str();
    let text = text.unwrap_or_default();
    match answer["result"]["isError"] == true {
        true => Err(text.into()),
        false => Ok(serde_json::from_str(text).unwrap_or_else(|_| text.into())),
    }
}

fn on(server: &mut Server, tool: &str, given: &Json) -> Result<Json, String> {
    call(|line| Ok(server.handle(line)), tool, given)
}

/// Opens a file, saying anything there is to know about it.
fn open(path: &str) -> Result<Server, String> {
    let mut server = Server::default();
    for note in server.open(path)? {
        eprintln!("note: {note}");
    }
    Ok(server)
}

/// As tools want it: not from wherever this happens to be run.
fn full(path: &str) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.into());
    full.to_string_lossy().into_owned()
}

fn bridge() -> Result<Bridge, String> {
    let folder = live::folder().ok_or("there is nowhere to find the app's key")?;
    Bridge::connect(&folder)
}

fn show(out: &Json) -> Result<(), String> {
    let text = serde_json::to_string_pretty(out).unwrap_or_default();
    // Whatever was reading may have had enough.
    let _ = writeln!(io::stdout(), "{text}");
    Ok(())
}

fn run(typed: &Typed) -> Result<(), String> {
    let overwrite = typed.has("overwrite");
    match typed.words.first().map(String::as_str) {
        _ if typed.has("help") => print!("{HELP}"),
        _ if typed.has("version") => println!(
            "Paramaxis {}, file format {}",
            env!("CARGO_PKG_VERSION"),
            paramaxis_core::FORMAT_VERSION
        ),
        None | Some("help") => print!("{HELP}"),
        Some("info") => {
            let mut server = open(typed.word(1, "which file")?)?;
            show(&on(&mut server, "overview", &json!({}))?)?;
        }
        Some("check") => {
            let mut server = open(typed.word(1, "which file")?)?;
            let given = json!({
                "any_of": ["Structural Framing", "Structural Columns"],
                "with_any_of": ["Ducts", "Pipes", "Cable Trays", "Conduits"],
            });
            let found = on(&mut server, "check_model", &given)?;
            show(&found)?;
            let counts = ["clashes_found", "services_found"].map(|k| found[k].as_u64());
            let count: u64 = counts.into_iter().flatten().sum();
            if count > 0 {
                return Err(format!("{count} things to look at"));
            }
        }
        Some("export") => {
            let mut server = open(typed.word(1, "which file")?)?;
            let path = full(typed.word(2, "where to write it")?);
            let given = json!({"path": path, "overwrite": overwrite});
            let extension = Path::new(&path).extension().unwrap_or_default();
            let tool = match extension.eq_ignore_ascii_case("xml")
                || extension.eq_ignore_ascii_case("gbxml")
            {
                true => "export_gbxml",
                false => "export_ifc",
            };
            show(&on(&mut server, tool, &given)?)?;
        }
        Some("convert") => {
            let mut server = open(typed.word(1, "which file")?)?;
            let path = full(typed.word(2, "where to write it")?);
            let given = json!({"path": path, "overwrite": overwrite});
            show(&on(&mut server, "save_project", &given)?)?;
        }
        Some("edit") => {
            let file = typed.word(1, "which file")?;
            let list = typed.word(2, "which file has the operations")?;
            let text = match list {
                "-" => io::read_to_string(io::stdin()),
                path => std::fs::read_to_string(path),
            };
            let text = text.map_err(|e| format!("{list}: {e}"))?;
            let given: Json = serde_json::from_str(&text).map_err(|e| format!("{list}: {e}"))?;
            // Either the operations alone, or with a name for the change.
            let mut given = match given {
                Json::Array(_) => json!({"name": "Command Line", "operations": given}),
                other => other,
            };
            let dry = typed.has("dry-run");
            if dry {
                given["dry_run"] = true.into();
            }
            let mut server = open(file)?;
            let done = on(&mut server, "edit", &given)?;
            if !dry {
                let same = typed.value("save").is_none();
                let to = full(typed.value("save").unwrap_or(file));
                let is_project = Path::new(file)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("paramaxis"));
                if same && !is_project {
                    return Err("say where to save it, with --save".into());
                }
                let given = json!({"path": to, "overwrite": same || overwrite});
                on(&mut server, "save_project", &given)?;
            }
            show(&done)?;
        }
        Some("notices") => {
            // Whoever reads it may stop early.
            let _ = io::stdout().write_all(paramaxis_core::notices::ALL.as_bytes());
        }
        Some("call") => {
            let tool = typed.word(1, "which tool")?;
            let given = typed.words.get(2).map_or("{}", String::as_str);
            let given: Json = serde_json::from_str(given).map_err(|e| format!("{given}: {e}"))?;
            let found = match typed.value("file") {
                Some(file) => on(&mut open(file)?, tool, &given)?,
                None => {
                    let mut bridge = bridge()?;
                    call(
                        |line| bridge.ask(line).map_err(|e| e.to_string()),
                        tool,
                        &given,
                    )?
                }
            };
            show(&found)?;
        }
        Some("tools") => {
            let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
            let answer = Server::default().handle(&list.to_string());
            let answer: Json =
                serde_json::from_str(&answer.unwrap_or_default()).map_err(|e| e.to_string())?;
            let tools = answer["result"]["tools"].as_array().cloned();
            let tools = tools.unwrap_or_default();
            if let Some(name) = typed.words.get(1) {
                let tool = tools.iter().find(|t| t["name"] == *name);
                show(tool.ok_or(format!("there is no tool {name:?}"))?)?;
            } else {
                for tool in &tools {
                    let about = tool["description"].as_str().unwrap_or_default();
                    let about = about.split(". ").next().unwrap_or_default();
                    let name = tool["name"].as_str().unwrap_or_default();
                    println!("{name:<20} {}", about.trim_end_matches('.'));
                }
            }
        }
        Some("mcp") => serve(typed)?,
        Some(other) => return Err(format!("there is no command {other:?}. Try --help")),
    }
    Ok(())
}

/// What answers an assistant.
enum Speaker {
    App(Bridge),
    Alone(Box<Server>),
}

/// Reads requests on standard input, one to a line, and answers on standard
/// output, until there are no more.
fn serve(typed: &Typed) -> Result<(), String> {
    let mut speaker = match typed.words.get(1) {
        Some(file) => Speaker::Alone(Box::new(open(file)?)),
        None if typed.has("alone") => Speaker::Alone(Box::default()),
        None => match bridge() {
            Ok(bridge) => Speaker::App(bridge),
            Err(_) => {
                eprintln!("The app is not open to assistants, so this works without it.");
                Speaker::Alone(Box::default())
            }
        },
    };
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().split(b'\n') {
        let line = line.map_err(|e| e.to_string())?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let line = String::from_utf8_lossy(&line);
        let answer = match &mut speaker {
            Speaker::Alone(server) => server.handle(&line),
            Speaker::App(bridge) => match bridge.ask(line.trim()) {
                Ok(answer) => answer,
                Err(problem) => {
                    // It may have been done, so it is not asked again. The next
                    // one can go to the app if it has been opened again.
                    if let Ok(again) = self::bridge() {
                        *bridge = again;
                    }
                    lost(&line, &problem.to_string())
                }
            },
        };
        if let Some(answer) = answer {
            let said = writeln!(out, "{answer}").and_then(|()| out.flush());
            said.map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// The answer when the app has gone before giving one.
fn lost(line: &str, problem: &str) -> Option<String> {
    let message: Json = serde_json::from_str(line).ok()?;
    let id = message.get("id")?;
    let why = format!("the app was lost before it answered, and may have done it: {problem}");
    let error = json!({"code": -32603, "message": why});
    Some(json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string())
}

fn main() -> ExitCode {
    let done = Typed::read(std::env::args().skip(1)).and_then(|typed| run(&typed));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}
