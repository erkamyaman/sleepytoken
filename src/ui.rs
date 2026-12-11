use std::io::{IsTerminal, Write};
use std::sync::OnceLock;

/// Like `println!`, but a closed stdout (e.g. `sleepytoken replay | head`) exits
/// quietly instead of panicking.
macro_rules! safe_println {
    ($($arg:tt)*) => {{
        if let Err(e) = writeln!(std::io::stdout(), $($arg)*)
            && e.kind() == std::io::ErrorKind::BrokenPipe
        {
            std::process::exit(0);
        }
    }};
}
pub(crate) use safe_println;

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if std::env::var_os("NO_COLOR").is_some() {
            return false;
        }
        if std::env::var_os("CLICOLOR_FORCE").is_some_and(|v| v != "0") {
            return true;
        }
        std::io::stdout().is_terminal()
    })
}

fn paint(code: &str, text: &str) -> String {
    if enabled() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

pub fn shown(t: &str) -> String {
    if enabled() {
        return t.to_string();
    }
    let mut out = String::with_capacity(t.len());
    let mut chars = t.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn bold(t: &str) -> String {
    paint("1", t)
}
pub fn dim(t: &str) -> String {
    paint("2", t)
}
pub fn moon(t: &str) -> String {
    paint("1;38;5;141", t)
}
pub fn green(t: &str) -> String {
    paint("38;5;114", t)
}
pub fn amber(t: &str) -> String {
    paint("38;5;214", t)
}
pub fn red(t: &str) -> String {
    paint("38;5;203", t)
}
pub fn blue(t: &str) -> String {
    paint("38;5;75", t)
}

pub fn bar(left_percent: Option<f64>, width: usize) -> String {
    match left_percent {
        None => dim(&format!("{:<width$}", "?".to_string())),
        Some(left) => {
            let left = left.clamp(0.0, 100.0);
            let filled = ((left / 100.0) * width as f64).round() as usize;
            let body = "█".repeat(filled);
            let rest = "░".repeat(width - filled);
            let colored = if left >= 50.0 {
                green(&body)
            } else if left >= 15.0 {
                amber(&body)
            } else {
                red(&body)
            };
            format!("{colored}{}", dim(&rest))
        }
    }
}

pub fn banner(version: &str) {
    safe_println!("{} {}", moon("☾ sleepytoken"), dim(&format!("v{version}")));
}

pub fn step(text: &str) {
    safe_println!("{} {text}", blue("▸"));
}

pub fn ok(text: &str) {
    safe_println!("{} {text}", green("✓"));
}

/// Errors go to stderr, so `ideas --json > file` keeps the error out of the file. A closed
/// stderr exits quietly, as `safe_println!` does for stdout.
pub fn fail(text: &str) {
    if let Err(e) = writeln!(std::io::stderr(), "{} {text}", red("✗"))
        && e.kind() == std::io::ErrorKind::BrokenPipe
    {
        std::process::exit(1);
    }
}
