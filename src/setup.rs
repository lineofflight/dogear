//! `dogear setup`: adds Dogear to each agent on PATH, Claude Code, Codex,
//! Antigravity and Pi, the Herdr mod when Herdr is here, and the Rex action
//! when Rex is, one line each. Claude Code also gets `dogear status` as its
//! status line, unless it has one. Run again, it changes nothing. A target
//! that fails says why, and the rest still run. `dogear setup --refresh`,
//! which `dogear upgrade` runs with the new binary, updates only the mod,
//! the Antigravity plugin, the Pi extension and the Rex action, where
//! they're installed.

use crate::herdr;
use serde_json::Value;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

pub enum Outcome {
    SetUp,
    AlreadySetUp,
    NotFound,
}

/// What a target is asked to do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Add Dogear, unless it's there.
    Setup,
    /// After an upgrade, update what is installed, never adding Dogear
    /// where it isn't: someone who removed it keeps it removed.
    Refresh,
}

macro_rules! agy_file {
    ($name:literal) => {
        ($name, include_str!(concat!("../integrations/agy/", $name)))
    };
}

/// The Antigravity plugin's files, as `integrations/agy/` has them, but
/// for its README: a rule alone, as the server is registered beside it.
pub const AGY_FILES: [(&str, &str); 2] = [agy_file!("plugin.json"), agy_file!("rules/AGENTS.md")];

/// The server in Codex's config: the Herdr terminal passed on, so the
/// mirror works, and the pane, so `dogear status` finds the session
/// there, and the tools approved, which `codex exec` otherwise refuses to
/// call.
pub const CODEX_TABLE: &str = r#"[mcp_servers.dogear]
command = "dogear"
args = ["mcp"]
env_vars = ["HC_TERMINAL_ID", "REX_BLOCK", "TMUX_PANE", "ZELLIJ_PANE_ID"]
default_tools_approval_mode = "approve"
"#;

/// Claude Code's status line, as its `settings.json` has it once set up:
/// the dogears of the session, which Claude Code names on stdin.
pub const STATUS_LINE: &str = r#""statusLine": { "type": "command", "command": "dogear status" }"#;

/// What to run in a status line.
const STATUS: &str = "dogear status";

/// The Pi extension, as `integrations/pi/dogear.ts` has it, which
/// registers the server with the session's id.
pub const PI_EXTENSION: &str = include_str!("../integrations/pi/dogear.ts");

/// The Rex action, as `integrations/rex/dogear.lua` has it, which opens
/// the dogears over the window once `init.lua` loads it.
pub const REX_ACTION: &str = include_str!("../integrations/rex/dogear.lua");

type Target = (&'static str, fn() -> Result<Outcome, String>, &'static str);

const TARGETS: [Target; 6] = [
    ("Claude Code", claude, ""),
    ("Codex", codex, ""),
    ("Antigravity", || agy(Mode::Setup), ""),
    ("Pi", || pi(Mode::Setup), ""),
    (
        "Herdr",
        || herdr::setup(Mode::Setup),
        r#"; open it once on each layout you use: herdr-app do mod.open '{"name":"dogear"}'"#,
    ),
    (
        "Rex",
        || rex(Mode::Setup),
        r#"; add require("dogear") and rex.bind("shift+cmd+o", "dogear") to init.lua, then run: rex config reload"#,
    ),
];

/// Sets up every target, a line each; false if any failed.
pub fn run() -> bool {
    let mut ok = true;
    for (name, set_up, next) in TARGETS {
        match set_up() {
            Ok(Outcome::SetUp) => say(&format!("{name}: set up{next}")),
            Ok(Outcome::AlreadySetUp) => say(&format!("{name}: already set up")),
            Ok(Outcome::NotFound) => say(&format!("{name}: not found")),
            Err(e) => {
                ok = false;
                eprintln!("{name}: failed: {e}");
            }
        }
    }
    ok
}

