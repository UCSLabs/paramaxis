//! The colours of the window, light and dark.

use std::sync::LazyLock;

use iced::theme::Palette;
use iced::{Color, Theme};

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb8(r, g, b)
}

static LIGHT: LazyLock<Theme> = LazyLock::new(|| {
    let palette = Palette {
        background: rgb(251, 251, 252),
        text: rgb(34, 38, 44),
        primary: rgb(28, 108, 196),
        success: rgb(26, 138, 78),
        warning: rgb(196, 118, 14),
        danger: rgb(196, 48, 48),
    };
    Theme::custom("Paramaxis Light", palette)
});

static DARK: LazyLock<Theme> = LazyLock::new(|| {
    let palette = Palette {
        background: rgb(36, 40, 47),
        text: rgb(226, 230, 236),
        primary: rgb(92, 164, 242),
        success: rgb(96, 200, 136),
        warning: rgb(236, 172, 84),
        danger: rgb(240, 110, 106),
    };
    Theme::custom("Paramaxis Dark", palette)
});

/// Kept for good, so that nothing is worked out from the palette again.
pub fn of(dark: bool) -> &'static Theme {
    match dark {
        true => &DARK,
        false => &LIGHT,
    }
}
