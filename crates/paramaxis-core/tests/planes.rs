//! Work planes, and lines drawn on them.

use paramaxis_core::BuiltIn;
use paramaxis_core::{
    BuildingModel, Category, Document, ElementId, Error, Line2, ParameterId, Point2, Surface,
    Transform, Value, WallExtent, WallPlacement, WorkPlane,
};

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn close(a: &[(Point2, f64)], b: &[(f64, f64, f64)]) -> bool {
    let near = |((p, z), q): (&(Point2, f64), &(f64, f64, f64))| {
        (p.x - q.0).abs() < 1e-6 && (p.y - q.1).abs() < 1e-6 && (z - q.2).abs() < 1e-6
    };
    a.len() == b.len() && a.iter().zip(b).all(near)
}

/// A level at 3 m, and a plane that runs north at x = 2 m.
fn setting() -> (Document, ElementId, ElementId) {
    let mut doc = Document::new();
    let (level, plane) = doc
        .transact("Start", |t| {
            let level = t.create_level(None, 3000.0)?;
            let line = Line2::new(p(2000.0, 0.0), p(2000.0, 5000.0));
            Ok((level, t.create_reference_plane(Some("Side"), line)?))
        })
        .unwrap();
    (doc, level, plane)
}

#[test]
fn lines_stay_on_the_plane_they_were_drawn_on() {
    let (mut doc, level, plane) = setting();
    let points = vec![p(500.0, 1000.0), p(1500.0, 2000.0)];
    let (flat, upright) = doc
        .transact("Lines", |t| {
            Ok((
                t.create_model_line(WorkPlane::Level(level), points.clone(), false)?,
                t.create_model_line(WorkPlane::Datum(plane), points.clone(), false)?,
            ))
        })
        .unwrap();
    let at = |doc: &Document, id| doc.model_line_points(id).unwrap();
    assert!(close(
        &at(&doc, flat),
        &[(500.0, 1000.0, 3000.0), (1500.0, 2000.0, 3000.0)]
    ));
    assert!(close(
        &at(&doc, upright),
        &[(2000.0, 500.0, 1000.0), (2000.0, 1500.0, 2000.0)]
    ));
    let mut model = BuildingModel::new(&doc);
    doc.take_changes();
    // Both follow.
    let height = ParameterId::from(BuiltIn::Elevation);
    doc.transact("Raise", |t| {
        t.set_parameter(level, height, Value::Length(3500.0))
    })
    .unwrap();
    doc.transact("Move", |t| {
        t.transform(&[plane].into(), &Transform::translation(100.0, 50.0))
    })
    .unwrap();
    let changes = doc.take_changes();
    let touched = model.update(&doc, Some(&changes));
    assert!(touched.contains(&upright) && touched.contains(&flat));
    let shown = model.components()[&upright].strokes.clone();
    assert!(close(
        &shown[0],
        &[(2100.0, 550.0, 1000.0), (2100.0, 1550.0, 2000.0)]
    ));
    assert_eq!(model.components()[&flat].extent(), (3500.0, 3500.0));
    assert_eq!(model.components(), BuildingModel::new(&doc).components());
    // They cannot be without what they are drawn on.
    doc.transact("Delete", |t| t.delete(plane)).unwrap();
    assert!(doc.model_line(upright).is_err() && doc.model_line(flat).is_ok());
    let changes = doc.take_changes();
    model.update(&doc, Some(&changes));
    assert!(!model.components().contains_key(&upright));
    doc.undo(1);
    assert!(doc.model_line(upright).is_ok());
}

#[test]
fn moving_and_copying_keeps_lines_on_their_planes() {
    let (mut doc, _, plane) = setting();
    let points = vec![p(0.0, 0.0), p(1000.0, 2000.0)];
    let line = doc
        .transact("Line", |t| {
            t.create_model_line(WorkPlane::Datum(plane), points, true)
        })
        .unwrap();
    let by = Transform::translation(700.0, 300.0);
    // By itself it can only slide along the plane.
    doc.transact("Move", |t| t.transform(&[line].into(), &by))
        .unwrap();
    let here = [(2000.0, 300.0, 0.0), (2000.0, 1300.0, 2000.0)];
    assert!(close(&doc.model_line_points(line).unwrap(), &here));
    // With the plane it goes just as far as that does.
    doc.transact("Move", |t| t.transform(&[line, plane].into(), &by))
        .unwrap();
    let there = [(2700.0, 600.0, 0.0), (2700.0, 1600.0, 2000.0)];
    assert!(close(&doc.model_line_points(line).unwrap(), &there));
    let copies = doc
        .transact("Copy", |t| t.copy(&[line, plane].into(), &by))
        .unwrap();
    let copy = copies.iter().find(|c| doc.model_line(**c).is_ok()).unwrap();
    let other = doc.model_line(*copy).unwrap().plane;
    assert!(matches!(other, WorkPlane::Datum(id) if copies.contains(&id)));
    let there = [(3400.0, 900.0, 0.0), (3400.0, 1900.0, 2000.0)];
    assert!(close(&doc.model_line_points(*copy).unwrap(), &there));
}

