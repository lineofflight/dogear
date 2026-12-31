//! `dogear setup`, and `dogear setup --refresh`, run with its own home, no `XDG_*` variables, and mock
//! agent CLIs on PATH that keep what they're told in that home, the way
//! the real ones do theirs, so nothing of the user's agents, Herdr or
//! ledgers is read or written.

use dogear::setup::{AGY_FILES, CODEX_TABLE, PI_EXTENSION, REX_ACTION};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// The plugin in this checkout.
const AGY_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/integrations/agy");

/// The Pi extension's folder in this checkout.
const PI_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/integrations/pi");

/// The Rex action in this checkout.
const REX_SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/integrations/rex/dogear.lua");

/// The Herdr mod in this checkout.
const MOD_SOURCE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/integrations/herdr/mods/dogear"
);

const XDG: [&str; 6] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "XDG_BIN_HOME",
];

/// Where the agents keep their config, which `dogear setup` must not
/// take from the user's environment.
const AGENT_HOMES: [&str; 6] = [
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "PI_CODING_AGENT_DIR",
    "HERDR_APP_HOME",
    "HERDR_APP_BIN",
    "REX_CONFIG",
];

/// What names a pane, a surface or a color, which a test sets itself.
const PANES: [&str; 6] = [
    "HC_TERMINAL_ID",
    "REX_BLOCK",
    "TMUX_PANE",
    "ZELLIJ_PANE_ID",
    "DOGEAR_SURFACE",
    "NO_COLOR",
];

/// `claude mcp add`, refusing a name its user config has, as the real
/// one does.
const CLAUDE: &str = r#"
if [ "$*" != "mcp add --scope user dogear -- dogear mcp" ]; then
  echo "unexpected: $*" >&2
  exit 2
fi
config="${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json"
if [ -e "$config" ]; then
  echo "MCP server dogear already exists in user config" >&2
  exit 1
fi
mkdir -p "$(dirname "$config")"
echo '{"mcpServers":{"dogear":{"command":"dogear","args":["mcp"]}}}' >"$config"
echo "Added stdio MCP server dogear with command: dogear mcp to user config"
"#;

/// `codex mcp list --json`, reading the config as Codex does, enough to
/// fail on a table extending an inline one.
const CODEX: &str = r#"
config=${CODEX_HOME:-$HOME/.codex}/config.toml
if [ "$*" != "mcp list --json" ]; then
  echo "unexpected: $*" >&2
  exit 2
fi
if grep -q '^mcp_servers = {' "$config" 2>/dev/null &&
  grep -q '^\[mcp_servers\.' "$config"; then
  echo "Error: failed to load bootstrap configuration" >&2
  echo "Caused by: cannot extend value of type inline table with a dotted key" >&2
  exit 1
fi
if grep -qx '\[mcp_servers\.dogear\]' "$config" 2>/dev/null; then
  echo '[{"name":"dogear","enabled":true}]'
else
  echo '[]'
fi
"#;

/// `agy plugin`, copying a plugin into its own folder as the real one
/// does, enabled, and `agy mcp`, printing what agy 1.6.4 does but keeping
/// its servers a line each: name, status, command.
const AGY: &str = r#"
plugins=$HOME/.gemini/config/plugins
servers=$HOME/.gemini/config/mcp_servers
case "$1 $2" in
  "mcp list")
    if [ -s "$servers" ]; then
      echo "NAME   TYPE   STATUS    COMMAND/URL"
      while read -r name status command; do
        printf '%-5s  stdio  %-8s  %s\n' "$name" "$status" "$command"
      done <"$servers"
    else
      echo "No MCP servers configured."
    fi
    ;;
  "mcp add")
    shift 2
    name=$1
    shift
    mkdir -p "$HOME/.gemini/config"
    touch "$servers"
    kept=$(grep -v "^$name " "$servers")
    { [ -z "$kept" ] || echo "$kept"; echo "$name enabled $*"; } >"$servers"
    echo "Added MCP server \"$name\" (stdio)"
    ;;
  "mcp enable")
    changed=$(sed "s/^$3 disabled /$3 enabled /" "$servers")
    echo "$changed" >"$servers"
    echo "Enabled MCP server \"$3\""
    ;;
  "plugin list")
    if [ -d "$plugins/dogear" ]; then
      enabled=false
      [ ! -e "$plugins/.dogear-enabled" ] || enabled=true
      printf '[{"name":"dogear","enabled":%s,"version":"0.2.0","path":"%s"}]\n' "$enabled" "$plugins/dogear"
    else
      echo '[]'
    fi
    ;;
  "plugin install")
    [ -f "$3/plugin.json" ] || { echo "Error: no plugin.json in $3" >&2; exit 1; }
    mkdir -p "$plugins"
    rm -rf "$plugins/dogear"
    cp -R "$3" "$plugins/dogear"
    touch "$plugins/.dogear-enabled"
    echo "  [ok]    dogear"
    ;;
  "plugin enable")
    [ -d "$plugins/$3" ] || { echo "Error: plugin \"$3\" not found or invalid" >&2; exit 1; }
    touch "$plugins/.dogear-enabled"
    ;;
  *)
    echo "unexpected: $*" >&2
    exit 2
    ;;
esac
"#;

struct Env {
    dir: TempDir,
}

impl Env {
    fn new() -> Env {
        let env = Env {
            dir: tempfile::tempdir().unwrap(),
        };
        for dir in ["home", "bin", "mocks", "tmp"] {
            fs::create_dir_all(env.path(dir)).unwrap();
        }
        env.mock("claude", CLAUDE);
        env.mock("codex", CODEX);
        env.mock("agy", AGY);
        env.mock("pi", "exit 1");
        env.mock("herdr-app", "");
        env.mock("rex", "exit 1");
        env.mock(
            "failing-claude",
            "echo 'Error: config is locked' >&2\nexit 1",
        );
        env
    }

    /// The same, with these mocks on PATH.
    fn with(names: &[&str]) -> Env {
        let env = Env::new();
        for name in names {
            env.put_on_path(name, name);
        }
        env
    }

