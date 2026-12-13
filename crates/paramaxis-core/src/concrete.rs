//! Whether concrete beams and columns are strong enough with the bars that are
//! in them, by EN 1992-1-1 with the factors of the UK National Annex. For solid
//! rectangular and round sections only.

use std::f64::consts::PI;

use crate::analysis::MemberResult;
use crate::structure::Profile;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConcreteGrade {
    C25,
    C30,
    C35,
    C40,
}

impl ConcreteGrade {
    pub const ALL: [Self; 4] = [Self::C25, Self::C30, Self::C35, Self::C40];

    /// By the strength of cylinders, then of cubes.
    pub fn name(self) -> &'static str {
        match self {
            Self::C25 => "C25/30",
            Self::C30 => "C30/37",
            Self::C35 => "C35/45",
            Self::C40 => "C40/50",
        }
    }

    /// Of cylinders, in N/mm².
    pub(crate) fn strength(self) -> f64 {
        match self {
            Self::C25 => 25.0,
            Self::C30 => 30.0,
            Self::C35 => 35.0,
            Self::C40 => 40.0,
        }
    }
}

/// Of bars, in N/mm²: B500 by BS 4449.
const YIELD: f64 = 500.0;
const DESIGN_YIELD: f64 = YIELD / 1.15;
const STEEL_MODULUS: f64 = 200_000.0;
/// The most that concrete is squashed, bent and then pushed evenly.
const SQUASHED: f64 = 0.0035;
const SQUASHED_EVENLY: f64 = 0.00175;
/// How much more concrete creeps under lasting load than it squashes at first.
const CREEP: f64 = 2.0;

/// How much of what a member can take is used: 1 is all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConcreteUse {
    pub shear: f64,
    /// Push or pull and bending together, allowing for how slender it is.
    pub section: f64,
    /// The least steel allowed beside what there is, or what there is beside
    /// the most. 1 is the limit.
    pub bars: f64,
    /// How far apart links are beside the furthest allowed.
    pub links: f64,
}

impl ConcreteUse {
    /// The worst of them, and what it is. Rules of detailing count only when
    /// they are broken, as keeping to them by a little is no weakness.
    pub fn worst(&self) -> (f64, &'static str) {
        let strength = match self.shear > self.section {
            true => (self.shear, "shear"),
            false => (self.section, "bending"),
        };
        let rules = [(self.bars, "amount of steel"), (self.links, "links")];
        let broken = rules.into_iter().filter(|(share, _)| *share > 1.0);
        broken.fold(strength, |a, b| if b.0 > a.0 { b } else { a })
    }
}

/// The bars in a beam or column, with links of the same size.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cage {
    /// From the middle of the section: across, and up.
    pub places: Vec<(f64, f64)>,
    pub diameter: f64,
    pub spacing: f64,
}

/// A section bent one way. Depths are from the face that is pushed.
struct Bent {
    is_round: bool,
    width: f64,
    depth: f64,
    /// Depth of each bar.
    bars: Vec<f64>,
    /// Of one bar.
    area: f64,
    /// Strength of the concrete.
    strength: f64,
}

impl Bent {
    fn width_at(&self, y: f64) -> f64 {
        match self.is_round {
            true => 2.0 * (y * (self.depth - y)).max(0.0).sqrt(),
            false => self.width,
        }
    }

    /// Push in N and moment in N mm, with the part that is pushed so deep.
    fn at(&self, neutral: f64) -> (f64, f64) {
        const SLICES: u32 = 40;
        let (mut push, mut moment) = (0.0, 0.0);
        let mut add = |force: f64, y: f64| {
            push += force;
            moment += force * (self.depth / 2.0 - y);
        };
        let block = (0.8 * neutral).min(self.depth);
        let step = block / f64::from(SLICES);
        // Clause 3.1.7: less where the section narrows towards the face.
        let strength = self.strength * if self.is_round { 0.9 } else { 1.0 };
        for i in 0..SLICES {
            let y = step * (f64::from(i) + 0.5);
            add(self.width_at(y) * step * strength, y);
        }
        for y in &self.bars {
            let strain = match neutral <= self.depth {
                true => SQUASHED * (neutral - y) / neutral,
                false => SQUASHED_EVENLY * (neutral - y) / (neutral - self.depth / 2.0),
            };
            let stress = (strain * STEEL_MODULUS).clamp(-DESIGN_YIELD, DESIGN_YIELD);
            // Bars that are pushed take the place of concrete.
            let stress = match stress > 0.0 {
                true => (stress - self.strength).max(0.0),
                false => stress,
            };
            add(stress * self.area, *y);
        }
        (push, moment)
    }

