use std::fmt::Write as _;
use std::io::Read;
use std::process::{Command, Stdio};

/// `sleepytoken ideas | head` closes stdout after the first lines. The ideas
/// listing must stop quietly instead of panicking on the broken pipe (issue #148).
#[test]
fn ideas_does_not_panic_when_stdout_closes_early() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tmp.path().join("state");
    let notes = tmp.path().join("notes");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::create_dir_all(&notes).unwrap();

    let notes_escaped = notes.to_string_lossy().replace('\\', "\\\\");
    let config = format!("[sources]\nonly = [\"markdown\"]\nmarkdown = [\"{notes_escaped}\"]\n");
    std::fs::write(state.join("config.toml"), config).unwrap();

    let mut md = String::new();
    for i in 0..3000 {
        // Per-line unique words keep the ranker from merging the lines into one
        // candidate, so the listing is long enough to overfill the pipe buffer.
        writeln!(md, "- [ ] Build idea{i:04} alpha{i:04} beta{i:04}").unwrap();
    }
    std::fs::write(notes.join("many.md"), md).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", &state)
        .env("NO_COLOR", "1")
        .args(["ideas", "--limit", "3000"])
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
