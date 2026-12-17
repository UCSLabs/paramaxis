//! Our own pictures for buttons, drawn on a grid of 24 by 24.
//!
//! Each is a list of strokes: a letter for how it is drawn, then an SVG path.
//! `i` is a line in the colour of text, `a` one in the accent, `h` that dashed,
//! `d` dots in it, `f` a shape with a soft fill and a line round it, and `s` a
//! shape that is all accent.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::widget::svg;
use iced::{Color, Element};
use paramaxis_core::Category;

macro_rules! icons {
    ($($name:ident = $art:literal;)*) => {
        $(pub const $name: &str = $art;)*
        #[cfg(test)]
        const ALL: &[(&str, &str)] = &[$((stringify!($name), $art)),*];
    };
}

icons! {
    // Files and the window.
    NEW = "f M6 3h8l5 5v13H6z|i M14 3v5h5";
    OPEN = "f M3 6h6l2 3h10v10H3z|i M3 12h18";
    SAVE = "i M4 4h13l3 3v13H4z|f M8 13h8v7H8z|i M8 4v5h7V4";
    UNDO = "a M5 9h10a5 5 0 0 1 0 10h-4M9 5L5 9l4 4";
    REDO = "a M19 9H9a5 5 0 0 0 0 10h4M15 5l4 4-4 4";
    FIT = "i M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5|f M8 8h8v8H8z";
    SELECT = "f M5 3l13 8-6 1.5 3.5 6.5-2.5 1.3-3.5-6.5L5 18z";
    HELP = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|a M9 9.500a3 3 0 1 1 4 2.800c-.7.3-1 .8-1 1.700|d M12 17h.01";
    THEME = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|s M12 3a9 9 0 0 1 0 18z";
    SHEET = "f M3 4h18v16H3z|i M13 15h8M13 15v5|a M6 8h8M6 11h5";
    SCHEDULE = "f M4 4h16v16H4z|i M4 9h16|a M4 14h16M10 9v11";
    MODEL = "f M4 8l8-4 8 4v8l-8 4-8-4z|i M4 8l8 4 8-4M12 12v8";
    PLAN = "f M4 4h16v16H4z|i M4 13h7M11 4v9|a M15 13h5";
    PALETTE = "i M3 4h18v16H3z|f M3 4h7v16H3z|a M5 8h3M5 11h3M5 14h3";
    FIND = "i M10.5 4a6.5 6.5 0 1 0 0 13a6.5 6.5 0 0 0 0-13|a M15.5 15.5L20 20|a M8 10.5h5";
    SPELLING = "i M3 15l4-10 4 10M4.500 11.500h5|a M11 17l3 3 7-8";
    HISTORY = "i M4 12a8 8 0 1 0 3-6.2M4 4v4h4|a M12 8v4l3 2";
    FOLD = "a M6 15l6-6 6 6";
    UNFOLD = "a M6 9l6 6 6-6";
    SUNSHINE = "s M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8z|i M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M19 5l-2 2M7 17l-2 2";
    SUN_PATH = "i M2 18h20|a M3 18a9 11 0 0 1 18 0|s M17 6a2.500 2.500 0 1 0 0 5a2.500 2.500 0 1 0 0-5z";
    SECTION_BOX = "i M4 8l8-4 8 4v8l-8 4-8-4z|f M4 12l8-4 8 4-8 4z|a M4 12l8 4 8-4";
    SHADOWS = "f M4 4h9v12H4z|s M13 8l8 8v4H8l-4-4h9z";
    EYE = "f M2 12c5-8 15-8 20 0-5 8-15 8-20 0z|s M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0-6z";
    REVEAL = "f M8 15a6 6 0 1 1 8 0v2H8z|i M9 20h6|a M12 8v5";
    CROP = "i M7 2v15h15|a M2 7h15v15";
    CROP_SHAPE = "i M4 4h10v7h6v9H4z|a M2 4h2M4 2v2M20 11h2M20 20v2";
    CROP_EDGES = "i M4 6h16v12H4z|s M2 10h4v4H2zM18 10h4v4h-4zM10 4h4v4h-4zM10 16h4v4h-4z";
    TEMPLATE = "f M3 4h18v5H3z|f M3 12h7v8H3z|a M13 13h8M13 16.5h8M13 20h5";
    BESIDE = "f M3 4h8v16H3zM13 4h8v16h-8z|a M5 8h4M15 8h4";
    TILES = "f M3 4h8v7H3zM13 4h8v7h-8zM3 13h8v7H3zM13 13h8v7h-8z";
    TABS = "f M3 8h18v12H3z|a M3 8V4h6v4M9 5h6v3";
    CLOSE_BEHIND = "f M3 8h12v12H3z|h M8 4h13v12|a M6 11l6 6M12 11l-6 6";
    CAMERA = "f M3 7h4l2-3h6l2 3h4v12H3z|a M12 9a4 4 0 1 0 0 8a4 4 0 1 0 0-8z";
    WALK = "h M4 20c0-8 8-4 8-10|f M11 3h7l3 3-3 3h-7z|d M4 20h.01M12 11h.01";
    PLAY = "s M7 4l13 8-13 8z";
    PAUSE = "s M6 4h4v16H6zM14 4h4v16h-4z";
    STOP_BEFORE = "i M5 5v14|s M20 4v16L8 12z";
    STOP_AFTER = "i M19 5v14|s M4 4v16l12-8z";
    KEEP_STOP = "f M9 5l7 7-7 7-7-7z|a M19 9v6M16 12h6";
    REMOVE_STOP = "f M9 5l7 7-7 7-7-7z|a M17 12h5";
    FILTER = "f M4 5h16l-6 7v7l-4-2v-5z";

    // Building.
    WALL = "f M3 8h18v8H3z|i M9 8v4M15 12v4M3 12h18";
    DOOR = "i M4 21V5M2 21h20|a M4 5a16 16 0 0 1 16 16";
    WINDOW = "f M4 4h16v16H4z|i M12 4v16M4 12h16";
    DOOR_FRONT = "f M3 9l9-6 9 6v12H3z|a M10 21v-8h4v8|i M6 12h1.500M16.500 12H18";
    OPENING = "f M3 8h6v8H3zM15 8h6v8h-6z|h M9 8h6M9 16h6";
    FLOOR = "f M12 5l9 5-9 5-9-5z|i M3 10v4l9 5 9-5v-4M12 15v4";
    ROOF = "f M2 13L12 4l10 9z|i M5 13v7h14v-7";
    SWEEP = "f M4 3h6v18H4z|a M10 9h6v5h-6z";
    GROOVE = "f M6 3h10v5h-4v6h4v7H6z|a M16 8h-4v6h4";
    SOFFIT = "i M3 10L12 3l9 7M6 10v11M18 10v11|f M3 10h18v4H3z";
    FASCIA = "i M3 14L12 5l9 9|f M3 14h18v5H3z";
    GUTTER = "i M3 5l11 7v3|f M11 13h10a5 5 0 0 1-10 0z";
    SLAB_EDGE = "f M3 6h18v5H10v8H3z|i M3 11h7";
    VAULT = "f M3 14c2-12 16-12 18 0h-3c-2-8-10-8-12 0z|i M4 14v6M20 14v6";
    CEILING = "i M2 5h20|f M5 9h14v10H5z|a M12 9v10M5 14h14";
    SLAB_OPENING = "f M2 15L14 5l8 5-12 10z|h M9 13l5-4 3 2-5 4z";
    DORMER = "f M2 19L9 5h8l5 14z|s M8 17v-5l3.500-3 3.500 3v5z";
    SHAFT = "i M2 6h6M16 6h6M2 12h6M16 12h6M2 18h6M16 18h6|f M8 3h8v18H8z|a M8 3l8 18M16 3L8 21";
    STAIR = "f M3 20v-4h5v-4h5V8h5V4h3v16z|a M4 11l8-7";
    RAMP = "f M2 19h20V8z|a M6 12l8-5";
    RAILING = "i M4 20V7M12 20V7M20 20V7|a M2 7h20M2 13h20";
    COMPONENT = "i M7 3v10M17 3v10M7 7h10|f M6 13h12v3H6z|i M7 16v5M17 16v5";
    ROOM = "f M4 4h16v16H4z|a M8 10h8M8 14h5";
    BOUNDARY = "h M4 12h16|i M4 7v10M20 7v10";
    FILL_ROOMS = "f M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z";
    SUN = "h M12 7a5 5 0 1 0 0 10a5 5 0 1 0 0-10z|i M12 1v3M12 20v3M1 12h3M20 12h3M4.200 4.200l2.100 2.100M17.700 17.700l2.100 2.100M4.200 19.800l2.100-2.100M17.700 6.300l2.100-2.100";
    LEVEL = "i M2 15h14|f M16 15l6-5v10z|h M2 7h14";
    REFERENCE_PLANE = "i M3 21L21 3M3 15v6h6|s M14 3h7v7z";
    GRID = "i M8 8v13M17 8v13M3 13h18M3 18h18|f M8 3a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5zM17 3a2.5 2.5 0 1 0 0 5a2.5 2.5 0 1 0 0-5z";
    SECTION = "h M3 14h18|s M3 14V7l5 7zM21 14V7l-5 7z";

    // Structure.
    BEAM = "f M5 4h14v3h-5v10h5v3H5v-3h5V7H5z";
    COLUMN = "f M8 5h8v14H8z|i M5 5h14M5 19h14";
    BRACE = "i M4 3v18M20 3v18|a M4 20L20 4";
    TRUSS = "i M2 18h20L12 6z|a M12 6v12M7 12v6M17 12v6";
    BEAM_SYSTEM = "i M4 4h16v16H4z|a M8 4v16M12 4v16M16 4v16";
    FOOTING = "f M4 15h16v5H4z|i M10 15V4h4v11";
    WALL_FOOTING = "f M2 16h20v4H2z|i M8 16V5h8v11|a M8 10h8";
    REBAR = "f M4 4h16v16H4z|a M8 4v16M16 4v16M4 8h16M4 16h16";
    CONNECTION = "f M5 4h14v16H5z|d M9 8h.01M15 8h.01M9 12h.01M15 12h.01M9 16h.01M15 16h.01";
    COLUMNS_AT_GRIDS = "i M2 7h20M2 17h20M7 2v20M17 2v20|s M5 5h4v4H5zM15 5h4v4h-4zM5 15h4v4H5zM15 15h4v4h-4z";
    BEAMS_ON_GRIDS = "i M7 2v20M17 2v20|f M2 5h20v4H2zM2 15h20v4H2z";

    // Services.
    DUCT = "f M2 7h20v10H2z|a M6 12h11M13 8.5l4 3.5-4 3.5";
    ROUND_DUCT = "f M6 6h13a3 6 0 0 1 0 12H6a3 6 0 0 1 0-12z|i M6 6a3 6 0 0 1 0 12|a M12 12h5";
    PIPE = "f M3 8h9a5 5 0 0 1 5 5v8h-5v-7a1 1 0 0 0-1-1H3z|a M3 6v9M10 21h9";
    TRAY = "f M3 8v9h18V8h-2v6H5V8z|d M8 11h.01M12 11h.01M16 11h.01";
    CONDUIT = "i M3 17c9 0 7-11 18-11|a M3 21c11 0 9-11 18-11";
    EQUIPMENT = "f M3 5h18v14H3z|i M12 8a4 4 0 1 0 0 8a4 4 0 1 0 0-8z|a M12 8v8M8 12h8";
    CIRCUIT = "f M13 2L5 13h6l-1 9 8-12h-6z";
    CONNECTED = "i M8.5 8.5l7 7|f M6 3a3 3 0 1 0 0 6a3 3 0 1 0 0-6zM18 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6z|a M18 3v6M15 6h6";

    // Bringing in and sending out.
    LINK = "i M10 14a4 4 0 0 1 0-6l3-3a4 4 0 0 1 6 6l-2 2|a M14 10a4 4 0 0 1 0 6l-3 3a4 4 0 0 1-6-6l2-2";
    IMPORT = "f M5 3h9l5 5v13H5z|a M12 9v8M8.5 13.5L12 17l3.5-3.5";
    EXPORT = "f M5 3h9l5 5v13H5z|a M12 17V9M8.5 12.5L12 9l3.5 3.5";
    SURVEY = "i M4 18l6-7 5 4 5-10|d M4 18h.01M10 11h.01M15 15h.01M20 5h.01";

    // Writing.
    DIMENSION = "i M4 5v14M20 5v14|a M4 12h16M8 9l-4 3 4 3M16 9l4 3-4 3";
    ANGLE = "i M3 20h18M3 20L16 5|a M13 20a10 10 0 0 0-3.500-7.600";
    RADIUS = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|a M12 12l6.400-6.400|d M12 12h.01";
    MATERIAL_TAG = "i M3 12l5-6h12v12H8z|a M11 9.500h6M11 12h6M11 14.500h6|d M7.500 12h.01";
    STEPS = "i M3 20v-5h6v-5h6V5h6|a M5 11l1.500-1.200V13M11 6.200a1.500 1.500 0 0 1 2.800.800L11 9.500h3";
    WAY = "i M3 4v16M21 4v16|a M9 8.500L5.500 12h13L15 15.500";
    DIAMETER = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|a M5.600 18.400l12.800-12.800";
    ARC_LENGTH = "i M4 19a10 10 0 0 1 16 0|a M2 13a14 14 0 0 1 20 0M2 10v6M22 10v6";
    COORDINATES = "i M4 3v17h17|a M14 6v8M10 10h8|d M14 10h.01";
    SLOPE = "i M3 19h18L3 8z|a M9 5l9 5.500M14.500 11l3.500-.500l-1.500-3.200";
    SPOT = "i M12 3v18M3 12h18|f M12 7a5 5 0 1 0 0 10a5 5 0 1 0 0-10z|d M12 12h.01";
    MEASURE = "f M2 15L15 2l7 7L9 22z|i M6 11l2.500 2.500M9 8l3 3M12 5l2.500 2.500";
    MODEL_TEXT = "i M4 19L10 6l6 13M6 15h8|a M10 6l4-2 6 13-4 2";
    MODEL_LINE = "i M3 8l9-4 9 4-9 4z|a M4 19l7-5 9 4|d M4 19h.01M20 18h.01";
    WORK_PLANE = "f M3 14l8-5 10 4-8 6z|a M12 13V3M9 6l3-3 3 3";
    PLANE_GRID = "f M3 5h18v14H3z|a M9 5v14M15 5v14M3 12h18";
    PLANE_VIEWER = "f M3 4h13v13H3z|i M7 4v13M3 10h13|a M14 20a5 5 0 1 1 5-5M18 18l4 4";
    DETAIL_LINE = "a M4 20L20 4|d M4 20h.01M20 4h.01";
    MASK = "f M7 4h14v11H7z|i M4 8v12h13M4 8h3M17 20v-5|d M11 8h6M11 11h6";
    REGION = "i M4 4h16v16H4z|a M4 12l8-8M4 20L20 4M12 20l8-8";
    KEYNOTE = "f M3 4h12v8H3z|a M6 8h6|i M15 9l6 11";
    CLOUD = "f M7 19a4.500 4.500 0 0 1-1-8.900A5.500 5.500 0 0 1 16.500 9 5 5 0 0 1 17 19z";
    NORTH = "f M12 2l6 19-6-5-6 5z|s M12 2l6 19-6-5z";
    MATCHLINE = "i M12 2v6M12 10v1M12 13v6M12 21v1|f M2 8h6v8H2zM16 8h6v8h-6z";
    REFERENCE = "f M2 7h14v10H2z|i M18 12h4M20 10l2 2-2 2|a M5 12h8";
    CALLOUT = "h M3 3h11v11H3z|i M14 14l3 3|f M16 16h6v5h-6z";
    LEGEND = "f M3 4h5v4H3zM3 10h5v4H3zM3 16h5v4H3z|a M11 6h10M11 12h10M11 18h7";
    DETAIL_ITEM = "f M2 5h9v6H2zM13 5h9v6h-9zM7 13h10v6H7z";
    INSULATION = "i M3 5h18M3 19h18|a M3 19l3-14 3 14 3-14 3 14 3-14 3 14";
    TAG = "f M3 12l7-7h11v14H10z|a M12 12h6|d M8 12h.01";
    TAG_ALL = "f M2 9l5-5h9v10H7z|f M9 15l5-5h8v10h-8z";
    SYMBOL = "f M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18z|a M8.5 16.5L12 7l3.5 9.5M9.8 13.5h4.4";
    SCALE_BAR = "f M2 10h5v5H2z|f M12 10h5v5h-5z|i M2 10h20v5H2z|a M2 6v2M12 6v2M22 6v2";
    TAGS_APART = "f M2 3h9v6H2z|f M13 15h9v6h-9z|a M13 6h6v6M16 9l3 3 3-3M11 18H5v-6M8 15l-3-3-3 3";
    TEXT = "i M5 7V4h14v3M12 4v16|a M9 20h6";

    // Checking.
    CLASH = "f M3 3h11v11H3z|f M10 10h11v11H10z|s M10 10h4v4h-4z";
    CHECKS = "i M10 6h11M10 12h11M10 18h11|a M3 6l2 2 3-4M3 12l2 2 3-4M3 18l2 2 3-4";
    FLOW = "a M2 8c4-5 6 5 10 0s6-5 10 0|i M2 16c4-5 6 5 10 0s6-5 10 0";
    PANEL = "f M5 3h14v18H5z|i M12 3v18|a M8 8h1M8 12h1M8 16h1M15 8h1M15 12h1M15 16h1";
    HEAT = "f M12 2c5 6 7 8 7 12a7 7 0 0 1-14 0c0-2 1-4 3-6 0 2 1 3 2 3 2-2 1-6 2-9z";
    FRAME = "i M4 21V8M20 21V8M2 21h4M18 21h4|f M3 5h18v3H3z|a M8 10v5M12 11v6M16 10v5";
    TRAVEL = "h M5 19C4 8 20 16 19 5|d M5 19h.01M19 5h.01";

    // Site.
    GROUND = "f M2 17c5-7 7-2 10-6s6-4 10-2v12H2z|a M6 9l2-3 2 3M16 6l2-3 2 3";
    GROUND_AREA = "f M2 17c5-7 7-2 10-6s6-4 10-2v12H2z|s M8 15l4-3 5 2 1 5H9z";
    CONTOURS = "i M3 18c4-3 8-3 18-1M3 12c5-4 10-4 18-2M3 6c5-3 12-3 18 0|a M14 3v18";
    CUT_FILL = "f M2 14c5-5 6 5 10 0s6-4 10 0v7H2z|a M8 3v6M5.500 6.500L8 9l2.500-2.500M16 9V3M13.500 5.500L16 3l2.500 2.500";
    MASS = "f M5 8l7-5 7 5 2 10-9 4-9-4z|i M5 8l7 4 7-4M12 12v10";
    PROPERTY = "h M4 5l15-1 1 15-14 1z|d M4 5h.01M19 4h.01M20 19h.01M6 20h.01";
    WORLD = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|s M3 12h18|s M12 3c-5 5-5 13 0 18|s M12 3c5 5 5 13 0 18";
    BEARINGS = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|s M16.500 7.500L14 14l-6.500 2.500L10 10z";
    TREE = "f M12 2a6 6 0 0 1 4 10.500A5 5 0 0 1 12 15a5 5 0 0 1-4-2.500A6 6 0 0 1 12 2z|i M12 11v10M8 21h8";

    // Managing.
    SHARE = "f M8 4a3 3 0 1 0 0 6a3 3 0 1 0 0-6zM17 6a2.500 2.500 0 1 0 0 5a2.500 2.500 0 1 0 0-5z|f M2 19c0-8 12-8 12 0z|i M16 14c4 0 6 2 6 5h-5";
    PHASES = "i M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z|a M12 7v5l4 2";
    DEMOLISH = "i M3 21L13 11|f M10 6l6-3 5 5-3 6z|a M4 8l2 2M3 13h3";
    OPTIONS = "i M3 3h11v11H3z|f M10 10h11v11H10z";
    GROUP = "h M2 2h20v20H2z|f M5 5h8v7H5zM11 13h8v6h-8z";
    UNGROUP = "f M3 3h8v8H3zM13 13h8v8h-8z|a M14 10l4-4M18 10V6h-4";
    EDIT = "f M4 20l1-5L16 4l4 4L9 19z|a M13 7l4 4";
    PARTS = "f M3 4h4v16H3z|s M10 4h4v16h-4z|f M17 4h4v16h-4z";
    DIVIDE = "h M3 5h18v14H3z|i M12 2v20";
    MERGE = "f M3 5h18v14H3z|i M8 12h8M12 8v8";
    EXCLUDE = "h M3 5h18v14H3z|i M6 8l12 8M18 8l-12 8";
    ASSEMBLY = "f M12 2l9 5v10l-9 5-9-5V7z|i M3 7l9 5 9-5M12 12v10";
    DISASSEMBLE = "f M8 2l6 3.500v6L8 15l-6-3.500v-6z|a M15 15l6 6M21 16v5h-5";
    ASSISTANT = "s M10 4l2 6 6 2-6 2-2 6-2-6-6-2 6-2z|a M19 2v5M16.500 4.500h5";

    // Changing.
    MOVE = "a M12 2v20M2 12h20M9 5l3-3 3 3M9 19l3 3 3-3M5 9l-3 3 3 3M19 9l3 3-3 3";
    COPY = "i M4 16V4h12|f M8 8h12v12H8z";
    ROTATE = "a M20 12a8 8 0 1 1-2.500-5.800M18 2v5h-5|d M12 12h.01";
    MIRROR = "h M12 2v20|i M9 7v10H2z|f M15 7v10h7z";
    MIRROR_LINE = "a M4 22L20 2|i M3 6h7L3 15z|f M21 18h-7l7-9z";
    OFFSET = "i M4 21V4h17|a M10 21V10h11";
    ALIGN = "a M12 2v20|f M4 5h8v5H4zM12 14h8v5h-8z";
    CORNER = "i M5 3v16h16|h M5 19v4M5 19H1|s M3 17h4v4H3z";
    TRIM = "i M3 12h10|a M17 3v18|h M17 12h5";
    TRIM_MANY = "i M3 6h10M3 12h10M3 18h10|a M17 2v20";
    SPLIT = "f M2 9h7v6H2zM15 9h7v6h-7z|a M14 4l-4 16";
    CURTAIN = "f M4 3h16v18H4z|i M4 3h16v18H4zM4 12h16|a M9.500 3v18M14.500 3v18";
    LINEWORK = "i M3 18h18|s M3 12h5M11 12h3M17 12h4|s M3 6h18";
    JOINS = "f M3 4h7v10h11v7H3z|i M10 14l-7 7";
    FILLET = "i M4 3v7M14 20h7|a M4 10a10 10 0 0 0 10 10|h M4 10v10h10";
    ARRAY = "f M2 8h5v8H2z|i M9.500 8h5v8h-5zM17 8h5v8h-5z";
    SCALE = "f M4 14h6v6H4z|a M4 10V4h16v16h-6M12 12l5-5M13 7h4v4";
    ATTACH = "f M2 9l10-6 10 6-2 2-8-5-8 5z|i M9 21h6|a M12 20v-9M8.500 14L12 10.500l3.500 3.500";
    DETACH = "f M2 9l10-6 10 6-2 2-8-5-8 5z|i M9 21h6|a M12 11v8M8.500 15.500L12 19l3.500-3.500";
    PASTE = "i M5 5h14v16H5z|f M8 10h8v8H8z|s M9 3h6v4H9z";
    CUT = "i M20 4L9 15M4 4l11 11|f M6 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6zM18 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6z";
    CLIP = "i M5 5h14v16H5z|s M9 3h6v4H9z|a M12 11v7M9 15l3 3 3-3";
    PASTE_IN_PLACE = "f M7 7h10v10H7z|a M12 2v4M12 18v4M2 12h4M18 12h4";
    PASTE_ON_LEVELS = "i M3 20h18M3 12h18M3 4h18|f M7 13.5h6v5H7z|s M7 5.5h6v5H7z";
    MATCH = "f M3 3h8v8H3z|s M13 13h8v8h-8z|a M14 5h3a2 2 0 0 1 2 2v3M16.500 8l2.500 2.500 2.500-2.500";
    DELETE = "i M4 7h16M9 7V4h6v3|f M6 7l1 14h10l1-14z|a M10 11v6M14 11v6";
    KEYS = "f M3 7h18v11H3z|a M6 10h1M9 10h1M12 10h1M15 10h1M18 10h0M6 13h1M9 13h1M12 13h1M15 13h1M8 16h8";
    SCOPE_BOX = "h M3 7h15v13H3z|i M3 7l3-4h15l-3 4M18 20l3-4V3";
    PURGE = "i M4 7h16M9 7V4h6v3|f M6 7l1 14h10l1-14z|a M9 14l2 2 4-4";
    PIN = "f M9 3h6l-1 7 4 4H6l4-4z|i M12 14v7";
    FLIP = "a M4 8h14M14 4l4 4-4 4M20 16H6M10 12l-4 4 4 4";
    SIMILAR = "f M3 3h10v10H3z|a M16 13v8M12 17h8";
    COLOR_SCHEMES = "i M4 4h6v6H4zM4 14h6v6H4z|a M14 7h6M14 17h6M7 4v6M7 14v6";
    MATERIALS = "i M4 5h16v14H4zM4 12h16M9 5v7M15 5v7|a M12 12v7M6 12v7M18 12v7";
    PATTERNS = "i M4 4h16v16H4z|a M4 12l8-8M4 20L20 4M12 20l8-8";
    LAYERS = "f M3 5h4v14H3zM7 5h6v14H7zM13 5h3v14h-3z|a M19 5v14";
}

