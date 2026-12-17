//! Families that come with the program, loaded into a project when wanted.

pub use paramaxis_core::starter::{DETAILS, Entry, LIBRARY, SYMBOLS};
use paramaxis_core::{
    Category, Color, DataType, ElementId, FamilyAxis, FamilyPlane, NewParameter, ParameterScope,
    Result, Solid, SolidShape, Transaction, Value,
};

/// Categories that a new family can be made in.
pub const CATEGORIES: [Category; 20] = [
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
    Category::Symbols,
    Category::Doors,
    Category::Windows,
];

/// A family to start from: a block tied to a plane on each side, with one type.
pub fn create(t: &mut Transaction<'_>, name: &str, category: Category) -> Result<ElementId> {
    let family = t.load_family(name, category)?;
    if category == Category::Symbols {
        start_symbol(t, family)?;
        return Ok(family);
    }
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
        material: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    };
    let planes = |t: &mut Transaction<'_>, others: [(&str, FamilyAxis, &str); 2]| {
        let sides = [
            ("Left", FamilyAxis::X, "-Width/2"),
            ("Right", FamilyAxis::X, "Width/2"),
        ];
        for (name, axis, at) in sides.into_iter().chain(others) {
            let (name, at) = (name.into(), at.into());
            t.add_family_plane(family, FamilyPlane { name, axis, at })?;
        }
        Ok(())
    };
    let solid = if category.is_hosted() {
        // These have a width and height already.
        planes(
            t,
            [
                ("Interior", FamilyAxis::Y, "-Wall Thickness/2"),
                ("Exterior", FamilyAxis::Y, "Wall Thickness/2"),
            ],
        )?;
        block(["Left", "-20", "0"], ["Right", "20", "Height"])
    } else {
        for (name, size) in [("Width", 600.0), ("Depth", 600.0), ("Height", 750.0)] {
            let def = NewParameter::new(name, DataType::Length, ParameterScope::Type);
            t.add_family_parameter(family, def, Value::Length(size))?;
        }
        planes(
            t,
            [
                ("Front", FamilyAxis::Y, "-Depth/2"),
                ("Back", FamilyAxis::Y, "Depth/2"),
            ],
        )?;
        block(["Left", "Front", "0"], ["Right", "Back", "Height"])
    };
    t.set_solids(family, vec![solid])?;
    t.create_type(family, "Type 1")?;
    Ok(family)
}

/// A letter in a box, of sizes on paper, and each with a letter of its own.
fn start_symbol(t: &mut Transaction<'_>, family: ElementId) -> Result<()> {
    let letter = NewParameter::new("Letter", DataType::Text, ParameterScope::Instance);
    t.add_family_parameter(family, letter, Value::Text("A".into()))?;
    let size = NewParameter::new("Size", DataType::Length, ParameterScope::Type);
    t.add_family_parameter(family, size, Value::Length(8.0))?;
    let corners = [
        ["-Size/2", "-Size/2"],
        ["Size/2", "-Size/2"],
        ["Size/2", "Size/2"],
        ["-Size/2", "Size/2"],
        ["-Size/2", "-Size/2"],
    ];
    let part = |name: &str, shape| Solid {
        name: name.into(),
        shape,
        color: Color { r: 0, g: 0, b: 0 },
        visible: String::new(),
        material: String::new(),
        in_plan: true,
        when_cut: false,
        in_front: true,
        in_side: true,
        levels: Default::default(),
        void: false,
        part: String::new(),
    };
    let edge = SolidShape::Line {
        path: corners.map(|c| c.map(String::from)).to_vec(),
    };
    let writing = SolidShape::Words {
        at: ["0".into(), "0".into()],
        height: "3".into(),
        says: "{Letter}".into(),
    };
    t.set_solids(family, vec![part("Edge", edge), part("Writing", writing)])?;
    t.create_type(family, "Type 1")?;
    Ok(())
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
