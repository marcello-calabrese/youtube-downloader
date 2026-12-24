//! Finding yt-dlp and ffmpeg (rule R39).

use std::path::{Path, PathBuf};

use crate::error::AppError;

const YT_DLP: &str = "yt-dlp.exe";
const FFMPEG: &str = "ffmpeg.exe";
/// Folders searched, relative to the app's own folder. PATH is never searched.
const FOLDERS: [&str; 4] = ["", "libs", "../libs", "../../libs"];

/// Where the helper programs are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    /// Absolute path of yt-dlp.
    pub yt_dlp: PathBuf,
    /// Absolute path of ffmpeg.
    pub ffmpeg: PathBuf,
}

/// Looks for the helper programs near the app.
///
/// # Arguments
/// * `exe_dir` - the folder of the running app.
///
/// # Returns
/// The paths of both programs.
///
/// # Errors
/// [`AppError::ToolsMissing`] with the names of the programs not found.
pub fn find_tools(exe_dir: &Path) -> Result<Tools, AppError> {
    let find = |name: &str| {
        FOLDERS
            .iter()
            .map(|folder| exe_dir.join(folder).join(name))
            // `absolute` also resolves the `..` parts, without touching the disk.
            .filter_map(|path| std::path::absolute(path).ok())
            .find(|path| path.is_file())
    };
    match (find(YT_DLP), find(FFMPEG)) {
        (Some(yt_dlp), Some(ffmpeg)) => Ok(Tools { yt_dlp, ffmpeg }),
        (yt_dlp, ffmpeg) => {
            let missing = [(YT_DLP, yt_dlp), (FFMPEG, ffmpeg)]
                .into_iter()
                .filter(|(_, path)| path.is_none())
                .map(|(name, _)| name.to_owned())
                .collect();
            Err(AppError::ToolsMissing(missing))
        }
    }
}
