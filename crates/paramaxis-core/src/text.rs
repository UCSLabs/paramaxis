//! Solid lettering, lying on a level surface or standing out from an upright
//! one.

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use ttf_parser::{Face, OutlineBuilder};

use crate::document::wrong_kind;
use crate::geometry::MIN_SIZE;
use crate::model::{Record, Shape};
use crate::transaction::{check_points, check_size, check_straight};
use crate::{
    BuiltIn, Category, Color, ComponentShape, Document, ElementId, Error, Levels, Line2, Loop,
    ParameterId, Point2, Prism, Result, Sides, Surface, Texture, Transaction, Transform, Value,
    WorkPlane,
};

/// Which part of each line of text is where it was placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }

    fn flipped(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Center => Self::Center,
            Self::Right => Self::Left,
        }
    }
}

/// What lettering is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextFinish {
    #[default]
    Steel,
    Brass,
    Bronze,
    Oak,
    White,
    Black,
    Red,
    Green,
    Blue,
}

impl TextFinish {
    pub const ALL: [Self; 9] = [
        Self::Steel,
        Self::Brass,
        Self::Bronze,
        Self::Oak,
        Self::White,
        Self::Black,
        Self::Red,
        Self::Green,
        Self::Blue,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Steel => "Steel",
            Self::Brass => "Brass",
            Self::Bronze => "Bronze",
            Self::Oak => "Oak",
            Self::White => "White paint",
            Self::Black => "Black paint",
            Self::Red => "Red paint",
            Self::Green => "Green paint",
            Self::Blue => "Blue paint",
        }
    }

    pub fn texture(self) -> Texture {
        match self {
            Self::Steel | Self::Brass | Self::Bronze => Texture::Metal,
            Self::Oak => Texture::Timber,
            _ => Texture::Plain,
        }
    }

    pub fn color(self) -> Color {
        let (r, g, b) = match self {
            Self::Steel => (150, 153, 158),
            Self::Brass => (191, 160, 84),
            Self::Bronze => (122, 92, 62),
            Self::Oak => (176, 137, 92),
            Self::White => (244, 244, 242),
            Self::Black => (45, 46, 50),
            Self::Red => (172, 58, 50),
            Self::Green => (70, 124, 84),
            Self::Blue => (52, 98, 160),
        };
        Color { r, g, b }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelText {
    pub plane: WorkPlane,
    /// Where it is on the plane: at the foot of the first line.
    pub at: Point2,
    /// One line or more.
    pub text: String,
    /// How far it is turned, on a level plane.
    pub rotation: f64,
    /// Whether it runs against the line of an upright plane, and so faces the
    /// other way.
    pub backwards: bool,
    pub depth: f64,
    pub align: TextAlign,
    pub finish: TextFinish,
    /// One of the project's materials, which it then looks like instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ElementId>,
}

/// What all lettering of a type has in common.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// How tall its capitals are.
    pub height: f64,
    pub bold: bool,
    pub italic: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            height: 150.0,
            bold: false,
            italic: false,
        }
    }
}

const MOST_LETTERS: usize = 2000;

/// Lines that each curve of a letter is drawn with.
const STEPS: u32 = 3;

/// Corners less sharp than this are part of a curve.
const CURVED: f64 = 0.6;

/// Part of a letter with a level top and bottom and straight sides, as places
/// across and up: its lower corners and then its upper ones, left and right.
type Slice = [Point2; 4];

