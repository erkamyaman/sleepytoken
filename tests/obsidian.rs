#![cfg(unix)]

mod common;

use std::path::Path;

use serde_json::json;

fn idea_texts(home: &Path, config: &Path) -> Vec<String> {
    let output = common::sleepytoken(home)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("xdg"))
        .env("SLEEPYTOKEN_HOME", home.join("state"))
        .env("PATH", home.join("no-programs"))
        .args(["--config"])
        .arg(config)
        .args(["ideas", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice::<Vec<serde_json::Value>>(&output.stdout)
        .unwrap()
        .iter()
        .map(|item| item["text"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn obsidian_vault_registry_respects_explicit_markdown_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let vault = home.join("unusual location").join("Vault 日記");
    let manual = home.join("custom notes");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
    std::fs::create_dir_all(&manual).unwrap();
    std::fs::write(
        vault.join("ideas.md"),
        "Idea: Add an archive export button\n",
    )
    .unwrap();
    std::fs::write(
        vault.join(".obsidian/hidden.md"),
        "Idea: Ignore hidden vault metadata\n",
    )
    .unwrap();
    std::fs::write(
        manual.join("ideas.md"),
        "Idea: Add a report settings page\n",
    )
    .unwrap();
    let registry = json!({
        "vaults": {
            "saved": { "path": vault, "open": false },
            "duplicate": { "path": vault },
            "relative": { "path": "." },
            "removed": { "path": home.join("deleted vault") },
            "malformed": { "path": 17 },
            "regular_file": { "path": vault.join("ideas.md") }
        }
    });
    for config_dir in [home.join("Library/Application Support"), home.join("xdg")] {
        let obsidian = config_dir.join("obsidian");
        std::fs::create_dir_all(&obsidian).unwrap();
        std::fs::write(obsidian.join("obsidian.json"), registry.to_string()).unwrap();
    }
    let config = home.join("config.toml");
    std::fs::write(
        &config,
        "[sources]\nonly = ['markdown']\nrepos = ['missing']\n",
    )
    .unwrap();
    let discovered = idea_texts(home, &config);
    assert_eq!(discovered.len(), 1);
    assert!(discovered[0].contains("Add an archive export button"));

    std::fs::write(
        &config,
        format!(
            "[sources]\nonly = ['markdown']\nrepos = ['missing']\nmarkdown = ['{}']\n",
            manual.display()
        ),
    )
    .unwrap();
    let explicit = idea_texts(home, &config);
    assert_eq!(explicit.len(), 1);
    assert!(explicit[0].contains("Add a report settings page"));
}
