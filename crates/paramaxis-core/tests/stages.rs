//! Phases, design options, groups and assemblies.

mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

/// Four walls round a space, clockwise from the bottom left.
fn room(p: &mut Project) -> [ElementId; 4] {
    let corners = [(0.0, 0.0), (0.0, 4000.0), (6000.0, 4000.0), (6000.0, 0.0)];
    [0, 1, 2, 3].map(|i| {
        let ((a, b), (c, d)) = (corners[i], corners[(i + 1) % 4]);
        let placement = WallPlacement {
            line: line(a, b, c, d),
            ..p.placement(WallExtent::UpToLevel(p.l2))
        };
        p.wall(&placement)
    })
}

fn plan(p: &Project) -> ElementId {
    p.doc.view_of(ViewKind::FloorPlan { level: p.l1 }).unwrap()
}

fn shown_in(p: &Project, view: ElementId) -> BuildingModel {
    BuildingModel::at(&p.doc, p.doc.moment_of(view))
}

#[test]
fn projects_start_with_two_phases_and_everything_new() {
    let mut p = project();
    let names = |doc: &Document| -> Vec<String> {
        let phases = doc.phases().into_iter();
        phases.map(|p| doc.name(p).unwrap().to_string()).collect()
    };
    assert_eq!(names(&p.doc), ["Existing", "New Construction"]);
    let wall = p.wall_to_l2();
    let [existing, new] = p.doc.phases()[..] else {
        panic!()
    };
    assert_eq!(
        p.value(wall, BuiltIn::PhaseCreated),
        Value::Element(Some(new))
    );
    assert_eq!(
        p.value(wall, BuiltIn::PhaseDemolished),
        Value::Element(None)
    );
    assert_eq!(p.doc.moment_of(plan(&p)), None);

    // New work goes in the phase being worked in.
    p.doc.set_working_phase(Some(existing));
    let old = p.wall_to_l2();
    assert_eq!(
        p.value(old, BuiltIn::PhaseCreated),
        Value::Element(Some(existing))
    );
    p.doc.set_working_phase(None);

    let middle = p
        .doc
        .transact("Phase", |t| t.create_phase("Strip out", Some(existing)));
    let middle = middle.unwrap();
    assert_eq!(names(&p.doc), ["Existing", "Strip out", "New Construction"]);
    assert!(p.doc.transact("No", |t| t.delete(middle)).is_err());
    assert!(
        p.doc
            .transact("No", |t| t.create_phase("Existing", None))
            .is_err()
    );
    assert!(
        p.doc
            .transact("No", |t| t.combine_phases(existing, new))
            .is_err()
    );
    p.doc
        .transact("Merge", |t| t.combine_phases(middle, new))
        .unwrap();
    p.doc
        .transact("Merge", |t| t.combine_phases(existing, new))
        .unwrap();
    assert_eq!(names(&p.doc), ["New Construction"]);
    assert_eq!(
        p.value(old, BuiltIn::PhaseCreated),
        Value::Element(Some(new))
    );
    assert_eq!(p.doc.undo(2), 2);
    assert_eq!(names(&p.doc).len(), 3);
}

