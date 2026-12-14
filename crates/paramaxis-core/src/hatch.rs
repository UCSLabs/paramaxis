//! Patterns of lines that drawings fill cut materials with: those that are
//! always there, and those that a project has of its own.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::model::Record;
use crate::{Category, Document, ElementId, Error, Point2, Result, Texture, Transaction};

/// What a material is filled with where a drawing cuts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Hatch {
    #[default]
    None,
    Diagonal,
    /// Diagonal lines two by two.
    Double,
    Crossed,
    /// Close diagonal lines.
    Close,
    /// Whole diagonal lines and broken ones in turn.
    Broken,
    /// Nearly upright lines, as the end of a plank has.
    Grain,
    Diamonds,
    Dots,
    /// Specks at every angle, as concrete has.
    Specks,
    /// Turned soil, in patches of three lines.
    Earth,
    /// Real tiles, 600 mm each way.
    Grid600,
    /// Real tiles, 1200 mm by 600.
    Grid1200,
    /// Real courses of bricks, each half a brick along from the last.
    Brickwork,
    /// The same of blocks.
    Blockwork,
    /// Real courses of roof tiles.
    RoofTiles,
    /// Real level boards, 150 mm high.
    Cladding,
    /// One of the project's own.
    Own(ElementId),
}

/// A pattern on a face: where it starts, and how far it is turned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Laid {
    pub hatch: Hatch,
    pub at: Point2,
    /// Anticlockwise, in radians.
    pub turn: f64,
}

/// Lines side by side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Family {
    /// Anticlockwise from the right, in degrees.
    pub angle: f64,
    /// In millimetres, as are the rest.
    pub spacing: f64,
    /// Where the first one starts: how far along itself, and how far across.
    #[serde(default, skip_serializing_if = "is_nowhere")]
    pub start: [f64; 2],
    /// How much further along each starts than the last.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shift: f64,
    /// Lengths in turn of what is drawn and, less than 0, what is left out. 0 is
    /// a dot. Empty for whole lines.
    #[serde(default, skip_serializing_if = "<[f64]>::is_empty")]
    pub dashes: Cow<'static, [f64]>,
}

fn is_nowhere(start: &[f64; 2]) -> bool {
    *start == [0.0; 2]
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

const fn whole(angle: f64, spacing: f64, offset: f64) -> Family {
    broken(angle, spacing, offset, 0.0, &[])
}

const fn broken(
    angle: f64,
    spacing: f64,
    offset: f64,
    shift: f64,
    dashes: &'static [f64],
) -> Family {
    Family {
        angle,
        spacing,
        start: [0.0, offset],
        shift,
        dashes: Cow::Borrowed(dashes),
    }
}

/// More lines than this would only be a solid colour.
const MOST: f64 = 4000.0;
/// No pattern in one shape has more parts than this.
const PARTS: usize = 200_000;
/// How long a dot is, on paper.
const DOT: f64 = 0.15;

/// A pattern that a project has of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub name: String,
    /// Whether its sizes are those of real things, such as courses of bricks,
    /// rather than on paper.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_real: bool,
    pub families: Vec<Family>,
}

/// How large things are that patterns are drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    /// What a millimetre on paper is there.
    pub paper: f64,
    /// What a real millimetre is.
    pub real: f64,
}

impl Sizes {
    /// For shapes as they are in the model, at a scale of one to so many.
    pub fn model(scale: f64) -> Self {
        Self {
            paper: scale,
            real: 1.0,
        }
    }

    /// For shapes as they are on paper.
    pub fn paper(scale: f64) -> Self {
        Self {
            paper: 1.0,
            real: 1.0 / scale,
        }
    }
}

impl Pattern {
    /// Parallel lines, or with a second spacing a grid of them.
    pub fn plain(name: &str, angle: f64, spacing: f64, across: Option<f64>) -> Self {
        let mut families = vec![whole(angle, spacing, 0.0)];
        families.extend(across.map(|across| whole(angle + 90.0, across, 0.0)));
        Self {
            name: name.into(),
            is_real: false,
            families,
        }
    }

    /// The angle and spacings that [`Pattern::plain`] would make it from, if it
    /// is as plain as that.
    pub fn basics(&self) -> Option<(f64, f64, Option<f64>)> {
        let first = self.families.first()?;
        let across = self.families.get(1).map(|f| f.spacing);
        let mut plain = Self::plain(&self.name, first.angle, first.spacing, across);
        plain.is_real = self.is_real;
        (plain == *self).then_some((first.angle, first.spacing, across))
    }

