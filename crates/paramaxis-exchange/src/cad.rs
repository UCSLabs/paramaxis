//! Drawings as DWG and DXF.
//!
//! The formats themselves are handled by `acadrust`. Nothing outside this
//! module knows that, so another library could take its place.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use acadrust::entities::hatch::{BoundaryPathFlags, PolylineEdge};
use acadrust::entities::{
    BoundaryEdge, BoundaryPath, ClipMode, EntityCommon, EntityType, Hatch, LwPolyline, LwVertex,
    Ole2Frame, OlePresentation, RasterImage, Spline, Text,
};
use acadrust::entities::{Dimension, DimensionLinear};
use acadrust::tables::{BlockRecord, DimStyle, Layer, LineType, LineTypeElement, TextStyle};
use acadrust::types::{Color as CadColor, LineWeight, Vector2, Vector3};
use acadrust::{CadDocument, DwgReader, DwgWriter, DxfReader, DxfVersion, DxfWriter};
use paramaxis_core::{CadColors, CadUnit, CadVersion};
use paramaxis_core::{
    Color, Dashes, ImportedDrawing, ImportedFill, ImportedPath, ImportedPicture, ImportedText,
    Line2, PICTURE_BYTES, PictureClip, Point2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadFormat {
    Dwg,
    Dxf,
}

impl CadFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Dwg => "dwg",
            Self::Dxf => "dxf",
        }
    }
}

