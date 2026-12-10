use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, TimeZone};
use serde_json::Value;
use walkdir::WalkDir;

use crate::agents::{Agent, UsageKind};
use crate::limits;
use crate::util;

#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub left_percent: Option<f64>,
    pub resets_at: Option<DateTime<Local>>,
    pub weekly_left_percent: Option<f64>,
    pub blocked_until: Option<DateTime<Local>>,
    pub note: Option<String>,
}

pub fn read(agent: &Agent) -> Usage {
    match agent.usage {
        UsageKind::Codex => codex(agent),
        UsageKind::Claude => claude(agent),
        UsageKind::None => Usage::default(),
    }
}

fn newest_files(agent: &Agent, count: usize, days: u32) -> Vec<PathBuf> {
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for dir in &agent.sessions {
        let root = util::expand(&dir.dir);
        for entry in WalkDir::new(&root).max_depth(6).into_iter().flatten() {
            let path = entry.path();
            let ext_ok = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| dir.exts.iter().any(|x| x == e));
            if !ext_ok || !util::modified_within(path, days) {
                continue;
            }
            if let Ok(t) = std::fs::metadata(path).and_then(|m| m.modified()) {
                files.push((t, path.to_path_buf()));
            }
        }
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.into_iter().take(count).map(|(_, p)| p).collect()
}

fn codex(agent: &Agent) -> Usage {
    for file in newest_files(agent, 5, 14) {
        if let Some(usage) = codex_file(&file) {
            return usage;
        }
    }
    Usage::default()
}

fn codex_rate_limits_value(path: &Path) -> Option<Value> {
    let is_zst = path.extension().is_some_and(|e| e == "zst");
    if !is_zst {
        let tail = util::read_tail(path, 256 * 1024);
        if let Some(value) = tail
            .lines()
            .rev()
            .filter(|l| l.contains("\"rate_limits\""))
            .find_map(|l| serde_json::from_str::<Value>(l).ok())
        {
            return Some(value);
        }
    }
    let text = util::read_text(path, 200 * 1024 * 1024)?;
    text.lines()
        .rev()
        .filter(|l| l.contains("\"rate_limits\""))
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
}

pub fn codex_file(path: &Path) -> Option<Usage> {
    let value = codex_rate_limits_value(path)?;
    let limits = find_key(&value, "rate_limits")?;
    let window = |key: &str| -> Option<(f64, Option<DateTime<Local>>)> {
        let w = limits.get(key)?;
        let used = w.get("used_percent")?.as_f64()?;
        let reset = w
            .get("resets_at")
            .and_then(Value::as_i64)
            .and_then(|s| Local.timestamp_opt(s, 0).single());
        Some((used, reset))
    };
    let now = Local::now();
    let mut usage = Usage::default();
    if let Some((used, reset)) = window("primary") {
        let expired = reset.is_some_and(|r| r <= now);
        usage.left_percent = Some(if expired { 100.0 } else { 100.0 - used });
        usage.resets_at = reset.filter(|r| *r > now);
        if !expired && used >= 100.0 {
            usage.blocked_until = reset;
        }
    }
    if let Some((used, reset)) = window("secondary") {
        let expired = reset.is_some_and(|r| r <= now);
        usage.weekly_left_percent = Some(if expired { 100.0 } else { 100.0 - used });
        if !expired && used >= 100.0 {
            usage.blocked_until = reset.max(usage.blocked_until);
        }
    }
    let reached = limits
        .get("rate_limit_reached_type")
        .is_some_and(|v| !v.is_null());
    if reached && usage.blocked_until.is_none() {
        usage.blocked_until = usage.resets_at;
    }
    usage.note = Some(format!("from {}", util::tilde(path)));
    Some(usage)
}

fn find_key<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => {
            if let Some(v) = map.get(key) {
                return Some(v);
            }
            map.values().find_map(|v| find_key(v, key))
        }
        Value::Array(items) => items.iter().find_map(|v| find_key(v, key)),
        _ => None,
    }
}

fn claude(agent: &Agent) -> Usage {
    let matcher = limits::Matcher::new(&agent.limit_patterns);
    let now = Local::now();
    let mut usage = Usage::default();
    for file in newest_files(agent, 6, 7) {
        if let Some((reset, note)) = claude_file(&file, &matcher, now) {
            usage.blocked_until = Some(reset.max(usage.blocked_until.unwrap_or(reset)));
            usage.note = Some(note);
        }
    }
    usage
}

fn claude_file(
    path: &Path,
    matcher: &limits::Matcher,
    now: DateTime<Local>,
) -> Option<(DateTime<Local>, String)> {
    let tail = util::read_tail(path, 256 * 1024);
    let fallback_time = util::mtime(path).unwrap_or(now);
    for line in tail.lines().rev().take(400) {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let is_error = value
            .get("isApiErrorMessage")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || value.get("error").is_some_and(|v| !v.is_null());
        if !is_error {
            // A non-error assistant reply after an earlier limit error means the limit cleared.
            if value.get("type").and_then(Value::as_str) == Some("assistant") {
                break;
            }
            continue;
        }
        let text = message_text(&value);
        if text.len() > 400 || !matcher.hit(&text, limits::ExitStatus::Failed, text.len() as u64) {
            continue;
        }
        let event_time = value
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Local))
            .unwrap_or(fallback_time);
        if let Some(reset) = limits::parse_reset(&text, event_time)
            && reset > now
        {
            return Some((reset, util::cut(&text, 80)));
        }
        break;
    }
    None
}

