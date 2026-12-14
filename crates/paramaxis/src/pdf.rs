//! Writes drawings to a PDF, as lines and text, with pictures only of
//! what those cannot show.

use std::sync::Arc;

use iced::Color;
use paramaxis_core::{Inks, Point2};
use pdf_writer::types::{LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str};

use crate::drawing::{Align, Drawing, HAIR, Item, Picture, width_in};
use crate::letters::Letters;

/// Points in a millimetre.
const POINTS: f64 = 72.0 / 25.4;
/// How tall capitals are in Helvetica, as a share of its size.
pub const CAPITALS: f64 = 0.718;

/// Widths of the characters from space to tilde, in thousandths of the size.
/// Every PDF reader has the font, so it need not be in the file.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// The same for bold letters. Slanted ones are as wide as upright ones.
const BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667,
    611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556,
    278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
];

pub fn bold_width(c: char) -> u16 {
    match c {
        ' '..='~' => BOLD[c as usize - 32],
        '‘' | '’' => 278,
        '“' | '”' => 500,
        '•' => 350,
        '²' | '³' | '¹' | '°' | '×' | '–' | '—' | '…' => width(c),
        _ if is_square(c) => 1000,
        _ => 611,
    }
}

/// Whether it is one of the Chinese, Japanese and Korean characters, which are
/// as wide as they are tall.
fn is_square(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}' | '\u{20000}'..='\u{3ffff}')
}

pub fn width(c: char) -> u16 {
    match c {
        ' '..='~' => WIDTHS[c as usize - 32],
        '²' | '³' | '¹' => 333,
        '°' => 400,
        '×' => 584,
        '–' => 556,
        '—' | '…' => 1000,
        '‘' | '’' => 222,
        '“' | '”' => 333,
        '•' => 350,
        _ if is_square(c) => 1000,
        _ => 556,
    }
}

/// Text in the encoding that the fonts use. What that lacks becomes a question
/// mark, unless [`Letters`] has the text.
fn encode(text: &str) -> Vec<u8> {
    text.chars().map(|c| byte(c).unwrap_or(b'?')).collect()
}

fn byte(c: char) -> Option<u8> {
    Some(match c {
        '–' => 150,
        '—' => 151,
        '‘' => 145,
        '’' => 146,
        '“' => 147,
        '”' => 148,
        '…' => 133,
        '•' => 149,
        '€' => 128,
        // Elsewhere it is the same as the start of Unicode.
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
        _ => return None,
    })
}

/// Fonts for all the writing that is not in that encoding.
fn letters_of(pages: &[Page]) -> Letters {
    let items = pages.iter().flat_map(|page| &page.drawing.items);
    Letters::new(items.filter_map(|item| match item {
        Item::Text { text, look, .. } if text.chars().any(|c| byte(c).is_none()) => {
            Some((text.as_str(), *look))
        }
        _ => None,
    }))
}

/// What pages call each font, and what it is: upright, bold, slanted and both.
const FONTS: [(&[u8], &[u8]); 4] = [
    (b"F1", b"Helvetica"),
    (b"F2", b"Helvetica-Bold"),
    (b"F3", b"Helvetica-Oblique"),
    (b"F4", b"Helvetica-BoldOblique"),
];

fn points(v: f64) -> f32 {
    (v * POINTS) as f32
}

/// A drawing on paper.
#[derive(Debug, Clone)]
pub struct Page {
    /// Of the paper, across and up, in millimetres.
    pub size: (f64, f64),
    pub drawing: Arc<Drawing>,
    /// How large it is drawn, and then how far it is moved.
    pub scale: f64,
    pub shift: (f64, f64),
    /// The part of the drawing that shows, if not all of it.
    pub within: Option<[Point2; 2]>,
}

/// One page for each drawing, of the width and height given in millimetres.
pub fn write(title: &str, pages: &[((f64, f64), Drawing)]) -> Vec<u8> {
    let pages = pages.iter().map(|(size, drawing)| Page {
        size: *size,
        drawing: Arc::new(drawing.clone()),
        scale: 1.0,
        shift: (0.0, 0.0),
        within: None,
    });
    write_pages(title, &pages.collect::<Vec<_>>(), Inks::Colour)
}