#[test]
fn views_show_the_building_as_it_is_in_their_phase() {
    let mut p = project();
    let [existing, new] = p.doc.phases()[..] else {
        panic!()
    };
    p.doc.set_working_phase(Some(existing));
    let walls = room(&mut p);
    p.doc.set_working_phase(None);
    // One end is taken down, and the room made longer.
    let (top, right, bottom) = (walls[1], walls[2], walls[3]);
    p.set(right, BuiltIn::PhaseDemolished, Value::Element(Some(new)))
        .unwrap();
    let mut added = vec![];
    for l in [
        line(6000.0, 4000.0, 9000.0, 4000.0),
        line(9000.0, 4000.0, 9000.0, 0.0),
        line(9000.0, 0.0, 6000.0, 0.0),
    ] {
        let placement = WallPlacement {
            line: l,
            ..p.placement(WallExtent::UpToLevel(p.l2))
        };
        added.push(p.wall(&placement));
    }
    let new_room = p
        .doc
        .transact("Room", |t| t.create_room(p.l1, at(3000.0, 2000.0)))
        .unwrap();

    // When all is done, the old end wall is gone.
    let done = BuildingModel::new(&p.doc);
    assert!(!done.walls().contains_key(&right));
    assert_eq!(done.walls().len(), 6);
    let area = |m: &BuildingModel, id| m.rooms()[&id].area() / 1e6;
    assert!((area(&done, new_room) - 8.8 * 3.8).abs() < 1e-6);

    // The plan of the new work shows it too, as demolished, but it does not
    // divide the room.
    let view = plan(&p);
    let now = shown_in(&p, view);
    assert_eq!(now.walls().len(), 7);
    assert!((area(&now, new_room) - area(&done, new_room)).abs() < 1e-6);
    let graphics =
        |p: &Project, model: &BuildingModel, view, id| p.doc.look(view, model).unwrap().of(id);
    assert_eq!(
        graphics(&p, &now, view, added[0]),
        Some(Graphics::default())
    );
    assert!(graphics(&p, &now, view, top).unwrap().halftone);
    let red = graphics(&p, &now, view, right).unwrap();
    assert!(red.color.is_some() && !red.halftone);

    // A plan of what was there has its own room, and nothing new.
    let before = p.doc.transact("View", |t| {
        let copy = t.duplicate_view(view, "As found", false)?;
        t.set_view_phase(copy, Some(existing))?;
        Ok(copy)
    });
    let before = before.unwrap();
    p.doc.set_working_phase(p.doc.phase_of(before));
    let old_room = p
        .doc
        .transact("Room", |t| t.create_room(p.l1, at(3000.0, 2000.0)))
        .unwrap();
    let then = shown_in(&p, before);
    assert_eq!(then.walls().keys().copied().collect::<Vec<_>>(), walls);
    assert_eq!(then.rooms().keys().copied().collect::<Vec<_>>(), [old_room]);
    assert!((area(&then, old_room) - 5.8 * 3.8).abs() < 1e-6);
    assert!(p.doc.look(before, &then).unwrap().of(bottom).is_some());
    // Schedules are of the finished building.
    let rooms = p.doc.transact("S", |t| {
        t.create_schedule(Schedule::standard(Category::Rooms))
    });
    let rows = p
        .doc
        .schedule_rows(rooms.unwrap(), &BuildingModel::new(&p.doc))
        .unwrap();
    let listed = rows
        .iter()
        .filter(|r| matches!(r, ScheduleRow::Elements(_)))
        .count();
    assert_eq!(listed, 1);

    // A filter that leaves demolition out leaves it out of the model too.
    let mut settings = p.doc.view_settings(view).unwrap().into_owned();
    settings.phase_filter = PhaseFilter::ShowComplete;
    p.doc
        .transact("F", |t| t.set_view_settings(view, settings))
        .unwrap();
    assert_eq!(p.doc.moment_of(view), None);
    let look = p.doc.look(view, &done).unwrap();
    assert_eq!(look.of(top), Some(Graphics::default()));
}

#[test]
fn schedules_list_a_phase() {
    let mut p = project();
    let [existing, new] = p.doc.phases()[..] else {
        panic!()
    };
    let walls = [0, 1, 2, 3].map(|_| p.wall_to_l2());
    let [stays, goes, added, brief] = walls;
    let schedule = p.doc.transact("Phases", |t| {
        t.set_phases(stays, existing, None)?;
        t.set_phases(goes, existing, Some(new))?;
        t.set_phases(brief, new, Some(new))?;
        t.create_schedule(Schedule::standard(Category::Walls))
    });
    let schedule = schedule.unwrap();
    let done = BuildingModel::new(&p.doc);
    let mut listed = |phase, filter| {
        let settings = Schedule {
            phase,
            phase_filter: filter,
            ..p.doc.schedule(schedule).unwrap().clone()
        };
        p.doc
            .transact("S", |t| t.set_schedule(schedule, settings))
            .unwrap();
        let model = p.doc.model_listed(schedule, &done);
        let rows = p.doc.schedule_rows(schedule, &model).unwrap();
        let ids = rows.into_iter().flat_map(|r| match r {
            ScheduleRow::Elements(ids) => ids,
            _ => vec![],
        });
        ids.collect::<Vec<_>>()
    };
    use PhaseFilter as F;
    assert_eq!(listed(None, F::ShowComplete), [stays, added]);
    assert_eq!(listed(None, F::ShowAll), walls);
    assert_eq!(listed(None, F::ShowNew), [added]);
    assert_eq!(listed(None, F::ShowPrevious), [stays]);
    assert_eq!(listed(None, F::ShowDemolitionAndNew), [goes, added, brief]);
    assert_eq!(listed(Some(existing), F::ShowComplete), [stays, goes]);
    assert_eq!(p.doc.moment_listed(schedule).unwrap().phase, existing);

    // Combining phases takes it along, and it has to be a phase.
    p.doc
        .transact("Combine", |t| t.combine_phases(existing, new))
        .unwrap();
    assert_eq!(p.doc.schedule(schedule).unwrap().phase, Some(new));
    let wrong = Schedule {
        phase: Some(stays),
        ..p.doc.schedule(schedule).unwrap().clone()
    };
    let set = p.doc.transact("S", |t| t.set_schedule(schedule, wrong));
    assert!(set.is_err());
}

