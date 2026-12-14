//! Letters in PDFs that the fonts every reader has are without. They are put in
//! the file, from whichever fonts of the computer's the window shows them in.

use std::collections::{BTreeMap, HashMap};

use iced::advanced::graphics::text::{cosmic_text, font_system};
use iced::font;
use paramaxis_core::Lettering;
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str};
use subsetter::GlyphRemapper;
use ttf_parser::{Face, Permissions};

/// How far letters lean that have no slanted ones of their own.
const LEAN: f32 = 0.249;
/// How many fonts are passed over, at most, for one that can be in a file.
const TRIES: usize = 8;
const IDENTITY: SystemInfo<'static> = SystemInfo {
    registry: Str(b"Adobe"),
    ordering: Str(b"Identity"),
    supplement: 0,
};

/// Text as it is set out, in shares of its size.
struct Line {
    width: f64,
    shapes: Vec<Shape>,
}

struct Shape {
    font: usize,
    /// Which it is in the part of the font that is in the file.
    glyph: u16,
    at: (f32, f32),
    leans: bool,
}

struct Used {
    which: (cosmic_text::fontdb::ID, u16),
    glyphs: GlyphRemapper,
    /// What each of those stands for, so that it can be found and copied.
    says: BTreeMap<u16, String>,
}

/// The part of a font that is in the file.
struct Part {
    name: String,
    file: Vec<u8>,
    is_postscript: bool,
    widths: Vec<f32>,
    bounds: [f32; 4],
    heights: [f32; 3],
}

/// What is set out alike: a line under it is drawn apart.
type Key = (String, bool, bool);

fn key(text: &str, look: Lettering) -> Key {
    (text.into(), look.bold, look.italic)
}

#[derive(Default)]
pub struct Letters {
    lines: HashMap<Key, Line>,
    fonts: Vec<Option<Part>>,
    says: Vec<BTreeMap<u16, String>>,
    /// Those that cannot be in files.
    barred: Vec<cosmic_text::fontdb::ID>,
}