impl ModelText {
    pub fn new(plane: WorkPlane, at: Point2, text: &str) -> Self {
        Self {
            plane,
            at,
            text: text.into(),
            rotation: 0.0,
            backwards: false,
            depth: 20.0,
            align: TextAlign::default(),
            finish: TextFinish::default(),
            material: None,
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        let invalid = |why: &str| Err(Error::InvalidValue(why.into()));
        check_points(&[self.at])?;
        check_size(self.depth, "the depth of the text")?;
        match self.plane {
            WorkPlane::Flat(z) if !z.is_finite() => return invalid("a plane needs a height"),
            WorkPlane::Upright(line) => check_straight(line)?,
            _ => {}
        }
        if !self.rotation.is_finite() {
            return invalid("rotation must be finite");
        }
        if self.text.trim().is_empty() {
            return invalid("the text is blank");
        }
        if self.text.chars().count() > MOST_LETTERS {
            return invalid("the text is too long");
        }
        Ok(())
    }

    /// Its letters, as outlines across and up from where it is.
    fn outlines(&self, style: TextStyle) -> Vec<Vec<Loop>> {
        let face = face(style);
        let scale = style.height / capitals(face);
        let spacing = scale
            * f64::from(
                i32::from(face.ascender()) - i32::from(face.descender())
                    + i32::from(face.line_gap()),
            );
        let mut letters = vec![];
        for (i, line) in self.text.lines().enumerate() {
            let glyphs = line.chars().map(|c| {
                let known = face.glyph_index(c).or_else(|| face.glyph_index('?'));
                known.unwrap_or_default()
            });
            let glyphs: Vec<_> = glyphs.collect();
            let wide = |g| f64::from(face.glyph_hor_advance(g).unwrap_or(0)) * scale;
            let length: f64 = glyphs.iter().map(|g| wide(*g)).sum();
            let mut x = match self.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => -length / 2.0,
                TextAlign::Right => -length,
            };
            let y = -spacing * i as f64;
            for glyph in glyphs {
                let mut outline = Outline {
                    loops: vec![],
                    at: Point2::new(0.0, 0.0),
                };
                if face.outline_glyph(glyph, &mut outline).is_some() {
                    let place = |p: &Point2| Point2::new(x + p.x * scale, y + p.y * scale);
                    let loops = outline.finished().into_iter();
                    letters.push(loops.map(|l| l.iter().map(place).collect()).collect());
                }
                x += wide(glyph);
            }
        }
        letters
    }
}

fn capitals(face: &Face<'_>) -> f64 {
    let height = face.capital_height().filter(|h| *h > 0);
    f64::from(height.unwrap_or(700))
}

/// Fira Sans: upright, bold, slanted and both. Its licence is in the folder with it.
const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../fonts/FiraSans-Regular.ttf"),
    include_bytes!("../fonts/FiraSans-Bold.ttf"),
    include_bytes!("../fonts/FiraSans-Italic.ttf"),
    include_bytes!("../fonts/FiraSans-BoldItalic.ttf"),
];

/// The font that model text is in, as a TrueType file.
pub fn font_file(bold: bool, italic: bool) -> &'static [u8] {
    FONT_FILES[usize::from(bold) + 2 * usize::from(italic)]
}

fn face(style: TextStyle) -> &'static Face<'static> {
    static FACES: [OnceLock<Face<'static>>; 4] = [const { OnceLock::new() }; 4];
    let i = usize::from(style.bold) + 2 * usize::from(style.italic);
    let file = font_file(style.bold, style.italic);
    FACES[i].get_or_init(|| Face::parse(file, 0).expect("the font is part of the program"))
}

/// Collects the outline of a letter, in the units of its font.
struct Outline {
    loops: Vec<Loop>,
    at: Point2,
}

impl Outline {
    fn add(&mut self, x: f64, y: f64) {
        self.at = Point2::new(x, y);
        // To a whole unit, so that nothing is thinner than that.
        let p = Point2::new(x.round(), y.round());
        if let Some(outline) = self.loops.last_mut()
            && outline.last() != Some(&p)
        {
            outline.push(p);
        }
    }

    fn finished(mut self) -> Vec<Loop> {
        for outline in &mut self.loops {
            while outline.len() > 1 && outline.first() == outline.last() {
                outline.pop();
            }
        }
        self.loops.retain(|l| l.len() > 2);
        self.loops
    }

    fn curve(&mut self, point: impl Fn(f64) -> (f64, f64)) {
        for i in 1..=STEPS {
            let (x, y) = point(f64::from(i) / f64::from(STEPS));
            self.add(x, y);
        }
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.loops.push(vec![]);
        self.add(x.into(), y.into());
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x.into(), y.into());
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let a = self.at;
        let at = |t: f64, a: f64, b: f32, c: f32| {
            let s = 1.0 - t;
            s * s * a + 2.0 * s * t * f64::from(b) + t * t * f64::from(c)
        };
        self.curve(|t| (at(t, a.x, x1, x), at(t, a.y, y1, y)));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let a = self.at;
        let at = |t: f64, a: f64, b: f32, c: f32, d: f32| {
            let s = 1.0 - t;
            let ends = s * s * s * a + t * t * t * f64::from(d);
            ends + 3.0 * s * s * t * f64::from(b) + 3.0 * s * t * t * f64::from(c)
        };
        self.curve(|t| (at(t, a.x, x1, x2, x), at(t, a.y, y1, y2, y)));
    }

    fn close(&mut self) {}
}

