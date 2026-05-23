//! Background queue runner.
//!
//! A single OS thread owns the running `ffmpeg` process and the queue. The UI
//! talks to it over a pair of mpsc channels:
//!   - `Command` from UI → worker (enqueue, cancel, shutdown)
//!   - `Event` from worker → UI (started, progress, done, error)
//!
//! Jobs run strictly one at a time. Cancelling the running job kills the
//! child; cancelling a queued job removes it. The worker exits cleanly when
//! its command receiver is dropped or it receives `Shutdown`.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{ChildStderr, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::encoder::{ProgressEvent, build_args, parse_duration_line, parse_progress_line};
use crate::encoder::ffmpeg::HwEncoderProfile;
use crate::models::{Container, Preset};

pub type JobId = u64;

#[derive(Clone, Debug)]
pub struct JobSpec {
    pub id: JobId,
    pub input: PathBuf,
    pub output: PathBuf,
    pub preset: Preset,
    pub container: Container,
}

#[derive(Debug)]
#[allow(dead_code)]
pub enum QueueCommand {
    Enqueue(JobSpec),
    Cancel(JobId),
    /// Tear down the worker; sent on app exit. Currently unused because the
    /// worker thread is detached and the process exit kills it anyway.
    Shutdown,
}

#[derive(Clone, Debug)]
pub enum QueueEvent {
    Started(JobId),
    Progress { id: JobId, fraction: f32 },
    Finished(JobId),
    Failed { id: JobId, error: String },
    Cancelled(JobId),
}

/// Handle returned to the UI. Cloneable for use across UI callbacks.
#[derive(Clone)]
pub struct QueueHandle {
    sender: Sender<QueueCommand>,
    cancel_flag: Arc<Mutex<Option<JobId>>>,
}

impl QueueHandle {
    pub fn enqueue(&self, job: JobSpec) {
        let _ = self.sender.send(QueueCommand::Enqueue(job));
    }

    pub fn cancel(&self, id: JobId) {
        // Set the cancel flag for the running job so the worker's loop can
        // pick it up even before we drain the channel.
        if let Ok(mut guard) = self.cancel_flag.lock() {
            *guard = Some(id);
        }
        let _ = self.sender.send(QueueCommand::Cancel(id));
    }

    #[allow(dead_code)]
    pub fn shutdown(&self) {
        let _ = self.sender.send(QueueCommand::Shutdown);
    }
}

/// Spawn the worker thread. The caller keeps `events` (the receiver) and
/// polls it from the UI tick.
pub fn spawn_worker(
    ffmpeg_path: PathBuf,
    hw: HwEncoderProfile,
) -> (QueueHandle, Receiver<QueueEvent>, JoinHandle<()>) {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<QueueCommand>();
    let (evt_tx, evt_rx) = std::sync::mpsc::channel::<QueueEvent>();
    let cancel_flag = Arc::new(Mutex::new(None::<JobId>));

    let handle = {
        let cancel_flag = cancel_flag.clone();
        thread::Builder::new()
            .name("rustbrake-queue".into())
            .spawn(move || worker_main(ffmpeg_path, hw, cmd_rx, evt_tx, cancel_flag))
            .expect("spawn queue worker")
    };

    (
        QueueHandle {
            sender: cmd_tx,
            cancel_flag,
        },
        evt_rx,
        handle,
    )
}

fn worker_main(
    ffmpeg_path: PathBuf,
    hw: HwEncoderProfile,
    cmd_rx: Receiver<QueueCommand>,
    evt_tx: Sender<QueueEvent>,
    cancel_flag: Arc<Mutex<Option<JobId>>>,
) {
    let mut queue: VecDeque<JobSpec> = VecDeque::new();
    let mut shutdown = false;

    while !shutdown {
        // Drain commands non-blockingly so a cancel that arrives while we're
        // idle is picked up immediately.
        loop {
            match cmd_rx.try_recv() {
                Ok(QueueCommand::Enqueue(job)) => queue.push_back(job),
                Ok(QueueCommand::Cancel(id)) => {
                    queue.retain(|j| j.id != id);
                    let _ = evt_tx.send(QueueEvent::Cancelled(id));
                }
                Ok(QueueCommand::Shutdown) => {
                    shutdown = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    shutdown = true;
                    break;
                }
            }
        }
        if shutdown {
            break;
        }

        // Run the next queued job to completion (or until cancelled).
        if let Some(job) = queue.pop_front() {
            let job_id = job.id;
            let _ = evt_tx.send(QueueEvent::Started(job_id));
            match run_one(
                &ffmpeg_path,
                hw,
                job,
                &evt_tx,
                &cmd_rx,
                &cancel_flag,
                &mut queue,
            ) {
                Ok(RunOutcome::Completed) => {
                    let _ = evt_tx.send(QueueEvent::Finished(job_id));
                }
                Ok(RunOutcome::Cancelled) => {
                    let _ = evt_tx.send(QueueEvent::Cancelled(job_id));
                }
                Ok(RunOutcome::ShutdownRequested) => {
                    let _ = evt_tx.send(QueueEvent::Cancelled(job_id));
                    shutdown = true;
                }
                Err(err) => {
                    let _ = evt_tx.send(QueueEvent::Failed {
                        id: job_id,
                        error: err,
                    });
                }
            }
        } else {
            // Idle — block waiting for the next command.
            match cmd_rx.recv() {
                Ok(QueueCommand::Enqueue(job)) => queue.push_back(job),
                Ok(QueueCommand::Cancel(id)) => {
                    let _ = evt_tx.send(QueueEvent::Cancelled(id));
                }
                Ok(QueueCommand::Shutdown) | Err(_) => shutdown = true,
            }
        }
    }
}

