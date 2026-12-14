use paramaxis_core::{Color, Dashes, Document, Point2};
use paramaxis_exchange::{CadFormat, CadItem, CadShape, read_cad, read_links, write_cad};

const RED: Color = Color {
    r: 200,
    g: 30,
    b: 20,
};
const BLACK: Color = Color { r: 0, g: 0, b: 0 };

fn p(x: f64, y: f64) -> Point2 {
    Point2::new(x, y)
}

fn drawing() -> Vec<CadItem> {
    let item = |layer: &str, color, shape| CadItem {
        layer: layer.into(),
        color,
        shape,
    };
    let square = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 5.0), p(0.0, 5.0)];
    vec![
        item(
            "Walls",
            BLACK,
            CadShape::Line {
                points: square.clone(),
                closed: true,
                width: 0.5,
                pattern: Dashes::SOLID,
            },
        ),
        item(
            "Walls",
            RED,
            CadShape::Fill {
                loops: vec![square],
            },
        ),
        item(
            "Grids",
            RED,
            CadShape::Line {
                points: vec![p(-5.0, 2.0), p(20.0, 2.0)],
                closed: false,
                width: 0.13,
                pattern: Dashes::DASHED,
            },
        ),
        item(
            "Text",
            BLACK,
            CadShape::Text {
                at: p(1.0, 1.0),
                height: 2.5,
                angle: 0.5,
                text: "Ø200 – 50% é".into(),
                bold: false,
                italic: false,
            },
        ),
    ]
}

#[test]
fn drawings_survive_both_formats() {
    for format in [CadFormat::Dwg, CadFormat::Dxf] {
        let bytes = write_cad(&drawing(), 100.0, format).unwrap();
        assert_eq!(bytes.starts_with(b"AC1032"), format == CadFormat::Dwg);
        let read = read_cad(bytes, "Plan").unwrap();
        let drawing = read.drawing;
        assert_eq!(drawing.name, "Plan");
        assert!(read.notes.is_empty(), "{format:?} {:?}", read.notes);
        let [fill] = &drawing.fills[..] else {
            panic!("{format:?} {:?}", drawing.fills);
        };
        assert_eq!(
            (fill.color, drawing.layers[fill.layer].as_str()),
            (RED, "Walls")
        );
        let corners = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 500.0), (0.0, 500.0)];
        assert_eq!(fill.loops, [corners.map(|(x, y)| p(x, y)).to_vec()]);
        let [walls, grid] = &drawing.paths[..] else {
            panic!("{format:?} {:?}", drawing.paths);
        };
        assert_eq!(drawing.layers[walls.layer], "Walls");
        assert_eq!(drawing.layers[grid.layer], "Grids");
        assert_eq!((walls.color, grid.color), (BLACK, RED));
        assert_eq!((walls.width, grid.width), (Some(0.5), Some(0.13)));
        let back_to_start = [(0.0, 0.0), (1000.0, 0.0), (1000.0, 500.0), (0.0, 500.0)];
        let back_to_start = back_to_start.into_iter().chain([(0.0, 0.0)]);
        let points: Vec<_> = back_to_start.map(|(x, y)| p(x, y)).collect();
        assert_eq!(walls.points, points);
        let text = &drawing.texts[0];
        assert_eq!(text.text, "Ø200 – 50% é", "{format:?}");
        assert_eq!((text.at, text.height), (p(100.0, 100.0), 250.0));
        assert!((text.angle - 0.5).abs() < 1e-9, "{format:?} {}", text.angle);
    }
}

