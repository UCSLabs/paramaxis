//! The sun that casts shadows: its settings, its path drawn in the 3D view,
//! and locking which way that view looks.

use std::fmt;
use std::sync::Arc;

use glam::Vec3;
use iced::widget::{checkbox, column, pick_list, radio, row, space, text, text_input};
use iced::{Center, Element, Fill};
use paramaxis_core::{
    Document, ElementId, GroundPlane, Orientation, Side, StudyStep, SunPosition, SunPreset,
    SunSettings, SunStudy, Upright, VisualStyle,
};
use paramaxis_view::{Camera, Scene, Sunlight};

use crate::app::App;
use crate::dialog::{action, cancel, main, title};
use crate::dock::Panel;
use crate::viewport::View;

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

pub fn month_name(month: u32) -> &'static str {
    MONTHS[(month.clamp(1, 12) - 1) as usize]
}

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
    From,
    To,
    UntilDay,
    /// Days that summer time starts and ends on.
    SummerOn,
    SummerOff,
    /// Empty for any year.
    Year,
}

const FIELDS: usize = 14;

/// What kind of sun it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Still,
    Day,
    Days,
    Fixed,
}

impl Mode {
    /// How far apart the pictures of a study can be.
    fn steps(self) -> Vec<Pick<StudyStep>> {
        use StudyStep::{Days, Minutes, Months};
        let all = [
            (Minutes(5), "5 minutes"),
            (Minutes(10), "10 minutes"),
            (Minutes(15), "15 minutes"),
            (Minutes(30), "30 minutes"),
            (Minutes(60), "hour"),
            (Days(1), "day"),
            (Days(7), "week"),
            (Months, "month"),
        ];
        let fits = |step: &StudyStep| self == Self::Days || matches!(step, Minutes(_));
        let all = all.into_iter().filter(|(step, _)| fits(step));
        all.map(|(step, name)| Pick(step, name.into())).collect()
    }
}

/// The dialog, as far as it has been filled in.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    mode: Mode,
    month: u32,
    until_month: u32,
    daylight: bool,
    /// Whether there is summer time, and the months it starts and ends in.
    summer: bool,
    summer_months: [u32; 2],
    step: Option<StudyStep>,
    /// Saved settings that were chosen last, and the name to save some under.
    preset: Option<usize>,
    name: String,
    ground: GroundPlane,
    typed: [String; FIELDS],
    problem: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Help,
    Mode(Mode),
    Month(u32),
    UntilMonth(u32),
    Daylight(bool),
    Summer(bool),
    SummerOn(u32),
    SummerOff(u32),
    Step(StudyStep),
    Preset(usize),
    Name(String),
    SavePreset,
    RenamePreset,
    DeletePreset,
    Ground(GroundPlane),
    Typed(Field, String),
    Apply,
    Ok,
    Cancel,
}

/// What can be done about which way the 3D view looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    /// Remembers where it looks from, without locking it.
    Keep,
    Save,
    Restore,
    Off,
}

impl fmt::Display for Lock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Keep => "Save where it looks",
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

