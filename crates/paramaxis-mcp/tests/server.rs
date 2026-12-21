use paramaxis_mcp::Server;
use serde_json::{Value as Json, json};

/// Calls a tool, as a client would.
fn call(server: &mut Server, tool: &str, arguments: Json) -> Result<Json, String> {
    let request = json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": tool, "arguments": arguments},
    });
    let answer = server.handle(&request.to_string()).unwrap();
    assert!(!answer.contains('\n'), "one message to a line");
    let answer: Json = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["id"], 7);
    let text = answer["result"]["content"][0]["text"].as_str().unwrap();
    match answer["result"]["isError"].as_bool().unwrap() {
        true => Err(text.into()),
        false => Ok(serde_json::from_str(text).unwrap()),
    }
}

fn edit(server: &mut Server, operations: Json) -> Result<Json, String> {
    let given = json!({"name": "Test", "operations": operations});
    call(server, "edit", given)
}

fn opened() -> Server {
    let mut server = Server::default();
    call(&mut server, "new_project", json!({})).unwrap();
    server
}

/// The first type in a category whose name contains something.
fn type_like(server: &mut Server, category: &str, part: &str) -> Json {
    let types = call(server, "list_types", json!({"category": category})).unwrap();
    let mut types = types["types"].as_array().unwrap().iter();
    let like = |t: &&Json| {
        let says = |key: &str| t[key].as_str().unwrap().contains(part);
        says("family") || says("name")
    };
    types.find(like).unwrap()["id"].clone()
}

#[test]
fn the_protocol_is_spoken() {
    let mut server = Server::default();
    let mut ask = |text: &str| -> Option<Json> {
        let answer = server.handle(text)?;
        Some(serde_json::from_str(&answer).unwrap())
    };
    let hello = |version: &str| {
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": version, "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"},
        }})
        .to_string()
    };
    let answer = ask(&hello("2025-03-26")).unwrap();
    assert_eq!(answer["result"]["protocolVersion"], "2025-03-26");
    let answer = ask(&hello("1999-01-01")).unwrap();
    assert_eq!(answer["result"]["protocolVersion"], "2025-11-25");
    assert!(answer["result"]["capabilities"]["tools"].is_object());

    let ready = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    assert_eq!(ask(ready), None);
    let ping = ask(r#"{"jsonrpc":"2.0","id":"a","method":"ping"}"#).unwrap();
    assert_eq!((&ping["id"], &ping["result"]), (&json!("a"), &json!({})));
    assert_eq!(ask("{nonsense").unwrap()["error"]["code"], -32700);
    let unknown = ask(r#"{"jsonrpc":"2.0","id":1,"method":"fly"}"#).unwrap();
    assert_eq!(unknown["error"]["code"], -32601);
    let unknown = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"fly"}}"#;
    assert_eq!(ask(unknown).unwrap()["error"]["code"], -32602);

    let list = ask(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).unwrap();
    for tool in list["result"]["tools"].as_array().unwrap() {
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        assert!(tool["description"].as_str().unwrap().len() > 20);
    }
}

#[test]
fn a_small_house_can_be_built() {
    let mut server = opened();
    let door = type_like(&mut server, "Doors", "Single");
    let window = type_like(&mut server, "Windows", "Fixed");
    let wall = type_like(&mut server, "Walls", "Generic");
    let result = edit(
        &mut server,
        json!([
            {"op": "create_type", "from": wall, "name": "Brick and block", "as": "outside",
             "layers": [{"thickness": 100, "material": "Brick"}, {"thickness": 200},
                        {"thickness": 12.5, "material": "Plaster"}]},
            {"op": "create_walls", "level": "L1", "type": "$outside", "as": "walls", "closed": true,
             "points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]]},
            {"op": "create_walls", "level": "L1", "points": [[4000, 0], [4000, 6000]], "as": "middle"},
            {"op": "create_openings", "wall": "$middle", "type": door, "at": [[4100, 3000]]},
            {"op": "create_slab", "category": "Floors", "level": "L1",
             "outline": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]]},
            {"op": "create_slab", "category": "Roofs", "level": "L2", "as": "roof",
             "outline": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]],
             "slopes": [30, null, 30, null]},
            {"op": "attach_walls", "walls": "$walls", "to": "$roof"},
            {"op": "attach_walls", "walls": "$walls", "to": "$roof", "base": false},
            {"op": "create_all_rooms", "level": "L1", "as": "rooms"},
            {"op": "set_parameter", "ids": "$rooms", "parameter": "department", "value": "Home"},
            {"op": "load_family", "name": "Desk", "as": "desk"},
            {"op": "place_components", "type": "$desk", "level": "L1",
             "at": [[1500, 1500], [6000, 1500]], "rotation": 90},
        ]),
    )
    .unwrap();
    assert_eq!(result["results"][1]["ids"].as_array().unwrap().len(), 4);
    assert_eq!(result["results"][8]["ids"].as_array().unwrap().len(), 2);

    // A dormer on it, which is then taken away again.
    let before = call(&mut server, "overview", json!({})).unwrap()["elements"].clone();
    let dormer = edit(
        &mut server,
        json!([
            {"op": "create_slab", "category": "Roofs", "level": "L2", "as": "small", "offset": 1000,
             "outline": [[2000, 0], [5000, 0], [5000, 2900], [2000, 2900]],
             "slopes": [null, 15, null, 15]},
            {"op": "create_walls", "level": "L1", "height": 5000, "as": "sides",
             "points": [[2300, 2500], [2300, 300], [4700, 300], [4700, 2500]]},
            {"op": "create_dormer", "main": result["results"][5]["ids"][0], "small": "$small"},
            {"op": "join_roof", "roof": "$small"},
        ]),
    )
    .unwrap();
    assert_eq!(dormer["results"][2]["ids"].as_array().unwrap().len(), 1);
    let made: Vec<_> = (0..3)
        .flat_map(|i| dormer["results"][i]["ids"].as_array().unwrap().clone())
        .collect();
    edit(&mut server, json!([{"op": "delete", "ids": made}])).unwrap();
    let after = call(&mut server, "overview", json!({})).unwrap()["elements"].clone();
    assert_eq!(before, after);

    let south = result["results"][1]["ids"][3].clone();
    edit(
        &mut server,
        json!([{"op": "create_openings", "wall": south, "type": window, "at": [[2000, 0], [6000, 0]]}]),
    )
    .unwrap();
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["elements"]["Walls"], 5);
    assert_eq!(overview["elements"]["Windows"], 2);
    assert_eq!(overview["unsaved_changes"], true);

    let found = call(&mut server, "get_elements", json!({"ids": [south]})).unwrap();
    let found = &found["elements"][0];
    assert_eq!(found["geometry"]["openings"].as_array().unwrap().len(), 2);
    assert_eq!(found["type"]["name"], "Brick and block");
    let length = found["parameters"].as_array().unwrap().iter();
    let length = length.clone().find(|p| p["name"] == "Length").unwrap();
    assert_eq!(
        (&length["value"], &length["unit"]),
        (&json!(8000), &json!("mm"))
    );
    assert_eq!(length["can_set"], false);

    let half = json!({"category": "Furniture", "within": [[0, 0], [4000, 6000]]});
    assert_eq!(
        call(&mut server, "list_elements", half).unwrap()["total"],
        1
    );
    let on = json!({"level": "L2"});
    assert_eq!(call(&mut server, "list_elements", on).unwrap()["total"], 1);

    let rooms = call(
        &mut server,
        "get_schedule",
        json!({"name": "room schedule"}),
    )
    .unwrap();
    assert_eq!(
        rooms["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["cells"].is_array())
            .count(),
        2
    );

    // All of the first edit is one step.
    call(&mut server, "undo", json!({"count": 4})).unwrap();
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["elements"]["Walls"], Json::Null);
    let redone = call(&mut server, "redo", json!({"count": 9})).unwrap();
    assert_eq!(redone["steps"], 4);
}

#[test]
fn curtain_walls_and_railings_are_laid_out() {
    let mut server = opened();
    let kind = type_like(&mut server, "Walls", "Curtain");
    let plain = type_like(&mut server, "Walls", "Generic");
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "type": kind, "height": 3000,
             "points": [[0, 0], [5000, 0]], "as": "glazed"},
            {"op": "set_curtain_grid", "wall": "$glazed", "upright": [3000, 1200], "level": [2100]},
            {"op": "set_curtain_panel", "wall": "$glazed", "at": [100, 100], "panel": "Solid"},
            {"op": "set_curtain_panel", "wall": "$glazed", "at": [2000, 100], "panel": "wall",
             "type": plain},
            {"op": "create_slab", "category": "Floors", "level": "L2", "as": "floor",
             "outline": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]]},
            {"op": "create_railing", "level": "L1", "path": [[0, 0], [5000, 0]], "on": "$floor"},
        ]),
    )
    .unwrap();
    let wall = made["results"][0]["ids"][0].clone();
    let get = |server: &mut Server| {
        let found = call(server, "get_elements", json!({"ids": [wall.clone()]})).unwrap();
        found["elements"][0]["geometry"]["curtain_grid"].clone()
    };
    let grid = get(&mut server);
    assert_eq!(grid["upright"], json!([1200, 3000]));
    assert_eq!(grid["level"], json!([2100]));
    assert_eq!(grid["by_hand"], true);
    assert_eq!(grid["not_glass"][1]["type"], plain);
    let close = json!([{"op": "set_curtain_grid", "wall": wall, "upright": [1200, 1210]}]);
    assert!(edit(&mut server, close).is_err());
    let back = json!([{"op": "set_curtain_grid", "wall": wall}]);
    edit(&mut server, back).unwrap();
    assert_eq!(get(&mut server)["by_hand"], false);
}

#[test]
fn linked_arrays_change_their_number() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "points": [[0, 0], [5000, 0]], "as": "wall"},
            {"op": "array", "ids": "$wall", "count": 3, "by": [0, 1000], "linked": true},
        ]),
    )
    .unwrap();
    let last = made["results"][1]["ids"][1].clone();
    let walls = |server: &mut Server| {
        let list = call(server, "list_elements", json!({"category": "Walls"})).unwrap();
        list["total"].as_u64().unwrap()
    };
    assert_eq!(walls(&mut server), 3);
    let more = json!([{"op": "set_array_count", "id": last, "count": 6}]);
    edit(&mut server, more).unwrap();
    assert_eq!(walls(&mut server), 6);
    let fewer = json!([{"op": "set_array_count", "id": last, "count": 1}]);
    assert!(edit(&mut server, fewer).is_err());
}

