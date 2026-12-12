//! Desktop application.

mod app;
mod bench;
mod browser;
mod dock;
mod history;
mod plan;
mod properties;
mod sample;
mod schedule;
mod tool_options;
mod viewport;

use app::App;

fn main() -> iced::Result {
    let args: Vec<_> = std::env::args().collect();
    let bench = args.iter().any(|a| a == "--bench");
    let floors = args
        .iter()
        .position(|a| a == "--floors")
        .map(|i| args.get(i + 1).and_then(|n| n.parse().ok()))
        .map(|n| n.filter(|n| *n > 0).unwrap_or(sample::FLOORS))
        .or(bench.then_some(sample::FLOORS));
    iced::application(move || App::new(floors, bench), App::update, App::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(App::theme)
        // Plans are drawn as triangles, which need smoothing.
        .antialiasing(true)
        .window_size((1600.0, 1000.0))
        .run()
}
