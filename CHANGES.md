# Changes

What is new in each version of Paramaxis. The newest is first. Help, About Paramaxis shows the
notes for the version that is running.

A new version needs its number in `Cargo.toml`, under `[workspace.package]`, and a section here
headed with the same number. The app shows the section that matches it.

## 0.1.2 (25 December 2026)

The same Paramaxis as 0.1.1, packaged for more computers and in more ways. Projects are still
file format 202.

- **On Windows.** An `.msi` installer for x64, x86 and ARM64, signed by UCS Care Group Limited,
  and a portable zip of each. Uninstall 0.1.1 first, as it used another kind of installer.
- **On a Mac.** One disk image for Apple silicon and Intel, and `paramaxis-cli` in a zip of its
  own.
- **On Linux.** x86_64 and aarch64, each as a `.deb`, an `.rpm`, an AppImage that can update
  itself, a Flatpak and a `.tar.gz`. The app is now known to the desktop as
  `io.github.ucslabs.paramaxis`.
- **Checking a download.** Every file is in `SHA256SUMS.txt`, with a record of how GitHub built
  it.

## 0.1.1 (24 December 2026)

Paramaxis for Windows, Linux and FreeBSD as well as the Mac. It does the same as 0.1.0, and
projects are still file format 202.

- **On Windows.** An installer for 64-bit Windows, signed by UCS Care Group Limited. It opens
  `.paramaxis` files when they are double-clicked.
- **On Linux.** A package for x86_64, with a script that installs it and its menu entry.
- **On FreeBSD.** The same for FreeBSD on x86_64.
- **New logo.** A new icon for the app on all four.

## 0.1.0 (21 December 2026)

The first version, for trying out. Projects saved by it are file format 202, and later versions
will open them.

- **Modelling.** Walls with layers, profiles, slants, sweeps and reveals; curtain walls; doors and
  windows; floors, roofs, ceilings and soffits; stairs, ramps and railings; columns, beams,
  braces, trusses, footings and rebar; ducts, pipes, cable trays and fittings; furniture and
  families drawn in Paramaxis.
- **Rooms and areas.** Rooms, area plans, colour schemes and fills.
- **Views and drawings.** Plans, ceiling plans, elevations, sections, callouts, drafting views,
  legends and 3D views with cameras, walkthroughs, sun and shadows. View templates, filters,
  phases and design options.
- **Annotation.** Dimensions, tags, text, keynotes, spot heights and revisions.
- **Schedules.** Calculated columns, filters, sorting and totals, and lettering and row heights
  of their own on sheets.
- **Sheets.** Sheets with title blocks, printed to PDF or a printer.
- **Site.** Ground from heights or a survey, with areas of other materials and labelled contours;
  property lines; cut and fill.
- **Checks.** Clashes, services, flows, heating and cooling, energy in a year and structural
  analysis. Results of the last three are indicative only.
- **Working with others.** Worksharing with a central file, links, and IFC, DWG and DXF in and
  out.
- **Assistants.** A built-in MCP server and a command line, `paramaxis-cli`. Assistants can
  model, draw on views and sheets, and see pictures of the 3D view, plans, elevations, sections
  and sheets.
- **On a Mac.** Projects open by double-clicking them in the Finder.
- **Getting started.** A starter house under File, a guide to the first hour in Help, and
  pictures in Help of what the main topics are about.

What it does not do yet is listed under Known gaps in `docs/progress.md`.