/// Divides a letter into slices with level tops and bottoms. Holes are outlines
/// that go round the other way.
fn slices(loops: &[Loop]) -> Vec<Slice> {
    // Each side from its lower end to its upper, and which way it was going.
    let mut sides: Vec<(Point2, Point2, i32)> = vec![];
    for outline in loops {
        let next = outline.iter().cycle().skip(1);
        for (a, b) in outline.iter().zip(next) {
            match a.y.total_cmp(&b.y) {
                std::cmp::Ordering::Less => sides.push((*a, *b, 1)),
                std::cmp::Ordering::Greater => sides.push((*b, *a, -1)),
                std::cmp::Ordering::Equal => {}
            }
        }
    }
    let mut heights: Vec<f64> = loops.iter().flatten().map(|p| p.y).collect();
    heights.sort_by(f64::total_cmp);
    heights.dedup();
    let across = |side: usize, y: f64| {
        let (a, b, _) = sides[side];
        a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0)
    };
    // The same two sides all the way up make one slice, from where it begins.
    let mut open: HashMap<(usize, usize), f64> = HashMap::new();
    let mut made = vec![];
    let mut close = |(left, right): (usize, usize), low: f64, high: f64| {
        let corner = |side, y| Point2::new(across(side, y), y);
        made.push([
            corner(left, low),
            corner(right, low),
            corner(left, high),
            corner(right, high),
        ]);
    };
    for pair in heights.windows(2) {
        let (low, high) = (pair[0], pair[1]);
        let middle = (low + high) / 2.0;
        let crossed = (0..sides.len()).filter(|i| sides[*i].0.y < middle && sides[*i].1.y > middle);
        let mut crossed: Vec<_> = crossed.map(|i| (across(i, middle), i)).collect();
        crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut turns, mut from) = (0, None);
        let mut here = BTreeSet::new();
        for (_, side) in crossed {
            let before = turns;
            turns += sides[side].2;
            if before == 0 {
                from = Some(side);
            } else if turns == 0
                && let Some(left) = from.take()
            {
                here.insert((left, side));
            }
        }
        let mut ended: Vec<_> = open.keys().filter(|k| !here.contains(k)).copied().collect();
        ended.sort_unstable();
        for key in ended {
            let began = open.remove(&key).unwrap_or(low);
            close(key, began, low);
        }
        for key in here {
            open.entry(key).or_insert(low);
        }
    }
    let top = heights.last().copied().unwrap_or_default();
    let mut left: Vec<_> = open.into_iter().collect();
    left.sort_by_key(|(key, _)| *key);
    for (key, began) in left {
        close(key, began, top);
    }
    made
}

/// How text lies in space.
struct Lie {
    surface: Surface,
    /// Where it is in plan, and its elevation.
    origin: (Point2, f64),
    /// The way that it is read, in plan.
    along: (f64, f64),
    depth: f64,
}

impl Lie {
    /// A place across and up the text, and out from the surface.
    fn at(&self, p: Point2, out: f64) -> (Point2, f64) {
        let ((x, y), (o, z)) = (self.along, self.origin);
        match self.surface {
            Surface::Flat(_) => {
                let at = Point2::new(o.x + x * p.x - y * p.y, o.y + y * p.x + x * p.y);
                (at, z + out)
            }
            // Out is towards whoever reads it: to the right of the way it runs.
            Surface::Upright(_) => {
                let at = Point2::new(o.x + x * p.x + y * out, o.y + y * p.x - x * out);
                (at, z + p.y)
            }
        }
    }

