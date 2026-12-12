//! Drawing tools for Paramaxis, independent of any user interface.
//!
//! A host turns its input into a [`Pointer`] in model coordinates, and draws
//! whatever the tool reports. All lengths are in millimetres.

mod geometry;
mod plan;
mod snap;
mod wall_tool;

pub use plan::{CUT_HEIGHT, PlanWall, pick, walls_on};
pub use snap::{Snap, SnapKind, SnapOverride, length_increment};
pub use wall_tool::{Clicked, Direction, Pointer, Shape, WallSettings, WallTool};
