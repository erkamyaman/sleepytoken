use std::process::Command;

fn run(root: &std::path::Path, config: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("SLEEPYTOKEN_HOME", root)
        .env("HOME", root)
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(config)
        .args(args)
        .output()
        .unwrap()
}

/// `out = ""` names no folder: nights would land in the folder sleepytoken started from, and
/// every session would be skipped as one of its own.
#[test]
fn an_empty_out_folder_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config.toml");
    for value in ["\"\"", "\"  \""] {
        std::fs::write(&config, format!("out = {value}\n")).unwrap();
        for args in [
            &["run", "--dry-run", "--for", "1h"][..],
            &["ideas"][..],
            &["config"][..],
        ] {
            let output = run(root.path(), &config, args);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(1), "{value} {args:?}: {stderr}");
            assert!(
                stderr.contains("out in config must name a folder"),
                "{value} {args:?}: {stderr}"
            );
        }
    }

    // A folder is a folder.
    std::fs::write(&config, "out = \"~/nights\"\n").unwrap();
    let output = run(root.path(), &config, &["config"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("~/nights"), "{stdout}");
}

#[test]
fn a_relative_out_folder_is_resolved_to_an_absolute_path_in_the_report() {
    let root = tempfile::tempdir().unwrap();
    let notes = root.path().join("notes");
    let repos = root.path().join("repos");
    let work = root.path().join("work");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::create_dir_all(&repos).unwrap();
    std::fs::create_dir_all(&work).unwrap();

    #[cfg(windows)]
    let cmd_toml = r#"["cmd", "/C", "echo # Done > DONE.md", "{prompt}"]"#;
    #[cfg(not(windows))]
    let cmd_toml = r#"["sh", "-c", "printf '# Done\\n' > DONE.md", "{prompt}"]"#;

    let config = root.path().join("config.toml");
    let toml_path = |p: &std::path::Path| p.to_string_lossy().replace('\\', "/");
    std::fs::write(
        &config,
        format!(
            "[sources]\nonly = [\"markdown\"]\nmarkdown = [\"{}\"]\nrepos = [\"{}\"]\n\
             [agents.solo]\ncommand = {cmd_toml}\n",
            toml_path(&notes),
            toml_path(&repos),
        ),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .current_dir(&work)
        .env("SLEEPYTOKEN_HOME", root.path())
        .env("HOME", root.path())
        .env("SLEEPYTOKEN_NO_NOTIFY", "1")
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(&config)
        .args([
            "run",
            "write a haiku about tokens",
            "--for",
            "1h",
            "--agents",
            "solo",
            "--out",
            "nights",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "stdout={stdout}\nstderr={stderr}");
    assert!(
        !stdout.contains("results in nights"),
        "stdout should not use a relative path: {stdout}"
    );

    let nights = work.join("nights");
    let night_dir = std::fs::read_dir(&nights)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .expect("night folder created under work/nights");
    let report = std::fs::read_to_string(night_dir.join("REPORT.md")).unwrap();
    assert!(
        !report.contains("`nights/") && !report.contains("`nights\\"),
        "report should not contain a relative folder path:\n{report}"
    );
    assert!(
        !report.contains("continue nights/") && !report.contains("continue nights\\"),
        "report continue hint should not contain a relative path:\n{report}"
    );
    assert!(
        report.contains("work/nights/") || report.contains("work\\nights\\"),
        "report should contain the resolved work/nights path:\n{report}"
    );
}
