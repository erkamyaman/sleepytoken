//! `QUESTIONS.md`: the decisions an agent may not make on its own.
//!
//! The night runs unattended, so an agent decides what it can and writes the rest here. A
//! question marked `blocking` stops its task until the user answers, so the next night leaves
//! that task alone instead of guessing at it. `sleepytoken questions` lists them, `sleepytoken
//! answer` records one, and the run after that reads the answers as decisions it may not reopen.
//!
//! The file is written by an agent and edited by a person, so parsing is strict: a line the
//! reader cannot place is an error naming the line, never a question silently dropped.

use std::path::Path;

use crate::util;

/// The file's name in a task's state folder.
pub const FILE: &str = "QUESTIONS.md";

/// The most questions one run may leave: a queue nobody reads is the same as no queue.
pub const MAX_QUESTIONS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// `Q1`, `Q2`: what `sleepytoken answer` takes.
    pub id: String,
    /// The question itself, one line.
    pub text: String,
    /// Whether the task stops until this is answered.
    pub blocking: bool,
    /// What the agent knows that the question depends on.
    pub context: String,
    /// What the agent would do, and why, so a one-word answer is enough.
    pub recommendation: Option<String>,
    /// The user's decision, when there is one.
    pub answer: Option<String>,
}

impl Question {
    pub fn answered(&self) -> bool {
        self.answer.as_deref().is_some_and(|a| !a.trim().is_empty())
    }
}

/// The heading of the file, as `render` writes it.
const TITLE: &str = "# Questions for you";

/// Reads `path`, or an empty list when the task left no questions.
///
/// A `QUESTIONS.md` without the title this feature writes is somebody else's file, in a folder
/// a person pointed a task at, and it is left alone: only a file we recognise can stop a task.
pub fn read(path: &Path) -> Result<Vec<Question>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    // Only the title check skips the mark here: `parse` skips it itself, so reading and
    // answering take the same file the same way.
    if !without_bom(&text).lines().any(|line| line.trim() == TITLE) {
        return Ok(Vec::new());
    }
    parse(&text).map_err(|err| format!("{}: {err}", path.display()))
}

/// The text without the byte order mark some Windows tools put first, like PowerShell 5.1's
/// `Set-Content -Encoding UTF8`, so the title line still reads as the title.
fn without_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub fn parse(text: &str) -> Result<Vec<Question>, String> {
    let text = without_bom(text);
    let mut out: Vec<Question> = Vec::new();
    // The field a continuation line belongs to, and the question it belongs to.
    let mut field: Option<Field> = None;
    for (i, raw) in text.lines().enumerate() {
        let at = i + 1;
        let line = raw.trim_end();
        if let Some(rest) = line.strip_prefix("## ") {
            let (id, blocking, text) = heading(rest).map_err(|why| format!("line {at}: {why}"))?;
            if out.iter().any(|q| q.id == id) {
                return Err(format!("line {at}: {id} appears twice"));
            }
            out.push(Question {
                id,
                text,
                blocking,
                context: String::new(),
                recommendation: None,
                answer: None,
            });
            field = None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("# ") {
            let titled = line.starts_with("# ") && !line.starts_with("## ");
            if titled && rest.trim() != TITLE.trim_start_matches("# ") {
                return Err(format!(
                    "line {at}: a heading other than `{TITLE}`; questions go under `## ` headings"
                ));
            }
            field = None;
            continue;
        }
        let Some(current) = out.last_mut() else {
            if !line.trim().is_empty() {
                return Err(format!(
                    "line {at}: `{}` comes before any `## Q1 (blocking): ...` heading",
                    util::cut(line.trim(), 60)
                ));
            }
            continue;
        };
        match field_of(line) {
            Some(("context", value)) => {
                current.context = value.to_string();
                field = Some(Field::Context);
            }
            Some(("recommendation", value)) => {
                current.recommendation = Some(value.to_string());
                field = Some(Field::Recommendation);
            }
            Some(("answer", value)) => {
                let value = value.trim();
                current.answer = (!value.is_empty()).then(|| value.to_string());
                field = Some(Field::Answer);
            }
            _ => {
                let Some(which) = field else {
                    if !line.trim().is_empty() {
                        return Err(format!(
                            "line {at}: `{}` is not inside a `Context:`, `Recommendation:` or `Answer:` field",
                            util::cut(line.trim(), 60)
                        ));
                    }
                    continue;
                };
                match which {
                    Field::Context => {
                        current.context.push('\n');
                        current.context.push_str(line.trim_end());
                    }
                    Field::Recommendation => {
                        let value = current.recommendation.get_or_insert_default();
                        value.push('\n');
                        value.push_str(line.trim_end());
                    }
                    Field::Answer => {
                        let value = current.answer.get_or_insert_default();
                        value.push('\n');
                        value.push_str(line.trim_end());
                    }
                }
            }
        }
    }
    for q in &mut out {
        q.context = trim_blank_lines(&q.context);
        q.recommendation = q.recommendation.as_deref().map(trim_blank_lines);
        q.answer = q.answer.as_deref().map(trim_blank_lines);
    }
    Ok(out)
}

#[derive(Clone, Copy)]
enum Field {
    Context,
    Recommendation,
    Answer,
}

/// `Q1 (blocking): text` into its parts.
fn heading(rest: &str) -> Result<(String, bool, String), String> {
    let (head, text) = rest.split_once(':').ok_or_else(|| {
        format!("`## {rest}` has no `:` after the id, expected `## Q1 (blocking): the question`")
    })?;
    let head = head.trim();
    let (id, marker) = match head.split_once(' ') {
        Some((id, marker)) => (id, marker.trim()),
        None => (head, ""),
    };
    let shaped = id.strip_prefix('Q').is_some_and(|n| {
        !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) && !n.starts_with('0')
    });
    if !shaped {
        return Err(format!(
            "`## {rest}` does not start with an id like `Q1`, expected `## Q1 (blocking): the question`"
        ));
    }
    let blocking = match marker {
        "(blocking)" => true,
        "(not blocking)" => false,
        other => {
            return Err(format!(
                "`## {id} {other}: ...` needs `(blocking)` or `(not blocking)` after the id"
            ));
        }
    };
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("`## {id}` has no question after its `:`"));
    }
    Ok((id.to_string(), blocking, text.to_string()))
}

