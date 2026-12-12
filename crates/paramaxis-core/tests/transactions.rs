//! Spec 2.12 and 4.6: named transactions, undo and redo.

mod common;
use common::*;
use paramaxis_core::*;

fn undo_names(doc: &Document) -> Vec<&str> {
    doc.undo_names().collect()
}

#[test]
fn a_transaction_is_one_undo_step() {
    let mut p = project();
    let empty = p.doc.clone();
    let placement = p.placement(WallExtent::Up(2500.0));
    p.doc
        .transact("Two walls", |t| {
            t.create_wall(&placement)?;
            t.create_wall(&placement)
        })
        .unwrap();
    let full = p.doc.clone();
    assert_eq!(undo_names(&p.doc), ["Two walls", "Levels"]);

    assert_eq!(p.doc.undo(1), 1);
    assert!(p.doc.same_contents(&empty));
    assert_eq!(p.doc.redo_names().collect::<Vec<_>>(), ["Two walls"]);

    assert_eq!(p.doc.redo(1), 1);
    assert!(p.doc.same_contents(&full));
}

#[test]
fn each_chained_wall_segment_is_its_own_step() {
    let mut p = project();
    let corners = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)];
    for pair in corners.windows(2) {
        let mut segment = p.placement(WallExtent::UpToLevel(p.l2));
        segment.line = line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        p.wall(&segment);
    }
    let names = undo_names(&p.doc);
    assert_eq!(
        names,
        ["Wall - Line", "Wall - Line", "Wall - Line", "Levels"]
    );
    p.doc.undo(1);
    assert_eq!(p.doc.instances_of(p.doc.default_wall_type()).len(), 2);
}

#[test]
fn choosing_a_history_entry_undoes_everything_up_to_it() {
    let mut p = project();
    let l2 = p.l2;
    let mut states = vec![p.doc.clone()];
    for z in [3100.0, 3200.0, 3300.0] {
        p.doc
            .transact(&format!("Move to {z}"), |t| t.move_level(l2, z))
            .unwrap();
        states.push(p.doc.clone());
    }
    let chosen = undo_names(&p.doc)
        .iter()
        .position(|n| *n == "Move to 3200")
        .unwrap();
    p.doc.undo(chosen + 1);
    assert!(p.doc.same_contents(&states[1]));
    assert_eq!(
        p.doc.redo_names().collect::<Vec<_>>(),
        ["Move to 3200", "Move to 3300"]
    );
    p.doc.redo(2);
    assert!(p.doc.same_contents(&states[3]));
}

#[test]
fn an_empty_stack_has_nothing_to_undo_or_redo() {
    let mut doc = Document::new();
    assert_eq!(doc.undo_names().next(), None);
    assert_eq!((doc.undo(1), doc.redo(1)), (0, 0));
    doc.transact("Level", |t| t.create_level(None, 0.0))
        .unwrap();
    assert_eq!((doc.undo(99), doc.redo(99)), (1, 1));
}

#[test]
fn a_new_change_clears_redo() {
    let mut p = project();
    let l2 = p.l2;
    p.doc.transact("A", |t| t.move_level(l2, 3100.0)).unwrap();
    p.doc.undo(1);
    p.doc.transact("B", |t| t.move_level(l2, 3200.0)).unwrap();
    assert_eq!(p.doc.redo_names().next(), None);
    assert_eq!(undo_names(&p.doc), ["B", "Levels"]);
}

#[test]
fn a_transaction_that_changes_nothing_leaves_history_alone() {
    let mut p = project();
    let l2 = p.l2;
    p.doc.transact("A", |t| t.move_level(l2, 3100.0)).unwrap();
    p.doc.undo(1);
    p.doc.transact("Nothing", |_| Ok(())).unwrap();
    p.doc
        .transact("There and back", |t| {
            t.move_level(l2, 9000.0)?;
            t.move_level(l2, 3000.0)?;
            let id = t.create_level(Some("Temp"), 1.0)?;
            t.delete(id)
        })
        .unwrap();
    assert_eq!(undo_names(&p.doc), ["Levels"]);
    assert_eq!(p.doc.redo_names().collect::<Vec<_>>(), ["A"]);
}

#[test]
fn errors_and_dropped_transactions_roll_everything_back() {
    let mut p = project();
    let wall = p.wall_to_l2();
    let l2 = p.l2;
    let before = p.doc.clone();

    let failed: Result<()> = p.doc.transact("Fails", |t| {
        t.move_level(l2, 5000.0)?;
        t.delete(wall)?;
        t.create_level(Some("L1"), 0.0).map(|_| ())
    });
    assert_eq!(failed, Err(Error::DuplicateName("L1".into())));
    assert!(p.doc.same_contents(&before));

    let mut dropped = p.doc.begin("Dropped");
    dropped.move_level(l2, 5000.0).unwrap();
    assert_eq!(dropped.elevation(l2), Ok(5000.0));
    drop(dropped);
    assert!(p.doc.same_contents(&before));
    assert_eq!(undo_names(&p.doc), ["Wall - Line", "Levels"]);
}

#[test]
fn a_panic_mid_transaction_rolls_back() {
    let mut p = project();
    let l2 = p.l2;
    let before = p.doc.clone();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut t = p.doc.begin("Panics");
        t.move_level(l2, 5000.0).unwrap();
        std::panic::resume_unwind(Box::new(()));
    }));
    assert!(panicked.is_err());
    assert!(p.doc.same_contents(&before));
}

#[test]
fn ids_are_never_reused_after_undo() {
    let mut p = project();
    let first = p.wall_to_l2();
    p.doc.undo(1);
    let second = p.wall_to_l2();
    assert_ne!(first, second);
}

#[test]
fn clearing_history_keeps_the_model() {
    let mut p = project();
    p.wall_to_l2();
    p.doc.undo(1);
    let before = p.doc.clone();
    p.doc.clear_history();
    assert_eq!((p.doc.undo(1), p.doc.redo(1)), (0, 0));
    assert!(p.doc.same_contents(&before));
}
