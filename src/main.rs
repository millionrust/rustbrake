use gpui::*;
use gpui_component::Root;

use rustbrake::encoder::{HwEncoderProfile, locate_ffmpeg, probe_hw_encoder};
use rustbrake::models::SavedWindowBounds;
use rustbrake::storage::load_saved_state;
use rustbrake::ui::RustbrakeApp;

fn restored_window_bounds(
    saved: Option<SavedWindowBounds>,
    cx: &App,
) -> (Bounds<Pixels>, Option<DisplayId>) {
    let centered = || (Bounds::centered(None, size(px(960.), px(720.)), cx), None);

    let Some(saved) = saved else {
        return centered();
    };
    if saved.width < 200.0 || saved.height < 200.0 {
        return centered();
    }

    let display_id = match saved.display_id {
        Some(saved_id) => {
            match cx
                .displays()
                .into_iter()
                .find(|display| u32::from(display.id()) == saved_id)
            {
                Some(display) => Some(display.id()),
                None => return centered(),
            }
        }
        None => None,
    };

    let bounds = Bounds::new(
        point(px(saved.x), px(saved.y)),
        size(px(saved.width), px(saved.height)),
    );
    (bounds, display_id)
}

fn init_file_logging() {
    let Some(data_dir) = dirs::data_dir() else {
        return;
    };
    let log_dir = data_dir.join("rustbrake");
    if std::fs::create_dir_all(&log_dir).is_err() {
        return;
    }
    let log_path = log_dir.join("rustbrake.log");
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
    else {
        return;
    };
    eprintln!("[main] logging to {}", log_path.display());
    unsafe {
        libc::dup2(std::os::fd::AsRawFd::as_raw_fd(&file), libc::STDERR_FILENO);
    }
    std::mem::forget(file);
}

fn main() {
    init_file_logging();

    std::panic::set_hook(Box::new(|info| {
        eprintln!("=== PANIC ===");
        eprintln!("{info}");
        if let Some(location) = info.location() {
            eprintln!(
                "  at {}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            );
        }
        let bt = std::backtrace::Backtrace::force_capture();
        eprintln!("{bt}");
        eprintln!("=== END PANIC ===");
    }));

    eprintln!("[main] starting rustbrake...");
    let saved_state = load_saved_state().unwrap_or_default();

    // Locate ffmpeg + probe hardware encoder once at startup.
    let (queue_handle, event_rx, hw, ffmpeg_available) = match locate_ffmpeg() {
        Some(path) => {
            eprintln!("[main] ffmpeg: {}", path.display());
            let hw = probe_hw_encoder(&path);
            eprintln!("[main] hw encoder profile: {hw:?}");
            let (handle, rx, _thread) = rustbrake::queue::spawn_worker(path, hw);
            (Some(handle), Some(rx), hw, true)
        }
        None => {
            eprintln!("[main] ffmpeg not found on PATH or in bundle");
            (None, None, HwEncoderProfile::None, false)
        }
    };

    let app = Application::new().with_assets(rustbrake::assets::Assets);

    app.run(move |cx| {
        gpui_component::init(cx);
        gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);

        let initial_state = saved_state.clone();
        let (bounds, restore_display_id) = restored_window_bounds(saved_state.window_bounds, cx);

        // Both moved into the inner closure so the borrow checker sees the
        // captured `event_rx` as moved into a `move` closure.
        let queue_for_view = queue_handle.clone();
        let mut event_rx_slot = event_rx;

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                display_id: restore_display_id,
                titlebar: Some(TitlebarOptions {
                    title: Some("Rustbrake".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(14.), px(14.))),
                }),
                window_min_size: Some(size(px(720.), px(560.))),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    RustbrakeApp::new(
                        initial_state.clone(),
                        queue_for_view.clone(),
                        event_rx_slot.take(),
                        hw,
                        ffmpeg_available,
                        window,
                        cx,
                    )
                });
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .unwrap();

        rustbrake::platform_mac::disable_titlebar_window_drag();

        cx.activate(true);
    });
}
