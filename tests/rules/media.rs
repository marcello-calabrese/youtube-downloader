//! Rules R7 to R9, R18 and R19: the lookup JSON.

use serde_json::{Value, json};
use youtube_downloader::error::AppError;
use youtube_downloader::media::{SubtitleTrack, VideoInfo, format_duration, parse_video_info};

fn parse(json: &Value) -> VideoInfo {
    parse_video_info(&json.to_string()).expect("valid video information")
}

/// Parses a video that has only an ID, a language and the given subtitle maps.
fn parse_tracks(language: Option<&str>, manual: Value, automatic: Value) -> VideoInfo {
    parse(&json!({
        "id": "jNQXAC9IVRw",
        "title": "Me at the zoo",
        "language": language,
        "subtitles": manual,
        "automatic_captions": automatic,
    }))
}

fn track(key: &str, label: &str, automatic: bool) -> SubtitleTrack {
    SubtitleTrack {
        key: key.to_owned(),
        label: label.to_owned(),
        automatic,
    }
}

/// The key of the preselected track.
fn default_key(info: &VideoInfo) -> Option<&str> {
    info.default_subtitle
        .map(|index| info.subtitles[index].key.as_str())
}

#[test]
fn rule_7_reads_title_channel_and_duration() {
    let info = parse(&json!({
        "id": "jNQXAC9IVRw",
        "title": "Me at the zoo",
        "channel": "jawed",
        "uploader": "someone else",
        "duration": 19,
    }));

    assert_eq!(info.id.as_str(), "jNQXAC9IVRw");
    assert_eq!(info.title, "Me at the zoo");
    assert_eq!(info.channel, "jawed");
    assert_eq!(info.duration, Some(19));
    assert!(info.subtitles.is_empty());
    assert_eq!(info.default_subtitle, None);
    assert_eq!(info.thumbnail, None);
}

#[test]
fn rule_7_channel_falls_back_to_uploader_then_unknown() {
    let uploader = parse(&json!({
        "id": "jNQXAC9IVRw", "title": "t", "channel": null, "uploader": "jawed"
    }));
    let unknown = parse(&json!({ "id": "jNQXAC9IVRw", "title": "t" }));

    assert_eq!(uploader.channel, "jawed");
    assert_eq!(unknown.channel, "Unknown channel");
}

#[test]
fn rule_7_unreadable_json_is_an_error() {
    for text in ["", "not json", "{\"id\":"] {
        assert!(matches!(parse_video_info(text), Err(AppError::Tool(_))));
    }
}

#[test]
fn rule_8_rejects_live_and_upcoming_streams() {
    for status in ["is_live", "is_upcoming", "post_live"] {
        let json = json!({ "id": "jNQXAC9IVRw", "title": "t", "live_status": status });
        let result = parse_video_info(&json.to_string());
        assert_eq!(result, Err(AppError::Live), "status: {status}");
    }
}

#[test]
fn rule_8_accepts_ended_streams_and_normal_videos() {
    for status in [json!("was_live"), json!("not_live"), Value::Null] {
        let info = parse(&json!({ "id": "jNQXAC9IVRw", "title": "t", "live_status": status }));
        assert_eq!(info.title, "t");
    }
}

#[test]
fn rule_9_formats_durations() {
    for (seconds, expected) in [
        (0, "0:00"),
        (19, "0:19"),
        (60, "1:00"),
        (377, "6:17"),
        (3599, "59:59"),
        (3600, "1:00:00"),
        (3661, "1:01:01"),
        (36_000, "10:00:00"),
    ] {
        assert_eq!(format_duration(seconds), expected);
    }
}

#[test]
fn rule_9_drops_fractions_and_allows_a_missing_duration() {
    let fraction = parse(&json!({ "id": "jNQXAC9IVRw", "title": "t", "duration": 19.9 }));
    let missing = parse(&json!({ "id": "jNQXAC9IVRw", "title": "t", "duration": null }));

    assert_eq!(fraction.duration, Some(19));
    assert_eq!(missing.duration, None);
}

#[test]
fn rule_18_lists_manual_tracks_in_json_order() {
    let manual = json!({
        "live_chat": [{ "name": "Chat" }],
        "it": [{ "name": "first entry" }, { "name": "Italian" }],
        "en": [{ "name": "English" }],
        "de": [{ "ext": "vtt" }],
    });

    let info = parse_tracks(None, manual, json!({}));

    assert_eq!(
        info.subtitles,
        [
            track("it", "Italian", false),
            track("en", "English", false),
            // Without a name, the key is the label.
            track("de", "de", false),
        ]
    );
}