    /// The same with everything so many times as large.
    pub fn scaled(&self, by: f64) -> Self {
        let families = self.families.iter().map(|f| Family {
            angle: f.angle,
            spacing: f.spacing * by,
            start: f.start.map(|v| v * by),
            shift: f.shift * by,
            dashes: f.dashes.iter().map(|v| v * by).collect(),
        });
        Self {
            families: families.collect(),
            ..self.clone()
        }
    }

    /// Whether its lines are the same, give or take what is lost when they are
    /// written in a file.
    pub fn is_drawn_like(&self, other: &Self) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
        let same = |a: &Family, b: &Family| {
            let sizes = |f: &Family| [f.angle, f.spacing, f.start[0], f.start[1], f.shift];
            a.dashes.len() == b.dashes.len()
                && sizes(a).iter().zip(sizes(b)).all(|(a, b)| near(*a, b))
                && a.dashes.iter().zip(&*b.dashes).all(|(a, b)| near(*a, *b))
        };
        self.families.len() == other.families.len()
            && self
                .families
                .iter()
                .zip(&other.families)
                .all(|(a, b)| same(a, b))
    }

    pub(crate) fn check(&self) -> Result<()> {
        let bad = |why: &str| Err(Error::InvalidValue(why.into()));
        if self.families.is_empty() {
            return bad("a pattern needs some lines");
        }
        for f in &self.families {
            let sizes = [f.start[0], f.start[1], f.shift];
            let mut all = sizes.iter().chain(&*f.dashes);
            if !f.angle.is_finite() || !all.all(|v| v.is_finite()) {
                return bad("a pattern has a size that is not a number");
            }
            if !(0.05..=1.0e6).contains(&f.spacing) {
                return bad("the lines of a pattern have to be 0.05 mm apart or more");
            }
            if !f.dashes.is_empty() && f.dashes.iter().map(|v| v.abs()).sum::<f64>() < 0.05 {
                return bad("the dashes of a pattern are too short");
            }
        }
        Ok(())
    }
}

/// Reads a pattern file, as CAD programs have them. Sizes are in millimetres
/// unless the file says inches.
pub fn read_patterns(text: &str) -> Result<Vec<Pattern>> {
    let mut found: Vec<Pattern> = vec![];
    let (mut unit, mut is_real) = (1.0, false);
    for (i, line) in text.lines().enumerate() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if let Some(said) = line.strip_prefix(";%") {
            let said = said.to_uppercase();
            let (what, value) = said.split_once('=').unwrap_or((&said, ""));
            match (what.trim(), value.trim()) {
                ("UNITS", value) => unit = if value.starts_with("IN") { 25.4 } else { 1.0 },
                // It can come before the name or after it.
                ("TYPE", value) => {
                    is_real = value == "MODEL";
                    if let Some(last) = found.last_mut().filter(|p| p.families.is_empty()) {
                        last.is_real = is_real;
                    }
                }
                _ => {}
            }
            continue;
        }
        let line = line.split(';').next().unwrap_or_default().trim();
        if let Some(name) = line.strip_prefix('*') {
            let name = name.split(',').next().unwrap_or_default().trim();
            found.push(Pattern {
                name: name.into(),
                is_real,
                families: vec![],
            });
            continue;
        }
        if line.is_empty() {
            continue;
        }
        let wrong = || Error::InvalidValue(format!("line {} is not part of a pattern", i + 1));
        let numbers = line.trim_end_matches(',').split(',');
        let numbers: std::result::Result<Vec<f64>, _> =
            numbers.map(|v| v.trim().parse::<f64>()).collect();
        let numbers = numbers.map_err(|_| wrong())?;
        let ([angle, x, y, shift, spacing, dashes @ ..], Some(pattern)) =
            (&numbers[..], found.last_mut())
        else {
            return Err(wrong());
        };
        let (sin, cos) = angle.to_radians().sin_cos();
        // Lines that go down the page are the same as those that go up.
        let way = if *spacing < 0.0 { -1.0 } else { 1.0 };
        pattern.families.push(Family {
            angle: *angle,
            spacing: spacing * way * unit,
            start: [(x * cos + y * sin) * unit, (y * cos - x * sin) * unit],
            shift: shift * way * unit,
            dashes: dashes.iter().map(|v| v * unit).collect(),
        });
    }
    found.retain(|p| !p.families.is_empty() && !p.name.is_empty());
    match found.is_empty() {
        true => Err(Error::InvalidValue("there are no patterns in it".into())),
        false => Ok(found),
    }
}

