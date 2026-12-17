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

/// A small house to look round and change: two rooms, a door, windows, a
/// floor and a roof on ground with a path to the door, and its plan on a
/// sheet with the doors scheduled beside it.
pub fn house() -> Result<Document> {
    use crate::{
        Boundary, Line2, OpeningPlacement, PaperSize, Placed, Point2, Sheet, ViewKind, Viewport,
        WallExtent, WallPlacement,
    };
    let at = Point2::new;
    let mut doc = Document::new();
    doc.transact("Create the starter house", |t| {
        let ground = t.create_level(None, 0.0)?;
        let upper = t.create_level(None, 3000.0)?;
        furnish(t)?;
        t.add_usual_materials()?;
        let material = |t: &Transaction<'_>, name: &str| {
            t.materials().into_iter().find(|m| t.name(*m) == Ok(name))
        };
        let layer = |t: &Transaction<'_>, function, width, name: &str| Layer {
            material: material(t, name),
            ..Layer::new(function, width)
        };

        // Brick outside, block inside and plaster on the room side.
        let inner = t.default_wall_type();
        let outer = t.duplicate_type(inner, "Brick and block 300mm")?;
        let structure = WallStructure::new(
            vec![layer(t, LayerFunction::Finish, 102.0, "Facing Brick")],
            vec![layer(t, LayerFunction::Structure, 185.0, "Concrete Block")],
            vec![layer(t, LayerFunction::Finish, 13.0, "Plaster")],
        )?;
        t.set_structure(outer, structure)?;
        let corners = [
            at(0.0, 0.0),
            at(0.0, 7000.0),
            at(10_000.0, 7000.0),
            at(10_000.0, 0.0),
        ];
        let up = WallExtent::UpToLevel(upper);
        let mut walls = vec![];
        for i in 0..4 {
            let line = Line2::new(corners[i], corners[(i + 1) % 4]);
            walls.push(t.create_wall(&WallPlacement::new(outer, ground, line, up))?);
        }
        let middle = Line2::new(at(6000.0, 0.0), at(6000.0, 7000.0));
        let partition = t.create_wall(&WallPlacement::new(inner, ground, middle, up))?;

        let kind = |t: &Transaction<'_>, category, family: &str| {
            let mut all = t.types_in(category).into_iter();
            all.find(|k| {
                let named = t.family_of(*k).and_then(|f| t.name(f).map(str::to_owned));
                named.is_ok_and(|n| n.contains(family))
            })
        };
        let door =
            kind(t, Category::Doors, "Single").or(t.types_in(Category::Doors).first().copied());
        let window = kind(t, Category::Windows, "Casement")
            .or(t.types_in(Category::Windows).first().copied());
        let (west, north, east, south) = (walls[0], walls[1], walls[2], walls[3]);
        let mut openings = vec![];
        if let Some(door) = door {
            // Along the south wall from its east end, and halfway along the middle one.
            openings.extend([(door, south, 7000.0, 0.0), (door, partition, 3500.0, 0.0)]);
        }
        if let Some(window) = window {
            openings.extend([
                (window, south, 2000.0, 900.0),
                (window, south, 5200.0, 900.0),
                (window, north, 2500.0, 900.0),
                (window, north, 7500.0, 900.0),
                (window, west, 3500.0, 900.0),
                (window, east, 3500.0, 900.0),
            ]);
        }
        for (type_id, host, along, sill) in openings {
            t.place_opening(&OpeningPlacement {
                type_id,
                host,
                level: ground,
                along,
                sill,
                opens_out: false,
                hinge_far: false,
            })?;
        }

        if let Some(floor) = t.types_in(Category::Floors).first().copied() {
            t.create_slab(floor, ground, 0.0, vec![corners.to_vec()])?;
        }
        if let Some(roof) = t.types_in(Category::Roofs).first().copied() {
            let eaves = [
                (-400.0, -400.0),
                (-400.0, 7400.0),
                (10_400.0, 7400.0),
                (10_400.0, -400.0),
            ];
            // Sloping to the front and back, with gables at the ends.
            let pitch = Some(35_f64.to_radians());
            let boundary = Boundary {
                loops: vec![eaves.map(|(x, y)| at(x, y)).to_vec()],
                slopes: vec![vec![None, pitch, None, pitch]],
                bulges: vec![],
                profile: None,
            };
            t.create_slab(roof, upper, 0.0, boundary)?;
        }
        for (place, name) in [
            (at(3000.0, 3500.0), "Living"),
            (at(8000.0, 3500.0), "Kitchen"),
        ] {
            let room = t.create_room(ground, place)?;
            t.set_parameter(room, BuiltIn::Name, Value::Text(name.into()))?;
        }

        // Ground that rises gently to the back, with a path to the door.
        let land = [
            (-10_000.0, -12_000.0),
            (20_000.0, -12_000.0),
            (20_000.0, 17_000.0),
            (-10_000.0, 17_000.0),
        ];
        let land = land.map(|(x, y)| at(x, y)).to_vec();
        let heights = vec![
            (at(-10_000.0, -12_000.0), -600.0),
            (at(20_000.0, -12_000.0), -600.0),
            (at(20_000.0, 17_000.0), 400.0),
            (at(-10_000.0, 17_000.0), 400.0),
            (at(0.0, 0.0), -150.0),
            (at(10_000.0, 0.0), -150.0),
            (at(10_000.0, 7000.0), -150.0),
            (at(0.0, 7000.0), -150.0),
        ];
        let terrain = t.create_terrain(ground, land, heights)?;
        let gravel = match material(t, "Gravel") {
            Some(gravel) => gravel,
            None => t.add_material("Gravel")?,
        };
        let mut look = t.material(gravel)?.clone();
        look.coat.color = crate::Color {
            r: 150,
            g: 145,
            b: 135,
        };
        t.set_material(gravel, look)?;
        let path = [
            (2400.0, -11_000.0),
            (3600.0, -11_000.0),
            (3600.0, -300.0),
            (2400.0, -300.0),
        ];
        t.create_ground_area(terrain, path.map(|(x, y)| at(x, y)).to_vec(), Some(gravel))?;

        let plan = t.view_of(ViewKind::FloorPlan { level: ground });
        if let Some(plan) = plan {
            // The house and the start of its path, not all of the ground.
            t.set_crop(plan, Some([at(-3000.0, -4000.0), at(13_000.0, 10_000.0)]))?;
            t.hide_crop(plan, true)?;
        }
        let doors = t
            .schedules()
            .into_iter()
            .find(|id| t.schedule(*id).is_ok_and(|s| s.category == Category::Doors));
        let mut viewports: Vec<_> = plan
            .map(|plan| Viewport {
                view: Placed::Plan(plan),
                at: at(170.0, 160.0),
                scale: 100,
                part: None,
            })
            .into_iter()
            .collect();
        viewports.extend(doors.map(|doors| Viewport {
            view: Placed::Schedule(doors),
            at: at(300.0, 250.0),
            scale: 1,
            part: None,
        }));
        t.create_sheet(Sheet {
            number: "A101".into(),
            name: "Ground floor plan".into(),
            size: PaperSize::A3,
            viewports,
            ..Sheet::default()
        })?;
        Ok(())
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
