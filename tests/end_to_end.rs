//! End-to-end integration test against the bundled ffmpeg.
//!
//! Skips itself when no ffmpeg is reachable so CI without a bundled binary
//! doesn't fail. When ffmpeg is around it:
//!   1. Generates a 5-second test clip via `lavfi`.
//!   2. Spawns the rustbrake worker queue.
//!   3. Enqueues a conversion through the Balanced preset → MP4.
//!   4. Waits for the QueueEvent::Finished and asserts the output exists +
//!      is a non-empty MP4.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use rustbrake::encoder::{locate_ffmpeg, probe_hw_encoder};
use rustbrake::models::{Container, Preset};
use rustbrake::queue::{JobSpec, QueueEvent, spawn_worker};

fn generate_sample(ffmpeg: &std::path::Path, dest: &std::path::Path) {
    let status = Command::new(ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=3:size=320x240:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(dest)
        .status()
        .expect("spawn ffmpeg sample-gen");
    assert!(status.success(), "sample generation failed");
}

#[test]
fn converts_a_sample_through_the_queue() {
    let Some(ffmpeg_path) = locate_ffmpeg() else {
        eprintln!("[e2e] no ffmpeg available; skipping");
        return;
    };
    eprintln!("[e2e] using ffmpeg at {}", ffmpeg_path.display());

    let tmp = std::env::temp_dir().join("rustbrake-e2e");
    std::fs::create_dir_all(&tmp).expect("mk tmp dir");
    let input = tmp.join("sample.mov");
    generate_sample(&ffmpeg_path, &input);
    assert!(input.exists());

    let hw = probe_hw_encoder(&ffmpeg_path);
    let (handle, events, _thread) = spawn_worker(ffmpeg_path, hw);

    let output: PathBuf = tmp.join("sample.rustbrake.mp4");
    let _ = std::fs::remove_file(&output);

    handle.enqueue(JobSpec {
        id: 1,
        input: input.clone(),
        output: output.clone(),
        preset: Preset::Balanced,
        container: Container::Mp4,
    });

    let deadline = Instant::now() + Duration::from_secs(60);
    let mut finished = false;
    while Instant::now() < deadline {
        match events.recv_timeout(Duration::from_millis(500)) {
            Ok(QueueEvent::Finished(1)) => {
                finished = true;
                break;
            }
            Ok(QueueEvent::Failed { id, error }) => {
                panic!("job {id} failed: {error}");
            }
            Ok(_other) => {}
            Err(_) => continue,
        }
    }

    assert!(finished, "conversion did not finish within 60s");
    assert!(output.exists(), "output file does not exist: {}", output.display());
    let size = std::fs::metadata(&output).unwrap().len();
    assert!(size > 1024, "output suspiciously small: {size} bytes");
}
