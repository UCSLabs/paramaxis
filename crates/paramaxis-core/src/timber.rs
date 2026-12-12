//! Whether timber members are strong enough, by EN 1995-1-1 with the factors of
//! the UK National Annex. For rectangular sections that stay dry.

use std::f64::consts::PI;

use crate::analysis::MemberResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimberGrade {
    C16,
    C24,
    GL24h,
}

/// Strengths, then the stiffness that all but 1 in 20 have, in N/mm².
struct Strengths {
    bending: f64,
    pull: f64,
    push: f64,
    shear: f64,
    stiffness: f64,
    /// What strengths are divided by.
    safety: f64,
    /// How crooked members are, for buckling.
    crooked: f64,
}

impl TimberGrade {
    pub const ALL: [Self; 3] = [Self::C16, Self::C24, Self::GL24h];

    pub fn name(self) -> &'static str {
        match self {
            Self::C16 => "C16",
            Self::C24 => "C24",
            Self::GL24h => "GL24h",
        }
    }

    /// By EN 338 for sawn timber and EN 14080 for glued.
    fn strengths(self) -> Strengths {
        let [bending, pull, push, shear, stiffness] = match self {
            Self::C16 => [16.0, 8.5, 17.0, 3.2, 5400.0],
            Self::C24 => [24.0, 14.5, 21.0, 4.0, 7400.0],
            Self::GL24h => [24.0, 19.2, 24.0, 3.5, 9600.0],
        };
        let (safety, crooked) = match self {
            Self::GL24h => (1.25, 0.1),
            _ => (1.3, 0.2),
        };
        Strengths {
            bending,
            pull,
            push,
            shear,
            stiffness,
            safety,
            crooked,
        }
    }
}

/// How much of what a member can take is used: 1 is all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimberUse {
    pub shear: f64,
    /// Push or pull and bending together, at the worst place.
    pub section: f64,
    /// The same allowing for buckling and twisting over its whole length.
    pub buckling: f64,
}

impl TimberUse {
    /// The worst of them, and what it is.
    pub fn worst(&self) -> (f64, &'static str) {
        let all = [
            (self.buckling, "buckling"),
            (self.section, "bending"),
            (self.shear, "shear"),
        ];
        all.into_iter()
            .fold((0.0, ""), |a, b| if b.0 >= a.0 { b } else { a })
    }
}

/// The share of its bending strength that a beam keeps, as it may twist.
fn twisting(b: f64, h: f64, length: f64, s: &Strengths) -> f64 {
    if h <= b {
        return 1.0;
    }
    // Table 6.1 for an even load, on its top edge.
    let length = 0.9 * length + 2.0 * h;
    let critical = 0.78 * b * b * s.stiffness / (h * length);
    match (s.bending / critical).sqrt() {
        r if r <= 0.75 => 1.0,
        r if r <= 1.4 => 1.56 - 0.75 * r,
        r => 1.0 / (r * r),
    }
}

/// The share of its strength that something pushed keeps, as it may buckle.
fn buckling(depth: f64, length: f64, s: &Strengths) -> f64 {
    let slenderness = length * 12.0_f64.sqrt() / depth;
    let r = slenderness / PI * (s.push / s.stiffness).sqrt();
    let k = 0.5 * (1.0 + s.crooked * (r - 0.3) + r * r);
    (1.0 / (k + (k * k - r * r).max(0.0).sqrt())).min(1.0)
}

/// What every load would have to be divided by for `bent² + pushed` to be just 1,
/// so that twice the load is twice the share.
fn squared(bent: f64, pushed: f64) -> f64 {
    (pushed + (pushed * pushed + 4.0 * bent * bent).sqrt()) / 2.0
}

/// `lasting` is for loads that are always there, which timber takes less of.
pub(crate) fn check(
    result: &MemberResult,
    (b, h): (f64, f64),
    grade: TimberGrade,
    restrained: bool,
    lasting: bool,
) -> TimberUse {
    let s = grade.strengths();
    // Table 3.1, with other loads taken to last from a week to six months.
    let design = if lasting { 0.6 } else { 0.8 } / s.safety;
    let area = b * h;
    let major = result.moment * 1e6 / (area * h / 6.0) / (s.bending * design);
    let minor = result.minor_moment * 1e6 / (area * b / 6.0) / (s.bending * design);
    let push = -result.axial[0] * 1e3 / area / (s.push * design);
    let pull = result.axial[1] * 1e3 / area / (s.pull * design);
    // Clauses 6.1.6 and 6.2.3, the worse way round.
    let bent = (major + 0.7 * minor).max(0.7 * major + minor);
    let [tall, flat] = [h, b].map(|d| buckling(d, result.length, &s));
    let kept = match restrained {
        true => 1.0,
        false => twisting(b, h, result.length, &s),
    };
    // Clauses 6.3.2 and 6.3.3.
    let bowed = [
        push / tall + major + 0.7 * minor,
        push / flat + 0.7 * major + minor,
        squared(major / kept, push / flat),
        major / kept + 0.7 * minor,
    ];
    TimberUse {
        // Timber splits as it dries, so only so much of the width counts.
        shear: 1.5 * result.shear * 1e3 / (0.67 * area) / (s.shear * design),
        section: push.max(pull) + bent,
        buckling: bowed.into_iter().fold(0.0, f64::max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, share: f64) {
        assert!((a / b - 1.0).abs() < share, "{a} is not {b}");
    }

    fn result() -> MemberResult {
        MemberResult {
            element: crate::ElementId(1),
            length: 4000.0,
            moment: 0.0,
            minor_moment: 0.0,
            shear: 0.0,
            axial: [0.0; 2],
            stress: 0.0,
            sag: 0.0,
            moved: 0.0,
        }
    }

    #[test]
    fn joists_are_as_strong_as_worked_separately() {
        let joist = |r: &MemberResult, restrained, lasting| {
            check(r, (47.0, 220.0), TimberGrade::C24, restrained, lasting)
        };
        let bent = MemberResult {
            moment: 1.0,
            shear: 1.0,
            ..result()
        };
        let held = joist(&bent, true, false);
        near(held.section, 1.0 / 5.5995, 1e-3);
        near(held.shear, 1.0 / 11.368, 1e-3);
        near(joist(&bent, true, true).section, held.section / 0.75, 1e-9);
        near(
            joist(&bent, false, false).buckling,
            held.section / 0.5899,
            1e-3,
        );
    }

    #[test]
    fn posts_buckle_and_ties_do_not() {
        let s = TimberGrade::C24.strengths();
        near(buckling(100.0, 3000.0, &s), 0.2846, 1e-3);
        let tie = MemberResult {
            axial: [0.0, 10.0],
            ..result()
        };
        let used = check(&tie, (100.0, 100.0), TimberGrade::C24, false, false);
        assert_eq!(used.buckling, 0.0);
        near(used.section, 1.0 / (14.5 * 0.8 / 1.3), 1e-9);
    }
}