#[test]
fn doors_keep_to_the_life_of_their_wall() {
    let mut p = project();
    let [existing, new] = p.doc.phases()[..] else {
        panic!()
    };
    p.doc.set_working_phase(Some(existing));
    let wall = p.wall_to_l2();
    p.doc.set_working_phase(None);
    let door = p.doc.transact("Door", |t| {
        let family = t.load_design("Door", Design::SingleDoor)?;
        let type_id = t.create_type(family, "A")?;
        t.place_opening(&OpeningPlacement {
            type_id,
            host: wall,
            level: p.l1,
            along: 2500.0,
            sill: 0.0,
            opens_out: false,
            hinge_far: false,
        })
    });
    let door = door.unwrap();
    // A new door in an old wall: the wall was whole before.
    let moment = |phase, demolition| {
        Some(Moment {
            phase,
            demolition,
            options: Default::default(),
        })
    };
    let then = BuildingModel::at(&p.doc, moment(existing, true));
    assert!(then.walls()[&wall].openings().is_empty());
    assert_eq!(
        BuildingModel::new(&p.doc).walls()[&wall].openings().len(),
        1
    );
    // An old door taken out of it leaves it whole again.
    p.doc
        .transact("Out", |t| t.set_phases(door, existing, Some(new)))
        .unwrap();
    assert!(
        BuildingModel::new(&p.doc).walls()[&wall]
            .openings()
            .is_empty()
    );
    let now = BuildingModel::at(&p.doc, moment(new, true));
    assert_eq!(now.walls()[&wall].openings().len(), 1);
    // Taking down the wall takes what is in it.
    p.doc
        .transact("Out", |t| {
            t.set_phases(door, existing, None)?;
            t.set_phases(wall, existing, Some(existing))
        })
        .unwrap();
    assert!(
        BuildingModel::at(&p.doc, moment(new, true))
            .walls()
            .is_empty()
    );
    let backwards = p
        .doc
        .transact("No", |t| t.set_phases(wall, new, Some(existing)));
    assert!(backwards.is_err());
}

