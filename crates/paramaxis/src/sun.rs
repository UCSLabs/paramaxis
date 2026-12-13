//! The sun that casts shadows: its settings, its path drawn in the 3D view,
//! and locking which way that view looks.

use std::fmt;
use std::sync::Arc;

use glam::Vec3;
use iced::widget::{column, pick_list, radio, row, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    Document, GroundPlane, Orientation, SunPosition, SunSettings, Upright, VisualStyle,
};
use paramaxis_view::{Camera, Scene, Sunlight};

use crate::app::App;
use crate::dialog::{cancel, main, title};
use crate::dock::Panel;
use crate::viewing::side_of;

const TEXT_SIZE: f32 = 12.0;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// What is typed, in the order of the boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Day,
    Time,
    Zone,
    Azimuth,
    Altitude,
    Latitude,
    Longitude,
    North,
}

const FIELDS: usize = 8;

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    fixed: bool,
    month: u32,
    ground: GroundPlane,
    typed: [String; FIELDS],
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Fixed(bool),
    Month(u32),
    Ground(GroundPlane),
    Typed(Field, String),
    Apply,
    Ok,
    Cancel,
}

/// What can be done about which way the 3D view looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    Save,
    Restore,
    Off,
}

impl fmt::Display for Lock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Save => "Lock as it is",
            Self::Restore => "Go back and lock",
            Self::Off => "Unlock",
        })
    }
}

/// Whole numbers without a point, and others as short as they can be.
fn number(v: f64) -> String {
    ((v * 1000.0).round() / 1000.0).to_string()
}

fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn read_clock(typed: &str) -> Option<u32> {
    let (hours, minutes) = typed.trim().split_once([':', '.']).unwrap_or((typed, "0"));
    let (hours, minutes): (u32, u32) = (
        hours.trim().parse().ok()?,
        minutes.trim().parse().ok().filter(|m| *m < 60)?,
    );
    (hours < 24).then_some(hours * 60 + minutes)
}

impl Draft {
    pub fn new(doc: &Document) -> Self {
        let (sun, place) = (doc.sun(), doc.energy());
        let position = doc.sun_position();
        let [azimuth, altitude] = sun
            .fixed
            .unwrap_or([position.azimuth, position.altitude.max(0.0)]);
        Self {
            fixed: sun.fixed.is_some(),
            month: sun.month,
            ground: sun.ground,
            typed: [
                sun.day.to_string(),
                clock(sun.minutes),
                number(sun.zone),
                number(azimuth.round()),
                number(altitude.round()),
                number(place.latitude),
                number(place.longitude),
                number(place.north),
            ],
            problem: None,
        }
    }

    #[cfg(test)]
    pub fn is_wrong(&self) -> bool {
        self.problem.is_some()
    }

    fn read(&self, field: Field, name: &str) -> Result<f64, String> {
        let typed = self.typed[field as usize].trim();
        let value = typed.trim_end_matches('°').parse::<f64>().ok();
        let value = value.filter(|v| v.is_finite());
        value.ok_or_else(|| format!("{typed:?} is no use as {name}"))
    }

    fn settings(&self) -> Result<SunSettings, String> {
        let time = &self.typed[Field::Time as usize];
        let day = self.typed[Field::Day as usize].trim();
        let sun = SunSettings {
            month: self.month,
            day: day.parse().map_err(|_| format!("{day:?} is not a day"))?,
            minutes: read_clock(time)
                .ok_or_else(|| format!("{time:?} is not a time, such as 14:30"))?,
            zone: self.read(Field::Zone, "hours ahead of UTC")?,
            fixed: match self.fixed {
                true => Some([
                    self.read(Field::Azimuth, "a direction")?,
                    self.read(Field::Altitude, "a height")?,
                ]),
                false => None,
            },
            ground: self.ground,
        };
        match sun.problem() {
            Some(problem) => Err(problem.into()),
            None => Ok(sun),
        }
    }
}

/// The sun a view is lit by, if it shows shadows.
pub fn light_of(doc: &Document, upright: &Upright, scene: Option<&Scene>) -> Option<Sunlight> {
    let place = || doc.sun_position().direction().map(|v| v as f32);
    let ground = |scene: &Scene| {
        let height = doc.shadow_ground()?;
        Some(
            scene
                .locate(paramaxis_core::Point2::new(0.0, 0.0), height)
                .z,
        )
    };
    upright.shadows.then(|| Sunlight {
        direction: Vec3::from_array(place()),
        ground: scene.and_then(ground),
    })
}

