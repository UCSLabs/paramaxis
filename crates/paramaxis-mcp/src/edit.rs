//! The tool that changes things.

use std::collections::BTreeSet;

use paramaxis_core::{
    ArrayKeeps, ArrayStep, Boundary, BuildingModel, BuiltIn, Category, Color, ConnectionKind,
    DataType, ElementId, Error, GLOBAL_KINDS, Hatch, Hold, Layer, LayerFunction, Line2, Load,
    LoadDirection, LoadKind, Loop, NewParameter, OpeningPlacement, Panel, ParameterGroup,
    ParameterScope, Pattern, Point2, ProjectParameter, RoofProfile, RunKind, SharedGuid,
    SlopeArrow, StructuralType, Texture, Through, TopConstraint, Transaction, Transform, Value,
    WallExtent, WallPlacement, WallStructure, Way, starter,
};
use serde_json::{Map, Value as Json, json};

use crate::args::{self, Args, id_schema, point_schema};
use crate::{Names, Outcome, Project, sheets};

/// What something in an operation must look like.
#[derive(Clone, Copy)]
pub enum Kind {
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
    Numbers,
    Layers,
    Anything,
    /// Names of categories.
    Categories,
    /// Columns of a schedule that are worked out.
    Calculations,
}

pub type Field = (&'static str, Kind, &'static str);

pub struct Operation {
    pub name: &'static str,
    pub about: &'static str,
    pub required: &'static [Field],
    pub optional: &'static [Field],
}

use Kind::{
    Anything, Calculations, Categories, Flag, Id, Ids, Layers, Lines, Number, Numbers, Point,
    Points, Slopes, Text,
};