/// Updates the Antigravity plugin, the Pi extension, the Herdr mod and the
/// Rex action where they're installed, to this binary's, saying nothing but
/// what failed; false if any did. Claude Code and Codex only point at
/// `dogear mcp`, so they need nothing. Nothing live is reloaded: Herdr
/// loads the new files the next time it opens the mod, and Rex the next
/// time it reads its config.
pub fn refresh() -> bool {
    let agy = agy(Mode::Refresh).map_err(|e| eprintln!("Antigravity: failed: {e}"));
    let pi = pi(Mode::Refresh).map_err(|e| eprintln!("Pi: failed: {e}"));
    let herdr = herdr::setup(Mode::Refresh).map_err(|e| eprintln!("Herdr: failed: {e}"));
    let rex = rex(Mode::Refresh).map_err(|e| eprintln!("Rex: failed: {e}"));
    agy.is_ok() && pi.is_ok() && herdr.is_ok() && rex.is_ok()
}

/// Prints a line to stdout, a reader that went away aside.
pub(crate) fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

/// Prints `text` to stdout as it is, a reader that went away aside.
pub(crate) fn print(text: &str) {
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

/// The executable `name` on PATH, as a shell would find it.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|file| {
            fs::metadata(file)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}

/// Runs `bin` with `args`, for its stdout, or, when it fails, what it
/// said, on one line.
fn run_cli(bin: &Path, args: &[&str]) -> Result<String, String> {
    let name = bin.file_name().unwrap_or(bin.as_os_str()).to_string_lossy();
    let out = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run {}: {e}", bin.display()))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let said = [&out.stderr, &out.stdout]
        .into_iter()
        .map(|text| {
            String::from_utf8_lossy(text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| out.status.to_string());
    Err(format!("{name} {} failed: {said}", args.join(" ")))
}

/// Claude Code: `dogear mcp` registered user-wide, and `dogear status` as
/// its status line where it has none. `claude mcp add` refuses a name its
/// user config already has, which leaves that alone. A status line of the
/// user's own is left as it is, with a line on how to add the dogears to
/// it.
fn claude() -> Result<Outcome, String> {
    let Some(bin) = on_path("claude") else {
        return Ok(Outcome::NotFound);
    };
    let args = [
        "mcp", "add", "--scope", "user", "dogear", "--", "dogear", "mcp",
    ];
    let added = match run_cli(&bin, &args) {
        Ok(_) => true,
        Err(e) if e.contains("already exists") => false,
        Err(e) => return Err(e),
    };
    let settings = claude_dir()
        .ok_or("no home directory to find Claude Code's in")?
        .join("settings.json");
    let lined = match status_line(&settings)? {
        StatusLine::Ours => false,
        StatusLine::Other => {
            say(&format!(
                "Claude Code: your status line is left as it is; to show dogears in it, pipe its input to: {STATUS}"
            ));
            false
        }
        StatusLine::Unset(text) => {
            add_status_line(&settings, text.as_deref())?;
            true
        }
    };
    Ok(if added || lined {
        Outcome::SetUp
    } else {
        Outcome::AlreadySetUp
    })
}

/// Claude Code's config directory: `$CLAUDE_CONFIG_DIR`, else `~/.claude`.
pub(crate) fn claude_dir() -> Option<PathBuf> {
    env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".claude")))
}

/// What Claude Code's settings say of its status line.
pub(crate) enum StatusLine {
    /// It runs `dogear status`, alone or among other things.
    Ours,
    /// It runs something else.
    Other,
    /// There is none: the settings' text, if there are settings.
    Unset(Option<String>),
}

/// The status line in the settings at `file`, which must be a JSON object
/// if there at all.
pub(crate) fn status_line(file: &Path) -> Result<StatusLine, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(StatusLine::Unset(None)),
        Err(e) => return Err(format!("can't read {}: {e}", file.display())),
    };
    if text.trim().is_empty() {
        return Ok(StatusLine::Unset(None));
    }
    let settings: Value =
        serde_json::from_str(&text).map_err(|e| format!("can't read {}: {e}", file.display()))?;
    let Some(settings) = settings.as_object() else {
        return Err(format!("{} holds no JSON object", file.display()));
    };
    Ok(match settings.get("statusLine") {
        None => StatusLine::Unset(Some(text)),
        Some(line) if line["command"].as_str().is_some_and(|c| c.contains(STATUS)) => {
            StatusLine::Ours
        }
        Some(_) => StatusLine::Other,
    })
}

