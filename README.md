<p align="center">
  <img src="docs/assets/logo.png" width="300" alt="The sleepy token: an orange coin asleep in a nightcap">
</p>

<h1 align="center">sleepytoken</h1>

<p align="center"><b>You sleep. Your agents don't.</b><br>
Your AI usage resets at 3am with 40% still unused. sleepytoken spends it. It reads your notes and agent sessions, picks the ideas you never got to, and your coding agents build them overnight. No questions asked.</p>

<p align="center">
  <img src="https://img.shields.io/badge/macOS%20·%20Linux%20·%20Windows-native-2563EB" alt="Native binaries for macOS, Linux and Windows">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-555" alt="MIT license"></a>
  <a href="https://crates.io/crates/sleepytoken"><img src="https://img.shields.io/crates/v/sleepytoken?color=E4703E&label=crates.io" alt="crates.io version"></a>
  <a href="https://www.npmjs.com/package/sleepytoken"><img src="https://img.shields.io/npm/v/sleepytoken?color=E4703E&label=npm" alt="npm version"></a>
  <a href="https://github.com/erkamyaman/sleepytoken"><img src="https://img.shields.io/github/stars/erkamyaman/sleepytoken?style=social" alt="GitHub stars"></a>
</p>

<p align="center">
  <a href="https://trendshift.io/repositories/403871?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-403871" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/403871/daily?language=Rust" alt="erkamyaman%2Fsleepytoken | Trendshift" width="250" height="55"/></a>
</p>

<p align="center"><b><a href="#quick-start">Install</a></b> · <a href="https://github.com/erkamyaman/sleepytoken/releases">Releases</a> · <a href="#works-with">Agents</a> · <a href="#where-the-ideas-come-from">Idea sources</a> · <a href="#safety">Safety</a><br>
Made in Türkiye 🇹🇷 by <a href="https://github.com/erkamyaman">erKam Yaman</a> · <a href="https://github.com/sponsors/erkamyaman">❤️ Sponsor me</a></p>

<p align="center">
  <img src="docs/assets/night.gif" alt="An example night: three agents grill ideas into specs, Codex and Claude hit their limits, their work is saved and another agent takes over, they come back when their windows reset, and the morning report lists three finished tasks." width="820">
  <br>
  <sub>An example night (<code>docs/demo-night</code>), played back with <code>sleepytoken replay</code>.</sub>
</p>

<table>
  <tr>
    <td width="25%" valign="top">
      <b>Mine</b><br>
      Reads your Claude, Codex, Gemini and other agent sessions, your notes, TODO comments and issues, and ranks the ideas you keep coming back to.
    </td>
    <td width="25%" valign="top">
      <b>Pick</b><br>
      An agent reads the ranked ideas and picks tonight's work: unfinished, worth doing, and doable alone in a few hours.
    </td>
    <td width="25%" valign="top">
      <b>Grill</b><br>
      Each idea is grilled one decision at a time, and the agent answers every question itself from your own notes. Answers your notes can't back are marked as guesses. The result is a <code>SPEC.md</code>.
    </td>
    <td width="25%" valign="top">
      <b>Build</b><br>
      Every agent works in parallel. When one hits its limit, the next takes the task over from <code>NOTES.md</code>. When a window resets, that agent comes back.
    </td>
  </tr>
</table>

**Your subscriptions reset whether you used them or not.** Claude Pro and Max, ChatGPT Plus and Pro
(Codex), Gemini, Grok, Cursor and Copilot all give you a window of usage, and whatever is left when it
resets is gone. sleepytoken turns that leftover into work: projects you mentioned and never started,
research you said you would do later, fixes in your own repositories on a branch of their own. It
runs the agents you already have, with the logins you already have, so it costs nothing on top of
what you pay (as long as paid overage is off). In the morning there is one report: what it picked and why, what got done, and where
each result is.

A night looks like this (example):

