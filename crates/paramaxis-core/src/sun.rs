//! Where the sun is, for shadows and its path over the day.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::{Document, ElementId, Error, Result, Transaction};

/// What shadows fall on besides the building.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GroundPlane {
    /// Level ground at the lowest level.
    #[default]
    Lowest,
    /// The lowest, too, if this one has gone.
    Level(ElementId),
    Off,
}

/// Which sun all views are lit by. Where the project is comes from
/// [`crate::EnergySettings`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SunSettings {
    /// Any year if not given, which goes by one with no 29 February.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    pub month: u32,
    pub day: u32,
    /// Since midnight, by the clock.
    pub minutes: u32,
    /// Hours that the clock is ahead of UTC, without summer time.
    pub zone: f64,
    /// When clocks go an hour further ahead, and when they go back: month
    /// and day of each. South of the equator they go back first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summer: Option<[[u32; 2]; 2]>,
    /// Degrees clockwise from up the plan, and above the horizon, instead of
    /// where it would be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<[f64; 2]>,
    #[serde(default)]
    pub ground: GroundPlane,
    /// Other times to go through one after another, from the same date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study: Option<SunStudy>,
}

/// How far apart the pictures of a study are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StudyStep {
    Minutes(u32),
    /// So many days, at one time.
    Days(u32),
    /// On the same day of each month, or its last if it is shorter.
    Months,
}

/// How shadows move over a day, or several.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SunStudy {
    /// Month and day of the last of several days, which may be in the next year.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<[u32; 2]>,
    /// When each day starts and ends, in minutes since midnight. Steps of whole
    /// days are all at the first.
    pub from: u32,
    pub to: u32,
    /// From sunrise to sunset instead.
    #[serde(default, skip_serializing_if = "crate::upright::is_off")]
    pub daylight: bool,
    pub step: StudyStep,
}

impl Default for SunStudy {
    fn default() -> Self {
        Self {
            until: None,
            from: 9 * 60,
            to: 17 * 60,
            daylight: false,
            step: StudyStep::Minutes(15),
        }
    }
}

/// When a picture of a study is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SunMoment {
    pub year: Option<i32>,
    pub month: u32,
    pub day: u32,
    pub minutes: u32,
}

/// Settings kept under a name, to go back to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SunPreset {
    pub name: String,
    pub sun: SunSettings,
}

/// What is wrong with a list of those, if anything.
pub(crate) fn problem_of(presets: &[SunPreset]) -> Option<&'static str> {
    let mut names: Vec<_> = presets.iter().map(|p| p.name.trim()).collect();
    names.sort_unstable();
    if names.first().is_some_and(|n| n.is_empty()) {
        return Some("saved sun settings need a name");
    }
    if names.windows(2).any(|w| w[0] == w[1]) {
        return Some("two saved sun settings have the same name");
    }
    presets.iter().find_map(|p| p.sun.problem())
}

impl Default for SunSettings {
    /// A summer afternoon, when shadows are easy to read.
    fn default() -> Self {
        Self {
            year: None,
            month: 6,
            day: 21,
            minutes: 15 * 60,
            zone: 0.0,
            summer: Some(SUMMER),
            fixed: None,
            ground: GroundPlane::Lowest,
            study: None,
        }
    }
}

/// A direction in the sky.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunPosition {
    /// Degrees clockwise from up the plan.
    pub azimuth: f64,
    /// Degrees above the horizon.
    pub altitude: f64,
}

impl SunPosition {
    /// Towards the sun, of unit length: along the plan, up it, and up.
    pub fn direction(&self) -> [f64; 3] {
        let (a, h) = (self.azimuth.to_radians(), self.altitude.to_radians());
        [a.sin() * h.cos(), a.cos() * h.cos(), h.sin()]
    }
}

const DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// How many days a month has, in a year if it is given.
fn days_in(month: u32, year: Option<i32>) -> u32 {
    let leap = year.is_some_and(is_leap) && month == 2;
    DAYS[month as usize - 1] + u32::from(leap)
}

fn year_length(year: Option<i32>) -> u32 {
    365 + u32::from(year.is_some_and(is_leap))
}

/// A day of the year. In any year, 29 February is one too, but studies and
/// the sun go by a year that has no such day, so it is taken as 1 March.
fn is_date(month: u32, day: u32, year: Option<i32>) -> bool {
    if year.is_none() && [month, day] == [2, 29] {
        return true;
    }
    (1..=12).contains(&month) && (1..=days_in(month, year)).contains(&day)
}

