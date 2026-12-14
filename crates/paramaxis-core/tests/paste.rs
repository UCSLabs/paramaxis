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