/// The horizon with a pointer to true north, where the sun goes that day, and
/// where it is.
fn sky(doc: &Document, scene: &Scene) -> Vec<[f32; 3]> {
    let mut lines = vec![];
    let mut draw = |points: &[Vec3]| {
        lines.extend(points.windows(2).flatten().map(|p| p.to_array()));
    };
    let level = doc.shadow_ground().or_else(|| {
        let heights = doc
            .levels()
            .into_iter()
            .filter_map(|l| doc.elevation(l).ok());
        heights.min_by(f64::total_cmp)
    });
    let at = paramaxis_core::Point2::new(0.0, 0.0);
    let centre = Vec3 {
        z: scene.locate(at, level.unwrap_or(0.0)).z,
        ..scene.centre()
    };
    // Clear of the building, whose middle is higher up.
    let radius = (scene.radius() + centre.distance(scene.centre())).max(2.0) * 1.05;
    let towards = |azimuth: f64, altitude: f64, reach: f32| {
        let direction = SunPosition { azimuth, altitude }.direction();
        centre + Vec3::from_array(direction.map(|v| v as f32)) * radius * reach
    };
    let ring: Vec<_> = (0..=72)
        .map(|i| towards(f64::from(i) * 5.0, 0.0, 1.0))
        .collect();
    draw(&ring);
    let north = doc.energy().north;
    for (i, reach) in [1.12, 1.05, 1.05, 1.05].into_iter().enumerate() {
        let azimuth = north + 90.0 * i as f64;
        draw(&[towards(azimuth, 0.0, 0.96), towards(azimuth, 0.0, reach)]);
    }
    // An N on the ground beyond the pointer.
    let letter = [(-1.5, 1.15), (-1.5, 1.25), (1.5, 1.15), (1.5, 1.25)];
    draw(&letter.map(|(turn, reach)| towards(north + turn, 0.0, reach)));
    if doc.sun().fixed.is_none() {
        let path: Vec<_> = doc.sun_path();
        // Where it is up all day bar the middle of the night, that is two parts.
        for part in path.chunk_by(|a, b| (a.azimuth - b.azimuth).abs() < 60.0 || a.altitude > 1.0) {
            let points = part.iter().map(|p| towards(p.azimuth, p.altitude, 1.0));
            draw(&points.collect::<Vec<_>>());
        }
    }
    let sun = doc.sun_position();
    if sun.altitude >= 0.0 {
        let middle = towards(sun.azimuth, sun.altitude, 1.0);
        draw(&[centre, middle]);
        let size = radius * 0.05;
        for (a, b) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
            let round = (0..=24).map(|i| {
                let (sin, cos) = (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
                middle + (a * cos + b * sin) * size
            });
            draw(&round.collect::<Vec<_>>());
        }
    }
    lines
}

impl App {
    /// Lights the 3D view as the project now says.
    pub fn sync_sun(&mut self) {
        let upright = self.doc.upright(None);
        self.view.sun = light_of(&self.doc, &upright, Some(&self.view.scene));
        let lines = match upright.sun_path {
            true => sky(&self.doc, &self.view.scene),
            false => vec![],
        };
        if *self.view.sky != lines {
            self.view.sky = Arc::new(lines);
        }
        self.view.locked = upright.locked;
    }

    pub fn toggle_shadows(&mut self) {
        let Some(panel) = self.active_view() else {
            return;
        };
        let Some(side) = side_of(panel) else {
            self.notice = Some("Shadows are for 3D, elevations and sections, not plans.".into());
            return;
        };
        let mut upright = self.doc.upright(side);
        upright.shadows = !upright.shadows;
        let (on, style) = (upright.shadows, upright.visual_style());
        self.change("Shadows", |t| t.set_upright(upright));
        if on && self.notice.is_none() {
            self.notice = match self.doc.sun_position().altitude {
                _ if style == VisualStyle::Wireframe => {
                    Some("Shadows do not show in wireframe.".into())
                }
                h if h <= 0.0 => Some("The sun is down at the time set for it.".into()),
                _ => None,
            };
        }
    }

    pub fn toggle_sun_path(&mut self) {
        let mut upright = self.doc.upright(None);
        upright.sun_path = !upright.sun_path;
        self.change("Sun Path", |t| t.set_upright(upright));
    }

