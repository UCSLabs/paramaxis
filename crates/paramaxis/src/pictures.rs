//! Pictures from files, such as a logo in a title block.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};
use paramaxis_core::{ImportedPicture, PictureClip, Point2};
use paramaxis_exchange::PictureFrom;

use crate::drawing::Picture;

/// The most dots along a side, which is plenty for half the width of an A1 sheet.
const MOST: u32 = 3000;

/// What a picture on paper is made of, and the lowest and highest corners of
/// where it is.
pub type Placed = (Arc<Picture>, [Point2; 2]);

/// Reads a picture that a drawing in a folder has.
pub fn found(folder: &Path, from: PictureFrom) -> Result<Vec<u8>, String> {
    match from {
        PictureFrom::Path(path) => beside(folder, path),
        PictureFrom::Within(file) => prepared(file.to_vec()),
    }
}

/// Reads one that has a file of its own, by the path that it gives.
/// That is often one on somebody else's computer, so only its name is used, or
/// the way to it from that folder if it is further in.
pub fn beside(folder: &Path, path: &str) -> Result<Vec<u8>, String> {
    let path = path.replace('\\', "/");
    let inside = Path::new(&path);
    let mut parts = inside.components();
    let is_inside = parts.all(|p| matches!(p, Component::Normal(_) | Component::CurDir));
    let name = path.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || name == ".." {
        return Err("the drawing does not say which file it is".into());
    }
    let places: [Option<PathBuf>; 2] = [
        is_inside.then(|| folder.join(inside)),
        Some(folder.join(name)),
    ];
    let mut places = places.into_iter().flatten();
    let found = places.find(|place| place.is_file());
    let found = found.ok_or("its file is not in the same folder as the drawing")?;
    let size = std::fs::metadata(&found).map_err(|e| e.to_string())?.len();
    if size > 200 << 20 {
        return Err("its file is too large".into());
    }
    prepared(std::fs::read(found).map_err(|e| e.to_string())?)
}

/// The same picture as a PNG or JPEG file, no larger than it needs to be.
fn prepared(file: Vec<u8>) -> Result<Vec<u8>, String> {
    let picture = decoded(&file)?;
    let kept = matches!(
        image::guess_format(&file),
        Ok(ImageFormat::Png | ImageFormat::Jpeg)
    );
    let fits = picture.width().max(picture.height()) <= MOST;
    if kept && fits && file.len() <= paramaxis_core::PICTURE_BYTES {
        return Ok(file);
    }
    let picture = match fits {
        true => picture,
        false => picture.resize(MOST, MOST, image::imageops::FilterType::Triangle),
    };
    let mut to = std::io::Cursor::new(vec![]);
    let written = picture.write_to(&mut to, ImageFormat::Png);
    written.map_err(|e| e.to_string())?;
    if to.get_ref().len() > paramaxis_core::PICTURE_BYTES {
        // A photograph, which a JPEG holds in far less.
        to = std::io::Cursor::new(vec![]);
        let picture = DynamicImage::from(picture.to_rgb8());
        let written = picture.write_to(&mut to, ImageFormat::Jpeg);
        written.map_err(|e| e.to_string())?;
    }
    Ok(to.into_inner())
}

fn decoded(file: &[u8]) -> Result<DynamicImage, String> {
    let unreadable = "it is not a PNG, JPEG or BMP picture that can be read";
    let mut reader = ImageReader::new(std::io::Cursor::new(file));
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(20_000), Some(20_000));
    reader.limits(limits);
    let reader = reader.with_guessed_format().map_err(|e| e.to_string())?;
    reader.decode().map_err(|_| unreadable.into())
}

struct Kept {
    file: Weak<[u8]>,
    sides: [Point2; 2],
    clip: Option<PictureClip>,
    made: Option<Arc<Picture>>,
}

/// Those that have been read, for as long as a project has them. Sheets are
/// drawn again for every change.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(vec![]);