    fn solid(&self, slice: &Slice, color: Color) -> Prism {
        let [a, b, c, d] = *slice;
        // One that comes to a point still needs sides that face somewhere.
        let wide = |a: Point2, b: Point2| Point2::new(b.x.max(a.x + 0.02), b.y);
        let (b, d) = (wide(a, b), wide(c, d));
        let (outline, top, low, high) = match self.surface {
            Surface::Flat(_) => {
                let corners = [a, b, d, c].map(|p| self.at(p, 0.0).0);
                let z = self.origin.1;
                (corners.to_vec(), None, z, z + self.depth)
            }
            Surface::Upright(_) => {
                let level = |a: Point2, b: Point2| {
                    let corners = [(a, self.depth), (b, self.depth), (b, 0.0), (a, 0.0)];
                    corners.map(|(p, out)| self.at(p, out).0).to_vec()
                };
                let z = self.origin.1;
                (level(a, b), Some(level(c, d)), z + a.y, z + c.y)
            }
        };
        Prism {
            mesh: None,
            inside: None,
            part: None,
            outline,
            top,
            low,
            high,
            tilt: (0.0, 0.0),
            color,
            in_plan: false,
            is_round: false,
            is_bare: true,
            texture: Texture::Plain,
            levels: Levels::ALL,
            when_cut: false,
            sides: Sides::default(),
        }
    }

    /// The edges of a letter: round its front and back, and between them at
    /// its corners.
    fn edges(&self, outline: &Loop) -> Vec<[(Point2, f64); 2]> {
        let count = outline.len();
        let mut edges = vec![];
        for (i, p) in outline.iter().enumerate() {
            let (before, next) = (outline[(i + count - 1) % count], outline[(i + 1) % count]);
            for out in [0.0, self.depth] {
                edges.push([self.at(*p, out), self.at(next, out)]);
            }
            let way = |a: Point2, b: Point2| (b.y - a.y).atan2(b.x - a.x);
            let turn = way(*p, next) - way(before, *p);
            if turn.sin().atan2(turn.cos()).abs() > CURVED {
                edges.push([self.at(*p, 0.0), self.at(*p, self.depth)]);
            }
        }
        edges
    }
}

impl Document {
    pub fn model_text(&self, id: ElementId) -> Result<&ModelText> {
        match &self.instance(id)?.shape {
            Shape::Text(text) => Ok(text),
            _ => Err(wrong_kind(id, "model text")),
        }
    }

    pub fn model_texts(&self) -> impl Iterator<Item = (ElementId, &ModelText)> {
        self.instances().filter_map(|(id, i)| match &i.shape {
            Shape::Text(text) => Some((id, text)),
            _ => None,
        })
    }

    /// How lettering of a type looks.
    pub fn text_style(&self, type_id: ElementId) -> Result<TextStyle> {
        let usual = TextStyle::default();
        let values = &self.type_record(type_id)?.values;
        let is = |b: BuiltIn| values.get(&b.into()) == Some(&Value::YesNo(true));
        Ok(TextStyle {
            height: match values.get(&BuiltIn::TextHeight.into()) {
                Some(Value::Length(height)) => *height,
                _ => usual.height,
            },
            bold: is(BuiltIn::TextBold),
            italic: is(BuiltIn::TextItalic),
        })
    }

    /// Lettering as it would be built, whether or not it is in the project.
    pub fn text_as_built(
        &self,
        id: ElementId,
        text: &ModelText,
        style: TextStyle,
    ) -> Result<ComponentShape> {
        let surface = self.surface(&text.plane)?;
        let along = match surface {
            Surface::Flat(_) => (text.rotation.cos(), text.rotation.sin()),
            Surface::Upright(line) => {
                let (x, y) = line.direction_at(0.0);
                if text.backwards { (-x, -y) } else { (x, y) }
            }
        };
        let lie = Lie {
            surface,
            origin: surface.locate(text.at),
            along,
            depth: text.depth,
        };
        let letters = text.outlines(style);
        let coat = text
            .material
            .and_then(|m| self.material(m).ok())
            .map(|m| m.coat);
        let color = coat.map_or(text.finish.color(), |c| c.color);
        let texture = coat.map_or(text.finish.texture(), |c| c.texture);
        let solids = letters.iter().flat_map(|l| slices(l));
        Ok(ComponentShape {
            id,
            category: Category::ModelText,
            position: lie.origin.0,
            prisms: solids
                .map(|s| Prism {
                    texture,
                    ..lie.solid(&s, color)
                })
                .collect(),
            symbol: vec![],
            lines: vec![],
            strokes: letters
                .iter()
                .flatten()
                .flat_map(|l| lie.edges(l))
                .collect(),
            cloud: None,
        })
    }