#[test]
fn one_option_of_a_set_stands_at_a_time() {
    let mut p = project();
    let walls = room(&mut p);
    let mut model = BuildingModel::new(&p.doc);
    p.doc.take_changes();
    let set = p
        .doc
        .transact("Set", |t| t.create_option_set("Division"))
        .unwrap();
    let first = p.doc.options_in(set)[0];
    let second = p.doc.transact("Option", |t| t.create_option(set)).unwrap();
    let across = |p: &mut Project, option, x: f64| {
        p.doc.set_active_option(Some(option));
        let placement = WallPlacement {
            line: line(x, 0.0, x, 4000.0),
            ..p.placement(WallExtent::UpToLevel(p.l2))
        };
        let wall = p.wall(&placement);
        p.doc.set_active_option(None);
        wall
    };
    let (a, b) = (
        across(&mut p, first, 2000.0),
        across(&mut p, second, 4000.0),
    );
    let changes = p.doc.take_changes();
    model.update(&p.doc, Some(&changes));
    let has = |m: &BuildingModel| [a, b].map(|id| m.walls().contains_key(&id));
    assert_eq!(has(&model), [true, false]);
    assert_eq!(model.walls().len(), walls.len() + 1);

    // Working on the other puts it in place of the first, with no change to
    // the project itself.
    let state = p.doc.state();
    p.doc.set_active_option(Some(second));
    let touched = model.update(&p.doc, Some(&BTreeSet::new()));
    assert!(touched.contains(&a) && touched.contains(&b));
    assert_eq!(has(&model), [false, true]);
    assert_eq!(p.doc.state(), state);
    p.doc.set_active_option(None);

    let copy = p
        .doc
        .transact("Copy", |t| t.duplicate_option(second))
        .unwrap();
    assert_eq!(p.doc.elements_in(copy).len(), 1);
    assert!(p.doc.transact("No", |t| t.delete(first)).is_err());
    p.doc
        .transact("Primary", |t| t.make_primary(second))
        .unwrap();
    assert_eq!(has(&BuildingModel::new(&p.doc)), [false, true]);
    p.doc.transact("Accept", |t| t.accept_primary(set)).unwrap();
    assert_eq!(p.doc.option_of(b), None);
    assert!(p.doc.category(a).is_err() && p.doc.option_sets().is_empty());
    assert_eq!(BuildingModel::new(&p.doc).walls().len(), 5);
    p.doc.undo(1);
    assert_eq!(p.doc.option_of(a), Some(first));
}

#[test]
fn arrays_can_have_more_or_fewer() {
    let mut p = project();
    let wall = p.wall(&p.placement(WallExtent::Up(3000.0)));
    let start = |p: &Project, id| p.doc.wall_geometry(id).unwrap().location_line.start;
    let from = start(&p, wall);
    // How far each one is from the first.
    let shifts = |p: &Project, group| {
        let all = p.doc.array_of(group).into_iter();
        let all = all.map(|g| {
            let members = p.doc.group(g).unwrap().members().clone();
            let at = start(p, *members.first().unwrap());
            (
                (at.x - from.x).round() as i32,
                (at.y - from.y).round() as i32,
            )
        });
        all.collect::<Vec<_>>()
    };
    let step = ArrayStep::Row(at(0.0, 2000.0));
    let ids = BTreeSet::from([wall]);
    assert!(p.doc.can_group(&ids));
    let made = p
        .doc
        .transact("Array", |t| t.create_array(&ids, step, 3, ArrayKeeps::Step))
        .unwrap();
    assert_eq!(made.len(), 2);
    let group = p.doc.group_of(wall).unwrap();
    assert_eq!(shifts(&p, group), [(0, 0), (0, 2000), (0, 4000)]);
    let count = |p: &mut Project, n| {
        p.doc
            .transact("Count", |t| t.set_array_count(group, n).map(drop))
    };
    count(&mut p, 5).unwrap();
    assert_eq!(shifts(&p, group).last(), Some(&(0, 8000)));
    // One moved by itself goes back into line, and surplus ones go.
    let second = p.doc.array_of(group)[1];
    let members = p.doc.group(second).unwrap().members().clone();
    let push = |t: &mut Transaction<'_>| t.transform(&members, &Transform::translation(70.0, 0.0));
    p.doc.transact("Move", push).unwrap();
    assert_eq!(shifts(&p, group)[1], (70, 2000));
    count(&mut p, 2).unwrap();
    assert_eq!(shifts(&p, group), [(0, 0), (0, 2000)]);
    assert!(count(&mut p, 1).is_err() && count(&mut p, 501).is_err());
    // Turned as a whole, it goes on the way it now points.
    let all: BTreeSet<_> = p.doc.array_of(group).into_iter().collect();
    let all = all
        .iter()
        .flat_map(|g| p.doc.group(*g).unwrap().members().clone());
    let all: BTreeSet<_> = all.collect();
    let turn = Transform::rotation(from, std::f64::consts::FRAC_PI_2);
    p.doc
        .transact("Turn", |t| t.transform(&all, &turn))
        .unwrap();
    count(&mut p, 3).unwrap();
    assert_eq!(shifts(&p, group), [(0, 0), (-2000, 0), (-4000, 0)]);
    // A copy of one is not in it, and it goes on without its first.
    let second = p.doc.array_of(group)[1];
    let one = p.doc.group(second).unwrap().members().clone();
    let away = Transform::translation(0.0, 50_000.0);
    let copy = p.doc.transact("Copy", |t| t.copy(&one, &away)).unwrap();
    assert!(p.doc.array_of(p.doc.group_of(copy[0]).unwrap()).is_empty());
    assert_eq!(p.doc.array_of(group).len(), 3);
    p.doc.transact("Delete", |t| t.delete(wall)).unwrap();
    let left = p.doc.array_of(second);
    assert_eq!(left.len(), 2);
    p.doc
        .transact("Count", |t| t.set_array_count(second, 3))
        .unwrap();
    assert_eq!(shifts(&p, second), [(-2000, 0), (-4000, 0), (-6000, 0)]);
}

