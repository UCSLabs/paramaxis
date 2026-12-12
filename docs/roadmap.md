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
8. Updating only what an edit changes, so large models stay quick
9. Sketch mode, floors, ceilings and flat roofs; Tab to reach what overlaps (4.2, 10.3, 9.1)
10. Elevations and sections; drawing grids and levels (9.1 Datum, 9.11)
11. Sloping roofs with hips, valleys and gables; walls attached to them (9.1)

## Next

12. Context menu and category filter (4.9, 14)
13. Plain wall openings, and more door and window families (9.1)
14. Shafts and ceiling plans (9.1)
15. Remaining draw shapes, including curved walls (10.5)
16. Rooms and areas (9.1)
17. Schedules with fields, filters and grouping (15.5, 15.14)
18. Dimensions, tags and text (9.7)
19. View properties, visibility overrides, filters and templates (2.5, 15.3, 15.11–15.13)
20. Sheets, title blocks, printing and PDF (9.11, 15.9, 15.28)
21. Family editor (16)
22. Stairs, ramps, railings and curtain walls (9.1)
23. IFC and DWG exchange (6)
24. MCP server over the transaction layer
25. Phases, design options, groups and assemblies (2.6, 2.7, 2.10)
26. Structure, concrete and steel (9.2–9.4)
27. Building services (9.5)
28. Site, analysis and worksharing (9.8–9.10)

Cloud features are excluded, as in the spec (21).

## Known gaps in finished slices

- Wall joins are automatic. There is no way yet to choose butt or square ends,
  or to stop two walls joining, and walls that cross mid-length simply overlap.
- Doors and windows come in one design each, with a fixed frame. Their sizes are
  editable, but nothing else about them is until the family editor exists.
- The schedule lists walls only.
- Floors picked from walls do not follow them when they move. There are
  no ceiling plans to see ceilings in.
- Roofs are by footprint only: no extruded roofs, slope arrows, soffits, fascias
  or gutters. Their eaves are cut upright, and an attached wall meets the roof at
  the height of the wall's middle rather than following it across its thickness.
- Compound wall types have no layer editor, though the core supports them.
- Elevations always show the whole building from one of four sides, and only
  levels can be edited in them. There are no callouts, and sections cannot jog.
- Grids are straight, and their bubbles cannot be moved or hidden.
- Array, Scale, Pin and Split with Gap are not built, and Offset has no graphical mode.
- Moving a wall along its own length leaves its joined neighbours behind.
- Walls cannot be slanted, hosted on other walls, or curved.
- Global parameters hold values but do not drive geometry.
- Formulas lack `size_lookup`, and there are no discipline-specific units.
