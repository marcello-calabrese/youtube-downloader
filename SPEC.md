# SPEC: YouTube Downloader desktop UI

"VERIFIED" = compiled or run on this machine on 2026-12-24. "UNVERIFIED" = coder to confirm against the crate source.

## 1. Purpose and scope

A native Windows 11 window (GPUI through `gpui-kit`, no webview) to download one YouTube video at a time.

In scope: paste link, preview, choose folder, editable name, quality, audio only, subtitles, progress, cancel, errors, remembered settings, history, light/dark theme.

Out of scope: queue or parallel downloads, playlists, live streams, sign-in/cookies, an "open when done" panel, downloading or updating tools, sites other than YouTube, a CLI, resuming partial downloads, macOS/Linux. The demo in `src/main.rs` is replaced.

## 2. Behaviour rules

### Link

- **R1** Trim the input. Accept scheme `http`/`https` (any case), or none (`https` assumed). No userinfo, no port. Host matching ignores case.
- **R2** Accepted forms, where ID is exactly 11 characters of `[A-Za-z0-9_-]`:

| Host | Path |
|---|---|
| `youtube.com`, `www.`, `m.`, `music.youtube.com` | `/watch` with query `v=ID` (first `v` wins, any position); `/shorts/ID`; `/embed/ID`; `/live/ID` |
| `youtu.be`, `www.youtu.be` | `/ID` |

One trailing `/` after ID is allowed. Other parameters (`list`, `index`, `t`, `si`) and the fragment are ignored.
- **R3** The program only ever uses the canonical URL `https://www.youtube.com/watch?v=ID`, never the raw input.
- **R4** Failures: empty -> `Empty`; YouTube host with path `/playlist`, or `/watch` with `list` and no `v` -> `Playlist`; everything else -> `Invalid`.
- **R5** Lookup starts on Enter in the link field, on the Paste button (replaces the field with clipboard text first), or 500 ms after the last edit if the link is valid. Automatic lookup never shows a link error; Enter and Paste do. The same ID already loading or loaded is not looked up again, except after a failure.
- **R6** Editing the link to a different ID, an invalid link or empty cancels a running lookup and clears the preview, name and subtitle list. Late results of an old lookup are discarded (compare a request number).

### Lookup

- **R7** Lookup returns title, channel (fallback `uploader`, then `Unknown channel`), duration, thumbnail bytes and subtitle tracks. No thumbnail is not an error. Time limit 60 s.
- **R8** `live_status` of `is_live`, `is_upcoming` or `post_live` -> error `Live`. `was_live`, `not_live` or missing are accepted. An upcoming stream usually gives no JSON: yt-dlp exits with code 1 and an `ERROR:` line, which R37 maps to `Live`.
- **R9** Duration text: `m:ss` under one hour, else `h:mm:ss`, fractions dropped; missing -> no badge. 19 -> `0:19`, 377 -> `6:17`, 3661 -> `1:01:01`.

### File name

- **R10** After lookup the name field is set to `sanitize_file_name(title)`. The user edits only the stem; the field shows a fixed suffix `.mp4` or `.m4a`.
- **R11** `sanitize_file_name`, in this order:
  1. Replace each of `< > : " / \ | ? *` with a space; remove control characters (`char::is_control`).
  2. Collapse whitespace runs to one space.
  3. Trim spaces from the start; trim spaces and dots from the end.
  4. Keep at most 120 UTF-16 units, never splitting a `char`; repeat the end trim.
  5. If the part before the first `.` (end-trimmed, any case) is `CON PRN AUX NUL COM1-COM9 LPT1-LPT9`, prefix `_`.
  6. If empty, use `video`.
- **R12** On Download the name field is sanitised again and the result is written back to the field. If the raw text is blank, show `EmptyName` and do not start. If the text ends in the current extension (any case), that is removed once before sanitising.
- **R13** Existing files are never overwritten. Try `Name.mp4`, `Name (1).mp4` ... `Name (999).mp4`; if all exist -> `Save`. The number is chosen when the finished file is moved into place. The subtitle uses the same final stem.

### Folder

- **R14** Default is the saved folder if it still exists, else the Windows Downloads folder (`dirs::download_dir`), else none. The picker is the native folder dialog; cancelling it changes nothing.
- **R15** Starting with no folder -> `NoFolder`; with a folder that is missing or not a directory -> `FolderMissing`. Missing folders are not created.

### Quality, audio and subtitles

- **R16** Output is `.mp4` for video. Exact yt-dlp sort strings (`-S`), used with `-f bv*+ba/b`:

