//! Whether the plates and bolts between steel members are strong enough, by
//! EN 1993-1-8 with the factors of the UK National Annex. For simple
//! connections, which hold beams up without stopping them turning, and the
//! plates under columns that are only pushed.

use std::f64::consts::PI;

use crate::analysis::{Joints, MemberResult};
use crate::concrete::ConcreteGrade;
use crate::structure::{BOLT_PITCH, Connection, ConnectionKind, StructuralType, Stuff, bolt_rows};
use crate::{CombinationResult, Document, ElementId, Grade, MemberCheck, MemberRules, Profile};

/// What bolts, plates with holes and welds are divided by.
const SAFETY: f64 = 1.25;
/// Plates are taken as S275 whatever the members are, as is usual.
const PLATE: Grade = Grade::S275;
/// From the end of a beam to the bolts through its fin plate, and from those
/// to the far edge.
const REACH: f64 = 55.0;
const FAR_EDGE: f64 = 45.0;
/// From the end bolts to the end of a fin plate.
const END: f64 = 40.0;
/// How far plates under columns, and bolts through them, are past the column.
const MARGIN: f64 = 75.0;

/// Of steel when it breaks, by EN 10025-2, in N/mm².
fn breaking(grade: Grade) -> f64 {
    match grade {
        Grade::S275 => 410.0,
        Grade::S355 => 470.0,
    }
}

/// A grade 8.8 bolt.
#[derive(Clone, Copy)]
struct Bolt {
    size: f64,
    hole: f64,
}

impl Bolt {
    const BREAKING: f64 = 800.0;

    fn new(size: f64) -> Self {
        let room = match size {
            s if s <= 14.0 => 1.0,
            s if s <= 24.0 => 2.0,
            _ => 3.0,
        };
        Self {
            size,
            hole: size + room,
        }
    }

    /// Of the threads, by ISO 898-1 with the pitch of coarse threads.
    fn area(self) -> f64 {
        let pitch = match self.size {
            s if s <= 10.0 => 1.5,
            s if s <= 12.0 => 1.75,
            s if s <= 16.0 => 2.0,
            s if s <= 22.0 => 2.5,
            s if s <= 27.0 => 3.0,
            s if s <= 33.0 => 3.5,
            _ => 4.0,
        };
        PI / 4.0 * (self.size - 0.9382 * pitch).powi(2)
    }

    /// Of one bolt cut through once, in N.
    fn shear(self) -> f64 {
        0.6 * Self::BREAKING * self.area() / SAFETY
    }

    /// Of one bolt pressing on the side of its hole, in N. `along` is the
    /// distance to the edge that it pushes towards, and to the next bolt that
    /// way if there is one; `beside` is to the edge at its side, and the next.
    fn bearing(
        self,
        (grade, thickness): (Grade, f64),
        along: (f64, Option<f64>),
        beside: (f64, Option<f64>),
    ) -> f64 {
        let end = along.0 / (3.0 * self.hole);
        let next = along.1.map_or(1.0, |p| p / (3.0 * self.hole) - 0.25);
        let strength = breaking(grade);
        let alpha = end.min(next).min(Self::BREAKING / strength).min(1.0);
        let edge = 2.8 * beside.0 / self.hole - 1.7;
        let next = beside.1.map_or(2.5, |p| 1.4 * p / self.hole - 1.7);
        let k = edge.min(next).clamp(0.0, 2.5);
        k * alpha * strength * self.size * thickness / SAFETY
    }
}

/// Shear through a plate, whole and then across its holes.
fn cut(grade: Grade, thickness: f64, tall: f64, holes: f64) -> f64 {
    let whole = tall * thickness * grade.strength(thickness) / (1.27 * 3.0_f64.sqrt());
    let net = (tall - holes) * thickness * breaking(grade) / (3.0_f64.sqrt() * SAFETY);
    whole.min(net)
}

