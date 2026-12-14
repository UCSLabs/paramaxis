mod common;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// Three quarters of a square.
fn corner() -> Loop {
    let all = [
        (0.0, 0.0),
        (4000.0, 0.0),
        (4000.0, 2000.0),
        (2000.0, 2000.0),
        (2000.0, 4000.0),
        (0.0, 4000.0),
    ];
    all.map(|(x, y)| at(x, y)).into()
}

fn plan(p: &Project) -> ElementId {
    p.doc.views()[0].0
}

#[test]
fn plans_are_cropped_to_any_outline() {
    let mut p = project();
    let view = plan(&p);
    p.doc
        .transact("Crop", |t| t.set_crop_shape(view, corner()))
        .unwrap();
    assert_eq!(p.doc.crop(view), Some([at(0.0, 0.0), at(4000.0, 4000.0)]));
    assert_eq!(p.doc.crop_shape(view), Some(&corner()));
    // Made to fit something else, it keeps its shape.
    let to = [at(1000.0, 0.0), at(9000.0, 2000.0)];
    p.doc
        .transact("Stretch", |t| t.stretch_crop(view, to))
        .unwrap();
    let shape = p.doc.crop_shape(view).unwrap();
    assert_eq!(p.doc.crop(view), Some(to));
    assert_eq!(
        (shape[3], shape[2]),
        (at(5000.0, 1000.0), at(9000.0, 1000.0))
    );
    // Off for now, and then a plain one again.
    p.doc
        .transact("Off", |t| t.set_crop_off(view, true))
        .unwrap();
    assert!(p.doc.crop_shape(view).is_none() && p.doc.stored_crop_shape(view).is_some());
    p.doc
        .transact("Plain", |t| t.set_crop(view, Some(to)))
        .unwrap();
    assert!(p.doc.stored_crop_shape(view).is_none());
    // One that crosses itself is not an outline.
    let crossed = vec![
        at(0.0, 0.0),
        at(4000.0, 4000.0),
        at(4000.0, 0.0),
        at(0.0, 4000.0),
    ];
    let made = p.doc.transact("No", |t| t.set_crop_shape(view, crossed));
    assert!(made.is_err());
    let round = (0..65).map(|i| f64::from(i) / 65.0 * std::f64::consts::TAU);
    let round: Loop = round
        .map(|a| at(4000.0 * a.cos(), 4000.0 * a.sin()))
        .collect();
    let made = p.doc.transact("No", |t| t.set_crop_shape(view, round));
    assert!(made.unwrap_err().to_string().contains("64 corners at most"));
    assert_eq!(p.doc.crop(view), Some(to), "as it was");
}

#[test]
fn callouts_and_elevations_have_shapes_of_their_own() {
    let mut p = project();
    let south = Side::Facing(Facing::South);
    let view = plan(&p);
    let mut made = None;
    p.doc
        .transact("Crop", |t| {
            t.set_crop_shape(view, corner())?;
            t.set_side_crop_shape(south, corner())?;
            let part = [at(0.0, 0.0), at(1000.0, 1000.0)];
            let name = "Enlarged";
            made = Some((
                t.create_callout(view, name, part)?,
                t.create_side_callout(south, name, part)?,
            ));
            Ok(())
        })
        .unwrap();
    let (callout, side) = made.unwrap();
    assert!(p.doc.stored_crop_shape(callout).is_none());
    assert!(
        p.doc
            .upright(Some(Side::Section(side)))
            .crop_shape
            .is_none()
    );
    let upright = p.doc.upright(Some(south));
    assert!(upright.keeps([1000.0, 3000.0]) && !upright.keeps([3000.0, 3000.0]));
    // One of 3D has only a frame.
    let mut whole = p.doc.upright(None);
    whole.shape_crop(corner());
    assert!(p.doc.transact("No", |t| t.set_upright(whole)).is_err());
    let copy = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(copy.upright(Some(south)).crop_shape, Some(corner()));
}
