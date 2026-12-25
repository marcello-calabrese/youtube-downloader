//! The lookup and download flows (rules R7, R23, R26, R38, R40).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::command::{DownloadRequest, download_args, lookup_args};
use crate::error::{AppError, Warning, classify_tool_error};
use crate::filename::move_unique;
use crate::link::VideoId;
use crate::media::{Thumbnail, ThumbnailKind, VideoInfo, parse_video_info};
use crate::process::{CancelToken, Exit, OutputLine, ProcessRunner, ToolCommand};
use crate::progress::{Progress, ProgressTracker};
use crate::tools::Tools;

const LOOKUP_LIMIT: Duration = Duration::from_secs(60);
const REMOVE_RETRIES: u32 = 5;
const REMOVE_PAUSE: Duration = Duration::from_millis(200);
const NO_JS_TEXT: &str = "No supported JavaScript runtime";

/// A finished download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The video or audio file.
    pub path: PathBuf,
    /// The subtitle file, if one was saved.
    pub subtitle: Option<PathBuf>,
    /// Problems that did not stop the download.
    pub warnings: Vec<Warning>,
}

/// The result of a job that can be cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome<T> {
    /// The job finished.
    Done(T),
    /// The job was cancelled.
    Cancelled,
}

/// Runs lookups and downloads. Its methods block, so call them from a worker thread.
// `Arc<dyn ProcessRunner>` is a shared handle to any type implementing the trait.
#[derive(Clone)]
pub struct Engine {
    tools: Tools,
    runner: Arc<dyn ProcessRunner>,
    lookup_limit: Duration,
}

impl Engine {
    /// Creates an engine.
    ///
    /// # Arguments
    /// * `tools` - where yt-dlp and ffmpeg are.
    /// * `runner` - how to start them.
    pub fn new(tools: Tools, runner: Arc<dyn ProcessRunner>) -> Self {
        Self::with_lookup_limit(tools, runner, LOOKUP_LIMIT)
    }

    /// Creates an engine whose lookups give up after `limit` instead of 60 seconds.
    ///
    /// # Arguments
    /// * `tools` - where yt-dlp and ffmpeg are.
    /// * `runner` - how to start them.
    /// * `limit` - longest time a lookup may take; checked about every 100 ms.
    pub fn with_lookup_limit(
        tools: Tools,
        runner: Arc<dyn ProcessRunner>,
        limit: Duration,
    ) -> Self {
        Self {
            tools,
            runner,
            lookup_limit: limit,
        }
    }

    /// Fetches the information and thumbnail of a video.
    ///
    /// # Arguments
    /// * `id` - the video.
    /// * `cancel` - stops the lookup.
    ///
    /// # Returns
    /// The information and any warnings, or `Cancelled`.
    ///
    /// # Errors
    /// [`AppError::Timeout`] after the time limit (60 seconds by default), [`AppError::Live`] for live streams, or the
    /// error read from yt-dlp's output.
    pub fn lookup(
        &self,
        id: &VideoId,
        cancel: &CancelToken,
    ) -> Result<Outcome<(VideoInfo, Vec<Warning>)>, AppError> {
        if cancel.is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        let temp = WorkDir::create_temp()?;
        let dir = WorkDir::create(&std::env::temp_dir(), "ytdl-lookup", None)
            .map_err(|error| AppError::Tool(error.to_string()))?;
        let command = ToolCommand {
            program: self.tools.yt_dlp.clone(),
            args: lookup_args(id),
            dir: dir.0.clone(),
            temp: temp.0.clone(),
        };
        let mut stdout = String::new();
        let mut stderr = String::new();
        let (exit, timed_out) = self.run_limited(&command, cancel, &mut |line| match line {
            // The JSON is one long line starting with a brace.
            OutputLine::Stdout(line) if line.starts_with('{') => stdout = line,
            OutputLine::Stdout(_) => {}
            OutputLine::Stderr(line) => push_line(&mut stderr, &line),
        });
        if cancel.is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        match exit.map_err(|error| AppError::Tool(error.to_string()))? {
            Exit::Cancelled if timed_out => return Err(AppError::Timeout),
            Exit::Cancelled => return Ok(Outcome::Cancelled),
            Exit::Code(Some(0)) => {}
            Exit::Code(code) => return Err(classify_tool_error(&stderr, code)),
        }
        let mut info = parse_video_info(&stdout)?;
        info.thumbnail = read_thumbnail(&dir.0);
        let warnings = if stderr.contains(NO_JS_TEXT) {
            vec![Warning::NoJsRuntime]
        } else {
            Vec::new()
        };
        Ok(Outcome::Done((info, warnings)))
    }

