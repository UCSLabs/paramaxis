//! Walls that lean. They are built from solids whose tops are to one side of
//! their bottoms.

use crate::stair::prism;
use crate::{
    Category, Coat, Color, ComponentShape, ElementId, Inside, Loop, Point2, Prism, Texture,
    WallOpening, WallShape,
};

/// As walls are drawn in 3D.
pub(crate) const BODY: Color = Color {
    r: 214,
    g: 211,
    b: 203,
};
const LEAF: Color = Color {
    r: 184,
    g: 135,
    b: 92,
};

pub(crate) type Vector = (f64, f64);

/// How a corner moves for each millimetre of height, so that it stays on the
/// faces of two walls that lean by some amounts towards their normals.
pub(crate) fn corner([(n, t), (m, u)]: [(Vector, f64); 2]) -> Vector {
    let cross = n.0 * m.1 - n.1 * m.0;
    if cross.abs() < 0.05 {
        // As good as in line, where each can only follow itself.
        return (n.0 * t, n.1 * t);
    }
    ((t * m.1 - u * n.1) / cross, (u * n.0 - t * m.0) / cross)
}

fn moved(points: &[Point2], leans: &[Vector], by: f64) -> Loop {
    let points = points.iter().zip(leans);
    points
        .map(|(p, l)| Point2::new(p.x + l.0 * by, p.y + l.1 * by))
        .collect()
}

/// A solid between two heights above the foot of what leans.
fn leaning(outline: &[Point2], leans: &[Vector], from: f64, to: f64, color: Color) -> Prism {
    Prism {
        top: Some(moved(outline, leans, to)),
        in_plan: false,
        ..prism(moved(outline, leans, from), from, to, color)
    }
}

impl WallShape {
    /// Whether it is drawn from parts of its own, rather than as an upright body.
    pub fn is_in_parts(&self) -> bool {
        self.curtain.is_some() || self.is_leaning() || self.is_divided()
    }

    /// Whether it leans, or is upright but has to follow a wall that does.
    pub fn is_leaning(&self) -> bool {
        let follows = self.leans != [(0.0, 0.0); 2];
        let plain = !self.has_sloping_top() && !self.geometry.location_line.is_arc();
        self.curtain.is_none() && (self.slant != 0.0 || follows && plain)
    }

    /// The solids that it is made of, if it leans.
    pub fn solids(&self, id: ElementId) -> Option<ComponentShape> {
        self.is_leaning().then(|| slanted(id, self))
    }

    /// How far its faces have moved sideways at an elevation.
    pub fn lean_at(&self, elevation: f64) -> Vector {
        let up = elevation - self.geometry.base_elevation;
        let (x, y) = self.normal();
        (x * self.slant * up, y * self.slant * up)
    }

    /// Towards the exterior.
    pub(crate) fn normal(&self) -> Vector {
        let g = &self.geometry;
        let (a, b) = (g.interior_face.start, g.exterior_face.start);
        let (x, y) = (b.x - a.x, b.y - a.y);
        let length = x.hypot(y).max(1e-9);
        (x / length, y / length)
    }

    /// How each corner of a piece leans, for a wall divided into so many.
    pub(crate) fn leans(&self, i: usize, count: usize, corners: [usize; 2]) -> Vec<Vector> {
        let (x, y) = self.normal();
        let middle = (x * self.slant, y * self.slant);
        let near = if i == 0 { self.leans[0] } else { middle };
        let far = if i + 1 == count {
            self.leans[1]
        } else {
            middle
        };
        // The outline starts at the exterior of the near end, then goes round
        // the far end and back.
        let mut leans = vec![near];
        leans.extend(vec![far; corners[1]]);
        leans.extend(vec![near; corners[0] - 1]);
        leans
    }
}

/// A solid the usual way round, at its real elevation.
fn anticlockwise(p: Prism, base: f64) -> Prism {
    let backwards = crate::slab::signed_area(&p.outline) < 0.0;
    let turn = |mut l: Loop| {
        if backwards {
            l.reverse();
        }
        l
    };
    Prism {
        outline: turn(p.outline),
        top: p.top.map(turn),
        low: p.low + base,
        high: p.high + base,
        ..p
    }
}

/// The leaf or the glass of a door or window in a leaning wall, if its family
/// has no parts of its own.
pub(crate) fn filling(wall: &WallShape, o: &WallOpening) -> Option<ComponentShape> {
    let design = o.design.filter(|_| !o.has_parts)?;
    let base = wall.geometry.base_elevation;
    let lean = wall.lean_at(base + 1.0);
    let ends = [o.from, o.to].map(|x| wall.across(x));
    let at =
        |[a, b]: [Point2; 2], t: f64| Point2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
    let outline = [
        at(ends[0], 0.4),
        at(ends[1], 0.4),
        at(ends[1], 0.6),
        at(ends[0], 0.6),
    ];
    let color = match design.category() {
        Category::Doors => LEAF,
        _ => Color::GLASS,
    };
    let (low, high) = (o.bottom - base, o.top - base);
    let mut leaf = leaning(&outline, &[lean; 4], low, high, color);
    leaf.texture = match design.category() {
        Category::Doors => Texture::Timber,
        _ => Texture::Glass,
    };
    let coat = match design.category() {
        Category::Doors => o.coats[1],
        _ => o.coats[2],
    };
    if let Some(coat) = coat {
        coat.put_on(&mut leaf);
    }
    Some(ComponentShape {
        id: o.id,
        category: o.category,
        position: outline[0],
        prisms: vec![anticlockwise(leaf, base)],
        symbol: vec![],
        strokes: vec![],
        lines: vec![],
        cloud: None,
    })
}

/// Everything that a leaning wall is made of.
pub(crate) fn slanted(id: ElementId, wall: &WallShape) -> ComponentShape {
    let base = wall.geometry.base_elevation;
    let pieces = wall.pieces();
    let count = pieces.len();
    let mut prisms = vec![];
    let plain = Coat {
        color: BODY,
        texture: Texture::Plaster,
        hatch: crate::Hatch::None,
        face: crate::Hatch::None,
    };
    let [coat, inner] = wall.coats.map(|c| c.unwrap_or(plain));
    let (x, y) = wall.normal();
    let inside = (coat != inner).then_some(Inside {
        way: (-x, -y),
        color: inner.color,
        texture: inner.texture,
    });
    for (i, piece) in pieces.iter().enumerate() {
        let outline = piece.outline();
        let leans = wall.leans(i, count, [piece.near.len(), piece.far.len()]);
        for (low, high) in &piece.solid {
            let (low, high) = (low - base, high - base);
            prisms.push(anticlockwise(
                leaning(&outline, &leans, low, high, coat.color),
                base,
            ));
        }
    }
    for prism in &mut prisms {
        prism.texture = coat.texture;
        prism.inside = inside;
    }
    ComponentShape {
        id,
        category: Category::Walls,
        position: wall.geometry.location_line.start,
        prisms,
        symbol: vec![],
        strokes: vec![],
        lines: vec![],
        cloud: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_stay_on_both_faces() {
        let (n, m) = ((0.0, 1.0), (0.6, 0.8));
        let (x, y) = corner([(n, 0.2), (m, -0.1)]);
        assert!((x * n.0 + y * n.1 - 0.2).abs() < 1e-12);
        assert!((x * m.0 + y * m.1 + 0.1).abs() < 1e-12);
        assert_eq!(corner([(n, 0.2), (n, 0.5)]), (0.0, 0.2));
    }
}
