# Paramaxis

A parametric BIM authoring tool written in Rust, which AI assistants can use too, over MCP.

Early development. You can draw straight walls in floor plans, put doors and
windows in them, sketch floors, ceilings and pitched roofs, cut sections and look at elevations, edit them in the Properties palette, and see them in 3D and in a schedule, with full undo, and
save projects to file. `docs/roadmap.md` lists what is built and what comes next.

## Layout

- `crates/paramaxis-core`: building model library
- `crates/paramaxis-tools`: floor plans, snapping and the wall tool, independent of the UI
- `crates/paramaxis-view`: 3D scene, camera and wgpu renderer, independent of the UI
- `crates/paramaxis-exchange`: IFC, DWG and DXF files
- `crates/paramaxis-mcp`: the command line, `paramaxis-cli`, and the MCP server for AI assistants
- `crates/paramaxis`: desktop application

## Run

    cargo run --release -p paramaxis

This opens an empty project with two levels. Add a path to open a file, or `-- --floors 20` for a sample
building of 10,240 walls, or `-- --bench` to measure frame times with it.

| | |
|---|---|
| New, open, save | Cmd+N, Cmd+O, Cmd+S, and Cmd+Shift+S to save as |
| Draw walls | `WA`, then click points in a plan. Type a length and press Enter for an exact one. |
| Other shapes | Walls, boundaries, detail lines and model lines can also be circles, ellipses, arcs and polygons, from the second toolbar row. Spline, for all but walls, goes smoothly through each point that you click: press Enter to end it, or click its first point to close it. While drawing a line, change to an arc and back to have them follow each other as one. Type a length or a radius and press Enter; press Enter again to finish. Chain, when off, makes each line separate, and Offset draws to the left of where you click. Radius, when on, rounds each corner between straight lines as you draw, by the size beside it; a corner without room for it stays square. To change a detail or model line later, select it and choose Edit line: add to it, trim it, or delete part of it, then Finish. What comes apart becomes separate lines. Pick lines draws along what you click: the face of a wall, the edge of a floor, a grid or any other line. Press `Tab` before clicking to take all the lines that follow on from it, such as every face round a room; they stop where more than one could be next. Fillet, under Modify for walls and beside Trim in a sketch, rounds the corner between two straight ones. |
| Doors, windows | `DR` or `WN`, then click a wall. Doors open towards the pointer; Space moves the hinge. |
| Plain wall openings | The Opening button, then click each side, or type a width. Height and sill are in Properties. |
| Floors, roofs, ceilings | `FL`, `RF` or `CE`, draw or pick a closed boundary, then Finish. Loops inside it are holes. Roof lines slope unless you select them and untick it, which makes a gable. Select walls and use Attach top to take them up to the roof. |
| Shafts | The Shaft button, then draw a boundary and Finish. It cuts every floor, ceiling and roof between its base and top. |
| Rooms | `RM`, then click in an enclosed space, or Fill every space. Boundary line divides a space without a wall. Pick a room by its label. |
| Area plans | Choose one under New area plan in the Project Browser. It starts with a boundary round the building; the room tools then make areas. |
| Colour fills | With nothing selected, choose what to colour rooms by in Properties. |
| Schedules | Choose a category under New schedule in the Project Browser, or Edit schedule on an open one. Select a row, then type in its cells. |
| Grids, sections | `GR`, or Section under View, then click two points in a plan. A section looks to the left of the way it is drawn; Space turns it round. |
| Ribbon | The arrow at its right end folds it away; pressing a tab then shows it for one command. In a narrow window, panels fold into single buttons and tabs go under More. Right-click a button to add it to the top bar, or the tabs to choose which to have. These choices are remembered on this computer. |
| Wall corners | Modify > Wall joins, then click a corner. Choose Mitred, Butted, Squared off or Not joined; Previous and Next change which wall it is about. Untick Join ends while drawing walls to keep new ones apart. Where two walls cross, the taller runs through, or else the thicker, or else the older. |
| Sorting the browser | View > Sort browser… filters views, sheets or schedules, puts them in folders by level, type, scale, sheet number and so on, and sorts them. Each way has a name and is saved in the project. Choose As usual to go back. |
| View bar | Under each view: scale (plans), detail level, visual style, and Hide for now. Type `HH` or `HI` to hide or isolate the selection in the view last worked in, `HC` or `IC` for its category, and `HR` to bring it all back. A border shows that something is hidden. Keep it hidden saves it. `WF`, `HL` and `SD` set the style. Realistic shows what things are made of, under a sky. |
| Parts | Select walls, floors, ceilings or roofs and choose Create parts on the Modify tab: each layer becomes a part, with its own material, area and volume to schedule. Select parts to divide them along a line, merge, exclude or restore them. They follow what they are part of. Hide Parts under Visibility to see it whole, or delete a part to undo them all. |
| Reference planes | `RP`, then click two points in a plan. Everything snaps and dimensions to it however far past its ends, and it can be renamed in Properties. It shows in elevations and sections seen end on, and is never printed. |
| Work planes | Under Architecture, Set… chooses what to draw on, or Pick in a view… takes the surface of whatever you click. Show draws it as a grid, and Viewer looks straight at it. `LI` then draws model lines on it, which every view shows and which move with the level, grid or plane they are on. Until you set one, each plan draws on its own level. |
| Object styles | Object styles…, under Manage, sets how the whole project draws each category: the colour, thickness and pattern of its lines, and how thick they are where it is cut through. Search finds a category by name. Views and templates have the last word, under Visibility. Shaded and realistic views keep the colours of materials. All as usual puts everything back. Line styles, in the same dialog, are for model and detail lines: eight come with every project, and New line style adds your own. Choose one in the bar while drawing a line, or in Properties for lines that are there. |
| Line weights and patterns | Both are under Manage. Line weights… sets how thick each of the sixteen pens draws on paper. The building can have thicknesses for each scale, such as finer ones at 1:200: type a scale and choose Add a scale. 3D views have no scale, so theirs are under Perspective. Dimensions, tags and other writing have one set for every scale. Line patterns… lists the five that every project has, which stay as they are, and lets you add your own from dashes, dots and the spaces between them. New starts one, and Duplicate starts from the one shown. Deleting a pattern puts whatever used it back to usual. |
| Linework | Modify > Linework, or `LW`. Choose a Line style in the bar above the views, or Invisible lines, then click an edge on a plan, an elevation, a section or a 3D view. It changes in that view only, and on sheets that show it. Click again for the next edge in the same place. While the tool is on, edges left out of plans, elevations and sections are dashed in blue; choose As usual and click one to bring it back. |
| Edges of regions | Choose a Line style while drawing a hatched region, or in Properties once it is there, for all of its edges. Edit boundary sketches it again, on the plan, elevation or section that it is on: draw a loop inside for a hole, use arcs, or select an edge (Ctrl or Cmd adds more) and choose its own line style, or Invisible lines for none. |
| Detail levels | Plans show more at larger scales: the layers of walls, pipes as wide as they are, and small parts of families. The list in the view bar follows the scale, or sets a level for that view. Under Manage, Detail levels… sets which scales are coarse, medium and fine: `>>` and `<<` move the nearest scale to the next list. Every plan that follows its scale changes to match. |
| Materials | On the Manage tab: what things are made of. Each has a colour and a surface, such as Brickwork or Boards, and shows which types use it. Add the usual ones makes a list to start from. Give one to a layer with Layers… in Properties: the outermost layers are what is seen, outside and in. Shaded views show its colour, and the Realistic style its surface as well. Where cut chooses what plans and sections fill it with, such as Diagonal or Crosshatch, the same size on paper at every scale. |
| Patterns | On the Manage tab, or beside Where cut in Materials: patterns of the project's own to hatch materials with. New makes lines at an angle and a spacing, and a second spacing under Across makes a grid of them. Load a pattern file… reads the PAT files that CAD programs use; if its lines come out too close together, its sizes were in inches, so enlarge it by 25.4. Choose Real things for patterns such as courses of bricks, which are drawn to scale, or Lines on paper for those that look the same at every scale. Deleting a pattern leaves whatever it filled plain. |
| Sun and shadows | Under the 3D view and each floor plan, elevation and section, Shadows turns them on there. On a plan they come from what it shows, as far up as it is cut. Level ground takes them too, unless there is land in the project. Sun settings… takes a date, a time and where the project is, or a fixed direction. Sun path draws where the sun goes that day. |
| Named 3D views | New 3D view, in the Project Browser or under View, keeps another 3D view with a name. Each has its own place to look from, style, shadows and hidden things, and each has a tab of its own. To see two at once, choose Side by side under View, or drag a tab to the edge of a view; this works for plans and sections too. Tile views (`WT`) gives every open view a place of its own, Tab views puts them all together again, and Close hidden views closes those behind others. What you do from the ribbon goes to the one you last worked in, which has a dot on its tab. Save where it looks, in the list under the view, sets where it opens and how it looks on a sheet. Right-click one to copy, rename or delete it. |
| Cameras, walkthroughs | Camera, under View, takes two clicks in a plan: where to stand, then what to look at. Walkthrough takes as many places as you like, and Enter to finish. Both open in 3D at eye height, 1.7 m above the plan's level. Under a walkthrough are buttons to play it and go from one key frame to the next, and a slider. Drag to look round from where you are, and turn the wheel to step forwards or back; then Key frame from here keeps that as part of the way. Frames and frames a second set how long it takes. Open a plan beside it to see the way it goes, and with no tool in hand drag the dots on that to move key frames, click one to go there, drag the dot ahead of the camera to turn it, or double-click the way to add a key frame. Save pictures… puts every frame in a folder as PNG files, for a video editor to join up. Save picture of 3D view…, in the File menu, saves just what any 3D view shows now. |
| Section box | Under the 3D view, Section box cuts it down to a box, with the cut faces filled in. Drag the arrows on its sides to move those, or the round arrow at a corner of its top to turn it, which catches on the directions of the walls. Or type its size, how high its bottom is and how far it is turned in Section box size…, under View or on the right-click menu. `BX` puts it round the selection, and the right-click menu has that and one round everything. Turned off and on again, it is where it was. Each 3D view has its own, on sheets too. |
| Locking the 3D view | Lock as it is, in the list under the 3D view that says Not locked, keeps it looking the way it does: it can still be moved and zoomed, but not turned. Go back and lock returns to how it was last locked, as does opening the project. |
| Levels | `LL`, then click in an elevation or type a height. Drag a level to move it. |
| Dimensions | `DI`, then click parallel walls, openings or grids, and an empty place to put the string. It updates as they move. |
| Tags, text | `TG` tags what you click, Tag all does every door and window, and `TX` writes where you click. Shift and Enter together start a new line, and Enter finishes. Beside it, choose a leader to click what the text is about first, how its lines are lined up, and how wide it can be on paper before it wraps. Select a note and press Edit text… to change it. How tall it is belongs to its type, so duplicate the type in Properties for headings. Find/Replace (`FR`) looks for words in notes: in what was selected, this view or the whole project. Click a result to go to it. Writing is sized by the plan's scale, in Properties. |
| What a plan shows | With nothing selected, Properties has the plan's name, scale, cut height and template. `VG` opens its categories and filters, `EH` hides the selection, `VH` its category, and `RH` reveals what is hidden. |
| Sheets | New sheet in the Project Browser, then place plans, elevations, sections, schedules and an isometric from Properties, and drag them about. Elevations, sections and the isometric look as their views do, with the same style and shadows. PDF and Print are there too. |
| Structure | Under Structure: `BM` beams and `CL` columns, braces, trusses and footings. Beam system fills a bay that has beams or walls all round. Select grid lines for Columns at grids and Beams on grids; select walls, concrete or steel for Wall footings, Rebar and Connections. Sections, bar sizes and plates are types, edited in Properties. |
| Services | Under Systems: `DT` duct, `PI` pipe, `CT` cable tray, `CN` conduit. Click from point to point; type another height on the way to go up or down. Runs join with fittings wherever they meet. Equipment loads air terminals, boilers, sockets, lights and the like from the library. Select a distribution board with devices and press Circuit; its Properties list the loads. |
| Site | Under Massing & Site: Ground draws an outline and Spot height raises or lowers it; or make ground from a survey, a text file with a line of x, y and height in metres for each place. Draw property lines, or type them as lengths and bearings. Select two pieces of ground for cut and fill. Ground is dug out for floors and foundations below it. Draw a mass, select it, and make floors, a roof or walls from it. Trees, parking spaces and benches are in the library. |
| Checks | Under Analyse: Clashes compares two lists of categories, shows each clash and saves a report. Services lists runs that lead nowhere and devices with no circuit. Flow and pressure adds up what terminals take and finds the worst way to the plant, and Panels lists what each board feeds. Heating and cooling estimates what each room needs at its worst. Energy model makes spaces and surfaces from the rooms, estimates a year of heating and cooling month by month, and exports gbXML for analysis programs. Structure puts loads on the beams and columns selected, and works out forces, stresses and sag under each combination, with steel, reinforced concrete and timber checked to Eurocodes 3, 2 and 5, and simple bolted connections too. All of them save reports. Path of travel finds the shortest walk between two clicks. |
| Worksharing | Worksharing, under Collaborate, makes the saved file the central one and starts your own copy beside it. Synchronise sends your changes and brings in everyone else's. Keep a workset to yourself and nobody else can change what is in it, or borrow just the selection until you next synchronise. Close leaves a workset out of view. Backups opens the central file as it was. |
| Arrays and pins | Select, then `AR` for a row or ring of copies, or `RE` to scale by a number. `PN` pins the selection so that it cannot be moved or deleted, and `UP` lets it go. Split takes a gap. |
| Schedule columns | Under Edit schedule, add a calculated field and type a formula such as `Area * 2`, or `{Mark} {Type}` to join text. `!` beside a field picks out cells that pass a test. Export saves the table for a spreadsheet. |
| Detailing | Under Annotate: Angle and Radius measure walls, Spot height reads the floor or the ground, and Detail line and Hatched region draw on one plan only. Measure, Text, Detail line and Hatched region also work on elevations and sections. Enter finishes a line or closes a region. How a region looks belongs to its type: pick one, then Edit type in Properties to give it a Fill Pattern, a Background that takes the colour of a material, or no Outline; Duplicate makes another type. Masking region hides what is under it, as blank paper would. For a Keynote, click what it is about, click where it goes, and type its key; list the keys in a sheet's Properties as `F10 = Facing brick; P20 = Skirting`. Revisions on a sheet are typed the same way. |
| Spiral stairs | With the Stair tool, tick Spiral in Properties. Click the centre, then the foot on the middle of its width. |
| View templates | View templates, under View, keeps ways of showing views by name. A view that follows one takes its style, detail, shadows and what is hidden from it, and its phase filter, and a plan its scale and filters too. Change the template and every view that follows it changes. Untick a setting to leave it to each view. Copy to this view once sets a view up the same without following. |
| What views show | `VG`, or Visibility, sets up the view that you last worked in: what it hides, what it draws in another colour or faded, and filters that do so by rules. Lines… beside each sets how thick its lines are, seen and cut through, and whether they are dashed or dotted. Elevations, sections and 3D views colour lines where they are drawn as lines, and faces where those are coloured. What views show, under View, hides the same categories in several of them. |
| Winders | Tick Winders at turns while drawing a stair, or in its Properties afterwards. Start the next run just round the corner from the last. |
| Extruded roof | Open an elevation or section, then click the underside of the roof from one side to the other and press Enter. Tick Curved to draw arcs, clicking on each curve and then at its end. It starts at the nearest wall behind, or at a reference plane or grid chosen beside Curved. |
| Crops and callouts | With nothing selected, the crop button in the bar under a plan puts a frame round everything, and shows no more than is in it: drag the dots on its edges. The button beside that hides the edges, and the crop button again shows everything, keeping the frame for later. Crop… in Properties draws the frame with two clicks instead. Callout, under View, makes a new plan of part of one at a larger scale, and marks where it is. Click that mark to drag its dots or its outline, press Delete to delete the callout, or double-click it to open its plan; a double click on a section line opens the section. Elevations, sections and 3D views have the same crop buttons. Sheets show no more than is in the frame. |
| Title block | In a sheet's Properties, Title block… uses a DWG or DXF in place of the usual one. Write `{number}`, `{name}`, `{date}`, `{drawn}`, `{checked}`, `{scale}`, `{revision}`, `{reason}`, `{project}`, `{project number}`, `{client}`, `{address}` or `{status}` in it, and each sheet fills them in. |
| Drawing families | In the family editor, draw boxes, cylinders, outlines and strips in the plan under the 3D view, or drag their corners. A corner dropped on a reference plane, or on a line such as `Width/2`, is tied to it. Blends and turned parts are added from the list, and ticking Void cuts a part out of those above it. Shows in picks the views that draw a part: plans (or only those that cut it), elevations of its front and back, and of its sides. 3D shows every part. Shows at sets the detail levels that draw a part, so a plain shape can stand for a detailed one from afar. Detail, beside the drawing tools, previews each level. |
| Details | Under Annotate, Detail item places a brick, timber, bolt or other item, Row of items repeats one between two clicks, and Insulation takes its two ends and then its width. They go on plans, elevations and sections. New ones are made in the family editor, in the category Detail Items. |
| The window | The ribbon has a tab for each kind of work. Selecting something brings up Modify, with the tools for it, and deselecting goes back. Hover over a button for its shortcut. The bar under each view sets its scale, crop and what it shows. The half-moon at the top right changes between light and dark. The arrow under a large button lists its types, to start with one. |
| Help | F1, or ? in a dialog, explains what you are doing: the dialog in front, the tool in use or what is selected. Type in Search help to find anything else. |
| AI assistants | Assistant, under Collaborate, lets an AI assistant see and change the project that is open while you watch. It asks before it saves or exports. The readme says how to connect one. |
| Project Browser | Type in Search to find views, tables, sheets, families and types by name. Right-click one to open, copy, rename or delete it, or to select everything of a type. A view's picture is faint until it is on a sheet. With a sheet open, drag a view on to it. |
| Layers | Select a wall, floor, roof or ceiling, then Edit type and Layers. Each layer has a function, a material and a thickness, and the core boundaries move up and down between them. Plans at 1:50 or larger show the layers of walls. Sections and section boxes show those of everything they cut, in the colours of their materials where the style has colours, unless the view's detail level is coarse. |
| Slanted walls | Select a wall and type its Slant in Properties, in degrees towards its exterior. A mass has a Size at Top, for a building that tapers. |
| Links | Links, under Insert, shows other projects, or IFC models, in this one. Copy levels and grids keeps copies of theirs, and Links lists any that have changed there since, to accept or stop watching. Clashes can compare against linked projects. |
| Linked drawings | Under Insert, Links…, choose Link a file and pick a DWG or DXF. It goes on the plan in front, and is read again when the project opens or on Reload. Layers… chooses which of its layers show, and works for imported drawings too. Scans (E57, LAS, LAZ, PLY or lists of points) link the same way, show in 3D and where a plan is cut, and can be snapped to: PC picks a scanned point. |
| Phases | Phases, under Manage, lists the stages of the work. The phase and phase filter of a plan, elevation, section or 3D view are in Properties while nothing is selected, and what is drawn in a plan is built in its phase. Demolish takes down the selection: red in the plan, and gone from other views until their filter is Show All. |
| Design options | Click Main Model in the status bar. While an option is being edited, new elements go in it and views show it instead of the primary one. |
| Groups, assemblies | `GP` groups the selection, and Place group, under Manage, puts down more. Edit group, then Finish group, changes every copy. Assembly gives the selection a plan and a sheet of its own. |
| IFC | Open takes `.ifc` files (2x3 and 4) and makes a new project of them. Export IFC, under Insert or File, writes the whole model. |
| DWG and DXF | Import CAD, under Insert, puts a drawing on the level of the plan in front, to snap to and draw over. Plan to DWG or DXF writes that plan at its real size, and sheets have the same in Properties. |
| Stairs, ramps | Click the foot and the top of each run. A landing joins one run to the next, and it finishes by itself at the top, or when you press Enter. |
| Railings | Click each corner, then press Enter. |
| Curtain walls | Draw a wall of the type Curtain Wall. Edit type has the panel and mullion sizes. |
| Furniture, columns, fittings | `CM`, then click to place; Space turns it. Properties loads more from the library or a file. |
| Model text | Solid lettering. Model text, on the Architecture tab, asks what it says, how deep it is and what it is made of, and then where it goes. In a plan it lies on the level; Space turns it. For a sign on a wall, set the wall as the work plane and click in an elevation or the viewer. Edit text… changes it later. Height, Bold and Italic belong to its type, so duplicate the type in Properties for another size. |
| Reference planes in a family | Plane, in the family editor, draws one with two clicks; level ones are added from the list beside it. Use a plane's name in a part's sizes, such as `Left` or `Top - 30`, or drop a corner on it, and the part follows. Drag a plane to move it: one at `Width/2` changes the width of that type. `(Left + Right)/2` keeps one midway between two others. |
| Families | Edit family in Properties, or click one in the Project Browser. Parts are boxes, cylinders and extrusions, sized by numbers or formulas such as `Width/2 - 50`. Changes reach everything placed from it. |
| While drawing | A dashed line shows when the pointer is in line with the end or face of another wall, and the point moves on to it. Space flips the wall, Shift keeps it straight, Esc ends the chain, Esc again exits. |
| Snap once to | `SE` endpoint, `SM` midpoint, `SI` intersection, `SP` perpendicular, `SC` centre, `SN` nearest, `SO` nothing |
| Select | Click, or drag a box: rightwards takes what is inside, leftwards what it touches. Ctrl or Cmd adds, Shift removes. Tab goes to the next thing under the pointer. Modify, at the left end of the ribbon on every tab, or `MD`, puts down any tool and returns to selecting. In a sketch, it returns to selecting the sketch's lines. Its ▾, and the small buttons at the bottom of the window, say whether clicks select links and pinned elements, and whether anywhere in a floor selects it or only its edge. On a plan, drag what is selected to move it, and Esc gives that up; Drag elements on selection moves what was not selected too. |
| Right-click | Opens a menu for what was clicked. `CS` draws more like the selection, `SA` selects everything of its type, and `RC` or Enter repeats the last tool. Click the count in the status bar to narrow a selection by category. |
| Change walls | `MV` move, `CO` copy, `RO` rotate, `MM` and `DM` mirror, `OF` offset, `AL` align, `TR` trim to corner, `SL` split, Delete or `DE`. Space flips what is selected. |
| Undo, redo | Cmd+Z, Cmd+Shift+Z (Ctrl on Windows and Linux) |
| Move around | Scroll to zoom, drag the middle or right button to pan a plan. In 3D, drag the right button to orbit and the middle button to pan. `ZF` fits everything, `ZR` zooms to a box that you draw, `ZO` zooms out, and `ZP` goes back to how the view was before. They are in the right-click menu too, with Next zoom to go on again. |
| Find what is where | Right-click something and choose Find referring views… for a list of every plan, elevation, section, 3D view and schedule it is in, open or not, and the sheets those are on. Click one to go there. Open sheet, in the same menu, goes to the sheet that the view is on. `FF` finds its type in the Project Browser. |

