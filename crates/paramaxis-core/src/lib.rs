//! Core building model for Paramaxis.
//!
//! A [`Document`] holds every element. It is read through `&self` queries and
//! changed only through a named [`Transaction`], which is the unit of undo.
//!
//! Internal units are millimetres (and mm², mm³) and radians.

mod adopt;
mod analysis;
mod annotation;
mod array;
mod boundary_walls;
pub mod browse;
mod cad_setup;
mod category;
mod check;
mod clip_file;
mod cloud;
mod color_scheme;
mod column_schedule;
mod concrete;
mod copy_views;
mod crop_shape;
mod curtain;
mod cut;
mod dig;
mod dimension_style;
mod document;
mod dormer;
mod drafting;
mod drafting_view;
mod eaves;
mod edging;
mod elevation_mark;
mod energy;
mod error;
mod extrude;
mod family;
mod family_plane;
mod file;
mod finish;
mod flows;
mod follow;
mod formula;
mod framing;
mod geometry;
mod global;
mod grid;
mod group;
mod group_file;
mod guide;
mod hatch;
mod import;
pub mod indicative;
mod joins;
mod joint;
mod keynotes;
mod legend;
mod line_style;
mod linework;
mod link;
mod loads;
mod lock;
mod looks;
mod material;
mod measure;
mod mesh;
mod model;
mod notes;
pub mod notices;
mod opening_build;
mod option;
mod own_values;
mod parameter;
mod part;
mod paste;
mod pens;
mod phase;
mod plane;
mod print;
mod project_parameter;
pub mod purge;
mod rail_host;
mod rails;
pub use rails::RailingMake;
mod raise;
mod received;
pub use received::{
    Item, Kept, Origin, Received, ReceivedProject, ReceivedShape, ReceivedType, ShownSet,
    is_global_id,
};
mod region_type;
mod regions;
mod revision;
mod roof;
mod schedule;
mod scope_box;
pub use column_schedule::ColumnBar;
mod section;
mod services;
mod sharing;
mod sheet;
mod sheet_size;
mod survey;
pub use sheet_size::{SheetShape, paper_name};
mod side_callout;
mod side_edge;
mod side_note;
mod site;
mod slab;
mod slant;
mod solver;
mod span;
mod stair;
mod stair_build;
mod stair_landing;
mod stair_numbers;
mod stair_run;
mod standards;
pub mod starter;
mod steel;
mod strength;
mod structure;
mod sun;
mod symbols;
mod tag_line;
mod tag_space;
mod tag_turn;
mod text;
mod timber;
mod transaction;
mod transform;
mod trim;
mod underlay;
mod upright;
mod upright_cut;
mod view;
mod walk;
mod wall;
mod wall_profile;

