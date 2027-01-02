//! Every test runs `sleepytoken` with a home folder of its own, so that it neither reads nor
//! writes the home of whoever runs the tests.

use std::path::Path;
use std::process::Command;

/// `sleepytoken` with `home` as its home folder and none of the user's variables that point
/// elsewhere. A test may set them again.
pub fn sleepytoken(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sleepytoken"));
    // Windows finds the home folder without reading `HOME`, so a debug build has a variable
    // of its own. `USERPROFILE` moves `AppData` there.
    cmd.env("SLEEPYTOKEN_TEST_HOME", home)
        .env("HOME", home)
        .env("USERPROFILE", home);
    for var in [
        "SLEEPYTOKEN_HOME",
        "CLAUDE_CONFIG_DIR",
        "CODEX_HOME",
        "GEMINI_CLI_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "JIRA_API_TOKEN",
        "LINEAR_API_KEY",
        "NOTION_TOKEN",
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
    ] {
        cmd.env_remove(var);
    }
    cmd
}