#[test]
fn rule_18_ignores_unsafe_keys() {
    let longest = "a".repeat(64);
    let too_long = "a".repeat(65);
    let mut manual = json!({
        "-en": [], "_en": [], "e n": [], "../en": [], "en,all": [], "": [], ".*": [], "è": [],
        "zh-Hans_2": [],
    });
    manual[&longest] = json!([]);
    manual[&too_long] = json!([]);

    let info = parse_tracks(None, manual, json!({}));

    let keys: Vec<&str> = info.subtitles.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["zh-Hans_2", longest.as_str()]);
}

#[test]
fn rule_18_picks_the_automatic_track_by_language() {
    let name = json!([{ "name": "English" }]);
    let original = json!([{ "name": "English (Original)" }]);

    // The first of `en-orig`, `en-US`, `en` that exists.
    let all = json!({ "fr": name, "en": name, "en-US": name, "en-orig": original });
    let exact = json!({ "fr": name, "en": name, "en-US": name });
    let base = json!({ "fr": name, "en": name });
    let none = json!({ "fr": name });

    for (automatic, expected) in [
        (all, Some("en-orig")),
        (exact, Some("en-US")),
        (base, Some("en")),
        (none, None),
    ] {
        let info = parse_tracks(Some("en-US"), json!({}), automatic);
        let wanted: Vec<SubtitleTrack> = expected
            .map(|key| track(key, "English (automatic)", true))
            .into_iter()
            .collect();
        assert_eq!(info.subtitles, wanted);
    }
}

#[test]
fn rule_18_without_a_language_uses_the_first_original_track() {
    let captions = json!({
        "fr": [{ "name": "French" }],
        "it-orig": [{ "name": "Italian (Original)" }],
        "en-orig": [{ "name": "English (Original)" }],
    });
    let translated_only = json!({ "fr": [{ "name": "French" }] });

    let found = parse_tracks(None, json!({}), captions);
    let nothing = parse_tracks(None, json!({}), translated_only);

    assert_eq!(
        found.subtitles,
        [track("it-orig", "Italian (automatic)", true)]
    );
    assert!(nothing.subtitles.is_empty());
}

#[test]
fn rule_18_ignores_an_unsafe_automatic_key_and_tries_the_next() {
    let captions = json!({
        "../x-orig": [{ "name": "Bad" }],
        "en-orig": [{ "name": "English (Original)" }],
    });

    let info = parse_tracks(None, json!({}), captions);

    assert_eq!(
        info.subtitles,
        [track("en-orig", "English (automatic)", true)]
    );
}

#[test]
fn rule_18_skips_the_automatic_track_if_a_manual_one_has_its_language() {
    let captions = json!({ "en-orig": [{ "name": "English (Original)" }] });
    let same = json!({ "en-GB": [{ "name": "British English" }] });
    let different = json!({ "it": [{ "name": "Italian" }] });

    let skipped = parse_tracks(Some("en"), same, captions.clone());
    let added = parse_tracks(Some("en"), different, captions);

    assert_eq!(
        skipped.subtitles,
        [track("en-GB", "British English", false)]
    );
    assert_eq!(
        added.subtitles,
        [
            track("it", "Italian", false),
            track("en-orig", "English (automatic)", true),
        ]
    );
}

#[test]
fn rule_19_prefers_a_manual_track_in_the_language_of_the_video() {
    let manual = json!({ "en": [], "it-IT": [], "it": [] });

    let info = parse_tracks(Some("it-CH"), manual, json!({}));

    assert_eq!(default_key(&info), Some("it-IT"));
}

#[test]
fn rule_19_falls_back_to_manual_english() {
    let manual = json!({ "de": [], "en-GB": [], "en": [] });
    let automatic = json!({ "it-orig": [] });

    let other_language = parse_tracks(Some("it"), manual.clone(), automatic);
    let no_language = parse_tracks(None, manual, json!({}));

    // The automatic Italian track is offered, but only manual tracks are preferred.
    assert_eq!(other_language.subtitles.len(), 4);
    assert_eq!(default_key(&other_language), Some("en-GB"));
    assert_eq!(default_key(&no_language), Some("en-GB"));
}

#[test]
fn rule_19_falls_back_to_the_first_track_or_none() {
    let first = parse_tracks(Some("it"), json!({ "de": [], "fr": [] }), json!({}));
    let automatic = parse_tracks(Some("it"), json!({}), json!({ "it-orig": [] }));
    let nothing = parse_tracks(Some("it"), json!({}), json!({}));

    assert_eq!(default_key(&first), Some("de"));
    assert_eq!(default_key(&automatic), Some("it-orig"));
    assert_eq!(nothing.default_subtitle, None);
}
