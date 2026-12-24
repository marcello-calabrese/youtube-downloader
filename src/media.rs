//! Video information from yt-dlp's lookup JSON (rules R8, R9, R18, R19).

use serde_json::{Map, Value};

use crate::error::AppError;
use crate::link::VideoId;

/// A subtitle track offered to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleTrack {
    /// yt-dlp's language key, such as `en` or `en-orig`.
    pub key: String,
    /// Text shown in the list.
    pub label: String,
    /// Whether YouTube generated the track.
    pub automatic: bool,
}

/// Image format of a thumbnail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailKind {
    /// WebP image.
    Webp,
    /// JPEG image.
    Jpeg,
    /// PNG image.
    Png,
}

/// The bytes of a thumbnail and their format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    /// The encoded image.
    pub bytes: Vec<u8>,
    /// Its format.
    pub kind: ThumbnailKind,
}

/// What the preview shows about a video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInfo {
    /// The video ID.
    pub id: VideoId,
    /// Video title.
    pub title: String,
    /// Channel name.
    pub channel: String,
    /// Length in whole seconds, if known.
    pub duration: Option<u64>,
    /// Subtitle tracks, in the order to show them.
    pub subtitles: Vec<SubtitleTrack>,
    /// Index of the preselected track in `subtitles`.
    pub default_subtitle: Option<usize>,
    /// Preview image, if one was fetched.
    pub thumbnail: Option<Thumbnail>,
}

/// Reads the JSON printed by `yt-dlp -J`.
///
/// # Arguments
/// * `json` - the whole JSON document.
///
/// # Returns
/// The video information, with `thumbnail` set to `None`.
///
/// # Errors
/// [`AppError::Live`] for live and upcoming streams, [`AppError::Tool`] for unreadable JSON.
pub fn parse_video_info(json: &str) -> Result<VideoInfo, AppError> {
    let root: Value = serde_json::from_str(json)
        .map_err(|_| AppError::Tool("unreadable video information".to_owned()))?;
    let text = |key: &str| {
        root.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };

    if matches!(
        text("live_status"),
        Some("is_live" | "is_upcoming" | "post_live")
    ) {
        return Err(AppError::Live);
    }
    let id = text("id")
        .and_then(VideoId::new)
        .ok_or_else(|| AppError::Tool("the video information has no ID".to_owned()))?;
    let language = text("language");
    let subtitles = subtitle_tracks(&root, language);
    let default_subtitle = default_track(&subtitles, language);

    Ok(VideoInfo {
        id,
        title: text("title").unwrap_or("video").to_owned(),
        channel: text("channel")
            .or_else(|| text("uploader"))
            .unwrap_or("Unknown channel")
            .to_owned(),
        duration: root
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|seconds| *seconds >= 0.0)
            // `as` drops the fraction, as R9 asks.
            .map(|seconds| seconds as u64),
        subtitles,
        default_subtitle,
        thumbnail: None,
    })
}

/// Formats a length in seconds as `m:ss`, or `h:mm:ss` from one hour on (rule R9).
pub fn format_duration(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours == 0 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}")
    }
}

/// The language part of a track key: `en-US` becomes `en`.
fn base_language(key: &str) -> &str {
    key.split('-').next().unwrap_or(key)
}

/// Whether a key is safe to use in arguments and file names.
fn is_track_key(key: &str) -> bool {
    key.len() <= 64
        && key.starts_with(|c: char| c.is_ascii_alphanumeric())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The name of a track, taken from its last format entry.
fn track_name<'a>(entries: &'a Value, key: &'a str) -> &'a str {
    entries
        .as_array()
        .and_then(|list| list.last())
        .and_then(|entry| entry.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(key)
}

/// Manual tracks in JSON order, then at most one automatic track (rule R18).
fn subtitle_tracks(root: &Value, language: Option<&str>) -> Vec<SubtitleTrack> {
    let map = |name: &str| root.get(name).and_then(Value::as_object);
    let mut tracks: Vec<SubtitleTrack> = map("subtitles")
        .into_iter()
        .flatten()
        .filter(|(key, _)| *key != "live_chat" && is_track_key(key))
        .map(|(key, entries)| SubtitleTrack {
            key: key.clone(),
            label: track_name(entries, key).to_owned(),
            automatic: false,
        })
        .collect();

    if let Some(automatic) =
        map("automatic_captions").and_then(|captions| automatic_track(captions, language))
    {
        let base = base_language(&automatic.key);
        if !tracks
            .iter()
            .any(|t| base_language(&t.key).eq_ignore_ascii_case(base))
        {
            tracks.push(automatic);
        }
    }
    tracks
}

/// The automatic track in the video's own language, if there is one.
fn automatic_track(captions: &Map<String, Value>, language: Option<&str>) -> Option<SubtitleTrack> {
    let (key, entries) = match language {
        Some(language) => {
            let base = base_language(language);
            [format!("{base}-orig"), language.to_owned(), base.to_owned()]
                .iter()
                .find_map(|key| {
                    captions
                        .get_key_value(key)
                        .filter(|(key, _)| is_track_key(key))
                })
        }
        None => captions
            .iter()
            .find(|(key, _)| key.ends_with("-orig") && is_track_key(key)),
    }?;
    let name = track_name(entries, key);
    let name = name.strip_suffix(" (Original)").unwrap_or(name);
    Some(SubtitleTrack {
        key: key.clone(),
        label: format!("{name} (automatic)"),
        automatic: true,
    })
}

/// Index of the track to preselect (rule R19).
fn default_track(tracks: &[SubtitleTrack], language: Option<&str>) -> Option<usize> {
    let manual = |wanted: &str| {
        tracks
            .iter()
            .position(|t| !t.automatic && base_language(&t.key).eq_ignore_ascii_case(wanted))
    };
    language
        .and_then(|language| manual(base_language(language)))
        .or_else(|| manual("en"))
        .or_else(|| (!tracks.is_empty()).then_some(0))
}