    /// The most that it can be pushed, with no bending.
    fn most_push(&self) -> f64 {
        self.at(self.depth * 1e4).0
    }

    fn most_pull(&self) -> f64 {
        self.bars.len() as f64 * self.area * DESIGN_YIELD
    }

    /// The moment that it can take while pushed, or pulled if negative.
    fn moment(&self, push: f64) -> f64 {
        if push >= self.most_push() || push <= -self.most_pull() {
            return 0.0;
        }
        // More of it is pushed, the more the push. Depths are tried by
        // proportion, as they run from next to nothing to far outside it.
        let (mut low, mut high) = (self.depth * 1e-6, self.depth * 1e4);
        for _ in 0..60 {
            let middle = (low * high).sqrt();
            match self.at(middle).0 < push {
                true => low = middle,
                false => high = middle,
            }
        }
        self.at(low).1.max(0.0)
    }

    /// The bars in the half that is pulled, as an area and the depth of them.
    fn pulled(&self) -> (f64, f64) {
        let bars = self.bars.iter().filter(|y| **y > self.depth * 0.5 + 1.0);
        let (count, sum) = bars.fold((0.0, 0.0), |(n, sum), y| (n + 1.0, sum + y));
        (count * self.area, sum / f64::max(count, 1.0))
    }

    /// For shear: the narrowest that the web can be taken as.
    fn web(&self) -> f64 {
        match self.is_round {
            true => self.depth / 2.0_f64.sqrt(),
            false => self.width,
        }
    }

    /// What it can take in shear, in N, with links so far apart and a pull on
    /// the whole of it in N/mm².
    fn shear(&self, grade: ConcreteGrade, links: f64, pull: f64) -> f64 {
        let (steel, d) = self.pulled();
        if steel == 0.0 {
            return 0.0;
        }
        let (f, web) = (grade.strength(), self.web());
        // Clause 6.2.2, by the concrete alone.
        let k = (1.0 + (200.0 / d).sqrt()).min(2.0);
        let share = (steel / (web * d)).min(0.02);
        let least = 0.035 * k.powf(1.5) * f.sqrt();
        let alone = (0.18 / 1.5 * k * (100.0 * share * f).cbrt()).max(least) - 0.15 * pull;
        let alone = (alone * web * d).max(0.0);
        // Clause 6.2.3, by links at whatever slope of strut suits best. Links
        // too far apart, or too little of them, count for nothing.
        let (area, arm) = (self.links(), 0.9 * d);
        let least = 0.08 * f.sqrt() / YIELD;
        if links > 0.75 * d || area / (links * web) < least {
            return alone;
        }
        // The annex takes the full strength of concrete for shear.
        let crushing = 0.6 * (1.0 - f / 250.0) * f / 1.5;
        let slopes = (0..=60).map(|i| 1.0 + 1.5 * f64::from(i) / 60.0);
        let linked = slopes.map(|cot| {
            let ties = area / links * arm * DESIGN_YIELD * cot;
            ties.min(web * arm * crushing / (cot + 1.0 / cot))
        });
        linked.fold(alone, f64::max)
    }

    /// The area of both legs of a link. Round ones pull partly sideways.
    fn links(&self) -> f64 {
        2.0 * self.area * if self.is_round { PI / 4.0 } else { 1.0 }
    }
}

fn both_ways(profile: &Profile, cage: &Cage, grade: ConcreteGrade) -> Option<[Bent; 2]> {
    let is_round = match profile {
        Profile::Rectangle { .. } => false,
        Profile::Round { .. } => true,
        _ => return None,
    };
    let (b, h) = profile.size();
    let bent = |width: f64, depth: f64, bars: Vec<f64>| Bent {
        is_round,
        width,
        depth,
        bars,
        area: PI * cage.diameter * cage.diameter / 4.0,
        // The annex's 0.85 for concrete that is pushed for years.
        strength: 0.85 * grade.strength() / 1.5,
    };
    let places = cage.places.iter();
    let up = places.clone().map(|(_, y)| y + h / 2.0).collect();
    let across = places.map(|(x, _)| x + b / 2.0).collect();
    Some([bent(b, h, up), bent(h, b, across)])
}

