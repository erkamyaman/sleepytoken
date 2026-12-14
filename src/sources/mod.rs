use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};

use crate::agents::Agent;
use crate::config::Config;
use crate::ideas;

pub mod notes;
pub mod org;
pub mod repos;
pub mod sessions;
pub mod trackers;

#[derive(Debug, Clone)]
pub struct Item {
    pub source: String,
    pub location: String,
    pub text: String,
    pub when: DateTime<Local>,
    pub repo: Option<PathBuf>,
    pub weight: f64,
    pub ended_with: Option<String>,
    /// Length of the text as written, before an Obsidian block ID was
    /// dropped from it, after the same cut and redaction `rank` applies.
    /// `None` when nothing was dropped, so `rank` measures `text` itself.
    /// Dropping the ID must not make an item too short to rank: as
    /// written it counted, so it still counts, while the ID itself stays
    /// out of the candidate text.
    pub pre_strip_len: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct SourceReport {
    pub name: String,
    pub items: usize,
    pub note: String,
}

pub fn collect(cfg: &Config, agents: &[Agent]) -> (Vec<Item>, Vec<SourceReport>) {
    let mut items = Vec::new();
    let mut reports = Vec::new();
    let mut add = |name: &str, found: Vec<Item>, note: String| {
        reports.push(SourceReport {
            name: name.to_string(),
            items: found.len(),
            note,
        });
        items.extend(found);
    };

    for agent in agents {
        if agent.sessions.is_empty() || !cfg.source_on(&agent.name) {
            continue;
        }
        let (found, files) = sessions::read_agent(agent, cfg.days(), &cfg.out_dir());
        if files > 0 {
            add(
                &format!("{} sessions", agent.name),
                found,
                format!("{files} files"),
            );
        }
    }

    let repo_list = repos::discover(cfg);
    if cfg.source_on("markdown") {
        let (found, files) = notes::markdown(cfg, &repo_list);
        if files > 0 {
            add("markdown notes", found, format!("{files} files"));
        }
    }
    if cfg.source_on("org") {
        let (found, files) = org::org(cfg);
        if files > 0 {
            add("org notes", found, format!("{files} files"));
        }
    }
    if cfg.source_on("bear")
        && let Some((found, n)) = notes::bear()
    {
        add("Bear", found, format!("{n} notes"));
    }
    if cfg.source_on("apple-notes")
        && let Some((found, n)) = notes::apple_notes()
    {
        add("Apple Notes", found, format!("{n} notes"));
    }
    if cfg.source_on("apple-reminders")
        && let Some((found, n)) = notes::apple_reminders()
    {
        add("Apple Reminders", found, format!("{n} reminders"));
    }
    if cfg.source_on("repos") && !repo_list.is_empty() {
        let found = repos::todos(&repo_list, cfg.days());
        add("TODO comments", found, format!("{} repos", repo_list.len()));
        let (found, n) = repos::aider(&repo_list, cfg.days());
        if n > 0 {
            add("aider history", found, format!("{n} repos"));
        }
    }
    if cfg.source_on("github")
        && let Some(found) = trackers::github(&repo_list)
    {
        add("GitHub issues", found, "assigned or opened by you".into());
    }
    if cfg.source_on("notion")
        && let Some(found) = trackers::notion()
    {
        add("Notion", found, "recent pages".into());
    }
    if cfg.source_on("linear")
        && let Some(found) = trackers::linear()
    {
        add("Linear", found, "assigned to you".into());
    }
    if cfg.source_on("jira")
        && let Some(found) = trackers::jira()
    {
        add("Jira", found, "assigned to you".into());
    }
    // A line already read by a notes source is not counted again as a TODO comment.
    let noted: std::collections::HashSet<String> = items
        .iter()
        .filter(|i| i.source != "TODO comment")
        .map(|i| i.location.clone())
        .collect();
    items.retain(|i| i.source != "TODO comment" || !noted.contains(&i.location));
    (items, reports)
}

pub fn git_root(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start);
    while let Some(d) = dir {
        if d.join(".git").exists() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// Count nested Markdown blockquotes, with or without spaces between the marks.
fn blockquote(mut line: &str) -> (usize, &str) {
    let mut depth = 0;
    while let Some(rest) = line.strip_prefix('>') {
        depth += 1;
        line = rest.trim_start();
    }
    (depth, line)
}

fn code_fence(line: &str) -> Option<(&str, &str)> {
    let marker = *line.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let width = line.bytes().take_while(|&byte| byte == marker).count();
    let info = &line[width..];
    (width >= 3 && (marker != b'`' || !info.contains('`'))).then_some((&line[..width], info))
}

/// The text of a Markdown heading: 1 to 6 `#` marks, then a space or the end of the line.
/// `#work` or `#project/sleepytoken` is an Obsidian or Logseq tag, not a heading.
fn heading_text(line: &str) -> Option<&str> {
    let marks = line.bytes().take_while(|&b| b == b'#').count();
    let rest = &line[marks..];
    ((1..=6).contains(&marks) && (rest.is_empty() || rest.starts_with([' ', '\t'])))
        .then(|| rest.trim())
}

/// What follows a Markdown list marker (`-`, `*`, `+`, `1.` or `1)`) and its space, or None when
/// the line is not a list item.
fn after_list_marker(line: &str) -> Option<&str> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = match digits {
        0 => line.strip_prefix(['-', '*', '+'])?,
        1..=9 => line[digits..].strip_prefix(['.', ')'])?,
        _ => return None,
    };
    rest.starts_with([' ', '\t']).then(|| rest.trim_start())
}

/// The text of `line` outside comments, and the comment still open at its end: Obsidian's
/// `%% ... %%` and HTML's `<!-- ... -->`, which may span lines. `open` is the closing mark of a
/// comment left open by an earlier line. Nothing in a comment is shown in the note, so nothing in
/// it is an idea.
fn outside_comments(line: &str, mut open: Option<&'static str>) -> (String, Option<&'static str>) {
    let mut out = String::new();
    let mut rest = line;
    loop {
        if let Some(close) = open {
            let Some(end) = rest.find(close) else {
                return (out, open);
            };
            rest = &rest[end + close.len()..];
            open = None;
            continue;
        }
        let first = [("%%", "%%"), ("<!--", "-->")]
            .into_iter()
            .filter_map(|(start, close)| rest.find(start).map(|at| (at, start, close)))
            .min_by_key(|&(at, ..)| at);
        let Some((at, start, close)) = first else {
            out.push_str(rest);
            return (out, None);
        };
        out.push_str(&rest[..at]);
        rest = &rest[at + start.len()..];
        open = Some(close);
    }
}

/// What follows a Logseq task marker from `markers` (`TODO Write the post`): the marker in
/// capitals, as Logseq writes it, then a space.
fn logseq_marker<'a>(rest: &'a str, markers: &[&str]) -> Option<&'a str> {
    markers.iter().find_map(|m| {
        rest.strip_prefix(m)
            .filter(|after| after.starts_with([' ', '\t']))
    })
}

