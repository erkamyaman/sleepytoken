use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::NaiveTime;

use crate::agents::{self, UsageKind};
use crate::config::Config;
use crate::ui;
use crate::util;

#[derive(Debug, Clone)]
pub struct DetectedAgent {
    pub name: String,
    pub has_usage: bool,
}

#[derive(Debug, Clone)]
pub struct Probe {
    pub agents: Vec<DetectedAgent>,
}

#[derive(Debug, Clone)]
pub struct InitAnswers {
    pub wake: String,
    pub reserve_percent: Option<f64>,
    pub notify_url: Option<String>,
}

impl Default for InitAnswers {
    fn default() -> Self {
        Self {
            wake: "08:00".into(),
            reserve_percent: Some(20.0),
            notify_url: None,
        }
    }
}

pub fn probe_env() -> Probe {
    let agents = agents::all(&Config::default())
        .into_iter()
        .filter(|a| a.path.is_some())
        .map(|a| DetectedAgent {
            name: a.name,
            has_usage: a.usage != UsageKind::None,
        })
        .collect();
    Probe { agents }
}

fn toml_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| format!("\"{value}\""))
}

pub fn render_config(probe: &Probe, answers: &InitAnswers) -> String {
    let mut out = String::new();
    out.push_str(
        "# sleepytoken configuration — edit freely or run `sleepytoken config` to check.\n",
    );
    out.push_str(&format!("wake = {}\n", toml_string(&answers.wake)));
    out.push_str("max_tasks = 6\n");
    out.push_str("first_pick = 3\n");
    out.push_str("run_minutes = 90\n");
    out.push_str("retry_minutes = 45\n");
    if let Some(url) = answers
        .notify_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(&format!("notify_url = {}\n", toml_string(url)));
    } else {
        out.push_str("# notify_url = \"https://ntfy.sh/my-sleepytoken\"\n");
    }
    out.push_str("\n[sources]\n");
    out.push_str("# only = [\"markdown\", \"claude\", \"codex\"]\n");
    out.push_str("# skip = [\"apple-notes\", \"apple-reminders\"]\n");
    out.push_str("# markdown = [\"~/notes\"]\n");
    out.push_str("# repos = [\"~/code\"]\n");

    let usage_agents: Vec<&DetectedAgent> = probe.agents.iter().filter(|a| a.has_usage).collect();
    if let Some(reserve) = answers.reserve_percent.filter(|r| *r > 0.0) {
        if !usage_agents.is_empty() {
            for agent in usage_agents {
                out.push_str(&format!(
                    "\n[agents.{}]\nreserve_percent = {}\n",
                    agent.name, reserve
                ));
            }
        } else {
            out.push_str(&format!(
                "\n# [agents.codex]\n# reserve_percent = {reserve}\n"
            ));
        }
    } else {
        out.push_str("\n# [agents.codex]\n# reserve_percent = 20\n");
    }
    out
}