## AI assistants

An assistant that speaks [MCP](https://modelcontextprotocol.io) can work on the project that
is open in the app, while you watch:

1. In the app, choose Assistant under Collaborate, or start it with `--assistant`.
2. Give the assistant the command `paramaxis-cli mcp`. For Claude Code:

       cargo build --release
       claude mcp add paramaxis -- "$PWD/target/release/paramaxis-cli" mcp

What it changes shows at once and can be undone like your own work. It can see and set what is
selected, but cannot open another project, and has to ask you, in the app, before it saves or
exports. It cannot change anything while you are in the middle of a sketch. The app listens on
this computer only, and each side has to prove that it has a key that only you can read.

With no app open to assistants, or with `--alone` or a file name, `paramaxis-cli mcp` works on
project files by itself. It then saves only when told to, and never over a file that something
else has changed.

## On the command line

    paramaxis-cli info House.paramaxis
    paramaxis-cli check House.paramaxis                 # fails if there is anything to look at
    paramaxis-cli export House.paramaxis House.ifc
    paramaxis-cli convert House.ifc House.paramaxis
    paramaxis-cli edit House.paramaxis changes.json     # all of the changes, or none
    paramaxis-cli call list_elements '{"category": "Walls"}' --file House.paramaxis
    paramaxis-cli tools edit                            # what there is to do, and how

Answers are JSON. Without `--file`, `call` works on the project that is open in the app.

The choice of UI toolkit is explained in `docs/iced-trial.md`.

## Licence

Not yet decided.

Solid text uses Fira Sans, which is under the SIL Open Font License. Its terms are in
`crates/paramaxis-core/fonts/OFL.txt`, and go with any copy of the program.