const LEVEL: Field = ("level", Id, "The level it is on.");
const FOLLOW: Field = (
    "follow_walls",
    Ids,
    "Walls that edges running the same way keep to, at the distance they are now, when the walls \
     move or change thickness.",
);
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
        optional: &[
            ("name", Text, ""),
            ("through", Point, "Makes it an arc by way of this point."),
            (
                "then",
                Points,
                "Where it goes on to from there in straight lines, if it turns.",
            ),
        ],
    },
    Operation {
        name: "create_reference_plane",
        about: "Adds a plane to draw and measure from. It is not part of the building. It is \
                upright, unless it has heights.",
        required: &[("from", Point, ""), ("to", Point, "")],
        optional: &[
            ("name", Text, ""),
            (
                "from_height",
                Number,
                "With to_height, how high it is at `from`, for one that is level or slopes \
                 along that line. It is level across it. Work planes can be level ones.",
            ),
            ("to_height", Number, "How high it is at `to`."),
        ],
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
        about: "Adds a floor, roof, ceiling or soffit.",
        required: &[
            ("category", Text, "Floors, Roofs, Ceilings or Roof Soffits."),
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
                "Height above the level of the top of a floor, or of the underside of anything else.",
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
            (
                "slope_from",
                Point,
                "Slopes the whole thing one way instead, from this point to \"slope_to\".",
            ),
            ("slope_to", Point, ""),
            (
                "rise",
                Number,
                "How much higher it is at \"slope_to\" than at \"slope_from\", where it is at its offset.",
            ),
            FOLLOW,
        ],
    },
    Operation {
        name: "attach_walls",
        about: "Makes the tops of walls follow the underside of a roof, or their feet its top, as \
                for the sides of a dormer.",
        required: &[("walls", Ids, ""), ("to", Id, "A roof, floor or ceiling.")],
        optional: &[("base", Flag, "Their feet, and not their tops.")],
    },
    Operation {
        name: "create_room",
        about: "Makes an enclosed space a room.",
        required: &[LEVEL, ("at", Point, "Anywhere inside it.")],
        optional: &[
            ("name", Text, ""),
            ("number", Text, ""),
            (
                "top_level",
                Id,
                "The level its top follows, if not its own.",
            ),
        ],
    },
    Operation {
        name: "create_all_rooms",
        about: "Makes every enclosed space on a level a room, where there is not one already.",
        required: &[LEVEL],
        optional: &[],
    },
    Operation {
        name: "load_family",
        about: "Loads one of the families in the library, or one of the symbols, that overview \
                lists. What it makes, as, stands for its first type.",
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
                Each run goes up from its first point to its second. \
                Set its parameter \"Winders at Turns\" for steps in place of landings, where a run \
                starts just round the corner from the last or goes back beside it.",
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
            (
                "on_to",
                Id,
                "A level above its top, to build the same again up to, a storey at a time.",
            ),
        ],
    },
    Operation {
        name: "set_stair_run",
        about: "Gives one run of a stair or ramp another outline, for sides that flare, taper or \
                bend. It has to go straight across at its foot and its head, and the run becomes \
                as long as it is.",
        required: &[
            ("id", Id, ""),
            ("run", Number, "1 for the lowest."),
            ("outline", Points, "Closed."),
        ],
        optional: &[],
    },
    Operation {
        name: "set_wall_profile",
        about: "Cuts a straight wall to an outline as seen from the side, such as a gable or a \
                stepped top. It goes from one end of the wall to the other, and cannot overhang.",
        required: &[("id", Id, "")],
        optional: &[(
            "outline",
            Points,
            "Closed. Each place is how far along the wall from its start, then how far up from \
             its base. A rectangle again if left out.",
        )],
    },
    Operation {
        name: "set_stair_landings",
        about: "Gives every landing of a stair or ramp an outline of its own, in any order. \
                Each has to reach the head of one run and the foot of the next.",
        required: &[("id", Id, "")],
        optional: &[(
            "outlines",
            Lines,
            "Closed, one for each landing. The usual ones again if left out.",
        )],
    },
    Operation {
        name: "create_beams",
        about: "Adds structural beams along a line through some points, one between each and \
                the next. Their tops are at the level.",
        required: &[LEVEL, ("points", Points, "At least two.")],
        optional: &[
            (
                "type",
                Id,
                "Of the category Structural Framing. The first if left out.",
            ),
            (
                "start_offset",
                Number,
                "Height of the start above the level.",
            ),
            (
                "end_offset",
                Number,
                "Height of the end above the level. With one that differs from the start, a single beam is a brace or a rafter.",
            ),
        ],
    },
    Operation {
        name: "create_structural_columns",
        about: "Adds columns that carry load, all of one type.",
        required: &[LEVEL, ("at", Points, "")],
        optional: &[
            (
                "type",
                Id,
                "Of the category Structural Columns. The first if left out.",
            ),
            TOP_LEVEL,
            HEIGHT,
            ("rotation", Number, "Degrees anticlockwise."),
        ],
    },
    Operation {
        name: "create_beam_system",
        about: "Fills a bay that has beams or walls all round with beams.",
        required: &[LEVEL, ("at", Point, "Anywhere inside the bay.")],
        optional: &[
            ("type", Id, "Of the category Structural Beam Systems."),
            (
                "spacing",
                Number,
                "The furthest apart they may be. 400 if left out.",
            ),
            ("direction", Number, "The way they run, in degrees."),
        ],
    },
    Operation {
        name: "create_footings",
        about: "Adds isolated footings with their tops at a level, or a strip footing under \
                each of some walls.",
        required: &[],
        optional: &[
            LEVEL,
            ("at", Points, "Where isolated ones go, with level."),
            ("walls", Ids, "Walls to put strip footings under."),
            ("type", Id, "Of the category Structural Foundations."),
        ],
    },
    Operation {
        name: "create_wall_trim",
        about: "Runs a sweep (a moulding, such as a skirting or cornice) along one face of \
                walls, or cuts a reveal (a groove) in it.",
        required: &[
            ("ids", Ids, "The walls."),
            ("type", Id, "Of the category Wall Sweeps or Reveals."),
        ],
        optional: &[
            (
                "height",
                Number,
                "From the foot of the wall to its underside. 0 if left out.",
            ),
            ("interior", Flag, "On the interior face, not the exterior."),
        ],
    },
    Operation {
        name: "create_edging",
        about: "Runs a fascia or gutter along edges of roofs, or a slab edge along edges of \
                floors, which it follows when they change.",
        required: &[
            ("ids", Ids, "The roofs or floors."),
            (
                "type",
                Id,
                "Of the category Fascias, Gutters or Slab Edges.",
            ),
        ],
        optional: &[(
            "at",
            Points,
            "A point on each edge it goes along, in plan. Every level edge if left out.",
        )],
    },
    Operation {
        name: "create_rebar",
        about: "Puts bars in concrete: walls, level slabs, footings, and concrete beams and \
                columns.",
        required: &[("ids", Ids, "")],
        optional: &[
            (
                "type",
                Id,
                "A size of bar, of the category Structural Rebar.",
            ),
            ("spacing", Number, "200 if left out."),
            (
                "cover",
                Number,
                "From the faces to the bars. 35 if left out.",
            ),
        ],
    },
    Operation {
        name: "create_connections",
        about: "Adds plates and bolts at both ends of steel beams, and under the feet of columns.",
        required: &[("ids", Ids, "Beams and structural columns.")],
        optional: &[],
    },
    Operation {
        name: "create_runs",
        about: "Adds duct, pipe, cable tray or conduit along a line through some points. \
                Fittings are added wherever runs of one system meet. Where a point is given \
                twice with different heights, it goes straight up or down.",
        required: &[
            (
                "kind",
                Text,
                "Duct, Round duct, Pipe, Cable tray or Conduit.",
            ),
            LEVEL,
            ("points", Points, "At least two."),
            (
                "system",
                Text,
                "The name of a system, such as Supply Air, Domestic Cold Water, Sanitary or Power.",
            ),
        ],
        optional: &[
            (
                "heights",
                Numbers,
                "The height of the middle above the level at each point. 2700 if left out.",
            ),
            ("diameter", Number, "If it is round."),
            ("width", Number, "If it is not."),
            HEIGHT,
            ("type", Id, ""),
        ],
    },
    Operation {
        name: "create_circuit",
        about: "Feeds electrical devices from a distribution board.",
        required: &[("panel", Id, ""), ("ids", Ids, "The devices.")],
        optional: &[("rating", Number, "In amps. 32 if left out.")],
    },
    Operation {
        name: "create_load",
        about: "Puts a load on beams, columns, trusses or beam systems, for analyse_structure.",
        required: &[
            ("ids", Ids, ""),
            ("case", Text, "Such as Dead, Live or Wind."),
            (
                "force",
                Number,
                "In kN/m all along it, or kN/m² over a beam system, or kN if at is given.",
            ),
        ],
        optional: &[
            ("at", Number, "The share of the way along it, from 0 to 1."),
            ("direction", Text, "Down, East or North. Down if left out."),
        ],
    },
    Operation {
        name: "set_combination",
        about: "Adds a combination of load cases, or changes the one with that name.",
        required: &[
            ("name", Text, ""),
            ("factors", Text, "Such as 1.35 Dead + 1.5 Live."),
        ],
        optional: &[],
    },
    Operation {
        name: "create_ground_area",
        about: "Marks out part of some ground as being of another material, such as a path or a \
                lawn. It follows the ground up and down.",
        required: &[
            ("ground", Id, "The ground it is part of."),
            ("outline", Points, ""),
        ],
        optional: &[("material", Text, "Made if there is none of that name.")],
    },
    Operation {
        name: "label_contours",
        about: "Writes the height of each contour of some ground where a line between two places \
                crosses it, on the plans of its level.",
        required: &[("ground", Id, ""), ("from", Point, ""), ("to", Point, "")],
        optional: &[],
    },
    Operation {
        name: "create_terrain",
        about: "Adds ground with an outline. It slopes between any heights given.",
        required: &[LEVEL, ("outline", Points, "")],
        optional: &[
            ("points", Points, "Places where the height is known."),
            (
                "heights",
                Numbers,
                "The height above the level at each of those places.",
            ),
            (
                "height",
                Number,
                "At the corners of the outline. -150 if left out, just under the floors.",
            ),
        ],
    },
    Operation {
        name: "create_mass",
        about: "Adds a plain block for trying out the shape of a building. Its Gross Floor Area \
                parameter counts a floor on each level it passes.",
        required: &[LEVEL, ("outline", Points, ""), HEIGHT],
        optional: &[],
    },
    Operation {
        name: "build_from_mass",
        about: "Makes a floor on each level of a mass, or a flat roof on it, or a wall on each side.",
        required: &[
            ("mass", Id, ""),
            (
                "type",
                Id,
                "A floor, roof or wall type, which says what is made.",
            ),
        ],
        optional: &[],
    },
    Operation {
        name: "create_property_line",
        about: "Adds the edge of the land that belongs to the project.",
        required: &[LEVEL, ("outline", Points, "")],
        optional: &[],
    },
    Operation {
        name: "create_path_of_travel",
        about: "Adds the shortest way to walk between two places, through doors and round \
                furniture. Its Length and Walking Time parameters say how far it is.",
        required: &[LEVEL, ("from", Point, ""), ("to", Point, "")],
        optional: &[],
    },
    Operation {
        name: "create_extruded_roof",
        about: "Adds a roof shaped by its underside as seen from the side, the same all the way \
                along. It starts at a line across the building and goes back to the left of it.",
        required: &[
            LEVEL,
            ("across", Points, "Two points: the line across."),
            (
                "shape",
                Points,
                "From one side to the other: the distance along that line, then the height above \
                 the level.",
            ),
            ("depth", Number, ""),
        ],
        optional: &[
            (
                "curved",
                Flag,
                "Makes an arc through each three points, starting where the last ended.",
            ),
            ("type", Id, "Of the category Roofs. The first if left out."),
        ],
    },
    Operation {
        name: "create_spiral_stair",
        about: "Adds a stair that winds up round a centre to the next level, or by a height.",
        required: &[
            LEVEL,
            ("centre", Point, ""),
            (
                "foot",
                Point,
                "On the middle of its width. Sets how far out it is.",
            ),
        ],
        optional: &[
            ("width", Number, "900 if left out."),
            ("clockwise", Flag, "Going up, as seen from above."),
            TOP_LEVEL,
            HEIGHT,
            ("type", Id, "Of the category Stairs."),
        ],
    },
    Operation {
        name: "create_railing",
        about: "Adds a railing along a path.",
        required: &[LEVEL, ("path", Points, "")],
        optional: &[(
            "on",
            Id,
            "A stair, ramp, floor, roof or ground to go up and down with. Level if left out.",
        )],
    },
    Operation {
        name: "create_shaft",
        about: "Cuts a hole through every floor, ceiling and roof from a level up to another.",
        required: &[LEVEL, ("outline", Points, "")],
        optional: &[TOP_LEVEL, HEIGHT, FOLLOW],
    },
    Operation {
        name: "create_opening_through",
        about: "Cuts a hole through one floor, ceiling, roof or soffit and nothing else, such as \
                for a rooflight. The outline is where it comes out on top, as seen in plan.",
        required: &[
            ("host", Id, "What it goes through."),
            ("outline", Points, ""),
        ],
        optional: &[(
            "square",
            Flag,
            "Whether it is cut square to the slope of a roof, and not straight down.",
        )],
    },
    Operation {
        name: "join_roof",
        about: "Makes a roof stop where it goes into another, with only its largest part kept.",
        required: &[("roof", Id, "The one that stops.")],
        optional: &[(
            "to",
            Id,
            "The one it stops at. Without it, it goes on as drawn.",
        )],
    },
    Operation {
        name: "create_dormer",
        about: "Makes a small roof and the walls under it into a dormer on a main roof, and opens \
                the main roof inside them. Draw the small roof and its front and side walls \
                first, the roof and sides going back into the main roof, and the walls tall \
                enough to come out through it. Gives the opening, which follows them from then on.",
        required: &[
            ("main", Id, "The main roof."),
            ("small", Id, "The small roof."),
        ],
        optional: &[],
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
        name: "add_project_parameter",
        about: "Gives every element or type in some categories a parameter of the project's own, \
                which set_parameter then sets. rename and delete work on it too.",
        required: &[
            ("name", Text, ""),
            ("categories", Categories, "Such as Doors and Windows."),
        ],
        optional: &[
            (
                "holds",
                Text,
                "Text, Number, Whole number, Yes/No, Length, Area, Volume, Angle, Money or Link. Text if left out.",
            ),
            (
                "per_type",
                Flag,
                "One value for each type, rather than for each element.",
            ),
            (
                "group",
                Text,
                "The heading it is listed under, such as Construction. Identity Data if left out.",
            ),
            (
                "shared_guid",
                Text,
                "The GUID of a shared parameter, to have the same one as other projects.",
            ),
            (
                "about",
                Text,
                "What it is for, shown beside it. Up to 250 letters.",
            ),
        ],
    },
    Operation {
        name: "set_global_parameter",
        about: "Sets a value of the project as a whole, adding it if there is none of that name. \
                Lengths can drive dimensions, with drive_dimension. rename and delete work on \
                it too.",
        required: &[("name", Text, "")],
        optional: &[
            (
                "value",
                Anything,
                "In mm, m², m³ or degrees. A new one needs this, if it has no formula.",
            ),
            (
                "holds",
                Text,
                "For a new one: Length, Number, Whole number, Angle, Area, Volume, Money, \
                 Yes/No or Text. Length if left out.",
            ),
            (
                "formula",
                Text,
                "Such as Bay / 2 + 100 mm, using others by name. Empty to have none.",
            ),
            (
                "group",
                Text,
                "The heading it is listed under. Other if left out.",
            ),
        ],
    },
    Operation {
        name: "drive_dimension",
        about: "Makes a length of a dimension what a global parameter says, moving what it \
                measures, then and whenever that changes.",
        required: &[("dimension", Id, "")],
        optional: &[
            (
                "by",
                Text,
                "The global parameter's name. Lets it go if left out.",
            ),
            (
                "says",
                Text,
                "Instead of by: the global parameter that is to say how long it is, whatever that \
                 comes to. Formulas can use it, but it cannot drive dimensions.",
            ),
            (
                "length",
                Number,
                "Which of its lengths, counting along it from 1. The first if left out.",
            ),
        ],
    },
    Operation {
        name: "change_project_parameter",
        about: "Changes which categories have a project parameter, its heading or what is said about \
                it. Whatever no \
                longer has it loses its value.",
        required: &[("parameter", Id, "")],
        optional: &[
            ("categories", Categories, "All that are to have it."),
            ("group", Text, "The heading it is listed under."),
            (
                "about",
                Text,
                "What it is for, shown beside it. Up to 250 letters.",
            ),
        ],
    },
    Operation {
        name: "set_curtain_grid",
        about: "Puts the grid lines of one curtain wall where they are told to be, rather than \
                spaced evenly by its type. With neither list it goes back to its type.",
        required: &[("wall", Id, "")],
        optional: &[
            ("upright", Numbers, "Distances from the start of the wall."),
            ("level", Numbers, "Heights above the foot of the wall."),
        ],
    },
    Operation {
        name: "set_curtain_panel",
        about: "Changes what one panel of a curtain wall is.",
        required: &[
            ("wall", Id, ""),
            (
                "at",
                Point,
                "A place on it: how far from the start of the wall, and up from its foot.",
            ),
            (
                "panel",
                Text,
                "\"glass\", \"solid\", \"empty\" or \"wall\", for one like a wall type.",
            ),
        ],
        optional: &[("type", Id, "The wall type that a \"wall\" panel is like.")],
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
        name: "array",
        about: "Places several copies, each the same distance on from the last, or the same angle \
                round a centre.",
        required: &[
            ("ids", Ids, ""),
            (
                "count",
                Number,
                "How many there are in the end, the original included.",
            ),
        ],
        optional: &[
            ("by", Point, "How far east and north from each to the next."),
            ("centre", Point, "To go round instead, with angle."),
            (
                "angle",
                Number,
                "Degrees anticlockwise from each to the next.",
            ),
            (
                "linked",
                Flag,
                "Keeps the copies alike, so that set_array_count can change how many there are.",
            ),
        ],
    },
    Operation {
        name: "set_array_count",
        about: "Changes how many there are in an array that was made linked.",
        required: &[
            ("id", Id, "Anything in it."),
            ("count", Number, "How many there are in the end."),
        ],
        optional: &[],
    },
    Operation {
        name: "scale",
        about: "Makes walls, floors and lines larger or smaller in plan about a point. Doors, \
                furniture and the like keep their size.",
        required: &[
            ("ids", Ids, ""),
            ("about", Point, "The point that stays where it is."),
            ("factor", Number, "Such as 2 for twice the size."),
        ],
        optional: &[],
    },
    Operation {
        name: "pin",
        about: "Holds elements where they are, so that they cannot be moved or deleted.",
        required: &[("ids", Ids, "")],
        optional: &[("pinned", Flag, "False lets them go. True if left out.")],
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
        name: "set_material",
        about: "Says how a material looks, adding it if there is none of that name. Give it to \
                things as the material of a layer of their type.",
        required: &[("name", Text, "")],
        optional: &[
            (
                "surface",
                Text,
                "Plain, Plaster, Concrete, Brickwork, Blockwork, Stone, Timber, Boards, Tiles, \
                 Roof tiles, Metal, Glass, Grass, Gravel or Carpet.",
            ),
            (
                "hatch",
                Text,
                "What drawings fill it with where they cut it: None, Diagonal, Double diagonal, \
                 Crosshatch, Close diagonal, Broken diagonal, Grain, Diamonds, Dots, Specks \
                 or one of the project's own patterns. What is usual for the surface if not given.",
            ),
            (
                "face",
                Text,
                "What plans fill it with where it is seen and not cut, as the top of a floor or \
                 the underside of a ceiling: None, Tiles 600 × 600, Tiles 1200 × 600, or any of \
                 those for \"hatch\".",
            ),
            (
                "colour",
                Numbers,
                "Red, green and blue, each from 0 to 255.",
            ),
            ("description", Text, ""),
            ("manufacturer", Text, ""),
            (
                "keynote",
                Text,
                "The key of the keynote that says what it is.",
            ),
        ],
    },
    Operation {
        name: "set_pattern",
        about: "Makes a pattern of parallel lines, or a grid of them, for set_material to hatch \
                things with. Changes the one of that name if the project has it.",
        required: &[
            ("name", Text, ""),
            ("angle", Number, "Anticlockwise from the right, in degrees."),
            ("spacing", Number, "Between lines, in millimetres."),
        ],
        optional: &[
            (
                "across",
                Number,
                "Between lines at right angles to those, if there are any.",
            ),
            (
                "real",
                Flag,
                "True if the spacing is of real things, such as tiles, and not on paper.",
            ),
        ],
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
        about: "Makes elements a group that can be placed again, with any text, tags and dimensions given that are on one plan of its level. What it makes is the group.",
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
        name: "set_coordinates",
        about: "Says what a survey has for one place in the plan, and which way true north is. \
                Survey coordinates and IFC files go by them. Anything left out stays.",
        required: &[],
        optional: &[
            ("at", Point, "The place in the plan that the survey knows."),
            ("east", Number, "What the survey has for it, in metres."),
            ("north", Number, "The same, in metres."),
            (
                "height",
                Number,
                "What the survey has for a height of 0 in the project, in metres.",
            ),
            (
                "true_north",
                Number,
                "Degrees clockwise from up the plan to true north.",
            ),
            ("grid", Text, "The survey's grid, such as EPSG:27700."),
            ("forget", Flag, "True forgets the survey point first."),
        ],
    },
    Operation {
        name: "set_room_measurement",
        about: "Changes how the areas and volumes of all rooms are worked out. Anything left \
                out stays.",
        required: &[],
        optional: &[
            (
                "edge",
                Text,
                "How far into walls rooms go: \"Wall finish\", \"Wall centre\", \"Wall core\" \
                 or \"Centre of wall core\".",
            ),
            (
                "areas_only",
                Flag,
                "True takes volumes as if each room had a flat top at its limit.",
            ),
        ],
    },
    Operation {
        name: "set_energy_settings",
        about: "Changes what heat loads and the energy model assume. Anything left out stays.",
        required: &[],
        optional: &[
            ("winter_outside", Number, "In °C, as are the next three."),
            ("winter_inside", Number, ""),
            ("summer_outside", Number, ""),
            ("summer_inside", Number, ""),
            ("air_changes", Number, "An hour, when in use."),
            ("leakage", Number, "Air changes an hour when not in use."),
            ("gains", Number, "People and equipment, in W/m²."),
            ("wall_u", Number, "In W/m²K, as are the next four."),
            ("window_u", Number, ""),
            ("door_u", Number, ""),
            ("roof_u", Number, ""),
            ("floor_u", Number, "Of floors on the ground."),
            (
                "solar_share",
                Number,
                "Of the sun that comes through glass, from 0 to 1.",
            ),
            ("latitude", Number, "In degrees north."),
            ("longitude", Number, "In degrees east."),
            (
                "north",
                Number,
                "Degrees clockwise from up the plan to true north.",
            ),
            (
                "temperatures",
                Numbers,
                "The mean outside in each of the twelve months, in °C.",
            ),
            (
                "sunshine",
                Numbers,
                "On level ground on a usual day of each month, in kWh/m².",
            ),
            ("hours", Number, "In use each week."),
            (
                "storage",
                Number,
                "Heat held, in kJ/K for each m² of floor.",
            ),
            ("heating_efficiency", Number, "Heat for each unit bought."),
            (
                "cooling_efficiency",
                Number,
                "Cooling for each unit bought.",
            ),
        ],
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
            (
                "keynotes",
                Text,
                "What keynotes stand for, such as `F10 = Facing brick; P20 = Skirting`. Replaces what was there.",
            ),
        ],
    },
];

