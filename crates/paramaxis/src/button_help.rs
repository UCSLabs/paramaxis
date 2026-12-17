//! A sentence on what each of the usual buttons does, shown with its name
//! when the pointer rests on it.

/// Names on buttons, and what each does.
const SAYS: &[(&str, &str)] = &[
    (
        "Modify",
        "Stops what is being drawn, so that clicks select things.",
    ),
    (
        "Wall",
        "Draws walls from corner to corner. Space flips which side they go on.",
    ),
    ("Door", "Puts a door in a wall where you click."),
    ("Window", "Puts a window in a wall where you click."),
    (
        "Component",
        "Places something from a loaded family, such as furniture or fittings.",
    ),
    (
        "Column",
        "Places a structural column, from one level up to another.",
    ),
    (
        "Floor",
        "Sketches the edge of a floor, or picks the walls it goes to.",
    ),
    (
        "Roof",
        "Sketches the edge of a roof, saying which sides slope.",
    ),
    (
        "Ceiling",
        "Sketches a ceiling, or fills a room with one at a click.",
    ),
    ("Soffit", "Sketches the underside of the eaves."),
    (
        "Extruded roof",
        "Draws the shape of a roof from the side and runs it along.",
    ),
    (
        "Curtain",
        "Changes the grid of a curtain wall in an elevation that looks at it.",
    ),
    ("Stair", "Draws a stair run by run, from its foot."),
    ("Ramp", "Draws a ramp run by run, from its foot."),
    (
        "Railing",
        "Draws a railing from corner to corner; press Enter to finish.",
    ),
    (
        "Opening",
        "Cuts an opening in a wall, in an elevation or a section.",
    ),
    (
        "Shaft",
        "Sketches a hole through every floor, ceiling and roof between two heights.",
    ),
    ("In a slab", "Cuts a hole in one floor, ceiling or roof."),
    (
        "Dormer",
        "Cuts the opening for a dormer out of the roof under it.",
    ),
    (
        "Model line",
        "Draws lines that are part of the building and show in every view.",
    ),
    ("Model text", "Places solid lettering that shows in 3D."),
    (
        "Room or area",
        "Puts a room where you click, inside the walls round it.",
    ),
    (
        "Fill every space",
        "Puts a room in every space enclosed by walls on the level.",
    ),
    (
        "Boundary line",
        "Draws a line that divides rooms where there is no wall.",
    ),
    (
        "Measuring…",
        "Says how areas are measured: to wall faces, middles or cores.",
    ),
    ("Level", "Draws a level, in an elevation or a section."),
    ("Grid", "Draws a grid line, which gets the next name."),
    (
        "Ref plane",
        "Draws a reference plane to line things up with.",
    ),
    ("Set…", "Chooses the plane that model lines are drawn on."),
    ("Show", "Shows or hides the work plane."),
    (
        "Viewer",
        "Opens a view that looks straight at the work plane.",
    ),
    ("Beam", "Draws a beam between two points, or along grids."),
    ("Brace", "Draws a diagonal brace between two heights."),
    ("Beam system", "Fills a bay with evenly spaced beams."),
    ("Footing", "Places a pad footing, or one under a wall."),
    ("Truss", "Draws a truss between two points."),
    ("Rebar", "Lays bars in a slab or wall."),
    ("Duct", "Draws a rectangular duct, from point to point."),
    ("Round duct", "Draws a round duct, from point to point."),
    ("Pipe", "Draws a pipe, from point to point."),
    ("Cable tray", "Draws a cable tray, from point to point."),
    ("Conduit", "Draws a conduit, from point to point."),
    (
        "Equipment",
        "Places a piece of mechanical or electrical equipment.",
    ),
    (
        "Circuit",
        "Puts what is selected on a circuit from a panel.",
    ),
    (
        "Dimension",
        "Measures between walls, grids and other things, in a chain.",
    ),
    (
        "Aligned dimension",
        "Measures between walls, grids and other things, in a chain.",
    ),
    ("Angle", "Measures the angle between two walls or grids."),
    ("Radius", "Measures the radius of an arc."),
    ("Diameter", "Measures across an arc or a circle."),
    ("Arc length", "Measures along an arc."),
    ("Spot height", "Writes the height of a point."),
    (
        "Spot coordinates",
        "Writes how far east and north a point is.",
    ),
    (
        "Spot slope",
        "Writes the slope of a floor or roof at a point.",
    ),
    (
        "Text",
        "Writes a note, with a line to what it is about if you like.",
    ),
    (
        "Tag",
        "Tags the thing you click with its name, number or mark.",
    ),
    (
        "Tag all…",
        "Tags everything of some kinds in the view that has no tag yet.",
    ),
    ("Tag room", "Tags rooms with their name, number and area."),
    ("Material tag", "Tags the material of the layer you click."),
    ("Keynote", "Writes the keynote of what you click."),
    ("Detail line", "Draws lines that belong to this view alone."),
    (
        "Hatched region",
        "Fills an outline with a pattern, in this view alone.",
    ),
    (
        "Masking region",
        "Hides what is under an outline, in this view alone.",
    ),
    (
        "Detail item",
        "Places a drawn detail, such as a brick or a bolt, in this view.",
    ),
    (
        "Revision cloud",
        "Draws a cloud round what has changed, for a revision.",
    ),
    (
        "Section",
        "Draws a section line; open it to see the building cut there.",
    ),
    (
        "Elevation",
        "Places an elevation mark looking at what you point to.",
    ),
    (
        "Callout",
        "Draws a box round part of a view to show it larger.",
    ),
    (
        "Camera",
        "Makes a 3D view from where you stand, looking at what you click.",
    ),
    ("Walkthrough", "Draws a path that a camera goes along."),
    (
        "Drafting view",
        "Makes a view for drawing on, with nothing of the building in it.",
    ),
    (
        "Legend",
        "Makes a view that shows what the types of things look like.",
    ),
    ("New sheet", "Makes a sheet to put views on for printing."),
    (
        "Scope box",
        "Draws a box that views and grids can be kept within.",
    ),
    (
        "Matchline",
        "Draws where one part of a plan carries on in another.",
    ),
    ("Move", "Moves what is selected, from one point to another."),
    (
        "Copy",
        "Copies what is selected, from one point to another.",
    ),
    ("Rotate", "Turns what is selected about a point."),
    ("Mirror", "Mirrors what is selected about a line you pick."),
    (
        "Mirror line",
        "Mirrors what is selected about a line you draw.",
    ),
    ("Array", "Makes a row of copies, evenly spaced."),
    ("Scale", "Makes what is selected larger or smaller."),
    (
        "Align",
        "Lines one thing up with another: click the line to keep, then what moves.",
    ),
    (
        "Offset",
        "Makes a copy of a wall or line a distance to one side.",
    ),
    ("Trim", "Makes two walls or lines meet at a corner."),
    (
        "Trim many",
        "Trims several walls or lines to one you pick first.",
    ),
    ("Split", "Divides a wall or line in two where you click."),
    ("Fillet", "Rounds the corner between two walls or lines."),
    (
        "Pin",
        "Stops what is selected from being moved by accident.",
    ),
    ("Delete", "Deletes what is selected."),
    (
        "Group",
        "Makes a group of what is selected, which can be copied as one.",
    ),
    ("Ungroup", "Turns a group back into the things in it."),
    (
        "Create similar",
        "Starts drawing another of what is selected.",
    ),
    ("Hide in view", "Hides what is selected in this view alone."),
    (
        "Visibility…",
        "Chooses which categories this view shows, and how.",
    ),
    (
        "Visibility",
        "Chooses which categories this view shows, and how.",
    ),
    ("Shadows", "Shows the shadows of the sun in this view."),
    ("Sun settings…", "Sets the date, time and place of the sun."),
    ("Sun path", "Draws where the sun goes that day."),
    ("Zoom to fit", "Fits all of the view in its pane."),
    ("Undo", "Takes back the last change."),
    ("Redo", "Puts back what was taken back."),
    ("Save", "Saves the project."),
    ("Open", "Opens a project."),
    ("New", "Starts a new project."),
    (
        "Materials…",
        "Lists the project's materials and what each looks like.",
    ),
    (
        "Object styles…",
        "Sets how each category is drawn: its pens, colours and patterns.",
    ),
    (
        "Line weights…",
        "Sets how thick each pen draws, at each scale.",
    ),
    (
        "Line patterns…",
        "Sets the dashes and dots of the line patterns.",
    ),
    (
        "Phases…",
        "Lists the phases of the project and how each is shown.",
    ),
    ("Purge…", "Takes out types and the like that nothing uses."),
    (
        "Project parameters…",
        "Adds values of your own to things of some categories.",
    ),
    (
        "Global parameters…",
        "Keeps values that dimensions and formulas can use.",
    ),
    ("Clashes…", "Finds things that run into each other."),
    (
        "Energy model…",
        "Works out how much heat the building loses and gains.",
    ),
    ("Help", "Opens the help."),
    ("3D", "Opens the usual 3D view of the whole model."),
    ("3D view", "Opens the usual 3D view of the whole model."),
    (
        "Arrange tags",
        "Moves tags apart so none overlap: those selected, or else all in the view.",
    ),
    (
        "Assembly",
        "Gives what is selected a plan and a sheet of its own, as one assembly.",
    ),
    (
        "Assistant",
        "Lets an AI assistant see and change the open project while you watch.",
    ),
    (
        "Attach top",
        "Makes the tops of the selected walls follow a roof, floor or ceiling you click.",
    ),
    (
        "Beams on grids",
        "Puts a beam along each selected grid line, between where it meets others.",
    ),
    (
        "Close hidden views",
        "Closes every view but those that are showing.",
    ),
    (
        "Colour schemes…",
        "Colours rooms or areas by a parameter, with a key to say what each colour means.",
    ),
    (
        "Column schedule…",
        "Draws each structural column as a bar against the levels, under its grid crossing.",
    ),
    (
        "Columns at grids",
        "Puts a column where each pair of selected grid lines cross.",
    ),
    (
        "Connections",
        "Joins the selected steel or concrete where its members meet.",
    ),
    (
        "Coordinates…",
        "Sets where the survey has a point, the height of 0 and which way is true north.",
    ),
    (
        "Copy to clipboard",
        "Copies what is selected, to paste here or in another window of Paramaxis.",
    ),
    (
        "Corner",
        "Trims or extends two walls or lines you click until they meet at a corner.",
    ),
    (
        "Create parts",
        "Splits the selected walls, floors or roofs into a part for each layer.",
    ),
    (
        "Crop to a shape",
        "Crops the view to an outline you draw, rather than a rectangle.",
    ),
    (
        "Crop view",
        "Shows only what is inside the view's crop, or everything again.",
    ),
    ("Cut", "Takes what is selected away and keeps it to paste."),
    (
        "Cut a section",
        "Draws a section line, which makes a view looking across it.",
    ),
    (
        "Cut and fill",
        "Compares two surfaces of ground and says how much is dug out and filled.",
    ),
    (
        "DWG/DXF setups…",
        "Sets the layers, colours and lines that drawings get in DWG and DXF files.",
    ),
    ("Dark theme", "Switches between light and dark windows."),
    (
        "Demolish",
        "Marks what is selected as taken down in the phase of the view.",
    ),
    (
        "Design options…",
        "Keeps other versions of part of the design, one of them chosen at a time.",
    ),
    (
        "Detach top",
        "Lets the tops of the selected walls go back to their own height.",
    ),
    (
        "Detail levels…",
        "Sets which scales show coarse, medium or fine detail.",
    ),
    (
        "Disassemble",
        "Breaks up the assemblies that the selected things belong to.",
    ),
    (
        "Distances and bearings…",
        "Lists or types the sides of the selected property line.",
    ),
    (
        "Divide parts",
        "Draws lines that split the selected parts into smaller ones.",
    ),
    (
        "Edit family",
        "Opens the family of what is selected in the family editor.",
    ),
    (
        "Edit text…",
        "Changes what the selected writing says, and how it looks.",
    ),
    (
        "Exclude parts",
        "Leaves the selected parts out, as if they had not been built.",
    ),
    (
        "Export IFC…",
        "Saves the model as an IFC file for other programs.",
    ),
    (
        "Filter what is selected",
        "Keeps only some categories of what is selected.",
    ),
    ("Filter…", "Keeps only some categories of what is selected."),
    (
        "Find/Replace",
        "Looks for words in notes, in what is selected, this view or the whole project.",
    ),
    (
        "Flip",
        "Turns the selected thing the other way round, or has a stair start where it ended.",
    ),
    (
        "Floors from mass",
        "Makes a floor on each level that the selected mass crosses.",
    ),
    (
        "Flow and pressure…",
        "Adds up what terminals take and finds the worst way back to the plant.",
    ),
    (
        "Ground",
        "Draws the surface of the ground from points with heights.",
    ),
    (
        "Ground area",
        "Draws an outline on the ground, for a path, lawn or paving.",
    ),
    (
        "Ground from survey…",
        "Makes ground from a file of surveyed points.",
    ),
    (
        "Halftone / Underlay…",
        "Sets how light faded things and underlays are drawn.",
    ),
    ("History", "Lists every change, to go back to any of them."),
    (
        "Import CAD…",
        "Puts a DWG or DXF drawing on the level of the plan in front, to draw over.",
    ),
    (
        "Insulation",
        "Draws a band of insulation between two clicks, as wide as you type.",
    ),
    (
        "Keyboard shortcuts…",
        "Lists the letters typed for each command, and lets you change them.",
    ),
    (
        "Label contours",
        "Draws a line across ground; each contour it crosses says its height.",
    ),
    (
        "Layers…",
        "Changes the layers of the selected type, their materials and thicknesses.",
    ),
    (
        "Legend component",
        "Shows a type on a legend without building one.",
    ),
    ("Light or dark", "Switches between light and dark windows."),
    (
        "Linework",
        "Changes how single edges look in this view, by clicking them.",
    ),
    (
        "Links…",
        "Brings in other projects to see and check against, and keeps them up to date.",
    ),
    (
        "Load group…",
        "Brings in a group saved from another project.",
    ),
    (
        "Mass",
        "Draws a block that stands for a building, to make floors, walls and roofs from.",
    ),
    (
        "Match type",
        "Gives what you click next the type of the first thing you click.",
    ),
    (
        "Measure",
        "Measures between two clicks, without drawing anything.",
    ),
    ("Merge parts", "Joins the selected parts back into one."),
    (
        "North arrow",
        "Places a north arrow, which points to true north.",
    ),
    (
        "Panel schedule",
        "Lists what each electrical board feeds, circuit by circuit.",
    ),
    (
        "Panels…",
        "Lists what each electrical board feeds and how much it takes.",
    ),
    ("Paste", "Puts what was copied where you click."),
    (
        "Paste in place",
        "Puts what was copied where it was, in this view.",
    ),
    (
        "Paste on levels…",
        "Puts what was copied in the same place on the levels you choose.",
    ),
    (
        "Path of travel",
        "Finds the shortest walk between two clicks, round walls and furniture.",
    ),
    (
        "Patterns…",
        "Makes and changes the patterns that fill cut and surface faces.",
    ),
    (
        "Project Browser",
        "Shows or hides the list of views, sheets, schedules and families.",
    ),
    (
        "Project standards…",
        "Copies types, styles and settings from another open project.",
    ),
    (
        "Properties",
        "Shows or hides what can be changed about the selection or the view.",
    ),
    (
        "Property line",
        "Draws the edge of the site, or types it as distances and bearings.",
    ),
    (
        "Redraw",
        "Draws the selected stair again from its first run.",
    ),
    (
        "Reset profile",
        "Gives the selected wall back its plain rectangular outline.",
    ),
    ("Restore parts", "Puts back the parts that were left out."),
    (
        "Reveal what is hidden",
        "Shows hidden things in another colour, to bring some back.",
    ),
    (
        "Revisions…",
        "Lists the revisions of the project and which sheets have them.",
    ),
    (
        "Save group…",
        "Saves the selected group to a file, to load in another project.",
    ),
    (
        "Scale bar",
        "Places a scale bar that goes with the scale of the view.",
    ),
    (
        "Section box",
        "Cuts the 3D view down to a box, with the cut faces filled in.",
    ),
    (
        "Section box size…",
        "Types the size, height and turn of the 3D view's section box.",
    ),
    (
        "Select connected",
        "Adds everything joined to the selected pipes, ducts or wiring.",
    ),
    (
        "Services…",
        "Lists runs that lead nowhere and devices with no circuit.",
    ),
    (
        "Show hidden elements again",
        "Brings back everything hidden in this view.",
    ),
    ("Side by side", "Shows the open views next to each other."),
    (
        "Site component",
        "Places a tree, car or other thing on the site.",
    ),
    (
        "Sort browser…",
        "Filters the Project Browser, puts views in folders and sorts them.",
    ),
    (
        "Span or way up",
        "Writes UP or DN on a stair, or shows which way a floor spans.",
    ),
    (
        "Spelling",
        "Checks the spelling of the writing in the view.",
    ),
    (
        "Structure…",
        "Works out the forces in the structure from the loads put on it.",
    ),
    ("Symbol", "Places a symbol of your own."),
    ("Tab views", "Puts all the open views in one pane, as tabs."),
    (
        "Tag by category",
        "Tags everything of the categories you choose in the view at once.",
    ),
    (
        "Tile views",
        "Shows all the open views at once, side by side and one above another.",
    ),
    (
        "Tread numbers",
        "Numbers the steps of a stair you click, along one side.",
    ),
    (
        "View reference",
        "Writes where a drawing goes on, as in See 2 / A102.",
    ),
    (
        "View templates…",
        "Keeps settings for views, to give several views the same ones.",
    ),
    ("View to DWG…", "Saves the view in front as a DWG file."),
    ("View to DXF…", "Saves the view in front as a DXF file."),
    (
        "Views from file…",
        "Brings in drafting views, legends and schedules from another project.",
    ),
    ("Wall footings", "Puts a footing under each selected wall."),
    (
        "Wall joins",
        "Chooses how walls meet at a corner you click: mitred, butted or squared off.",
    ),
    ("Walls", "Makes walls on the faces of the selected mass."),
    (
        "What views show…",
        "Sets which categories each view shows, and how.",
    ),
    (
        "Worksharing…",
        "Makes the saved file the central one and starts your own copy beside it.",
    ),
    ("Write text", "Writes a note where you click."),
    (
        "From bearings…",
        "Draws a property line from distances and bearings that you type.",
    ),
    (
        "Heating and cooling…",
        "Works out how much heating and cooling each room needs.",
    ),
];

