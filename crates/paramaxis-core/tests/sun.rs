//! Where the sun is, against figures that are widely known.

use paramaxis_core::*;

fn at(place: [f64; 3], month: u32, day: u32, minutes: u32, zone: f64) -> Document {
    let mut doc = Document::new();
    doc.transact("Sun", |t| {
        let [latitude, longitude, north] = place;
        t.set_energy(EnergySettings {
            latitude,
            longitude,
            north,
            ..t.energy()
        })?;
        t.set_sun(SunSettings {
            month,
            day,
            minutes,
            zone,
            summer: None,
            ..SunSettings::default()
        })
    })
    .unwrap();
    doc
}

fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

const LONDON: [f64; 3] = [51.5, 0.0, 0.0];

#[test]
fn the_sun_is_where_it_should_be() {
    // Noon by the sun at midsummer: 90 - 51.5 + 23.44.
    let noon = at(LONDON, 6, 21, 12 * 60 + 2, 0.0).sun_position();
    near(noon.altitude, 61.9, 0.3);
    near(noon.azimuth, 180.0, 1.0);
    let winter = at(LONDON, 12, 21, 12 * 60, 0.0).sun_position();
    near(winter.altitude, 15.1, 0.3);
    // It is due east and level at six, by the sun, on an equinox.
    let dawn = at(LONDON, 3, 20, 6 * 60 + 7, 0.0).sun_position();
    near(dawn.altitude, 0.0, 0.8);
    near(dawn.azimuth, 90.0, 1.0);
    // South of the equator it is in the north at noon.
    let sydney = at([-33.87, 151.2, 0.0], 12, 21, 11 * 60 + 53, 10.0).sun_position();
    near(sydney.altitude, 79.6, 0.4);
    assert!(sydney.azimuth < 5.0 || sydney.azimuth > 355.0);
}

#[test]
fn days_begin_and_end() {
    // Published as 04:43 and 21:21 in summer time, which allow for refraction
    // and the size of the sun.
    let [rise, set] = at(LONDON, 6, 21, 0, 1.0).daylight().unwrap();
    near(f64::from(rise), 4.0 * 60.0 + 50.0, 5.0);
    near(f64::from(set), 21.0 * 60.0 + 15.0, 5.0);
    assert_eq!(at([80.0, 0.0, 0.0], 6, 21, 0, 0.0).daylight(), None);
    assert_eq!(at([80.0, 0.0, 0.0], 6, 21, 0, 0.0).sun_path().len(), 145);
    assert!(at([80.0, 0.0, 0.0], 12, 21, 0, 0.0).sun_path().is_empty());
}

#[test]
fn true_north_turns_it_and_a_fixed_sun_stays() {
    let mut doc = at([51.5, 0.0, 30.0], 6, 21, 12 * 60 + 2, 0.0);
    near(doc.sun_position().azimuth, 210.0, 1.0);
    let fixed = SunSettings {
        fixed: Some([90.0, 45.0]),
        ..doc.sun()
    };
    doc.transact("Sun", |t| t.set_sun(fixed)).unwrap();
    let [x, y, z] = doc.sun_position().direction();
    let half = 0.5f64.sqrt();
    near(x, half, 1e-9);
    near(y, 0.0, 1e-9);
    near(z, half, 1e-9);
    for wrong in [
        SunSettings { day: 31, ..fixed },
        SunSettings {
            month: 2,
            day: 30,
            ..fixed
        },
        SunSettings { month: 0, ..fixed },
        SunSettings {
            minutes: 1440,
            ..fixed
        },
        SunSettings {
            zone: f64::NAN,
            ..fixed
        },
        SunSettings {
            fixed: Some([0.0, -1.0]),
            ..fixed
        },
    ] {
        assert!(doc.transact("Sun", |t| t.set_sun(wrong)).is_err());
    }
    // A leap day is as the day after it.
    let leap = SunSettings {
        month: 2,
        day: 29,
        fixed: None,
        ..fixed
    };
    doc.transact("Sun", |t| t.set_sun(leap)).unwrap();
    let after = doc.position_of(&SunSettings {
        month: 3,
        day: 1,
        ..leap
    });
    near(doc.sun_position().altitude, after.altitude, 1e-9);
}