#[test]
fn an_edit_happens_entirely_or_not_at_all() {
    let mut server = opened();
    let walls =
        json!({"op": "create_walls", "level": "L1", "points": [[0, 0], [5000, 0]], "as": "w"});
    let count = |server: &mut Server| {
        let list = call(server, "list_elements", json!({"category": "Walls"})).unwrap();
        list["total"].as_u64().unwrap()
    };
    let fails = |server: &mut Server, next: Json, says: &str| {
        let problem = edit(server, json!([walls, next])).unwrap_err();
        assert!(problem.contains("nothing was changed"), "{problem}");
        assert!(problem.contains(says), "{problem}");
    };
    for (next, says) in [
        (json!({"op": "fly"}), "no such operation"),
        (
            json!({"op": "delete", "ids": [999_999]}),
            "no element 999999",
        ),
        (json!({"op": "delete"}), "\"ids\" is missing"),
        (json!({"op": "delete", "ids": "$v"}), "$name"),
        (json!({"op": "move", "ids": "$w", "by": [1]}), "[x, y]"),
        (
            json!({"op": "move", "ids": "$w", "by": [1, 2], "up": 3}),
            "\"up\"",
        ),
        (
            json!({"op": "create_room", "level": "Attic", "at": [0, 0]}),
            "L1, L2",
        ),
        (
            json!({"op": "create_openings", "wall": "$w", "type": "$w", "at": [[0, 0]]}),
            "not a type",
        ),
        (
            json!({"op": "create_hole", "wall": "$w", "at": [0, 9000], "width": 900, "height": 900}),
            "away",
        ),
        (
            json!({"op": "set_parameter", "ids": "$w", "parameter": "Colour", "value": 1}),
            "Mark",
        ),
        (
            json!({"op": "set_parameter", "ids": "$w", "parameter": "Length", "value": 1}),
            "read",
        ),
        (
            json!({"op": "create_walls", "level": "L1", "points": [[0, 0], [0, 0]]}),
            "operation 2",
        ),
        // Only found out once it is all put together.
        (
            json!({"op": "create_hole", "wall": "$w", "at": [0, 0], "width": 900, "height": 900}),
            "size",
        ),
        (json!(5), "object"),
    ] {
        fails(&mut server, next, says);
        assert_eq!(count(&mut server), 0);
    }
    let dry = json!({"name": "Try", "operations": [walls], "dry_run": true});
    assert_eq!(call(&mut server, "edit", dry).unwrap()["would_work"], true);
    assert_eq!(count(&mut server), 0);
    edit(&mut server, json!([walls])).unwrap();
    assert_eq!(count(&mut server), 1);
}

#[test]
fn things_are_demolished_and_grouped() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "as": "w", "closed": true,
             "points": [[0, 0], [0, 3000], [3000, 3000], [3000, 0]]},
            {"op": "create_group", "name": "Cell", "ids": "$w", "as": "g"},
            {"op": "place_group", "group": "$g", "level": "L1", "at": [9000, 1500]},
            {"op": "create_phase", "name": "Survey"},
        ]),
    )
    .unwrap();
    let wall = made["results"][0]["ids"][0].clone();
    let set = |parameter: &str, phase: &str| json!({"op": "set_parameter", "ids": [wall], "parameter": parameter, "value": phase});
    let backwards = json!([set("Phase Demolished", "survey")]);
    assert!(
        edit(&mut server, backwards)
            .unwrap_err()
            .contains("before it is built")
    );
    let wrong = json!([set("Phase Created", "Tomorrow")]);
    assert!(
        edit(&mut server, wrong)
            .unwrap_err()
            .contains("New Construction")
    );
    let right = [
        set("Phase Created", "Existing"),
        set("Phase Demolished", "New Construction"),
    ];
    edit(&mut server, json!(right)).unwrap();
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["phases"].as_array().unwrap().len(), 3);
    assert_eq!(overview["groups"].as_array().unwrap().len(), 2);
    assert_eq!(overview["elements"]["Walls"], 8);
    let schedule = call(
        &mut server,
        "get_schedule",
        json!({"name": "Wall Schedule"}),
    )
    .unwrap();
    let listed = schedule["rows"].as_array().unwrap().iter();
    assert_eq!(listed.filter(|r| r["cells"].is_array()).count(), 7);
}

#[test]
fn materials_are_given_a_look() {
    let mut server = opened();
    let look = |surface: &str, colour: Json| json!([{"op": "set_material", "name": "Cedar", "surface": surface, "colour": colour}]);
    let wrong = edit(&mut server, look("Fur", json!([1, 2, 3])));
    assert!(wrong.unwrap_err().contains("Fur"));
    let wrong = edit(&mut server, look("Boards", json!([1, 2, 300])));
    assert!(wrong.unwrap_err().contains("255"));
    edit(&mut server, look("Boards", json!([170, 110, 70]))).unwrap();
    edit(
        &mut server,
        json!([{"op": "set_material", "name": "cedar", "manufacturer": "Mill"}]),
    )
    .unwrap();
    let overview = call(&mut server, "overview", json!({})).unwrap();
    let all = overview["materials"].as_array().unwrap();
    let cedar: Vec<_> = all.iter().filter(|m| m["name"] == "Cedar").collect();
    assert_eq!(cedar.len(), 1);
    assert_eq!(cedar[0]["surface"], "Boards");
    assert_eq!(cedar[0]["colour"], json!([170, 110, 70]));

    let grid = |name: &str, spacing: f64| {
        json!([
            {"op": "set_pattern", "name": name, "angle": 0, "spacing": spacing, "across": 300, "real": true},
            {"op": "set_material", "name": "Cedar", "hatch": "tiles 300", "face": "Tiles 600 × 600"},
        ])
    };
    assert!(edit(&mut server, grid("Tiles 300", 0.0)).is_err());
    assert!(edit(&mut server, grid("Diagonal", 300.0)).is_err());
    for spacing in [200.0, 300.0] {
        edit(&mut server, grid("Tiles 300", spacing)).unwrap();
    }
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["patterns"].as_array().unwrap().len(), 1);
    let all = overview["materials"].as_array().unwrap().iter();
    let hatched = all.filter(|m| m["hatch"] == "Tiles 300" && m["face"] == "Tiles 600 × 600");
    let hatched = hatched.count();
    assert_eq!(hatched, 1);
}

#[test]
fn a_frame_can_be_built() {
    let mut server = opened();
    let concrete = type_like(&mut server, "Structural Columns", "Concrete 400");
    let made = edit(
        &mut server,
        json!([
            {"op": "create_beams", "level": "L2", "as": "ring",
             "points": [[0, 0], [6000, 0], [6000, 5000], [0, 5000], [0, 0]]},
            {"op": "create_beam_system", "level": "L2", "at": [3000, 2500], "spacing": 500},
            {"op": "create_structural_columns", "level": "L1", "type": concrete, "as": "posts",
             "at": [[0, 0], [6000, 0], [6000, 5000], [0, 5000]]},
            {"op": "create_rebar", "ids": "$posts"},
            {"op": "create_footings", "level": "L1", "at": [[0, 0], [6000, 0]]},
            {"op": "create_connections", "ids": "$ring"},
        ]),
    )
    .unwrap();
    let ids = |i: usize| made["results"][i]["ids"].as_array().unwrap().len();
    assert_eq!([0, 1, 2, 3, 4, 5].map(ids), [4, 1, 4, 4, 2, 8]);
    let beam = &made["results"][0]["ids"][0];
    let bars = edit(&mut server, json!([{"op": "create_rebar", "ids": [beam]}]));
    assert!(bars.unwrap_err().contains("concrete"));
}

#[test]
fn edges_of_roofs_are_finished() {
    let mut server = opened();
    let board = type_like(&mut server, "Fascias", "Timber 25 x 225");
    let gutter = type_like(&mut server, "Gutters", "Box");
    let made = edit(
        &mut server,
        json!([
            {"op": "create_slab", "category": "Roofs", "level": "L2", "as": "roof",
             "outline": [[0, 0], [6000, 0], [6000, 5000], [0, 5000]]},
            {"op": "create_edging", "ids": "$roof", "type": board},
            {"op": "create_edging", "ids": "$roof", "type": gutter, "at": [[3000, 0]]},
        ]),
    )
    .unwrap();
    assert_eq!(made["results"][2]["ids"].as_array().unwrap().len(), 1);
    let roof = &made["results"][0]["ids"][0];
    let again = json!([{"op": "create_edging", "ids": [roof], "type": board}]);
    assert!(edit(&mut server, again).unwrap_err().contains("already"));
}

#[test]
fn slabs_slope_along_an_arrow() {
    let mut server = opened();
    let outline = json!([[0, 0], [6000, 0], [6000, 5000], [0, 5000]]);
    let made = edit(
        &mut server,
        json!([
            {"op": "create_slab", "category": "Roof Soffits", "level": "L2", "outline": outline,
             "slope_from": [0, 0], "slope_to": [6000, 0], "rise": 300},
        ]),
    );
    assert_eq!(
        made.unwrap()["results"][0]["ids"].as_array().unwrap().len(),
        1
    );
    let half = json!([{"op": "create_slab", "category": "Floors", "level": "L1",
                       "outline": outline, "slope_from": [0, 0]}]);
    assert!(edit(&mut server, half).unwrap_err().contains("slope_to"));
}

#[test]
fn runs_and_landings_are_given_outlines() {
    let mut server = opened();
    let run = |number: u32| {
        json!({"op": "set_stair_run", "id": "$stair", "run": number,
               "outline": [[-900, 0], [500, 0], [500, 2160], [-500, 2160]]})
    };
    let made = edit(
        &mut server,
        json!([
            {"op": "create_stair", "level": "L1", "width": 1000, "height": 3000, "as": "stair",
             "runs": [[[0, 0], [0, 2160]], [[1200, 2160], [1200, 0]]]},
            run(1),
            {"op": "set_stair_landings", "id": "$stair",
             "outlines": [[[-500, 2160], [1700, 2160], [1700, 3600], [-500, 3600]]]},
            {"op": "set_stair_landings", "id": "$stair"},
        ]),
    )
    .unwrap();
    let stair = made["results"][0]["ids"][0].clone();
    let mut far = run(3);
    far["id"] = stair;
    let problem = edit(&mut server, json!([far])).unwrap_err();
    assert!(problem.contains("the last is run 2"), "{problem}");
}

