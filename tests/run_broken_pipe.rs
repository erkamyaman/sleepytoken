#![cfg(unix)]

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};

/// `sleepytoken run | head -1` closes stdout after the first line. The night must
/// go on and write its report; only the printing stops (issue #528).
#[test]
fn run_keeps_going_when_stdout_closes_early() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("state");
    let out = tmp.path().join("out");
    std::fs::create_dir_all(&home).unwrap();
    let config = tmp.path().join("config.toml");
    std::fs::write(
        &config,
        "[sources]\nonly = [\"markdown\"]\n[agents.fake]\ncommand = [\"sh\", \"-c\", \"touch SPEC.md DONE.md\", \"{prompt}\"]\n",
    )
    .unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", &home)
        .env("SLEEPYTOKEN_NO_NOTIFY", "1")
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(&config)
        .args(["run", "--agents", "fake", "--for", "3m", "--out"])
        .arg(&out)
        .arg("Add a dark mode toggle")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // Read one line, then close our end of the pipe, the same way `head -1` does.
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    stdout.read_line(&mut first).unwrap();
    drop(stdout);

    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    let status = child.wait().unwrap();

    assert!(!stderr.contains("panicked"), "{stderr}");
    assert!(status.success(), "{status:?}: {stderr}");
    let night = std::fs::read_dir(&out)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(
        night.join("REPORT.md").exists(),
        "no REPORT.md in {night:?}"
    );
}
