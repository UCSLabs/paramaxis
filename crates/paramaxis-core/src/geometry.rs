//! Plan geometry. Coordinates are in millimetres.

use serde::{Deserialize, Serialize};

/// Shortest wall, in plan or in height, that the model accepts.
pub(crate) const MIN_SIZE: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub(crate) fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// A directed straight segment in plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Line2 {
    pub start: Point2,
    pub end: Point2,
}

impl Line2 {
    pub const fn new(start: Point2, end: Point2) -> Self {
        Self { start, end }
    }

    pub fn length(self) -> f64 {
        (self.end.x - self.start.x).hypot(self.end.y - self.start.y)
    }

    /// The parallel line `distance` to the left of the direction of travel.
    /// The line must not be degenerate.
    pub(crate) fn offset_left(self, distance: f64) -> Self {
        let length = self.length();
        let dx = -(self.end.y - self.start.y) / length * distance;
        let dy = (self.end.x - self.start.x) / length * distance;
        let shift = |p: Point2| Point2::new(p.x + dx, p.y + dy);
        Self::new(shift(self.start), shift(self.end))
    }
}