pub fn write_pages(title: &str, pages: &[Page], inks: Inks) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let mut next = 1;
    let mut reference = || {
        next += 1;
        Ref::new(next - 1)
    };
    let (catalog, tree, info) = (reference(), reference(), reference());
    let fonts = FONTS.map(|(short, full)| (short, full, reference()));
    let ids: Vec<_> = pages.iter().map(|_| (reference(), reference())).collect();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(ids.iter().map(|(page, _)| *page))
        .count(ids.len() as i32);
    for (_, full, font) in fonts {
        pdf.type1_font(font)
            .base_font(Name(full))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
    }
    let letters = letters_of(pages);
    let own: Vec<_> = letters
        .names()
        .map(|(i, short)| (i, short, reference()))
        .collect();
    letters.write(&mut pdf, &own, &mut reference);
    pdf.document_info(info)
        .title(pdf_writer::TextStr(title))
        .producer(pdf_writer::TextStr(paramaxis_core::APP_NAME));
    // One that is on many pages, such as a logo, is only written once.
    let mut written_before: Vec<(*const Picture, Ref)> = vec![];
    for (on, (page, contents)) in pages.iter().zip(&ids) {
        let ((width, height), drawing) = (&on.size, &on.drawing);
        let pictures = drawing.items.iter().filter_map(|item| match item {
            Item::Picture { picture, .. } => Some(picture),
            _ => None,
        });
        let pictures = pictures.map(|picture| {
            let which = Arc::as_ptr(picture);
            let mut before = written_before.iter();
            match before.find(|(other, _)| *other == which) {
                Some((_, image)) => (*image, None),
                None => {
                    let image = reference();
                    written_before.push((which, image));
                    (image, Some((reference(), picture)))
                }
            }
        });
        let pictures: Vec<_> = pictures.collect();
        let mut written = pdf.page(*page);
        written
            .parent(tree)
            .media_box(Rect::new(0.0, 0.0, points(*width), points(*height)))
            .contents(*contents);
        let mut resources = written.resources();
        let mut named = resources.fonts();
        for (short, _, font) in fonts {
            named.pair(Name(short), font);
        }
        for (_, short, font) in &own {
            named.pair(Name(short.as_bytes()), *font);
        }
        named.finish();
        if !pictures.is_empty() {
            let mut named = resources.x_objects();
            for (i, (image, ..)) in pictures.iter().enumerate() {
                named.pair(Name(picture_name(i).as_bytes()), *image);
            }
        }
        resources.finish();
        written.finish();
        pdf.stream(*contents, &place(on, inks, &letters));
        for (image, new) in pictures {
            let Some((mask, picture)) = new else { continue };
            let (width, height) = (picture.size.0 as i32, picture.size.1 as i32);
            let (pixels, _) = picture.pixels().as_chunks::<4>();
            let colors = pixels.iter().flat_map(|p| match inks {
                Inks::Greys => [(grey([p[0], p[1], p[2]].map(f32::from)).round()) as u8; 3],
                _ => [p[0], p[1], p[2]],
            });
            let colors: Vec<u8> = colors.collect();
            let solid: Vec<u8> = pixels.iter().map(|p| p[3]).collect();
            let packed = |bytes: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(bytes, 6);
            let colors = packed(&colors);
            let mut written = pdf.image_xobject(image, &colors);
            written.filter(Filter::FlateDecode);
            written.width(width).height(height).bits_per_component(8);
            written.color_space().device_rgb();
            written.s_mask(mask);
            written.finish();
            let solid = packed(&solid);
            let mut written = pdf.image_xobject(mask, &solid);
            written.filter(Filter::FlateDecode);
            written.width(width).height(height).bits_per_component(8);
            written.color_space().device_gray();
        }
    }
    pdf.finish()
}

/// How wide the edge of what is filled is, in its own colour. Without one, the
/// paper shows as a faint line between two that only touch.
const SEAM: f64 = 0.13;

fn follow(content: &mut Content, path: &[Point2]) {
    for (i, at) in path.iter().enumerate() {
        let (x, y) = (points(at.x), points(at.y));
        if i == 0 {
            content.move_to(x, y);
        } else {
            content.line_to(x, y);
        }
    }
}

/// What a page calls the pictures on it, in order.
fn picture_name(i: usize) -> String {
    format!("P{i}")
}

