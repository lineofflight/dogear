//! `dogear doctor`: what this install is and where it stands, a line
//! each: the binary and whether a newer release is known, where ledgers
//! are kept, the terminal and whose dogears a command here would read,
//! where the user sees them, and how each agent and terminal is set up.
//! It changes nothing, and asks the agents only what `dogear setup` asks
//! before it adds anything.

use crate::ledger::{self, now};
use crate::setup::{self, PI_EXTENSION, REX_ACTION, StatusLine, on_path, same_files, say};
use crate::store::{self, PANE_VARS};
use crate::workspace::short;
use crate::{herdr, status, upgrade};
use serde_json::Value;
use std::{env, fs};

/// Prints the report.
pub fn run() {
    say(&format!("dogear {}", env!("CARGO_PKG_VERSION")));
    say(&format!("binary: {}", binary()));
    say(&format!("update: {}", update()));
    let path = |path: Option<std::path::PathBuf>| match path {
        Some(path) => path.display().to_string(),
        None => "none, without a home directory".into(),
    };
    say(&format!("state: {}", path(store::state_dir())));
    let workspace = env::current_dir()
        .ok()
        .map(|dir| store::workspace_root(&dir));
    say(&format!("workspace: {}", path(workspace)));
    say(&format!("terminal: {}", terminal()));
    say(&format!("scope: {}", scope()));
    say(&format!("surface: {}", surface()));
    say("");
    let targets = [
        ("Claude Code", claude()),
        ("Codex", codex()),
        ("Antigravity", agy()),
        ("Pi", pi()),
        ("Herdr", herdr_mod()),
        ("Rex", rex()),
    ];
    for (name, state) in targets {
        say(&format!("{name}: {state}"));
    }
}

/// Where the binary is, and who installed it.
fn binary() -> String {
    let kind = if upgrade::by_homebrew() {
        "Homebrew"
    } else {
        "standalone"
    };
    match upgrade::exe() {
        Ok(exe) => format!("{} ({kind})", exe.display()),
        Err(e) => format!("not found: {e}"),
    }
}

/// Whether a newer release is known, and how that is known.
fn update() -> String {
    if upgrade::by_homebrew() {
        return "Homebrew's to make: brew upgrade dogear".into();
    }
    if let Some(tag) = upgrade::available() {
        return format!("{tag} is available: dogear upgrade");
    }
    match upgrade::checked() {
        _ if upgrade::off() => "none known, and checks are off (DOGEAR_NO_UPDATE)".into(),
        Some(at) => format!("none known, checked {}", ago(at)),
        None => "none known, not checked yet: dogear upgrade --check".into(),
    }
}