#[test]
fn walls_are_cut_to_a_profile() {
    let mut server = opened();
    let gable = json!([[0, 0], [5000, 0], [5000, 3000], [2500, 4500], [0, 3000]]);
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "points": [[40000, 0], [45000, 0]],
             "height": 3000, "as": "wall"},
            {"op": "set_wall_profile", "id": "$wall", "outline": gable},
        ]),
    )
    .unwrap();
    let wall = made["results"][0]["ids"][0].clone();
    let short = json!([[0, 0], [2000, 0], [2000, 3000], [0, 3000]]);
    let wrong = json!([{"op": "set_wall_profile", "id": wall, "outline": short}]);
    let problem = edit(&mut server, wrong).unwrap_err();
    assert!(problem.contains("one end of the wall"), "{problem}");
    let again = json!([{"op": "set_wall_profile", "id": wall}]);
    edit(&mut server, again).unwrap();
}

#[test]
fn walls_are_given_mouldings() {
    let mut server = opened();
    let skirting = type_like(&mut server, "Wall Sweeps", "Skirting");
    let groove = type_like(&mut server, "Reveals", "Groove");
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "as": "walls", "closed": true,
             "points": [[0, 0], [0, 6000], [8000, 6000], [8000, 0]]},
            {"op": "create_wall_trim", "ids": "$walls", "type": skirting, "interior": true},
            {"op": "create_wall_trim", "ids": "$walls", "type": groove, "height": 2000},
        ]),
    )
    .unwrap();
    for i in [1, 2] {
        assert_eq!(made["results"][i]["ids"].as_array().unwrap().len(), 4);
    }
}

#[test]
fn services_can_be_run() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_runs", "kind": "Duct", "level": "L1", "system": "supply air",
             "points": [[0, 0], [5000, 0], [5000, 0]], "heights": [2700, 2700, 3500], "width": 300},
            {"op": "load_family", "name": "Distribution Board", "as": "board type"},
            {"op": "load_family", "name": "Socket Outlet", "as": "socket type"},
            {"op": "place_components", "type": "$board type", "level": "L1", "at": [[0, 4000]], "as": "board"},
            {"op": "place_components", "type": "$socket type", "level": "L1", "at": [[2000, 4000], [4000, 4000]], "as": "sockets"},
            {"op": "create_circuit", "panel": "$board", "ids": "$sockets"},
        ]),
    )
    .unwrap();
    assert_eq!(made["results"][0]["ids"].as_array().unwrap().len(), 2);
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["circuits"][0]["load_va"], 400);
    let wrong = json!([{"op": "create_runs", "kind": "Pipe", "level": "L1", "system": "Supply Air",
                        "points": [[0, 0], [5000, 0]]}]);
    assert!(edit(&mut server, wrong).unwrap_err().contains("Sanitary"));
}

/// The smallest thing that fits a schema, with ids all the same.
fn example(schema: &Json, id: &Json) -> Json {
    if let Some(only) = schema.get("const") {
        return only.clone();
    }
    let kind = match &schema["type"] {
        Json::Array(kinds) => {
            if kinds[0] == "integer" {
                return id.clone();
            }
            kinds[0].as_str().unwrap()
        }
        kind => kind.as_str().unwrap(),
    };
    match kind {
        "string" => json!("Floors"),
        "number" => json!(1000),
        "boolean" => json!(true),
        "array" => {
            let count = schema["minItems"].as_u64().unwrap_or(2);
            (0..count).map(|_| example(&schema["items"], id)).collect()
        }
        "object" => {
            let properties = schema["properties"].as_object().unwrap().iter();
            properties
                .map(|(k, v)| (k.clone(), example(v, id)))
                .collect()
        }
        other => panic!("{other}"),
    }
}

#[test]
fn operations_take_what_their_schemas_say() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([{"op": "create_walls", "level": "L1", "points": [[0, 0], [5000, 0]]}]),
    );
    let wall = made.unwrap()["results"][0]["ids"][0].clone();
    let list = server
        .handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .unwrap();
    let list: Json = serde_json::from_str(&list).unwrap();
    let mut tools = list["result"]["tools"].as_array().unwrap().iter();
    let tool = tools.find(|t| t["name"] == "edit").unwrap();
    let kinds = &tool["inputSchema"]["properties"]["operations"]["items"]["anyOf"];
    assert!(kinds.as_array().unwrap().len() > 20);
    for kind in kinds.as_array().unwrap() {
        let operation = example(kind, &wall);
        // These may well fail, but never for being the wrong shape.
        if let Err(problem) = edit(&mut server, json!([operation])) {
            for sign in [
                "must be a",
                "must be made",
                "must be text",
                "is missing",
                "no such",
                "not something",
            ] {
                assert!(!problem.contains(sign), "{operation}: {problem}");
            }
        }
        let _ = call(&mut server, "undo", json!({"count": 9}));
        let _ = call(&mut server, "redo", json!({"count": 1}));
    }
}

struct Folder(std::path::PathBuf);

impl Folder {
    fn path(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn files_are_never_lost_by_accident() {
    let folder = std::env::temp_dir().join(format!("paramaxis-mcp-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let folder = Folder(folder);
    let (house, other) = (
        folder.path("House.paramaxis"),
        folder.path("Other.paramaxis"),
    );
    let mut server = opened();
    let wall = json!([{"op": "create_walls", "level": "L1", "points": [[0, 0], [5000, 0]]}]);
    edit(&mut server, wall.clone()).unwrap();
    assert!(
        call(&mut server, "save_project", json!({}))
            .unwrap_err()
            .contains("where")
    );
    let wrong = json!({"path": folder.path("notes.txt")});
    assert!(call(&mut server, "save_project", wrong).is_err());
    let problem = call(&mut server, "new_project", json!({})).unwrap_err();
    assert!(problem.contains("unsaved"), "{problem}");
    call(&mut server, "save_project", json!({"path": house})).unwrap();
    call(&mut server, "new_project", json!({})).unwrap();

    std::fs::write(&other, "precious").unwrap();
    let problem = call(&mut server, "save_project", json!({"path": other})).unwrap_err();
    assert!(problem.contains("already there"), "{problem}");
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "precious");

    let overview = call(&mut server, "open_project", json!({"path": house})).unwrap();
    assert_eq!(overview["elements"]["Walls"], 1);
    edit(&mut server, wall).unwrap();
    // The app saves the same project meanwhile.
    let text = std::fs::read_to_string(&house).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&house, text).unwrap();
    let problem = call(&mut server, "save_project", json!({})).unwrap_err();
    assert!(problem.contains("something else"), "{problem}");
    call(&mut server, "save_project", json!({"overwrite": true})).unwrap();

    let ifc = folder.path("House.ifc");
    call(&mut server, "export_ifc", json!({"path": ifc})).unwrap();
    assert!(call(&mut server, "export_ifc", json!({"path": ifc})).is_err());
    let before = json!({"path": ifc, "overwrite": true, "phase": "existing"});
    call(&mut server, "export_ifc", before).unwrap();
    assert!(!std::fs::read_to_string(&ifc).unwrap().contains("IFCWALL("));
    let wrong = json!({"path": ifc, "overwrite": true, "phase": "Later"});
    let problem = call(&mut server, "export_ifc", wrong).unwrap_err();
    assert!(problem.contains("New Construction"), "{problem}");
    let again = json!({"path": ifc, "overwrite": true, "demolished": true});
    call(&mut server, "export_ifc", again).unwrap();
    let overview = call(&mut server, "open_project", json!({"path": ifc})).unwrap();
    assert_eq!(overview["elements"]["Walls"], 2);
    assert_eq!(overview["file"], Json::Null);
    assert!(
        call(
            &mut server,
            "open_project",
            json!({"path": other, "discard_changes": true})
        )
        .is_err()
    );
}

#[test]
fn sites_paths_and_clashes() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_terrain", "level": "L1", "outline": [[-5000, -5000], [15000, -5000], [15000, 15000], [-5000, 15000]],
             "points": [[12000, 12000]], "heights": [900]},
            {"op": "create_property_line", "level": "L1", "outline": [[-5000, -5000], [15000, -5000], [15000, 15000]]},
            {"op": "create_walls", "level": "L1", "points": [[0, 0], [8000, 0]]},
            {"op": "create_path_of_travel", "level": "L1", "from": [4000, -2000], "to": [4000, 2000], "as": "path"},
            {"op": "create_runs", "kind": "Duct", "level": "L1", "system": "Supply Air", "points": [[4000, -2000], [4000, 2000]]},
        ]),
    )
    .unwrap();
    assert_eq!(made["results"].as_array().unwrap().len(), 5);
    let args = json!({"any_of": ["Walls"], "with_any_of": ["Ducts", "Pipes"]});
    let found = call(&mut server, "check_model", args).unwrap();
    assert_eq!(found["clashes_found"], 1);
    assert_eq!(found["clashes"][0]["at"], json!([4000, 0]));
    assert_eq!(found["services_found"], 1);
    let wrong = json!({"any_of": ["Wall"], "with_any_of": ["Ducts"]});
    assert!(call(&mut server, "check_model", wrong).is_err());
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["sharing"], Json::Null);
    assert_eq!(overview["elements"]["Topography"], 1);
}

#[test]
fn flows_are_reported() {
    let mut server = opened();
    edit(
        &mut server,
        json!([
            {"op": "load_family", "name": "Ceiling Diffuser", "as": "diffuser"},
            {"op": "place_components", "type": "$diffuser", "level": "L1", "offset": 2600, "at": [[5000, 0]]},
            {"op": "create_runs", "kind": "Duct", "level": "L1", "system": "Supply Air", "points": [[0, 0], [5000, 0]]},
        ]),
    )
    .unwrap();
    let found = call(&mut server, "get_flows", json!({})).unwrap();
    let system = &found["systems"][0];
    assert_eq!(system["problem"], Json::Null, "{found}");
    assert_eq!(system["flow"], 60);
    assert!(system["pressure_lost_pa"].as_f64().unwrap() > 0.0);
}

#[test]
fn room_loads_are_reported() {
    let mut server = opened();
    edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000], [0, 0]]},
            {"op": "create_room", "level": "L1", "at": [3000, 2000]},
        ]),
    )
    .unwrap();
    let mild = call(&mut server, "get_room_loads", json!({"winter_outside": 9})).unwrap();
    let cold = call(&mut server, "get_room_loads", json!({"winter_outside": -3})).unwrap();
    let heating = |v: &Json| v["rooms"][0]["heating_w"].as_f64().unwrap();
    assert!((heating(&cold) / heating(&mild) - 2.0).abs() < 1e-3);
    assert!(
        cold["indicative"]
            .as_str()
            .unwrap()
            .starts_with("Indicative only")
    );
    assert!(call(&mut server, "get_room_loads", json!({"wall_u": -1})).is_err());
}

