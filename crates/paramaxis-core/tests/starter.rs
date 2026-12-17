use paramaxis_core::*;

fn of(doc: &Document, category: Category) -> Vec<ElementId> {
    let types = doc.types_in(category).into_iter();
    types.flat_map(|t| doc.instances_of(t)).collect()
}

#[test]
fn the_starter_house_has_something_of_everything() {
    let doc = starter::house().unwrap();
    assert_eq!(
        doc.undo_names().count(),
        0,
        "it starts with nothing to undo"
    );
    assert_eq!(of(&doc, Category::Walls).len(), 5);
    assert_eq!(of(&doc, Category::Doors).len(), 2);
    assert_eq!(of(&doc, Category::Windows).len(), 6);
    assert_eq!(of(&doc, Category::Floors).len(), 1);
    assert_eq!(of(&doc, Category::Roofs).len(), 1);
    assert_eq!(of(&doc, Category::GroundAreas).len(), 1);
    let rooms = of(&doc, Category::Rooms);
    let names: Vec<_> = rooms
        .iter()
        .map(|r| doc.parameter(*r, BuiltIn::Name).unwrap().value.unwrap())
        .collect();
    assert!(names.contains(&Value::Text("Living".into())), "{names:?}");
    let model = BuildingModel::new(&doc);
    // Both rooms are closed in.
    for room in &rooms {
        let area = doc.parameter(*room, BuiltIn::Area).unwrap().value.unwrap();
        assert!(matches!(area, Value::Area(a) if a > 10e6), "{area:?}");
    }
    let path = of(&doc, Category::GroundAreas)[0];
    assert!(
        !model.components()[&path].prisms.is_empty(),
        "the path is on the ground"
    );
    let sheets = doc.sheets();
    assert_eq!(sheets.len(), 1);
    assert_eq!(doc.sheet(sheets[0]).unwrap().viewports.len(), 2);
    // It saves and opens again as it was.
    let again = Document::from_file(&doc.to_file()).unwrap();
    assert!(again.same_contents(&doc));
}