    fn put_on_path(&self, mock: &str, name: &str) {
        fs::copy(self.path("mocks").join(mock), self.path("bin").join(name)).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn home(&self) -> PathBuf {
        self.path("home")
    }

    /// A mock that logs its calls, then runs `body`.
    fn mock(&self, name: &str, body: &str) {
        let path = self.path("mocks").join(name);
        let log = self.path(&format!("{name}.log"));
        fs::write(
            &path,
            format!("#!/bin/sh\necho \"$*\" >>'{}'\n{body}\n", log.display()),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The lines a mock was called with.
    fn calls(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.path(&format!("{name}.log")))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn codex_config(&self) -> PathBuf {
        self.home().join(".codex/config.toml")
    }

    fn agy_plugin(&self) -> PathBuf {
        self.home().join(".gemini/config/plugins/dogear")
    }

    fn agy_servers(&self) -> PathBuf {
        self.home().join(".gemini/config/mcp_servers")
    }

    /// Antigravity with the plugin as it was when it brought the server,
    /// installed and enabled, and `servers` of its own.
    fn with_old_agy_plugin(servers: &str) -> Env {
        let env = Env::with(&["agy"]);
        fs::create_dir_all(env.agy_plugin().join("rules")).unwrap();
        for (name, text) in [
            ("plugin.json", "{\"version\":\"0.0.1\"}"),
            ("mcp_config.json", "{\"mcpServers\":{}}"),
            ("rules/AGENTS.md", "read the dogear_dogear server's\n"),
        ] {
            fs::write(env.agy_plugin().join(name), text).unwrap();
        }
        fs::write(env.agy_plugin().with_file_name(".dogear-enabled"), "").unwrap();
        fs::write(env.agy_servers(), servers).unwrap();
        env
    }

    fn pi_extension(&self) -> PathBuf {
        self.home().join(".pi/agent/extensions/dogear.ts")
    }

    /// Rex's config directory.
    fn rex_dir(&self) -> PathBuf {
        self.home().join(".config/rex")
    }

    fn rex_action(&self) -> PathBuf {
        self.rex_dir().join("dogear.lua")
    }

    fn herdr_home(&self) -> PathBuf {
        self.home().join(".config/herdr-app")
    }

    fn mod_dir(&self) -> PathBuf {
        self.herdr_home().join("mods/dogear")
    }

    /// `dogear setup <args>`, with only the mocks and the system's tools
    /// on PATH.
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = self.dogear(&["setup"]);
        cmd.args(args);
        cmd
    }

    /// Claude Code's settings.
    fn settings(&self) -> PathBuf {
        self.home().join(".claude/settings.json")
    }

    /// What `dogear doctor` prints of how each agent is set up: the
    /// lines after the blank one.
    fn doctor(&self) -> String {
        let out = self.dogear(&["doctor"]).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert!(out.stderr.is_empty(), "{}", stderr(&out));
        let text = String::from_utf8(out.stdout).unwrap();
        text.split_once("\n\n").unwrap().1.to_string()
    }

    /// `dogear <args>`, the same way.
    fn dogear(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dogear"));
        cmd.args(args)
            .current_dir(self.dir.path())
            .env("HOME", self.home())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("TMPDIR", self.path("tmp"))
            .env("DOGEAR_NO_UPDATE", "1")
            .env_remove("CLAUDE_JOB_DIR");
        for var in XDG
            .iter()
            .chain(&AGENT_HOMES)
            .chain(&dogear::store::SESSION_VARS)
            .chain(&PANES)
        {
            cmd.env_remove(var);
        }
        cmd
    }

    fn run(&self) -> Output {
        self.command(&[]).output().unwrap()
    }

    /// What `dogear setup` printed, having succeeded.
    fn ok(&self) -> String {
        let out = self.run();
        assert!(
            out.status.success(),
            "dogear setup failed: {}{}",
            String::from_utf8_lossy(&out.stdout),
            stderr(&out)
        );
        assert!(out.stderr.is_empty(), "{}", stderr(&out));
        String::from_utf8(out.stdout).unwrap()
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Every file and link under `dir`, with its contents or target.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(next) = dirs.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&path).unwrap();
                files.insert(path, target.into_os_string().into_encoded_bytes());
            } else if meta.is_dir() {
                dirs.push(path);
            } else {
                let contents = fs::read(&path).unwrap();
                files.insert(path, contents);
            }
        }
    }
    files
}

const HERDR_SET_UP: &str = r#"Herdr: set up; open it with "Dogear: Show" in the command palette, or bind a key in keys.json: "cmd-shift-o": "mod.open:dogear""#;

const REX_SET_UP: &str = r#"Rex: set up; add require("dogear") and rex.bind("shift+cmd+o", "dogear") to init.lua, then run: rex config reload"#;

/// The server as `dogear setup` registers it, in the mock's file.
const AGY_SERVER: &str = "dogear enabled dogear mcp\n";

fn agy_servers(env: &Env) -> String {
    fs::read_to_string(env.agy_servers()).unwrap()
}

fn assert_agy_installed(env: &Env) {
    assert!(
        !env.agy_plugin().join("mcp_config.json").exists(),
        "the plugin brings a server of its own"
    );
    for (name, _) in AGY_FILES {
        assert_eq!(
            fs::read(env.agy_plugin().join(name)).unwrap(),
            fs::read(Path::new(AGY_SOURCE).join(name)).unwrap(),
            "{name} differs from the checkout's"
        );
    }
}

fn assert_mod_installed(env: &Env) {
    for (name, _) in dogear::herdr::FILES {
        assert_eq!(
            fs::read(env.mod_dir().join(name)).unwrap(),
            fs::read(Path::new(MOD_SOURCE).join(name)).unwrap(),
            "{name} differs from the checkout's"
        );
    }
}

#[test]
fn the_built_in_plugin_files_are_the_plugin_s_files() {
    let mut on_disk = Vec::new();
    let mut dirs = vec![PathBuf::from(AGY_SOURCE)];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                let name = path.strip_prefix(AGY_SOURCE).unwrap();
                on_disk.push(name.to_string_lossy().into_owned());
            }
        }
    }
    on_disk.retain(|name| name != "README.md");
    on_disk.sort();
    let mut built_in: Vec<String> = AGY_FILES.iter().map(|(name, _)| name.to_string()).collect();
    built_in.sort();
    assert_eq!(built_in, on_disk);
}

