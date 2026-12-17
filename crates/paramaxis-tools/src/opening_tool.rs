//! The door and window tools.

use paramaxis_core::{
    BuiltIn, Category, Document, ElementId, OpeningPlacement, Point2, Result, Transaction, Value,
    WallShape,
};

use crate::plan::{PlanWall, pick_wall};
use crate::snap::length_increment;
use crate::wall_tool::Pointer;

#[derive(Debug, Clone, PartialEq)]
pub struct OpeningSettings {
    pub type_id: ElementId,
    /// Height above the level.
    pub sill: f64,
}

/// Sets doors or windows into walls, one click each.
#[derive(Debug)]
pub struct OpeningTool {
    pub category: Category,
    pub settings: OpeningSettings,
    hinge_far: bool,
    placement: Option<OpeningPlacement>,
    preview: Option<WallShape>,
}

impl OpeningTool {
    pub fn new(category: Category, settings: OpeningSettings) -> Self {
        Self {
            category,
            settings,
            hinge_far: false,
            placement: None,
            preview: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.category {
            Category::Doors => {
                "Click a wall to place a door. Point to the side it opens to, and press Space to change its hinge."
            }
            _ => "Click a wall to place a window.",
        }
    }

    /// The wall as it would be, with the new opening last.
    pub fn preview(&self) -> Option<&WallShape> {
        self.preview.as_ref()
    }

    /// Distances from the ends of the wall to the edges of the opening.
    pub fn clearances(&self) -> Option<[(Point2, f64); 2]> {
        let shape = self.preview.as_ref()?;
        let opening = shape.openings().last()?;
        let line = shape.geometry.location_line;
        let length = line.length();
        Some([
            (line.at(opening.from / 2.0), opening.from),
            (line.at((opening.to + length) / 2.0), length - opening.to),
        ])
    }

    pub fn flip(&mut self) {
        self.hinge_far = !self.hinge_far;
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        self.placement = self.plan(doc, level, walls, pointer);
        self.preview = None;
        if let Some(placement) = &self.placement {
            let mut t = doc.begin("Preview");
            if t.place_opening(placement).is_ok() {
                self.preview = t.wall_shape(placement.host).ok();
            }
        }
    }

    /// Where a click would put it, kept within the wall and on round numbers.
    fn plan(
        &self,
        doc: &Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Option<OpeningPlacement> {
        let host = pick_wall(walls, pointer.at, pointer.reach * 1.5)?;
        let wall = walls.iter().find(|w| w.id == host)?;
        let wall = &as_whole(doc, wall)?;
        let host = wall.id;
        let width = doc.parameter(self.settings.type_id, BuiltIn::Width).ok()?;
        let Some(Value::Length(width)) = width.value else {
            return None;
        };
        let line = wall.location_line;
        let (length, half) = (line.length(), width / 2.0);
        if length < width {
            return None;
        }
        let at = line.distance_along(pointer.at);
        let middle = length / 2.0;
        let along = if (at - middle).abs() <= pointer.reach / 2.0 {
            middle
        } else {
            // Round the gap to whichever end is nearer, as that is the one people set out from.
            let step = length_increment(pointer.reach);
            let round = |v: f64| (v / step).round() * step;
            if at < middle {
                round(at - half) + half
            } else {
                length - (round(length - at - half) + half)
            }
        };
        // Openings swing towards the side the pointer is on.
        let exterior = line.left_of(wall.faces[0].start);
        let opens_out = line.left_of(pointer.at) * exterior > 0.0;
        Some(OpeningPlacement {
            type_id: self.settings.type_id,
            host,
            level,
            along: along.clamp(half, length - half),
            sill: self.settings.sill,
            opens_out,
            hinge_far: self.hinge_far,
        })
    }

    /// Places the opening. `None` if there is no wall to put it in.
    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        self.pointer(doc, level, walls, pointer);
        let Some(placement) = self.placement.take() else {
            return Ok(None);
        };
        self.preview = None;
        let name = match self.category {
            Category::Doors => "Door",
            _ => "Window",
        };
        doc.transact(name, |t| t.place_opening(&placement))
            .map(Some)
    }
}

/// Cuts plain rectangular openings, with a click at each side.
#[derive(Debug)]
pub struct HoleTool {
    pub settings: HoleSettings,
    /// The wall, and how far along it the first side is.
    from: Option<(ElementId, f64)>,
    to: f64,
    typed: String,
    preview: Option<WallShape>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoleSettings {
    /// Height above the level.
    pub sill: f64,
    pub height: f64,
}

impl Default for HoleSettings {
    fn default() -> Self {
        Self {
            sill: 0.0,
            height: 2100.0,
        }
    }
}

/// A plain opening about to be made.
struct Hole {
    host: ElementId,
    along: f64,
    width: f64,
}

impl HoleTool {
    pub fn new(settings: HoleSettings) -> Self {
        Self {
            settings,
            from: None,
            to: 0.0,
            typed: String::new(),
            preview: None,
        }
    }

