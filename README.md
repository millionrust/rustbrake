# Rustbrake

A simple, fast, cross-platform video converter. Drop in a video, pick one of four presets, get a smaller file out. No 50-tab settings dialog — that's HandBrake's job.

![Windows](https://img.shields.io/badge/platform-Windows-lightgrey)
![macOS](https://img.shields.io/badge/platform-macOS-lightgrey)
![Linux](https://img.shields.io/badge/platform-Linux-lightgrey)
![Rust](https://img.shields.io/badge/language-Rust-orange)
![License](https://img.shields.io/badge/license-MIT-blue)
![Status](https://img.shields.io/badge/status-early%20alpha-yellow)

---

## What you get

Pick files (or drop them in if your platform supports OS file drop), choose a preset, click Convert. That's it.

The four presets are:

- **Small** — heavy compression, smallest file. Good for sharing over chat or email.
- **Balanced** *(default)* — sensible quality/size trade-off. Most users want this.
- **High quality** — minimal quality loss, larger files. Good for archival.
- **Phone** — 1080p cap, H.264 for universal device compatibility.

Behind the scenes Rustbrake uses FFmpeg with hardware acceleration when available (VideoToolbox on macOS, NVENC/QSV on Windows/Linux), falling back to software x264/x265.

Files convert to a sibling file with a `.rustbrake.<ext>` suffix — so `holiday.mov` becomes `holiday.rustbrake.mp4` in the same folder. The output container is picked separately (MP4, MKV, WebM, MOV); the preset only controls codec and quality.

## Why

HandBrake is powerful but its UI is dense with technical detail — codec profiles, bitrate ladders, x264 tune flags, audio mix-down matrices — that a normal user doesn't want to think about. Rustbrake is the 90% case in one screen.

## Status

Early alpha. Single-window single-screen app, serial job queue, MP4/MKV/WebM/MOV output.

Not yet:
- OS-level drag-and-drop from the file manager (GPUI limitation; tracked upstream)
- Preview pane / scrubber
- Subtitle handling
- Per-track audio selection
- AV1 output

## Build and run

```bash
cargo run            # debug; --release for performance testing
```

For real conversions Rustbrake needs an `ffmpeg` binary. In development it falls back to whatever `ffmpeg` is on `PATH`. For packaged builds the binary is bundled at `assets/ffmpeg/<os>-<arch>/ffmpeg`; see [docs/building.md](docs/building.md).

## License

MIT
