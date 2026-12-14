//! Callouts of elevations and sections.

use paramaxis_core::{
    BuiltIn, Document, Draft, Facing, Line2, Placed, Point2, Sheet, Side, Surface, Value, Viewport,
};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

#[test]
fn callouts_show_what_the_section_they_are_of_does() {
    let mut doc = Document::new();
    let part = [p(3000.0, 2500.0), p(1000.0, 0.0)];
    let (cut, callout) = doc
        .transact("Make", |t| {
            let cut = t.create_section(Line2::new(p(0.0, 0.0), p(8000.0, 0.0)), 5000.0)?;
            let callout = t.create_side_callout(Side::Section(cut), "Part", part)?;
            Ok((cut, callout))
        })
        .unwrap();
    let (whole, on) = (Side::Section(cut), Side::Section(callout));
    let shown = [p(1000.0, 0.0), p(3000.0, 2500.0)];
    assert_eq!(doc.whole_side(on), whole);
    assert_eq!(doc.side_callouts(whole), [(callout, shown)]);
    assert_eq!(doc.scale_of(Placed::Section(callout)), 50);
    // Plans have nowhere to show it.
    assert!(doc.section_path(callout).is_err() && doc.section_path(cut).is_ok());

    // It goes where the section does, and sees as far.
    doc.transact("Change", |t| {
        t.set_parameter(cut, BuiltIn::FarClip, Value::Length(7000.0))?;
        t.split_section(cut, p(4000.0, 0.0))?;
        t.flip_section(cut)
    })
    .unwrap();
    assert_eq!(doc.section_cut(callout), doc.section_cut(cut));
    assert_eq!(doc.section_steps(callout), doc.section_steps(cut));
    let far = |t: &mut paramaxis_core::Transaction<'_>| {
        t.set_parameter(callout, BuiltIn::FarClip, Value::Length(900.0))
    };
    assert!(doc.transact("Far", far).is_err());
    assert!(doc.transact("Flip", |t| t.flip_section(callout)).is_err());

    // One of it is of the same section. The next section has its own number.
    let (second, next) = doc
        .transact("More", |t| {
            let second = t.create_side_callout(on, "Smaller", part)?;
            let next = t.create_section(Line2::new(p(0.0, 900.0), p(800.0, 900.0)), 5000.0)?;
            Ok((second, next))
        })
        .unwrap();
    assert_eq!(doc.whole_side(Side::Section(second)), whole);
    assert_eq!(doc.name(next), Ok("Section 2"));
    let again = |t: &mut paramaxis_core::Transaction<'_>| t.create_side_callout(on, "Part", part);
    assert!(doc.transact("Again", again).is_err());

    // What is drawn on it stays where it is when the section starts elsewhere.
    let drawn = Draft::Line {
        points: vec![p(1500.0, 500.0), p(2000.0, 500.0)],
        dashed: false,
        bulges: vec![],
    };
    doc.transact("Draw", |t| t.create_draft_on(on, drawn))
        .unwrap();
    let places = |doc: &Document| {
        let line = doc.section_cut(cut).unwrap().0;
        let (x, _) = line.direction_at(0.0);
        let part = doc.side_callouts(whole)[0].1[0].x;
        let drawn = doc.detail_lines_at(on)[0].1.start.x;
        [part, drawn].map(|across| line.start.x + x * across)
    };
    let (was, start) = (places(&doc), doc.section_cut(cut).unwrap().0.start);
    let inwards = p(start.x - 500.0, start.y);
    doc.transact("Drag", |t| t.drag_section(cut, 3, inwards, 100.0))
        .unwrap();
    assert!((doc.section_cut(cut).unwrap().0.start.x - start.x).abs() > 400.0);
    for (now, was) in places(&doc).into_iter().zip(was) {
        assert!((now - was).abs() < 1e-6, "{now} {was}");
    }

    doc.transact("Delete", |t| t.delete(cut)).unwrap();
    assert!(doc.name(callout).is_err() && doc.name(second).is_err());
    assert_eq!(doc.sections(), [next]);
}

