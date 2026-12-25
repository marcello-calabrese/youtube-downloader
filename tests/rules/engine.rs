//! Rules R7, R13, R15, R21, R23, R26, R38, R40 and R41: whole jobs with a fake yt-dlp.

use std::fmt::Debug;
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::tempdir;
use youtube_downloader::command::{DownloadRequest, Quality, download_args, lookup_args};
use youtube_downloader::engine::{Engine, Outcome, Saved};
use youtube_downloader::error::{AppError, Warning};
use youtube_downloader::link::{VideoId, parse_link};
use youtube_downloader::media::{SubtitleTrack, ThumbnailKind};
use youtube_downloader::process::{CancelToken, Exit, OutputLine, ProcessRunner, ToolCommand};
use youtube_downloader::tools::Tools;

const SUCCESS: io::Result<Exit> = Ok(Exit::Code(Some(0)));

/// A runner that calls a closure instead of starting a program.
struct FakeRunner<F>(F);

impl<F> ProcessRunner for FakeRunner<F>
where
    F: Fn(&ToolCommand, &CancelToken, &mut dyn FnMut(OutputLine)) -> io::Result<Exit> + Send + Sync,
{
    fn run(
        &self,
        cmd: &ToolCommand,
        cancel: &CancelToken,
        on_line: &mut dyn FnMut(OutputLine),
    ) -> io::Result<Exit> {
        (self.0)(cmd, cancel, on_line)
    }
}

/// An engine whose yt-dlp is `script`, called with the command, the token and the line callback.
fn engine<F>(script: F) -> Engine
where
    F: Fn(&ToolCommand, &CancelToken, &mut dyn FnMut(OutputLine)) -> io::Result<Exit>
        + Send
        + Sync
        + 'static,
{
    Engine::new(fake_tools(), fake_runner(script))
}

/// Wraps `script` as a runner. The bounds tell the compiler the types of its arguments.
fn fake_runner<F>(script: F) -> Arc<dyn ProcessRunner>
where
    F: Fn(&ToolCommand, &CancelToken, &mut dyn FnMut(OutputLine)) -> io::Result<Exit>
        + Send
        + Sync
        + 'static,
{
    Arc::new(FakeRunner(script))
}

fn fake_tools() -> Tools {
    Tools {
        yt_dlp: PathBuf::from(r"C:\app\libs\yt-dlp.exe"),
        ffmpeg: PathBuf::from(r"C:\app\libs\ffmpeg.exe"),
    }
}

fn video_id() -> VideoId {
    parse_link("https://youtu.be/jNQXAC9IVRw").expect("a valid link")
}

fn request(folder: &Path) -> DownloadRequest {
    DownloadRequest {
        id: video_id(),
        title: "Me at the zoo".to_owned(),
        folder: folder.to_owned(),
        stem: "Me at the zoo".to_owned(),
        quality: Quality::default(),
        audio_only: false,
        subtitle: None,
    }
}

fn subtitle(key: &str) -> Option<SubtitleTrack> {
    Some(SubtitleTrack {
        key: key.to_owned(),
        label: "English".to_owned(),
        automatic: false,
    })
}

/// Downloads without cancelling and without looking at the progress.
fn download(engine: &Engine, req: &DownloadRequest) -> Result<Outcome<Saved>, AppError> {
    engine.download(req, &CancelToken::default(), &mut |_| {})
}

/// The value of a job that must have finished.
fn done<T: Debug>(result: Result<Outcome<T>, AppError>) -> T {
    match result {
        Ok(Outcome::Done(value)) => value,
        other => panic!("expected a finished job, got {other:?}"),
    }
}

/// Sorted names of everything in `folder`. Comparing them also proves that no work folder is left.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .expect("list the folder")
        .map(|entry| entry.expect("read an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Creates a file that cannot be deleted for the next 500 ms.
fn lock_briefly(path: &Path) -> io::Result<()> {
    // Share mode 0 means nobody else may open or delete the file.
    let locked = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(path)?;
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        drop(locked);
    });
    Ok(())
}

fn sample_json() -> String {
    json!({
        "id": "jNQXAC9IVRw",
        "title": "Me at the zoo",
        "channel": "jawed",
        "duration": 19,
        "live_status": "not_live",
        "subtitles": { "en": [{ "name": "English" }] },
    })
    .to_string()
}

