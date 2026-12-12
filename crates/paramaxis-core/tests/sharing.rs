mod common;

use std::collections::BTreeSet;

use common::{Project, line, project};
use paramaxis_core::*;

/// A central file with a wall in it, and copies for two people.
struct Team {
    central: Document,
    ann: Document,
    bob: Document,
    wall: ElementId,
}

fn wall_on(doc: &mut Document, level: ElementId, y: f64, length: f64) -> ElementId {
    let (kind, line) = (doc.default_wall_type(), line(0.0, y, length, y));
    let placement = WallPlacement::new(kind, level, line, WallExtent::Up(2500.0));
    doc.transact("Wall", |t| t.create_wall(&placement)).unwrap()
}

fn wall(doc: &mut Document, y: f64, length: f64) -> ElementId {
    wall_on(doc, doc.levels()[0], y, length)
}

fn walls(doc: &Document) -> Vec<ElementId> {
    BuildingModel::new(doc).walls().keys().copied().collect()
}

fn team() -> Team {
    let Project { mut doc, .. } = project();
    let wall = wall(&mut doc, 0.0, 6000.0);
    doc.share().unwrap();
    let ann = doc.make_local("Ann", "central.paramaxis").unwrap();
    let bob = doc.make_local("Bob", "central.paramaxis").unwrap();
    Team {
        central: doc,
        ann,
        bob,
        wall,
    }
}

impl Team {
    fn sync(&mut self, who: &str) -> Merge {
        let copy = match who {
            "Ann" => &mut self.ann,
            _ => &mut self.bob,
        };
        let (central, next, merge) = copy
            .synchronise(&self.central, "2026-01-02 10:00", "Work")
            .unwrap();
        // Both have to survive being saved.
        for doc in [&central, &next] {
            let again = Document::from_file(&doc.to_file()).unwrap();
            assert!(again.same_contents(doc));
            assert_eq!(again.sharing(), doc.sharing());
        }
        assert!(central.same_contents(&next));
        (self.central, *copy) = (central, next);
        merge
    }
}

fn comment(doc: &mut Document, id: ElementId, text: &str) -> Result<()> {
    doc.transact("Comment", |t| {
        t.set_parameter(id, BuiltIn::Comments, Value::Text(text.into()))
    })
}

fn comment_of(doc: &Document, id: ElementId) -> Option<Value> {
    let parameters = doc.parameters(id).unwrap();
    let mut found = parameters.into_iter();
    found.find(|p| p.name == "Comments").unwrap().value
}

#[test]
fn separate_work_comes_together() {
    let mut team = team();
    let a = wall(&mut team.ann, 5000.0, 4000.0);
    let b = wall(&mut team.bob, 9000.0, 4000.0);
    assert_ne!(a, b);
    assert_eq!(team.sync("Ann").sent, 1);
    let merge = team.sync("Bob");
    assert_eq!((merge.sent, merge.received), (1, 1));
    assert_eq!(team.sync("Ann").received, 1);
    assert!(team.ann.same_contents(&team.bob));
    assert_eq!(walls(&team.ann).len(), 3);
    // Nothing more to say.
    let merge = team.sync("Bob");
    assert_eq!(merge, Merge::default());
    let log = &team.central.sharing().unwrap().log;
    assert_eq!(log.len(), 4);
    assert_eq!((log[0].user.as_str(), log[0].changes), ("Ann", 1));
}

#[test]
fn the_central_version_stays_where_both_changed_something() {
    let mut team = team();
    comment(&mut team.ann, team.wall, "Ann's").unwrap();
    comment(&mut team.bob, team.wall, "Bob's").unwrap();
    team.sync("Ann");
    let merge = team.sync("Bob");
    assert_eq!((merge.sent, merge.conflicts), (0, vec![team.wall]));
    let kept = Some(Value::Text("Ann's".into()));
    assert_eq!(comment_of(&team.bob, team.wall), kept);
    // The same change made twice is no conflict.
    comment(&mut team.ann, team.wall, "Both").unwrap();
    comment(&mut team.bob, team.wall, "Both").unwrap();
    team.sync("Ann");
    assert_eq!(team.sync("Bob").conflicts, vec![]);
}

