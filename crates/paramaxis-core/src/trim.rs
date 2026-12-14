//! Mouldings along the faces of walls, and grooves cut into them.

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::edging::{EdgeProfile, mitre};
use crate::stair::prism;
use crate::structure::{Structural, StructuralType};
use crate::transaction::Transaction;
use crate::{
    BuiltIn, Category, Coat, Color, ComponentShape, Document, ElementId, Error, Line2, Point2,
    Prism, Result, Texture, Value, WallShape,
};

/// How walls look with no material.
const PLAIN: Color = Color {
    r: 214,
    g: 211,
    b: 203,
};

/// A groove has nothing in it, so its back is faced with this much to pick it by.
const FACING: f64 = 0.5;

/// How much of a wall there always is behind a groove.
pub(crate) const LEFT: f64 = 5.0;

/// How far apart walls that meet can have the ends of their location lines.
const NEARBY: f64 = 2_000.0;

/// Something that runs the whole length of one face of a wall.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Trim {
    pub wall: ElementId,
    pub interior: bool,
    /// Its underside, above the foot of the wall.
    pub up: f64,
    /// How far it stands off the face.
    pub out: f64,
}

/// What a reveal takes out of its wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Groove {
    pub interior: bool,
    pub depth: f64,
    /// Above the foot of the wall.
    pub low: f64,
    pub high: f64,
}

/// One end of a wall's face: where it is, and which way is out.
struct Corner {
    at: Point2,
    out: (f64, f64),
}

fn length(line: Line2) -> f64 {
    line.length()
}

/// A wall's face towards one side, as straight lines between distances along
/// its location line, broken where an opening is in the way.
fn runs(wall: &WallShape, interior: bool, [low, high]: [f64; 2]) -> Vec<Line2> {
    let side = usize::from(interior);
    let whole = [wall.exterior_face(), wall.interior_face()][side];
    let end = wall.geometry.location_line.length();
    let mut gaps: Vec<[f64; 2]> = wall
        .openings()
        .iter()
        .filter(|o| o.bottom < high - 0.01 && o.top > low + 0.01)
        .map(|o| [o.from, o.to])
        .collect();
    gaps.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut spans = vec![];
    let mut from = 0.0;
    for [a, b] in gaps {
        if a > from {
            spans.push([from, a]);
        }
        from = f64::max(from, b);
    }
    if from < end {
        spans.push([from, end]);
    }
    let facets = wall.facets();
    let place = |along: f64| match along {
        x if x <= 0.0 => whole.start,
        x if x >= end => whole.end,
        x => wall.across(x)[side],
    };
    let lines = spans.into_iter().flat_map(|[a, b]| {
        let mut at = vec![a];
        at.extend(facets.iter().copied().filter(|f| *f > a && *f < b));
        at.push(b);
        let lines = at.windows(2).map(|w| Line2::new(place(w[0]), place(w[1])));
        lines.collect::<Vec<_>>()
    });
    lines.filter(|l| length(*l) > 0.1).collect()
}

/// Away from the wall, beside a part of its face.
fn outwards(wall: &WallShape, interior: bool, line: Line2) -> (f64, f64) {
    let (dx, dy) = line.direction_at(0.0);
    let (a, b) = (wall.exterior_face().start, wall.interior_face().start);
    let exterior = match wall.geometry.location_line.is_arc() {
        // By the faces themselves, as they turn.
        true => {
            let g = &wall.geometry;
            let (a, b) = (g.exterior_face.start, g.interior_face.start);
            let (x, y) = g.location_line.direction_at(0.0);
            (a.x - b.x) * -y + (a.y - b.y) * x > 0.0
        }
        false => (a.x - b.x) * -dy + (a.y - b.y) * dx > 0.0,
    };
    match exterior != interior {
        true => (-dy, dx),
        false => (dy, -dx),
    }
}

impl Document {
    pub(crate) fn trim(&self, id: ElementId) -> Result<&Trim> {
        match self.structural(id) {
            Ok(Structural::Trim(trim)) => Ok(trim),
            _ => Err(wrong_kind(id, "wall sweep or reveal")),
        }
    }

    /// The wall that a sweep or reveal is on, and whether it is on the interior.
    pub fn trimmed_wall(&self, id: ElementId) -> Option<(ElementId, bool)> {
        self.trim(id).ok().map(|t| (t.wall, t.interior))
    }