/// Part of a drawing to write, in millimetres on paper.
#[derive(Debug, Clone, PartialEq)]
pub struct CadItem {
    pub layer: String,
    pub color: Color,
    pub shape: CadShape,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CadShape {
    Line {
        points: Vec<Point2>,
        closed: bool,
        /// Of the pen.
        width: f64,
        pattern: Dashes,
    },
    /// Loops inside others are holes.
    Fill { loops: Vec<Vec<Point2>> },
    Text {
        /// The left end of its baseline.
        at: Point2,
        /// Of its capitals.
        height: f64,
        /// Anticlockwise, in radians.
        angle: f64,
        text: String,
        bold: bool,
        italic: bool,
    },
}

/// One length of a dimension, in millimetres on paper.
#[derive(Debug, Clone, PartialEq)]
pub struct CadDimension {
    /// What it measures between.
    pub ends: [Point2; 2],
    /// Where its line is at those ends.
    pub line: [Point2; 2],
    pub text: String,
    /// How long it is in life, in millimetres.
    pub length: f64,
    /// Of its writing.
    pub height: f64,
    pub layer: String,
    pub color: Color,
}

/// How a drawing is written, beyond what is in it.
#[derive(Debug, Clone, Default)]
pub struct CadOptions {
    pub colors: CadColors,
    pub unit: CadUnit,
    pub version: CadVersion,
    /// The colour that everything on a layer is, by the name of the layer, where
    /// it is not each thing's own.
    pub layer_colors: BTreeMap<String, u8>,
}

/// A drawing to write: what is in it, the dimension each of those is part of, if
/// any, and the dimensions.
#[derive(Debug, Clone, Default)]
pub struct CadFile {
    pub items: Vec<CadItem>,
    pub parts: Vec<Option<usize>>,
    pub dimensions: Vec<CadDimension>,
}

/// The style of letters that are bold or italic, which says what font they are
/// in. It is the one that the widths of words are worked out for.
fn text_style(bold: bool, italic: bool) -> TextStyle {
    let (name, file, flags) = match (bold, italic) {
        (false, false) => ("Arial", "arial.ttf", 0),
        (true, false) => ("Arial Bold", "arialbd.ttf", 0x0200_0000),
        (false, true) => ("Arial Italic", "ariali.ttf", 0x0100_0000),
        (true, true) => ("Arial Bold Italic", "arialbi.ttf", 0x0300_0000),
    };
    let mut style = TextStyle::new(name);
    style.font_file = file.into();
    style.true_type_font = "Arial".into();
    // Swiss, with letters of different widths.
    style.true_type_font_flags = 34 | flags;
    style
}

/// What each pattern in a drawing goes by in CAD files, which have names of
/// their own for the usual ones.
fn line_types(items: &[CadItem]) -> Vec<(Dashes, String)> {
    let mut found: Vec<(Dashes, String)> = vec![
        (Dashes::DASHED, "DASHED".into()),
        (Dashes::LONG, "LONGDASHED".into()),
        (Dashes::DOTTED, "DOTTED".into()),
        (Dashes::CENTRE, "CENTRE".into()),
    ];
    for item in items {
        let CadShape::Line { pattern, .. } = &item.shape else {
            continue;
        };
        if pattern.is_solid() || found.iter().any(|(d, _)| d == pattern) {
            continue;
        }
        let plain = |c: char| if c.is_ascii_alphanumeric() { c } else { '_' };
        let name: String = pattern.name.to_uppercase().chars().map(plain).collect();
        // These mean something else to CAD programs.
        let name = match name.as_str() {
            "BYLAYER" | "BYBLOCK" | "CONTINUOUS" => format!("{name}_"),
            _ => name,
        };
        let taken = |n: &String| found.iter().any(|(_, other)| other == n);
        let mut names = (2..).map(|n| format!("{name}_{n}"));
        let name = match taken(&name) {
            true => names.find(|n| !taken(n)).unwrap_or_default(),
            false => name,
        };
        found.push((*pattern, name));
    }
    found
}

/// Writes a drawing at `scale` times its size on paper, so that a plan can be
/// its real size. Pens keep their widths.
pub fn write_cad(items: &[CadItem], scale: f64, format: CadFormat) -> Result<Vec<u8>, String> {
    let file = CadFile {
        items: items.to_vec(),
        ..CadFile::default()
    };
    write_cad_with(&file, scale, format, &CadOptions::default())
}

/// The same with dimensions, in the units, colours and version that are asked
/// for.
pub fn write_cad_with(
    file: &CadFile,
    scale: f64,
    format: CadFormat,
    options: &CadOptions,
) -> Result<Vec<u8>, String> {
    let failed = |e: acadrust::error::DxfError| e.to_string();
    let items = &file.items;
    let version = match options.version {
        CadVersion::Of2018 => DxfVersion::AC1032,
        CadVersion::Of2013 => DxfVersion::AC1027,
        CadVersion::Of2010 => DxfVersion::AC1024,
        CadVersion::Of2007 => DxfVersion::AC1021,
    };
    let mut doc = CadDocument::with_version(version);
    doc.header.insertion_units = options.unit.code();
    // From millimetres on paper to units of the file.
    let scale = scale / options.unit.millimetres();
    let line_types = line_types(items);
    for (dashes, name) in &line_types {
        if doc.line_types.get(name).is_none() {
            let mut kind = LineType::new(name);
            kind.description = dashes.name.into();
            for (i, length) in dashes.paper.iter().enumerate() {
                let length = f64::from(*length);
                kind.pattern_length += length;
                kind.add_element(match i % 2 {
                    0 => LineTypeElement::dash(length),
                    _ => LineTypeElement::space(length),
                });
            }
            doc.line_types.add(kind).map_err(failed)?;
        }
    }
    let names = items.iter().map(|i| i.layer.as_str());
    let names = names.chain(file.dimensions.iter().map(|d| d.layer.as_str()));
    let names: std::collections::BTreeSet<&str> = names.collect();
    for name in names.into_iter().filter(|n| *n != "0") {
        let mut layer = Layer::new(name);
        if let Some(index) = options.layer_colors.get(name) {
            layer.color = CadColor::Index(*index);
        }
        doc.layers.add(layer).map_err(failed)?;
    }
    let color_of = |layer: &str, color: Color| {
        let Color { r, g, b } = color;
        match (options.layer_colors.contains_key(layer), (r, g, b)) {
            (true, _) => CadColor::ByLayer,
            // Black on white paper, and white on a black screen.
            (false, (0..=40, 0..=40, 0..=40)) => CadColor::Index(7),
            (false, _) => match options.colors {
                CadColors::True => CadColor::Rgb { r, g, b },
                CadColors::Index => CadColor::Index(
                    u8::try_from(CadColor::Rgb { r, g, b }.approximate_index()).unwrap_or(7),
                ),
            },
        }
    };
    // What each dimension is drawn with, which CAD programs show as it is.
    let mut blocks = vec![];
    if !file.dimensions.is_empty() {
        let mut style = DimStyle::new("Paramaxis");
        let height = file.dimensions.iter().map(|d| d.height).fold(0.0, f64::max);
        style.dimtxt = height * scale;
        style.dimtsz = 1.2 * scale;
        style.dimasz = 1.2 * scale;
        style.dimexo = 2.0 * scale;
        style.dimexe = 2.0 * scale;
        style.dimgap = 0.5 * scale;
        style.dimtad = 1;
        style.dimtih = false;
        style.dimtoh = false;
        style.dimtxsty = text_style(false, false).name;
        if doc.text_styles.get(&style.dimtxsty).is_none() {
            doc.text_styles
                .add(text_style(false, false))
                .map_err(failed)?;
        }
        doc.dim_styles.add(style).map_err(failed)?;
        for i in 0..file.dimensions.len() {
            let mut block = BlockRecord::new(format!("*D{}", i + 1));
            block.flags.anonymous = true;
            block.handle = doc.allocate_handle();
            block.block_entity_handle = doc.allocate_handle();
            block.block_end_handle = doc.allocate_handle();
            blocks.push(block.handle);
            doc.block_records.add(block).map_err(failed)?;
        }
    }
    let mut looks = std::collections::BTreeSet::new();
    for item in items {
        if let CadShape::Text { bold, italic, .. } = item.shape
            && looks.insert((bold, italic))
            && doc
                .text_styles
                .get(&text_style(bold, italic).name)
                .is_none()
        {
            let style = text_style(bold, italic);
            doc.text_styles.add(style).map_err(failed)?;
        }
    }
    let parts = file.parts.iter().copied().chain(std::iter::repeat(None));
    for (item, part) in items.iter().zip(parts) {
        let mut common = EntityCommon::new();
        common.layer = item.layer.clone();
        common.color = color_of(&item.layer, item.color);
        if let Some(block) = part.and_then(|p| blocks.get(p)) {
            common.owner_handle = *block;
        }
        let entity = match &item.shape {
            CadShape::Line {
                points,
                closed,
                width,
                pattern,
            } => {
                common.line_weight = LineWeight::from_value(pen(*width));
                if let Some((_, name)) = line_types.iter().find(|(d, _)| d == pattern) {
                    common.linetype = name.clone();
                    common.linetype_scale = scale;
                }
                let vertices = points
                    .iter()
                    .map(|p| LwVertex::from_coords(p.x * scale, p.y * scale));
                EntityType::LwPolyline(LwPolyline {
                    common,
                    vertices: vertices.collect(),
                    is_closed: *closed,
                    ..LwPolyline::new()
                })
            }
            CadShape::Fill { loops } => {
                let mut hatch = Hatch::solid();
                hatch.common = common;
                for points in loops {
                    let flags = BoundaryPathFlags::from_bits(
                        BoundaryPathFlags::EXTERNAL.bits() | BoundaryPathFlags::POLYLINE.bits(),
                    );
                    let mut path = BoundaryPath::with_flags(flags);
                    let corners = points.iter();
                    let corners = corners.map(|p| Vector2::new(p.x * scale, p.y * scale));
                    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
                        corners.collect(),
                        true,
                    )));
                    hatch.add_path(path);
                }
                EntityType::Hatch(Box::new(hatch))
            }
            CadShape::Text {
                at,
                height,
                angle,
                text,
                bold,
                italic,
            } => {
                let at = Vector3::new(at.x * scale, at.y * scale, 0.0);
                let text = Text::with_value(text.replace('%', "%%%"), at)
                    .with_height(height * scale)
                    .with_rotation(*angle);
                let style = text_style(*bold, *italic).name;
                EntityType::Text(Text {
                    common,
                    style,
                    ..text
                })
            }
        };
        doc.add_entity(entity).map_err(failed)?;
    }
    let at = |q: Point2| Vector3::new(q.x * scale, q.y * scale, 0.0);
    for (dimension, block) in file.dimensions.iter().zip(&blocks) {
        let [a, b] = dimension.line;
        let angle = (b.y - a.y).atan2(b.x - a.x);
        let mut made =
            DimensionLinear::rotated(at(dimension.ends[0]), at(dimension.ends[1]), angle);
        made.definition_point = at(b);
        let base = &mut made.base;
        base.common.layer = dimension.layer.clone();
        base.common.color = color_of(&dimension.layer, dimension.color);
        base.style_name = "Paramaxis".into();
        base.block_name = doc
            .block_records
            .iter()
            .find(|r| r.handle == *block)
            .map(|r| r.name.clone())
            .unwrap_or_default();
        base.actual_measurement = dimension.length / options.unit.millimetres();
        base.set_text_override(Some(dimension.text.replace('%', "%%%")));
        // Above the middle of its line, as on paper.
        let (sin, cos) = angle.sin_cos();
        let up = dimension.height * 1.1;
        let middle = Point2::new((a.x + b.x) / 2.0 - sin * up, (a.y + b.y) / 2.0 + cos * up);
        base.text_middle_point = at(middle);
        base.text_rotation = angle;
        base.text_user_positioned = true;
        doc.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(made))))
            .map_err(failed)?;
    }
    match format {
        CadFormat::Dwg => DwgWriter::write_to_vec(&doc),
        CadFormat::Dxf => DxfWriter::new(&doc).write_to_vec(),
    }
    .map_err(failed)
}

