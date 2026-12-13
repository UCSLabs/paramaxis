use paramaxis_core::{Document, ElementId, Point2, Side, Stop, Walk};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// Two metres north of the origin and then ten east.
fn walk() -> (Document, ElementId) {
    let mut doc = Document::new();
    let made = doc.transact("Walk", |t| {
        let level = t.create_level(None, 3000.0)?;
        t.create_walk(level, &[p(0.0, 0.0), p(0.0, 2000.0), p(10_000.0, 2000.0)])
    });
    (doc, made.unwrap())
}

fn of(doc: &Document, view: ElementId) -> Walk {
    doc.upright(Some(Side::Model(view))).walk.unwrap()
}

#[test]
fn a_walk_goes_through_its_stops_at_a_walking_pace() {
    let (doc, view) = walk();
    assert_eq!(doc.name(view), Ok("Walkthrough 1"));
    assert!(doc.is_walk(view));
    let walk = of(&doc, view);
    let stops = walk.stops_at();
    assert_eq!((stops[0], stops[2]), (0.0, walk.last()));
    for (stop, at) in walk.stops.iter().zip(&stops) {
        let there = walk.at(*at);
        for i in 0..3 {
            assert!((there.eye[i] - stop.eye[i]).abs() < 1e-6, "{there:?}");
        }
        assert_eq!(there.eye[2], 4700.0);
    }
    // It sets off north and ends looking east.
    let near = |(a, b): (f64, f64), (c, d): (f64, f64)| (a - c).hypot(b - d) < 1e-6;
    assert!(near(walk.at(0.0).ahead(), (0.0, 1.0)));
    assert!(near(walk.at(walk.last()).ahead(), (1.0, 0.0)));
    // Twelve metres and a right angle, at about 1.4 metres a second.
    let seconds = walk.last() / f64::from(walk.per_second);
    assert!((9.0..11.0).contains(&seconds), "{seconds}");
    // It never jumps, nor turns the long way round.
    let all: Vec<_> = (0..walk.frames).map(|i| walk.at(f64::from(i))).collect();
    for pair in all.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let moved = (a.eye[0] - b.eye[0]).hypot(a.eye[1] - b.eye[1]);
        assert!(moved < 120.0 && (a.yaw - b.yaw).abs() < 0.1, "{a:?} {b:?}");
    }
    let again = Document::from_file(&doc.to_file()).unwrap();
    assert_eq!(of(&again, view), walk);
}

#[test]
fn stops_are_moved_added_and_taken_away() {
    let (mut doc, view) = walk();
    let walk = of(&doc, view);
    let aside = Stop {
        eye: [5000.0, 3000.0, 5000.0],
        yaw: 1.0,
        pitch: 0.2,
    };
    let middle = walk.last() * 0.6;
    assert_eq!(walk.stop_near(middle), None);
    let (more, i) = walk.with_stop(middle, aside);
    assert_eq!((more.stops.len(), i), (4, 2));
    let there = more.at(more.stops_at()[2]);
    assert!((there.eye[1] - 3000.0).abs() < 1e-6 && (there.pitch - 0.2).abs() < 1e-6);
    let (moved, i) = more.with_stop(0.2, aside);
    assert_eq!((moved.stops.len(), i, moved.stops[0]), (4, 0, aside));
    assert_eq!(more.without_stop(2), Some(walk.clone()));
    let least = walk.without_stop(1).unwrap();
    assert_eq!(least.without_stop(0), None);

    doc.transact("Change", |t| t.set_walk(view, more.clone()))
        .unwrap();
    assert_eq!(of(&doc, view), more);
    doc.undo(1);
    assert_eq!(of(&doc, view), walk);
    for bad in [
        Walk {
            frames: 1,
            ..walk.clone()
        },
        Walk {
            per_second: 0,
            ..walk.clone()
        },
        Walk {
            stops: vec![aside],
            ..walk.clone()
        },
    ] {
        assert!(
            doc.transact("Bad", |t| t.set_walk(view, bad.clone()))
                .is_err()
        );
    }
}

#[test]
fn a_camera_stands_where_it_is_put() {
    let mut doc = Document::new();
    let view = doc.transact("Camera", |t| {
        let level = t.create_level(None, 0.0)?;
        assert!(t.create_camera(level, p(1.0, 1.0), p(1.0, 1.0)).is_err());
        t.create_camera(level, p(0.0, 0.0), p(3000.0, 4000.0))
    });
    let saved = doc.upright(Some(Side::Model(view.unwrap()))).saved.unwrap();
    assert_eq!(
        (saved.target, saved.distance),
        ([3000.0, 4000.0, 1700.0], 5000.0)
    );
    let eye = Stop::of(&saved).eye;
    assert!(eye[0].abs() < 1e-6 && eye[1].abs() < 1e-6 && eye[2] == 1700.0);
}

#[test]
fn stops_are_moved_turned_and_added_on_plan() {
    let mut doc = Document::new();
    let id = doc.transact("Walk", |t| {
        let level = t.create_level(None, 0.0)?;
        t.create_walk(level, &[p(0.0, 0.0), p(5000.0, 0.0), p(10_000.0, 0.0)])
    });
    let walk = of(&doc, id.unwrap());

    // Those that look where they go still do, and others stay as they are.
    let aside = walk.moved_stop(1, p(5000.0, 5000.0));
    assert_eq!(aside.stops[1].eye, [5000.0, 5000.0, 1700.0]);
    let (x, y) = aside.stops[0].ahead();
    assert!((x - y).abs() < 1e-9 && x > 0.7);
    assert!(aside.stops[2].ahead().1 < -0.7);
    let turned = walk.turned_stop(0, p(0.0, 900.0));
    assert!((turned.stops[0].ahead().1 - 1.0).abs() < 1e-9);
    let after = turned.moved_stop(1, p(5000.0, 5000.0));
    assert_eq!(after.stops[0], turned.stops[0]);

    // One more on the way changes nothing until it is moved.
    let (more, i) = walk.split(walk.last() / 4.0);
    assert_eq!((more.stops.len(), i), (4, 1));
    assert!(more.stops[1].eye[0] > 1000.0 && more.stops[1].eye[0] < 4000.0);
    assert!(more.path().iter().all(|p| p.y.abs() < 1e-6));
    assert_eq!(walk.split(0.0), (walk.clone(), 0));
    // Turning to look at where it stands does nothing.
    assert_eq!(walk.turned_stop(0, p(0.0, 0.0)), walk);
}
