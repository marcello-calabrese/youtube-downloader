//! Section 5 (exact messages) and rule R37 (reading yt-dlp's errors).

use youtube_downloader::error::{AppError, Warning, classify_tool_error};

/// The text inside `AppError::Tool`.
fn tool_text(stderr: &str, code: Option<i32>) -> String {
    match classify_tool_error(stderr, code) {
        AppError::Tool(text) => text,
        other => panic!("expected a Tool error, got {other:?}"),
    }
}

#[test]
fn section_5_error_messages_are_exact() {
    let both = vec!["yt-dlp.exe".to_owned(), "ffmpeg.exe".to_owned()];
    for (error, message) in [
        (AppError::Empty, "Paste a YouTube link first."),
        (AppError::Invalid, "This is not a YouTube video link."),
        (
            AppError::Playlist,
            "Playlists are not supported. Paste the link of a single video.",
        ),
        (
            AppError::Live,
            "Live and upcoming streams cannot be downloaded.",
        ),
        (
            AppError::ToolsMissing(both),
            "Missing: yt-dlp.exe, ffmpeg.exe. \
             Put them in the \"libs\" folder next to the app and restart it.",
        ),
        (
            AppError::ToolsMissing(vec!["ffmpeg.exe".to_owned()]),
            "Missing: ffmpeg.exe. \
             Put them in the \"libs\" folder next to the app and restart it.",
        ),
        (AppError::EmptyName, "Enter a file name."),
        (AppError::NoFolder, "Choose a folder to save to."),
        (
            AppError::FolderMissing,
            "The folder no longer exists. Choose another one.",
        ),
        (
            AppError::FolderNotWritable,
            "Cannot write to this folder. Choose another one.",
        ),
        (AppError::Unavailable, "This video is unavailable."),
        (AppError::Private, "This video is private."),
        (
            AppError::SignIn,
            "YouTube asks for a sign-in for this video, so it cannot be downloaded.",
        ),
        (
            AppError::Network,
            "Cannot reach YouTube. Check your internet connection and try again.",
        ),
        (AppError::DiskFull, "There is not enough space on the disk."),
        (
            AppError::Timeout,
            "YouTube took too long to answer. Try again.",
        ),
        (AppError::Tool("boom".to_owned()), "Download failed: boom"),
        (
            AppError::Save("denied".to_owned()),
            "Could not save the file: denied",
        ),
        (AppError::FileGone, "The file was moved or deleted."),
    ] {
        assert_eq!(error.to_string(), message);
    }
}

#[test]
fn section_5_warning_messages_are_exact() {
    for (warning, message) in [
        (
            Warning::SubtitlesFailed,
            "The video was saved, but its subtitles could not be downloaded.",
        ),
        (
            Warning::DataReset,
            "Saved settings or history could not be read and were reset.",
        ),
        (
            Warning::DataSave,
            "Settings and history could not be saved.",
        ),
        (
            Warning::NoJsRuntime,
            "Some qualities may be missing. Install Node.js or Deno for full YouTube support.",
        ),
    ] {
        assert_eq!(warning.to_string(), message);
        assert_eq!(warning.message(false), message);
    }
}

#[test]
fn section_5_only_the_subtitle_warning_changes_in_audio_mode() {
    assert_eq!(
        Warning::SubtitlesFailed.message(true),
        "The audio was saved, but its subtitles could not be downloaded."
    );
    for warning in [Warning::DataReset, Warning::DataSave, Warning::NoJsRuntime] {
        assert_eq!(warning.message(true), warning.to_string());
    }
}

#[test]
fn rule_37_recognises_every_pattern_in_any_case() {
    for (pattern, expected) in [
        ("private video", AppError::Private),
        ("live event will begin", AppError::Live),
        ("premieres in", AppError::Live),
        ("sign in to", AppError::SignIn),
        ("confirm your age", AppError::SignIn),
        ("members-only", AppError::SignIn),
        ("join this channel", AppError::SignIn),
        ("no space left", AppError::DiskFull),
        ("errno 28", AppError::DiskFull),
        ("unable to connect", AppError::Network),
        ("failed to establish", AppError::Network),
        ("getaddrinfo", AppError::Network),
        ("failed to resolve", AppError::Network),
        ("timed out", AppError::Network),
        ("connection reset", AppError::Network),
        ("video unavailable", AppError::Unavailable),
        ("video is unavailable", AppError::Unavailable),
        ("has been removed", AppError::Unavailable),
        ("not available", AppError::Unavailable),
    ] {
        for text in [pattern.to_owned(), pattern.to_uppercase()] {
            let stderr = format!("ERROR: [youtube] jNQXAC9IVRw: Oh, {text} now");
            assert_eq!(classify_tool_error(&stderr, Some(1)), expected, "{text}");
        }
    }
}

#[test]
fn rule_37_reads_the_examples_of_the_spec() {
    let unavailable = "ERROR: [youtube] aaaaaaaaaaa: This video is unavailable";
    let network = "ERROR: [youtube] jNQXAC9IVRw: Unable to download API page: \
                   Failed to establish a new connection";

    assert_eq!(
        classify_tool_error(unavailable, Some(1)),
        AppError::Unavailable
    );
    assert_eq!(classify_tool_error(network, Some(1)), AppError::Network);
    let upcoming = "ERROR: [youtube] PhI1EBqEcmc: This live event will begin in 3 days.";
    assert_eq!(classify_tool_error(upcoming, Some(1)), AppError::Live);
}

#[test]
fn rule_37_first_matching_row_wins() {
    let private = "ERROR: Private video. Sign in to see it; it is not available";
    let private_live = "ERROR: Private video. This live event will begin in 3 days.";
    let live = "ERROR: Premieres in 2 hours. Sign in to get a reminder";
    let sign_in = "ERROR: This video is not available. Join this channel";

    assert_eq!(classify_tool_error(private, Some(1)), AppError::Private);
    assert_eq!(
        classify_tool_error(private_live, Some(1)),
        AppError::Private
    );
    assert_eq!(classify_tool_error(live, Some(1)), AppError::Live);
    assert_eq!(classify_tool_error(sign_in, Some(1)), AppError::SignIn);
}

#[test]
fn rule_37_uses_only_the_last_error_line() {
    let stderr = "ERROR: Private video\r\n\
                  ERROR: No space left on device\r\n\
                  WARNING: connection reset\r\n";

    assert_eq!(classify_tool_error(stderr, Some(1)), AppError::DiskFull);
}

#[test]
fn rule_37_strips_prefixes_and_bug_report_advice() {
    let full = "ERROR: [youtube] jNQXAC9IVRw: Something odd: details; please report this issue";

    assert_eq!(tool_text(full, Some(1)), "Something odd: details");
    assert_eq!(
        tool_text("ERROR: Postprocessing: Conversion failed!", Some(1)),
        "Postprocessing: Conversion failed!"
    );
}

#[test]
fn rule_37_limits_the_text_to_200_characters() {
    // Two bytes per character, so counting bytes would give the wrong length.
    let exact = "è".repeat(200);

    assert_eq!(tool_text(&format!("ERROR: {exact}"), Some(1)), exact);
    assert_eq!(tool_text(&format!("ERROR: {exact}è"), Some(1)), exact);
}

#[test]
fn rule_37_without_an_error_line_reports_the_exit_code() {
    let stderr = "WARNING: private video";

    assert_eq!(tool_text(stderr, Some(2)), "yt-dlp stopped with code 2");
    assert_eq!(tool_text("", None), "yt-dlp stopped with code unknown");
}