#[test]
fn planes_are_found_on_what_is_there() {
    let (mut doc, level, plane) = setting();
    let kind = doc.default_wall_type();
    let line = Line2::new(p(0.0, 0.0), p(4000.0, 0.0));
    let wall = doc
        .transact("Wall", |t| {
            t.create_wall(&WallPlacement::new(
                kind,
                level,
                line,
                WallExtent::Up(3000.0),
            ))
        })
        .unwrap();
    let WorkPlane::Upright(face) = doc.plane_of(wall).unwrap() else {
        panic!("walls stand up");
    };
    assert!((face.start.y.abs() - 100.0).abs() < 1e-6);
    assert_eq!(doc.plane_of(level), Ok(WorkPlane::Level(level)));
    assert_eq!(
        doc.plane_name(&WorkPlane::Datum(plane)),
        "Reference plane: Side"
    );
    assert_eq!(
        doc.surface(&WorkPlane::Level(level)),
        Ok(Surface::Flat(3000.0))
    );
    assert_eq!(doc.work_planes().len(), doc.levels().len() + 1);
    assert!(doc.surface(&WorkPlane::Level(plane)).is_err());
    assert!(doc.surface(&WorkPlane::Datum(level)).is_err());
}

#[test]
fn lines_are_dashed_and_put_on_other_planes() {
    let (mut doc, level, plane) = setting();
    let points = vec![p(0.0, 0.0), p(1000.0, 0.0), p(1000.0, 500.0)];
    let line = doc
        .transact("Line", |t| {
            t.create_model_line(WorkPlane::Level(level), points, false)
        })
        .unwrap();
    let strokes = |doc: &Document| BuildingModel::new(doc).components()[&line].strokes.clone();
    assert_eq!(strokes(&doc).len(), 2);
    let length = |doc: &Document| doc.parameter(line, BuiltIn::Length).unwrap().value;
    assert_eq!(length(&doc), Some(Value::Length(1500.0)));
    let dashed = ParameterId::from(BuiltIn::IsDashed);
    doc.transact("Dash", |t| {
        t.set_parameter(line, dashed, Value::YesNo(true))
    })
    .unwrap();
    // Dashes go on round the corner.
    let drawn = strokes(&doc);
    let total: f64 = drawn
        .iter()
        .map(|[a, b]| Line2::new(a.0, b.0).length())
        .sum();
    assert!(
        drawn.len() == 6 && (total - 1000.0).abs() < 1e-6,
        "{drawn:?}"
    );
    let wrong = doc.transact("Turn", |t| t.set_work_plane(line, WorkPlane::Datum(plane)));
    assert!(matches!(wrong, Err(Error::InvalidValue(_))));
    doc.transact("Lift", |t| t.set_work_plane(line, WorkPlane::Flat(900.0)))
        .unwrap();
    assert_eq!(doc.elevation(line), Ok(900.0));
    let short = doc.transact("Short", |t| {
        t.create_model_line(
            WorkPlane::Level(level),
            vec![p(0.0, 0.0), p(0.2, 0.0)],
            false,
        )
    });
    assert!(short.is_err());
    assert_eq!(doc.category(line), Ok(Category::Lines));
}