/// The checkout's extension, and nothing else in the folder.
fn assert_pi_installed(env: &Env) {
    let on_disk = fs::read(Path::new(PI_SOURCE).join("dogear.ts")).unwrap();
    let extensions = env.pi_extension().parent().unwrap().to_path_buf();
    assert_eq!(
        snapshot(&extensions),
        BTreeMap::from([(env.pi_extension(), on_disk)])
    );
}

#[test]
fn the_built_in_pi_extension_is_the_checkout_s() {
    let on_disk = fs::read_to_string(Path::new(PI_SOURCE).join("dogear.ts")).unwrap();
    assert_eq!(PI_EXTENSION, on_disk);
    // Pi's session wins only if every other agent's id is blanked.
    for var in dogear::store::SESSION_VARS {
        let value = if var == "PI_SESSION_ID" { "id" } else { "\"\"" };
        assert!(on_disk.contains(&format!("{var}: {value}")), "{var}");
    }
}

#[test]
fn nothing_found_changes_nothing() {
    let env = Env::new();
    assert_eq!(
        env.ok(),
        "Claude Code: not found\nCodex: not found\nAntigravity: not found\nPi: not found\nHerdr: not found\nRex: not found\n"
    );
    assert!(snapshot(&env.home()).is_empty());
    assert!(snapshot(&env.path("tmp")).is_empty());
}

#[test]
fn sets_up_each_agent_found_herdr_and_rex() {
    let env = Env::with(&["claude", "codex", "agy", "pi", "herdr-app", "rex"]);
    assert_eq!(
        env.ok(),
        format!(
            "Claude Code: set up\nCodex: set up\nAntigravity: set up\nPi: set up\n{HERDR_SET_UP}\n{REX_SET_UP}\n"
        )
    );
    assert_eq!(
        env.calls("claude"),
        ["mcp add --scope user dogear -- dogear mcp"]
    );
    assert_eq!(
        fs::read_to_string(env.settings()).unwrap(),
        "{\n  \"statusLine\": { \"type\": \"command\", \"command\": \"dogear status\" }\n}\n"
    );
    assert_eq!(fs::read_to_string(env.codex_config()).unwrap(), CODEX_TABLE);
    assert_agy_installed(&env);
    let agy = env.calls("agy");
    assert_eq!(agy.len(), 5, "{agy:?}");
    assert_eq!(
        agy[..3],
        [
            "plugin list --json",
            "mcp list",
            "mcp add dogear dogear mcp"
        ]
    );
    assert!(agy[3].starts_with("plugin install "), "{agy:?}");
    assert_eq!(agy[4], "plugin enable dogear");
    assert_eq!(agy_servers(&env), AGY_SERVER);
    assert!(
        snapshot(&env.path("tmp")).is_empty(),
        "left the plugin it installed from behind"
    );
    assert_pi_installed(&env);
    assert_rex_installed(&env);
    assert!(env.calls("rex").is_empty());
    assert_mod_installed(&env);
    assert_eq!(
        env.calls("herdr-app"),
        [format!("check {}", env.mod_dir().display())]
    );
}

#[test]
fn the_codex_table_is_the_readme_s() {
    let readme = include_str!("../README.md");
    assert!(
        readme.contains(CODEX_TABLE),
        "README.md lost the Codex table"
    );
}

#[test]
fn a_second_run_changes_nothing() {
    let env = Env::with(&["claude", "codex", "agy", "pi", "herdr-app", "rex"]);
    env.ok();
    let before = snapshot(&env.home());
    let calls = |env: &Env| ["agy", "codex", "herdr-app"].map(|name| env.calls(name).len());
    let called = calls(&env);
    assert_eq!(
        env.ok(),
        "Claude Code: already set up\nCodex: already set up\nAntigravity: already set up\nPi: already set up\nHerdr: already set up\nRex: already set up\n"
    );
    assert_eq!(snapshot(&env.home()), before);
    // agy's two lists, codex's one, and no check.
    assert_eq!(calls(&env), [called[0] + 2, called[1] + 1, called[2]]);
}

/// Claude Code's settings as `text`, and what `dogear setup` then says
/// of Claude Code alone.
fn claude_with_settings(text: &str) -> (Env, Output) {
    let env = Env::with(&["claude"]);
    fs::create_dir_all(env.settings().parent().unwrap()).unwrap();
    fs::write(env.settings(), text).unwrap();
    let out = env.run();
    (env, out)
}

fn claude_line(out: &Output) -> String {
    let text = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("Claude Code"))
        .collect();
    lines.join("\n")
}

const STATUS_LINE: &str = r#""statusLine": { "type": "command", "command": "dogear status" }"#;

#[test]
fn claude_code_gets_the_status_line_beside_what_its_settings_hold() {
    // Whatever the file's indentation and ending, every byte stays.
    for (before, after) in [
        (
            "{\n  \"model\": \"opus\",\n  \"env\": { \"A\": \"}\" }\n}\n".to_string(),
            format!(
                "{{\n  \"model\": \"opus\",\n  \"env\": {{ \"A\": \"}}\" }},\n  {STATUS_LINE}\n}}\n"
            ),
        ),
        (
            "{\n\t\"hooks\": {\n\t\t\"Stop\": []\n\t}\n}".to_string(),
            format!("{{\n\t\"hooks\": {{\n\t\t\"Stop\": []\n\t}},\n\t{STATUS_LINE}\n}}"),
        ),
        (
            "{\"model\":\"opus\"}\n".to_string(),
            format!("{{\"model\":\"opus\",\n  {STATUS_LINE}\n}}\n"),
        ),
        ("{}\n".to_string(), format!("{{\n  {STATUS_LINE}\n}}\n")),
        ("{\n}\n".to_string(), format!("{{\n  {STATUS_LINE}\n}}\n")),
        (String::new(), format!("{{\n  {STATUS_LINE}\n}}\n")),
    ] {
        let (env, out) = claude_with_settings(&before);
        assert!(out.status.success(), "{before:?}: {}", stderr(&out));
        assert_eq!(claude_line(&out), "Claude Code: set up", "{before:?}");
        let written = fs::read_to_string(env.settings()).unwrap();
        assert_eq!(written, after, "{before:?}");
        let settings: serde_json::Value = serde_json::from_str(&written).unwrap();
        assert_eq!(settings["statusLine"]["command"], "dogear status");
        assert_eq!(settings["statusLine"]["type"], "command");
        // Again, there is nothing to add.
        let again = env.run();
        assert_eq!(claude_line(&again), "Claude Code: already set up");
        assert_eq!(fs::read_to_string(env.settings()).unwrap(), after);
    }
}

