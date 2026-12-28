//! Copying to put down elsewhere, and cutting.

mod common;

use std::collections::BTreeSet;

use common::*;
use paramaxis_core::*;

struct House {
    p: Project,
    views: [ElementId; 2],
    wall: ElementId,
    door: ElementId,
    tag: ElementId,
}

fn house() -> House {
    let mut p = project();
    p.doc
        .transact("Level", |t| t.create_level(None, 6000.0))
        .unwrap();
    let wall = p.wall_to_l2();
    let views = [p.l1, p.l2].map(|level| p.doc.view_of(ViewKind::FloorPlan { level }).unwrap());
    let level = p.l1;
    let (door, tag) = p
        .doc
        .transact("Door", |t| {
            let family = t.load_family("Door", Category::Doors)?;
            let type_id = t.create_type(family, "A")?;
            let door = t.place_opening(&OpeningPlacement {
                type_id,
                host: wall,
                level,
                along: 2000.0,
                sill: 0.0,
                opens_out: false,
                hinge_far: false,
            })?;
            let tag = t.create_tag(views[0], door, Point2::new(2000.0, -800.0), false)?;
            Ok((door, tag))
        })
        .unwrap();
    House {
        p,
        views,
        wall,
        door,
        tag,
    }
}

impl House {
    fn paste(&mut self, clip: &Clip, by: (f64, f64), view: usize) -> Result<BTreeSet<ElementId>> {
        let on = PasteOn::Plan(self.views[view]);
        self.p.doc.transact("Paste", |t| t.paste(clip, by, on))
    }

    fn of(&self, ids: &BTreeSet<ElementId>, category: Category) -> ElementId {
        let mut all = ids.iter().copied();
        all.find(|id| self.p.doc.category(*id) == Ok(category))
            .unwrap()
    }
}

#[test]
fn walls_are_pasted_on_another_level_with_what_is_in_them() {
    let mut h = house();
    let ids = [h.wall, h.tag].into();
    let clip = h.p.doc.clip(&ids, Some(h.views[0])).unwrap();
    assert_eq!((clip.len(), clip.middle()), (2, Point2::new(2500.0, 0.0)));
    // It goes by what they were, not by what has become of them since.
    let longer = line(0.0, 0.0, 9000.0, 0.0);
    let wall = h.wall;
    h.p.doc
        .transact("Longer", |t| t.set_wall_line(wall, longer))
        .unwrap();
    let made = h.paste(&clip, (0.0, 1000.0), 1).unwrap();
    assert_eq!(made.len(), 3);
    let copy = h.of(&made, Category::Walls);
    let shape = h.p.doc.wall_geometry(copy).unwrap();
    assert_eq!(shape.centerline, line(0.0, 1000.0, 5000.0, 1000.0));
    assert_eq!(h.p.extent(copy), (3000.0, 6000.0));
    assert_eq!(h.p.doc.wall_geometry(h.wall).unwrap().length(), 9000.0);
    // The tag is of the new door, on the plan that it went on.
    let door = h.of(&made, Category::Doors);
    assert_eq!(h.p.doc.support_of(door), Some(copy));
    assert_eq!(h.p.doc.tagged(h.views[1]), [door]);
    assert_eq!(h.p.doc.tagged(h.views[0]), [h.door]);

    assert_eq!(h.p.doc.undo(1), 1);
    assert!(h.p.doc.category(copy).is_err());
    // A door by itself slides along its wall, and cannot leave it.
    let alone = h.p.doc.clip(&[h.door].into(), Some(h.views[0])).unwrap();
    assert!(h.paste(&alone, (3000.0, 0.0), 1).is_err());
    let made = h.paste(&alone, (3000.0, 0.0), 0).unwrap();
    let copy = h.of(&made, Category::Doors);
    let at = h.p.doc.plan_extent(copy)[0];
    assert_eq!(
        (at, h.p.doc.support_of(copy)),
        (Point2::new(5000.0, 0.0), Some(h.wall))
    );
}

