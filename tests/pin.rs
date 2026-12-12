use std::process::Command;

fn run(home: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", home)
        .env("NO_COLOR", "1")
        .args(args)
        .output()
        .unwrap()
}

/// A blank pin is refused and leaves no queue.md behind (issue #131).
#[test]
fn pin_blank_text_fails_without_writing_queue() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("state");
    for args in [&["pin", " "][..], &["pin", "", "  "][..]] {
        let out = run(&home, args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("nothing to pin"),
            "{args:?} stderr: {stderr}"
        );
        assert!(!home.join("queue.md").exists(), "{args:?} wrote queue.md");
    }
}

fn status_stdout(home: &std::path::Path) -> String {
    let out = run(home, &["status"]);
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Blank bullets in queue.md are not counted by `status` (issue #131).
#[test]
fn status_ignores_blank_queue_bullets() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("state");
    std::fs::create_dir_all(home.join("notes")).unwrap();
    let notes = home.join("notes");
    std::fs::write(
        home.join("config.toml"),
        format!(
            "[sources]\nonly = [\"markdown\"]\nmarkdown = [{:?}]\n",
            notes.display().to_string()
        ),
    )
    .unwrap();

    std::fs::write(home.join("queue.md"), "- \n-   \n- real task\n- \n").unwrap();
    assert!(status_stdout(&home).contains("1 pinned for tonight"));

    std::fs::write(home.join("queue.md"), "- \n-   \n").unwrap();
    assert!(!status_stdout(&home).contains("pinned for tonight"));
}

/// A refused blank pin leaves an existing queue.md untouched.
#[test]
fn pin_blank_text_keeps_existing_queue() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("state");
    std::fs::create_dir_all(&home).unwrap();
    let before = "- keep me\n- and me\n";
    std::fs::write(home.join("queue.md"), before).unwrap();
    let out = run(&home, &["pin", " "]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        std::fs::read(home.join("queue.md")).unwrap(),
        before.as_bytes()
    );
}
