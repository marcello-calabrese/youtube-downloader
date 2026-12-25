//! Rules R30, R31, R34 and R35: settings, history and its files.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use youtube_downloader::command::Quality;
use youtube_downloader::error::Warning;
use youtube_downloader::store::{
    HistoryEntry, MediaKind, Settings, Store, ThemeChoice, add_to_history, can_open, utc_date,
};

/// A store in a new temporary folder. The folder is deleted when `TempDir` is dropped, so the
/// caller must keep it.
fn new_store() -> (TempDir, Store) {
    let dir = tempdir().expect("temp folder");
    let store = Store::new(dir.path().to_owned());
    (dir, store)
}

fn entry(number: u64) -> HistoryEntry {
    HistoryEntry {
        title: format!("Video {number}"),
        path: PathBuf::from(format!(r"C:\Videos\Video {number}.mp4")),
        kind: MediaKind::Video,
        video_id: "jNQXAC9IVRw".to_owned(),
        finished_at: number,
    }
}

fn read_json(dir: &TempDir, name: &str) -> Value {
    let text = fs::read_to_string(dir.path().join(name)).expect("the file exists");
    serde_json::from_str(&text).expect("valid JSON")
}

#[test]
fn rule_30_new_entries_go_on_top_and_the_oldest_are_dropped() {
    let mut list = Vec::new();

    for number in 1..=101 {
        add_to_history(&mut list, entry(number));
    }

    assert_eq!(list.len(), 100);
    assert_eq!(list[0], entry(101));
    assert_eq!(list[1], entry(100));
    assert_eq!(list[99], entry(2));
}

#[test]
fn rule_34_missing_files_give_defaults_without_a_message() {
    let (_dir, store) = new_store();
    let expected = Settings {
        folder: None,
        quality: Quality::P1080,
        audio_only: false,
        subtitles: false,
        theme: ThemeChoice::System,
    };

    assert_eq!(store.load_settings(), (expected, None));
    assert_eq!(store.load_history(), (Vec::new(), None));
}

#[test]
fn rule_34_missing_fields_get_defaults_and_unknown_fields_are_ignored() {
    let (dir, store) = new_store();
    let settings = r#"{ "quality": "480p", "from_the_future": [1, 2] }"#;
    let history = r#"[{ "title": "Me at the zoo", "from_the_future": true }]"#;
    fs::write(dir.path().join("settings.json"), settings).expect("write");
    fs::write(dir.path().join("history.json"), history).expect("write");

    let expected_settings = Settings {
        quality: Quality::P480,
        ..Settings::default()
    };
    let expected_entry = HistoryEntry {
        title: "Me at the zoo".to_owned(),
        ..HistoryEntry::default()
    };
    assert_eq!(store.load_settings(), (expected_settings, None));
    assert_eq!(store.load_history(), (vec![expected_entry], None));
}

#[test]
fn section_4_settings_file_has_the_documented_format() {
    let dir = tempdir().expect("temp folder");
    // The folder does not exist yet: the first save creates it.
    let store = Store::new(dir.path().join("youtube-downloader"));
    let settings = Settings {
        folder: Some(PathBuf::from(r"C:\Users\me\Videos")),
        ..Settings::default()
    };

    store.save_settings(&settings).expect("save");

    let json = read_json(&dir, "youtube-downloader/settings.json");
    let expected = json!({
        "folder": r"C:\Users\me\Videos",
        "quality": "1080p",
        "audio_only": false,
        "subtitles": false,
        "theme": "system",
    });
    assert_eq!(json, expected);
    assert_eq!(store.load_settings(), (settings, None));
}

#[test]
fn section_4_every_quality_and_theme_has_its_documented_name() {
    let (dir, store) = new_store();
    let qualities = [
        (Quality::Best, "best"),
        (Quality::P1080, "1080p"),
        (Quality::P720, "720p"),
        (Quality::P480, "480p"),
    ];
    let themes = [
        (ThemeChoice::System, "system"),
        (ThemeChoice::Light, "light"),
        (ThemeChoice::Dark, "dark"),
        (ThemeChoice::System, "system"),
    ];

    // `zip` pairs the two lists, as in Python.
    for ((quality, quality_name), (theme, theme_name)) in qualities.into_iter().zip(themes) {
        let settings = Settings {
            quality,
            theme,
            ..Settings::default()
        };
        store.save_settings(&settings).expect("save");

        let json = read_json(&dir, "settings.json");
        assert_eq!(json["quality"], quality_name);
        assert_eq!(json["theme"], theme_name);
        assert_eq!(json["folder"], Value::Null);
        assert_eq!(store.load_settings(), (settings, None));
    }
}