    pub(crate) fn model_text_shape(&self, id: ElementId) -> Option<ComponentShape> {
        let style = self.text_style(self.type_of(id).ok()?).ok()?;
        let text = self.model_text(id).ok()?;
        self.text_as_built(id, text, style).ok()
    }

    pub(crate) fn check_text(&self, id: ElementId) -> Result<bool> {
        let (text, style) = (self.model_text(id)?, self.text_style(self.type_of(id)?)?);
        Ok(text.check().is_ok() && style.height >= MIN_SIZE && self.surface(&text.plane).is_ok())
    }

    /// The plane that a model line or text is on.
    pub fn plane_under(&self, id: ElementId) -> Option<&WorkPlane> {
        match &self.instance(id).ok()?.shape {
            Shape::Line(line) => Some(&line.plane),
            Shape::Text(text) => Some(&text.plane),
            _ => None,
        }
    }

    /// The same text after a move in plan. It can always be read afterwards,
    /// even from a mirror, and text on a datum stays on it.
    pub(crate) fn transformed_text(&self, text: &ModelText, by: &Transform) -> Result<ModelText> {
        let mut text = text.clone();
        if let WorkPlane::Upright(through) = &mut text.plane {
            *through = by.apply_line(*through);
            if by.is_mirrored() {
                text.backwards = !text.backwards;
                text.align = text.align.flipped();
            }
            return Ok(text);
        }
        let surface = self.surface(&text.plane)?;
        let (at, z) = surface.locate(text.at);
        let moved = by.apply(at);
        text.at = surface.nearest(moved, z);
        if surface.is_flat() {
            let (x, y) = (text.rotation.cos(), text.rotation.sin());
            let end = by.apply(Point2::new(at.x + x * 1000.0, at.y + y * 1000.0));
            let (dx, dy) = (end.x - moved.x, end.y - moved.y);
            let turned = by.is_mirrored() && dx * x + dy * y < 0.0;
            text.rotation = match turned {
                true => (-dy).atan2(-dx),
                false => dy.atan2(dx),
            };
            if turned {
                text.align = text.align.flipped();
            }
        }
        text.check()?;
        Ok(text)
    }

    /// Values of lettering, or of a type of it.
    pub(crate) fn text_value(&self, target: ElementId, parameter: BuiltIn) -> Option<Value> {
        use BuiltIn as B;
        if let Ok(text) = self.model_text(target) {
            return Some(match parameter {
                B::Contents => Value::Text(text.text.clone()),
                B::TextDepth => Value::Length(text.depth),
                B::TextAlign => Value::Choice(text.align.name().into()),
                B::TextFinish => Value::Choice(text.finish.name().into()),
                B::TextMaterial => Value::Material(text.material),
                B::Rotation => Value::Angle(text.rotation),
                _ => return None,
            });
        }
        let style = self.text_style(target).ok()?;
        Some(match parameter {
            B::TextHeight => Value::Length(style.height),
            B::TextBold => Value::YesNo(style.bold),
            B::TextItalic => Value::YesNo(style.italic),
            _ => return None,
        })
    }
}

