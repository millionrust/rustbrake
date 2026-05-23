//! Rustbrake palette and layout constants. Single dark theme for v1.

use gpui::Hsla;

#[derive(Clone, Copy)]
struct Palette {
    app_bg: u32,
    chrome_bg: u32,
    panel_bg: u32,
    card_bg: u32,
    card_hover: u32,
    border_subtle: u32,
    text_main: u32,
    text_muted: u32,
    accent: u32,
    success: u32,
    danger: u32,
    progress_track: u32,
}

const DARK: Palette = Palette {
    app_bg: 0x0c1018,
    chrome_bg: 0x0c1018,
    panel_bg: 0x121724,
    card_bg: 0x161c2c,
    card_hover: 0x1d2438,
    border_subtle: 0x191f2e,
    text_main: 0xeaedf3,
    text_muted: 0x7a8398,
    accent: 0xff7a59,
    success: 0x3ec97a,
    danger: 0xe25d5d,
    progress_track: 0x1f2638,
};

fn color(hex: u32) -> Hsla {
    gpui::rgb(hex).into()
}

pub fn app_bg() -> Hsla {
    color(DARK.app_bg)
}
pub fn chrome_bg() -> Hsla {
    color(DARK.chrome_bg)
}
pub fn panel_bg() -> Hsla {
    color(DARK.panel_bg)
}
pub fn card_bg() -> Hsla {
    color(DARK.card_bg)
}
pub fn card_hover() -> Hsla {
    color(DARK.card_hover)
}
pub fn border_subtle() -> Hsla {
    color(DARK.border_subtle)
}
pub fn text_main() -> Hsla {
    color(DARK.text_main)
}
pub fn text_muted() -> Hsla {
    color(DARK.text_muted)
}
pub fn accent() -> Hsla {
    color(DARK.accent)
}
pub fn success() -> Hsla {
    color(DARK.success)
}
pub fn danger() -> Hsla {
    color(DARK.danger)
}
pub fn progress_track() -> Hsla {
    color(DARK.progress_track)
}

pub const CHROME_HEIGHT: f32 = 44.0;
pub const CARD_RADIUS: f32 = 12.0;
pub const APP_PADDING: f32 = 24.0;