#[test]
fn what_is_cut_comes_back_as_it_was() {
    let mut h = house();
    let grid =
        h.p.doc
            .transact("Grid", |t| {
                t.create_grid(Some("C"), line(0.0, -2e3, 0.0, 2e3))
            })
            .unwrap();
    h.p.set(h.door, BuiltIn::Mark, Value::Text("D7".into()))
        .unwrap();
    let ids = [h.wall, h.tag, grid].into();
    let clip = h.p.doc.clip(&ids, Some(h.views[0])).unwrap();
    // Where it already is, there is no room for another.
    assert!(h.paste(&clip, (0.0, 0.0), 0).is_err());
    let wall = h.wall;
    h.p.doc
        .transact("Cut", |t| {
            t.delete(wall)?;
            t.delete(grid)
        })
        .unwrap();
    assert!(h.p.doc.category(h.tag).is_err());
    // Another has taken its name meanwhile.
    h.p.doc
        .transact("Grid", |t| {
            t.create_grid(Some("C"), line(9e3, -2e3, 9e3, 2e3))
        })
        .unwrap();
    let made = h.paste(&clip, (0.0, 0.0), 0).unwrap();
    assert_eq!(made, [h.wall, h.door, h.tag, grid].into());
    assert_eq!(h.p.value(h.door, BuiltIn::Mark), Value::Text("D7".into()));
    assert_eq!(h.p.doc.name(grid), Ok("D"));
    // After that they are copies.
    let more = h.paste(&clip, (0.0, 3000.0), 0).unwrap();
    assert!(more.is_disjoint(&made) && more.len() == 4);
    let door = h.of(&more, Category::Doors);
    assert_ne!(h.p.value(door, BuiltIn::Mark), Value::Text("D7".into()));

    // Not without the type that it was of.
    let kind = h.p.doc.type_of(h.door).unwrap();
    let door = h.door;
    let alone = h.p.doc.clip(&[door].into(), None).unwrap();
    let family = h.p.doc.family_of(door).unwrap();
    h.p.doc
        .transact("Type", |t| t.create_type(family, "B"))
        .unwrap();
    h.p.doc.transact("Delete", |t| t.delete(kind)).unwrap();
    let before = h.p.doc.to_file();
    assert!(h.paste(&alone, (500.0, 0.0), 0).is_err());
    assert_eq!(h.p.doc.to_file(), before);
}