#[test]
fn claude_code_keeps_a_status_line_of_its_own() {
    let settings = r#"{ "statusLine": { "type": "command", "command": "~/bin/line.sh" } }"#;
    let (env, out) = claude_with_settings(settings);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
    // The server is new, and how to show the count is for the user.
    assert_eq!(
        claude_line(&out),
        "Claude Code: your status line is left as it is; to show dogears in it, pipe its input to: dogear status\nClaude Code: set up"
    );
    assert_eq!(fs::read_to_string(env.settings()).unwrap(), settings);
    assert_eq!(
        env.doctor().lines().next().unwrap(),
        "Claude Code: server registered, status line is another command"
    );
    // One that runs `dogear status` among other things is set up.
    for settings in [
        r#"{ "statusLine": { "type": "command", "command": "~/bin/line.sh; dogear status" } }"#,
        r#"{ "statusLine": { "type": "command", "command": "dogear status", "padding": 0 } }"#,
    ] {
        let (env, out) = claude_with_settings(settings);
        assert_eq!(claude_line(&out), "Claude Code: set up");
        assert_eq!(claude_line(&env.run()), "Claude Code: already set up");
        assert_eq!(fs::read_to_string(env.settings()).unwrap(), settings);
    }
}

#[test]
fn claude_code_s_settings_that_can_t_be_read_are_left_as_they_are() {
    for settings in ["{ \"model\": ", "[1, 2]", "// mine\n{}\n"] {
        let (env, out) = claude_with_settings(settings);
        assert_eq!(out.status.code(), Some(1), "{settings:?}");
        assert!(
            stderr(&out).starts_with("Claude Code: failed: "),
            "{}",
            stderr(&out)
        );
        assert_eq!(claude_line(&out), "");
        assert_eq!(fs::read_to_string(env.settings()).unwrap(), settings);
    }
}

#[test]
fn claude_code_s_settings_are_written_through_a_link_and_in_its_config_dir() {
    let env = Env::with(&["claude"]);
    let real = env.path("dotfiles/settings.json");
    fs::create_dir_all(real.parent().unwrap()).unwrap();
    fs::write(&real, "{\n  \"model\": \"opus\"\n}\n").unwrap();
    fs::create_dir_all(env.settings().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, env.settings()).unwrap();
    assert!(env.ok().starts_with("Claude Code: set up\n"));
    assert!(fs::symlink_metadata(env.settings()).unwrap().is_symlink());
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        format!("{{\n  \"model\": \"opus\",\n  {STATUS_LINE}\n}}\n")
    );

    let env = Env::with(&["claude"]);
    let dir = env.path("claude-config");
    let out = env
        .command(&[])
        .env("CLAUDE_CONFIG_DIR", &dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        fs::read_to_string(dir.join("settings.json")).unwrap(),
        format!("{{\n  {STATUS_LINE}\n}}\n")
    );
    assert!(dir.join(".claude.json").exists());
    assert!(!env.home().join(".claude").exists());
    let doctor = env
        .dogear(&["doctor"])
        .env("CLAUDE_CONFIG_DIR", &dir)
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&doctor.stdout)
            .contains("\nClaude Code: server registered, status line set\n")
    );
}

#[test]
fn doctor_says_how_each_agent_is_set_up_and_changes_nothing() {
    let env = Env::new();
    assert_eq!(
        env.doctor(),
        "Claude Code: not found\nCodex: not found\nAntigravity: not found\nPi: not found\nHerdr: not found\nRex: not found\n"
    );
    assert!(snapshot(&env.home()).is_empty());

    let env = Env::with(&["claude", "codex", "agy", "pi", "herdr-app", "rex"]);
    assert_eq!(
        env.doctor(),
        "Claude Code: server not registered, no status line\nCodex: server not registered\nAntigravity: server not registered, plugin not installed\nPi: extension not installed\nHerdr: mod not installed\nRex: action not installed\n"
    );
    assert!(snapshot(&env.home()).is_empty());
    env.ok();
    let before = snapshot(&env.home());
    assert_eq!(
        env.doctor(),
        "Claude Code: server registered, status line set\nCodex: server registered\nAntigravity: server registered, plugin enabled\nPi: extension installed\nHerdr: mod installed\nRex: action installed, not loaded in init.lua\n"
    );
    assert_eq!(snapshot(&env.home()), before);

    // What an upgrade of the binary alone leaves behind, and what gets
    // in the way.
    fs::write(env.pi_extension(), "// an older one").unwrap();
    fs::write(env.mod_dir().join("main.js"), "// an older one").unwrap();
    fs::write(
        env.home().join(".pi/agent/mcp.json"),
        r#"{"mcpServers":{"dogear":{"command":"dogear","args":["mcp"]}}}"#,
    )
    .unwrap();
    let doctor = env.doctor();
    let line = |name: &str| {
        let found = doctor.lines().find(|line| line.starts_with(name));
        found.unwrap().to_string()
    };
    assert_eq!(
        line("Pi"),
        format!(
            "Pi: extension out of date, but {} has a dogear server, used in its place",
            env.home().join(".pi/agent/mcp.json").display()
        )
    );
    assert_eq!(line("Herdr"), "Herdr: mod out of date");
}