/// The day of the week, from 0 on Sunday.
fn weekday(year: i32, month: u32, day: u32) -> u32 {
    // Sakamoto's way.
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let d = y + y / 4 - y / 100 + y / 400 + T[month as usize - 1] + day as i32;
    d.rem_euclid(7) as u32
}

/// The date of the last Sunday of a month.
fn last_sunday(year: i32, month: u32) -> [u32; 2] {
    let last = days_in(month, Some(year));
    [month, last - weekday(year, month, last)]
}

/// When clocks go forward and back in Europe, near enough: the last Sundays
/// of March and October fall from the 25th to the 31st.
pub const SUMMER: [[u32; 2]; 2] = [[3, 30], [10, 26]];

/// Days since the year began.
fn day_of_year(month: u32, day: u32, year: Option<i32>) -> u32 {
    (1..month).map(|m| days_in(m, year)).sum::<u32>() + day - 1
}

/// The year, month and day, so many days after the start of a year.
fn date_of(days: u32, year: Option<i32>) -> (Option<i32>, [u32; 2]) {
    let (mut left, mut year) = (days, year);
    while left >= year_length(year) {
        left -= year_length(year);
        year = year.map(|y| y + 1);
    }
    for month in 1..=12 {
        let days = days_in(month, year);
        if left < days {
            return (year, [month, left + 1]);
        }
        left -= days;
    }
    (year, [12, 31])
}

impl SunStudy {
    fn problem(&self) -> Option<&'static str> {
        if self
            .until
            .is_some_and(|[month, day]| !is_date(month, day, None))
        {
            return Some("there is no such last date");
        }
        if self.from > self.to || self.to >= 24 * 60 {
            return Some("a study goes from one time to a later one of the same day");
        }
        match self.step {
            StudyStep::Minutes(0) | StudyStep::Days(0) => Some("a study has to get on"),
            _ => None,
        }
    }
}

impl SunSettings {
    /// The same at another time.
    pub fn on(&self, at: SunMoment) -> Self {
        Self {
            year: at.year,
            month: at.month,
            day: at.day,
            minutes: at.minutes,
            study: None,
            ..*self
        }
    }

