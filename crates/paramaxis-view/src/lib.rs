//! 3D view of a Paramaxis model.
//!
//! This crate knows nothing about the user interface. A host supplies a wgpu
//! device and render pass, and turns its own input into [`Camera`] calls. Only a
//! [`Shot`], which is a picture for paper, finds a device for itself.

mod camera;
mod cut;
mod fade;
mod hatching;
mod linework;
mod outline;
mod picture;
mod renderer;
mod scene;
mod strokes;

pub use camera::{Camera, FlatView, NO_STEPS, Projection, Ray};
pub use fade::{fade, set_fade};
pub use hatching::Ruled;
pub use outline::Viewpoint;
pub use picture::Shot;
pub use renderer::{Frame, Renderer, Sunlight};
pub use scene::Scene;
pub use strokes::Lines;
