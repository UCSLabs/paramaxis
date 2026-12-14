//! Starting models: an empty project, and a building big enough to show up
//! performance problems.

pub use paramaxis_core::starter::{empty, furnish, load_families, missing};
use paramaxis_core::{
    Category, Document, ElementId, Line2, OpeningPlacement, Placed, Point2, Result, Schedule,
    Sheet, Transaction, ViewKind, Viewport, WallExtent, WallPlacement,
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

/// The same building with all that a real one has: about 1,500 elements on each
/// floor, with its plan on a sheet.
pub fn building(count: usize) -> Result<Document> {
    let mut doc = floors(count)?;
    doc.transact("Fit out", |t| {
        load_families(t, Category::Doors)?;
        load_families(t, Category::Windows)?;
        let first = |t: &Transaction<'_>, c| t.types_in(c).first().copied();
        let [door, window, floor] =
            [Category::Doors, Category::Windows, Category::Floors].map(|c| first(t, c));
        let (Some(door), Some(window), Some(floor)) = (door, window, floor) else {
            return Ok(());
        };
        let desk = load(t, "Desk")?;
        let chair = load(t, "Office Chair")?;
        let levels = t.levels();
        let kinds = t.types_in(Category::Walls).into_iter();
        let walls: Vec<_> = kinds.flat_map(|k| t.instances_of(k)).collect();
        for host in walls {
            let line = t.wall_geometry(host)?.location_line;
            let level = t.level_of(host).expect("walls are on levels");
            let level_line = (line.start.y - line.end.y).abs() < 1.0;
            let is_outer = [0.0, ROWS as f64 * ROOM].contains(&line.start.y);
            let (type_id, sill) = match (level_line, is_outer) {
                (true, true) => (window, 900.0),
                (true, false) => (door, 0.0),
                _ => continue,
            };
            t.place_opening(&OpeningPlacement {
                type_id,
                host,
                level,
                along: ROOM / 2.0,
                sill,
                opens_out: false,
                hinge_far: false,
            })?;
        }
        let (x, y) = (COLUMNS as f64 * ROOM, ROWS as f64 * ROOM);
        let outline = [(0.0, 0.0), (x, 0.0), (x, y), (0.0, y)].map(|(x, y)| Point2::new(x, y));
        for (i, level) in levels.into_iter().take(count).enumerate() {
            t.create_slab(floor, level, 0.0, vec![outline.to_vec()])?;
            for room in 0..COLUMNS * ROWS {
                let x = (room % COLUMNS) as f64 * ROOM;
                let y = (room / COLUMNS) as f64 * ROOM;
                t.create_room(level, Point2::new(x + 2500.0, y + 2000.0))?;
                t.place_component(desk, level, 0.0, Point2::new(x + 1000.0, y + 1000.0))?;
                t.place_component(chair, level, 0.0, Point2::new(x + 1000.0, y + 1900.0))?;
            }
            let plan = t.view_of(ViewKind::FloorPlan { level });
            let placed = plan.map(|plan| Viewport {
                view: Placed::Plan(plan),
                at: Point2::new(420.0, 300.0),
                scale: 200,
                part: None,
            });
            t.create_sheet(Sheet {
                viewports: placed.into_iter().collect(),
                number: format!("A{}", 101 + i),
                name: format!("Floor {}", i + 1),
                ..Sheet::default()
            })?;
        }
        Ok(())
    })?;
    doc.clear_history();
    Ok(doc)
}

/// A type of something in the library.
fn load(t: &mut Transaction<'_>, name: &str) -> Result<ElementId> {
    let mut all = paramaxis_core::starter::LIBRARY.iter();
    let entry = all.find(|e| e.name == name).expect("it is in the library");
    let family = t.load_family_file(entry.file)?;
    let mut types = t.types_in(t.category(family)?).into_iter();
    let found = types.find(|k| t.family_of(*k) == Ok(family));
    Ok(found.expect("a family from the library has types"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use paramaxis_core::{BuildingModel, Value};

    /// Things that are alike share how they are worked out, which must not show.
    #[test]
    fn a_whole_building_keeps_up_with_changes() {
        let mut doc = building(2).unwrap();
        doc.take_changes();
        let mut model = BuildingModel::new(&doc);
        assert_eq!(model.rooms().len(), 2 * COLUMNS * ROWS);
        assert!(model.rooms().values().all(|r| r.enclosure().is_some()));
        let kinds = doc.types_in(Category::Furniture).into_iter();
        let (desks, drawers) = kinds
            .filter_map(|kind| {
                let own = doc.family_parameters(doc.family_of(kind).ok()?);
                let named = |id: &ElementId| doc.name(*id).is_ok_and(|n| n.contains("Drawers"));
                Some((doc.instances_of(kind), own.into_iter().find(named)?))
            })
            .next()
            .unwrap();
        let parts = |model: &BuildingModel, i: usize| model.components()[&desks[i]].prisms.len();
        let with = parts(&model, 0);
        // One of them loses its drawers, and the rest keep theirs.
        doc.transact("Drawers", |t| {
            t.set_parameter(desks[1], drawers, Value::YesNo(false))
        })
        .unwrap();
        let level = doc.levels()[1];
        doc.transact("Higher", |t| t.move_level(level, STOREY + 100.0))
            .unwrap();
        let changes = doc.take_changes();
        model.update(&doc, Some(&changes));
        assert!(parts(&model, 1) < with);
        assert_eq!((parts(&model, 0), parts(&model, 2)), (with, with));
        let again = BuildingModel::new(&doc);
        assert_eq!(model.components(), again.components());
        assert_eq!(model.rooms(), again.rooms());
    }
}