/// Writes a pattern file that [`read_patterns`] and CAD programs read.
pub fn write_patterns<'a>(patterns: impl IntoIterator<Item = &'a Pattern>) -> String {
    let number = |v: f64| {
        let written = format!("{v:.8}");
        match written.trim_end_matches('0').trim_end_matches('.') {
            "-0" => "0".to_string(),
            short => short.to_string(),
        }
    };
    let mut text = String::from(";%UNITS=MM\r\n");
    for pattern in patterns {
        // These would end the name early.
        let name = pattern.name.replace([',', ';', '\r', '\n'], " ");
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if name.is_empty() { "Pattern" } else { &name };
        let kind = if pattern.is_real { "MODEL" } else { "DRAFTING" };
        text += &format!("*{name}\r\n;%TYPE={kind}\r\n");
        for f in &pattern.families {
            let (sin, cos) = f.angle.to_radians().sin_cos();
            let [along, out] = f.start;
            let start = [along * cos - out * sin, along * sin + out * cos];
            let sizes = [f.angle, start[0], start[1], f.shift, f.spacing];
            let all = sizes.iter().chain(&*f.dashes).map(|v| number(*v));
            text += &all.collect::<Vec<_>>().join(", ");
            text += "\r\n";
        }
    }
    text
}

/// Every pattern of a project, to draw with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Patterns(Arc<BTreeMap<ElementId, Pattern>>);

impl Patterns {
    /// The lines that make one up, and whether their sizes are real.
    pub fn families(&self, hatch: Hatch) -> (&[Family], bool) {
        match hatch {
            Hatch::Own(id) => match self.0.get(&id) {
                Some(own) => (&own.families, own.is_real),
                None => (&[], false),
            },
            _ => (hatch.built_in(), hatch.is_real()),
        }
    }

    /// The same for a pattern that starts somewhere and is turned.
    pub fn laid(&self, laid: &Laid, loops: &[&[Point2]], sizes: Sizes) -> Vec<[Point2; 2]> {
        let (sin, cos) = laid.turn.sin_cos();
        let to = |p: &Point2| {
            let (x, y) = (p.x - laid.at.x, p.y - laid.at.y);
            Point2::new(x * cos + y * sin, y * cos - x * sin)
        };
        let back = |p: Point2| {
            let (x, y) = (p.x * cos - p.y * sin, p.x * sin + p.y * cos);
            Point2::new(x + laid.at.x, y + laid.at.y)
        };
        let loops: Vec<Vec<_>> = loops.iter().map(|l| l.iter().map(to).collect()).collect();
        let loops: Vec<_> = loops.iter().map(|l| &l[..]).collect();
        let lines = self.lines(laid.hatch, &loops, sizes).into_iter();
        lines.map(|line| line.map(back)).collect()
    }

    /// The least distance between lines.
    pub fn closest(&self, hatch: Hatch, sizes: Sizes) -> f64 {
        let (families, is_real) = self.families(hatch);
        let unit = if is_real { sizes.real } else { sizes.paper };
        let spacings = families.iter().map(|f| f.spacing * unit);
        spacings.fold(f64::INFINITY, f64::min)
    }

    /// The lines inside some loops, where one inside another is a hole. They
    /// carry on from one shape to the next.
    pub fn lines(&self, hatch: Hatch, loops: &[&[Point2]], sizes: Sizes) -> Vec<[Point2; 2]> {
        let (families, is_real) = self.families(hatch);
        let unit = if is_real { sizes.real } else { sizes.paper };
        let mut found = vec![];
        for family in families {
            family.add(loops, unit, DOT * sizes.paper, &mut found);
        }
        found
    }
}

impl Hatch {
    /// Those that every project has.
    pub const ALL: [Self; 17] = [
        Self::None,
        Self::Diagonal,
        Self::Double,
        Self::Crossed,
        Self::Close,
        Self::Broken,
        Self::Grain,
        Self::Diamonds,
        Self::Dots,
        Self::Specks,
        Self::Earth,
        Self::Grid600,
        Self::Grid1200,
        Self::Brickwork,
        Self::Blockwork,
        Self::RoofTiles,
        Self::Cladding,
    ];

