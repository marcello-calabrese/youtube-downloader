//! Reading yt-dlp's progress lines (rules R24 and R25).

use crate::media::format_duration;

const VIDEO_LABEL: &str = "Downloading video";
const AUDIO_LABEL: &str = "Downloading audio";
const FINISHING_LABEL: &str = "Finishing";

/// How far a download is.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// Overall progress from 0.0 to 1.0.
    pub fraction: Option<f32>,
    /// What is happening now.
    pub label: &'static str,
    /// Bytes per second.
    pub speed: Option<f64>,
    /// Seconds left.
    pub eta: Option<u64>,
}

impl Progress {
    /// The progress report sent once the file is in place.
    pub(crate) fn done() -> Self {
        Self {
            fraction: Some(1.0),
            label: FINISHING_LABEL,
            speed: None,
            eta: None,
        }
    }

    /// Percent, speed and time left, such as `42% - 5.5 MB/s - 0:12 left`.
    ///
    /// # Returns
    /// The known parts joined with ` - `; empty while finishing.
    pub fn detail(&self) -> String {
        if self.label == FINISHING_LABEL {
            return String::new();
        }
        let mut parts = Vec::with_capacity(3);
        if let Some(fraction) = self.fraction {
            // The small addition hides float error, so that 0.85 reads as 85%, not 84%.
            parts.push(format!("{}%", (f64::from(fraction) * 100.0 + 1e-4).floor()));
        }
        if let Some(speed) = self.speed {
            parts.push(if speed < 1_000_000.0 {
                format!("{:.1} KB/s", speed / 1_000.0)
            } else {
                format!("{:.1} MB/s", speed / 1_000_000.0)
            });
        }
        if let Some(eta) = self.eta {
            parts.push(format!("{} left", format_duration(eta)));
        }
        parts.join(" - ")
    }
}

/// Combines the separate video and audio downloads into one overall progress.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressTracker {
    audio_only: bool,
    overall: f32,
    saw_video_only: bool,
    started: bool,
}

impl ProgressTracker {
    /// Creates a tracker.
    ///
    /// # Arguments
    /// * `audio_only` - whether only sound is being downloaded.
    pub fn new(audio_only: bool) -> Self {
        Self {
            audio_only,
            overall: 0.0,
            saw_video_only: false,
            started: false,
        }
    }

    /// Reads one output line.
    ///
    /// # Arguments
    /// * `line` - a line printed by yt-dlp.
    ///
    /// # Returns
    /// The new progress, or `None` if the line says nothing about the media file.
    pub fn update(&mut self, line: &str) -> Option<Progress> {
        let fields: Vec<&str> = line.trim_end().split('|').collect();
        // A slice pattern: it only matches when the number of fields is exactly right.
        match fields.as_slice() {
            [
                "YTD",
                _status,
                downloaded,
                total,
                estimate,
                speed,
                eta,
                format_id,
                vcodec,
                acodec,
            ] => {
                // Subtitle downloads have no format ID.
                if *format_id == "NA" || (*vcodec == "none" && *acodec == "none") {
                    return None;
                }
                let total = number(total).or_else(|| number(estimate));
                let part = number(downloaded)
                    .zip(total.filter(|total| *total > 0.0))
                    .map(|(done, total)| (done / total).clamp(0.0, 1.0) as f32);
                let (start, span, label) = self.stream(vcodec, acodec);
                self.started = true;
                if let Some(part) = part {
                    self.advance(start + part * span);
                }
                Some(self.report(label, number(speed), number(eta).map(|eta| eta as u64)))
            }
            ["YTP", _status, _processor] if self.started => {
                self.advance(0.95);
                Some(self.report(FINISHING_LABEL, None, None))
            }
            _ => None,
        }
    }

    /// Start, size and label of the part of the bar this stream fills.
    fn stream(&mut self, vcodec: &str, acodec: &str) -> (f32, f32, &'static str) {
        if self.audio_only {
            (0.0, 0.95, AUDIO_LABEL)
        } else if vcodec == "none" {
            if self.saw_video_only {
                (0.85, 0.10, AUDIO_LABEL)
            } else {
                (0.0, 0.95, AUDIO_LABEL)
            }
        } else if acodec == "none" {
            self.saw_video_only = true;
            (0.0, 0.85, VIDEO_LABEL)
        } else {
            (0.0, 0.95, VIDEO_LABEL)
        }
    }

    /// Moves the bar forward, never back.
    fn advance(&mut self, to: f32) {
        self.overall = self.overall.max(to);
    }

    fn report(&self, label: &'static str, speed: Option<f64>, eta: Option<u64>) -> Progress {
        Progress {
            fraction: Some(self.overall),
            label,
            speed,
            eta,
        }
    }
}

/// Parses a number; yt-dlp prints `NA` for missing values.
fn number(text: &str) -> Option<f64> {
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
}