#[test]
fn a_year_has_its_own_leap_day_and_summer_time() {
    let mut doc = Document::new();
    let on = |year, month, day| SunSettings {
        year: Some(year),
        month,
        day,
        ..SunSettings::default()
    };
    // Only leap years have a 29 February.
    let set = |doc: &mut Document, sun| doc.transact("Sun", |t| t.set_sun(sun));
    assert!(set(&mut doc, on(2023, 2, 29)).is_err());
    assert!(set(&mut doc, on(2000, 2, 29)).is_ok());
    assert!(set(&mut doc, on(1900, 2, 29)).is_err());
    assert!(set(&mut doc, on(2024, 2, 29)).is_ok());
    assert!(set(&mut doc, on(0, 3, 1)).is_err());
    // And it is not the same day as 1 March then.
    let leap = doc.position_of(&on(2024, 2, 29));
    let march = doc.position_of(&on(2024, 3, 1));
    assert!((leap.altitude - march.altitude).abs() > 0.05);
    // Clocks go forward on the last Sunday of March: 31 March in 2024, and
    // 30 March in 2025, and back on the last of October: the 27th in 2024.
    assert_eq!(on(2024, 3, 30).ahead(), 0.0);
    assert_eq!(on(2024, 3, 31).ahead(), 1.0);
    assert_eq!(on(2025, 3, 29).ahead(), 0.0);
    assert_eq!(on(2025, 3, 30).ahead(), 1.0);
    assert_eq!(on(2024, 10, 26).ahead(), 1.0);
    assert_eq!(on(2024, 10, 27).ahead(), 0.0);
    // Any year goes by the usual dates.
    let any = SunSettings {
        year: None,
        ..on(2024, 3, 30)
    };
    assert_eq!(any.ahead(), 1.0);
    // A study over the end of February stops on its 29th, and goes on into
    // the next year.
    let study = |year, until| SunSettings {
        study: Some(SunStudy {
            until: Some(until),
            step: StudyStep::Days(1),
            ..SunStudy::default()
        }),
        ..on(year, 2, 27)
    };
    let days = |sun: &SunSettings| -> Vec<_> {
        let all = doc.study_of(sun).into_iter();
        all.map(|m| (m.year, m.month, m.day)).collect()
    };
    let y = Some(2024);
    assert_eq!(
        days(&study(2024, [3, 1])),
        [(y, 2, 27), (y, 2, 28), (y, 2, 29), (y, 3, 1)]
    );
    assert_eq!(days(&study(2023, [3, 1])).len(), 3);
    let winter = SunSettings {
        month: 12,
        day: 31,
        ..study(2024, [1, 1])
    };
    assert_eq!(days(&winter), [(y, 12, 31), (Some(2025), 1, 1)]);
}

#[test]
fn ground_is_at_a_level_that_is_there() {
    let mut doc = Document::new();
    let [low, high] = doc
        .transact("Levels", |t| {
            Ok([t.create_level(None, -500.0)?, t.create_level(None, 3000.0)?])
        })
        .unwrap();
    assert_eq!(doc.shadow_ground(), Some(-500.0));
    let mut ground = |ground| {
        let sun = SunSettings {
            ground,
            ..doc.sun()
        };
        doc.transact("Sun", |t| t.set_sun(sun)).unwrap();
        doc.shadow_ground()
    };
    assert_eq!(ground(GroundPlane::Off), None);
    assert_eq!(ground(GroundPlane::Level(high)), Some(3000.0));
    doc.transact("Delete", |t| t.delete(high)).unwrap();
    assert_eq!(doc.shadow_ground(), doc.elevation(low).ok());
    // Land takes them instead, unless a level is asked for.
    let corners = [(0.0, 0.0), (9000.0, 0.0), (9000.0, 9000.0), (0.0, 9000.0)];
    let outline = corners.map(|(x, y)| Point2::new(x, y)).to_vec();
    doc.transact("Land", |t| t.create_terrain(low, outline, vec![]))
        .unwrap();
    let lowest = SunSettings {
        ground: GroundPlane::Lowest,
        ..doc.sun()
    };
    doc.transact("Sun", |t| t.set_sun(lowest)).unwrap();
    assert_eq!(doc.shadow_ground(), None);
}

