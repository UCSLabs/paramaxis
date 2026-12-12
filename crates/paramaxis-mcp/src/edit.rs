//! The tool that changes things.

use std::collections::BTreeSet;

use paramaxis_core::{
    Boundary, BuildingModel, BuiltIn, Category, DataType, ElementId, Error, Layer, LayerFunction,
    Line2, Loop, OpeningPlacement, ParameterGroup, Point2, TopConstraint, Transaction, Transform,
    Value, WallExtent, WallPlacement, WallStructure, starter,
};
use serde_json::{Map, Value as Json, json};

use crate::args::{self, Args, id_schema, point_schema};
use crate::{Names, Outcome, Project};

/// What something in an operation must look like.
#[derive(Clone, Copy)]
enum Kind {
    Id,
    Ids,
    Text,
    Number,
    Flag,
    Point,
    Points,
    /// Lists of points.
    Lines,
    /// Numbers, or null for a gable.
    Slopes,
    Layers,
    Anything,
}

type Field = (&'static str, Kind, &'static str);

struct Operation {
    name: &'static str,
    about: &'static str,
    required: &'static [Field],
    optional: &'static [Field],
}

use Kind::{Anything, Flag, Id, Ids, Layers, Lines, Number, Point, Points, Slopes, Text};

const LEVEL: Field = ("level", Id, "The level it is on.");
const TOP_LEVEL: Field = (
    "top_level",
    Id,
    "The level it goes up to, instead of height.",
);
const HEIGHT: Field = ("height", Number, "How tall it is.");

