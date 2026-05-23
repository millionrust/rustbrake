//! FFmpeg wrapper: locator, hardware-encoder probe, preset/container → args,
//! child-process spawn, stderr progress parsing.
//!
//! Rustbrake doesn't link libavcodec. It shells out to a bundled `ffmpeg`
//! binary (or whatever `ffmpeg` is on PATH during development), parses
//! `-progress pipe:2` key/value lines, and emits progress fractions.

pub mod ffmpeg;
pub mod preset;
pub mod progress;

pub use ffmpeg::{HwEncoderProfile, locate_ffmpeg, probe_hw_encoder};
pub use preset::{build_args, output_path_for};
pub use progress::{ProgressEvent, parse_progress_line, parse_duration_line};