/// The nearest width that pens come in, in hundredths of a millimetre.
fn pen(width: f64) -> i16 {
    const PENS: [i16; 24] = [
        0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158,
        200, 211,
    ];
    let off = |pen: &i16| (f64::from(*pen) - width * 100.0).abs();
    let nearest = PENS.into_iter().min_by(|a, b| off(a).total_cmp(&off(b)));
    nearest.unwrap_or(25)
}

// ---- Reading ----

/// Line work read from a file, and anything the reader should be told about it.
#[derive(Debug, Clone)]
pub struct CadDrawing {
    pub drawing: ImportedDrawing,
    pub notes: Vec<String>,
}

/// More than anyone could mean to trace over. Blocks inside blocks can make a
/// small file enormous.
const MOST: usize = 400_000;

/// Reads everything visible in a file's model space, flattened into plan.
pub fn read_cad(bytes: Vec<u8>, name: &str) -> Result<CadDrawing, String> {
    read(bytes, name, None)
}

/// Gives the contents of a picture as a PNG or JPEG file, from what a drawing
/// says is the path of its own one, or says why it cannot.
pub type FindPicture<'a> = &'a dyn Fn(PictureFrom) -> Result<Vec<u8>, String>;

/// Where a picture in a drawing is.
#[derive(Debug, Clone, Copy)]
pub enum PictureFrom<'a> {
    /// In a file of its own, by the path that the drawing gives.
    Path(&'a str),
    /// In the drawing: what would be in a file of its own.
    Within(&'a [u8]),
}

/// The same with the pictures in it, whose files are apart from it.
pub fn read_cad_with(bytes: Vec<u8>, name: &str, find: FindPicture) -> Result<CadDrawing, String> {
    read(bytes, name, Some(find))
}

fn read(bytes: Vec<u8>, name: &str, find: Option<FindPicture>) -> Result<CadDrawing, String> {
    // Files can be damaged in ways that the library does not expect.
    let read = catch_unwind(AssertUnwindSafe(|| {
        let doc = if bytes.starts_with(b"AC10") {
            DwgReader::from_stream(Cursor::new(bytes)).read()
        } else {
            DxfReader::from_reader(Cursor::new(bytes)).and_then(DxfReader::read)
        };
        doc.map_err(|e| e.to_string())
            .and_then(|doc| Reader::read(&doc, name, find))
    }));
    read.unwrap_or_else(|_| Err("the file is damaged".into()))
}

/// Which part of a picture shows, if not all of it. Drawings give that in dots
/// from the middle of the one at the top left.
fn clip_of(image: &RasterImage) -> Option<PictureClip> {
    let (w, h) = (image.size.x, image.size.y);
    let given = &image.clip_boundary;
    if !image.clipping_enabled || !(w > 0.0 && h > 0.0) {
        return None;
    }
    let is_hole = given.clip_mode == ClipMode::Inside;
    let mut corners: Vec<_> = given.vertices.iter().map(|v| (v.x, v.y)).collect();
    if let [a, b] = corners[..] {
        let is_whole = (a.0 - b.0).abs() >= w - 1.5 && (a.1 - b.1).abs() >= h - 1.5;
        if is_whole && !is_hole {
            return None;
        }
        corners = vec![a, (b.0, a.1), b, (a.0, b.1)];
    }
    if corners.len() > 1 && corners.first() == corners.last() {
        corners.pop();
    }
    let share = |(x, y): (f64, f64)| Point2::new((x + 0.5) / w, 1.0 - (y + 0.5) / h);
    let outline: Vec<_> = corners.into_iter().map(share).collect();
    let usable = outline.iter().all(|q| q.x.abs() < 1e6 && q.y.abs() < 1e6);
    (outline.len() > 2 && usable).then_some(PictureClip { outline, is_hole })
}

/// A whole BMP file of what is kept without the start of one.
fn with_header(bits: Vec<u8>) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(bits.get(at..at + 4)?.try_into().ok()?));
    let header = long(0).filter(|h| (40..=124).contains(h))?;
    let depth = u16::from_le_bytes(bits.get(14..16)?.try_into().ok()?);
    let colors = match (long(32)?, depth) {
        (0, 1..=8) => 1 << depth,
        (n, _) => n.min(256),
    };
    // Where each colour is in a dot comes after the shortest header.
    let masks = if header == 40 && long(16)? == 3 {
        12
    } else {
        0
    };
    let size = u32::try_from(bits.len()).ok()?.checked_add(14)?;
    let mut file = b"BM".to_vec();
    for part in [size, 0, 14 + header + masks + colors * 4] {
        file.extend(part.to_le_bytes());
    }
    file.extend(bits);
    Some(file)
}