/// What a fin plate and its one line of bolts can hold, in N, and what gives
/// out first.
fn fin_plate(
    (web, height): (f64, f64),
    grade: Grade,
    thickness: f64,
    bolt: Bolt,
) -> (f64, &'static str) {
    let rows = f64::from(bolt_rows(height));
    let tall = (rows - 1.0) * BOLT_PITCH + END * 2.0;
    let next = (rows > 1.0).then_some(BOLT_PITCH);
    // The bolts are off to one side of what holds the plate, so they also
    // push and pull it level, the most at the top and the bottom.
    let turn = match rows > 1.0 {
        true => 6.0 * REACH / ((rows + 1.0) * BOLT_PITCH),
        // One bolt alone is a hinge, and cannot hold anything off to a side.
        false => return (0.0, "number of bolts"),
    };
    let bolts = rows * bolt.shear() / 1.0_f64.hypot(turn);
    let pressed = |down: f64, level: f64| rows / (1.0 / down).hypot(turn / level);
    let plate = (PLATE, thickness);
    let on_plate = pressed(
        bolt.bearing(plate, (END, next), (FAR_EDGE, None)),
        bolt.bearing(plate, (FAR_EDGE, None), (END, next)),
    );
    let edge = (height - (rows - 1.0) * BOLT_PITCH) / 2.0;
    let on_web = pressed(
        bolt.bearing((grade, web), (edge, next), (REACH, None)),
        bolt.bearing((grade, web), (REACH, None), (edge, next)),
    );
    let bent = thickness * tall * tall / 6.0 * PLATE.strength(thickness) / REACH;
    weakest([
        (bolts, "bolts"),
        (on_plate, "bolts on the plate"),
        (on_web, "bolts on the web"),
        (
            cut(PLATE, thickness, tall, rows * bolt.hole),
            "plate in shear",
        ),
        (bent, "plate bending"),
    ])
}

/// The same for a plate across the end of a beam, with bolts either side.
fn end_plate((width, height): (f64, f64), thickness: f64, bolt: Bolt) -> (f64, &'static str) {
    let rows = f64::from(bolt_rows(height));
    let tall = height + 40.0;
    let next = (rows > 1.0).then_some(BOLT_PITCH);
    let end = (tall - (rows - 1.0) * BOLT_PITCH) / 2.0;
    let gauge = width.max(120.0) - 60.0;
    let each = bolt.bearing((PLATE, thickness), (end, next), (30.0, Some(gauge)));
    weakest([
        // A fifth is left for the pull that comes from the beam turning.
        (2.0 * rows * bolt.shear() * 0.8, "bolts"),
        (2.0 * rows * each, "bolts on the plate"),
        (
            2.0 * cut(PLATE, thickness, tall, rows * bolt.hole),
            "plate in shear",
        ),
    ])
}

