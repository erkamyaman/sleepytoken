use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;

use chrono::{DateTime, Local};
use regex::Regex;
use serde::Serialize;

use crate::sources::Item;
use crate::util;

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub id: usize,
    pub text: String,
    pub sources: Vec<String>,
    pub locations: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_with: Option<String>,
    pub mentions: usize,
    pub last_seen: String,
    #[serde(skip)]
    pub score: f64,
    #[serde(skip)]
    pub when: DateTime<Local>,
}

fn strong() -> Option<&'static Regex> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)\b(ideas?|someday|backlog|wishlist|follow[- ]?ups?|todo|next steps?|not done|later|would be (?:cool|nice|great)|we should (?:build|make|add|try|write)|i want to (?:build|make|write|try|learn)|let'?s (?:build|make)|new (?:product|tool|app|project)|side project|could build|fikir|ileride|sonra bak)\b",
        )
        .ok()
    })
    .as_ref()
}

fn medium() -> Option<&'static Regex> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(should|maybe|eventually|explore|research|look into|try out|prototype|experiment)\b")
            .ok()
    })
    .as_ref()
}

pub fn starts_like_idea(line: &str) -> bool {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:[-*+]\s+|\d+[.)]\s+)?(?:\*\*|__)?(?:todo|idea|ideas|next|next steps?|later|someday|follow[- ]?ups?|backlog|not done|wishlist|open questions?|fikir)\b\s*(?:\*\*|__)?\s*[:\-–]"
        )
        .ok()
    })
    .as_ref()
    .is_some_and(|re| re.is_match(line))
}

pub fn idea_heading(heading: &str) -> bool {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)\b(ideas?|to[- ]?dos?|next steps?|later|someday|backlog|wishlist|follow[- ]?ups?|not done|open questions?|roadmap|plans?)\b")
            .ok()
    })
    .as_ref()
    .is_some_and(|re| re.is_match(heading))
}

pub fn marker_weight(text: &str) -> f64 {
    let s = strong().map_or(0, |r| r.find_iter(text).count()) as f64;
    let m = medium().map_or(0, |r| r.find_iter(text).count()) as f64;
    (s * 2.0 + m * 0.75).min(4.0)
}

pub fn redact(text: &str) -> String {
    static R: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = R.get_or_init(|| {
        [
            r"sk-[A-Za-z0-9_\-]{16,}",
            r"(?:ghp|gho|ghu|ghs|github_pat)_[A-Za-z0-9_]{20,}",
            r"xox[abprs]-[A-Za-z0-9\-]{10,}",
            // AWS access keys: long-term (AKIA) and temporary STS (ASIA).
            r"A(?:KI|SI)A[0-9A-Z]{16}",
            // Stripe secret and restricted keys, GitLab personal access tokens, Hugging Face tokens.
            r"(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}",
            r"glpat-[A-Za-z0-9_\-]{20,}",
            r"hf_[A-Za-z0-9]{30,}",
            r"AIza[0-9A-Za-z_\-]{30,}",
            r"(?i)bearer\s+[A-Za-z0-9._\-]{16,}",
            r"(?i)(?:password|passwd|secret|token|api[_-]?key)\s*[:=]\s*\S+",
            r"[\w.+-]+@[\w-]+(?:\.[\w-]+)*\.[A-Za-z]{2,}",
        ]
        .iter()
        .filter_map(|p| Regex::new(p).ok())
        .collect()
    });
    // A long run of key-like characters is a token only with a digit in it:
    // `src/components/dashboard/RevenueChartWidget.tsx` and long kebab-case
    // names are words, while keys, base64 and commit hashes carry digits.
    static LONG: OnceLock<Option<Regex>> = OnceLock::new();
    let long = LONG.get_or_init(|| Regex::new(r"[A-Za-z0-9+/=_\-]{40,}").ok());
    let mut out = text.to_string();
    for re in patterns {
        out = re.replace_all(&out, "[redacted]").into_owned();
    }
    if let Some(long) = long {
        out = long
            .replace_all(&out, |c: &regex::Captures| {
                if c[0].bytes().any(|b| b.is_ascii_digit()) {
                    "[redacted]".to_string()
                } else {
                    c[0].to_string()
                }
            })
            .into_owned();
    }
    out
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2)
        .map(str::to_lowercase)
        .collect()
}

fn similar(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let inter = a.intersection(b).count() as f64;
    let small = a.len().min(b.len()) as f64;
    let union = a.union(b).count() as f64;
    inter / union >= 0.55 || (small >= 6.0 && inter / small >= 0.8)
}

fn recency(when: DateTime<Local>) -> f64 {
    let age = util::age_days(when);
    (0.5f64).powf(age / 14.0).max(0.15)
}