| Quality | `-S` |
|---|---|
| Best | `lang,res,fps,vcodec:h264,acodec:aac` |
| 1080p / 720p / 480p | `lang,res:1080,fps,vcodec:h264,acodec:aac` (or `res:720`, `res:480`) |

The chosen number is a maximum: the best resolution at or below it is used. If the video has only larger ones, the smallest is used. Resolution means the shorter side, so vertical Shorts work. `lang` stays first so that a dubbed track does not replace the original. Default quality: 1080p.
- **R17** Audio only saves AAC in `.m4a` (`-f ba[ext=m4a]/ba/b -x --audio-format m4a`). Quality is disabled but keeps its value. Default off.
- **R18** Subtitle tracks offered, in order:
  1. Every key in `subtitles` except `live_chat`, in JSON order, labelled with the `name` of its last entry (fallback: the key).
  2. At most one automatic track. With video `language` L and base = L before the first `-`: the first existing key of `base-orig`, L, base. Without `language`: the first key ending in `-orig`, else none. Label: name without a trailing ` (Original)`, plus ` (automatic)`. Skip it if a manual track has the same base language.

  Keys that do not match `[A-Za-z0-9][A-Za-z0-9_-]{0,63}` are ignored.
- **R19** Preselected track: first manual track with the video's base language; else first manual with base `en`; else first in the list.
- **R20** "Save subtitles" is off by default and remembered. It also works with Audio only. With no tracks, the switch is disabled and reads `No subtitles for this video`, and nothing is requested; the remembered value is kept.
- **R21** Subtitles are saved as SRT named `<final stem>.<lang>.srt`, `<lang>` being the key without a trailing `-orig`. If that file exists, use ` (1)` etc. after `<lang>`. If subtitles were requested but are missing at the end, the download still succeeds with warning `SubtitlesFailed`.

### Download, progress, cancel

- **R22** One download at a time. While it runs, link, name, folder, quality, audio and subtitle controls are disabled; History and theme stay usable.
- **R23** All work happens in a new folder `<target>\.ytdl-<pid>-<unix millis>`, with the fixed output name `media.%(ext)s`. No user text is passed to yt-dlp. The final file is moved out by the app and the work folder is always removed: success, failure or cancel. If removal fails, retry 5 times, 200 ms apart, then log. The programs' own temporary files go elsewhere (R41).
- **R24** Overall progress (0.0-1.0) never goes down. Bytes fraction f = downloaded / total (or total estimate); with no total, the fraction stays put.

| Stream reported | Overall | Label |
|---|---|---|
| Video without audio | f x 0.85 | `Downloading video` |
| Audio, after a video-only stream | 0.85 + f x 0.10 | `Downloading audio` |
| Video with audio | f x 0.95 | `Downloading video` |
| Audio only mode | f x 0.95 | `Downloading audio` |
| Any post-processing after media started | 0.95 | `Finishing` |
| Finished and moved | 1.0 | |

Before the first media line the label is `Preparing` with an indeterminate bar. Subtitle lines (format id `NA`) are ignored.
- **R25** Detail text: `42% - 5.5 MB/s - 0:12 left`. Percent is rounded down; speed in decimal units with one decimal (`KB/s` below 1,000,000 B/s, else `MB/s`); unknown parts are omitted; `Finishing` shows no detail.
- **R26** Cancel stops yt-dlp and all its child processes, removes the work folder and returns to Ready with the name and options kept. The button reads `Cancelling` and is disabled until done. Target: under 2 s. If the final move has already begun, the download completes as a success.
- **R41** `yt-dlp.exe` unpacks about 30 MB into `%TEMP%\_MEI...` and leaves it there when killed (VERIFIED). So `Engine` gives every yt-dlp call, lookup and download, its own new, empty folder `<std::env::temp_dir()>\youtube-downloader-tmp-<pid>-<unix millis>-<counter>`, never inside the target folder. The child gets it as both `TEMP` and `TMP`. `Engine` removes it after the process has ended (success, failure, cancel, timeout), with the retries of R23. If it cannot be created, the call fails with `Tool("could not create a temporary folder")` and nothing is started.
- **R27** Closing the window while downloading asks first (section 3). Confirming cancels, waits up to 3 s for clean-up, then closes. If the app dies, Windows ends the child processes because the job is closed. Closing during a lookup does not ask: it cancels the lookup. In every case the app waits, at most 3 s in total, until the download thread and all lookup threads, including older cancelled ones, have finished cleaning up, then exits.
- **R28** No time limit on downloads. A failed download returns to Ready with the error shown; the user can press Download again.

### Settings, history, theme

