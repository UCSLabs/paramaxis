//! Whether steel members are strong enough, by EN 1993-1-1 with the factors of
//! the UK National Annex. For I-sections and hollow sections only.

use std::f64::consts::PI;

use crate::analysis::{MemberResult, section_of};
use crate::structure::{Profile, StructuralType, Stuff};
use crate::{Document, ElementId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    S275,
    S355,
}

impl Grade {
    pub const ALL: [Self; 2] = [Self::S275, Self::S355];

    pub fn name(self) -> &'static str {
        match self {
            Self::S275 => "S275",
            Self::S355 => "S355",
        }
    }

    /// Yield strength of steel so thick, by EN 10025-2, in N/mm².
    pub(crate) fn strength(self, thickness: f64) -> f64 {
        let full = match self {
            Self::S275 => 275.0,
            Self::S355 => 355.0,
        };
        match thickness {
            t if t <= 16.0 => full,
            t if t <= 40.0 => full - 10.0,
            _ => full - 20.0,
        }
    }
}

/// How members are checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteelRules {
    pub grade: Grade,
    /// Beams cannot twist, as a floor holds their top flanges all along.
    pub restrained: bool,
}

impl Default for SteelRules {
    fn default() -> Self {
        Self {
            grade: Grade::S355,
            restrained: false,
        }
    }
}

/// How much of what a member can take is used: 1 is all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SteelUse {
    pub shear: f64,
    /// Push or pull and bending together, at the worst place.
    pub section: f64,
    /// The same allowing for buckling and twisting over its whole length.
    pub buckling: f64,
}

impl SteelUse {
    /// The worst of them, and what it is.
    pub fn worst(&self) -> (f64, &'static str) {
        let all = [
            (self.shear, "shear"),
            (self.section, "bending"),
            (self.buckling, "buckling"),
        ];
        all.into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((0.0, ""))
    }
}

/// What a section of a certain length can take, in N and mm.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Resistance {
    axial: f64,
    shear: f64,
    /// About the strong axis, then the weak one.
    moment: [f64; 2],
    /// Pushed until it buckles, the weaker way.
    buckling: f64,
    /// Bent until it twists.
    twisting: f64,
}

/// The share of its strength that something slender keeps.
fn reduction(slenderness: f64, imperfection: f64, plateau: f64, beta: f64) -> f64 {
    let square = beta * slenderness * slenderness;
    let phi = 0.5 * (1.0 + imperfection * (slenderness - plateau) + square);
    let chi = 1.0 / (phi + (phi * phi - square).max(0.0).sqrt());
    chi.min(1.0)
}

/// `None` for sections that the rules here do not cover, or whose parts are so
/// thin that they would buckle by themselves (class 4).
fn resistance(profile: &Profile, length: f64, rules: &SteelRules) -> Option<Resistance> {
    let (b, h) = profile.size();
    let (web, flange) = match *profile {
        Profile::I { web, flange, .. } => (web, flange),
        Profile::Tube { web, .. } => (web, web),
        _ => return None,
    };
    let is_tube = matches!(profile, Profile::Tube { .. });
    let strength = rules.grade.strength(web.max(flange));
    let epsilon = (235.0 / strength).sqrt();
    let depth = h - 2.0 * flange;
    let outstand = match is_tube {
        true => b - 2.0 * web,
        false => (b - web) / 2.0,
    };
    // Classes by table 5.2. Webs are taken as pushed all over, the harder case.
    let thin = match is_tube {
        true => (outstand / flange).max(depth / web) / (42.0 * epsilon),
        false => (outstand / flange / (14.0 * epsilon)).max(depth / web / (124.0 * epsilon)),
    };
    if thin > 1.0 {
        return None;
    }
    let compact = match is_tube {
        true => (outstand / flange).max(depth / web) <= 38.0 * epsilon,
        false => outstand / flange <= 10.0 * epsilon && depth / web <= 83.0 * epsilon,
    };
    let (s, _) = section_of(profile, Stuff::Steel);
    let strips = profile.strips();
    // Split at the middle, so that each half pushes or pulls all over.
    let plastic = |across: usize, deep: usize| -> f64 {
        let half = |from: f64, to: f64| (to * to - from * from) / 2.0;
        let parts = strips.iter().map(|s| {
            let wide = s[across + 1] - s[across];
            let (low, high) = (s[deep], s[deep + 1]);
            let above = half(low.max(0.0), high.max(0.0));
            let below = half((-high).max(0.0), (-low).max(0.0));
            wide * (above + below)
        });
        parts.sum()
    };
    let modulus = match compact {
        true => [plastic(0, 2), plastic(2, 0)],
        false => [s.major / (h / 2.0), s.minor / (b / 2.0)],
    };
    let moment = modulus.map(|w| w * strength);
    let axial = s.area * strength;
    let shear_area = match is_tube {
        true => s.area * h / (b + h),
        false => depth * web,
    };
    let shear = shear_area * strength / 3.0_f64.sqrt();
    // Table 6.2, for hot rolled sections no thicker than 40 mm.
    let curves = match (is_tube, h / b > 1.2) {
        (true, _) => [0.21, 0.21],
        (false, true) => [0.21, 0.34],
        (false, false) => [0.34, 0.49],
    };
    let ways = [(s.major, curves[0]), (s.minor, curves[1])].map(|(inertia, imperfection)| {
        let critical = PI * PI * s.young * inertia / (length * length);
        reduction((axial / critical).sqrt(), imperfection, 0.2, 1.0)
    });
    let buckling = axial * ways[0].min(ways[1]);
    let twisting = if is_tube || rules.restrained {
        moment[0]
    } else {
        // Bent the same all along, which is the worst shape of load.
        let critical = PI * PI * s.young * s.minor / (length * length);
        let warping = s.minor * (h - flange).powi(2) / 4.0;
        let hold = warping / s.minor + s.shear * s.torsion / critical;
        let slenderness = (moment[0] / (critical * hold.sqrt())).sqrt();
        // Clause 6.3.2.3 with the National Annex's curves.
        let imperfection = if h / b <= 2.0 { 0.34 } else { 0.49 };
        let chi = reduction(slenderness, imperfection, 0.4, 0.75);
        moment[0] * chi.min(1.0 / (slenderness * slenderness))
    };
    Some(Resistance {
        axial,
        shear,
        moment,
        buckling,
        twisting,
    })
}