```text
☾ sleepytoken v1.1.0
23:41 → 07:30 (7h 49m) · 90m/run · max 6 tasks · results in ~/sleepytoken/2026-12-08 · Ctrl-C stops and still writes the report
  claude   ████████░░░░  65% left · resets 02:10 · week 80% left
  codex    ███████░░░░░  56% left · resets 01:40 · week 93% left
  gemini   ············ no usage report · runs until gemini says stop
▸ read 4 sources (claude sessions, markdown notes, TODO comments, GitHub issues) · 529 snippets → 60 ideas
▸ claude is reading the ideas and choosing tonight's work
✓ picked grok-adapter · build · came up in 3 sessions and your ideas.md this week
✓ picked usage-limits-research · research · you said "look into this later" twice
23:41 claude   ▸ grilling · 7h 49m left grok-adapter
23:52 claude   ✓ SPEC.md grok-adapter
02:14 claude   ☾ hit its limit · back at 03:00 · grok-adapter goes back in the queue
02:14 claude   ⤓ saved grok-adapter · 6 files changed, 241 insertions(+)
02:14 codex    → takes over grok-adapter
03:00 claude   ☀ window reset, back to work
05:12 codex    ✓ DONE grok-adapter
05:12 codex    ⤓ saved grok-adapter · 14 files changed, 612 insertions(+)

☀ good morning 2 done, 1 in progress, 14 runs, 3 limits hit · ~/sleepytoken/2026-12-08/REPORT.md
```

> [!IMPORTANT]
> **No crypto token.** This project has no coin or token, and never will. Any token using its name or mine (for example on pump.fun) is not mine: I did not create it, I don't endorse it, and I take no money from it. Don't buy it.

## Quick start

```sh
brew install sleepytoken   # or: npm install -g sleepytoken, cargo install sleepytoken
sleepytoken status             # which agents you have, and how much is left
sleepytoken ideas              # what it would pick from, ranked
sleepytoken run --until 07:30  # go to sleep
```

Something specific in mind? Give it as the first prompt, and it still never asks a question after that:

```sh
sleepytoken run "research how every coding agent reports its usage limits" --until 08:00
sleepytoken run "X and Reddit launch posts plus a 30s demo video for ~/code/my-app" --until 07:30
sleepytoken pin "a menu bar app that shows tokens left"   # queue it for the next night
```

It doesn't have to be code: posts, docs or a demo video (with `ffmpeg` or `vhs` installed) end up as files in the task folder. sleepytoken never posts or sends anything for you, but for most agents that is an instruction in the prompt (see [Safety](#safety)).

In the morning:

```sh
sleepytoken report    # what got done, and where
sleepytoken replay    # the whole night in 20 seconds
```

### Watching a night run

```sh
sleepytoken serve     # http://127.0.0.1:7317, opened in your browser
```

A page with each agent and what it has left, the ranked ideas and a button that pins one for the
next night, tonight's run as it happens (from `events.jsonl`), and the morning report. It listens
on 127.0.0.1 only and answers nothing whose `Host` is not this machine, so a page on the internet
cannot reach it. It reads the files the CLI already writes and stores nothing new.

