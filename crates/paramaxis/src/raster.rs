//! Drawings as pictures made of pixels, for assistants to look at.

use std::sync::OnceLock;

use iced::Color;
use paramaxis_core::Point2;
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, StrokeDash,
    Transform,
};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::drawing::{Align, Drawing, HAIR, Item, Picture};

/// The thinnest a line is drawn, in pixels, so that it shows however small.
const THINNEST: f64 = 0.75;
/// How wide the edge round a fill is, on paper, so that fills that touch
/// leave no seam.
const SEAM: f64 = 0.13;

/// The corners of everything drawn, across and up, in millimetres on paper.
pub fn extent(drawing: &Drawing) -> Option<[Point2; 2]> {
    let mut low = Point2::new(f64::INFINITY, f64::INFINITY);
    let mut high = Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut take = |p: Point2| {
        if p.x.is_finite() && p.y.is_finite() {
            (low.x, low.y) = (low.x.min(p.x), low.y.min(p.y));
            (high.x, high.y) = (high.x.max(p.x), high.y.max(p.y));
        }
    };
    for item in &drawing.items {
        match item {
            Item::Picture { low, high, .. } => [*low, *high].into_iter().for_each(&mut take),
            Item::Line { points, .. } => points.iter().copied().for_each(&mut take),
            Item::Hatch { lines, .. } => lines.iter().flatten().copied().for_each(&mut take),
            Item::Fill { loops, .. } => loops.iter().flatten().copied().for_each(&mut take),
            Item::Text { .. } => {
                let Some(placed) = Placed::of(item) else {
                    continue;
                };
                let (width, height) = (placed.width, placed.height);
                for (x, y) in [(0.0, -0.3), (width, -0.3), (0.0, 1.0), (width, 1.0)] {
                    take(placed.at(x, y * height));
                }
            }
        }
    }
    (low.x <= high.x && low.y <= high.y).then_some([low, high])
}

/// What is between two corners of a drawing as a PNG on white paper,
/// `millimetre` pixels to each millimetre on paper.
pub fn png(
    drawing: &Drawing,
    [low, high]: [Point2; 2],
    millimetre: f64,
) -> Result<Vec<u8>, String> {
    let across = ((high.x - low.x) * millimetre).round().max(1.0) as u32;
    let up = ((high.y - low.y) * millimetre).round().max(1.0) as u32;
    let mut pixmap = Pixmap::new(across, up).ok_or("the picture would be too large")?;
    pixmap.fill(tiny_skia::Color::WHITE);
    let to = |p: Point2| {
        let x = (p.x - low.x) * millimetre;
        let y = (high.y - p.y) * millimetre;
        (x as f32, y as f32)
    };
    for item in &drawing.items {
        draw(&mut pixmap, item, &to, millimetre);
    }
    pixmap.encode_png().map_err(|e| e.to_string())
}