/// The picture for things of a category.
pub fn of(category: Category) -> &'static str {
    use Category as C;
    match category {
        C::Walls => WALL,
        C::Doors => DOOR,
        C::Windows => WINDOW,
        C::Floors => FLOOR,
        C::Roofs => ROOF,
        C::Ceilings => CEILING,
        C::Shafts => SHAFT,
        C::WallOpenings => OPENING,
        C::Stairs => STAIR,
        C::Ramps => RAMP,
        C::Railings => RAILING,
        C::WallSweeps => SWEEP,
        C::WallReveals => GROOVE,
        C::Soffits => SOFFIT,
        C::Fascias => FASCIA,
        C::Gutters => GUTTER,
        C::SlabEdges => SLAB_EDGE,
        C::StructuralFraming => BEAM,
        C::StructuralColumns | C::Columns => COLUMN,
        C::BeamSystems => BEAM_SYSTEM,
        C::Trusses => TRUSS,
        C::Foundations => FOOTING,
        C::Rebar => REBAR,
        C::Connections => CONNECTION,
        C::Ducts => DUCT,
        C::Pipes => PIPE,
        C::CableTrays => TRAY,
        C::Conduits => CONDUIT,
        C::ElectricalEquipment => PANEL,
        C::ElectricalFixtures | C::LightingFixtures => CIRCUIT,
        C::AirTerminals
        | C::MechanicalEquipment
        | C::PlumbingEquipment
        | C::PlumbingFixtures
        | C::Sprinklers
        | C::Equipment => EQUIPMENT,
        C::Rooms | C::Areas => ROOM,
        C::Topography => GROUND,
        C::GroundAreas => GROUND_AREA,
        C::ContourLabels => CONTOURS,
        C::Mass => MASS,
        C::Parts => PARTS,
        C::PropertyLines => PROPERTY,
        C::PathsOfTravel => TRAVEL,
        C::Site | C::Planting | C::Parking => TREE,
        C::Levels => LEVEL,
        C::Grids => GRID,
        C::ReferencePlanes => REFERENCE_PLANE,
        C::Sections => SECTION,
        C::Dimensions => DIMENSION,
        C::SpotElevations => SPOT,
        C::Lines => MODEL_LINE,
        C::ModelText => MODEL_TEXT,
        C::DetailLines => DETAIL_LINE,
        C::DetailItems => DETAIL_ITEM,
        C::Symbols => SYMBOL,
        C::FilledRegions => REGION,
        C::Tags | C::DoorTags => TAG,
        C::TextNotes => TEXT,
        C::Links => LINK,
        C::ImportedDrawings => IMPORT,
        _ => COMPONENT,
    }
}

