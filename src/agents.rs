use std::path::{Path, PathBuf};

use crate::config::{AgentOverride, Config, StopCondition};
use crate::stop::Stop;
use crate::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageKind {
    Codex,
    Claude,
    Agy,
    Gemini,
    None,
}

#[derive(Debug, Clone)]
pub struct SessionDir {
    pub dir: String,
    pub exts: Vec<String>,
    pub contains: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Agent {
    pub name: String,
    pub command: Vec<String>,
    pub limit_patterns: Vec<String>,
    pub sessions: Vec<SessionDir>,
    pub usage: UsageKind,
    pub reserve_percent: Option<f64>,
    pub weekly_reserve_percent: Option<f64>,
    pub daily_requests: Option<u64>,
    /// A named `[stops.<name>]` command checked before the night, before each task and mid-run.
    pub stop: Option<Stop>,
    pub path: Option<PathBuf>,
    /// The built-in agent this one is made from with `like` in the config, so it runs the same
    /// command, with the same safety list, and reads usage the same way.
    pub like: Option<String>,
    /// Variables set for the agent's process, like `CLAUDE_CONFIG_DIR` for a second account.
    pub env: Vec<(String, String)>,
}

struct Builtin {
    name: &'static str,
    command: &'static [&'static str],
    limits: &'static [&'static str],
    sessions: &'static [(&'static str, &'static [&'static str], Option<&'static str>)],
    usage: UsageKind,
}

/// The setting in the built-in Codex command that lets its shell commands reach the network,
/// and what `network = false` puts in its place: said outright, so it also beats the user's
/// own Codex config.
const NETWORK_ON: &str = "sandbox_workspace_write.network_access=true";
const NETWORK_OFF: &str = "sandbox_workspace_write.network_access=false";

/// What `sandbox = true` adds to the built-in Claude commands, right after `claude`. The sandbox
/// holds shell commands only, so the two `permissions` keys hold the file tools. `filesystem` is
/// there because `disabled` in the user's own settings would open every file to shell commands.
const SANDBOX: [&str; 2] = [
    "--settings",
    r#"{"sandbox":{"enabled":true,"failIfUnavailable":true,"allowUnsandboxedCommands":false,"filesystem":{"disabled":false}},"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true}}"#,
];

const BUILTINS: &[Builtin] = &[
    Builtin {
        name: "claude",
        command: &[
            "claude",
            "-p",
            "{prompt}",
            "--permission-mode",
            "acceptEdits",
            "--allowedTools",
            "Bash",
            "Read",
            "Edit",
            "Write",
            "Glob",
            "Grep",
            "WebSearch",
            "WebFetch",
            "TodoWrite",
            "--disallowedTools",
            "Bash(git push:*)",
            "Bash(gh:*)",
            "Bash(npm publish:*)",
            "Bash(cargo publish:*)",
        ],
        limits: &[r"(?i)claude ai usage limit reached"],
        sessions: &[("~/.claude/projects", &["jsonl"], None)],
        usage: UsageKind::Claude,
    },
    Builtin {
        name: "codex",
        command: &[
            "codex",
            "exec",
            "--sandbox",
            "workspace-write",
            "-c",
            NETWORK_ON,
            "--skip-git-repo-check",
            "{prompt}",
        ],
        // Codex prints a typographic apostrophe: `You’ve hit your usage limit.`
        limits: &[r"(?i)you['’]ve hit your usage limit"],
        sessions: &[("~/.codex/sessions", &["jsonl", "zst"], None)],
        usage: UsageKind::Codex,
    },
    Builtin {
        name: "gemini",
        command: &["gemini", "--approval-mode", "yolo", "{prompt}"],
        limits: &[
            r"(?i)(?:quota (?:limit (?:reached|exceeded)|reached)|out of quota|insufficient quota)",
            r#"(?i)(?:"RESOURCE_EXHAUSTED"|RESOURCE_EXHAUSTED:)"#,
        ],
        // `.jsonl` since Gemini CLI writes one record per line; `.json` before that.
        sessions: &[("~/.gemini/tmp", &["json", "jsonl"], Some("/chats/"))],
        usage: UsageKind::Gemini,
    },
    Builtin {
        name: "agy",
        command: &[
            "agy",
            "-p",
            "{prompt}",
            "--mode",
            "accept-edits",
            "--sandbox",
            "--disable-slash-commands",
            "--settings",
            r#"{"enableTerminalSandbox":true,"toolPermission":"proceed-in-sandbox","permissions":{"deny":["command(git push)","command(gh)","command(npm publish)","command(cargo publish)"]}}"#,
        ],
        limits: &[
            r"(?i)(?:quota (?:limit (?:reached|exceeded)|reached)|out of quota|insufficient quota)",
            r#"(?i)(?:"RESOURCE_EXHAUSTED"|RESOURCE_EXHAUSTED:)"#,
        ],
        sessions: &[
            (
                "~/.gemini/antigravity-cli/brain",
                &["jsonl"],
                Some("transcript.jsonl"),
            ),
            (
                "~/.gemini/antigravity/brain",
                &["jsonl"],
                Some("transcript.jsonl"),
            ),
        ],
        usage: UsageKind::Agy,
    },
    Builtin {
        name: "grok",
        command: &["grok", "-p", "{prompt}"],
        // Grok Build (xai-org/grok-build sampling/error.rs). vibe-kit grok-cli has no documented
        // limit string; a 402/429 from Grok Build still prints these.
        limits: &[
            r"(?i)reached your free grok build usage limit",
            r"(?i)grok build usage balance exhausted",
            r"(?im)^\s*(?:error:\s*)?you['’]ve hit (?:the rate limit for your plan|your team['’]s api rate limit)",
        ],
        // Grok Build writes one prompt_history.jsonl per working directory. Walking all of
        // ~/.grok would also take plugin JSON and memtrace logs as sessions.
        sessions: &[("~/.grok/sessions", &["jsonl"], Some("prompt_history.jsonl"))],
        usage: UsageKind::None,
    },
    Builtin {
        name: "cursor",
        command: &[
            "cursor-agent",
            "-p",
            "--force",
            "--output-format",
            "text",
            "{prompt}",
        ],
        limits: &[],
        sessions: &[("~/.cursor/chats", &["json", "jsonl"], None)],
        usage: UsageKind::None,
    },
    Builtin {
        name: "copilot",
        command: &[
            "copilot",
            "-p",
            "{prompt}",
            "--allow-all-tools",
            "--deny-tool",
            "shell(git push)",
            "--deny-tool",
            "shell(gh)",
            "--deny-tool",
            "shell(npm publish)",
            "--deny-tool",
            "shell(cargo publish)",
        ],
        limits: &[
            r"(?i)hit the rate limit for this model",
            r"(?i)reached your weekly rate limit",
            r"(?i)rate limited\. pausing",
        ],
        sessions: &[
            ("~/.copilot/session-state", &["jsonl", "json"], None),
            ("~/.copilot/history-session-state", &["json"], None),
        ],
        usage: UsageKind::None,
    },
    Builtin {
        name: "opencode",
        command: &["opencode", "run", "{prompt}"],
        limits: &[r"(?i)free usage exceeded"],
        // The `storage` files of OpenCode before 1.2. Later versions keep sessions in
        // `opencode.db`, which `sources::opencode` finds and reads next to these.
        sessions: &[(
            "~/.local/share/opencode/storage",
            &["json"],
            Some("/message/"),
        )],
        usage: UsageKind::None,
    },
    Builtin {
        name: "qwen",
        command: &["qwen", "--yolo", "{prompt}"],
        limits: &[
            r"(?i)(?:quota (?:limit (?:reached|exceeded)|reached)|out of quota|insufficient quota)",
        ],
        // Current Qwen Code writes `projects/<project>/chats/<session>.jsonl`; older versions
        // wrote `tmp/<hash>/chats/*.json`, as Gemini CLI did.
        sessions: &[
            ("~/.qwen/projects", &["jsonl"], Some("/chats/")),
            ("~/.qwen/tmp", &["json"], Some("/chats/")),
        ],
        usage: UsageKind::None,
    },
    Builtin {
        name: "droid",
        command: &["droid", "exec", "--auto", "medium", "{prompt}"],
        limits: &[],
        sessions: &[("~/.factory/sessions", &["jsonl"], None)],
        usage: UsageKind::None,
    },
    Builtin {
        name: "amp",
        command: &["amp", "--dangerously-allow-all", "-x", "{prompt}"],
        limits: &[r"(?i)used up your usage balance"],
        sessions: &[],
        usage: UsageKind::None,
    },
    Builtin {
        name: "goose",
        command: &["goose", "run", "-t", "{prompt}"],
        limits: &[r"(?im)^\s*credits exhausted\b"],
        // `sessions.db` since goose 1.10; the `.jsonl` files of older versions stay on disk.
        sessions: &[("~/.local/share/goose/sessions", &["jsonl", "db"], None)],
        usage: UsageKind::None,
    },
    Builtin {
        name: "crush",
        command: &["crush", "run", "{prompt}"],
        limits: &[],
        sessions: &[],
        usage: UsageKind::None,
    },
    Builtin {
        name: "aider",
        command: &[
            "aider",
            "--yes-always",
            "--no-auto-commits",
            // `--yes-always` would otherwise answer yes to adding `.aider*` to the repository's
            // own `.gitignore`. sleepytoken keeps aider's files out of its checkpoints itself.
            "--no-gitignore",
            "--message",
            "{prompt}",
        ],
        limits: &[r"(?im)^\s*insufficient credits\b"],
        sessions: &[],
        usage: UsageKind::None,
    },
];