enum RunOutcome {
    Completed,
    Cancelled,
    ShutdownRequested,
}

fn run_one(
    ffmpeg_path: &std::path::Path,
    hw: HwEncoderProfile,
    job: JobSpec,
    evt_tx: &Sender<QueueEvent>,
    cmd_rx: &Receiver<QueueCommand>,
    cancel_flag: &Arc<Mutex<Option<JobId>>>,
    queue: &mut VecDeque<JobSpec>,
) -> Result<RunOutcome, String> {
    let args = build_args(&job.input, &job.output, job.preset, job.container, hw)?;

    let mut child = Command::new(ffmpeg_path)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn ffmpeg: {e}"))?;

    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "ffmpeg stderr handle missing".to_string())?;

    // Drain stderr on a background thread so progress events flow regardless
    // of how the main worker thread is doing.
    let (line_tx, line_rx) = std::sync::mpsc::channel::<String>();
    let stderr_thread = thread::Builder::new()
        .name("rustbrake-ffmpeg-stderr".into())
        .spawn(move || drain_stderr(stderr, line_tx))
        .expect("spawn stderr reader");

    let mut total_duration: Option<Duration> = None;
    let mut last_reported = -1.0_f32;
    // Keep the most recent diagnostic lines so a failure can report them.
    let mut recent_lines: std::collections::VecDeque<String> =
        std::collections::VecDeque::with_capacity(32);

    loop {
        // Check for cancel / shutdown commands without blocking.
        let mut should_cancel = false;
        if let Ok(guard) = cancel_flag.lock() {
            if *guard == Some(job.id) {
                should_cancel = true;
            }
        }
        loop {
            match cmd_rx.try_recv() {
                Ok(QueueCommand::Enqueue(job)) => queue.push_back(job),
                Ok(QueueCommand::Cancel(id)) => {
                    if id == job.id {
                        should_cancel = true;
                    } else {
                        queue.retain(|j| j.id != id);
                        let _ = evt_tx.send(QueueEvent::Cancelled(id));
                    }
                }
                Ok(QueueCommand::Shutdown) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stderr_thread.join();
                    return Ok(RunOutcome::ShutdownRequested);
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        if should_cancel {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_thread.join();
            if let Ok(mut guard) = cancel_flag.lock() {
                if *guard == Some(job.id) {
                    *guard = None;
                }
            }
            return Ok(RunOutcome::Cancelled);
        }

        // Drain available stderr lines.
        let mut got_lines = false;
        loop {
            match line_rx.try_recv() {
                Ok(line) => {
                    got_lines = true;
                    if total_duration.is_none() {
                        if let Some(d) = parse_duration_line(&line) {
                            total_duration = Some(d);
                        }
                    }
                    // Hold the last 32 lines so we can include them in any
                    // failure message — ffmpeg writes real error text here.
                    if recent_lines.len() == 32 {
                        recent_lines.pop_front();
                    }
                    recent_lines.push_back(line.clone());

                    if let Some(event) = parse_progress_line(&line, total_duration) {
                        match event {
                            ProgressEvent::Fraction(f) => {
                                if (f - last_reported).abs() >= 0.005 {
                                    last_reported = f;
                                    let _ = evt_tx.send(QueueEvent::Progress {
                                        id: job.id,
                                        fraction: f,
                                    });
                                }
                            }
                            ProgressEvent::End => {}
                            ProgressEvent::Field { .. } => {}
                        }
                    }
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }

        // Has the child finished?
        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = stderr_thread.join();
                // Final drain.
                while let Ok(line) = line_rx.try_recv() {
                    if total_duration.is_none() {
                        if let Some(d) = parse_duration_line(&line) {
                            total_duration = Some(d);
                        }
                    }
                    let _ = parse_progress_line(&line, total_duration);
                }
                if status.success() {
                    let _ = evt_tx.send(QueueEvent::Progress {
                        id: job.id,
                        fraction: 1.0,
                    });
                    return Ok(RunOutcome::Completed);
                } else {
                    // Include the tail of ffmpeg's stderr so the user sees
                    // the real error, not just an exit code.
                    let tail: Vec<&str> = recent_lines
                        .iter()
                        .filter(|l| !l.trim().is_empty() && !l.contains('='))
                        .rev()
                        .take(4)
                        .map(|s| s.as_str())
                        .collect();
                    let detail = if tail.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", tail.into_iter().rev().collect::<Vec<_>>().join(" \u{2192} "))
                    };
                    return Err(format!("ffmpeg exited with status {status}{detail}"));
                }
            }
            Ok(None) => {
                if !got_lines {
                    // Avoid busy looping while ffmpeg is quiet.
                    thread::sleep(Duration::from_millis(80));
                }
            }
            Err(err) => return Err(format!("ffmpeg wait failed: {err}")),
        }
    }
}

fn drain_stderr(stderr: ChildStderr, tx: Sender<String>) {
    let reader = BufReader::new(stderr);
    for line in reader.lines() {
        match line {
            Ok(line) => {
                if tx.send(line).is_err() {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}
