use std::path::PathBuf;

use paramaxis_core::*;
use paramaxis_exchange::read_cloud;

/// Somewhere for a file, which goes when this does.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let name = format!("paramaxis-cloud-{}-{name}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn with(name: &str, contents: impl AsRef<[u8]>) -> Self {
        let file = Self::new(name);
        std::fs::write(&file.0, contents).unwrap();
        file
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

type Point = ([f64; 3], [u8; 3]);

/// Three places in metres, with a colour each.
const POINTS: [Point; 3] = [
    ([1.0, 2.0, 0.5], [255, 0, 0]),
    ([-3.25, 4.5, 1.5], [0, 255, 0]),
    ([6.0, -7.0, 2.5], [0, 0, 255]),
];

fn check(file: &Temp, colored: bool) {
    let cloud = read_cloud(&file.0).unwrap();
    assert_eq!((cloud.len(), cloud.total), (3, 3));
    let placed = placed(cloud);
    for ((at, z, color), (wanted, shade)) in placed.points().zip(POINTS) {
        let off = [
            at.x - wanted[0] * 1e3,
            at.y - wanted[1] * 1e3,
            z - wanted[2] * 1e3,
        ];
        assert!(off.iter().all(|v| v.abs() < 1.0), "{at:?} {z} {wanted:?}");
        if colored {
            assert_eq!([color.r, color.g, color.b], shade);
        }
    }
}

fn placed(cloud: PointCloud) -> PlacedCloud {
    PlacedCloud {
        cloud: cloud.into(),
        position: Point2::new(0.0, 0.0),
        rotation: 0.0,
        mirrored: false,
        up: 0.0,
    }
}

#[test]
fn lists_of_points_are_read() {
    let lines = |join: &str, middle: &str| -> String {
        let lines = POINTS.iter().map(|(p, c)| {
            let p = p.map(|v| v.to_string()).join(join);
            let c = c.map(|v| v.to_string()).join(join);
            format!("{p}{join}{middle}{c}\r\n")
        });
        lines.collect()
    };
    check(&Temp::with("a.xyz", lines(" ", "")), true);
    // With a count first, and intensity before the colour.
    let list = format!("3\n{}", lines(" ", "-1200 "));
    check(&Temp::with("b.pts", list), true);
    let list = format!("x,y,z,r,g,b\n{}", lines(",", ""));
    check(&Temp::with("c.csv", list), true);
    let wrong = Temp::with("d.txt", "Dear all,\n".repeat(200));
    assert!(read_cloud(&wrong.0).unwrap_err().contains("not a list"));
    assert!(read_cloud(&Temp::with("e.xyz", "").0).is_err());
}

fn ply(format: &str, body: Vec<u8>) -> Vec<u8> {
    let head = format!(
        "ply\nformat {format} 1.0\ncomment a scan\nelement vertex 3\nproperty double x\n\
         property float y\nproperty float z\nproperty uchar red\nproperty uchar green\n\
         property uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n"
    );
    [head.into_bytes(), body].concat()
}

#[test]
fn ply_files_are_read() {
    let (mut little, mut big, mut text) = (vec![], vec![], String::new());
    for (p, c) in POINTS {
        little.extend(p[0].to_le_bytes());
        big.extend(p[0].to_be_bytes());
        for v in &p[1..] {
            little.extend((*v as f32).to_le_bytes());
            big.extend((*v as f32).to_be_bytes());
        }
        little.extend(c);
        big.extend(c);
        text += &format!("{} {} {} {} {} {}\n", p[0], p[1], p[2], c[0], c[1], c[2]);
    }
    text += "3 0 1 2\n";
    check(&Temp::with("a.ply", ply("ascii", text.into())), true);
    let short = Temp::with("s.ply", ply("binary_little_endian", little[..30].into()));
    assert!(
        read_cloud(&short.0)
            .unwrap_err()
            .contains("part of the way")
    );
    check(
        &Temp::with("l.ply", ply("binary_little_endian", little)),
        true,
    );
    check(&Temp::with("b.ply", ply("binary_big_endian", big)), true);
}

#[test]
fn las_and_laz_files_are_read() {
    for (name, small) in [("a.las", false), ("b.laz", false), ("c.las", true)] {
        let file = Temp::new(name);
        let mut builder = las::Builder::from((1, 2));
        builder.point_format = las::point::Format::new(2).unwrap();
        let header = builder.into_header().unwrap();
        let mut writer = las::Writer::from_path(&file.0, header).unwrap();
        for ([x, y, z], c) in POINTS {
            // Most programs fill 16 bits, and some only 8 of them.
            let [r, g, b] = c.map(|v| u16::from(v) * if small { 1 } else { 257 });
            let point = las::Point {
                x,
                y,
                z,
                color: Some(las::Color::new(r, g, b)),
                ..Default::default()
            };
            writer.write_point(point).unwrap();
        }
        writer.close().unwrap();
        drop(writer);
        check(&file, true);
    }
    assert!(read_cloud(&Temp::with("bad.las", "nothing").0).is_err());
}

