# YouTube Downloader

A small Windows 11 desktop app that downloads one YouTube video at a time: paste a link, check the
preview, choose a folder, name and quality, then download. It can also save only the audio
(`.m4a`), save subtitles (`.srt`), and keeps a history of what you downloaded.

## Setup

1. Get [`yt-dlp.exe`](https://github.com/yt-dlp/yt-dlp/releases) and
   [`ffmpeg.exe`](https://ffmpeg.org/download.html).
2. Put both in a `libs` folder at the root of this project (or next to the built app).
3. Recommended: install [Node.js](https://nodejs.org/) 22 or newer, or
   [Deno](https://deno.com/). Without a JavaScript runtime some qualities may be missing.

## Run

```
cargo run --release
```

## Keyboard

| Keys | Action |
|---|---|
| Enter in the link field | Look up the video |
| Ctrl+Enter | Download |
| Escape | Cancel a download |
| Ctrl+O | Choose the folder |
| Ctrl+H | Switch between Download and History |

Settings and history are stored in `%APPDATA%\youtube-downloader`.

Only download videos you have the right to save.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Installation files

Download a Windows installer:

- [Setup executable (.exe)](installer/youtube-downloader_0.1.0_x64-setup.exe)
- [Windows Installer package (.msi)](installer/youtube-downloader_0.1.0_x64_en-US.msi)
