# iced trial

A test of whether iced 0.14 suits the desktop app, run on 12 December 2026 on
an Apple M5 Max with a 2560 × 1440, 60 Hz display. The window was 1600 × 1000.

**Result: no blocker found.** It passes both tests set beforehand: 60 frames a
second, and docking without fighting the framework.

## Speed

Release build, milliseconds between frames, display sync on:

| | 10,240 walls: median | 99th percentile | 102,400 walls: median | 99th percentile |
|---|---|---|---|---|
| Orbit the 3D view | 16.7 | 17.3 | 16.7 | 17.4 |
| Scroll the schedule | 16.7 | 17.2 | 16.7 | 17.2 |
| Edit a wall every frame | 16.7 | 17.3 | 32.0 | 34.6 |
| Move a level every frame | 16.7 | 16.9 | 45.4 | 46.5 |

With display sync off, a typical frame at 10,240 walls takes 2.5 to 4.4 ms, with
isolated frames up to 19 ms.

The slowdown at 102,400 walls is ours, not iced's: every edit rebuilds the whole
scene and wall list. Peak memory was 164 MB and 1.5 GB respectively. The larger
figure includes 600 undo steps and has not been investigated.

To repeat it:

    cargo run --release -p paramaxis -- --bench [--floors 200]

Set `ICED_PRESENT_MODE=immediate` to turn display sync off.

## What worked

- The 3D renderer (`paramaxis-view`) has no iced code and shares iced's GPU
  device. It redraws only when the view changes.
- Tabs that drag between panes took about 200 lines on top of iced's pane grid.
- iced's headless test tools can click, type and drag in the real interface, so
  the UI is covered by ordinary `cargo test`.

## What to plan for

- **No list that builds only its visible rows.** We wrote one for the schedule;
  it needs fixed row heights.
- **Hidden tabs forget their state**, such as scroll position. The app has to
  keep it, as the schedule does.
- **Text fields do not report losing focus.** Edits apply on Enter, when the
  pointer leaves the palette, or when the selection changes.
- **Bold text fell back to a monospace font.** We will need to bundle fonts.
- **No screen reader support.**

## Not tested

Windows and Linux, high-density displays, integrated graphics, tear-off
windows, several 3D views at once, and input methods for other languages.
