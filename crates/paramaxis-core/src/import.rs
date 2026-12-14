//! Drawings brought in from other programs, to work over in plans.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::document::wrong_kind;
use crate::geometry::MAX_BULGE;
use crate::model::Shape;
use crate::transaction::{check_name, check_points};
use crate::{Category, Color, Document, ElementId, Error, Line2, Point2, Result, Transaction};

/// Line work and writing, in millimetres from wherever it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedDrawing {
    /// Usually that of the file it came from.
    pub name: String,
    pub layers: Vec<String>,
    pub paths: Vec<ImportedPath>,
    pub texts: Vec<ImportedText>,
    /// Under the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<ImportedFill>,
    /// Over the fills and under the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<ImportedPicture>,
    /// What was taken off every place in it, if the file had it far from its
    /// own origin.
    #[serde(default = "nowhere", skip_serializing_if = "is_nowhere")]
    pub origin: Point2,
}

fn nowhere() -> Point2 {
    Point2::new(0.0, 0.0)
}

fn is_nowhere(p: &Point2) -> bool {
    *p == nowhere()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedPath {
    /// Which of the layers it is on.
    pub layer: usize,
    pub color: Color,
    pub points: Vec<Point2>,
    /// How each length curves, as [`Line2::bulge`]. Empty if all are straight.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bulges: Vec<f64>,
    /// Of its pen on paper, if the file says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
}

/// Somewhere filled with one colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedFill {
    pub layer: usize,
    pub color: Color,
    /// Loops inside others are holes.
    pub loops: Vec<Vec<Point2>>,
}

/// A picture from a file beside the drawing's own.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedPicture {
    pub layer: usize,
    /// Of its file.
    pub name: String,
    /// Its bottom left corner.
    pub corner: Point2,
    /// From there to its bottom right corner, and to its top left one.
    pub across: Point2,
    pub up: Point2,
    /// A whole PNG or JPEG file. Shared, as it never changes and may be large.
    #[serde(with = "as_text")]
    pub file: Arc<[u8]>,
    /// Which part of it shows, if not all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip: Option<PictureClip>,
}

/// Part of a picture, by shares of the way across it and up it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PictureClip {
    pub outline: Vec<Point2>,
    /// Whether it is what is outside that which shows.
    pub is_hole: bool,
}

impl PictureClip {
    /// Whether a place on the picture shows.
    pub fn shows(&self, at: Point2) -> bool {
        crate::slab::is_inside(&self.outline, at) != self.is_hole
    }
}

/// The most that the file of a picture may be.
pub const PICTURE_BYTES: usize = 8 << 20;

impl ImportedPicture {
    pub fn corners(&self) -> [Point2; 4] {
        let Self {
            corner: c,
            across: a,
            up: u,
            ..
        } = *self;
        [
            c,
            Point2::new(c.x + a.x, c.y + a.y),
            Point2::new(c.x + a.x + u.x, c.y + a.y + u.y),
            Point2::new(c.x + u.x, c.y + u.y),
        ]
    }
}

impl std::fmt::Debug for ImportedPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bytes = self.file.len();
        write!(f, "{:?} at {:?}, {bytes} bytes", self.name, self.corners())
    }
}

/// Bytes as letters and digits, which take far less room than a list of numbers.
mod as_text {
    use std::sync::Arc;

    use base64::Engine;
    use base64::prelude::BASE64_STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &Arc<[u8]>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&BASE64_STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<[u8]>, D::Error> {
        let text = String::deserialize(from)?;
        let bytes = BASE64_STANDARD.decode(text);
        bytes.map(Arc::from).map_err(serde::de::Error::custom)
    }
}