/// Adds `STATUS_LINE` to the settings at `file`, whose `text` has none:
/// as the object's last key, in the file's own indentation, every other
/// byte left as it was. Written in place, so settings linked in from
/// elsewhere stay linked, and only once the result reads as the same
/// settings with the status line added.
fn add_status_line(file: &Path, text: Option<&str>) -> Result<(), String> {
    let added = match text {
        None => format!("{{\n  {STATUS_LINE}\n}}\n"),
        Some(text) => {
            let end = text.rfind('}').unwrap_or(text.len());
            let (body, rest) = (text[..end].trim_end(), &text[end..]);
            // The indentation of the first key, on a line of its own.
            let indent = text
                .lines()
                .skip(1)
                .find(|line| line.trim_start().starts_with('"'))
                .map(|line| &line[..line.len() - line.trim_start().len()])
                .unwrap_or("  ");
            let comma = if body.ends_with('{') { "" } else { "," };
            format!("{body}{comma}\n{indent}{STATUS_LINE}\n{rest}")
        }
    };
    let before: Value = text
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_else(|| Value::Object(Default::default()));
    let mut after: Value = serde_json::from_str(&added).unwrap_or_default();
    let line = after
        .as_object_mut()
        .and_then(|after| after.remove("statusLine"));
    if line.is_none_or(|line| line["command"] != STATUS) || after != before {
        return Err(format!(
            "can't add the status line to {}; add it yourself: {STATUS_LINE}",
            file.display()
        ));
    }
    file.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(file, added))
        .map_err(|e| format!("can't write {}: {e}", file.display()))
}

