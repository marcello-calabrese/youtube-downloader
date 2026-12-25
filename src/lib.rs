//! Core of the YouTube Downloader: everything except the window.
//!
//! None of these modules depends on the UI toolkit, so they can be tested on their own.

pub mod command;
pub mod engine;
pub mod error;
pub mod filename;
pub mod link;
pub mod media;
pub mod process;
pub mod progress;
pub mod state;
pub mod store;
pub mod tools;