/// An item's score before merging: its weight, faded by age.
pub fn base_score(item: &Item) -> f64 {
    item.weight * recency(item.when)
}

/// Remembered completion text without its trailing block ID. History saved
/// before block IDs were dropped may carry the ID itself, or, for a long
/// digit-bearing ID that redaction mistook for a secret, `^[redacted]` in
/// its place. Both forms normalize to the text the note now shows.
fn without_remembered_block_id(text: &str) -> &str {
    if let Some(before) = text.strip_suffix(" ^[redacted]") {
        let before = before.trim_end();
        if !before.is_empty() {
            return before;
        }
    }
    crate::sources::without_block_id(text)
}

pub fn rank(items: Vec<Item>, limit: usize, done: &[String]) -> Vec<Candidate> {
    // A task finished before block IDs were dropped may be remembered with
    // its ID, as in `Fix cache bug ^alpha-bravo-charlie-delta`, while the
    // note now reads without it. Match a Markdown candidate against the
    // remembered text both as saved and with a trailing block ID dropped,
    // so it stays finished. Other sources keep a trailing `^...` as literal
    // text, so only the text as saved may hide their candidates: dropping
    // the ID could leave a short prefix that matches an unrelated task.
    let done_sets: Vec<(String, HashSet<String>)> = done
        .iter()
        .map(|d| d.trim())
        .map(|d| (d.to_lowercase(), words(d)))
        .filter(|(raw, set)| !raw.is_empty() && !set.is_empty())
        .collect();
    let normalized_done_sets: Vec<(String, HashSet<String>)> = done
        .iter()
        .map(|d| without_remembered_block_id(d.trim()))
        .map(|d| (d.to_lowercase(), words(d)))
        .filter(|(raw, set)| !raw.is_empty() && !set.is_empty())
        .collect();
    // Exact text is kept apart from the word sets: a short finished idea
    // such as `Do it` (from `- [ ] Do it ^long-block-id`) has no words
    // longer than two letters and is under the substring length limit, so
    // only an exact match against the saved or normalized history text can
    // keep it finished.
    let done_raw: Vec<String> = done
        .iter()
        .map(|d| d.trim().to_lowercase())
        .filter(|raw| !raw.is_empty())
        .collect();
    let normalized_done_raw: Vec<String> = done
        .iter()
        .map(|d| without_remembered_block_id(d.trim()).to_lowercase())
        .filter(|raw| !raw.is_empty())
        .collect();
    let already_done = |text: &str, set: &HashSet<String>, markdown: bool| -> bool {
        let lower = text.trim().to_lowercase();
        if done_raw.contains(&lower) || (markdown && normalized_done_raw.contains(&lower)) {
            return true;
        }
        let matches = |sets: &[(String, HashSet<String>)]| {
            sets.iter().any(|(raw, dset)| {
                similar(set, dset) || (raw.len() >= 12 && lower.contains(raw.as_str()))
            })
        };
        matches(&done_sets) || (markdown && matches(&normalized_done_sets))
    };
    let mut groups: Vec<(HashSet<String>, Candidate)> = Vec::new();
    for item in items {
        let text = redact(&item.text);
        // An item whose block ID was dropped is measured as written, so
        // dropping the ID cannot make it too short to rank. Text that was
        // already too short before stripping is still dropped.
        let written_len = item.pre_strip_len.unwrap_or_else(|| text.trim().len());
        if text.trim().len() < 12 && written_len < 12 {
            continue;
        }
        let set = words(&text);
        if already_done(&text, &set, item.source == "markdown") {
            continue;
        }
        let base = base_score(&item);
        if let Some((_, c)) = groups.iter_mut().find(|(w, _)| similar(w, &set)) {
            c.mentions += 1;
            c.score += base * 0.6 + 0.75;
            if !c.sources.contains(&item.source) {
                c.sources.push(item.source);
            }
            if c.locations.len() < 4 && !c.locations.contains(&item.location) {
                c.locations.push(item.location);
            }
            if item.when > c.when {
                c.when = item.when;
            }
            if c.repo.is_none() {
                c.repo = item.repo;
            }
            continue;
        }
        groups.push((
            set,
            Candidate {
                id: 0,
                text,
                sources: vec![item.source],
                locations: vec![item.location],
                repo: item.repo,
                ended_with: item.ended_with.map(|t| redact(&t)),
                mentions: 1,
                last_seen: String::new(),
                score: base,
                when: item.when,
            },
        ));
    }
    let mut out: Vec<Candidate> = groups.into_iter().map(|(_, c)| c).collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(limit);
    for (i, c) in out.iter_mut().enumerate() {
        c.id = i + 1;
        c.last_seen = c.when.format("%Y-%m-%d").to_string();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn item(text: &str, source: &str, weight: f64, days_ago: i64) -> Item {
        Item {
            source: source.into(),
            location: format!("{source}.md"),
            text: text.into(),
            when: Local::now() - Duration::days(days_ago),
            repo: None,
            weight,
            ended_with: None,
            pre_strip_len: None,
        }
    }

    #[test]
    fn markers() {
        assert!(marker_weight("Idea: a menu bar app for tokens") >= 2.0);
        assert!(marker_weight("we should build a grok adapter later") >= 4.0);
        assert_eq!(marker_weight("fix the failing build"), 0.0);
    }

    #[test]
    fn idea_prefixes_and_headings() {
        assert!(starts_like_idea("Idea: a menu bar app"));
        assert!(starts_like_idea("- **TODO:** add grok"));
        assert!(starts_like_idea("+ TODO: add grok"));
        assert!(starts_like_idea("1. Idea: a menu bar app"));
        assert!(starts_like_idea("2) Idea: a menu bar app"));
        assert!(starts_like_idea("Next steps - ship it"));
        assert!(!starts_like_idea("Traces are examined later with the CLI:"));
        assert!(idea_heading("Next steps"));
        assert!(!idea_heading("Breaking Changes"));
        for heading in ["TODO", "TODOs", "To-do", "To-Do", "To-dos", "To do"] {
            assert!(idea_heading(heading), "{heading} is not an idea heading");
        }
        assert!(!idea_heading("Todoist export"));
    }

    #[test]
    fn redacts_secrets() {
        let t =
            redact("use sk-abcdefghijklmnopqrstuv and mail me at a.b@example.com, token=xyz123");
        assert!(!t.contains("sk-abc"));
        assert!(!t.contains("example.com"));
        assert!(!t.contains("xyz123"));
        assert_eq!(redact("upgrade to react@18.3.1"), "upgrade to react@18.3.1");
    }

    #[test]
    fn long_names_without_digits_are_not_secrets() {
        for text in [
            "Refactor src/components/dashboard/RevenueChartWidget.tsx to hooks",
            "rename docs/this-is-a-very-long-kebab-case-file-name.md",
            "split handle_incoming_webhook_delivery_and_retry_queue into two",
        ] {
            assert_eq!(redact(text), text);
        }
        for secret in [
            "3f2a9c1d8e7b6a5f4e3d2c1b0a9f8e7d6c5b4a39",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        ] {
            assert_eq!(redact(&format!("x {secret} y")), "x [redacted] y");
        }
    }

    #[test]
    fn every_redaction_pattern_hides_its_secret() {
        for secret in [
            "sk-abcdefghijklmnopqrstuv",
            "ghp_abcdefghijklmnopqrstuvwxyz",
            "xoxb-1234567890abc",
            // Built from two halves, so secret scanners run on this file find no key in it.
            concat!("AKIA", "ABCDEFGHIJKLMNOP"),
            concat!("ASIA", "ABCDEFGHIJKLMNOP"),
            concat!("sk_live_", "abcdefghijklmnop1234"),
            concat!("rk_test_", "abcdefghijklmnop1234"),
            concat!("glpat-", "abcdefghij1234567890"),
            concat!("hf_", "abcdefghijklmnopqrstuvwxyz123456"),
            "AIzaabcdefghijklmnopqrstuvwxyz0123456",
            "Bearer abcdefghijklmnopqrstuv",
            "password: hunter2hunter2",
            "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlq",
            "a.b@example.com",
        ] {
            let out = redact(&format!("x {secret} y"));
            assert!(!out.contains(secret), "{secret} survived: {out}");
        }
    }

    #[test]
    fn merges_repeats_and_prefers_recent() {
        let items = vec![
            item(
                "build a grok adapter for the overnight runner",
                "claude session",
                2.0,
                1,
            ),
            item(
                "Idea: grok adapter for the overnight runner",
                "markdown",
                2.0,
                3,
            ),
            item(
                "old idea about a pottery website someday",
                "markdown",
                2.0,
                90,
            ),
            item(
                "research usage limits of every coding agent",
                "codex session",
                2.0,
                2,
            ),
        ];
        let ranked = rank(items, 10, &[]);
        assert_eq!(ranked.len(), 3);
        assert!(ranked[0].text.contains("grok"));
        assert_eq!(ranked[0].mentions, 2);
        assert_eq!(ranked[0].sources, ["claude session", "markdown"]);
        assert!(ranked[2].text.contains("pottery"));
        assert_eq!(ranked[0].id, 1);
    }

    #[test]
    fn drops_already_finished_ideas() {
        let items = vec![
            item(
                "Idea: build a menu bar moon that shows tokens left",
                "markdown",
                2.0,
                1,
            ),
            item(
                "research usage limits of every coding agent",
                "codex session",
                2.0,
                2,
            ),
        ];
        let done = vec!["menu bar moon that shows tokens left".to_string()];
        let ranked = rank(items, 10, &done);
        assert_eq!(ranked.len(), 1);
        assert!(ranked[0].text.contains("usage limits"));
    }

    #[test]
    fn drops_finished_ideas_remembered_with_a_block_id() {
        // Finished before block IDs were dropped, so history still carries
        // the ID the note no longer shows.
        let items = vec![
            item("Fix cache bug", "markdown", 3.0, 1),
            item(
                "research usage limits of every coding agent",
                "codex session",
                2.0,
                2,
            ),
        ];
        let done = vec!["Fix cache bug ^alpha-bravo-charlie-delta".to_string()];
        let ranked = rank(items, 10, &done);
        assert_eq!(ranked.len(), 1);
        assert!(ranked[0].text.contains("usage limits"));
    }

    #[test]
    fn normalized_history_matching_is_markdown_only() {
        // Dropping the remembered ID leaves `Match pattern`, which must not
        // hide a Bear or plain-text task whose own `^...` is literal text.
        // The same stripped prefix still hides the Markdown candidate.
        let done = vec!["Match pattern ^alpha-bravo-charlie-delta".to_string()];
        for source in ["Bear", "Apple Notes"] {
            let items = vec![item(
                "Match pattern ^echo-foxtrot-golf-hotel",
                source,
                3.0,
                1,
            )];
            let ranked = rank(items, 10, &done);
            assert_eq!(ranked.len(), 1, "{source}");
            assert_eq!(ranked[0].text, "Match pattern ^echo-foxtrot-golf-hotel");
        }
        let items = vec![item("Match pattern", "markdown", 3.0, 1)];
        assert!(rank(items, 10, &done).is_empty());
    }

    #[test]
    fn completed_short_idea_with_a_block_id_stays_finished() {
        // `Do it` has no words longer than two letters, so word-set
        // similarity cannot match it, and the saved text is not a substring
        // of it. The exact match against the normalized history text must
        // still keep the completed idea out of the ranking.
        let items = crate::sources::lines_with_ideas(
            "- [ ] Do it ^long-block-id\n",
            "markdown",
            "notes.md",
            Local::now(),
            None,
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Do it");
        let done = vec!["Do it ^long-block-id".to_string()];
        assert!(rank(items, 10, &done).is_empty());
    }

    #[test]
    fn completed_short_idea_remembered_with_a_redacted_block_id_stays_finished() {
        // Before block IDs were dropped, a long digit-bearing ID was
        // redacted as secret-like, so history remembers `Do it
        // ^[redacted]` while extraction now yields just `Do it`. The
        // normalized history text must drop that suffix too, or the
        // completed short idea reappears.
        let items = crate::sources::lines_with_ideas(
            "- [ ] Do it ^0123456789abcdef0123456789abcdef01234567\n",
            "markdown",
            "notes.md",
            Local::now(),
            None,
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Do it");
        let done = vec!["Do it ^[redacted]".to_string()];
        assert!(rank(items, 10, &done).is_empty());

        // The redacted suffix is only normalized for Markdown candidates:
        // a Bear task whose own trailing `^...` is literal text still ranks.
        let done = vec!["Match pattern ^[redacted]".to_string()];
        let items = vec![item(
            "Match pattern ^echo-foxtrot-golf-hotel",
            "Bear",
            3.0,
            1,
        )];
        let ranked = rank(items, 10, &done);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].text, "Match pattern ^echo-foxtrot-golf-hotel");
        let items = vec![item("Match pattern", "markdown", 3.0, 1)];
        assert!(rank(items, 10, &done).is_empty());
    }

    #[test]
    fn short_task_with_a_long_block_id_still_ranks() {
        // No heading to pad the text: as written, `Fix bug
        // ^long-block-id` passed the length check in `rank`, so dropping
        // the ID must not drop the task. The ID stays out of the text.
        let items = crate::sources::lines_with_ideas(
            "- [ ] Fix bug ^long-block-id\n",
            "markdown",
            "notes.md",
            Local::now(),
            None,
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Fix bug");
        assert_eq!(items[0].weight, 3.0);
        let ranked = rank(items, 10, &[]);
        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].text, "Fix bug");

        // Already too short as written (`Fix bug ^id` is 11 bytes), so it
        // is still dropped, as it was before block IDs were stripped.
        let items = crate::sources::lines_with_ideas(
            "- [ ] Fix bug ^id\n",
            "markdown",
            "notes.md",
            Local::now(),
            None,
        );
        assert_eq!(items.len(), 1);
        assert!(rank(items, 10, &[]).is_empty());
    }
}
