//! Views, what is written on them, and the sheets that they are put on.

use std::collections::BTreeSet;

use paramaxis_core::browse::Listed;
use paramaxis_core::{
    BuildingModel, BuiltIn, Calculation, Category, Color, ColorRow, ColorScheme, Column, Document,
    Draft, ElementId, Facing, Graphics, Line2, MarkShape, Note, OwnPhaseFilter, PaperSize,
    ParameterGroup, ParameterId, Part, PasteOn, PhaseFilter, Placed, Point2, Reference, Revision,
    Schedule, ScheduleField, SchedulePart, Share, Sheet, SheetShape, Shown, Side, Symbol,
    SymbolView, Transaction, ViewKind, ViewMark, ViewSettings, Viewport,
};
use serde_json::{Map, Value as Json, json};

use crate::args::Args;
use crate::edit::Kind::{
    Anything, Calculations, Flag, Id, Ids, Number, Numbers, Point, Points, Text,
};
use crate::edit::{Field, Operation, Problem, kind_of, value_of};
use crate::read::{at, tidy};
use crate::{Names, Outcome, Project};

const ANNOTATED: Field = (
    "view",
    Id,
    "A plan, by its number as list_views gives it, or a level for its floor plan; or an \
     elevation such as \"North\", or the number of a section.",
);
const PLACED: Field = (
    "view",
    Id,
    "The number of a plan, section, schedule or 3D view, or North, East, South, West, 3D or \
     Keynotes. A level stands for its floor plan.",
);
const SHEET: Field = ("sheet", Id, "");
const SHEET_FIELDS: [Field; 9] = [
    (
        "size",
        Text,
        "A0 to A4, or one of those and upright, such as \"A3 upright\", or \"title block\" to be as \
     large as that. A title block sets it if this is left out.",
    ),
    ("date", Text, ""),
    ("drawn_by", Text, ""),
    ("checked_by", Text, ""),
    (
        "title_block",
        Text,
        "One of the project's by name, or empty for the usual one.",
    ),
    (
        "revisions",
        Numbers,
        "The ids of all the revisions it has, besides those of clouds on its views.",
    ),
    (
        "guide_grid",
        Text,
        "One of the project's by name, which shows while working on it and is never printed, \
         or empty for none.",
    ),
    ("number", Text, "Such as A101. Each sheet has its own."),
    ("name", Text, ""),
];

