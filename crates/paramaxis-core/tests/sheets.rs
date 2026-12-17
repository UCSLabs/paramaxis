//! Sheets and what is on them.

mod common;
use common::*;
use paramaxis_core::*;

fn sheet(number: &str, views: &[Placed]) -> Sheet {
    Sheet {
        number: number.into(),
        name: "Plans".into(),
        viewports: views
            .iter()
            .map(|view| Viewport {
                view: *view,
                at: Point2::new(100.0, 100.0),
                scale: 100,
                part: None,
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn sheets_are_numbered_in_turn() {
    let mut p = project();
    assert_eq!(p.doc.next_sheet_number(), "A101");
    for number in ["A101", "A109"] {
        p.doc
            .transact("Sheet", |t| t.create_sheet(sheet(number, &[])))
            .unwrap();
    }
    assert_eq!(p.doc.next_sheet_number(), "A110");
    let again = p
        .doc
        .transact("Sheet", |t| t.create_sheet(sheet("A101", &[])));
    assert_eq!(again, Err(Error::DuplicateName("A101".into())));
    let blank = p.doc.transact("Sheet", |t| t.create_sheet(sheet("", &[])));
    assert!(blank.is_err());
}

#[test]
fn a_view_goes_on_one_sheet() {
    let mut p = project();
    let plan = Placed::Plan(p.doc.views()[0].0);
    let standard = Schedule::standard(Category::Walls);
    let schedule = p
        .doc
        .transact("Schedule", |t| t.create_schedule(standard))
        .unwrap();
    let schedule = Placed::Schedule(schedule);
    let mut put = |number, views: &[Placed]| {
        p.doc
            .transact("Sheet", |t| t.create_sheet(sheet(number, views)))
    };
    let first = put("1", &[plan, schedule, Placed::Model]).unwrap();
    assert!(put("2", &[plan]).is_err());
    assert!(put("2", &[Placed::Elevation(Facing::North); 2]).is_err());
    put("2", &[schedule, Placed::Model]).unwrap();
    assert_eq!(p.doc.sheet_of(plan), Some(first));
    // Deleting a level takes its plan off.
    let l1 = p.l1;
    p.doc.transact("Delete", |t| t.delete(l1)).unwrap();
    assert_eq!(p.doc.sheet(first).unwrap().viewports.len(), 2);
}

#[test]
fn there_is_one_project() {
    let mut p = project();
    assert_eq!(p.doc.project(), ProjectInfo::default());
    for name in ["One", "Two"] {
        let info = ProjectInfo {
            name: name.into(),
            ..Default::default()
        };
        p.doc.transact("Project", |t| t.set_project(info)).unwrap();
        assert_eq!(p.doc.project().name, name);
    }
    p.doc.undo(1);
    assert_eq!(p.doc.project().name, "One");
}

#[test]
fn views_sheets_and_schedules_have_parameters_of_the_project() {
    use browse::*;
    let mut p = project();
    let on = [Category::Views, Category::Sheets, Category::Schedules];
    let per_type = NewParameter::new("Stage", DataType::Text, ParameterScope::Type);
    let made = p
        .doc
        .transact("Add", |t| t.add_project_parameter(per_type, &on[..1]));
    assert!(made.is_err(), "views are of no type");
    let def = NewParameter::new("Stage", DataType::Text, ParameterScope::Instance);
    let (stage, sheets, list, garden, cut) = p
        .doc
        .transact("Add", |t| {
            let stage = t.add_project_parameter(def, &on)?;
            let sheets = ["A1", "A2", "A3"].map(|n| t.create_sheet(sheet(n, &[])).unwrap());
            let list = t.create_schedule(Schedule::standard(Category::Doors))?;
            let garden = t.create_named_view("Garden", Upright::default())?;
            let line = Line2::new(Point2::new(0.0, 0.0), Point2::new(5000.0, 0.0));
            let cut = t.create_section(line, 3000.0)?;
            Ok((stage, sheets, list, garden, cut))
        })
        .unwrap();
    let plan = p.doc.views()[0].0;
    let all = [
        Listed::Plan(plan),
        Listed::Upright(None),
        Listed::Upright(Some(Side::Facing(Facing::West))),
        Listed::Upright(Some(Side::Section(cut))),
        Listed::Upright(Some(Side::Model(garden))),
        Listed::Sheet(sheets[0]),
        Listed::Sheet(sheets[2]),
        Listed::Schedule(list),
    ];
    let text = |t: &str| Some(Value::Text(t.into()));
    for of in all {
        assert_eq!(p.doc.own_value(of, stage), None);
        let set = |t: &mut Transaction<'_>| t.set_own_value(of, stage, text("Tender"));
        p.doc.transact("Set", set).unwrap();
        assert_eq!(p.doc.own_value(of, stage), text("Tender"), "{of:?}");
        assert_eq!(p.doc.fact(of, Fact::Own(stage)), "Tender");
        let wrong = |t: &mut Transaction<'_>| t.set_own_value(of, stage, Some(Value::Length(1.0)));
        assert!(p.doc.transact("Set", wrong).is_err(), "{of:?}");
    }
    // One thing is not taken for another.
    let wrong = |t: &mut Transaction<'_>| t.set_own_value(Listed::Plan(list), stage, text("X"));
    assert!(p.doc.transact("Set", wrong).is_err());

    // Copies start the same, and parts of a plan have their own.
    let (copy, part, twin, beside) = p
        .doc
        .transact("Copy", |t| {
            let copy = t.duplicate_view(plan, "Copy", false)?;
            let part = t.create_part(plan, "Part")?;
            let twin = t.duplicate_sheet(sheets[0], SheetCopy::Empty)?;
            let beside = t.duplicate_side(Side::Section(cut), false)?;
            t.set_own_value(Listed::Plan(plan), stage, text("As built"))?;
            t.set_view_scale(plan, 20)?;
            Ok((copy, part, twin, beside))
        })
        .unwrap();
    for of in [
        Listed::Plan(copy),
        Listed::Plan(part),
        Listed::Sheet(twin),
        Listed::Upright(Some(Side::Section(beside))),
    ] {
        assert_eq!(p.doc.own_value(of, stage), text("Tender"), "{of:?}");
    }

    // Sheets in folders by it, with those that have none last.
    let by = Arrangement {
        active: true,
        groups: vec![Grouping {
            by: Fact::Own(stage),
            leading: None,
        }],
        rules: vec![BrowseRule {
            fact: Fact::Own(stage),
            test: Test::IsNot,
            text: "Other".into(),
        }],
        sort: Fact::Own(stage),
        ..Arrangement::new(Shelf::Sheets, "By stage")
    };
    let folders = p.doc.arranged(&by);
    let names = folders.iter().map(|b| match b {
        Branch::Folder(name, inside) => (name.as_str(), inside.len()),
        Branch::Item(_) => ("", 0),
    });
    assert_eq!(names.collect::<Vec<_>>(), [("Tender", 3), ("", 1)]);
    let info = ProjectInfo {
        browsing: vec![by],
        ..p.doc.project()
    };
    p.doc.transact("Sort", |t| t.set_project(info)).unwrap();
    let known = p.doc.facts_for(Shelf::Sheets);
    assert_eq!(known.last(), Some(&(Fact::Own(stage), "Stage".into())));

    // Schedules brought into another project bring the parameter.
    let mut other = Document::new();
    let brought = other.transact("Bring", |t| t.bring_views(&p.doc, &[list]));
    let brought = Listed::Schedule(brought.unwrap()[0]);
    let there = other.parameters_for(Category::Schedules)[0];
    assert_eq!(other.own_value(brought, there), text("Tender"));

    // Sheets no longer have it, and nothing goes by it.
    let mut fewer = p.doc.project_parameter(stage).unwrap();
    fewer.categories.remove(&Category::Sheets);
    p.doc
        .transact("Edit", |t| t.edit_project_parameter(stage, fewer))
        .unwrap();
    assert_eq!(p.doc.own_value(Listed::Sheet(sheets[0]), stage), None);
    assert_eq!(
        p.doc.own_value(Listed::Schedule(list), stage),
        text("Tender")
    );
    let by = p.doc.arrangement(Shelf::Sheets).unwrap();
    assert!(by.groups.is_empty() && by.rules.is_empty());
    assert_eq!(by.sort, Fact::Number);
    p.doc.undo(1);
    assert_eq!(
        p.doc.own_value(Listed::Sheet(sheets[0]), stage),
        text("Tender")
    );
    let by = p.doc.arrangement(Shelf::Sheets).unwrap();
    assert_eq!(by.sort, Fact::Own(stage));

    // It goes altogether.
    p.doc.transact("Delete", |t| t.delete(stage)).unwrap();
    for of in all {
        assert_eq!(p.doc.own_value(of, stage), None);
    }
    let by = p.doc.arrangement(Shelf::Sheets).unwrap();
    assert_eq!(by.sort, Fact::Number);
    Document::from_file(&p.doc.to_file()).unwrap();
}

#[test]
fn the_browser_is_sorted_into_folders() {
    use browse::*;
    let mut p = project();
    for number in ["S2", "A101", "A20", "A3"] {
        let made = p.doc.transact("Sheet", |t| {
            let drawn_by = if number == "A20" { "" } else { "MB" }.into();
            t.create_sheet(Sheet {
                drawn_by,
                ..sheet(number, &[])
            })
        });
        made.unwrap();
    }
    let shown = |p: &Project, by: &Arrangement| {
        fn write(doc: &Document, branches: &[Branch]) -> String {
            let parts = branches.iter().map(|b| match b {
                Branch::Folder(name, inside) => format!("{name}[{}]", write(doc, inside)),
                Branch::Item(item) => doc.fact(*item, Fact::Number),
            });
            parts.collect::<Vec<_>>().join(" ")
        }
        write(&p.doc, &p.doc.arranged(by))
    };
    let mut by = Arrangement::new(Shelf::Sheets, "By letter");
    assert_eq!(shown(&p, &by), "A[A3 A20 A101] S[S2]");
    by.descending = true;
    let drawn = Grouping {
        by: Fact::DrawnBy,
        leading: None,
    };
    by.groups.push(drawn);
    assert_eq!(shown(&p, &by), "A[MB[A101 A3] [A20]] S[MB[S2]]");
    by.rules.push(BrowseRule {
        fact: Fact::Number,
        test: Test::Contains,
        text: " a".into(),
    });
    by.groups.clear();
    assert_eq!(shown(&p, &by), "A101 A20 A3");

    let mut keep = |all: Vec<Arrangement>| {
        let info = ProjectInfo {
            browsing: all,
            ..p.doc.project()
        };
        p.doc.transact("Sort", |t| t.set_project(info))
    };
    by.active = true;
    let other = Arrangement {
        name: "Other".into(),
        ..by.clone()
    };
    assert!(keep(vec![by.clone(), other]).is_err(), "one at a time");
    assert!(keep(vec![by.clone(), by.clone()]).is_err());
    let odd = Arrangement {
        sort: Fact::Level,
        ..by.clone()
    };
    assert!(keep(vec![odd]).is_err(), "a sheet has no level");
    keep(vec![by.clone()]).unwrap();
    assert_eq!(p.doc.arrangement(Shelf::Sheets), Some(by));
    assert_eq!(p.doc.arrangement(Shelf::Views), None);

    // Every view is somewhere, whatever it has nothing to say about.
    let mut views = Arrangement::new(Shelf::Views, "By level");
    views.groups[0].by = Fact::Level;
    let folders = p.doc.arranged(&views);
    let names = folders.iter().map(|b| match b {
        Branch::Folder(name, _) => &name[..],
        Branch::Item(_) => "item",
    });
    assert_eq!(names.collect::<Vec<_>>(), ["L1", "L2", ""]);
}

#[test]
fn named_3d_views_keep_their_own_look_and_go_on_one_sheet() {
    let mut p = project();
    let from = Orientation {
        target: [0.0; 3],
        distance: 9000.0,
        yaw: 1.0,
        pitch: 0.4,
        angle: Orientation::USUAL,
    };
    let mut made = vec![];
    p.doc
        .transact("Views", |t| {
            for name in ["Garden", "Attic"] {
                let like = Upright {
                    saved: Some(from),
                    ..t.upright(None)
                };
                made.push(t.create_named_view(name, like)?);
            }
            Ok(())
        })
        .unwrap();
    let [garden, attic] = made[..] else { panic!() };
    assert_eq!(p.doc.named_views(), [attic, garden]);
    let twice = |t: &mut Transaction| t.create_named_view("Attic", t.upright(None)).map(drop);
    assert!(p.doc.transact("Again", twice).is_err());
    assert!(
        p.doc
            .transact("Same", |t| t.rename(garden, "Attic"))
            .is_err()
    );
    p.doc
        .transact("Rename", |t| t.rename(garden, "Lawn"))
        .unwrap();

    // What one hides, the others still show.
    let side = Some(Side::Model(garden));
    let hide = |t: &mut Transaction| t.set_hidden_on(side, [Category::Roofs].into());
    p.doc.transact("Hide", hide).unwrap();
    assert_eq!(p.doc.upright(side).name.as_deref(), Some("Lawn"));
    assert_eq!(p.doc.upright(side).saved, Some(from));
    assert!(p.doc.hidden_on(None).is_empty());
    assert!(p.doc.hidden_on(Some(Side::Model(attic))).is_empty());

    let on = [Placed::Saved(garden)];
    let first = p.doc.transact("Sheet", |t| t.create_sheet(sheet("1", &on)));
    let first = first.unwrap();
    assert!(
        p.doc
            .transact("Sheet", |t| t.create_sheet(sheet("2", &on)))
            .is_err()
    );
    let doc = Document::from_file(&p.doc.to_file()).unwrap();
    assert_eq!(doc.sheet_of(Placed::Saved(garden)), Some(first));
    p.doc.transact("Delete", |t| t.delete(garden)).unwrap();
    assert_eq!(p.doc.named_views(), [attic]);
    assert!(p.doc.sheet(first).unwrap().viewports.is_empty());
    let note = Draft::Text(paramaxis_core::Note::new(Point2::new(0.0, 0.0), "No"));
    let on_it = |t: &mut Transaction| t.create_draft_on(Side::Model(attic), note).map(drop);
    assert!(p.doc.transact("Note", on_it).is_err());
}

#[test]
fn drawings_on_a_sheet_have_numbers() {
    let mut p = project();
    let schedule = Schedule::standard(Category::Walls);
    let schedule = p
        .doc
        .transact("Schedule", |t| t.create_schedule(schedule))
        .unwrap();
    let plan = Placed::Plan(p.doc.views()[0].0);
    let [north, south] = [Facing::North, Facing::South].map(Placed::Elevation);
    let id = p
        .doc
        .transact("Sheet", |t| {
            t.create_sheet(sheet(
                "A1",
                &[plan, Placed::Schedule(schedule), north, south],
            ))
        })
        .unwrap();
    let number = |doc: &Document, view| doc.sheet(id).unwrap().number_of(view);
    // Tables are not counted.
    assert_eq!(number(&p.doc, Placed::Schedule(schedule)), None);
    assert_eq!(p.doc.place_on_sheet(plan).unwrap(), "1 / A1");
    assert_eq!(p.doc.place_on_sheet(south).unwrap(), "3 / A1");
    assert_eq!(p.doc.place_on_sheet(Placed::Elevation(Facing::East)), None);

    let edit = |doc: &mut Document, edit: &dyn Fn(&mut Sheet)| {
        doc.transact("Edit", |t| {
            let mut sheet = t.sheet(id)?.clone();
            edit(&mut sheet);
            t.set_sheet(id, sheet)
        })
    };
    // Taking one off leaves the others as they are, as they may be quoted on
    // paper, and the next one fills the gap.
    edit(&mut p.doc, &|s| s.viewports.retain(|v| v.view != north)).unwrap();
    assert_eq!(number(&p.doc, south).unwrap(), "3");
    edit(&mut p.doc, &|s| {
        s.viewports.push(Viewport {
            view: Placed::Elevation(Facing::East),
            ..s.viewports[0]
        });
    })
    .unwrap();
    assert_eq!(
        number(&p.doc, Placed::Elevation(Facing::East)).unwrap(),
        "2"
    );
    // One that is taken is swapped.
    edit(&mut p.doc, &|s| s.renumber(south, " 1 ")).unwrap();
    assert_eq!(number(&p.doc, south).unwrap(), "1");
    assert_eq!(number(&p.doc, plan).unwrap(), "3");
    edit(&mut p.doc, &|s| s.renumber(plan, "3A")).unwrap();
    assert_eq!(p.doc.place_on_sheet(plan).unwrap(), "3A / A1");
    // Without one, it is given the next.
    edit(&mut p.doc, &|s| s.renumber(plan, "")).unwrap();
    assert_eq!(number(&p.doc, plan).unwrap(), "3");
}

#[test]
fn sheets_are_drawn_on() {
    let mut p = project();
    let at = Point2::new;
    let (first, second) = p
        .doc
        .transact("Sheets", |t| {
            Ok((
                t.create_sheet(sheet("A1", &[]))?,
                t.create_sheet(sheet("A2", &[]))?,
            ))
        })
        .unwrap();
    let cloud = |t: &mut Transaction, sheet| {
        let outline = vec![at(10.0, 10.0), at(60.0, 10.0), at(60.0, 40.0)];
        let revision = None;
        t.create_draft_on(
            Side::Sheet(sheet),
            Draft::Cloud {
                outline,
                revision,
                number_at: None,
            },
        )
    };
    let made = p
        .doc
        .transact("Clouds", |t| {
            let mut all = t.revisions();
            (all.per_sheet, all.numberings[0].start) = (true, 5);
            all.add();
            t.set_revisions(all.clone(), &[])?;
            cloud(t, first)?;
            all.all[0].issued = true;
            all.add();
            t.set_revisions(all, &[])?;
            cloud(t, second)
        })
        .unwrap();
    // Each sheet lists its own, and counts them by itself.
    let listed = |doc: &Document, id| {
        let all = doc.sheet_revisions(doc.sheet(id).unwrap()).into_iter();
        all.map(|r| r.number).collect::<Vec<_>>()
    };
    assert_eq!(listed(&p.doc, first), ["P05"]);
    assert_eq!(listed(&p.doc, second), ["P05"]);
    let drawn = p.doc.drawn_on(Side::Sheet(second), 1.0);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].2.label.as_ref().unwrap().1, "P05");

    let north = Draft::North {
        at: at(0.0, 0.0),
        turn: 0.0,
        is_true: false,
    };
    let on = |side, draft: &Draft| {
        let draft = draft.clone();
        move |t: &mut Transaction<'_>| t.create_draft_on(side, draft).map(drop)
    };
    assert!(
        p.doc
            .transact("North", on(Side::Sheet(first), &north))
            .is_err()
    );
    let note = Draft::Text(Note::new(at(5.0, 5.0), "Hello"));
    let level = p.l1;
    assert!(
        p.doc
            .transact("Text", on(Side::Sheet(level), &note))
            .is_err()
    );
    p.doc
        .transact("Text", on(Side::Sheet(first), &note))
        .unwrap();
    // It has the settings that notes on plans have.
    let (id, _, _) = p.doc.notes()[0];
    let width = Value::Length(40.0);
    p.doc
        .transact("Width", |t| {
            t.set_parameter(id, BuiltIn::TextWidth, width.clone())
        })
        .unwrap();
    let parameters = p.doc.parameters(id).unwrap();
    assert!(parameters.iter().any(|s| s.name == "Comments"));
    let shown = parameters.iter().find(|s| s.name == "Wrap Width");
    assert_eq!(shown.and_then(|s| s.value.clone()), Some(width));
    p.doc.transact("Delete", |t| t.delete(second)).unwrap();
    assert!(p.doc.category(made).is_err());
    assert_eq!(p.doc.notes().len(), 1);
}

#[test]
fn sheets_are_as_large_as_their_title_block() {
    let frame = |x: f64, y: f64, w: f64, h: f64| {
        let points = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, 0.0)];
        std::sync::Arc::new(ImportedDrawing {
            name: "Frame".into(),
            layers: vec!["0".into()],
            paths: vec![ImportedPath {
                layer: 0,
                color: Color { r: 0, g: 0, b: 0 },
                points: points.map(|(a, b)| Point2::new(x + a, y + b)).to_vec(),
                bulges: vec![],
                width: None,
            }],
            ..Default::default()
        })
    };
    use {PaperSize::*, SheetShape::*};
    let on = |x, y, w, h| frame(x, y, w, h).drawn_for();
    assert_eq!(on(0.0, 0.0, 420.0, 297.0), Some((A3, Wide)));
    // Wherever it was drawn, if it is the paper itself.
    assert_eq!(on(-900.0, 50.0, 297.0, 420.0), Some((A3, Upright)));
    // Or its border, some way in.
    assert_eq!(on(20.0, 10.0, 811.0, 574.0), Some((A1, Wide)));
    assert_eq!(on(10.0, 10.0, 190.0, 277.0), Some((A4, Upright)));
    let odd = Some((A1, AsBlock));
    assert_eq!(on(0.0, 0.0, 900.0, 600.0), odd);
    // Only the corner of a sheet.
    assert_eq!(on(0.0, 0.0, 180.0, 50.0), None);

    let mut p = project();
    let id = p.doc.transact("Sheet", |t| {
        t.set_title_block("Ours", frame(70.0, 70.0, 900.0, 600.0))?;
        t.set_title_block("Corner", frame(0.0, 0.0, 180.0, 50.0))?;
        t.create_sheet(Sheet {
            size: A2,
            ..sheet("A1", &[])
        })
    });
    let id = id.unwrap();
    let size = |p: &Project| p.doc.sheet_size(p.doc.sheet(id).unwrap());
    let name = |p: &Project| p.doc.sheet_size_name(p.doc.sheet(id).unwrap());
    let has = |p: &mut Project, block: Option<&str>| {
        let block = block.map(String::from);
        let new = p.doc.sheet(id).unwrap().clone().framed(&p.doc, block);
        p.doc.transact("Block", |t| t.set_sheet(id, new)).unwrap();
    };
    assert_eq!(name(&p), "A2");
    has(&mut p, Some("Corner"));
    assert_eq!(name(&p), "A2", "it goes on any");
    has(&mut p, Some("Ours"));
    assert_eq!((size(&p), &*name(&p)), ((900.0, 600.0), "900 x 600 mm"));
    // It follows the title block, and does without once that has gone.
    let larger = frame(0.0, 0.0, 1000.0, 700.0);
    p.doc
        .transact("Larger", |t| t.set_title_block("Ours", larger))
        .unwrap();
    assert_eq!(size(&p), (1000.0, 700.0));
    p.doc
        .transact("Gone", |t| t.remove_title_block("Ours"))
        .unwrap();
    assert_eq!(name(&p), "A2");
    has(&mut p, None);
    assert_eq!(p.doc.sheet(id).unwrap().shape, Wide);
}

