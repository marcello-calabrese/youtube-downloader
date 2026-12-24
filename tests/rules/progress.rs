//! Rules R24 and R25: progress lines.

use youtube_downloader::progress::{Progress, ProgressTracker};

const VIDEO_HALF: &str = "YTD|downloading|500|1000|NA|5500000|12|160|avc1.4D400B|none";
const VIDEO_DONE: &str = "YTD|finished|1000|1000|NA|NA|NA|160|avc1.4D400B|none";
const AUDIO_HALF: &str = "YTD|downloading|500|1000|NA|NA|NA|140|none|mp4a.40.2";
const COMBINED_HALF: &str = "YTD|downloading|500|1000|NA|NA|NA|18|avc1.42001E|mp4a.40.2";
const SUBTITLE: &str = "YTD|downloading|440|NA|NA|320064.8|NA|NA|NA|NA";
const MERGING: &str = "YTP|started|Merger";

/// Feeds a line that must give progress, and checks its fraction and label.
fn assert_step(tracker: &mut ProgressTracker, line: &str, fraction: f32, label: &str) -> Progress {
    let progress = tracker.update(line).expect("the line reports progress");
    let actual = progress.fraction.expect("the fraction is known");
    // Floats are compared with a tolerance.
    assert!((actual - fraction).abs() < 1e-4, "{line}: {actual}");
    assert_eq!(progress.label, label, "{line}");
    progress
}

fn progress(fraction: Option<f32>, speed: Option<f64>, eta: Option<u64>) -> Progress {
    Progress {
        fraction,
        label: "Downloading video",
        speed,
        eta,
    }
}

#[test]
fn rule_24_follows_the_example_of_the_spec() {
    let mut tracker = ProgressTracker::new(false);

    assert_eq!(tracker.update(SUBTITLE), None);
    let first = assert_step(&mut tracker, VIDEO_HALF, 0.425, "Downloading video");
    assert_eq!(first.detail(), "42% - 5.5 MB/s - 0:12 left");
    assert_step(&mut tracker, VIDEO_DONE, 0.85, "Downloading video");
    assert_step(&mut tracker, AUDIO_HALF, 0.90, "Downloading audio");
    assert_step(&mut tracker, MERGING, 0.95, "Finishing");
}

#[test]
fn rule_24_video_with_audio_fills_95_percent() {
    let mut tracker = ProgressTracker::new(false);

    assert_step(&mut tracker, COMBINED_HALF, 0.475, "Downloading video");
}

#[test]
fn rule_24_audio_only_mode_fills_95_percent() {
    let mut tracker = ProgressTracker::new(true);
    assert_step(&mut tracker, AUDIO_HALF, 0.475, "Downloading audio");

    // Without a separate audio stream, yt-dlp fetches a combined file and extracts the sound.
    let mut tracker = ProgressTracker::new(true);
    assert_step(&mut tracker, COMBINED_HALF, 0.475, "Downloading audio");
}

#[test]
fn rule_24_uses_the_estimate_when_the_total_is_unknown() {
    let mut tracker = ProgressTracker::new(false);
    let line = "YTD|downloading|250|NA|1000.0|NA|NA|160|avc1|none";

    assert_step(&mut tracker, line, 0.2125, "Downloading video");
}

#[test]
fn rule_24_stays_put_without_any_total() {
    let mut tracker = ProgressTracker::new(false);
    let line = "YTD|downloading|900|NA|NA|NA|NA|160|avc1|none";

    assert_step(&mut tracker, VIDEO_HALF, 0.425, "Downloading video");
    assert_step(&mut tracker, line, 0.425, "Downloading video");
}

#[test]
fn rule_24_never_goes_down() {
    let mut tracker = ProgressTracker::new(false);

    assert_step(&mut tracker, VIDEO_DONE, 0.85, "Downloading video");
    assert_step(&mut tracker, VIDEO_HALF, 0.85, "Downloading video");
    assert_step(&mut tracker, MERGING, 0.95, "Finishing");
    assert_step(&mut tracker, AUDIO_HALF, 0.95, "Downloading audio");
}

#[test]
fn rule_24_ignores_subtitles_and_other_lines() {
    let mut tracker = ProgressTracker::new(false);
    // Post-processing counts only after the media download has started.
    assert_eq!(tracker.update(MERGING), None);
    assert_step(&mut tracker, VIDEO_HALF, 0.425, "Downloading video");

    for line in [
        SUBTITLE,
        "",
        "[download] Destination: media.mp4",
        "YTD",
        "YTD|downloading|500|1000",
        "XYZ|downloading|500|1000|NA|NA|NA|160|avc1|none",
    ] {
        assert_eq!(tracker.update(line), None, "line: {line}");
    }
}

#[test]
fn rule_25_percent_is_rounded_down() {
    for (fraction, expected) in [
        (0.0, "0%"),
        (0.425, "42%"),
        (0.4299, "42%"),
        (0.85, "85%"),
        (0.999, "99%"),
        (1.0, "100%"),
    ] {
        assert_eq!(progress(Some(fraction), None, None).detail(), expected);
    }
}

#[test]
fn rule_25_speed_switches_unit_at_one_million() {
    for (speed, expected) in [
        (500.0, "0.5 KB/s"),
        (320_064.8, "320.1 KB/s"),
        (1_000_000.0, "1.0 MB/s"),
        (5_500_000.0, "5.5 MB/s"),
    ] {
        assert_eq!(progress(None, Some(speed), None).detail(), expected);
    }
}

#[test]
fn rule_25_omits_unknown_parts() {
    assert_eq!(
        progress(Some(0.5), None, Some(3661)).detail(),
        "50% - 1:01:01 left"
    );
    assert_eq!(
        progress(None, Some(2_000_000.0), Some(5)).detail(),
        "2.0 MB/s - 0:05 left"
    );
    assert_eq!(progress(None, None, None).detail(), "");
}

#[test]
fn rule_25_finishing_shows_no_detail() {
    let mut tracker = ProgressTracker::new(false);
    tracker.update(VIDEO_DONE);

    let finishing = tracker.update(MERGING).expect("progress");

    assert_eq!(finishing.detail(), "");
}