#[test]
fn words_keep_their_font() {
    use acadrust::entities::EntityType;
    let looks = [(false, false), (true, false), (false, true), (true, true)];
    let items = looks.map(|(bold, italic)| CadItem {
        layer: "Text".into(),
        color: BLACK,
        shape: CadShape::Text {
            at: p(0.0, 0.0),
            height: 2.5,
            angle: 0.0,
            text: "Fire door".into(),
            bold,
            italic,
        },
    });
    let dwg = write_cad(&items, 100.0, CadFormat::Dwg).unwrap();
    let dxf = write_cad(&items, 100.0, CadFormat::Dxf).unwrap();
    let dwg = acadrust::DwgReader::from_stream(std::io::Cursor::new(dwg)).read();
    let dxf = acadrust::DxfReader::from_reader(std::io::Cursor::new(dxf)).and_then(|r| r.read());
    for doc in [dwg.unwrap(), dxf.unwrap()] {
        let fonts: Vec<_> = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Text(text) => {
                    let style = doc.text_styles.get(&text.style).unwrap();
                    let flags = style.true_type_font_flags >> 24;
                    assert_eq!(style.true_type_font, "Arial");
                    Some((style.font_file.clone(), flags & 2 != 0, flags & 1 != 0))
                }
                _ => None,
            })
            .collect();
        let files = ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"];
        let wanted = files.into_iter().zip(looks);
        let wanted: Vec<_> = wanted.map(|(f, (b, i))| (f.to_string(), b, i)).collect();
        assert_eq!(fonts, wanted);
    }
}

/// Inches, with a block placed twice, once turned and stretched, and a layer
/// that is turned off.
const FOREIGN: &str = "0
SECTION
2
HEADER
9
$ACADVER
1
AC1009
9
$INSUNITS
70
1
0
ENDSEC
0
SECTION
2
TABLES
0
TABLE
2
LAYER
70
3
0
LAYER
2
0
70
0
62
7
6
CONTINUOUS
0
LAYER
2
DOORS
70
0
62
1
6
CONTINUOUS
0
LAYER
2
OFF
70
0
62
-3
6
CONTINUOUS
0
ENDTAB
0
ENDSEC
0
SECTION
2
BLOCKS
0
BLOCK
8
0
2
DOOR
70
0
10
0.0
20
0.0
30
0.0
3
DOOR
1

0
LINE
8
0
10
0.0
20
0.0
11
10.0
21
0.0
0
ENDBLK
8
0
0
ENDSEC
0
SECTION
2
ENTITIES
0
INSERT
8
DOORS
2
DOOR
10
100.0
20
0.0
0
INSERT
8
DOORS
2
DOOR
10
0.0
20
0.0
41
2.0
42
2.0
50
90.0
0
LINE
8
OFF
10
0.0
20
0.0
11
1.0
21
1.0
0
CIRCLE
8
0
10
5.0
20
5.0
40
1.0
0
ARC
8
0
10
0.0
20
0.0
40
10.0
50
0.0
51
90.0
0
ENDSEC
0
EOF
";

#[test]
fn files_from_other_programs_open() {
    let read = read_cad(FOREIGN.replace('\n', "\r\n").into_bytes(), "Doors").unwrap();
    let paths = &read.drawing.paths;
    assert_eq!(paths.len(), 4, "{paths:?}");
    let near = |a: Point2, x: f64, y: f64| {
        assert!((a.x - x).abs() < 1e-6 && (a.y - y).abs() < 1e-6, "{a:?}");
    };
    near(paths[0].points[0], 2540.0, 0.0);
    near(paths[0].points[1], 2794.0, 0.0);
    near(paths[1].points[1], 0.0, 508.0);
    // On layer 0 in the block, so it takes after where it is put.
    assert_eq!(read.drawing.layers[paths[0].layer], "DOORS");
    assert_eq!((paths[0].color.r, paths[0].color.g), (255, 0));
    let circle: f64 = paths[2].lines().map(|l| l.length()).sum();
    assert!((circle - 25.4 * std::f64::consts::TAU).abs() < 1e-6);
    let arc = paths[3].lines().next().unwrap();
    assert!((arc.length() - 254.0 * std::f64::consts::FRAC_PI_2).abs() < 1e-6);
    near(arc.start, 254.0, 0.0);
}

#[test]
fn damaged_files_are_refused() {
    assert!(read_cad(vec![], "x").is_err());
    assert!(read_cad(b"not a drawing".to_vec(), "x").is_err());
    for format in [CadFormat::Dwg, CadFormat::Dxf] {
        let bytes = write_cad(&drawing(), 1.0, format).unwrap();
        for end in (0..bytes.len()).step_by(bytes.len() / 15) {
            let _ = read_cad(bytes[..end].to_vec(), "x");
            let mut spoilt = bytes.clone();
            spoilt[end] ^= 0x55;
            let _ = read_cad(spoilt, "x");
        }
    }
    assert!(write_cad(&[], 1.0, CadFormat::Dwg).is_ok());
}

