//! `sleepytoken post`: the comment a task drafted for its issue.
//!
//! A night never publishes anything, so when a run has something to say on the issue it came
//! from it writes `ISSUE_COMMENT.md` and stops there. `sleepytoken post` shows that comment with
//! anything secret-shaped hidden, and posts exactly that text only when the user adds `--yes`,
//! outside any run.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::util;

/// The draft's name in a task's state folder.
pub const FILE: &str = "ISSUE_COMMENT.md";

/// A draft as the user is shown it: what would be posted, and how much of it was hidden.
#[derive(Debug)]
pub struct Draft {
    pub path: PathBuf,
    pub url: Option<String>,
    pub body: String,
    pub hidden: usize,
}

impl Draft {
    pub fn read(state_dir: &Path, url: Option<String>) -> Result<Draft> {
        let path = state_dir.join(FILE);
        let raw = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "no {} in {} — a run writes one when the config has `[handoff]` with `drafts = true`",
                FILE,
                util::tilde(state_dir)
            )
        })?;
        // PowerShell 5.1's `Set-Content -Encoding UTF8` puts a byte order mark first.
        let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        if raw.trim().is_empty() {
            bail!("{} is empty", util::tilde(&path));
        }
        let body = crate::ideas::redact(raw);
        let hidden = body.matches("[redacted]").count();
        // The draft may name its issue, and a task always does in its `TASK.md`.
        let task_md = std::fs::read_to_string(state_dir.join("TASK.md")).unwrap_or_default();
        let url = url.or_else(|| issue_in(raw)).or_else(|| issue_in(&task_md));
        Ok(Draft {
            path,
            url,
            body,
            hidden,
        })
    }
}

/// The first GitHub issue or pull request URL in `text`, as a task's `TASK.md` quotes it.
pub fn issue_in(text: &str) -> Option<String> {
    let mut found: Option<(usize, String)> = None;
    for mark in [
        "https://github.com/",
        "http://github.com/",
        "https://www.github.com/",
        "http://www.github.com/",
    ] {
        for (at, _) in text.match_indices(mark) {
            let rest = &text[at..];
            let end = rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\'' | '`')
                })
                .unwrap_or(rest.len());
            // A URL at the end of a sentence keeps its full stop out of the target.
            let url = rest[..end].trim_end_matches([',', '.', ';', ':', '!', '?']);
            let Some(url) = parse_issue(url) else {
                continue;
            };
            if found.as_ref().is_none_or(|(pos, _)| at < *pos) {
                found = Some((at, url));
            }
        }
    }
    found.map(|(_, url)| url)
}

/// A GitHub issue URL in the one shape `gh issue comment` takes, without query or fragment.
pub fn parse_issue(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("https://www.github.com/"))
        .or_else(|| url.strip_prefix("http://www.github.com/"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let rest = rest.trim_end_matches('/');
    let mut parts = rest.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?.trim_end_matches(".git");
    let kind = parts.next()?;
    let number = parts.next()?;
    let end = parts.next();
    if !matches!(kind, "issues" | "pull") || end.is_some() {
        return None;
    }
    let shaped = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    if !shaped(owner) || !shaped(repo) || number.parse::<u64>().is_err() {
        return None;
    }
    Some(format!("https://github.com/{owner}/{repo}/{kind}/{number}"))
}

/// Posts `body` as a comment on `url` with the `gh` CLI, so the account and its sign-in are the
/// user's own, and a failure is theirs to read.
pub fn publish(url: &str, body: &str) -> Result<String> {
    let Some(gh) = util::which("gh") else {
        bail!(
            "posting needs the `gh` CLI: install it ({}) and sign in with `gh auth login`",
            gh_install()
        );
    };
    let mut tmp = tempfile::Builder::new()
        .prefix("sleepytoken-comment-")
        .suffix(".md")
        .tempfile()
        .context("creating temporary comment file")?;
    tmp.write_all(body.as_bytes())
        .with_context(|| format!("writing {}", tmp.path().display()))?;
    let path = tmp.into_temp_path();
    let output = Command::new(gh)
        .args(["issue", "comment", url, "--body-file"])
        .arg(&path)
        .stdin(Stdio::null())
        .output();
    let _ = path.close();
    let output = output.context("running gh")?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
    }
    let err = String::from_utf8_lossy(&output.stderr);
    bail!(
        "gh could not post it: {}",
        if err.trim().is_empty() {
            format!("it exited with {}", output.status)
        } else {
            err.trim().to_string()
        }
    )
}

/// How to install `gh` on this system: Homebrew is macOS's, so Windows and Linux get their own.
fn gh_install() -> &'static str {
    if cfg!(target_os = "macos") {
        "`brew install gh`"
    } else if cfg!(windows) {
        "`winget install --id GitHub.cli`"
    } else {
        "see https://github.com/cli/cli#installation"
    }
}

