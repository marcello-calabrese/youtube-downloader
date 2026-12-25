//! Rules R3, R16, R17, R21, R23 and the security criterion: yt-dlp's arguments.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use youtube_downloader::command::{DownloadRequest, Quality, download_args, lookup_args};
use youtube_downloader::link::{VideoId, parse_link};
use youtube_downloader::media::SubtitleTrack;

const FFMPEG_DIR: &str = r"C:\app\libs";
const URL: &str = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
const COMMON: &str = "--ignore-config --no-playlist --encoding utf-8 \
                      --js-runtimes node --js-runtimes bun --js-runtimes quickjs";
const DOWNLOAD_TEMPLATE: &str = "download:YTD|%(progress.status)s|%(progress.downloaded_bytes)s\
|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s\
|%(info.format_id)s|%(info.vcodec)s|%(info.acodec)s";
const POSTPROCESS_TEMPLATE: &str = "postprocess:YTP|%(progress.status)s|%(progress.postprocessor)s";

fn video_id() -> VideoId {
    parse_link("https://youtu.be/jNQXAC9IVRw?si=RAWINPUT").expect("a valid link")
}

fn request() -> DownloadRequest {
    DownloadRequest {
        id: video_id(),
        title: "USERTITLE".to_owned(),
        folder: PathBuf::from(r"D:\USERFOLDER"),
        stem: "USERSTEM".to_owned(),
        quality: Quality::default(),
        audio_only: false,
        subtitle: None,
    }
}

fn subtitle(key: &str, automatic: bool) -> Option<SubtitleTrack> {
    Some(SubtitleTrack {
        key: key.to_owned(),
        label: "USERLABEL".to_owned(),
        automatic,
    })
}

/// Turns arguments into ordinary strings, which are easier to compare.
fn to_strings(args: Vec<OsString>) -> Vec<String> {
    args.into_iter()
        .map(|arg| arg.into_string().expect("valid Unicode"))
        .collect()
}

fn args_of(req: &DownloadRequest) -> Vec<String> {
    to_strings(download_args(req, Path::new(FFMPEG_DIR)))
}

/// Whether the words of `wanted` appear in `args`, next to each other and in this order.
fn has(args: &[String], wanted: &str) -> bool {
    let wanted: Vec<&str> = wanted.split_whitespace().collect();
    args.windows(wanted.len()).any(|part| part == wanted)
}

/// The arguments every download starts with, up to the output name.
fn download_start() -> Vec<&'static str> {
    let mut args: Vec<&str> = COMMON.split_whitespace().collect();
    args.extend(["-q", "--newline", "--progress", "--progress-delta", "0.2"]);
    args.extend(["--progress-template", DOWNLOAD_TEMPLATE]);
    args.extend(["--progress-template", POSTPROCESS_TEMPLATE]);
    args.extend(["--ffmpeg-location", FFMPEG_DIR]);
    args.extend(["--ignore-errors", "-o", "media.%(ext)s"]);
    args
}

#[test]
fn rule_3_and_7_lookup_arguments_are_exact() {
    let mut expected: Vec<&str> = COMMON.split_whitespace().collect();
    expected.extend(["-J", "--no-simulate", "--skip-download"]);
    expected.extend(["--write-thumbnail", "-o", "thumb.%(ext)s", "--", URL]);

    assert_eq!(to_strings(lookup_args(&video_id())), expected);
}

#[test]
fn rule_16_and_23_video_arguments_are_exact() {
    let mut expected = download_start();
    expected.extend(["-f", "bv*+ba/b", "-S"]);
    expected.push("lang,res:1080,fps,vcodec:h264,acodec:aac");
    expected.extend(["--merge-output-format", "mp4", "--remux-video", "mp4"]);
    expected.extend(["--", URL]);

    assert_eq!(args_of(&request()), expected);
}

#[test]
fn rule_16_each_quality_has_its_sort_string() {
    for (quality, sort) in [
        (Quality::Best, "lang,res,fps,vcodec:h264,acodec:aac"),
        (Quality::P1080, "lang,res:1080,fps,vcodec:h264,acodec:aac"),
        (Quality::P720, "lang,res:720,fps,vcodec:h264,acodec:aac"),
        (Quality::P480, "lang,res:480,fps,vcodec:h264,acodec:aac"),
    ] {
        let args = args_of(&DownloadRequest {
            quality,
            ..request()
        });
        assert!(has(&args, &format!("-S {sort}")), "quality: {quality:?}");
    }
}

#[test]
fn rule_16_default_quality_is_1080p() {
    assert_eq!(Quality::default(), Quality::P1080);
}

#[test]
fn rule_17_audio_arguments_are_exact() {
    let mut expected = download_start();
    expected.extend(["-f", "ba[ext=m4a]/ba/b", "-x", "--audio-format", "m4a"]);
    expected.extend(["--", URL]);

    let args = args_of(&DownloadRequest {
        audio_only: true,
        ..request()
    });

    assert_eq!(args, expected);
}

#[test]
fn rule_21_subtitle_arguments_depend_on_the_kind_of_track() {
    let manual = args_of(&DownloadRequest {
        subtitle: subtitle("en", false),
        ..request()
    });
    let automatic = args_of(&DownloadRequest {
        subtitle: subtitle("en-orig", true),
        // Subtitles also work with Audio only (R20).
        audio_only: true,
        ..request()
    });

    let rest = "--sub-format srt/vtt/best --convert-subs srt";
    assert!(has(&manual, &format!("--write-subs --sub-langs en {rest}")));
    assert!(!has(&manual, "--write-auto-subs"));
    assert!(has(
        &automatic,
        &format!("--write-auto-subs --sub-langs en-orig {rest}")
    ));
    assert!(!has(&automatic, "--write-subs"));
}

#[test]
fn rule_20_nothing_is_requested_without_a_track() {
    let args = args_of(&request());

    assert!(!args.iter().any(|arg| arg.contains("-sub")));
}

#[test]
fn security_arguments_end_with_the_url_and_hold_no_user_text() {
    let mut lists = vec![to_strings(lookup_args(&video_id()))];
    for audio_only in [false, true] {
        for subtitle in [None, subtitle("en", false), subtitle("en-orig", true)] {
            lists.push(args_of(&DownloadRequest {
                audio_only,
                subtitle,
                ..request()
            }));
        }
    }

    for args in lists {
        assert!(args.ends_with(&["--".to_owned(), URL.to_owned()]));
        assert_eq!(args.iter().filter(|arg| *arg == "--").count(), 1);
        for text in ["USER", "RAWINPUT"] {
            assert!(!args.iter().any(|arg| arg.contains(text)), "found {text}");
        }
    }
}
