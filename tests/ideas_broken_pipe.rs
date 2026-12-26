mod common;

use std::fmt::Write as _;
use std::io::Read;
use std::process::Stdio;

/// `sleepytoken ideas | head` closes stdout after the first lines. A list
/// longer than the pipe buffer must stop quietly instead of panicking on the
/// broken pipe, in the plain listing and with `--json`.
#[test]
fn ideas_does_not_panic_when_stdout_closes_early() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("state");
    let notes = tmp.path().join("notes");
    let repos = tmp.path().join("repos");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::create_dir_all(&repos).unwrap();
    std::fs::write(
        home.join("config.toml"),
        format!(
            "[sources]\nonly = [\"markdown\"]\nmarkdown = [{:?}]\nrepos = [{:?}]\n",
            notes.display().to_string(),
            repos.display().to_string()
        ),
    )
    .unwrap();

    // 1000 ideas with different words, so none of them merge and the listing
    // is far longer than the pipe buffer.
    let mut md = String::new();
    let mut seed: u64 = 1;
    for _ in 0..1000 {
        md.push_str("- [ ] Build");
        for _ in 0..4 {
            md.push(' ');
            for _ in 0..7 {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                md.push((b'a' + ((seed >> 33) % 26) as u8) as char);
            }
        }
        writeln!(md).unwrap();
    }
    std::fs::write(notes.join("many.md"), md).unwrap();

    for args in [
        &["ideas", "--limit", "1000"][..],
        &["ideas", "--limit", "1000", "--json"][..],
    ] {
        let mut child = common::sleepytoken(&home)
            .env("SLEEPYTOKEN_HOME", &home)
            .env("NO_COLOR", "1")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        // Read a little, then close our end of the pipe while the child still
        // has more lines queued up, the same way `head` does.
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

        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
        assert!(status.success(), "{args:?}: {status:?}: {stderr}");
    }
}
