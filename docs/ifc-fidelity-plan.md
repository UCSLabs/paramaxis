# IFC fidelity: implementation plan

Status: approved by Martin Ball, 27 December 2026. Requirement numbers are from `docs/ifc-fidelity-spec.md`.

Each step is one pull request, usable by itself, with its tests, a line in `docs/progress.md` and
its known gaps brought up to date. Steps 1 and 2 stand alone. Step 4 needs 3, and steps 5 to 7
need 4. Steps 6 and 7 also need the matching rule from step 5.

## 1. Import never fails on one element (R1)

- Nearly all of the import is one transaction, and `Document` refuses it at the end if any element is
  invalid (`document.rs`, "no valid size, or no longer fit in their wall"). The message does not say
  what kind they are, so first find out what is refused in the Revit samples, and why. If the cause
  is ours, such as a wall read too short, fix that.
- Then have each element checked as it is made, and make a block of any that would be refused.
- Attaching walls to roofs comes afterwards and can also leave an opening with no wall around it. Do
  it wall by wall, and leave a wall as it was measured if its roof does not suit it.
- **Check:** a small test file for each cause found opens, with a note. The
  Revit architecture and services samples open.

## 2. Validation in CI (R2, R3)

- A test writes sample files to a folder: the starter house, and a new sample with the rest of R3.
- The Linux build installs the pinned IfcOpenShell and runs a short Python script of our own over them.
  IfcOpenShell is used only there and is not shipped.
- Fix what the wider sample shows, in this pull request.
- **Check:** it passes, and fails when an entity is broken on purpose. The Linux build is already
  required for `main`, so a failure blocks merging.

### Found by opening our exports in Revit 2027 (28 December 2026)

- Fixed: walls with openings going up to the roof, roof openings stretched to the eaves, grids that
  the file has twice, and trusses and beam systems that Revit leaves out.
- The validator cannot find these, as it checks one file by itself. Tests of what Revit writes compare
  sizes before and after instead.
- The office that this was found with is now one of those tests, checked against Revit's schedule. It
  showed that a roof with a ridge and an opening was written with walls inside it, and was read back as
  a block, with the gables under it too tall. Both are fixed.
- The second round in Revit confirmed all of these, and that walls cut steel columns because we did not
  write `LoadBearing`. Columns now keep it and write it. Revit's other sets of properties are step 3.
- The third round found that this puts architectural columns with the structural ones too. The fourth
  found why: Revit makes one family of all columns with the same outline, and a family has one
  category. Column types make no difference. Columns not known to be load-bearing are now written
  with an extra point half way along a side. Revit kept such pairs apart in a small file, but the
  office has not been tried again.
- Left for step 5: Revit makes one element of all the diagonals of a truss, as they are written as faces
  and not as extrusions. It also adds a level called "Default" for the members of trusses.

### Found by the first part of the fourth round (28 December 2026)

- Revit goes by the GlobalId and not the position when a link is reloaded. A wall with a new one
  lost its tag and dimension (R4, step 3).
- Revit itself keeps the GlobalId, class and name of what it opens and sends back, but loses
  systems, ports, assemblies and classifications. We cannot prevent that.
- Our map reference is right when a file is linked. When it is opened instead, Revit reads its metres
  as millimetres. Models written far from the origin are 560 km out when opened, but right when
  linked. Decided in step 3: models go back at the coordinates they came with (R9).
- Walls without a layer set usage came in half their thickness out of place. We write one for walls
  with layers. Keep it when received materials are written back (R18, step 4).

## 3. Identity and data (R4 to R9, R13)

- `paramaxis-core`: keep, for each element and type, its GlobalId, received property sets,
  quantities and classifications, and whether it was edited. Keep those of the project, site,
  building and storeys, the original origin and the IFC version. Share sets that are the same, as
  Revit repeats them by the thousand. This is a new file format version; older projects open as now.
- Copy, paste, array, mirror and split follow R5, all through one place in the core.
- `ifc_read.rs` and `ifc_write.rs`: read all of it, and write it back. Elements made in Paramaxis
  keep the GlobalIds that they are given now.
- Properties: a read-only section for each received set.
- **Check:** a round trip with no edits keeps every GlobalId, property and position. With one wall
  split and one element copied, only the new ones have new GlobalIds.

### As built (28 December 2026)

- Their types are records of their own, which elements point to, and not part of our types: import
  makes types to suit shapes, so one of theirs can be several of ours, or the other way round. An
  element that is given another type here no longer goes back with theirs.
- Whether an element was edited is not recorded. It is measured on import and again on export, and
  its quantities are dropped if the two differ.
- A copy loses its identity in `Transaction::add`, which everything new comes by, and in `adopt.rs`
  for pastes from another project.
