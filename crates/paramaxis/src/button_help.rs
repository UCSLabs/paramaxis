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
}