struct Reader<'a> {
    doc: &'a CadDocument,
    /// Millimetres in a unit of the file.
    scale: f64,
    drawing: ImportedDrawing,
    layers: HashMap<String, usize>,
    skipped: BTreeMap<&'static str, usize>,
    too_many: bool,
    find: Option<FindPicture<'a>>,
    /// What each path gave, as a drawing can have a picture many times.
    found: HashMap<String, Option<Arc<[u8]>>>,
    problems: Vec<String>,
}

impl<'a> Reader<'a> {
    fn read(
        doc: &'a CadDocument,
        name: &str,
        find: Option<FindPicture<'a>>,
    ) -> Result<CadDrawing, String> {
        let mut notes = vec![];
        let scale = match doc.header.insertion_units {
            1 => 25.4,
            2 => 304.8,
            3 => 1_609_344.0,
            4 => 1.0,
            5 => 10.0,
            6 => 1000.0,
            7 => 1e6,
            10 => 914.4,
            14 => 100.0,
            _ => {
                notes.push("it does not say what its units are, so they are taken as mm".into());
                1.0
            }
        };
        let name = name.trim();
        let mut reader = Self {
            doc,
            scale,
            drawing: ImportedDrawing {
                name: if name.is_empty() { "Drawing" } else { name }.into(),
                ..Default::default()
            },
            layers: HashMap::new(),
            skipped: BTreeMap::new(),
            too_many: false,
            find,
            found: HashMap::new(),
            problems: vec![],
        };
        for entity in doc.model_space_entities() {
            reader.entity(entity, 0);
        }
        notes.append(&mut reader.problems);
        if reader.drawing.is_empty() {
            return Err("there is nothing in it that can be shown in a plan".into());
        }
        if reader.move_near() {
            notes.push("moved near the origin from a long way off".into());
        }
        if reader.too_many {
            notes.push(format!("only the first {MOST} lines were kept"));
        }
        if !reader.skipped.is_empty() {
            let skipped = reader.skipped.iter().map(|(kind, n)| format!("{n} {kind}"));
            let skipped: Vec<_> = skipped.collect();
            notes.push(format!("left out: {}", skipped.join(", ").to_lowercase()));
        }
        Ok(CadDrawing {
            drawing: reader.drawing,
            notes,
        })
    }

    /// Brings a drawing at map coordinates back to where there is precision.
    fn move_near(&mut self) -> bool {
        let points = self.drawing.points();
        let x = points.map(|p| p.x).fold(f64::MAX, f64::min);
        let y = self.drawing.points().map(|p| p.y).fold(f64::MAX, f64::min);
        if x.hypot(y) < 1e6 {
            return false;
        }
        let paths = self.drawing.paths.iter_mut().flat_map(|p| &mut p.points);
        let fills = self.drawing.fills.iter_mut();
        let fills = fills.flat_map(|f| f.loops.iter_mut().flatten());
        for p in paths
            .chain(fills)
            .chain(self.drawing.texts.iter_mut().map(|t| &mut t.at))
            .chain(self.drawing.pictures.iter_mut().map(|p| &mut p.corner))
        {
            *p = Point2::new(p.x - x, p.y - y);
        }
        self.drawing.origin = Point2::new(x, y);
        true
    }

    /// The layer and colour of something. `None` if it is not shown.
    fn look(&mut self, common: &EntityCommon) -> Option<(usize, Color)> {
        let layer = self.doc.layers.get(&common.layer);
        if common.invisible || layer.is_some_and(|l| !l.is_visible()) {
            return None;
        }
        let color = match common.color {
            CadColor::ByLayer => layer.and_then(|l| l.color.rgb()),
            own => own.rgb(),
        };
        let (r, g, b) = color.unwrap_or((0, 0, 0));
        // What is white on a black screen is black on white paper.
        let color = match r.min(g).min(b) {
            230.. => Color { r: 0, g: 0, b: 0 },
            _ => Color { r, g, b },
        };
        let next = self.layers.len();
        let index = *self.layers.entry(common.layer.clone()).or_insert(next);
        if index == self.drawing.layers.len() {
            self.drawing.layers.push(common.layer.clone());
        }
        Some((index, color))
    }

    fn point(&self, p: Vector3) -> Point2 {
        Point2::new(p.x * self.scale, p.y * self.scale)
    }

    fn picture(&mut self, image: &RasterImage) {
        let Some((layer, _)) = self.look(&image.common).filter(|_| image.is_visible()) else {
            return;
        };
        let path = &image.file_path;
        // It may have been made on another kind of computer.
        let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
        let Some(find) = self.find else { return };
        let problems = &mut self.problems;
        let found = self.found.entry(path.clone()).or_insert_with(|| {
            let found = find(PictureFrom::Path(path)).and_then(|file| match file.len() {
                0 => Err("its file is empty".into()),
                n if n > PICTURE_BYTES => Err("its file is too large".into()),
                _ => Ok(file),
            });
            found
                .map_err(|e| problems.push(format!("left out the picture {name}: {e}")))
                .map(Arc::from)
                .ok()
        });
        let Some(file) = found.clone() else { return };
        let side = |v: Vector3, pixels: f64| {
            Point2::new(v.x * pixels * self.scale, v.y * pixels * self.scale)
        };
        let picture = ImportedPicture {
            layer,
            name: name.into(),
            corner: self.point(image.insertion_point),
            across: side(image.u_vector, image.size.x),
            up: side(image.v_vector, image.size.y),
            file,
            clip: clip_of(image),
        };
        self.keep_picture(picture);
    }

