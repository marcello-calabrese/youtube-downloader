//! Rules R26 and R41 for real processes. Uses only programs that are part of Windows.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::tempdir;
use youtube_downloader::process::{
    CancelToken, Exit, OutputLine, ProcessRunner, SystemRunner, ToolCommand,
};

/// A command for `cmd.exe`, run in `dir`, which is also its folder for temporary files.
fn cmd(args: &[&str], dir: &Path) -> ToolCommand {
    let windows = std::env::var_os("SystemRoot").expect("SystemRoot is always set on Windows");
    ToolCommand {
        program: PathBuf::from(windows).join("System32").join("cmd.exe"),
        args: args.iter().map(Into::into).collect(),
        dir: dir.to_owned(),
        temp: dir.to_owned(),
    }
}

#[test]
fn section_6_runner_reports_output_and_exit_code() {
    let dir = tempdir().expect("temp folder");
    let command = cmd(&["/c", "echo out& echo err>&2& exit 3"], dir.path());
    let mut lines = Vec::new();

    let exit = SystemRunner
        .run(&command, &CancelToken::default(), &mut |line| {
            lines.push(line);
        })
        .expect("cmd.exe starts");

    assert_eq!(exit, Exit::Code(Some(3)));
    assert!(lines.contains(&OutputLine::Stdout("out".to_owned())));
    assert!(lines.contains(&OutputLine::Stderr("err".to_owned())));
}

#[test]
fn section_6_runner_fails_for_a_missing_program() {
    let dir = tempdir().expect("temp folder");
    let command = ToolCommand {
        program: dir.path().join("missing.exe"),
        args: Vec::new(),
        dir: dir.path().to_owned(),
        temp: dir.path().to_owned(),
    };

    let result = SystemRunner.run(&command, &CancelToken::default(), &mut |_| {});

    assert!(result.is_err());
}

#[test]
fn rule_41_the_program_gets_its_own_temp_and_tmp() {
    let root = tempdir().expect("temp folder");
    let temp = root.path().join("own");
    fs::create_dir(&temp).expect("create the temporary folder");
    let command = ToolCommand {
        temp: temp.clone(),
        ..cmd(&["/c", "echo TEMP=%TEMP%& echo TMP=%TMP%"], root.path())
    };
    let mut lines = Vec::new();

    let exit = SystemRunner
        .run(&command, &CancelToken::default(), &mut |line| {
            lines.push(line);
        })
        .expect("cmd.exe starts");

    assert_eq!(exit, Exit::Code(Some(0)));
    let expected =
        ["TEMP", "TMP"].map(|name| OutputLine::Stdout(format!("{name}={}", temp.display())));
    assert_eq!(lines, expected);
}

#[test]
fn rule_26_cancel_stops_the_program_and_its_children() {
    let root = tempdir().expect("temp folder");
    let work = root.path().join("work");
    fs::create_dir(&work).expect("create the work folder");
    // cmd.exe starts ping.exe as a child, which would run for about 30 seconds. It only
    // contacts this computer.
    let command = cmd(&["/c", "ping", "-n", "30", "127.0.0.1"], &work);
    let cancel = CancelToken::default();
    let start = Instant::now();

    let exit = SystemRunner
        // The first line of output proves that the child is running.
        .run(&command, &cancel, &mut |_| cancel.cancel())
        .expect("cmd.exe starts");

    assert_eq!(exit, Exit::Cancelled);
    // Windows refuses to delete the working folder of a running program, so this works only
    // once ping.exe has ended too.
    while fs::remove_dir(&work).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "a child process is still running"
        );
        thread::sleep(Duration::from_millis(50));
    }
}