const OPERATIONS: &[Operation] = &[
    Operation {
        name: "create_level",
        about: "Adds a level, with its plans.",
        required: &[("elevation", Number, "")],
        optional: &[("name", Text, "The next in sequence if left out.")],
    },
    Operation {
        name: "create_grid",
        about: "Adds a grid line.",
        required: &[("from", Point, ""), ("to", Point, "")],
        optional: &[("name", Text, "")],
    },
    Operation {
        name: "create_walls",
        about: "Adds walls along a line through some points, one between each and the next. \
                The points are of the centreline. The exterior is on the left of the way \
                it goes, so go clockwise round a building. Walls that meet are joined.",
        required: &[LEVEL, ("points", Points, "At least two.")],
        optional: &[
            (
                "closed",
                Flag,
                "Also from the last point back to the first.",
            ),
            (
                "through",
                Point,
                "Makes a single wall between two points an arc by way of this one.",
            ),
            ("type", Id, "A wall type. The usual one if left out."),
            TOP_LEVEL,
            (
                "height",
                Number,
                "How tall they are. If neither this nor top_level is given, they go up to the next level, or 3000 mm.",
            ),
            ("base_offset", Number, "How far above the level they start."),
        ],
    },
    Operation {
        name: "create_openings",
        about: "Puts doors or windows, all of one type, in a wall.",
        required: &[
            ("wall", Id, ""),
            ("type", Id, "A door or window type."),
            (
                "at",
                Points,
                "A point near the middle of each, which is moved onto the wall.",
            ),
        ],
        optional: &[
            (
                "sill",
                Number,
                "Height above the level of the wall. 0 for doors and 900 for windows if left out.",
            ),
            ("opens_out", Flag, "Doors open to the exterior side."),
            (
                "hinge_far",
                Flag,
                "Doors are hinged on the side further from the start of the wall.",
            ),
        ],
    },
    Operation {
        name: "create_hole",
        about: "Cuts a plain rectangular opening in a wall.",
        required: &[
            ("wall", Id, ""),
            ("at", Point, "A point near its middle."),
            ("width", Number, ""),
            HEIGHT,
        ],
        optional: &[("sill", Number, "Height above the level of the wall.")],
    },
    Operation {
        name: "create_slab",
        about: "Adds a floor, roof or ceiling.",
        required: &[
            ("category", Text, "Floors, Roofs or Ceilings."),
            LEVEL,
            (
                "outline",
                Points,
                "Its corners in order. The last joins back to the first.",
            ),
        ],
        optional: &[
            (
                "holes",
                Lines,
                "Outlines of any holes, each as corners in order.",
            ),
            (
                "offset",
                Number,
                "Height above the level of the top of a floor, or of the underside of a roof or ceiling.",
            ),
            ("type", Id, ""),
            (
                "slope",
                Number,
                "Makes a hipped roof with this slope on every side, in degrees.",
            ),
            (
                "slopes",
                Slopes,
                "The slope in degrees of each side of the outline in order, with null for a gable. The first side goes from the first corner to the second.",
            ),
        ],
    },
    Operation {
        name: "attach_walls",
        about: "Makes the tops of walls follow the underside of a roof.",
        required: &[("walls", Ids, ""), ("to", Id, "A roof, floor or ceiling.")],
        optional: &[],
    },
    Operation {
        name: "create_room",
        about: "Makes an enclosed space a room.",
        required: &[LEVEL, ("at", Point, "Anywhere inside it.")],
        optional: &[("name", Text, ""), ("number", Text, "")],
    },
    Operation {
        name: "create_all_rooms",
        about: "Makes every enclosed space on a level a room, where there is not one already.",
        required: &[LEVEL],
        optional: &[],
    },
    Operation {
        name: "load_family",
        about: "Loads one of the families in the library that overview lists. What it \
                makes, as, stands for its first type.",
        required: &[("name", Text, "")],
        optional: &[],
    },
    Operation {
        name: "place_components",
        about: "Places furniture, columns, fittings and the like, all of one type.",
        required: &[("type", Id, ""), LEVEL, ("at", Points, "Where each goes.")],
        optional: &[
            ("offset", Number, "Height above the level."),
            ("rotation", Number, "Degrees anticlockwise."),
        ],
    },
    Operation {
        name: "create_stair",
        about: "Adds a straight stair or ramp, with a landing between each run and the next. \
                Each run goes up from its first point to its second.",
        required: &[
            LEVEL,
            ("runs", Lines, "Pairs of points."),
            ("width", Number, ""),
        ],
        optional: &[
            TOP_LEVEL,
            HEIGHT,
            (
                "type",
                Id,
                "A stair or ramp type. The usual stair if left out.",
            ),
        ],
    },
    Operation {
        name: "create_railing",
        about: "Adds a railing along a path.",
        required: &[LEVEL, ("path", Points, "")],
        optional: &[],
    },
    Operation {
        name: "create_shaft",
        about: "Cuts a hole through every floor, ceiling and roof from a level up to another.",
        required: &[LEVEL, ("outline", Points, "")],
        optional: &[TOP_LEVEL, HEIGHT],
    },
    Operation {
        name: "create_type",
        about: "Copies a type under a new name, perhaps with other layers or sizes.",
        required: &[("from", Id, "The type to copy."), ("name", Text, "")],
        optional: &[
            (
                "layers",
                Layers,
                "For walls, floors, roofs and ceilings, from the exterior or top inwards.",
            ),
            ("width", Number, "For doors and windows."),
            ("height", Number, "For doors and windows."),
        ],
    },
    Operation {
        name: "set_parameter",
        about: "Sets a parameter of elements or types, by its name as get_elements gives it.",
        required: &[
            ("ids", Ids, ""),
            ("parameter", Text, ""),
            (
                "value",
                Anything,
                "In mm, m², m³ or degrees. For a level or material, its number.",
            ),
        ],
        optional: &[],
    },
    Operation {
        name: "change_type",
        about: "Changes elements to another type in the same category.",
        required: &[("ids", Ids, ""), ("type", Id, "")],
        optional: &[],
    },
    Operation {
        name: "rename",
        about: "Renames a level, grid, type, family, schedule or the like.",
        required: &[("id", Id, ""), ("name", Text, "")],
        optional: &[],
    },
    Operation {
        name: "move",
        about: "Moves elements in plan. Walls joined to them follow.",
        required: &[("ids", Ids, ""), ("by", Point, "How far east and north.")],
        optional: &[],
    },
    Operation {
        name: "copy",
        about: "Copies elements in plan. Walls bring their doors and windows.",
        required: &[("ids", Ids, ""), ("by", Point, "How far east and north.")],
        optional: &[],
    },
    Operation {
        name: "rotate",
        about: "Turns elements about a point.",
        required: &[
            ("ids", Ids, ""),
            ("centre", Point, ""),
            ("angle", Number, "Degrees anticlockwise."),
        ],
        optional: &[],
    },
    Operation {
        name: "mirror",
        about: "Reflects elements in a line.",
        required: &[
            ("ids", Ids, ""),
            ("from", Point, "One end of the line."),
            ("to", Point, "The other."),
        ],
        optional: &[],
    },
    Operation {
        name: "move_level",
        about: "Changes the elevation of a level, and of everything on it.",
        required: &[LEVEL, ("elevation", Number, "")],
        optional: &[],
    },
    Operation {
        name: "delete",
        about: "Deletes elements, and whatever cannot exist without them, such as the doors in a wall.",
        required: &[("ids", Ids, "")],
        optional: &[],
    },
    Operation {
        name: "create_phase",
        about: "Adds a phase of the work. New elements are built in the last phase; to change \
                that, or to demolish something, set the parameters Phase Created and Phase \
                Demolished to a phase's name or number.",
        required: &[("name", Text, "")],
        optional: &[(
            "after",
            Id,
            "The phase it comes after. First of all if left out.",
        )],
    },
    Operation {
        name: "create_group",
        about: "Makes elements a group that can be placed again. What it makes is the group.",
        required: &[("name", Text, ""), ("ids", Ids, "")],
        optional: &[],
    },
    Operation {
        name: "place_group",
        about: "Places another copy of a group.",
        required: &[
            ("group", Id, "Any copy of it."),
            LEVEL,
            ("at", Point, "Where the middle goes."),
        ],
        optional: &[],
    },
    Operation {
        name: "set_project_information",
        about: "Sets what title blocks say about the project.",
        required: &[],
        optional: &[
            ("name", Text, ""),
            ("number", Text, ""),
            ("client", Text, ""),
            ("address", Text, ""),
            ("status", Text, ""),
        ],
    },
];