    /// Dates that its study goes through, with their years if it has one.
    fn study_days(&self, study: &SunStudy) -> Vec<(Option<i32>, [u32; 2])> {
        let year = self.year;
        let first = day_of_year(self.month, self.day, year);
        let last = study.until.map_or(Some(first), |[m, d]| {
            // In the same year, or the next.
            let same = is_date(m, d, year).then(|| day_of_year(m, d, year));
            match same.filter(|last| *last >= first) {
                Some(last) => Some(last),
                None => {
                    let next = year.map(|y| y + 1);
                    let after = is_date(m, d, next).then(|| day_of_year(m, d, next));
                    after.map(|d| d + year_length(year))
                }
            }
        });
        let Some(last) = last else {
            return vec![];
        };
        let date = |days| date_of(days, year);
        match study.step {
            StudyStep::Minutes(_) => (first..=last).map(date).collect(),
            StudyStep::Days(n) => (first..=last).step_by(n as usize).map(date).collect(),
            StudyStep::Months => {
                let months = (0..=12).map(|i| {
                    let month = (self.month - 1 + i) % 12 + 1;
                    let later = ((self.month - 1 + i) / 12) as i32;
                    let that = year.map(|y| y + later);
                    let day = self.day.min(days_in(month, that));
                    let at = day_of_year(month, day, that)
                        + if later > 0 { year_length(year) } else { 0 };
                    ((that, [month, day]), at)
                });
                let months = months.filter(|(_, at)| *at <= last);
                months.map(|(date, _)| date).collect()
            }
        }
    }

    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        if self.year.is_some_and(|y| !(1..=9999).contains(&y)) {
            return Some("the year is from 1 to 9999");
        }
        if !is_date(self.month, self.day, self.year) {
            return Some("there is no such date");
        }
        if self.minutes >= 24 * 60 {
            return Some("the time is from 00:00 to 23:59");
        }
        if !(-12.0..=14.0).contains(&self.zone) {
            return Some("clocks are at most 12 hours behind UTC and 14 ahead");
        }
        if let Some([on, off]) = self.summer
            && (!is_date(on[0], on[1], None) || !is_date(off[0], off[1], None) || on == off)
        {
            return Some("summer time starts and ends on two different dates");
        }
        if let Some([azimuth, altitude]) = self.fixed
            && !(azimuth.abs() <= 360.0 && (0.0..=90.0).contains(&altitude))
        {
            return Some("the sun is from 0° to 90° up, and at most 360° round");
        }
        if self.fixed.is_some() && self.study.is_some() {
            return Some("a sun that stays in one place has no study");
        }
        self.study.and_then(|s| s.problem())
    }

    /// Hours that the clock is ahead of UTC on its date, with any summer time.
    pub fn ahead(&self) -> f64 {
        let Some([on, off]) = self.summer else {
            return self.zone;
        };
        // The usual dates stand for the last Sundays, which a year can find.
        let [on, off] = match self.year {
            Some(year) if [on, off] == SUMMER => [last_sunday(year, 3), last_sunday(year, 10)],
            _ => [on, off],
        };
        let year = self.year;
        let day = |[m, d]: [u32; 2]| match is_date(m, d, year) {
            true => day_of_year(m, d, year),
            // 29 February in a year without one.
            false => day_of_year(3, 1, year),
        };
        let [today, on, off] = [[self.month, self.day], on, off].map(day);
        let summer = match on < off {
            true => (on..off).contains(&today),
            false => today >= on || today < off,
        };
        self.zone + f64::from(u8::from(summer))
    }

    /// Where the sun is at a time on the day, by the clock. From the usual short
    /// series, within a degree, and as it looks through the air.
    fn at(&self, minutes: f64, [latitude, longitude, north]: [f64; 3]) -> SunPosition {
        let days = f64::from(day_of_year(self.month, self.day, self.year))
            + (minutes / 60.0 - self.ahead() - 12.0) / 24.0;
        let g = TAU * days / f64::from(year_length(self.year));
        // How far sundials are ahead of clocks, in minutes.
        let ahead = 229.18
            * (0.000_075 + 0.001_868 * g.cos()
                - 0.032_077 * g.sin()
                - 0.014_615 * (2.0 * g).cos()
                - 0.040_849 * (2.0 * g).sin());
        let tilt = 0.006_918 - 0.399_912 * g.cos() + 0.070_257 * g.sin()
            - 0.006_758 * (2.0 * g).cos()
            + 0.000_907 * (2.0 * g).sin()
            - 0.002_697 * (3.0 * g).cos()
            + 0.001_48 * (3.0 * g).sin();
        let solar = minutes + ahead + 4.0 * longitude - 60.0 * self.ahead();
        let hour = (solar / 4.0 - 180.0).to_radians();
        let latitude = latitude.to_radians();
        let up = latitude.sin() * tilt.sin() + latitude.cos() * tilt.cos() * hour.cos();
        let east = -tilt.cos() * hour.sin();
        let northward = tilt.sin() * latitude.cos() - tilt.cos() * latitude.sin() * hour.cos();
        SunPosition {
            azimuth: (east.atan2(northward).to_degrees() + north).rem_euclid(360.0),
            altitude: lifted(up.clamp(-1.0, 1.0).asin().to_degrees()),
        }
    }
}

/// How high the sun looks, from how high it is: the air bends its light down
/// to us, by about half a degree at the horizon, after Saemundsson.
fn lifted(altitude: f64) -> f64 {
    if altitude < -2.0 {
        return altitude;
    }
    let minutes = 1.02 / (altitude + 10.3 / (altitude + 5.11)).to_radians().tan();
    altitude + minutes / 60.0
}

impl Document {
    pub fn sun(&self) -> SunSettings {
        self.project().sun.unwrap_or_default()
    }

    /// Latitude, longitude, and how far true north is clockwise from up the plan.
    fn place(&self) -> [f64; 3] {
        let energy = self.energy();
        [energy.latitude, energy.longitude, energy.north]
    }

    pub fn sun_position(&self) -> SunPosition {
        self.position_of(&self.sun())
    }

    pub fn position_of(&self, sun: &SunSettings) -> SunPosition {
        match sun.fixed {
            Some([azimuth, altitude]) => SunPosition { azimuth, altitude },
            None => sun.at(f64::from(sun.minutes), self.place()),
        }
    }

    /// Where the sun goes while it is up that day, every ten minutes. Empty
    /// where it does not rise.
    pub fn sun_path(&self) -> Vec<SunPosition> {
        self.path_of(&self.sun())
    }