pub const OPERATIONS: &[Operation] = &[
    Operation {
        name: "create_section",
        about: "Adds a section through the building. It looks to the left of the line. Plans \
                write its name before the start of the line, where a crop must leave room for it.",
        required: &[("from", Point, ""), ("to", Point, "")],
        optional: &[
            ("depth", Number, "How far it sees. 10000 if left out."),
            ("name", Text, ""),
        ],
    },
    Operation {
        name: "create_elevation",
        about: "Adds an elevation seen from a place in plan, such as one wall of a room from \
                inside it. In a room it shows that wall from floor to ceiling. Those from the \
                same place share a mark.",
        required: &[("level", Id, ""), ("at", Point, "")],
        optional: &[
            (
                "towards",
                Point,
                "A place that it looks towards. The nearest wall if left out.",
            ),
            ("name", Text, ""),
        ],
    },
    Operation {
        name: "create_drafting_view",
        about: "Adds a blank view for a detail that is drawn and not built, to draw on with \
                create_detail_lines and create_text. Points are in mm at full size, across and \
                up.",
        required: &[("name", Text, "")],
        optional: &[("scale", Number, "Such as 5, for 1:5. 10 if left out.")],
    },
    Operation {
        name: "create_legend",
        about: "Adds a blank view for a key to what is on the drawings. Unlike others it can be \
                on several sheets. Draw on it as on a drafting view, and with \
                create_legend_components.",
        required: &[("name", Text, "")],
        optional: &[("scale", Number, "Such as 20, for 1:20. 50 if left out.")],
    },
    Operation {
        name: "create_legend_components",
        about: "Shows a type on a legend, without building one: the layers of a wall, floor, \
                roof or ceiling, or a door, window or other family.",
        required: &[
            ("view", Id, "A legend."),
            ("type", Id, ""),
            (
                "at",
                Points,
                "Where each goes: the middle of its foot, or of all of it in plan.",
            ),
        ],
        optional: &[
            (
                "seen_from",
                Text,
                "above, front or side. Above if left out.",
            ),
            (
                "length",
                Number,
                "How much to show of a wall or the like, or of the wall round a door or window. \
                 1000 if left out.",
            ),
        ],
    },
    Operation {
        name: "place_symbols",
        about: "Puts a symbol on one view or sheet, as large on paper at any scale. load_family \
                loads those that overview lists. What each says, such as its letter, is one of \
                its parameters, for set_parameters.",
        required: &[
            (
                "view",
                Id,
                "A plan, elevation, section or drafting view, or the number of a sheet, where \
                 points are in mm on paper from its bottom left corner.",
            ),
            ("type", Id, "A type of symbol."),
            ("at", Points, "Where each goes."),
        ],
        optional: &[("rotation", Number, "Degrees anticlockwise.")],
    },
    Operation {
        name: "create_scale_bar",
        about: "Draws a bar of five parts that shows the scale of a view, and follows it.",
        required: &[
            ("view", Id, "A plan, elevation, section or drafting view."),
            ("at", Point, "Where its left end goes."),
        ],
        optional: &[],
    },
    Operation {
        name: "create_detail_lines",
        about: "Draws lines that are only on one view or sheet, each joined to the next.",
        required: &[
            (
                "view",
                Id,
                "A plan, elevation, section or drafting view, or the number of a sheet, where \
                 points are in mm on paper from its bottom left corner.",
            ),
            (
                "points",
                Points,
                "Two or more. On upright views those are across and up.",
            ),
        ],
        optional: &[
            ("closed", Flag, "Join the last point to the first."),
            ("dashed", Flag, ""),
        ],
    },
    Operation {
        name: "create_revision_cloud",
        about: "Draws a cloud round what a revision changed, on one view or sheet.",
        required: &[
            (
                "view",
                Id,
                "A plan, elevation, section or drafting view, or the number of a sheet.",
            ),
            (
                "points",
                Points,
                "Three or more corners, which the cloud goes round.",
            ),
        ],
        optional: &[(
            "revision",
            Number,
            "The id that create_revision or list_views gave. The latest if left out.",
        )],
    },
    Operation {
        name: "create_matchline",
        about: "Draws a matchline on a plan, where one part of a large building meets another.",
        required: &[("view", Id, "A plan."), ("points", Points, "Two or more.")],
        optional: &[(
            "everywhere",
            Flag,
            "Show it on every plan, not only this one.",
        )],
    },
    Operation {
        name: "create_view_reference",
        about: "Points from one view to another that there is already, such as from a section to \
                the drafting view of a detail in it. It says what that is called and where it is \
                on the sheets, and keeps up with both.",
        required: &[
            PLACED,
            (
                "refers_to",
                Id,
                "The view that it is to, given in the same way as the one it is on.",
            ),
            (
                "points",
                Points,
                "One, for words with their middle there. Otherwise two: opposite corners of a \
                 callout, the ends of a section line, which looks to its left, or where an \
                 elevation is seen from and what it looks towards.",
            ),
        ],
        optional: &[(
            "shape",
            Text,
            "callout, section or elevation, which takes two points. Only words if left out.",
        )],
    },
    Operation {
        name: "create_callout",
        about: "Adds a view of part of a plan, elevation or section at a larger scale, marked \
                on it.",
        required: &[
            PLACED,
            ("name", Text, ""),
            (
                "corners",
                Points,
                "Two opposite corners of what it shows. On an elevation or section those are mm \
                 across and up: across from the start of a section's line, or as x or y goes on \
                 an elevation, which is minus that on the north and west ones.",
            ),
        ],
        optional: &[(
            "scale",
            Number,
            "Such as 20, for 1:20. The next larger than the view it is of if left out.",
        )],
    },
    Operation {
        name: "duplicate_view",
        about: "Adds another plan, elevation, section, drafting view, legend or schedule like \
                one there is.",
        required: &[PLACED, ("name", Text, "")],
        optional: &[
            (
                "with_writing",
                Flag,
                "Copy the notes, tags and dimensions of a plan, elevation or section. The others \
                 always have theirs.",
            ),
            (
                "as_part",
                Flag,
                "It shares what is written on the first, now and later. For a plan too big for \
                 one sheet: crop each part to what its own sheet shows.",
            ),
        ],
    },
    Operation {
        name: "set_view",
        about: "Changes how large a plan, elevation or section is drawn, and how much of it is \
                shown.",
        required: &[PLACED],
        optional: &[
            ("scale", Number, "Such as 50, for 1:50."),
            (
                "crop",
                Points,
                "Two opposite corners of what to show, or every corner of another outline. On \
                 elevations and sections they are across and up.",
            ),
            ("cropped", Flag, "False shows everything again."),
            (
                "true_north_up",
                Flag,
                "Whether true north is up the sheet for a plan, rather than the way it is drawn.",
            ),
            (
                "color_scheme",
                Text,
                "The name of one to colour the rooms or areas of a plan by, or \"\" for none.",
            ),
            (
                "phase_filter",
                Text,
                "Such as Show All, Show Complete or one of the project's own.",
            ),
            (
                "design_options",
                Anything,
                "An object from the name of each option set to the option to show, or \
                 \"Automatic\" for the one being edited or else the primary.",
            ),
        ],
    },
    Operation {
        name: "create_design_option",
        about: "Adds an option to an option set, making the set if it is not there yet: the \
                first option of a set is its primary one. Views show the primary unless \
                set_view says otherwise.",
        required: &[("set", Text, "The name of the option set, such as Entrance.")],
        optional: &[
            ("name", Text, "What the option is called."),
            (
                "ids",
                Ids,
                "Elements to move into it from the main model or another option.",
            ),
        ],
    },
    Operation {
        name: "set_phase_filter",
        about: "Adds a phase filter of the project's own, or changes the one of that name. Each \
                status says By category, Overridden or Not displayed. Those that come with every \
                project cannot be changed.",
        required: &[("name", Text, "")],
        optional: &[
            ("new", Text, "By category if left out when adding one."),
            ("existing", Text, ""),
            ("demolished", Text, ""),
            ("temporary", Text, ""),
            ("rename", Text, "A new name for it."),
        ],
    },
    Operation {
        name: "set_cad_setup",
        about: "Adds a way of writing DWG and DXF files, or changes the one of that name: the \
                layer each kind of thing goes on, and its colour, the colours, unit and version. \
                Exports from the program use the one chosen with use.",
        required: &[("name", Text, "")],
        optional: &[
            (
                "layers",
                Text,
                "Pairs such as \"Walls = A-WALL; Doors = A-DOOR : 3\", where 3 is a colour \
                 from 1 to 255 for all on the layer. An empty layer puts it back on one named \
                 after it.",
            ),
            (
                "start",
                Text,
                "For a new one: usual, with layers named after categories, or AIA.",
            ),
            ("colors", Text, "Index or True."),
            ("unit", Text, "Millimetre, Centimetre, Metre, Inch or Foot."),
            ("version", Text, "2018, 2013, 2010 or 2007."),
            ("use", Flag, "Whether exports use it from now on."),
            ("rename", Text, "A new name for it."),
        ],
    },
    Operation {
        name: "set_color_scheme",
        about: "Adds a way of colouring rooms or areas by one of their parameters, or changes the \
                one of that name. set_view has a plan use it.",
        required: &[("name", Text, "")],
        optional: &[
            (
                "areas",
                Text,
                "The area scheme that it is for, such as Gross Building. For rooms if left out.",
            ),
            (
                "by",
                Text,
                "The parameter, such as Department or Area. Name if left out.",
            ),
            (
                "ranges",
                Flag,
                "Whether each row is for a range, from its value as far as that of the next.",
            ),
            ("title", Text, "What its key has over it."),
            (
                "rows",
                Anything,
                "A list of objects with value (text, or a number in mm, m² or m³; null for none, \
                 or for where the first range starts), and if wanted color (such as \"#A65844\"), \
                 pattern (such as Diagonal) and hidden. If left out when adding one, values in \
                 use get rows, or usual ranges do. Values without a row still get a colour.",
            ),
        ],
    },
    Operation {
        name: "set_object_style",
        about: "How every view draws a category, or a subcategory of one such as the Glass of \
                Windows, unless a view says otherwise, and what its parts are made of where \
                their family does not say. A subcategory that is not there yet is added. Parts \
                of families are drawn as a subcategory by their own subcategory.",
        required: &[("category", Text, "Such as Doors, Windows or Furniture.")],
        optional: &[
            (
                "subcategory",
                Text,
                "Such as Frame/Mullion, Glass, or a name of one's own.",
            ),
            ("rename", Text, "A new name for a subcategory of one's own."),
            ("color", Text, "Such as \"#A65844\", or \"\" for as usual."),
            (
                "weight",
                Number,
                "The pen of its lines, from 1 to 16, or 0 for as usual.",
            ),
            ("cut_weight", Number, "The same where it is cut."),
            (
                "pattern",
                Text,
                "A line pattern, such as Dashed or one of the project's own, or \"\" for solid.",
            ),
            ("material", Text, "A material by name, or \"\" for none."),
        ],
    },
    Operation {
        name: "set_element_graphics",
        about: "Draws elements otherwise in one view alone, over their category and filters: \
                in another colour, faded, with other pens or a line pattern. What is not given \
                stays as it was; all as usual takes the override off.",
        required: &[
            (
                "view",
                Anything,
                "A plan by name or number, an elevation such as \"South\", a section, or \"3D\".",
            ),
            ("ids", Ids, ""),
        ],
        optional: &[
            ("color", Text, "Such as \"#A65844\", or \"\" for as usual."),
            ("halftone", Flag, "Faded."),
            (
                "weight",
                Number,
                "The pen of its lines, from 1 to 16, or 0 for as usual.",
            ),
            ("cut_weight", Number, "The same where it is cut."),
            (
                "pattern",
                Text,
                "A line pattern, such as Dashed or one of the project's own, or \"\" for solid.",
            ),
        ],
    },
    Operation {
        name: "create_text",
        about: "Writes a note on a view, or on a sheet itself for what is about all of it.",
        required: &[
            (
                "view",
                Id,
                "A plan, level, elevation, section or drafting view, or the number of a sheet, \
                 where points are in mm on paper from its bottom left corner.",
            ),
            ("at", Point, "The left end of its first line."),
            ("text", Text, "\\n starts a new line."),
        ],
        optional: &[
            (
                "width",
                Number,
                "Where its lines wrap, in mm on paper. They do not if left out.",
            ),
            ("points_to", Point, "Draws a line from it to here."),
        ],
    },
    Operation {
        name: "create_tags",
        about: "Labels elements on a plan, an elevation or a section with their marks, numbers \
                or the like. Any that have a tag there already are left alone. Plans show the \
                names and areas of rooms without one.",
        required: &[ANNOTATED, ("ids", Ids, "")],
        optional: &[
            (
                "offset",
                Point,
                "How far from the middle of each: east and north on a plan, right and up on an \
                 elevation or a section. If left out, doors and windows on plans have theirs \
                 just inside and others in the middle, or as near as there is no other writing.",
            ),
            (
                "type",
                Id,
                "A type of tag. What it says is its \"Label\" parameter, such as \
                 \"{Mark}{New line}{Fire Rating}\". If left out, that of the last tag about \
                 the same kind of thing.",
            ),
        ],
    },
    Operation {
        name: "set_view_parameter",
        about: "Gives a view, sheet or schedule a value for a parameter that the project gives \
                to Views, Sheets or Schedules. list_views says what each has.",
        required: &[
            (
                "view",
                Id,
                "The number of a plan, section, 3D view, sheet or schedule, or North, East, \
                 South, West or 3D. A level stands for its floor plan.",
            ),
            ("parameter", Text, ""),
        ],
        optional: &[(
            "value",
            Anything,
            "In mm, m², m³ or degrees. Takes the value away if left out.",
        )],
    },
    Operation {
        name: "arrange_tags",
        about: "Moves tags off each other and off other writing on a plan, an elevation or a \
                section, each to the nearest place that is clear. One that goes far gets a line \
                to what it is about. Those that are pinned or in groups stay.",
        required: &[(
            "view",
            Id,
            "The number of a plan or section, or North, East, South or West. A level stands for \
             its floor plan.",
        )],
        optional: &[("ids", Ids, "The tags to move. All on the view if left out.")],
    },
    Operation {
        name: "create_dimension",
        about: "Measures between walls, grids, doors and windows that are parallel, on a plan; \
                or between levels, grids and the sides, tops and bottoms of what is seen on an \
                elevation or a section.",
        required: &[
            ANNOTATED,
            ("ids", Ids, "Two or more, or one to measure across it."),
            ("at", Point, "A point for the line of dimensions to pass."),
        ],
        optional: &[(
            "to",
            Text,
            "On a plan, what to measure to: centres, outside or inside faces of walls, or \
             edges, which are both faces of walls and both sides of openings. Centres if left \
             out, or edges for one. On an elevation or a section, heights (tops, bottoms and \
             levels) or sides (left and right ends, or the middles of grids and of walls seen \
             end on): heights if a level is among them, or else sides.",
        )],
    },
    Operation {
        name: "create_schedule",
        about: "Adds a schedule of a category, with the usual columns for it.",
        required: &[("category", Text, ""), ("name", Text, "")],
        optional: &[
            (
                "by_sheet",
                Flag,
                "List only what the other views on a sheet show, wherever it is put on one. \
             By itself it still lists everything.",
            ),
            (
                "calculated",
                Calculations,
                "Columns worked out from others by their headings, each a formula such as Area * 2, or \
             text to fill in such as {Mark} {Type}. They can use each other.",
            ),
        ],
    },
    Operation {
        name: "set_schedule_look",
        about: "Changes how a schedule looks on sheets. Sizes are in mm on paper; a size of 0 \
                goes back to the usual. Lettering is any of bold, italic and underline, such \
                as \"bold italic\", or \"plain\".",
        required: &[("schedule", Anything, "Its number, or its name.")],
        optional: &[
            ("title", Flag, "Whether its name is above it."),
            ("headings", Flag, ""),
            ("stripes", Flag, "Every other row on grey."),
            ("lines", Flag, "Lines between rows and columns."),
            ("row_height", Number, "The least that a row is."),
            (
                "heading_row_height",
                Number,
                "The same for headings, if not as for rows.",
            ),
            ("title_size", Number, "How tall capitals are."),
            ("heading_size", Number, ""),
            ("text_size", Number, ""),
            ("title_lettering", Text, ""),
            ("heading_lettering", Text, ""),
            ("text_lettering", Text, ""),
        ],
    },
    Operation {
        name: "create_revision",
        about: "Adds a revision to the project's list. Its id here is what sheets take; what it \
                is called, such as P01, follows from its numbering and place in the list.",
        required: &[("description", Text, "")],
        optional: &[
            ("date", Text, ""),
            ("issued_to", Text, ""),
            ("issued_by", Text, ""),
            (
                "numbering",
                Text,
                "Preliminary, Contractual, Numbers, Letters or another that the project has. \
                 Preliminary if left out.",
            ),
            ("sheets", Ids, "Sheets to put it on."),
        ],
    },
    Operation {
        name: "create_sheet",
        about: "Adds a drawing sheet. Anything left out is as on the last sheet, and its number \
                is the next.",
        required: &[("name", Text, "")],
        optional: SHEET_FIELDS.split_at(8).0,
    },
    Operation {
        name: "duplicate_sheet",
        about: "Adds a sheet like another, with the next free number. Schedules and legends are \
                shared, and other views are copied, as each can only be on one sheet.",
        required: &[SHEET],
        optional: &[
            (
                "with",
                Text,
                "\"nothing\", \"notes\" for what is drawn on it and its schedules and legends, \
                 \"views\" for copies of its views too, or \"writing\" for what is written on \
                 those as well. \"views\" if left out.",
            ),
            ("name", Text, "The same as the other if left out."),
        ],
    },
    Operation {
        name: "create_guide_grid",
        about: "Adds a grid of squares that sheets can show, to line views up in the same place \
                on each. It is never printed. set_sheet puts it on a sheet.",
        required: &[
            ("name", Text, ""),
            (
                "spacing",
                Number,
                "How far apart its lines are, in mm on paper, from 2 to 1000.",
            ),
        ],
        optional: &[
            (
                "from",
                Point,
                "Its bottom left corner, in mm from that of the sheet. [0, 0] if left out.",
            ),
            (
                "to",
                Point,
                "Its top right corner. That of an A0 sheet if left out.",
            ),
        ],
    },
    Operation {
        name: "set_sheet",
        about: "Changes what a sheet is called and what its title block says.",
        required: &[SHEET],
        optional: &SHEET_FIELDS,
    },
    Operation {
        name: "place_view",
        about: "Puts a view on a sheet, or moves one that is on it. Only schedules, the usual \
                3D view and keynotes can be on more than one sheet. The usual title block takes \
                up the bottom right corner.",
        required: &[SHEET, PLACED],
        optional: &[
            (
                "at",
                Point,
                "Where its middle is, in mm on paper from the bottom left corner of the \
                 sheet. The middle of the sheet if left out.",
            ),
            (
                "scale",
                Number,
                "Of an elevation, section or 3D view. 100 if left out. Plans have their own, \
                 which set_view changes.",
            ),
            (
                "number",
                Text,
                "Its number on the sheet. A view that has it already swaps with it.",
            ),
            (
                "part",
                Numbers,
                "Of a long schedule: which part, and of how many, such as [2, 3]. Each part \
                 is placed by itself, on this sheet or others, with \"at\" its top left corner.",
            ),
        ],
    },
    Operation {
        name: "remove_view",
        about: "Takes a view off a sheet, or every part of a schedule. The view itself stays.",
        required: &[SHEET, PLACED],
        optional: &[],
    },
];