    /// One that is in the drawing itself.
    fn embedded(&mut self, frame: &Ole2Frame) {
        let Some((layer, _)) = self.look(&frame.common) else {
            return;
        };
        let Some(find) = self.find else { return };
        let unreadable = || "it is not kept there as a picture".to_string();
        let file = match frame.presentation() {
            Some(OlePresentation::Raster(file)) => Ok(file),
            Some(OlePresentation::Dib(bits)) => with_header(bits).ok_or_else(unreadable),
            _ => Err(unreadable()),
        };
        let file = file.and_then(|file| find(PictureFrom::Within(&file)));
        let file = file.and_then(|file| match file.len() {
            n if n > PICTURE_BYTES => Err("it is too large".into()),
            _ => Ok(file),
        });
        let file = match file {
            Ok(file) => file,
            Err(why) => {
                let problem = format!("left out something embedded in it: {why}");
                if !self.problems.contains(&problem) {
                    self.problems.push(problem);
                }
                return;
            }
        };
        let corners = [frame.upper_left_corner, frame.lower_right_corner];
        let [a, b] = corners.map(|c| self.point(c));
        let low = Point2::new(a.x.min(b.x), a.y.min(b.y));
        self.keep_picture(ImportedPicture {
            layer,
            name: "Embedded".into(),
            corner: low,
            across: Point2::new((a.x - b.x).abs(), 0.0),
            up: Point2::new(0.0, (a.y - b.y).abs()),
            file: file.into(),
            clip: None,
        });
    }

    fn keep_picture(&mut self, picture: ImportedPicture) {
        let (a, u) = (picture.across, picture.up);
        let area = (a.x * u.y - a.y * u.x).abs();
        if area.is_finite() && area > 1e-6 && self.drawing.pictures.len() < 1000 {
            self.drawing.pictures.push(picture);
        }
    }

    fn path(&mut self, common: &EntityCommon, points: Vec<Point2>, bulges: Vec<f64>) {
        let Some((layer, color)) = self.look(common) else {
            return;
        };
        if self.drawing.paths.len() >= MOST {
            self.too_many = true;
            return;
        }
        // More than a point can be, and all of it somewhere.
        let usable = points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            && bulges.iter().all(|b| b.abs() <= 50.0);
        let moves = points.windows(2).any(|w| w[0] != w[1]);
        if usable && moves {
            let width = self.pen(common);
            let straight = bulges.iter().all(|b| *b == 0.0);
            self.drawing.paths.push(ImportedPath {
                layer,
                color,
                points,
                bulges: if straight { vec![] } else { bulges },
                width,
            });
        }
    }

    /// How wide the pen is for something, if the file says.
    fn pen(&self, common: &EntityCommon) -> Option<f64> {
        let layer = || Some(self.doc.layers.get(&common.layer)?.line_weight);
        let weight = match common.line_weight {
            LineWeight::ByLayer => layer()?,
            own => own,
        };
        match weight {
            // The thinnest there is.
            LineWeight::Value(0) => Some(0.05),
            LineWeight::Value(hundredths @ 1..=211) => Some(f64::from(hundredths) / 100.0),
            _ => None,
        }
    }