impl Letters {
    /// Finds fonts for all of these.
    pub fn new<'a>(texts: impl Iterator<Item = (&'a str, Lettering)>) -> Self {
        let mut made = Self::default();
        let mut left: BTreeMap<Key, Lettering> = texts.map(|(t, l)| (key(t, l), l)).collect();
        if left.is_empty() {
            return made;
        }
        let Ok(mut system) = font_system().write() else {
            return made;
        };
        made.set_out(system.raw(), &mut left);
        if left.is_empty() {
            return made;
        }
        // Again for those with a font that cannot be in files, now without it.
        let system = system.raw();
        let (locale, fonts) = (system.locale().to_string(), system.db().clone());
        let mut system = cosmic_text::FontSystem::new_with_locale_and_db(locale, fonts);
        for _ in 0..TRIES {
            for barred in std::mem::take(&mut made.barred) {
                system.db_mut().remove_face(barred);
            }
            // It remembers what each looked like before.
            let (locale, fonts) = system.into_locale_and_db();
            system = cosmic_text::FontSystem::new_with_locale_and_db(locale, fonts);
            made.set_out(&mut system, &mut left);
            if left.is_empty() {
                break;
            }
        }
        made
    }

    /// Takes those that it can from what is left to be set out.
    fn set_out(
        &mut self,
        system: &mut cosmic_text::FontSystem,
        left: &mut BTreeMap<Key, Lettering>,
    ) {
        let before = self.fonts.len();
        let mut used = vec![];
        let lines = left.iter().map(|(key, look)| {
            let line = set_out(system, &mut used, &key.0, *look);
            (key.clone(), line)
        });
        let lines: Vec<_> = lines.collect();
        let mut parts = vec![];
        for font in &used {
            let (id, weight) = font.which;
            let part = system
                .db()
                .with_face_data(id, |data, index| part_of(data, index, weight, &font.glyphs));
            let part = part.flatten();
            if part.is_none() {
                self.barred.push(id);
            }
            parts.push(part);
        }
        for (key, mut line) in lines {
            if line.shapes.iter().all(|s| parts[s.font].is_some()) {
                for shape in &mut line.shapes {
                    shape.font += before;
                }
                left.remove(&key);
                self.lines.insert(key, line);
            }
        }
        self.fonts.extend(parts);
        self.says.extend(used.into_iter().map(|font| font.says));
    }

    fn line(&self, text: &str, look: Lettering) -> Option<&Line> {
        if self.lines.is_empty() {
            return None;
        }
        self.lines.get(&key(text, look))
    }

    /// How wide it is as a share of its size, if it is set out here.
    pub fn width(&self, text: &str, look: Lettering) -> Option<f64> {
        self.line(text, look).map(|line| line.width)
    }

    /// Writes it from a place, along a direction: its cosine and sine.
    pub fn show(
        &self,
        content: &mut Content,
        (text, look): (&str, Lettering),
        size: f32,
        (x, y): (f32, f32),
        (cos, sin): (f32, f32),
    ) {
        let Some(line) = self.line(text, look) else {
            return;
        };
        let together = |a: &Shape, b: &Shape| {
            a.font == b.font && a.leans == b.leans && (a.at.1 - b.at.1).abs() < 1e-4
        };
        for run in line.shapes.chunk_by(together) {
            let first = &run[0];
            let Some(Some(font)) = self.fonts.get(first.font) else {
                continue;
            };
            let (along, up) = (first.at.0 * size, first.at.1 * size);
            let lean = if first.leans { LEAN } else { 0.0 };
            content.set_font(Name(name(first.font).as_bytes()), size);
            content.set_text_matrix([
                cos,
                sin,
                lean * cos - sin,
                lean * sin + cos,
                x + along * cos - up * sin,
                y + along * sin + up * cos,
            ]);
            let mut shown = content.show_positioned();
            let mut items = shown.items();
            let mut pen = first.at.0;
            for shape in run {
                let gap = (shape.at.0 - pen) * 1000.0;
                if gap.abs() > 0.5 {
                    items.adjust(-gap);
                    pen = shape.at.0;
                }
                items.show(Str(&shape.glyph.to_be_bytes()));
                pen += font.widths[usize::from(shape.glyph)] / 1000.0;
            }
        }
    }

    /// What pages call each font that is in the file.
    pub fn names(&self) -> impl Iterator<Item = (usize, String)> {
        let used = |i: usize| {
            let mut shapes = self.lines.values().flat_map(|l| &l.shapes);
            shapes.any(|s| s.font == i)
        };
        (0..self.fonts.len())
            .filter(move |i| used(*i))
            .map(|i| (i, name(i)))
    }

    /// Puts the fonts in the file, with what each is referred to by.
    pub fn write(
        &self,
        pdf: &mut Pdf,
        fonts: &[(usize, String, Ref)],
        mut next: impl FnMut() -> Ref,
    ) {
        for (i, _, font) in fonts {
            let Some(part) = &self.fonts[*i] else {
                continue;
            };
            let [letters, about, file, says] = [(); 4].map(|()| next());
            let base = Name(part.name.as_bytes());
            let mut written = pdf.type0_font(*font);
            written
                .base_font(base)
                .encoding_predefined(Name(b"Identity-H"));
            written.descendant_font(letters).to_unicode(says);
            written.finish();

            let mut written = pdf.cid_font(letters);
            written.subtype(match part.is_postscript {
                true => CidFontType::Type0,
                false => CidFontType::Type2,
            });
            written.base_font(base).system_info(IDENTITY);
            written.font_descriptor(about).default_width(0.0);
            if !part.is_postscript {
                written.cid_to_gid_map_predefined(Name(b"Identity"));
            }
            written.widths().consecutive(0, part.widths.iter().copied());
            written.finish();

            let [x0, y0, x1, y1] = part.bounds;
            let [up, down, capitals] = part.heights;
            let mut written = pdf.font_descriptor(about);
            written.name(base).flags(FontFlags::SYMBOLIC);
            written.bbox(Rect::new(x0, y0, x1, y1)).italic_angle(0.0);
            written.ascent(up).descent(down).cap_height(capitals);
            written.stem_v(80.0);
            match part.is_postscript {
                true => written.font_file3(file),
                false => written.font_file2(file),
            };
            written.finish();

            let packed = miniz_oxide::deflate::compress_to_vec_zlib(&part.file, 6);
            let mut written = pdf.stream(file, &packed);
            written.filter(Filter::FlateDecode);
            match part.is_postscript {
                true => written.pair(Name(b"Subtype"), Name(b"CIDFontType0C")),
                false => written.pair(Name(b"Length1"), part.file.len() as i32),
            };
            written.finish();

            let mut all = UnicodeCmap::new(Name(b"Letters"), IDENTITY);
            for (glyph, text) in &self.says[*i] {
                all.pair_with_multiple(*glyph, text.chars());
            }
            pdf.cmap(says, &all.finish()).finish();
        }
    }
}

fn name(i: usize) -> String {
    format!("G{i}")
}

