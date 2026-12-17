//! Walkthroughs in the 3D view: playing them, changing the way they go, and
//! saving them, or what any 3D view shows, as pictures.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use iced::futures::channel::mpsc;
use iced::widget::{column, container, row, scrollable, slider, text, text_input};
use iced::{Center, Element, Task, Theme};
use paramaxis_core::{ElementId, Line2, Orientation, Point2, Side, Stop, Walk};
use paramaxis_view::{Camera, Lines, Projection, Scene, Shot, Sunlight};

use crate::app::{App, Message as AppMessage};
use crate::dock::Panel;
use crate::icons;
use crate::ribbon::{self, Button};

/// Of saved pictures, in pixels.
const SIZE: (u32, u32) = (1920, 1080);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Frames,
    PerSecond,
}

#[derive(Debug, Clone)]
pub enum Message {
    Play,
    /// Another moment has come while it plays.
    Tick(Instant),
    /// To a picture.
    To(f64),
    /// To the next stop, or the one before.
    Stop(bool),
    Typed(Field, String),
    Set,
    /// Makes where the camera is now a stop.
    Keep,
    Remove,
    /// Saves every picture.
    Save,
    /// Where to was chosen, or not.
    Chosen(Option<PathBuf>),
    Saved(u32),
    Done(Result<PathBuf, String>),
    /// Saves one picture of the 3D view as it looks now.
    Picture,
}

/// How far along the walkthrough that is open has got.
#[derive(Debug, Default)]
pub struct Walking {
    pub frame: f64,
    /// When it began to play, and where from.
    playing: Option<(Option<Instant>, f64)>,
    typed: [Option<String>; 2],
    /// How many pictures have been saved of how many, and what stops it.
    saving: Option<(u32, u32, Arc<AtomicBool>)>,
}

impl Walking {
    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// Takes over the saving of pictures from another.
    pub fn take_saving(&mut self, from: &mut Self) {
        self.saving = from.saving.take().or(self.saving.take());
    }

    /// The user is looking about for themselves.
    pub fn pause(&mut self) {
        self.playing = None;
    }
}

/// The way of the walkthrough that is open, for plans to show.
#[derive(Debug, Clone)]
pub struct Trail {
    pub id: ElementId,
    walk: Walk,
    pub path: Vec<Point2>,
    pub stops: Vec<Point2>,
    pub eye: Point2,
    /// Which way it looks, one unit long.
    pub ahead: (f64, f64),
    /// The stop that the camera is at.
    pub at: Option<usize>,
}

/// What can be taken hold of in a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Stop(usize),
    /// Which way the camera looks at a stop.
    Sight(usize),
}

impl Trail {
    fn of(id: ElementId, walk: Walk, now: Stop, at: Option<usize>) -> Self {
        let on_plan = |eye: [f64; 3]| Point2::new(eye[0], eye[1]);
        Self {
            id,
            path: walk.path(),
            stops: walk.stops.iter().map(|s| on_plan(s.eye)).collect(),
            eye: on_plan(now.eye),
            ahead: now.ahead(),
            at,
            walk,
        }
    }

    /// As it would be with something dragged to a place.
    pub fn dragged(&self, hold: Hold, to: Point2) -> Self {
        let (walk, i) = match hold {
            Hold::Stop(i) => (self.walk.moved_stop(i, to), i),
            Hold::Sight(i) => (self.walk.turned_stop(i, to), i),
        };
        let now = walk.stops[i];
        Self::of(self.id, walk, now, Some(i))
    }

    /// How far from the way a place is, and the picture taken nearest to it.
    pub fn nearest(&self, to: Point2) -> (f64, f64) {
        let parts = (self.path.len() - 1) as f64;
        let sides = self.path.windows(2).enumerate().map(|(i, w)| {
            let line = Line2::new(w[0], w[1]);
            let at = line.nearest(to);
            let along = Line2::new(w[0], at).length() / line.length().max(1e-6);
            let frame = (i as f64 + along.min(1.0)) / parts * self.walk.last();
            (Line2::new(at, to).length(), frame)
        });
        let nearest = sides.min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.unwrap_or((f64::INFINITY, 0.0))
    }
}