    fn fill(&mut self, common: &EntityCommon, mut loops: Vec<Vec<Point2>>) {
        for points in &mut loops {
            points.dedup();
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
        }
        loops.retain(|l| l.len() > 2 && l.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        let Some((layer, color)) = self.look(common).filter(|_| !loops.is_empty()) else {
            return;
        };
        if self.drawing.fills.len() >= MOST {
            self.too_many = true;
            return;
        }
        // White by name is black on paper, but white itself covers things up.
        let color = match common.color {
            CadColor::Rgb { r, g, b } => Color { r, g, b },
            _ => color,
        };
        self.drawing.fills.push(ImportedFill {
            layer,
            color,
            loops,
        });
    }

    /// Fills a line as wide as it is drawn, which is not how wide a pen is.
    /// `widths` are those of its ends for each length.
    fn widen(
        &mut self,
        common: &EntityCommon,
        vertices: &[(Vector3, f64)],
        widths: &[[f64; 2]],
        closed: bool,
    ) {
        if !widths.iter().flatten().any(|w| *w > 0.0) {
            return;
        }
        let count = vertices.len();
        let lengths = if closed {
            count
        } else {
            count.saturating_sub(1)
        };
        let even = widths.iter().take(lengths).flatten();
        let even = even.clone().all(|w| *w == widths[0][0]);
        let mut line = vec![];
        for i in 0..lengths {
            let (a, bulge) = vertices[i];
            let [a, b] = [a, vertices[(i + 1) % count].0].map(|p| self.point(p));
            let points = Line2::arc(a, b, bulge.clamp(-50.0, 50.0)).points();
            if even {
                line.extend(points);
                continue;
            }
            let last = (points.len() - 1) as f64;
            let half = |n: usize| {
                let [from, to] = widths[i].map(|w| w * self.scale / 2.0);
                from + (to - from) * n as f64 / last
            };
            let sides = [1.0, -1.0].map(|side| beside(&points, |n| half(n) * side, false));
            let [mut left, right] = sides;
            left.extend(right.into_iter().rev());
            self.fill(common, vec![left]);
        }
        if even {
            line.dedup();
            if closed && line.first() == line.last() {
                line.pop();
            }
            let half = widths[0][0] * self.scale / 2.0;
            let [mut left, right] = [half, -half].map(|by| beside(&line, |_| by, closed));
            let loops = match closed {
                true => vec![left, right],
                false => {
                    left.extend(right.into_iter().rev());
                    vec![left]
                }
            };
            self.fill(common, loops);
        }
    }

    fn hatch(&mut self, hatch: &Hatch) {
        if hatch.is_solid || hatch.gradient_color.enabled {
            let loops = hatch.paths.iter().map(round);
            let place = |p: Vector2| self.point(facing(hatch.normal, Vector3::new(p.x, p.y, 0.0)));
            let loops = loops.map(|l| l.into_iter().map(place).collect());
            let loops = loops.collect();
            return self.fill(&hatch.common, loops);
        }
        // So fine that it would take more lines than it is worth.
        let points: Vec<_> = hatch.paths.iter().flat_map(round).collect();
        let reach = |of: fn(&Vector2) -> f64| {
            let all = points.iter().map(of);
            all.clone().fold(f64::MIN, f64::max) - all.fold(f64::MAX, f64::min)
        };
        let across = reach(|p| p.x).hypot(reach(|p| p.y));
        let lines = hatch.pattern.lines.iter().map(|line| {
            let (sin, cos) = line.angle.sin_cos();
            let apart = (line.offset.y * cos - line.offset.x * sin).abs();
            let dashes: f64 = line.dash_lengths.iter().map(|d| d.abs()).sum();
            let each = match dashes > 0.0 {
                true => across / dashes * line.dash_lengths.len() as f64,
                false => 1.0,
            };
            across / apart * each.max(1.0)
        });
        let many: f64 = lines.sum();
        if !(many > 0.0 && many < 50_000.0) {
            *self.skipped.entry("hatches").or_default() += 1;
            return;
        }
        for part in EntityType::Hatch(Box::new(hatch.clone())).explode() {
            if let EntityType::Line(_) = part {
                self.entity(&part, 12);
            }
        }
    }

    /// Points with how much each length after them bulges.
    fn polyline(&mut self, common: &EntityCommon, vertices: Vec<(Vector3, f64)>, closed: bool) {
        let mut points: Vec<_> = vertices.iter().map(|(p, _)| self.point(*p)).collect();
        let mut bulges: Vec<_> = vertices.iter().map(|(_, b)| *b).collect();
        match points.first() {
            Some(first) if closed => points.push(*first),
            _ => drop(bulges.pop()),
        }
        self.path(common, points, bulges);
    }

    fn arc(&mut self, common: &EntityCommon, ends: [Vector3; 3]) {
        let [a, middle, b] = ends.map(|p| self.point(p));
        let line = Line2::through(a, middle, b);
        self.path(common, vec![line.start, line.end], vec![line.bulge]);
    }

    fn entity(&mut self, entity: &EntityType, depth: usize) {
        match entity {
            EntityType::Line(line) => {
                let ends = [line.start, line.end].map(|p| self.point(p)).to_vec();
                self.path(&line.common, ends, vec![0.0]);
            }
            EntityType::Arc(arc) => self.arc(
                &arc.common,
                [
                    arc.start_point_wcs(),
                    arc.midpoint_wcs(),
                    arc.end_point_wcs(),
                ],
            ),
            EntityType::Circle(circle) => {
                let centre = facing(circle.normal, circle.center);
                let side = |by: f64| (Vector3::new(centre.x + by, centre.y, 0.0), 1.0);
                let sides = vec![side(circle.radius), side(-circle.radius)];
                self.polyline(&circle.common, sides, true);
            }
            EntityType::Ellipse(e) => {
                let minor = e.normal.cross(&e.major_axis) * e.minor_axis_ratio;
                let mut sweep = e.end_parameter - e.start_parameter;
                if sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                let on = (0..=48).map(|i| {
                    let angle = e.start_parameter + sweep * f64::from(i) / 48.0;
                    let (sin, cos) = angle.sin_cos();
                    (e.center + e.major_axis * cos + minor * sin, 0.0)
                });
                self.polyline(&e.common, on.collect(), false);
            }
            EntityType::LwPolyline(p) => {
                let turn = if p.normal.z < 0.0 { -1.0 } else { 1.0 };
                let vertices = p.vertices.iter().map(|v| {
                    let at = Vector3::new(v.location.x, v.location.y, 0.0);
                    (facing(p.normal, at), v.bulge * turn)
                });
                let vertices: Vec<_> = vertices.collect();
                let widths = p.vertices.iter().map(|v| match p.constant_width > 0.0 {
                    true => [p.constant_width; 2],
                    false => [v.start_width, v.end_width],
                });
                self.widen(
                    &p.common,
                    &vertices,
                    &widths.collect::<Vec<_>>(),
                    p.is_closed,
                );
                self.polyline(&p.common, vertices, p.is_closed);
            }
            EntityType::Polyline2D(p) => {
                let turn = if p.normal.z < 0.0 { -1.0 } else { 1.0 };
                let vertices = p.vertices.iter();
                let vertices = vertices.map(|v| (facing(p.normal, v.location), v.bulge * turn));
                let vertices: Vec<_> = vertices.collect();
                let widths = p.vertices.iter().map(|v| [v.start_width, v.end_width]);
                self.widen(
                    &p.common,
                    &vertices,
                    &widths.collect::<Vec<_>>(),
                    p.is_closed(),
                );
                self.polyline(&p.common, vertices, p.is_closed());
            }
            EntityType::Polyline(p) => {
                let vertices = p.vertices.iter().map(|v| (v.location, 0.0));
                self.polyline(&p.common, vertices.collect(), p.flags.is_closed());
            }
            EntityType::Polyline3D(p) => {
                let vertices = p.vertices.iter().map(|v| (v.position, 0.0));
                self.polyline(&p.common, vertices.collect(), p.flags.closed);
            }
            EntityType::Spline(s) => {
                let points = along(s).into_iter().map(|p| (p, 0.0));
                self.polyline(&s.common, points.collect(), false);
            }
            EntityType::Solid(s) => {
                // Its last two corners are the other way round.
                let corners = [
                    s.first_corner,
                    s.second_corner,
                    s.fourth_corner,
                    s.third_corner,
                ];
                let corners = corners.map(|p| (facing(s.normal, p), 0.0));
                let filled = corners.map(|(p, _)| self.point(p)).to_vec();
                self.fill(&s.common, vec![filled]);
                self.polyline(&s.common, corners.to_vec(), true);
            }
            EntityType::Face3D(f) => {
                let corners = [
                    f.first_corner,
                    f.second_corner,
                    f.third_corner,
                    f.fourth_corner,
                ];
                let corners = corners.map(|p| (p, 0.0));
                self.polyline(&f.common, corners.to_vec(), true);
            }
            EntityType::Text(t) => {
                let at = facing(t.normal, t.insertion_point);
                self.text(&t.common, at, t.height, t.rotation, &plain(&t.value));
            }
            EntityType::AttributeEntity(a) if !a.flags.invisible => {
                let at = facing(a.normal, a.insertion_point);
                self.text(&a.common, at, a.height, a.rotation, &plain(&a.value));
            }
            EntityType::MText(m) => {
                let text = formatted(&m.value);
                let lines: Vec<_> = text.lines().collect();
                let step = m.height * 1.6;
                let (across, down) = match m.attachment_point as i16 {
                    n @ 1..=9 => ((n - 1) % 3, (n - 1) / 3),
                    _ => (0, 0),
                };
                let above = (lines.len().saturating_sub(1)) as f64 * step + m.height;
                let first = match down {
                    0 => -m.height,
                    1 => above / 2.0 - m.height,
                    _ => above - m.height,
                };
                for (i, line) in lines.iter().enumerate() {
                    // Near enough, without knowing the font.
                    let width = line.chars().count() as f64 * m.height * 0.75;
                    let x = -width * f64::from(across) / 2.0;
                    let y = first - i as f64 * step;
                    let (sin, cos) = m.rotation.sin_cos();
                    let offset = Vector3::new(x * cos - y * sin, x * sin + y * cos, 0.0);
                    let at = m.insertion_point + offset;
                    self.text(&m.common, at, m.height, m.rotation, line);
                }
            }
            EntityType::Insert(insert) if depth < 12 => {
                if self
                    .doc
                    .layers
                    .get(&insert.common.layer)
                    .is_some_and(|l| l.is_frozen())
                {
                    return;
                }
                let Some(inner) = insert.block_entities_from_document(self.doc) else {
                    *self.skipped.entry("references to other files").or_default() += 1;
                    return;
                };
                let mut one = insert.clone();
                (one.column_count, one.row_count) = (1, 1);
                for at in insert.array_points().into_iter().take(10_000) {
                    if self.too_many {
                        return;
                    }
                    one.insert_point = at;
                    for part in one.explode(&inner) {
                        self.entity(&part, depth + 1);
                    }
                }
                for attribute in &insert.attributes {
                    self.entity(&EntityType::AttributeEntity(attribute.clone()), depth + 1);
                }
            }
            EntityType::Dimension(d) if depth < 12 => {
                // Programs keep a picture of each one, already in place.
                let name = &d.base().block_name;
                let picture: Vec<_> = self.doc.entities_in_block(name).collect();
                if picture.is_empty() {
                    *self.skipped.entry("dimensions").or_default() += 1;
                }
                for part in picture {
                    self.entity(part, depth + 1);
                }
            }
            EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::Seqend(_) => {}
            EntityType::AttributeDefinition(_) | EntityType::AttributeEntity(_) => {}
            EntityType::Viewport(_) | EntityType::Point(_) => {}
            EntityType::Hatch(hatch) => self.hatch(hatch),
            EntityType::RasterImage(image) if self.find.is_some() => self.picture(image),
            EntityType::Ole2Frame(frame) if self.find.is_some() => self.embedded(frame),
            other => {
                *self
                    .skipped
                    .entry(other.as_entity().entity_type())
                    .or_default() += 1
            }
        }
    }

    fn text(&mut self, common: &EntityCommon, at: Vector3, height: f64, angle: f64, text: &str) {
        let text = text.trim();
        let (at, height) = (self.point(at), height * self.scale);
        let usable = at.x.is_finite() && at.y.is_finite() && height.is_finite() && height > 0.0;
        if text.is_empty() || !usable || !angle.is_finite() {
            return;
        }
        if let Some((layer, color)) = self.look(common) {
            self.drawing.texts.push(ImportedText {
                layer,
                color,
                at,
                height,
                angle,
                text: text.into(),
            });
        }
    }
}

/// The points some way to the left of those of a line, with sharp corners.
fn beside(line: &[Point2], by: impl Fn(usize) -> f64, closed: bool) -> Vec<Point2> {
    let count = line.len();
    let along = |i: usize, j: usize| {
        let (a, b) = (line[i % count], line[j % count]);
        let length = (b.x - a.x).hypot(b.y - a.y).max(1e-9);
        ((b.x - a.x) / length, (b.y - a.y) / length)
    };
    let at = |i: usize| {
        let before = (i > 0 || closed).then(|| along(i + count - 1, i));
        let after = (i + 1 < count || closed).then(|| along(i, i + 1));
        let (a, b) = match (before, after) {
            (Some(a), Some(b)) => (a, b),
            (Some(a), None) | (None, Some(a)) => (a, a),
            (None, None) => ((0.0, 0.0), (0.0, 0.0)),
        };
        // Across the corner, and no further out than a blunt one.
        let (x, y) = (-(a.1 + b.1), a.0 + b.0);
        let size = (x * x + y * y) / 2.0;
        let out = by(i) / size.max(0.2);
        Point2::new(line[i].x + x * out, line[i].y + y * out)
    };
    (0..count).map(at).collect()
}

/// The points round part of the edge of a hatch.
fn round(path: &BoundaryPath) -> Vec<Vector2> {
    let mut all: Vec<Vector2> = vec![];
    for edge in &path.edges {
        let mut points: Vec<Vector2> = match edge {
            BoundaryEdge::Line(line) => vec![line.start, line.end],
            BoundaryEdge::CircularArc(arc) => turning(
                arc.center,
                Vector2::new(arc.radius, 0.0),
                1.0,
                [arc.start_angle, arc.end_angle],
                arc.counter_clockwise,
            ),
            BoundaryEdge::EllipticArc(arc) => turning(
                arc.center,
                arc.major_axis_endpoint,
                arc.minor_axis_ratio,
                [arc.start_angle, arc.end_angle],
                arc.counter_clockwise,
            ),
            BoundaryEdge::Spline(s) => {
                let flat = |p: &Vector3| Vector3::new(p.x, p.y, 0.0);
                let spline = Spline {
                    degree: s.degree,
                    knots: s.knots.clone(),
                    control_points: s.control_points.iter().map(flat).collect(),
                    weights: match s.rational {
                        true => s.control_points.iter().map(|p| p.z).collect(),
                        false => vec![],
                    },
                    fit_points: s
                        .fit_points
                        .iter()
                        .map(|p| Vector3::new(p.x, p.y, 0.0))
                        .collect(),
                    ..Spline::default()
                };
                along(&spline)
                    .iter()
                    .map(|p| Vector2::new(p.x, p.y))
                    .collect()
            }
            BoundaryEdge::Polyline(line) => {
                let corners = line
                    .vertices
                    .iter()
                    .zip(line.vertices.iter().cycle().skip(1));
                let parts = corners.flat_map(|(a, b)| {
                    let ends = [a, b].map(|p| Point2::new(p.x, p.y));
                    let line = Line2::arc(ends[0], ends[1], a.z.clamp(-50.0, 50.0));
                    line.points()
                });
                parts.map(|p| Vector2::new(p.x, p.y)).collect()
            }
        };
        // Edges follow on from each other, though some run backwards.
        let gap = |a: Option<&Vector2>, b: Option<&Vector2>| match (a, b) {
            (Some(a), Some(b)) => (a.x - b.x).hypot(a.y - b.y),
            _ => 0.0,
        };
        let on = |from| gap(from, points.first()).min(gap(from, points.last()));
        if on(all.first()) < on(all.last()) {
            all.reverse();
        }
        if gap(all.last(), points.last()) < gap(all.last(), points.first()) {
            points.reverse();
        }
        all.extend(points);
    }
    all
}

/// Points round part of an ellipse. Angles are measured clockwise if it goes
/// that way.
fn turning(
    centre: Vector2,
    major: Vector2,
    ratio: f64,
    [from, to]: [f64; 2],
    anticlockwise: bool,
) -> Vec<Vector2> {
    let mut sweep = (to - from).rem_euclid(std::f64::consts::TAU);
    if sweep < 1e-9 {
        sweep = std::f64::consts::TAU;
    }
    let way = if anticlockwise { 1.0 } else { -1.0 };
    let steps = (sweep / 0.1).ceil().clamp(2.0, 64.0);
    let on = (0..=steps as usize).map(|i| {
        let (sin, cos) = (way * (from + sweep * i as f64 / steps)).sin_cos();
        let (u, v) = (cos, sin * ratio);
        Vector2::new(
            centre.x + major.x * u - major.y * v,
            centre.y + major.y * u + major.x * v,
        )
    });
    on.collect()
}

/// Where a point of something flat is. Seen from behind, left and right swap.
fn facing(normal: Vector3, p: Vector3) -> Vector3 {
    if normal.z < 0.0 {
        Vector3::new(-p.x, p.y, -p.z)
    } else {
        p
    }
}

/// Points along a spline.
fn along(s: &Spline) -> Vec<Vector3> {
    let degree = s.degree.clamp(1, 25) as usize;
    let count = s.control_points.len();
    if count <= degree || s.knots.len() != count + degree + 1 {
        return match s.fit_points.is_empty() {
            true => s.control_points.clone(),
            false => s.fit_points.clone(),
        };
    }
    let weighted = s.weights.len() == count;
    let weight = |i: usize| if weighted { s.weights[i] } else { 1.0 };
    let at = |u: f64| {
        let span = (degree..count).rev().find(|i| s.knots[*i] <= u);
        let span = span.unwrap_or(degree);
        // Each step is a blend of neighbours from the one before.
        let mut d: Vec<(Vector3, f64)> = (0..=degree)
            .map(|j| {
                let i = span - degree + j;
                (s.control_points[i] * weight(i), weight(i))
            })
            .collect();
        for r in 1..=degree {
            for j in (r..=degree).rev() {
                let i = span - degree + j;
                let (from, to) = (s.knots[i], s.knots[i + degree - r + 1]);
                let t = if to > from {
                    (u - from) / (to - from)
                } else {
                    0.0
                };
                let (a, b) = (d[j - 1], d[j]);
                d[j] = (a.0 * (1.0 - t) + b.0 * t, a.1 * (1.0 - t) + b.1 * t);
            }
        }
        let (p, w) = d[degree];
        p * (1.0 / w)
    };
    let (from, to) = (s.knots[degree], s.knots[count]);
    let steps = (count * 8).min(2000);
    let on = (0..=steps).map(|i| at(from + (to - from) * i as f64 / steps as f64));
    on.collect()
}

/// Puts in the characters that codes stand for.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("%%") {
        out.push_str(&rest[..i]);
        let code = rest[i + 2..].chars().next();
        match code.map(|c| c.to_ascii_lowercase()) {
            Some('c') => out.push('Ø'),
            Some('d') => out.push('°'),
            Some('p') => out.push('±'),
            Some('%') => out.push('%'),
            // Underlining and the like.
            _ => {}
        }
        rest = &rest[i + 2 + code.map_or(0, char::len_utf8)..];
    }
    out + rest
}

