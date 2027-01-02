# Progress in detail

What each feature is, and how far it is: [ROADMAP.md](ROADMAP.md).

The target is the behaviour in the clean-room `SPEC.md`. Each slice is usable,
tested and committed before the next begins. Section numbers refer to the spec.

## Parity

How much of the spec's command inventory (Appendix A: 1,851 commands, 2,178 listings once each
place a command appears is counted) Paramaxis does. Each listing is Built, Partial (there, but
clearly less), Missing, or N/A (needs the reference vendor's own services: its cloud, add-in
store, visual programming, rendering products, or a 3D mouse). Parity is
(Built + ½ Partial) / (listings − N/A). Count again at each release and add a column.

| Area | Listings | 0.1.2 |
|---|---|---|
| Architecture | 63 | 93% |
| Structure | 43 | 91% |
| Quick Access Toolbar | 21 | 86% |
| Text editor | 23 | 87% |
| Annotate | 68 | 77% |
| View control bar | 33 | 77% |
| Modify | 87 | 75% |
| View | 81 | 74% |
| Navigation bar | 13 | 72% |
| Application menu | 49 | 64% |
| Massing & Site | 29 | 62% |
| Insert | 33 | 60% |
| Collaborate | 34 | 57% |
| Snaps | 17 | 56% |
| Systems | 53 | 51% |
| Analyze | 66 | 51% |
| Manage | 81 | 47% |
| Context menu | 33 | 44% |
| Concrete | 30 | 43% |
| Steel | 30 | 38% |
| Family editor, in-place and zones | 12 | 38% |
| Contextual tabs | 1,072 | 35% |
| Create (family editor) | 66 | 26% |
| Steering wheel | 20 | 12% |
| Drawing area, Properties panel, status bar | 7 | 7% |
| Shortcut only | 62 | 7% |
| View cube | 28 | 5% |
| Home, Add-ins, Help | 24 | 100% |
| **All** | **2,178** | **46%** (about 43% with each command once) |

Counted on 27 December 2026 for 0.1.2: 905 Built, 138 Partial, 1,071 Missing, 64 N/A. The
contextual tabs were judged panel by panel and are the least certain. A command that is there
can still be shallower than the reference: see Known gaps below.

The largest missing groups: reinforcement detailing and precast; steel fabrication (plates,
bolts, welds, cuts); building services in depth (fittings as elements, insulation, sizing,
routing, fabrication parts); spaces and zones; the analytical model and loads; the family
editor's forms (sweeps, blends, revolves, adaptive and nested families); the view cube and
steering wheel; join, cut, paint and split face; FBX, OBJ, STL, STEP, DGN and DWF; and selection
sets, select by ID, review warnings and view range.

## Beyond the parity count