/// How long ago `at` was, as a person says it.
fn ago(at: u64) -> String {
    match ledger::age(at, now()).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

/// The terminals this runs in, by what each names its pane or tab.
fn terminal() -> String {
    let mut found: Vec<String> = store::terminal_from_env()
        .map(|id| format!("Herdr {id}"))
        .into_iter()
        .collect();
    for (var, kind) in PANE_VARS {
        let id = env::var(var).ok().filter(|id| !id.trim().is_empty());
        let name = match kind {
            "rex" => "Rex",
            "tmux" => "tmux",
            _ => "Zellij",
        };
        found.extend(id.map(|id| format!("{name} {}", id.trim())));
    }
    if found.is_empty() {
        "plain".into()
    } else {
        found.join(", ")
    }
}

/// Whose dogears a command run here reads and changes.
fn scope() -> String {
    match (store::session_from_env(), store::terminal_from_env()) {
        (Some(id), _) => {
            let agent = store::agent_from_env().unwrap_or_else(|| "agent".into());
            format!("session {} ({agent})", short(&id))
        }
        (None, Some(terminal)) => {
            format!("every session in this workspace, and terminal {terminal}'s label")
        }
        (None, None) => "every session in this workspace, and the workspace's own ledger".into(),
    }
}

/// Where the user sees their dogears besides an agent's replies.
fn surface() -> String {
    let mut found = Vec::new();
    if store::terminal_from_env().is_some() {
        found.push("Herdr".to_string());
    }
    if status::declared() {
        found.push("the agent's own (DOGEAR_SURFACE)".into());
    }
    if let Some(at) = status::seen() {
        let stale = if status::ambient() || !found.is_empty() {
            ""
        } else {
            ", too long to count"
        };
        found.push(format!("a status line, last run {}{stale}", ago(at)));
    }
    if status::ambient() {
        found.join(", ")
    } else {
        found.push("none, so an agent's reply says when it changed the ledger".into());
        found.join("; ")
    }
}

/// What went wrong asking an agent, as a state.
fn unknown(e: String) -> String {
    format!("can't tell: {e}")
}

fn claude() -> String {
    if on_path("claude").is_none() {
        return "not found".into();
    }
    // Where `claude mcp add --scope user` keeps its servers.
    let config = match env::var_os("CLAUDE_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        Some(dir) => Some(std::path::PathBuf::from(dir)),
        None => env::home_dir(),
    };
    let registered = config
        .and_then(|dir| fs::read(dir.join(".claude.json")).ok())
        .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
        .is_some_and(|config| config["mcpServers"]["dogear"].is_object());
    let server = if registered {
        "server registered"
    } else {
        "server not registered"
    };
    let line = match setup::claude_dir().map(|dir| setup::status_line(&dir.join("settings.json"))) {
        Some(Ok(StatusLine::Ours)) => "status line set".into(),
        Some(Ok(StatusLine::Other)) => "status line is another command".into(),
        Some(Ok(StatusLine::Unset(_))) => "no status line".into(),
        Some(Err(e)) => unknown(e),
        None => "no home directory".into(),
    };
    format!("{server}, {line}")
}

fn codex() -> String {
    let Some(bin) = on_path("codex") else {
        return "not found".into();
    };
    match setup::codex_has_dogear(&bin) {
        Ok(true) => "server registered".into(),
        Ok(false) => "server not registered".into(),
        Err(e) => unknown(e),
    }
}

fn agy() -> String {
    let Some(bin) = on_path("agy") else {
        return "not found".into();
    };
    let server = match setup::agy_server(&bin) {
        Ok(Some(true)) => "server registered".into(),
        Ok(Some(false)) => "server disabled".into(),
        Ok(None) => "server not registered".into(),
        Err(e) => unknown(e),
    };
    let plugin = match setup::agy_plugin(&bin) {
        Ok(Some(plugin)) => {
            let enabled = if plugin.enabled {
                "enabled"
            } else {
                "disabled"
            };
            let current = if plugin.current { "" } else { ", out of date" };
            format!("plugin {enabled}{current}")
        }
        Ok(None) => "plugin not installed".into(),
        Err(e) => unknown(e),
    };
    format!("{server}, {plugin}")
}

fn pi() -> String {
    let Some(home) = setup::pi_home() else {
        return "no home directory".into();
    };
    let dir = home.join("extensions");
    let file = dir.join("dogear.ts");
    let extension = if herdr::is_symlink(&file) {
        "extension linked"
    } else if same_files(&dir, &[("dogear.ts", PI_EXTENSION)]) {
        "extension installed"
    } else if file.exists() {
        "extension out of date"
    } else if on_path("pi").is_none() {
        return "not found".into();
    } else {
        "extension not installed"
    };
    let config = home.join("mcp.json");
    if setup::has_dogear_server(&config) {
        format!(
            "{extension}, but {} has a dogear server, used in its place",
            config.display()
        )
    } else {
        extension.into()
    }
}

fn herdr_mod() -> String {
    let Ok(home) = herdr::home() else {
        return "no home directory".into();
    };
    let dir = home.join("mods").join("dogear");
    if herdr::is_symlink(&dir) {
        "mod linked".into()
    } else if same_files(&dir, &herdr::FILES) {
        "mod installed".into()
    } else if dir.exists() {
        "mod out of date".into()
    } else if home.exists() || herdr::herdr_app().is_some() {
        "mod not installed".into()
    } else {
        "not found".into()
    }
}

/// The action, and the block this runs in, which `dogear status` finds a
/// session by.
fn rex() -> String {
    if !setup::rex_found() {
        return "not found".into();
    }
    let (Some(init), Some(dir)) = (setup::rex_config(), setup::rex_dir()) else {
        return "no home directory".into();
    };
    let file = dir.join("dogear.lua");
    let unloaded = if setup::rex_init_loads_dogear(&init) {
        ""
    } else {
        ", not loaded in init.lua"
    };
    let action = if herdr::is_symlink(&file) {
        format!("action linked{unloaded}")
    } else if same_files(&dir, &[("dogear.lua", REX_ACTION)]) {
        format!("action installed{unloaded}")
    } else if file.exists() {
        "action out of date".into()
    } else {
        "action not installed".into()
    };
    let block = env::var("REX_BLOCK").unwrap_or_default();
    match block.trim() {
        "" => action,
        id => format!("{action}, block {id}"),
    }
}
