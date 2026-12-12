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
    }
}

impl Plan {
    fn edit<T>(&mut self, edit: impl FnOnce(&mut Transaction<'_>) -> Result<T>) -> T {
        self.p.doc.transact("Edit", edit).unwrap()
    }

    fn set(&mut self, edit: impl FnOnce(&mut ViewSettings)) {
        let mut settings = self.p.doc.view_settings(self.view).unwrap().clone();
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
    };
    h.set(|s| s.filters.push(used(all, true, faded)));
    assert_eq!(h.looks(), [Some(faded), Some(colored(BLUE))]);
    h.set(|s| s.filters[0].visible = false);
    assert_eq!(h.looks(), [Some(faded), None]);
    h.edit(|t| t.delete(b));
    assert_eq!(h.looks(), [Some(faded), Some(faded)]);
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
    let mut settings = h.p.doc.view_settings(other).unwrap().clone();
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
fn views_are_copied_and_named() {
    let mut h = plan();
    let view = h.view;
    h.edit(|t| t.create_note(view, Point2::new(0.0, 0.0), "Hello"));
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
