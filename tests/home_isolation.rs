mod common;

// A release build on Windows has no way to move the home folder.
#[cfg(any(unix, debug_assertions))]
#[test]
fn a_test_run_reads_the_home_it_was_given() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("notes")).unwrap();
    std::fs::write(
        root.path().join("notes").join("ideas.md"),
        "- [ ] Make a tiny hello file generator for the demo\n",
    )
    .unwrap();
    let config = root.path().join("config.toml");
    std::fs::write(
        &config,
        "[sources]\nonly = [\"markdown\"]\nmarkdown = [\"~/notes\"]\n",
    )
    .unwrap();
    let out = common::sleepytoken(root.path())
        .env("SLEEPYTOKEN_HOME", root.path().join("state"))
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(&config)
        .arg("ideas")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("hello file generator"), "{stdout}");
}
