# Paramaxis roadmap

**Draft for review.** It restates the existing `docs/progress.md`, the IFC plan and the releases in the shared format. The 354
finished items are grouped into features that a person would recognise. It adds no new plans or dates. How far each feature
is stands in `roadmap-state.json`.

**Goal:** an open, clean-room building information modelling program where plans, elevations, sections, 3D, schedules and
sheets are all views of one model.

A finished feature can still have limits. [progress.md](progress.md) lists them under "Known gaps in finished
slices", and keeps the full history and the parity table. "Depends on" is filled in only where the documents say so.

## Model a building

### MODEL-01 Model walls, floors, roofs and ceilings

**Outcome:** A person can draw the main parts of a building in plan and in 3D.
**Status:** done
**Depends on:** none stated.

- Walls join, have layers, and can be curved, slanted or given a profile.
- Floors, ceilings and roofs are sketched, and roofs can slope.
- Source: `docs/progress.md`, Done, items 3, 5, 9, 11, 41, 47 and 210; `CHANGES.md`, 0.1.0.

### MODEL-02 Add doors, windows and openings

**Outcome:** A person can place doors, windows and openings and change their types.
**Status:** done
**Depends on:** none stated.

- Fifteen designs are built in, with sizes for frames and panes.
- Openings can go through one floor or roof, or through several as a shaft.
- Source: `docs/progress.md`, Done, items 7, 15, 16, 133 and 248; `CHANGES.md`, 0.1.0.

### MODEL-03 Add stairs, ramps, railings and curtain walls

**Outcome:** A person can model how people move through a building and its glazed walls.
**Status:** done
**Depends on:** none stated.

- Stairs can have landings and winders, be spiral, and go up several storeys.
- Grid lines, mullions and panels of curtain walls can be changed by hand.
- Source: `docs/progress.md`, Done, items 23, 39, 48, 187 and 188; `CHANGES.md`, 0.1.0.

### MODEL-04 Model structure in concrete and steel

**Outcome:** A person can add columns, beams, braces, trusses, footings and rebar.
**Status:** done
**Depends on:** none stated.

- Beams are cut back where they meet columns and other beams.
- Source: `docs/progress.md`, Done, items 27 and 251; `CHANGES.md`, 0.1.0.

### MODEL-05 Model building services

**Outcome:** A person can add ducts, pipes, cable trays, fittings and circuits.
**Status:** done
**Depends on:** none stated.

- Flow and pressure are added up along a system.
- A schedule of a panel's circuits can go on a sheet.
- Source: `docs/progress.md`, Done, items 28, 30 and 284; `CHANGES.md`, 0.1.0.

### MODEL-06 Make and reuse families

**Outcome:** A person can draw their own components, resize them by parameters and use them again.
**Status:** done
**Depends on:** none stated.

- Families can use blends, turned parts and voids.
- Sweeps and revolves of any profile can be made.
- Source: `docs/progress.md`, Done, items 22, 54, 75 and 350; `CHANGES.md`, 0.1.0.

### MODEL-07 Define rooms and areas

**Outcome:** A person can measure rooms and areas and colour them by value.
**Status:** done
**Depends on:** none stated.

- Room lines and area boundaries follow walls.
- Colour schemes work by value or by range.
- Source: `docs/progress.md`, Done, items 12, 18, 129, 246 and 260; `CHANGES.md`, 0.1.0.

### MODEL-08 Plan phases, options and groups

**Outcome:** A person can show stages of work, compare designs and repeat a set of parts.
**Status:** done
**Depends on:** none stated.

- Phases and design options can be set for each view.
- Groups can be saved to files and used in other projects.
- Source: `docs/progress.md`, Done, items 26, 252 and 262; `CHANGES.md`, 0.1.0.

### SITE-01 Model the site

**Outcome:** A person can model the ground, property lines and simple building masses.
**Status:** done
**Depends on:** none stated.

- Ground comes from heights or a survey, with labelled contours.
- Cut and fill is estimated.
- Source: `docs/progress.md`, Done, items 29, 31, 264 and 275; `CHANGES.md`, 0.1.0.

## Views and documents

### VIEW-01 See one model in every view

**Outcome:** A change in one view shows in plans, elevations, sections and 3D.
**Status:** done
**Depends on:** none stated.

- Callouts, drafting views, legends, crops and section boxes are available.
- Source: `docs/progress.md`, Done, items 3, 10, 52, 83, 196 and 197; `CHANGES.md`, 0.1.0.

### VIEW-02 Control how views look

**Outcome:** A person can set line weights, patterns, filters and templates for views.
**Status:** done
**Depends on:** none stated.

- Templates work for plans, elevations, sections and 3D views.
- One element can be drawn differently in one view.
- Source: `docs/progress.md`, Done, items 20, 94, 96, 98 and 276; `CHANGES.md`, 0.1.0.

### VIEW-03 Show cameras, walkthroughs, sun and shadows

