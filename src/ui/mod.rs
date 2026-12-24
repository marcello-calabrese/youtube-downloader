//! The window: its state and everything that happens in it.

mod download_view;
mod history_view;
mod theme;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, IndexPath, Sizable, TitleBar, WindowExt,
    button::{Button, ButtonVariants},
    input::{InputEvent, InputState},
    notification::Notification,
    select::{SelectEvent, SelectState},
    tab::{Tab, TabBar},
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Bounds, Context, Entity, FocusHandle, FontWeight, Image, ImageFormat, KeyBinding,
    PathPromptOptions, SharedString, Subscription, Task, Window, WindowBounds, WindowOptions,
    actions, application, assets, div, init, open_window, px, size,
};
use youtube_downloader::command::{DownloadRequest, Quality};
use youtube_downloader::engine::{Engine, Outcome, Saved};
use youtube_downloader::error::{AppError, Warning};
use youtube_downloader::filename::{sanitize_file_name, stem_from_input};
use youtube_downloader::link::{VideoId, parse_link};
use youtube_downloader::media::{ThumbnailKind, VideoInfo};
use youtube_downloader::process::{CancelToken, SystemRunner};
use youtube_downloader::progress::Progress;
use youtube_downloader::state::{Controls, Phase, controls};
use youtube_downloader::store::{
    HistoryEntry, MediaKind, Settings, Store, ThemeChoice, add_to_history,
};
use youtube_downloader::tools::find_tools;

const TITLE: &str = "YouTube Downloader";
const APP_CONTEXT: &str = "App";
/// How long the link must stay unchanged before it is looked up by itself (R5).
const DEBOUNCE: Duration = Duration::from_millis(500);
/// How long closing waits, at most, for cancelled jobs to clean up (R27).
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// How often closing checks whether they have.
const CLOSE_POLL: Duration = Duration::from_millis(50);

// Defines one "action" type per name: the things keyboard shortcuts can trigger.
actions!(
    app,
    [StartDownload, CancelDownload, ChooseFolder, ToggleView]
);

/// Which page is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Download,
    History,
}

/// What the action bar says besides the phase's own text.
#[derive(Debug, Clone, PartialEq)]
enum Status {
    None,
    Error(AppError),
    Saved(String),
}

/// Work for the thread that writes the settings and history files.
enum SaveJob {
    Settings(Settings),
    History(Vec<HistoryEntry>),
    /// Answered once everything before it is written.
    Flush(mpsc::Sender<()>),
}

/// Messages from a download thread.
enum DownloadEvent {
    Progress(Progress),
    Done(Result<Outcome<Saved>, AppError>),
}