#[test]
fn callouts_of_elevations_face_the_same_way() {
    let mut doc = Document::new();
    let part = [p(-3000.0, 0.0), p(-1000.0, 2500.0)];
    for facing in Facing::ALL {
        let callout = doc
            .transact("Make", |t| {
                t.create_side_callout(Side::Facing(facing), facing.name(), part)
            })
            .unwrap();
        assert_eq!(doc.side_callouts(Side::Facing(facing)), [(callout, part)]);
        let plane = doc.plane_of(callout).unwrap();
        let Ok(Surface::Upright(line)) = doc.surface(&plane) else {
            panic!("{plane:?}");
        };
        // It looks to the left of that: to the north from the south.
        let (x, y) = line.direction_at(0.0);
        let looks = match facing {
            Facing::North => (0.0, -1.0),
            Facing::East => (-1.0, 0.0),
            Facing::South => (0.0, 1.0),
            Facing::West => (1.0, 0.0),
        };
        assert!((-y - looks.0).abs() < 1e-9 && (x - looks.1).abs() < 1e-9);
    }
    // Too small a part, and things that have none.
    for (of, part) in [
        (Side::Facing(Facing::East), [p(0.0, 0.0), p(50.0, 900.0)]),
        (Side::Sheet(doc.sections()[0]), part),
    ] {
        let made = doc.transact("Make", |t| t.create_side_callout(of, "No", part));
        assert!(made.is_err());
    }
}

#[test]
fn elevations_and_sections_have_a_scale() {
    let mut doc = Document::new();
    let south = Side::Facing(Facing::South);
    let on = Placed::Elevation(Facing::South);
    assert_eq!(doc.side_scale(south), 100);
    doc.transact("Scale", |t| t.set_side_scale(south, 50))
        .unwrap();
    assert_eq!(doc.side_scale(south), 50);
    // What is enlarged is at the next larger scale.
    let part = [p(0.0, 0.0), p(900.0, 900.0)];
    let callout = doc
        .transact("Callout", |t| t.create_side_callout(south, "Part", part))
        .unwrap();
    assert_eq!(doc.scale_of(Placed::Section(callout)), 20);

    // On a sheet they have the one scale, however it is changed.
    let viewport = Viewport {
        view: on,
        at: p(100.0, 100.0),
        scale: doc.scale_of(on),
        part: None,
    };
    let sheet = Sheet {
        number: "A1".into(),
        name: "Elevations".into(),
        viewports: vec![viewport],
        ..Default::default()
    };
    let id = doc.transact("Sheet", |t| t.create_sheet(sheet)).unwrap();
    doc.transact("Scale", |t| t.set_side_scale(south, 200))
        .unwrap();
    assert_eq!(doc.sheet(id).unwrap().viewports[0].scale, 200);
    let mut sheet = doc.sheet(id).unwrap().clone();
    sheet.viewports[0].scale = 20;
    doc.transact("Scale", |t| t.set_sheet(id, sheet.clone()))
        .unwrap();
    assert_eq!(doc.side_scale(south), 20);
    // It stays so when it is taken off, or the sheet is deleted.
    let mut empty = sheet.clone();
    empty.viewports.clear();
    doc.transact("Remove", |t| t.set_sheet(id, empty)).unwrap();
    assert_eq!(doc.side_scale(south), 20);
    sheet.viewports[0].scale = 10;
    doc.transact("Back", |t| t.set_sheet(id, sheet)).unwrap();
    doc.transact("Delete", |t| t.delete(id)).unwrap();
    assert!(doc.sheet(id).is_err());
    assert_eq!(doc.side_scale(south), 10);
    for (side, scale) in [(south, 0), (Side::Sheet(id), 20)] {
        assert!(
            doc.transact("Scale", |t| t.set_side_scale(side, scale))
                .is_err()
        );
    }
}