    /// The 3D view as it was saved, if it was.
    fn saved_camera(&self) -> Option<Camera> {
        let saved = self.doc.upright(None).saved?;
        let [x, y, z] = saved.target;
        let target = self.view.scene.locate(paramaxis_core::Point2::new(x, y), z);
        let turned = [saved.yaw, saved.pitch].map(|v| v as f32);
        let distance = (saved.distance / 1000.0) as f32;
        Some(Camera::from_parts(target, distance, turned))
    }

    pub fn lock_view(&mut self, lock: Lock) {
        let mut upright = self.doc.upright(None);
        upright.locked = lock != Lock::Off;
        if lock == Lock::Save {
            let (target, distance, [yaw, pitch]) = self.view.camera.parts();
            upright.saved = Some(Orientation {
                target: self.view.scene.place(target),
                distance: f64::from(distance) * 1000.0,
                yaw: f64::from(yaw),
                pitch: f64::from(pitch),
            });
        }
        self.change("Lock 3D View", |t| t.set_upright(upright));
        if lock == Lock::Restore {
            self.restore_view();
        }
    }

    /// Looks the way it was locked, as when a project is opened.
    pub fn restore_view(&mut self) {
        if let Some(camera) = self.saved_camera() {
            self.auto_fit = false;
            self.view.camera = camera;
        }
    }

    /// Brings everything into the 3D view, from where it looks if that is locked.
    pub fn fit_view(&mut self) {
        let scene = &self.view.scene;
        let (_, _, turned) = self.view.camera.parts();
        // The sun's path goes round it all.
        let path = self.view.sky.iter();
        let path = path.map(|p| scene.centre().distance(Vec3::from_array(*p)));
        let fitted = Camera::fit(scene.centre(), path.fold(scene.radius(), f32::max));
        self.view.camera = match self.view.locked {
            true => {
                let (target, distance, _) = fitted.parts();
                Camera::from_parts(target, distance, turned)
            }
            false => fitted,
        };
    }

    pub fn update_sun(&mut self, message: Message) {
        let draft = &mut self.review.sun;
        draft.problem = None;
        let closes = matches!(message, Message::Ok);
        match message {
            Message::Help => {}
            Message::Fixed(fixed) => draft.fixed = fixed,
            Message::Month(month) => draft.month = month,
            Message::Ground(ground) => draft.ground = ground,
            Message::Typed(field, text) => draft.typed[field as usize] = text,
            Message::Cancel => self.review.page = None,
            Message::Apply | Message::Ok => match self.apply_sun() {
                Err(problem) => self.review.sun.problem = Some(problem),
                Ok(()) if closes => self.review.page = None,
                Ok(()) => {}
            },
        }
    }

    fn apply_sun(&mut self) -> Result<(), String> {
        let draft = &self.review.sun;
        let sun = draft.settings()?;
        let mut place = self.doc.energy();
        place.latitude = draft.read(Field::Latitude, "a latitude")?;
        place.longitude = draft.read(Field::Longitude, "a longitude")?;
        place.north = draft.read(Field::North, "a direction")?;
        if place == self.doc.energy() && sun == self.doc.sun() {
            return Ok(());
        }
        self.notice = None;
        let moved = place != self.doc.energy();
        self.change("Sun Settings", |t| {
            if moved {
                t.set_energy(place)?;
            }
            t.set_sun(sun)
        });
        self.notice.take().map_or(Ok(()), Err)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Pick<T>(T, String);

impl<T> fmt::Display for Pick<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

pub fn view<'a>(doc: &'a Document, draft: &'a Draft) -> Element<'a, Message> {
    let words = |label: &'a str| text(label).size(TEXT_SIZE);
    let faint = |label: String| text(label).size(TEXT_SIZE).style(text::secondary);
    let typed = |field: Field, name: &'static str, wide: f32| {
        text_input("", &draft.typed[field as usize])
            .id(name)
            .size(TEXT_SIZE)
            .padding([4, 6])
            .width(wide)
            .on_input(move |t| Message::Typed(field, t))
            .on_submit(Message::Apply)
    };
    let months = (1..).zip(MONTHS).map(|(i, name)| Pick(i, name.into()));
    let months: Vec<_> = months.collect();
    let month = months.iter().find(|m| m.0 == draft.month).cloned();
    let month = pick_list(months, month, |m| Message::Month(m.0))
        .text_size(TEXT_SIZE)
        .padding([4, 6])
        .width(120);
    let choice = |label: &'static str, fixed| {
        radio(label, fixed, Some(draft.fixed), Message::Fixed)
            .size(14)
            .text_size(TEXT_SIZE)
    };
    let mut grounds = vec![
        Pick(GroundPlane::Lowest, "The lowest level".to_string()),
        Pick(GroundPlane::Off, "Nothing".into()),
    ];
    let name = |id| doc.name(id).unwrap_or_default().to_string();
    let levels = doc.levels().into_iter();
    grounds.extend(levels.map(|id| Pick(GroundPlane::Level(id), name(id))));
    let ground = grounds.iter().find(|g| g.0 == draft.ground).cloned();
    let ground = ground.or(Some(grounds[0].clone()));
    let ground = pick_list(grounds, ground, |g| Message::Ground(g.0))
        .text_size(TEXT_SIZE)
        .padding([4, 6])
        .width(180);