/// What a button does, by the name on it, if there is anything to add.
pub fn says(label: &str) -> Option<&'static str> {
    SAYS.iter()
        .find(|(name, _)| *name == label)
        .map(|(_, said)| *said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_about_a_button_there_is() {
        let source = include_str!("app.rs");
        for (name, said) in SAYS {
            assert!(source.contains(&format!("\"{name}\"")), "no button {name}");
            assert!(said.ends_with('.') && said.len() < 100, "{name}: {said}");
        }
        let mut names: Vec<_> = SAYS.iter().map(|(n, _)| n).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), SAYS.len(), "each once");
    }

    #[test]
    fn each_button_has_one() {
        let source = include_str!("app.rs");
        let source = source.split("#[cfg(test)]").next().unwrap();
        // Buttons are made from an icon and then a name.
        let (mut missing, mut found) = (vec![], 0);
        for (at, _) in source.match_indices("i::") {
            let rest = &source[at + 3..];
            let icon =
                rest.find(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'));
            let Some(icon) = icon.filter(|n| *n > 0) else {
                continue;
            };
            let Some(rest) = rest[icon..].strip_prefix(',') else {
                continue;
            };
            let Some(rest) = rest.trim_start().strip_prefix('"') else {
                continue;
            };
            let name = &rest[..rest.find('"').unwrap()];
            found += 1;
            if says(name).is_none() {
                missing.push(name);
            }
        }
        assert!(found > 200, "{found}");
        assert!(missing.is_empty(), "{missing:?}");
    }
}
