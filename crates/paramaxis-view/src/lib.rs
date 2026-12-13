//! 3D view of a Paramaxis model.
//!
//! This crate knows nothing about the user interface. A host supplies a wgpu
//! device and render pass, and turns its own input into [`Camera`] calls.

mod camera;
mod outline;
mod renderer;
mod scene;

pub use camera::{Camera, FlatView, Projection, Ray};
pub use outline::Viewpoint;
pub use renderer::{Frame, Renderer, Sunlight};
pub use scene::Scene;