#[test]
fn groups_are_pasted_whole() {
    let mut h = house();
    let wall = h.wall;
    let group =
        h.p.doc
            .transact("Group", |t| t.create_group("Bay", &[wall].into()))
            .unwrap();
    let kind = h.p.doc.group(group).unwrap().kind;
    let members = h.p.doc.group(group).unwrap().members().clone();
    let clip = h.p.doc.clip(&members, Some(h.views[0])).unwrap();
    h.paste(&clip, (0.0, 4000.0), 1).unwrap();
    let copies = h.p.doc.copies_of(kind);
    assert_eq!(copies.len(), 2);
    assert_eq!(h.p.doc.group(copies[1]).unwrap().level, h.p.l2);
    h.p.doc
        .transact("Cut", |t| {
            for id in members.iter().copied() {
                if t.category(id).is_ok() {
                    t.delete(id)?;
                }
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(h.p.doc.copies_of(kind).len(), 1);
    h.paste(&clip, (0.0, 0.0), 0).unwrap();
    assert_eq!(h.p.doc.group(group).unwrap().members(), &members);
}

#[test]
fn copies_go_on_several_levels_at_once() {
    let mut h = house();
    let clip = h.p.doc.clip(&[h.wall, h.tag].into(), None).unwrap();
    let levels = h.p.doc.levels();
    let on = |h: &mut House, levels: &[ElementId]| {
        let levels = levels.iter().copied().collect();
        let doc = &mut h.p.doc;
        doc.transact("Paste", |t| t.paste_on_levels(&clip, &levels))
    };
    assert!(on(&mut h, &levels).is_err());
    let made = on(&mut h, &levels[1..]).unwrap();
    assert_eq!(made.len(), 4);
    let mut tops: Vec<_> =
        h.p.doc
            .wall_shapes()
            .into_keys()
            .map(|id| h.p.extent(id))
            .collect();
    tops.sort_by(|a, b| a.0.total_cmp(&b.0));
    // There is no level above the highest, so that one is as tall as the first.
    assert_eq!(tops, [(0.0, 3e3), (3e3, 6e3), (6e3, 9e3)]);
}

#[test]
fn what_is_drawn_goes_on_the_view_it_is_pasted_on() {
    let mut h = house();
    let sheets = ["A1", "A2"].map(|number| {
        let sheet = Sheet {
            number: number.into(),
            name: "Plan".into(),
            ..Sheet::default()
        };
        h.p.doc
            .transact("Sheet", |t| t.create_sheet(sheet))
            .unwrap()
    });
    let [first, second] = sheets.map(Side::Sheet);
    let at = Point2::new;
    let note = Note::new(at(50.0, 60.0), "Do not scale");
    let mut pointing = note.clone();
    pointing.leader = vec![at(10.0, 10.0)];
    let (plain, with) =
        h.p.doc
            .transact("Text", |t| {
                let plain = t.create_draft_on(first, Draft::Text(note))?;
                Ok((plain, t.create_draft_on(first, Draft::Text(pointing))?))
            })
            .unwrap();
    let both = h.p.doc.clip(&[plain, with].into(), None).unwrap();
    let doc = &mut h.p.doc;
    let on = PasteOn::Side(second);
    let made = doc
        .transact("Paste", |t| t.paste(&both, (0.0, 0.0), on))
        .unwrap();
    assert!(made.iter().all(|id| doc.drafted_side(*id) == Some(second)));
    // Sizes on paper and in a building have nothing to do with each other.
    let plan = PasteOn::Plan(h.views[0]);
    assert!(
        doc.transact("No", |t| t.paste(&both, (5.0, 0.0), plan))
            .is_err()
    );
    let alone = doc.clip(&[plain].into(), None).unwrap();
    let made = doc
        .transact("Paste", |t| t.paste(&alone, (1000.0, 0.0), plan))
        .unwrap();
    let note = doc.note(*made.first().unwrap()).unwrap();
    assert_eq!(
        (note.at, note.text.as_str()),
        (at(1050.0, 60.0), "Do not scale")
    );
    // Nothing built goes on a sheet, and the two are not copied together.
    let walls = doc.clip(&[h.wall].into(), None).unwrap();
    assert!(
        doc.transact("No", |t| t.paste(&walls, (0.0, 0.0), on))
            .is_err()
    );
    assert!(doc.clip(&[h.wall, plain].into(), None).is_err());
    assert!(doc.clip(&[h.p.l1].into(), None).is_err());
    assert!(doc.clip(&BTreeSet::new(), None).is_err());
}

/// Reads a project back from a file, which checks all that is in it.
fn check(doc: &Document) {
    let read = Document::from_file(&doc.to_file()).unwrap();
    assert_eq!(read.to_file(), doc.to_file());
}

#[test]
fn what_is_copied_goes_into_another_project_with_its_types() {
    let mut h = house();
    let wall = h.wall;
    let (note, group) = h
        .p
        .doc
        .transact("More", |t| {
            let kind = t.duplicate_type(t.default_wall_type(), "Bathroom")?;
            let brick = t.add_material("Our brick")?;
            let mut layer = t.structure(kind)?.core()[0].clone();
            layer.material = Some(brick);
            t.set_structure(kind, WallStructure::new(vec![], vec![layer], vec![])?)?;
            t.change_type(wall, kind)?;
            let def = NewParameter::new("Finished by", DataType::Text, ParameterScope::Instance);
            let by = t.add_project_parameter(def, &[Category::Walls])?;
            t.set_parameter(wall, by, Value::Text("Ann".into()))?;
            let note = t.create_note(h.views[0], Note::new(Point2::new(0.0, 900.0), "As built"))?;
            let array = ArrayStep::Row(Point2::new(0.0, 2000.0));
            t.create_array(&[wall].into(), array, 2, ArrayKeeps::Step)?;
            Ok((note, t.group_of(wall).unwrap()))
        })
        .unwrap();
    let mut ids = BTreeSet::from([note, h.tag]);
    for group in h.p.doc.array_of(group) {
        ids.extend(h.p.doc.group(group).unwrap().members());
    }
    let clip = h.p.doc.clip(&ids, Some(h.views[0])).unwrap();
    let clip = clip.from_elsewhere();

    // The other project is on one level, has a wall of its own and a material
    // of the same name.
    let mut other = project();
    other.wall_to_l2();
    let ours = other
        .doc
        .transact("Material", |t| {
            t.create_level(None, 9000.0)?;
            t.add_material("Our brick")
        })
        .unwrap();
    let level = other.l2;
    let plan = other.doc.view_of(ViewKind::FloorPlan { level }).unwrap();
    let before = other.doc.wall_shapes().len();
    let paste = |doc: &mut Document, by| {
        let made = doc.transact("Paste", |t| t.paste(&clip, (by, 0.0), PasteOn::Plan(plan)));
        check(doc);
        made.unwrap()
    };
    let made = paste(&mut other.doc, 100.0);
    assert_eq!(other.doc.wall_shapes().len(), before + 2);
    let is_wall = |id: &ElementId| other.doc.category(*id) == Ok(Category::Walls);
    let walls: Vec<_> = made.iter().copied().filter(is_wall).collect();
    let kind = other.doc.type_of(walls[0]).unwrap();
    assert_eq!(other.doc.name(kind), Ok("Bathroom"));
    let layers = other.doc.structure(kind).unwrap().core().to_vec();
    assert_eq!(layers[0].material, Some(ours));
    assert_eq!(other.extent(walls[0]), (3000.0, 9000.0));
    let start = other.doc.wall_geometry(walls[0]).unwrap();
    assert_eq!(start.location_line.start, Point2::new(100.0, 0.0));
    let mut values = other.doc.parameters(walls[0]).unwrap().into_iter();
    let by = values.find(|p| p.name == "Finished by").unwrap();
    assert_eq!(by.value, Some(Value::Text("Ann".into())));
    // Still an array, which can go on.
    let group = other.doc.group_of(walls[0]).unwrap();
    assert_eq!(other.doc.array_of(group).len(), 2);
    let count = |t: &mut Transaction<'_>| t.set_array_count(group, 3);
    other.doc.transact("Count", count).unwrap();
    check(&other.doc);

    // Another time uses the same types, and it all goes in one step.
    let types = other.doc.types_in(Category::Walls).len();
    paste(&mut other.doc, 9000.0);
    assert_eq!(other.doc.types_in(Category::Walls).len(), types);
    assert_eq!(other.doc.undo(3), 3);
    assert_eq!(other.doc.wall_shapes().len(), before);
    assert!(other.doc.types_in(Category::Doors).is_empty());
}

#[test]
fn what_came_from_ifc_goes_into_another_project_without_its_identity() {
    let mut h = house();
    let wall = h.wall;
    let id = Some("2kQjEKvCj50gtVfaj0aFjk".to_string());
    let hole = Received {
        global_id: id.clone(),
        ..Received::default()
    };
    h.p.doc
        .transact("Received", |t| {
            let code = Item::Thing(
                "IFCPROPERTYSINGLEVALUE".into(),
                vec![
                    Item::Text("Asset Code".into()),
                    Item::Missing,
                    Item::Typed("IFCLABEL".into(), vec![Item::Text("W-1".into())]),
                    Item::Missing,
                ],
            );
            let set = vec![
                Item::Text("Data".into()),
                Item::Missing,
                Item::List(vec![code]),
            ];
            let set = Item::Thing("IFCPROPERTYSET".into(), set);
            let data = vec![t.keep_received(Kept::Data(set))];
            let theirs = t.keep_received(Kept::Type(ReceivedType {
                global_id: id.clone(),
                kind: "IFCWALLTYPE".into(),
                data: data.clone(),
                ..ReceivedType::default()
            }));
            let ours = t.type_of(wall)?;
            let received = Received {
                global_id: id.clone(),
                kind: Some([theirs, ours]),
                data,
                measured: Some([1.0; 7]),
                opening: Some(Box::new(hole)),
                ..Received::default()
            };
            t.set_received(wall, received)
        })
        .unwrap();
    let shown = h.p.doc.received_shown(wall);
    assert_eq!(shown.len(), 2);
    let clip = h.p.doc.clip(&[wall].into(), None).unwrap();
    let clip = clip.from_elsewhere();

    let mut other = project();
    let levels = other.doc.levels().into_iter().take(1).collect();
    let mut kept = vec![];
    // The second time uses what the first brought.
    for _ in 0..2 {
        let paste = |t: &mut Transaction<'_>| t.paste_on_levels(&clip, &levels);
        let made = other.doc.transact("Paste", paste).unwrap();
        check(&other.doc);
        let is_wall = |id: &&ElementId| other.doc.category(**id) == Ok(Category::Walls);
        let copy = *made.iter().find(is_wall).unwrap();
        let received = other.doc.received(copy).unwrap();
        assert_eq!((&received.global_id, received.measured), (&None, None));
        assert_eq!(received.opening.as_ref().unwrap().global_id, None);
        assert_eq!(other.doc.received_shown(copy), shown);
        kept.push((received.data.clone(), received.kind));
    }
    assert_eq!(kept[0], kept[1]);
}

/// A set with one property in it.
fn set_of(value: Item) -> Kept {
    let name = |s: &str| Item::Text(s.into());
    let property = vec![name("P"), Item::Missing, value, Item::Missing];
    let property = Item::Thing("IFCPROPERTYSINGLEVALUE".into(), property);
    let set = vec![name("S"), Item::Missing, Item::List(vec![property])];
    Kept::Data(Item::Thing("IFCPROPERTYSET".into(), set))
}

#[test]
fn a_type_from_ifc_brings_its_own_data_into_another_project() {
    let label = |s: &str| set_of(Item::Typed("IFCLABEL".into(), vec![Item::Text(s.into())]));
    // Both projects have the same numbers for the set and the type, but not
    // the same in the set.
    let given = |value: &str| {
        let mut h = house();
        let wall = h.wall;
        let theirs =
            h.p.doc
                .transact("Received", |t| {
                    let data = vec![t.keep_received(label(value))];
                    let theirs = t.keep_received(Kept::Type(ReceivedType {
                        kind: "IFCWALLTYPE".into(),
                        data,
                        ..ReceivedType::default()
                    }));
                    let received = Received {
                        kind: Some([theirs, t.type_of(wall)?]),
                        ..Received::default()
                    };
                    t.set_received(wall, received)?;
                    Ok(theirs)
                })
                .unwrap();
        (h, theirs)
    };
    let ((h, a), (mut other, b)) = (given("one"), given("two"));
    assert_eq!(a, b);
    let clip =
        h.p.doc
            .clip(&[h.wall].into(), None)
            .unwrap()
            .from_elsewhere();
    let doc = &mut other.p.doc;
    let levels = doc.levels().into_iter().take(1).collect();
    let mut kinds = vec![];
    for _ in 0..2 {
        let made = doc
            .transact("Paste", |t| t.paste_on_levels(&clip, &levels))
            .unwrap();
        let mut walls = made
            .iter()
            .filter(|id| doc.category(**id) == Ok(Category::Walls));
        let copy = *walls.next().unwrap();
        assert_eq!(doc.received_shown(copy)[0].1[0].1, "one");
        kinds.push(doc.received(copy).unwrap().kind.unwrap()[0]);
    }
    assert_eq!(kinds[0], kinds[1]);
}

#[test]
fn data_from_ifc_keeps_its_units_in_another_project() {
    let mut h = house();
    let wall = h.wall;
    let word = |w: &str| Item::Word(w.into());
    let hour = Item::Thing(
        "IFCCONTEXTDEPENDENTUNIT".into(),
        vec![Item::Missing, word("TIMEUNIT"), Item::Text("hour".into())],
    );
    h.p.doc
        .transact("Received", |t| {
            t.set_received_project(ReceivedProject {
                units: vec![hour.clone()],
                ..ReceivedProject::default()
            })?;
            let time = Item::Typed("IFCTIMEMEASURE".into(), vec![Item::Number(2.0)]);
            let data = vec![t.keep_received(set_of(time))];
            let received = Received {
                data,
                ..Received::default()
            };
            t.set_received(wall, received)
        })
        .unwrap();
    let clip = h.p.doc.clip(&[wall].into(), None).unwrap().from_elsewhere();
    let mut doc = project().doc;
    let levels = doc.levels().into_iter().take(1).collect();
    let made = doc
        .transact("Paste", |t| t.paste_on_levels(&clip, &levels))
        .unwrap();
    let copy = *made
        .iter()
        .find(|id| doc.category(**id) == Ok(Category::Walls))
        .unwrap();
    let set = doc
        .received_data(doc.received(copy).unwrap().data[0])
        .unwrap();
    let Item::Thing(_, property) = &set.members()[0] else {
        panic!("{set:?}")
    };
    assert_eq!(
        property[2..],
        [
            Item::Typed("IFCTIMEMEASURE".into(), vec![Item::Number(2.0)]),
            hour
        ]
    );
}

#[test]
fn copies_from_another_project_go_on_several_levels() {
    let h = house();
    let clip = h.p.doc.clip(&[h.wall, h.tag].into(), None).unwrap();
    let clip = clip.from_elsewhere();
    let mut other = project();
    let levels = other.doc.levels().into_iter().collect();
    let made = other
        .doc
        .transact("Paste", |t| t.paste_on_levels(&clip, &levels))
        .unwrap();
    assert_eq!(made.len(), 4);
    check(&other.doc);
    let walls = other.doc.wall_shapes();
    let tops: Vec<_> = walls.keys().map(|id| other.extent(*id)).collect();
    assert_eq!(tops, [(0.0, 3e3), (3e3, 6e3)]);
}

#[test]
fn copies_are_turned_on_the_way() {
    use std::f64::consts::FRAC_PI_2;
    let mut h = house();
    let note = h.p.doc.transact("Note", |t| {
        t.create_note(h.views[0], Note::new(Point2::new(0.0, 900.0), "As built"))
    });
    let ids = [h.wall, h.tag, note.unwrap()].into();
    let here = h.p.doc.clip(&ids, Some(h.views[0])).unwrap();
    let was = h.p.doc.wall_geometry(h.wall).unwrap().location_line;
    let ends = here.corners();
    assert!(ends.len() > 2, "{ends:?}");
    assert!(!ends.contains(&here.middle()));
    let (dx, dy) = (9000.0, 500.0);
    let turn = Transform::rotation(here.middle(), FRAC_PI_2).shifted(dx, dy);
    for clip in [here.clone(), here.from_elsewhere()] {
        let on = PasteOn::Plan(h.views[0]);
        let paste = |t: &mut Transaction<'_>| t.paste_turned(&clip, (dx, dy), FRAC_PI_2, on);
        let made = h.p.doc.transact("Paste", paste).unwrap();
        check(&h.p.doc);
        let line = h.p.doc.wall_geometry(h.of(&made, Category::Walls)).unwrap();
        assert_eq!(line.location_line.start, turn.apply(was.start));
        assert_eq!(line.location_line.end, turn.apply(was.end));
        assert_eq!(h.of(&made, Category::TextNotes), *made.last().unwrap());
        h.p.doc.undo(1);
    }
}

#[test]
fn copies_for_other_windows_take_only_what_they_need() {
    let h = house();
    let mut doc = h.p.doc.clone();
    doc.transact("Secret", |t| {
        t.set_project(ProjectInfo {
            client: "A private client".into(),
            ..t.project().clone()
        })?;
        let level = t.levels()[0];
        let far = line(90_000.0, 0.0, 95_000.0, 0.0);
        let kind = t.duplicate_type(t.default_wall_type(), "Elsewhere")?;
        t.create_wall(&WallPlacement::new(
            kind,
            level,
            far,
            WallExtent::Up(3000.0),
        ))
    })
    .unwrap();
    let walls = doc.wall_shapes().len();
    let text = doc.clip(&[h.wall].into(), None).unwrap().to_text().unwrap();
    assert!(!text.contains("A private client"));
    let clip = Clip::from_text(&text).unwrap();
    assert!(clip.source().wall_shapes().len() < walls);
    assert!(Clip::from_text("{}").is_err());
    assert!(Clip::from_text(&doc.to_file()).is_err());
}

#[test]
fn every_kind_of_element_goes_into_another_project_or_is_refused() {
    let text = include_str!("data/format-125.paramaxis");
    let source = Document::from_file(text).unwrap();
    let mut all = BTreeSet::new();
    let (mut pasted, mut refused) = (BTreeSet::new(), vec![]);
    for number in 1..source.next_number() {
        let Some(id) = source.element(number) else {
            continue;
        };
        let Ok(clip) = source.clip(&[id].into(), None) else {
            continue;
        };
        let category = source.category(id).unwrap();
        // As another window would have it.
        let text = clip.to_text().unwrap();
        let clip = Clip::from_text(&text).unwrap_or_else(|e| panic!("{category:?}: {e}"));
        let mut other = project();
        let l3 = other
            .doc
            .transact("Level", |t| t.create_level(None, 6000.0));
        l3.unwrap();
        let level = other.l1;
        let plan = other.doc.view_of(ViewKind::FloorPlan { level }).unwrap();
        // Numbers are used up even so.
        let records = |doc: &Document| doc.to_file().split_once("records").unwrap().1.to_string();
        let before = records(&other.doc);
        let on = PasteOn::Plan(plan);
        match other
            .doc
            .transact("Paste", |t| t.paste(&clip, (500.0, 0.0), on))
        {
            Ok(made) => {
                assert!(!made.is_empty());
                check(&other.doc);
                pasted.insert(category);
                all.insert(id);
            }
            Err(error) => {
                assert!(records(&other.doc) == before, "{category:?}: {error}");
                refused.push((category, error.to_string()));
            }
        }
    }
    assert!(all.len() > 75 && pasted.len() > 35, "{pasted:?}");
    // Only what is nothing without something else.
    refused.retain(|(_, error)| !error.contains("between a sheet and a view"));
    for (category, error) in refused {
        assert_ne!(category, Category::Floors, "{error}");
        assert!(error.contains("along with it"), "{category:?}: {error}");
    }

    // All of the building at once, with its formulas.
    let built: BTreeSet<_> = (1..source.next_number())
        .filter_map(|number| source.element(number))
        .filter(|id| {
            let alone = source.clip(&[*id].into(), None);
            alone.is_ok_and(|c| !c.built().is_empty())
                && !matches!(
                    source.category(*id),
                    Ok(Category::Dimensions | Category::Tags)
                )
        })
        .collect();
    let clip = source.clip(&built, None).unwrap();
    let clip = Clip::from_text(&clip.to_text().unwrap()).unwrap();
    let mut other = project();
    let l3 = other.doc.transact("Levels", |t| {
        Ok((t.create_level(None, 6000.0)?, t.create_level(None, 9000.0)?))
    });
    l3.unwrap();
    let levels = other.doc.levels()[..1].iter().copied().collect();
    let made = other
        .doc
        .transact("Paste", |t| t.paste_on_levels(&clip, &levels));
    assert!(made.unwrap().len() >= built.len());
    check(&other.doc);
    let half = |doc: &Document| {
        let desk = doc.types_in(Category::Furniture).into_iter();
        let mut values = desk.flat_map(|t| doc.parameters(t).unwrap());
        values.rfind(|p| p.name == "Half Depth").unwrap().value
    };
    assert!(half(&other.doc).is_some());
    assert_eq!(half(&other.doc), half(&source));
}
