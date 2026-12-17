//! Going through the times of a sun study, to see how shadows move, and saving
//! each as a picture.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use glam::Vec3;
use iced::futures::channel::mpsc;
use iced::widget::{button, container, row, scrollable, slider, text};
use iced::{Center, Element, Task, Theme};
use paramaxis_core::{Side, SunMoment, SunSettings};
use paramaxis_view::{Shot, Sunlight};

use crate::app::{App, Message as AppMessage};
use crate::dock::Panel;
use crate::icons;
use crate::ribbon::{self, Button};
use crate::sun::{clock, light_from, month_name};
use crate::views_3d::view_of;
use crate::walk::{Place, save_all};

/// Pictures shown in a second.
const PACE: f64 = 10.0;

#[derive(Debug, Clone)]
pub enum Message {
    Play,
    Tick(Instant),
    To(u32),
    /// To the next picture, or the one before.
    Step(bool),
    /// Back to the time that is set.
    Leave,
    /// Sets the time to the one that is shown.
    Keep,
    Save,
    /// Where to was chosen, or not.
    Chosen(Option<PathBuf>),
    Saved(u32),
    Done(Result<PathBuf, String>),
}

/// The study of the project, and which of its pictures all views show.
#[derive(Debug, Default)]
pub struct Studying {
    /// What the times were worked out from.
    of: Option<(SunSettings, [f64; 3])>,
    moments: Vec<SunMoment>,
    /// `None` for the time that is set.
    pub frame: Option<usize>,
    /// When it began to play, and where from.
    playing: Option<(Option<Instant>, usize)>,
    saving: Option<(u32, usize, Arc<AtomicBool>)>,
}

impl Studying {
    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    fn now(&self) -> Option<SunMoment> {
        self.moments.get(self.frame?).copied()
    }
}

/// A date and time, as people write them.
fn written(at: SunMoment) -> String {
    let month = month_name(at.month);
    match at.year {
        Some(year) => format!("{} {month} {year}, {}", at.day, clock(at.minutes)),
        None => format!("{} {month}, {}", at.day, clock(at.minutes)),
    }
}

impl App {
    /// The sun that views are lit by: that of the project, or of the moment of
    /// its study that is shown.
    pub fn sun_now(&self) -> SunSettings {
        let sun = self.doc.sun();
        self.studying.now().map_or(sun, |at| sun.on(at))
    }

    /// Works the times out again, if the project now says otherwise.
    pub fn follow_study(&mut self) {
        let place = self.doc.energy();
        let of = (
            self.doc.sun(),
            [place.latitude, place.longitude, place.north],
        );
        if self.studying.of != Some(of) {
            self.studying = Studying {
                moments: self.doc.study_of(&of.0),
                of: Some(of),
                saving: self.studying.saving.take(),
                ..Studying::default()
            };
        }
    }

    fn show_moment(&mut self, frame: Option<usize>) {
        let last = self.studying.moments.len().saturating_sub(1);
        self.studying.frame = frame.map(|f| f.min(last));
        self.relight();
    }

    /// Has every view follow the sun, without working out anything else again.
    fn relight(&mut self) {
        let mut view = self.view.clone();
        self.light(&self.doc.upright(self.shown_3d()), &mut view);
        self.view = view;
        let ids: Vec<_> = self.waiting.keys().copied().collect();
        for id in ids {
            if let Some(mut waiting) = self.waiting.remove(&id) {
                let upright = self.doc.upright(id.map(Side::Model));
                self.light(&upright, &mut waiting.view);
                self.waiting.insert(id, waiting);
            }
        }
        let towards = self.towards_sun();
        for plan in self.plans.values_mut() {
            match &mut plan.cast {
                Some(cast) if towards.z > 0.0 => cast.face(towards),
                cast => *cast = None,
            }
        }
        self.cast_shadows();
        self.light_elevations();
    }

    fn towards_sun(&self) -> Vec3 {
        let at = self.doc.position_of(&self.sun_now());
        Vec3::from_array(at.direction().map(|v| v as f32))
    }

    pub fn light_elevations(&mut self) {
        let towards = self.towards_sun();
        for elevation in self.elevations.values_mut() {
            elevation.face_sun(towards);
        }
    }

    pub fn update_study(&mut self, message: Message) -> Task<AppMessage> {
        match message {
            Message::Saved(count) => {
                if let Some((so_far, _, _)) = &mut self.studying.saving {
                    *so_far = count;
                }
                return Task::none();
            }
            Message::Done(result) => {
                self.studying.saving = None;
                self.notice = Some(match result {
                    Ok(folder) => format!("Saved in {}", folder.display()),
                    Err(problem) => format!("Not saved: {problem}"),
                });
                return Task::none();
            }
            _ => {}
        }
        if self.studying.moments.is_empty() {
            self.studying.playing = None;
            return Task::none();
        }
        let last = self.studying.moments.len() - 1;
        let frame = self.studying.frame;
        if !matches!(message, Message::Play | Message::Tick(_)) {
            self.studying.playing = None;
        }
        match message {
            Message::Play => {
                self.studying.playing = match self.studying.is_playing() {
                    true => None,
                    // From the start again once it has ended.
                    false => Some((None, frame.filter(|f| *f < last).unwrap_or(0))),
                };
            }
            Message::Tick(now) => {
                let Some((began, from)) = &mut self.studying.playing else {
                    return Task::none();
                };
                let gone = now.duration_since(*began.get_or_insert(now)).as_secs_f64();
                let to = *from + (gone * PACE) as usize;
                if to >= last {
                    self.studying.playing = None;
                }
                if frame != Some(to.min(last)) {
                    self.show_moment(Some(to));
                }
            }
            Message::To(to) => self.show_moment(Some(to as usize)),
            Message::Step(onwards) => self.show_moment(Some(match (frame, onwards) {
                (Some(frame), true) => frame + 1,
                (Some(frame), false) => frame.saturating_sub(1),
                (None, _) => 0,
            })),
            Message::Leave => self.show_moment(None),
            Message::Keep => {
                if let Some(at) = self.studying.now() {
                    self.notice = None;
                    let sun = SunSettings {
                        minutes: at.minutes,
                        ..self.doc.sun()
                    };
                    // The date is where the study starts, so that only moves
                    // if there is one day in it.
                    if (sun.year, sun.month, sun.day) != (at.year, at.month, at.day) {
                        let set = SunSettings {
                            year: at.year,
                            month: at.month,
                            day: at.day,
                            study: None,
                            ..sun
                        };
                        self.change("Sun Settings", |t| t.set_sun(set));
                        self.notice.get_or_insert_with(|| {
                            "The sun stays there now, without its study. Undo brings that back."
                                .into()
                        });
                    } else {
                        self.change("Sun Settings", |t| t.set_sun(sun));
                    }
                }
            }
            Message::Save => {
                if let Some((_, _, stop)) = &self.studying.saving {
                    stop.store(true, Ordering::Relaxed);
                    return Task::none();
                }
                return Self::ask_folder(|path| AppMessage::Study(Message::Chosen(path)));
            }
            Message::Chosen(Some(within)) if self.studying.saving.is_none() => {
                return self.save_study(within);
            }
            _ => {}
        }
        Task::none()
    }