- **R29** Saved on every change: folder, quality, audio only, subtitles on/off, theme.
- **R30** Each successful download adds one entry at the top of History. Limit 100; the oldest are dropped. Failed and cancelled downloads are not recorded.
- **R31** Each entry has Play (opens the file in the default app), Show in folder (opens Explorer with the file selected) and Remove from list (never deletes the file). If the file no longer exists when Play or Show is pressed: `FileGone`, and nothing is opened. `Clear history` empties the list after a confirmation.
- **R32** Theme starts as `system`: it follows Windows, also while running. The theme button switches to the opposite of what is shown and stores `light` or `dark`; from then on Windows is no longer followed.

### Button states

| State | Paste | Options | Main action |
|---|---|---|---|
| Tools missing | disabled | disabled | Download disabled |
| Empty (no video) | on | folder, quality, audio on; name, subtitles off | Download disabled |
| Loading info | on | as Empty | Download disabled |
| Ready | on | all on (R17, R20) | Download enabled |
| Downloading | off | all off | Cancel |
| Cancelling | off | all off | `Cancelling`, disabled |

- **R33** The states above are exact.

## 3. Interface

Window: 1000 x 680, minimum 880 x 620, centred, title `YouTube Downloader`. Use `TitleBar::window_options()`.

```
[mark] YouTube Downloader     [ Download | History ]           [theme] _ [] X
+--------------------------------------------------------------------------+
| (globe) Paste a YouTube link                                 [ Paste ]    |
+--------------------------------------------------------------------------+
+------------------------------------+  +--------------------------------+
|                                    |  | File name   [ ............ .mp4]|
|          thumbnail 16:9            |  | Save to     [ folder path     ] |
|                             0:19   |  | Quality  [Best|1080p|720p|480p]  |
|  Title, up to 2 lines              |  | Audio only                  (o) |
|  Channel                           |  | Save subtitles              (o) |
+------------------------------------+  | [ English                   v ] |
                                         +--------------------------------+
+--------------------------------------------------------------------------+
| Downloading video            42% - 5.5 MB/s - 0:12 left     [ Cancel ]   |
| =====================--------------------------                          |
+--------------------------------------------------------------------------+
```

### Layout

| Part | Size |
|---|---|
| Page padding / gap between cards | 24 / 16 px |
| Card | 1 px border, radius 14, padding 16 (options: 20), no shadow |
| Link bar | full width, 56 high |
| Preview card | takes remaining width; thumbnail radius 10, `ObjectFit::Cover` |
| Options card | 360 wide, 16 px between groups, label 6 px above its control |
| Action bar | full width, 72 high; progress bar 6 px, buttons size large |
| Control radius | 8 px |

If the options card does not fit in height, it scrolls.

### Colours (hex)

| Token | Light | Dark |
|---|---|---|
| background, title bar | F4F7F6 | 0F1416 |
| card, popover, active tab | FFFFFF | 182022 |
| border, input | DCE4E2 | 2A3538 |
| foreground | 14201F | E8EEEE |
| muted, secondary, segmented track | E9EFED | 222C2F |
| muted foreground | 586968 | 9AA9AB |
| primary, focus ring, progress | 0F766E | 2DD4BF |
| primary hover / active | 0C625C / 0A524D | 5EE0D0 / 20B8A5 |
| on primary | FFFFFF | 06231F |
| switch off | C3CFCC | 3A474A |
| error text and icon | B42318 | FF8A7A |
| warning text and icon | 8A5A00 | F2C14E |

Teal is used only for the main action, active controls and progress. `Theme::change` reloads the default colours, so apply the palette with `Theme::update` after every change.

Type: `Segoe UI Variable Text` (theme `font_family`). Title 18 semibold; body 14; labels, badge and details 12, labels semibold.

### Controls and text

| Control | Detail |
|---|---|
| Mark | 20 px teal rounded square with `ArrowDown` icon |
| Link field | placeholder `Paste a YouTube link`; clear button; borderless in its card |
| Name field | label `File name`; suffix `.mp4` / `.m4a` in muted text |
| Folder button | label `Save to`; folder icon; path truncated with an ellipsis, full path as tooltip; `Choose a folder` if none |
| Quality | label `Quality`; segmented tabs |
| Switches | `Audio only`, `Save subtitles` |
| Subtitle select | shown only when Save subtitles is on and tracks exist |
| Main button | `Download` primary, `ArrowDown` icon; `Cancel` outline while running |
| Theme button | Sun icon in dark, Moon in light; tooltip `Switch to light theme` / `Switch to dark theme` |

Preview states: Empty = centred 40 px `Play` icon and `Your video will appear here`; Loading = skeletons for thumbnail and two text lines; Ready = thumbnail, duration badge (black 78 %, white text), title, channel; no thumbnail = muted panel with `Play` icon.