/// The text of an open Logseq task: a block that starts with `TODO`, `DOING`, `LATER`, `NOW` or
/// `WAITING`, the markers Logseq gives a task until it is `DONE` or `CANCELED`.
fn logseq_open_task(rest: &str) -> Option<&str> {
    logseq_marker(rest, &["TODO", "DOING", "LATER", "NOW", "WAITING"])
}

/// `text` without an Obsidian block ID at its very end: a space, `^`, then
/// letters, digits and `-`, as in `Write the release notes ^release-notes`.
/// Obsidian hides the ID when the note is shown, so it is not part of the
/// idea. A `^` elsewhere, as in `2^10` or `^ see above`, stays.
pub(crate) fn without_block_id(text: &str) -> &str {
    let Some((before, id)) = text.rsplit_once(" ^") else {
        return text;
    };
    if !before.is_empty()
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        before.trim_end()
    } else {
        text
    }
}

pub fn lines_with_ideas(
    body: &str,
    source: &str,
    location: &str,
    when: DateTime<Local>,
    repo: Option<PathBuf>,
) -> Vec<Item> {
    ideas_in_lines(body, source, location, when, repo, true, true)
}

/// Like [`lines_with_ideas`] for Bear notes, where a trailing `^ERROR` is
/// literal text, not an Obsidian block ID, so it stays.
pub fn bear_lines_with_ideas(
    body: &str,
    source: &str,
    location: &str,
    when: DateTime<Local>,
    repo: Option<PathBuf>,
) -> Vec<Item> {
    ideas_in_lines(body, source, location, when, repo, true, false)
}

