//! Parse `ffmpeg -progress pipe:2` key=value lines.
//!
//! ffmpeg emits a block of key=value pairs every few seconds, terminated by a
//! `progress=continue` (or `progress=end`) line. We track `out_time_us` to
//! compute a fraction against the input duration, plus best-effort `speed=`.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum ProgressEvent {
    /// A `key=value` line that doesn't advance the fraction by itself.
    /// We expose it anyway in case callers want speed/bitrate.
    Field { key: String, value: String },
    /// A fractional update derived from out_time_us / total_duration.
    Fraction(f32),
    /// `progress=end` — the encoder reports it has finished writing.
    End,
}

/// Parse a single `key=value` line from ffmpeg's progress pipe. Returns
/// `None` for empty lines or malformed input.
///
/// The caller is responsible for tracking `total_duration` and computing
/// fractions; this just decodes one line.
pub fn parse_progress_line(line: &str, total_duration: Option<Duration>) -> Option<ProgressEvent> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    let value = value.trim();

    match key {
        "progress" => match value {
            "end" => Some(ProgressEvent::End),
            _ => None,
        },
        "out_time_us" | "out_time_ms" => {
            // ffmpeg older builds report out_time_ms even though the value
            // is microseconds; both keys carry microseconds in modern builds.
            let micros: u64 = value.parse().ok()?;
            let total = total_duration?;
            let total_micros = total.as_micros() as u64;
            if total_micros == 0 {
                return None;
            }
            let frac = (micros as f64 / total_micros as f64).clamp(0.0, 1.0) as f32;
            Some(ProgressEvent::Fraction(frac))
        }
        _ => Some(ProgressEvent::Field {
            key: key.to_string(),
            value: value.to_string(),
        }),
    }
}

/// Parse `ffprobe`-style or `ffmpeg -i` style `Duration: 00:01:23.45` lines.
/// Returns a Duration when one is found. Tolerant of leading whitespace and
/// surrounding text.
pub fn parse_duration_line(line: &str) -> Option<Duration> {
    let idx = line.find("Duration:")?;
    let after = &line[idx + "Duration:".len()..];
    let token = after.trim_start();
    let end = token
        .find(|c: char| !(c.is_ascii_digit() || c == ':' || c == '.'))
        .unwrap_or(token.len());
    let stamp = &token[..end];
    parse_hms(stamp)
}

fn parse_hms(s: &str) -> Option<Duration> {
    let mut parts = s.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let secs_str = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let secs: f64 = secs_str.parse().ok()?;
    let total = h as f64 * 3600.0 + m as f64 * 60.0 + secs;
    if total.is_finite() && total >= 0.0 {
        Some(Duration::from_secs_f64(total))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_end() {
        assert_eq!(parse_progress_line("progress=end", None), Some(ProgressEvent::End));
    }

    #[test]
    fn parses_fraction_against_total() {
        let total = Some(Duration::from_secs(10));
        let line = "out_time_us=5000000";
        match parse_progress_line(line, total).unwrap() {
            ProgressEvent::Fraction(f) => assert!((f - 0.5).abs() < 1e-3),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn parses_duration() {
        let d = parse_duration_line("  Duration: 00:01:23.45, start: 0").unwrap();
        assert_eq!(d.as_millis(), 83_450);
    }

    #[test]
    fn unknown_keys_passthrough() {
        match parse_progress_line("speed=1.42x", None).unwrap() {
            ProgressEvent::Field { key, value } => {
                assert_eq!(key, "speed");
                assert_eq!(value, "1.42x");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
}
