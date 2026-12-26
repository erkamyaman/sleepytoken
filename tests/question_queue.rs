//! The opt-in handoff, end to end: a run leaves a question, the question stops the task until
//! it is answered, the answer reaches the next run, and a drafted comment is shown before it is
//! posted.
//!
//! The fake agent is a shell script, as in `tests/night.rs`, so these run where `sh` does. The
//! parsing, the answering and the gate those scripts exercise have unit tests too: `questions`
//! in `src/questions.rs`, `post` in `src/post.rs`, and `choose` in `src/night.rs`.
#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PICKS: &str = r#"[{"title":"Tidy the reset clock","kind":"build","why":"came up twice","brief":"change the reset clock","candidates":[1]}]"#;

const QUESTIONS_MD: &str = r#"# Questions for you

## Q1 (blocking): Which zone should the reset time be read in?

Context: the agent's own output names `UTC` or `PT`.

Recommendation: read the zone it names.

Answer:
"#;

/// A fake agent: it picks, it grills and leaves a blocking question, and it builds.
fn script(root: &Path, questions: bool) -> PathBuf {
    let path = root.join("agent.sh");
    let asked = if questions {
        format!(
            "printf '%s' {} > QUESTIONS.md; ",
            toml_string_unescaped(QUESTIONS_MD)
        )
    } else {
        String::new()
    };
    let log = root.join("prompts.log");
    let body = format!(
        r#"#!/bin/sh
p="$1"
printf '\n=== run ===\n%s\n' "$p" >> {log}
case "$p" in
  *"choosing work"*) echo "Sure, here is tonight's plan:"; echo '{PICKS}' ;;
  *"grill this idea"*) printf '# Grill\n\n1. What? Answer.\n' > GRILL.md; printf '# Spec\n\nthe reset clock\n' > SPEC.md; {asked}echo grilled ;;
  *) printf '# Done\n\nmade it\n' > DONE.md; echo built ;;
esac
"#,
        log = shell_quote(&log.display().to_string()),
    );
    std::fs::write(&path, body).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The text inside a single-quoted `printf` argument, so a `#` or a `?` stays literal.
fn toml_string_unescaped(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn string_literal(path: &Path) -> String {
    serde_json::to_string(&path.display().to_string()).unwrap()
}

fn setup(questions: bool) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let notes = root.join("notes");
    std::fs::create_dir_all(&notes).unwrap();
    std::fs::write(
        notes.join("ideas.md"),
        "# Ideas\n- [ ] Tidy the reset clock so it reads the zone it names\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("norepos")).unwrap();
    let agent = script(&root, questions);
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        format!(
            r#"first_pick = 1
max_tasks = 1
out = {}
[handoff]
questions = {questions}
drafts = {questions}
[sources]
only = ["markdown"]
markdown = [{}]
repos = [{}]
[agents.fake]
command = ["sh", {}, "{{prompt}}"]
"#,
            string_literal(&root.join("nights")),
            string_literal(&notes),
            string_literal(&root.join("norepos")),
            string_literal(&agent),
        ),
    )
    .unwrap();
    (tmp, root, config)
}

fn sleepytoken(root: &Path, config: &Path) -> Command {
    let mut cmd = common::sleepytoken(root);
    cmd.env("SLEEPYTOKEN_HOME", root.join("state"))
        .env("SLEEPYTOKEN_NO_NOTIFY", "1")
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(config)
        .stdin(Stdio::null());
    cmd
}

fn night(root: &Path, config: &Path, name: &str) -> String {
    let out_dir = root.join("nights");
    let out = sleepytoken(root, config)
        .env("SLEEPYTOKEN_FAKE_NIGHT", name)
        .args(["run", "--for", "3m", "--agents", "fake", "--out"])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "run failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn only_night(root: &Path) -> PathBuf {
    let dirs: Vec<PathBuf> = std::fs::read_dir(root.join("nights"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("events.jsonl").is_file())
        .collect();
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    dirs.into_iter().next().unwrap()
}

fn task_dir(night: &Path) -> PathBuf {
    std::fs::read_dir(night)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("TASK.md").is_file())
        .expect("no task folder in the night")
}

