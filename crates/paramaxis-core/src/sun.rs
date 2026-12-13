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
    pub month: u32,
    pub day: u32,
    /// Since midnight, by the clock.
    pub minutes: u32,
    /// Hours that the clock is ahead of UTC, with any summer time.
    pub zone: f64,
    /// Degrees clockwise from up the plan, and above the horizon, instead of
    /// where it would be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<[f64; 2]>,
    #[serde(default)]
    pub ground: GroundPlane,
}

impl Default for SunSettings {
    /// A summer afternoon, when shadows are easy to read.
    fn default() -> Self {
        Self {
            month: 6,
            day: 21,
            minutes: 15 * 60,
            zone: 1.0,
            fixed: None,
            ground: GroundPlane::Lowest,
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

impl SunSettings {
    /// What is wrong with it, if anything.
    pub fn problem(&self) -> Option<&'static str> {
        let days = (self.month.checked_sub(1)).and_then(|m| DAYS.get(m as usize));
        if !days.is_some_and(|days| (1..=*days).contains(&self.day)) {
            return Some("there is no such date");
        }
        if self.minutes >= 24 * 60 {
            return Some("the time is from 00:00 to 23:59");
        }
        if !(-12.0..=14.0).contains(&self.zone) {
            return Some("clocks are at most 12 hours behind UTC and 14 ahead");
        }
        if let Some([azimuth, altitude]) = self.fixed
            && !(azimuth.abs() <= 360.0 && (0.0..=90.0).contains(&altitude))
        {
            return Some("the sun is from 0° to 90° up, and at most 360° round");
        }
        None
    }

    /// Where the sun is at a time on the day, by the clock. From the usual short
    /// series, within a degree, and without refraction.
    fn at(&self, minutes: f64, [latitude, longitude, north]: [f64; 3]) -> SunPosition {
        let before: u32 = DAYS[..self.month as usize - 1].iter().sum();
        let days = f64::from(before + self.day - 1) + (minutes / 60.0 - self.zone - 12.0) / 24.0;
        let g = TAU * days / 365.0;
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
        let solar = minutes + ahead + 4.0 * longitude - 60.0 * self.zone;
        let hour = (solar / 4.0 - 180.0).to_radians();
        let latitude = latitude.to_radians();
        let up = latitude.sin() * tilt.sin() + latitude.cos() * tilt.cos() * hour.cos();
        let east = -tilt.cos() * hour.sin();
        let northward = tilt.sin() * latitude.cos() - tilt.cos() * latitude.sin() * hour.cos();
        SunPosition {
            azimuth: (east.atan2(northward).to_degrees() + north).rem_euclid(360.0),
            altitude: up.clamp(-1.0, 1.0).asin().to_degrees(),
        }
    }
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
        let sun = self.sun();
        match sun.fixed {
            Some([azimuth, altitude]) => SunPosition { azimuth, altitude },
            None => sun.at(f64::from(sun.minutes), self.place()),
        }
    }

    /// Where the sun goes while it is up that day, every ten minutes. Empty
    /// where it does not rise.
    pub fn sun_path(&self) -> Vec<SunPosition> {
        let (sun, place) = (self.sun(), self.place());
        let all = (0..=144).map(|i| sun.at(f64::from(i) * 10.0, place));
        all.filter(|p| p.altitude >= 0.0).collect()
    }

    /// When the sun rises and sets that day, in minutes since midnight. `None`
    /// where it does neither.
    pub fn daylight(&self) -> Option<[u32; 2]> {
        let (sun, place) = (self.sun(), self.place());
        let is_up = |m: u32| sun.at(f64::from(m), place).altitude >= 0.0;
        let changes = |to: bool| (1..1440).find(|m| is_up(*m) == to && is_up(m - 1) != to);
        Some([changes(true)?, changes(false)?])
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

impl Transaction<'_> {
    pub fn set_sun(&mut self, sun: SunSettings) -> Result<()> {
        if let Some(problem) = sun.problem() {
            return Err(Error::InvalidValue(problem.into()));
        }
        let mut project = self.project();
        project.sun = Some(sun);
        self.set_project(project)
    }
}
