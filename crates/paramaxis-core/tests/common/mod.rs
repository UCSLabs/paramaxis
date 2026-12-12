#![allow(dead_code)] // each test binary uses a different subset

use paramaxis_core::*;

/// A document with levels L1 at 0 and L2 at 3000.
pub struct Project {
    pub doc: Document,
    pub l1: ElementId,
    pub l2: ElementId,
}

pub fn project() -> Project {
    let mut doc = Document::new();
    let (l1, l2) = doc
        .transact("Levels", |t| {
            Ok((t.create_level(None, 0.0)?, t.create_level(None, 3000.0)?))
        })
        .unwrap();
    Project { doc, l1, l2 }
}

pub fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> Line2 {
    Line2::new(Point2::new(x1, y1), Point2::new(x2, y2))
}

impl Project {
    /// A 5 m wall along the x axis, so its exterior faces +y.
    pub fn placement(&self, extent: WallExtent) -> WallPlacement {
        WallPlacement::new(
            self.doc.default_wall_type(),
            self.l1,
            line(0.0, 0.0, 5000.0, 0.0),
            extent,
        )
    }

    pub fn wall(&mut self, placement: &WallPlacement) -> ElementId {
        self.doc
            .transact("Wall - Line", |t| t.create_wall(placement))
            .unwrap()
    }

    pub fn wall_to_l2(&mut self) -> ElementId {
        self.wall(&self.placement(WallExtent::UpToLevel(self.l2)))
    }

    /// Base and top elevation of a wall.
    pub fn extent(&self, wall: ElementId) -> (f64, f64) {
        let g = self.doc.wall_geometry(wall).unwrap();
        (g.base_elevation, g.top_elevation)
    }

    pub fn value(&self, id: ElementId, p: impl Into<ParameterId>) -> Value {
        self.doc.parameter(id, p).unwrap().value.unwrap()
    }

    pub fn set(&mut self, id: ElementId, p: impl Into<ParameterId>, value: Value) -> Result<()> {
        self.doc.transact("Edit", |t| t.set_parameter(id, p, value))
    }
}
