mod common;

use common::{line, project};
use paramaxis_core::*;

#[test]
fn scope_boxes_crop_the_views_that_use_them() {
    let mut p = project();
    let views: Vec<_> = p
        .doc
        .views()
        .into_iter()
        .map(|(id, _)| id)
        .take(2)
        .collect();
    let corners = [Point2::new(5000.0, 4000.0), Point2::new(-1000.0, -2000.0)];
    let scope = p
        .doc
        .transact("Scope", |t| {
            let scope = t.create_scope_box(None, corners)?;
            for view in &views {
                t.set_view_scope_box(*view, Some(scope))?;
            }
            Ok(scope)
        })
        .unwrap();
    assert_eq!(p.doc.name(scope).unwrap(), "Scope Box 1");
    let low = [Point2::new(-1000.0, -2000.0), Point2::new(5000.0, 4000.0)];
    for view in &views {
        assert_eq!(p.doc.crop(*view), Some(low));
        assert_eq!(p.doc.view_scope_box(*view), Some(scope));
    }
    assert_eq!(p.doc.views_in_scope_box(scope), views);
    // Moving the box moves both crops.
    p.doc
        .transact("Move", |t| {
            t.transform(&[scope].into(), &Transform::translation(1000.0, 0.0))
        })
        .unwrap();
    let moved = [Point2::new(0.0, -2000.0), Point2::new(6000.0, 4000.0)];
    for view in &views {
        assert_eq!(p.doc.crop(*view), Some(moved));
    }
    // Turned a quarter, it is still square to the plan.
    p.doc
        .transact("Turn", |t| {
            let turn = Transform::rotation(Point2::new(0.0, 0.0), std::f64::consts::FRAC_PI_2);
            t.transform(&[scope].into(), &turn)
        })
        .unwrap();
    let [a, b] = p.doc.crop(views[0]).unwrap();
    assert!(
        (a.x - -4000.0).abs() < 1e-6 && (b.y - 6000.0).abs() < 1e-6,
        "{a:?} {b:?}"
    );
    // Its height is a parameter, and its name its own.
    p.doc
        .transact("Height", |t| {
            t.set_parameter(scope, BuiltIn::ScopeHeight, Value::Length(20000.0))?;
            t.rename(scope, "East wing")
        })
        .unwrap();
    assert_eq!(p.doc.scope_box_height(scope).unwrap(), 20000.0);
    // A crop of the view's own frees it from the box.
    let own = [Point2::new(0.0, 0.0), Point2::new(100.0, 100.0)];
    p.doc
        .transact("Own", |t| t.set_crop(views[1], Some(own)))
        .unwrap();
    assert_eq!(p.doc.view_scope_box(views[1]), None);
    assert_eq!(p.doc.crop(views[1]), Some(own));
    // Kept in a file.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.crop(views[0]), p.doc.crop(views[0]));
    assert_eq!(again.view_scope_box(views[0]), Some(scope));
    // Deleted, the view keeps the crop it gave.
    let kept = p.doc.crop(views[0]);
    p.doc.transact("Delete", |t| t.delete(scope)).unwrap();
    assert_eq!(p.doc.view_scope_box(views[0]), None);
    assert_eq!(p.doc.crop(views[0]), kept);
    assert!(p.doc.scope_boxes().is_empty());
    let _ = line;
}

#[test]
fn grids_and_3d_views_keep_within_scope_boxes() {
    let mut p = project();
    let (scope, grid) = p
        .doc
        .transact("Scope", |t| {
            let scope =
                t.create_scope_box(None, [Point2::new(0.0, 0.0), Point2::new(6000.0, 4000.0)])?;
            let grid = t.create_grid(None, line(-5000.0, 2000.0, 20000.0, 2000.0))?;
            t.set_parameter(grid, BuiltIn::ScopeBox, Value::Element(Some(scope)))?;
            t.set_upright_scope_box(None, Some(scope))?;
            Ok((scope, grid))
        })
        .unwrap();
    // The grid is drawn only across the box, though it is as long as ever.
    let shown = p.doc.grids_shown();
    let (_, drawn) = shown.iter().find(|(id, _)| *id == grid).unwrap();
    assert_eq!((drawn.start.x, drawn.end.x), (0.0, 6000.0));
    assert_eq!(
        p.doc
            .grids()
            .iter()
            .find(|(id, _)| *id == grid)
            .unwrap()
            .1
            .start
            .x,
        -5000.0
    );
    assert_eq!(p.doc.grid_scope_box(grid), Some(scope));
    // The 3D view is cut to the box, from the lowest level up its height.
    let cut = p.doc.upright(None).section_box.unwrap();
    let low = p.doc.elevation(p.l1).unwrap();
    assert_eq!(cut.low, [0.0, 0.0, low]);
    assert_eq!(cut.high[2], low + p.doc.scope_box_height(scope).unwrap());
    // Moved, both follow.
    p.doc
        .transact("Move", |t| {
            t.transform(&[scope].into(), &Transform::translation(1000.0, 0.0))
        })
        .unwrap();
    assert_eq!(p.doc.upright(None).section_box.unwrap().low[0], 1000.0);
    let shown = p.doc.grids_shown();
    assert_eq!(
        shown.iter().find(|(id, _)| *id == grid).unwrap().1.start.x,
        1000.0
    );
    // Gone, the grid is whole again and the view keeps its cut.
    let again = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(again.upright_scope_box(None), Some(scope));
    p.doc.transact("Delete", |t| t.delete(scope)).unwrap();
    assert_eq!(p.doc.grid_scope_box(grid), None);
    let shown = p.doc.grids_shown();
    assert_eq!(
        shown.iter().find(|(id, _)| *id == grid).unwrap().1.start.x,
        -5000.0
    );
    assert_eq!(p.doc.upright(None).section_box.unwrap().low[0], 1000.0);
}
