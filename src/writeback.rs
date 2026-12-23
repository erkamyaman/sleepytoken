//! Hakt erledigte Ideen in ihren Quelldateien ab: aus `- [ ]` wird `- [x]`.
//!
//! sleepytoken merkt sich Erledigtes in `~/.sleepytoken/history.json`, die Quelldatei
//! (z.B. `~/notes/IDEAS.md`) behielt ihre offene Checkbox. Dieser Abgleich setzt den
//! Haken an der Zeile, aus der der Task stammt: `Task::from` traegt die `pfad:zeile`-Orte
//! der Kandidaten, aus denen der Picker den Task gebaut hat.
//!
//! Bewusst kein Wort-Vergleich als Zuordnung: "Write tests for the parser" und "Write
//! tests for the exporter" teilen zwei Woerter — ein solcher Treffer waere geraten.
//! Getickt wird nur die Zeile, die die Location nennt, und nur wenn sie noch eine offene
//! Checkbox ist und ihr Text noch zur Idee passt (Schutz gegen eine verschobene Zeile).
//!
//! Bekannter Rest: zwischen Lesen und Schreiben liegt ein Fenster, in dem ein Editor
//! speichern koennte; dessen Fassung wuerde ueberschrieben. Fuer einen naechtlichen Lauf
//! auf eigenen Notizen ist das ein akzeptiertes Risiko (kein Lock, den der Editor eh
//! nicht beachtet).

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::ideas;
use crate::sources::{after_list_marker, blockquote};
use crate::tasks::{Status, Task};

/// `location` ist `pfad:zeile` (siehe `sources/notes.rs`); die Zeile ist 1-basiert.
fn split_location(location: &str) -> Option<(PathBuf, usize)> {
    let (path, line) = location.rsplit_once(':')?;
    let n: usize = line.parse().ok()?;
    if path.is_empty() || n == 0 {
        return None;
    }
    Some((crate::util::expand(path), n))
}

/// Hat die Zeile eine offene Checkbox? Blockquote-Praefixe und Listenmarker werden so
/// gelesen wie der Miner sie liest (`blockquote`, `after_list_marker`) — also auch
/// `> - [ ]`, `1. [ ]` oder mehrere Leerzeichen/Tabs hinter dem Marker.
fn open_box(line: &str) -> bool {
    let (_, quoted) = blockquote(line.trim_start());
    let Some(rest) = after_list_marker(quoted) else {
        return false;
    };
    rest.strip_prefix("[ ]")
        .is_some_and(|r| r.is_empty() || r.starts_with([' ', '\t']))
}

/// Schreibt die vollstaendige Fassung neben die Datei und ersetzt die Quelle erst dann —
/// ein Fehler mittendrin laesst die Notiz also unberuehrt (kein Abschneiden vor dem
/// Schreiben). Ein Symlink wird aufgeloest, damit der Link stehen bleibt und sein Ziel
/// ersetzt wird; die Rechte der Quelle bleiben erhalten.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "note".into());
    let tmp = dir.join(format!(".{name}.sleepytoken-tmp-{}", std::process::id()));
    let perms = std::fs::metadata(&target).ok().map(|m| m.permissions());
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    if let Some(p) = perms {
        let _ = std::fs::set_permissions(&tmp, p);
    }
    if let Err(e) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Hakt die offenen Checkboxen erledigter Tasks in ihren Quelldateien ab.
