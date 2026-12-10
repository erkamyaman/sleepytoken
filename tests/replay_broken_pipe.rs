use std::io::Read;
use std::process::{Command, Stdio};

/// `sleepytoken replay | head` closes stdout after a few lines. The replay loop
/// must stop quietly instead of panicking on the broken pipe (issue #15).
#[test]
fn replay_does_not_panic_when_stdout_closes_early() {
    let tmp = tempfile::tempdir().unwrap();
    let night = tmp.path().join("night");
    std::fs::create_dir_all(&night).unwrap();

    let events: String = (0..40)
        .map(|i| {
            format!(
                r#"{{"t":"2026-01-01T00:{i:02}:00+00:00","kind":"agent","agent":"steady","task":"","msg":"line {i}"}}"#
            ) + "\n"
        })
        .collect();
    std::fs::write(night.join("events.jsonl"), events).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", tmp.path().join("state"))
        .env("NO_COLOR", "1")
        .args(["replay", "--seconds", "0"])
        .arg(&night)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // Read a little, then close our end of the pipe while the child still has
    // more lines queued up, the same way `head` does.
    let mut stdout = child.stdout.take().unwrap();
    let mut buf = [0u8; 64];
    let _ = stdout.read(&mut buf);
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
}
