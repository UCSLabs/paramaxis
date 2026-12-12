//! Desktop application. This is a trial of iced: see `docs/iced-trial.md`.

mod app;
mod bench;
mod dock;
mod history;
mod properties;
mod sample;
mod schedule;
mod viewport;

use app::App;

fn main() -> iced::Result {
    let args: Vec<_> = std::env::args().collect();
    let bench = args.iter().any(|a| a == "--bench");
    let floors = args
        .iter()
        .position(|a| a == "--floors")
        .and_then(|i| args.get(i + 1)?.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(sample::FLOORS);
    iced::application(move || App::new(floors, bench), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(App::theme)
        .window_size((1600.0, 1000.0))
        .run()
}