#[test]
fn nothing_goes_if_someone_else_built_on_it() {
    let mut team = team();
    let level = team.ann.levels()[1];
    team.ann
        .transact("Delete", |t| t.delete(level).map(|_| ()))
        .unwrap();
    let up = wall_on(&mut team.bob, level, 3000.0, 4000.0);
    team.sync("Bob");
    let merge = team.sync("Ann");
    assert!(merge.conflicts.contains(&level), "{merge:?}");
    assert!(team.ann.levels().contains(&level));
    assert!(walls(&team.ann).contains(&up));

    // The other way round, the late comer's work has nothing to stand on.
    team.sync("Bob");
    team.ann
        .transact("Delete", |t| t.delete(level).map(|_| ()))
        .unwrap();
    let late = wall_on(&mut team.bob, level, 7000.0, 4000.0);
    team.sync("Ann");
    let merge = team.sync("Bob");
    assert_eq!(merge.lost, vec![late]);
}

#[test]
fn a_door_that_no_longer_fits_is_left_out() {
    let mut team = team();
    team.ann
        .transact("Shorten", |t| {
            t.set_wall_line(team.wall, line(0.0, 0.0, 2000.0, 0.0))
        })
        .unwrap();
    let (host, level) = (team.wall, team.bob.levels()[0]);
    let door = team
        .bob
        .transact("Door", |t| {
            starter::load_families(t, Category::Doors)?;
            t.place_opening(&OpeningPlacement {
                type_id: t.types_in(Category::Doors)[0],
                host,
                level,
                along: 5000.0,
                sill: 0.0,
                opens_out: true,
                hinge_far: false,
            })
        })
        .unwrap();
    team.sync("Ann");
    let merge = team.sync("Bob");
    assert!(merge.lost.contains(&door), "{merge:?}");
    // The families it brought still arrive.
    assert!(!team.central.types_in(Category::Doors).is_empty());
}

#[test]
fn the_same_name_chosen_twice_is_settled() {
    let mut team = team();
    for doc in [&mut team.ann, &mut team.bob] {
        doc.transact("Add", |t| {
            t.add_material("Oak")?;
            let kind = t.default_wall_type();
            t.duplicate_type(kind, "Thick")?;
            t.create_grid(Some("A"), line(0.0, 0.0, 0.0, 9000.0))
        })
        .unwrap();
    }
    team.sync("Ann");
    let merge = team.sync("Bob");
    assert_eq!(merge.renamed.len(), 3, "{merge:?}");
    let names: Vec<_> = merge
        .renamed
        .iter()
        .map(|id| team.bob.name(*id).unwrap())
        .collect();
    assert!(names.iter().all(|n| n.ends_with(" (2)")), "{names:?}");
}

#[test]
fn a_workset_can_be_kept_to_oneself() {
    let mut team = team();
    let workset = team.ann.workset_of(team.wall).unwrap();
    team.ann.claim(&mut team.central, workset, true).unwrap();
    // Bob has not heard yet, but the central file has.
    let refused = team.bob.claim(&mut team.central, workset, true);
    assert!(matches!(refused, Err(Error::Locked(_))), "{refused:?}");
    comment(&mut team.bob, team.wall, "Bob's").unwrap();
    let merge = team.sync("Bob");
    assert_eq!(merge.refused, vec![team.wall]);
    // Now Bob is told at once.
    let refused = comment(&mut team.bob, team.wall, "Bob's");
    assert!(matches!(refused, Err(Error::Locked(_))), "{refused:?}");
    comment(&mut team.ann, team.wall, "Ann's").unwrap();
    team.ann.claim(&mut team.central, workset, false).unwrap();
    assert_eq!(team.sync("Ann").sent, 1);
    team.sync("Bob");
    comment(&mut team.bob, team.wall, "Bob's").unwrap();
    assert_eq!(team.sync("Bob").sent, 1);
}

#[test]
fn reloading_sends_nothing_and_loses_nothing() {
    let mut team = team();
    let mine = wall(&mut team.bob, 4000.0, 3000.0);
    comment(&mut team.ann, team.wall, "Ann's").unwrap();
    team.sync("Ann");
    let (bob, merge) = team.bob.reload(&team.central).unwrap();
    assert_eq!((merge.sent, merge.received), (0, 1));
    assert!(walls(&bob).contains(&mine));
    assert!(!walls(&team.central).contains(&mine));
    team.bob = bob;
    let merge = team.sync("Bob");
    assert_eq!((merge.sent, merge.conflicts), (1, vec![]));
}

#[test]
fn only_copies_of_the_same_project_can_be_synchronised() {
    let Project { mut doc, .. } = project();
    assert!(doc.synchronise(&doc.clone(), "", "").is_err());
    assert!(doc.make_local("Ann", "x").is_err());
    doc.share().unwrap();
    assert!(doc.share().is_err());
    let mut ann = doc.make_local("Ann", "x").unwrap();
    assert!(ann.make_local("Bob", "x").is_err());
    assert!(ann.synchronise(&ann, "", "").is_err());
    assert!(
        ann.claim(&mut project().doc, ann.worksets()[0], true)
            .is_err()
    );
}