/// What an operation can be.
pub fn schema() -> Json {
    let field = |(_, kind, about): &Field| {
        let points = || json!({"type": "array", "items": point_schema("")});
        let mut schema = match kind {
            Id => id_schema(""),
            Ids => {
                json!({"type": ["array", "integer", "string"], "items": {"type": ["integer", "string"]}})
            }
            Text => json!({"type": "string"}),
            Number => json!({"type": "number"}),
            Flag => json!({"type": "boolean"}),
            Point => point_schema(""),
            Points => points(),
            Lines => json!({"type": "array", "items": points()}),
            Slopes => json!({"type": "array", "items": {"type": ["number", "null"]}}),
            Layers => json!({"type": "array", "items": {
                "type": "object",
                "properties": {
                    "thickness": {"type": "number"},
                    "material": {"type": "string", "description": "Made if there is none of that name."},
                    "structural": {"type": "boolean", "description": "Part of what holds it up. These must be next to each other."},
                },
                "required": ["thickness"],
                "additionalProperties": false,
            }}),
            Anything => json!({"type": ["string", "number", "boolean", "null"]}),
        };
        if let Some(schema) = schema.as_object_mut() {
            schema.remove("description");
            if !about.is_empty() {
                schema.insert("description".into(), json!(about));
            }
        }
        schema
    };
    let all = OPERATIONS.iter().map(|o| {
        let mut properties = Map::new();
        properties.insert("op".into(), json!({"const": o.name}));
        for f in o.required.iter().chain(o.optional) {
            properties.insert(f.0.into(), field(f));
        }
        properties.insert("as".into(), json!({"type": "string"}));
        let required: Vec<_> = ["op"]
            .into_iter()
            .chain(o.required.iter().map(|f| f.0))
            .collect();
        json!({
            "type": "object",
            "description": o.about,
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        })
    });
    json!({"anyOf": all.collect::<Vec<_>>()})
}

/// Why an edit failed, and at which operation.
fn at_operation(i: usize, name: &str, problem: &str) -> String {
    format!(
        "nothing was changed: operation {} ({name}): {problem}",
        i + 1
    )
}

pub fn edit(project: &mut Project, args: &Args<'_>) -> Outcome {
    let name = args.text("name")?.trim();
    if name.is_empty() {
        return Err("the change needs a name".into());
    }
    let operations = args.need("operations")?.as_array();
    let operations = operations.ok_or("\"operations\" must be a list")?;
    if operations.is_empty() {
        return Err("there are no operations".into());
    }
    if args.flag("dry_run")? {
        let results = apply(&mut project.doc.clone(), name, operations)?;
        return Ok(json!({"would_work": true, "results": results}));
    }
    let results = apply(&mut project.doc, name, operations)?;
    project.refresh();
    Ok(json!({"done": true, "results": results}))
}