#[test]
fn doctor_says_what_this_install_is_and_where_it_stands() {
    let env = Env::new();
    let report = |cmd: &mut Command| {
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        let text = String::from_utf8(out.stdout).unwrap();
        text.split_once("\n\n").unwrap().0.to_string()
    };
    let dir = env.dir.path().canonicalize().unwrap();
    let state = env.home().join(".local/state/dogear");
    let exe = Path::new(env!("CARGO_BIN_EXE_dogear"))
        .canonicalize()
        .unwrap();
    assert_eq!(
        report(&mut env.dogear(&["doctor"])),
        format!(
            "dogear {}\nbinary: {} (standalone)\nupdate: none known, and checks are off (DOGEAR_NO_UPDATE)\nstate: {}\nworkspace: {}\nterminal: plain\nscope: every session in this workspace, and the workspace's own ledger\nsurface: none, so an agent's reply says when it changed the ledger",
            env!("CARGO_PKG_VERSION"),
            exe.display(),
            state.display(),
            dir.display(),
        )
    );
    assert!(!state.exists());

    // A release a check found, a pane, a session and a status line.
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("update-available"), "v999.0.0\n").unwrap();
    env.dogear(&["status"]).output().unwrap();
    let text = report(
        env.dogear(&["doctor"])
            .env_remove("DOGEAR_NO_UPDATE")
            .env("TMUX_PANE", "%3")
            .env("REX_BLOCK", "b7")
            .env("CODEX_THREAD_ID", "0199aaaa-1111-7000"),
    );
    let lines: Vec<&str> = text.lines().skip(2).collect();
    assert_eq!(
        lines,
        [
            "update: v999.0.0 is available: dogear upgrade",
            &format!("state: {}", state.display()),
            &format!("workspace: {}", dir.display()),
            "terminal: Rex b7, tmux %3",
            "scope: session 0199aaaa (codex)",
            "surface: a status line, last run just now",
        ]
    );
    let rex = env.dogear(&["doctor"]).env("REX_BLOCK", "b7").output();
    assert!(
        String::from_utf8_lossy(&rex.unwrap().stdout)
            .ends_with("Rex: action not installed, block b7\n")
    );

    // Herdr's terminal is a pane as any other: it changes neither whose
    // dogears a command reads nor where the user sees them.
    let plain = report(&mut env.dogear(&["doctor"]));
    let text = report(env.dogear(&["doctor"]).env("HC_TERMINAL_ID", "t8k"));
    assert_eq!(
        text,
        plain.replace("\nterminal: plain\n", "\nterminal: Herdr t8k\n")
    );
    assert!(
        text.contains("\nsurface: a status line, last run just now"),
        "{text}"
    );
    let text = report(
        env.dogear(&["doctor"])
            .env("HC_TERMINAL_ID", " t8k ")
            .env("TMUX_PANE", "%3"),
    );
    assert!(text.contains("\nterminal: Herdr t8k, tmux %3\n"), "{text}");

    let out = env.dogear(&["doctor", "now"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn codex_keeps_the_rest_of_its_config() {
    for (config, gap) in [
        (
            "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n",
            "\n",
        ),
        ("model = \"gpt-5\"", "\n\n"),
        ("", ""),
    ] {
        let env = Env::with(&["codex"]);
        fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
        fs::write(env.codex_config(), config).unwrap();
        env.ok();
        assert_eq!(
            fs::read_to_string(env.codex_config()).unwrap(),
            format!("{config}{gap}{CODEX_TABLE}")
        );
    }
}

#[test]
fn codex_leaves_a_dogear_server_it_has_alone() {
    let env = Env::with(&["codex"]);
    let config = "[mcp_servers.dogear]\ncommand = \"/opt/dogear\"\nargs = [\"mcp\"]\n\n[mcp_servers.dogear.tools.clear]\napproval_mode = \"prompt\"\n";
    fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
    fs::write(env.codex_config(), config).unwrap();
    assert!(env.ok().contains("Codex: already set up\n"));
    assert_eq!(fs::read_to_string(env.codex_config()).unwrap(), config);
}

#[test]
fn codex_goes_to_codex_home() {
    let env = Env::with(&["codex"]);
    let home = env.path("codex-home");
    fs::create_dir_all(&home).unwrap();
    let out = env.command(&[]).env("CODEX_HOME", &home).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        fs::read_to_string(home.join("config.toml")).unwrap(),
        CODEX_TABLE
    );
    assert!(!env.home().join(".codex").exists());
}

#[test]
fn codex_writes_through_a_linked_config() {
    let env = Env::with(&["codex"]);
    let dotfiles = env.path("dotfiles.toml");
    fs::write(&dotfiles, "model = \"gpt-5\"\n").unwrap();
    fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&dotfiles, env.codex_config()).unwrap();
    env.ok();
    assert_eq!(fs::read_link(env.codex_config()).unwrap(), dotfiles);
    assert_eq!(
        fs::read_to_string(&dotfiles).unwrap(),
        format!("model = \"gpt-5\"\n\n{CODEX_TABLE}")
    );
}

#[test]
fn codex_puts_back_a_config_it_cannot_read_after() {
    let env = Env::with(&["claude", "codex", "agy"]);
    let config = "mcp_servers = { other = { command = \"x\" } }\n";
    fs::create_dir_all(env.codex_config().parent().unwrap()).unwrap();
    fs::write(env.codex_config(), config).unwrap();
    let out = env.run();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).starts_with("Codex: failed: codex mcp list --json failed: Error:"),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("inline table"), "{}", stderr(&out));
    assert_eq!(fs::read_to_string(env.codex_config()).unwrap(), config);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "Claude Code: set up\nAntigravity: set up\nPi: not found\nHerdr: not found\nRex: not found\n"
    );
}

#[test]
fn a_target_that_fails_leaves_the_rest_set_up() {
    let env = Env::with(&["codex", "agy", "herdr-app"]);
    env.put_on_path("failing-claude", "claude");
    let out = env.run();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        "Claude Code: failed: claude mcp add --scope user dogear -- dogear mcp failed: Error: config is locked\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!(
            "Codex: set up\nAntigravity: set up\nPi: not found\n{HERDR_SET_UP}\nRex: not found\n"
        )
    );
}

#[test]
fn antigravity_updates_a_plugin_from_another_version() {
    let env = Env::with(&["agy"]);
    env.ok();
    fs::write(
        env.agy_plugin().join("plugin.json"),
        "{\"version\":\"0.0.1\"}",
    )
    .unwrap();
    assert!(env.ok().contains("Antigravity: set up\n"));
    assert_agy_installed(&env);
    assert_eq!(
        env.calls("agy")
            .iter()
            .filter(|call| call.starts_with("plugin install"))
            .count(),
        2
    );
}

