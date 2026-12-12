//! `--bench` drives the real window through typical work and reports frame times.
//!
//! Set `ICED_PRESENT_MODE=immediate` to see the cost of a frame rather than
//! the display's refresh rate. Set `PARAMAXIS_SHOT` to a path to save the last
//! frame as raw RGBA, with its size in a `.size` file alongside.

use std::time::Instant;

use glam::Vec2;
use iced::{Size, Task, window};
use paramaxis_core::Point2;
use paramaxis_tools::Pointer;

use crate::app::{App, Command, Message};
use crate::plan;

const WARM_UP: usize = 90;
const FRAMES: usize = 300;
const PHASES: [&str; 6] = [
    "Orbit 3D view",
    "Pan floor plan",
    "Preview a wall",
    "Scroll schedule",
    "Edit one wall every frame",
    "Move a level every frame",
];

pub struct Bench {
    frame: usize,
    last: Option<Instant>,
    /// Time between frames, in milliseconds, per phase.
    samples: [Vec<f64>; PHASES.len()],
}

impl Bench {
    pub fn new() -> Self {
        Self {
            frame: 0,
            last: None,
            samples: Default::default(),
        }
    }

    pub fn frame(&mut self, now: Instant, app: &mut App) -> Task<Message> {
        let elapsed = self.last.replace(now).map(|last| now - last);
        self.frame += 1;
        let Some(i) = self.frame.checked_sub(WARM_UP) else {
            return Task::none();
        };
        let (phase, step) = (i / FRAMES, i % FRAMES);
        if phase < PHASES.len() {
            // The first interval of a phase still belongs to the one before.
            if step > 0
                && let Some(elapsed) = elapsed
            {
                self.samples[phase].push(elapsed.as_secs_f64() * 1000.0);
            }
            return act(phase, step, app);
        }
        if i == PHASES.len() * FRAMES {
            self.report(app);
            return finish();
        }
        Task::none()
    }

    fn report(&self, app: &App) {
        println!("{} walls, {FRAMES} frames each", app.model.walls().len());
        println!(
            "{:28}{:>9}{:>9}{:>9}{:>9}",
            "ms", "median", "p95", "p99", "worst"
        );
        for (name, samples) in PHASES.iter().zip(&self.samples) {
            let mut sorted = samples.clone();
            sorted.sort_by(f64::total_cmp);
            let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
            println!(
                "{name:28}{:>9.2}{:>9.2}{:>9.2}{:>9.2}",
                at(0.5),
                at(0.95),
                at(0.99),
                at(1.0)
            );
        }
    }
}

fn act(phase: usize, step: usize, app: &mut App) -> Task<Message> {
    let progress = step as f32 / FRAMES as f32;
    let there_and_back = f64::from(step as u32 % 2);
    match phase {
        0 => app.view.camera.orbit(Vec2::new(3.0, 0.0)),
        1 => {
            for plan in app.plans.values_mut() {
                plan.pan(
                    if step < FRAMES / 2 { 2.0 } else { -2.0 },
                    Size::new(700.0, 600.0),
                );
            }
        }
        2 => {
            if step == 0 {
                app.run(Command::Wall);
            }
            let view = *app.plans.keys().next().expect("a plan is open");
            let pointer = Pointer {
                at: Point2::new(1500.0 + f64::from(step as u32) * 200.0, 2100.0),
                reach: 1000.0,
                orthogonal: false,
            };
            if step > 0 {
                return app.update(Message::Plan(view, plan::Message::Pointer(pointer)));
            }
            app.start_wall(view, pointer);
        }
        3 => {
            let schedules = app.schedules.values();
            return Task::batch(schedules.map(|s| s.scroll_to(s.max_offset() * progress)));
        }
        4 => {
            app.run(Command::Select);
            let walls = app.model.walls();
            let wall = walls.keys().nth(5000.min(walls.len() - 1));
            let wall = *wall.expect("the sample has walls");
            app.select(Some(wall));
            app.change("Change Base Offset", |t| {
                let value = paramaxis_core::Value::Length(100.0 * (there_and_back + 1.0));
                t.set_parameter(wall, paramaxis_core::BuiltIn::BaseOffset, value)
            });
        }
        _ => {
            let level = app.doc.levels()[1];
            app.change("Move level", |t| {
                t.move_level(level, 3300.0 + 100.0 * there_and_back)
            });
        }
    }
    Task::none()
}

fn finish() -> Task<Message> {
    if std::env::var_os("PARAMAXIS_SHOT").is_none() {
        return iced::exit();
    }
    window::latest()
        .and_then(window::screenshot)
        .map(Message::Captured)
}

pub fn save(shot: &window::Screenshot) {
    let Some(path) = std::env::var_os("PARAMAXIS_SHOT") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let size = format!("{} {}", shot.size.width, shot.size.height);
    let saved = std::fs::write(&path, &shot.rgba)
        .and_then(|()| std::fs::write(path.with_extension("size"), size));
    if let Err(error) = saved {
        eprintln!("could not save {}: {error}", path.display());
    }
}
