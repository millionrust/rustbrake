# Building & packaging Rustbrake

Rustbrake is a single `cargo` binary plus a bundled `ffmpeg` binary. For development you can lean on whatever `ffmpeg` is on `PATH`. For release builds the `ffmpeg` binary needs to be placed under `assets/ffmpeg/<os>-<arch>/` before bundling.

## Development

```bash
cargo run            # debug
cargo run --release  # release optimisations on top of debug-friendly logs
cargo test           # unit tests for progress parsing etc.
```

If `ffmpeg` is on your `PATH`, the app picks it up automatically and the status line reports which hardware encoder it found. On macOS:

```bash
brew install ffmpeg
```

On Debian/Ubuntu:

```bash
sudo apt install ffmpeg
```

## Bundling FFmpeg for release

`src/encoder/ffmpeg.rs::locate_ffmpeg` looks for `ffmpeg` (or `ffmpeg.exe` on Windows) in this order:

1. `<exe-dir>/assets/ffmpeg/<platform>/ffmpeg` next to the packaged binary.
2. `assets/ffmpeg/<platform>/ffmpeg` relative to the project root (dev builds).
3. `ffmpeg` on `PATH`.

Where `<platform>` is one of:

- `macos-arm64`
- `macos-x64`
- `linux-arm64`
- `linux-x64`
- `windows-x64`

Place a self-contained `ffmpeg` build in the matching directory before running `cargo bundle`.

Suggested sources:

- **macOS**: <https://evermeet.cx/ffmpeg/> (universal2 or arch-specific static)
- **Linux**: <https://johnvansickle.com/ffmpeg/> (static, gpl)
- **Windows**: <https://www.gyan.dev/ffmpeg/builds/> (full, shared or static)

LGPL-only is enough for what Rustbrake invokes (H.264 / HEVC via the libx264/libx265 GPL builds is also fine for personal/internal builds — review the licence if you distribute the bundle).

## Packaging

macOS `.app` and Linux `.deb` / `.rpm` are produced via [`cargo-bundle`](https://github.com/burtonageo/cargo-bundle):

```bash
cargo install cargo-bundle
cargo bundle --release
```

Windows `.msi` packaging needs WiX or [`cargo-wix`](https://volks73.github.io/cargo-wix/):

```bash
cargo install cargo-wix
cargo wix --no-build --nocapture
```