#[test]
fn studies_go_through_a_day_or_several() {
    let mut doc = at(LONDON, 11, 30, 12 * 60, 0.0);
    let with = |doc: &Document, study| SunSettings {
        study: Some(study),
        ..doc.sun()
    };
    let day = SunStudy {
        from: 540,
        to: 600,
        step: StudyStep::Minutes(30),
        ..SunStudy::default()
    };
    let times = |all: Vec<SunMoment>| all.iter().map(|m| m.minutes).collect::<Vec<_>>();
    let dates = |all: Vec<SunMoment>| all.iter().map(|m| [m.month, m.day]).collect::<Vec<_>>();
    assert_eq!(times(doc.study_of(&with(&doc, day))), [540, 570, 600]);
    let light = SunStudy {
        daylight: true,
        ..day
    };
    let lit = doc.study_of(&with(&doc, light));
    let up = |m: &SunMoment| doc.position_of(&doc.sun().on(*m)).altitude;
    assert!(lit.len() > 14 && lit.iter().all(|m| up(m) >= 0.0));

    // Over the end of a year, every day, every week and every month.
    let until = |step| SunStudy {
        until: Some([2, 28]),
        step,
        ..day
    };
    assert_eq!(doc.study_of(&with(&doc, until(day.step))).len(), 91 * 3);
    let weeks = doc.study_of(&with(&doc, until(StudyStep::Days(7))));
    assert_eq!(dates(weeks)[..2], [[11, 30], [12, 7]]);
    let months = doc.study_of(&with(&doc, until(StudyStep::Months)));
    assert_eq!(times(months.clone()), [540; 4]);
    assert_eq!(dates(months), [[11, 30], [12, 30], [1, 30], [2, 28]]);

    let wrong = |doc: &mut Document, sun| doc.transact("Sun", |t| t.set_sun(sun)).is_err();
    let backwards = SunStudy { to: 100, ..day };
    let long = SunStudy {
        until: Some([11, 29]),
        step: StudyStep::Minutes(5),
        ..day
    };
    let still = SunStudy {
        step: StudyStep::Minutes(0),
        ..day
    };
    for study in [backwards, SunStudy { to: 1200, ..long }, still] {
        let sun = with(&doc, study);
        assert!(wrong(&mut doc, sun), "{study:?}");
    }
    let sun = SunSettings {
        fixed: Some([0.0, 45.0]),
        ..with(&doc, day)
    };
    assert!(wrong(&mut doc, sun));
    // Nothing to see through a winter in the far north.
    let mut north = at([80.0, 0.0, 0.0], 12, 1, 720, 0.0);
    let sun = with(&north, light);
    assert!(wrong(&mut north, sun));

    let preset = |name: &str| SunPreset {
        name: name.into(),
        sun: with(&Document::new(), day),
    };
    let mut keep = |all| doc.transact("Keep", |t| t.set_sun_presets(all)).is_ok();
    assert!(!keep(vec![preset("A"), preset("A")]) && !keep(vec![preset(" ")]));
    assert!(keep(vec![preset("B"), preset("A")]));
    let again = Document::from_file(&doc.to_file()).unwrap();
    assert_eq!(again.sun_presets(), [preset("B"), preset("A")]);
}

#[test]
fn clocks_go_forward_in_summer() {
    let doc = at(LONDON, 6, 21, 12 * 60 + 2, 0.0);
    let summer = |month, day| SunSettings {
        month,
        day,
        summer: Some(SUMMER),
        ..doc.sun()
    };
    // Noon by the sun is one o'clock by the clock in summer.
    let june = summer(6, 21);
    assert_eq!(june.ahead(), 1.0);
    let noon = doc.position_of(&SunSettings {
        minutes: 13 * 60 + 2,
        ..june
    });
    near(noon.azimuth, 180.0, 1.0);
    assert_eq!(summer(1, 10).ahead(), 0.0);
    assert_eq!(summer(3, 30).ahead(), 1.0, "from the day they go forward");
    assert_eq!(summer(10, 26).ahead(), 0.0, "until the day they go back");
    // South of the equator summer goes over the new year.
    let south = |month, day| SunSettings {
        summer: Some([[10, 5], [4, 6]]),
        ..summer(month, day)
    };
    assert_eq!([south(1, 1).ahead(), south(6, 1).ahead()], [1.0, 0.0]);
    let same = SunSettings {
        summer: Some([[3, 30], [3, 30]]),
        ..june
    };
    assert!(same.problem().is_some());
    // A study over the change keeps to the clock, so noon by the sun moves.
    let days = SunSettings {
        month: 3,
        day: 20,
        minutes: 12 * 60,
        study: Some(SunStudy {
            until: Some([4, 10]),
            from: 12 * 60,
            to: 12 * 60,
            daylight: false,
            step: StudyStep::Days(1),
        }),
        ..june
    };
    let moments = doc.study_of(&days);
    let before = moments
        .iter()
        .find(|m| [m.month, m.day] == [3, 29])
        .unwrap();
    let after = moments
        .iter()
        .find(|m| [m.month, m.day] == [3, 30])
        .unwrap();
    let [b, a] = [before, after].map(|m| {
        doc.position_of(&SunSettings {
            month: m.month,
            day: m.day,
            minutes: m.minutes,
            study: None,
            ..days
        })
        .azimuth
    });
    assert!(a < b - 10.0, "an hour earlier by the sun: {b} then {a}");
}
