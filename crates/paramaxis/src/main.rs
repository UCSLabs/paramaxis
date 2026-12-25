//! Desktop application.

// On Windows it has no console window of its own beside it.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod app;
mod assistant;
mod bearings;
mod bench;
mod box_size;
mod bring;
mod browser;
mod browsing;
mod button_help;
mod cad_setups;
mod callouts;
mod carrying;
mod color_schemes;
mod column_chart;
mod coordinates;
mod cropping;
mod detail_levels;
mod dialog;
mod dock;
mod drawing;
mod element_graphics;
mod elevation;
mod exchange;
mod family;
mod family_plan;
mod files;
mod find;
mod given;
mod global_parameters;
mod group_files;
mod help;
mod history;
mod icons;
mod ifc_export;
mod keynotes;
mod layers;
mod letters;
mod library;
mod line_patterns;
mod line_weights;
mod linework;
mod manage;
mod matching;
mod materials;
mod measuring;
mod menu;
mod model_text;
mod notes;
mod object_styles;
mod pasting;
mod patterns;
mod pdf;
mod pictures;
mod plan;
mod plan_shadows;
mod print;
mod project_parameters;
mod properties;
mod purge;
mod raster;
mod recovery;
mod referring;
mod review;
mod revisions;
mod ribbon;
mod sample;
mod schedule;
mod schedule_options;
mod section_box;
mod settings;
mod share;
mod sheet;
mod shortcuts;
mod sketch_options;
#[cfg(test)]
mod soak;
mod spelling;
mod standards;
mod strip;
mod sun;
mod sun_study;
mod tag_all;
mod templates;
mod theme;
mod tool;
mod tool_options;
mod underlay;
mod viewing;
mod viewport;
mod views_3d;
mod visibility;
mod walk;
mod work_plane;
mod zoom;

use app::App;

fn main() -> iced::Result {
    let args: Vec<_> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        let format = paramaxis_core::FORMAT_VERSION;
        println!("Paramaxis {}, file format {format}", help::VERSION);
        return Ok(());
    }
    let bench = args.iter().any(|a| a == "--bench");
    // Open to assistants from the start.
    let assistant = args.iter().any(|a| a == "--assistant");
    let floors = args
        .iter()
        .position(|a| a == "--floors")
        .map(|i| args.get(i + 1).and_then(|n| n.parse().ok()))
        .map(|n| n.filter(|n| *n > 0).unwrap_or(sample::FLOORS))
        .or(bench.then_some(sample::FLOORS));
    // With doors, rooms, furniture and the rest, and not only walls.
    let whole = args.iter().any(|a| a == "--building");
    // Anything else that is not an option is a file to open.
    let file = args
        .iter()
        .enumerate()
        .skip(1)
        .find(|(i, a)| !a.starts_with("--") && args[i - 1] != "--floors")
        .map(|(_, a)| std::path::PathBuf::from(a));
    iced::application(
        move || App::start(floors, whole, file.clone(), bench, assistant),
        App::update,
        App::view,
    )
    .title(App::title)
    .subscription(App::subscription)
    .theme(App::theme)
    // Plans are drawn as triangles, which need smoothing.
    .antialiasing(true)
    .exit_on_close_request(false)
    .window(window())
    .window_size((1600.0, 1000.0))
    .run()
}

/// On Linux the window is known by the name of its desktop entry, so that the
/// desktop shows it with its icon and name.
fn window() -> iced::window::Settings {
    iced::window::Settings {
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: "io.github.ucslabs.paramaxis".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