**Outcome:** A person can present the building in 3D.
**Status:** done
**Depends on:** none stated.

- Walkthroughs play and are saved as pictures.
- Shadows follow the date, time and place.
- Source: `docs/progress.md`, Done, items 74, 77, 91 and 124; `CHANGES.md`, 0.1.0.

### DOC-01 Annotate drawings

**Outcome:** A person can add dimensions, tags, notes, keynotes and revisions.
**Status:** done
**Depends on:** none stated.

- Dimensions and tags follow the model, also on elevations and sections.
- Tags keep clear of each other and of other writing.
- Source: `docs/progress.md`, Done, items 19, 37, 43, 141 and 254; `CHANGES.md`, 0.1.0.

### DOC-02 Make schedules

**Outcome:** A person can list and total what is in the model.
**Status:** done
**Depends on:** none stated.

- Schedules can be filtered, sorted, grouped and calculated.
- Cells can be edited, and long schedules can be split over sheets.
- Source: `docs/progress.md`, Done, items 13, 36, 184 and 185; `CHANGES.md`, 0.1.0.

### DOC-03 Lay out sheets and print them

**Outcome:** A person can put views on sheets and make a PDF or print.
**Status:** done
**Depends on:** none stated.

- Title blocks can come from CAD files.
- Printer and PDF settings can be saved.
- Source: `docs/progress.md`, Done, items 21, 53, 153 and 175; `CHANGES.md`, 0.1.0.

## Checks and analysis

### CHECK-01 Find clashes and check services and routes

**Outcome:** A person can find problems before the building is built.
**Status:** done
**Depends on:** none stated.

- Clash checks, services checks and paths of travel are available.
- Source: `docs/progress.md`, Done, item 29; `CHANGES.md`, 0.1.0.

### CHECK-02 Get early structural results

**Outcome:** A person can size a frame early, with results marked as indicative.
**Status:** done
**Depends on:** none stated.

- Loads and an elastic analysis of the frame are available.
- Steel, concrete, timber and simple connections are checked to the Eurocodes.
- Source: `docs/progress.md`, Done, items 33, 42, 46, 51 and 266; `CHANGES.md`, 0.1.0.

### CHECK-03 Get early energy results

**Outcome:** A person can estimate heating, cooling and yearly energy, with results marked as indicative.
**Status:** done
**Depends on:** none stated.

- Heating and cooling loads are worked out for each room.
- The energy model can be written as gbXML.
- Source: `docs/progress.md`, Done, items 32, 62 and 266; `CHANGES.md`, 0.1.0.

## Working with others and with assistants

### XCH-01 Exchange IFC, DWG and DXF files

**Outcome:** A person can open and write files for other building and CAD programs.
**Status:** done
**Depends on:** none stated.

- IFC opens and exports.
- DWG and DXF import and export, with named layer setups.
- Source: `docs/progress.md`, Done, items 24, 154 and 263; `CHANGES.md`, 0.1.0.

### XCH-02 Link other models, drawings and scans

**Outcome:** A person can work beside files that others own.
**Status:** done
**Depends on:** none stated.

- Paramaxis projects, IFC, DWG and DXF files can be linked.
- Scans can be linked from E57, LAS, LAZ, PLY and text files.
- Source: `docs/progress.md`, Done, items 34, 39, 50 and 63; `CHANGES.md`, 0.1.0.

### TEAM-01 Work on one project together

**Outcome:** Several people can work on one project through a central file.
**Status:** done
**Depends on:** none stated.

- People can borrow elements and close worksets.
- Backups are kept.
- Source: `docs/progress.md`, Done, items 29 and 38; `CHANGES.md`, 0.1.0.

### AGENT-01 Let an AI assistant work on the open project

**Outcome:** An assistant can model, draw and look at the project over MCP while the person watches.
**Status:** done
**Depends on:** none stated.

- Its changes can be undone like the person's own.
- It has to ask before it saves or exports.
- Source: `docs/progress.md`, Done, items 25, 57, 161, 274 and 348; `CHANGES.md`, 0.1.0.

### AGENT-02 Use Paramaxis from the command line

**Outcome:** A person or a script can check, convert and edit projects without a window.
**Status:** done
**Depends on:** none stated.

- An edit makes all of its changes or none.
- Source: `docs/progress.md`, Done, item 58; `README.md`, Build and run; `CHANGES.md`, 0.1.0.

## The app

### APP-01 Learn and arrange the app

**Outcome:** A new person can find their way and set the app up as they like.
**Status:** done
**Depends on:** none stated.

- There is a starter house, a guide to the first hour and help with pictures.
- The ribbon and the keyboard shortcuts can be changed.
- Source: `docs/progress.md`, Done, items 59, 67, 72, 269, 270 and 279; `CHANGES.md`, 0.1.0.

### APP-02 Save, undo and recover work

**Outcome:** A person does not lose work.
**Status:** done
**Depends on:** none stated.

