//! The command line, run as a real process.
use std::process::{Command, Stdio};

#[test]
fn a_reader_that_stops_early_is_not_a_crash() {
    // like `horse machine | head -1`: the reader is gone before horse prints
    let mut child = Command::new(env!("CARGO_BIN_EXE_horse"))
        .arg("machine")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn an_unknown_command_fails_and_lists_the_commands() {
    let out = Command::new(env!("CARGO_BIN_EXE_horse"))
        .arg("nonsense")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("\"nonsense\"") && err.contains("toggle"),
        "{err}"
    );
}

#[test]
fn quit_with_nothing_running_says_so() {
    let dir = tempfile_dir();
    let out = Command::new(env!("CARGO_BIN_EXE_horse"))
        .arg("quit")
        .env("XDG_RUNTIME_DIR", &dir)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "Super Power Horse is not running."
    );
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("horse-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // a stale pid file from a horse that is gone must not matter
    std::fs::write(d.join("super-power-horse.pid"), "999999999").unwrap();
    d
}

#[test]
fn version_prints_the_package_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_horse"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("horse {}", env!("CARGO_PKG_VERSION"))
    );
}