impl ImportedPath {
    pub fn lines(&self) -> impl Iterator<Item = Line2> {
        let pairs = self.points.windows(2).enumerate();
        pairs.map(|(i, ends)| {
            let bulge = self.bulges.get(i).copied().unwrap_or(0.0);
            Line2::arc(ends[0], ends[1], bulge)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedText {
    pub layer: usize,
    pub color: Color,
    /// The left end of its baseline.
    pub at: Point2,
    /// Of its capitals.
    pub height: f64,
    /// Anticlockwise, in radians.
    pub angle: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Import {
    pub level: ElementId,
    pub position: Point2,
    pub rotation: f64,
    pub mirrored: bool,
    /// Shared, as it never changes and may be large.
    pub drawing: Arc<ImportedDrawing>,
    /// The file that it is read from again, if it is linked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Names of layers that are not shown.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden: BTreeSet<String>,
}

/// An imported drawing where it is on a level.
#[derive(Debug, Clone)]
pub struct PlacedDrawing {
    pub id: ElementId,
    pub drawing: Arc<ImportedDrawing>,
    pub position: Point2,
    pub rotation: f64,
    pub mirrored: bool,
    /// Whether each of its layers is hidden.
    pub hidden: Vec<bool>,
}

impl PlacedDrawing {
    /// The paths that are on layers that show.
    pub fn paths(&self) -> impl Iterator<Item = &ImportedPath> {
        let paths = self.drawing.paths.iter();
        paths.filter(|p| !self.hidden[p.layer])
    }

    pub fn texts(&self) -> impl Iterator<Item = &ImportedText> {
        let texts = self.drawing.texts.iter();
        texts.filter(|t| !self.hidden[t.layer])
    }

    pub fn fills(&self) -> impl Iterator<Item = &ImportedFill> {
        let fills = self.drawing.fills.iter();
        fills.filter(|f| !self.hidden[f.layer])
    }

    fn new(id: ElementId, import: &Import) -> Self {
        Self {
            id,
            drawing: import.drawing.clone(),
            position: import.position,
            rotation: import.rotation,
            mirrored: import.mirrored,
            hidden: {
                let layers = import.drawing.layers.iter();
                layers.map(|l| import.hidden.contains(l)).collect()
            },
        }
    }

    /// Where a point of the drawing is in plan.
    pub fn place(&self, p: Point2) -> Point2 {
        let x = if self.mirrored { -p.x } else { p.x };
        let (sin, cos) = self.rotation.sin_cos();
        Point2::new(
            self.position.x + x * cos - p.y * sin,
            self.position.y + x * sin + p.y * cos,
        )
    }

    /// The other way: where in the drawing a point in plan is.
    fn find(&self, p: Point2) -> Point2 {
        let (dx, dy) = (p.x - self.position.x, p.y - self.position.y);
        let (sin, cos) = self.rotation.sin_cos();
        let (x, y) = (dx * cos + dy * sin, dy * cos - dx * sin);
        Point2::new(if self.mirrored { -x } else { x }, y)
    }

    pub fn place_line(&self, line: Line2) -> Line2 {
        let bulge = if self.mirrored {
            -line.bulge
        } else {
            line.bulge
        };
        Line2::arc(self.place(line.start), self.place(line.end), bulge)
    }

    /// Its lines that pass within reach of a point in plan.
    pub fn lines_near(&self, at: Point2, reach: f64) -> Vec<Line2> {
        let at = self.find(at);
        let mut near = vec![];
        for line in self.paths().flat_map(ImportedPath::lines) {
            // An arc bulges by no more than its length times this.
            let extra = line.bulge.abs() / 2.0
                * (line.end.x - line.start.x).hypot(line.end.y - line.start.y)
                + reach;
            let between = |a: f64, b: f64, v: f64| v >= a.min(b) - extra && v <= a.max(b) + extra;
            let boxed =
                between(line.start.x, line.end.x, at.x) && between(line.start.y, line.end.y, at.y);
            if boxed && Line2::new(line.nearest(at), at).length() <= reach {
                near.push(self.place_line(line));
            }
        }
        near
    }

    /// Opposite corners of everything in it, as places in plan.
    pub fn extent(&self) -> Vec<Point2> {
        let points = self.drawing.points();
        let bounds = points.map(|p| self.place(p)).map(|p| (p, p));
        let bounds = bounds.reduce(|(a, b), (p, _)| {
            (
                Point2::new(a.x.min(p.x), a.y.min(p.y)),
                Point2::new(b.x.max(p.x), b.y.max(p.y)),
            )
        });
        bounds.map_or(vec![], |(a, b)| vec![a, b])
    }
}

impl Default for ImportedDrawing {
    fn default() -> Self {
        Self {
            name: String::new(),
            layers: vec![],
            paths: vec![],
            texts: vec![],
            fills: vec![],
            pictures: vec![],
            origin: nowhere(),
        }
    }
}

impl ImportedDrawing {
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
            && self.texts.is_empty()
            && self.fills.is_empty()
            && self.pictures.is_empty()
    }

    /// Everywhere that its lines turn, its fills have corners and its writing
    /// starts.
    pub fn points(&self) -> impl Iterator<Item = Point2> {
        let paths = self.paths.iter().flat_map(|p| &p.points);
        let fills = self.fills.iter().flat_map(|f| f.loops.iter().flatten());
        let pictures = self.pictures.iter().flat_map(ImportedPicture::corners);
        let rest = fills.chain(self.texts.iter().map(|t| &t.at));
        paths.chain(rest).copied().chain(pictures)
    }

    pub(crate) fn check(&self) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        check_name(&self.name)?;
        if self.is_empty() {
            return invalid("the drawing is empty");
        }
        let layers = self.paths.iter().map(|p| p.layer);
        let layers = layers.chain(self.fills.iter().map(|f| f.layer));
        let layers = layers.chain(self.pictures.iter().map(|p| p.layer));
        let mut layers = layers.chain(self.texts.iter().map(|t| t.layer));
        if layers.any(|l| l >= self.layers.len()) {
            return invalid("something in the drawing is on a layer that is not there");
        }
        for path in &self.paths {
            check_points(&path.points)?;
            let fits = path.bulges.is_empty() || path.bulges.len() + 1 == path.points.len();
            let mut bulges = path.bulges.iter();
            let usable = bulges.all(|b| b.is_finite() && b.abs() <= MAX_BULGE);
            let wide = path.width.is_none_or(|w| w > 0.0 && w < 100.0);
            if path.points.len() < 2 || !fits || !usable || !wide {
                return invalid("a line in the drawing makes no sense");
            }
        }
        for points in self.fills.iter().flat_map(|f| &f.loops) {
            check_points(points)?;
            if points.len() < 3 {
                return invalid("something filled in the drawing has no area");
            }
        }
        for picture in &self.pictures {
            check_points(&picture.corners())?;
            let (a, u) = (picture.across, picture.up);
            let has_area = (a.x * u.y - a.y * u.x).abs() > 1e-9;
            if !has_area || picture.file.is_empty() || picture.file.len() > PICTURE_BYTES {
                return invalid("a picture in the drawing makes no sense");
            }
            if let Some(clip) = &picture.clip {
                check_points(&clip.outline)?;
                if clip.outline.len() < 3 {
                    return invalid("part of a picture in the drawing has no area");
                }
            }
        }
        for text in &self.texts {
            check_points(&[text.at])?;
            if !(text.height.is_finite() && text.height > 0.0 && text.angle.is_finite()) {
                return invalid("writing in the drawing has no size");
            }
        }
        Ok(())
    }
}

impl Document {
    pub(crate) fn import(&self, id: ElementId) -> Result<&Import> {
        match &self.instance(id)?.shape {
            Shape::Import(import) => Ok(import),
            _ => Err(wrong_kind(id, "imported drawing")),
        }
    }

    pub fn placed_drawing(&self, id: ElementId) -> Result<PlacedDrawing> {
        self.import(id).map(|i| PlacedDrawing::new(id, i))
    }

    /// Every imported drawing, with the file that it is linked to if it is.
    pub fn drawings(&self) -> Vec<(ElementId, Option<&str>)> {
        let imports = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Import(import) => Some((id, import.source.as_deref())),
            _ => None,
        });
        imports.collect()
    }

    /// Drawings to show in the plans of a level.
    pub fn drawings_on(&self, level: ElementId) -> Vec<PlacedDrawing> {
        let imports = self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Import(import) if import.level == level => Some(PlacedDrawing::new(id, import)),
            _ => None,
        });
        imports.collect()
    }
}