#[test]
fn lines_are_drawn_in_styles() {
    use paramaxis_core::{Draft, Graphics, LinePattern, ObjectStyle, Upright};
    let (mut doc, level, _) = setting();
    assert_eq!(doc.line_styles().len(), 8);
    let view = doc.views()[0].0;
    let points = vec![p(0.0, 0.0), p(900.0, 0.0)];
    let wavy = Graphics {
        weight: Some(9),
        pattern: Some(LinePattern::Dotted),
        ..Graphics::default()
    };
    let (line, detail, spot, style) = doc
        .transact("Lines", |t| {
            let line = t.create_model_line(WorkPlane::Level(level), points.clone(), true)?;
            let dashed = false;
            let detail = t.create_draft(
                view,
                Draft::Line {
                    points,
                    dashed,
                    bulges: vec![],
                },
            )?;
            let spot = t.create_draft(
                view,
                Draft::Spot {
                    at: p(0.0, 0.0),
                    says: paramaxis_core::SpotSays::Height,
                },
            )?;
            let style = t.create_line_style("Fence", None)?;
            t.set_line_style(style, wavy)?;
            Ok((line, detail, spot, style))
        })
        .unwrap();
    let look = |doc: &Document, id| {
        let model = BuildingModel::new(doc);
        let look = doc.look(view, &model).unwrap();
        look.of(id).unwrap()
    };
    assert!(
        doc.look(view, &BuildingModel::new(&doc))
            .unwrap()
            .is_plain()
    );
    doc.transact("Style", |t| {
        t.style_lines(&[line, detail].into(), Some(style))
    })
    .unwrap();
    assert_eq!((look(&doc, line), look(&doc, detail)), (wavy, wavy));
    assert_eq!(look(&doc, spot), Graphics::default());
    assert_eq!(doc.lines_with(style), 2);
    // Elevations and 3D views have it as well.
    let upright = Upright::default();
    let painted = doc.painted(&upright, &BuildingModel::new(&doc)).paints;
    assert_eq!(painted.get(&line), Some(&wavy));
    // What the style leaves out comes from the category.
    let red = Some(paramaxis_core::Color { r: 200, g: 0, b: 0 });
    doc.transact("Category", |t| {
        let graphics = Graphics {
            color: red,
            weight: Some(1),
            ..Graphics::default()
        };
        let style = ObjectStyle {
            graphics,
            material: None,
        };
        t.set_object_style(Category::Lines, None, style)
    })
    .unwrap();
    assert_eq!(look(&doc, line), Graphics { color: red, ..wavy });

    // Through its parameter, and only for lines.
    let named = ParameterId::from(BuiltIn::LineStyle);
    let hidden = doc.line_styles()[3];
    doc.transact("Set", |t| {
        t.set_parameter(detail, named, Value::Element(Some(hidden)))
    })
    .unwrap();
    assert_eq!(
        doc.parameter(detail, named).unwrap().value,
        Some(Value::Element(Some(hidden)))
    );
    let wrong = doc.transact("Spot", |t| t.style_lines(&[spot].into(), Some(style)));
    assert!(matches!(wrong, Err(Error::InvalidValue(_))));
    let wrong = doc.transact("Level", |t| t.style_lines(&[line].into(), Some(level)));
    assert!(wrong.is_err());

    // Built-in ones stay, and others leave lines as usual when they go.
    let builtin = doc.transact("T", |t| t.rename(hidden, "Unseen"));
    assert!(matches!(builtin, Err(Error::Locked(_))));
    assert!(doc.transact("T", |t| t.delete(hidden)).is_err());
    let taken = doc.transact("T", |t| t.rename(style, "Hidden"));
    assert_eq!(taken, Err(Error::DuplicateName("Hidden".into())));
    doc.transact("T", |t| t.rename(style, "Hedge")).unwrap();
    assert_eq!(doc.name(style), Ok("Hedge"));
    let again = Document::from_file(&doc.to_file()).unwrap();
    assert_eq!(again.style_of_line(line), Some(style));
    doc.transact("T", |t| t.delete(style)).unwrap();
    assert_eq!(doc.style_of_line(line), None);
    assert!(doc.model_line(line).unwrap().dashed);
}

