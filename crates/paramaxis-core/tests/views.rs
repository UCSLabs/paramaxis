//! What views show, and how.

mod common;
use common::*;
use paramaxis_core::*;
use std::collections::BTreeSet;

struct Plan {
    p: Project,
    view: ElementId,
    walls: [ElementId; 2],
}

/// Two walls, the second marked B.
fn plan() -> Plan {
    let mut p = project();
    let walls = [0.0, 3000.0].map(|y| {
        let mut placement = p.placement(WallExtent::Up(3000.0));
        placement.line = line(0.0, y, 5000.0, y);
        p.wall(&placement)
    });
    p.set(walls[1], BuiltIn::Mark, Value::Text("B".into()))
        .unwrap();
    let view = p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap();
    Plan { p, view, walls }
}

const RED: Color = Color { r: 255, g: 0, b: 0 };
const BLUE: Color = Color { r: 0, g: 0, b: 255 };

fn colored(color: Color) -> Graphics {
    Graphics {
        color: Some(color),
        halftone: false,
        ..Graphics::default()
    }
}

impl Plan {
    fn edit<T>(&mut self, edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> T {
        self.p.doc.transact("Edit", edit).unwrap()
    }

    fn set(&mut self, edit: impl FnOnce(&mut ViewSettings)) {
        let mut settings = self.p.doc.view_settings(self.view).unwrap().into_owned();
        edit(&mut settings);
        let view = self.view;
        self.edit(|t| t.set_view_settings(view, settings));
    }

    fn looks(&self) -> [Option<Graphics>; 2] {
        let model = BuildingModel::new(&self.p.doc);
        let look = self.p.doc.look(self.view, &model).unwrap();
        self.walls.map(|w| look.of(w))
    }

    fn marked(&self, mark: &str) -> ViewFilter {
        ViewFilter {
            name: format!("Marked {mark}"),
            category: Category::Walls,
            rules: vec![ScheduleFilter {
                column: Column::Parameter(BuiltIn::Mark.into()),
                test: Test::Equals,
                value: Value::Text(mark.into()),
            }],
        }
    }
}

#[test]
fn categories_and_elements_are_hidden() {
    let mut h = plan();
    let usual = Some(Graphics::default());
    assert_eq!(h.looks(), [usual, usual]);
    let (view, first) = (h.view, BTreeSet::from([h.walls[0]]));
    h.edit(|t| t.set_hidden(view, &first, true));
    assert_eq!(h.looks(), [None, usual]);
    h.set(|s| {
        s.hidden.insert(Category::Walls);
    });
    assert_eq!(h.looks(), [None, None]);
    h.set(|s| s.hidden.clear());
    h.edit(|t| t.set_hidden(view, &first, false));
    assert_eq!(h.looks(), [usual, usual]);
    h.edit(|t| t.set_hidden(view, &first, true));
    let wall = h.walls[0];
    h.edit(|t| t.delete(wall));
    assert!(h.p.doc.hidden_in(view).unwrap().is_empty());
}

#[test]
fn filters_go_over_categories_and_each_other() {
    let mut h = plan();
    let wanted = [
        h.marked("B"),
        ViewFilter {
            name: "All".into(),
            category: Category::Walls,
            rules: vec![],
        },
    ];
    let [b, all] = wanted.map(|f| h.edit(|t| t.create_filter(f)));
    let used = |filter, visible, graphics| FilterUse {
        filter,
        visible,
        graphics,
    };
    h.set(|s| s.set_graphics(Category::Walls, colored(RED)));
    h.set(|s| s.filters = vec![used(b, true, colored(BLUE))]);
    assert_eq!(h.looks(), [Some(colored(RED)), Some(colored(BLUE))]);
    // The one at the top of the list wins, so that it can stand out.
    let faded = Graphics {
        color: Some(RED),
        halftone: true,
        ..Graphics::default()
    };
    h.set(|s| s.filters.push(used(all, true, faded)));
    assert_eq!(h.looks(), [Some(faded), Some(colored(BLUE))]);
    h.set(|s| s.filters[0].visible = false);
    assert_eq!(h.looks(), [Some(faded), None]);
    h.edit(|t| t.delete(b));
    assert_eq!(h.looks(), [Some(faded), Some(faded)]);
}

#[test]
fn elements_are_drawn_otherwise_in_one_view_over_everything_else() {
    let mut h = plan();
    let [plain, marked] = h.walls;
    let filter = h.marked("B");
    let b = h.edit(|t| t.create_filter(filter));
    h.set(|s| s.set_graphics(Category::Walls, colored(RED)));
    h.set(|s| {
        s.filters = vec![FilterUse {
            filter: b,
            visible: true,
            graphics: colored(BLUE),
        }]
    });
    let (view, both) = (h.view, BTreeSet::from([plain, marked]));
    let heavy = Graphics {
        halftone: true,
        weight: Some(9),
        ..Graphics::default()
    };
    h.edit(|t| t.set_element_graphics(view, &BTreeSet::from([marked]), heavy));
    // Its own colour is kept, as the override says nothing of it.
    let marked_look = Graphics {
        color: Some(BLUE),
        ..heavy
    };
    assert_eq!(h.looks(), [Some(colored(RED)), Some(marked_look)]);
    // Only in that view.
    let other =
        h.p.doc
            .view_of(ViewKind::FloorPlan { level: h.p.l2 })
            .unwrap();
    let model = BuildingModel::new(&h.p.doc);
    assert_eq!(
        h.p.doc.look(other, &model).unwrap().of(marked),
        Some(Graphics::default())
    );
    // Pens that there are not are refused.
    let wrong = Graphics {
        weight: Some(17),
        ..Graphics::default()
    };
    assert!(
        h.p.doc
            .transact("Wrong", |t| t.set_element_graphics(view, &both, wrong))
            .is_err()
    );
    // Usual again.
    h.edit(|t| t.set_element_graphics(view, &both, Graphics::default()));
    assert_eq!(h.looks(), [Some(colored(RED)), Some(colored(BLUE))]);

    // Elevations, sections and 3D views have them too.
    let south = Some(Side::Facing(Facing::South));
    let upright = Upright {
        element_graphics: [(plain, colored(BLUE))].into(),
        ..h.p.doc.upright(south)
    };
    h.edit(|t| t.set_upright(upright));
    let model = BuildingModel::new(&h.p.doc);
    let painted = h.p.doc.painted(&h.p.doc.upright(south), &model);
    assert_eq!(painted.paints.get(&plain), Some(&colored(BLUE)));

    // An element that goes is forgotten.
    h.edit(|t| t.set_element_graphics(view, &BTreeSet::from([plain]), heavy));
    h.edit(|t| t.delete(plain));
    assert!(h.p.doc.upright(south).element_graphics.is_empty());
    let saved = Document::from_file(&h.p.doc.to_file()).unwrap();
    assert!(saved.same_contents(&h.p.doc));
}

#[test]
fn templates_are_shared_until_they_go() {
    let mut h = plan();
    let view = h.view;
    h.set(|s| s.scale = 50);
    let template = h.edit(|t| t.create_template("Details", view));
    let other = h.p.doc.views()[2].0;
    h.edit(|t| {
        t.set_view_template(view, Some(template))?;
        t.set_view_template(other, Some(template))
    });
    let mut settings = h.p.doc.view_settings(other).unwrap().into_owned();
    settings.scale = 20;
    h.edit(|t| t.set_view_settings(template, settings));
    assert_eq!(
        [view, other].map(|v| h.p.doc.view_scale(v)),
        [Ok(20), Ok(20)]
    );
    let locked = h.p.doc.transact("Scale", |t| t.set_view_scale(view, 10));
    assert!(matches!(locked, Err(Error::Locked(_))));
    h.edit(|t| t.delete(template));
    assert_eq!(
        h.p.doc.view_scale(view),
        Ok(20),
        "it looks the same without it"
    );
    h.edit(|t| t.set_view_scale(view, 10));
}

#[test]
fn other_views_follow_templates_of_their_own() {
    let mut h = plan();
    let view = h.view;
    let [north, south] = [Facing::North, Facing::South].map(|f| Some(Side::Facing(f)));
    let wire = Upright {
        style: Some(VisualStyle::Wireframe),
        shadows: true,
        hidden: [Category::Roofs].into(),
        ..h.p.doc.upright(north)
    };
    h.edit(|t| t.set_upright(wire.clone()));
    let template = h.edit(|t| t.create_upright_template("Wires", north));
    assert_eq!(h.p.doc.templates_for(true), [template]);
    assert!(h.p.doc.templates_for(false).is_empty());
    h.edit(|t| {
        t.set_hidden_on(south, [Category::Doors].into())?;
        t.set_upright_template(south, Some(template))?;
        t.set_upright_template(None, Some(template))
    });
    assert_eq!(h.p.doc.followers(template), 2);
    let shown = h.p.doc.upright(south);
    assert_eq!(shown.hidden, wire.hidden);
    assert_eq!(shown.visual_style(), VisualStyle::Wireframe);
    assert!(shown.shadows);

    // What it says is changed there and nowhere else.
    let locked =
        h.p.doc
            .transact("Hide", |t| t.set_hidden_on(south, BTreeSet::new()));
    assert!(matches!(locked, Err(Error::Locked(_))));
    let path = Upright {
        sun_path: true,
        ..h.p.doc.upright(None)
    };
    h.edit(|t| t.set_upright(path));
    assert!(h.p.doc.upright(None).sun_path);
    let mut settings = h.p.doc.template(template).unwrap().settings.clone();
    settings.detail = Some(DetailLevel::Coarse);
    h.edit(|t| t.set_view_settings(template, settings));
    assert_eq!(h.p.doc.upright(None).detail_level(), DetailLevel::Coarse);
    assert_eq!(h.p.doc.upright(north).detail_level(), DetailLevel::Fine);
    // Plans have others.
    let plans =
        h.p.doc
            .transact("T", |t| t.set_view_template(view, Some(template)));
    assert!(plans.is_err());

    // Without it, one goes back to how it was, or stays as it is if the
    // template itself is gone.
    h.edit(|t| t.set_upright_template(south, None));
    assert_eq!(h.p.doc.hidden_on(south), [Category::Doors].into());
    let copy = h.edit(|t| t.duplicate_template(template, "More wires"));
    assert!(h.p.doc.template(copy).unwrap().upright);
    h.edit(|t| t.delete(template));
    let left = h.p.doc.upright(None);
    assert_eq!(
        (left.template, left.visual_style()),
        (None, VisualStyle::Wireframe)
    );
    assert_eq!(left.detail_level(), DetailLevel::Coarse);
    assert!(left.sun_path);
}

#[test]
fn templates_leave_some_settings_to_each_view() {
    let mut h = plan();
    let view = h.view;
    h.set(|s| s.scale = 50);
    let template = h.edit(|t| t.create_template("Plans", view));
    let free = [Setting::Scale, Setting::Visibility].into();
    h.edit(|t| {
        t.set_view_template(view, Some(template))?;
        t.set_template_free(template, free)
    });
    assert!(!h.p.doc.governs(Some(template), Setting::Scale));
    assert!(h.p.doc.governs(Some(template), Setting::Style));
    h.edit(|t| t.set_view_scale(view, 10));
    h.set(|s| s.hidden.extend([Category::Walls]));
    assert_eq!(h.p.doc.view_scale(view), Ok(10));
    let mut settings = h.p.doc.view_settings(view).unwrap().into_owned();
    settings.style = VisualStyle::Wireframe;
    let locked =
        h.p.doc
            .transact("Style", |t| t.set_view_settings(view, settings.clone()));
    assert!(matches!(locked, Err(Error::Locked(_))));
    // The template has its say again, and what the view had is kept.
    h.edit(|t| t.set_template_free(template, BTreeSet::new()));
    assert_eq!(h.p.doc.view_scale(view), Ok(50));
    h.edit(|t| t.set_template_free(template, [Setting::Scale].into()));
    h.edit(|t| t.delete(template));
    assert_eq!(h.p.doc.view_scale(view), Ok(10));
    assert!(h.p.doc.view_settings(view).unwrap().hidden.is_empty());

    let side = Some(Side::Facing(Facing::East));
    let other = h.edit(|t| t.create_upright_template("Sides", side));
    h.edit(|t| {
        t.set_upright_template(side, Some(other))?;
        t.set_template_free(other, [Setting::Style].into())
    });
    let with = |p: &Project, style, shadows| Upright {
        style: Some(style),
        shadows,
        ..p.doc.upright(side)
    };
    let shaded = with(&h.p, VisualStyle::Shaded, false);
    h.edit(|t| t.set_upright(shaded));
    assert_eq!(h.p.doc.upright(side).visual_style(), VisualStyle::Shaded);
    let dark = with(&h.p, VisualStyle::Shaded, true);
    assert!(
        h.p.doc
            .transact("Shadows", |t| t.set_upright(dark))
            .is_err()
    );
}

#[test]
fn views_say_which_pens_draw_things() {
    let mut h = plan();
    let view = h.view;
    let filter = h.edit(|t| {
        t.create_filter(ViewFilter {
            name: "All".into(),
            category: Category::Walls,
            rules: vec![],
        })
    });
    let heavy = Graphics {
        weight: Some(2),
        cut_weight: Some(7),
        ..Graphics::default()
    };
    let pens = h.p.doc.pens(50);
    let width = |cut| pens.width(&heavy, CategoryKind::Model, cut);
    assert_eq!((width(false), width(true)), (Some(0.13), Some(0.7)));
    let dotted = Graphics {
        weight: Some(16),
        pattern: Some(LinePattern::Dotted),
        ..Graphics::default()
    };
    // A filter changes only what it says.
    h.set(|s| {
        s.set_graphics(Category::Walls, heavy);
        s.filters.push(FilterUse {
            filter,
            visible: true,
            graphics: dotted,
        });
    });
    let model = BuildingModel::new(&h.p.doc);
    let upright = Upright {
        graphics: [(Category::Walls, heavy)].into(),
        filters: h.p.doc.view_settings(view).unwrap().filters.clone(),
        ..Upright::default()
    };
    let both = Graphics {
        weight: Some(16),
        cut_weight: Some(7),
        pattern: Some(LinePattern::Dotted),
        ..Graphics::default()
    };
    assert_eq!(h.p.doc.painted(&upright, &model).paints[&h.walls[0]], both);
    // There are 16 pens.
    for pen in [0, 17] {
        let wrong = Graphics {
            cut_weight: Some(pen),
            ..Graphics::default()
        };
        let mut settings = h.p.doc.view_settings(view).unwrap().into_owned();
        settings.set_graphics(Category::Doors, wrong);
        assert!(
            h.p.doc
                .transact("T", |t| t.set_view_settings(view, settings))
                .is_err()
        );
        let upright = Upright {
            graphics: [(Category::Doors, wrong)].into(),
            ..Upright::default()
        };
        assert!(h.p.doc.transact("T", |t| t.set_upright(upright)).is_err());
    }
}

#[test]
fn other_views_have_colours_and_filters_too() {
    let mut h = plan();
    let [plain, marked] = h.walls;
    let filter = h.edit(|t| {
        t.create_filter(ViewFilter {
            name: "All".into(),
            category: Category::Walls,
            rules: vec![],
        })
    });
    let green = Graphics {
        color: Some(Color { r: 0, g: 200, b: 0 }),
        halftone: false,
        ..Graphics::default()
    };
    let faded = Graphics {
        color: None,
        halftone: true,
        ..Graphics::default()
    };
    let south = Some(Side::Facing(Facing::South));
    let painted = |h: &Plan| {
        let model = BuildingModel::new(&h.p.doc);
        h.p.doc.painted(&h.p.doc.upright(south), &model)
    };
    assert!(painted(&h).paints.is_empty());
    let used = |visible, graphics| FilterUse {
        filter,
        visible,
        graphics,
    };
    let set = |h: &mut Plan, filters| {
        let upright = Upright {
            graphics: [(Category::Walls, green)].into(),
            filters,
            ..h.p.doc.upright(south)
        };
        h.edit(|t| t.set_upright(upright));
    };
    set(&mut h, vec![]);
    assert_eq!(painted(&h).paints, [(plain, green), (marked, green)].into());
    set(&mut h, vec![used(true, faded)]);
    let both = Graphics {
        halftone: true,
        ..green
    };
    assert_eq!(painted(&h).paints[&plain], both);
    set(&mut h, vec![used(false, faded)]);
    assert_eq!(painted(&h).gone, [plain, marked].into());
    // A template has them as well, and they go with the filter.
    let template = h.edit(|t| t.create_upright_template("T", south));
    h.edit(|t| t.set_upright_template(None, Some(template)));
    assert_eq!(h.p.doc.upright(None).filters.len(), 1);
    h.edit(|t| t.delete(filter));
    assert!(painted(&h).gone.is_empty());
    assert!(h.p.doc.upright(None).filters.is_empty());
    assert_eq!(h.p.doc.upright(None).graphics.len(), 1);
}

#[test]
fn views_are_copied_and_named() {
    let mut h = plan();
    let view = h.view;
    h.edit(|t| {
        t.create_note(
            view,
            paramaxis_core::Note::new(Point2::new(0.0, 0.0), "Hello"),
        )
    });
    let copy = h.edit(|t| t.duplicate_view(view, "L1 Fire", true));
    let model = BuildingModel::new(&h.p.doc);
    assert_eq!(h.p.doc.annotations(copy, &model).len(), 1);
    assert_eq!(h.p.doc.name(copy), Ok("L1 Fire"));
    let taken = h.p.doc.transact("Name", |t| t.rename(copy, "L1"));
    assert_eq!(taken, Err(Error::DuplicateName("L1".into())));
    h.edit(|t| t.rename(view, "Ground"));
    h.edit(|t| t.rename(copy, "L1"));
    // Ceiling plans have names of their own.
    let ceiling = h.p.doc.views()[1].0;
    assert_eq!(h.p.doc.name(ceiling), Ok("L1"));
}

#[test]
fn settings_have_to_make_sense() {
    let mut h = plan();
    let view = h.view;
    for bad in [
        ViewSettings {
            scale: 0,
            ..Default::default()
        },
        ViewSettings {
            cut_height: Some(-1.0),
            ..Default::default()
        },
        ViewSettings {
            filters: vec![FilterUse {
                filter: view,
                visible: true,
                graphics: Graphics::default(),
            }],
            ..Default::default()
        },
    ] {
        let set = h.p.doc.transact("Bad", |t| t.set_view_settings(view, bad));
        assert!(set.is_err());
    }
}

#[test]
fn upright_views_hide_elements_one_by_one() {
    let Plan { mut p, walls, .. } = plan();
    let [wall, other] = walls;
    let l1 = p.l1;
    let door = p.doc.transact("Door", |t| {
        let doors = t.load_family("Door", Category::Doors)?;
        let door = t.create_type(doors, "1000")?;
        t.set_parameter(door, BuiltIn::Width, Value::Length(1000.0))?;
        t.set_parameter(door, BuiltIn::Height, Value::Length(2000.0))?;
        t.place_opening(&OpeningPlacement {
            type_id: door,
            host: wall,
            level: l1,
            along: 2000.0,
            sill: 0.0,
            opens_out: false,
            hinge_far: false,
        })
    });
    let door = door.unwrap();
    let model = BuildingModel::new(&p.doc);
    // A door on its own keeps the wall that it is in, but not others.
    let rest = p.doc.all_but(&[door].into());
    assert!(rest.contains(&other) && !rest.contains(&wall) && !rest.contains(&l1));
    let (shown, gone) = model.hiding(&p.doc, &Default::default(), &rest);
    assert_eq!(shown.walls().keys().collect::<Vec<_>>(), [&wall]);
    assert!(gone.contains(&other));
    assert_eq!(
        p.doc.all_in(&[Category::Walls].into()),
        [wall, other].into()
    );

    let usual = p.doc.upright(None);
    assert_eq!(usual.visual_style(), VisualStyle::Shaded);
    let side = p.doc.upright(Some(Side::Facing(Facing::North)));
    assert_eq!(side.visual_style(), VisualStyle::HiddenLine);
    let hide = |p: &mut Project, id| {
        let upright = Upright {
            elements: [id].into(),
            ..p.doc.upright(None)
        };
        p.doc.transact("Hide", |t| t.set_upright(upright))
    };
    hide(&mut p, other).unwrap();
    assert!(p.doc.upright(None).hides());
    p.doc.transact("Delete", |t| t.delete(other)).unwrap();
    assert!(!p.doc.upright(None).hides(), "forgotten once it is gone");
    assert!(hide(&mut p, other).is_err());
}

#[test]
fn detail_suits_the_scale_unless_it_is_chosen() {
    let at = |scale, detail| ViewSettings {
        scale,
        detail,
        ..Default::default()
    };
    let mut doc = project().doc;
    // A plan there already, at 1:100, coarse as that scale is.
    let plan = doc
        .views()
        .into_iter()
        .find(|(_, k)| k.level() == doc.levels()[0])
        .unwrap()
        .0;
    let plan_level = |doc: &Document| doc.detail_level(&doc.view_settings(plan).unwrap());
    assert_eq!(doc.view_scale(plan).unwrap(), 100);
    assert_eq!(plan_level(&doc), DetailLevel::Coarse);
    let levels = |doc: &Document| [100, 50, 20].map(|s| doc.detail_level(&at(s, None)));
    assert_eq!(levels(&doc), DetailLevel::ALL);
    let chosen = at(100, Some(DetailLevel::Fine));
    assert_eq!(doc.detail_level(&chosen), DetailLevel::Fine);

    let mut set = |fine, medium| {
        let scales = DetailScales { fine, medium };
        doc.transact("Scales", |t| t.set_detail_scales(scales))
    };
    assert!(set(100, 50).is_err());
    set(50, 100).unwrap();
    use DetailLevel::{Fine, Medium};
    assert_eq!(levels(&doc), [Medium, Fine, Fine]);
    // Only new views follow: the plan stays as it was, now by choice.
    assert_eq!(plan_level(&doc), DetailLevel::Coarse);
    assert_eq!(
        doc.view_settings(plan).unwrap().detail,
        Some(DetailLevel::Coarse)
    );
    doc.transact("Back", |t| t.set_detail_scales(Default::default()))
        .unwrap();
    assert_eq!(doc.project().detail, None);
}

#[test]
fn plans_show_other_levels_under_theirs() {
    let mut p = project();
    let (l1, l2) = (p.l1, p.l2);
    let doc = &mut p.doc;
    let view = doc.views().into_iter().find(|(_, k)| k.level() == l2);
    let view = view.unwrap().0;
    let under = |level| Some(Underlay { level, up: false });
    doc.transact("Under", |t| t.set_underlay(view, under(l1)))
        .unwrap();
    assert_eq!(doc.underlay(view), under(l1));
    let own = doc.transact("Own", |t| t.set_underlay(view, under(l2)));
    assert!(own.is_err());

    // Its pattern goes when that is deleted, and so does a level.
    let pattern = OwnLinePattern {
        name: "Fine".into(),
        marks: vec![LineMark::Dash(1.0), LineMark::Space(2.0)],
    };
    let pattern = doc
        .transact("Pattern", |t| t.add_line_pattern(pattern))
        .unwrap();
    let mut style = doc.underlay_style();
    assert!(style.graphics.halftone && style.brightness == 65);
    style.graphics.pattern = Some(LinePattern::Own(pattern));
    doc.transact("Style", |t| t.set_underlay_style(style))
        .unwrap();
    let again = Document::from_file(&doc.to_file()).unwrap();
    assert_eq!(again.underlay_style(), style);
    assert_eq!(again.underlay(view), under(l1));
    doc.transact("Delete", |t| t.delete(pattern)).unwrap();
    assert_eq!(doc.underlay_style(), UnderlayStyle::default());
    style.graphics.pattern = None;
    style.brightness = 101;
    assert!(
        doc.transact("Style", |t| t.set_underlay_style(style))
            .is_err()
    );
    doc.transact("Delete", |t| t.delete(l1)).unwrap();
    assert_eq!(doc.underlay(view), None);
}

#[test]
fn templates_say_the_scale_of_elevations_and_sections() {
    let mut h = plan();
    let [south, north] = [Facing::South, Facing::North].map(Side::Facing);
    let placed = |facing| Placed::Elevation(facing);
    h.edit(|t| t.set_side_scale(south, 50));
    h.edit(|t| t.set_side_scale(north, 200));
    let template = h.edit(|t| t.create_upright_template("Sides", Some(south)));
    let sheet = |scale| Sheet {
        number: "A1".into(),
        name: "North".into(),
        viewports: vec![Viewport {
            view: placed(Facing::North),
            at: Point2::new(200.0, 200.0),
            scale,
            part: None,
        }],
        ..Default::default()
    };
    let on = h.edit(|t| t.create_sheet(sheet(200)));
    let scales = |h: &Plan| {
        let sheet = h.p.doc.sheet(on).unwrap();
        (h.p.doc.side_scale(north), sheet.viewports[0].scale)
    };
    h.edit(|t| t.set_upright_template(Some(north), Some(template)));
    assert_eq!(scales(&h), (50, 50), "as it was made");
    let mut settings = h.p.doc.template(template).unwrap().settings.clone();
    settings.scale = 20;
    h.edit(|t| t.set_view_settings(template, settings));
    assert_eq!(scales(&h), (20, 20));
    assert_eq!(h.p.doc.side_scale(south), 50, "it does not follow it");

    // Neither the view nor its sheet can say otherwise.
    let doc = &mut h.p.doc;
    let by_itself = doc.transact("Scale", |t| t.set_side_scale(north, 100));
    assert!(matches!(by_itself, Err(Error::Locked(_))));
    let on_sheet = doc.transact("Scale", |t| t.set_sheet(on, sheet(100)));
    assert!(matches!(on_sheet, Err(Error::Locked(_))));
    doc.transact("Off", |t| {
        t.set_sheet(
            on,
            Sheet {
                viewports: vec![],
                ..sheet(1)
            },
        )
    })
    .unwrap();
    // One that is put on a sheet is as large as the template says.
    doc.transact("On", |t| t.set_sheet(on, sheet(100))).unwrap();
    assert_eq!(scales(&h), (20, 20));

    // What it had of its own comes back.
    h.edit(|t| t.set_template_free(template, [Setting::Scale].into()));
    assert_eq!(scales(&h), (200, 200));
    h.edit(|t| t.set_template_free(template, [].into()));
    assert_eq!(scales(&h), (20, 20));
    h.edit(|t| t.set_upright_template(Some(north), None));
    assert_eq!(scales(&h), (200, 200));

    // Those of 3D views have none to give.
    let solid = h.edit(|t| t.create_upright_template("Solid", None));
    h.edit(|t| t.set_upright_template(Some(north), Some(solid)));
    assert_eq!(scales(&h), (200, 200));
}

#[test]
fn templates_of_older_files_leave_scales_alone() {
    let mut h = plan();
    let south = Side::Facing(Facing::South);
    h.edit(|t| t.set_side_scale(south, 50));
    let template = h.edit(|t| t.create_upright_template("Sides", Some(south)));
    h.edit(|t| t.set_upright_template(Some(south), Some(template)));
    let mut settings = h.p.doc.template(template).unwrap().settings.clone();
    settings.scale = 100;
    h.edit(|t| t.set_view_settings(template, settings));
    let now = format!("\"version\":{FORMAT_VERSION}");
    let file = h.p.doc.to_file();
    assert!(file.contains(&now));
    let old = Document::from_file(&file.replace(&now, "\"version\":130")).unwrap();
    assert_eq!(old.side_scale(south), 50);
    let same = Document::from_file(&file).unwrap();
    assert_eq!(same.side_scale(south), 100);
}
