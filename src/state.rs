//! Which controls are enabled in each phase of the app (rule R33).

/// What the app is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// yt-dlp or ffmpeg is missing.
    ToolsMissing,
    /// No video is loaded.
    #[default]
    Empty,
    /// Video information is being fetched.
    Loading,
    /// A video is loaded and can be downloaded.
    Ready,
    /// A download is running.
    Downloading,
    /// A download is being stopped.
    Cancelling,
}

/// Whether each control is enabled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Controls {
    /// Link field.
    pub link: bool,
    /// Paste button.
    pub paste: bool,
    /// File name field.
    pub name: bool,
    /// Folder button.
    pub folder: bool,
    /// Quality tabs.
    pub quality: bool,
    /// Audio only switch.
    pub audio: bool,
    /// Subtitle switch and list.
    pub subtitles: bool,
    /// Download button.
    pub download: bool,
    /// Cancel button.
    pub cancel: bool,
}

/// The enabled controls.
///
/// # Arguments
/// * `phase` - what the app is doing.
/// * `audio_only` - whether the Audio only switch is on.
/// * `has_subtitles` - whether the loaded video has subtitle tracks.
pub fn controls(phase: Phase, audio_only: bool, has_subtitles: bool) -> Controls {
    let idle = Controls {
        link: true,
        paste: true,
        folder: true,
        quality: !audio_only,
        audio: true,
        ..Controls::default()
    };
    match phase {
        Phase::ToolsMissing | Phase::Cancelling => Controls::default(),
        Phase::Empty | Phase::Loading => idle,
        // `..idle` copies the remaining fields from `idle`.
        Phase::Ready => Controls {
            name: true,
            subtitles: has_subtitles,
            download: true,
            ..idle
        },
        Phase::Downloading => Controls {
            cancel: true,
            ..Controls::default()
        },
    }
}