    /// Whether it is one of those always there that have the sizes of real things.
    fn is_real(self) -> bool {
        use Hatch::{Blockwork, Brickwork, Cladding, Grid600, Grid1200, RoofTiles};
        matches!(
            self,
            Grid600 | Grid1200 | Brickwork | Blockwork | RoofTiles | Cladding
        )
    }

    /// `None` for one of a project's own, which says itself.
    pub fn name(self) -> Option<&'static str> {
        Some(match self {
            Self::None => "None",
            Self::Diagonal => "Diagonal",
            Self::Double => "Double diagonal",
            Self::Crossed => "Crosshatch",
            Self::Close => "Close diagonal",
            Self::Broken => "Broken diagonal",
            Self::Grain => "Grain",
            Self::Diamonds => "Diamonds",
            Self::Dots => "Dots",
            Self::Specks => "Specks",
            Self::Earth => "Earth",
            Self::Grid600 => "Tiles 600 × 600",
            Self::Grid1200 => "Tiles 1200 × 600",
            Self::Brickwork => "Brickwork",
            Self::Blockwork => "Blockwork",
            Self::RoofTiles => "Roof tiles",
            Self::Cladding => "Boards 150",
            Self::Own(_) => return None,
        })
    }

    /// What drawings mostly have for something that looks like this.
    pub fn usual(texture: Texture) -> Self {
        match texture {
            Texture::Brick | Texture::RoofTiles | Texture::Tiles => Self::Diagonal,
            Texture::Block => Self::Crossed,
            Texture::Stone => Self::Broken,
            Texture::Concrete | Texture::Gravel => Self::Specks,
            Texture::Timber | Texture::Boards => Self::Grain,
            Texture::Plaster => Self::Dots,
            Texture::Metal => Self::Close,
            Texture::Plain | Texture::Glass | Texture::Grass | Texture::Carpet => Self::None,
        }
    }

    /// What drawings mostly have where they look at something named like this.
    pub(crate) fn usual_face(texture: Texture, words: &[&str]) -> Self {
        match texture {
            Texture::Tiles if words.contains(&"ceiling") => match words.contains(&"1200") {
                true => Self::Grid1200,
                false => Self::Grid600,
            },
            Texture::Brick => Self::Brickwork,
            Texture::Block => Self::Blockwork,
            Texture::RoofTiles => Self::RoofTiles,
            Texture::Boards if words.contains(&"cladding") => Self::Cladding,
            _ => Self::None,
        }
    }

    fn built_in(self) -> &'static [Family] {
        match self {
            Self::None | Self::Own(_) => &[],
            Self::Grid600 => const { &[whole(0.0, 600.0, 0.0), whole(90.0, 600.0, 0.0)] },
            Self::Grid1200 => const { &[whole(0.0, 600.0, 0.0), whole(90.0, 1200.0, 0.0)] },
            Self::Brickwork => {
                const {
                    &[
                        whole(0.0, 75.0, 0.0),
                        broken(90.0, 112.5, 0.0, 75.0, &[75.0, -75.0]),
                    ]
                }
            }
            Self::Blockwork => {
                const {
                    &[
                        whole(0.0, 225.0, 0.0),
                        broken(90.0, 225.0, 0.0, 225.0, &[225.0, -225.0]),
                    ]
                }
            }
            Self::RoofTiles => {
                const {
                    &[
                        whole(0.0, 200.0, 0.0),
                        broken(90.0, 150.0, 0.0, 200.0, &[200.0, -200.0]),
                    ]
                }
            }
            Self::Cladding => const { &[whole(0.0, 150.0, 0.0)] },
            Self::Diagonal => const { &[whole(45.0, 2.0, 0.0)] },
            Self::Double => const { &[whole(45.0, 3.0, 0.0), whole(45.0, 3.0, 0.7)] },
            Self::Crossed => const { &[whole(45.0, 2.5, 0.0), whole(135.0, 2.5, 0.0)] },
            Self::Close => const { &[whole(45.0, 0.8, 0.0)] },
            Self::Broken => {
                const {
                    &[
                        whole(45.0, 3.0, 0.0),
                        broken(45.0, 3.0, 1.5, 0.0, &[1.5, -0.8]),
                    ]
                }
            }
            Self::Grain => const { &[whole(70.0, 1.2, 0.0)] },
            Self::Diamonds => const { &[whole(60.0, 2.4, 0.0), whole(120.0, 2.4, 0.0)] },
            Self::Dots => const { &[broken(0.0, 0.7, 0.35, 0.57, &[0.15, -1.1])] },
            // Each way fills the squares that the other leaves.
            Self::Earth => {
                const {
                    &[
                        broken(45.0, 4.0, 0.7, 4.0, &[4.0, -4.0]),
                        broken(45.0, 4.0, 2.0, 4.0, &[4.0, -4.0]),
                        broken(45.0, 4.0, 3.3, 4.0, &[4.0, -4.0]),
                        broken(135.0, 4.0, 0.7, 4.0, &[4.0, -4.0]),
                        broken(135.0, 4.0, 2.0, 4.0, &[4.0, -4.0]),
                        broken(135.0, 4.0, 3.3, 4.0, &[4.0, -4.0]),
                    ]
                }
            }
            Self::Specks => {
                const {
                    &[
                        broken(20.0, 2.6, 0.4, 1.9, &[0.7, -4.3]),
                        broken(80.0, 3.1, 1.1, 2.3, &[0.6, -5.1]),
                        broken(140.0, 3.7, 0.2, 1.7, &[0.7, -4.7]),
                        broken(0.0, 1.9, 0.9, 1.1, &[0.15, -2.7]),
                    ]
                }
            }
        }
    }
}