#[test]
fn linked_drawings_follow_their_files() {
    // As surveys are, a long way from the origin.
    const FAR: f64 = 5_000_000.0;
    let line = |layer: &str, x: f64| CadItem {
        layer: layer.into(),
        color: BLACK,
        shape: CadShape::Line {
            points: vec![p(FAR + x, FAR), p(FAR + x, FAR + 4000.0)],
            closed: false,
            width: 0.1,
            pattern: Dashes::SOLID,
        },
    };
    let folder = std::env::temp_dir().join(format!("paramaxis-links-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("Survey.dxf");
    let write = |items: &[CadItem]| {
        let bytes = write_cad(items, 1.0, CadFormat::Dxf).unwrap();
        std::fs::write(&file, &bytes).unwrap();
        bytes
    };
    let bytes = write(&[line("Walls", 0.0), line("Trees", 1000.0)]);
    let read = read_cad(bytes, "Survey").unwrap().drawing;
    let mut doc = Document::new();
    let id = doc
        .transact("Link", |t| {
            let level = t.create_level(None, 0.0)?;
            let id = t.link_drawing(level, p(100.0, 0.0), read, &file.to_string_lossy())?;
            t.set_layer_shown(id, "Trees", false)?;
            Ok(id)
        })
        .unwrap();
    // Where the walls are in plan, and how many lines show.
    let seen = |doc: &Document| {
        let placed = doc.placed_drawing(id).unwrap();
        let walls = placed.drawing.layers.iter().position(|l| l == "Walls");
        let mut paths = placed.paths().filter(|q| Some(q.layer) == walls);
        let at = placed.place(paths.next().unwrap().points[0]);
        ((at.x.round(), at.y.round()), placed.paths().count())
    };
    let first = seen(&doc);
    assert_eq!(first.1, 1);
    assert!(read_links(&mut doc, None).is_empty());
    assert_eq!(doc.undo_names().count(), 1, "nothing has changed yet");

    // Something further west does not push the rest along.
    write(&[
        line("Walls", 0.0),
        line("Trees", 1000.0),
        line("Roads", -3000.0),
    ]);
    assert!(read_links(&mut doc, None).is_empty());
    assert_eq!(seen(&doc), (first.0, 2));

    // Without its file it stays as it was.
    std::fs::remove_file(&file).unwrap();
    let problems = read_links(&mut doc, None);
    assert!(problems[0].contains("not there"), "{problems:?}");
    assert_eq!(seen(&doc), (first.0, 2));
    std::fs::remove_dir(&folder).unwrap();
}

#[test]
fn line_patterns_of_a_projects_own_reach_cad_files() {
    let own = |name| Dashes {
        name,
        paper: &[5.0, 1.0, 0.3, 1.0],
        screen: &[],
    };
    let line = |y, pattern| CadItem {
        layer: "Fences".into(),
        color: BLACK,
        shape: CadShape::Line {
            points: vec![p(0.0, y), p(100.0, y)],
            closed: false,
            width: 0.25,
            pattern,
        },
    };
    let items = [
        line(0.0, own("Fence: old")),
        line(5.0, own("Fence: old")),
        // These would be called the same.
        line(10.0, own("Fence (old")),
        line(15.0, own("ByLayer")),
    ];
    let file = write_cad(&items, 50.0, CadFormat::Dxf).unwrap();
    let text = String::from_utf8_lossy(&file);
    for name in ["FENCE__OLD", "FENCE__OLD_2", "BYLAYER_"] {
        assert!(text.lines().any(|l| l.trim() == name), "{name}");
    }
    let dwg = write_cad(&items, 50.0, CadFormat::Dwg).unwrap();
    for file in [file, dwg] {
        assert_eq!(read_cad(file, "Fences").unwrap().drawing.paths.len(), 4);
    }
}

/// How much is filled, less any holes.
fn area(fill: &paramaxis_core::ImportedFill) -> f64 {
    let loops = fill.loops.iter().map(|l| {
        let next = l.iter().cycle().skip(1);
        let twice: f64 = l.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y).sum();
        twice.abs() / 2.0
    });
    let sizes: Vec<f64> = loops.collect();
    2.0 * sizes.iter().copied().fold(0.0, f64::max) - sizes.iter().sum::<f64>()
}

#[test]
fn filled_shapes_and_widths_are_read() {
    use acadrust::entities::hatch::{
        BoundaryEdge, BoundaryPath, CircularArcEdge, HatchPattern, HatchPatternLine, LineEdge,
        PolylineEdge,
    };
    use acadrust::entities::{EntityType, Hatch, LwPolyline, LwVertex};
    use acadrust::tables::Layer;
    use acadrust::types::{Color as CadColor, LineWeight, Vector2};
    use acadrust::{CadDocument, DwgWriter, DxfVersion, DxfWriter};
    use std::f64::consts::PI;
    let v = Vector2::new;
    let mut doc = CadDocument::with_version(DxfVersion::AC1032);
    doc.header.insertion_units = 4;
    let mut heavy = Layer::new("Heavy");
    heavy.line_weight = LineWeight::Value(70);
    doc.layers.add(heavy).unwrap();
    let path = |edges: Vec<BoundaryEdge>| {
        let mut path = BoundaryPath::new();
        edges.into_iter().for_each(|e| path.add_edge(e));
        path
    };
    // Half a disc, its straight edge written backwards.
    let mut half = Hatch::solid();
    half.add_path(path(vec![
        BoundaryEdge::CircularArc(CircularArcEdge {
            center: v(50.0, 50.0),
            radius: 10.0,
            start_angle: 0.0,
            end_angle: PI,
            counter_clockwise: true,
        }),
        BoundaryEdge::Line(LineEdge {
            start: v(60.0, 50.0),
            end: v(40.0, 50.0),
        }),
    ]));
    // A square with a hole, which is white and not black.
    let square = |x: f64, size: f64| {
        let corners = vec![
            v(x, x),
            v(x + size, x),
            v(x + size, x + size),
            v(x, x + size),
        ];
        path(vec![BoundaryEdge::Polyline(PolylineEdge::new(
            corners, true,
        ))])
    };
    let mut holed = Hatch::solid();
    holed.common.color = CadColor::Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    holed.add_path(square(0.0, 20.0));
    holed.add_path(square(5.0, 10.0));
    // Lines 2 apart.
    let mut lined = Hatch::new();
    lined.is_solid = false;
    lined.pattern = HatchPattern::new("LINES");
    lined.pattern.lines = vec![HatchPatternLine {
        angle: 0.0,
        base_point: v(0.0, 1.0),
        offset: v(0.0, 2.0),
        dash_lengths: vec![],
    }];
    lined.add_path(square(100.0, 10.0));
    // A border as wide as it is drawn, whatever the pen.
    let mut border = LwPolyline::new();
    let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)];
    border.vertices = corners.map(|(x, y)| LwVertex::from_coords(x, y)).to_vec();
    border.is_closed = true;
    border.constant_width = 2.0;
    border.common.layer = "Heavy".into();
    for hatch in [half, holed, lined] {
        doc.add_entity(EntityType::Hatch(Box::new(hatch))).unwrap();
    }
    doc.add_entity(EntityType::LwPolyline(border)).unwrap();
    let files = [
        DwgWriter::write_to_vec(&doc).unwrap(),
        DxfWriter::new(&doc).write_to_vec().unwrap(),
    ];
    for bytes in files {
        let read = read_cad(bytes, "Block").unwrap();
        assert!(read.notes.is_empty(), "{:?}", read.notes);
        let drawing = read.drawing;
        let [half, holed, border] = &drawing.fills[..] else {
            panic!("{:?}", drawing.fills);
        };
        assert!((area(half) - 50.0 * PI).abs() < 1.0, "{half:?}");
        assert_eq!(area(holed), 300.0);
        assert_eq!((holed.color.r, half.color), (255, BLACK));
        assert!((area(border) - 600.0).abs() < 1e-6, "{border:?}");
        let (lines, rest): (Vec<_>, Vec<_>) =
            drawing.paths.iter().partition(|p| p.points.len() == 2);
        assert_eq!(lines.len(), 5, "{lines:?}");
        assert_eq!(rest.len(), 1);
        // From its layer.
        assert_eq!(rest[0].width, Some(0.7));
        assert_eq!(lines[0].width, None);
    }
}