// ----- Download -----

#[test]
fn rule_13_21_and_23_save_next_to_an_existing_file() {
    let dir = tempdir().expect("temp folder");
    let existing = dir.path().join("Me at the zoo.mp4");
    fs::write(&existing, "old").expect("write");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        fs::write(cmd.dir.join("media.en.srt"), "text")?;
        SUCCESS
    });
    let req = DownloadRequest {
        subtitle: subtitle("en"),
        ..request(dir.path())
    };

    let saved = done(download(&engine, &req));

    let video = dir.path().join("Me at the zoo (1).mp4");
    let text = dir.path().join("Me at the zoo (1).en.srt");
    assert_eq!(fs::read_to_string(&existing).expect("read"), "old");
    assert_eq!(fs::read_to_string(&video).expect("read"), "video");
    assert_eq!(fs::read_to_string(&text).expect("read"), "text");
    assert_eq!(
        saved,
        Saved {
            path: video,
            subtitle: Some(text),
            warnings: Vec::new(),
        }
    );
    assert_eq!(
        names(dir.path()),
        [
            "Me at the zoo (1).en.srt",
            "Me at the zoo (1).mp4",
            "Me at the zoo.mp4",
        ]
    );
}

#[test]
fn rule_23_works_in_a_new_folder_inside_the_target() {
    let dir = tempdir().expect("temp folder");
    let target = dir.path().to_owned();
    let req = request(dir.path());
    let expected_args = download_args(&req, Path::new(r"C:\app\libs"));
    // A failed assertion inside the closure fails the test: it runs on the same thread.
    let engine = engine(move |cmd, _, _| {
        assert_eq!(cmd.program, Path::new(r"C:\app\libs\yt-dlp.exe"));
        assert_eq!(cmd.args, expected_args);
        assert_eq!(cmd.dir.parent(), Some(target.as_path()));
        let name = cmd.dir.file_name().expect("a name").to_string_lossy();
        let millis = name
            .strip_prefix(&format!(".ytdl-{}-", std::process::id()))
            .expect("the prefix with the process ID");
        assert!(millis.parse::<u128>().is_ok(), "folder: {name}");
        assert_eq!(names(&cmd.dir), Vec::<String>::new());
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        SUCCESS
    });

    done(download(&engine, &req));

    assert_eq!(names(dir.path()), ["Me at the zoo.mp4"]);
}

#[test]
fn rule_23_retries_when_the_work_folder_is_briefly_in_use() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        lock_briefly(&cmd.dir.join("locked.part"))?;
        SUCCESS
    });

    done(download(&engine, &request(dir.path())));

    assert_eq!(names(dir.path()), ["Me at the zoo.mp4"]);
}

#[test]
fn rule_17_audio_only_saves_an_m4a_file() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.m4a"), "audio")?;
        SUCCESS
    });
    let req = DownloadRequest {
        audio_only: true,
        ..request(dir.path())
    };

    let saved = done(download(&engine, &req));

    assert_eq!(saved.path, dir.path().join("Me at the zoo.m4a"));
    assert_eq!(names(dir.path()), ["Me at the zoo.m4a"]);
}

#[test]
fn rule_21_subtitle_name_drops_orig_and_never_overwrites() {
    let dir = tempdir().expect("temp folder");
    fs::write(dir.path().join("Me at the zoo.en.srt"), "old").expect("write");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        fs::write(cmd.dir.join("media.en-orig.srt"), "text")?;
        SUCCESS
    });
    let req = DownloadRequest {
        subtitle: subtitle("en-orig"),
        ..request(dir.path())
    };

    let saved = done(download(&engine, &req));

    let text = dir.path().join("Me at the zoo.en (1).srt");
    assert_eq!(fs::read_to_string(&text).expect("read"), "text");
    assert_eq!(saved.subtitle, Some(text));
    assert_eq!(
        names(dir.path()),
        [
            "Me at the zoo.en (1).srt",
            "Me at the zoo.en.srt",
            "Me at the zoo.mp4",
        ]
    );
}

