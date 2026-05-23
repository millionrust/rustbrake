//! Persistent app state — preset / container preferences, window frame.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    Small,
    #[default]
    Balanced,
    HighQuality,
    Phone,
}

impl Preset {
    pub const ALL: [Preset; 4] = [
        Preset::Small,
        Preset::Balanced,
        Preset::HighQuality,
        Preset::Phone,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Small => "Small",
            Preset::Balanced => "Balanced",
            Preset::HighQuality => "High quality",
            Preset::Phone => "Phone",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Small => "Smallest file. Good for chat or email.",
            Preset::Balanced => "Sensible quality and size. Most people want this.",
            Preset::HighQuality => "Minimal quality loss. Larger file.",
            Preset::Phone => "1080p H.264 for universal device compatibility.",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Container {
    #[default]
    Mp4,
    Mkv,
    Webm,
    Mov,
}

impl Container {
    pub const ALL: [Container; 4] = [
        Container::Mp4,
        Container::Mkv,
        Container::Webm,
        Container::Mov,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Container::Mp4 => "MP4",
            Container::Mkv => "MKV",
            Container::Webm => "WebM",
            Container::Mov => "MOV",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
            Container::Mov => "mov",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedWindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub display_id: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SavedState {
    pub preset: Preset,
    pub container: Container,
    pub window_bounds: Option<SavedWindowBounds>,
    pub last_input_dir: Option<PathBuf>,
}