fn draw(pixmap: &mut Pixmap, item: &Item, to: &impl Fn(Point2) -> (f32, f32), millimetre: f64) {
    let paint = |color: Color| {
        let mut paint = Paint::default();
        paint.set_color_rgba8(
            (color.r * 255.0).round() as u8,
            (color.g * 255.0).round() as u8,
            (color.b * 255.0).round() as u8,
            (color.a * 255.0).round() as u8,
        );
        paint.anti_alias = true;
        paint
    };
    let stroke = |width: f64| Stroke {
        width: (width * millimetre).max(THINNEST) as f32,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    let none = Transform::identity();
    match item {
        Item::Picture {
            low, high, picture, ..
        } => place(pixmap, picture, [to(*low), to(*high)]),
        Item::Line {
            points,
            closed,
            width,
            color,
            pattern,
        } => {
            let Some(path) = path_of([points.as_slice()], *closed, to) else {
                return;
            };
            let mut stroke = stroke(*width);
            let mut dashes: Vec<f32> = pattern
                .paper
                .iter()
                .map(|d| (f64::from(*d) * millimetre) as f32)
                .collect();
            if dashes.len() % 2 == 1 {
                dashes.extend(dashes.clone());
            }
            stroke.dash = StrokeDash::new(dashes, 0.0);
            pixmap.stroke_path(&path, &paint(*color), &stroke, none, None);
        }
        Item::Hatch { lines, .. } => {
            let mut builder = PathBuilder::new();
            for [a, b] in lines {
                let (a, b) = (to(*a), to(*b));
                builder.move_to(a.0, a.1);
                builder.line_to(b.0, b.1);
            }
            if let Some(path) = builder.finish() {
                let ink = paint(crate::plan::HATCH);
                pixmap.stroke_path(&path, &ink, &stroke(HAIR), none, None);
            }
        }
        Item::Fill { loops, color } => {
            let loops = loops.iter().map(Vec::as_slice);
            let Some(path) = path_of(loops, true, to) else {
                return;
            };
            let ink = paint(*color);
            pixmap.fill_path(&path, &ink, FillRule::EvenOdd, none, None);
            let edge = Stroke {
                width: (SEAM * millimetre) as f32,
                ..stroke(0.0)
            };
            pixmap.stroke_path(&path, &ink, &edge, none, None);
        }
        Item::Text { color, .. } => {
            let Some(placed) = Placed::of(item) else {
                return;
            };
            let mut letters = Letters {
                builder: PathBuilder::new(),
                to: |x: f32, y: f32| to(placed.at(f64::from(x), f64::from(y))),
            };
            placed.outline(&mut letters);
            if let Some(path) = letters.builder.finish() {
                pixmap.fill_path(&path, &paint(*color), FillRule::Winding, none, None);
            }
        }
    }
}

fn path_of<'a>(
    loops: impl IntoIterator<Item = &'a [Point2]>,
    closed: bool,
    to: &impl Fn(Point2) -> (f32, f32),
) -> Option<tiny_skia::Path> {
    let mut builder = PathBuilder::new();
    for points in loops {
        let Some((first, rest)) = points.split_first() else {
            continue;
        };
        let (x, y) = to(*first);
        builder.move_to(x, y);
        for p in rest {
            let (x, y) = to(*p);
            builder.line_to(x, y);
        }
        if closed {
            builder.close();
        }
    }
    builder.finish()
}

/// Puts a picture between two corners, in pixels.
fn place(pixmap: &mut Pixmap, picture: &Picture, [(left, bottom), (right, top)]: [(f32, f32); 2]) {
    let (w, h) = picture.size;
    let pixels = picture.pixels();
    if w == 0 || h == 0 || pixels.len() != (w * h * 4) as usize {
        return;
    }
    let premultiplied = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u16::from(p[3]);
            let times = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
            [times(p[0]), times(p[1]), times(p[2]), p[3]]
        })
        .collect();
    let Some(size) = tiny_skia::IntSize::from_wh(w, h) else {
        return;
    };
    let Some(own) = Pixmap::from_vec(premultiplied, size) else {
        return;
    };
    let scale = ((right - left) / w as f32, (bottom - top) / h as f32);
    let transform = Transform::from_row(scale.0, 0.0, 0.0, scale.1, left, top);
    let paint = PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    pixmap.draw_pixmap(0, 0, own.as_ref(), &paint, transform, None);
}

/// Text as it lies on paper.
struct Placed<'a> {
    face: &'static Face<'static>,
    text: &'a str,
    /// Where its line starts, on paper.
    from: Point2,
    angle: (f64, f64),
    /// Millimetres to a unit of its font.
    scale: f64,
    width: f64,
    height: f64,
}

impl<'a> Placed<'a> {
    fn of(item: &'a Item) -> Option<Self> {
        let Item::Text {
            at,
            angle,
            height,
            text,
            align,
            look,
            ..
        } = item
        else {
            return None;
        };
        let face = face(look.bold, look.italic);
        let capitals = face.capital_height().filter(|h| *h > 0).unwrap_or(700);
        let scale = height / f64::from(capitals);
        let width = text.chars().map(|c| advance(face, c)).sum::<f64>() * scale;
        let back = match align {
            Align::Left => 0.0,
            Align::Centre => width / 2.0,
            Align::Right => width,
        };
        let (sin, cos) = angle.sin_cos();
        // From the middle of the capitals to where the text starts.
        let from = Point2::new(
            at.x - back * cos + height / 2.0 * sin,
            at.y - back * sin - height / 2.0 * cos,
        );
        Some(Self {
            face,
            text,
            from,
            angle: (sin, cos),
            scale,
            width,
            height: *height,
        })
    }

    /// Somewhere along and up from the start of its line, on paper.
    fn at(&self, along: f64, up: f64) -> Point2 {
        let (sin, cos) = self.angle;
        Point2::new(
            self.from.x + along * cos - up * sin,
            self.from.y + along * sin + up * cos,
        )
    }

