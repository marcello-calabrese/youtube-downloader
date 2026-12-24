//! Errors and warnings shown to the user.

// `thiserror` generates the `Display` implementation (Python's `__str__`) from `#[error]`.
use thiserror::Error;

/// Longest yt-dlp message shown inside [`AppError::Tool`], in characters.
const TOOL_TEXT_LIMIT: usize = 200;

/// Everything that can go wrong; `Display` gives the exact message shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AppError {
    /// The link field is empty.
    #[error("Paste a YouTube link first.")]
    Empty,
    /// The text is not a link to a single YouTube video.
    #[error("This is not a YouTube video link.")]
    Invalid,
    /// The link points at a playlist.
    #[error("Playlists are not supported. Paste the link of a single video.")]
    Playlist,
    /// The video is a live or upcoming stream.
    #[error("Live and upcoming streams cannot be downloaded.")]
    Live,
    /// One or more helper programs are missing; holds their file names.
    #[error(
        "Missing: {}. Put them in the \"libs\" folder next to the app and restart it.",
        .0.join(", ")
    )]
    ToolsMissing(Vec<String>),
    /// The file name field is blank.
    #[error("Enter a file name.")]
    EmptyName,
    /// No target folder is chosen.
    #[error("Choose a folder to save to.")]
    NoFolder,
    /// The target folder is gone or is not a directory.
    #[error("The folder no longer exists. Choose another one.")]
    FolderMissing,
    /// The work folder could not be created in the target folder.
    #[error("Cannot write to this folder. Choose another one.")]
    FolderNotWritable,
    /// YouTube says the video is unavailable.
    #[error("This video is unavailable.")]
    Unavailable,
    /// The video is private.
    #[error("This video is private.")]
    Private,
    /// The video needs a signed-in account.
    #[error("YouTube asks for a sign-in for this video, so it cannot be downloaded.")]
    SignIn,
    /// YouTube cannot be reached.
    #[error("Cannot reach YouTube. Check your internet connection and try again.")]
    Network,
    /// The disk is full.
    #[error("There is not enough space on the disk.")]
    DiskFull,
    /// The lookup took longer than its time limit.
    #[error("YouTube took too long to answer. Try again.")]
    Timeout,
    /// Any other yt-dlp failure.
    #[error("Download failed: {0}")]
    Tool(String),
    /// The finished file could not be moved into place.
    #[error("Could not save the file: {0}")]
    Save(String),
    /// A history entry points at a file that no longer exists.
    #[error("The file was moved or deleted.")]
    FileGone,
}

/// Problems that do not stop the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Warning {
    /// Subtitles were requested but not saved. See [`Warning::message`] for the audio wording.
    #[error("The video was saved, but its subtitles could not be downloaded.")]
    SubtitlesFailed,
    /// Settings or history were unreadable and have been reset.
    #[error("Saved settings or history could not be read and were reset.")]
    DataReset,
    /// Settings or history could not be written.
    #[error("Settings and history could not be saved.")]
    DataSave,
    /// yt-dlp found no JavaScript runtime.
    #[error("Some qualities may be missing. Install Node.js or Deno for full YouTube support.")]
    NoJsRuntime,
}

impl Warning {
    /// The message to show for this warning.
    ///
    /// # Arguments
    /// * `audio_only` - whether the warning belongs to an audio-only download.
    ///
    /// # Returns
    /// The `Display` text, except that a subtitle failure says "audio" in audio mode.
    pub fn message(self, audio_only: bool) -> String {
        match self {
            Warning::SubtitlesFailed if audio_only => {
                "The audio was saved, but its subtitles could not be downloaded.".to_owned()
            }
            Warning::SubtitlesFailed
            | Warning::DataReset
            | Warning::DataSave
            | Warning::NoJsRuntime => self.to_string(),
        }
    }
}

/// Turns yt-dlp's error output into an [`AppError`] (rule R37).
///
/// # Arguments
/// * `stderr` - everything yt-dlp wrote to stderr.
/// * `code` - its exit code, if it has one.
///
/// # Returns
/// The error matching the last line that starts with `ERROR:`.
///
/// # Examples
/// ```
/// use youtube_downloader::error::{AppError, classify_tool_error};
///
/// let error = classify_tool_error("ERROR: [youtube] abc: Private video", Some(1));
/// assert_eq!(error, AppError::Private);
/// ```
pub fn classify_tool_error(stderr: &str, code: Option<i32>) -> AppError {
    let Some(line) = stderr.lines().rev().find(|line| line.starts_with("ERROR:")) else {
        let code = code.map_or_else(|| "unknown".to_owned(), |code| code.to_string());
        return AppError::Tool(format!("yt-dlp stopped with code {code}"));
    };
    let lower = line.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| lower.contains(needle));
    if has(&["private video"]) {
        AppError::Private
    } else if has(&["live event will begin", "premieres in"]) {
        AppError::Live
    } else if has(&[
        "sign in to",
        "confirm your age",
        "members-only",
        "join this channel",
    ]) {
        AppError::SignIn
    } else if has(&["no space left", "errno 28"]) {
        AppError::DiskFull
    } else if has(&[
        "unable to connect",
        "failed to establish",
        "getaddrinfo",
        "failed to resolve",
        "timed out",
        "connection reset",
    ]) {
        AppError::Network
    } else if has(&[
        "video unavailable",
        "video is unavailable",
        "has been removed",
        "not available",
    ]) {
        AppError::Unavailable
    } else {
        AppError::Tool(tool_text(line))
    }
}

/// Strips yt-dlp's prefixes and bug-report advice from an `ERROR:` line.
fn tool_text(line: &str) -> String {
    let mut text = line.strip_prefix("ERROR:").unwrap_or(line).trim_start();
    if text.starts_with('[')
        && let Some((_, rest)) = text.split_once("] ")
    {
        text = rest;
    }
    if let Some((id, rest)) = text.split_once(": ")
        && crate::link::is_video_id(id)
    {
        text = rest;
    }
    if let Some((before, _)) = text.split_once("; please report") {
        text = before;
    }
    text.trim().chars().take(TOOL_TEXT_LIMIT).collect()
}