    pub fn path_of(&self, sun: &SunSettings) -> Vec<SunPosition> {
        let place = self.place();
        let all = (0..=144).map(|i| sun.at(f64::from(i) * 10.0, place));
        all.filter(|p| p.altitude >= 0.0).collect()
    }

    /// When the sun rises and sets that day, in minutes since midnight. `None`
    /// where it does neither.
    pub fn daylight(&self) -> Option<[u32; 2]> {
        self.daylight_of(&self.sun())
    }

    fn daylight_of(&self, sun: &SunSettings) -> Option<[u32; 2]> {
        let place = self.place();
        let is_up = |m: u32| sun.at(f64::from(m), place).altitude >= 0.0;
        let changes = |to: bool| (1..1440).find(|m| is_up(*m) == to && is_up(m - 1) != to);
        Some([changes(true)?, changes(false)?])
    }

    /// When each picture of a study is taken. Empty without one, and where the
    /// sun never comes up.
    pub fn study_of(&self, sun: &SunSettings) -> Vec<SunMoment> {
        let Some(study) = sun.study.filter(|_| sun.problem().is_none()) else {
            return vec![];
        };
        let mut all = vec![];
        for (year, [month, day]) in sun.study_days(&study) {
            let at = |minutes| SunMoment {
                year,
                month,
                day,
                minutes,
            };
            let StudyStep::Minutes(step) = study.step else {
                all.push(at(study.from));
                continue;
            };
            let [from, to] = if !study.daylight {
                [study.from, study.to]
            } else {
                let noon = sun.on(at(12 * 60));
                match self.daylight_of(&noon) {
                    Some([rise, set]) if rise < set => [rise, set],
                    _ if self.position_of(&noon).altitude > 0.0 => [0, 24 * 60 - 1],
                    _ => continue,
                }
            };
            all.extend((from..=to).step_by(step as usize).map(at));
        }
        all
    }

    pub fn sun_presets(&self) -> Vec<SunPreset> {
        self.project().suns
    }

    fn has_land(&self) -> bool {
        let mut all = self.instances();
        all.any(|(id, _)| self.category(id) == Ok(crate::Category::Topography))
    }

    /// Elevation of the ground that shadows fall on, if there is any.
    pub fn shadow_ground(&self) -> Option<f64> {
        let lowest = || {
            let levels = self.levels().into_iter();
            let heights = levels.filter_map(|id| self.elevation(id).ok());
            heights.min_by(f64::total_cmp)
        };
        match self.sun().ground {
            GroundPlane::Off => None,
            // Land of its own takes them, and once is enough.
            GroundPlane::Lowest if self.has_land() => None,
            GroundPlane::Lowest => lowest(),
            GroundPlane::Level(id) => match self.level(id) {
                Ok(_) => self.elevation(id).ok(),
                Err(_) => lowest(),
            },
        }
    }
}

/// Pictures in a study.
const MOST: usize = 5000;

impl Transaction<'_> {
    pub fn set_sun(&mut self, sun: SunSettings) -> Result<()> {
        if let Some(problem) = sun.problem() {
            return Err(Error::InvalidValue(problem.into()));
        }
        if sun.study.is_some() {
            let no = |why: &str| Err(Error::InvalidValue(why.into()));
            match self.study_of(&sun).len() {
                0 => return no("the sun is not up at any time in that study"),
                n if n > MOST => return no("that study has over 5000 pictures: use longer steps"),
                _ => {}
            }
        }
        let mut project = self.project();
        project.sun = Some(sun);
        self.set_project(project)
    }

    pub fn set_sun_presets(&mut self, presets: Vec<SunPreset>) -> Result<()> {
        let mut project = self.project();
        project.suns = presets;
        self.set_project(project)
    }
}

#[cfg(test)]
mod tests {
    use super::lifted;

    #[test]
    fn the_air_lifts_the_sun_most_at_the_horizon() {
        // About 29 minutes of arc at the horizon, and next to none overhead.
        assert!((lifted(0.0) - 0.48).abs() < 0.02, "{}", lifted(0.0));
        assert!((lifted(45.0) - 45.0 - 1.0 / 60.0).abs() < 0.002);
        assert!((lifted(90.0) - 90.0).abs() < 0.001);
        assert_eq!(lifted(-30.0), -30.0);
        // Always the higher the higher it is.
        let steps: Vec<_> = (-20..=900).map(|i| lifted(f64::from(i) / 10.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] > w[0]));
    }
}
