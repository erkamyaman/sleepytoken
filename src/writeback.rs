//! Hakt erledigte Ideen in ihren Quelldateien ab: aus `- [ ]` wird `- [x]`.
//!
//! sleepytoken merkt sich Erledigtes bisher nur in `~/.sleepytoken/history.json`.
//! Die Quelldatei (z.B. `~/notes/IDEAS.md`) behielt ihre offene Checkbox, und der
//! Miner las sie jeden Abend neu ein und warf sie jeden Abend wieder weg.
//! Dieser Abgleich setzt den Haken an der Stelle, die der Task beschreibt.

use std::collections::HashSet;
use std::path::PathBuf;

use crate::ideas;
use crate::tasks::{Status, Task};

/// Aus `location` (`~/notes/IDEAS.md:12`, siehe `sources/notes.rs`) den Dateipfad.
fn path_of(location: &str) -> Option<PathBuf> {
    let cut = location.rfind(':')?;
    let (path, line) = location.split_at(cut);
    let digits = line.strip_prefix(':')?;
    if !path.is_empty() && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        Some(crate::util::expand(path))
    } else {
        None
    }
}

/// Hat die Zeile eine offene Checkbox (`- [ ]`, `* [ ]`, `+ [ ]`, `1. [ ]`)?
fn open_box(line: &str) -> bool {
    let t = line.trim_start();
    let rest = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
        .unwrap_or_else(|| {
            // `1. [ ]` / `1) [ ]`
            let digits = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if digits > 0 {
                let after = &t[digits..];
                after
                    .strip_prefix(". ")
                    .or_else(|| after.strip_prefix(") "))
                    .unwrap_or("")
            } else {
                ""
            }
        });
    rest.starts_with("[ ]")
}

/// Hakt die offenen Checkboxen ab, deren Zeile zu einem erledigten Task passt.
/// Gibt die Zahl der gesetzten Haken zurueck.
pub fn tick(locations: &[String], tasks: &[Task]) -> usize {
    let done: Vec<HashSet<String>> = tasks
        .iter()
        .filter(|t| matches!(t.status, Status::Done))
        .map(|t| ideas::words(&format!("{} {}", t.title, t.brief)))
        .filter(|w| !w.is_empty())
        .collect();
    if done.is_empty() {
        return 0;
    }

    let mut files: Vec<PathBuf> = Vec::new();
    for loc in locations {
        if let Some(p) = path_of(loc) {
            if !files.contains(&p) {
                files.push(p);
            }
        }
    }

    let mut changed = 0;
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        if !text.contains("[ ]") {
            continue;
        }
        let mut out = String::with_capacity(text.len());
        let mut dirty = false;
        for line in text.split_inclusive('\n') {
            if open_box(line) {
                let lw = ideas::words(line);
                let mut best = 0usize;
                let mut tie = false;
                for d in &done {
                    let s = d.intersection(&lw).count();
                    if s > best {
                        best = s;
                        tie = false;
                    } else if s == best && s > 0 {
                        tie = true;
                    }
                }
                // Mindestens zwei gemeinsame Woerter und ein klarer Sieger: bei
                // Gleichstand (zwei Tasks passen gleich gut) lieber nicht raten.
                if best >= 2 && !tie {
                    out.push_str(&line.replacen("[ ]", "[x]", 1));
                    dirty = true;
                    changed += 1;
                    continue;
                }
            }
            out.push_str(line);
        }
        if dirty && std::fs::write(&file, out).is_err() {
            eprintln!("writeback: konnte {} nicht schreiben", file.display());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_box_variants() {
        assert!(open_box("- [ ] WinRaRust: 7-Zip\n"));
        assert!(open_box("* [ ] etwas\n"));
        assert!(open_box("1. [ ] etwas\n"));
        assert!(!open_box("- [x] schon fertig\n"));
        assert!(!open_box("normaler Text\n"));
    }

    #[test]
    fn path_of_split_at_last_colon() {
        let p = path_of("~/notes/IDEAS.md:12").unwrap();
        assert!(p.ends_with("notes/IDEAS.md"), "{p:?}");
        assert_eq!(path_of("Apple Reminders: Einkauf"), None);
    }
}

#[cfg(test)]
mod tick_tests {
    use super::*;
    use crate::tasks::Task;

    fn done_task(title: &str, brief: &str) -> Task {
        Task {
            slug: "t".into(), title: title.into(), kind: "build".into(), why: String::new(),
            brief: brief.into(), repo: None, from: vec![], dir: PathBuf::new(), branch: None,
            status: Status::Done, agents: vec![], last_agent: None, runs: 1, failures: 0,
            note: String::new(), limited_by: vec![],
        }
    }

    #[test]
    fn tick_marks_only_the_matching_box() {
        let dir = std::env::temp_dir().join(format!("st-wb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("IDEAS.md");
        std::fs::write(&file,
            "# Ideen\n\n- [ ] WinRaRust: 7-Zip-Entpacken unterstuetzen (Format-Liste erweitern, Tests dazu)\n- [ ] SmallTV: Energie-Display um Gasverbrauch-Erkennung erweitern\n").unwrap();
        let t = done_task("WinRaRust 7-Zip extraction",
            "Rust extraction module that supports 7z archives alongside common formats, format list extended, tests");
        let n = tick(&[format!("{}:3", file.display())], &[t]);
        assert_eq!(n, 1);
        let after = std::fs::read_to_string(&file).unwrap();
        assert!(after.contains("- [x] WinRaRust"), "{after}");
        assert!(after.contains("- [ ] SmallTV"), "{after}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