/// Every operation there is.
fn all_operations() -> impl Iterator<Item = &'static Operation> {
    OPERATIONS.iter().chain(sheets::OPERATIONS)
}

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
            Calculations => json!({"type": "array", "items": {
                "type": "object",
                "properties": {
                    "heading": {"type": "string"},
                    "formula": {"type": "string"},
                    "percentage": {"type": "boolean",
                                   "description": "Show it as a percentage of the total."},
                    "of_each": {"type": "string",
                                "description": "A column: percentages of the total for each \
                                                thing it says, such as Level."},
                },
                "required": ["heading", "formula"],
                "additionalProperties": false,
            }}),
            Categories => json!({"type": "array", "items": {"type": "string"}}),
            Number => json!({"type": "number"}),
            Flag => json!({"type": "boolean"}),
            Point => point_schema(""),
            Points => points(),
            Lines => json!({"type": "array", "items": points()}),
            Numbers => json!({"type": "array", "items": {"type": "number"}}),
            Slopes => json!({"type": "array", "items": {"type": ["number", "null"]}}),
            Layers => json!({"type": "array", "items": {
                "type": "object",
                "properties": {
                    "thickness": {"type": "number"},
                    "material": {"type": "string", "description": "Made if there is none of that name."},
                    "structural": {"type": "boolean", "description": "Part of what holds it up. These must be next to each other."},
                    "wraps": {"type": "boolean", "description": "Whether a finish of a wall turns the corner, where Wrapping at Openings and Wrapping at Ends say that layers do. It does unless this is false."},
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
    let all = all_operations().map(|o| {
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
        let known = all_operations().find(|o| o.name == op);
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
pub struct Problem(pub String);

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
pub(crate) fn kind_of(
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

/// The type that was asked for, or the first of a category.
fn first_kind(
    t: &Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    category: Category,
) -> Result<ElementId, Problem> {
    let given = kind_of(t, names, a, |c| c == category)?;
    let first = || t.types_in(category).first().copied();
    given
        .or_else(first)
        .ok_or_else(|| format!("there are no types of {}", category.name()).into())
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
            let mut line = Line2::new(a.point("from")?, a.point("to")?);
            if a.get("through").is_some() {
                line = Line2::through(line.start, a.point("through")?, line.end);
            }
            let mut parts = vec![line];
            if a.get("then").is_some() {
                for to in a.points("then")? {
                    parts.push(Line2::new(parts[parts.len() - 1].end, to));
                }
            }
            one(t.create_jointed_grid(a.optional("name")?, &parts)?)
        }
        "create_reference_plane" => {
            let line = Line2::new(a.point("from")?, a.point("to")?);
            let name = a.optional("name")?;
            one(match (a.get("from_height"), a.get("to_height")) {
                (None, None) => t.create_reference_plane(name, line)?,
                (Some(_), Some(_)) => {
                    let heights = [a.number("from_height")?, a.number("to_height")?];
                    t.create_sloping_plane(name, line, heights)?
                }
                _ => return Err("give both heights or neither".into()),
            })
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
                match a.flag("base")? {
                    true => t.attach_base(wall, Some(to))?,
                    false => t.attach_top(wall, Some(to))?,
                }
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
            if a.get("top_level").is_some() {
                let upper = a.level(t, names, "top_level")?;
                t.set_parameter(room, BuiltIn::UpperLimit, Value::Element(Some(upper)))?;
            }
            one(room)
        }
        "create_all_rooms" => {
            let level = a.level(t, names, "level")?;
            let model = BuildingModel::new(t);
            let mut made = vec![];
            for space in model.free_regions(t, level, None) {
                // Slivers between walls are not rooms.
                let free = space.area() > 0.5e6;
                if let Some(middle) = space.middle().filter(|_| free) {
                    made.push(t.create_room(level, middle)?);
                }
            }
            Ok(made)
        }
        "load_family" => {
            let name = a.text("name")?;
            let mut library = starter::LIBRARY.iter().chain(starter::SYMBOLS);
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
            let made = t.create_stair(kind, level, top, a.number("width")?, runs)?;
            if a.get("on_to").is_some() {
                let on_to = a.level(t, names, "on_to")?;
                t.continue_stair(made, Some(on_to))?;
            }
            one(made)
        }
        "set_stair_run" => {
            let id = a.id(t, names, "id")?;
            let run = a.number("run")?;
            if run < 1.0 || run.fract() != 0.0 {
                return Err("runs are counted from 1 at the foot".into());
            }
            let outline = vec![a.points("outline")?];
            t.set_stair_run(id, run as usize - 1, outline.into())?;
            one(id)
        }
        "set_wall_profile" => {
            let id = a.id(t, names, "id")?;
            let outline = match a.get("outline").is_some() {
                true => Some(vec![a.points("outline")?].into()),
                false => None,
            };
            t.set_wall_profile(id, outline)?;
            one(id)
        }
        "set_stair_landings" => {
            let id = a.id(t, names, "id")?;
            let outlines = match a.get("outlines").is_some() {
                true => Some(lines(a, "outlines")?.into()),
                false => None,
            };
            t.set_stair_landings(id, outlines)?;
            one(id)
        }
        "create_beams" => {
            let level = a.level(t, names, "level")?;
            let kind = first_kind(t, names, a, Category::StructuralFraming)?;
            let start = a.number_or("start_offset", 0.0)?;
            let ends = [start, a.number_or("end_offset", start)?];
            let points = a.points("points")?;
            if points.len() < 2 {
                return Err("beams need at least two points".into());
            }
            let lines = points.windows(2).map(|w| Line2::new(w[0], w[1]));
            let beams = lines.map(|line| t.create_beam(kind, level, line, ends));
            Ok(beams.collect::<Result<_, _>>()?)
        }
        "create_structural_columns" => {
            let level = a.level(t, names, "level")?;
            let kind = first_kind(t, names, a, Category::StructuralColumns)?;
            let top = match (top(t, names, a)?, next_level(t, level)) {
                (Some(top), _) => top,
                (None, Some(level)) => TopConstraint::Level { level, offset: 0.0 },
                (None, None) => TopConstraint::Unconnected { height: 3000.0 },
            };
            let rotation = a.number_or("rotation", 0.0)?.to_radians();
            let posts = a.points("at")?.into_iter();
            let posts = posts.map(|at| t.create_post(kind, level, top, at, rotation));
            Ok(posts.collect::<Result<_, _>>()?)
        }
        "create_beam_system" => {
            let level = a.level(t, names, "level")?;
            let kind = first_kind(t, names, a, Category::BeamSystems)?;
            let direction = a.number_or("direction", 0.0)?.to_radians();
            let spacing = a.number_or("spacing", 400.0)?;
            one(t.create_beam_system(kind, level, a.point("at")?, direction, spacing)?)
        }
        "create_footings" => {
            let wanted = |t: &Transaction<'_>, strip: bool| {
                let given = kind_of(t, names, a, |c| c == Category::Foundations)?;
                let mut all = t.types_in(Category::Foundations).into_iter();
                let suits = |k: &ElementId| {
                    let kind = t.structural_type(*k);
                    matches!(kind, Some(StructuralType::Strip { .. })) == strip
                };
                let found = given.or_else(|| all.find(suits));
                found.ok_or(Problem::from("there is no type of footing for that"))
            };
            let mut made = vec![];
            if a.get("at").is_some() {
                let (kind, level) = (wanted(t, false)?, a.level(t, names, "level")?);
                for at in a.points("at")? {
                    made.push(t.create_pad(kind, level, at)?);
                }
            }
            if a.get("walls").is_some() {
                let kind = wanted(t, true)?;
                for wall in a.ids(t, names, "walls")? {
                    made.push(t.create_strip(kind, wall)?);
                }
            }
            match made.is_empty() {
                true => Err("give at, with level, or walls".into()),
                false => Ok(made),
            }
        }
        "create_wall_trim" => {
            let trim = |c| matches!(c, Category::WallSweeps | Category::WallReveals);
            let kind = kind_of(t, names, a, trim)?.ok_or(Problem::from("it needs a type"))?;
            let (up, interior) = (a.number_or("height", 0.0)?, a.flag("interior")?);
            let walls = a.ids(t, names, "ids")?.into_iter();
            let made = walls.map(|wall| t.create_wall_trim(kind, wall, interior, up));
            Ok(made.collect::<Result<_, _>>()?)
        }
        "create_edging" => {
            let edge = |c| {
                use Category::{Fascias, Gutters, SlabEdges};
                matches!(c, Fascias | Gutters | SlabEdges)
            };
            let kind = kind_of(t, names, a, edge)?.ok_or(Problem::from("it needs a type"))?;
            let category = t.category(kind)?;
            let mut made = vec![];
            for host in a.ids(t, names, "ids")? {
                let edges = match a.get("at") {
                    None => t.level_edges(host)?,
                    Some(_) => {
                        let level = t.level_of(host);
                        let level = level.ok_or(Problem::from("that stands on no level"))?;
                        let near = a.points("at")?.into_iter();
                        let near = near.filter_map(|p| t.edge_near(category, level, p, 100.0));
                        near.filter(|(id, _)| *id == host).map(|(_, e)| e).collect()
                    }
                };
                made.push(t.create_edging(kind, host, &edges)?);
            }
            Ok(made)
        }
        "create_rebar" => {
            let kind = first_kind(t, names, a, Category::Rebar)?;
            let (spacing, cover) = (a.number_or("spacing", 200.0)?, a.number_or("cover", 35.0)?);
            let hosts = a.ids(t, names, "ids")?.into_iter();
            let bars = hosts.map(|host| t.create_rebar(kind, host, spacing, cover));
            Ok(bars.collect::<Result<_, _>>()?)
        }
        "create_connections" => {
            let kinds = t.types_in(Category::Connections);
            let of = |wanted| {
                let mut kinds = kinds.iter().copied();
                let found = kinds.find(|k| {
                    matches!(t.structural_type(*k), Some(StructuralType::Connection { kind, .. }) if kind == wanted)
                });
                found.ok_or(Problem::from("there is no type of connection for that"))
            };
            let (end, base) = (
                of(ConnectionKind::EndPlate)?,
                of(ConnectionKind::BasePlate)?,
            );
            let mut made = vec![];
            for id in a.ids(t, names, "ids")? {
                match t.category(id)? {
                    Category::StructuralColumns => made.push(t.create_connection(base, id, 0)?),
                    _ => {
                        for which in 0..2 {
                            made.push(t.create_connection(end, id, which)?);
                        }
                    }
                }
            }
            Ok(made)
        }
        "create_runs" => {
            let kinds = [
                ("duct", RunKind::Duct),
                ("round duct", RunKind::RoundDuct),
                ("pipe", RunKind::Pipe),
                ("cable tray", RunKind::CableTray),
                ("conduit", RunKind::Conduit),
            ];
            let wanted = a.text("kind")?;
            let found = kinds.iter().find(|(n, _)| n.eq_ignore_ascii_case(wanted));
            let kind = found
                .ok_or_else(|| format!("{wanted:?} is not a kind of run"))?
                .1;
            let level = a.level(t, names, "level")?;
            let wanted = a.text("system")?;
            let systems = t.systems_for(kind);
            let named = |s: &&ElementId| t.name(**s).is_ok_and(|n| n.eq_ignore_ascii_case(wanted));
            let system = systems.iter().find(named).copied().ok_or_else(|| {
                let names: Vec<_> = systems.iter().filter_map(|s| t.name(*s).ok()).collect();
                format!(
                    "{wanted:?} is not a system for that. There are: {}",
                    names.join(", ")
                )
            })?;
            let given = kind_of(t, names, a, |c| c == kind.category())?;
            let mut types = t.types_in(kind.category()).into_iter();
            let type_id = given.or_else(|| types.find(|k| t.run_kind(*k) == Some(kind)));
            let type_id = type_id.ok_or("there are no types of that")?;
            let usual = kind.usual_size();
            let size = match kind.is_round() {
                true => [a.number_or("diameter", usual[0])?; 2],
                false => [
                    a.number_or("width", usual[0])?,
                    a.number_or("height", usual[1])?,
                ],
            };
            let points = a.points("points")?;
            let heights = a.numbers("heights")?;
            let heights = heights.unwrap_or_else(|| vec![2700.0; points.len()]);
            if points.len() < 2 || heights.len() != points.len() {
                return Err("give at least two points, and a height for each".into());
            }
            let ends: Vec<_> = points.into_iter().zip(heights).collect();
            let runs = ends.windows(2);
            let runs = runs.map(|w| t.create_run(type_id, level, system, [w[0], w[1]], size));
            Ok(runs.collect::<Result<_, _>>()?)
        }
        "create_circuit" => {
            let (panel, devices) = (a.id(t, names, "panel")?, set(t, names, a)?);
            one(t.create_circuit(panel, &devices, a.number_or("rating", 32.0)?)?)
        }
        "create_load" => {
            let wanted = a.text("case")?;
            let cases = t.load_cases();
            let mut named = cases
                .iter()
                .filter(|(_, c)| c.name.eq_ignore_ascii_case(wanted));
            let case = named.next().map(|(id, _)| *id);
            let case = case.ok_or_else(|| format!("there is no load case {wanted:?}"))?;
            let force = a.number("force")?;
            let kind = match a.get("at") {
                Some(_) => LoadKind::Point {
                    force,
                    at: a.number("at")?,
                },
                None => LoadKind::Spread(force),
            };
            let wanted = a.optional("direction")?.unwrap_or("Down");
            let mut all = LoadDirection::ALL.into_iter();
            let direction = all.find(|d| d.name().eq_ignore_ascii_case(wanted));
            let direction = direction.ok_or("\"direction\" must be Down, East or North")?;
            let loads = a.ids(t, names, "ids")?.into_iter().map(|member| {
                t.create_load(Load {
                    member,
                    case,
                    kind,
                    direction,
                })
            });
            Ok(loads.collect::<Result<_, _>>()?)
        }
        "set_combination" => one(t.set_combination(a.text("name")?, a.text("factors")?)?),
        "create_terrain" => {
            let (level, outline) = (a.level(t, names, "level")?, a.points("outline")?);
            let points = a.get("points").map(|_| a.points("points")).transpose()?;
            let points = points.unwrap_or_default();
            let heights = a.numbers("heights")?.unwrap_or_default();
            if points.len() != heights.len() {
                return Err("give a height for each of the points".into());
            }
            let corner = a.number_or("height", -150.0)?;
            let corners = outline.iter().map(|p| (*p, corner));
            let known = |p: &paramaxis_core::Point2| points.contains(p);
            let corners: Vec<_> = corners.filter(|(p, _)| !known(p)).collect();
            let spots = points.iter().copied().zip(heights).chain(corners);
            let spots = spots.collect();
            one(t.create_terrain(level, outline, spots)?)
        }
        "create_ground_area" => {
            let ground = a.id(t, names, "ground")?;
            let material = match a.optional("material")? {
                Some(name) => Some(material(t, name)?),
                None => None,
            };
            one(t.create_ground_area(ground, a.points("outline")?, material)?)
        }
        "label_contours" => {
            let ground = a.id(t, names, "ground")?;
            one(t.create_contour_labels(ground, [a.point("from")?, a.point("to")?])?)
        }
        "create_mass" => {
            let level = a.level(t, names, "level")?;
            one(t.create_mass(level, a.points("outline")?, a.number("height")?)?)
        }
        "build_from_mass" => {
            let mass = a.id(t, names, "mass")?;
            let able =
                |c: Category| matches!(c, Category::Floors | Category::Roofs | Category::Walls);
            let kind = kind_of(t, names, a, able)?.ok_or("\"type\" is missing")?;
            Ok(match t.category(kind)? {
                Category::Walls => t.walls_from_mass(mass, kind)?,
                _ => t.slabs_from_mass(mass, kind)?,
            })
        }
        "create_property_line" => {
            let level = a.level(t, names, "level")?;
            one(t.create_property_line(level, a.points("outline")?)?)
        }
        "create_path_of_travel" => {
            let level = a.level(t, names, "level")?;
            let model = paramaxis_core::BuildingModel::new(t);
            let way = t.way_between(&model, level, [a.point("from")?, a.point("to")?]);
            one(t.create_travel(level, way.ok_or("there is no way through")?)?)
        }
        "create_extruded_roof" => {
            let level = a.level(t, names, "level")?;
            let kind = kind_of(t, names, a, |c| c == Category::Roofs)?;
            let kind = kind.unwrap_or_else(|| t.types_in(Category::Roofs)[0]);
            let [from, to] = a.points("across")?[..] else {
                return Err("\"across\" must be two points".into());
            };
            let (shape, depth) = (a.points("shape")?, a.number("depth")?);
            let curved = a.flag("curved")?;
            let across = Line2::new(from, to);
            one(t.create_extruded_roof(kind, level, across, &shape, depth, curved)?)
        }
        "create_spiral_stair" => {
            let level = a.level(t, names, "level")?;
            let given = kind_of(t, names, a, |c| c == Category::Stairs)?;
            let kind = given.or_else(|| t.types_in(Category::Stairs).first().copied());
            let kind = kind.ok_or("there are no stair types")?;
            let here = t.elevation(level)?;
            let next = || {
                let mut above = t.levels().into_iter();
                above.find(|l| t.elevation(*l).is_ok_and(|z| z > here + 1.0))
            };
            let top = match top(t, names, a)? {
                Some(top) => top,
                None => TopConstraint::Level {
                    level: next().ok_or("give top_level or height")?,
                    offset: 0.0,
                },
            };
            let ends = [a.point("foot")?, a.point("centre")?];
            let clockwise = a.flag("clockwise")?;
            let width = a.number_or("width", 900.0)?;
            one(t.create_spiral_stair(kind, level, top, width, ends, clockwise)?)
        }
        "create_railing" => {
            let level = a.level(t, names, "level")?;
            let made = t.create_railing(level, a.points("path")?)?;
            if a.get("on").is_some() {
                let on = a.id(t, names, "on")?;
                t.host_railing(made, Some(on))?;
            }
            one(made)
        }
        "create_shaft" => {
            let level = a.level(t, names, "level")?;
            let top = top(t, names, a)?.ok_or("give top_level or height")?;
            let made = t.create_shaft(level, 0.0, top, vec![a.points("outline")?])?;
            follow(t, names, a, made)?;
            one(made)
        }
        "create_opening_through" => {
            let through = Through {
                host: a.id(t, names, "host")?,
                is_square: a.flag("square")?,
            };
            one(t.create_opening_through(through, vec![a.points("outline")?])?)
        }
        "join_roof" => {
            let to = a.get("to").map(|_| a.id(t, names, "to")).transpose()?;
            t.join_roof(a.id(t, names, "roof")?, to)?;
            Ok(vec![])
        }
        "create_dormer" => {
            let (main, small) = (a.id(t, names, "main")?, a.id(t, names, "small")?);
            one(t.create_dormer(main, small)?)
        }
        "create_type" => create_type(t, names, a),
        "set_parameter" => {
            for id in a.ids(t, names, "ids")? {
                set_parameter(t, names, id, a)?;
            }
            Ok(vec![])
        }
        "add_project_parameter" => {
            let wanted = a.optional("holds")?.unwrap_or("Text");
            let mut kinds = ProjectParameter::KINDS.into_iter();
            let kind = kinds.find(|k| k.name().eq_ignore_ascii_case(wanted));
            let kind = kind.ok_or_else(|| {
                let kinds = ProjectParameter::KINDS.map(DataType::name);
                format!("{wanted:?} cannot be held. These can: {}", kinds.join(", "))
            })?;
            let scope = match a.flag("per_type")? {
                true => ParameterScope::Type,
                false => ParameterScope::Instance,
            };
            let shared = match a.optional("shared_guid")? {
                Some(text) => {
                    Some(SharedGuid::read(text).ok_or_else(|| format!("{text:?} is not a GUID"))?)
                }
                None => None,
            };
            let def = NewParameter {
                group: group(a)?.unwrap_or(ParameterGroup::IdentityData),
                shared,
                about: a.optional("about")?.unwrap_or_default().trim().into(),
                ..NewParameter::new(a.text("name")?.trim(), kind, scope)
            };
            let categories: Vec<_> = a.categories("categories")?.into_iter().collect();
            one(t.add_project_parameter(def, &open_to(categories)?)?)
        }
        "set_global_parameter" => {
            let name = a.text("name")?.trim();
            let id = match global(t, name) {
                Some(id) => id,
                None => {
                    let wanted = a.optional("holds")?.unwrap_or("Length");
                    let mut kinds = GLOBAL_KINDS.into_iter();
                    let kind = kinds.find(|k| k.name().eq_ignore_ascii_case(wanted));
                    let kind = kind.ok_or_else(|| {
                        let kinds = GLOBAL_KINDS.map(DataType::name);
                        format!("{wanted:?} cannot be held. These can: {}", kinds.join(", "))
                    })?;
                    let has_formula = a.optional("formula")?.is_some();
                    let value = match a.get("value").is_none() && has_formula {
                        true => Value::starting(kind),
                        false => value_of(t, names, a, (kind, ParameterGroup::Other))?,
                    };
                    t.add_global_parameter(name, value)?
                }
            };
            if let Some(formula) = a.optional("formula")? {
                let formula = formula.trim();
                t.set_formula(id, (!formula.is_empty()).then_some(formula))?;
            }
            if a.get("value").is_some() && t.formula(id)?.is_none() {
                let kind = t.global_kind(id)?;
                let value = value_of(t, names, a, (kind, ParameterGroup::Other))?;
                t.set_global_value(id, value)?;
            }
            if let Some(group) = group(a)? {
                t.set_global_group(id, group)?;
            }
            one(id)
        }
        "drive_dimension" => {
            let id = a.id(t, names, "dimension")?;
            let found = |name: &str| {
                let found = global(t, name.trim());
                found.ok_or_else(|| format!("there is no global {name:?}"))
            };
            let hold = match (a.optional("by")?, a.optional("says")?) {
                (None, None) => Hold::Free,
                (Some(name), None) => Hold::By(found(name)?),
                (None, Some(name)) => Hold::Tells(found(name)?),
                _ => return Err("give by or says, not both".to_string().into()),
            };
            let lengths = t.held_lengths(id);
            let which = a.number_or("length", 1.0)?;
            let found = (which >= 1.0 && which.fract() == 0.0).then(|| which as usize - 1);
            let found = found
                .and_then(|i| lengths.get(i))
                .ok_or_else(|| format!("that has {} lengths to choose from", lengths.len()))?;
            t.hold_length(id, found.between, hold)?;
            Ok(vec![])
        }
        "change_project_parameter" => {
            let id = a.id(t, names, "parameter")?;
            let mut new = t.project_parameter(id)?;
            if a.get("categories").is_some() {
                let wanted = a.categories("categories")?.into_iter().collect();
                new.categories = open_to(wanted)?.into_iter().collect();
            }
            new.group = group(a)?.unwrap_or(new.group);
            if let Some(about) = a.optional("about")? {
                new.about = about.trim().into();
            }
            t.edit_project_parameter(id, new)?;
            Ok(vec![])
        }
        "set_curtain_grid" => {
            let wall = a.id(t, names, "wall")?;
            let lines = [
                (Way::Upright, a.numbers("upright")?),
                (Way::Level, a.numbers("level")?),
            ];
            if lines.iter().all(|(_, at)| at.is_none()) {
                t.reset_glazing(wall)?;
                return Ok(vec![]);
            }
            t.edit_glazing(wall, |grid, size| {
                for (way, at) in &lines {
                    if let Some(at) = at {
                        grid.set_lines(size, *way, at)?;
                    }
                }
                Ok(())
            })?;
            Ok(vec![])
        }
        "set_curtain_panel" => {
            let (wall, at) = (a.id(t, names, "wall")?, a.point("at")?);
            let wanted = a.text("panel")?;
            let mut all = Panel::ALL.into_iter();
            let panel = all.find(|p| p.name().eq_ignore_ascii_case(wanted));
            let panel = match panel {
                Some(panel) => panel,
                None if wanted.eq_ignore_ascii_case("wall") => Panel::Wall(a.id(t, names, "type")?),
                None => return Err("\"panel\" must be glass, solid, empty or wall".into()),
            };
            t.edit_glazing(wall, |grid, size| grid.set_panel(size, at, panel))?;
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
        "array" => {
            let ids = set(t, names, a)?;
            let count = a.number("count")?;
            if count.fract() != 0.0 || !(2.0..=500.0).contains(&count) {
                return Err("\"count\" must be between 2 and 500".into());
            }
            if a.get("linked").is_some() && a.flag("linked")? {
                let step = match (a.get("by"), a.get("centre")) {
                    (Some(_), None) => ArrayStep::Row(a.point("by")?),
                    (None, Some(_)) => ArrayStep::Ring(a.point("centre")?, a.number("angle")?),
                    _ => return Err("give either by, or centre and angle".into()),
                };
                return Ok(t.create_array(&ids, step, count as u32, ArrayKeeps::Step)?);
            }
            let mut made = vec![];
            for i in 1..count as u32 {
                let times = f64::from(i);
                let transform = match (a.get("by"), a.get("centre")) {
                    (Some(_), None) => {
                        let by = a.point("by")?;
                        Transform::translation(by.x * times, by.y * times)
                    }
                    (None, Some(_)) => {
                        let turn = a.number("angle")?.to_radians();
                        Transform::rotation(a.point("centre")?, turn * times)
                    }
                    _ => return Err("give either by, or centre and angle".into()),
                };
                made.extend(t.copy(&ids, &transform)?);
            }
            Ok(made)
        }
        "set_array_count" => {
            let group = t.group_of(a.id(t, names, "id")?);
            let group = group.ok_or("that is not in an array")?;
            let count = a.number("count")?;
            if count.fract() != 0.0 || !(2.0..=500.0).contains(&count) {
                return Err("\"count\" must be between 2 and 500".into());
            }
            Ok(t.set_array_count(group, count as u32)?)
        }
        "scale" => {
            t.scale(&set(t, names, a)?, a.point("about")?, a.number("factor")?)?;
            Ok(vec![])
        }
        "pin" => {
            let pinned = a.get("pinned").is_none() || a.flag("pinned")?;
            t.set_pinned(&set(t, names, a)?, pinned)?;
            Ok(vec![])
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
        "set_material" => {
            let id = material(t, a.text("name")?)?;
            let mut new = t.material(id)?.clone();
            if let Some(name) = a.optional("surface")? {
                let found = Texture::named(name);
                let found = found.ok_or_else(|| format!("there is no surface called {name:?}"))?;
                new.coat.set_texture(found);
            }
            if let Some(name) = a.optional("hatch")? {
                let found = t.hatch_named(name);
                new.coat.hatch =
                    found.ok_or_else(|| format!("there is no hatch called {name:?}"))?;
            }
            if let Some(name) = a.optional("face")? {
                let found = t.hatch_named(name);
                new.coat.face =
                    found.ok_or_else(|| format!("there is no hatch called {name:?}"))?;
            }
            if let Some(parts) = a.numbers("colour")? {
                let fits = |v: &f64| v.fract() == 0.0 && (0.0..=255.0).contains(v);
                let [r, g, b] = parts[..] else {
                    return Err("\"colour\" must be three numbers".into());
                };
                if ![r, g, b].iter().all(fits) {
                    return Err("\"colour\" must be whole numbers from 0 to 255".into());
                }
                let [r, g, b] = [r, g, b].map(|v| v as u8);
                new.coat.color = Color { r, g, b };
            }
            for (key, field) in [
                ("description", &mut new.description),
                ("manufacturer", &mut new.manufacturer),
                ("keynote", &mut new.keynote),
            ] {
                if let Some(text) = a.optional(key)? {
                    *field = text.into();
                }
            }
            t.set_material(id, new)?;
            Ok(vec![id])
        }
        "set_pattern" => {
            let name = a.text("name")?;
            let across = a.get("across").map(|_| a.number("across")).transpose()?;
            let mut new = Pattern::plain(name, a.number("angle")?, a.number("spacing")?, across);
            new.is_real = a.flag("real")?;
            match t.hatch_named(name) {
                Some(Hatch::Own(id)) => {
                    t.set_pattern(id, new)?;
                    Ok(vec![id])
                }
                _ => one(t.add_pattern(new)?),
            }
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
        "set_coordinates" => {
            if a.get("forget").is_some() && a.flag("forget")? {
                t.set_survey_point(None)?;
            }
            let turn = t.survey().turn;
            t.set_true_north(a.number_or("true_north", turn)?)?;
            let keys = ["at", "east", "north", "height", "grid"];
            if keys.iter().any(|key| a.get(key).is_some()) {
                let mut point = t.survey_point().unwrap_or_default();
                if a.get("at").is_some() {
                    point.at = a.point("at")?;
                }
                for (key, field) in [
                    ("east", &mut point.east),
                    ("north", &mut point.north),
                    ("height", &mut point.height),
                ] {
                    *field = a.number_or(key, *field / 1000.0)? * 1000.0;
                }
                if a.get("grid").is_some() {
                    point.grid = a.text("grid")?.trim().into();
                }
                t.set_survey_point(Some(point))?;
            }
            Ok(vec![])
        }
        "set_room_measurement" => {
            let mut sums = t.room_sums();
            if let Some(name) = a.optional("edge")? {
                let all = paramaxis_core::RoomEdge::ALL.into_iter();
                let found = all
                    .clone()
                    .find(|e| e.name().eq_ignore_ascii_case(name.trim()));
                let names: Vec<_> = all.map(|e| format!("{:?}", e.name())).collect();
                sums.edge = found.ok_or_else(|| {
                    format!("there is no edge {name:?}. There are: {}", names.join(", "))
                })?;
            }
            if a.get("areas_only").is_some() {
                sums.areas_only = a.flag("areas_only")?;
            }
            t.set_room_sums(sums)?;
            Ok(vec![])
        }
        "set_energy_settings" => {
            let mut s = t.energy();
            for (key, field) in [
                ("winter_outside", &mut s.climate.winter_outside),
                ("winter_inside", &mut s.climate.winter_inside),
                ("summer_outside", &mut s.climate.summer_outside),
                ("summer_inside", &mut s.climate.summer_inside),
                ("air_changes", &mut s.climate.air_changes),
                ("gains", &mut s.climate.gains),
                ("wall_u", &mut s.climate.wall),
                ("window_u", &mut s.climate.window),
                ("door_u", &mut s.climate.door),
                ("roof_u", &mut s.climate.roof),
                ("floor_u", &mut s.climate.floor),
                ("solar_share", &mut s.climate.solar_share),
                ("leakage", &mut s.leakage),
                ("latitude", &mut s.latitude),
                ("longitude", &mut s.longitude),
                ("north", &mut s.north),
                ("hours", &mut s.hours),
                ("storage", &mut s.storage),
                ("heating_efficiency", &mut s.heating_efficiency),
                ("cooling_efficiency", &mut s.cooling_efficiency),
            ] {
                *field = a.number_or(key, *field)?;
            }
            for (key, field) in [
                ("temperatures", &mut s.temperatures),
                ("sunshine", &mut s.sunshine),
            ] {
                if let Some(given) = a.numbers(key)? {
                    let given = <[f64; 12]>::try_from(given);
                    *field = given.map_err(|_| format!("{key} needs twelve numbers"))?;
                }
            }
            s.created = true;
            t.set_energy(s)?;
            Ok(vec![])
        }
        "set_project_information" => {
            let mut info = t.project();
            for (key, field) in [
                ("name", &mut info.name),
                ("number", &mut info.number),
                ("client", &mut info.client),
                ("address", &mut info.address),
                ("status", &mut info.status),
                ("keynotes", &mut info.keynotes),
            ] {
                if let Some(text) = a.optional(key)? {
                    *field = text.trim().into();
                }
            }
            t.set_project(info)?;
            Ok(vec![])
        }
        _ => sheets::run(t, names, op, a),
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
    let category =
        category.ok_or("\"category\" must be Floors, Roofs, Ceilings or Roof Soffits")?;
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
    let arrow = ["slope_from", "slope_to", "rise"];
    let profile = match arrow.iter().any(|k| a.get(k).is_some()) {
        true => Some(RoofProfile::from(SlopeArrow {
            line: Line2::new(a.point("slope_from")?, a.point("slope_to")?),
            tail: 0.0,
            head: a.number("rise")?,
        })),
        false => None,
    };
    let boundary = Boundary {
        profile,
        loops,
        slopes,
        bulges: vec![],
    };
    let offset = a.number_or("offset", 0.0)?;
    let made = t.create_slab(kind, level, offset, boundary)?;
    follow(t, names, a, made)?;
    Ok(vec![made])
}

/// Has the edges of a floor, roof or shaft that run beside walls follow them.
fn follow(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    made: ElementId,
) -> Result<(), Problem> {
    if a.get("follow_walls").is_none() {
        return Ok(());
    }
    let walls = a.ids(t, names, "follow_walls")?;
    if walls.iter().any(|w| t.wall_geometry(*w).is_err()) {
        return Err("\"follow_walls\" must all be walls".into());
    }
    if t.follow_walls_beside(made, &walls)? == 0 {
        return Err("no edge runs the same way as any of those walls".into());
    }
    Ok(())
}

/// A layer: its thickness and material, whether it is structural, and whether
/// it wraps.
type Given = (f64, Option<ElementId>, bool, Option<bool>);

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
            layer.check(|k| ["thickness", "material", "structural", "wraps"].contains(&k))?;
            let material = match layer.optional("material")? {
                Some(name) => Some(material(t, name)?),
                None => None,
            };
            let structural = layer.flag("structural")?;
            let wraps = match layer.get("wraps") {
                Some(_) => Some(layer.flag("wraps")?),
                None => None,
            };
            layers.push((layer.number("thickness")?, material, structural, wraps));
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
        let part = |range: &[Given], function| {
            let layer = |(thickness, material, _, wraps): &Given| Layer {
                material: *material,
                wraps: *wraps,
                ..Layer::new(function, *thickness)
            };
            range.iter().map(layer).collect::<Vec<_>>()
        };
        let wrapping = t.structure(made)?.wrapping();
        let structure = WallStructure::new(
            part(&layers[..first], LayerFunction::Finish),
            part(&layers[first..=last], LayerFunction::Structure),
            part(&layers[last + 1..], LayerFunction::Finish),
        )?;
        t.set_structure(made, structure.with_wrapping(wrapping))?;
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

fn global(t: &Transaction<'_>, name: &str) -> Option<ElementId> {
    let mut all = t.global_parameters().into_iter();
    all.find(|id| t.name(*id).is_ok_and(|n| n.eq_ignore_ascii_case(name)))
}

/// What "value" gives for a parameter that holds a kind of thing.
pub fn value_of(
    t: &Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    (kind, group): (DataType, ParameterGroup),
) -> Result<Value, Problem> {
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
        Some(_) if group == ParameterGroup::Phasing => phase(t, names, a, "value").map(Some),
        Some(_) if kind == DataType::Element => Ok(Some(a.level(t, names, "value")?)),
        Some(_) => Ok(Some(a.id(t, names, "value")?)),
    };
    Ok(match kind {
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
    })
}

/// The heading that a parameter is to be listed under.
fn group(a: &Args<'_>) -> Result<Option<ParameterGroup>, Problem> {
    let Some(wanted) = a.optional("group")? else {
        return Ok(None);
    };
    let mut all = ParameterGroup::OPEN.into_iter();
    let found = all.find(|g| g.name().eq_ignore_ascii_case(wanted));
    found.map(Some).ok_or_else(|| {
        let all = ParameterGroup::OPEN.map(ParameterGroup::name);
        format!(
            "there is no heading {wanted:?}. There are: {}",
            all.join(", ")
        )
        .into()
    })
}

/// Refuses categories that cannot have parameters of one's own.
fn open_to(categories: Vec<Category>) -> Result<Vec<Category>, Problem> {
    let closed = |c: &&Category| ProjectParameter::open_to().all(|open| open != **c);
    match categories.iter().find(closed) {
        Some(c) => Err(format!("{} cannot be given parameters", c.name()).into()),
        None => Ok(categories),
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
    let value = value_of(t, names, a, (found.data_type, found.group))?;
    Ok(t.set_parameter(id, found.id, value)?)
}