    fn trim_profile(&self, id: ElementId) -> Option<(EdgeProfile, Color)> {
        match self.structural_type(self.type_of(id).ok()?)? {
            StructuralType::Edge { profile, stuff } => Some((profile, stuff.color())),
            _ => None,
        }
    }

    /// What a reveal takes out, and of which wall.
    pub(crate) fn wall_groove(&self, id: ElementId) -> Option<(ElementId, Groove)> {
        let trim = self.trim(id).ok()?;
        let (EdgeProfile::Groove { width, height }, _) = self.trim_profile(id)? else {
            return None;
        };
        let groove = Groove {
            interior: trim.interior,
            depth: width,
            low: trim.up,
            high: trim.up + height,
        };
        Some((trim.wall, groove))
    }

    /// Whether the ends of two walls are close enough for them to meet.
    pub(crate) fn walls_may_meet(&self, a: ElementId, b: ElementId) -> bool {
        let ends = |id| {
            let line = self.wall(id).ok()?.line;
            Some([line.start, line.end])
        };
        let Some((a, b)) = ends(a).zip(ends(b)) else {
            return false;
        };
        let near = |p: &Point2, q: &Point2| (p.x - q.x).hypot(p.y - q.y) < NEARBY;
        a.iter().any(|p| b.iter().any(|q| near(p, q)))
    }

    /// Every sweep and reveal, with its wall.
    pub(crate) fn trims(&self) -> impl Iterator<Item = (ElementId, &Trim)> {
        let all = self.supported();
        all.filter_map(|(id, _)| Some((id, self.trim(id).ok()?)))
    }

    /// A sweep or reveal as built, given the walls.
    pub(crate) fn trim_shape(
        &self,
        id: ElementId,
        walls: &dyn Fn(ElementId) -> Option<WallShape>,
    ) -> Option<ComponentShape> {
        let trim = self.trim(id).ok()?;
        let (profile, color) = self.trim_profile(id)?;
        let wall = walls(trim.wall).filter(|w| w.curtain.is_none() && !w.is_leaning())?;
        let tall = profile.height();
        let low = wall.geometry.base_elevation + trim.up;
        if low >= wall.highest() - 0.01 {
            return None;
        }
        let (strips, coat) = match profile {
            EdgeProfile::Groove { width, height } => {
                let coat = wall.coats[usize::from(trim.interior)];
                let coat = coat.unwrap_or(Coat {
                    color: PLAIN,
                    texture: Texture::Plain,
                    hatch: crate::Hatch::None,
                    face: crate::Hatch::None,
                });
                (vec![[-width, FACING - width, 0.0, height]], coat)
            }
            _ => {
                let up = |[a, b, c, d]: [f64; 4]| [a + trim.out, b + trim.out, c + tall, d + tall];
                let coat = Coat {
                    color,
                    texture: prism(vec![], 0.0, 0.0, color).texture,
                    hatch: crate::Hatch::None,
                    face: crate::Hatch::None,
                };
                (profile.strips().into_iter().map(up).collect(), coat)
            }
        };
        let lines = runs(&wall, trim.interior, [low, low + tall]);
        let ways: Vec<_> = lines
            .iter()
            .map(|l| outwards(&wall, trim.interior, *l))
            .collect();
        let corners = self.corners_met(id, trim, walls);
        let meeting = |p: Point2, own: usize| {
            let here = |q: Point2| (p.x - q.x).hypot(p.y - q.y) < 0.5;
            let mut beside = (0..lines.len())
                .filter(|i| *i != own && (here(lines[*i].start) || here(lines[*i].end)));
            let next = beside.next().map(|i| ways[i]);
            next.or_else(|| corners.iter().find(|c| here(c.at)).map(|c| c.out))
        };
        let is_groove = matches!(profile, EdgeProfile::Groove { .. });
        let mut prisms = vec![];
        for (i, line) in lines.iter().enumerate() {
            let own = ways[i];
            let first = mitre(own, meeting(line.start, i));
            let last = mitre(own, meeting(line.end, i));
            let (dx, dy) = line.direction_at(0.0);
            let place =
                |p: Point2, by: (f64, f64), d: f64| Point2::new(p.x + by.0 * d, p.y + by.1 * d);
            for [inner, outer, from, to] in &strips {
                let mut outline = vec![
                    place(line.start, first, *outer),
                    place(line.end, last, *outer),
                    place(line.end, last, *inner),
                    place(line.start, first, *inner),
                ];
                let long = |a: Point2, b: Point2| (b.x - a.x) * dx + (b.y - a.y) * dy > 0.1;
                if !long(outline[0], outline[1]) || !long(outline[3], outline[2]) {
                    continue;
                }
                if crate::slab::signed_area(&outline) < 0.0 {
                    outline.reverse();
                }
                prisms.push(Prism {
                    texture: coat.texture,
                    in_plan: !is_groove,
                    ..prism(outline, low + from, low + to, coat.color)
                });
            }
        }
        let position = lines.first()?.start;
        (!prisms.is_empty()).then(|| ComponentShape {
            id,
            category: self.category(id).unwrap_or(Category::WallSweeps),
            position,
            prisms,
            symbol: vec![],
            strokes: vec![],
            lines: vec![],
            cloud: None,
        })
    }