    /// Draws its letters, in millimetres along and up.
    fn outline(&self, letters: &mut impl OutlineBuilder) {
        let mut along = 0.0;
        for c in self.text.chars() {
            let glyph = glyph(self.face, c);
            let mut moved = Moved {
                inner: &mut *letters,
                along,
                scale: self.scale,
            };
            self.face.outline_glyph(glyph, &mut moved);
            along += advance(self.face, c) * self.scale;
        }
    }
}

fn face(bold: bool, italic: bool) -> &'static Face<'static> {
    static FACES: [OnceLock<Face<'static>>; 4] = [const { OnceLock::new() }; 4];
    let file = paramaxis_core::font_file(bold, italic);
    FACES[usize::from(bold) + 2 * usize::from(italic)]
        .get_or_init(|| Face::parse(file, 0).expect("the font is part of the program"))
}

fn glyph(face: &Face<'_>, c: char) -> GlyphId {
    let known = face.glyph_index(c).or_else(|| face.glyph_index('?'));
    known.unwrap_or_default()
}

fn advance(face: &Face<'_>, c: char) -> f64 {
    f64::from(face.glyph_hor_advance(glyph(face, c)).unwrap_or(0))
}

/// A letter's outline, from units of its font to millimetres along its line.
struct Moved<'a, B> {
    inner: &'a mut B,
    along: f64,
    scale: f64,
}

impl<B: OutlineBuilder> Moved<'_, B> {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let x = self.along + f64::from(x) * self.scale;
        (x as f32, (f64::from(y) * self.scale) as f32)
    }
}

impl<B: OutlineBuilder> OutlineBuilder for Moved<'_, B> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.inner.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.inner.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.inner.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.inner.curve_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

/// Letters in pixels, from millimetres along and up their line.
struct Letters<F> {
    builder: PathBuilder,
    to: F,
}

impl<F: Fn(f32, f32) -> (f32, f32)> OutlineBuilder for Letters<F> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = (self.to)(x, y);
        self.builder.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = (self.to)(x, y);
        self.builder.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = ((self.to)(x1, y1), (self.to)(x, y));
        self.builder.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (a, b, c) = ((self.to)(x1, y1), (self.to)(x2, y2), (self.to)(x, y));
        self.builder.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1);
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::p;

    fn pixel(png: &[u8], (x, y): (u32, u32)) -> [u8; 4] {
        let pixmap = Pixmap::decode_png(png).unwrap();
        let c = pixmap.pixel(x, y).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn drawings_are_drawn_the_right_way_up() {
        let mut drawing = Drawing::default();
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        // A red square low down on the left, and a line along the top.
        drawing.fill(
            vec![vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)]],
            red,
        );
        drawing.line(vec![p(0.0, 40.0), p(40.0, 40.0)], 0.5, Color::BLACK);
        let corners = extent(&drawing).unwrap();
        assert_eq!(corners, [p(0.0, 0.0), p(40.0, 40.0)]);
        let png = png(&drawing, corners, 4.0).unwrap();
        let pixmap = Pixmap::decode_png(&png).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (160, 160));
        assert_eq!(
            pixel(&png, (20, 140)),
            [255, 0, 0, 255],
            "red at the bottom left"
        );
        assert_eq!(
            pixel(&png, (140, 20)),
            [255, 255, 255, 255],
            "white elsewhere"
        );
        assert_eq!(
            pixel(&png, (80, 0))[..3],
            [0, 0, 0],
            "the line along the top"
        );
    }

    #[test]
    fn text_is_written_where_it_is() {
        let mut drawing = Drawing::default();
        drawing.text(p(50.0, 10.0), 5.0, "WWWW", Color::BLACK, Align::Centre);
        let [low, high] = extent(&drawing).unwrap();
        // Centred on where it is put, and about as tall as its capitals.
        assert!(
            ((low.x + high.x) / 2.0 - 50.0).abs() < 0.5,
            "{low:?} {high:?}"
        );
        assert!(high.x - low.x > 15.0, "{low:?} {high:?}");
        assert!(
            (high.y - 12.5).abs() < 0.01 && low.y < 7.5,
            "{low:?} {high:?}"
        );
        let png = png(&drawing, [p(0.0, 0.0), p(100.0, 20.0)], 4.0).unwrap();
        let pixmap = Pixmap::decode_png(&png).unwrap();
        let inked = pixmap.pixels().iter().filter(|c| c.red() < 128).count();
        assert!(inked > 500, "{inked}");
        // Nothing beyond the letters.
        assert_eq!(pixel(&png, (10, 40)), [255, 255, 255, 255]);
    }

    #[test]
    fn nothing_drawn_has_no_extent() {
        assert_eq!(extent(&Drawing::default()), None);
    }
}