#[test]
fn rule_21_missing_subtitles_are_only_a_warning() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        SUCCESS
    });
    let req = DownloadRequest {
        subtitle: subtitle("en"),
        ..request(dir.path())
    };

    let saved = done(download(&engine, &req));

    assert_eq!(saved.subtitle, None);
    assert_eq!(saved.warnings, [Warning::SubtitlesFailed]);
    assert_eq!(names(dir.path()), ["Me at the zoo.mp4"]);
}

#[test]
fn rule_24_reports_progress_and_ends_at_one() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, on_line| {
        for line in [
            "[info] something else",
            "YTD|downloading|500|1000|NA|NA|NA|160|avc1|none",
            "YTP|started|Merger",
        ] {
            on_line(OutputLine::Stdout(line.to_owned()));
        }
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        SUCCESS
    });
    let mut fractions = Vec::new();

    let result = engine.download(
        &request(dir.path()),
        &CancelToken::default(),
        &mut |progress| fractions.push(progress.fraction.expect("a known fraction")),
    );

    done(result);
    assert_eq!(fractions.len(), 3);
    for (actual, expected) in fractions.iter().zip([0.425_f32, 0.95, 1.0]) {
        assert!((actual - expected).abs() < 1e-4, "{fractions:?}");
    }
}

#[test]
fn rule_26_cancel_removes_the_work_folder() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, cancel, _| {
        fs::write(cmd.dir.join("media.mp4.part"), "half")?;
        cancel.cancel();
        Ok(Exit::Cancelled)
    });

    let result = download(&engine, &request(dir.path()));

    assert_eq!(result, Ok(Outcome::Cancelled));
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn rule_26_cancel_wins_until_the_final_move_begins() {
    let dir = tempdir().expect("temp folder");
    // yt-dlp finishes normally, just as the user presses Cancel.
    let engine = engine(|cmd, cancel, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        cancel.cancel();
        SUCCESS
    });

    let result = download(&engine, &request(dir.path()));

    assert_eq!(result, Ok(Outcome::Cancelled));
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn rule_26_cancel_after_the_final_move_is_a_success() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        SUCCESS
    });
    let cancel = CancelToken::default();

    // The only progress report here is the last one, sent once the file is in place.
    let result = engine.download(&request(dir.path()), &cancel, &mut |_| cancel.cancel());

    done(result);
    assert!(cancel.is_cancelled());
    assert_eq!(names(dir.path()), ["Me at the zoo.mp4"]);
}

#[test]
fn rule_38_a_failure_code_wins_over_an_existing_file() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, on_line| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        on_line(OutputLine::Stderr("ERROR: No space left on device".into()));
        Ok(Exit::Code(Some(1)))
    });

    let result = download(&engine, &request(dir.path()));

    assert_eq!(result, Err(AppError::DiskFull));
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn rule_38_success_without_the_media_file_is_a_failure() {
    for (audio_only, wrong_file) in [(false, "media.webm"), (true, "media.mp4")] {
        let dir = tempdir().expect("temp folder");
        let engine = engine(move |cmd, _, _| {
            fs::write(cmd.dir.join(wrong_file), "data")?;
            SUCCESS
        });
        let req = DownloadRequest {
            audio_only,
            ..request(dir.path())
        };

        let result = download(&engine, &req);

        let expected = AppError::Tool("no media file was produced".to_owned());
        assert_eq!(result, Err(expected));
        assert_eq!(names(dir.path()), Vec::<String>::new());
    }
}

#[test]
fn section_5_a_program_that_cannot_start_is_a_tool_error() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|_, _, _| Err(io::Error::other("cannot start")));

    let result = download(&engine, &request(dir.path()));

    assert!(matches!(result, Err(AppError::Tool(_))), "{result:?}");
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn section_5_a_failed_final_move_is_a_save_error() {
    let dir = tempdir().expect("temp folder");
    let engine = engine(|cmd, _, _| {
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        SUCCESS
    });
    // The stem points into a folder that does not exist, so the move must fail.
    let req = DownloadRequest {
        stem: r"missing\name".to_owned(),
        ..request(dir.path())
    };

    let result = download(&engine, &req);

    assert!(matches!(result, Err(AppError::Save(_))), "{result:?}");
    assert_eq!(names(dir.path()), Vec::<String>::new());
}

