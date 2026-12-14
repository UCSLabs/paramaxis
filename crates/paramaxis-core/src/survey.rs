//! Where a project is in the world: the numbers that a survey has for one place in it,
//! and which way true north is.

use serde::{Deserialize, Serialize};

use crate::link::Link;
use crate::model::Shape;
use crate::site::Site;
use crate::{Document, ElementId, Error, Point2, Result, Transaction};

/// Further than this in millimetres is not on any grid of the Earth.
const FURTHEST: f64 = 1e11;

/// A place in the plan whose coordinates are known. All are in millimetres.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SurveyPoint {
    pub at: Point2,
    /// What the survey has for it.
    pub east: f64,
    pub north: f64,
    /// What the survey has for the height that is nought in the project.
    pub height: f64,
    /// What the survey's grid is called, such as `EPSG:27700`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub grid: String,
}

/// How places in a project are on the survey's grid.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Survey {
    pub point: SurveyPoint,
    /// Degrees clockwise from up the plan to true north.
    pub turn: f64,
}

impl Survey {
    /// How far east and north a place is.
    pub fn of(&self, p: Point2) -> Point2 {
        let (sin, cos) = self.turn.to_radians().sin_cos();
        let (x, y) = (p.x - self.point.at.x, p.y - self.point.at.y);
        Point2::new(
            self.point.east + x * cos - y * sin,
            self.point.north + x * sin + y * cos,
        )
    }

    /// The place that is so far east and north.
    pub fn place(&self, there: Point2) -> Point2 {
        let (sin, cos) = self.turn.to_radians().sin_cos();
        let (e, n) = (there.x - self.point.east, there.y - self.point.north);
        Point2::new(
            self.point.at.x + e * cos + n * sin,
            self.point.at.y - e * sin + n * cos,
        )
    }

    pub fn height(&self, elevation: f64) -> f64 {
        elevation + self.point.height
    }
}

impl SurveyPoint {
    pub(crate) fn problem(&self) -> Option<&'static str> {
        let all = [self.at.x, self.at.y, self.east, self.north, self.height];
        let fits = all.iter().all(|v| v.is_finite() && v.abs() <= FURTHEST);
        (!fits).then_some("those coordinates are out of range")
    }
}

/// The same way round, from -180 to 180 degrees.
fn round(turn: f64) -> f64 {
    let turn = turn.rem_euclid(360.0);
    // Turning there and back leaves dust.
    let turn = (turn * 1e9).round() / 1e9;
    if turn > 180.0 { turn - 360.0 } else { turn }
}

impl Document {
    /// What the project has of a survey. `None` until it is given any.
    pub fn survey_point(&self) -> Option<SurveyPoint> {
        self.project().survey
    }

    /// Where places are in the world, or else from the origin of the project.
    pub fn survey(&self) -> Survey {
        let project = self.project();
        Survey {
            point: project.survey.unwrap_or_default(),
            turn: project.energy.map_or(0.0, |e| e.north),
        }
    }

    /// Whether both a link and this project know where they are.
    pub fn shares_coordinates(&self, link: ElementId) -> bool {
        self.survey_point().is_some() && self.survey_of_link(link).is_some()
    }

    /// Where the project in a link says that it is.
    pub fn survey_of_link(&self, link: ElementId) -> Option<&Survey> {
        self.linked_to(link)?.survey.as_ref()
    }

    fn surveyed(&self, link: ElementId) -> Result<(Link, Survey)> {
        let placed = self.link(link)?.clone();
        let survey = self.survey_of_link(link).ok_or_else(|| {
            Error::InvalidValue("that link has no survey point, or is not loaded".into())
        })?;
        if placed.mirrored {
            let why = "that link is mirrored, so it cannot agree with a survey";
            return Err(Error::InvalidValue(why.into()));
        }
        Ok((placed, survey.clone()))
    }
}

impl Transaction<'_> {
    /// Says what a survey has for a place, or forgets it.
    pub fn set_survey_point(&mut self, point: Option<SurveyPoint>) -> Result<()> {
        let mut project = self.project();
        project.survey = point;
        self.set_project(project)
    }

    /// Says how many degrees clockwise from up the plan true north is. Where the
    /// sun is goes by the same.
    pub fn set_true_north(&mut self, turn: f64) -> Result<()> {
        let mut energy = self.energy();
        if energy.north == turn {
            return Ok(());
        }
        energy.north = turn;
        self.set_energy(energy)
    }

    /// Puts a link where its own coordinates say, going by this project's.
    pub fn place_by_survey(&mut self, link: ElementId) -> Result<()> {
        let (mut placed, theirs) = self.surveyed(link)?;
        if self.survey_point().is_none() {
            let why = "this project has no survey point to go by";
            return Err(Error::InvalidValue(why.into()));
        }
        let ours = self.survey();
        placed.position = ours.place(theirs.of(Point2::new(0.0, 0.0)));
        placed.rotation = round(theirs.turn - ours.turn).to_radians();
        let base = theirs.point.height - ours.point.height;
        placed.offset = base - self.elevation(placed.level)?;
        self.update_instance(link, |i| i.shape = Shape::Site(Site::Link(placed)))
    }

    /// Takes this project's coordinates from a link, as it is placed now.
    pub fn take_survey(&mut self, link: ElementId) -> Result<()> {
        let (placed, theirs) = self.surveyed(link)?;
        let base = self.elevation(placed.level)? + placed.offset;
        let point = SurveyPoint {
            at: placed.place(theirs.point.at),
            height: theirs.point.height - base,
            ..theirs.point
        };
        self.set_true_north(round(theirs.turn - placed.rotation.to_degrees()))?;
        self.set_survey_point(Some(point))
    }
}
