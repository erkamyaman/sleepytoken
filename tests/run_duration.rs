use std::process::Command;

#[test]
fn oversized_run_duration_is_a_cli_error() {
    let root = tempfile::tempdir().unwrap();
    for value in ["18446744073709551615h", "9223372036854775s"] {
        let output = Command::new(env!("CARGO_BIN_EXE_sleepytoken"))
            .env("SLEEPYTOKEN_HOME", root.path())
            .args(["run", "--dry-run", "--for", value])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{value}: {stderr}");
        assert!(stderr.contains("--for"), "{value}: {stderr}");
        assert!(stdout.is_empty(), "{value}: {stdout}");
        assert!(!stderr.contains("panicked"), "{value}: {stderr}");
    }
}