pub fn camera_at(scene: &Scene, from: &Orientation) -> Camera {
    let [x, y, z] = from.target;
    let distance = (from.distance / 1000.0) as f32;
    let target = scene.locate(Point2::new(x, y), z);
    Camera::from_parts(target, distance, from.turned()).seeing(from.angle as f32)
}

/// Writes one picture. Nothing in it is seen through, so only colours are kept.
fn write(path: &Path, size: (u32, u32), pixels: &[u8]) -> Result<(), String> {
    let problem = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = fs::File::create(path).map_err(|e| problem(&e))?;
    encode(std::io::BufWriter::new(file), size, pixels).map_err(|e| problem(&e))
}

/// The part of a picture of `size` that a crop of a 3D view keeps, as its
/// left, top, width and height in pixels, for a camera seeing so far round.
pub fn kept(
    crop: Option<paramaxis_core::CropFrame>,
    camera: &paramaxis_view::Camera,
    (width, height): (u32, u32),
) -> [u32; 4] {
    let whole = [0, 0, width, height];
    let Some(crop) = crop else {
        return whole;
    };
    let spread = camera.spread(width as f32 / height as f32).as_dvec2();
    let across = |v: f64, i: usize, size: u32| {
        let share = (v + spread[i]) / (2.0 * spread[i]);
        (share.clamp(0.0, 1.0) * f64::from(size)).round() as u32
    };
    let [left, right] = [crop.low[0], crop.high[0]].map(|v| across(v, 0, width));
    // Pictures go down from the top.
    let [top, bottom] = [crop.high[1], crop.low[1]].map(|v| height - across(v, 1, height));
    if right <= left || bottom <= top {
        return whole;
    }
    [left, top, right - left, bottom - top]
}

/// Only the part of a picture that `[left, top, width, height]` says.
pub fn cut_out(pixels: &[u8], width: u32, [left, top, w, h]: [u32; 4]) -> Vec<u8> {
    let row = |y: u32| {
        let start = ((y * width + left) * 4) as usize;
        &pixels[start..start + (w * 4) as usize]
    };
    (top..top + h).flat_map(row).copied().collect()
}

/// A picture as PNG. Nothing in it is seen through, so only colours are kept.
pub fn encode(
    to: impl std::io::Write,
    (width, height): (u32, u32),
    pixels: &[u8],
) -> Result<(), png::EncodingError> {
    let mut to = png::Encoder::new(to, width, height);
    to.set_color(png::ColorType::Rgb);
    let (each, _) = pixels.as_chunks::<4>();
    let colors: Vec<u8> = each.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut writer = to.write_header()?;
    writer.write_image_data(&colors)?;
    writer.finish()
}

/// A name that any computer takes for a file.
pub fn plain(name: &str) -> String {
    let safe = |c: char| !c.is_control() && !"/\\:*?\"<>|".contains(c);
    let kept: String = name.chars().filter(|c| safe(*c)).collect();
    match kept.trim().trim_matches('.') {
        "" => "Pictures".into(),
        kept => kept.into(),
    }
}