#[test]
fn antigravity_enables_a_disabled_plugin_without_reinstalling_it() {
    let env = Env::with(&["agy"]);
    env.ok();
    fs::remove_file(env.agy_plugin().with_file_name(".dogear-enabled")).unwrap();
    assert!(env.ok().contains("Antigravity: set up\n"));
    let agy = env.calls("agy");
    assert_eq!(
        agy[5..],
        ["plugin list --json", "mcp list", "plugin enable dogear"]
    );
}

#[test]
fn antigravity_leaves_a_dogear_server_it_has_alone() {
    let env = Env::with(&["agy"]);
    env.ok();
    let custom = "dogear enabled /opt/dogear mcp\n";
    fs::write(env.agy_servers(), custom).unwrap();
    assert!(env.ok().contains("Antigravity: already set up\n"));
    refresh(&env);
    assert_eq!(agy_servers(&env), custom);
}

#[test]
fn antigravity_enables_a_disabled_server_as_it_is() {
    let env = Env::with(&["agy"]);
    env.ok();
    fs::write(env.agy_servers(), "dogear disabled /opt/dogear mcp\n").unwrap();
    let called = env.calls("agy").len();
    assert!(env.ok().contains("Antigravity: set up\n"));
    assert_eq!(agy_servers(&env), "dogear enabled /opt/dogear mcp\n");
    assert_eq!(
        env.calls("agy")[called..],
        ["plugin list --json", "mcp list", "mcp enable dogear"]
    );
}

#[test]
fn antigravity_goes_by_the_server_s_whole_name() {
    let env = Env::with(&["agy"]);
    let others = "dogear_dogear disabled\nother enabled dogear mcp\n";
    fs::create_dir_all(env.agy_servers().parent().unwrap()).unwrap();
    fs::write(env.agy_servers(), others).unwrap();
    assert!(env.ok().contains("Antigravity: set up\n"));
    assert_eq!(agy_servers(&env), format!("{others}{AGY_SERVER}"));
}

#[test]
fn antigravity_moves_the_server_out_of_an_old_plugin() {
    for refreshing in [false, true] {
        let env = Env::with_old_agy_plugin("");
        if refreshing {
            refresh(&env);
        } else {
            assert!(env.ok().contains("Antigravity: set up\n"));
        }
        assert_agy_installed(&env);
        assert_eq!(agy_servers(&env), AGY_SERVER);
    }
}

#[test]
fn antigravity_replaces_a_plugin_for_a_leftover_server_config_alone() {
    for refreshing in [false, true] {
        let env = Env::with(&["agy"]);
        env.ok();
        fs::write(env.agy_plugin().join("mcp_config.json"), "{}").unwrap();
        if refreshing {
            refresh(&env);
        } else {
            assert!(env.ok().contains("Antigravity: set up\n"));
        }
        assert_agy_installed(&env);
        assert_eq!(agy_servers(&env), AGY_SERVER);
    }
}

#[test]
fn pi_goes_to_pi_coding_agent_dir() {
    let env = Env::with(&["pi"]);
    let home = env.path("pi-home");
    for (dir, home) in [
        (home.to_str().unwrap(), &home),
        ("~/pi-home", &env.home().join("pi-home")),
    ] {
        let out = env
            .command(&[])
            .env("PI_CODING_AGENT_DIR", dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(
            fs::read_to_string(home.join("extensions/dogear.ts")).unwrap(),
            PI_EXTENSION
        );
    }
    assert!(!env.home().join(".pi").exists());
}

#[test]
fn pi_replaces_an_extension_from_another_version() {
    let env = Env::with(&["pi"]);
    env.ok();
    fs::write(env.pi_extension(), "an older extension").unwrap();
    assert!(env.ok().contains("Pi: set up\n"));
    assert_pi_installed(&env);
}

/// A checkout's extension linked in, in place of any installed.
fn link_pi_extension(env: &Env) -> PathBuf {
    let checkout = env.path("checkout.ts");
    fs::write(&checkout, "the checkout's").unwrap();
    fs::create_dir_all(env.pi_extension().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&checkout, env.pi_extension()).unwrap();
    checkout
}

#[test]
fn pi_leaves_a_linked_extension_alone() {
    let env = Env::with(&["pi"]);
    let checkout = link_pi_extension(&env);
    assert!(env.ok().contains("Pi: already set up\n"));
    refresh(&env);
    assert_eq!(fs::read_link(env.pi_extension()).unwrap(), checkout);
    assert_eq!(fs::read_to_string(checkout).unwrap(), "the checkout's");
}

#[test]
fn pi_points_out_a_dogear_server_in_mcp_json_and_leaves_it() {
    let env = Env::with(&["pi"]);
    let config = env.home().join(".pi/agent/mcp.json");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    for (text, noted) in [
        (r#"{"mcpServers":{"dogear":{"command":"dogear"}}}"#, true),
        (r#"{"mcpServers":{"other":{"command":"x"}}}"#, false),
        ("not JSON", false),
    ] {
        fs::write(&config, text).unwrap();
        let said = env.ok();
        assert_eq!(said.contains("has a dogear server"), noted, "{said}");
        assert_eq!(fs::read_to_string(&config).unwrap(), text);
        assert_pi_installed(&env);
        refresh(&env);
    }
}

#[test]
fn herdr_is_found_by_its_home_alone() {
    let env = Env::new();
    fs::create_dir_all(env.herdr_home()).unwrap();
    assert!(
        env.ok()
            .ends_with(&format!("{HERDR_SET_UP}\nRex: not found\n"))
    );
    assert_mod_installed(&env);
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn herdr_leaves_a_linked_mod_alone() {
    let env = Env::with(&["herdr-app"]);
    let checkout = env.path("checkout");
    fs::create_dir_all(&checkout).unwrap();
    fs::write(checkout.join("main.js"), "the checkout's").unwrap();
    fs::create_dir_all(env.mod_dir().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&checkout, env.mod_dir()).unwrap();
    assert!(env.ok().contains("\nHerdr: already set up\n"));
    assert_eq!(fs::read_link(env.mod_dir()).unwrap(), checkout);
    assert_eq!(
        fs::read_to_string(checkout.join("main.js")).unwrap(),
        "the checkout's"
    );
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn herdr_reports_a_failed_check() {
    let env = Env::new();
    env.mock("herdr-app", "echo 'error: bad mod' >&2\nexit 1");
    env.put_on_path("herdr-app", "herdr-app");
    let out = env.run();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        format!(
            "Herdr: failed: herdr-app check failed for {}: error: bad mod\n",
            env.mod_dir().display()
        )
    );
}

/// The checkout's action, and nothing else in the folder.
fn assert_rex_installed(env: &Env) {
    assert_eq!(
        snapshot(&env.rex_dir()),
        BTreeMap::from([(env.rex_action(), fs::read(REX_SOURCE).unwrap())])
    );
}

/// What `dogear doctor` says of Rex, with `vars` set.
fn rex_state(env: &Env, vars: &[(&str, &Path)]) -> String {
    let out = env
        .dogear(&["doctor"])
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let line = text.lines().find_map(|line| line.strip_prefix("Rex: "));
    line.unwrap().to_string()
}

#[test]
fn rex_is_found_on_path_by_its_block_or_by_its_config() {
    let on_path = Env::with(&["rex"]);
    assert!(on_path.ok().ends_with(&format!("\n{REX_SET_UP}\n")));
    assert_rex_installed(&on_path);
    assert!(on_path.calls("rex").is_empty());

    let in_block = Env::new();
    let out = in_block
        .command(&[])
        .env("REX_BLOCK", "block:b7")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).ends_with(&format!("\n{REX_SET_UP}\n")));
    assert_rex_installed(&in_block);

    let empty_block = Env::new();
    let out = empty_block
        .command(&[])
        .env("REX_BLOCK", "")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).ends_with("\nRex: not found\n"));

    let configured = Env::new();
    fs::create_dir_all(configured.rex_dir()).unwrap();
    assert!(configured.ok().ends_with(&format!("\n{REX_SET_UP}\n")));
    assert_rex_installed(&configured);
}