/// Whether `name` is one of the agents sleepytoken knows without a `command` in the config.
pub fn is_builtin(name: &str) -> bool {
    BUILTINS.iter().any(|b| b.name == name)
}

/// The usage reader configured for `name`, whether or not the agent is enabled:
/// `all` drops disabled agents, so it cannot answer this for them. A custom
/// agent has no usage reader.
pub fn usage_kind(name: &str) -> UsageKind {
    BUILTINS
        .iter()
        .find(|b| b.name == name)
        .map_or(UsageKind::None, |b| b.usage)
}

/// Claude Code keeps its files in `$CLAUDE_CONFIG_DIR` and Codex in `$CODEX_HOME` when those
/// are set, instead of `~/.claude` and `~/.codex`, and goose and OpenCode keep theirs in
/// `$XDG_DATA_HOME` instead of `~/.local/share`: a session folder follows them. Gemini CLI takes
/// `$GEMINI_CLI_HOME` as the home folder and keeps its sessions in `.gemini/tmp` under it.
pub(crate) fn moved_home(dir: &str, env: impl Fn(&str) -> Option<String>) -> String {
    for (home, key, under) in [
        ("~/.claude", "CLAUDE_CONFIG_DIR", ""),
        ("~/.codex", "CODEX_HOME", ""),
        ("~/.local/share", "XDG_DATA_HOME", ""),
        // Only Gemini CLI's own folder: Antigravity CLI is another program under `~/.gemini`.
        ("~/.gemini/tmp", "GEMINI_CLI_HOME", "/.gemini/tmp"),
    ] {
        if let Some(rest) = dir.strip_prefix(home)
            && (rest.is_empty() || rest.starts_with('/'))
            && let Some(moved) = env(key).filter(|v| !v.trim().is_empty())
        {
            return format!("{}{under}{rest}", trim_separators(&moved));
        }
    }
    dir.to_string()
}

pub fn all(cfg: &Config) -> Vec<Agent> {
    let mut out = with_disabled(cfg);
    out.retain(|a| !is_disabled(cfg, &a.name));
    out
}

/// Whether the config turns this agent off with `enabled = false`.
pub fn is_disabled(cfg: &Config, name: &str) -> bool {
    cfg.agents.get(name).and_then(|o| o.enabled) == Some(false)
}

pub fn missing_note(agent: &Agent, agents: &[Agent]) -> &'static str {
    let has_agy = agents.iter().any(|a| a.name == "agy" && a.path.is_some());
    if agent.name == "gemini" && has_agy {
        "not installed · personal Google accounts use agy"
    } else {
        "not installed"
    }
}

/// Whether a night may start this agent. `work = false` keeps only its sessions, for ideas;
/// a disabled agent does not work either.
pub fn works(cfg: &Config, name: &str) -> bool {
    !is_disabled(cfg, name) && cfg.agents.get(name).and_then(|o| o.work) != Some(false)
}

/// Every known agent, including the ones turned off in the config, for `status` to list.
pub fn with_disabled(cfg: &Config) -> Vec<Agent> {
    let mut out: Vec<Agent> = BUILTINS.iter().map(|b| make(b, b.name, None)).collect();
    for (name, over) in &cfg.agents {
        // An entry with a bad `like` or `config_dir` is left out, not half applied: `run` and
        // `config` say what is wrong with it.
        if over.like.is_some() || over.config_dir.is_some() {
            let Ok(home) = home_of(name, over) else {
                continue;
            };
            let Some(builtin) = BUILTINS.iter().find(|b| b.name == home.base) else {
                continue;
            };
            let agent = make(builtin, name, Some(&home));
            match out.iter_mut().find(|a| &a.name == name) {
                Some(slot) => *slot = agent,
                None => out.push(agent),
            }
        }
        match out.iter_mut().find(|a| &a.name == name) {
            Some(agent) => apply(agent, over, &cfg.stops),
            None => {
                let mut agent = Agent {
                    name: name.clone(),
                    command: Vec::new(),
                    limit_patterns: Vec::new(),
                    sessions: Vec::new(),
                    usage: UsageKind::None,
                    reserve_percent: None,
                    weekly_reserve_percent: None,
                    daily_requests: None,
                    stop: None,
                    path: None,
                    like: None,
                    env: Vec::new(),
                };
                apply(&mut agent, over, &cfg.stops);
                if !agent.command.is_empty() {
                    out.push(agent);
                }
            }
        }
    }
    for agent in &mut out {
        agent.path = agent.command.first().and_then(|bin| command_path(bin));
    }
    out
}

/// An agent made from a built-in one, with the home folder of an account: the command, limit
/// patterns and usage reading are the built-in ones, and the session folders and the process
/// environment follow `home`.
fn make(b: &Builtin, name: &str, home: Option<&Home>) -> Agent {
    Agent {
        name: name.into(),
        command: b.command.iter().map(|s| s.to_string()).collect(),
        limit_patterns: b.limits.iter().map(|s| s.to_string()).collect(),
        sessions: b
            .sessions
            .iter()
            .map(|(dir, exts, contains)| SessionDir {
                dir: match home {
                    Some(h) => match dir.strip_prefix(h.default) {
                        Some(rest) => format!("{}{rest}", trim_separators(&h.dir)),
                        None => dir.to_string(),
                    },
                    None => moved_home(dir, |key| std::env::var(key).ok()),
                },
                exts: exts.iter().map(|s| s.to_string()).collect(),
                contains: contains.map(str::to_string),
            })
            .collect(),
        usage: b.usage,
        reserve_percent: None,
        weekly_reserve_percent: None,
        daily_requests: None,
        stop: None,
        path: None,
        like: home.map(|h| h.base.to_string()),
        env: home
            .map(|h| vec![(h.var.to_string(), h.dir.clone())])
            .unwrap_or_default(),
    }
}

/// The account home of an agent: which built-in agent it is, the variable that moves that
/// agent's files, and the folder (`~` expanded).
struct Home {
    base: &'static str,
    var: &'static str,
    /// Where the built-in agent keeps its files when it is not moved, like `~/.claude`.
    default: &'static str,
    dir: String,
}

/// `dir` without the `/` that ends it (and `\\` on Windows). A `\\` on Unix is part of a name.
fn trim_separators(dir: &str) -> &str {
    if cfg!(windows) {
        dir.trim_end_matches(['/', '\\'])
    } else {
        dir.trim_end_matches('/')
    }
}

/// The variable that moves the files of a built-in agent, if sleepytoken can set one.
fn home_var(base: &str) -> Option<&'static str> {
    match base {
        "claude" => Some("CLAUDE_CONFIG_DIR"),
        "codex" => Some("CODEX_HOME"),
        _ => None,
    }
}