/// A `Context:`, `Recommendation:` or `Answer:` line, by its lowercased name.
fn field_of(line: &str) -> Option<(&'static str, &str)> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim().to_ascii_lowercase();
    let known = match name.as_str() {
        "context" => "context",
        "recommendation" => "recommendation",
        "answer" => "answer",
        _ => return None,
    };
    Some((known, value.trim_start()))
}

fn trim_blank_lines(text: &str) -> String {
    text.trim_matches('\n').trim_end().to_string()
}

/// The file as `parse` reads it, so an answer rewrites the file in one canonical shape.
pub fn render(questions: &[Question]) -> String {
    let mut out = format!("{TITLE}\n");
    for q in questions {
        let marker = if q.blocking {
            "(blocking)"
        } else {
            "(not blocking)"
        };
        out.push_str(&format!("\n## {} {marker}: {}\n", q.id, q.text));
        if !q.context.is_empty() {
            out.push_str(&format!("\nContext: {}\n", q.context));
        }
        if let Some(recommendation) = &q.recommendation {
            out.push_str(&format!("\nRecommendation: {recommendation}\n"));
        }
        out.push_str(&format!("\nAnswer:{}\n", answer_line(q)));
    }
    out
}

fn answer_line(q: &Question) -> String {
    match q.answer.as_deref().filter(|a| !a.trim().is_empty()) {
        Some(answer) => format!(" {}", answer.trim()),
        None => String::new(),
    }
}

/// The file with `id` answered, or why it could not be.
pub fn answer(text: &str, id: &str, answer: &str) -> Result<String, String> {
    let mut questions = parse(text)?;
    let answer = answer.split_whitespace().collect::<Vec<_>>().join(" ");
    if answer.is_empty() {
        return Err("an answer cannot be empty".into());
    }
    let Some(question) = questions.iter_mut().find(|q| q.id == id) else {
        let known: Vec<&str> = questions.iter().map(|q| q.id.as_str()).collect();
        return Err(if known.is_empty() {
            format!("no question {id}: this file has none")
        } else {
            format!("no question {id} (this file has {})", known.join(", "))
        });
    };
    question.answer = Some(answer);
    Ok(render(&questions))
}

/// The blocking question that stops a task, when there is one.
pub fn blocking_open(questions: &[Question]) -> Option<&Question> {
    questions.iter().find(|q| q.blocking && !q.answered())
}

