//! Drawing tools for Paramaxis, independent of any user interface.
//!
//! A host turns its input into a [`Pointer`] in model coordinates, and draws
//! whatever the tool reports. All lengths are in millimetres.

mod annotate;
mod component_tool;
mod curtain_tool;
mod datum;
mod draft_tool;
mod elevation;
mod eye_tool;
mod gauge;
mod geometry;
mod join_tool;
mod layers;
mod modify;
mod opening_tool;
mod pen;
mod pick;
mod plan;
mod plane_tool;
mod run_tool;
mod shapes;
mod side_drag;
mod site_tool;
mod sketch;
mod snap;
mod stair_tool;
mod structure_tool;
mod text_tool;
mod wall_tool;
mod wrap;

pub use annotate::{DimensionTool, NoteTool, Prefer, can_tag, tag_place};
pub use component_tool::{ComponentSettings, ComponentTool};
pub use curtain_tool::{CurtainJob, CurtainPreview, CurtainTool};
pub use datum::{LevelTool, LineKind, LineTool, round_elevation};
pub use draft_tool::{DraftKind, DraftTool, KeynoteFrom, planes_facing};
pub use elevation::{
    CutFace, CutLayers, Plane, cut_faces, cut_layers, depths, extent, stepped_faces, stepped_layers,
};
pub use eye_tool::{EyeKind, EyeTool};
pub use gauge::{Gauge, Measures, gauges, gauges_in};
pub use join_tool::{Corner, JoinTool};
pub use modify::{ModifySettings, ModifyTool, OnSide, Op, Outcome};
pub use opening_tool::{HoleSettings, HoleTool, OpeningSettings, OpeningTool};
pub use paramaxis_core::Facing;
pub use pen::Pen;
pub use plan::{
    CEILING_CUT, CUT_HEIGHT, LayerShape, PlanLine, PlanOpening, PlanSlab, PlanWall, ceilings_on,
    components_on, elements_in, faces_at, layer_shapes_on, layers_on, lines_on, model_lines_on,
    pick_all, slabs_on, walls_on, with_symbols,
};
pub use plane_tool::ModelLineTool;
pub use run_tool::{RunSettings, RunTool};
pub use shapes::Shape;
pub use side_drag::{SideBox, SideDrag, SideMove, move_from_side, side_boxes};
pub use site_tool::{SiteKind, SiteTool};
pub use sketch::{Sketch, SketchMode, SketchSettings};
pub use snap::{Snap, SnapKind, SnapOverride, length_increment};
pub use stair_tool::{RailingTool, StairSettings, StairTool};
pub use structure_tool::{StructureKind, StructureSettings, StructureTool};
pub use text_tool::TextTool;
pub use wall_tool::{Clicked, Direction, Pointer, WallSettings, WallTool};
