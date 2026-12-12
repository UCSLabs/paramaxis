//! Grids and sections, and how they and levels are named.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

#[test]
fn grid_names_carry_on_from_the_last() {
    let mut p = project();
    let mut x = 0.0;
    let mut add = |name: Option<&str>| {
        x += 1000.0;
        let at = line(x, 0.0, x, 5000.0);
        let id = p.doc.transact("Grid", |t| t.create_grid(name, at)).unwrap();
        p.doc.name(id).unwrap().to_string()
    };
    assert_eq!([add(None), add(None)], ["1", "2"]);
    assert_eq!([add(Some("A")), add(None), add(None)], ["A", "B", "C"]);
    assert_eq!([add(Some("Z")), add(None), add(None)], ["Z", "AA", "AB"]);
    assert_eq!([add(Some("X9")), add(None)], ["X9", "X10"]);
    assert_eq!(p.doc.grids().len(), 10);
    // Levels, grids and sections each have names of their own.
    let same = p.doc.transact("L1", |t| {
        t.create_grid(Some("L1"), line(0.0, 0.0, 9.0, 0.0))
    });
    assert!(same.is_ok());
    let taken = p
        .doc
        .transact("2", |t| t.create_grid(Some("2"), line(0.0, 0.0, 9.0, 0.0)));
    assert_eq!(taken, Err(Error::DuplicateName("2".into())));
}

#[test]
fn grids_move_copy_and_rename() {
    let mut p = project();
    let id = p
        .doc
        .transact("Grid", |t| t.create_grid(None, line(0.0, 0.0, 0.0, 5000.0)))
        .unwrap();
    let ids = BTreeSet::from([id]);
    let right = Transform::translation(3000.0, 0.0);
    let copy = p.doc.transact("Copy", |t| t.copy(&ids, &right)).unwrap()[0];
    assert_eq!(p.doc.name(copy), Ok("2"));
    assert_eq!(p.doc.grids()[1].1, line(3000.0, 0.0, 3000.0, 5000.0));
    p.set(copy, BuiltIn::Name, Value::Text("East".into()))
        .unwrap();
    assert_eq!(p.value(copy, BuiltIn::Name), Value::Text("East".into()));
    assert!(p.set(copy, BuiltIn::Name, Value::Text("1".into())).is_err());
    assert!(p.doc.elevation(id).is_err());
    p.doc.transact("Delete", |t| t.delete(id)).unwrap();
    assert_eq!(p.doc.grids().len(), 1);
}

#[test]
fn sections_flip_and_mirror() {
    let mut p = project();
    let cut = line(0.0, 0.0, 5000.0, 0.0);
    let id = p
        .doc
        .transact("Section", |t| t.create_section(cut, 8000.0))
        .unwrap();
    assert_eq!(p.doc.name(id), Ok("Section 1"));
    assert_eq!(p.doc.section_cut(id), Ok((cut, 8000.0)));
    p.doc.transact("Flip", |t| t.flip_section(id)).unwrap();
    assert_eq!(
        p.doc.section_cut(id).unwrap().0,
        line(5000.0, 0.0, 0.0, 0.0)
    );
    p.doc.undo(1);
    // Mirrored in its own line it must look the other way.
    let mirror = Transform::mirror(cut).unwrap();
    p.doc
        .transact("Mirror", |t| t.transform(&BTreeSet::from([id]), &mirror))
        .unwrap();
    assert_eq!(
        p.doc.section_cut(id).unwrap().0,
        line(5000.0, 0.0, 0.0, 0.0)
    );
    p.set(id, BuiltIn::FarClip, Value::Length(3000.0)).unwrap();
    assert_eq!(p.doc.sections(), [id]);
    for bad in [0.0, -1.0, f64::INFINITY] {
        assert!(p.set(id, BuiltIn::FarClip, Value::Length(bad)).is_err());
    }
}