#[test]
fn rule_15_a_missing_folder_is_reported_and_not_created() {
    let dir = tempdir().expect("temp folder");
    let missing = dir.path().join("gone");
    let file = dir.path().join("file.txt");
    fs::write(&file, "").expect("write");
    let engine = engine(|_, _, _| panic!("yt-dlp must not be started"));

    for folder in [&missing, &file] {
        let result = download(&engine, &request(folder));
        assert_eq!(result, Err(AppError::FolderMissing));
    }
    assert!(!missing.exists());
}

// ----- Lookup -----

#[test]
fn rule_7_lookup_returns_the_information_and_thumbnail() {
    // `Arc<Mutex<..>>` lets the closure hand a value back to the test.
    let used_dir = Arc::new(Mutex::new(PathBuf::new()));
    let seen = Arc::clone(&used_dir);
    let engine = engine(move |cmd, _, on_line| {
        assert_eq!(cmd.args, lookup_args(&video_id()));
        *seen.lock().expect("lock") = cmd.dir.clone();
        fs::write(cmd.dir.join("thumb.webp"), b"image")?;
        on_line(OutputLine::Stdout(sample_json()));
        SUCCESS
    });

    let (info, warnings) = done(engine.lookup(&video_id(), &CancelToken::default()));

    assert_eq!(info.id, video_id());
    assert_eq!(info.title, "Me at the zoo");
    assert_eq!(info.channel, "jawed");
    assert_eq!(info.duration, Some(19));
    assert_eq!(info.subtitles.len(), 1);
    let thumbnail = info.thumbnail.expect("a thumbnail");
    assert_eq!(thumbnail.bytes, b"image");
    assert_eq!(thumbnail.kind, ThumbnailKind::Webp);
    assert!(warnings.is_empty());
    let used_dir = used_dir.lock().expect("lock");
    assert!(used_dir.is_absolute());
    assert!(!used_dir.exists(), "the lookup folder must be removed");
}

#[test]
fn rule_7_lookup_accepts_every_thumbnail_type_or_none() {
    for (file, expected) in [
        (Some("thumb.jpg"), Some(ThumbnailKind::Jpeg)),
        (Some("thumb.jpeg"), Some(ThumbnailKind::Jpeg)),
        (Some("thumb.png"), Some(ThumbnailKind::Png)),
        (None, None),
    ] {
        let engine = engine(move |cmd, _, on_line| {
            if let Some(file) = file {
                fs::write(cmd.dir.join(file), b"image")?;
            }
            on_line(OutputLine::Stdout(sample_json()));
            SUCCESS
        });

        let (info, _) = done(engine.lookup(&video_id(), &CancelToken::default()));

        assert_eq!(info.thumbnail.map(|t| t.kind), expected, "file: {file:?}");
    }
}

#[test]
fn rule_7_a_failed_lookup_reports_the_error_of_yt_dlp() {
    let engine = engine(|_, _, on_line| {
        let line = "ERROR: [youtube] jNQXAC9IVRw: Private video";
        on_line(OutputLine::Stderr(line.to_owned()));
        Ok(Exit::Code(Some(1)))
    });

    let result = engine.lookup(&video_id(), &CancelToken::default());

    assert_eq!(result, Err(AppError::Private));
}

#[test]
fn rule_8_lookup_rejects_a_live_stream() {
    let engine = engine(|_, _, on_line| {
        let json = json!({ "id": "jNQXAC9IVRw", "title": "t", "live_status": "is_live" });
        on_line(OutputLine::Stdout(json.to_string()));
        SUCCESS
    });

    let result = engine.lookup(&video_id(), &CancelToken::default());

    assert_eq!(result, Err(AppError::Live));
}

#[test]
fn rule_8_and_37_lookup_reports_an_upcoming_stream_without_json() {
    for text in [
        "This live event will begin in 3 days.",
        "Premieres in 2 hours",
    ] {
        let engine = engine(move |_, _, on_line| {
            let line = format!("ERROR: [youtube] PhI1EBqEcmc: {text}");
            on_line(OutputLine::Stderr(line));
            Ok(Exit::Code(Some(1)))
        });

        let result = engine.lookup(&video_id(), &CancelToken::default());

        assert_eq!(result, Err(AppError::Live), "text: {text}");
    }
}