/// Gibt die Zahl der gesetzten Haken zurueck (nur erfolgreich geschriebene zaehlen).
pub fn tick(tasks: &[Task]) -> usize {
    let done: Vec<&Task> = tasks
        .iter()
        .filter(|t| matches!(t.status, Status::Done))
        .collect();
    if done.is_empty() {
        return 0;
    }

    // Zeilennummern je Datei — aus den Quellorten der erledigten Tasks (nicht aus allen
    // geminten Orten): eine Zeile wird nur angefasst, wenn ihr Task sie benennt.
    let mut wanted: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
    for t in &done {
        for loc in &t.from {
            if let Some((path, line)) = split_location(loc) {
                wanted.entry(path).or_default().push(line);
            }
        }
    }
    if wanted.is_empty() {
        return 0;
    }

    // Wortmengen der erledigten Tasks: die Zeile an der Location muss noch zu einem von
    // ihnen passen, sonst wurde die Notiz umsortiert und die Zeilennummer zeigt woanders hin.
    let words: Vec<HashSet<String>> = done
        .iter()
        .map(|t| ideas::words(&format!("{} {} {}", t.title, t.brief, t.note)))
        .filter(|w| !w.is_empty())
        .collect();

    let mut total = 0;
    for (path, mut lines) in wanted {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if !text.contains("[ ]") {
            continue;
        }
        lines.sort_unstable();
        lines.dedup();

        let mut out = String::with_capacity(text.len());
        let mut changed_here = 0usize;
        for (i, line) in text.split_inclusive('\n').enumerate() {
            let n = i + 1;
            let hit = lines.binary_search(&n).is_ok()
                && open_box(line)
                && {
                    let lw = ideas::words(line);
                    words.iter().any(|w| w.intersection(&lw).count() >= 2)
                };
            if hit {
                out.push_str(&line.replacen("[ ]", "[x]", 1));
                changed_here += 1;
            } else {
                out.push_str(line);
            }
        }
        if changed_here == 0 {
            continue;
        }
        match write_atomic(&path, &out) {
            Ok(()) => total += changed_here,
            Err(e) => eprintln!("writeback: {} nicht geschrieben: {e}", path.display()),
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done_task(title: &str, brief: &str, from: &[String]) -> Task {
        Task {
            slug: "t".into(),
            title: title.into(),
            kind: "build".into(),
            why: String::new(),
            brief: brief.into(),
            repo: None,
            from: from.to_vec(),
            dir: PathBuf::new(),
            branch: None,
            status: Status::Done,
            agents: vec![],
            last_agent: None,
            runs: 1,
            failures: 0,
            note: String::new(),
            limited_by: vec![],
        }
    }

    #[test]
    fn open_box_variants() {
        assert!(open_box("- [ ] WinRaRust: 7-Zip\n"));
        assert!(open_box("* [ ] etwas\n"));
        assert!(open_box("1. [ ] etwas\n"));
        assert!(open_box("> - [ ] im Zitat\n"));
        assert!(open_box(">\t-   [ ] tab und weitere Leerzeichen\n"));
        assert!(!open_box("- [x] schon fertig\n"));
        assert!(!open_box("normaler Text\n"));
    }

    #[test]
    fn split_location_at_last_colon() {
        let (p, n) = split_location("~/notes/IDEAS.md:12").unwrap();
        assert!(p.ends_with("notes/IDEAS.md"), "{p:?}");
        assert_eq!(n, 12);
        assert!(split_location("Apple Reminders: Einkauf").is_none());
    }

    #[test]
    fn tick_marks_only_the_located_box() {
        let dir = std::env::temp_dir().join(format!("st-wb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("IDEAS.md");
        std::fs::write(&file,
            "# Ideen\n\n- [ ] WinRaRust: 7-Zip-Entpacken unterstuetzen (Format-Liste erweitern, Tests dazu)\n- [ ] SmallTV: Energie-Display um Gasverbrauch-Erkennung erweitern\n").unwrap();
        let t = done_task(
            "WinRaRust 7-Zip extraction",
            "Rust extraction module that supports 7z archives alongside common formats, format list extended, tests",
            &[format!("{}:3", file.display())],
        );
        assert_eq!(tick(&[t]), 1);
        let after = std::fs::read_to_string(&file).unwrap();
        assert!(after.contains("- [x] WinRaRust"), "{after}");
        assert!(after.contains("- [ ] SmallTV"), "{after}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tick_leaves_a_shifted_line_alone() {
        // Die Zeile an der Location gehoert inzwischen zu einer anderen Idee; der Task
        // teilt mit ihr nur Woerter ("write", "tests") — das darf nicht ticken.
        let dir = std::env::temp_dir().join(format!("st-wb-shift-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("IDEAS.md");
        std::fs::write(&file, "# Ideas\n- [ ] Fix the exporter bug\n- [ ] Something else entirely\n")
            .unwrap();
        let t = done_task(
            "Write tests for the parser",
            "Tests around the parser module",
            &[format!("{}:2", file.display())],
        );
        assert_eq!(tick(&[t]), 0);
        let after = std::fs::read_to_string(&file).unwrap();
        assert!(after.contains("- [ ] Fix the exporter bug"), "{after}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