Action bar text: Empty `Paste a link to begin`; Loading `Looking up the video`; Ready `Ready to download`; after success `Saved <file name>` with a `CircleCheck` icon until the next change; error = icon plus message in the error colour, wrapping to at most 3 lines, full text as tooltip.

Notifications: success (`Saved <file name>`) and warnings only. Errors stay in the action bar, because notifications disappear.

History view: heading `History` with `Clear history` at the right; scrolling list of rows 64 high: `Play` or `File` icon (video/audio), title (1 line), second line `<file name> - <YYYY-MM-DD>`, then icon buttons `Play`, `FolderOpen`, `Close` with tooltips `Play`, `Show in folder`, `Remove from list`. Empty: `Inbox` icon and `Nothing downloaded yet`.

Dialogs: `Stop the download?` / `The download is not finished. Closing now will discard it.` / `Keep downloading`, `Stop and close`. `Clear history?` / `Your downloaded files will not be deleted.` / `Keep`, `Clear`.

Keyboard: Tab order is link, Paste, name, folder, quality, audio, subtitles, track, main button; visible teal focus ring. Enter in link = lookup; Ctrl+Enter = Download if enabled; Escape = Cancel while downloading, unless a dialog or menu is open; Ctrl+O = choose folder; Ctrl+H = switch view. The link field has focus at start. Icon-only buttons have accessibility labels equal to their tooltips. All shortcuts keep working after switching views, after a job ends and after removing a history row: when the focused control disappears, focus returns to the app's root element.

Use only icons in the default `assets::Assets` set (all named here are in it). No emoji.

## 4. Data

Location: `dirs::config_dir()\youtube-downloader\` (`%APPDATA%`). UTF-8, pretty JSON. Written to `<name>.tmp`, then renamed over the old file.

`settings.json`:

```json
{ "folder": "C:\\Users\\me\\Videos", "quality": "1080p", "audio_only": false,
  "subtitles": false, "theme": "system" }
```

`quality`: `best`, `1080p`, `720p`, `480p`. `theme`: `system`, `light`, `dark`. `folder` may be null.

`history.json`: array, newest first:

```json
[{ "title": "Me at the zoo", "path": "C:\\Users\\me\\Videos\\Me at the zoo.mp4",
   "kind": "video", "video_id": "jNQXAC9IVRw", "finished_at": 1798112520 }]