fn check(result: &MemberResult, r: &Resistance) -> SteelUse {
    let shear = result.shear * 1e3 / r.shear;
    // With much shear, less is left for bending (clause 6.2.8). Taking it off
    // the whole section is on the safe side.
    let left = match shear {
        s if s <= 0.5 => 1.0,
        s => (1.0 - (2.0 * s - 1.0).powi(2)).max(0.05),
    };
    let [major, minor] = [result.moment * 1e6, result.minor_moment * 1e6];
    let (push, pull) = (-result.axial[0] * 1e3, result.axial[1] * 1e3);
    let section =
        push.max(pull) / r.axial + major / (r.moment[0] * left) + minor / (r.moment[1] * left);
    SteelUse {
        shear,
        section,
        // The short form of clause 6.3.3 for simple construction.
        buckling: push / r.buckling + major / r.twisting + 1.5 * minor / r.moment[1],
    }
}

impl Document {
    /// How hard a member is worked, if it is steel of a kind that can be checked.
    pub fn steel_use(&self, result: &MemberResult, rules: &SteelRules) -> Option<SteelUse> {
        let kind = self.structural_type(self.type_of(result.element).ok()?)?;
        let StructuralType::Member {
            profile,
            stuff: Stuff::Steel,
        } = kind
        else {
            return None;
        };
        let rules = SteelRules {
            // Nothing holds a column along its length.
            restrained: rules.restrained && !self.is_column(result.element),
            ..*rules
        };
        Some(check(result, &resistance(&profile, result.length, &rules)?))
    }

    fn is_column(&self, id: ElementId) -> bool {
        self.category(id) == Ok(crate::Category::StructuralColumns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UB: Profile = Profile::I {
        width: 189.9,
        height: 453.4,
        web: 8.5,
        flange: 12.7,
    };
    const UC: Profile = Profile::I {
        width: 203.6,
        height: 203.2,
        web: 7.2,
        flange: 11.0,
    };

    fn rules(grade: Grade, restrained: bool) -> SteelRules {
        SteelRules { grade, restrained }
    }

    fn near(a: f64, b: f64, share: f64) {
        assert!((a / b - 1.0).abs() < share, "{a} is not {b}");
    }

    #[test]
    fn sections_are_as_strong_as_worked_by_hand() {
        let r = resistance(&UB, 6000.0, &rules(Grade::S275, true)).unwrap();
        // Flanges of 189.9 by 12.7 with 440.7 mm between them, and the web.
        let modulus = 189.9 * 12.7 * 440.7 + 8.5 * 428.0 * 428.0 / 4.0;
        near(r.moment[0], modulus * 275.0, 1e-9);
        near(r.twisting, r.moment[0], 1e-9);
        near(r.shear, 428.0 * 8.5 * 275.0 / 3.0_f64.sqrt(), 1e-9);
        assert_eq!(Grade::S355.strength(20.0), 345.0);
    }

    #[test]
    fn columns_buckle_the_weak_way() {
        // For a UC 203 x 203 x 46 of 3 m: radius of gyration 51.3 mm, so a
        // slenderness of 0.674, and with curve c a reduction of 0.741.
        let r = resistance(&UC, 3000.0, &rules(Grade::S275, false)).unwrap();
        near(r.buckling / r.axial, 0.741, 0.005);
        let long = resistance(&UC, 12_000.0, &rules(Grade::S275, false)).unwrap();
        assert!(long.buckling < r.buckling * 0.25);
        near(reduction(1.0, 0.34, 0.2, 1.0), 0.597, 0.001);
        near(reduction(1.0, 0.49, 0.2, 1.0), 0.540, 0.001);
        assert_eq!(reduction(0.1, 0.34, 0.2, 1.0), 1.0);
    }

    #[test]
    fn long_beams_twist() {
        let at = |length| {
            let r = resistance(&UB, length, &rules(Grade::S275, false)).unwrap();
            r.twisting / r.moment[0]
        };
        assert!(at(1000.0) > 0.99);
        assert!(at(4000.0) < 0.85 && at(4000.0) > at(8000.0));
        // Worked out separately for 6 m: a critical moment of 239.6 kNm, for a
        // slenderness of 1.291 and a reduction of 0.479.
        near(at(6000.0), 0.479, 0.001);
    }

    #[test]
    fn thin_sections_are_left_alone() {
        let thin = Profile::I {
            width: 300.0,
            height: 600.0,
            web: 4.0,
            flange: 6.0,
        };
        assert_eq!(resistance(&thin, 3000.0, &SteelRules::default()), None);
        let round = Profile::Round { diameter: 50.0 };
        assert_eq!(resistance(&round, 3000.0, &SteelRules::default()), None);
    }
}