#[test]
fn arrays_keep_their_length_or_go_all_the_way_round() {
    for keeps in [ArrayKeeps::Whole, ArrayKeeps::Circle] {
        let mut p = project();
        let mut placement = p.placement(WallExtent::Up(3000.0));
        placement.line = line(5000.0, -500.0, 5000.0, 500.0);
        let wall = p.wall(&placement);
        let step = match keeps {
            ArrayKeeps::Whole => ArrayStep::Row(at(3000.0, 0.0)),
            _ => ArrayStep::Ring(at(0.0, 0.0), 180.0),
        };
        let make = |t: &mut Transaction<'_>| t.create_array(&[wall].into(), step, 2, keeps);
        p.doc.transact("Array", make).unwrap();
        let group = p.doc.group_of(wall).unwrap();
        p.doc
            .transact("Count", |t| t.set_array_count(group, 4))
            .unwrap();
        let middles = p.doc.array_of(group).into_iter().map(|g| {
            let members = p.doc.group(g).unwrap().members().clone();
            let line = p.doc.wall_geometry(*members.first().unwrap()).unwrap();
            let m = line.location_line.at(500.0);
            (m.x.round() as i32, m.y.round() as i32)
        });
        let middles: Vec<_> = middles.collect();
        match keeps {
            ArrayKeeps::Whole => {
                assert_eq!(middles, [(5000, 0), (6000, 0), (7000, 0), (8000, 0)]);
            }
            _ => assert_eq!(middles, [(5000, 0), (0, 5000), (-5000, 0), (0, -5000)]),
        }
    }
}