/// What the next run is told about the questions: the answers are decisions, and the ones still
/// open are the agent's to decide (a blocking one never reaches a run).
pub fn prompt_section(questions: &[Question]) -> String {
    let answered: Vec<&Question> = questions.iter().filter(|q| q.answered()).collect();
    let open: Vec<&Question> = questions.iter().filter(|q| !q.answered()).collect();
    if answered.is_empty() && open.is_empty() {
        return String::new();
    }
    let mut out = String::from("\nThe user has read the questions you left in QUESTIONS.md.\n");
    if !answered.is_empty() {
        out.push_str(
            "\nThey answered these. Each answer is a decision: do not reopen it, and do not ask it again.\n",
        );
        for q in &answered {
            out.push_str(&format!(
                "- {} {} -> {}\n",
                q.id,
                q.text,
                q.answer.as_deref().unwrap_or("").trim()
            ));
        }
    }
    if !open.is_empty() {
        out.push_str(
            "\nThese are still open, so decide them yourself the way the rules say and write the decision in NOTES.md. Do not write them to QUESTIONS.md again.\n",
        );
        for q in &open {
            out.push_str(&format!("- {} {}\n", q.id, q.text));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE_TEXT: &str = "# Questions for you

## Q1 (blocking): Should the reset time be read in its own zone?

Context: The reset clock comes from the agent's own output, which names `UTC` or `PT`.
The rest of the CLI shows local time.

Recommendation: Read the zone the output names.

Answer:

## Q2 (not blocking): Should the report mention the reserved percent?

Context: Only agents that report usage have a reserve.

Answer: Leave it out, it already appears in the start line.
";

    #[test]
    fn questions_read_as_written() {
        let questions = parse(FILE_TEXT).unwrap();
        assert_eq!(questions.len(), 2);
        let first = &questions[0];
        assert_eq!(first.id, "Q1");
        assert!(first.blocking);
        assert_eq!(first.text, "Should the reset time be read in its own zone?");
        assert_eq!(
            first.context,
            "The reset clock comes from the agent's own output, which names `UTC` or `PT`.\nThe rest of the CLI shows local time."
        );
        assert_eq!(
            first.recommendation.as_deref(),
            Some("Read the zone the output names.")
        );
        assert!(!first.answered());
        assert!(blocking_open(&questions).is_some());
        let second = &questions[1];
        assert!(!second.blocking);
        assert!(second.answered());
        assert_eq!(
            second.answer.as_deref(),
            Some("Leave it out, it already appears in the start line.")
        );
    }

    #[test]
    fn a_file_that_starts_with_a_byte_order_mark_still_has_its_questions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, format!("\u{feff}{FILE_TEXT}")).unwrap();
        let questions = read(&path).unwrap();
        assert_eq!(questions, parse(FILE_TEXT).unwrap());
        assert!(blocking_open(&questions).is_some());
        let text = answer(&std::fs::read_to_string(&path).unwrap(), "Q1", "Yes").unwrap();
        assert_eq!(parse(&text).unwrap()[0].answer.as_deref(), Some("Yes"));
    }

    #[test]
    fn a_file_that_answering_rejects_is_not_read_either() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let raw = format!("\u{feff}\u{feff}\n{FILE_TEXT}");
        std::fs::write(&path, &raw).unwrap();
        assert!(read(&path).is_err());
        assert!(answer(&raw, "Q1", "Yes").is_err());
    }

    #[test]
    fn a_file_reads_back_as_it_was_written() {
        let questions = parse(FILE_TEXT).unwrap();
        let text = render(&questions);
        assert_eq!(parse(&text).unwrap(), questions);
        // An empty answer line stays empty rather than becoming a blank one.
        assert!(text.contains("\nAnswer:\n"), "{text}");
    }

    #[test]
    fn an_answer_is_one_line_and_keeps_the_rest_of_the_file() {
        let text = answer(FILE_TEXT, "Q1", "Read the zone\nit names").unwrap();
        let questions = parse(&text).unwrap();
        assert_eq!(
            questions[0].answer.as_deref(),
            Some("Read the zone it names")
        );
        assert_eq!(questions[1].answer, parse(FILE_TEXT).unwrap()[1].answer);
        assert!(blocking_open(&questions).is_none());
        assert!(answer(FILE_TEXT, "Q9", "x").unwrap_err().contains("Q1, Q2"));
        assert!(answer(FILE_TEXT, "Q1", "  ").unwrap_err().contains("empty"));
    }

    #[test]
    fn a_line_out_of_place_is_named_not_dropped() {
        let no_marker = parse("## Q1: is it?\n\nAnswer:\n").unwrap_err();
        assert!(no_marker.contains("(blocking)"), "{no_marker}");
        let bad_id = parse("## 1 (blocking): is it?\n\nAnswer:\n").unwrap_err();
        assert!(bad_id.contains("Q1"), "{bad_id}");
        let twice = parse("## Q1 (blocking): a?\n\n## Q1 (blocking): b?\n").unwrap_err();
        assert!(twice.contains("twice"), "{twice}");
        let stray = parse("Answer: yes\n").unwrap_err();
        assert!(stray.contains("line 1"), "{stray}");
        let outside =
            parse("## Q1 (blocking): a?\n\nLoose text with no field above it.\n").unwrap_err();
        assert!(outside.contains("Loose text"), "{outside}");
        // A line under a field is part of it, however many there are.
        let wrapped = parse("## Q1 (blocking): a?\n\nContext: one line\nand another\n").unwrap();
        assert_eq!(wrapped[0].context, "one line\nand another");
    }

    #[test]
    fn a_missing_file_is_no_questions() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(&dir.path().join(FILE)).unwrap().is_empty());
    }

    #[test]
    fn a_file_we_did_not_write_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        // A person's own questions file, in a folder they pointed a `continue` task at.
        std::fs::write(&path, "# My questions\n\n- Why is the sky blue?\n").unwrap();
        assert!(read(&path).unwrap().is_empty());
        // The file we write is read, and read strictly.
        std::fs::write(&path, "# Questions for you\n\n## Q1: is it?\n").unwrap();
        assert!(read(&path).is_err());
    }

    #[test]
    fn the_prompt_says_which_answers_are_decisions() {
        let questions = parse(FILE_TEXT).unwrap();
        let section = prompt_section(&questions);
        assert!(section.contains("do not reopen"), "{section}");
        assert!(section.contains("Q2"), "{section}");
        assert!(
            section.contains("Leave it out, it already appears in the start line."),
            "{section}"
        );
        assert!(section.contains("still open"), "{section}");
        assert_eq!(prompt_section(&[]), "");
    }
}