    /// Runs a command with the lookup time limit.
    ///
    /// Returns the result and whether the limit was reached.
    fn run_limited(
        &self,
        command: &ToolCommand,
        cancel: &CancelToken,
        on_line: &mut dyn FnMut(OutputLine),
    ) -> (io::Result<Exit>, bool) {
        let inner = CancelToken::default();
        let (done, finished) = mpsc::channel::<()>();
        let start = Instant::now();
        let limit = self.lookup_limit;
        // A scoped thread may borrow local variables; it is joined before the scope ends.
        thread::scope(|scope| {
            let watchdog_token = inner.clone();
            let watchdog = scope.spawn(move || {
                while finished.recv_timeout(Duration::from_millis(100))
                    == Err(RecvTimeoutError::Timeout)
                {
                    let timed_out = start.elapsed() >= limit;
                    if timed_out || cancel.is_cancelled() {
                        watchdog_token.cancel();
                        return timed_out;
                    }
                }
                false
            });
            let exit = self.runner.run(command, &inner, on_line);
            drop(done);
            let timed_out = watchdog.join().unwrap_or(false);
            (exit, timed_out)
        })
    }

    /// Downloads a video or its sound into `req.folder`.
    ///
    /// Everything happens in a temporary folder inside the target, which is always removed.
    ///
    /// # Arguments
    /// * `req` - what to download.
    /// * `cancel` - stops the download; ignored once the finished file is being moved.
    /// * `on_progress` - called for every progress report.
    ///
    /// # Returns
    /// The saved files, or `Cancelled`.
    ///
    /// # Errors
    /// [`AppError::FolderMissing`], [`AppError::FolderNotWritable`], [`AppError::Save`] or the
    /// error read from yt-dlp's output.
    pub fn download(
        &self,
        req: &DownloadRequest,
        cancel: &CancelToken,
        on_progress: &mut dyn FnMut(Progress),
    ) -> Result<Outcome<Saved>, AppError> {
        if !req.folder.is_dir() {
            return Err(AppError::FolderMissing);
        }
        if cancel.is_cancelled() {
            return Ok(Outcome::Cancelled);
        }
        // Both folders are dropped (and so removed) on every way out of this function.
        let temp = WorkDir::create_temp()?;
        let work = WorkDir::create(&req.folder, ".ytdl", None).map_err(|error| {
            tracing::warn!("could not create the work folder: {error}");
            AppError::FolderNotWritable
        })?;
        let ffmpeg_dir = self.tools.ffmpeg.parent().unwrap_or(Path::new("."));
        let command = ToolCommand {
            program: self.tools.yt_dlp.clone(),
            args: download_args(req, ffmpeg_dir),
            dir: work.0.clone(),
            temp: temp.0.clone(),
        };
        let mut tracker = ProgressTracker::new(req.audio_only);
        let mut stderr = String::new();
        let exit = self
            .runner
            .run(&command, cancel, &mut |line| {
                let (text, is_error) = match &line {
                    OutputLine::Stdout(text) => (text, false),
                    OutputLine::Stderr(text) => (text, true),
                };
                if let Some(progress) = tracker.update(text) {
                    on_progress(progress);
                } else if is_error {
                    push_line(&mut stderr, text);
                }
            })
            .map_err(|error| AppError::Tool(error.to_string()))?;
        match exit {
            Exit::Cancelled => return Ok(Outcome::Cancelled),
            Exit::Code(_) if cancel.is_cancelled() => return Ok(Outcome::Cancelled),
            Exit::Code(Some(0)) => {}
            Exit::Code(code) => return Err(classify_tool_error(&stderr, code)),
        }
        let saved = place_files(req, &work.0)?;
        on_progress(Progress::done());
        Ok(Outcome::Done(saved))
    }
}

