//! Stairs, ramps and railings as a user draws them.

use paramaxis_core::*;
use paramaxis_tools::*;

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        at: Point2::new(x, y),
        reach: 100.0,
        orthogonal: false,
    }
}

fn document() -> (Document, ElementId) {
    let mut doc = Document::new();
    let level = doc
        .transact("Levels", |t| {
            let level = t.create_level(None, 0.0)?;
            t.create_level(None, 3060.0)?;
            Ok(level)
        })
        .unwrap();
    (doc, level)
}

#[test]
fn a_stair_is_finished_once_it_reaches_the_top() {
    let (mut doc, level) = document();
    let kind = doc.types_in(Category::Stairs)[0];
    let mut tool = StairTool::new(StairSettings::new(kind));
    // 3060 mm in risers of at most 180 takes 17.
    assert_eq!(tool.click(&mut doc, level, &[], at(0.0, 0.0)), Ok(None));
    tool.pointer(&mut doc, level, &[], at(0.0, 1900.0));
    assert_eq!(tool.readout().unwrap().1, "8 risers, 9 to go");
    assert!(tool.preview().is_some());
    assert_eq!(tool.click(&mut doc, level, &[], at(0.0, 1900.0)), Ok(None));
    tool.click(&mut doc, level, &[], at(1200.0, 1900.0))
        .unwrap();
    // Past the top, so it stops where it should.
    let made = tool
        .click(&mut doc, level, &[], at(1200.0, -9000.0))
        .unwrap();
    let stair = made.expect("finished");
    let count = doc.parameter(stair, BuiltIn::RiserCount).unwrap().value;
    assert_eq!(count, Some(Value::Integer(17)));
    assert!(!tool.escape(), "ready for another");
}

#[test]
fn winders_go_back_beside_the_first_run() {
    let (mut doc, level) = document();
    let kind = doc.types_in(Category::Stairs)[0];
    let mut settings = StairSettings::new(kind);
    (settings.winders, settings.width) = (true, 1000.0);
    let mut tool = StairTool::new(settings);
    tool.click(&mut doc, level, &[], at(0.0, 0.0)).unwrap();
    tool.click(&mut doc, level, &[], at(0.0, 5.0 * 270.0))
        .unwrap();
    // Neither quite level with the first run nor quite clear of it.
    tool.click(&mut doc, level, &[], at(960.0, 1200.0)).unwrap();
    let made = tool.click(&mut doc, level, &[], at(1000.0, -9000.0));
    let stair = made.unwrap().expect("finished");
    let count = doc.parameter(stair, BuiltIn::RiserCount).unwrap().value;
    assert_eq!(count, Some(Value::Integer(17)));
    let run = doc.stair_run(stair, 1).unwrap().loops.remove(0);
    for (x, y) in [
        (500.0, 0.0),
        (1500.0, 0.0),
        (500.0, 1350.0),
        (1500.0, 1350.0),
    ] {
        let mut off = run.iter().map(|p| (p.x - x).hypot(p.y - y));
        assert!(off.any(|o| o < 1e-6), "{run:?}");
    }
}

#[test]
fn ramps_go_on_until_they_have_climbed_enough() {
    let (mut doc, level) = document();
    let kind = doc.types_in(Category::Ramps)[0];
    let mut settings = StairSettings::new(kind);
    settings.to_next_level = false;
    settings.height = 500.0;
    let mut tool = StairTool::new(settings);
    tool.click(&mut doc, level, &[], at(0.0, 0.0)).unwrap();
    let ramp = tool.click(&mut doc, level, &[], at(20_000.0, 0.0)).unwrap();
    let extent = doc.plan_extent(ramp.expect("finished"));
    assert!((extent[1].x - 6000.0).abs() < 1e-6, "1 in 12");
}

#[test]
fn railings_take_any_number_of_corners() {
    let (mut doc, level) = document();
    let mut tool = RailingTool::default();
    assert_eq!(tool.finish(&mut doc), Ok(None));
    for (x, y) in [(0.0, 0.0), (2000.0, 0.0), (2000.0, 1000.0)] {
        assert_eq!(tool.click(&mut doc, level, &[], at(x, y)), Ok(None));
    }
    let made = tool.finish(&mut doc).unwrap().unwrap();
    assert_eq!(doc.plan_extent(made).len(), 3);
}

#[test]
fn a_spiral_takes_two_clicks() {
    let (mut doc, level) = document();
    let kind = doc.types_in(Category::Stairs)[0];
    let mut tool = StairTool::new(StairSettings {
        spiral: true,
        ..StairSettings::new(kind)
    });
    assert_eq!(tool.click(&mut doc, level, &[], at(0.0, 0.0)), Ok(None));
    tool.pointer(&mut doc, level, &[], at(900.0, 0.0));
    assert!(tool.preview().is_some());
    let made = tool.click(&mut doc, level, &[], at(900.0, 0.0)).unwrap();
    let count = doc
        .parameter(made.unwrap(), BuiltIn::RiserCount)
        .unwrap()
        .value;
    assert_eq!(count, Some(Value::Integer(17)));
    // Too close to the centre for its width.
    tool.click(&mut doc, level, &[], at(5000.0, 0.0)).unwrap();
    assert!(tool.click(&mut doc, level, &[], at(5200.0, 0.0)).is_err());
}