/// A plan, by its own number or that of its level, or the name of the level.
fn plan(doc: &Document, names: &Names, a: &Args<'_>) -> Result<ElementId, Problem> {
    plan_at(doc, names, a, "view")
}

fn plan_at(doc: &Document, names: &Names, a: &Args<'_>, key: &str) -> Result<ElementId, Problem> {
    let given = a.need(key)?;
    let is_name = given.as_str().is_some_and(|n| !n.starts_with('$'));
    let id = match is_name {
        true => a.level(doc, names, key)?,
        // A level makes several views, of which the first is meant here.
        false => *a
            .ids(doc, names, key)?
            .first()
            .ok_or_else(|| format!("\"{key}\" must be a single view"))?,
    };
    if doc.view_kind(id).is_ok() {
        return Ok(id);
    }
    if !doc.levels().contains(&id) {
        return Err(
            format!("element {id} is not a plan: list_views gives the numbers of plans").into(),
        );
    }
    let plan = doc.view_of(ViewKind::FloorPlan { level: id });
    Ok(plan.ok_or("that level has no floor plan")?)
}

fn placed(doc: &Document, names: &Names, a: &Args<'_>) -> Result<Placed, Problem> {
    placed_at(doc, names, a, "view")
}

fn placed_at(doc: &Document, names: &Names, a: &Args<'_>, key: &str) -> Result<Placed, Problem> {
    let given = a.need(key)?;
    if let Some(name) = given.as_str().filter(|n| !n.starts_with('$')) {
        let name = name.trim();
        let facing = Facing::ALL.into_iter();
        let mut facing = facing.filter(|f| f.name().eq_ignore_ascii_case(name));
        if let Some(facing) = facing.next() {
            return Ok(Placed::Elevation(facing));
        }
        if name.eq_ignore_ascii_case("3d") {
            return Ok(Placed::Model);
        }
        if name.eq_ignore_ascii_case("keynotes") {
            return Ok(Placed::Keynotes);
        }
        return Ok(Placed::Plan(plan_at(doc, names, a, key)?));
    }
    let id = a.id(doc, names, key)?;
    Ok(if doc.section_cut(id).is_ok() {
        Placed::Section(id)
    } else if doc.schedule(id).is_ok() {
        Placed::Schedule(id)
    } else if doc.is_named_view(id) {
        Placed::Saved(id)
    } else {
        Placed::Plan(plan_at(doc, names, a, key)?)
    })
}

fn scale(a: &Args<'_>) -> Result<Option<u32>, Problem> {
    let Some(_) = a.get("scale") else {
        return Ok(None);
    };
    let scale = a.number("scale")?;
    match (1.0..=10_000.0).contains(&scale) && scale.fract() == 0.0 {
        true => Ok(Some(scale as u32)),
        false => Err("a scale is a whole number such as 100, for 1:100".into()),
    }
}

/// The sheet or upright view that something is to be drawn on, unless it is a plan.
fn drawn_on(doc: &Document, names: &Names, a: &Args<'_>) -> Result<Option<Side>, Problem> {
    let name = a.get("view").and_then(Json::as_str);
    if name.is_none_or(|n| n.starts_with('$'))
        && let Ok(id) = a.id(doc, names, "view")
        && doc.sheet(id).is_ok()
    {
        return Ok(Some(Side::Sheet(id)));
    }
    Ok(match placed(doc, names, a)? {
        Placed::Elevation(facing) => Some(Side::Facing(facing)),
        Placed::Section(id) => Some(Side::Section(id)),
        _ => None,
    })
}

/// What "view" is, where sheets will do too.
fn listed(doc: &Document, names: &Names, a: &Args<'_>) -> Result<Listed, Problem> {
    if let Some(Side::Sheet(id)) = drawn_on(doc, names, a)? {
        return Ok(Listed::Sheet(id));
    }
    as_listed(placed(doc, names, a)?)
        .ok_or_else(|| "keynotes are in every project, and have no parameters".into())
}

fn as_listed(view: Placed) -> Option<Listed> {
    Some(match view {
        Placed::Plan(id) => Listed::Plan(id),
        Placed::Elevation(facing) => Listed::Upright(Some(Side::Facing(facing))),
        Placed::Section(id) => Listed::Upright(Some(Side::Section(id))),
        Placed::Saved(id) => Listed::Upright(Some(Side::Model(id))),
        Placed::Model => Listed::Upright(None),
        Placed::Schedule(id) => Listed::Schedule(id),
        Placed::Keynotes => return None,
    })
}

/// What the project's own parameters are on something, by name.
fn own(doc: &Document, of: Listed) -> Map<String, Json> {
    let all = doc.own_parameters(of).into_iter();
    all.map(|p| {
        let value = p.value.map(|v| crate::read::value(doc, &v));
        (p.name, value.unwrap_or(Json::Null))
    })
    .collect()
}

fn corners(a: &Args<'_>, key: &str) -> Result<[Point2; 2], Problem> {
    let points = <[Point2; 2]>::try_from(a.points(key)?);
    Ok(points.map_err(|_| format!("{key:?} needs two points"))?)
}

fn set_object_style(t: &mut Transaction<'_>, a: &Args<'_>) -> Result<ElementId, Problem> {
    let category = a.category("category")?.ok_or("say which category")?;
    let part = a
        .optional("subcategory")?
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let id = match (t.object_style_id(category, part), part) {
        (Some(id), _) => id,
        (None, Some(part)) => t.add_subcategory(category, part)?,
        (None, None) => return Err(format!("{} has no object style", category.name()).into()),
    };
    let mut style = t
        .object_style_of(id)
        .map(|s| s.2.clone())
        .unwrap_or_default();
    style.graphics = graphics(t, a, style.graphics)?;
    if let Some(name) = a.optional("material")? {
        style.material = match name.trim() {
            "" => None,
            name => {
                let mut all = t.materials().into_iter();
                let found = all.find(|m| t.name(*m).is_ok_and(|n| n.eq_ignore_ascii_case(name)));
                Some(found.ok_or_else(|| format!("there is no material {name:?}"))?)
            }
        };
    }
    t.set_object_style(category, part, style)?;
    if let Some(name) = a.optional("rename")? {
        t.rename(id, name.trim())?;
    }
    Ok(id)
}

/// Graphics changed by what is given: a colour, pens, a pattern, and whether faded.
fn graphics(t: &Document, a: &Args<'_>, mut graphics: Graphics) -> Result<Graphics, Problem> {
    if a.get("halftone").is_some() {
        graphics.halftone = a.flag("halftone")?;
    }
    if let Some(typed) = a.optional("color")? {
        graphics.color = match typed.trim() {
            "" => None,
            typed => Some(
                Color::read_hex(typed)
                    .ok_or_else(|| format!("{typed:?} is not a colour such as \"#A65844\""))?,
            ),
        };
    }
    let pen = |key| -> Result<Option<Option<u8>>, Problem> {
        if a.get(key).is_none() {
            return Ok(None);
        }
        let n = a.number(key)?;
        if !(0.0..=16.0).contains(&n) || n.fract() != 0.0 {
            return Err(format!("{key} is a pen from 1 to 16, or 0").into());
        }
        Ok(Some((n > 0.0).then_some(n as u8)))
    };
    if let Some(weight) = pen("weight")? {
        graphics.weight = weight;
    }
    if let Some(weight) = pen("cut_weight")? {
        graphics.cut_weight = weight;
    }
    if let Some(name) = a.optional("pattern")? {
        graphics.pattern = match name.trim() {
            "" => None,
            name => {
                let all = t.line_patterns();
                let found = all.iter().find(|(_, d)| d.name.eq_ignore_ascii_case(name));
                let found = found.ok_or_else(|| {
                    let names: Vec<_> = all.iter().map(|(_, d)| d.name).collect();
                    format!(
                        "there is no line pattern {name:?}. There are: {}",
                        names.join(", ")
                    )
                })?;
                Some(found.0)
            }
        };
    }
    Ok(graphics)
}

/// Draws elements otherwise in one view, over their category and filters.
fn set_element_graphics(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
) -> Result<(), Problem> {
    let ids: BTreeSet<_> = a.ids(t, names, "ids")?.into_iter().collect();
    let in_3d = a
        .get("view")
        .and_then(Json::as_str)
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("3D"));
    let side = match in_3d {
        true => Some(None),
        false => match drawn_on(t, names, a)? {
            Some(Side::Sheet(_)) => {
                return Err("a sheet draws what is on it as its views do".into());
            }
            Some(side) => Some(Some(side)),
            None => None,
        },
    };
    match side {
        Some(side) => {
            let mut upright = t.upright(side);
            for id in &ids {
                let own = upright
                    .element_graphics
                    .get(id)
                    .copied()
                    .unwrap_or_default();
                match graphics(t, a, own)? {
                    g if g.is_usual() => drop(upright.element_graphics.remove(id)),
                    g => drop(upright.element_graphics.insert(*id, g)),
                }
            }
            t.set_upright(upright)?;
        }
        None => {
            let view = plan(t, names, a)?;
            for id in &ids {
                let own = t
                    .element_graphics_in(view)?
                    .get(id)
                    .copied()
                    .unwrap_or_default();
                let changed = graphics(t, a, own)?;
                t.set_element_graphics(view, &BTreeSet::from([*id]), changed)?;
            }
        }
    }
    Ok(())
}