#[test]
fn rex_keeps_its_init_lua_and_a_second_run_changes_nothing() {
    let env = Env::with(&["rex"]);
    let init = env.rex_dir().join("init.lua");
    fs::create_dir_all(env.rex_dir()).unwrap();
    fs::write(&init, "-- mine\n").unwrap();
    env.ok();
    let before = snapshot(&env.home());
    assert_eq!(before[&init], b"-- mine\n");
    assert!(env.ok().ends_with("\nRex: already set up\n"));
    assert_eq!(snapshot(&env.home()), before);

    // One from another version is replaced.
    fs::write(env.rex_action(), "-- an older action").unwrap();
    assert!(env.ok().ends_with(&format!("\n{REX_SET_UP}\n")));
    assert_eq!(snapshot(&env.home()), before);
}

#[test]
fn rex_leaves_a_linked_action_alone() {
    let env = Env::with(&["rex"]);
    let checkout = env.path("checkout.lua");
    fs::write(&checkout, "-- the checkout's").unwrap();
    fs::create_dir_all(env.rex_dir()).unwrap();
    std::os::unix::fs::symlink(&checkout, env.rex_action()).unwrap();
    assert!(env.ok().ends_with("\nRex: already set up\n"));
    refresh(&env);
    assert_eq!(fs::read_link(env.rex_action()).unwrap(), checkout);
    assert_eq!(fs::read_to_string(checkout).unwrap(), "-- the checkout's");
    assert_eq!(
        rex_state(&env, &[]),
        "action linked, not loaded in init.lua"
    );
    fs::write(env.rex_dir().join("init.lua"), "require('dogear')\n").unwrap();
    assert_eq!(rex_state(&env, &[]), "action linked");
}

#[test]
fn rex_goes_beside_the_config_rex_reads() {
    let env = Env::with(&["rex"]);
    let (xdg, own) = (env.path("xdg"), env.path("own/rex.lua"));
    let both = [("XDG_CONFIG_HOME", &*xdg), ("REX_CONFIG", &*own)];
    // REX_CONFIG wins, and either empty counts as unset.
    let empty = [
        ("XDG_CONFIG_HOME", Path::new("")),
        ("REX_CONFIG", Path::new("")),
    ];
    for (vars, dir) in [
        (&both[..1], xdg.join("rex")),
        (&both[..], env.path("own")),
        (&empty[..], env.rex_dir()),
    ] {
        assert_eq!(rex_state(&env, vars), "action not installed");
        let set_up = |args: &[&str]| {
            let out = env
                .command(args)
                .envs(vars.iter().copied())
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", stderr(&out));
        };
        set_up(&[]);
        let action = dir.join("dogear.lua");
        assert_eq!(fs::read_to_string(&action).unwrap(), REX_ACTION);
        fs::write(&action, "-- an older action").unwrap();
        set_up(&["--refresh"]);
        assert_eq!(fs::read_to_string(&action).unwrap(), REX_ACTION);
        assert_eq!(
            rex_state(&env, vars),
            "action installed, not loaded in init.lua"
        );
    }
    // The config Rex reads is the one that has to load it.
    fs::write(&own, "require \"dogear\"\n").unwrap();
    assert_eq!(rex_state(&env, &both), "action installed");
}

#[test]
fn doctor_says_how_rex_is_set_up() {
    let env = Env::new();
    assert_eq!(rex_state(&env, &[]), "not found");
    let block = [("REX_BLOCK", Path::new("block:b7"))];
    assert_eq!(
        rex_state(&env, &block),
        "action not installed, block block:b7"
    );
    fs::create_dir_all(env.rex_dir()).unwrap();
    assert_eq!(rex_state(&env, &[]), "action not installed");
    fs::write(env.rex_action(), "-- an older action").unwrap();
    assert_eq!(rex_state(&env, &[]), "action out of date");
    env.ok();
    let init = env.rex_dir().join("init.lua");
    for (text, loaded) in [
        ("", false),
        ("require(\"dogear_poc\")\n", false),
        ("-- require(\"dogear\")\n", false),
        ("rex.bind(\"a\", \"b\") -- require(\"dogear\")\n", false),
        ("-- mine\nrequire(\"dogear\")\n", true),
        ("require('dogear')\n", true),
        ("require \"dogear\"\n", true),
        ("  require 'dogear' -- the ledger\n", true),
    ] {
        fs::write(&init, text).unwrap();
        let state = if loaded {
            "action installed"
        } else {
            "action installed, not loaded in init.lua"
        };
        assert_eq!(rex_state(&env, &[]), state, "{text:?}");
    }
    assert_eq!(rex_state(&env, &block), "action installed, block block:b7");
}