#[test]
fn groups_copy_move_and_follow_each_other() {
    let mut p = project();
    let walls = room(&mut p);
    let ids = BTreeSet::from(walls);
    let group = p
        .doc
        .transact("Group", |t| t.create_group("Cell", &ids))
        .unwrap();
    assert_eq!(p.doc.group_of(walls[2]), Some(group));
    assert!(
        p.doc
            .transact("No", |t| t.create_group("Other", &ids))
            .is_err()
    );
    let kind = p.doc.group(group).unwrap().kind;
    assert_eq!(p.doc.name(group), Ok("Cell"));

    // One beside it, one turned round and one upstairs.
    let l2 = p.l2;
    let beside = p
        .doc
        .transact("Place", |t| t.place_group(kind, p.l1, at(13_000.0, 2000.0)));
    let beside = beside.unwrap();
    let upstairs = p
        .doc
        .transact("Place", |t| t.place_group(kind, l2, at(3000.0, 2000.0)));
    let upstairs = upstairs.unwrap();
    let copied = p.doc.transact("Copy", |t| {
        t.copy(
            &ids,
            &Transform::rotation(at(3000.0, -5000.0), std::f64::consts::FRAC_PI_2),
        )
    });
    let turned = p.doc.group_of(copied.unwrap()[0]).unwrap();
    assert_eq!(p.doc.copies_of(kind).len(), 4);
    let upper = *p.doc.group(upstairs).unwrap().members().first().unwrap();
    // There is no level above to reach, so it is as tall as it was.
    assert_eq!(p.extent(upper), (3000.0, 6000.0));

    // Change one, and the others follow once it is finished.
    p.doc
        .transact("Edit", |t| {
            let extra = WallPlacement::new(
                t.default_wall_type(),
                p.l1,
                line(0.0, 1000.0, 6000.0, 1000.0),
                WallExtent::Up(2000.0),
            );
            let extra = t.create_wall(&extra)?;
            let mut members = t.group(group)?.members().clone();
            members.remove(&walls[3]);
            members.insert(extra);
            t.set_group_members(group, &members)?;
            t.delete(walls[3])?;
            assert_eq!(t.finish_group(group)?, 3);
            Ok(())
        })
        .unwrap();
    let spans = |p: &Project, group| -> Vec<[i64; 4]> {
        let members = p.doc.group(group).unwrap().members().iter();
        let mut lines: Vec<_> = members
            .map(|id| {
                let l = p.doc.wall_geometry(*id).unwrap().centerline;
                let mut ends = [l.start, l.end].map(|q| [q.x.round() as i64, q.y.round() as i64]);
                ends.sort();
                [ends[0][0], ends[0][1], ends[1][0], ends[1][1]]
            })
            .collect();
        lines.sort();
        lines
    };
    let here = spans(&p, group);
    assert_eq!(here.len(), 4);
    let there = |[a, b, c, d]: [i64; 4]| [a + 10_000, b, c + 10_000, d];
    assert_eq!(
        spans(&p, beside),
        here.iter().map(|s| there(*s)).collect::<Vec<_>>()
    );
    assert_eq!(spans(&p, upstairs), here);
    // Turned a quarter about (3000, -5000).
    let mut round: Vec<_> = here
        .iter()
        .map(|[a, b, c, d]| {
            let turn = |x: i64, y: i64| [3000 - (y + 5000), -5000 + (x - 3000)];
            let mut ends = [turn(*a, *b), turn(*c, *d)];
            ends.sort();
            [ends[0][0], ends[0][1], ends[1][0], ends[1][1]]
        })
        .collect();
    round.sort();
    assert_eq!(spans(&p, turned), round);

    // Moving one takes its frame along, so the rest still line up.
    let members = p.doc.group(beside).unwrap().members().clone();
    p.doc
        .transact("Move", |t| t.move_joined(&members, 0.0, 500.0))
        .unwrap();
    assert_eq!(p.doc.group(beside).unwrap().position, at(13_000.0, 2500.0));
    let text = p.doc.to_file();
    assert_eq!(Document::from_file(&text).unwrap().to_file(), text);

    // A group goes with the last of it, and its kind with the last copy.
    p.doc.transact("Ungroup", |t| t.ungroup(beside)).unwrap();
    for id in [group, upstairs, turned] {
        let members = p.doc.group(id).unwrap().members().clone();
        p.doc
            .transact("Delete", |t| {
                members.iter().try_for_each(|m| t.delete(*m).map(|_| ()))
            })
            .unwrap();
        assert!(p.doc.group(id).is_err());
    }
    assert!(p.doc.group_kinds().is_empty());
    assert_eq!(BuildingModel::new(&p.doc).walls().len(), 4);
}

#[test]
fn assemblies_have_views_of_their_own() {
    let mut p = project();
    let walls = room(&mut p);
    let ids = BTreeSet::from([walls[0], walls[1]]);
    let assembly = p
        .doc
        .transact("A", |t| t.create_assembly("Corner", &ids))
        .unwrap();
    let made = p
        .doc
        .transact("Views", |t| t.create_assembly_views(assembly));
    let (view, sheet) = made.unwrap();
    assert_eq!(p.doc.name(view), Ok("Corner"));
    assert_eq!(p.doc.sheet(sheet).unwrap().viewports.len(), 1);
    let model = BuildingModel::new(&p.doc);
    let look = p.doc.look(view, &model).unwrap();
    let shown = walls.map(|w| look.of(w).is_some());
    assert_eq!(shown, [true, true, false, false]);
    let text = p.doc.to_file();
    assert_eq!(Document::from_file(&text).unwrap().to_file(), text);
    p.doc.transact("Undo", |t| t.disassemble(assembly)).unwrap();
    assert!(p.doc.view_kind(view).is_err());
    assert!(p.doc.sheet(sheet).unwrap().viewports.is_empty());
    assert_eq!(BuildingModel::new(&p.doc).walls().len(), 4);
}