fn apply(
    doc: &mut paramaxis_core::Document,
    name: &str,
    operations: &[Json],
) -> Result<Vec<Json>, String> {
    let mut t = doc.begin(name);
    let mut names = Names::new();
    let mut results = vec![];
    for (i, given) in operations.iter().enumerate() {
        let map = given.as_object();
        let map = map.ok_or_else(|| at_operation(i, "?", "it must be an object"))?;
        let args = Args::new(map);
        let op = args.text("op").map_err(|e| at_operation(i, "?", &e))?;
        let wrong = |e: String| at_operation(i, op, &e);
        let known = OPERATIONS.iter().find(|o| o.name == op);
        let known = known.ok_or_else(|| wrong("there is no such operation".into()))?;
        let fields = || known.required.iter().chain(known.optional);
        args.check(|key| key == "op" || key == "as" || fields().any(|f| f.0 == key))
            .map_err(wrong)?;
        let made = run(&mut t, &names, op, &args).map_err(|e| wrong(e.0))?;
        if let Some(name) = args.optional("as").map_err(wrong)? {
            let name = name.trim_start_matches('$');
            names.insert(name.into(), made.clone());
        }
        let made: Vec<_> = made.iter().map(|id| id.number()).collect();
        results.push(json!({"op": op, "ids": made}));
    }
    t.commit()
        .map_err(|e| format!("nothing was changed: {e}"))?;
    Ok(results)
}

/// Something wrong, as words.
struct Problem(String);

impl From<String> for Problem {
    fn from(why: String) -> Self {
        Self(why)
    }
}

impl From<&str> for Problem {
    fn from(why: &str) -> Self {
        Self(why.into())
    }
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self(error.to_string())
    }
}

fn next_level(t: &Transaction<'_>, level: ElementId) -> Option<ElementId> {
    let from = t.elevation(level).ok()?;
    let above = t.levels().into_iter().filter_map(|l| {
        let height = t.elevation(l).ok()?;
        (height > from + 1.0).then_some((l, height))
    });
    above.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(l, _)| l)
}

/// How far up something goes, if that was said.
fn top(t: &Transaction<'_>, names: &Names, a: &Args<'_>) -> Result<Option<TopConstraint>, Problem> {
    match (a.get("top_level"), a.get("height")) {
        (Some(_), Some(_)) => Err("give top_level or height, not both".into()),
        (Some(_), None) => Ok(Some(TopConstraint::Level {
            level: a.level(t, names, "top_level")?,
            offset: 0.0,
        })),
        (None, Some(_)) => Ok(Some(TopConstraint::Unconnected {
            height: a.number("height")?,
        })),
        (None, None) => Ok(None),
    }
}

/// A type that was asked for, if it is one of a kind.
fn kind_of(
    t: &Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    fits: impl Fn(Category) -> bool,
) -> Result<Option<ElementId>, Problem> {
    if a.get("type").is_none() {
        return Ok(None);
    }
    let id = a.id(t, names, "type")?;
    let category = t.category(id)?;
    if !t.types_in(category).contains(&id) {
        return Err(format!("element {id} is not a type: list_types gives the types").into());
    }
    match fits(category) {
        true => Ok(Some(id)),
        false => Err(format!("type {id} is for {}", category.name()).into()),
    }
}

/// Where a point is along a wall.
fn along(t: &Transaction<'_>, wall: ElementId, at: Point2) -> Result<f64, Problem> {
    let line = t.wall_geometry(wall)?.centerline;
    let away = Line2::new(line.nearest(at), at).length();
    if away > 1000.0 {
        return Err(format!("that is {away:.0} mm away from wall {wall}").into());
    }
    Ok(line.distance_along(at))
}

fn base_level(t: &Transaction<'_>, wall: ElementId) -> Result<ElementId, Problem> {
    match t.parameter(wall, BuiltIn::BaseConstraint)?.value {
        Some(Value::Element(Some(level))) => Ok(level),
        _ => Err(format!("wall {wall} is on no level").into()),
    }
}

