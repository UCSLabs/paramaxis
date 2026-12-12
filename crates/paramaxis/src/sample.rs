//! Starting models: an empty project, and a building big enough to show up
//! performance problems.

pub use paramaxis_core::starter::{empty, furnish, load_families, missing};
use paramaxis_core::{
    Category, Document, Line2, Point2, Result, Schedule, WallExtent, WallPlacement,
};

/// Twenty floors make 10,240 walls.
pub const FLOORS: usize = 20;
const COLUMNS: usize = 20;
const ROWS: usize = 12;
const ROOM: f64 = 4000.0;
const STOREY: f64 = 3200.0;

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