#[test]
fn rule_6_a_running_lookup_can_be_cancelled() {
    let cancel = CancelToken::default();
    let user = cancel.clone();
    let engine = engine(move |_, cancel, _| {
        user.cancel();
        // Behave like yt-dlp: keep running until the runner is told to stop.
        let start = Instant::now();
        while !cancel.is_cancelled() {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "the cancellation never reached the runner"
            );
            thread::sleep(Duration::from_millis(10));
        }
        Ok(Exit::Cancelled)
    });

    let result = engine.lookup(&video_id(), &cancel);

    assert_eq!(result, Ok(Outcome::Cancelled));
}

#[test]
fn rule_40_a_missing_javascript_runtime_is_a_warning() {
    let engine = engine(|_, _, on_line| {
        let line = "WARNING: [youtube] No supported JavaScript runtime could be found.";
        on_line(OutputLine::Stderr(line.to_owned()));
        on_line(OutputLine::Stdout(sample_json()));
        SUCCESS
    });

    let (_, warnings) = done(engine.lookup(&video_id(), &CancelToken::default()));

    assert_eq!(warnings, [Warning::NoJsRuntime]);
}

// ----- Temporary folder of the programs -----

/// How a fake run ends.
#[derive(Debug, Clone, Copy)]
enum Ending {
    Success,
    Failure,
    Cancel,
    CannotStart,
}

const ENDINGS: [Ending; 4] = [
    Ending::Success,
    Ending::Failure,
    Ending::Cancel,
    Ending::CannotStart,
];

/// Checks the folder given to a program as TEMP while the program "runs".
fn assert_new_temp(cmd: &ToolCommand) {
    assert_eq!(names(&cmd.temp), Vec::<String>::new());
    assert_eq!(cmd.temp.parent(), Some(std::env::temp_dir().as_path()));
    assert!(!cmd.temp.starts_with(&cmd.dir));
    assert!(!cmd.dir.starts_with(&cmd.temp));

    let name = cmd.temp.file_name().expect("a name").to_string_lossy();
    let numbers = name
        .strip_prefix(&format!("youtube-downloader-tmp-{}-", std::process::id()))
        .expect("the prefix with the process ID");
    let (millis, counter) = numbers.split_once('-').expect("two numbers");
    assert!(millis.parse::<u128>().is_ok(), "folder: {name}");
    assert!(counter.parse::<u64>().is_ok(), "folder: {name}");
}

/// An engine for both kinds of job. It checks the TEMP folder, leaves files in it as a killed
/// yt-dlp does, and adds its path to `seen`.
fn temp_engine(ending: Ending, seen: &Arc<Mutex<Vec<PathBuf>>>) -> Engine {
    let seen = Arc::clone(seen);
    engine(move |cmd, cancel, on_line| {
        assert_new_temp(cmd);
        seen.lock().expect("lock").push(cmd.temp.clone());
        fs::create_dir(cmd.temp.join("_MEI123"))?;
        fs::write(cmd.temp.join("_MEI123").join("python.dll"), "data")?;
        match ending {
            Ending::Success => {
                fs::write(cmd.dir.join("media.mp4"), "video")?;
                on_line(OutputLine::Stdout(sample_json()));
                SUCCESS
            }
            Ending::Failure => Ok(Exit::Code(Some(1))),
            Ending::Cancel => {
                cancel.cancel();
                Ok(Exit::Cancelled)
            }
            Ending::CannotStart => Err(io::Error::other("cannot start")),
        }
    })
}

/// Asserts that a job ended in the way the fake program did.
fn assert_ending<T: Debug>(ending: Ending, result: &Result<Outcome<T>, AppError>) {
    let as_expected = match ending {
        Ending::Success => matches!(result, Ok(Outcome::Done(_))),
        Ending::Cancel => matches!(result, Ok(Outcome::Cancelled)),
        Ending::Failure | Ending::CannotStart => matches!(result, Err(AppError::Tool(_))),
    };
    assert!(as_expected, "{ending:?}: {result:?}");
}

/// Asserts that `count` different folders were used and that none of them is left.
fn assert_all_removed(seen: &Mutex<Vec<PathBuf>>, count: usize) {
    let mut folders = seen.lock().expect("lock").clone();
    folders.sort();
    folders.dedup();
    assert_eq!(folders.len(), count, "every call needs its own folder");
    for folder in folders {
        assert!(!folder.exists(), "left behind: {}", folder.display());
    }
}