fn run(
    t: &mut Transaction<'_>,
    names: &Names,
    op: &str,
    a: &Args<'_>,
) -> Result<Vec<ElementId>, Problem> {
    let one = |id| Ok(vec![id]);
    match op {
        "create_level" => one(t.create_level(a.optional("name")?, a.number("elevation")?)?),
        "create_grid" => {
            let line = Line2::new(a.point("from")?, a.point("to")?);
            one(t.create_grid(a.optional("name")?, line)?)
        }
        "create_walls" => create_walls(t, names, a),
        "create_openings" => {
            let host = a.id(t, names, "wall")?;
            let type_id =
                kind_of(t, names, a, Category::is_hosted)?.ok_or("\"type\" is missing")?;
            let usual = match t.category(type_id)? {
                Category::Doors => 0.0,
                _ => 900.0,
            };
            let sill = a.number_or("sill", usual)?;
            let level = base_level(t, host)?;
            let (opens_out, hinge_far) = (a.flag("opens_out")?, a.flag("hinge_far")?);
            let mut made = vec![];
            for at in a.points("at")? {
                let along = along(t, host, at)?;
                made.push(t.place_opening(&OpeningPlacement {
                    type_id,
                    host,
                    level,
                    along,
                    sill,
                    opens_out,
                    hinge_far,
                })?);
            }
            Ok(made)
        }
        "create_hole" => {
            let host = a.id(t, names, "wall")?;
            let along = along(t, host, a.point("at")?)?;
            let level = base_level(t, host)?;
            let size = [a.number("width")?, a.number("height")?];
            one(t.create_wall_opening(host, level, along, a.number_or("sill", 0.0)?, size)?)
        }
        "create_slab" => create_slab(t, names, a),
        "attach_walls" => {
            let to = a.id(t, names, "to")?;
            for wall in a.ids(t, names, "walls")? {
                t.attach_top(wall, Some(to))?;
            }
            Ok(vec![])
        }
        "create_room" => {
            let level = a.level(t, names, "level")?;
            let room = t.create_room(level, a.point("at")?)?;
            for (key, parameter) in [("name", BuiltIn::Name), ("number", BuiltIn::Number)] {
                if let Some(text) = a.optional(key)? {
                    t.set_parameter(room, parameter, Value::Text(text.into()))?;
                }
            }
            one(room)
        }
        "create_all_rooms" => {
            let level = a.level(t, names, "level")?;
            let model = BuildingModel::new(t);
            let here = model.rooms().values();
            let taken: Vec<_> = here
                .filter(|r| r.level == level && r.scheme.is_none())
                .map(|r| r.position)
                .collect();
            let mut made = vec![];
            for space in model.regions_on(t, level, None) {
                // Slivers between walls are not rooms.
                let free = space.area() > 0.5e6 && !taken.iter().any(|p| space.contains(*p));
                if let Some(middle) = space.middle().filter(|_| free) {
                    made.push(t.create_room(level, middle)?);
                }
            }
            Ok(made)
        }
        "load_family" => {
            let name = a.text("name")?;
            let mut library = starter::LIBRARY.iter();
            let entry = library.find(|e| e.name.eq_ignore_ascii_case(name));
            let entry = entry.ok_or_else(|| format!("{name:?} is not in the library"))?;
            let loaded = t
                .families()
                .into_iter()
                .find(|f| t.name(*f) == Ok(entry.name));
            let family = match loaded {
                Some(family) => family,
                None => t.load_family_file(entry.file)?,
            };
            let first = t.types_of(family).first().copied();
            one(first.ok_or("it has no types")?)
        }
        "place_components" => {
            let kind = kind_of(t, names, a, |c| !c.is_system() && !c.is_hosted())?;
            let kind = kind.ok_or("\"type\" is missing")?;
            let level = a.level(t, names, "level")?;
            let offset = a.number_or("offset", 0.0)?;
            let rotation = a.number_or("rotation", 0.0)?.to_radians();
            let mut made = vec![];
            for at in a.points("at")? {
                let placed = t.place_component(kind, level, offset, at)?;
                if rotation != 0.0 {
                    t.set_rotation(placed, rotation)?;
                }
                made.push(placed);
            }
            Ok(made)
        }
        "create_stair" => {
            let level = a.level(t, names, "level")?;
            let climbs = |c| matches!(c, Category::Stairs | Category::Ramps);
            let kind = match kind_of(t, names, a, climbs)? {
                Some(kind) => kind,
                None => t.types_in(Category::Stairs)[0],
            };
            let top = match (top(t, names, a)?, next_level(t, level)) {
                (Some(top), _) => top,
                (None, Some(level)) => TopConstraint::Level { level, offset: 0.0 },
                _ => return Err("say how far up it goes, with top_level or height".into()),
            };
            let runs = lines(a, "runs")?.into_iter().map(|run| match run[..] {
                [from, to] => Ok(Line2::new(from, to)),
                _ => Err(Problem::from("each run must be two points")),
            });
            let runs = runs.collect::<Result<Vec<_>, _>>()?;
            one(t.create_stair(kind, level, top, a.number("width")?, runs)?)
        }
        "create_railing" => {
            let level = a.level(t, names, "level")?;
            one(t.create_railing(level, a.points("path")?)?)
        }
        "create_shaft" => {
            let level = a.level(t, names, "level")?;
            let top = top(t, names, a)?.ok_or("give top_level or height")?;
            one(t.create_shaft(level, 0.0, top, vec![a.points("outline")?])?)
        }
        "create_type" => create_type(t, names, a),
        "set_parameter" => {
            for id in a.ids(t, names, "ids")? {
                set_parameter(t, names, id, a)?;
            }
            Ok(vec![])
        }
        "change_type" => {
            let kind = kind_of(t, names, a, |_| true)?.ok_or("\"type\" is missing")?;
            for id in a.ids(t, names, "ids")? {
                t.change_type(id, kind)?;
            }
            Ok(vec![])
        }
        "rename" => {
            t.rename(a.id(t, names, "id")?, a.text("name")?)?;
            Ok(vec![])
        }
        "move" => {
            let by = a.point("by")?;
            t.move_joined(&set(t, names, a)?, by.x, by.y)?;
            Ok(vec![])
        }
        "copy" => {
            let by = a.point("by")?;
            Ok(t.copy(&set(t, names, a)?, &Transform::translation(by.x, by.y))?)
        }
        "rotate" => {
            let turn = Transform::rotation(a.point("centre")?, a.number("angle")?.to_radians());
            t.transform(&set(t, names, a)?, &turn)?;
            Ok(vec![])
        }
        "mirror" => {
            let axis = Line2::new(a.point("from")?, a.point("to")?);
            t.transform(&set(t, names, a)?, &Transform::mirror(axis)?)?;
            Ok(vec![])
        }
        "move_level" => {
            t.move_level(a.level(t, names, "level")?, a.number("elevation")?)?;
            Ok(vec![])
        }
        "delete" => {
            let ids = set(t, names, a)?;
            if t.levels().iter().all(|l| ids.contains(l)) {
                return Err("a project needs at least one level".into());
            }
            for id in ids {
                // Deleting one may already have taken another with it.
                if t.element(id.number()).is_some() {
                    t.delete(id)?;
                }
            }
            Ok(vec![])
        }
        "create_phase" => {
            let after = match a.get("after") {
                Some(_) => Some(phase(t, names, a, "after")?),
                None => None,
            };
            one(t.create_phase(a.text("name")?, after)?)
        }
        "create_group" => one(t.create_group(a.text("name")?, &set(t, names, a)?)?),
        "place_group" => {
            let kind = t.group(a.id(t, names, "group")?)?.kind;
            let level = a.level(t, names, "level")?;
            one(t.place_group(kind, level, a.point("at")?)?)
        }
        "set_project_information" => {
            let mut info = t.project();
            for (key, field) in [
                ("name", &mut info.name),
                ("number", &mut info.number),
                ("client", &mut info.client),
                ("address", &mut info.address),
                ("status", &mut info.status),
            ] {
                if let Some(text) = a.optional(key)? {
                    *field = text.trim().into();
                }
            }
            t.set_project(info)?;
            Ok(vec![])
        }
        _ => Err("there is no such operation".into()),
    }
}