#[test]
fn section_4_history_file_has_the_documented_format() {
    let (dir, store) = new_store();
    let video = HistoryEntry {
        title: "Me at the zoo".to_owned(),
        path: PathBuf::from(r"C:\Users\me\Videos\Me at the zoo.mp4"),
        kind: MediaKind::Video,
        video_id: "jNQXAC9IVRw".to_owned(),
        finished_at: 1_798_112_520,
    };
    let audio = HistoryEntry {
        kind: MediaKind::Audio,
        ..video.clone()
    };
    let history = vec![video, audio];

    store.save_history(&history).expect("save");

    let json = read_json(&dir, "history.json");
    let expected = json!({
        "title": "Me at the zoo",
        "path": r"C:\Users\me\Videos\Me at the zoo.mp4",
        "kind": "video",
        "video_id": "jNQXAC9IVRw",
        "finished_at": 1_798_112_520,
    });
    assert_eq!(json[0], expected);
    assert_eq!(json[1]["kind"], "audio");
    assert_eq!(store.load_history(), (history, None));
}

#[test]
fn section_4_saving_replaces_the_file_and_leaves_no_temporary_one() {
    let (dir, store) = new_store();
    store.save_history(&[entry(1), entry(2)]).expect("save");

    store.save_history(&[entry(3)]).expect("save again");

    assert_eq!(store.load_history(), (vec![entry(3)], None));
    let files = fs::read_dir(dir.path()).expect("list the folder").count();
    assert_eq!(files, 1);
}

#[test]
fn rule_35_invalid_settings_are_reset_and_set_aside() {
    let invalid: [&[u8]; 5] = [
        b"",
        b"{ \"quality\": ",
        b"{ \"quality\": \"9000p\" }",
        b"{ \"theme\": \"blue\" }",
        b"\xff\xfe",
    ];
    for content in invalid {
        let (dir, store) = new_store();
        let file = dir.path().join("settings.json");
        let bad = dir.path().join("settings.json.bad");
        fs::write(&file, content).expect("write");
        // An older bad file must be replaced.
        fs::write(&bad, "older").expect("write");

        let loaded = store.load_settings();

        assert_eq!(loaded, (Settings::default(), Some(Warning::DataReset)));
        assert!(!file.exists());
        assert_eq!(fs::read(&bad).expect("the bad file is kept"), content);
    }
}

#[test]
fn rule_35_invalid_history_is_reset_and_set_aside() {
    for content in ["{}", "[{ \"kind\": \"hologram\" }]", "[1"] {
        let (dir, store) = new_store();
        let file = dir.path().join("history.json");
        fs::write(&file, content).expect("write");

        let loaded = store.load_history();

        assert_eq!(loaded, (Vec::new(), Some(Warning::DataReset)));
        assert!(!file.exists());
        assert!(dir.path().join("history.json.bad").exists());
    }
}

#[test]
fn rule_35_keeps_the_first_100_history_entries() {
    let (_dir, store) = new_store();
    let history: Vec<HistoryEntry> = (0..101).map(entry).collect();
    store.save_history(&history).expect("save");

    let (loaded, warning) = store.load_history();

    assert_eq!(loaded, history[..100]);
    assert_eq!(warning, None);
}

#[test]
fn rule_31_opens_existing_video_and_audio_files() {
    let dir = tempdir().expect("temp folder");
    for name in ["a.mp4", "b.M4A", "c.MP4", "d.m4a"] {
        let path = dir.path().join(name);
        fs::write(&path, "").expect("write");
        assert!(can_open(&path), "file: {name}");
    }
}

#[test]
fn rule_31_refuses_other_types_missing_files_and_folders() {
    let dir = tempdir().expect("temp folder");
    for name in ["c.exe", "c.mp4.exe", "mp4"] {
        let path = dir.path().join(name);
        fs::write(&path, "").expect("write");
        assert!(!can_open(&path), "file: {name}");
    }
    let folder = dir.path().join("e.mp4");
    fs::create_dir(&folder).expect("create a folder");

    assert!(!can_open(&dir.path().join("missing.mp4")));
    assert!(!can_open(&folder));
    assert!(!can_open(dir.path()));
    assert!(!can_open(Path::new("")));
}

#[test]
fn section_9_dates_are_shown_in_utc() {
    for (seconds, expected) in [
        (0, "1970-01-01"),
        (86_399, "1970-01-01"),
        (86_400, "1970-01-02"),
        // 2000 was a leap year.
        (951_782_399, "2000-02-28"),
        (951_782_400, "2000-02-29"),
        (951_868_800, "2000-03-01"),
        (1_798_112_520, "2026-12-24"),
        (1_798_761_599, "2026-12-31"),
        (1_798_761_600, "2027-01-01"),
        // 2100 will not be one: the day after 28 February is 1 March.
        (4_107_542_399, "2100-02-28"),
        (4_107_542_400, "2100-03-01"),
    ] {
        assert_eq!(utc_date(seconds), expected, "seconds: {seconds}");
    }
}