#[test]
fn cad_files_are_written_as_setups_with_names_say() {
    use paramaxis_core::{CadLayer, CadSetup};
    let mut doc = paramaxis_core::Document::new();
    assert_eq!(doc.cad_setup().name, "Usual");
    assert_eq!(doc.cad_setup().layer("Walls"), "Walls");
    let aia = CadSetup::aia("Office");
    doc.transact("Setup", |t| {
        t.set_cad_setups(vec![aia.clone()], Some("Office".into()))
    })
    .unwrap();
    assert_eq!(doc.cad_setup().layer("Walls"), "A-WALL");
    assert_eq!(doc.cad_setup().layer("Survey"), "Survey");
    // Names have to be there, and be different, and not the usual one's.
    let wrong = [
        (vec![aia.clone(), aia.clone()], None),
        (vec![CadSetup::aia("Usual")], None),
        (vec![CadSetup::aia(" ")], None),
        (vec![aia.clone()], Some("Other".to_string())),
    ];
    for (setups, chosen) in wrong {
        assert!(
            doc.transact("Setup", |t| t.set_cad_setups(setups, chosen))
                .is_err()
        );
    }
    // So do layers, without what CAD programs do not allow.
    for (name, color) in [("A/B", None), ("", None), ("Fine", Some(0))] {
        let mut setup = aia.clone();
        let layer = CadLayer {
            name: name.into(),
            color,
        };
        setup.layers.insert("Walls".into(), layer);
        assert!(
            doc.transact("Setup", |t| t.set_cad_setups(vec![setup], None))
                .is_err()
        );
    }
    doc.transact("Setup", |t| t.set_cad_setups(vec![aia], None))
        .unwrap();
    assert_eq!(doc.cad_setup().name, "Usual");
    assert_eq!(doc.cad_setups().len(), 1);
}

#[test]
fn views_stay_on_a_sheet_that_gets_smaller() {
    let mut p = project();
    let plan = p.doc.views()[0].0;
    let mut on = sheet("A1", &[Placed::Plan(plan), Placed::Model]);
    // Near the right edge of A1, which is 841 wide, and near the left.
    on.viewports[0].at = Point2::new(780.0, 500.0);
    on.viewports[1].at = Point2::new(60.0, 60.0);
    let id = p.doc.transact("Sheet", |t| t.create_sheet(on)).unwrap();
    let smaller = Sheet {
        size: PaperSize::A3,
        ..p.doc.sheet(id).unwrap().clone()
    };
    p.doc.transact("A3", |t| t.set_sheet(id, smaller)).unwrap();
    let views = &p.doc.sheet(id).unwrap().viewports;
    let (w, h) = p.doc.sheet_size(p.doc.sheet(id).unwrap());
    assert_eq!((w, h), (420.0, 297.0));
    // As far in from the right and the top as it was.
    assert_eq!(
        views[0].at,
        Point2::new(780.0 - (841.0 - 420.0), 500.0 - (594.0 - 297.0))
    );
    assert_eq!(
        views[1].at,
        Point2::new(60.0, 60.0),
        "one already on it stays"
    );
}