#[test]
fn worksets_are_tidy() {
    let mut team = team();
    let doc = &mut team.ann;
    let [datums, rest] = doc.worksets()[..] else {
        panic!("{:?}", doc.worksets());
    };
    assert_eq!(doc.workset_of(doc.levels()[0]), Some(datums));
    assert_eq!(doc.workset_of(team.wall), Some(rest));
    let more = doc
        .transact("Workset", |t| t.create_workset("Frame"))
        .unwrap();
    assert!(
        doc.transact("Again", |t| t.create_workset("Frame"))
            .is_err()
    );
    doc.set_working_workset(Some(more));
    let new = wall(doc, 2000.0, 1000.0);
    assert_eq!(doc.workset_of(new), Some(more));
    assert!(
        doc.transact("Delete", |t| t.delete(more).map(|_| ()))
            .is_err()
    );
    doc.transact("Move", |t| t.assign_workset(&BTreeSet::from([new]), rest))
        .unwrap();
    doc.transact("Delete", |t| t.delete(more).map(|_| ()))
        .unwrap();
}

/// Two people doing things at random never break the project, and always end
/// up with the same one.
#[test]
fn everyone_ends_up_with_the_same_project() {
    for seed in 1..=12_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut random = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut team = team();
        for step in 0..40 {
            let who = if random(2) == 0 { "Ann" } else { "Bob" };
            let doc = if who == "Ann" {
                &mut team.ann
            } else {
                &mut team.bob
            };
            let walls = walls(doc);
            let pick = |n: u64| walls.get(n as usize % walls.len().max(1)).copied();
            let target = pick(random(50));
            match (random(8), target) {
                (0..=2, _) if !doc.levels().is_empty() => {
                    wall(doc, random(20) as f64 * 1000.0, 2000.0);
                }
                (3, Some(id)) => {
                    let _ = doc.transact("Delete", |t| t.delete(id).map(|_| ()));
                }
                (4, Some(id)) => comment(doc, id, &format!("{who} {step}")).unwrap(),
                (5, _) => {
                    let height = 3000.0 + step as f64 * 3000.0;
                    doc.transact("Level", |t| t.create_level(None, height))
                        .unwrap();
                }
                (6, _) if doc.levels().len() > 1 => {
                    let levels = doc.levels();
                    let level = levels[random(levels.len() as u64) as usize];
                    let _ = doc.transact("Delete", |t| t.delete(level).map(|_| ()));
                }
                _ => {
                    team.sync(who);
                }
            }
        }
        team.sync("Ann");
        team.sync("Bob");
        team.sync("Ann");
        assert!(team.ann.same_contents(&team.bob), "seed {seed}");
        assert!(team.ann.same_contents(&team.central), "seed {seed}");
    }
}

#[test]
fn borrowed_elements_are_refused_to_others_until_returned() {
    let mut team = team();
    let only = BTreeSet::from([team.wall]);
    team.ann.borrow_elements(&mut team.central, &only).unwrap();
    assert_eq!(team.central.borrower(team.wall), Some("Ann"));
    // Bob has not heard, so his change is refused when it gets there.
    comment(&mut team.bob, team.wall, "Bob's").unwrap();
    assert_eq!(team.sync("Bob").refused, vec![team.wall]);
    assert!(comment(&mut team.bob, team.wall, "Bob's").is_err());
    comment(&mut team.ann, team.wall, "Ann's").unwrap();
    assert_eq!(team.sync("Ann").sent, 1);
    assert_eq!(team.central.borrower(team.wall), None);
    // What has changed since cannot be borrowed until it is reloaded.
    let stale = team.bob.borrow_elements(&mut team.central, &only);
    assert!(stale.unwrap_err().to_string().contains("reload"), "stale");
    team.sync("Bob");
    team.bob.borrow_elements(&mut team.central, &only).unwrap();
}

#[test]
fn closed_worksets_are_left_out() {
    let mut team = team();
    let workset = team.ann.workset_of(team.wall).unwrap();
    team.ann.close_workset(workset, true);
    assert!(walls(&team.ann).is_empty());
    assert!(Document::from_file(&team.ann.to_file()).is_ok_and(|d| !d.is_closed(workset)));
    assert_eq!(team.sync("Ann").sent, 0, "nothing is lost by closing one");
    assert_eq!(walls(&team.bob).len(), 1);
    assert!(team.ann.is_closed(workset));
}