#[test]
fn pictures_are_read_from_their_files() {
    use acadrust::entities::{EntityType, RasterImage};
    use acadrust::objects::{ImageDefinition, ObjectType};
    use acadrust::types::Vector3;
    use acadrust::{CadDocument, DwgWriter, DxfWriter};
    use paramaxis_exchange::{PictureFrom, read_cad_with};
    let mut doc = CadDocument::new();
    doc.header.insertion_units = 5;
    for path in [r"C:\Office\logo.png", "gone.png"] {
        let mut definition = ImageDefinition::new(path);
        (definition.handle, definition.size_in_pixels) = (doc.allocate_handle(), (40, 20));
        definition.is_loaded = true;
        let at = Vector3::new(1.0, 2.0, 0.0);
        let mut logo = RasterImage::with_size(path, at, 40.0, 20.0, 4.0, 2.0);
        logo.definition_handle = Some(definition.handle);
        let kept = ObjectType::ImageDefinition(definition.clone());
        doc.objects.insert(definition.handle, kept);
        doc.add_entity(EntityType::RasterImage(logo)).unwrap();
    }
    let files = [
        DwgWriter::write_to_vec(&doc).unwrap(),
        DxfWriter::new(&doc).write_to_vec().unwrap(),
    ];
    let find = |from: PictureFrom| match from {
        PictureFrom::Path(path) if path.ends_with("logo.png") => Ok(vec![1, 2, 3]),
        _ => Err("it is not there".to_string()),
    };
    for bytes in files {
        // Without somewhere to look, they are only counted.
        assert!(read_cad(bytes.clone(), "Block").is_err());
        let read = read_cad_with(bytes, "Block", &find).unwrap();
        let [logo] = &read.drawing.pictures[..] else {
            panic!("{:?}", read.drawing.pictures);
        };
        assert_eq!(
            (&logo.name[..], &logo.file[..]),
            ("logo.png", &[1, 2, 3][..])
        );
        let [a, _, c, _] = logo.corners();
        assert_eq!((a.x, a.y), (10.0, 20.0));
        assert!(
            (c.x - 50.0).abs() < 1e-6 && (c.y - 40.0).abs() < 1e-6,
            "{c:?}"
        );
        assert_eq!(
            read.notes,
            ["left out the picture gone.png: it is not there"]
        );
    }
}