/// What push adds to the bending one way, in N mm: from a column that is not
/// quite straight, then from its bowing if it is slender.
fn from_push(bent: &Bent, push: f64, length: f64, grade: ConcreteGrade) -> [f64; 2] {
    let (area, gyration) = match bent.is_round {
        true => (PI * bent.depth.powi(2) / 4.0, bent.depth / 4.0),
        false => (bent.width * bent.depth, bent.depth / 12.0_f64.sqrt()),
    };
    let crooked = push * length / 400.0;
    let (slenderness, share) = (length / gyration, push / (area * bent.strength));
    // Clause 5.8.3.1, with its usual figures where creep, steel and the shape
    // of bending are not known.
    if push <= 0.0 || slenderness <= 20.0 * 0.7 * 1.1 * 0.7 / share.sqrt() {
        return [crooked, 0.0];
    }
    // Clause 5.8.8, by nominal curvature.
    let (_, d) = bent.pulled();
    let beta = 0.35 + grade.strength() / 200.0 - slenderness / 150.0;
    let creep = (1.0 + beta * CREEP).max(1.0);
    let curvature = creep * DESIGN_YIELD / STEEL_MODULUS / (0.45 * d);
    [crooked, push * curvature * length * length / 10.0]
}

/// Bending both ways at once, by clause 5.8.9.
fn together(ways: &[Bent; 2], push: f64, moments: [f64; 2]) -> f64 {
    let most = match push > 0.0 {
        true => ways[0].most_push().min(ways[1].most_push()),
        false => ways[0].most_pull(),
    };
    let axial = push.abs() / most;
    if axial >= 1.0 {
        return axial;
    }
    let shares = [0, 1].map(|i| moments[i] / ways[i].moment(push).max(1.0));
    let power = match ways[0].is_round {
        true => 2.0,
        false if push <= 0.0 || axial <= 0.1 => 1.0,
        false if axial <= 0.7 => 1.0 + (axial - 0.1) / 1.2,
        false => 1.5 + (axial - 0.7) / 0.6,
    };
    let sum: f64 = shares.iter().map(|s| s.powf(power)).sum();
    sum.powf(1.0 / power).max(axial)
}