/// A phase, by its name or number.
fn phase(
    t: &Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    key: &str,
) -> Result<ElementId, Problem> {
    let Some(name) = a.need(key)?.as_str().filter(|n| !n.starts_with('$')) else {
        let id = a.id(t, names, key)?;
        t.phase(id)?;
        return Ok(id);
    };
    let phases = t.phases();
    let named = |p: &&ElementId| t.name(**p).is_ok_and(|n| n.eq_ignore_ascii_case(name));
    phases.iter().find(named).copied().ok_or_else(|| {
        let names: Vec<_> = phases.iter().filter_map(|p| t.name(*p).ok()).collect();
        Problem(format!(
            "there is no phase {name:?}. There are: {}",
            names.join(", ")
        ))
    })
}

fn set(t: &Transaction<'_>, names: &Names, a: &Args<'_>) -> Result<BTreeSet<ElementId>, Problem> {
    Ok(a.ids(t, names, "ids")?.into_iter().collect())
}

fn lines(a: &Args<'_>, key: &str) -> Result<Vec<Loop>, Problem> {
    let Some(given) = a.get(key) else {
        return Ok(vec![]);
    };
    let all = given.as_array();
    let all = all.ok_or_else(|| format!("{key:?} must be a list of lists of points"))?;
    let lines = all.iter().map(|l| args::points(l, key));
    Ok(lines.collect::<Result<_, _>>()?)
}