#[test]
fn structures_are_analysed() {
    let mut server = opened();
    edit(
        &mut server,
        json!([
            {"op": "create_structural_columns", "level": "L1", "at": [[0, 0], [6000, 0]], "height": 3000},
            {"op": "create_beams", "level": "L2", "points": [[0, 0], [6000, 0]], "as": "beam"},
            {"op": "create_load", "ids": "$beam", "case": "Live", "force": 10},
            {"op": "set_combination", "name": "Live only", "factors": "Live"},
        ]),
    )
    .unwrap();
    let found = call(&mut server, "analyse_structure", json!({})).unwrap();
    assert_eq!(found["not_worked_out"], json!([]));
    let said = found["indicative"].as_str().unwrap();
    assert!(said.contains("not a structural design") && said.contains("engineer"));
    let all = found["combinations"].as_array().unwrap();
    let last = all
        .iter()
        .find(|c| c["combination"] == "Live only")
        .unwrap();
    let moments = last["members"].as_array().unwrap().iter();
    let most = moments
        .map(|m| m["moment_knm"].as_f64().unwrap())
        .fold(0.0, f64::max);
    assert!((most - 45.0).abs() < 0.01, "{most}");
}

#[test]
fn energy_is_worked_out_and_exported() {
    let mut server = opened();
    assert!(call(&mut server, "get_energy", json!({})).is_err());
    edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000], [0, 0]]},
            {"op": "create_room", "level": "L1", "at": [3000, 2000]},
        ]),
    )
    .unwrap();
    let before = call(&mut server, "get_energy", json!({})).unwrap();
    assert_eq!(before["months_kwh"].as_array().unwrap().len(), 12);
    assert!(
        before["indicative"]
            .as_str()
            .unwrap()
            .contains("not a simulation")
    );
    let colder = json!([{"op": "set_energy_settings", "temperatures": vec![0; 12]}]);
    edit(&mut server, colder).unwrap();
    let after = call(&mut server, "get_energy", json!({})).unwrap();
    let heating = |v: &Json| v["heating_kwh"].as_f64().unwrap();
    assert!(heating(&after) > heating(&before) && heating(&before) > 0.0);
    let short = json!([{"op": "set_energy_settings", "temperatures": [1, 2]}]);
    assert!(edit(&mut server, short).is_err());
    // How rooms are measured, which makes this one larger.
    let area = |server: &mut _| {
        let rooms = call(server, "list_elements", json!({"category": "Rooms"})).unwrap();
        let id = rooms["elements"][0]["id"].clone();
        let got = call(server, "get_elements", json!({"ids": [id]})).unwrap();
        got.to_string()
    };
    let was = area(&mut server);
    let centre = json!([{"op": "set_room_measurement", "edge": "wall centre"}]);
    edit(&mut server, centre).unwrap();
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["room_measurement"]["edge"], "Wall centre");
    assert_ne!(area(&mut server), was);
    let wrong = json!([{"op": "set_room_measurement", "edge": "outside"}]);
    assert!(
        edit(&mut server, wrong)
            .unwrap_err()
            .contains("Centre of wall core")
    );

    let path = std::env::temp_dir().join(format!("paramaxis-energy-{}.xml", std::process::id()));
    call(&mut server, "export_gbxml", json!({"path": path})).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(text.contains("version=\"6.01\"") && text.contains("SlabOnGrade"));
    assert_eq!(text.matches("surfaceType=\"ExteriorWall\"").count(), 4);
    assert!(call(&mut server, "export_gbxml", json!({"path": "/tmp/a.ifc"})).is_err());
}

#[test]
fn rooflights_are_cut_in_one_roof() {
    let mut server = opened();
    let hole = |y: f64, square: bool| {
        json!([{"op": "create_opening_through", "host": "$roof", "square": square,
                "outline": [[2000, y], [3000, y], [3000, y + 900.0], [2000, y + 900.0]]}])
    };
    let build = |y: f64| {
        let mut all = json!([
            {"op": "create_slab", "category": "Roofs", "level": "L2", "as": "roof",
             "outline": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]],
             "slopes": [30, null, 30, null]},
        ]);
        let more = hole(y, true).as_array().unwrap().clone();
        all.as_array_mut().unwrap().extend(more);
        all
    };
    assert!(
        edit(&mut server, build(2500.0)).is_err(),
        "across the ridge"
    );
    let made = edit(&mut server, build(1000.0)).unwrap();
    assert_eq!(made["results"][1]["ids"].as_array().unwrap().len(), 1);
}

#[test]
fn parts_of_elevations_and_sections_are_enlarged() {
    let mut server = opened();
    let corners = json!([[0, 0], [2000, 2500]]);
    let made = edit(
        &mut server,
        json!([
            {"op": "create_section", "from": [0, 0], "to": [8000, 0], "as": "cut"},
            {"op": "create_callout", "view": "$cut", "name": "Eaves", "corners": corners,
             "as": "eaves"},
            {"op": "create_callout", "view": "South", "name": "Porch", "corners": corners},
            {"op": "create_elevation", "level": "L1", "at": [500, 500], "towards": [900, 500],
             "name": "Kitchen"},
            {"op": "create_sheet", "name": "Details", "as": "sheet"},
            {"op": "place_view", "sheet": "$sheet", "view": "$eaves"},
        ]),
    )
    .unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let sections = views["sections"].as_array().unwrap();
    assert_eq!(
        sections[1]["callout_of"],
        made["results"][0]["ids"][0].clone()
    );
    assert_eq!(sections[2]["callout_of"], "South");
    assert_eq!(sections[1]["crop"], corners);
    assert!(sections[1].get("from").is_none());
    assert_eq!(sections[3]["name"], "Kitchen");
    let sheets = views["sheets"].as_array().unwrap();
    assert_eq!(sheets.last().unwrap()["views"][0]["scale"], 50);
    let scaled = json!({"op": "create_callout", "view": "South", "name": "Door", "scale": 20,
                        "corners": corners});
    let door = edit(&mut server, json!([scaled])).unwrap()["results"][0]["ids"][0].clone();
    edit(
        &mut server,
        json!([{"op": "set_view", "view": "South", "scale": 200}]),
    )
    .unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let mut sections = views["sections"].as_array().unwrap().iter();
    assert_eq!(sections.find(|s| s["view"] == door).unwrap()["scale"], 20);
    let mut elevations = views["elevations"].as_array().unwrap().iter();
    assert_eq!(
        elevations.find(|e| e["view"] == "South").unwrap()["scale"],
        200
    );
}

