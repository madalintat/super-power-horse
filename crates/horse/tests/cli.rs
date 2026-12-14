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