/// Moves the finished files from the work folder into the target folder.
fn place_files(req: &DownloadRequest, work: &Path) -> Result<Saved, AppError> {
    let ext = if req.audio_only { "m4a" } else { "mp4" };
    let media = work.join(format!("media.{ext}"));
    if !media.is_file() {
        return Err(AppError::Tool("no media file was produced".to_owned()));
    }
    let path = move_unique(&media, &req.folder, &req.stem, ext)
        .map_err(|error| AppError::Save(error.to_string()))?;

    let mut subtitle = None;
    let mut warnings = Vec::new();
    if let Some(track) = &req.subtitle {
        let source = work.join(format!("media.{}.srt", track.key));
        let lang = track.key.strip_suffix("-orig").unwrap_or(&track.key);
        let stem = path
            .file_stem()
            .map_or_else(|| req.stem.clone(), |s| s.to_string_lossy().into_owned());
        if source.is_file() {
            match move_unique(&source, &req.folder, &format!("{stem}.{lang}"), "srt") {
                Ok(moved) => subtitle = Some(moved),
                Err(error) => tracing::warn!("could not save the subtitles: {error}"),
            }
        }
        if subtitle.is_none() {
            warnings.push(Warning::SubtitlesFailed);
        }
    }
    Ok(Saved {
        path,
        subtitle,
        warnings,
    })
}

fn push_line(text: &mut String, line: &str) {
    text.push_str(line);
    text.push('\n');
}

/// The `thumb.*` image written by the lookup, if any.
fn read_thumbnail(dir: &Path) -> Option<Thumbnail> {
    [
        ("webp", ThumbnailKind::Webp),
        ("jpg", ThumbnailKind::Jpeg),
        ("jpeg", ThumbnailKind::Jpeg),
        ("png", ThumbnailKind::Png),
    ]
    .into_iter()
    .find_map(|(ext, kind)| {
        let bytes = fs::read(dir.join(format!("thumb.{ext}"))).ok()?;
        Some(Thumbnail { bytes, kind })
    })
}

/// A temporary folder that removes itself when dropped (like a Python context manager).
struct WorkDir(PathBuf);

impl WorkDir {
    /// Creates `<parent>/<prefix>-<pid>-<unix millis>`, followed by `-<number>` if one is given.
    fn create(parent: &Path, prefix: &str, number: Option<u64>) -> io::Result<Self> {
        let mut millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let suffix = number.map_or_else(String::new, |number| format!("-{number}"));
        // Two jobs in the same millisecond get neighbouring numbers.
        loop {
            let name = format!("{prefix}-{}-{millis}{suffix}", std::process::id());
            let path = parent.join(name);
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => millis += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// Creates the folder a tool call gets as `TEMP` (rule R41): yt-dlp unpacks itself there
    /// and leaves the files behind when it is killed.
    fn create_temp() -> Result<Self, AppError> {
        // Keeps the names of this run's calls apart, even within one millisecond.
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let parent = std::env::temp_dir();
        Self::create(&parent, "youtube-downloader-tmp", Some(number)).map_err(|error| {
            tracing::warn!("could not create a temporary folder: {error}");
            AppError::Tool("could not create a temporary folder".to_owned())
        })
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        for attempt in 0..=REMOVE_RETRIES {
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return,
                Err(error) if attempt == REMOVE_RETRIES => {
                    tracing::error!("could not remove a work folder: {error}");
                }
                Err(_) => thread::sleep(REMOVE_PAUSE),
            }
        }
    }
}