/// Sets the phase filter and design options that a view shows. False if
/// neither was asked for.
fn choose(t: &Transaction<'_>, a: &Args<'_>, settings: &mut ViewSettings) -> Result<bool, Problem> {
    let mut changed = false;
    if let Some(name) = a.optional("phase_filter")? {
        settings.phase_filter = phase_filter(t, name)?;
        changed = true;
    }
    if let Some(chosen) = a.get("design_options") {
        let chosen = chosen
            .as_object()
            .ok_or("\"design_options\" takes an object, such as {\"Entrance\": \"Glazed\"}")?;
        for (set_name, option) in chosen {
            let sets = t.option_sets();
            let named = |id: &ElementId, name: &str| {
                t.name(*id)
                    .is_ok_and(|n| n.eq_ignore_ascii_case(name.trim()))
            };
            let set = sets
                .iter()
                .find(|s| named(s, set_name))
                .copied()
                .ok_or_else(|| {
                    let all: Vec<_> = sets.iter().filter_map(|s| t.name(*s).ok()).collect();
                    format!(
                        "there is no option set {set_name:?}. There are: {}",
                        all.join(", ")
                    )
                })?;
            let option = option.as_str().ok_or("each option is given by its name")?;
            if option.trim().eq_ignore_ascii_case("automatic") {
                settings.options.remove(&set);
                continue;
            }
            let options = t.options_in(set);
            let found = options
                .iter()
                .find(|o| named(o, option))
                .copied()
                .ok_or_else(|| {
                    let all: Vec<_> = options.iter().filter_map(|o| t.name(*o).ok()).collect();
                    format!(
                        "{set_name:?} has no option {option:?}. It has: {}",
                        all.join(", ")
                    )
                })?;
            settings.options.insert(set, found);
        }
        changed = true;
    }
    Ok(changed)
}

fn phase_filter(doc: &Document, name: &str) -> Result<PhaseFilter, Problem> {
    let all = doc.phase_filters();
    let found = all
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(name.trim()));
    let found = found.ok_or_else(|| {
        let names: Vec<_> = all.iter().map(|(_, n)| n.as_str()).collect();
        format!(
            "there is no phase filter {name:?}. There are: {}",
            names.join(", ")
        )
    })?;
    Ok(found.0)
}

fn set_phase_filter(t: &mut Transaction<'_>, a: &Args<'_>) -> Result<ElementId, Problem> {
    let name = a.text("name")?.trim();
    let there = t
        .phase_filters()
        .into_iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(name));
    let (id, mut filter) = match there {
        Some((PhaseFilter::Own(id), _)) => (Some(id), t.own_phase_filter(id)?.clone()),
        Some(_) => {
            return Err(format!("{name:?} comes with every project, and cannot be changed").into());
        }
        None => (
            None,
            OwnPhaseFilter {
                name: name.into(),
                shows: [Shown::Usual; 4],
            },
        ),
    };
    for (i, key) in ["new", "existing", "demolished", "temporary"]
        .into_iter()
        .enumerate()
    {
        if let Some(said) = a.optional(key)? {
            let found = Shown::ALL
                .into_iter()
                .find(|s| s.name().eq_ignore_ascii_case(said.trim()));
            filter.shows[i] = found.ok_or_else(|| {
                format!("{key} says By category, Overridden or Not displayed, not {said:?}")
            })?;
        }
    }
    if let Some(new) = a.optional("rename")? {
        filter.name = new.trim().into();
    }
    match id {
        Some(id) => {
            t.set_phase_filter(id, filter)?;
            Ok(id)
        }
        None => Ok(t.create_phase_filter(&filter.name, filter.shows)?),
    }
}