/// Takes the formatting out of a paragraph.
fn formatted(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                Some('P' | 'X') => out.push('\n'),
                Some('~') => out.push(' '),
                Some(c @ ('\\' | '{' | '}')) => out.push(c),
                Some('U') if chars.peek() == Some(&'+') => {
                    let digits: String = chars.by_ref().skip(1).take(4).collect();
                    let code = u32::from_str_radix(&digits, 16).ok();
                    out.extend(code.and_then(char::from_u32));
                }
                Some('S') => {
                    let stacked = chars.by_ref().take_while(|c| *c != ';');
                    out.extend(stacked.map(|c| if matches!(c, '#' | '^') { '/' } else { c }));
                }
                // On and off, with nothing after them.
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k' | 'N') | None => {}
                Some(_) => while chars.next().is_some_and(|c| c != ';') {},
            },
            c => out.push(c),
        }
    }
    plain(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_is_taken_out() {
        assert_eq!(plain("%%c200 50%%% %%uon%%u"), "Ø200 50% on");
        let text = r"{\fArial|b1;Hall}\P\H2.5;\S1/2; wide \U+00B2 \{a\}";
        assert_eq!(formatted(text), "Hall\n1/2 wide ² {a}");
    }

    #[test]
    fn pens_come_in_certain_widths() {
        assert_eq!([0.13, 0.26, 0.74, 9.0].map(pen), [13, 25, 70, 211]);
    }

    #[test]
    fn splines_start_and_end_where_they_should() {
        let mut s = Spline::new();
        s.degree = 2;
        s.knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        s.control_points = [(0.0, 0.0), (1.0, 2.0), (2.0, 0.0)]
            .map(|(x, y)| Vector3::new(x, y, 0.0))
            .to_vec();
        let points = along(&s);
        let (first, last) = (points[0], points[points.len() - 1]);
        assert_eq!((first.x, first.y, last.x, last.y), (0.0, 0.0, 2.0, 0.0));
        // Half way along, it is half way up to the middle point.
        let middle = points[points.len() / 2];
        assert!((middle.x - 1.0).abs() < 1e-9 && (middle.y - 1.0).abs() < 1e-9);
    }
}