#[test]
fn projects_have_line_patterns_and_weights_of_their_own() {
    use paramaxis_core::{
        CategoryKind, FilterUse, Graphics, LineMark, LinePattern, ObjectStyle, OwnLinePattern,
        PENS, Upright, ViewFilter,
    };
    let (mut doc, ..) = setting();
    let view = doc.views()[0].0;
    let fence = OwnLinePattern {
        name: "Fence".into(),
        marks: vec![
            LineMark::Dash(5.0),
            LineMark::Space(1.0),
            LineMark::Dot,
            LineMark::Space(1.0),
        ],
    };
    let id = doc
        .transact("Pattern", |t| t.add_line_pattern(fence.clone()))
        .unwrap();
    let own = LinePattern::Own(id);
    assert_eq!(doc.line_patterns().len(), 6);
    assert_eq!(doc.pens(100).dashes(own).paper, [5.0, 1.0, 0.3, 1.0]);
    assert!(doc.pens(100).dashes(LinePattern::Solid).is_solid());
    // However large its number, it can go by way of the graphics card.
    for pattern in LinePattern::ALL.into_iter().chain([own]) {
        assert_eq!(
            LinePattern::from_code(LinePattern::code(Some(pattern))),
            Some(pattern)
        );
    }
    assert_eq!(LinePattern::from_code(LinePattern::code(None)), None);

    // What cannot be drawn is refused.
    use LineMark::{Dash, Dot, Space};
    let wrong = [
        vec![],
        vec![Dash(1.0)],
        vec![Space(1.0), Dash(1.0)],
        vec![Dash(1.0), Dot],
        vec![Dash(0.0), Space(1.0)],
        vec![Dash(1.0), Space(f64::NAN)],
    ];
    for marks in wrong {
        let name = "Wrong".into();
        let made = doc.transact("T", |t| t.add_line_pattern(OwnLinePattern { name, marks }));
        assert!(made.is_err());
    }
    for name in ["Fence", "dashed"] {
        let again = OwnLinePattern {
            name: name.into(),
            ..fence.clone()
        };
        let made = doc.transact("T", |t| t.add_line_pattern(again));
        assert!(matches!(made, Err(Error::DuplicateName(_))), "{name}");
    }
    doc.transact("T", |t| t.rename(id, "Hedge")).unwrap();
    assert_eq!(doc.name(id), Ok("Hedge"));

    // Once it goes, nothing is left that uses it.
    let used = Graphics {
        weight: Some(4),
        pattern: Some(own),
        ..Graphics::default()
    };
    let style = doc
        .transact("Use", |t| {
            let filter = t.create_filter(ViewFilter {
                name: "All".into(),
                category: Category::Walls,
                rules: vec![],
            })?;
            let mut settings = t.view_settings(view)?.into_owned();
            settings.set_graphics(Category::Walls, used);
            settings.filters.push(FilterUse {
                filter,
                visible: true,
                graphics: used,
            });
            t.set_upright(Upright {
                graphics: settings.graphics.clone(),
                filters: settings.filters.clone(),
                ..t.upright(None)
            })?;
            t.set_view_settings(view, settings)?;
            let object = ObjectStyle {
                graphics: used,
                material: None,
            };
            t.set_object_style(Category::Floors, None, object)?;
            let style = t.create_line_style("Fence", None)?;
            t.set_line_style(style, used)?;
            Ok(style)
        })
        .unwrap();
    doc.transact("Delete", |t| t.delete(id)).unwrap();
    let left = Graphics {
        pattern: None,
        ..used
    };
    let settings = doc.view_settings(view).unwrap().into_owned();
    let upright = doc.upright(None);
    for (graphics, filters) in [
        (&settings.graphics, &settings.filters),
        (&upright.graphics, &upright.filters),
    ] {
        assert_eq!(
            (graphics[&Category::Walls], filters[0].graphics),
            (left, left)
        );
    }
    assert_eq!(doc.line_style(style), Ok(left));
    assert_eq!(doc.restyled()[&Category::Floors], left);
    assert!(Document::from_file(&doc.to_file()).is_ok());
    let gone = doc.transact("T", |t| t.set_line_style(style, used));
    assert!(gone.is_err());

    // Widths go by the scale for the model, but not for writing.
    let mut weights = doc.line_weights();
    let mut fine = PENS;
    fine[3] = 0.5;
    weights.model.insert(50, fine);
    weights.annotation[3] = 0.4;
    doc.transact("Weights", |t| t.set_line_weights(weights.clone()))
        .unwrap();
    let width = |scale, kind| doc.pens(scale).width(&left, kind, false);
    let (model, writing) = (CategoryKind::Model, CategoryKind::Annotation);
    assert_eq!(
        [20, 50, 75, 100, 500].map(|s| width(s, model).unwrap()),
        [0.5, 0.5, 0.25, 0.25, 0.25]
    );
    assert_eq!(
        (width(20, writing), width(500, writing)),
        (Some(0.4), Some(0.4))
    );
    assert_eq!(weights.range(4, model), Some((0.25, 0.5)));
    weights.perspective[3] = 0.9;
    doc.transact("Weights", |t| t.set_line_weights(weights.clone()))
        .unwrap();
    let by_eye = doc.perspective_pens();
    assert_eq!(by_eye.width(&left, model, false), Some(0.9));
    assert_eq!(by_eye.width(&left, writing, false), Some(0.4));
    weights.model.insert(20, [0.0; 16]);
    assert!(
        doc.transact("T", |t| t.set_line_weights(weights.clone()))
            .is_err()
    );
    weights.model.clear();
    assert!(doc.transact("T", |t| t.set_line_weights(weights)).is_err());
}

