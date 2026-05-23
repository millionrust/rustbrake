//! Translate `(Preset, Container, hw)` into the actual ffmpeg argv.
//!
//! Design notes:
//! - Software encoders take a `crf` quality knob; the bundled hardware
//!   encoders take different equivalents (`-cq` for NVENC, `-q:v` for
//!   VideoToolbox/QSV/AMF, `-qp` for VAAPI). The preset table picks a
//!   reasonable target for each.
//! - We always emit `-progress pipe:2 -nostats` so the queue runner can read
//!   structured `key=value` progress events from stderr instead of parsing
//!   the human-readable line.
//! - We pin a `-y` (overwrite) and rely on the caller having chosen a
//!   non-conflicting output path.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::encoder::ffmpeg::HwEncoderProfile;
use crate::models::{Container, Preset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Codec {
    H264,
    Hevc,
}

struct PresetSpec {
    codec: Codec,
    /// Software CRF / hardware quality target. Lower = better quality, bigger file.
    quality: u32,
    /// Max output height; the wider edge scales proportionally. None = source size.
    max_height: Option<u32>,
}

fn preset_spec(preset: Preset) -> PresetSpec {
    match preset {
        Preset::Small => PresetSpec {
            codec: Codec::Hevc,
            quality: 28,
            max_height: Some(1080),
        },
        Preset::Balanced => PresetSpec {
            codec: Codec::Hevc,
            quality: 24,
            max_height: None,
        },
        Preset::HighQuality => PresetSpec {
            codec: Codec::Hevc,
            quality: 20,
            max_height: None,
        },
        Preset::Phone => PresetSpec {
            codec: Codec::H264,
            quality: 23,
            max_height: Some(1080),
        },
    }
}

/// Container-determined codec override: WebM only accepts VP9/AV1, so we don't
/// emit H.264/HEVC into a WebM. For now we just refuse — the UI gates this.
fn codec_is_valid_for_container(codec: Codec, container: Container) -> bool {
    match (codec, container) {
        // WebM is VP9/AV1 only.
        (_, Container::Webm) => false,
        // MOV / MP4 / MKV all accept H.264 and HEVC.
        _ => true,
    }
}

/// Compose the output path next to the input as `<stem>.rustbrake.<ext>`.
/// If a file with that name already exists, suffix with ` (n)` until unique.
pub fn output_path_for(input: &Path, container: Container) -> PathBuf {
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".to_string());
    let ext = container.extension();

    let base = parent.join(format!("{stem}.rustbrake.{ext}"));
    if !base.exists() {
        return base;
    }
    for n in 2..1000 {
        let candidate = parent.join(format!("{stem}.rustbrake ({n}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base
}

/// Build the full ffmpeg argv (excluding the binary path itself) for a job.
/// Returns `Err` if the requested preset / container combination isn't
/// supported (e.g., WebM output requested with H.264 preset).
pub fn build_args(
    input: &Path,
    output: &Path,
    preset: Preset,
    container: Container,
    hw: HwEncoderProfile,
) -> Result<Vec<OsString>, String> {
    let spec = preset_spec(preset);
    if !codec_is_valid_for_container(spec.codec, container) {
        return Err(format!(
            "{} output isn't compatible with the {} preset yet. Pick MP4, MKV, or MOV.",
            container.label(),
            preset.label()
        ));
    }

    let mut args: Vec<OsString> = Vec::with_capacity(32);

    // Be quiet on stdout; emit machine-readable progress on stderr.
    args.push("-hide_banner".into());
    args.push("-loglevel".into());
    args.push("error".into());
    args.push("-nostats".into());
    args.push("-progress".into());
    args.push("pipe:2".into());
    args.push("-y".into());

    args.push("-i".into());
    args.push(input.as_os_str().to_os_string());

    // Optional scale filter for resolution caps.
    if let Some(max_h) = spec.max_height {
        args.push("-vf".into());
        // -2 keeps width even and proportional. `min(ih,N)` only scales down.
        args.push(format!("scale=-2:'min({max_h},ih)'").into());
    }

    // Video codec + quality.
    let encoder = match spec.codec {
        Codec::H264 => hw.h264_encoder(),
        Codec::Hevc => hw.hevc_encoder(),
    };
    args.push("-c:v".into());
    args.push(encoder.into());

    match hw {
        HwEncoderProfile::None => {
            args.push("-preset".into());
            args.push("medium".into());
            args.push("-crf".into());
            args.push(spec.quality.to_string().into());
        }
        HwEncoderProfile::VideoToolbox => {
            // VideoToolbox uses -q:v on a 0..100-ish scale where lower is worse.
            // Map CRF roughly: q ≈ 75 - crf, clamped.
            let q = (75u32).saturating_sub(spec.quality).clamp(40, 90);
            args.push("-q:v".into());
            args.push(q.to_string().into());
            // Allow ffmpeg to fall back to a software encoder if VideoToolbox
            // refuses (busy GPU, running under Rosetta, unsupported parameters).
            args.push("-allow_sw".into());
            args.push("1".into());
        }
        HwEncoderProfile::Nvenc => {
            args.push("-preset".into());
            args.push("p5".into()); // medium-quality NVENC preset
            args.push("-rc".into());
            args.push("vbr".into());
            args.push("-cq".into());
            args.push(spec.quality.to_string().into());
        }
        HwEncoderProfile::Qsv => {
            args.push("-global_quality".into());
            args.push(spec.quality.to_string().into());
            args.push("-look_ahead".into());
            args.push("1".into());
        }
        HwEncoderProfile::Vaapi => {
            args.push("-qp".into());
            args.push(spec.quality.to_string().into());
        }
        HwEncoderProfile::AmfAmd => {
            args.push("-quality".into());
            args.push("balanced".into());
            args.push("-qp_i".into());
            args.push(spec.quality.to_string().into());
            args.push("-qp_p".into());
            args.push(spec.quality.to_string().into());
        }
    }

    // MP4/MOV need this for streaming-friendly headers.
    if matches!(container, Container::Mp4 | Container::Mov) {
        args.push("-movflags".into());
        args.push("+faststart".into());
    }

    // Audio: AAC at 160k. We could be smarter and pass-through compatible
    // streams with `-c:a copy`, but the safe default is always re-encoding to
    // AAC so the output is universally playable.
    args.push("-c:a".into());
    args.push("aac".into());
    args.push("-b:a".into());
    args.push("160k".into());

    args.push(output.as_os_str().to_os_string());

    Ok(args)
}