```

`kind`: `video` or `audio`. `finished_at`: Unix seconds, shown as a UTC date.

- **R34** Missing file: defaults, no message. Missing field: its default. Unknown field: ignored.
- **R35** Unreadable or invalid file (including an unknown enum value): use defaults, rename the bad file to `<name>.bad` (replacing an older one), show warning `DataReset`. The warning is kept until the window exists and is shown then. A damaged file, or a failure to rename it, never stops the app from starting. More than 100 history entries: keep the first 100.
- **R36** A failed save shows `DataSave` once per session; the app carries on.

## 5. Errors

Exact messages (`AppError` `Display`):

| Variant | Condition | Message |
|---|---|---|
| `Empty` | R4 | `Paste a YouTube link first.` |
| `Invalid` | R4 | `This is not a YouTube video link.` |
| `Playlist` | R4 | `Playlists are not supported. Paste the link of a single video.` |
| `Live` | R8 | `Live and upcoming streams cannot be downloaded.` |
| `ToolsMissing(names)` | R39 | `Missing: yt-dlp.exe, ffmpeg.exe. Put them in the "libs" folder next to the app and restart it.` (only the missing names) |
| `EmptyName` | R12 | `Enter a file name.` |
| `NoFolder` | R15 | `Choose a folder to save to.` |
| `FolderMissing` | R15 | `The folder no longer exists. Choose another one.` |
| `FolderNotWritable` | work folder cannot be created | `Cannot write to this folder. Choose another one.` |
| `Unavailable` | table below | `This video is unavailable.` |
| `Private` | table below | `This video is private.` |
| `SignIn` | table below | `YouTube asks for a sign-in for this video, so it cannot be downloaded.` |
| `Network` | table below | `Cannot reach YouTube. Check your internet connection and try again.` |
| `DiskFull` | table below | `There is not enough space on the disk.` |
| `Timeout` | R7 | `YouTube took too long to answer. Try again.` |
| `Tool(text)` | any other failure (R37, R38, R41) | `Download failed: <text>` |
| `Save(text)` | moving the final file failed | `Could not save the file: <text>` |
| `FileGone` | R31 | `The file was moved or deleted.` |

Warnings: `SubtitlesFailed` `The video was saved, but its subtitles could not be downloaded.` (`The audio was saved, ...` in audio mode); `DataReset` `Saved settings or history could not be read and were reset.`; `DataSave` `Settings and history could not be saved.`; `NoJsRuntime` `Some qualities may be missing. Install Node.js or Deno for full YouTube support.` (once per session).

- **R37** Classify the last stderr line starting `ERROR:`; first match wins, ignoring case:

| Contains | Error |
|---|---|
| `private video` | `Private` |
| `live event will begin`, `premieres in` (UNVERIFIED, from memory) | `Live` |
| `sign in to`, `confirm your age`, `members-only`, `join this channel` | `SignIn` |
| `no space left`, `errno 28` | `DiskFull` |
| `unable to connect`, `failed to establish`, `getaddrinfo`, `failed to resolve`, `timed out`, `connection reset` | `Network` |
| `video unavailable`, `video is unavailable`, `has been removed`, `not available` | `Unavailable` |
| anything else | `Tool` |

`Tool` text: drop `ERROR: `, a following `[...] ` and `ID: `, and everything from `; please report`; limit to 200 characters. With no ERROR line: `yt-dlp stopped with code <n>` (`unknown` if none).
- **R38** Exit code 0 without a `media.mp4` / `media.m4a` -> `Tool("no media file was produced")`. A non-zero exit code is a failure even if a file exists.

## 6. Architecture

| Module | Responsibility | GPUI? |
|---|---|---|
| `src/lib.rs` | module list | no |
| `src/link.rs` | R1-R4 | no |
| `src/filename.rs` | R11-R13 | no |
| `src/media.rs` | lookup JSON, tracks, R8, R9, R18, R19 | no |
| `src/command.rs` | yt-dlp arguments, `Quality` | no |
| `src/progress.rs` | line parsing, R24, R25 | no |
| `src/process.rs` | `ProcessRunner`, real runner, `CancelToken` | no |
| `src/engine.rs` | lookup and download flow | no |
| `src/tools.rs` | finding the programs | no |
| `src/store.rs` | settings and history | no |
| `src/error.rs` | `AppError`, `Warning`, R37 | no |
| `src/state.rs` | app phase, R33 | no |
| `src/main.rs`, `src/ui/{mod,theme,download_view,history_view}.rs` | window and rendering | yes |

Public library API (crate `youtube_downloader`); derive `Debug, Clone, PartialEq` where possible:

```rust
// link
pub struct VideoId(String);                       // as_str(), url() -> String (R3)
pub fn parse_link(input: &str) -> Result<VideoId, AppError>;
// filename
pub fn sanitize_file_name(raw: &str) -> String;
pub fn stem_from_input(raw: &str, ext: &str) -> Result<String, AppError>;              // R12
pub fn move_unique(from: &Path, folder: &Path, stem: &str, ext: &str) -> io::Result<PathBuf>; // R13
// media
pub struct SubtitleTrack { pub key: String, pub label: String, pub automatic: bool }
pub struct VideoInfo { pub id: VideoId, pub title: String, pub channel: String,
    pub duration: Option<u64>, pub subtitles: Vec<SubtitleTrack>,
    pub default_subtitle: Option<usize>, pub thumbnail: Option<Thumbnail> }
pub struct Thumbnail { pub bytes: Vec<u8>, pub kind: ThumbnailKind }                   // Webp, Jpeg, Png
pub fn parse_video_info(json: &str) -> Result<VideoInfo, AppError>;                    // thumbnail None
pub fn format_duration(seconds: u64) -> String;
// command
pub enum Quality { Best, P1080, P720, P480 }                                           // Default P1080
pub struct DownloadRequest { pub id: VideoId, pub title: String, pub folder: PathBuf, pub stem: String,
    pub quality: Quality, pub audio_only: bool, pub subtitle: Option<SubtitleTrack> }
pub fn lookup_args(id: &VideoId) -> Vec<OsString>;
pub fn download_args(req: &DownloadRequest, ffmpeg_dir: &Path) -> Vec<OsString>;
// progress
pub struct Progress { pub fraction: Option<f32>, pub label: &'static str,
    pub speed: Option<f64>, pub eta: Option<u64> }                                     // detail() -> String (R25)
pub struct ProgressTracker;                       // new(audio_only), update(&mut self, line: &str) -> Option<Progress>
// process
pub struct CancelToken;                           // Clone + Default; cancel(), is_cancelled()
pub enum OutputLine { Stdout(String), Stderr(String) }
pub struct ToolCommand { pub program: PathBuf, pub args: Vec<OsString>, pub dir: PathBuf,
    pub temp: PathBuf }                           // child's TEMP and TMP (R41)
