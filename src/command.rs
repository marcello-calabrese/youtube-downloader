//! The argument lists given to yt-dlp (rules R3, R16, R17, R21, R23).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::link::VideoId;
use crate::media::SubtitleTrack;

/// Arguments that start every call.
const COMMON: [&str; 10] = [
    "--ignore-config",
    "--no-playlist",
    "--encoding",
    "utf-8",
    "--js-runtimes",
    "node",
    "--js-runtimes",
    "bun",
    "--js-runtimes",
    "quickjs",
];
/// Format of the progress lines read by [`crate::progress::ProgressTracker`].
const DOWNLOAD_TEMPLATE: &str = "download:YTD|%(progress.status)s|%(progress.downloaded_bytes)s|\
%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|\
%(info.format_id)s|%(info.vcodec)s|%(info.acodec)s";
/// Format of the post-processing lines.
const POSTPROCESS_TEMPLATE: &str = "postprocess:YTP|%(progress.status)s|%(progress.postprocessor)s";

/// The highest video resolution to download.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    /// The best there is.
    #[serde(rename = "best")]
    Best,
    /// Up to 1080p.
    #[default]
    #[serde(rename = "1080p")]
    P1080,
    /// Up to 720p.
    #[serde(rename = "720p")]
    P720,
    /// Up to 480p.
    #[serde(rename = "480p")]
    P480,
}

impl Quality {
    /// yt-dlp's `-S` sort string for this quality (rule R16).
    fn sort(self) -> &'static str {
        match self {
            Quality::Best => "lang,res,fps,vcodec:h264,acodec:aac",
            Quality::P1080 => "lang,res:1080,fps,vcodec:h264,acodec:aac",
            Quality::P720 => "lang,res:720,fps,vcodec:h264,acodec:aac",
            Quality::P480 => "lang,res:480,fps,vcodec:h264,acodec:aac",
        }
    }
}

/// Everything needed for one download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRequest {
    /// The video.
    pub id: VideoId,
    /// Its title, kept for the history.
    pub title: String,
    /// Where to save.
    pub folder: PathBuf,
    /// File name without extension, already sanitised.
    pub stem: String,
    /// Highest video resolution.
    pub quality: Quality,
    /// Save only the sound, as `.m4a`.
    pub audio_only: bool,
    /// Subtitle track to save as well.
    pub subtitle: Option<SubtitleTrack>,
}

/// Arguments for looking up a video and fetching its thumbnail.
pub fn lookup_args(id: &VideoId) -> Vec<OsString> {
    let mut args = common_args();
    push(
        &mut args,
        &[
            "-J",
            "--no-simulate",
            "--skip-download",
            "--write-thumbnail",
            "-o",
            "thumb.%(ext)s",
        ],
    );
    finish(args, id)
}

/// Arguments for downloading into the current directory as `media.<ext>`.
///
/// # Arguments
/// * `req` - what to download. Its title, stem and folder never appear in the result.
/// * `ffmpeg_dir` - the folder holding `ffmpeg.exe`.
///
/// # Returns
/// The arguments, ending with `--` and the canonical URL.
pub fn download_args(req: &DownloadRequest, ffmpeg_dir: &Path) -> Vec<OsString> {
    let mut args = common_args();
    push(
        &mut args,
        &[
            "-q",
            "--newline",
            "--progress",
            "--progress-delta",
            "0.2",
            "--progress-template",
            DOWNLOAD_TEMPLATE,
            "--progress-template",
            POSTPROCESS_TEMPLATE,
            "--ffmpeg-location",
        ],
    );
    args.push(ffmpeg_dir.into());
    push(&mut args, &["--ignore-errors", "-o", "media.%(ext)s"]);
    if req.audio_only {
        push(
            &mut args,
            &["-f", "ba[ext=m4a]/ba/b", "-x", "--audio-format", "m4a"],
        );
    } else {
        push(&mut args, &["-f", "bv*+ba/b", "-S", req.quality.sort()]);
        push(
            &mut args,
            &["--merge-output-format", "mp4", "--remux-video", "mp4"],
        );
    }
    if let Some(track) = &req.subtitle {
        let write = if track.automatic {
            "--write-auto-subs"
        } else {
            "--write-subs"
        };
        push(&mut args, &[write, "--sub-langs", track.key.as_str()]);
        push(
            &mut args,
            &["--sub-format", "srt/vtt/best", "--convert-subs", "srt"],
        );
    }
    finish(args, &req.id)
}

fn common_args() -> Vec<OsString> {
    let mut args = Vec::with_capacity(40);
    push(&mut args, &COMMON);
    args
}

fn push(args: &mut Vec<OsString>, more: &[&str]) {
    args.extend(more.iter().map(OsString::from));
}

/// Ends the list: `--` stops option parsing before the URL.
fn finish(mut args: Vec<OsString>, id: &VideoId) -> Vec<OsString> {
    args.push("--".into());
    args.push(id.url().into());
    args
}