/// `None` if its file cannot be read.
pub fn placed(picture: &ImportedPicture) -> Option<Placed> {
    let sides = [picture.across, picture.up];
    let corners = match &picture.clip {
        Some(clip) if !clip.is_hole => {
            // No more of it than shows.
            let shown = clip.outline.iter().map(|q| {
                let (s, t) = (q.x.clamp(0.0, 1.0), q.y.clamp(0.0, 1.0));
                let [a, u] = sides;
                let (x, y) = (a.x * s + u.x * t, a.y * s + u.y * t);
                Point2::new(picture.corner.x + x, picture.corner.y + y)
            });
            shown.collect()
        }
        _ => picture.corners().to_vec(),
    };
    let low = corners
        .iter()
        .copied()
        .reduce(|a, b| least(a, b, f64::min))?;
    let high = corners.into_iter().reduce(|a, b| least(a, b, f64::max))?;
    if !(high.x > low.x && high.y > low.y) {
        return None;
    }
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    kept.retain(|k| k.file.strong_count() > 0);
    let file = Arc::downgrade(&picture.file);
    let mut known = kept.iter();
    let known = known.find(|k| k.sides == sides && k.clip == picture.clip && k.file.ptr_eq(&file));
    let made = match known {
        Some(known) => known.made.clone(),
        None => {
            let made = decoded(&picture.file).ok().map(|from| {
                let pixels = turned(
                    from.to_rgba8(),
                    sides,
                    [low, high],
                    picture.corner,
                    picture.clip.as_ref(),
                );
                Arc::new(Picture {
                    size: pixels.dimensions(),
                    handle: iced::widget::image::Handle::from_rgba(
                        pixels.width(),
                        pixels.height(),
                        pixels.into_raw(),
                    ),
                    dark: None,
                })
            });
            kept.push(Kept {
                file,
                sides,
                clip: picture.clip.clone(),
                made: made.clone(),
            });
            made
        }
    };
    Some((made?, [low, high]))
}

fn least(a: Point2, b: Point2, of: fn(f64, f64) -> f64) -> Point2 {
    Point2::new(of(a.x, b.x), of(a.y, b.y))
}