pub fn clock(minutes: u32) -> String {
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
        let mut draft = Self::of(doc, doc.sun());
        let now = doc.sun();
        let presets = doc.sun_presets();
        draft.preset = presets.iter().position(|p| p.sun == now);
        draft.name = draft
            .preset
            .map_or_else(String::new, |i| presets[i].name.clone());
        draft
    }

    /// As it is for some other sun.
    fn of(doc: &Document, sun: SunSettings) -> Self {
        let place = doc.energy();
        let position = doc.position_of(&sun);
        let study = sun.study.unwrap_or_default();
        // The first day, until something else is said.
        let [until_month, until_day] = study.until.unwrap_or([sun.month, sun.day]);
        let [on, off] = sun.summer.unwrap_or(paramaxis_core::SUMMER);
        let [azimuth, altitude] = sun
            .fixed
            .unwrap_or([position.azimuth, position.altitude.max(0.0)]);
        Self {
            mode: match (sun.fixed, sun.study) {
                (Some(_), _) => Mode::Fixed,
                (None, None) => Mode::Still,
                (None, Some(study)) if study.until.is_some() => Mode::Days,
                (None, Some(_)) => Mode::Day,
            },
            month: sun.month,
            until_month,
            daylight: study.daylight,
            summer: sun.summer.is_some(),
            summer_months: [on[0], off[0]],
            step: Some(study.step),
            preset: None,
            name: String::new(),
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
                clock(study.from),
                clock(study.to),
                until_day.to_string(),
                on[1].to_string(),
                off[1].to_string(),
                sun.year.map(|y| y.to_string()).unwrap_or_default(),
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

    fn time(&self, field: Field) -> Result<u32, String> {
        let typed = &self.typed[field as usize];
        read_clock(typed).ok_or_else(|| format!("{typed:?} is not a time, such as 14:30"))
    }

    fn day(&self, field: Field) -> Result<u32, String> {
        let typed = self.typed[field as usize].trim();
        typed.parse().map_err(|_| format!("{typed:?} is not a day"))
    }

    fn study(&self) -> Result<Option<SunStudy>, String> {
        let until = match self.mode {
            Mode::Still | Mode::Fixed => return Ok(None),
            Mode::Day => None,
            Mode::Days => Some([self.until_month, self.day(Field::UntilDay)?]),
        };
        let steps = self.mode.steps();
        let step = self.step.filter(|s| steps.iter().any(|p| p.0 == *s));
        Ok(Some(SunStudy {
            until,
            from: self.time(Field::From)?,
            to: self.time(Field::To)?,
            daylight: self.daylight,
            step: step.unwrap_or(StudyStep::Minutes(15)),
        }))
    }

    fn settings(&self) -> Result<SunSettings, String> {
        let year = self.typed[Field::Year as usize].trim();
        let year = match year.is_empty() {
            true => None,
            false => Some(
                year.parse()
                    .map_err(|_| format!("{year:?} is not a year"))?,
            ),
        };
        let sun = SunSettings {
            year,
            month: self.month,
            day: self.day(Field::Day)?,
            minutes: self.time(Field::Time)?,
            zone: self.read(Field::Zone, "hours ahead of UTC")?,
            summer: match self.summer {
                true => Some([
                    [self.summer_months[0], self.day(Field::SummerOn)?],
                    [self.summer_months[1], self.day(Field::SummerOff)?],
                ]),
                false => None,
            },
            fixed: match self.mode {
                Mode::Fixed => Some([
                    self.read(Field::Azimuth, "a direction")?,
                    self.read(Field::Altitude, "a height")?,
                ]),
                _ => None,
            },
            ground: self.ground,
            study: self.study()?,
        };
        match sun.problem() {
            Some(problem) => Err(problem.into()),
            None => Ok(sun),
        }
    }
}

/// What shines from a place in the sky, where there is no ground.
pub fn light_from(position: SunPosition) -> Sunlight {
    Sunlight {
        direction: Vec3::from_array(position.direction().map(|v| v as f32)),
        ground: None,
    }
}

/// The sun a view is lit by, if it shows shadows.
pub fn light_of(
    doc: &Document,
    sun: &SunSettings,
    upright: &Upright,
    scene: Option<&Scene>,
) -> Option<Sunlight> {
    let ground = |scene: &Scene| {
        let height = doc.shadow_ground()?;
        let at = paramaxis_core::Point2::new(0.0, 0.0);
        Some(scene.locate(at, height).z)
    };
    upright.shadows.then(|| Sunlight {
        ground: scene.and_then(ground),
        ..light_from(doc.position_of(sun))
    })
}

/// The horizon with a pointer to true north, where the sun goes that day, and
/// where it is.
fn sky(doc: &Document, sun: &SunSettings, scene: &Scene) -> Vec<[f32; 3]> {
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
    if sun.fixed.is_none() {
        let path: Vec<_> = doc.path_of(sun);
        // Where it is up all day bar the middle of the night, that is two parts.
        for part in path.chunk_by(|a, b| (a.azimuth - b.azimuth).abs() < 60.0 || a.altitude > 1.0) {
            let points = part.iter().map(|p| towards(p.azimuth, p.altitude, 1.0));
            draw(&points.collect::<Vec<_>>());
        }
    }
    let sun = doc.position_of(sun);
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
    pub fn light(&self, upright: &Upright, view: &mut View) {
        let sun = self.sun_now();
        view.sun = light_of(&self.doc, &sun, upright, Some(&view.scene));
        let lines = match upright.sun_path {
            true => sky(&self.doc, &sun, &view.scene),
            false => vec![],
        };
        if *view.sky != lines {
            view.sky = Arc::new(lines);
        }
    }

    pub fn toggle_shadows(&mut self) {
        let Some(panel) = self.active_view() else {
            return;
        };
        let Some(side) = self.side_of(panel) else {
            if let Panel::Plan(view) = panel {
                self.toggle_plan_shadows(view);
            }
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

    fn toggle_plan_shadows(&mut self, view: ElementId) {
        if self.doc.view_kind(view).is_ok_and(|k| k.is_ceiling()) {
            self.notice = Some("Ceiling plans look up, where there are no shadows.".into());
            return;
        }
        let Ok(mut settings) = self.doc.view_settings(view).map(|s| s.into_owned()) else {
            return;
        };
        settings.shadows = !settings.shadows;
        let on = settings.shadows;
        self.notice = None;
        self.change("Shadows", |t| t.set_view_settings(view, settings));
        if on && self.notice.is_none() && self.doc.sun_position().altitude <= 0.0 {
            self.notice = Some("The sun is down at the time set for it.".into());
        }
    }

    /// Works out the shadows of the plans that want them and have none yet.
    pub fn cast_shadows(&mut self) {
        let sun = self.sun_now();
        for (view, plan) in &mut self.plans {
            let wants = self.doc.view_settings(*view).is_ok_and(|s| s.shadows);
            if !wants || plan.cast.is_some() {
                continue;
            }
            let model = crate::app::model_in(&self.doc, &self.model, &self.moments, *view);
            let is_finished = std::ptr::eq(model, &self.model);
            let whole = is_finished.then_some(&*self.scene);
            plan.cast = crate::plan_shadows::Cast::new(&self.doc, &sun, model, whole, plan);
        }
    }

    pub fn toggle_sun_path(&mut self) {
        let mut upright = self.doc.upright(self.shown_3d());
        upright.sun_path = !upright.sun_path;
        self.change("Sun Path", |t| t.set_upright(upright));
    }

    /// The 3D view as it was saved, if it was.
    fn saved_camera(&self) -> Option<Camera> {
        let saved = self.doc.upright(self.shown_3d()).saved?;
        Some(crate::walk::camera_at(&self.view.scene, &saved))
    }

    /// Where the 3D view being worked in looks from now.
    pub fn orientation(&self) -> Orientation {
        self.orientation_of(self.saved_view, &self.view)
    }

    /// Which of the 3D views is open, or `None` for the usual one.
    pub fn shown_3d(&self) -> Option<Side> {
        self.saved_view.map(Side::Model)
    }

    pub fn lock_view(&mut self, lock: Lock) {
        let mut upright = self.doc.upright(self.shown_3d());
        if lock != Lock::Keep {
            upright.locked = lock != Lock::Off;
        }
        if matches!(lock, Lock::Save | Lock::Keep) {
            upright.saved = Some(self.orientation());
        }
        let what = match lock {
            Lock::Keep => "Save 3D View",
            _ => "Lock 3D View",
        };
        self.change(what, |t| t.set_upright(upright));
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
        self.view.camera = crate::views_3d::fitted(&self.view);
    }

    pub fn update_sun(&mut self, message: Message) {
        let draft = &mut self.review.sun;
        draft.problem = None;
        let closes = matches!(message, Message::Ok);
        match message {
            Message::Help => {}
            Message::Mode(mode) => draft.mode = mode,
            Message::Month(month) => draft.month = month,
            Message::UntilMonth(month) => draft.until_month = month,
            Message::Daylight(daylight) => draft.daylight = daylight,
            Message::Summer(summer) => draft.summer = summer,
            Message::SummerOn(month) => draft.summer_months[0] = month,
            Message::SummerOff(month) => draft.summer_months[1] = month,
            Message::Step(step) => draft.step = Some(step),
            Message::Name(name) => draft.name = name,
            Message::Preset(i) => {
                if let Some(preset) = self.doc.sun_presets().into_iter().nth(i) {
                    *draft = Draft {
                        preset: Some(i),
                        name: preset.name,
                        ..Draft::of(&self.doc, preset.sun)
                    };
                }
            }
            Message::SavePreset | Message::RenamePreset | Message::DeletePreset => {
                if let Err(problem) = self.change_presets(&message) {
                    self.review.sun.problem = Some(problem);
                }
            }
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

    /// Saves what is in the dialog under its name, or calls what was chosen that,
    /// or takes it away.
    fn change_presets(&mut self, message: &Message) -> Result<(), String> {
        let draft = &self.review.sun;
        let (name, chosen) = (draft.name.trim().to_string(), draft.preset);
        let mut all = self.doc.sun_presets();
        let chosen = chosen.filter(|i| *i < all.len());
        let (what, now) = match (message, chosen) {
            (Message::SavePreset, _) => {
                let sun = draft.settings()?;
                let preset = SunPreset {
                    name: name.clone(),
                    sun,
                };
                let same = all.iter().position(|p| p.name.trim() == name);
                match same {
                    Some(i) => all[i] = preset,
                    None => all.push(preset),
                }
                ("Save Sun Settings", Some(same.unwrap_or(all.len() - 1)))
            }
            (_, None) => return Err("Choose some saved settings first.".into()),
            (Message::RenamePreset, Some(i)) => {
                all[i].name = name;
                ("Rename Sun Settings", chosen)
            }
            (_, Some(i)) => {
                all.remove(i);
                ("Delete Sun Settings", None)
            }
        };
        self.notice = None;
        self.change(what, |t| t.set_sun_presets(all));
        self.notice.take().map_or(Ok(()), Err)?;
        self.review.sun.preset = now;
        Ok(())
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
    let month_of = |chosen: u32, then: fn(u32) -> Message| {
        let shown = months.iter().find(|m| m.0 == chosen).cloned();
        pick_list(months.clone(), shown, move |m: Pick<u32>| then(m.0))
            .text_size(TEXT_SIZE)
            .padding([4, 6])
            .width(120)
    };
    let choice = |label: &'static str, mode| {
        radio(label, mode, Some(draft.mode), Message::Mode)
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
    let line = |fields: iced::widget::Row<'a, Message>| fields.spacing(8).align_y(Center);
    let zone = || {
        row![
            typed(Field::Zone, "Sun Zone", 50.0),
            words("hours ahead of UTC, and"),
        ]
        .spacing(8)
        .align_y(Center)
    };
    let date = || {
        row![
            typed(Field::Day, "Sun Day", 44.0),
            month_of(draft.month, Message::Month),
            typed(Field::Year, "Sun Year", 56.0),
        ]
        .spacing(8)
        .align_y(Center)
    };
    let is_study = matches!(draft.mode, Mode::Day | Mode::Days);
    // In steps of whole days, there is one time in each.
    let is_daily = draft.mode == Mode::Days
        && matches!(draft.step, Some(StudyStep::Days(_) | StudyStep::Months));
    let when = match draft.mode {
        Mode::Still => line(row![
            words("On"),
            date(),
            words("at"),
            typed(Field::Time, "Sun Time", 64.0),
            words("by a clock"),
            zone(),
        ]),
        Mode::Fixed => line(row![
            typed(Field::Azimuth, "Sun Azimuth", 60.0),
            words("° clockwise from up the plan, and"),
            typed(Field::Altitude, "Sun Altitude", 60.0),
            words("° above the horizon"),
        ]),
        Mode::Day => line(row![words("On"), date(), words("by a clock"), zone()]),
        Mode::Days => line(row![
            words("From"),
            date(),
            words("to"),
            typed(Field::UntilDay, "Sun Last Day", 44.0),
            month_of(draft.until_month, Message::UntilMonth),
        ]),
    };
    let times = is_study.then(|| {
        let from = typed(Field::From, "Sun From", 64.0);
        match (is_daily, draft.daylight) {
            (true, _) => line(row![words("Each at"), from]),
            (false, true) => line(row![]),
            (false, false) => line(row![
                words("Between"),
                from,
                words("and"),
                typed(Field::To, "Sun To", 64.0),
            ]),
        }
        .push((!is_daily).then(|| {
            checkbox(draft.daylight)
                .label("From sunrise to sunset")
                .size(14)
                .text_size(TEXT_SIZE)
                .on_toggle(Message::Daylight)
        }))
        .push((draft.mode == Mode::Days).then(zone))
    });
    let steps = draft.mode.steps();
    let step = steps.iter().find(|s| Some(s.0) == draft.step).cloned();
    let every = is_study.then(|| {
        let list = pick_list(steps, step, |s| Message::Step(s.0))
            .text_size(TEXT_SIZE)
            .padding([4, 6])
            .width(120);
        let count = match draft.settings().map(|sun| doc.study_of(&sun).len()) {
            Ok(0) => "The sun is not up then.".into(),
            Ok(n) => format!("{n} pictures. Play them under a 3D view with shadows."),
            Err(_) => String::new(),
        };
        line(row![words("A picture every"), list, faint(count)])
    });
    let saved = doc.sun_presets().into_iter().enumerate();
    let saved: Vec<_> = saved.map(|(i, p)| Pick(i, p.name)).collect();
    let chosen = draft.preset.and_then(|i| saved.get(i).cloned());
    let is_chosen = chosen.is_some();
    let presets = row![
        pick_list(saved, chosen, |p| Message::Preset(p.0))
            .placeholder("Saved settings")
            .text_size(TEXT_SIZE)
            .padding([4, 6])
            .width(160),
        text_input("Name", &draft.name)
            .id("Sun Preset")
            .size(TEXT_SIZE)
            .padding([4, 6])
            .width(150)
            .on_input(Message::Name)
            .on_submit(Message::SavePreset),
        action("Save", Some(Message::SavePreset)),
        action("Rename", is_chosen.then_some(Message::RenamePreset)),
        action("Delete", is_chosen.then_some(Message::DeletePreset)),
    ]
    .spacing(8)
    .align_y(Center);
    let body = column![
        title("Sun", Some(Message::Cancel), Some(Message::Help)),
        presets,
        faint(format!("The sun is {height}.{day}")),
        row![
            choice("Still", Mode::Still),
            choice("One day", Mode::Day),
            choice("Several days", Mode::Days),
            choice("Always in one place", Mode::Fixed),
        ]
        .spacing(18),
        when,
    ]
    .push(times)
    .push((draft.mode != Mode::Fixed).then(|| {
        let summer = checkbox(draft.summer)
            .label("an hour more in summer time")
            .size(14)
            .text_size(TEXT_SIZE)
            .on_toggle(Message::Summer);
        line(row![summer]).push(draft.summer.then(|| {
            row![
                words("from"),
                typed(Field::SummerOn, "Sun Summer On", 44.0),
                month_of(draft.summer_months[0], Message::SummerOn),
                words("to"),
                typed(Field::SummerOff, "Sun Summer Off", 44.0),
                month_of(draft.summer_months[1], Message::SummerOff),
            ]
            .spacing(8)
            .align_y(Center)
        }))
    }))
    .push(every)
    .push(
        column![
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
        .spacing(11),
    )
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
pub fn locks<'a>(panel: Panel, upright: &Upright) -> Element<'a, crate::app::Message> {
    let mut choices = vec![Lock::Keep, Lock::Save];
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
    pick_list(choices, None::<Lock>, move |lock| {
        crate::app::Message::InView(panel, crate::app::Command::Lock(lock))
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
