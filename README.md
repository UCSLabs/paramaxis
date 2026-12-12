# Paramaxis

A parametric BIM authoring tool written in Rust, with planned MCP support.

Early development. The core library models families, types, parameters, levels
and straight walls, with undo. The application is a trial of the iced UI toolkit
(see `docs/iced-trial.md`), showing a sample building. There is no MCP support yet.

## Layout

- `crates/paramaxis-core`: building model library
- `crates/paramaxis-view`: 3D scene, camera and wgpu renderer, independent of the UI
- `crates/paramaxis`: desktop application

## Run

    cargo run --release -p paramaxis

In the 3D view, click to select, scroll to zoom, drag with the middle button to
pan, and drag with the right button (or Shift and middle) to orbit.

## Licence

Not yet decided.