#[test]
fn rule_41_each_download_has_its_own_temp_folder_and_removes_it() {
    let seen = Arc::new(Mutex::new(Vec::new()));

    for ending in ENDINGS {
        let dir = tempdir().expect("temp folder");
        let engine = temp_engine(ending, &seen);

        let result = download(&engine, &request(dir.path()));

        assert_ending(ending, &result);
        let folders = seen.lock().expect("lock");
        let last = folders.last().expect("yt-dlp was started");
        assert!(!last.starts_with(dir.path()), "inside the target folder");
    }

    assert_all_removed(&seen, ENDINGS.len());
}

#[test]
fn rule_41_each_lookup_has_its_own_temp_folder_and_removes_it() {
    let seen = Arc::new(Mutex::new(Vec::new()));

    for ending in ENDINGS {
        let engine = temp_engine(ending, &seen);

        let result = engine.lookup(&video_id(), &CancelToken::default());

        assert_ending(ending, &result);
    }

    assert_all_removed(&seen, ENDINGS.len());
}

#[test]
fn rule_41_repeated_calls_of_one_engine_use_different_folders() {
    let dir = tempdir().expect("temp folder");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let engine = temp_engine(Ending::Success, &seen);

    for _ in 0..3 {
        done(engine.lookup(&video_id(), &CancelToken::default()));
        done(download(&engine, &request(dir.path())));
    }

    assert_all_removed(&seen, 6);
}

#[test]
fn rule_41_retries_when_the_temp_folder_is_briefly_in_use() {
    let dir = tempdir().expect("temp folder");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let used = Arc::clone(&seen);
    let engine = engine(move |cmd, _, _| {
        used.lock().expect("lock").push(cmd.temp.clone());
        lock_briefly(&cmd.temp.join("locked.dll"))?;
        fs::write(cmd.dir.join("media.mp4"), "video")?;
        SUCCESS
    });

    done(download(&engine, &request(dir.path())));

    assert_all_removed(&seen, 1);
}

// ----- Lookup time limit -----

/// Short limit used instead of the 60 seconds of the app.
const SHORT_LIMIT: Duration = Duration::from_millis(200);

/// An engine with `SHORT_LIMIT` whose yt-dlp hangs until it is stopped. It adds its TEMP folder
/// to `seen` and leaves a file there.
///
/// If nobody stops it for 3 seconds it answers normally, so a test fails if the limit is ignored.
fn hanging_engine(seen: &Arc<Mutex<Vec<PathBuf>>>) -> Engine {
    let seen = Arc::clone(seen);
    let runner = fake_runner(move |cmd, cancel, on_line| {
        seen.lock().expect("lock").push(cmd.temp.clone());
        fs::write(cmd.temp.join("python.dll"), "data")?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            if cancel.is_cancelled() {
                return Ok(Exit::Cancelled);
            }
            thread::sleep(Duration::from_millis(10));
        }
        on_line(OutputLine::Stdout(sample_json()));
        SUCCESS
    });
    Engine::with_lookup_limit(fake_tools(), runner, SHORT_LIMIT)
}

#[test]
fn rule_7_a_lookup_that_takes_too_long_times_out() {
    let engine = hanging_engine(&Arc::new(Mutex::new(Vec::new())));
    let cancel = CancelToken::default();
    let start = Instant::now();

    let result = engine.lookup(&video_id(), &cancel);

    let elapsed = start.elapsed();
    let error = result.expect_err("the lookup must time out");
    assert_eq!(error, AppError::Timeout);
    assert_eq!(
        error.to_string(),
        "YouTube took too long to answer. Try again."
    );
    assert!(elapsed >= SHORT_LIMIT, "too early: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(2), "too late: {elapsed:?}");
    // The time limit must not look like a cancellation by the user.
    assert!(!cancel.is_cancelled());
}

#[test]
fn rule_41_a_timed_out_lookup_removes_its_temp_folder() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let engine = hanging_engine(&seen);

    let result = engine.lookup(&video_id(), &CancelToken::default());

    assert_eq!(result, Err(AppError::Timeout));
    assert_all_removed(&seen, 1);
}