#[test]
fn a_set_of_drawings_can_be_made() {
    let mut server = opened();
    let door = type_like(&mut server, "Doors", "Single");
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "as": "south", "points": [[8000, 0], [0, 0]]},
            {"op": "create_walls", "level": "L1", "as": "west", "points": [[0, 0], [0, 6000]]},
            {"op": "create_walls", "level": "L1", "as": "east",
             "points": [[0, 6000], [8000, 6000], [8000, 0]]},
            {"op": "create_openings", "wall": "$south", "type": door, "at": [[4000, 0]], "as": "door"},
            {"op": "create_room", "level": "L1", "at": [4000, 3000], "as": "room"},
            {"op": "create_section", "from": [-2000, 3000], "to": [10000, 3000], "as": "cut",
             "name": "Section A"},
            {"op": "set_view", "view": "L1", "scale": 50, "crop": [[-2000, -2000], [10000, 8000]]},
            {"op": "create_callout", "view": "L1", "name": "Door", "scale": 10, "as": "detail",
             "corners": [[3000, -500], [5000, 500]]},
            {"op": "create_text", "view": "L1", "at": [1000, 2000], "text": "Check on site",
             "points_to": [4000, 100], "width": 40},
            {"op": "create_tags", "view": "L1", "ids": ["$door", "$room"], "as": "tags"},
            {"op": "create_dimension", "view": "L1", "ids": ["$west", "$east"], "to": "outside",
             "at": [4000, -1500]},
            {"op": "create_dimension", "view": "L1", "ids": "$door", "at": [4000, -1000]},
            {"op": "create_schedule", "category": "Doors", "name": "Doors on L1", "as": "table"},
            {"op": "create_sheet", "name": "Ground floor", "size": "a2", "drawn_by": "MB",
             "as": "sheet"},
            {"op": "place_view", "sheet": "$sheet", "view": "L1", "at": [200, 250]},
            {"op": "place_view", "sheet": "$sheet", "view": "$cut", "scale": 50, "at": [450, 300]},
            {"op": "place_view", "sheet": "$sheet", "view": "North", "number": "1"},
            {"op": "place_view", "sheet": "$sheet", "view": "$table"},
            {"op": "create_sheet", "name": "Details", "as": "second"},
            {"op": "place_view", "sheet": "$second", "view": "$detail"},
            {"op": "create_revision", "description": "First issue", "date": "14/12/26",
             "sheets": ["$sheet", "$second"]},
        ]),
    )
    .unwrap();
    let made = |i: usize| made["results"][i]["ids"][0].clone();
    assert!(made(9).is_number() && made(11).is_number());

    let views = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(views["walls_reach"], json!([[-100, -100], [8100, 6100]]));
    let sheets = &views["sheets"];
    assert_eq!(
        (&sheets[0]["number"], &sheets[0]["size"]),
        (&json!("A101"), &json!("A2"))
    );
    // The next one is like it.
    assert_eq!(sheets[1]["number"], "A102");
    assert_eq!(
        (&sheets[1]["size"], &sheets[1]["drawn_by"]),
        (&json!("A2"), &json!("MB"))
    );
    for sheet in [&sheets[0], &sheets[1]] {
        let first = json!([{"number": "P01", "date": "14/12/26", "description": "First issue"}]);
        assert_eq!(sheet["revisions"], first);
    }
    let on = |i: usize| sheets[0]["views"][i].clone();
    assert_eq!(
        (&on(0)["at"], &on(0)["number"]),
        (&json!([200, 250]), &json!("3"))
    );
    assert_eq!(on(1)["view"], made(5));
    assert_eq!(on(1)["scale"], 50);
    assert_eq!(
        (&on(2)["view"], &on(2)["number"]),
        (&json!("North"), &json!("1"))
    );
    assert_eq!(on(3)["number"], Json::Null);
    assert_eq!(views["sections"][0]["on_sheet"], "2 / A101");
    assert_eq!(views["sections"][0]["name"], "Section A");
    let plan = views["plans"].as_array().unwrap().iter();
    let plan = plan
        .clone()
        .find(|p| p["name"] == "L1" && p["kind"] == "floor plan")
        .unwrap();
    assert_eq!(plan["scale"], 50);
    assert_eq!(plan["crop"], json!([[-2000, -2000], [10000, 8000]]));

    let note = json!({"op": "create_text", "view": made(13), "at": [20, 20], "text": "As built"});
    edit(&mut server, json!([note])).unwrap();

    // A table can be in parts, each placed by itself.
    let table = views["schedules"].as_array().unwrap().iter();
    let table = table.clone().find(|s| s["name"] == "Doors on L1").unwrap();
    let table = table["view"].clone();
    let half = |nth: u32, x: u32| {
        json!({"op": "place_view", "sheet": made(18), "view": table, "part": [nth, 2],
               "at": [x, 280]})
    };
    edit(&mut server, json!([half(1, 20), half(2, 200)])).unwrap();
    edit(&mut server, json!([half(2, 220)])).unwrap();
    assert!(edit(&mut server, json!([half(3, 20)])).is_err());
    let listed = call(&mut server, "list_views", json!({})).unwrap();
    let parts = listed["sheets"][1]["views"].as_array().unwrap().clone();
    let parts: Vec<_> = parts.iter().filter(|v| v["part"].is_array()).collect();
    assert_eq!(parts.len(), 2);
    assert_eq!(
        (&parts[1]["part"], &parts[1]["at"]),
        (&json!([2, 2]), &json!([220, 280]))
    );
    let off = json!({"op": "remove_view", "sheet": made(18), "view": table});
    edit(&mut server, json!([off])).unwrap();

    // Moving one keeps what is not mentioned, and nothing is tagged twice.
    let (sheet, cut) = (made(13), made(5));
    let again = edit(
        &mut server,
        json!([
            {"op": "place_view", "sheet": sheet, "view": cut, "at": [300, 100]},
            {"op": "remove_view", "sheet": sheet, "view": "north"},
            {"op": "set_sheet", "sheet": sheet, "revisions": [], "number": "X1"},
            {"op": "create_tags", "view": "L1", "ids": made(3)},
        ]),
    );
    assert_eq!(again.unwrap()["results"][3]["ids"], json!([]));
    let arranged = edit(
        &mut server,
        json!([{"op": "arrange_tags", "view": "L1"}, {"op": "arrange_tags", "view": "south"}]),
    );
    let arranged = arranged.unwrap();
    assert_eq!(arranged["results"][0]["ids"].as_array().unwrap().len(), 2);
    assert_eq!(arranged["results"][1]["ids"], json!([]));
    // Symbols go on views and on sheets, and scale bars only on views.
    let signs = edit(
        &mut server,
        json!([
            {"op": "load_family", "name": "Letter in a Circle", "as": "kind"},
            {"op": "place_symbols", "view": "L1", "type": "$kind", "at": [[0, 0], [900, 0]]},
            {"op": "place_symbols", "view": sheet, "type": "$kind", "at": [[50, 50]],
             "rotation": 90},
            {"op": "create_scale_bar", "view": "L1", "at": [0, -2000]},
        ]),
    );
    let signs = signs.unwrap();
    assert_eq!(signs["results"][1]["ids"].as_array().unwrap().len(), 2);
    let bar = json!([{"op": "create_scale_bar", "view": sheet, "at": [0, 0]}]);
    assert!(edit(&mut server, bar).is_err());
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let sheet_now = &views["sheets"][1];
    assert_eq!(sheet_now["number"], "X1");
    assert_eq!(sheet_now["revisions"], json!([]));
    assert_eq!(sheet_now["views"].as_array().unwrap().len(), 3);
    let moved = &sheet_now["views"][1];
    assert_eq!(
        (&moved["at"], &moved["scale"]),
        (&json!([300, 100]), &json!(50))
    );

    for (operation, why) in [
        (
            json!({"op": "place_view", "sheet": made(18), "view": "L1"}),
            "on sheet X1 already",
        ),
        (
            json!({"op": "place_view", "sheet": sheet, "view": "L1", "scale": 20}),
            "set_view",
        ),
        (
            json!({"op": "place_view", "sheet": sheet, "view": "Attic"}),
            "there is no level",
        ),
        (
            json!({"op": "place_view", "sheet": sheet, "view": "$nothing"}),
            "must be",
        ),
        (
            json!({"op": "remove_view", "sheet": sheet, "view": "North"}),
            "not on that sheet",
        ),
        (
            json!({"op": "set_sheet", "sheet": sheet, "number": "A102"}),
            "A102",
        ),
        (
            json!({"op": "set_sheet", "sheet": sheet, "size": "B1"}),
            "A0, A1",
        ),
        (
            json!({"op": "set_sheet", "sheet": sheet, "revisions": [9]}),
            "no revision",
        ),
        (
            json!({"op": "set_sheet", "sheet": sheet, "title_block": "Ours"}),
            "no title block",
        ),
        (
            json!({"op": "set_view", "view": sheet, "scale": 50}),
            "not a plan",
        ),
        (
            json!({"op": "set_view", "view": "L1", "scale": 0.5}),
            "whole number",
        ),
        (
            json!({"op": "create_dimension", "view": "L1", "ids": made(4), "at": [0, 0]}),
            "parallel",
        ),
    ] {
        let problem = edit(&mut server, json!([operation])).unwrap_err();
        assert!(problem.contains(why), "{operation}: {problem}");
    }
    // Only the app draws, so there is no tool for it here.
    let list = server.handle(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let list = list.unwrap();
    assert!(!list.contains("export_pdf"));
    assert!(
        !list.contains("get_picture"),
        "pictures are drawn by the app"
    );
}

#[test]
fn details_are_drawn_on_drafting_views() {
    let mut server = opened();
    let square = json!([[0, 0], [300, 0], [300, 200]]);
    let drawn = json!([
        {"op": "create_drafting_view", "name": "Eaves", "scale": 5, "as": "eaves"},
        {"op": "create_detail_lines", "view": "$eaves", "points": square, "closed": true},
        {"op": "create_text", "view": "$eaves", "at": [0, 250], "text": "Felt"},
        {"op": "create_detail_lines", "view": "South", "points": square, "dashed": true},
        {"op": "create_detail_lines", "view": "L1", "points": square},
        {"op": "create_sheet", "name": "Details", "as": "sheet"},
        {"op": "create_detail_lines", "view": "$sheet", "points": [[10, 10], [60, 10]]},
        {"op": "place_view", "sheet": "$sheet", "view": "$eaves"},
    ]);
    let made = edit(&mut server, drawn).unwrap();
    let view = made["results"][0]["ids"][0].clone();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let drafting = views["drafting_views"].as_array().unwrap();
    assert_eq!(drafting.len(), 1);
    assert_eq!(drafting[0]["view"], view);
    assert_eq!(drafting[0]["scale"], 5);
    let sections = views["sections"].as_array().unwrap();
    assert!(sections.iter().all(|s| s["view"] != view));
    let one = json!([{"op": "create_detail_lines", "view": view, "points": [[0, 0]]}]);
    assert!(edit(&mut server, one).is_err());

    // Others say where to find it.
    let box_ = json!([[0, 0], [900, 600]]);
    let refer = |on: &str, shape: &str, points: &Json| {
        json!([{"op": "create_view_reference", "view": on, "refers_to": view, "shape": shape,
                "points": points}])
    };
    edit(&mut server, refer("South", "callout", &box_)).unwrap();
    edit(&mut server, refer("L1", "section", &box_)).unwrap();
    assert!(edit(&mut server, refer("L1", "star", &box_)).is_err());
    assert!(edit(&mut server, refer("L1", "callout", &json!([[0, 0]]))).is_err());
    let words = json!([{"op": "create_view_reference", "view": "L1", "refers_to": "North",
                        "points": [[500, 500]]}]);
    edit(&mut server, words).unwrap();
}

#[test]
fn legends_show_types() {
    let mut server = opened();
    let types = call(&mut server, "list_types", json!({"category": "Walls"})).unwrap();
    let wall = types["types"][0]["id"].clone();
    let made = json!([
        {"op": "create_legend", "name": "Walls", "scale": 20, "as": "key"},
        {"op": "create_legend_components", "view": "$key", "type": wall,
         "at": [[0, 0], [0, 600]], "seen_from": "front"},
        {"op": "create_sheet", "name": "One", "as": "one"},
        {"op": "create_sheet", "name": "Two", "as": "two"},
        {"op": "place_view", "sheet": "$one", "view": "$key"},
        {"op": "place_view", "sheet": "$two", "view": "$key"},
    ]);
    let made = edit(&mut server, made).unwrap();
    assert_eq!(made["results"][1]["ids"].as_array().unwrap().len(), 2);
    let views = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(views["legends"][0]["name"], "Walls");
    assert_eq!(views["legends"][0]["scale"], 20);
    let wrong = json!([{"op": "create_legend_components", "view": views["legends"][0]["view"],
                        "type": wall, "at": [[0, 0]], "seen_from": "behind"}]);
    assert!(edit(&mut server, wrong).is_err());
}