#[test]
fn elevations_and_3d_views_have_phases_too() {
    let mut p = project();
    let [existing, new] = p.doc.phases()[..] else {
        panic!()
    };
    let (gone, built) = (p.wall_to_l2(), p.wall_to_l2());
    p.doc
        .transact("Demolish", |t| t.set_phases(gone, existing, Some(new)))
        .unwrap();
    // Usually it is the finished building.
    let upright = p.doc.upright(None);
    assert_eq!(p.doc.moment_on(&upright), None);
    assert!(!p.doc.paints(&upright));

    let set = |p: &mut Project, phase, filter| {
        p.doc
            .transact("View", |t| {
                t.set_upright(Upright {
                    phase,
                    phase_filter: Some(filter),
                    ..t.upright(None)
                })
            })
            .unwrap();
        let upright = p.doc.upright(None);
        let model = BuildingModel::at(&p.doc, p.doc.moment_on(&upright));
        let painted = p.doc.painted(&upright, &model);
        (model, painted)
    };
    let (model, painted) = set(&mut p, None, PhaseFilter::ShowAll);
    assert_eq!(model.walls().len(), 2);
    assert!(painted.gone.is_empty());
    assert!(painted.paints.contains_key(&gone) && !painted.paints.contains_key(&built));
    let (_, painted) = set(&mut p, None, PhaseFilter::ShowPreviousAndDemolition);
    assert_eq!(painted.gone, [built].into());
    let (model, painted) = set(&mut p, Some(existing), PhaseFilter::ShowComplete);
    assert!(model.walls().keys().eq([&gone]) && painted.paints.is_empty());

    // A template says which stages to show, but not of which phase.
    p.doc
        .transact("Template", |t| {
            let template =
                t.create_upright_template("Finished", Some(Side::Facing(Facing::South)))?;
            t.set_upright(Upright {
                phase_filter: Some(PhaseFilter::ShowNew),
                ..t.upright(None)
            })?;
            t.set_upright_template(None, Some(template))
        })
        .unwrap();
    let upright = p.doc.upright(None);
    assert_eq!(upright.filter_of_phases(), PhaseFilter::ShowComplete);
    assert_eq!(upright.phase, Some(existing));

    // It goes with the phase when that is merged into another.
    p.doc
        .transact("Merge", |t| t.combine_phases(existing, new))
        .unwrap();
    assert_eq!(p.doc.upright(None).phase, Some(new));
}

#[test]
fn views_can_show_an_option_that_is_not_primary() {
    let mut p = project();
    room(&mut p);
    let set = p
        .doc
        .transact("Set", |t| t.create_option_set("Division"))
        .unwrap();
    let first = p.doc.options_in(set)[0];
    let second = p.doc.transact("Option", |t| t.create_option(set)).unwrap();
    p.doc.set_active_option(Some(second));
    let placement = WallPlacement {
        line: line(3000.0, 0.0, 3000.0, 4000.0),
        ..p.placement(WallExtent::UpToLevel(p.l2))
    };
    let wall = p.wall(&placement);
    p.doc.set_active_option(None);
    let plan = p.doc.views()[0].0;
    // As usual, the primary.
    assert_eq!(p.doc.moment_of(plan), None);
    assert!(!BuildingModel::new(&p.doc).walls().contains_key(&wall));
    let mut settings = p.doc.view_settings(plan).unwrap().into_owned();
    settings.options.insert(set, second);
    p.doc
        .transact("Show", |t| t.set_view_settings(plan, settings.clone()))
        .unwrap();
    let moment = p.doc.moment_of(plan).expect("its own moment");
    assert!(
        BuildingModel::at(&p.doc, Some(moment))
            .walls()
            .contains_key(&wall)
    );
    // Choosing the one that is usual anyway changes nothing.
    settings.options.insert(set, first);
    p.doc
        .transact("Show", |t| t.set_view_settings(plan, settings.clone()))
        .unwrap();
    assert_eq!(p.doc.moment_of(plan), None);
    // An option is only of its own set.
    let other = p
        .doc
        .transact("Set", |t| t.create_option_set("Roof"))
        .unwrap();
    settings.options.insert(other, second);
    assert!(
        p.doc
            .transact("No", |t| t.set_view_settings(plan, settings))
            .is_err()
    );
    // A set that is gone is forgotten.
    p.doc.transact("Gone", |t| t.accept_primary(set)).unwrap();
    assert!(p.doc.view_settings(plan).unwrap().options.is_empty());
}