impl Document {
    pub fn pattern(&self, id: ElementId) -> Result<&Pattern> {
        match self.record(id)? {
            Record::Pattern(pattern) => Ok(pattern),
            _ => Err(crate::document::wrong_kind(id, "fill pattern")),
        }
    }

    /// The project's own patterns.
    pub fn patterns(&self) -> Patterns {
        let own = self.others().filter_map(|(id, record)| match record {
            Record::Pattern(pattern) => Some((id, pattern.clone())),
            _ => None,
        });
        Patterns(Arc::new(own.collect()))
    }

    /// Enough of them to draw one.
    pub(crate) fn patterns_for(&self, hatch: Hatch) -> Patterns {
        let Hatch::Own(id) = hatch else {
            return Patterns::default();
        };
        let own = self.pattern(id).ok().map(|p| (id, p.clone()));
        Patterns(Arc::new(own.into_iter().collect()))
    }

    /// What the face of a floor, ceiling or roof is patterned with: its top, or
    /// what is seen of it from below. `None` if it is plain, or slopes.
    pub fn face_of(&self, slab: ElementId, from_below: bool) -> Option<Laid> {
        let shape = self.slab(slab).ok()?;
        if shape.profile.is_some() || shape.slopes.iter().flatten().any(Option::is_some) {
            return None;
        }
        let structure = self.structure(self.type_of(slab).ok()?).ok()?;
        let all = [structure.exterior(), structure.core(), structure.interior()];
        let mut layers = all.into_iter().flatten().filter(|l| l.thickness > 0.0);
        let layer = match from_below {
            true => layers.next_back(),
            false => layers.next(),
        };
        let hatch = self.material(layer?.material?).ok()?.coat.face;
        if hatch == Hatch::None {
            return None;
        }
        // From the middle, so that what is cut at opposite edges is alike.
        let outline = shape.loops.first()?;
        let middle = crate::dig::middle(outline);
        let [x, y] = shape.pattern.start;
        let (sin, cos) = shape.pattern.turn.sin_cos();
        Some(Laid {
            hatch,
            at: Point2::new(middle.x + x * cos - y * sin, middle.y + x * sin + y * cos),
            turn: shape.pattern.turn,
        })
    }

    /// Every pattern there is to choose from, with its name: those that are
    /// always there, then the project's own in order.
    pub fn hatches(&self) -> Vec<(Hatch, String)> {
        let usual = Hatch::ALL.iter();
        let usual = usual.filter_map(|h| Some((*h, h.name()?.to_string())));
        let own = self.patterns();
        let own = own.0.iter();
        let mut own: Vec<_> = own
            .map(|(id, p)| (Hatch::Own(*id), p.name.clone()))
            .collect();
        own.sort_by_key(|(_, name)| name.to_lowercase());
        usual.chain(own).collect()
    }

    pub fn hatch_name(&self, hatch: Hatch) -> &str {
        match hatch {
            Hatch::Own(id) => self.pattern(id).map_or("", |p| &p.name),
            _ => hatch.name().unwrap_or_default(),
        }
    }

    pub fn hatch_named(&self, name: &str) -> Option<Hatch> {
        let mut all = self.hatches().into_iter();
        let found = all.find(|(_, n)| n.eq_ignore_ascii_case(name.trim()));
        found.map(|(hatch, _)| hatch)
    }

