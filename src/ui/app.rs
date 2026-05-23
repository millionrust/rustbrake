//! The single-screen Rustbrake UI. One window, one view.
//!
//! State here is intentionally flat: a vector of jobs, the currently selected
//! preset and container, plus a status / error string for transient banners.
//! Everything else lives in `SavedState`.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::{ActiveTheme as _, Disableable, IconName, Sizable as _, h_flex, v_flex};
use rfd::AsyncFileDialog;

use crate::encoder::{HwEncoderProfile, output_path_for};
use crate::models::{Container, Preset, SavedState};
use crate::queue::{JobId, JobSpec, QueueEvent, QueueHandle};
use crate::storage::save_saved_state;
use crate::ui::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Queued,
    Running,
    Done,
    Error,
    Cancelled,
}

#[derive(Clone)]
pub struct JobRow {
    pub id: JobId,
    pub input: PathBuf,
    pub output: PathBuf,
    pub preset: Preset,
    pub container: Container,
    pub status: JobStatus,
    pub progress: f32,
    pub error: Option<String>,
}

impl JobRow {
    fn input_label(&self) -> SharedString {
        self.input
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.input.display().to_string())
            .into()
    }
}

pub struct RustbrakeApp {
    saved: SavedState,
    jobs: Vec<JobRow>,
    next_job_id: JobId,
    queue: Option<QueueHandle>,
    event_rx: Option<Receiver<QueueEvent>>,
    hw: HwEncoderProfile,
    ffmpeg_available: bool,
    status_message: String,
    error_message: String,
}

impl RustbrakeApp {
    pub fn new(
        saved: SavedState,
        queue: Option<QueueHandle>,
        event_rx: Option<Receiver<QueueEvent>>,
        hw: HwEncoderProfile,
        ffmpeg_available: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let status_message = if !ffmpeg_available {
            "FFmpeg not found. Install it with `brew install ffmpeg` (macOS), `apt install ffmpeg` (Linux), or download from ffmpeg.org.".to_string()
        } else if hw == HwEncoderProfile::None {
            "Ready. Using software encoder (no hardware acceleration available).".to_string()
        } else {
            format!("Ready. Hardware encoder: {hw:?}.")
        };

        // Pump queue events into the view ~30 fps.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(32))
                    .await;
                if cx
                    .update(|_window, cx| {
                        let _ = this.update(cx, |app, cx| {
                            app.process_events(cx);
                        });
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        Self {
            saved,
            jobs: Vec::new(),
            next_job_id: 1,
            queue,
            event_rx,
            hw,
            ffmpeg_available,
            status_message,
            error_message: String::new(),
        }
    }

    fn process_events(&mut self, cx: &mut Context<Self>) {
        // Drain into a Vec first so we can drop the immutable borrow on
        // `self.event_rx` before taking the mutable borrows below.
        let mut events = Vec::new();
        if let Some(rx) = &self.event_rx {
            while let Ok(event) = rx.try_recv() {
                events.push(event);
            }
        }
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                QueueEvent::Started(id) => {
                    if let Some(row) = self.find_job_mut(id) {
                        row.status = JobStatus::Running;
                        row.error = None;
                    }
                }
                QueueEvent::Progress { id, fraction } => {
                    if let Some(row) = self.find_job_mut(id) {
                        row.progress = fraction;
                    }
                }
                QueueEvent::Finished(id) => {
                    if let Some(row) = self.find_job_mut(id) {
                        row.status = JobStatus::Done;
                        row.progress = 1.0;
                    }
                }
                QueueEvent::Failed { id, error } => {
                    if let Some(row) = self.find_job_mut(id) {
                        row.status = JobStatus::Error;
                        row.error = Some(error);
                    }
                }
                QueueEvent::Cancelled(id) => {
                    if let Some(row) = self.find_job_mut(id) {
                        row.status = JobStatus::Cancelled;
                    }
                }
            }
        }
        cx.notify();
    }

