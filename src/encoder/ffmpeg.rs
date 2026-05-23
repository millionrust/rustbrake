//! Locating the `ffmpeg` binary and probing hardware encoders.

use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HwEncoderProfile {
    /// No hardware encoder available; fall back to libx264 / libx265.
    None,
    VideoToolbox,
    Nvenc,
    Qsv,
    Vaapi,
    AmfAmd,
}

impl HwEncoderProfile {
    pub fn h264_encoder(self) -> &'static str {
        match self {
            HwEncoderProfile::None => "libx264",
            HwEncoderProfile::VideoToolbox => "h264_videotoolbox",
            HwEncoderProfile::Nvenc => "h264_nvenc",
            HwEncoderProfile::Qsv => "h264_qsv",
            HwEncoderProfile::Vaapi => "h264_vaapi",
            HwEncoderProfile::AmfAmd => "h264_amf",
        }
    }

    pub fn hevc_encoder(self) -> &'static str {
        match self {
            HwEncoderProfile::None => "libx265",
            HwEncoderProfile::VideoToolbox => "hevc_videotoolbox",
            HwEncoderProfile::Nvenc => "hevc_nvenc",
            HwEncoderProfile::Qsv => "hevc_qsv",
            HwEncoderProfile::Vaapi => "hevc_vaapi",
            HwEncoderProfile::AmfAmd => "hevc_amf",
        }
    }
}

/// Find the `ffmpeg` binary to use for conversions.
///
/// Order:
/// 1. `assets/ffmpeg/<os>-<arch>/ffmpeg(.exe)` next to the executable (release).
/// 2. The same path relative to the project root (development).
/// 3. `ffmpeg` on `PATH`.
///
/// Returns `None` if none of the above resolve.
pub fn locate_ffmpeg() -> Option<PathBuf> {
    let exe_name = if cfg!(target_os = "windows") {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let platform_dir = platform_dir();

    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(parent) = current_exe.parent() {
            let bundled = parent
                .join("assets")
                .join("ffmpeg")
                .join(platform_dir)
                .join(exe_name);
            if bundled.exists() {
                return Some(bundled);
            }
        }
    }

    let project_relative = PathBuf::from("assets/ffmpeg")
        .join(platform_dir)
        .join(exe_name);
    if project_relative.exists() {
        return Some(project_relative);
    }

    // Fall back to PATH lookup.
    which_ffmpeg(exe_name)
}

fn platform_dir() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("macos", "x86_64") => "macos-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("linux", "x86_64") => "linux-x64",
        ("windows", "x86_64") => "windows-x64",
        _ => "unknown",
    }
}

fn which_ffmpeg(exe_name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Pick the best available hardware encoder profile.
///
/// `ffmpeg -encoders` lists what's compiled in, but on Rosetta or
/// driver-mismatched systems an encoder can be listed yet refuse to open at
/// runtime. So for each candidate we also run a 1-frame smoke test against
/// `-f null` and only accept it if that succeeds. Falls back to
/// `HwEncoderProfile::None` (software libx264/libx265).
pub fn probe_hw_encoder(ffmpeg_path: &std::path::Path) -> HwEncoderProfile {
    let listing = match Command::new(ffmpeg_path)
        .arg("-hide_banner")
        .arg("-encoders")
        .output()
    {
        Ok(output) => output,
        Err(err) => {
            eprintln!("[encoder] ffmpeg -encoders failed: {err}");
            return HwEncoderProfile::None;
        }
    };
    let listing = String::from_utf8_lossy(&listing.stdout).to_string();
    let listed = |name: &str| listing.contains(name);

    // Per-platform preference order with runtime verification.
    let candidates: &[(HwEncoderProfile, &str)] = if cfg!(target_os = "macos") {
        &[(HwEncoderProfile::VideoToolbox, "h264_videotoolbox")]
    } else if cfg!(target_os = "windows") {
        &[
            (HwEncoderProfile::Nvenc, "h264_nvenc"),
            (HwEncoderProfile::Qsv, "h264_qsv"),
            (HwEncoderProfile::AmfAmd, "h264_amf"),
        ]
    } else if cfg!(target_os = "linux") {
        &[
            (HwEncoderProfile::Nvenc, "h264_nvenc"),
            (HwEncoderProfile::Qsv, "h264_qsv"),
            (HwEncoderProfile::Vaapi, "h264_vaapi"),
        ]
    } else {
        &[]
    };

    for &(profile, h264_encoder) in candidates {
        let hevc_encoder = profile.hevc_encoder();
        if !listed(h264_encoder) || !listed(hevc_encoder) {
            continue;
        }
        // We use both encoders depending on the preset; the profile is only
        // safe if both initialise on this machine.
        let h264_ok = hw_encoder_smoke_test(ffmpeg_path, h264_encoder);
        let hevc_ok = hw_encoder_smoke_test(ffmpeg_path, hevc_encoder);
        if h264_ok && hevc_ok {
            eprintln!("[encoder] verified {h264_encoder} + {hevc_encoder} ({:?})", profile);
            return profile;
        } else {
            eprintln!(
                "[encoder] {:?} unusable (h264_ok={h264_ok}, hevc_ok={hevc_ok})",
                profile
            );
        }
    }
    HwEncoderProfile::None
}

/// Run a one-frame transcode against a null muxer to confirm an encoder
/// actually initialises on the current machine. Returns true on success.
fn hw_encoder_smoke_test(ffmpeg_path: &std::path::Path, encoder: &str) -> bool {
    let status = Command::new(ffmpeg_path)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:r=1:d=1",
            "-c:v",
            encoder,
            "-frames:v",
            "1",
            "-f",
            "null",
            "-",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    matches!(status, Ok(s) if s.success())
}