    /// The materials and the types of region that are filled with a pattern.
    pub fn uses_of_pattern(&self, id: ElementId) -> Vec<ElementId> {
        let all = self.materials().into_iter();
        let uses = |m: &ElementId| {
            let material = self.material(*m);
            material.is_ok_and(|m| [m.coat.hatch, m.coat.face].contains(&Hatch::Own(id)))
        };
        let types = self.types_in(Category::FilledRegions).into_iter();
        let types = types.filter(|t| {
            let style = self.region_style(*t);
            style.is_ok_and(|s| s.hatch == Hatch::Own(id))
        });
        all.filter(uses).chain(types).collect()
    }

    pub(crate) fn check_hatch(&self, hatch: Hatch) -> Result<()> {
        match hatch {
            Hatch::Own(id) => self.pattern(id).map(|_| ()),
            _ => Ok(()),
        }
    }
}

impl Transaction<'_> {
    pub fn add_pattern(&mut self, pattern: Pattern) -> Result<ElementId> {
        self.check_pattern(&pattern, None)?;
        Ok(self.add(Record::Pattern(pattern)))
    }

    pub fn set_pattern(&mut self, id: ElementId, pattern: Pattern) -> Result<()> {
        self.pattern(id)?;
        self.check_pattern(&pattern, Some(id))?;
        self.write(id, Some(Record::Pattern(pattern)));
        Ok(())
    }

    fn check_pattern(&self, pattern: &Pattern, except: Option<ElementId>) -> Result<()> {
        pattern.check()?;
        let is_usual = |h: &Hatch| {
            h.name()
                .is_some_and(|n| n.eq_ignore_ascii_case(&pattern.name))
        };
        if Hatch::ALL.iter().any(is_usual) {
            return Err(Error::DuplicateName(pattern.name.clone()));
        }
        self.check_unique(&pattern.name, except, |r| matches!(r, Record::Pattern(_)))
    }
}

impl Family {
    /// Its lines inside some loops, where one inside another is a hole, for
    /// millimetres and dots so large.
    pub fn lines(&self, loops: &[&[Point2]], unit: f64, paper: f64) -> Vec<[Point2; 2]> {
        let mut found = vec![];
        self.add(loops, unit, DOT * paper, &mut found);
        found
    }

