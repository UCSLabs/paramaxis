//! Reads scans: E57, LAS, LAZ, PLY and plain lists of points.
//!
//! All of them are taken to be in metres, as scanners write them.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use paramaxis_core::{CloudBuilder, PointCloud};

const MM: f64 = 1000.0;

/// What a scan file holds, thinned out if there is too much of it.
pub fn read_cloud(path: &Path) -> Result<PointCloud, String> {
    let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
    let mut to = CloudBuilder::default();
    match ending.to_str().unwrap_or_default() {
        "e57" => read_e57(path, &mut to)?,
        "las" | "laz" => read_las(path, &mut to)?,
        "ply" => read_ply(&mut open(path)?, &mut to)?,
        "rcp" | "rcs" => {
            return Err(
                "that is a closed format: export the scan as E57 from the program that made it"
                    .into(),
            );
        }
        _ => read_list(&mut open(path)?, &mut to)?,
    }
    to.finish().ok_or_else(|| "it has no points".into())
}

fn open(path: &Path) -> Result<BufReader<File>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    Ok(BufReader::with_capacity(1 << 20, file))
}

fn grey(share: f32) -> [u8; 3] {
    [(share.clamp(0.0, 1.0) * 255.0) as u8; 3]
}

fn read_e57(path: &Path, to: &mut CloudBuilder) -> Result<(), String> {
    let wrong = |e: e57::Error| e.to_string();
    let mut file = e57::E57Reader::from_file(path).map_err(wrong)?;
    for scan in file.pointclouds() {
        // Each is turned to where its scanner stood, and into x, y and z.
        for point in file.pointcloud_simple(&scan).map_err(wrong)? {
            let point = point.map_err(wrong)?;
            let e57::CartesianCoordinate::Valid { x, y, z } = point.cartesian else {
                continue;
            };
            let color = match (&point.color, point.intensity) {
                (Some(c), _) => Some([c.red, c.green, c.blue].map(|v| grey(v)[0])),
                (None, Some(i)) => Some(grey(i)),
                (None, None) => None,
            };
            to.add([x, y, z].map(|v| v * MM), color);
        }
    }
    Ok(())
}

fn read_las(path: &Path, to: &mut CloudBuilder) -> Result<(), String> {
    let wrong = |e: las::Error| e.to_string();
    let mut file = las::Reader::from_path(path).map_err(wrong)?;
    // Colours should fill 16 bits, but some programs only use 8 of them.
    let mut small = true;
    let mut seen = vec![];
    loop {
        let read = file.read_points(100_000).map_err(wrong)?;
        if read.is_empty() {
            break;
        }
        for point in read.points() {
            let point = point.map_err(wrong)?;
            if point.is_withheld {
                continue;
            }
            let at = [point.x, point.y, point.z].map(|v| v * MM);
            let color = point.color.map(|c| [c.red, c.green, c.blue]);
            small &= color.is_none_or(|c| c.iter().all(|v| *v < 256));
            seen.push((at, color));
        }
        // The first lot says which it is.
        for (at, color) in seen.drain(..) {
            to.add(at, color.map(|c| narrow(c, small)));
        }
    }
    Ok(())
}

fn narrow(color: [u16; 3], small: bool) -> [u8; 3] {
    color.map(|v| {
        if small {
            v.min(255) as u8
        } else {
            (v >> 8) as u8
        }
    })
}

/// A number on a line, however it is parted from the next.
fn numbers(line: &str) -> Option<Vec<f64>> {
    let parts = line.split([' ', '\t', ',', ';']).map(str::trim);
    let parts = parts.filter(|p| !p.is_empty());
    parts.map(|p| p.parse().ok()).collect()
}