#[test]
fn curves_turn_the_right_way_wherever_they_go() {
    let (mut doc, level, plane) = setting();
    let curve = |doc: &mut Document, plane| {
        let points = vec![p(0.0, 0.0), p(1000.0, 0.0), p(2000.0, 0.0)];
        doc.transact("Curve", |t| {
            t.create_model_curve(plane, points, vec![0.0, 0.5], false)
        })
        .unwrap()
    };
    let flat = curve(&mut doc, WorkPlane::Level(level));
    let upright = curve(&mut doc, WorkPlane::Datum(plane));
    let lowest = |doc: &Document, id| {
        let points = doc.model_line_points(id).unwrap().into_iter();
        points.map(|(q, _)| q.y).fold(f64::MAX, f64::min)
    };
    let length = |doc: &Document, id| doc.model_line(id).unwrap().length();
    let long = length(&doc, flat);
    assert!((lowest(&doc, flat) + 250.0).abs() < 1.0 && long > 2100.0);
    let axis = Line2::new(p(0.0, 0.0), p(1.0, 0.0));
    let mirror = Transform::mirror(axis).unwrap();
    doc.transact("Mirror", |t| {
        t.transform(&[flat, upright, plane].into(), &mirror)
    })
    .unwrap();
    assert!((doc.model_line(flat).unwrap().bulges[1] + 0.5).abs() < 1e-9);
    assert!(lowest(&doc, flat) > -1e-6);
    for id in [flat, upright] {
        assert!((length(&doc, id) - long).abs() < 1e-6);
    }
    // One curve for each part, and none that makes a whole circle.
    for bad in [vec![0.5], vec![0.0, f64::NAN], vec![0.0, 1e9]] {
        let points = vec![p(0.0, 0.0), p(1000.0, 0.0), p(2000.0, 0.0)];
        let made = doc.transact("Bad", |t| {
            t.create_model_curve(WorkPlane::Level(level), points, bad, false)
        });
        assert!(made.is_err());
    }
}

#[test]
fn planes_can_be_level_or_slope() {
    let mut doc = Document::new();
    let along = Line2::new(Point2::new(0.0, 0.0), Point2::new(4000.0, 0.0));
    let (flat, slope, line) = doc
        .transact("Planes", |t| {
            let flat = t.create_sloping_plane(Some("Datum"), along, [2500.0; 2])?;
            let slope = t.create_sloping_plane(None, along, [2500.0, 4500.0])?;
            let points = vec![Point2::new(0.0, 0.0), Point2::new(900.0, 0.0)];
            let line = t.create_model_line(WorkPlane::Datum(flat), points, false)?;
            Ok((flat, slope, line))
        })
        .unwrap();
    // Plans show only upright ones.
    assert_eq!(doc.reference_planes(), []);
    assert_eq!(doc.sloping_planes().len(), 2);
    // A level one is drawn on like a level is, and takes what is on it along.
    assert_eq!(doc.work_planes(), [WorkPlane::Datum(flat)]);
    assert!(doc.plane_of(slope).is_err());
    let height = |doc: &Document| doc.model_line_points(line).unwrap()[0].1;
    assert_eq!(height(&doc), 2500.0);
    doc.transact("Raise", |t| t.raise(&[flat, line, slope].into(), 100.0))
        .unwrap();
    assert_eq!(height(&doc), 2600.0);
    assert_eq!(doc.sloping_planes()[1].2, [2600.0, 4600.0]);
    doc.transact("Set", |t| {
        t.set_parameter(flat, BuiltIn::Elevation, Value::Length(3000.0))
    })
    .unwrap();
    assert_eq!(height(&doc), 3000.0);
    let wrong = doc.transact("Draw", |t| {
        let points = vec![Point2::new(0.0, 0.0), Point2::new(900.0, 0.0)];
        t.create_model_line(WorkPlane::Datum(slope), points, false)
    });
    assert!(wrong.is_err());
}