pub enum Exit { Code(Option<i32>), Cancelled }
pub trait ProcessRunner: Send + Sync {
    fn run(&self, cmd: &ToolCommand, cancel: &CancelToken,
           on_line: &mut dyn FnMut(OutputLine)) -> io::Result<Exit>;
}
pub struct SystemRunner;
// engine
pub struct Engine;                                // new(Tools, Arc<dyn ProcessRunner>)
pub struct Saved { pub path: PathBuf, pub subtitle: Option<PathBuf>, pub warnings: Vec<Warning> }
pub enum Outcome<T> { Done(T), Cancelled }
impl Engine {
    pub fn lookup(&self, id: &VideoId, cancel: &CancelToken) -> Result<Outcome<(VideoInfo, Vec<Warning>)>, AppError>;
    pub fn download(&self, req: &DownloadRequest, cancel: &CancelToken,
                    on_progress: &mut dyn FnMut(Progress)) -> Result<Outcome<Saved>, AppError>;
}
// tools
pub struct Tools { pub yt_dlp: PathBuf, pub ffmpeg: PathBuf }
pub fn find_tools(exe_dir: &Path) -> Result<Tools, AppError>;
// store
pub enum ThemeChoice { System, Light, Dark }
pub struct Settings { pub folder: Option<PathBuf>, pub quality: Quality, pub audio_only: bool,
    pub subtitles: bool, pub theme: ThemeChoice }
pub enum MediaKind { Video, Audio }
pub struct HistoryEntry { pub title: String, pub path: PathBuf, pub kind: MediaKind,
    pub video_id: String, pub finished_at: u64 }
pub struct Store;                                 // new(dir: PathBuf)
impl Store {
    pub fn load_settings(&self) -> (Settings, Option<Warning>);
    pub fn save_settings(&self, s: &Settings) -> io::Result<()>;
    pub fn load_history(&self) -> (Vec<HistoryEntry>, Option<Warning>);
    pub fn save_history(&self, h: &[HistoryEntry]) -> io::Result<()>;
}
pub fn add_to_history(list: &mut Vec<HistoryEntry>, entry: HistoryEntry);              // R30
pub fn can_open(path: &Path) -> bool;             // an existing file ending in .mp4 or .m4a, any case
pub fn utc_date(seconds: u64) -> String;          // Unix seconds -> YYYY-MM-DD in UTC
// error
pub fn classify_tool_error(stderr: &str, code: Option<i32>) -> AppError;
// state
pub enum Phase { ToolsMissing, Empty, Loading, Ready, Downloading, Cancelling }
pub struct Controls { pub link: bool, pub paste: bool, pub name: bool, pub folder: bool, pub quality: bool,
    pub audio: bool, pub subtitles: bool, pub download: bool, pub cancel: bool }
