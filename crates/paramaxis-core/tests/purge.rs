mod common;

use std::collections::BTreeSet;

use common::project;
use paramaxis_core::*;

#[test]
fn what_nothing_uses_can_be_purged_and_purging_frees_more() {
    let mut p = project();
    let used = p.doc.default_wall_type();
    let wall = p.wall_to_l2();
    let (spare, material) = p
        .doc
        .transact("Spares", |t| {
            let spare = t.duplicate_type(used, "Spare wall")?;
            let material = t.add_material("Spare stone")?;
            Ok((spare, material))
        })
        .unwrap();
    let unused = p.doc.unused();
    let has = |id: ElementId| unused.iter().any(|(u, _)| *u == id);
    assert!(has(spare) && has(material), "{unused:?}");
    assert!(unused.contains(&(spare, "Types")) && unused.contains(&(material, "Materials")));
    // What is used stays, as does a family's last type.
    assert!(!has(used) && !has(wall));
    // Listed in order of kind.
    let kinds: Vec<_> = unused
        .iter()
        .map(|(_, k)| purge::KINDS.iter().position(|x| x == k))
        .collect();
    assert!(kinds.windows(2).all(|w| w[0] <= w[1]));

    // A material that a type uses is not unused, until that type goes.
    p.doc
        .transact("Use", |t| {
            let layer = Layer {
                function: LayerFunction::Structure,
                thickness: 200.0,
                material: Some(material),
                wraps: None,
            };
            t.set_structure(spare, WallStructure::new(vec![], vec![layer], vec![])?)
        })
        .unwrap();
    assert!(!p.doc.unused().iter().any(|(u, _)| *u == material));
    let gone = p
        .doc
        .transact("Purge", |t| t.purge(&BTreeSet::from([spare])))
        .unwrap();
    assert_eq!(gone, 1);
    assert!(
        p.doc.unused().iter().any(|(u, _)| *u == material),
        "freed by the first"
    );
    // Things already gone, or in use, are left alone.
    let gone = p
        .doc
        .transact("Purge", |t| {
            t.purge(&BTreeSet::from([spare, used, material]))
        })
        .unwrap();
    assert_eq!(gone, 1);
    assert!(p.doc.material(material).is_err());
    assert!(p.doc.type_of(wall).is_ok());
}