#[test]
fn e57_files_are_read_where_their_scanners_stood() {
    use e57::{Quaternion, Record, RecordValue as V, Transform, Translation};
    let file = Temp::new("a.e57");
    let mut writer = e57::E57Writer::from_file(&file.0, "a file").unwrap();
    let prototype = vec![
        Record::CARTESIAN_X_F64,
        Record::CARTESIAN_Y_F64,
        Record::CARTESIAN_Z_F64,
        Record::COLOR_RED_U8,
        Record::COLOR_GREEN_U8,
        Record::COLOR_BLUE_U8,
    ];
    let mut scan = writer.add_pointcloud("a scan", prototype).unwrap();
    // The scanner was 10 m along x, turned a quarter to the left.
    let half = std::f64::consts::FRAC_PI_4;
    scan.set_transform(Some(Transform {
        rotation: Quaternion {
            w: half.cos(),
            x: 0.0,
            y: 0.0,
            z: half.sin(),
        },
        translation: Translation {
            x: 10.0,
            y: 0.0,
            z: 0.0,
        },
    }));
    for ([x, y, z], c) in POINTS {
        // So (a, b) there is (10 - b, a) here.
        let mut values = vec![V::Double(y), V::Double(10.0 - x), V::Double(z)];
        values.extend(c.map(|v| V::Integer(v.into())));
        scan.add_point(values).unwrap();
    }
    scan.finalize().unwrap();
    writer.finalize().unwrap();
    check(&file, true);
}

#[test]
fn closed_formats_say_what_to_do() {
    let file = Temp::with("a.rcp", "whatever");
    assert!(read_cloud(&file.0).unwrap_err().contains("E57"));
}

#[test]
fn large_scans_are_thinned_fairly() {
    // Some scanners go round and round, so each surface is every sixth point.
    let mut builder = CloudBuilder::keeping(10_000);
    for i in 0..200_000 {
        builder.add([f64::from(i), f64::from(i % 6), 0.0], None);
    }
    let cloud = builder.finish().unwrap();
    assert_eq!(cloud.total, 200_000);
    let kept = cloud.len();
    assert!((5_000..=10_000).contains(&kept), "{kept}");
    let placed = placed(cloud);
    let share = |of: &dyn Fn(Point2) -> bool| {
        placed.points().filter(|(p, ..)| of(*p)).count() as f64 / kept as f64
    };
    for i in 0..6 {
        let part = share(&|p| p.y == f64::from(i));
        assert!((part * 6.0 - 1.0).abs() < 0.15, "{i}: {part}");
        // And from the start of it to the end.
        let (from, to) = (f64::from(i) * 33_000.0, f64::from(i + 1) * 33_000.0);
        let part = share(&|p| p.x >= from && p.x < to);
        assert!((part * 200.0 / 33.0 - 1.0).abs() < 0.15, "{i}: {part}");
    }
}

#[test]
fn slices_and_places_follow_the_link() {
    // Surveyed half a million metres from anywhere.
    let mut builder = CloudBuilder::default();
    for i in 0..10 {
        let up = f64::from(i) * 100.0;
        builder.add([530_000_250.0 + up, 180_000_000.0, up], Some([9; 3]));
    }
    let cloud = builder.finish().unwrap();
    assert_eq!(cloud.origin, Point2::new(530_000_000.0, 180_000_000.0));
    let turned = PlacedCloud {
        position: Point2::new(1000.0, 0.0),
        rotation: std::f64::consts::FRAC_PI_2,
        up: 3000.0,
        ..placed(cloud)
    };
    assert_eq!(turned.extent(), (3000.0, 3900.0));
    let slice: Vec<_> = turned.between(3150.0, 3250.0).collect();
    assert_eq!(slice.len(), 1);
    // 450 mm along, now up the page.
    assert!((slice[0].x - 1000.0).abs() < 0.1 && (slice[0].y - 450.0).abs() < 0.1);
    let near = |at, reach| turned.nearest(at, reach, 3000.0, 4000.0);
    assert!(near(Point2::new(1010.0, 460.0), 20.0).is_some());
    assert!(near(Point2::new(1010.0, 480.0), 20.0).is_none());
}