- Every edit can be undone.
- Unsaved work is offered at the next start after a crash.
- Source: `docs/progress.md`, Done, items 1, 4 and 221; `CHANGES.md`, 0.1.0.

## Safe round trips of IFC files

### IFC-01 Open an IFC file even if parts cannot be built

**Outcome:** One element that cannot be built never stops a file opening.
**Status:** done
**Depends on:** none.

- Such an element becomes a block, and the notes say how many did and why.
- Source: `docs/ifc-fidelity-plan.md`, step 1 (requirement R1).

### IFC-02 Check exported IFC on every change

**Outcome:** A fault in exported IFC stops a change from being merged.
**Status:** done
**Depends on:** none.

- A pinned IfcOpenShell checks the schema, the rules and every shape.
- The samples include structure, services, stairs, ramps, railings and site.
- Source: `docs/ifc-fidelity-plan.md`, step 2 (requirements R2 and R3).

### IFC-03 Keep the identity and data of imported elements

**Outcome:** Other programs recognise what was not edited as the same element.
**Status:** done
**Depends on:** none.

- Identifiers, types, properties, quantities, classifications and position are kept and written back.
- A copy gets a new identifier.
- Source: `docs/ifc-fidelity-plan.md`, step 3 (requirements R4 to R9 and R13).

### IFC-04 Keep the exact shape and materials of imported blocks

**Outcome:** What cannot be edited here goes back as it came.
**Status:** done
**Depends on:** IFC-03.

- Shape, kind and materials are kept, also for reinforcing bars and curved things.
- What is lost is listed on opening and before exporting.
- Source: `docs/ifc-fidelity-plan.md`, step 4 (requirements R10 to R12, R17 and R18).

### IFC-05 Edit imported beams and columns

**Outcome:** Imported beams and structural columns become native when they match closely.
**Status:** planned
**Depends on:** IFC-04.

- Each kind of section goes there and back.
- A section just outside the limits stays a block.
- Source: `docs/ifc-fidelity-plan.md`, step 5 (requirement R14).

### IFC-06 Edit imported pipes, ducts, trays and conduits

**Outcome:** Imported runs become native when they match closely.
**Status:** planned
**Depends on:** IFC-04, IFC-05.

- Two pipes with an imported elbow show one elbow, and one goes back.
- Source: `docs/ifc-fidelity-plan.md`, step 6 (requirement R15).

### IFC-07 Edit imported stairs

**Outcome:** Imported stairs with straight flights and flat landings become native when they match closely.
**Status:** planned
**Depends on:** IFC-04, IFC-05.

- A straight stair and one with a landing become native.
- Spiral and winder stairs stay blocks.
- Source: `docs/ifc-fidelity-plan.md`, step 7 (requirement R16).

## Release and depth

### REL-01 Install on Windows, Mac, Linux and FreeBSD

**Outcome:** A person can install Paramaxis on their own system.
**Status:** done
**Depends on:** none stated.

- Windows installers are signed.
- Linux has several kinds of package.
- Every file is listed with its checksum.
- Source: `docs/progress.md`, To the first release, items 29 to 31; `CHANGES.md`, 0.1.1 and 0.1.2.

### REL-02 Sign and notarise the Mac build

**Outcome:** A person can open the Mac app without a warning from macOS.
**Status:** blocked
**Depends on:** an Apple Developer account.

- The disk image is signed, notarised and stapled.
- Source: `docs/progress.md`, To the first release, item 31; `docs/releasing.md`, Mac with a Developer ID.

### REL-03 Use it for a week on large, varied projects

**Outcome:** Real use has shown what still goes wrong.
**Status:** in_progress
**Depends on:** none stated.

- People use it for a week on projects of different sizes.
- What that finds is fixed or listed as a known limit.
- Source: `docs/progress.md`, To the first release, item 32, and Done, item 273.

### REL-04 Have other people check the results

**Outcome:** People outside the project confirm that files, prints and results are right.
**Status:** in_progress
**Depends on:** other programs, a printer and an engineer.

- IFC, DWG, DXF and gbXML files are opened in other programs.
- A drawing is printed on a real printer.
- An engineer looks at the structural and energy results.
- Source: `docs/progress.md`, To the first release, last paragraph; `docs/ifc-fidelity-plan.md`, what was found in Revit 2027.

### PAR-01 Cover the rest of the command inventory

**Outcome:** A person finds the commands that they expect from a full BIM program.
**Status:** in_progress
**Depends on:** none stated.

- Parity is counted again at each release.
- The largest missing groups are detailed reinforcement and precast, steel fabrication, deeper building services, the analytical model, and more forms in the family editor.
- Source: `docs/progress.md`, Parity.

## Not on this roadmap

The existing roadmap has a section named "Beyond the parity count", with ideas such as BCF issues, scripts in Python and
timber framing. It says that they are not scheduled, so they are not listed as features here.
