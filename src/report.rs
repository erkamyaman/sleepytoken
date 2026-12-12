use std::path::Path;
use std::process::Command;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Local};

use crate::night::AgentState;
use crate::tasks::{Status, Task};
use crate::util;

fn status_word(t: &Task) -> &'static str {
    match t.status {
        Status::Done => "done",
        Status::Failed => "gave up",
        _ if t.runs == 0 => "not started",
        _ if t.dir.join("SPEC.md").is_file() => "in progress",
        _ => "grilled halfway",
    }
}

fn excerpt(path: &Path, lines: usize) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let body: Vec<&str> = text.lines().take(lines).collect();
    Some(body.join("\n"))
}

pub fn write(
    night: &Path,
    tasks: &[Task],
    agents: &[AgentState],
    start: DateTime<Local>,
    end: DateTime<Local>,
) -> Result<String> {
    let done = tasks.iter().filter(|t| t.status == Status::Done).count();
    let progress = tasks
        .iter()
        .filter(|t| t.status == Status::Pending && t.runs > 0)
        .count();
    let runs: u32 = agents.iter().map(|a| a.runs).sum();
    let limits: u32 = agents.iter().map(|a| a.limits).sum();
    let mut s = format!(
        "# sleepytoken · night of {}\n\n{} → {} · {} agents · {runs} runs · {limits} limits hit · {done} done, {progress} in progress\n\n",
        start.format("%Y-%m-%d"),
        start.format("%H:%M"),
        end.format("%H:%M"),
        agents.len(),
    );
    s.push_str("## Agents\n\n| Agent | Runs | Minutes | Limits hit | At the end |\n|---|---|---|---|---|\n");
    for a in agents {
        let state = if a.retired {
            "stopped after failures".to_string()
        } else if let Some(u) = a.blocked_until.filter(|u| *u > end) {
            format!("at its limit until {}", u.format("%H:%M"))
        } else {
            "had budget left".to_string()
        };
        s.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            a.agent.name, a.runs, a.minutes, a.limits, state
        ));
    }
    s.push_str("\n## Work\n");
    for (n, t) in tasks.iter().enumerate() {
        s.push_str(&format!(
            "\n### {}. {} ({})\n\n",
            n + 1,
            t.title,
            status_word(t)
        ));
        if !t.why.is_empty() {
            s.push_str(&format!("- Why: {}\n", t.why));
        }
        if !t.from.is_empty() {
            s.push_str(&format!("- Came from: {}\n", t.from.join(", ")));
        }
        s.push_str(&format!("- Folder: `{}`\n", util::tilde(&t.dir)));
        if let (Some(b), Some(repo)) = (&t.branch, &t.repo) {
            s.push_str(&format!(
                "- Branch: `{b}` in `{}` (local only, nothing pushed)\n",
                util::tilde(repo)
            ));
        }
        if !t.agents.is_empty() {
            s.push_str(&format!(
                "- Worked on by: {} ({} runs)\n",
                t.agents.join(", "),
                t.runs
            ));
        }
        let summary =
            excerpt(&t.dir.join("DONE.md"), 20).or_else(|| excerpt(&t.dir.join("NOTES.md"), 12));
        if let Some(sum) = summary {
            s.push('\n');
            for line in sum.lines() {
                s.push_str(&format!("> {line}\n"));
            }
        }
        s.push('\n');
        match (&t.branch, &t.repo) {
            (Some(b), Some(repo)) => s.push_str(&format!(
                "Keep: `git -C {repo} log {b}` and merge it yourself · Continue: `sleepytoken pin \"continue {dir}\"` · Discard: `git -C {repo} worktree remove {dir} && git -C {repo} branch -D {b}`\n",
                repo = util::tilde(repo),
                dir = util::tilde(&t.dir),
            )),
            _ => s.push_str(&format!(
                "Keep: it is already in the folder · Continue: `sleepytoken pin \"continue {dir}\"` · Discard: delete `{dir}`\n",
                dir = util::tilde(&t.dir),
            )),
        }
    }
    let path = night.join("REPORT.md");
    std::fs::write(&path, s)?;
    Ok(format!(
        "{done} done, {progress} in progress, {runs} runs, {limits} limits hit · {}",
        util::tilde(&path)
    ))
}

pub(crate) fn valid_notify_url(url: &str) -> Option<&str> {
    let url = url.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        Some(url)
    } else {
        None
    }
}

pub fn notify(summary: &str, notify_url: Option<&str>) {
    if std::env::var_os("SLEEPYTOKEN_NO_NOTIFY").is_none() && !cfg!(test) {
        if cfg!(target_os = "macos") && util::which("osascript").is_some() {
            let _ = util::run_capture(
                Command::new("osascript").args([
                    "-e",
                    "on run argv",
                    "-e",
                    r#"display notification (item 1 of argv) with title "sleepytoken""#,
                    "-e",
                    "end run",
                    "--",
                    summary,
                ]),
                Duration::from_secs(10),
            );
        } else if cfg!(target_os = "linux") && util::which("notify-send").is_some() {
            let _ = util::run_capture(
                Command::new("notify-send").args(["--", "sleepytoken", summary]),
                Duration::from_secs(10),
            );
        }
    }
    if let Some(url) = notify_url.and_then(valid_notify_url)
        && util::which("curl").is_some()
    {
        let _ = util::run_capture(
            Command::new("curl").args([
                "-sS",
                "--max-time",
                "10",
                "-H",
                "Title: sleepytoken",
                "--data-binary",
                summary,
                "--",
                url,
            ]),
            Duration::from_secs(15),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn valid_notify_url_requires_http_scheme() {
        assert_eq!(
            valid_notify_url("https://ntfy.sh/sleepytoken"),
            Some("https://ntfy.sh/sleepytoken")
        );
        assert_eq!(
            valid_notify_url(" http://127.0.0.1:8080/hook "),
            Some("http://127.0.0.1:8080/hook")
        );
        assert_eq!(valid_notify_url("file:///etc/passwd"), None);
        assert_eq!(valid_notify_url(""), None);
    }

    #[test]
    fn notify_url_posts_summary_to_http_endpoint() {
        if util::which("curl").is_none() {
            return;
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        let url = format!("http://{addr}/sleepytoken");
        notify("2 done, 0 in progress", Some(&url));
        let req = handle.join().unwrap();
        assert!(req.contains("Title: sleepytoken"), "{req}");
        assert!(req.contains("2 done, 0 in progress"), "{req}");
    }
}