fn create_walls(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
) -> Result<Vec<ElementId>, Problem> {
    let level = a.level(t, names, "level")?;
    let kind = kind_of(t, names, a, |c| c == Category::Walls)?;
    let kind = kind.unwrap_or(t.default_wall_type());
    let extent = match top(t, names, a)? {
        Some(TopConstraint::Level { level, .. }) => WallExtent::UpToLevel(level),
        Some(TopConstraint::Unconnected { height }) => WallExtent::Up(height),
        None => match next_level(t, level) {
            Some(above) => WallExtent::UpToLevel(above),
            None => WallExtent::Up(3000.0),
        },
    };
    let mut points = a.points("points")?;
    if a.flag("closed")? {
        points.extend(points.first().copied());
    }
    if points.len() < 2 {
        return Err("walls need at least two points".into());
    }
    let mut lines: Vec<_> = points.windows(2).map(|w| Line2::new(w[0], w[1])).collect();
    if a.get("through").is_some() {
        let [line] = &mut lines[..] else {
            return Err("\"through\" is for a single wall between two points".into());
        };
        *line = Line2::through(line.start, a.point("through")?, line.end);
    }
    let base_offset = a.number_or("base_offset", 0.0)?;
    let walls = lines.into_iter().map(|line| {
        t.create_wall(&WallPlacement {
            base_offset,
            ..WallPlacement::new(kind, level, line, extent)
        })
    });
    Ok(walls.collect::<Result<_, _>>()?)
}

fn create_slab(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
) -> Result<Vec<ElementId>, Problem> {
    let category = a.category("category")?.filter(|c| c.is_slab());
    let category = category.ok_or("\"category\" must be Floors, Roofs or Ceilings")?;
    let level = a.level(t, names, "level")?;
    let kind = kind_of(t, names, a, |c| c == category)?;
    let kind = kind.unwrap_or(t.types_in(category)[0]);
    let mut loops = vec![a.points("outline")?];
    loops.extend(lines(a, "holes")?);
    let mut slopes = vec![];
    if let Some(given) = a.get("slopes") {
        let given = given.as_array().ok_or("\"slopes\" must be a list")?;
        if given.len() != loops[0].len() {
            return Err(format!(
                "there are {} slopes for {} sides",
                given.len(),
                loops[0].len()
            )
            .into());
        }
        let each = given.iter().map(|s| match s {
            Json::Null => Ok(None),
            s => args::number(s, "slopes").map(|s| Some(s.to_radians())),
        });
        slopes.push(each.collect::<Result<Vec<_>, _>>()?);
    } else if a.get("slope").is_some() {
        let slope = a.number("slope")?.to_radians();
        slopes.push(vec![Some(slope); loops[0].len()]);
    }
    if !slopes.is_empty() {
        // Nothing drains towards a hole.
        slopes.extend(loops[1..].iter().map(|l| vec![None; l.len()]));
    }
    let boundary = Boundary {
        loops,
        slopes,
        bulges: vec![],
    };
    let offset = a.number_or("offset", 0.0)?;
    Ok(vec![t.create_slab(kind, level, offset, boundary)?])
}