pub use analysis::{
    Analysis, Combination, CombinationResult, Joints, Load, LoadCase, LoadDirection, LoadKind,
    MemberResult, Reaction, Unsound,
};
pub use annotation::{Annotation, DimensionShape, Part, Reference};
pub use array::{ArrayKeeps, ArrayStep, InArray, MOST_IN_ARRAY};
pub use cad_setup::{
    CadColors, CadLayer, CadSetup, CadUnit, CadVersion, OTHER_LAYERS, cad_kinds, is_layer_name,
};
pub use category::{Category, CategoryKind, Color, ObjectStyle};
pub use check::{Clash, Fault};
pub use cloud::{
    CLOUD_FILES, CLOUD_SLICE, CloudBuilder, MOST_POINTS, PlacedCloud, PointCloud, is_cloud,
};
pub use color_scheme::{ColorFill, ColorKey, ColorRow, ColorScheme, KeyCorner};
pub use concrete::{ConcreteGrade, ConcreteUse};
pub use copy_views::SheetCopy;
pub use crop_shape::{MOST_CROP_CORNERS, box_of, stretched};
pub use curtain::{Bar, CLOSEST, Glazing, GridLine, Panel, Rim, Way};
pub use cut::ShaftShape;
pub use cut::within;
pub use dimension_style::{DimensionStyle, LengthUnit, TickMark};
pub use document::{DeletionImpact, Document};
pub use drafting::HEIGHT_OVER;
pub use drafting::{CurveSays, SpotSays};
pub use drafting::{Draft, Drawn, DrawnEdge, MarkShape, RegionFill, Side, ViewMark};
pub use eaves::RafterCut;
pub use edging::EdgeProfile;
pub use energy::{
    Beyond, EnergyModel, EnergyMonth, EnergyOpening, EnergySettings, EnergySpace, EnergySurface,
    EnergyYear, SurfaceKind, upright_sun,
};
pub use error::{Error, Result};
pub use extrude::{RoofProfile, SlopeArrow, profile_lines};
pub use family::{ComponentShape, Inside, Prism, Solid, SolidShape, SymbolLine};
pub use family_plane::{FamilyAxis, FamilyPlane};
pub use file::FORMAT_VERSION;
pub use finish::OpeningCoats;
pub use flows::{Branches, PanelRow, Section, Terminal};
pub use geometry::{Line2, Point2};
pub use global::{GLOBAL_KINDS, HeldLength, Hold};
pub use grid::GridName;
pub use group::{Assembly, Group};
pub use guide::GuideGrid;
pub use hatch::{
    Family as LineFamily, Hatch, Laid, Pattern, Patterns, Sizes, read_patterns, write_patterns,
};
pub use import::{
    ImportedDrawing, ImportedFill, ImportedPath, ImportedPicture, ImportedText, PICTURE_BYTES,
    PictureClip, PlacedDrawing,
};
pub use joins::{BuildingModel, RoomShape, RoomSpace, TopSlope, WallOpening, WallPiece, WallShape};
pub use keynotes::{Keynote, KeynoteOf, KeynoteTable, read_keynotes};
pub use legend::{Symbol, SymbolView};
pub use linework::{EdgeView, Place, Relined, ViewEdge, divide, whole_edge};
pub use link::{Drift, Linked, Monitor};
pub use loads::{Climate, RoomLoad};
pub use looks::{Lettering, ListKind, Listed, Stretch};
pub use material::{Coat, Layers, Material, Texture, USUAL};
pub use measure::{Lid, RoomEdge, RoomSums};
pub use mesh::{Face, Mesh, PlacedMesh};
pub use model::Through;
pub use model::{Design, ElementId, FamilyKind, ViewKind};
pub use notes::{Meets, NOTE_HEIGHT, Note, NoteOn, NoteShape};
pub use opening_build::{OpeningMake, OpeningPart, Piece};
pub use option::{DesignOption, OptionSet};
pub use parameter::{
    BuiltIn, DataType, MOST_ABOUT, NewParameter, Parameter, ParameterGroup, ParameterId,
    ParameterScope, ParameterSource, SharedGuid, Value,
};
pub use part::PartShape;
pub use paste::{Clip, PasteOn};
pub use pens::{Dashes, LineMark, LinePattern, LineWeights, OwnLinePattern, PENS, Pens};
pub use phase::{Moment, OwnPhaseFilter, Phase, PhaseFilter, PhaseStatus, Shown};
pub use plane::{ModelLine, Surface, WorkPlane};
pub use print::{Inks, NamedSetup, PrintSet, PrintSetup, Printed, Turned};
pub use project_parameter::ProjectParameter;
pub use region_type::{EdgeLine, RegionShape, RegionStyle};
pub use regions::Enclosure;
pub use revision::{CloudShow, Numbering, Revision, Revisions, SheetRevision};
pub use roof::RoofFace;
pub use schedule::{
    COLUMN_WIDTHS, Calculation, CellAlign, Column, Highlight, Schedule, ScheduleField,
    ScheduleFilter, ScheduleLook, ScheduleRow, ScheduleSort, Share, Test, Worked,
};
pub use section::{MOST_STEPS, SectionStep};
pub use services::{Circuit, Fitting, FittingKind, RunKind, ServiceSystem, SystemClass};
pub use sharing::{Local, Merge, Sharing, Synced, Workset};
pub use sheet::{
    Facing, PaperSize, Placed, ProjectInfo, SchedulePart, Sheet, TitleBlock, Viewport, read_pairs,
};
pub use side_edge::{NearEdge, SeenCurve, SeenEdge, SeenEdges, SideEdge, angle_between};
pub use side_note::{Edge, SideReference};
pub use site::{
    Bend, Course, boundary_from_bearings, boundary_of, outline_round, read_bearings, read_survey,
};
pub use slab::{Boundary, Loop, Region, SlabShape, is_inside};
pub use stair::{CurtainGrid, StairDrawn, StairRules, risers_in};
pub use stair_build::{StairParts, StairSupport};
pub use standards::{Copied, Standard};
pub use steel::{Grade, SteelRules, SteelUse};
pub use strength::{MemberCheck, MemberRules};
pub use structure::{ConnectionKind, Justification, Profile, StructuralType, Stuff};
pub use sun::{
    GroundPlane, SUMMER, StudyStep, SunMoment, SunPosition, SunPreset, SunSettings, SunStudy,
};
pub use survey::{Survey, SurveyPoint};
pub use symbols::Words;
pub use tag_line::{TagEnd, TagHost, TagLine};
pub use tag_space::TagsApart;
pub use tag_turn::TagTurn;
pub use text::{ModelText, TextAlign, TextFinish, TextStyle, font_file, runs_backwards};
pub use timber::{TimberGrade, TimberUse};
pub use transaction::{OpeningPlacement, Transaction};
pub use transform::Transform;
pub use underlay::{Underlay, UnderlayStyle};
pub use upright::{CropFrame, Orientation, Painted, SectionBox, Upright};
pub use upright_cut::{
    CutFace, CutLayers, Plane, cut_faces, cut_layers, depths, extent, stepped_faces, stepped_layers,
};
pub use view::{
    DetailLevel, DetailScales, Details, FilterUse, Graphics, Levels, Look, Setting, Sides, Sight,
    ViewFilter, ViewSettings, ViewTemplate, VisualStyle,
};
pub use walk::{EYE_HEIGHT, Stop, Walk};
pub use wall::{
    Layer, LayerFunction, LocationLine, TopConstraint, WallExtent, WallGeometry, WallJoin,
    WallPlacement, WallStructure, Wrap, Wrapping,
};

/// User-facing product name. Use this rather than repeating the literal.
pub const APP_NAME: &str = "Paramaxis";