    /// Where others just like one start and end, on the walls beside its own.
    fn corners_met(
        &self,
        id: ElementId,
        own: &Trim,
        walls: &dyn Fn(ElementId) -> Option<WallShape>,
    ) -> Vec<Corner> {
        let height = |t: &Trim| Some(self.wall_geometry(t.wall).ok()?.base_elevation + t.up);
        let kind = self.type_of(id);
        let others = self.trims().filter(|(other, t)| {
            *other != id
                && t.wall != own.wall
                && t.out == own.out
                && self.type_of(*other) == kind
                && self.walls_may_meet(t.wall, own.wall)
                && height(t)
                    .zip(height(own))
                    .is_some_and(|(a, b)| (a - b).abs() < 0.5)
        });
        let mut corners = vec![];
        for (_, other) in others {
            let Some(wall) = walls(other.wall) else {
                continue;
            };
            let lines = runs(&wall, other.interior, [f64::INFINITY; 2]);
            let ends = [(lines.first(), true), (lines.last(), false)];
            for (line, starts) in ends {
                if let Some(line) = line {
                    corners.push(Corner {
                        at: if starts { line.start } else { line.end },
                        out: outwards(&wall, other.interior, *line),
                    });
                }
            }
        }
        corners
    }

    /// Volume and length.
    pub(crate) fn trim_size(&self, id: ElementId) -> Result<(f64, f64)> {
        let odd = || wrong_kind(id, "wall sweep or reveal");
        let trim = self.trim(id)?;
        let (profile, _) = self.trim_profile(id).ok_or_else(odd)?;
        let wall = self.wall_shape(trim.wall)?;
        let low = wall.geometry.base_elevation + trim.up;
        let lines = runs(&wall, trim.interior, [low, low + profile.height()]);
        let long: f64 = lines.iter().map(|l| l.length()).sum();
        let volume = match profile {
            EdgeProfile::Groove { width, height } => long * width * height,
            _ => {
                let shape = self.structural_shape(id);
                let prisms = shape.iter().flat_map(|s| &s.prisms);
                prisms
                    .map(|p| crate::slab::signed_area(&p.outline).abs() * (p.high - p.low))
                    .sum()
            }
        };
        Ok((volume, long))
    }
}

impl Transaction<'_> {
    /// Runs a sweep or a reveal along one face of a wall, with its underside so
    /// far above the wall's foot.
    pub fn create_wall_trim(
        &mut self,
        type_id: ElementId,
        wall: ElementId,
        interior: bool,
        up: f64,
    ) -> Result<ElementId> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        let category = self.category(type_id)?;
        if !matches!(category, Category::WallSweeps | Category::WallReveals) {
            return Err(wrong_kind(type_id, "type of wall sweep or reveal"));
        }
        let shape = self.wall_shape(wall)?;
        if shape.curtain.is_some() || shape.is_leaning() {
            return invalid("curtain walls and walls that lean cannot have sweeps or reveals");
        }
        if let Some(StructuralType::Edge {
            profile: EdgeProfile::Groove { width, .. },
            ..
        }) = self.structural_type(type_id)
            && width > shape.geometry.width - LEFT
        {
            return invalid("a reveal has to leave some of the wall behind it");
        }
        let trim = Trim {
            wall,
            interior,
            up,
            out: 0.0,
        };
        let id = self.add_structural(type_id, category, Structural::Trim(trim))?;
        match self.structural_shape(id) {
            Some(_) => Ok(id),
            None => invalid("there is no wall there for it to go along"),
        }
    }

    /// Puts a sweep or reveal on the other face of its wall, or back.
    pub fn set_trim_side(&mut self, id: ElementId, interior: bool) -> Result<()> {
        self.set_parameter(id, BuiltIn::OnInterior, Value::YesNo(interior))
    }
}