Found by comparing with [BIMCraft](https://github.com/IPedrax/BIMCraft), another open BIM program in
Rust, on 27 December 2026, from its documents and source at commit `5c49f45` and not by running it.
Paramaxis lacks each of these as described. They are not scheduled, and whether any is also counted as
Missing in the table above was not checked.

- **Exchange.** BCF issues; glTF, SVG and XLSX files; LandXML ground; IFC written as 2x3 or 4.3, not
  only 4. BIMCraft also reads `.rvt` files. That format has no public specification, and BIMCraft's own
  record says that neither the origin of its reader nor Autodesk's terms were checked, so leave it
  until someone has decided on the legal side.
- **Data.** Classification by Uniclass, OmniClass and the like, from tables that the user loads, and
  written to IFC; COBie fields; building codes as sets of rules that can be edited, each with its source.
- **Automation.** Scripts in Python, plugins, and a chat with an assistant inside the app, where now an
  assistant is another program that connects over MCP.
- **App.** Recent files, a search that runs any command, other languages, and a notice in the app
  that a newer version can be downloaded, where now there is one only when a new version first runs.
- **Modelling.** Timber framing of walls, floors and roofs with cutting lists, arrays along a path,
  floors and roofs shaped by points and split lines, and parts of families made by code.
- **Site.** Where rain drains to, planting with a library of plants, buildings from OpenStreetMap, and
  a search for the survey's grid by place.

## Done

1. Core model: families, types, parameters, levels, straight walls, undo (2.1–2.3, 2.12)
2. UI foundation: 3D view, dockable palettes, properties, schedule (3, 11, 13)
3. Floor plans and the wall tool, with snapping (4.4, 4.5, 9.1, 10.1, 17.1)
4. Saving and opening, and the unsaved-changes prompt (6, M16)
5. Wall joins, in plan, 3D and quantities (9.14)
6. Multiple selection, and Modify tools: move, copy, rotate, mirror, offset, trim,
   split and align (4.2, 10.6)
7. Doors and windows, and editing types (9.1, 15.2)
8. Updating only what an edit changes, so large models stay quick
9. Sketch mode, floors, ceilings and flat roofs; Tab to reach what overlaps (4.2, 10.3, 9.1)
10. Elevations and sections; drawing grids and levels (9.1 Datum, 9.11)
11. Sloping roofs with hips, valleys and gables; walls attached to them (9.1)
12. Rooms and room separators (9.1)
13. Schedules with chosen fields, filters, sorting, grouping and totals, and editable cells (15.5, 17.4)
14. Right-click menu, repeat, create similar and the category filter (4.7, 4.9, 14)
15. Plain wall openings, and more door and window families (9.1)
16. Shafts and ceiling plans (9.1)
17. Circles, arcs, polygons and fillets; curved walls and edges (10.5)
18. Area plans and colour fills; toolbar tabs (9.1, 15.40, 15.41)
19. Dimensions, tags and text; plan scales (9.7)
20. View properties, visibility, filters and templates (2.5, 15.3, 15.11–15.13)
21. Sheets, title blocks, printing and PDF (9.11, 15.9, 15.28)
22. Family editor, component placement and a small library (9.1, 16)
23. Stairs, ramps, railings and curtain walls (9.1)
24. IFC open and export, and DWG and DXF import and export
25. MCP server over the transaction layer
26. Phases, design options, groups and assemblies (2.6, 2.7, 2.10)
27. Structure, concrete and steel (9.2–9.4)
28. Building services (9.5)
29. Ground, property lines and site components; clash and services checks, and paths
    of travel; worksharing through a central file (9.8–9.10)
30. Services calculations: flow added up along systems, pressure lost, panel schedules
    (9.5, 9.8)
31. Ground dug out for floors and foundations; masses, and floors, roofs and walls made
    from them (9.9)
32. Heating and cooling loads for rooms (9.8)
33. Loads, load cases and combinations, and elastic analysis of the frame (9.8)
34. Linked projects, and levels and grids copied from them and watched (9.10)
35. Array, scale, pin and split with a gap (10.6)
36. Schedules: calculated and combined columns, highlighting and export
37. Annotation: angles, radii, spot heights, detail lines and hatched regions
38. Worksharing: closing worksets, borrowing elements and backups (9.10)
39. Links to IFC files, and spiral stairs (9.1, 9.8)
40. Measuring, text, lines and hatching on elevations and sections (9.7)
41. Slanted walls, and tapering masses (9.1, 9.9)
42. Steel member checks to EN 1993-1-1 with the UK annex (9.8)
43. Keynotes, revision clouds and tables, and north arrows (9.7)
44. Categories hidden in elevations, sections and 3D (9.11)
45. Highlights, keynote lists and load cases where they belong
46. Concrete and timber member checks to EN 1992-1-1 and EN 1995-1-1 (9.8)
47. Layers of walls, floors, roofs and ceilings, edited and shown in plans (9.1)
48. Winders on stairs (9.1)
49. Extruded roofs, straight and curved (9.1)
50. Links to DWG and DXF drawings, and their layers (9.10)
51. Simple steel connection checks to EN 1993-1-8 (9.8)
52. Cropped plans, and callouts (9.7, 9.11)
53. Title blocks from CAD files (9.7)
54. Families drawn with the mouse, with blends, turned parts, strips and voids (16.5)
55. Detail items, rows of them, and insulation (9.7)
56. Lines to what a wall is in line with while drawing (10.3)
57. Assistants working on the open project, over MCP
58. A command line
59. The window laid out as the spec describes, with our own icons, and a dark theme (3, 7, 8, 13, 14)
60. Project Browser with search, pictures and menus; Properties that fold and narrow (11, 12)
61. A dark canvas, types under buttons, and views dragged on to sheets (3.3, 8, 12)
62. An energy model, what it needs in a year, and gbXML (9.8)
63. Scans linked from E57, LAS, LAZ, PLY and text files (2.9, 4.5)
64. Reference planes to draw, snap, measure and start roofs from (9.1)
65. Parts: layered elements taken apart, divided, merged and left out (9.14)
66. View bars: detail level, visual styles, and hiding or isolating for a while in any view (13.1)
67. A ribbon that folds away, fits narrow windows and can be customised (5, 8)
68. The Project Browser filtered, grouped and sorted in named ways (12, 15.17)
69. One layout for every dialog, sized to fit its contents and the window (15)
70. Wall corners mitred, butted, squared off or left unjoined (9.14)
71. Work planes to set, show and look straight at, and model lines drawn on them (9.1)
72. Help about what is being done, by F1 or from any dialog, and sheets in the dark theme (3, 8)
73. Walls that cross: one runs through and the other stops on either side of it (9.14)
74. Shadows by date, time and place, the sun's path, and locking the 3D view (13.1, 15.44)
75. Families tied to reference planes, which resize them when dragged (16.2, 16.8)
76. Solid text on levels, walls and work planes (9.1)
77. A realistic style, and how materials look (13.1, 15.8)
78. Parts of families for some detail levels, and detail levels in 3D, elevations and sections (13.1, 16.5)
79. The detail level that suits each scale (15.45)
80. Parts of families for some sides, or for plans that cut them (16.5)
81. Shading, shadows and materials on sheets and in PDFs (9.11, 13.1, 15.28)
82. 3D views with names, each on a sheet from where it was saved (9.11, 15.44)
83. Section boxes (9.14, 13.1)
84. Shadows on floor plans, in the window, on sheets and in PDFs (9.11, 13.1)
85. Typed sizes and turning for section boxes (9.14)
86. Layers of walls, floors, ceilings and roofs where sections and section boxes cut them (9.14, 13.1)
87. Hatching for materials that plans and sections cut (13.1, 15.39)
88. Patterns of a project's own, made by angle and spacing or loaded from PAT files, on paper or of real things (15.39)
89. Types of hatched region with a pattern, a background and an outline, masking regions, and cut ground drawn as earth (9.7, 15.39)
90. Layers of walls that lean, in plans, sections and section boxes (13.1)
91. Cameras, and walkthroughs that play, take key frames and are saved as pictures (9.11, 10.4)
92. Several 3D views open at once, and tiling, tabbing and closing views (9.11)
93. Section boxes turned by dragging, and a mark on the view being worked in (4.5, 9.14)
94. View templates for elevations, sections and 3D views, and a place to look after them all (2.5, 15.12)
95. Settings that a view template leaves to each view (15.12)
96. Colours, fading and filters in elevations, sections and 3D views (2.5, 15.3)
97. Thickness and pattern of lines, for categories and filters in every view (15.3)
98. Object styles: how the whole project draws each category (15.18)
99. Line styles for model and detail lines (15.35)
100. Thicknesses of pens by scale, and line patterns of a project's own (15.36, 15.37)
101. Thickness and pattern of every line in elevations, sections and 3D views on screen (15.3)
102. Regions with holes, curves and a line style for each edge, and pens for 3D views (9.7, 15.36)
103. Linework: edges of the building drawn in a line style, or left out, in one view (9.14)
104. Regions on elevations and sections sketched again, and several lines of a sketch selected at once (9.7, 10)
105. Modify button at the left end of every ribbon tab (8)
106. Phases and phase filters of elevations, sections and 3D views (2.6, 15.48)
107. Switches for what clicks select, and things dragged on plans (4.2, 8)
108. Zooming to a box, going back to earlier zooms, and finding views and types in the browser (4, 13.2)
109. Arcs, circles, polygons, offsets and typed lengths in detail and model lines (9.1, 9.7, 10.5)
110. Detail and model lines sketched again, and snapped to (9.1, 9.7, 10)
111. Ellipses, half ellipses and splines (10.5)
112. Pick Lines, and rounded corners in sketches (10.5)
113. Text notes of several lines, with leaders, sizes and wrapping (9.7)
114. Find and replace in text notes (9.7, 15.31)
115. Every view that something is in, and the sheets those are on (4)
116. Corners rounded by a set radius while drawing (10.5)
117. Pick Lines along every line that follows on (10.5)
118. Crops of 3D views (4, 9.7)
119. Crops of plans that are dragged, switched off and have their edges hidden (9.7)
120. Crops of elevations and sections (4, 9.7)
121. Callouts dragged, opened and deleted from their parent plan, and sections opened by a double click (9.11)
122. Walkthroughs changed by dragging in plans (9.11)
123. Underlays, and how light faded things are (15.43)
124. Sun studies, and saved settings of the sun (15.44)
125. Phases of schedules and IFC files (2.6)
126. Fascias, gutters and slab edges (9.1)
127. Wall sweeps and reveals (9.1)
128. Soffits and slope arrows (9.1)
129. Room areas and volumes, and area schemes (15.41)
130. Things dragged across and up in elevations and sections (4.2)
131. Floors, ceilings and roofs that follow picked walls, and walls that slide along themselves (9.1, 10)
132. Patterns on the faces of floors and ceilings, and ceilings of tiles in a grid (9.1, 15.8, 15.39)
133. Openings through one floor, ceiling, roof or soffit, straight down or square to its slope (9.1)
134. Walls that stand on a floor, ceiling or roof, with a foot that follows its top (9.1)
135. Roofs that stop where they go into another, and dormers (9.1)
136. Distances from what is selected to what is beside it, typed to move it or kept as dimensions (4.3, 10.1)
137. Dimensions that are locked or equally spaced, and move what they measure to stay so (10.1, 16.8)
138. Box selection, typed distances and picking grids in elevations and sections (4.2)
139. Ends of grids dragged together, with their names at either end (2.3)
140. Sections that jog, cutting each part of their line in a different place (15.3)
141. Dimensions and tags on elevations and sections that follow the model (9.1, 9.7)
142. Ends of sections, and how far they see, dragged in plan (15.3)
143. Distances to wall centrelines and the middles of openings, and equal dimensions that say EQ (2.3, 15.42)
144. Choosing which of two crossing walls runs through (9.14)
145. Patterns saved to PAT files, one or all of them (15.39)
146. Names of grids dragged to the side, with an elbow (2.3)
147. No faint lines in PDFs where the fills of walls meet
148. Grids, reference planes and room lines drawn along lines that are there, or to the side of them (2.3)
149. Curved grids, drawn as arcs or picked (2.3)
150. Openings of dormers that follow their walls and roofs (9.1)
151. Names of levels at either side, and dragged up or down with an elbow (2.2)
152. Grids of several lines and arcs (2.3)
153. Several title blocks in a project, chosen for each sheet, with earlier revisions (9.7)
154. Filled shapes, hatches and line widths of DWG and DXF files (9.7)
155. A project's revisions, for clouds and sheets (15.24)
156. Guide grids for lining views up on sheets (9.11)
157. Parts of a plan that share its writing, for large buildings (9.11, 11)
158. Matchlines, and references to the sheets of other views (8.6, 9.11)
159. Numbers of the views on a sheet, quoted by sections, callouts and references (8.6, 9.11)
160. Bold, italic and underlined words and lists in text notes (9.7)
161. Assistants making views, notes, tags, dimensions, schedules, revisions and sheets, and PDFs of them
162. Notes, lines, regions and revision clouds drawn on sheets themselves
163. Pictures in title blocks from CAD files, and long names in them made to fit
164. Checking the spelling of notes, in British or American English
165. Several leaders on a note, curved ones, and dragging them
166. Notes moved without what they point to, and corners of grids dragged
167. Cut, copy and paste, in place and on other levels
168. Moving, copying, turning, mirroring, repeating and scaling on sheets, elevations and sections, and boxes on sheets
169. Regions, clouds and lines on sheets reshaped, and matchlines and clouds on plans
170. Match Type: one thing is clicked, then others to be like it (9.14)
171. Raised and lowered letters, capitals, and lists that start from any number (9.7)
172. Bold and italic words kept in DWG and DXF files
173. Keynotes chosen from a file, with headings, and numbers on sheets in place of keys (9.7)
174. Keynotes that take their key from a type or a material (9.7)
175. A print window: printers or PDFs, what to print, the paper, and sets and setups that are kept (15.9, 15.10)
176. Numbers of revisions dragged to anywhere round their clouds, with a line to them (9.7)
177. Title blocks with parts of pictures, and those pasted into a drawing
178. Mirroring about any straight line: grids, reference planes, drawn lines and edges, on sheets, elevations and sections too
179. PDFs with letters of any alphabet that the computer has a font for
180. Heights on elevations and sections that follow what they are about (9.3)
181. Courses of bricks and blocks, roof tiles and boards on the faces of walls and roofs, in elevations, sections, 3D views, sheets, PDFs and CAD files (15.8, 15.39)
182. Widths, sides and hiding of columns in schedules, blank lines between groups, and titles, headings and stripes on sheets (15.5, 17.4)
183. Names, numbers and areas of rooms on the sections that go through them (9.1, 15.30)
184. Long schedules in up to twelve parts, beside each other on a sheet or over several (10.2)
185. Types, levels, choices, yes or no, and what belongs to types, changed in the cells of schedules (10.2)
186. Railings that go up and down with a stair, a ramp, a floor, a roof or the ground (9.1)
187. Grid lines, mullions and panels of curtain walls changed by hand (9.1)
188. Stairs and ramps that go on up several storeys, drawn again, and flipped (9.1, 17.7)
189. Arrays that stay linked, with a number that can be changed (11)
190. Copying in one project and pasting into another (9.2)
191. Offset and Scale by clicks, pins that show, and the number of an array on the plan (11)
192. Rails that go on over landings and round corners (9.1)
193. Callouts of elevations and sections (9.7)
194. Elevations from a mark in a plan, for the walls of rooms, up to four from each (9.7)
195. Scales of elevations and sections, which their writing and lines go by on screen too (9.7)
196. Drafting views, to draw details on that are not built (9.11)
197. Legends, which can be on several sheets and show types that are not built (9.6, 9.11)
198. Copying drafting views, legends and schedules whole, and from other projects (9.1)
199. Scales of elevations and sections from view templates (15.12)
200. Stairs of treads on strings or beams, with materials (9.1)
201. Landings of stairs and ramps sketched to any outline (9.1)
202. Runs of stairs and ramps sketched with sides of any shape (9.1)
203. Elevations, sections and their callouts duplicated (9.6)
204. Sheets duplicated, with or without their views (9.6)
205. Schedules that list only what the views on their sheet show, and keynotes only from inside crops (15.5)
206. Callouts, sections and elevations that refer to a view there is already (10.2)
207. Marks for other views dragged by their ends and corners, and sections of them turned round (10.2)
208. Pick Lines on elevations, sections and sheets, for detail lines, model lines and what is sketched there, such as filled regions (10.5)
209. Winders where a stair turns right back (9.1)
210. Profiles of walls: gables, steps, notches and arches, drawn on an elevation or a section (10.2)
211. Pasting into another window of Paramaxis, whatever project it has open (10.2)
212. Things dragged in the 3D view, along the level or up and down (4.2)
213. What is pasted turned on the way, and held by its corners (10.2)
214. Project parameters, added to categories and changed later, with schedule formulas following new names (15.21)
215. Calculated schedule columns that use each other, and percentages of the total or of each group (15.5)
216. Global parameters that drive dimensions, and areas and volumes in formulas (15.22)
217. Copying types, styles and settings from another project (15.23)
218. Reference planes that are level or slope, drawn in elevations and sections (9.1)
219. Curtain wall panels that are like any wall type (9.1)
220. Licences and notices of everything the app is built with, in the app and on the command line
221. Unsaved work kept in case of a crash, and offered at the next start
222. Large projects open and change several times faster
223. Rooms that go up to another level, and follow it (9.1)
224. Rooms that go through the gaps that a wall's own profile leaves (9.1, 10.2)
225. Types of tag that say whatever is asked for, project parameters too (9.7)
226. Shared parameters, from a file that many projects use (15.6, 15.21)
227. Rooms that go up past a floor, on the plans above as well (9.1)
228. Headings of a shared parameters file, and taking definitions out of it (15.6)
229. Headings that go across several columns of a schedule (17.4)
230. How high rows of schedules are, their lettering, lines and stripes (15.5)
231. What parameters of your own are for, beside them in Properties (15.21)
232. Global parameters under headings, in an order, and some that say how long a dimension is (15.22)
233. Diameters, lengths of arcs, spot coordinates and spot slopes (9.7)
234. Numbers on the treads or risers of stairs (9.7)
235. Tags that say what things are made of (9.7)
236. Types of dimension, with their own marks, sizes, units and second units (9.7)
237. Tags for beams, columns, furniture, services and the rest, and a choice of what Tag all does (9.7, 15.30)
238. Tags that are upright, run along what they are about, or are at an angle (9.7)
239. Which way floors span, and symbols for that, for beam systems and for the way up stairs (9.7)
240. Lines of tags that bend, and end anywhere (9.7)
241. Tags about several things, whose lines can be merged (9.7)
242. A Mac app with an icon, in a disk image, and a plan to the first release
243. Layers that join where one wall ends on another (2.4)
244. Finishes that turn the corner at openings and the ends of walls (2.4, 15.2)
245. Corners of walls of different heights chosen, and walls that keep hold of each other as they slide (9.14, 10.2)
246. Room lines and area boundaries that follow walls (9.1)
247. Materials of doors, windows, structure and the parts of families (9.8, 13.1)
248. Fifteen designs of door and window, with sizes for their frames and panes (9.8)
249. Lines and arcs for plans in families, and what doors and windows look like there (16.8)
250. Eaves cut square to the slope, and fascias and gutters that return round corners (9.1)
251. Beams and beam systems cut back where they meet columns and beams, with the gap to leave (9.2)
252. Groups with what is written about them, saved to files and put down from any project (9.1)
253. Angles, radii, spot coordinates and slopes on elevations and sections, and heights part of the way along a slope (9.7)
254. Tags that keep off each other and off other writing, by themselves or when asked (15.30)
255. Symbols of one's own for drawings, as large on paper at any scale, with writing that each has of its own, and bars that show the scale of a view (9.7)
256. Parameters of one's own for views, sheets and schedules, in Properties and title blocks, and browsers sorted by them (15.17, 15.21)
257. Sheets as large as their title block, and upright ones (9.7, 9.11)
258. True north, survey points, coordinates from them, plans turned to true north on sheets, and links and IFC files that share them (2.13, 15.47)
259. Plans, elevations, sections and callouts cropped to any outline of straight sides (4, 9.11)
260. Colour schemes: chosen colours and patterns for each value or for ranges, for rooms and areas (15.40)
261. Object styles for subcategories, such as the frames and glass of windows and parts of families, with materials by category and subcategory (15.18, 15.3)
262. Views and templates set to a design option, phase filters of one's own, and how phases are drawn (2.6, 2.7, 15.3, 15.48)
263. Dimensions kept whole, layers and colours by named setups, and elevations and sections in DWG and DXF files (15.29)
264. Areas of ground in materials of their own, and lines that label contours with their heights (9.9)
265. Rows of headings with a height of their own, and bold, italic or underlined lettering for the title, headings and rows of schedules (15.5)
266. Structural, heating and cooling, and energy results marked as indicative in their windows, reports and MCP answers
267. Projects opened by double-clicking them in the Finder, whether Paramaxis is open or not, with IFC files under Open With
268. Version and change notes: About Paramaxis in Help, a notice when a new version first runs, and --version for the app and the command line
269. A starter house to look round and change, and a guide to the first hour in Help and docs/first-hour.md
270. Pictures in Help of the starter house, for the first hour, walls, doors and windows, rooms, site, schedules, elevations and sheets, which the app makes of itself
271. Windows and Linux: printers found and printed to on Windows, an installer for it with the file type, a package for Linux with its menu entry and file type, and a build of all three on GitHub
272. Signing and notarising: the Mac disk image signed, notarised and stapled when there is a Developer ID, Windows signed when there is a certificate, and docs/releasing.md for each version
273. A long run on four projects of different sizes, from the starter house to a 20-floor tower of 10,240 walls: every question an assistant can ask, IFC out and in again, and hundreds of random changes, undone, saved and opened again. It found the energy model taking 12 s on the tower, now 0.5 s with the same answers, and room loads 1 s, now 0.2 s
274. Assistants see what they have made: a picture of the 3D view, from the person's camera and in their style, up to 1920 pixels wide, given to them as a PNG
275. A table of a property line's sides: distances, bearings from north or south toward east or west in degrees, minutes and seconds, and arcs with their radius and way of turning; a side added to close it, rows inserted, deleted and moved, whether it closes, and the same table for one already there
276. Elements drawn otherwise in one view: a colour, faded, thicknesses seen and cut through, and a line pattern for what is selected, from the right-click menu, in plans, elevations, sections and 3D views, over its category and filters
277. Assistants draw elements otherwise in one view too: a colour, faded, pens and a line pattern, in a plan, an elevation, a section or 3D, and read back where each element is drawn otherwise
278. Purge unused: families, types, materials, fill and line patterns, view templates, filters, phase filters, colour schemes and group types that nothing uses, listed by kind and checked to take out, with what that frees found again
279. Keyboard shortcuts: commands searched and filtered, with their keys and where they are on the ribbon; keys assigned, moved from another command, refused where they would be confused, removed, put back as usual, written to and read from XML, and kept in settings
280. Sheet List and View List schedules: sheets and views listed with their own fields, sorted, filtered and grouped, renumbered and renamed in the list, and kept as file format 179
281. Scope boxes: named rectangles drawn on plans that the plans using them are cropped to, followed when moved or turned, kept as file format 180
282. Note Block: a schedule of the symbols placed in views, with the view each is in
283. Grids drawn only within a scope box, and 3D views cut to one, kept as file format 181
284. Panel schedules: a schedule of the circuits of a selected panel, with load, current and rating, that goes on sheets, kept as file format 182
285. Graphical column schedule: columns drawn against the levels under their grid crossings
286. Model lines drawn in the 3D view, where each click meets the work plane
287. The model line being drawn in 3D follows the pointer
288. The work plane shown as a grid in the 3D view
289. Single panels of the ribbon put away and brought back
290. Lists of types beside small buttons that place things, and under Footing
291. Tabs of a pane that do not fit are listed under ▾ instead of cut off
292. Detail levels by scale are for new views; views there already keep theirs
293. A cut height typed in a template for plans
294. Edges of floors and roofs follow both parts of a wall that is split
295. Shafts shown in 3D and elevations, as lines round them
296. Where the parts of a section that jogs meet is marked in its view
297. Lists of types for braces and beam systems, which start the right tool
298. Summer time for the sun, between two dates, so studies over the change keep to the clock
299. Railing types: post spacing, post width and rails under the handrail, chosen in the options bar
300. Shafts picked from walls follow them when they move
301. Edges of shafts follow both parts of a split wall
302. 29 February is a date the sun can be set to
303. Field of view of a 3D view, in its Properties
304. Buttons on the top bar moved left and right from their menu
305. Views stay on a sheet that gets smaller
306. Model lines have phases
307. Model text made of one of the project's materials
308. Railing types made of one of the project's materials
309. Frames of curtain walls made of one of the project's materials
310. Tooltips of buttons say what they do
311. Detail level of one category in a plan, in Visibility
312. Field of view of a 3D view typed in degrees
313. Energy models and loads count only the glass of curtain walls
314. Walkthroughs cropped, and saved pictures cut to the crop
315. Rails of stairs and ramps of a railing type
316. Tread numbers skip landings
317. Floors and shafts left behind by their walls are named in the status bar
318. The sun is where it looks, through the air
319. Spot slopes read ramps
320. Project parameters that hold materials
321. Area schemes say what they are for
322. Notes and tags that start inside a crop are whole on screen too
323. Rows of detail items spaced as typed in Properties
324. Spot slopes read stairs
325. Balusters on railings, spaced by their type
326. The key to a plan's colours goes in any corner
327. Stairs that cut the floors they go up through
328. A year for the sun: its own leap day, and summer time on its last Sundays
329. Walls that stand on the ground
330. Plans that show where walls meet
331. Arrowheads on the lines of tags
332. Leaders kept whole in print where a note or tag starts inside a crop
333. A sentence on every button, and arrowheads in the tag preview
334. Deleted global parameters free their dimensions, and stripes keep their colour on screen
335. Second units under the line of dimensions
336. Second units under lengths between two places
337. Pins in elevations and sections
338. Curtain walls with bare edges
339. Doors and windows in walls shown as parts
340. Openings in walls shown as parts
341. Railings with panes of glass
342. Assistants change how rooms are measured
343. Assistants copy project standards
344. Assistants draw revision clouds and matchlines
345. Assistants make guide grids and put them on sheets
346. The survey point marked on plans
347. Assistants make floors and shafts that follow walls
348. Assistants see plans, elevations, sections and sheets
349. Assistants tag and measure on elevations and sections
350. Sweeps of any profile along a path, and revolves that are hollow or go part way round (16.5)
351. IFC files open even if some of what is in them cannot be built here, with notes of what became only a shape and why
352. Exported IFC checked by IfcOpenShell on every change: the schema, its rules and every shape, for walls, openings, slabs, roofs, structure with reinforcement, services, stairs, ramps, railings and site
353. What is opened from an IFC file keeps its identifiers, types, properties, quantities, classifications and place in the world, shown in Properties and written back
354. Whatever comes from an IFC file and cannot be edited here keeps its exact shape, its kind and its materials, reinforcing bars and other curved things among them, and goes back as it was described; what is lost is listed on opening, before exporting and for each link

Cloud features are excluded, as in the spec (21).

## To the first release

What an everyday project needs, in about this order. Each is a slice, though some
may turn out to be two. Anything below that is not here ships as a known limit.

Drawing and editing:

1. Layers that join and wrap (done, in plans)
2. A say in how walls meet: which runs through, whatever its height, or that they do not join (done)
3. Area boundaries and room lines that follow walls that move (done)
4. Curved neighbours, and walls that end on the side of one that moves, follow it (done)
5. Real materials for doors, windows, families, structure and stairs, not fixed looks (done)
6. More designs of door and window, and frames with sizes (done)
7. Symbols in plans for doors and windows with parts of their own (done)
8. Eaves cut square or upright, and returns on fascias and gutters (done)
9. Beams cut back where they meet columns and each other (done)
10. Groups with their writing, saved to files (done)

Views, sheets and documents:

11. Angles, radii, spot coordinates and slopes on elevations and sections (done)
12. Tags that keep off each other (done)
13. Symbols of one's own for drawings, and a scale bar (done)
14. Parameters of one's own for views and sheets, and browsers sorted by them (done)
15. Sheets as large as their title block (done)
16. True north, a survey point and coordinates from it (done)
17. Crops that are not rectangles (done)
18. Colour schemes with chosen colours and ranges (done)
19. Object styles for parts of categories, line patterns of one's own, and patterns by category (done)
20. Views set to a design option, and phase filters of one's own (done)
21. Dimensions, layers by choice, and elevations in DWG and DXF files (done)
22. Contours with heights, and ground with areas of different materials (done)
23. Schedules with heights of rows, and lettering for each part (done)

Release:

24. Structural and energy results marked as indicative wherever they are shown or written out (done)
25. Files opened by double-clicking them (done)
26. A version that says which it is, and notes of what changed (done)
27. A project to start from that shows what there is, and a guide to the first hour (done)
28. Help with pictures (done)
29. A Windows build, its installer and a printing window there (written; not yet built)
30. A Linux build (written; not yet built)
31. Signed and notarised installers (ready; waits on the Apple and Windows accounts)
32. A week of use on varied, large projects, and what that turns up (the long run is done; a week of use by people is still to come)

Those need other people: developer accounts with Apple and for Windows, which also needs a
machine to try it on; a licence for the app, and a view on that of `acadrust`; a search for
the name; IFC, DWG, DXF and gbXML files opened in other programs; a drawing printed; and an
engineer to look at the results of the structural and energy checks.

## Known gaps in finished slices

- Model lines on an upright plane are edited in an elevation or a section that looks straight at
  it, which has to be there already. On elevations and sections, new lines snap to ends and corners only.
  Model lines drawn before format 186 have no phase, and are in every one until given one. Model lines
  are drawn in the 3D view without snaps, and there the line being drawn and the grid of the work plane show over the model, not behind it. Model text is in Fira Sans
  only, without kerning or letters that join, and reads from left to right. It has a finish from a short list,
  or one of the project's materials for its colour and surface.
- Buttons on the top bar are moved one place at a time, from their menu, not dragged. Panels put away stay away when the window is wide enough for them. Railing types say how far apart posts are, how wide, and how many plain rails go under the handrail,
  and how far apart balusters are between posts, each 20 mm square and up to the handrail, and whether there is a pane of glass between each two posts; there are no drawn profiles, and glass is of one thickness and height. Stairs and ramps have the usual rails or those of a type chosen in Properties. Tabs of a pane left over for want of room are listed by name only, and cannot be dragged from that list. Pipes as single lines follow it in plans only.
  In elevations at an angle to a family, its parts
  go by the nearer side. Clashes, linked projects and IFC files go by the fine level. Styles and shadows of
  elevations, sections and 3D go on sheets and into PDFs as pictures of up to 200 dots to the inch, with
  fewer for very large views, and edges as lines over them. CAD files get only the lines, as does a computer
  with no graphics processor. On sheets a 3D view shows the whole model without
  perspective, whatever part of it was in sight when it was saved. A template
  says what categories and filters there are together, not one without the other. Parameters of views and
  sheets' own are only typed for one at a time; the View List leaves out the four elevations and the usual 3D view. Title blocks say those of
  sheets only where a CAD file has their names in braces. Most dialogs
  make their changes at once, without Cancel. Help is a paragraph on each subject, with no pictures,
  and every button on the ribbon has a sentence in its tooltip. Our names for commands are mostly the spec's own.
- The realistic style draws fifteen kinds of surface worked out from their colour, each at one size,
  with no pictures of one's own, relief or lamps. Its sky does not change with the sun, and things
  are not reflected in each other. Both ends and the top of a wall look like its outside. Doors, windows,
  structure and parts of families have the colour and surface of their materials, but not
  their patterns, on faces or where they are cut. Railings and the frames of curtain walls look like the material their type says, or steel; services still have the colours of their systems. Patterns do not turn with what they
  fill where it is cut, and section boxes have none. Level floors have those of their faces in floor plans only, and level ceilings
  and soffits in ceiling plans. Walls and slopes have them in every other view, but not walls that lean, doors, structure and families, nor roofs in plans. Corners are not quoined, courses start at height 0 and
  cannot be moved on one wall. A pattern goes altogether where its lines are closer than 0.25 mm on paper. Materials of older projects stay plain until given one. They have no background or colour of their own,
  are moved by typing rather than dragging, and their lines cannot be snapped to or measured, so lights do not line up with tiles by themselves.
  Real patterns start from the origin of the project where things are cut. Materials have no physical or thermal properties. IFC files take their names and not how they look.
- One sun lights every view, and a study plays in all of them at once. Its pictures are of 3D views only, ten to
  the second, with no video. Without a year, 29 February is taken as 1 March and a study over several days does not stop on it; with one, only leap years have it. Shadows on a plan come only
  from what it shows and only as far up as it is cut, so roofs cast none, and ceiling plans have none. Glass lets all light through. Shadows are drawn from one
  map of the whole model, so they are coarser on large sites. Sun positions are good to about
  a degree, lifted as the air bends light, and summer time starts and ends on the same dates every year
  unless a year is given and they are the usual European ones, which then fall on that year's last Sundays of March and October. Other rules for summer time, such as America's second Sunday in March, are typed as dates.
  The crop of a 3D view goes by how wide it looks from the eye, while sheets show 3D views without
  perspective, so things much nearer or further off than the middle can fall on the other side of its
  edge there. Walkthroughs are cropped like other 3D views, the crop going with the camera, and pictures saved of a cropped view are only of what it keeps. The way a walkthrough goes is dragged only in plans, and its heights are changed only from where the
  camera is. It is saved as pictures and not as a video, all of one size. Doors stay shut
  as it goes through them.
- Two crossing walls still overlap, with no choice of which runs through, if either curves,
  leans or is a curtain wall, if a door or window of the one that stops is there, if a third wall
  passes through the same place, or if they are under different roofs. Where walls of different heights
  meet, the taller makes the corner unless another is chosen, and what is above a lower one that does is left with a square end short of it. Plans draw joined walls
  clean unless Wall joins, in their Properties, says Shown; that goes for the whole plan, not one join at a time.
- A building of 30,000 elements on 20 floors opens in a fifth of a second and follows most edits in
  under 20 ms. With 90,000, edits take about 60 ms and moving a level 200 ms or, many times over, more.
  Those are of a made-up building on one fast Mac; a real one has more varied parts.
- Doors and windows come in fifteen built-in designs. Their frames and panes have sizes, but
  leaves, sashes and the bars between panes have fixed ones, and there are no handles, sills,
  architraves or lights beside or over doors. In walls that lean they are one plain sheet. Plain
  openings are drawn in plans only, and do not highlight in 3D. Their sizes are
  editable, and parts made in the family editor replace the built-in look. Lines drawn in a family show in plans and
  on legends only, all of one weight, and neither they nor the built-in designs mark in elevations which way
  a leaf opens.
- Edges of floors, ceilings, roofs and soffits follow walls that they were picked from, but not other
  things they were picked along. If a wall leaves an edge no room, the boundary stays as it was and
  the status bar says so. Splitting a wall splits a straight edge of a floor or shaft that follows it, each part following its own wall, but not a curved one. Shafts follow walls picked for them as floors do; extruded roofs
  follow nothing. Assistants have each edge of a floor, roof or shaft follow the nearest of some walls that it runs the same way as. A shaft
  that stops part way through a floor still cuts all of it, and shafts show in 3D and elevations as lines round them,
  not as solids. A roof
  that stops at another keeps only its largest part, ends upright there, and is not made longer to reach it; fascias and
  gutters on it still go all the way along. The opening of a dormer follows its walls and roofs until it is moved or its
  boundary is edited by hand; those made before format 98 do not. Openings in one floor, ceiling or roof are
  drawn in plan, so an outline on a steep roof looks shorter than it is, and are not made in beams or columns.
  Those square to a slope have to be within one slope, go straight down if the roof changes so that they no longer are,
  are drawn upright in linked projects and clash checks, and have no rooflight to put in them.
- Extruded roofs are drawn by their underside, and cover the walls behind what is drawn. The
  footprint can be changed afterwards, but not the shape, which has to be drawn again. Curved
  ones are flat strips, as thick measured straight up at the eaves as at the crown, so thinner
  than their type where they are steep.
- One slope arrow slopes the whole of a floor, ceiling, roof or soffit. A roof cannot have an arrow
  as well as edges that slope, or an arrow for part of an edge. Ground dug out for a sloping floor
  is level, at its lowest point. Soffits do not follow the roof if it changes, and neither is cut
  where they overlap. Fascias, gutters and slab edges are picked in plans only,
  have built-in shapes rather than drawn profiles, and the ground is not dug out for slab edges.
  Their ends are cut square, with no stop ends or downpipes, and a return is level and goes along one side only. Where a sloping fascia meets a
  level one their edges differ by a little, as the slope goes on across the board's thickness. Eaves are cut upright or square, with no level cut under a square or upright one; where the slopes on either side of a hip differ neither is quite square. Roofs drawn from the side and by a slope arrow have upright ones only. An attached wall meets the roof at
  the height of the wall's middle rather than following it across its thickness.
- Layers show in plans at 1:50 and larger, and where sections and section boxes cut, unless the view is
  coarse. In plans, those of a wall that ends on the side of another go on through its finishes to
  something as strong as they are, but not across a cavity or insulation. They stop at its face in
  sections, 3D, parts and quantities, where either wall curves or leans, and where one wall runs
  through another or meets a taller one at a corner. Where a type says so, finishes
  turn the corner at openings and free ends, in the same plans and for the same straight, upright
  walls; they always stop at the core or meet in the middle of it, not at the frame of a window.
  There are no layers of varying thickness.
- Wall sweeps and reveals are level and run the whole length of a wall, not upright or part of the
  way. They have built-in shapes, are placed in elevations and sections only, and belong to one wall
  rather than its type. Sweeps go on through a wall that ends on the same face. Curtain walls and
  walls that lean have neither. IFC files have reveals as part of the shape of their wall.
- The marks of elevations are hidden and shown along with sections, and have one look. An elevation in a room
  goes by the room as it was when it was placed. There are no elevations of frames that follow a grid. Sections jog in up to eight
  parts, all looking the same way; the view marks where one part meets the next with a dashed line right up it. Their parts are dragged and not typed.
- What is dragged in an elevation or a section is shown on the way as a box, not as itself.
  A distance is typed there only while dragging, and not for levels, whose heights are typed in
  Properties. A box there can miss things of which hardly anything shows. Pipes, ducts and
  railings do not stretch to stay joined to what is moved, and raising one copy of a group leaves the
  others as they are until the group is next edited. In 3D, things are shown on the way by their edges. Nothing is
  made longer or taller there by its ends, what is drawn or written is not dragged there, and a wall shows where it would go by itself, though
  its corners stay on the walls that it meets.
- What is copied can be pasted into other windows of Paramaxis of the same version or newer, but not into
  other programs. It stays in a file that only its owner can read until something else is copied, even after
  Paramaxis is closed. From another window it is taken to be from another project, even if both have the same one open. In another project, types, materials and the like with the same name are taken to be the same, so that project's own are used.
  Parameters of the same name but another kind are left off, as are phases, options, worksets and marks, and a group comes as a new group each time. What is built is pasted in plans only, held by its middle or an outermost corner and not by just any point,
  and is turned by quarters only. Doors and windows are not shown on the way. Tags, dimensions and joins to what was left behind that went when something was cut
  do not come back with it unless they were selected too.
- Grids that curve or turn show in plans only, and are neither dimensioned nor drawn on. None of the parts of one that
  turns is drawn to the side of where it is clicked.
  How long grids are, which ends have names and how far aside those are is the same in every plan,
  and elevations and sections always have them at the top, straight above. Names of levels
  are at the same sides and as far up or down in every elevation and section.
  Levels go right across every view, so they have no ends to drag. Ends that are level always move together, unless one is pinned.
- The way that a floor spans is for drawings and schedules: it is not used by the structural analysis or to lay bars or mesh. Symbols for it, for beam systems and for stairs are for plans only, what they say cannot be changed, and there are none for reinforcement.
- Symbols of one's own have no lines to what they are about, do not say anything about the model, and are only black, white or a plain colour. Writing in them is of one kind of lettering, and does not turn by itself. Scale bars are of one design, for views and not for sheets, and stay at the scale of the view.
- Numbers of treads and risers are for plans only, as far up a stair as the plan shows it, and start again in each storey of one that goes on up. Landings are not numbered, though risers up to and from them are.
- Stairs have straight runs or a single spiral, and ramps straight runs only. The sides of a run can be
  sketched, but its risers are always straight, square to it and evenly spaced, and it is as wide as the stair where steps go round. Posts of rails start at the line of the nosings, so some stand a little over the tread. Winders are always three steps at turns of about a right angle and six where a stair turns right back, and narrow to a point at
  the inner side. Building rules usually want some width there, and nothing checks for it.
  A landing that was sketched stays as it is when the width of the stair changes, and goes when the stair is drawn again. There are none at the very top, and none of them can be where steps go round.
  Strings and beams are the same all the way up a stair, and none is changed or left out by itself. Round winders there is always a string on the outside, even on a stair on beams. Ramps are slabs of their thickness under the slope, never solid down to the floor. Stairs cut the floors,
  ceilings and roofs they go up through only when Cuts Floors Above is ticked, and then as large as they are seen from above, with no room round them for headroom. Drawing one again starts from its first run. A stair that goes on up has the same steps in every storey, taller where the storey is, stops at every level on the way, and gives its risers for the first storey only.
  Railings on their own are level, or go along one thing: a path that goes on from a stair to a floor takes two. Corners of rails are always mitred, with no other way to join them, and on a spiral of more than one turn they are right for the first turn only. Openings in a floor make no difference to them. Grids of curtain walls are changed by hand in elevations and sections
  only, not in 3D, and not on curved ones. Once changed they no longer follow the sizes of their type. Mullions are all of
  one size, and those round the edge come off a whole edge at a time. Panels are glass, solid, empty or like a wall type, but
  none of them, nor the mullions, can be selected or scheduled by itself. Those like a wall type are drawn as one
  solid, without their layers where they are cut. The energy model and heating and cooling loads count only glass panels as glass, and every other panel as wall of the curtain wall's type.
- Reference planes that slope do so one way only, along the elevation or section that they are drawn in, and
  show only in views that look at them edge on. They cannot be turned or drawn on, and are measured to only if
  level. There is no subcategory while drawing, and none are printed. Work planes are
  level or upright, never sloping, and one taken from a wall, floor or section stays where that
  was. Only model lines use them: everything else goes on a level, except that extruded roofs can start
  at a plane or grid that faces the view.
- Parts of a family are drawn and dragged from above only: heights, blends and turned parts are
  typed. Sweeps follow a path in plan, not one that climbs, and their profiles are typed, not
  sketched or loaded from a profile family. Revolves turn about an upright axis only. There are
  no swept blends. Voids take out of the parts before them in the list, have to be upright, and
  leave blends, turned parts, sweeps and revolves whole. Reference planes
  are square to the family, and where each one is is a formula rather than a labelled dimension.
  There are no angled ones or reference lines, those at a height are moved by typing, and nothing
  in a project snaps or is dimensioned to them. Families in the library are not built on them yet. There are no families inside
  families or lookup tables. A door or window with parts of its own still shows its usual
  symbol in plans.
- Title blocks are the one built in, or any from DWG or DXF files at their
  size on paper. Views on a sheet that gets smaller move in by as much as it shrank, which can leave them overlapping. A title block
  of an odd size with a border inside the edge of its paper has to have that edge drawn too, or the sheet ends at the border. Pictures in them
  come from PNG, JPEG and BMP files beside the drawing or within it, and are left out of sheets written
  as DWG or DXF and of drawings put on plans. Anything pasted in that is kept as a Windows metafile, as
  from a spreadsheet or a word processor, is left out, and the import says so. A box on a sheet takes in what is drawn on the sheet
  and not its views, and notes by where they start. Notes stay level when they are turned with other things. On plans, mirroring about something picked does not take the edges of floors and the like. Matchlines and revision clouds are made of straight lines only, and a matchline is on one plan or all of them. Printing is by the printing system of macOS and Linux, and has not been tried on a real
  printer. On Windows a PDF is saved or opened to print from. The printer's own settings, such as
  trays and both sides, are not in the print window, and neither is hiding marks of views or crop edges. The 3D view in
  front is printed as a picture of 1920 by 1080 dots, with the background that it has on screen. Text in
  PDFs is Helvetica, or if it has other letters the font that the window shows it in. Arabic and the like may come out backwards when it is copied from a PDF, and lines that mix looks in other alphabets may have uneven gaps.
- Detail level can be changed for one category in plans, in Visibility, but not in elevations, sections or 3D,
  and the patterns and transparency of faces. Underlays show one whole level as it is usually cut, without its rooms, writing or grids,
  and only their walls are snapped to.
- The five usual line patterns cannot be changed. A dot is a very short dash. Subcategories
  are drawn in their own way in plans only: elevations, sections and 3D views draw the parts
  as the rest of their category, and views cannot hide or restyle one subcategory alone.
  Families copied between projects, rather than loaded from files, leave out subcategories
  the other project lacks. Materials of categories colour the parts of families, not walls,
  floors and the like, which have their own. On screen a line is as thick however far in or out a view is zoomed. Half of a thick one can be hidden where a
  face in front of it meets it.
- Legends show types in plan, from the front or from the side, as they usually are: not sloping,
  nor with what belongs to one that is built. Drafting views have callouts that refer to other views, but none that make a view of part of them.
- Only plans can have parts that share their writing, and those are cropped one at a time.
  Crops and callouts have straight sides only, and 3D views only upright
  rectangles. A mark that made a view cannot
  be turned into one that refers to another. Sections
  are never wider than their line, whatever their crop. A callout's outline
  is not selected along with other things, only by itself. Notes and tags that start inside a
  crop are shown and printed whole, leaders and all; those that start outside it are cut at its edge.
- In plans, curves are measured along the middle of walls, not their faces. On elevations and sections, angles, curves, coordinates and slopes are about one edge, found again
  by which way it ran and where it was on the thing: one that is changed into quite another shape can be about another edge than before. Slopes there are as steep as the edge looks, which for one that runs
  at an angle to the view is not as steep as it is. The surface of the ground has edges only where it is cut, and curves need three straight parts or more.
  Triangles for slopes say how far it rises for every hundred along, and nothing else. Coordinates are from the origin of the project
  and along its plans, or from the survey point. That has one
  set of numbers for the project, with grid north taken as true north. A plan with true north up
  the sheet is turned on sheets, in print and in PDFs, but not on screen or in the plan's own DWG and DXF, and
  writing turns with it; with true north more than a right angle from up the plan, level writing
  comes out upside down. The survey point is marked on every plan by a triangle that cannot be picked, moved there or hidden, and the project base point has no mark; coordinates cannot be
  written into a linked file, and nothing turns or mirrors the whole project but selecting it all. Spot slopes read ramps, floors, roofs, the ground and the line of the nosings of straight stairs, in their first storey and only as far up as a plan is cut; not spiral stairs, nor landings. Heights on elevations and sections read the top or the underside
  of a whole thing, a level, a place along an edge, or a place that stays as it is. Elevations and sections have dimensions
  and tags that follow the model, but those dimensions are not locked or spaced equally, go to
  how far a thing reaches and not to a sloping edge or a layer, and stay at the same place
  across when a section is moved or turned round. Rooms are tagged on sections that go through them and not on elevations, always with name, number and area, and areas of an area plan are not. A tag of a room that a section no longer goes through is not shown. Text, lines, regions and
  measurements between two points stay where they are when the model moves.
  Typing a new value moves one thing that is selected, in plans only. Distances beside it are measured to the nearest faces of
  walls and edges of openings, or their middles, but not to the core of a wall, not for curved walls or sloping neighbours,
  and not while something is being drawn or dragged. Locks and equal spacing show only while their dimension is selected, go when it is deleted, cannot both be on one dimension, and are not shown ahead while something is dragged. Angles are between
  straight walls and grids. Types of dimension say how all of their kind look, but text is in one font and not bold, and strings cannot run from one end, stagger or leave out what is behind their numbers. Second units go after the first or under the line, though always after on radii, arcs and lengths along curves, and have as many places as they need to be right to the millimetre. Radii, arcs, angles and distances between two points have the units and size of text of their type and not its marks. Spot heights read floors, then ground, and are measured from
  zero. Labels of tags
  are typed as text rather than built in an editor, with one size of writing and no shapes of their own, and leave
  out what the thing tagged does not have. Lines of tags start from the middle of the tag and have one corner at most; their type says whether they end in an arrowhead, which is of one shape and size. A tag is about things of one kind only, and says `<varies>` if they do not all say the same. Merged lines that are dragged apart by their corner are no longer merged. Those that end anywhere stay there when what they are about moves. Tags that run along something sloping in an elevation or a section stay level, and a circle round one is not turned. Tag all and Arrange tags keep tags off writing, not off walls, doors or the lines of other tags, and no further than 50 mm on paper from where they were. They go by about how long words are. Tags put in one at a time, or left behind when something moves, stay where they are until they are arranged. Tag all leaves out what is in linked projects, and beams are not given their heights. A new tag is of the same type as the last one about the same kind of thing. The lines of text notes are in lists only once edited, not as they are first typed. In CAD files each part of a line that looks different is a text of its own, and bold and italic words in drawings brought in are plain. A note moved along with other things takes its arrow tips with it, and they do not follow a thing that is moved without it. Spelling is not checked while typing. Check Spelling and Find/Replace look only in text notes, not in keynotes, solid text, schedules or names. Keynotes and tags
  about a material keep to it, even if the type it was in has another instead. On elevations they take that of the outer layer facing you, and not of a painted face or a layer seen past the edge of another. Tags of materials say only the description or the name, on one line. A keynote file is looked for where it was, then beside the project. Numbers on sheets follow the order of the keys, so a new one can change others. The list on a sheet has the keys used on that sheet, in any part of a view that is not cropped away. The north arrow is the only symbol, and turns nothing else. Detail items are parts of a family seen from above, so they have no
  patterns, and white parts cover what is under them. Insulation and rows are redrawn rather
  than stretched.
- Area boundaries and room lines follow the walls that they run along or end on when they are
  drawn or moved, so those from files saved before that was so follow none until they are moved. They cannot be told not to, other than by a pin, nor go from one side of a wall to another by what the areas are for. Colour
  schemes are for rooms and areas only: ducts and pipes have the colours of their systems. Rooms in
  linked files are not coloured, and the key to a plan goes in one of its corners, outside what is drawn, and is not dragged.
- What is drawn along a picked line does not follow it when it moves. On elevations and sections, Tab takes a run only
  of what is drawn there or cut, and not of edges seen beyond; on sheets, only of what is drawn on the sheet itself. Corners rounded as they are drawn
  are only those between two straight lines. Ellipses and splines are made of arcs that run into each other, which is how
  they are edited and how many walls go round one. Walls cannot follow a spline. Curves are built from short straight parts, so their areas are
  a fraction of a percent out. Doors and windows in them are straight. Roofs with
  sloping edges, sections and room lines cannot curve.
- Linework is measured from the start of each element, so it follows one that
  moves or turns, but a wall made longer is drawn as usual past where its
  edge ended. Nothing shows which edge is under the pointer in 3D. Realistic
  views draw no edges at all, so none that were changed. Lines between layers
  in sections, and edges where a section box cuts, cannot be changed. An edge
  of a section's cut face goes back to usual if the section moves.
- In 3D, elevations and sections, clicks always select by face.
- The views that something is in are listed by Find referring views…, from the right-click menu, and not in the menu itself. A walkthrough that is gone
  through can only be zoomed by moving along.
- A schedule of what its sheet shows counts things that stand behind others in an elevation, section or 3D view, and by itself lists everything.
- Shared parameters can be taken from a file of them and put into one, but not renamed, as other projects know them
  by name. Headings with nothing under them stay in the file and are not listed, and those that hold what Paramaxis has no kind for are only listed. Parameters of families
  cannot be shared. What a project parameter is for shows only in Properties, and not for those that are built in. Project parameters cannot vary within groups. They can hold materials, chosen from those of the project.
- Calculated columns cannot refer to totals or to percentages, and schedules cannot be filtered
  by a percentage. Taking a
  parameter away from a category leaves formulas that used it blank. Columns of schedules are dragged to a width only once they are open by themselves, not on the sheet, and one that is too narrow shows less on the screen where paper has more lines. Headings are not turned, go across columns one level deep only, and those that do are left out of what is exported for spreadsheets; rows of headings and the rest each have one height and lettering, in one typeface, which can be bold,
  italic or underlined but not of another face, and stripes of a colour are lighter on the screen than on paper. The schedule
  on the screen keeps its usual lettering. Parts of a schedule all have about as many rows, with no height typed for each, and a group that goes on into the next part does not say its heading again there. One split over several sheets is split on each of them by itself. Cells showing families, materials, calculations, and totals of several things cannot be changed in the table. One that belongs to a type changes everything of that type at once, and says so only afterwards.
- Room volumes stop at ceilings, floors and roofs, but not at beams, stairs or walls that lean or
  stop short, and are always to the faces of the walls. A room that goes up past another floor is
  listed only on its own level. Plans above show the largest part of it that is open there, with the area that it has below,
  and other parts not at all.
  Heat loads and the energy model use the volume, but still take each room's top as flat for its
  surfaces. Plans outline rooms at the finish however their areas are measured. Area schemes have
  a name and what each is for.
- One of its copies that is moved by itself goes back into line when that
  number changes, and changes to one reach the others only on finishing the edit of its group. Writing, grids and the like are copied without being linked. The number of an array
  shows in plans only, and pins in plans, elevations and sections, not in 3D; in an elevation, the pins of things one behind another are in one place. Pinned things can still be changed in Properties. Offset takes one wall at a time, with no Tab for a run of them.
- Moving a wall along its own length takes the walls at its corners with it and stretches any in line or curved.
  A curved one keeps how far it turns, so one that ran smoothly on from a straight wall may no longer. An end on the side of another wall stays
  there, and the wall gets longer or shorter instead.
- Walls cannot be hosted on other walls.
- The foot of a wall that stands on a roof is level across its thickness, low enough to meet a slope all the way
  across, and ignores openings in the roof. Where such a wall runs through another, neither is divided, and clash checks
  and linked projects take it as level at its lowest point. Walls stand on terrain as they do on a roof: their foot is level across their thickness, at the lowest the ground is there, and follows its triangles along them.
- The profile of a wall is one outline, with no more than one stretch of wall straight up from any place: holes are openings,
  and nothing overhangs. Curved and slanted walls cannot have one. Where its wall is made longer it goes on level. Panels
  of curtain walls stop level under a slope. A roof that a wall is attached to takes over from the top of its profile. Rooms
  look for walls 100 mm above their level, so they go through a gap there and not through one higher up. How walls
  meet takes no notice of a profile, and where such a wall runs through another, neither is divided. Walls read from IFC files come without theirs.
- Curved walls, curtain walls and walls attached to a roof at top or base cannot slant, and no wall tapers.
  A slanted wall's thickness is measured level. Where it meets walls, only corners of two and
  walls ending on its side are followed; three or more at a point may leave gaps. Its length
  and volume in schedules are those at its foot. Rooms, floors and heat loads take walls at
  their foot too. Doors and windows in it lean as plain panels without frames, and families
  with parts of their own stay upright. IFC import brings slanted walls in as blocks.
- Project standards come from a file, not from another window, and whole kinds at a time rather than
  one by one. Overwriting a type changes its sizes, layers and values, but not the parts of its family.
  Phases, sheets, revisions, services and load cases are not among them, schedules come by Views from
  file instead. Assistants copy them only with the app closed, as they bring in views from files.
- Global parameters drive dimensions on plans, one length at a time, and nothing else: not
  parameters of elements, families or schedules. Those that say how long something is, and any worked out from them, cannot drive
  dimensions. Deleting one frees what it drove, which stays as long as it was.
- Formulas lack `size_lookup`, and there are no discipline-specific units.
- IFC import makes native levels, grids, walls, floors, ceilings, roofs, doors,
  windows, openings and rooms. Everything else, stairs included, becomes a block with the
  shape that it came with. Curves are drawn as short straight lines, and faces that curve both ways
  only roughly. Round things, such as pipes, have no lines down their sides in elevations and 3D, as with
  round parts of families, so they hardly show where there is no shading. Cuts by anything but a plain half space are not drawn. All go back as they were
  described, until the family is edited. Faces with no thickness are left out. A wall that leans,
  or whose top is stepped or fits no roof here, is a block with room separation lines round it,
  but stays a plain wall if it has openings, as no block can be cut by one. Curtain walls get the standard
  grid, and there are no class mappings or templates. `docs/ifc-fidelity-spec.md` says what is planned.
- Identifiers and data from IFC files are kept for elements, their types, the project, site, building
  and storeys. Those of systems, ports and the parts of assemblies, stairs and curtain walls are not, nor are the
  lining and panel properties of doors and windows. Quantities of the project, site, building,
  storeys and grids are always dropped, and so are those of a floor that comes in as two parts.
  Data stays in the project after the elements it came with are deleted. A value that
  breaks a rule of IFC goes back as it came, such as the slope of 0 that Revit writes. Materials are kept for blocks, and
  for walls of a single material, but not for doors, windows, floors, ceilings and roofs. A room
  goes back with the shape that it came with until it or what is round it changes.
- IFC export is checked by IfcOpenShell and by this program's own reader. It still needs opening
  in other programs, such as Revit.
- Openings with nothing in them are cut in imported walls as rectangles, whatever their shape, which is listed. One
  that would take away the whole wall, alone or with others, is not cut. A large services model of 29 MB takes 3 to 4 seconds to
  open, or up to 9 on a busy computer, as every shape is checked as a family of its own.
- DWG and DXF export writes plans, elevations, sections and sheets, with layers and colours from
  named setups (one layer per category, not a separate one for what is cut), in index or true
  colours, five units and the 2007 to 2018 versions. There are no saved sets of views to export
  together, nor mapping of line patterns, hatches or fonts; 3D views and solids are not exported.
  Each length of a dimension is a dimension of its own, with the picture of it that CAD programs
  show; a program that draws dimensions again will use its own arrows and spacing. Import leaves out
  3D solids and pictures, shows gradients as one colour, and always goes on one level. Linked drawings show as they last were if their file is missing,
  and one that has changed is updated as an edit that can be undone. Neither has been tried yet with files from, or in, other CAD programs.
- Scans are read with the `e57` (MIT), `las` (MIT) and `laz` (Apache-2.0) crates.
- The notices are gathered from what each package says of itself, which is not a legal opinion. Two
  small ones that only Macs use, `block` and `dispatch`, say they are MIT but have no licence text
  anywhere, so they are shown with the one their author gave `malloc_buf`.
- DWG support is the `acadrust` crate (MPL-2.0). Its notices credit ACadSharp
  (MIT), but comments in its source also cite the format notes of LibreDWG, which
  is GPL. Worth a look by whoever decides on licensing before anything ships. Only
  `cad.rs` in `paramaxis-exchange` uses it.
- Assistants see the person's 3D view from their camera, and other views and sheets as they are
  drawn on paper, where all writing is in Fira Sans and letters it lacks are question marks.
  They cannot sketch families. Drawings are made by the
  app, so with it open they write sheets as PDFs when the person allows it; by themselves, and
  on the command line, they export IFC only. With several windows open to assistants, they
  reach the one opened last. Undo does not tell an assistant's changes from the person's. It
  has been driven by tests and by hand with the real app on macOS, not yet by an assistant. It
  writes notes all in one look. On elevations and sections its dimensions are each of heights
  or of sides, not angles or radii, and its tags start in the middle of what they are about.
  It cannot make title blocks of its own.
- Phase filters of one's own and the graphic overrides of phases say nothing of cut or
  surface patterns, nor of materials. Categories with no status of their own in
  IFC, such as furniture and services, are written without one, and a file read back has two phases whatever it came from. Separation lines, grids and annotation have no phase.
- An element can be in only one option. Schedules list the option being edited or the
  primary one of each set, whatever the views show.
- What is written with a group is on one plan of its own level, and comes with every copy:
  it cannot be left off one of them. Finishing an edit rebuilds the other copies. Tags and
  dimensions of their own stay, but not locks between them and the rest of the project, and
  copies made before version 164 of the file lose them the first time. A group exists only while it has a copy.
  Groups cannot be in groups: a project put down as a group loses those in it. One loaded
  from a file does not change with the file, nor replace one of the same name.
- Assemblies get one plan and one sheet, with no 3D, section or parts-list views, and
  alike ones are not recognised as the same type.
- Parts are the layers of walls, floors, ceilings and roofs, divided by straight lines drawn in
  plan. There is no dividing by height, by levels or grids, with gaps, or into a pattern of
  panels, and no shape handles. Curtain walls, walls that lean, beams and columns cannot be
  made into parts. Views show either parts or the whole, not both, by whether the Parts
  category is hidden. Changing the number of layers in a type puts its elements back to whole
  until parts are created again. Doors, windows and openings go in a wall shown as parts, which the parts follow. IFC and
  other exports have the whole elements. In 3D all layers of a wall are one colour.
- Strength checks are to the Eurocodes with UK factors, for early sizing. They have been
  worked separately for a few cases, but not held against published tables or other software.
  Every member is taken to buckle over its whole length and to be bent as if evenly. That is
  mostly on the safe side, but a column in a frame that sways can need more than its own
  length, and that is left to the engineer. Sag limits and fire are not checked.
- Steel checks are for I and hollow sections only, and not those of class 4.
- Connection checks are for fin and end plates on I-section beams that are free to turn, and
  base plates under columns that are only pushed, with S275 plates and grade 8.8 bolts. The
  greatest shear anywhere in the member is used for each end. Welds, what the beam is fixed
  to, notches, tying forces, block tearing, connections that bend, trusses and foundations
  are not checked.
- Concrete checks need reinforcement in the member, which has links and main bars of one
  size, and cover rectangular beams and rectangular or round columns. Cracking, twisting,
  laps and anchorage, bar spacing, walls, slabs and footings are not checked. Sags are those
  of concrete that has not cracked, so the real ones are larger.
- Timber checks are for rectangular sections that stay dry. Loads other than dead are taken
  to last for up to six months, which is not safe for storage. Bearing on supports, notches,
  floor bounce and creep are not checked.
- Structural analysis is linear and elastic, for early sizing: no second-order effects or
  shear deformation. It is checked against
  textbook cases, not other software. The frame is worked out afresh from the members, so it
  cannot be seen or edited, and joints are set for all beams and all columns at once. Floors
  and walls neither load nor stiffen it, though beams can rest on walls. Loads are listed but
  not drawn, and results are not kept in the project.
- Section sizes are nominal, without root radii, and there is no table of sections to
  choose from beyond the few types built in.
- Beams are cut back, square to themselves, where they end at columns and beams, but not at
  walls, trusses or beam systems, nor where they are curved or within about 15 degrees of the
  beam they meet. Which of two beams goes past the other at a corner cannot be chosen, and the
  one that does stops where it was drawn to. The structural analysis goes from middle to middle,
  so it counts slightly more weight than Properties does. There are no copes, mitres, welds, contour cuts, loose plates, or fabric
  sheets, and nothing for precast. Connections are end, fin and base plates only, and
  Connections adds end plates: change the type for fin plates.
- Reinforcement is one regular layout for each thing it is in, of straight bars: no laps,
  hooks, bends, bending schedules or bar marks. It cannot go in sloping slabs or curved
  beams. Being inside concrete, it shows in sections but not in 3D.
- Beam systems fill a picked bay and stay as they were if its beams move. They and trusses
  are each a single element, and foundation slabs have no types of their own.
- Structural members imported from IFC become exact blocks, not editable members.
- Flow and pressure are worked out for branching systems with one thing driving them, not
  for rings, and nothing is sized automatically. Friction is by Haaland's formula, taking
  flow between smooth and turbulent as turbulent. Fittings use a few typical coefficients,
  not tables. The height that water is raised, gas, and drainage are left out. Flows are put
  on runs only when asked, and the method has been checked by hand and against published
  friction factors, not against other software.
- Fittings are drawn as simple boxes and drums that belong to the runs they join. They are
  not elements, so they cannot be picked, scheduled or changed, and there are no routing
  preferences, valves, dampers, insulation, flexible or placeholder runs, parallel runs or
  fabrication parts. Equipment has no connectors: a run is joined to whatever it reaches.
- Circuits have a panel, a number, devices and a rating, with currents taken at 230 V single
  phase. Panel schedules are a list
  and a report, not views for sheets. There are no phases, wire sizes or switching. Wires are straight
  lines in plans, from each device to the nearest.
- The systems are a fixed set in the app, though the core can add more. Systems are not
  zoned, and there are no spaces, loads or system browser.
- Ground is measured heights joined by triangles, in one colour, with no layers, material of its own or split
  lines. Areas on it can each have a material, shown in 3D in its colour but not filled or patterned in
  plans, and are not cut out of the ground beneath, so they add nothing to cut and fill. Contour labels
  are in millimetres above the project's zero, along each contour where a line crosses it, on every
  plan of the ground's level; the line itself shows only where it crosses none. It is dug out for every floor and
  foundation below its surface, straight down, with no sloped sides or working space. Cut and
  fill is taken from 22,500 sample points, so it is an estimate, and shows only in the
  status bar. Surveys are read as metres.
- Masses have one outline, which can taper evenly to the top, with no curves, other shapes
  or mass families. What
  is made from one covers all its floors, sides or top, and does not follow it afterwards.
- Property lines typed in the table start where the plan's axes cross, not where one clicks.
  One that is turned, reshaped or drawn opens in the table as straight sides, so arcs it was
  given are then sides of many short lines.
- Of the analysis tools there are clash checks, checks of runs and circuits, and paths of
  travel. There are no spaces or zones apart from rooms.
- The energy model has one space for each enclosed room, all in one zone, and follows the
  building rather than being a copy of it. Its year is by the monthly method of ISO 13790,
  checked against sums done by hand and not against another program or measured buildings.
  The weather it starts with is round figures typed in, not a weather file. Ceilings are flat
  at the top of each room, so pitched roofs, rooflights, shading, thermal bridges, hot water
  and lighting are not counted, nor is a storey above that has no rooms where another room
  partly covers it. There are no perimeter zones, conceptual constructions or target glazing,
  and gbXML results cannot be read back. The gbXML follows the published 6.01 schema, but has
  not been opened in another program.
- Clash checks treat sloping things as short level steps and round things as the polygons
  or slices they are drawn with, so a near miss can be reported or a graze overlooked.
  Walls, beams and runs are not checked against their own kind, as they are meant to join.
- Paths of travel keep 250 mm from obstacles on a grid of 100 mm or more, on one level
  only, and do not follow the building when it changes.
- Worksharing needs a folder that everyone can reach; there is no server. Both people's
  changes to one element are not merged: the central version stays, and the notice only
  counts what was dropped. Synchronising clears the undo history. Closing a
  workset leaves it out everywhere, exports included, until it is opened or the project is
  opened again; it cannot be greyed or hidden in one view. Elements
  are borrowed by asking, not by editing them. A backup opens as a project of its own, and
  cannot replace the central file. It has been tested with two copies on one computer, not over a network.
- Linked projects show as one faint element, without curtain walls, rooms or links of
  their own, and whole: their contents cannot be picked, hidden, tagged, snapped to or
  scheduled one by one. They follow the finished building, with no choice of phase or
  option, and are left out of IFC. IFC files can be linked, as well as
  the importer reads them, and DWG and DXF drawings.
- Scans are linked from E57, LAS, LAZ, PLY and text files, all taken to be in metres. The
  closed RCP and RCS formats cannot be read. At most two million points are kept, picked at
  random, and plans show those within 50 mm of where they are cut. Snapping looks 1200 mm above
  the level, whatever height the plan itself is cut at. Scans cannot be picked in 3D, cropped,
  or coloured by height or intensity, walls are not found in them, and they are not printed or
  put in PDFs. They have been tested with files made for the purpose, not ones from a scanner.
- Only levels and grids can be copied and watched, not walls, columns or floors. A change of
  name there is not reported, and differences can be accepted or no longer watched, but not
  put off or commented on.
- Windows and Linux have not been built yet: this Mac has no Rust for them, so the code for them
  is checked only by the build on GitHub once the branch is pushed, or on a computer with them.
  On Windows, printing to a printer needs a PDF reader that can print to a chosen one; without
  one, Preview opens the PDF to print from there. Double-clicking a second project there opens
  another window rather than going to the first. The Linux package is a folder with an install
  script, not a Flatpak, AppImage or .deb.
- Help has pictures for eight topics only, and none of dialogs. They are made by the ignored test
  `help_pictures` and kept in `docs/help`; they are not made again by themselves when the
  window changes, so that test has to be run before a release.
- The starter house is one floor of two rooms; it has no stair, section, structure or services
  to show those off. The first-hour guide is words only, and is checked by a test that follows
  its walls, doors, windows, tag and sheet, but not its floor, roof, room or dimension steps.
- Double-clicking a project opens it on a Mac only, in the one window there is, after asking
  about unsaved changes; Windows and Linux will need the same when they are built. An IFC file
  is opened with Paramaxis only from Open With, not by double-clicking it.
- Structural, heating and cooling, and energy results say they are indicative at the top of
  their windows, reports and MCP answers, but not in gbXML files, which hold the model and no
  results. Flows in services and currents in panels are not marked so.
- Heating and cooling loads are a steady-state estimate for early sizing, checked only
  against sums done by hand. Outside temperatures and U-values are typed, with no weather
  data or locations, and layers of a wall do not give its U-value. The sun is one fixed
  figure for each direction, for the northern half of the world and with plan north taken
  as true north, with every room at its worst at once. Thermal bridges, shading, rooflights
  and unheated neighbours are not counted.
