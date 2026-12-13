//! Families that come with the program, loaded into a project when wanted.

pub use paramaxis_core::starter::{DETAILS, Entry, LIBRARY};
use paramaxis_core::{
    Category, Color, DataType, ElementId, NewParameter, ParameterScope, Result, Solid, SolidShape,
    Transaction, Value,
};

/// Categories that a new family can be made in.
pub const CATEGORIES: [Category; 19] = [
    Category::Furniture,
    Category::Casework,
    Category::PlumbingFixtures,
    Category::LightingFixtures,
    Category::AirTerminals,
    Category::MechanicalEquipment,
    Category::PlumbingEquipment,
    Category::Sprinklers,
    Category::ElectricalEquipment,
    Category::ElectricalFixtures,
    Category::Equipment,
    Category::Columns,
    Category::Site,
    Category::Planting,
    Category::Parking,
    Category::GenericModels,
    Category::DetailItems,
    Category::Doors,
    Category::Windows,
];

/// A family to start from: a block that can be resized, with one type.
pub fn create(t: &mut Transaction<'_>, name: &str, category: Category) -> Result<ElementId> {
    let family = t.load_family(name, category)?;
    let block = |from: [&str; 3], to: [&str; 3]| Solid {
        name: "Block".into(),
        shape: SolidShape::Box {
            from: from.map(String::from),
            to: to.map(String::from),
        },
        color: Color {
            r: 190,
            g: 185,
            b: 175,
        },
        visible: String::new(),
        in_plan: true,
        void: false,
    };
    let solid = if category.is_hosted() {
        // These have a width and height already.
        block(["-Width/2", "-20", "0"], ["Width/2", "20", "Height"])
    } else {
        for (name, size) in [("Width", 600.0), ("Depth", 600.0), ("Height", 750.0)] {
            let def = NewParameter::new(name, DataType::Length, ParameterScope::Type);
            t.add_family_parameter(family, def, Value::Length(size))?;
        }
        block(
            ["-Width/2", "-Depth/2", "0"],
            ["Width/2", "Depth/2", "Height"],
        )
    };
    t.set_solids(family, vec![solid])?;
    t.create_type(family, "Type 1")?;
    Ok(family)
}

#[cfg(test)]
mod tests {
    use super::*;
    use paramaxis_core::{BuildingModel, Document, Point2};

    #[test]
    fn every_family_loads_and_can_be_placed() {
        let mut doc = Document::new();
        let level = doc.transact("L", |t| t.create_level(None, 0.0)).unwrap();
        for entry in LIBRARY {
            let placed = doc.transact("Load", |t| {
                let family = t.load_family_file(entry.file)?;
                assert_eq!(t.name(family), Ok(entry.name));
                let types = t.types_of(family).into_iter();
                types
                    .map(|kind| t.place_component(kind, level, 0.0, Point2::new(0.0, 0.0)))
                    .collect::<Result<Vec<_>>>()
            });
            let placed = placed.unwrap_or_else(|e| panic!("{}: {e}", entry.name));
            let model = BuildingModel::new(&doc);
            assert!(placed.iter().all(|id| model.components().contains_key(id)));
        }
        for category in CATEGORIES {
            doc.transact("New", |t| create(t, "New", category)).unwrap();
        }
    }
}