/// A picture as it is seen upright, if its sides are not, and only what shows of
/// it. What is round it is clear.
fn turned(
    from: RgbaImage,
    [across, up]: [Point2; 2],
    [low, high]: [Point2; 2],
    corner: Point2,
    clip: Option<&PictureClip>,
) -> RgbaImage {
    let long = |v: Point2| v.x.hypot(v.y);
    let slight = 1e-6 * long(across).max(long(up));
    let is_upright = across.y.abs() < slight && up.x.abs() < slight;
    if clip.is_none() && is_upright && across.x > 0.0 && up.y > 0.0 {
        return from;
    }
    let (w, h) = (f64::from(from.width()), f64::from(from.height()));
    let dots = (w / long(across)).max(h / long(up));
    let (wide, tall) = (high.x - low.x, high.y - low.y);
    let dots = dots.min(f64::from(MOST) / wide.max(tall));
    let size = [wide, tall].map(|v| (v * dots).round().max(1.0) as u32);
    let area = across.x * up.y - across.y * up.x;
    RgbaImage::from_fn(size[0], size[1], |i, j| {
        let x = low.x + (f64::from(i) + 0.5) / f64::from(size[0]) * wide - corner.x;
        let y = high.y - (f64::from(j) + 0.5) / f64::from(size[1]) * tall - corner.y;
        // How far along each side that is.
        let s = (x * up.y - y * up.x) / area;
        let t = (across.x * y - across.y * x) / area;
        let inside = (0.0..1.0).contains(&s) && (0.0..1.0).contains(&t);
        let inside = inside && clip.is_none_or(|c| c.shows(Point2::new(s, t)));
        let (u, v) = (s * w, (1.0 - t) * h);
        match inside {
            true => *from.get_pixel(
                (u as u32).min(from.width() - 1),
                (v as u32).min(from.height() - 1),
            ),
            false => image::Rgba([0, 0, 0, 0]),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_on_their_sides_are_turned() {
        // Red on the left and blue on the right.
        let colors = [[255, 0, 0, 255], [0, 0, 255, 255]];
        let from = RgbaImage::from_fn(2, 1, |x, _| image::Rgba(colors[x as usize]));
        let p = Point2::new;
        // A quarter turn anticlockwise puts its left at the bottom.
        let sides = [p(0.0, 20.0), p(-10.0, 0.0)];
        let to = turned(
            from.clone(),
            sides,
            [p(0.0, 0.0), p(10.0, 20.0)],
            p(10.0, 0.0),
            None,
        );
        assert_eq!(to.dimensions(), (1, 2));
        assert_eq!(to.get_pixel(0, 1).0, colors[0]);
        assert_eq!(to.get_pixel(0, 0).0, colors[1]);
        // Seen in a mirror.
        let sides = [p(-20.0, 0.0), p(0.0, 10.0)];
        let to = turned(
            from,
            sides,
            [p(0.0, 0.0), p(20.0, 10.0)],
            p(20.0, 0.0),
            None,
        );
        assert_eq!(to.get_pixel(0, 0).0, colors[1]);
    }

    #[test]
    fn only_part_of_a_picture_shows() {
        // Each dot a different red, in rows of four.
        let from = RgbaImage::from_fn(4, 4, |x, y| image::Rgba([(y * 4 + x) as u8, 0, 0, 255]));
        let mut file = std::io::Cursor::new(vec![]);
        from.write_to(&mut file, ImageFormat::Png).unwrap();
        let p = Point2::new;
        let mut picture = ImportedPicture {
            layer: 0,
            name: "logo.png".into(),
            corner: p(100.0, 50.0),
            across: p(40.0, 0.0),
            up: p(0.0, 40.0),
            file: file.into_inner().into(),
            clip: Some(PictureClip {
                outline: vec![p(0.5, 0.0), p(1.0, 0.0), p(1.0, 0.5), p(0.5, 0.5)],
                is_hole: false,
            }),
        };
        // The bottom right quarter, and no room for the rest.
        let (part, place) = placed(&picture).unwrap();
        assert_eq!(place, [p(120.0, 50.0), p(140.0, 70.0)]);
        assert_eq!(part.size, (2, 2));
        let reds: Vec<_> = part.pixels().chunks(4).map(|d| (d[0], d[3])).collect();
        assert_eq!(reds, [(10, 255), (11, 255), (14, 255), (15, 255)]);
        // All but that.
        picture.clip.as_mut().unwrap().is_hole = true;
        let (rest, place) = placed(&picture).unwrap();
        assert_eq!(place, [p(100.0, 50.0), p(140.0, 90.0)]);
        let clear = rest.pixels().chunks(4).filter(|d| d[3] == 0).count();
        assert_eq!((rest.size, clear), ((4, 4), 4));
    }

    #[test]
    fn pictures_are_only_looked_for_beside_the_drawing() {
        let folder = std::env::temp_dir().join(format!("paramaxis-logo-{}", std::process::id()));
        let inner = folder.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        let save = |at: &Path| RgbaImage::new(4, 2).save(at).unwrap();
        save(&folder.join("secret.png"));
        save(&inner.join("logo.bmp"));
        let found = |path: &str| beside(&inner, path);
        for path in ["logo.bmp", r"C:\Office\Logos\logo.bmp", "/srv/logo.bmp"] {
            // A kind that projects do not keep is made into one that they do.
            let file = found(path).unwrap();
            assert_eq!(image::guess_format(&file).unwrap(), ImageFormat::Png);
        }
        assert!(beside(&folder, r".\inner\logo.bmp").is_ok());
        for path in ["../secret.png", "secret.png", "", ".."] {
            assert!(found(path).is_err(), "{path}");
        }
        std::fs::write(inner.join("notes.png"), "not a picture").unwrap();
        assert!(found("notes.png").unwrap_err().contains("PNG, JPEG or BMP"));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
