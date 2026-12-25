//! Running a helper program with live output and cancellation.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use process_wrap::std::{ChildWrapper, CommandWrap, CreationFlags, JobObject, KillOnDrop};

/// Windows flag that stops a console window from appearing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How often cancellation is checked while the program is quiet.
const POLL: Duration = Duration::from_millis(100);

/// A flag to ask a running job to stop. Clones share the same flag.
// `Arc` is a shared, thread-safe reference; `AtomicBool` can be changed without a lock.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// Asks the job to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether [`CancelToken::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// One line of output, without its line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputLine {
    /// From standard output.
    Stdout(String),
    /// From standard error.
    Stderr(String),
}

/// A program to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCommand {
    /// Absolute path of the program.
    pub program: PathBuf,
    /// Arguments, passed as they are (no shell).
    pub args: Vec<OsString>,
    /// Working directory.
    pub dir: PathBuf,
    /// Folder the program gets as `TEMP` and `TMP`, for its own temporary files.
    pub temp: PathBuf,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// The program ended on its own with this exit code.
    Code(Option<i32>),
    /// It was stopped through the [`CancelToken`].
    Cancelled,
}

/// Runs programs. A trait (like a Python protocol) so that tests can use a fake.
pub trait ProcessRunner: Send + Sync {
    /// Runs `cmd` to the end, or until `cancel` is set.
    ///
    /// # Arguments
    /// * `cmd` - the program to start.
    /// * `cancel` - checked while the program runs.
    /// * `on_line` - called on the calling thread for every output line.
    ///
    /// # Returns
    /// How the run ended.
    ///
    /// # Errors
    /// The I/O error if the program cannot be started or waited for.
    fn run(
        &self,
        cmd: &ToolCommand,
        cancel: &CancelToken,
        on_line: &mut dyn FnMut(OutputLine),
    ) -> io::Result<Exit>;
}

/// Starts real processes, grouped in a Windows job so that their children end with them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemRunner;

impl ProcessRunner for SystemRunner {
    fn run(
        &self,
        cmd: &ToolCommand,
        cancel: &CancelToken,
        on_line: &mut dyn FnMut(OutputLine),
    ) -> io::Result<Exit> {
        let mut command = CommandWrap::with_new(&cmd.program, |command| {
            command
                .args(&cmd.args)
                .current_dir(&cmd.dir)
                .env("TEMP", &cmd.temp)
                .env("TMP", &cmd.temp)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        });
        command
            .wrap(CreationFlags(CREATE_NO_WINDOW))
            .wrap(KillOnDrop)
            .wrap(JobObject);
        let mut child = command.spawn()?;

        let (sender, receiver) = mpsc::channel();
        if let Some(stdout) = child.stdout().take() {
            forward_lines(stdout, sender.clone(), OutputLine::Stdout);
        }
        if let Some(stderr) = child.stderr().take() {
            forward_lines(stderr, sender.clone(), OutputLine::Stderr);
        }
        // With this last sender gone, the channel closes when both readers finish.
        drop(sender);

        loop {
            if cancel.is_cancelled() {
                return stop(child.as_mut());
            }
            match receiver.recv_timeout(POLL) {
                Ok(line) => on_line(line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(Exit::Code(status.code()));
            }
            if cancel.is_cancelled() {
                return stop(child.as_mut());
            }
            thread::sleep(POLL);
        }
    }
}

/// Kills the whole process tree and waits for it to end.
fn stop(child: &mut dyn ChildWrapper) -> io::Result<Exit> {
    child.start_kill()?;
    child.wait()?;
    Ok(Exit::Cancelled)
}

/// Sends each line of `pipe` through `sender` from a new thread.
fn forward_lines(
    pipe: impl Read + Send + 'static,
    sender: Sender<OutputLine>,
    wrap: fn(String) -> OutputLine,
) {
    thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&bytes);
                    if sender
                        .send(wrap(line.trim_end_matches(['\r', '\n']).to_owned()))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(error) => {
                    tracing::warn!("could not read tool output: {error}");
                    break;
                }
            }
        }
    });
}
