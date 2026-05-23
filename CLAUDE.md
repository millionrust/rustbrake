# Rustbrake

Simple, fast, cross-platform video converter built with `gpui` and `gpui-component`, shelling out to a bundled `ffmpeg` binary.

The product thesis: HandBrake's 50-preset configurability is the wrong default for normal users. Rustbrake is four presets, one container picker, a queue, and a Convert button.

## Current product shape

- Single-window single-screen app.
- Add files via picker (`rfd`); OS-level drop from the file manager is on the wishlist but GPUI 0.2.2 doesn't expose external file drops yet.
- Four presets: `Small`, `Balanced` (default), `HighQuality`, `Phone`. They map to (codec, CRF/QP, max-resolution) tuples in `src/encoder/preset.rs`.
- Output container is chosen separately (MP4 / MKV / WebM / MOV). Codec ↔ container compatibility is validated before queueing.
- Output written next to input as `<stem>.rustbrake.<ext>`.
- Hardware encoding auto-detected once at startup (`ffmpeg -hide_banner -hwaccels`). Picks the best available per platform: VideoToolbox on macOS, NVENC/QSV/VAAPI on Linux/Windows. Falls back to `libx264`/`libx265`.
- Serial job queue. One conversion runs at a time; per-job progress driven by parsing `-progress pipe:2` output from `ffmpeg`.

## Important architecture

- [src/main.rs](src/main.rs)
  - Bootstraps GPUI, redirects stderr to a log file, restores saved window bounds, registers the embedded asset source, opens the main window. Mirrors `termirust` structure.
- [src/platform_mac.rs](src/platform_mac.rs)
  - Disables OS auto window-drag in the title-bar zone so our chrome stays clickable, plus a `start_window_drag` helper.
- [src/assets.rs](src/assets.rs)
  - Embedded SVG icon source.
- [src/models.rs](src/models.rs)
  - Persistent state: `SavedWindowBounds`, preset/container preferences, last-used output suffix.
- [src/storage.rs](src/storage.rs)
  - Loads / saves state JSON in the platform data directory.
- [src/encoder/mod.rs](src/encoder/mod.rs)
  - `ffmpeg` binary locator (bundled → `PATH`), preset/container → arg builder, child process spawn, stderr progress parser, hardware encoder probe.
- [src/queue.rs](src/queue.rs)
  - Serial job runner. Jobs come in on an `mpsc` channel; progress/done/error events flow back the same way.
- [src/ui/mod.rs](src/ui/mod.rs) → [src/ui/app.rs](src/ui/app.rs)
  - The single-screen UI: chrome with traffic lights + window title, file list with per-row progress, preset segmented control, container dropdown, primary Convert button.
- [src/ui/theme.rs](src/ui/theme.rs)
  - Color and layout constants.

## State model notes

- A `Job` owns one input path, the chosen `Preset` and `Container`, an internal status (`Queued` → `Running` → `Done` | `Error` | `Cancelled`), and a 0.0..1.0 progress fraction.
- The queue runs strictly serially. Cancelling the running job kills its `ffmpeg` child; cancelling a queued job just removes it.
- Window bounds + display id are persisted in `state.json` and reapplied on next launch (same approach as termirust).

## Build and run

```bash
cargo fmt
cargo check
cargo run            # debug; --release for performance testing
```

Dev runs use system `ffmpeg` (from `PATH`). For packaged builds, drop a static `ffmpeg` binary into `assets/ffmpeg/<os>-<arch>/ffmpeg` (or `ffmpeg.exe` on Windows) before `cargo bundle`.

Runtime logs go to `<data dir>/rustbrake/rustbrake.log`, truncated each launch.

## Known implementation limits

- One conversion at a time. Parallel jobs are a future option.
- No subtitle/chapter passthrough yet — streams are dropped silently.
- No preview/scrubber. The app is for "convert this file" not "edit this file".
- OS-level file drag-and-drop from the file manager is not implemented (GPUI 0.2.2 doesn't expose external drops). Use the picker.