fn prompt_line(label: &str, default: &str) -> Result<String> {
    if default.is_empty() {
        print!("{label}: ");
    } else {
        print!("{label} [{default}]: ");
    }
    std::io::stdout().flush()?;
    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        Ok(default.to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

fn collect_answers() -> Result<InitAnswers> {
    let wake = prompt_line("Wake time (HH:MM)", "08:00")?;
    NaiveTime::parse_from_str(wake.trim(), "%H:%M")
        .with_context(|| format!("wake time {wake:?} is not HH:MM"))?;
    let reserve_raw = prompt_line("Morning budget reserve % (0 to disable)", "20")?;
    let reserve: f64 = reserve_raw
        .parse()
        .with_context(|| format!("reserve {reserve_raw:?} is not a number"))?;
    if !(0.0..=100.0).contains(&reserve) {
        bail!("reserve must be between 0 and 100");
    }
    let notify_raw = prompt_line("Optional notify_url (ntfy.sh / webhook)", "")?;
    let notify_url = (!notify_raw.trim().is_empty()).then_some(notify_raw);
    Ok(InitAnswers {
        wake,
        reserve_percent: (reserve > 0.0).then_some(reserve),
        notify_url,
    })
}

pub fn default_config_path(explicit: Option<&Path>) -> PathBuf {
    match explicit {
        Some(p) => p.to_path_buf(),
        None => util::state_dir().join("config.toml"),
    }
}

pub fn run_init(path: &Path, yes: bool, force: bool) -> Result<()> {
    if path.exists() && !force {
        bail!(
            "config already exists at {} (pass --force to overwrite)",
            util::tilde(path)
        );
    }
    let probe = probe_env();
    let answers = if !yes && std::io::stdin().is_terminal() {
        ui::banner(env!("CARGO_PKG_VERSION"));
        if probe.agents.is_empty() {
            ui::step("no coding agents found on PATH yet — generating defaults");
        } else {
            let names: Vec<&str> = probe.agents.iter().map(|a| a.name.as_str()).collect();
            ui::step(&format!("found agents: {}", names.join(", ")));
        }
        collect_answers()?
    } else {
        InitAnswers::default()
    };
    let rendered = render_config(&probe, &answers);
    let _: Config = toml::from_str(&rendered).context("generated config failed validation")?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, rendered)?;
    ui::ok(&format!("wrote {}", util::tilde(path)));
    Ok(())
}

pub fn run_show(cfg: &Config, explicit: Option<&Path>) {
    let path = default_config_path(explicit);
    ui::banner(env!("CARGO_PKG_VERSION"));
    let state = if path.is_file() {
        "loaded"
    } else {
        "not found (using defaults)"
    };
    println!(
        "  {} {} {}",
        ui::bold("config"),
        util::tilde(&path),
        ui::dim(&format!("· {state}"))
    );
    println!(
        "  {} {}",
        ui::bold("wake  "),
        cfg.wake.as_deref().unwrap_or("08:00")
    );
    println!("  {} {}", ui::bold("out   "), util::tilde(&cfg.out_dir()));
    println!(
        "  {} {} tasks (first pick {}) · {}m/run · {}m retry · save at {:.0}%",
        ui::bold("budget"),
        cfg.max_tasks.unwrap_or(6),
        cfg.first_pick.unwrap_or(3),
        cfg.run_minutes.unwrap_or(90),
        cfg.retry_minutes.unwrap_or(45),
        cfg.save_at_percent.unwrap_or(1.0),
    );
    if let Some(url) = &cfg.notify_url {
        println!("  {} {url}", ui::bold("notify"));
    }
    if let Some(only) = &cfg.sources.only {
        println!("  {} only: {}", ui::bold("source"), only.join(", "));
    } else if !cfg.sources.skip.is_empty() {
        println!(
            "  {} skip: {}",
            ui::bold("source"),
            cfg.sources.skip.join(", ")
        );
    }
    if !cfg.agents.is_empty() {
        println!();
        for (name, over) in &cfg.agents {
            let mut notes = Vec::new();
            if over.enabled == Some(false) {
                notes.push("disabled".to_string());
            }
            if let Some(r) = over.reserve_percent {
                notes.push(format!("reserve {r:.0}%"));
            }
            if over.command.is_some() {
                notes.push("custom command".to_string());
            }
            if !notes.is_empty() {
                println!(
                    "  {} {}",
                    ui::bold(&format!("{name:<8}")),
                    ui::dim(&notes.join(" · "))
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendered_config_parses_strictly_with_deny_unknown_fields() {
        let probe = Probe {
            agents: vec![
                DetectedAgent {
                    name: "codex".into(),
                    has_usage: true,
                },
                DetectedAgent {
                    name: "claude".into(),
                    has_usage: true,
                },
                DetectedAgent {
                    name: "gemini".into(),
                    has_usage: false,
                },
            ],
        };
        let answers = InitAnswers {
            wake: "07:30".into(),
            reserve_percent: Some(25.0),
            notify_url: Some("https://ntfy.sh/test-topic".into()),
        };
        let text = render_config(&probe, &answers);
        let cfg: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg.wake.as_deref(), Some("07:30"));
        assert_eq!(
            cfg.notify_url.as_deref(),
            Some("https://ntfy.sh/test-topic")
        );
        assert_eq!(cfg.agents["codex"].reserve_percent, Some(25.0));
        assert_eq!(cfg.agents["claude"].reserve_percent, Some(25.0));
        assert!(!cfg.agents.contains_key("gemini"));
    }

    #[test]
    fn run_init_refuses_overwrite_without_force_and_writes_with_yes() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("config.toml");
        run_init(&path, true, false).unwrap();
        assert!(path.is_file());
        let text = std::fs::read_to_string(&path).unwrap();
        let cfg: Config = toml::from_str(&text).unwrap();
        assert_eq!(cfg.wake.as_deref(), Some("08:00"));

        assert!(run_init(&path, true, false).is_err());
        run_init(&path, true, true).unwrap();
    }
}