/// Starts the app and runs until its window is closed.
pub fn run() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        cx.bind_keys([
            KeyBinding::new("ctrl-enter", StartDownload, Some(APP_CONTEXT)),
            KeyBinding::new("escape", CancelDownload, Some(APP_CONTEXT)),
            KeyBinding::new("ctrl-o", ChooseFolder, Some(APP_CONTEXT)),
            KeyBinding::new("ctrl-h", ToggleView, Some(APP_CONTEXT)),
        ]);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1000.), px(680.)),
                cx,
            ))),
            window_min_size: Some(size(px(880.), px(620.))),
            ..TitleBar::window_options()
        };
        open_window(options, cx, |window, cx| {
            window.set_window_title(TITLE);
            cx.new(|cx| Downloader::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}

/// The state of the whole window.
struct Downloader {
    url: Entity<InputState>,
    name: Entity<InputState>,
    tracks: Entity<SelectState<Vec<SharedString>>>,
    focus: FocusHandle,

    engine: Option<Engine>,
    settings: Settings,
    history: Vec<HistoryEntry>,
    saver: mpsc::Sender<SaveJob>,

    view: View,
    phase: Phase,
    status: Status,
    history_error: Option<AppError>,
    info: Option<VideoInfo>,
    thumbnail: Option<Arc<Image>>,

    /// The video being looked up or already loaded.
    wanted: Option<VideoId>,
    /// Number of the newest lookup, so that late answers to old ones are dropped.
    lookup_number: u64,
    lookup_cancel: CancelToken,
    // Dropping a `Task` cancels it, which restarts the debounce timer.
    debounce: Option<Task<()>>,

    download_cancel: CancelToken,
    /// Lookup and download threads that may still be cleaning up.
    workers: Vec<JoinHandle<()>>,
    progress: Option<Progress>,
    quitting: bool,
    js_warned: bool,
    save_warned: bool,
    // Event subscriptions stop when dropped, so they are kept here.
    _subscriptions: Vec<Subscription>,
}

impl Downloader {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = Store::new(
            dirs::config_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("youtube-downloader"),
        );
        let (mut settings, settings_warning) = store.load_settings();
        let (history, history_warning) = store.load_history();
        settings.folder = settings
            .folder
            .filter(|folder| folder.is_dir())
            .or_else(|| dirs::download_dir().filter(|folder| folder.is_dir()));

        let engine = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(PathBuf::from))
            .ok_or_else(|| AppError::ToolsMissing(vec!["yt-dlp.exe".into(), "ffmpeg.exe".into()]))
            .and_then(|dir| find_tools(&dir))
            .map(|tools| Engine::new(tools, Arc::new(SystemRunner)));
        let (engine, phase, status) = match engine {
            Ok(engine) => (Some(engine), Phase::Empty, Status::None),
            Err(error) => (None, Phase::ToolsMissing, Status::Error(error)),
        };

        theme::apply(settings.theme, window, cx);

        let url = cx.new(|cx| InputState::new(window, cx).placeholder("Paste a YouTube link"));
        let name = cx.new(|cx| InputState::new(window, cx));
        let tracks = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));

        let subscriptions = vec![
            cx.subscribe_in(&url, window, Self::on_link_event),
            cx.subscribe_in(
                &name,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.clear_status(cx),
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.start_download(window, cx),
                    InputEvent::PressEnter {
                        secondary: false, ..
                    }
                    | InputEvent::Focus
                    | InputEvent::Blur => {}
                },
            ),
            cx.subscribe_in(
                &tracks,
                window,
                |this, _, _: &SelectEvent<Vec<SharedString>>, _, cx| this.clear_status(cx),
            ),
            cx.observe_window_appearance(window, |this, window, cx| {
                if this.settings.theme == ThemeChoice::System {
                    theme::apply(ThemeChoice::System, window, cx);
                }
            }),
            // Without a focused element the shortcuts would stop working.
            cx.on_focus_lost(window, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    window.focus(&this.focus, cx);
                }
            }),
        ];

        let this = cx.entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.should_close(window, cx))
        });

        url.update(cx, |url, cx| url.focus(window, cx));
        let saver = Self::start_saver(window, cx);
        if let Some(warning) = settings_warning.or(history_warning) {
            // Notifications need the window's root, which exists only after `new` returns.
            window.defer(cx, move |window, cx| {
                window.push_notification(Notification::warning(warning.message(false)), cx);
            });
        }

        Self {
            url,
            name,
            tracks,
            focus: cx.focus_handle(),
            engine,
            settings,
            history,
            saver,
            view: View::Download,
            phase,
            status,
            history_error: None,
            info: None,
            thumbnail: None,
            wanted: None,
            lookup_number: 0,
            lookup_cancel: CancelToken::default(),
            debounce: None,
            download_cancel: CancelToken::default(),
            workers: Vec::new(),
            progress: None,
            quitting: false,
            js_warned: false,
            save_warned: false,
            _subscriptions: subscriptions,
        }
    }

    /// Starts the thread that writes files, one at a time and off the UI thread.
    fn start_saver(window: &mut Window, cx: &mut Context<Self>) -> mpsc::Sender<SaveJob> {
        let (jobs, queue) = mpsc::channel();
        let (failed, failures) = async_channel::unbounded::<()>();
        let store = Store::new(
            dirs::config_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("youtube-downloader"),
        );
        thread::spawn(move || {
            for job in queue {
                let result = match job {
                    SaveJob::Settings(settings) => store.save_settings(&settings),
                    SaveJob::History(history) => store.save_history(&history),
                    SaveJob::Flush(done) => {
                        // The window may have stopped waiting; that is fine.
                        let _ = done.send(());
                        Ok(())
                    }
                };
                if let Err(error) = result {
                    tracing::warn!("could not save: {error}");
                    // Fails only when the window is gone and nobody is left to tell.
                    let _ = failed.send_blocking(());
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while failures.recv().await.is_ok() {
                let shown = this.update_in(cx, |this, window, cx| {
                    if !this.save_warned {
                        this.save_warned = true;
                        let text = Warning::DataSave.message(false);
                        window.push_notification(Notification::warning(text), cx);
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        jobs
    }

    fn save(&self, job: SaveJob) {
        if self.saver.send(job).is_err() {
            tracing::error!("the saving thread has stopped");
        }
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.save(SaveJob::Settings(self.settings.clone()));
        cx.notify();
    }

    /// Waits until pending saves are on disk, at most until `deadline`, before the app ends.
    fn flush(&self, deadline: Instant) {
        let (done, finished) = mpsc::channel();
        self.save(SaveJob::Flush(done));
        let left = deadline.saturating_duration_since(Instant::now());
        if finished.recv_timeout(left).is_err() {
            tracing::warn!("closing before all files were saved");
        }
    }

    fn controls(&self) -> Controls {
        let has_subtitles = self.info.as_ref().is_some_and(|i| !i.subtitles.is_empty());
        controls(self.phase, self.settings.audio_only, has_subtitles)
    }

    /// Removes the error or "Saved" message once something changes.
    fn clear_status(&mut self, cx: &mut Context<Self>) {
        // The missing-tools message stays: nothing works until the app is restarted.
        if self.engine.is_some() {
            self.status = Status::None;
        }
        cx.notify();
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Downloading | Phase::Cancelling)
    }

    // ----- Link and lookup -----

    fn on_link_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.link_changed(window, cx),
            InputEvent::PressEnter {
                secondary: true, ..
            } => self.start_download(window, cx),
            InputEvent::PressEnter {
                secondary: false, ..
            } => self.submit_link(window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// Reacts to an edit of the link: forgets the old video and starts the timer (R5, R6).
    fn link_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine.is_none() || self.busy() {
            return;
        }
        let parsed = parse_link(&self.url.read(cx).value());
        if parsed
            .as_ref()
            .is_ok_and(|id| Some(id) == self.wanted.as_ref())
        {
            return;
        }
        self.reset_video(window, cx);
        if let Ok(id) = parsed {
            self.debounce = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(DEBOUNCE).await;
                // An error here only means the window was closed meanwhile.
                let _ = this.update_in(cx, |this, window, cx| this.start_lookup(id, window, cx));
            }));
        }
    }

    /// Looks the link up now, showing what is wrong with it if it is not one.
    fn submit_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine.is_none() || self.busy() {
            return;
        }
        match parse_link(&self.url.read(cx).value()) {
            Ok(id) => self.start_lookup(id, window, cx),
            Err(error) => {
                self.reset_video(window, cx);
                self.status = Status::Error(error);
                cx.notify();
            }
        }
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        self.url.update(cx, |url, cx| {
            url.set_value(text.trim().to_owned(), window, cx)
        });
        // Setting the value from code sends no change event.
        self.link_changed(window, cx);
        self.submit_link(window, cx);
    }

    /// Cancels any lookup and empties the preview, name and subtitle list.
    fn reset_video(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lookup_cancel.cancel();
        self.lookup_number += 1;
        self.debounce = None;
        self.wanted = None;
        self.info = None;
        if let Some(image) = self.thumbnail.take() {
            // Frees the decoded picture.
            image.remove_asset(cx);
        }
        self.name
            .update(cx, |name, cx| name.set_value("", window, cx));
        self.tracks.update(cx, |tracks, cx| {
            tracks.set_items(Vec::new(), window, cx);
            tracks.set_selected_index(None, window, cx);
        });
        self.phase = Phase::Empty;
        self.clear_status(cx);
    }

    fn start_lookup(&mut self, id: VideoId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        if self.quitting || self.busy() || self.wanted.as_ref() == Some(&id) {
            return;
        }
        self.reset_video(window, cx);
        self.wanted = Some(id.clone());
        self.lookup_cancel = CancelToken::default();
        self.phase = Phase::Loading;
        let number = self.lookup_number;
        let cancel = self.lookup_cancel.clone();
        let (sender, receiver) = async_channel::bounded(1);
        self.track(thread::spawn(move || {
            // Fails only when the window is gone.
            let _ = sender.send_blocking(engine.lookup(&id, &cancel));
        }));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(result) = receiver.recv().await {
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.lookup_number == number {
                        this.finish_lookup(result, window, cx);
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn finish_lookup(
        &mut self,
        result: Result<Outcome<(VideoInfo, Vec<Warning>)>, AppError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Outcome::Done((mut info, warnings))) => {
                self.thumbnail = info.thumbnail.take().map(|thumbnail| {
                    let format = match thumbnail.kind {
                        ThumbnailKind::Webp => ImageFormat::Webp,
                        ThumbnailKind::Jpeg => ImageFormat::Jpeg,
                        ThumbnailKind::Png => ImageFormat::Png,
                    };
                    Arc::new(Image::from_bytes(format, thumbnail.bytes))
                });
                let stem = sanitize_file_name(&info.title);
                self.name
                    .update(cx, |name, cx| name.set_value(stem, window, cx));
                let labels: Vec<SharedString> = info
                    .subtitles
                    .iter()
                    .map(|track| track.label.clone().into())
                    .collect();
                let selected = info
                    .default_subtitle
                    .map(|row| IndexPath::default().row(row));
                self.tracks.update(cx, |tracks, cx| {
                    tracks.set_items(labels, window, cx);
                    tracks.set_selected_index(selected, window, cx);
                });
                self.info = Some(info);
                self.phase = Phase::Ready;
                if warnings.contains(&Warning::NoJsRuntime) && !self.js_warned {
                    self.js_warned = true;
                    let text = Warning::NoJsRuntime.message(false);
                    window.push_notification(Notification::warning(text), cx);
                }
            }
            Ok(Outcome::Cancelled) => {}
            Err(error) => {
                // Forgetting the ID lets the same link be tried again.
                self.wanted = None;
                self.phase = Phase::Empty;
                self.status = Status::Error(error);
            }
        }
        cx.notify();
    }

    // ----- Options -----

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.controls().folder {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            // Anything else means the dialog was cancelled.
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, _, cx| {
                    if !this.busy() {
                        this.settings.folder = Some(folder);
                        this.clear_status(cx);
                        this.save_settings(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn set_quality(&mut self, quality: Quality, cx: &mut Context<Self>) {
        self.settings.quality = quality;
        self.clear_status(cx);
        self.save_settings(cx);
    }

    fn set_audio_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.audio_only = on;
        self.clear_status(cx);
        self.save_settings(cx);
    }

    fn set_subtitles(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.subtitles = on;
        self.clear_status(cx);
        self.save_settings(cx);
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = if cx.theme().is_dark() {
            ThemeChoice::Light
        } else {
            ThemeChoice::Dark
        };
        theme::apply(self.settings.theme, window, cx);
        self.save_settings(cx);
    }

    // ----- Download -----

    /// The request for the current choices, or why the download cannot start.
    fn request(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<DownloadRequest, AppError>> {
        let info = self.info.as_ref()?;
        let audio_only = self.settings.audio_only;
        let ext = if audio_only { "m4a" } else { "mp4" };
        let stem = match stem_from_input(&self.name.read(cx).value(), ext) {
            Ok(stem) => stem,
            Err(error) => return Some(Err(error)),
        };
        self.name
            .update(cx, |name, cx| name.set_value(stem.clone(), window, cx));
        let Some(folder) = self.settings.folder.clone() else {
            return Some(Err(AppError::NoFolder));
        };
        let subtitle = self
            .tracks
            .read(cx)
            .selected_index(cx)
            .filter(|_| self.settings.subtitles)
            .and_then(|index| info.subtitles.get(index.row))
            .cloned();
        Some(Ok(DownloadRequest {
            id: info.id.clone(),
            title: info.title.clone(),
            folder,
            stem,
            quality: self.settings.quality,
            audio_only,
            subtitle,
        }))
    }

    fn start_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quitting || !self.controls().download {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let request = match self.request(window, cx) {
            Some(Ok(request)) => request,
            Some(Err(error)) => {
                self.status = Status::Error(error);
                cx.notify();
                return;
            }
            None => return,
        };
        self.phase = Phase::Downloading;
        self.status = Status::None;
        self.progress = None;
        self.download_cancel = CancelToken::default();
        // The focused control is about to be disabled; keep the shortcuts working.
        window.focus(&self.focus, cx);

        let cancel = self.download_cancel.clone();
        let (sender, receiver) = async_channel::unbounded();
        let job = request.clone();
        self.track(thread::spawn(move || {
            // Sending fails only when the window is gone; the job still cleans up.
            let result = engine.download(&job, &cancel, &mut |progress| {
                let _ = sender.send_blocking(DownloadEvent::Progress(progress));
            });
            let _ = sender.send_blocking(DownloadEvent::Done(result));
        }));
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = receiver.recv().await {
                let updated = this.update_in(cx, |this, window, cx| match event {
                    DownloadEvent::Progress(progress) => {
                        this.progress = Some(progress);
                        cx.notify();
                    }
                    DownloadEvent::Done(result) => {
                        this.finish_download(&request, result, window, cx);
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn finish_download(
        &mut self,
        request: &DownloadRequest,
        result: Result<Outcome<Saved>, AppError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phase = Phase::Ready;
        self.progress = None;
        match result {
            Ok(Outcome::Done(saved)) => {
                let file = file_name(&saved.path);
                let entry = HistoryEntry {
                    title: request.title.clone(),
                    path: saved.path,
                    kind: if request.audio_only {
                        MediaKind::Audio
                    } else {
                        MediaKind::Video
                    },
                    video_id: request.id.as_str().to_owned(),
                    finished_at: SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs()),
                };
                add_to_history(&mut self.history, entry);
                self.save(SaveJob::History(self.history.clone()));
                let text = format!("Saved {file}");
                window.push_notification(Notification::success(text), cx);
                for warning in saved.warnings {
                    let text = warning.message(request.audio_only);
                    window.push_notification(Notification::warning(text), cx);
                }
                self.status = Status::Saved(file);
            }
            Ok(Outcome::Cancelled) => self.status = Status::None,
            Err(error) => self.status = Status::Error(error),
        }
        cx.notify();
    }

    fn cancel_download(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Downloading {
            self.download_cancel.cancel();
            self.phase = Phase::Cancelling;
            cx.notify();
        }
    }

    // ----- Closing -----

    /// Remembers a worker thread, so that closing can wait for it.
    fn track(&mut self, worker: JoinHandle<()>) {
        self.workers.retain(|worker| !worker.is_finished());
        self.workers.push(worker);
    }

    /// Whether every job has cleaned up and its result has been handled.
    fn jobs_done(&self) -> bool {
        !self.busy() && self.workers.iter().all(JoinHandle::is_finished)
    }

    /// Returns whether the window may close now; asks first while downloading (R27).
    fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Already closing: the waiting task removes the window.
        if self.quitting {
            return false;
        }
        if self.busy() {
            self.ask_to_stop(window, cx);
            return false;
        }
        self.lookup_cancel.cancel();
        if self.jobs_done() {
            self.flush(Instant::now() + CLOSE_WAIT);
            return true;
        }
        self.close_when_done(window, cx);
        false
    }

    fn ask_to_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let this = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let this = this.clone();
            alert
                .title("Stop the download?")
                .description("The download is not finished. Closing now will discard it.")
                .confirm()
                .cancel_text("Keep downloading")
                .ok_text("Stop and close")
                .on_ok(move |_, window, cx| {
                    this.update(cx, |this, cx| this.close_when_done(window, cx));
                    true
                })
        });
    }

    /// Cancels every job and closes once they have cleaned up, or after [`CLOSE_WAIT`].
    fn close_when_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quitting = true;
        self.debounce = None;
        self.lookup_cancel.cancel();
        self.cancel_download(cx);
        // Waiting for the jobs and for the saved files shares this one limit.
        let deadline = Instant::now() + CLOSE_WAIT;
        cx.spawn_in(window, async move |this, cx| {
            // Sleeping between checks leaves the window responsive.
            while Instant::now() < deadline {
                match this.update(cx, |this, _| this.jobs_done()) {
                    Ok(false) => {
                        let left = deadline.saturating_duration_since(Instant::now());
                        cx.background_executor().timer(CLOSE_POLL.min(left)).await;
                    }
                    Ok(true) | Err(_) => break,
                }
            }
            // An error means the window is already gone.
            let _ = this.update_in(cx, |this, window, _| {
                this.flush(deadline);
                window.remove_window();
            });
        })
        .detach();
    }

    fn switch_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.history_error = None;
        cx.notify();
    }

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let dark = theme.is_dark();
        let mark = div()
            .size_5()
            .rounded(px(6.))
            .bg(theme.primary)
            .text_color(theme.primary_foreground)
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(IconName::ArrowDown).xsmall());
        let hint = if dark {
            "Switch to light theme"
        } else {
            "Switch to dark theme"
        };
        let selected = match self.view {
            View::Download => 0,
            View::History => 1,
        };

        TitleBar::new().child(
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .pr_2()
                .child(
                    div().flex().items_center().gap_2().child(mark).child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(TITLE),
                    ),
                )
                // `occlude` stops the title bar's drag area from taking the clicks.
                .child(
                    div().occlude().child(
                        TabBar::new("views")
                            .segmented()
                            .small()
                            .selected_index(selected)
                            .on_click(cx.listener(|this, index: &usize, _, cx| {
                                let view = if *index == 0 {
                                    View::Download
                                } else {
                                    View::History
                                };
                                this.switch_view(view, cx);
                            }))
                            .child(Tab::new().label("Download"))
                            .child(Tab::new().label("History")),
                    ),
                )
                .child(
                    div().occlude().child(
                        Button::new("theme")
                            .ghost()
                            .small()
                            .icon(if dark { IconName::Sun } else { IconName::Moon })
                            .tooltip(hint)
                            .accessibility_label(hint)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_theme(window, cx);
                            })),
                    ),
                ),
        )
    }
}

/// The last part of a path, for messages.
fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

impl Render for Downloader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.view {
            View::Download => self.download_view(window, cx).into_any_element(),
            View::History => self.history_view(cx).into_any_element(),
        };
        let title_bar = self.title_bar(cx);
        let theme = cx.theme();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .key_context(APP_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &StartDownload, window, cx| {
                this.start_download(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelDownload, window, cx| {
                if this.phase == Phase::Downloading && !window.has_active_dialog(cx) {
                    this.cancel_download(cx);
                } else {
                    // Let an open popup or field use the key.
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &ChooseFolder, window, cx| {
                this.choose_folder(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleView, _, cx| {
                let view = match this.view {
                    View::Download => View::History,
                    View::History => View::Download,
                };
                this.switch_view(view, cx);
            }))
            .child(title_bar)
            .child(page)
    }
}
