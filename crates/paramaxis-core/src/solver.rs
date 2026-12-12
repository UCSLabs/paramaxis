//! Frames of straight members in three dimensions, worked out by the stiffness
//! method. Everything is linear and elastic, in newtons and millimetres.

// Rows and columns are clearer by number.
#![allow(clippy::needless_range_loop)]

use std::collections::{BTreeSet, VecDeque};

pub(crate) type V3 = [f64; 3];

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}

pub(crate) fn along(a: V3, b: V3, t: f64) -> V3 {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

pub(crate) fn size(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// What matters of a cross-section and what it is made of.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Section {
    pub area: f64,
    /// Against bending up and down, which moves it along its own depth.
    pub major: f64,
    /// Against bending sideways.
    pub minor: f64,
    pub torsion: f64,
    pub young: f64,
    pub shear: f64,
}

/// A straight piece between two nodes.
#[derive(Debug, Clone)]
pub(crate) struct Bar {
    pub nodes: [usize; 2],
    pub section: Section,
    /// The way that the depth of its section points. Square to its length.
    pub depth: V3,
    /// Whether each end is free to bend up and down, and sideways.
    pub pinned: [[bool; 2]; 2],
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Frame {
    pub nodes: Vec<V3>,
    pub bars: Vec<Bar>,
    /// Which of the three moves and three turns of each node are held.
    pub held: Vec<[bool; 6]>,
}

/// Forces on a frame: evenly along each bar, and at each node.
#[derive(Debug, Clone)]
pub(crate) struct Forces {
    pub bars: Vec<V3>,
    pub nodes: Vec<V3>,
}

/// What is inside a bar at places along it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Station {
    /// Pulling is positive.
    pub axial: f64,
    pub shear: [f64; 2],
    /// About the major axis, then the minor.
    pub moment: [f64; 2],
    /// How far it has moved.
    pub moved: V3,
}

impl Station {
    pub fn add(&mut self, other: &Self, times: f64) {
        self.axial += other.axial * times;
        for i in 0..2 {
            self.shear[i] += other.shear[i] * times;
            self.moment[i] += other.moment[i] * times;
        }
        for i in 0..3 {
            self.moved[i] += other.moved[i] * times;
        }
    }
}

/// How many places along each bar are looked at.
pub(crate) const STATIONS: usize = 11;

pub(crate) struct Solution {
    pub bars: Vec<[Station; STATIONS]>,
    /// What holds each node up, in forces along x, y and z.
    pub reactions: Vec<V3>,
}

type Small = [[f64; 12]; 12];

struct Piece {
    /// Rows are the length, then across, then the depth.
    turn: [V3; 3],
    length: f64,
    stiffness: Small,
    /// The same with pinned ends let go.
    condensed: Small,
    /// Turns that are let go.
    free: Vec<usize>,
}

/// Solves a few equations at once, by elimination with pivoting.
fn solve_small(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Vec<f64> {
    let n = b.len();
    for i in 0..n {
        let best = (i..n).max_by(|p, q| a[*p][i].abs().total_cmp(&a[*q][i].abs()));
        let best = best.unwrap_or(i);
        a.swap(i, best);
        b.swap(i, best);
        for j in i + 1..n {
            let by = a[j][i] / a[i][i];
            for k in i..n {
                a[j][k] -= by * a[i][k];
            }
            b[j] -= by * b[i];
        }
    }
    for i in (0..n).rev() {
        let rest: f64 = (i + 1..n).map(|k| a[i][k] * b[k]).sum();
        b[i] = (b[i] - rest) / a[i][i];
    }
    b
}

impl Piece {
    fn new(frame: &Frame, bar: &Bar) -> Self {
        let [a, b] = bar.nodes.map(|n| frame.nodes[n]);
        let length = size(sub(b, a));
        let x = sub(b, a).map(|v| v / length);
        let z = bar.depth;
        let turn = [x, cross(z, x), z];
        let s = bar.section;
        let mut k: Small = [[0.0; 12]; 12];
        let mut set = |i: usize, j: usize, v: f64| {
            k[i][j] = v;
            k[j][i] = v;
        };
        let (l, l2, l3) = (length, length * length, length.powi(3));
        for (dof, v) in [(0, s.young * s.area / l), (3, s.shear * s.torsion / l)] {
            set(dof, dof, v);
            set(dof + 6, dof + 6, v);
            set(dof, dof + 6, -v);
        }
        // Bending in each plane. Turning about y lifts z the other way.
        for (shift, spin, inertia, sign) in [(1, 5, s.minor, 1.0), (2, 4, s.major, -1.0)] {
            let ei = s.young * inertia;
            set(shift, shift, 12.0 * ei / l3);
            set(shift + 6, shift + 6, 12.0 * ei / l3);
            set(shift, shift + 6, -12.0 * ei / l3);
            set(shift, spin, sign * 6.0 * ei / l2);
            set(shift, spin + 6, sign * 6.0 * ei / l2);
            set(shift + 6, spin, -sign * 6.0 * ei / l2);
            set(shift + 6, spin + 6, -sign * 6.0 * ei / l2);
            set(spin, spin, 4.0 * ei / l);
            set(spin + 6, spin + 6, 4.0 * ei / l);
            set(spin, spin + 6, 2.0 * ei / l);
        }
        let mut free = vec![];
        for (end, pinned) in bar.pinned.into_iter().enumerate() {
            let turns = pinned.into_iter().enumerate().filter(|(_, p)| *p);
            free.extend(turns.map(|(way, _)| 4 + way + end * 6));
        }
        let mut piece = Self {
            turn,
            length,
            stiffness: k,
            condensed: k,
            free,
        };
        for j in 0..12 {
            let mut unit = [0.0; 12];
            unit[j] = 1.0;
            if piece.free.contains(&j) {
                for i in 0..12 {
                    piece.condensed[i][j] = 0.0;
                }
                continue;
            }
            let moved = piece.let_go(unit, &[0.0; 12]);
            let force = piece.times(&moved);
            for (i, f) in force.into_iter().enumerate() {
                piece.condensed[i][j] = if piece.free.contains(&i) { 0.0 } else { f };
            }
        }
        piece
    }

    fn times(&self, u: &[f64; 12]) -> [f64; 12] {
        self.stiffness
            .map(|row| row.iter().zip(u).map(|(k, u)| k * u).sum())
    }

    /// Finds how far the ends that are let go turn, so that nothing resists.
    fn let_go(&self, mut u: [f64; 12], held: &[f64; 12]) -> [f64; 12] {
        if self.free.is_empty() {
            return u;
        }
        for f in &self.free {
            u[*f] = 0.0;
        }
        let force = self.times(&u);
        let a = self.free.iter().map(|i| {
            let row = self.free.iter().map(|j| self.stiffness[*i][*j]);
            row.collect()
        });
        let b = self.free.iter().map(|i| -(force[*i] + held[*i]));
        let found = solve_small(a.collect(), b.collect());
        for (f, v) in self.free.iter().zip(found) {
            u[*f] = v;
        }
        u
    }

    fn local(&self, force: V3) -> V3 {
        self.turn.map(|axis| dot(axis, force))
    }

    fn globally(&self, local: [f64; 12]) -> [f64; 12] {
        let mut out = [0.0; 12];
        for (i, v) in local.into_iter().enumerate() {
            for j in 0..3 {
                out[i / 3 * 3 + j] += self.turn[i % 3][j] * v;
            }
        }
        out
    }

    fn locally(&self, global: [f64; 12]) -> [f64; 12] {
        let part = |i: usize| [global[i], global[i + 1], global[i + 2]];
        let mut out = [0.0; 12];
        for (i, v) in out.iter_mut().enumerate() {
            *v = dot(self.turn[i % 3], part(i / 3 * 3));
        }
        out
    }

    /// What holds the ends still under an even force along it.
    fn fixed(&self, force: V3) -> [f64; 12] {
        let [x, y, z] = self.local(force);
        let l = self.length;
        let mut f = [0.0; 12];
        for end in [0, 6] {
            let sign = if end == 0 { 1.0 } else { -1.0 };
            f[end] = -x * l / 2.0;
            f[end + 1] = -y * l / 2.0;
            f[end + 2] = -z * l / 2.0;
            f[end + 4] = sign * z * l * l / 12.0;
            f[end + 5] = -sign * y * l * l / 12.0;
        }
        f
    }

    /// The same once the pinned ends have turned.
    fn fixed_if_pinned(&self, force: V3) -> [f64; 12] {
        let fixed = self.fixed(force);
        let moved = self.let_go([0.0; 12], &fixed);
        let extra = self.times(&moved);
        let mut all = [0.0; 12];
        for i in 0..12 {
            all[i] = fixed[i] + extra[i];
        }
        all
    }
}

/// Why a frame has no answer: the nodes of a part that nothing holds.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Loose(pub BTreeSet<usize>);

impl Frame {
    /// Nodes that bars join together, a set for each separate part.
    pub fn parts(&self) -> Vec<BTreeSet<usize>> {
        let mut beside = vec![vec![]; self.nodes.len()];
        for bar in &self.bars {
            let [a, b] = bar.nodes;
            beside[a].push(b);
            beside[b].push(a);
        }
        let mut left: BTreeSet<_> = (0..self.nodes.len()).collect();
        let mut parts = vec![];
        while let Some(first) = left.pop_first() {
            let mut part = BTreeSet::from([first]);
            let mut next = vec![first];
            while let Some(n) = next.pop() {
                next.extend(beside[n].iter().filter(|m| part.insert(**m)));
            }
            left.retain(|n| !part.contains(n));
            parts.push(part);
        }
        parts
    }

    /// Nodes in an order that keeps those joined together close, starting far
    /// out and working across (the reverse of Cuthill and McKee's).
    fn order(&self) -> Vec<usize> {
        let mut beside = vec![BTreeSet::new(); self.nodes.len()];
        for bar in &self.bars {
            let [a, b] = bar.nodes;
            beside[a].insert(b);
            beside[b].insert(a);
        }
        let mut order = vec![];
        let mut seen = vec![false; self.nodes.len()];
        let mut starts: Vec<_> = (0..self.nodes.len()).collect();
        starts.sort_by_key(|n| beside[*n].len());
        for start in starts {
            if std::mem::replace(&mut seen[start], true) {
                continue;
            }
            let mut queue = VecDeque::from([start]);
            while let Some(n) = queue.pop_front() {
                order.push(n);
                let mut next: Vec<_> = beside[n].iter().copied().collect();
                next.sort_by_key(|m| beside[*m].len());
                for m in next {
                    if !std::mem::replace(&mut seen[m], true) {
                        queue.push_back(m);
                    }
                }
            }
        }
        order.reverse();
        order
    }

    /// How it moves and what is in it, under each of several sets of forces.
    pub fn solve(&self, all: &[Forces]) -> Result<Vec<Solution>, Loose> {
        let pieces: Vec<_> = self.bars.iter().map(|b| Piece::new(self, b)).collect();
        let mut place = vec![0; self.nodes.len()];
        for (i, n) in self.order().into_iter().enumerate() {
            place[n] = i;
        }
        let count = self.nodes.len() * 6;
        let dofs = |bar: &Bar| {
            let mut out = [0; 12];
            for (i, d) in out.iter_mut().enumerate() {
                *d = place[bar.nodes[i / 6]] * 6 + i % 6;
            }
            out
        };
        // Each row from its first number that is not nothing up to the diagonal.
        let mut first: Vec<usize> = (0..count).collect();
        for bar in &self.bars {
            let dofs = dofs(bar);
            let least = *dofs.iter().min().expect("a bar has twelve");
            dofs.iter().for_each(|d| first[*d] = first[*d].min(least));
        }
        let mut rows: Vec<Vec<f64>> = (0..count).map(|i| vec![0.0; i - first[i] + 1]).collect();
        let mut globals = vec![];
        for (bar, piece) in self.bars.iter().zip(&pieces) {
            let mut global: Small = [[0.0; 12]; 12];
            // Columns first, then rows, as the stiffness reads the same both ways.
            let half = piece.condensed.map(|row| piece.globally(row));
            for j in 0..12 {
                let turned = piece.globally(half.map(|row| row[j]));
                for i in 0..12 {
                    global[i][j] = turned[i];
                }
            }
            let dofs = dofs(bar);
            for i in 0..12 {
                for j in 0..12 {
                    let (r, c) = (dofs[i], dofs[j]);
                    if c <= r {
                        rows[r][c - first[r]] += global[i][j];
                    }
                }
            }
            globals.push(global);
        }
        let mut held = vec![false; count];
        for (n, h) in self.held.iter().enumerate() {
            for i in 0..6 {
                held[place[n] * 6 + i] = h[i];
            }
        }
        let own = |rows: &[Vec<f64>], i: usize| rows[i][i - first[i]];
        let most = |turns: bool| {
            let all = (0..count).filter(|i| (i % 6 > 2) == turns);
            all.map(|i| own(&rows, i)).fold(0.0, f64::max)
        };
        let (most_move, most_turn) = (most(false), most(true));
        for i in 0..count {
            // Nothing there resists turning, and nothing turns it. One that
            // nothing stops from moving is another matter.
            held[i] |= i % 6 > 2 && own(&rows, i) <= most_turn * 1e-14;
        }
        for i in 0..count {
            for j in first[i]..=i {
                if held[i] || held[j] {
                    rows[i][j - first[i]] = if i == j { 1.0 } else { 0.0 };
                }
            }
        }
        // Taken apart as L D Lᵀ, in place.
        for i in 0..count {
            let (done, rest) = rows.split_at_mut(i);
            let row = &mut rest[0];
            let own = row[i - first[i]];
            for j in first[i]..i {
                let from = first[i].max(first[j]);
                let (a, b) = (
                    &row[from - first[i]..j - first[i]],
                    &done[j][from - first[j]..],
                );
                let sum: f64 = a.iter().zip(b).map(|(a, b)| a * b).sum();
                row[j - first[i]] -= sum;
            }
            let mut pivot = own;
            for j in first[i]..i {
                let over = row[j - first[i]];
                let l = over / done[j][j - first[j]];
                pivot -= over * l;
                row[j - first[i]] = l;
            }
            let least = if i % 6 > 2 { most_turn } else { most_move };
            if !held[i] && pivot <= (own * 1e-9).max(least * 1e-14) {
                let node = place.iter().position(|p| *p == i / 6).unwrap_or(0);
                let parts = self.parts();
                let part = parts.into_iter().find(|p| p.contains(&node));
                return Err(Loose(part.unwrap_or_default()));
            }
            row[i - first[i]] = pivot;
        }
        let solutions = all.iter().map(|forces| {
            let mut x = vec![0.0; count];
            for (n, f) in forces.nodes.iter().enumerate() {
                (0..3).for_each(|i| x[place[n] * 6 + i] += f[i]);
            }
            for ((bar, piece), f) in self.bars.iter().zip(&pieces).zip(&forces.bars) {
                let ends = piece.globally(piece.fixed_if_pinned(*f));
                for (d, v) in dofs(bar).into_iter().zip(ends) {
                    x[d] -= v;
                }
            }
            let loads = x.clone();
            for i in 0..count {
                if held[i] {
                    x[i] = 0.0;
                }
            }
            for i in 0..count {
                let sum: f64 = (first[i]..i).map(|j| rows[i][j - first[i]] * x[j]).sum();
                x[i] -= sum;
            }
            for i in 0..count {
                x[i] /= rows[i][i - first[i]];
            }
            for i in (0..count).rev() {
                for j in first[i]..i {
                    x[j] -= rows[i][j - first[i]] * x[i];
                }
            }
            let mut back = loads.iter().map(|v| -v).collect::<Vec<_>>();
            for (bar, global) in self.bars.iter().zip(&globals) {
                let dofs = dofs(bar);
                for i in 0..12 {
                    back[dofs[i]] += (0..12).map(|j| global[i][j] * x[dofs[j]]).sum::<f64>();
                }
            }
            let reactions = (0..self.nodes.len()).map(|n| {
                [0, 1, 2].map(|i| match self.held[n][i] {
                    true => back[place[n] * 6 + i],
                    false => 0.0,
                })
            });
            let bars = self.bars.iter().zip(&pieces).zip(&forces.bars);
            let bars = bars.map(|((bar, piece), f)| {
                let moved = dofs(bar).map(|d| x[d]);
                piece.stations(piece.locally(moved), *f, &bar.section)
            });
            Solution {
                bars: bars.collect(),
                reactions: reactions.collect(),
            }
        });
        Ok(solutions.collect())
    }
}

impl Piece {
    fn stations(&self, moved: [f64; 12], force: V3, section: &Section) -> [Station; STATIONS] {
        let fixed = self.fixed(force);
        let u = self.let_go(moved, &fixed);
        let ends = self.times(&u);
        let [qx, qy, qz] = self.local(force);
        let l = self.length;
        let f = |i: usize| ends[i] + fixed[i];
        let mut out = [Station::default(); STATIONS];
        for (i, s) in out.iter_mut().enumerate() {
            let t = i as f64 / (STATIONS - 1) as f64;
            let x = l * t;
            s.axial = -f(0) - qx * x;
            s.shear = [f(2) + qz * x, f(1) + qy * x];
            // Sagging is positive.
            s.moment = [
                f(4) + f(2) * x + qz * x * x / 2.0,
                -f(5) + f(1) * x + qy * x * x / 2.0,
            ];
            // The shape that its ends give it, and its own sag between them.
            let [a, b, c, d] = [
                1.0 - 3.0 * t * t + 2.0 * t * t * t,
                l * (t - 2.0 * t * t + t * t * t),
                3.0 * t * t - 2.0 * t * t * t,
                l * (t * t * t - t * t),
            ];
            let sag = |q: f64, inertia: f64| {
                q * x * x * (l - x) * (l - x) / (24.0 * section.young * inertia)
            };
            let local = [
                u[0] * (1.0 - t) + u[6] * t,
                a * u[1] + b * u[5] + c * u[7] + d * u[11] + sag(qy, section.minor),
                a * u[2] - b * u[4] + c * u[8] - d * u[10] + sag(qz, section.major),
            ];
            s.moved = [0, 1, 2].map(|j| (0..3).map(|k| self.turn[k][j] * local[k]).sum());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECTION: Section = Section {
        area: 5000.0,
        major: 8e7,
        minor: 2e7,
        torsion: 1e6,
        young: 210_000.0,
        shear: 81_000.0,
    };
    const UP: V3 = [0.0, 0.0, 1.0];
    const FIXED: [bool; 6] = [true; 6];
    const LOOSE: [bool; 6] = [false; 6];
    const EI: f64 = 210_000.0 * 8e7;

    fn bar(a: usize, b: usize, pinned: [bool; 2]) -> Bar {
        let pinned = pinned.map(|p| [p; 2]);
        Bar {
            nodes: [a, b],
            section: SECTION,
            depth: UP,
            pinned,
        }
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= b.abs() * 1e-6 + 1e-6, "{a} is not {b}");
    }

    #[test]
    fn beams_match_the_textbook() {
        let l = 6000.0;
        // Lying at an angle in plan makes no difference.
        let nodes = vec![[100.0, 200.0, 0.0], [100.0 + l * 0.6, 200.0 + l * 0.8, 0.0]];
        for (pinned, moment, middle, sag) in [
            ([false; 2], -1.0 / 12.0, 1.0 / 24.0, 1.0 / 384.0),
            ([true; 2], 0.0, 1.0 / 8.0, 5.0 / 384.0),
        ] {
            let frame = Frame {
                nodes: nodes.clone(),
                bars: vec![bar(0, 1, pinned)],
                held: vec![FIXED; 2],
            };
            let forces = Forces {
                bars: vec![[0.0, 0.0, -10.0]],
                nodes: vec![[0.0; 3]; 2],
            };
            let found = &frame.solve(&[forces]).unwrap()[0];
            let w = 10.0 * l * l;
            near(found.bars[0][0].moment[0], moment * w);
            near(found.bars[0][10].moment[0], moment * w);
            near(found.bars[0][5].moment[0], middle * w);
            near(found.bars[0][5].moved[2], -sag * w * l * l / EI);
            near(found.reactions[0][2], 30_000.0);
            near(found.bars[0][0].shear[0], 30_000.0);
        }
    }

    #[test]
    fn a_cantilever_bends_about_the_right_axis() {
        let frame = Frame {
            nodes: vec![[0.0; 3], [0.0, 0.0, 4000.0]],
            bars: vec![Bar {
                depth: [1.0, 0.0, 0.0],
                ..bar(0, 1, [false; 2])
            }],
            held: vec![FIXED, LOOSE],
        };
        let push = |force| Forces {
            bars: vec![[0.0; 3]],
            nodes: vec![[0.0; 3], force],
        };
        let found = frame
            .solve(&[push([1000.0, 0.0, 0.0]), push([0.0, 1000.0, -500.0])])
            .unwrap();
        let bend = 1000.0 * 4000.0_f64.powi(3) / 3.0 / 210_000.0;
        near(found[0].bars[0][10].moved[0], bend / 8e7);
        near(found[1].bars[0][10].moved[1], bend / 2e7);
        near(found[0].bars[0][0].moment[0].abs(), 4e6);
        near(found[1].bars[0][0].moment[1].abs(), 4e6);
        near(found[1].bars[0][3].axial, -500.0);
        near(found[0].reactions[0][0], -1000.0);
    }

    #[test]
    fn a_portal_shares_its_load() {
        // Fixed feet, all one section, pushed sideways at the top: the known
        // answer by slope and deflection.
        let (h, l, p) = (4000.0, 6000.0, 10_000.0);
        let frame = Frame {
            nodes: vec![[0.0; 3], [0.0, 0.0, h], [l, 0.0, h], [l, 0.0, 0.0]],
            bars: vec![
                Bar {
                    depth: [1.0, 0.0, 0.0],
                    ..bar(0, 1, [false; 2])
                },
                bar(1, 2, [false; 2]),
                Bar {
                    depth: [1.0, 0.0, 0.0],
                    ..bar(3, 2, [false; 2])
                },
            ],
            held: vec![FIXED, LOOSE, LOOSE, FIXED],
        };
        let mut nodes = vec![[0.0; 3]; 4];
        nodes[1] = [p / 2.0, 0.0, 0.0];
        nodes[2] = [p / 2.0, 0.0, 0.0];
        let forces = Forces {
            bars: vec![[0.0; 3]; 3],
            nodes,
        };
        let found = &frame.solve(&[forces]).unwrap()[0];
        let k = h / l;
        let foot = p * h / 2.0 * (3.0 * k + 1.0) / (6.0 * k + 1.0);
        let got = found.bars[0][0].moment[0].abs();
        // Shortening of the members, which the formula leaves out, is slight.
        assert!((got / foot - 1.0).abs() < 0.01, "{got} {foot}");
        near(found.reactions[0][0] + found.reactions[3][0], -p);
    }

    #[test]
    fn what_nothing_holds_is_found() {
        let frame = Frame {
            nodes: vec![[0.0; 3], [3000.0, 0.0, 0.0], [9000.0, 0.0, 0.0]],
            bars: vec![bar(0, 1, [true; 2]), bar(1, 2, [true; 2])],
            held: vec![FIXED, LOOSE, FIXED],
        };
        let forces = Forces {
            bars: vec![[0.0; 3]; 2],
            nodes: vec![[0.0; 3]; 3],
        };
        let found = frame.solve(&[forces]);
        assert_eq!(found.err(), Some(Loose(BTreeSet::from([0, 1, 2]))));
    }
}
