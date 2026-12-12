use std::process::Command;

/// Errors go to stderr, so a script reading `ideas --json` from stdout never gets the error text
/// instead of JSON (issue #71).
#[test]
fn errors_go_to_stderr_and_stdout_stays_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let missing = tmp.path().join("nope").join("config.toml");
    for args in [&["status"][..], &["ideas", "--json"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
            .env("SLEEPYTOKEN_HOME", tmp.path().join("state"))
            .env("NO_COLOR", "1")
            .arg("--config")
            .arg(&missing)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(
            out.stdout.is_empty(),
            "{args:?} printed to stdout: {:?}",
            String::from_utf8_lossy(&out.stdout)
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("no config at"), "{args:?} stderr: {stderr}");
    }
}