#[test]
fn views_come_from_other_projects() {
    let folder = std::env::temp_dir().join(format!("paramaxis-views-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let folder = Folder(folder);
    let library = folder.path("Library.paramaxis");
    let mut server = opened();
    let made = json!([
        {"op": "create_drafting_view", "name": "Eaves", "scale": 5, "as": "eaves"},
        {"op": "create_detail_lines", "view": "$eaves", "points": [[0, 0], [300, 0]]},
        {"op": "duplicate_view", "view": "$eaves", "name": "Verge"},
    ]);
    edit(&mut server, made).unwrap();
    call(&mut server, "save_project", json!({"path": library})).unwrap();

    let mut server = opened();
    let there = call(&mut server, "insert_views", json!({"path": library})).unwrap();
    let names = there["can_be_inserted"].as_array().unwrap();
    assert!(["Eaves", "Verge"].iter().all(|n| names.contains(&json!(n))));
    let missing = json!({"path": library, "views": ["Ridge"]});
    assert!(call(&mut server, "insert_views", missing).is_err());
    let both = json!({"path": library, "views": ["Eaves", "Verge"]});
    let made = call(&mut server, "insert_views", both).unwrap();
    assert_eq!(made["inserted"][1]["name"], "Verge");
    let views = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(views["drafting_views"].as_array().unwrap().len(), 2);
    assert_eq!(views["drafting_views"][0]["scale"], 5);
}

#[test]
fn clouds_and_matchlines_are_drawn() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_revision", "description": "Stair moved"},
            {"op": "create_revision_cloud", "view": "L1",
             "points": [[0, 0], [2000, 0], [2000, 1000], [0, 1000]], "as": "cloud"},
            {"op": "create_matchline", "view": "L1", "points": [[5000, -3000], [5000, 9000]],
             "everywhere": true},
        ]),
    )
    .unwrap();
    let cloud = made["results"][1]["ids"][0].clone();
    let line = made["results"][2]["ids"][0].clone();
    let got = call(&mut server, "get_elements", json!({"ids": [cloud, line]})).unwrap();
    let drawn = |i: usize| got["elements"][i]["drawn"].clone();
    assert_eq!(drawn(0), json!({"as": "revision cloud", "revision": 1}));
    assert_eq!(drawn(1), json!({"as": "matchline", "on_every_plan": true}));
    let mut wrong = |op: Json| edit(&mut server, json!([op])).unwrap_err();
    let two = json!({"op": "create_revision_cloud", "view": "L1", "points": [[0, 0], [1, 1]]});
    assert!(wrong(two).contains("three"));
    let none = json!({"op": "create_revision_cloud", "view": "L1", "revision": 9,
                      "points": [[0, 0], [1000, 0], [0, 1000]]});
    assert!(wrong(none).contains("no revision 9"));
}

#[test]
fn sheets_show_guide_grids() {
    let mut server = opened();
    edit(
        &mut server,
        json!([
            {"op": "create_guide_grid", "name": "Columns", "spacing": 50},
            {"op": "create_sheet", "name": "Plans", "guide_grid": "columns"},
        ]),
    )
    .unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(views["sheets"][0]["guide_grid"], "Columns");
    let sheet = views["sheets"][0]["sheet"].clone();
    let mut wrong = |op: Json| edit(&mut server, json!([op])).unwrap_err();
    let missing = json!({"op": "set_sheet", "sheet": sheet, "guide_grid": "Rows"});
    assert!(wrong(missing).contains("Columns"));
    let tight = json!({"op": "create_guide_grid", "name": "Fine", "spacing": 1});
    assert!(wrong(tight).contains("2 to 1000"));
    let twice = json!({"op": "create_guide_grid", "name": "Columns", "spacing": 20});
    assert!(!wrong(twice).is_empty());
    edit(
        &mut server,
        json!([{"op": "set_sheet", "sheet": sheet, "guide_grid": ""}]),
    )
    .unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(views["sheets"][0]["guide_grid"], Json::Null);
}

#[test]
fn floors_and_shafts_follow_walls() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "as": "walls",
             "points": [[0, 0], [6000, 0], [6000, 4000], [0, 4000], [0, 0]]},
        ]),
    )
    .unwrap();
    let walls = &made["results"][0]["ids"];
    // Listed first, the west wall is not what the east edge keeps to.
    let walls: Vec<_> = [3, 0, 1, 2].iter().map(|i| walls[*i].clone()).collect();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_slab", "category": "Floors", "level": "L1", "follow_walls": walls,
             "outline": [[-100, -100], [6100, -100], [6100, 4100], [-100, 4100]], "as": "floor"},
            {"op": "create_shaft", "level": "L1", "top_level": "L2", "follow_walls": walls,
             "outline": [[100, 100], [1000, 100], [1000, 1000], [100, 1000]]},
        ]),
    )
    .unwrap();
    let floor = made["results"][0]["ids"][0].clone();
    let east = walls[2].clone();
    edit(
        &mut server,
        json!([{"op": "move", "ids": [east], "by": [1000, 0]}]),
    )
    .unwrap();
    let got = call(&mut server, "get_elements", json!({"ids": [floor]})).unwrap();
    let text = got["elements"][0]["geometry"].to_string();
    assert!(text.contains("7100") && text.contains("[-100,"), "{text}");
    let away = json!([{"op": "create_slab", "category": "Floors", "level": "L1",
                       "follow_walls": [walls[0]],
                       "outline": [[2000, 2000], [3000, 2500], [2500, 3300]]}]);
    assert!(
        edit(&mut server, away)
            .unwrap_err()
            .contains("no edge runs the same way")
    );
}

#[test]
fn elevations_and_sections_take_tags_and_dimensions() {
    let mut server = opened();
    let door = type_like(&mut server, "Doors", "");
    let project = call(&mut server, "overview", json!({})).unwrap();
    let levels: Vec<_> = project["levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["id"].clone())
        .collect();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_walls", "level": "L1", "as": "south", "points": [[0, 0], [6000, 0]]},
            {"op": "create_walls", "level": "L1", "as": "walls",
             "points": [[6000, 0], [6000, 4000], [0, 4000], [0, 0]]},
            {"op": "create_openings", "wall": "$south", "type": door, "at": [[3000, 0]],
             "as": "door"},
            {"op": "create_section", "from": [-1000, 2000], "to": [7000, 2000], "as": "cut"},
            {"op": "create_tags", "view": "South", "ids": "$door"},
            {"op": "create_dimension", "view": "South", "ids": levels, "at": [-2000, 0]},
            {"op": "create_dimension", "view": "$cut", "ids": "$walls", "to": "sides",
             "at": [0, 3500]},
            {"op": "create_tags", "view": "$cut", "ids": "$door", "offset": [0, 2500]},
        ]),
    )
    .unwrap();
    let made = |i: usize| made["results"][i]["ids"][0].clone();
    let got = call(
        &mut server,
        "get_elements",
        json!({"ids": [made(4), made(5), made(6), made(7)]}),
    )
    .unwrap();
    let got = got["elements"].as_array().unwrap();
    let categories: Vec<_> = got
        .iter()
        .map(|e| e["category"].as_str().unwrap())
        .collect();
    assert_eq!(categories, ["Tags", "Dimensions", "Dimensions", "Tags"]);
    let leader = |e: &Json| e["parameters"][0]["value"].clone();
    assert_eq!(
        (leader(&got[0]), leader(&got[3])),
        (json!(false), json!(true))
    );
    // What is tagged there already is left alone.
    let again = json!([{"op": "create_tags", "view": "South", "ids": made(2)}]);
    assert_eq!(
        edit(&mut server, again).unwrap()["results"][0]["ids"],
        json!([])
    );
    let wrong = |server: &mut Server, op: Json| edit(server, json!([op])).unwrap_err();
    let one = json!({"op": "create_dimension", "view": "South", "ids": [levels[0]],
                     "at": [0, 0]});
    assert!(wrong(&mut server, one).contains("no heights"));
    let bad = json!({"op": "create_dimension", "view": "South", "ids": levels, "to": "tops",
                     "at": [0, 0]});
    assert!(wrong(&mut server, bad).contains("heights or sides"));
    let sheet = edit(&mut server, json!([{"op": "create_sheet", "name": "S"}])).unwrap();
    let sheet = sheet["results"][0]["ids"][0].clone();
    let on_sheet = json!({"op": "create_tags", "view": sheet, "ids": made(2)});
    assert!(wrong(&mut server, on_sheet).contains("plans, elevations and sections"));
}