/// A picture as SVG.
fn drawn(art: &str, ink: Color, accent: Color) -> String {
    let hex = |c: Color| {
        let [r, g, b, _] = c.into_rgba8();
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let (ink_alpha, accent_alpha) = (ink.a, accent.a);
    let (ink, accent) = (hex(ink), hex(accent));
    let parts = art.split('|').map(|part| {
        let (kind, path) = part.split_at(1);
        let path = path.trim();
        let line = |color: &str, alpha: f32, width: f32, more: &str| {
            format!(
                "<path d=\"{path}\" fill=\"none\" stroke=\"{color}\" stroke-opacity=\"{alpha}\" \
                 stroke-width=\"{width}\" {more}/>"
            )
        };
        match kind {
            "a" => line(&accent, accent_alpha, 1.7, ""),
            "h" => line(&accent, accent_alpha, 1.5, "stroke-dasharray=\"3 2.500\""),
            "d" => line(&accent, accent_alpha, 3.6, ""),
            "s" => {
                format!("<path d=\"{path}\" fill=\"{accent}\" fill-opacity=\"{accent_alpha}\"/>")
            }
            "f" => format!(
                "<path d=\"{path}\" fill=\"{accent}\" fill-opacity=\"{}\" stroke=\"{ink}\" \
                 stroke-opacity=\"{ink_alpha}\" stroke-width=\"1.4\"/>",
                accent_alpha * 0.2
            ),
            _ => line(&ink, ink_alpha, 1.4, ""),
        }
    });
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" \
         stroke-linecap=\"round\" stroke-linejoin=\"round\">{}</svg>",
        parts.collect::<String>()
    )
}

