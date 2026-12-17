//! The program itself, as it is run from a terminal.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::{Value as Json, json};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = format!("paramaxis-cli-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    fn run(&self, words: &[&str]) -> Output {
        self.run_with(words, "")
    }

    /// Somewhere of its own for keys too, so that no app that is open is found.
    fn run_with(&self, words: &[&str], input: &str) -> Output {
        let mut run = Command::new(env!("CARGO_BIN_EXE_paramaxis-cli"))
            .args(words)
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("APPDATA", &self.0)
            .env("XDG_CONFIG_HOME", &self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // It may be finished before it has read anything.
        let _ = run.stdin.take().unwrap().write_all(input.as_bytes());
        run.wait_with_output().unwrap()
    }

    fn json(&self, words: &[&str]) -> Json {
        let out = self.run(words);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{words:?}: {said}");
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn refused(&self, words: &[&str]) -> String {
        let out = self.run(words);
        assert!(!out.status.success(), "{words:?}");
        String::from_utf8_lossy(&out.stderr).into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_project_is_made_and_changed_without_the_app() {
    let f = Folder::new("edit");
    let file = f.0.join("House.paramaxis");
    let doc = paramaxis_core::starter::empty().unwrap();
    let level = doc.levels()[0].number();
    std::fs::write(&file, doc.to_file()).unwrap();
    let walls = json!([{"op": "create_walls", "level": level, "height": 3000,
        "points": [[0, 0], [5000, 0], [5000, 4000]]}]);
    std::fs::write(f.0.join("walls.json"), walls.to_string()).unwrap();

    let before = std::fs::read(&file).unwrap();
    f.json(&["edit", "House.paramaxis", "walls.json", "--dry-run"]);
    assert_eq!(std::fs::read(&file).unwrap(), before, "only tried");
    let done = f.json(&["edit", "House.paramaxis", "walls.json"]);
    assert_eq!(done["results"][0]["ids"].as_array().unwrap().len(), 2);
    let asked = json!({"category": "Walls"}).to_string();
    let list = f.json(&["call", "list_elements", &asked, "--file", "House.paramaxis"]);
    assert_eq!(list["elements"].as_array().unwrap().len(), 2);
    assert_eq!(f.json(&["check", "House.paramaxis"])["services_found"], 0);

    // Out as IFC, and back in as a project.
    f.json(&["export", "House.paramaxis", "House.ifc"]);
    let again = f.refused(&["export", "House.paramaxis", "House.ifc"]);
    assert!(again.contains("already there"), "{again}");
    f.json(&["export", "House.paramaxis", "House.ifc", "--overwrite"]);
    f.json(&["convert", "House.ifc", "Back.paramaxis"]);
    f.json(&["info", "Back.paramaxis"]);
}

#[test]
fn mistakes_are_explained() {
    let f = Folder::new("wrong");
    assert!(f.refused(&["fly"]).contains("no command"));
    assert!(f.refused(&["info"]).contains("which file"));
    assert!(
        f.refused(&["info", "nothing.paramaxis"])
            .contains("nothing.paramaxis")
    );
    assert!(f.refused(&["info", "--wings"]).contains("--wings"));
    assert!(f.refused(&["tools", "fly"]).contains("fly"));
    let closed = f.refused(&["call", "overview"]);
    assert!(closed.contains("not open to assistants"), "{closed}");
    let help = f.run(&[]);
    assert!(help.status.success() && help.stdout.starts_with(b"Paramaxis"));
    let tools = f.run(&["tools"]);
    assert!(String::from_utf8_lossy(&tools.stdout).contains("analyse_structure"));
    let version = f.run(&["--version"]);
    let said = String::from_utf8_lossy(&version.stdout);
    assert!(said.starts_with(&format!(
        "Paramaxis {}, file format",
        env!("CARGO_PKG_VERSION")
    )));
}

#[test]
fn it_serves_assistants_with_no_app() {
    let f = Folder::new("mcp");
    let ask = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "new_project", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}),
    ];
    let lines: String = ask.iter().map(|a| format!("{a}\n")).collect();
    let out = f.run_with(&["mcp"], &lines);
    let said = String::from_utf8(out.stdout).unwrap();
    let ids: Vec<Json> = said
        .lines()
        .map(|l| serde_json::from_str::<Json>(l).unwrap()["id"].clone())
        .collect();
    assert_eq!(ids, [1, 2]);
    assert!(out.status.success());
}

#[cfg(unix)]
#[test]
fn it_speaks_for_assistants_to_the_app() {
    use paramaxis_mcp::live;
    let f = Folder::new("bridge");
    let keys = match cfg!(target_os = "macos") {
        true => f.0.join("Library/Application Support/Paramaxis"),
        false => f.0.join("paramaxis"),
    };
    // As the app would, over a project of its own.
    let open = std::sync::Mutex::new(paramaxis_mcp::Server::default());
    let listener = live::listen(&keys, move |call| {
        let answer = open.lock().unwrap().handle(&call.line);
        call.answer(answer);
        true
    })
    .unwrap();
    let made = f.json(&["call", "new_project"]);
    assert!(!made["levels"].as_array().unwrap().is_empty());
    // What was made by one is there for the next.
    let seen = f.json(&["call", "overview"]);
    assert_eq!(seen["levels"], made["levels"]);
    let ping = "{\"jsonrpc\": \"2.0\", \"id\": 5, \"method\": \"ping\"}\n";
    let out = f.run_with(&["mcp"], ping);
    let said: Json = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(said["id"], 5);
    drop(listener);
}