#[test]
fn a_blocking_question_stops_the_task_and_the_report_asks_for_it() {
    let (_tmp, root, config) = setup(true);
    let stdout = night(&root, &config, "one");
    assert!(stdout.contains("waits for your answer"), "{stdout}");

    let note = only_night(&root);
    let task = task_dir(&note);
    // The grill ran and left the question; the build never did.
    assert!(task.join("SPEC.md").is_file());
    assert!(task.join("QUESTIONS.md").is_file());
    assert!(
        !task.join("DONE.md").exists(),
        "the build ran with a blocking question open"
    );

    let report = std::fs::read_to_string(note.join("REPORT.md")).unwrap();
    assert!(report.contains("## Waiting on you"), "{report}");
    assert!(report.contains("Q1"), "{report}");
    assert!(report.contains("sleepytoken answer"), "{report}");

    // `questions` reads the same file, and `--json` gives a script the same shape.
    let listed = sleepytoken(&root, &config)
        .args(["questions", "--json"])
        .output()
        .unwrap();
    assert!(listed.status.success());
    let value: serde_json::Value = serde_json::from_slice(&listed.stdout).unwrap();
    let questions = &value[0]["questions"][0];
    assert_eq!(questions["id"], "Q1");
    assert_eq!(questions["blocking"], true);
    assert_eq!(questions["answered"], false);
    assert_eq!(questions["recommendation"], "read the zone it names.");

    let printed = sleepytoken(&root, &config)
        .args(["questions"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&printed.stdout);
    assert!(text.contains("Q1"), "{text}");
    assert!(text.contains("blocking · unanswered"), "{text}");
}

#[test]
fn an_answer_reaches_the_next_run_and_the_task_goes_on() {
    let (_tmp, root, config) = setup(true);
    night(&root, &config, "one");
    let task = task_dir(&only_night(&root));
    let folder = task.display().to_string();

    let answered = sleepytoken(&root, &config)
        .args(["answer", &folder, "Q1", "the zone the output names"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&answered.stdout);
    assert!(answered.status.success(), "{text}");
    assert!(text.contains("answered Q1"), "{text}");
    assert!(text.contains("nothing else is blocking"), "{text}");
    let file = std::fs::read_to_string(task.join("QUESTIONS.md")).unwrap();
    assert!(file.contains("Answer: the zone the output names"), "{file}");

    // The same task, queued for another night: its prompt carries the answer.
    let pinned = sleepytoken(&root, &config)
        .args(["pin", &format!("continue {folder}")])
        .output()
        .unwrap();
    assert!(pinned.status.success());
    let out_dir = root.join("nights2");
    let second = sleepytoken(&root, &config)
        .args(["run", "--for", "3m", "--agents", "fake", "--out"])
        .arg(&out_dir)
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );

    let prompts = std::fs::read_to_string(root.join("prompts.log")).unwrap();
    let build = prompts
        .rsplit("=== run ===")
        .find(|run| run.contains("Read") && !run.contains("grill this idea"))
        .unwrap_or(&prompts);
    assert!(build.contains("do not reopen"), "{build}");
    assert!(build.contains("the zone the output names"), "{build}");
    // The task finished this time: the answer unblocked it.
    assert!(task.join("DONE.md").is_file(), "the task did not go on");
}

#[test]
fn the_handoff_is_off_unless_the_config_asks_for_it() {
    let (_tmp, root, config) = setup(false);
    night(&root, &config, "one");
    let task = task_dir(&only_night(&root));
    assert!(!task.join("QUESTIONS.md").exists());
    assert!(task.join("DONE.md").is_file(), "the task should have run");
    let report = std::fs::read_to_string(only_night(&root).join("REPORT.md")).unwrap();
    assert!(!report.contains("Waiting on you"), "{report}");
    let prompts = std::fs::read_to_string(root.join("prompts.log")).unwrap();
    assert!(!prompts.contains("QUESTIONS.md"), "{prompts}");
    assert!(!prompts.contains("ISSUE_COMMENT.md"), "{prompts}");
}

#[test]
fn a_draft_is_shown_first_and_posted_only_with_yes() {
    let (_tmp, root, config) = setup(false);
    let task = root.join("task");
    std::fs::create_dir_all(&task).unwrap();
    std::fs::write(
        task.join("TASK.md"),
        "# Fix the login loop\n\nKind: fix\n\n## Where it came from\n\n- \"login hangs\" (https://github.com/acme/web/issues/451)\n",
    )
    .unwrap();
    std::fs::write(
        task.join("ISSUE_COMMENT.md"),
        "Fixed the loop: the token was sk-live-9f8e7d6c5b4a and is gone.\nRun: cargo test\n",
    )
    .unwrap();
    let folder = task.display().to_string();

    // Preview: the target and the text, with the secret already hidden, and nothing sent.
    let preview = sleepytoken(&root, &config)
        .args(["post", &folder])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&preview.stdout);
    assert!(preview.status.success(), "{text}");
    assert!(
        text.contains("https://github.com/acme/web/issues/451"),
        "{text}"
    );
    assert!(text.contains("Fixed the loop"), "{text}");
    assert!(!text.contains("sk-live-9f8e7d6c5b4a"), "{text}");
    assert!(text.contains("nothing was posted"), "{text}");

    // A night is running: a comment leaves the machine only with a person at the keyboard.
    std::fs::create_dir_all(root.join("state")).unwrap();
    std::fs::write(root.join("state/night.pid"), "4242").unwrap();
    let during = sleepytoken(&root, &config)
        .args(["post", &folder, "--yes"])
        .output()
        .unwrap();
    assert!(!during.status.success());
    assert!(
        String::from_utf8_lossy(&during.stderr).contains("a night is running"),
        "{}",
        String::from_utf8_lossy(&during.stderr)
    );
    std::fs::remove_file(root.join("state/night.pid")).unwrap();

    // With `--yes`, a stand-in `gh` gets the text the preview showed.
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let body_copy = root.join("posted.md");
    let args_copy = root.join("posted.args");
    let gh = bin.join("gh");
    std::fs::write(
        &gh,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > {}\ncp \"$5\" {}\necho 'https://github.com/acme/web/issues/451#issuecomment-1'\n",
            shell_quote(&args_copy.display().to_string()),
            shell_quote(&body_copy.display().to_string()),
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let posted = sleepytoken(&root, &config)
        .env("PATH", path)
        .args(["post", &folder, "--yes"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&posted.stdout);
    assert!(
        posted.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&posted.stderr)
    );
    assert!(text.contains("posted"), "{text}");
    let sent = std::fs::read_to_string(&body_copy).unwrap();
    assert!(sent.contains("Fixed the loop"), "{sent}");
    assert!(!sent.contains("sk-live-9f8e7d6c5b4a"), "{sent}");
    let args = std::fs::read_to_string(&args_copy).unwrap();
    assert!(args.contains("issue"), "{args}");
    assert!(
        args.contains("https://github.com/acme/web/issues/451"),
        "{args}"
    );
}

#[test]
fn a_night_that_did_not_finish_is_named_when_posting() {
    let (_tmp, root, config) = setup(false);
    let task = root.join("task");
    std::fs::create_dir_all(&task).unwrap();
    std::fs::write(
        task.join("TASK.md"),
        "# A task\n\nKind: build\n\n- (https://github.com/acme/api/issues/12)\n",
    )
    .unwrap();
    std::fs::write(task.join("ISSUE_COMMENT.md"), "done\n").unwrap();
    let marker = root.join("state/night.pid");
    std::fs::create_dir_all(root.join("state")).unwrap();
    std::fs::write(&marker, "4242").unwrap();
    let out = sleepytoken(&root, &config)
        .args(["post"])
        .arg(task.display().to_string())
        .arg("--yes")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(err.contains("night.pid"), "{err}");

    // A draft that names no issue, in a task that names none either: say so rather than guess.
    let bare = root.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    std::fs::write(bare.join("TASK.md"), "# A task\n\nKind: build\n").unwrap();
    std::fs::write(bare.join("ISSUE_COMMENT.md"), "done\n").unwrap();
    std::fs::remove_file(&marker).unwrap();
    let out = sleepytoken(&root, &config)
        .args(["post"])
        .arg(bare.display().to_string())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--issue"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