fn weakest<const N: usize>(all: [(f64, &'static str); N]) -> (f64, &'static str) {
    let least = all.into_iter().min_by(|a, b| a.0.total_cmp(&b.0));
    least.unwrap_or((0.0, ""))
}

/// The area of concrete that a plate under a column spreads its push over, if
/// it is no wider round the column than the plate can reach without bending.
fn spread(profile: &Profile, reach: f64) -> f64 {
    let (w, h) = profile.size();
    let reach = reach.min(MARGIN);
    let strips: Vec<_> = profile
        .strips()
        .into_iter()
        .map(|[a, b, c, d]| [a - reach, b + reach, c - reach, d + reach])
        .collect();
    // Cut along every edge, so that no part is counted twice.
    let cuts = |i: usize| {
        let mut cuts: Vec<f64> = strips.iter().flat_map(|s| [s[i], s[i + 1]]).collect();
        cuts.sort_by(f64::total_cmp);
        cuts
    };
    let (xs, ys) = (cuts(0), cuts(2));
    let mut area = 0.0;
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            let at = [(x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0];
            let inside =
                |s: &&[f64; 4]| s[0] < at[0] && at[0] < s[1] && s[2] < at[1] && at[1] < s[3];
            if strips.iter().any(|s| inside(&s)) {
                area += (x[1] - x[0]) * (y[1] - y[0]);
            }
        }
    }
    area.min((w + MARGIN * 2.0) * (h + MARGIN * 2.0))
}

fn base_plate(
    result: &MemberResult,
    profile: &Profile,
    thickness: f64,
    bolt: Bolt,
    concrete: ConcreteGrade,
) -> (f64, &'static str) {
    // Concrete under a plate is held in by what is round it, which makes up
    // for the mortar between them (clause 6.2.5).
    let bearing = 0.85 * concrete.strength() / 1.5;
    let reach = thickness * (PLATE.strength(thickness) / (3.0 * bearing)).sqrt();
    let push = -result.axial[0] * 1e3 / (spread(profile, reach) * bearing);
    // Clause 6.2.2: friction, then what bolts bedded in mortar still take.
    let share = 0.44 - 0.0003 * 640.0;
    let held = 4.0 * (share * Bolt::BREAKING * bolt.area() / SAFETY).min(bolt.shear());
    let shear = result.shear * 1e3 / held;
    match push >= shear {
        true => (push, "plate on concrete"),
        false => (shear, "bolts"),
    }
}

impl Document {
    /// How hard each connection is worked, and the member that it is on.
    pub fn check_connections(
        &self,
        result: &CombinationResult,
        joints: &Joints,
        rules: &MemberRules,
    ) -> Vec<(ElementId, ElementId, MemberCheck)> {
        let found = self
            .connections()
            .into_iter()
            .filter_map(|(id, connection)| {
                let on = connection.member;
                let member = result.members.iter().find(|m| m.element == on)?;
                let check = self.check_connection(id, connection, member, joints, rules);
                Some((id, on, check.unwrap_or(MemberCheck::NotCovered)))
            });
        found.collect()
    }

    fn check_connection(
        &self,
        id: ElementId,
        connection: &Connection,
        result: &MemberResult,
        joints: &Joints,
        rules: &MemberRules,
    ) -> Option<MemberCheck> {
        let kind = self.structural_type(self.type_of(id).ok()?)?;
        let StructuralType::Connection {
            kind,
            thickness,
            bolt,
        } = kind
        else {
            return None;
        };
        let member = self.structural_type(self.type_of(connection.member).ok()?)?;
        let StructuralType::Member {
            profile,
            stuff: Stuff::Steel,
        } = member
        else {
            return None;
        };
        let bolt = Bolt::new(bolt);
        let (push, pull) = (-result.axial[0], result.axial[1]);
        let (share, by) = if kind == ConnectionKind::BasePlate {
            // Anything that tries to tip it over needs the bolts to pull.
            let (w, h) = profile.size();
            let bends = result.moment.max(result.minor_moment) * 1e3 > push * w.min(h) * 0.02 + 1.0;
            let closed = matches!(profile, Profile::I { .. } | Profile::Tube { .. });
            if pull > 0.5 || bends || !closed {
                return None;
            }
            base_plate(result, &profile, thickness, bolt, rules.concrete)
        } else {
            let along = push.max(pull);
            let crowded = bolt.hole * 2.2 > BOLT_PITCH;
            if !joints.beams_pinned || along > 1.0_f64.max(result.shear * 0.05) || crowded {
                return None;
            }
            let Profile::I {
                width, height, web, ..
            } = profile
            else {
                return None;
            };
            let (holds, by) = match kind {
                ConnectionKind::FinPlate => {
                    fin_plate((web, height), rules.steel.grade, thickness, bolt)
                }
                _ => end_plate((width, height), thickness, bolt),
            };
            (result.shear * 1e3 / holds.max(1.0), by)
        };
        Some(MemberCheck::Used { share, by })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, share: f64) {
        assert!((a / b - 1.0).abs() < share, "{a} is not {b}");
    }

    #[test]
    fn bolts_are_as_strong_as_tables_say() {
        // Stress areas of 157, 245 and 353 mm², so 60, 94 and 136 kN.
        for (size, area, shear) in [
            (16.0, 157.0, 60.3),
            (20.0, 245.0, 94.1),
            (24.0, 353.0, 135.6),
        ] {
            near(Bolt::new(size).area(), area, 0.003);
            near(Bolt::new(size).shear(), shear * 1e3, 0.003);
        }
        assert_eq!(Bolt::new(20.0).hole, 22.0);
    }

    #[test]
    fn plates_hold_what_they_do_when_worked_separately() {
        let bolt = Bolt::new(20.0);
        let fin = fin_plate((8.5, 453.4), Grade::S355, 10.0, bolt);
        near(fin.0, 369_573.0, 1e-3);
        assert_eq!(fin.1, "bolts");
        let end = end_plate((189.9, 453.4), 10.0, bolt);
        near(end.0, 752_007.0, 1e-3);
        assert_eq!(end.1, "bolts");
    }

    #[test]
    fn push_spreads_round_the_column() {
        let column = Profile::I {
            width: 200.0,
            height: 200.0,
            web: 8.0,
            flange: 12.0,
        };
        // Flanges 240 by 52, and 136 of web 48 wide between them.
        let area = 2.0 * 240.0 * 52.0 + 136.0 * 48.0;
        near(spread(&column, 20.0), area, 1e-9);
        near(spread(&column, 0.0), column.area(), 1e-9);
        // However thick the plate, no further than its edge: two flanges 350 by
        // 162, and the 26 left between them 158 wide.
        let most = 2.0 * 350.0 * 162.0 + 26.0 * 158.0;
        near(spread(&column, 900.0), most, 1e-9);
    }
}