    /// Every picture of the study, from where the 3D view looks now.
    pub fn film_of_study(&self) -> (Shot, Vec<Place>) {
        let shot = self.shot();
        let sun = self.doc.sun();
        let ground = shot.sun.and_then(|s| s.ground);
        let lights = self.studying.moments.iter().map(|at| Sunlight {
            ground,
            ..light_from(self.doc.position_of(&sun.on(*at)))
        });
        // As the view is, if it has no shadows.
        let has = shot.sun.is_some();
        let places = lights.map(|light| (shot.view, has.then_some(light)));
        let places = places.collect();
        (shot, places)
    }

    fn save_study(&mut self, within: PathBuf) -> Task<AppMessage> {
        let (shot, places) = self.film_of_study();
        let crop = self.doc.upright(self.shown_3d()).cropped_to();
        let part = crate::walk::kept(crop, &self.view.camera, shot.size);
        let stop = Arc::new(AtomicBool::new(false));
        self.studying.saving = Some((0, places.len(), stop.clone()));
        let (tell, told) = mpsc::unbounded();
        std::thread::spawn(move || {
            let done = save_all(shot, places, (&within, "Sun study"), &stop, part, |count| {
                let _ = tell.unbounded_send(Message::Saved(count));
            });
            let _ = tell.unbounded_send(Message::Done(done));
        });
        Task::stream(told).map(AppMessage::Study)
    }

    /// What is under a 3D view with shadows, to go through the study.
    pub fn study_bar(&self, panel: Panel) -> Option<Element<'_, AppMessage>> {
        let id = view_of(panel)?;
        let upright = self.doc.upright(id.map(Side::Model));
        let studying = &self.studying;
        if studying.moments.is_empty() || !(upright.shadows || upright.sun_path) {
            return None;
        }
        let theme = self.theme();
        let press = |art, label: &str, message: Option<Message>| {
            ribbon::icon(&theme, Button::new(art, label, message), false)
        };
        let (art, label) = match studying.is_playing() {
            true => (icons::PAUSE, "Pause"),
            false => (icons::PLAY, "Play sun study"),
        };
        let sun = self.doc.sun();
        let at = studying.now().map_or_else(
            || {
                let [month, day, minutes] = [sun.month, sun.day, sun.minutes];
                let at = SunMoment {
                    year: sun.year,
                    month,
                    day,
                    minutes,
                };
                format!("As set: {}", written(at))
            },
            written,
        );
        let save = match &studying.saving {
            Some((count, all, _)) => format!("Stop saving ({count} of {all})"),
            None => "Save pictures…".into(),
        };
        let words = |label: String| text(label).size(11).wrapping(text::Wrapping::None);
        let small = |label: String, message: Option<Message>| {
            button(words(label))
                .padding([2, 8])
                .style(button::text)
                .on_press_maybe(message)
        };
        let shown = studying.frame;
        let last = studying.moments.len() as u32 - 1;
        let bar = row![
            press(
                icons::STOP_BEFORE,
                "Picture before",
                Some(Message::Step(false))
            ),
            press(art, label, Some(Message::Play)),
            press(icons::STOP_AFTER, "Next picture", Some(Message::Step(true))),
            slider(0..=last, shown.unwrap_or(0) as u32, Message::To).width(140),
            words(at).width(155).style(text::secondary),
            small("Time as set".into(), shown.map(|_| Message::Leave)),
            small("Keep this time".into(), shown.map(|_| Message::Keep)),
            small(save, Some(Message::Save)),
        ];
        // In a narrow view the wheel brings the rest of it along.
        let unseen = scrollable::Scrollbar::new().width(0).scroller_width(0);
        let bar = scrollable(bar.spacing(6).align_y(Center))
            .direction(scrollable::Direction::Horizontal(unseen));
        let shade = |theme: &Theme| {
            container::background(theme.extended_palette().background.weakest.color)
        };
        let bar = container(bar)
            .height(26)
            .center_y(26)
            .padding([0, 6])
            .width(iced::Fill)
            .style(shade);
        let bar: Element<'_, Message> = bar.into();
        Some(
            bar.map(AppMessage::Study)
                .map(move |m| AppMessage::In3d(id, Box::new(m))),
        )
    }
}