#[test]
fn phase_filters_can_be_of_ones_own() {
    use paramaxis_core::Shown;
    let mut p = project();
    let walls = room(&mut p);
    let shows = [
        Shown::Hidden,
        Shown::Usual,
        Shown::Overridden,
        Shown::Hidden,
    ];
    let own = p
        .doc
        .transact("Filter", |t| t.create_phase_filter("Old only", shows))
        .unwrap();
    assert!(
        p.doc
            .transact("No", |t| t.create_phase_filter("Show All", shows))
            .is_err()
    );
    assert!(
        p.doc
            .transact("No", |t| t.create_phase_filter("Old only", shows))
            .is_err()
    );
    let filter = PhaseFilter::Own(own);
    assert!(
        p.doc
            .phase_filters()
            .iter()
            .any(|(f, n)| *f == filter && n == "Old only")
    );
    assert_eq!(p.doc.phase_graphics(filter, PhaseStatus::New), None);
    assert_eq!(
        p.doc.phase_graphics(filter, PhaseStatus::Existing),
        Some(Graphics::default())
    );
    let red = p
        .doc
        .phase_graphics(filter, PhaseStatus::Demolished)
        .unwrap();
    assert!(red.color.is_some());
    // The project says how what is overridden is drawn.
    let green = Graphics {
        color: Some(Color { r: 0, g: 150, b: 0 }),
        ..Graphics::default()
    };
    p.doc
        .transact("Green", |t| {
            t.set_status_graphics(PhaseStatus::Demolished, Some(green))
        })
        .unwrap();
    assert_eq!(
        p.doc.phase_graphics(filter, PhaseStatus::Demolished),
        Some(green)
    );
    // A plan that uses it hides what is new.
    let plan = p.doc.views()[0].0;
    let mut settings = p.doc.view_settings(plan).unwrap().into_owned();
    settings.phase_filter = filter;
    p.doc
        .transact("Use", |t| t.set_view_settings(plan, settings))
        .unwrap();
    let model = BuildingModel::new(&p.doc);
    let look = p.doc.look(plan, &model).unwrap();
    assert_eq!(look.of(walls[0]), None);
    drop(look);
    // Without it, views go back to showing all.
    p.doc
        .transact("Rename", |t| t.rename(own, "Older"))
        .unwrap();
    assert_eq!(p.doc.phase_filter_name(filter), "Older");
    p.doc
        .transact("Delete", |t| t.delete(own).map(drop))
        .unwrap();
    assert_eq!(
        p.doc.view_settings(plan).unwrap().phase_filter,
        PhaseFilter::ShowAll
    );
}

#[test]
fn model_lines_have_phases() {
    let mut p = project();
    let [existing, new] = p.doc.phases()[..] else {
        panic!()
    };
    let points = vec![at(0.0, 0.0), at(3000.0, 0.0)];
    let l1 = p.l1;
    let line = p
        .doc
        .transact("Line", |t| {
            t.create_model_line(WorkPlane::Level(l1), points, false)
        })
        .unwrap();
    assert_eq!(
        p.value(line, BuiltIn::PhaseCreated),
        Value::Element(Some(new))
    );
    let moment = |phase| {
        Some(Moment {
            phase,
            demolition: false,
            options: Default::default(),
        })
    };
    let has = |p: &Project, phase| {
        BuildingModel::at(&p.doc, moment(phase))
            .components()
            .contains_key(&line)
    };
    assert!(
        has(&p, new) && !has(&p, existing),
        "new lines are not there before"
    );
    p.doc
        .transact("Old", |t| {
            t.set_parameter(line, BuiltIn::PhaseCreated, Value::Element(Some(existing)))
        })
        .unwrap();
    assert!(has(&p, existing));
    p.doc
        .transact("Gone", |t| {
            t.set_parameter(
                line,
                BuiltIn::PhaseDemolished,
                Value::Element(Some(existing)),
            )
        })
        .unwrap();
    assert!(!has(&p, new), "taken down");
}