/// A new folder in another, with a number after its name if that is taken.
fn fresh_folder(within: &Path, name: &str) -> Result<PathBuf, String> {
    let mut tries = (1..1000).map(|n| match n {
        1 => within.join(name),
        n => within.join(format!("{name} {n}")),
    });
    let path = tries.find(|p| !p.exists());
    let path = path.ok_or("there are too many folders of that name")?;
    fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Where a picture is taken from, and in what light.
pub type Place = (Projection, Option<Sunlight>);

/// Saves a picture for each place in a new folder, saying how many there are
/// so far. Stopped, it leaves those it has.
pub fn save_all(
    shot: Shot,
    from: Vec<Place>,
    (within, name): (&Path, &str),
    stop: &AtomicBool,
    part: [u32; 4],
    mut tell: impl FnMut(u32),
) -> Result<PathBuf, String> {
    let folder = fresh_folder(within, &plain(name))?;
    let (size, mut count) = (shot.size, 0);
    let [_, _, w, h] = part;
    let mut problem = None;
    let drew = shot.film(from, |pixels| {
        count += 1;
        let path = folder.join(format!("{count:05}.png"));
        let pixels = cut_out(&pixels, size.0, part);
        problem = write(&path, (w, h), &pixels).err();
        tell(count);
        problem.is_none() && !stop.load(Ordering::Relaxed)
    });
    match problem {
        Some(problem) => Err(problem),
        None if !drew => Err("there is no graphics processor to draw them".into()),
        None => Ok(folder),
    }
}

impl App {
    /// The walkthrough that is open in the 3D view being worked in.
    pub fn open_walk(&self) -> Option<(ElementId, Walk)> {
        let id = self.saved_view?;
        Some((id, self.walk_of(id)?))
    }

    fn walk_of(&self, id: ElementId) -> Option<Walk> {
        self.doc.upright(Some(Side::Model(id))).walk
    }

    /// What plans show of it, while it can be seen.
    pub fn trail(&self) -> Option<Trail> {
        // The one worked in comes first, if there are several.
        let open = std::iter::once(&self.saved_view).chain(self.waiting.keys());
        let mut open = open.copied().flatten();
        let (id, walk) = open.find_map(|id| {
            let is_seen = self.dock.is_visible(Panel::Saved(id));
            Some((id, self.walk_of(id).filter(|_| is_seen)?))
        })?;
        let (view, walking) = self.open_3d(Some(id))?;
        let now = Stop::of(&self.orientation_of(Some(id), view));
        // It may have been walked away from there.
        let at = walk.stop_near(walking.frame).filter(|i| {
            let off = [0, 1, 2].map(|n| walk.stops[*i].eye[n] - now.eye[n]);
            off.iter().all(|v| v.abs() < 50.0)
        });
        Some(Trail::of(id, walk, now, at))
    }

    /// Goes to a stop that was clicked in a plan, and first puts it where it
    /// was dragged.
    pub fn drag_walk(&mut self, id: ElementId, hold: Hold, to: Option<Point2>) {
        let Some(walk) = self.walk_of(id) else {
            return;
        };
        let (what, changed, i) = match (hold, to) {
            (Hold::Stop(i), Some(to)) if i < walk.stops.len() => {
                ("Move Key Frame", walk.moved_stop(i, to), i)
            }
            (Hold::Sight(i), Some(to)) if i < walk.stops.len() => {
                ("Turn Key Frame", walk.turned_stop(i, to), i)
            }
            (Hold::Stop(i) | Hold::Sight(i), _) => ("", walk.clone(), i),
        };
        if changed == walk || self.set_walk(what, id, changed) {
            self.go_to_stop(id, i);
        }
    }

    /// Puts one more stop on the way, at a picture.
    pub fn split_walk(&mut self, id: ElementId, frame: f64) {
        let Some(walk) = self.walk_of(id) else {
            return;
        };
        let (to, i) = walk.split(frame);
        if to == walk || self.set_walk("Key Frame", id, to) {
            self.go_to_stop(id, i);
        }
    }

    fn go_to_stop(&mut self, id: ElementId, i: usize) {
        self.turn_to(Some(id));
        self.walking.pause();
        let Some((_, walk)) = self.open_walk() else {
            return;
        };
        if let Some(at) = walk.stops_at().get(i) {
            self.go_along(*at);
            self.notice = Some(format!(
                "Key frame {} of {}: drag its dot to move it, or the one ahead of it to turn it.",
                i + 1,
                walk.stops.len()
            ));
        }
    }

    /// Stands where the open walkthrough has got to.
    pub fn go_along(&mut self, frame: f64) {
        if let Some((_, walk)) = self.open_walk() {
            self.walking.frame = frame.clamp(0.0, walk.last());
            let there = walk.at(self.walking.frame).orientation();
            self.auto_fit = false;
            self.view.camera = camera_at(&self.view.scene, &there);
        }
    }

    /// Begins at the beginning, as when a walkthrough is opened.
    pub fn start_walk(&mut self) {
        let saving = self.walking.saving.take();
        self.walking = Walking {
            saving,
            ..Walking::default()
        };
        self.go_along(0.0);
    }

    fn set_walk(&mut self, what: &'static str, id: ElementId, walk: Walk) -> bool {
        self.notice = None;
        self.change(what, |t| t.set_walk(id, walk));
        self.notice.is_none()
    }

    pub fn update_walk(&mut self, message: Message) -> Task<AppMessage> {
        match message {
            Message::Picture => return self.save_picture(),
            Message::Saved(count) => {
                if let Some((so_far, _, _)) = &mut self.walking.saving {
                    *so_far = count;
                }
                return Task::none();
            }
            Message::Done(result) => {
                self.walking.saving = None;
                self.notice = Some(match result {
                    Ok(folder) => format!("Saved in {}", folder.display()),
                    Err(problem) => format!("Not saved: {problem}"),
                });
                return Task::none();
            }
            _ => {}
        }
        let Some((id, walk)) = self.open_walk() else {
            self.walking.pause();
            return Task::none();
        };
        let frame = self.walking.frame;
        match message {
            Message::Play => {
                self.walking.playing = match self.walking.is_playing() {
                    true => None,
                    // From the start again once it has ended.
                    false if frame >= walk.last() => Some((None, 0.0)),
                    false => Some((None, frame)),
                };
            }
            Message::Tick(now) => {
                let Some((began, from)) = &mut self.walking.playing else {
                    return Task::none();
                };
                let gone = now.duration_since(*began.get_or_insert(now)).as_secs_f64();
                let to = *from + gone * f64::from(walk.per_second);
                if to >= walk.last() {
                    self.walking.pause();
                }
                self.go_along(to);
            }
            Message::To(frame) => {
                self.walking.pause();
                self.go_along(frame);
            }
            Message::Stop(onwards) => {
                self.walking.pause();
                let stops = walk.stops_at().into_iter();
                let next = match onwards {
                    true => stops.filter(|at| *at > frame + 0.01).reduce(f64::min),
                    false => stops.filter(|at| *at < frame - 0.01).reduce(f64::max),
                };
                // Back where it was if it has been turned away from.
                self.go_along(next.unwrap_or(frame));
            }
            Message::Typed(field, typed) => {
                self.walking.typed[field as usize] = Some(typed);
            }
            Message::Set => {
                let typed = std::mem::take(&mut self.walking.typed);
                let mut to = walk.clone();
                for (typed, value) in typed.iter().zip([&mut to.frames, &mut to.per_second]) {
                    if let Some(typed) = typed {
                        match typed.trim().parse() {
                            Ok(number) => *value = number,
                            Err(_) => {
                                self.notice = Some(format!("{typed:?} is not a whole number."));
                                return Task::none();
                            }
                        }
                    }
                }
                let share = frame / walk.last();
                let last = to.last();
                if to != walk && self.set_walk("Walkthrough Frames", id, to) {
                    self.walking.pause();
                    self.go_along(share * last);
                }
            }
            Message::Keep => {
                self.walking.pause();
                let here = Stop::of(&self.orientation());
                let (to, i) = walk.with_stop(frame, here);
                let at = to.stops_at()[i];
                let moved = to.stops.len() == walk.stops.len();
                if self.set_walk("Key Frame", id, to) {
                    self.go_along(at);
                    self.notice = Some(match moved {
                        true => format!("Key frame {} is here now.", i + 1),
                        false => format!("Added key frame {} here.", i + 1),
                    });
                }
            }
            Message::Remove => {
                let without = walk.stop_near(frame).and_then(|i| walk.without_stop(i));
                if let Some(to) = without
                    && self.set_walk("Remove Key Frame", id, to)
                {
                    self.walking.pause();
                    self.go_along(frame);
                }
            }
            Message::Save => {
                if let Some((_, _, stop)) = &self.walking.saving {
                    stop.store(true, Ordering::Relaxed);
                    return Task::none();
                }
                self.walking.pause();
                return Self::ask_folder(|path| AppMessage::Walk(Message::Chosen(path)));
            }
            Message::Chosen(Some(within)) if self.walking.saving.is_none() => {
                return self.save_walk(id, &walk, within);
            }
            _ => {}
        }
        Task::none()
    }

    /// The 3D view as it is now, but for what is selected.
    pub fn shot(&self) -> Shot {
        Shot {
            scene: self.view.scene.clone(),
            view: Projection::Perspective(self.view.camera),
            style: self.view.style,
            sight: self.view.detail.into(),
            sun: self.view.sun,
            only_shadows: None,
            dark: false,
            lines: Lines::on_screen(self.view.pens.clone(), 1.0),
            size: SIZE,
        }
    }

    /// Every picture of a walkthrough, in order.
    pub fn film_of(&self, walk: &Walk) -> (Shot, Vec<Place>) {
        let places = (0..walk.frames).map(|i| {
            let there = walk.at(f64::from(i)).orientation();
            let view = Projection::Perspective(camera_at(&self.view.scene, &there));
            (view, self.view.sun)
        });
        (self.shot(), places.collect())
    }

    fn save_walk(&mut self, id: ElementId, walk: &Walk, within: PathBuf) -> Task<AppMessage> {
        let name = self.doc.name(id).unwrap_or_default().to_string();
        let (shot, places) = self.film_of(walk);
        let crop = self
            .doc
            .upright(Some(paramaxis_core::Side::Model(id)))
            .cropped_to();
        let first = places.first().map(|(view, _)| view);
        let part = match first {
            Some(Projection::Perspective(camera)) => kept(crop, camera, shot.size),
            _ => [0, 0, shot.size.0, shot.size.1],
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.walking.saving = Some((0, walk.frames, stop.clone()));
        let (tell, told) = mpsc::unbounded();
        std::thread::spawn(move || {
            let done = save_all(shot, places, (&within, &name), &stop, part, |count| {
                let _ = tell.unbounded_send(Message::Saved(count));
            });
            let _ = tell.unbounded_send(Message::Done(done));
        });
        Task::stream(told).map(AppMessage::Walk)
    }

    fn save_picture(&mut self) -> Task<AppMessage> {
        let shot = self.shot();
        let crop = self.doc.upright(self.shown_3d()).cropped_to();
        let part = kept(crop, &self.view.camera, shot.size);
        let name = self.panel_3d().title(&self.doc);
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("PNG picture", &["png"])
            .set_file_name(format!("{}.png", plain(&name)));
        Task::future(async move {
            let Some(file) = dialog.save_file().await else {
                return AppMessage::Exported(Ok(None));
            };
            let path = file.path().to_path_buf();
            let pixels = shot.take();
            let pixels = pixels.ok_or("there is no graphics processor to draw it".to_string());
            let pixels = pixels.map(|p| cut_out(&p, shot.size.0, part));
            let [_, _, w, h] = part;
            let saved = pixels.and_then(|pixels| write(&path, (w, h), &pixels));
            AppMessage::Exported(saved.map(|()| Some(path)))
        })
    }

    /// Asks where to put a folder of pictures.
    pub fn ask_folder(then: fn(Option<PathBuf>) -> AppMessage) -> Task<AppMessage> {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Where to put a folder of pictures")
            .pick_folder();
        Task::perform(dialog, move |folder| {
            then(folder.map(|f| f.path().to_path_buf()))
        })
    }

    /// What is under a walkthrough, to play and change it.
    pub fn walk_bar(&self, panel: Panel) -> Option<Element<'_, AppMessage>> {
        let Panel::Saved(id) = panel else {
            return None;
        };
        let walk = self.walk_of(id)?;
        let (_, walking) = self.open_3d(Some(id))?;
        let theme = self.theme();
        let press = |art, label: &str, message: Option<Message>| {
            ribbon::icon(&theme, Button::new(art, label, message), false)
        };
        let (frame, last) = (walking.frame, walk.last());
        let (art, label) = match walking.is_playing() {
            true => (icons::PAUSE, "Pause"),
            false => (icons::PLAY, "Play"),
        };
        let here = walk.stop_near(frame);
        let at = match here {
            Some(i) => format!("Key frame {} of {}", i + 1, walk.stops.len()),
            None => format!("Frame {} of {}", frame.round() + 1.0, walk.frames),
        };
        let words = |words: String| {
            text(words)
                .size(11)
                .wrapping(text::Wrapping::None)
                .style(text::secondary)
        };
        let field = |id: &'static str, field: Field, value: u32| {
            let typed = walking.typed[field as usize].clone();
            text_input("", &typed.unwrap_or_else(|| value.to_string()))
                .id(id)
                .size(11)
                .padding([1, 6])
                .width(48)
                .on_input(move |v| Message::Typed(field, v))
                .on_submit(Message::Set)
        };
        let remove = here.filter(|_| walk.stops.len() > 2);
        let save = match &self.walking.saving {
            Some((count, all, _)) => format!("Stop saving ({count} of {all})"),
            None => "Save pictures…".into(),
        };
        let save = iced::widget::button(text(save).size(11).wrapping(text::Wrapping::None))
            .padding([2, 8])
            .style(iced::widget::button::text)
            .on_press(Message::Save);
        let playing = row![
            press(
                icons::STOP_BEFORE,
                "Key frame before",
                Some(Message::Stop(false))
            ),
            press(art, label, Some(Message::Play)),
            press(
                icons::STOP_AFTER,
                "Next key frame",
                Some(Message::Stop(true))
            ),
            slider(0.0..=last, frame, Message::To).step(1.0),
            words(at).width(110),
        ];
        let seconds = f64::from(walk.frames) / f64::from(walk.per_second);
        let changing = row![
            press(icons::KEEP_STOP, "Key frame from here", Some(Message::Keep)),
            press(
                icons::REMOVE_STOP,
                "Remove this key frame",
                remove.map(|_| Message::Remove),
            ),
            words("Frames".into()),
            field("Walk Frames", Field::Frames, walk.frames),
            words("a second".into()),
            field("Walk Speed", Field::PerSecond, walk.per_second),
            words(format!("{seconds:.0} s")),
            save,
        ];
        // In a narrow view the wheel brings the rest of it along.
        let unseen = scrollable::Scrollbar::new().width(0).scroller_width(0);
        let changing = scrollable(changing.spacing(6).align_y(Center))
            .direction(scrollable::Direction::Horizontal(unseen));
        let playing = playing.spacing(6).align_y(Center);
        let shade = |theme: &Theme| {
            container::background(theme.extended_palette().background.weakest.color)
        };
        let line = |inside: Element<'static, Message>| {
            container(inside).height(26).center_y(26).padding([0, 6])
        };
        let bar = container(column![line(playing.into()), line(changing.into())])
            .width(iced::Fill)
            .style(shade);
        let bar: Element<'_, Message> = bar.into();
        Some(
            bar.map(AppMessage::Walk)
                .map(move |m| AppMessage::In3d(Some(id), Box::new(m))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_cut_to_the_crop() {
        let camera = Camera::fit(glam::Vec3::ZERO, 1000.0);
        let size = (200, 100);
        assert_eq!(kept(None, &camera, size), [0, 0, 200, 100]);
        // The right half, and the top half of that.
        let spread = camera.spread(2.0).as_dvec2();
        let crop = paramaxis_core::CropFrame {
            low: [0.0, 0.0],
            high: [spread.x, spread.y],
            off: false,
            unseen: false,
        };
        let part = kept(Some(crop), &camera, size);
        assert_eq!(part, [100, 0, 100, 50]);
        let pixels: Vec<u8> = (0..200 * 100)
            .flat_map(|i: u32| [(i % 200) as u8, (i / 200) as u8, 0, 255])
            .collect();
        let cut = cut_out(&pixels, 200, part);
        assert_eq!(cut.len(), 100 * 50 * 4);
        assert_eq!(&cut[..2], &[100, 0]);
        assert_eq!(&cut[cut.len() - 4..cut.len() - 2], &[199, 49]);
    }
}
