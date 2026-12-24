//! Rules R10 to R13: file names.

use std::fs;

use tempfile::tempdir;
use youtube_downloader::error::AppError;
use youtube_downloader::filename::{move_unique, sanitize_file_name, stem_from_input};

#[test]
fn rule_10_and_11_clean_the_titles_of_the_spec_examples() {
    for (title, expected) in [
        ("AC/DC: Live? \"Best\"", "AC DC Live Best"),
        ("  Hello...  ", "Hello"),
        ("con", "_con"),
        ("NUL.txt", "_NUL.txt"),
        ("???", "video"),
        ("日本 è", "日本 è"),
    ] {
        assert_eq!(sanitize_file_name(title), expected, "title: {title}");
    }
}

#[test]
fn rule_11_replaces_every_reserved_character_with_a_space() {
    assert_eq!(
        sanitize_file_name(r#"a<b>c:d"e/f\g|h?i*j"#),
        "a b c d e f g h i j"
    );
}

#[test]
fn rule_11_removes_control_characters_without_leaving_a_space() {
    assert_eq!(sanitize_file_name("a\tb\u{7}c\nd"), "abcd");
}

#[test]
fn rule_11_collapses_spaces_and_trims_the_ends() {
    assert_eq!(sanitize_file_name("  a   b . . "), "a b");
    // Dots are only trimmed from the end.
    assert_eq!(sanitize_file_name(" .hidden"), ".hidden");
}

#[test]
fn rule_11_keeps_at_most_120_units() {
    let exact = "a".repeat(120);

    assert_eq!(sanitize_file_name(&exact), exact);
    assert_eq!(sanitize_file_name(&"a".repeat(121)), exact);
}

#[test]
fn rule_11_never_splits_a_character_at_the_limit() {
    // This emoji takes two UTF-16 units.
    let emoji = "\u{1F600}";
    let fits = format!("{}{emoji}", "a".repeat(118));
    let too_long = format!("{}{emoji}", "a".repeat(119));

    assert_eq!(sanitize_file_name(&fits), fits);
    assert_eq!(sanitize_file_name(&too_long), "a".repeat(119));
}

#[test]
fn rule_11_trims_the_end_again_after_cutting() {
    let title = format!("{}. more text", "a".repeat(118));

    assert_eq!(sanitize_file_name(&title), "a".repeat(118));
}

#[test]
fn rule_11_prefixes_every_device_name() {
    let mut names: Vec<String> = ["CON", "PRN", "AUX", "NUL", "Con", "com1 .txt", "lpt9.a.b"]
        .map(String::from)
        .to_vec();
    names.extend((1..=9).flat_map(|n| [format!("COM{n}"), format!("LPT{n}")]));

    for name in names {
        assert_eq!(sanitize_file_name(&name), format!("_{name}"));
    }
}

#[test]
fn rule_11_leaves_names_that_only_resemble_devices() {
    for name in ["Console", "COM0", "COM10", "my con", "LPT"] {
        assert_eq!(sanitize_file_name(name), name);
    }
}

#[test]
fn rule_11_uses_video_when_nothing_is_left() {
    for title in ["", "   ", "...", "\u{1}", "/ \\ ."] {
        assert_eq!(sanitize_file_name(title), "video", "title: {title:?}");
    }
}

#[test]
fn rule_12_blank_name_is_an_error() {
    for raw in ["", "   ", "\t"] {
        assert_eq!(stem_from_input(raw, "mp4"), Err(AppError::EmptyName));
    }
}

#[test]
fn rule_12_removes_the_current_extension_once() {
    for (raw, ext, expected) in [
        ("Clip", "mp4", "Clip"),
        ("Clip.mp4", "mp4", "Clip"),
        ("Clip.MP4", "mp4", "Clip"),
        ("Clip.M4a", "m4a", "Clip"),
        ("Clip.mp4.mp4", "mp4", "Clip.mp4"),
        // Not the current extension, so it is part of the name.
        ("Clip.mp4", "m4a", "Clip.mp4"),
        ("Clipmp4", "mp4", "Clipmp4"),
    ] {
        let stem = stem_from_input(raw, ext);
        assert_eq!(stem, Ok(expected.to_owned()), "raw: {raw}, ext: {ext}");
    }
}

#[test]
fn rule_12_sanitises_what_the_user_typed() {
    for (raw, expected) in [
        (r"..\a/b.mp4", ".. a b"),
        ("???", "video"),
        ("nul", "_nul"),
        // Short multibyte text must not make the extension check panic.
        ("日本", "日本"),
    ] {
        let stem = stem_from_input(raw, "mp4");
        assert_eq!(stem, Ok(expected.to_owned()), "raw: {raw}");
    }
}

#[test]
fn rule_13_uses_the_plain_name_when_it_is_free() {
    let dir = tempdir().expect("temp folder");
    let from = dir.path().join("media.mp4");
    fs::write(&from, "new").expect("write source");

    let saved = move_unique(&from, dir.path(), "Clip", "mp4").expect("move");

    assert_eq!(saved, dir.path().join("Clip.mp4"));
    assert_eq!(fs::read_to_string(&saved).expect("read"), "new");
    assert!(!from.exists());
}

#[test]
fn rule_13_numbers_the_file_instead_of_overwriting() {
    let dir = tempdir().expect("temp folder");
    let from = dir.path().join("media.mp4");
    let first = dir.path().join("Clip.mp4");
    let second = dir.path().join("Clip (1).mp4");
    fs::write(&from, "new").expect("write source");
    fs::write(&first, "old").expect("write first");
    fs::write(&second, "older").expect("write second");

    let saved = move_unique(&from, dir.path(), "Clip", "mp4").expect("move");

    assert_eq!(saved, dir.path().join("Clip (2).mp4"));
    assert_eq!(fs::read_to_string(&saved).expect("read"), "new");
    assert_eq!(fs::read_to_string(&first).expect("read"), "old");
    assert_eq!(fs::read_to_string(&second).expect("read"), "older");
}

#[test]
fn rule_13_stops_after_number_999() {
    let dir = tempdir().expect("temp folder");
    let from = dir.path().join("media.mp4");
    fs::write(&from, "new").expect("write source");
    fs::write(dir.path().join("Clip.mp4"), "").expect("write");
    for n in 1..=998 {
        fs::write(dir.path().join(format!("Clip ({n}).mp4")), "").expect("write");
    }

    let last = move_unique(&from, dir.path(), "Clip", "mp4").expect("999 is still allowed");
    fs::write(&from, "one too many").expect("write source");
    let error = move_unique(&from, dir.path(), "Clip", "mp4");

    assert_eq!(last, dir.path().join("Clip (999).mp4"));
    assert!(error.is_err());
    assert!(from.exists());
    assert!(!dir.path().join("Clip (1000).mp4").exists());
}

#[test]
fn rule_13_failed_move_leaves_no_reserved_file() {
    let dir = tempdir().expect("temp folder");
    let from = dir.path().join("does not exist.mp4");

    let result = move_unique(&from, dir.path(), "Clip", "mp4");

    assert!(result.is_err());
    assert!(!dir.path().join("Clip.mp4").exists());
}
