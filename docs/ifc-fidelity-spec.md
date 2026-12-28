# IFC fidelity: specification

Status: approved by Martin Ball, 27 December 2026.
Terms are in `GLOSSARY.md`. The main decision is in
`docs/adr/0002-keep-imported-elements-as-received.md`.

## Problem

Paramaxis opens IFC files but cannot safely send them back. Tried with public samples on
27 December 2026:

- Two of three IFC4 samples from Revit do not open: a few elements that have no valid size, or do not
  fit in their wall, stop the whole import.
- The third loses its 3,680 reinforcing bars.
- Beams, stairs, railings and services become blocks, and blocks are simplified to upright shapes.
- Every element gets a new GlobalId on export, so other programs see all of them as replaced.
- Property sets, classifications and types are lost.
- A model far from the origin is written back near it, with only a map reference to say where it was.

What Paramaxis writes itself is sound: 15 test exports passed IfcOpenShell 0.9.0 with no schema or
rule errors, and every shape built. They held almost no structure, services, railings or site.

## Outcome

Someone can open another program's IFC file, edit it and send it back. What they did not edit is
recognised there as the same, in the same place and with its data.

## Requirements

| ID | Requirement |
|---|---|
| R1 | One element that cannot be made native never stops a file opening. It becomes a block, and the import notes say how many did and why. |
| R2 | CI validates exported IFC with a pinned IfcOpenShell: schema, rules, and a shape built for every element that has one. A failure blocks merging, and there is no list of allowed failures. |
| R3 | What CI validates includes walls, openings, slabs, roofs, structure with reinforcement, services, stairs, ramps, railings and site. |
| R4 | Elements, types, the project, site, building and storeys keep the GlobalId they came with, in the project file and on export. |
| R5 | A copy gets a new GlobalId. When an element is split, one part keeps the original and the others get new ones. If a file uses one twice, the first keeps it, the others get new ones, and the import notes say so. |
| R6 | Export writes type objects, with their GlobalIds and received property sets. |
| R7 | Received property sets and classifications, of elements and types, are shown read-only in Properties, labelled as received, and written back unchanged. |
| R8 | Received quantities are written back for elements that were not edited, and dropped for those that were. |
| R9 | An imported model is written at its original coordinates. |
| R10 | A block keeps the shape it came with. Export writes back its description as received, so curves stay exact, unless its shape or size was edited, when the new shape is written. Views may draw curves as short straight lines. |
| R11 | Anything with a shape that the importer now skips, such as reinforcing bars, comes in as a block. |
| R12 | What still cannot be kept, such as annotation, is listed on import and again before exporting that project. |
| R13 | Exporting a project that came from IFC2x3 warns that it goes back as IFC4. |
| R14 | An imported beam or column becomes native only if it matches as below. A column that the file says is not load-bearing stays a block. |
| R15 | Pipes, ducts, cable trays and conduits become native by the same rule. Imported fittings stay blocks, and Paramaxis draws none of its own where one is. |
| R16 | Stairs of straight flights and flat landings become native by the same rule. All others stay blocks. |
| R17 | The 29 MB Revit services sample opens in under 10 seconds, using under 1 GB of memory, in a release build on Martin's computer. This is measured by hand for each pull request. |
| R18 | A block is written back as the kind of element it came as, such as a beam, duct, pipe or stair, with the materials it came with. |

An element is **edited** when its shape, size, position or type has been changed since import.

**Matching:** its ends and the sizes of its section are within 2 mm of the file's, and its volume is
within 1%. The rounded inner corners of steel sections are left out of the comparison. Paramaxis
does not draw them, so they are lost when such a member is written back, and the import notes say so.

Linked IFC files show the same shapes, and say what was simplified or left out.

## Test files

- **In the repository:** only files made for the purpose, or whose licence clearly allows it.
- **On one computer only:** public samples with no stated licence, such as the Revit ones in
  `youshengCode/IfcSampleFiles`.
- **From Martin:** a two-storey office from Revit 2027, as IFC4 and IFC2x3, with Revit's schedule of
  it. It was made for this purpose and is in the repository (approved by Martin Ball, 28 December 2026).

## Checks before release

Someone with Revit or ArchiCAD exports a small model. It is edited in Paramaxis, sent back and
opened there beside the original. Record what was recognised, moved or lost, who checked and the
date, as evidence for the Quality Management System.

## Not included

- Native railings: few would match, and converting them would visibly change someone else's model.
- Fittings as elements of their own.
- Editing or scheduling received properties, or making them project parameters.
- Writing IFC2x3 or IFC4.3.
- Restoring GlobalIds in projects imported before this. Import the IFC file again.
