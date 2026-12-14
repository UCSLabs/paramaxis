//! What projects start with, and families that come with the program.

use std::fmt;

use crate::{
    BuiltIn, Category, Design, Document, Layer, LayerFunction, Result, Schedule, Transaction,
    Value, WallStructure,
};

/// What a new project starts with: two levels with nothing on them, and the
/// usual schedules.
pub fn empty() -> Result<Document> {
    let mut doc = Document::new();
    doc.transact("Create project", |t| {
        t.create_level(None, 0.0)?;
        t.create_level(None, 3000.0)?;
        furnish(t)
    })?;
    doc.clear_history();
    Ok(doc)
}

/// Adds what any new project has to work with.
pub fn furnish(t: &mut Transaction<'_>) -> Result<()> {
    load_families(t, Category::Doors)?;
    load_families(t, Category::Windows)?;
    t.add_curtain_type()?;
    add_tiled_ceiling(t)?;
    t.add_stair_types()?;
    for category in [
        Category::Walls,
        Category::Doors,
        Category::Windows,
        Category::Rooms,
    ] {
        t.create_schedule(Schedule::standard(category))?;
    }
    Ok(())
}

/// A type of ceiling made of tiles in a grid.
fn add_tiled_ceiling(t: &mut Transaction<'_>) -> Result<()> {
    const NAME: &str = "Tiles 600 × 600 mm";
    let types = t.types_in(Category::Ceilings);
    let Some(plain) = types.first().copied() else {
        return Ok(());
    };
    if types.iter().any(|k| t.name(*k) == Ok(NAME)) {
        return Ok(());
    }
    let tile = match t
        .materials()
        .into_iter()
        .find(|m| t.name(*m) == Ok("Ceiling Tile"))
    {
        Some(tile) => tile,
        None => t.add_material("Ceiling Tile")?,
    };
    let layer = Layer {
        material: Some(tile),
        ..Layer::new(LayerFunction::Finish, 20.0)
    };
    let tiled = t.duplicate_type(plain, NAME)?;
    t.set_structure(tiled, WallStructure::new(vec![], vec![layer], vec![])?)
}

/// Loads every standard door or window family that is missing, in common sizes.
pub fn load_families(t: &mut Transaction<'_>, category: Category) -> Result<()> {
    missing(t, category)
        .into_iter()
        .try_for_each(|design| load_family(t, design))
}

/// Designs that no family in the project has.
pub fn missing(doc: &Document, category: Category) -> Vec<Design> {
    let types = doc.types_in(category).into_iter();
    let loaded: Vec<_> = types
        .filter_map(|t| doc.design_of(doc.family_of(t).ok()?))
        .collect();
    let designs = Design::ALL.into_iter();
    designs
        .filter(|d| d.category() == category && !loaded.contains(d))
        .collect()
}

fn load_family(t: &mut Transaction<'_>, design: Design) -> Result<()> {
    let sizes: &[(f64, f64)] = match design {
        Design::SingleDoor => &[(726.0, 2040.0), (826.0, 2040.0), (926.0, 2040.0)],
        Design::GlazedDoor => &[(826.0, 2040.0), (926.0, 2040.0)],
        Design::PocketDoor => &[(726.0, 2040.0), (826.0, 2040.0)],
        Design::DoubleDoor => &[(1250.0, 2040.0), (1650.0, 2040.0)],
        Design::GlazedDoubleDoor => &[(1500.0, 2100.0), (1800.0, 2100.0)],
        Design::SlidingDoor => &[(1800.0, 2100.0), (2400.0, 2100.0)],
        Design::FoldingDoor => &[(2400.0, 2100.0), (3000.0, 2100.0), (4000.0, 2100.0)],
        Design::GarageDoor => &[(2134.0, 2134.0), (2438.0, 2134.0), (4267.0, 2134.0)],
        Design::Doorway => &[(926.0, 2100.0), (1200.0, 2100.0)],
        Design::FixedWindow => &[(600.0, 1200.0), (1200.0, 1200.0), (1800.0, 1200.0)],
        Design::CasementWindow => &[(600.0, 900.0), (600.0, 1200.0)],
        Design::DoubleCasementWindow => &[(1200.0, 1050.0), (1200.0, 1200.0)],
        Design::TopHungWindow => &[(600.0, 600.0), (900.0, 600.0)],
        Design::SashWindow => &[(900.0, 1500.0), (1100.0, 1700.0)],
        Design::SlidingWindow => &[(1200.0, 1200.0), (1800.0, 1200.0)],
    };
    let family = t.load_design(design.name(), design)?;
    for (width, height) in sizes {
        let kind = t.create_type(family, &format!("{width} × {height} mm"))?;
        t.set_parameter(kind, BuiltIn::Width, Value::Length(*width))?;
        t.set_parameter(kind, BuiltIn::Height, Value::Length(*height))?;
    }
    Ok(())
}

/// A family by its name and the text of its file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub name: &'static str,
    pub file: &'static str,
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

macro_rules! library {
    ($(#[$about:meta])* $list:ident: $($name:literal, $file:literal;)*) => {
        $(#[$about])*
        pub const $list: &[Entry] = &[$(Entry {
            name: $name,
            file: include_str!(concat!("../families/", $file, ".json")),
        }),*];
    };
}

library! {
    /// Things to draw on details, seen from the side or from above.
    DETAILS:
    "Brick", "detail-brick";
    "Block", "detail-block";
    "Cut Timber", "detail-timber";
    "Board", "detail-board";
    "Steel Angle", "detail-angle";
    "Steel I Section", "detail-beam";
    "Bolt", "detail-bolt";
    "Break Line", "detail-break";
}

library! {
    /// Symbols for drawings, as large on paper at any scale.
    SYMBOLS:
    "North Point", "symbol-north";
    "Fall Arrow", "symbol-fall";
    "Centre Line", "symbol-centre";
    "Letter in a Circle", "symbol-circle";
    "Letter in a Triangle", "symbol-triangle";
    "Detail Number", "symbol-detail";
}

library! {
    LIBRARY:
    "Desk", "desk";
    "Office Chair", "chair";
    "Round Table", "round-table";
    "Bed", "bed";
    "Sofa", "sofa";
    "Base Cabinet", "base-cabinet";
    "Wardrobe", "wardrobe";
    "Toilet", "toilet";
    "Basin", "basin";
    "Square Column", "square-column";
    "Round Column", "round-column";
    "Ceiling Diffuser", "air-terminal";
    "Air Handling Unit", "air-handler";
    "Boiler", "boiler";
    "Radiator", "radiator";
    "Hot Water Cylinder", "cylinder";
    "Sprinkler", "sprinkler";
    "Distribution Board", "distribution-board";
    "Socket Outlet", "socket";
    "Light Switch", "switch";
    "Downlight", "downlight";
    "Linear Light", "linear-light";
    "Tree", "tree";
    "Parking Space", "parking-space";
    "Garden Bench", "bench";
}
