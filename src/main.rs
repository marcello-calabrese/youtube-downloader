// Step 1: Install the yt-dlp and ffmpeg binaries in the system.

use yt_dlp::Downloader;
use std::path::PathBuf;
use yt_dlp::client::Libraries;


#[tokio::main]
pub async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let libraries_dir = PathBuf::from("libs");
    let output = PathBuf::from("output");

    let youtube = libraries_dir.join("yt-dlp");
    let ffmpeg = libraries_dir.join("ffmpeg");

    let libraries = Libraries::new(youtube, ffmpeg);
    let downloader = Downloader::builder(libraries, output)
    .build()
    .await?;

    let url = String::from("https://www.youtube.com/watch?v=DDD26gtj0_g");
    let video = downloader.fetch_video_infos(url).await?;
    let video_path = downloader.download_video(&video, "test-video.mp4").await?;
    println!("the video path is: {:?}", video_path);

    Ok(())

}