/// How light a colour looks.
fn grey([r, g, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// What a colour is printed in. Anything white only hides what is under it, and
/// stays so.
fn ink(color: Color, inks: Inks, is_fill: bool) -> [f32; 3] {
    let Color { r, g, b, .. } = color;
    match inks {
        Inks::Greys => [grey([r, g, b]); 3],
        Inks::BlackLines if !is_fill && grey([r, g, b]) < 0.99 => [0.0; 3],
        _ => [r, g, b],
    }
}

/// A drawing in its place on the paper.
fn place(page: &Page, inks: Inks, letters: &Letters) -> Vec<u8> {
    let mut content = Content::new();
    let as_it_is = page.scale == 1.0 && page.shift == (0.0, 0.0);
    if !as_it_is {
        let (x, y) = page.shift;
        let scale = page.scale as f32;
        content.transform([scale, 0.0, 0.0, scale, points(x), points(y)]);
    }
    if let Some([low, high]) = page.within {
        let size = [points(high.x - low.x), points(high.y - low.y)];
        content.rect(points(low.x), points(low.y), size[0], size[1]);
        content.clip_nonzero().end_path();
    }
    draw(content, &page.drawing, inks, letters)
}

fn draw(mut content: Content, drawing: &Drawing, inks: Inks, letters: &Letters) -> Vec<u8> {
    let mut pictures = 0;
    content.set_line_cap(LineCapStyle::RoundCap);
    content.set_line_join(LineJoinStyle::RoundJoin);
    for item in &drawing.items {
        match item {
            Item::Picture { low, high, .. } => {
                let (x, y) = (points(low.x), points(low.y));
                let size = [points(high.x - low.x), points(high.y - low.y)];
                content.save_state();
                content.transform([size[0], 0.0, 0.0, size[1], x, y]);
                content.x_object(Name(picture_name(pictures).as_bytes()));
                content.restore_state();
                pictures += 1;
            }
            Item::Line {
                points: path,
                closed,
                width,
                color,
                pattern,
            } => {
                let [r, g, b] = ink(*color, inks, false);
                content.set_stroke_rgb(r, g, b);
                content.set_line_width(points(*width));
                let dashes = pattern.paper.iter();
                content.set_dash_pattern(dashes.map(|d| points(f64::from(*d))), 0.0);
                follow(&mut content, path);
                if *closed {
                    content.close_path();
                }
                content.stroke();
            }
            Item::Hatch { lines, .. } => {
                let [r, g, b] = ink(crate::plan::HATCH, inks, false);
                content.set_stroke_rgb(r, g, b);
                content.set_line_width(points(HAIR));
                content.set_dash_pattern([], 0.0);
                for [a, b] in lines {
                    content.move_to(points(a.x), points(a.y));
                    content.line_to(points(b.x), points(b.y));
                }
                content.stroke();
            }
            Item::Fill { loops, color } => {
                let [r, g, b] = ink(*color, inks, true);
                content.set_fill_rgb(r, g, b);
                content.set_stroke_rgb(r, g, b);
                content.set_line_width(points(SEAM));
                content.set_dash_pattern([], 0.0);
                for path in loops {
                    follow(&mut content, path);
                    content.close_path();
                }
                content.fill_even_odd_and_stroke();
            }
            Item::Text {
                at,
                angle,
                height,
                text,
                color,
                align,
                look,
            } => {
                let [r, g, b] = ink(*color, inks, false);
                let size = height / CAPITALS;
                let own = letters.width(text, *look);
                let width = own.map_or_else(|| width_in(text, *height, *look), |w| w * size);
                let back = match align {
                    Align::Left => 0.0,
                    Align::Centre => width / 2.0,
                    Align::Right => width,
                };
                let (sin, cos) = angle.sin_cos();
                // From the middle of the capitals to where the text starts.
                let x = at.x - back * cos + height / 2.0 * sin;
                let y = at.y - back * sin - height / 2.0 * cos;
                content.begin_text();
                content.set_fill_rgb(r, g, b);
                let font = FONTS[usize::from(look.bold) + 2 * usize::from(look.italic)].0;
                let (sin, cos) = (sin as f32, cos as f32);
                if own.is_some() {
                    let from = (points(x), points(y));
                    letters.show(&mut content, (text, *look), points(size), from, (cos, sin));
                    content.end_text();
                    continue;
                }
                content.set_font(Name(font), points(size));
                content.set_text_matrix([cos, sin, -sin, cos, points(x), points(y)]);
                content.show(Str(&encode(text)));
                content.end_text();
            }
        }
    }
    content.finish().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::{p, width_of};

    #[test]
    fn pages_have_their_size_and_contents() {
        let mut drawing = Drawing::default();
        let black = Color::BLACK;
        drawing.line(vec![p(0.0, 0.0), p(25.4, 0.0)], 0.5, black);
        drawing.text(p(10.0, 10.0), 2.5, "12.5 m² (total)", black, Align::Centre);
        let bytes = write(
            "Test",
            &[((841.0, 594.0), drawing.clone()), ((420.0, 297.0), drawing)],
        );
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1."));
        assert_eq!(text.matches("/Type /Page\n").count(), 2);
        assert!(text.contains("2383.937"), "A1 is 841 mm wide");
        assert!(text.contains("72 0 l"), "an inch is 72 points");
        // Written as numbers, because of the superscript: "m²".
        assert!(text.contains("6DB2"), "{text}");
    }

    #[test]
    fn pages_are_moved_cut_and_put_in_black() {
        let mut drawing = Drawing::default();
        let red = Color::from_rgb(1.0, 0.0, 0.0);
        drawing.line(vec![p(0.0, 0.0), p(25.4, 0.0)], 0.5, red);
        drawing.line(vec![p(0.0, 0.0), p(25.4, 0.0)], 0.5, Color::WHITE);
        drawing.fill(vec![vec![p(0.0, 0.0), p(9.0, 0.0), p(9.0, 9.0)]], red);
        let mut page = Page {
            size: (297.0, 210.0),
            drawing: Arc::new(drawing),
            scale: 0.5,
            shift: (25.4, 50.8),
            within: Some([p(0.0, 0.0), p(25.4, 12.7)]),
        };
        let written =
            |page: &Page, inks| String::from_utf8(place(page, inks, &Letters::default())).unwrap();
        let black = written(&page, Inks::BlackLines);
        assert!(black.contains("0.5 0 0 0.5 72 144 cm"), "{black}");
        assert!(black.contains("0 0 72 36 re\nW\nn"), "{black}");
        assert!(black.contains("0 0 0 RG") && black.contains("1 1 1 RG"));
        assert!(
            black.contains("1 0 0 rg"),
            "what is filled in stays: {black}"
        );
        let greys = written(&page, Inks::Greys);
        assert!(greys.contains("0.299 0.299 0.299 rg"), "{greys}");
        (page.scale, page.shift, page.within) = (1.0, (0.0, 0.0), None);
        assert!(!written(&page, Inks::Colour).contains("cm"));
    }

    #[test]
    fn fills_that_touch_leave_no_seam() {
        let mut drawing = Drawing::default();
        let square = |x: f64| {
            let corners = [(x, 0.0), (x + 9.0, 0.0), (x + 9.0, 9.0), (x, 9.0)];
            vec![corners.map(|(x, y)| p(x, y)).to_vec()]
        };
        drawing.fill(square(0.0), Color::BLACK);
        drawing.fill(square(9.0), Color::BLACK);
        let page = String::from_utf8(draw(
            Content::new(),
            &drawing,
            Inks::Colour,
            &Letters::default(),
        ))
        .unwrap();
        // Filled and edged, both by the same rule for holes.
        assert_eq!(page.lines().filter(|l| *l == "B*").count(), 2, "{page}");
        assert!(!page.lines().any(|l| l == "f*"), "{page}");
    }

    #[test]
    fn text_is_measured() {
        assert_eq!(width_of("", 2.5), 0.0);
        assert!((width_of("MM", 0.718) - 1.666).abs() < 1e-9);
        assert_eq!(encode("£5 – ✓"), [163, b'5', b' ', 150, b' ', b'?']);
    }

    /// Writing that the usual fonts lack.
    #[test]
    fn other_letters_are_put_in() {
        const WORDS: [&str; 9] = [
            "Kitchen",
            "Łazienka 12.4 m²",
            "Кухня и гостиная",
            "Καθιστικό",
            "厨房 キッチン 주방",
            "مطبخ 12",
            "ครัว",
            "Łazienka 12.4 m²",
            "≤ 30 ✓",
        ];
        let mut drawing = Drawing::default();
        for (i, text) in WORDS.iter().enumerate() {
            drawing.push(Item::Text {
                at: p(100.0, 20.0 * i as f64 + 10.0),
                angle: 0.1 * (i / 7) as f64,
                height: 5.0,
                text: text.to_string(),
                color: Color::BLACK,
                align: [Align::Left, Align::Centre, Align::Right][i % 3],
                look: paramaxis_core::Lettering {
                    bold: i == 7,
                    italic: i == 3 || i == 7,
                    ..Default::default()
                },
            });
        }
        let page = Page {
            size: (210.0, 297.0),
            drawing: Arc::new(drawing),
            scale: 1.0,
            shift: (0.0, 0.0),
            within: None,
        };
        let pages = [page];
        let letters = letters_of(&pages);
        let wide = letters.width("Łazienka 12.4 m²", paramaxis_core::Lettering::default());
        assert!((7.0..9.0).contains(&wide.unwrap()), "{wide:?}");
        assert_eq!(
            letters.width("Kitchen", paramaxis_core::Lettering::default()),
            None
        );
        let file = write_pages("Rooms", &pages, Inks::Colour);
        let text = String::from_utf8_lossy(&file);
        assert!(text.contains("/Identity-H") && text.contains("/ToUnicode"));
        // All of one of the computer's fonts would be several hundred thousand.
        assert!(file.len() < 120_000, "{}", file.len());
        if let Some(path) = std::env::var_os("PDF_OUT") {
            std::fs::write(path, file).unwrap();
        }
    }
}