fn set_cad_setup(t: &mut Transaction<'_>, a: &Args<'_>) -> Result<(), Problem> {
    use paramaxis_core::{CadColors, CadLayer, CadSetup, CadUnit, CadVersion};
    let name = a.text("name")?.trim().to_string();
    let mut setups = t.cad_setups();
    let mut chosen = t.chosen_cad_setup();
    let at = match setups
        .iter()
        .position(|s| s.name.eq_ignore_ascii_case(&name))
    {
        Some(at) => at,
        None => {
            let setup = match a.optional("start")?.map(str::trim) {
                Some(start) if start.eq_ignore_ascii_case("aia") => CadSetup::aia(&name),
                None | Some("") => CadSetup {
                    name: name.clone(),
                    ..CadSetup::default()
                },
                Some(start) if start.eq_ignore_ascii_case("usual") => CadSetup {
                    name: name.clone(),
                    ..CadSetup::default()
                },
                Some(other) => return Err(format!("start says usual or AIA, not {other:?}").into()),
            };
            setups.push(setup);
            setups.len() - 1
        }
    };
    let setup = &mut setups[at];
    let was = setup.name.clone();
    if let Some(pairs) = a.optional("layers")? {
        for pair in pairs
            .split([';', '\n'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let Some((what, layer)) = pair.split_once('=') else {
                return Err(format!("{pair:?} is not of the form Walls = A-WALL").into());
            };
            let what = what.trim();
            let known = paramaxis_core::cad_kinds();
            let Some(what) = known.iter().find(|k| k.eq_ignore_ascii_case(what)) else {
                return Err(format!(
                    "{what:?} is not a category or other kind of thing on a layer"
                )
                .into());
            };
            let (layer, color) = match layer.rsplit_once(':') {
                Some((layer, color)) => {
                    let color = color.trim().parse::<u8>().ok().filter(|c| *c > 0);
                    let color = color.ok_or("layer colours are numbered from 1 to 255")?;
                    (layer.trim(), Some(color))
                }
                None => (layer.trim(), None),
            };
            if layer.is_empty() || (layer == *what && color.is_none()) {
                setup.layers.remove(*what);
            } else {
                let name = layer.into();
                setup
                    .layers
                    .insert((*what).into(), CadLayer { name, color });
            }
        }
    }
    if let Some(said) = a.optional("colors")? {
        let found = CadColors::ALL.into_iter().find(|c| {
            let name = c.name().split_whitespace().next().unwrap_or_default();
            name.eq_ignore_ascii_case(said.trim())
        });
        setup.colors = found.ok_or_else(|| format!("colors says Index or True, not {said:?}"))?;
    }
    if let Some(said) = a.optional("unit")? {
        let found = CadUnit::ALL
            .into_iter()
            .find(|u| u.name().eq_ignore_ascii_case(said.trim()));
        setup.unit = found.ok_or_else(|| {
            format!("unit can be Millimetre, Centimetre, Metre, Inch or Foot, not {said:?}")
        })?;
    }
    if let Some(said) = a.optional("version")? {
        let found = CadVersion::ALL
            .into_iter()
            .find(|v| v.name() == said.trim());
        setup.version = found
            .ok_or_else(|| format!("version can be 2018, 2013, 2010 or 2007, not {said:?}"))?;
    }
    if let Some(new) = a.optional("rename")? {
        setup.name = new.trim().into();
        if chosen.as_ref() == Some(&was) {
            chosen = Some(setup.name.clone());
        }
    }
    if a.flag("use")? {
        chosen = Some(setup.name.clone());
    }
    t.set_cad_setups(setups, chosen)?;
    Ok(())
}

fn color_scheme(doc: &Document, name: &str) -> Option<ElementId> {
    let is_it = |id: &ElementId| doc.name(*id).is_ok_and(|n| n.eq_ignore_ascii_case(name));
    doc.color_schemes().into_iter().find(is_it)
}

fn set_color_scheme(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
) -> Result<ElementId, Problem> {
    let name = a.text("name")?.trim();
    let there = color_scheme(t, name);
    let mut scheme = match there {
        Some(id) => t.color_scheme(id)?.clone(),
        None => ColorScheme {
            name: name.into(),
            title: String::new(),
            areas: None,
            by: BuiltIn::Name.into(),
            ranges: false,
            rows: vec![],
        },
    };
    let before = scheme.clone();
    if let Some(of) = a.optional("areas")? {
        let mut all = t.area_schemes().into_iter();
        let found = all.find(|id| t.name(*id).is_ok_and(|n| n.eq_ignore_ascii_case(of)));
        scheme.areas = Some(found.ok_or_else(|| format!("there is no area scheme {of:?}"))?);
    }
    let parameters = t.coloring_parameters(scheme.areas);
    if let Some(by) = a.optional("by")? {
        let found = parameters.iter().find(|p| p.1.eq_ignore_ascii_case(by));
        let found = found.ok_or_else(|| {
            let all: Vec<_> = parameters.iter().map(|p| p.1.as_str()).collect();
            format!(
                "they have no parameter {by:?}. These can be used: {}",
                all.join(", ")
            )
        })?;
        scheme.by = found.0;
    }
    if a.get("ranges").is_some() {
        scheme.ranges = a.flag("ranges")?;
    }
    if let Some(title) = a.optional("title")? {
        scheme.title = title.trim().into();
    }
    if let Some(rows) = a.get("rows") {
        let kind = parameters.iter().find(|p| p.0 == scheme.by).map(|p| p.2);
        let kind = kind.ok_or("they do not have that parameter")?;
        let rows = rows.as_array().ok_or("\"rows\" must be a list")?;
        scheme.rows.clear();
        for (i, row) in rows.iter().enumerate() {
            let row = row
                .as_object()
                .ok_or("each of \"rows\" must be an object")?;
            let row = Args::new(row);
            row.check(|key| ["value", "color", "pattern", "hidden"].contains(&key))?;
            let value = match row.get("value") {
                None | Some(Json::Null) => None,
                Some(_) => Some(value_of(t, names, &row, (kind, ParameterGroup::Other))?),
            };
            let color = match row.optional("color")? {
                Some(typed) => Color::read_hex(typed)
                    .ok_or_else(|| format!("{typed:?} is not a colour such as \"#A65844\""))?,
                None => Color::nth(i),
            };
            let mut new = ColorRow::new(value, color);
            if let Some(name) = row.optional("pattern")? {
                let found = t.hatch_named(name);
                new.hatch = found.ok_or_else(|| format!("there is no pattern {name:?}"))?;
            }
            if row.get("hidden").is_some() {
                new.hidden = row.flag("hidden")?;
            }
            scheme.rows.push(new);
        }
    } else if there.is_none()
        || (scheme.areas, scheme.by, scheme.ranges) != (before.areas, before.by, before.ranges)
    {
        scheme.rows.clear();
        let model = BuildingModel::new(t);
        match scheme.ranges {
            true => t.usual_ranges(&mut scheme, &model),
            false => t.add_values(&mut scheme, &model),
        }
    }
    match there {
        Some(id) => {
            t.set_color_scheme(id, scheme)?;
            Ok(id)
        }
        None => Ok(t.add_color_scheme(scheme)?),
    }
}

/// Every corner of what two opposite ones, or three or more, stand for.
fn outline(a: &Args<'_>, key: &str) -> Result<Vec<Point2>, Problem> {
    let points = a.points(key)?;
    match points[..] {
        [a, b] => Ok(vec![a, Point2::new(b.x, a.y), b, Point2::new(a.x, b.y)]),
        [_, _, _, ..] => Ok(points),
        _ => Err(format!("{key:?} needs two points or more").into()),
    }
}

/// Changes what was given of a sheet.
fn fill(t: &Document, a: &Args<'_>, sheet: &mut Sheet) -> Result<(), Problem> {
    for (key, field) in [
        ("number", &mut sheet.number),
        ("name", &mut sheet.name),
        ("date", &mut sheet.date),
        ("drawn_by", &mut sheet.drawn_by),
        ("checked_by", &mut sheet.checked_by),
    ] {
        if let Some(text) = a.optional(key)? {
            *field = text.trim().into();
        }
    }
    if let Some(wanted) = a.optional("title_block")? {
        let blocks = t.project().title_blocks;
        let names: Vec<_> = blocks.into_iter().map(|b| b.name).collect();
        let block = match wanted.trim() {
            "" => None,
            wanted => Some(
                names
                    .iter()
                    .find(|n| n.eq_ignore_ascii_case(wanted))
                    .cloned()
                    .ok_or_else(|| {
                        format!(
                            "there is no title block {wanted:?}. There are: {}",
                            names.join(", ")
                        )
                    })?,
            ),
        };
        *sheet = std::mem::take(sheet).framed(t, block);
    }
    if let Some(wanted) = a.optional("guide_grid")? {
        let names: Vec<_> = t.project().guides.into_iter().map(|g| g.name).collect();
        sheet.guide = match wanted.trim() {
            "" => None,
            wanted => Some(
                names
                    .iter()
                    .find(|n| n.eq_ignore_ascii_case(wanted))
                    .cloned()
                    .ok_or_else(|| {
                        format!(
                            "there is no guide grid {wanted:?}. There are: {}",
                            names.join(", ")
                        )
                    })?,
            ),
        };
    }
    if let Some(wanted) = a.optional("size")? {
        let wanted = wanted.trim().to_ascii_lowercase();
        let (name, shape) = match wanted.strip_suffix("upright") {
            Some(name) => (name.trim_end(), SheetShape::Upright),
            None => (&wanted[..], SheetShape::Wide),
        };
        if wanted == "title block" {
            let block = t.title_block_of(sheet).and_then(|b| b.as_sheet());
            block.ok_or("it has no title block large enough to be a sheet")?;
            sheet.shape = SheetShape::AsBlock;
        } else {
            let mut sizes = PaperSize::ALL.into_iter();
            let size = sizes.find(|s| s.name().eq_ignore_ascii_case(name));
            let size = size.ok_or("\"size\" must be A0, A1, A2, A3 or A4")?;
            (sheet.size, sheet.shape) = (size, shape);
        }
    }
    if let Some(given) = a.numbers("revisions")? {
        let all = t.revisions();
        let known = |n: f64| all.all.iter().map(|r| r.id).find(|id| f64::from(*id) == n);
        let revised = given
            .into_iter()
            .map(|n| known(n).ok_or_else(|| format!("there is no revision with the id {n}")));
        sheet.revised = revised.collect::<Result<_, _>>()?;
    }
    Ok(())
}

/// Where the tag of something goes, a little way inside for what is in a wall.
fn tag_place(t: &Document, view: ElementId, id: ElementId) -> Result<Point2, Problem> {
    let middle = t.anchor(id);
    let middle = middle.ok_or_else(|| format!("element {id} is nowhere in plan"))?;
    let Ok(wall) = t.host_of(id).and_then(|host| t.wall_geometry(host)) else {
        return Ok(middle);
    };
    let face = wall.interior_face.nearest(middle);
    let away = Line2::new(middle, face);
    if away.length() < 1.0 {
        return Ok(middle);
    }
    let clear = 5.0 * f64::from(t.view_scale(view)?);
    let by = 1.0 + clear / away.length();
    Ok(Point2::new(
        middle.x + (face.x - middle.x) * by,
        middle.y + (face.y - middle.y) * by,
    ))
}

fn references(t: &Document, a: &Args<'_>, ids: &[ElementId]) -> Result<Vec<Reference>, Problem> {
    let usual = if ids.len() == 1 { "edges" } else { "centres" };
    let to = a.optional("to")?.unwrap_or(usual);
    let mut all = vec![];
    for &element in ids {
        let is_wall = t.category(element)? == Category::Walls;
        let is_opening = t.host_of(element).is_ok();
        let parts: &[Part] = match to.trim().to_lowercase().as_str() {
            "centres" | "centre" | "centers" | "center" => &[Part::Centre],
            "outside" if is_wall => &[Part::Exterior],
            "inside" if is_wall => &[Part::Interior],
            "edges" if is_wall => &[Part::Exterior, Part::Interior],
            "edges" if is_opening => &[Part::Near, Part::Far],
            "outside" | "inside" | "edges" => &[Part::Centre],
            _ => return Err("\"to\" must be centres, outside, inside or edges".into()),
        };
        all.extend(parts.iter().map(|&part| Reference { element, part }));
    }
    Ok(all)
}

pub fn run(
    t: &mut Transaction<'_>,
    names: &Names,
    op: &str,
    a: &Args<'_>,
) -> Result<Vec<ElementId>, Problem> {
    let one = |id| Ok(vec![id]);
    match op {
        "create_section" => {
            let line = Line2::new(a.point("from")?, a.point("to")?);
            let id = t.create_section(line, a.number_or("depth", 10_000.0)?)?;
            if let Some(name) = a.optional("name")? {
                t.rename(id, name)?;
            }
            one(id)
        }
        "create_elevation" => {
            let towards = a.get("towards").is_some().then(|| a.point("towards"));
            let level = a.level(t, names, "level")?;
            let id = t.create_elevation(level, a.point("at")?, towards.transpose()?)?;
            if let Some(name) = a.optional("name")? {
                t.rename(id, name)?;
            }
            one(id)
        }
        "create_drafting_view" => {
            let scale = scale(a)?.unwrap_or(10);
            one(t.create_drafting_view(Some(a.text("name")?), scale)?)
        }
        "create_legend" => {
            let scale = scale(a)?.unwrap_or(50);
            one(t.create_legend(Some(a.text("name")?), scale)?)
        }
        "create_legend_components" => {
            let legend = a.id(t, names, "view")?;
            let kind = a.id(t, names, "type")?;
            let view = match a.optional("seen_from")? {
                None | Some("above") => SymbolView::Plan,
                Some("front") => SymbolView::Front,
                Some("side") => SymbolView::Side,
                Some(_) => return Err("\"seen_from\" is above, front or side".into()),
            };
            let length = a.number_or("length", Symbol::USUAL)?;
            let made = a.points("at")?.into_iter().map(|at| {
                let symbol = Symbol {
                    kind,
                    at,
                    view,
                    length,
                };
                t.create_symbol(legend, symbol)
            });
            Ok(made.collect::<Result<_, _>>()?)
        }
        "create_revision_cloud" => {
            let outline = a.points("points")?;
            if outline.len() < 3 {
                return Err("a cloud needs three or more points".into());
            }
            let all = t.revisions();
            let revision = match a.get("revision") {
                None => all.all.iter().map(|r| r.id).max(),
                Some(_) => {
                    let id = a.number("revision")?;
                    let found = all.all.iter().find(|r| f64::from(r.id) == id);
                    Some(found.ok_or(format!("there is no revision {id}"))?.id)
                }
            };
            let cloud = Draft::Cloud {
                outline,
                revision,
                number_at: None,
            };
            one(match drawn_on(t, names, a)? {
                Some(side) => t.create_draft_on(side, cloud)?,
                None => {
                    let view = plan(t, names, a)?;
                    t.create_draft(view, cloud)?
                }
            })
        }
        "create_matchline" => {
            let line = Draft::Matchline {
                points: a.points("points")?,
                everywhere: a.flag("everywhere")?,
            };
            let view = plan(t, names, a)?;
            one(t.create_draft(view, line)?)
        }
        "create_detail_lines" => {
            let mut points = a.points("points")?;
            if a.flag("closed")? {
                points.extend(points.first().copied());
            }
            let line = Draft::Line {
                points,
                dashed: a.flag("dashed")?,
                bulges: vec![],
            };
            one(match drawn_on(t, names, a)? {
                Some(side) => t.create_draft_on(side, line)?,
                None => {
                    let view = plan(t, names, a)?;
                    t.create_draft(view, line)?
                }
            })
        }
        "place_symbols" => {
            let kind = kind_of(t, names, a, |c| c == Category::Symbols)?;
            let kind = kind.ok_or("\"type\" is missing")?;
            let turn = a.number_or("rotation", 0.0)?.to_radians();
            let side = drawn_on(t, names, a)?;
            let mut made = vec![];
            for at in a.points("at")? {
                let sign = Draft::Sign {
                    kind,
                    at,
                    turn,
                    mirrored: false,
                };
                made.push(match side {
                    Some(side) => t.create_draft_on(side, sign)?,
                    None => {
                        let view = plan(t, names, a)?;
                        t.create_draft(view, sign)?
                    }
                });
            }
            Ok(made)
        }
        "create_scale_bar" => {
            let bar = Draft::ScaleBar { at: a.point("at")? };
            one(match drawn_on(t, names, a)? {
                Some(side) => t.create_draft_on(side, bar)?,
                None => {
                    let view = plan(t, names, a)?;
                    t.create_draft(view, bar)?
                }
            })
        }
        "create_view_reference" => {
            let to = Some(placed_at(t, names, a, "refers_to")?);
            let points = a.points("points")?;
            let shape = match a.optional("shape")? {
                None => None,
                Some(name) => {
                    let mut all = MarkShape::ALL.into_iter();
                    let found = all.find(|s| s.name().eq_ignore_ascii_case(name));
                    Some(found.ok_or("\"shape\" is callout, section or elevation")?)
                }
            };
            let (at, mark) = match (shape, &points[..]) {
                (None, [at]) => (*at, None),
                (Some(shape), [at, end]) => (*at, Some(ViewMark { shape, end: *end })),
                (None, _) => return Err("words go at one point: give a shape for two".into()),
                (Some(_), _) => return Err("that shape takes two points".into()),
            };
            let made = Draft::Reference { at, to, mark };
            one(match drawn_on(t, names, a)? {
                Some(side) => t.create_draft_on(side, made)?,
                None => {
                    let view = plan(t, names, a)?;
                    t.create_draft(view, made)?
                }
            })
        }
        "create_callout" => {
            let side = match placed(t, names, a)? {
                Placed::Elevation(facing) => Some(Side::Facing(facing)),
                Placed::Section(id) => Some(Side::Section(id)),
                _ => None,
            };
            if let Some(side) = side {
                let id = t.create_side_callout(side, a.text("name")?, corners(a, "corners")?)?;
                if let Some(scale) = scale(a)? {
                    t.set_side_scale(Side::Section(id), scale)?;
                }
                return one(id);
            }
            let of = plan(t, names, a)?;
            let id = t.create_callout(of, a.text("name")?, corners(a, "corners")?)?;
            if let Some(scale) = scale(a)? {
                t.set_view_scale(id, scale)?;
            }
            one(id)
        }
        "duplicate_view" => {
            let name = a.text("name")?;
            let view = placed(t, names, a)?;
            let side = match view {
                Placed::Elevation(facing) => Some(Side::Facing(facing)),
                Placed::Section(id) => Some(Side::Section(id)),
                _ => None,
            };
            if let Some(side) = side {
                if a.flag("as_part")? {
                    return Err("only plans have parts: use create_callout for this".into());
                }
                let copy = t.duplicate_side(side, a.flag("with_writing")?)?;
                t.rename(copy, name)?;
                return one(copy);
            }
            if let Placed::Schedule(id) = view {
                let copy = t.duplicate_whole(id)?;
                t.rename(copy, name)?;
                return Ok(vec![copy]);
            }
            let of = plan(t, names, a)?;
            one(match a.flag("as_part")? {
                true => t.create_part(of, name)?,
                false => t.duplicate_view(of, name, a.flag("with_writing")?)?,
            })
        }
        "set_view" => {
            let side = match placed(t, names, a)? {
                Placed::Elevation(facing) => Some(Side::Facing(facing)),
                Placed::Section(id) => Some(Side::Section(id)),
                _ => None,
            };
            if let Some(side) = side {
                let mut upright = t.upright(Some(side));
                let mut settings = upright.settings();
                if choose(t, a, &mut settings)? {
                    upright.phase_filter = Some(settings.phase_filter);
                    upright.options = settings.options;
                    t.set_upright(upright)?;
                }
                if a.get("true_north_up").is_some() {
                    return Err("only plans can have true north up the sheet".into());
                }
                if let Some(scale) = scale(a)? {
                    t.set_side_scale(side, scale)?;
                }
                if a.get("crop").is_some() {
                    let mut upright = t.upright(Some(side));
                    upright.shape_crop(outline(a, "crop")?);
                    if a.points("crop")?.len() == 2 {
                        upright.crop_shape = None;
                    }
                    t.set_upright(upright)?;
                }
                if a.get("cropped").is_some() {
                    let mut upright = t.upright(Some(side));
                    match &mut upright.crop {
                        Some(crop) => crop.off = !a.flag("cropped")?,
                        None => return Err("that view has no crop yet".into()),
                    }
                    t.set_upright(upright)?;
                }
                return Ok(vec![]);
            }
            let view = plan(t, names, a)?;
            if let Some(scale) = scale(a)? {
                t.set_view_scale(view, scale)?;
            }
            if a.get("crop").is_some() {
                match a.points("crop")?.len() {
                    2 => t.set_crop(view, Some(corners(a, "crop")?))?,
                    _ => t.set_crop_shape(view, outline(a, "crop")?)?,
                }
            }
            if a.get("cropped").is_some() {
                t.set_crop_off(view, !a.flag("cropped")?)?;
            }
            if a.get("true_north_up").is_some() {
                let mut settings = t.view_settings(view)?.into_owned();
                settings.to_north = a.flag("true_north_up")?;
                t.set_view_settings(view, settings)?;
            }
            if let Some(name) = a.optional("color_scheme")? {
                let scheme = match name.trim() {
                    "" => None,
                    name => Some(color_scheme(t, name).ok_or_else(|| {
                        let all = t.color_schemes().into_iter();
                        let all: Vec<_> = all.filter_map(|id| t.name(id).ok()).collect();
                        let all = match all.is_empty() {
                            true => "none yet".into(),
                            false => all.join(", "),
                        };
                        format!("there is no colour scheme {name:?}. There are: {all}")
                    })?),
                };
                t.set_view_scheme(view, scheme)?;
            }
            let mut settings = t.view_settings(view)?.into_owned();
            if choose(t, a, &mut settings)? {
                t.set_view_settings(view, settings)?;
            }
            Ok(vec![])
        }
        "set_phase_filter" => one(set_phase_filter(t, a)?),
        "set_cad_setup" => {
            set_cad_setup(t, a)?;
            Ok(vec![])
        }
        "create_design_option" => {
            let set_name = a.text("set")?.trim();
            let sets = t.option_sets();
            let named = sets
                .iter()
                .find(|s| t.name(**s).is_ok_and(|n| n.eq_ignore_ascii_case(set_name)));
            let option = match named.copied() {
                Some(set) => t.create_option(set)?,
                None => {
                    let set = t.create_option_set(set_name)?;
                    t.options_in(set)[0]
                }
            };
            if let Some(name) = a.optional("name")? {
                t.rename(option, name.trim())?;
            }
            if a.get("ids").is_some() {
                let ids = a.ids(t, names, "ids")?;
                t.assign_option(&ids.into_iter().collect(), Some(option))?;
            }
            one(option)
        }
        "set_color_scheme" => one(set_color_scheme(t, names, a)?),
        "set_object_style" => one(set_object_style(t, a)?),
        "set_element_graphics" => {
            set_element_graphics(t, names, a)?;
            Ok(vec![])
        }
        "create_text" => {
            let mut note = Note::new(a.point("at")?, a.text("text")?.trim());
            if a.get("width").is_some() {
                note.width = Some(a.number("width")?);
            }
            if a.get("points_to").is_some() {
                note.leader = vec![a.point("points_to")?];
            }
            one(match drawn_on(t, names, a)? {
                Some(side) => t.create_draft_on(side, Draft::Text(note))?,
                None => {
                    let view = plan(t, names, a)?;
                    t.create_note(view, note)?
                }
            })
        }
        "create_tags" => {
            if let Some(side) = drawn_on(t, names, a)? {
                return side_tags(t, names, a, upright(side)?);
            }
            let view = plan(t, names, a)?;
            let mut tagged: BTreeSet<_> = t.tagged(view).into_iter().collect();
            let by = a.get("offset").map(|_| a.point("offset")).transpose()?;
            let kind = match a.get("type") {
                Some(_) => Some(a.id(t, names, "type")?),
                None => None,
            };
            let mut made = vec![];
            for id in a.ids(t, names, "ids")? {
                if !tagged.insert(id) {
                    continue;
                }
                let at = match (by, t.anchor(id)) {
                    (Some(by), Some(middle)) => Point2::new(middle.x + by.x, middle.y + by.y),
                    _ => tag_place(t, view, id)?,
                };
                let tag = t.create_tag(view, id, at, by.is_some())?;
                if let Some(kind) = kind {
                    t.change_type(tag, kind)?;
                }
                made.push(tag);
            }
            if by.is_none() {
                let model = BuildingModel::new(t);
                let tags = made.iter().copied().collect();
                t.keep_tags_apart(PasteOn::Plan(view), &tags, &model)?;
            }
            Ok(made)
        }
        "set_view_parameter" => {
            let of = listed(t, names, a)?;
            let name = a.text("parameter")?;
            let all = t.own_parameters(of);
            let found = all.iter().find(|p| p.name.eq_ignore_ascii_case(name));
            let found = found.ok_or_else(|| {
                let names: Vec<_> = all.iter().map(|p| p.name.as_str()).collect();
                format!(
                    "{} have no parameter {name:?}. They have: {}",
                    of.category().name(),
                    names.join(", ")
                )
            })?;
            let ParameterId::User(id) = found.id else {
                return Err("that cannot be changed".into());
            };
            let value = match a.get("value") {
                Some(_) => Some(value_of(t, names, a, (found.data_type, found.group))?),
                None => None,
            };
            t.set_own_value(of, id, value)?;
            Ok(vec![])
        }
        "arrange_tags" => {
            let on = match placed(t, names, a)? {
                Placed::Plan(id) => PasteOn::Plan(id),
                Placed::Elevation(facing) => PasteOn::Side(Side::Facing(facing)),
                Placed::Section(id) => PasteOn::Side(Side::Section(id)),
                _ => return Err("tags are only on plans, elevations and sections".into()),
            };
            let tags: BTreeSet<_> = match a.get("ids") {
                Some(_) => a.ids(t, names, "ids")?.into_iter().collect(),
                None => t.tags_on(on).into_iter().collect(),
            };
            let model = BuildingModel::new(t);
            t.keep_tags_apart(on, &tags, &model)?;
            Ok(tags.into_iter().collect())
        }
        "create_dimension" => {
            if let Some(side) = drawn_on(t, names, a)? {
                return side_dimension(t, names, a, upright(side)?);
            }
            let view = plan(t, names, a)?;
            let ids = a.ids(t, names, "ids")?;
            let between = references(t, a, &ids)?;
            one(t.create_dimension(view, between, a.point("at")?)?)
        }
        "create_schedule" => {
            let category = a.category("category")?.ok_or("\"category\" is missing")?;
            let mut schedule = Schedule {
                name: a.text("name")?.into(),
                by_sheet: a.flag("by_sheet")?,
                ..Schedule::standard(category)
            };
            add_calculated(t, &mut schedule, a)?;
            one(t.create_schedule(schedule)?)
        }
        "set_schedule_look" => {
            let named = a.get("schedule").and_then(|v| v.as_str());
            let named = named.filter(|n| !n.starts_with('$') && n.parse::<u64>().is_err());
            let id = match named {
                Some(name) => {
                    let mut all = t.schedules().into_iter();
                    let is_it = |id: &ElementId| {
                        t.schedule(*id)
                            .is_ok_and(|s| s.name.eq_ignore_ascii_case(name.trim()))
                    };
                    all.find(is_it)
                        .ok_or_else(|| format!("there is no schedule called {name:?}"))?
                }
                None => a.id(t, names, "schedule")?,
            };
            let mut schedule = t.schedule(id)?.clone();
            let look = &mut schedule.look;
            let flag = |key| a.get(key).map(|_| a.flag(key)).transpose();
            if let Some(on) = flag("title")? {
                look.no_title = !on;
            }
            if let Some(on) = flag("headings")? {
                look.no_headings = !on;
            }
            if let Some(on) = flag("stripes")? {
                look.stripes = on;
            }
            if let Some(on) = flag("lines")? {
                look.no_lines = !on;
            }
            for (key, size) in [
                ("row_height", &mut look.row),
                ("heading_row_height", &mut look.heading_row),
                ("title_size", &mut look.title),
                ("heading_size", &mut look.headings),
                ("text_size", &mut look.text),
            ] {
                if a.get(key).is_some() {
                    let said = a.number(key)?;
                    *size = (said != 0.0).then_some(said);
                }
            }
            for (key, lettering) in [
                ("title_lettering", &mut look.title_look),
                ("heading_lettering", &mut look.headings_look),
                ("text_lettering", &mut look.text_look),
            ] {
                if let Some(said) = a.optional(key)? {
                    *lettering = paramaxis_core::Lettering::default();
                    for word in said.split([' ', ',']).filter(|w| !w.is_empty()) {
                        match word.to_lowercase().as_str() {
                            "bold" => lettering.bold = true,
                            "italic" => lettering.italic = true,
                            "underline" | "underlined" => lettering.underline = true,
                            "plain" => {}
                            other => {
                                return Err(format!(
                                    "lettering can be bold, italic, underline or plain, not {other:?}"
                                )
                                .into());
                            }
                        }
                    }
                }
            }
            t.set_schedule(id, schedule)?;
            Ok(vec![])
        }
        "create_revision" => {
            let mut all = t.revisions();
            let wanted = a.optional("numbering")?.unwrap_or("Preliminary");
            let mut numberings = all.numberings.iter();
            let numbering = numberings.find(|n| n.name.eq_ignore_ascii_case(wanted));
            let numbering = numbering.ok_or_else(|| {
                let names: Vec<_> = all.numberings.iter().map(|n| n.name.as_str()).collect();
                format!(
                    "there is no numbering {wanted:?}. There are: {}",
                    names.join(", ")
                )
            })?;
            let text = |key| Ok::<_, String>(a.optional(key)?.unwrap_or_default().trim().into());
            let id = all.all.iter().map(|r| r.id).max().unwrap_or(0) + 1;
            let revision = Revision {
                id,
                numbering: Some(numbering.name.clone()),
                date: text("date")?,
                description: text("description")?,
                issued_to: text("issued_to")?,
                issued_by: text("issued_by")?,
                ..Revision::default()
            };
            all.all.push(revision);
            t.set_revisions(all, &[])?;
            if a.get("sheets").is_some() {
                for sheet in a.ids(t, names, "sheets")? {
                    let mut changed = t.sheet(sheet)?.clone();
                    changed.revised.insert(id);
                    t.set_sheet(sheet, changed)?;
                }
            }
            // It is no element, and list_views gives its id.
            Ok(vec![])
        }
        "create_sheet" => {
            let last = t.sheets().last().and_then(|id| t.sheet(*id).ok()).cloned();
            let mut sheet = Sheet {
                number: t.next_sheet_number(),
                viewports: vec![],
                revisions: String::new(),
                revised: BTreeSet::new(),
                ..last.unwrap_or_default()
            };
            fill(t, a, &mut sheet)?;
            one(t.create_sheet(sheet)?)
        }
        "duplicate_sheet" => {
            use paramaxis_core::SheetCopy;
            let id = a.id(t, names, "sheet")?;
            let with = match a.get("with").is_some() {
                true => a.text("with")?,
                false => "views",
            };
            let with = match with {
                "nothing" => SheetCopy::Empty,
                "notes" => SheetCopy::Notes,
                "views" => SheetCopy::Views { writing: false },
                "writing" => SheetCopy::Views { writing: true },
                _ => return Err("with is nothing, notes, views or writing".into()),
            };
            let copy = t.duplicate_sheet(id, with)?;
            if a.get("name").is_some() {
                let mut sheet = t.sheet(copy)?.clone();
                sheet.name = a.text("name")?.into();
                t.set_sheet(copy, sheet)?;
            }
            one(copy)
        }
        "create_guide_grid" => {
            let low = match a.get("from") {
                Some(_) => a.point("from")?,
                None => Point2::new(0.0, 0.0),
            };
            let high = match a.get("to") {
                Some(_) => a.point("to")?,
                None => Point2::new(1189.0, 841.0),
            };
            t.create_guide(paramaxis_core::GuideGrid {
                name: a.text("name")?.trim().into(),
                spacing: a.number("spacing")?,
                low,
                high,
            })?;
            Ok(vec![])
        }
        "set_sheet" => {
            let id = a.id(t, names, "sheet")?;
            let mut sheet = t.sheet(id)?.clone();
            fill(t, a, &mut sheet)?;
            t.set_sheet(id, sheet)?;
            Ok(vec![])
        }
        "place_view" => {
            let id = a.id(t, names, "sheet")?;
            let mut sheet = t.sheet(id)?.clone();
            let view = placed(t, names, a)?;
            if let Some(other) = t.sheet_of(view).filter(|other| *other != id) {
                let other = &t.sheet(other)?.number;
                return Err(format!("that view is on sheet {other} already").into());
            }
            let scale = scale(a)?;
            if scale.is_some() && !view.is_scaled_here() {
                return Err(
                    "that has no scale of its own on a sheet: set_view changes that of a plan"
                        .into(),
                );
            }
            let part = match a.numbers("part")?.as_deref() {
                None => None,
                Some([nth, of]) => Some(SchedulePart {
                    nth: *nth as u8,
                    of: *of as u8,
                }),
                Some(_) => return Err("\"part\" is two numbers, such as [2, 3]".into()),
            };
            let mut views = sheet.viewports.iter();
            let found = views.position(|v| v.view == view && v.part == part);
            let i = found.unwrap_or_else(|| {
                let (w, h) = t.sheet_size(&sheet);
                sheet.viewports.push(Viewport {
                    view,
                    at: Point2::new(w / 2.0, h / 2.0),
                    scale: t.scale_of(view),
                    part,
                });
                sheet.viewports.len() - 1
            });
            let viewport = &mut sheet.viewports[i];
            if a.get("at").is_some() {
                viewport.at = a.point("at")?;
            }
            viewport.scale = scale.unwrap_or(viewport.scale);
            if let Some(number) = a.optional("number")? {
                if sheet.number_of(view).is_none() {
                    return Err("tables have no number on a sheet".into());
                }
                sheet.renumber(view, number);
            }
            t.set_sheet(id, sheet)?;
            Ok(vec![])
        }
        "remove_view" => {
            let id = a.id(t, names, "sheet")?;
            let mut sheet = t.sheet(id)?.clone();
            let view = placed(t, names, a)?;
            let before = sheet.viewports.len();
            sheet.viewports.retain(|v| v.view != view);
            if sheet.viewports.len() == before {
                return Err("that view is not on that sheet".into());
            }
            t.set_sheet(id, sheet)?;
            Ok(vec![])
        }
        _ => Err("there is no such operation".into()),
    }
}

fn number_of(view: Placed) -> Json {
    match view {
        Placed::Plan(id) | Placed::Section(id) | Placed::Schedule(id) | Placed::Saved(id) => {
            json!(id.number())
        }
        Placed::Elevation(facing) => json!(facing.name()),
        Placed::Model => json!("3D"),
        Placed::Keynotes => json!("Keynotes"),
    }
}

/// Every view and sheet.
pub fn views(project: &mut Project) -> Outcome {
    let doc = &project.doc;
    let name = |id| doc.name(id).unwrap_or_default().to_string();
    let about = |view: Placed| {
        let mut out = Map::new();
        out.insert("view".into(), number_of(view));
        if let Some(place) = doc.place_on_sheet(view) {
            out.insert("on_sheet".into(), json!(place));
        }
        if matches!(view, Placed::Elevation(_) | Placed::Section(_)) {
            out.insert("scale".into(), json!(doc.scale_of(view)));
        }
        let own = as_listed(view).map(|of| own(doc, of));
        if let Some(own) = own.filter(|o| !o.is_empty()) {
            out.insert("parameters".into(), Json::Object(own));
        }
        out
    };
    let plans = doc.views().into_iter().map(|(id, kind)| {
        let mut out = about(Placed::Plan(id));
        let said = match kind {
            ViewKind::FloorPlan { .. } => "floor plan",
            ViewKind::CeilingPlan { .. } => "ceiling plan",
            ViewKind::AreaPlan { .. } => "area plan",
        };
        out.insert("kind".into(), json!(said));
        out.insert("name".into(), json!(name(id)));
        out.insert("level".into(), json!(name(kind.level())));
        out.insert("scale".into(), json!(doc.view_scale(id).ok()));
        if let Some(scheme) = doc.view_scheme(id) {
            out.insert("color_scheme".into(), json!(name(scheme)));
        }
        if let Ok(settings) = doc.view_settings(id) {
            out.insert(
                "phase_filter".into(),
                json!(doc.phase_filter_name(settings.phase_filter)),
            );
            let options = settings
                .options
                .iter()
                .map(|(set, option)| (name(*set), json!(name(*option))));
            let options: Map<_, _> = options.collect();
            if !options.is_empty() {
                out.insert("design_options".into(), Json::Object(options));
            }
        }
        if let Some([low, high]) = doc.crop(id) {
            let shape = doc.crop_shape(id).cloned();
            let shape = shape.unwrap_or_else(|| vec![low, high]);
            let shape: Vec<_> = shape.into_iter().map(at).collect();
            out.insert("crop".into(), json!(shape));
        }
        let whole = doc.whole_view(id);
        if whole != id {
            out.insert("part_of".into(), json!(whole.number()));
        }
        Json::Object(out)
    });
    let sections = doc.sections().into_iter();
    let sections = sections.filter(|id| !doc.is_drafting_view(*id));
    let sections = sections.map(|id| {
        let mut out = about(Placed::Section(id));
        out.insert("name".into(), json!(name(id)));
        if doc.is_side_callout(id) || doc.is_elevation_copy(id) {
            let of = match doc.whole_side(Side::Section(id)) {
                Side::Facing(facing) => json!(facing.name()),
                Side::Section(whole) => json!(whole.number()),
                _ => Json::Null,
            };
            let key = match doc.is_elevation_copy(id) {
                true => "copy_of",
                false => "callout_of",
            };
            out.insert(key.into(), of);
            if let Some(crop) = doc.upright(Some(Side::Section(id))).crop {
                let corner = |[x, y]: [f64; 2]| at(Point2::new(x, y));
                let corners = json!([corner(crop.low), corner(crop.high)]);
                out.insert("crop".into(), corners);
            }
        } else if let Ok((line, depth)) = doc.section_cut(id) {
            out.insert("from".into(), at(line.start));
            out.insert("to".into(), at(line.end));
            out.insert("depth".into(), tidy(depth));
        }
        Json::Object(out)
    });
    let named = |view, id| {
        let mut out = about(view);
        out.insert("name".into(), json!(name(id)));
        Json::Object(out)
    };
    let drafting = doc.drafting_views().into_iter();
    let drafting = drafting.map(|id| named(Placed::Section(id), id));
    let legends = doc.legends().into_iter();
    let legends = legends.map(|id| named(Placed::Section(id), id));
    let elevations = Facing::ALL.into_iter();
    let elevations = elevations.map(|f| Json::Object(about(Placed::Elevation(f))));
    let saved = doc.named_views().into_iter();
    let schedules = doc.schedules().into_iter();
    let sheets = doc.sheets().into_iter().filter_map(|id| {
        let sheet = doc.sheet(id).ok()?;
        let (w, h) = doc.sheet_size(sheet);
        let views = sheet.viewports.iter().map(|v| {
            let mut out = Map::new();
            out.insert("view".into(), number_of(v.view));
            out.insert("at".into(), at(v.at));
            if let Some(number) = sheet.number_of(v.view) {
                out.insert("number".into(), json!(number));
            }
            if v.view.is_scaled_here() {
                out.insert("scale".into(), json!(v.scale));
            }
            if let Some(part) = v.part {
                out.insert("part".into(), json!([part.nth, part.of]));
            }
            Json::Object(out)
        });
        let revisions = doc
            .sheet_revisions(sheet)
            .into_iter()
            .map(|r| json!({"number": r.number, "date": r.date, "description": r.description}));
        Some(json!({
            "sheet": id.number(), "number": sheet.number, "name": sheet.name,
            "size": doc.sheet_size_name(sheet), "paper": [w, h],
            "date": sheet.date, "drawn_by": sheet.drawn_by, "checked_by": sheet.checked_by,
            "title_block": sheet.title_block, "guide_grid": sheet.guide,
            "parameters": own(doc, Listed::Sheet(id)),
            "views": views.collect::<Vec<_>>(),
            "revisions": revisions.collect::<Vec<_>>(),
        }))
    });
    let revisions = doc.revisions();
    let revisions = revisions.all.iter().map(|r| {
        json!({"id": r.id, "numbering": r.numbering, "date": r.date,
               "description": r.description, "issued": r.issued})
    });
    let walls = project.model.walls().values();
    let ends = walls.flat_map(|w| {
        let g = &w.geometry;
        [g.exterior_face, g.interior_face].map(|f| [f.start, f.end])
    });
    let ends: Vec<_> = ends.flatten().collect();
    let reach = |of: fn(&Point2) -> f64| {
        let all = ends.iter().map(of);
        (
            all.clone().fold(f64::MAX, f64::min),
            all.fold(f64::MIN, f64::max),
        )
    };
    let (x, y) = (reach(|p| p.x), reach(|p| p.y));
    let walls =
        (!ends.is_empty()).then(|| json!([at(Point2::new(x.0, y.0)), at(Point2::new(x.1, y.1))]));
    let schemes = doc.color_schemes().into_iter().filter_map(|id| {
        let scheme = doc.color_scheme(id).ok()?;
        let by = doc.coloring_parameters(scheme.areas).into_iter();
        let by = by.filter(|p| p.0 == scheme.by).map(|p| p.1).next();
        let rows = scheme.rows.iter().enumerate().map(|(i, row)| {
            json!({"for": doc.row_says(scheme, i), "color": row.color.hex(),
                   "pattern": doc.hatch_name(row.hatch), "hidden": row.hidden})
        });
        Some(
            json!({"name": scheme.name, "areas": scheme.areas.map(name), "by": by,
                    "ranges": scheme.ranges, "title": scheme.title,
                    "rows": rows.collect::<Vec<_>>()}),
        )
    });
    let blocks = doc.project().title_blocks.into_iter().map(|b| b.name);
    Ok(json!({
        "walls_reach": walls,
        "plans": plans.collect::<Vec<_>>(),
        "color_schemes": schemes.collect::<Vec<_>>(),
        "sections": sections.collect::<Vec<_>>(),
        "elevations": elevations.collect::<Vec<_>>(),
        "drafting_views": drafting.collect::<Vec<_>>(),
        "legends": legends.collect::<Vec<_>>(),
        "view_3d": about(Placed::Model),
        "views_3d": saved.map(|id| named(Placed::Saved(id), id)).collect::<Vec<_>>(),
        "schedules": schedules.map(|id| named(Placed::Schedule(id), id)).collect::<Vec<_>>(),
        "sheets": sheets.collect::<Vec<_>>(),
        "revisions": revisions.collect::<Vec<_>>(),
        "title_blocks": blocks.collect::<Vec<_>>(),
    }))
}

/// The sheets asked for by their numbers on paper or their own, or all.
pub fn chosen(doc: &Document, a: &Args<'_>) -> Result<Vec<ElementId>, String> {
    let all = doc.sheets();
    if all.is_empty() {
        return Err("there are no sheets: create_sheet, an operation of edit, makes one".into());
    }
    let Some(given) = a.get("sheets") else {
        return Ok(all);
    };
    let given = given.as_array().filter(|g| !g.is_empty());
    let given = given.ok_or("\"sheets\" must be a list of sheets")?;
    let found = given.iter().map(|wanted| {
        let is = |id: &&ElementId| match wanted.as_str() {
            Some(number) => doc.sheet(**id).is_ok_and(|s| s.number == number),
            None => wanted.as_u64() == Some(id.number()),
        };
        let found = all.iter().find(is).copied();
        found.ok_or_else(|| format!("there is no sheet {wanted}"))
    });
    found.collect()
}

/// An elevation or a section, and not a sheet.
fn upright(side: Side) -> Result<Side, Problem> {
    match side {
        Side::Sheet(_) => Err("tags and dimensions go on plans, elevations and sections".into()),
        side => Ok(side),
    }
}

/// Tags on an elevation or a section.
fn side_tags(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    side: Side,
) -> Result<Vec<ElementId>, Problem> {
    let by = a.get("offset").map(|_| a.point("offset")).transpose()?;
    let kind = match a.get("type") {
        Some(_) => Some(a.id(t, names, "type")?),
        None => None,
    };
    let model = BuildingModel::new(t);
    let mut tagged = t.tagged_on(side);
    let mut made = vec![];
    for id in a.ids(t, names, "ids")? {
        if !tagged.insert(id) {
            continue;
        }
        let middle = t.side_anchor(side, id, &model);
        let middle = middle.ok_or_else(|| format!("{} is not seen on that view", id.number()))?;
        let at = by.map_or(middle, |by| Point2::new(middle.x + by.x, middle.y + by.y));
        let tag = Draft::Tag {
            target: id,
            at,
            leader: by.is_some(),
            turn: Default::default(),
            line: Default::default(),
            also: vec![],
        };
        let tag = t.create_draft_on(side, tag)?;
        if let Some(kind) = kind {
            t.change_type(tag, kind)?;
        }
        made.push(tag);
    }
    if by.is_none() && !made.is_empty() {
        let model = BuildingModel::new(t);
        let tags = made.iter().copied().collect();
        t.keep_tags_apart(PasteOn::Side(side), &tags, &model)?;
    }
    Ok(made)
}

/// A string of dimensions on an elevation or a section.
fn side_dimension(
    t: &mut Transaction<'_>,
    names: &Names,
    a: &Args<'_>,
    side: Side,
) -> Result<Vec<ElementId>, Problem> {
    let ids = a.ids(t, names, "ids")?;
    let at = a.point("at")?;
    let heights = match a.optional("to")?.map(str::trim) {
        None => ids.iter().any(|id| t.levels().contains(id)),
        Some(to) if to.eq_ignore_ascii_case("heights") => true,
        Some(to) if to.eq_ignore_ascii_case("sides") => false,
        Some(_) => return Err("on an elevation or a section, \"to\" is heights or sides".into()),
    };
    let model = BuildingModel::new(t);
    use paramaxis_core::Edge;
    let found = t.side_references(side, &ids, at, &model);
    let is_level = |line: &Line2| (line.end.y - line.start.y).abs() < 1e-6;
    // A wall seen end on, or a grid, is measured to its middle, not its sides.
    let has_line = |id: ElementId| {
        let mut lines = found
            .iter()
            .filter(|(r, _)| r.element == id && r.edge == Edge::Line);
        lines.any(|(_, line)| is_level(line) == heights)
    };
    let references: Vec<_> = found
        .iter()
        .filter(|(reference, line)| match reference.edge {
            Edge::Top | Edge::Bottom => heights && !has_line(reference.element),
            Edge::Left | Edge::Right => !heights && !has_line(reference.element),
            Edge::Line => is_level(line) == heights,
        })
        .map(|(reference, _)| *reference)
        .collect();
    if t.side_measure(side, &references, at, &model).is_none() {
        let what = if heights { "heights" } else { "sides" };
        return Err(format!("there are no {what} of those on that view to measure between").into());
    }
    let dimension = Draft::Dimension { references, at };
    Ok(vec![t.create_draft_on(side, dimension)?])
}

/// What a picture is of, when it is not of the person's 3D view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pictured {
    Sheet(ElementId),
    View(Placed),
}