fn message_text(value: &Value) -> String {
    let content = value.pointer("/message/content");
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|i| i.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

pub fn usage_line(agent: &crate::agents::Agent, usage: &Usage) -> String {
    let now = Local::now();
    if let Some(until) = usage.blocked_until.filter(|u| *u > now) {
        return format!(
            "{} {}",
            crate::ui::bar(Some(0.0), 12),
            crate::ui::moon(&format!("at its limit until {}", until.format("%H:%M")))
        );
    }
    match usage.left_percent {
        Some(left) => {
            let mut s = format!("{} {:>3.0}% left", crate::ui::bar(Some(left), 12), left);
            if let Some(r) = usage.resets_at {
                s.push_str(&crate::ui::dim(&format!(" · resets {}", r.format("%H:%M"))));
            }
            if let Some(w) = usage.weekly_left_percent {
                s.push_str(&crate::ui::dim(&format!(" · week {w:.0}% left")));
            }
            s
        }
        None => format!(
            "{} {}",
            crate::ui::dim("············"),
            crate::ui::dim(&format!(
                "no usage report · runs until {} says stop",
                agent.name
            ))
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_codex_rate_limits() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("rollout.jsonl");
        let future = Local::now().timestamp() + 3600;
        let week = Local::now().timestamp() + 86_400;
        std::fs::write(
            &file,
            format!(
                "{{\"type\":\"session_meta\"}}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"primary\":{{\"used_percent\":44.0,\"window_minutes\":300,\"resets_at\":{future}}},\"secondary\":{{\"used_percent\":7.0,\"resets_at\":{week}}},\"rate_limit_reached_type\":null}}}}}}\n"
            ),
        )
        .unwrap();
        let usage = codex_file(&file).unwrap();
        assert_eq!(usage.left_percent, Some(56.0));
        assert_eq!(usage.weekly_left_percent, Some(93.0));
        assert!(usage.blocked_until.is_none());
        assert_eq!(usage.resets_at.unwrap().timestamp(), future);
    }

    #[test]
    fn codex_full_window_blocks_until_reset() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("rollout.jsonl");
        let future = Local::now().timestamp() + 600;
        std::fs::write(
            &file,
            format!("{{\"rate_limits\":{{\"primary\":{{\"used_percent\":100.0,\"resets_at\":{future}}}}}}}\n"),
        )
        .unwrap();
        let usage = codex_file(&file).unwrap();
        assert_eq!(usage.blocked_until.unwrap().timestamp(), future);
    }

    #[test]
    fn codex_reads_rate_limits_from_tail_without_loading_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("large-rollout.jsonl");
        let future = Local::now().timestamp() + 1800;
        let mut body = String::new();
        for i in 0..4000 {
            body.push_str(&format!(
                "{{\"type\":\"noise\",\"i\":{i},\"pad\":\"{}\"}}\n",
                "a".repeat(80)
            ));
        }
        body.push_str(&format!(
            "{{\"rate_limits\":{{\"primary\":{{\"used_percent\":25.0,\"resets_at\":{future}}}}}}}\n"
        ));
        std::fs::write(&file, body).unwrap();
        let usage = codex_file(&file).unwrap();
        assert_eq!(usage.left_percent, Some(75.0));
        assert_eq!(usage.resets_at.unwrap().timestamp(), future);
    }

    #[test]
    fn claude_ignores_stale_clock_limit_from_yesterday() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.jsonl");
        let now = Local.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap();
        let yesterday = Local
            .with_ymd_and_hms(2026, 12, 8, 14, 0, 0)
            .unwrap()
            .to_rfc3339();
        std::fs::write(
            &file,
            format!(
                "{{\"type\":\"assistant\",\"isApiErrorMessage\":true,\"timestamp\":\"{yesterday}\",\"message\":{{\"content\":\"You've hit your limit · resets 5pm\"}}}}\n"
            ),
        )
        .unwrap();
        let matcher = limits::Matcher::new(&[]);
        assert!(claude_file(&file, &matcher, now).is_none());
    }

    #[test]
    fn claude_blocks_when_recent_limit_is_still_in_future() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.jsonl");
        let now = Local.with_ymd_and_hms(2026, 12, 9, 14, 30, 0).unwrap();
        let earlier = Local
            .with_ymd_and_hms(2026, 12, 9, 14, 0, 0)
            .unwrap()
            .to_rfc3339();
        std::fs::write(
            &file,
            format!(
                "{{\"type\":\"assistant\",\"isApiErrorMessage\":true,\"timestamp\":\"{earlier}\",\"message\":{{\"content\":\"You've hit your limit · resets 5pm\"}}}}\n"
            ),
        )
        .unwrap();
        let matcher = limits::Matcher::new(&[]);
        let (reset, _) = claude_file(&file, &matcher, now).unwrap();
        assert_eq!(
            reset,
            Local.with_ymd_and_hms(2026, 12, 9, 17, 0, 0).unwrap()
        );
    }

    #[test]
    fn claude_ignores_limit_after_subsequent_assistant_reply() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.jsonl");
        let now = Local.with_ymd_and_hms(2026, 12, 9, 14, 30, 0).unwrap();
        let earlier = Local
            .with_ymd_and_hms(2026, 12, 9, 14, 0, 0)
            .unwrap()
            .to_rfc3339();
        let later = Local
            .with_ymd_and_hms(2026, 12, 9, 14, 20, 0)
            .unwrap()
            .to_rfc3339();
        std::fs::write(
            &file,
            format!(
                "{{\"type\":\"assistant\",\"isApiErrorMessage\":true,\"timestamp\":\"{earlier}\",\"message\":{{\"content\":\"You've hit your limit · resets 5pm\"}}}}\n{{\"type\":\"assistant\",\"timestamp\":\"{later}\",\"message\":{{\"content\":\"Back online and ready to help.\"}}}}\n"
            ),
        )
        .unwrap();
        let matcher = limits::Matcher::new(&[]);
        assert!(claude_file(&file, &matcher, now).is_none());
    }
}