/// One picture in certain colours: which it is, then what they are.
type Key = (*const u8, [u8; 4], [u8; 4]);

thread_local! {
    /// Parsed only the first time that each is shown.
    static MADE: RefCell<HashMap<Key, svg::Handle>> = RefCell::default();
}

/// A picture so many pixels across.
pub fn show<'a, M: 'a>(art: &'static str, size: f32, ink: Color, accent: Color) -> Element<'a, M> {
    let key = (art.as_ptr(), ink.into_rgba8(), accent.into_rgba8());
    let handle = MADE.with_borrow_mut(|made| {
        let new = || svg::Handle::from_memory(drawn(art, ink, accent).into_bytes());
        made.entry(key).or_insert_with(new).clone()
    });
    svg(handle).width(size).height(size).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_is_well_formed() {
        for (name, art) in ALL {
            for part in art.split('|') {
                let (kind, path) = part.split_at(1);
                assert!("iahdfs".contains(kind), "{name}: {kind}");
                assert!(path.trim().starts_with('M'), "{name}: {path}");
                let allowed = |c: char| {
                    c.is_ascii_digit() || " .-,".contains(c) || "MLHVCSQAZmlhvcsqaz".contains(c)
                };
                assert!(path.chars().all(allowed), "{name}: {path}");
            }
            let text = drawn(art, Color::BLACK, Color::WHITE);
            assert_eq!(text.matches("<path").count(), art.split('|').count());
        }
    }
}
