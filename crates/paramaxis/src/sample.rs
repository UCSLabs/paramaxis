//! Starting models: an empty project, and a building big enough to show up
//! performance problems.

use paramaxis_core::{
    BuiltIn, Category, Document, ElementId, Line2, Point2, Result, Schedule, Transaction, Value,
    WallExtent, WallPlacement,
};

/// Twenty floors make 10,240 walls.
pub const FLOORS: usize = 20;
const COLUMNS: usize = 20;
const ROWS: usize = 12;
const ROOM: f64 = 4000.0;
const STOREY: f64 = 3200.0;

/// What a new project starts with: two levels with nothing on them, and the
/// usual schedules.
pub fn empty() -> Result<Document> {
    let mut doc = Document::new();
    doc.transact("Create project", |t| {
        t.create_level(None, 0.0)?;
        t.create_level(None, 3000.0)?;
        load_family(t, Category::Doors)?;
        load_family(t, Category::Windows)?;
        for category in [
            Category::Walls,
            Category::Doors,
            Category::Windows,
            Category::Rooms,
        ] {
            t.create_schedule(Schedule::standard(category))?;
        }
        Ok(())
    })?;
    doc.clear_history();
    Ok(doc)
}

/// Loads the standard door or window family, in common sizes.
pub fn load_family(t: &mut Transaction<'_>, category: Category) -> Result<ElementId> {
    let (name, sizes): (_, &[(f64, f64)]) = match category {
        Category::Doors => (
            "Single Door",
            &[(726.0, 2040.0), (826.0, 2040.0), (926.0, 2040.0)],
        ),
        _ => (
            "Fixed Window",
            &[(600.0, 1200.0), (1200.0, 1200.0), (1800.0, 1200.0)],
        ),
    };
    let family = t.load_family(name, category)?;
    for (width, height) in sizes {
        let kind = t.create_type(family, &format!("{width} × {height} mm"))?;
        t.set_parameter(kind, BuiltIn::Width, Value::Length(*width))?;
        t.set_parameter(kind, BuiltIn::Height, Value::Length(*height))?;
    }
    Ok(family)
}

/// A building of 4 m rooms, with 512 walls on each floor.
pub fn floors(count: usize) -> Result<Document> {
    let mut doc = Document::new();
    let basic = doc.default_wall_type();
    doc.transact("Create sample building", |t| {
        let levels = (0..=count)
            .map(|i| t.create_level(None, i as f64 * STOREY))
            .collect::<Result<Vec<_>>>()?;
        let at = |x: usize, y: usize| Point2::new(x as f64 * ROOM, y as f64 * ROOM);
        let across =
            (0..=ROWS).flat_map(|y| (0..COLUMNS).map(move |x| Line2::new(at(x, y), at(x + 1, y))));
        let along =
            (0..=COLUMNS).flat_map(|x| (0..ROWS).map(move |y| Line2::new(at(x, y), at(x, y + 1))));
        let lines: Vec<_> = across.chain(along).collect();
        for pair in levels.windows(2) {
            for &line in &lines {
                let up = WallExtent::UpToLevel(pair[1]);
                t.create_wall(&WallPlacement::new(basic, pair[0], line, up))?;
            }
        }
        t.create_schedule(Schedule::standard(Category::Walls))
    })?;
    doc.clear_history();
    Ok(doc)
}
