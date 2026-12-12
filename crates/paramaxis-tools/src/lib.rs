//! Drawing tools for Paramaxis, independent of any user interface.
//!
//! A host turns its input into a [`Pointer`] in model coordinates, and draws
//! whatever the tool reports. All lengths are in millimetres.

mod geometry;
mod modify;
mod opening_tool;
mod plan;
mod sketch;
mod snap;
mod wall_tool;

pub use modify::{ModifySettings, ModifyTool, Op, Outcome};
pub use opening_tool::{OpeningSettings, OpeningTool};
pub use plan::{
    CUT_HEIGHT, PlanOpening, PlanSlab, PlanWall, elements_in, pick_all, slabs_on, walls_on,
};
pub use sketch::{Sketch, SketchMode, SketchSettings};
pub use snap::{Snap, SnapKind, SnapOverride, length_increment};
pub use wall_tool::{Clicked, Direction, Pointer, Shape, WallSettings, WallTool};
