use std::io::Read;
use std::process::{Command, Stdio};

/// `sleepytoken status | head` closes stdout after the first lines. The status
/// listing must stop quietly instead of panicking on the broken pipe.
#[test]
fn status_does_not_panic_when_stdout_closes_early() {
    let tmp = tempfile::tempdir().unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", tmp.path().join("state"))
        .env("PATH", tmp.path())
        .env("NO_COLOR", "1")
        .args(["status"])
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
