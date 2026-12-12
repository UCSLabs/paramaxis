# Roadmap

The target is the behaviour in the clean-room `SPEC.md`. Each slice is usable,
tested and committed before the next begins. Section numbers refer to the spec.

## Done

1. Core model: families, types, parameters, levels, straight walls, undo (2.1–2.3, 2.12)
2. UI foundation: 3D view, dockable palettes, properties, schedule (3, 11, 13)
3. Floor plans and the wall tool, with snapping (4.4, 4.5, 9.1, 10.1, 17.1)
4. Saving and opening, and the unsaved-changes prompt (6, M16)
5. Wall joins, in plan, 3D and quantities (9.14)
6. Multiple selection, and Modify tools: move, copy, rotate, mirror, offset, trim,
   split and align (4.2, 10.6)
7. Doors and windows, and editing types (9.1, 15.2)

## Next

8. Context menu, category filter, Tab to cycle through overlaps (4.2, 4.9, 14)
9. Elevations and sections; drawing levels and grids (9.1 Datum, 9.11)
10. Plain wall openings, and more door and window families (9.1)
11. Sketch mode, floors, ceilings and roofs (10.3, 9.1)
12. Remaining draw shapes, including curved walls (10.5)
13. Rooms and areas (9.1)
14. Schedules with fields, filters and grouping (15.5, 15.14)
15. Dimensions, tags and text (9.7)
16. View properties, visibility overrides, filters and templates (2.5, 15.3, 15.11–15.13)
17. Sheets, title blocks, printing and PDF (9.11, 15.9, 15.28)
18. Family editor (16)
19. Stairs, ramps, railings and curtain walls (9.1)
20. IFC and DWG exchange (6)
21. MCP server over the transaction layer
22. Phases, design options, groups and assemblies (2.6, 2.7, 2.10)
23. Structure, concrete and steel (9.2–9.4)
24. Building services (9.5)
25. Site, analysis and worksharing (9.8–9.10)

Cloud features are excluded, as in the spec (21).

## Known gaps in finished slices

- Wall joins are automatic. There is no way yet to choose butt or square ends,
  or to stop two walls joining, and walls that cross mid-length simply overlap.
- Doors and windows come in one design each, with a fixed frame. Their sizes are
  editable, but nothing else about them is until the family editor exists.
- The schedule lists walls only.
- Compound wall types have no layer editor, though the core supports them.
- Array, Scale, Pin and Split with Gap are not built, and Offset has no graphical mode.
- Moving a wall along its own length leaves its joined neighbours behind.
- Walls cannot be slanted, hosted on other walls, or curved.
- Global parameters hold values but do not drive geometry.
- Formulas lack `size_lookup`, and there are no discipline-specific units.