pub(crate) fn check(
    result: &MemberResult,
    profile: &Profile,
    cage: &Cage,
    grade: ConcreteGrade,
    is_column: bool,
) -> Option<ConcreteUse> {
    let ways = both_ways(profile, cage, grade)?;
    let applied = [result.moment * 1e6, result.minor_moment * 1e6];
    let (push, pull) = (-result.axial[0] * 1e3, result.axial[1] * 1e3);
    let extra = [0, 1].map(|i| from_push(&ways[i], push, result.length, grade));
    let pushed = |crooked: usize| {
        let moments = [0, 1].map(|i| {
            let [bend, bow] = extra[i];
            let bend = if i == crooked { bend } else { 0.0 };
            // Clause 6.1: push is never taken as quite in the middle.
            let least = match i == crooked {
                true => push * (ways[i].depth / 30.0).max(20.0),
                false => 0.0,
            };
            (applied[i] + bend + bow).max(least)
        });
        together(&ways, push, moments)
    };
    // The most bending may come with the most push or the least, and the least
    // is often the worse.
    let section = together(&ways, -pull, applied)
        .max(pushed(0))
        .max(pushed(1));

    let area = profile.area();
    let of = |i: usize| ways[i].shear(grade, cage.spacing, pull / area);
    let sideways = is_column || result.minor_moment > 0.01 * result.moment;
    let shear = match sideways {
        true => of(0).min(of(1)),
        false => of(0),
    };
    let steel = cage.places.len() as f64 * ways[0].area;
    let (tension, d) = ways[0].pulled();
    let middling = 0.3 * grade.strength().powf(2.0 / 3.0);
    let (b, h) = profile.size();
    let (least, most_apart) = if is_column {
        let least = (0.1 * push / DESIGN_YIELD).max(0.002 * area) / steel;
        // The annex wants main bars of 12 mm at least.
        let apart = (20.0 * cage.diameter).min(b.min(h)).min(400.0);
        (least.max(12.0 / cage.diameter), apart)
    } else {
        let least = (0.26 * middling / YIELD).max(0.0013) * ways[0].web() * d / tension.max(1.0);
        let share = 0.08 * grade.strength().sqrt() / YIELD;
        (
            least,
            (0.75 * d).min(ways[0].links() / (share * ways[0].web())),
        )
    };
    Some(ConcreteUse {
        shear: result.shear * 1e3 / shear.max(1.0),
        section,
        bars: least.max(steel / (0.04 * area)),
        links: cage.spacing / most_apart.max(1.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, share: f64) {
        assert!((a / b - 1.0).abs() < share, "{a} is not {b}");
    }

    /// 300 by 600 in C30/37, with four bars of 20 mm at the bottom.
    fn beam() -> Bent {
        Bent {
            is_round: false,
            width: 300.0,
            depth: 600.0,
            bars: vec![550.0; 4],
            area: PI * 100.0,
            strength: 17.0,
        }
    }

    #[test]
    fn beams_bend_as_worked_by_hand() {
        // The bars pull 1256.6 x 434.8 = 546.4 kN, so the block is
        // 546.4e3 / (300 x 17) = 107.1 mm deep, and the arm 496.4 mm.
        near(beam().moment(0.0), 271.2e6, 0.001);
        near(beam().most_pull(), 546.4e3, 0.001);
    }

    #[test]
    fn columns_take_less_bending_the_more_they_are_pushed() {
        let column = Bent {
            width: 400.0,
            depth: 400.0,
            bars: vec![50.0, 50.0, 350.0, 350.0],
            ..beam()
        };
        // Bars pushed evenly reach 350 N/mm², in place of 17 of concrete.
        let most = 17.0 * 160_000.0 + 4.0 * PI * 100.0 * (350.0 - 17.0);
        near(column.most_push(), most, 0.001);
        // Half in pressure: bending peaks near there, and goes to nothing.
        let at = |push: f64| column.moment(push);
        assert!(at(1.0e6) > at(0.0) && at(1.0e6) > at(2.0e6) && at(2.0e6) > at(3.0e6));
        assert_eq!(at(most * 1.01), 0.0);
        assert!(at(-300e3) < at(0.0) && at(-300e3) > 0.0);
        // Worked by hand with the neutral axis at 200 mm: a block of 160 by
        // 400 pushes 1088 kN at 120 mm from the middle. Both pairs of bars
        // yield, or would: strains are 0.0026 either side.
        let (push, moment) = column.at(200.0);
        let pair = 2.0 * PI * 100.0;
        near(push, 1088e3 - 17.0 * pair, 1e-6);
        let bars = pair * (2.0 * DESIGN_YIELD - 17.0) * 150.0;
        near(moment, 1088e3 * 120.0 + bars, 1e-6);
    }

    #[test]
    fn shear_follows_the_clauses() {
        // By hand: k 1.603, 0.762% of steel, so 0.546 N/mm² over 300 x 550.
        near(beam().shear(ConcreteGrade::C30, 1e9, 0.0), 90.1e3, 0.002);
        // Two legs of 20 mm at 400 mm, where ties and struts give out together.
        near(beam().shear(ConcreteGrade::C30, 400.0, 0.0), 644.9e3, 0.01);
        // However many links, struts crush at 5.28 N/mm² when steepest.
        let most = 5.28 * 300.0 * 0.9 * 550.0;
        near(beam().shear(ConcreteGrade::C30, 50.0, 0.0), most, 0.001);
        // Links further apart than 0.75 d do not count.
        near(beam().shear(ConcreteGrade::C30, 420.0, 0.0), 90.1e3, 0.002);
    }

    #[test]
    fn slender_columns_bow() {
        let column = Bent {
            width: 300.0,
            depth: 300.0,
            bars: vec![50.0, 50.0, 250.0, 250.0],
            ..beam()
        };
        let [crooked, bow] = from_push(&column, 500e3, 3000.0, ConcreteGrade::C30);
        // A slenderness of 34.6 beside a limit of 18.9.
        near(crooked, 500e3 * 7.5, 1e-9);
        let creep = 1.0 + 2.0 * (0.5 - 3000.0 / 86.6025 / 150.0);
        near(bow, 500e3 * creep * 0.00217391 / 112.5 * 9e5, 1e-4);
        assert_eq!(
            from_push(&column, 500e3, 1500.0, ConcreteGrade::C30)[1],
            0.0
        );
        assert_eq!(
            from_push(&column, 0.0, 9000.0, ConcreteGrade::C30),
            [0.0; 2]
        );
    }
}
