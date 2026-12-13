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
        assert_eq!(read.notes, ["left out: 1 hatches"], "{format:?}");
        let [walls, grid] = &drawing.paths[..] else {
            panic!("{format:?} {:?}", drawing.paths);
        };
        assert_eq!(drawing.layers[walls.layer], "Walls");
        assert_eq!(drawing.layers[grid.layer], "Grids");
        assert_eq!((walls.color, grid.color), (BLACK, RED));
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