    let sun = doc.sun_position();
    let place = doc.energy();
    let round = |v: f64| format!("{:.0}°", v.rem_euclid(360.0));
    let height = match sun.altitude {
        h if h > 0.0 => format!(
            "{h:.0}° up, {} from true north",
            round(sun.azimuth - place.north)
        ),
        _ => "down".into(),
    };
    let day = match (doc.sun().fixed, doc.daylight()) {
        (Some(_), _) => String::new(),
        (None, Some([rise, set])) => {
            format!(" It rises at {} and sets at {}.", clock(rise), clock(set))
        }
        (None, None) => match sun.altitude > 0.0 {
            true => " It does not set that day.".into(),
            false => " It does not rise that day.".into(),
        },
    };
    let gap = || space().width(14);
    let body = column![
        title("Sun", Some(Message::Cancel), Some(Message::Help)),
        faint(format!("The sun is {height}.{day}")),
        choice("On a date and at a time", false),
        row![
            gap(),
            typed(Field::Day, "Sun Day", 44.0),
            month,
            words("at"),
            typed(Field::Time, "Sun Time", 64.0),
            words("by a clock"),
            typed(Field::Zone, "Sun Zone", 50.0),
            words("hours ahead of UTC"),
        ]
        .spacing(8)
        .align_y(Center),
        choice("Always in one place", true),
        row![
            gap(),
            typed(Field::Azimuth, "Sun Azimuth", 60.0),
            words("° clockwise from up the plan, and"),
            typed(Field::Altitude, "Sun Altitude", 60.0),
            words("° above the horizon"),
        ]
        .spacing(8)
        .align_y(Center),
        iced::widget::rule::horizontal(1),
        row![
            words("Latitude"),
            typed(Field::Latitude, "Sun Latitude", 70.0),
            words("Longitude"),
            typed(Field::Longitude, "Sun Longitude", 70.0),
            words("True north"),
            typed(Field::North, "Sun North", 60.0),
            words("° clockwise from up"),
        ]
        .spacing(8)
        .align_y(Center),
        faint("Degrees north and east. The energy model uses the same place.".into()),
        row![words("Shadows fall on the building and on"), ground]
            .spacing(8)
            .align_y(Center),
    ]
    .push(
        draft
            .problem
            .as_ref()
            .map(|p| text(p).size(TEXT_SIZE).style(text::danger)),
    )
    .push(space().height(Fill))
    .push(
        row![
            space().width(Fill),
            cancel("Cancel", Message::Cancel),
            cancel("Apply", Message::Apply),
            main("OK", Some(Message::Ok)),
        ]
        .spacing(8),
    );
    body.spacing(11).into()
}

/// What can be done about the lock, under the 3D view.
pub fn locks<'a>(upright: &Upright) -> Element<'a, crate::app::Message> {
    let mut choices = vec![Lock::Save];
    if upright.saved.is_some() {
        choices.push(Lock::Restore);
    }
    if upright.locked {
        choices.push(Lock::Off);
    }
    let now = if upright.locked {
        "Locked"
    } else {
        "Not locked"
    };
    pick_list(choices, None::<Lock>, |lock| {
        crate::app::Message::InView(Panel::View, crate::app::Command::Lock(lock))
    })
    .placeholder(now)
    .text_size(11)
    .padding([1, 6])
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_type_them() {
        assert_eq!(read_clock("14:30"), Some(870));
        assert_eq!(read_clock(" 9.05 "), Some(545));
        assert_eq!(read_clock("7"), Some(420));
        for wrong in ["24:00", "9:60", "noon", ""] {
            assert_eq!(read_clock(wrong), None, "{wrong}");
        }
        assert_eq!(clock(545), "09:05");
    }
}
