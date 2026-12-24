//! File names: cleaning titles and placing files without overwriting (rules R11 to R13).

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use crate::error::AppError;

/// Longest file name stem, counted the way Windows counts (UTF-16 units).
const MAX_UNITS: usize = 120;
/// Highest number tried in `Name (n).ext`.
const MAX_NUMBER: u32 = 999;
/// Stem used when nothing is left after cleaning.
const FALLBACK: &str = "video";
/// Names Windows reserves for devices.
const DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Turns any text into a file name stem that Windows accepts.
///
/// # Arguments
/// * `raw` - a video title or the text typed by the user.
///
/// # Returns
/// A non-empty stem without reserved characters, at most 120 UTF-16 units long
/// (one more if a device name had to be prefixed).
///
/// # Examples
/// ```
/// use youtube_downloader::filename::sanitize_file_name;
///
/// assert_eq!(sanitize_file_name("AC/DC: Live?"), "AC DC Live");
/// ```
pub fn sanitize_file_name(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .filter_map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");

    let mut units = 0;
    let cut: String = trim_end(collapsed.trim_start_matches(' '))
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_UNITS
        })
        .collect();
    let name = trim_end(&cut);

    let base = name.split('.').next().unwrap_or_default().trim_end();
    if DEVICE_NAMES.iter().any(|d| d.eq_ignore_ascii_case(base)) {
        format!("_{name}")
    } else if name.is_empty() {
        FALLBACK.to_owned()
    } else {
        name.to_owned()
    }
}

/// Removes spaces and dots from the end.
fn trim_end(name: &str) -> &str {
    name.trim_end_matches([' ', '.'])
}

/// Cleans the text of the name field before a download (rule R12).
///
/// # Arguments
/// * `raw` - the text of the name field.
/// * `ext` - the extension shown next to the field, such as `mp4`.
///
/// # Returns
/// The stem to use, with a typed copy of the extension removed once.
///
/// # Errors
/// [`AppError::EmptyName`] if the text is blank.
pub fn stem_from_input(raw: &str, ext: &str) -> Result<String, AppError> {
    let text = raw.trim();
    if text.is_empty() {
        return Err(AppError::EmptyName);
    }
    let suffix = format!(".{}", ext.trim_start_matches('.'));
    // `get` returns `None` instead of panicking if the cut would split a character.
    let stem = text
        .len()
        .checked_sub(suffix.len())
        .and_then(|at| Some((text.get(..at)?, text.get(at..)?)))
        .filter(|(_, end)| end.eq_ignore_ascii_case(&suffix))
        .map_or(text, |(stem, _)| stem);
    Ok(sanitize_file_name(stem))
}

/// Moves `from` into `folder` as `stem.ext`, adding ` (n)` rather than overwriting (rule R13).
///
/// # Arguments
/// * `from` - the finished file, on the same drive as `folder`.
/// * `folder` - the target folder.
/// * `stem` - file name without extension.
/// * `ext` - extension, such as `mp4`.
///
/// # Returns
/// The path the file now has.
///
/// # Errors
/// The I/O error if the name cannot be reserved or the move fails, or `AlreadyExists` if every
/// name up to `stem (999).ext` is taken.
pub fn move_unique(from: &Path, folder: &Path, stem: &str, ext: &str) -> io::Result<PathBuf> {
    let ext = ext.trim_start_matches('.');
    for number in 0..=MAX_NUMBER {
        let name = if number == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({number}).{ext}")
        };
        let target = folder.join(name);
        // `create_new` fails if the name exists, so checking and reserving is one step.
        match File::create_new(&target) {
            Ok(reserved) => drop(reserved),
            Err(_) if target.exists() => continue,
            Err(error) => return Err(error),
        }
        if let Err(error) = fs::rename(from, &target) {
            if let Err(cleanup) = fs::remove_file(&target) {
                tracing::warn!("could not remove a reserved file: {cleanup}");
            }
            return Err(error);
        }
        return Ok(target);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "too many files with this name",
    ))
}