/// Like [`lines_with_ideas`] for plain text, such as Apple Notes, where
/// `%%` and `<!--` are literal text and not comments.
pub fn plain_lines_with_ideas(
    body: &str,
    source: &str,
    location: &str,
    when: DateTime<Local>,
    repo: Option<PathBuf>,
) -> Vec<Item> {
    ideas_in_lines(body, source, location, when, repo, false, false)
}

fn ideas_in_lines(
    body: &str,
    source: &str,
    location: &str,
    when: DateTime<Local>,
    repo: Option<PathBuf>,
    comments: bool,
    block_ids: bool,
) -> Vec<Item> {
    let mut out = Vec::new();
    let lines: Vec<&str> = body.lines().collect();
    let mut heading = String::new();
    let mut open_fence: Option<(usize, String)> = None;
    let mut open_comment = None;
    let mut skip_next = false;
    let mut front_matter = lines.first().is_some_and(|l| l.trim() == "---")
        && lines.iter().skip(1).any(|l| l.trim() == "---");
    for (i, raw) in lines.iter().enumerate() {
        if skip_next {
            skip_next = false;
            continue;
        }
        // Front matter and fences are read from the raw line, so a `%%` or
        // `<!--` in a YAML value or a fence's info string opens no comment.
        if front_matter {
            if i > 0 && raw.trim() == "---" {
                front_matter = false;
            }
            continue;
        }
        let (depth, quoted) = blockquote(raw.trim());
        let fence = code_fence(quoted);
        // A quoted fence ends with its quote. Deeper quote marks inside it are literal.
        if let Some((open_depth, open)) = &open_fence
            && depth >= *open_depth
        {
            if depth == *open_depth
                && let Some((marker, "")) = fence
                && marker.starts_with(open.as_str())
            {
                open_fence = None;
            }
            continue;
        }
        open_fence = None;
        if open_comment.is_none()
            && let Some((marker, _)) = fence
        {
            open_fence = Some((depth, marker.to_string()));
            continue;
        }
        let visible;
        let line = if comments
            && (open_comment.is_some() || quoted.contains("%%") || quoted.contains("<!--"))
        {
            (visible, open_comment) = outside_comments(quoted, open_comment);
            visible.trim()
        } else {
            quoted
        };
        if let Some((marker, _)) = code_fence(line) {
            open_fence = Some((depth, marker.to_string()));
            continue;
        }
        if line.is_empty() {
            continue;
        }
        // A heading inside a quote must not change the surrounding note's heading.
        if depth == 0
            && let Some(h) = heading_text(line)
        {
            heading = h.to_string();
            continue;
        }
        let is_setext = depth == 0
            && after_list_marker(line).is_none()
            && lines.get(i + 1).is_some_and(|next| {
                let next = next.trim();
                !next.is_empty()
                    && (next.chars().all(|c| c == '=') || next.chars().all(|c| c == '-'))
            });
        if is_setext {
            heading = line.to_string();
            skip_next = true;
            continue;
        }
        let item = after_list_marker(line);
        let unchecked_raw = item
            .and_then(|rest| {
                // A short Logseq task is left to the line rules below, so it
                // still counts under a heading like `# TODO`, as before.
                rest.strip_prefix("[ ]")
                    .or_else(|| logseq_open_task(rest).filter(|t| t.trim().len() >= 8))
            })
            .map(str::trim);
        // `[-]` is a cancelled task (Obsidian): closed, like a checked box (#94). Logseq's `DONE`
        // and `CANCELED` blocks are closed the same way.
        let checked = item.is_some_and(|rest| {
            rest.starts_with("[x]")
                || rest.starts_with("[X]")
                || rest.starts_with("[-]")
                || logseq_marker(rest, &["DONE", "CANCELED", "CANCELLED"]).is_some()
        });
        let list_item = item.is_some() && !checked;
        // Eligibility uses the text as written, before a block ID is
        // dropped: `Fix bug ^id` counted before, so it still counts.
        let weight = match unchecked_raw {
            Some(rest) if rest.len() >= 8 => 3.0,
            Some(_) => 0.0,
            None if ideas::starts_like_idea(line) => 2.5,
            None if list_item && ideas::idea_heading(&heading) && line.len() >= 12 => 2.5,
            None => 0.0,
        };
        if weight < 1.0 {
            continue;
        }
        // Collect the continuations before choosing which line to drop a
        // block ID from: the ID sits at the end of the whole block, so a
        // `^...` at the end of the first line is literal text when the
        // block continues, as in `Check the regex ^ERROR` followed by
        // `before matching log lines`.
        // A comment left open on this line hides the lines after it.
        let continues = if open_comment.is_some() { 0 } else { 2 };
        fn continuation<'a>(raw: &'a str, depth: usize, comments: bool) -> Option<&'a str> {
            let (next_depth, next) = blockquote(raw.trim());
            (next_depth == depth
                && !next.is_empty()
                && !(depth > 0 && next.starts_with("[!"))
                && !(comments && (next.contains("%%") || next.contains("<!--")))
                && heading_text(next).is_none()
                && after_list_marker(next).is_none()
                && code_fence(next).is_none()
                && !ideas::starts_like_idea(next))
            .then_some(next)
        }
        let mut continuations = Vec::new();
        for next in lines.iter().skip(i + 1).take(continues) {
            let Some(next) = continuation(next, depth, comments) else {
                break;
            };
            continuations.push(next);
        }
        // The capture limit is not the block end: when a further eligible
        // continuation follows the captured ones, the last captured line is
        // mid-block and its trailing `^...` is literal text.
        let block_ends = continuations.len() < continues
            || lines
                .get(i + 1 + continuations.len())
                .is_none_or(|next| continuation(next, depth, comments).is_none());
        let mut text = String::new();
        let mut original = String::new();
        if !heading.is_empty() {
            let prefix = format!("(under \"{heading}\") ");
            text.push_str(&prefix);
            original.push_str(&prefix);
        }
        let first = unchecked_raw.unwrap_or(line);
        text.push_str(if block_ids && continuations.is_empty() {
            without_block_id(first)
        } else {
            first
        });
        original.push_str(first);
        let last = continuations.len().checked_sub(1);
        for (at, next) in continuations.iter().enumerate() {
            text.push(' ');
            text.push_str(if block_ids && block_ends && Some(at) == last {
                without_block_id(next)
            } else {
                next
            });
            original.push(' ');
            original.push_str(next);
        }
        // Only carry the original length when dropping a block ID actually
        // shortened the text; otherwise `rank` measures the text itself.
        let pre_strip_len = (original.len() != text.len()).then(|| {
            ideas::redact(&crate::util::cut(&original, 500))
                .trim()
                .len()
        });
        out.push(Item {
            source: source.to_string(),
            location: format!("{location}:{}", i + 1),
            text: crate::util::cut(&text, 500),
            when,
            repo: repo.clone(),
            weight,
            ended_with: None,
            pre_strip_len,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_unchecked_boxes_and_marker_lines() {
        let body = "# Plans\n- [ ] Write a Grok adapter for the night runner\n- [x] done thing that is long\nplain line we should do later in prose\nIdea: a menu bar app that shows tokens left\n```\n// TODO inside code is skipped\n```\n## Next steps\n- record the demo gif at night\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(items.len(), 3);
        assert!(items[2].text.contains("demo gif"));
        assert!(items[0].text.contains("Grok adapter"));
        assert!(items[0].text.contains("under \"Plans\""));
        assert_eq!(items[0].location, "notes.md:2");
        assert!(items[1].text.contains("menu bar"));

        let body = "> [!todo] Later\n> - [ ] Add a weekly digest of finished tasks\n> Idea: a tiny menu bar token meter\n";
        let items = lines_with_ideas(body, "markdown", "callout.md", Local::now(), None);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "Add a weekly digest of finished tasks");
        assert_eq!(items[0].location, "callout.md:2");
        assert_eq!(items[1].text, "Idea: a tiny menu bar token meter");

        let body = "> >- [ ] Add a weekly digest\n>> of finished tasks\n> > - [x] Ship it already\n> > Idea: a tiny menu bar token meter\n>> [!note] Later\n";
        let items = lines_with_ideas(body, "markdown", "nested.md", Local::now(), None);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].text, "Add a weekly digest of finished tasks");
        assert_eq!(items[1].text, "Idea: a tiny menu bar token meter");

        let body = "- [ ] Add a weekly digest of finished tasks\n+ [ ] Build a tiny menu bar token meter\n1. [ ] Write a changelog generator for my notes\n+ [x] Ship the release notes page\n2) [X] Record the demo video at night\n";
        let items = lines_with_ideas(body, "markdown", "todo.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Add a weekly digest of finished tasks",
                "Build a tiny menu bar token meter",
                "Write a changelog generator for my notes",
            ]
        );

        // A cancelled box, as Obsidian writes it, is closed like a checked one (#94).
        let body = "## Ideas\n- [ ] Add a weekly digest of finished tasks\n- [-] Port the whole app to Electron\n+ [-] Rewrite the notes parser in Go\n1. [-] Build a cloud sync service for notes\n";
        let items = lines_with_ideas(body, "markdown", "ideas.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            ["(under \"Ideas\") Add a weekly digest of finished tasks"]
        );

        // An Obsidian block ID at the very end of the line is hidden in the
        // note, so it is not part of the idea (#205). A `^` elsewhere stays.
        let body = "- [ ] Write the release notes for the beta ^release-notes\nIdea: a tiny menu bar token meter ^token-meter\n- [ ] Check that 2^10 rows fit on the page\n- [ ] Look at the plan ^ see above\n";
        let items = lines_with_ideas(body, "markdown", "plans.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Write the release notes for the beta",
                "Idea: a tiny menu bar token meter",
                "Check that 2^10 rows fit on the page",
                "Look at the plan ^ see above",
            ]
        );

        // Dropping the ID must not make a task too short to count: as
        // written it passed the length check, so it still does.
        let body = "## Production backlog\n- [ ] Fix bug ^id\n";
        let items = lines_with_ideas(body, "markdown", "plans.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["(under \"Production backlog\") Fix bug"]);

        // A block ID at the end of a continuation line is dropped too, but
        // one in the middle of the block is literal text and stays.
        let body = "- [ ] Build a weekly digest\n  for the dashboard ^digest\n- [ ] Build a weekly digest\n  for the ^dashboard\n  and the team\n";
        let items = lines_with_ideas(body, "markdown", "plans.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Build a weekly digest for the dashboard",
                "Build a weekly digest for the ^dashboard and the team",
            ]
        );

        // A caret at the end of the first line is literal text when the
        // block continues; a single-line task still drops its block ID.
        let body = "- [ ] Check the regex ^ERROR\n  before matching log lines\n- [ ] Check the regex ^block-id\n";
        let items = lines_with_ideas(body, "markdown", "plans.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Check the regex ^ERROR before matching log lines",
                "Check the regex",
            ]
        );

        // Hitting the two-line capture limit is not the block end: with a
        // further eligible continuation after `match ^ERROR`, the caret is
        // literal text. Without it, the block ends there and the ID drops.
        let body = "- [ ] Build a weekly digest\n  process the input\n  match ^ERROR\n  before matching log lines\n";
        let items = lines_with_ideas(body, "markdown", "plans.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            ["Build a weekly digest process the input match ^ERROR"]
        );
        let body = "- [ ] Build a weekly digest\n  process the input\n  match ^ERROR\n";
        let items = lines_with_ideas(body, "markdown", "plans.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["Build a weekly digest process the input match"]);

        assert_eq!(after_list_marker("12. next"), Some("next"));
        assert_eq!(after_list_marker("---"), None);
        assert_eq!(after_list_marker("2026.12 was a year"), None);
    }

    #[test]
    fn comments_hide_their_lines() {
        let body = "- [ ] Add a weekly digest of finished tasks\n%%\n- [ ] Port the whole app to Electron\nIdea: a cloud sync service\n%%\n<!--\n- [ ] Rewrite the notes parser in Go\n-->\n<!-- - [ ] An old task left in a one-line comment -->\n- [ ] Build a tiny menu bar token meter %% maybe as a widget %%\n- [ ] Record the demo video at night <!-- for the README\n- [ ] still in the comment -->\n```mermaid\n%% a mermaid comment, not an Obsidian one\n```\nIdea: a print layout for the report\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Add a weekly digest of finished tasks",
                "Build a tiny menu bar token meter",
                "Record the demo video at night",
                "Idea: a print layout for the report",
            ]
        );
        assert_eq!(items[3].location, "notes.md:16");
    }

    #[test]
    fn comment_markers_in_front_matter_fences_and_plain_text() {
        let texts =
            |items: Vec<Item>| -> Vec<String> { items.into_iter().map(|i| i.text).collect() };
        // A `<!--` in a YAML value does not hide the closing `---`.
        let body = "---\ntitle: \"HTML <!-- syntax\"\n---\n- [ ] Add export settings to the CLI\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(texts(items), ["Add export settings to the CLI"]);
        // A `%%` in a fence's info string does not outlive the fence.
        let body = "```mermaid %% label\ngraph TD\n```\nIdea: Add export settings\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(texts(items), ["Idea: Add export settings"]);
        // A comment left open does not run into the task as its continuation.
        let body = "- [ ] Write the specification <!-- hidden\nprivate continuation\n-->\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(texts(items), ["Write the specification"]);
        // Plain text (Apple Notes) has no comments.
        let body = "- [ ] Explain the <!-- opener in the guide\n- [ ] Add a 50%% discount banner\n";
        let items = plain_lines_with_ideas(body, "Apple Notes", "n", Local::now(), None);
        assert_eq!(
            texts(items),
            [
                "Explain the <!-- opener in the guide",
                "Add a 50%% discount banner"
            ]
        );
    }

    #[test]
    fn logseq_task_markers_are_open_and_closed_tasks() {
        let body = "- TODO Build a tool that renames screenshots by content\n- LATER Write a post about the night runner\n- NOW Record the demo video\n\t- DOING Port the parser to Rust\n- WAITING Hear back about the API access\n- DONE Ship the old landing page redesign\n- CANCELED Rewrite everything in Go\n- TODO: plain marker line stays an idea line\n- Todo list for the trip, written as prose\n- TODOS are not a marker here at all\n";
        let items = lines_with_ideas(
            body,
            "markdown",
            "journals/2026_12_13.md",
            Local::now(),
            None,
        );
        let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Build a tool that renames screenshots by content",
                "Write a post about the night runner",
                "Record the demo video",
                "Port the parser to Rust",
                "Hear back about the API access",
                "- TODO: plain marker line stays an idea line",
            ]
        );
        assert_eq!(items[0].weight, 3.0);
        // Under an idea heading, a short task is listed as the line it was.
        let items = lines_with_ideas(
            "# TODO\n- TODO Fix bug\n",
            "markdown",
            "n.md",
            Local::now(),
            None,
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "(under \"TODO\") - TODO Fix bug");
    }

    #[test]
    fn tag_lines_keep_the_heading_they_sit_under() {
        let body = "## Ideas\n#work\n- a weekly digest of finished tasks by email\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].text,
            "(under \"Ideas\") - a weekly digest of finished tasks by email"
        );

        // A tag right under an idea is not a heading, so it stays with that idea.
        let body = "## Ideas\n- a browser extension that shows tokens left\n#project/sleepytoken\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(items.len(), 1);
        assert!(items[0].text.ends_with("tokens left #project/sleepytoken"));

        assert_eq!(heading_text("## Ideas"), Some("Ideas"));
        assert_eq!(heading_text("#"), Some(""));
        assert_eq!(heading_text("#work"), None);
        assert_eq!(heading_text("####### seven marks"), None);
    }

    #[test]
    fn setext_headings_set_the_heading() {
        for underline in ["=====", "-----"] {
            let body = format!(
                "Ideas\n{underline}\n\n- Add a weekly digest of finished tasks\n- Build a tiny menu bar token meter\n"
            );
            let items = lines_with_ideas(&body, "markdown", "notes.md", Local::now(), None);
            assert_eq!(items.len(), 2, "{underline}");
            assert_eq!(
                items[0].text,
                "(under \"Ideas\") - Add a weekly digest of finished tasks"
            );
            assert_eq!(items[1].location, "notes.md:5");
        }

        let body = "## Ideas\n\n---\n\n- Add a weekly digest of finished tasks\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(items.len(), 1);
        assert!(items[0].text.starts_with("(under \"Ideas\")"));

        let body = "---\ntags: plans\n---\n- Add a weekly digest of finished tasks\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert!(items.is_empty());

        // A `next:` key is front matter, not a `Next:` idea, and the closing `---` is skipped too (#167).
        let body = "---\ndate: 2026-12-12\nprevious: \"[[2026-12-11]]\"\nnext: \"[[2026-12-13]]\"\n---\nQuiet day, mostly reviews.\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert!(items.is_empty());

        let body = "---\ndate: 2026-12-12\nnext: \"[[2026-12-13]]\"\n---\n- [ ] Add a weekly digest of finished tasks\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Add a weekly digest of finished tasks");
    }

    #[test]
    fn fenced_examples_do_not_become_ideas_or_extend_the_previous_one() {
        let cases = [
            "~~~~markdown\nIdea: example inside the tilde block\n```\nIdea: still in the tilde block\n~~~\nIdea: a short fence does not close the block\n~~~~ example\nIdea: a closing fence cannot have a language\n~~~~~",
            "````markdown\nIdea: example inside the backtick block\n```\nIdea: still in the backtick block\n````",
            "> ```markdown\n> - [ ] Example inside a quoted block\n> ```",
            "```markdown\n> ```\nIdea: still in the outer block\n```",
            "> ~~~\n> Idea: the fence ends with the quote",
        ];
        for fence in cases {
            let body = format!("Idea: Add export settings\n{fence}\nIdea: Add a print layout");
            let items = lines_with_ideas(&body, "markdown", "notes.md", Local::now(), None);
            let texts: Vec<_> = items.iter().map(|item| item.text.as_str()).collect();
            assert_eq!(
                texts,
                ["Idea: Add export settings", "Idea: Add a print layout"]
            );
        }
    }

    #[test]
    fn inline_backticks_do_not_open_a_code_fence() {
        let body = "```inline code here```\nIdea: Add a font picker\n";
        let items = lines_with_ideas(body, "markdown", "notes.md", Local::now(), None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].text, "Idea: Add a font picker");
    }
}