    fn find_job_mut(&mut self, id: JobId) -> Option<&mut JobRow> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }

    pub(crate) fn pick_files(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self.saved.last_input_dir.clone();
        cx.spawn(async move |this, cx| {
            let mut dialog = AsyncFileDialog::new()
                .set_title("Choose videos to convert")
                .add_filter(
                    "Video",
                    &[
                        "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg",
                        "ts", "mts", "3gp", "vob",
                    ],
                );
            if let Some(dir) = start_dir {
                dialog = dialog.set_directory(dir);
            }
            let Some(files) = dialog.pick_files().await else {
                return;
            };
            let paths: Vec<PathBuf> = files.into_iter().map(|f| f.path().to_path_buf()).collect();
            let _ = cx.update(|cx| {
                let _ = this.update(cx, |app, cx| {
                    app.add_inputs(paths, cx);
                });
            });
        })
        .detach();
    }

    fn add_inputs(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(first) = paths.first() {
            if let Some(parent) = first.parent() {
                self.saved.last_input_dir = Some(parent.to_path_buf());
            }
        }
        for path in paths {
            let id = self.next_job_id;
            self.next_job_id += 1;
            let output = output_path_for(&path, self.saved.container);
            self.jobs.push(JobRow {
                id,
                input: path,
                output,
                preset: self.saved.preset,
                container: self.saved.container,
                status: JobStatus::Queued,
                progress: 0.0,
                error: None,
            });
        }
        self.persist();
        cx.notify();
    }

    fn remove_job(&mut self, id: JobId, cx: &mut Context<Self>) {
        if let Some(row) = self.jobs.iter().find(|j| j.id == id) {
            if matches!(row.status, JobStatus::Running) {
                if let Some(q) = &self.queue {
                    q.cancel(id);
                }
            }
        }
        self.jobs.retain(|j| j.id != id);
        cx.notify();
    }

    fn convert_all(&mut self, cx: &mut Context<Self>) {
        if !self.ffmpeg_available {
            self.error_message = "FFmpeg not found — can't run conversions.".into();
            cx.notify();
            return;
        }
        let Some(queue) = self.queue.clone() else {
            self.error_message = "Encoder is not initialized.".into();
            cx.notify();
            return;
        };
        let mut queued_any = false;
        for row in &mut self.jobs {
            if matches!(row.status, JobStatus::Queued | JobStatus::Cancelled | JobStatus::Error) {
                row.status = JobStatus::Queued;
                row.progress = 0.0;
                row.error = None;
                // Recompute output in case the user changed container.
                row.output = output_path_for(&row.input, row.container);
                queue.enqueue(JobSpec {
                    id: row.id,
                    input: row.input.clone(),
                    output: row.output.clone(),
                    preset: row.preset,
                    container: row.container,
                });
                queued_any = true;
            }
        }
        if queued_any {
            self.error_message.clear();
        }
        cx.notify();
    }

    fn set_preset(&mut self, preset: Preset, cx: &mut Context<Self>) {
        self.saved.preset = preset;
        // Apply to any not-yet-running jobs so the UI matches user intent.
        for row in &mut self.jobs {
            if matches!(row.status, JobStatus::Queued | JobStatus::Error | JobStatus::Cancelled) {
                row.preset = preset;
            }
        }
        self.persist();
        cx.notify();
    }

    fn set_container(&mut self, container: Container, cx: &mut Context<Self>) {
        self.saved.container = container;
        for row in &mut self.jobs {
            if matches!(row.status, JobStatus::Queued | JobStatus::Error | JobStatus::Cancelled) {
                row.container = container;
                row.output = output_path_for(&row.input, container);
            }
        }
        self.persist();
        cx.notify();
    }

    fn persist(&self) {
        if let Err(err) = save_saved_state(&self.saved) {
            eprintln!("[ui] save_saved_state failed: {err}");
        }
    }

    fn render_chrome(&self) -> impl IntoElement {
        h_flex()
            .id("chrome")
            .h(px(theme::CHROME_HEIGHT))
            .w_full()
            .px(px(16.))
            .items_center()
            .justify_between()
            .bg(theme::chrome_bg())
            .border_b_1()
            .border_color(theme::border_subtle())
            .child(
                // On macOS the OS draws traffic lights inside this region;
                // leave room for them with a left inset.
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .ml(px(if cfg!(target_os = "macos") { 64. } else { 0. }))
                            .text_color(theme::text_main())
                            .child("Rustbrake"),
                    )
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .text_size(px(12.))
                            .child(SharedString::from(format!("{:?}", self.hw))),
                    ),
            )
    }

    fn render_files(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_color(theme::text_main())
                    .text_size(px(15.))
                    .child("Files"),
            )
            .child(
                Button::new("add-files")
                    .icon(IconName::Plus)
                    .label("Add files")
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.pick_files(window, cx);
                    })),
            );

        let list = if self.jobs.is_empty() {
            div()
                .w_full()
                .h(px(140.))
                .rounded(px(theme::CARD_RADIUS))
                .border_1()
                .border_color(theme::border_subtle())
                .bg(theme::panel_bg())
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::text_muted())
                .child("No files yet. Click \u{201c}Add files\u{201d} to get started.")
                .into_any_element()
        } else {
            let mut col = v_flex()
                .w_full()
                .gap_2()
                .rounded(px(theme::CARD_RADIUS))
                .border_1()
                .border_color(theme::border_subtle())
                .bg(theme::panel_bg())
                .p_2();
            for row in &self.jobs {
                col = col.child(self.render_job_row(row, cx));
            }
            col.into_any_element()
        };

        v_flex().w_full().gap_3().child(header).child(list)
    }

    fn render_job_row(&self, row: &JobRow, cx: &mut Context<Self>) -> impl IntoElement {
        let status_text: SharedString = match row.status {
            JobStatus::Queued => "Queued".into(),
            JobStatus::Running => format!("{:>3.0}%", row.progress * 100.0).into(),
            JobStatus::Done => "Done".into(),
            JobStatus::Error => row
                .error
                .clone()
                .map(SharedString::from)
                .unwrap_or_else(|| "Error".into()),
            JobStatus::Cancelled => "Cancelled".into(),
        };

        let status_color = match row.status {
            JobStatus::Done => theme::success(),
            JobStatus::Error => theme::danger(),
            JobStatus::Cancelled => theme::text_muted(),
            JobStatus::Running => theme::accent(),
            JobStatus::Queued => theme::text_muted(),
        };

        let progress_bar = if matches!(row.status, JobStatus::Running | JobStatus::Done) {
            let filled = row.progress.clamp(0.0, 1.0);
            Some(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(theme::progress_track())
                    .child(
                        div()
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(if matches!(row.status, JobStatus::Done) {
                                theme::success()
                            } else {
                                theme::accent()
                            })
                            .w(gpui::relative(filled)),
                    ),
            )
        } else {
            None
        };

        let row_id = row.id;
        v_flex()
            .id(("job-row", row.id as usize))
            .w_full()
            .gap_1()
            .p_3()
            .rounded(px(8.))
            .bg(theme::card_bg())
            .hover(|s| s.bg(theme::card_hover()))
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_color(theme::text_main())
                                    .text_size(px(14.))
                                    .child(row.input_label()),
                            )
                            .child(
                                div()
                                    .text_color(theme::text_muted())
                                    .text_size(px(11.))
                                    .child(SharedString::from(format!(
                                        "{} \u{2192} {} \u{00b7} {}",
                                        row.preset.label(),
                                        row.container.label(),
                                        row.output
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default()
                                    ))),
                            ),
                    )
                    .child(
                        div()
                            .text_color(status_color)
                            .text_size(px(12.))
                            .child(status_text),
                    )
                    .child(
                        Button::new(("remove", row.id as usize))
                            .icon(IconName::Close)
                            .ghost()
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_job(row_id, cx);
                            })),
                    ),
            )
            .when_some(progress_bar, |this, bar| this.child(bar))
    }

    fn render_presets(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = h_flex().gap_2();
        for preset in Preset::ALL {
            let is_active = preset == self.saved.preset;
            let mut button = Button::new(("preset", preset as usize))
                .label(preset.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.set_preset(preset, cx);
                }));
            if is_active {
                button = button.primary();
            }
            row = row.child(button);
        }
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_color(theme::text_main())
                    .text_size(px(15.))
                    .child("Preset"),
            )
            .child(row)
            .child(
                div()
                    .text_color(theme::text_muted())
                    .text_size(px(12.))
                    .child(SharedString::from(self.saved.preset.description())),
            )
    }

    fn render_containers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = h_flex().gap_2();
        for container in Container::ALL {
            let is_active = container == self.saved.container;
            let mut button = Button::new(("container", container as usize))
                .label(container.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.set_container(container, cx);
                }));
            if is_active {
                button = button.primary();
            }
            row = row.child(button);
        }
        v_flex()
            .gap_2()
            .child(
                div()
                    .text_color(theme::text_main())
                    .text_size(px(15.))
                    .child("Output container"),
            )
            .child(row)
    }

    fn render_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let any_actionable = self.jobs.iter().any(|j| {
            matches!(
                j.status,
                JobStatus::Queued | JobStatus::Error | JobStatus::Cancelled
            )
        });
        h_flex()
            .w_full()
            .items_center()
            .justify_end()
            .child(
                Button::new("convert")
                    .label("Convert")
                    .primary()
                    .disabled(!any_actionable || !self.ffmpeg_available)
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.convert_all(cx);
                    })),
            )
    }

    fn render_status(&self) -> impl IntoElement {
        let (text, color): (String, _) = if !self.error_message.is_empty() {
            (self.error_message.clone(), theme::danger())
        } else {
            (self.status_message.clone(), theme::text_muted())
        };
        div()
            .w_full()
            .text_size(px(12.))
            .text_color(color)
            .child(SharedString::from(text))
    }
}

impl gpui::Render for RustbrakeApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(theme::APP_PADDING))
            .py(px(theme::APP_PADDING))
            .gap(px(20.))
            .child(self.render_files(cx))
            .child(self.render_presets(cx))
            .child(self.render_containers(cx))
            .child(self.render_actions(cx))
            .child(div().flex_1())
            .child(self.render_status());

        div()
            .id("app-root")
            .size_full()
            .relative()
            .bg(theme::app_bg())
            .font_family(cx.theme().font_family.clone())
            .text_color(theme::text_main())
            .child(
                v_flex()
                    .size_full()
                    .child(self.render_chrome())
                    .child(body),
            )
    }
}