pub fn controls(phase: Phase, audio_only: bool, has_subtitles: bool) -> Controls;
```

`link` is enabled in Empty, Loading and Ready. `cancel` is true only in Downloading.

### Commands

Every yt-dlp call starts with:
`--ignore-config --no-playlist --encoding utf-8 --js-runtimes node --js-runtimes bun --js-runtimes quickjs` (deno is on by default) and ends with `-- <canonical URL>`.

| Call | Arguments between |
|---|---|
| Lookup | `-J --no-simulate --skip-download --write-thumbnail -o thumb.%(ext)s` |
| Download | `-q --newline --progress --progress-delta 0.2`, the two templates, `--ffmpeg-location <dir>`, `--ignore-errors -o media.%(ext)s` |
| + video | `-f bv*+ba/b -S <R16> --merge-output-format mp4 --remux-video mp4` |
| + audio | R17 |
| + subtitles | `--write-subs` or `--write-auto-subs` (automatic track), `--sub-langs <key> --sub-format srt/vtt/best --convert-subs srt` |

`--ignore-errors` keeps a subtitle failure from stopping the video.

Templates (one argument each, after `--progress-template`):

```
download:YTD|%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(info.format_id)s|%(info.vcodec)s|%(info.acodec)s
postprocess:YTP|%(progress.status)s|%(progress.postprocessor)s
```

Missing values print as `NA`; a stream without video or audio has codec `none`; numbers may be decimal. Other or malformed lines are ignored.

### Flow

- Lookup runs in a new folder under `std::env::temp_dir()`, removed afterwards; the thumbnail is the `thumb.*` file there with extension webp, jpg, jpeg or png. The 60 s limit is applied by `Engine`.
- `SystemRunner`: `process_wrap::std::CommandWrap` with `CreationFlags(0x0800_0000)` (no console), `TEMP` and `TMP` set to `cmd.temp`, `KillOnDrop` and `JobObject`; stdin null. Two threads read stdout and stderr as bytes, lossy UTF-8, into a `std::sync::mpsc` channel. The caller loops on `recv_timeout(100 ms)`, checks the token, and on cancel calls `start_kill()` then `wait()`.
- `move_unique`: reserve the name with `File::create_new`, then `rename` over that empty file. If the rename fails, delete the reserved file.
- UI: each job runs `Engine` on a `std::thread` and sends events through `async_channel::unbounded`; a `cx.spawn_in` task receives them and updates the view. File reads and writes also stay off the UI thread, except the small JSON files at start.
- **R39** `find_tools` checks these folders in order, for each program separately: `exe_dir`, `exe_dir\libs`, `exe_dir\..\libs`, `exe_dir\..\..\libs` (the last finds the project's `libs` under `cargo run`). PATH and the working directory are not searched. Pass absolute paths. If missing, the message shows at start.
- **R40** If lookup stderr contains `No supported JavaScript runtime`, add `NoJsRuntime`.

### GPUI API (VERIFIED: compiled)

`application().with_assets(assets::Assets).run`, `init`, `open_window`, `TitleBar`, `TabBar::segmented`, `Tab`, `Input` / `InputState` / `InputEvent::PressEnter`, `Select` / `SelectState` / `SelectEvent::Confirm`, `Switch::on_change`, `Progress::value` (0-100), `Skeleton`, `Spinner`, `Button`, `Notification`, `Theme::change` / `update`, `observe_window_appearance`, `on_window_should_close`, `prompt_for_paths`, `img(Arc<Image>)` with `Image::from_bytes`, `actions!`, `bind_keys`, `on_window_closed`. Read in source: `cx.open_with_system`, `cx.reveal_path`, `cx.read_from_clipboard`, `window.open_alert_dialog`, `Progress::loading`.

UNVERIFIED, coder to confirm against the crate source: alert-dialog builder methods and button labels; whether a segmented `TabBar` takes keyboard focus and can be disabled as a whole (else disable each `Tab`); tooltip on plain text; `clear` button focus order.

## 7. Dependencies

| Crate | Version, features | Why |
|---|---|---|
| `gpui-kit` | 1.1.0, defaults | UI; no webview |
| `process-wrap` | 11.1, no defaults, `std job-object creation-flags kill-on-drop` | stops the whole process tree without our own `unsafe` |
| `async-channel` | 2 | thread to UI events |
| `serde` (derive), `serde_json` | 1 | JSON |
| `thiserror` | 2 | error type |
| `dirs` | 6 | Downloads and settings folders |
| `tracing`, `tracing-subscriber` | 0.1 / 0.3 | log to stderr; visible in debug builds only |
| dev: `tempfile` | 3 | test folders |

Remove `yt-dlp` and `tokio`:
- The `yt-dlp` crate picks the closest height at or **above** the target, not a maximum, and downloads the streams with its own HTTP code instead of yt-dlp's. Its process helper has no cancel parameter.
- With blocking work on two or three threads and GPUI's own executor, a second async runtime adds nothing.

No HTTP crate: GPUI's default client always fails, so yt-dlp fetches the thumbnail.

## 8. Constraints

- The UI thread never waits for a process, network or media file work. Progress reaches the UI at most about 5 times a second.
- Programs are started directly with an argument list, never through a shell. `--` precedes the URL, and the URL is rebuilt from a checked ID (R3).
- Play and Show in folder act only on History paths for which `store::can_open` is true; otherwise `FileGone`. This check and `store::utc_date` live in the library, not in the UI.
- No console window: `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` and the no-window flag for children.
- Do not log links, titles or paths above debug level.
- Windows 11 x64, Rust 2024 edition. `libs/` stays out of git. README: what the app does, where to put the two programs, that Node.js 22+ or Deno is recommended, `cargo run --release`.

## 9. Examples

| Input | Result |
|---|---|
| `https://youtu.be/dQw4w9WgXcQ?list=RDx&t=3` | ID `dQw4w9WgXcQ` |
| `youtube.com/shorts/aqz-KE-bpKQ` | ID `aqz-KE-bpKQ` |
| `https://www.youtube.com/watch?list=PL1&v=jNQXAC9IVRw` | ID `jNQXAC9IVRw` |
| `https://www.youtube.com/playlist?list=PL1` | `Playlist` |
| `https://www.youtube.com/watch?v=short`, `https://youtube.com.evil.com/watch?v=jNQXAC9IVRw`, `--version` | `Invalid` |

| Title | `sanitize_file_name` |
|---|---|
| `AC/DC: Live? "Best"` | `AC DC Live Best` |
| `  Hello...  ` | `Hello` |
| `con` / `NUL.txt` | `_con` / `_NUL.txt` |
| `???` | `video` |
| `日本 è` | `日本 è` |

