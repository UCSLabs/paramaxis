//! Application state. Every change to the model is one transaction here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Instant;

use iced::keyboard::{self, key};
use iced::widget::{
    button, checkbox, column, container, mouse_area, pane_grid, pick_list, pin, row, rule,
    scrollable, sensor, space, stack, text,
};
use iced::{
    Center, Element, Event, Fill, FillPortion, Point, Subscription, Task, Theme, event, mouse,
    window,
};
use paramaxis_core::{
    BuildingModel, BuiltIn, Category, ConnectionKind, Document, EdgeLine, EdgeView, ElementId,
    FilterUse, Graphics, LocationLine, Moment, Parameter, ParameterGroup, ParameterId, Result,
    RunKind, Setting, StructuralType, Symbol, SymbolView, TopConstraint, Transaction, Value,
    ViewFilter, ViewKind, VisualStyle, WallJoin, WorkPlane,
};
use paramaxis_tools::{
    Clicked, ComponentSettings, ComponentTool, CurtainJob, CurtainTool, DimensionTool, DraftKind,
    DraftTool, EyeKind, EyeTool, Facing, HoleSettings, HoleTool, JoinTool, LevelTool, LineKind,
    LineTool, ModelLineTool, ModifySettings, ModifyTool, NoteTool, OnSide, Op, OpeningSettings,
    OpeningTool, Outcome, Pointer, Prefer, RailingTool, RunSettings, RunTool, SiteKind, SiteTool,
    Sketch, SketchSettings, SnapKind, SnapOverride, StairSettings, StairTool, StructureKind,
    StructureSettings, StructureTool, TextTool, WallSettings, WallTool, elements_in,
    move_from_side, planes_facing,
};
use paramaxis_view::{Camera, Scene};

use paramaxis_exchange::CadFormat;

use crate::assistant::{self, Assistant};
use crate::bench::Bench;
use crate::browser::Node;
use crate::cropping::Cropping;
use crate::dock::{self, Dock, Panel};
use crate::elevation::{self, Elevation, Source};
use crate::family::{self, FamilyEditor};
use crate::files::{self, Files};
use crate::layers::{self, Layers};
use crate::manage::{self, Manage};
use crate::menu::{self, Filter, Item, Menu};
use crate::plan::{self, Choice, Plan};
use crate::properties::{self, Drafts, ViewDraft};
use crate::review::{self, Review};
use crate::schedule::{self, Schedule};
use crate::schedule_options;
use crate::section_box::Boxed;
use crate::settings::Settings;
use crate::sheet::{self, SheetView};
use crate::sketch_options;
use crate::strip::{Preference, Strip};
use crate::tool::{self, Done, RoomTool, SlabPick, TagTool, Tool};
use crate::tool_options::{self, Texts};
use crate::viewing::{self, Temporary};
use crate::viewport::{self, View};
use crate::views_3d::{Waiting, view_of};
use crate::visibility::{self, Visibility};
use crate::zoom::{self, Zoom};
use crate::{browser, exchange, help, history, icons, library, ribbon, sample, walk};
use paramaxis_core::browse::Listed;

/// Which way the writing of tags runs, as it is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagTurn(pub paramaxis_core::TagTurn);

impl std::fmt::Display for TagTurn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.name())
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Dock(dock::Message),
    File(files::Message),
    Browser(browser::Message),
    View(viewport::Message),
    /// Something done in one of the 3D views, which is then the one worked in.
    In3d(Option<ElementId>, Box<Message>),
    Plan(ElementId, plan::Message),
    Elevation(Source, elevation::Message),
    ToolOptions(tool_options::Message),
    ModifyOptions(tool::Message),
    OpeningOptions(tool_options::OpeningMessage),
    HoleOptions(tool_options::HoleMessage),
    ComponentOptions(tool_options::ComponentMessage),
    StairOptions(tool_options::StairMessage),
    StructureOptions(tool_options::StructureMessage),
    RunOptions(tool_options::RunMessage),
    SiteOptions(tool_options::SiteMessage),
    Family(ElementId, family::Message),
    /// A family's file was read. `None` if the user changed their mind.
    FamilyRead(std::result::Result<Option<String>, String>),
    Sketch(sketch_options::Message),
    Properties(properties::Message),
    Schedule(ElementId, schedule::Message),
    ScheduleOptions(schedule_options::Message),
    Sheet(ElementId, sheet::Message),
    SheetOptions(sheet::Edit),
    /// Which revision a cloud is for.
    CloudRevision(ElementId, Option<u32>),
    /// Puts its number back by its corner.
    CloudNumberBack(ElementId),
    MatchlineOnAll(ElementId, bool),
    /// Which view a reference is to.
    ReferTo(ElementId, paramaxis_core::Placed),
    Reshape(ElementId, crate::notes::Reshaped),
    /// How the next ones are drawn, and the view that they are to.
    ReferAs(Option<paramaxis_core::MarkShape>),
    ReferNext(paramaxis_core::Placed),
    Exchange(exchange::Message),
    Walk(walk::Message),
    Study(crate::sun_study::Message),
    Exported(std::result::Result<Option<std::path::PathBuf>, String>),
    Find(crate::find::Message),
    Spelling(crate::spelling::Message),
    History(history::Message),
    Run(Command),
    /// Shows another set of tools.
    Tab(Tab),
    /// Opens the menu under File, or closes it.
    FileMenu(bool),
    /// Goes from light to dark, or back.
    Theme,
    Help(help::Message),
    Recovery(crate::recovery::Message),
    /// Opens something that the ribbon has no room for, or a menu about it.
    Strip(Strip),
    Preference(Preference),
    CloseNodeMenu,
    /// Lists tabs of a pane that there is no room for, or closes that list.
    PaneMenu(Option<Vec<Panel>>),
    /// A linked scan was read, or could not be.
    Scan(
        String,
        std::result::Result<Arc<paramaxis_core::PointCloud>, String>,
    ),
    /// Opens the list of types under a button, or closes it.
    Kinds(Option<Kinds>),
    /// Goes to draw something of a type.
    Start(ElementId),
    /// Starts a kind of structure with one of its types.
    StartStructure(StructureKind, ElementId),
    DeleteNode(ElementId),
    /// Copies a 3D view that has a name.
    Duplicate3d(ElementId),
    /// Copies a drafting view, legend or schedule with all that is on it.
    DuplicateWhole(ElementId),
    /// Copies an elevation or a section, with what is drawn on it if so.
    DuplicateSide(paramaxis_core::Side, bool),
    DuplicateSheet(ElementId, paramaxis_core::SheetCopy),
    /// Selects everything of a type.
    SelectType(ElementId),
    /// Does something in one plan, whichever was used last.
    InView(Panel, Command),
    /// How much a plan shows. `None` is what suits its scale.
    Detail(ElementId, Option<paramaxis_core::DetailLevel>),
    UprightDetail(Panel, paramaxis_core::DetailLevel),
    /// Starts drawing the only part of a plan to show.
    /// Brings the whole model into the 3D view.
    FitModel,
    CloseMenu,
    /// A box was drawn over a view this large, to zoom to.
    ZoomTo(Panel, [Point; 2], iced::Size),
    Filter(menu::FilterMessage),
    /// Whether dimensions measure to the faces or the middles of walls.
    Prefer(Prefer),
    Pen(tool_options::PenEdit),
    /// Grids and the like are to be drawn along lines that are there, or not.
    LinePicks,
    LineShape(paramaxis_tools::Shape),
    /// Makes a grid of the parts drawn so far.
    LineFinish,
    /// Draws grids that turn, or ones that are a single line.
    LineJoined(bool),
    LineOffset(String),
    NoteOptions(crate::notes::Edit),
    NoteTo(ElementId, Box<paramaxis_core::Note>),
    RailFollows(bool),
    /// What clicks on curtain walls do.
    CurtainJob(CurtainJob),
    CurtainPart(bool),
    /// Puts mullions on every line, or goes back to the grid of the type.
    CurtainFill,
    CurtainReset,
    TagLeader(bool),
    TagTurn(TagTurn),
    /// Choose what else a tag is about.
    TagMore(ElementId),
    /// Whether the lines of a tag bend at one place.
    TagMerge(ElementId, bool),
    /// Joins the picked corner in another way.
    Join(WallJoin),
    /// The other of two crossing walls is to run through, or the usual one.
    Cross(bool),
    /// Makes the next wall round do it, or the one before.
    JoinTurn(bool),
    /// Whether detail lines are dashed.
    Dashed(bool),
    /// The style of lines to be drawn.
    LineStyle(Option<ElementId>),
    /// What the linework tool draws edges as.
    Linework(EdgeLine),
    /// Whether an extruded roof is drawn in curves.
    Curved(bool),
    /// Where the keys of keynotes are from.
    KeynoteFrom(paramaxis_tools::KeynoteFrom),
    /// The plane an extruded roof starts at, if not the walls.
    StartAt(Option<ElementId>),
    /// Which detail item to draw.
    DetailItem(ElementId),
    /// Changes, makes or loads a family to draw with.
    EditItem,
    NewItem,
    LoadItem,
    /// What to show on a legend, which way and how much of it.
    Symbol((ElementId, SymbolView, f64)),
    Visibility(visibility::Message),
    Manage(manage::Message),
    Layers(layers::Message),
    Assistant(assistant::Message),
    /// The window has come to the front.
    Focused,
    /// A file was read for a title block. `None` if the user changed their mind.
    TitleBlock(
        ElementId,
        std::result::Result<Option<paramaxis_exchange::CadDrawing>, String>,
    ),
    Review(review::Message),
    /// Starts placing copies of a group.
    PlaceGroup(ElementId),
    GroupFile(crate::group_files::Message),
    Key(keyboard::Key, keyboard::Modifiers),
    Frame(Instant),
    Captured(window::Screenshot),
}

/// Which types a button offers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kinds {
    Of(Category),
    /// Those of one kind of structure, which may share types with another.
    Structure(StructureKind),
    Components,
    /// Not types, but what can be selected.
    Switches,
}

/// A set of tools on the toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Architecture,
    Structure,
    Systems,
    Insert,
    Annotate,
    Analyse,
    Site,
    Collaborate,
    View,
    Manage,
    Modify,
}

impl Tab {
    pub const ALL: [Self; 11] = [
        Self::Architecture,
        Self::Structure,
        Self::Systems,
        Self::Insert,
        Self::Annotate,
        Self::Analyse,
        Self::Site,
        Self::Collaborate,
        Self::View,
        Self::Manage,
        Self::Modify,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Architecture => "Architecture",
            Self::Structure => "Structure",
            Self::Systems => "Systems",
            Self::Insert => "Insert",
            Self::Annotate => "Annotate",
            Self::Analyse => "Analyse",
            Self::Site => "Massing & Site",
            Self::Collaborate => "Collaborate",
            Self::View => "View",
            Self::Manage => "Manage",
            Self::Modify => "Modify",
        }
    }
}

/// Asks for the file of a family, and reads it.
fn read_family() -> Task<Message> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("Paramaxis family", &["json"]);
    let read = async move {
        let Some(file) = dialog.pick_file().await else {
            return Ok(None);
        };
        let text = std::fs::read_to_string(file.path());
        text.map(Some).map_err(|e| e.to_string())
    };
    Task::perform(read, Message::FamilyRead)
}

/// Something a button or a typed shortcut can do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Wall,
    /// Doors or windows.
    Opening(Category),
    /// Plain openings in walls.
    Hole,
    /// Cuts an opening in one floor, ceiling, roof or soffit.
    Through,
    /// Makes a dormer of two roofs and the walls between them.
    Dormer,
    /// Sketches a floor, roof or ceiling.
    Slab(Category),
    /// Draws grids or sections in a plan.
    Line(LineKind),
    /// Adds levels in an elevation or section.
    Level,
    /// Makes enclosed spaces into rooms.
    Room,
    /// Makes every enclosed space on the open plans a room.
    AllRooms,
    /// Furniture, columns and the like.
    Component,
    /// Stairs or ramps.
    Stair(Category),
    Railing,
    Structure(StructureKind),
    /// Draws ducts, pipes, trays or conduits.
    Services(RunKind),
    /// Draws ground, property lines and paths.
    Site(SiteKind),
    /// Compares two pieces of ground.
    CutAndFill,
    /// Makes floors, roofs or walls from the masses selected.
    FromMass(Category),
    /// Shows or hides every mass.
    ShowMasses,
    /// Opens the dialogs for checks and worksharing.
    Review(review::Page),
    /// Feeds the devices selected from the panel selected with them.
    Circuit,
    /// Selects all that the selection is joined to.
    Connected,
    /// Adds structure that follows from what is selected.
    Support(Support),
    Dimension,
    Tag,
    /// Chooses how walls meet.
    WallJoins,
    /// Changes the grid of a curtain wall.
    Curtain,
    Linework,
    /// Makes things the same type as another.
    MatchType,
    /// Draws lines on the work plane.
    ModelLine,
    /// Puts a camera, or draws the way for one to go.
    Eye(EyeKind),
    /// Shows the work plane as a grid, or stops.
    ShowPlane,
    /// Opens or closes a view straight at the work plane.
    Viewer,
    /// Tags every door and window on the plan in front.
    TagAll,
    /// Moves tags off each other and off other writing.
    TagsApart,
    /// Names the rooms that a section goes through.
    TagRoom,
    /// Opens the view that the callout or section in hand stands for.
    OpenMarked,
    /// Opens the sheet that the view in hand is on.
    OpenSheet,
    /// Opens the palette that finds words in notes.
    FindText,
    Spelling,
    Note,
    /// Takes a copy of what is selected, to put down elsewhere.
    Clip,
    /// The same, and deletes it.
    Cut,
    Paste,
    /// Puts it just where it was, on the view in front.
    PasteInPlace,
    /// Angles, radii, spot heights, lines and hatching.
    Draft(DraftKind),
    Zoom(Zoom),
    /// Shows in the browser where the view is, or the type selected.
    Find,
    /// Returns to selecting.
    Select,
    /// What Esc does: ends a chain, then the tool, then the selection.
    Cancel,
    Modify(Op),
    Fit,
    Delete,
    Snap(SnapOverride),
    /// Does the last thing again.
    Repeat,
    /// Draws more of what is selected.
    CreateSimilar,
    /// Selects everything of the same types, in the whole project or only in
    /// the plan of a level.
    SelectAll(Option<ElementId>),
    SelectPrevious,
    Flip,
    /// Holds the selection where it is, or lets it go.
    Pin(bool),
    /// Narrows the selection by category.
    Filter,
    /// Shows or hides a palette.
    Toggle(Panel),
    /// Opens the dialog for what the active plan shows.
    Visibility,
    /// Hides the selection in the active plan, or shows it again.
    HideSelection(bool),
    HideCategory,
    /// Hides things in the view last worked in, for a while.
    Temporary(Temporary),
    Style(paramaxis_core::VisualStyle),
    /// Cuts the 3D view down to a box, or stops.
    SectionBox(Boxed),
    /// The crop of the 3D view.
    Crop3d(Cropping),
    /// The crop of the plan in hand.
    CropPlan(Cropping),
    /// The crop of the elevation or section in hand.
    CropSide(Cropping),
    /// Casts shadows in the view last worked in, or stops.
    Shadows,
    /// Draws where the sun goes in the 3D view, or stops.
    SunPath,
    /// Gives the view last worked in a pane of its own, beside the others.
    Beside,
    /// Every view in a pane of its own.
    Tile,
    /// Every view as a tab in one pane.
    TabViews,
    /// Closes views that are behind others.
    CloseBehind,
    /// Keeps the 3D view looking the way it does, or lets it turn.
    Lock(crate::sun::Lock),
    /// Shows what the active plan hides, or stops.
    Reveal,
    /// Opens the dialogs for phases or design options.
    Manage(manage::Page),
    /// Takes down the selection in the phase of the active plan.
    Demolish,
    /// Makes the selection a group.
    Group,
    /// Starts changing the group selected, or brings its copies into line.
    EditGroup,
    Ungroup,
    /// Makes the selection an assembly, with views of its own.
    Assemble,
    Disassemble,
    CreateParts,
    MergeParts,
    /// Leaves the selected parts out.
    ExcludeParts,
    /// Puts back all that were left out of what the selected ones are part of.
    RestoreParts,
    /// Makes a schedule of the circuits of each panel selected.
    PanelSchedule,
}

/// Structure made from what is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Columns where the grid lines cross.
    ColumnsAtGrids,
    /// Beams along the grid lines.
    BeamsOnGrids,
    /// Footings under walls.
    WallFootings,
    /// Bars in concrete.
    Rebar,
    /// Plates at the ends of beams and the feet of columns.
    Connections,
}

impl Command {
    /// What to call it when offering to repeat it. Not everything is worth that.
    fn repeatable(self) -> Option<String> {
        Some(match self {
            Self::Wall => "Wall".into(),
            Self::Hole => "Wall opening".into(),
            Self::Through => "Slab opening".into(),
            Self::Dormer => "Dormer".into(),
            Self::Component => "Component".into(),
            Self::Stair(Category::Ramps) => "Ramp".into(),
            Self::Stair(_) => "Stair".into(),
            Self::Railing => "Railing".into(),
            Self::Structure(kind) => kind.name().into(),
            Self::Site(kind) => kind.name().into(),
            Self::Services(RunKind::RoundDuct) => "Round duct".into(),
            Self::Services(kind) => kind.category().name().trim_end_matches('s').into(),
            Self::Opening(Category::Doors) => "Door".into(),
            Self::Opening(_) => "Window".into(),
            Self::Slab(Category::Shafts) => "Shaft".into(),
            Self::Slab(c) => c.name().trim_end_matches('s').into(),
            Self::Eye(EyeKind::Camera) => "Camera".into(),
            Self::Eye(EyeKind::Walk) => "Walkthrough".into(),
            Self::Eye(EyeKind::Elevation) => "Elevation".into(),
            Self::Line(LineKind::Grid) => "Grid".into(),
            Self::Line(LineKind::Section) => "Section".into(),
            Self::Line(LineKind::Plane) => "Reference plane".into(),
            Self::Line(LineKind::Divider) => "Divide parts".into(),
            Self::Line(LineKind::Separator) => "Room line".into(),
            Self::Level => "Level".into(),
            Self::Dimension => "Dimension".into(),
            Self::Tag => "Tag".into(),
            Self::TagAll => "Tag all…".into(),
            Self::TagsApart => "Arrange tags".into(),
            Self::TagRoom => "Tag room".into(),
            Self::Crop3d(_) | Self::CropPlan(_) | Self::CropSide(_) => "Crop view".into(),
            Self::FindText => "Find/Replace".into(),
            Self::Spelling => "Check Spelling".into(),
            Self::OpenMarked => "Open its view".into(),
            Self::OpenSheet => "Open sheet".into(),
            Self::Note => "Text".into(),
            Self::ModelLine => "Model line".into(),
            Self::Draft(kind) => kind.name().into(),
            Self::Room => "Room".into(),
            Self::AllRooms => "All rooms".into(),
            Self::Modify(op) => op.name().into(),
            _ => return None,
        })
    }

    fn shortcut(self) -> String {
        crate::shortcuts::keys_of(self)
    }
}

/// The key that is held for usual shortcuts, as menus say it.
fn held_key() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl+"
    }
}

/// How many commands the menu offers to repeat.
const RECENT: usize = 5;

/// How many times smaller than life a drafting view is to begin with.
const DETAILS: u32 = 10;
const LEGENDS: u32 = 50;

/// Why there is nothing to tag a room for there.
const ROOMS_ON_PLANS: &str = "Plans say what every room is by themselves. Tag rooms on sections.";

/// Shortcuts are typed one letter after another, with no modifier key.
pub const SHORTCUTS: [(&str, Command, &str); 72] = [
    ("MA", Command::MatchType, "Match type"),
    ("LW", Command::Linework, "Linework"),
    ("CG", Command::Curtain, "Curtain grid"),
    ("WT", Command::Tile, "Tile views"),
    (
        "BX",
        Command::SectionBox(Boxed::Selection),
        "Section box around selection",
    ),
    ("DT", Command::Services(RunKind::Duct), "Duct"),
    ("PI", Command::Services(RunKind::Pipe), "Pipe"),
    ("CT", Command::Services(RunKind::CableTray), "Cable tray"),
    ("CN", Command::Services(RunKind::Conduit), "Conduit"),
    ("BM", Command::Structure(StructureKind::Beam), "Beam"),
    ("CL", Command::Structure(StructureKind::Column), "Column"),
    ("GP", Command::Group, "Group"),
    ("WA", Command::Wall, "Wall"),
    ("DR", Command::Opening(Category::Doors), "Door"),
    ("WN", Command::Opening(Category::Windows), "Window"),
    ("FL", Command::Slab(Category::Floors), "Floor"),
    ("RF", Command::Slab(Category::Roofs), "Roof"),
    ("CE", Command::Slab(Category::Ceilings), "Ceiling"),
    ("GR", Command::Line(LineKind::Grid), "Grid"),
    ("RP", Command::Line(LineKind::Plane), "Reference plane"),
    ("LL", Command::Level, "Level"),
    ("LI", Command::ModelLine, "Model line"),
    ("RM", Command::Room, "Room"),
    ("CM", Command::Component, "Component"),
    ("DI", Command::Dimension, "Dimension"),
    ("VG", Command::Visibility, "Visibility/Graphics"),
    ("EH", Command::HideSelection(true), "Hide in view"),
    ("VH", Command::HideCategory, "Hide category in view"),
    ("RH", Command::Reveal, "Reveal hidden"),
    ("HH", Command::Temporary(Temporary::Hide), "Temporary hide"),
    (
        "HI",
        Command::Temporary(Temporary::Isolate),
        "Temporary isolate",
    ),
    (
        "HC",
        Command::Temporary(Temporary::HideCategory),
        "Temporary hide category",
    ),
    (
        "IC",
        Command::Temporary(Temporary::IsolateCategory),
        "Temporary isolate category",
    ),
    (
        "HR",
        Command::Temporary(Temporary::Reset),
        "Reset temporary hide",
    ),
    ("WF", Command::Style(VisualStyle::Wireframe), "Wireframe"),
    ("HL", Command::Style(VisualStyle::HiddenLine), "Hidden line"),
    ("SD", Command::Style(VisualStyle::Shaded), "Shaded"),
    ("TG", Command::Tag, "Tag"),
    ("RT", Command::TagRoom, "Room tag"),
    ("TX", Command::Note, "Text"),
    ("MD", Command::Select, "Modify"),
    ("MV", Command::Modify(Op::Move), "Move"),
    ("CO", Command::Modify(Op::Copy), "Copy"),
    ("RO", Command::Modify(Op::Rotate), "Rotate"),
    ("MM", Command::Modify(Op::MirrorPick), "Mirror"),
    ("DM", Command::Modify(Op::MirrorDraw), "Mirror line"),
    ("OF", Command::Modify(Op::Offset), "Offset"),
    ("AL", Command::Modify(Op::Align), "Align"),
    ("TR", Command::Modify(Op::TrimCorner), "Corner"),
    ("SL", Command::Modify(Op::Split), "Split"),
    ("AR", Command::Modify(Op::Array), "Array"),
    ("RE", Command::Modify(Op::Scale), "Scale"),
    ("PN", Command::Pin(true), "Pin"),
    ("UP", Command::Pin(false), "Unpin"),
    ("ZF", Command::Fit, "Zoom to fit"),
    ("ZR", Command::Zoom(Zoom::Region), "Zoom region"),
    ("ZO", Command::Zoom(Zoom::Out), "Zoom out"),
    ("ZP", Command::Zoom(Zoom::Previous), "Previous zoom"),
    ("FF", Command::Find, "Find in Project Browser"),
    ("FR", Command::FindText, "Find and replace text"),
    ("DE", Command::Delete, "Delete"),
    ("RC", Command::Repeat, "Repeat last command"),
    ("CS", Command::CreateSimilar, "Create similar"),
    ("SA", Command::SelectAll(None), "Select all instances"),
    (
        "SE",
        Command::Snap(SnapOverride::Only(SnapKind::Endpoint)),
        "Snap to endpoints",
    ),
    (
        "SM",
        Command::Snap(SnapOverride::Only(SnapKind::Midpoint)),
        "Snap to midpoints",
    ),
    (
        "SI",
        Command::Snap(SnapOverride::Only(SnapKind::Intersection)),
        "Snap to intersections",
    ),
    (
        "SP",
        Command::Snap(SnapOverride::Only(SnapKind::Perpendicular)),
        "Snap perpendicular",
    ),
    (
        "SN",
        Command::Snap(SnapOverride::Only(SnapKind::Nearest)),
        "Snap to nearest",
    ),
    (
        "SC",
        Command::Snap(SnapOverride::Only(SnapKind::Centre)),
        "Snap to centres",
    ),
    (
        "PC",
        Command::Snap(SnapOverride::Only(SnapKind::Scanned)),
        "Snap to scanned points",
    ),
    ("SO", Command::Snap(SnapOverride::Off), "Snaps off"),
];

pub struct App {
    pub doc: Document,
    pub files: Files,
    pub view: View,
    /// What some views leave out until they are reset. It is not saved.
    pub temporary: Vec<(Panel, BTreeSet<ElementId>)>,
    /// The 3D view being worked in, if not the usual one.
    pub saved_view: Option<ElementId>,
    /// The other 3D views that are open.
    pub waiting: BTreeMap<Option<ElementId>, Waiting>,
    /// Where the other 3D views were looked at from before they were left.
    pub looked_from: HashMap<Option<ElementId>, paramaxis_core::Orientation>,
    /// How far the walkthrough that is open has got.
    pub walking: walk::Walking,
    /// The sun study, and how far it has got.
    pub studying: crate::sun_study::Studying,
    /// The view last worked in.
    pub last_view: Option<Panel>,
    /// Whether the 3D view still frames the whole model by itself.
    pub auto_fit: bool,
    /// Every wall after joining, kept up to date with the document.
    pub model: BuildingModel,
    pub plans: BTreeMap<ElementId, Plan>,
    pub elevations: BTreeMap<Source, Elevation>,
    /// The whole building in 3D, whatever the 3D view leaves out.
    pub scene: Arc<Scene>,
    /// The building as open views that leave something out show it.
    pub partial: BTreeMap<Source, (BuildingModel, Arc<Scene>)>,
    pub schedules: BTreeMap<ElementId, Schedule>,
    pub sheets: BTreeMap<ElementId, SheetView>,
    families: BTreeMap<ElementId, FamilyEditor>,
    component_settings: Option<ComponentSettings>,
    pub assistant: Assistant,
    /// The type of detail item drawn last.
    detail_item: Option<ElementId>,
    /// The same for symbols.
    sign: Option<ElementId>,
    /// What was last shown on a legend, and how.
    symbol: Option<(ElementId, SymbolView, f64)>,
    stair_settings: HashMap<Category, StairSettings>,
    /// Whether new railings go up and down with what is under them.
    rail_follows: bool,
    /// What was last done to curtain walls, and whether to part of a line.
    curtain_job: (CurtainJob, bool),
    structure_settings: HashMap<StructureKind, StructureSettings>,
    run_settings: Vec<(RunKind, RunSettings)>,
    /// The sheet last worked on, unless a plan has been since.
    pub active_sheet: Option<ElementId>,
    sheet_texts: sheet::Texts,
    pub dock: Dock,
    /// The active tool, if not simply selecting.
    pub tool: Option<Tool>,
    /// The tool is waiting for the user to select what it will act on.
    choosing: bool,
    /// What lines are drawn on. Without one, plans draw on their own level.
    pub work_plane: Option<WorkPlane>,
    /// The last solid text placed, for the next to be like.
    pub last_text: Option<TextTool>,
    /// What was copied last.
    pub clip: Option<Arc<crate::pasting::Copied>>,
    /// The same for other windows.
    pub shared: crate::pasting::Shared,
    /// Copies of unsaved work.
    pub recovery: crate::recovery::Recovery,
    last_note: NoteTool,
    pub find: crate::find::State,
    pub spelling: crate::spelling::State,
    /// What the linework tool last drew edges as.
    pub linework: EdgeLine,
    pub show_plane: bool,
    /// Whether the next thing clicked gives the work plane.
    pub picking_plane: bool,
    /// Whether clicks say what is to be of the same type.
    pub matching: Option<crate::matching::Matching>,
    /// Where the pointer last was while a tool was active.
    pointer: Option<(ElementId, Pointer)>,
    /// Parameters shared by everything selected.
    common: Vec<Parameter>,
    modify_settings: HashMap<Op, ModifySettings>,
    opening_settings: HashMap<Category, OpeningSettings>,
    hole_settings: HoleSettings,
    prefer: Prefer,
    sketch_settings: HashMap<Category, SketchSettings>,
    /// The type being edited in place of the selection, and any new name typed for it.
    editing_type: Option<ElementId>,
    type_name: Option<String>,
    /// The schedule whose settings are in the Properties palette, and what is
    /// typed there.
    editing_schedule: Option<ElementId>,
    schedule_texts: schedule_options::Texts,
    /// The wall tool's options while it is not active.
    settings: WallSettings,
    pub texts: Texts,
    drafts: Drafts,
    /// The start of a typed shortcut.
    keys: String,
    /// Something to tell the user, until they do something else.
    pub notice: Option<String>,
    /// Commands that can be repeated, latest first.
    recent: Vec<Command>,
    /// The last selection that was not empty.
    previous: BTreeSet<ElementId>,
    /// The plan last worked in.
    pub active: Option<ElementId>,
    pub browser: browser::State,
    /// The menu opened on something in the browser, and where.
    node_menu: Option<(Node, Point)>,
    /// The list of types open under a button, and where.
    pub type_menu: Option<(Kinds, Point)>,
    /// Tabs of a pane that there was no room for, listed where they were asked for.
    pub pane_menu: Option<(Vec<Panel>, Point)>,
    /// A view being dragged from the browser on to a sheet.
    dragging: Option<Panel>,
    /// Linked scans that are yet to be read, and where they are.
    pub scans: Vec<(String, Option<std::path::PathBuf>)>,
    /// Groups folded away in Properties.
    folded: BTreeSet<ParameterGroup>,
    pub tab: Tab,
    /// The one to go back to once nothing is selected.
    tab_before: Option<Tab>,
    /// Whether the menu under File is open.
    file_open: bool,
    pub dark: bool,
    /// What is open from the ribbon, and where the pointer was.
    pub strip: Option<(Strip, Point)>,
    /// Whether the ribbon shows for now, although it is folded away.
    pub peek: bool,
    pub preferences: Settings,
    menu: Option<Menu>,
    pub filter: Option<Filter>,
    pub visibility: Option<Visibility>,
    pub manage: Option<Manage>,
    pub layers: Option<Layers>,
    pub help: Option<help::Help>,
    pub review: Review,
    /// The group being changed, and the number of the first element that did
    /// not exist when that began.
    editing_group: Option<(ElementId, u64)>,
    /// The building at other moments than when it is finished, for the open
    /// plans that show one.
    pub moments: BTreeMap<Moment, BuildingModel>,
    /// Those of the moments that elevations, sections and 3D views show.
    pub moment_scenes: BTreeMap<Moment, Arc<Scene>>,
    /// Whether the move that is going on is of something dragged.
    grabbed: bool,
    /// A distance that is being typed anew.
    retype: Option<plan::Retype>,
    /// How views were looked at before.
    pub looks: BTreeMap<Panel, zoom::Trail>,
    /// Whether a box is being drawn round what to zoom to.
    pub zooming: bool,
    /// Whether the browser is to be scrolled to what was found in it.
    reveal: bool,
    view_draft: ViewDraft,
    bench: Option<Bench>,
}

/// Has lines drawn in a plan there to be mirrored about.
fn show_axes(doc: &Document, tool: &mut Tool, view: ElementId) {
    if let Tool::Modify(tool) = tool
        && tool.op == Op::MirrorPick
    {
        let drawn = doc.detail_lines_on(view).into_iter();
        tool.axes = drawn.map(|(_, line)| line).collect();
    }
}

impl App {
    /// Starts a new project, or a sample building of `floors`.
    pub fn new(floors: Option<usize>, bench: bool) -> Self {
        let doc = match floors {
            Some(floors) => sample::floors(floors),
            None => sample::empty(),
        };
        Self::with_document(doc.expect("the starting model is valid"), bench)
    }

    /// Starts with a file if one is given, and otherwise as [`Self::new`].
    pub fn start(
        floors: Option<usize>,
        whole: bool,
        file: Option<std::path::PathBuf>,
        bench: bool,
        assistant: bool,
    ) -> (Self, Task<Message>) {
        let mut app = match floors.filter(|_| whole) {
            Some(floors) => {
                let doc = sample::building(floors).expect("the sample building is valid");
                Self::with_document(doc, bench)
            }
            None => Self::new(floors, bench),
        };
        if bench {
            crate::bench::times(&app.doc);
        }
        app.assistant.on = assistant;
        app.preferences = Settings::load();
        crate::shortcuts::choose(&app.preferences.shortcuts);
        app.notice = app.updated(crate::help::VERSION);
        app.shared = crate::pasting::Shared::usual();
        if !bench {
            app.recovery = crate::recovery::Recovery::usual();
        }
        app.set_dark(app.preferences.dark);
        app.follow_fade();
        app.follow_study();
        crate::given::listen();
        let task = file.map_or_else(Task::none, |path| files::read(path).map(Message::File));
        (app, task)
    }

    /// Replaces the document, keeping only the window itself.
    pub fn replace_document(&mut self, doc: Document, files: Files) {
        let (assistant, dark) = (std::mem::take(&mut self.assistant), self.dark);
        let bench = self.bench.take();
        let preferences = std::mem::take(&mut self.preferences);
        // What was copied can be put down in the next project.
        let clip = self.clip.take().map(|copied| copied.elsewhere());
        let shared = std::mem::take(&mut self.shared);
        // What was open has been saved, or is not wanted.
        self.recovery.clear();
        let recovery = std::mem::take(&mut self.recovery);
        *self = Self::with_document(doc, false);
        (self.clip, self.shared) = (clip, shared);
        self.recovery = recovery;
        self.bench = bench;
        self.preferences = preferences;
        (self.assistant, self.dark) = (assistant, dark);
        self.files = files;
    }

    pub fn with_document(mut doc: Document, bench: bool) -> Self {
        // Everything is worked out from it here, so none of it is a change.
        doc.take_changes();
        let model = BuildingModel::new(&doc);
        let scene = Arc::new(Scene::new(&model));
        let level = *doc.levels().first().expect("a project has a level");
        let plan = doc.view_of(ViewKind::FloorPlan { level });
        let plan = plan.expect("every level has a plan");
        let mut app = Self {
            scene: scene.clone(),
            partial: BTreeMap::new(),
            temporary: vec![],
            saved_view: None,
            waiting: BTreeMap::new(),
            walking: Default::default(),
            studying: Default::default(),
            looked_from: HashMap::new(),
            last_view: None,
            view: View {
                style: paramaxis_core::VisualStyle::Shaded,
                detail: paramaxis_core::DetailLevel::Fine,
                sun: None,
                sky: Arc::default(),
                pens: Arc::default(),
                locked: false,
                on_foot: false,
                skip: Arc::default(),
                drags: Some(false),
                carried: None,
                sketch: None,
                plane_grid: None,
                key: 0,
                camera: Camera::fit(scene.centre(), scene.radius()),
                whole: scene.clone(),
                section_box: None,
                crop: None,
                square: 0.0,
                scene,
                selected: Arc::default(),
            },
            auto_fit: true,
            plans: BTreeMap::new(),
            model,
            elevations: BTreeMap::new(),
            schedules: BTreeMap::new(),
            sheets: BTreeMap::new(),
            families: BTreeMap::new(),
            component_settings: None,
            assistant: Assistant::default(),
            detail_item: None,
            sign: None,
            symbol: None,
            stair_settings: HashMap::new(),
            rail_follows: false,
            curtain_job: (CurtainJob::Add(paramaxis_core::Way::Upright), false),
            structure_settings: HashMap::new(),
            run_settings: vec![],
            active_sheet: None,
            sheet_texts: BTreeMap::new(),
            dock: Dock::new(plan, doc.schedules().first().copied()),
            tool: None,
            choosing: false,
            work_plane: None,
            last_text: None,
            clip: None,
            shared: Default::default(),
            recovery: Default::default(),
            last_note: NoteTool::default(),
            find: Default::default(),
            spelling: Default::default(),
            linework: EdgeLine::Invisible,
            show_plane: false,
            picking_plane: false,
            matching: None,
            pointer: None,
            common: vec![],
            modify_settings: HashMap::new(),
            opening_settings: HashMap::new(),
            hole_settings: HoleSettings::default(),
            prefer: Prefer::Faces,
            sketch_settings: HashMap::new(),
            editing_type: None,
            type_name: None,
            editing_schedule: None,
            schedule_texts: BTreeMap::new(),
            settings: WallSettings::new(doc.default_wall_type()),
            texts: Texts::new(),
            drafts: Drafts::new(),
            keys: String::new(),
            notice: None,
            recent: vec![],
            previous: BTreeSet::new(),
            active: None,
            browser: browser::State::default(),
            node_menu: None,
            type_menu: None,
            pane_menu: None,
            dragging: None,
            scans: vec![],
            folded: BTreeSet::new(),
            tab: Tab::Architecture,
            tab_before: None,
            file_open: false,
            dark: false,
            strip: None,
            peek: false,
            preferences: Settings::default(),
            menu: None,
            filter: None,
            visibility: None,
            manage: None,
            layers: None,
            help: None,
            review: Review::new(),
            editing_group: None,
            moments: BTreeMap::new(),
            moment_scenes: BTreeMap::new(),
            grabbed: false,
            retype: None,
            looks: BTreeMap::new(),
            zooming: false,
            reveal: false,
            view_draft: ViewDraft::default(),
            bench: bench.then(Bench::new),
            files: Files::new(&doc),
            doc,
        };
        app.sync_views();
        app.refresh_partial();
        if app.view.locked {
            app.restore_view();
        }
        app
    }

    pub fn title(&self) -> String {
        let changed = if self.files.is_modified(&self.doc) {
            "*"
        } else {
            ""
        };
        format!(
            "{}{changed} - {}",
            self.files.name(),
            paramaxis_core::APP_NAME
        )
    }

    /// Goes light or dark, drawings and all.
    /// What to say when this version runs for the first time, having
    /// remembered that it has. Nothing the very first time of all.
    fn updated(&mut self, now: &str) -> Option<String> {
        let last = self.preferences.version.replace(now.into());
        if last.as_deref() == Some(now) {
            return None;
        }
        self.preferences.save();
        last.map(|last| {
            format!(
                "Paramaxis is now version {now}, after {last}. About Paramaxis, in Help, says \
                 what is new."
            )
        })
    }

    fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        plan::set_dark(dark);
        self.plans.values().for_each(Plan::redraw);
        self.sheets.values().for_each(SheetView::redraw);
    }

    pub fn theme(&self) -> Theme {
        crate::theme::of(self.dark).clone()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.respond(message);
        self.follow_in_3d();
        if self.recovery.has_kept() && !self.files.is_modified(&self.doc) {
            self.recovery.clear();
        }
        // Whatever it was may have called for scans, which take a while to read.
        let scans = std::mem::take(&mut self.scans).into_iter();
        let scans = scans.map(|(path, file)| {
            let read = async move {
                match file {
                    None => Err("it is not there any more".into()),
                    Some(file) => paramaxis_exchange::read_cloud(&file).map(Arc::new),
                }
            };
            Task::perform(read, move |cloud| Message::Scan(path.clone(), cloud))
        });
        let scans: Vec<_> = scans.collect();
        match scans.is_empty() {
            true => task,
            false => Task::batch(scans.into_iter().chain([task])),
        }
    }

    /// Keeps what is being drawn in 3D up to date, and the pointer followed
    /// while there is something to draw.
    fn follow_in_3d(&mut self) {
        let drawn = match &self.tool {
            Some(Tool::ModelLine(tool)) => Some(Arc::new(tool.preview(&self.doc))),
            _ => None,
        };
        if drawn != self.view.sketch {
            self.view.sketch = drawn;
        }
    }

    /// Shows a scan that has been read.
    fn show_scan(
        &mut self,
        path: &str,
        read: std::result::Result<Arc<paramaxis_core::PointCloud>, String>,
    ) {
        // The project may have changed for another since.
        if !self.doc.links().iter().any(|(_, p)| *p == path) {
            return;
        }
        match read {
            Err(problem) => self.notice = Some(format!("Scan not loaded: {path}: {problem}")),
            Ok(cloud) => {
                let (kept, total, moved) = (cloud.len(), cloud.total, cloud.origin);
                self.doc
                    .set_linked(path, Some(paramaxis_core::Linked::of_cloud(cloud)));
                self.model_changed();
                let mut told = match kept as u64 == total {
                    true => format!("Scan loaded, with {total} points."),
                    false => format!("Scan loaded, showing {kept} of its {total} points."),
                };
                if moved.x != 0.0 || moved.y != 0.0 {
                    told += &format!(
                        " It was far from its origin, so {:.1} km east and {:.1} km north were \
                         taken off.",
                        moved.x / 1e6,
                        moved.y / 1e6
                    );
                }
                self.notice = Some(told);
            }
        }
    }

    fn respond(&mut self, message: Message) -> Task<Message> {
        let message = match message {
            Message::In3d(id, message) => {
                self.turn_to(id);
                *message
            }
            message => message,
        };
        let wanted = matches!(
            message,
            Message::Filter(menu::FilterMessage::Help)
                | Message::Visibility(visibility::Message::Help)
                | Message::Manage(manage::Message::Help)
                | Message::Layers(layers::Message::Help)
                | Message::Review(
                    review::Message::Help
                        | review::Message::Browsing(crate::browsing::Message::Help)
                        | review::Message::Revisions(crate::revisions::Message::Help)
                        | review::Message::WorkPlane(crate::work_plane::Message::Help)
                        | review::Message::Sun(crate::sun::Message::Help)
                        | review::Message::Materials(crate::materials::Message::Help)
                        | review::Message::ColorSchemes(crate::color_schemes::Message::Help)
                        | review::Message::Patterns(crate::patterns::Message::Help)
                        | review::Message::Detail(crate::detail_levels::Message::Help)
                        | review::Message::Bring(crate::bring::Message::Help)
                        | review::Message::Standards(crate::standards::Message::Help)
                        | review::Message::Measuring(crate::measuring::Message::Help)
                        | review::Message::Cad(crate::cad_setups::Message::Help)
                        | review::Message::Tags(crate::tag_all::Message::Help)
                        | review::Message::Parameters(crate::project_parameters::Message::Help)
                        | review::Message::Globals(crate::global_parameters::Message::Help)
                        | review::Message::Underlay(crate::underlay::Message::Help)
                        | review::Message::Styles(crate::object_styles::Message::Help)
                        | review::Message::LinePatterns(crate::line_patterns::Message::Help)
                        | review::Message::LineWeights(crate::line_weights::Message::Help)
                        | review::Message::ModelText(crate::model_text::Message::Help)
                        | review::Message::Note(crate::notes::Message::Help)
                        | review::Message::Referring(crate::referring::Message::Help)
                        | review::Message::Keynotes(crate::keynotes::Message::Help)
                        | review::Message::Print(crate::print::Message::Help)
                        | review::Message::BoxSize(crate::box_size::Message::Help)
                        | review::Message::Coordinates(crate::coordinates::Message::Help)
                        | review::Message::Paste(crate::pasting::Message::Help)
                        | review::Message::Templates(crate::templates::Message::Help)
                )
        );
        if wanted {
            self.update_help(help::Message::Open);
            return Task::none();
        }
        // Done with once something is chosen. Others come of only moving about.
        let menu_done = matches!(
            message,
            Message::Browser(_)
                | Message::Properties(_)
                | Message::Run(_)
                | Message::SelectType(_)
                | Message::DeleteNode(_)
                | Message::Duplicate3d(_)
                | Message::DuplicateWhole(_)
                | Message::DuplicateSide(..)
                | Message::DuplicateSheet(..)
                | Message::Key(..)
        );
        if menu_done {
            self.node_menu = None;
            self.type_menu = None;
        }
        // These come of opening it, or by themselves.
        let idle = matches!(
            message,
            Message::Strip(_)
                | Message::Dock(_)
                | Message::Kinds(_)
                | Message::Scan(..)
                | Message::Assistant(_)
                | Message::Focused
        );
        if !idle {
            self.strip = None;
            self.peek &= matches!(message, Message::Tab(_));
        }
        let chosen = matches!(
            message,
            Message::File(_)
                | Message::Exchange(_)
                | Message::Run(_)
                | Message::Key(..)
                | Message::Tab(_)
                | Message::Theme
        );
        if chosen {
            self.file_open = false;
        }
        let before = self.view.selected.is_empty();
        self.note_look(&message);
        let task = self.handle(message);
        self.follow_selection(before);
        self.share_selection();
        match std::mem::take(&mut self.reveal) {
            true => Task::batch([task, browser::reveal()]),
            false => task,
        }
    }

    /// Brings what can be done with a selection to hand as soon as there is
    /// one, and goes back when it has gone.
    fn follow_selection(&mut self, was_empty: bool) {
        let is_empty = self.view.selected.is_empty();
        if was_empty && !is_empty && self.tool.is_none() && self.tab != Tab::Modify {
            self.tab_before = Some(self.tab);
            self.tab = Tab::Modify;
        } else if !was_empty
            && is_empty
            && let Some(tab) = self.tab_before.take()
        {
            self.tab = tab;
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::File(message) => return self.update_file(message).map(Message::File),
            Message::Dock(message) => {
                if matches!(message, dock::Message::Front(_)) {
                    self.pane_menu = None;
                }
                // Let go of, wherever that was.
                if matches!(message, dock::Message::Released) && self.dragging.take().is_some() {
                    self.notice = None;
                }
                let pressed = match message {
                    dock::Message::Pressed(_, panel) => view_of(panel),
                    _ => None,
                };
                if self.dock.update(message) {
                    if let Some(id) = pressed {
                        self.show_3d(id);
                    }
                    self.sync_views();
                    return self.restore_schedules();
                }
            }
            Message::Browser(browser::Message::NewSchedule(category)) => {
                let schedule = paramaxis_core::Schedule::standard(category);
                self.add_schedule(schedule);
            }
            Message::Browser(browser::Message::NewAreaPlan(plan)) => self.add_area_plan(&plan),
            Message::Browser(browser::Message::NewSheet) => self.add_sheet(),
            Message::Browser(browser::Message::NewDrafting) => {
                self.add_drafting_view(false);
                return browser::start_typing();
            }
            Message::Browser(browser::Message::NewLegend) => {
                self.add_drafting_view(true);
                return browser::start_typing();
            }
            Message::Browser(browser::Message::New3d) => {
                self.add_3d(None);
                return browser::start_typing();
            }
            Message::DuplicateWhole(id) => {
                self.apply_drafts();
                let mut made = None;
                self.change("Duplicate View", |t| {
                    made = Some(t.duplicate_whole(id)?);
                    Ok(())
                });
                if let Some(id) = made {
                    self.name_new_view(id);
                    return browser::start_typing();
                }
            }
            Message::DuplicateSheet(id, with) => {
                self.apply_drafts();
                if !self.blocked_by_sketch() {
                    self.run(Command::Select);
                    self.make_sheet("Duplicate Sheet", |t| t.duplicate_sheet(id, with));
                }
            }
            Message::DuplicateSide(side, detailing) => {
                self.apply_drafts();
                let mut made = None;
                self.change("Duplicate View", |t| {
                    made = Some(t.duplicate_side(side, detailing)?);
                    Ok(())
                });
                if let Some(id) = made {
                    self.name_new_view(id);
                    return browser::start_typing();
                }
            }
            Message::Duplicate3d(id) => {
                self.add_3d(Some(id));
                return browser::start_typing();
            }
            Message::Browser(browser::Message::Left(panel)) => {
                // Only a sheet that can be seen can be dropped on.
                let sheets = self.sheets.keys().copied();
                let mut sheets = sheets.filter(|s| self.dock.is_visible(Panel::Sheet(*s)));
                if is_held() && sheets.next().is_some() {
                    self.dragging = Some(panel);
                    let what = panel.title(&self.doc);
                    self.notice = Some(format!("Let go of {what} where it goes on the sheet."));
                }
            }
            Message::Browser(browser::Message::Menu(node)) => {
                self.node_menu = Some((node, pointer()));
            }
            Message::Browser(browser::Message::Type(kind)) => {
                self.apply_drafts();
                self.editing_type = Some(kind);
                self.refresh_common();
            }
            Message::Browser(browser::Message::Rename(id)) => {
                let name = self.doc.name(id).unwrap_or_default().to_string();
                self.browser.renaming = Some((id, name));
                self.node_menu = None;
                return browser::start_typing();
            }
            Message::Browser(browser::Message::Renamed) => {
                if let Some((id, name)) = self.browser.renaming.take()
                    && self.doc.name(id) != Ok(name.trim())
                {
                    self.change("Rename", |t| t.rename(id, name.trim()));
                }
            }
            Message::Tab(tab) => {
                // Pressed again, it folds away again.
                self.peek = self.preferences.folded && !(self.peek && self.tab == tab);
                self.tab = tab;
                self.tab_before = None;
            }
            Message::FileMenu(open) => self.file_open = open,
            Message::Strip(strip) => self.open_strip(strip, pointer()),
            Message::Preference(change) => self.prefer(change),
            Message::Theme => {
                self.set_dark(!self.dark);
                self.preferences.dark = self.dark;
                self.preferences.save();
            }
            Message::CloseNodeMenu => self.node_menu = None,
            Message::PaneMenu(tabs) => self.pane_menu = tabs.map(|t| (t, pointer())),
            Message::Scan(path, read) => self.show_scan(&path, read),
            Message::Kinds(kinds) => self.type_menu = kinds.map(|k| (k, pointer())),
            Message::Start(kind) => {
                self.type_menu = None;
                self.start_type(kind);
            }
            Message::StartStructure(structure, kind) => {
                self.type_menu = None;
                self.run(Command::Structure(structure));
                if let Some(Tool::Structure(t)) = &mut self.tool {
                    t.settings.type_id = kind;
                }
            }
            Message::DeleteNode(id) => self.change("Delete", |t| t.delete(id)),
            Message::SelectType(kind) => {
                self.set_selection(self.doc.instances_of(kind).into_iter().collect());
            }
            // Taken apart before it gets here.
            Message::In3d(_, message) => return self.handle(*message),
            Message::InView(panel, command) => {
                if let Some(id) = view_of(panel) {
                    self.turn_to(id);
                }
                if let Panel::Plan(view) = panel {
                    self.active = Some(view);
                }
                self.last_view = Some(panel);
                self.run(command);
            }
            Message::Detail(view, detail) => self.set_detail(view, detail),
            Message::UprightDetail(panel, detail) => self.set_upright_detail(panel, detail),
            Message::FitModel => {
                self.auto_fit = true;
                self.fit_view();
            }
            Message::Prefer(prefer) => {
                self.prefer = prefer;
                if let Some(Tool::Dimension(tool)) = &mut self.tool {
                    tool.prefer = prefer;
                }
            }
            Message::Symbol(symbol) => {
                self.symbol = Some(symbol);
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.symbol = Some(symbol);
                }
            }
            Message::DetailItem(kind) => {
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.item = Some(kind);
                    match tool.kind {
                        DraftKind::Sign => self.sign = Some(kind),
                        _ => self.detail_item = Some(kind),
                    }
                }
            }
            Message::EditItem => {
                if let Some(Tool::Draft(tool, _)) = &self.tool
                    && let Some(family) = tool.item.and_then(|k| self.doc.family_of(k).ok())
                {
                    self.open_family(family);
                }
            }
            Message::NewItem => {
                if let Some(Tool::Draft(tool, _)) = &self.tool {
                    let category = match tool.kind {
                        DraftKind::Sign => Category::Symbols,
                        _ => Category::DetailItems,
                    };
                    self.new_family(category);
                }
            }
            Message::LoadItem => return read_family(),
            Message::StartAt(plane) => {
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.start = plane;
                }
            }
            Message::KeynoteFrom(from) => {
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.escape();
                    tool.from = from;
                }
            }
            Message::Curved(on) => {
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.curved = on;
                }
            }
            Message::Pen(edit) => {
                let pen = match &mut self.tool {
                    Some(Tool::ModelLine(tool)) => &mut tool.pen,
                    Some(Tool::Draft(tool, _)) => &mut tool.pen,
                    _ => return Task::none(),
                };
                tool_options::edit_pen(pen, &mut self.texts, edit);
            }
            Message::LinePicks => {
                if let Some(Tool::Line(tool)) = &mut self.tool {
                    tool.set_picking(true);
                }
            }
            Message::LineShape(shape) => {
                if let Some(Tool::Line(tool)) = &mut self.tool {
                    tool.set_shape(shape);
                }
            }
            Message::LineFinish => {
                if let Some(Tool::Line(tool)) = &mut self.tool {
                    let made = tool.finish(&mut self.doc);
                    self.notice = None;
                    self.marked(made);
                }
            }
            Message::LineJoined(on) => {
                if let Some(Tool::Line(tool)) = &mut self.tool {
                    tool.set_joined(on);
                }
            }
            Message::LineOffset(typed) => {
                if let Some(Tool::Line(tool)) = &mut self.tool {
                    tool.offset = tool_options::length_of(&typed).unwrap_or(tool.offset);
                    self.texts.insert(tool_options::Field::Offset, typed);
                }
            }
            Message::NoteOptions(edit) => self.update_note_options(edit),
            Message::NoteTo(id, to) => self.change_note(id, *to),
            Message::Linework(line) => self.set_linework(line),
            Message::LineStyle(style) => {
                if let Some(Tool::ModelLine(tool)) = &mut self.tool {
                    tool.style = style;
                }
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.style = style;
                }
            }
            Message::Dashed(on) => {
                if let Some(Tool::ModelLine(tool)) = &mut self.tool {
                    tool.dashed = on;
                }
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.dashed = on;
                }
            }
            Message::Join(join) => {
                if let Some(Tool::Join(tool)) = &self.tool {
                    let done = tool.set(&mut self.doc, join);
                    self.joined(done);
                }
            }
            Message::Cross(usual) => {
                if let Some(Tool::Join(tool)) = &self.tool {
                    let done = tool.cross(&mut self.doc, usual);
                    self.joined(done);
                }
            }
            Message::JoinTurn(forwards) => {
                if let Some(Tool::Join(tool)) = &self.tool {
                    let done = tool.turn(&mut self.doc, forwards);
                    self.joined(done);
                }
            }
            Message::CurtainJob(job) => {
                if let Some(Tool::Curtain(tool)) = &mut self.tool {
                    tool.set_job(job);
                }
            }
            Message::CurtainPart(on) => {
                if let Some(Tool::Curtain(tool)) = &mut self.tool {
                    tool.part = on;
                }
            }
            Message::CurtainFill | Message::CurtainReset => {
                if let Some(Tool::Curtain(tool)) = &mut self.tool
                    && let Some(wall) = tool.wall
                {
                    tool.escape();
                    match matches!(message, Message::CurtainReset) {
                        true => self.change("Reset Curtain Grid", |t| t.reset_glazing(wall)),
                        false => self.change("Add Mullions", |t| {
                            t.edit_glazing(wall, |g, _| {
                                g.fill_bars();
                                Ok(())
                            })
                        }),
                    }
                }
            }
            Message::RailFollows(on) => {
                self.rail_follows = on;
                if let Some(Tool::Railing(tool)) = &mut self.tool {
                    tool.follows = on;
                }
            }
            Message::TagLeader(on) => {
                if let Some(Tool::Tag(tool)) = &mut self.tool {
                    tool.leader = on;
                }
            }
            Message::TagMore(to) => {
                self.tool = Some(Tool::Tag(TagTool {
                    to: Some(to),
                    leader: true,
                    ..TagTool::default()
                }));
            }
            Message::TagMerge(id, on) => {
                self.notice = None;
                self.hold_plans_still(id);
                self.change("Merge Leaders", |t| t.merge_tag_lines(id, on));
            }
            Message::TagTurn(TagTurn(turn)) => {
                if let Some(Tool::Tag(tool)) = &mut self.tool {
                    tool.turn = turn;
                }
            }
            Message::Browser(browser::Message::Open(panel)) => {
                self.apply_drafts();
                match panel {
                    Panel::View | Panel::Saved(_) => {
                        self.show_3d(view_of(panel).flatten());
                        self.sync_views();
                        return Task::none();
                    }
                    Panel::Sheet(id) => self.active_sheet = Some(id),
                    Panel::Plan(id) => {
                        self.active = Some(id);
                        self.active_sheet = None;
                    }
                    _ => {}
                }
                self.last_view = Some(panel);
                self.dock.open(panel);
                self.sync_views();
                return self.restore_schedules();
            }
            Message::Browser(message) => drop(self.browser.look(&message)),
            Message::View(viewport::Message::Menu { at, aspect, window }) => {
                let under = self.view.under(at, aspect);
                self.open_menu(self.panel_3d(), under, window);
            }
            Message::ZoomTo(panel, corners, size) => self.zoom_to(panel, corners, size),
            Message::CloseMenu => self.menu = None,
            Message::Filter(message) => self.update_filter(message),
            Message::Visibility(message) => self.update_visibility(message),
            Message::Manage(message) => self.update_manage(message),
            Message::Layers(message) => self.update_layers(message),
            Message::Assistant(message) => return self.update_assistant(message),
            Message::Focused => self.shared.look(),
            Message::CloudNumberBack(id) => {
                self.notice = None;
                self.change("Move Revision Number", |t| t.set_cloud_number(id, None));
            }
            Message::CloudRevision(id, to) => {
                self.change("Revision", |t| t.set_cloud_revision(id, to));
            }
            Message::MatchlineOnAll(id, on) => {
                self.change("Matchline", |t| t.set_matchline(id, on));
            }
            Message::ReferTo(id, to) => {
                self.change("View Reference", |t| t.set_reference(id, Some(to)));
            }
            Message::Reshape(id, to) => self.reshape(id, to),
            Message::ReferAs(shape) => {
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.escape();
                    tool.mark = shape;
                }
            }
            Message::ReferNext(to) => {
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.refers_to = Some(to);
                }
            }
            Message::TitleBlock(_, Ok(None)) => {}
            Message::TitleBlock(_, Err(problem)) => {
                self.notice = Some(format!("Not used: {problem}"));
            }
            Message::TitleBlock(id, Ok(Some(read))) => {
                self.notice = None;
                let name = read.drawing.name.clone();
                let drawing = Arc::new(read.drawing);
                self.change("Title Block", |t| {
                    t.set_title_block(&name, drawing)?;
                    let sheet = t.sheet(id)?.clone();
                    let sheet = sheet.framed(t, Some(name.trim().into()));
                    t.set_sheet(id, sheet)
                });
                if self.notice.is_none() && !read.notes.is_empty() {
                    self.notice = Some(exchange::summary("Title block changed", &read.notes));
                }
            }
            Message::Review(message) => return self.update_review(message),
            Message::SiteOptions(message) => {
                if let Some(Tool::Site(tool)) = &mut self.tool {
                    tool_options::update_site(tool, &mut self.texts, message);
                }
            }
            Message::GroupFile(message) => return self.update_group_files(message),
            Message::PlaceGroup(kind) => {
                if !self.blocked_by_sketch() {
                    self.run(Command::Select);
                    self.tool = Some(Tool::Group(kind));
                    self.expect_plan();
                }
            }
            Message::View(message) => {
                self.last_view = Some(self.panel_3d());
                if self.view.locked && matches!(message, viewport::Message::Orbit(_)) {
                    self.notice = Some(
                        "The 3D view is locked. Unlock it, under the view, to turn it.".into(),
                    );
                }
                use viewport::Message as V;
                if matches!(message, V::Stretched) {
                    self.keep_section_box();
                    self.keep_crop_3d();
                    return Task::none();
                }
                match message {
                    V::Pull(pull) => {
                        self.auto_fit = false;
                        self.carry(pull);
                        return Task::none();
                    }
                    V::Dropped(keep) => {
                        self.put_down(keep);
                        return Task::none();
                    }
                    _ => {}
                }
                self.auto_fit &= matches!(message, V::Pick { .. });
                if let V::Hover { at, aspect } = message {
                    if let Some(Tool::ModelLine(tool)) = &mut self.tool {
                        let (eye, toward) = sight(&self.view, at, aspect);
                        tool.space_pointer(&self.doc, eye, toward);
                    }
                    return Task::none();
                }
                // Model lines are drawn where the sight line meets their plane.
                if let (Some(Tool::ModelLine(tool)), V::Pick { at, aspect, .. }) =
                    (&mut self.tool, &message)
                {
                    let (eye, toward) = sight(&self.view, *at, *aspect);
                    self.notice = None;
                    let made = tool.space_click(&mut self.doc, eye, toward, 50.0);
                    self.marked(made);
                    return Task::none();
                }
                if let (Some(Tool::Linework(_)), V::Pick { at, aspect, .. }) =
                    (&self.tool, &message)
                    && !self.choosing
                {
                    let side = self.side_of(self.panel_3d()).flatten();
                    let found = self.edge_in_3d(side, *at, *aspect);
                    return self.restyle_edge(EdgeView::Upright(side), found);
                }
                if matches!(message, V::Orbit(_) | V::Pan(..) | V::Zoom { .. }) {
                    self.walking.pause();
                }
                if let Some((picked, choice)) = self.view.update(message) {
                    return self.pick(picked, choice);
                }
            }
            Message::Plan(level, message) => return self.update_plan(level, message),
            Message::Elevation(source, message) => {
                return self.update_elevation(source, message);
            }
            Message::ToolOptions(message) => {
                if let Some(Tool::Wall(tool)) = &mut self.tool {
                    tool_options::update(&mut tool.settings, &mut self.texts, message);
                    tool.refresh_preview(&mut self.doc);
                }
            }
            Message::ModifyOptions(message) => {
                if let Some(Tool::Modify(tool)) = &mut self.tool {
                    tool::update(tool, &mut self.texts, message);
                }
            }
            Message::Sketch(message) => self.update_sketch(message),
            Message::StairOptions(message) => {
                if let Some(Tool::Stair(tool)) = &mut self.tool {
                    let spiral = tool.settings.spiral;
                    tool_options::update_stair(&mut tool.settings, &mut self.texts, message);
                    if tool.settings.spiral != spiral {
                        // What was clicked meant something else.
                        tool.escape();
                    }
                }
            }
            Message::RunOptions(message) => {
                if let Some(Tool::Run(tool)) = &mut self.tool {
                    tool_options::update_run(&mut tool.settings, &mut self.texts, message);
                }
                self.refresh_tool();
            }
            Message::StructureOptions(message) => {
                if let Some(Tool::Structure(tool)) = &mut self.tool {
                    tool_options::update_structure(&mut tool.settings, &mut self.texts, message);
                }
            }
            Message::ComponentOptions(message) => return self.component_options(message),
            Message::Family(id, message) => return self.edit_family(id, message),
            Message::FamilyRead(Ok(None)) => {}
            Message::FamilyRead(Ok(Some(text))) => self.load_family(&text),
            Message::FamilyRead(Err(problem)) => {
                self.notice = Some(format!("Not loaded: {problem}"));
            }
            Message::HoleOptions(message) => {
                if let Some(Tool::Hole(tool, _)) = &mut self.tool {
                    tool_options::update_hole(&mut tool.settings, &mut self.texts, message);
                }
            }
            Message::OpeningOptions(tool_options::OpeningMessage::LoadFamilies) => {
                if let Some(Tool::Opening(tool)) = &self.tool {
                    let category = tool.category;
                    self.change("Load Families", |t| sample::load_families(t, category));
                }
            }
            Message::OpeningOptions(message) => {
                if let Some(Tool::Opening(tool)) = &mut self.tool {
                    tool_options::update_opening(&mut tool.settings, &mut self.texts, message);
                }
            }
            Message::Schedule(id, schedule::Message::Export) => {
                self.apply_drafts();
                let name = self.doc.name(id).unwrap_or("Schedule").to_string();
                if let Some(text) = schedule::delimited(&self.doc, &self.model, id) {
                    return sheet::save(name, "Comma-separated values", "csv", text.into_bytes())
                        .map(Message::Exported);
                }
            }
            Message::Schedule(id, message) => self.update_schedule(id, message),
            Message::ScheduleOptions(message) => self.edit_schedule(message),
            Message::Sheet(id, message) => self.update_sheet(id, message),
            Message::SheetOptions(edit) => return self.edit_sheet(edit),
            Message::Exchange(message) => return self.exchange(message),
            Message::Walk(message) => return self.update_walk(message),
            Message::Study(message) => return self.update_study(message),
            Message::Exported(result) => {
                self.notice = match result {
                    Ok(None) => None,
                    Ok(Some(path)) => Some(format!("Saved {}", path.display())),
                    Err(problem) => Some(format!("Not saved: {problem}")),
                };
            }
            Message::Properties(message) => self.edit_properties(message),
            Message::History(message) => self.travel(message),
            Message::Find(message) => self.update_find(message),
            Message::Spelling(message) => self.update_spelling(message),
            Message::Help(message) => self.update_help(message),
            Message::Recovery(message) => {
                return self.update_recovery(message).map(Message::Recovery);
            }
            Message::Run(command) => self.run(command),
            Message::Key(key, modifiers) => {
                if self.recovery.is_offering() {
                    return match self.recovery.shortcut(&key) {
                        Some(message) => self.update(Message::Recovery(message)),
                        None => Task::none(),
                    };
                }
                if let Some(message) = files::shortcut(&key, modifiers, &self.files) {
                    return self.update(Message::File(message));
                }
                // Nothing behind a prompt responds.
                if self.files.is_blocking() {
                    return Task::none();
                }
                if matches!(key, key::Key::Named(key::Named::Escape))
                    && self.browser.renaming.take().is_some()
                {
                    return Task::none();
                }
                if self.assistant.is_asking() {
                    if matches!(key, key::Key::Named(key::Named::Escape)) {
                        return self.update_assistant(assistant::Message::Answered(false));
                    }
                    return Task::none();
                }
                let is = |name| key == key::Key::Named(name);
                if is(key::Named::F1) || self.help.is_some() {
                    self.update_help(match self.help {
                        None => help::Message::Open,
                        Some(_) if is(key::Named::F1) || is(key::Named::Escape) => {
                            help::Message::Close
                        }
                        Some(_) => return Task::none(),
                    });
                    return Task::none();
                }
                if self.review.page.is_some() {
                    if matches!(key, key::Key::Named(key::Named::Escape)) {
                        self.review.page = None;
                    }
                } else if self.layers.is_some() {
                    if matches!(key, key::Key::Named(key::Named::Escape)) {
                        self.layers = None;
                    }
                } else if self.manage.is_some() {
                    if matches!(key, key::Key::Named(key::Named::Escape)) {
                        // Unlike Done, this forgets what was typed.
                        self.manage = None;
                    }
                } else if self.visibility.is_some() {
                    if matches!(key, key::Key::Named(key::Named::Escape)) {
                        self.update_visibility(visibility::Message::Close);
                    }
                } else if self.filter.is_some() {
                    match key {
                        key::Key::Named(key::Named::Escape) => self.filter = None,
                        key::Key::Named(key::Named::Enter) => {
                            self.update_filter(menu::FilterMessage::Ok);
                        }
                        _ => {}
                    }
                } else if self.menu.take().is_none() {
                    if modifiers.command() && key.as_ref() == key::Key::Character("p") {
                        return self.open_print();
                    }
                    self.key(&key, modifiers);
                }
            }
            Message::Frame(now) => {
                // Scans are part of what is to be timed, so it waits for them.
                let mut links = self.doc.links().into_iter();
                let waiting = links
                    .any(|(id, p)| paramaxis_core::is_cloud(p) && self.doc.cloud(id).is_none());
                if !waiting && let Some(mut bench) = self.bench.take() {
                    let task = bench.frame(now, self);
                    self.bench = Some(bench);
                    return task;
                }
            }
            Message::Captured(shot) => {
                crate::bench::save(&shot);
                return iced::exit();
            }
        }
        Task::none()
    }

    /// Keeps a drawing for each plan and elevation that has a tab, and no others.
    /// Schedules are only worked out while they can be seen.
    pub fn sync_views(&mut self) {
        self.keep_moments();
        let dock = &self.dock;
        self.temporary.retain(|(panel, _)| match panel {
            Panel::Saved(id) => self.doc.is_named_view(*id),
            _ => dock.is_open(*panel),
        });
        let open = self.dock.open_schedules();
        self.schedules.retain(|id, _| open.contains(id));
        for id in open {
            let schedule = self.schedules.entry(id);
            let schedule = schedule.or_insert_with(|| Schedule::new(id));
            if schedule.stale && self.dock.is_visible(Panel::Schedule(id)) {
                let moment = self.doc.moment_listed(id);
                let model = moment.map(|moment| {
                    let made = || BuildingModel::at(&self.doc, Some(moment.clone()));
                    &*self.moments.entry(moment.clone()).or_insert_with(made)
                });
                schedule.refresh(&self.doc, model.unwrap_or(&self.model));
            }
        }
        let open = self.dock.open_families();
        self.families.retain(|id, _| open.contains(id));
        for id in open {
            let editor = || FamilyEditor::new(&self.doc, id);
            self.families.entry(id).or_insert_with(editor);
        }
        let open = self.dock.open_sheets();
        self.sheets.retain(|id, _| open.contains(id));
        for id in open {
            let sheet = self.sheets.entry(id).or_insert_with(|| SheetView::new(id));
            if sheet.stale && self.dock.is_visible(Panel::Sheet(id)) {
                sheet.refresh(&self.doc, &self.model, &self.scene);
            }
        }
        let open = self.dock.open_plans();
        self.plans.retain(|view, _| open.contains(view));
        for view in open {
            if self.plans.contains_key(&view) {
                continue;
            }
            if let Some(moment) = self.doc.moment_of(view) {
                let made = || BuildingModel::at(&self.doc, Some(moment.clone()));
                self.moments.entry(moment.clone()).or_insert_with(made);
            }
            let model = model_in(&self.doc, &self.model, &self.moments, view);
            if let Some(plan) = Plan::new(&self.doc, model, view) {
                self.plans.insert(view, plan);
            }
        }
        self.cast_shadows();
        self.sync_3d();
        let open = self.dock.open_elevations();
        self.elevations.retain(|source, _| open.contains(source));
        let surface = self.work_plane.and_then(|p| self.doc.surface(&p).ok());
        for source in open {
            if !self.elevations.contains_key(&source) {
                self.hide_on(source);
            }
            let model = self.partial.get(&source).map_or(&self.model, |(m, _)| m);
            if !self.elevations.contains_key(&source)
                && let Some(view) = Elevation::new(&self.doc, model, source, surface)
            {
                self.elevations.insert(source, view);
            }
        }
        self.light_elevations();
        self.sync_work_plane();
        self.hold_back();
    }

    fn restore_schedules(&self) -> Task<Message> {
        Task::batch(self.schedules.values().map(Schedule::restore))
    }

    fn update_schedule(&mut self, id: ElementId, message: schedule::Message) {
        let Some(schedule) = self.schedules.get_mut(&id) else {
            return;
        };
        match message {
            schedule::Message::Scrolled(viewport) => schedule.scrolled(viewport),
            schedule::Message::Selected(row) => {
                let elements = schedule.elements(row).iter().copied().collect();
                self.run(Command::Select);
                self.set_selection(elements);
            }
            schedule::Message::Typed(row, field, typed) => {
                // Moving to another cell applies the one before.
                if !schedule.is_typing(row, field) {
                    self.apply_drafts();
                }
                if let Some(schedule) = self.schedules.get_mut(&id) {
                    schedule.typed(&self.doc, row, field, typed);
                }
            }
            schedule::Message::Submitted => self.apply_drafts(),
            schedule::Message::Chose(row, field, value) => {
                let ids = schedule.elements(row).to_vec();
                self.apply_drafts();
                let column = self.doc.schedule(id).ok().and_then(|s| s.fields.get(field));
                let column = column.map(|f| f.column);
                if let Some(paramaxis_core::Column::Parameter(parameter)) = column {
                    let holders = schedule::holders(&self.doc, &ids, parameter);
                    self.set_cell(&holders, parameter, &value);
                }
            }
            schedule::Message::TypeChose(row, kind) => {
                let ids = schedule.elements(row).to_vec();
                self.apply_drafts();
                self.change("Change type", |t| {
                    ids.iter().try_for_each(|e| t.change_type(*e, kind))
                });
            }
            // Handled before this, as it takes a while.
            schedule::Message::Export => {}
            schedule::Message::Grab(field, room) => schedule.grabbed(field, room),
            schedule::Message::Dragged(x) => schedule.dragged(&self.doc, x),
            schedule::Message::Dropped => {
                if let Some((field, width)) = schedule.dropped() {
                    self.set_column_width(id, field, Some(width));
                }
            }
            schedule::Message::Fit(field) => {
                schedule.dropped();
                self.set_column_width(id, field, None);
            }
            schedule::Message::Edit => {
                if !self.blocked_by_sketch() {
                    self.run(Command::Select);
                    self.show_schedule_options(id);
                }
            }
        }
    }

    /// `None` for as wide as it needs to be.
    fn set_column_width(&mut self, id: ElementId, field: usize, width: Option<f64>) {
        self.apply_drafts();
        let Ok(mut schedule) = self.doc.schedule(id).cloned() else {
            return;
        };
        if let Some(field) = schedule.fields.get_mut(field).filter(|f| f.width != width) {
            field.width = width;
            self.change("Column Width", |t| t.set_schedule(id, schedule));
        }
    }

    fn component_options(&mut self, message: tool_options::ComponentMessage) -> Task<Message> {
        use tool_options::ComponentMessage as M;
        let Some(Tool::Component(tool)) = &mut self.tool else {
            return Task::none();
        };
        match message {
            M::Type(id) => tool.settings.type_id = id,
            M::Submitted => self.texts.clear(),
            M::Offset(typed) => {
                let offset = tool_options::length_of(&typed);
                tool.settings.offset = offset.unwrap_or(tool.settings.offset);
                self.texts.insert(tool_options::Field::BaseOffset, typed);
            }
            M::Library(entry) => self.load_family(entry.file),
            M::FromFile => {
                return read_family();
            }
            M::Edit => {
                let family = self.doc.family_of(tool.settings.type_id);
                if let Ok(family) = family {
                    self.open_family(family);
                }
            }
            M::New(category) => {
                self.new_family(category);
            }
        }
        Task::none()
    }

    /// Makes a family to start from, and opens it.
    fn new_family(&mut self, category: Category) {
        let families = self.doc.loaded_families().into_iter();
        let names: Vec<_> = families.map(|(id, _)| id).collect();
        let name = self.free_name("New family", &names);
        let mut made = None;
        self.change("New Family", |t| {
            made = Some(library::create(t, &name, category)?);
            Ok(())
        });
        if let Some(family) = made {
            self.place_family(family);
            self.open_family(family);
        }
    }

    fn load_family(&mut self, text: &str) {
        let mut loaded = None;
        self.change("Load Family", |t| {
            loaded = Some(t.load_family_file(text)?);
            Ok(())
        });
        if let Some(family) = loaded {
            self.place_family(family);
        }
    }

    /// Makes the Component tool place a family from now on.
    fn place_family(&mut self, family: ElementId) {
        let (Ok(category), Some(kind)) = (
            self.doc.category(family),
            self.doc.types_of(family).first().copied(),
        ) else {
            return;
        };
        match category {
            Category::DetailItems => self.detail_item = Some(kind),
            Category::Symbols => self.sign = Some(kind),
            _ => {}
        }
        match &mut self.tool {
            Some(Tool::Component(tool)) if !category.is_hosted() && !category.is_for_drawings() => {
                tool.settings.type_id = kind;
            }
            Some(Tool::Draft(tool, _)) if tool.kind == DraftKind::Sign => {
                tool.item = self.sign;
            }
            Some(Tool::Draft(tool, _)) if matches!(tool.kind, DraftKind::Item | DraftKind::Row) => {
                tool.item = self.detail_item;
            }
            _ => {}
        }
    }

    fn open_family(&mut self, family: ElementId) {
        self.run(Command::Select);
        self.dock.open(Panel::Family(family));
        self.sync_views();
    }

    fn edit_family(&mut self, id: ElementId, message: family::Message) -> Task<Message> {
        let Some(editor) = self.families.get_mut(&id) else {
            return Task::none();
        };
        if editor.look(&self.doc, &message) {
            return Task::none();
        }
        self.notice = None;
        // What was typed goes first, as a button may depend on it.
        if let Some(typed) = editor.typed() {
            self.change("Edit Family", typed);
        }
        if let family::Message::Save = message {
            let name = self.doc.name(id).unwrap_or_default().to_string();
            return match self.doc.family_to_file(id) {
                Ok(text) => sheet::save(name, "Paramaxis family", "json", text.into_bytes())
                    .map(Message::Exported),
                Err(_) => Task::none(),
            };
        }
        if self.notice.is_none()
            && !matches!(message, family::Message::Submitted)
            && let Some(mut editor) = self.families.remove(&id)
        {
            self.change("Edit Family", |t| editor.act(t, &message));
            editor.refresh(&self.doc);
            self.families.insert(id, editor);
        }
        Task::none()
    }

    fn add_sheet(&mut self) {
        if self.blocked_by_sketch() {
            return;
        }
        self.run(Command::Select);
        // A new sheet is likely to be like the last one.
        let last = self
            .doc
            .sheets()
            .last()
            .and_then(|id| self.doc.sheet(*id).ok().cloned());
        let sheet = paramaxis_core::Sheet {
            number: self.doc.next_sheet_number(),
            name: "Unnamed".into(),
            viewports: vec![],
            // It has not been through any of them.
            revisions: String::new(),
            revised: Default::default(),
            ..last.unwrap_or_default()
        };
        self.make_sheet("New Sheet", |t| t.create_sheet(sheet));
    }

    /// Adds a sheet and opens it.
    fn make_sheet(
        &mut self,
        name: &str,
        make: impl FnOnce(&mut paramaxis_core::Transaction<'_>) -> paramaxis_core::Result<ElementId>,
    ) {
        let mut made = None;
        self.change(name, |t| {
            made = Some(make(t)?);
            Ok(())
        });
        if let Some(id) = made {
            self.select(None);
            self.active_sheet = Some(id);
            self.dock.open(Panel::Sheet(id));
            self.sync_views();
        }
    }

    /// Puts what is being dragged on a sheet, with its middle where it was let go.
    fn drop_on_sheet(&mut self, id: ElementId, at: paramaxis_core::Point2) {
        use paramaxis_core::Placed;
        let view = match self.dragging.take() {
            Some(Panel::Plan(view)) => Placed::Plan(view),
            Some(Panel::Elevation(Source::Facing(facing))) => Placed::Elevation(facing),
            Some(Panel::Elevation(Source::Section(view))) => Placed::Section(view),
            Some(Panel::Schedule(table)) => Placed::Schedule(table),
            Some(Panel::View) => Placed::Model,
            Some(Panel::Saved(id)) => Placed::Saved(id),
            _ => return,
        };
        let Ok(mut sheet) = self.doc.sheet(id).cloned() else {
            return;
        };
        if let Some(other) = self.doc.sheet_of(view) {
            let name = Panel::Sheet(other).title(&self.doc);
            self.notice = Some(format!("That is on a sheet already: {name}."));
            return;
        }
        sheet.viewports.push(paramaxis_core::Viewport {
            view,
            at,
            scale: self.doc.scale_of(view),
            part: None,
        });
        let last = sheet.viewports.len() - 1;
        self.notice = None;
        self.change("Place View", |t| t.set_sheet(id, sheet));
        if let Some(view) = self.sheets.get_mut(&id) {
            view.selected = Some(last);
        }
    }

    /// Goes to draw something of a type.
    fn start_type(&mut self, kind: ElementId) {
        let Ok(category) = self.doc.category(kind) else {
            return;
        };
        match category {
            Category::Walls => self.run(Command::Wall),
            c if c.is_hosted() => self.run(Command::Opening(c)),
            c if c.is_slab() => self.run(Command::Slab(c)),
            Category::Stairs | Category::Ramps => self.run(Command::Stair(category)),
            _ => {
                let mut kinds = StructureKind::ALL.into_iter();
                match kinds.find(|k| k.types(&self.doc).contains(&kind)) {
                    Some(structure) => self.run(Command::Structure(structure)),
                    None => self.run(Command::Component),
                }
            }
        }
        match &mut self.tool {
            Some(Tool::Wall(t)) => t.settings.wall_type = kind,
            Some(Tool::Opening(t)) => t.settings.type_id = kind,
            Some(Tool::Sketch(t)) => t.settings.type_id = kind,
            Some(Tool::Stair(t)) => t.settings.type_id = kind,
            Some(Tool::Structure(t)) => t.settings.type_id = kind,
            Some(Tool::Component(t)) => t.settings.type_id = kind,
            _ => {}
        }
    }

    /// The types that a button can start with.
    fn types_for(&self, kinds: Kinds) -> Vec<Item<Message>> {
        let categories = match kinds {
            Kinds::Switches => return self.switches(),
            Kinds::Of(category) => vec![category],
            Kinds::Structure(structure) => vec![structure.category()],
            Kinds::Components => {
                let all = self.doc.loaded_families().into_iter().map(|(_, c)| c);
                let all = all.filter(|c| !c.is_hosted() && !c.is_for_drawings());
                all.collect::<BTreeSet<_>>().into_iter().collect()
            }
        };
        // What goes along them is under the same button.
        let along: &[Category] = match kinds {
            Kinds::Of(Category::Walls) => &[Category::WallSweeps, Category::WallReveals],
            Kinds::Of(Category::Floors) => &[Category::SlabEdges],
            Kinds::Of(Category::Roofs) => &[Category::Fascias, Category::Gutters],
            _ => &[],
        };
        let name = |id| self.doc.name(id).unwrap_or_default();
        let types: Vec<_> = match kinds {
            Kinds::Structure(structure) => structure.types(&self.doc),
            _ => categories
                .into_iter()
                .flat_map(|c| self.doc.types_in(c))
                .collect(),
        };
        let types = types.into_iter();
        let along = along.iter().flat_map(|c| self.doc.types_in(*c)).take(10);
        // No more than there is room for on a small screen.
        let room = 24 - along.clone().count();
        let types = types.take(room).chain(along).map(|id| {
            let family = self.doc.family_of(id).map_or("", name);
            Item::Action {
                label: format!("{family}: {}", name(id)),
                shortcut: String::new(),
                message: Some(match kinds {
                    Kinds::Structure(structure) => Message::StartStructure(structure, id),
                    _ => Message::Start(id),
                }),
            }
        });
        let types: Vec<_> = types.collect();
        match types.is_empty() {
            true => vec![Item::Action {
                label: "None loaded yet".into(),
                shortcut: String::new(),
                message: None,
            }],
            false => types,
        }
    }

    /// The elevation or section that was last worked in.
    fn upright_in_front(&self) -> Option<(paramaxis_core::Side, paramaxis_tools::Plane)> {
        let Some(Panel::Elevation(source)) = self.last_view else {
            return None;
        };
        let view = self.elevations.get(&source)?;
        Some((view.side()?, *view.plane()))
    }

    fn update_sheet(&mut self, id: ElementId, message: sheet::Message) {
        self.apply_drafts();
        self.active_sheet = Some(id);
        let Some(view) = self.sheets.get_mut(&id) else {
            return;
        };
        match message {
            sheet::Message::ViewChanged(to) => view.set_view(Some(to)),
            sheet::Message::Dropped(at) => self.drop_on_sheet(id, at),
            sheet::Message::Drawing(at, reach) => {
                let side = paramaxis_core::Side::Sheet(id);
                match &mut self.tool {
                    Some(Tool::Modify(tool)) => {
                        let on = OnSide {
                            side,
                            paper: 1.0,
                            at,
                            reach,
                        };
                        if tool.op == Op::MirrorPick {
                            tool.axes = view.lines_near(at, reach);
                        }
                        let chosen = &self.view.selected;
                        tool.side_pointer(&mut self.doc, &self.model, chosen, on);
                    }
                    Some(Tool::Draft(tool, _)) => {
                        tool.side_pointer(&self.doc, side, at);
                        if tool.pen.picking {
                            tool.offer(&view.pickable(&self.doc, at, reach), at, reach);
                        }
                    }
                    Some(Tool::Note(tool)) => tool.pointer(Some(side), at),
                    Some(Tool::Paste(tool)) => tool.side_pointer(side, at),
                    _ => {}
                }
            }
            sheet::Message::Drew(at, reach) => {
                let side = paramaxis_core::Side::Sheet(id);
                view.selected = None;
                self.notice = None;
                if let Some(Tool::Paste(tool)) = &mut self.tool {
                    tool.side_pointer(side, at);
                    let made = tool.place(&mut self.doc);
                    self.pasted(made);
                    return;
                }
                if let Some(Tool::Modify(tool)) = &mut self.tool {
                    let on = OnSide {
                        side,
                        paper: 1.0,
                        at,
                        reach,
                    };
                    if tool.op == Op::MirrorPick {
                        tool.axes = view.lines_near(at, reach);
                    }
                    let chosen = &self.view.selected;
                    let done = tool.side_click(&mut self.doc, &self.model, chosen, on);
                    self.modified(done);
                    return;
                }
                let made = match &mut self.tool {
                    Some(Tool::Draft(tool, _)) => {
                        if tool.pen.picking {
                            tool.offer(&view.pickable(&self.doc, at, reach), at, reach);
                        }
                        tool.side_click(&mut self.doc, side, at, reach)
                    }
                    Some(Tool::Note(tool)) => tool.side_click(&mut self.doc, side, at),
                    _ => Ok(None),
                };
                self.marked(made);
            }
            sheet::Message::Sketching(pointer) => {
                if let Some(Tool::Sketch(sketch)) = &mut self.tool {
                    let (ends, mut lines) = view.guides();
                    if sketch.mode() == paramaxis_tools::SketchMode::PickLines {
                        let found = view.pickable(&self.doc, pointer.at, pointer.reach);
                        lines = found.into_iter().map(|(_, line)| line).collect();
                    }
                    sketch.side_pointer((ends, &lines), pointer);
                }
            }
            sheet::Message::Sketched(pointer, choice) => {
                self.notice = None;
                if let Some(Tool::Sketch(sketch)) = &mut self.tool {
                    let (ends, mut lines) = view.guides();
                    if sketch.mode() == paramaxis_tools::SketchMode::PickLines {
                        let found = view.pickable(&self.doc, pointer.at, pointer.reach);
                        lines = found.into_iter().map(|(_, line)| line).collect();
                    }
                    sketch.adding = choice == Choice::Add;
                    if let Err(error) = sketch.side_click((ends, &lines), pointer) {
                        self.notice = Some(format!("Not drawn: {error}"));
                    }
                }
            }
            sheet::Message::Boxed(caught, choice) => {
                view.selected = None;
                self.notice = None;
                self.choose(caught, choice);
            }
            sheet::Message::PickedMark(mark, choice) => {
                view.selected = None;
                let _ = self.pick(Some(mark), choice);
            }
            sheet::Message::MovedMark(mark, x, y) => {
                self.notice = None;
                if !self.view.selected.contains(&mark) {
                    self.choose(vec![mark], Choice::Replace);
                }
                let side = paramaxis_core::Side::Sheet(id);
                // Whatever else is selected is not on this sheet.
                let ids = self.view.selected.iter().copied();
                let ids = ids.filter(|id| self.doc.drafted_side(*id) == Some(side));
                let ids: BTreeSet<_> = ids.collect();
                self.change("Move", |t| t.move_drawn(side, &ids, x, y));
            }
            sheet::Message::NoteTo(note, to) => self.reshape(note, to),
            sheet::Message::Picked(i) => {
                view.selected = i;
                self.notice = None;
                if self.tool.is_none() {
                    self.select(None);
                }
            }
            sheet::Message::Moved(i, x, y) => {
                if let Ok(mut sheet) = self.doc.sheet(id).cloned()
                    && let Some(viewport) = sheet.viewports.get_mut(i)
                {
                    viewport.at.x += x;
                    viewport.at.y += y;
                    self.change("Move View", |t| t.set_sheet(id, sheet));
                }
            }
        }
    }

    /// What is being drawn on a sheet, if the tool in use draws on them.
    fn drafting_on(&self, sheet: ElementId) -> Option<sheet::Drafting> {
        let side = Some(paramaxis_core::Side::Sheet(sheet));
        match self.tool.as_ref().filter(|_| !self.choosing)? {
            Tool::Draft(tool, _) => {
                let preview = tool.preview().filter(|_| tool.shows_on(side));
                let preview = preview.map(|d| plan::Mark::Drawn(Category::DetailLines, d.clone()));
                Some(sheet::Drafting {
                    preview,
                    from: tool.from().filter(|_| tool.side() == side),
                    is_exact: false,
                })
            }
            Tool::Note(tool) => {
                let note = (tool.side() == side).then(|| crate::notes::preview(&self.doc, tool));
                Some(sheet::Drafting {
                    preview: note.flatten().map(plan::Mark::Note),
                    ..Default::default()
                })
            }
            Tool::Paste(_) => Some(sheet::Drafting::default()),
            Tool::Modify(tool) if tool.op.suits_sides() => Some(sheet::Drafting {
                preview: None,
                from: tool.from().filter(|_| tool.side() == side),
                is_exact: tool.op == Op::MirrorPick,
            }),
            _ => None,
        }
    }

    /// The sheet that the Properties palette describes, if one is in front.
    pub fn sheet_in_hand(&self) -> Option<ElementId> {
        let visible = |id: &ElementId| self.dock.is_visible(Panel::Sheet(*id));
        self.active_sheet.filter(visible)
    }

    fn edit_sheet(&mut self, edit: sheet::Edit) -> Task<Message> {
        use sheet::Edit as M;
        if let M::Typed(field, typed) = edit {
            self.sheet_texts.insert(field, typed);
            return Task::none();
        }
        if let M::Own(message) = edit {
            self.edit_properties(*message);
            return Task::none();
        }
        self.apply_drafts();
        let Some(id) = self.sheet_in_hand() else {
            return Task::none();
        };
        let Ok(mut sheet) = self.doc.sheet(id).cloned() else {
            return Task::none();
        };
        let selected = self.sheets.get(&id).and_then(|s| s.selected);
        match edit {
            M::Typed(..) | M::Submitted | M::Left | M::Own(_) => {}
            M::TitleBlock => {
                let dialog = rfd::AsyncFileDialog::new().add_filter("CAD drawing", &["dwg", "dxf"]);
                let read = async move {
                    let Some(file) = dialog.pick_file().await else {
                        return Ok(None);
                    };
                    let name = file.path().file_stem().unwrap_or_default();
                    let name = name.to_string_lossy().into_owned();
                    let bytes = std::fs::read(file.path()).map_err(|e| e.to_string())?;
                    let folder = file.path().parent().unwrap_or(std::path::Path::new(""));
                    let find = |from: paramaxis_exchange::PictureFrom| {
                        crate::pictures::found(folder, from)
                    };
                    paramaxis_exchange::read_cad_with(bytes, &name, &find).map(Some)
                };
                return Task::perform(read, move |read| Message::TitleBlock(id, read));
            }
            M::Block(block) => {
                let sheet = sheet.framed(&self.doc, block);
                self.change("Title Block", |t| t.set_sheet(id, sheet));
            }
            M::BlockEverywhere => {
                self.change("Title Blocks", |t| {
                    for id in t.sheets() {
                        let mut other = t.sheet(id)?.clone();
                        other.title_block.clone_from(&sheet.title_block);
                        // Those have to be large enough for it.
                        if sheet.title_block.is_some() {
                            (other.size, other.shape) = (sheet.size, sheet.shape);
                        } else if other.shape == paramaxis_core::SheetShape::AsBlock {
                            other.shape = paramaxis_core::SheetShape::Wide;
                        }
                        t.set_sheet(id, other)?;
                    }
                    Ok(())
                });
            }
            M::Guide(guide) => {
                sheet.guide = guide;
                self.change("Guide Grid", |t| t.set_sheet(id, sheet));
            }
            M::NewGuide => {
                let guide = sheet::new_guide(&self.doc, &sheet);
                sheet.guide = Some(guide.name.clone());
                self.change("New Guide Grid", |t| {
                    t.create_guide(guide)?;
                    t.set_sheet(id, sheet)
                });
            }
            M::RemoveGuide => {
                let name = sheet.guide.unwrap_or_default();
                self.change("Delete Guide Grid", |t| t.set_guide(&name, None));
            }
            M::Revised(revision, on) => {
                match on {
                    true => sheet.revised.insert(revision),
                    false => sheet.revised.remove(&revision),
                };
                self.change("Revisions on Sheet", |t| t.set_sheet(id, sheet));
            }
            M::RemoveBlock => {
                let name = sheet.title_block.unwrap_or_default();
                self.change("Remove Title Block", |t| t.remove_title_block(&name));
            }
            M::Size(size, shape) => {
                (sheet.size, sheet.shape) = (size, shape);
                self.change("Paper Size", |t| t.set_sheet(id, sheet));
            }
            M::Place(choice) => {
                let (w, h) = self.doc.sheet_size(&sheet);
                sheet.viewports.push(paramaxis_core::Viewport {
                    view: choice.view,
                    // Clear of the title block, at the bottom right.
                    at: paramaxis_core::Point2::new(w / 2.0, h / 2.0 + 20.0),
                    scale: self.doc.scale_of(choice.view),
                    part: None,
                });
                let last = sheet.viewports.len() - 1;
                self.change("Place View", |t| t.set_sheet(id, sheet));
                if let Some(view) = self.sheets.get_mut(&id) {
                    view.selected = Some(last);
                }
            }
            M::Scale(scale) => {
                if let Some(viewport) = selected.and_then(|i| sheet.viewports.get_mut(i)) {
                    viewport.scale = scale;
                    self.change("View Scale", |t| t.set_sheet(id, sheet));
                }
            }
            M::Split(of) => {
                let (doc, model) = (&self.doc, &self.model);
                let first = selected
                    .and_then(|i| sheet::split(doc, model, &self.scene, &mut sheet, (i, of)));
                if first.is_some() {
                    self.change("Split Schedule", |t| t.set_sheet(id, sheet));
                    if let Some(view) = self.sheets.get_mut(&id) {
                        view.selected = first;
                    }
                }
            }
            M::Part(nth) => {
                let chosen = selected.and_then(|i| sheet.viewports.get_mut(i));
                if let Some(part) = chosen.and_then(|v| v.part.as_mut()) {
                    part.nth = nth;
                    self.change("Part of Schedule", |t| t.set_sheet(id, sheet));
                }
            }
            M::Remove => {
                if let Some(i) = selected.filter(|i| *i < sheet.viewports.len()) {
                    sheet.viewports.remove(i);
                    self.change("Remove View", |t| t.set_sheet(id, sheet));
                }
            }
            M::DeleteSheet => self.change("Delete Sheet", |t| t.delete(id)),
            M::Export(all) => {
                let ids = if all { self.doc.sheets() } else { vec![id] };
                let name = if all {
                    self.files.name().to_string()
                } else {
                    format!("{} {}", sheet.number, sheet.name)
                };
                let bytes = sheet::pdf(&self.doc, &self.model, &self.scene, &ids);
                return sheet::save(name, "PDF", "pdf", bytes).map(Message::Exported);
            }
            M::Cad(format) => {
                let name = format!("{} {}", sheet.number, sheet.name);
                let drawing = sheet::drawing(&self.doc, &self.model, &self.scene, id);
                let setup = self.doc.cad_setup();
                return exchange::save_cad(name, &drawing, 1.0, format, &setup)
                    .map(Message::Exported);
            }
            M::Print => return self.open_print(),
        }
        Task::none()
    }

    /// Adds an area plan, with a boundary round the outside of the building.
    fn add_area_plan(&mut self, plan: &browser::AreaPlan) {
        if self.blocked_by_sketch() {
            return;
        }
        self.run(Command::Select);
        let outline = self.model.footprint(&self.doc, plan.level);
        let mut made = None;
        self.change("Area Plan", |t| {
            made = Some(t.create_area_plan(plan.level, plan.scheme, &outline)?);
            Ok(())
        });
        if let Some(view) = made {
            self.dock.open(Panel::Plan(view));
            self.active = Some(view);
            self.tab = Tab::Architecture;
            self.select(None);
            self.sync_views();
        }
    }

    /// The plan that the Properties palette describes while nothing is selected.
    pub fn front_plan(&self) -> Option<ElementId> {
        self.active_plan()
    }

    pub fn active_plan(&self) -> Option<ElementId> {
        let visible = |id: &ElementId| self.dock.is_visible(Panel::Plan(*id));
        let active = self.active.filter(visible);
        active.or_else(|| self.plans.keys().copied().find(visible))
    }

    /// Adds a schedule, under another name if its own is taken, and shows it
    /// with its settings.
    fn add_schedule(&mut self, mut schedule: paramaxis_core::Schedule) {
        if self.blocked_by_sketch() {
            return;
        }
        self.run(Command::Select);
        let ids = self.doc.schedules().into_iter();
        let taken: Vec<_> = ids.filter_map(|id| self.doc.name(id).ok()).collect();
        let name = schedule.name.clone();
        let mut names = std::iter::once(name.clone()).chain((2..).map(|n| format!("{name} {n}")));
        let free = names.find(|n| !taken.contains(&n.as_str()));
        schedule.name = free.expect("there is always another number");
        let mut made = None;
        self.change("New Schedule", |t| {
            made = Some(t.create_schedule(schedule)?);
            Ok(())
        });
        if let Some(id) = made {
            self.dock.open(Panel::Schedule(id));
            self.sync_views();
            self.show_schedule_options(id);
        }
    }

    fn show_schedule_options(&mut self, id: ElementId) {
        self.select(None);
        self.editing_schedule = Some(id);
        self.dock.open(Panel::Properties);
        self.sync_views();
    }

    fn edit_schedule(&mut self, message: schedule_options::Message) {
        use schedule_options::Message as M;
        let Some(id) = self.editing_schedule else {
            return;
        };
        if let M::Typed(slot, typed) = message {
            self.schedule_texts.insert(slot, typed);
            return;
        }
        if let M::Own(message) = message {
            self.edit_properties(*message);
            return;
        }
        self.apply_drafts();
        match message {
            M::Typed(..) | M::Submitted | M::Left | M::Own(_) => {}
            M::Change(change) => {
                if let Ok(mut schedule) = self.doc.schedule(id).cloned() {
                    schedule_options::apply(&mut schedule, change);
                    schedule_options::settle(&self.doc, &mut schedule);
                    self.change("Edit Schedule", |t| t.set_schedule(id, schedule));
                }
            }
            M::Duplicate => {
                if let Ok(schedule) = self.doc.schedule(id).cloned() {
                    self.add_schedule(schedule);
                }
            }
            M::Delete => self.change("Delete Schedule", |t| t.delete(id)),
            M::Done => self.editing_schedule = None,
        }
    }

    fn update_elevation(&mut self, source: Source, message: elevation::Message) -> Task<Message> {
        use elevation::Message as M;
        if !matches!(message, M::Drawing(..) | M::Sketching(_) | M::Pointer(..)) {
            self.last_view = Some(Panel::Elevation(source));
        }
        match message {
            M::NoteTo(note, to) => self.reshape(note, to),
            M::ViewChanged(view) => {
                if let Some(elevation) = self.elevations.get_mut(&source) {
                    elevation.set_view(Some(view));
                }
            }
            M::Picked(picked, choice) => {
                self.choose_side_callout(source, None);
                return self.pick(picked, choice);
            }
            M::Callout(callout) => {
                self.notice = None;
                self.choose(vec![], Choice::Replace);
                self.choose_side_callout(source, Some(callout));
            }
            M::CalloutMenu(callout, at) => {
                self.choose(vec![], Choice::Replace);
                self.choose_side_callout(source, Some(callout));
                self.open_menu(Panel::Elevation(source), None, at);
            }
            M::CalloutTo(callout, part, view) => {
                if let Some(elevation) = self.elevations.get_mut(&source) {
                    // Otherwise it would refit, and move under the pointer.
                    elevation.set_view(Some(view));
                    let mut callouts = elevation.callouts.iter_mut();
                    if let Some(callout) = callouts.find(|c| c.id == callout) {
                        callout.stretch(part);
                    }
                }
            }
            M::CalloutMoved => self.keep_side_callout(source),
            M::Opened(mark) => {
                if let Some(panel) = self.view_of_mark(mark) {
                    self.open_view(panel);
                }
            }
            M::Boxed(caught, choice) => {
                self.notice = None;
                self.choose_side_callout(source, None);
                self.choose(caught, choice);
            }
            M::Menu(under, at) => self.open_menu(Panel::Elevation(source), under, at),
            M::CropTo((frame, shape), view) => {
                if let Some(elevation) = self.elevations.get_mut(&source) {
                    elevation.frame = Some(frame);
                    elevation.shape = shape;
                    elevation.set_view(Some(view));
                }
            }
            M::Cropped => self.keep_crop_side(source),
            M::LevelDragged(level, to) => {
                self.notice = None;
                self.change("Move Level", |t| t.move_level(level, to));
            }
            M::LevelBubble(level, side, on) => {
                self.notice = None;
                self.change("Level Name", |t| t.set_level_bubble(level, side, on));
            }
            M::LevelElbow(level, side, above) => {
                self.notice = None;
                self.change("Move Level Name", |t| t.set_level_elbow(level, side, above));
            }
            M::Moved(held, by) => {
                self.notice = None;
                if !self.view.selected.contains(&held) {
                    self.choose(vec![held], Choice::Replace);
                }
                self.apply_drafts();
                let Some(elevation) = self.elevations.get(&source) else {
                    return Task::none();
                };
                let (plane, side) = (*elevation.plane(), elevation.side());
                let ids = self.view.selected.clone();
                self.change("Move", |t| move_from_side(t, (&plane, side), &ids, by));
            }
            M::Drawing(at, reach) => {
                let Some(elevation) = self.elevations.get(&source) else {
                    return Task::none();
                };
                if let Some(Tool::Linework(tool)) = &mut self.tool {
                    let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                    let found = elevation.edge_at(scene, at, reach, tool.line);
                    let view = EdgeView::Upright(elevation.side());
                    tool.edge = found.map(|found| (view, found));
                    return Task::none();
                }
                if let Some(Tool::Curtain(tool)) = &mut self.tool {
                    let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                    let on = elevation.wall_at(scene, &self.model, at).map(|(id, _)| id);
                    tool.side_pointer(&self.doc, elevation.plane(), on, at, reach);
                    return Task::none();
                }
                if let Some(Tool::Structure(tool)) = &mut self.tool {
                    let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                    let on = elevation.wall_at(scene, &self.model, at);
                    tool.side_pointer(&mut self.doc, on, at.y, reach);
                    return Task::none();
                }
                let (model, scene) = match self.partial.get(&source) {
                    Some((model, scene)) => (model, scene),
                    None => (&self.model, &self.scene),
                };
                match (&mut self.tool, elevation.side()) {
                    (Some(Tool::Dimension(tool)), Some(side)) => {
                        let ids = elevation.measured_at(scene, at, reach);
                        tool.side_pointer((&self.doc, model), (side, &ids), (at, reach));
                    }
                    (Some(Tool::Tag(tool)), _) => {
                        tool.target = None;
                        let of = (&self.doc, model);
                        tool.on_side = elevation.tagged_at(of, scene, at, tool.rooms);
                    }
                    (Some(Tool::Draft(tool, _)), Some(side)) => {
                        let of = (&self.doc, model);
                        let at = elevation.aim(of, scene, tool, (at, reach));
                        tool.side_pointer(&self.doc, side, at);
                        if tool.pen.picking {
                            tool.offer(&elevation.pickable(scene, at, reach), at, reach);
                        }
                    }
                    (Some(Tool::Note(tool)), side) => tool.pointer(side, at),
                    (Some(Tool::Paste(tool)), Some(side)) => tool.side_pointer(side, at),
                    (Some(Tool::Modify(tool)), Some(side)) => {
                        let on = OnSide {
                            side,
                            paper: elevation.scale.into(),
                            at,
                            reach,
                        };
                        if tool.op == Op::MirrorPick {
                            tool.axes = elevation.lines_near(scene, at, reach);
                        }
                        tool.side_pointer(&mut self.doc, model, &self.view.selected, on);
                    }
                    (Some(Tool::ModelLine(tool)), _) => {
                        tool.side_pointer(&self.doc, elevation.plane(), at);
                        if tool.pen.picking {
                            let found = elevation.pickable(scene, at, reach);
                            tool.offer(&self.doc, elevation.plane(), &found, (at, reach));
                        }
                    }
                    (Some(Tool::Text(tool)), _) => {
                        tool.side_pointer(&self.doc, elevation.plane(), at);
                    }
                    (Some(Tool::Line(tool)), _) if tool.kind == LineKind::Plane => {
                        let lines = match tool.is_picking() {
                            true => elevation.pickable(scene, at, reach),
                            false => vec![],
                        };
                        let view = (*elevation.plane(), elevation.through(&self.model));
                        tool.side_pointer(view, (at, reach), &lines);
                    }
                    _ => {}
                }
            }
            M::Sketching(pointer) => {
                if let (Some(Tool::Sketch(sketch)), Some(elevation)) =
                    (&mut self.tool, self.elevations.get(&source))
                {
                    let (corners, mut lines) = elevation.guides();
                    if sketch.mode() == paramaxis_tools::SketchMode::PickLines {
                        let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                        let found = elevation.pickable(scene, pointer.at, pointer.reach);
                        lines = found.into_iter().map(|(_, line)| line).collect();
                    }
                    sketch.side_pointer((corners, &lines), pointer);
                }
            }
            M::Sketched(pointer, choice) => {
                self.notice = None;
                if let (Some(Tool::Sketch(sketch)), Some(elevation)) =
                    (&mut self.tool, self.elevations.get(&source))
                {
                    let (corners, mut lines) = elevation.guides();
                    if sketch.mode() == paramaxis_tools::SketchMode::PickLines {
                        let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                        let found = elevation.pickable(scene, pointer.at, pointer.reach);
                        lines = found.into_iter().map(|(_, line)| line).collect();
                    }
                    sketch.adding = choice == Choice::Add;
                    if let Err(error) = sketch.side_click((corners, &lines), pointer) {
                        self.notice = Some(format!("Not drawn: {error}"));
                    }
                }
            }
            M::Drew(at, reach) => {
                self.notice = None;
                let Some(elevation) = self.elevations.get(&source) else {
                    return Task::none();
                };
                if let Some(Tool::Linework(tool)) = &self.tool
                    && let Some(side) = elevation.side()
                {
                    let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                    let found = elevation.edge_at(scene, at, reach, tool.line);
                    return self.restyle_edge(EdgeView::Upright(Some(side)), found);
                }
                if let Some(Tool::Curtain(tool)) = &mut self.tool {
                    let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                    let on = elevation.wall_at(scene, &self.model, at).map(|(id, _)| id);
                    tool.side_pointer(&self.doc, elevation.plane(), on, at, reach);
                    if !tool.is_on_wall() {
                        self.notice = Some(CurtainTool::refusal(&self.doc, on).into());
                        return Task::none();
                    }
                    match tool.side_click(&mut self.doc) {
                        Ok(made) => self.marked(Ok(made)),
                        Err(error) => self.notice = Some(format!("Not changed: {error}")),
                    }
                    return Task::none();
                }
                if let Some(Tool::Structure(tool)) = &mut self.tool {
                    let scene = self.partial.get(&source).map_or(&self.scene, |(_, s)| s);
                    let on = elevation.wall_at(scene, &self.model, at);
                    let made = tool.side_click(&mut self.doc, on, at.y, reach);
                    if on.is_none() {
                        self.notice = Some("Click a wall.".into());
                    }
                    self.marked(made);
                    return Task::none();
                }
                if let (Some(Tool::Paste(tool)), Some(side)) = (&mut self.tool, elevation.side()) {
                    tool.side_pointer(side, at);
                    let made = tool.place(&mut self.doc);
                    self.pasted(made);
                    return Task::none();
                }
                let (model, scene) = match self.partial.get(&source) {
                    Some((model, scene)) => (model, scene),
                    None => (&self.model, &self.scene),
                };
                if let Some(Tool::Line(tool)) = &mut self.tool {
                    let lines = match tool.is_picking() {
                        true => elevation.pickable(scene, at, reach),
                        false => vec![],
                    };
                    let view = (*elevation.plane(), elevation.through(&self.model));
                    tool.side_pointer(view, (at, reach), &lines);
                    let made = tool.side_click(&mut self.doc);
                    self.marked(made);
                    return Task::none();
                }
                if let (Some(Tool::Modify(tool)), Some(side)) = (&mut self.tool, elevation.side()) {
                    let on = OnSide {
                        side,
                        paper: elevation.scale.into(),
                        at,
                        reach,
                    };
                    if tool.op == Op::MirrorPick {
                        tool.axes = elevation.lines_near(scene, at, reach);
                    }
                    let done = tool.side_click(&mut self.doc, model, &self.view.selected, on);
                    self.modified(done);
                    return Task::none();
                }
                if elevation.is_blank()
                    && let Some(Tool::ModelLine(_) | Tool::Text(_)) = &self.tool
                {
                    let why = "That is built, and a drafting view is only to draw on. Use \
                               Detail line or Text under Annotate.";
                    self.notice = Some(why.into());
                    return Task::none();
                }
                let made = match (&mut self.tool, elevation.side()) {
                    (Some(Tool::Dimension(tool)), Some(side)) => {
                        let ids = elevation.measured_at(scene, at, reach);
                        tool.side_click(&mut self.doc, model, (side, &ids), (at, reach))
                    }
                    (Some(Tool::Tag(tool)), Some(_)) => {
                        let rooms = tool.rooms;
                        match elevation.tagged_at((&self.doc, model), scene, at, rooms) {
                            Some((side, target, _)) if tool.to.is_some() => tool.add_to(
                                &mut self.doc,
                                paramaxis_core::PasteOn::Side(side),
                                target,
                            ),
                            Some((side, target, at)) => {
                                let (leader, turn) = (tool.leader, tool.turn);
                                let tag = paramaxis_core::Draft::Tag {
                                    target,
                                    at,
                                    leader,
                                    turn,
                                    line: Default::default(),
                                    also: vec![],
                                };
                                let made =
                                    self.doc.transact("Tag", |t| t.create_draft_on(side, tag));
                                made.map(Some)
                            }
                            None if rooms => {
                                self.notice = Some(match elevation.is_cut() {
                                    true => "There is no room there.".into(),
                                    false => "Rooms are tagged on sections.".into(),
                                });
                                Ok(None)
                            }
                            None => Ok(None),
                        }
                    }
                    (Some(Tool::ModelLine(tool)), _) => {
                        if tool.pen.picking {
                            let found = elevation.pickable(scene, at, reach);
                            tool.offer(&self.doc, elevation.plane(), &found, (at, reach));
                        }
                        tool.side_click(&mut self.doc, elevation.plane(), at, reach)
                    }
                    (Some(Tool::Text(tool)), _) => {
                        tool.side_click(&mut self.doc, elevation.plane(), at)
                    }
                    (_, None) => {
                        let why =
                            "Only model lines and text can go here, as this view is not kept.";
                        self.notice = Some(why.into());
                        Ok(None)
                    }
                    (Some(Tool::Draft(tool, _)), Some(side)) => {
                        if tool.wants_target() {
                            let found = elevation.taggable((&self.doc, model), scene, at);
                            let plane = elevation.plane();
                            let seen = Some((at.y, plane.forward()));
                            // Only a section cuts anything where it is.
                            let is_cut = elevation.is_cut();
                            let beyond = if is_cut { 0.0 } else { -1.0e9 };
                            let about = found.map(|f| (f.1, plane.point(at.x, beyond), seen));
                            let about = crate::keynotes::about(&self.doc, model, tool.from, about);
                            if !tool.aim(&self.doc, about) {
                                let why = crate::keynotes::nothing_there(tool.from);
                                self.notice = Some(why.into());
                                return Task::none();
                            }
                        }
                        let of = (&self.doc, model);
                        let at = elevation.aim(of, scene, tool, (at, reach));
                        if tool.pen.picking {
                            tool.offer(&elevation.pickable(scene, at, reach), at, reach);
                        }
                        tool.side_click(&mut self.doc, side, at, reach)
                    }
                    (Some(Tool::Note(tool)), Some(side)) => {
                        tool.side_click(&mut self.doc, side, at)
                    }
                    _ => Ok(None),
                };
                self.marked(made);
            }
            M::Pointer(z, reach) => {
                if let Some(Tool::Level(tool)) = &mut self.tool {
                    tool.pointer(z, reach);
                }
            }
            M::Clicked(z, reach) => {
                self.notice = None;
                if let Some(Tool::Level(tool)) = &mut self.tool {
                    let made = tool.click(&mut self.doc, z, reach).map(Some);
                    self.marked(made);
                }
            }
        }
        Task::none()
    }

    /// Adds a blank view or a legend and opens it, with its name ready to type.
    fn add_drafting_view(&mut self, legend: bool) {
        let mut made = None;
        self.notice = None;
        let name = if legend { "Legend" } else { "Drafting View" };
        self.change(name, |t| {
            made = Some(match legend {
                true => t.create_legend(None, LEGENDS)?,
                false => t.create_drafting_view(None, DETAILS)?,
            });
            Ok(())
        });
        if let Some(id) = made {
            self.name_new_view(id);
        }
    }

    /// Opens a view that was just added, with its name ready to type.
    fn name_new_view(&mut self, id: ElementId) {
        self.run(Command::Select);
        self.open_view(match self.doc.schedule(id) {
            Ok(_) => Panel::Schedule(id),
            Err(_) => Panel::Elevation(Source::Section(id)),
        });
        let groups = ["Elevations", "Sections", "Drafting Views", "Legends"];
        for group in groups.into_iter().chain(["Views", "Schedules"]) {
            self.browser.folded.remove(group);
        }
        let name = self.doc.name(id).unwrap_or_default().into();
        self.browser.renaming = Some((id, name));
    }

    /// Follows up adding a grid, section or level.
    fn marked(&mut self, made: Result<Option<ElementId>>) {
        match made {
            Ok(None) => {
                let done = |t: &DraftTool| t.is_cropped;
                if matches!(&self.tool, Some(Tool::Draft(t, _)) if done(t)) {
                    self.model_changed();
                    self.run(Command::Select);
                }
            }
            Ok(Some(view)) if self.doc.view_kind(view).is_ok() => {
                // A plan was cropped, or a callout made of part of it.
                self.model_changed();
                self.run(Command::Select);
                self.active = Some(view);
                self.dock.open(Panel::Plan(view));
                self.sync_views();
                if let Some(plan) = self.plans.get_mut(&view) {
                    plan.set_view(None);
                }
            }
            Ok(Some(id)) if self.doc.is_side_callout(id) => {
                self.model_changed();
                self.run(Command::Select);
                self.open_view(Panel::Elevation(Source::Section(id)));
            }
            Ok(Some(id)) if self.doc.is_named_view(id) => {
                // A camera, which shows what it sees.
                self.model_changed();
                self.run(Command::Select);
                self.show_3d(Some(id));
                self.sync_views();
            }
            Ok(Some(id)) => {
                self.model_changed();
                if matches!(&self.tool, Some(Tool::Stair(t)) if t.is_redrawing()) {
                    self.run(Command::Select);
                    self.select(Some(id));
                }
                let name = self.doc.name(id).unwrap_or_default().to_string();
                self.notice = match self.doc.category(id) {
                    Ok(Category::Levels) => Some(format!(
                        "Added {name}. Its floor plan is in the Project Browser."
                    )),
                    Ok(Category::Sections) => {
                        Some(format!("Added {name}. Open it from the Project Browser."))
                    }
                    Ok(Category::Stairs | Category::Ramps) => self.doc.stair_warning(id),
                    _ => None,
                };
                self.ask_for_key(id);
            }
            Err(error) => self.notice = Some(format!("Not added: {error}")),
        }
    }

    /// Moves what was selected so that a distance is as it was typed.
    fn finish_retype(&mut self) {
        let Some(retype) = self.retype.take() else {
            return;
        };
        let gauge = match retype.what {
            plan::Typing::Distance(gauge) => gauge,
            plan::Typing::Count => return self.set_array_count(&retype.typed),
        };
        let length = match properties::parse(paramaxis_core::DataType::Length, &retype.typed) {
            Some(Value::Length(length)) if length.is_finite() && length >= 0.0 => length,
            _ => {
                let typed = retype.typed.trim();
                self.notice = Some(format!("“{typed}” is not a distance."));
                return;
            }
        };
        // What was shown is rounded, and is not a change by itself.
        if (length - gauge.length()).abs() < 0.051 {
            return;
        }
        let (dx, dy) = gauge.shift(length);
        let moved = BTreeSet::from([gauge.element]);
        self.change("Move", |t| t.move_joined(&moved, dx, dy));
    }

    fn update_plan(&mut self, id: ElementId, message: plan::Message) -> Task<Message> {
        use plan::Message as P;
        // A click or the like anywhere else gives up what was being typed.
        if !matches!(
            message,
            P::Hovered(_) | P::Pointer(_) | P::Retyped(_) | P::RetypeDone
        ) {
            self.retype = None;
        }
        let Some(plan) = self.plans.get_mut(&id) else {
            return Task::none();
        };
        let level = plan.level();
        let scheme = plan.kind.scheme();
        self.active = Some(id);
        if !matches!(message, plan::Message::Hovered(_)) {
            self.active_sheet = None;
            if !matches!(message, plan::Message::Pointer(_)) {
                self.last_view = Some(Panel::Plan(id));
            }
        }
        // What is drawn in a plan is built in the phase that it shows.
        self.doc.set_working_phase(self.doc.phase_of(id));
        if let Some(tool) = &mut self.tool {
            tool.set_scheme(scheme);
        }
        match message {
            plan::Message::ViewChanged(view) => plan.set_view(Some(view)),
            plan::Message::Hovered(under) => plan.hover(under),
            plan::Message::Pointer(pointer) => {
                self.pointer = Some((id, pointer));
                self.refresh_tool();
            }
            plan::Message::Boxed {
                from,
                to,
                crossing,
                choice,
            } => {
                let mut caught =
                    elements_in(&plan.walls, &plan.slabs, &plan.lines, from, to, crossing);
                caught.extend(plan.marks_in(&self.doc, from, to));
                if let Some(under) = plan.under.as_ref().filter(|_| plan.selecting.underlay) {
                    caught.extend(under.within(from, to, crossing));
                }
                caught.retain(|id| !plan.skip.contains(id));
                plan.chosen = None;
                self.notice = None;
                self.choose(caught, choice);
            }
            plan::Message::Grabbed(held, pointer, view) => {
                self.notice = None;
                plan.set_view(Some(view));
                if !self.view.selected.contains(&held) {
                    self.choose(vec![held], Choice::Replace);
                }
                self.apply_drafts();
                // A move as by the tool for it, from where it was taken hold of.
                let mut tool = ModifyTool::new(Op::Move);
                tool.settings.copy = false;
                self.tool = Some(Tool::Modify(tool));
                self.grabbed = true;
                self.click_grabbed(id, pointer);
            }
            plan::Message::Dropped(pointer) => {
                // It may have been given up on the way.
                if std::mem::take(&mut self.grabbed) {
                    self.click_grabbed(id, pointer);
                    self.tool = None;
                }
            }
            plan::Message::CropTo((crop, shape), view) => {
                // Otherwise it would refit, and move under the pointer.
                plan.crop = Some(crop);
                plan.shape = shape;
                plan.set_view(Some(view));
            }
            plan::Message::Cropped => self.keep_crop_plan(id),
            plan::Message::Lock(dimension, between, on) => {
                self.notice = None;
                let name = if on {
                    "Lock Dimension"
                } else {
                    "Unlock Dimension"
                };
                self.change(name, |t| t.lock_dimension(dimension, between, on));
            }
            plan::Message::NoteTo(note, to) => self.reshape(note, to),
            plan::Message::Stretched(line, end, to) => {
                self.notice = None;
                // Otherwise it would refit, and move under the pointer.
                if let Some(plan) = self.plans.get_mut(&id) {
                    let view = plan.transform(plan.seen.get());
                    plan.set_view(Some(view));
                }
                self.change("Stretch", |t| t.stretch(line, end, to));
            }
            plan::Message::Cornered(grid, corner, to) => {
                self.notice = None;
                // As above, it would move under the pointer.
                if let Some(plan) = self.plans.get_mut(&id) {
                    let view = plan.transform(plan.seen.get());
                    plan.set_view(Some(view));
                }
                self.change("Move Corner", |t| t.move_corner(grid, corner, to));
            }
            plan::Message::Jogged(section, grip, to, step) => {
                self.notice = None;
                if let Some(plan) = self.plans.get_mut(&id) {
                    let view = plan.transform(plan.seen.get());
                    plan.set_view(Some(view));
                }
                self.change("Move Section Part", |t| {
                    t.drag_section(section, grip, to, step)
                });
            }
            plan::Message::Elbow(grid, end, aside) => {
                self.notice = None;
                if let Some(plan) = self.plans.get_mut(&id) {
                    let view = plan.transform(plan.seen.get());
                    plan.set_view(Some(view));
                }
                self.change("Move Grid Name", |t| t.set_grid_elbow(grid, end, aside));
            }
            plan::Message::Bubble(grid, end, on) => {
                self.notice = None;
                self.change("Grid Bubble", |t| t.set_grid_bubble(grid, end, on));
            }
            plan::Message::Equal(dimension, on) => {
                self.notice = None;
                self.change("Equal Spacing", |t| t.space_equally(dimension, on));
            }
            plan::Message::Gauge(gauge, _) if gauge.locked => {
                let how = "This distance is locked or driven. Select its dimension and click the padlock to unlock it.";
                self.notice = Some(how.into());
            }
            plan::Message::Gauge(gauge, at) => {
                self.notice = None;
                self.retype = Some(plan::Retype::new(id, *gauge, at));
                return iced::widget::operation::focus("distance")
                    .chain(iced::widget::operation::select_all("distance"));
            }
            plan::Message::Count(count, at) => {
                self.notice = None;
                self.retype = Some(plan::Retype::count(id, count, at));
                return iced::widget::operation::focus("distance")
                    .chain(iced::widget::operation::select_all("distance"));
            }
            plan::Message::Unpin(id) => {
                self.notice = None;
                self.change("Unpin", |t| t.set_pinned(&[id].into(), false));
            }
            plan::Message::KeepGauge(gauge) => {
                if let Some(references) = gauge.references {
                    let at = gauge.shape.points[0];
                    self.change("Dimension", |t| {
                        t.create_dimension(id, references.to_vec(), at)
                    });
                }
            }
            plan::Message::Retyped(typed) => {
                if let Some(retype) = &mut self.retype {
                    retype.typed = typed;
                }
            }
            plan::Message::RetypeDone => self.finish_retype(),
            plan::Message::Callout(callout) => {
                self.notice = None;
                self.choose(vec![], Choice::Replace);
                self.choose_callout(id, callout);
            }
            plan::Message::CalloutMenu(callout, at) => {
                self.choose(vec![], Choice::Replace);
                self.choose_callout(id, Some(callout));
                self.open_menu(Panel::Plan(id), None, at);
            }
            plan::Message::CalloutTo(callout, part, view) => {
                // Otherwise it would refit, and move under the pointer.
                plan.set_view(Some(view));
                let mut callouts = plan.callouts.iter_mut();
                if let Some(callout) = callouts.find(|c| c.id == callout) {
                    callout.stretch(part);
                }
            }
            plan::Message::CalloutMoved => self.keep_callout(id),
            plan::Message::Walk(walk, hold, to) => self.drag_walk(walk, hold, to),
            plan::Message::WalkSplit(walk, frame) => self.split_walk(walk, frame),
            plan::Message::Opened(mark) => {
                if let Some(panel) = self.view_of_mark(mark) {
                    self.open_view(panel);
                }
            }
            plan::Message::Menu(under, at) => {
                plan.chosen = None;
                self.open_menu(Panel::Plan(id), under, at);
            }
            plan::Message::Clicked(pointer, view, choice) => {
                self.notice = None;
                self.keys.clear();
                let Some(tool) = self.tool.as_mut().filter(|_| !self.choosing) else {
                    plan.chosen = None;
                    let picked = plan.pick(pointer);
                    let task = self.pick(picked, choice);
                    if picked.is_some_and(|id| self.doc.category(id) == Ok(Category::Dimensions)) {
                        let how = "To change a distance, select what should move and click the number. The padlock holds it.";
                        self.notice = Some(how.into());
                    }
                    return task;
                };
                // Otherwise the plan would refit, and move under the pointer, as walls appear.
                plan.set_view(Some(view));
                self.pointer = Some((id, pointer));
                if let Tool::Through(pick) = tool {
                    let pick = *pick;
                    match plan.slab_at(pointer.at, pick.main) {
                        Some(roof) if pick.dormer => self.dormer_picked(pick, roof),
                        None if pick.main.is_some() => {
                            self.notice = Some("There is no small roof there.".into());
                        }
                        Some(host) => self.open_through(host),
                        None => {
                            self.notice = Some("There is no floor, ceiling or roof there.".into())
                        }
                    }
                    return Task::none();
                }
                if let Tool::Sketch(sketch) = tool {
                    sketch.adding = choice == Choice::Add;
                }
                if let Tool::Linework(tool) = tool {
                    let found = plan.edge_at(pointer, tool.line);
                    return self.restyle_edge(EdgeView::Plan(id), found);
                }
                if let Tool::Room(tool) = tool {
                    let model = model_in(&self.doc, &self.model, &self.moments, id);
                    let mut regions = model.free_regions(&self.doc, level, scheme).into_iter();
                    if !regions.any(|r| r.contains(pointer.at)) {
                        self.notice = Some(
                            "There is no free enclosed space there. Look for gaps in the walls."
                                .into(),
                        );
                        return Task::none();
                    }
                    tool.region = None;
                }
                if let Tool::Draft(tool, _) = tool
                    && tool.wants_target()
                {
                    let target = plan.taggable(&self.doc, pointer).map(|(id, _)| id);
                    let model = model_in(&self.doc, &self.model, &self.moments, id);
                    let about = target.map(|id| (id, pointer.at, None));
                    let about = crate::keynotes::about(&self.doc, model, tool.from, about);
                    if !tool.aim(&self.doc, about) {
                        self.notice = Some(crate::keynotes::nothing_there(tool.from).into());
                        return Task::none();
                    }
                }
                let selected = &self.view.selected;
                if let Tool::Tag(tool) = tool {
                    if tool.rooms {
                        self.notice = Some(ROOMS_ON_PLANS.into());
                        return Task::none();
                    }
                    tool.target = plan.taggable(&self.doc, pointer);
                }
                show_axes(&self.doc, tool, id);
                let place = (id, level);
                let walls = plan.walls_to_snap(tool.only_own());
                let done = tool.click(&mut self.doc, place, walls, selected, pointer);
                self.finish(id, done);
            }
        }
        Task::none()
    }

    /// Where something dragged starts from, and then where it is put down.
    fn click_grabbed(&mut self, view: ElementId, pointer: Pointer) {
        let (Some(Tool::Modify(tool)), Some(plan)) = (&mut self.tool, self.plans.get(&view)) else {
            return;
        };
        let walls = plan.walls_to_snap(false);
        let done = tool.click(&mut self.doc, walls, &self.view.selected, pointer);
        match done {
            Ok(Outcome::Changed { .. }) => self.model_changed(),
            Ok(_) => {}
            Err(error) => self.notice = Some(format!("Not moved: {error}")),
        }
    }

    fn joined(&mut self, done: Result<()>) {
        self.notice = done.err().map(|e| e.to_string());
        self.model_changed();
    }

    /// How things that are written on the open views look.
    pub fn marks_of(&self, ids: &BTreeSet<ElementId>) -> Vec<plan::Mark> {
        let plans = self.plans.values().flat_map(|v| v.marks_of(ids));
        let elevations = self.elevations.values().flat_map(|v| v.marks_of(ids));
        let sheets = self.sheets.values().flat_map(|v| v.marks_of(ids));
        // Several views of one level can show the same.
        let mut found = BTreeMap::new();
        for (id, mark) in plans.chain(elevations).chain(sheets) {
            found.entry(id).or_insert_with(|| mark.clone());
        }
        found.into_values().collect()
    }

    /// Brings the active tool's snap and preview up to date.
    fn refresh_tool(&mut self) {
        if let Some(tool) = self.tool.as_mut().filter(|_| !self.choosing)
            && let Some((view, pointer)) = self.pointer
            && let Some(plan) = self.plans.get(&view)
        {
            let level = plan.level();
            let selected = &self.view.selected;
            if let Tool::Through(target) = tool {
                target.over = plan.slab_at(pointer.at, target.main);
                return;
            }
            if let Tool::Tag(tool) = tool {
                tool.target = match tool.rooms {
                    true => None,
                    false => plan.taggable(&self.doc, pointer),
                };
                tool.on_side = None;
                return;
            }
            if let Tool::Linework(tool) = tool {
                let found = plan.edge_at(pointer, tool.line);
                tool.edge = found.map(|found| (EdgeView::Plan(view), found));
                return;
            }
            if let Tool::Draft(_, on) = tool {
                *on = Some(view);
            }
            if let Tool::Room(tool) = tool {
                let same = tool.region.as_ref().is_some_and(|r| r.contains(pointer.at));
                if !same {
                    let model = model_in(&self.doc, &self.model, &self.moments, view);
                    tool.region = model
                        .free_regions(&self.doc, level, tool.scheme)
                        .into_iter()
                        .find(|r| r.contains(pointer.at));
                }
                return;
            }
            let walls = plan.walls_to_snap(tool.only_own());
            if let Tool::Paste(tool) = tool {
                tool.plan_pointer(view, walls, pointer);
                return;
            }
            show_axes(&self.doc, tool, view);
            tool.pointer(&mut self.doc, level, walls, selected, pointer);
        }
    }

    /// Starts drawing at a point, for benchmarking.
    pub fn start_wall(&mut self, view: ElementId, pointer: Pointer) {
        if let (Some(tool), Some(plan)) = (&mut self.tool, self.plans.get(&view)) {
            let level = plan.level();
            let selected = &self.view.selected;
            let place = (view, level);
            let done = tool.click(&mut self.doc, place, &plan.walls, selected, pointer);
            self.finish(view, done);
        }
    }

    /// Follows up whatever a click or Enter did.
    fn finish(&mut self, view: ElementId, done: Done) {
        match done {
            Done::Drew(result) => self.drawn(view, result),
            Done::Modified(done) => self.modified(done),
            Done::Opened(Ok(None)) => {}
            Done::Opened(Ok(Some(_))) => self.model_changed(),
            Done::Sketched(Ok(())) => {}
            Done::Marked(made) => self.marked(made),
            Done::Sketched(Err(error)) => self.notice = Some(format!("Not drawn: {error}")),
            Done::Opened(Err(error)) => self.notice = Some(format!("Not changed: {error}")),
        }
    }

    fn modified(&mut self, done: Result<Outcome>) {
        match done {
            Ok(Outcome::Changed { select, finished }) => {
                if finished {
                    self.run(Command::Select);
                }
                if let Some(ids) = select {
                    self.view.selected = Arc::new(ids.into_iter().collect());
                }
                self.model_changed();
            }
            Ok(Outcome::Nothing | Outcome::Picked) => {}
            Err(error) => self.notice = Some(format!("Not changed: {error}")),
        }
    }

    /// The same as [`Self::refresh_tool`] wherever the tool was last pointed.
    fn refresh_anywhere(&mut self) {
        match &mut self.tool {
            Some(Tool::Modify(tool)) if tool.side().is_some() => {
                tool.side_again(&mut self.doc, &self.model, &self.view.selected);
            }
            Some(Tool::Sketch(sketch)) if sketch.side().is_some() => {
                let (Some(side), Some(pointer)) = (sketch.side(), sketch.last_pointed()) else {
                    return;
                };
                let guides = match side {
                    paramaxis_core::Side::Sheet(id) => self.sheets.get(&id).map(|s| s.guides()),
                    _ => {
                        let view = Source::of(side).and_then(|s| self.elevations.get(&s));
                        view.map(|v| v.guides())
                    }
                };
                if let Some((points, lines)) = guides {
                    sketch.side_pointer((points, &lines), pointer);
                }
            }
            _ => self.refresh_tool(),
        }
    }

    /// Follows up a click or Enter in the wall tool.
    fn drawn(&mut self, view: ElementId, result: Result<Clicked>) {
        match result {
            Ok(Clicked::Placed(ids)) => {
                self.model_changed();
                let plan = self.plans.get(&view);
                let shown = |id| plan.is_some_and(|p| p.shows(id));
                if !ids.iter().any(|id| shown(*id)) {
                    self.notice = Some("The new wall is outside the range this plan shows.".into());
                }
            }
            Ok(Clicked::Started | Clicked::Ignored) => {}
            Err(error) => self.notice = Some(format!("Not drawn: {error}")),
        }
    }

    fn sketch(&mut self) -> Option<&mut Sketch> {
        match &mut self.tool {
            Some(Tool::Sketch(sketch)) => Some(sketch),
            _ => None,
        }
    }

    pub fn is_sketching(&self) -> bool {
        matches!(self.tool, Some(Tool::Sketch(_)))
    }

    /// Whether a sketch is open. If so, also says that it must be dealt with first.
    pub fn blocked_by_sketch(&mut self) -> bool {
        let sketching = self.sketch().is_some();
        if sketching {
            self.notice = Some("Finish or cancel the sketch first.".into());
        }
        sketching
    }

    /// The main roof is picked first, and then the small one.
    fn dormer_picked(&mut self, pick: SlabPick, roof: ElementId) {
        if self.doc.category(roof) != Ok(Category::Roofs) {
            self.notice = Some("That is not a roof.".into());
            return;
        }
        match pick.main {
            None => {
                self.tool = Some(Tool::Through(SlabPick {
                    main: Some(roof),
                    ..pick
                }));
            }
            Some(main) => self.make_dormer(main, roof),
        }
    }

    /// If it cannot be done, the small roof can be picked again.
    fn make_dormer(&mut self, main: ElementId, small: ElementId) {
        match self
            .doc
            .transact("Dormer", |t| t.create_dormer(main, small))
        {
            Ok(opening) => {
                self.run(Command::Select);
                self.model_changed();
                self.select(Some(opening));
            }
            Err(error) => self.notice = Some(format!("No dormer was made: {error}")),
        }
    }

    /// Starts drawing an opening in one floor, ceiling, roof or soffit.
    fn open_through(&mut self, host: ElementId) {
        let (Ok(level), Ok(category)) = (self.doc.slab_level(host), self.doc.category(host)) else {
            return;
        };
        let family = self.doc.system_family(Category::Shafts);
        let Some(kind) = family.and_then(|f| self.doc.types_of(f).first().copied()) else {
            return;
        };
        let shows = |(view, plan): (&ElementId, &Plan)| {
            self.dock.is_visible(Panel::Plan(*view)) && plan.shows(host)
        };
        if !self.plans.iter().any(shows) {
            self.open_plan_for(category, level);
        }
        let is_sloping = self.model.slabs().get(&host);
        let is_square = is_sloping.is_some_and(|s| !s.faces.is_empty());
        let mut settings = SketchSettings::new(Category::Shafts, kind);
        settings.through = Some(paramaxis_core::Through { host, is_square });
        self.start_sketch(Sketch::new(Category::Shafts, settings));
    }

    fn start_sketch(&mut self, sketch: Sketch) {
        self.select(None);
        let on_plan = sketch.side().is_none();
        self.tool = Some(Tool::Sketch(Box::new(sketch)));
        if on_plan {
            self.expect_plan();
        }
    }

    fn update_sketch(&mut self, message: sketch_options::Message) {
        use sketch_options::Message as M;
        self.notice = None;
        let Some(Tool::Sketch(sketch)) = &mut self.tool else {
            return;
        };
        match message {
            M::Mode(mode) => sketch.set_mode(mode),
            M::Sides(sides) => sketch.settings.sides = sides,
            M::Type(id) => sketch.settings.type_id = id,
            M::Look(look) => sketch.set_look(look),
            M::Submitted => self.texts.clear(),
            M::Offset(typed) => {
                let offset = tool_options::length_of(&typed);
                sketch.settings.offset = offset.unwrap_or(sketch.settings.offset);
                self.texts.insert(tool_options::Field::SlabOffset, typed);
            }
            M::Slopes(on) => {
                let angle = sketch.settings.slope.unwrap_or(30f64.to_radians());
                sketch.set_slope(on.then_some(angle));
                self.texts.remove(&tool_options::Field::Slope);
            }
            M::Slope(typed) => {
                if let Some(angle) = tool_options::angle_of(&typed) {
                    sketch.set_slope(Some(angle));
                }
                self.texts.insert(tool_options::Field::Slope, typed);
            }
            M::Overhang(typed) => {
                let overhang = tool_options::length_of(&typed);
                sketch.settings.overhang = overhang.unwrap_or(sketch.settings.overhang);
                self.texts.insert(tool_options::Field::Overhang, typed);
            }
            M::Tail(typed) => {
                use tool_options::Field;
                if let (Some(tail), Some(arrow)) = (tool_options::length_of(&typed), sketch.arrow())
                {
                    sketch.set_arrow_rise(tail, arrow.head);
                }
                self.texts.remove(&Field::Slope);
                self.texts.insert(Field::Tail, typed);
            }
            M::Head(typed) => {
                use tool_options::Field;
                if let (Some(head), Some(arrow)) = (tool_options::length_of(&typed), sketch.arrow())
                {
                    sketch.set_arrow_rise(arrow.tail, head);
                }
                self.texts.remove(&Field::Slope);
                self.texts.insert(Field::Head, typed);
            }
            M::Rise(typed) => {
                use tool_options::Field;
                let angle = tool_options::angle_of(&typed);
                let angle = angle.filter(|a| a.abs() <= 80f64.to_radians());
                if let (Some(angle), Some(arrow)) = (angle, sketch.arrow()) {
                    sketch.set_arrow_rise(arrow.tail, arrow.at_angle(angle).head);
                }
                self.texts.remove(&Field::Head);
                self.texts.insert(Field::Slope, typed);
            }
            M::RemoveArrow => {
                sketch.remove_arrow();
                self.texts.clear();
            }
            M::Rounds(on) => sketch.settings.rounds = on,
            M::Radius(typed) => {
                let radius = tool_options::radius_of(&typed);
                sketch.settings.radius = radius.unwrap_or(sketch.settings.radius);
                self.texts.insert(tool_options::Field::Radius, typed);
            }
            M::ToLevel(level) => sketch.settings.to_level = level,
            M::Square(on) => {
                if let Some(through) = &mut sketch.settings.through {
                    through.is_square = on;
                }
            }
            M::Height(typed) => {
                let height = tool_options::length_of(&typed).filter(|v| *v > 0.0);
                sketch.settings.height = height.unwrap_or(sketch.settings.height);
                self.texts.insert(tool_options::Field::Height, typed);
            }
            M::Cancel => self.leave_sketch(),
            M::Finish => match sketch.finish(&mut self.doc) {
                Ok(id) => {
                    self.leave_sketch();
                    self.model_changed();
                    self.select(Some(id));
                    let warning = self.doc.stair_warning(id);
                    let seen = |(view, plan): (&ElementId, &Plan)| {
                        self.dock.is_visible(Panel::Plan(*view)) && plan.shows(id)
                    };
                    let on_side =
                        self.doc.drafted_side(id).is_some() || self.doc.model_line(id).is_ok();
                    if !on_side && !self.plans.iter().any(seen) {
                        self.notice =
                            Some("It is out of range of the open plans. See the 3D view.".into());
                    }
                    if warning.is_some() {
                        self.notice = warning;
                    }
                }
                Err(error) => self.notice = Some(format!("Not finished: {error}")),
            },
        }
    }

    fn leave_sketch(&mut self) {
        if let Some(Tool::Sketch(sketch)) = self.tool.take()
            && sketch.settings.through.is_none()
            // Those for paper are too small for anything else.
            && !matches!(sketch.side(), Some(paramaxis_core::Side::Sheet(_)))
        {
            self.sketch_settings
                .insert(sketch.category, sketch.settings);
        }
        self.texts.clear();
    }

    pub fn run(&mut self, command: Command) {
        // In a sketch, it is the lines of the sketch that there are to select.
        if command == Command::Select
            && let Some(sketch) = self.sketch()
        {
            sketch.set_mode(paramaxis_tools::SketchMode::Select);
            self.notice = None;
            self.keys.clear();
            self.menu = None;
            return;
        }
        let allowed = matches!(
            command,
            Command::Snap(_)
                | Command::Fit
                | Command::Zoom(_)
                | Command::Find
                | Command::FindText
                | Command::Delete
                | Command::Cancel
                | Command::Toggle(_)
                | Command::Visibility
                | Command::Reveal
        );
        if !allowed && self.blocked_by_sketch() {
            return;
        }
        self.notice = None;
        self.keys.clear();
        self.menu = None;
        if command.repeatable().is_some() {
            self.recent.retain(|c| *c != command);
            self.recent.insert(0, command);
            self.recent.truncate(RECENT);
        }
        match command {
            Command::Wall => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Wall(WallTool::new(self.settings.clone())));
                self.expect_plan();
            }
            Command::Line(kind) => {
                self.run(Command::Select);
                let mut tool = LineTool::new(kind);
                if kind == LineKind::Divider {
                    tool.parts = self.view.selected.as_ref().clone();
                }
                self.select(None);
                self.tool = Some(Tool::Line(tool));
                self.expect_view(kind == LineKind::Plane);
            }
            Command::Level => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Level(LevelTool::default()));
                let mut open = self.dock.open_elevations().into_iter();
                if !open.any(|s| self.dock.is_visible(Panel::Elevation(s))) {
                    // Levels can only be seen from the side.
                    self.dock
                        .open(Panel::Elevation(Source::Facing(Facing::South)));
                    self.sync_views();
                }
            }
            Command::Room => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Room(RoomTool::default()));
                self.expect_plan();
            }
            Command::Through => {
                let selected = self.view.selected.clone();
                self.run(Command::Select);
                // What is selected will do, so that it can be picked in 3D.
                let mut slabs = selected.iter().copied();
                match slabs.find(|id| self.doc.category(*id).is_ok_and(|c| c.is_slab())) {
                    Some(host) if selected.len() == 1 => self.open_through(host),
                    _ => {
                        self.select(None);
                        self.tool = Some(Tool::Through(SlabPick::new(false)));
                        self.expect_plan();
                    }
                }
            }
            Command::Dormer => {
                let is_roof = |id: &ElementId| self.doc.category(*id) == Ok(Category::Roofs);
                let area = |id: &ElementId| self.model.slabs().get(id).map_or(0.0, |s| s.area());
                let roofs: Vec<_> = self.view.selected.iter().copied().collect();
                // Two roofs selected will do, so that they can be picked in 3D.
                let pair = match roofs[..] {
                    [a, b] if is_roof(&a) && is_roof(&b) => {
                        Some(if area(&a) < area(&b) { (b, a) } else { (a, b) })
                    }
                    _ => None,
                };
                self.run(Command::Select);
                if let Some((main, small)) = pair {
                    self.make_dormer(main, small);
                    return;
                }
                self.select(None);
                self.tool = Some(Tool::Through(SlabPick::new(true)));
                self.expect_plan();
            }
            Command::Hole => {
                self.run(Command::Select);
                self.select(None);
                let level = *self.doc.levels().first().expect("a project has a level");
                self.tool = Some(Tool::Hole(HoleTool::new(self.hole_settings), level));
                self.expect_plan();
            }
            Command::Stair(category) => {
                self.run(Command::Select);
                self.select(None);
                let types = self.doc.types_in(category);
                let Some(&usual) = types.first() else {
                    return;
                };
                let saved = self.stair_settings.get(&category).copied();
                let saved = saved.filter(|s| types.contains(&s.type_id));
                let settings = saved.unwrap_or_else(|| StairSettings::new(usual));
                let is_stair = category == Category::Stairs;
                let settings = StairSettings {
                    spiral: settings.spiral && is_stair,
                    winders: settings.winders && is_stair,
                    ..settings
                };
                self.tool = Some(Tool::Stair(StairTool::new(settings)));
                self.expect_plan();
            }
            Command::Structure(kind) => {
                self.run(Command::Select);
                self.select(None);
                let types = kind.types(&self.doc);
                let Some(&usual) = types.first() else {
                    return;
                };
                let saved = self.structure_settings.get(&kind).copied();
                let saved = saved.filter(|s| types.contains(&s.type_id));
                let settings = saved.unwrap_or_else(|| StructureSettings::new(usual));
                self.tool = Some(Tool::Structure(StructureTool::new(kind, settings)));
                match kind.is_trim() {
                    true => self.expect_upright(),
                    false => self.expect_plan(),
                }
            }
            Command::Support(support) => self.support(support),
            Command::Services(kind) => {
                self.run(Command::Select);
                self.select(None);
                let saved = self.run_settings.iter().find(|(k, _)| *k == kind);
                let saved = saved.map(|(_, s)| *s).filter(|s| {
                    self.doc.run_kind(s.type_id) == Some(kind) && self.doc.system(s.system).is_ok()
                });
                let mut types = self.doc.types_in(kind.category()).into_iter();
                let usual = types.find(|t| self.doc.run_kind(*t) == Some(kind));
                let system = self.doc.systems_for(kind).first().copied();
                let usual = usual.zip(system).map(|(type_id, system)| RunSettings {
                    type_id,
                    system,
                    size: kind.usual_size(),
                    offset: 2700.0,
                    slope: 0.0,
                });
                let Some(settings) = saved.or(usual) else {
                    self.notice = Some("The project has no system for those.".into());
                    return;
                };
                self.tool = Some(Tool::Run(RunTool::new(kind, settings)));
                self.expect_plan();
            }
            Command::Site(kind) => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Site(SiteTool::new(kind)));
                self.expect_plan();
            }
            Command::CutAndFill => self.cut_and_fill(),
            Command::FromMass(category) => self.build_from_mass(category),
            Command::ShowMasses => {
                self.doc.hide_masses(!self.doc.masses_hidden());
                self.model_changed();
            }
            Command::Review(page) => self.open_review(page),
            Command::Circuit => self.make_circuit(),
            Command::Connected => {
                let mut all = BTreeSet::new();
                for id in self.view.selected.iter() {
                    all.extend(self.doc.connected(*id, &self.model));
                }
                let found = all.len();
                self.set_selection(all);
                self.notice = Some(match found {
                    0 => "Select a run or some equipment first.".into(),
                    1 => "It is not joined to anything.".into(),
                    n => format!("{n} joined together."),
                });
            }
            Command::Railing => {
                self.run(Command::Select);
                self.select(None);
                let mut tool = RailingTool::default();
                tool.follows = self.rail_follows;
                self.tool = Some(Tool::Railing(tool));
                self.expect_plan();
            }
            Command::Component => {
                self.run(Command::Select);
                self.select(None);
                let usual = |doc: &Document| {
                    let mut families = doc.loaded_families().into_iter();
                    let usable = |c: Category| !c.is_hosted() && !c.is_for_drawings();
                    families
                        .find_map(|(f, c)| doc.types_of(f).first().copied().filter(|_| usable(c)))
                };
                if usual(&self.doc).is_none() {
                    let first = library::LIBRARY[0];
                    self.change("Load Family", |t| t.load_family_file(first.file));
                }
                let saved = self.component_settings;
                let saved = saved.filter(|s| self.doc.family_of(s.type_id).is_ok());
                let settings = saved.or_else(|| {
                    Some(ComponentSettings {
                        type_id: usual(&self.doc)?,
                        offset: 0.0,
                        rotation: 0.0,
                    })
                });
                if let Some(settings) = settings {
                    self.tool = Some(Tool::Component(ComponentTool::new(settings)));
                    self.expect_plan();
                }
            }
            Command::Dimension => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Dimension(DimensionTool::new(self.prefer)));
                self.expect_view(true);
            }
            Command::ModelLine => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::ModelLine(ModelLineTool::new(self.work_plane)));
                self.expect_view(true);
            }
            Command::Eye(kind) => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Eye(EyeTool::new(kind)));
                self.expect_plan();
            }
            Command::ShowPlane => {
                self.show_plane = !self.show_plane;
                self.sync_work_plane();
            }
            Command::Viewer => self.toggle_viewer(),
            Command::WallJoins => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Join(JoinTool::default()));
                self.expect_plan();
            }
            Command::MatchType => self.start_matching(),
            Command::Curtain => {
                self.run(Command::Select);
                self.select(None);
                let (job, part) = self.curtain_job;
                self.tool = Some(Tool::Curtain(CurtainTool::new(job, part)));
                self.expect_upright();
            }
            Command::Linework => {
                self.run(Command::Select);
                self.select(None);
                self.start_linework();
            }
            Command::Tag => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Tag(TagTool::default()));
                self.expect_view(true);
            }
            Command::TagRoom => {
                self.run(Command::Tag);
                if let Some(Tool::Tag(tool)) = &mut self.tool {
                    tool.rooms = true;
                }
            }
            Command::TagAll => self.open_review(review::Page::Tags),
            Command::TagsApart => self.arrange_tags(),
            Command::FindText => self.open_find(),
            Command::Spelling => self.open_spelling(),
            Command::OpenMarked => {
                if let Some(panel) = self.view_in_hand() {
                    self.open_view(panel);
                }
            }
            Command::OpenSheet => {
                if let Some(view) = self.active_view() {
                    self.open_sheet_of(view);
                }
            }
            Command::Note => {
                self.run(Command::Select);
                self.select(None);
                self.tool = Some(Tool::Note(self.note_settings(None)));
                self.expect_view(true);
            }
            Command::Draft(kind) => {
                self.run(Command::Select);
                self.select(None);
                let mut tool = DraftTool::new(kind);
                if matches!(kind, DraftKind::Item | DraftKind::Row) {
                    if self.doc.types_in(Category::DetailItems).is_empty() {
                        self.change("Load Detail Items", |t| {
                            let mut all = library::DETAILS.iter();
                            all.try_for_each(|e| t.load_family_file(e.file).map(|_| ()))
                        });
                    }
                    let types = self.doc.types_in(Category::DetailItems);
                    let last = self.detail_item.filter(|t| types.contains(t));
                    tool.item = last.or(types.first().copied());
                }
                if kind == DraftKind::Sign {
                    if self.doc.types_in(Category::Symbols).is_empty() {
                        self.change("Load Symbols", |t| {
                            let mut all = library::SYMBOLS.iter();
                            all.try_for_each(|e| t.load_family_file(e.file).map(|_| ()))
                        });
                    }
                    let types = self.doc.types_in(Category::Symbols);
                    let last = self.sign.filter(|t| types.contains(t));
                    tool.item = last.or(types.first().copied());
                }
                if kind == DraftKind::Symbol {
                    let types = self.doc.legend_types();
                    let last = self.symbol.filter(|s| types.contains(&s.0));
                    let first = types.first();
                    let usual = first.map(|t| (*t, SymbolView::Plan, Symbol::USUAL));
                    tool.symbol = last.or(usual);
                    self.tool = Some(Tool::Draft(tool, None));
                    let mut open = self.dock.visible().into_iter();
                    if !open.any(|p| matches!(p, Panel::Elevation(Source::Section(id)) if self.doc.is_legend(id))) {
                        let why = "Open a legend to use this tool in, or add one under View.";
                        self.notice = Some(why.into());
                    }
                    return;
                }
                self.tool = Some(Tool::Draft(tool, None));
                self.expect_view(kind.is_flat());
            }
            Command::AllRooms => self.add_all_rooms(),
            Command::Slab(category) => {
                self.run(Command::Select);
                let family = self.doc.system_family(category);
                let types = family.map(|f| self.doc.types_of(f)).unwrap_or_default();
                let Some(&usual) = types.first() else {
                    return;
                };
                let saved = self.sketch_settings.get(&category);
                let settings = saved.filter(|s| types.contains(&s.type_id)).cloned();
                let settings = settings.unwrap_or_else(|| SketchSettings::new(category, usual));
                if category == Category::Ceilings {
                    // Of the level being looked at, if there is one.
                    let mut plans = self.plans.iter();
                    let shown = plans.find(|(v, _)| self.dock.is_visible(Panel::Plan(**v)));
                    let level = shown.map(|(_, plan)| plan.level());
                    let level = level.or_else(|| self.doc.levels().first().copied());
                    if let Some(level) = level {
                        self.open_plan_for(category, level);
                    }
                }
                self.start_sketch(Sketch::new(category, settings));
            }
            Command::Opening(category) => {
                self.run(Command::Select);
                self.select(None);
                if self.doc.types_in(category).is_empty() {
                    // As in a project from before there were any.
                    self.change("Load Family", |t| sample::load_families(t, category));
                }
                let types = self.doc.types_in(category);
                let Some(&usual) = types.get(1).or(types.first()) else {
                    return;
                };
                let saved = self.opening_settings.get(&category);
                let settings = saved.filter(|s| types.contains(&s.type_id)).cloned();
                let settings = settings.unwrap_or(OpeningSettings {
                    type_id: usual,
                    sill: if category == Category::Doors {
                        0.0
                    } else {
                        900.0
                    },
                });
                self.tool = Some(Tool::Opening(OpeningTool::new(category, settings)));
                self.expect_plan();
            }
            Command::Modify(op) => {
                self.run(Command::Select);
                self.apply_drafts();
                let mut tool = ModifyTool::new(op);
                if let Some(settings) = self.modify_settings.get(&op) {
                    tool.settings = settings.clone();
                }
                self.tool = Some(Tool::Modify(tool));
                self.choosing = op.needs_selection() && self.view.selected.is_empty();
                // Some work on what is drawn on other views.
                let visible = |panel| self.dock.is_visible(panel);
                let on_sheet = self.sheets.keys().any(|id| visible(Panel::Sheet(*id)));
                let mut sides = self.elevations.keys();
                let on_side = sides.any(|source| visible(Panel::Elevation(*source)));
                if !op.suits_sides() || !(on_sheet || on_side) {
                    self.expect_plan();
                }
            }
            Command::Select => {
                // Settings last until the program closes.
                match self.tool.take() {
                    Some(Tool::Wall(tool)) => self.settings = tool.settings,
                    Some(Tool::Modify(tool)) => {
                        self.modify_settings.insert(tool.op, tool.settings);
                    }
                    // Left only by finishing or cancelling.
                    Some(Tool::Sketch(_)) => {}
                    Some(
                        Tool::Line(_)
                        | Tool::Level(_)
                        | Tool::Room(_)
                        | Tool::Dimension(_)
                        | Tool::Tag(_)
                        | Tool::Through(_)
                        | Tool::Join(_)
                        | Tool::ModelLine(_)
                        | Tool::Eye(_)
                        | Tool::Draft(..)
                        | Tool::Site(_)
                        | Tool::Railing(_),
                    ) => {}
                    Some(Tool::Text(tool)) => self.last_text = Some(tool),
                    Some(Tool::Note(tool)) => self.last_note = tool,
                    Some(Tool::Linework(tool)) => self.linework = tool.line,
                    Some(Tool::Curtain(tool)) => self.curtain_job = (tool.job, tool.part),
                    Some(Tool::Hole(tool, _)) => self.hole_settings = tool.settings,
                    Some(Tool::Component(tool)) => self.component_settings = Some(tool.settings),
                    Some(Tool::Run(tool)) => {
                        self.run_settings.retain(|(kind, _)| *kind != tool.kind);
                        self.run_settings.push((tool.kind, tool.settings));
                    }
                    Some(Tool::Structure(tool)) => {
                        self.structure_settings.insert(tool.kind, tool.settings);
                    }
                    // What it was drawn with before is not what the next will be.
                    Some(Tool::Stair(tool)) if tool.is_redrawing() => {}
                    Some(Tool::Stair(tool)) => {
                        if let Ok(category) = self.doc.category(tool.settings.type_id) {
                            self.stair_settings.insert(category, tool.settings);
                        }
                    }
                    Some(Tool::Opening(tool)) => {
                        self.opening_settings.insert(tool.category, tool.settings);
                    }
                    Some(Tool::Group(_) | Tool::Paste(_)) => {}
                    None => {}
                }
                self.choosing = false;
                self.picking_plane = false;
                self.matching = None;
                self.texts.clear();
            }
            Command::Cancel if std::mem::take(&mut self.zooming) => {}
            Command::Cancel if std::mem::take(&mut self.grabbed) => self.tool = None,
            Command::Cancel if self.picking_plane => self.picking_plane = false,
            Command::Cancel if self.stop_matching() => self.notice = None,
            Command::Cancel if self.retype.is_some() => self.retype = None,
            Command::Cancel => {
                let choosing = self.choosing;
                match self.tool.as_mut().map(|tool| !choosing && tool.escape()) {
                    // The first Esc only ends the chain, or forgets what was picked.
                    Some(true) => {}
                    Some(false) => self.run(Command::Select),
                    None => {
                        self.select(None);
                        for plan in self.plans.values_mut() {
                            plan.chosen = None;
                        }
                    }
                }
            }
            Command::Zoom(zoom) => self.zoom(zoom),
            Command::Find => self.find_in_browser(),
            Command::Fit => {
                self.remember_looks();
                self.auto_fit = true;
                self.fit_scene();
                for plan in self.plans.values_mut() {
                    plan.set_view(None);
                }
                for elevation in self.elevations.values_mut() {
                    elevation.set_view(None);
                }
                for sheet in self.sheets.values_mut() {
                    sheet.set_view(None);
                }
            }
            Command::Delete => {
                if let Some(sketch) = self.sketch() {
                    sketch.delete_selected();
                    return;
                }
                if let Some(callout) = self.callout_in_hand() {
                    self.change("Delete Callout", |t| t.delete(callout));
                } else if !self.view.selected.is_empty() && (self.tool.is_none() || self.choosing) {
                    self.delete_selection();
                }
            }
            Command::Repeat => {
                if let Some(&last) = self.recent.first() {
                    self.run(last);
                }
            }
            Command::CreateSimilar => self.create_similar(),
            Command::Clip => self.copy_selection(false),
            Command::Cut => self.copy_selection(true),
            Command::Paste => self.paste(),
            Command::PasteInPlace => self.paste_in_place(),
            Command::SelectAll(level) => self.select_all(level),
            Command::SelectPrevious => {
                self.run(Command::Select);
                let previous = self.previous.iter().copied();
                let left = previous.filter(|id| self.doc.category(*id).is_ok());
                self.set_selection(left.collect());
            }
            Command::Visibility => {
                let Some(view) = self.active_view() else {
                    self.open_review(review::Page::Shown);
                    return;
                };
                self.open_visibility(view);
            }
            Command::HideSelection(hidden) => self.hide_selection(hidden),
            Command::HideCategory => self.hide_categories(),
            Command::Temporary(what) => self.hide_for_now(what),
            Command::Style(style) => {
                if let Some(view) = self.active_view() {
                    self.set_style(view, style);
                }
            }
            Command::Shadows => self.toggle_shadows(),
            Command::SunPath => self.toggle_sun_path(),
            Command::Tile => {
                self.dock.tile();
                self.sync_views();
            }
            Command::TabViews => {
                if let Some(front) = self.active_view() {
                    self.dock.tab(front);
                    self.sync_views();
                }
            }
            Command::CloseBehind => {
                let count = self.dock.close_behind();
                self.sync_views();
                self.notice = Some(match count {
                    0 => "No views are behind others.".into(),
                    1 => "Closed 1 view. It is still in the Project Browser.".into(),
                    n => format!("Closed {n} views. They are still in the Project Browser."),
                });
            }
            Command::Beside => {
                let split = self.active_view().is_some_and(|v| self.dock.split_off(v));
                if split {
                    self.sync_views();
                } else {
                    self.notice = Some("That view has no others in front of or behind it.".into());
                }
            }
            Command::Lock(lock) => self.lock_view(lock),
            Command::CropPlan(what) => self.set_crop_plan(what),
            Command::CropSide(what) => self.set_crop_side(what),
            Command::Crop3d(what) => {
                self.show_3d(self.saved_view);
                self.set_crop_3d(what);
            }
            Command::SectionBox(what) => {
                self.show_3d(self.saved_view);
                self.set_section_box(what);
            }
            Command::Manage(page) => {
                if !self.blocked_by_sketch() {
                    self.manage = Some(Manage::new(page));
                }
            }
            Command::Demolish
            | Command::Group
            | Command::EditGroup
            | Command::Ungroup
            | Command::Assemble
            | Command::CreateParts
            | Command::MergeParts
            | Command::ExcludeParts
            | Command::RestoreParts
            | Command::PanelSchedule
            | Command::Disassemble => self.organise(command),
            Command::Reveal if !matches!(self.active_view(), Some(Panel::Plan(_)) | None) => {
                self.show_again();
            }
            Command::Reveal => {
                if let Some(view) = self.active_plan()
                    && let Some(plan) = self.plans.get_mut(&view)
                {
                    plan.reveal = !plan.reveal;
                    plan.refresh(
                        &self.doc,
                        model_in(&self.doc, &self.model, &self.moments, view),
                    );
                    let shown = "Hidden things are shown in pink. Type RH again to stop.";
                    self.notice = plan.reveal.then(|| shown.into());
                    self.cast_shadows();
                }
            }
            Command::Pin(pinned) => {
                let selected = self.view.selected.clone();
                if !selected.is_empty() {
                    let name = if pinned { "Pin" } else { "Unpin" };
                    self.change(name, |t| t.set_pinned(&selected, pinned));
                    if self.notice.is_none() {
                        let n = selected.len();
                        self.notice = Some(match pinned {
                            true => format!("Pinned {n}. Type UP to let them go."),
                            false => format!("Unpinned {n}."),
                        });
                    }
                }
            }
            Command::Flip => self.flip_selection(),
            Command::Filter => {
                if !self.view.selected.is_empty() {
                    self.filter = Some(Filter::default());
                }
            }
            Command::Toggle(panel) => {
                if self.dock.is_open(panel) {
                    self.dock.close(panel);
                } else {
                    self.dock.open(panel);
                }
                self.sync_views();
            }
            Command::Snap(mode) => {
                if let Some(tool) = &mut self.tool {
                    tool.override_snap(mode);
                }
            }
        }
    }

    /// Opens the menu, selecting what was clicked unless it already is.
    fn open_menu(&mut self, panel: Panel, under: Option<ElementId>, at: Point) {
        self.keys.clear();
        if let Panel::Plan(view) = panel {
            self.active = Some(view);
        }
        self.last_view = Some(panel);
        if self.tool.is_none()
            && let Some(id) = under
            && !self.view.selected.contains(&id)
        {
            self.select(Some(id));
        }
        self.menu = Some(Menu { at, panel });
    }

    /// What the browser has for the selection, or else for the view in hand.
    fn node_in_hand(&self, view: Panel) -> Option<Node> {
        let kind = |id: &ElementId| self.doc.type_of(*id).ok();
        let mut kinds = self.view.selected.iter().map(kind);
        let first = kinds.next();
        match first {
            None => Some(Node::View(view)),
            // Only if it is the same for all of them.
            Some(first) => first.filter(|_| kinds.all(|k| k == first)).map(Node::Type),
        }
    }

    fn find_in_browser(&mut self) {
        let sheet = self.sheet_in_hand().map(Panel::Sheet);
        let view = sheet.or_else(|| self.active_view());
        let Some(node) = view.and_then(|view| self.node_in_hand(view)) else {
            self.notice = Some("Select things of one type to find that.".into());
            return;
        };
        if !self.dock.is_visible(Panel::Browser) {
            self.dock.open(Panel::Browser);
        }
        self.browser.find(&self.doc, node);
        self.reveal = true;
    }

    /// What can be done with something in the browser.
    fn node_items(&self, node: Node) -> Vec<Item<Message>> {
        use browser::Message as B;
        use properties::Message as P;
        let item = |label: &str, message: Option<Message>| Item::Action {
            label: label.into(),
            shortcut: String::new(),
            message,
        };
        let copies = |side| {
            let copy = |writing| Some(Message::DuplicateSide(side, writing));
            [
                item("Duplicate", copy(false)),
                item("Duplicate with writing", copy(true)),
            ]
        };
        let rename = |id| item("Rename…", Some(Message::Browser(B::Rename(id))));
        let delete = |id| item("Delete", Some(Message::DeleteNode(id)));
        match node {
            Node::View(panel) => {
                let mut items = vec![item("Open", Some(Message::Browser(B::Open(panel))))];
                if self.dock.is_open(panel) {
                    let close = Message::Dock(dock::Message::Closed(panel));
                    items.push(item("Close", Some(close)));
                }
                match panel {
                    Panel::Saved(id) => {
                        let copy = Message::Duplicate3d(id);
                        let copy = item("Duplicate", Some(copy));
                        items.extend([Item::Rule, copy, rename(id), delete(id)]);
                    }
                    Panel::Plan(id) => {
                        let copy =
                            |writing| Some(Message::Properties(P::DuplicateView(id, writing)));
                        let part = Some(Message::Properties(P::PartView(id)));
                        let own = (self.doc.whole_view(id) != id)
                            .then_some(Message::Properties(P::OwnView(id)));
                        let gone = Message::Properties(P::DeleteView(id));
                        items.extend([
                            Item::Rule,
                            item("Duplicate", copy(false)),
                            item("Duplicate with writing", copy(true)),
                            item("Duplicate as part", part),
                            item("Make independent", own),
                            rename(id),
                            item("Delete", Some(gone)),
                        ]);
                    }
                    Panel::Elevation(Source::Facing(facing)) => {
                        items.push(Item::Rule);
                        items.extend(copies(paramaxis_core::Side::Facing(facing)));
                    }
                    Panel::Schedule(id) | Panel::Elevation(Source::Section(id)) => {
                        items.push(Item::Rule);
                        match self.doc.is_copied_whole(id) {
                            true => {
                                items.push(item("Duplicate", Some(Message::DuplicateWhole(id))));
                            }
                            false => items.extend(copies(paramaxis_core::Side::Section(id))),
                        }
                        items.extend([rename(id), delete(id)]);
                    }
                    Panel::Sheet(id) => {
                        use paramaxis_core::SheetCopy as C;
                        let copy =
                            |label, with| item(label, Some(Message::DuplicateSheet(id, with)));
                        items.extend([
                            Item::Rule,
                            copy("Duplicate empty", C::Empty),
                            copy("Duplicate with notes", C::Notes),
                            copy("Duplicate with views", C::Views { writing: false }),
                            copy(
                                "Duplicate with views and writing",
                                C::Views { writing: true },
                            ),
                            Item::Rule,
                            delete(id),
                        ]);
                    }
                    _ => {}
                }
                items
            }
            Node::Family(id) => {
                let loaded = self.doc.loaded_families();
                // Those built in are what the program knows how to make.
                let own = loaded.iter().any(|(family, _)| *family == id);
                let when = |message| own.then_some(message);
                vec![
                    item("Edit family", when(Message::Properties(P::EditFamily(id)))),
                    item("Rename…", when(Message::Browser(B::Rename(id)))),
                    item("Delete", when(Message::DeleteNode(id))),
                ]
            }
            Node::Type(id) => {
                let used = self.doc.instances_of(id).len();
                let all = (used > 0).then_some(Message::SelectType(id));
                vec![
                    item("Type properties", Some(Message::Browser(B::Type(id)))),
                    item(&format!("Select all {used} in project"), all),
                    Item::Rule,
                    rename(id),
                    delete(id),
                ]
            }
        }
    }

    fn menu_items(&self, menu: &Menu) -> Vec<Item<Message>> {
        let action = |label: &str, command: Command, possible: bool| Item::Action {
            label: label.into(),
            shortcut: command.shortcut(),
            message: possible.then_some(Message::Run(command)),
        };
        let mut items = vec![Item::Action {
            label: "Cancel".into(),
            shortcut: "Esc".into(),
            message: Some(match self.tool {
                Some(_) => Message::Run(Command::Cancel),
                None => Message::CloseMenu,
            }),
        }];
        if !matches!(self.tool, Some(Tool::Sketch(_))) {
            for (i, command) in self.recent.iter().enumerate() {
                let name = command.repeatable().unwrap_or_default();
                let name = if i == 0 {
                    format!("Repeat {name}")
                } else {
                    name
                };
                items.push(action(&name, *command, true));
            }
        }
        items.push(Item::Rule);
        if self.tool.is_none() {
            if self.view_in_hand().is_some() {
                items.push(action("Open its view", Command::OpenMarked, true));
            }
            let selected = &self.view.selected;
            let any = !selected.is_empty();
            let turns = |id: &ElementId| {
                use Category::{Doors, Sections, Walls, Windows};
                matches!(
                    self.doc.category(*id),
                    Ok(Walls | Doors | Windows | Sections)
                )
            };
            if selected.iter().any(turns) {
                items.push(action("Flip", Command::Flip, true));
            }
            let key = |key: &str| format!("{}{key}", held_key());
            let with = |label: &str, keys: String, command, possible: bool| Item::Action {
                label: label.into(),
                shortcut: keys,
                message: possible.then_some(Message::Run(command)),
            };
            let copied = self.has_copied();
            items.push(with("Cut", key("X"), Command::Cut, any));
            items.push(with("Copy", key("C"), Command::Clip, any));
            items.push(with("Paste", key("V"), Command::Paste, copied));
            items.push(Item::Rule);
            items.push(action("Create similar", Command::CreateSimilar, any));
            let previous = !self.previous.is_empty();
            items.push(action("Select previous", Command::SelectPrevious, previous));
            if let Panel::Plan(level) = menu.panel {
                let here = Command::SelectAll(Some(level));
                items.push(action("Select all like this in view", here, any));
            }
            let everywhere = Command::SelectAll(None);
            items.push(action("Select all like this in project", everywhere, any));
            items.push(action("Filter selection…", Command::Filter, any));
            if let Panel::Plan(view) = menu.panel {
                let hidden = self.doc.hidden_in(view);
                if hidden.is_ok_and(|h| selected.iter().any(|id| h.contains(id))) {
                    items.push(action(
                        "Show in view again",
                        Command::HideSelection(false),
                        any,
                    ));
                } else {
                    items.push(action("Hide in view", Command::HideSelection(true), any));
                }
                items.push(action("Hide category in view", Command::HideCategory, any));
                items.push(action("Reveal hidden", Command::Reveal, true));
            } else if let Some(side) = self.side_of(menu.panel) {
                items.push(action("Hide in view", Command::HideSelection(true), any));
                items.push(action("Hide category in view", Command::HideCategory, any));
                let hidden = !self.doc.upright(side).elements.is_empty();
                items.push(action(
                    "Show hidden elements again",
                    Command::Reveal,
                    hidden,
                ));
            }
            if viewing::is_view(menu.panel) {
                let isolate = Command::Temporary(Temporary::Isolate);
                items.push(action("Isolate for now", isolate, any));
                let reset = Command::Temporary(Temporary::Reset);
                let round = match menu.panel {
                    Panel::Plan(_) => Some(Command::CropPlan(Cropping::Round)),
                    Panel::Elevation(source) if source.side().is_some() => {
                        Some(Command::CropSide(Cropping::Round))
                    }
                    _ => None,
                };
                if let Some(round) = round {
                    items.push(action("Crop round everything", round, true));
                }
                if view_of(menu.panel).is_some() {
                    let round = Command::SectionBox(Boxed::Selection);
                    items.push(action("Section box round this", round, self.can_box()));
                    let all = Command::SectionBox(Boxed::All);
                    items.push(action("Section box round everything", all, true));
                    let crop = Command::Crop3d(Cropping::Round);
                    items.push(action("Crop round everything", crop, true));
                    let size = Command::Review(review::Page::BoxSize);
                    items.push(action("Section box size…", size, true));
                }
                let away = self.is_temporary(menu.panel);
                items.push(action("Reset temporary hiding", reset, away));
            }
            let pinned = selected.iter().any(|id| self.doc.is_pinned(*id));
            let label = if pinned { "Unpin" } else { "Pin" };
            items.push(action(label, Command::Pin(!pinned), any));
            let deletes = any || self.callout_in_hand().is_some();
            items.push(action("Delete", Command::Delete, deletes));
            items.push(Item::Rule);
        }
        items.push(action(
            "Override graphics in view…",
            Command::Review(review::Page::ElementGraphics),
            self.can_draw_otherwise(),
        ));
        let find = self.node_in_hand(menu.panel).is_some();
        items.push(action("Find in Project Browser", Command::Find, find));
        items.push(action(
            "Find referring views…",
            Command::Review(review::Page::Referring),
            self.view.selected.len() == 1,
        ));
        let placed = !crate::referring::sheets_with(&self.doc, menu.panel).is_empty();
        items.push(action("Open sheet", Command::OpenSheet, placed));
        items.push(Item::Rule);
        items.push(action("Zoom to region", Command::Zoom(Zoom::Region), true));
        items.push(action("Zoom out", Command::Zoom(Zoom::Out), true));
        items.push(action("Zoom to fit", Command::Fit, true));
        let (back, on) = self.can_travel(menu.panel);
        items.push(action("Previous zoom", Command::Zoom(Zoom::Previous), back));
        items.push(action("Next zoom", Command::Zoom(Zoom::Next), on));
        items.push(Item::Rule);
        for panel in [Panel::Properties, Panel::Browser] {
            let toggle = Message::Run(Command::Toggle(panel));
            items.push(Item::Toggle(
                panel.title(&self.doc),
                self.dock.is_open(panel),
                toggle,
            ));
        }
        items
    }

    fn update_visibility(&mut self, message: visibility::Message) {
        use visibility::Message as M;
        let Some(dialog) = &mut self.visibility else {
            return;
        };
        let target = dialog.target;
        let Some(mut settings) = target.settings(&self.doc) else {
            self.visibility = None;
            return;
        };
        match message {
            M::EditFilter(id) => dialog.filter = Some(id),
            M::EditLines(of) => dialog.lines = Some(of),
            M::Rules(schedule_options::Message::Typed(slot, typed)) => {
                dialog.texts.insert(slot, typed);
            }
            M::Rules(message) => {
                let change = match message {
                    schedule_options::Message::Change(change) => Some(change),
                    _ => None,
                };
                self.apply_rules(change);
            }
            M::Back => {
                self.apply_rules(None);
                if let Some(dialog) = &mut self.visibility {
                    (dialog.filter, dialog.lines) = (None, None);
                }
            }
            M::Close => {
                self.apply_rules(None);
                self.visibility = None;
            }
            M::AddFilter(choice) => {
                let mut made = None;
                self.change("Add Filter", |t| {
                    let filter = match choice {
                        visibility::FilterChoice::Existing(id, _) => id,
                        visibility::FilterChoice::New(category) => {
                            let id = t.create_filter(new_filter(t, category))?;
                            made = Some(id);
                            id
                        }
                    };
                    settings.filters.push(FilterUse {
                        filter,
                        visible: true,
                        graphics: Graphics::default(),
                    });
                    target.set(t, settings)
                });
                if let Some(dialog) = &mut self.visibility {
                    dialog.filter = made;
                }
            }
            change => {
                visibility::apply(&mut settings, &change);
                self.change("Visibility", |t| target.set(t, settings));
            }
        }
    }

    /// Applies what has been typed for the filter being edited, and any change
    /// made with a button.
    fn apply_rules(&mut self, change: Option<schedule_options::Change>) {
        let Some(dialog) = &mut self.visibility else {
            return;
        };
        let texts = std::mem::take(&mut dialog.texts);
        let Some((id, filter)) = dialog
            .filter
            .and_then(|id| Some((id, self.doc.filter(id).ok()?)))
        else {
            return;
        };
        let mut schedule = visibility::as_schedule(filter);
        if let Err(problem) = schedule_options::apply_texts(&mut schedule, texts) {
            self.notice = Some(problem);
            return;
        }
        if let Some(change) = change {
            schedule_options::apply(&mut schedule, change);
        }
        let edited = ViewFilter {
            name: schedule.name,
            category: filter.category,
            rules: schedule.filters,
        };
        if edited != *filter {
            self.change("Edit Filter", |t| t.set_filter(id, edited));
        }
    }

    fn update_filter(&mut self, message: menu::FilterMessage) {
        use menu::FilterMessage as M;
        let Some(filter) = &mut self.filter else {
            return;
        };
        match message {
            M::Help => {}
            M::Check(category, on) => filter.check(category, on),
            M::CheckAll(on) => filter.check_all(&self.doc, &self.view.selected, on),
            M::Cancel => self.filter = None,
            M::Ok | M::Apply => {
                let kept = filter.apply(&self.doc, &self.view.selected);
                if matches!(message, M::Ok) || kept.is_empty() {
                    self.filter = None;
                }
                self.set_selection(kept);
            }
        }
    }

    /// Selects everything of the selected types, or of their category for
    /// things like grids whose types say nothing about them.
    fn select_all(&mut self, level: Option<ElementId>) {
        if self.tool.is_some() && !self.choosing {
            return;
        }
        let types = self.view.selected.iter();
        let types: BTreeSet<_> = types.filter_map(|id| self.doc.type_of(*id).ok()).collect();
        if types.is_empty() {
            self.notice = Some("Select something first, to find more like it.".into());
            return;
        }
        let mut found: BTreeSet<_> = types
            .iter()
            .flat_map(|t| self.doc.instances_of(*t))
            .collect();
        if let Some(plan) = level.and_then(|l| self.plans.get(&l)) {
            found.retain(|id| plan.shows(*id));
        }
        self.set_selection(found);
    }

    /// Starts the tool that makes what is selected, set up the same way.
    fn create_similar(&mut self) {
        let selected = self.view.selected.clone();
        let mut ids = selected.iter();
        let (Some(&id), None) = (ids.next(), ids.next()) else {
            self.notice = Some("Select one thing to draw more like it.".into());
            return;
        };
        let (Ok(category), Ok(type_id)) = (self.doc.category(id), self.doc.type_of(id)) else {
            return;
        };
        let value = |parameter: BuiltIn| {
            let found = self.doc.parameter(id, parameter).ok();
            found.and_then(|p| p.value)
        };
        let length = |parameter| match value(parameter) {
            Some(Value::Length(v)) => v,
            _ => 0.0,
        };
        let is_on = |parameter| value(parameter) == Some(Value::YesNo(true));
        match category {
            Category::Walls => {
                let level = match value(BuiltIn::TopConstraint) {
                    Some(Value::Element(level)) => level,
                    _ => None,
                };
                let line = value(BuiltIn::LocationLine);
                let mut lines = LocationLine::ALL.into_iter();
                let location_line = lines
                    .find(|l| line == Some(Value::Choice(l.name().into())))
                    .unwrap_or(self.settings.location_line);
                self.settings = WallSettings {
                    wall_type: type_id,
                    to_level: level,
                    unconnected_height: length(BuiltIn::UnconnectedHeight),
                    base_offset: length(BuiltIn::BaseOffset),
                    top_offset: length(BuiltIn::TopOffset),
                    location_line,
                    room_bounding: is_on(BuiltIn::RoomBounding),
                    structural: is_on(BuiltIn::Structural),
                    ..self.settings.clone()
                };
                self.run(Command::Wall);
            }
            Category::Doors | Category::Windows => {
                let sill = length(BuiltIn::SillHeight);
                let settings = OpeningSettings { type_id, sill };
                self.opening_settings.insert(category, settings);
                self.run(Command::Opening(category));
            }
            Category::WallOpenings => {
                self.hole_settings = HoleSettings {
                    sill: length(BuiltIn::SillHeight),
                    height: length(BuiltIn::OpeningHeight),
                };
                self.run(Command::Hole);
            }
            Category::Floors | Category::Roofs | Category::Ceilings | Category::Soffits => {
                let settings = SketchSettings {
                    offset: length(BuiltIn::HeightOffset),
                    ..SketchSettings::new(category, type_id)
                };
                self.sketch_settings.insert(category, settings);
                self.run(Command::Slab(category));
            }
            Category::Shafts if self.doc.opening_through(id).is_some() => {
                self.select(None);
                self.run(Command::Through);
            }
            Category::Shafts => self.run(Command::Slab(category)),
            Category::Stairs | Category::Ramps => {
                let settings = StairSettings {
                    width: length(BuiltIn::RunWidth),
                    ..StairSettings::new(type_id)
                };
                self.stair_settings.insert(category, settings);
                self.run(Command::Stair(category));
            }
            Category::Railings => self.run(Command::Railing),
            _ if category.is_run() => {
                let Some((kind, system)) = self.doc.run_kind(type_id).zip(self.doc.system_of(id))
                else {
                    return;
                };
                let size = match kind.is_round() {
                    true => [length(BuiltIn::RunDiameter); 2],
                    false => [
                        length(BuiltIn::OpeningWidth),
                        length(BuiltIn::OpeningHeight),
                    ],
                };
                let settings = RunSettings {
                    type_id,
                    system,
                    size,
                    offset: length(BuiltIn::EndOffset),
                    slope: 0.0,
                };
                self.run_settings.retain(|(k, _)| *k != kind);
                self.run_settings.push((kind, settings));
                self.run(Command::Services(kind));
            }
            Category::StructuralFraming
            | Category::StructuralColumns
            | Category::BeamSystems
            | Category::Trusses
            | Category::WallSweeps
            | Category::WallReveals
            | Category::Fascias
            | Category::Gutters
            | Category::SlabEdges
            | Category::Foundations => {
                let mut kinds = StructureKind::ALL.into_iter();
                let kind = kinds.find(|k| k.types(&self.doc).contains(&type_id));
                let Some(kind) = kind else {
                    self.notice = Some("Select walls, then use Wall footings.".into());
                    return;
                };
                let usual = || StructureSettings::new(type_id);
                let settings = self.structure_settings.entry(kind).or_insert_with(usual);
                settings.type_id = type_id;
                self.run(Command::Structure(kind));
            }
            Category::Links | Category::PointClouds => {
                self.run(Command::Review(review::Page::Links));
            }
            Category::Topography => self.run(Command::Site(SiteKind::Ground)),
            Category::GroundAreas => self.run(Command::Site(SiteKind::Area)),
            Category::ContourLabels => self.run(Command::Site(SiteKind::Labels)),
            Category::Mass => self.run(Command::Site(SiteKind::Mass)),
            Category::PropertyLines => self.run(Command::Site(SiteKind::Property)),
            Category::PathsOfTravel => self.run(Command::Site(SiteKind::Travel)),
            Category::Grids => self.run(Command::Line(LineKind::Grid)),
            Category::Sections => self.run(Command::Line(LineKind::Section)),
            Category::ReferencePlanes => self.run(Command::Line(LineKind::Plane)),
            Category::Areas => self.run(Command::Room),
            Category::RoomSeparation | Category::AreaBoundaries => {
                self.run(Command::Line(LineKind::Separator))
            }
            Category::Dimensions => self.run(Command::Dimension),
            Category::Tags => self.run(Command::Tag),
            Category::TextNotes => {
                self.run(Command::Note);
                self.tool = Some(Tool::Note(self.note_settings(Some(id))));
            }
            Category::SpotElevations => self.run(Command::Draft(DraftKind::Spot)),
            Category::Lines => {
                let like = self.doc.model_line(id).cloned();
                self.run(Command::ModelLine);
                if let (Some(Tool::ModelLine(tool)), Ok(like)) = (&mut self.tool, like) {
                    (tool.plane, tool.dashed) = (Some(like.plane), like.dashed);
                    tool.style = self.doc.style_of_line(id);
                }
            }
            Category::ModelText => {
                let like = self.doc.model_text(id).cloned();
                if let (Ok(like), Ok(kind)) = (like, self.doc.type_of(id)) {
                    self.run(Command::Select);
                    self.select(None);
                    self.tool = Some(Tool::Text(TextTool::new(Some(like.plane), kind, like)));
                }
            }
            Category::DetailLines => {
                self.run(Command::Draft(DraftKind::Line));
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.style = self.doc.style_of_line(id);
                }
            }
            Category::FilledRegions => {
                let kind = self.doc.type_of(id).ok();
                self.run(Command::Draft(DraftKind::Region));
                if let Some(Tool::Draft(tool, _)) = &mut self.tool {
                    tool.region = kind;
                    tool.style = self.doc.style_of_line(id);
                }
            }
            Category::DetailItems => {
                self.detail_item = self.doc.type_of(id).ok();
                self.run(Command::Draft(DraftKind::Item));
            }
            Category::Symbols => {
                self.sign = self.doc.type_of(id).ok();
                self.run(Command::Draft(DraftKind::Sign));
            }
            Category::Levels => self.run(Command::Level),
            Category::Rooms => self.run(Command::Room),
            _ if self.doc.component_as_built(id).is_some() => {
                self.component_settings = Some(ComponentSettings {
                    type_id,
                    offset: length(BuiltIn::BaseOffset),
                    rotation: match value(BuiltIn::Rotation) {
                        Some(Value::Angle(v)) => v,
                        _ => 0.0,
                    },
                });
                self.run(Command::Component);
            }
            _ => self.notice = Some("There is no tool for these yet.".into()),
        }
    }

    /// Makes a room of every free space on the plans in front.
    fn add_all_rooms(&mut self) {
        let dock = &self.dock;
        let plans = self.plans.iter();
        let plans = plans.filter(|(view, _)| dock.is_visible(Panel::Plan(**view)));
        // Rooms are of the phase being worked in, so only plans of it count.
        let phase = self.doc.working_phase();
        let levels: BTreeMap<_, _> = plans
            .filter(|(_, plan)| !plan.kind.is_ceiling())
            .filter(|(view, _)| self.doc.phase_of(**view) == phase)
            .map(|(view, plan)| ((plan.level(), plan.kind.scheme()), *view))
            .collect();
        let spaces: Vec<_> = levels
            .into_iter()
            .flat_map(|((level, scheme), view)| {
                let model = model_in(&self.doc, &self.model, &self.moments, view);
                let regions = model.free_regions(&self.doc, level, scheme);
                regions.into_iter().map(move |r| ((level, scheme), r))
            })
            // Slivers between walls are not rooms.
            .filter(|(_, r)| r.area() > 0.5e6)
            .filter_map(|(level, r)| Some((level, r.middle()?)))
            .collect();
        if spaces.is_empty() {
            self.notice = Some("There are no free enclosed spaces on this plan.".into());
            return;
        }
        let count = spaces.len();
        self.change("Place Rooms", |t| {
            let mut spaces = spaces.into_iter();
            spaces
                .try_for_each(|((level, scheme), at)| t.create_space(level, scheme, at).map(|_| ()))
        });
        self.notice = Some(format!("Added {count} rooms."));
    }

    pub fn delete_selection(&mut self) {
        // Edits still being typed go with the elements.
        self.drafts.clear();
        let selected = self.view.selected.clone();
        if self.doc.levels().iter().all(|l| selected.contains(l)) {
            self.notice = Some("A project needs at least one level.".into());
            return;
        }
        // A level takes its plans with it, which goes without saying.
        let views: BTreeSet<_> = self.doc.views().into_iter().map(|(id, _)| id).collect();
        let mut deleted = BTreeSet::new();
        self.change("Delete Selection", |t| {
            for id in selected.iter() {
                // Deleting one may already have taken another with it.
                if t.category(*id).is_ok() {
                    deleted.extend(t.delete(*id)?.deleted);
                }
            }
            Ok(())
        });
        let others = deleted.difference(&selected);
        let others = others.filter(|id| !views.contains(id)).count();
        if others > 0 && self.notice.is_none() {
            self.notice = Some(format!(
                "Also deleted {others} elements that depended on it. Undo brings them back."
            ));
        }
    }

    /// A note that had its leaders or its width changed.
    /// Part of a note or a cloud was dragged somewhere.
    fn reshape(&mut self, id: ElementId, to: crate::notes::Reshaped) {
        use crate::notes::Reshaped;
        match to {
            Reshaped::Note(note) => self.change_note(id, *note),
            Reshaped::Number(at) => {
                self.notice = None;
                self.change("Move Revision Number", |t| t.set_cloud_number(id, Some(at)));
            }
            Reshaped::Mark(start, end) => {
                self.notice = None;
                self.hold_plans_still(id);
                self.change("Move Mark", |t| t.move_mark(id, start, end));
            }
            Reshaped::Tag(of, line) => {
                self.notice = None;
                self.hold_plans_still(id);
                self.change("Change Leader", |t| t.set_tag_line_to(id, of, line));
            }
        }
    }

    /// Otherwise they would refit, and what is dragged on them move under the
    /// pointer.
    fn hold_plans_still(&mut self, id: ElementId) {
        for plan in self.plans.values_mut().filter(|p| p.shows(id)) {
            let view = plan.transform(plan.seen.get());
            plan.set_view(Some(view));
        }
    }

    fn change_note(&mut self, id: ElementId, to: paramaxis_core::Note) {
        self.notice = None;
        self.hold_plans_still(id);
        self.change("Change Note", |t| t.set_note(id, to));
    }

    /// The leaders of the note that is selected by itself.
    fn note_bar(&self) -> Option<Element<'_, Message>> {
        use paramaxis_core::{NoteOn, NoteShape};
        let id = *self.view.selected.first()?;
        if self.view.selected.len() != 1 {
            return None;
        }
        let note = self.doc.note(id).ok()?;
        let mut notes = self.doc.notes().into_iter();
        let (_, on, _) = notes.find(|(n, ..)| *n == id)?;
        let paper = match on {
            NoteOn::Plan(view) => self.doc.view_scale(view).ok()?.into(),
            NoteOn::Side(side) => self.doc.side_scale(side).into(),
        };
        let shape = NoteShape {
            note: note.clone(),
            height: self.doc.note_height(self.doc.type_of(id).ok()?),
        };
        Some(crate::notes::bar(&shape, paper).map(move |to| Message::NoteTo(id, to)))
    }

    /// What can be done to the tag that is selected by itself.
    fn tag_bar(&self) -> Option<Element<'_, Message>> {
        let id = *self.view.selected.first()?;
        if self.view.selected.len() != 1 {
            return None;
        }
        let about = self.doc.tag_hosts(id).ok()?;
        let press = |label: &'static str, to: Message| {
            button(text(label).size(12))
                .padding([3, 8])
                .style(button::subtle)
                .on_press(to)
        };
        let merged = self.doc.is_tag_merged(id);
        let merge = match merged {
            true => "Separate lines",
            false => "Merge lines",
        };
        let merge = (about.len() > 1).then(|| press(merge, Message::TagMerge(id, !merged)));
        let more = press("Point to more…", Message::TagMore(id));
        Some(row![more].push(merge).spacing(4).align_y(Center).into())
    }

    /// The tool for writing, as it was last set or to make more like one there is.
    fn note_settings(&self, like: Option<ElementId>) -> NoteTool {
        let mut tool = self.last_note.clone();
        tool.escape();
        if let Some((id, note)) = like.and_then(|id| Some((id, self.doc.note(id).ok()?))) {
            tool.kind = self.doc.type_of(id).ok();
            (tool.align, tool.width) = (note.align, note.width);
            tool.set_corners(note.leader.len(), note.curved);
        }
        let types = self.doc.types_in(Category::TextNotes);
        tool.kind = tool.kind.filter(|k| types.contains(k));
        tool
    }

    /// Opens the plan of a level that shows a kind of element, unless one is open.
    pub fn open_plan_for(&mut self, category: Category, level: ElementId) {
        let kind = match category {
            Category::Ceilings => ViewKind::CeilingPlan { level },
            _ => ViewKind::FloorPlan { level },
        };
        if let Some(view) = self.doc.view_of(kind) {
            self.dock.open(Panel::Plan(view));
            self.sync_views();
        }
    }

    /// Ends what is being drawn or typed, as Enter does.
    pub fn finish_typing(&mut self) {
        if let Some(tool) = &mut self.tool {
            // Levels are typed in elevations, where there is no plan.
            let view = self.pointer.map(|(view, _)| view);
            let view = view.unwrap_or_else(|| self.doc.views()[0].0);
            let done = tool.enter(&mut self.doc, view, &self.view.selected);
            self.notice = None;
            self.finish(view, done);
        }
    }

    /// Says so if nothing is open to draw on.
    pub fn expect_view(&mut self, upright_will_do: bool) {
        let open = self.dock.open_elevations();
        let mut open = open.into_iter();
        let for_sheets = match &self.tool {
            Some(Tool::Draft(tool, _)) => tool.kind.is_for_sheets(),
            Some(Tool::Note(_)) => true,
            Some(Tool::Paste(tool)) => tool.is_drawn(),
            _ => false,
        };
        if for_sheets && self.sheet_in_hand().is_some() {
            return;
        }
        // Model lines can be drawn in the 3D view too.
        let line = matches!(self.tool, Some(Tool::ModelLine(_)));
        if line && self.dock.is_visible(self.panel_3d()) {
            return;
        }
        if !upright_will_do || !open.any(|s| self.dock.is_visible(Panel::Elevation(s))) {
            self.expect_plan();
        }
    }

    fn expect_upright(&mut self) {
        let mut sources = self.elevations.keys();
        if !sources.any(|s| self.dock.is_visible(Panel::Elevation(*s))) {
            self.notice = Some("Open an elevation or a section to use this tool in.".into());
        }
    }

    fn expect_plan(&mut self) {
        let mut levels = self.plans.keys();
        if !levels.any(|l| self.dock.is_visible(Panel::Plan(*l))) {
            self.notice = Some("Open a floor plan to use this tool in.".into());
        }
    }

    fn travel(&mut self, message: history::Message) {
        // A sketch has a history of its own.
        if let Some(sketch) = self.sketch() {
            match message {
                history::Message::Undo(_) => sketch.undo(),
                history::Message::Redo(_) => sketch.redo(),
            }
            return;
        }
        self.notice = None;
        self.drafts.clear();
        match message {
            history::Message::Undo(count) => self.doc.undo(count),
            history::Message::Redo(count) => self.doc.redo(count),
        };
        // The chain may have lost the wall it was continuing from.
        if let Some(tool) = &mut self.tool {
            tool.restart();
        }
        self.model_changed();
    }

    /// Handles a key that no text field wanted.
    fn key(&mut self, key: &keyboard::Key, modifiers: keyboard::Modifiers) {
        use key::{Key, Named};
        match key.as_ref() {
            Key::Character(c) if modifiers.command() => match c.to_lowercase().as_str() {
                "z" if modifiers.shift() => self.travel(history::Message::Redo(1)),
                "z" => self.travel(history::Message::Undo(1)),
                "y" => self.travel(history::Message::Redo(1)),
                // Nothing selected is meant while words are being typed.
                "c" | "x" | "v" if matches!(&self.tool, Some(Tool::Note(t)) if t.is_writing()) => {}
                "c" => self.run(Command::Clip),
                "x" => self.run(Command::Cut),
                "v" if modifiers.shift() => self.run(Command::PasteInPlace),
                "v" => self.run(Command::Paste),
                "a" if modifiers.shift() => self.letter(crate::notes::Which::Capitals),
                "=" | "+" => self.letter(match modifiers.shift() {
                    true => crate::notes::Which::Raised,
                    false => crate::notes::Which::Lowered,
                }),
                c @ ("b" | "i" | "u") => self.letter(match c {
                    "b" => crate::notes::Which::Bold,
                    "i" => crate::notes::Which::Italic,
                    _ => crate::notes::Which::Underline,
                }),
                _ => {}
            },
            Key::Named(Named::Escape) => {
                self.run(Command::Cancel);
            }
            Key::Named(Named::Tab) if matches!(self.tool, Some(Tool::Paste(_))) => {
                if let Some(Tool::Paste(tool)) = &mut self.tool {
                    tool.next_corner();
                }
                self.refresh_anywhere();
            }
            Key::Named(Named::Tab)
                if self.pointer.is_some()
                    && self.tool.as_mut().is_some_and(|tool| tool.switch_run()) =>
            {
                self.refresh_tool();
            }
            Key::Named(Named::Tab) => {
                let mut plans = self.plans.values_mut();
                if let Some(plan) = plans.find(|p| p.hovered().is_some())
                    && !plan.next_candidate()
                {
                    self.notice = Some("There is nothing else under the pointer.".into());
                }
            }
            Key::Named(Named::Enter) if self.choosing => {
                self.choosing = self.view.selected.is_empty();
            }
            Key::Named(Named::Enter)
                if modifiers.shift()
                    && matches!(&self.tool, Some(Tool::Note(t)) if t.is_writing()) =>
            {
                self.character('\n');
            }
            Key::Named(Named::F7) => self.run(Command::Spelling),
            Key::Named(Named::Enter) if self.tool.is_none() => self.run(Command::Repeat),
            Key::Named(Named::Enter) => self.finish_typing(),
            Key::Named(Named::Space) => {
                match &mut self.tool {
                    Some(Tool::Wall(tool)) => tool.flip(&mut self.doc),
                    Some(Tool::Opening(tool)) => tool.flip(),
                    Some(Tool::Component(tool)) => tool.turn(),
                    Some(Tool::Paste(tool)) => tool.turn(),
                    Some(Tool::Text(tool)) => tool.turn(),
                    Some(Tool::Structure(tool)) => tool.turn(),
                    Some(Tool::Note(tool)) => drop(tool.type_char(' ')),
                    Some(Tool::Draft(tool, _)) => {
                        if !tool.turn() {
                            tool.type_char(' ');
                        }
                    }
                    Some(_) => {}
                    None => self.flip_selection(),
                }
                self.refresh_anywhere();
            }
            Key::Named(Named::Backspace) if self.uses_backspace() => {
                if let Some(tool) = &mut self.tool {
                    tool.backspace(&mut self.doc);
                }
                self.refresh_anywhere();
            }
            Key::Named(Named::Delete | Named::Backspace) => self.run(Command::Delete),
            Key::Character(c) if !modifiers.alt() && !modifiers.control() => {
                for c in c.chars() {
                    self.character(c);
                }
            }
            _ => {}
        }
    }

    /// Whether Backspace edits what is being typed, rather than deleting elements.
    fn uses_backspace(&self) -> bool {
        match &self.tool {
            Some(Tool::Sketch(sketch)) => !sketch.typed().is_empty(),
            Some(Tool::Note(tool)) => tool.is_writing(),
            Some(Tool::Draft(tool, _)) => tool.is_typing(),
            Some(Tool::ModelLine(tool)) => !tool.pen.typed().is_empty(),
            Some(_) => !self.choosing,
            None => false,
        }
    }

    /// Turns walls round, and takes doors and windows to the next of the four
    /// ways they can open.
    fn flip_selection(&mut self) {
        if self.view.selected.is_empty() {
            return;
        }
        let selected = self.view.selected.clone();
        let openings: Vec<_> = self
            .model
            .walls()
            .values()
            .flat_map(|s| s.openings())
            .copied()
            .collect();
        self.change("Flip", |t| {
            for id in selected.iter() {
                match openings.iter().find(|o| o.id == *id) {
                    Some(opening) => {
                        t.flip_hand(*id)?;
                        if opening.hinge_far {
                            t.flip_facing(*id)?;
                        }
                    }
                    None if t.category(*id) == Ok(Category::Walls) => t.flip_wall(*id)?,
                    None if t.stair_goes_on_to(*id).is_ok() => t.flip_stair(*id)?,
                    None if t.category(*id) == Ok(Category::Sections) => t.flip_section(*id)?,
                    None if let Ok(Parameter {
                        value: Some(Value::Angle(turn)),
                        ..
                    }) = t.parameter(*id, BuiltIn::Rotation) =>
                    {
                        t.set_rotation(*id, turn + std::f64::consts::FRAC_PI_2)?;
                    }
                    // Floors and the like have no other way round.
                    None => {}
                }
            }
            Ok(())
        });
    }

    /// What is typed next in a note is bold and so on, or no longer.
    fn letter(&mut self, which: crate::notes::Which) {
        if let Some(Tool::Note(tool)) = &mut self.tool
            && tool.is_writing()
        {
            which.flip(&mut tool.look);
            self.refresh_tool();
        }
    }

    fn character(&mut self, c: char) {
        if let Some(tool) = self.tool.as_mut().filter(|_| !self.choosing)
            && tool.type_char(&mut self.doc, c)
        {
            self.refresh_anywhere();
            self.keys.clear();
            return;
        }
        self.keys.extend(c.to_uppercase());
        let shortcuts = crate::shortcuts::current();
        let starts = |keys: &str| shortcuts.iter().any(|(s, _)| s.starts_with(keys));
        if !starts(&self.keys) {
            // Not a shortcut after all; this key may begin another.
            self.keys = c.to_uppercase().collect();
            if !starts(&self.keys) {
                self.keys.clear();
            }
        }
        if let Some((_, command)) = shortcuts.iter().find(|(s, _)| *s == self.keys) {
            self.run(*command);
        }
    }

    /// Selects what was clicked in a view, and shows it in the schedule.
    fn pick(&mut self, picked: Option<ElementId>, choice: Choice) -> Task<Message> {
        if self.tool.is_some() && !self.choosing {
            return Task::none();
        }
        self.notice = None;
        if self.picking_plane {
            if let Some(id) = picked {
                self.take_plane_of(id);
            }
            return Task::none();
        }
        self.choose(picked.into_iter().collect(), choice);
        match picked {
            Some(id) if choice != Choice::Remove => {
                Task::batch(self.schedules.values().map(|s| s.reveal(id)))
            }
            _ => Task::none(),
        }
    }

    fn choose(&mut self, ids: Vec<ElementId>, choice: Choice) {
        if self.matching.is_some() {
            self.match_to(&ids);
            return;
        }
        // A group is picked whole, except while its parts are being changed.
        let editing = self.editing_group.map(|(group, _)| group);
        let mut whole = BTreeSet::new();
        for id in ids {
            whole.insert(id);
            let group = self.doc.group_of(id).filter(|g| Some(*g) != editing);
            if let Some(group) = group.and_then(|g| self.doc.group(g).ok()) {
                whole.extend(group.whole());
            }
        }
        let ids: Vec<_> = whole.into_iter().collect();
        let mut selected = (*self.view.selected).clone();
        match choice {
            Choice::Replace => selected = ids.into_iter().collect(),
            Choice::Add => selected.extend(ids),
            Choice::Remove => selected.retain(|id| !ids.contains(id)),
        }
        self.set_selection(selected);
    }

    pub fn select(&mut self, id: Option<ElementId>) {
        self.set_selection(id.into_iter().collect());
    }

    pub fn set_selection(&mut self, selected: BTreeSet<ElementId>) {
        self.retype = None;
        // Anything half-typed belongs to the old selection.
        self.apply_drafts();
        self.stop_editing_type();
        self.editing_schedule = None;
        if selected != *self.view.selected {
            if !self.view.selected.is_empty() {
                self.previous = (*self.view.selected).clone();
            }
            self.view.selected = Arc::new(selected);
            self.refresh_common();
        }
    }

    /// What the Properties palette is about: the selection, or a type.
    fn subject(&self) -> Arc<BTreeSet<ElementId>> {
        match self.editing_type {
            Some(id) => Arc::new(BTreeSet::from([id])),
            None => self.view.selected.clone(),
        }
    }

    fn refresh_common(&mut self) {
        let common = self
            .doc
            .common_parameters(&self.subject(), Some(&self.model));
        self.common = common.unwrap_or_default();
    }

    fn stop_editing_type(&mut self) {
        self.type_name = None;
        if self.editing_type.take().is_some() {
            self.refresh_common();
        }
    }

    /// Attaches the selected walls to whatever is above each of them.
    fn attach_tops(&mut self, on: bool) {
        let over = |id: &ElementId| on.then(|| self.model.slab_over(*id)).flatten();
        let walls: Vec<_> = self
            .view
            .selected
            .iter()
            .map(|id| (*id, over(id)))
            .collect();
        if on && walls.iter().all(|(_, to)| to.is_none()) {
            self.notice = Some("There is no roof or floor above to attach to.".into());
            return;
        }
        let name = if on { "Attach Top" } else { "Detach Top" };
        self.change(name, |t| {
            for (wall, to) in walls {
                if !on || to.is_some() {
                    t.attach_top(wall, to)?;
                }
            }
            Ok(())
        });
    }

    /// Makes a copy of the type being edited, gives it to the selection, and
    /// edits that instead.
    fn duplicate_type(&mut self) {
        let Some(source) = self.editing_type else {
            return;
        };
        let name = self.doc.name(source).unwrap_or_default().to_string();
        let taken: Vec<_> = self
            .doc
            .family_of(source)
            .map(|f| self.doc.types_of(f))
            .unwrap_or_default()
            .iter()
            .filter_map(|id| self.doc.name(*id).ok().map(String::from))
            .collect();
        let name = (2..)
            .map(|n| format!("{name} {n}"))
            .find(|n| !taken.contains(n))
            .expect("there is always another number");
        let selected = self.view.selected.clone();
        let mut made = None;
        self.change("Duplicate Type", |t| {
            let copy = t.duplicate_type(source, &name)?;
            made = Some(copy);
            selected.iter().try_for_each(|e| t.change_type(*e, copy))
        });
        if made.is_some_and(|id| self.doc.name(id).is_ok()) {
            self.editing_type = made;
            self.refresh_common();
        }
    }

    fn edit_properties(&mut self, message: properties::Message) {
        use properties::Message as M;
        let selected = self.view.selected.clone();
        match message {
            M::Typed(parameter, typed) => {
                self.drafts.insert(parameter, typed);
            }
            M::Submitted | M::Left => self.apply_drafts(),
            M::Chose(parameter, value) => {
                self.apply_drafts();
                self.set_all(parameter, value);
            }
            M::TypeChose(id) => self.change("Change type", |t| {
                selected.iter().try_for_each(|e| t.change_type(*e, id))
            }),
            M::EditType(id) => {
                self.apply_drafts();
                self.editing_type = Some(id);
                self.refresh_common();
            }
            M::EditFamily(id) => self.open_family(id),
            M::EditText(page) => self.run(Command::Review(page)),
            M::EditBoundary(id) => {
                let sketch = match self.doc.category(id) {
                    Ok(Category::Walls) => {
                        Sketch::edit_wall(&self.doc, id, self.upright_in_front())
                    }
                    _ => Sketch::edit(&self.doc, id),
                };
                let sketch = match sketch {
                    Ok(sketch) => Some(sketch),
                    Err(error) => {
                        self.notice = Some(format!("Not opened: {error}"));
                        None
                    }
                };
                if let Some(sketch) = sketch {
                    if let Some(view) = self.doc.drafted_plan(id) {
                        // A part of it will do, if that is what is open.
                        let open = self.active_plan();
                        let open = open.filter(|v| self.doc.whole_view(*v) == view);
                        let view = open.unwrap_or(view);
                        self.dock.open(Panel::Plan(view));
                        self.sync_views();
                    } else if let Some(paramaxis_core::Side::Sheet(sheet)) = sketch.side() {
                        self.dock.open(Panel::Sheet(sheet));
                        self.sync_views();
                    } else if let Some(source) = sketch.side().and_then(Source::of) {
                        self.dock.open(Panel::Elevation(source));
                        self.sync_views();
                    } else if let Some(level) = sketch.level() {
                        let through = sketch.settings.through;
                        let host = through.and_then(|t| self.doc.category(t.host).ok());
                        self.open_plan_for(host.unwrap_or(sketch.category), level);
                    }
                    self.start_sketch(sketch);
                }
            }
            M::ContinueStair(on_to) => {
                self.apply_drafts();
                let stairs = self.view.selected.clone();
                self.change("Select Levels", |t| {
                    stairs.iter().try_for_each(|s| t.continue_stair(*s, on_to))
                });
                let mut warnings = stairs.iter().filter_map(|s| self.doc.stair_warning(*s));
                if let Some(warning) = warnings.next() {
                    self.notice = Some(warning);
                }
            }
            M::Symbol(id, (kind, view, length)) => {
                if let Some(paramaxis_core::Draft::Symbol(was)) = self.doc.draft(id) {
                    let to = Symbol {
                        kind,
                        view,
                        length,
                        ..*was
                    };
                    self.change("Legend Component", |t| t.set_symbol(id, to));
                }
            }
            M::ElevationBeside(id, quarter, on) => {
                self.notice = None;
                self.change("Elevation", |t| t.set_elevation_beside(id, quarter, on));
            }
            M::RedrawStair(id) => {
                self.apply_drafts();
                match StairTool::redraw(&self.doc, id) {
                    Ok(tool) => {
                        if let Ok(drawn) = self.doc.stair_drawn(id) {
                            self.open_plan_for(Category::Stairs, drawn.level);
                        }
                        self.run(Command::Select);
                        self.tool = Some(Tool::Stair(tool));
                    }
                    Err(error) => self.notice = Some(format!("Not opened: {error}")),
                }
            }
            M::EditRun(id, run) => {
                self.apply_drafts();
                match Sketch::edit_stair_run(&self.doc, id, run) {
                    Ok(sketch) => {
                        if let Some(level) = sketch.level() {
                            self.open_plan_for(sketch.category, level);
                        }
                        self.start_sketch(sketch);
                    }
                    Err(error) => self.notice = Some(format!("Not opened: {error}")),
                }
            }
            M::StraightRuns(id) => {
                self.apply_drafts();
                self.change("Straight Runs", |t| t.straighten_stair_runs(id));
            }
            M::ResetProfile(id) => {
                self.apply_drafts();
                self.change("Reset Profile", |t| t.set_wall_profile(id, None));
            }
            M::UsualLandings(id) => {
                self.apply_drafts();
                self.change("Usual Landings", |t| t.set_stair_landings(id, None));
            }
            M::HostRailing(on) => {
                self.apply_drafts();
                let railings = self.view.selected.clone();
                self.change("Pick New Host", |t| {
                    railings.iter().try_for_each(|r| t.host_railing(*r, on))
                });
            }
            M::FollowTop(to) => {
                self.apply_drafts();
                let walls = self.view.selected.clone();
                self.change("Attach Top", |t| {
                    walls.iter().try_for_each(|w| t.attach_top(*w, to))
                });
            }
            M::HoldLength(id, between, to) => {
                self.apply_drafts();
                self.change("Dimension Length", |t| t.hold_length(id, between, to));
            }
            M::Measured(id, to) => {
                self.apply_drafts();
                self.change("Change Measurement", |t| match to {
                    properties::Measured::Curve(says) => t.set_curve_says(id, says),
                    properties::Measured::Spot(says) => t.set_spot_says(id, says),
                    properties::Measured::North(is_true) => t.set_north_true(id, is_true),
                });
            }
            M::JoinRoof(to) => {
                self.apply_drafts();
                let roofs = self.view.selected.clone();
                self.change("Join Roof", |t| {
                    roofs.iter().try_for_each(|r| t.join_roof(*r, to))
                });
            }
            M::FollowBase(to) => {
                self.apply_drafts();
                let walls = self.view.selected.clone();
                self.change("Attach Base", |t| {
                    walls.iter().try_for_each(|w| t.attach_base(*w, to))
                });
            }
            M::AttachTop(on) => {
                self.apply_drafts();
                self.attach_tops(on);
            }
            M::Layers(id) => {
                // Anything typed in the palette goes first, as it may be a thickness.
                self.apply_drafts();
                self.layers = Layers::new(&self.doc, id);
            }
            M::DuplicateType => {
                self.apply_drafts();
                self.duplicate_type();
            }
            M::TypeNamed(name) => self.type_name = Some(name),
            M::Own(of, message) => match *message {
                M::Typed(id, typed) => {
                    let other = |own: &(Listed, ParameterId, String)| (own.0, own.1) != (of, id);
                    if self.view_draft.own.as_ref().is_some_and(other) {
                        self.apply_drafts();
                    }
                    self.view_draft.own = Some((of, id, typed));
                }
                M::Chose(id, value) => {
                    self.apply_drafts();
                    self.set_own(of, id, Some(value));
                }
                _ => {}
            },
            M::ViewNamed(name) => self.view_draft.name = Some(name),
            M::ViewCut(typed) => self.view_draft.cut = Some(typed),
            M::ArrayCount(typed) => self.view_draft.count = Some(typed),
            M::ViewTemplate(view, template) => {
                self.change("View Template", |t| t.set_view_template(view, template));
            }
            M::UprightTemplate(side, template) => {
                self.change("View Template", |t| t.set_upright_template(side, template));
            }
            M::UprightPhase(side, phase) => {
                // As for plans.
                let phase = Some(phase).filter(|p| self.doc.phases().last() != Some(p));
                self.change("View Phase", |t| {
                    t.set_upright(paramaxis_core::Upright {
                        phase,
                        ..t.upright(side)
                    })
                });
            }
            M::UprightPhaseFilter(side, filter) => {
                let usual = paramaxis_core::PhaseFilter::ShowComplete;
                self.change("Phase Filter", |t| {
                    t.set_upright(paramaxis_core::Upright {
                        phase_filter: Some(filter).filter(|f| *f != usual),
                        ..t.upright(side)
                    })
                });
            }
            M::SaveUprightTemplate(panel) => self.save_template(panel),
            M::Visibility => self.run(Command::Visibility),
            M::Fold(group) => {
                if !self.folded.remove(&group) {
                    self.folded.insert(group);
                }
            }
            M::Only(category) => {
                let all = self.view.selected.iter().copied();
                let only = all.filter(|id| self.doc.category(*id) == Ok(category));
                self.set_selection(only.collect());
            }
            M::Crop => self.run(Command::Draft(DraftKind::Crop)),
            M::CropShape => self.run(Command::Draft(DraftKind::CropShape)),
            M::Uncrop(view) => {
                self.change("Crop View Off", |t| t.set_crop_off(view, true));
                if let Some(plan) = self.plans.get_mut(&view) {
                    plan.set_view(None);
                }
            }
            M::ViewScopeBox(view, scope) => {
                self.change("Scope Box", |t| t.set_view_scope_box(view, scope));
            }
            M::UprightScopeBox(side, scope) => {
                self.change("Scope Box", |t| t.set_upright_scope_box(side, scope));
            }
            M::ViewPhase(view, phase) => {
                // The last phase stays the last when more are added after it.
                let phase = Some(phase).filter(|p| self.doc.phases().last() != Some(p));
                self.change("View Phase", |t| t.set_view_phase(view, phase));
                self.doc.set_working_phase(self.doc.phase_of(view));
            }
            M::ViewPhaseFilter(view, phase_filter) => {
                if let Ok(settings) = self.doc.view_settings(view) {
                    let settings = paramaxis_core::ViewSettings {
                        phase_filter,
                        ..settings.into_owned()
                    };
                    self.change("Phase Filter", |t| t.set_view_settings(view, settings));
                }
            }
            M::ViewUnderlay(view, underlay) => {
                self.change("Underlay", |t| t.set_underlay(view, underlay));
            }
            M::SaveTemplate(view) => self.save_template(Panel::Plan(view)),
            M::DuplicateView(view, detailing) => {
                self.apply_drafts();
                let views: Vec<_> = self.doc.views().into_iter().map(|(id, _)| id).collect();
                let name = self.doc.name(view).unwrap_or_default().to_string();
                let name = self.free_name(&name, &views);
                let mut made = None;
                self.change("Duplicate View", |t| {
                    made = Some(t.duplicate_view(view, &name, detailing)?);
                    Ok(())
                });
                if let Some(view) = made {
                    self.active = Some(view);
                    self.dock.open(Panel::Plan(view));
                    self.sync_views();
                }
            }
            M::PartView(view) => {
                self.apply_drafts();
                let whole = self.doc.whole_view(view);
                let views: Vec<_> = self.doc.views().into_iter().map(|(id, _)| id).collect();
                let base = format!("{} - Part", self.doc.name(whole).unwrap_or_default());
                let mut names = (1..).map(|n| format!("{base} {n}"));
                let taken = |n: &String| views.iter().any(|v| self.doc.name(*v) == Ok(n));
                let name = names.find(|n| !taken(n));
                let name = name.expect("there is always another number");
                let mut made = None;
                self.change("Part of View", |t| {
                    made = Some(t.create_part(view, &name)?);
                    Ok(())
                });
                if let Some(view) = made {
                    self.active = Some(view);
                    self.dock.open(Panel::Plan(view));
                    self.sync_views();
                    // Which part is the next thing to say.
                    self.run(Command::Draft(DraftKind::Crop));
                }
            }
            M::OwnView(view) => {
                self.change("Independent View", |t| t.make_independent(view));
            }
            M::DeleteView(view) => {
                let kind = self.doc.view_kind(view);
                let alike = self.doc.views().into_iter();
                // Tools rely on every level having a plan to open.
                let alike = alike.filter(|(id, _)| {
                    // Parts go with it.
                    *id == view || self.doc.whole_view(*id) != view
                });
                if alike.filter(|(_, k)| Ok(*k) == kind).count() < 2
                    && kind.is_ok_and(|k| k.scheme().is_none())
                {
                    self.notice = Some("A level keeps at least one plan of each kind.".into());
                } else {
                    self.view_draft = ViewDraft::default();
                    self.change("Delete View", |t| t.delete(view));
                }
            }
            M::ViewScale(view, scale) => {
                self.change("View Scale", |t| t.set_view_scale(view, scale));
            }
            M::ViewNorth(view, to_north) => {
                let Ok(mut settings) = self.doc.view_settings(view).map(|s| s.into_owned()) else {
                    return;
                };
                settings.to_north = to_north;
                self.notice = None;
                self.change("Way Up", |t| t.set_view_settings(view, settings));
                if self.notice.is_none() && to_north {
                    let why = match self.doc.survey().turn {
                        0.0 => {
                            "True north is up the plan already. Coordinates…, under Massing & \
                                Site, can say otherwise."
                        }
                        _ => {
                            "True north is up the page on sheets, in PDFs and in print. Here the \
                              plan stays as it is drawn."
                        }
                    };
                    self.notice = Some(why.into());
                }
            }
            M::SideScale(side, scale) => {
                self.change("View Scale", |t| t.set_side_scale(side, scale));
            }
            M::ViewColor(view, by) => {
                self.change("Colour Fill", |t| t.set_view_color(view, by));
            }
            M::ViewScheme(view, scheme) => {
                self.change("Colour Fill", |t| t.set_view_scheme(view, Some(scheme)));
            }
            M::ColorSchemes => {
                self.run(Command::Review(review::Page::ColorSchemes));
            }
            M::Done => {
                self.apply_drafts();
                self.stop_editing_type();
            }
        }
    }

    /// Sets a parameter on everything selected, as one undo step.
    fn set_all(&mut self, id: ParameterId, value: Value) {
        let selected = self.subject();
        let name = self.common.iter().find(|p| p.id == id);
        let name = format!("Change {}", name.map_or("", |p| &p.name));
        self.change(&name, |t| {
            let mut elements = selected.iter();
            elements.try_for_each(|e| t.set_parameter(*e, id, value.clone()))
        });
    }

    /// Applies each edited field as its own undo step.
    /// A name that none of some elements has: the one given, or that with a number.
    pub fn free_name(&self, name: &str, among: &[ElementId]) -> String {
        let taken: Vec<_> = among
            .iter()
            .filter_map(|id| self.doc.name(*id).ok())
            .collect();
        let numbered = (2..).map(|n| format!("{name} {n}"));
        let mut names = std::iter::once(name.to_string()).chain(numbered);
        let free = names.find(|n| !taken.contains(&n.as_str()));
        free.expect("there is always another number")
    }

    /// Has the array that is selected have as many in it as was typed.
    fn set_array_count(&mut self, typed: &str) {
        let first = self.view.selected.first();
        let group = first.and_then(|id| self.doc.group_of(*id));
        let Some(group) = group.filter(|g| !self.doc.array_of(*g).is_empty()) else {
            return;
        };
        let Ok(count) = typed.trim().parse::<u32>() else {
            self.notice = Some(format!("{typed:?} is not a number of copies"));
            return;
        };
        if count as usize == self.doc.array_of(group).len() {
            return;
        }
        let mut first = None;
        self.change("Number in Array", |t| {
            first = t.array_of(group).first().copied();
            t.set_array_count(group, count).map(drop)
        });
        // The one that was selected may have gone.
        if self.doc.group(group).is_err()
            && let Some(first) = first.and_then(|g| self.doc.group(g).ok())
        {
            self.view.selected = Arc::new(first.whole());
        }
    }

    /// Gives a view, sheet or schedule what was typed for one of the project's
    /// parameters, or nothing if that was cleared.
    fn type_own(&mut self, of: Listed, id: ParameterId, typed: &str) {
        let all = self.doc.own_parameters(of);
        let Some(parameter) = all.into_iter().find(|p| p.id == id) else {
            return;
        };
        let shown = properties::shown(&self.doc, parameter.value.as_ref());
        // What is shown may be rounded, and stays as it was if left alone.
        if typed.trim() == shown {
            return;
        }
        let value = match typed.trim().is_empty() {
            true => None,
            false => match properties::parse(parameter.data_type, typed) {
                Some(value) => Some(value),
                None => {
                    let name = parameter.name;
                    self.notice = Some(format!("{typed:?} is not a valid {name}"));
                    return;
                }
            },
        };
        self.set_own(of, id, value);
    }

    fn set_own(&mut self, of: Listed, id: ParameterId, value: Option<Value>) {
        let ParameterId::User(id) = id else {
            return;
        };
        let name = self.doc.name(id).unwrap_or_default().to_string();
        self.change(&format!("Change {name}"), |t| {
            t.set_own_value(of, id, value)
        });
        // Title blocks may say it.
        for sheet in self.sheets.values_mut() {
            sheet.stale = true;
        }
        self.sync_views();
    }

    /// Applies what has been typed about the active plan.
    fn apply_view_draft(&mut self) {
        let draft = std::mem::take(&mut self.view_draft);
        if let Some(typed) = draft.count {
            self.set_array_count(&typed);
        }
        if let Some((of, id, typed)) = draft.own {
            self.type_own(of, id, &typed);
        }
        let Some(view) = self.active_plan() else {
            return;
        };
        if let Some(name) = draft.name
            && self.doc.name(view) != Ok(name.trim())
        {
            self.change("Rename View", |t| t.rename(view, name.trim()));
        }
        if let Some(typed) = draft.cut
            && let Ok(mut settings) = self.doc.view_settings(view).map(|s| s.into_owned())
        {
            match tool_options::length_of(&typed) {
                Some(height) => {
                    settings.cut_height = Some(height);
                    self.change("Cut Height", |t| t.set_view_settings(view, settings));
                }
                None => self.notice = Some(format!("{typed:?} is not a height")),
            }
        }
    }

    pub fn apply_drafts(&mut self) {
        self.apply_view_draft();
        let texts = std::mem::take(&mut self.sheet_texts);
        if let Some(id) = self.sheet_in_hand().filter(|_| !texts.is_empty())
            && let Ok(current) = self.doc.sheet(id).cloned()
        {
            let (mut sheet, old) = (current.clone(), self.doc.project());
            let mut project = old.clone();
            let guide = self.doc.guide_of(&current);
            let typed = guide.as_ref().map(|g| sheet::guide_typed(g, &texts));
            sheet::apply_texts(&mut sheet, &mut project, texts);
            if sheet != current || project != old {
                self.change("Edit Sheet", |t| {
                    t.set_project(project)?;
                    t.set_sheet(id, sheet)
                });
                // Title blocks on every sheet name the project.
                for sheet in self.sheets.values_mut() {
                    sheet.stale = true;
                }
                self.sync_views();
            }
            match (guide, typed) {
                (Some(old), Some(Ok(new))) if old != new => {
                    self.change("Guide Grid", |t| t.set_guide(&old.name, Some(new)));
                }
                (_, Some(Err(problem))) => self.notice = Some(problem),
                _ => {}
            }
        }
        let texts = std::mem::take(&mut self.schedule_texts);
        if let Some(id) = self.editing_schedule
            && let Ok(current) = self.doc.schedule(id)
        {
            let mut schedule = current.clone();
            if let Err(problem) = schedule_options::apply_texts(&mut schedule, texts) {
                self.notice = Some(problem);
            } else if schedule != *current {
                schedule_options::settle(&self.doc, &mut schedule);
                self.change("Edit Schedule", |t| t.set_schedule(id, schedule));
            }
        }
        let typed = self.schedules.values_mut().find_map(|s| s.draft.take());
        if let Some(cell) = typed {
            self.apply_cell(cell);
        }
        if let (Some(id), Some(name)) = (self.editing_type, self.type_name.take())
            && self.doc.name(id) != Ok(&name)
        {
            self.change("Rename Type", |t| t.rename(id, name.trim()));
        }
        for (id, typed) in std::mem::take(&mut self.drafts) {
            let Some(parameter) = self.common.iter().find(|p| p.id == id).cloned() else {
                continue;
            };
            match properties::parse(parameter.data_type, &typed) {
                Some(value) if parameter.value.as_ref() == Some(&value) => {}
                Some(value) => self.set_all(id, value),
                // Values differed, and the field was left blank again.
                None if parameter.value.is_none() && typed.trim().is_empty() => {}
                None => {
                    let name = parameter.name;
                    self.notice = Some(format!("{typed:?} is not a valid {name}"));
                }
            }
        }
    }

    /// Sets what was typed in a schedule on the elements of its row.
    fn apply_cell(&mut self, cell: schedule::Draft) {
        let first = cell.elements.first();
        let current = first.and_then(|id| self.doc.parameter(*id, cell.parameter).ok());
        let Some(current) = current else {
            return;
        };
        match properties::parse(cell.kind, &cell.typed) {
            Some(value) => self.set_cell(&cell.elements, cell.parameter, &value),
            None => {
                let (typed, name) = (cell.typed, current.name);
                self.notice = Some(format!("{typed:?} is not a valid {name}"));
            }
        }
    }

    /// Changes a parameter of some elements or types, as a schedule shows it.
    fn set_cell(
        &mut self,
        holders: &[ElementId],
        parameter: paramaxis_core::ParameterId,
        value: &paramaxis_core::Value,
    ) {
        let current = holders.first();
        let Some(current) = current.and_then(|id| self.doc.parameter(*id, parameter).ok()) else {
            return;
        };
        let before = self.doc.undo_names().count();
        self.change(&format!("Change {}", current.name), |t| {
            let mut holders = holders.iter();
            holders.try_for_each(|id| t.set_parameter(*id, parameter, value.clone()))
        });
        // Changing a type reaches further than the row.
        let of_types = current.scope == paramaxis_core::ParameterScope::Type;
        if of_types && self.doc.undo_names().count() > before {
            let count = |id: &ElementId| self.doc.instances_of(*id).len();
            let count: usize = holders.iter().map(count).sum();
            let name = current.name;
            self.notice = Some(match count {
                0 | 1 => format!("{name} changed."),
                n => format!("{name} is the type's, so it changed for all {n} of that type."),
            });
        }
    }

    /// Runs one transaction, then refreshes what depends on the model.
    pub fn change<T>(
        &mut self,
        name: &str,
        edit: impl FnOnce(&mut paramaxis_core::Transaction<'_>) -> Result<T>,
    ) {
        match self.doc.transact(name, edit) {
            Ok(_) => self.model_changed(),
            Err(error) => self.notice = Some(format!("Not changed: {error}")),
        }
    }

    pub fn model_changed(&mut self) {
        self.follow_fade();
        self.follow_study();
        let changes = self.doc.take_changes();
        // Rearranging a sheet changes nothing that is drawn on it.
        let on_sheet = |id: &ElementId| {
            let side = self.doc.drafted_side(*id);
            matches!(side, Some(paramaxis_core::Side::Sheet(_)))
        };
        let only_sheets = changes
            .iter()
            .all(|id| self.doc.sheet(*id).is_ok() || on_sheet(id));
        let touched = self.model.update(&self.doc, Some(&changes));
        let plans = self.plans.keys();
        let mut wanted: BTreeSet<_> = plans.filter_map(|v| self.doc.moment_of(*v)).collect();
        let upright = self.upright_moments();
        self.moment_scenes.retain(|m, _| upright.contains(m));
        wanted.extend(upright);
        let listed = self.schedules.keys();
        let listed = listed.filter(|id| self.dock.is_visible(Panel::Schedule(**id)));
        wanted.extend(listed.filter_map(|id| self.doc.moment_listed(*id)));
        self.moments.retain(|moment, _| wanted.contains(moment));
        for moment in wanted {
            match self.moments.get_mut(&moment) {
                Some(model) => {
                    let touched = model.update(&self.doc, Some(&changes));
                    if let Some(scene) = self.moment_scenes.get_mut(&moment)
                        && (!touched.is_empty() || !scene.has_patterns_of(model))
                    {
                        *scene = Arc::new(scene.updated(model, &touched));
                    }
                }
                None => {
                    let model = BuildingModel::at(&self.doc, Some(moment.clone()));
                    self.moments.insert(moment, model);
                }
            }
        }
        if !touched.is_empty() || !self.scene.has_patterns_of(&self.model) {
            self.scene = Arc::new(self.scene.updated(&self.model, &touched));
        }
        self.refresh_partial();
        if self.fits_itself() {
            self.fit_scene();
        }
        self.dock.close_missing(&self.doc);
        self.plans.retain(|id, _| self.doc.view_kind(*id).is_ok());
        for (view, plan) in &mut self.plans {
            let model = model_in(&self.doc, &self.model, &self.moments, *view);
            plan.refresh(&self.doc, model);
        }
        let editing = self.editing_group.map(|(group, _)| group);
        if editing.is_some_and(|g| self.doc.group(g).is_err()) {
            self.editing_group = None;
        }
        let (doc, model) = (&self.doc, &self.model);
        let partial = &self.partial;
        self.elevations.retain(|source, e| {
            let model = partial.get(source).map_or(model, |(m, _)| m);
            e.refresh(doc, model)
        });
        for family in self.families.values_mut() {
            family.refresh(&self.doc);
        }
        for sheet in self.sheets.values_mut() {
            sheet.stale = true;
            sheet.outdated |= !only_sheets;
        }
        for schedule in self.schedules.values_mut() {
            schedule.stale = true;
            // Rows may have moved from under it.
            schedule.draft = None;
        }
        self.sync_views();
        let schedule = self.editing_schedule;
        if schedule.is_some_and(|id| self.doc.schedule(id).is_err()) {
            self.editing_schedule = None;
        }
        let gone = |id: &ElementId| self.doc.category(*id).is_err();
        if self.editing_type.as_ref().is_some_and(gone) {
            self.editing_type = None;
        }
        if self.view.selected.iter().any(gone) {
            let left = self.view.selected.iter().filter(|id| !gone(id));
            self.view.selected = Arc::new(left.copied().collect());
        }
        self.refresh_common();
    }

    /// What new elements become part of.
    fn place(&self) -> String {
        let option = self.doc.active_option();
        let option = option.and_then(|o| self.doc.name(o).ok());
        let option = option.unwrap_or("Main Model");
        let workset = self.doc.working_workset();
        match workset.and_then(|w| self.doc.name(w).ok()) {
            Some(workset) => {
                let all = self.doc.worksets().into_iter();
                match all.filter(|w| self.doc.is_closed(*w)).count() {
                    0 => format!("{option} · {workset}"),
                    n => format!("{option} · {workset} · {n} closed"),
                }
            }
            None => option.into(),
        }
    }

    /// Follows up a change of what is being worked on, which is no change to
    /// the project itself.
    fn place_changed(&mut self) {
        self.view.selected = Arc::default();
        self.model_changed();
        for plan in self.plans.values_mut() {
            plan.set_view(None);
        }
    }

    fn apply_names(&mut self) {
        let Some(dialog) = &mut self.manage else {
            return;
        };
        for (id, name) in std::mem::take(&mut dialog.names) {
            let name = name.trim();
            if !name.is_empty() && self.doc.name(id).is_ok_and(|n| n != name) {
                self.change("Rename", |t| t.rename(id, name));
            }
        }
    }

    fn update_layers(&mut self, message: layers::Message) {
        use layers::Message as M;
        let Some(mut dialog) = self.layers.take() else {
            return;
        };
        self.notice = None;
        match message {
            M::Close => return,
            M::Ok => match dialog.structure() {
                Ok(structure) => {
                    let id = dialog.type_id;
                    self.change("Layers", |t| t.set_structure(id, structure));
                    self.refresh_common();
                    if self.notice.is_none() {
                        return;
                    }
                }
                Err(error) => self.notice = Some(error.to_string()),
            },
            M::AddMaterial => {
                let name = dialog.material.trim().to_string();
                self.change("New Material", |t| t.add_material(&name));
                if self.notice.is_none() {
                    dialog.material.clear();
                }
            }
            other => dialog.update(other),
        }
        dialog.problem = self.notice.clone();
        self.layers = Some(dialog);
    }

    fn update_manage(&mut self, message: manage::Message) {
        use manage::Message as M;
        self.notice = None;
        if let M::Typed(id, name) = message {
            if let Some(dialog) = &mut self.manage {
                dialog.names.insert(id, name);
            }
            return;
        }
        // What was typed goes first, as a button may depend on it.
        self.apply_names();
        match message {
            M::Typed(..) | M::Submitted | M::Help => {}
            M::AddPhase(after) => {
                let name = self.free_name("Phase", &self.doc.phases());
                self.change("New Phase", |t| t.create_phase(&name, after));
            }
            M::Combine(phase, into) => {
                self.change("Combine Phases", |t| t.combine_phases(phase, into));
            }
            M::AddSet => {
                let name = self.free_name("Option Set", &self.doc.option_sets());
                self.change("New Option Set", |t| t.create_option_set(&name));
            }
            M::AddOption(set) => self.change("New Option", |t| t.create_option(set)),
            M::DuplicateOption(option) => {
                self.change("Duplicate Option", |t| t.duplicate_option(option));
            }
            M::MakePrimary(option) => self.change("Make Primary", |t| t.make_primary(option)),
            M::Edit(option) => {
                self.doc.set_active_option(option);
                self.place_changed();
            }
            M::Assign(option) => {
                let selected = self.view.selected.clone();
                self.change("Design Option", |t| t.assign_option(&selected, option));
            }
            M::Accept(set) => self.change("Accept Primary", |t| t.accept_primary(set)),
            M::Delete(id) => match self.doc.own_phase_filter(id) {
                Ok(_) => self.change("Delete Phase Filter", |t| t.delete(id)),
                Err(_) => self.change("Delete Option", |t| t.delete(id)),
            },
            M::Tab(tab) => {
                if let Some(dialog) = &mut self.manage {
                    dialog.tab = tab;
                }
            }
            M::NewFilter => {
                let own = self.doc.phase_filters().into_iter();
                let own = own.filter_map(|(f, _)| match f {
                    paramaxis_core::PhaseFilter::Own(id) => Some(id),
                    _ => None,
                });
                let name = self.free_name("Phase Filter", &own.collect::<Vec<_>>());
                let shows = paramaxis_core::PhaseFilter::ShowAll
                    .built_in()
                    .unwrap_or([paramaxis_core::Shown::Usual; 4]);
                self.change("New Phase Filter", |t| t.create_phase_filter(&name, shows));
            }
            M::FilterShows(id, status, shown) => {
                let Ok(mut filter) = self.doc.own_phase_filter(id).cloned() else {
                    return;
                };
                let at = paramaxis_core::PhaseStatus::ALL
                    .iter()
                    .position(|s| *s == status);
                filter.shows[at.unwrap_or(0)] = shown;
                self.change("Phase Filter", |t| t.set_phase_filter(id, filter));
            }
            M::StatusLooks(status, graphics) => {
                self.change("Phase Graphics", |t| {
                    t.set_status_graphics(status, graphics)
                });
            }
            M::Close => self.manage = None,
        }
    }

    /// Makes part of a building from every mass selected.
    fn build_from_mass(&mut self, category: Category) {
        let selected = self.view.selected.iter().copied();
        let is_mass = |id: &ElementId| self.doc.category(*id) == Ok(Category::Mass);
        let masses: Vec<_> = selected.filter(is_mass).collect();
        if masses.is_empty() {
            self.notice = Some("Select a mass first.".into());
            return;
        }
        // The type last used for each, or the first there is.
        let saved = match category {
            Category::Walls => Some(self.settings.wall_type),
            _ => self.sketch_settings.get(&category).map(|s| s.type_id),
        };
        let types = self.doc.types_in(category);
        let saved = saved.filter(|t| types.contains(t));
        let Some(kind) = saved.or(types.first().copied()) else {
            return;
        };
        let mut made = 0;
        self.change("From Mass", |t| {
            for mass in masses {
                made += match category {
                    Category::Walls => t.walls_from_mass(mass, kind)?.len(),
                    _ => t.slabs_from_mass(mass, kind)?.len(),
                };
            }
            Ok(())
        });
        if self.notice.is_none() {
            let name = category.name().to_lowercase();
            self.notice = Some(format!(
                "Made {made} {name}. Hide masses to see them alone."
            ));
        }
    }

    /// Feeds the devices selected from the one panel selected with them.
    fn make_circuit(&mut self) {
        let selected = self.view.selected.clone();
        let of = |id: &ElementId| self.doc.category(*id).ok();
        let panels = |id: &&ElementId| of(id) == Some(Category::ElectricalEquipment);
        let panel: Vec<_> = selected.iter().filter(panels).copied().collect();
        let devices: BTreeSet<_> = selected
            .iter()
            .filter(|id| of(id).is_some_and(Category::is_electrical) && !panels(id))
            .copied()
            .collect();
        let [panel] = panel[..] else {
            self.notice = Some("Select one distribution board and what it should feed.".into());
            return;
        };
        // Lights alone need less than sockets do.
        let lights = devices
            .iter()
            .all(|d| of(d) == Some(Category::LightingFixtures));
        let rating = if lights { 6.0 } else { 32.0 };
        self.change("Circuit", |t| t.create_circuit(panel, &devices, rating));
        if self.notice.is_none() {
            self.notice = Some(format!("Made a circuit of {} devices.", devices.len()));
        }
    }

    /// Adds the structure that follows from what is selected.
    fn support(&mut self, support: Support) {
        if self.blocked_by_sketch() {
            return;
        }
        let selected = self.view.selected.clone();
        let of = |category| self.doc.types_in(category);
        let connection = |wanted: ConnectionKind| {
            of(Category::Connections).into_iter().find(|t| {
                let kind = self.doc.structural_type(*t);
                matches!(kind, Some(StructuralType::Connection { kind, .. }) if kind == wanted)
            })
        };
        let strip = of(Category::Foundations).into_iter().find(|t| {
            matches!(
                self.doc.structural_type(*t),
                Some(StructuralType::Strip { .. })
            )
        });
        let plan = self.active_plan().and_then(|v| self.plans.get(&v));
        let level = plan.map(Plan::level).unwrap_or(self.doc.levels()[0]);
        let saved = |kind| -> ElementId {
            let saved = self.structure_settings.get(&kind).map(|s| s.type_id);
            saved.unwrap_or_else(|| kind.types(&self.doc)[0])
        };
        let (column, beam) = (saved(StructureKind::Column), saved(StructureKind::Beam));
        let bar = of(Category::Rebar)[0];
        let (end, base) = (
            connection(ConnectionKind::EndPlate),
            connection(ConnectionKind::BasePlate),
        );
        let category = |t: &Transaction<'_>, id: ElementId| t.category(id).ok();
        let (mut made, mut problem) = (0, None);
        // Whatever of the selection can take it does, and the rest is left.
        let mut attempt = |result: Result<ElementId>| match result {
            Ok(_) => made += 1,
            Err(error) => problem = Some(error.to_string()),
        };
        let name = match support {
            Support::ColumnsAtGrids => "Columns at Grids",
            Support::BeamsOnGrids => "Beams on Grids",
            Support::WallFootings => "Wall Footings",
            Support::Rebar => "Rebar",
            Support::Connections => "Connections",
        };
        let result = self.doc.transact(name, |t| {
            match support {
                Support::ColumnsAtGrids => {
                    let top = match next_level(t, level) {
                        Some(level) => TopConstraint::Level { level, offset: 0.0 },
                        None => TopConstraint::Unconnected { height: 3000.0 },
                    };
                    let posts = t.create_posts_at_grids(column, level, top, &selected)?;
                    posts.into_iter().for_each(|p| attempt(Ok(p)));
                }
                Support::BeamsOnGrids => {
                    let beams = t.create_beams_on_grids(beam, level, &selected)?;
                    beams.into_iter().for_each(|b| attempt(Ok(b)));
                }
                Support::WallFootings => {
                    for id in selected.iter() {
                        if let Some(strip) = strip
                            && category(t, *id) == Some(Category::Walls)
                        {
                            attempt(t.create_strip(strip, *id));
                        }
                    }
                }
                Support::Rebar => {
                    for id in selected.iter() {
                        // Found out at once, rather than spoiling the rest at the end.
                        let made = t.create_rebar(bar, *id, 200.0, 35.0);
                        let checked = made.and_then(|made| match t.component_as_built(made) {
                            Some(_) => Ok(made),
                            None => {
                                t.delete(made)?;
                                Err(paramaxis_core::Error::InvalidValue(format!(
                                    "element {id} cannot have bars: it has to be concrete, \
                                     level, and thick enough for them"
                                )))
                            }
                        });
                        attempt(checked);
                    }
                }
                Support::Connections => {
                    for id in selected.iter() {
                        match (category(t, *id), end, base) {
                            (Some(Category::StructuralFraming), Some(end), _) => {
                                attempt(t.create_connection(end, *id, 0));
                                attempt(t.create_connection(end, *id, 1));
                            }
                            (Some(Category::StructuralColumns), _, Some(base)) => {
                                attempt(t.create_connection(base, *id, 0));
                            }
                            _ => {}
                        }
                    }
                }
            }
            Ok(())
        });
        self.notice = Some(match (result, made, problem) {
            (Err(error), ..) => format!("Not changed: {error}"),
            (_, 0, Some(problem)) => format!("Nothing added: {problem}."),
            (_, 0, None) => match support {
                Support::ColumnsAtGrids | Support::BeamsOnGrids => {
                    "Select grid lines that cross first.".into()
                }
                Support::WallFootings => "Select walls first.".into(),
                Support::Connections => "Select beams or structural columns first.".into(),
                Support::Rebar => "Select something of concrete first.".into(),
            },
            (_, n, None) => format!("Added {n}."),
            (_, n, Some(problem)) => format!("Added {n}. One could not be: {problem}."),
        });
        if made > 0 {
            self.model_changed();
        }
    }

    /// Runs the commands for phases, groups and assemblies.
    fn organise(&mut self, command: Command) {
        if self.blocked_by_sketch() {
            return;
        }
        let selected = self.view.selected.clone();
        // Doors and windows come along with their walls.
        let alone: BTreeSet<_> = selected
            .iter()
            .copied()
            .filter(|id| !self.doc.host_of(*id).is_ok_and(|h| selected.contains(&h)))
            .collect();
        let groups: BTreeSet<_> = selected
            .iter()
            .filter_map(|i| self.doc.group_of(*i))
            .collect();
        match command {
            Command::Demolish => {
                let view = self.active_plan();
                let phase = view.and_then(|v| self.doc.phase_of(v));
                let Some(phase) = phase.or(self.doc.working_phase()) else {
                    return;
                };
                self.change("Demolish", |t| {
                    alone.iter().try_for_each(|id| {
                        let created = t.parameter(*id, BuiltIn::PhaseCreated)?.value;
                        match created {
                            Some(Value::Element(Some(created))) => {
                                t.set_phases(*id, created, Some(phase))
                            }
                            _ => Ok(()),
                        }
                    })
                });
            }
            Command::Group => {
                let name = self.free_name("Group", &self.doc.group_kinds());
                self.change("Create Group", |t| t.create_group(&name, &alone));
                if self.notice.is_none() {
                    self.notice = Some(format!("Made {name}. Place more from the list."));
                }
            }
            Command::EditGroup => match self.editing_group.take() {
                Some((group, first)) => self.finish_group(group, first),
                None => match groups.first() {
                    Some(group) if groups.len() == 1 => {
                        self.editing_group = Some((*group, self.doc.next_number()));
                        self.select(None);
                        self.notice = Some(
                            "Change the group, then press Finish group. What you add joins it."
                                .into(),
                        );
                    }
                    _ => self.notice = Some("Select one group to edit.".into()),
                },
            },
            Command::Ungroup => {
                self.editing_group = None;
                self.change("Ungroup", |t| groups.iter().try_for_each(|g| t.ungroup(*g)));
            }
            Command::Assemble => {
                let name = self.free_name("Assembly", &self.doc.assemblies());
                let mut made = None;
                self.change("Create Assembly", |t| {
                    let assembly = t.create_assembly(&name, &alone)?;
                    made = Some(t.create_assembly_views(assembly)?);
                    Ok(())
                });
                if let Some((_, sheet)) = made {
                    self.dock.open(Panel::Sheet(sheet));
                    self.active_sheet = Some(sheet);
                    self.sync_views();
                }
            }
            Command::CreateParts => {
                let mut made = vec![];
                self.change("Create Parts", |t| {
                    made = t.create_parts(&alone)?;
                    Ok(())
                });
                if !made.is_empty() {
                    self.set_selection(made.into_iter().collect());
                }
            }
            Command::MergeParts => {
                let mut left = None;
                self.change("Merge Parts", |t| {
                    left = Some(t.merge_parts(&alone)?);
                    Ok(())
                });
                if left.is_some() {
                    self.select(left);
                }
            }
            Command::ExcludeParts => {
                self.change("Exclude Parts", |t| t.exclude_parts(&alone, true));
            }
            Command::RestoreParts => {
                let hosts = alone
                    .iter()
                    .map(|id| self.doc.host_of_part(*id).unwrap_or(*id));
                let hosts: BTreeSet<_> = hosts.collect();
                let parts = hosts.iter().flat_map(|h| self.doc.parts_of(*h));
                let parts = parts.filter(|id| self.doc.is_excluded(*id)).collect();
                self.change("Restore Parts", |t| t.exclude_parts(&parts, false));
            }
            Command::PanelSchedule => {
                let mut made = vec![];
                self.change("Panel Schedule", |t| {
                    for id in selected.iter() {
                        made.push(t.create_panel_schedule(*id)?);
                    }
                    Ok(())
                });
                if let Some(last) = made.last() {
                    self.dock.open(Panel::Schedule(*last));
                    self.sync_views();
                }
            }
            Command::Disassemble => {
                let found = selected.iter().filter_map(|id| self.doc.assembly_of(*id));
                let found: BTreeSet<_> = found.collect();
                self.change("Disassemble", |t| {
                    found.iter().try_for_each(|a| t.disassemble(*a))
                });
            }
            _ => {}
        }
    }

    /// Brings the other copies of a group into line with one that was
    /// changed. Anything made since `first` becomes part of it.
    fn finish_group(&mut self, group: ElementId, first: u64) {
        let mut others = 0;
        self.change("Edit Group", |t| {
            let mut members = t.group(group)?.members().clone();
            members.extend(t.loose_since(first));
            t.set_group_members(group, &members)?;
            let written = t.group(group)?.written() | &t.writing_about(group, first, None);
            t.set_group_writing(group, &written)?;
            others = t.finish_group(group)?;
            Ok(())
        });
        if self.notice.is_none() {
            self.notice = Some(match others {
                0 => "Finished. There are no other copies.".into(),
                1 => "Finished, and changed the other copy to match.".into(),
                n => format!("Finished, and changed {n} other copies to match."),
            });
        }
    }

    /// Works out again what every view that leaves something out shows.
    pub fn refresh_partial(&mut self) {
        self.keep_moments();
        self.refresh_3d();
        self.partial.clear();
        for source in self.dock.open_elevations() {
            self.hide_on(source);
        }
    }

    fn hide_on(&mut self, source: Source) {
        if let Some(shown) = self.without(Panel::Elevation(source)) {
            self.partial.insert(source, shown);
        }
    }

    fn fit_scene(&mut self) {
        // Far from the origin, positions lose precision, so start from a nearer one.
        if self.view.scene.centre().length() > 1000.0 {
            self.scene = Arc::new(Scene::new(&self.model));
            self.moment_scenes.clear();
            self.refresh_partial();
        }
        self.fit_again();
    }

    fn status(&self) -> String {
        if let Some(notice) = &self.notice {
            return notice.clone();
        }
        if self.picking_plane {
            return "Click what to draw on: a level, grid, plane, wall, floor or model line."
                .into();
        }
        if let Some(prompt) = self.matching_prompt() {
            return prompt;
        }
        if self.choosing {
            return "Select what to change, then press Enter.".into();
        }
        if let Some(tool) = &self.tool {
            return tool.prompt().into();
        }
        let hovered = self.plans.values().find_map(Plan::hovered);
        hovered
            .and_then(|id| self.describe(id))
            .unwrap_or_else(|| "Ready".into())
    }

    /// Category, family and type, as shown while hovering.
    pub fn describe(&self, id: ElementId) -> Option<String> {
        let category = self.doc.category(id).ok()?.name();
        let family = self.doc.name(self.doc.family_of(id).ok()?).ok()?;
        let kind = self.doc.name(self.doc.type_of(id).ok()?).ok()?;
        Some(format!("{category} : {family} : {kind}"))
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let close = window::close_requests().map(|_| Message::File(files::Message::Close));
        let assistants = match self.assistant.on {
            true => Subscription::run(assistant::listening).map(Message::Assistant),
            false => Subscription::none(),
        };
        let walk = match self.walking.is_playing() {
            true => window::frames().map(|now| Message::Walk(walk::Message::Tick(now))),
            false => Subscription::none(),
        };
        let study = match self.studying.is_playing() {
            true => {
                window::frames().map(|now| Message::Study(crate::sun_study::Message::Tick(now)))
            }
            false => Subscription::none(),
        };
        let keys = event::listen_with(global_input);
        let recovery = match self.recovery.is_on() {
            true => Subscription::run(crate::recovery::ticking).map(Message::Recovery),
            false => Subscription::none(),
        };
        let given = Subscription::run(crate::given::files)
            .map(|path| Message::File(files::Message::Given(path)));
        let input = Subscription::batch([keys, close, assistants, walk, study, recovery, given]);
        if self.bench.is_some() {
            Subscription::batch([input, window::frames().map(Message::Frame)])
        } else {
            input
        }
    }

    /// What each tab of the ribbon holds. First is always the way back to
    /// selecting things, so it is in the same place whatever tab is open.
    pub fn panels(&self, tab: Tab) -> Vec<ribbon::Panel<'_, Message>> {
        let message = Message::Run(Command::Select);
        let modify = ribbon::Button::new(icons::SELECT, "Modify", Some(message))
            .keys(Command::Select.shortcut())
            .active(self.is_selecting())
            .choices(Message::Kinds(Some(Kinds::Switches)));
        let mut panels = vec![ribbon::Panel::new("Select", vec![modify], vec![])];
        panels.extend(self.own_panels(tab));
        panels
    }

    /// Whether a click selects things, rather than being for some tool.
    fn is_selecting(&self) -> bool {
        match &self.tool {
            Some(Tool::Sketch(sketch)) => sketch.mode() == paramaxis_tools::SketchMode::Select,
            tool => tool.is_none() && !self.picking_plane && self.matching.is_none(),
        }
    }

    fn own_panels(&self, tab: Tab) -> Vec<ribbon::Panel<'_, Message>> {
        use icons as i;
        use ribbon::{Button as B, Panel as P};
        let any = !self.view.selected.is_empty();
        let press = |art, label: &str, message: Option<Message>| B::new(art, label, message);
        let run = |art, label: &str, command: Command| {
            B::new(art, label, Some(Message::Run(command))).keys(command.shortcut())
        };
        // Those that need something to be selected first.
        let on_selection = |art, label: &str, command: Command| {
            B::new(art, label, any.then_some(Message::Run(command))).keys(command.shortcut())
        };
        let open = |art, label: &str, page| run(art, label, Command::Review(page));
        let slab = |art, label: &str, category| run(art, label, Command::Slab(category));
        let placing = |c| matches!(&self.tool, Some(Tool::Opening(tool)) if tool.category == c);
        let climb = |art, label: &str, category| {
            let active = matches!(&self.tool, Some(Tool::Stair(t))
                if self.doc.category(t.settings.type_id) == Ok(category));
            run(art, label, Command::Stair(category)).active(active)
        };
        let line = |art, label: &str, kind| {
            let active = matches!(&self.tool, Some(Tool::Line(tool)) if tool.kind == kind);
            run(art, label, Command::Line(kind)).active(active)
        };
        let draft = |art, label: &str, kind| {
            let active = matches!(&self.tool, Some(Tool::Draft(t, _)) if t.kind == kind);
            run(art, label, Command::Draft(kind)).active(active)
        };
        let structure = |art, label: &str, kind| {
            let active = matches!(&self.tool, Some(Tool::Structure(t)) if t.kind == kind);
            run(art, label, Command::Structure(kind)).active(active)
        };
        let service = |art, label: &str, kind| {
            let active = matches!(&self.tool, Some(Tool::Run(t)) if t.kind == kind);
            run(art, label, Command::Services(kind)).active(active)
        };
        let site = |art, label: &str, kind| {
            let active = matches!(&self.tool, Some(Tool::Site(t)) if t.kind == kind);
            run(art, label, Command::Site(kind)).active(active)
        };
        let component = |art, label: &str| {
            let active = matches!(self.tool, Some(Tool::Component(_)));
            run(art, label, Command::Component).active(active)
        };
        let datum = || {
            P::new(
                "Datum",
                vec![],
                vec![
                    run(i::LEVEL, "Level", Command::Level)
                        .active(matches!(self.tool, Some(Tool::Level(_)))),
                    line(i::GRID, "Grid", LineKind::Grid),
                    line(i::REFERENCE_PLANE, "Ref plane", LineKind::Plane),
                ],
            )
        };
        let work_plane = || {
            P::new(
                "Work Plane",
                vec![],
                vec![
                    open(i::WORK_PLANE, "Set…", review::Page::WorkPlane),
                    run(i::PLANE_GRID, "Show", Command::ShowPlane).active(self.show_plane),
                    run(i::PLANE_VIEWER, "Viewer", Command::Viewer)
                        .active(self.dock.is_visible(Panel::Elevation(Source::WorkPlane))),
                ],
            )
        };
        let exchange =
            |art, label: &str, message| B::new(art, label, Some(Message::Exchange(message)));
        match tab {
            Tab::Architecture => vec![
                P::new(
                    "Build",
                    vec![
                        run(i::WALL, "Wall", Command::Wall)
                            .active(matches!(self.tool, Some(Tool::Wall(_))))
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Walls)))),
                        run(i::DOOR, "Door", Command::Opening(Category::Doors))
                            .active(placing(Category::Doors))
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Doors)))),
                        run(i::WINDOW, "Window", Command::Opening(Category::Windows))
                            .active(placing(Category::Windows))
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Windows)))),
                        component(i::COMPONENT, "Component")
                            .choices(Message::Kinds(Some(Kinds::Components))),
                        slab(i::FLOOR, "Floor", Category::Floors)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Floors)))),
                        slab(i::ROOF, "Roof", Category::Roofs)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Roofs)))),
                    ],
                    vec![
                        draft(i::VAULT, "Extruded roof", DraftKind::Roof),
                        slab(i::CEILING, "Ceiling", Category::Ceilings)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Ceilings)))),
                        slab(i::SOFFIT, "Soffit", Category::Soffits)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Soffits)))),
                    ],
                ),
                P::new(
                    "Circulation",
                    vec![
                        climb(i::STAIR, "Stair", Category::Stairs)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Stairs)))),
                    ],
                    vec![
                        climb(i::RAMP, "Ramp", Category::Ramps)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Ramps)))),
                        run(i::RAILING, "Railing", Command::Railing)
                            .active(matches!(self.tool, Some(Tool::Railing(_)))),
                        run(i::CURTAIN, "Curtain", Command::Curtain)
                            .active(matches!(self.tool, Some(Tool::Curtain(_)))),
                    ],
                ),
                P::new(
                    "Opening",
                    vec![],
                    vec![
                        run(i::OPENING, "Opening", Command::Hole)
                            .active(matches!(self.tool, Some(Tool::Hole(..)))),
                        slab(i::SHAFT, "Shaft", Category::Shafts),
                        run(i::SLAB_OPENING, "In a slab", Command::Through)
                            .active(matches!(self.tool, Some(Tool::Through(p)) if !p.dormer)),
                        run(i::DORMER, "Dormer", Command::Dormer)
                            .active(matches!(self.tool, Some(Tool::Through(p)) if p.dormer)),
                    ],
                ),
                P::new(
                    "Model",
                    vec![],
                    vec![
                        run(i::MODEL_LINE, "Model line", Command::ModelLine)
                            .active(matches!(self.tool, Some(Tool::ModelLine(_)))),
                        open(i::MODEL_TEXT, "Model text", review::Page::ModelText)
                            .active(matches!(self.tool, Some(Tool::Text(_)))),
                    ],
                ),
                P::new(
                    "Room & Area",
                    vec![
                        run(i::ROOM, "Room or area", Command::Room)
                            .active(matches!(self.tool, Some(Tool::Room(_)))),
                    ],
                    vec![
                        line(i::BOUNDARY, "Boundary line", LineKind::Separator),
                        run(i::FILL_ROOMS, "Fill every space", Command::AllRooms),
                        open(i::ROOM, "Measuring…", review::Page::Measuring),
                    ],
                ),
                datum(),
                work_plane(),
            ],
            Tab::Structure => vec![
                P::new(
                    "Structure",
                    vec![
                        structure(i::BEAM, "Beam", StructureKind::Beam)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::StructuralFraming)))),
                        structure(i::COLUMN, "Column", StructureKind::Column)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::StructuralColumns)))),
                        structure(i::TRUSS, "Truss", StructureKind::Truss)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Trusses)))),
                    ],
                    vec![
                        structure(i::BRACE, "Brace", StructureKind::Brace)
                            .choices(Message::Kinds(Some(Kinds::Structure(StructureKind::Brace)))),
                        structure(i::BEAM_SYSTEM, "Beam system", StructureKind::System).choices(
                            Message::Kinds(Some(Kinds::Structure(StructureKind::System))),
                        ),
                    ],
                ),
                P::new(
                    "Foundation",
                    vec![
                        structure(i::FOOTING, "Footing", StructureKind::Footing)
                            .choices(Message::Kinds(Some(Kinds::Of(Category::Foundations)))),
                    ],
                    vec![on_selection(
                        i::WALL_FOOTING,
                        "Wall footings",
                        Command::Support(Support::WallFootings),
                    )],
                ),
                P::new(
                    "On Grids",
                    vec![],
                    vec![
                        on_selection(
                            i::COLUMNS_AT_GRIDS,
                            "Columns at grids",
                            Command::Support(Support::ColumnsAtGrids),
                        ),
                        on_selection(
                            i::BEAMS_ON_GRIDS,
                            "Beams on grids",
                            Command::Support(Support::BeamsOnGrids),
                        ),
                    ],
                ),
                P::new(
                    "Reinforcement & Steel",
                    vec![
                        on_selection(i::REBAR, "Rebar", Command::Support(Support::Rebar)),
                        on_selection(
                            i::CONNECTION,
                            "Connections",
                            Command::Support(Support::Connections),
                        ),
                    ],
                    vec![],
                ),
                datum(),
                work_plane(),
            ],
            Tab::Systems => vec![
                P::new(
                    "Ducts",
                    vec![
                        service(i::DUCT, "Duct", RunKind::Duct),
                        service(i::ROUND_DUCT, "Round duct", RunKind::RoundDuct),
                    ],
                    vec![],
                ),
                P::new(
                    "Plumbing",
                    vec![service(i::PIPE, "Pipe", RunKind::Pipe)],
                    vec![],
                ),
                P::new(
                    "Electrical",
                    vec![
                        service(i::TRAY, "Cable tray", RunKind::CableTray),
                        service(i::CONDUIT, "Conduit", RunKind::Conduit),
                        on_selection(i::CIRCUIT, "Circuit", Command::Circuit),
                    ],
                    vec![],
                ),
                P::new(
                    "Equipment",
                    vec![component(i::EQUIPMENT, "Equipment")],
                    vec![on_selection(
                        i::CONNECTED,
                        "Select connected",
                        Command::Connected,
                    )],
                ),
            ],
            Tab::Insert => vec![
                P::new(
                    "Link",
                    vec![open(i::LINK, "Links…", review::Page::Links)],
                    vec![],
                ),
                P::new(
                    "Import",
                    vec![exchange(
                        i::IMPORT,
                        "Import CAD…",
                        exchange::Message::ImportCad,
                    )],
                    vec![
                        exchange(
                            i::SURVEY,
                            "Ground from survey…",
                            exchange::Message::ImportSurvey,
                        ),
                        B::new(
                            i::LEGEND,
                            "Views from file…",
                            Some(Message::Review(review::Message::Bring(
                                crate::bring::Message::File,
                            ))),
                        ),
                        B::new(
                            i::GROUP,
                            "Load group…",
                            Some(Message::GroupFile(crate::group_files::Message::Load)),
                        ),
                    ],
                ),
                P::new(
                    "Export",
                    vec![exchange(
                        i::EXPORT,
                        "Export IFC…",
                        exchange::Message::ExportIfc,
                    )],
                    vec![
                        exchange(
                            i::PLAN,
                            "View to DWG…",
                            exchange::Message::ExportView(CadFormat::Dwg),
                        ),
                        exchange(
                            i::PLAN,
                            "View to DXF…",
                            exchange::Message::ExportView(CadFormat::Dxf),
                        ),
                        B::new(
                            i::LAYERS,
                            "DWG/DXF setups…",
                            Some(Message::Run(Command::Review(review::Page::CadSetups))),
                        ),
                        B::new(
                            i::GROUP,
                            "Save group…",
                            any.then_some(Message::GroupFile(crate::group_files::Message::Save)),
                        ),
                    ],
                ),
            ],
            Tab::Annotate => vec![
                P::new(
                    "Dimension",
                    vec![
                        run(i::DIMENSION, "Dimension", Command::Dimension)
                            .active(matches!(self.tool, Some(Tool::Dimension(_)))),
                    ],
                    vec![
                        draft(i::ANGLE, "Angle", DraftKind::Angle),
                        draft(i::RADIUS, "Radius", DraftKind::Radius),
                        draft(i::DIAMETER, "Diameter", DraftKind::Diameter),
                        draft(i::ARC_LENGTH, "Arc length", DraftKind::ArcLength),
                        draft(i::SPOT, "Spot height", DraftKind::Spot),
                        draft(i::COORDINATES, "Spot coordinates", DraftKind::Coordinates),
                        draft(i::SLOPE, "Spot slope", DraftKind::Slope),
                        draft(i::NORTH, "North arrow", DraftKind::North),
                        draft(i::SCALE_BAR, "Scale bar", DraftKind::ScaleBar),
                    ],
                ),
                P::new(
                    "Detail",
                    vec![
                        draft(i::DETAIL_LINE, "Detail line", DraftKind::Line),
                        draft(i::DETAIL_ITEM, "Detail item", DraftKind::Item),
                    ],
                    vec![
                        draft(i::SYMBOL, "Symbol", DraftKind::Sign),
                        draft(i::INSULATION, "Insulation", DraftKind::Insulation),
                        draft(i::LEGEND, "Legend component", DraftKind::Symbol),
                        draft(i::REGION, "Hatched region", DraftKind::Region),
                        draft(i::MASK, "Masking region", DraftKind::Mask),
                        draft(i::CLOUD, "Revision cloud", DraftKind::Cloud),
                    ],
                ),
                P::new(
                    "Text",
                    vec![
                        run(i::TEXT, "Text", Command::Note)
                            .active(matches!(self.tool, Some(Tool::Note(_)))),
                    ],
                    vec![
                        draft(i::KEYNOTE, "Keynote", DraftKind::Keynote),
                        run(i::FIND, "Find/Replace", Command::FindText)
                            .active(self.dock.is_open(Panel::Find)),
                        run(i::SPELLING, "Spelling", Command::Spelling)
                            .active(self.dock.is_open(Panel::Spelling)),
                    ],
                ),
                P::new(
                    "Tag",
                    vec![
                        run(i::TAG, "Tag", Command::Tag)
                            .active(matches!(&self.tool, Some(Tool::Tag(t)) if !t.rooms)),
                    ],
                    vec![
                        run(i::TAG_ALL, "Tag all…", Command::TagAll),
                        run(i::TAGS_APART, "Arrange tags", Command::TagsApart),
                        draft(i::MATERIAL_TAG, "Material tag", DraftKind::Material),
                        draft(i::STEPS, "Tread numbers", DraftKind::Steps),
                        draft(i::WAY, "Span or way up", DraftKind::Way),
                        run(i::ROOM, "Tag room", Command::TagRoom)
                            .active(matches!(&self.tool, Some(Tool::Tag(t)) if t.rooms)),
                    ],
                ),
            ],
            Tab::Analyse => vec![
                P::new(
                    "Checks",
                    vec![
                        open(i::CLASH, "Clashes…", review::Page::Clashes),
                        open(i::CHECKS, "Services…", review::Page::Faults),
                        site(i::TRAVEL, "Path of travel", SiteKind::Travel),
                    ],
                    vec![],
                ),
                P::new(
                    "Systems",
                    vec![
                        open(i::FLOW, "Flow and pressure…", review::Page::Flows),
                        open(i::PANEL, "Panels…", review::Page::Panels),
                    ],
                    vec![on_selection(
                        i::SCHEDULE,
                        "Panel schedule",
                        Command::PanelSchedule,
                    )],
                ),
                P::new(
                    "Energy",
                    vec![
                        open(i::HEAT, "Heating and cooling…", review::Page::Loads),
                        open(i::SUN, "Energy model…", review::Page::Energy),
                    ],
                    vec![],
                ),
                P::new(
                    "Structure",
                    vec![open(i::FRAME, "Structure…", review::Page::Frame)],
                    vec![open(i::SCHEDULE, "Column schedule…", review::Page::Columns)],
                ),
            ],
            Tab::Site => {
                let hidden = self.doc.masses_hidden();
                let show = if hidden { "Show masses" } else { "Hide masses" };
                let two = self.view.selected.len() == 2;
                let compare = two.then_some(Message::Run(Command::CutAndFill));
                vec![
                    P::new(
                        "Mass",
                        vec![site(i::MASS, "Mass", SiteKind::Mass)],
                        vec![run(i::EYE, show, Command::ShowMasses)],
                    ),
                    P::new(
                        "Model by Mass",
                        vec![],
                        vec![
                            on_selection(
                                i::FLOOR,
                                "Floors from mass",
                                Command::FromMass(Category::Floors),
                            ),
                            on_selection(i::ROOF, "Roof", Command::FromMass(Category::Roofs)),
                            on_selection(i::WALL, "Walls", Command::FromMass(Category::Walls)),
                        ],
                    ),
                    P::new(
                        "Ground",
                        vec![
                            site(i::GROUND, "Ground", SiteKind::Ground),
                            component(i::TREE, "Site component"),
                        ],
                        vec![
                            site(i::SPOT, "Spot height", SiteKind::Spot),
                            site(i::GROUND_AREA, "Ground area", SiteKind::Area),
                            site(i::CONTOURS, "Label contours", SiteKind::Labels),
                            exchange(
                                i::SURVEY,
                                "Ground from survey…",
                                exchange::Message::ImportSurvey,
                            ),
                            press(i::CUT_FILL, "Cut and fill", compare),
                        ],
                    ),
                    P::new(
                        "Property",
                        vec![site(i::PROPERTY, "Property line", SiteKind::Property)],
                        vec![
                            open(i::BEARINGS, "From bearings…", review::Page::Bearings),
                            open(i::WORLD, "Coordinates…", review::Page::Coordinates),
                        ],
                    ),
                ]
            }
            Tab::Collaborate => vec![
                P::new(
                    "Worksharing",
                    vec![open(i::SHARE, "Worksharing…", review::Page::Worksets)],
                    vec![],
                ),
                P::new(
                    "Coordinate",
                    vec![
                        open(i::LINK, "Links…", review::Page::Links),
                        open(i::CLASH, "Clashes…", review::Page::Clashes),
                    ],
                    vec![],
                ),
                P::new(
                    "Assistant",
                    vec![
                        press(
                            i::ASSISTANT,
                            "Assistant",
                            Some(Message::Assistant(assistant::Message::Toggle)),
                        )
                        .active(self.assistant.on),
                    ],
                    vec![],
                ),
            ],
            Tab::View => {
                let palette = |art, label: &str, panel| {
                    run(art, label, Command::Toggle(panel)).active(self.dock.is_open(panel))
                };
                let sheet = Message::Browser(browser::Message::NewSheet);
                let another = Message::Browser(browser::Message::New3d);
                let drafting = Message::Browser(browser::Message::NewDrafting);
                let legend = Message::Browser(browser::Message::NewLegend);
                let eye = |kind| matches!(&self.tool, Some(Tool::Eye(tool)) if tool.kind == kind);
                vec![
                    P::new(
                        "Graphics",
                        vec![run(i::EYE, "Visibility…", Command::Visibility)],
                        vec![
                            open(i::LAYERS, "What views show…", review::Page::Shown),
                            open(i::TEMPLATE, "View templates…", review::Page::Templates),
                            press(i::THEME, "Dark theme", Some(Message::Theme)).active(self.dark),
                            open(i::SUNSHINE, "Sun settings…", review::Page::Sun),
                            open(
                                i::COLOR_SCHEMES,
                                "Colour schemes…",
                                review::Page::ColorSchemes,
                            ),
                            open(i::SECTION_BOX, "Section box size…", review::Page::BoxSize),
                        ],
                    ),
                    P::new(
                        "Create",
                        vec![
                            line(i::SECTION, "Section", LineKind::Section),
                            run(i::DOOR_FRONT, "Elevation", Command::Eye(EyeKind::Elevation))
                                .active(eye(EyeKind::Elevation)),
                            draft(i::CALLOUT, "Callout", DraftKind::Callout),
                            press(i::DETAIL_LINE, "Drafting view", Some(drafting)),
                            press(i::LEGEND, "Legend", Some(legend)),
                            press(i::MODEL, "3D view", Some(another)),
                            run(i::CAMERA, "Camera", Command::Eye(EyeKind::Camera))
                                .active(eye(EyeKind::Camera)),
                            run(i::WALK, "Walkthrough", Command::Eye(EyeKind::Walk))
                                .active(eye(EyeKind::Walk)),
                        ],
                        vec![
                            draft(i::CROP, "Crop view", DraftKind::Crop),
                            draft(i::CROP_SHAPE, "Crop to a shape", DraftKind::CropShape),
                            draft(i::SCOPE_BOX, "Scope box", DraftKind::ScopeBox),
                        ],
                    ),
                    P::new(
                        "Sheets",
                        vec![press(i::SHEET, "New sheet", Some(sheet))],
                        vec![
                            open(i::CLOUD, "Revisions…", review::Page::Revisions),
                            draft(i::MATCHLINE, "Matchline", DraftKind::Matchline),
                            draft(i::REFERENCE, "View reference", DraftKind::Reference),
                        ],
                    ),
                    P::new(
                        "Windows",
                        vec![
                            palette(i::MODEL, "3D", Panel::View),
                            run(i::BESIDE, "Side by side", Command::Beside),
                        ],
                        vec![
                            run(i::TILES, "Tile views", Command::Tile),
                            run(i::TABS, "Tab views", Command::TabViews),
                            run(i::CLOSE_BEHIND, "Close hidden views", Command::CloseBehind),
                            palette(i::PALETTE, "Properties", Panel::Properties),
                            palette(i::SCHEDULE, "Project Browser", Panel::Browser),
                            palette(i::HISTORY, "History", Panel::History),
                            open(i::FILTER, "Sort browser…", review::Page::Browsing),
                        ],
                    ),
                    P::new(
                        "User Interface",
                        vec![open(
                            i::KEYS,
                            "Keyboard shortcuts…",
                            review::Page::Shortcuts,
                        )],
                        vec![],
                    ),
                ]
            }
            Tab::Manage => {
                let editing = self.editing_group.is_some();
                let kinds = self.doc.group_kinds().into_iter();
                let kinds: Vec<_> = kinds
                    .map(|id| properties::Choice {
                        id: Some(id),
                        name: self.doc.name(id).unwrap_or_default().into(),
                    })
                    .collect();
                let place = pick_list(kinds, None::<properties::Choice>, |c| {
                    Message::PlaceGroup(c.id.expect("a group always has an id"))
                })
                .placeholder("Place group…")
                .text_size(11)
                .padding([3, 7]);
                let finish = if editing {
                    "Finish group"
                } else {
                    "Edit group"
                };
                let edit = (editing || any).then_some(Message::Run(Command::EditGroup));
                let mut groups = P::new(
                    "Groups",
                    vec![on_selection(i::GROUP, "Group", Command::Group)],
                    vec![
                        press(i::EDIT, finish, edit).active(editing),
                        on_selection(i::UNGROUP, "Ungroup", Command::Ungroup),
                    ],
                );
                groups.more = Some(place.into());
                vec![
                    P::new(
                        "Settings",
                        vec![
                            open(i::MATERIALS, "Materials…", review::Page::Materials),
                            open(i::PURGE, "Purge…", review::Page::Purge),
                        ],
                        vec![
                            open(i::PATTERNS, "Patterns…", review::Page::Patterns),
                            open(i::EYE, "Object styles…", review::Page::Styles),
                            open(i::LAYERS, "Project parameters…", review::Page::Parameters),
                            open(i::LAYERS, "Global parameters…", review::Page::Globals),
                            open(i::LAYERS, "Detail levels…", review::Page::Detail),
                            open(i::LAYERS, "Halftone / Underlay…", review::Page::Underlay),
                            B::new(
                                i::IMPORT,
                                "Project standards…",
                                Some(Message::Review(review::Message::Standards(
                                    crate::standards::Message::File,
                                ))),
                            ),
                            open(i::PATTERNS, "Line patterns…", review::Page::LinePatterns),
                            open(i::LAYERS, "Line weights…", review::Page::LineWeights),
                        ],
                    ),
                    P::new(
                        "Phasing and Options",
                        vec![
                            run(i::PHASES, "Phases…", Command::Manage(manage::Page::Phases)),
                            run(
                                i::OPTIONS,
                                "Design options…",
                                Command::Manage(manage::Page::Options),
                            ),
                        ],
                        vec![on_selection(i::DEMOLISH, "Demolish", Command::Demolish)],
                    ),
                    groups,
                    P::new(
                        "Assemblies",
                        vec![],
                        vec![
                            on_selection(i::ASSEMBLY, "Assembly", Command::Assemble),
                            on_selection(i::DISASSEMBLE, "Disassemble", Command::Disassemble),
                        ],
                    ),
                ]
            }
            Tab::Modify => self.modify_panels(),
        }
    }

    /// The tools that change things, and those for what is selected.
    fn modify_panels(&self) -> Vec<ribbon::Panel<'_, Message>> {
        use icons as i;
        use ribbon::{Button as B, Panel as P};
        let doing = match &self.tool {
            Some(Tool::Modify(tool)) => Some(tool.op),
            _ => None,
        };
        let op = |op: Op| {
            let (art, label) = match op {
                Op::Move => (i::MOVE, "Move"),
                Op::Copy => (i::COPY, "Copy"),
                Op::Rotate => (i::ROTATE, "Rotate"),
                Op::MirrorPick => (i::MIRROR, "Mirror"),
                Op::MirrorDraw => (i::MIRROR_LINE, "Mirror line"),
                Op::Offset => (i::OFFSET, "Offset"),
                Op::Align => (i::ALIGN, "Align"),
                Op::TrimCorner => (i::CORNER, "Corner"),
                Op::TrimSingle => (i::TRIM, "Trim"),
                Op::TrimMultiple => (i::TRIM_MANY, "Trim many"),
                Op::Split => (i::SPLIT, "Split"),
                Op::Fillet => (i::FILLET, "Fillet"),
                Op::Array => (i::ARRAY, "Array"),
                Op::Scale => (i::SCALE, "Scale"),
            };
            let command = Command::Modify(op);
            B::new(art, label, Some(Message::Run(command)))
                .keys(command.shortcut())
                .active(doing == Some(op))
        };
        let selected = &self.view.selected;
        let any = !selected.is_empty();
        let on_selection = |art, label: &str, command: Command| {
            B::new(art, label, any.then_some(Message::Run(command))).keys(command.shortcut())
        };
        let copied = self.has_copied();
        let keys = |key: &str| format!("{}{key}", held_key());
        let paste =
            |art, label: &str, command| B::new(art, label, copied.then_some(Message::Run(command)));
        let levels = Command::Review(review::Page::Paste);
        let is_measuring =
            matches!(&self.tool, Some(Tool::Draft(t, _)) if t.kind == DraftKind::Measure);
        let mut panels = vec![
            P::new(
                "Clipboard",
                vec![
                    paste(i::PASTE, "Paste", Command::Paste)
                        .keys(keys("V"))
                        .active(matches!(self.tool, Some(Tool::Paste(_)))),
                ],
                vec![
                    on_selection(i::CUT, "Cut", Command::Cut).keys(keys("X")),
                    on_selection(i::CLIP, "Copy to clipboard", Command::Clip).keys(keys("C")),
                    paste(i::PASTE_IN_PLACE, "Paste in place", Command::PasteInPlace).keys(keys(
                        if cfg!(target_os = "macos") {
                            "⇧V"
                        } else {
                            "Shift+V"
                        },
                    )),
                    paste(i::PASTE_ON_LEVELS, "Paste on levels…", levels),
                    B::new(
                        i::MATCH,
                        "Match type",
                        Some(Message::Run(Command::MatchType)),
                    )
                    .keys(Command::MatchType.shortcut())
                    .active(self.matching.is_some()),
                ],
            ),
            P::new(
                "Modify",
                vec![op(Op::Move), op(Op::Copy), op(Op::Rotate), op(Op::Align)],
                vec![
                    op(Op::MirrorPick),
                    op(Op::MirrorDraw),
                    op(Op::Offset),
                    op(Op::TrimCorner),
                    op(Op::TrimSingle),
                    op(Op::TrimMultiple),
                    op(Op::Split),
                    op(Op::Fillet),
                    op(Op::Array),
                    op(Op::Scale),
                    B::new(
                        i::JOINS,
                        "Wall joins",
                        Some(Message::Run(Command::WallJoins)),
                    )
                    .active(matches!(self.tool, Some(Tool::Join(_)))),
                    B::new(
                        i::LINEWORK,
                        "Linework",
                        Some(Message::Run(Command::Linework)),
                    )
                    .active(matches!(self.tool, Some(Tool::Linework(_)))),
                ],
            ),
            P::new(
                "Selection",
                vec![on_selection(i::DELETE, "Delete", Command::Delete)],
                vec![
                    on_selection(i::SIMILAR, "Create similar", Command::CreateSimilar),
                    on_selection(i::FLIP, "Flip", Command::Flip),
                    on_selection(i::PIN, "Pin", Command::Pin(true)),
                    on_selection(i::FILTER, "Filter…", Command::Filter),
                    on_selection(i::EYE, "Hide in view", Command::HideSelection(true)),
                    B::new(
                        i::MEASURE,
                        "Measure",
                        Some(Message::Run(Command::Draft(DraftKind::Measure))),
                    )
                    .active(is_measuring),
                ],
            ),
        ];
        let mut own = vec![];
        let all = |test: &dyn Fn(Category) -> bool| {
            let mut kinds = selected.iter().map(|id| self.doc.category(*id));
            any && kinds.all(|c| c.is_ok_and(test))
        };
        let about = |message| Some(Message::Properties(message));
        let press = |art, label, command| B::new(art, label, Some(Message::Run(command)));
        if all(&|c| c == Category::Walls || c.is_slab()) {
            own.push(press(i::PARTS, "Create parts", Command::CreateParts));
        }
        if all(&|c| c == Category::Parts) {
            let divide = Command::Line(LineKind::Divider);
            own.push(press(i::DIVIDE, "Divide parts", divide));
            own.push(press(i::MERGE, "Merge parts", Command::MergeParts));
            own.push(press(i::EXCLUDE, "Exclude parts", Command::ExcludeParts));
            own.push(press(i::PARTS, "Restore parts", Command::RestoreParts));
        }
        if all(&|c| c == Category::Walls) {
            let attach = |on| about(properties::Message::AttachTop(on));
            own.push(B::new(i::ATTACH, "Attach top", attach(true)));
            own.push(B::new(i::DETACH, "Detach top", attach(false)));
        }
        if let (1, Some(first)) = (selected.len(), selected.first()) {
            if Sketch::can_edit(&self.doc, *first) {
                let edit = about(properties::Message::EditBoundary(*first));
                own.push(B::new(
                    i::EDIT,
                    properties::edit_label(&self.doc, *first),
                    edit,
                ));
            }
            if self.doc.has_wall_profile(*first) {
                let reset = about(properties::Message::ResetProfile(*first));
                own.push(B::new(i::EDIT, "Reset profile", reset));
            }
            if self.doc.stair_goes_on_to(*first).is_ok() {
                let edit = about(properties::Message::RedrawStair(*first));
                own.push(B::new(i::EDIT, "Redraw", edit));
            }
            if self.doc.property_sides(*first).is_ok() {
                let table = Command::Review(review::Page::Bearings);
                own.push(press(i::BEARINGS, "Distances and bearings…", table));
            }
            if self.doc.model_text(*first).is_ok() {
                let edit = Command::Review(review::Page::ModelText);
                own.push(press(i::EDIT, "Edit text…", edit));
            }
            if self.doc.note(*first).is_ok() {
                let edit = Command::Review(review::Page::Note);
                own.push(press(i::EDIT, "Edit text…", edit));
            }
            let family = self.doc.family_of(*first).ok();
            let loaded = self.doc.loaded_families();
            if let Some(family) = family.filter(|f| loaded.iter().any(|(id, _)| id == f)) {
                let edit = about(properties::Message::EditFamily(family));
                own.push(B::new(i::EDIT, "Edit family", edit));
            }
            if let Ok(kind) = self.doc.type_of(*first)
                && layers::has_layers(&self.doc, kind)
            {
                let edit = about(properties::Message::Layers(kind));
                own.push(B::new(i::LAYERS, "Layers…", edit));
            }
        }
        if !own.is_empty() {
            let name = selected.first().map(|id| self.doc.category(*id));
            let name = name.and_then(std::result::Result::ok);
            panels.push(P::new(name.map_or("", |c| c.name()), own, vec![]));
        }
        panels
    }

    /// What the tab for changing things is called, and whether it is about
    /// something in particular.
    pub fn modify_name(&self) -> (String, bool) {
        let categories = self.view.selected.iter().map(|id| self.doc.category(*id));
        let mut categories: Vec<_> = categories.filter_map(std::result::Result::ok).collect();
        categories.dedup();
        match categories[..] {
            [] => ("Modify".into(), false),
            [one] => (format!("Modify | {}", one.name()), true),
            _ => ("Modify | Several".into(), true),
        }
    }

    /// The name of the tool in use, for the bar that has its options.
    fn tool_name(&self) -> Option<String> {
        Some(match self.tool.as_ref()? {
            Tool::Wall(_) => "Place Wall".into(),
            Tool::Modify(t) => t.op.name().into(),
            Tool::Opening(t) => format!("Place {}", t.category.name().trim_end_matches('s')),
            Tool::Sketch(t) => match t.category {
                Category::Shafts if t.settings.through.is_some() => "Sketch Opening".into(),
                Category::Shafts => "Sketch Shaft".into(),
                c => format!("Sketch {}", c.name().trim_end_matches('s')),
            },
            Tool::Line(t) => match t.kind {
                LineKind::Grid => "Place Grid".into(),
                LineKind::Section => "Place Section".into(),
                LineKind::Plane => "Place Reference Plane".into(),
                LineKind::Divider => "Divide Parts".into(),
                LineKind::Separator => "Place Boundary".into(),
            },
            Tool::Level(_) => "Place Level".into(),
            Tool::Room(_) => "Place Room".into(),
            Tool::Hole(..) => "Place Opening".into(),
            Tool::Dimension(_) => "Place Dimension".into(),
            Tool::Tag(tag) if tag.rooms => "Place Room Tag".into(),
            Tool::Tag(tag) if tag.to.is_some() => "Point to More".into(),
            Tool::Tag(_) => "Place Tag".into(),
            Tool::Through(pick) if pick.dormer => "Dormer".into(),
            Tool::Through(_) => "Slab Opening".into(),
            Tool::Join(_) => "Wall Joins".into(),
            Tool::Linework(_) => "Linework".into(),
            Tool::Curtain(_) => "Curtain Grid".into(),
            Tool::ModelLine(_) => "Place Model Lines".into(),
            Tool::Eye(t) => match t.kind {
                EyeKind::Camera => "Place Camera".into(),
                EyeKind::Walk => "Draw Walkthrough".into(),
                EyeKind::Elevation => "Place Elevation".into(),
            },
            Tool::Text(_) => "Place Model Text".into(),
            Tool::Note(_) => "Place Text".into(),
            Tool::Draft(t, _) => t.kind.name().into(),
            Tool::Component(_) => "Place Component".into(),
            Tool::Stair(tool) if tool.is_redrawing() => "Redraw Stair or Ramp".into(),
            Tool::Stair(_) => "Place Stair or Ramp".into(),
            Tool::Railing(_) => "Place Railing".into(),
            Tool::Structure(t) => format!("Place {}", t.kind.name()),
            Tool::Run(t) => format!("Place {}", t.kind.category().name().trim_end_matches('s')),
            Tool::Site(t) => t.kind.name().into(),
            Tool::Group(_) => "Place Group".into(),
            Tool::Paste(_) => "Paste".into(),
        })
    }

    /// Pictures along the top for what is wanted at any time.
    fn quick_bar(&self) -> Element<'_, Message> {
        let fitted = iced::widget::responsive(|size| {
            // Less what is in the middle, and as much again on the other side.
            self.quick_bar_in(&self.theme(), size.width < 960.0)
        });
        container(fitted).height(30).into()
    }

    fn quick_bar_in(&self, theme: &Theme, narrow: bool) -> Element<'_, Message> {
        use icons as i;
        use ribbon::Button as B;
        let (can_undo, can_redo) = match &self.tool {
            Some(Tool::Sketch(sketch)) => (sketch.can_undo(), sketch.can_redo()),
            _ => (
                self.doc.undo_names().next().is_some(),
                self.doc.redo_names().next().is_some(),
            ),
        };
        let command = held_key();
        let file = |art, label: &str, message, key: &str| {
            let keys = format!("{command}{key}");
            let b = B::new(art, label, Some(Message::File(message))).keys(keys);
            ribbon::icon(theme, b, true)
        };
        let back = |art, label: &str, can: bool, message, key: &str| {
            let message = can.then_some(Message::History(message));
            let b = B::new(art, label, message).keys(format!("{command}{key}"));
            ribbon::icon(theme, b, true)
        };
        let run = |art, label: &str, command: Command, active| {
            let b = B::new(art, label, Some(Message::Run(command)));
            ribbon::icon(theme, b.keys(command.shortcut()).active(active), true)
        };
        let bar = row![
            file(i::NEW, "New", files::Message::New, "N"),
            file(i::OPEN, "Open", files::Message::Open, "O"),
            file(i::SAVE, "Save", files::Message::Save, "S"),
            container(rule::vertical(1)).padding([5, 3]),
            back(i::UNDO, "Undo", can_undo, history::Message::Undo(1), "Z"),
            back(i::REDO, "Redo", can_redo, history::Message::Redo(1), "⇧Z"),
            container(rule::vertical(1)).padding([5, 3]),
            run(i::SELECT, "Modify", Command::Select, self.is_selecting()),
            run(i::FIT, "Zoom to fit", Command::Fit, false),
            run(i::DIMENSION, "Aligned dimension", Command::Dimension, false),
            run(i::TAG, "Tag by category", Command::Tag, false),
            run(i::TEXT, "Write text", Command::Note, false),
            run(
                i::SECTION,
                "Cut a section",
                Command::Line(LineKind::Section),
                false
            ),
        ]
        .push(self.quick_buttons(theme))
        .spacing(1)
        .align_y(Center);
        let view = self
            .active_plan()
            .map(|id| Panel::Plan(id).title(&self.doc));
        let changed = if self.files.is_modified(&self.doc) {
            " •"
        } else {
            ""
        };
        let title = format!("{}{changed}", self.files.name());
        let title = match view {
            Some(view) => format!("{title} — {view}"),
            None => title,
        };
        let theme = B::new(i::THEME, "Light or dark", Some(Message::Theme)).active(self.dark);
        let help =
            B::new(i::HELP, "Help", Some(Message::Help(help::Message::Open))).keys("F1".into());
        let title = text(title)
            .size(12)
            .wrapping(text::Wrapping::None)
            .style(text::secondary);
        // In the middle of the window, unless the buttons need the room.
        let (side, middle) = match narrow {
            true => (iced::Shrink, Fill),
            false => (FillPortion(1), iced::Shrink),
        };
        let shade =
            |theme: &Theme| container::background(theme.extended_palette().background.weak.color);
        container(
            row![
                container(bar).width(side).clip(true),
                container(title).width(middle).center_x(middle).clip(true),
                container(
                    row![
                        ribbon::icon(&self.theme(), help, true),
                        ribbon::icon(&self.theme(), theme, true)
                    ]
                    .spacing(2)
                )
                .align_right(side),
            ]
            .align_y(Center)
            .padding([0, 6]),
        )
        .height(30)
        .center_y(30)
        .style(shade)
        .into()
    }

    /// Which revision the cloud that is selected is for, if one is.
    fn cloud_bar(&self) -> Option<Element<'_, Message>> {
        let mut selected = self.view.selected.iter();
        let (Some(id), None) = (selected.next().copied(), selected.next()) else {
            return None;
        };
        let current = self.doc.cloud_revision(id)?;
        let strip = crate::revisions::strip(&self.doc, current);
        let strip = strip.map(move |to| Message::CloudRevision(id, to));
        let back = self.doc.is_number_moved(id);
        let back = back.then(|| {
            crate::dialog::action("Put its number back", Some(Message::CloudNumberBack(id)))
        });
        Some(row![strip].push(back).spacing(12).align_y(Center).into())
    }

    /// What a matchline or a reference to another view can be set to, if just
    /// one is selected.
    fn sheet_mark_bar(&self) -> Option<Element<'_, Message>> {
        use paramaxis_core::Draft;
        let mut selected = self.view.selected.iter();
        let (Some(id), None) = (selected.next().copied(), selected.next()) else {
            return None;
        };
        match *self.doc.draft(id)? {
            Draft::Matchline { everywhere, .. } => {
                let all = iced::widget::checkbox(everywhere)
                    .label("On every plan")
                    .size(14)
                    .text_size(12)
                    .on_toggle(move |on| Message::MatchlineOnAll(id, on));
                Some(all.into())
            }
            Draft::Reference { at, to, mark } => {
                let all = sheet::referable(&self.doc);
                let now = all.iter().find(|c| Some(c.view) == to).cloned();
                let pick = pick_list(all, now, move |c| Message::ReferTo(id, c.view))
                    .placeholder("Choose a view…")
                    .text_size(12)
                    .padding([3, 8]);
                // A section looks the other way if it goes the other way.
                let turned = mark.filter(|m| m.shape == paramaxis_core::MarkShape::Section);
                let turned = turned.map(|m| {
                    let to = crate::notes::Reshaped::Mark(m.end, at);
                    crate::dialog::action("Look the other way", Some(Message::Reshape(id, to)))
                });
                let pick = row![text("Refers to").size(12), pick].push(turned);
                Some(pick.spacing(8).align_y(Center).into())
            }
            _ => None,
        }
    }

    /// What the distances beside what is selected go to, if there are any.
    fn measures_bar(&self) -> Option<Element<'_, Message>> {
        use paramaxis_tools::Measures;
        let mut selected = self.view.selected.iter();
        let (Some(id), None) = (selected.next(), selected.next()) else {
            return None;
        };
        let plan = self.plans.get(&self.active_plan()?)?;
        if plan.gauges(&self.doc, *id, 1.0).is_empty() {
            return None;
        }
        let now = self.preferences.measures;
        let choice = |label, to: Measures| {
            button(text(label).size(12))
                .padding([4, 10])
                .style(ribbon::flat(now == to))
                .on_press(Message::Preference(Preference::Measures(to)))
        };
        let walls = |wall_centres| Measures {
            wall_centres,
            ..now
        };
        let openings = |opening_centres| Measures {
            opening_centres,
            ..now
        };
        let both = row![
            text("Distances to").size(12),
            row![
                choice("Wall faces", walls(false)),
                choice("Wall centrelines", walls(true)),
            ]
            .spacing(4),
            row![
                choice("Opening edges", openings(false)),
                choice("Opening middles", openings(true)),
            ]
            .spacing(4),
        ];
        Some(both.spacing(12).align_y(Center).into())
    }

    /// What the tool in use can be set to do. As tall when there is none, so
    /// that plans stay put.
    fn options_bar(&self) -> Element<'_, Message> {
        let tool = |label, active, message: Option<Message>| {
            button(text(label).size(12))
                .padding([4, 10])
                .style(ribbon::flat(active))
                .on_press_maybe(message)
        };
        let check = |label: &'static str, on, message: fn(bool) -> Message| {
            checkbox(on)
                .label(label)
                .size(14)
                .text_size(12)
                .on_toggle(message)
        };
        let options: Option<Element<'_, Message>> = match &self.tool {
            Some(Tool::Modify(tool)) => {
                let strip = tool::strip(tool.op, &tool.settings, &self.texts);
                Some(strip.map(Message::ModifyOptions))
            }
            Some(Tool::Sketch(sketch)) => {
                Some(sketch_options::strip(sketch, &self.texts).map(Message::Sketch))
            }
            Some(Tool::Wall(tool)) => {
                let strip = tool_options::strip(&self.doc, &tool.settings, &self.texts);
                Some(strip.map(Message::ToolOptions))
            }
            Some(Tool::Line(line)) if line.can_pick() => {
                let field = tool_options::Field::Offset;
                let offset = tool_options::length(field, line.offset, &self.texts);
                let shapes = line.shapes().iter().map(|shape| {
                    let is_on = line.shape() == Some(*shape);
                    tool(shape.name(), is_on, Some(Message::LineShape(*shape))).into()
                });
                let mut all = row![
                    row(shapes).spacing(4),
                    tool("Pick lines", line.is_picking(), Some(Message::LinePicks)),
                ];
                if line.kind == LineKind::Grid {
                    let is_on = line.joined().is_some();
                    all = all.push(check("Several parts", is_on, Message::LineJoined));
                }
                all = match line.joined() {
                    Some(parts) => {
                        let is_ready = !parts.is_empty();
                        let finish = Message::LineFinish;
                        all.push(tool("Finish", false, is_ready.then_some(finish)))
                    }
                    None => all
                        .push(text("Offset").size(12))
                        .push(container(offset.on_input(Message::LineOffset)).width(80)),
                };
                Some(all.spacing(8).align_y(Center).into())
            }
            Some(Tool::Dimension(_)) => {
                let prefer = |label, to| tool(label, self.prefer == to, Some(Message::Prefer(to)));
                let both = row![
                    prefer("Wall faces", Prefer::Faces),
                    prefer("Wall centrelines", Prefer::Centrelines),
                ];
                Some(both.spacing(4).into())
            }
            Some(Tool::Draft(draft, _)) => match draft.kind {
                DraftKind::Item | DraftKind::Row | DraftKind::Sign => {
                    let category = match draft.kind {
                        DraftKind::Sign => Category::Symbols,
                        _ => Category::DetailItems,
                    };
                    let name = |id| self.doc.name(id).unwrap_or_default();
                    let types = self.doc.types_in(category).into_iter();
                    let types = types.map(|id| properties::Choice {
                        id: Some(id),
                        name: match self.doc.family_of(id) {
                            Ok(family) => format!("{} : {}", name(family), name(id)),
                            Err(_) => name(id).into(),
                        },
                    });
                    let types: Vec<_> = types.collect();
                    let current = types.iter().find(|c| c.id == draft.item).cloned();
                    let types = pick_list(types, current, |c| {
                        Message::DetailItem(c.id.expect("types always have an id"))
                    });
                    let row_of = |label, kind| {
                        let on = draft.kind == kind;
                        tool(label, on, Some(Message::Run(Command::Draft(kind))))
                    };
                    let rows = (category == Category::DetailItems).then(|| {
                        row![
                            row_of("One item", DraftKind::Item),
                            row_of("Row of items", DraftKind::Row),
                        ]
                        .spacing(4)
                    });
                    let all = row![
                        rows,
                        types.text_size(12).padding([3, 8]),
                        tool("Edit", false, Some(Message::EditItem)),
                        tool("New…", false, Some(Message::NewItem)),
                        tool("Load…", false, Some(Message::LoadItem)),
                    ];
                    Some(all.spacing(4).into())
                }
                DraftKind::Roof => {
                    let choice = |id: Option<ElementId>| properties::Choice {
                        id,
                        name: match id {
                            Some(id) => self.doc.name(id).unwrap_or_default().into(),
                            None => "Start at the walls".into(),
                        },
                    };
                    let seen = self.dock.open_elevations().into_iter();
                    let seen = seen.filter(|s| self.dock.is_visible(Panel::Elevation(*s)));
                    let planes = seen.flat_map(|s| s.side().map(|s| planes_facing(&self.doc, s)));
                    let planes: BTreeSet<_> =
                        planes.flatten().flatten().map(|(id, _)| id).collect();
                    let planes = planes.into_iter().map(|id| choice(Some(id)));
                    let all: Vec<_> = std::iter::once(choice(None)).chain(planes).collect();
                    let start =
                        pick_list(all, Some(choice(draft.start)), |c| Message::StartAt(c.id));
                    let curved = check("Curved", draft.curved, Message::Curved);
                    let both = row![curved, start.text_size(12).padding([3, 8])];
                    Some(both.spacing(14).align_y(Center).into())
                }
                DraftKind::Line => {
                    let both = row![
                        tool_options::pen(&draft.pen, &self.texts).map(Message::Pen),
                        self.line_options(draft.style, Some(draft.dashed)),
                    ];
                    Some(both.spacing(14).align_y(Center).into())
                }
                DraftKind::Symbol => draft.symbol.map(|now| {
                    let bar = properties::symbol_fields(&self.doc, now);
                    let bar = iced::widget::Row::from_iter(bar).spacing(8).align_y(Center);
                    Element::from(bar).map(Message::Symbol)
                }),
                DraftKind::Region => Some(self.line_options(draft.style, None)),
                DraftKind::Keynote => self.keynote_bar(),
                DraftKind::Reference => {
                    use paramaxis_core::MarkShape;
                    let shapes = [None].into_iter().chain(MarkShape::ALL.map(Some));
                    let shapes = shapes.map(|shape| {
                        let name = shape.map_or("Words", MarkShape::name);
                        let is_on = draft.mark == shape;
                        tool(name, is_on, Some(Message::ReferAs(shape))).into()
                    });
                    let all = sheet::referable(&self.doc);
                    let now = all.iter().find(|c| Some(c.view) == draft.refers_to);
                    let pick = pick_list(all.clone(), now.cloned(), |c| Message::ReferNext(c.view))
                        .placeholder("Choose a view…")
                        .text_size(12)
                        .padding([3, 8]);
                    let pick = row![text("Refers to").size(12), pick];
                    let pick = pick.spacing(8).align_y(Center);
                    let shapes = row(shapes).spacing(4);
                    Some(row![shapes, pick].spacing(16).align_y(Center).into())
                }
                _ => None,
            },
            Some(Tool::Text(tool)) => {
                let plane = match tool.plane {
                    Some(plane) => self.doc.plane_name(&plane),
                    None => "The level of each plan".into(),
                };
                let open = |page| Some(Message::Run(Command::Review(page)));
                let all = row![
                    crate::dialog::action("Edit text…", open(review::Page::ModelText)),
                    text("Placing on").size(12).style(text::secondary),
                    text(plane).size(12).wrapping(text::Wrapping::None),
                    crate::dialog::action("Change…", open(review::Page::WorkPlane)),
                ];
                Some(all.spacing(14).align_y(Center).into())
            }
            Some(Tool::ModelLine(lines)) => {
                let plane = match lines.plane {
                    Some(plane) => self.doc.plane_name(&plane),
                    None => "The level of each plan".into(),
                };
                let set = Message::Run(Command::Review(review::Page::WorkPlane));
                let all = row![
                    tool_options::pen(&lines.pen, &self.texts).map(Message::Pen),
                    self.line_options(lines.style, Some(lines.dashed)),
                    text("Drawing on").size(12).style(text::secondary),
                    text(plane).size(12).wrapping(text::Wrapping::None),
                    crate::dialog::action("Change…", Some(set)),
                ];
                Some(all.spacing(14).align_y(Center).into())
            }
            Some(Tool::Note(tool)) => {
                let typed = self.texts.get(&tool_options::Field::Wrap);
                Some(crate::notes::strip(&self.doc, tool, typed).map(Message::NoteOptions))
            }
            Some(Tool::Curtain(tool)) => {
                use paramaxis_core::Panel as Fill;
                let job = match tool.job {
                    CurtainJob::Panel(_) => CurtainJob::Panel(Fill::Glass),
                    job => job,
                };
                let jobs = pick_list(CurtainJob::ALL, Some(job), Message::CurtainJob)
                    .text_size(12)
                    .padding([3, 8]);
                let fill = match tool.job {
                    CurtainJob::Panel(now) => {
                        let plain = Fill::ALL.map(|f| viewing::Named(f, f.name().into()));
                        let walls = self.doc.types_in(Category::Walls).into_iter();
                        let walls = walls.filter(|id| self.doc.curtain_grid(*id).is_none());
                        let walls = walls.map(|id| {
                            let name = self.doc.name(id).unwrap_or_default().into();
                            viewing::Named(Fill::Wall(id), name)
                        });
                        let all: Vec<_> = plain.into_iter().chain(walls).collect();
                        let shown = all.iter().find(|n| n.0 == now).cloned();
                        let list =
                            pick_list(all, shown, |n| Message::CurtainJob(CurtainJob::Panel(n.0)));
                        let list = list.text_size(12).padding([3, 8]);
                        Some(row![text("to").size(12), list].spacing(12).align_y(Center))
                    }
                    _ => None,
                };
                let parts = tool.job.has_parts();
                let parts = parts.then(|| check("One part only", tool.part, Message::CurtainPart));
                let own = tool.wall.filter(|w| self.doc.has_own_grid(*w));
                let action = crate::dialog::action;
                let all = row![
                    text("Click to").size(12),
                    jobs,
                    fill,
                    parts,
                    action("Mullions on every line", own.map(|_| Message::CurtainFill)),
                    action(
                        "Back to the type's grid",
                        own.map(|_| Message::CurtainReset)
                    ),
                ];
                Some(all.spacing(12).align_y(Center).into())
            }
            Some(Tool::Linework(tool)) => {
                let all = sketch_options::looks(&self.doc, "As usual");
                let shown = all.iter().find(|c| c.0 == tool.line).cloned();
                let styles = pick_list(all, shown, |c| Message::Linework(c.0))
                    .text_size(12)
                    .padding([3, 8]);
                let both = row![text("Line style").size(12), styles];
                Some(both.spacing(8).align_y(Center).into())
            }
            Some(Tool::Join(tool)) => tool.picked(&self.doc).map(|corner| {
                if let Some(walls) = corner.crossing {
                    let chosen = self.doc.is_crossing_chosen(walls);
                    let through = self.doc.runs_through(walls);
                    let name = through.and_then(|id| self.doc.type_of(id).ok());
                    let name = name.and_then(|id| self.doc.name(id).ok());
                    let action = crate::dialog::action;
                    return row![
                        text(format!("Runs through: {}", name.unwrap_or_default())).size(12),
                        action("Other wall", Some(Message::Cross(false))),
                        action("As usual", chosen.then_some(Message::Cross(true))),
                    ]
                    .spacing(8)
                    .align_y(Center)
                    .into();
                }
                let (join, _) = corner.join(&self.doc);
                let alone = corner.ends.len() < 2;
                // Butting and squaring off are between walls that share a corner.
                let all = WallJoin::ALL.into_iter();
                let all = all.filter(|j| !alone || matches!(j, WallJoin::Miter | WallJoin::Free));
                let choices = all.map(|one| {
                    let name = match one {
                        WallJoin::Miter if alone => "Joined",
                        _ => one.name(),
                    };
                    button(text(name).size(12))
                        .padding([4, 10])
                        .style(ribbon::flat(one == join))
                        .on_press(Message::Join(one))
                        .into()
                });
                let turn = |label, forwards| {
                    let press = (!alone && join != WallJoin::Miter).then_some(forwards);
                    crate::dialog::action(label, press.map(Message::JoinTurn))
                };
                row![
                    row(choices).spacing(2),
                    turn("Previous", false),
                    turn("Next", true),
                ]
                .spacing(8)
                .align_y(Center)
                .into()
            }),
            Some(Tool::Railing(rail)) => {
                let label = "Goes up and down with what is under it";
                Some(check(label, rail.follows, Message::RailFollows).into())
            }
            // What it adds to has these already.
            Some(Tool::Tag(tag)) if tag.to.is_some() => None,
            Some(Tool::Tag(tag)) => {
                // An angle is typed in Properties once it is there.
                let turns: Vec<_> = paramaxis_core::TagTurn::ALL[..3]
                    .iter()
                    .map(|t| TagTurn(*t))
                    .collect();
                let turn = pick_list(turns, Some(TagTurn(tag.turn)), Message::TagTurn)
                    .text_size(12)
                    .padding([3, 8]);
                let leader = check("Leader", tag.leader, Message::TagLeader);
                Some(row![turn, leader].spacing(12).align_y(Center).into())
            }
            None => self
                .cloud_bar()
                .or_else(|| self.sheet_mark_bar())
                .or_else(|| self.keynote_bar())
                .or_else(|| self.note_bar())
                .or_else(|| self.tag_bar())
                .or_else(|| self.measures_bar()),
            _ => None,
        };
        let name = self.tool_name().map(|name| {
            text(name)
                .size(12)
                .style(|theme: &Theme| text::Style {
                    color: Some(theme.palette().success),
                })
                .wrapping(text::Wrapping::None)
        });
        let bar = row![]
            .push(name)
            .push(options)
            .align_y(Center)
            .spacing(14)
            .padding([0, 10])
            .height(32);
        container(bar).width(Fill).height(32).into()
    }

    /// The menu under File.
    fn file_menu(&self) -> Vec<Item<Message>> {
        let command = held_key();
        let item = |label: &str, key: &str, message| Item::Action {
            label: label.into(),
            shortcut: match key {
                "" => String::new(),
                key => format!("{command}{key}"),
            },
            message: Some(message),
        };
        use exchange::Message as X;
        use files::Message as F;
        vec![
            item("New project", "N", Message::File(F::New)),
            item("Starter house", "", Message::File(F::Starter)),
            item("Open…", "O", Message::File(F::Open)),
            item("Save project", "S", Message::File(F::Save)),
            item("Save as…", "⇧S", Message::File(F::SaveAs)),
            Item::Rule,
            item("Import CAD…", "", Message::Exchange(X::ImportCad)),
            item("Export IFC…", "", Message::Exchange(X::ExportIfc)),
            item("Export gbXML…", "", Message::Exchange(X::ExportGbxml)),
            item(
                "Export view to DWG…",
                "",
                Message::Exchange(X::ExportView(CadFormat::Dwg)),
            ),
            item(
                "Export view to DXF…",
                "",
                Message::Exchange(X::ExportView(CadFormat::Dxf)),
            ),
            item(
                "DWG/DXF export setups…",
                "",
                Message::Run(Command::Review(review::Page::CadSetups)),
            ),
            item(
                "Save picture of 3D view…",
                "",
                Message::Walk(walk::Message::Picture),
            ),
            Item::Rule,
            item(
                "Print…",
                "P",
                Message::Review(review::Message::Print(crate::print::Message::Open)),
            ),
            Item::Rule,
            item("Close", "W", Message::File(F::Close)),
        ]
    }

    pub fn view(&self) -> Element<'_, Message> {
        let theme = self.theme();
        let chosen = self.view.selected.len();
        let chosen = (chosen > 0).then(|| {
            button(text(format!("{chosen} selected")).size(12))
                .padding([0, 6])
                .style(button::subtle)
                .on_press(Message::Run(Command::Filter))
        });
        let divide = || container(rule::vertical(1)).height(14);
        let status = row![text(self.status()).size(12), space().width(Fill)]
            .push(
                self.assistant
                    .on
                    .then(|| text("Open to assistants").size(11)),
            )
            .push(divide())
            .push(
                button(text(self.place()).size(11))
                    .padding([0, 6])
                    .style(button::subtle)
                    .on_press(Message::Run(Command::Manage(manage::Page::Options))),
            )
            .push(divide())
            .push(text(format!("{} walls", self.model.walls().len())).size(11))
            .push(divide())
            .push(self.switch_buttons(&theme))
            .push(divide())
            .push(chosen)
            .push(ribbon::icon(
                &theme,
                ribbon::Button::new(
                    icons::FILTER,
                    "Filter what is selected",
                    (!self.view.selected.is_empty()).then_some(Message::Run(Command::Filter)),
                ),
                false,
            ))
            .align_y(Center)
            .spacing(8)
            .height(26)
            .padding([0, 8]);
        let page = column![self.quick_bar(), self.tabs(),]
            .push((!self.preferences.folded).then(|| self.ribbon()))
            .push(rule::horizontal(1))
            .push(self.options_bar())
            .push(rule::horizontal(1))
            .push(self.dock_area())
            .push(status);
        let menu = self.menu.as_ref();
        let menu = menu.map(|m| menu::overlay(m.at, || self.menu_items(m), Message::CloseMenu));
        let filter = self.filter.as_ref();
        let filter = filter.map(|f| f.view(&self.doc, &self.view.selected).map(Message::Filter));
        let file_menu = self.file_open.then(|| {
            // Under the button that opens it.
            let at = Point::new(6.0, 59.0);
            menu::overlay(at, || self.file_menu(), Message::FileMenu(false))
        });
        let type_menu = self.type_menu.map(|(kinds, at)| {
            menu::overlay(at, move || self.types_for(kinds), Message::Kinds(None))
        });
        let pane_menu = self.pane_menu.as_ref().map(|(tabs, at)| {
            let items = move || {
                let item = |panel: &Panel| Item::Action {
                    label: panel.title(&self.doc),
                    shortcut: String::new(),
                    message: Some(Message::Dock(dock::Message::Front(*panel))),
                };
                tabs.iter().map(item).collect()
            };
            menu::overlay(*at, items, Message::PaneMenu(None))
        });
        let node_menu = self.node_menu.map(|(node, at)| {
            menu::overlay(at, move || self.node_items(node), Message::CloseNodeMenu)
        });
        stack![page]
            .push(self.peeked())
            .push(self.strip_open())
            .push(menu)
            .push(file_menu)
            .push(node_menu)
            .push(pane_menu)
            .push(type_menu)
            .push(filter)
            .push(
                self.visibility
                    .as_ref()
                    .map(|v| v.view(&self.doc).map(Message::Visibility)),
            )
            .push(
                self.layers
                    .as_ref()
                    .map(|l| l.view(&self.doc).map(Message::Layers)),
            )
            .push(self.manage.as_ref().map(|m| {
                m.view(&self.doc, self.view.selected.len())
                    .map(Message::Manage)
            }))
            .push(
                self.review
                    .view(&self.doc, self.view.selected.len())
                    .map(|v| v.map(Message::Review)),
            )
            .push(self.help.as_ref().map(|h| h.view().map(Message::Help)))
            .push(self.files.overlay().map(|o| o.map(Message::File)))
            .push(self.recovery.view().map(|r| r.map(Message::Recovery)))
            .push(self.assistant.view().map(|q| q.map(Message::Assistant)))
            .into()
    }

    fn dock_area(&self) -> Element<'_, Message> {
        // Marked only where there is more than one to mix it up with.
        let views = self.dock.visible().into_iter();
        let several = views.filter(|p| viewing::is_view(*p)).count() > 1;
        let working = self.active_view().filter(|_| several);
        let grid = pane_grid(&self.dock.panes, |pane, tabs, _| {
            // As many as there is room for, and the rest in a list.
            let wide = |panel: &Panel| {
                let dot = if working == Some(*panel) { 13.0 } else { 0.0 };
                panel.title(&self.doc).chars().count() as f32 * 6.6 + 16.0 + 26.0 + dot
            };
            let widths: Vec<f32> = tabs.panels.iter().map(wide).collect();
            let room = self.dock.width_of(pane).map_or(f32::MAX, |w| w - 44.0);
            let (shown, rest) = dock::fitting(&widths, tabs.active, room);
            let rest: Vec<Panel> = rest.into_iter().map(|i| tabs.panels[i]).collect();
            let more = (!rest.is_empty()).then(|| {
                button(text(format!("▾ {}", rest.len())).size(12))
                    .padding([4, 8])
                    .style(button::text)
                    .on_press(Message::PaneMenu(Some(rest)))
            });
            let labels = shown.into_iter().map(|i| tabs.panels[i]).map(|panel| {
                let active = panel == tabs.active();
                let title = panel.title(&self.doc);
                let is_working = working == Some(panel);
                let title = text(title).size(12);
                let title = match is_working {
                    true => title.style(text::primary),
                    false => title,
                };
                let dot = is_working.then(|| text("●").size(8).style(text::primary));
                let label = row![].push(dot).push(title).spacing(5).align_y(Center);
                let label = container(label).padding([4, 8]);
                let close = button(text("×").size(13))
                    .padding([2, 6])
                    .style(button::text)
                    .on_press(Message::Dock(dock::Message::Closed(panel)));
                let grab =
                    mouse_area(label).on_press(Message::Dock(dock::Message::Pressed(pane, panel)));
                container(row![grab, close].align_y(Center))
                    .style(move |theme: &Theme| tab_style(theme, active))
                    .into()
            });
            let labels = row(labels).push(more);
            let bar =
                pane_grid::TitleBar::new(container(labels).clip(true)).style(|theme: &Theme| {
                    container::background(theme.extended_palette().background.weak.color)
                });
            pane_grid::Content::new(self.panel(tabs.active()))
                .title_bar(bar)
                .style(container::bordered_box)
        })
        .spacing(dock::SPACING)
        .min_size(dock::MIN_PANE)
        .on_drag(|e| Message::Dock(dock::Message::PaneDragged(e)))
        .on_resize(6, |e| Message::Dock(dock::Message::Resized(e)));

        let mut area = mouse_area(grid);
        // Only listen while a tab is held, so idle pointer movement costs nothing.
        if self.dock.is_pressed() {
            area = area.on_move(|p| Message::Dock(dock::Message::Moved(p)));
        }
        let mut layers = stack![area];
        if let Some(r) = self.dock.drop_preview() {
            let preview =
                container(space())
                    .width(r.width)
                    .height(r.height)
                    .style(|theme: &Theme| {
                        let color = theme.palette().primary;
                        container::background(color.scale_alpha(0.25))
                            .border(iced::border::width(2).color(color))
                    });
            layers = layers.push(pin(preview).position(r.position()));
        }
        let resized = |size| Message::Dock(dock::Message::AreaChanged(size));
        sensor(layers.width(Fill).height(Fill))
            .on_show(resized)
            .on_resize(resized)
            .into()
    }

    /// What is under each view, to set how it shows.
    fn view_bar(&self, panel: Panel) -> Option<Element<'_, Message>> {
        use icons as i;
        use ribbon::Button as B;
        let theme = self.theme();
        let mut bar = row![].spacing(2).padding([0, 6]).align_y(Center);
        let press = |art, label: &str, message: Message, active: bool| {
            let b = B::new(art, label, Some(message)).active(active);
            ribbon::icon(&theme, b, false)
        };
        match panel {
            Panel::Plan(view) => {
                let plan = self.plans.get(&view)?;
                // One that follows a template is set there.
                let template = self.doc.template_of(view);
                let locked = |setting| self.doc.governs(template, setting);
                let scale = properties::Scale(plan.scale);
                if locked(Setting::Scale) {
                    bar = bar.push(text(scale.to_string()).size(11).style(text::secondary));
                } else {
                    let scales = properties::SCALES.map(properties::Scale);
                    let scales = pick_list(scales, Some(scale), move |s| {
                        Message::Properties(properties::Message::ViewScale(view, s.0))
                    });
                    bar = bar.push(scales.text_size(11).padding([1, 6]));
                }
                let cropped = plan.crop.is_some();
                let named = |message| Message::InView(panel, message);
                let crop = named(Command::CropPlan(Cropping::Toggle));
                bar = bar.push(press(i::CROP, "Crop view", crop, cropped));
                if cropped {
                    let edges = named(Command::CropPlan(Cropping::Edges));
                    let label = "Show crop edges";
                    bar = bar.push(press(i::CROP_EDGES, label, edges, !plan.hides_crop));
                }
                let settings = self.doc.view_settings(view).ok()?;
                if locked(Setting::Detail) {
                    let shown = self.doc.detail_level(&settings).name();
                    bar = bar.push(text(shown).size(11).style(text::secondary));
                } else {
                    bar = bar.push(viewing::details(&self.doc, view, &settings));
                }
                bar = bar.push(viewing::styles(
                    panel,
                    settings.style,
                    locked(Setting::Style),
                ));
                if !plan.kind.is_ceiling() {
                    let shadows = named(Command::Shadows);
                    bar = bar.push(press(i::SHADOWS, "Shadows", shadows, settings.shadows));
                }
                bar = bar
                    .push(press(
                        i::EYE,
                        "Visibility",
                        named(Command::Visibility),
                        false,
                    ))
                    .push(press(
                        i::REVEAL,
                        "Reveal what is hidden",
                        named(Command::Reveal),
                        plan.reveal,
                    ))
                    .push(viewing::temporary(panel, self.is_temporary(panel)))
                    .push(press(i::FIT, "Zoom to fit", named(Command::Fit), false));
                let scheme = self.doc.view_scheme(view).is_some();
                let color = scheme || self.doc.view_color(view).is_some();
                bar =
                    bar.push(color.then(|| text("Rooms coloured").size(11).style(text::secondary)));
            }
            Panel::Elevation(_) | Panel::View | Panel::Saved(_) => {
                let solid = view_of(panel);
                let shown = Message::InView(panel, Command::Visibility);
                let upright = self.doc.upright(self.side_of(panel)?);
                let locked = |setting| self.doc.governs(upright.template, setting);
                let side = upright.on.filter(|_| solid.is_none());
                bar = bar
                    .push(side.map(|side| {
                        let now = properties::Scale(self.doc.side_scale(side));
                        if locked(Setting::Scale) {
                            let now = text(now.to_string()).size(11).style(text::secondary);
                            return Element::from(now);
                        }
                        let scales = properties::SCALES.map(properties::Scale);
                        let scales = pick_list(scales, Some(now), move |s| {
                            Message::Properties(properties::Message::SideScale(side, s.0))
                        });
                        scales.text_size(11).padding([1, 6]).into()
                    }))
                    .push(viewing::upright_details(
                        panel,
                        upright.detail_level(),
                        locked(Setting::Detail),
                    ))
                    .push(viewing::styles(
                        panel,
                        upright.visual_style(),
                        locked(Setting::Style),
                    ))
                    .push(press(i::EYE, "Visibility", shown, false));
                let run = |command| Message::InView(panel, command);
                bar = bar.push(press(
                    i::SHADOWS,
                    "Shadows",
                    run(Command::Shadows),
                    upright.shadows,
                ));
                if let Panel::Elevation(_) = panel
                    && upright.on.is_some()
                {
                    let crop = upright.cropped_to();
                    let toggle = run(Command::CropSide(Cropping::Toggle));
                    bar = bar.push(press(i::CROP, "Crop view", toggle, crop.is_some()));
                    if let Some(crop) = crop {
                        let edges = run(Command::CropSide(Cropping::Edges));
                        let label = "Show crop edges";
                        bar = bar.push(press(i::CROP_EDGES, label, edges, !crop.unseen));
                    }
                }
                if solid.is_some() {
                    let crop = upright.cropped_to();
                    // Each picture of a walkthrough is whole.
                    if upright.walk.is_none() {
                        let toggle = run(Command::Crop3d(Cropping::Toggle));
                        bar = bar.push(press(i::CROP, "Crop view", toggle, crop.is_some()));
                    }
                    if let Some(crop) = crop {
                        let edges = run(Command::Crop3d(Cropping::Edges));
                        let label = "Show crop edges";
                        bar = bar.push(press(i::CROP_EDGES, label, edges, !crop.unseen));
                    }
                    let cut = run(Command::SectionBox(Boxed::Toggle));
                    bar = bar.push(press(
                        i::SECTION_BOX,
                        "Section box",
                        cut,
                        upright.cut_to().is_some(),
                    ));
                    let path = run(Command::SunPath);
                    bar = bar.push(press(i::SUN_PATH, "Sun path", path, upright.sun_path));
                }
                let sun = run(Command::Review(review::Page::Sun));
                bar = bar.push(press(i::SUNSHINE, "Sun settings…", sun, false));
                if !upright.elements.is_empty() {
                    let again = Message::InView(panel, Command::Reveal);
                    bar = bar.push(press(i::REVEAL, "Show hidden elements again", again, true));
                }
                bar = bar.push(viewing::temporary(panel, self.is_temporary(panel)));
                if let Some(id) = solid {
                    bar = bar.push(crate::sun::locks(panel, &upright));
                    let fit = Message::In3d(id, Box::new(Message::FitModel));
                    bar = bar.push(press(i::FIT, "Zoom to fit", fit, false));
                }
            }
            _ => return None,
        }
        let shade = |theme: &Theme| {
            container::background(theme.extended_palette().background.weakest.color)
        };
        // In a narrow view the wheel brings the rest of it along.
        let unseen = scrollable::Scrollbar::new().width(0).scroller_width(0);
        let bar = scrollable(bar).direction(scrollable::Direction::Horizontal(unseen));
        let bar = container(bar).width(Fill).height(26).center_y(26);
        Some(column![rule::horizontal(1), bar.style(shade)].into())
    }

    /// What is in a tab, and the bar under it if it is a view.
    fn panel(&self, panel: Panel) -> Element<'_, Message> {
        let mut inside = self.contents(panel);
        let zooms = viewing::is_view(panel) || matches!(panel, Panel::Sheet(_));
        if self.zooming && zooms {
            inside = stack![inside, zoom::over(panel)].into();
        }
        if self.is_temporary(panel) {
            inside = viewing::marked(inside);
        }
        match self.view_bar(panel) {
            Some(bar) => {
                let walk = self.walk_bar(panel);
                let study = self.study_bar(panel);
                column![container(inside).height(Fill)]
                    .push(study)
                    .push(walk)
                    .push(bar)
                    .into()
            }
            None => inside,
        }
    }

    fn contents(&self, panel: Panel) -> Element<'_, Message> {
        let selected = &*self.view.selected;
        match panel {
            Panel::View | Panel::Saved(_) => {
                let id = view_of(panel).flatten();
                match self.open_3d(id) {
                    Some((view, _)) => view
                        .view()
                        .map(move |m| Message::In3d(id, Box::new(Message::View(m)))),
                    None => space().into(),
                }
            }
            Panel::Plan(level) => match self.plans.get(&level) {
                Some(plan) => plan
                    .view(
                        &self.doc,
                        selected,
                        self.tool.as_ref().filter(|_| !self.choosing),
                        self.trail(),
                        self.retype.as_ref().filter(|r| r.view == level),
                    )
                    .map(move |m| Message::Plan(level, m)),
                None => space().into(),
            },
            Panel::Elevation(source) => match self.elevations.get(&source) {
                Some(elevation) => {
                    let level_tool = match &self.tool {
                        // There are no levels on one that is only to draw on.
                        Some(Tool::Level(tool)) if !elevation.is_blank() => Some(tool),
                        _ => None,
                    };
                    let draws = match &self.tool {
                        Some(Tool::Draft(tool, _)) if tool.kind.is_flat() => {
                            Some(elevation::Draws::Draft(tool))
                        }
                        Some(Tool::Note(tool)) => Some(elevation::Draws::Note(&self.doc, tool)),
                        Some(Tool::Paste(tool)) => Some(elevation::Draws::Paste(tool)),
                        Some(Tool::Modify(tool)) if tool.op.suits_sides() && !self.choosing => {
                            Some(elevation::Draws::Modify(&self.doc, tool))
                        }
                        Some(Tool::Dimension(tool)) => {
                            Some(elevation::Draws::Dimension(&self.doc, tool))
                        }
                        Some(Tool::Tag(tool)) => Some(elevation::Draws::Tag(&self.doc, tool)),
                        Some(Tool::Sketch(sketch))
                            if sketch.side().is_some() && sketch.side() == elevation.side() =>
                        {
                            Some(elevation::Draws::Sketch(sketch))
                        }
                        Some(Tool::ModelLine(tool)) => {
                            Some(elevation::Draws::Line(&self.doc, tool))
                        }
                        Some(Tool::Line(tool))
                            if tool.kind == LineKind::Plane && !elevation.is_blank() =>
                        {
                            Some(elevation::Draws::Plane(tool))
                        }
                        Some(Tool::Text(tool)) => Some(elevation::Draws::Text(tool)),
                        Some(Tool::Structure(tool)) if tool.kind.is_trim() => {
                            Some(elevation::Draws::Trim(tool))
                        }
                        Some(Tool::Linework(tool)) => Some(elevation::Draws::Edges(tool)),
                        Some(Tool::Curtain(tool)) => Some(elevation::Draws::Curtain(tool)),
                        _ => None,
                    };
                    let picking = self.tool.is_none() || self.choosing;
                    let selected = &self.view.selected;
                    elevation
                        .view(
                            (
                                self.partial.get(&source).map_or(&self.scene, |(_, s)| s),
                                &self.model,
                            ),
                            selected,
                            level_tool,
                            draws,
                            picking,
                        )
                        .map(move |m| Message::Elevation(source, m))
                }
                None => space().into(),
            },
            Panel::Browser => {
                let theme = crate::theme::of(self.dark);
                browser::view(&self.doc, &self.dock, &self.browser, theme).map(Message::Browser)
            }
            Panel::Properties => match &self.tool {
                Some(Tool::Wall(tool)) => {
                    tool_options::palette(&self.doc, &tool.settings, &self.texts)
                        .map(Message::ToolOptions)
                }
                Some(Tool::Sketch(sketch)) => {
                    sketch_options::palette(&self.doc, sketch, &self.texts).map(Message::Sketch)
                }
                Some(Tool::Opening(tool)) => tool_options::opening_palette(
                    &self.doc,
                    tool.category,
                    &tool.settings,
                    &self.texts,
                    !sample::missing(&self.doc, tool.category).is_empty(),
                )
                .map(Message::OpeningOptions),
                Some(Tool::Stair(tool)) if !tool.is_redrawing() => {
                    let category = self.doc.category(tool.settings.type_id);
                    let category = category.unwrap_or(Category::Stairs);
                    tool_options::stair_palette(&self.doc, category, &tool.settings, &self.texts)
                        .map(Message::StairOptions)
                }
                Some(Tool::Run(tool)) => {
                    tool_options::run_palette(&self.doc, tool.kind, &tool.settings, &self.texts)
                        .map(Message::RunOptions)
                }
                Some(Tool::Site(tool)) => {
                    tool_options::site_palette(tool, &self.texts).map(Message::SiteOptions)
                }
                Some(Tool::Structure(tool)) => tool_options::structure_palette(
                    &self.doc,
                    tool.kind,
                    &tool.settings,
                    &self.texts,
                )
                .map(Message::StructureOptions),
                Some(Tool::Component(tool)) => {
                    tool_options::component_palette(&self.doc, &tool.settings, &self.texts)
                        .map(Message::ComponentOptions)
                }
                Some(Tool::Hole(tool, _)) => {
                    tool_options::hole_palette(&tool.settings, &self.texts)
                        .map(Message::HoleOptions)
                }
                _ if let Some(id) = self.editing_schedule => {
                    let of = Listed::Schedule(id);
                    let own = properties::own_rows(&self.doc, of, &self.view_draft, &self.folded);
                    schedule_options::palette(&self.doc, id, &self.schedule_texts, own)
                        .map(Message::ScheduleOptions)
                }
                _ if selected.is_empty()
                    && let Some(id) = self.sheet_in_hand() =>
                {
                    let chosen = self.sheets.get(&id).and_then(|s| s.selected);
                    let of = Listed::Sheet(id);
                    let own = properties::own_rows(&self.doc, of, &self.view_draft, &self.folded);
                    sheet::palette(&self.doc, id, chosen, &self.sheet_texts, own)
                        .map(Message::SheetOptions)
                }
                _ => match self.editing_type {
                    Some(id) => {
                        let name = self.type_name.as_deref();
                        properties::type_view(
                            &self.doc,
                            id,
                            name,
                            &self.common,
                            &self.drafts,
                            &self.folded,
                        )
                    }
                    None => properties::view(
                        &self.doc,
                        selected,
                        &self.common,
                        &self.drafts,
                        self.active_view(),
                        &self.view_draft,
                        &self.folded,
                    ),
                }
                .map(Message::Properties),
            },
            Panel::Schedule(id) => match self.schedules.get(&id) {
                Some(schedule) => schedule
                    .view(&self.doc, self.model_listed(id), selected)
                    .map(move |m| Message::Schedule(id, m)),
                None => space().into(),
            },
            Panel::Family(id) => match self.families.get(&id) {
                Some(editor) => editor.view(&self.doc).map(move |m| Message::Family(id, m)),
                None => space().into(),
            },
            Panel::Sheet(id) => match self.sheets.get(&id) {
                Some(sheet) => sheet
                    .view(sheet::Shown {
                        catching: self.dragging.is_some(),
                        selected,
                        drafting: self.drafting_on(id),
                        pasting: match &self.tool {
                            Some(Tool::Paste(tool)) => Some(tool),
                            _ => None,
                        },
                        sketch: match &self.tool {
                            Some(Tool::Sketch(sketch))
                                if sketch.side() == Some(paramaxis_core::Side::Sheet(id)) =>
                            {
                                Some(sketch)
                            }
                            _ => None,
                        },
                        modifying: match &self.tool {
                            Some(Tool::Modify(tool)) => Some((&self.doc, tool)),
                            _ => None,
                        },
                    })
                    .map(move |m| Message::Sheet(id, m)),
                None => space().into(),
            },
            Panel::History => history::view(&self.doc).map(Message::History),
            Panel::Spelling => crate::spelling::view(
                &self.doc,
                &self.spelling,
                &self.preferences.spelling,
                &self.misspelt(),
            )
            .map(Message::Spelling),
            Panel::Find => {
                crate::find::view(&self.doc, &self.find, &self.found()).map(Message::Find)
            }
        }
    }
}

/// A filter of a category that finds all of it, until it is given rules.
fn new_filter(doc: &Document, category: Category) -> ViewFilter {
    let filters = doc.filters().into_iter();
    let taken: Vec<_> = filters.filter_map(|id| doc.name(id).ok()).collect();
    let mut names = (1..).map(|n| format!("{} {n}", category.name()));
    let name = names.find(|n| !taken.contains(&n.as_str()));
    ViewFilter {
        name: name.expect("there is always another number"),
        category,
        rules: vec![],
    }
}

/// The building as a plan shows it, which is when it is finished unless the
/// plan is of another phase or of demolition.
pub fn model_in<'a>(
    doc: &Document,
    finished: &'a BuildingModel,
    moments: &'a BTreeMap<Moment, BuildingModel>,
    view: ElementId,
) -> &'a BuildingModel {
    let other = doc.moment_of(view).and_then(|m| moments.get(&m));
    other.unwrap_or(finished)
}

/// The level above another.
fn next_level(doc: &Document, level: ElementId) -> Option<ElementId> {
    let from = doc.elevation(level).ok()?;
    let mut above = doc.levels().into_iter();
    above.find(|l| doc.elevation(*l).is_ok_and(|e| e > from + 1.0))
}

fn tab_style(theme: &Theme, active: bool) -> container::Style {
    let palette = theme.extended_palette();
    if active {
        container::background(palette.background.base.color).color(palette.background.base.text)
    } else {
        container::Style::default().color(palette.background.base.text.scale_alpha(0.65))
    }
}

/// Where the pointer is in the window, and whether its left button is down.
struct Hand {
    at: Point,
    held: bool,
}

const AWAY: Hand = Hand {
    at: Point::ORIGIN,
    held: false,
};

/// Reads or changes it. It is kept here because widgets that are only pressed
/// do not say, and a message for every move would redraw everything.
#[cfg(not(test))]
fn with_hand<T>(does: impl FnOnce(&mut Hand) -> T) -> T {
    static HAND: std::sync::Mutex<Hand> = std::sync::Mutex::new(AWAY);
    does(&mut HAND.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Each test has a hand of its own, as many run at once.
#[cfg(test)]
fn with_hand<T>(does: impl FnOnce(&mut Hand) -> T) -> T {
    thread_local! {
        static HAND: std::cell::RefCell<Hand> = const { std::cell::RefCell::new(AWAY) };
    }
    HAND.with_borrow_mut(does)
}

fn is_held() -> bool {
    with_hand(|hand| hand.held)
}

fn pointer() -> Point {
    with_hand(|hand| hand.at)
}

fn global_input(event: Event, status: event::Status, _: window::Id) -> Option<Message> {
    match event {
        Event::Mouse(mouse::Event::CursorMoved { position }) => {
            with_hand(|hand| hand.at = position);
            None
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            with_hand(|hand| hand.held = true);
            None
        }
        // A tab drag ends wherever the button comes up, whoever else handled it.
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            with_hand(|hand| hand.held = false);
            Some(Message::Dock(dock::Message::Released))
        }
        // Something may have been copied in another meanwhile.
        Event::Window(window::Event::Focused) => Some(Message::Focused),
        // Help can be wanted in the middle of typing.
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
            if key == key::Key::Named(key::Named::F1) =>
        {
            Some(Message::Key(key, modifiers))
        }
        // A text field being edited keeps its own keys.
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
            if status == event::Status::Ignored =>
        {
            Some(Message::Key(key, modifiers))
        }
        _ => None,
    }
}

impl App {
    /// Which style lines are drawn in, or whether they are dashed without one if
    /// they can be.
    fn line_options(&self, style: Option<ElementId>, dashed: Option<bool>) -> Element<'_, Message> {
        let all = properties::line_styles(&self.doc);
        // One that has gone is no longer used.
        let style = style.filter(|s| self.doc.line_style(*s).is_ok());
        let shown = all.iter().find(|c| c.id == style).cloned();
        let styles = pick_list(all, shown, |c| Message::LineStyle(c.id))
            .text_size(12)
            .padding([3, 8]);
        let dashed = dashed.filter(|_| style.is_none()).map(|dashed| {
            checkbox(dashed)
                .label("Dashed")
                .size(14)
                .text_size(12)
                .on_toggle(Message::Dashed)
        });
        row![text("Line style").size(12), styles, dashed]
            .spacing(8)
            .align_y(Center)
            .into()
    }
}

/// Where a place in the 3D view looks from, and which way, in millimetres.
fn sight(view: &viewport::View, at: glam::Vec2, aspect: f32) -> ([f64; 3], [f64; 3]) {
    let ray = view.camera.ray(at, aspect);
    let eye = view.scene.place(ray.origin);
    let ahead = view.scene.place(ray.origin + ray.direction);
    (eye, [0, 1, 2].map(|i| ahead[i] - eye[i]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::Id;
    use iced::{Rectangle, Settings, Size};
    use iced_test::simulator::{self, Simulator};

    const SIZE: Size = Size::new(1600.0, 1110.0);

    /// Drives the app as the iced runtime does: events go through the real
    /// widgets, and the messages they produce go to `update`.
    struct Ui(App);

    impl Ui {
        fn new() -> Self {
            Self::with(sample::floors(2).unwrap())
        }

        fn with(doc: Document) -> Self {
            let mut ui = Self(App::with_document(doc, false));
            let redraw = window::Event::RedrawRequested(Instant::now());
            ui.act(|s| drop(s.simulate([Event::Window(redraw)])));
            assert!(ui.0.dock.drop_preview().is_none());
            ui
        }

        fn act(&mut self, run: impl FnOnce(&mut Simulator<'_, Message>)) {
            let messages: Vec<_> = {
                let mut simulator = Simulator::with_size(Settings::default(), SIZE, self.0.view());
                run(&mut simulator);
                simulator.into_messages().collect()
            };
            for message in messages {
                let _ = self.0.update(message);
            }
        }

        /// Sends one event with the pointer at `at`, then offers it to the app's
        /// own subscription, as the runtime would.
        fn event(&mut self, at: Point, event: Event) {
            let mut status = event::Status::Ignored;
            self.act(|s| {
                s.point_at(at);
                status = s.simulate([event.clone()])[0];
            });
            if let Some(message) = global_input(event, status, window::Id::unique()) {
                let _ = self.0.update(message);
            }
        }

        fn press(&mut self, at: Point, button: mouse::Button) {
            self.event(at, Event::Mouse(mouse::Event::ButtonPressed(button)));
        }

        fn release(&mut self, at: Point, button: mouse::Button) {
            self.event(at, Event::Mouse(mouse::Event::ButtonReleased(button)));
        }

        fn move_to(&mut self, at: Point) {
            self.event(at, Event::Mouse(mouse::Event::CursorMoved { position: at }));
        }

        fn key(&mut self, key: &str, modifiers: keyboard::Modifiers) {
            self.press_key(key::Key::Character(key.into()), modifiers);
        }

        fn named(&mut self, key: key::Named) {
            self.press_key(key::Key::Named(key), keyboard::Modifiers::empty());
        }

        fn type_keys(&mut self, keys: &str) {
            for c in keys.chars() {
                self.key(&c.to_string(), keyboard::Modifiers::empty());
            }
        }

        fn press_key(&mut self, key: key::Key, modifiers: keyboard::Modifiers) {
            self.event(
                Point::ORIGIN,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: key.clone(),
                    modified_key: key,
                    physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                    location: keyboard::Location::Standard,
                    modifiers,
                    text: None,
                    repeat: false,
                }),
            );
        }

        /// Moves to a point and clicks, as a hand would.
        fn click(&mut self, at: Point) {
            self.move_to(at);
            self.drag(at, at, keyboard::Modifiers::empty());
        }

        /// Presses at one point and releases at another, with keys held.
        /// All in one go, since widgets remember the press.
        fn drag(&mut self, from: Point, to: Point, held: keyboard::Modifiers) {
            let left = mouse::Button::Left;
            self.act(|s| {
                let keys = keyboard::Event::ModifiersChanged(held);
                s.point_at(from);
                s.simulate([Event::Keyboard(keys)]);
                s.simulate([Event::Mouse(mouse::Event::ButtonPressed(left))]);
                s.point_at(to);
                s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
                s.simulate([Event::Mouse(mouse::Event::ButtonReleased(left))]);
            });
            let _ = self.0.update(Message::Dock(dock::Message::Released));
        }

        fn selected(&self) -> usize {
            self.0.view.selected.len()
        }

        fn wall_tool(&mut self) -> &mut WallTool {
            match &mut self.0.tool {
                Some(Tool::Wall(tool)) => tool,
                _ => panic!("the wall tool is not active"),
            }
        }

        fn walls(&self) -> Vec<paramaxis_core::WallGeometry> {
            let walls = self.0.model.walls().values();
            walls.map(|w| w.geometry).collect()
        }

        fn centre_of(&mut self, label: &str) -> Point {
            let mut bounds = Rectangle::default();
            self.act(|s| bounds = s.find(label).expect(label).bounds());
            bounds.center()
        }

        /// Replaces a field's contents and presses Enter.
        fn enter(&mut self, field: &'static str, typed: &str) {
            self.act(|s| {
                s.click(Id::new(field)).expect(field);
                // Two more clicks make a triple click, which selects everything.
                s.simulate(simulator::click());
                s.simulate(simulator::click());
                s.typewrite(typed);
                s.tap_key(key::Named::Enter);
            });
        }

        fn select_first_wall(&mut self) -> ElementId {
            let wall = *self.0.model.walls().keys().next().unwrap();
            let schedule = self.0.doc.schedules()[0];
            let message = schedule::Message::Selected(0);
            let _ = self.0.update(Message::Schedule(schedule, message));
            assert!(self.0.view.selected.contains(&wall));
            wall
        }

        fn base_offset(&self, wall: ElementId) -> Value {
            let p = self.0.doc.parameter(wall, BuiltIn::BaseOffset).unwrap();
            p.value.unwrap()
        }
    }

    #[test]
    fn typing_in_properties_edits_the_model_and_undo_reverts_it() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        let before = ui.0.doc.clone();
        ui.enter("Base Offset", "150");
        assert_eq!(ui.base_offset(wall), Value::Length(150.0));
        assert_eq!(ui.0.doc.undo_names().next(), Some("Change Base Offset"));

        ui.key("z", keyboard::Modifiers::COMMAND);
        assert!(ui.0.doc.same_contents(&before));
        ui.key(
            "z",
            keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
        );
        assert_eq!(ui.base_offset(wall), Value::Length(150.0));
    }

    #[test]
    fn bad_input_changes_nothing_and_says_why() {
        let mut ui = Ui::new();
        ui.select_first_wall();
        let before = ui.0.doc.clone();
        ui.enter("Base Offset", "tall");
        assert!(ui.0.status().contains("not a valid Base Offset"));
        // Valid to type, but it would turn the wall upside down.
        ui.enter("Base Offset", "5 m");
        assert!(
            ui.0.status().starts_with("Not changed"),
            "{}",
            ui.0.status()
        );
        assert!(ui.0.doc.same_contents(&before));
    }

    #[test]
    fn leaving_the_palette_applies_what_was_typed() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        ui.act(|s| {
            s.click(Id::new("Mark")).unwrap();
            s.typewrite("W1");
        });
        assert_eq!(ui.0.drafts.len(), 1);
        let inside = ui.centre_of("Base Offset");
        ui.act(|s| {
            let moved = |position| Event::Mouse(mouse::Event::CursorMoved { position });
            s.point_at(inside);
            s.simulate([moved(inside)]);
            s.point_at(Point::new(1200.0, 381.0));
            s.simulate([moved(Point::new(1200.0, 381.0))]);
        });
        let mark = ui.0.doc.parameter(wall, BuiltIn::Mark).unwrap().value;
        assert_eq!(mark, Some(Value::Text("W1".into())));
        assert!(ui.0.drafts.is_empty());
    }

    /// Points in the empty part of the default layout's plan and 3D panes.
    const PLAN: Point = Point::new(700.0, 481.0);
    /// Where a place in the plan or an elevation is in the window, within a few
    /// pixels. It goes by their right edge.
    fn in_pane(at: Point, size: Size) -> Point {
        Point::new(1075.0 - size.width + at.x, 208.0 + at.y)
    }
    const VIEW_3D: Point = Point::new(1330.0, 481.0);

    #[test]
    fn clicking_a_wall_in_the_3d_view_selects_it() {
        let mut ui = Ui::new();
        ui.press(VIEW_3D, mouse::Button::Left);
        assert_eq!(ui.selected(), 1);
        ui.press(Point::new(1100.0, 226.0), mouse::Button::Left);
        assert_eq!(ui.selected(), 0);
    }

    #[test]
    fn hovering_and_clicking_in_a_plan_finds_walls() {
        let mut ui = Ui::new();
        let found = (0..60)
            .map(|i| Point::new(PLAN.x + i as f32 * 2.0, PLAN.y + 7.0))
            .find(|at| {
                ui.move_to(*at);
                ui.0.plans.values().any(|p| p.hovered().is_some())
            })
            .expect("a wall within a room's width");
        assert_eq!(ui.0.status(), "Walls : Basic Wall : Generic - 200mm");
        ui.click(found);
        let wall = *ui.0.view.selected.first().unwrap();
        assert_eq!(ui.0.doc.category(wall), Ok(paramaxis_core::Category::Walls));
    }

    #[test]
    fn walls_are_drawn_with_the_mouse_and_typed_lengths() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        assert!(ui.0.tool.is_some());
        ui.click(PLAN);
        assert!(ui.0.status().starts_with("Click the end"));
        // Nearly level, so it snaps level. The first click also fixed the zoom.
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 2.0));
        let first = ui.walls()[0].location_line;
        assert_eq!(first.start.y, first.end.y);
        assert!(first.end.x > first.start.x);

        // Straight down, to an exact length.
        ui.move_to(Point::new(PLAN.x + 151.0, PLAN.y + 90.0));
        ui.type_keys("1234");
        ui.named(key::Named::Enter);
        let second = ui.walls()[1].location_line;
        assert_eq!(second.start, first.end);
        assert!((second.length() - 1234.0).abs() < 1e-6);
        assert_eq!(second.end.x, second.start.x);
        assert!(second.end.y < second.start.y, "down the screen is south");
        assert_eq!(
            ui.0.doc.undo_names().collect::<Vec<_>>(),
            ["Wall - Line", "Wall - Line"]
        );

        // Esc ends the chain, then the tool. Undo works throughout.
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_some());
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert_eq!(ui.walls().len(), 1);
    }

    #[test]
    fn the_view_holds_still_while_drawing() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        let points = [
            (0.0, 0.0),
            (150.0, 0.0),
            (150.0, 120.0),
            (0.0, 120.0),
            (0.0, 0.0),
        ];
        for (x, y) in points {
            ui.click(Point::new(PLAN.x + x, PLAN.y + y));
        }
        let walls = ui.walls();
        assert_eq!(walls.len(), 4);
        // The last click landed back on the first, so the scale never moved.
        let (first, last) = (walls[0].location_line, walls[3].location_line);
        assert_eq!(first.start, last.end);
        assert!((walls[1].length() / walls[0].length() - 0.8).abs() < 0.05);
    }

    #[test]
    fn tool_options_apply_to_the_next_wall_and_persist() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        ui.enter("Height", "2700");
        ui.enter("BaseOffset", "150");
        ui.act(|s| drop(s.click("Rectangle").unwrap()));
        ui.click(PLAN);
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 100.0));
        assert_eq!(ui.walls().len(), 4);
        assert!(
            ui.walls()
                .iter()
                .all(|g| g.base_elevation == 150.0 && g.height() == 2700.0)
        );
        ui.type_keys("md");
        assert!(ui.0.tool.is_none());
        ui.type_keys("wa");
        assert_eq!(ui.wall_tool().settings.unconnected_height, 2700.0);
    }

    #[test]
    fn a_wall_the_plan_cannot_show_is_reported() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        ui.wall_tool().settings.direction = paramaxis_tools::Direction::Depth;
        ui.click(PLAN);
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y));
        assert_eq!(ui.walls().len(), 1);
        assert!(ui.0.status().contains("outside the range"));
    }

    #[test]
    fn shortcuts_survive_a_false_start() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("xwwa");
        assert!(ui.0.tool.is_some());
    }

    #[test]
    fn delete_removes_the_selection() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        ui.named(key::Named::Delete);
        assert!(ui.0.doc.wall_geometry(wall).is_err());
        assert_eq!(ui.selected(), 0);
        assert_eq!(ui.0.doc.undo_names().next(), Some("Delete Selection"));
    }

    #[test]
    fn the_browser_opens_plans_that_closing_forgets() {
        let mut ui = Ui::with(sample::empty().unwrap());
        assert_eq!(ui.0.plans.len(), 1);
        ui.act(|s| drop(s.click("L2").unwrap()));
        assert_eq!(ui.0.plans.len(), 2);
        ui.centre_of("Floor Plan: L2");
        let l2 = ui.0.doc.levels()[1];
        let closed = dock::Message::Closed(Panel::Plan(
            ui.0.doc.view_of(ViewKind::FloorPlan { level: l2 }).unwrap(),
        ));
        let _ = ui.0.update(Message::Dock(closed));
        assert_eq!(ui.0.plans.len(), 1);
    }

    #[test]
    fn dragging_a_tab_moves_its_panel() {
        let mut ui = Ui::new();
        let panes = ui.0.dock.panes.len();
        let history = ui.centre_of("History");
        // The middle of the Properties palette.
        let target = Point::new(175.0, 411.0);
        ui.press(history, mouse::Button::Left);
        ui.move_to(history);
        ui.move_to(target);
        assert!(ui.0.dock.drop_preview().is_some());
        ui.release(target, mouse::Button::Left);
        assert_eq!(ui.0.dock.panes.len(), panes);
        // It left the browser's tab bar for the one at the top.
        let (history, browser) = (ui.centre_of("History"), ui.centre_of("Project Browser"));
        assert!(history.y + 100.0 < browser.y);
    }

    #[test]
    fn only_rows_on_screen_are_built() {
        let mut ui = Ui::new();
        let mut rows = 0;
        ui.act(|s| {
            // Counts cells showing the type name, of which each row has one.
            let _ = s.find(|c: iced_test::selector::Candidate<'_>| {
                if let iced_test::selector::Candidate::Text { content, .. } = c {
                    rows += usize::from(content == "Generic - 200mm");
                }
                None::<iced_test::selector::Text>
            });
        });
        assert!(
            (5..60).contains(&rows),
            "{rows} of {}",
            ui.0.model.walls().len()
        );
    }

    /// A plan with a room drawn in it, and the corners it was drawn between.
    fn room() -> (Ui, [Point; 2]) {
        let mut ui = Ui::with(sample::empty().unwrap());
        let corners = [PLAN, Point::new(PLAN.x + 150.0, PLAN.y + 120.0)];
        ui.type_keys("wa");
        ui.act(|s| drop(s.click("Rectangle").unwrap()));
        for corner in corners {
            ui.click(corner);
        }
        ui.type_keys("md");
        (ui, corners)
    }

    #[test]
    fn boxes_select_by_direction() {
        let (mut ui, [a, b]) = room();
        let none = keyboard::Modifiers::empty();
        let around = [
            Point::new(a.x - 20.0, a.y - 20.0),
            Point::new(b.x + 20.0, b.y + 20.0),
        ];
        ui.drag(around[0], around[1], none);
        assert_eq!(ui.selected(), 4);
        // Only part of the room: nothing is wholly inside, but two walls are touched.
        let inside = Point::new(b.x - 40.0, b.y - 40.0);
        ui.drag(around[0], inside, none);
        assert_eq!(ui.selected(), 0);
        ui.drag(inside, around[0], none);
        assert_eq!(ui.selected(), 2);
        // Shift takes away and Ctrl adds.
        ui.drag(around[0], around[1], keyboard::Modifiers::CTRL);
        assert_eq!(ui.selected(), 4);
        let top = Point::new(a.x + 60.0, a.y);
        ui.drag(top, top, keyboard::Modifiers::SHIFT);
        assert_eq!(ui.selected(), 3);
        ui.drag(top, top, keyboard::Modifiers::CTRL);
        assert_eq!(ui.selected(), 4);
    }

    #[test]
    fn properties_edit_everything_selected_in_one_step() {
        let (mut ui, _) = room();
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls);
        ui.centre_of("Walls (4)");
        let steps = ui.0.doc.undo_names().count();
        ui.enter("Unconnected Height", "2400");
        assert!(ui.walls().iter().all(|g| g.height() == 2400.0));
        assert_eq!(ui.0.doc.undo_names().count(), steps + 1);
        // Differing values show blank, and passing through leaves them alone.
        let first = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("One", |t| {
            t.set_parameter(first, BuiltIn::UnconnectedHeight, Value::Length(2000.0))
        });
        let shared = ui.0.common.iter().find(|p| p.name == "Unconnected Height");
        assert_eq!(shared.unwrap().value, None);
        ui.act(|s| drop(s.click(Id::new("Unconnected Height")).unwrap()));
        ui.named(key::Named::Enter);
        assert_eq!(ui.walls()[0].height(), 2000.0);
        assert_eq!(ui.walls()[1].height(), 2400.0);
    }

    #[test]
    fn a_tool_asks_for_a_selection_if_there_is_none() {
        let (mut ui, [a, b]) = room();
        let length = |ui: &Ui| ui.walls().iter().map(|g| g.length()).sum::<f64>();
        let before = length(&ui);
        ui.type_keys("mv");
        assert!(ui.0.status().starts_with("Select"));
        ui.named(key::Named::Enter);
        assert!(ui.0.choosing, "nothing is selected yet");
        // The right-hand wall, moved outwards by 1 m.
        ui.click(Point::new(b.x, (a.y + b.y) / 2.0));
        assert_eq!(ui.selected(), 1);
        ui.named(key::Named::Enter);
        ui.click(Point::new(a.x, a.y - 100.0));
        ui.move_to(Point::new(a.x + 90.0, a.y - 101.0));
        ui.type_keys("1000");
        ui.named(key::Named::Enter);
        assert!((length(&ui) - before - 2000.0).abs() < 1e-6);
        assert!(ui.0.tool.is_none());
        assert_eq!(ui.selected(), 1);
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert!((length(&ui) - before).abs() < 1e-6);
    }

    #[test]
    fn copies_end_up_selected_and_settings_persist() {
        let (mut ui, [a, _]) = room();
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls.clone());
        ui.type_keys("co");
        ui.act(|s| drop(s.click("Constrain").unwrap()));
        ui.click(Point::new(a.x, a.y - 100.0));
        ui.click(Point::new(a.x + 200.0, a.y - 70.0));
        assert_eq!(ui.walls().len(), 8);
        assert_eq!(ui.selected(), 4);
        assert!(ui.0.view.selected.is_disjoint(&walls));
        // Constrained, so the copy is level with the original.
        let y = |i: usize| ui.walls()[i].location_line.start.y;
        assert_eq!(y(0), y(4));
        assert!(ui.0.modify_settings[&Op::Copy].constrain);
    }

    #[test]
    fn splitting_then_trimming_from_the_toolbar() {
        let (mut ui, [a, b]) = room();
        ui.0.tab = Tab::Modify;
        ui.act(|s| drop(s.click("Split").unwrap()));
        ui.click(Point::new(a.x + 60.0, a.y));
        assert_eq!(ui.walls().len(), 5);
        // Esc leaves at once, as nothing was picked.
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());
        ui.type_keys("of");
        ui.enter("Distance", "500");
        ui.click(Point::new(b.x + 8.0, (a.y + b.y) / 2.0));
        assert_eq!(ui.walls().len(), 6);
        assert!(ui.0.tool.is_some(), "Offset is ready to go again");
    }

    #[test]
    fn doors_and_windows_are_placed_and_turned() {
        let (mut ui, [a, b]) = room();
        ui.type_keys("dr");
        ui.centre_of("New Doors");
        let top = Point::new(a.x + 60.0, a.y - 6.0);
        ui.move_to(top);
        assert!(matches!(&ui.0.tool, Some(Tool::Opening(t)) if t.preview().is_some()));
        ui.click(top);
        // Clicking away from any wall does nothing.
        ui.click(Point::new(a.x + 60.0, a.y + 60.0));
        ui.type_keys("wn");
        ui.enter("Sill", "1000");
        ui.click(Point::new(b.x, (a.y + b.y) / 2.0));
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());

        let openings = |ui: &Ui| -> Vec<_> {
            let shapes = ui.0.model.walls().values();
            shapes.flat_map(|s| s.openings()).copied().collect()
        };
        let placed = openings(&ui);
        assert_eq!(placed.len(), 2);
        assert_eq!(
            (placed[0].category, placed[0].bottom),
            (Category::Doors, 0.0)
        );
        assert_eq!(
            (placed[1].category, placed[1].bottom),
            (Category::Windows, 1000.0)
        );
        assert!(placed[0].opens_out, "the pointer was outside the room");

        // Space takes a door through all four ways to open, and back.
        ui.click(Point::new(a.x + 60.0, a.y));
        assert_eq!(ui.0.view.selected.first(), Some(&placed[0].id));
        let ways: Vec<_> = (0..4)
            .map(|_| {
                ui.named(key::Named::Space);
                (openings(&ui)[0].opens_out, openings(&ui)[0].hinge_far)
            })
            .collect();
        assert_eq!(
            ways,
            [(true, true), (false, false), (false, true), (true, false)]
        );
    }

    #[test]
    fn types_are_edited_and_duplicated_from_properties() {
        let (mut ui, _) = room();
        let walls: Vec<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.select(Some(walls[0]));
        ui.act(|s| drop(s.click("Edit type").unwrap()));
        ui.centre_of("Type, used by 4");
        ui.enter("Width", "300");
        assert!(ui.walls().iter().all(|g| g.width == 300.0));

        // The copy goes to the selected wall alone.
        ui.act(|s| drop(s.click("Duplicate").unwrap()));
        ui.centre_of("Type, used by 1");
        ui.enter("Type Name", "Thin");
        ui.enter("Width", "100");
        let widths: Vec<_> = ui.walls().iter().map(|g| g.width).collect();
        assert_eq!(widths.iter().filter(|w| **w == 100.0).count(), 1);
        let kind = ui.0.doc.type_of(walls[0]).unwrap();
        assert_eq!(ui.0.doc.name(kind), Ok("Thin"));
        ui.act(|s| drop(s.click("Done").unwrap()));
        ui.centre_of("Walls (1)");
        // Undoing past the copy leaves nothing pointing at it.
        for _ in 0..4 {
            ui.key("z", keyboard::Modifiers::COMMAND);
        }
        assert!(ui.walls().iter().all(|g| g.width == 200.0));
    }

    #[test]
    fn projects_without_door_families_get_one() {
        let mut ui = Ui::with(sample::floors(1).unwrap());
        assert!(ui.0.doc.types_in(Category::Doors).is_empty());
        ui.type_keys("dr");
        assert!(sample::missing(&ui.0.doc, Category::Doors).is_empty());
    }

    /// Picks the outside faces of all four walls of [`room`].
    fn pick_room(ui: &mut Ui, [a, b]: [Point; 2]) {
        ui.act(|s| drop(s.click("Pick walls").unwrap()));
        let (x, y) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        for at in [
            (x, a.y - 8.0),
            (b.x + 8.0, y),
            (x, b.y + 8.0),
            (a.x - 8.0, y),
        ] {
            ui.click(Point::new(at.0, at.1));
        }
    }

    #[test]
    fn a_floor_is_sketched_from_walls_and_edited() {
        let (mut ui, corners) = room();
        ui.type_keys("fl");
        ui.centre_of("New Floors");
        pick_room(&mut ui, corners);
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        let floor = *ui.0.view.selected.first().unwrap();
        let outside: f64 = {
            let g = ui.walls();
            (g[0].length() + 200.0) * (g[1].length() + 200.0)
        };
        let area = |ui: &Ui| ui.0.doc.slab_shape(floor).unwrap().area();
        assert!((area(&ui) - outside).abs() < 1.0);
        ui.centre_of("Floors (1)");
        ui.enter("Height Offset From Level", "-50");
        assert_eq!(ui.0.doc.slab_offset(floor), Ok(-50.0));

        // Cut a hole in it.
        ui.act(|s| drop(s.click("Edit boundary").unwrap()));
        ui.act(|s| drop(s.click("Rectangle").unwrap()));
        let [a, b] = corners;
        ui.click(Point::new(a.x + 40.0, a.y + 40.0));
        ui.click(Point::new(b.x - 40.0, b.y - 40.0));
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        assert!(area(&ui) < outside);
        assert_eq!(ui.0.doc.undo_names().next(), Some("Edit Boundary"));
    }

    #[test]
    fn sketches_are_left_only_on_purpose() {
        let (mut ui, [a, _]) = room();
        let before = ui.0.doc.clone();
        ui.type_keys("rf");
        ui.click(Point::new(a.x - 100.0, a.y));
        ui.click(Point::new(a.x - 100.0, a.y + 60.0));
        // Neither Esc, nor another tool, nor a new project throws it away.
        for _ in 0..3 {
            ui.named(key::Named::Escape);
        }
        ui.type_keys("wa");
        let _ = ui.0.update(Message::File(files::Message::New));
        assert!(matches!(&ui.0.tool, Some(Tool::Sketch(s)) if s.lines().len() == 1));
        assert!(ui.0.status().contains("sketch"));
        // Undo belongs to the sketch while it is open.
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert!(matches!(&ui.0.tool, Some(Tool::Sketch(s)) if s.lines().is_empty()));
        ui.key(
            "z",
            keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
        );
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        assert!(ui.0.status().contains("closed loops"), "{}", ui.0.status());
        ui.act(|s| drop(s.click("✗ Cancel").unwrap()));
        assert!(ui.0.tool.is_none());
        assert!(ui.0.doc.same_contents(&before));
    }

    #[test]
    fn tab_steps_through_what_overlaps() {
        let (mut ui, corners) = room();
        ui.type_keys("fl");
        pick_room(&mut ui, corners);
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        let floor = *ui.0.view.selected.first().unwrap();
        ui.0.select(None);
        // On the outside face, where the wall and the floor's edge coincide.
        let [a, b] = corners;
        let edge = Point::new((a.x + b.x) / 2.0, a.y - 4.0);
        ui.move_to(edge);
        assert!(ui.0.status().starts_with("Walls"));
        ui.named(key::Named::Tab);
        assert!(ui.0.status().starts_with("Floors"), "{}", ui.0.status());
        ui.click(edge);
        assert_eq!(ui.0.view.selected.first(), Some(&floor));
    }

    /// Finds the height on screen where clicking picks an element, in the pane
    /// that plans and elevations share.
    fn height_of(ui: &mut Ui, id: ElementId) -> f32 {
        (216..800)
            .step_by(3)
            .map(|y| y as f32)
            .find(|y| {
                ui.press(Point::new(420.0, *y), mouse::Button::Left);
                ui.release(Point::new(420.0, *y), mouse::Button::Left);
                ui.0.view.selected.contains(&id)
            })
            .expect("it is somewhere in the pane")
    }

    #[test]
    fn levels_are_added_and_dragged_in_an_elevation() {
        let (mut ui, _) = room();
        ui.type_keys("ll");
        ui.centre_of("Elevation: South");
        ui.type_keys("6000");
        ui.named(key::Named::Enter);
        assert!(ui.0.status().contains("Added L3"), "{}", ui.0.status());
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());
        let levels = ui.0.doc.levels();
        assert_eq!(ui.0.doc.elevation(levels[2]), Ok(6000.0));
        ui.centre_of("L3");

        let y = height_of(&mut ui, levels[2]);
        let (from, to) = (Point::new(420.0, y), Point::new(420.0, y - 40.0));
        ui.drag(from, to, keyboard::Modifiers::empty());
        let moved = ui.0.doc.elevation(levels[2]).unwrap();
        assert!(moved > 6000.0 && moved % 10.0 == 0.0, "{moved}");
        assert_eq!(ui.0.doc.undo_names().next(), Some("Move Level"));
        // A click alone moves nothing.
        ui.drag(to, to, keyboard::Modifiers::empty());
        assert_eq!(ui.0.doc.elevation(levels[2]), Ok(moved));
    }

    #[test]
    fn planes_slope_where_they_are_drawn_in_an_elevation() {
        use paramaxis_core::Point2;
        let (mut ui, _) = room();
        let source = Source::Facing(Facing::South);
        ui.0.dock.open(Panel::Elevation(source));
        ui.0.sync_views();
        ui.named(key::Named::Escape);
        ui.move_to(PLAN);
        ui.type_keys("rp");
        assert!(ui.0.notice.is_none(), "{}", ui.0.status());
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Elevation(source, m)));
        let click = |ui: &mut Ui, x: f64, z: f64| {
            let at = Point2::new(x, z);
            send(ui, elevation::Message::Drawing(at, 20.0));
            send(ui, elevation::Message::Drew(at, 20.0));
        };
        // Nearly level is level.
        click(&mut ui, -3000.0, 3400.0);
        click(&mut ui, -1000.0, 3410.0);
        // A slope can be typed.
        click(&mut ui, -3000.0, 6000.0);
        let on = elevation::Message::Drawing(Point2::new(-1000.0, 9000.0), 20.0);
        send(&mut ui, on);
        ui.type_keys("45");
        ui.named(key::Named::Enter);
        let planes = ui.0.doc.sloping_planes();
        assert_eq!(planes.len(), 2, "{}", ui.0.status());
        assert_eq!(planes[0].2, [3400.0; 2]);
        let ([a, b], long) = (planes[1].2, planes[1].1.length());
        assert!(((b - a) - long).abs() < 1.0, "{a} to {b} over {long}");
        // Straight up makes one that plans show too.
        let before = ui.0.doc.reference_planes().len();
        click(&mut ui, -3500.0, 0.0);
        click(&mut ui, -3495.0, 3000.0);
        assert_eq!(ui.0.doc.reference_planes().len(), before + 1);
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);

        // The level one is clicked, and goes up by dragging it.
        let level = planes[0].0;
        let place = |ui: &Ui, x: f64, z: f64| {
            let on = &ui.0.elevations[&source];
            let size = on.seen.get();
            in_pane(on.transform(size).to_screen(Point2::new(x, z), size), size)
        };
        ui.move_to(PLAN);
        let from = place(&ui, -500.0, 3400.0);
        ui.click(from);
        assert!(ui.0.view.selected.contains(&level), "{}", ui.0.status());
        let to = place(&ui, -400.0, 3650.0);
        ui.drag(from, to, keyboard::Modifiers::empty());
        let height = ui.0.doc.plane_height(level).unwrap();
        assert!(height > 3500.0 && height < 3750.0, "{height}");
        // And can be drawn on in plans.
        let on = ui.0.doc.surface(&WorkPlane::Datum(level)).unwrap();
        assert_eq!(on, paramaxis_core::Surface::Flat(height));
    }

    #[test]
    fn names_of_levels_are_dragged_aside() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.open_view(Panel::Elevation(Source::Facing(Facing::South)));
        ui.0.sync_views();
        let l2 = ui.0.doc.levels()[1];
        let y = height_of(&mut ui, l2);
        // The name is by the right edge of the pane, wherever that is.
        let on_name = |ui: &mut Ui, up: f32| {
            let mut across = (420..1500).rev().step_by(6).map(|x| x as f32);
            let at = across.find_map(|x| {
                ui.0.select(None);
                let at = Point::new(x, y - up);
                ui.drag(at, at, keyboard::Modifiers::empty());
                ui.0.view.selected.contains(&l2).then_some(at)
            });
            at.expect("the name is somewhere")
        };
        let none = keyboard::Modifiers::empty();
        let at = on_name(&mut ui, 10.0);
        let at = Point::new(at.x - 20.0, at.y);
        ui.drag(at, Point::new(at.x, at.y - 30.0), none);
        let elbow = |ui: &Ui| ui.0.doc.level_elbows(l2).unwrap();
        assert_eq!(elbow(&ui), [0.0, 10.0]);
        assert_eq!(ui.0.doc.undo_names().next(), Some("Move Level Name"));
        assert_eq!(ui.0.doc.elevation(l2), Ok(3000.0), "the level stays");
        // Nearly back is all the way back.
        let up = Point::new(at.x, at.y - 30.0);
        ui.drag(up, Point::new(at.x, at.y - 2.0), none);
        assert_eq!(elbow(&ui), [0.0, 0.0]);
    }

    #[test]
    fn things_are_dragged_in_an_elevation() {
        use crate::settings::Switch;
        type Shape = paramaxis_core::WallShape;
        let (mut ui, _) = room();
        let line_of = |w: &Shape| w.geometry.location_line;
        let walls = ui.0.model.walls().iter();
        let walls = walls.filter(|(_, w)| (line_of(w).start.y - line_of(w).end.y).abs() < 1.0);
        let (wall, shape) = walls
            .min_by(|a, b| line_of(a.1).start.y.total_cmp(&line_of(b.1).start.y))
            .unwrap();
        let (wall, line) = (*wall, line_of(shape));
        let level = ui.0.doc.levels()[0];
        let type_id = ui.0.doc.types_in(Category::Windows)[0];
        let mut window = None;
        ui.0.change("Window", |t| {
            window = Some(t.place_opening(&paramaxis_core::OpeningPlacement {
                type_id,
                host: wall,
                level,
                along: line.length() / 2.0,
                sill: 900.0,
                opens_out: true,
                hinge_far: false,
            })?);
            Ok(())
        });
        let window = window.unwrap();
        let source = Source::Facing(Facing::South);
        ui.0.dock.open(Panel::Elevation(source));
        ui.0.sync_views();
        ui.named(key::Named::Escape);
        ui.move_to(PLAN);
        let hole = |ui: &Ui| {
            let wall = &ui.0.model.walls()[&wall];
            let o = wall.openings().iter().find(|o| o.id == window).unwrap();
            (o.from, o.bottom, (o.bottom + o.top) / 2.0)
        };
        let place = |ui: &Ui, x: f64, z: f64| {
            let on = &ui.0.elevations[&source];
            let size = on.seen.get();
            in_pane(
                on.transform(size)
                    .to_screen(paramaxis_core::Point2::new(x, z), size),
                size,
            )
        };
        let none = keyboard::Modifiers::empty();
        let middle = (line.start.x + line.end.x) / 2.0;
        let before = hole(&ui);
        let at = place(&ui, middle, before.2);
        let to = place(&ui, middle, before.2 + 400.0);

        // The first click selects, and only then does it move.
        ui.drag(at, to, none);
        assert_eq!((hole(&ui), ui.selected()), (before, 0));
        ui.click(at);
        assert!(ui.0.view.selected.contains(&window), "{}", ui.0.status());
        assert_eq!(hole(&ui), before);
        ui.drag(at, at, none);
        assert_eq!((hole(&ui), ui.selected()), (before, 1));
        let steps = ui.0.doc.undo_names().count();
        ui.drag(at, to, none);
        let up = hole(&ui);
        assert!((up.1 - before.1 - 400.0).abs() < 150.0, "{up:?} {before:?}");
        assert!((up.0 - before.0).abs() < 0.01);
        assert_eq!(ui.0.doc.undo_names().count(), steps + 1);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(hole(&ui), before);

        // A distance typed on the way is how far it goes.
        let left = mouse::Button::Left;
        let key = |key: keyboard::Key| {
            let text = match &key {
                keyboard::Key::Character(c) => Some(c.clone()),
                _ => None,
            };
            Event::Keyboard(keyboard::Event::KeyPressed {
                modified_key: key.clone(),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: none,
                repeat: false,
                key,
                text,
            })
        };
        ui.act(|s| {
            s.point_at(at);
            s.simulate([Event::Mouse(mouse::Event::ButtonPressed(left))]);
            s.point_at(to);
            s.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
            s.simulate(["2", "5", "7", "9"].map(|c| key(keyboard::Key::Character(c.into()))));
            s.simulate([key(keyboard::Key::Named(key::Named::Backspace))]);
            s.simulate([key(keyboard::Key::Named(key::Named::Enter))]);
            s.simulate([Event::Mouse(mouse::Event::ButtonReleased(left))]);
        });
        assert!(
            (hole(&ui).1 - before.1 - 257.0).abs() < 0.01,
            "{:?}",
            hole(&ui)
        );
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));

        // A box drawn rightwards takes what is inside it, and leftwards also
        // what it touches. The wall behind cannot be seen, and is left.
        let (a, b) = (
            place(&ui, middle - 1000.0, before.2 + 900.0),
            place(&ui, middle + 1000.0, before.2 - 900.0),
        );
        ui.drag(a, b, none);
        assert_eq!(*ui.0.view.selected, [window].into());
        ui.drag(b, a, none);
        assert_eq!(*ui.0.view.selected, [window, wall].into());
        ui.drag(a, b, keyboard::Modifiers::SHIFT);
        assert_eq!(*ui.0.view.selected, [wall].into());

        // Grids can be picked, and go across only.
        let mut grid = None;
        let x = middle - 1200.0;
        ui.0.change("Grid", |t| {
            let at = paramaxis_core::Point2::new;
            let line = paramaxis_core::Line2::new(at(x, -5e3), at(x, 5e3));
            grid = Some(t.create_grid(None, line)?);
            Ok(())
        });
        let at_grid = place(&ui, x, 1500.0);
        ui.click(at_grid);
        assert_eq!(*ui.0.view.selected, [grid.unwrap()].into());
        ui.drag(at_grid, place(&ui, x + 700.0, 1600.0), none);
        let grids = ui.0.doc.grids();
        assert!((grids[0].1.start.x - x - 700.0).abs() < 200.0, "{grids:?}");
        assert!((grids[0].1.start.x - x).abs() > 1.0);

        // A wall takes it along, without being selected first if so switched.
        ui.named(key::Named::Escape);
        let drags = Preference::Switch(Switch::Drags);
        let _ = ui.0.update(Message::Preference(drags));
        let shown = |ui: &Ui| {
            let g = &ui.0.model.walls()[&wall].geometry;
            (g.location_line.start.x, g.base_elevation)
        };
        let was = shown(&ui);
        let at = place(&ui, middle - 1500.0, 1500.0);
        ui.drag(at, place(&ui, middle - 1500.0, 2300.0), none);
        let now = shown(&ui);
        assert_eq!(now.0, was.0, "{}", ui.0.status());
        assert!((now.1 - was.1 - 800.0).abs() < 150.0, "{now:?}");
        assert!((hole(&ui).1 - before.1 - (now.1 - was.1)).abs() < 0.01);
        assert_eq!(ui.selected(), 1);
    }

    #[test]
    fn deleting_levels_warns_and_spares_the_last() {
        let (mut ui, _) = room();
        let levels = ui.0.doc.levels();
        ui.0.set_selection(levels.iter().copied().collect());
        ui.named(key::Named::Delete);
        assert_eq!(ui.0.doc.levels().len(), 2);
        assert!(ui.0.status().contains("at least one level"));
        ui.0.select(Some(levels[0]));
        ui.named(key::Named::Delete);
        assert!(
            ui.0.status().contains("Also deleted 4"),
            "{}",
            ui.0.status()
        );
        assert!(ui.0.plans.is_empty(), "its plan has closed");
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert_eq!(ui.walls().len(), 4);
    }

    #[test]
    fn a_section_cuts_the_building_and_picks_what_it_cuts() {
        let (mut ui, [a, b]) = room();
        ui.act(|s| drop(s.click("View").unwrap()));
        ui.act(|s| drop(s.click("Section").unwrap()));
        let y = (a.y + b.y) / 2.0;
        ui.click(Point::new(a.x - 60.0, y));
        ui.click(Point::new(b.x + 60.0, y));
        assert!(ui.0.status().contains("Added Section 1"));
        ui.named(key::Named::Escape);
        ui.act(|s| drop(s.click("Section 1").unwrap()));
        ui.centre_of("Section: Section 1");
        let source = Source::Section(ui.0.doc.sections()[0]);
        assert!(ui.0.elevations.contains_key(&source));

        // Across the view it meets a cut wall, the wall behind, and a cut wall.
        let mut met = vec![];
        for x in (360..1060).step_by(4) {
            ui.click(Point::new(x as f32, 481.0));
            let picked = ui.0.view.selected.first().copied();
            if picked.is_some() && met.last() != Some(&picked) {
                met.push(picked);
            }
        }
        assert_eq!(met.len(), 3, "{met:?}");
        // Deleting the section closes its view.
        ui.0.select(Some(ui.0.doc.sections()[0]));
        ui.named(key::Named::Delete);
        assert!(ui.0.elevations.is_empty());
    }

    #[test]
    fn details_are_drawn_on_drafting_views() {
        let (mut ui, _) = room();
        let _ = ui.0.update(Message::Tab(Tab::View));
        ui.act(|s| drop(s.click("Drafting view").unwrap()));
        let id = ui.0.doc.drafting_views()[0];
        let source = Source::Section(id);
        assert!(ui.0.dock.is_visible(Panel::Elevation(source)));
        // Its name is ready to type.
        assert_eq!(ui.0.browser.renaming, Some((id, "Drafting 1".into())));
        let _ = ui.0.update(Message::Browser(browser::Message::Renamed));

        // Nothing of the building is there, whatever there is.
        assert!(!ui.0.model.walls().is_empty());
        let (model, scene) = &ui.0.partial[&source];
        assert!(model.walls().is_empty() && scene.is_empty());
        let view = &ui.0.elevations[&source];
        let (corners, lines) = view.guides();
        assert!(view.is_blank() && corners.is_empty() && lines.is_empty());

        // It stays still while it is drawn on.
        ui.centre_of("Drafting View: Drafting 1");
        ui.move_to(PLAN);
        let size = ui.0.elevations[&source].seen.get();
        let before = ui.0.elevations[&source].transform(size);
        ui.0.run(Command::Draft(DraftKind::Line));
        for x in [200.0, 900.0] {
            let at = paramaxis_core::Point2::new(x, 300.0);
            let drew = elevation::Message::Drew(at, 1.0);
            let _ = ui.0.update(Message::Elevation(source, drew));
        }
        ui.named(key::Named::Enter);
        let side = paramaxis_core::Side::Section(id);
        assert_eq!(ui.0.doc.drawn_on(side, 10.0).len(), 1);
        let after = ui.0.elevations[&source].transform(size);
        assert!((before.scale() - after.scale()).abs() < 1e-9);

        // What is built cannot go on it.
        ui.0.run(Command::ModelLine);
        let drew = elevation::Message::Drew(paramaxis_core::Point2::new(0.0, 0.0), 1.0);
        let _ = ui.0.update(Message::Elevation(source, drew));
        assert!(
            ui.0.status().contains("only to draw on"),
            "{}",
            ui.0.status()
        );

        // On a sheet it is as large as what is drawn.
        let viewport = paramaxis_core::Viewport {
            view: paramaxis_core::Placed::Section(id),
            at: paramaxis_core::Point2::new(100.0, 100.0),
            scale: 10,
            part: None,
        };
        let sheet = paramaxis_core::Sheet::default();
        let (doc, model, scene) = (&ui.0.doc, &ui.0.model, &ui.0.scene);
        let drawing = crate::drawing::of(doc, model, scene, &sheet, &viewport);
        let (low, high) = drawing.bounds().unwrap();
        assert!((high.x - low.x - 70.0).abs() < 1.0, "{low:?} {high:?}");
        assert!(high.y - low.y < 1.0);
    }

    #[test]
    fn standards_are_copied_from_other_projects() {
        use crate::bring::Other;
        use crate::standards::Message as M;
        let (mut ui, _) = room();
        let mut other = Document::new();
        other
            .transact("Standards", |t| {
                t.duplicate_type(t.default_wall_type(), "Boundary wall")?;
                let mut weights = t.line_weights();
                weights.perspective[0] += 0.1;
                t.set_line_weights(weights)
            })
            .unwrap();
        let wanted = other.line_weights();
        let other = std::sync::Arc::new(Other {
            name: "Office".into(),
            doc: other,
        });
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Standards(m)));
        };
        let has_type = |ui: &Ui| {
            let walls = ui.0.doc.types_in(Category::Walls);
            walls
                .iter()
                .any(|w| ui.0.doc.name(*w) == Ok("Boundary wall"))
        };
        // Those that are here already are asked about first.
        for (answer, overwrite) in [("New only", false), ("Overwrite", true)] {
            send(&mut ui, M::Read(Ok(Some(other.clone()))));
            ui.choose("Choose all");
            send(&mut ui, M::Copy);
            assert!(ui.0.review.page.is_some(), "it waits for an answer");
            ui.choose(answer);
            assert_eq!(ui.0.review.page, None);
            assert!(ui.0.status().contains("Office"), "{}", ui.0.status());
            assert!(has_type(&ui));
            assert_eq!(ui.0.doc.line_weights() == wanted, overwrite);
        }
        let _ = ui.0.update(Message::History(history::Message::Undo(2)));
        assert!(!has_type(&ui));
    }

    #[test]
    fn views_are_brought_in_from_other_projects() {
        use crate::bring::{Message as M, Other};
        let (mut ui, _) = room();
        let mut other = Document::new();
        let legend = other
            .transact("Key", |t| {
                let legend = t.create_legend(Some("Key"), 20)?;
                let kind = t.duplicate_type(t.default_wall_type(), "Boundary wall")?;
                let symbol = Symbol {
                    kind,
                    at: paramaxis_core::Point2::new(0.0, 0.0),
                    view: SymbolView::Plan,
                    length: 1000.0,
                };
                t.create_symbol(legend, symbol)?;
                Ok(legend)
            })
            .unwrap();
        let other = std::sync::Arc::new(Other {
            name: "Library".into(),
            doc: other,
        });
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Bring(m)));
        };
        send(&mut ui, M::Read(Ok(Some(other))));
        ui.choose("Key");
        // The tab has the same name as the button.
        send(&mut ui, M::Insert);
        assert!(ui.0.status().contains("Library"), "{}", ui.0.status());
        let legends = ui.0.doc.legends();
        assert_eq!(legends.len(), 1);
        let source = Source::Section(legends[0]);
        assert!(ui.0.dock.is_visible(Panel::Elevation(source)));
        let walls = ui.0.doc.types_in(Category::Walls);
        let is_there = |id: &ElementId| ui.0.doc.name(*id) == Ok("Boundary wall");
        assert!(walls.iter().any(is_there));
        assert_ne!(legends[0], legend, "the numbers are its own");

        // Within the project it is copied from the browser.
        let _ = ui.0.update(Message::DuplicateWhole(legends[0]));
        let copy = ui.0.doc.legends()[1];
        assert_eq!(ui.0.doc.name(copy), Ok("Key 2"));
        let side = paramaxis_core::Side::Section(copy);
        assert_eq!(ui.0.doc.drawn_on(side, 20.0).len(), 1);
        assert!(ui.0.browser.renaming.is_some());

        // So are elevations, which have a menu for it.
        let south = Panel::Elevation(Source::Facing(Facing::South));
        let items = ui.0.node_items(browser::Node::View(south));
        let copy = items.into_iter().find_map(|i| match i {
            Item::Action { label, message, .. } if label == "Duplicate with writing" => message,
            _ => None,
        });
        let _ = ui.0.update(copy.unwrap());
        let copy = *ui.0.doc.sections().last().unwrap();
        let shown = Panel::Elevation(Source::Section(copy));
        assert!(ui.0.dock.is_visible(shown));
        assert_eq!(shown.title(&ui.0.doc), "Elevation: South (copy)");
        ui.named(key::Named::Escape);

        // Sheets are too, and the copy opens.
        ui.0.add_sheet();
        let sheet = ui.0.doc.sheets()[0];
        let items = ui.0.node_items(browser::Node::View(Panel::Sheet(sheet)));
        let copy = items.into_iter().find_map(|i| match i {
            Item::Action { label, message, .. } if label == "Duplicate with views" => message,
            _ => None,
        });
        let _ = ui.0.update(copy.unwrap());
        let copy = *ui.0.doc.sheets().last().unwrap();
        assert!(copy != sheet && ui.0.dock.is_visible(Panel::Sheet(copy)));

        // A file that cannot be read says so.
        send(&mut ui, M::Read(Err("it is not a project".into())));
        assert!(ui.0.status().contains("Not opened"));
    }

    #[test]
    fn legends_show_types_that_are_not_built() {
        let (mut ui, _) = room();
        // There is nowhere for one to go yet.
        ui.0.run(Command::Draft(DraftKind::Symbol));
        assert!(ui.0.status().contains("legend"), "{}", ui.0.status());
        let _ = ui.0.update(Message::Tab(Tab::View));
        ui.act(|s| drop(s.click("Legend").unwrap()));
        let id = ui.0.doc.legends()[0];
        let source = Source::Section(id);
        assert!(ui.0.dock.is_visible(Panel::Elevation(source)));
        let _ = ui.0.update(Message::Browser(browser::Message::Renamed));

        ui.0.run(Command::Draft(DraftKind::Symbol));
        let door = ui.0.doc.types_in(Category::Doors)[0];
        let built = ui.0.doc.instances_of(door).len();
        let _ =
            ui.0.update(Message::Symbol((door, SymbolView::Front, 1000.0)));
        let at = paramaxis_core::Point2::new(1000.0, 0.0);
        let over = elevation::Message::Drawing(at, 1.0);
        let _ = ui.0.update(Message::Elevation(source, over));
        let Some(Tool::Draft(tool, _)) = &ui.0.tool else {
            panic!("it is put away");
        };
        assert!(!tool.preview().unwrap().fills.is_empty());
        let drew = elevation::Message::Drew(at, 1.0);
        let _ = ui.0.update(Message::Elevation(source, drew));
        assert_eq!(ui.0.doc.instances_of(door).len(), built);
        let side = paramaxis_core::Side::Section(id);
        let drawn = ui.0.doc.drawn_on(side, 50.0);
        assert_eq!(drawn.len(), 1, "{}", ui.0.status());

        // It can be changed from Properties.
        ui.0.run(Command::Select);
        let symbol = drawn[0].0;
        ui.0.select(Some(symbol));
        let to = (door, SymbolView::Plan, 2000.0);
        let _ =
            ui.0.update(Message::Properties(properties::Message::Symbol(symbol, to)));
        let now = ui.0.doc.draft(symbol).unwrap();
        assert!(matches!(now, paramaxis_core::Draft::Symbol(s) if s.view == SymbolView::Plan));
    }

    #[test]
    fn elevations_are_placed_in_rooms() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.act(|s| drop(s.click("View").unwrap()));
        ui.act(|s| drop(s.click("Elevation").unwrap()));
        assert!(matches!(&ui.0.tool, Some(Tool::Eye(t)) if t.kind == EyeKind::Elevation));
        let at = Point::new(a.x + (b.x - a.x) * 0.3, (a.y + b.y) / 2.0);
        ui.click(at);
        assert!(
            ui.0.status().contains("Added Elevation 1 - a"),
            "{}",
            ui.0.status()
        );
        ui.named(key::Named::Escape);
        let id = ui.0.doc.sections()[0];
        // The wall on the left is the nearest. Its mark is picked by the arrow.
        let (_, (x, _)) = ui.0.doc.elevation_mark(id).unwrap();
        assert!(x < -0.99, "{x}");
        ui.click(Point::new(at.x - 4.0, at.y));
        assert!(ui.0.view.selected.contains(&id), "{}", ui.0.status());
        ui.choose("Right");
        assert_eq!(ui.0.doc.elevations_with(id).len(), 2, "{}", ui.0.status());
        ui.choose("Right");
        assert_eq!(ui.0.doc.elevations_with(id).len(), 1);
        // It opens with the wall in it, and is listed with the elevations.
        let panel = ui.0.view_of_mark(id).unwrap();
        assert_eq!(panel.title(&ui.0.doc), "Elevation 1 - a");
        ui.0.open_view(panel);
        let elevation = &ui.0.elevations[&Source::Section(id)];
        assert!(elevation.frame.is_some());
        ui.centre_of("Elevation 1 - a");
        // It has a scale, which what is written on it goes by.
        let side = paramaxis_core::Side::Section(id);
        let scale = properties::Message::SideScale(side, 20);
        let _ = ui.0.update(Message::Properties(scale));
        assert_eq!(ui.0.elevations[&Source::Section(id)].scale, 20);
    }

    #[test]
    fn marks_are_drawn_for_views_there_are_already() {
        use paramaxis_core::{Draft, MarkShape, Placed};
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.front_plan().unwrap();
        let mut detail = None;
        ui.0.change("Detail", |t| {
            detail = Some(t.create_drafting_view(Some("Eaves"), 10)?);
            Ok(())
        });
        let detail = Placed::Section(detail.unwrap());
        ui.0.run(Command::Draft(DraftKind::Reference));
        ui.choose("Callout");
        let _ = ui.0.update(Message::ReferNext(detail));
        let (from, to) = (
            Point::new(a.x + 30.0, a.y + 30.0),
            Point::new(a.x + 90.0, a.y + 80.0),
        );
        ui.click(from);
        ui.click(to);
        let marks = |ui: &Ui| -> Vec<(ElementId, Draft)> {
            let all = ui.0.doc.annotations(plan, &ui.0.model).into_iter();
            all.filter_map(|(id, _)| Some((id, ui.0.doc.draft(id)?.clone())))
                .collect()
        };
        let shape_of = |draft: &Draft| match draft {
            Draft::Reference { to, mark, .. } => (*to, mark.map(|m| m.shape)),
            other => panic!("{other:?}"),
        };
        let made = marks(&ui);
        assert_eq!(made.len(), 1, "{}", ui.0.status());
        let is = (Some(detail), Some(MarkShape::Callout));
        assert_eq!(shape_of(&made[0].1), is);
        // The tool goes on, for another that looks to the same view.
        ui.choose("Section");
        ui.click(Point::new(b.x - 60.0, a.y + 40.0));
        ui.click(Point::new(b.x - 60.0, a.y + 100.0));
        let is = (Some(detail), Some(MarkShape::Section));
        assert_eq!(shape_of(&marks(&ui)[1].1), is, "{}", ui.0.status());

        // Ends and corners are dragged, and a section is turned round.
        ui.0.run(Command::Select);
        let ends = |ui: &Ui, i: usize| match marks(ui)[i].1 {
            Draft::Reference { at, mark, .. } => [at, mark.unwrap().end],
            _ => unreachable!("they are all references"),
        };
        let (none, was) = (keyboard::Modifiers::empty(), ends(&ui, 0));
        ui.click(Point::new((from.x + to.x) / 2.0, from.y));
        ui.drag(to, Point::new(to.x + 20.0, to.y + 15.0), none);
        let now = ends(&ui, 0);
        assert_eq!(now[0], was[0], "{}", ui.0.status());
        assert!(
            now[1].x > was[1].x && now[1].y < was[1].y,
            "{now:?} {was:?}"
        );
        let corner = Point::new(to.x + 20.0, from.y);
        ui.drag(corner, Point::new(to.x, from.y - 5.0), none);
        let last = ends(&ui, 0);
        assert!((last[0].x, last[1].y) == (now[0].x, now[1].y));
        assert!(last[1].x < now[1].x && last[0].y > now[0].y);
        ui.0.doc.undo(2);
        ui.0.model_changed();
        assert_eq!(ends(&ui, 0), was);
        let cut = ends(&ui, 1);
        let section = marks(&ui)[1].0;
        ui.0.select(Some(section));
        ui.choose("Look the other way");
        assert_eq!(ends(&ui, 1), [cut[1], cut[0]]);
        ui.0.select(None);

        // A double click opens what it stands for.
        let on = Point::new((from.x + to.x) / 2.0, from.y);
        ui.click(on);
        assert!(ui.0.view.selected.contains(&made[0].0), "{}", ui.0.status());
        ui.centre_of("Refers to");
        let Placed::Section(id) = detail else {
            unreachable!("it was made as one");
        };
        let panel = Panel::Elevation(Source::Section(id));
        assert_eq!(ui.0.view_in_hand(), Some(panel));
        let twice = |ui: &mut Ui, at| {
            ui.act(|s| {
                s.point_at(at);
                s.simulate(simulator::click());
                s.simulate(simulator::click());
            });
        };
        twice(&mut ui, on);
        assert_eq!(ui.0.active_view(), Some(panel));

        // Elevations have them too.
        let south = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(south));
        ui.move_to(PLAN);
        ui.0.run(Command::Draft(DraftKind::Reference));
        ui.choose("Callout");
        let _ = ui.0.update(Message::ReferNext(detail));
        let place = |ui: &Ui, x: f64, y: f64| {
            let elevation = &ui.0.elevations[&south];
            let size = elevation.seen.get();
            let at = paramaxis_core::Point2::new(x, y);
            in_pane(elevation.transform(size).to_screen(at, size), size)
        };
        let [low, high] = ui.0.elevations[&south].built();
        let on = |ui: &Ui, x: f64, y: f64| {
            let (w, h) = (high.x - low.x, high.y - low.y);
            place(ui, low.x + w * x, low.y + h * y)
        };
        let (from, to) = (on(&ui, 0.2, 0.3), on(&ui, 0.5, 0.7));
        ui.click(from);
        ui.click(to);
        let side = paramaxis_core::Side::Facing(Facing::South);
        let drawn = ui.0.doc.drawn_on(side, 100.0);
        assert_eq!(drawn.len(), 1, "{}", ui.0.status());
        ui.0.run(Command::Select);
        let edge = Point::new((from.x + to.x) / 2.0, from.y);
        twice(&mut ui, edge);
        assert_eq!(ui.0.active_view(), Some(panel), "{}", ui.0.status());
    }

    #[test]
    fn elevations_and_sections_are_enlarged_in_callouts() {
        use crate::drawing::{self, Item};
        use paramaxis_core::{Placed, Side, Viewport};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let south = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(south));
        ui.move_to(PLAN);
        let on = |ui: &Ui, source: Source, x: f64, y: f64| {
            let elevation = &ui.0.elevations[&source];
            let size = elevation.seen.get();
            let at = paramaxis_core::Point2::new(x, y);
            in_pane(elevation.transform(size).to_screen(at, size), size)
        };
        let [low, high] = ui.0.elevations[&south].built();
        let middle = ((low.x + high.x) / 2.0, (low.y + high.y) / 2.0);
        ui.0.run(Command::Draft(DraftKind::Callout));
        ui.click(on(&ui, south, low.x + 200.0, low.y + 800.0));
        ui.click(on(&ui, south, middle.0, middle.1));
        let callout = ui.0.doc.sections()[0];
        let source = Source::Section(callout);
        assert_eq!(ui.0.active_view(), Some(Panel::Elevation(source)));
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        let name = ui.0.doc.name(callout).unwrap().to_string();
        assert_eq!(name, "South - Callout 1");

        // It prints what is in its frame, and the elevation says where that is.
        let drawn = |ui: &Ui, view| {
            let viewport = Viewport {
                view,
                at: paramaxis_core::Point2::new(0.0, 0.0),
                scale: ui.0.doc.scale_of(view),
                part: None,
            };
            let sheet = paramaxis_core::Sheet::default();
            drawing::of(&ui.0.doc, &ui.0.model, &ui.0.scene, &sheet, &viewport)
        };
        let says = |ui: &Ui, view| {
            let drawn = drawn(ui, view);
            let mut items = drawn.items.iter();
            items.any(|i| matches!(i, Item::Text { text, .. } if *text == name))
        };
        assert!(says(&ui, Placed::Elevation(Facing::South)));
        assert!(!says(&ui, Placed::Section(callout)));
        assert_eq!(ui.0.doc.scale_of(Placed::Section(callout)), 50);

        // Its outline is taken hold of, and dragged as a whole.
        ui.0.open_view(Panel::Elevation(south));
        ui.move_to(PLAN);
        let crop = |ui: &Ui| {
            let crop = ui.0.doc.upright(Some(Side::Section(callout))).crop;
            crop.map(|c| [c.low, c.high]).unwrap()
        };
        let before = crop(&ui);
        let quarter = before[0][1] + (before[1][1] - before[0][1]) * 0.25;
        let side = on(&ui, south, before[1][0], quarter);
        let found = (-9..10).map(|x| Point::new(side.x + x as f32, side.y));
        let found = found.into_iter().find(|at| {
            ui.click(*at);
            ui.0.callout_in_hand() == Some(callout)
        });
        let side = found.unwrap_or_else(|| panic!("{}", ui.0.status()));
        assert!(ui.0.status().contains(&name), "{}", ui.0.status());
        let none = keyboard::Modifiers::empty();
        ui.drag(side, Point::new(side.x + 30.0, side.y - 20.0), none);
        let after = crop(&ui);
        assert!(after[0][0] > before[0][0] && after[0][1] > before[0][1]);
        let wide = |c: [[f64; 2]; 2]| c[1][0] - c[0][0];
        assert!((wide(after) - wide(before)).abs() < 1e-6);
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(crop(&ui), before);

        // A double click opens it, and Delete takes it away.
        ui.act(|s| {
            s.point_at(side);
            s.simulate(simulator::click());
            s.simulate(simulator::click());
        });
        assert_eq!(ui.0.active_view(), Some(Panel::Elevation(source)));
        ui.0.open_view(Panel::Elevation(south));
        assert_eq!(ui.0.callout_in_hand(), Some(callout));
        ui.named(key::Named::Delete);
        assert!(ui.0.doc.sections().is_empty() && ui.0.callout_in_hand().is_none());
        assert!(!ui.0.elevations.contains_key(&source));
    }

    #[test]
    fn grids_of_several_parts_are_finished_by_a_button() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("gr");
        ui.centre_of("Offset");
        ui.act(|s| drop(s.click("Several parts").unwrap()));
        let by = |x: f32, y: f32| Point::new(PLAN.x + x, PLAN.y + y);
        for to in [by(0.0, 100.0), by(0.0, 0.0), by(80.0, -60.0)] {
            ui.click(to);
        }
        assert!(ui.0.doc.grids().is_empty());
        assert!(ui.0.status().contains("Enter"), "{}", ui.0.status());
        ui.act(|s| drop(s.click("Finish").unwrap()));
        let grids = ui.0.doc.grids();
        assert_eq!(grids.len(), 2);
        // Clicked on its second part, it is all one thing with one name.
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.click(by(40.0, -30.0));
        ui.centre_of("Grids (1)");
        // Its last end is dragged along its last part.
        let none = keyboard::Modifiers::empty();
        ui.drag(by(80.0, -60.0), by(120.0, -90.0), none);
        let now = ui.0.doc.grids();
        assert_eq!(now[0], grids[0]);
        assert!(now[1].1.length() > grids[1].1.length() + 100.0);
        // So is its corner, and both parts still meet there.
        let plan = ui.0.front_plan().unwrap();
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        let on = |p| in_pane(view.to_screen(p, size), size);
        let corner = on(now[0].1.end);
        ui.drag(corner, Point::new(corner.x - 60.0, corner.y + 20.0), none);
        let then = ui.0.doc.grids();
        assert!(
            then[0].1.end.x < now[0].1.end.x - 100.0,
            "{}",
            ui.0.status()
        );
        assert_eq!(then[0].1.end, then[1].1.start);
        assert_eq!(
            (then[0].1.start, then[1].1.end),
            (now[0].1.start, now[1].1.end)
        );
    }

    #[test]
    fn grids_are_drawn_in_plan_and_named() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("gr");
        for dx in [0.0, 100.0] {
            ui.click(Point::new(PLAN.x + dx, PLAN.y + 100.0));
            ui.click(Point::new(PLAN.x + dx, PLAN.y - 100.0));
        }
        let names: Vec<_> =
            ui.0.doc
                .grids()
                .iter()
                .map(|(id, _)| ui.0.doc.name(*id))
                .collect();
        assert_eq!(names, [Ok("1"), Ok("2")]);
        ui.named(key::Named::Escape);
        ui.click(Point::new(PLAN.x + 100.0, PLAN.y));
        ui.centre_of("Grids (1)");
        ui.enter("Name", "B");
        assert_eq!(ui.0.doc.name(ui.0.doc.grids()[1].0), Ok("B"));
    }

    #[test]
    fn grids_are_drawn_along_walls() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.type_keys("gr");
        ui.choose("Pick lines");
        ui.enter("Offset", "600");
        // Just inside the wall on the left.
        ui.click(Point::new(a.x + 3.0, (a.y + b.y) / 2.0 + 30.0));
        let grids = ui.0.doc.grids();
        assert_eq!(grids.len(), 1, "{}", ui.0.status());
        let line = grids[0].1;
        assert!((line.start.x - line.end.x).abs() < 1e-6 && line.end.y > line.start.y);
        // Again along the same one is refused, without an offset.
        ui.enter("Offset", "0");
        let plan = *ui.0.plans.keys().next().unwrap();
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        let middle = paramaxis_core::Point2::new(line.start.x, (line.start.y + line.end.y) / 2.0);
        ui.click(in_pane(view.to_screen(middle, size), size));
        assert_eq!(ui.0.doc.grids().len(), 1);
        assert!(ui.0.status().contains("already"), "{}", ui.0.status());
        // Drawing between clicks is a button away.
        ui.choose("Line");
        ui.click(Point::new(a.x + 60.0, b.y));
        ui.click(Point::new(a.x + 60.0, a.y));
        assert_eq!(ui.0.doc.grids().len(), 2);
    }

    #[test]
    fn a_gabled_roof_is_sketched_and_walls_rise_to_it() {
        let (mut ui, corners) = room();
        let [a, b] = corners;
        ui.type_keys("rf");
        ui.enter("SlabOffset", "3000");
        ui.enter("Slope", "45");
        pick_room(&mut ui, corners);
        // The left and right become gables.
        ui.act(|s| drop(s.click("Select lines").unwrap()));
        let y = (a.y + b.y) / 2.0 + 20.0;
        for x in [a.x - 12.0, b.x + 12.0] {
            ui.click(Point::new(x, y));
            ui.centre_of("Selected line");
            ui.act(|s| drop(s.click("Roof slopes up from it").unwrap()));
        }
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        let roof = *ui.0.view.selected.first().unwrap();
        assert_eq!(ui.0.model.slabs()[&roof].faces.len(), 2);

        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls.clone());
        ui.act(|s| drop(s.click("Attach top").unwrap()));
        let highest: Vec<_> = ui.0.model.walls().values().map(|w| w.highest()).collect();
        let tallest = highest.iter().copied().fold(0.0, f64::max);
        assert!(tallest > 4000.0, "{highest:?}");
        assert_eq!(
            highest
                .iter()
                .filter(|h| (**h - tallest).abs() < 1.0)
                .count(),
            2
        );
        ui.act(|s| drop(s.click("Detach top").unwrap()));
        assert!(ui.0.model.walls().values().all(|w| w.highest() == 3000.0));

        // Chosen by name, a wall's foot stands on the roof instead.
        let wall = *walls.first().unwrap();
        ui.0.select(Some(wall));
        ui.centre_of("Top follows");
        ui.centre_of("Base follows");
        let follow = |to| Message::Properties(properties::Message::FollowBase(to));
        let _ = ui.0.update(follow(Some(roof)));
        assert_eq!(ui.0.doc.stands_on(wall), Ok(Some(roof)));
        assert!(ui.0.model.walls()[&wall].has_sloping_foot());
        let _ = ui.0.update(follow(None));
        assert!(!ui.0.model.walls()[&wall].has_sloping_foot());

        ui.0.select(Some(roof));
        ui.named(key::Named::Delete);
        ui.0.set_selection(walls);
        ui.act(|s| drop(s.click("Attach top").unwrap()));
        assert!(ui.0.status().contains("no roof"));
    }

    #[test]
    fn rooms_are_placed_named_and_kept_up_to_date() {
        let (mut ui, [a, b]) = room();
        // Divide it in two with a room line.
        ui.act(|s| drop(s.click("Architecture").unwrap()));
        ui.act(|s| drop(s.click("Boundary line").unwrap()));
        let x = (a.x + b.x) / 2.0;
        ui.click(Point::new(x, a.y));
        ui.click(Point::new(x, b.y));
        ui.type_keys("rm");
        ui.click(Point::new(a.x - 60.0, a.y));
        assert!(
            ui.0.status().contains("no free enclosed space"),
            "{}",
            ui.0.status()
        );
        let left = Point::new(a.x + 30.0, a.y + 50.0);
        ui.move_to(left);
        assert!(matches!(&ui.0.tool, Some(Tool::Room(t)) if t.region.is_some()));
        ui.click(left);
        ui.click(left);
        assert!(ui.0.status().contains("no free"), "it is taken now");
        ui.act(|s| drop(s.click("Fill every space").unwrap()));
        assert!(ui.0.status().contains("Added 1 rooms"), "{}", ui.0.status());
        ui.named(key::Named::Escape);

        let areas =
            |ui: &Ui| -> Vec<f64> { ui.0.model.rooms().values().map(|r| r.area()).collect() };
        let before = areas(&ui);
        assert!(before.len() == 2 && before.iter().all(|a| *a > 1e6));
        ui.click(left);
        ui.centre_of("Rooms (1)");
        ui.enter("Name", "Kitchen");
        assert_eq!(ui.0.model.rooms().values().next().unwrap().name, "Kitchen");
        // Taking the line away leaves one space, for the first room.
        ui.0.select(None);
        ui.click(Point::new(x, a.y + 30.0));
        ui.named(key::Named::Delete);
        let after = areas(&ui);
        assert!(
            (after[0] - before[0] - before[1]).abs() < 1.0,
            "{before:?} {after:?}"
        );
        assert_eq!(after[1], 0.0);
    }

    #[test]
    fn plans_are_cropped_to_a_scope_box_drawn_on_one() {
        let (mut ui, _) = room();
        let plan = ui.0.active_plan().unwrap();
        ui.choose("View");
        ui.act(|s| drop(s.click("Scope box").unwrap()));
        assert!(ui.0.tool.is_some());
        ui.click(Point::new(PLAN.x - 150.0, PLAN.y - 100.0));
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 100.0));
        let boxes = ui.0.doc.scope_boxes();
        assert_eq!(boxes.len(), 1, "{}", ui.0.status());
        let (scope, corners) = boxes[0];
        // It is drawn on the plan, with its name, and can be picked there.
        assert!(
            ui.0.plans[&plan].lines.iter().any(|l| l.id == scope),
            "drawn"
        );
        // The plan is cropped to it from its properties.
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.act(|s| drop(s.find("Scope box").unwrap()));
        let message = properties::Message::ViewScopeBox(plan, Some(scope));
        let _ = ui.0.update(Message::Properties(message));
        assert_eq!(ui.0.doc.crop(plan), Some(corners));
        // Moved, the crop goes with it.
        ui.0.change("Move", |t| {
            let by = paramaxis_core::Transform::translation(500.0, 0.0);
            t.transform(&[scope].into(), &by)
        });
        let [a, _] = ui.0.doc.crop(plan).unwrap();
        assert!((a.x - corners[0].x - 500.0).abs() < 1e-6);
        // A grid drawn only within it, and the 3D view cut to it.
        let [low, high] = ui.0.doc.crop(plan).unwrap();
        let across = paramaxis_core::Line2::new(
            paramaxis_core::Point2::new(low.x - 9000.0, (low.y + high.y) / 2.0),
            paramaxis_core::Point2::new(high.x + 9000.0, (low.y + high.y) / 2.0),
        );
        let mut grid = None;
        ui.0.change("Grid", |t| {
            grid = Some(t.create_grid(None, across)?);
            Ok(())
        });
        let grid = grid.unwrap();
        ui.0.change("Within", |t| {
            let scope = paramaxis_core::Value::Element(Some(scope));
            t.set_parameter(grid, paramaxis_core::BuiltIn::ScopeBox, scope)
        });
        let drawn = ui.0.plans[&plan]
            .lines
            .iter()
            .find(|l| l.id == grid)
            .unwrap();
        assert!(
            (drawn.line.start.x - low.x).abs() < 1e-6,
            "{:?}",
            drawn.line
        );
        let message = properties::Message::UprightScopeBox(None, Some(scope));
        let _ = ui.0.update(Message::Properties(message));
        let cut = ui.0.doc.upright(None).section_box.unwrap();
        assert_eq!((cut.low[0], cut.high[0]), (low.x, high.x));
    }

    #[test]
    fn sheets_and_views_are_listed_and_renumbered() {
        let mut ui = Ui::new();
        for _ in 0..2 {
            let _ = ui.0.update(Message::Browser(browser::Message::NewSheet));
        }
        ui.named(key::Named::Escape);
        let _ = ui.0.update(Message::Browser(browser::Message::NewSchedule(
            Category::Sheets,
        )));
        let id = *ui.0.doc.schedules().last().unwrap();
        assert_eq!(ui.0.doc.name(id), Ok("Sheet List"));
        let model = paramaxis_core::BuildingModel::at(&ui.0.doc, None);
        let rows = ui.0.doc.schedule_rows(id, &model).unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        // The list shows each sheet's number, and one is renumbered there.
        let sheets = ui.0.doc.sheets();
        let numbers: Vec<_> = sheets
            .iter()
            .map(|s| ui.0.doc.sheet(*s).unwrap().number.clone())
            .collect();
        ui.centre_of("Sheet Number");
        ui.centre_of(&numbers[0]);
        let _ = ui.0.update(Message::Schedule(
            id,
            schedule::Message::Typed(1, 0, "Z900".into()),
        ));
        let _ =
            ui.0.update(Message::Schedule(id, schedule::Message::Submitted));
        let renumbered = sheets
            .iter()
            .filter(|s| ui.0.doc.sheet(**s).unwrap().number == "Z900");
        assert_eq!(renumbered.count(), 1, "{}", ui.0.status());
        ui.centre_of("Z900");
        // And the views, offered first among new schedules.
        let _ = ui.0.update(Message::Browser(browser::Message::NewSchedule(
            Category::Views,
        )));
        let views = *ui.0.doc.schedules().last().unwrap();
        assert_eq!(ui.0.doc.name(views), Ok("View List"));
        let rows = ui.0.doc.schedule_rows(views, &model).unwrap();
        assert!(rows.len() >= 2, "{rows:?}");
        // And the symbols in views, as a note block.
        let _ = ui.0.update(Message::Browser(browser::Message::NewSchedule(
            Category::Symbols,
        )));
        let notes = *ui.0.doc.schedules().last().unwrap();
        assert_eq!(ui.0.doc.name(notes), Ok("Note Block"));
        ui.centre_of("View Name");
    }

    #[test]
    fn schedules_are_made_set_up_and_edited() {
        let mut ui = Ui::new();
        let _ = ui.0.update(Message::Browser(browser::Message::NewSchedule(
            Category::Walls,
        )));
        let id = *ui.0.doc.schedules().last().unwrap();
        assert_eq!(ui.0.doc.name(id), Ok("Wall Schedule 2"));
        ui.enter("Schedule Name", "Long walls");
        ui.enter("Heading 4", "Run");
        ui.centre_of("Long walls");
        ui.centre_of("Run (mm)");
        let change = |ui: &mut Ui, change| {
            let message = schedule_options::Message::Change(change);
            let _ = ui.0.update(Message::ScheduleOptions(message));
        };
        use schedule_options::Change;
        change(&mut ui, Change::AddFilter);
        change(
            &mut ui,
            Change::FilterTest(0, paramaxis_core::Test::DoesNotEqual),
        );
        for message in [
            schedule_options::Message::Typed(
                schedule_options::Slot::FilterValue(0),
                "Generic - 200mm".into(),
            ),
            schedule_options::Message::Submitted,
        ] {
            let _ = ui.0.update(Message::ScheduleOptions(message));
        }
        assert!(ui.0.schedules[&id].rows.is_empty());
        change(&mut ui, Change::RemoveFilter(0));
        change(&mut ui, Change::GrandTotal(true));
        let rows = ui.0.schedules[&id].rows.len();
        assert_eq!(rows, ui.0.model.walls().len() + 1);

        ui.act(|s| drop(s.click("Delete").unwrap()));
        assert_eq!(ui.0.doc.schedules().len(), 1);
        assert!(ui.0.editing_schedule.is_none() && ui.0.schedules.len() == 1);
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert_eq!(ui.0.doc.name(id), Ok("Long walls"));
    }

    #[test]
    fn schedule_cells_edit_the_model() {
        let mut ui = Ui::new();
        let wall = ui.select_first_wall();
        let mark = |ui: &Ui| ui.0.doc.parameter(wall, BuiltIn::Mark).unwrap().value;
        ui.enter("Mark cell", "W1");
        assert_eq!(mark(&ui), Some(Value::Text("W1".into())));
        assert!(ui.0.view.selected.contains(&wall), "the row stays selected");
        // Leaving a cell applies it too, and nonsense changes nothing.
        ui.act(|s| {
            s.click(Id::new("Mark cell")).unwrap();
            s.typewrite("2");
        });
        ui.0.select(None);
        assert_eq!(mark(&ui), Some(Value::Text("W12".into())));
        ui.select_first_wall();
        let height = |ui: &Ui| ui.0.doc.wall_geometry(wall).unwrap().height();
        let before = height(&ui);
        ui.act(|s| assert!(s.find(Id::new("Height cell")).is_err(), "set by a level"));
        assert_eq!(height(&ui), before);
        ui.key("z", keyboard::Modifiers::COMMAND);
        assert_eq!(mark(&ui), Some(Value::Text("W1".into())));
    }

    #[test]
    fn schedule_cells_are_picked_from_lists_too() {
        use paramaxis_core::{Category, Column, ScheduleField};
        let mut ui = Ui::new();
        let id = ui.0.doc.schedules()[0];
        let mut other = None;
        ui.0.change("Set up", |t| {
            let kind = t.default_wall_type();
            other = Some(t.duplicate_type(kind, "Other wall")?);
            let mut s = t.schedule(id)?.clone();
            s.fields = vec![
                ScheduleField::new(Column::Type, "Type"),
                ScheduleField::new(Column::Parameter(BuiltIn::BaseConstraint.into()), "Base"),
                ScheduleField::new(Column::Parameter(BuiltIn::RoomBounding.into()), "Bounds"),
                ScheduleField::new(Column::Parameter(BuiltIn::TypeMark.into()), "Type mark"),
            ];
            t.set_schedule(id, s)
        });
        let other = other.unwrap();
        let wall = ui.select_first_wall();
        let kind = ui.0.doc.type_of(wall).unwrap();
        assert_eq!(ui.0.doc.category(wall), Ok(Category::Walls));
        // A type's own is typed here too, and says how far it reaches.
        ui.enter("Type mark cell", "EW1");
        let value = |ui: &Ui, id, b: BuiltIn| ui.0.doc.parameter(id, b).unwrap().value;
        let text = |t: &str| Some(paramaxis_core::Value::Text(t.into()));
        assert_eq!(value(&ui, kind, BuiltIn::TypeMark), text("EW1"));
        assert!(ui.0.status().contains("for all"), "{}", ui.0.status());

        let rows = &ui.0.schedules[&id].rows;
        let row = rows
            .iter()
            .position(|r| matches!(r, paramaxis_core::ScheduleRow::Elements(e) if e == &[wall]))
            .unwrap();
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Schedule(id, m)));
        use schedule::Message as S;
        let no = paramaxis_core::Value::YesNo(false);
        send(&mut ui, S::Chose(row, 2, no.clone()));
        assert_eq!(value(&ui, wall, BuiltIn::RoomBounding), Some(no));
        let level = paramaxis_core::Value::Element(Some(ui.0.doc.levels()[1]));
        send(&mut ui, S::Chose(row, 1, level.clone()));
        // Its top is there, so that would leave nothing of it.
        assert_ne!(
            value(&ui, wall, BuiltIn::BaseConstraint),
            Some(level.clone())
        );
        assert!(ui.0.status().contains("Not changed"), "{}", ui.0.status());
        let free = paramaxis_core::Value::Element(None);
        ui.0.set_cell(&[wall], BuiltIn::TopConstraint.into(), &free);
        send(&mut ui, S::Chose(row, 1, level.clone()));
        assert_eq!(value(&ui, wall, BuiltIn::BaseConstraint), Some(level));
        send(&mut ui, S::TypeChose(row, other));
        assert_eq!(ui.0.doc.type_of(wall), Ok(other));
        assert_eq!(ui.0.doc.undo_names().next(), Some("Change type"));
    }

    impl Ui {
        fn right_click(&mut self, at: Point) {
            let right = mouse::Button::Right;
            self.act(|s| {
                s.point_at(at);
                s.simulate([Event::Mouse(mouse::Event::ButtonPressed(right))]);
                s.simulate([Event::Mouse(mouse::Event::ButtonReleased(right))]);
            });
        }

        fn choose(&mut self, label: &str) {
            let at = self.centre_of(label);
            self.click(at);
        }
    }

    #[test]
    fn typing_a_distance_moves_what_is_selected() {
        let (mut ui, [a, b]) = room();
        let plan = *ui.0.plans.keys().next().unwrap();
        ui.named(key::Named::Escape);
        // The wall on the left, measured to the one on the right.
        ui.click(Point::new(a.x, (a.y + b.y) / 2.0 + 30.0));
        let wall = *ui.0.view.selected.first().unwrap();
        let gauges = |ui: &Ui, id| ui.0.plans[&plan].gauges(&ui.0.doc, id, 100.0);
        let found = gauges(&ui, wall);
        assert_eq!(found.len(), 1);
        let (gauge, was) = (found[0].clone(), found[0].length());
        // To its middle and theirs, if that is wanted.
        ui.choose("Wall centrelines");
        let thick = ui.0.doc.wall_geometry(wall).unwrap().width;
        assert!((gauges(&ui, wall)[0].length() - was - thick).abs() < 0.1);
        ui.choose("Wall faces");
        assert!((gauges(&ui, wall)[0].length() - was).abs() < 0.1);
        let line = |ui: &Ui| ui.0.doc.wall_geometry(wall).unwrap().location_line;
        let before = line(&ui);

        // Its number is half way between them, and can be clicked.
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.click(middle);
        assert!(ui.0.retype.is_some(), "{}", ui.0.status());
        assert_eq!(ui.selected(), 1);
        ui.enter("distance", &format!("{}", was + 250.0));
        assert!(ui.0.retype.is_none());
        let moved = line(&ui);
        assert!(
            (moved.start.x - before.start.x + 250.0).abs() < 0.1,
            "{moved:?}"
        );
        assert!((gauges(&ui, wall)[0].length() - was - 250.0).abs() < 0.1);
        // The walls joined to it came too.
        assert!(ui.0.model.walls().values().all(|w| w.joined() == [true; 2]));

        // Metres will do, nonsense is refused, and Esc gives up.
        let place = Point::new(100.0, 100.0);
        let start = |ui: &mut Ui| {
            let message = plan::Message::Gauge(Box::new(gauges(ui, wall)[0].clone()), place);
            let _ = ui.0.update(Message::Plan(plan, message));
        };
        start(&mut ui);
        ui.enter("distance", "4m");
        assert!((gauges(&ui, wall)[0].length() - 4000.0).abs() < 0.1);
        start(&mut ui);
        ui.enter("distance", "wide");
        assert!(ui.0.status().contains("not a distance"));
        start(&mut ui);
        ui.0.run(Command::Cancel);
        assert!(ui.0.retype.is_none() && ui.selected() == 1);

        // Kept as a dimension, it is the same distance and still moves the wall.
        let keep = plan::Message::KeepGauge(Box::new(gauge));
        let _ = ui.0.update(Message::Plan(plan, keep));
        let found = gauges(&ui, wall);
        assert_eq!(found.len(), 1, "shown once");
        assert!(found[0].dimension.is_some());
        start(&mut ui);
        ui.enter("distance", "3500");
        assert!((gauges(&ui, wall)[0].length() - 3500.0).abs() < 0.1);
        // A dimension by itself says how to change it.
        let dimension = found[0].dimension.unwrap();
        let at = found[0].shape.points[0];
        let reach = 50.0;
        let pointer = paramaxis_tools::Pointer {
            at,
            reach,
            orthogonal: false,
        };
        let view = ui.0.plans[&plan].transform(Size::new(800.0, 600.0));
        ui.0.select(None);
        let click = plan::Message::Clicked(pointer, view, plan::Choice::Replace);
        let _ = ui.0.update(Message::Plan(plan, click));
        if ui.0.view.selected.contains(&dimension) {
            assert!(ui.0.status().contains("select what should move"));
        }
    }

    #[test]
    fn elevations_are_dimensioned_and_tagged() {
        let (mut ui, _) = room();
        let line_of = |w: &paramaxis_core::WallShape| w.geometry.location_line;
        let walls = ui.0.model.walls().iter();
        let walls = walls.filter(|(_, w)| (line_of(w).start.y - line_of(w).end.y).abs() < 1.0);
        let (wall, shape) = walls
            .min_by(|a, b| line_of(a.1).start.y.total_cmp(&line_of(b.1).start.y))
            .unwrap();
        let (wall, length) = (*wall, line_of(shape).length());
        let level = ui.0.doc.levels()[0];
        let type_id = ui.0.doc.types_in(Category::Windows)[0];
        let mut window = None;
        ui.0.change("Window", |t| {
            window = Some(t.place_opening(&paramaxis_core::OpeningPlacement {
                type_id,
                host: wall,
                level,
                along: length / 2.0,
                sill: 900.0,
                opens_out: true,
                hinge_far: false,
            })?);
            Ok(())
        });
        let window = window.unwrap();
        let source = Source::Facing(Facing::South);
        let side = source.side().unwrap();
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Elevation(
                source,
            ))));
        ui.named(key::Named::Escape);
        ui.move_to(PLAN);
        let on = &ui.0.elevations[&source];
        let size = on.seen.get();
        let view = on.transform(size);
        let place = |x: f64, z: f64| {
            in_pane(
                view.to_screen(paramaxis_core::Point2::new(x, z), size),
                size,
            )
        };
        let middle = ui.0.doc.side_anchor(side, window, &ui.0.model).unwrap();
        let ids: &[ElementId] = &[window];
        let edges = ui.0.doc.side_references(side, ids, middle, &ui.0.model);
        let (low, high) = (edges[2].1.start.y, edges[3].1.start.y);
        ui.choose("Annotate");
        ui.choose("Dimension");
        for z in [0.0, low, high] {
            ui.click(place(middle.x, z));
        }
        ui.click(place(middle.x, middle.y));
        let written = |ui: &Ui| ui.0.doc.written_on(side, 100.0, &ui.0.model);
        let lengths = |ui: &Ui| {
            let mut all = written(ui).into_iter();
            all.find_map(|(_, a)| match a {
                paramaxis_core::Annotation::Dimension(d) => Some(d.lengths),
                _ => None,
            })
        };
        let found = lengths(&ui).unwrap_or_default();
        assert_eq!(found.len(), 2, "{}", ui.0.status());
        assert!((found[0] - 900.0).abs() < 1e-6);
        ui.0.change("Sill", |t| {
            t.set_parameter(
                window,
                BuiltIn::SillHeight,
                paramaxis_core::Value::Length(700.0),
            )
        });
        assert!((lengths(&ui).unwrap()[0] - 700.0).abs() < 1e-6);

        // A tag goes in the middle of the window that is clicked.
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.choose("Tag");
        ui.click(place(middle.x + 200.0, middle.y));
        assert!(
            ui.0.doc.tagged_on(side).contains(&window),
            "{}",
            ui.0.status()
        );
        // With no plan in front, all can be tagged at once here.
        assert_eq!(ui.0.active_plan(), None);
        ui.0.doc.undo(1);
        ui.0.model_changed();
        ui.0.run(Command::TagAll);
        let _ = ui.0.update(Message::Review(review::Message::Tags(
            crate::tag_all::Message::OnlySelected(false),
        )));
        ui.choose("Add tags");
        assert_eq!(ui.0.doc.tagged_on(side), [window].into());
        ui.0.run(Command::TagAll);
        let left = ui.0.review.tags.of(Category::Windows).count();
        assert_eq!(left, 0, "{}", ui.0.status());
        ui.0.review.page = None;
    }

    #[test]
    fn railings_are_drawn_up_stairs() {
        use paramaxis_core::{Category, Line2, Point2, TopConstraint};
        let mut ui = Ui::with(paramaxis_core::starter::empty().unwrap());
        let mut stair = None;
        ui.0.change("Stair", |t| {
            let (kind, level) = (t.types_in(Category::Stairs)[0], t.levels()[0]);
            let run = Line2::new(Point2::new(0.0, 0.0), Point2::new(4320.0, 0.0));
            let top = TopConstraint::Unconnected { height: 3000.0 };
            stair = Some(t.create_stair(kind, level, top, 1000.0, vec![run])?);
            Ok(())
        });
        let plan = *ui.0.plans.keys().next().unwrap();
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        let screen = |x: f64, y: f64| in_pane(view.to_screen(Point2::new(x, y), size), size);
        ui.0.run(Command::Railing);
        ui.choose("Goes up and down with what is under it");
        assert!(matches!(&ui.0.tool, Some(Tool::Railing(t)) if t.follows));
        ui.click(screen(300.0, 400.0));
        ui.click(screen(4000.0, 400.0));
        ui.named(key::Named::Enter);
        let kind = ui.0.doc.types_in(Category::Railings)[0];
        let rail = ui.0.doc.instances_of(kind);
        assert_eq!(rail.len(), 1, "{}", ui.0.status());
        assert_eq!(ui.0.doc.railing_host(rail[0]), Ok(stair));
        let (_, high) = ui.0.model.components()[&rail[0]].extent();
        assert!(high > 3000.0, "{high}");
        // Back to its level, under Properties.
        ui.0.run(Command::Select);
        ui.0.select(Some(rail[0]));
        let to = properties::Message::HostRailing(None);
        let _ = ui.0.update(Message::Properties(to));
        let (low, high) = ui.0.model.components()[&rail[0]].extent();
        assert_eq!((low, high), (0.0, 1100.0));
    }

    #[test]
    fn curtain_walls_are_changed_in_elevations() {
        use paramaxis_core::{Bar, Category, Point2, Way};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let mut kinds = ui.0.doc.types_in(Category::Walls).into_iter();
        let curtain = kinds.find(|k| ui.0.doc.curtain_grid(*k).is_some()).unwrap();
        let walls = ui.0.model.walls().iter();
        let middle = |w: &paramaxis_core::WallShape| {
            let g = &w.geometry.centerline;
            g.at(g.length() / 2.0)
        };
        let south = walls.min_by(|(_, a), (_, b)| middle(a).y.total_cmp(&middle(b).y));
        let (wall, shape) = south.map(|(id, w)| (*id, w.clone())).unwrap();
        ui.0.change("Curtain", |t| t.change_type(wall, curtain));
        ui.0.run(Command::Curtain);
        assert!(ui.0.status().contains("elevation"), "{}", ui.0.status());
        let source = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(source));
        ui.0.sync_views();
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Elevation(source, m)));
        let (x, base) = (middle(&shape).x, shape.geometry.base_elevation);
        let line = shape.geometry.centerline;
        // West is on the left.
        let west = line.start.x.min(line.end.x);
        let click = |ui: &mut Ui, x: f64, up: f64| {
            let at = Point2::new(x, base + up);
            send(ui, elevation::Message::Drawing(at, 20.0));
            send(ui, elevation::Message::Drew(at, 20.0));
        };
        let lines = |ui: &Ui, way| ui.0.doc.glazing(wall).unwrap().lines(way).to_vec();
        let before = lines(&ui, Way::Level).len();
        let _ =
            ui.0.update(Message::CurtainJob(CurtainJob::Add(Way::Level)));
        // Typed from the foot, as it is the one below.
        send(
            &mut ui,
            elevation::Message::Drawing(Point2::new(x, base + 300.0), 20.0),
        );
        ui.type_keys("250");
        ui.named(key::Named::Enter);
        assert_eq!(
            lines(&ui, Way::Level).len(),
            before + 1,
            "{}",
            ui.0.status()
        );
        assert_eq!(lines(&ui, Way::Level)[0].at, 250.0);
        // Picked up, and put down.
        let _ = ui.0.update(Message::CurtainJob(CurtainJob::Move));
        click(&mut ui, x, 255.0);
        let up = lines(&ui, Way::Level)[1].at / 2.0;
        click(&mut ui, x, up + 5.0);
        assert!((lines(&ui, Way::Level)[0].at - up).abs() < 1e-6);
        // Its mullion off, over one part only, and then all of it out.
        let _ = ui.0.update(Message::CurtainJob(CurtainJob::Mullion));
        ui.choose("One part only");
        click(&mut ui, west + 300.0, up);
        let along = line.distance_along(Point2::new(west + 300.0, line.start.y));
        let far = line.length() - along;
        let bars = |ui: &Ui| [along, far].map(|x| lines(ui, Way::Level)[0].bar(x));
        assert_eq!(bars(&ui), [Bar::Joint, Bar::Mullion]);
        ui.choose("Mullions on every line");
        assert_eq!(bars(&ui), [Bar::Mullion; 2]);
        let _ = ui.0.update(Message::CurtainJob(CurtainJob::Panel(
            paramaxis_core::Panel::Solid,
        )));
        let solid = |ui: &Ui| {
            let parts = ui.0.model.components()[&wall].prisms.iter();
            let board = parts.filter(|p| p.color != paramaxis_core::Color::GLASS);
            board.count()
        };
        let was = solid(&ui);
        click(&mut ui, west + 300.0, up / 2.0);
        assert_eq!(solid(&ui), was + 1);
        // One like a wall is chosen by the name of its type.
        let plain = ui.0.doc.default_wall_type();
        let like = CurtainJob::Panel(paramaxis_core::Panel::Wall(plain));
        let _ = ui.0.update(Message::CurtainJob(like));
        click(&mut ui, west + 300.0, up / 2.0);
        assert_eq!(solid(&ui), was + 1);
        let glazing = ui.0.doc.glazing(wall).unwrap();
        assert_eq!(glazing.wall_types().collect::<Vec<_>>(), [plain]);
        ui.choose("Back to the type's grid");
        assert!(!ui.0.doc.has_own_grid(wall));
        // A wall that is not one.
        ui.0.change("Plain", |t| t.change_type(wall, t.default_wall_type()));
        click(&mut ui, x, 1000.0);
        assert_eq!(ui.0.status(), "Click a curtain wall.");
    }

    #[test]
    fn rooms_are_tagged_on_sections() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Room);
        ui.0.run(Command::AllRooms);
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        let rooms: Vec<_> = ui.0.model.rooms().keys().copied().collect();
        assert_eq!(rooms.len(), 1, "{}", ui.0.status());
        // Plans say what they are already.
        ui.0.run(Command::TagRoom);
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert!(ui.0.status().contains("by themselves"), "{}", ui.0.status());
        assert!(of(&ui, Category::Tags).is_empty());

        let at = ui.0.model.rooms()[&rooms[0]].position;
        let mut id = None;
        ui.0.change("Section", |t| {
            let ends = [-1.0e4, 1.0e4].map(|x| paramaxis_core::Point2::new(at.x + x, at.y));
            id = Some(t.create_section(paramaxis_core::Line2::new(ends[0], ends[1]), 2000.0)?);
            Ok(())
        });
        let source = Source::Section(id.unwrap());
        let open = browser::Message::Open(Panel::Elevation(source));
        let _ = ui.0.update(Message::Browser(open));
        ui.act(|_| {});
        let side = ui.0.elevations[&source].side().unwrap();
        let middle = ui.0.doc.side_anchor(side, rooms[0], &ui.0.model).unwrap();
        let of = (&ui.0.doc, &ui.0.model);
        let elevation = &ui.0.elevations[&source];
        assert_eq!(
            elevation.room_at(of, middle),
            Some((side, rooms[0], middle))
        );
        let above = paramaxis_core::Point2::new(middle.x, middle.y + 2.0e4);
        assert_eq!(elevation.room_at(of, above), None);
        ui.0.run(Command::TagAll);
        ui.choose("Add tags");
        assert_eq!(ui.0.doc.tagged_on(side), rooms.iter().copied().collect());
        ui.0.run(Command::TagAll);
        let left = ui.0.review.tags.of(Category::Rooms).count();
        assert_eq!(left, 0, "{}", ui.0.status());
        ui.0.review.page = None;
        let says = |ui: &Ui| {
            let written = ui.0.doc.written_on(side, 100.0, &ui.0.model);
            written.into_iter().find_map(|(_, a)| match a {
                paramaxis_core::Annotation::Tag { value, .. } => {
                    Some(crate::properties::shown(&ui.0.doc, value.as_ref()))
                }
                _ => None,
            })
        };
        assert!(says(&ui).unwrap().starts_with("Room\n1\n"));
        ui.0.change("Name", |t| {
            let name = paramaxis_core::Value::Text("Kitchen".into());
            t.set_parameter(rooms[0], BuiltIn::Name, name)
        });
        let said = says(&ui).unwrap();
        assert!(said.starts_with("Kitchen\n"), "{said:?} {}", ui.0.status());
    }

    #[test]
    fn sections_are_split_and_dragged() {
        let (mut ui, [a, b]) = room();
        let plan = *ui.0.plans.keys().next().unwrap();
        ui.named(key::Named::Escape);
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let model =
            |p: Point| view.to_model(Point::new(p.x - 1075.0 + size.width, p.y - 208.0), size);
        let y = (a.y + b.y) / 2.0;
        let ends = [a.x - 40.0, b.x + 40.0].map(|x| model(Point::new(x, y)));
        let mut id = None;
        ui.0.change("Section", |t| {
            id = Some(t.create_section(paramaxis_core::Line2::new(ends[0], ends[1]), 2000.0)?);
            Ok(())
        });
        let id = id.unwrap();
        ui.type_keys("sl");
        let middle = Point::new((a.x + b.x) / 2.0, y);
        ui.click(middle);
        assert_eq!(
            ui.0.doc.section_steps(id).unwrap().len(),
            2,
            "{}",
            ui.0.status()
        );
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.0.select(Some(id));
        let grip = ui.0.doc.section_grips(id).unwrap()[1];
        let from = in_pane(view.to_screen(grip, size), size);
        ui.drag(
            from,
            Point::new(from.x, from.y - 40.0),
            keyboard::Modifiers::empty(),
        );
        let steps = ui.0.doc.section_steps(id).unwrap();
        assert!(steps[1].beyond > 100.0, "{steps:?} {}", ui.0.status());
        // Its end and how far it sees are dragged in the same way.
        for (grip, dx, dy) in [(4, 30.0, 0.0), (5, 0.0, -30.0)] {
            let was = ui.0.doc.section_cut(id).unwrap();
            let place = ui.0.doc.section_grips(id).unwrap()[grip];
            let place = in_pane(view.to_screen(place, size), size);
            let to = Point::new(place.x + dx, place.y + dy);
            ui.drag(place, to, keyboard::Modifiers::empty());
            let now = ui.0.doc.section_cut(id).unwrap();
            let grew = match grip {
                4 => now.0.length() > was.0.length() + 10.0,
                _ => now.1 > was.1 + 10.0,
            };
            assert!(grew, "{grip} {was:?} {now:?} {}", ui.0.status());
        }
        // It is picked where it goes, and opens as a view with both parts.
        ui.0.select(None);
        ui.click(Point::new(from.x, from.y - 40.0));
        assert!(ui.0.view.selected.contains(&id));
        let source = Source::Section(id);
        ui.0.dock.open(Panel::Elevation(source));
        ui.0.sync_views();
        ui.move_to(PLAN);
        assert!(ui.0.elevations.contains_key(&source));
        // Where the parts meet is marked there.
        let joins = ui.0.elevations[&source].joins();
        let steps = ui.0.doc.section_steps(id).unwrap();
        assert_eq!(joins, [steps[1].from]);
    }

    #[test]
    fn the_ends_of_grids_are_dragged() {
        let (mut ui, [a, b]) = room();
        let plan = *ui.0.plans.keys().next().unwrap();
        ui.named(key::Named::Escape);
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let model =
            |p: Point| view.to_model(Point::new(p.x - 1075.0 + size.width, p.y - 208.0), size);
        let screen = |p| in_pane(view.to_screen(p, size), size);
        let mut grids = vec![];
        for x in [a.x + 30.0, b.x - 30.0] {
            let ends = [b.y - 20.0, a.y + 20.0].map(|y| model(Point::new(x, y)));
            let line = paramaxis_core::Line2::new(ends[0], ends[1]);
            ui.0.change("Grid", |t| {
                grids.push((t.create_grid(None, line)?, line));
                Ok(())
            });
        }
        let (first, line) = grids[0];
        ui.0.select(Some(first));
        let from = screen(line.end);
        ui.drag(
            from,
            Point::new(from.x + 9.0, from.y + 25.0),
            keyboard::Modifiers::empty(),
        );
        let now = ui.0.doc.grids();
        assert_eq!(
            ui.0.doc.undo_names().next(),
            Some("Stretch"),
            "{}",
            ui.0.status()
        );
        assert!((now[0].1.end.y - line.end.y).abs() > 100.0);
        assert!((now[0].1.end.x - line.end.x).abs() < 0.01);
        assert!((now[1].1.end.y - now[0].1.end.y).abs() < 0.01, "both went");
        // The tick beyond its start puts its name there as well.
        let start = screen(now[0].1.start);
        let away = (start.y - screen(now[0].1.end).y).signum();
        ui.click(Point::new(start.x, start.y + 36.0 * away));
        assert_eq!(ui.0.doc.grid_bubbles(first), Ok([true, true]));
        // A name is dragged aside, and back in line.
        let name = Point::new(start.x, start.y + 12.0 * away);
        let none = keyboard::Modifiers::empty();
        ui.drag(name, Point::new(name.x + 30.0, name.y), none);
        let elbow = |ui: &Ui| ui.0.doc.grid_elbows(first).unwrap();
        assert_eq!((elbow(&ui)[0].abs(), elbow(&ui)[1]), (10.0, 0.0));
        assert_eq!(ui.0.doc.grids()[0].1, now[0].1, "the grid stays");
        let name = Point::new(start.x + 30.0, start.y + 48.0 * away);
        ui.drag(name, Point::new(start.x + 2.0, name.y), none);
        assert_eq!(elbow(&ui), [0.0, 0.0]);
    }

    #[test]
    fn a_padlock_holds_a_distance() {
        use plan::Message as P;
        let (mut ui, [a, b]) = room();
        let plan = *ui.0.plans.keys().next().unwrap();
        ui.named(key::Named::Escape);
        ui.click(Point::new(a.x, (a.y + b.y) / 2.0 + 30.0));
        let wall = *ui.0.view.selected.first().unwrap();
        let gauges = |ui: &Ui| ui.0.plans[&plan].gauges(&ui.0.doc, wall, 100.0);
        let gauge = gauges(&ui).remove(0);
        let _ =
            ui.0.update(Message::Plan(plan, P::KeepGauge(Box::new(gauge))));
        let kept = gauges(&ui).remove(0);
        let (dimension, was) = (kept.dimension.unwrap(), kept.length());
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);

        // With the dimension selected, the padlock is under its line.
        ui.0.select(Some(dimension));
        let spot = Point::new(middle.x, middle.y + 14.0);
        ui.click(spot);
        assert_eq!(ui.0.doc.undo_names().next(), Some("Lock Dimension"));
        assert!(ui.0.view.selected.contains(&dimension));
        ui.0.select(Some(wall));
        assert!(gauges(&ui)[0].locked);
        let _ = ui.0.update(Message::Plan(
            plan,
            P::Gauge(Box::new(gauges(&ui).remove(0)), middle),
        ));
        assert!(ui.0.retype.is_none() && ui.0.status().contains("locked"));
        // The wall opposite comes along.
        ui.0.change("Move", |t| t.move_joined(&[wall].into(), -400.0, 0.0));
        assert!((gauges(&ui)[0].length() - was).abs() < 0.1);

        ui.0.doc.undo(1);
        ui.0.model_changed();
        ui.0.select(Some(dimension));
        ui.click(spot);
        assert_eq!(ui.0.doc.undo_names().next(), Some("Unlock Dimension"));
        ui.0.change("Move", |t| t.move_joined(&[wall].into(), -400.0, 0.0));
        assert!((gauges(&ui)[0].length() - was - 400.0).abs() < 0.1);
        // There is nothing to space equally in one length.
        let _ = ui.0.update(Message::Plan(plan, P::Equal(dimension, true)));
        assert!(ui.0.status().contains("two lengths"));
    }

    #[test]
    fn keyboard_shortcuts_are_changed() {
        use crate::shortcuts::Message as K;
        let (mut ui, _) = room();
        ui.choose("View");
        ui.act(|s| drop(s.click("Keyboard shortcuts…").unwrap()));
        assert_eq!(ui.0.review.page, Some(review::Page::Shortcuts));
        // Where each is on the ribbon is said.
        let draft = &ui.0.review.shortcuts;
        let wall = SHORTCUTS.iter().position(|(u, _, _)| *u == "WA").unwrap();
        assert!(
            draft.paths[wall].contains("Architecture > Build"),
            "{:?}",
            draft.paths[wall]
        );
        ui.enter("shortcut search", "wall");
        ui.act(|s| drop(s.click("Wall").unwrap()));
        ui.enter("shortcut keys", "w2");
        ui.act(|s| drop(s.click("Assign").unwrap()));
        ui.act(|s| drop(s.click("Remove WA").unwrap()));
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert!(ui.0.review.page.is_none());
        assert_eq!(ui.0.preferences.shortcuts["WA"], ["W2"]);
        // Menus and buttons say the new keys, and they start a wall.
        assert_eq!(Command::Wall.shortcut(), "W2");
        ui.type_keys("WA");
        assert!(ui.0.tool.is_none());
        ui.type_keys("W2");
        assert!(ui.0.tool.is_some());
        ui.named(key::Named::Escape);
        // And all back as usual.
        ui.0.run(Command::Review(review::Page::Shortcuts));
        let _ =
            ui.0.update(Message::Review(review::Message::Shortcuts(K::Usual)));
        let _ =
            ui.0.update(Message::Review(review::Message::Shortcuts(K::Apply)));
        assert!(ui.0.preferences.shortcuts.is_empty());
        assert_eq!(Command::Wall.shortcut(), "WA");
    }

    #[test]
    fn what_nothing_uses_is_purged() {
        use crate::purge::Message as P;
        let (mut ui, _) = room();
        let used = *ui.0.doc.types_in(Category::Walls).first().unwrap();
        let spare =
            ui.0.doc
                .transact("Spare", |t| t.duplicate_type(used, "Spare"))
                .unwrap();
        ui.0.model_changed();
        ui.act(|s| drop(s.click("Manage").unwrap()));
        ui.act(|s| drop(s.click("Purge…").unwrap()));
        assert_eq!(ui.0.review.page, Some(review::Page::Purge));
        let found = ui.0.review.purge.found.clone();
        assert!(found.contains(&(spare, "Types")), "{found:?}");
        assert!(!found.iter().any(|(id, _)| *id == used));
        // Everything starts checked; none leaves nothing to purge.
        ui.act(|s| drop(s.click("Check none").unwrap()));
        ui.act(|s| drop(s.find("Number of items checked: 0").unwrap()));
        let _ = ui.0.update(Message::Review(review::Message::Purge(P::Check(
            spare, true,
        ))));
        ui.act(|s| drop(s.click("Purge").unwrap()));
        assert!(ui.0.review.page.is_none());
        assert!(ui.0.status().starts_with("Purged 1."), "{}", ui.0.status());
        assert!(ui.0.doc.name(spare).is_err());
        ui.0.travel(history::Message::Undo(1));
        assert!(ui.0.doc.name(spare).is_ok());
        // Then everything that is unused.
        ui.0.run(Command::Review(review::Page::Purge));
        let all = ui.0.review.purge.found.len();
        ui.act(|s| drop(s.click("Purge").unwrap()));
        assert!(ui.0.status().starts_with("Purged"), "{}", ui.0.status());
        assert!(ui.0.doc.unused().len() < all);
        // The room is as it was, and everything can still be placed.
        assert_eq!(ui.0.model.walls().len(), 4);
        for (keys, _, _) in SHORTCUTS {
            ui.named(key::Named::Escape);
            ui.named(key::Named::Escape);
            ui.type_keys(keys);
        }
        ui.0.tool = None;
        ui.0.review.page = None;
        for command in [Command::Wall, Command::Opening(Category::Doors)] {
            ui.0.tool = None;
            ui.0.run(command);
            assert!(ui.0.tool.is_some(), "{}", ui.0.status());
        }
    }

    #[test]
    fn one_element_is_drawn_otherwise_in_one_view() {
        use crate::element_graphics::Message as G;
        let (mut ui, [a, b]) = room();
        let set = |ui: &mut Ui, message| {
            let _ =
                ui.0.update(Message::Review(review::Message::ElementGraphics(message)));
        };
        ui.right_click(Point::new((a.x + b.x) / 2.0, a.y));
        let wall = *ui.0.view.selected.first().unwrap();
        ui.choose("Override graphics in view…");
        assert_eq!(ui.0.review.page, Some(review::Page::ElementGraphics));
        ui.act(|s| drop(s.find("Override Graphics").unwrap()));
        let red = paramaxis_core::Color {
            r: 220,
            g: 40,
            b: 40,
        };
        set(&mut ui, G::Color(Some(red)));
        set(&mut ui, G::Faded(true));
        set(&mut ui, G::Weight(Some(8)));
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert!(ui.0.review.page.is_none(), "{}", ui.0.status());
        let view = ui.0.front_plan().unwrap();
        let own = ui.0.doc.element_graphics_in(view).unwrap()[&wall];
        assert_eq!(
            (own.color, own.halftone, own.weight),
            (Some(red), true, Some(8))
        );
        let look = ui.0.doc.look(view, &ui.0.model).unwrap();
        assert_eq!(look.of(wall).unwrap().color, Some(red));
        // The others, and other views, are as they were.
        let others = ui.0.model.walls().keys().filter(|w| **w != wall);
        assert!(
            others
                .into_iter()
                .all(|w| look.of(*w) == Some(Default::default()))
        );
        assert!(ui.0.doc.upright(None).element_graphics.is_empty());
        // It opens with what it has, and goes back to usual.
        ui.0.run(Command::Review(review::Page::ElementGraphics));
        assert_eq!(ui.0.review.element_graphics.graphics, own);
        ui.act(|s| drop(s.click("As usual").unwrap()));
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert!(ui.0.doc.element_graphics_in(view).unwrap().is_empty());
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(ui.0.doc.element_graphics_in(view).unwrap().len(), 1);

        // In 3D, too.
        ui.0.set_selection([wall].into());
        ui.right_click(VIEW_3D);
        ui.0.set_selection([wall].into());
        ui.choose("Override graphics in view…");
        set(&mut ui, G::Color(Some(red)));
        ui.act(|s| drop(s.click("OK").unwrap()));
        let painted = ui.0.doc.painted_solid(&ui.0.doc.upright(None), &ui.0.model);
        assert_eq!(painted.paints[&wall].color, Some(red));
        // With nothing selected, there is nothing to draw otherwise.
        ui.0.set_selection(BTreeSet::new());
        assert!(!ui.0.can_draw_otherwise());
    }

    #[test]
    fn the_menu_acts_on_what_was_clicked() {
        let (mut ui, [a, b]) = room();
        ui.right_click(Point::new((a.x + b.x) / 2.0, a.y));
        assert_eq!(ui.selected(), 1);
        ui.choose("Select all like this in view");
        assert!(ui.0.menu.is_none());
        assert_eq!(ui.selected(), 4);
        // Clicking elsewhere only closes it, and the selection stays.
        ui.right_click(Point::new((a.x + b.x) / 2.0, a.y));
        ui.click(Point::new(500.0, 881.0));
        assert!(ui.0.menu.is_none() && ui.selected() == 4);
        ui.named(key::Named::Escape);
        assert_eq!(ui.selected(), 0);
        ui.right_click(Point::new((a.x + b.x) / 2.0, b.y + 100.0));
        ui.choose("Select previous");
        assert_eq!(ui.selected(), 4);
        ui.right_click(VIEW_3D);
        // So that there is only one on the screen.
        ui.0.tab = Tab::Architecture;
        ui.choose("Delete");
        assert!(ui.walls().is_empty());
        // The last tool used was for walls.
        ui.named(key::Named::Enter);
        assert!(matches!(ui.0.tool, Some(Tool::Wall(_))));
        ui.right_click(PLAN);
        ui.choose("Cancel");
        ui.right_click(PLAN);
        ui.choose("Cancel");
        assert!(ui.0.tool.is_none());
        ui.right_click(PLAN);
        ui.choose("Repeat Wall");
        assert!(matches!(ui.0.tool, Some(Tool::Wall(_))));
    }

    #[test]
    fn similar_things_start_set_up_the_same() {
        let (mut ui, [a, b]) = room();
        let first = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("Height", |t| {
            t.set_parameter(first, BuiltIn::TopConstraint, Value::Element(None))?;
            t.set_parameter(first, BuiltIn::UnconnectedHeight, Value::Length(1100.0))
        });
        ui.0.select(Some(first));
        ui.type_keys("cs");
        assert_eq!(ui.wall_tool().settings.to_level, None);
        assert_eq!(ui.wall_tool().settings.unconnected_height, 1100.0);
        ui.act(|s| drop(s.click("Line").unwrap()));
        ui.click(Point::new(a.x, b.y + 60.0));
        ui.click(Point::new(b.x, b.y + 60.0));
        assert_eq!(ui.walls().last().unwrap().height(), 1100.0);
    }

    #[test]
    fn a_selection_is_narrowed_by_category() {
        let (mut ui, [a, b]) = room();
        ui.type_keys("dr");
        ui.click(Point::new((a.x + b.x) / 2.0, a.y));
        ui.type_keys("md");
        let outside = |p: Point, by| Point::new(p.x + by, p.y + by);
        ui.drag(
            outside(a, -20.0),
            outside(b, 20.0),
            keyboard::Modifiers::empty(),
        );
        assert_eq!(ui.selected(), 5);
        ui.choose("5 selected");
        ui.choose("Check none");
        ui.choose("Doors");
        ui.choose("Apply");
        assert_eq!(ui.selected(), 1);
        assert!(ui.0.filter.is_some(), "Apply leaves it open");
        ui.named(key::Named::Escape);
        assert!(ui.0.filter.is_none());
        assert_eq!(ui.selected(), 1);
    }

    #[test]
    fn arrays_and_pins_work_from_the_toolbar() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let edge = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(edge);
        assert_eq!(ui.selected(), 1);
        ui.type_keys("pn");
        ui.named(key::Named::Delete);
        assert_eq!(ui.walls().len(), 4);
        assert!(ui.0.status().contains("pinned"), "{}", ui.0.status());
        ui.type_keys("up");
        ui.choose("Array");
        ui.enter("amount", "3");
        ui.click(Point::new(edge.x, edge.y));
        ui.click(Point::new(edge.x, edge.y - 30.0));
        assert_eq!(ui.walls().len(), 6, "{}", ui.0.status());
        // It can have more in it afterwards, and then fewer.
        ui.click(edge);
        ui.enter("array-count", "5");
        ui.act(|s| {
            s.tap_key(key::Named::Enter);
        });
        assert_eq!(ui.walls().len(), 8, "{}", ui.0.status());
        ui.enter("array-count", "2");
        ui.act(|s| {
            s.tap_key(key::Named::Enter);
        });
        assert_eq!(ui.walls().len(), 5, "{}", ui.0.status());
        assert_eq!(ui.0.doc.groups().count(), 2);
        // The same from the number on the plan.
        let plan = ui.0.active.unwrap();
        let wall = ui.0.doc.group(ui.0.doc.groups().next().unwrap().0);
        ui.0.set_selection(wall.unwrap().members().clone());
        let count = plan::Message::Count(2, Point::new(200.0, 200.0));
        let _ = ui.0.update(Message::Plan(plan, count));
        ui.enter("distance", "4");
        ui.act(|s| {
            s.tap_key(key::Named::Enter);
        });
        assert_eq!(ui.walls().len(), 7, "{}", ui.0.status());
        // What is pinned has a pin, which lets it go.
        let one = *ui.0.view.selected.first().unwrap();
        ui.type_keys("pn");
        assert!(ui.0.doc.is_pinned(one));
        let _ = ui.0.update(Message::Plan(plan, plan::Message::Unpin(one)));
        assert!(!ui.0.doc.is_pinned(one));
    }

    #[test]
    fn schedules_work_things_out_and_go_to_spreadsheets() {
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let id = ui.0.doc.schedules()[0];
        ui.0.show_schedule_options(id);
        let change = schedule_options::Change::Calculate;
        let _ =
            ui.0.update(Message::ScheduleOptions(schedule_options::Message::Change(
                change,
            )));
        let field = ui.0.doc.schedule(id).unwrap().fields.len();
        let typed = |ui: &mut Ui, slot, text: &str| {
            use schedule_options::Message as M;
            let _ =
                ui.0.update(Message::ScheduleOptions(M::Typed(slot, text.into())));
            let _ = ui.0.update(Message::ScheduleOptions(M::Submitted));
        };
        use schedule_options::Slot;
        typed(&mut ui, Slot::Formula(field - 1), "Area * nonsense");
        assert!(ui.0.status().contains("formula"), "{}", ui.0.status());
        typed(&mut ui, Slot::Formula(field - 1), "Area * 2");
        typed(&mut ui, Slot::Heading(field - 1), "Both, sides");
        // A heading over two of them, taken off one again.
        let over = |ui: &Ui| {
            let schedule = ui.0.doc.schedule(id).unwrap();
            let over = schedule.headings_over().into_iter();
            over.filter_map(|(name, n)| Some((name?.to_string(), n)))
                .collect::<Vec<_>>()
        };
        typed(&mut ui, Slot::Over(0), "What");
        typed(&mut ui, Slot::Over(1), " What ");
        assert_eq!(over(&ui), [("What".to_string(), 2)]);
        typed(&mut ui, Slot::Over(1), "");
        assert_eq!(over(&ui), [("What".to_string(), 1)]);
        let text = schedule::delimited(&ui.0.doc, &ui.0.model, id).unwrap();
        let mut lines = text.lines();
        let headings = lines.next().unwrap();
        assert!(headings.starts_with('\u{feff}'), "{headings}");
        assert!(headings.ends_with("\"Both, sides (m²)\""), "{headings}");
        assert_eq!(lines.clone().count(), 512);
        let first: Vec<_> = lines.next().unwrap().split(',').collect();
        let number = |i: usize| first[i].parse::<f64>().unwrap();
        assert!(
            (number(field - 1) - number(field - 3) * 2.0).abs() < 0.011,
            "{first:?}"
        );

        use paramaxis_core::Share;
        let send = |ui: &mut Ui, change| {
            let message = schedule_options::Message::Change(change);
            let _ = ui.0.update(Message::ScheduleOptions(message));
        };
        send(
            &mut ui,
            schedule_options::Change::Percentage(0, Some(Share { by: None })),
        );
        let text = schedule::delimited(&ui.0.doc, &ui.0.model, id).unwrap();
        assert!(
            text.lines()
                .next()
                .unwrap()
                .ends_with("\"Both, sides (%)\"")
        );
        ui.act(|s| drop(s.find("Both, sides (%)").unwrap()));
        // Nothing is left behind by one that is removed.
        send(&mut ui, schedule_options::Change::RemoveField(field - 1));
        assert!(ui.0.doc.schedule(id).unwrap().calculations.is_empty());
    }

    #[test]
    fn long_schedules_are_split_on_sheets() {
        use crate::sheet::Edit;
        use paramaxis_core::{Placed, Point2, Sheet, Viewport};
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let id = ui.0.doc.schedules()[0];
        let mut sheet = None;
        let viewport = Viewport {
            view: Placed::Schedule(id),
            at: Point2::new(200.0, 0.0),
            scale: 1,
            part: None,
        };
        ui.0.change("Sheet", |t| {
            sheet = Some(t.create_sheet(Sheet {
                number: "S1".into(),
                name: "Walls".into(),
                viewports: vec![viewport],
                ..Default::default()
            })?);
            Ok(())
        });
        let sheet = sheet.unwrap();
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Sheet(
                sheet,
            ))));
        ui.act(|_| {});
        ui.0.sheets.get_mut(&sheet).unwrap().selected = Some(0);
        let edit = |ui: &mut Ui, e| drop(ui.0.update(Message::SheetOptions(e)));
        let views = |ui: &Ui| ui.0.doc.sheet(sheet).unwrap().viewports.clone();
        edit(&mut ui, Edit::Split(4));
        let parts = views(&ui);
        assert_eq!(parts.len(), 4, "{}", ui.0.status());
        // Beside each other, with their tops level.
        assert!(parts.windows(2).all(|w| w[0].at.y == w[1].at.y));
        let apart = parts[1].at.x - parts[0].at.x;
        assert!(apart > 50.0);
        assert!((parts[3].at.x - parts[0].at.x - apart * 3.0).abs() < 1e-6);
        ui.act(|_| {});
        let words = ui.0.sheets[&sheet].words();
        let count = |what: &str| words.iter().filter(|w| *w == what).count();
        assert_eq!(count("Length (mm)"), 4);
        let titles = words.iter().filter(|w| w.ends_with(" of 4)")).count();
        assert_eq!(titles, 4, "{words:?}");
        let model = &ui.0.model;
        let rows = ui.0.doc.schedule_rows(id, model).unwrap().len();
        assert_eq!(count("Generic - 200mm"), rows);

        // For those on other sheets: take away what is not wanted here.
        edit(&mut ui, Edit::Part(3));
        assert_eq!(views(&ui)[0].part.unwrap().nth, 3);
        edit(&mut ui, Edit::Remove);
        assert_eq!(views(&ui).len(), 3);
        ui.0.sheets.get_mut(&sheet).unwrap().selected = Some(1);
        edit(&mut ui, Edit::Split(2));
        assert_eq!(views(&ui).len(), 2);
        edit(&mut ui, Edit::Split(1));
        let whole = views(&ui);
        assert_eq!((whole.len(), whole[0].part), (1, None));
        ui.0.doc.undo(4);
        ui.0.model_changed();
        assert_eq!(views(&ui).len(), 4);
        edit(&mut ui, Edit::Split(1));
        let back = views(&ui)[0].at;
        assert!(
            (back.x - 200.0).abs() < 1e-6 && back.y.abs() < 1e-6,
            "{back:?}"
        );
    }

    #[test]
    fn columns_of_schedules_are_dragged_hidden_and_put_on_sheets() {
        use paramaxis_core::{Placed, Point2, Sheet, Viewport};
        use schedule::Message as S;
        use schedule_options::{Change, Message as M, Slot};
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let id = ui.0.doc.schedules()[0];
        let width = |ui: &Ui, i: usize| ui.0.doc.schedule(id).unwrap().fields[i].width;
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Schedule(id, m)));
        // Letting go without moving changes nothing.
        send(&mut ui, S::Grab(2, 900.0));
        send(&mut ui, S::Dropped);
        assert_eq!(width(&ui, 2), None);
        send(&mut ui, S::Grab(2, 900.0));
        send(&mut ui, S::Dragged(600.0));
        send(&mut ui, S::Dragged(0.0));
        assert_eq!(width(&ui, 2), None, "only once it is let go");
        send(&mut ui, S::Dropped);
        assert_eq!(width(&ui, 2), Some(4.0), "never less");
        send(&mut ui, S::Dragged(400.0));
        assert_eq!(width(&ui, 2), Some(4.0));
        ui.0.set_column_width(id, 2, Some(20.0));

        // On paper too, with what is too long on more lines.
        let items = |ui: &mut Ui| -> Vec<crate::drawing::Item> {
            let mut sheet = None;
            ui.0.change("Sheet", |t| {
                let viewport = Viewport {
                    view: Placed::Schedule(id),
                    at: Point2::new(100.0, 100.0),
                    scale: 1,
                    part: None,
                };
                sheet = Some(t.create_sheet(Sheet {
                    number: format!("S{}", t.sheets().len()),
                    name: "Types".into(),
                    viewports: vec![viewport],
                    ..Default::default()
                })?);
                Ok(())
            });
            let app = &ui.0;
            let sheet = sheet.unwrap();
            let drawn = crate::sheet::on_paper(&app.doc, &app.model, &app.view.scene, sheet);
            drawn.1.items
        };
        let texts = |ui: &mut Ui| -> Vec<String> {
            let text = items(ui).into_iter().filter_map(|i| match i {
                crate::drawing::Item::Text { text, .. } => Some(text),
                _ => None,
            });
            text.collect()
        };
        let all = texts(&mut ui);
        assert!(all.iter().any(|t| t == "Type"));
        assert!(!all.iter().any(|t| t == "Generic - 200mm"), "in two lines");
        assert!(all.iter().any(|t| t.starts_with("Generic")));

        ui.0.show_schedule_options(id);
        let option = |ui: &mut Ui, m| drop(ui.0.update(Message::ScheduleOptions(m)));
        option(&mut ui, M::Typed(Slot::Width(2), "wide".into()));
        option(&mut ui, M::Submitted);
        assert!(ui.0.status().contains("not a width"), "{}", ui.0.status());
        option(&mut ui, M::Typed(Slot::Width(2), "60 mm".into()));
        option(&mut ui, M::Submitted);
        assert_eq!(width(&ui, 2), Some(60.0));
        assert!(texts(&mut ui).iter().any(|t| t == "Generic - 200mm"));
        send(&mut ui, S::Fit(2));
        assert_eq!(width(&ui, 2), None);
        // Rows and lettering have sizes of their own, or the usual ones.
        use schedule_options::Size;
        let look = |ui: &Ui| ui.0.doc.schedule(id).unwrap().look;
        option(&mut ui, M::Typed(Slot::Size(Size::Row), "big".into()));
        option(&mut ui, M::Submitted);
        assert!(ui.0.status().contains("not a size"), "{}", ui.0.status());
        option(&mut ui, M::Typed(Slot::Size(Size::Row), "12".into()));
        option(&mut ui, M::Typed(Slot::Size(Size::Text), "5 mm".into()));
        option(&mut ui, M::Submitted);
        assert_eq!((look(&ui).row, look(&ui).text), (Some(12.0), Some(5.0)));
        option(&mut ui, M::Typed(Slot::Size(Size::Text), "900".into()));
        option(&mut ui, M::Submitted);
        assert_eq!(look(&ui).text, Some(5.0));
        for which in [Size::Row, Size::Text] {
            option(&mut ui, M::Typed(Slot::Size(which), String::new()));
        }
        option(&mut ui, M::Submitted);
        assert_eq!(look(&ui), Default::default());
        // Each part has lettering of its own, and headings rows of their own.
        let height_of = |items: &[crate::drawing::Item], word: &str| {
            let found = items.iter().find_map(|i| match i {
                crate::drawing::Item::Text { text, look, at, .. } if text == word => {
                    Some((*look, *at))
                }
                _ => None,
            });
            found.unwrap()
        };
        let before = items(&mut ui);
        let name = ui.0.doc.schedule(id).unwrap().name.clone();
        let (plain, type_at) = height_of(&before, "Type");
        let below = type_at.y - height_of(&before, &name).1.y;
        assert!(!plain.bold);
        option(&mut ui, M::Typed(Slot::Size(Size::HeadingRow), "20".into()));
        option(&mut ui, M::Submitted);
        assert_eq!(look(&ui).heading_row, Some(20.0));
        let mut bold = look(&ui);
        bold.headings_look.bold = true;
        bold.title_look.underline = true;
        bold.text_look.italic = true;
        option(&mut ui, M::Change(Change::Look(bold)));
        let after = items(&mut ui);
        let (heading, at) = height_of(&after, "Type");
        assert!(heading.bold && !heading.italic);
        let (title, title_at) = height_of(&after, &name);
        let now = at.y - title_at.y;
        assert!(now < below - 1.0, "lower in a taller row: {now} {below}");
        assert!(title.underline);
        let under = after.iter().any(|i| match i {
            crate::drawing::Item::Line { points, .. } => {
                points.len() == 2
                    && (points[0].y - points[1].y).abs() < 1e-9
                    && points[0].y < title_at.y
                    && points[0].y > title_at.y - 5.0
                    && (points[0].x - title_at.x).abs() < 1e-6
            }
            _ => false,
        });
        assert!(under, "the title is underlined");
        let rows = after
            .iter()
            .filter(|i| matches!(i, crate::drawing::Item::Text { look, .. } if look.italic));
        assert!(rows.count() > 1);
        let mut wrong = look(&ui);
        wrong.text_look.capitals = true;
        option(&mut ui, M::Change(Change::Look(wrong)));
        assert!(!look(&ui).text_look.capitals, "{}", ui.0.status());
        option(&mut ui, M::Change(Change::Look(Default::default())));
        option(&mut ui, M::Change(Change::Hidden(2, true)));
        assert!(!texts(&mut ui).iter().any(|t| t == "Type"));
        let csv = schedule::delimited(&ui.0.doc, &ui.0.model, id).unwrap();
        assert!(!csv.lines().next().unwrap().contains("Type"));
        option(&mut ui, M::Change(Change::Hidden(2, false)));
        option(&mut ui, M::Done);

        // By hand: the line is just right of what a number is headed with.
        let mut heading = iced::Rectangle::default();
        ui.act(|s| heading = s.find("Length (mm)").unwrap().bounds());
        let from = Point::new(heading.x + heading.width + 4.0, heading.center_y());
        let left = mouse::Button::Left;
        ui.press(from, left);
        for x in [5.0, 20.0, 50.0] {
            ui.move_to(Point::new(from.x + x, from.y));
        }
        let to = Point::new(from.x + 50.0, from.y);
        assert_eq!(width(&ui, 3), None);
        ui.release(to, left);
        let wide = width(&ui, 3).unwrap();
        ui.act(|s| heading = s.find("Length (mm)").unwrap().bounds());
        let now = heading.x + heading.width + 4.0;
        assert!((now - to.x).abs() < 6.0, "{now} {to:?} {wide}");
        // Moving on afterwards leaves it alone.
        ui.move_to(from);
        assert_eq!(width(&ui, 3), Some(wide));
    }

    #[test]
    fn angles_lines_and_heights_are_drawn_on_plans() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.choose("Annotate");
        ui.choose("Angle");
        ui.click(Point::new((a.x + b.x) / 2.0, a.y));
        ui.click(Point::new(a.x, (a.y + b.y) / 2.0));
        ui.click(Point::new(a.x + 25.0, a.y + 25.0));
        let angles = of(&ui, Category::Dimensions);
        assert_eq!(angles.len(), 1, "{}", ui.0.status());
        let view = ui.0.front_plan().unwrap();
        let written = ui.0.doc.annotations(view, &ui.0.model);
        let paramaxis_core::Annotation::Drawn(_, drawn) = &written[0].1 else {
            panic!("{written:?}");
        };
        assert_eq!(drawn.label.as_ref().unwrap().1, "90°");

        ui.choose("Detail line");
        ui.choose("Dashed");
        ui.click(Point::new(a.x - 30.0, a.y - 30.0));
        ui.click(Point::new(b.x + 30.0, a.y - 30.0));
        ui.named(key::Named::Enter);
        assert_eq!(of(&ui, Category::DetailLines).len(), 1, "{}", ui.0.status());
        ui.choose("Hatched region");
        for (x, y) in [(20.0, 20.0), (60.0, 20.0), (60.0, 60.0)] {
            ui.click(Point::new(a.x + x, a.y + y));
        }
        ui.named(key::Named::Enter);
        assert_eq!(
            of(&ui, Category::FilledRegions).len(),
            1,
            "{}",
            ui.0.status()
        );
        ui.choose("Spot height");
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert_eq!(of(&ui, Category::SpotElevations).len(), 1);
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.click(Point::new((a.x + b.x) / 2.0, a.y - 30.0));
        assert_eq!(ui.selected(), 1);
        ui.named(key::Named::Delete);
        assert!(of(&ui, Category::DetailLines).is_empty());
    }

    #[test]
    fn elevations_are_measured_and_written_on() {
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let source = Source::Facing(Facing::South);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Elevation(
                source,
            ))));
        ui.0.run(Command::Draft(DraftKind::Measure));
        ui.0.tab = Tab::Annotate;
        // Where a height in the elevation is on screen depends on the layout, so
        // these go in as the view would send them.
        let at = paramaxis_core::Point2::new;
        let send = |ui: &mut Ui, message| drop(ui.0.update(Message::Elevation(source, message)));
        for p in [at(0.0, 0.0), at(0.0, 3200.0), at(-800.0, 1000.0)] {
            send(&mut ui, elevation::Message::Drawing(p, 50.0));
            send(&mut ui, elevation::Message::Drew(p, 50.0));
        }
        let side = paramaxis_core::Side::Facing(Facing::South);
        let found = ui.0.doc.drawn_on(side, 100.0);
        assert_eq!(found.len(), 1, "{}", ui.0.status());
        assert_eq!(found[0].2.label.as_ref().unwrap().1, "3200");
        ui.choose("Text");
        send(&mut ui, elevation::Message::Drew(at(2000.0, 1500.0), 50.0));
        ui.type_keys("render");
        ui.named(key::Named::Enter);
        let found = ui.0.doc.drawn_on(side, 100.0);
        assert_eq!(found.len(), 2, "{}", ui.0.status());
        ui.choose("Angle");
        assert!(matches!(ui.0.tool, Some(Tool::Draft(..))));
        ui.named(key::Named::Escape);
        // A click in the middle of the view picks something without trouble.
        let here = ui.centre_of("Annotate");
        ui.click(Point::new(here.x, 500.0));
    }

    #[test]
    fn sheets_and_views_are_printed_as_asked() {
        use crate::print::Message as P;
        let (mut ui, _) = room();
        let mut sheets = vec![];
        for number in ["A101", "A102"] {
            ui.0.change("Sheet", |t| {
                let sheet = paramaxis_core::Sheet {
                    number: number.into(),
                    name: "Plan".into(),
                    ..Default::default()
                };
                sheets.push(t.create_sheet(sheet)?);
                Ok(())
            });
        }
        let press = keyboard::Key::Character("p".into());
        let _ =
            ui.0.update(Message::Key(press, keyboard::Modifiers::COMMAND));
        assert_eq!(ui.0.review.page, Some(review::Page::Print));
        fn tell(ui: &mut Ui, message: P) {
            let message = review::Message::Print(message);
            let _ = ui.0.update(Message::Review(message));
        }
        // What is in front is a plan, at its own scale with room round it.
        let (name, whole) = ui.0.printed().unwrap().remove(0);
        assert!(name.starts_with("Floor Plan"), "{name}");
        assert_eq!((whole.scale, whole.within), (1.0, None));
        assert!(
            whole.size.0 > 20.0 && whole.size.0 < 841.0,
            "{:?}",
            whole.size
        );
        // Only part of it can be seen once it is closer.
        let view = ui.0.front_plan().unwrap();
        let plan = ui.0.plans.get_mut(&view).unwrap();
        let size = plan.seen.get();
        let at = paramaxis_core::Point2::new;
        let near = crate::plan::Transform::fit(&[at(-300.0, -300.0), at(900.0, 600.0)], size);
        plan.set_view(Some(near));
        tell(&mut ui, P::Range(crate::print::Range::Seen));
        let seen = ui.0.printed().unwrap().remove(0).1;
        assert!(seen.within.is_some() && seen.size.0 < whole.size.0);

        tell(&mut ui, P::Range(crate::print::Range::Chosen));
        assert!(ui.0.printed().is_err(), "nothing is chosen yet");
        tell(&mut ui, P::Print);
        ui.centre_of("Not printed: choose some sheets or views first.");
        for sheet in [sheets[1], sheets[0]] {
            tell(
                &mut ui,
                P::Choose(paramaxis_core::Printed::Sheet(sheet), true),
            );
        }
        let names = |ui: &Ui| -> Vec<String> {
            let pages = ui.0.printed().unwrap().into_iter();
            pages.map(|(name, _)| name).collect()
        };
        assert_eq!(names(&ui), ["A101: Plan", "A102: Plan"], "in order");
        ui.choose("Last page first");
        assert_eq!(names(&ui), ["A102: Plan", "A101: Plan"]);
        tell(&mut ui, P::Paper(Some(paramaxis_core::PaperSize::A3)));
        let page = ui.0.printed().unwrap().remove(0).1;
        assert_eq!(page.size, (420.0, 297.0));
        assert!((page.scale - 0.5).abs() < 0.001, "A1 on A3");

        // Kept in the project by name, less what is deleted later.
        ui.enter("Print set", "Issue");
        tell(&mut ui, P::KeepSet);
        ui.enter("Print setup", "Half size");
        tell(&mut ui, P::KeepSetup);
        tell(&mut ui, P::Paper(None));
        tell(&mut ui, P::ChooseAll(false));
        assert!(ui.0.printed().is_err());
        ui.0.change("Delete", |t| t.delete(sheets[0]));
        tell(&mut ui, P::UseSet("Issue".into()));
        tell(&mut ui, P::UseSetup("Half size".into()));
        assert_eq!(names(&ui), ["A102: Plan"]);
        assert_eq!(ui.0.printed().unwrap()[0].1.size, (420.0, 297.0));
        tell(&mut ui, P::ForgetSet);
        assert!(ui.0.doc.project().print_sets.is_empty());
        assert_eq!(ui.0.doc.project().print_setups.len(), 1);
        tell(&mut ui, P::Done(Ok(Some("Sent 1 page to Plotter.".into()))));
        assert_eq!(ui.0.review.page, None);
        assert_eq!(ui.0.status(), "Sent 1 page to Plotter.");
    }

    #[test]
    fn keynotes_are_chosen_from_a_file() {
        use crate::keynotes::Message as K;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let file = std::env::temp_dir().join(format!("keynotes-{}.txt", std::process::id()));
        let says = "F\tMasonry\nF10\tFacing brick\tF\nF30\tWall ties\tF\nP20\tSkirting";
        std::fs::write(&file, says).unwrap();
        ui.choose("Annotate");
        ui.choose("Keynote");
        ui.choose("Choose…");
        let loaded = K::Loaded(Some(file.clone()));
        let _ =
            ui.0.update(Message::Review(review::Message::Keynotes(loaded)));
        assert_eq!(ui.0.status(), "4 keynotes read.");
        ui.choose("▸");
        ui.choose("F10");
        ui.choose("Use");
        // Its two clicks are all that it needs now.
        let above = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(above);
        ui.click(Point::new(b.x + 60.0, a.y - 40.0));
        let used = |ui: &Ui| ui.0.doc.keynotes_used();
        assert_eq!(used(&ui), [("F10".to_string(), "Facing brick".to_string())]);

        // Another is typed as before, but chosen rather than finished.
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.choose("Keynote");
        ui.click(above);
        ui.click(Point::new(b.x + 60.0, a.y + 60.0));
        ui.choose("Choose…");
        ui.choose("P20");
        ui.choose("Use");
        assert_eq!(used(&ui).len(), 2, "{}", ui.0.status());

        // On a sheet they can go by numbers, and one can become another.
        let plan = ui.0.front_plan().unwrap();
        ui.0.change("Sheet", |t| {
            let mut sheet = paramaxis_core::Sheet {
                number: "A1".into(),
                name: "Plans".into(),
                ..Default::default()
            };
            sheet.viewports.push(paramaxis_core::Viewport {
                view: paramaxis_core::Placed::Plan(plan),
                at: paramaxis_core::Point2::new(200.0, 200.0),
                scale: 100,
                part: None,
            });
            t.create_sheet(sheet)
        });
        let shown = |ui: &Ui| {
            let all = ui.0.doc.annotations(plan, &ui.0.model).into_iter();
            let all = all.filter_map(|(id, a)| match a {
                paramaxis_core::Annotation::Drawn(Category::Tags, d) => Some((id, d.label?.1)),
                _ => None,
            });
            all.collect::<Vec<_>>()
        };
        assert_eq!((&*shown(&ui)[0].1, &*shown(&ui)[1].1), ("F10", "P20"));
        let numbers = review::Message::Keynotes(K::BySheet(true));
        let _ = ui.0.update(Message::Review(numbers));
        assert_eq!((&*shown(&ui)[0].1, &*shown(&ui)[1].1), ("1", "2"));
        let _ =
            ui.0.update(Message::Review(review::Message::Keynotes(K::BySheet(
                false,
            ))));
        ui.0.run(Command::Select);
        ui.0.select(Some(shown(&ui)[0].0));
        ui.choose("Choose…");
        ui.choose("F30");
        ui.choose("Use");
        assert_eq!(shown(&ui)[0].1, "F30");

        // What the file says now.
        std::fs::write(&file, says.replace("Wall ties", "Steel ties")).unwrap();
        ui.choose("Choose…");
        ui.choose("Reload");
        assert_eq!(used(&ui)[0].1, "Steel ties");
        std::fs::remove_file(&file).unwrap();
        ui.choose("Reload");
        ui.centre_of("Not read: it is not there any more.");
        assert_eq!(used(&ui)[0].1, "Steel ties");
    }

    #[test]
    fn keynotes_come_from_types_and_materials() {
        use crate::keynotes::Message as K;
        use paramaxis_core::{Layer, LayerFunction, WallStructure};
        use paramaxis_tools::KeynoteFrom;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let kind = ui.0.doc.default_wall_type();
        ui.0.change("Keynotes", |t| {
            let layer = Layer {
                material: Some(t.add_material("Facing Brick")?),
                ..Layer::new(LayerFunction::Structure, 200.0)
            };
            t.set_structure(kind, WallStructure::new(vec![], vec![layer], vec![])?)?;
            t.set_project(paramaxis_core::ProjectInfo {
                keynotes: "F10 = Brick wall; F30 = Brick".into(),
                ..Default::default()
            })
        });
        let shown = |ui: &Ui| ui.0.doc.keynotes_used();
        ui.choose("Annotate");
        ui.choose("Keynote");
        let _ = ui.0.update(Message::KeynoteFrom(KeynoteFrom::Element));
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert!(
            ui.0.status().contains("Click something"),
            "{}",
            ui.0.status()
        );
        let (wall, beside) = (
            Point::new((a.x + b.x) / 2.0, a.y),
            Point::new(b.x + 60.0, a.y - 40.0),
        );
        // The first asks what the type is, and the next knows.
        ui.click(wall);
        ui.click(beside);
        assert_eq!(ui.0.review.page, Some(review::Page::Keynotes));
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Keynotes(m)));
        };
        send(&mut ui, K::Choose("F10".into()));
        send(&mut ui, K::Use);
        assert_eq!(shown(&ui), [("F10".to_string(), "Brick wall".to_string())]);
        ui.click(wall);
        ui.click(Point::new(beside.x, beside.y + 90.0));
        assert_eq!(ui.0.review.page, None);

        let _ = ui.0.update(Message::KeynoteFrom(KeynoteFrom::Material));
        ui.click(wall);
        ui.click(Point::new(beside.x, beside.y + 150.0));
        assert_eq!(ui.0.review.page, Some(review::Page::Keynotes));
        send(&mut ui, K::Choose("F30".into()));
        send(&mut ui, K::Use);
        assert_eq!(shown(&ui).len(), 2, "{}", ui.0.status());
        let mut all = ui.0.doc.materials().into_iter();
        let brick = all.find(|m| ui.0.doc.name(*m) == Ok("Facing Brick"));
        let brick = brick.unwrap();
        assert_eq!(ui.0.doc.material(brick).unwrap().keynote, "F30");

        // A tag says what it is in words, and is no keynote.
        ui.named(key::Named::Escape);
        ui.choose("Material tag");
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert!(
            ui.0.status().contains("with a material"),
            "{}",
            ui.0.status()
        );
        ui.click(wall);
        ui.click(Point::new(beside.x, beside.y + 200.0));
        assert_eq!((ui.0.review.page, shown(&ui).len()), (None, 2));
        let says = |ui: &Ui| {
            let view = ui.0.front_plan().unwrap();
            let all = ui.0.doc.annotations(view, &ui.0.model).into_iter();
            let words = all.filter_map(|(_, a)| match a {
                paramaxis_core::Annotation::Drawn(Category::Tags, d) => {
                    Some((d.lines.len(), d.label?.1))
                }
                _ => None,
            });
            words.collect::<Vec<_>>()
        };
        assert!(
            says(&ui).contains(&(1, "Facing Brick".into())),
            "{:?}",
            says(&ui)
        );
        ui.0.change("Describe", |t| {
            let mut new = t.material(brick)?.clone();
            new.description = "Red facing brick".into();
            t.set_material(brick, new)
        });
        assert!(says(&ui).contains(&(1, "Red facing brick".into())));
    }

    #[test]
    fn keynotes_are_typed_and_listed() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.choose("Annotate");
        ui.choose("Keynote");
        ui.click(Point::new((a.x + b.x) / 2.0, a.y));
        ui.click(Point::new(b.x + 60.0, a.y - 40.0));
        ui.type_keys("F10");
        assert!(ui.0.doc.keynotes_used().is_empty(), "not until Enter");
        ui.named(key::Named::Enter);
        ui.0.change("Keynotes", |t| {
            t.set_project(paramaxis_core::ProjectInfo {
                keynotes: "F10 = Facing brick; P20 = Skirting".into(),
                ..Default::default()
            })
        });
        let used = ui.0.doc.keynotes_used();
        assert_eq!(used, [("F10".to_string(), "Facing brick".to_string())]);
        let here = paramaxis_core::Placed::Plan(ui.0.front_plan().unwrap());
        let north = paramaxis_core::Placed::Elevation(Facing::North);
        assert_eq!(ui.0.doc.keynotes_on(&[here, north]).len(), 1);
        assert!(ui.0.doc.keynotes_on(&[north]).is_empty());
        ui.choose("North arrow");
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.click(middle);
        ui.click(Point::new(middle.x + 40.0, middle.y));
        ui.choose("Revision cloud");
        for (x, y) in [(10.0, 10.0), (60.0, 10.0), (60.0, 60.0)] {
            ui.click(Point::new(a.x + x, a.y + y));
        }
        ui.named(key::Named::Enter);
        let view = ui.0.front_plan().unwrap();
        assert_eq!(
            ui.0.doc.annotations(view, &ui.0.model).len(),
            3,
            "{}",
            ui.0.status()
        );
    }

    #[test]
    fn upright_views_can_leave_things_out() {
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let source = Source::Facing(Facing::South);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Elevation(
                source,
            ))));
        let all = ui.0.view.scene.len();
        let camera = ui.0.view.camera;
        ui.choose("View");
        ui.choose("What views show…");
        ui.choose("Walls");
        assert!(ui.0.view.scene.is_empty(), "{}", ui.0.status());
        assert!(!ui.0.model.walls().is_empty(), "they are only hidden");
        assert!(ui.0.partial.is_empty(), "the elevation still has them");
        ui.choose("Same in every view here");
        assert!(ui.0.partial[&source].1.is_empty());
        // New walls stay out of sight too, and all come back in place.
        let id = ui.0.doc.levels()[0];
        ui.0.change("Delete", |t| t.delete(id));
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert!(ui.0.view.scene.is_empty());
        ui.choose("Walls");
        assert_eq!(ui.0.view.scene.len(), all);
        assert_eq!(ui.0.view.scene.centre(), ui.0.scene.centre());
        assert_eq!(format!("{:?}", ui.0.view.camera), format!("{camera:?}"));
        let again = Document::from_file(&ui.0.doc.to_file()).unwrap();
        let side = source.side();
        assert!(again.hidden_on(side).contains(&Category::Walls));
    }

    #[test]
    fn a_roof_is_drawn_on_an_elevation() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.choose("Extruded roof");
        let source = Source::Facing(Facing::South);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        ui.choose("Curved");
        let walls = || ui.0.model.walls().values();
        let xs = walls().flat_map(|w| w.outline()).map(|p| p.x);
        let (left, right) = xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        let depth = walls().flat_map(|w| w.outline()).map(|p| p.y);
        let (near, far) = depth.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        let points = [
            (left, 3000.0),
            ((left + right) / 2.0, 3800.0),
            (right, 3000.0),
        ];
        for (x, z) in points {
            let at = paramaxis_core::Point2::new(x, z);
            let drew = elevation::Message::Drew(at, 10.0);
            let _ = ui.0.update(Message::Elevation(source, drew));
        }
        assert!(ui.0.model.slabs().is_empty());
        // Starting 500 mm in front of the walls, on a plane that faces the view.
        let (a, b) = ((left, near - 500.0), (right, near - 500.0));
        let [a, b] = [a, b].map(|(x, y)| paramaxis_core::Point2::new(x, y));
        ui.0.change("Planes", |t| {
            t.create_reference_plane(None, paramaxis_core::Line2::new(a, b))?;
            let square = paramaxis_core::Line2::new(a, paramaxis_core::Point2::new(a.x, b.y + 1e3));
            t.create_reference_plane(None, square)
        });
        let near = near - 500.0;
        let facing = planes_facing(&ui.0.doc, source.side().unwrap()).unwrap();
        assert_eq!(facing.len(), 1, "only the one square to the view");
        let _ = ui.0.update(Message::StartAt(Some(facing[0].0)));
        ui.named(key::Named::Enter);
        let slabs = ui.0.model.slabs();
        assert_eq!(slabs.len(), 1, "{}", ui.0.status());
        let roof = slabs.values().next().unwrap();
        assert!(roof.faces.len() > 4 && (roof.bottom - 3000.0).abs() < 1.0);
        let ends = roof.loops[0].iter().map(|p| p.y);
        let (a, b) = ends.fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        assert!((a - near).abs() < 1.0 && (b - far).abs() < 1.0);
    }

    #[test]
    fn a_drawing_is_linked_and_its_layers_hidden() {
        use paramaxis_exchange::{CadFormat, CadItem, CadShape, write_cad};
        let mut ui = Ui::with(sample::empty().unwrap());
        let line = |layer: &str, y: f64| CadItem {
            layer: layer.into(),
            color: paramaxis_core::Color { r: 0, g: 0, b: 0 },
            shape: CadShape::Line {
                points: [0.0, 5000.0]
                    .map(|x| paramaxis_core::Point2::new(x, y))
                    .to_vec(),
                closed: false,
                width: 0.1,
                pattern: paramaxis_core::Dashes::SOLID,
            },
        };
        let bytes = write_cad(&[line("A", 0.0), line("B", 900.0)], 1.0, CadFormat::Dwg);
        let name = format!("paramaxis-ui-link-{}.dwg", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, bytes.unwrap()).unwrap();
        let linked = review::Message::Linked(Some(file.clone()));
        let _ = ui.0.update(Message::Review(linked));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(ui.0.doc.drawings().len(), 1, "{}", ui.0.status());
        let shown = |ui: &Ui| {
            let id = ui.0.doc.drawings()[0].0;
            ui.0.doc.placed_drawing(id).unwrap().paths().count()
        };
        assert_eq!(shown(&ui), 2);
        ui.0.run(Command::Review(review::Page::Links));
        ui.choose("Layers…");
        ui.choose("B");
        assert_eq!(shown(&ui), 1);
        ui.choose("Back");
        ui.choose("Reload");
        assert!(ui.0.status().contains("not there"), "{}", ui.0.status());
        assert_eq!(shown(&ui), 1);
    }

    #[test]
    fn plans_are_cropped_and_enlarged() {
        use crate::drawing::Item;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let plan = ui.0.front_plan().unwrap();
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.0.run(Command::Draft(DraftKind::Callout));
        // Round one corner of the room.
        ui.click(Point::new(a.x - 20.0, a.y - 20.0));
        ui.click(middle);
        let callout = ui.0.front_plan().unwrap();
        assert!(callout != plan && ui.0.tool.is_none(), "{}", ui.0.status());
        let name = ui.0.doc.name(callout).unwrap().to_string();
        assert!(name.ends_with("- Callout 1"), "{name}");
        assert_eq!(ui.0.doc.view_scale(callout), Ok(50));
        // It prints nothing outside its crop, and the plan says where it is.
        let drawn = |ui: &Ui, view| ui.0.plans[&view].drawing();
        let [low, high] = ui.0.doc.crop(callout).unwrap();
        let (p, q) = drawn(&ui, callout).bounds().unwrap();
        assert!(p.x * 50.0 >= low.x - 1.0 && p.y * 50.0 >= low.y - 1.0);
        assert!(q.x * 50.0 <= high.x + 1.0 && q.y * 50.0 <= high.y + 1.0);
        let says = |d: &crate::drawing::Drawing| {
            let mut items = d.items.iter();
            items.any(|i| matches!(i, Item::Text { text, .. } if *text == name))
        };
        assert!(says(&drawn(&ui, plan)) && !says(&drawn(&ui, callout)));

        // Cropping the callout further, and then showing all of it.
        ui.choose("Crop…");
        assert!(matches!(&ui.0.tool, Some(Tool::Draft(t, _)) if t.kind == DraftKind::Crop));
        ui.0.run(Command::Select);
        ui.choose("Show all of it");
        assert_eq!(ui.0.doc.crop(callout), None);
        assert_eq!(ui.0.doc.stored_crop(callout), Some([low, high]));
        ui.0.run(Command::CropPlan(Cropping::Toggle));
        assert_eq!(ui.0.doc.crop(callout), Some([low, high]));

        // The plan it is of has its outline to take hold of.
        ui.0.open_view(Panel::Plan(plan));
        ui.move_to(PLAN);
        let on_plan = |ui: &Ui, x: f64, y: f64| {
            let plan = &ui.0.plans[&plan];
            let size = plan.seen.get();
            let at = paramaxis_core::Point2::new(x, y);
            in_pane(plan.transform(size).to_screen(at, size), size)
        };
        let none = keyboard::Modifiers::empty();
        // On its right side, but away from any wall and from its middle.
        let quarter = low.y + (high.y - low.y) * 0.25;
        let side = on_plan(&ui, high.x, quarter);
        // The place of the pane is only known within a few pixels.
        let found = (-9..10).map(|x| Point::new(side.x + x as f32, side.y));
        let found = found.into_iter().find(|at| {
            ui.click(*at);
            ui.0.callout_in_hand() == Some(callout)
        });
        let side = found.unwrap_or_else(|| panic!("{}", ui.0.status()));
        assert!(ui.0.status().contains(&name), "{}", ui.0.status());
        let before = ui.0.doc.crop(callout).unwrap();
        ui.drag(side, Point::new(side.x + 30.0, side.y - 20.0), none);
        let after = ui.0.doc.crop(callout).unwrap();
        let size = |[a, b]: [paramaxis_core::Point2; 2]| (b.x - a.x, b.y - a.y);
        assert!(after[0].x > before[0].x && after[0].y > before[0].y);
        assert!((size(after).0 - size(before).0).abs() < 1e-6);
        ui.0.travel(history::Message::Undo(1));
        // By the dot, only that side goes.
        let dot = Point::new(side.x, on_plan(&ui, high.x, (low.y + high.y) / 2.0).y);
        ui.drag(dot, Point::new(dot.x + 30.0, dot.y), none);
        let after = ui.0.doc.crop(callout).unwrap();
        assert!(after[0] == before[0] && after[1].x > before[1].x && after[1].y == before[1].y);
        ui.0.travel(history::Message::Undo(1));
        // A double click opens it, and Delete takes it away.
        let twice = |ui: &mut Ui, at: Point| {
            ui.act(|s| {
                s.point_at(at);
                s.simulate(simulator::click());
                s.simulate(simulator::click());
            });
        };
        twice(&mut ui, side);
        assert_eq!(ui.0.front_plan(), Some(callout));
        ui.0.open_view(Panel::Plan(plan));
        assert_eq!(ui.0.callout_in_hand(), Some(callout));
        ui.named(key::Named::Delete);
        assert!(ui.0.doc.view_kind(callout).is_err() && ui.0.callout_in_hand().is_none());
        ui.0.travel(history::Message::Undo(1));
        ui.named(key::Named::Escape);
        ui.0.open_view(Panel::Plan(callout));

        // Its right edge is dragged, by the dot in the middle of that.
        let plans = |ui: &Ui| ui.0.plans[&callout].crop.unwrap();
        ui.move_to(PLAN);
        let dot = {
            let plan = &ui.0.plans[&callout];
            let size = plan.seen.get();
            let side = paramaxis_core::Point2::new(high.x, (low.y + high.y) / 2.0);
            in_pane(plan.transform(size).to_screen(side, size), size)
        };
        let none = keyboard::Modifiers::empty();
        ui.drag(dot, Point::new(dot.x - 40.0, dot.y), none);
        assert!(plans(&ui)[1].x < high.x, "{}", ui.0.status());
        let now = ui.0.doc.crop(callout).unwrap();
        assert_eq!(now, plans(&ui));
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(plans(&ui), [low, high]);

        ui.0.run(Command::CropPlan(Cropping::Edges));
        assert!(ui.0.doc.hides_crop(callout) && ui.0.plans[&callout].hides_crop);
        ui.0.run(Command::CropPlan(Cropping::Round));
        let [a, b] = ui.0.doc.crop(callout).unwrap();
        assert!(a.x <= low.x + 1e3 && b.x >= high.x && b.y >= high.y);
        ui.0.change("Delete", |t| t.delete(plan));
        assert!(ui.0.doc.view_kind(callout).is_ok());
    }

    #[test]
    fn views_are_cropped_to_shapes() {
        use crate::drawing::Item;
        use paramaxis_core::{Facing, Point2, Side, is_inside};
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let view = ui.0.front_plan().unwrap();
        let whole = ui.0.plans[&view].drawing().items.len();
        let (x, y) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        // All of the room but its upper right quarter.
        let (left, right) = (a.x - 25.0, b.x + 25.0);
        let (top, bottom) = (a.y - 25.0, b.y + 25.0);
        let corners = [
            (left, bottom),
            (right, bottom),
            (right, y),
            (x, y),
            (x, top),
            (left, top),
        ];
        ui.choose("to a shape…");
        for (x, y) in corners {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        let shape = ui.0.doc.crop_shape(view).cloned();
        let shape = shape.unwrap_or_else(|| panic!("{}", ui.0.status()));
        assert_eq!(shape.len(), 6);
        assert!(ui.0.tool.is_none());
        let plan = &ui.0.plans[&view];
        let inner = shape[3];
        let gone = Point2::new(inner.x + 300.0, inner.y + 300.0);
        assert!(!plan.is_shown(gone));
        // Nothing in the notch is drawn, though there is still the rest.
        let drawn = plan.drawing();
        let scale = f64::from(ui.0.doc.view_scale(view).unwrap());
        let mut lines = 0;
        for item in &drawn.items {
            let loops = match item {
                Item::Line { points, .. } => vec![points.clone()],
                Item::Fill { loops, .. } => loops.clone(),
                _ => vec![],
            };
            for q in loops.concat() {
                lines += 1;
                let q = Point2::new(q.x * scale, q.y * scale);
                let in_notch = q.x > inner.x + 1.0 && q.y > inner.y + 1.0;
                assert!(!in_notch, "{q:?} {inner:?}");
            }
        }
        assert!(lines > 8 && whole > 0);

        // A corner is dragged, unless its sides would cross others.
        let none = keyboard::Modifiers::empty();
        let place = |ui: &Ui, q: Point2| {
            let plan = &ui.0.plans[&view];
            let size = plan.seen.get();
            in_pane(plan.transform(size).to_screen(q, size), size)
        };
        ui.move_to(PLAN);
        let from = place(&ui, inner);
        ui.drag(from, Point::new(from.x - 30.0, from.y + 10.0), none);
        let now = ui.0.doc.crop_shape(view).unwrap().clone();
        assert!(now[3].x < inner.x - 10.0, "{now:?} {}", ui.0.status());
        assert_eq!(now[0], shape[0]);
        let from = place(&ui, now[3]);
        let beyond = place(&ui, now[0]);
        ui.drag(from, Point::new(beyond.x - 40.0, beyond.y + 40.0), none);
        assert_eq!(ui.0.doc.crop_shape(view), Some(&now), "{}", ui.0.status());
        assert_eq!(ui.0.plans[&view].shape.as_ref(), Some(&now));
        ui.0.run(Command::CropPlan(Cropping::Round));
        assert!(ui.0.doc.crop_shape(view).is_none());

        // Elevations too, with the gable of a lean-to say.
        let side = Side::Facing(Facing::South);
        let source = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(source));
        ui.0.run(Command::Draft(DraftKind::CropShape));
        ui.move_to(PLAN);
        let on_side = |ui: &Ui, x: f64, z: f64| {
            let on = &ui.0.elevations[&source];
            let size = on.seen.get();
            in_pane(on.transform(size).to_screen(Point2::new(x, z), size), size)
        };
        let [(low, high), _] =
            paramaxis_tools::extent(&ui.0.model, &paramaxis_tools::Plane::facing(Facing::South))
                .unwrap();
        for (x, z) in [(low - 200.0, 100.0), (high, 100.0), (low - 200.0, 2500.0)] {
            let at = on_side(&ui, x, z);
            ui.click(at);
        }
        ui.named(key::Named::Enter);
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        let shape = ui.0.doc.upright(Some(side)).crop_shape.unwrap();
        assert_eq!(
            (shape.len(), ui.0.elevations[&source].shape.as_ref()),
            (3, Some(&shape))
        );
        let on = &ui.0.elevations[&source];
        assert!(on.keeps(Point2::new(low, 300.0)) && !on.keeps(Point2::new(high - 100.0, 2000.0)));
        let sheet = paramaxis_core::Sheet::default();
        let viewport = paramaxis_core::Viewport {
            view: paramaxis_core::Placed::Elevation(Facing::South),
            at: Point2::default(),
            scale: 50,
            part: None,
        };
        let (doc, model, scene) = (&ui.0.doc, &ui.0.model, &ui.0.scene);
        let drawn = crate::drawing::of(doc, model, scene, &sheet, &viewport);
        let wide: Vec<_> = shape
            .iter()
            .map(|q| Point2::new(q.x / 50.0, q.y / 50.0))
            .collect();
        let outlines = drawn.items.iter().zip(drawn.layers());
        let mut seen = 0;
        for (item, layer) in outlines {
            if let (Item::Line { points, .. }, "Outlines" | "Walls") = (item, layer) {
                for w in points.windows(2) {
                    seen += 1;
                    let middle = Point2::new((w[0].x + w[1].x) / 2.0, (w[0].y + w[1].y) / 2.0);
                    assert!(is_inside(&wide, middle), "{middle:?}");
                }
            }
        }
        assert!(seen > 0, "some of the wall is left");
    }

    #[test]
    fn large_plans_are_split_into_parts() {
        use crate::properties::Message as P;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let whole = ui.0.front_plan().unwrap();
        let _ = ui.0.update(Message::Properties(P::PartView(whole)));
        let part = ui.0.front_plan().unwrap();
        assert_eq!(ui.0.doc.whole_view(part), whole, "{}", ui.0.status());
        assert_eq!(ui.0.doc.name(part), Ok("L1 - Part 1"));
        // It asks for its corners at once.
        ui.click(Point::new(a.x - 30.0, a.y - 30.0));
        ui.click(Point::new((a.x + b.x) / 2.0, b.y + 30.0));
        assert!(ui.0.doc.crop(part).is_some(), "{}", ui.0.status());
        assert_eq!(ui.0.doc.crop(whole), None);
        ui.named(key::Named::Escape);
        // What is drawn in it is in the whole plan.
        let wall = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("Tag", |t| {
            t.create_tag(part, wall, paramaxis_core::Point2::new(500.0, 500.0), false)
                .map(drop)
        });
        let count = |ui: &Ui, view| ui.0.doc.annotations(view, &ui.0.model).len();
        assert!(count(&ui, part) > 0, "{}", ui.0.status());
        assert_eq!(count(&ui, part), count(&ui, whole));
        let _ = ui.centre_of("L1 - Part 1");
        let _ = ui.0.update(Message::Properties(P::OwnView(part)));
        assert_eq!(ui.0.doc.whole_view(part), part);
        let _ = ui.0.update(Message::Properties(P::PartView(whole)));
        ui.named(key::Named::Escape);
        // With the part gone, only the copy is left for the level.
        let _ = ui.0.update(Message::Properties(P::DeleteView(part)));
        let _ = ui.0.update(Message::Properties(P::DeleteView(whole)));
        assert!(ui.0.status().contains("at least one"), "{}", ui.0.status());
    }

    #[test]
    fn matchlines_say_where_a_plan_goes_on() {
        use crate::properties::Message as P;
        use paramaxis_core::{Draft, Placed};
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let whole = ui.0.front_plan().unwrap();
        let middle = (a.x + b.x) / 2.0;
        ui.0.run(Command::Draft(DraftKind::Matchline));
        ui.click(Point::new(middle, a.y - 30.0));
        ui.click(Point::new(middle, b.y + 30.0));
        ui.named(key::Named::Enter);
        let drafts = |ui: &Ui| -> Vec<(ElementId, Draft)> {
            let all = ui.0.doc.annotations(whole, &ui.0.model).into_iter();
            all.filter_map(|(id, _)| Some((id, ui.0.doc.draft(id)?.clone())))
                .collect()
        };
        let made = drafts(&ui);
        let [(line, Draft::Matchline { points, everywhere })] = &made[..] else {
            panic!("{made:?} {}", ui.0.status());
        };
        assert!(points.len() == 2 && *everywhere);
        ui.0.run(Command::Select);
        ui.0.select(Some(*line));
        ui.act(|s| drop(s.click("On every plan").unwrap()));
        let off = ui.0.doc.draft(*line);
        assert!(matches!(
            off,
            Some(Draft::Matchline {
                everywhere: false,
                ..
            })
        ));

        let _ = ui.0.update(Message::Properties(P::PartView(whole)));
        let part = ui.0.front_plan().unwrap();
        ui.named(key::Named::Escape);
        ui.0.dock.open(Panel::Plan(whole));
        ui.0.sync_views();
        // With nothing cropped yet, there is none to say is the next.
        ui.0.run(Command::Draft(DraftKind::Reference));
        ui.click(Point::new(middle + 40.0, (a.y + b.y) / 2.0));
        let made = drafts(&ui);
        let (
            note,
            Draft::Reference {
                to: None,
                mark: None,
                ..
            },
        ) = &made[1]
        else {
            panic!("{made:?} {}", ui.0.status());
        };
        ui.0.run(Command::Select);
        ui.0.select(Some(*note));
        let _ = ui.centre_of("Refers to");
        let _ = ui.0.update(Message::ReferTo(*note, Placed::Plan(part)));
        let to = ui.0.doc.draft(*note);
        let wanted = Some(Placed::Plan(part));
        assert!(matches!(to, Some(Draft::Reference { to, .. }) if *to == wanted));
    }

    #[test]
    fn views_on_sheets_are_numbered() {
        use crate::sheet::Edit;
        use paramaxis_core::Placed;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = Placed::Plan(ui.0.front_plan().unwrap());
        let north = Placed::Elevation(paramaxis_core::Facing::North);
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        for view in [plan, north] {
            let choices = sheet::choices(&ui.0.doc, ui.0.doc.sheet(id).unwrap());
            let choice = choices.into_iter().find(|c| c.view == view).unwrap();
            let _ = ui.0.update(Message::SheetOptions(Edit::Place(choice)));
        }
        // The last one placed is selected, and its number is there to change.
        ui.enter("Number on Sheet", "1");
        let place = |ui: &Ui, view| ui.0.doc.place_on_sheet(view).unwrap();
        assert!(place(&ui, north).starts_with("1 / "), "{}", ui.0.status());
        assert!(place(&ui, plan).starts_with("2 / "));
        ui.enter("Number on Sheet", "7B");
        assert!(place(&ui, north).starts_with("7B / "));
        // What is on paper says so too.
        let says = ui.0.sheets[&id].words();
        assert!(says.contains(&"7B".to_string()), "{says:?}");
        assert!(!says.contains(&"1".to_string()), "{says:?}");
    }

    #[test]
    fn sheets_are_written_on() {
        use paramaxis_core::{Point2, Side};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        let send = |ui: &mut Ui, message| drop(ui.0.update(Message::Sheet(id, message)));
        let at = Point2::new;
        // A general note, typed where it goes.
        ui.0.run(Command::Note);
        assert!(!ui.0.status().contains("Open a"), "{}", ui.0.status());
        send(&mut ui, sheet::Message::Drew(at(40.0, 500.0), 1.0));
        ui.type_keys("Do not scale");
        assert!(ui.0.drafting_on(id).unwrap().preview.is_some());
        ui.named(key::Named::Enter);
        ui.named(key::Named::Escape);
        let words = |ui: &Ui| ui.0.sheets[&id].words();
        assert!(
            words(&ui).contains(&"Do not scale".to_string()),
            "{}",
            ui.0.status()
        );

        // A cloud, whose revision the sheet then lists.
        ui.0.change("Revision", |t| {
            let mut all = t.revisions();
            all.add();
            t.set_revisions(all, &[])
        });
        ui.0.run(Command::Draft(DraftKind::Cloud));
        for (x, y) in [(30.0, 480.0), (120.0, 480.0), (120.0, 520.0), (30.0, 520.0)] {
            send(&mut ui, sheet::Message::Drawing(at(x, y), 1.0));
            send(&mut ui, sheet::Message::Drew(at(x, y), 1.0));
        }
        ui.named(key::Named::Enter);
        ui.named(key::Named::Escape);
        assert_eq!(
            words(&ui).iter().filter(|w| *w == "P01").count(),
            1,
            "{}",
            ui.0.status()
        );
        let sheet = ui.0.doc.sheet(id).unwrap().clone();
        assert_eq!(ui.0.doc.sheet_revisions(&sheet)[0].number, "P01");

        // Only what suits paper can be there.
        ui.0.run(Command::Draft(DraftKind::Keynote));
        send(&mut ui, sheet::Message::Drew(at(40.0, 40.0), 1.0));
        assert!(
            ui.0.status().contains("cannot go on a sheet"),
            "{}",
            ui.0.status()
        );
        ui.named(key::Named::Escape);

        // They are picked, dragged and deleted like anything else.
        let (note, _, _) = ui.0.doc.notes()[0];
        assert_eq!(ui.0.doc.drafted_side(note), Some(Side::Sheet(id)));
        send(&mut ui, sheet::Message::PickedMark(note, Choice::Replace));
        assert_eq!(ui.selected(), 1);
        let _ = ui.centre_of("Edit text…");
        send(&mut ui, sheet::Message::MovedMark(note, 10.0, -5.0));
        assert_eq!(ui.0.doc.note(note).unwrap().at, at(50.0, 495.0));
        ui.0.run(Command::Delete);
        assert!(ui.0.doc.notes().is_empty());
        // What is left goes with the sheet.
        ui.0.change("Delete", |t| t.delete(id));
        assert!(
            ui.0.doc
                .instances_of(ui.0.doc.types_in(Category::DetailLines)[0])
                .is_empty()
        );
    }

    #[test]
    fn title_blocks_have_pictures() {
        use crate::drawing::Item;
        use paramaxis_core::{ImportedDrawing, ImportedPicture, Point2, Sheet};
        let mut ui = Ui::with(sample::empty().unwrap());
        let mut file = std::io::Cursor::new(vec![]);
        let logo = image::RgbaImage::from_pixel(4, 2, image::Rgba([200, 40, 30, 255]));
        logo.write_to(&mut file, image::ImageFormat::Png).unwrap();
        let block = ImportedDrawing {
            name: "Studio".into(),
            layers: vec!["Logo".into()],
            pictures: vec![ImportedPicture {
                layer: 0,
                name: "logo.png".into(),
                corner: Point2::new(300.0, 10.0),
                across: Point2::new(40.0, 0.0),
                up: Point2::new(0.0, 20.0),
                file: file.into_inner().into(),
                clip: None,
            }],
            ..Default::default()
        };
        let mut sheets = vec![];
        ui.0.change("Sheets", |t| {
            t.set_title_block("Studio", Arc::new(block))?;
            for number in ["A1", "A2"] {
                sheets.push(t.create_sheet(Sheet {
                    number: number.into(),
                    name: "Plan".into(),
                    title_block: Some("Studio".into()),
                    ..Default::default()
                })?);
            }
            Ok(())
        });
        let drawn = |id| sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
        let [first, second] = [0, 1].map(|i| match drawn(sheets[i]).items.remove(0) {
            Item::Picture {
                low, high, picture, ..
            } => (low, high, picture),
            other => panic!("{other:?}"),
        });
        assert_eq!(
            (first.0, first.1),
            (Point2::new(300.0, 10.0), Point2::new(340.0, 30.0))
        );
        // It is read, and put in a PDF, once for them all.
        assert!(Arc::ptr_eq(&first.2, &second.2));
        let pdf = sheet::pdf(&ui.0.doc, &ui.0.model, &ui.0.view.scene, &sheets);
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(text.matches("/ColorSpace /DeviceRGB").count(), 1);
    }

    #[test]
    fn views_line_up_with_guide_grids() {
        use paramaxis_core::Placed;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.front_plan().unwrap();
        ui.0.change("Grids", |t| {
            let at = paramaxis_core::Point2::new;
            t.create_grid(
                None,
                paramaxis_core::Line2::new(at(700.0, -3000.0), at(700.0, 9000.0)),
            )?;
            t.create_grid(
                None,
                paramaxis_core::Line2::new(at(-3000.0, 450.0), at(9000.0, 450.0)),
            )
        });
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        let place = |ui: &mut Ui, view| {
            let sheet = ui.0.doc.sheet(id).unwrap();
            let mut all = sheet::choices(&ui.0.doc, sheet).into_iter();
            let choice = all.find(|c| c.view == view).unwrap();
            let _ =
                ui.0.update(Message::SheetOptions(sheet::Edit::Place(choice)));
        };
        let edit = |ui: &mut Ui, edit| drop(ui.0.update(Message::SheetOptions(edit)));
        edit(&mut ui, sheet::Edit::NewGuide);
        let name = ui.0.doc.sheet(id).unwrap().guide.clone().unwrap();
        assert_eq!(name, "Guide grid 1");
        ui.enter("Guide Spacing", "50");
        ui.enter("From the Left", "20 mm");
        edit(&mut ui, sheet::Edit::Submitted);
        let guide = ui.0.doc.project().guides.remove(0);
        assert_eq!(
            (guide.spacing, guide.low.x, guide.low.y),
            (50.0, 20.0, 10.0)
        );
        let (w, _) = ui.0.doc.sheet_size(ui.0.doc.sheet(id).unwrap());
        assert_eq!(guide.high.x, w, "as wide as it was");

        // Where the grids of the plan are on the sheet, from its drawing.
        place(&mut ui, Placed::Plan(plan));
        let crossing = |ui: &Ui| {
            let sheet = ui.0.doc.sheet(id).unwrap();
            let whole = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
            let lines = whole.items.iter().filter_map(|i| match i {
                crate::drawing::Item::Line { points, .. } if points.len() == 2 => Some(points),
                _ => None,
            });
            // They are the longest lines that are not of the sheet itself.
            let grids = lines.filter(|l| {
                let length = (l[0].x - l[1].x).hypot(l[0].y - l[1].y);
                (length - 120.0).abs() < 0.5
            });
            let (mut x, mut y) = (f64::NAN, f64::NAN);
            for l in grids {
                match (l[0].x - l[1].x).abs() < 0.01 {
                    true => x = l[0].x,
                    false => y = l[0].y,
                }
            }
            (x, y, sheet.viewports[0].at)
        };
        let off =
            |v: f64, from: f64| ((v - from) / 50.0 - ((v - from) / 50.0).round()).abs() * 50.0;
        let (x, y, at) = crossing(&ui);
        assert!(x.is_finite() && y.is_finite());
        let scale = ui.0.sheets[&id]
            .transform(ui.0.sheets[&id].seen.get())
            .scale();
        // To within five pixels of a line each way.
        let to = |v: f64, from: f64| {
            let line = ((v - from) / 50.0).round() * 50.0 + from;
            line - v + 5.0 * scale
        };
        let by = (to(x, 20.0), to(y, 10.0));
        let carried = ui.0.sheets[&id].carried(0, by, 8.0 * scale);
        let _ = ui.0.update(Message::Sheet(
            id,
            sheet::Message::Moved(0, carried.0, carried.1),
        ));
        let (x, y, moved) = crossing(&ui);
        assert!(off(x, 20.0) < 1e-6 && off(y, 10.0) < 1e-6, "{x} {y}");
        assert_ne!(at, moved);
        // Too far from any, it goes where it is put.
        let free = ui.0.sheets[&id].carried(0, (20.0, 20.0), 8.0 * scale.min(1.0));
        assert_eq!(free, (20.0, 20.0));

        // Never on paper, and a new name goes wherever it is used.
        let plain = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
        edit(&mut ui, sheet::Edit::Guide(None));
        assert_eq!(ui.0.sheets[&id].carried(0, by, 8.0 * scale), by);
        let without = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
        assert_eq!(plain.items.len(), without.items.len());
        edit(&mut ui, sheet::Edit::Guide(Some(name)));
        let _ =
            ui.0.update(Message::Sheet(id, sheet::Message::Picked(None)));
        ui.enter("Guide Name", "Plans");
        edit(&mut ui, sheet::Edit::Submitted);
        ui.0.add_sheet();
        let next = ui.0.sheet_in_hand().unwrap();
        let shown = |ui: &Ui, id| ui.0.doc.sheet(id).unwrap().guide.clone();
        assert_eq!(shown(&ui, next).as_deref(), Some("Plans"));
        ui.enter("Guide Spacing", "wide");
        edit(&mut ui, sheet::Edit::Submitted);
        assert!(ui.0.status().contains("not a length"), "{}", ui.0.status());
        edit(&mut ui, sheet::Edit::RemoveGuide);
        assert_eq!((shown(&ui, id), shown(&ui, next)), (None, None));
    }

    #[test]
    fn revisions_are_listed_once_for_every_sheet() {
        use crate::revisions::Message as M;
        let (mut ui, [a, _]) = room();
        ui.named(key::Named::Escape);
        ui.choose("View");
        ui.choose("Revisions…");
        // Nothing typed is nothing kept.
        ui.choose("OK");
        assert!(ui.0.doc.revisions().all.is_empty());
        ui.choose("Revisions…");
        ui.enter("revision 0", "First issue");
        ui.choose("Add");
        ui.enter("revision 1", "Doors moved");
        ui.enter("revision date 1", "14 Dec");
        ui.choose("Numbering");
        ui.enter("numbering 0", "Planning");
        ui.enter("numbering prefix 0", "PL");
        ui.choose("OK");
        let list = ui.0.doc.revisions();
        assert_eq!(list.all.len(), 2, "{}", ui.0.status());
        assert_eq!(list.all[1].numbering.as_deref(), Some("Planning"));

        ui.choose("Annotate");
        ui.choose("Revision cloud");
        for (x, y) in [(10.0, 10.0), (60.0, 10.0), (60.0, 60.0)] {
            ui.click(Point::new(a.x + x, a.y + y));
        }
        ui.named(key::Named::Enter);
        ui.named(key::Named::Escape);
        let view = ui.0.front_plan().unwrap();
        let cloud = ui.0.doc.annotations(view, &ui.0.model)[0].0;
        assert_eq!(ui.0.doc.cloud_revision(cloud), Some(Some(2)));
        ui.0.select(Some(cloud));
        // What it is for is beside the plan, and can be changed there.
        let _ = ui.centre_of("Revision");
        let _ = ui.0.update(Message::CloudRevision(cloud, Some(1)));
        assert_eq!(ui.0.doc.cloud_revision(cloud), Some(Some(1)));

        // Its number is dragged by the foot of its triangle, and put back.
        let tag = |ui: &Ui| {
            let all = ui.0.doc.annotations(view, &ui.0.model).into_iter();
            let mut drawn = all.filter_map(|(id, a)| match a {
                paramaxis_core::Annotation::Drawn(_, d) if id == cloud => Some(d),
                _ => None,
            });
            drawn.next().unwrap()
        };
        let before = tag(&ui);
        let round = &before.lines.last().unwrap().0;
        let plan = &ui.0.plans[&view];
        let size = plan.seen.get();
        let foot = paramaxis_core::Point2::new((round[0].x + round[1].x) / 2.0, round[0].y);
        let foot = in_pane(plan.transform(size).to_screen(foot, size), size);
        let to = Point::new(foot.x + 80.0, foot.y - 60.0);
        ui.drag(foot, to, keyboard::Modifiers::empty());
        let (was, now) = (before.label.clone().unwrap().0, tag(&ui).label.unwrap().0);
        assert!(
            now.x > was.x && now.y > was.y,
            "{was:?} {now:?} {}",
            ui.0.status()
        );
        assert!(ui.0.doc.is_number_moved(cloud));
        ui.choose("Put its number back");
        assert_eq!(tag(&ui).label, before.label);

        ui.0.select(None);
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        ui.choose("PL02  Doors moved  14 Dec");
        let place = |ui: &mut Ui| {
            let sheet = ui.0.doc.sheet(id).unwrap();
            let mut all = sheet::choices(&ui.0.doc, sheet).into_iter();
            let plan = all.find(|c| c.view == paramaxis_core::Placed::Plan(view));
            let edit = sheet::Edit::Place(plan.unwrap());
            let _ = ui.0.update(Message::SheetOptions(edit));
        };
        let listed = |ui: &Ui| -> Vec<String> {
            let sheet = ui.0.doc.sheet(id).unwrap();
            let all = ui.0.doc.sheet_revisions(sheet).into_iter();
            all.map(|r| r.number).collect()
        };
        assert_eq!(listed(&ui), ["PL02"]);
        place(&mut ui);
        assert_eq!(listed(&ui), ["PL01", "PL02"]);
        let drawn = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
        let says = |what: &str| {
            let is = |i: &&crate::drawing::Item| matches!(i, crate::drawing::Item::Text { text, .. } if text == what);
            drawn.items.iter().filter(is).count()
        };
        // In the title block, and beside the cloud.
        assert_eq!((says("PL01"), says("PL02"), says("14 Dec")), (2, 1, 1));

        // Issued, it stays as it is until that is taken back.
        ui.0.run(Command::Review(review::Page::Revisions));
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Revisions(m)));
        };
        send(&mut ui, M::Issued(0, true));
        send(
            &mut ui,
            M::Typed(0, crate::revisions::Slot::Date, "no".into()),
        );
        send(&mut ui, M::Select(0));
        send(&mut ui, M::Delete);
        send(&mut ui, M::Merge(true));
        send(&mut ui, M::Apply);
        let list = ui.0.doc.revisions();
        assert_eq!((list.all.len(), list.all[0].date.as_str()), (2, ""));
        ui.0.change("Delete", |t| t.delete(cloud));
        assert!(ui.0.status().contains("issued"), "{}", ui.0.status());
        assert!(ui.0.doc.cloud_revision(cloud).is_some());
    }

    #[test]
    fn a_title_block_comes_from_a_cad_file() {
        use crate::drawing::Item;
        use paramaxis_exchange::{CadFormat, CadItem, CadShape, read_cad, write_cad};
        let mut ui = Ui::with(sample::empty().unwrap());
        let at = paramaxis_core::Point2::new;
        ui.0.change("Sheet", |t| {
            t.create_sheet(paramaxis_core::Sheet {
                number: "S-204".into(),
                name: "Roof plan".into(),
                size: paramaxis_core::PaperSize::A3,
                revisions: "P1 = First issue; P2 = Doors moved".into(),
                ..Default::default()
            })
        });
        let item = |shape| CadItem {
            layer: "Frame".into(),
            color: paramaxis_core::Color { r: 0, g: 0, b: 0 },
            shape,
        };
        let frame = [
            at(15.0, 5.0),
            at(415.0, 5.0),
            at(415.0, 292.0),
            at(15.0, 292.0),
        ];
        let items = [
            item(CadShape::Fill {
                loops: vec![vec![at(20.0, 10.0), at(40.0, 10.0), at(30.0, 20.0)]],
            }),
            item(CadShape::Line {
                points: frame.to_vec(),
                closed: true,
                width: 0.5,
                pattern: paramaxis_core::Dashes::SOLID,
            }),
            item(CadShape::Text {
                at: at(300.0, 10.0),
                height: 5.0,
                angle: 0.0,
                text: "{Number} {revision}: {name}, {Revision 2} {reason 2}{reason 3}{odd 1}"
                    .into(),
                bold: false,
                italic: false,
            }),
        ];
        let bytes = write_cad(&items, 1.0, CadFormat::Dxf).unwrap();
        let read = read_cad(bytes, "Frame").map(Some);
        let id = ui.0.doc.sheets()[0];
        let _ = ui.0.update(Message::TitleBlock(id, read));
        let drawn = |ui: &Ui| sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
        let words = |d: &crate::drawing::Drawing| -> Vec<String> {
            let words = d.items.iter().filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            });
            words.collect()
        };
        let sheet = drawn(&ui);
        assert_eq!(
            words(&sheet),
            ["S-204 P2: Roof plan, P1 First issue{odd 1}"],
            "{}",
            ui.0.status()
        );
        // Its logo is filled and its border is as heavy as it was drawn.
        let filled = sheet
            .items
            .iter()
            .filter(|i| matches!(i, Item::Fill { .. }));
        assert_eq!(filled.count(), 1);
        let heavy = |i: &&Item| matches!(i, Item::Line { width, .. } if *width == 0.5);
        assert_eq!(sheet.items.iter().filter(heavy).count(), 1);
        // Where its file has it, as that is on the paper.
        let (low, high) = sheet.bounds().unwrap();
        assert!((low.x - 15.0).abs() < 0.1 && (high.y - 292.0).abs() < 0.1);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Sheet(id))));
        // A long name gets smaller, to end before the border.
        let mut long = ui.0.doc.sheet(id).unwrap().clone();
        long.name = "Roof plan with every rooflight, vent and gutter on it".into();
        let usual = ui.0.doc.sheet(id).unwrap().clone();
        ui.0.change("Name", |t| t.set_sheet(id, long));
        let written = drawn(&ui).items.into_iter().find_map(|i| match i {
            Item::Text { height, text, .. } => Some((height, text)),
            _ => None,
        });
        let (height, text) = written.unwrap();
        let end = 300.0 + crate::drawing::width_of(&text, height);
        assert!(height < 5.0 && end > 412.0 && end < 415.0, "{height} {end}");
        ui.0.change("Name", |t| t.set_sheet(id, usual));
        // Another sheet starts with the same one, and can have the usual one.
        ui.0.add_sheet();
        let other = ui.0.sheet_in_hand().unwrap();
        let block = |ui: &Ui, id| ui.0.doc.sheet(id).unwrap().title_block.clone();
        assert_eq!(block(&ui, other).as_deref(), Some("Frame"));
        let edit = |ui: &mut Ui, edit| drop(ui.0.update(Message::SheetOptions(edit)));
        edit(&mut ui, sheet::Edit::Block(None));
        assert_eq!(block(&ui, other), None);
        assert_eq!(words(&drawn(&ui)).len(), 1, "the first keeps its own");
        ui.choose("On all sheets");
        assert!(words(&drawn(&ui)).len() > 10);
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(words(&drawn(&ui)).len(), 1);
        // Out of the project, it is off every sheet that had it.
        edit(&mut ui, sheet::Edit::Block(Some("Frame".into())));
        ui.choose("Remove");
        assert!(ui.0.doc.project().title_blocks.is_empty());
        assert_eq!((block(&ui, id), block(&ui, other)), (None, None));
        assert!(words(&drawn(&ui)).len() > 10);
    }

    #[test]
    fn projects_know_where_they_are() {
        use crate::coordinates::{Field, Message as M};
        use paramaxis_core::{Draft, Placed, Point2, SpotSays, Viewport};
        let (mut ui, _) = room();
        let view = ui.0.active_plan().unwrap();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let at = Point2::new(1000.0, 2000.0);
        let mut made = None;
        ui.0.change("Draw", |t| {
            let (says, turn) = (SpotSays::Survey, 0.0);
            t.create_draft(view, Draft::Spot { at, says })
                .map(|id| made = Some(id))?;
            let is_true = true;
            t.create_draft(view, Draft::North { at, turn, is_true })?;
            Ok(())
        });
        ui.0.select(made);
        ui.0.run(Command::Review(review::Page::Coordinates));
        let send = |ui: &mut Ui, message| {
            let message = review::Message::Coordinates(message);
            let _ = ui.0.update(Message::Review(message));
        };
        let typed = |ui: &mut Ui, field, value: &str| send(ui, M::Typed(field, value.into()));
        ui.act(|s| drop(s.find("True north").unwrap()));
        typed(&mut ui, Field::East, "five");
        send(&mut ui, M::Ok);
        assert!(ui.0.review.coordinates.problem().contains("East needs"));
        typed(&mut ui, Field::East, "531234.567");
        typed(&mut ui, Field::North, "180000");
        typed(&mut ui, Field::Turn, "30°");
        send(&mut ui, M::Ok);
        assert!(ui.0.review.page.is_none(), "{}", ui.0.status());
        let point = ui.0.doc.survey_point().unwrap();
        assert_eq!(point.at, at, "where the spot is");
        assert!((point.east - 531_234_567.0).abs() < 1e-3);

        // The plan says so at once, and on a sheet it turns as it is asked to.
        let words = |drawing: &crate::drawing::Drawing| {
            let all = drawing.items.iter().filter_map(|i| match i {
                crate::drawing::Item::Text { text, angle, .. } => Some((text.clone(), *angle)),
                _ => None,
            });
            all.collect::<Vec<_>>()
        };
        let says = "E 531234.567  N 180000.000";
        let drawn = words(&ui.0.plans[&view].drawing());
        assert!(drawn.contains(&(says.to_string(), 0.0)), "{drawn:?}");
        let on_sheet = |ui: &Ui| {
            let viewport = Viewport {
                view: Placed::Plan(view),
                at: Point2::default(),
                scale: 100,
                part: None,
            };
            let (doc, model, sheet) = (&ui.0.doc, &ui.0.model, paramaxis_core::Sheet::default());
            crate::drawing::of(doc, model, &ui.0.scene, &sheet, &viewport)
        };
        let (a, b) = on_sheet(&ui).bounds().unwrap();
        let to = properties::Message::ViewNorth(view, true);
        let _ = ui.0.update(Message::Properties(to));
        assert!(ui.0.status().contains("on sheets"), "{}", ui.0.status());
        let turned = on_sheet(&ui);
        let found = words(&turned);
        let angle = found.iter().find(|(text, _)| text == says).unwrap().1;
        assert!((angle - 30_f64.to_radians()).abs() < 1e-9);
        let level = |(_, angle): &&(String, f64)| angle.abs() <= std::f64::consts::FRAC_PI_2 + 1e-5;
        assert_eq!(found.iter().filter(level).count(), found.len(), "{found:?}");
        let (c, d) = turned.bounds().unwrap();
        assert!(d.x - c.x > b.x - a.x, "a turned room is wider");
        // It is the same project with its place forgotten.
        ui.0.run(Command::Review(review::Page::Coordinates));
        send(&mut ui, M::Forget);
        assert!(ui.0.doc.survey_point().is_none());
        assert_eq!(ui.0.doc.survey().turn, 30.0);
    }

    #[test]
    fn sheets_take_the_size_of_their_title_block() {
        use paramaxis_core::SheetShape;
        use paramaxis_exchange::{CadFormat, CadItem, CadShape, read_cad, write_cad};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        let at = paramaxis_core::Point2::new;
        let far = [(500.0, 200.0), (1400.0, 200.0), (1400.0, 800.0)];
        let frame = CadItem {
            layer: "Frame".into(),
            color: paramaxis_core::Color { r: 0, g: 0, b: 0 },
            shape: CadShape::Line {
                points: far
                    .into_iter()
                    .chain([(500.0, 800.0)])
                    .map(|(x, y)| at(x, y))
                    .collect(),
                closed: true,
                width: 0.5,
                pattern: paramaxis_core::Dashes::SOLID,
            },
        };
        let bytes = write_cad(&[frame], 1.0, CadFormat::Dxf).unwrap();
        let read = read_cad(bytes, "Wide").map(Some);
        let _ = ui.0.update(Message::TitleBlock(id, read));
        let name = |ui: &Ui| {
            let doc = &ui.0.doc;
            doc.sheet_size_name(doc.sheet(id).unwrap())
        };
        assert_eq!(name(&ui), "900 x 600 mm", "{}", ui.0.status());
        let paper = |ui: &Ui| {
            let app = &ui.0;
            sheet::on_paper(&app.doc, &app.model, &app.scene, id)
        };
        let (size, drawn) = paper(&ui);
        assert!((size.0 - 900.0).abs() < 0.01 && (size.1 - 600.0).abs() < 0.01);
        let (low, high) = drawn.bounds().unwrap();
        assert!(low.x.abs() < 0.1 && low.y.abs() < 0.1, "from its corner");
        assert!((high.x - 900.0).abs() < 0.1 && (high.y - 600.0).abs() < 0.1);

        // The usual one is drawn for whatever there is, upright too.
        let edit = |ui: &mut Ui, edit| drop(ui.0.update(Message::SheetOptions(edit)));
        edit(&mut ui, sheet::Edit::Block(None));
        let small = sheet::Edit::Size(paramaxis_core::PaperSize::A4, SheetShape::Upright);
        edit(&mut ui, small);
        assert_eq!(name(&ui), "A4 upright");
        let (size, drawn) = paper(&ui);
        assert_eq!(size, (210.0, 297.0));
        let (low, high) = drawn.bounds().unwrap();
        assert!(low.x >= 0.0 && high.x <= 210.0 && high.y <= 297.0);
    }

    #[test]
    fn swings_are_drawn_for_plans() {
        use crate::family::Message as M;
        use crate::family_plan::{self, Mark, Spot};
        let (mut ui, _) = room();
        let mut placed = None;
        let host = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("Door", |t| {
            let design = paramaxis_core::Design::SingleDoor;
            let family = t.load_design("Drawn", design)?;
            let type_id = t.create_type(family, "Usual")?;
            let level = t.levels()[0];
            let id = t.place_opening(&paramaxis_core::OpeningPlacement {
                type_id,
                host,
                level,
                along: 1500.0,
                sill: 0.0,
                opens_out: false,
                hinge_far: false,
            })?;
            placed = Some((family, id));
            Ok(())
        });
        let (family, id) = placed.expect("a door");
        ui.0.open_family(family);
        let shown = |ui: &Ui| {
            let walls = ui.0.plans.values().flat_map(|p| &p.walls);
            let mut all = walls.flat_map(|w| &w.openings);
            all.find(|o| o.id == id).expect("the door").clone()
        };
        assert_eq!(shown(&ui).swings().len(), 1);
        let send = |ui: &mut Ui, message| {
            let _ = ui.0.update(Message::Family(family, message));
        };
        let click = |ui: &mut Ui, x: &str, at_x: f64, y: &str, at_y: f64| {
            let mark = |formula: &str, at| Mark {
                formula: formula.into(),
                at,
            };
            let spot = Spot {
                x: mark(x, at_x),
                y: mark(y, at_y),
            };
            send(ui, M::Plan(family_plan::Message::Clicked(spot)));
        };
        ui.choose("Arc");
        click(&mut ui, "-Width/2", -450.0, "0", 0.0);
        click(&mut ui, "-Width/2", -450.0, "Width", 900.0);
        click(&mut ui, "Width/2", 450.0, "0", 0.0);
        ui.choose("Line");
        click(&mut ui, "-Width/2", -450.0, "0", 0.0);
        click(&mut ui, "-Width/2", -450.0, "Width", 900.0);
        ui.choose("Finish");
        let drawn = ui.0.doc.solids(family).unwrap();
        assert_eq!(drawn.len(), 2, "{}", ui.0.status());
        assert!(drawn.iter().all(|s| s.shape.is_line()));
        // They take the place of the usual ones.
        let now = shown(&ui);
        assert!(now.swings().is_empty());
        assert_eq!(now.panes().len(), 2);
        send(&mut ui, M::RemovePart(1));
        send(&mut ui, M::RemovePart(0));
        let pair = family::Look(paramaxis_core::Design::DoubleDoor);
        send(&mut ui, M::Looks(pair));
        assert_eq!(shown(&ui).swings().len(), 2, "{}", ui.0.status());
    }

    #[test]
    fn parts_of_a_family_are_drawn() {
        use crate::family::Message as M;
        use crate::family_plan::{self, Draws, Mark, Spot};
        let mut ui = Ui::with(sample::empty().unwrap());
        let mut made = None;
        ui.0.change("New", |t| {
            made = Some(library::create(t, "Shelf", Category::Furniture)?);
            Ok(())
        });
        let family = made.unwrap();
        ui.0.open_family(family);
        let send = |ui: &mut Ui, message| {
            let _ = ui.0.update(Message::Family(family, message));
        };
        let spot = |x: &str, at_x, y: &str, at_y| {
            let mark = |formula: &str, at| Mark {
                formula: formula.into(),
                at,
            };
            Spot {
                x: mark(x, at_x),
                y: mark(y, at_y),
            }
        };
        let click = |ui: &mut Ui, s: Spot| {
            send(ui, M::Plan(family_plan::Message::Clicked(s)));
        };
        ui.choose("Box");
        click(&mut ui, spot("-Width/2", -300.0, "0", 0.0));
        assert_eq!(ui.0.doc.solids(family).unwrap().len(), 1, "half drawn");
        click(&mut ui, spot("Width/2", 300.0, "40", 40.0));
        let solids = ui.0.doc.solids(family).unwrap();
        assert_eq!(solids.len(), 2, "{}", ui.0.status());
        assert_eq!(
            solids[1].shape,
            paramaxis_core::SolidShape::Box {
                from: ["-Width/2", "0", "0"].map(String::from),
                to: ["Width/2", "40", "Height"].map(String::from),
            }
        );
        // Dragging a corner back changes only the way that it went.
        let handle = family_plan::Handle {
            solid: 1,
            formulas: (3, 4),
            at: paramaxis_core::Point2::new(300.0, 40.0),
            tied: [None, None],
        };
        let to = spot("Width/2", 300.0, "Depth/2", 300.0);
        send(&mut ui, M::Plan(family_plan::Message::Dragged(handle, to)));
        let formulas = |ui: &Ui| -> Vec<String> {
            let solids = ui.0.doc.solids(family).unwrap();
            solids[1].shape.formulas().into_iter().cloned().collect()
        };
        assert_eq!(formulas(&ui)[3..5], ["Width/2", "Depth/2"]);
        ui.choose("Strip");
        click(&mut ui, spot("0", 0.0, "0", 0.0));
        click(&mut ui, spot("100", 100.0, "0", 0.0));
        ui.choose("Finish");
        assert_eq!(
            ui.0.doc.solids(family).unwrap().len(),
            3,
            "{}",
            ui.0.status()
        );
        send(&mut ui, M::Draw(Some(Draws::Outline)));
        click(&mut ui, spot("0", 0.0, "0", 0.0));
        ui.choose("Outline");
        assert_eq!(ui.0.doc.solids(family).unwrap().len(), 3, "given up");
        let kinds = [family::PartKind::Blend, family::PartKind::Turned];
        for (i, kind) in kinds.into_iter().enumerate() {
            // Their buttons are further down than there is room for here.
            send(&mut ui, M::AddPart(kind));
            let solids = ui.0.doc.solids(family).unwrap();
            assert_eq!(solids.len(), 4 + i, "{}", ui.0.status());
        }
    }

    #[test]
    fn materials_are_made_and_shown() {
        use crate::materials::Message as M;
        use paramaxis_core::Texture;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Review(review::Page::Materials));
        assert_eq!(ui.0.doc.materials().len(), 1, "what tiled ceilings are of");
        ui.choose("Add the usual ones");
        let count = |ui: &Ui| ui.0.doc.materials().len();
        assert_eq!(count(&ui), paramaxis_core::USUAL.len());
        ui.choose("Facing Brick");
        ui.centre_of("Nothing is made of it yet.");
        ui.enter("Material Colour", "brown");
        ui.centre_of("A colour is six digits, such as #A65844.");
        // What is wrong has to be put right first.
        ui.choose("Done");
        assert!(ui.0.review.page.is_some());
        ui.enter("Material Colour", "102030");
        ui.enter("Material Name", "Engineering Brick");
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Materials(m)));
        };
        send(&mut ui, M::Texture(Texture::Block));
        let named = |ui: &Ui, name: &str| {
            let mut all = ui.0.doc.materials().into_iter();
            all.find(|m| ui.0.doc.name(*m) == Ok(name))
        };
        let brick = named(&ui, "Engineering Brick").unwrap();
        let coat = ui.0.doc.material(brick).unwrap().coat;
        assert_eq!((coat.color.g, coat.texture), (0x20, Texture::Block));
        send(&mut ui, M::Duplicate);
        let copy = named(&ui, "Engineering Brick 2").unwrap();
        assert_eq!(ui.0.doc.material(copy).unwrap().coat, coat);
        send(&mut ui, M::Delete);
        assert_eq!(count(&ui), paramaxis_core::USUAL.len());
        // A name that is taken is not.
        ui.choose("Engineering Brick");
        ui.enter("Material Name", "Oak");
        assert_eq!(ui.0.doc.name(brick), Ok("Engineering Brick"));
        ui.centre_of("Not changed: the name \"Oak\" is already in use");
        ui.enter("Material Name", "Engineering Brick");
        ui.choose("Done");
        assert!(ui.0.review.page.is_none());
    }

    #[test]
    fn solid_text_is_written_placed_and_edited() {
        use crate::model_text::Message as M;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.choose("Model text");
        ui.centre_of("These three change every text of the type.");
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::ModelText(m)));
        };
        ui.enter("Model Text Depth", "0");
        assert!(ui.0.review.page.is_some(), "no depth");
        ui.enter("Model Text Height", "200");
        ui.enter("Model Text Depth", "30");
        assert!(ui.0.review.page.is_none(), "{}", ui.0.status());
        let texts =
            |ui: &Ui| -> Vec<ElementId> { ui.0.doc.model_texts().map(|(id, _)| id).collect() };
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        let placed = texts(&ui);
        assert_eq!(placed.len(), 1, "{}", ui.0.status());
        let text = ui.0.doc.model_text(placed[0]).unwrap().clone();
        assert_eq!((text.text.as_str(), text.depth), ("Model Text", 30.0));
        assert_eq!(
            ui.0.model.components()[&placed[0]].category,
            Category::ModelText
        );

        // On the outside of a wall, from an elevation.
        let walls = ui.0.model.walls().iter();
        let south = walls.min_by(|(_, a), (_, b)| {
            let y = |w: &paramaxis_core::WallShape| w.geometry.centerline.at(1000.0).y;
            y(a).total_cmp(&y(b))
        });
        let south = *south.unwrap().0;
        ui.0.take_plane_of(south);
        ui.named(key::Named::Space);
        let source = Source::Facing(Facing::South);
        ui.0.dock.open(Panel::Elevation(source));
        ui.0.sync_views();
        let at = paramaxis_core::Point2::new(1500.0, 1800.0);
        let _ = ui.0.update(Message::Elevation(
            source,
            elevation::Message::Drawing(at, 50.0),
        ));
        let preview = match &ui.0.tool {
            Some(Tool::Text(tool)) => tool.preview().cloned(),
            _ => None,
        };
        assert!(preview.is_some_and(|p| p.extent().0 > 1700.0));
        let _ = ui.0.update(Message::Elevation(
            source,
            elevation::Message::Drew(at, 1.0),
        ));
        let placed = texts(&ui);
        assert_eq!(placed.len(), 2, "{}", ui.0.status());
        // It stands out towards the south, whichever way the wall was drawn.
        let face = ui.0.model.walls()[&south].geometry.exterior_face.start.y;
        let letters = &ui.0.model.components()[&placed[1]].strokes;
        assert!(
            letters
                .iter()
                .flatten()
                .all(|(p, _)| p.y <= face + 0.01 && p.y >= face - 30.01)
        );
        assert_eq!(ui.0.doc.model_text(placed[1]).unwrap().rotation, 0.0);

        // Then change what it says.
        ui.named(key::Named::Escape);
        ui.0.select(Some(placed[1]));
        ui.0.run(Command::Review(review::Page::ModelText));
        use iced::widget::text_editor::{Action, Edit};
        send(&mut ui, M::Words(Action::SelectAll));
        let paste = Edit::Paste(Arc::new("Unit 4\nDeliveries".into()));
        send(&mut ui, M::Words(Action::Edit(paste)));
        send(&mut ui, M::Finish(paramaxis_core::TextFinish::Blue));
        send(&mut ui, M::Apply);
        let text = ui.0.doc.model_text(placed[1]).unwrap();
        assert_eq!(text.text, "Unit 4\nDeliveries");
        assert_eq!(text.finish, paramaxis_core::TextFinish::Blue);
        assert_eq!(text.at.y, 1800.0);
    }

    #[test]
    fn sheets_show_views_in_their_style() {
        use crate::drawing::Item;
        use paramaxis_core::{Placed, Point2, Sheet, Side, Upright, Viewport, VisualStyle};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let mut made = None;
        ui.0.change("Sheet", |t| {
            let view = |view, y| Viewport {
                view,
                at: Point2::new(200.0, y),
                scale: 100,
                part: None,
            };
            made = Some(t.create_sheet(Sheet {
                number: "A1".into(),
                name: "Views".into(),
                viewports: vec![
                    view(Placed::Elevation(Facing::South), 100.0),
                    view(Placed::Model, 300.0),
                ],
                ..Default::default()
            })?);
            Ok(())
        });
        let id = made.unwrap();
        let set = |ui: &mut Ui, style, shadows| {
            ui.0.change("Style", |t| {
                for on in [None, Some(Side::Facing(Facing::South))] {
                    let upright = Upright {
                        style: Some(style),
                        shadows,
                        ..t.upright(on)
                    };
                    t.set_upright(upright)?;
                }
                Ok(())
            });
        };
        let count = |ui: &Ui| {
            let drawing = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, id);
            let is_picture = |i: &&Item| matches!(i, Item::Picture { .. });
            let pictures = drawing.items.iter().filter(is_picture).count();
            assert_eq!(
                crate::exchange::cad_items(&drawing).len(),
                drawing.items.len() - pictures,
                "CAD files take the lines"
            );
            (pictures, drawing.items.len() - pictures)
        };
        set(&mut ui, VisualStyle::HiddenLine, false);
        let (none, hidden) = count(&ui);
        assert_eq!(none, 0);
        set(&mut ui, VisualStyle::Wireframe, true);
        let (none, through) = count(&ui);
        assert!(none == 0 && through > hidden, "{through} and {hidden}");

        set(&mut ui, VisualStyle::HiddenLine, true);
        if count(&ui).0 == 0 {
            eprintln!("skipped: no GPU available");
            return;
        }
        assert_eq!(count(&ui), (2, hidden), "for the shadows");
        set(&mut ui, VisualStyle::Shaded, false);
        assert_eq!(count(&ui), (2, hidden));
        let pdf = sheet::pdf(&ui.0.doc, &ui.0.model, &ui.0.scene, &[id]);
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(
            text.matches("/Subtype /Image").count(),
            4,
            "each with a mask"
        );
        assert!(text.contains("/P0 Do") && text.contains("/P1 Do"));
        set(&mut ui, VisualStyle::Realistic, false);
        let (two, few) = count(&ui);
        assert!(two == 2 && few < hidden, "no edges");
    }

    #[test]
    fn scales_are_given_levels_of_detail() {
        use crate::detail_levels::Message as M;
        use paramaxis_core::{DetailLevel, DetailScales, Layer, LayerFunction, WallStructure};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let view = ui.0.front_plan().unwrap();
        ui.0.change("Layers", |t| {
            let kind = t.default_wall_type();
            let half = Layer::new(LayerFunction::Structure, 50.0);
            t.set_structure(
                kind,
                WallStructure::new(vec![], vec![half.clone(), half], vec![])?,
            )
        });
        assert_eq!(ui.0.status(), "Ready");
        let layers = |ui: &Ui| ui.0.plans[&view].layers.len();
        assert_eq!(layers(&ui), 0, "coarse at 1 : 100");
        ui.0.run(Command::Review(review::Page::Detail));
        ui.choose(">>");
        ui.choose("OK");
        let scales = |fine, medium| DetailScales { fine, medium };
        assert_eq!(ui.0.doc.detail_scales(), scales(20, 100));
        assert_eq!(layers(&ui), 0, "the plan there already keeps its level");
        let follow = |ui: &mut Ui| {
            ui.0.change("By Scale", |t| {
                let mut settings = t.view_settings(view)?.into_owned();
                settings.detail = None;
                t.set_view_settings(view, settings)
            });
        };
        follow(&mut ui);
        assert!(layers(&ui) > 0, "medium once it follows the scale again");

        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Detail(m)));
        };
        ui.0.run(Command::Review(review::Page::Detail));
        // Empties one list after another, and goes no further.
        for _ in 0..20 {
            send(&mut ui, M::Coarser(DetailLevel::Fine));
        }
        for _ in 0..20 {
            send(&mut ui, M::Coarser(DetailLevel::Medium));
        }
        send(&mut ui, M::Finer(DetailLevel::Medium));
        send(&mut ui, M::Cancel);
        assert_eq!(ui.0.doc.detail_scales(), scales(20, 100), "not kept");
        ui.0.run(Command::Review(review::Page::Detail));
        for _ in 0..20 {
            send(&mut ui, M::Coarser(DetailLevel::Fine));
        }
        send(&mut ui, M::Finer(DetailLevel::Coarse));
        send(&mut ui, M::Apply);
        assert_eq!(ui.0.doc.detail_scales(), scales(0, 200));
        ui.0.run(Command::Review(review::Page::Detail));
        send(&mut ui, M::Default);
        send(&mut ui, M::Apply);
        assert_eq!(ui.0.doc.project().detail, None);
        assert!(layers(&ui) > 0, "still as it was");
        follow(&mut ui);
        assert_eq!(layers(&ui), 0);
    }

    #[test]
    fn families_show_less_from_afar() {
        use crate::family::Message as M;
        use paramaxis_core::{DetailLevel, Placed, Sheet, Viewport};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let wardrobe = library::LIBRARY.iter().find(|e| e.name == "Wardrobe");
        let mut made = None;
        ui.0.change("Wardrobe", |t| {
            let family = t.load_family_file(wardrobe.unwrap().file)?;
            let (kind, level) = (t.types_of(family)[0], t.levels()[0]);
            let at = paramaxis_core::Point2::new(20_000.0, 0.0);
            t.place_component(kind, level, 0.0, at)?;
            let mut sheet = Sheet {
                number: "A1".into(),
                name: "South".into(),
                ..Default::default()
            };
            sheet.viewports.push(Viewport {
                view: Placed::Elevation(Facing::South),
                at: paramaxis_core::Point2::new(200.0, 150.0),
                scale: 100,
                part: None,
            });
            made = Some((family, t.create_sheet(sheet)?));
            Ok(())
        });
        let (family, sheet) = made.unwrap();
        let view = ui.0.front_plan().unwrap();
        let loops = |ui: &Ui| {
            let slabs = ui.0.plans[&view].slabs.iter();
            let found = slabs.filter(|s| s.category == Category::Casework);
            found.map(|s| s.loops.len()).sum::<usize>()
        };
        let _ =
            ui.0.update(Message::Detail(view, Some(DetailLevel::Coarse)));
        assert_eq!(loops(&ui), 1);
        let _ = ui.0.update(Message::Detail(view, Some(DetailLevel::Fine)));
        assert_eq!(loops(&ui), 3);

        // Elevations and the model have their own, and sheets follow.
        let lines = |ui: &Ui| {
            let drawing = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, sheet);
            drawing.items.len()
        };
        let before = lines(&ui);
        let south = Panel::Elevation(Source::Facing(Facing::South));
        let _ =
            ui.0.update(Message::UprightDetail(south, DetailLevel::Coarse));
        assert!(lines(&ui) < before);
        let _ =
            ui.0.update(Message::UprightDetail(Panel::View, DetailLevel::Medium));
        assert_eq!(ui.0.view.detail, DetailLevel::Medium);

        ui.0.open_family(family);
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Family(family, m));
        };
        // Without its doors from the front, and then the whole body from plans.
        let _ =
            ui.0.update(Message::UprightDetail(south, DetailLevel::Fine));
        assert_eq!(lines(&ui), before);
        send(&mut ui, M::InFront(1, false));
        assert!(lines(&ui) < before);
        send(&mut ui, M::InFront(1, true));
        send(&mut ui, M::InPlan(0, false));
        assert_eq!(loops(&ui), 2);
        send(&mut ui, M::WhenCut(0, true));
        assert_eq!(loops(&ui), 3, "it is cut");
        ui.centre_of("If cut");

        // A part always has to show somewhere.
        let levels = |ui: &Ui| ui.0.doc.solids(family).unwrap()[0].levels;
        send(&mut ui, M::Level(0, DetailLevel::Coarse, false));
        send(&mut ui, M::Level(0, DetailLevel::Medium, false));
        assert_eq!(
            levels(&ui),
            paramaxis_core::Levels::new([DetailLevel::Fine])
        );
        send(&mut ui, M::Level(0, DetailLevel::Fine, false));
        assert!(!levels(&ui).is_none());
        ui.centre_of("Shows at");
    }

    #[test]
    fn families_are_resized_by_their_planes() {
        use crate::family::Message as M;
        use crate::family_plan::{self, Draws, Mark, Spot};
        use paramaxis_core::{FamilyAxis, Point2, Value};
        let mut ui = Ui::with(sample::empty().unwrap());
        let mut made = None;
        ui.0.change("New", |t| {
            made = Some(library::create(t, "Shelf", Category::Furniture)?);
            Ok(())
        });
        let family = made.unwrap();
        ui.0.open_family(family);
        let send = |ui: &mut Ui, message| {
            let _ = ui.0.update(Message::Family(family, M::Plan(message)));
        };
        let mark = |formula: &str, at| Mark {
            formula: formula.into(),
            at,
        };
        let width = |ui: &Ui| {
            let names = ui.0.doc.family_parameters(family);
            let id = names.iter().find(|id| ui.0.doc.name(**id) == Ok("Width"));
            let kind = ui.0.doc.types_of(family)[0];
            ui.0.doc.parameter(kind, *id.unwrap()).unwrap().value
        };
        // Just above the hint under the plan there are only the planes on the sides.
        let mut foot = Rectangle::default();
        ui.act(|s| {
            let hint = "Drag a corner or a plane to move it. Scroll to zoom, and drag with the right button.";
            foot = s.find(hint).unwrap().bounds();
        });
        let mut at = Point::new(foot.x + 10.0, foot.y - 8.0);
        while width(&ui) == Some(Value::Length(600.0)) {
            at.x += 8.0;
            assert!(at.x < foot.x + 400.0, "no plane to take hold of");
            ui.drag(
                at,
                Point::new(at.x - 30.0, at.y),
                keyboard::Modifiers::empty(),
            );
        }
        let Some(Value::Length(wide)) = width(&ui) else {
            panic!("no width");
        };
        assert!(wide > 600.0, "{wide}");
        // The same, to a place that is known.
        let drag = family_plan::Message::PlaneDragged(0, mark("-400", -400.0));
        send(&mut ui, drag);
        assert_eq!(width(&ui), Some(Value::Length(800.0)), "{}", ui.0.status());

        let click = |ui: &mut Ui, x: (&str, f64), y: (&str, f64)| {
            let (x, y) = (mark(x.0, x.1), mark(y.0, y.1));
            send(ui, family_plan::Message::Clicked(Spot { x, y }));
        };
        ui.choose("Plane");
        click(&mut ui, ("100", 100.0), ("0", 0.0));
        click(&mut ui, ("120", 120.0), ("300", 300.0));
        let planes = |ui: &Ui| ui.0.doc.family_planes(family).unwrap().to_vec();
        let new = planes(&ui).pop().unwrap();
        assert_eq!((new.name.as_str(), new.axis), ("Plane 1", FamilyAxis::X));
        assert_eq!(new.at, "100");
        // One at a number takes the formula it is dropped on.
        send(
            &mut ui,
            family_plan::Message::PlaneDragged(4, mark("Width/2", 400.0)),
        );
        assert_eq!(planes(&ui)[4].at, "Width/2");

        // A corner on two planes stays, and says why.
        let formulas = |ui: &Ui| -> Vec<String> {
            let solids = ui.0.doc.solids(family).unwrap();
            solids[0].shape.formulas().into_iter().cloned().collect()
        };
        let before = formulas(&ui);
        let mut handle = family_plan::Handle {
            solid: 0,
            formulas: (0, 1),
            at: Point2::new(-400.0, -300.0),
            tied: [Some("Left".into()), Some("Front".into())],
        };
        let to = Spot {
            x: mark("0", 0.0),
            y: mark("5", 5.0),
        };
        send(
            &mut ui,
            family_plan::Message::Dragged(handle.clone(), to.clone()),
        );
        assert_eq!(formulas(&ui), before);
        assert!(
            ui.0.status().contains("Left and Front"),
            "{}",
            ui.0.status()
        );
        handle.tied[1] = None;
        send(&mut ui, family_plan::Message::Dragged(handle, to));
        assert_eq!(formulas(&ui)[..2], ["Left", "5"]);

        let _ =
            ui.0.update(Message::Family(family, M::Draw(Some(Draws::Plane))));
        ui.enter("Plane 1 name", "End");
        ui.named(key::Named::Enter);
        assert_eq!(planes(&ui)[0].name, "End", "{}", ui.0.status());
        assert_eq!(formulas(&ui)[0], "End");
    }

    #[test]
    fn details_are_drawn_from_items() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.choose("Annotate");
        ui.choose("Detail item");
        let drawn = |ui: &Ui| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(Category::DetailItems).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.named(key::Named::Space);
        ui.click(Point::new(a.x + 40.0, a.y + 40.0));
        assert_eq!(drawn(&ui).len(), 1, "{}", ui.0.status());
        ui.choose("Row of items");
        ui.click(Point::new(a.x + 10.0, b.y - 20.0));
        ui.click(Point::new(b.x - 10.0, b.y - 20.0));
        assert_eq!(drawn(&ui).len(), 2, "{}", ui.0.status());
        // On an elevation too.
        let source = Source::Facing(Facing::South);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Elevation(
                source,
            ))));
        ui.choose("Insulation");
        for (x, z) in [(0.0, 3000.0), (2000.0, 3000.0), (1000.0, 3100.0)] {
            let at = paramaxis_core::Point2::new(x, z);
            let drew = elevation::Message::Drew(at, 10.0);
            let _ = ui.0.update(Message::Elevation(source, drew));
        }
        let side = paramaxis_core::Side::Facing(Facing::South);
        assert_eq!(ui.0.doc.drawn_on(side, 100.0).len(), 1, "{}", ui.0.status());
        // Regions too, and those that hide what is under them have their own.
        let regions = |ui: &Ui| {
            let side = ui.0.doc.drawn_on(side, 100.0).into_iter();
            let ids = side.filter(|(_, c, _)| *c == Category::FilledRegions);
            ids.map(|(id, ..)| id).collect::<Vec<_>>()
        };
        let square = |ui: &mut Ui, x: f64| {
            for (x, z) in [(x, 0.0), (x + 900.0, 0.0), (x + 900.0, 900.0)] {
                let at = paramaxis_core::Point2::new(x, z);
                let drew = elevation::Message::Drew(at, 10.0);
                let _ = ui.0.update(Message::Elevation(source, drew));
            }
            ui.named(key::Named::Enter);
        };
        ui.choose("Masking region");
        square(&mut ui, 0.0);
        let mask = regions(&ui)[0];
        let kind = ui.0.doc.type_of(mask).unwrap();
        assert!(ui.0.doc.region_style(kind).unwrap().masks);
        ui.0.set_selection([mask].into());
        let edit = Message::Properties(properties::Message::EditType(kind));
        let _ = ui.0.update(edit);
        ui.centre_of("Masking");
        ui.centre_of("Fill Pattern");
        ui.0.run(Command::CreateSimilar);
        square(&mut ui, 2000.0);
        let types = regions(&ui).into_iter().map(|r| ui.0.doc.type_of(r));
        assert_eq!(types.collect::<Vec<_>>(), [Ok(kind), Ok(kind)]);
        // Another like one that is picked is of the same type.
        ui.0.run(Command::Select);
        let last = *ui.0.doc.types_in(Category::DetailItems).last().unwrap();
        let first = drawn(&ui)[0];
        ui.0.change("Type", |t| t.change_type(first, last));
        ui.0.set_selection([first].into());
        ui.0.run(Command::CreateSimilar);
        assert!(matches!(&ui.0.tool, Some(Tool::Draft(t, _)) if t.item == Some(last)));
    }

    #[test]
    fn assistants_work_on_the_open_project() {
        use paramaxis_mcp::live::Call;
        use serde_json::{Value as Json, json};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let ask = |ui: &mut Ui, tool: &str, given: Json| {
            let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": tool, "arguments": given}});
            let (call, answer) = Call::new(message.to_string());
            let _ =
                ui.0.update(Message::Assistant(assistant::Message::Asked(call)));
            answer
        };
        let read = |answer: std::sync::mpsc::Receiver<Option<String>>| -> std::result::Result<Json, String> {
            let answer: Json = serde_json::from_str(&answer.try_recv().unwrap().unwrap()).unwrap();
            let text = answer["result"]["content"][0]["text"].as_str().unwrap();
            match answer["result"]["isError"] == true {
                true => Err(text.into()),
                false => Ok(serde_json::from_str(text).unwrap()),
            }
        };
        // It can see what it has made, as the person's 3D view shows it.
        let answer = ask(&mut ui, "get_picture", json!({"width": 640}));
        let answer: Json = serde_json::from_str(&answer.try_recv().unwrap().unwrap()).unwrap();
        let content = &answer["result"]["content"];
        match answer["result"]["isError"] == true {
            // Only where the tests have no graphics processor.
            true => assert!(content[0]["text"].as_str().unwrap().contains("graphics")),
            false => {
                use base64::Engine;
                assert_eq!(content[0]["mimeType"], "image/png");
                let data = content[0]["data"].as_str().unwrap();
                let png = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .unwrap();
                let picture = image::load_from_memory(&png).unwrap();
                assert_eq!((picture.width(), picture.height()), (640, 360));
                let said: Json =
                    serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap();
                assert_eq!(said["width"], 640);
            }
        }
        let wrong = read(ask(&mut ui, "get_picture", json!({"width": 5000}))).unwrap_err();
        assert!(wrong.contains("200 to 1920"), "{wrong}");

        let first = *ui.0.model.walls().keys().next().unwrap();
        ui.0.set_selection([first].into());
        let picked = read(ask(&mut ui, "get_selection", json!({}))).unwrap();
        assert_eq!(picked["ids"], json!([first.number()]));

        // A wall it draws is there at once, in 3D and in plan, and can be undone.
        let level = ui.0.doc.levels()[0].number();
        let wall = json!({"name": "Partition", "operations": [{"op": "create_walls",
            "level": level, "points": [[9000, 0], [12000, 0]], "height": 3000}]});
        let made = read(ask(&mut ui, "edit", wall.clone())).unwrap();
        assert_eq!(made["done"], true, "{made}");
        assert_eq!(ui.0.model.walls().len(), 5);
        assert!(ui.0.status().contains("Partition"), "{}", ui.0.status());
        let view = ui.0.front_plan().unwrap();
        assert_eq!(ui.0.plans[&view].walls.len(), 5);
        let about = read(ask(&mut ui, "overview", json!({}))).unwrap();
        assert_eq!(about["unsaved_changes"], true);
        let id = &made["results"][0]["ids"][0];
        read(ask(&mut ui, "select_elements", json!({"ids": [id]}))).unwrap();
        assert_eq!(ui.selected(), 1);
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(ui.0.model.walls().len(), 4);

        // Not while a sketch depends on what is there.
        ui.0.run(Command::Slab(Category::Floors));
        let refused = read(ask(&mut ui, "edit", wall)).unwrap_err();
        assert!(refused.contains("in the middle"), "{refused}");
        assert!(read(ask(&mut ui, "overview", json!({}))).is_ok());
        ui.0.tool = None;

        // Writing files is for the person to agree to.
        let refused = read(ask(&mut ui, "save_project", json!({}))).unwrap_err();
        assert!(refused.contains("never been saved"), "{refused}");
        let name = format!("paramaxis-assistant-{}.ifc", std::process::id());
        let file = std::env::temp_dir().join(name);
        let path = json!({"path": file.to_str().unwrap()});
        let answer = ask(&mut ui, "export_ifc", path.clone());
        assert!(answer.try_recv().is_err(), "waiting to be told");
        ui.choose("Don't allow");
        assert!(read(answer).unwrap_err().contains("did not allow"));
        assert!(!file.exists());
        let answer = ask(&mut ui, "export_ifc", path);
        ui.choose("Allow");
        read(answer).unwrap();
        assert!(file.exists());
        std::fs::remove_file(&file).unwrap();
        // Sheets that it makes are written as a PDF by the app.
        let file = file.with_extension("pdf");
        let path = json!({"path": file.to_str().unwrap()});
        let answer = ask(&mut ui, "export_pdf", path.clone());
        ui.choose("Allow");
        assert!(read(answer).unwrap_err().contains("no sheets"));
        let sheet = json!({"name": "Sheet", "operations": [
            {"op": "create_sheet", "name": "Plans", "size": "A3", "as": "sheet"},
            {"op": "place_view", "sheet": "$sheet", "view": "L1"}]});
        read(ask(&mut ui, "edit", sheet)).unwrap();
        for allowed in [true, false] {
            let answer = ask(&mut ui, "export_pdf", path.clone());
            ui.choose("Allow");
            match allowed {
                true => assert_eq!(read(answer).unwrap()["pages"], 1),
                // Not over one that is there, unless told to.
                false => assert!(read(answer).unwrap_err().contains("already there")),
            }
        }
        assert!(std::fs::read(&file).unwrap().len() > 2000);
        std::fs::remove_file(&file).unwrap();
        // It cannot swap the project for another.
        let (call, answer) = Call::new(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "new_project", "arguments": {"discard_changes": true}}})
            .to_string(),
        );
        let _ =
            ui.0.update(Message::Assistant(assistant::Message::Asked(call)));
        assert!(
            answer
                .try_recv()
                .unwrap()
                .unwrap()
                .contains("there is no tool")
        );
        assert_eq!(ui.0.model.walls().len(), 4);
    }

    #[test]
    fn the_ribbon_follows_what_is_selected() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.choose("Annotate");
        let wall = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(wall);
        assert_eq!((ui.selected(), ui.0.tab), (1, Tab::Modify));
        ui.centre_of("Modify | Walls");
        // What walls have of their own is there.
        ui.choose("Layers…");
        assert!(ui.0.layers.is_some(), "{}", ui.0.status());
        ui.named(key::Named::Escape);
        // And with nothing selected it goes back to where it was.
        ui.named(key::Named::Escape);
        assert_eq!((ui.selected(), ui.0.tab), (0, Tab::Annotate));
        // A tab chosen in between is stayed on.
        ui.click(wall);
        ui.choose("Manage");
        ui.named(key::Named::Escape);
        assert_eq!((ui.selected(), ui.0.tab), (0, Tab::Manage));
    }

    #[test]
    fn every_tab_fits_in_the_window() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let last = |tab| match tab {
            Tab::Architecture | Tab::Structure => "Grid",
            Tab::Systems => "Select connected",
            Tab::Insert => "Save group…",
            Tab::Annotate => "Tag all…",
            Tab::Analyse => "Structure…",
            Tab::Site => "From bearings…",
            Tab::Collaborate => "Assistant",
            Tab::View => "Keyboard shortcuts…",
            Tab::Manage => "Disassemble",
            Tab::Modify => "Hide in view",
        };
        for tab in Tab::ALL {
            ui.0.tab = tab;
            // Even in a window that is not very wide.
            let size = Size::new(1280.0, 800.0);
            let mut s = Simulator::with_size(Settings::default(), size, ui.0.view());
            let found = s.find(last(tab)).unwrap_or_else(|e| panic!("{tab:?}: {e}"));
            let right = found.bounds().x + found.bounds().width;
            assert!(right < size.width, "{tab:?} ends at {right}");
        }
    }

    #[test]
    fn a_narrow_window_folds_panels_and_tabs_up() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let narrow = Size::new(520.0, 600.0);
        let press = |ui: &mut Ui, label: &str| {
            let view = ui.0.view();
            let mut s = Simulator::with_size(Settings::default(), narrow, view);
            let found = s.click(label).unwrap_or_else(|e| panic!("{label}: {e}"));
            let right = found.bounds().x + found.bounds().width;
            assert!(right <= narrow.width, "{label} ends at {right}");
            for message in s.into_messages().collect::<Vec<_>>() {
                let _ = ui.0.update(message);
            }
        };
        // Each panel can still be reached, in every tab.
        for tab in Tab::ALL {
            ui.0.tab = tab;
            for panel in ui.0.panels(tab) {
                let mut s = Simulator::with_size(Settings::default(), narrow, ui.0.view());
                let found = s.find(panel.title);
                let found = found.unwrap_or_else(|e| panic!("{tab:?} {}: {e}", panel.title));
                let right = found.bounds().x + found.bounds().width;
                assert!(right <= narrow.width, "{tab:?} {} {right}", panel.title);
            }
        }
        ui.0.tab = Tab::Architecture;
        press(&mut ui, "Room & Area");
        assert!(ui.0.strip.is_some());
        press(&mut ui, "Boundary line");
        assert!(ui.0.strip.is_none() && ui.0.tool.is_some());
        press(&mut ui, "More ▾");
        press(&mut ui, "Manage");
        assert!(ui.0.tab == Tab::Manage && ui.0.strip.is_none());
    }

    #[test]
    fn the_ribbon_folds_away_and_comes_back_for_one_command() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let shows = |ui: &Ui| {
            let mut s = Simulator::with_size(Settings::default(), SIZE, ui.0.view());
            s.find("Extruded roof").is_ok()
        };
        assert!(shows(&ui));
        let _ = ui.0.update(Message::Preference(Preference::Fold));
        assert!(!shows(&ui));
        ui.choose("Architecture");
        assert!(shows(&ui));
        // Pressing anything else puts it away, without doing anything more.
        ui.click(Point::new(900.0, 700.0));
        assert!(!shows(&ui));
        ui.choose("Architecture");
        ui.choose("Ceiling");
        assert!(!shows(&ui) && ui.0.tool.is_some());
        ui.named(key::Named::Escape);
        // It stays that way in another project.
        let doc = sample::empty().unwrap();
        let files = Files::new(&doc);
        ui.0.replace_document(doc, files);
        assert!(!shows(&ui));
        let _ = ui.0.update(Message::Preference(Preference::Fold));
        assert!(shows(&ui));
    }

    #[test]
    fn buttons_are_kept_at_hand_and_tabs_put_away() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let at = ui.centre_of("Ref plane");
        ui.right_click(at);
        ui.choose("Add Ref plane to the top bar");
        let quick = ("Architecture".to_string(), "Ref plane".to_string());
        assert_eq!(ui.0.preferences.quick, [quick]);
        assert!(ui.0.strip.is_none());
        ui.0.tab = Tab::View;
        assert!(ui.0.quick_buttons(&ui.0.theme()).is_some());
        let hide = |tab| Message::Preference(Preference::ShowTab(tab, false));
        let _ = ui.0.update(hide(Tab::View));
        assert_eq!(ui.0.tab, Tab::Architecture, "not left on one that is gone");
        let _ = ui.0.update(hide(Tab::Modify));
        ui.centre_of("Modify");
        let _ = ui.0.update(Message::Preference(Preference::RemoveQuick(0)));
        assert!(ui.0.preferences.quick.is_empty());

        // A single panel is put away from any of its buttons, and brought
        // back from the tabs.
        ui.0.tab = Tab::Architecture;
        let at = ui.centre_of("Ref plane");
        ui.right_click(at);
        ui.choose("Put away the Datum panel");
        let gone = ("Architecture".to_string(), "Datum".to_string());
        assert_eq!(ui.0.preferences.hidden_panels, [gone]);
        let mut seen = Simulator::with_size(Settings::default(), SIZE, ui.0.view());
        assert!(seen.find("Ref plane").is_err(), "its buttons are gone too");
        drop(seen);
        ui.centre_of("Wall");
        let _ = ui.0.update(Message::Strip(Strip::Choose));
        ui.choose("Architecture: Datum");
        assert!(ui.0.preferences.hidden_panels.is_empty());
        ui.centre_of("Ref plane");
    }

    #[test]
    fn views_show_chosen_options_and_phase_filters_of_their_own() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.active_plan().unwrap();
        let level = ui.0.doc.levels()[0];
        let mut made = None;
        ui.0.change("Options", |t| {
            let set = t.create_option_set("Division")?;
            let second = t.create_option(set)?;
            let line = paramaxis_core::Line2::new(
                paramaxis_core::Point2::new(1000.0, -1000.0),
                paramaxis_core::Point2::new(1000.0, 1000.0),
            );
            let wall = paramaxis_core::WallPlacement::new(
                t.default_wall_type(),
                level,
                line,
                paramaxis_core::WallExtent::Up(2000.0),
            );
            let wall = t.create_wall(&wall)?;
            t.assign_option(&[wall].into(), Some(second))?;
            made = Some((set, second));
            Ok(())
        });
        let (set, second) = made.unwrap();
        let walls = |ui: &Ui| ui.0.plans[&plan].walls.len();
        assert_eq!(walls(&ui), 4, "{}", ui.0.status());
        ui.type_keys("vg");
        ui.centre_of("Design options");
        ui.centre_of("Division");
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Visibility(m)));
        send(&mut ui, visibility::Message::ShowOption(set, Some(second)));
        assert_eq!(ui.0.doc.view_settings(plan).unwrap().options[&set], second);
        assert_eq!(walls(&ui), 5, "{}", ui.0.status());
        send(&mut ui, visibility::Message::ShowOption(set, None));
        assert_eq!(walls(&ui), 4);
        send(&mut ui, visibility::Message::Close);

        // Phase filters of the project's own, and how phases are drawn.
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Manage(m)));
        ui.0.run(Command::Manage(manage::Page::Phases));
        ui.choose("Phase filters");
        ui.centre_of("Show Previous + New");
        ui.choose("New filter");
        let own =
            ui.0.doc
                .phase_filters()
                .into_iter()
                .find_map(|(f, _)| match f {
                    paramaxis_core::PhaseFilter::Own(id) => Some(id),
                    _ => None,
                });
        let own = own.expect("a new filter");
        use paramaxis_core::{PhaseStatus, Shown};
        send(
            &mut ui,
            manage::Message::FilterShows(own, PhaseStatus::New, Shown::Hidden),
        );
        let shows = ui.0.doc.own_phase_filter(own).unwrap().shows;
        assert_eq!(shows[0], Shown::Hidden);
        ui.choose("Graphic overrides");
        ui.centre_of("Demolished");
        let blue = Graphics {
            color: Some(paramaxis_core::Color { r: 0, g: 0, b: 200 }),
            ..Graphics::default()
        };
        send(
            &mut ui,
            manage::Message::StatusLooks(PhaseStatus::Demolished, Some(blue)),
        );
        assert_eq!(ui.0.doc.status_graphics(PhaseStatus::Demolished), blue);
        send(
            &mut ui,
            manage::Message::StatusLooks(PhaseStatus::Demolished, None),
        );
        assert!(ui.0.doc.project().phase_graphics.is_empty());
        ui.choose("Phase filters");
        send(&mut ui, manage::Message::Delete(own));
        assert_eq!(ui.0.doc.phase_filters().len(), 7);
        ui.choose("Done");
    }

    #[test]
    fn the_first_hour_can_be_followed() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let of = |ui: &Ui, category| -> usize {
            let types = ui.0.doc.types_in(category).into_iter();
            types.map(|t| ui.0.doc.instances_of(t).len()).sum()
        };
        // From Help, which shows the guide.
        ui.named(key::Named::F1);
        ui.act(|s| drop(s.click("First-hour guide").unwrap()));
        ui.act(|s| drop(s.find("1. Look round the starter house").unwrap()));
        ui.act(|s| drop(s.click("Open the starter house").unwrap()));
        assert!(ui.0.help.is_none());
        assert_eq!(ui.0.title(), "Starter house - Paramaxis");
        assert_eq!(
            (of(&ui, Category::Doors), of(&ui, Category::Windows)),
            (2, 6)
        );
        let walls = of(&ui, Category::Walls);
        let schedules = ui.0.doc.schedules().len();

        // 2. Some walls.
        ui.type_keys("wa");
        let corners = [
            PLAN,
            Point::new(PLAN.x + 150.0, PLAN.y),
            Point::new(PLAN.x + 150.0, PLAN.y + 120.0),
        ];
        for corner in corners {
            ui.click(corner);
        }
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        assert_eq!(of(&ui, Category::Walls), walls + 2, "{}", ui.0.status());

        // 3. A door and a window, and what the window is.
        ui.type_keys("dr");
        ui.click(Point::new(PLAN.x + 75.0, PLAN.y));
        ui.type_keys("wn");
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 60.0));
        ui.type_keys("md");
        assert_eq!(
            (of(&ui, Category::Doors), of(&ui, Category::Windows)),
            (3, 7)
        );
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 60.0));
        let picked = ui.0.view.selected.first().copied();
        assert_eq!(
            picked.and_then(|id| ui.0.doc.category(id).ok()),
            Some(Category::Windows)
        );
        ui.act(|s| drop(s.find("Sill Height").unwrap()));

        // 5. A tag on the door.
        ui.named(key::Named::Escape);
        let tags = of(&ui, Category::Tags);
        ui.type_keys("tg");
        ui.click(Point::new(PLAN.x + 75.0, PLAN.y));
        ui.named(key::Named::Escape);
        assert_eq!(of(&ui, Category::Tags), tags + 1, "{}", ui.0.status());
        assert_eq!(ui.0.doc.schedules().len(), schedules);

        // 6. A sheet.
        let sheets = ui.0.doc.sheets().len();
        ui.0.run(Command::Select);
        ui.choose("–");
        ui.choose("▸ Sheets");
        ui.choose("New sheet");
        assert_eq!(ui.0.doc.sheets().len(), sheets + 1);
    }

    #[test]
    fn a_new_version_says_what_is_new() {
        let mut ui = Ui::with(sample::empty().unwrap());
        // The first time of all, there is nothing to compare.
        assert_eq!(ui.0.updated("0.1.0"), None);
        assert_eq!(ui.0.updated("0.1.0"), None);
        let said = ui.0.updated("0.2.0").unwrap();
        assert!(said.contains("version 0.2.0, after 0.1.0"), "{said}");
        assert_eq!(ui.0.preferences.version.as_deref(), Some("0.2.0"));

        ui.named(key::Named::F1);
        ui.act(|s| drop(s.click("About Paramaxis").unwrap()));
        let heading = format!(
            "Paramaxis {}, saving projects as file format {}",
            help::VERSION,
            paramaxis_core::FORMAT_VERSION
        );
        ui.act(|s| drop(s.find(heading.as_str()).unwrap()));
        ui.act(|s| drop(s.click("Back to help").unwrap()));
        ui.act(|s| drop(s.find("Licences and notices").unwrap()));
    }

    #[test]
    fn help_is_about_what_is_being_done() {
        let (mut ui, _) = room();
        ui.named(key::Named::F1);
        let topic = |ui: &Ui| ui.0.help.as_ref().unwrap().topic;
        assert_eq!(topic(&ui), "The window");
        // Keys do nothing behind it.
        ui.type_keys("wa");
        assert!(ui.0.tool.is_none());
        ui.enter("Search help", "bearings");
        assert!(ui.0.help.is_some());
        ui.named(key::Named::Escape);
        assert!(ui.0.help.is_none());

        ui.type_keys("wa");
        ui.named(key::Named::F1);
        assert_eq!(topic(&ui), "Draw walls");
        ui.named(key::Named::F1);
        assert!(ui.0.help.is_none() && ui.0.tool.is_some());
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);

        // From a dialog, which is still there afterwards.
        ui.0.run(Command::Manage(manage::Page::Phases));
        let ask = ui.centre_of("?");
        ui.click(ask);
        assert_eq!(topic(&ui), "Phases");
        ui.named(key::Named::Escape);
        assert!(ui.0.help.is_none() && ui.0.manage.is_some());
        ui.named(key::Named::Escape);
        assert!(ui.0.manage.is_none());
    }

    #[test]
    fn schedules_and_ifc_files_are_of_a_phase() {
        use paramaxis_core::{Category, PhaseFilter};
        let (mut ui, _) = room();
        ui.0.run(Command::Select);
        let walls: Vec<_> = ui.0.model.walls().keys().copied().collect();
        let [existing, new] = ui.0.doc.phases()[..] else {
            panic!()
        };
        let mut made = None;
        ui.0.change("Phases", |t| {
            t.set_phases(walls[0], existing, Some(new))?;
            made = Some(t.create_schedule(paramaxis_core::Schedule {
                name: "Phased".into(),
                ..paramaxis_core::Schedule::standard(Category::Walls)
            })?);
            Ok(())
        });
        let id = made.unwrap();
        ui.0.open_view(Panel::Schedule(id));
        let listed = |ui: &Ui| -> Vec<ElementId> {
            let rows = ui.0.schedules[&id].rows.iter();
            let all = rows.flat_map(|r| match r {
                paramaxis_core::ScheduleRow::Elements(ids) => ids.clone(),
                _ => vec![],
            });
            all.collect()
        };
        assert_eq!(listed(&ui), walls[1..]);
        let _ = ui.0.update(Message::Schedule(id, schedule::Message::Edit));
        let set = |ui: &mut Ui, change| {
            let message = crate::schedule_options::Message::Change(change);
            let _ = ui.0.update(Message::ScheduleOptions(message));
        };
        use crate::schedule_options::Change;
        set(&mut ui, Change::PhaseFilter(PhaseFilter::ShowAll));
        assert_eq!(listed(&ui).len(), walls.len(), "{}", ui.0.status());
        set(&mut ui, Change::Phase(existing));
        assert_eq!(listed(&ui), walls[..1]);
        let csv = schedule::delimited(&ui.0.doc, &ui.0.model, id).unwrap();
        assert_eq!(csv.lines().count(), 2, "{csv}");
        // It follows changes to the building as it was then.
        ui.0.change("Phases", |t| t.set_phases(walls[1], existing, None));
        assert_eq!(listed(&ui), walls[..2]);

        let _ = ui.0.update(Message::Exchange(exchange::Message::ExportIfc));
        assert_eq!(ui.0.review.page, Some(review::Page::Ifc));
        let count = |ui: &Ui| ui.0.ifc_text("House").matches("IFCWALL(").count();
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Review(review::Message::Ifc(m))));
        assert_eq!(count(&ui), walls.len() - 1);
        ui.act(|s| drop(s.click("Also what is taken down during it").unwrap()));
        assert_eq!(count(&ui), walls.len());
        send(&mut ui, crate::ifc_export::Message::Demolition(false));
        send(&mut ui, crate::ifc_export::Message::Phase(existing));
        assert_eq!(count(&ui), 2);
        ui.act(|s| drop(s.click("Cancel").unwrap()));
        assert_eq!(ui.0.review.page, None);
    }

    #[test]
    fn sun_studies_are_set_played_and_saved() {
        use crate::sun::{Message as S, Mode};
        use crate::sun_study::Message as M;
        use std::time::{Duration, Instant};
        let (mut ui, _) = room();
        let plan = ui.0.active_plan().unwrap();
        ui.0.last_view = Some(Panel::Plan(plan));
        ui.0.run(Command::Shadows);
        let _ = ui.0.update(Message::InView(Panel::View, Command::Shadows));
        assert!(ui.0.study_bar(Panel::View).is_none());
        let sun = |ui: &mut Ui, m| drop(ui.0.update(Message::Review(review::Message::Sun(m))));

        // One day, from nine to five.
        ui.0.run(Command::Review(review::Page::Sun));
        sun(&mut ui, S::Mode(Mode::Day));
        sun(&mut ui, S::Step(paramaxis_core::StudyStep::Minutes(60)));
        ui.enter("Sun From", "25:00");
        assert!(ui.0.review.sun.is_wrong());
        ui.enter("Sun From", "9:00");
        sun(&mut ui, S::SavePreset);
        assert!(ui.0.review.sun.is_wrong(), "it has no name yet");
        ui.enter("Sun Preset", "Working day");
        assert!(!ui.0.review.sun.is_wrong());
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert_eq!(ui.0.review.page, None);
        let set = ui.0.doc.sun();
        assert_eq!(ui.0.doc.study_of(&set).len(), 9);
        assert!(ui.0.study_bar(Panel::View).is_some());
        assert!(ui.0.study_bar(Panel::Plan(plan)).is_none());

        // Played, every view follows, and what is set stays.
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Study(m)));
        let light = |ui: &Ui| ui.0.view.sun.unwrap().direction;
        let before = light(&ui);
        let now = Instant::now();
        send(&mut ui, M::Play);
        send(&mut ui, M::Tick(now));
        assert_eq!(ui.0.studying.frame, Some(0));
        assert!(light(&ui).x > 0.3, "it is in the east at nine");
        send(&mut ui, M::Tick(now + Duration::from_millis(450)));
        assert_eq!(ui.0.studying.frame, Some(4));
        send(&mut ui, M::Tick(now + Duration::from_secs(60)));
        assert_eq!(ui.0.studying.frame, Some(8));
        assert!(!ui.0.studying.is_playing() && light(&ui).x < -0.3);
        assert!(ui.0.plans[&plan].cast.is_some());
        assert_eq!(ui.0.doc.sun(), set);
        // Changing the building does not lose the place.
        let _ = ui.select_first_wall();
        ui.0.run(Command::Delete);
        assert!(ui.0.studying.frame == Some(8) && light(&ui).x < -0.3);

        let (mut shot, places) = ui.0.film_of_study();
        assert_eq!(places.len(), 9);
        let all: Vec<_> = places.iter().map(|p| p.1.unwrap().direction.x).collect();
        assert!(all.windows(2).all(|w| w[0] > w[1]), "{all:?}");
        shot.size = (48, 27);
        let mut taken = vec![];
        let drew = shot.film(places, |pixels| {
            taken.push(pixels);
            true
        });
        assert!(!drew || taken.len() == 9 && taken[0] != taken[8]);

        send(&mut ui, M::Leave);
        assert_eq!(light(&ui), before);
        send(&mut ui, M::To(3));
        send(&mut ui, M::Keep);
        assert_eq!(ui.0.doc.sun().minutes, 12 * 60, "{}", ui.0.status());
        assert!(ui.0.doc.sun().study.is_some() && ui.0.studying.frame.is_none());

        // Saved settings come back, and several days go one picture to each.
        ui.0.run(Command::Review(review::Page::Sun));
        sun(&mut ui, S::Mode(Mode::Days));
        sun(&mut ui, S::Step(paramaxis_core::StudyStep::Months));
        sun(&mut ui, S::UntilMonth(12));
        ui.act(|s| {
            drop(
                s.find("7 pictures. Play them under a 3D view with shadows.")
                    .unwrap(),
            )
        });
        sun(&mut ui, S::Apply);
        assert_eq!(ui.0.doc.study_of(&ui.0.doc.sun()).len(), 7);
        sun(&mut ui, S::Preset(0));
        sun(&mut ui, S::Ok);
        assert_eq!(ui.0.doc.sun(), set);
        ui.0.run(Command::Review(review::Page::Sun));
        sun(&mut ui, S::DeletePreset);
        assert!(ui.0.doc.sun_presets().is_empty());
        sun(&mut ui, S::Mode(Mode::Still));
        sun(&mut ui, S::Ok);
        assert!(ui.0.study_bar(Panel::View).is_none());
    }

    #[test]
    fn the_sun_is_set_and_casts_shadows_in_the_views_that_want_them() {
        let (mut ui, _) = room();
        assert!(ui.0.view.sun.is_none());
        let view = |command| Message::InView(Panel::View, command);
        let _ = ui.0.update(view(Command::Shadows));
        let light = ui.0.view.sun.unwrap();
        assert!(light.direction.z > 0.0 && light.ground.is_some());
        let south = Source::Facing(paramaxis_core::Facing::South);
        assert!(!ui.0.doc.upright(south.side()).shadows);
        let _ = ui.0.update(view(Command::SunPath));
        let drawn = ui.0.view.sky.len();
        assert!(drawn > 100);

        ui.0.run(Command::Review(review::Page::Sun));
        ui.enter("Sun Day", "32");
        assert!(ui.0.review.sun.is_wrong());
        ui.enter("Sun Day", "20");
        ui.enter("Sun Time", "23:30");
        ui.enter("Sun Latitude", "-30");
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert_eq!(ui.0.review.page, None);
        assert_eq!((ui.0.doc.sun().day, ui.0.doc.sun().minutes), (20, 1410));
        assert_eq!(ui.0.doc.energy().latitude, -30.0);
        assert!(!ui.0.doc.energy().created);
        assert!(ui.0.view.sun.unwrap().direction.z < 0.0);
        assert!(ui.0.view.sky.len() < drawn, "the sun is down");
        let _ = ui.0.update(view(Command::Shadows));
        assert!(ui.0.view.sun.is_none());
        let _ = ui.0.update(view(Command::Shadows));
        assert!(ui.0.status().contains("down"), "{}", ui.0.status());

        // Plans have them while the sun is up, until they are turned off.
        let plan = ui.0.active_plan().unwrap();
        ui.0.last_view = Some(Panel::Plan(plan));
        ui.0.run(Command::Shadows);
        assert!(ui.0.status().contains("down"), "{}", ui.0.status());
        assert!(ui.0.plans[&plan].cast.is_none());
        ui.0.run(Command::Review(review::Page::Sun));
        ui.enter("Sun Time", "12:00");
        // Summer time is on until it is turned off, and its dates can change.
        ui.enter("Sun Summer Off", "29");
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert!(ui.0.plans[&plan].cast.is_some(), "{}", ui.0.status());
        assert_eq!(ui.0.doc.sun().summer, Some([[3, 30], [10, 29]]));
        ui.0.run(Command::Review(review::Page::Sun));
        ui.act(|s| drop(s.click("an hour more in summer time").unwrap()));
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert_eq!(ui.0.doc.sun().summer, None);
        let picture = |ui: &Ui| {
            let viewport = paramaxis_core::Viewport {
                view: paramaxis_core::Placed::Plan(plan),
                at: paramaxis_core::Point2::new(0.0, 0.0),
                scale: 100,
                part: None,
            };
            let sheet = paramaxis_core::Sheet::default();
            let (doc, model) = (&ui.0.doc, &ui.0.model);
            let drawing = crate::drawing::of(doc, model, &ui.0.scene, &sheet, &viewport);
            let is_over = |i: &crate::drawing::Item| {
                matches!(i, crate::drawing::Item::Picture { over: true, .. })
            };
            (drawing.items.last().is_some_and(is_over), drawing.bounds())
        };
        // There is no picture where there is nothing to draw it with.
        let (_, size) = picture(&ui);
        ui.0.last_view = Some(Panel::Plan(plan));
        ui.0.run(Command::Shadows);
        assert!(ui.0.plans[&plan].cast.is_none());
        let (plain, same) = picture(&ui);
        assert!(!plain && size == same, "it is as large with and without");
        // Ceilings are looked up at.
        let ceiling = ui.0.doc.views().into_iter().find(|(_, k)| k.is_ceiling());
        ui.0.last_view = ceiling.map(|(id, _)| Panel::Plan(id));
        ui.0.run(Command::Toggle(ui.0.last_view.unwrap()));
        ui.0.run(Command::Shadows);
        assert!(ui.0.status().contains("look up"), "{}", ui.0.status());
    }

    #[test]
    fn a_locked_view_moves_but_does_not_turn() {
        use crate::sun::Lock;
        use glam::Vec2;
        let (mut ui, _) = room();
        let turned = |ui: &Ui| ui.0.view.camera.parts().2;
        let orbit = |by: f32| Message::View(viewport::Message::Orbit(Vec2::new(by, 10.0)));
        let _ = ui.0.update(orbit(90.0));
        let kept = turned(&ui);
        let lock = |lock| Message::InView(Panel::View, Command::Lock(lock));
        let _ = ui.0.update(lock(Lock::Save));
        let saved = ui.0.view.camera;
        let _ = ui.0.update(orbit(50.0));
        assert_eq!(turned(&ui), kept);
        assert!(ui.0.status().contains("locked"), "{}", ui.0.status());
        let pan = viewport::Message::Pan(Vec2::new(40.0, 0.0), Vec2::new(400.0, 300.0));
        let _ = ui.0.update(Message::View(pan));
        assert_ne!(ui.0.view.camera, saved);
        let _ = ui.0.update(Message::FitModel);
        assert_eq!(turned(&ui), kept);

        // It opens as it was locked.
        let doc = Document::from_file(&ui.0.doc.to_file()).unwrap();
        let opened = App::with_document(doc, false);
        assert!(opened.view.locked);
        let (there, back) = (saved.parts(), opened.view.camera.parts());
        assert!((there.1 - back.1).abs() < 1e-3, "{there:?} {back:?}");
        let place = |app: &App, at| app.view.scene.place(at);
        let (a, b) = (place(&ui.0, there.0), place(&opened, back.0));
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.0));

        let _ = ui.0.update(lock(Lock::Off));
        let _ = ui.0.update(orbit(50.0));
        assert_ne!(turned(&ui), kept);
        let _ = ui.0.update(lock(Lock::Restore));
        assert_eq!(turned(&ui), kept);
        assert!(ui.0.view.locked);
    }

    #[test]
    fn named_3d_views_keep_their_own_look() {
        use crate::sun::Lock;
        use glam::Vec2;
        let (mut ui, _) = room();
        let turned = |ui: &Ui| ui.0.view.camera.parts().2;
        let orbit = |by: f32| Message::View(viewport::Message::Orbit(Vec2::new(by, 10.0)));
        let open = |panel| Message::Browser(browser::Message::Open(panel));
        let same = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-4;
        let usual = turned(&ui);
        ui.0.browser.folded.extend(["Floor Plans", "Elevations"]);
        ui.choose("New 3D view");
        let id = ui.0.doc.named_views()[0];
        ui.enter("rename", "Garden");
        ui.named(key::Named::Enter);
        assert_eq!(ui.0.doc.name(id), Ok("Garden"), "{}", ui.0.status());
        ui.centre_of("3D View: Garden");

        // It turns, hides and is styled without the usual one changing.
        let _ = ui.0.update(orbit(120.0));
        let garden = turned(&ui);
        let _ =
            ui.0.update(Message::InView(Panel::Saved(id), Command::Lock(Lock::Keep)));
        assert!(!ui.0.view.locked);
        ui.0.set_style(Panel::Saved(id), paramaxis_core::VisualStyle::Wireframe);
        let wall = *ui.0.model.walls().keys().next().unwrap();
        ui.0.select(Some(wall));
        ui.0.last_view = Some(Panel::Saved(id));
        ui.0.hide_for_now(viewing::Temporary::Hide);
        assert!(ui.0.is_temporary(Panel::Saved(id)));
        let _ = ui.0.update(open(Panel::View));
        assert!(same(turned(&ui), usual));
        assert!(!ui.0.is_temporary(Panel::View));
        assert_eq!(ui.0.view.style, paramaxis_core::VisualStyle::Shaded);
        let _ = ui.0.update(open(Panel::Saved(id)));
        assert!(same(turned(&ui), garden));
        assert!(ui.0.is_temporary(Panel::Saved(id)));
        assert_eq!(ui.0.view.style, paramaxis_core::VisualStyle::Wireframe);

        // Another session finds it from where it was saved.
        let doc = Document::from_file(&ui.0.doc.to_file()).unwrap();
        let mut later = App::with_document(doc, false);
        let _ = later.update(open(Panel::Saved(id)));
        assert!(same(later.view.camera.parts().2, garden));

        // On a sheet it looks the same way, and the usual view does not.
        let choices = sheet::choices(&ui.0.doc, &paramaxis_core::Sheet::default());
        assert!(choices.iter().any(|c| c.to_string() == "Garden"));
        let drawn = |view| {
            let viewport = paramaxis_core::Viewport {
                view,
                at: paramaxis_core::Point2::new(0.0, 0.0),
                scale: 100,
                part: None,
            };
            let sheet = paramaxis_core::Sheet::default();
            let drawing =
                crate::drawing::of(&ui.0.doc, &ui.0.model, &ui.0.scene, &sheet, &viewport);
            format!("{drawing:?}")
        };
        let [garden, usual] = [
            paramaxis_core::Placed::Saved(id),
            paramaxis_core::Placed::Model,
        ];
        assert_ne!(drawn(garden), drawn(usual));

        // When one goes, the one behind it is there instead.
        let _ = ui.0.update(Message::Duplicate3d(id));
        assert_eq!(ui.0.doc.named_views().len(), 2);
        let copy = ui.0.saved_view.unwrap();
        let _ = ui.0.update(Message::DeleteNode(copy));
        assert_eq!(ui.0.saved_view, Some(id));
        assert_eq!(ui.0.view.style, paramaxis_core::VisualStyle::Wireframe);
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(ui.0.doc.named_views().len(), 2);
    }

    #[test]
    fn several_3d_views_are_seen_at_once() {
        use glam::Vec2;
        let (mut ui, _) = room();
        let _ = ui.0.update(Message::Browser(browser::Message::New3d));
        let id = ui.0.doc.named_views()[0];
        ui.named(key::Named::Enter);
        assert!(!ui.0.dock.is_visible(Panel::View));
        ui.0.run(Command::Beside);
        assert!(ui.0.dock.is_visible(Panel::View) && ui.0.dock.is_visible(Panel::Saved(id)));
        ui.0.run(Command::Beside);
        assert!(ui.0.status().contains("no others"), "{}", ui.0.status());
        ui.centre_of("3D View: View 1");
        ui.centre_of("3D View");
        let camera = |ui: &Ui, id| ui.0.open_3d(id).unwrap().0.camera;
        let key = |ui: &Ui, id| ui.0.open_3d(id).unwrap().0.key;
        assert_ne!(key(&ui, None), key(&ui, Some(id)));

        // Turning one leaves the other, and whichever is turned is worked in.
        let orbit = |ui: &mut Ui, id| {
            let orbit = Message::View(viewport::Message::Orbit(Vec2::new(90.0, 10.0)));
            let _ = ui.0.update(Message::In3d(id, Box::new(orbit)));
        };
        let (usual, named) = (camera(&ui, None), camera(&ui, Some(id)));
        orbit(&mut ui, None);
        assert_eq!(ui.0.saved_view, None);
        assert_ne!(camera(&ui, None), usual);
        assert_eq!(camera(&ui, Some(id)), named);
        let usual = camera(&ui, None);
        orbit(&mut ui, Some(id));
        assert_eq!(camera(&ui, None), usual);
        assert_ne!(camera(&ui, Some(id)), named);

        // Both show what is selected and what has changed, each in its way.
        let wall = *ui.0.model.walls().keys().next().unwrap();
        ui.0.run(Command::Select);
        ui.0.set_selection([wall].into());
        ui.0.share_selection();
        assert!(ui.0.open_3d(None).unwrap().0.selected.contains(&wall));
        ui.0.set_style(Panel::View, VisualStyle::Wireframe);
        let count = |ui: &Ui, id| ui.0.open_3d(id).unwrap().0.scene.len();
        let before = count(&ui, None);
        assert_eq!(before, count(&ui, Some(id)));
        ui.0.run(Command::Delete);
        assert!(count(&ui, None) < before, "{}", ui.0.status());
        assert_eq!(count(&ui, None), count(&ui, Some(id)));
        assert_eq!(ui.0.open_3d(None).unwrap().0.style, VisualStyle::Wireframe);
        assert_eq!(ui.0.view.style, VisualStyle::Shaded);

        // All apart, all together, and then only one.
        let [usual, named] = [Panel::View, Panel::Saved(id)];
        ui.type_keys("wt");
        let plan = Panel::Plan(ui.0.active_plan().unwrap());
        assert!(
            [usual, named, plan]
                .iter()
                .all(|p| ui.0.dock.is_visible(*p))
        );
        ui.0.last_view = Some(named);
        ui.0.run(Command::TabViews);
        assert!(ui.0.dock.is_visible(named));
        assert!(
            [usual, plan]
                .iter()
                .all(|p| !ui.0.dock.is_visible(*p) && ui.0.dock.is_open(*p))
        );
        ui.type_keys("wt");
        assert!(
            [usual, named, plan]
                .iter()
                .all(|p| ui.0.dock.is_visible(*p))
        );
        assert!(ui.0.dock.is_visible(Panel::Properties));
        ui.0.last_view = Some(named);
        ui.0.run(Command::TabViews);
        ui.0.run(Command::CloseBehind);
        assert!(ui.0.status().contains("Closed"), "{}", ui.0.status());
        assert!(!ui.0.dock.is_open(usual) && !ui.0.dock.is_open(plan));
        ui.0.run(Command::Toggle(plan));
        ui.0.dock.open(usual);
        ui.0.sync_views();

        // Behind another tab it waits, and catches up once it is seen again.
        ui.0.dock.close(Panel::Saved(id));
        ui.0.sync_views();
        assert_eq!(ui.0.saved_view, None);
        ui.0.show_3d(Some(id));
        ui.0.sync_views();
        assert!(!ui.0.dock.is_visible(Panel::View));
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(count(&ui, Some(id)), before);
        assert!(count(&ui, None) < before);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::View)));
        assert_eq!(ui.0.saved_view, None);
        assert_eq!(count(&ui, None), before);
        let _ = ui.0.update(Message::DeleteNode(id));
        assert!(!ui.0.dock.is_open(Panel::Saved(id)));
        assert!(ui.0.open_3d(Some(id)).is_none());
    }

    #[test]
    fn cameras_and_walkthroughs_are_drawn_played_and_changed() {
        use glam::Vec2;
        use std::time::{Duration, Instant};
        use walk::Message as W;
        let (mut ui, corners) = room();
        let between =
            |a: Point, b: Point, t: f32| Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        let [low, high] = corners;
        let place = |x: f32, y: f32| Point::new(between(low, high, x).x, between(low, high, y).y);
        ui.0.run(Command::Eye(EyeKind::Camera));
        ui.click(place(0.3, 0.3));
        ui.click(place(0.7, 0.6));
        assert_eq!(ui.0.doc.named_views().len(), 1, "{}", ui.0.status());
        let camera = ui.0.saved_view.unwrap();
        assert_eq!(ui.0.doc.name(camera), Ok("Camera 1"));
        assert!(ui.0.tool.is_none() && ui.0.walk_bar(ui.0.panel_3d()).is_none());
        let eye = |ui: &Ui| paramaxis_core::Stop::of(&ui.0.orientation()).eye;
        assert!((eye(&ui)[2] - paramaxis_core::EYE_HEIGHT).abs() < 1.0);

        ui.0.run(Command::Eye(EyeKind::Walk));
        for at in [place(0.2, 0.2), place(0.8, 0.2), place(0.8, 0.8)] {
            ui.click(at);
        }
        ui.named(key::Named::Enter);
        let id = ui.0.saved_view.unwrap();
        assert_eq!(ui.0.doc.name(id), Ok("Walkthrough 1"), "{}", ui.0.status());
        let first = ui.0.open_walk().unwrap().1;
        assert_eq!(first.stops.len(), 3);
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2.0);
        assert!(near(eye(&ui), first.stops[0].eye));
        assert!(ui.0.trail().is_some());

        // Its key frames are dragged in the plan beside it.
        let stops = |ui: &Ui| ui.0.open_walk().unwrap().1.stops;
        let none = keyboard::Modifiers::empty();
        ui.drag(place(0.8, 0.2), place(0.6, 0.4), none);
        let moved = stops(&ui);
        assert_eq!(moved.len(), 3, "{}", ui.0.status());
        assert!((moved[1].eye[0] - first.stops[1].eye[0]).abs() > 100.0);
        assert!((moved[1].eye[1] - first.stops[1].eye[1]).abs() > 100.0);
        assert_ne!(moved[0].yaw, first.stops[0].yaw, "it looks where it goes");
        assert!(near(eye(&ui), moved[1].eye));
        // The dot ahead of the camera turns it, here to the top of the screen.
        let (from, (dx, dy)) = (place(0.6, 0.4), moved[1].ahead());
        let ahead = Point::new(from.x + dx as f32 * 34.0, from.y - dy as f32 * 34.0);
        ui.drag(ahead, Point::new(from.x, from.y - 60.0), none);
        let turned = stops(&ui);
        assert!(turned[1].ahead().1 > 0.98, "{:?}", turned[1].ahead());
        assert_eq!(turned[1].eye, moved[1].eye);
        // A click only goes there.
        ui.click(place(0.2, 0.2));
        assert!(near(eye(&ui), moved[0].eye));
        assert_eq!(stops(&ui), turned);
        ui.0.travel(history::Message::Undo(1));
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(ui.0.open_walk().unwrap().1, first);
        // A double click on the way puts another there.
        let middle = first.at(first.stops_at()[1] / 2.0).eye;
        let on = {
            let plan = &ui.0.plans[&ui.0.front_plan().unwrap()];
            let size = plan.seen.get();
            let to = |at: [f64; 3]| {
                let at = paramaxis_core::Point2::new(at[0], at[1]);
                plan.transform(size).to_screen(at, size)
            };
            place(0.2, 0.2) + (to(middle) - to(first.stops[0].eye))
        };
        ui.act(|s| {
            s.point_at(on);
            s.simulate(simulator::click());
            s.simulate(simulator::click());
        });
        assert_eq!(stops(&ui).len(), 4, "{}", ui.0.status());
        ui.0.travel(history::Message::Undo(1));
        ui.0.start_walk();

        // It plays by the clock, whatever the screen can keep up with.
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Walk(m)));
        let now = Instant::now();
        send(&mut ui, W::Play);
        assert!(ui.0.walking.is_playing());
        send(&mut ui, W::Tick(now));
        send(&mut ui, W::Tick(now + Duration::from_millis(500)));
        assert!((ui.0.walking.frame - 12.0).abs() < 1e-6);
        assert!(near(eye(&ui), first.at(12.0).eye));
        send(&mut ui, W::Tick(now + Duration::from_secs(600)));
        assert!(!ui.0.walking.is_playing());
        assert!(near(eye(&ui), first.stops[2].eye));
        send(&mut ui, W::Stop(false));
        assert!(near(eye(&ui), first.stops[1].eye));

        // Looking round does not move the eye, and is kept as a key frame.
        let orbit = viewport::Message::Orbit(Vec2::new(60.0, 10.0));
        let _ = ui.0.update(Message::View(orbit.clone()));
        assert!(near(eye(&ui), first.stops[1].eye));
        send(&mut ui, W::Keep);
        let turned = ui.0.open_walk().unwrap().1;
        assert_eq!(turned.stops.len(), 3);
        assert_ne!(turned.stops[1].yaw, first.stops[1].yaw);
        send(&mut ui, W::To(turned.stops_at()[1] / 2.0));
        let _ = ui.0.update(Message::View(orbit));
        send(&mut ui, W::Keep);
        assert_eq!(ui.0.open_walk().unwrap().1.stops.len(), 4);
        assert!(ui.0.status().contains("key frame 2"), "{}", ui.0.status());
        send(&mut ui, W::Remove);
        assert_eq!(ui.0.open_walk().unwrap().1.stops.len(), 3);

        send(&mut ui, W::Typed(walk::Field::Frames, "lots".into()));
        send(&mut ui, W::Set);
        assert!(ui.0.status().contains("whole number"), "{}", ui.0.status());
        send(&mut ui, W::Typed(walk::Field::Frames, "4".into()));
        send(&mut ui, W::Set);
        let short = ui.0.open_walk().unwrap().1;
        assert_eq!(short.frames, 4, "{}", ui.0.status());

        // Each picture is a file in a folder of its own.
        let (mut shot, places) = ui.0.film_of(&short);
        assert_eq!(places.len(), 4);
        shot.size = (64, 36);
        let within = std::env::temp_dir().join(format!("paramaxis-walk-{}", std::process::id()));
        std::fs::create_dir_all(&within).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let mut told = vec![];
        let to = (&*within, "Way: in?");
        let saved = walk::save_all(shot, places, to, &stop, |n| told.push(n));
        match saved {
            Err(problem) => assert!(problem.contains("graphics"), "{problem}"),
            Ok(folder) => {
                assert_eq!(told, [1, 2, 3, 4]);
                assert!(folder.ends_with("Way in"), "{folder:?}");
                let first = std::fs::read(folder.join("00001.png")).unwrap();
                assert_eq!(&first[1..4], b"PNG");
                assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 4);
            }
        }
        std::fs::remove_dir_all(&within).unwrap();

        // Another view made from here stays where it is.
        ui.0.add_3d(None);
        assert!(ui.0.open_walk().is_none() && ui.0.trail().is_none());
    }

    #[test]
    fn things_are_dragged_in_the_3d_view() {
        use iced::widget::shader::Program;
        use paramaxis_core::Point2;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let bounds = iced::Rectangle::new(Point::new(50.0, 80.0), Size::new(600.0, 400.0));
        let aspect = 1.5;
        let mut state = viewport::State::default();
        // As the window would pass them on, with whatever comes of it done.
        let mut send = |ui: &mut Ui, event: Event, at: Point| {
            let cursor = mouse::Cursor::Available(at);
            let view = &ui.0.view;
            let action = Program::update(&view, &mut state, &event, bounds, cursor);
            if let Some(message) = action.and_then(|a| a.into_inner().0) {
                let _ = ui.0.update(Message::View(message));
            }
        };
        let seen = |ui: &Ui, p: [f64; 3]| {
            let at = ui.0.view.scene.locate(Point2::new(p[0], p[1]), p[2]);
            let at = ui.0.view.camera.see(at, aspect).unwrap();
            Point::new(50.0 + (at.x + 1.0) * 300.0, 80.0 + (1.0 - at.y) * 200.0)
        };
        let press = || Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let release = || Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
        let moved = |position| Event::Mouse(mouse::Event::CursorMoved { position });
        let hold = |modifiers| Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers));

        // The wall that is nearest, by the middle of its top.
        let eye = ui.0.view.scene.place(ui.0.view.camera.eye());
        let walls: Vec<_> =
            ui.0.model
                .walls()
                .iter()
                .map(|(id, w)| {
                    let line = w.geometry.location_line;
                    (
                        *id,
                        Point2::new(
                            (line.start.x + line.end.x) / 2.0,
                            (line.start.y + line.end.y) / 2.0,
                        ),
                    )
                })
                .collect();
        let off = |p: &Point2| (p.x - eye[0]).hypot(p.y - eye[1]);
        let (wall, middle) = *walls
            .iter()
            .min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)))
            .unwrap();
        let top = ui.0.doc.wall_geometry(wall).unwrap().base_elevation
            + ui.0.doc.wall_geometry(wall).unwrap().height();
        let start = [middle.x, middle.y, top];
        let place = |ui: &Ui| {
            let g = ui.0.doc.wall_geometry(wall).unwrap();
            let line = g.location_line;
            [
                (line.start.x + line.end.x) / 2.0,
                (line.start.y + line.end.y) / 2.0,
                g.base_elevation,
            ]
        };
        let from = seen(&ui, start);
        let was = place(&ui);

        // It is not dragged before it is selected, unless that is wanted.
        let to = seen(&ui, [start[0] + 2300.0, start[1] + 3100.0, top]);
        send(&mut ui, press(), from);
        assert_eq!(ui.selected(), 1, "{}", ui.0.status());
        assert!(ui.0.view.selected.contains(&wall));
        send(&mut ui, moved(to), to);
        assert!(ui.0.view.carried.is_none());
        send(&mut ui, release(), to);
        assert_eq!(place(&ui), was);

        // Then it goes along the level, and only once it is let go.
        send(&mut ui, press(), from);
        send(&mut ui, moved(to), to);
        assert!(ui.0.view.carried.is_some());
        assert!(ui.0.status().contains("one way"), "{}", ui.0.status());
        assert_eq!(place(&ui), was);
        send(&mut ui, release(), to);
        assert!(ui.0.view.carried.is_none());
        let now = place(&ui);
        // Its corners stay on the lines of the walls that it meets.
        let gone = [0, 1, 2].map(|i| now[i] - was[i]);
        assert!(
            gone[0] == 0.0 && (gone[1] - 3100.0).abs() < 500.0,
            "{gone:?}"
        );
        assert_eq!(gone[2], 0.0);
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(place(&ui), was);

        // With Alt it goes up, by just what is typed.
        let up = seen(&ui, [start[0], start[1], top + 2000.0]);
        send(&mut ui, press(), from);
        send(&mut ui, moved(up), up);
        send(&mut ui, hold(keyboard::Modifiers::ALT), up);
        let by = ui.0.view.carried.as_ref().unwrap().distance();
        assert!((by.2 - 2000.0).abs() < 500.0 && by.0 == 0.0, "{by:?}");
        for typed in ["1", "2", "5"] {
            let key = Event::Keyboard(keyboard::Event::KeyPressed {
                key: key::Key::Character(typed.into()),
                modified_key: key::Key::Character(typed.into()),
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::ALT,
                text: None,
                repeat: false,
            });
            send(&mut ui, key, up);
        }
        send(&mut ui, release(), up);
        send(&mut ui, hold(keyboard::Modifiers::empty()), up);
        assert_eq!(place(&ui)[2] - was[2], 125.0, "{}", ui.0.status());
        ui.0.travel(history::Message::Undo(1));

        // With Shift it goes one way, and Escape puts it back.
        send(&mut ui, press(), from);
        send(&mut ui, hold(keyboard::Modifiers::SHIFT), from);
        send(&mut ui, moved(to), to);
        let by = ui.0.view.carried.as_ref().unwrap().distance();
        assert!(by.0 == 0.0 && by.1 != 0.0, "{by:?}");
        let escape = Event::Keyboard(keyboard::Event::KeyPressed {
            key: key::Key::Named(key::Named::Escape),
            modified_key: key::Key::Named(key::Named::Escape),
            physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        });
        send(&mut ui, escape, to);
        send(&mut ui, hold(keyboard::Modifiers::empty()), to);
        send(&mut ui, release(), to);
        assert_eq!(place(&ui), was);

        // Several go together, and a click on one leaves it by itself.
        let all: BTreeSet<_> = walls.iter().map(|w| w.0).collect();
        ui.0.set_selection(all);
        send(&mut ui, press(), from);
        assert_eq!(ui.selected(), 4);
        send(&mut ui, moved(to), to);
        send(&mut ui, release(), to);
        let other = walls.iter().find(|w| w.0 != wall).unwrap();
        let line = ui.0.doc.wall_geometry(other.0).unwrap().location_line;
        assert!((line.start.x + line.end.x) / 2.0 - other.1.x > 500.0);
        ui.0.travel(history::Message::Undo(1));
        send(&mut ui, press(), from);
        send(&mut ui, release(), from);
        assert_eq!(ui.selected(), 1);

        // While something is being drawn, nothing is taken hold of.
        ui.type_keys("wa");
        ui.0.set_selection([wall].into());
        send(&mut ui, press(), from);
        send(&mut ui, moved(to), to);
        assert!(ui.0.view.carried.is_none());
    }

    #[test]
    fn a_section_box_cuts_the_3d_view_and_is_dragged_by_its_sides() {
        use glam::Vec2;
        let (mut ui, _) = room();
        let view = |command| Message::InView(Panel::View, command);
        let all = ui.0.view.scene.len();
        ui.type_keys("bx");
        assert!(ui.0.status().contains("Select what"), "{}", ui.0.status());
        assert!(ui.0.view.section_box.is_none());
        ui.0.run(Command::SectionBox(Boxed::All));
        let around = ui.0.view.section_box.expect("a box");
        assert_eq!(ui.0.view.scene.len(), all, "{}", ui.0.status());

        // Its top is dragged down as the view would send it, and let go.
        let aspect = 1.0;
        let top = |ui: &Ui, z: f64| {
            let of = ui.0.view.section_box.unwrap();
            let [x, y] = [0, 1].map(|i| (of.low[i] + of.high[i]) / 2.0);
            let at = of.place([x, y, z]);
            let at = paramaxis_core::Point2::new(at[0], at[1]);
            let p = ui.0.view.scene.locate(at, z);
            ui.0.view.camera.see(p, aspect).unwrap()
        };
        let at = top(&ui, 1000.0);
        let stretch = |at: Vec2| viewport::Message::Stretch {
            side: 5,
            at,
            aspect,
        };
        let _ = ui.0.update(Message::View(stretch(at)));
        let kept = |ui: &Ui| ui.0.doc.upright(None).section_box.unwrap();
        assert_eq!(kept(&ui), around, "not until it is let go");
        let _ = ui.0.update(Message::View(viewport::Message::Stretched));
        assert!((kept(&ui).high[2] - 1000.0).abs() < 2.0, "{:?}", kept(&ui));
        let left = ui.0.view.scene.extent(None, 0.0).unwrap();
        assert!((left.high[2] - 1000.0).abs() < 2.0);
        // It cannot be turned inside out.
        let _ = ui.0.update(Message::View(stretch(top(&ui, -9000.0))));
        let of = ui.0.view.section_box.unwrap();
        assert!((of.high[2] - of.low[2] - 100.0).abs() < 1e-6);
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(kept(&ui), around);

        // Its corner is taken round, with the middle staying where it is.
        let corner = |ui: &Ui, turn: f64| {
            let of = around.resized(around.size(), around.low[2], turn);
            let [x, y, z] = of.place(of.high);
            let p = ui.0.view.scene.locate(paramaxis_core::Point2::new(x, y), z);
            ui.0.view.camera.see(p, aspect).unwrap()
        };
        let middle = |b: &paramaxis_core::SectionBox| {
            b.place(std::array::from_fn(|i| (b.low[i] + b.high[i]) / 2.0))
        };
        for (to, snapped) in [(20.3_f64, 20.0_f64), (46.0, 45.0), (89.0, 90.0)] {
            let turn = |at| viewport::Message::Stretch {
                side: 6,
                at,
                aspect,
            };
            let at = corner(&ui, around.turn + to.to_radians());
            let _ = ui.0.update(Message::View(turn(at)));
            let _ = ui.0.update(Message::View(viewport::Message::Stretched));
            let now = kept(&ui);
            let by = (now.turn - around.turn).to_degrees();
            assert!((by - snapped).abs() < 1e-6, "{by} for {to}");
            assert!(
                middle(&now)
                    .iter()
                    .zip(middle(&around))
                    .all(|(a, b)| (a - b).abs() < 1e-3)
            );
            assert!(
                now.size()
                    .iter()
                    .zip(around.size())
                    .all(|(a, b)| (a - b).abs() < 1e-3)
            );
            ui.0.travel(history::Message::Undo(1));
        }

        // The pointer takes hold of a handle, and of nothing beside it.
        {
            use iced::widget::shader::Program;
            let view = &ui.0.view;
            let bounds = iced::Rectangle::new(Point::new(50.0, 80.0), Size::new(400.0, 400.0));
            let on = top(&ui, around.high[2]);
            let on = Point::new(250.0 + on.x * 200.0, 280.0 - on.y * 200.0);
            let mut state = viewport::State::default();
            let mut send = |event, at| {
                let cursor = mouse::Cursor::Available(at);
                let action =
                    Program::update(&view, &mut state, &Event::Mouse(event), bounds, cursor);
                action.and_then(|a| a.into_inner().0)
            };
            let left = mouse::Button::Left;
            let beside = Point::new(on.x + 40.0, on.y);
            let pick = send(mouse::Event::ButtonPressed(left), beside);
            assert!(matches!(pick, Some(viewport::Message::Pick { .. })));
            assert!(send(mouse::Event::ButtonPressed(left), on).is_none());
            let position = Point::new(on.x, on.y + 30.0);
            let moved = send(mouse::Event::CursorMoved { position }, position);
            let Some(viewport::Message::Stretch { side: 5, at, .. }) = moved else {
                panic!("{moved:?}");
            };
            assert!((at.y - (on.y + 30.0 - 280.0) / -200.0).abs() < 1e-3);
            let gone = send(mouse::Event::ButtonReleased(left), position);
            assert!(matches!(gone, Some(viewport::Message::Stretched)));
        }

        // Off it goes, and back to where it was.
        let _ = ui.0.update(view(Command::SectionBox(Boxed::Toggle)));
        assert!(ui.0.view.section_box.is_none() && kept(&ui).off);
        let _ = ui.0.update(view(Command::SectionBox(Boxed::Toggle)));
        assert_eq!(ui.0.view.section_box, Some(around));

        // Round one wall, which leaves only the ends of those it meets.
        let wall = *ui.0.model.walls().keys().next().unwrap();
        ui.0.select(Some(wall));
        ui.type_keys("bx");
        let of = ui.0.view.section_box.unwrap();
        let volume =
            |b: &paramaxis_core::SectionBox| (0..3).map(|i| b.high[i] - b.low[i]).product::<f64>();
        assert!(volume(&of) < volume(&around) / 2.0, "{of:?} {around:?}");
        // Elevations still show all of it.
        let south = Source::Facing(paramaxis_core::Facing::South);
        assert_eq!(ui.0.doc.upright(south.side()).section_box, None);
    }

    #[test]
    fn a_section_box_takes_typed_sizes_and_turns_about_its_middle() {
        let (mut ui, _) = room();
        let kept = |ui: &Ui| ui.0.doc.upright(None).section_box;
        let open = |ui: &mut Ui| ui.0.run(Command::Review(review::Page::BoxSize));
        // With none yet, it offers one round everything.
        open(&mut ui);
        assert_eq!(kept(&ui), None);
        ui.act(|s| drop(s.click("OK").unwrap()));
        let around = kept(&ui).expect("a box");
        assert!(ui.0.review.page.is_none());
        let middle = |b: &paramaxis_core::SectionBox| {
            b.place(std::array::from_fn(|i| (b.low[i] + b.high[i]) / 2.0))
        };

        // Nothing typed changes nothing.
        let steps = ui.0.doc.undo_names().count();
        open(&mut ui);
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert_eq!(ui.0.doc.undo_names().count(), steps);

        open(&mut ui);
        ui.enter("Box Width", "2 m");
        assert!(ui.0.review.page.is_none(), "Enter is OK");
        open(&mut ui);
        ui.enter("Box Turn", "30");
        open(&mut ui);
        ui.enter("Box Bottom", "-250");
        let of = kept(&ui).unwrap();
        assert!((of.size()[0] - 2000.0).abs() < 1e-6, "{of:?}");
        assert!((of.size()[1] - around.size()[1]).abs() < 1e-2);
        assert!((of.turn.to_degrees() - 30.0).abs() < 1e-6 && of.low[2] == -250.0);
        for (a, b) in middle(&of).iter().zip(middle(&around)).take(2) {
            assert!((a - b).abs() < 1e-6, "{a} {b}");
        }
        assert_eq!(ui.0.view.section_box, Some(of));

        // What makes no sense is said, and changes nothing.
        for (id, typed, said) in [
            ("Box Height", "50", "100 mm or more"),
            ("Box Depth", "wide", "needs a length"),
            ("Box Turn", "round", "needs an angle"),
        ] {
            open(&mut ui);
            ui.enter(id, typed);
            assert!(ui.0.review.page.is_some(), "{id}");
            assert!(ui.0.review.box_size.problem().contains(said), "{id}");
            assert_eq!(kept(&ui), Some(of));
        }
    }

    #[test]
    fn dialogs_fit_a_small_window_and_close_by_their_cross() {
        use review::Page as P;
        let (ui, _) = room();
        let mut app = ui.0;
        let size = Size::new(640.0, 420.0);
        let pages = [
            P::Clashes,
            P::Faults,
            P::Flows,
            P::Panels,
            P::Columns,
            P::Loads,
            P::Energy,
            P::Frame,
            P::Links,
            P::Shown,
            P::Bearings,
            P::Coordinates,
            P::Worksets,
            P::Browsing,
            P::WorkPlane,
            P::Sun,
            P::ModelText,
            P::Note,
            P::Referring,
            P::BoxSize,
            P::Paste,
            P::Templates,
            P::Parameters,
            P::Globals,
            P::Materials,
            P::ColorSchemes,
            P::Patterns,
            P::Detail,
            P::Underlay,
            P::Styles,
            P::LinePatterns,
            P::LineWeights,
        ];
        for page in pages {
            app.run(Command::Review(page));
            let mut s = Simulator::with_size(Settings::default(), size, app.view());
            let closes = match page {
                P::Bearings
                | P::Coordinates
                | P::Worksets
                | P::Browsing
                | P::WorkPlane
                | P::Sun
                | P::ModelText
                | P::Note
                | P::BoxSize
                | P::Paste
                | P::LineWeights
                | P::Underlay
                | P::Detail => "Cancel",
                _ => "Done",
            };
            let found = s.find(closes).unwrap();
            let bounds = found.visible_bounds();
            let bounds = bounds.unwrap_or_else(|| panic!("{page:?} hides its button"));
            assert!(bounds.x + bounds.width < size.width, "{page:?}");
            assert!(bounds.y + bounds.height < size.height, "{page:?}");
            drop(s);
            app.review.page = None;
        }
        let mut ui = Ui(app);
        ui.0.run(Command::Manage(manage::Page::Phases));
        let title = ui.centre_of("Phases");
        // The card is 720 wide in the middle, and the cross is at its right.
        let middle = SIZE.width / 2.0;
        ui.click(Point::new(middle + 360.0 - 16.0 - 14.0, title.y));
        assert!(ui.0.manage.is_none());
    }

    #[test]
    fn corners_are_joined_as_chosen() {
        let (mut ui, corners) = room();
        let walls: Vec<_> = ui.0.model.walls().keys().copied().collect();
        let joins = |ui: &Ui| -> Vec<_> {
            let all = walls.iter().flat_map(|w| ui.0.doc.wall_joins(*w).unwrap());
            all.filter(|j| *j != WallJoin::Miter).collect()
        };
        let drawn = ui.0.model.walls().clone();
        ui.0.run(Command::WallJoins);
        ui.click(corners[0]);
        ui.choose("Butted");
        assert_eq!(joins(&ui), [WallJoin::Butt]);
        let first = ui.0.model.walls().clone();
        assert_ne!(first, drawn);
        ui.choose("Next");
        assert_eq!(joins(&ui), [WallJoin::Butt]);
        assert_ne!(*ui.0.model.walls(), first, "the other wall does it");
        ui.choose("Next");
        assert_eq!(*ui.0.model.walls(), first);
        ui.choose("Not joined");
        assert_eq!(joins(&ui), [WallJoin::Free]);
        ui.choose("Mitred");
        assert_eq!(*ui.0.model.walls(), drawn);
        // Undo steps back through them, and the corner stays picked.
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(joins(&ui), [WallJoin::Free]);
        ui.choose("Squared off");
        ui.named(key::Named::Escape);
        assert!(matches!(&ui.0.tool, Some(Tool::Join(t)) if t.picked(&ui.0.doc).is_none()));
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());
        assert_eq!(joins(&ui), [WallJoin::Square]);

        // New walls may be kept from joining too.
        ui.0.run(Command::Wall);
        ui.choose("Join ends");
        ui.click(corners[0]);
        ui.click(Point::new(corners[0].x - 60.0, corners[0].y - 60.0));
        let last = *ui.0.model.walls().keys().last().unwrap();
        assert!(!walls.contains(&last));
        assert_eq!(ui.0.doc.wall_joins(last).unwrap(), [WallJoin::Free; 2]);
    }

    #[test]
    fn which_crossing_wall_runs_through_is_chosen() {
        let (mut ui, [a, b]) = room();
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        let before: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        let plan = *ui.0.plans.keys().next().unwrap();
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let origin = in_pane(Point::ORIGIN, size);
        let at = |x: f32, y: f32| {
            let on = Point::new(middle.x + x - origin.x, middle.y + y - origin.y);
            view.to_model(on, size)
        };
        let lines = [
            (at(-40.0, 0.0), at(40.0, 0.0)),
            (at(0.0, -40.0), at(0.0, 40.0)),
        ];
        let level = ui.0.doc.levels()[0];
        ui.0.change("Walls", |t| {
            for (from, to) in lines {
                let line = paramaxis_core::Line2::new(from, to);
                let extent = paramaxis_core::WallExtent::Up(2400.0);
                let kind = t.default_wall_type();
                t.create_wall(&paramaxis_core::WallPlacement::new(
                    kind, level, line, extent,
                ))?;
            }
            Ok(())
        });
        let walls = ui.0.model.walls().keys().copied();
        let walls: Vec<_> = walls.filter(|id| !before.contains(id)).collect();
        let walls = [walls[0], walls[1]];
        assert_eq!(ui.0.doc.runs_through(walls), Some(walls[0]));
        ui.0.run(Command::WallJoins);
        ui.click(middle);
        ui.choose("Other wall");
        assert_eq!(
            ui.0.doc.runs_through(walls),
            Some(walls[1]),
            "{}",
            ui.0.status()
        );
        assert!(ui.0.model.walls()[&walls[0]].is_crossed());
        ui.choose("As usual");
        assert_eq!(ui.0.doc.runs_through(walls), Some(walls[0]));
        ui.choose("Other wall");
        ui.choose("Other wall");
        assert_eq!(ui.0.doc.runs_through(walls), Some(walls[0]));
    }

    #[test]
    fn the_browser_is_sorted_from_its_dialog() {
        use crate::browsing::Message as M;
        use paramaxis_core::browse::{Fact, Shelf};
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.0.run(Command::Review(review::Page::Browsing));
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Browsing(m)));
        };
        ui.choose("New");
        ui.enter("arrangement", "By storey");
        send(&mut ui, M::GroupBy(0, Some(Fact::Level)));
        send(&mut ui, M::GroupBy(1, Some(Fact::Kind)));
        assert!(ui.0.doc.arrangement(Shelf::Views).is_none(), "not yet");
        ui.choose("OK");
        assert!(ui.0.review.page.is_none());
        ui.centre_of("▾ Views (By storey)");
        ui.choose("▾ Ceiling Plans");
        ui.centre_of("▸ Ceiling Plans");
        // The same name in another folder is left as it was.
        ui.centre_of("▾ Ceiling Plans");
        ui.centre_of("▾ Floor Plans");
        // What cannot be kept leaves the dialog open.
        ui.0.run(Command::Review(review::Page::Browsing));
        send(&mut ui, M::Name(String::new()));
        ui.choose("OK");
        assert!(ui.0.review.page.is_some());
        let told = ui.0.notice.clone().unwrap();
        ui.0.notice = None;
        ui.centre_of(&told);
        send(&mut ui, M::Use(None));
        send(&mut ui, M::Delete);
        ui.choose("Cancel");
        assert!(ui.0.doc.arrangement(Shelf::Views).is_some());
    }

    #[test]
    fn views_and_sheets_have_parameters_of_their_own() {
        use crate::browsing::Message as B;
        use crate::project_parameters::Message as M;
        use paramaxis_core::browse::{Fact, Shelf};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.0.run(Command::Review(review::Page::Parameters));
        ui.enter("Parameter name", "Stage");
        ui.enter("Find a category", "views");
        ui.choose("Views");
        ui.enter("Find a category", "sheets");
        ui.choose("Sheets");
        ui.choose("Add");
        let [stage] = ui.0.doc.project_parameters()[..] else {
            panic!("{}", ui.0.status());
        };
        // Views are of no type, so there is nothing of them to tick for those.
        let send = |ui: &mut Ui, m| {
            let message = review::Message::Parameters(m);
            let _ = ui.0.update(Message::Review(message));
        };
        send(&mut ui, M::New);
        send(&mut ui, M::Scope(paramaxis_core::ParameterScope::Type));
        ui.enter("Find a category", "views");
        ui.act(|s| assert!(s.find("Views").is_err()));
        ui.choose("Done");

        // A plan has it while nothing is selected.
        ui.enter("Stage", "Planning");
        let plan = ui.0.active_plan().unwrap();
        let says = |ui: &Ui, of| {
            let value = ui.0.doc.own_value(of, stage);
            value.map(|v| ui.0.doc.in_words(&v))
        };
        assert_eq!(says(&ui, Listed::Plan(plan)).as_deref(), Some("Planning"));
        // What is typed stays with what it was typed for.
        ui.act(|s| {
            s.click(iced_test::selector::id("Stage")).unwrap();
            let _ = s.typewrite("!");
        });
        let source = crate::elevation::Source::Facing(paramaxis_core::Facing::South);
        ui.0.open_view(crate::dock::Panel::Elevation(source));
        ui.0.apply_drafts();
        let south = Listed::Upright(source.side());
        assert_eq!(says(&ui, south), None);
        assert!(says(&ui, Listed::Plan(plan)).unwrap().contains('!'));
        ui.enter("Stage", "Tender");
        assert_eq!(says(&ui, south).as_deref(), Some("Tender"));
        use properties::Message as P;
        let cleared = Box::new(P::Typed(ParameterId::User(stage), String::new()));
        ui.0.edit_properties(P::Own(south, cleared));
        ui.0.edit_properties(P::Left);
        assert_eq!(says(&ui, south), None, "cleared");

        let _ = ui.0.update(Message::Browser(browser::Message::NewSheet));
        ui.enter("Stage", "Construction");
        let sheet = ui.0.sheet_in_hand().unwrap();
        assert_eq!(
            says(&ui, Listed::Sheet(sheet)).as_deref(),
            Some("Construction")
        );

        // The browser goes by it.
        ui.0.run(Command::Review(review::Page::Browsing));
        let message = review::Message::Browsing(B::Shelf(Shelf::Sheets));
        let _ = ui.0.update(Message::Review(message));
        ui.choose("New");
        let by = Some(Fact::Own(stage));
        let message = review::Message::Browsing(B::GroupBy(0, by));
        let _ = ui.0.update(Message::Review(message));
        ui.centre_of("▾ Construction");
        ui.choose("OK");
        assert!(ui.0.doc.arrangement(Shelf::Sheets).is_some());
        ui.0.travel(history::Message::Undo(2));
        assert_eq!(says(&ui, Listed::Sheet(sheet)), None);
    }

    #[test]
    fn the_file_menu_opens_and_closes() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.choose("File");
        ui.centre_of("Save as…");
        ui.click(Point::new(900.0, 700.0));
        assert!(!ui.0.file_open);
        ui.choose("File");
        // Anything that is chosen closes it too.
        ui.0.dark = false;
        let _ = ui.0.update(Message::Theme);
        assert!(ui.0.dark && !ui.0.file_open);
    }

    #[test]
    fn the_browser_is_searched_and_its_things_renamed() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        // With the rest folded away, so that there is room to see them.
        ui.choose("–");
        ui.0.dock.close(Panel::Properties);
        ui.choose("▸ Families");
        ui.choose("▸ Walls");
        ui.choose("Basic Wall");
        ui.choose("Generic - 200mm");
        assert!(ui.0.editing_type.is_some(), "its type is in Properties");
        ui.0.dock.open(Panel::Properties);
        ui.choose("Done");

        ui.0.browser.search = "curtain".into();
        // What is searched for is picked out, so a name is in pieces.
        ui.centre_of("Curtain");
        ui.act(|s| assert!(s.find("▾ Floor Plans").is_err(), "nothing of that name"));
        ui.0.browser.search = "nothing like it".into();
        ui.centre_of("Nothing is called \"nothing like it\".");
        ui.0.browser.search.clear();

        ui.choose("▾ Families");
        ui.choose("▸ Floor Plans");
        let at = ui.centre_of("L2");
        ui.right_click(at);
        ui.choose("Rename…");
        assert!(ui.0.node_menu.is_none());
        ui.enter("rename", "Upstairs");
        ui.centre_of("Upstairs");
        let plan = ui.0.doc.views().into_iter();
        let mut plan = plan.filter(|(id, _)| ui.0.doc.name(*id) == Ok("Upstairs"));
        assert!(plan.next().is_some() && ui.0.browser.renaming.is_none());

        // Everything of a type, from its menu.
        ui.choose("▾ Floor Plans");
        ui.choose("▸ Families");
        let at = ui.centre_of("Generic - 200mm");
        ui.right_click(at);
        ui.choose("Select all 4 in project");
        assert_eq!(ui.selected(), 4);
    }

    #[test]
    fn properties_fold_and_narrow() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls.clone());
        ui.centre_of("Base Offset");
        ui.choose("Constraints");
        ui.act(|s| assert!(s.find("Base Offset").is_err(), "folded away"));
        ui.choose("Constraints");
        ui.centre_of("Base Offset");
        // With several kinds selected, one can be gone on with.
        let level = ui.0.doc.levels()[0];
        ui.0.set_selection(walls.into_iter().chain([level]).collect());
        let only = properties::Message::Only(Category::Walls);
        let _ = ui.0.update(Message::Properties(only));
        assert_eq!(ui.selected(), 4);
    }

    #[test]
    fn views_are_dragged_on_to_sheets() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.choose("–");
        ui.choose("▸ Sheets");
        ui.choose("New sheet");
        let id = ui.0.doc.sheets()[0];
        ui.choose("▾ Sheets");
        ui.choose("▸ Floor Plans");
        let from = ui.centre_of("L1");
        let placed = |ui: &Ui| ui.0.doc.sheet(id).unwrap().viewports.clone();
        // All in the one window, as the runtime would have it.
        let drag = |ui: &mut Ui, to: Point| {
            ui.press(from, mouse::Button::Left);
            let plan = ui.0.doc.views()[0].0;
            let left = browser::Message::Left(Panel::Plan(plan));
            let _ = ui.0.update(Message::Browser(left));
            assert!(ui.0.dragging.is_some(), "{}", ui.0.status());
            ui.release(to, mouse::Button::Left);
        };
        drag(&mut ui, Point::new(700.0, 450.0));
        assert_eq!(placed(&ui).len(), 1, "{}", ui.0.status());
        assert!(ui.0.dragging.is_none());
        // Once is enough, and letting go elsewhere does nothing.
        drag(&mut ui, Point::new(700.0, 450.0));
        assert!(ui.0.status().contains("already"), "{}", ui.0.status());
        drag(&mut ui, Point::new(150.0, 500.0));
        assert!(placed(&ui).len() == 1 && ui.0.dragging.is_none());
    }

    #[test]
    fn tabs_with_no_room_are_listed() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.active_plan().unwrap();
        // Many views in the pane with the plan, and the dock not so wide.
        use paramaxis_tools::Facing;
        for facing in [Facing::North, Facing::South, Facing::East, Facing::West] {
            let panel = Panel::Elevation(Source::Facing(facing));
            let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        }
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Plan(plan))));
        let small = Size::new(900.0, 500.0);
        let _ =
            ui.0.update(Message::Dock(dock::Message::AreaChanged(small)));
        ui.centre_of("Floor Plan: L1");
        let left_out = (1..6).map(|n| format!("▾ {n}"));
        let left_out: Vec<_> = left_out.collect();
        ui.act(|s| {
            let found = left_out
                .iter()
                .find_map(|label| s.click(label.as_str()).ok());
            drop(found.expect("a list of those left out"));
        });
        let (listed, _) = ui.0.pane_menu.clone().expect("a list of those left out");
        assert!(!listed.is_empty() && !listed.contains(&Panel::Plan(plan)));
        let last = *listed.last().unwrap();
        ui.choose(&last.title(&ui.0.doc));
        assert!(ui.0.pane_menu.is_none());
        assert!(ui.0.dock.is_visible(last), "{last:?} is in front");
    }

    #[test]
    fn buttons_start_with_a_type() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let mut walls = ui.0.doc.types_of(ui.0.doc.wall_family()).into_iter();
        let curtain = walls.find(|t| ui.0.doc.curtain_grid(*t).is_some()).unwrap();
        let _ =
            ui.0.update(Message::Kinds(Some(Kinds::Of(Category::Walls))));
        ui.choose("Basic Wall: Curtain Wall");
        assert_eq!(ui.wall_tool().settings.wall_type, curtain);
        assert!(ui.0.type_menu.is_none());
        let doors = ui.0.doc.types_in(Category::Doors);
        for (category, kind) in [
            (Category::Doors, doors[2]),
            (Category::Floors, { ui.0.doc.types_in(Category::Floors)[0] }),
        ] {
            let _ = ui.0.update(Message::Start(kind));
            let used = match &ui.0.tool {
                Some(Tool::Opening(t)) => t.settings.type_id,
                Some(Tool::Sketch(t)) => t.settings.type_id,
                _ => panic!("{category:?}"),
            };
            assert_eq!(used, kind);
        }
        ui.0.tool = None;
        let beams = ui.0.doc.types_in(Category::StructuralFraming);
        let _ = ui.0.update(Message::Start(beams[3]));
        assert!(matches!(&ui.0.tool, Some(Tool::Structure(t)) if t.settings.type_id == beams[3]));

        // A brace starts as a brace, though its types are those of beams.
        let _ =
            ui.0.update(Message::Kinds(Some(Kinds::Structure(StructureKind::Brace))));
        let name = format!(
            "{}: {}",
            ui.0.doc
                .family_of(beams[2])
                .and_then(|f| ui.0.doc.name(f))
                .unwrap(),
            ui.0.doc.name(beams[2]).unwrap()
        );
        ui.choose(&name);
        assert!(matches!(&ui.0.tool, Some(Tool::Structure(t))
            if t.kind == StructureKind::Brace && t.settings.type_id == beams[2]));
        let systems = StructureKind::System.types(&ui.0.doc);
        let _ =
            ui.0.update(Message::StartStructure(StructureKind::System, systems[0]));
        assert!(matches!(&ui.0.tool, Some(Tool::Structure(t)) if t.kind == StructureKind::System));

        // Small buttons have types to start with too, from the arrow beside them.
        ui.0.tool = None;
        ui.0.tab = Tab::Architecture;
        for category in [Category::Ramps, Category::Foundations] {
            let kind = *ui.0.doc.types_in(category).first().unwrap();
            let _ = ui.0.update(Message::Start(kind));
            let used = match &ui.0.tool {
                Some(Tool::Stair(t)) => t.settings.type_id,
                Some(Tool::Structure(t)) => t.settings.type_id,
                _ => panic!("{category:?}"),
            };
            assert_eq!(used, kind);
        }
        let ceilings = ui.0.doc.types_in(Category::Ceilings);
        let _ =
            ui.0.update(Message::Kinds(Some(Kinds::Of(Category::Ceilings))));
        let last = *ceilings.last().unwrap();
        let family =
            ui.0.doc
                .family_of(last)
                .and_then(|f| ui.0.doc.name(f))
                .unwrap();
        let name = format!("{family}: {}", ui.0.doc.name(last).unwrap());
        ui.choose(&name);
        assert!(matches!(&ui.0.tool, Some(Tool::Sketch(t)) if t.settings.type_id == last));
    }

    #[test]
    fn a_wall_type_is_built_from_layers() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        let first = *walls.first().unwrap();
        let kind = ui.0.doc.type_of(first).unwrap();
        ui.0.set_selection(walls);
        ui.choose("Edit type");
        ui.choose("Layers…");
        ui.choose("Insert first");
        ui.enter("thickness 0", "102.5");
        assert!(ui.0.layers.is_none(), "{}", ui.0.status());
        let width = |ui: &Ui| ui.0.doc.structure(kind).unwrap().width();
        assert_eq!(width(&ui), 302.5);
        assert_eq!(ui.0.model.walls()[&first].geometry.width, 302.5);
        // Layers show only in plans that are detailed enough.
        let view = ui.0.front_plan().unwrap();
        let lines = |ui: &Ui| {
            let drawing = ui.0.plans[&view].drawing();
            let items = drawing.items.iter();
            items
                .filter(|i| matches!(i, crate::drawing::Item::Line { .. }))
                .count()
        };
        let before = lines(&ui);
        ui.0.change("Scale", |t| t.set_view_scale(view, 50));
        assert_eq!(lines(&ui), before + 4);

        // Layers outside the core can turn the corner, unless they are not to.
        let wrapping = |ui: &mut Ui, to: &str| {
            let to = Value::Choice(to.into());
            let at = BuiltIn::WrapsAtEnds;
            ui.0.change("Wrap", |t| t.set_parameter(kind, at, to));
        };
        wrapping(&mut ui, "Exterior");
        ui.choose("Layers…");
        ui.choose("Wraps");
        ui.choose("OK");
        let structure = ui.0.doc.structure(kind).unwrap();
        assert_eq!(structure.exterior()[0].wraps, Some(false));
        assert_eq!(structure.wrapping().ends.name(), "Exterior");
        wrapping(&mut ui, "None");

        ui.choose("Layers…");
        ui.enter("new material", "Facing brick");
        assert!(ui.0.layers.is_some() && ui.0.doc.materials().len() == 2);
        // A wall needs a core, so this cannot be accepted.
        ui.0.update_layers(layers::Message::Swap(2));
        ui.0.update_layers(layers::Message::Ok);
        let problem = ui.0.layers.as_ref().unwrap().problem.clone().unwrap();
        assert!(problem.contains("core"), "{problem}");
        ui.named(key::Named::Escape);
        assert!(ui.0.layers.is_none());
        assert_eq!(width(&ui), 302.5);
    }

    #[test]
    fn highlights_show_on_sheets_too() {
        use paramaxis_core::{Highlight, Placed, ScheduleSort, Sheet, Test, Viewport};
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let id = ui.0.doc.schedules()[0];
        let color = paramaxis_core::Color {
            r: 250,
            g: 200,
            b: 200,
        };
        let mut schedule = ui.0.doc.schedule(id).unwrap().clone();
        schedule.fields[3].highlight = Some(Highlight {
            test: Test::HasValue,
            value: Value::Text(String::new()),
            color,
        });
        ui.0.change("Highlight", |t| {
            t.set_schedule(id, schedule.clone())?;
            t.create_sheet(Sheet {
                number: "A1".into(),
                name: "Walls".into(),
                viewports: vec![Viewport {
                    view: Placed::Schedule(id),
                    at: paramaxis_core::Point2::new(400.0, 300.0),
                    scale: 100,
                    part: None,
                }],
                ..Default::default()
            })
        });
        let sheet = ui.0.doc.sheets()[0];
        let filled = |ui: &Ui| {
            let drawing = sheet::drawing(&ui.0.doc, &ui.0.model, &ui.0.scene, sheet);
            let wanted = iced::Color::from_rgb8(color.r, color.g, color.b);
            let items = drawing.items.iter();
            let fills = items.filter(
                |i| matches!(i, crate::drawing::Item::Fill { color, .. } if *color == wanted),
            );
            fills.count()
        };
        assert_eq!(filled(&ui), 512);
        // Nothing but group headings is still something that can be drawn.
        let column = schedule.fields[2].column;
        schedule.fields.clear();
        schedule.sorting = vec![ScheduleSort {
            column,
            descending: false,
            header: true,
            blank: false,
            footer: true,
        }];
        ui.0.change("Empty", |t| t.set_schedule(id, schedule));
        assert_eq!(filled(&ui), 0);
    }

    #[test]
    fn the_menu_stays_on_screen_and_toggles_palettes() {
        let mut ui = Ui::new();
        ui.right_click(Point::new(1590.0, 816.0));
        let item = ui.centre_of("Next zoom");
        assert!(item.x < SIZE.width && item.y > 500.0);
        let toggle = Point::new(item.x, item.y + 31.0);
        ui.click(toggle);
        assert!(ui.0.menu.is_none());
        assert!(!ui.0.dock.is_open(Panel::Properties));
        ui.0.run(Command::Toggle(Panel::Properties));
        assert!(ui.0.dock.is_open(Panel::Properties));
    }

    #[test]
    fn plain_openings_are_cut_with_two_clicks() {
        let (mut ui, [a, _]) = room();
        ui.act(|s| drop(s.click("Opening").unwrap()));
        ui.enter("Height", "2400");
        ui.click(Point::new(a.x + 40.0, a.y));
        ui.move_to(Point::new(a.x + 90.0, a.y));
        assert!(matches!(&ui.0.tool, Some(Tool::Hole(t, _)) if t.preview().is_some()));
        for key in "1200".chars() {
            ui.key(&key.to_string(), keyboard::Modifiers::empty());
        }
        ui.named(key::Named::Enter);
        let made: Vec<_> = ui.0.doc.types_in(Category::WallOpenings);
        let made = ui.0.doc.instances_of(made[0]);
        assert_eq!(made.len(), 1, "{}", ui.0.status());
        let value = |p| ui.0.doc.parameter(made[0], p).unwrap().value;
        assert_eq!(value(BuiltIn::OpeningWidth), Some(Value::Length(1200.0)));
        assert_eq!(value(BuiltIn::OpeningHeight), Some(Value::Length(2400.0)));
    }

    #[test]
    fn shafts_cut_floors_and_ceilings_have_their_own_plans() {
        let (mut ui, [a, b]) = room();
        // A ceiling is drawn in a ceiling plan, which opens by itself.
        ui.type_keys("ce");
        let (view, plan) =
            ui.0.plans
                .iter()
                .find(|(_, p)| p.kind.is_ceiling())
                .unwrap();
        assert!(ui.0.dock.is_visible(Panel::Plan(*view)) && plan.slabs.is_empty());
        let draw = |ui: &mut Ui, [a, b]: [Point; 2]| {
            ui.act(|s| drop(s.click("Rectangle").unwrap()));
            ui.click(a);
            ui.click(b);
            ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        };
        draw(&mut ui, [a, b].map(|p| Point::new(p.x + 20.0, p.y + 20.0)));
        assert_eq!(ui.selected(), 1, "{}", ui.0.status());
        assert_eq!(ui.0.status(), "Ready");
        let ceiling = *ui.0.view.selected.first().unwrap();
        let shows = |ui: &Ui, ceiling_plan: bool, id| {
            let mut plans = ui.0.plans.values();
            plans.any(|p| p.kind.is_ceiling() == ceiling_plan && p.shows(id))
        };
        assert!(shows(&ui, true, ceiling) && !shows(&ui, false, ceiling));
        let before = ui.0.model.slabs()[&ceiling].area();

        // Of tiles, it has a grid, on screen and on paper.
        let hatched = |ui: &Ui| {
            let plan = ui.0.plans.values().find(|p| p.shows(ceiling)).unwrap();
            let items = plan.drawing().items;
            let mut grids = items.iter().filter_map(|i| match i {
                crate::drawing::Item::Hatch { lines, .. } => Some(lines.len()),
                _ => None,
            });
            grids.next().unwrap_or(0)
        };
        assert_eq!(hatched(&ui), 0);
        let types = ui.0.doc.types_in(Category::Ceilings).into_iter();
        let mut tiled = types.filter(|k| ui.0.doc.name(*k).unwrap().starts_with("Tiles"));
        let tiled = tiled.next().expect("new projects have one");
        ui.0.change("Tiles", |t| t.change_type(ceiling, tiled));
        assert_eq!(hatched(&ui), 2, "900 by 750, so one line each way");

        ui.0.tab = Tab::Architecture;
        ui.act(|s| drop(s.click("Shaft").unwrap()));
        draw(
            &mut ui,
            [
                Point::new(a.x + 40.0, a.y + 40.0),
                Point::new(a.x + 60.0, a.y + 60.0),
            ],
        );
        let shaft = *ui.0.view.selected.first().unwrap();
        assert_eq!(
            ui.0.doc.category(shaft),
            Ok(Category::Shafts),
            "{}",
            ui.0.status()
        );
        let after = ui.0.model.slabs()[&ceiling].area();
        assert!(after < before && after > 0.5 * before, "{before} {after}");
        ui.named(key::Named::Delete);
        assert_eq!(ui.0.model.slabs()[&ceiling].area(), before);
    }

    #[test]
    fn a_dormer_is_made_by_picking_two_roofs() {
        use paramaxis_core::{Boundary, Line2, Point2, WallPlacement};
        let at = Point2::new;
        let mut doc = paramaxis_core::starter::empty().unwrap();
        let levels = doc.levels();
        let (roofs, kind) = (doc.types_in(Category::Roofs)[0], doc.default_wall_type());
        let roof = |[x, y]: [f64; 2], [u, v]: [f64; 2], slopes: [Option<f64>; 4]| Boundary {
            loops: vec![vec![at(x, y), at(u, y), at(u, v), at(x, v)]],
            slopes: vec![slopes.to_vec()],
            bulges: vec![],
            profile: None,
        };
        let (main, small) = doc
            .transact("Parts", |t| {
                let s = Some(0.7);
                let main = roof([0.0, 0.0], [10e3, 8e3], [s, None, s, None]);
                let main = t.create_slab(roofs, levels[1], 0.0, main)?;
                let s = Some(0.4);
                let small = roof([3e3, 700.0], [7e3, 4e3], [None, s, None, s]);
                let small = t.create_slab(roofs, levels[1], 1400.0, small)?;
                for (a, b) in [
                    (at(3300.0, 1e3), at(6700.0, 1e3)),
                    (at(3300.0, 1e3), at(3300.0, 3e3)),
                    (at(6700.0, 1e3), at(6700.0, 3e3)),
                ] {
                    let extent = paramaxis_core::WallExtent::Up(5200.0);
                    let wall = WallPlacement::new(kind, levels[0], Line2::new(a, b), extent);
                    t.create_wall(&wall)?;
                }
                Ok((main, small))
            })
            .unwrap();
        let mut ui = Ui::with(doc);
        let whole = ui.0.model.slabs()[&main].area();
        ui.0.tab = Tab::Architecture;
        ui.act(|s| drop(s.click("Dormer").unwrap()));
        let pick = |ui: &Ui| match &ui.0.tool {
            Some(Tool::Through(pick)) => *pick,
            _ => panic!("not picking"),
        };
        assert!(ui.0.status().contains("main roof"), "{}", ui.0.status());
        // The wrong way round says so, and can be put right.
        ui.0.dormer_picked(pick(&ui), small);
        ui.0.dormer_picked(pick(&ui), main);
        assert!(ui.0.status().starts_with("No dormer was made"));
        assert_eq!(ui.0.model.slabs()[&main].area(), whole);

        ui.0.run(Command::Dormer);
        ui.0.dormer_picked(pick(&ui), main);
        assert_eq!(pick(&ui).main, Some(main));
        ui.0.dormer_picked(pick(&ui), small);
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        assert!(ui.0.model.slabs()[&main].area() < whole);
        let opening = *ui.0.view.selected.first().unwrap();
        assert_eq!(ui.0.doc.opening_through(opening).unwrap().host, main);

        // All of it is one step to undo, and two roofs selected do as well.
        let _ = ui.0.doc.undo(1);
        ui.0.model_changed();
        assert_eq!(ui.0.model.slabs()[&main].area(), whole);
        ui.0.set_selection([small, main].into());
        ui.0.run(Command::Dormer);
        assert!(ui.0.model.slabs()[&main].area() < whole);

        // By itself, a roof is let go of in Properties.
        ui.0.select(Some(small));
        ui.centre_of("Stops at");
        let free = properties::Message::JoinRoof(None);
        let _ = ui.0.update(Message::Properties(free));
        assert_eq!(ui.0.doc.joined_to(small), Ok(None));
    }

    #[test]
    fn openings_are_drawn_in_one_roof() {
        let (mut ui, [a, b]) = room();
        ui.type_keys("rf");
        let rectangle = |ui: &mut Ui, [a, b]: [Point; 2]| {
            ui.act(|s| drop(s.click("Rectangle").unwrap()));
            ui.click(a);
            ui.click(b);
        };
        rectangle(&mut ui, [a, b]);
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        let roof = *ui.0.view.selected.first().unwrap();
        let whole = ui.0.model.slabs()[&roof].volume();
        assert!(!ui.0.model.slabs()[&roof].faces.is_empty());
        ui.named(key::Named::Escape);
        ui.0.select(None);

        ui.0.tab = Tab::Architecture;
        ui.act(|s| drop(s.click("In a slab").unwrap()));
        ui.click(Point::new(b.x + 80.0, b.y + 80.0));
        assert_eq!(ui.0.status(), "There is no floor, ceiling or roof there.");
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.click(middle);
        ui.centre_of("Cut square to the slope");
        let foot = a.y.max(b.y);
        let corner = |x: f32, up: f32| Point::new(middle.x + x, foot - up);
        // Across the ridge, it cannot be square to both sides.
        rectangle(&mut ui, [corner(-10.0, 15.0), corner(10.0, 80.0)]);
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        assert!(
            ui.0.status().contains("within one slope"),
            "{}",
            ui.0.status()
        );
        ui.act(|s| drop(s.click("Cut square to the slope").unwrap()));
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        let opening = *ui.0.view.selected.first().unwrap();
        let through = ui.0.doc.opening_through(opening).unwrap();
        assert_eq!((through.host, through.is_square), (roof, false));
        assert!(ui.0.model.slabs()[&roof].volume() < whole);
        // It can be drawn again, and goes with the roof.
        let edit = properties::Message::EditBoundary(opening);
        let _ = ui.0.update(Message::Properties(edit));
        ui.centre_of("Cut square to the slope");
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        assert_eq!(ui.0.doc.opening_through(opening), Some(through));
        ui.0.change("Delete", |t| t.delete(roof));
        assert!(ui.0.doc.opening_through(opening).is_none());
        // A shaft drawn next is a shaft.
        ui.0.tab = Tab::Architecture;
        ui.act(|s| drop(s.click("Shaft").unwrap()));
        assert!(matches!(&ui.0.tool, Some(Tool::Sketch(s)) if s.settings.through.is_none()));
    }

    #[test]
    fn round_rooms_are_drawn_and_floored() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.type_keys("wa");
        ui.act(|s| drop(s.click("Circle").unwrap()));
        let centre = Point::new(PLAN.x + 80.0, PLAN.y + 80.0);
        ui.click(centre);
        ui.move_to(Point::new(centre.x + 100.0, centre.y));
        for key in "3000".chars() {
            ui.key(&key.to_string(), keyboard::Modifiers::empty());
        }
        ui.named(key::Named::Enter);
        assert_eq!(ui.walls().len(), 2, "{}", ui.0.status());
        assert!(ui.walls().iter().all(|g| g.location_line.is_arc()));
        // Its face, picked twice, encloses a floor.
        ui.type_keys("fl");
        ui.act(|s| drop(s.click("Pick walls").unwrap()));
        let edge = {
            let plan = ui.0.plans.values().next().unwrap();
            let face = plan.walls[0].faces[1];
            let other = plan.walls[1].faces[1];
            [face, other].map(|f| f.at(f.length() / 2.0))
        };
        let Some(Tool::Sketch(sketch)) = &mut ui.0.tool else {
            panic!("no sketch");
        };
        let plan = ui.0.plans.values().next().unwrap();
        for at in edge {
            let pointer = Pointer {
                at,
                reach: 50.0,
                orthogonal: false,
            };
            sketch
                .click(&ui.0.doc, plan.level(), &plan.walls, pointer)
                .unwrap();
        }
        ui.act(|s| drop(s.click("✓ Finish").unwrap()));
        let slab = ui.0.model.slabs().values().next().expect("a floor");
        let area = std::f64::consts::PI * 2900.0 * 2900.0;
        let wide = std::f64::consts::PI * 3100.0 * 3100.0;
        let near = |a: f64| (slab.area() - a).abs() < a * 1e-3;
        assert!(near(area) || near(wide), "{}", slab.area());
        assert_eq!(ui.0.doc.slab_boundary(slab.id).unwrap().loops[0].len(), 2);
    }

    #[test]
    fn area_plans_are_made_filled_and_coloured() {
        let (mut ui, _) = room();
        let (level, scheme) = (ui.0.doc.levels()[0], ui.0.doc.area_schemes()[0]);
        let kind = ViewKind::AreaPlan { level, scheme };
        // As the list in the browser would send.
        let outline = ui.0.model.footprint(&ui.0.doc, level);
        ui.0.change("Area Plan", |t| t.create_area_plan(level, scheme, &outline));
        let view = ui.0.doc.view_of(kind).unwrap();
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Plan(view))));
        assert_eq!(ui.0.active_plan(), Some(view));
        let gross = |ui: &Ui| ui.0.model.rooms().values().map(|r| r.area()).sum::<f64>();
        ui.act(|s| drop(s.click("Architecture").unwrap()));
        ui.act(|s| drop(s.click("Fill every space").unwrap()));
        let walls = ui.walls();
        let (w, h) = (walls[1].length() + 200.0, walls[0].length() + 200.0);
        assert!(
            (gross(&ui) - w * h).abs() < 1.0,
            "to the outside of the walls"
        );
        assert!(
            ui.0.doc
                .types_in(Category::Rooms)
                .iter()
                .all(|t| { ui.0.doc.instances_of(*t).is_empty() })
        );
        let by = Some(BuiltIn::Name.into());
        let _ =
            ui.0.update(Message::Properties(properties::Message::ViewColor(
                view, by,
            )));
        ui.0.select(None);
        ui.centre_of("Colour areas by");
        let groups = ui.0.doc.color_groups(view, &ui.0.model);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].0, Some(Value::Text("Area".into())));
    }

    #[test]
    fn colour_schemes_are_made_and_used() {
        use crate::color_schemes::{Field, Message as M};
        use crate::drawing::Item;
        use paramaxis_core::{Color as Tint, Hatch};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.act(|s| drop(s.click("Architecture").unwrap()));
        ui.act(|s| drop(s.click("Fill every space").unwrap()));
        let view = ui.0.front_plan().unwrap();
        let send = |ui: &mut Ui, m| {
            let _ =
                ui.0.update(Message::Review(review::Message::ColorSchemes(m)));
        };
        ui.0.select(None);
        ui.choose("Colour schemes…");
        assert_eq!(ui.0.review.page, Some(review::Page::ColorSchemes));
        ui.choose("New");
        let id = ui.0.doc.color_schemes()[0];
        let rows = |ui: &Ui| ui.0.doc.color_scheme(id).unwrap().rows.clone();
        assert_eq!(rows(&ui).len(), 1, "{}", ui.0.status());
        ui.centre_of("1 room");
        send(&mut ui, M::Typed(Field::Title, "What for".into()));
        send(&mut ui, M::Typed(Field::Color, "#ff8000".into()));
        send(&mut ui, M::Hatch(Hatch::Crossed));
        let first = rows(&ui)[0].clone();
        assert_eq!(
            (first.color.hex().as_str(), first.hatch),
            ("#FF8000", Hatch::Crossed)
        );
        // A colour that is none stops nothing else from being seen to.
        send(&mut ui, M::Typed(Field::Color, "orange".into()));
        send(&mut ui, M::Close);
        ui.centre_of("A colour is six digits, such as #A65844.");
        send(&mut ui, M::Tint(Tint::read_hex("#FF8000").unwrap()));
        send(&mut ui, M::Use(view, true));
        assert_eq!(ui.0.doc.view_scheme(view), Some(id));

        // The plan and its key are filled so on paper.
        let drawn = ui.0.plans[&view].drawing();
        let orange = iced::Color::from_rgb8(255, 128, 0);
        let is_orange = |i: &&Item| matches!(i, Item::Fill { color, .. } if *color == orange);
        assert_eq!(drawn.items.iter().filter(is_orange).count(), 2);
        let says = |what: &str| {
            let mut all = drawn.items.iter();
            all.any(|i| matches!(i, Item::Text { text, .. } if text == what))
        };
        assert!(says("What for") && says("Room"));
        assert!(drawn.items.iter().any(|i| matches!(i, Item::Hatch { .. })));

        // By size, in ranges, with one added and one taken away.
        send(&mut ui, M::By(BuiltIn::Area.into()));
        send(&mut ui, M::Ranges(true));
        assert_eq!(rows(&ui).len(), 1, "one size has no ranges");
        for (typed, count) in [("10", 2), ("5 m²", 3), ("ten", 3), ("5", 3)] {
            send(&mut ui, M::Added(typed.into()));
            send(&mut ui, M::AddRange);
            assert_eq!(rows(&ui).len(), count, "{typed}");
        }
        assert_eq!(rows(&ui)[1].value, Some(Value::Area(5.0e6)));
        send(&mut ui, M::Row(1));
        ui.centre_of("5 m² to 10 m²");
        send(&mut ui, M::Typed(Field::Start, "7.5".into()));
        send(&mut ui, M::Enter);
        ui.centre_of("Less than 7.5 m²");
        send(&mut ui, M::Row(0));
        send(&mut ui, M::Remove);
        ui.centre_of("Less than 10 m²");
        // In a list, they are put in another order.
        send(&mut ui, M::Duplicate);
        assert_eq!(ui.0.doc.color_schemes().len(), 2);
        send(&mut ui, M::Delete);
        assert_eq!(ui.0.doc.color_schemes(), [id]);
        send(&mut ui, M::Close);
        assert!(ui.0.review.page.is_none());
    }

    #[test]
    fn ducts_are_drawn_joined_and_traced() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.act(|s| drop(s.click("Systems").unwrap()));
        ui.act(|s| drop(s.click("Duct").unwrap()));
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.click(Point::new(500.0, 381.0));
        ui.click(Point::new(800.0, 381.0));
        ui.click(Point::new(800.0, 581.0));
        assert_eq!(of(&ui, Category::Ducts).len(), 2, "{}", ui.0.status());
        // A change of height on the way makes a riser.
        ui.enter("BaseOffset", "3200");
        ui.click(Point::new(600.0, 581.0));
        assert_eq!(of(&ui, Category::Ducts).len(), 4);
        ui.named(key::Named::Escape);
        // A branch off the first one comes down to its height by itself.
        ui.click(Point::new(650.0, 381.0));
        ui.click(Point::new(650.0, 281.0));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        let ducts = of(&ui, Category::Ducts);
        assert_eq!(ducts.len(), 5);
        let start = ui.0.doc.parameter(ducts[4], BuiltIn::StartOffset).unwrap();
        assert_eq!(start.value, Some(Value::Length(2700.0)));
        let fittings = ui.0.doc.fittings(&ui.0.model);
        assert_eq!(fittings.len(), 4, "{fittings:?}");

        ui.click(Point::new(800.0, 481.0));
        assert_eq!(ui.selected(), 1);
        ui.0.tab = Tab::Systems;
        ui.act(|s| drop(s.click("Select connected").unwrap()));
        assert_eq!(ui.selected(), 5, "{}", ui.0.status());
        let ret = ui.0.doc.systems()[1];
        let message = properties::Message::Chose(BuiltIn::System.into(), Value::Element(Some(ret)));
        let _ = ui.0.update(Message::Properties(message));
        assert!(ducts.iter().all(|d| ui.0.doc.system_of(*d) == Some(ret)));
    }

    #[test]
    fn ground_has_areas_of_materials_and_labelled_contours() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.act(|s| drop(s.click("Massing & Site").unwrap()));
        ui.act(|s| drop(s.click("Ground").unwrap()));
        for (x, y) in [
            (400.0, 331.0),
            (900.0, 331.0),
            (900.0, 781.0),
            (400.0, 781.0),
        ] {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        ui.act(|s| drop(s.click("Spot height").unwrap()));
        ui.enter("site height", "2000");
        ui.click(Point::new(650.0, 556.0));
        ui.named(key::Named::Escape);

        // An area drawn on the ground is part of it.
        ui.act(|s| drop(s.click("Ground area").unwrap()));
        for (x, y) in [(450.0, 381.0), (600.0, 381.0), (600.0, 481.0)] {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        let areas = of(&ui, Category::GroundAreas);
        assert_eq!(areas.len(), 1, "{}", ui.0.status());
        let paving = ui.0.doc.materials()[0];
        ui.0.select(Some(areas[0]));
        let message = properties::Message::Chose(
            BuiltIn::GroundMaterial.into(),
            Value::Material(Some(paving)),
        );
        let _ = ui.0.update(Message::Properties(message));
        let color = ui.0.doc.material(paving).unwrap().coat.color;
        let shape = &ui.0.model.components()[&areas[0]];
        assert!(!shape.prisms.is_empty());
        assert!(shape.prisms.iter().all(|p| p.color == color));
        ui.0.select(None);
        // Not on any ground, it is not made.
        ui.act(|s| drop(s.click("Ground area").unwrap()));
        for (x, y) in [(100.0, 331.0), (200.0, 331.0), (200.0, 431.0)] {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        assert!(
            ui.0.status().contains("on some ground"),
            "{}",
            ui.0.status()
        );
        assert_eq!(of(&ui, Category::GroundAreas).len(), 1);
        ui.named(key::Named::Escape);

        // A line across the contours says their heights.
        ui.act(|s| drop(s.click("Label contours").unwrap()));
        ui.click(Point::new(420.0, 556.0));
        ui.click(Point::new(640.0, 556.0));
        let labels = of(&ui, Category::ContourLabels);
        assert_eq!(labels.len(), 1, "{}", ui.0.status());
        let said = ui.0.doc.contour_labels(labels[0]);
        assert!(said.len() >= 2, "{said:?}");
        let plan = ui.0.front_plan().unwrap();
        let drawing = ui.0.plans[&plan].drawing();
        let words: Vec<_> = drawing
            .items
            .iter()
            .filter_map(|i| match i {
                crate::drawing::Item::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        for (_, _, z) in &said {
            let text = format!("{}", z.round());
            assert!(words.contains(&text), "{text} {words:?}");
        }
        let layers: Vec<_> = drawing.layers().collect();
        assert!(layers.contains(&"Contour Labels") && layers.contains(&"Ground Areas"));
    }

    #[test]
    fn a_site_is_drawn_and_walked() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.act(|s| drop(s.click("Massing & Site").unwrap()));
        ui.act(|s| drop(s.click("Ground").unwrap()));
        for (x, y) in [
            (400.0, 331.0),
            (900.0, 331.0),
            (900.0, 781.0),
            (400.0, 781.0),
        ] {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        let ground = of(&ui, Category::Topography);
        assert_eq!(ground.len(), 1, "{}", ui.0.status());
        let flat = ui.0.view.scene.len();
        assert!(flat > 0);

        ui.act(|s| drop(s.click("Spot height").unwrap()));
        ui.enter("site height", "1200");
        ui.click(Point::new(650.0, 531.0));
        let model = &ui.0.model.components()[&ground[0]];
        assert!(
            (model.extent().1 - 1200.0).abs() < 1.0,
            "{:?}",
            model.extent()
        );
        assert!(!model.symbol.is_empty(), "it has contours");
        ui.click(Point::new(380.0, 531.0));
        assert!(ui.0.status().contains("no ground"), "{}", ui.0.status());

        ui.act(|s| drop(s.click("Property line").unwrap()));
        for (x, y) in [(380.0, 311.0), (920.0, 311.0), (920.0, 801.0)] {
            ui.click(Point::new(x, y));
        }
        // Back to the start closes it as well.
        ui.click(Point::new(380.0, 311.0));
        assert_eq!(of(&ui, Category::PropertyLines).len(), 1);

        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Path of travel").unwrap()));
        ui.click(Point::new(500.0, 481.0));
        ui.click(Point::new(800.0, 681.0));
        assert_eq!(
            of(&ui, Category::PathsOfTravel).len(),
            1,
            "{}",
            ui.0.status()
        );
        ui.named(key::Named::Escape);

        // Comparing needs two pieces of ground.
        let survey = "0,0,0\n30,0,1\n30,30,2\n0,30,1\n15,15,3";
        ui.0.place_survey(survey);
        assert!(ui.0.status().contains("5 places"), "{}", ui.0.status());
        ui.0.set_selection(of(&ui, Category::Topography).into_iter().collect());
        ui.act(|s| drop(s.click("Massing & Site").unwrap()));
        ui.act(|s| drop(s.click("Cut and fill").unwrap()));
        assert!(ui.0.status().contains("fill"), "{}", ui.0.status());
        // One from the national grid is brought near.
        ui.0.place_survey("500000 200000 80\n500030 200000 81\n500030 200030 82");
        assert!(
            ui.0.status().contains("500000.00 east"),
            "{}",
            ui.0.status()
        );
        let last = *of(&ui, Category::Topography).last().unwrap();
        let near = |p: &paramaxis_core::Point2| p.x <= 30_001.0 && p.y <= 30_001.0;
        assert!(ui.0.doc.terrain_outline(last).unwrap().iter().all(near));
    }

    #[test]
    fn a_mass_becomes_a_building() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.act(|s| drop(s.click("Massing & Site").unwrap()));
        ui.act(|s| drop(s.click("Mass").unwrap()));
        ui.enter("site height", "6000");
        for (x, y) in [
            (450.0, 331.0),
            (800.0, 331.0),
            (800.0, 681.0),
            (450.0, 681.0),
        ] {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        ui.named(key::Named::Escape);
        // Picked by its edge, as what is under it has to be in reach.
        ui.click(Point::new(800.0, 481.0));
        assert_eq!(ui.selected(), 1, "{}", ui.0.status());
        ui.0.tab = Tab::Site;
        ui.act(|s| drop(s.click("Floors from mass").unwrap()));
        assert!(ui.0.status().contains("Made 2 floors"), "{}", ui.0.status());
        ui.act(|s| drop(s.click("Roof").unwrap()));
        ui.act(|s| drop(s.click("Walls").unwrap()));
        assert_eq!(ui.0.model.walls().len(), 4);
        assert_eq!(ui.0.model.slabs().len(), 3);
        assert_eq!(ui.0.model.components().len(), 1);
        ui.act(|s| drop(s.click("Hide masses").unwrap()));
        assert!(ui.0.model.components().is_empty());
        ui.act(|s| drop(s.click("Show masses").unwrap()));
        assert_eq!(ui.0.model.components().len(), 1);
    }

    #[test]
    fn property_lines_come_from_bearings() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.act(|s| drop(s.click("Massing & Site").unwrap()));
        ui.act(|s| drop(s.click("From bearings…").unwrap()));
        use crate::bearings::Message as B;
        let table = |ui: &mut Ui, message| {
            let _ =
                ui.0.update(Message::Review(review::Message::Bearings(message)));
        };
        // East 30 m, south 20 m, then west 30 m: the last side is added to close it.
        ui.enter("distance 1", "30");
        ui.enter("bearing 1", "90");
        let rows = [
            (1, "distance 2", "20", "bearing 2", "0", false, true),
            (2, "distance 3", "30", "bearing 3", "90", true, false),
        ];
        for (row, distance_id, distance, bearing_id, bearing, north, east) in rows {
            table(&mut ui, B::Insert);
            ui.enter(distance_id, distance);
            ui.enter(bearing_id, bearing);
            table(&mut ui, B::North(row, north));
            table(&mut ui, B::East(row, east));
        }
        assert!(ui.0.review.bearings.closure().ends_with("20 m"));
        ui.act(|s| drop(s.click("Add line to close").unwrap()));
        ui.act(|s| drop(s.find("From last to first point: Closed").unwrap()));
        // A row that makes no sense is named.
        table(&mut ui, B::Insert);
        ui.enter("distance 5", "nonsense");
        ui.act(|s| drop(s.click("Draw it").unwrap()));
        assert!(ui.0.status().contains("row 5"), "{}", ui.0.status());
        table(&mut ui, B::Delete);
        ui.act(|s| drop(s.click("Draw it").unwrap()));
        assert!(ui.0.status().contains("within 0 mm"), "{}", ui.0.status());
        assert!(ui.0.review.page.is_none());
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let kinds = ui.0.doc.types_in(category).into_iter();
            kinds.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        let line = *of(&ui, Category::PropertyLines).last().unwrap();
        let area = |ui: &Ui| match ui.0.doc.parameter(line, BuiltIn::Area).unwrap().value {
            Some(Value::Area(area)) => area,
            other => panic!("{other:?}"),
        };
        assert!((area(&ui) - 6e8).abs() < 1.0);

        // Selected, it opens in the table again, and its first side becomes an arc.
        ui.0.set_selection([line].into());
        ui.act(|s| drop(s.click("Modify | Property Lines").unwrap()));
        ui.act(|s| drop(s.click("Distances and bearings…").unwrap()));
        assert_eq!(ui.0.review.bearings.rows.len(), 4);
        assert_eq!(ui.0.review.bearings.rows[1].angle, "0°00'00\"");
        table(&mut ui, B::Arc(0, true));
        ui.enter("radius 1", "20");
        table(&mut ui, B::Left(0, true));
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert!(ui.0.review.page.is_none(), "{}", ui.0.status());
        assert_eq!(of(&ui, Category::PropertyLines).len(), 1, "the same one");
        // Turning left as it goes east along the north side, it bows in, by a
        // segment of 141 m²; turning right, it bows out by as much.
        assert!((area(&ui) - 4.592e8).abs() < 2e6, "{}", area(&ui));
        ui.0.set_selection([line].into());
        ui.act(|s| drop(s.click("Distances and bearings…").unwrap()));
        assert!(ui.0.review.bearings.rows[0].arc && ui.0.review.bearings.rows[0].left);
        table(&mut ui, B::Left(0, false));
        ui.act(|s| drop(s.click("OK").unwrap()));
        assert!((area(&ui) - 7.408e8).abs() < 2e6, "{}", area(&ui));
        ui.0.travel(history::Message::Undo(1));
        ui.0.travel(history::Message::Undo(1));
        assert!((area(&ui) - 6e8).abs() < 1.0);
    }

    #[test]
    fn clashes_and_loose_ends_are_listed_and_shown() {
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let level = ui.0.doc.levels()[0];
        let kind = ui.0.doc.types_in(Category::Ducts)[0];
        let system = ui.0.doc.systems_for(RunKind::Duct)[0];
        let wall = ui.0.model.walls().values().next().unwrap().geometry;
        let middle = wall.centerline.at(wall.length() / 2.0);
        let (dx, dy) = wall.centerline.direction_at(0.0);
        let side = |by: f64| {
            let at = paramaxis_core::Point2::new(middle.x - dy * by, middle.y + dx * by);
            (at, 2000.0)
        };
        ui.0.change("Duct", |t| {
            t.create_run(
                kind,
                level,
                system,
                [side(-300.0), side(300.0)],
                [200.0, 200.0],
            )
        });
        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Clashes…").unwrap()));
        ui.act(|s| drop(s.click("Look for clashes").unwrap()));
        let found = ui.0.review.clashes.clone().unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        let page = review::report(&ui.0.doc, "A <b>", "now", &found);
        assert!(page.contains("Ducts and Walls") && page.contains("A &lt;b&gt;"));
        ui.act(|s| drop(s.click("Show").unwrap()));
        assert!(ui.0.review.page.is_none());
        assert_eq!(*ui.0.view.selected, BTreeSet::from(found[0].pair));
        ui.0.tab = Tab::Analyse;
        ui.act(|s| drop(s.click("Services…").unwrap()));
        assert_eq!(ui.0.review.faults.len(), 1);
        ui.named(key::Named::Escape);
        assert!(ui.0.review.page.is_none());
    }

    #[test]
    fn flow_is_worked_out_and_put_on_runs() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let level = ui.0.doc.levels()[0];
        let at = paramaxis_core::Point2::new;
        ui.0.change("Air", |t| {
            for (name, x, z) in [
                ("Air Handling Unit", 0.0, 0.0),
                ("Ceiling Diffuser", 6000.0, 700.0),
            ] {
                let entry = library::LIBRARY.iter().find(|e| e.name == name).unwrap();
                let family = t.load_family_file(entry.file)?;
                let kind = t.types_of(family)[0];
                t.place_component(kind, level, z, at(x, 0.0))?;
            }
            let kind = t.types_in(Category::Ducts)[0];
            let system = t.systems_for(RunKind::Duct)[0];
            let ends = [(at(1200.0, 0.0), 800.0), (at(6000.0, 0.0), 800.0)];
            t.create_run(kind, level, system, ends, [200.0, 200.0])
        });
        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Flow and pressure…").unwrap()));
        let flows = ui.0.review.flows.clone();
        assert_eq!((flows.len(), flows[0].problem), (1, None));
        let page = review::flow_report(&ui.0.doc, "Hall", "now", &flows);
        assert!(
            page.contains("Supply Air from") && page.contains("60.00 L/s"),
            "{page}"
        );
        ui.act(|s| drop(s.click("Put flows on runs").unwrap()));
        assert!(ui.0.status().contains("1 runs"), "{}", ui.0.status());
        let duct = ui.0.doc.instances_of(ui.0.doc.types_in(Category::Ducts)[0])[0];
        let velocity = ui.0.doc.parameter(duct, BuiltIn::Velocity).unwrap();
        assert_eq!(velocity.value, Some(Value::Number(1.5)));
        ui.act(|s| drop(s.click("Flow and pressure…").unwrap()));
        ui.act(|s| drop(s.click("Show the way").unwrap()));
        assert_eq!(ui.selected(), 2);
        ui.0.tab = Tab::Analyse;
        ui.act(|s| drop(s.click("Panels…").unwrap()));
        ui.act(|s| drop(s.click("Done").unwrap()));
        assert!(ui.0.review.page.is_none());
    }

    #[test]
    fn a_frame_is_loaded_and_worked_out() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let levels = ui.0.doc.levels();
        let at = paramaxis_core::Point2::new;
        let mut beam = None;
        ui.0.change("Frame", |t| {
            let column = t.types_in(Category::StructuralColumns)[0];
            let top = TopConstraint::Level {
                level: levels[1],
                offset: 0.0,
            };
            for x in [0.0, 6000.0] {
                t.create_post(column, levels[0], top, at(x, 0.0), 0.0)?;
            }
            let kind = t.types_in(Category::StructuralFraming)[0];
            let line = paramaxis_core::Line2::new(at(0.0, 0.0), at(6000.0, 0.0));
            beam = Some(t.create_beam(kind, levels[1], line, [0.0; 2])?);
            Ok(())
        });
        ui.0.set_selection(beam.into_iter().collect());
        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Structure…").unwrap()));
        ui.enter("force", "10");
        ui.act(|s| drop(s.click("Load selection").unwrap()));
        assert_eq!(ui.0.doc.loads().len(), 1, "{}", ui.0.status());
        ui.enter("combination", "Snow");
        ui.choose("Add as load case");
        assert_eq!(ui.0.doc.load_cases().len(), 4, "{}", ui.0.status());
        ui.enter("combination", "Only live");
        ui.enter("factors", "2 Live");
        assert_eq!(ui.0.doc.combinations().len(), 4, "{}", ui.0.status());
        ui.act(|s| drop(s.click("Work out").unwrap()));
        let analysis = ui.0.review.frame.analysis.clone().unwrap();
        assert!(analysis.unsound.is_empty());
        let last = analysis.results.last().unwrap();
        let found = last
            .members
            .iter()
            .find(|m| Some(m.element) == beam)
            .unwrap();
        assert!((found.moment - 90.0).abs() < 1e-3, "{found:?}");
        let page = review::frame_report(
            &ui.0.doc,
            "Hall",
            "now",
            (&Default::default(), &Default::default()),
            &analysis,
        );
        assert!(page.contains("Only live: 2 Live") && page.contains("engineer must confirm"));
        // It says so before anything else, and so does the dialog.
        let first = page.find("Indicative only: this is not a structural design");
        assert!(first.is_some_and(|at| at < page.find("<table").unwrap()));
        ui.act(|s| drop(s.find(paramaxis_core::indicative::STRUCTURE).unwrap()));
        assert!(page.contains("% buckling"), "{page}");
        ui.act(|s| drop(s.click("Remove").unwrap()));
        assert!(ui.0.doc.loads().is_empty() && ui.0.review.frame.analysis.is_none());
    }

    #[test]
    fn rooms_have_heating_and_cooling() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.act(|s| drop(s.click("Architecture").unwrap()));
        ui.act(|s| drop(s.click("Fill every space").unwrap()));
        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Heating and cooling…").unwrap()));
        let loads = ui.0.review.loads.clone();
        assert_eq!(loads.len(), 1, "{}", ui.0.status());
        assert!(loads[0].walls > 0.0 && loads[0].heating() > 0.0);
        ui.enter("Winter outside, °C", "-27");
        let colder = ui.0.review.loads[0].heating();
        assert!((colder / loads[0].heating() - 2.0).abs() < 1e-9);
        ui.enter("Winter outside, °C", "cold");
        assert!(ui.0.review.loads.is_empty());
        assert!(ui.0.status().contains("cold"), "{}", ui.0.status());
        ui.enter("Winter outside, °C", "-3");
        let climate = ui.0.review.climate().unwrap();
        let page = review::load_report(&ui.0.doc, "Hut", "now", &climate, &ui.0.review.loads);
        assert!(page.contains("Heating (W)") && page.contains("steady-state"));
        assert!(page.contains("class=\"indicative\"><b>Indicative only"));
        ui.act(|s| drop(s.find(paramaxis_core::indicative::LOADS).unwrap()));
        ui.act(|s| drop(s.click("Show").unwrap()));
        assert_eq!(ui.selected(), 1);
    }

    #[test]
    fn reference_planes_are_drawn_from_the_ribbon() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.choose("Ref plane");
        ui.click(Point::new(a.x, a.y + 60.0));
        ui.click(Point::new(b.x, a.y + 60.0));
        let planes = ui.0.doc.reference_planes();
        assert_eq!(planes.len(), 1, "{}", ui.0.status());
        let (id, line) = planes[0];
        // It is seen end on from the sides, and not from the front.
        let source = Source::Facing(Facing::East);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        ui.0.run(Command::Select);
        ui.0.select(Some(id));
        assert_eq!(ui.selected(), 1);
        let _ = ui.centre_of("Plane 1");
        // Ceiling plans and prints: shown in one and left out of the other.
        let view = ui.0.doc.views()[0].0;
        assert!(ui.0.plans[&view].shows(id));
        let printed = format!("{:?}", ui.0.plans[&view].drawing());
        assert!(!printed.contains("Plane 1"), "{line:?}");
    }

    /// Gives the usual wall three layers.
    fn layer_walls(ui: &mut Ui) {
        use paramaxis_core::{Layer, LayerFunction as F, WallStructure};
        let kind = ui.0.doc.default_wall_type();
        ui.0.change("Layers", |t| {
            let [a, b, c] = [
                (F::Finish, 100.0),
                (F::ThermalAir, 60.0),
                (F::Structure, 140.0),
            ]
            .map(|(function, thickness)| Layer::new(function, thickness));
            t.set_structure(kind, WallStructure::new(vec![a, b], vec![c], vec![])?)
        });
    }

    #[test]
    fn walls_are_taken_apart_and_divided() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        layer_walls(&mut ui);
        let view = ui.0.doc.views()[0].0;
        let wall = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(wall);
        let host = *ui.0.view.selected.first().expect("a wall is there");
        let whole = ui.0.view.scene.len();
        ui.choose("Create parts");
        let parts = ui.0.doc.parts_of(host);
        assert_eq!((parts.len(), ui.selected()), (3, 3), "{}", ui.0.status());
        assert!(ui.0.plans[&view].shows(parts[0]));
        let edges = ui.0.plans[&view].layers.iter();
        assert!(edges.filter(|(id, _)| *id == parts[1]).count() >= 4);
        // The host is only there for its openings.
        assert_eq!(ui.0.view.scene.len(), whole + 2);

        // Divided by a line drawn across it.
        ui.choose("Divide parts");
        ui.click(Point::new(wall.x, wall.y - 60.0));
        ui.click(Point::new(wall.x, wall.y + 60.0));
        assert_eq!(ui.0.doc.parts_of(host).len(), 6, "{}", ui.0.status());
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);

        // Clicking picks a part, and one can be left out and put back.
        ui.click(Point::new(wall.x - 20.0, wall.y));
        let picked = *ui.0.view.selected.first().expect("a part is there");
        assert_eq!(ui.0.doc.category(picked), Ok(Category::Parts));
        ui.choose("Exclude parts");
        assert!(ui.0.doc.is_excluded(picked));
        assert!(!ui.0.plans[&view].shows(picked));
        ui.0.run(Command::RestoreParts);
        assert!(!ui.0.doc.is_excluded(picked) && ui.0.plans[&view].shows(picked));

        // Hiding parts shows the whole again.
        let hidden = BTreeSet::from([Category::Parts]);
        ui.0.change("Hide", |t| t.set_hidden_on(None, hidden));
        assert_eq!(ui.0.view.scene.len(), whole);
        ui.0.change("Show", |t| t.set_hidden_on(None, BTreeSet::new()));
        // So does deleting any of them.
        ui.0.select(Some(picked));
        ui.0.run(Command::Delete);
        assert!(!ui.0.doc.has_parts());
        assert_eq!(ui.0.view.scene.len(), whole);
        assert!(ui.0.plans[&view].shows(host));
    }

    #[test]
    fn scans_are_linked_and_drawn_over() {
        use paramaxis_core::Point2;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let name = format!("paramaxis-scan-{}.xyz", std::process::id());
        let file = std::env::temp_dir().join(name);
        // A wall 2 m long at x = 20 m, with a point every 50 mm.
        let mut text = String::new();
        for i in 0..=40 {
            for j in 0..=60 {
                text += &format!("20 {} {}\n", f64::from(i) * 0.05, f64::from(j) * 0.05);
            }
        }
        std::fs::write(&file, text).unwrap();
        let linked = review::Message::Linked(Some(file.clone()));
        let _ = ui.0.update(Message::Review(linked));
        assert!(ui.0.status().contains("Reading"), "{}", ui.0.status());
        let (id, path) = {
            let links = ui.0.doc.links();
            (links[0].0, links[0].1.to_string())
        };
        assert_eq!(ui.0.doc.category(id), Ok(Category::PointClouds));
        // As the task that was started would.
        let cloud = paramaxis_exchange::read_cloud(&file).map(Arc::new);
        std::fs::remove_file(&file).unwrap();
        let _ = ui.0.update(Message::Scan(path.clone(), cloud));
        assert!(ui.0.status().contains("2501 points"), "{}", ui.0.status());
        let view = ui.0.doc.views()[0].0;
        assert!(ui.0.plans[&view].shows(id));

        // The wall tool ends on it.
        ui.0.run(Command::Wall);
        ui.0.run(Command::Snap(SnapOverride::Only(SnapKind::Scanned)));
        let pointer = Pointer {
            at: Point2::new(20_030.0, 1010.0),
            reach: 60.0,
            orthogonal: false,
        };
        let (level, walls) = (ui.0.doc.levels()[0], ui.0.plans[&view].walls.clone());
        let Some(Tool::Wall(tool)) = &mut ui.0.tool else {
            panic!("no wall tool");
        };
        tool.pointer(&mut ui.0.doc, level, &walls, pointer);
        let snap = tool.snap().unwrap();
        assert_eq!(snap.kind, SnapKind::Scanned);
        assert_eq!(snap.point, Point2::new(20_000.0, 1000.0));
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);

        // Hidden like anything else, and moved.
        let hidden = BTreeSet::from([Category::PointClouds]);
        ui.0.change("Hide", |t| t.set_hidden_on(None, hidden));
        assert!(ui.0.view.scene.len() < ui.0.scene.len());
        ui.0.open_review(review::Page::Links);
        let _ = ui.centre_of("2501 points");
        // One that has gone says so.
        let _ =
            ui.0.update(Message::Scan(path, Err("it is not there any more".into())));
        assert!(ui.0.status().contains("not there"));
    }

    #[test]
    fn energy_models_are_made_and_deleted() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.choose("Architecture");
        ui.choose("Fill every space");
        ui.choose("Analyse");
        ui.choose("Energy model…");
        assert!(ui.0.review.year.is_none());
        ui.enter("Latitude, °", "95");
        assert!(ui.0.status().contains("latitude"), "{}", ui.0.status());
        ui.enter("Latitude, °", "55");
        let (model, year) = ui.0.review.year.clone().unwrap();
        assert!(ui.0.doc.energy().created && ui.0.doc.energy().latitude == 55.0);
        assert_eq!(model.spaces.len(), 1);
        assert!(year.heating() > 0.0);
        ui.enter("Outside each month, °C", "1 2 3");
        assert!(ui.0.status().contains("twelve"), "{}", ui.0.status());
        ui.enter("Outside each month, °C", &["-5"; 12].join(" "));
        let colder = ui.0.review.year.clone().unwrap();
        assert!(colder.1.heating() > year.heating());
        let settings = ui.0.doc.energy();
        let page = review::energy_report(&ui.0.doc, "Hut", "now", &settings, &colder);
        assert!(page.contains("ISO 13790") && page.contains("Dec"));
        assert!(page.contains(paramaxis_core::indicative::ENERGY));

        // The same climate as the heat loads, which are saved too.
        ui.0.open_review(review::Page::Loads);
        ui.enter("Winter inside, °C", "25");
        assert_eq!(ui.0.doc.energy().climate.winter_inside, 25.0);
        ui.0.open_review(review::Page::Energy);
        assert!(ui.0.review.year.as_ref().unwrap().1.heating() > colder.1.heating());
        ui.choose("Delete model");
        assert!(ui.0.review.year.is_none() && !ui.0.doc.energy().created);
        assert_eq!(ui.0.doc.energy().latitude, 55.0);
        // Exporting needs one.
        ui.0.review.page = None;
        let _ =
            ui.0.update(Message::Exchange(exchange::Message::ExportGbxml));
        assert_eq!(ui.0.review.page, Some(review::Page::Energy));
    }

    #[test]
    fn devices_are_put_on_circuits() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let level = ui.0.doc.levels()[0];
        let mut made = vec![];
        ui.0.change("Place", |t| {
            for (i, name) in ["Distribution Board", "Downlight", "Downlight"]
                .iter()
                .enumerate()
            {
                let entry = library::LIBRARY.iter().find(|e| e.name == *name).unwrap();
                let family = t.load_family_file(entry.file)?;
                let kind = t.types_of(family)[0];
                let at = paramaxis_core::Point2::new(2000.0 * i as f64, 0.0);
                made.push(t.place_component(kind, level, 0.0, at)?);
            }
            Ok(())
        });
        ui.act(|s| drop(s.click("Systems").unwrap()));
        ui.0.set_selection(made[1..].iter().copied().collect());
        ui.act(|s| drop(s.click("Circuit").unwrap()));
        assert!(
            ui.0.status().contains("distribution board"),
            "{}",
            ui.0.status()
        );
        ui.0.set_selection(made.iter().copied().collect());
        ui.act(|s| drop(s.click("Circuit").unwrap()));
        assert_eq!(ui.0.status(), "Made a circuit of 2 devices.");
        ui.0.select(Some(made[0]));
        ui.centre_of("Circuit 1: 2 devices, 24 VA, 0.1 of 6 A");
        let plan = ui.0.plans.values().next().unwrap();
        assert!(
            made.iter().all(|id| plan.shows(*id)),
            "lights show in plan too"
        );
        // No columns yet, so the column schedule says so.
        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Column schedule…").unwrap()));
        ui.centre_of("There are no structural columns yet.");
        let _ = ui.0.update(Message::Review(review::Message::Close));
        // Its panel schedule is a schedule like any other, that opens.
        ui.act(|s| drop(s.click("Analyse").unwrap()));
        ui.act(|s| drop(s.click("Panel schedule").unwrap()));
        let schedule = *ui.0.doc.schedules().last().unwrap();
        let name = ui.0.doc.name(schedule).unwrap().to_string();
        assert!(
            name.starts_with("Panel Schedule - "),
            "{name} {}",
            ui.0.status()
        );
        assert!(ui.0.dock.is_open(Panel::Schedule(schedule)));
        ui.centre_of("Load Name");
        ui.centre_of("2 × Downlight");
    }

    #[test]
    fn a_frame_is_set_out_from_grids_and_drawn() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let p = paramaxis_core::Point2::new;
        let grid = paramaxis_core::Line2::new;
        ui.0.change("Grids", |t| {
            for x in [0.0, 6000.0] {
                t.create_grid(None, grid(p(x, -1000.0), p(x, 6000.0)))?;
            }
            for y in [0.0, 5000.0] {
                t.create_grid(None, grid(p(-1000.0, y), p(7000.0, y)))?;
            }
            Ok(())
        });
        ui.act(|s| drop(s.click("Structure").unwrap()));
        let grids: BTreeSet<_> = ui.0.doc.grids().into_iter().map(|(id, _)| id).collect();
        ui.0.set_selection(grids);
        ui.act(|s| drop(s.click("Columns at grids").unwrap()));
        assert_eq!(ui.0.status(), "Added 4.");
        // They are drawn in the column schedule, by where they stand.
        let places: Vec<_> =
            ui.0.doc
                .column_schedule()
                .into_iter()
                .map(|b| b.location)
                .collect();
        assert_eq!(places.len(), 4);
        assert!(places.iter().all(|p| p.contains('-')), "{places:?}");
        ui.choose("Analyse");
        ui.act(|s| drop(s.click("Column schedule…").unwrap()));
        ui.centre_of("4 columns at 4 places.");
        let _ = ui.0.update(Message::Review(review::Message::Close));
        ui.act(|s| drop(s.click("Structure").unwrap()));
        ui.act(|s| drop(s.click("Beams on grids").unwrap()));
        assert_eq!(ui.0.status(), "Added 4.");
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };

        // A bay is filled with one click, its beams turned by Space.
        let view = *ui.0.plans.keys().next().unwrap();
        ui.named(key::Named::Escape);
        let middle = Point::new(700.0, 501.0);
        ui.act(|s| drop(s.click("Beam system").unwrap()));
        ui.enter("Distance", "600");
        ui.click(middle);
        let system = of(&ui, Category::BeamSystems)[0];
        let count = |ui: &Ui, id| ui.0.doc.parameter(id, BuiltIn::Quantity).unwrap().value;
        assert_eq!(count(&ui, system), Some(Value::Integer(8)));

        // Beams are drawn between two clicks.
        ui.type_keys("bm");
        ui.click(Point::new(600.0, 281.0));
        ui.click(Point::new(800.0, 281.0));
        assert_eq!(
            of(&ui, Category::StructuralFraming).len(),
            5,
            "{}",
            ui.0.status()
        );
        ui.named(key::Named::Escape);

        let frame = of(&ui, Category::StructuralFraming);
        let frame = frame
            .into_iter()
            .chain(of(&ui, Category::StructuralColumns));
        let frame: BTreeSet<_> = frame.collect();
        ui.0.set_selection(frame);
        ui.act(|s| drop(s.click("Connections").unwrap()));
        assert_eq!(ui.0.status(), "Added 14.");
        // Steel takes no bars, and says so.
        ui.act(|s| drop(s.click("Rebar").unwrap()));
        assert!(ui.0.status().contains("concrete"), "{}", ui.0.status());
        assert!(ui.0.plans[&view].shows(system));
    }

    #[test]
    fn walls_are_given_footings_and_bars() {
        let (mut ui, _) = room();
        ui.act(|s| drop(s.click("Structure").unwrap()));
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls.clone());
        ui.act(|s| drop(s.click("Wall footings").unwrap()));
        assert_eq!(ui.0.status(), "Added 4.");
        ui.act(|s| drop(s.click("Wall footings").unwrap()));
        assert!(
            ui.0.status().contains("has one already"),
            "{}",
            ui.0.status()
        );
        ui.act(|s| drop(s.click("Rebar").unwrap()));
        assert_eq!(ui.0.status(), "Added 4.");
        assert_eq!(ui.0.model.components().len(), 8);
        ui.0.run(Command::Delete);
        assert!(ui.0.model.components().is_empty());
    }

    #[test]
    fn projects_have_parameters_of_their_own() {
        use crate::project_parameters::Message as M;
        use paramaxis_core::{ParameterId, Value};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let wall = *ui.0.model.walls().keys().next().unwrap();
        ui.0.run(Command::Review(review::Page::Parameters));
        ui.enter("Parameter name", "Zone");
        // It has to be for something.
        assert!(ui.0.doc.project_parameters().is_empty());
        ui.enter("Find a category", "walls");
        ui.choose("Walls");
        ui.choose("Add");
        let [id] = ui.0.doc.project_parameters()[..] else {
            panic!("{}", ui.0.status());
        };
        assert_eq!(ui.0.doc.name(id), Ok("Zone"));
        let of = ParameterId::User(id);
        ui.0.change("Edit", |t| {
            t.set_parameter(wall, of, Value::Text("A".into()))
        });
        ui.enter("Parameter name", "Fire zone");
        ui.enter("Shown beside it in Properties", " As on the fire plan ");
        ui.choose("Keep changes");
        assert_eq!(ui.0.doc.about_parameter(of), Some("As on the fire plan"));
        // It is under the same heading as those that were there.
        let parameters = ui.0.doc.parameters(wall).unwrap();
        let listed = properties::by_group(&parameters);
        assert_eq!(listed.len(), parameters.len());
        let mut headings: Vec<_> = listed.iter().map(|p| p.group).collect();
        headings.dedup();
        let different: BTreeSet<_> = headings.iter().map(|g| g.name()).collect();
        assert_eq!(headings.len(), different.len());
        let zone = ui.0.doc.parameter(wall, of).unwrap();
        assert_eq!(
            (zone.name.as_str(), zone.value),
            ("Fire zone", Some(Value::Text("A".into())))
        );
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Parameters(m)));
        };
        send(&mut ui, M::Delete);
        assert!(ui.0.doc.project_parameters().is_empty());
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(ui.0.doc.project_parameters(), [id]);
    }

    #[test]
    fn projects_share_parameters_through_a_file() {
        use crate::project_parameters::Message as M;
        let path = std::env::temp_dir().join(format!("paramaxis-{}.txt", std::process::id()));
        std::fs::write(&path, paramaxis_exchange::no_definitions()).unwrap();
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Parameters(m)));
        };
        let shared = |ui: &Ui| {
            let [id] = ui.0.doc.project_parameters()[..] else {
                panic!("{}", ui.0.status());
            };
            ui.0.doc.project_parameter(id).unwrap()
        };
        // One project puts a parameter in the file.
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Review(review::Page::Parameters));
        send(&mut ui, M::Found(Ok(Some(path.clone()))));
        ui.choose("This project");
        ui.enter("Parameter name", "Zone");
        ui.enter("Find a category", "walls");
        ui.choose("Walls");
        ui.choose("Add");
        ui.choose("Put in shared file");
        let ours = shared(&ui);
        assert!(ours.shared.is_some(), "{}", ui.0.status());
        // Another, where there is none of that name, takes it from there.
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Review(review::Page::Parameters));
        ui.choose("Shared file");
        send(&mut ui, M::Found(Ok(Some(path.clone()))));
        ui.choose("Zone");
        ui.enter("Find a category", "walls");
        ui.choose("Walls");
        ui.choose("Add");
        assert_eq!(shared(&ui), ours);
        // A third has its own already, which becomes the same one.
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Review(review::Page::Parameters));
        send(&mut ui, M::Found(Ok(Some(path.clone()))));
        ui.choose("This project");
        ui.enter("Parameter name", "Zone");
        ui.enter("Find a category", "walls");
        ui.choose("Walls");
        ui.choose("Add");
        ui.choose("Put in shared file");
        assert_eq!(shared(&ui).shared, ours.shared);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(
            paramaxis_exchange::read_definitions(&bytes).unwrap().len(),
            1
        );
        // It goes under another heading there, then out of the file.
        ui.choose("Shared file");
        ui.choose("Zone");
        ui.enter("Heading in the file", "Planning");
        ui.choose("Move to it");
        let there = |path| {
            let bytes = std::fs::read(path).unwrap();
            paramaxis_exchange::read_definitions(&bytes).unwrap()
        };
        assert_eq!(there(&path)[0].group, "Planning");
        ui.choose("Take out of file");
        assert_eq!(there(&path).len(), 1);
        ui.choose("Take it out for everyone?");
        assert!(there(&path).is_empty(), "{}", ui.0.status());
        // The project keeps its own.
        assert_eq!(shared(&ui).shared, ours.shared);
        // Another kind of file is left alone, and the last one kept.
        std::fs::write(&path, "Doors").unwrap();
        send(&mut ui, M::Found(Ok(Some(path.clone()))));
        assert!(ui.0.status().starts_with("Not used"), "{}", ui.0.status());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn global_parameters_drive_what_they_are_given() {
        use crate::global_parameters::Slot;
        use paramaxis_core::{Hold, Part, Point2, Reference};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Review(review::Page::Globals));
        for name in ["Bay", "Half"] {
            ui.enter("New parameter", name);
            ui.choose("Add");
        }
        let all = ui.0.doc.global_parameters();
        let [bay, half] = all[..] else {
            panic!("{}", ui.0.status());
        };
        ui.enter("Bay value", "5000");
        ui.named(key::Named::Enter);
        ui.enter("Half formula", "Bay / 2");
        ui.choose("Done");
        assert_eq!(ui.0.doc.formula(half), Ok(Some("Bay / 2")));
        assert!(ui.0.review.page.is_none());

        // Two walls that face each other.
        let walls = ui.0.model.walls();
        let upright = walls.iter().filter(|(_, w)| {
            let line = w.geometry.location_line;
            (line.start.x - line.end.x).abs() < 1.0
        });
        let pair: Vec<_> = upright
            .map(|(id, _)| Reference {
                element: *id,
                part: Part::Centre,
            })
            .collect();
        let view = ui.0.doc.views()[0].0;
        let mut made = None;
        ui.0.change("Dimension", |t| {
            made = Some(t.create_dimension(view, pair, Point2::new(0.0, 500.0))?);
            Ok(())
        });
        let id = made.unwrap();
        ui.0.select(Some(id));
        ui.act(|s| drop(s.find("Lengths").unwrap()));
        let length = ui.0.doc.held_lengths(id)[0];
        let hold = properties::Message::HoldLength(id, length.between, Hold::By(half));
        let _ = ui.0.update(Message::Properties(hold));
        assert_eq!(ui.0.doc.held_lengths(id)[0].length.round(), 2500.0);
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Globals(m)));
        };
        use crate::global_parameters::Message as M;
        ui.0.run(Command::Review(review::Page::Globals));
        send(&mut ui, M::Typed(bay, Slot::Value, "8 m".into()));
        send(&mut ui, M::Show(half));
        assert_eq!(ui.0.doc.held_lengths(id)[0].length.round(), 4000.0);
        assert!(ui.0.view.selected.iter().eq([&id]));
        // One can say how long it is instead.
        ui.0.run(Command::Review(review::Page::Globals));
        ui.enter("New parameter", "Found");
        ui.choose("Add");
        ui.choose("Sort Z–A");
        let names = |ui: &Ui| {
            let all = ui.0.doc.global_parameters().into_iter();
            all.map(|id| ui.0.doc.name(id).unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&ui), ["Half", "Found", "Bay"]);
        let found = ui.0.doc.global_parameters()[1];
        ui.enter("Find a parameter", "fou");
        ui.act(|s| assert!(s.find("Delete").is_ok()));
        ui.choose("Done");
        let hold = properties::Message::HoldLength(id, length.between, Hold::Tells(found));
        let _ = ui.0.update(Message::Properties(hold));
        assert_eq!(ui.0.doc.global_value(found), Ok(Value::Length(4000.0)));
        ui.0.run(Command::Review(review::Page::Globals));
        ui.act(|s| drop(s.find("How long a dimension is").unwrap()));
        send(&mut ui, M::Show(found));
        assert!(ui.0.view.selected.iter().eq([&id]));
        // What makes no sense keeps the dialog open.
        ui.0.run(Command::Review(review::Page::Globals));
        send(&mut ui, M::Typed(bay, Slot::Value, "far".into()));
        send(&mut ui, M::Close);
        assert!(ui.0.review.page.is_some());
    }

    #[test]
    fn places_and_curves_are_measured_in_several_ways() {
        use paramaxis_core::{CurveSays, Draft, SpotSays};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let drawn = |ui: &Ui| -> Vec<(ElementId, Draft)> {
            let kinds = [Category::Dimensions, Category::SpotElevations];
            let types = kinds.into_iter().flat_map(|c| ui.0.doc.types_in(c));
            let all = types.flat_map(|t| ui.0.doc.instances_of(t));
            all.filter_map(|id| Some((id, ui.0.doc.draft(id)?.clone())))
                .collect()
        };
        ui.act(|s| drop(s.click("Annotate").unwrap()));
        ui.act(|s| drop(s.click("Spot coordinates").unwrap()));
        ui.click(Point::new(560.0, 400.0));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        let all = drawn(&ui);
        let [(spot, Draft::Spot { says, .. })] = all[..] else {
            panic!("{all:?} {}", ui.0.status());
        };
        assert_eq!(says, SpotSays::Coordinates);
        ui.0.select(Some(spot));
        ui.act(|s| drop(s.find("Shows").unwrap()));
        let to = properties::Measured::Spot(SpotSays::Slope);
        let _ =
            ui.0.update(Message::Properties(properties::Message::Measured(spot, to)));
        let says = |ui: &Ui, id| match ui.0.doc.draft(id) {
            Some(Draft::Spot { says, .. }) => *says,
            other => panic!("{other:?}"),
        };
        assert_eq!(says(&ui, spot), SpotSays::Slope);
        // A stair where that is has its steps numbered by clicking it.
        let Some(Draft::Spot { at, .. }) = ui.0.doc.draft(spot).cloned() else {
            panic!("it is still there");
        };
        let mut stair = None;
        ui.0.change("Stair", |t| {
            let levels = t.levels();
            let top = TopConstraint::Level {
                level: levels[1],
                offset: 0.0,
            };
            let up = |y: f64| paramaxis_core::Point2::new(at.x, at.y + y);
            let run = paramaxis_core::Line2::new(up(-600.0), up(2400.0));
            let kind = t.types_in(Category::Stairs)[0];
            stair = Some(t.create_stair(kind, levels[0], top, 1000.0, vec![run])?);
            t.delete(spot).map(drop)
        });
        ui.act(|s| drop(s.click("Tread numbers").unwrap()));
        ui.click(Point::new(560.0, 400.0));
        let tags = ui.0.doc.types_in(Category::Tags).into_iter();
        let tags = tags.flat_map(|t| ui.0.doc.instances_of(t));
        let on: Vec<_> = tags.filter_map(|id| ui.0.doc.draft(id)).collect();
        assert!(
            matches!(on[..], [Draft::Steps { stair: on, .. }] if Some(*on) == stair),
            "{on:?} {}",
            ui.0.status()
        );
        // So is which way it goes.
        ui.act(|s| drop(s.click("Span or way up").unwrap()));
        ui.click(Point::new(560.0, 400.0));
        let lines = ui.0.doc.types_in(Category::DetailLines).into_iter();
        let mut lines = lines.flat_map(|t| ui.0.doc.instances_of(t));
        let is_way =
            |id| matches!(ui.0.doc.draft(id), Some(Draft::Way { of, .. }) if Some(*of) == stair);
        assert!(lines.any(is_way), "{}", ui.0.status());
        // A straight wall has no diameter to pick.
        ui.act(|s| drop(s.click("Diameter").unwrap()));
        assert!(ui.0.status().contains("curved wall"), "{}", ui.0.status());
        let wall = *ui.0.model.walls().keys().next().unwrap();
        let curve = Draft::Radius {
            wall,
            at: paramaxis_core::Point2::new(0.0, 0.0),
            says: CurveSays::Length,
        };
        let view = ui.0.doc.views()[0].0;
        let model = &ui.0.model;
        assert!(ui.0.doc.drawn(view, &curve, Some(model)).is_none());
    }

    #[test]
    fn rooms_are_measured_as_the_project_says() {
        use crate::measuring::Message as M;
        use paramaxis_core::RoomEdge;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::AllRooms);
        let area = |ui: &Ui| ui.0.model.rooms().values().next().unwrap().area();
        let finish = area(&ui);
        ui.0.run(Command::Review(review::Page::Measuring));
        let edge = M::Edge(crate::measuring::Edge(RoomEdge::Centre));
        let _ =
            ui.0.update(Message::Review(review::Message::Measuring(edge)));
        assert_eq!(ui.0.doc.room_sums().edge, RoomEdge::Centre);
        assert!(area(&ui) > finish, "{}", ui.0.status());
        ui.act(|s| {
            drop(
                s.click("Volumes stop at ceilings, floors and roofs")
                    .unwrap(),
            )
        });
        assert!(ui.0.doc.room_sums().areas_only);

        ui.choose("New scheme");
        let made = *ui.0.doc.area_schemes().last().unwrap();
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Measuring(m)));
        };
        send(&mut ui, M::Named(made, "Lettable".into()));
        send(&mut ui, M::Close);
        assert_eq!(ui.0.doc.name(made), Ok("Lettable"));
        ui.0.run(Command::Review(review::Page::Measuring));
        send(&mut ui, M::Delete(made));
        assert_eq!(ui.0.doc.area_schemes().len(), 2);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(ui.0.doc.area_schemes().len(), 3);
    }

    #[test]
    fn a_floor_is_sloped_with_an_arrow() {
        use paramaxis_tools::{Shape, SketchMode};
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Slab(Category::Floors));
        let mode = |ui: &mut Ui, mode| {
            let _ =
                ui.0.update(Message::Sketch(sketch_options::Message::Mode(mode)));
        };
        mode(&mut ui, SketchMode::Draw(Shape::Rectangle));
        ui.click(a);
        ui.click(b);
        ui.act(|s| drop(s.click("Slope arrow").unwrap()));
        let middle = (a.y + b.y) / 2.0;
        ui.click(Point::new(a.x + 40.0, middle));
        ui.click(Point::new(b.x - 40.0, middle));
        let arrow = |ui: &Ui| match &ui.0.tool {
            Some(Tool::Sketch(sketch)) => sketch.arrow(),
            _ => panic!("no sketch"),
        };
        assert!((arrow(&ui).unwrap().angle().tan() - 0.025).abs() < 0.001);
        ui.centre_of("Height at head");
        // Deleted, and then brought back.
        ui.0.run(Command::Delete);
        assert_eq!(arrow(&ui), None);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert!(arrow(&ui).is_some());
        for (typed, head) in [
            (sketch_options::Message::Head("-150".into()), -150.0),
            (sketch_options::Message::Head("-".into()), -150.0),
            (sketch_options::Message::Tail("50".into()), -150.0),
            (sketch_options::Message::Rise("0".into()), 50.0),
            (sketch_options::Message::Head("-100".into()), -100.0),
        ] {
            let _ = ui.0.update(Message::Sketch(typed));
            assert!((arrow(&ui).unwrap().head - head).abs() < 0.01);
        }
        let _ =
            ui.0.update(Message::Sketch(sketch_options::Message::Finish));
        assert!(!ui.0.is_sketching(), "{}", ui.0.status());
        let slab = ui.0.model.slabs().values().next().unwrap();
        assert!(!slab.faces.is_empty() && slab.top > 50.0);
    }

    #[test]
    fn boards_and_gutters_are_put_on_edges_by_clicking_them() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let level = ui.0.doc.levels()[0];
        let lines =
            ui.0.model
                .walls()
                .values()
                .map(|w| w.geometry.centerline.start);
        let xs = || lines.clone().map(|p| p.x);
        let ys = || lines.clone().map(|p| p.y);
        let low = paramaxis_core::Point2::new(
            xs().fold(f64::MAX, f64::min),
            ys().fold(f64::MAX, f64::min),
        );
        let high = paramaxis_core::Point2::new(
            xs().fold(f64::MIN, f64::max),
            ys().fold(f64::MIN, f64::max),
        );
        let outline = vec![
            low,
            paramaxis_core::Point2::new(high.x, low.y),
            high,
            paramaxis_core::Point2::new(low.x, high.y),
        ];
        let roofs = ui.0.doc.types_in(Category::Roofs)[0];
        let made =
            ui.0.doc
                .transact("Roof", |t| t.create_slab(roofs, level, 0.0, vec![outline]));
        let roof = made.unwrap();
        ui.0.model_changed();

        ui.act(|s| drop(s.click("Architecture").unwrap()));
        let _ =
            ui.0.update(Message::Kinds(Some(Kinds::Of(Category::Roofs))));
        ui.choose("Fascia: Timber 25 x 225");
        let side = Point::new(b.x, (a.y + b.y) / 2.0);
        let end = Point::new((a.x + b.x) / 2.0, b.y);
        ui.move_to(side);
        let Some(Tool::Structure(tool)) = &ui.0.tool else {
            panic!()
        };
        assert_eq!(tool.preview().unwrap().prisms.len(), 1);
        let count = |ui: &Ui| {
            let all = ui.0.doc.edgings_on(roof, Category::Fascias).into_iter();
            let edges = all.map(|id| ui.0.doc.edges_followed(id).unwrap().1.len());
            edges.collect::<Vec<_>>()
        };
        ui.click(side);
        assert_eq!(count(&ui), [1]);
        // The same one goes on round the corner, and can be taken off again.
        ui.click(end);
        assert_eq!(count(&ui), [2]);
        ui.click(side);
        assert_eq!(count(&ui), [1]);
        ui.click(end);
        assert!(count(&ui).is_empty());
        ui.click(end);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert!(count(&ui).is_empty());
        // Nothing is there.
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert!(count(&ui).is_empty());
    }

    #[test]
    fn sweeps_and_reveals_are_put_on_walls_in_elevations() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let menu = Message::Kinds(Some(Kinds::Of(Category::Walls)));
        let _ = ui.0.update(menu.clone());
        ui.choose("Reveal: Recess 40 x 150");
        assert!(ui.0.status().contains("elevation"), "{}", ui.0.status());
        let source = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(source));
        ui.0.sync_views();
        let walls = ui.0.model.walls().iter();
        let middle = |w: &paramaxis_core::WallShape| {
            let g = &w.geometry.centerline;
            g.at(g.length() / 2.0)
        };
        let south = walls.min_by(|(_, a), (_, b)| middle(a).y.total_cmp(&middle(b).y));
        let (wall, shape) = south.map(|(id, w)| (*id, w.clone())).unwrap();
        let (x, base) = (middle(&shape).x, shape.geometry.base_elevation);
        let outside = shape.exterior_face().start.y < shape.interior_face().start.y;
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Elevation(source, m)));
        let at = |up: f64| paramaxis_core::Point2::new(x, base + up);
        send(&mut ui, elevation::Message::Drawing(at(1000.0), 50.0));
        let Some(Tool::Structure(tool)) = &ui.0.tool else {
            panic!()
        };
        assert!(tool.preview().is_some());
        send(&mut ui, elevation::Message::Drew(at(1000.0), 50.0));
        let volume = |ui: &Ui| ui.0.model.walls()[&wall].volume();
        assert!(volume(&ui) < shape.volume(), "{}", ui.0.status());

        let _ = ui.0.update(menu);
        ui.choose("Wall Sweep: Skirting 20 x 150");
        // Near enough to the foot to go right down to it.
        send(&mut ui, elevation::Message::Drew(at(30.0), 50.0));
        let made = ui.0.model.components().values();
        let mut made = made.filter(|c| c.category == Category::WallSweeps);
        let sweep = made.next().unwrap();
        assert_eq!(sweep.extent().0, base);
        assert_eq!(ui.0.doc.trimmed_wall(sweep.id), Some((wall, !outside)));
        // Beside the walls there is nothing to put one on.
        let off = paramaxis_core::Point2::new(x + 1e6, base + 1000.0);
        send(&mut ui, elevation::Message::Drew(off, 50.0));
        assert_eq!(ui.0.status(), "Click a wall.");
    }

    #[test]
    fn a_plan_can_show_another_phase() {
        let (mut ui, [a, b]) = room();
        let view = *ui.0.plans.keys().next().unwrap();
        let [existing, new] = ui.0.doc.phases()[..] else {
            panic!()
        };
        ui.act(|s| drop(s.click("Manage").unwrap()));
        let middle = (a.y + b.y) / 2.0;
        // A wall that was there before, taken down now.
        ui.click(Point::new(b.x, middle));
        let wall = *ui.0.view.selected.first().unwrap();
        let mut set = |parameter: BuiltIn, phase| {
            let value = Value::Element(Some(phase));
            let message = properties::Message::Chose(parameter.into(), value);
            let _ = ui.0.update(Message::Properties(message));
        };
        set(BuiltIn::PhaseCreated, existing);
        ui.0.tab = Tab::Manage;
        ui.act(|s| drop(s.click("Demolish").unwrap()));
        let value = |ui: &Ui, p| ui.0.doc.parameter(wall, p).unwrap().value.unwrap();
        assert_eq!(
            value(&ui, BuiltIn::PhaseDemolished),
            Value::Element(Some(new))
        );
        // It is gone in 3D and when finished, but the plan still shows it.
        assert_eq!(ui.0.model.walls().len(), 3);
        assert_eq!(ui.0.moments.len(), 1);
        assert!(ui.0.plans[&view].shows(wall));

        ui.named(key::Named::Escape);
        ui.act(|s| drop(s.find("Phase filter").unwrap()));
        let filter = paramaxis_core::PhaseFilter::ShowComplete;
        let message = properties::Message::ViewPhaseFilter(view, filter);
        let _ = ui.0.update(Message::Properties(message));
        assert!(!ui.0.plans[&view].shows(wall) && ui.0.moments.is_empty());

        // Before the work there was only that one wall, and what is drawn in
        // a plan of then is of then.
        let message = properties::Message::ViewPhase(view, existing);
        let _ = ui.0.update(Message::Properties(message));
        assert_eq!(ui.0.plans[&view].walls.len(), 1);
        ui.type_keys("wa");
        ui.act(|s| drop(s.click("Line").unwrap()));
        ui.click(Point::new(700.0, 381.0));
        ui.click(Point::new(800.0, 381.0));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        assert_eq!(ui.0.plans[&view].walls.len(), 2);
        let drawn = *ui.0.model.walls().keys().next_back().unwrap();
        let made = ui.0.doc.parameter(drawn, BuiltIn::PhaseCreated).unwrap();
        assert_eq!(made.value, Some(Value::Element(Some(existing))));
    }

    #[test]
    fn phases_and_options_have_dialogs() {
        let (mut ui, [a, b]) = room();
        ui.act(|s| drop(s.click("Manage").unwrap()));
        ui.act(|s| drop(s.click("Phases…").unwrap()));
        ui.act(|s| drop(s.click("Add before all").unwrap()));
        assert_eq!(ui.0.doc.phases().len(), 3);
        let first = ui.0.doc.phases()[0];
        let _ = ui.0.update(Message::Manage(manage::Message::Typed(
            first,
            "Survey".into(),
        )));
        ui.named(key::Named::Escape);
        assert!(ui.0.manage.is_none());
        assert_eq!(
            ui.0.doc.name(first),
            Ok("Phase"),
            "Esc leaves the name as it was"
        );

        ui.act(|s| drop(s.click("Main Model").unwrap()));
        ui.act(|s| drop(s.click("New option set").unwrap()));
        let set = ui.0.doc.option_sets()[0];
        ui.act(|s| drop(s.click("Add option").unwrap()));
        let [one, two] = ui.0.doc.options_in(set)[..] else {
            panic!()
        };
        // Draw a wall in each, of which one shows at a time.
        let x = (a.x + b.x) / 2.0;
        for (option, x) in [(one, x - 20.0), (two, x + 20.0)] {
            let _ =
                ui.0.update(Message::Manage(manage::Message::Edit(Some(option))));
            let _ = ui.0.update(Message::Manage(manage::Message::Close));
            let view = *ui.0.plans.keys().next().unwrap();
            let fitted = ui.0.plans[&view].walls.len();
            assert_eq!(fitted, 4);
            ui.type_keys("wa");
            ui.act(|s| drop(s.click("Line").unwrap()));
            ui.click(Point::new(x, 420.0));
            ui.click(Point::new(x, 500.0));
            ui.named(key::Named::Escape);
            ui.named(key::Named::Escape);
            assert_eq!(ui.0.doc.elements_in(option).len(), 1, "{}", ui.0.status());
            assert_eq!(ui.0.model.walls().len(), 5);
        }
        ui.centre_of("Option 2");
        let _ = ui.0.update(Message::Manage(manage::Message::Edit(None)));
        let shown = |ui: &Ui, option| {
            let elements = ui.0.doc.elements_in(option);
            elements
                .iter()
                .all(|id| ui.0.model.walls().contains_key(id))
        };
        assert!(shown(&ui, one) && !shown(&ui, two));
        let _ =
            ui.0.update(Message::Manage(manage::Message::MakePrimary(two)));
        assert!(shown(&ui, two) && !shown(&ui, one));
        let _ = ui.0.update(Message::Manage(manage::Message::Accept(set)));
        assert_eq!(ui.0.model.walls().len(), 5);
        assert!(ui.0.doc.option_sets().is_empty());
    }

    #[test]
    fn groups_are_picked_whole_and_kept_alike() {
        let (mut ui, [a, b]) = room();
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.drag(
            Point::new(a.x - 20.0, a.y - 20.0),
            Point::new(b.x + 20.0, b.y + 20.0),
            keyboard::Modifiers::empty(),
        );
        ui.type_keys("gp");
        let kind = ui.0.doc.group_kinds()[0];
        ui.named(key::Named::Escape);
        ui.click(Point::new(middle.x, a.y));
        assert_eq!(ui.selected(), 4, "one part picks the whole group");
        ui.centre_of("Walls (4), in group Group");

        ui.act(|s| drop(s.click("Manage").unwrap()));
        let _ = ui.0.update(Message::PlaceGroup(kind));
        ui.click(Point::new(middle.x, b.y + 150.0));
        ui.named(key::Named::Escape);
        assert_eq!(ui.walls().len(), 8);

        // Split one in two, and the other is as well.
        ui.named(key::Named::Escape);
        ui.click(Point::new(middle.x, a.y));
        ui.0.tab = Tab::Manage;
        ui.act(|s| drop(s.click("Edit group").unwrap()));
        ui.click(Point::new(middle.x, a.y));
        assert_eq!(ui.selected(), 1, "its parts can be picked now");
        ui.named(key::Named::Escape);
        ui.type_keys("wa");
        ui.act(|s| drop(s.click("Line").unwrap()));
        ui.click(Point::new(middle.x, a.y));
        ui.click(Point::new(middle.x, b.y));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        assert_eq!(ui.walls().len(), 9);
        ui.act(|s| drop(s.click("Finish group").unwrap()));
        assert!(ui.0.status().contains("other copy"), "{}", ui.0.status());
        assert_eq!(ui.walls().len(), 10);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(ui.walls().len(), 9);

        ui.click(Point::new(a.x, middle.y));
        ui.0.tab = Tab::Manage;
        ui.act(|s| drop(s.click("Assembly").unwrap()));
        let assembly = ui.0.doc.assemblies()[0];
        assert!(ui.0.doc.assembly(assembly).unwrap().members().len() >= 4);
        assert_eq!(ui.0.doc.sheets().len(), 1);
    }

    #[test]
    fn groups_are_saved_and_loaded() {
        use crate::group_files::Message as M;
        let (mut ui, [a, b]) = room();
        ui.drag(
            Point::new(a.x - 20.0, a.y - 20.0),
            Point::new(b.x + 20.0, b.y + 20.0),
            keyboard::Modifiers::empty(),
        );
        ui.0.tab = Tab::Insert;
        ui.centre_of("Load group…");
        let _ = ui.0.update(Message::GroupFile(M::Save));
        assert_eq!(ui.0.status(), "Select one group to save.");
        ui.type_keys("gp");
        let folder = std::env::temp_dir().join(format!("paramaxis-group-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Cell.paramaxis");
        let _ =
            ui.0.update(Message::GroupFile(M::SaveAt(Some(path.clone()))));
        assert!(ui.0.status().starts_with("Saved"), "{}", ui.0.status());

        let doc = crate::files::read_project(&path).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let name = "Cell".into();
        let other = Arc::new(crate::bring::Other { name, doc });
        let _ = ui.0.update(Message::GroupFile(M::Read(Ok(Some(other)))));
        ui.click(Point::new((a.x + b.x) / 2.0, b.y + 150.0));
        assert_eq!(ui.walls().len(), 8, "{}", ui.0.status());
        assert_eq!(ui.0.doc.group_kinds().len(), 2);
    }

    /// An L of two lines and some writing, as a CAD program might have saved it.
    fn survey(extent: f64) -> paramaxis_exchange::CadDrawing {
        use paramaxis_exchange::{CadFormat, CadItem, CadShape, read_cad, write_cad};
        let p = paramaxis_core::Point2::new;
        let black = paramaxis_core::Color { r: 0, g: 0, b: 0 };
        let item = |shape| CadItem {
            layer: "Survey".into(),
            color: black,
            shape,
        };
        let corner = vec![p(extent, 0.0), p(0.0, 0.0), p(0.0, extent)];
        let items = [
            item(CadShape::Line {
                points: corner,
                closed: false,
                width: 0.25,
                pattern: paramaxis_core::Dashes::SOLID,
            }),
            item(CadShape::Text {
                at: p(extent / 2.0, extent / 2.0),
                height: 300.0,
                angle: 0.0,
                text: "Existing yard".into(),
                bold: false,
                italic: false,
            }),
        ];
        let bytes = write_cad(&items, 1.0, CadFormat::Dwg).unwrap();
        read_cad(bytes, "Site").unwrap()
    }

    #[test]
    fn cad_drawings_are_imported_and_drawn_over() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.act(|s| drop(s.click("Insert").unwrap()));
        ui.centre_of("Import CAD…");
        let read = exchange::Message::Read(Ok(Some(survey(8000.0))));
        let _ = ui.0.update(Message::Exchange(read));
        assert!(ui.0.status().contains("Imported Site"), "{}", ui.0.status());
        let level = ui.0.doc.levels()[0];
        let id = ui.0.doc.drawings_on(level)[0].id;
        assert!(ui.0.doc.drawings_on(ui.0.doc.levels()[1]).is_empty());

        // Somewhere on its left side, found by feeling along a row of pixels.
        let on = (200..900).map(|x| Point::new(x as f32, 500.0)).find(|at| {
            ui.move_to(*at);
            let plan = ui.0.plans.values().next().unwrap();
            plan.hovered() == Some(id)
        });
        let on = on.expect("the drawing is on screen");
        ui.click(Point::new(on.x + 2.0, on.y));
        assert_eq!(ui.0.view.selected.first(), Some(&id));
        ui.named(key::Named::Escape);

        // A wall drawn roughly along it lands exactly on it.
        ui.type_keys("wa");
        ui.click(Point::new(on.x + 4.0, on.y));
        ui.click(Point::new(on.x + 4.0, on.y + 80.0));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        let wall = ui.walls()[0];
        assert!(wall.centerline.start.x.abs() < 1e-6, "{wall:?}");
        assert!(wall.centerline.end.x.abs() < 1e-6, "{wall:?}");

        // Hidden like anything else, and gone with undo.
        let plan = *ui.0.plans.keys().next().unwrap();
        ui.0.select(Some(id));
        ui.0.run(Command::HideCategory);
        assert!(!ui.0.plans[&plan].shows(id));
        while ui.0.doc.undo_names().next().is_some() {
            let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        }
        assert!(ui.0.doc.drawings_on(level).is_empty());
    }

    #[test]
    fn plans_and_sheets_go_out_with_layers() {
        let ui = Ui::new();
        let plan = ui.0.plans.values().next().unwrap();
        let items = exchange::cad_items(&plan.drawing());
        let on = |layer: &str| items.iter().filter(|i| i.layer == layer).count();
        assert!(on("Walls") > 0);
        assert_eq!(on("0"), 0);
        let format = paramaxis_exchange::CadFormat::Dxf;
        let bytes = paramaxis_exchange::write_cad(&items, 100.0, format).unwrap();
        let back = paramaxis_exchange::read_cad(bytes, "Plan").unwrap().drawing;
        // The walls are their real size again.
        let walls = back.layers.iter().position(|l| l == "Walls").unwrap();
        let xs = back.paths.iter().filter(|p| p.layer == walls);
        let xs: Vec<f64> = xs.flat_map(|p| &p.points).map(|p| p.x).collect();
        let wide = |v: &[f64]| {
            v.iter().copied().fold(f64::MIN, f64::max) - v.iter().copied().fold(f64::MAX, f64::min)
        };
        let outlines = ui.0.model.walls().values().flat_map(|w| w.outline());
        let real: Vec<f64> = outlines.map(|p| p.x).collect();
        assert!((wide(&xs) - wide(&real)).abs() < 0.01);
    }

    #[test]
    fn views_go_to_cad_files_with_dimensions_on_layers_of_ones_own() {
        use paramaxis_core::{CadColors, CadSetup, CadUnit, Part, Point2, Reference};
        use paramaxis_exchange::{CadFormat, read_cad, write_cad_with};
        let (mut ui, _) = room();
        let walls = ui.0.model.walls();
        let upright = walls.iter().filter(|(_, w)| {
            let line = w.geometry.location_line;
            (line.start.x - line.end.x).abs() < 1.0
        });
        let pair: Vec<_> = upright
            .map(|(id, _)| Reference {
                element: *id,
                part: Part::Centre,
            })
            .collect();
        let view = ui.0.front_plan().unwrap();
        ui.0.change("Dimension", |t| {
            t.create_dimension(view, pair, Point2::new(0.0, 500.0))
                .map(drop)
        });
        let drawing = ui.0.plans[&view].drawing();
        assert_eq!(drawing.dimensions.len(), 1, "{}", ui.0.status());
        let length = drawing.dimensions[0].length;

        // Dimensions are whole, on the layers that a setup says.
        let mut setup = CadSetup::aia("AIA");
        (setup.colors, setup.unit) = (CadColors::Index, CadUnit::Metre);
        let file = exchange::cad_file(&drawing, &setup);
        assert_eq!(file.dimensions.len(), 1);
        assert_eq!(file.dimensions[0].layer, "A-ANNO-DIMS");
        assert!(file.parts.iter().filter(|p| p.is_some()).count() > 3);
        assert!(file.items.iter().any(|i| i.layer == "A-WALL"));
        assert!(!file.items.iter().any(|i| i.layer == "Walls"));
        let options = exchange::cad_options(&setup);
        for format in [CadFormat::Dxf, CadFormat::Dwg] {
            let bytes = write_cad_with(&file, 100.0, format, &options).unwrap();
            let back = read_cad(bytes.clone(), "Plan").unwrap().drawing;
            assert!(
                back.layers.iter().any(|l| l == "A-ANNO-DIMS"),
                "{:?}",
                back.layers
            );
            // What the dimension says, from the picture of it in the file.
            let said = back.texts.iter().map(|t| t.text.clone());
            let said: Vec<_> = said.collect();
            let text = drawing.dimensions[0].text.clone();
            assert!(said.contains(&text), "{said:?} {text}");
            if format == CadFormat::Dxf {
                let dxf = String::from_utf8_lossy(&bytes);
                assert!(dxf.contains("DIMENSION") && dxf.contains("*D1"));
                assert!(dxf.contains("Paramaxis"));
                // In metres, which the measurement is.
                let lines: Vec<_> = dxf.lines().map(str::trim).collect();
                let after = lines.iter().position(|l| *l == "DIMENSION").unwrap();
                let at = lines[after..].windows(2).find(|w| w[0] == "42").unwrap();
                let measured: f64 = at[1].parse().unwrap();
                assert!(
                    (measured - length / 1000.0).abs() < 1e-6,
                    "{measured} {length}"
                );
            }
        }

        // An elevation in front goes out instead of the plan.
        let south = Panel::Elevation(crate::elevation::Source::Facing(Facing::South));
        ui.0.open_view(south);
        ui.0.last_view = Some(south);
        let (panel, drawing, scale) = ui.0.view_to_export().unwrap();
        assert_eq!(panel, south);
        assert_eq!(scale, 100.0);
        assert!(drawing.items.len() > 4);
        let file = exchange::cad_file(&drawing, &CadSetup::usual());
        let layers: BTreeSet<_> = file.items.iter().map(|i| i.layer.clone()).collect();
        assert!(layers.contains("Walls"), "{layers:?}");
        let options = exchange::cad_options(&CadSetup::usual());
        assert!(write_cad_with(&file, scale, CadFormat::Dwg, &options).is_ok());
    }

    #[test]
    fn cad_setups_are_made_and_changed_in_their_dialog() {
        let mut ui = Ui::new();
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Cad(m)));
        };
        ui.0.run(Command::Review(review::Page::CadSetups));
        ui.centre_of("DWG and DXF Export Setups");
        ui.choose("New with AIA layers");
        assert_eq!(ui.0.doc.chosen_cad_setup().as_deref(), Some("AIA layers"));
        assert_eq!(ui.0.doc.cad_setup().layer("Doors"), "A-DOOR");
        ui.enter("CAD layer Walls", "MY-WALLS");
        ui.enter("CAD colour Walls", "3");
        let setup = ui.0.doc.cad_setup();
        assert_eq!(
            (setup.layer("Walls"), setup.color("Walls")),
            ("MY-WALLS", Some(3))
        );
        ui.enter("CAD colour Walls", "300");
        assert!(
            ui.0.notice
                .as_deref()
                .is_some_and(|n| n.contains("1 to 255"))
        );
        assert_eq!(ui.0.doc.cad_setup().color("Walls"), Some(3));
        send(&mut ui, crate::cad_setups::Message::Reset("Walls".into()));
        assert_eq!(ui.0.doc.cad_setup().layer("Walls"), "Walls");
        let unit = crate::cad_setups::Choice(paramaxis_core::CadUnit::Metre);
        send(&mut ui, crate::cad_setups::Message::Unit(unit));
        assert_eq!(ui.0.doc.cad_setup().unit, paramaxis_core::CadUnit::Metre);
        ui.enter("CAD setup name", "Office");
        assert_eq!(ui.0.doc.chosen_cad_setup().as_deref(), Some("Office"));
        send(&mut ui, crate::cad_setups::Message::Duplicate);
        assert_eq!(ui.0.doc.chosen_cad_setup().as_deref(), Some("Office copy"));
        assert_eq!(ui.0.doc.cad_setups().len(), 2);
        send(&mut ui, crate::cad_setups::Message::Delete);
        assert_eq!(ui.0.doc.cad_setups().len(), 1);
        assert_eq!(ui.0.doc.cad_setup().name, "Usual");
        ui.choose("Close");
        assert!(ui.0.review.page.is_none());
    }

    #[test]
    fn plans_are_dimensioned_tagged_and_written_on() {
        let (mut ui, [a, b]) = room();
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.type_keys("dr");
        ui.click(Point::new(middle.x, a.y));
        ui.type_keys("di");
        ui.act(|s| drop(s.click("Wall centrelines").unwrap()));
        ui.click(Point::new(a.x, middle.y));
        ui.click(Point::new(b.x, middle.y));
        ui.click(Point::new(middle.x, b.y + 50.0));
        ui.named(key::Named::Escape);
        let of = |ui: &Ui, category| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(category).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        let dimension = of(&ui, Category::Dimensions)[0];
        ui.click(Point::new(middle.x - 30.0, b.y + 50.0));
        assert_eq!(
            ui.0.view.selected.first(),
            Some(&dimension),
            "{}",
            ui.0.status()
        );

        ui.act(|s| drop(s.click("Annotate").unwrap()));
        ui.act(|s| drop(s.click("Tag all…").unwrap()));
        ui.choose("Add tags");
        assert_eq!(of(&ui, Category::Tags).len(), 1);
        ui.0.run(Command::TagAll);
        let left = ui.0.review.tags.of(Category::Doors).count();
        assert_eq!(left, 0, "{}", ui.0.status());
        ui.0.review.page = None;

        ui.type_keys("tx");
        ui.click(Point::new(a.x, b.y + 80.0));
        // Letters that would be shortcuts, and a space.
        ui.type_keys("wa");
        ui.named(key::Named::Space);
        ui.type_keys("dr");
        ui.named(key::Named::Enter);
        let note = of(&ui, Category::TextNotes)[0];
        let text = ui.0.doc.parameter(note, BuiltIn::Contents).unwrap().value;
        assert_eq!(text, Some(Value::Text("wa dr".into())));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.0.select(None);
        ui.centre_of("Scale");
    }

    #[test]
    fn views_hide_reveal_and_filter() {
        let (mut ui, [a, b]) = room();
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let view = ui.0.active_plan().unwrap();
        let shown = |ui: &Ui| ui.0.plans[&view].walls.len();
        ui.click(Point::new(middle.x, a.y));
        let wall = *ui.0.view.selected.first().unwrap();
        ui.type_keys("eh");
        assert_eq!((shown(&ui), ui.selected()), (3, 0));
        ui.type_keys("rh");
        assert_eq!(shown(&ui), 4);
        ui.right_click(Point::new(middle.x, a.y));
        ui.choose("Show in view again");
        ui.type_keys("rh");
        assert_eq!(shown(&ui), 4);

        ui.0.change("Mark", |t| {
            t.set_parameter(wall, BuiltIn::Mark, Value::Text("X".into()))
        });
        ui.type_keys("vg");
        ui.centre_of("Visibility in L1");
        let add = visibility::FilterChoice::New(Category::Walls);
        let _ =
            ui.0.update(Message::Visibility(visibility::Message::AddFilter(add)));
        ui.enter("Filter Name", "Marked");
        ui.act(|s| drop(s.click("Add a filter").unwrap()));
        let filter = ui.0.doc.filters()[0];
        assert_eq!(ui.0.doc.filter(filter).unwrap().rules.len(), 1);
        assert_eq!(ui.0.doc.name(filter), Ok("Marked"));
        let mut rules = ui.0.doc.filter(filter).unwrap().clone();
        rules.rules[0].column = paramaxis_core::Column::Parameter(BuiltIn::Mark.into());
        ui.0.change("Rules", |t| t.set_filter(filter, rules));
        ui.act(|s| drop(s.click("Back").unwrap()));
        let hide = visibility::Message::ShowFilter(0, false);
        let _ = ui.0.update(Message::Visibility(hide));
        assert_eq!(shown(&ui), 3);
        ui.named(key::Named::Escape);
        assert!(ui.0.visibility.is_none());
    }

    #[test]
    fn things_are_hidden_for_a_while_and_kept_hidden() {
        let (mut ui, [a, b]) = room();
        let top = Point::new((a.x + b.x) / 2.0, a.y);
        let view = ui.0.active_plan().unwrap();
        let shown = |ui: &Ui| ui.0.plans[&view].walls.len();
        ui.click(top);
        let wall = *ui.0.view.selected.first().unwrap();
        ui.type_keys("hh");
        assert_eq!((shown(&ui), ui.selected()), (3, 0));
        ui.centre_of("Some things are hidden for now");
        assert!(ui.0.doc.hidden_in(view).unwrap().is_empty(), "not saved");
        ui.click(top);
        assert_eq!(ui.selected(), 0, "it is not there to click on");
        // Reset, then leave only that wall.
        ui.type_keys("hr");
        assert_eq!(shown(&ui), 4);
        ui.click(top);
        assert_eq!(ui.selected(), 1);
        ui.type_keys("hi");
        assert_eq!((shown(&ui), ui.selected()), (1, 1));
        let keep = Command::Temporary(Temporary::Apply);
        let _ = ui.0.update(Message::InView(Panel::Plan(view), keep));
        assert_eq!(shown(&ui), 1);
        assert!(!ui.0.is_temporary(Panel::Plan(view)));
        assert!(ui.0.doc.hidden_in(view).unwrap().len() >= 3);
        assert!(
            ui.0.without(Panel::View).is_none(),
            "other views have it all"
        );
        ui.0.doc.undo(1);
        ui.0.model_changed();
        assert_eq!(shown(&ui), 4);

        // The same in 3D, once that was the last view worked in.
        ui.0.last_view = Some(Panel::View);
        ui.0.select(Some(wall));
        ui.type_keys("eh");
        let (model, _) = ui.0.without(Panel::View).unwrap();
        assert_eq!((model.walls().len(), shown(&ui)), (3, 4));
        ui.type_keys("rh");
        assert!(ui.0.without(Panel::View).is_none());
        ui.type_keys("wf");
        assert_eq!(ui.0.view.style, VisualStyle::Wireframe);
        assert_eq!(
            ui.0.doc.view_settings(view).unwrap().style,
            VisualStyle::HiddenLine
        );
    }

    #[test]
    fn detail_shows_layers_at_any_scale() {
        let (mut ui, _) = room();
        layer_walls(&mut ui);
        let view = ui.0.active_plan().unwrap();
        let layers = |ui: &Ui| ui.0.plans[&view].layers.len();
        assert_eq!(layers(&ui), 0);
        let medium = Some(paramaxis_core::DetailLevel::Medium);
        let _ = ui.0.update(Message::Detail(view, medium));
        assert!(layers(&ui) > 0);
        let _ = ui.0.update(Message::Detail(view, None));
        assert_eq!(layers(&ui), 0);
    }

    #[test]
    fn materials_are_hatched_where_plans_cut_them() {
        use crate::drawing::Item;
        use crate::materials::Message as M;
        use paramaxis_core::{Hatch, Layer, LayerFunction, Texture, WallStructure};
        let (mut ui, _) = room();
        let view = ui.0.active_plan().unwrap();
        let kind = ui.0.doc.default_wall_type();
        ui.0.change("Brick", |t| {
            let layer = Layer {
                material: Some(t.add_material("Facing Brick")?),
                ..Layer::new(LayerFunction::Structure, 200.0)
            };
            t.set_structure(kind, WallStructure::new(vec![], vec![layer], vec![])?)
        });
        let lines = |ui: &Ui| -> usize {
            let drawing = ui.0.plans[&view].drawing();
            let each = drawing.items.iter().map(|i| match i {
                Item::Hatch { lines, .. } => lines.len(),
                _ => 0,
            });
            let count = each.sum();
            let cad = crate::exchange::cad_items(&drawing);
            let there = cad.iter().filter(|i| i.layer == "Patterns").count();
            assert_eq!(there, count, "CAD files have them too");
            count
        };
        assert_eq!(lines(&ui), 0, "not from so far away");
        let medium = Some(paramaxis_core::DetailLevel::Medium);
        let _ = ui.0.update(Message::Detail(view, medium));
        let diagonal = lines(&ui);
        assert!(diagonal > 20, "{diagonal}");

        // Another surface brings what is usual for it, unless one was chosen.
        ui.0.run(Command::Review(review::Page::Materials));
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Materials(m)));
        };
        let mut all = ui.0.doc.materials().into_iter();
        let brick = all.find(|m| ui.0.doc.name(*m) == Ok("Facing Brick"));
        let brick = brick.unwrap();
        send(&mut ui, M::Choose(brick));
        let hatch = |ui: &Ui| ui.0.doc.material(brick).unwrap().coat.hatch;
        send(&mut ui, M::Texture(Texture::Block));
        assert_eq!(hatch(&ui), Hatch::Crossed);
        assert!(lines(&ui) > diagonal);
        send(&mut ui, M::Hatch(Hatch::None));
        assert_eq!((hatch(&ui), lines(&ui)), (Hatch::None, 0));
        send(&mut ui, M::Texture(Texture::Brick));
        assert_eq!(hatch(&ui), Hatch::None);

        // One of the project's own, from this dialog and back to it.
        ui.act(|s| drop(s.click("Patterns…").unwrap()));
        ui.act(|s| drop(s.click("New").unwrap()));
        ui.enter("Pattern Name", "Tiles");
        ui.enter("Pattern Spacing", "nothing");
        assert!(ui.0.review.patterns.problem().contains("3 mm"));
        ui.enter("Pattern Spacing", "150 mm");
        ui.enter("Pattern Across", "150 mm");
        let own = ui.0.doc.hatch_named("Tiles").unwrap();
        let Hatch::Own(id) = own else { panic!() };
        use crate::patterns::Message as P;
        let load = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Patterns(m)));
        };
        load(&mut ui, P::Real(true));
        let tiles = ui.0.doc.pattern(id).unwrap();
        assert_eq!(tiles.basics(), Some((45.0, 150.0, Some(150.0))));
        assert!(tiles.is_real);
        let file = "*Dots, a file\n0,0,0,0,2,0,-2\n*Broken\n0,0,0,0,0\n";
        load(&mut ui, P::Loaded(Ok(Some(file.into()))));
        let told = ui.0.review.patterns.problem().to_string();
        assert!(
            told.contains("1 loaded") && told.contains("1 left out"),
            "{told}"
        );
        let dots = ui.0.doc.hatch_named("Dots 2").unwrap();
        ui.enter("Pattern Enlarge", "25.4");
        load(&mut ui, P::Loaded(Ok(Some("nonsense".into()))));
        assert!(ui.0.review.patterns.problem().contains("line 1"));
        ui.act(|s| drop(s.click("Done").unwrap()));
        assert_eq!(ui.0.review.page, Some(review::Page::Materials));
        send(&mut ui, M::Hatch(own));
        assert!(lines(&ui) > 50);
        let Hatch::Own(dots) = dots else { panic!() };
        let loaded = &ui.0.doc.pattern(dots).unwrap().families[0];
        assert!((loaded.spacing - 50.8).abs() < 1e-9);
        ui.0.change("Delete", |t| t.delete(id));
        assert_eq!((hatch(&ui), lines(&ui)), (Hatch::None, 0));
    }

    #[test]
    fn faces_of_walls_show_the_pattern_of_their_material() {
        use paramaxis_core::{Hatch, Layer, LayerFunction, Point2, WallStructure};
        let (mut ui, _) = room();
        let kind = ui.0.doc.default_wall_type();
        let mut own = None;
        ui.0.change("Courses", |t| {
            let pattern = paramaxis_core::Pattern {
                is_real: true,
                ..paramaxis_core::Pattern::plain("Courses", 0.0, 300.0, None)
            };
            let id = t.add_pattern(pattern)?;
            own = Some(id);
            let brick = t.add_material("Facing Brick")?;
            let mut material = t.material(brick)?.clone();
            assert_eq!(material.coat.face, Hatch::Brickwork);
            material.coat.face = Hatch::Own(id);
            t.set_material(brick, material)?;
            let layer = Layer {
                material: Some(brick),
                ..Layer::new(LayerFunction::Structure, 200.0)
            };
            t.set_structure(kind, WallStructure::new(vec![], vec![layer], vec![])?)
        });
        let spacing = |ui: &Ui| {
            let scene = &ui.0.scene;
            let view = paramaxis_view::Viewpoint {
                origin: scene.locate(Point2::new(0.0, -50_000.0), 0.0),
                forward: glam::Vec3::Y,
                up: glam::Vec3::Z,
                depth: 200.0,
                sight: paramaxis_core::DetailLevel::Fine.into(),
                see_through: false,
                crop: None,
            };
            let ruled = scene.hatching(&view, 100.0, 0.0);
            ruled.iter().map(|r| r.spacing).fold(0.0, f64::max)
        };
        assert!((spacing(&ui) - 0.3).abs() < 1e-6);
        // Walls stay as they are when only the pattern changes.
        let own = own.unwrap();
        ui.0.change("Wider", |t| {
            let wider = t.pattern(own)?.scaled(2.0);
            t.set_pattern(own, wider)
        });
        assert!((spacing(&ui) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn patterns_go_from_one_project_to_another_in_a_file() {
        use crate::patterns::Message as P;
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Patterns(m)));
        };
        let (mut ui, _) = room();
        ui.0.run(Command::Review(review::Page::Patterns));
        ui.act(|s| drop(s.click("New").unwrap()));
        ui.enter("Pattern Name", "Tiles: small");
        ui.enter("Pattern Across", "7 mm");
        ui.act(|s| drop(s.click("New").unwrap()));
        ui.enter("Pattern Name", "Slates");
        ui.enter("Pattern Angle", "26.565");
        send(&mut ui, P::Real(true));
        let (name, one) = ui.0.patterns_to_save(false).unwrap();
        assert_eq!(name, "Slates");
        assert!(one.contains("*Slates") && !one.contains("Tiles"), "{one}");
        let (name, all) = ui.0.patterns_to_save(true).unwrap();
        assert_eq!(name, "Patterns");
        ui.act(|s| drop(s.click("Save all…").unwrap()));
        assert_eq!(ui.0.review.patterns.problem(), "");
        // What is here already is not loaded twice.
        send(&mut ui, P::Loaded(Ok(Some(all.clone()))));
        let told = ui.0.review.patterns.problem();
        assert!(told.contains("0 loaded. 2 already here"), "{told}");

        let (mut other, _) = room();
        other.0.run(Command::Review(review::Page::Patterns));
        assert!(other.0.patterns_to_save(true).is_none());
        send(&mut other, P::Loaded(Ok(Some(all))));
        for name in ["Tiles: small", "Slates"] {
            let find = |ui: &Ui| match ui.0.doc.hatch_named(name) {
                Some(paramaxis_core::Hatch::Own(id)) => ui.0.doc.pattern(id).unwrap().clone(),
                _ => panic!("{name}"),
            };
            let (here, there) = (find(&ui), find(&other));
            assert!(here.is_drawn_like(&there) && here.is_real == there.is_real);
        }
    }

    #[test]
    fn elevations_and_3d_views_have_colours_and_filters() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let all = ui.0.view.scene.len();
        let red = Graphics {
            color: Some(paramaxis_core::Color { r: 200, g: 0, b: 0 }),
            halftone: false,
            ..Graphics::default()
        };
        ui.0.last_view = Some(Panel::View);
        ui.type_keys("vg");
        ui.centre_of("Visibility in 3D view");
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Visibility(m)));
        send(&mut ui, visibility::Message::Draw(Category::Walls, red));
        let upright = ui.0.doc.upright(None);
        assert_eq!(upright.graphics[&Category::Walls], red, "{}", ui.0.status());
        assert_eq!(upright.style, None, "nothing else is settled");
        let new = visibility::FilterChoice::New(Category::Walls);
        send(&mut ui, visibility::Message::AddFilter(new));
        send(&mut ui, visibility::Message::Back);
        assert_eq!(ui.0.view.scene.len(), all);
        send(&mut ui, visibility::Message::ShowFilter(0, false));
        assert!(ui.0.view.scene.len() < all, "{}", ui.0.status());
        send(&mut ui, visibility::Message::RemoveFilter(0));
        assert_eq!(ui.0.view.scene.len(), all);
        send(&mut ui, visibility::Message::Close);
        // Plans are as they were.
        let plan = ui.0.active_plan().unwrap();
        assert!(ui.0.doc.view_settings(plan).unwrap().graphics.is_empty());

        // Doors go by themselves, though they are with their walls.
        let host = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("Window", |t| {
            t.place_opening(&paramaxis_core::OpeningPlacement {
                type_id: t.types_in(Category::Windows)[0],
                host,
                level: t.levels()[0],
                along: 1500.0,
                sill: 900.0,
                opens_out: false,
                hinge_far: false,
            })
        });
        let upright = paramaxis_core::Upright {
            graphics: [(Category::Doors, red), (Category::Windows, red)].into(),
            ..Default::default()
        };
        let painted = ui.0.doc.painted(&upright, &ui.0.model).paints;
        let openings = ui.0.model.walls().values().flat_map(|w| w.openings());
        let openings: BTreeSet<_> = openings.map(|o| o.id).collect();
        assert_eq!(openings.len(), 1, "{}", ui.0.status());
        assert_eq!(painted.into_keys().collect::<BTreeSet<_>>(), openings);

        // On paper, its lines are in that colour if it has only lines.
        let sheet = paramaxis_core::Sheet::default();
        let south = paramaxis_core::Facing::South;
        ui.0.last_view = Some(Panel::Elevation(Source::Facing(south)));
        ui.0.dock.open(Panel::Elevation(Source::Facing(south)));
        ui.0.sync_views();
        ui.type_keys("vg");
        send(&mut ui, visibility::Message::Draw(Category::Walls, red));
        let viewport = paramaxis_core::Viewport {
            view: paramaxis_core::Placed::Elevation(south),
            at: paramaxis_core::Point2::new(0.0, 0.0),
            scale: 100,
            part: None,
        };
        let ink = iced::Color::from_rgb8(200, 0, 0);
        let drawing = crate::drawing::of(&ui.0.doc, &ui.0.model, &ui.0.scene, &sheet, &viewport);
        assert!(format!("{drawing:?}").contains(&format!("{ink:?}")));
    }

    #[test]
    fn object_styles_are_for_the_whole_project() {
        use crate::drawing::Item;
        use crate::object_styles::Message as M;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Styles(m)));
        };
        ui.0.run(Command::Review(review::Page::Styles));
        ui.enter("Object Styles Search", "wall");
        ui.centre_of("Wall Openings");
        let red = Graphics {
            color: Some(paramaxis_core::Color { r: 200, g: 0, b: 0 }),
            weight: Some(8),
            ..Graphics::default()
        };
        send(&mut ui, M::Draw(Category::Walls, red));
        // On paper in an elevation that has nothing of its own.
        let south = paramaxis_core::Facing::South;
        let viewport = paramaxis_core::Viewport {
            view: paramaxis_core::Placed::Elevation(south),
            at: paramaxis_core::Point2::new(0.0, 0.0),
            scale: 100,
            part: None,
        };
        let sheet = paramaxis_core::Sheet::default();
        let ink = iced::Color::from_rgb8(200, 0, 0);
        let lines = |ui: &Ui| {
            let app = &ui.0;
            let made = crate::drawing::of(&app.doc, &app.model, &app.scene, &sheet, &viewport);
            let like =
                |i: &&Item| matches!(i, Item::Line { width: 1.0, color, .. } if *color == ink);
            made.items.iter().filter(like).count()
        };
        assert!(lines(&ui) >= 4, "{}", ui.0.status());
        // A view has the last word, and only on what it says.
        let plan = ui.0.active_plan().unwrap();
        let mut settings = ui.0.doc.view_settings(plan).unwrap().into_owned();
        settings.set_graphics(
            Category::Walls,
            Graphics {
                weight: Some(2),
                ..Graphics::default()
            },
        );
        ui.0.change("Own", |t| t.set_view_settings(plan, settings));
        let wall = *ui.0.model.walls().keys().next().unwrap();
        let look = ui.0.doc.look(plan, &ui.0.model).unwrap();
        let both = Graphics {
            weight: Some(2),
            ..red
        };
        assert_eq!(look.of(wall), Some(both));
        drop(look);
        // Faces keep the colours of what they are made of.
        let mut upright = ui.0.doc.upright(None);
        let color = |ui: &Ui, upright: &paramaxis_core::Upright| {
            let paints = ui.0.doc.painted_solid(upright, &ui.0.model).paints;
            paints[&wall].color
        };
        upright.style = Some(VisualStyle::Shaded);
        assert_eq!(color(&ui, &upright), None);
        upright.style = Some(VisualStyle::HiddenLine);
        assert_eq!(color(&ui, &upright), red.color);
        ui.choose("All as usual");
        assert!(ui.0.doc.restyled().is_empty());
        assert_eq!(lines(&ui), 0);
        ui.choose("Done");
        assert_eq!(ui.0.review.page, None);
    }

    #[test]
    fn parts_of_categories_have_styles_of_their_own() {
        use crate::drawing::Item;
        use crate::object_styles::Message as M;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Styles(m)));
        };
        let host = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("Window", |t| {
            t.place_opening(&paramaxis_core::OpeningPlacement {
                type_id: t.types_in(Category::Windows)[0],
                host,
                level: t.levels()[0],
                along: 1500.0,
                sill: 900.0,
                opens_out: false,
                hinge_far: false,
            })
        });
        let plan = ui.0.active_plan().unwrap();
        let viewport = paramaxis_core::Viewport {
            view: paramaxis_core::Placed::Plan(plan),
            at: paramaxis_core::Point2::new(0.0, 0.0),
            scale: 100,
            part: None,
        };
        let sheet = paramaxis_core::Sheet::default();
        let ink = iced::Color::from_rgb8(200, 0, 0);
        let lines = |ui: &Ui| {
            let app = &ui.0;
            let made = crate::drawing::of(&app.doc, &app.model, &app.scene, &sheet, &viewport);
            let like = |i: &&Item| matches!(i, Item::Line { color, .. } if *color == ink);
            made.items.iter().filter(like).count()
        };
        assert_eq!(lines(&ui), 0);
        ui.0.run(Command::Review(review::Page::Styles));
        ui.enter("Object Styles Search", "window");
        send(&mut ui, M::Open(Category::Windows));
        ui.centre_of("Frame/Mullion");
        ui.centre_of("Glass");
        let glass =
            ui.0.doc
                .object_style_id(Category::Windows, Some("Glass"))
                .unwrap();
        let red = Graphics {
            color: Some(paramaxis_core::Color { r: 200, g: 0, b: 0 }),
            ..Graphics::default()
        };
        send(&mut ui, M::DrawPart(glass, red));
        // Only the glass, not its frame or the wall.
        let glazed = lines(&ui);
        assert!(glazed >= 1, "{}", ui.0.status());
        let frame =
            ui.0.doc
                .object_style_id(Category::Windows, Some("Frame/Mullion"));
        send(&mut ui, M::DrawPart(frame.unwrap(), red));
        assert!(lines(&ui) > glazed);
        // Ones of the project's own can be named and taken away.
        ui.choose("New subcategory");
        let own =
            ui.0.doc
                .object_style_id(Category::Windows, Some("Subcategory 1"));
        let own = own.expect("a new subcategory");
        let field: &'static str = format!("Subcategory {}", own.number()).leak();
        ui.enter(field, "Sill board");
        send(&mut ui, M::Enter);
        assert!(
            ui.0.doc
                .subcategories(Category::Windows)
                .contains(&"Sill board")
        );
        let windows = ui.0.doc.object_style_id(Category::Windows, None).unwrap();
        let brick = ui.0.doc.materials()[0];
        send(&mut ui, M::Made(windows, Some(brick)));
        let made =
            ui.0.doc
                .object_style(Category::Windows, None)
                .unwrap()
                .material;
        assert_eq!(made, Some(brick));
        send(&mut ui, M::DeletePart(own));
        assert!(
            !ui.0
                .doc
                .subcategories(Category::Windows)
                .contains(&"Sill board")
        );
        ui.choose("All as usual");
        assert_eq!(lines(&ui), 0);
        assert!(ui.0.doc.restyled_parts().is_empty());
    }

    #[test]
    fn lines_have_styles_to_choose_from() {
        use crate::object_styles::Message as M;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Styles(m)));
        };
        ui.0.run(Command::Review(review::Page::Styles));
        ui.choose("Line styles");
        ui.centre_of("Centreline");
        ui.choose("New line style");
        let style = *ui.0.doc.line_styles().last().unwrap();
        let id: &'static str = format!("Line Style {}", style.number()).leak();
        // A name that is taken keeps the dialog where it is.
        ui.enter(id, "Hidden");
        ui.choose("Done");
        assert_eq!(ui.0.review.page, Some(review::Page::Styles));
        ui.enter(id, "Fence");
        let heavy = Graphics {
            weight: Some(10),
            pattern: Some(paramaxis_core::LinePattern::Dotted),
            ..Graphics::default()
        };
        send(&mut ui, M::DrawLines(style, heavy));
        ui.choose("Done");
        assert_eq!(ui.0.doc.name(style), Ok("Fence"));

        // Drawn in it, seen in the plan, and taken up by the next one like it.
        ui.0.run(Command::Draft(DraftKind::Line));
        ui.centre_of("Dashed");
        let _ = ui.0.update(Message::LineStyle(Some(style)));
        ui.click(Point::new(a.x - 30.0, a.y - 30.0));
        ui.click(Point::new(b.x + 30.0, a.y - 30.0));
        ui.named(key::Named::Enter);
        assert_eq!(ui.0.doc.lines_with(style), 1, "{}", ui.0.status());
        let plan = ui.0.active_plan().unwrap();
        let plan = crate::plan::Plan::new(&ui.0.doc, &ui.0.model, plan).unwrap();
        let like = |i: &&crate::drawing::Item| matches!(i, crate::drawing::Item::Line { width: 2.0, pattern, .. } if *pattern == paramaxis_core::Dashes::DOTTED);
        assert_eq!(plan.drawing().items.iter().filter(like).count(), 1);
        ui.0.run(Command::Review(review::Page::Styles));
        ui.choose("Line styles");
        ui.centre_of("1 line");
        send(&mut ui, M::DeleteStyle(style));
        assert_eq!(ui.0.doc.line_styles().len(), 8);
        assert_eq!(ui.0.doc.lines_with(style), 0);
    }

    #[test]
    fn elevations_and_sections_are_cropped() {
        use paramaxis_core::{Line2, Placed, Point2, Sheet, Side, Viewport};
        let mut ui = Ui::with(sample::floors(2).unwrap());
        let all = ui.0.scene.extent(None, 0.0).unwrap();
        let middle = [0, 1].map(|i| (all.low[i] + all.high[i]) / 2.0);
        // One on each floor that the section goes through.
        let walls: Vec<_> = {
            let walls = ui.0.model.walls().iter().filter(|(_, w)| {
                let line = w.geometry.location_line;
                (line.start.y < middle[1]) != (line.end.y < middle[1])
            });
            let (low, high): (Vec<_>, Vec<_>) =
                walls.partition(|(_, w)| w.geometry.base_elevation < 1000.0);
            vec![*low[0].0, *high[0].0]
        };
        let mut section = None;
        ui.0.change("Section", |t| {
            let end = |x: f64| Point2::new(x, middle[1]);
            let line = Line2::new(end(all.low[0] - 500.0), end(all.high[0] + 500.0));
            section = Some(t.create_section(line, 20_000.0)?);
            Ok(())
        });
        let section = section.unwrap();
        let none = keyboard::Modifiers::empty();
        for (source, placed, side) in [
            (
                Source::Facing(Facing::South),
                Placed::Elevation(Facing::South),
                Side::Facing(Facing::South),
            ),
            (
                Source::Section(section),
                Placed::Section(section),
                Side::Section(section),
            ),
        ] {
            let panel = Panel::Elevation(source);
            ui.0.dock.open(panel);
            ui.0.last_view = Some(panel);
            ui.0.sync_views();
            let bounds = |ui: &Ui| {
                let at = Viewport {
                    view: placed,
                    at: Point2::new(0.0, 0.0),
                    scale: 100,
                    part: None,
                };
                let app = &ui.0;
                let sheet = Sheet::default();
                let drawn = crate::drawing::of(&app.doc, &app.model, &app.scene, &sheet, &at);
                drawn.bounds().unwrap()
            };
            let seen = |ui: &Ui| -> BTreeSet<ElementId> {
                let is_in = |id: &ElementId| {
                    let places = ui.0.views_with(*id);
                    places.iter().any(|p| p.panel == panel)
                };
                walls.iter().copied().filter(is_in).collect()
            };
            let (whole, before) = (bounds(&ui), seen(&ui));
            ui.0.run(Command::CropSide(Cropping::Toggle));
            let kept = |ui: &Ui| ui.0.doc.upright(Some(side)).crop.unwrap();
            let round = kept(&ui);
            assert!(round.low[1] < 0.0 && round.high[1] > 3000.0, "{round:?}");
            assert_eq!(seen(&ui), before);

            // Its top is dragged down below the upper floor, by the dot there.
            let shown = |ui: &Ui| ui.0.elevations[&source].frame.unwrap();
            ui.move_to(PLAN);
            let dot = {
                let on = &ui.0.elevations[&source];
                let size = on.seen.get();
                let across = (round.low[0] + round.high[0]) / 2.0;
                let top = Point2::new(across, round.high[1]);
                in_pane(on.transform(size).to_screen(top, size), size)
            };
            ui.drag(dot, Point::new(dot.x, dot.y + 30.0), none);
            let now = kept(&ui);
            assert!(now.high[1] < round.high[1], "{now:?} {round:?}");
            assert_eq!((now.low, now.high[0]), (round.low, round.high[0]));
            assert_eq!(shown(&ui)[1].y, now.high[1]);

            let mut upright = ui.0.doc.upright(Some(side));
            upright.crop.as_mut().unwrap().high[1] = 2000.0;
            ui.0.change("Crop", |t| t.set_upright(upright));
            let cropped = bounds(&ui);
            let only = seen(&ui);
            assert!(!only.is_empty() && only.len() < before.len());
            assert!(cropped.1.y < whole.1.y, "{cropped:?} {whole:?}");
            let upper = ui.0.doc.levels()[1];
            let places = ui.0.views_with(upper);
            assert!(places.iter().all(|p| p.panel != panel));

            ui.0.run(Command::CropSide(Cropping::Edges));
            assert!(ui.0.elevations[&source].hides_frame);
            ui.0.run(Command::CropSide(Cropping::Toggle));
            assert!(ui.0.elevations[&source].frame.is_none() && kept(&ui).off);
            assert_eq!(bounds(&ui), whole);
        }
    }

    #[test]
    fn a_double_click_on_a_section_line_opens_it() {
        use paramaxis_core::{Line2, Point2};
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let plan = ui.0.front_plan().unwrap();
        ui.move_to(PLAN);
        let seen = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(seen);
        // Across the room, and on out of it to where nothing else is.
        let place = |x: f32| {
            let off = in_pane(Point::ORIGIN, seen);
            let y = (a.y + b.y) / 2.0;
            view.to_model(Point::new(x - off.x, y - off.y), seen)
        };
        let line = Line2::new(place(a.x - 120.0), place(b.x + 120.0));
        let mut section = None;
        ui.0.change("Section", |t| {
            section = Some(t.create_section(line, 20_000.0)?);
            Ok(())
        });
        let section = section.unwrap();
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let middle: Point2 = place(a.x - 60.0);
        let at = in_pane(view.to_screen(middle, seen), seen);
        let found = (-9..10).map(|y| Point::new(at.x, at.y + y as f32));
        let found = found.into_iter().find(|at| {
            ui.click(*at);
            ui.0.view.selected.contains(&section)
        });
        let at = found.expect("the section line");
        let panel = Panel::Elevation(Source::Section(section));
        assert_eq!(ui.0.view_in_hand(), Some(panel));
        assert_ne!(ui.0.active_view(), Some(panel));
        ui.act(|s| {
            s.point_at(at);
            s.simulate(simulator::click());
            s.simulate(simulator::click());
        });
        assert_eq!(ui.0.active_view(), Some(panel));
    }

    #[test]
    fn views_in_3d_are_cropped() {
        use crate::cropping::{self, Cropping};
        use glam::Vec2;
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let kept = |ui: &Ui| ui.0.doc.upright(None).crop.unwrap();
        let toggle = Command::Crop3d(Cropping::Toggle);
        ui.0.run(toggle);
        let round = kept(&ui);
        assert_eq!(ui.0.view.crop, Some(round), "{}", ui.0.status());
        assert!(ui.0.doc.upright(None).saved.is_some());
        let everything = |ui: &Ui| -> Vec<ElementId> {
            let walls = ui.0.model.walls().keys().copied();
            let is_in = |id: &ElementId| {
                let places = ui.0.views_with(*id).into_iter();
                places.into_iter().any(|p| p.panel == Panel::View)
            };
            walls.filter(is_in).collect()
        };
        let all = everything(&ui).len();
        assert_eq!(all, ui.0.model.walls().len());

        // Its right edge is dragged to the middle, and kept once let go.
        let aspect = 1.5;
        let drag = |ui: &mut Ui, side: usize, at: Vec2| {
            let stretch = viewport::Message::Stretch {
                side: cropping::FIRST + side,
                at,
                aspect,
            };
            let _ = ui.0.update(Message::View(stretch));
        };
        drag(&mut ui, 1, Vec2::ZERO);
        assert_eq!(kept(&ui), round);
        let _ = ui.0.update(Message::View(viewport::Message::Stretched));
        assert!(kept(&ui).high[0].abs() < 1e-6 && kept(&ui).low == round.low);
        // So it is on a sheet, where the middle is what the view looks at.
        let on_sheet = |ui: &Ui| {
            let viewport = paramaxis_core::Viewport {
                view: paramaxis_core::Placed::Model,
                at: paramaxis_core::Point2::new(0.0, 0.0),
                scale: 100,
                part: None,
            };
            let app = &ui.0;
            let sheet = paramaxis_core::Sheet::default();
            let drawn = crate::drawing::of(&app.doc, &app.model, &app.scene, &sheet, &viewport);
            drawn.bounds().unwrap()
        };
        let (low, high) = on_sheet(&ui);
        assert!(low.x < -10.0 && high.x.abs() < 0.1, "{low:?} {high:?}");
        // What is cut off cannot be picked.
        let places = || (-9..10).flat_map(|x| (-9..10).map(move |y| (x, y)));
        let hits = |ui: &Ui, right: bool| {
            let at = |(x, y): (i32, i32)| Vec2::new(x as f32, y as f32) / 10.0;
            let side = places().filter(|(x, _)| if right { *x > 0 } else { *x < 0 });
            side.filter(|p| ui.0.view.under(at(*p), aspect).is_some())
                .count()
        };
        assert!(hits(&ui, false) > 0);
        assert_eq!(hits(&ui, true), 0);
        // It cannot be turned inside out.
        drag(&mut ui, 1, Vec2::new(-5.0, 0.0));
        let now = ui.0.view.crop.unwrap();
        assert!((now.high[0] - now.low[0] - 0.01).abs() < 1e-9);
        let _ = ui.0.update(Message::View(viewport::Message::Stretched));
        assert!(everything(&ui).len() < all, "some are cut off whole");
        ui.0.travel(history::Message::Undo(1));
        assert!(kept(&ui).high[0].abs() < 1e-6);
        assert_eq!(ui.0.view.crop, Some(kept(&ui)));

        // Handles stay in sight, however far out the frame goes.
        drag(&mut ui, 0, Vec2::new(-9.0, 0.0));
        let size = Size::new(600.0, 400.0);
        let grab = |ui: &Ui| {
            let mut along = (0..400).map(|y| Point::new(10.0, y as f32));
            along.any(|at| cropping::handle_at(&ui.0.view, at, size) == Some(cropping::FIRST))
        };
        assert!(grab(&ui));
        ui.0.run(Command::Crop3d(Cropping::Edges));
        assert!(kept(&ui).unseen && !grab(&ui));

        ui.0.run(toggle);
        assert!(ui.0.view.crop.is_none() && kept(&ui).off);
        assert!(on_sheet(&ui).1.x > 10.0);
        assert!(hits(&ui, true) > 0);
        ui.0.run(toggle);
        assert_eq!(ui.0.view.crop, Some(kept(&ui)));
    }

    #[test]
    fn corners_are_rounded_while_drawing() {
        let mut ui = Ui::with(sample::empty().unwrap());
        let walls = |ui: &Ui| ui.0.model.walls().len();
        ui.type_keys("wa");
        ui.choose("Rectangle");
        ui.choose("Radius");
        ui.click(PLAN);
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y + 120.0));
        assert_eq!(walls(&ui), 8, "{}", ui.0.status());
        // Nonsense leaves the size as it was.
        for (typed, radius) in [("700", 700.0), ("0", 700.0), ("x", 700.0)] {
            let message = tool_options::Message::Typed(tool_options::Field::Radius, typed.into());
            let _ = ui.0.update(Message::ToolOptions(message));
            let Some(Tool::Wall(tool)) = &ui.0.tool else {
                panic!("the wall tool is still in use");
            };
            assert_eq!(tool.settings.radius, radius);
        }

        ui.named(key::Named::Escape);
        ui.0.run(Command::Draft(DraftKind::Line));
        ui.choose("Radius");
        for (x, y) in [(200.0, 0.0), (260.0, 0.0), (260.0, 60.0)] {
            ui.click(Point::new(PLAN.x + x, PLAN.y + y));
        }
        ui.named(key::Named::Enter);
        let types = ui.0.doc.types_in(Category::DetailLines).into_iter();
        let lines: Vec<_> = types.flat_map(|t| ui.0.doc.instances_of(t)).collect();
        assert_eq!(ui.0.doc.detail_line(lines[0]).unwrap().len(), 3);
    }

    #[test]
    fn detail_lines_can_curve() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Draft(DraftKind::Line));
        let details = |ui: &Ui| -> Vec<_> {
            let types = ui.0.doc.types_in(Category::DetailLines).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.choose("Circle");
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.click(middle);
        ui.move_to(Point::new(middle.x + 40.0, middle.y));
        ui.type_keys("450");
        ui.named(key::Named::Backspace);
        ui.type_keys("0");
        ui.named(key::Named::Enter);
        assert_eq!(details(&ui).len(), 1, "{}", ui.0.status());
        let plan = ui.0.active_plan().unwrap();
        let plan = crate::plan::Plan::new(&ui.0.doc, &ui.0.model, plan).unwrap();
        let round = |i: &&crate::drawing::Item| matches!(i, crate::drawing::Item::Line { points, .. } if points.len() > 20);
        assert!(plan.drawing().items.iter().any(|i| round(&i)));

        // A straight part and an arc are one thing, whichever came first.
        ui.choose("Line");
        ui.click(middle);
        ui.click(Point::new(middle.x + 40.0, middle.y));
        let edit = tool_options::PenEdit::Shape(paramaxis_tools::Shape::TangentArc);
        let _ = ui.0.update(Message::Pen(edit));
        ui.click(Point::new(middle.x + 40.0, middle.y + 30.0));
        ui.named(key::Named::Enter);
        assert_eq!(details(&ui).len(), 2, "{}", ui.0.status());

        // Elevations take them too.
        let source = Source::Facing(Facing::South);
        let open = browser::Message::Open(Panel::Elevation(source));
        let _ = ui.0.update(Message::Browser(open));
        ui.choose("Circle");
        for x in [0.0, 800.0] {
            let at = paramaxis_core::Point2::new(x, 1500.0);
            let drew = elevation::Message::Drew(at, 20.0);
            let _ = ui.0.update(Message::Elevation(source, drew));
        }
        assert_eq!(details(&ui).len(), 3, "{}", ui.0.status());
        let Some(Tool::Draft(tool, _)) = &mut ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        assert!(!tool.escape());
        // Only the view that the pointer is over shows what is being drawn.
        let side = source.side();
        let view = ui.0.doc.views()[0].0;
        let level = ui.0.doc.levels()[0];
        let at = paramaxis_core::Point2::new(0.0, 0.0);
        tool.side_pointer(&ui.0.doc, side.unwrap(), at);
        assert!(tool.shows_on(side) && !tool.shows_on(None));
        let (reach, orthogonal) = (10.0, false);
        let pointer = paramaxis_tools::Pointer {
            at,
            reach,
            orthogonal,
        };
        tool.pointer(&ui.0.doc, (view, level), &[], pointer);
        assert!(tool.shows_on(None) && !tool.shows_on(side));
    }

    #[test]
    fn ellipses_and_splines_bound_floors_and_walls() {
        use paramaxis_tools::{Shape, SketchMode};
        let mut ui = Ui::with(sample::empty().unwrap());
        let at = |x: f32, y: f32| Point::new(PLAN.x + x, PLAN.y + y);
        ui.0.run(Command::Slab(Category::Floors));
        let mode = |ui: &mut Ui, shape| {
            let mode = sketch_options::Message::Mode(SketchMode::Draw(shape));
            let _ = ui.0.update(Message::Sketch(mode));
        };
        mode(&mut ui, Shape::Ellipse);
        for (x, y) in [(0.0, 0.0), (120.0, 0.0), (0.0, 70.0)] {
            ui.click(at(x, y));
        }
        // With a hole that has no corners.
        mode(&mut ui, Shape::Spline);
        for (x, y) in [
            (-40.0, 0.0),
            (0.0, 25.0),
            (40.0, 0.0),
            (0.0, -20.0),
            (-40.0, 0.0),
        ] {
            ui.click(at(x, y));
        }
        ui.choose("✓ Finish");
        let slabs = ui.0.model.slabs();
        assert_eq!(slabs.len(), 1, "{}", ui.0.status());
        assert_eq!(slabs.values().next().unwrap().loops.len(), 2);

        // Walls can go round one, all of them joined.
        ui.type_keys("wa");
        let _ =
            ui.0.update(Message::ToolOptions(tool_options::Message::Shape(
                Shape::Ellipse,
            )));
        for (x, y) in [(0.0, 0.0), (150.0, 0.0), (0.0, 90.0)] {
            ui.click(at(x, y));
        }
        let walls = ui.0.model.walls();
        assert_eq!(walls.len(), 32, "{}", ui.0.status());
        assert!(walls.values().all(|w| w.geometry.location_line.is_arc()));
    }

    #[test]
    fn notes_have_lines_and_leaders_and_are_edited() {
        use crate::notes::{Edit, Message as M};
        use paramaxis_core::TextAlign;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.type_keys("tx");
        let _ = ui.0.update(Message::NoteOptions(Edit::Pointing(
            crate::notes::Pointing::Straight,
        )));
        let _ =
            ui.0.update(Message::NoteOptions(Edit::Align(TextAlign::Center)));
        ui.enter("Note Wrap", "30");
        ui.click(Point::new(a.x + 40.0, b.y + 80.0));
        ui.click(Point::new(a.x + 120.0, b.y + 120.0));
        ui.type_keys("one");
        ui.press_key(
            key::Key::Named(key::Named::Enter),
            keyboard::Modifiers::SHIFT,
        );
        ui.type_keys("two");
        ui.named(key::Named::Enter);
        let notes = |ui: &Ui| {
            let kinds = ui.0.doc.types_in(Category::TextNotes);
            ui.0.doc.instances_of(kinds[0])
        };
        let id = notes(&ui)[0];
        let note = ui.0.doc.note(id).unwrap().clone();
        assert_eq!((note.text.as_str(), note.leader.len()), ("one\ntwo", 1));
        assert_eq!((note.align, note.width), (TextAlign::Center, Some(30.0)));

        ui.0.run(Command::Select);
        ui.0.select(Some(id));
        ui.choose("Edit text…");
        assert_eq!(ui.0.review.page, Some(review::Page::Note));
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Review(review::Message::Note(m))));
        send(&mut ui, M::Width("wide".into()));
        send(&mut ui, M::Apply);
        assert!(ui.0.review.page.is_some());
        send(&mut ui, M::Width(String::new()));
        send(&mut ui, M::Align(TextAlign::Left));
        send(&mut ui, M::Apply);
        assert!(ui.0.review.page.is_none());
        let edited = ui.0.doc.note(id).unwrap();
        assert_eq!((edited.width, edited.align), (None, TextAlign::Left));
        assert_eq!((&edited.text, &edited.leader), (&note.text, &note.leader));
    }

    #[test]
    fn words_in_notes_are_made_bold_and_listed() {
        use crate::notes::{Message as M, Which};
        use iced::widget::text_editor::{Action, Edit, Motion};
        use paramaxis_core::ListKind;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.front_plan().unwrap();
        let mut id = None;
        ui.0.change("Text", |t| {
            let at = paramaxis_core::Point2::new(900.0, 900.0);
            id = Some(t.create_note(plan, paramaxis_core::Note::new(at, "Fire door"))?);
            Ok(())
        });
        let id = id.unwrap();
        ui.0.run(Command::Select);
        ui.0.select(Some(id));
        ui.choose("Edit text…");
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Review(review::Message::Note(m))));
        let act = |ui: &mut Ui, a| send(ui, M::Words(a));
        // The first word, by its button.
        act(&mut ui, Action::Move(Motion::DocumentStart));
        act(&mut ui, Action::Select(Motion::WordRight));
        ui.choose("B");
        act(&mut ui, Action::Move(Motion::DocumentEnd));
        // Nothing is selected, so what is typed next is underlined.
        send(&mut ui, M::Look(Which::Underline));
        for c in " FD30".chars() {
            act(&mut ui, Action::Edit(Edit::Insert(c)));
        }
        act(&mut ui, Action::Edit(Edit::Enter));
        send(&mut ui, M::List(Some(ListKind::Bullets)));
        act(&mut ui, Action::Edit(Edit::Insert('x')));
        act(&mut ui, Action::Edit(Edit::Enter));
        act(&mut ui, Action::Edit(Edit::Insert('y')));
        act(&mut ui, Action::Edit(Edit::Enter));
        // Enter again ends the list, and stays on the line.
        act(&mut ui, Action::Edit(Edit::Enter));
        act(&mut ui, Action::Edit(Edit::Insert('z')));
        send(&mut ui, M::Apply);
        assert!(ui.0.review.page.is_none());
        let note = ui.0.doc.note(id).unwrap();
        assert_eq!(note.text, "Fire door FD30\nx\ny\nz");
        assert!(note.look_of(0..4).bold && !note.look_of(5..9).bold);
        assert!(note.look_of(9..14).underline && !note.look_of(5..9).underline);
        let marks: Vec<_> = note.marks().into_iter().map(|m| m.is_some()).collect();
        assert_eq!(marks, [false, true, true, false]);
        // Changing words in Find/Replace leaves the rest as they are.
        use crate::find::Message as F;
        for m in [
            F::What("FD30".into()),
            F::With("FD60 S".into()),
            F::ReplaceAll,
        ] {
            ui.0.update_find(m);
        }
        let note = ui.0.doc.note(id).unwrap();
        assert!(note.text.starts_with("Fire door FD60 S"));
        assert!(note.look_of(0..4).bold && note.look_of(9..16).underline);
    }

    #[test]
    fn schedules_list_what_their_sheets_show() {
        use crate::schedule_options::Change;
        use paramaxis_core::{Placed, Point2, Schedule, Sheet, Viewport};
        let mut ui = Ui::with(sample::floors(2).unwrap());
        let levels = ui.0.doc.levels()[..2].to_vec();
        let plan = |level| ui.0.doc.view_of(ViewKind::FloorPlan { level }).unwrap();
        let plans = [plan(levels[0]), plan(levels[1])];
        let put = |view| Viewport {
            view,
            at: Point2::new(200.0, 200.0),
            scale: 100,
            part: None,
        };
        let mut made = None;
        ui.0.change("Sheet", |t| {
            let list = t.create_schedule(Schedule {
                name: "Here".into(),
                ..Schedule::standard(Category::Walls)
            })?;
            let sheet = t.create_sheet(Sheet {
                number: "A1".into(),
                name: "Ground".into(),
                viewports: vec![put(Placed::Schedule(list)), put(Placed::Plan(plans[0]))],
                ..Default::default()
            })?;
            made = Some((list, sheet));
            Ok(())
        });
        let (list, sheet) = made.unwrap();
        ui.0.open_view(Panel::Sheet(sheet));
        // As many rows as have the name of a level in them.
        let rows = |ui: &mut Ui| {
            ui.act(|_| {});
            let words = ui.0.sheets[&sheet].words();
            let names = levels
                .iter()
                .map(|l| ui.0.doc.name(*l).unwrap().to_string());
            let count = |name: String| words.iter().filter(|w| **w == name).count();
            names.map(count).collect::<Vec<_>>()
        };
        let all = rows(&mut ui);
        assert!(all[0] > 0 && all[1] > 0, "{all:?}");

        ui.0.open_view(Panel::Schedule(list));
        let mut filtered = ui.0.doc.schedule(list).unwrap().clone();
        crate::schedule_options::apply(&mut filtered, Change::BySheet(true));
        ui.0.change("By sheet", |t| t.set_schedule(list, filtered));
        ui.0.open_view(Panel::Sheet(sheet));
        assert_eq!(rows(&mut ui), [all[0], 0]);
        let whole = ui.0.doc.schedule_rows(list, &ui.0.model).unwrap().len();
        assert!(whole >= all[0] + all[1], "all of it by itself");

        // Another view brings what it shows, and one cropped away takes it.
        let change = |ui: &mut Ui, views: Vec<Placed>| {
            ui.0.change("Views", |t| {
                let mut changed = t.sheet(sheet)?.clone();
                changed.viewports = views.into_iter().map(put).collect();
                t.set_sheet(sheet, changed)
            });
        };
        let list = Placed::Schedule(list);
        change(
            &mut ui,
            vec![list, Placed::Plan(plans[0]), Placed::Plan(plans[1])],
        );
        assert_eq!(rows(&mut ui), all);
        change(&mut ui, vec![list, Placed::Elevation(Facing::South)]);
        let seen = rows(&mut ui);
        assert!(seen[0] > 0 && seen[1] > 0, "{seen:?}");
        change(&mut ui, vec![list]);
        assert_eq!(rows(&mut ui), [0, 0]);
        change(&mut ui, vec![list, Placed::Plan(plans[0])]);
        let far = [Point2::new(9.0e5, 9.0e5), Point2::new(9.1e5, 9.1e5)];
        ui.0.change("Crop", |t| t.set_crop(plans[0], Some(far)));
        assert_eq!(rows(&mut ui), [0, 0]);
    }

    #[test]
    fn views_that_have_something_in_them_are_listed() {
        use crate::referring::Message as M;
        use paramaxis_core::{Line2, Placed, Sheet, Viewport};
        let mut ui = Ui::with(sample::floors(2).unwrap());
        let walls = |ui: &Ui| ui.0.model.walls().clone();
        let levels = ui.0.doc.levels();
        let (id, line) = {
            let all = walls(&ui);
            let on = |id: &ElementId| ui.0.doc.level_of(*id) == Some(levels[0]);
            let (id, wall) = all.iter().find(|(id, _)| on(id)).unwrap();
            (*id, wall.geometry.location_line)
        };
        let (x, y) = line.direction_at(0.0);
        let mid = line.at(line.length() / 2.0);
        let at = |along: f64, left: f64| {
            paramaxis_core::Point2::new(mid.x + x * along - y * left, mid.y + y * along + x * left)
        };
        let mut made = vec![];
        ui.0.change("Sections", |t| {
            // Through it, turned away from it, and stopping short of it.
            made.push(t.create_section(Line2::new(at(0.0, -900.0), at(0.0, 900.0)), 3000.0)?);
            made.push(t.create_section(Line2::new(at(-900.0, 900.0), at(900.0, 900.0)), 3000.0)?);
            made.push(t.create_section(Line2::new(at(-900.0, -900.0), at(900.0, -900.0)), 500.0)?);
            made.push(t.create_section(Line2::new(at(-900.0, -900.0), at(900.0, -900.0)), 1500.0)?);
            // In line with it, but ending before it.
            made.push(t.create_section(Line2::new(at(0.0, -900.0), at(0.0, -300.0)), 3000.0)?);
            Ok(())
        });
        let found =
            |ui: &Ui| -> Vec<Panel> { ui.0.views_with(id).into_iter().map(|p| p.panel).collect() };
        let all = found(&ui);
        let cut = |i: usize| Panel::Elevation(Source::Section(made[i]));
        let has = made.iter().enumerate().map(|(i, _)| all.contains(&cut(i)));
        assert_eq!(has.collect::<Vec<_>>(), [true, false, false, true, false]);
        let plan = |level| ui.0.doc.view_of(ViewKind::FloorPlan { level }).unwrap();
        let (ground, first) = (plan(levels[0]), plan(levels[1]));
        assert!(all.contains(&Panel::Plan(ground)) && all.contains(&Panel::View));
        assert!(!all.contains(&Panel::Plan(first)));
        assert!(all.iter().any(|p| matches!(p, Panel::Schedule(_))));

        // What is hidden or cropped away in a view is not in it.
        ui.0.change("Hide", |t| t.set_hidden(ground, &[id].into(), true));
        assert!(!found(&ui).contains(&Panel::Plan(ground)));
        ui.0.change("Show", |t| t.set_hidden(ground, &[id].into(), false));
        assert!(found(&ui).contains(&Panel::Plan(ground)));

        let mut sheet = None;
        ui.0.change("Sheet", |t| {
            let section = Viewport {
                view: Placed::Section(made[0]),
                at: paramaxis_core::Point2::new(100.0, 100.0),
                scale: 50,
                part: None,
            };
            sheet = Some(t.create_sheet(Sheet {
                number: "A7".into(),
                name: "Sections".into(),
                viewports: vec![section],
                ..Sheet::default()
            })?);
            Ok(())
        });
        ui.0.select(Some(id));
        ui.0.run(Command::Review(review::Page::Referring));
        ui.centre_of("on A7");
        ui.act(|s| drop(s.find("Done").unwrap()));
        let _ =
            ui.0.update(Message::Review(review::Message::Referring(M::Open(cut(0)))));
        assert!(ui.0.review.page.is_none() && ui.0.dock.is_visible(cut(0)));
        assert_eq!(ui.0.view.selected.first(), Some(&id));
        ui.0.run(Command::OpenSheet);
        assert!(ui.0.dock.is_visible(Panel::Sheet(sheet.unwrap())));
    }

    #[test]
    fn words_in_notes_are_found_and_replaced() {
        use crate::find::{Message as M, Scope};
        use paramaxis_core::{Draft, Note, Side};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let view = *ui.0.plans.keys().next().unwrap();
        let mut made = vec![];
        ui.0.change("Notes", |t| {
            let at = |x: f64| paramaxis_core::Point2::new(x, 1000.0);
            made.push(t.create_note(view, Note::new(at(0.0), "Oak door\nand door frame"))?);
            let south = Side::Facing(Facing::South);
            let note = Draft::Text(Note::new(at(9000.0), "Doors by others"));
            made.push(t.create_draft_on(south, note)?);
            Ok(())
        });
        let says = |ui: &Ui, id| ui.0.doc.note(id).unwrap().text.clone();
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Find(m)));
        ui.type_keys("fr");
        ui.enter("Find What", "door");
        assert_eq!(ui.0.found().len(), 3);
        // Enter has gone to the first. The next two take it to the elevation.
        assert_eq!(ui.0.view.selected.first(), Some(&made[0]));
        ui.choose("Find next");
        ui.choose("Find next");
        assert_eq!(ui.0.view.selected.first(), Some(&made[1]));
        let south = Panel::Elevation(Source::Facing(Facing::South));
        assert!(ui.0.dock.is_visible(south));
        assert!(ui.0.dock.is_visible(Panel::Find));
        ui.choose("Find next");
        assert_eq!(ui.0.view.selected.first(), Some(&made[0]));

        // One that has the words in it again is not found twice.
        ui.enter("Replace With", "door leaf");
        ui.choose("Replace");
        assert_eq!(says(&ui, made[0]), "Oak door leaf\nand door frame");
        ui.choose("Replace");
        assert_eq!(says(&ui, made[0]), "Oak door leaf\nand door leaf frame");
        ui.choose("Replace");
        assert_eq!(says(&ui, made[1]), "door leafs by others");
        ui.centre_of("That was the last one.");

        send(&mut ui, M::What("door leaf".into()));
        send(&mut ui, M::With("gate".into()));
        let steps = ui.0.doc.undo_names().count();
        ui.choose("Replace all");
        ui.centre_of("Changed 3 places in 2 notes.");
        assert_eq!(says(&ui, made[0]), "Oak gate\nand gate frame");
        assert_eq!(ui.0.doc.undo_names().count(), steps + 1);

        ui.0.select(Some(made[0]));
        send(&mut ui, M::What("gate".into()));
        send(&mut ui, M::Scope(Scope::Selection));
        assert_eq!(ui.0.found().len(), 2);
        // A note has to say something.
        send(&mut ui, M::What("gates by others".into()));
        send(&mut ui, M::With(String::new()));
        send(&mut ui, M::Scope(Scope::Project));
        send(&mut ui, M::ReplaceAll);
        assert_eq!(says(&ui, made[1]), "gates by others");
        ui.act(|s| {
            drop(
                s.find("That would leave a note with nothing in it. Delete the note instead.")
                    .unwrap(),
            )
        });
    }

    #[test]
    fn things_are_cut_copied_and_pasted() {
        let (mut ui, [a, b]) = room();
        let none = keyboard::Modifiers::empty();
        let hold = keyboard::Modifiers::COMMAND;
        ui.named(key::Named::Escape);
        ui.key("v", hold);
        assert!(ui.0.status().contains("Nothing"), "{}", ui.0.status());
        let plan = ui.0.front_plan().unwrap();
        ui.move_to(PLAN);
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let walls = |ui: &Ui| ui.0.model.walls().len();
        let around = [
            Point::new(a.x - 20.0, a.y - 20.0),
            Point::new(b.x + 20.0, b.y + 20.0),
        ];
        ui.drag(around[0], around[1], none);
        ui.key("c", hold);
        assert!(ui.0.status().contains("4 elements"), "{}", ui.0.status());
        ui.key("v", hold);
        // They follow the pointer, and stay where it is clicked.
        let place = Point::new(a.x - 80.0, b.y + 40.0);
        ui.move_to(place);
        assert_eq!(walls(&ui), 4);
        ui.click(place);
        assert_eq!((walls(&ui), ui.selected()), (8, 4), "{}", ui.0.status());
        assert!(ui.0.tool.is_none());

        // Cut, they go, and come back in place under the same numbers.
        let selected = ui.0.view.selected.clone();
        ui.key("x", hold);
        assert_eq!(walls(&ui), 4);
        assert!(ui.0.status().contains("Cut 4"), "{}", ui.0.status());
        ui.key("v", hold | keyboard::Modifiers::SHIFT);
        assert_eq!((walls(&ui), &ui.0.view.selected), (8, &selected));
        ui.key("v", hold | keyboard::Modifiers::SHIFT);
        assert!(ui.0.status().contains("already"), "{}", ui.0.status());

        // And on the level above.
        let level = ui.0.doc.levels()[1];
        ui.0.run(Command::Review(review::Page::Paste));
        let _ = ui.centre_of("Paste on Levels");
        for message in [
            crate::pasting::Message::Level(level, true),
            crate::pasting::Message::Ok,
        ] {
            ui.0.update_pasting(message);
        }
        assert!(ui.0.review.page.is_none());
        assert_eq!((walls(&ui), ui.selected()), (12, 4), "{}", ui.0.status());
        let base = ui.0.view.selected.iter().map(|id| {
            let shape = ui.0.doc.wall_geometry(*id).unwrap();
            shape.base_elevation
        });
        let up = ui.0.doc.elevation(level).unwrap();
        assert!(base.clone().count() == 4 && base.clone().all(|z| z == up));
    }

    #[test]
    fn what_is_drawn_on_a_sheet_is_reshaped() {
        use paramaxis_core::{Draft, Point2, Side};
        use paramaxis_tools::{Shape, SketchMode};
        let (mut ui, [a, b]) = room();
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        let at = Point2::new;
        let mut made = vec![];
        ui.0.change("Draw", |t| {
            let side = Side::Sheet(id);
            let corners = [(50.0, 50.0), (90.0, 50.0), (90.0, 80.0), (50.0, 80.0)];
            let outline = corners.map(|(x, y)| at(x, y)).to_vec();
            made.push(t.create_draft_on(side, Draft::Region(outline.clone().into()))?);
            let revision = None;
            made.push(t.create_draft_on(
                side,
                Draft::Cloud {
                    outline,
                    revision,
                    number_at: None,
                },
            )?);
            let points = vec![at(50.0, 20.0), at(90.0, 20.0)];
            let line = Draft::Line {
                points,
                bulges: vec![],
                dashed: false,
            };
            made.push(t.create_draft_on(side, line)?);
            Ok(())
        });
        let [region, cloud, line] = made[..] else {
            panic!()
        };
        let edit = |ui: &mut Ui, id| {
            // From somewhere else, so that it has to come to the front itself.
            let plan = *ui.0.plans.keys().next().unwrap();
            ui.0.dock.open(Panel::Plan(plan));
            ui.0.sync_views();
            let edit = Message::Properties(properties::Message::EditBoundary(id));
            let _ = ui.0.update(edit);
            assert!(ui.0.is_sketching(), "{}", ui.0.status());
        };
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Sheet(id, m)));
        let click = |ui: &mut Ui, x, y| {
            let pointer = Pointer {
                at: at(x, y),
                reach: 2.0,
                orthogonal: false,
            };
            send(ui, sheet::Message::Sketching(pointer));
            send(ui, sheet::Message::Sketched(pointer, Choice::Replace));
        };
        let mode = |ui: &mut Ui, mode| {
            let _ =
                ui.0.update(Message::Sketch(sketch_options::Message::Mode(mode)));
        };
        // The side on the right goes, and a point takes its place.
        for id_of in [region, cloud] {
            edit(&mut ui, id_of);
            assert!(ui.0.dock.is_visible(Panel::Sheet(id)));
            click(&mut ui, 90.0, 65.0);
            ui.0.run(Command::Delete);
            ui.choose("✓ Finish");
            assert!(ui.0.is_sketching(), "open on one side");
            mode(&mut ui, SketchMode::Draw(Shape::Line));
            for (x, y) in [(90.0, 50.0), (110.0, 65.0), (90.0, 80.0)] {
                click(&mut ui, x, y);
            }
            ui.choose("✓ Finish");
            assert!(!ui.0.is_sketching(), "{}", ui.0.status());
            let points = ui.0.doc.drafted_points(id_of);
            assert_eq!(points.len(), 5);
            assert!(points.contains(&at(110.0, 65.0)), "{points:?}");
        }
        // A cloud is scalloped already, and has no curves of its own.
        edit(&mut ui, cloud);
        click(&mut ui, 50.0, 65.0);
        ui.0.run(Command::Delete);
        mode(&mut ui, SketchMode::Draw(Shape::EndsArc));
        for (x, y) in [(50.0, 50.0), (50.0, 80.0), (40.0, 65.0)] {
            click(&mut ui, x, y);
        }
        ui.choose("✓ Finish");
        assert!(ui.0.status().contains("straight"), "{}", ui.0.status());
        ui.choose("✗ Cancel");

        // As long as is typed.
        edit(&mut ui, line);
        mode(&mut ui, SketchMode::Draw(Shape::Line));
        click(&mut ui, 90.0, 20.0);
        let pointer = Pointer {
            at: at(90.0, 33.0),
            reach: 2.0,
            orthogonal: false,
        };
        send(&mut ui, sheet::Message::Sketching(pointer));
        ui.type_keys("25");
        ui.named(key::Named::Enter);
        ui.choose("✓ Finish");
        let points = ui.0.doc.drafted_points(line);
        assert_eq!(points.len(), 3, "{}", ui.0.status());
        assert!((points[2].y - 45.0).abs() < 0.01, "{points:?}");

        // Matchlines are changed on their plan.
        ui.0.run(Command::Select);
        let plan = *ui.0.plans.keys().next().unwrap();
        ui.0.dock.open(Panel::Plan(plan));
        ui.0.sync_views();
        let middle = (a.x + b.x) / 2.0;
        ui.0.run(Command::Draft(DraftKind::Matchline));
        ui.click(Point::new(middle, a.y - 30.0));
        ui.click(Point::new(middle, b.y + 30.0));
        ui.named(key::Named::Enter);
        ui.0.run(Command::Select);
        let all = ui.0.doc.annotations(plan, &ui.0.model).into_iter();
        let mut all = all.map(|(id, _)| id);
        let is_match =
            |id: &ElementId| matches!(ui.0.doc.draft(*id), Some(Draft::Matchline { .. }));
        let matchline = all.find(is_match).unwrap();
        edit(&mut ui, matchline);
        mode(&mut ui, SketchMode::Draw(Shape::Line));
        ui.click(Point::new(middle, b.y + 30.0));
        ui.click(Point::new(middle + 60.0, b.y + 30.0));
        ui.choose("✓ Finish");
        assert_eq!(
            ui.0.doc.drafted_points(matchline).len(),
            3,
            "{}",
            ui.0.status()
        );
    }

    #[test]
    fn types_are_matched_by_clicking() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let left = Point::new(a.x, middle.y + 30.0);
        let right = Point::new(b.x, middle.y + 30.0);
        ui.click(left);
        let first = *ui.0.view.selected.first().unwrap();
        let of = |ui: &Ui, id| ui.0.doc.type_of(id).unwrap();
        let usual = of(&ui, first);
        let types = ui.0.doc.types_in(Category::Walls);
        let structured = |id: &ElementId| ui.0.doc.structure(*id).is_ok();
        let other = types.into_iter().filter(structured).find(|t| *t != usual);
        let other = other.unwrap();
        ui.0.change("Type", |t| t.change_type(first, other));

        // From what is selected, to one that is clicked.
        ui.type_keys("ma");
        assert_eq!(ui.selected(), 0);
        assert!(ui.0.status().contains("to be like"), "{}", ui.0.status());
        let count = |ui: &Ui, kind| ui.0.doc.instances_of(kind).len();
        assert_eq!((count(&ui, other), count(&ui, usual)), (1, 3));
        ui.click(right);
        assert_eq!(
            (count(&ui, other), count(&ui, usual)),
            (2, 2),
            "{}",
            ui.0.status()
        );
        assert_eq!(ui.selected(), 0);

        // All that is in a box, as one step that can be taken back.
        let corner = |x: f32, y: f32| Point::new(x, y);
        let (low, high) = (
            corner(a.x.min(b.x) - 25.0, a.y.min(b.y) - 25.0),
            corner(a.x.max(b.x) + 25.0, a.y.max(b.y) + 25.0),
        );
        ui.drag(low, high, keyboard::Modifiers::empty());
        assert_eq!(count(&ui, other), 4, "{}", ui.0.status());
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(count(&ui, other), 2);

        // Esc goes back a step at a time, and then clicks select again.
        ui.named(key::Named::Escape);
        assert!(
            ui.0.status().starts_with("Click something"),
            "{}",
            ui.0.status()
        );
        ui.named(key::Named::Escape);
        assert!(ui.0.matching.is_none());
        ui.click(left);
        assert_eq!(ui.selected(), 1);
    }

    #[test]
    fn writing_on_an_elevation_is_mirrored() {
        use paramaxis_core::{Draft, Note, Point2, Side};
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let source = Source::Facing(Facing::South);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        let side = Side::Facing(Facing::South);
        let at = Point2::new;
        let mut note = None;
        ui.0.change("Note", |t| {
            let text = Draft::Text(Note::new(at(-3000.0, 1000.0), "Render"));
            note = Some(t.create_draft_on(side, text)?);
            Ok(())
        });
        ui.0.select(note);
        ui.0.run(Command::Modify(Op::MirrorDraw));
        if let Some(Tool::Modify(tool)) = &mut ui.0.tool {
            tool.settings.copy = false;
        }
        for to in [at(-2000.0, 7000.0), at(-2000.0, 9000.0)] {
            let sent = elevation::Message::Drawing(to, 10.0);
            let _ = ui.0.update(Message::Elevation(source, sent));
            let sent = elevation::Message::Drew(to, 10.0);
            let _ = ui.0.update(Message::Elevation(source, sent));
        }
        let moved = ui.0.doc.note(note.unwrap()).unwrap().at;
        assert!(
            (moved.x + 1000.0).abs() < 0.01,
            "{moved:?} {}",
            ui.0.status()
        );
        assert!((moved.y - 1000.0).abs() < 0.01);
    }

    #[test]
    fn heights_are_put_on_elevations() {
        use paramaxis_core::{Annotation, Point2, Side};
        let mut ui = Ui::with(sample::floors(2).unwrap());
        let source = Source::Facing(Facing::South);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        ui.0.run(Command::Draft(DraftKind::Spot));
        let at = Point2::new;
        let z = ui.0.doc.elevation(ui.0.doc.levels()[1]).unwrap();
        let mut click = |to: Point2| {
            let sent = elevation::Message::Drawing(to, 60.0);
            let _ = ui.0.update(Message::Elevation(source, sent));
            let Some(Tool::Draft(tool, _)) = &ui.0.tool else {
                panic!()
            };
            let seen = tool.preview().unwrap().label.clone().unwrap();
            let sent = elevation::Message::Drew(to, 60.0);
            let _ = ui.0.update(Message::Elevation(source, sent));
            seen
        };
        // Near the level, so just as high, and then level with it.
        assert_eq!(
            click(at(-2000.0, z + 30.0)).1,
            format!("{:+.3}", z / 1000.0)
        );
        click(at(-4000.0, z + 400.0));
        // Where there is nothing, the place itself.
        assert_eq!(
            click(at(-2000.0, z + 700.0)).1,
            format!("{:+.3}", (z + 700.0) / 1000.0)
        );
        click(at(-4000.0, z + 2000.0));
        let side = Side::Facing(Facing::South);
        let all = ui.0.doc.written_on(side, 100.0, &ui.0.model);
        let labels: Vec<_> = all
            .iter()
            .filter_map(|(_, a)| match a {
                Annotation::Drawn(_, drawn) => drawn.label.clone(),
                _ => None,
            })
            .map(|(at, _)| (at.x, (at.y - z).round()))
            .collect();
        // Those that depend on nothing come first.
        assert_eq!(labels, [(-4000.0, 2000.0), (-4000.0, 220.0)]);
    }

    #[test]
    fn angles_and_slopes_are_put_on_elevations() {
        use paramaxis_core::{Boundary, CurveSays, Draft, Point2, Side, SpotSays};
        let at = Point2::new;
        let mut doc = paramaxis_core::starter::empty().unwrap();
        let (mut roof, mut vault) = (None, None);
        // Of a quarter of a circle.
        let half = 3000.0 * std::f64::consts::FRAC_1_SQRT_2;
        doc.transact("Roofs", |t| {
            let (kind, level) = (t.types_in(Category::Roofs)[0], t.levels()[1]);
            let pitch = Some(std::f64::consts::FRAC_PI_6);
            let boundary = Boundary {
                loops: vec![vec![
                    at(0.0, 0.0),
                    at(8000.0, 0.0),
                    at(8000.0, 6000.0),
                    at(0.0, 6000.0),
                ]],
                slopes: vec![vec![None, pitch, None, pitch]],
                ..Boundary::default()
            };
            roof = Some(t.create_slab(kind, level, 0.0, boundary)?);
            let across = paramaxis_core::Line2::new(at(0.0, 0.0), at(1000.0, 0.0));
            let shape = [
                at(13_000.0 - half, 0.0),
                at(13_000.0, 3000.0 - half),
                at(13_000.0 + half, 0.0),
            ];
            vault = Some(t.create_extruded_roof(kind, level, across, &shape, 5000.0, true)?);
            Ok(())
        })
        .unwrap();
        let mut ui = Ui::with(doc);
        let source = Source::Facing(Facing::South);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        let z = ui.0.doc.elevation(ui.0.doc.levels()[1]).unwrap();
        let slab = &ui.0.model.slabs()[&roof.unwrap()];
        let top = slab.bottom + slab.thickness;
        // On the slope to the left, so far in from its edge.
        let rise = std::f64::consts::FRAC_PI_6.tan();
        let slope = |x: f64| at(x, top + x * rise);
        let click = |ui: &mut Ui, to: Point2| {
            for sent in [
                elevation::Message::Drawing(to, 40.0),
                elevation::Message::Drew(to, 40.0),
            ] {
                let _ = ui.0.update(Message::Elevation(source, sent));
            }
        };
        let made = |ui: &Ui| -> Vec<Draft> {
            let side = Side::Facing(Facing::South);
            let all = ui.0.doc.written_on(side, 100.0, &ui.0.model);
            let all = all.into_iter().filter_map(|(id, _)| ui.0.doc.draft(id));
            all.cloned().collect()
        };
        let says = |ui: &Ui| {
            let side = Side::Facing(Facing::South);
            let all = ui.0.doc.written_on(side, 100.0, &ui.0.model);
            let texts = all.into_iter().filter_map(|(_, a)| match a {
                paramaxis_core::Annotation::Drawn(_, drawn) => Some(drawn.label?.1),
                _ => None,
            });
            texts.collect::<Vec<_>>()
        };
        ui.0.run(Command::Draft(DraftKind::Angle));
        // Where there is nothing, it says so.
        click(&mut ui, at(4000.0, z + 9000.0));
        assert!(ui.0.status().contains("no edge"), "{}", ui.0.status());
        click(&mut ui, slope(2000.0));
        click(&mut ui, at(-3000.0, z));
        click(&mut ui, at(5000.0, z + 900.0));
        assert_eq!(says(&ui), ["30°"]);
        ui.0.run(Command::Draft(DraftKind::Slope));
        click(&mut ui, slope(2500.0));
        ui.0.run(Command::Draft(DraftKind::Spot));
        click(&mut ui, slope(1500.0));
        click(&mut ui, at(0.0, z + 3000.0));
        ui.0.run(Command::Draft(DraftKind::Coordinates));
        click(&mut ui, slope(1000.0));
        click(&mut ui, at(-2000.0, z + 1500.0));
        ui.0.run(Command::Draft(DraftKind::Radius));
        click(&mut ui, slope(1000.0));
        assert!(ui.0.status().contains("no curved"), "{}", ui.0.status());
        click(&mut ui, at(13_000.0, z + 3000.0 - half));
        click(&mut ui, at(13_500.0, z + 5000.0));
        let height = format!("{:+.3}", slope(1500.0).y / 1000.0);
        let expected = ["30°", "30°", &height, "E 1.000  N 0.000", "R 3000"];
        assert_eq!(says(&ui), expected);
        assert!(matches!(
            made(&ui)[4],
            Draft::SideRadius {
                says: CurveSays::Radius,
                ..
            }
        ));
        // Properties offer what else there is to say.
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        let side = Side::Facing(Facing::South);
        let all = ui.0.doc.written_on(side, 100.0, &ui.0.model);
        ui.0.select(Some(all[1].0));
        ui.act(|s| drop(s.find("Shows").unwrap()));
        let to = properties::Measured::Spot(SpotSays::Triangle);
        let _ =
            ui.0.update(Message::Properties(properties::Message::Measured(
                all[1].0, to,
            )));
        assert!(matches!(
            made(&ui)[1],
            Draft::SideSpot {
                says: SpotSays::Triangle,
                ..
            }
        ));
    }

    #[test]
    fn tags_are_kept_off_each_other() {
        use crate::tag_all::Message as M;
        use paramaxis_core::{PasteOn, Point2, TopConstraint};
        let mut ui = Ui::with(paramaxis_core::starter::empty().unwrap());
        let mut posts = vec![];
        ui.0.change("Posts", |t| {
            let (kind, level) = (t.types_in(Category::StructuralColumns)[0], t.levels()[0]);
            let top = TopConstraint::Unconnected { height: 3000.0 };
            for x in [0.0, 300.0, 600.0] {
                posts.push(t.create_post(kind, level, top, Point2::new(x, 0.0), 0.0)?);
            }
            Ok(())
        });
        let view = ui.0.front_plan().unwrap();
        let on = PasteOn::Plan(view);
        let places = |ui: &Ui| -> Vec<Point2> {
            let tags = ui.0.doc.tags_on(on).into_iter();
            tags.map(|t| ui.0.doc.tag_at(t, on).unwrap()).collect()
        };
        let nearest = |all: &[Point2]| {
            let gap = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y);
            let pairs = [(0, 1), (1, 2), (0, 2)];
            let gaps = pairs.map(|(i, j)| gap(all[i], all[j]));
            gaps.into_iter().fold(f64::MAX, f64::min)
        };
        let tag_all = |ui: &mut Ui, apart: bool| {
            ui.0.run(Command::TagAll);
            let _ =
                ui.0.update(Message::Review(review::Message::Tags(M::Apart(apart))));
            ui.choose("Add tags");
            assert_eq!(ui.0.status(), "Added 3 tags.");
        };
        tag_all(&mut ui, false);
        assert!((nearest(&places(&ui)) - 300.0).abs() < 1.0);
        // The button moves them later, unless it is told of only some.
        let first = ui.0.doc.tags_on(on)[0];
        ui.0.select(Some(first));
        ui.choose("Annotate");
        ui.choose("Arrange tags");
        assert_eq!(ui.0.status(), "Moved 1 tag.");
        ui.0.select(None);
        ui.0.run(Command::TagsApart);
        assert_eq!(ui.0.status(), "Moved 1 tag.");
        assert!(nearest(&places(&ui)) > 490.0);
        ui.0.run(Command::TagsApart);
        assert!(ui.0.status().contains("already"), "{}", ui.0.status());
        // Or they start so, in one step.
        ui.0.doc.undo(3);
        ui.0.model_changed();
        assert!(places(&ui).is_empty());
        tag_all(&mut ui, true);
        assert!(nearest(&places(&ui)) > 490.0);
        ui.0.doc.undo(1);
        assert!(places(&ui).is_empty());
    }

    #[test]
    fn symbols_are_put_on_drawings_and_changed() {
        use crate::family::{Message as M, Slot};
        use paramaxis_core::{Draft, Point2, SolidShape};
        let (mut ui, [a, _]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let signs = |ui: &Ui| -> Vec<ElementId> {
            let types = ui.0.doc.types_in(Category::Symbols).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        ui.choose("Annotate");
        ui.choose("Symbol");
        ui.named(key::Named::Space);
        ui.click(Point::new(a.x + 60.0, a.y + 60.0));
        let [first] = signs(&ui)[..] else {
            panic!("{}", ui.0.status());
        };
        let turned = |ui: &Ui| match ui.0.doc.draft(first) {
            Some(Draft::Sign { turn, .. }) => turn.to_degrees(),
            other => panic!("{other:?}"),
        };
        assert!((turned(&ui) - 90.0).abs() < 1e-6);
        ui.choose("Scale bar");
        ui.click(Point::new(a.x + 60.0, a.y + 120.0));
        let view = ui.0.front_plan().unwrap();
        let bars = |ui: &Ui| {
            let all = ui.0.doc.annotations(view, &ui.0.model).into_iter();
            let bars =
                all.filter(|(id, _)| matches!(ui.0.doc.draft(*id), Some(Draft::ScaleBar { .. })));
            bars.count()
        };
        assert_eq!(bars(&ui), 1, "{}", ui.0.status());
        // Another of the same kind starts from the one that is picked.
        ui.0.run(Command::Select);
        ui.0.set_selection([first].into());
        ui.0.run(Command::CreateSimilar);
        assert!(matches!(&ui.0.tool, Some(Tool::Draft(t, _)) if t.kind == DraftKind::Sign));
        // One of one's own opens to be drawn, at sizes on paper.
        ui.choose("New…");
        let kind = ui.0.sign.unwrap();
        let family = ui.0.doc.family_of(kind).unwrap();
        assert_eq!(ui.0.doc.category(family), Ok(Category::Symbols));
        ui.centre_of("Parts, in millimetres on paper or formulas");
        for message in [
            M::AddPart(crate::family::PartKind::Words),
            M::Typed(Slot::Says(2), "No. {Letter}".into()),
            M::Submitted,
        ] {
            let _ = ui.0.update(Message::Family(family, message));
        }
        let solids = ui.0.doc.solids(family).unwrap();
        assert!(matches!(
            &solids[2].shape,
            SolidShape::Words { height, says, .. } if height == "2.5" && says == "No. {Letter}"
        ));
        // It is what the tool goes on with, and it can say what is typed.
        ui.0.run(Command::Draft(DraftKind::Sign));
        assert!(matches!(&ui.0.tool, Some(Tool::Draft(t, _)) if t.item == Some(kind)));
        let mut made = None;
        ui.0.change("Place", |t| {
            let at = Point2::new(500.0, 500.0);
            let sign = Draft::Sign {
                kind,
                at,
                turn: 0.0,
                mirrored: false,
            };
            made = Some(t.create_draft(view, sign)?);
            Ok(())
        });
        ui.0.run(Command::Select);
        ui.0.set_selection([made.unwrap()].into());
        ui.enter("Letter", "Q");
        ui.named(key::Named::Enter);
        let words = ui.0.doc.family_words(kind, made).unwrap();
        assert_eq!(words[1].says, "No. Q", "{}", ui.0.status());
    }

    #[test]
    fn things_are_mirrored_about_lines_picked_anywhere() {
        use paramaxis_core::{Draft, Line2, Note, Point2, Side};
        let mut ui = Ui::with(sample::floors(1).unwrap());
        ui.0.add_sheet();
        let sheet = ui.0.sheet_in_hand().unwrap();
        let source = Source::Facing(Facing::South);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        let at = Point2::new;
        let text = |x, y| Draft::Text(Note::new(at(x, y), "Render"));
        let line = |x| Draft::Line {
            points: vec![at(x, 0.0), at(x, 9000.0)],
            dashed: false,
            bulges: vec![],
        };
        let south = Side::Facing(Facing::South);
        let mut notes = vec![];
        ui.0.change("Notes", |t| {
            notes.push(t.create_draft_on(south, text(-3000.0, 7000.0))?);
            t.create_draft_on(south, line(-2000.0))?;
            notes.push(t.create_draft_on(Side::Sheet(sheet), text(100.0, 100.0))?);
            t.create_draft_on(Side::Sheet(sheet), line(150.0))?;
            Ok(())
        });
        let pick = |ui: &mut Ui, note| {
            ui.0.select(Some(note));
            ui.0.run(Command::Modify(Op::MirrorPick));
            if let Some(Tool::Modify(tool)) = &mut ui.0.tool {
                tool.settings.copy = false;
            }
        };
        let on_side = |ui: &mut Ui, to, reach| {
            let sent = elevation::Message::Drawing(to, reach);
            let _ = ui.0.update(Message::Elevation(source, sent));
            let sent = elevation::Message::Drew(to, reach);
            let _ = ui.0.update(Message::Elevation(source, sent));
        };
        let x_of = |ui: &Ui, note| ui.0.doc.note(note).unwrap().at.x;
        pick(&mut ui, notes[0]);
        // Nothing is there.
        on_side(&mut ui, at(-2500.0, 8500.0), 50.0);
        assert_eq!(x_of(&ui, notes[0]), -3000.0);
        on_side(&mut ui, at(-1980.0, 8500.0), 50.0);
        let x = x_of(&ui, notes[0]);
        assert!((x + 1000.0).abs() < 0.01, "{x} {}", ui.0.status());

        // About the end of the building, which nobody drew.
        let outline = |ui: &Ui| {
            let shown = &ui.0.elevations[&source];
            let near = |x: f64| shown.lines_near(&ui.0.scene, at(x, 1500.0), 30.0);
            let upright = |l: &Line2| (l.start.x - l.end.x).abs() < 0.01;
            let found = (-200..400).find_map(|i| {
                let x = f64::from(i) * 50.0;
                let mut lines = near(x).into_iter().filter(upright);
                lines.find(|l| (l.start.x - x).abs() <= 30.0 && l.start.x != -2000.0)
            });
            found.expect("an edge of a wall").start.x
        };
        let edge = outline(&ui);
        pick(&mut ui, notes[0]);
        on_side(&mut ui, at(edge, 1500.0), 30.0);
        let now = x_of(&ui, notes[0]);
        assert!((now - (2.0 * edge - x)).abs() < 0.1, "{edge} {x} {now}");

        let panel = Panel::Sheet(sheet);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        pick(&mut ui, notes[1]);
        let to = at(149.5, 120.0);
        ui.0.update_sheet(sheet, sheet::Message::Drawing(to, 1.0));
        ui.0.update_sheet(sheet, sheet::Message::Drew(to, 1.0));
        let x = x_of(&ui, notes[1]);
        assert!((x - 200.0).abs() < 0.01, "{x} {}", ui.0.status());
    }

    #[test]
    fn what_is_copied_is_pasted_in_the_next_project() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls);
        ui.0.run(Command::Clip);
        let doc = sample::empty().unwrap();
        let files = Files::new(&doc);
        ui.0.replace_document(doc, files);
        assert_eq!(ui.walls().len(), 0);
        ui.0.run(Command::Paste);
        ui.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert_eq!(ui.walls().len(), 4, "{}", ui.0.status());
        assert_eq!(ui.selected(), 4);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(ui.walls().len(), 0);
    }

    #[test]
    fn what_is_pasted_is_turned_and_held_by_its_corners() {
        use paramaxis_core::Point2;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let size = |ui: &Ui, ids: &BTreeSet<ElementId>| {
            let points: Vec<_> = ids
                .iter()
                .flat_map(|id| ui.0.doc.plan_extent(*id))
                .collect();
            let low = |f: fn(&Point2) -> f64| points.iter().map(f).fold(f64::MAX, f64::min);
            let high = |f: fn(&Point2) -> f64| points.iter().map(f).fold(f64::MIN, f64::max);
            [low(|p| p.x), low(|p| p.y), high(|p| p.x), high(|p| p.y)]
        };
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        let was = size(&ui, &walls);
        ui.0.set_selection(walls.clone());
        ui.0.run(Command::Clip);
        ui.0.run(Command::Paste);
        assert!(
            ui.0.status().contains("Space turns it"),
            "{}",
            ui.0.status()
        );
        // By its lowest corner to the left, once it has been turned.
        ui.named(key::Named::Tab);
        let at = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.move_to(at);
        ui.named(key::Named::Space);
        ui.move_to(at);
        ui.click(at);
        assert_eq!(ui.walls().len(), 8, "{}", ui.0.status());
        let made = (*ui.0.view.selected).clone();
        let now = size(&ui, &made);
        let (wide, deep) = (was[2] - was[0], was[3] - was[1]);
        assert!((wide - deep).abs() > 100.0, "{was:?}");
        assert!((now[2] - now[0] - deep).abs() < 0.01, "{was:?} {now:?}");
        assert!((now[3] - now[1] - wide).abs() < 0.01, "{was:?} {now:?}");
        // That corner is now the lowest to the right, where the click was.
        let middle = [(was[0] + was[2]) / 2.0, (was[1] + was[3]) / 2.0];
        assert!((now[2] - middle[0]).abs() < 60.0, "{now:?} {middle:?}");
        assert!((now[1] - middle[1]).abs() < 60.0, "{now:?} {middle:?}");
    }

    #[test]
    fn what_is_copied_is_pasted_in_another_window() {
        let name = format!("paramaxis-copied-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let file = folder.join("copied.json");
        let shared = || crate::pasting::Shared::at(Some(file.clone()));
        let (mut ui, [a, b]) = room();
        let mut other = Ui::with(sample::empty().unwrap());
        (ui.0.shared, other.0.shared) = (shared(), shared());
        assert!(!other.0.has_copied());
        other.0.run(Command::Paste);
        assert_eq!(other.0.status(), "Nothing has been copied yet.");

        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let walls: BTreeSet<_> = ui.0.model.walls().keys().copied().collect();
        ui.0.set_selection(walls);
        ui.0.run(Command::Clip);
        assert_eq!(ui.0.status(), "Copied 4 elements.");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "only its owner can read it");
        }

        // The button can be pressed once the window is in front.
        assert!(!other.0.has_copied());
        let _ = other.0.update(Message::Focused);
        assert!(other.0.has_copied());
        other.0.run(Command::Paste);
        other.click(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
        assert_eq!(other.walls().len(), 4, "{}", other.0.status());

        // Whichever copied last is what both have, and one's own copies are
        // still known to be so.
        let one = *other.0.model.walls().keys().next().unwrap();
        other.0.select(Some(one));
        other.0.run(Command::Cut);
        other.0.run(Command::PasteInPlace);
        assert!(
            other.0.model.walls().contains_key(&one),
            "{}",
            other.0.status()
        );
        ui.0.run(Command::PasteInPlace);
        assert_eq!(ui.walls().len(), 5, "{}", ui.0.status());

        // What cannot be read is said to be so, and what was there is kept.
        std::fs::write(&file, "{").unwrap();
        ui.0.run(Command::Paste);
        assert!(
            ui.0.status().contains("cannot be read"),
            "{}",
            ui.0.status()
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn notes_look_the_same_from_another_window() {
        use paramaxis_core::{Draft, Note, Point2, Side};
        let name = format!("paramaxis-copied-notes-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let shared = || crate::pasting::Shared::at(Some(folder.join("copied.json")));
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.0.add_sheet();
        let sheet = ui.0.sheet_in_hand().unwrap();
        let plan = ui.0.doc.views()[0].0;
        for side in [Some(Side::Sheet(sheet)), None] {
            (ui.0.shared, ui.0.clip) = (shared(), None);
            let mut note = None;
            ui.0.change("Note", |t| {
                let text = Note::new(Point2::new(100.0, 100.0), "Do not scale");
                note = Some(match side {
                    Some(side) => t.create_draft_on(side, Draft::Text(text))?,
                    None => t.create_note(plan, text)?,
                });
                Ok(())
            });
            if side.is_none() {
                ui.0.open_view(Panel::Plan(plan));
            }
            ui.0.select(note);
            ui.0.run(Command::Clip);
            let ours = ui.0.clip.clone().unwrap();
            let mut other = Ui::with(sample::empty().unwrap());
            other.0.shared = shared();
            other.0.run(Command::Paste);
            let theirs = other.0.clip.clone().unwrap();
            assert_eq!(theirs.look().len(), 1);
            assert_eq!(format!("{:?}", theirs.look()), format!("{:?}", ours.look()));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn writing_is_copied_from_sheet_to_sheet() {
        use paramaxis_core::{Draft, Note, Point2, Side};
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.0.add_sheet();
        let first = ui.0.sheet_in_hand().unwrap();
        let mut note = None;
        ui.0.change("Note", |t| {
            let text = Draft::Text(Note::new(Point2::new(100.0, 100.0), "Do not scale"));
            note = Some(t.create_draft_on(Side::Sheet(first), text)?);
            Ok(())
        });
        ui.0.select(note);
        ui.0.run(Command::Clip);
        ui.0.add_sheet();
        let second = ui.0.sheet_in_hand().unwrap();
        ui.0.run(Command::Paste);
        assert_eq!(ui.0.status(), ui.0.tool.as_ref().unwrap().prompt());
        let at = Point2::new(200.0, 150.0);
        ui.0.update_sheet(second, sheet::Message::Drawing(at, 1.0));
        ui.0.update_sheet(second, sheet::Message::Drew(at, 1.0));
        let notes = ui.0.doc.notes();
        assert_eq!(notes.len(), 2, "{}", ui.0.status());
        assert_eq!(notes[1].2.at, at);
        assert_eq!(ui.0.doc.drafted_side(notes[1].0), Some(Side::Sheet(second)));
    }

    #[test]
    fn writing_on_a_sheet_is_boxed_turned_and_copied() {
        use paramaxis_core::{Draft, Note, Point2, Side};
        let (mut ui, _) = room();
        let walls = ui.0.doc.types_in(Category::Walls).into_iter();
        let wall = walls.flat_map(|t| ui.0.doc.instances_of(t)).next().unwrap();
        let before = ui.0.doc.plan_extent(wall);
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        let side = Side::Sheet(id);
        let at = Point2::new(100.0, 100.0);
        let mut made = vec![];
        ui.0.change("Draw", |t| {
            let text = Draft::Text(Note::new(at, "Do not scale"));
            made.push(t.create_draft_on(side, text)?);
            let points = vec![Point2::new(100.0, 120.0), Point2::new(140.0, 120.0)];
            let line = Draft::Line {
                points,
                bulges: vec![],
                dashed: false,
            };
            made.push(t.create_draft_on(side, line)?);
            Ok(())
        });
        let [note, line] = made[..] else { panic!() };
        ui.move_to(PLAN);
        let size = ui.0.sheets[&id].seen.get();
        let view = ui.0.sheets[&id].transform(size);
        let screen = |x, y| in_pane(view.to_screen(Point2::new(x, y), size), size);

        // All of both to the right, and only what it touches to the left.
        ui.drag(
            screen(90.0, 130.0),
            screen(150.0, 90.0),
            keyboard::Modifiers::empty(),
        );
        assert_eq!(ui.selected(), 2);
        ui.drag(
            screen(90.0, 130.0),
            screen(120.0, 110.0),
            keyboard::Modifiers::empty(),
        );
        assert_eq!(ui.selected(), 0);
        ui.drag(
            screen(120.0, 130.0),
            screen(90.0, 110.0),
            keyboard::Modifiers::empty(),
        );
        assert!(ui.selected() == 1 && ui.0.view.selected.contains(&line));
        ui.drag(
            screen(90.0, 105.0),
            screen(150.0, 95.0),
            keyboard::Modifiers::CTRL,
        );
        assert_eq!(ui.selected(), 2);

        // Turned a quarter round its middle, by typing how far.
        ui.0.select(Some(line));
        ui.0.run(Command::Modify(Op::Rotate));
        ui.move_to(screen(130.0, 120.0));
        ui.type_keys("90");
        ui.named(key::Named::Enter);
        let ends = ui.0.doc.drafted_points(line);
        let near = |p: Point2, x: f64, y: f64| (p.x - x).hypot(p.y - y) < 0.01;
        assert!(
            near(ends[0], 120.0, 100.0) && near(ends[1], 120.0, 140.0),
            "{ends:?}"
        );

        // A copy so far to the right, shown before it is there.
        ui.0.select(Some(note));
        ui.0.run(Command::Modify(Op::Copy));
        ui.click(screen(200.0, 60.0));
        ui.move_to(screen(230.0, 60.0));
        let Some(Tool::Modify(tool)) = &ui.0.tool else {
            panic!()
        };
        assert_eq!(tool.drawn().len(), 1);
        ui.type_keys("25");
        ui.named(key::Named::Enter);
        let notes = ui.0.doc.notes();
        assert_eq!(notes.len(), 2, "{}", ui.0.status());
        assert!(near(notes[1].2.at, 125.0, 100.0), "{:?}", notes[1].2.at);
        assert_eq!(ui.0.doc.drafted_side(notes[1].0), Some(side));

        // Places on a sheet say nothing of where walls are.
        ui.named(key::Named::Escape);
        ui.0.select(Some(wall));
        ui.0.run(Command::Modify(Op::Move));
        ui.click(screen(200.0, 60.0));
        assert!(
            ui.0.status().contains("not all that is selected"),
            "{}",
            ui.0.status()
        );
        ui.click(screen(230.0, 60.0));
        assert_eq!(ui.0.doc.plan_extent(wall), before);
    }

    #[test]
    fn leaders_of_notes_are_changed_in_place() {
        use paramaxis_core::Point2;
        let (mut ui, [a, _]) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.front_plan().unwrap();
        ui.move_to(PLAN);
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let screen = |q| in_pane(view.to_screen(q, size), size);
        // Bold while it is first typed.
        ui.0.run(Command::Note);
        ui.click(Point::new(a.x + 60.0, a.y - 60.0));
        ui.key("b", keyboard::Modifiers::COMMAND);
        ui.type_keys("Seal");
        ui.choose("B");
        ui.type_keys(" here");
        ui.named(key::Named::Enter);
        ui.named(key::Named::Escape);
        let (id, _, note) = ui.0.doc.notes()[0];
        assert_eq!(note.text, "Seal here");
        assert!(note.look_of(0..4).bold && !note.look_of(4..9).bold);

        ui.0.select(Some(id));
        ui.choose("Add on left");
        ui.choose("Add on right");
        let note = |ui: &Ui| ui.0.doc.note(id).unwrap().clone();
        assert_eq!(note(&ui).leaders().count(), 2);
        let tip = note(&ui).leader[0];
        let to = Point2::new(tip.x + 300.0, tip.y - 400.0);
        let (from, onto) = (screen(tip), screen(to));
        ui.drag(from, onto, keyboard::Modifiers::empty());
        let moved = note(&ui).leader[0];
        assert!(
            (moved.x - to.x).hypot(moved.y - to.y) < 30.0,
            "{moved:?} {to:?}"
        );
        assert_eq!(ui.selected(), 1);
        ui.choose("Remove last");
        assert_eq!(note(&ui).leaders().count(), 1);
    }

    #[test]
    fn lines_of_tags_are_dragged() {
        use paramaxis_core::Point2;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.front_plan().unwrap();
        ui.move_to(PLAN);
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        ui.0.plans.get_mut(&plan).unwrap().set_view(Some(view));
        let screen = |q| in_pane(view.to_screen(q, size), size);
        let wall = *ui.0.model.walls().keys().next().unwrap();
        let anchor = ui.0.doc.anchor(wall).unwrap();
        // Far enough in to have room for the line.
        let [low, high] = ui.0.model.walls().values().fold(
            [
                Point2::new(f64::MAX, f64::MAX),
                Point2::new(f64::MIN, f64::MIN),
            ],
            |[a, b], w| {
                let l = w.geometry.location_line;
                let (x, y) = ([l.start.x, l.end.x], [l.start.y, l.end.y]);
                [
                    Point2::new(a.x.min(x[0]).min(x[1]), a.y.min(y[0]).min(y[1])),
                    Point2::new(b.x.max(x[0]).max(x[1]), b.y.max(y[0]).max(y[1])),
                ]
            },
        );
        let at = Point2::new((low.x + high.x) / 2.0, (low.y + high.y) / 2.0);
        let mut tag = None;
        ui.0.change("Tag", |t| {
            tag = Some(t.create_tag(plan, wall, at, true)?);
            Ok(())
        });
        let tag = tag.unwrap();
        ui.0.select(Some(tag));
        let line = |ui: &Ui| ui.0.doc.tag_line(tag).unwrap();
        let off = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y);
        let share = |t: f64, u: f64| {
            Point2::new(low.x + (high.x - low.x) * t, low.y + (high.y - low.y) * u)
        };
        let none = keyboard::Modifiers::empty();
        let end = share(0.3, 0.2);
        ui.drag(screen(anchor), screen(end), none);
        assert!(off(line(&ui).end.unwrap(), end) < 60.0, "{:?}", line(&ui));
        assert_eq!(ui.selected(), 1);
        // The other dot, halfway along, bends it.
        let now = line(&ui).end.unwrap();
        let half = Point2::new((at.x + now.x) / 2.0, (at.y + now.y) / 2.0);
        let bend = share(0.25, 0.75);
        ui.drag(screen(half), screen(bend), none);
        assert!(
            off(line(&ui).corner.unwrap(), bend) < 200.0,
            "{:?}",
            line(&ui)
        );
        // Straight again there is no corner, and at its wall it follows that.
        ui.drag(screen(line(&ui).corner.unwrap()), screen(half), none);
        assert_eq!(line(&ui).corner, None);
        ui.drag(screen(now), screen(anchor), none);
        assert_eq!(line(&ui).end, None);

        // It is about another wall too once that is clicked.
        let other = *ui.0.model.walls().keys().nth(1).unwrap();
        ui.choose("Point to more…");
        let place = ui.0.doc.anchor(other).unwrap();
        ui.click(screen(place));
        let about = |ui: &Ui| ui.0.doc.tag_hosts(tag).unwrap().len();
        assert_eq!(about(&ui), 2, "{}", ui.0.status());
        ui.click(screen(place));
        assert_eq!(about(&ui), 1, "{}", ui.0.status());
        ui.click(screen(place));
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.0.select(Some(tag));
        ui.choose("Merge lines");
        assert!(ui.0.doc.is_tag_merged(tag));
        ui.choose("Separate lines");
        assert!(!ui.0.doc.is_tag_merged(tag));
    }

    #[test]
    fn spelling_is_checked_and_put_right() {
        use crate::spelling::{Language, Message as M};
        use paramaxis_core::Note;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let view = *ui.0.plans.keys().next().unwrap();
        let mut made = vec![];
        ui.0.change("Notes", |t| {
            for (i, words) in [
                "Insualtion to all walls",
                "Skrim coat, insualtion by by others",
                "insualtion and Zedcor colour",
            ]
            .iter()
            .enumerate()
            {
                let at = paramaxis_core::Point2::new(1000.0 * i as f64, 1000.0);
                made.push(t.create_note(view, Note::new(at, words))?);
            }
            Ok(())
        });
        let says = |ui: &Ui, i: usize| ui.0.doc.note(made[i]).unwrap().text.clone();
        ui.named(key::Named::F7);
        assert_eq!(ui.0.misspelt().len(), 6);
        ui.centre_of("“Insualtion”");
        assert_eq!(ui.0.view.selected.first(), Some(&made[0]));
        ui.choose("Insulation");
        assert_eq!(says(&ui, 0), "Insulation to all walls");
        ui.centre_of("“Skrim”");
        ui.enter("Change To", "Skim");
        assert_eq!(says(&ui, 1), "Skim coat, insualtion by by others");
        ui.choose("Change all");
        assert_eq!(says(&ui, 1), "Skim coat, insulation by by others");
        assert_eq!(says(&ui, 2), "insulation and Zedcor colour");
        ui.choose("Delete one");
        assert_eq!(says(&ui, 1), "Skim coat, insulation by others");
        ui.choose("Add to my words");
        ui.centre_of("Nothing looks wrong. Only text notes are checked.");
        ui.choose("My words (1)");
        ui.choose("zedcor  ×");
        ui.centre_of("“Zedcor”");
        ui.choose("Ignore");
        assert!(ui.0.misspelt().is_empty());
        let _ =
            ui.0.update(Message::Spelling(M::Language(Language::American)));
        ui.centre_of("“colour”");
        ui.choose("Ignore all");
        assert!(ui.0.misspelt().is_empty());
        // Each change can be undone.
        ui.0.travel(history::Message::Undo(1));
        assert_eq!(ui.0.misspelt().len(), 1);
    }

    #[test]
    fn lines_are_picked_and_corners_rounded() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let before = ui.0.model.walls().len();
        ui.type_keys("wa");
        ui.choose("Pick lines");
        ui.click(Point::new((a.x + b.x) / 2.0, a.y));
        assert_eq!(ui.0.model.walls().len(), before + 1, "{}", ui.0.status());
        // Tab takes every wall of the room.
        ui.move_to(Point::new((a.x + b.x) / 2.0, b.y));
        ui.named(key::Named::Tab);
        assert_eq!(ui.wall_tool().preview().len(), 4);
        ui.named(key::Named::Tab);
        assert_eq!(ui.wall_tool().preview().len(), 1);
        ui.choose("Line");
        assert!(!ui.wall_tool().settings.picking);
        ui.named(key::Named::Escape);

        ui.0.run(Command::Slab(Category::Floors));
        ui.choose("Rectangle");
        let corner = |x: f32, y: f32| Point::new(a.x + x, b.y + y);
        ui.click(corner(0.0, 60.0));
        ui.click(corner(160.0, 160.0));
        ui.choose("Fillet");
        ui.enter("Radius", "600");
        ui.click(corner(80.0, 60.0));
        ui.click(corner(0.0, 110.0));
        let Some(Tool::Sketch(sketch)) = &ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        let arc = sketch.lines().into_iter().find_map(|l| l.circle());
        assert!((arc.expect("a round corner").1 - 600.0).abs() < 1e-6);
    }

    #[test]
    fn edges_are_picked_on_elevations_and_sections() {
        use paramaxis_core::{Draft, Line2, Point2, WorkPlane};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let south = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(south));
        ui.move_to(PLAN);
        let on = |ui: &Ui, source: Source, x: f64, y: f64| {
            let elevation = &ui.0.elevations[&source];
            let size = elevation.seen.get();
            in_pane(
                elevation.transform(size).to_screen(Point2::new(x, y), size),
                size,
            )
        };
        let drawn = |ui: &Ui, source: Source| -> Vec<Vec<Point2>> {
            let all = ui.0.doc.drawn_on(source.side().unwrap(), 100.0).into_iter();
            let all = all.filter_map(|(id, ..)| match ui.0.doc.draft(id)? {
                Draft::Line { points, .. } => Some(points.clone()),
                _ => None,
            });
            all.collect()
        };
        // Without the room that there is round it.
        let [low, high] = ui.0.elevations[&south].built();
        let low = Point2::new(low.x + 500.0, low.y + 500.0);
        let high = Point2::new(high.x - 500.0, high.y - 500.0);
        let tall = high.y - low.y;
        ui.0.run(Command::Draft(DraftKind::Line));
        ui.choose("Pick lines");
        let middle = low.y + tall / 2.0;
        // The end of the wall, from its foot to its top.
        ui.click(on(&ui, south, low.x, middle));
        let made = drawn(&ui, south);
        assert_eq!(made.len(), 1, "{}", ui.0.status());
        let ends = [made[0][0], made[0][1]];
        assert!(ends.iter().all(|q| (q.x - low.x).abs() < 1.0), "{ends:?}");
        assert!(
            ((ends[0].y - ends[1].y).abs() - tall).abs() < 1.0,
            "{ends:?}"
        );
        // Some way off the other end, outside it.
        ui.enter("Offset", "400");
        ui.click(on(&ui, south, high.x + 20.0, middle));
        let made = drawn(&ui, south);
        assert!((made[1][0].x - high.x - 400.0).abs() < 1.0, "{made:?}");
        // There is nothing in the middle of it.
        ui.click(on(&ui, south, (low.x + high.x) / 2.0, middle));
        assert_eq!(drawn(&ui, south).len(), 2);

        // A section takes the whole outline of what it cuts.
        let wall = ui.0.model.walls().values().next().unwrap().geometry;
        let (x, y) = wall.location_line.direction_at(0.0);
        let at = wall.centerline.at(wall.centerline.length() / 2.0);
        let across = |by: f64| Point2::new(at.x - y * by, at.y + x * by);
        let mut cut = None;
        ui.0.change("Section", |t| {
            cut = Some(t.create_section(Line2::new(across(-900.0), across(900.0)), 500.0)?);
            Ok(())
        });
        let cut = Source::Section(cut.unwrap());
        ui.0.run(Command::Select);
        ui.0.open_view(Panel::Elevation(cut));
        ui.move_to(PLAN);
        ui.0.run(Command::Draft(DraftKind::Line));
        ui.choose("Pick lines");
        let half = wall.exterior_face.start;
        let half = Line2::new(wall.centerline.start, half).length();
        ui.move_to(on(&ui, cut, 900.0 - half, middle));
        ui.named(key::Named::Tab);
        ui.click(on(&ui, cut, 900.0 - half, middle));
        let made = drawn(&ui, cut);
        assert_eq!(made.len(), 1, "{}", ui.0.status());
        assert!(made[0].len() == 5 && made[0][0] == made[0][4], "{made:?}");

        // Model lines go on the work plane, behind what was picked.
        let before = ui.0.doc.model_lines().count();
        let [a, b] = [low.x - 1000.0, high.x + 1000.0];
        let view = *ui.0.elevations[&south].plane();
        let line = Line2::new(view.point(b, 0.0), view.point(a, 0.0));
        ui.0.work_plane = Some(WorkPlane::Upright(line));
        ui.0.run(Command::Select);
        ui.0.open_view(Panel::Elevation(south));
        ui.move_to(PLAN);
        ui.0.run(Command::ModelLine);
        ui.choose("Pick lines");
        ui.click(on(&ui, south, high.x, middle));
        assert_eq!(
            ui.0.doc.model_lines().count(),
            before + 1,
            "{}",
            ui.0.status()
        );
        let (id, _) = ui.0.doc.model_lines().last().unwrap();
        let points = ui.0.doc.model_line_points(id).unwrap();
        let there = points
            .iter()
            .all(|(q, _)| (view.across(*q) - high.x).abs() < 1.0);
        assert!(there, "{points:?}");
    }

    #[test]
    fn lines_are_picked_on_sheets_and_for_regions() {
        use paramaxis_core::{Draft, Point2, Side};
        use paramaxis_tools::SketchMode;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.add_sheet();
        let id = ui.0.sheet_in_hand().unwrap();
        let at = Point2::new;
        ui.0.change("Draw", |t| {
            let line = Draft::Line {
                points: vec![at(50.0, 20.0), at(90.0, 20.0), at(90.0, 60.0)],
                bulges: vec![],
                dashed: false,
            };
            t.create_draft_on(Side::Sheet(id), line).map(|_| ())
        });
        ui.0.run(Command::Draft(DraftKind::Line));
        ui.choose("Pick lines");
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Sheet(id, m)));
        send(&mut ui, sheet::Message::Drawing(at(70.0, 20.5), 2.0));
        ui.named(key::Named::Tab);
        send(&mut ui, sheet::Message::Drew(at(70.0, 20.5), 2.0));
        let drawn = ui.0.doc.drawn_on(Side::Sheet(id), 1.0);
        assert_eq!(drawn.len(), 2, "{}", ui.0.status());
        let Some(Draft::Line { points, .. }) = ui.0.doc.draft(drawn[1].0) else {
            panic!()
        };
        assert_eq!(points.len(), 3, "{points:?}");

        // For a region there too.
        let mut region = None;
        ui.0.change("Draw", |t| {
            let outline = vec![at(150.0, 100.0), at(190.0, 100.0), at(190.0, 140.0)];
            region = Some(t.create_draft_on(Side::Sheet(id), Draft::Region(outline.into()))?);
            Ok(())
        });
        let edit = properties::Message::EditBoundary(region.unwrap());
        let _ = ui.0.update(Message::Properties(edit));
        let Some(Tool::Sketch(sketch)) = &mut ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        sketch.set_mode(SketchMode::PickLines);
        let pointer = Pointer {
            at: at(90.5, 40.0),
            reach: 2.0,
            orthogonal: false,
        };
        send(&mut ui, sheet::Message::Sketching(pointer));
        send(&mut ui, sheet::Message::Sketched(pointer, Choice::Replace));
        let Some(Tool::Sketch(sketch)) = &ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        let made = sketch.lines();
        assert_eq!(made.len(), 4, "{}", ui.0.status());
        assert_eq!((made[3].start.x, made[3].end.x), (90.0, 90.0));

        // For a region on an elevation, along the top of the wall.
        ui.0.run(Command::Select);
        let south = Source::Facing(Facing::South);
        ui.0.open_view(Panel::Elevation(south));
        ui.move_to(PLAN);
        let mut region = None;
        ui.0.change("Draw", |t| {
            let outline = vec![at(0.0, 0.0), at(900.0, 0.0), at(900.0, 900.0)];
            let side = Side::Facing(Facing::South);
            region = Some(t.create_draft_on(side, Draft::Region(outline.into()))?);
            Ok(())
        });
        let edit = properties::Message::EditBoundary(region.unwrap());
        let _ = ui.0.update(Message::Properties(edit));
        let Some(Tool::Sketch(sketch)) = &mut ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        sketch.set_mode(SketchMode::PickLines);
        let before = sketch.lines().len();
        let [low, high] = ui.0.elevations[&south].built();
        let pointer = Pointer {
            at: at((low.x + high.x) / 2.0, high.y - 500.0),
            reach: 50.0,
            orthogonal: false,
        };
        let message = elevation::Message::Sketching(pointer);
        let _ = ui.0.update(Message::Elevation(south, message));
        let message = elevation::Message::Sketched(pointer, Choice::Replace);
        let _ = ui.0.update(Message::Elevation(south, message));
        let Some(Tool::Sketch(sketch)) = &ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        let lines = sketch.lines();
        assert_eq!(lines.len(), before + 1, "{}", ui.0.status());
        let made = lines.last().unwrap();
        assert!((made.start.y - made.end.y).abs() < 1e-3, "{made:?}");
        assert!((made.start.y - high.y + 500.0).abs() < 1.0, "{made:?}");
    }

    #[test]
    fn walls_are_given_a_profile() {
        use paramaxis_core::Point2;
        use paramaxis_tools::{Shape, SketchMode};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let walls = ui.0.model.walls().iter();
        let mut level = walls.filter(|(_, w)| {
            let (_, y) = w.geometry.location_line.direction_at(0.0);
            y.abs() < 1e-6
        });
        let (wall, g) = level.next().map(|(id, w)| (*id, w.geometry)).unwrap();
        let north = Source::Facing(Facing::North);
        ui.0.open_view(Panel::Elevation(north));
        ui.move_to(PLAN);
        ui.0.last_view = Some(Panel::Elevation(north));
        ui.0.select(Some(wall));
        ui.choose("Edit profile");
        ui.centre_of("Wall: editing profile");
        let plane = *ui.0.elevations[&north].plane();
        let Some(Tool::Sketch(sketch)) = &ui.0.tool else {
            panic!("{}", ui.0.status())
        };
        // In the view that was open, although it sees the wall from behind.
        assert_eq!(sketch.side(), north.side());
        assert_eq!(sketch.lines().len(), 4);
        let click = |ui: &mut Ui, x: f64, z: f64| {
            let pointer = Pointer {
                at: Point2::new(x, z),
                reach: 20.0,
                orthogonal: false,
            };
            let message = elevation::Message::Sketched(pointer, Choice::Replace);
            let _ = ui.0.update(Message::Elevation(north, message));
        };
        let [a, b] = [g.location_line.start, g.location_line.end].map(|p| plane.across(p));
        // A gable in place of the top.
        let middle = (a + b) / 2.0;
        click(&mut ui, middle + 300.0, g.top_elevation);
        ui.0.run(Command::Delete);
        let mode = sketch_options::Message::Mode(SketchMode::Draw(Shape::Line));
        let _ = ui.0.update(Message::Sketch(mode));
        for (x, up) in [(a, 0.0), (middle, 1200.0), (b, 0.0)] {
            click(&mut ui, x, g.top_elevation + up);
        }
        ui.choose("✓ Finish");
        assert!(!ui.0.is_sketching(), "{}", ui.0.status());
        let built = &ui.0.model.walls()[&wall];
        let half = g.length() / 2.0;
        assert!((built.top_at(half) - g.top_elevation - 1200.0).abs() < 30.0);
        assert!((built.top_at(0.0) - g.top_elevation).abs() < 1.0);
        ui.0.select(Some(wall));
        ui.choose("Reset profile");
        assert_eq!(ui.0.model.walls()[&wall].highest(), g.top_elevation);
    }

    #[test]
    fn lines_are_sketched_again() {
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        let details = |ui: &Ui| -> Vec<_> {
            let types = ui.0.doc.types_in(Category::DetailLines).into_iter();
            types.flat_map(|t| ui.0.doc.instances_of(t)).collect()
        };
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let along = |x: f32| Point::new(middle.x + x, middle.y);
        ui.0.run(Command::Draft(DraftKind::Line));
        for x in [-60.0, -20.0, 20.0, 60.0] {
            ui.click(along(x));
        }
        ui.named(key::Named::Enter);
        ui.0.run(Command::Select);
        let line = details(&ui)[0];
        ui.click(along(0.0));
        assert_eq!(ui.0.view.selected.first(), Some(&line));
        // Without its middle it is two lines.
        ui.choose("Edit line");
        assert!(ui.0.is_sketching(), "{}", ui.0.status());
        ui.click(along(0.0));
        ui.0.run(Command::Delete);
        ui.choose("✓ Finish");
        assert_eq!(details(&ui).len(), 2, "{}", ui.0.status());
        assert_eq!(ui.0.doc.detail_line(line).unwrap().len(), 1);
        // Nothing left is not a line.
        let _ =
            ui.0.update(Message::Properties(properties::Message::EditBoundary(line)));
        ui.click(along(-40.0));
        ui.0.run(Command::Delete);
        ui.choose("✓ Finish");
        assert!(ui.0.is_sketching() && ui.0.status().contains("delete it"));
        ui.choose("✗ Cancel");
        assert_eq!(details(&ui).len(), 2);
    }

    #[test]
    fn elevations_and_3d_views_show_phases() {
        use paramaxis_core::PhaseFilter;
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let [existing, new] = ui.0.doc.phases()[..] else {
            panic!("two phases")
        };
        let source = Source::Facing(Facing::South);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Elevation(
                source,
            ))));
        let all = ui.0.model.walls().len();
        let wall = *ui.0.model.walls().keys().next().unwrap();
        ui.0.change("Demolish", |t| t.set_phases(wall, existing, Some(new)));
        let finished = ui.0.view.scene.len();
        let chunks = |ui: &Ui| ui.0.view.scene.len();
        assert_eq!(ui.0.model.walls().len(), all - 1);
        assert!(ui.0.moment_scenes.is_empty());

        // The 3D view alone shows what is taken down.
        let set = |ui: &mut Ui, m| drop(ui.0.update(Message::Properties(m)));
        use properties::Message as P;
        set(&mut ui, P::UprightPhaseFilter(None, PhaseFilter::ShowAll));
        assert!(chunks(&ui) > finished, "{}", ui.0.status());
        assert_eq!(ui.0.model_on(None).walls().len(), all);
        assert!(!ui.0.partial.contains_key(&source));
        let upright = ui.0.doc.upright(None);
        let painted = ui.0.doc.painted(&upright, ui.0.model_on(None)).paints;
        assert!(painted[&wall].color.is_some());

        // An elevation of before the work has that wall and nothing else.
        let side = source.side();
        set(&mut ui, P::UprightPhase(side, existing));
        assert_eq!(ui.0.partial[&source].0.walls().len(), 1);
        assert_eq!(ui.0.moments.len(), 2);
        // Changes reach every moment that is shown.
        ui.0.change("Delete", |t| t.delete(wall));
        assert!(ui.0.partial[&source].0.walls().is_empty());
        assert_eq!(ui.0.model_on(None).walls().len(), all - 1);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(ui.0.partial[&source].0.walls().len(), 1);

        // Properties offers both for the view last worked in.
        ui.0.last_view = Some(Panel::Elevation(source));
        ui.act(|s| drop(s.find("Phase filter").unwrap()));
        set(&mut ui, P::UprightPhase(side, new));
        set(
            &mut ui,
            P::UprightPhaseFilter(None, PhaseFilter::ShowComplete),
        );
        assert!(ui.0.moment_scenes.is_empty());
        assert_eq!(chunks(&ui), finished);
    }

    #[test]
    fn views_zoom_to_a_box_and_back_again() {
        let (mut ui, [a, b]) = room();
        let view = ui.0.active_plan().unwrap();
        let looked = |ui: &Ui| ui.0.plans[&view].looked_at();
        let first = looked(&ui);
        ui.type_keys("zr");
        assert!(ui.0.zooming, "{}", ui.0.status());
        let none = keyboard::Modifiers::empty();
        ui.drag(a, Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0), none);
        assert!(!ui.0.zooming && ui.selected() == 0);
        let near = looked(&ui).unwrap();
        ui.type_keys("zo");
        let out = looked(&ui).unwrap();
        assert!((out.scale() - near.scale() * 2.0).abs() < 1e-9);
        ui.type_keys("zp");
        assert_eq!(looked(&ui), Some(near));
        ui.type_keys("zp");
        assert_eq!(looked(&ui), first);
        ui.type_keys("zp");
        ui.0.run(Command::Zoom(Zoom::Next));
        ui.0.run(Command::Zoom(Zoom::Next));
        assert_eq!(looked(&ui), Some(out));
        ui.0.run(Command::Zoom(Zoom::Next));
        assert!(ui.0.status().contains("nothing"), "{}", ui.0.status());
        // Many small moves are gone back on in one go.
        for _ in 0..5 {
            let moved = plan::Message::ViewChanged(out.widened(1.1));
            let _ = ui.0.update(Message::Plan(view, moved));
        }
        ui.type_keys("zp");
        assert_eq!(looked(&ui), Some(out));

        // The same in 3D.
        ui.0.last_view = Some(Panel::View);
        let camera = |ui: &Ui| ui.0.view.camera.parts();
        let before = camera(&ui);
        let size = Size::new(400.0, 300.0);
        let corners = [Point::new(0.0, 0.0), Point::new(100.0, 75.0)];
        let _ = ui.0.update(Message::ZoomTo(Panel::View, corners, size));
        assert!((camera(&ui).1 - before.1 / 4.0).abs() < before.1 * 0.02);
        ui.type_keys("zp");
        assert_eq!(camera(&ui), before);
        // Esc gives up on drawing a box.
        ui.type_keys("zr");
        ui.named(key::Named::Escape);
        assert!(!ui.0.zooming);
    }

    #[test]
    fn views_and_types_are_found_in_the_browser() {
        let (mut ui, [a, b]) = room();
        let _ =
            ui.0.update(Message::Browser(browser::Message::FoldAll(true)));
        assert!(ui.0.browser.folded.contains("Floor Plans"));
        ui.type_keys("ff");
        assert!(
            !ui.0.browser.folded.contains("Floor Plans"),
            "{}",
            ui.0.status()
        );
        assert!(ui.0.browser.folded.contains("Families"));
        ui.act(|s| drop(s.find(Id::new(browser::FOUND)).expect("the plan")));
        ui.click(Point::new((a.x + b.x) / 2.0, a.y));
        let wall = *ui.0.view.selected.first().unwrap();
        let kind = ui.0.doc.type_of(wall).unwrap();
        let name = ui.0.doc.name(kind).unwrap().to_string();
        ui.right_click(Point::new((a.x + b.x) / 2.0, a.y));
        ui.choose("Find in Project Browser");
        ui.act(|s| drop(s.find(Id::new(browser::FOUND)).expect("the type")));
        ui.act(|s| drop(s.find(name.as_str()).unwrap()));
    }

    #[test]
    fn a_plan_shows_another_level_under_it() {
        use crate::settings::Switch;
        use crate::underlay::Message as M;
        use paramaxis_core::{Underlay, ViewKind};
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let below = ui.0.front_plan().unwrap();
        let look = ui.0.plans[&below].transform(ui.0.plans[&below].seen.get());
        let levels = ui.0.doc.levels();
        let views = ui.0.doc.views().into_iter();
        let upper = ViewKind::FloorPlan { level: levels[1] };
        let view = views.filter(|(_, k)| *k == upper).map(|(id, _)| id);
        let view = view.max().unwrap();
        ui.0.open_view(Panel::Plan(view));
        assert!(ui.0.plans[&view].walls.is_empty());
        let items = |ui: &Ui| ui.0.plans[&view].drawing().items.len();
        let bare = items(&ui);
        let under = Underlay {
            level: levels[0],
            up: false,
        };
        let show = |ui: &mut Ui, under| {
            let message = properties::Message::ViewUnderlay(view, under);
            let _ = ui.0.update(Message::Properties(message));
        };
        show(&mut ui, Some(under));
        assert_eq!(ui.0.plans[&view].under.as_ref().unwrap().walls.len(), 4);
        assert!(items(&ui) > bare, "it goes on paper too");
        ui.act(|s| drop(s.find("Underlay looks").unwrap()));
        ui.0.plans.get_mut(&view).unwrap().set_view(Some(look));

        // It is not selected unless that is asked for.
        let middle = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(middle);
        assert_eq!(ui.selected(), 0);
        let switch = Message::Preference(Preference::Switch(Switch::Underlay));
        let _ = ui.0.update(switch.clone());
        ui.click(middle);
        assert_eq!(ui.selected(), 1, "{}", ui.0.status());
        ui.named(key::Named::Escape);
        let _ = ui.0.update(switch);

        // Walls drawn over it, as a rectangle like those of the room, start at its corner, on the level above.
        let walls = ui.walls().len();
        ui.0.run(Command::Wall);
        ui.click(Point::new(a.x + 4.0, a.y - 4.0));
        ui.click(Point::new(a.x - 80.0, a.y - 90.0));
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        assert_eq!(ui.walls().len(), walls + 4, "{}", ui.0.status());
        let all = ui.0.model.walls();
        let doc = &ui.0.doc;
        let of = |level| {
            let on = all
                .iter()
                .filter(move |(id, _)| doc.level_of(**id) == Some(level));
            on.map(|(_, w)| w.geometry.location_line)
                .collect::<Vec<_>>()
        };
        let (lower, drawn) = (of(levels[0]), of(levels[1]));
        let near = |p: paramaxis_core::Point2, q: paramaxis_core::Point2| {
            (p.x - q.x).hypot(p.y - q.y) < 1.0
        };
        let meets = |l: &paramaxis_core::Line2| drawn.iter().any(|d| near(d.start, l.start));
        assert!(lower.iter().any(meets), "{drawn:?} {lower:?}");

        // How it looks is for the whole project.
        ui.0.run(Command::Review(review::Page::Underlay));
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Underlay(m)));
        };
        let look_of = |ui: &Ui| format!("{:?}", ui.0.plans[&view].drawing().items);
        let faded = look_of(&ui);
        let mut graphics = ui.0.review.underlay.0.graphics;
        graphics.halftone = false;
        send(&mut ui, M::Draw(graphics));
        send(&mut ui, M::Apply);
        assert!(!ui.0.doc.underlay_style().graphics.halftone);
        assert_ne!(look_of(&ui), faded);
        ui.0.travel(history::Message::Undo(1));
        assert!(ui.0.doc.underlay_style().graphics.halftone);

        // Hiding walls in the view hides these as well.
        let mut settings = ui.0.doc.view_settings(view).unwrap().into_owned();
        settings.hidden.insert(Category::Walls);
        ui.0.change("Hide", |t| t.set_view_settings(view, settings));
        assert!(ui.0.plans[&view].under.as_ref().unwrap().walls.is_empty());
        show(&mut ui, None);
        assert!(ui.0.plans[&view].under.is_none());
    }

    #[test]
    fn switches_say_what_clicks_select() {
        use crate::settings::Switch;
        let (mut ui, [a, b]) = room();
        let switch = |ui: &mut Ui, s| drop(ui.0.update(Message::Preference(Preference::Switch(s))));
        let middle = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(middle);
        let wall = *ui.0.view.selected.first().unwrap();
        ui.0.run(Command::Pin(true));
        // A pinned one is not picked, boxed or grabbed while they are left out.
        let _ = ui.0.update(Message::Kinds(Some(Kinds::Switches)));
        ui.choose("Select pinned elements");
        assert!(ui.0.type_menu.is_none());
        ui.named(key::Named::Escape);
        ui.click(middle);
        assert_eq!(ui.selected(), 0);
        let none = keyboard::Modifiers::empty();
        let out = |p: Point, by| Point::new(p.x + by, p.y + by);
        ui.drag(out(a, -20.0), out(b, 20.0), none);
        assert_eq!(ui.selected(), 3);
        assert!(!ui.0.view.selected.contains(&wall));
        switch(&mut ui, Switch::Pinned);
        ui.click(middle);
        assert_eq!(ui.selected(), 1);
        ui.0.run(Command::Pin(false));

        // Dragging what is selected moves it, in one step that can be undone.
        let at = |ui: &Ui| ui.0.model.walls()[&wall].geometry.location_line.start;
        let (before, steps) = (at(&ui), ui.0.doc.undo_names().count());
        let to = Point::new(middle.x, middle.y - 60.0);
        ui.drag(middle, to, none);
        assert!(
            at(&ui).y > before.y + 100.0,
            "{:?} {}",
            at(&ui),
            ui.0.status()
        );
        assert!(ui.0.tool.is_none() && ui.selected() == 1);
        assert_eq!(ui.0.doc.undo_names().count(), steps + 1);
        let _ = ui.0.update(Message::History(history::Message::Undo(1)));
        assert_eq!(at(&ui), before);

        // What is not selected is boxed instead, unless dragging is to pick it.
        ui.named(key::Named::Escape);
        ui.drag(middle, to, none);
        assert_eq!(at(&ui), before);
        ui.named(key::Named::Escape);
        switch(&mut ui, Switch::Drags);
        ui.drag(middle, to, none);
        assert!(at(&ui).y > before.y + 100.0);
        assert_eq!(ui.selected(), 1);
    }

    #[test]
    fn modify_leaves_any_tool_from_every_tab() {
        let (mut ui, _) = room();
        for tab in Tab::ALL {
            let first = ui.0.panels(tab).remove(0);
            assert!(first.take("Modify").is_some(), "{tab:?}");
        }
        assert!(ui.0.is_selecting());
        ui.0.run(Command::Wall);
        assert!(!ui.0.is_selecting());
        // Above the title of its panel, as there is a tab of the same name.
        let title = ui.centre_of("Select");
        assert!(title.x < 60.0, "{title:?}");
        ui.click(Point::new(title.x, title.y - 40.0));
        assert!(ui.0.tool.is_none() && ui.0.is_selecting());

        // In a sketch, it goes back to selecting lines and keeps the sketch.
        ui.0.run(Command::Slab(Category::Floors));
        assert!(ui.0.is_sketching() && !ui.0.is_selecting());
        // Above the title of its panel, as there is a tab of the same name.
        let title = ui.centre_of("Select");
        assert!(title.x < 60.0, "{title:?}");
        ui.click(Point::new(title.x, title.y - 40.0));
        assert!(ui.0.is_sketching() && ui.0.is_selecting());
    }

    #[test]
    fn regions_on_elevations_are_sketched_again() {
        use paramaxis_core::{Draft, Point2, Side};
        let mut ui = Ui::with(sample::floors(1).unwrap());
        let side = Side::Facing(Facing::South);
        let source = Source::Facing(Facing::South);
        let at = Point2::new;
        let mut made = None;
        ui.0.change("Region", |t| {
            let corners = [
                (0.0, 500.0),
                (3000.0, 500.0),
                (3000.0, 2500.0),
                (0.0, 2500.0),
            ];
            let outline = corners.map(|(x, y)| at(x, y)).to_vec();
            made = Some(t.create_draft_on(side, Draft::Region(outline.into()))?);
            Ok(())
        });
        let region = made.unwrap();
        let edit = Message::Properties(properties::Message::EditBoundary(region));
        // The view it is on opens by itself.
        let _ = ui.0.update(edit.clone());
        assert!(ui.0.elevations.contains_key(&source), "{}", ui.0.status());
        assert!(ui.0.is_sketching());
        let message = |ui: &mut Ui, m| drop(ui.0.update(Message::Elevation(source, m)));
        let pointer = |x, y| Pointer {
            at: at(x, y),
            reach: 60.0,
            orthogonal: false,
        };
        let click = |ui: &mut Ui, x, y| {
            message(ui, elevation::Message::Sketching(pointer(x, y)));
            message(
                ui,
                elevation::Message::Sketched(pointer(x, y), Choice::Replace),
            );
        };
        let mode = |ui: &mut Ui, mode| {
            let _ =
                ui.0.update(Message::Sketch(sketch_options::Message::Mode(mode)));
        };
        // Two edges are left out, and a hole goes in, with a corner on a level.
        click(&mut ui, 1500.0, 500.0);
        let also = |x, y| elevation::Message::Sketched(pointer(x, y), Choice::Add);
        // Added, then taken away again by the same click.
        message(&mut ui, also(1500.0, 2500.0));
        message(&mut ui, also(0.0, 1500.0));
        message(&mut ui, also(0.0, 1500.0));
        // A click on nothing while adding changes nothing.
        message(&mut ui, also(1500.0, 1500.0));
        let look = sketch_options::Message::Look(EdgeLine::Invisible);
        let _ = ui.0.update(Message::Sketch(look));
        use paramaxis_tools::{Shape, SketchMode};
        mode(&mut ui, SketchMode::Draw(Shape::Rectangle));
        click(&mut ui, 1000.0, 1000.0);
        click(&mut ui, 2000.0, 2000.0);
        // A plan has nothing to do with it.
        let plan = *ui.0.plans.keys().next().unwrap();
        let before = match &ui.0.tool {
            Some(Tool::Sketch(sketch)) => sketch.lines().len(),
            _ => 0,
        };
        assert_eq!(before, 8);
        let view =
            plan::Transform::fit(&[at(0.0, 0.0), at(9000.0, 9000.0)], Size::new(400.0, 400.0));
        let on_plan = plan::Message::Clicked(pointer(0.0, 0.0), view, Choice::Replace);
        let _ = ui.0.update(Message::Plan(plan, on_plan));
        assert!(ui.0.status().contains("elevation"), "{}", ui.0.status());
        let _ =
            ui.0.update(Message::Sketch(sketch_options::Message::Finish));
        assert!(!ui.0.is_sketching(), "{}", ui.0.status());
        let shape = ui.0.doc.region_shape(region).unwrap();
        assert_eq!(shape.loops().count(), 2);
        let unseen = shape.lines.iter().flatten();
        assert_eq!(unseen.filter(|l| **l == EdgeLine::Invisible).count(), 2);
        assert_eq!(ui.0.doc.drafted_side(region), Some(side));
        assert!(ui.0.view.selected.contains(&region));

        // A typed length, seen before it is drawn.
        let _ = ui.0.update(edit);
        mode(&mut ui, SketchMode::Draw(Shape::Line));
        click(&mut ui, 4000.0, 1000.0);
        message(
            &mut ui,
            elevation::Message::Sketching(pointer(5000.0, 1000.0)),
        );
        ui.type_keys("750");
        let Some(Tool::Sketch(sketch)) = &ui.0.tool else {
            panic!("no sketch");
        };
        assert!((sketch.preview()[0].length() - 750.0).abs() < 1e-6);
        let _ =
            ui.0.update(Message::Sketch(sketch_options::Message::Cancel));
        assert_eq!(ui.0.doc.region_shape(region).unwrap().loops().count(), 2);
    }

    #[test]
    fn edges_are_drawn_otherwise_in_one_view() {
        use crate::drawing;
        use paramaxis_core::Side;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.type_keys("lw");
        assert!(matches!(ui.0.tool, Some(Tool::Linework(_))));
        ui.centre_of("Line style");
        let plan = ui.0.active_plan().unwrap();
        let on = EdgeView::Plan(plan);
        let edges = |ui: &Ui, on| {
            let all = ui.0.doc.view_edges(on, &ui.0.model);
            all.into_values().flatten().collect::<Vec<_>>()
        };
        let lines = |ui: &Ui| {
            let drawn = ui.0.plans[&plan].drawing();
            let is_line = |i: &&drawing::Item| matches!(i, drawing::Item::Line { .. });
            drawn.items.iter().filter(is_line).count()
        };
        // A wall that is whole is one outline, and one that is not is in parts.
        let before = lines(&ui);
        let middle = Point::new((a.x + b.x) / 2.0, a.y);
        ui.click(middle);
        assert_eq!(edges(&ui, on).len(), 1, "{}", ui.0.status());
        assert_eq!(edges(&ui, on)[0].line, EdgeLine::Invisible);
        // The other face is the only edge left there that can be seen.
        ui.click(middle);
        assert_eq!(edges(&ui, on).len(), 2);
        ui.click(middle);
        assert_eq!(edges(&ui, on).len(), 2);
        assert!(ui.0.status().starts_with("There is no edge"));
        let _ = ui.0.update(Message::Linework(EdgeLine::Usual));
        ui.click(middle);
        ui.click(middle);
        assert!(edges(&ui, on).is_empty());
        assert_eq!(lines(&ui), before);
        let wide = EdgeLine::Style(ui.0.doc.line_styles()[2]);
        let _ = ui.0.update(Message::Linework(wide));
        ui.click(middle);
        assert_eq!(edges(&ui, on).len(), 1);
        ui.named(key::Named::Escape);
        assert!(ui.0.tool.is_none());

        // From the south, the wall on that side hides the one behind it.
        let source = Source::Facing(Facing::South);
        let panel = Panel::Elevation(source);
        let _ = ui.0.update(Message::Browser(browser::Message::Open(panel)));
        ui.type_keys("lw");
        let Some(Tool::Linework(tool)) = &ui.0.tool else {
            panic!("no tool");
        };
        // It draws as it did last.
        assert_eq!(tool.line, wide);
        let walls = ui.0.model.walls().iter();
        let south = walls.min_by(|(_, a), (_, b)| {
            let y = |w: &paramaxis_core::WallShape| {
                let g = &w.geometry;
                g.centerline.start.y + g.centerline.end.y
            };
            y(a).total_cmp(&y(b))
        });
        let (&wall, shape) = south.unwrap();
        let g = shape.geometry;
        let faces = [g.exterior_face, g.interior_face];
        let face = faces
            .into_iter()
            .min_by(|a, b| a.start.y.total_cmp(&b.start.y));
        let face = face.unwrap();
        let top = face.at(face.length() / 2.0);
        let at = paramaxis_core::Point2::new(top.x, g.top_elevation - 20.0);
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Elevation(source, m)));
        send(&mut ui, elevation::Message::Drawing(at, 50.0));
        let Some(Tool::Linework(tool)) = &ui.0.tool else {
            panic!("no tool");
        };
        assert_eq!(tool.edge.as_ref().unwrap().1.0, wall);
        let _ = ui.0.update(Message::Linework(EdgeLine::Invisible));
        send(&mut ui, elevation::Message::Drew(at, 50.0));
        let south = EdgeView::Upright(Some(Side::Facing(Facing::South)));
        assert!(!edges(&ui, south).is_empty(), "{}", ui.0.status());
        assert!(ui.0.doc.view_edges(south, &ui.0.model).contains_key(&wall));
        // All along it, at the top of the face that is seen.
        for edge in edges(&ui, south) {
            for [x, y, z] in edge.ends {
                let at = paramaxis_core::Point2::new(x, y);
                assert!(face.left_of(at).abs() < 1.0, "{edge:?}");
                assert!((z - g.top_elevation).abs() < 1.0);
            }
        }
        let count = |ui: &Ui| {
            let (_, scene) = ui.0.without(panel).unwrap();
            scene.line_count()
        };
        let with = ui.0.scene.line_count();
        assert!(count(&ui) < with);
        // What is left out can still be found, to be put back.
        let _ = ui.0.update(Message::Linework(EdgeLine::Usual));
        send(&mut ui, elevation::Message::Drew(at, 50.0));
        assert!(edges(&ui, south).is_empty(), "{}", ui.0.status());

        // In 3D, by where it is in the window.
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::View)));
        let _ = ui.0.update(Message::Linework(wide));
        let camera = ui.0.view.camera;
        let place = ui.0.scene.locate(top, g.top_elevation);
        let seen = camera.view_projection(1.5).project_point3(place);
        let pick = viewport::Message::Pick {
            at: glam::Vec2::new(seen.x, seen.y),
            aspect: 1.5,
            choice: Choice::Replace,
        };
        let _ = ui.0.update(Message::View(pick));
        let whole = EdgeView::Upright(None);
        let found = edges(&ui, whole);
        assert!(!found.is_empty(), "{}", ui.0.status());
        assert!(found.iter().all(|e| e.line == wide));
        assert!(ui.0.without(Panel::View).is_some());
        assert_eq!(ui.selected(), 0);
    }

    #[test]
    fn model_lines_are_drawn_in_3d_on_the_work_plane() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::View)));
        ui.0.run(Command::ModelLine);
        assert!(matches!(ui.0.tool, Some(Tool::ModelLine(_))));
        assert!(ui.0.dock.is_visible(Panel::View), "it stays in 3D");
        let level = ui.0.doc.levels()[0];
        let z = ui.0.doc.elevation(level).unwrap();
        let before = ui.0.doc.model_lines().count();
        let camera = ui.0.view.camera;
        let click = |ui: &mut Ui, x: f64, y: f64| {
            let place = ui.0.scene.locate(paramaxis_core::Point2::new(x, y), z);
            let seen = camera.view_projection(1.5).project_point3(place);
            let pick = viewport::Message::Pick {
                at: glam::Vec2::new(seen.x, seen.y),
                aspect: 1.5,
                choice: Choice::Replace,
            };
            let _ = ui.0.update(Message::View(pick));
        };
        click(&mut ui, 1000.0, 1000.0);
        // The line follows the pointer from there.
        let place =
            ui.0.scene
                .locate(paramaxis_core::Point2::new(2500.0, 3000.0), z);
        let seen = camera.view_projection(1.5).project_point3(place);
        let hover = viewport::Message::Hover {
            at: glam::Vec2::new(seen.x, seen.y),
            aspect: 1.5,
        };
        let _ = ui.0.update(Message::View(hover));
        let sketch = ui.0.view.sketch.clone().unwrap();
        let end = sketch.last().unwrap().0;
        assert!(
            (end.x - 2500.0).abs() < 5.0 && (end.y - 3000.0).abs() < 5.0,
            "{sketch:?}"
        );
        click(&mut ui, 4000.0, 1000.0);
        ui.named(key::Named::Enter);
        let lines: Vec<_> = ui.0.doc.model_lines().map(|(id, _)| id).collect();
        assert_eq!(lines.len(), before + 1, "{}", ui.0.status());
        let points = ui.0.doc.model_line_points(*lines.last().unwrap()).unwrap();
        let near = |a: f64, b: f64| (a - b).abs() < 5.0;
        assert!(
            near(points[0].0.x, 1000.0) && near(points[0].0.y, 1000.0),
            "{points:?}"
        );
        assert!(
            near(points[1].0.x, 4000.0) && near(points[1].1, z),
            "{points:?}"
        );
        // Once done, nothing is left drawn.
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        assert_eq!(ui.0.view.sketch, None);
        // Shown, the work plane is a grid in 3D too, on the level.
        ui.0.run(Command::ShowPlane);
        let grid = ui.0.view.plane_grid.clone().unwrap();
        assert!(grid.len() > 8, "{}", grid.len());
        assert!(grid.iter().flatten().all(|(_, at)| *at == z));
        ui.0.run(Command::ShowPlane);
        assert_eq!(ui.0.view.plane_grid, None);
    }

    #[test]
    fn regions_are_sketched_again_with_lines_of_their_own() {
        use paramaxis_core::EdgeLine;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Draft(DraftKind::Region));
        ui.centre_of("Line style");
        let wide = ui.0.doc.line_styles()[2];
        let _ = ui.0.update(Message::LineStyle(Some(wide)));
        let (left, right) = (a.x + 30.0, b.x - 30.0);
        let (top, bottom) = (a.y + 30.0, b.y - 30.0);
        for (x, y) in [(left, top), (right, top), (right, bottom), (left, bottom)] {
            ui.click(Point::new(x, y));
        }
        ui.named(key::Named::Enter);
        ui.named(key::Named::Escape);
        let plan = ui.0.active_plan().unwrap();
        let made = ui.0.doc.annotations(plan, &ui.0.model);
        let [(id, _)] = made[..] else {
            panic!("{made:?} {}", ui.0.status());
        };
        assert_eq!(ui.0.doc.style_of_line(id), Some(wide));
        ui.0.run(Command::Select);
        ui.click(Point::new((left + right) / 2.0, top));
        assert!(ui.0.view.selected.contains(&id));
        ui.choose("Edit boundary");
        ui.centre_of("Select a line to choose its line style.");
        // One edge is not drawn, and there is a hole.
        ui.click(Point::new((left + right) / 2.0, top));
        ui.centre_of("Selected line");
        let look = sketch_options::Message::Look(EdgeLine::Invisible);
        let _ = ui.0.update(Message::Sketch(look));
        ui.choose("Rectangle");
        ui.click(Point::new(left + 20.0, top + 18.0));
        ui.click(Point::new(right - 20.0, bottom - 18.0));
        ui.choose("✓ Finish");
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        let shape = ui.0.doc.region_shape(id).unwrap();
        assert_eq!((shape.others.len(), shape.lines.len()), (1, 2));
        let unseen = shape.lines.iter().flatten();
        assert_eq!(unseen.filter(|l| **l == EdgeLine::Invisible).count(), 1);
        // Its outline but for that edge, and the hole.
        let plan = crate::plan::Plan::new(&ui.0.doc, &ui.0.model, plan).unwrap();
        let heavy =
            |i: &&crate::drawing::Item| matches!(i, crate::drawing::Item::Line { width: 0.5, .. });
        assert_eq!(plan.drawing().items.iter().filter(heavy).count(), 2);
    }

    #[test]
    fn line_patterns_and_weights_are_edited() {
        use crate::drawing::Item;
        use crate::{line_patterns::Message as P, line_weights::Message as W};
        use paramaxis_core::LinePattern;
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        ui.0.run(Command::Review(review::Page::LinePatterns));
        ui.centre_of("Every project has this one, as it is. Duplicate it to make one to change.");
        ui.choose("New");
        let send = |ui: &mut Ui, m| {
            let _ =
                ui.0.update(Message::Review(review::Message::LinePatterns(m)));
        };
        let own = ui.0.doc.line_patterns()[5].0;
        let dashes = |ui: &Ui| ui.0.doc.pens(100).dashes(own);
        ui.enter("Line Pattern Name", "Fence");
        ui.enter("Dash 1", "8 mm");
        ui.choose("Add a dash");
        send(&mut ui, P::Part(1, crate::line_patterns::Kind::Dot));
        assert_eq!(dashes(&ui).paper, [8.0, 1.5, 0.3, 1.5], "{}", ui.0.status());
        assert_eq!(dashes(&ui).name, "Fence");
        // What makes no sense keeps the dialog open.
        ui.enter("Space 2", "wide");
        ui.choose("Done");
        assert!(
            ui.0.review
                .line_patterns
                .problem()
                .contains("needs a length")
        );
        ui.enter("Space 2", "2");
        ui.choose("Done");
        assert_eq!(ui.0.review.page, None);
        assert_eq!(dashes(&ui).paper[3], 2.0);

        // A scale of its own for the model, with one pen changed.
        ui.0.run(Command::Review(review::Page::LineWeights));
        ui.enter("New Scale", "1:50");
        ui.choose("Add a scale");
        ui.enter("Pen 4 at 50", "0.61");
        ui.choose("Perspective");
        ui.enter("Pen 2", "0.77");
        // The ribbon behind has a panel of that name.
        let back = W::Show(crate::line_weights::Tab::Model);
        let _ =
            ui.0.update(Message::Review(review::Message::LineWeights(back)));
        ui.enter("Pen 5 at 100", "thick");
        ui.choose("OK");
        assert!(ui.0.review.line_weights.problem().contains("no thickness"));
        ui.enter("Pen 5 at 100", "0.35");
        ui.choose("OK");
        assert_eq!(ui.0.review.page, None, "{}", ui.0.status());
        let weights = ui.0.doc.line_weights();
        assert_eq!((weights.at(50)[3], weights.at(100)[3]), (0.61, 0.25));
        assert_eq!(weights.perspective[1], 0.77);
        assert_eq!(*ui.0.view.pens, ui.0.doc.perspective_pens());

        // A plan draws with both, as its scale has it.
        let plan = ui.0.active_plan().unwrap();
        let mut settings = ui.0.doc.view_settings(plan).unwrap().into_owned();
        let graphics = Graphics {
            cut_weight: Some(4),
            pattern: Some(own),
            ..Graphics::default()
        };
        assert!(matches!(own, LinePattern::Own(_)));
        settings.set_graphics(Category::Walls, graphics);
        for (scale, width) in [(50, 1.22), (100, 0.5)] {
            settings.scale = scale;
            let settings = settings.clone();
            ui.0.change("Own", |t| t.set_view_settings(plan, settings));
            let plan = crate::plan::Plan::new(&ui.0.doc, &ui.0.model, plan).unwrap();
            let like = |i: &&Item| matches!(i, Item::Line { width: w, pattern, .. } if *w == width && *pattern == dashes(&ui));
            assert!(plan.drawing().items.iter().filter(like).count() >= 2);
        }
        ui.0.run(Command::Review(review::Page::LineWeights));
        let _ =
            ui.0.update(Message::Review(review::Message::LineWeights(W::Default)));
        ui.choose("OK");
        assert_eq!(ui.0.doc.line_weights(), Default::default());
        ui.0.run(Command::Review(review::Page::LinePatterns));
        send(&mut ui, P::Choose(own));
        // The ribbon behind has a button of the same name.
        send(&mut ui, P::Delete);
        assert_eq!(ui.0.doc.line_patterns().len(), 5);
        let settings = ui.0.doc.view_settings(plan).unwrap();
        assert_eq!(settings.graphics[&Category::Walls].pattern, None);
    }

    #[test]
    fn pens_and_patterns_are_chosen_for_lines() {
        use crate::drawing::Item;
        use paramaxis_core::{Dashes, LinePattern};
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let plan = ui.0.active_plan().unwrap();
        let lines = |ui: &Ui, width: f64, pattern: Dashes| {
            let plan = crate::plan::Plan::new(&ui.0.doc, &ui.0.model, plan).unwrap();
            let items = plan.drawing().items;
            let like = |i: &&Item| matches!(i, Item::Line { width: w, pattern: p, .. } if (*w, *p) == (width, pattern));
            items.iter().filter(like).count()
        };
        assert_eq!(lines(&ui, 4.0, Dashes::CENTRE), 0);
        ui.0.last_view = Some(Panel::Plan(plan));
        ui.type_keys("vg");
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Visibility(m)));
        let walls = visibility::Lines::Of(Category::Walls);
        send(&mut ui, visibility::Message::EditLines(walls));
        ui.centre_of("Lines of Walls");
        let heavy = Graphics {
            weight: Some(8),
            cut_weight: Some(10),
            pattern: Some(LinePattern::Centre),
            ..Graphics::default()
        };
        send(&mut ui, visibility::Message::Draw(Category::Walls, heavy));
        ui.centre_of("Lines of Walls");
        assert!(lines(&ui, 4.0, Dashes::CENTRE) >= 2, "{}", ui.0.status());
        ui.choose("Back");
        ui.centre_of("Lines… •");
        send(&mut ui, visibility::Message::EditLines(walls));
        ui.choose("As usual");
        assert_eq!(lines(&ui, 4.0, Dashes::CENTRE), 0);
        ui.choose("Back");
        send(&mut ui, visibility::Message::Close);

        // Elevations have the other pen on paper.
        let south = paramaxis_core::Facing::South;
        let upright = paramaxis_core::Upright {
            graphics: [(Category::Walls, heavy)].into(),
            ..ui.0.doc.upright(Some(paramaxis_core::Side::Facing(south)))
        };
        ui.0.change("Pens", |t| t.set_upright(upright));
        let viewport = paramaxis_core::Viewport {
            view: paramaxis_core::Placed::Elevation(south),
            at: paramaxis_core::Point2::new(0.0, 0.0),
            scale: 100,
            part: None,
        };
        let sheet = paramaxis_core::Sheet::default();
        let drawing = crate::drawing::of(&ui.0.doc, &ui.0.model, &ui.0.scene, &sheet, &viewport);
        let like = |i: &&Item| {
            matches!(
                i,
                Item::Line {
                    width: 1.0,
                    pattern: Dashes::CENTRE,
                    ..
                }
            )
        };
        assert!(drawing.items.iter().filter(like).count() >= 4);
    }

    #[test]
    fn a_plan_template_has_a_cut_height_to_type() {
        let (mut ui, _) = room();
        ui.named(key::Named::Escape);
        let plan = ui.0.active_plan().unwrap();
        ui.0.last_view = Some(Panel::Plan(plan));
        ui.0.run(Command::Review(review::Page::Templates));
        ui.choose("New from this view");
        let template = ui.0.template_on(Panel::Plan(plan)).unwrap();
        let cut = |ui: &Ui| ui.0.doc.view_settings(plan).unwrap().cut_height;
        ui.enter("Template Cut Height", "1500");
        assert_eq!(cut(&ui), Some(1500.0), "{}", ui.0.status());
        assert!(
            ui.0.doc
                .governs(Some(template), paramaxis_core::Setting::CutHeight)
        );
        ui.enter("Template Cut Height", "high");
        assert!(ui.0.status().contains("millimetres"), "{}", ui.0.status());
        assert_eq!(cut(&ui), Some(1500.0));
        for m in [
            crate::templates::Message::Cut(String::new()),
            crate::templates::Message::Named,
        ] {
            let _ = ui.0.update(Message::Review(review::Message::Templates(m)));
        }
        assert_eq!(cut(&ui), None, "as usual again");
    }

    #[test]
    fn templates_are_kept_in_order_and_followed_by_any_view() {
        use crate::templates::Message as M;
        let (mut ui, _) = room();
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Templates(m)));
        };
        let north = Panel::Elevation(Source::Facing(paramaxis_core::Facing::North));
        ui.0.set_style(Panel::View, VisualStyle::Wireframe);
        ui.0.last_view = Some(Panel::View);
        ui.0.run(Command::Review(review::Page::Templates));
        ui.centre_of("There are none yet. One says how views are shown, so that several look alike and are changed together.");
        ui.choose("New from this view");
        let template = ui.0.template_on(Panel::View).unwrap();
        ui.centre_of("1 view follows it.");
        ui.enter("Template Name", "Wires");
        assert_eq!(ui.0.doc.name(template), Ok("Wires"));

        // Another view follows it, and both change with it.
        ui.0.review.page = None;
        ui.0.dock.open(north);
        ui.0.sync_views();
        ui.0.last_view = Some(north);
        ui.0.run(Command::Review(review::Page::Templates));
        send(&mut ui, M::Follow(Some(template)));
        ui.centre_of("2 views follow it.");
        let scene = ui.0.view.scene.len();
        ui.choose("Walls");
        assert!(ui.0.view.scene.len() < scene, "{}", ui.0.status());
        send(&mut ui, M::Style(VisualStyle::Realistic));
        assert_eq!(ui.0.view.style, VisualStyle::Realistic);
        // From the other dialog too.
        ui.0.review.shown = None;
        let walls = review::Message::ShowCategory(Category::Walls, true);
        let _ = ui.0.update(Message::Review(walls));
        assert_eq!(ui.0.view.scene.len(), scene);
        ui.0.set_style(north, VisualStyle::Shaded);
        assert!(
            ui.0.status().contains("follows the template"),
            "{}",
            ui.0.status()
        );

        // Copied once, the view goes its own way.
        send(&mut ui, M::Copy);
        assert_eq!(ui.0.template_on(north), None);
        ui.0.set_style(north, VisualStyle::Shaded);
        assert_eq!(ui.0.view.style, VisualStyle::Realistic);
        ui.choose("Duplicate");
        assert_eq!(ui.0.doc.templates_for(true).len(), 2);
        ui.choose("Delete");
        assert_eq!(ui.0.doc.templates(), [template]);
        ui.choose("Delete");
        assert!(ui.0.doc.templates().is_empty());
        assert_eq!(ui.0.view.style, VisualStyle::Realistic, "as it was");

        // Elevations have a scale from theirs, and 3D views none.
        let south = Source::Facing(Facing::South);
        ui.0.dock.open(Panel::Elevation(south));
        ui.0.sync_views();
        ui.0.save_template(Panel::Elevation(south));
        send(&mut ui, M::Scale(20));
        assert_eq!(ui.0.elevations[&south].scale, 20);
        ui.centre_of("1 : 20");
        let other = Source::Facing(Facing::North);
        ui.0.dock.open(Panel::Elevation(other));
        ui.0.sync_views();
        ui.0.last_view = Some(Panel::Elevation(other));
        ui.0.run(Command::Review(review::Page::Templates));
        let theirs = ui.0.doc.templates()[0];
        send(&mut ui, M::Choose(theirs));
        send(&mut ui, M::Copy);
        assert_eq!(ui.0.template_on(Panel::Elevation(other)), None);
        assert_eq!(ui.0.elevations[&other].scale, 20);

        // Plans have theirs, with a scale.
        let plan = ui.0.doc.views()[0].0;
        ui.0.dock.open(Panel::Plan(plan));
        ui.0.sync_views();
        ui.0.save_template(Panel::Plan(plan));
        send(&mut ui, M::Scale(20));
        assert_eq!(ui.0.doc.view_scale(plan), Ok(20));
        // What it leaves out is for the plan to say.
        send(&mut ui, M::Include(Setting::Scale, false));
        ui.0.change("Scale", |t| t.set_view_scale(plan, 10));
        assert_eq!(ui.0.doc.view_scale(plan), Ok(10), "{}", ui.0.status());
        ui.0.set_style(Panel::Plan(plan), VisualStyle::Shaded);
        assert!(ui.0.status().contains("follows the template"));
        send(&mut ui, M::Include(Setting::Scale, true));
        assert_eq!(ui.0.doc.view_scale(plan), Ok(20));
        ui.choose("Categories and filters…");
        assert!(ui.0.review.page.is_none() && ui.0.visibility.is_some());
    }

    #[test]
    fn views_are_copied_renamed_and_templated() {
        let (mut ui, _) = room();
        ui.0.select(None);
        ui.act(|s| drop(s.click("Duplicate").unwrap()));
        let copy = ui.0.active_plan().unwrap();
        assert_eq!(ui.0.doc.name(copy), Ok("L1 2"));
        ui.enter("View Name", "Fire plan");
        assert_eq!(ui.0.doc.name(copy), Ok("Fire plan"));
        // Below the cut the walls are only seen from above.
        ui.enter("Cut Height", "3500");
        assert!(ui.0.plans[&copy].walls.iter().all(|w| !w.is_cut));
        ui.act(|s| drop(s.click("Save as template").unwrap()));
        assert_eq!(ui.0.doc.templates().len(), 1);
        assert_eq!(ui.0.doc.template_of(copy), Some(ui.0.doc.templates()[0]));
        ui.act(|s| drop(s.click("Delete").unwrap()));
        assert!(ui.0.doc.view_kind(copy).is_err());
        ui.0.active = None;
        ui.act(|s| drop(s.click("Delete").unwrap()));
        assert!(ui.0.status().contains("at least one"), "{}", ui.0.status());
    }

    #[test]
    fn sheets_are_made_filled_and_printed() {
        let (mut ui, _) = room();
        ui.0.browser.folded.extend([
            "Floor Plans",
            "Elevations",
            "Sections",
            "Drafting Views",
            "3D Views",
            "Legends",
            "Schedules",
        ]);
        ui.act(|s| drop(s.click("New sheet").unwrap()));
        let id = ui.0.doc.sheets()[0];
        ui.centre_of("A101: Unnamed");
        ui.enter("Sheet Name", "Ground floor");
        ui.enter("Project Name", "Clinic");
        assert_eq!(ui.0.doc.project().name, "Clinic");
        let place = |ui: &mut Ui, i: usize| {
            let choice = sheet::choices(&ui.0.doc, ui.0.doc.sheet(id).unwrap()).remove(i);
            let _ = ui.0.edit_sheet(sheet::Edit::Place(choice));
        };
        // The first plan, then the south elevation, then the model.
        place(&mut ui, 0);
        let names = sheet::choices(&ui.0.doc, ui.0.doc.sheet(id).unwrap());
        let find = |name: &str| names.iter().position(|c| c.to_string() == name).unwrap();
        let (south, model) = (find("South Elevation"), find("Isometric"));
        place(&mut ui, south);
        place(&mut ui, model - 1);
        assert_eq!(
            ui.0.doc.sheet(id).unwrap().viewports.len(),
            3,
            "{}",
            ui.0.status()
        );
        let _ = ui.0.edit_sheet(sheet::Edit::Scale(50));
        assert_eq!(ui.0.doc.sheet(id).unwrap().viewports[2].scale, 50);

        // All three are in the middle. Dragging takes the one on top.
        let middle = Point::new(700.0, 481.0);
        let before = ui.0.doc.sheet(id).unwrap().viewports[2].at;
        ui.drag(
            middle,
            Point::new(800.0, 431.0),
            keyboard::Modifiers::empty(),
        );
        let after = ui.0.doc.sheet(id).unwrap().viewports[2].at;
        assert!(
            after.x > before.x + 10.0 && after.y > before.y + 5.0,
            "{after:?}"
        );

        let bytes = sheet::pdf(&ui.0.doc, &ui.0.model, &ui.0.view.scene, &[id]);
        let text = String::from_utf8_lossy(&bytes);
        for shown in ["(Clinic)", "(Ground floor)", "(A101)", "(1 : 100)"] {
            assert!(text.contains(shown), "{shown}");
        }
        assert!(
            text.matches(" l\n").count() > 60,
            "the views are there as lines"
        );
        // What it says about the selected view pushes the rest out of sight.
        ui.0.sheets.get_mut(&id).unwrap().selected = None;
        ui.act(|s| drop(s.click("Delete this sheet").unwrap()));
        assert!(ui.0.doc.sheets().is_empty() && ui.0.sheets.is_empty());
    }

    #[test]
    fn furniture_is_placed_turned_and_its_family_edited() {
        let (mut ui, [a, b]) = room();
        ui.type_keys("cm");
        ui.centre_of("New Components");
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.click(middle);
        ui.named(key::Named::Escape);
        let desk = *ui.0.model.components().keys().next().expect("a desk");
        ui.click(middle);
        assert_eq!(ui.0.view.selected.first(), Some(&desk), "{}", ui.0.status());
        ui.named(key::Named::Space);
        let turn = ui.0.doc.parameter(desk, BuiltIn::Rotation).unwrap().value;
        assert_eq!(turn, Some(Value::Angle(std::f64::consts::FRAC_PI_2)));

        ui.act(|s| drop(s.click("Edit family").unwrap()));
        let family = ui.0.doc.family_of(desk).unwrap();
        assert!(ui.0.dock.is_visible(Panel::Family(family)));
        ui.enter("Width value", "2000");
        let outline = |ui: &Ui| {
            let outline = &ui.0.model.components()[&desk].prisms[0].outline;
            let y = || outline.iter().map(|p| p.y);
            (y().fold(f64::MIN, f64::max) - y().fold(f64::MAX, f64::min)).round()
        };
        assert_eq!(outline(&ui), 2000.0, "turned, so its width runs north");
        // A size that makes no sense changes nothing, and says why.
        ui.enter("Width value", "0");
        assert_eq!(outline(&ui), 2000.0);
        assert!(ui.0.status().contains("no size"), "{}", ui.0.status());

        let send = |ui: &mut Ui, message| {
            let _ = ui.0.update(Message::Family(family, message));
        };
        let parts = ui.0.doc.solids(family).unwrap().len();
        send(
            &mut ui,
            family::Message::AddPart(family::PartKind::Cylinder),
        );
        assert_eq!(ui.0.doc.solids(family).unwrap().len(), parts + 1);
        assert_eq!(ui.0.model.components()[&desk].prisms.len(), parts + 1);
        send(
            &mut ui,
            family::Message::Typed(family::Slot::NewName, "Lift".into()),
        );
        send(&mut ui, family::Message::AddParameter);
        assert_eq!(ui.0.doc.family_parameters(family).len(), 5);
        let top = family::Slot::Part(parts, 4);
        send(&mut ui, family::Message::Typed(top, "Height + Lift".into()));
        send(&mut ui, family::Message::Submitted);
        let (_, high) = ui.0.model.components()[&desk].extent();
        assert_eq!(high, 830.0, "{}", ui.0.status());

        // A part is made of what a parameter says, once there is one.
        ui.0.change("Steel", |t| t.add_material("Steel").map(|_| ()));
        let steel = ui.0.doc.materials().into_iter().max().unwrap();
        let of = family::Slot::NewName;
        send(&mut ui, family::Message::Typed(of, "Made Of".into()));
        let kind = family::Kind(paramaxis_core::DataType::Material);
        send(&mut ui, family::Message::NewKind(kind));
        send(&mut ui, family::Message::AddParameter);
        let made = ui.0.doc.material_parameters(family);
        assert_eq!(made.len(), 1, "{}", ui.0.status());
        send(
            &mut ui,
            family::Message::OfMaterial(parts, "Made Of".into()),
        );
        send(&mut ui, family::Message::Material(made[0].0, Some(steel)));
        let coat = ui.0.doc.material(steel).unwrap().coat;
        let shape = &ui.0.model.components()[&desk];
        assert_eq!(shape.prisms.last().unwrap().color, coat.color);
        assert_ne!(shape.prisms[0].color, coat.color);
    }

    #[test]
    fn stairs_are_redrawn_and_go_on_up() {
        use paramaxis_core::{Category, Line2, Point2, TopConstraint};
        let mut ui = Ui::with(paramaxis_core::starter::empty().unwrap());
        let mut stair = None;
        ui.0.change("Stair", |t| {
            let level = t.levels()[0];
            for z in [6000.0, 9000.0] {
                t.create_level(None, z)?;
            }
            let kind = t.types_in(Category::Stairs)[0];
            let run = Line2::new(Point2::new(0.0, 0.0), Point2::new(4320.0, 0.0));
            let top = TopConstraint::Unconnected { height: 3000.0 };
            stair = Some(t.create_stair(kind, level, top, 1000.0, vec![run])?);
            Ok(())
        });
        let stair = stair.unwrap();
        ui.0.select(Some(stair));
        let high = |ui: &Ui| ui.0.model.components()[&stair].extent().1;
        let was = high(&ui);
        let last = *ui.0.doc.levels_over_stair(stair).last().unwrap();
        let to = |on_to| Message::Properties(properties::Message::ContinueStair(on_to));
        let _ = ui.0.update(to(Some(last)));
        assert!((high(&ui) - was - 6000.0).abs() < 1e-6, "{}", high(&ui));
        assert_eq!(ui.0.status(), "Ready");

        ui.choose("Redraw");
        assert!(matches!(&ui.0.tool, Some(Tool::Stair(t)) if t.is_redrawing()));
        let plan = *ui.0.plans.keys().next().unwrap();
        let size = ui.0.plans[&plan].seen.get();
        let view = ui.0.plans[&plan].transform(size);
        let screen = |x: f64, y: f64| in_pane(view.to_screen(Point2::new(x, y), size), size);
        // Shorter than it has to be, so its risers are too tall.
        ui.click(screen(300.0, 400.0));
        ui.click(screen(3000.0, 400.0));
        ui.named(key::Named::Enter);
        assert!(ui.0.status().contains("type allows"), "{}", ui.0.status());
        assert!(ui.0.tool.is_none() && ui.0.view.selected.contains(&stair));
        let kind = ui.0.doc.types_in(Category::Stairs)[0];
        assert_eq!(ui.0.doc.instances_of(kind), [stair]);
        assert_eq!(ui.0.doc.stair_goes_on_to(stair), Ok(Some(last)));
    }

    #[test]
    fn landings_are_sketched() {
        use paramaxis_core::{Category, Line2, Point2, TopConstraint};
        let mut ui = Ui::with(paramaxis_core::starter::empty().unwrap());
        let mut stair = None;
        ui.0.change("Stair", |t| {
            let (level, kind) = (t.levels()[0], t.types_in(Category::Stairs)[0]);
            let line =
                |a: f64, b: f64, c: f64, d: f64| Line2::new(Point2::new(a, b), Point2::new(c, d));
            let runs = vec![
                line(0.0, 0.0, 0.0, 2160.0),
                line(1200.0, 2160.0, 1200.0, 0.0),
            ];
            let top = TopConstraint::Unconnected { height: 3000.0 };
            stair = Some(t.create_stair(kind, level, top, 1000.0, runs)?);
            Ok(())
        });
        let stair = stair.unwrap();
        ui.0.select(Some(stair));
        ui.choose("Edit landings");
        let Some(Tool::Sketch(sketch)) = &ui.0.tool else {
            panic!("{}", ui.0.status());
        };
        assert!(sketch.is_of_stair() && sketch.lines().len() == 4);
        ui.centre_of("Stairs: editing landings");
        ui.choose("✓ Finish");
        assert!(ui.0.tool.is_none(), "{}", ui.0.status());
        assert!(ui.0.doc.has_sketched_landings(stair));
        ui.choose("Edit run 2");
        ui.centre_of("Stairs: editing run 2");
        ui.choose("✓ Finish");
        assert!(ui.0.tool.is_none() && !ui.0.doc.has_sketched_runs(stair));
        let wide = [
            (-900.0, 0.0),
            (500.0, 0.0),
            (500.0, 2160.0),
            (-500.0, 2160.0),
        ];
        let wide = wide.map(|(x, y)| Point2::new(x, y)).to_vec();
        ui.0.change("Run", |t| t.set_stair_run(stair, 0, vec![wide].into()));
        ui.choose("Straight runs");
        assert!(!ui.0.doc.has_sketched_runs(stair));
        ui.choose("Usual landings");
        assert!(!ui.0.doc.has_sketched_landings(stair));
    }

    #[test]
    fn stairs_and_curtain_walls_are_drawn() {
        let mut ui = Ui::with(sample::empty().unwrap());
        ui.act(|s| drop(s.click("Stair").unwrap()));
        ui.enter("Run", "1200");
        ui.click(Point::new(PLAN.x + 60.0, PLAN.y + 200.0));
        // Far enough to take it all the way up.
        ui.click(Point::new(PLAN.x + 60.0, PLAN.y - 120.0));
        if ui.0.model.components().is_empty() {
            ui.named(key::Named::Enter);
        }
        let stair = *ui.0.model.components().keys().next().expect("a stair");
        assert_eq!(
            ui.0.doc.category(stair),
            Ok(Category::Stairs),
            "{}",
            ui.0.status()
        );
        let width = ui.0.doc.parameter(stair, BuiltIn::RunWidth).unwrap().value;
        assert_eq!(width, Some(Value::Length(1200.0)));
        ui.0.change("Delete", |t| t.delete(stair));

        ui.type_keys("wa");
        let types = ui.0.doc.types_of(ui.0.doc.wall_family());
        let curtain = types
            .into_iter()
            .find(|t| ui.0.doc.curtain_grid(*t).is_some());
        ui.wall_tool().settings.wall_type = curtain.expect("a curtain wall type");
        ui.click(PLAN);
        ui.click(Point::new(PLAN.x + 150.0, PLAN.y));
        let wall = *ui.0.model.walls().keys().next().unwrap();
        assert!(ui.0.model.components()[&wall].prisms.len() > 6);
        // It is picked as a wall.
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        ui.click(Point::new(PLAN.x + 70.0, PLAN.y));
        assert_eq!(ui.0.view.selected.first(), Some(&wall));
    }

    #[test]
    fn lines_are_drawn_on_the_work_plane() {
        use paramaxis_core::Line2;
        let (mut ui, [a, b]) = room();
        ui.named(key::Named::Escape);
        ui.0.run(Command::Select);
        let lines = |ui: &Ui| -> Vec<_> { ui.0.doc.model_lines().map(|(id, _)| id).collect() };
        // A plan draws on its own level.
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        ui.choose("Model line");
        ui.click(middle);
        ui.click(Point::new(middle.x + 60.0, middle.y));
        ui.named(key::Named::Enter);
        let first = lines(&ui)[0];
        let level = ui.0.doc.model_line(first).unwrap().plane;
        assert!(matches!(level, WorkPlane::Level(_)), "{}", ui.0.status());
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        // It can be picked, and drawn on from then on.
        ui.click(Point::new(middle.x + 25.0, middle.y));
        assert!(ui.0.view.selected.contains(&first));

        // The face of a wall, looked at squarely.
        ui.0.run(Command::Review(review::Page::WorkPlane));
        ui.choose("Pick in a view…");
        ui.click(a);
        let Some(WorkPlane::Upright(face)) = ui.0.work_plane else {
            panic!("{}", ui.0.status());
        };
        ui.0.run(Command::ShowPlane);
        ui.0.run(Command::Viewer);
        let source = Source::WorkPlane;
        assert!(ui.0.elevations.contains_key(&source));
        ui.type_keys("li");
        ui.choose("Rectangle");
        let send = |ui: &mut Ui, m| drop(ui.0.update(Message::Elevation(source, m)));
        let across = |ui: &Ui, d: f64| ui.0.elevations[&source].plane().across(face.at(d));
        for (along, z) in [(1000.0, 500.0), (2000.0, 1500.0)] {
            let at = paramaxis_core::Point2::new(across(&ui, along), z);
            send(&mut ui, elevation::Message::Drawing(at, 50.0));
            send(&mut ui, elevation::Message::Drew(at, 20.0));
        }
        let all = lines(&ui);
        assert_eq!(all.len(), 2, "{}", ui.0.status());
        let points = ui.0.doc.model_line_points(all[1]).unwrap();
        assert!(points.iter().all(|(p, _)| face.left_of(*p).abs() < 1e-6));
        assert!((points[2].1 - 1500.0).abs() < 1e-6);
        // Nothing else can be left on a view that is not kept.
        ui.0.run(Command::Note);
        send(
            &mut ui,
            elevation::Message::Drew(paramaxis_core::Point2::new(0.0, 0.0), 20.0),
        );
        assert!(ui.0.status().starts_with("Only model lines"));
        ui.0.run(Command::Select);

        // A plane that goes takes the viewer with it, and what was on it.
        let line = Line2::new(
            paramaxis_core::Point2::new(0.0, 0.0),
            paramaxis_core::Point2::new(0.0, 4000.0),
        );
        ui.0.change("Plane", |t| t.create_reference_plane(Some("P"), line));
        let plane = ui.0.doc.reference_planes()[0].0;
        ui.0.set_work_plane(Some(WorkPlane::Datum(plane)));
        assert!(ui.0.elevations.contains_key(&source));
        ui.0.change("Delete", |t| t.delete(plane));
        assert_eq!(ui.0.work_plane, None);
        assert!(!ui.0.dock.is_open(Panel::Elevation(source)));
        ui.0.run(Command::Viewer);
        assert!(ui.0.status().starts_with("Set a work plane"));
    }

    #[test]
    fn lines_move_to_another_plane_from_the_dialog() {
        use crate::work_plane::Message as M;
        let mut ui = Ui::with(sample::floors(2).unwrap());
        let levels = ui.0.doc.levels();
        let at = paramaxis_core::Point2::new;
        ui.0.change("Line", |t| {
            let points = vec![at(0.0, 0.0), at(900.0, 0.0)];
            t.create_model_line(WorkPlane::Level(levels[0]), points, false)
        });
        let line = ui.0.doc.model_lines().next().unwrap().0;
        ui.0.select(Some(line));
        let wanted = WorkPlane::Level(levels[1]);
        ui.0.run(Command::Review(review::Page::WorkPlane));
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::WorkPlane(m)));
        };
        send(&mut ui, M::Choose(Some(wanted)));
        ui.choose("Stop following it");
        let height = ui.0.doc.elevation(levels[1]).unwrap();
        ui.choose("Move selection onto it");
        let flat = WorkPlane::Flat(height);
        assert_eq!(ui.0.doc.model_line(line).unwrap().plane, flat);
        assert_eq!(ui.0.work_plane, Some(flat));
        assert_eq!(ui.0.review.page, None);
        ui.0.run(Command::CreateSimilar);
        assert!(matches!(&ui.0.tool, Some(Tool::ModelLine(t)) if t.plane == Some(flat)));
    }

    #[test]
    fn everything_of_a_kind_is_tagged_at_once() {
        use crate::tag_all::Message as M;
        let mut ui = Ui::with(paramaxis_core::starter::empty().unwrap());
        let p = paramaxis_core::Point2::new;
        let mut beams = vec![];
        let mut kinds = vec![];
        ui.0.change("Beams", |t| {
            let level = t.levels()[0];
            let kind = t.types_in(Category::StructuralFraming)[0];
            for y in [0.0, 2000.0] {
                let line = paramaxis_core::Line2::new(p(0.0, y), p(5000.0, y));
                beams.push(t.create_beam(kind, level, line, [0.0; 2])?);
            }
            let usual = t.types_in(Category::Tags)[0];
            kinds.push(t.duplicate_type(usual, "Beam marks")?);
            Ok(())
        });
        let view = ui.0.front_plan().unwrap();
        let send = |ui: &mut Ui, m| {
            let _ = ui.0.update(Message::Review(review::Message::Tags(m)));
        };
        ui.0.select(Some(beams[0]));
        ui.0.run(Command::TagAll);
        assert_eq!(
            ui.0.review.page,
            Some(review::Page::Tags),
            "{}",
            ui.0.status()
        );
        // Only the one that is selected, until asked otherwise.
        ui.act(|s| drop(s.find("1 tag").unwrap()));
        send(&mut ui, M::OnlySelected(false));
        let kind = crate::tag_all::Kind::of(&ui.0.doc, kinds[0]);
        send(&mut ui, M::Kind(Category::StructuralFraming, kind));
        ui.choose("A line to each");
        send(&mut ui, M::Length("far".into()));
        ui.act(|s| drop(s.find("2 tags").unwrap()));
        send(&mut ui, M::Length("20".into()));
        ui.choose("Add tags");
        assert_eq!(ui.0.status(), "Added 2 tags.");
        assert_eq!(ui.0.doc.tagged(view).len(), 2);
        let tags = ui.0.doc.instances_of(kinds[0]);
        assert_eq!(tags.len(), 2);
        let leader = ui.0.doc.parameter(tags[0], BuiltIn::Leader).unwrap().value;
        assert_eq!(leader, Some(Value::YesNo(true)));
        let turn = ui.0.doc.tag_turn(tags[0]);
        assert_eq!(turn, Ok(paramaxis_core::TagTurn::Along));
        ui.0.run(Command::TagAll);
        assert!(ui.0.status().contains("already"), "{}", ui.0.status());
        assert_eq!(ui.0.review.page, None);
        // One undo takes them all away.
        ui.0.doc.undo(1);
        assert!(ui.0.doc.tagged(view).is_empty());
    }

    /// Makes the pictures in Help, in `docs/help`. Run it again when the
    /// window changes:
    /// `ICED_TEST_BACKEND=wgpu cargo test --release -p paramaxis help_pictures -- --ignored`
    #[test]
    #[ignore = "draws with the graphics card and writes into docs/help"]
    fn help_pictures() {
        use paramaxis_core::Facing;
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/help");
        std::fs::create_dir_all(&folder).unwrap();
        let scratch = std::env::temp_dir().join(format!("paramaxis-help-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        let window = Size::new(1500.0, 900.0);
        // A part of the window, in its own units, as a picture no wider than it needs.
        let save = |ui: &Ui, name: &str, part: [f32; 4]| {
            let whole = scratch.join(format!("{name}-whole.png"));
            let _ = std::fs::remove_file(scratch.join(format!("{name}-whole-wgpu.png")));
            let mut s = Simulator::with_size(Settings::default(), window, ui.0.view());
            // The first draw starts loading what is drawn later.
            let _ = s.snapshot(&ui.0.theme());
            std::thread::sleep(std::time::Duration::from_secs(1));
            let _ = s.snapshot(&ui.0.theme()).unwrap().matches_image(&whole);
            // It is written with the name of the renderer added.
            let drawn = image::open(scratch.join(format!("{name}-whole-wgpu.png"))).unwrap();
            let scale = drawn.width() as f32 / window.width;
            let [x, y, w, h] = part.map(|v| (v * scale) as u32);
            let cut = drawn.crop_imm(x, y, w, h);
            let wide = 900.min(cut.width());
            let high = cut.height() * wide / cut.width();
            let small = cut.resize_exact(wide, high, image::imageops::FilterType::Lanczos3);
            small.save(folder.join(format!("{name}.png"))).unwrap();
        };
        let mut ui = Ui::with(sample::empty().unwrap());
        let _ = ui.0.update(Message::File(files::Message::Starter));
        ui.type_keys("zf");
        let plan = [330.0, 165.0, 678.0, 485.0];
        let model = [1008.0, 165.0, 492.0, 485.0];
        save(&ui, "first-hour", [0.0, 0.0, 1500.0, 900.0]);
        save(&ui, "rooms", plan);
        save(&ui, "site", model);
        save(&ui, "schedules", [330.0, 672.0, 1170.0, 160.0]);
        // Part way through drawing a wall.
        ui.type_keys("wa");
        ui.click(PLAN);
        ui.move_to(Point::new(PLAN.x + 160.0, PLAN.y));
        save(&ui, "draw-walls", plan);
        ui.named(key::Named::Escape);
        ui.named(key::Named::Escape);
        let window_id = ui.0.doc.types_in(Category::Windows).into_iter();
        let mut windows = window_id.flat_map(|t| ui.0.doc.instances_of(t));
        ui.0.set_selection(windows.next().into_iter().collect());
        save(&ui, "doors-windows", [0.0, 165.0, 1005.0, 485.0]);
        ui.0.set_selection(Default::default());
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Elevation(
                Source::Facing(Facing::South),
            ))));
        save(&ui, "elevations", [330.0, 165.0, 1170.0, 485.0]);
        let sheet = ui.0.doc.sheets()[0];
        let _ =
            ui.0.update(Message::Browser(browser::Message::Open(Panel::Sheet(
                sheet,
            ))));
        save(&ui, "sheets", [330.0, 165.0, 1170.0, 485.0]);
        let _ = std::fs::remove_dir_all(&scratch);
    }
}