- Models far away are moved near the origin to be drawn exactly, and that move goes back as the
  placement of the site. Everything is where it was, but a site that was only a little way from the
  origin goes back without a placement of its own.
- What is not kept is under known gaps in `docs/progress.md`.

### Found by the second part of the fourth round (28 December 2026)

A new model from Revit with one of nearly everything, and a copy with six edits.
The first is a test now (`Sample-Details-IFC4.ifc`), which lists what is still lost: take its numbers
down with each step.

- Revit does as R5 says: the part of a split wall with its start keeps the GlobalId, and copies get
  new ones, as do their openings.
- Step 4: boilers, pumps, dampers, sockets and switches come as `IfcBuildingElementProxy`, so
  some blocks rightly go back as proxies. The ground is `IfcGeographicElement` in IFC4 and a proxy
  in IFC2x3.
- Step 5: braces and the members of trusses are `IfcMember` and not `IfcBeam`.
- Step 6: deleting the only pipe of a system also takes away the system and the ports.
- Step 7: in IFC4, Revit leaves the riser and tread numbers of a flight empty and gives them in
  `Pset_StairFlightCommon`. In IFC2x3 the flight has them, but its riser height and tread length are
  in feet whatever the units of the file, so take those from the shape. Stringers are `IfcMember` parts of the stair.

## 4. Exact shapes, kinds and materials for blocks (R10 to R12, R18)

- `paramaxis-core`: a solid held as a mesh, shared by every block with the same shape. Plans,
  sections, 3D and clash checks use it.
- Import uses it wherever a shape is now simplified or skipped.
- A mesh is not exact for curves, as circles are read as 32 points. So the description of the shape is
  kept as received too, shared in the same way, and export writes that back, unless the shape or
  size was edited. The mesh is for views, sections and clash checks. (Decided by Martin Ball, 27 December 2026.)
- Keep the kind of element that each block came as, and its materials, and write both back. Now beams,
  ducts, pipes and stairs reach Revit as generic objects with no materials. (Decided by Martin Ball,
  28 December 2026.)
- Linked files use it too. `Linked` (`link.rs`) holds only upright prisms, and reading a link drops the
  import notes, so change both.
- The list of what was lost is kept with the project and shown before export.
- **Check:** the volume and extent of each block match the file's, before and after a round trip.
  In the Revit office, so do the kinds of element and their materials.
  The Revit structure sample keeps its 3,680 bars. Measure R17 here, as this step costs the most.

### As built (28 December 2026)

- Descriptions are kept only if every entity in them is on a list (`described.rs`), checked
  against the IFC4 schema. Shapes of flat faces only are not kept, as the mesh is as good.
- A description is dropped once the size or colours of its family change, or it is mirrored.
- Walls that lean, or whose top is stepped or fits no roof here, came in as upright boxes, up to five
  times too large, with only a note. They are blocks now, unless they have openings. Lines that
  separate rooms go round them, as rooms do not stop at blocks.
- Rooms keep their shape too. Those with nothing round them here were left out on export without
  a word, such as all 37 in the Duplex services sample.
- The validator finds nothing in what goes back from the public samples but what Revit wrote itself.
- Pipes are round now and not boxes, so in elevations with hidden lines only their ends show. Lines
  down their sides depend on where they are seen from, which nothing here does yet. Do that before step 6.
- R17 is met: 3.4 s with 0.37 GB, in a release build with as much else running as the computer
  has cores, and 5.3 to 9.0 s with over twice that. It took 9.5 s until each family stopped
  looking through the whole project for its types and parameters.
- Left: the parts of assemblies, stairs and curtain walls have no identity or material of their own.

## 5. Beams and structural columns (R14)

- Write the matching rule once, for steps 5 to 7.
- Recognise sections from their outlines, as Revit writes steel as plain outlines and not as named
  sections: rectangle, round, I, channel, angle and tube.
- **Check:** each section there and back, a rounded I section, and one just outside each limit that
  stays a block. Try the Revit office before merging.

## 6. Pipes, ducts, cable trays and conduits (R15)

- Read segments of IFC4, and IFC2x3's flow segments with their types, into runs and systems.
- Leave out our fitting where an imported one touches the end of a run.
- **Check:** two pipes with an imported elbow show one elbow, and one goes back.

## 7. Stairs (R16)

- Read flights and landings, from their own shapes and the riser and tread numbers in the file.
- **Check:** a straight stair and one with a landing become native; spiral and winder stairs stay
  blocks.

## Undoing it

Steps 1, 2, 6 and 7 can be reverted by themselves, and so can step 5 if the matching rule stays for
steps 6 and 7. Steps 3 and 4 change the file format: once
released, projects saved with them do not open in older versions, so fix forwards.