/// Writes a draft the way a run does, so a test can read one back.
#[cfg(test)]
fn write_draft(state_dir: &Path, body: &str) -> Result<()> {
    std::fs::create_dir_all(state_dir)
        .with_context(|| format!("creating {}", state_dir.display()))?;
    let path = state_dir.join(FILE);
    std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gh_install_hint_fits_the_system() {
        let hint = gh_install();
        assert_eq!(hint.contains("brew"), cfg!(target_os = "macos"), "{hint}");
        assert_eq!(hint.contains("winget"), cfg!(windows), "{hint}");
        if !cfg!(any(target_os = "macos", windows)) {
            assert!(
                hint.contains("https://github.com/cli/cli#installation"),
                "{hint}"
            );
        }
    }

    #[test]
    fn an_issue_url_is_read_in_the_shape_gh_takes() {
        assert_eq!(
            parse_issue("https://github.com/acme/api/issues/12").as_deref(),
            Some("https://github.com/acme/api/issues/12")
        );
        assert_eq!(
            parse_issue("https://github.com/acme/api/pull/9#discussion").as_deref(),
            Some("https://github.com/acme/api/pull/9")
        );
        assert_eq!(
            parse_issue("https://github.com/acme/api/issues/12?x=1").as_deref(),
            Some("https://github.com/acme/api/issues/12")
        );
        assert_eq!(
            parse_issue("https://www.github.com/acme/api/issues/12").as_deref(),
            Some("https://github.com/acme/api/issues/12")
        );
        assert_eq!(
            parse_issue("http://www.github.com/acme/api/pull/9#discussion").as_deref(),
            Some("https://github.com/acme/api/pull/9")
        );
        assert_eq!(
            parse_issue("https://github.com/acme/api/issues/12/").as_deref(),
            Some("https://github.com/acme/api/issues/12")
        );
        // A repository, a blob, another host and a missing number are not comments to post.
        for no in [
            "https://github.com/acme/api",
            "https://github.com/acme/api/blob/main/README.md",
            "https://gitlab.com/acme/api/issues/12",
            "github.com/acme/api/issues/12",
            "https://github.com/acme/api/issues/notanumber",
            "https://github.com/acme/api/issues/12/files",
        ] {
            assert_eq!(parse_issue(no), None, "{no}");
        }
    }

    #[test]
    fn the_first_issue_in_a_task_is_the_target() {
        let task = "## Where it came from\n\n- \"login hangs on Safari\" (https://github.com/acme/web/issues/451)\n- also (https://github.com/acme/api/blob/main/x.rs)\n";
        assert_eq!(
            issue_in(task).as_deref(),
            Some("https://github.com/acme/web/issues/451")
        );
        let prose =
            "see https://github.com/acme/api/pull/77, the fix. And (https://example.com/x).";
        assert_eq!(
            issue_in(prose).as_deref(),
            Some("https://github.com/acme/api/pull/77")
        );
        assert_eq!(issue_in("no links here"), None);
        let www = "see (https://www.github.com/acme/web/issues/451) first.";
        assert_eq!(
            issue_in(www).as_deref(),
            Some("https://github.com/acme/web/issues/451")
        );
    }

    #[test]
    fn the_issue_comes_from_the_task_when_the_draft_does_not_name_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("TASK.md"),
            "# Fix it\n\n- \"login hangs\" (https://github.com/acme/web/issues/451)\n",
        )
        .unwrap();
        write_draft(dir.path(), "Done, see the notes.").unwrap();
        assert_eq!(
            Draft::read(dir.path(), None).unwrap().url.as_deref(),
            Some("https://github.com/acme/web/issues/451")
        );
        // What the user names wins over what the files say.
        assert_eq!(
            Draft::read(
                dir.path(),
                Some("https://github.com/acme/api/issues/7".into())
            )
            .unwrap()
            .url
            .as_deref(),
            Some("https://github.com/acme/api/issues/7")
        );
    }

    #[test]
    fn a_draft_that_starts_with_a_byte_order_mark_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        write_draft(dir.path(), "\u{feff}Done, see the notes.\n").unwrap();
        let draft = Draft::read(dir.path(), None).unwrap();
        assert_eq!(draft.body, "Done, see the notes.\n");
        assert!(!draft.body.starts_with('\u{feff}'));
    }

    #[test]
    fn a_draft_is_shown_with_its_secrets_hidden() {
        let dir = tempfile::tempdir().unwrap();
        write_draft(
            dir.path(),
            "Fixed the reset clock.\nThe token was sk-live-abcdef1234567890 and I removed it.\nRun it: cargo test",
        )
        .unwrap();
        let draft = Draft::read(dir.path(), None).unwrap();
        assert!(
            draft.body.contains("Fixed the reset clock."),
            "{}",
            draft.body
        );
        assert!(
            !draft.body.contains("sk-live-abcdef1234567890"),
            "{}",
            draft.body
        );
        assert_eq!(draft.hidden, 1);
        assert_eq!(draft.path, dir.path().join(FILE));
    }

    #[test]
    fn a_missing_draft_says_what_writes_one() {
        let dir = tempfile::tempdir().unwrap();
        let err = Draft::read(dir.path(), None).unwrap_err().to_string();
        assert!(err.contains("ISSUE_COMMENT.md"), "{err}");
        assert!(err.contains("drafts = true"), "{err}");
    }
}