/// What "view" asks to see, a view or a sheet, and what it is called.
pub fn shown(doc: &Document, a: &Args<'_>) -> Result<(Pictured, String), String> {
    let names = Names::new();
    let given = a.need("view")?;
    let sheet = doc.sheets().into_iter().find(|id| match given.as_str() {
        Some(number) => doc
            .sheet(*id)
            .is_ok_and(|s| s.number.eq_ignore_ascii_case(number.trim())),
        None => given.as_u64() == Some(id.number()),
    });
    if let Some(id) = sheet {
        let sheet = doc.sheet(id).map_err(|e| e.to_string())?;
        return Ok((
            Pictured::Sheet(id),
            format!("{} {}", sheet.number, sheet.name),
        ));
    }
    let view = placed(doc, &names, a).map_err(|p| p.0)?;
    let name = match view {
        Placed::Elevation(facing) => format!("{} elevation", facing.name()),
        Placed::Model => "3D".into(),
        Placed::Keynotes => "Keynotes".into(),
        Placed::Plan(id) | Placed::Section(id) | Placed::Schedule(id) | Placed::Saved(id) => {
            doc.name(id).unwrap_or_default().to_string()
        }
    };
    Ok((Pictured::View(view), name))
}

/// Adds the columns that a schedule is to work out.
fn add_calculated(
    t: &Transaction<'_>,
    schedule: &mut Schedule,
    a: &Args<'_>,
) -> Result<(), Problem> {
    let Some(given) = a.get("calculated") else {
        return Ok(());
    };
    let given = given.as_array();
    for column in given.ok_or("\"calculated\" must be a list of columns")? {
        let map = column.as_object();
        let c = Args::new(map.ok_or("\"calculated\" must be made of columns")?);
        c.check(|k| ["heading", "formula", "percentage", "of_each"].contains(&k))?;
        let by = match c.optional("of_each")? {
            None => None,
            Some(name) => {
                let columns = t.columns_of(schedule);
                let mut columns = columns.iter();
                let found = columns.find(|(_, n, _)| n.eq_ignore_ascii_case(name));
                Some(
                    found
                        .ok_or_else(|| format!("there is no column {name:?}"))?
                        .0,
                )
            }
        };
        let is_share = by.is_some() || c.flag("percentage")?;
        let at = schedule.calculations.len();
        schedule.calculations.push(Calculation {
            share: is_share.then_some(Share { by }),
            ..Calculation::new(c.text("formula")?)
        });
        let field = ScheduleField::new(Column::Calculated(at), c.text("heading")?);
        schedule.fields.push(field);
    }
    Ok(())
}