impl Transaction<'_> {
    /// Adds solid lettering of a type.
    pub fn create_model_text(&mut self, type_id: ElementId, text: ModelText) -> Result<ElementId> {
        if self.category(type_id)? != Category::ModelText {
            return Err(wrong_kind(type_id, "type of model text"));
        }
        self.surface(&text.plane)?;
        text.check()?;
        let id = self.add_to(Category::ModelText, Shape::Text(text))?;
        self.change_type(id, type_id)?;
        Ok(id)
    }

    pub fn set_model_text(&mut self, id: ElementId, text: ModelText) -> Result<()> {
        self.model_text(id)?;
        self.surface(&text.plane)?;
        text.check()?;
        let mut instance = self.instance(id)?.clone();
        instance.shape = Shape::Text(text);
        self.write(id, Some(Record::Instance(instance)));
        Ok(())
    }

    /// Changes one of the values that only lettering has. Returns whether it
    /// was one of them.
    pub(crate) fn set_text_value(
        &mut self,
        target: ElementId,
        parameter: BuiltIn,
        value: &Value,
    ) -> Result<bool> {
        use BuiltIn as B;
        if let Ok(text) = self.model_text(target) {
            let mut text = text.clone();
            let unknown = |name: &String| Error::InvalidValue(format!("there is no {name:?}"));
            match (parameter, value) {
                (B::Contents, Value::Text(v)) => text.text.clone_from(v),
                (B::TextDepth, Value::Length(v)) => text.depth = *v,
                (B::Rotation, Value::Angle(v)) => text.rotation = *v,
                (B::TextAlign, Value::Choice(v)) => {
                    let found = TextAlign::ALL.into_iter().find(|a| a.name() == v);
                    text.align = found.ok_or_else(|| unknown(v))?;
                }
                (B::TextFinish, Value::Choice(v)) => {
                    let found = TextFinish::ALL.into_iter().find(|a| a.name() == v);
                    text.finish = found.ok_or_else(|| unknown(v))?;
                }
                (B::TextMaterial, Value::Material(m)) => {
                    if let Some(m) = m {
                        self.material(*m)?;
                    }
                    text.material = *m;
                }
                _ => return Ok(false),
            }
            self.set_model_text(target, text)?;
            return Ok(true);
        }
        match (parameter, value) {
            (B::TextHeight, Value::Length(v)) => check_size(*v, "the height of the text")?,
            (B::TextBold | B::TextItalic, Value::YesNo(_)) => {}
            _ => return Ok(false),
        }
        let mut kind = self.type_record(target)?.clone();
        kind.values
            .insert(ParameterId::BuiltIn(parameter), value.clone());
        self.write(target, Some(Record::Type(kind)));
        Ok(true)
    }

    /// Puts text on another plane, as near as it can be to where it was, and
    /// facing the same way.
    pub(crate) fn move_text_to(&mut self, id: ElementId, plane: WorkPlane) -> Result<()> {
        let mut text = self.model_text(id)?.clone();
        let (was, to) = (self.surface(&text.plane)?, self.surface(&plane)?);
        let (at, z) = was.locate(text.at);
        text.at = to.nearest(at, z);
        if let (Surface::Upright(old), Surface::Upright(new)) = (was, to) {
            let ((x, y), (u, v)) = (old.direction_at(0.0), new.direction_at(0.0));
            text.backwards ^= x * u + y * v < 0.0;
        }
        text.plane = plane;
        self.set_model_text(id, text)
    }
}

/// Which way text on a line in plan has to run to face somebody on one side of it.
pub fn runs_backwards(line: Line2, from: Point2) -> bool {
    let (x, y) = line.direction_at(0.0);
    // It faces the right of the way it runs.
    (from.x - line.start.x) * y - (from.y - line.start.y) * x < 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(loops: &[Loop]) -> f64 {
        loops
            .iter()
            .map(|l| crate::slab::signed_area(l))
            .sum::<f64>()
            .abs()
    }

    #[test]
    fn slices_fill_letters_and_leave_their_holes() {
        for bold in [false, true] {
            let style = TextStyle {
                bold,
                ..TextStyle::default()
            };
            for c in ('!'..='~').chain(['é', 'ß', '€', 'Ω', 'Ж']) {
                let plane = WorkPlane::Flat(0.0);
                let text = ModelText::new(plane, Point2::new(0.0, 0.0), &c.to_string());
                let letters = text.outlines(style);
                assert_eq!(letters.len(), 1, "{c}");
                let filled: f64 = slices(&letters[0])
                    .iter()
                    .map(|[a, b, c, d]| ((b.x - a.x) + (d.x - c.x)) / 2.0 * (c.y - a.y))
                    .sum();
                let whole = area(&letters[0]);
                assert!(
                    (filled - whole).abs() < whole * 0.01,
                    "{c}: {filled} {whole}"
                );
            }
        }
        let stem = vec![vec![(0.0, 0.0), (10.0, 0.0), (10.0, 50.0), (0.0, 50.0)]];
        let stem = stem
            .into_iter()
            .map(|l| l.into_iter().map(|(x, y)| Point2::new(x, y)).collect());
        assert_eq!(slices(&stem.collect::<Vec<Loop>>()).len(), 1);
    }
}