    pub fn prompt(&self) -> &'static str {
        match self.from {
            None => "Click a wall at one side of the opening.",
            Some(_) => "Click the other side, or type a width.",
        }
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The wall as it would be, with the new opening last.
    pub fn preview(&self) -> Option<&WallShape> {
        self.preview.as_ref()
    }

    pub fn is_drawing(&self) -> bool {
        self.from.is_some()
    }

    pub fn pointer(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) {
        if let Some((host, _)) = self.from
            && let Some(wall) = whole_of(doc, walls, host)
        {
            self.to = place_along(&wall, pointer);
        }
        self.refresh(doc, level);
    }

    /// Brings the preview up to date with what has been clicked and typed.
    pub fn refresh(&mut self, doc: &mut Document, level: ElementId) {
        self.preview = None;
        if let Some(hole) = self.hole(doc) {
            let mut t = doc.begin("Preview");
            if cut(&mut t, level, &hole, self.settings).is_ok() {
                self.preview = t.wall_shape(hole.host).ok();
            }
        }
    }

    fn hole(&self, doc: &Document) -> Option<Hole> {
        let (host, from) = self.from?;
        let length = doc.wall_geometry(host).ok()?.location_line.length();
        let mut to = self.to;
        if let Some(width) = crate::wall_tool::parse_length(&self.typed) {
            to = if to < from {
                from - width
            } else {
                from + width
            };
        }
        let to = to.clamp(0.0, length);
        Some(Hole {
            host,
            along: (from + to) / 2.0,
            width: (to - from).abs(),
        })
    }

    /// Returns the new opening once both sides are set.
    pub fn click(
        &mut self,
        doc: &mut Document,
        level: ElementId,
        walls: &[PlanWall],
        pointer: Pointer,
    ) -> Result<Option<ElementId>> {
        if self.from.is_none() {
            let host = pick_wall(walls, pointer.at, pointer.reach * 1.5);
            let wall = walls.iter().find(|w| Some(w.id) == host);
            if let Some(wall) = wall.and_then(|w| as_whole(doc, w)) {
                self.to = place_along(&wall, pointer);
                self.from = Some((wall.id, self.to));
            }
            return Ok(None);
        }
        self.pointer(doc, level, walls, pointer);
        self.place(doc, level)
    }

    fn place(&mut self, doc: &mut Document, level: ElementId) -> Result<Option<ElementId>> {
        let Some(hole) = self.hole(doc).filter(|h| h.width >= 1.0) else {
            return Ok(None);
        };
        let settings = self.settings;
        let made = doc.transact("Wall Opening", |t| cut(t, level, &hole, settings))?;
        self.escape();
        Ok(Some(made))
    }

    pub fn enter(&mut self, doc: &mut Document, level: ElementId) -> Result<Option<ElementId>> {
        if self.typed.is_empty() {
            return Ok(None);
        }
        self.place(doc, level)
    }

    pub fn type_char(&mut self, c: char) -> bool {
        let unit = c == 'm' && !self.typed.is_empty();
        let used = self.from.is_some() && (c.is_ascii_digit() || c == '.' || unit);
        if used {
            self.typed.push(c);
        }
        used
    }

    pub fn backspace(&mut self) {
        self.typed.pop();
    }

    /// Forgets the first side. Returns false if there was none.
    pub fn escape(&mut self) -> bool {
        self.typed.clear();
        self.preview = None;
        self.from.take().is_some()
    }
}

fn cut(
    t: &mut Transaction<'_>,
    level: ElementId,
    hole: &Hole,
    settings: HoleSettings,
) -> Result<ElementId> {
    let size = [hole.width, settings.height];
    t.create_wall_opening(hole.host, level, hole.along, settings.sill, size)
}

/// How far along a wall the pointer is, a round distance from the nearer end.
fn place_along(wall: &PlanWall, pointer: Pointer) -> f64 {
    let length = wall.location_line.length();
    let at = wall.location_line.distance_along(pointer.at);
    let step = length_increment(pointer.reach);
    let round = |v: f64| (v / step).round() * step;
    let along = if at < length / 2.0 {
        round(at)
    } else {
        length - round(length - at)
    };
    along.clamp(0.0, length)
}

/// A wall that is drawn as one of its parts, as the whole of it: what goes
/// in it goes in the wall, which the parts then follow.
fn as_whole(doc: &Document, drawn: &PlanWall) -> Option<PlanWall> {
    let Ok(host) = doc.host_of_part(drawn.id) else {
        return Some(drawn.clone());
    };
    let g = doc.wall_geometry(host).ok()?;
    Some(PlanWall {
        id: host,
        location_line: g.location_line,
        faces: [g.exterior_face, g.interior_face],
        ..drawn.clone()
    })
}

/// A wall as a whole, whether it is drawn as itself or as its parts.
fn whole_of(doc: &Document, walls: &[PlanWall], id: ElementId) -> Option<PlanWall> {
    let drawn = walls.iter().find(|w| w.id == id);
    let drawn = drawn.or_else(|| walls.iter().find(|w| doc.host_of_part(w.id) == Ok(id)));
    as_whole(doc, drawn?)
}