Progress, new tracker in video mode, one after another:

| Line | Result |
|---|---|
| `YTD\|downloading\|440\|NA\|NA\|320064.8\|NA\|NA\|NA\|NA` | `None` |
| `YTD\|downloading\|500\|1000\|NA\|5500000\|12\|160\|avc1.4D400B\|none` | 0.425, `Downloading video`, detail `42% - 5.5 MB/s - 0:12 left` |
| `YTD\|finished\|1000\|1000\|NA\|NA\|NA\|160\|avc1.4D400B\|none` | 0.85 |
| `YTD\|downloading\|500\|1000\|NA\|NA\|NA\|140\|none\|mp4a.40.2` | 0.90, `Downloading audio` |
| `YTP\|started\|Merger` | 0.95, `Finishing` |

Errors: `ERROR: [youtube] aaaaaaaaaaa: This video is unavailable` -> `Unavailable`. `ERROR: [youtube] jNQXAC9IVRw: Unable to download API page: ... Failed to establish a new connection ...` -> `Network`. `ERROR: [youtube] PhI1EBqEcmc: This live event will begin in 3 days.` -> `Live`.

| `can_open` | Result |
|---|---|
| existing `a.mp4`, existing `b.M4A` | true |
| existing `c.exe`; missing `d.mp4`; a folder, even one named `e.mp4`; empty path | false |

| `utc_date` | Result |
|---|---|
| 0 | `1970-01-01` |
| 951782400 | `2000-02-29` |
| 1798761599 / 1798761600 | `2026-12-31` / `2027-01-01` |
| 1798112520 | `2026-12-24` |

Download into a folder that already has `Me at the zoo.mp4`, subtitles `en`: creates `Me at the zoo (1).mp4` and `Me at the zoo (1).en.srt`; no `.ytdl-*` folder remains.

## 10. Acceptance criteria

| Rules | Check |
|---|---|
| R1-R4, R8-R12, R16-R19, R24, R25, R33, R37 | unit tests with the tables above |
| R41 | fake `ProcessRunner`, lookup and download: during the run `cmd.temp` exists, is empty, differs per call and is outside the target folder; after success, failure, cancel and timeout it is gone, even with files in it. `SystemRunner`: the child sees `TEMP` and `TMP` equal to `cmd.temp` |
| R13, R21, R23, R26, R38 | `Engine` with a fake `ProcessRunner` that writes files into `cmd.dir`: success, failure, cancel, missing subtitle; no `.ytdl-*` folder left |
| R7, R40 | `Engine::lookup` with a fake runner printing sample JSON and writing `thumb.webp` |
| R14, R15, R39 | temporary folders |
| R30, R34, R35 | `Store` in a temporary folder: missing, partial, corrupt, 101 entries |
| R31 (file check), history dates | `can_open` and `utc_date` with the section 9 tables |
| Security | every argument list ends with `--` and the canonical URL; user text and target folder never appear in it |
| R5, R6, R20, R22, R27-R29, R31, R32, R36, section 3 | by hand in the running app, light and dark, at 1000 x 680 and 880 x 620 |
| R27 | by hand: close during a lookup; no question, the app exits within about 3 s, no `youtube-downloader-tmp-*` folder left |
| R35 | by hand: start with a damaged `settings.json`; the window opens and shows the `DataReset` warning |
| Keyboard | by hand: Ctrl+H, Ctrl+O and Ctrl+Enter still work after switching views, after a job ends and after removing a history row |
| Real run (by hand) | `jNQXAC9IVRw` at 480p with English subtitles gives `.mp4` and `.en.srt`; audio only gives `.m4a`; cancel leaves no yt-dlp, ffmpeg or node process started by the app |
| All | `check.ps1` passes; `cargo tree` shows no webview crate, `tokio` is not a direct dependency |

## 11. Assumptions and open questions

Assumptions:
1. The GUI replaces the demo; no CLI is kept.
2. Audio format is `.m4a` (AAC): usually no re-encoding.
3. Default quality is 1080p. "Best" can give 4K in VP9 or AV1 inside `.mp4`, which some players cannot play; H.264 is preferred at equal resolution and frame rate.
4. Existing files get a number instead of an overwrite question.
5. One subtitle track per download; machine-translated tracks are not offered.
6. Texts are in English. No custom `.exe` icon.
7. A JavaScript runtime is recommended, not required: yt-dlp calls running without one deprecated and says some formats may be missing. Node.js 26 is on this machine.

Not checked: real texts for private, age-restricted, members-only and disk-full errors (R37 patterns come from memory), and `premieres in`; HDR videos; `res:N` with only larger sizes available, or on a real vertical video; the final look of the window against section 3.

No open question blocks the work.
