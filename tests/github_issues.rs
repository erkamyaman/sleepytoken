use std::path::Path;
use std::process::{Command, Output};

/// Runs `sleepytoken` with a `gh` that always fails as the only program on `PATH`, so no real
/// account is asked, and with `repos` and `out` in `root`.
fn sleepytoken(root: &Path, extra: &str, args: &[&str]) -> Output {
    #[cfg(windows)]
    std::fs::write(root.join("gh.cmd"), "@exit /b 1\r\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let gh = root.join("gh");
        std::fs::write(&gh, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        format!(
            "out = '{}'\n[sources]\nonly = [\"github\"]\nrepos = ['{}']\n{extra}",
            root.join("out").display(),
            root.join("repos").display(),
        ),
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
        .env("PATH", root)
        .env("HOME", root)
        .env("SLEEPYTOKEN_HOME", root.join("state"))
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(&config)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_failed_issue_search_is_reported_by_ideas() {
    let root = tempfile::tempdir().unwrap();
    let out = sleepytoken(root.path(), "", &["ideas"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    for flag in ["--assignee=@me", "--author=@me"] {
        assert!(
            stderr.contains(&format!("`gh search issues {flag}` failed")),
            "{stderr}"
        );
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("incomplete"), "{stdout}{stderr}");
}
