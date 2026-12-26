mod agents;
mod awake;
mod config;
mod events;
mod ideas;
mod init;
mod limits;
mod night;
mod post;
mod prompts;
mod questions;
mod report;
mod runner;
mod schedule;
mod serve;
mod sources;
mod stop;
mod tasks;
mod ui;
mod usage;
mod util;

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use chrono::Local;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "sleepytoken",
    version,
    about = "Spend the tokens you would waste. While you sleep, every coding agent you have works through the ideas in your own notes and sessions, until each usage limit runs out."
)]
struct Cli {
    #[arg(
        long,
        global = true,
        help = "Config file (default ~/.sleepytoken/config.toml)"
    )]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(
        about = "Start the night: mine your ideas, pick work, and run every agent until its budget is spent or you wake up"
    )]
    Run {
        #[arg(
            help = "Something specific to do first (optional). It never asks a question after this."
        )]
        prompt: Option<String>,
        #[arg(
            long,
            help = "Start time, HH:MM — wait (keeping the machine awake) before starting the night"
        )]
        at: Option<String>,
        #[arg(
            long,
            help = "Wake time, HH:MM (default 08:00 or `wake` in the config)"
        )]
        until: Option<String>,
        #[arg(
            long = "for",
            value_name = "DURATION",
            conflicts_with = "until",
            help = "Run for a while instead, like 6h, 90m or 1h30m"
        )]
        for_: Option<String>,
        #[arg(
            long,
            value_delimiter = ',',
            help = "Only these agents, like claude,codex"
        )]
        agents: Option<Vec<String>>,
        #[arg(long, help = "Most tasks to take on tonight (default 6)")]
        max_tasks: Option<usize>,
        #[arg(
            long,
            value_name = "MINUTES",
            help = "Max minutes per agent run (overrides run_minutes in config)"
        )]
        run_minutes: Option<u64>,
        #[arg(
            long,
            value_name = "PERCENT",
            value_parser = percent,
            help = "Keep this % of budget for morning on usage-tracked agents (0-100)"
        )]
        reserve: Option<f64>,
        #[arg(long, help = "Mine and rank ideas, show the plan, start no agent")]
        dry_run: bool,
        #[arg(long, help = "Where the night's folders go (default ~/sleepytoken)")]
        out: Option<PathBuf>,
        #[arg(
            long,
            requires = "prompt",
            value_name = "DIR",
            help = "Make the prompt a fix in this git repository, on a branch of its own"
        )]
        repo: Option<PathBuf>,
    },
    #[command(about = "Show the ideas mined from your sessions, notes and trackers, ranked")]
    Ideas {
        #[arg(long, default_value_t = 25, help = "Max number of ideas to show")]
        limit: usize,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(
        about = "Show every agent sleepytoken knows, whether it is installed, and how much budget it has left"
    )]
    Status {
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(
        about = "Queue something for tonight. It runs before the ideas sleepytoken finds itself"
    )]
    Pin {
        #[arg(required = true, help = "The task to queue for the next night")]
        text: Vec<String>,
        #[arg(
            long,
            value_name = "DIR",
            help = "Make it a fix in this git repository, on a branch of its own"
        )]
        repo: Option<PathBuf>,
    },
    #[command(
        about = "Show the questions this night's tasks left for you, and which ones wait on an answer"
    )]
    Questions {
        #[arg(
            help = "Task folder (like ~/sleepytoken/2026-12-08/fix-it); without it, every task of the latest night"
        )]
        task: Option<PathBuf>,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Answer a question a task left in QUESTIONS.md, so the next night can go on")]
    Answer {
        #[arg(help = "Task folder (like ~/sleepytoken/2026-12-08/fix-it)")]
        task: PathBuf,
        #[arg(help = "The question id, like Q1")]
        id: String,
        #[arg(required = true, help = "Your decision, in a sentence")]
        answer: Vec<String>,
    },
    #[command(about = "Show the comment a task drafted for its issue, and post it only with --yes")]
    Post {
        #[arg(help = "Task folder (like ~/sleepytoken/2026-12-08/fix-it)")]
        task: PathBuf,
        #[arg(
            long,
            value_name = "URL",
            help = "The issue to comment on, when the task does not name one"
        )]
        issue: Option<String>,
        #[arg(long, help = "Post it. Without this the comment is only shown")]
        yes: bool,
    },
    #[command(about = "Print the morning report of the latest night (or of a given folder)")]
    Report {
        #[arg(help = "Night folder (like ~/sleepytoken/2026-12-08); defaults to the latest night")]
        night: Option<PathBuf>,
        #[arg(long, help = "Print JSON")]
        json: bool,
    },
    #[command(about = "Play back a night's log in a few seconds (made for screen recordings)")]
    Replay {
        #[arg(help = "Night folder (like ~/sleepytoken/2026-12-08); defaults to the latest night")]
        night: Option<PathBuf>,
        #[arg(
            long,
            default_value_t = 20.0,
            help = "How long the whole night takes to play"
        )]
        seconds: f64,
    },
    #[command(
        about = "Open a local page, on 127.0.0.1 only, with your agents, tonight's run and the morning report"
    )]
    Serve {
        #[arg(
            long,
            default_value_t = serve::DEFAULT_PORT,
            help = "Port on 127.0.0.1 (0 picks a free one)"
        )]
        port: u16,
        #[arg(long, help = "Do not open the page in a browser")]
        no_open: bool,
    },
    #[command(about = "Create a starter ~/.sleepytoken/config.toml tailored to installed agents")]
    Init {
        #[arg(long, help = "Write defaults without interactive prompts")]
        yes: bool,
        #[arg(long, help = "Overwrite an existing config file")]
        force: bool,
    },
    #[command(about = "Validate and print the active configuration")]
    Config,
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = real_main(cli) {
        ui::fail(&format!("{e:#}"));
        std::process::exit(1);
    }
}