/// The bytes of a small BMP of two dots, red and blue, after its file header.
fn two_dots() -> Vec<u8> {
    let mut bits = vec![];
    for part in [40u32, 2, 1] {
        bits.extend(part.to_le_bytes());
    }
    for part in [1u16, 24] {
        bits.extend(part.to_le_bytes());
    }
    for part in [0u32, 8, 0, 0, 0, 0] {
        bits.extend(part.to_le_bytes());
    }
    bits.extend([0, 0, 255, 255, 0, 0, 0, 0]);
    bits
}

#[test]
fn parts_of_pictures_and_those_within_are_read() {
    use acadrust::compound_file::{
        BinaryRecord, CompoundEntry, CompoundFile, CompoundStorage, CompoundStream,
        CompoundStreamContent, StructuredStoragePayload,
    };
    use acadrust::entities::{
        ClipBoundary, ClipMode, EntityType, Ole2Frame, OleFrameEnvelope, RasterImage,
    };
    use acadrust::objects::{ImageDefinition, ObjectType};
    use acadrust::types::{Vector2, Vector3};
    use acadrust::{CadDocument, DwgWriter, DxfWriter};
    use paramaxis_exchange::{PictureFrom, read_cad_with};
    let mut doc = CadDocument::new();
    doc.header.insertion_units = 4;
    let at = Vector2::new;
    // The right half, the same as a hole, and a triangle.
    let half = || ClipBoundary::rectangular(at(19.5, -0.5), at(39.5, 19.5));
    let mut hole = half();
    hole.clip_mode = ClipMode::Inside;
    let triangle = vec![at(-0.5, 19.5), at(39.5, 19.5), at(-0.5, -0.5)];
    for clip in [half(), hole, ClipBoundary::polygonal(triangle)] {
        let mut definition = ImageDefinition::new("logo.png");
        (definition.handle, definition.size_in_pixels) = (doc.allocate_handle(), (40, 20));
        definition.is_loaded = true;
        let mut logo = RasterImage::with_size("logo.png", Vector3::ZERO, 40.0, 20.0, 40.0, 20.0);
        logo.definition_handle = Some(definition.handle);
        (logo.clip_boundary, logo.clipping_enabled) = (clip, true);
        let kept = ObjectType::ImageDefinition(definition.clone());
        doc.objects.insert(definition.handle, kept);
        doc.add_entity(EntityType::RasterImage(logo)).unwrap();
    }
    // What is pasted is kept without the start of its file, or as something else.
    for data in [two_dots(), b"a spreadsheet, say".to_vec()] {
        let mut root = CompoundStorage::root();
        let mut stream = vec![];
        for part in [0xFFFF_FFFFu32, 8, 4, 1, 0xFFFF_FFFF, 0, 0, 0, 0] {
            stream.extend(part.to_le_bytes());
        }
        stream.extend((data.len() as u32).to_le_bytes());
        stream.extend(&data);
        // Anything else is not marked as a picture.
        if data.starts_with(b"a") {
            stream[4] = 1;
        }
        root.entries.push(CompoundEntry::Stream(CompoundStream {
            name: "\u{2}OlePres000".into(),
            class_id: [0; 16],
            state_bits: 0,
            creation_time: 0,
            modified_time: 0,
            content: CompoundStreamContent::Binary(BinaryRecord::split(&stream, 4096)),
        }));
        let mut frame = Ole2Frame::new();
        frame.upper_left_corner = Vector3::new(100.0, 30.0, 0.0);
        frame.lower_right_corner = Vector3::new(140.0, 10.0, 0.0);
        frame.storage = StructuredStoragePayload {
            compound_file: Some(CompoundFile {
                root,
                ..Default::default()
            }),
            ..Default::default()
        };
        frame.envelope = OleFrameEnvelope::Geometry {
            marker: 0x5580,
            upper_right: Vector3::new(140.0, 30.0, 0.0),
            lower_left: Vector3::new(100.0, 10.0, 0.0),
            extension_records: BinaryRecord::split(&[0; 26], 4096),
        };
        doc.add_entity(EntityType::Ole2Frame(Box::new(frame)))
            .unwrap();
    }
    let find = |from: PictureFrom| match from {
        PictureFrom::Path(_) => Ok(vec![1]),
        PictureFrom::Within(file) => Ok(file.to_vec()),
    };
    for bytes in [
        DxfWriter::new(&doc).write_to_vec().unwrap(),
        DwgWriter::write_to_vec(&doc).unwrap(),
    ] {
        let is_dwg = bytes.starts_with(b"AC");
        let read = read_cad_with(bytes, "Block", &find).unwrap();
        let [a, b, c, pasted] = &read.drawing.pictures[..] else {
            panic!("{:?} {:?}", read.drawing.pictures, read.notes);
        };
        let shows = |p: &paramaxis_core::ImportedPicture, x, y| {
            p.clip.as_ref().unwrap().shows(Point2::new(x, y))
        };
        assert!(shows(a, 0.75, 0.5) && !shows(a, 0.25, 0.5), "{:?}", a.clip);
        // The library reads holes in DWG files, but does not write them.
        if !is_dwg {
            assert!(!shows(b, 0.75, 0.5) && shows(b, 0.25, 0.5), "{:?}", b.clip);
        }
        // Their dots count down from the top, and shares up from the bottom.
        assert!(shows(c, 0.2, 0.2) && !shows(c, 0.8, 0.8), "{:?}", c.clip);
        assert_eq!(pasted.clip, None);
        assert_eq!(pasted.corners()[0], Point2::new(100.0, 10.0));
        assert_eq!(pasted.corners()[2], Point2::new(140.0, 30.0));
        assert!(pasted.file.starts_with(b"BM"));
        assert_eq!(pasted.file[10], 54, "where its dots start");
        assert_eq!(&pasted.file[14..], two_dots());
        assert_eq!(
            read.notes,
            ["left out something embedded in it: it is not kept there as a picture"]
        );
    }
}
