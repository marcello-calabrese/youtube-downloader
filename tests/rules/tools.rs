//! Rule R39: finding yt-dlp and ffmpeg.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::{TempDir, tempdir};
use youtube_downloader::error::AppError;
use youtube_downloader::tools::find_tools;

/// A temporary project folder and the folder of its pretend app, `<project>/target/debug`.
fn project() -> (TempDir, PathBuf) {
    let root = tempdir().expect("temp folder");
    let exe_dir = root.path().join("target").join("debug");
    fs::create_dir_all(&exe_dir).expect("create the app folder");
    (root, exe_dir)
}

/// Creates an empty stand-in for a program and returns its path.
fn add(folder: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(folder).expect("create the folder");
    let path = folder.join(name);
    fs::write(&path, "").expect("create the program");
    path
}

/// Asserts that both paths name the same existing file and that `actual` is absolute.
fn assert_same_file(actual: &Path, expected: &Path) {
    assert!(actual.is_absolute());
    assert_eq!(
        actual.canonicalize().expect("the found file exists"),
        expected.canonicalize().expect("the expected file exists")
    );
}

#[test]
fn rule_39_searches_the_four_folders() {
    for folder in ["target/debug", "target/debug/libs", "target/libs", "libs"] {
        let (root, exe_dir) = project();
        let yt_dlp = add(&root.path().join(folder), "yt-dlp.exe");
        let ffmpeg = add(&root.path().join(folder), "ffmpeg.exe");

        let tools = find_tools(&exe_dir).expect("both programs are there");

        assert_same_file(&tools.yt_dlp, &yt_dlp);
        assert_same_file(&tools.ffmpeg, &ffmpeg);
    }
}

#[test]
fn rule_39_earlier_folders_win() {
    let (root, exe_dir) = project();
    // From last to first: each new copy must take over from the ones before.
    for folder in ["libs", "target/libs", "target/debug/libs", "target/debug"] {
        let yt_dlp = add(&root.path().join(folder), "yt-dlp.exe");
        let ffmpeg = add(&root.path().join(folder), "ffmpeg.exe");

        let tools = find_tools(&exe_dir).expect("both programs are there");

        assert_same_file(&tools.yt_dlp, &yt_dlp);
        assert_same_file(&tools.ffmpeg, &ffmpeg);
    }
}

#[test]
fn rule_39_looks_for_each_program_separately() {
    let (root, exe_dir) = project();
    let yt_dlp = add(&exe_dir, "yt-dlp.exe");
    let ffmpeg = add(&root.path().join("libs"), "ffmpeg.exe");

    let tools = find_tools(&exe_dir).expect("both programs are there");

    assert_same_file(&tools.yt_dlp, &yt_dlp);
    assert_same_file(&tools.ffmpeg, &ffmpeg);
}

#[test]
fn rule_39_names_only_the_missing_programs() {
    let missing = |names: &[&str]| {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        Err(AppError::ToolsMissing(names))
    };
    let (_root, exe_dir) = project();

    assert_eq!(find_tools(&exe_dir), missing(&["yt-dlp.exe", "ffmpeg.exe"]));
    add(&exe_dir, "yt-dlp.exe");
    assert_eq!(find_tools(&exe_dir), missing(&["ffmpeg.exe"]));
}
