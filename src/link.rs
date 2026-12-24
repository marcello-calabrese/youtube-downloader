//! Parsing of YouTube links (rules R1 to R4).

use crate::error::AppError;

/// Length of every YouTube video ID.
const ID_LENGTH: usize = 11;

/// A checked YouTube video ID.
///
/// The field is private, so a `VideoId` can only be made from text that passed the check.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoId(String);

impl VideoId {
    /// Wraps `id` if it has the shape of a video ID.
    pub(crate) fn new(id: &str) -> Option<Self> {
        is_video_id(id).then(|| Self(id.to_owned()))
    }

    /// Returns the ID text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the canonical watch URL, the only URL ever given to yt-dlp (rule R3).
    pub fn url(&self) -> String {
        format!("https://www.youtube.com/watch?v={}", self.0)
    }
}

/// Whether `text` is exactly 11 characters of `[A-Za-z0-9_-]`.
pub(crate) fn is_video_id(text: &str) -> bool {
    text.len() == ID_LENGTH
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Reads the video ID out of a pasted link.
///
/// # Arguments
/// * `input` - the text of the link field; surrounding spaces and a missing scheme are fine.
///
/// # Returns
/// The video ID.
///
/// # Errors
/// [`AppError::Empty`] for blank text, [`AppError::Playlist`] for a playlist link and
/// [`AppError::Invalid`] for everything else that is not a video link.
///
/// # Examples
/// ```
/// use youtube_downloader::link::parse_link;
///
/// let id = parse_link("youtu.be/dQw4w9WgXcQ?t=3").expect("a valid link");
/// assert_eq!(id.url(), "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
/// ```
pub fn parse_link(input: &str) -> Result<VideoId, AppError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(AppError::Empty);
    }
    // A "://" after the first `/`, `?` or `#` belongs to a parameter, not to a scheme.
    let scheme = input
        .split_once("://")
        .filter(|(scheme, _)| !scheme.contains(['/', '?', '#']));
    let rest = match scheme {
        Some((scheme, rest))
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") =>
        {
            rest
        }
        Some(_) => return Err(AppError::Invalid),
        None => input,
    };
    let rest = rest.split('#').next().unwrap_or_default();
    let host_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(host_end);
    // A user name ("@") or a port (":") makes the host unknown, so both end up as `Invalid`.
    let host = host.to_ascii_lowercase();
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));

    let id = match host.as_str() {
        "youtu.be" | "www.youtu.be" => {
            check_playlist(path, query)?;
            path.strip_prefix('/').map(without_slash)
        }
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            check_playlist(path, query)?;
            if path == "/watch" {
                param(query, "v")
            } else {
                ["/shorts/", "/embed/", "/live/"]
                    .iter()
                    .find_map(|prefix| path.strip_prefix(prefix))
                    .map(without_slash)
            }
        }
        _ => None,
    };
    id.and_then(VideoId::new).ok_or(AppError::Invalid)
}

/// Rejects `/playlist` links and `/watch` links that name a list but no video.
fn check_playlist(path: &str, query: &str) -> Result<(), AppError> {
    let playlist = without_slash(path) == "/playlist"
        || (path == "/watch" && param(query, "list").is_some() && param(query, "v").is_none());
    if playlist {
        Err(AppError::Playlist)
    } else {
        Ok(())
    }
}

/// Removes one trailing slash.
fn without_slash(path: &str) -> &str {
    path.strip_suffix('/').unwrap_or(path)
}

/// Value of the first query parameter called `name`.
// The `'a` lifetime says the returned slice borrows from `query`, not from `name`.
fn param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
        .find_map(|(key, value)| (key == name).then_some(value))
}