/// Codex: `CODEX_TABLE` appended to its config, as `codex mcp add` can't
/// say either of its last two lines, unless Codex has a `dogear` server
/// already. If Codex can't read the config after, it is put back.
fn codex() -> Result<Outcome, String> {
    let Some(bin) = on_path("codex") else {
        return Ok(Outcome::NotFound);
    };
    if codex_has_dogear(&bin)? {
        return Ok(Outcome::AlreadySetUp);
    }
    let home = env::var_os("CODEX_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".codex")))
        .ok_or("no home directory to find Codex's in")?;
    let file = home.join("config.toml");
    let before = match fs::read(&file) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(format!("can't read {}: {e}", file.display())),
    };
    let mut text = String::new();
    if let Some(before) = before.as_deref().filter(|text| !text.is_empty()) {
        if !before.ends_with(b"\n") {
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str(CODEX_TABLE);
    // Appended in place, so a config linked in from elsewhere stays linked.
    fs::create_dir_all(&home)
        .and_then(|()| fs::OpenOptions::new().create(true).append(true).open(&file))
        .and_then(|mut config| config.write_all(text.as_bytes()))
        .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    let read = codex_has_dogear(&bin).and_then(|has| {
        has.then_some(Outcome::SetUp)
            .ok_or_else(|| format!("Codex did not find the server added to {}", file.display()))
    });
    if read.is_err() {
        let put_back = match &before {
            Some(before) => fs::OpenOptions::new()
                .write(true)
                .open(&file)
                .and_then(|config| config.set_len(before.len() as u64)),
            None => fs::remove_file(&file),
        };
        put_back.map_err(|e| format!("can't put back {}: {e}", file.display()))?;
    }
    read
}

pub(crate) fn codex_has_dogear(bin: &Path) -> Result<bool, String> {
    let listed = run_cli(bin, &["mcp", "list", "--json"])?;
    let servers: Value = serde_json::from_str(&listed)
        .map_err(|e| format!("can't read what codex mcp list --json printed: {e}"))?;
    Ok(servers
        .as_array()
        .is_some_and(|servers| servers.iter().any(|server| server["name"] == "dogear")))
}

/// Antigravity: `dogear mcp` registered as a server of its own, and the
/// plugin built in, installed and enabled, unless the installed one is the
/// same and enabled already. A server there already keeps its settings,
/// and setup only turns it on. A refresh updates only an enabled plugin, as
/// installing would enable one turned off, and adds the server only if
/// there is none: the plugin brought its own once, which goes with the
/// update.
fn agy(mode: Mode) -> Result<Outcome, String> {
    let Some(bin) = on_path("agy") else {
        return Ok(Outcome::NotFound);
    };
    let plugin = agy_plugin(&bin)?;
    let enabled = plugin.is_some_and(|plugin| plugin.enabled);
    if mode == Mode::Refresh && !enabled {
        return Ok(Outcome::NotFound);
    }
    let current = plugin.is_some_and(|plugin| plugin.current);
    // The server first: should it fail, an old plugin still brings its own.
    let server_changed = match agy_server(&bin)? {
        None => {
            run_cli(&bin, &["mcp", "add", "dogear", "dogear", "mcp"])?;
            true
        }
        Some(false) if mode == Mode::Setup => {
            run_cli(&bin, &["mcp", "enable", "dogear"])?;
            true
        }
        Some(_) => false,
    };
    if current && enabled {
        return Ok(if server_changed {
            Outcome::SetUp
        } else {
            Outcome::AlreadySetUp
        });
    }
    if !current {
        install_agy(&bin)?;
    }
    run_cli(&bin, &["plugin", "enable", "dogear"])?;
    Ok(Outcome::SetUp)
}

/// Antigravity's `dogear` plugin, as installed.
#[derive(Clone, Copy)]
pub(crate) struct AgyPlugin {
    pub(crate) enabled: bool,
    /// Whether its files are this binary's, with no server of its own
    /// left from when the plugin brought one.
    pub(crate) current: bool,
}

/// Antigravity's `dogear` plugin, `None` without one.
pub(crate) fn agy_plugin(bin: &Path) -> Result<Option<AgyPlugin>, String> {
    let listed = run_cli(bin, &["plugin", "list", "--json"])?;
    let plugins: Value = serde_json::from_str(&listed)
        .map_err(|e| format!("can't read what agy plugin list --json printed: {e}"))?;
    let plugin = plugins
        .as_array()
        .and_then(|plugins| plugins.iter().find(|plugin| plugin["name"] == "dogear"));
    Ok(plugin.map(|plugin| AgyPlugin {
        enabled: plugin["enabled"] == true,
        current: plugin["path"].as_str().map(Path::new).is_some_and(|dir| {
            same_files(dir, &AGY_FILES) && !dir.join("mcp_config.json").exists()
        }),
    }))
}

/// Whether Antigravity's `dogear` server is enabled, `None` without one.
/// `agy mcp list` has no `--json`, only a table: name, type, status,
/// command.
pub(crate) fn agy_server(bin: &Path) -> Result<Option<bool>, String> {
    let listed = run_cli(bin, &["mcp", "list"])?;
    Ok(listed.lines().find_map(|line| {
        let mut columns = line.split_whitespace();
        (columns.next() == Some("dogear")).then(|| columns.nth(1) != Some("disabled"))
    }))
}

/// Whether `dir` has each of `files` as it is.
pub(crate) fn same_files(dir: &Path, files: &[(&str, &str)]) -> bool {
    files.iter().all(|(name, text)| {
        fs::read(dir.join(name)).is_ok_and(|on_disk| on_disk == text.as_bytes())
    })
}

/// `agy plugin install` from a copy of the plugin in a temporary folder,
/// which agy copies into its own. The folder is made fresh, with a random
/// name, for this user alone, so nothing planted in a shared temporary
/// folder is written through or installed; it goes when this returns.
fn install_agy(bin: &Path) -> Result<(), String> {
    let staged = tempfile::Builder::new()
        .prefix("dogear-setup-")
        .tempdir()
        .map_err(|e| format!("can't make a temporary folder: {e}"))?;
    let plugin = staged.path().join("dogear");
    for (name, text) in AGY_FILES {
        let file = plugin.join(name);
        fs::create_dir_all(file.parent().unwrap_or(&plugin))
            .and_then(|()| fs::write(&file, text))
            .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    }
    let plugin = plugin.to_string_lossy();
    run_cli(bin, &["plugin", "install", &plugin]).map(drop)
}

/// Pi: the extension built in, in its `extensions` folder, unless the one
/// there is the same or a link, most likely to a checkout, which is left
/// alone. A refresh updates only a file already there. A `dogear` server in
/// Pi's `mcp.json` wins over the extension's but gets no session id, so
/// setup points it out, leaving it as it is.
fn pi(mode: Mode) -> Result<Outcome, String> {
    if mode == Mode::Setup && on_path("pi").is_none() {
        return Ok(Outcome::NotFound);
    }
    let home = pi_home().ok_or("no home directory to find Pi's in")?;
    let (dir, name) = (home.join("extensions"), "dogear.ts");
    let file = dir.join(name);
    if mode == Mode::Refresh && fs::symlink_metadata(&file).is_err() {
        return Ok(Outcome::NotFound);
    }
    let config = home.join("mcp.json");
    if mode == Mode::Setup && has_dogear_server(&config) {
        say(&format!(
            "Pi: {} has a dogear server, used in place of the extension's; remove it to keep a ledger per session",
            config.display()
        ));
    }
    if herdr::is_symlink(&file) || same_files(&dir, &[(name, PI_EXTENSION)]) {
        return Ok(Outcome::AlreadySetUp);
    }
    fs::create_dir_all(&dir)
        .and_then(|()| herdr::write(&dir, name, PI_EXTENSION))
        .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    Ok(Outcome::SetUp)
}

/// Pi's home: `$PI_CODING_AGENT_DIR`, a leading `~` expanded as Pi does,
/// else `~/.pi/agent`.
pub(crate) fn pi_home() -> Option<PathBuf> {
    let Some(dir) = env::var_os("PI_CODING_AGENT_DIR").filter(|dir| !dir.is_empty()) else {
        return env::home_dir().map(|home| home.join(".pi").join("agent"));
    };
    let dir = PathBuf::from(dir);
    match dir.strip_prefix("~") {
        Ok(rest) => env::home_dir().map(|home| home.join(rest)),
        Err(_) => Some(dir),
    }
}

/// Whether the `mcp.json` at `config` defines a `dogear` server; false if
/// it can't be read.
pub(crate) fn has_dogear_server(config: &Path) -> bool {
    fs::read(config)
        .ok()
        .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
        .is_some_and(|config| config["mcpServers"]["dogear"].is_object())
}

/// Rex: the action built in, beside its `init.lua`, unless the one there is
/// the same or a link, most likely to a checkout, which is left alone. A
/// refresh updates only a file already there. `init.lua`, which has to load
/// it, is the user's to change.
fn rex(mode: Mode) -> Result<Outcome, String> {
    if mode == Mode::Setup && !rex_found() {
        return Ok(Outcome::NotFound);
    }
    let dir = rex_dir().ok_or("no home directory to find Rex's config in")?;
    let name = "dogear.lua";
    let file = dir.join(name);
    if mode == Mode::Refresh && fs::symlink_metadata(&file).is_err() {
        return Ok(Outcome::NotFound);
    }
    if herdr::is_symlink(&file) || same_files(&dir, &[(name, REX_ACTION)]) {
        return Ok(Outcome::AlreadySetUp);
    }
    fs::create_dir_all(&dir)
        .and_then(|()| herdr::write(&dir, name, REX_ACTION))
        .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    Ok(Outcome::SetUp)
}

/// Whether Rex is here: on PATH, around this command, or by its config
/// directory.
pub(crate) fn rex_found() -> bool {
    on_path("rex").is_some()
        || env::var_os("REX_BLOCK").is_some_and(|id| !id.is_empty())
        || rex_dir().is_some_and(|dir| dir.exists())
}

/// Rex's config file, where `rex config` looks for it: `$REX_CONFIG`, else
/// `rex/init.lua` in `$XDG_CONFIG_HOME` or `~/.config`.
pub(crate) fn rex_config() -> Option<PathBuf> {
    let set = |var| {
        env::var_os(var)
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    };
    set("REX_CONFIG").or_else(|| {
        set("XDG_CONFIG_HOME")
            .or_else(|| env::home_dir().map(|home| home.join(".config")))
            .map(|config| config.join("rex").join("init.lua"))
    })
}

/// The directory of Rex's config file, where it finds what that requires.
pub(crate) fn rex_dir() -> Option<PathBuf> {
    rex_config()?.parent().map(Path::to_path_buf)
}

/// Whether the Rex config at `init` requires `dogear` on a line that isn't
/// commented out; false if it can't be read.
pub(crate) fn rex_init_loads_dogear(init: &Path) -> bool {
    fs::read_to_string(init).is_ok_and(|text| {
        text.lines().any(|line| {
            let code = line.split("--").next().unwrap_or_default();
            let code: String = code.split_whitespace().collect();
            [
                r#"require("dogear")"#,
                "require('dogear')",
                r#"require"dogear""#,
                "require'dogear'",
            ]
            .iter()
            .any(|call| code.contains(call))
        })
    })
}