/// What `like` and `config_dir` of `[agents.<name>]` make, or what is wrong with them.
fn home_of(name: &str, over: &AgentOverride) -> Result<Home, String> {
    let known = || {
        BUILTINS
            .iter()
            .map(|b| b.name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let like = match over.like.as_deref() {
        Some(like) => like.trim(),
        // A built-in agent can move its own home: `[agents.claude] config_dir = "..."`.
        None if is_builtin(name) => name,
        None => {
            return Err("config_dir needs `like = \"claude\"` or `like = \"codex\"`, the built-in agent it is another account of".into());
        }
    };
    let Some(builtin) = BUILTINS.iter().find(|b| b.name == like) else {
        return Err(format!(
            "like = \"{like}\" is not a built-in agent (built-in: {})",
            known()
        ));
    };
    if is_builtin(name) && name != builtin.name {
        return Err(format!(
            "{name} is a built-in agent, so like can only name {name} itself: use another name for the second account"
        ));
    }
    let Some(var) = home_var(builtin.name) else {
        return Err(format!(
            "like = \"{like}\" cannot be used: sleepytoken knows no home folder variable for {like} (only claude with CLAUDE_CONFIG_DIR and codex with CODEX_HOME)"
        ));
    };
    let Some(dir) = over.config_dir.as_deref() else {
        return Err(format!(
            "like = \"{like}\" needs config_dir, the folder of the other account, or it would share the files of {like}"
        ));
    };
    if dir.trim().is_empty() {
        return Err("config_dir must name a folder, like \"~/.claude-work\"".into());
    }
    if dir.contains('\0') {
        return Err("config_dir cannot contain a NUL character".into());
    }
    // As written: a folder name can end in a space or a backslash.
    let path = util::expand(dir);
    if !path.is_absolute() {
        return Err(format!(
            "config_dir must be an absolute folder or start with ~/ (got \"{dir}\"): the agent runs in the task folder"
        ));
    }
    if over.like.is_some() {
        if over.command.as_ref().is_some_and(|cmd| !cmd.is_empty()) {
            return Err(format!(
                "command cannot be used with like: the built-in {like} command, with its disallowed tools, is kept. Remove command, or remove like to write the whole command yourself"
            ));
        }
        if over.sessions.as_ref().is_some_and(|s| !s.is_empty()) {
            return Err("sessions cannot be used with like: they are read from config_dir".into());
        }
    }
    Ok(Home {
        base: builtin.name,
        var,
        default: if builtin.name == "claude" {
            "~/.claude"
        } else {
            "~/.codex"
        },
        dir: path.to_string_lossy().into_owned(),
    })
}

/// Folders compared as paths: the same place written two ways (a trailing `/`, `.` and `..`
/// parts, a symlink, `\\` for `/` or capitals on Windows) is one folder. A folder that is not there
/// yet is compared by its nearest folder that is, resolved, and the rest as written.
fn same_folder_key(dir: &str) -> String {
    let path = Path::new(dir);
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| {
        let mut rest = Vec::new();
        let mut lexical = PathBuf::new();
        for part in path.components() {
            match part {
                std::path::Component::ParentDir if lexical.file_name().is_some() => {
                    lexical.pop();
                }
                other => lexical.push(other),
            }
        }
        if let Ok(real) = std::fs::canonicalize(&lexical) {
            return real;
        }
        let mut head = lexical.clone();
        let mut found = None;
        while let Some(name) = head.file_name().map(|n| n.to_owned()) {
            head.pop();
            rest.push(name);
            if let Ok(real) = std::fs::canonicalize(&head) {
                found = Some(real);
                break;
            }
        }
        match found {
            Some(mut real) => {
                real.extend(rest.iter().rev());
                real
            }
            None => lexical,
        }
    });
    let key = resolved.to_string_lossy().into_owned();
    // `\\` separates folders only on Windows: elsewhere it is part of a name.
    let key = if cfg!(windows) {
        key.replace('\\', "/").to_lowercase()
    } else {
        key
    };
    key.trim_end_matches('/').to_string()
}

/// What is wrong with `network` of `[agents.<name>]`: it changes the built-in Codex command
/// only, and a safety setting that does nothing must not pass in silence.
fn network_problem(name: &str, over: &AgentOverride) -> Option<&'static str> {
    over.network?;
    if over.like.as_deref().map_or(name, str::trim) != "codex" {
        Some("network works only on codex and on an agent with like = \"codex\": remove it")
    } else if over.command.as_ref().is_some_and(|cmd| !cmd.is_empty()) {
        Some(
            "network cannot be used with command: it changes the built-in codex command only. Remove command, or remove network and set it in your command",
        )
    } else {
        None
    }
}

/// What is wrong with `sandbox` of `[agents.<name>]`: it changes the built-in Claude command
/// only, and a safety setting that does nothing must not pass in silence.
fn sandbox_problem(name: &str, over: &AgentOverride) -> Option<&'static str> {
    over.sandbox?;
    if over.like.as_deref().map_or(name, str::trim) != "claude" {
        Some("sandbox works only on claude and on an agent with like = \"claude\": remove it")
    } else if over.command.as_ref().is_some_and(|cmd| !cmd.is_empty()) {
        Some(
            "sandbox cannot be used with command: it changes the built-in claude command only. Remove command, or remove sandbox and set it in your command",
        )
    } else {
        None
    }
}

pub fn setup_problem(
    agent: &Agent,
    env: impl Fn(&str) -> Option<String>,
    home: &Path,
) -> Option<&'static str> {
    const KEYS: [&str; 10] = [
        "AIDER_MODEL",
        "AIDER_API_KEY",
        "AIDER_OPENAI_API_KEY",
        "AIDER_ANTHROPIC_API_KEY",
        "OPENROUTER_API_KEY",
        "ANTHROPIC_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENAI_API_KEY",
        "GEMINI_API_KEY",
        "VERTEXAI_PROJECT",
    ];
    const FILES: [&str; 3] = [".aider.conf.yml", ".env", ".aider/oauth-keys.env"];
    let aider = BUILTINS.iter().find(|b| b.name == "aider")?;
    let plain = agent
        .command
        .iter()
        .all(|part| aider.command.contains(&part.as_str()));
    let ready = KEYS
        .iter()
        .any(|key| env(key).is_some_and(|value| !value.trim().is_empty()))
        || FILES.iter().any(|file| home.join(file).is_file());
    (plain && !ready).then_some(
        "no model or API key · set a key like OPENAI_API_KEY, or AIDER_MODEL, or write them in ~/.aider.conf.yml",
    )
}