/// `dogear setup --refresh`, as `dogear upgrade` runs it with the new
/// binary, having succeeded without a word.
fn refresh(env: &Env) {
    let out = env.command(&["--refresh"]).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        out.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(out.stderr.is_empty(), "{}", stderr(&out));
}

#[test]
fn a_refresh_adds_dogear_nowhere() {
    let env = Env::with(&["claude", "codex", "agy", "pi", "herdr-app", "rex"]);
    fs::create_dir_all(env.herdr_home()).unwrap();
    fs::create_dir_all(env.rex_dir()).unwrap();
    refresh(&env);
    assert!(snapshot(&env.home()).is_empty());
    assert!(snapshot(&env.path("tmp")).is_empty());
    assert!(env.calls("claude").is_empty());
    assert!(env.calls("codex").is_empty());
    assert_eq!(env.calls("agy"), ["plugin list --json"]);
    assert!(env.calls("herdr-app").is_empty());
}

#[test]
fn a_refresh_updates_the_installed_mod_plugin_extension_and_action() {
    let env = Env::with(&["claude", "codex", "agy", "pi", "herdr-app", "rex"]);
    env.ok();
    fs::write(env.mod_dir().join("main.js"), "an older mod").unwrap();
    fs::write(
        env.agy_plugin().join("plugin.json"),
        "{\"version\":\"0.0.1\"}",
    )
    .unwrap();
    fs::write(env.pi_extension(), "an older extension").unwrap();
    fs::write(env.rex_action(), "-- an older action").unwrap();
    let calls = |env: &Env| ["claude", "codex", "agy", "herdr-app"].map(|name| env.calls(name));
    let before = calls(&env);
    refresh(&env);
    assert_mod_installed(&env);
    assert_agy_installed(&env);
    assert_pi_installed(&env);
    assert_rex_installed(&env);
    let [claude, codex, agy, herdr] = calls(&env);
    assert_eq!([&claude, &codex], [&before[0], &before[1]]);
    let agy = &agy[before[2].len()..];
    assert_eq!(agy.len(), 4, "{agy:?}");
    assert_eq!(agy[..2], ["plugin list --json", "mcp list"]);
    assert!(agy[2].starts_with("plugin install "), "{agy:?}");
    assert_eq!(agy[3], "plugin enable dogear");
    assert_eq!(
        herdr[before[3].len()..],
        [format!("check {}", env.mod_dir().display())]
    );

    // Current, they're left as they are.
    let unchanged = snapshot(&env.home());
    refresh(&env);
    assert_eq!(snapshot(&env.home()), unchanged);
}

#[test]
fn a_refresh_leaves_a_removed_pi_extension_off() {
    let env = Env::with(&["pi"]);
    env.ok();
    fs::remove_file(env.pi_extension()).unwrap();
    refresh(&env);
    assert!(!env.pi_extension().exists());
}

#[test]
fn a_refresh_leaves_a_removed_rex_action_off() {
    let env = Env::with(&["rex"]);
    env.ok();
    fs::remove_file(env.rex_action()).unwrap();
    refresh(&env);
    assert!(!env.rex_action().exists());
}

#[test]
fn a_refresh_leaves_a_disabled_server_off() {
    let disabled = "dogear disabled dogear mcp\n";
    let env = Env::with_old_agy_plugin(disabled);
    refresh(&env);
    assert_agy_installed(&env);
    assert_eq!(agy_servers(&env), disabled);
}

#[test]
fn a_refresh_leaves_a_disabled_plugin_and_a_linked_mod_alone() {
    let env = Env::with(&["agy", "herdr-app"]);
    env.ok();
    fs::remove_file(env.agy_plugin().with_file_name(".dogear-enabled")).unwrap();
    fs::write(env.agy_plugin().join("plugin.json"), "an older plugin").unwrap();
    fs::remove_file(env.agy_servers()).unwrap();
    let checkout = env.path("checkout");
    fs::create_dir_all(&checkout).unwrap();
    fs::write(checkout.join("main.js"), "the checkout's").unwrap();
    fs::remove_dir_all(env.mod_dir()).unwrap();
    std::os::unix::fs::symlink(&checkout, env.mod_dir()).unwrap();
    let agy = env.calls("agy").len();
    let herdr = env.calls("herdr-app").len();
    refresh(&env);
    assert_eq!(
        fs::read_to_string(env.agy_plugin().join("plugin.json")).unwrap(),
        "an older plugin"
    );
    assert!(!env.agy_plugin().with_file_name(".dogear-enabled").exists());
    assert!(!env.agy_servers().exists());
    assert_eq!(env.calls("agy")[agy..], ["plugin list --json"]);
    assert_eq!(fs::read_link(env.mod_dir()).unwrap(), checkout);
    assert_eq!(
        fs::read_to_string(checkout.join("main.js")).unwrap(),
        "the checkout's"
    );
    assert_eq!(env.calls("herdr-app").len(), herdr);
}

#[test]
fn a_refresh_says_what_failed() {
    let env = Env::new();
    env.mock("herdr-app", "echo 'error: bad mod' >&2\nexit 1");
    env.put_on_path("herdr-app", "herdr-app");
    fs::create_dir_all(env.mod_dir()).unwrap();
    let out = env.command(&["--refresh"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        stderr(&out),
        format!(
            "Herdr: failed: herdr-app check failed for {}: error: bad mod\n",
            env.mod_dir().display()
        )
    );
    assert!(out.stdout.is_empty());
}

#[test]
fn setup_never_touches_ledgers() {
    let env = Env::with(&["claude", "codex", "agy", "pi", "herdr-app", "rex"]);
    let out = env
        .command(&[])
        .env("HC_TERMINAL_ID", "t8k")
        .env("CLAUDE_CODE_SESSION_ID", "s1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!env.home().join(".local").exists());
}

#[test]
fn setup_takes_no_arguments() {
    let env = Env::with(&["claude"]);
    let out = env.command(&["extra"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        stderr(&out).starts_with("Usage: dogear"),
        "{}",
        stderr(&out)
    );
    assert!(stderr(&out).contains("setup"), "{}", stderr(&out));
    assert!(env.calls("claude").is_empty());
}
