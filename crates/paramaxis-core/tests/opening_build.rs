//! What doors and windows with no parts of their own are built of.

mod common;

use common::project;
use paramaxis_core::*;

fn volume(p: &OpeningPart) -> f64 {
    let size = |[a, b]: [f64; 2]| b - a;
    size(p.along) * size(p.up) * size(p.depth)
}

fn built(design: Design, make: &OpeningMake) -> Vec<OpeningPart> {
    design.parts([0.0, 1800.0], [0.0, 2100.0], 200.0, false, make)
}

#[test]
fn every_design_fits_its_opening_with_nothing_twice() {
    let busy = OpeningMake {
        frame_width: 70.0,
        frame_depth: 90.0,
        setback: 30.0,
        panes: [3, 4],
    };
    for design in Design::ALL {
        for make in [OpeningMake::default(), busy] {
            let parts = built(design, &make);
            assert!(parts.len() >= 3, "{design:?}");
            let depths = make.depths(200.0);
            for p in &parts {
                assert!(
                    p.along[0] > -1e-9 && p.along[1] < 1800.0 + 1e-9,
                    "{design:?}"
                );
                assert!(p.up[0] > -1e-9 && p.up[1] < 2100.0 + 1e-9, "{design:?}");
                assert!(p.depth[0] > depths[0] - 1e-9 && p.depth[1] < depths[1] + 1e-9);
                assert!(volume(p) > 0.0, "{design:?} {p:?}");
            }
            let solid: Vec<_> = parts.iter().filter(|p| p.piece != Piece::Glass).collect();
            for (i, a) in solid.iter().enumerate() {
                for b in &solid[..i] {
                    let over = |x: [f64; 2], y: [f64; 2]| x[0].max(y[0]) < x[1].min(y[1]) - 1e-9;
                    let meets = over(a.along, b.along) && over(a.up, b.up);
                    assert!(!(meets && over(a.depth, b.depth)), "{design:?} {a:?} {b:?}");
                }
            }
            let glazed = parts.iter().any(|p| p.piece == Piece::Glass);
            assert_eq!(glazed, design.is_glazed(), "{design:?}");
        }
    }
}

#[test]
fn frames_have_sizes_and_windows_have_bars() {
    let make = OpeningMake {
        frame_depth: 100.0,
        setback: 25.0,
        panes: [2, 3],
        ..OpeningMake::default()
    };
    assert_eq!(make.depths(200.0), [0.125, 0.625]);
    // One that is deeper than its wall is as deep as that.
    assert_eq!(make.depths(80.0), [0.0, 1.0]);
    let usual = OpeningMake::default();
    let [from, to] = usual.depths(200.0);
    assert!((from - 0.2).abs() < 1e-9 && (to - 0.8).abs() < 1e-9);
    let count = |make| built(Design::FixedWindow, make).len();
    // One bar up the middle, and two across on each side of it.
    assert_eq!(count(&make), count(&usual) + 1 + 4);
}

#[test]
fn types_say_how_big_their_frames_are() {
    let mut p = project();
    let made = p.doc.transact("Families", |t| {
        let kind = |t: &mut Transaction<'_>, design: Design| {
            let family = t.load_design(design.name(), design)?;
            t.create_type(family, "Usual")
        };
        Ok([kind(t, Design::SashWindow)?, kind(t, Design::GarageDoor)?])
    });
    let [sash, garage] = made.unwrap();
    assert_eq!(p.doc.opening_make(sash), OpeningMake::default());
    let mut set = |id, b: BuiltIn, value| p.doc.transact("Set", |t| t.set_parameter(id, b, value));
    set(sash, BuiltIn::FrameWidth, Value::Length(70.0)).unwrap();
    set(sash, BuiltIn::PanesUp, Value::Integer(3)).unwrap();
    for (b, wrong) in [
        (BuiltIn::FrameWidth, Value::Length(0.0)),
        (BuiltIn::FrameDepth, Value::Length(-1.0)),
        (BuiltIn::PanesUp, Value::Integer(0)),
        (BuiltIn::PanesAcross, Value::Integer(13)),
    ] {
        assert!(set(sash, b, wrong).is_err(), "{b:?}");
    }
    // Where there is no glass there are no panes.
    assert!(set(garage, BuiltIn::PanesUp, Value::Integer(2)).is_err());
    let oak = p.doc.transact("Oak", |t| t.add_material("Oak")).unwrap();
    let of = Value::Material(Some(oak));
    p.doc
        .transact("Set", |t| t.set_parameter(sash, BuiltIn::FrameMaterial, of))
        .unwrap();

    let same = OpeningMake {
        frame_width: 70.0,
        panes: [1, 3],
        ..OpeningMake::default()
    };
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.opening_make(sash), same);
    // Files of families have all that too.
    let file = p
        .doc
        .family_to_file(p.doc.family_of(sash).unwrap())
        .unwrap();
    let mut other = project();
    let family = other
        .doc
        .transact("Load", |t| t.load_family_file(&file))
        .unwrap();
    let kind = other.doc.types_of(family)[0];
    assert_eq!(other.doc.opening_make(kind), same);
    assert_eq!(other.doc.design_of(family), Some(Design::SashWindow));
    assert_eq!(other.doc.family_to_file(family).unwrap(), file);
}