#[test]
fn standards_come_from_other_projects() {
    let folder = std::env::temp_dir().join(format!("paramaxis-standards-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let folder = Folder(folder);
    let library = folder.path("Library.paramaxis");
    let mut server = opened();
    let made = json!([{"op": "set_material", "name": "Larch"}]);
    edit(&mut server, made).unwrap();
    call(&mut server, "save_project", json!({"path": library})).unwrap();

    let mut server = opened();
    let there = call(&mut server, "copy_standards", json!({"path": library})).unwrap();
    let kinds = there["can_be_copied"].as_array().unwrap();
    let materials = kinds.iter().find(|k| k["kind"] == "Materials").unwrap();
    assert!(
        materials["names"]["new"]
            .as_array()
            .unwrap()
            .contains(&json!("Larch"))
    );
    let wrong = json!({"path": library, "kinds": ["Bricks"]});
    assert!(
        call(&mut server, "copy_standards", wrong)
            .unwrap_err()
            .contains("Materials")
    );
    let copy = json!({"path": library, "kinds": ["materials"]});
    let done = call(&mut server, "copy_standards", copy).unwrap();
    assert!(
        done["copied"]["new"]
            .as_array()
            .unwrap()
            .contains(&json!("Larch"))
    );
    let again = call(&mut server, "copy_standards", json!({"path": library})).unwrap();
    let left = again["can_be_copied"].as_array().unwrap();
    assert!(!left.iter().any(|k| k["kind"] == "Materials"), "{again}");
}

#[test]
fn projects_are_given_parameters() {
    let mut server = opened();
    let add = |name: &str, holds: &str, category: &str| {
        json!([{"op": "add_project_parameter", "name": name, "holds": holds,
                "categories": [category]}])
    };
    assert!(edit(&mut server, add("Zone", "smells", "Walls")).is_err());
    assert!(edit(&mut server, add("Zone", "text", "Tags")).is_err());
    let made = edit(&mut server, add("Zone", "text", "Walls")).unwrap();
    let id = made["results"][0]["ids"][0].clone();
    let change = json!([{"op": "change_project_parameter", "parameter": id,
                         "categories": ["Walls", "Doors"], "group": "Construction"},
                        {"op": "rename", "id": id, "name": "Fire zone"}]);
    edit(&mut server, change).unwrap();
    let seen = call(&mut server, "overview", json!({})).unwrap();
    let seen = &seen["project_parameters"][0];
    assert_eq!(seen["name"], "Fire zone");
    assert_eq!(seen["group"], "Construction");
    assert_eq!(seen["categories"].as_array().unwrap().len(), 2);
    edit(&mut server, json!([{"op": "delete", "ids": [id]}])).unwrap();
    let seen = call(&mut server, "overview", json!({})).unwrap();
    assert!(seen["project_parameters"].as_array().unwrap().is_empty());
}

#[test]
fn schedules_are_made_with_calculations() {
    let mut server = opened();
    let make = |columns: Json| {
        json!([{"op": "create_schedule", "category": "Walls", "name": "Cost",
                "calculated": columns}])
    };
    let bad = json!([{"heading": "Cost", "formula": "Nothing * 2"}]);
    assert!(edit(&mut server, make(bad)).is_err());
    let good = json!([
        {"heading": "Cost", "formula": "Length * 2"},
        {"heading": "Part", "formula": "Cost", "percentage": true},
        {"heading": "Part of type", "formula": "Cost", "of_each": "Type"},
    ]);
    edit(&mut server, make(good)).unwrap();
    let wall = json!([{"op": "create_walls", "level": "L1",
                       "points": [[50000, 0], [51000, 0]]}]);
    edit(&mut server, wall).unwrap();
    let seen = call(&mut server, "get_schedule", json!({"name": "Cost"})).unwrap();
    let headings = seen["headings"].as_array().unwrap();
    let at = headings.iter().position(|h| h == "Part (%)").unwrap();
    let rows = seen["rows"].as_array().unwrap();
    let cells = rows.iter().filter_map(|r| r["cells"][at].as_f64());
    let sum: f64 = cells.sum();
    assert!((sum - 100.0).abs() < 0.1, "{seen}");
}

#[test]
fn reference_planes_can_be_level_or_slope() {
    let mut server = opened();
    let plane = |from: Option<f64>, to: Option<f64>| {
        json!([{"op": "create_reference_plane", "from": [0, 0], "to": [5000, 0],
                "from_height": from, "to_height": to}])
    };
    edit(&mut server, plane(Some(2500.0), Some(4500.0))).unwrap();
    assert!(edit(&mut server, plane(Some(2500.0), None)).is_err());
}

#[test]
fn global_parameters_are_set_and_drive_dimensions() {
    let mut server = opened();
    let made = json!([
        {"op": "set_global_parameter", "name": "Bay", "value": 4000},
        {"op": "set_global_parameter", "name": "Half", "formula": "Bay / 2"},
        {"op": "create_reference_plane", "from": [90000, 0], "to": [90000, 1000], "as": "a"},
        {"op": "create_reference_plane", "from": [91000, 0], "to": [91000, 1000], "as": "b"},
        {"op": "create_dimension", "view": "L1", "ids": ["$a", "$b"], "at": [90000, 500],
         "as": "apart"},
        {"op": "drive_dimension", "dimension": "$apart", "by": "half"},
        {"op": "set_global_parameter", "name": "bay", "value": 5000},
    ]);
    edit(&mut server, made).unwrap();
    let seen = call(&mut server, "overview", json!({})).unwrap();
    let globals = &seen["global_parameters"];
    assert_eq!(globals[1]["value"], 2500);
    assert_eq!(globals[1]["drives"].as_array().unwrap().len(), 1);
    let bad = json!([{"op": "set_global_parameter", "name": "Bay", "value": -1}]);
    assert!(edit(&mut server, bad).is_err());
}

#[test]
fn views_are_given_parameters() {
    let mut server = opened();
    edit(
        &mut server,
        json!([
            {"op": "add_project_parameter", "name": "Stage", "categories": ["Views", "Sheets"]},
            {"op": "create_sheet", "name": "Plans", "as": "sheet"},
            {"op": "set_view_parameter", "view": "$sheet", "parameter": "Stage", "value": "Tender"},
            {"op": "set_view_parameter", "view": "L1", "parameter": "stage", "value": "Planning"},
            {"op": "set_view_parameter", "view": "South", "parameter": "Stage", "value": "Both"},
            {"op": "set_view_parameter", "view": "3D", "parameter": "Stage", "value": "All"},
        ]),
    )
    .unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let sheet = views["sheets"].as_array().unwrap().last().unwrap();
    assert_eq!(sheet["parameters"]["Stage"], "Tender");
    assert_eq!(views["plans"][0]["parameters"]["Stage"], "Planning");
    assert_eq!(views["view_3d"]["parameters"]["Stage"], "All");
    let mut elevations = views["elevations"].as_array().unwrap().iter();
    let south = elevations.find(|e| e["view"] == "South").unwrap();
    assert_eq!(south["parameters"]["Stage"], "Both");
    let cleared = json!([{"op": "set_view_parameter", "view": "South", "parameter": "Stage"}]);
    edit(&mut server, cleared).unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let mut elevations = views["elevations"].as_array().unwrap().iter();
    let south = elevations.find(|e| e["view"] == "South").unwrap();
    assert!(south["parameters"]["Stage"].is_null());
    let wrong = json!([{"op": "set_view_parameter", "view": "L1", "parameter": "Zone",
                        "value": "A"}]);
    let told = edit(&mut server, wrong).unwrap_err();
    assert!(told.contains("They have: Stage"), "{told}");
}

#[test]
fn sheets_can_be_upright() {
    let mut server = opened();
    edit(
        &mut server,
        json!([{"op": "create_sheet", "name": "Plans", "size": "A3 upright"}]),
    )
    .unwrap();
    let views = call(&mut server, "list_views", json!({})).unwrap();
    let sheet = &views["sheets"][0];
    assert_eq!(sheet["size"], "A3 upright");
    assert_eq!(sheet["paper"], json!([297.0, 420.0]));
    let wrong = json!([{"op": "set_sheet", "sheet": sheet["sheet"], "size": "title block"}]);
    let told = edit(&mut server, wrong).unwrap_err();
    assert!(told.contains("no title block"), "{told}");
}

#[test]
fn projects_can_be_put_on_a_survey() {
    let mut server = opened();
    let told = json!([{"op": "set_coordinates", "at": [1000, 0], "east": 531234.5,
                       "north": 180000, "height": 12.25, "true_north": 15, "grid": "EPSG:27700"}]);
    edit(&mut server, told).unwrap();
    edit(
        &mut server,
        json!([{"op": "set_coordinates", "north": 180001}]),
    )
    .unwrap();
    let now = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(now["true_north"], json!(15.0));
    let point = &now["survey_point"];
    assert_eq!(point["at"], json!([1000, 0]));
    assert_eq!(
        (point["east"].as_f64(), point["north"].as_f64()),
        (Some(531_234.5), Some(180_001.0))
    );
    let forget = json!([{"op": "set_coordinates", "forget": true}]);
    edit(&mut server, forget).unwrap();
    let now = call(&mut server, "overview", json!({})).unwrap();
    assert!(now["survey_point"].is_null());
    let turn = json!([{"op": "set_view", "view": "South", "true_north_up": true}]);
    let told = edit(&mut server, turn).unwrap_err();
    assert!(told.contains("only plans"), "{told}");
}

#[test]
fn views_are_cropped_to_outlines() {
    let mut server = opened();
    let before = call(&mut server, "list_views", json!({})).unwrap();
    let plan = before["plans"][0]["view"].clone();
    let shape = json!([[0, 0], [4000, 0], [0, 3000]]);
    let crop = json!([{"op": "set_view", "view": plan, "crop": shape},
                      {"op": "set_view", "view": "South", "crop": shape},
                      {"op": "set_view", "view": "North", "crop": [[0, 0], [4000, 3000]]},
                      {"op": "set_view", "view": "North", "cropped": false}]);
    edit(&mut server, crop).unwrap();
    let now = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(now["plans"][0]["crop"], shape);
    let none = json!([{"op": "set_view", "view": "East", "cropped": false}]);
    assert!(edit(&mut server, none).unwrap_err().contains("no crop yet"));
    let few = json!([{"op": "set_view", "view": plan, "crop": [[0, 0]]}]);
    assert!(
        edit(&mut server, few)
            .unwrap_err()
            .contains("two points or more")
    );
}

#[test]
fn plans_are_coloured_by_schemes() {
    let mut server = opened();
    let before = call(&mut server, "list_views", json!({})).unwrap();
    let plan = before["plans"][0]["view"].clone();
    let rows = json!([{"value": null, "color": "#DDEEFF"},
                      {"value": 20, "color": "#A65844", "pattern": "Diagonal"},
                      {"value": 12.5, "hidden": true}]);
    let all = json!([{"op": "set_color_scheme", "name": "Sizes", "by": "Area", "ranges": true,
                      "title": "How large", "rows": rows},
                     {"op": "set_color_scheme", "name": "Who", "by": "Department"},
                     {"op": "set_view", "view": plan, "color_scheme": "sizes"}]);
    edit(&mut server, all).unwrap();
    let now = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(now["plans"][0]["color_scheme"], "Sizes");
    let sizes = &now["color_schemes"][0];
    assert_eq!(
        (&sizes["by"], &sizes["title"]),
        (&json!("Area"), &json!("How large"))
    );
    assert_eq!(sizes["rows"][1]["for"], "12.5 m² to 20 m²");
    assert_eq!(sizes["rows"][2]["color"], "#A65844");
    for (change, why) in [
        (
            json!({"op": "set_view", "view": plan, "color_scheme": "Size"}),
            "Sizes, Who",
        ),
        (
            json!({"op": "set_color_scheme", "name": "Who", "ranges": true}),
            "not a number",
        ),
        (
            json!({"op": "set_color_scheme", "name": "Who", "by": "Colour"}),
            "Department",
        ),
        (
            json!({"op": "set_color_scheme", "name": "Who", "rows": [{"color": "red"}]}),
            "not a colour",
        ),
    ] {
        let said = edit(&mut server, json!([change])).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
    let none = json!([{"op": "set_view", "view": plan, "color_scheme": ""}]);
    edit(&mut server, none).unwrap();
    let now = call(&mut server, "list_views", json!({})).unwrap();
    assert!(now["plans"][0].get("color_scheme").is_none());
}

#[test]
fn elements_are_drawn_otherwise_in_one_view() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([{"op": "create_walls", "level": "L1",
        "points": [[0, 0], [5000, 0], [5000, 4000]]}]),
    )
    .unwrap();
    let ids = made["results"][0]["ids"].clone();
    let first = ids[0].clone();
    let set = |server: &mut Server, given: Json| {
        let mut op = json!({"op": "set_element_graphics", "ids": [first]});
        op.as_object_mut()
            .unwrap()
            .extend(given.as_object().unwrap().clone());
        edit(server, json!([op]))
    };
    set(
        &mut server,
        json!({"view": "L1", "color": "#C80000", "weight": 8}),
    )
    .unwrap();
    // What is not given stays.
    set(&mut server, json!({"view": "L1", "halftone": true})).unwrap();
    set(&mut server, json!({"view": "3D", "pattern": "Dashed"})).unwrap();
    set(&mut server, json!({"view": "South", "color": "#00C800"})).unwrap();
    let file = std::env::temp_dir().join(format!(
        "paramaxis-graphics-{}.paramaxis",
        std::process::id()
    ));
    call(
        &mut server,
        "save_project",
        json!({"path": file, "overwrite": true}),
    )
    .unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let id = first.as_u64().unwrap();
    for wanted in [
        format!(
            "\"{id}\":{{\"color\":{{\"r\":200,\"g\":0,\"b\":0}},\"halftone\":true,\"weight\":8}}"
        ),
        format!("\"{id}\":{{\"pattern\":\"Dashed\"}}"),
        format!("\"{id}\":{{\"color\":{{\"r\":0,\"g\":200,\"b\":0}}}}"),
    ] {
        assert!(saved.contains(&wanted), "{wanted} in {saved}");
    }
    // It can read them back, view by view.
    let got = call(&mut server, "get_elements", json!({"ids": [first]})).unwrap();
    let otherwise = got["elements"][0]["drawn_otherwise"]
        .as_array()
        .unwrap()
        .clone();
    let views: Vec<_> = otherwise
        .iter()
        .map(|o| o["view"].as_str().unwrap())
        .collect();
    assert_eq!(views.len(), 3, "{otherwise:?}");
    assert!(
        views.contains(&"3D") && views.contains(&"South"),
        "{views:?}"
    );
    let plan = otherwise.iter().find(|o| o["halftone"] == true).unwrap();
    assert_eq!(
        (&plan["color"], &plan["weight"]),
        (&json!("#C80000"), &json!(8))
    );
    // All as usual takes it off.
    set(&mut server, json!({"view": "3D", "pattern": ""})).unwrap();
    let got = call(&mut server, "get_elements", json!({"ids": [first]})).unwrap();
    assert_eq!(
        got["elements"][0]["drawn_otherwise"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for (given, why) in [
        (json!({"view": "L1", "weight": 30}), "1 to 16"),
        (json!({"view": "L1", "halftone": "yes"}), "true or false"),
        (json!({"view": "Nowhere"}), ""),
    ] {
        let problem = set(&mut server, given.clone()).unwrap_err();
        assert!(problem.contains(why), "{given}: {problem}");
    }
}

#[test]
fn categories_and_their_parts_have_object_styles() {
    let mut server = opened();
    let all = json!([{"op": "set_object_style", "category": "Windows", "subcategory": "Glass",
                      "color": "#0000C8", "weight": 1, "pattern": "Dashed"},
                     {"op": "set_object_style", "category": "Furniture", "subcategory": "Cushions",
                      "material": ""},
                     {"op": "set_object_style", "category": "Furniture", "subcategory": "Cushions",
                      "rename": "Seats"}]);
    edit(&mut server, all).unwrap();
    let now = call(&mut server, "overview", json!({})).unwrap();
    let styles = now["object_styles"].as_array().unwrap();
    let glass = styles.iter().find(|s| s["subcategory"] == "Glass").unwrap();
    assert_eq!(
        (&glass["color"], &glass["weight"], &glass["pattern"]),
        (&json!("#0000C8"), &json!(1), &json!("Dashed"))
    );
    assert!(
        styles
            .iter()
            .any(|s| s["subcategory"] == "Seats" && s["own"] == true)
    );
    for (change, why) in [
        (
            json!({"op": "set_object_style", "category": "Doors", "weight": 20}),
            "1 to 16",
        ),
        (
            json!({"op": "set_object_style", "category": "Doors", "pattern": "Wavy"}),
            "Dashed",
        ),
        (
            json!({"op": "set_object_style", "category": "Doors", "material": "Cheese"}),
            "no material",
        ),
        (
            json!({"op": "set_object_style", "category": "Things"}),
            "no category",
        ),
    ] {
        let said = edit(&mut server, json!([change])).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn views_show_chosen_options_and_phase_filters() {
    let mut server = opened();
    let before = call(&mut server, "list_views", json!({})).unwrap();
    let plan = before["plans"][0]["view"].clone();
    assert_eq!(before["plans"][0]["phase_filter"], "Show All");
    let all = json!([{"op": "create_design_option", "set": "Entrance", "name": "Plain"},
                     {"op": "create_design_option", "set": "Entrance", "name": "Glazed"},
                     {"op": "set_phase_filter", "name": "Old only", "new": "Not displayed",
                      "demolished": "Overridden"},
                     {"op": "set_view", "view": plan, "phase_filter": "old only",
                      "design_options": {"entrance": "Glazed"}}]);
    edit(&mut server, all).unwrap();
    let now = call(&mut server, "list_views", json!({})).unwrap();
    assert_eq!(now["plans"][0]["phase_filter"], "Old only");
    assert_eq!(now["plans"][0]["design_options"]["Entrance"], "Glazed");
    let back =
        json!([{"op": "set_view", "view": plan, "design_options": {"Entrance": "Automatic"}}]);
    edit(&mut server, back).unwrap();
    let now = call(&mut server, "list_views", json!({})).unwrap();
    assert!(now["plans"][0]["design_options"].is_null());
    for (change, why) in [
        (
            json!({"op": "set_view", "view": plan, "phase_filter": "Odd"}),
            "Show All",
        ),
        (
            json!({"op": "set_view", "view": plan, "design_options": {"Roof": "A"}}),
            "Entrance",
        ),
        (
            json!({"op": "set_view", "view": plan, "design_options": {"Entrance": "Arched"}}),
            "Glazed",
        ),
        (
            json!({"op": "set_phase_filter", "name": "Show New", "new": "Overridden"}),
            "cannot be changed",
        ),
        (
            json!({"op": "set_phase_filter", "name": "Odd", "new": "Sometimes"}),
            "Not displayed",
        ),
    ] {
        let said = edit(&mut server, json!([change])).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn cad_files_are_written_with_setups_of_ones_own() {
    let mut server = opened();
    let all = json!([{"op": "set_cad_setup", "name": "Office", "start": "AIA", "use": true,
                      "layers": "Walls = WALLS : 3; doors = ; Rooms = Rooms", "unit": "metre",
                      "colors": "index", "version": "2013"}]);
    edit(&mut server, all).unwrap();
    let now = call(&mut server, "overview", json!({})).unwrap();
    let setup = &now["cad_setups"][0];
    assert_eq!(setup["name"], "Office");
    assert_eq!(setup["used"], true);
    assert_eq!(
        (setup["unit"].clone(), setup["version"].clone()),
        (json!("Metre"), json!("2013"))
    );
    let layers = setup["layers"].as_array().unwrap();
    let of = |what: &str| layers.iter().find(|l| l["of"] == what).cloned();
    assert_eq!(of("Walls").unwrap()["layer"], "WALLS");
    assert_eq!(of("Walls").unwrap()["colour"], 3);
    // Back on layers named after them.
    assert!(of("Doors").is_none() && of("Rooms").is_none());
    assert_eq!(of("Windows").unwrap()["layer"], "A-GLAZ");
    let renamed = json!([{"op": "set_cad_setup", "name": "office", "rename": "Studio"}]);
    edit(&mut server, renamed).unwrap();
    let now = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(now["cad_setups"][0]["name"], "Studio");
    assert_eq!(now["cad_setups"][0]["used"], true);
    for (change, why) in [
        (
            json!({"op": "set_cad_setup", "name": "A", "layers": "Walls"}),
            "Walls = A-WALL",
        ),
        (
            json!({"op": "set_cad_setup", "name": "A", "layers": "Sky = S"}),
            "category",
        ),
        (
            json!({"op": "set_cad_setup", "name": "A", "layers": "Walls = W : 0"}),
            "1 to 255",
        ),
        (
            json!({"op": "set_cad_setup", "name": "A", "layers": "Walls = W/X"}),
            "without",
        ),
        (
            json!({"op": "set_cad_setup", "name": "A", "unit": "Yard"}),
            "Inch",
        ),
        (
            json!({"op": "set_cad_setup", "name": "A", "version": "2004"}),
            "2007",
        ),
        (json!({"op": "set_cad_setup", "name": "Usual"}), "usual"),
    ] {
        let said = edit(&mut server, json!([change])).unwrap_err();
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn ground_has_areas_and_labelled_contours() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_terrain", "level": "L1", "outline": [[0, 0], [20000, 0], [20000, 20000], [0, 20000]],
             "points": [[10000, 10000]], "heights": [2000], "height": 0, "as": "ground"},
            {"op": "create_ground_area", "ground": "$ground", "outline": [[2000, 2000], [6000, 2000], [6000, 6000]],
             "material": "Gravel path"},
            {"op": "label_contours", "ground": "$ground", "from": [1000, 10000], "to": [9000, 10000]},
        ]),
    )
    .unwrap();
    assert_eq!(made["results"].as_array().unwrap().len(), 3, "{made}");
    let overview = call(&mut server, "overview", json!({})).unwrap();
    assert_eq!(overview["elements"]["Ground Areas"], 1, "{overview}");
    assert_eq!(overview["elements"]["Contour Labels"], 1);
    let nowhere = json!([{"op": "label_contours", "ground": "L1", "from": [0, 0], "to": [1, 0]}]);
    assert!(edit(&mut server, nowhere).is_err());
}

#[test]
fn schedules_have_lettering_and_rows_of_their_own() {
    let mut server = opened();
    let made = edit(
        &mut server,
        json!([
            {"op": "create_schedule", "category": "Walls", "name": "Walls to build", "as": "list"},
            {"op": "set_schedule_look", "schedule": "$list", "row_height": 8, "heading_row_height": 12,
             "heading_size": 3, "heading_lettering": "bold", "title_lettering": "bold italic underline",
             "stripes": true},
        ]),
    )
    .unwrap();
    assert_eq!(made["results"].as_array().unwrap().len(), 2, "{made}");
    let back = json!([{"op": "set_schedule_look", "schedule": "$list", "heading_row_height": 0,
                       "text_lettering": "plain"}]);
    assert!(
        edit(&mut server, back).is_err(),
        "names last only for one edit"
    );
    for wrong in [
        json!({"title_lettering": "shouty"}),
        json!({"row_height": 900}),
    ] {
        let mut op = json!({"op": "set_schedule_look", "schedule": "Walls to build"});
        op.as_object_mut()
            .unwrap()
            .extend(wrong.as_object().unwrap().clone());
        let said = edit(&mut server, json!([op])).unwrap_err();
        assert!(said.contains("lettering") || said.contains("row"), "{said}");
    }
}