fn create_type(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
) -> Result<Vec<ElementId>, Problem> {
    let made = t.duplicate_type(a.id(t, names, "from")?, a.text("name")?)?;
    if let Some(given) = a.get("layers") {
        let given = given.as_array().ok_or("\"layers\" must be a list")?;
        let mut layers = vec![];
        for layer in given {
            let map = layer.as_object().ok_or("each layer must be an object")?;
            let layer = Args::new(map);
            layer.check(|k| ["thickness", "material", "structural"].contains(&k))?;
            let material = match layer.optional("material")? {
                Some(name) => Some(material(t, name)?),
                None => None,
            };
            let structural = layer.flag("structural")?;
            layers.push((layer.number("thickness")?, material, structural));
        }
        // If none is said to hold it up, the thickest most likely does.
        if !layers.iter().any(|l| l.2)
            && let Some(thickest) = layers.iter_mut().max_by(|a, b| a.0.total_cmp(&b.0))
        {
            thickest.2 = true;
        }
        let first = layers
            .iter()
            .position(|l| l.2)
            .ok_or("there are no layers")?;
        let last = layers.iter().rposition(|l| l.2).unwrap_or(first);
        if !layers[first..=last].iter().all(|l| l.2) {
            return Err("structural layers must be next to each other".into());
        }
        let part = |range: &[(f64, Option<ElementId>, bool)], function| {
            let layer = |(thickness, material, _): &(f64, Option<ElementId>, bool)| Layer {
                material: *material,
                ..Layer::new(function, *thickness)
            };
            range.iter().map(layer).collect::<Vec<_>>()
        };
        let structure = WallStructure::new(
            part(&layers[..first], LayerFunction::Finish),
            part(&layers[first..=last], LayerFunction::Structure),
            part(&layers[last + 1..], LayerFunction::Finish),
        )?;
        t.set_structure(made, structure)?;
    }
    for (key, parameter) in [("width", BuiltIn::Width), ("height", BuiltIn::Height)] {
        if a.get(key).is_some() {
            t.set_parameter(made, parameter, Value::Length(a.number(key)?))?;
        }
    }
    Ok(vec![made])
}

fn material(t: &mut Transaction<'_>, name: &str) -> Result<ElementId, Problem> {
    let mut all = t.materials().into_iter();
    let found = all.find(|m| t.name(*m).is_ok_and(|n| n.eq_ignore_ascii_case(name)));
    match found {
        Some(id) => Ok(id),
        None => Ok(t.add_material(name)?),
    }
}

fn set_parameter(
    t: &mut Transaction<'_>,
    names: &Names,
    id: ElementId,
    a: &Args<'_>,
) -> Result<(), Problem> {
    let name = a.text("parameter")?;
    let all = t.parameters(id)?;
    let found = all.iter().find(|p| p.name.eq_ignore_ascii_case(name));
    let found = found.ok_or_else(|| {
        let names: Vec<_> = all.iter().map(|p| p.name.as_str()).collect();
        format!(
            "element {id} has no parameter {name:?}. It has: {}",
            names.join(", ")
        )
    })?;
    let given = a.get("value");
    let number = || args::number(given.unwrap_or(&Json::Null), "value");
    let text = || match given {
        Some(Json::String(s)) => Ok(s.clone()),
        // A mark of 12 is most likely meant as text.
        Some(v @ Json::Number(_)) => Ok(v.to_string()),
        None => Ok(String::new()),
        _ => Err(Problem::from("\"value\" must be text")),
    };
    let element = || match given {
        None => Ok(None),
        Some(_) if found.group == ParameterGroup::Phasing => phase(t, names, a, "value").map(Some),
        Some(_) if found.data_type == DataType::Element => Ok(Some(a.level(t, names, "value")?)),
        Some(_) => Ok(Some(a.id(t, names, "value")?)),
    };
    let value = match found.data_type {
        DataType::Length => Value::Length(number()?),
        DataType::Area => Value::Area(number()? * 1e6),
        DataType::Volume => Value::Volume(number()? * 1e9),
        DataType::Angle => Value::Angle(number()?.to_radians()),
        DataType::Number => Value::Number(number()?),
        DataType::Currency => Value::Currency(number()?),
        DataType::Integer => {
            let v = number()?;
            if v.fract() != 0.0 || v.abs() > 1e15 {
                return Err("\"value\" must be a whole number".into());
            }
            Value::Integer(v as i64)
        }
        DataType::YesNo => {
            let given = given.and_then(Json::as_bool);
            Value::YesNo(given.ok_or("\"value\" must be true or false")?)
        }
        DataType::Text => Value::Text(text()?),
        DataType::Url => Value::Url(text()?),
        DataType::Choice => Value::Choice(text()?),
        DataType::Element => Value::Element(element()?),
        DataType::Material => Value::Material(element()?),
    };
    Ok(t.set_parameter(id, found.id, value)?)
}
