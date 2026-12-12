use paramaxis_core::{Color, Point2};
use paramaxis_exchange::{CadFormat, CadItem, CadShape, read_cad, write_cad};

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
                dashed: false,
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
                dashed: true,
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
