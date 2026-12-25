//! Settings and history, saved as JSON (rules R29, R30, R34, R35).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::command::Quality;
use crate::error::Warning;

const SETTINGS_FILE: &str = "settings.json";
const HISTORY_FILE: &str = "history.json";
/// Most history entries kept.
const HISTORY_LIMIT: usize = 100;

/// The colour theme chosen by the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follow Windows.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// What is remembered between runs.
// `#[serde(default)]` fills any field missing from the file with its default value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Folder to save to.
    pub folder: Option<PathBuf>,
    /// Video quality.
    pub quality: Quality,
    /// Save only the sound.
    pub audio_only: bool,
    /// Save subtitles.
    pub subtitles: bool,
    /// Colour theme.
    pub theme: ThemeChoice,
}

/// Whether a history entry is a video or a sound file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    /// A `.mp4` video.
    #[default]
    Video,
    /// A `.m4a` sound file.
    Audio,
}

/// One successful download.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEntry {
    /// Video title.
    pub title: String,
    /// Saved file.
    pub path: PathBuf,
    /// Video or audio.
    pub kind: MediaKind,
    /// YouTube video ID.
    pub video_id: String,
    /// When it finished, in Unix seconds.
    pub finished_at: u64,
}

/// Reads and writes the two JSON files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// Creates a store.
    ///
    /// # Arguments
    /// * `dir` - the folder holding the files; created on the first save.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// Loads the settings.
    ///
    /// # Returns
    /// The settings (defaults if there are none), and [`Warning::DataReset`] if the file was
    /// unreadable and has been renamed to `settings.json.bad`.
    pub fn load_settings(&self) -> (Settings, Option<Warning>) {
        self.load(SETTINGS_FILE)
    }

    /// Saves the settings.
    ///
    /// # Errors
    /// The I/O error if the file cannot be written.
    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        self.save(SETTINGS_FILE, s)
    }

    /// Loads the history, newest first.
    ///
    /// # Returns
    /// At most 100 entries, and [`Warning::DataReset`] if the file was unreadable.
    pub fn load_history(&self) -> (Vec<HistoryEntry>, Option<Warning>) {
        let (mut history, warning): (Vec<HistoryEntry>, _) = self.load(HISTORY_FILE);
        history.truncate(HISTORY_LIMIT);
        (history, warning)
    }

    /// Saves the history.
    ///
    /// # Errors
    /// The I/O error if the file cannot be written.
    pub fn save_history(&self, h: &[HistoryEntry]) -> io::Result<()> {
        self.save(HISTORY_FILE, h)
    }

    // `T: DeserializeOwned + Default` means: any type that can be read from JSON and has a
    // default value.
    fn load<T: DeserializeOwned + Default>(&self, name: &str) -> (T, Option<Warning>) {
        let path = self.dir.join(name);
        let parsed = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::from),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return (T::default(), None),
            Err(error) => Err(error),
        };
        match parsed {
            Ok(value) => (value, None),
            Err(error) => {
                tracing::warn!("could not read {name}: {error}");
                if let Err(error) = fs::rename(&path, self.dir.join(format!("{name}.bad"))) {
                    tracing::warn!("could not set {name} aside: {error}");
                }
                (T::default(), Some(Warning::DataReset))
            }
        }
    }

    // `?Sized` also allows slices, whose size is only known at run time.
    fn save<T: Serialize + ?Sized>(&self, name: &str, value: &T) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let temporary = self.dir.join(format!("{name}.tmp"));
        fs::write(&temporary, serde_json::to_vec_pretty(value)?)?;
        // Renaming replaces the old file in one step, so it is never half written.
        fs::rename(temporary, self.dir.join(name))
    }
}

/// Puts `entry` at the top of the history and drops entries beyond 100.
pub fn add_to_history(list: &mut Vec<HistoryEntry>, entry: HistoryEntry) {
    list.insert(0, entry);
    list.truncate(HISTORY_LIMIT);
}

/// Whether the app may open a history file: it exists and is one of the types the app saves.
///
/// # Arguments
/// * `path` - the file named by a history entry.
///
/// # Returns
/// `true` for an existing file ending in `.mp4` or `.m4a`, in any case of letters.
pub fn can_open(path: &Path) -> bool {
    let known = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4") || ext.eq_ignore_ascii_case("m4a"));
    known && path.is_file()
}

/// The UTC date of a Unix time.
///
/// # Arguments
/// * `seconds` - seconds since 1970-01-01 00:00 UTC.
///
/// # Returns
/// The date as `YYYY-MM-DD`.
pub fn utc_date(seconds: u64) -> String {
    // Howard Hinnant's "civil_from_days": counts in 400-year cycles that start on 1 March.
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 {
        march_month + 3
    } else {
        march_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