    /// `unit` is how large its millimetres are where the loops are.
    fn add(&self, loops: &[&[Point2]], unit: f64, dot: f64, found: &mut Vec<[Point2; 2]>) {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let along = |p: &Point2| p.x * cos + p.y * sin;
        let across = |p: &Point2| p.y * cos - p.x * sin;
        let spacing = self.spacing * unit;
        let [begin, offset] = self.start.map(|v| v * unit);
        let range = loops.iter().copied().flatten().map(across);
        let (low, high) = range.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
        let first = ((low - offset) / spacing).ceil();
        let last = ((high - offset) / spacing).floor();
        // Also not so if there is nothing to fill.
        let is_some = last - first < MOST && first <= last;
        if !is_some {
            return;
        }
        let step = self.dashes.iter().map(|v| v.abs()).sum::<f64>() * unit;
        let mut at = vec![];
        for i in 0..=(last - first) as u32 {
            let k = first + f64::from(i);
            let level = k * spacing + offset;
            at.clear();
            for points in loops {
                for (i, a) in points.iter().enumerate() {
                    let b = &points[(i + 1) % points.len()];
                    let (p, q) = (across(a) - level, across(b) - level);
                    if (p > 0.0) != (q > 0.0) {
                        at.push(along(a) + (along(b) - along(a)) * p / (p - q));
                    }
                }
            }
            at.sort_by(f64::total_cmp);
            let mut add = |from: f64, to: f64| {
                let place = |t: f64| Point2::new(t * cos - level * sin, t * sin + level * cos);
                if to - from > 1e-6 {
                    found.push([place(from), place(to)]);
                }
            };
            for span in at.as_chunks::<2>().0 {
                let [from, to] = *span;
                if self.dashes.is_empty() {
                    add(from, to);
                    continue;
                }
                let start = (begin + k * self.shift * unit).rem_euclid(step);
                let before = ((from - start) / step).floor();
                if (to - from) / step > MOST {
                    continue;
                }
                for i in 0..=((to - from) / step).ceil() as u32 {
                    let mut t = start + (before + f64::from(i)) * step;
                    for dash in self.dashes.iter() {
                        let end = t + dash.abs() * unit;
                        if *dash >= 0.0 {
                            add(t.max(from), end.max(t + dot).min(to));
                        }
                        t = end;
                    }
                }
            }
            if found.len() > PARTS {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(low: f64, high: f64) -> Vec<Point2> {
        let corners = [(low, low), (high, low), (high, high), (low, high)];
        corners.map(|(x, y)| Point2::new(x, y)).to_vec()
    }

    fn length(lines: &[[Point2; 2]]) -> f64 {
        let each = lines.iter().map(|[a, b]| (a.x - b.x).hypot(a.y - b.y));
        each.sum()
    }

    #[test]
    fn lines_fill_what_is_inside_and_leave_holes() {
        for far in [0.0, 3.0e8] {
            let outer = square(far, far + 1000.0);
            let hole = square(far + 200.0, far + 800.0);
            let lines =
                Patterns::default().lines(Hatch::Diagonal, &[&outer, &hole], Sizes::model(10.0));
            // As much line as there is area, for how far apart they are.
            let wanted = (1.0e6 - 0.36e6) / 20.0;
            assert!((length(&lines) / wanted - 1.0).abs() < 0.03);
            for [a, b] in &lines {
                let (x, y) = ((a.x + b.x) / 2.0 - far, (a.y + b.y) / 2.0 - far);
                let is_in = |low: f64, high: f64| [x, y].iter().all(|v| (low..high).contains(v));
                assert!(is_in(-0.1, 1000.1) && !is_in(200.1, 799.9), "{x} {y}");
                assert!(((b.x - a.x) - (b.y - a.y)).abs() < 1e-3, "at 45 degrees");
            }
        }
    }

    #[test]
    fn every_pattern_keeps_its_size_on_paper_and_has_an_end() {
        for hatch in Hatch::ALL {
            let draw = |shape: &[Point2], paper| {
                Patterns::default().lines(hatch, &[shape], Sizes::model(paper))
            };
            let shape = square(0.0, 2000.0);
            let [near, far] = [20.0, 40.0].map(|paper| draw(&shape, paper));
            if hatch == Hatch::None {
                assert!(near.is_empty());
                continue;
            }
            // Twice as far apart, so half as much.
            let ratio = length(&near) / length(&far);
            if hatch.is_real() {
                assert!((ratio - 1.0).abs() < 1e-9 && !near.is_empty(), "real sizes");
                continue;
            }
            assert!((ratio - 2.0).abs() < 0.15, "{hatch:?} {ratio}");
            for p in near.iter().flatten() {
                assert!([p.x, p.y].iter().all(|v| (-0.01..2000.01).contains(v)));
            }
            assert!(draw(&square(0.0, 1.0e9), 1.0).is_empty());
            assert!(draw(&[], 1.0).is_empty());
        }
    }

    const FILE: &str = "; Made for a test
*Courses, Bricks in a wall
;%TYPE=MODEL
0, 0, 0, 0, 75
90, 0, 0, 75, 112.5, 75, -75 ; upright joints
*Dotted
;%TYPE=DRAFTING
0,0,0,1,2,0,-2
";

    #[test]
    fn pattern_files_are_read() {
        let found = read_patterns(FILE).unwrap();
        let names: Vec<_> = found.iter().map(|p| (&*p.name, p.is_real)).collect();
        assert_eq!(names, [("Courses", true), ("Dotted", false)]);
        assert!(found.iter().all(|p| p.check().is_ok()));
        assert_eq!(found[0].families[1].shift, 75.0);
        let inches = read_patterns(&format!(";%UNITS=INCH\r\n{FILE}")).unwrap();
        assert_eq!(inches[0].families[0].spacing, 75.0 * 25.4);
        assert_eq!(found[0].scaled(25.4).families[0].spacing, 75.0 * 25.4);
        for (wrong, line) in [
            ("*A\n0,0,0", "line 2"),
            ("1,2,3,4,5", "line 1"),
            ("*A\nx,0,0,0,1", "line 2"),
        ] {
            let problem = read_patterns(wrong).unwrap_err().to_string();
            assert!(problem.contains(line), "{problem}");
        }
        assert!(read_patterns("; nothing").is_err());
        // A line that goes nowhere is no pattern that can be kept.
        assert!(read_patterns("*A\n0,0,0,0,0").unwrap()[0].check().is_err());
    }

    #[test]
    fn pattern_files_are_written_as_they_are_read() {
        let mut all = read_patterns(FILE).unwrap();
        let mut odd = Pattern::plain("Odd, with; marks", 26.565_051_177_08, 10.0 / 3.0, None);
        odd.families.push(Family {
            angle: 123.4,
            spacing: 7.5,
            start: [11.0, -4.0],
            shift: 1.25,
            dashes: vec![3.0, -1.0, 0.0, -1.0].into(),
        });
        all.push(odd);
        let text = write_patterns(&all);
        let back = read_patterns(&text).unwrap();
        assert_eq!(back.len(), all.len());
        for (a, b) in all.iter().zip(&back) {
            assert!(a.is_drawn_like(b) && a.is_real == b.is_real, "{text}");
        }
        assert_eq!(back[0].name, "Courses");
        assert_eq!(back[2].name, "Odd with marks");
        assert!(!all[0].is_drawn_like(&all[1]));
        assert!(!all[0].is_drawn_like(&all[0].scaled(2.0)));
        // Written again it is the same.
        assert_eq!(write_patterns(&back), text);
    }

    #[test]
    fn real_patterns_keep_their_size_and_dashes_their_turn() {
        let mut own = read_patterns(FILE).unwrap().into_iter();
        let mut doc = Document::new();
        let [courses, dotted] = doc
            .transact("Patterns", |t| {
                Ok([(); 2].map(|()| t.add_pattern(own.next().unwrap()).unwrap()))
            })
            .unwrap()
            .map(Hatch::Own);
        let patterns = doc.patterns();
        let wall = [(1.0, 1.0), (901.0, 1.0), (901.0, 601.0), (1.0, 601.0)];
        let wall = wall.map(|(x, y)| Point2::new(x, y));
        let near = patterns.lines(courses, &[&wall], Sizes::model(20.0));
        assert_eq!(near, patterns.lines(courses, &[&wall], Sizes::model(100.0)));
        let level = near.iter().filter(|[a, b]| (a.y - b.y).abs() < 1e-6);
        assert_eq!(level.count(), 8, "a course every 75 mm");
        // Upright joints between courses are half a brick along from the last.
        let joint = |x: f64, y: f64| {
            near.iter().any(|[a, b]| {
                (a.x - x).abs() < 1e-6
                    && (b.x - x).abs() < 1e-6
                    && a.y.min(b.y) < y
                    && y < a.y.max(b.y)
            })
        };
        assert!(joint(225.0, 40.0) && !joint(225.0, 110.0));
        assert!(joint(112.5, 110.0) && !joint(112.5, 40.0));
        // On paper it is as much smaller as everything else.
        let small = wall.map(|p| Point2::new(p.x / 50.0, p.y / 50.0));
        let small = patterns.lines(courses, &[&small], Sizes::paper(50.0));
        assert!((length(&small) * 50.0 - length(&near)).abs() < 1.0);
        let dots = patterns.lines(dotted, &[&wall], Sizes::model(10.0));
        assert!(dots.iter().all(|[a, b]| b.x - a.x < 1.5 + 1e-6));
        assert_eq!(patterns.closest(dotted, Sizes::model(10.0)), 20.0);
        assert_eq!(patterns.closest(courses, Sizes::model(10.0)), 75.0);

        // Names are only used once, and not those that are always there.
        let plain = |name: &str| Pattern::plain(name, 30.0, 4.0, Some(6.0));
        assert_eq!(plain("A").basics(), Some((30.0, 4.0, Some(6.0))));
        for taken in ["Courses", "diagonal"] {
            let added = doc.transact("Again", |t| t.add_pattern(plain(taken)));
            assert!(matches!(added, Err(Error::DuplicateName(_))), "{taken}");
        }
        // What was hatched with one that is deleted is left plain.
        let Hatch::Own(id) = courses else { panic!() };
        let brick = doc
            .transact("Brick", |t| {
                let brick = t.add_material("Brick")?;
                let mut material = t.material(brick)?.clone();
                material.coat.hatch = courses;
                t.set_material(brick, material)?;
                Ok(brick)
            })
            .unwrap();
        assert_eq!(doc.uses_of_pattern(id), [brick]);
        assert_eq!(doc.hatch_named("courses"), Some(courses));
        doc.transact("Delete", |t| t.delete(id)).unwrap();
        assert_eq!(doc.material(brick).unwrap().coat.hatch, Hatch::None);
        let mut lost = doc.material(brick).unwrap().clone();
        lost.coat.hatch = courses;
        assert!(
            doc.transact("Lost", |t| t.set_material(brick, lost))
                .is_err()
        );
    }
}
