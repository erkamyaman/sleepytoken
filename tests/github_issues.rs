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

/// A `skip_issues` entry that skips nothing is named by `config` and when a run starts.
#[test]
fn a_malformed_skip_entry_is_reported_by_config_and_run() {
    let root = tempfile::tempdir().unwrap();
    // A stand-in agent, so the dry run does not depend on one being installed.
    let (shell, flag) = if cfg!(windows) {
        (std::env::var("ComSpec").unwrap(), "/C")
    } else {
        ("/bin/sh".to_string(), "-c")
    };
    let extra = format!(
        "skip_issues = [\"#12\", \"me/app#3\"]\n\
         [agents.standin]\ncommand = ['{shell}', '{flag}', 'exit 0', '{{prompt}}']\n"
    );
    for args in [
        &["config"][..],
        &["run", "--dry-run", "--for", "1m", "--agents", "standin"][..],
    ] {
        let out = sleepytoken(root.path(), &extra, args);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            stdout.contains("skip_issues ignores \"#12\""),
            "{args:?}: {stdout}"
        );
        assert!(!stdout.contains("me/app#3"), "{args:?}: {stdout}");
    }
}
