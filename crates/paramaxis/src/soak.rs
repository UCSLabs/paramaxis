//! Long runs on large projects of different kinds, to find what goes wrong
//! with use rather than with any one test. They take minutes, so are left
//! out unless asked for:
//! `cargo test --release -p paramaxis soak -- --ignored --nocapture`

use std::path::Path;
use std::time::Instant;

use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, Line2, Point2, Result, Transaction,
};
use paramaxis_mcp::Server;
use serde_json::{Value as Json, json};

use crate::sample;

/// A small, repeatable source of choices.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        self.0 >> 33
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (self.next() % 10_000) as f64 / 10_000.0 * (high - low)
    }
}

fn timed<T>(what: &str, run: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let done = run();
    println!(
        "{what:<44} {:>9.1} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    done
}

fn call(server: &mut Server, tool: &str, arguments: Json) -> std::result::Result<Json, String> {
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments},
    });
    let answer = server.handle(&request.to_string()).expect("it answers");
    let answer: Json = serde_json::from_str(&answer).expect("it is JSON");
    let text = answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    match answer["result"]["isError"].as_bool() {
        Some(false) => Ok(serde_json::from_str(text).unwrap_or(Json::Null)),
        Some(true) => Err(text.into()),
        None => Err(answer["error"]["message"]
            .as_str()
            .unwrap_or("no answer")
            .into()),
    }
}

fn of(doc: &Document, category: Category) -> Vec<ElementId> {
    let types = doc.types_in(category).into_iter();
    types.flat_map(|t| doc.instances_of(t)).collect()
}

/// Saved and opened again, it is the same.
fn round_trip(doc: &Document) {
    let text = doc.to_file();
    let again = Document::from_file(&text).expect("what was saved opens");
    assert!(again.same_contents(doc), "saving and opening changed it");
}

/// Everything that an assistant can ask of a project, with how long it takes.
fn every_question(server: &mut Server, folder: &Path, name: &str) {
    for tool in [
        "overview",
        "list_views",
        "check_model",
        "get_room_loads",
        "get_flows",
    ] {
        let answer = timed(&format!("{name}: {tool}"), || call(server, tool, json!({})));
        if let Err(problem) = answer {
            println!("  said: {problem}");
        }
    }
    let _ = timed(&format!("{name}: get_energy"), || {
        call(server, "get_energy", json!({}))
    });
    let _ = timed(&format!("{name}: analyse_structure"), || {
        call(server, "analyse_structure", json!({}))
    });
    let listed = call(
        server,
        "list_elements",
        json!({"category": "Walls", "limit": 5}),
    );
    listed.expect("walls are listed");
    let views = call(server, "list_views", json!({})).unwrap_or_default();
    for schedule in views["schedules"].as_array().into_iter().flatten() {
        let named = schedule["name"].as_str().unwrap_or_default().to_string();
        let got = timed(&format!("{name}: schedule {named}"), || {
            call(server, "get_schedule", json!({"name": named}))
        });
        got.expect("each schedule can be read");
    }
    let ifc = folder.join(format!("{name}.ifc"));
    timed(&format!("{name}: export_ifc"), || {
        call(
            server,
            "export_ifc",
            json!({"path": ifc, "overwrite": true}),
        )
    })
    .expect("it exports to IFC");
    // Sheets are drawn by the app, so it alone offers PDFs.
    let back = timed(&format!("{name}: IFC opened again"), || {
        let mut other = Server::default();
        call(&mut other, "open_project", json!({"path": ifc}))?;
        call(&mut other, "overview", json!({}))
    });
    let back = back.expect("its IFC opens");
    println!("  back from IFC: {}", back["elements"]);
}

/// Changes picked at random, undone and redone, with the project saved and
/// opened again and its model made afresh now and then.
fn random_changes(doc: &mut Document, dice: &mut Dice, count: usize, name: &str) {
    let started = Instant::now();
    let (mut done, mut refused) = (0, 0);
    for step in 0..count {
        let walls = of(doc, Category::Walls);
        let levels = doc.levels();
        let pick = dice.below(8);
        let changed: Result<()> = match pick {
            0 | 1 if !walls.is_empty() => {
                let wall = walls[dice.below(walls.len())];
                let line = doc.wall_geometry(wall).map(|g| g.location_line);
                let (dx, dy) = (dice.between(-600.0, 600.0), dice.between(-600.0, 600.0));
                line.and_then(|l| {
                    let moved = Line2::new(
                        Point2::new(l.start.x + dx, l.start.y + dy),
                        Point2::new(l.end.x + dx, l.end.y + dy),
                    );
                    doc.transact("Move wall", |t| t.set_wall_line(wall, moved))
                })
            }
            2 if !walls.is_empty() => {
                let wall = walls[dice.below(walls.len())];
                doc.transact("Delete", |t| t.delete(wall).map(drop))
            }
            3 if !walls.is_empty() => {
                let wall = walls[dice.below(walls.len())];
                doc.transact("Flip", |t| t.flip_wall(wall))
            }
            4 if levels.len() > 1 => {
                let level = levels[1 + dice.below(levels.len() - 1)];
                let z = doc.elevation(level).unwrap_or_default();
                let by = dice.between(-200.0, 200.0);
                doc.transact("Move level", |t| t.move_level(level, z + by))
            }
            5 => {
                let level = levels[dice.below(levels.len())];
                let at = Point2::new(dice.between(0.0, 20_000.0), dice.between(0.0, 12_000.0));
                doc.transact("Room", |t: &mut Transaction<'_>| {
                    t.create_room(level, at).map(drop)
                })
            }
            6 => {
                doc.undo(1 + dice.below(3));
                Ok(())
            }
            _ => {
                doc.redo(1 + dice.below(2));
                Ok(())
            }
        };
        match changed {
            Ok(()) => done += 1,
            Err(_) => refused += 1,
        }
        if step % 50 == 49 {
            round_trip(doc);
            let model = BuildingModel::new(doc);
            assert!(model.walls().len() <= of(doc, Category::Walls).len());
        }
    }
    let each = started.elapsed().as_secs_f64() * 1000.0 / count as f64;
    println!(
        "{name}: {count} random changes, {done} done and {refused} refused, {each:.1} ms each"
    );
}

fn soak(name: &str, mut doc: Document, changes: usize, folder: &Path) {
    println!("--- {name}");
    timed(&format!("{name}: model"), || BuildingModel::new(&doc));
    let text = timed(&format!("{name}: saved"), || doc.to_file());
    println!("  {:.1} MB", text.len() as f64 / 1e6);
    let opened = timed(&format!("{name}: opened"), || {
        Document::from_file(&text).unwrap()
    });
    assert!(opened.same_contents(&doc));
    let path = folder.join(format!("{name}.paramaxis"));
    std::fs::write(&path, &text).unwrap();
    let mut server = Server::default();
    call(&mut server, "open_project", json!({"path": path})).expect("it opens");
    every_question(&mut server, folder, name);
    let mut dice = Dice(name.len() as u64 * 7919);
    random_changes(&mut doc, &mut dice, changes, name);
}

#[test]
#[ignore = "takes minutes"]
fn soak_large_and_varied_projects() {
    let folder = std::env::temp_dir().join(format!("paramaxis-soak-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    soak(
        "starter",
        paramaxis_core::starter::house().unwrap(),
        400,
        &folder,
    );
    soak("offices", sample::building(6).unwrap(), 200, &folder);
    soak("tower", sample::building(20).unwrap(), 60, &folder);
    soak("walls only", sample::floors(20).unwrap(), 100, &folder);
    let _ = std::fs::remove_dir_all(&folder);
}