/// A bare folder name (no path separators, not `.` or `..` or a drive/root prefix),
/// like `2026-12-16` from `ls ~/sleepytoken`.
pub(crate) fn is_bare_night_name(path: &std::path::Path) -> bool {
    let mut components = path.components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    ) && !path.to_string_lossy().chars().any(std::path::is_separator)
}

pub(crate) fn latest_night(cfg: &config::Config, given: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(p) = given {
        if p.is_dir() {
            return Ok(p);
        }
        if is_bare_night_name(&p) {
            let candidate = cfg.out_dir().join(&p);
            if candidate.is_dir() {
                return Ok(candidate);
            }
        }
        bail!("no night folder at {}", p.display());
    }
    let out = cfg.out_dir();
    // Before the first night the out folder does not exist; that reads the same as an empty one.
    if !out.is_dir() {
        bail!("no night has run yet");
    }
    let mut nights: Vec<PathBuf> = std::fs::read_dir(&out)
        .with_context(|| format!("no nights in {}", out.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("events.jsonl").is_file())
        .collect();
    nights.sort_by_key(|p| util::mtime(&p.join("events.jsonl")));
    nights.pop().context("no night has run yet")
}

/// `--agents claude, codex` and `--agents claude,codex,` name the same two agents as
/// `--agents claude,codex`. A list with no name in it is kept, so it is reported as unknown.
fn agent_names(names: Vec<String>) -> Vec<String> {
    let trimmed: Vec<String> = names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .map(String::from)
        .collect();
    if trimmed.is_empty() { names } else { trimmed }
}

/// A percent, written `20` or `20%`: the flag is named in percent, so the sign is fine.
fn percent(raw: &str) -> std::result::Result<f64, String> {
    let number = raw
        .trim()
        .strip_suffix('%')
        .unwrap_or(raw.trim())
        .trim_end();
    number
        .parse()
        .map_err(|_| format!("{raw:?} is not a percent, like 20 or 20%"))
}

/// A task folder without the separator tab completion adds. A root stays whole: `/`, and a drive root on Windows.
fn trim_folder(folder: &str) -> String {
    let trimmed = folder.trim_end_matches(std::path::is_separator);
    if trimmed.is_empty() {
        folder.to_string()
    } else if cfg!(windows) && trimmed.ends_with(':') {
        format!("{trimmed}{}", std::path::MAIN_SEPARATOR)
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PinKey {
    Continue(String),
    Text(String),
}

/// A pin as it is compared for "already pinned": a `continue` folder is trimmed, so a line an earlier build
/// queued with a trailing separator still matches the same folder pinned now, and plain text is compared
/// lowercased with runs of whitespace collapsed to a single space. The two kinds stay distinct so a
/// capitalized plain-text pin like `Continue /path` never collides with a real `continue /path` folder pin.
/// On Windows a folder is compared with `/` between its parts, so `~/nights\task`, as reports wrote it
/// before, matches `~/nights/task`, as they write it now.
fn same_pin_text(line: &str) -> PinKey {
    match line.strip_prefix("continue ") {
        Some(folder) => {
            let folder = trim_folder(folder.trim());
            PinKey::Continue(if cfg!(windows) {
                folder.replace('\\', "/")
            } else {
                folder
            })
        }
        None => PinKey::Text(
            line.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase(),
        ),
    }
}

fn pin_text(text: Vec<String>) -> Result<String> {
    let text = text.join(" ");
    if text.trim().is_empty() {
        bail!("nothing to pin");
    }
    if let Some(folder) = text.trim().strip_prefix("continue ") {
        // Tab completion adds a trailing `/`: the same folder must pin once.
        let folder = trim_folder(folder.trim());
        let folder = folder.as_str();
        let dir = util::expand(folder);
        if tasks::find_task_md(&dir).is_none() {
            bail!(
                "no task to continue at {} (it has no TASK.md)",
                dir.display()
            );
        }
        if dir.is_relative() {
            let dir = std::env::current_dir()?.join(dir);
            let folder = dir.to_str().context("task path is not valid UTF-8")?;
            if folder.contains(['\n', '\r']) {
                bail!("task path contains a line break");
            }
            return Ok(format!("continue {folder}"));
        }
        return Ok(format!("continue {folder}"));
    }
    Ok(text)
}

/// `--repo`: the task written as the queue and the night read it, a fix in that repository.
pub(crate) fn tag_repo(repo: Option<PathBuf>, text: String) -> Result<String> {
    let Some(repo) = repo else {
        return Ok(text);
    };
    if text.trim_start().starts_with("continue ") {
        bail!("--repo does not go with `continue`: that task already has its repository");
    }
    let dir = util::absolute(util::expand(&repo.to_string_lossy()));
    if !dir.join(".git").exists() {
        bail!("{} is not a git repository", dir.display());
    }
    // Tab completion adds a trailing separator: the same repository must pin once.
    let folder = trim_folder(dir.to_str().context("repository path is not valid UTF-8")?);
    if folder.contains(['\n', '\r', ']']) {
        bail!("repository path contains a line break or `]`");
    }
    Ok(tasks::with_repo(&folder, &text))
}

fn real_main(cli: Cli) -> Result<()> {
    if let Cmd::Init { yes, force } = cli.command {
        let path = init::default_config_path(cli.config.as_deref());
        return init::run_init(&path, yes, force);
    }
    let cfg = config::Config::load(cli.config.as_deref())?;
    match cli.command {
        Cmd::Init { .. } => unreachable!(),
        Cmd::Config => init::run_show(&cfg, cli.config.as_deref()),
        Cmd::Run {
            prompt,
            at,
            until,
            for_,
            agents,
            max_tasks,
            run_minutes,
            reserve,
            dry_run,
            out,
            repo,
        } => {
            let prompt = prompt.map(|p| tag_repo(repo, p)).transpose()?;
            if !dry_run {
                ui::keep_going_when_stdout_closes();
            }
            if let Some(r) = reserve
                && !(0.0..=100.0).contains(&r)
            {
                bail!("--reserve must be between 0 and 100");
            }
            cfg.check_days()?;
            cfg.check_first_pick()?;
            cfg.check_out()?;
            if run_minutes.is_none() && cfg.run_minutes == Some(0) {
                bail!("run_minutes in config must be at least 1");
            }
            cfg.check_retry_minutes()?;
            cfg.check_reserves()?;
            cfg.check_stops()?;
            cfg.check_agents()?;
            let now = Local::now();
            let until_eff = until.or_else(|| cfg.wake.clone());
            let sched = schedule::Schedule::resolve(
                at.as_deref(),
                for_.as_deref(),
                until_eff.as_deref(),
                run_minutes.or(cfg.run_minutes).unwrap_or(90),
                cfg.retry_minutes.unwrap_or(45),
                now,
            )?;
            let opts = night::Options {
                prompt,
                schedule: sched,
                only_agents: agents.map(agent_names),
                reserve_override: reserve,
                dry_run,
                // Relative to where the night starts, so the report still points at the folder
                // when it is read from another one.
                out: util::absolute(
                    out.map(|p| util::expand(&p.to_string_lossy()))
                        .unwrap_or_else(|| cfg.out_dir()),
                ),
                max_tasks: max_tasks.or(cfg.max_tasks).unwrap_or(6),
                first_pick: cfg.first_pick.unwrap_or(3),
                picker: cfg.picker.clone(),
                save_at: cfg.save_at_percent.unwrap_or(1.0),
                handoff: cfg.handoff,
            };
            night::run(&cfg, opts)
        }
        Cmd::Ideas { limit, json } => {
            // With 0 every source is read and no idea is shown, without a word why.
            if limit == 0 {
                bail!("--limit must be at least 1");
            }
            let (ranked, reports) = mine_ranked(&cfg, limit)?;
            if json {
                ui::safe_println!("{}", serde_json::to_string_pretty(&ranked)?);
                return Ok(());
            }
            ui::banner(env!("CARGO_PKG_VERSION"));
            for r in &reports {
                ui::safe_println!(
                    "  {} {:>5} {}",
                    ui::bold(&format!("{:<18}", r.name)),
                    r.items,
                    ui::dim(&r.note)
                );
            }
            ui::safe_println!();
            for c in &ranked {
                ui::safe_println!(
                    "{} {}\n    {}",
                    ui::moon(&format!("{:>2}.", c.id)),
                    util::cut(&c.text, 110),
                    ui::dim(&format!(
                        "{} · ×{} · last {}{}",
                        c.sources.join(", "),
                        c.mentions,
                        c.last_seen,
                        c.repo
                            .as_ref()
                            .map(|r| format!(" · {}", util::tilde(r)))
                            .unwrap_or_default()
                    ))
                );
            }
            Ok(())
        }
        Cmd::Serve { port, no_open } => serve::run(cfg, port, !no_open),
        Cmd::Status { json } => {
            if json {
                ui::safe_println!("{}", serde_json::to_string_pretty(&status_json(&cfg))?);
                return Ok(());
            }
            let rejected = agents::account_problems(&cfg, |k| std::env::var(k).ok());
            let listed = |a: &agents::Agent| !rejected.iter().any(|(n, _)| *n == a.name);
            ui::banner(env!("CARGO_PKG_VERSION"));
            // An account the config names wrongly is left out of the list below: say why.
            for (name, msg) in &rejected {
                ui::safe_println!("  {} {}", ui::bold(&format!("{name:<8}")), ui::amber(msg));
            }
            for agent in agents::with_disabled(&cfg)
                .into_iter()
                .filter(|a| listed(a))
            {
                if agents::is_disabled(&cfg, &agent.name) {
                    ui::safe_println!(
                        "  {} {}",
                        ui::dim(&format!("{:<8}", agent.name)),
                        ui::dim("disabled in the config")
                    );
                    continue;
                }
                if agent.path.is_none() {
                    ui::safe_println!(
                        "  {} {}",
                        ui::dim(&format!("{:<8}", agent.name)),
                        ui::dim("not installed")
                    );
                    continue;
                }
                ui::safe_print!("  {} ", ui::bold(&format!("{:<8}", agent.name)));
                let _ = std::io::stdout().flush();
                let usage = usage::read(&agent);
                ui::safe_println!("{}", night::usage_line(&agent, &usage));
            }
            let queued = std::fs::read_to_string(night::queue_path()).unwrap_or_default();
            let n = tasks::queue_items(&queued).len();
            let remembered = tasks::load_history().len();
            if n > 0 || remembered > 0 {
                let mut parts = Vec::new();
                if n > 0 {
                    parts.push(format!("{n} pinned for tonight"));
                }
                if remembered > 0 {
                    parts.push(format!("{remembered} finished ideas remembered"));
                }
                ui::safe_println!("\n{} {}", ui::moon("☾"), parts.join(" · "));
            }
            Ok(())
        }
        Cmd::Pin { text, repo } => {
            let text = tag_repo(repo, pin_text(text)?)?;
            match pin_queued(&text)? {
                PinOutcome::Added(line) => ui::ok(&format!("pinned for tonight: {line}")),
                PinOutcome::Already(line) => {
                    ui::ok(&format!("already pinned for tonight: {line}"));
                }
            }
            Ok(())
        }
        Cmd::Questions { task, json } => {
            let dirs = match task {
                Some(folder) => vec![util::expand(&folder.to_string_lossy())],
                None => night_task_dirs(&cfg)?,
            };
            if json {
                let listed: Vec<serde_json::Value> = dirs
                    .iter()
                    .map(|dir| {
                        let (list, error) = match questions_of(dir) {
                            Ok(list) => (list, serde_json::Value::Null),
                            Err(err) => (Vec::new(), serde_json::Value::String(err)),
                        };
                        serde_json::json!({
                            "task": dir.display().to_string(),
                            "error": error,
                            "questions": list.iter().map(|q| serde_json::json!({
                                "id": q.id,
                                "text": q.text,
                                "blocking": q.blocking,
                                "answered": q.answered(),
                                "context": q.context,
                                "recommendation": q.recommendation,
                                "answer": q.answer,
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                ui::safe_println!("{}", serde_json::to_string_pretty(&listed)?);
                return Ok(());
            }
            let mut shown = 0;
            for dir in &dirs {
                let list = match questions_of(dir) {
                    Ok(list) if list.is_empty() => continue,
                    Ok(list) => list,
                    Err(err) => {
                        ui::fail(&err);
                        continue;
                    }
                };
                shown += 1;
                ui::safe_println!("\n{} {}", ui::moon("☾"), ui::bold(&util::tilde(dir)));
                for q in &list {
                    let state = match (q.blocking, q.answered()) {
                        (true, false) => ui::amber("blocking · unanswered"),
                        (false, false) => ui::dim("open"),
                        (true, true) => ui::green("blocking · answered"),
                        (false, true) => ui::green("answered"),
                    };
                    ui::safe_println!("  {} {}  {}", ui::bold(&q.id), state, q.text);
                    if let Some(answer) = &q.answer {
                        ui::safe_println!("      {}", ui::dim(&format!("→ {answer}")));
                    } else {
                        ui::safe_println!(
                            "      {}",
                            ui::dim(&format!(
                                "answer: sleepytoken answer {} {} \"...\"",
                                util::tilde(dir),
                                q.id
                            ))
                        );
                    }
                }
            }
            if shown == 0 {
                ui::step(
                    "no task left a question (a run writes them when the config has `[handoff] questions = true`)",
                );
            }
            Ok(())
        }
        Cmd::Answer { task, id, answer } => {
            let dir = util::expand(&task.to_string_lossy());
            let state = tasks::state_dir_at(&dir).with_context(|| {
                format!(
                    "{} has no TASK.md, so it is not a task folder",
                    util::tilde(&dir)
                )
            })?;
            let path = state.join(questions::FILE);
            let text = std::fs::read_to_string(&path).with_context(|| {
                format!(
                    "no {} in {}: this task left no questions",
                    questions::FILE,
                    util::tilde(&state)
                )
            })?;
            let rewritten = questions::answer(&text, &id, &answer.join(" ")).map_err(|err| {
                anyhow::anyhow!("answering {id} in {}: {err}", util::tilde(&path))
            })?;
            std::fs::write(&path, rewritten)
                .with_context(|| format!("writing {}", util::tilde(&path)))?;
            ui::ok(&format!("answered {id} in {}", util::tilde(&path)));
            let list = questions::read(&path).unwrap_or_default();
            match questions::blocking_open(&list) {
                Some(next) => ui::step(&format!(
                    "{} is still blocking, so the task waits until you answer it",
                    next.id
                )),
                None => ui::step("nothing else is blocking: the next night carries this task on"),
            }
            Ok(())
        }
        Cmd::Post { task, issue, yes } => {
            let dir = util::expand(&task.to_string_lossy());
            let state = tasks::state_dir_at(&dir).with_context(|| {
                format!(
                    "{} has no TASK.md, so it is not a task folder",
                    util::tilde(&dir)
                )
            })?;
            let asked = match &issue {
                Some(url) => Some(post::parse_issue(url).with_context(|| {
                    format!("--issue {url} is not a GitHub issue or pull request URL")
                })?),
                None => None,
            };
            let draft = post::Draft::read(&state, asked)?;
            let Some(url) = draft.url.clone() else {
                bail!(
                    "{} does not name an issue: pass --issue https://github.com/owner/repo/issues/12",
                    util::tilde(&draft.path)
                );
            };
            ui::step(&format!("the comment for {url}:"));
            ui::safe_println!();
            ui::safe_print!("{}\n", draft.body.trim_end());
            ui::safe_println!();
            if draft.hidden > 0 {
                ui::step(&format!(
                    "{} hidden, so the text above is what would be posted",
                    report::count(draft.hidden, "value", "values")
                ));
            }
            if !yes {
                ui::step("nothing was posted: run it again with --yes to post this");
                return Ok(());
            }
            if std::env::var_os("SLEEPYTOKEN").is_some() {
                bail!("a run cannot post: a comment is posted by a person");
            }
            let marker = night::running_marker();
            if marker.is_file() {
                bail!(
                    "a night is running ({}): a comment is posted by a person, not during a run. Try again when the night ends, or delete that file if no night is running",
                    util::tilde(&marker)
                );
            }
            let printed = post::publish(&url, &draft.body)?;
            ui::ok(&format!(
                "posted{}",
                if printed.is_empty() {
                    String::new()
                } else {
                    format!(": {printed}")
                }
            ));
            Ok(())
        }
        Cmd::Report { night, json } => {
            let dir = latest_night(&cfg, night)?;
            let report = dir.join("REPORT.md");
            if !report.is_file() {
                bail!(
                    "{} has no REPORT.md yet (the night may still be running)",
                    dir.display()
                );
            }
            let text = std::fs::read_to_string(report)?;
            if json {
                ui::safe_println!(
                    "{}",
                    serde_json::to_string_pretty(&report_json(&dir, &text))?
                );
            } else {
                ui::safe_print!("{text}");
            }
            Ok(())
        }
        Cmd::Replay { night, seconds } => {
            let dir = latest_night(&cfg, night)?;
            let list = events::read(&dir.join("events.jsonl"));
            if list.is_empty() {
                bail!("{} has no events", dir.display());
            }
            let span = (list.last().map(|e| e.t).unwrap_or_else(Local::now) - list[0].t)
                .num_milliseconds()
                .max(1) as f64;
            for (i, e) in list.iter().enumerate() {
                if i > 0 {
                    let gap = (e.t - list[i - 1].t).num_milliseconds().max(0) as f64;
                    let ms = (gap / span * seconds * 1000.0).clamp(90.0, 1600.0);
                    std::thread::sleep(Duration::from_millis(ms as u64));
                }
                events::show(e);
                drop(std::io::stdout().flush());
            }
            Ok(())
        }
    }
}

/// What a pin did to the queue: the line it queued, and whether it was already there.
pub(crate) enum PinOutcome {
    Added(String),
    Already(String),
}

/// Queues a line for tonight unless the same thing is already pinned, so a pin never runs twice.
/// `text` is a queue line as `pin` writes it, `[repo <folder>] <task>` or plain text.
pub(crate) fn pin_queued(text: &str) -> Result<PinOutcome> {
    let path = night::queue_path();
    let line = text.replace('\n', " ");
    let queued = std::fs::read_to_string(&path).unwrap_or_default();
    let wanted = same_pin_text(line.trim());
    if tasks::queue_items(&queued)
        .iter()
        .any(|item| same_pin_text(item) == wanted)
    {
        return Ok(PinOutcome::Already(line.trim().to_string()));
    }
    let dir = path
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(util::state_dir);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("writing {}", path.display()))?;
    writeln!(f, "- {line}").with_context(|| format!("writing {}", path.display()))?;
    Ok(PinOutcome::Added(line.trim().to_string()))
}

/// A pin from the page: the same checks the `pin` command makes, so `continue <folder>` and
/// `--repo` behave the same whether a person typed them or clicked.
pub(crate) fn pin_from_page(text: &str, repo: Option<&str>) -> Result<PinOutcome> {
    let repo = match repo.map(str::trim).filter(|r| !r.is_empty()) {
        None => None,
        Some(folder) => {
            let dir = util::expand(folder);
            // The page has no shell to have been run from: a relative folder would resolve
            // against whatever folder `serve` was started in.
            if !dir.is_absolute() {
                bail!(
                    "{folder} is not an absolute folder, and the page has no working folder to read it from"
                );
            }
            Some(dir)
        }
    };
    pin_queued(&tag_repo(repo, pin_text(vec![text.to_string()])?)?)
}

/// Every agent's status and the queue as JSON, for `status --json`, and for the page.
pub(crate) fn status_json(cfg: &config::Config) -> serde_json::Value {
    let rejected = agents::account_problems(cfg, |k| std::env::var(k).ok());
    let listed = |a: &agents::Agent| !rejected.iter().any(|(n, _)| *n == a.name);
    let agents: Vec<serde_json::Value> = agents::with_disabled(cfg)
        .iter()
        .filter(|a| listed(a))
        .map(|agent| {
            let enabled = !agents::is_disabled(cfg, &agent.name);
            let usage = agent
                .path
                .as_ref()
                .filter(|_| enabled)
                .map(|_| usage::read(agent));
            agent_status_json(&agent.name, agent.path.is_some(), enabled, usage.as_ref())
        })
        .collect();
    let queued = std::fs::read_to_string(night::queue_path()).unwrap_or_default();
    serde_json::json!({
        "agents": agents,
        "pinned": tasks::queue_items(&queued).len(),
        "remembered": tasks::load_history().len(),
    })
}

/// The ideas mined from every source, ranked, and what each source found. The page and `ideas`
/// read them the same way, so what it shows is what the command prints.
pub(crate) fn mine_ranked(
    cfg: &config::Config,
    limit: usize,
) -> Result<(Vec<ideas::Candidate>, Vec<sources::SourceReport>)> {
    cfg.check_days()?;
    cfg.check_out()?;
    let every = agents::all(cfg);
    let (items, reports) = sources::collect(cfg, &every);
    let done_texts: Vec<String> = tasks::load_history()
        .into_iter()
        .flat_map(|h| {
            let mut v = vec![h.title];
            if !h.brief.is_empty() {
                v.push(h.brief);
            }
            v
        })
        .collect();
    Ok((ideas::rank(items, limit, &done_texts), reports))
}

/// One agent's status as JSON, for `status --json` (scripts and UIs).
fn agent_status_json(
    name: &str,
    installed: bool,
    enabled: bool,
    usage: Option<&usage::Usage>,
) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "installed": installed,
        "enabled": enabled,
        "left_percent": usage.and_then(|u| u.left_percent),
        "weekly_left_percent": usage.and_then(|u| u.weekly_left_percent),
        "resets_at": usage.and_then(|u| u.resets_at).map(|t| t.to_rfc3339()),
        "blocked_until": usage.and_then(|u| u.blocked_until).map(|t| t.to_rfc3339()),
        "note": usage.and_then(|u| u.note.clone()),
    })
}

/// The questions a task folder left, read from the state folder that holds its `TASK.md`.
fn questions_of(dir: &std::path::Path) -> std::result::Result<Vec<questions::Question>, String> {
    let state = tasks::state_dir_at(dir).ok_or_else(|| {
        format!(
            "{} has no TASK.md, so it is not a task folder",
            util::tilde(dir)
        )
    })?;
    questions::read(&state.join(questions::FILE))
}

/// The task folders of the latest night, which is where a finished run leaves its questions.
fn night_task_dirs(cfg: &config::Config) -> Result<Vec<PathBuf>> {
    let night = latest_night(cfg, None)?;
    let text = std::fs::read_to_string(night.join("tasks.json")).unwrap_or_default();
    let list: Vec<tasks::Task> = serde_json::from_str(&text).unwrap_or_default();
    Ok(list.into_iter().map(|t| t.dir).collect())
}

/// The morning report as JSON, for `report --json`.
pub(crate) fn report_json(night: &std::path::Path, report: &str) -> serde_json::Value {
    serde_json::json!({
        "night": night.display().to_string(),
        "report": report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn assert_help(cmd: &clap::Command, path: &str) {
        for arg in cmd.get_arguments() {
            let id = arg.get_id().as_str();
            if id == "help" || id == "version" {
                continue;
            }
            assert!(
                arg.get_help().is_some(),
                "argument `{id}` in `{path}` is missing help text"
            );
        }
        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            if name == "help" {
                continue;
            }
            let next = if path.is_empty() {
                name.to_string()
            } else {
                format!("{path} {name}")
            };
            assert_help(sub, &next);
        }
    }

    #[test]
    fn status_and_report_json_have_stable_shapes() {
        let usage = usage::Usage {
            left_percent: Some(42.0),
            note: Some("resets soon".into()),
            ..Default::default()
        };
        let agent = agent_status_json("claude", true, true, Some(&usage));
        assert_eq!(agent["name"], "claude");
        assert_eq!(agent["installed"], true);
        assert_eq!(agent["left_percent"], 42.0);
        assert_eq!(agent["weekly_left_percent"], serde_json::Value::Null);
        assert_eq!(agent["note"], "resets soon");
        let missing = agent_status_json("gemini", false, true, None);
        assert_eq!(missing["installed"], false);
        assert_eq!(missing["left_percent"], serde_json::Value::Null);

        let report = report_json(std::path::Path::new("/tmp/2026-12-08"), "# Done\n");
        assert_eq!(report["night"], "/tmp/2026-12-08");
        assert_eq!(report["report"], "# Done\n");
    }

    #[test]
    fn a_continue_folder_loses_its_trailing_separator_but_not_a_root() {
        assert_eq!(trim_folder("/tmp/task/"), "/tmp/task");
        assert_eq!(trim_folder("~/sleepytoken/task//"), "~/sleepytoken/task");
        assert_eq!(trim_folder("/"), "/");
        if cfg!(windows) {
            assert_eq!(trim_folder("C:\\tasks\\a\\"), "C:\\tasks\\a");
            assert_eq!(trim_folder("C:\\"), "C:\\");
        }
    }

    #[test]
    fn a_queued_continue_line_with_a_trailing_separator_matches_the_same_folder() {
        assert_eq!(
            same_pin_text("continue /tmp/task/"),
            same_pin_text("continue /tmp/task")
        );
        assert_ne!(
            same_pin_text("continue /tmp/task"),
            same_pin_text("continue /tmp/other")
        );
        assert_ne!(
            same_pin_text("continue /tmp/Task"),
            same_pin_text("continue /tmp/task")
        );
        assert_ne!(
            same_pin_text("Continue /tmp/task"),
            same_pin_text("continue /tmp/task")
        );
        assert_eq!(
            same_pin_text("Write notes/"),
            PinKey::Text("write notes/".into())
        );
        assert_eq!(
            same_pin_text("Write a haiku  about tokens"),
            same_pin_text("write a haiku about tokens")
        );
    }

    #[test]
    fn a_continue_pin_matches_across_separators_only_on_windows() {
        let old = same_pin_text("continue ~/nights\\task");
        let new = same_pin_text("continue ~/nights/task");
        if cfg!(windows) {
            assert_eq!(old, new);
            assert_eq!(
                same_pin_text("continue C:\\nights\\task\\"),
                same_pin_text("continue C:/nights/task")
            );
        } else {
            // A `\` is part of a file name on Unix.
            assert_ne!(old, new);
        }
    }

    #[test]
    fn bare_night_name_rejects_separators_and_relative_dots() {
        use std::path::Path;

        assert!(is_bare_night_name(Path::new("2026-12-16")));
        assert!(!is_bare_night_name(Path::new("2026-12-16/")));
        assert!(!is_bare_night_name(Path::new("./2026-12-16")));
        assert!(!is_bare_night_name(Path::new("sleepytoken/2026-12-16")));
        assert!(!is_bare_night_name(Path::new("/2026-12-16")));
        assert!(!is_bare_night_name(Path::new(".")));
        assert!(!is_bare_night_name(Path::new("..")));
        if cfg!(windows) {
            assert!(!is_bare_night_name(Path::new("2026-12-16\\")));
            assert!(!is_bare_night_name(Path::new("C:2026-12-16")));
        }
    }

    #[test]
    fn repo_turns_a_task_into_a_fix_in_that_repository() {
        let repo = tempfile::tempdir().unwrap();
        std::fs::create_dir(repo.path().join(".git")).unwrap();
        let dir = repo.path().to_path_buf();
        assert_eq!(tag_repo(None, "a task".into()).unwrap(), "a task");
        let tagged = tag_repo(Some(dir.clone()), "fix the login loop".into()).unwrap();
        assert_eq!(
            tagged,
            format!("[repo {}] fix the login loop", dir.display())
        );
        // Tab completion's trailing separator names the same repository.
        let completed = PathBuf::from(format!("{}{}", dir.display(), std::path::MAIN_SEPARATOR));
        assert_eq!(
            tag_repo(Some(completed), "fix the login loop".into()).unwrap(),
            tagged
        );
        assert!(tag_repo(Some(dir.clone()), "continue ~/night/task".into()).is_err());
        let plain = tempfile::tempdir().unwrap();
        assert!(tag_repo(Some(plain.path().to_path_buf()), "a task".into()).is_err());
    }

    #[test]
    fn every_arg_has_help() {
        assert_help(&Cli::command(), "");
    }
}