impl Transaction<'_> {
    /// Puts a drawing on a level, with its own origin at `position`.
    pub fn import_drawing(
        &mut self,
        level: ElementId,
        position: Point2,
        drawing: ImportedDrawing,
    ) -> Result<ElementId> {
        self.level(level)?;
        check_points(&[position])?;
        drawing.check()?;
        let shape = Shape::Import(Import {
            level,
            position,
            rotation: 0.0,
            mirrored: false,
            drawing: Arc::new(drawing),
            source: None,
            hidden: BTreeSet::new(),
        });
        self.add_to(Category::ImportedDrawings, shape)
    }

    /// The same, but to be read again whenever its file changes.
    pub fn link_drawing(
        &mut self,
        level: ElementId,
        position: Point2,
        drawing: ImportedDrawing,
        path: &str,
    ) -> Result<ElementId> {
        if path.trim().is_empty() {
            return Err(Error::InvalidValue("a link needs a file".into()));
        }
        let id = self.import_drawing(level, position, drawing)?;
        self.update_import(id, |i| i.source = Some(path.into()))?;
        Ok(id)
    }

    /// Replaces what is in a drawing with what its file has now. Everything in
    /// it stays in line with what it was drawn over.
    pub fn refresh_drawing(&mut self, id: ElementId, drawing: ImportedDrawing) -> Result<()> {
        drawing.check()?;
        check_points(&[drawing.origin])?;
        let placed = self.placed_drawing(id)?;
        let old = placed.drawing.origin;
        let by = Point2::new(drawing.origin.x - old.x, drawing.origin.y - old.y);
        let position = placed.place(by);
        self.update_import(id, |i| {
            i.position = position;
            i.drawing = Arc::new(drawing);
        })
    }

    /// Shows or hides a layer of a drawing, by name.
    pub fn set_layer_shown(&mut self, id: ElementId, layer: &str, shown: bool) -> Result<()> {
        if !self.import(id)?.drawing.layers.iter().any(|l| l == layer) {
            return Err(Error::InvalidName(layer.into()));
        }
        self.update_import(id, |i| {
            match shown {
                true => i.hidden.remove(layer),
                false => i.hidden.insert(layer.into()),
            };
        })
    }

    fn update_import(&mut self, id: ElementId, edit: impl FnOnce(&mut Import)) -> Result<()> {
        let mut import = self.import(id)?.clone();
        edit(&mut import);
        self.update_instance(id, |i| i.shape = Shape::Import(import))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_can_be_found_again() {
        let path = ImportedPath {
            layer: 0,
            color: Color { r: 0, g: 0, b: 0 },
            points: vec![Point2::new(0.0, 0.0), Point2::new(1000.0, 0.0)],
            bulges: vec![],
            width: None,
        };
        let placed = PlacedDrawing {
            id: ElementId(1),
            drawing: Arc::new(ImportedDrawing {
                paths: vec![path],
                ..Default::default()
            }),
            position: Point2::new(500.0, 200.0),
            rotation: 1.0,
            mirrored: true,
            hidden: vec![false],
        };
        let p = Point2::new(123.0, 45.0);
        let back = placed.find(placed.place(p));
        assert!((back.x - p.x).abs() < 1e-9 && (back.y - p.y).abs() < 1e-9);
        let middle = placed.place(Point2::new(500.0, 20.0));
        assert_eq!(placed.lines_near(middle, 10.0).len(), 0);
        assert_eq!(placed.lines_near(middle, 30.0).len(), 1);
    }
}