fn set_out(
    system: &mut cosmic_text::FontSystem,
    used: &mut Vec<Used>,
    text: &str,
    look: Lettering,
) -> Line {
    use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Style, Weight};
    const SIZE: f32 = 1000.0;
    let font = crate::notes::font(look);
    let mut attrs = Attrs::new();
    if let font::Family::Name(name) = font.family {
        attrs = attrs.family(Family::Name(name));
    }
    if look.bold {
        attrs = attrs.weight(Weight::BOLD);
    }
    if look.italic {
        attrs = attrs.style(Style::Italic);
    }
    let mut buffer = Buffer::new(system, Metrics::new(SIZE, SIZE));
    buffer.set_size(system, None, None);
    buffer.set_text(system, text, &attrs, Shaping::Advanced, None);
    let mut line = Line {
        width: 0.0,
        shapes: vec![],
    };
    let Some(run) = buffer.layout_runs().next() else {
        return line;
    };
    let start = run.glyphs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
    let mut last = None;
    for glyph in run.glyphs {
        let which = (glyph.font_id, glyph.font_weight.0);
        let font = used.iter().position(|u| u.which == which);
        let font = font.unwrap_or_else(|| {
            used.push(Used {
                which,
                glyphs: GlyphRemapper::new(),
                says: BTreeMap::new(),
            });
            used.len() - 1
        });
        let own = used[font].glyphs.remap(glyph.glyph_id);
        // Of several that stand for something together, the first says it.
        let from = (glyph.start, glyph.end);
        if last != Some(from)
            && let Some(said) = run.text.get(glyph.start..glyph.end)
        {
            used[font].says.entry(own).or_insert_with(|| said.into());
        }
        last = Some(from);
        line.shapes.push(Shape {
            font,
            glyph: own,
            at: (
                (glyph.x - start) / SIZE + glyph.x_offset,
                glyph.y_offset - glyph.y / SIZE,
            ),
            leans: glyph
                .cache_key_flags
                .contains(cosmic_text::CacheKeyFlags::FAKE_ITALIC),
        });
        let end = f64::from(glyph.x + glyph.w - start) / f64::from(SIZE);
        line.width = line.width.max(end);
    }
    line
}

/// The part of a font that has some of its letters, if it can be had: not of
/// one made of pictures, or that its maker does not let files have.
fn part_of(data: &[u8], index: u32, weight: u16, glyphs: &GlyphRemapper) -> Option<Part> {
    let whole = Face::parse(data, index).ok()?;
    let tables = whole.tables();
    let is_pictures = tables.sbix.is_some() || tables.cbdt.is_some();
    let is_barred = whole.permissions() == Some(Permissions::Restricted);
    if is_pictures || is_barred || !whole.is_subsetting_allowed() {
        return None;
    }
    let mut axes = whole.variation_axes().into_iter();
    let is_variable = axes.any(|a| a.tag == ttf_parser::Tag::from_bytes(b"wght"));
    let part = match is_variable {
        true => {
            let weight = (subsetter::Tag::new(b"wght"), f32::from(weight));
            subsetter::subset_with_variations(data, index, &[weight], glyphs)
        }
        false => subsetter::subset(data, index, glyphs),
    }
    .ok()?;
    let face = Face::parse(&part, 0).ok()?;
    let scale = 1000.0 / f32::from(face.units_per_em());
    let widths = (0..glyphs.num_gids()).map(|g| {
        let width = face.glyph_hor_advance(ttf_parser::GlyphId(g));
        f32::from(width.unwrap_or(0)) * scale
    });
    let bounds = face.global_bounding_box();
    let bounds = [bounds.x_min, bounds.y_min, bounds.x_max, bounds.y_max];
    let postscript = face.raw_face().table(ttf_parser::Tag::from_bytes(b"CFF "));
    let names = whole.names().into_iter();
    let mut names = names.filter(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME);
    let own = names.find_map(|n| n.to_string()).unwrap_or_default();
    let own = own
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-');
    // Parts of fonts are told apart by six letters before their names.
    let mut mark = data.len() as u64 ^ u64::from(weight);
    for byte in &part {
        mark = (mark ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
    }
    let mark = (0..6).map(|i| char::from(b'A' + ((mark >> (8 * i)) % 26) as u8));
    let capitals = whole.capital_height().unwrap_or(whole.ascender());
    Some(Part {
        name: mark.chain("+Letters-".chars()).chain(own).collect(),
        is_postscript: postscript.is_some(),
        widths: widths.collect(),
        bounds: bounds.map(|v| f32::from(v) * scale),
        heights: [
            f32::from(face.ascender()) * scale,
            f32::from(face.descender()) * scale,
            f32::from(capitals) * 1000.0 / f32::from(whole.units_per_em()),
        ],
        file: postscript.map(<[u8]>::to_vec).unwrap_or(part),
    })
}