/// What is wrong with the account settings (`like`, `config_dir`), `network` and `sandbox` of the enabled
/// agents in the config, as `(agent, message)`. An agent with a message here is left out of the night.
/// `env` reads the variables that move the files of the built-in agents.
pub fn account_problems(
    cfg: &Config,
    env: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut problems = Vec::new();
    // Where each agent keeps its files: the account folders, then the built-in agents
    // that were not moved. Two agents on one folder share its usage and its limit state.
    let mut homes: Vec<(String, &'static str, String)> = Vec::new();
    for (name, over) in &cfg.agents {
        if over.enabled == Some(false) {
            continue;
        }
        if over.like.is_some() || over.config_dir.is_some() {
            match home_of(name, over) {
                Ok(h) if Path::new(&h.dir).exists() && !Path::new(&h.dir).is_dir() => problems
                    .push((
                        name.clone(),
                        format!("config_dir {} is a file, not a folder", h.dir),
                    )),
                Ok(h) => homes.push((name.clone(), h.base, h.dir)),
                Err(msg) => problems.push((name.clone(), msg)),
            }
        }
    }
    let mut seen: Vec<(String, &'static str, String)> = Vec::new();
    for base in ["claude", "codex"] {
        let moved = homes.iter().any(|(name, b, _)| *b == base && name == base);
        if is_disabled(cfg, base) || moved {
            continue;
        }
        let Some(var) = home_var(base) else { continue };
        let default = match env(var).filter(|v| !v.trim().is_empty()) {
            Some(dir) => util::expand(&dir),
            None => util::expand(&format!("~/.{base}")),
        };
        seen.push((
            base.to_string(),
            base,
            default.to_string_lossy().into_owned(),
        ));
    }
    for (name, base, dir) in homes {
        let key = same_folder_key(&dir);
        if let Some((other, _, _)) = seen
            .iter()
            .find(|(_, b, d)| *b == base && same_folder_key(d) == key)
        {
            problems.push((
                name,
                format!(
                    "config_dir {dir} is the folder {other} uses too: two accounts on one folder share their usage and limits"
                ),
            ));
        } else {
            seen.push((name, base, dir));
        }
    }
    // Last, and only for an agent with nothing else wrong: removing `network` must not be the
    // advice while a mistake in `like` or `config_dir` makes a codex agent look like another.
    for (name, over) in &cfg.agents {
        if over.enabled == Some(false) || problems.iter().any(|(n, _)| n == name) {
            continue;
        }
        if let Some(msg) = network_problem(name, over) {
            problems.push((name.clone(), msg.to_string()));
        }
    }
    // Only for an agent with no other problem: removing `sandbox` must not be the advice while a
    // mistake in `like` makes a claude agent look like another.
    for (name, over) in &cfg.agents {
        if over.enabled != Some(false)
            && !problems.iter().any(|(n, _)| n == name)
            && let Some(msg) = sandbox_problem(name, over)
        {
            problems.push((name.clone(), msg.to_string()));
        }
    }
    problems
}

/// The folder of an account that is not there yet, for `config` to say so. The agent still runs,
/// since it can be signed in later, but it would find no sessions and no login.
pub fn missing_config_dir(name: &str, over: &AgentOverride) -> Option<String> {
    let home = home_of(name, over).ok()?;
    (!Path::new(&home.dir).is_dir()).then_some(home.dir)
}

/// Where the first word of an agent's command is. `~/` is expanded first, as it is everywhere
/// else in the config, so a custom agent at `~/bin/my-agent` is found (#103).
fn command_path(bin: &str) -> Option<PathBuf> {
    if bin != "~" && util::is_under_home(bin) {
        let path = util::expand(bin);
        return (path.is_file() && util::is_executable(&path)).then_some(path);
    }
    if Path::new(bin).components().count() > 1 {
        return command_path_in(bin, &std::env::current_dir().ok()?);
    }
    util::which(bin)
}

/// A path with a folder in it, like `./bin/my-agent`, is looked up from `base` and returned
/// absolute: the run starts in the task folder, so a relative path would name another file there.
fn command_path_in(bin: &str, base: &Path) -> Option<PathBuf> {
    let path = std::path::absolute(base.join(bin)).ok()?;
    (path.is_file() && util::is_executable(&path)).then_some(path)
}

fn apply(
    agent: &mut Agent,
    over: &AgentOverride,
    stops: &std::collections::BTreeMap<String, StopCondition>,
) {
    // `command = []` names nothing to run: a built-in agent keeps its own command.
    if let Some(cmd) = over.command.as_ref().filter(|cmd| !cmd.is_empty()) {
        agent.command = cmd.clone();
    } else if over.network == Some(false) {
        for part in agent.command.iter_mut().filter(|part| *part == NETWORK_ON) {
            *part = NETWORK_OFF.to_string();
        }
    }
    if over.sandbox == Some(true) && sandbox_problem(&agent.name, over).is_none() {
        agent.command.splice(1..1, SANDBOX.map(String::from));
    }
    if let Some(p) = &over.limit_patterns {
        // An empty pattern matches any reply, so it would count every run as a usage limit.
        agent
            .limit_patterns
            .extend(p.iter().filter(|pat| !pat.trim().is_empty()).cloned());
    }
    // `sessions = []` names no folders: a built-in agent keeps its own, a custom one has none.
    if let Some(dirs) = over.sessions.as_ref().filter(|dirs| !dirs.is_empty()) {
        agent.sessions = dirs
            .iter()
            .map(|d| SessionDir {
                dir: d.clone(),
                exts: vec!["jsonl".into(), "json".into(), "zst".into()],
                contains: None,
            })
            .collect();
    }
    if let Some(reserve) = over.reserve_percent {
        agent.reserve_percent = (reserve > 0.0).then_some(reserve);
    }
    if let Some(reserve) = over.weekly_reserve_percent {
        agent.weekly_reserve_percent = (reserve > 0.0).then_some(reserve);
    }
    if let Some(limit) = over.daily_requests {
        agent.daily_requests = (limit > 0).then_some(limit);
    }
    if let Some(name) = over.stop.as_deref()
        && let Some(condition) = stops.get(name)
    {
        agent.stop = Some(Stop::resolve(name, condition));
    }
}

/// How the agents that can be held back from writing files, running commands and the web run
/// when they pick the night's work. The picker only reads the ranked ideas and replies with a
/// JSON list, and some of those ideas are the text of GitHub issues anyone can write. An agent
/// not listed here picks with its own `command`.
const PICKERS: &[(&str, &[&str])] = &[
    (
        "claude",
        &[
            "claude",
            "-p",
            "{prompt}",
            "--permission-mode",
            "default",
            "--strict-mcp-config",
            "--disallowedTools",
            "Bash",
            "Edit",
            "Write",
            "NotebookEdit",
            "WebFetch",
            "WebSearch",
        ],
    ),
    (
        "codex",
        &[
            "codex",
            "exec",
            "--sandbox",
            "read-only",
            "--skip-git-repo-check",
            "{prompt}",
        ],
    ),
    (
        "gemini",
        &["gemini", "--approval-mode", "default", "{prompt}"],
    ),
    ("qwen", &["qwen", "{prompt}"]),
];

impl Agent {
    /// The agent as it runs to pick work: a built-in agent that runs its own command picks with
    /// the restricted one in `PICKERS`. A command from the config is used as it is, since only
    /// its owner knows what it allows. `sandbox = true` holds the picker too: its Read tool could
    /// open any file otherwise.
    pub fn picking(&self) -> Agent {
        let mut agent = self.clone();
        let base = self.like.as_deref().unwrap_or(&self.name);
        // With `network = false` it is still the built-in command.
        let sandboxed = self.command.get(1..3).is_some_and(|part| *part == SANDBOX);
        let own = sandboxed
            || BUILTINS.iter().find(|b| b.name == base).is_some_and(|b| {
                b.command
                    .iter()
                    .copied()
                    .eq(self.command.iter().map(|part| {
                        if part == NETWORK_OFF {
                            NETWORK_ON
                        } else {
                            part
                        }
                    }))
            });
        if own && let Some((_, cmd)) = PICKERS.iter().find(|(name, _)| *name == base) {
            agent.command = cmd.iter().map(|s| s.to_string()).collect();
            if sandboxed {
                agent.command.splice(1..1, SANDBOX.map(String::from));
            }
        }
        agent
    }

    pub fn argv(&self, prompt: &str) -> Vec<String> {
        if self.command.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<String> = self
            .command
            .iter()
            .map(|part| part.replace("{prompt}", prompt))
            .collect();
        if !self.command.iter().any(|p| p.contains("{prompt}")) {
            out.push(prompt.to_string());
        }
        if let Some(path) = &self.path
            && !out.is_empty()
        {
            out.splice(0..1, util::launcher(path));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_command_path_is_made_absolute() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("bin")).unwrap();
        std::fs::write(tmp.path().join("bin/x"), "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(tmp.path().join("bin/plain"), "").unwrap();
            assert!(command_path_in("./bin/plain", tmp.path()).is_none());
            std::fs::set_permissions(
                tmp.path().join("bin/x"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let found = command_path_in("./bin/x", tmp.path()).unwrap();
        assert!(found.is_absolute());
        assert_eq!(found, tmp.path().join("bin/x"));
        assert!(command_path_in("./bin/none", tmp.path()).is_none());
    }

    #[test]
    fn empty_limit_patterns_are_left_out() {
        // An empty pattern matches every reply, so it would make every run look like a
        // usage limit (#326).
        let cfg: Config = toml::from_str(
            "[agents.mine]\ncommand = [\"/bin/echo\"]\nlimit_patterns = [\"\", \"  \", \"out of juice\"]\n",
        )
        .unwrap();
        let agents = all(&cfg);
        let mine = agents.iter().find(|a| a.name == "mine").unwrap();
        assert_eq!(mine.limit_patterns, ["out of juice"]);
    }

    #[test]
    fn an_empty_command_keeps_a_builtin_agents_own() {
        let cfg: Config = toml::from_str(
            "[agents.codex]\ncommand = []\nsessions = []\nreserve_percent = 20\n[agents.mine]\ncommand = []\nsessions = []\n",
        )
        .unwrap();
        let agents = all(&cfg);
        let codex = agents.iter().find(|a| a.name == "codex").unwrap();
        assert_eq!(codex.command.first().map(String::as_str), Some("codex"));
        // `sessions = []` names no folders: a built-in agent keeps its own too.
        assert_eq!(codex.sessions.len(), 1);
        assert_eq!(codex.sessions[0].dir, "~/.codex/sessions");
        assert_eq!(codex.reserve_percent, Some(20.0));
        // A custom agent with nothing to run is still left out.
        assert!(agents.iter().all(|a| a.name != "mine"));
    }

    #[test]
    fn builtins_and_overrides() {
        let cfg: Config = toml::from_str(
            r#"
[agents.gemini]
enabled = false
[agents.codex]
command = ["codex", "exec", "{prompt}"]
reserve_percent = 20
[agents.local]
command = ["/bin/echo"]
"#,
        )
        .unwrap();
        let agents = all(&cfg);
        assert!(agents.iter().all(|a| a.name != "gemini"));
        let codex = agents.iter().find(|a| a.name == "codex").unwrap();
        assert_eq!(codex.command, ["codex", "exec", "{prompt}"]);
        assert_eq!(codex.reserve_percent, Some(20.0));
        let local = agents.iter().find(|a| a.name == "local").unwrap();
        assert_eq!(local.argv("hi").last().unwrap(), "hi");
        let agy = agents.iter().find(|a| a.name == "agy").unwrap();
        assert_eq!(agy.usage, UsageKind::Agy);
        let argv = agy.argv("hi");
        assert!(argv.contains(&"-p".to_string()));
        assert!(argv.contains(&"hi".to_string()));
        assert!(argv.contains(&"--mode".to_string()));
        assert!(argv.contains(&"accept-edits".to_string()));
        assert!(argv.contains(&"--sandbox".to_string()));
        assert!(!argv.contains(&"--dangerously-skip-permissions".to_string()));
        let copilot = agents.iter().find(|a| a.name == "copilot").unwrap();
        let argv = copilot.argv("hi");
        for denied in ["shell(gh)", "shell(npm publish)", "shell(cargo publish)"] {
            assert!(
                argv.windows(2).any(|pair| pair == ["--deny-tool", denied]),
                "copilot argv must deny {denied}: {argv:?}"
            );
        }
        let mut grok = agents.iter().find(|a| a.name == "grok").unwrap().clone();
        grok.path = None;
        let prompt = "two words\nnext line";
        assert_eq!(grok.argv(prompt), ["grok", "-p", prompt]);
        assert_eq!(grok.sessions[0].dir, "~/.grok/sessions");
        assert_eq!(
            grok.sessions[0].contains.as_deref(),
            Some("prompt_history.jsonl")
        );
        assert!(!grok.limit_patterns.is_empty());
    }

    #[test]
    fn the_picker_runs_without_tools_that_write_or_run_commands() {
        let agents = all(&Config::default());
        let argv = |name: &str| {
            let mut agent = agents.iter().find(|a| a.name == name).unwrap().picking();
            agent.path = None;
            agent.argv("pick")
        };
        let claude = argv("claude");
        assert_eq!(&claude[..3], ["claude", "-p", "pick"]);
        assert!(!claude.contains(&"--allowedTools".to_string()));
        assert!(!claude.contains(&"acceptEdits".to_string()));
        // No MCP server from the user's own config, whose tools the deny list does not name.
        assert!(claude.contains(&"--strict-mcp-config".to_string()));
        let denied = claude
            .iter()
            .position(|a| a == "--disallowedTools")
            .unwrap();
        for tool in ["Bash", "Edit", "Write", "WebFetch", "WebSearch"] {
            assert!(claude[denied..].contains(&tool.to_string()), "{tool}");
        }
        let codex = argv("codex");
        assert!(codex.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        assert!(!codex.iter().any(|a| a.contains("network_access")));
        assert!(!argv("gemini").contains(&"yolo".to_string()));
        assert!(!argv("qwen").contains(&"--yolo".to_string()));
        assert!(argv("aider").contains(&"--no-gitignore".to_string()));
        // An agent with no restricted mode picks with its own command.
        let grok = agents.iter().find(|a| a.name == "grok").unwrap();
        assert_eq!(grok.picking().command, grok.command);
    }

    const SANDBOX_JSON: &str = r#"{"sandbox":{"enabled":true,"failIfUnavailable":true,"allowUnsandboxedCommands":false,"filesystem":{"disabled":false}},"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true}}"#;

    #[test]
    fn sandbox_true_adds_the_settings_to_the_claude_command() {
        let argv = |cfg: &str, name: &str| {
            let mut agent = find(&all(&cfg_from(cfg)), name);
            agent.path = None;
            agent.argv("do it")
        };
        let off = [
            "claude",
            "-p",
            "do it",
            "--permission-mode",
            "acceptEdits",
            "--allowedTools",
            "Bash",
            "Read",
            "Edit",
            "Write",
            "Glob",
            "Grep",
            "WebSearch",
            "WebFetch",
            "TodoWrite",
            "--disallowedTools",
            "Bash(git push:*)",
            "Bash(gh:*)",
            "Bash(npm publish:*)",
            "Bash(cargo publish:*)",
        ]
        .map(String::from)
        .to_vec();
        let mut on = off.clone();
        on.splice(1..1, ["--settings", SANDBOX_JSON].map(String::from));
        assert_eq!(argv("", "claude"), off);
        assert_eq!(argv("[agents.claude]\nsandbox = false\n", "claude"), off);
        assert_eq!(argv("[agents.claude]\nsandbox = true\n", "claude"), on);
        assert_eq!(
            argv("[agents.claude]\nsandbox = true\ncommand = []\n", "claude"),
            on
        );
        let like =
            "[agents.work]\nlike = \"claude\"\nconfig_dir = \"~/.claude-work\"\nsandbox = true\n";
        assert_eq!(argv(like, "work"), on);
        assert_eq!(argv(like, "claude"), off);
        assert!(problem(&cfg_from(like)).is_empty());
    }

    #[test]
    fn the_sandbox_settings_are_json_with_every_key() {
        let settings: serde_json::Value = serde_json::from_str(SANDBOX[1]).unwrap();
        assert_eq!(
            settings,
            serde_json::json!({
                "sandbox": {
                    "enabled": true,
                    "failIfUnavailable": true,
                    "allowUnsandboxedCommands": false,
                    "filesystem": { "disabled": false },
                },
                "permissions": {
                    "blockReadsOutsideWorkingDirectories": true,
                    "blockWritesOutsideWorkingDirectories": true,
                },
            })
        );
    }

    #[test]
    fn the_picker_stays_read_only_in_the_sandbox() {
        let cfg = cfg_from(
            "[agents.claude]\nsandbox = true\n\
             [agents.work]\nlike = \"claude\"\nconfig_dir = \"~/.claude-work\"\nsandbox = true\n",
        );
        let agents = all(&cfg);
        for name in ["claude", "work"] {
            let mut picker = find(&agents, name).picking();
            picker.path = None;
            assert_eq!(
                picker.argv("pick"),
                [
                    "claude",
                    "--settings",
                    SANDBOX_JSON,
                    "-p",
                    "pick",
                    "--permission-mode",
                    "default",
                    "--strict-mcp-config",
                    "--disallowedTools",
                    "Bash",
                    "Edit",
                    "Write",
                    "NotebookEdit",
                    "WebFetch",
                    "WebSearch",
                ],
                "{name}"
            );
        }
    }

    #[test]
    fn sandbox_that_would_be_ignored_is_refused() {
        for (name, body, expected) in [
            ("codex", "sandbox = true", "sandbox works only on claude"),
            ("codex", "sandbox = false", "sandbox works only on claude"),
            ("mine", "sandbox = true", "sandbox works only on claude"),
            (
                "mine",
                "command = [\"mine\"]\nsandbox = true",
                "sandbox works only on claude",
            ),
            (
                "work",
                "like = \"codex\"\nconfig_dir = \"~/.codex-work\"\nsandbox = true",
                "sandbox works only on claude",
            ),
            (
                "claude",
                "command = [\"claude\", \"-p\"]\nsandbox = true",
                "sandbox cannot be used with command",
            ),
        ] {
            let cfg = account(name, body);
            let err = cfg.check_agents().unwrap_err().to_string();
            assert!(
                err.starts_with(&format!("[agents.{name}] {expected}")),
                "{err}"
            );
            // `status` lists the agents of a refused config too: their commands are left alone.
            assert!(
                with_disabled(&cfg)
                    .iter()
                    .all(|a| !a.command.iter().any(|part| part == SANDBOX_JSON)),
                "{name}: {body}"
            );
        }
        let off = account("codex", "enabled = false\nsandbox = true");
        assert!(off.check_agents().is_ok());
    }

    #[test]
    fn a_like_or_config_dir_problem_is_named_without_the_sandbox_one() {
        for (body, expected) in [
            (
                "like = \"Claude\"\nconfig_dir = \"~/.claude-work\"",
                "like = \"Claude\" is not a built-in agent",
            ),
            ("config_dir = \"~/.claude-work\"", "config_dir needs `like"),
            (
                "like = \"claude\"\nconfig_dir = \"~/.claude-work\"\ncommand = [\"mine\"]",
                "command cannot be used with like",
            ),
            (
                "like = \"codex\"\nconfig_dir = \"~/.shared\"\n[agents.b]\nlike = \"codex\"\nconfig_dir = \"~/.shared\"",
                "config_dir ",
            ),
        ] {
            let cfg = account("work", &format!("sandbox = true\n{body}"));
            let problems = account_problems(&cfg, |_| None);
            assert_eq!(problems.len(), 1, "{problems:#?}");
            assert!(problems[0].1.starts_with(expected), "{problems:#?}");
        }
    }

    #[test]
    fn network_false_turns_the_codex_network_off() {
        let argv = |cfg: &str, name: &str| {
            let mut agent = find(&all(&cfg_from(cfg)), name);
            agent.path = None;
            agent.argv("do it")
        };
        let with = |access: &str| {
            [
                "codex",
                "exec",
                "--sandbox",
                "workspace-write",
                "-c",
                access,
                "--skip-git-repo-check",
                "do it",
            ]
            .map(String::from)
            .to_vec()
        };
        let on = with("sandbox_workspace_write.network_access=true");
        let off = with("sandbox_workspace_write.network_access=false");
        assert_eq!(argv("", "codex"), on);
        assert_eq!(argv("[agents.codex]\nnetwork = true\n", "codex"), on);
        assert_eq!(argv("[agents.codex]\nnetwork = false\n", "codex"), off);
        assert_eq!(
            argv("[agents.codex]\nnetwork = false\ncommand = []\n", "codex"),
            off
        );
        let like =
            "[agents.work]\nlike = \"codex\"\nconfig_dir = \"~/.codex-work\"\nnetwork = false\n";
        assert_eq!(argv(like, "work"), off);
        assert_eq!(argv(like, "codex"), on);
        assert!(problem(&cfg_from(like)).is_empty());
    }

    #[test]
    fn the_picker_stays_read_only_with_the_network_off() {
        let cfg = cfg_from(
            "[agents.codex]\nnetwork = false\n\
             [agents.work]\nlike = \"codex\"\nconfig_dir = \"~/.codex-work\"\nnetwork = false\n",
        );
        let agents = all(&cfg);
        for name in ["codex", "work"] {
            let mut picker = find(&agents, name).picking();
            picker.path = None;
            assert_eq!(
                picker.argv("pick"),
                [
                    "codex",
                    "exec",
                    "--sandbox",
                    "read-only",
                    "--skip-git-repo-check",
                    "pick"
                ],
                "{name}"
            );
        }
    }

    #[test]
    fn network_that_would_be_ignored_is_refused() {
        for (name, body, expected) in [
            ("claude", "network = false", "network works only on codex"),
            (
                "mine",
                "command = [\"mine\"]\nnetwork = false",
                "network works only on codex",
            ),
            ("mine", "network = true", "network works only on codex"),
            (
                "work",
                "like = \"claude\"\nconfig_dir = \"~/.claude-work\"\nnetwork = false",
                "network works only on codex",
            ),
            (
                "codex",
                "command = [\"codex\", \"exec\"]\nnetwork = false",
                "network cannot be used with command",
            ),
        ] {
            let cfg = account(name, body);
            let err = cfg.check_agents().unwrap_err().to_string();
            assert!(
                err.starts_with(&format!("[agents.{name}] {expected}")),
                "{err}"
            );
        }
        let off = account("claude", "enabled = false\nnetwork = false");
        assert!(off.check_agents().is_ok());
    }

    #[test]
    fn a_like_or_config_dir_problem_is_named_before_the_network_one() {
        let mut wrong = Vec::new();
        for (name, body, expected) in [
            (
                "work",
                "like = \"Codex\"\nconfig_dir = \"~/.codex-work\"\nnetwork = false",
                "like = \"Codex\" is not a built-in agent",
            ),
            (
                "work",
                "config_dir = \"~/.codex-work\"\nnetwork = false",
                "config_dir needs `like",
            ),
            (
                "work",
                "like = \"codex\"\nconfig_dir = \"~/.codex-work\"\ncommand = [\"mine\"]\nnetwork = false",
                "command cannot be used with like",
            ),
        ] {
            let found = problem(&account(name, body));
            if found.lines().count() != 1 || !found.starts_with(&format!("{name}: {expected}")) {
                wrong.push(found);
            }
        }
        // The shared folder is found after every entry was read.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().display();
        let found = problem(&cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{dir}'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{dir}'''\nnetwork = false\n"
        )));
        if found.lines().count() != 1 || !found.contains("folder a uses too") {
            wrong.push(found);
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_command_from_the_config_also_picks() {
        let cfg: Config =
            toml::from_str("[agents.claude]\ncommand = [\"my-claude\", \"{prompt}\"]\n").unwrap();
        let agents = all(&cfg);
        let claude = agents.iter().find(|a| a.name == "claude").unwrap();
        assert_eq!(claude.picking().command, ["my-claude", "{prompt}"]);
    }

    #[test]
    fn agy_gemini_and_qwen_limit_patterns_ignore_ordinary_quota_mentions() {
        let agents = all(&Config::default());
        for name in ["agy", "gemini", "qwen"] {
            let agent = agents.iter().find(|a| a.name == name).unwrap();
            let matcher = crate::limits::Matcher::new(&agent.limit_patterns);
            assert!(
                !matcher.hit(
                    "Implemented quota accounting. All tests pass.",
                    crate::limits::ExitStatus::Ok,
                    45,
                ),
                "{name}"
            );
            assert!(
                !matcher.hit(
                    "Added a per-user quota check to the upload form. Tests pass.",
                    crate::limits::ExitStatus::Ok,
                    60,
                ),
                "{name}"
            );
            assert!(
                !matcher.hit(
                    "Added a quota limit to the upload form. Tests pass.",
                    crate::limits::ExitStatus::Ok,
                    52,
                ),
                "{name}"
            );
            assert!(
                !matcher.hit(
                    "Uploads now stop after a 5-hour limit of inactivity. Tests pass.",
                    crate::limits::ExitStatus::Ok,
                    "Uploads now stop after a 5-hour limit of inactivity. Tests pass.".len() as u64,
                ),
                "{name}"
            );
            assert!(
                matcher.hit("Quota limit reached", crate::limits::ExitStatus::Failed, 19),
                "{name}"
            );
            assert!(
                matcher.hit(
                    "5-hour limit reached",
                    crate::limits::ExitStatus::Failed,
                    20
                ),
                "{name}"
            );
            assert!(
                matcher.hit(
                    "Quota exceeded for model",
                    crate::limits::ExitStatus::Failed,
                    24,
                ),
                "{name}"
            );
            assert!(
                matcher.hit("Out of quota", crate::limits::ExitStatus::Failed, 12),
                "{name}"
            );
            assert!(
                matcher.hit(
                    "Error: insufficient quota for this request",
                    crate::limits::ExitStatus::Failed,
                    40,
                ),
                "{name}"
            );
            if name != "qwen" {
                assert!(
                    matcher.hit(
                        r#"{"error": {"code": 429, "status": "RESOURCE_EXHAUSTED"}}"#,
                        crate::limits::ExitStatus::Failed,
                        58,
                    ),
                    "{name}"
                );
            }
            assert!(
                matcher.hit(
                    "5-hour limit reached",
                    crate::limits::ExitStatus::Failed,
                    20,
                ),
                "{name}"
            );
        }
    }

    #[test]
    fn session_folders_follow_claude_config_dir_and_codex_home() {
        let env = |key: &str| match key {
            "CLAUDE_CONFIG_DIR" => Some("/work/claude-config/".to_string()),
            "CODEX_HOME" => Some("/work/codex".to_string()),
            "XDG_DATA_HOME" => Some("/data".to_string()),
            _ => None,
        };
        assert_eq!(
            moved_home("~/.claude/projects", env),
            "/work/claude-config/projects"
        );
        assert_eq!(moved_home("~/.codex/sessions", env), "/work/codex/sessions");
        assert_eq!(
            moved_home("~/.local/share/goose/sessions", env),
            "/data/goose/sessions"
        );
        // Other agents, and a name that only starts the same, stay where they were.
        assert_eq!(moved_home("~/.gemini/tmp", env), "~/.gemini/tmp");
        assert_eq!(moved_home("~/.qwen/tmp", env), "~/.qwen/tmp");
        assert_eq!(moved_home("~/.codexes/x", env), "~/.codexes/x");
        assert_eq!(moved_home("~/.local/sharex/x", env), "~/.local/sharex/x");
        // Unset or empty, the usual folders.
        assert_eq!(
            moved_home("~/.claude/projects", |_| None),
            "~/.claude/projects"
        );
        assert_eq!(
            moved_home("~/.codex/sessions", |_| Some(" ".into())),
            "~/.codex/sessions"
        );
        assert_eq!(
            moved_home("~/.local/share/goose/sessions", |_| None),
            "~/.local/share/goose/sessions"
        );
        assert_eq!(
            moved_home("~/.local/share/goose/sessions", |_| Some("".into())),
            "~/.local/share/goose/sessions"
        );
    }

    fn cfg_from(text: &str) -> Config {
        toml::from_str(text).unwrap()
    }

    /// A config with `entries` under `[agents.<name>]`. Folders are written as multi-line literal
    /// TOML strings, `'''...'''`, so Windows paths keep their backslashes and a temp folder with an
    /// apostrophe in it, like `C:\Users\O'Neil\AppData\Local\Temp`, still parses.
    fn account(name: &str, body: &str) -> Config {
        cfg_from(&format!("[agents.{name}]\n{body}\n"))
    }

    #[test]
    fn work_is_on_unless_the_config_turns_it_or_the_agent_off() {
        assert!(works(&Config::default(), "cursor"));
        assert!(works(&account("cursor", "work = true"), "cursor"));
        assert!(!works(&account("cursor", "work = false"), "cursor"));
        assert!(!works(
            &account("cursor", "enabled = false\nwork = true"),
            "cursor"
        ));
        for body in [
            "work = false\nlike = \"claude\"\nconfig_dir = \"~/.claude-work\"",
            "work = false\ncommand = [\"mine\", \"{prompt}\"]",
        ] {
            let cfg = account("other", body);
            assert!(!works(&cfg, "other"), "{body}");
            assert!(all(&cfg).iter().any(|a| a.name == "other"), "{body}");
        }
    }

    fn find(agents: &[Agent], name: &str) -> Agent {
        agents.iter().find(|a| a.name == name).unwrap().clone()
    }

    #[test]
    fn aider_is_ready_only_with_a_model_or_a_key() {
        let home = tempfile::tempdir().unwrap();
        let ready = |cfg: &str, var: &str, value: &str| {
            let aider = find(&with_disabled(&cfg_from(cfg)), "aider");
            let env = |key: &str| (key == var).then(|| value.to_string());
            setup_problem(&aider, env, home.path()).is_none()
        };
        assert!(!ready("", "", ""));
        assert!(!ready("", "OPENAI_API_KEY", " "));
        assert!(!ready("", "GROQ_API_KEY", "x"), "names no model");
        for key in ["AIDER_MODEL", "AIDER_API_KEY", "OPENROUTER_API_KEY"] {
            assert!(ready("", key, "x"), "{key}");
        }
        let copy = "[agents.aider]\ncommand = [\"aider\", \"--yes-always\", \"--message\", \"{prompt}\"]\n";
        assert!(!ready(copy, "", ""));
        let model = "[agents.aider]\ncommand = [\"aider\", \"--model\", \"ollama/qwen3\", \"--message\", \"{prompt}\"]\n";
        assert!(ready(model, "", ""));
        for agent in with_disabled(&Config::default()) {
            let problem = setup_problem(&agent, |_| None, home.path());
            assert_eq!(problem.is_some(), agent.name == "aider", "{}", agent.name);
        }
        std::fs::write(home.path().join(".aider.conf.yml"), "model: gpt-5\n").unwrap();
        assert!(ready("", "", ""));
    }

    fn problem(cfg: &Config) -> String {
        account_problems(cfg, |_| None)
            .into_iter()
            .map(|(n, m)| format!("{n}: {m}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn a_like_agent_keeps_the_builtin_command_limits_and_usage_reader() {
        let tmp = tempfile::tempdir().unwrap();
        // An apostrophe in the folder, whatever the temp folder is called.
        let dir = tmp.path().join("claude's work");
        let cfg = account(
            "claude-work",
            &format!("like = \"claude\"\nconfig_dir = '''{}'''", dir.display()),
        );
        assert_eq!(problem(&cfg), "");
        let all = all(&cfg);
        let base = find(&all, "claude");
        let work = find(&all, "claude-work");
        // The whole command, including the safety list, is the built-in one.
        assert_eq!(work.command, base.command);
        assert!(work.command.contains(&"--disallowedTools".to_string()));
        assert!(work.command.contains(&"Bash(git push:*)".to_string()));
        assert_eq!(work.limit_patterns, base.limit_patterns);
        assert!(!work.limit_patterns.is_empty());
        assert_eq!(work.usage, UsageKind::Claude);
        assert_eq!(work.like.as_deref(), Some("claude"));
        let dir = dir.to_string_lossy().into_owned();
        assert_eq!(work.env, [("CLAUDE_CONFIG_DIR".to_string(), dir.clone())]);
        assert_eq!(work.sessions.len(), 1);
        assert_eq!(work.sessions[0].dir, format!("{dir}/projects"));
        assert_eq!(work.sessions[0].exts, ["jsonl"]);
        // The built-in agent next to it is not moved.
        assert!(base.env.is_empty());
        assert_eq!(base.like, None);
    }

    #[test]
    fn a_like_codex_agent_sets_codex_home() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("codex-b").to_string_lossy().into_owned();
        let cfg = account(
            "codex-b",
            &format!(
                "like = \"codex\"\nconfig_dir = '''{dir}'''\nreserve_percent = 30\nweekly_reserve_percent = 15"
            ),
        );
        let all = all(&cfg);
        let b = find(&all, "codex-b");
        assert_eq!(b.command, find(&all, "codex").command);
        assert_eq!(b.usage, UsageKind::Codex);
        assert_eq!(b.env, [("CODEX_HOME".to_string(), dir.clone())]);
        assert_eq!(b.sessions[0].dir, format!("{dir}/sessions"));
        assert_eq!(b.sessions[0].exts, ["jsonl", "zst"]);
        // The other settings of the entry still apply.
        assert_eq!(b.reserve_percent, Some(30.0));
        assert_eq!(b.weekly_reserve_percent, Some(15.0));
    }

    #[test]
    fn a_like_agent_adds_its_own_limit_patterns_to_the_builtin_ones() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''\nlimit_patterns = [\"out of juice\"]",
                tmp.path().display()
            ),
        );
        let all = all(&cfg);
        let work = find(&all, "claude-work");
        let mut expected = find(&all, "claude").limit_patterns;
        expected.push("out of juice".into());
        assert_eq!(work.limit_patterns, expected);
    }

    #[test]
    fn config_dir_starts_with_a_tilde_like_every_other_folder() {
        let cfg = account(
            "claude-work",
            "like = \"claude\"\nconfig_dir = \"~/.claude-work\"",
        );
        assert_eq!(problem(&cfg), "");
        let all = all(&cfg);
        let work = find(&all, "claude-work");
        let expected = util::expand("~/.claude-work")
            .to_string_lossy()
            .into_owned();
        assert_eq!(work.env[0].1, expected);
        assert!(!expected.starts_with('~'));
        assert!(work.sessions[0].dir.starts_with(&expected));
    }

    #[test]
    fn an_account_cannot_replace_the_builtin_command() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''\ncommand = [\"claude\", \"-p\", \"{{prompt}}\"]",
                tmp.path().display()
            ),
        );
        let msg = problem(&cfg);
        assert!(
            msg.contains("command cannot be used with like") && msg.contains("disallowed tools"),
            "{msg}"
        );
        // The entry is not run with the command it names, nor with the built-in one.
        assert!(!all(&cfg).iter().any(|a| a.name == "claude-work"));
        let err = cfg.check_agents().unwrap_err().to_string();
        assert!(err.starts_with("[agents.claude-work] command cannot be used with like"));
        // An empty command names nothing, as for a built-in agent.
        let cfg = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''\ncommand = []",
                tmp.path().display()
            ),
        );
        assert_eq!(problem(&cfg), "");
        assert!(
            find(&all(&cfg), "claude-work")
                .command
                .contains(&"--disallowedTools".to_string())
        );
    }

    #[test]
    fn an_account_reads_sessions_from_its_config_dir_only() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''\nsessions = [\"/elsewhere\"]",
                tmp.path().display()
            ),
        );
        assert!(problem(&cfg).contains("sessions cannot be used with like"));
        let cfg = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''\nsessions = []",
                tmp.path().display()
            ),
        );
        assert_eq!(problem(&cfg), "");
    }

    #[test]
    fn an_unknown_like_is_named_with_the_known_agents() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = account(
            "work",
            &format!(
                "like = \"clod\"\nconfig_dir = '''{}'''",
                tmp.path().display()
            ),
        );
        let msg = problem(&cfg);
        assert!(
            msg.contains("like = \"clod\" is not a built-in agent")
                && msg.contains("claude, codex"),
            "{msg}"
        );
        assert!(!all(&cfg).iter().any(|a| a.name == "work"));
    }

    #[test]
    fn like_needs_an_agent_with_a_home_variable() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = account(
            "gemini-b",
            &format!(
                "like = \"gemini\"\nconfig_dir = '''{}'''",
                tmp.path().display()
            ),
        );
        let msg = problem(&cfg);
        assert!(
            msg.contains("no home folder variable for gemini")
                && msg.contains("CLAUDE_CONFIG_DIR")
                && msg.contains("CODEX_HOME"),
            "{msg}"
        );
        assert!(!all(&cfg).iter().any(|a| a.name == "gemini-b"));
    }

    #[test]
    fn like_needs_a_config_dir_and_config_dir_needs_like() {
        let msg = problem(&account("claude-work", "like = \"claude\""));
        assert!(msg.contains("needs config_dir"), "{msg}");
        let msg = problem(&account("mine", "config_dir = \"~/.mine\""));
        assert!(msg.contains("config_dir needs `like"), "{msg}");
        // Not even with a command of its own.
        let msg = problem(&account(
            "mine",
            "config_dir = \"~/.mine\"\ncommand = [\"mine\"]",
        ));
        assert!(msg.contains("config_dir needs `like"), "{msg}");
        let msg = problem(&account(
            "claude-work",
            "like = \"claude\"\nconfig_dir = \"  \"",
        ));
        assert!(msg.contains("config_dir must name a folder"), "{msg}");
        let msg = problem(&account(
            "claude-work",
            "like = \"claude\"\nconfig_dir = \"relative/dir\"",
        ));
        assert!(msg.contains("must be an absolute folder"), "{msg}");
        // A built-in name cannot be another built-in agent.
        let msg = problem(&account(
            "codex",
            "like = \"claude\"\nconfig_dir = \"~/.claude-b\"",
        ));
        assert!(msg.contains("codex is a built-in agent"), "{msg}");
    }

    #[test]
    fn a_builtin_agent_can_move_its_own_home() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().into_owned();
        let cfg = account("claude", &format!("config_dir = '''{dir}'''"));
        assert_eq!(problem(&cfg), "");
        let all = all(&cfg);
        let claude = find(&all, "claude");
        assert_eq!(claude.env, [("CLAUDE_CONFIG_DIR".to_string(), dir.clone())]);
        assert_eq!(claude.sessions[0].dir, format!("{dir}/projects"));
        assert_eq!(all.iter().filter(|a| a.name == "claude").count(), 1);
    }

    #[test]
    fn two_agents_on_one_folder_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().into_owned();
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{dir}'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{dir}/'''\n"
        ));
        let msg = problem(&cfg);
        assert!(
            msg.starts_with("b: config_dir") && msg.contains("folder a uses too"),
            "{msg}"
        );
        assert!(cfg.check_agents().is_err());
        // Different agents may share a folder name: their files do not mix.
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{dir}'''\n\
             [agents.b]\nlike = \"codex\"\nconfig_dir = '''{dir}'''\n"
        ));
        assert_eq!(problem(&cfg), "");
    }

    #[test]
    fn an_account_cannot_share_the_folder_of_the_builtin_agent() {
        let env = |_: &str| None;
        let cfg = account(
            "claude-work",
            "like = \"claude\"\nconfig_dir = \"~/.claude\"",
        );
        let msg: Vec<_> = account_problems(&cfg, env);
        assert_eq!(msg.len(), 1);
        assert!(msg[0].1.contains("folder claude uses too"), "{msg:?}");
        // The folder `claude` really uses counts, so a moved `CLAUDE_CONFIG_DIR` is seen.
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().into_owned();
        let cfg = account(
            "claude-work",
            &format!("like = \"claude\"\nconfig_dir = '''{dir}'''"),
        );
        assert!(account_problems(&cfg, env).is_empty());
        let moved = |key: &str| (key == "CLAUDE_CONFIG_DIR").then(|| format!("{dir}/"));
        assert_eq!(account_problems(&cfg, moved).len(), 1);
        // With the built-in agent off, its folder is free.
        let cfg = cfg_from(
            "[agents.claude]\nenabled = false\n\
             [agents.claude-work]\nlike = \"claude\"\nconfig_dir = \"~/.claude\"\n",
        );
        assert!(account_problems(&cfg, env).is_empty());
    }

    #[test]
    fn the_picker_of_an_account_is_the_restricted_one_with_its_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''",
                tmp.path().display()
            ),
        );
        let all = all(&cfg);
        let picker = find(&all, "claude-work").picking();
        let cmd = picker.argv("pick");
        assert!(cmd.contains(&"default".to_string()), "{cmd:?}");
        assert!(cmd.contains(&"NotebookEdit".to_string()), "{cmd:?}");
        assert_eq!(picker.env, find(&all, "claude-work").env);
    }

    #[test]
    fn a_missing_config_dir_is_found_out() {
        let tmp = tempfile::tempdir().unwrap();
        let there = account(
            "claude-work",
            &format!(
                "like = \"claude\"\nconfig_dir = '''{}'''",
                tmp.path().display()
            ),
        );
        let over = &there.agents["claude-work"];
        assert_eq!(missing_config_dir("claude-work", over), None);
        let gone = tmp.path().join("nope");
        let cfg = account(
            "claude-work",
            &format!("like = \"claude\"\nconfig_dir = '''{}'''", gone.display()),
        );
        let over = &cfg.agents["claude-work"];
        assert_eq!(
            missing_config_dir("claude-work", over),
            Some(gone.to_string_lossy().into_owned())
        );
        // The agent is still known: the folder can be made by signing in.
        assert!(all(&cfg).iter().any(|a| a.name == "claude-work"));
        // A broken entry has no folder to name.
        let bad = account("claude-work", "like = \"gemini\"\nconfig_dir = \"/x\"");
        assert_eq!(
            missing_config_dir("claude-work", &bad.agents["claude-work"]),
            None
        );
    }

    #[test]
    fn configs_without_accounts_are_unchanged() {
        for cfg in [
            Config::default(),
            cfg_from("[agents.claude]\nreserve_percent = 10\n"),
            cfg_from("[agents.mine]\ncommand = [\"mine\", \"{prompt}\"]\n"),
            cfg_from("[agents.nope]\nenabled = false\n"),
        ] {
            assert!(account_problems(&cfg, |_| None).is_empty());
            assert!(cfg.check_agents().is_ok());
            let all = with_disabled(&cfg);
            assert!(all.iter().all(|a| a.like.is_none() && a.env.is_empty()));
        }
        assert_eq!(with_disabled(&Config::default()).len(), BUILTINS.len());
    }

    #[test]
    fn the_same_folder_written_two_ways_is_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().into_owned();
        let sep = std::path::MAIN_SEPARATOR;
        let spellings = [
            format!("{dir}{sep}."),
            format!("{dir}{sep}sub{sep}.."),
            format!("{dir}{sep}"),
        ];
        std::fs::create_dir(tmp.path().join("sub")).unwrap();
        for other in spellings {
            let cfg = cfg_from(&format!(
                "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{dir}'''\n\
                 [agents.b]\nlike = \"claude\"\nconfig_dir = '''{other}'''\n"
            ));
            assert!(problem(&cfg).contains("folder a uses too"), "{other}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_folder_is_that_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{}'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{}'''\n",
            real.display(),
            link.display()
        ));
        assert!(problem(&cfg).contains("folder a uses too"));
    }

    #[cfg(unix)]
    #[test]
    fn a_backslash_in_a_unix_folder_name_is_part_of_the_name() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_string_lossy().into_owned();
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{base}/x\\y'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{base}/x/y'''\n"
        ));
        assert_eq!(problem(&cfg), "");
    }

    #[test]
    fn a_folder_that_is_not_there_yet_is_compared_without_its_dot_dot_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_string_lossy().into_owned();
        let sep = std::path::MAIN_SEPARATOR;
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{dir}{sep}new'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{dir}{sep}x{sep}..{sep}new'''\n"
        ));
        assert!(problem(&cfg).contains("folder a uses too"));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_to_a_parent_is_that_parent_for_a_folder_not_there_yet() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = tmp.path().join("alias");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{}/new'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{}/new'''\n",
            real.display(),
            link.display()
        ));
        assert!(problem(&cfg).contains("folder a uses too"));
        let cfg = cfg_from(&format!(
            "[agents.a]\nlike = \"claude\"\nconfig_dir = '''{}/one'''\n\
             [agents.b]\nlike = \"claude\"\nconfig_dir = '''{}/two'''\n",
            real.display(),
            link.display()
        ));
        assert_eq!(problem(&cfg), "");
    }

    #[test]
    fn a_config_dir_that_is_a_file_or_has_a_nul_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        std::fs::write(&file, "x").unwrap();
        let cfg = account(
            "claude-work",
            &format!("like = \"claude\"\nconfig_dir = '''{}'''", file.display()),
        );
        assert!(
            problem(&cfg).contains("is a file, not a folder"),
            "{}",
            problem(&cfg)
        );
        let base = tmp.path().to_string_lossy().into_owned().replace('\\', "/");
        let cfg = account(
            "claude-work",
            &format!("like = \"claude\"\nconfig_dir = \"{base}/a\\u0000b\""),
        );
        assert!(problem(&cfg).contains("NUL"), "{}", problem(&cfg));
        assert!(!all(&cfg).iter().any(|a| a.name == "claude-work"));
    }

    #[cfg(unix)]
    #[test]
    fn the_folder_is_kept_as_written_even_with_a_trailing_space_or_backslash() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().to_string_lossy().into_owned();
        for name in ["work ", "work\\"] {
            let dir = format!("{base}/{name}");
            let cfg = account(
                "claude-work",
                &format!("like = \"claude\"\nconfig_dir = '''{dir}'''"),
            );
            let all = all(&cfg);
            let work = find(&all, "claude-work");
            assert_eq!(work.env[0].1, dir);
            assert_eq!(work.sessions[0].dir, format!("{dir}/projects"));
        }
    }

    #[test]
    fn agents_share_a_named_stop_condition_with_tilde_expanded() {
        let cfg = cfg_from(
            r#"
[stops.go]
command = ["python3", "~/.sleepytoken/stop.py"]
[agents.pi]
command = ["pi", "{prompt}"]
stop = "go"
[agents.other]
command = ["other", "{prompt}"]
stop = "go"
"#,
        );
        let agents = all(&cfg);
        for name in ["pi", "other"] {
            let stop = find(&agents, name).stop.clone().unwrap();
            assert_eq!(stop.name, "go");
            assert_eq!(stop.command[0], "python3");
            assert_eq!(
                stop.command[1],
                util::expand("~/.sleepytoken/stop.py")
                    .to_string_lossy()
                    .into_owned()
            );
        }
        assert!(find(&agents, "codex").stop.is_none());
    }

    #[test]
    fn empty_command_returns_empty_argv_instead_of_prompt_as_binary() {
        let mut agent = find(&all(&Config::default()), "claude").clone();
        agent.command.clear();
        agent.path = None;
        assert!(agent.argv("true").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn same_folder_key_resolves_symlink_after_lexical_parent_folding() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        let link = tmp.path().join("link");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let via_dotdot = link.join("nonexistent").join("..");
        assert_eq!(
            same_folder_key(&real.to_string_lossy()),
            same_folder_key(&via_dotdot.to_string_lossy())
        );
    }

    #[test]
    fn gemini_sessions_follow_gemini_cli_home() {
        // Gemini CLI takes `GEMINI_CLI_HOME` as the home folder, so its sessions are in
        // `.gemini/tmp` under it, not in `tmp` right under it.
        let env = |key: &str| (key == "GEMINI_CLI_HOME").then(|| "/work/gemini-home/".to_string());
        assert_eq!(
            moved_home("~/.gemini/tmp", env),
            "/work/gemini-home/.gemini/tmp"
        );
        // Antigravity CLI keeps its transcripts under `~/.gemini` too, but it is not Gemini CLI.
        assert_eq!(
            moved_home("~/.gemini/antigravity-cli/brain", env),
            "~/.gemini/antigravity-cli/brain"
        );
        assert_eq!(moved_home("~/.gemini/tmpx", env), "~/.gemini/tmpx");
        // Unset or empty, the usual folder.
        assert_eq!(moved_home("~/.gemini/tmp", |_| None), "~/.gemini/tmp");
        assert_eq!(
            moved_home("~/.gemini/tmp", |_| Some(" ".into())),
            "~/.gemini/tmp"
        );
    }

    #[cfg(unix)]
    #[test]
    fn moved_home_preserves_trailing_backslash_on_unix() {
        let got = moved_home("~/.claude/projects", |k| {
            (k == "CLAUDE_CONFIG_DIR").then(|| "/work/claude\\".into())
        });
        assert_eq!(got, "/work/claude\\/projects");
        let got_slash = moved_home("~/.claude/projects", |k| {
            (k == "CLAUDE_CONFIG_DIR").then(|| "/work/claude/".into())
        });
        assert_eq!(got_slash, "/work/claude/projects");
    }
}
