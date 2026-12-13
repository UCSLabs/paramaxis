//! Points measured by a scanner, shown to draw over.

use std::fmt;
use std::sync::Arc;

use crate::{Color, Point2};

/// The most points that are kept of a scan. More than this says nothing new at
/// the size of a screen.
pub const MOST_POINTS: usize = 2_000_000;

/// How much of a scan a plan shows above and below where it is cut, in
/// millimetres.
pub const CLOUD_SLICE: f64 = 50.0;

/// Points in millimetres from an origin of their own.
#[derive(Clone, PartialEq)]
pub struct PointCloud {
    /// From the lowest up, so that a slice is a run of them.
    points: Vec<[f32; 3]>,
    /// One for each point, or none at all.
    colors: Vec<[u8; 3]>,
    low: [f32; 3],
    high: [f32; 3],
    /// What was taken off every place, if the file had them far from its
    /// origin. Heights are never moved.
    pub origin: Point2,
    /// How many the file has.
    pub total: u64,
}

impl fmt::Debug for PointCloud {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PointCloud({} of {})", self.points.len(), self.total)
    }
}

/// Gathers points, however many there are, keeping a fair share of them.
#[derive(Debug)]
pub struct CloudBuilder {
    /// With how each is ranked for being left out.
    points: Vec<([f64; 3], Option<[u8; 3]>, u64)>,
    /// One in this many is kept, which is a power of two.
    every: u64,
    total: u64,
    most: usize,
}

impl Default for CloudBuilder {
    fn default() -> Self {
        Self::keeping(MOST_POINTS)
    }
}

/// Places further than this from the origin, in millimetres, are moved nearer.
const FAR: f64 = 5e6;

/// Scrambles a number, so that which points go has nothing to do with the order
/// a scanner took them in. Every second one might be all of one wall.
fn scrambled(i: u64) -> u64 {
    let i = (i ^ (i >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let i = (i ^ (i >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    i ^ (i >> 31)
}

impl CloudBuilder {
    pub fn keeping(most: usize) -> Self {
        Self {
            points: vec![],
            every: 1,
            total: 0,
            most: most.max(2),
        }
    }

    /// Adds a point, in millimetres.
    pub fn add(&mut self, at: [f64; 3], color: Option<[u8; 3]>) {
        if !at.iter().all(|v| v.is_finite()) {
            return;
        }
        self.total += 1;
        let rank = scrambled(self.total);
        if self.points.len() == self.most && rank.is_multiple_of(self.every) {
            // About half of them go, and half as many are taken from here on.
            self.every *= 2;
            let every = self.every;
            self.points.retain(|(.., rank)| rank.is_multiple_of(every));
        }
        if !rank.is_multiple_of(self.every) {
            return;
        }
        self.points.push((at, color, rank));
    }

    /// `None` if there were no points.
    pub fn finish(mut self) -> Option<PointCloud> {
        self.points.sort_by(|a, b| a.0[2].total_cmp(&b.0[2]));
        let first = self.points.first()?.0;
        // The same for the same file, so that what is drawn over it stays put.
        let least = |i: usize| self.points.iter().map(|p| p.0[i]).fold(first[i], f64::min);
        let near = [least(0), least(1)];
        let origin = match near.iter().any(|v| v.abs() > FAR) {
            true => near.map(|v| (v / 100_000.0).floor() * 100_000.0),
            false => [0.0; 2],
        };
        let place = |p: &[f64; 3]| [p[0] - origin[0], p[1] - origin[1], p[2]].map(|v| v as f32);
        let points: Vec<_> = self.points.iter().map(|(p, ..)| place(p)).collect();
        let colored = self.points.iter().any(|(_, c, _)| c.is_some());
        let colors = self.points.iter().filter(|_| colored);
        let mut cloud = PointCloud {
            colors: colors.map(|(_, c, _)| c.unwrap_or([128; 3])).collect(),
            low: points[0],
            high: points[0],
            points,
            origin: Point2::new(origin[0], origin[1]),
            total: self.total,
        };
        for p in &cloud.points {
            let box_of = cloud.low.iter_mut().zip(&mut cloud.high);
            for (v, (low, high)) in p.iter().zip(box_of) {
                *low = low.min(*v);
                *high = high.max(*v);
            }
        }
        Some(cloud)
    }
}

impl PointCloud {
    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}

/// A scan where it is in the project.
#[derive(Debug, Clone)]
pub struct PlacedCloud {
    pub cloud: Arc<PointCloud>,
    pub position: Point2,
    pub rotation: f64,
    pub mirrored: bool,
    /// How far up it is moved.
    pub up: f64,
}

impl PartialEq for PlacedCloud {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.cloud, &other.cloud)
            && self.position == other.position
            && self.rotation == other.rotation
            && self.mirrored == other.mirrored
            && self.up == other.up
    }
}

impl PlacedCloud {
    /// Elevations of its lowest and highest points.
    pub fn extent(&self) -> (f64, f64) {
        let [low, high] = [self.cloud.low, self.cloud.high].map(|p| f64::from(p[2]) + self.up);
        (low, high)
    }

    /// Corners of a box round it in plan.
    pub fn corners(&self) -> [Point2; 4] {
        let (a, b) = (self.cloud.low, self.cloud.high);
        let place = self.placer();
        [[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]].map(|[x, y]| place(x, y))
    }

    fn placer(&self) -> impl Fn(f32, f32) -> Point2 + '_ {
        let (sin, cos) = self.rotation.sin_cos();
        let way = if self.mirrored { -1.0 } else { 1.0 };
        move |x, y| {
            let (x, y) = (f64::from(x) * way, f64::from(y));
            Point2::new(
                self.position.x + x * cos - y * sin,
                self.position.y + x * sin + y * cos,
            )
        }
    }

    fn run(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = (Point2, f64, Color)> {
        let place = self.placer();
        range.map(move |i| {
            let [x, y, z] = self.cloud.points[i];
            let [r, g, b] = *self.cloud.colors.get(i).unwrap_or(&[128; 3]);
            (place(x, y), f64::from(z) + self.up, Color { r, g, b })
        })
    }

    /// Every point, with its elevation and colour.
    pub fn points(&self) -> impl Iterator<Item = (Point2, f64, Color)> {
        self.run(0..self.cloud.len())
    }

    /// The points between two elevations.
    pub fn between(&self, low: f64, high: f64) -> impl Iterator<Item = Point2> {
        let first = |z: f64| {
            let z = (z - self.up) as f32;
            self.cloud.points.partition_point(|p| p[2] < z)
        };
        let (from, to) = (first(low), first(high));
        self.run(from..to.max(from)).map(|(p, ..)| p)
    }

    /// The nearest of those to a place, if one is within reach.
    pub fn nearest(&self, at: Point2, reach: f64, low: f64, high: f64) -> Option<Point2> {
        let off = |p: &Point2| (p.x - at.x).powi(2) + (p.y - at.y).powi(2);
        let found = self
            .between(low, high)
            .min_by(|a, b| off(a).total_cmp(&off(b)));
        found.filter(|p| off(p) <= reach * reach)
    }
}

/// Endings of the files that scans come in.
pub const CLOUD_FILES: [&str; 8] = ["e57", "las", "laz", "ply", "xyz", "pts", "txt", "csv"];

/// Whether a linked file is a scan, going by its name.
pub fn is_cloud(path: &str) -> bool {
    let ending = path.rsplit_once('.').map(|(_, e)| e);
    ending.is_some_and(|e| CLOUD_FILES.iter().any(|f| e.eq_ignore_ascii_case(f)))
}