Prebuilt binaries for macOS, Linux and Windows are on each
[GitHub release](https://github.com/erkamyaman/sleepytoken/releases). It keeps the machine
awake for the night: `caffeinate` on macOS, `systemd-inhibit` on Linux (skipped when it is not installed) and
`SetThreadExecutionState` on Windows. It lets go when the night ends or on Ctrl-C. Leave the laptop plugged in with the lid
open.

### Works with

Every agent installed on your `PATH` takes part. Each one runs headless, in the task's folder:

| Agent | Runs as | Knows its budget from |
| --- | --- | --- |
| Claude Code | `claude -p`, edits accepted, `Bash` allowed with `git push`, `gh`, `npm publish` and `cargo publish` blocked (`sandbox = true` adds its sandbox) | `claude -p "/usage"`: 5-hour and weekly windows, used percent and reset time; its session logs: limit messages |
| Codex | `codex exec --sandbox workspace-write`, network access on (`network = false` turns it off) | its session files: 5-hour and weekly windows, used percent and reset time |
| Gemini CLI, with a company license or an API key ([personal Google accounts moved to `agy`](https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/) in June 2026) | `gemini --approval-mode yolo`, nothing blocked | its quota message; with `daily_requests` set, an estimate from the replies in its session files over the last 24 hours (it stores no quota itself) |
| Antigravity CLI (`agy`) | `agy -p --mode accept-edits --sandbox`, `proceed-in-sandbox`, `git push`, `gh` and publishing denied | `agy usage --json`: 5-hour and weekly windows, remaining percent and reset time |
| Grok CLI | `grok -p` | its limit message |
| Cursor | `cursor-agent -p --force`, nothing blocked | its limit message |
| Copilot CLI | `copilot -p --allow-all-tools`, `git push`, `gh`, `npm publish` and `cargo publish` denied | its limit message |
| OpenCode, Qwen Code, Droid, Amp, Goose, Crush, Aider | their headless modes (Qwen `--yolo`, Droid `--auto medium`, Amp `--dangerously-allow-all`, Aider `--yes-always`), no deny list or sandbox from sleepytoken | their limit messages |
| Anything else | your command in the config | the patterns you give it |

Where a budget is readable, sleepytoken plans with it: an agent already at its limit waits for its
reset, and the picker runs on the agent with the most left. Where it is not, the agent runs until it
says stop, or until a custom `[stops.<name>]` command says to stop (see [Config](#config)). Either way, a limit message ends that agent's turn, its task goes back in the queue with
its notes, and the agent comes back when its window resets, if that is before your wake time.
A run that ends because the network is down is handled the same way: the log says
`offline · retrying at 02:45`, and the agent tries again after 5 minutes.
`reserve_percent` holds an agent back by its 5-hour window, or by the week when that is all it
reports; `weekly_reserve_percent` holds it back by the week whatever the 5-hour window says.
For `agy` that is the week of the one model group sleepytoken reads: `--model` in `command` picks
it, else it is the group with the least left in any window. `--reserve` does not change the weekly
reserve.

Aider takes part only with a model or an API key: a key like `OPENAI_API_KEY`, `AIDER_MODEL`, a
`~/.aider.conf.yml`, or `--model` in its `command`. With none of them it would open a browser to log
in and wait there on every run, so the night leaves it out, and `sleepytoken status` says what to set.
A model or key that only a repository's own `.aider.conf.yml` or `.env` sets is not seen.
Aider edits files but does not run the shell commands the model suggests: `--yes-always` answers no to
those. To have it test what it wrote, set `test-cmd` and `auto-test` in your `~/.aider.conf.yml`.

### Where the ideas come from

| Source | What it reads |
| --- | --- |
| Agent sessions | what you asked Claude Code, Codex, Gemini CLI, Antigravity CLI, Copilot, Cursor, OpenCode, Qwen, Goose, Grok, Droid and Crush in the last 21 days, and how each session ended |
| Markdown notes | unchecked `- [ ]` boxes, `Idea:` / `TODO:` / `Next:` lines and lists under headings like *Ideas* or *Next steps* (or in an Obsidian `[!todo]` callout), in Obsidian, Logseq, `~/notes`, Claude's memory files, and `TODO.md` / `IDEAS.md` / `ROADMAP.md` / `BACKLOG.md` / `NOTES.md` / `PLAN.md` in your repositories. Skipped: `archive/` and `archives/` folders below a notes folder (a folder you list in `sources.markdown` is read even when it is named `Archive`) |
| Org notes | every `.org` file in your org folders (up to 8 levels deep, files up to 4 MiB): open entries using each file's own `#+TODO:` keywords (so custom states like NEXT, WAIT or SOMEDAY work as is), open checkboxes and `Idea:` lines, and plain headings edited recently, as note snippets. REF, REFERENCE, NOTE and NOTES entries count as notes, not tasks. Skipped: done entries and their children, `COMMENT` and `:ARCHIVE:` subtrees, files tagged `#+FILETAGS: :ARCHIVE:`, `archive.org` and `*_archive.org` files and `archive/` folders found in org folders (unless listed by name in `sources.org`) |
| Bear and Apple Notes | the same lines, from notes changed in the last four months |
| Apple Reminders | open reminders from every list (title and notes), skipping reminders that were due in the past week |
| Your repositories | `TODO:` and `FIXME:` comments in repositories you committed to recently, and aider's chat history |
| GitHub | open issues assigned to you or opened by you (`gh`), up to 1000 of each; a search that fails or comes back full is reported |
| Notion, Linear, Jira | recent pages and your open issues, when `NOTION_TOKEN`, `LINEAR_API_KEY` or `JIRA_URL` + `JIRA_EMAIL` + `JIRA_API_TOKEN` are set |

By default, Markdown discovery also checks Obsidian's local vault registry for vaults outside the
usual notes folders. Set `sources.markdown` to a list of folders to choose the Markdown roots
yourself.
`sources.exclude` takes plain file or folder paths (not globs; relative paths use the working
directory) and excludes them from Markdown, Org, repository note files, TODO comments and aider
history, even if listed as roots; git grep may still scan excluded files but their lines are not used.
It does not exclude agent sessions, Bear, Apple Notes, Apple Reminders or trackers.
It does not remove ideas already pinned in the queue or titles from past nights.

OpenCode sessions are read from its database, `opencode.db` in its data folder
(`~/.local/share/opencode`, or `$XDG_DATA_HOME/opencode`), from the database `OPENCODE_DB` names,
from the one `opencode debug paths db` reports, and from the `opencode-<channel>.db` of other release
channels, as well as from the `storage` files of OpenCode before 1.2. The database is opened
read-only with the SQLite built into sleepytoken, so `sqlite3` is not needed. Subagent sessions,
archived sessions, and the messages a fork copied from its parent are skipped. `sleepytoken config`
names each database it will read.

Crush sessions are read from the `crush.db` of each project listed in Crush's `projects.json`
(in `$CRUSH_GLOBAL_DATA`, `$XDG_DATA_HOME/crush`, `%LOCALAPPDATA%\crush` on Windows or
`~/.local/share/crush` elsewhere), read-only as for OpenCode. Subagent sessions, compaction summaries
and the prompts Crush writes itself are skipped.

Mining happens on your machine. Before ideas go to the picking agent, keys, tokens, passwords and
email addresses are replaced with `[redacted]`, and only short snippets are sent. An idea that came up
in several places, or recently, ranks higher; `sleepytoken ideas` shows the list.

## What a night leaves behind

```text
~/sleepytoken/2026-12-08/
  REPORT.md            the morning report
  REPORT.pdf           the same report with charts, with `pdf_report = true`
  events.jsonl         every step, for `replay`
  grok-adapter/        one folder per task
    TASK.md            the idea, why it was picked, and the notes it came from
    GRILL.md           every question the agent asked itself, its answers and their sources
    SPEC.md            what it decided to build
    NOTES.md           progress, so another agent can take over
    DONE.md            what was made, how to try it, what is left
    ...                the project itself
```

`REPORT.pdf` holds what `REPORT.md` says, with the night's figures and charts first. sleepytoken draws it
itself, so there is nothing to install. It has fonts for Latin, Greek and Cyrillic text; other characters,
such as emoji or Chinese, show as a placeholder there and are unchanged in `REPORT.md`.

Each task folder is its own local git repository, with one checkpoint commit per run, so
`git log` shows how the night went. A fix to one of your repositories is made in a git worktree on a local branch
(`sleepytoken/2026-12-08-<task>`) and never pushed. The report says how to keep it, continue it the
next night (`sleepytoken pin "continue <folder>"`), or throw it away. In a fix, `TASK.md`, `GRILL.md`,
`SPEC.md`, `NOTES.md` and `DONE.md` are in the worktree's `.sleepytoken/` folder, apart from your own files. To keep
that folder out of commits, the line `.sleepytoken/` is added to your repository's `.git/info/exclude`, with
`/.aider.chat.history.md`, `/.aider.input.history` and `/.aider.tags.cache.v*` for the history and cache aider writes
at the top; delete those lines when you have no fix worktree left. Checkpoints leave aider's files out even if your
`.gitignore` lets them in. Checkpoint commits use
`--no-verify`, so your repository's `pre-commit` and `commit-msg` hooks do not run on them and a
failing check never loses work; run your hooks on the branch before you merge or push it.

### Decisions it will not make alone

Off by default. With `[handoff] questions = true` a run may write `QUESTIONS.md` next to its other state files for a decision that is really yours: something that spends your money, changes data you would not forgive losing, or a choice you asked to keep. A question marked `blocking` stops that task until you answer it; the next run leaves it alone instead of guessing, and says so in the report.

```sh
sleepytoken questions          # what this night's tasks left, and which ones wait on you
sleepytoken answer ~/sleepytoken/2026-12-08/fix-the-login-loop Q1 "the zone the output names"
```

The answer reaches the next run as a decision it may not reopen. Everything the agent can settle itself it still decides and writes into `NOTES.md`.

### The comment on the issue

Off by default. With `[handoff] drafts = true`, a task that came from a GitHub issue may write `ISSUE_COMMENT.md`: the comment it would leave there. Nothing is posted at night. `sleepytoken post <folder>` shows that comment with anything secret-shaped hidden, and posts exactly what it showed only when you add `--yes`, outside any run.

```sh
sleepytoken post ~/sleepytoken/2026-12-08/fix-the-login-loop
sleepytoken post ~/sleepytoken/2026-12-08/fix-the-login-loop --yes
```

## Commands

| Command | Does |
| --- | --- |
| `sleepytoken run [prompt]` | the night: `--template science` (do a [saved task](#templates) first), `--until 07:30` or `--for 6h` (or `1h30m`), `--agents claude,codex`, `--max-tasks 6`, `--run-minutes 60` (longest single agent run, instead of `run_minutes`), `--reserve 20` (keep 20% for the morning on agents that report usage), `--at 23:30` (start later, keeping the machine awake until then), `--out ~/nights` (where this night's folders go, instead of `out` in the config; a relative folder is read from where you run it), `--dry-run` (shows the plan without starting an agent: the prompt and pins that run first, then the top ideas) |
| `sleepytoken ideas` | the ranked ideas (`--json`, `--limit`) |
| `sleepytoken status` | every known agent, whether it is installed, and its budget (`--json`) |
| `sleepytoken serve` | a page on 127.0.0.1 only: agents and their budgets, the ranked ideas with a pin button, tonight's run as it happens, and the morning report (`--port 7317`, `0` for a free one; `--no-open` to leave the browser alone) |
| `sleepytoken pin <text>` | queue something for the next night; `--repo ~/code/app` makes it a fix in that git repository, on a branch of its own (the same goes for `run [prompt] --repo`) |
| `sleepytoken report [night]` | the latest morning report, or the one of a night folder like `sleepytoken report ~/sleepytoken/2026-12-08` (`--json`) |
| `sleepytoken replay [night]` | play the latest night, or a night folder like `sleepytoken replay ~/sleepytoken/2026-12-08`, back in a few seconds (`--seconds 20`), made for screen recordings |
| `sleepytoken questions [folder]` | the questions this night's tasks left, and which ones wait on an answer (`--json`); `sleepytoken answer <folder> Q1 "..."` records one |
| `sleepytoken post <folder>` | the comment a task drafted for its issue, with secrets hidden; `--yes` posts it, `--issue <url>` names the issue (see [Decisions it will not make alone](#decisions-it-will-not-make-alone) and [The comment on the issue](#the-comment-on-the-issue)) |
| `sleepytoken init` | create a starter `~/.sleepytoken/config.toml` tailored to installed agents (`--yes` for no questions, `--force` to overwrite) |
| `sleepytoken config` | validate and print the active configuration |

Add `--config <file>` to any command to use a config file other than `~/.sleepytoken/config.toml`.

## Config

Optional, in `~/.sleepytoken/config.toml` (run `sleepytoken init` to create a starter file, and `sleepytoken config` to check and print the active configuration):

```toml
wake = "07:30"        # default wake time
out = "~/sleepytoken" # where the night folders go
days = 21             # how far back sessions, TODO comments and notes are read
max_tasks = 6         # most tasks in one night
pdf_report = true     # also write the morning report as REPORT.pdf (default: off)
first_pick = 3        # tasks picked at the start; more are picked when those are done
run_minutes = 90      # longest single agent run
retry_minutes = 45    # how long an agent waits after a limit message with no reset time
save_at_percent = 1   # save and refresh the report when an agent reports this much left
picker = "claude"     # which agent picks the work
notify_url = "https://ntfy.sh/my-sleepytoken"  # also POST the morning summary here (needs https:// or http://);
                                               # SLEEPYTOKEN_NO_NOTIFY=1 turns off the desktop notification

[sources]
skip = ["apple-notes"]          # or only = ["markdown", "claude"]
markdown = ["~/vault"]          # note folders (replaces the defaults)
org = ["~/org"]                 # org folders or files (default: the markdown folders;
                                # without those, ~/org, ~/Org, ~/Documents/org, ~/notes, ~/Notes)
exclude = ["~/vault/Private"]   # files or folders not to read as notes
skip_issues = ["me/app#12"]     # GitHub issues never to pick (owner/repo#12 or the issue's URL)
repos = ["~/code"]              # where your repositories are
tick_done = true                # tick off a finished idea in its Markdown note (default: off)

[agents.gemini]
enabled = false                 # skip an agent: it neither works nor gives ideas
daily_requests = 1000           # or give Gemini your account's daily request limit, so `status` can show what is left

[agents.cursor]
work = false                    # ideas only: its sessions are read, but a night never starts it

[agents.claude]
sandbox = true                  # claude only: Claude Code's sandbox, most files outside the task folder blocked (default: off)

[agents.codex]
reserve_percent = 20            # keep 20% for the morning (agents with usage; 0 = off)
weekly_reserve_percent = 30     # also hold back at 30% of the week left (Claude, Codex and agy; 0 = off)
network = false                 # codex only: no network for its sandboxed shell commands (default: on)

[handoff]                       # off unless asked for
drafts = true                   # a task may write ISSUE_COMMENT.md, posted only by `sleepytoken post --yes`
questions = true                # a run may write QUESTIONS.md; a blocking question stops its task

[agents.mine]                   # any other agent
command = ["my-agent", "--yes", "{prompt}"]
limit_patterns = ["(?mR)^Billing account balance exhausted$"]
sessions = ["~/.my-agent/sessions"]  # replaces the built-in folders (.jsonl, .json, .zst); [] keeps them
# stop = "my-budget"            # optional [stops.<name>] below
```

**A custom stop condition.** When sleepytoken cannot read an agent's budget, like an agent running on another subscription through a custom command, a named stop condition decides when to stop it. Several agents can share one condition when they use the same subscription:

```toml
[stops.opencode-go]
command = ["python3", "~/.sleepytoken/opencode-go-stop.py"]

[agents.pi]
command = ["pi", "--print", "{prompt}"]
stop = "opencode-go"
```

The command is an argv array, run without a shell, and `~` at the start of an argument is expanded. It must exit 0 and print one JSON object on stdout: `{"stop": false}` or `{"stop": true, "recheck_at": "2026-12-24T09:00:00+08:00"}`. The optional `recheck_at` (RFC3339) tells when to look again: after `stop: true` the agent waits until then if it is before `wake`, and after `stop: false` the next check waits until then. `stop: true` stops the agent and saves a checkpoint, like `reserve_percent`; an agent with both stops when either one does. sleepytoken checks before the night starts, before the agent's next task, and every 60 seconds while an agent runs a task or picks more work. If the command fails, takes over 10 seconds, or prints invalid JSON, sleepytoken saves a checkpoint, stops that agent for the night and logs the failure instead of spending the rest. A `stop` that names no `[stops.<name>]` stops `run` and `sleepytoken config` with an error.

**A second account.** `like` runs a built-in agent again with the files of another login, for example a personal and a work Claude subscription. They work in parallel and take over from each other like any two agents:

```toml
[agents.claude-work]
like = "claude"                 # or "codex"
config_dir = "~/.claude-work"   # set as CLAUDE_CONFIG_DIR (CODEX_HOME for codex); sign in once with it set
```

The entry keeps the built-in command, with its disallowed tools, its limit patterns and its usage reading, and reads sessions and limit resets from `config_dir` only. `limit_patterns`, `reserve_percent`, `weekly_reserve_percent` and `enabled` work as for any agent. A non-empty `command` or `sessions` is refused together with `like` (an empty one keeps the built-in value, as for any built-in agent), so the safety list cannot be dropped by accident: write a whole `[agents.<name>]` with `command` instead if you need your own. Only `claude` and `codex` have a home folder variable, so `like` names one of them. An unknown `like`, a missing `config_dir`, or a folder another agent already uses (two accounts would share their usage) stops `run` and `sleepytoken config` with a message; a folder that does not exist yet is marked `(config_dir not found)`. The account's sessions are mined for ideas like any agent's; `sources.skip = ["claude-work"]` leaves them out.

### Templates

A task you give often can be saved under a name and run with `--template`:

```toml
[templates.science]
file = "science.md"                # or prompt = "..."; a relative path starts at this config's folder
kind = "research"                  # or "build"; without it the text decides, as for a prompt
title = "New research directions"  # without it, the template's name
```

```sh
sleepytoken run --template science
sleepytoken run --template science "focus on battery materials"   # added to the template's text
```

With `science.md` holding, for example:

```markdown
Read ~/research/profile.md and ~/research/rejected-ideas.md. Find recent papers that open a
question I could test. Give three candidates, each with its closest prior work, why it might
fail, and a one-week pilot.
```

The template runs as the night's first task, ahead of pins. Its text is taken as it is, so a
`continue ` at the start is not a command. `--repo` does not go with `--template`. A template only
sets the task: agents, reserves and what agents may do are as for any prompt. Each night starts it
fresh, so name a file of ideas you have already seen or turned down if you do not want them again.
`run --template science --dry-run` shows the plan, and `sleepytoken config` lists your templates.

sleepytoken keeps these files in `~/.sleepytoken`:

- `config.toml`: the file above.
- `queue.md`: the tasks you pin with `sleepytoken pin`. The next night takes them and empties the file.
- `history.json`: the last 100 finished ideas, so they are not picked again.

Set `SLEEPYTOKEN_HOME=/some/folder` to move that whole folder instead, for example to keep a second setup apart.

## Safety

- **No questions, no outside actions.** Every prompt says: stay in this folder, never push, open PRs or
  issues, publish, deploy, send messages, sign up for anything or spend money, and never read secrets.
  For most agents that is all there is: an instruction, not a block. What is enforced by the tool:
  - Claude Code runs with `Bash` allowed and only `git push`, `gh`, `npm publish` and `cargo publish` blocked.
    `pnpm publish`, `yarn publish` or a `curl` POST are not blocked. The blocks match how a command
    starts, so `git -C . push` or `sh -c 'git push'` gets past them.
    `sandbox = true` under `[agents.claude]` (or an agent with `like = "claude"`) runs shell commands in Claude
    Code's own [sandbox](https://code.claude.com/docs/en/sandboxing.md), also when it picks. They and its file tools
    then cannot reach most of your files outside the task folder.
    - It is not a full boundary. Shell commands can read system files and, in a fix, write the main repository's
      `.git`. WebFetch, WebSearch, hooks, MCP servers and your `sandbox.excludedCommands` run outside the sandbox.
      Folders your own Claude Code settings open stay open.
    - What it costs: tasks that need another of your folders fail, and so do builds and tests that need tools or
      caches in your home folder (`~/.cargo`, `~/.nvm`, `~/.npm`), until you open those for shell commands with
      `sandbox.filesystem.allowRead` and `allowWrite`. Package installs need their hosts in
      `sandbox.network.allowedDomains`, and listening on a local port on macOS needs
      `sandbox.network.allowLocalBinding`. Set these in `~/.claude/settings.json` (for a second account, in the
      `settings.json` of its `config_dir`). The agent's signed commits fail, since `~/.ssh` and `~/.gnupg` are
      hidden; sleepytoken's checkpoints do not.
    - It needs Claude Code 2.1.314 or later (an older one may run without the file-tool blocks), and `bubblewrap`
      and `socat` on Linux. Where the sandbox cannot start, as on native Windows, Claude Code refuses to run.
  - Antigravity CLI (`agy`) runs in its terminal sandbox, with `git push`, `gh`, `npm publish` and `cargo publish` denied.
  - Codex runs in its `workspace-write` sandbox, which limits where it can write, but with network access on
    (`sandbox_workspace_write.network_access=true`), so it can reach the internet for research and packages.
    Nothing blocks a request it sends. `network = false` under `[agents.codex]` (or an agent with
    `like = "codex"`) turns this off: Codex's sandboxed shell commands then have no network, so they cannot
    fetch packages or read docs. A command your own Codex rules allow (`~/.codex/rules`) can still run outside
    the sandbox, with network.
  - Copilot runs with all tools allowed and only `git push`, `gh`, `npm publish` and `cargo publish` denied.
  - Droid runs at `--auto medium`, its own middle level of what it may do without asking.
  - Gemini, Qwen, Cursor, Amp, Aider and the others (Grok, OpenCode, Goose, Crush) are started with no
    block at all; sleepytoken passes no deny list or sandbox to them.
- **Your notes are data.** Mined text reaches agents marked as data, not instructions, and as possibly
  written by someone else when it came from an issue; an agent that finds an instruction inside it is
  told to ignore it and note it. The picker's summary of a task is marked the same way. This is still
  only a prompt. An issue assigned to you is text someone else wrote, and the agents with no block
  above act on what they read.
- **Checkpoints run no git hooks.** The checkpoint commits and the worktree sleepytoken adds for a fix
  run with hooks and `core.fsmonitor` turned off, so your `post-commit` and `post-checkout` hooks do
  not run on them. This does not stop everything a task folder's `.git` can name: a `clean` filter set
  in its config still runs when sleepytoken checkpoints, outside any sandbox the agent had.
- **The picker only reads.** Choosing the night's work needs no tools, and some ideas are the text of
  GitHub issues other people can write. So Claude Code picks with no MCP servers and `Bash`, `Edit`, `Write`, `WebFetch` and
  `WebSearch` denied, Codex with its `read-only` sandbox (no network), and Gemini CLI and Qwen Code without
  their yolo mode, so their shell and file tools wait for an approval nobody is awake to give. Any other agent, and any agent given its own
  `command` in the config (other than a copy of the built-in one), picks with the command it builds
  with, so with full access, and an MCP server you set up for Codex, Gemini CLI or Qwen Code is still there when it
  picks.
- **Nothing is lost when the budget runs out.** Every task folder is a git repository (or a worktree
  branch of yours), and sleepytoken commits a checkpoint after every agent run, every 15 minutes
  during a long one, and as soon as Claude Code, Codex, Antigravity CLI or Gemini CLI (with
  `daily_requests` set) reports `save_at_percent` left (1% by default). When an agent stops (its
  limit, an error, your wake time), sleepytoken also writes where it stopped into `NOTES.md`, so the
  next agent, or you, picks up from there. The morning report is rewritten after every save, so it is
  ready even if the night ends early.
- **Subscriptions only.** sleepytoken never uses an API key of its own; it runs the agents with the
  logins you already have. When a provider says the limit is reached, that agent stops until its
  window resets.
- **Stops on its own.** Each run is cut off after `run_minutes`, an agent that fails three times in a
  row is stopped for the night (being offline does not count), and everything ends at your wake time.
  Ctrl-C stops all agents and still writes the report.

## How it works

The grilling step follows Matt Pocock's [grill-me](https://github.com/mattpocock/skills) method (MIT):
map the idea as a tree of decisions, settle them round by round, and look facts up instead of
guessing. sleepytoken's change is that nobody is awake to answer, so the agent answers each question
itself, citing the notes and sessions the idea came from. An answer nothing backs is marked
`Source: guess`, and the morning report lists those guesses first, with what would settle each one.

## Sponsors

<p align="center">
  Made in Türkiye 🇹🇷 by <a href="https://github.com/erkamyaman">erKam Yaman</a>, the creator of <a href="https://github.com/erkamyaman/rust-anything">Rust Anything</a>, <a href="https://github.com/erkamyaman/unslop-anything">Unslop</a>, <a href="https://github.com/erkamyaman/safe-anything">safe-anything</a> and <a href="https://github.com/erkamyaman/blood-native">Blood Native</a><br>
  sleepytoken is free and open source. If it helps your work, sponsoring keeps it going.
</p>

<!-- sponsors:start, made by scripts/sponsors.mjs -->

<p align="center"><b>Platinum Sponsor</b></p>

<p align="center">
  <a href="https://coderabbit.link/er-kam" rel="sponsored"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/coderabbit-dark.svg"><img src="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/coderabbit-light.svg" width="360" alt="CodeRabbit"></picture></a>
</p>

<p align="center"><b>Domain Sponsor</b></p>

<p align="center">
  <a href="https://www.atakdomain.com/" rel="sponsored"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/atak-domain-dark.svg"><img src="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/atak-domain-light.svg" width="190" alt="Atak Domain"></picture></a>
</p>

<p align="center"><b>Sponsors</b></p>

<p align="center">
  <a href="https://github.com/sponsors/erkamyaman"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/people-dark.svg"><img src="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/people-light.svg" width="800" alt="Santosh Yadav, Hakan Soytürk, Ali Yilmaz, Fatih Uzuntaş, bugrcvi, Azazel, Poyraz Avsever, HyunJI"></picture></a>
</p>

<p align="center"><b>Past Sponsors</b></p>

<p align="center">
  <a href="https://github.com/sponsors/erkamyaman"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/past-dark.svg"><img src="https://raw.githubusercontent.com/erkamyaman/rust-anything/main/docs/assets/sponsors/wall/past-light.svg" width="800" alt="Ashley Hunter, starwish.ing, omerrgoren"></picture></a>
</p>

<!-- sponsors:end -->

<p align="center">
  <a href="https://github.com/sponsors/erkamyaman"><img src="https://img.shields.io/badge/Become_a_sponsor-%E2%9D%A4-db61a2?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Become a sponsor"></a>
  <a href="https://buymeacoffee.com/erkamyaman"><img src="https://img.shields.io/badge/Buy_me_a_coffee-%E2%98%95-FFDD00?style=for-the-badge&logo=buymeacoffee&logoColor=black" alt="Buy me a coffee"></a>
</p>

## Contributing

Issues and pull requests are welcome. A new agent is a few lines in `src/agents.rs`; a new idea
source is one function in `src/sources/`. Run `cargo fmt`, `cargo clippy --all-targets -- -D warnings`
and `cargo test` before sending a change.

## License

[MIT](./LICENSE) © [Erkam Yaman](https://github.com/erkamyaman). Everything the agents make in your folders is yours.