/// Lines of x, y and z, then perhaps intensity, and perhaps a colour.
fn read_list(from: &mut impl BufRead, to: &mut CloudBuilder) -> Result<(), String> {
    let mut line = vec![];
    let (mut good, mut bad) = (0u64, 0u64);
    loop {
        line.clear();
        if from
            .read_until(b'\n', &mut line)
            .map_err(|e| e.to_string())?
            == 0
        {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if text.is_empty() || text.starts_with(['#', '/']) {
            continue;
        }
        let Some(values) = numbers(text).filter(|v| v.len() >= 3) else {
            // A heading, or a count of what follows.
            bad += 1;
            if bad > 100 && good == 0 {
                return Err("it is not a list of points".into());
            }
            continue;
        };
        good += 1;
        let shade = |v: &[f64]| {
            let whole = v.iter().all(|v| (0.0..=255.0).contains(v));
            whole.then(|| [v[0], v[1], v[2]].map(|v| v as u8))
        };
        let color = match values.len() {
            6 => shade(&values[3..6]),
            7.. => shade(&values[4..7]),
            _ => None,
        };
        to.add([values[0], values[1], values[2]].map(|v| v * MM), color);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Number {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Number {
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    fn read(self, bytes: &[u8], backwards: bool) -> f64 {
        let mut b = [0; 8];
        let size = self.size();
        b[..size].copy_from_slice(&bytes[..size]);
        if backwards {
            b[..size].reverse();
        }
        match self {
            Self::I8 => f64::from(b[0] as i8),
            Self::U8 => f64::from(b[0]),
            Self::I16 => f64::from(i16::from_le_bytes([b[0], b[1]])),
            Self::U16 => f64::from(u16::from_le_bytes([b[0], b[1]])),
            Self::I32 => f64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Self::U32 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Self::F32 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            Self::F64 => f64::from_le_bytes(b),
        }
    }
}

fn read_ply(from: &mut impl BufRead, to: &mut CloudBuilder) -> Result<(), String> {
    let mut line = String::new();
    let mut next = |from: &mut dyn BufRead| -> Result<String, String> {
        line.clear();
        match from.read_line(&mut line).map_err(|e| e.to_string())? {
            0 => Err("it stops before its points".into()),
            _ => Ok(line.trim().to_string()),
        }
    };
    if next(from)? != "ply" {
        return Err("it is not a PLY file".into());
    }
    let (mut format, mut count, mut first) = (String::new(), 0u64, None);
    let mut fields: Vec<(String, Number)> = vec![];
    loop {
        let line = next(from)?;
        let words: Vec<&str> = line.split_whitespace().collect();
        match words[..] {
            ["end_header"] => break,
            ["format", kind, _] => format = kind.into(),
            ["element", name, number] => {
                first.get_or_insert(name == "vertex");
                if name == "vertex" {
                    count = number.parse().map_err(|_| "it has no count of points")?;
                    fields.clear();
                }
                // What follows the points, such as faces, is not read.
                if name != "vertex" && first == Some(true) {
                    while next(from)? != "end_header" {}
                    break;
                }
            }
            ["property", "list", ..] if first == Some(true) => {
                return Err("its points have lists in them".into());
            }
            ["property", kind, name] => {
                let kind = Number::named(kind).ok_or("it has a kind of number not known here")?;
                fields.push((name.into(), kind));
            }
            _ => {}
        }
    }
    if first != Some(true) {
        return Err("its points do not come first".into());
    }
    let find = |name: &str| fields.iter().position(|(n, _)| n == name);
    let place = [find("x"), find("y"), find("z")];
    let [Some(x), Some(y), Some(z)] = place else {
        return Err("its points have no x, y and z".into());
    };
    let either = |a, b| find(a).or_else(|| find(b));
    let shades = [
        either("red", "diffuse_red"),
        either("green", "diffuse_green"),
        either("blue", "diffuse_blue"),
    ];
    let mut add = |values: &[f64]| {
        let color = match shades {
            [Some(r), Some(g), Some(b)] => Some([r, g, b].map(|i| {
                let most = match fields[i].1 {
                    Number::F32 | Number::F64 => 1.0,
                    Number::U16 => 65535.0,
                    _ => 255.0,
                };
                grey((values[i] / most) as f32)[0]
            })),
            _ => None,
        };
        to.add([values[x], values[y], values[z]].map(|v| v * MM), color);
    };
    let mut values = vec![0.0; fields.len()];
    if format == "ascii" {
        for _ in 0..count {
            let read = numbers(&next(from)?).filter(|v| v.len() >= fields.len());
            add(&read.ok_or("one of its points makes no sense")?);
        }
        return Ok(());
    }
    let backwards = match format.as_str() {
        "binary_little_endian" => false,
        "binary_big_endian" => true,
        _ => return Err("it is a kind of PLY not known here".into()),
    };
    let mut bytes = vec![0; fields.iter().map(|(_, n)| n.size()).sum()];
    for _ in 0..count {
        from.read_exact(&mut bytes)
            .map_err(|_| "it stops part of the way through")?;
        let mut at = 0;
        for (value, (_, kind)) in values.iter_mut().zip(&fields) {
            *value = kind.read(&bytes[at..], backwards);
            at += kind.size();
        }
        add(&values);
    }
    Ok(())
}
