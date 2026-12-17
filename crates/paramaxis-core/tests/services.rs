mod common;

use std::collections::BTreeSet;

use common::{Project, project};
use paramaxis_core::*;

fn at(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn system(p: &Project, class: SystemClass) -> ElementId {
    let mut systems = p.doc.systems().into_iter();
    systems
        .find(|s| p.doc.system(*s).unwrap().class == class)
        .unwrap()
}

fn run(
    p: &mut Project,
    category: Category,
    class: SystemClass,
    ends: [(f64, f64, f64); 2],
    size: [f64; 2],
) -> ElementId {
    let (kind, system, level) = (p.doc.types_in(category)[0], system(p, class), p.l1);
    let ends = ends.map(|(x, y, z)| (at(x, y), z));
    p.doc
        .transact("Run", |t| t.create_run(kind, level, system, ends, size))
        .unwrap()
}

fn duct(p: &mut Project, ends: [(f64, f64, f64); 2], size: [f64; 2]) -> ElementId {
    run(p, Category::Ducts, SystemClass::SupplyAir, ends, size)
}

fn place(p: &mut Project, name: &str, x: f64, y: f64, z: f64) -> ElementId {
    let level = p.l1;
    let entry = starter::LIBRARY.iter().find(|e| e.name == name).unwrap();
    p.doc
        .transact("Place", |t| {
            let family = t.load_family_file(entry.file)?;
            let kind = t.types_of(family)[0];
            t.place_component(kind, level, z, at(x, y))
        })
        .unwrap()
}

fn number(p: &Project, id: ElementId, b: BuiltIn) -> f64 {
    match p.value(id, b) {
        Value::Number(v) | Value::Length(v) => v,
        other => panic!("{other:?}"),
    }
}

#[test]
fn fittings_are_found_wherever_runs_meet() {
    let mut p = project();
    let big = [400.0, 250.0];
    let main = duct(&mut p, [(0.0, 0.0, 2700.0), (6000.0, 0.0, 2700.0)], big);
    let turned = duct(
        &mut p,
        [(6000.0, 0.0, 2700.0), (6000.0, 3000.0, 2700.0)],
        big,
    );
    let branch = duct(
        &mut p,
        [(3000.0, 0.0, 2700.0), (3000.0, 2000.0, 2700.0)],
        [200.0; 2],
    );
    let smaller = duct(
        &mut p,
        [(6000.0, 3000.0, 2700.0), (6000.0, 5000.0, 2700.0)],
        [300.0, 200.0],
    );
    let riser = duct(
        &mut p,
        [(6000.0, 5000.0, 2700.0), (6000.0, 5000.0, 3600.0)],
        [300.0, 200.0],
    );
    // One of another system, and one that only passes above, meet nothing.
    run(
        &mut p,
        Category::Ducts,
        SystemClass::ReturnAir,
        [(0.0, 0.0, 2700.0), (0.0, 900.0, 2700.0)],
        big,
    );
    duct(
        &mut p,
        [(1500.0, 0.0, 2000.0), (1500.0, 900.0, 2000.0)],
        big,
    );

    let mut model = BuildingModel::new(&p.doc);
    let kinds = |p: &Project, model: &BuildingModel| {
        let mut kinds: Vec<_> = p.doc.fittings(model).iter().map(|f| f.kind).collect();
        kinds.sort();
        kinds
    };
    use FittingKind::*;
    assert_eq!(kinds(&p, &model), [Elbow, Elbow, Tee, Transition]);
    let tee = p
        .doc
        .fittings(&model)
        .into_iter()
        .find(|f| f.kind == Tee)
        .unwrap();
    assert_eq!(tee.runs, [branch, main]);
    assert_eq!(
        p.doc.connected(main, &model),
        BTreeSet::from([main, turned, branch, smaller, riser])
    );

    // The elbow goes, and a cross comes, as runs change.
    p.doc.take_changes();
    p.doc.transact("Delete", |t| t.delete(turned)).unwrap();
    let opposite = duct(
        &mut p,
        [(3000.0, 0.0, 2700.0), (3000.0, -2000.0, 2700.0)],
        [200.0; 2],
    );
    let changes = p.doc.take_changes();
    let touched = model.update(&p.doc, Some(&changes));
    assert!(touched.contains(&main) || touched.contains(&branch));
    assert_eq!(kinds(&p, &model), [Elbow, Cross]);
    assert!(p.doc.connected(opposite, &model).contains(&branch));
    let fresh = BuildingModel::new(&p.doc);
    assert_eq!(
        model.components(),
        fresh.components(),
        "updating is the same as starting again"
    );
}

#[test]
fn runs_have_slopes_sizes_and_speeds() {
    let mut p = project();
    let drain = run(
        &mut p,
        Category::Pipes,
        SystemClass::Drainage,
        [(0.0, 0.0, 100.0), (4000.0, 0.0, 0.0)],
        [110.0, 7.0],
    );
    assert_eq!(number(&p, drain, BuiltIn::Slope), -2.5);
    assert_eq!(number(&p, drain, BuiltIn::RunDiameter), 110.0);
    assert!(p.doc.parameter(drain, BuiltIn::OpeningHeight).is_err());
    let air = duct(
        &mut p,
        [(0.0, 0.0, 2700.0), (4000.0, 0.0, 2700.0)],
        [500.0, 400.0],
    );
    p.set(air, BuiltIn::Flow, Value::Number(1000.0)).unwrap();
    // A cubic metre a second through a fifth of a square metre.
    assert_eq!(number(&p, air, BuiltIn::Velocity), 5.0);
    assert!(p.set(air, BuiltIn::Velocity, Value::Number(1.0)).is_err());
    assert!(p.set(air, BuiltIn::Flow, Value::Number(-1.0)).is_err());
    assert!(
        p.set(air, BuiltIn::OpeningWidth, Value::Length(0.0))
            .is_err()
    );
    p.set(air, BuiltIn::OpeningWidth, Value::Length(250.0))
        .unwrap();
    assert_eq!(number(&p, air, BuiltIn::Velocity), 10.0);

    // Air does not go in pipes, nor systems that are in use.
    let supply = system(&p, SystemClass::SupplyAir);
    let wrong = p.set(drain, BuiltIn::System, Value::Element(Some(supply)));
    assert!(wrong.unwrap_err().to_string().contains("Supply Air"));
    assert!(p.doc.transact("No", |t| t.delete(supply)).is_err());
    let vent = p.doc.transact("System", |t| {
        t.create_system("Stack vent", SystemClass::Vent)
    });
    p.set(drain, BuiltIn::System, Value::Element(Some(vent.unwrap())))
        .unwrap();

    // Straight up is as good a way as any.
    let riser = duct(
        &mut p,
        [(9000.0, 0.0, 0.0), (9000.0, 0.0, 3000.0)],
        [300.0; 2],
    );
    let shape = BuildingModel::new(&p.doc).components()[&riser].clone();
    assert_eq!(shape.extent(), (0.0, 3000.0));
    p.doc
        .transact("Level", |t| t.move_level(p.l1, 500.0))
        .unwrap();
    assert_eq!(
        BuildingModel::new(&p.doc).components()[&riser].extent(),
        (500.0, 3500.0)
    );
}

#[test]
fn equipment_joins_what_reaches_it() {
    let mut p = project();
    let unit = place(&mut p, "Air Handling Unit", 0.0, 0.0, 0.0);
    let main = duct(
        &mut p,
        [(1200.0, 0.0, 800.0), (6000.0, 0.0, 800.0)],
        [400.0; 2],
    );
    let far = duct(
        &mut p,
        [(6000.0, 0.0, 800.0), (6000.0, 0.0, 2600.0)],
        [300.0; 2],
    );
    let diffuser = place(&mut p, "Ceiling Diffuser", 6000.0, 0.0, 2500.0);
    let lonely = place(&mut p, "Ceiling Diffuser", 0.0, 9000.0, 2500.0);
    let back = run(
        &mut p,
        Category::Ducts,
        SystemClass::ReturnAir,
        [(-1200.0, 0.0, 800.0), (-5000.0, 0.0, 800.0)],
        [400.0; 2],
    );
    let model = BuildingModel::new(&p.doc);
    let all = BTreeSet::from([unit, main, far, diffuser]);
    // The unit does not turn supply air into return air.
    assert_eq!(p.doc.connected(diffuser, &model), all);
    let from_unit = p.doc.connected(unit, &model);
    assert!(from_unit.contains(&back) && from_unit.contains(&far));
    assert_eq!(p.doc.connected(lonely, &model), BTreeSet::from([lonely]));
}

#[test]
fn circuits_add_up_and_follow_their_devices() {
    let mut p = project();
    let board = place(&mut p, "Distribution Board", 0.0, 0.0, 0.0);
    let lights: Vec<_> = (1..=3)
        .map(|i| place(&mut p, "Downlight", 1000.0 * f64::from(4 - i), 0.0, 0.0))
        .collect();
    let socket = place(&mut p, "Socket Outlet", 0.0, 3000.0, 0.0);
    let lit: BTreeSet<_> = lights.iter().copied().collect();
    let circuit = p
        .doc
        .transact("Circuit", |t| t.create_circuit(board, &lit, 6.0))
        .unwrap();
    let other = p.doc.transact("Circuit", |t| {
        t.create_circuit(board, &[socket].into(), 32.0)
    });
    let other = other.unwrap();
    let numbers: Vec<_> = p.doc.circuits().iter().map(|(_, c)| c.number).collect();
    assert_eq!(numbers, [1, 2]);
    assert_eq!(p.doc.circuit_load(p.doc.circuit(circuit).unwrap()), 36.0);
    assert_eq!(p.doc.circuit_load(p.doc.circuit(other).unwrap()), 200.0);

    // A panel schedule lists them, to go on a sheet, with the load added up.
    let schedule = p
        .doc
        .transact("Schedule", |t| t.create_panel_schedule(board))
        .unwrap();
    let name = p.doc.name(schedule).unwrap().to_string();
    assert!(name.starts_with("Panel Schedule - "), "{name}");
    let model = BuildingModel::new(&p.doc);
    let rows = p.doc.schedule_rows(schedule, &model).unwrap();
    let fields = p.doc.schedule(schedule).unwrap().fields.clone();
    let cell = |ids: &[ElementId], i: usize| {
        let field = &fields[i];
        let v = p.doc.schedule_value(ids, field.column, field.total, &model);
        v.map(|v| p.doc.in_words(&v)).unwrap_or_default()
    };
    match &rows[..] {
        [
            ScheduleRow::Elements(a),
            ScheduleRow::Elements(b),
            ScheduleRow::Footer { count, .. },
        ] => {
            assert_eq!(a, &vec![circuit]);
            assert_eq!(cell(a, 0), "1");
            assert_eq!(cell(a, 1), "3 × Downlight");
            assert_eq!(cell(b, 2), "200");
            assert_eq!(*count, 2);
        }
        other => panic!("{other:?}"),
    }
    assert!(
        p.doc
            .parameter(circuit, BuiltIn::ApparentLoad)
            .unwrap()
            .read_only
    );
    // A panel that feeds nothing has none.
    assert!(
        p.doc
            .transact("No", |t| t.create_panel_schedule(socket))
            .is_err()
    );

    // Wires go to the nearest first.
    let model = BuildingModel::new(&p.doc);
    let wires = p.doc.wires(p.l1, &model);
    let xs: Vec<_> = wires[0].1.iter().map(|q| q.x).collect();
    assert_eq!(xs, [0.0, 1000.0, 2000.0, 3000.0]);
    assert!(p.doc.wires(p.l2, &model).is_empty());

    let bad = |p: &mut Project, panel, devices: &[ElementId]| {
        let devices = devices.iter().copied().collect();
        p.doc
            .transact("No", |t| t.create_circuit(panel, &devices, 6.0))
            .is_err()
    };
    assert!(bad(&mut p, board, &[socket]), "it is on a circuit already");
    assert!(bad(&mut p, socket, &[board]), "a socket is not a panel");
    assert!(bad(&mut p, board, &[]));
    p.doc.transact("Delete", |t| t.delete(lights[0])).unwrap();
    assert_eq!(p.doc.circuit(circuit).unwrap().members().len(), 2);
    p.doc.transact("Delete", |t| t.delete(socket)).unwrap();
    assert!(p.doc.circuit(other).is_err(), "nothing is left on it");
    p.doc.transact("Delete", |t| t.delete(board)).unwrap();
    assert!(p.doc.circuits().is_empty());
    assert_eq!(p.doc.undo(3), 3);
    let text = p.doc.to_file();
    assert_eq!(Document::from_file(&text).unwrap().to_file(), text);
}

/// A unit feeding a main with a diffuser on a branch and another at its end.
fn ventilation(p: &mut Project) -> [ElementId; 6] {
    let unit = place(p, "Air Handling Unit", 0.0, 0.0, 0.0);
    let size = [400.0, 200.0];
    let main = duct(p, [(1200.0, 0.0, 800.0), (9200.0, 0.0, 800.0)], size);
    let branch = duct(p, [(5200.0, 0.0, 800.0), (5200.0, 3000.0, 800.0)], size);
    let end = duct(p, [(9200.0, 0.0, 800.0), (9200.0, 4000.0, 800.0)], size);
    let near = place(p, "Ceiling Diffuser", 5200.0, 3000.0, 700.0);
    let far = place(p, "Ceiling Diffuser", 9200.0, 4000.0, 700.0);
    [unit, main, branch, end, near, far]
}

fn set_flow(p: &mut Project, id: ElementId, flow: f64) {
    let parameters = p.doc.parameters(id).unwrap();
    let parameter = parameters.into_iter().find(|q| q.name == "Flow").unwrap();
    p.set(id, parameter.id, Value::Number(flow)).unwrap();
}

#[test]
fn flow_adds_up_towards_the_plant() {
    let mut p = project();
    let [unit, main, branch, end, near, far] = ventilation(&mut p);
    set_flow(&mut p, near, 200.0);
    set_flow(&mut p, far, 300.0);
    let model = BuildingModel::new(&p.doc);
    let flows = p.doc.flows(&model);
    let [found] = &flows[..] else {
        panic!("{flows:?}");
    };
    assert_eq!((found.problem, found.source), (None, Some(unit)));
    assert_eq!(found.flow(), 500.0);
    let of = |run| -> Vec<f64> {
        let sections = found.sections.iter().filter(|s| s.run == run);
        sections.map(|s| s.flow).collect()
    };
    assert_eq!(of(main), [500.0, 300.0]);
    assert_eq!((of(branch), of(end)), (vec![200.0], vec![300.0]));
    // Half a cubic metre a second through 0.08 m², as by hand: 6.25 m/s, with a
    // dynamic pressure of 23.4 Pa, over 4 m of 267 mm hydraulic diameter at a
    // friction factor of 0.0185.
    let first = &found.sections[0];
    assert!((first.velocity - 6.25).abs() < 1e-9);
    assert!((first.friction - 6.5).abs() < 0.3, "{}", first.friction);
    assert_eq!((first.fitting, first.length), (0.0, 4000.0));
    // The worst is the furthest, and what is lost on the way adds up to it.
    let worst = &found.terminals[0];
    assert_eq!(worst.element, far);
    let way = found.way_to(worst);
    assert_eq!(way.len(), 3);
    let sum: f64 = way
        .iter()
        .map(|s| found.sections[*s].friction + found.sections[*s].fitting)
        .sum();
    assert!((sum - worst.loss).abs() < 1e-9 && worst.loss == found.loss());

    let changed = p.doc.transact("Flows", |t| t.set_flows(&flows)).unwrap();
    assert_eq!(changed, 3);
    assert_eq!(number(&p, main, BuiltIn::Flow), 500.0);
    assert_eq!(number(&p, main, BuiltIn::Velocity), 6.25);
    let again = p.doc.transact("Flows", |t| t.set_flows(&flows)).unwrap();
    assert_eq!(again, 0);
}

#[test]
fn systems_that_make_no_sense_say_why() {
    let mut p = project();
    let problem = |p: &Project| {
        let flows = p.doc.flows(&BuildingModel::new(&p.doc));
        assert!(
            flows
                .iter()
                .all(|f| f.problem.is_none() || f.sections.is_empty())
        );
        flows.into_iter().next().unwrap().problem
    };
    let [unit, .., near, far] = ventilation(&mut p);
    assert_eq!(problem(&p), None);
    // Joining the far ends makes a ring.
    let link = duct(
        &mut p,
        [(9200.0, 2000.0, 800.0), (5200.0, 2000.0, 800.0)],
        [400.0, 200.0],
    );
    assert_eq!(problem(&p), Some("it goes round in a loop"));
    p.doc.transact("Delete", |t| t.delete(link)).unwrap();
    // An open end will do for plant that is not drawn yet.
    p.doc.transact("Delete", |t| t.delete(unit)).unwrap();
    assert_eq!(problem(&p), None);
    let other = place(&mut p, "Air Handling Unit", 0.0, 0.0, 0.0);
    place(&mut p, "Air Handling Unit", 9200.0, 4600.0, 0.0);
    assert_eq!(problem(&p), Some("more than one thing drives it"));
    for id in [near, far, other] {
        p.doc.transact("Delete", |t| t.delete(id)).unwrap();
    }
    assert_eq!(problem(&p), Some("nothing on it takes any flow"));
    // Drains run by themselves.
    let mut p = project();
    let ends = [(0.0, 0.0, 100.0), (4000.0, 0.0, 0.0)];
    run(
        &mut p,
        Category::Pipes,
        SystemClass::Drainage,
        ends,
        [110.0; 2],
    );
    assert!(p.doc.flows(&BuildingModel::new(&p.doc)).is_empty());
}

#[test]
fn panels_list_what_they_feed() {
    let mut p = project();
    let board = place(&mut p, "Distribution Board", 0.0, 0.0, 0.0);
    let devices: BTreeSet<_> = ["Downlight", "Downlight", "Socket Outlet"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| place(&mut p, name, 1000.0 * (i as f64 + 1.0), 0.0, 0.0))
        .collect();
    p.doc
        .transact("Circuit", |t| t.create_circuit(board, &devices, 6.0))
        .unwrap();
    let panels = p.doc.panels();
    assert_eq!(panels.len(), 1);
    let row = &panels[0].1[0];
    assert_eq!((panels[0].0, row.number, row.load), (board, 1, 224.0));
    assert_eq!(row.feeds, "2 × Downlight, Socket Outlet");
    assert!((row.amps - 224.0 / 230.0).abs() < 1e-9);
}
