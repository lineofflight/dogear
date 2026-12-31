//! A `dogear` binary run with its own home, no pane or agent session of
//! the user's, and `dogear mcp`'s daily check for a release turned off.
//!
//! What `ok` and `session` return has each dogear's id and age taken off,
//! as `plain` does, so a test of which dogears a ledger holds reads as the
//! list does without them. `run` returns a command's output as it is.

#![allow(dead_code)]

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// The variables that would move or reveal the user's own files.
const XDG: [&str; 5] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
];

/// What the user's own terminal and agents would say of where a command
/// runs, how it prints and where their config is.
const AMBIENT: [&str; 11] = [
    "HC_TERMINAL_ID",
    "CLAUDE_JOB_DIR",
    "REX_BLOCK",
    "TMUX_PANE",
    "ZELLIJ_PANE_ID",
    "DOGEAR_SURFACE",
    "NO_COLOR",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "PI_CODING_AGENT_DIR",
    "REX_CONFIG",
];

/// `text` with each dogear's id and age taken off its line: `1. [a3f1]
/// Pick a name (18m)` as `1. Pick a name`. Any other line stays as it is.
pub fn plain(text: &str) -> String {
    let is_id = |id: &str| id.len() == 4 && id.bytes().all(|b| b.is_ascii_hexdigit());
    let is_age = |age: &str| {
        let digits = age.trim_end_matches(['m', 'h', 'd']);
        age == "now"
            || (digits.len() + 1 == age.len() && digits.bytes().all(|b| b.is_ascii_digit()))
    };
    let line = |line: &str| -> Option<String> {
        let (lead, rest) = line.split_once('[')?;
        let (id, text) = rest.split_once("] ")?;
        let led = lead.trim().trim_end_matches('.');
        if !is_id(id) || !led.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let text = match text.rsplit_once(" (") {
            Some((text, age)) if age.strip_suffix(')').is_some_and(is_age) => text,
            _ => text,
        };
        Some(format!("{lead}{text}"))
    };
    text.split_inclusive('\n')
        .map(|whole| {
            let (body, end) = match whole.strip_suffix('\n') {
                Some(body) => (body, "\n"),
                None => (whole, ""),
            };
            format!("{}{end}", line(body).unwrap_or_else(|| body.into()))
        })
        .collect()
}

/// The texts of the dogears `list --json` printed.
pub fn texts(json: &str) -> Vec<String> {
    let dogears: Vec<Value> = serde_json::from_str(json).unwrap();
    dogears
        .iter()
        .map(|entry| entry["t"].as_str().unwrap().to_string())
        .collect()
}

pub struct Env {
    pub dir: TempDir,
}

impl Env {
    /// A workspace, `work`, a repository with a `sub` folder.
    pub fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let env = Env { dir };
        fs::create_dir_all(env.home()).unwrap();
        fs::create_dir_all(env.work().join("sub")).unwrap();
        fs::create_dir_all(env.work().join(".git")).unwrap();
        env
    }

    pub fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    pub fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    pub fn state_dir(&self) -> PathBuf {
        self.home().join(".local/state/dogear")
    }

    /// The workspace ledgers on disk.
    pub fn ledgers(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(self.state_dir()) else {
            return Vec::new();
        };
        entries
            .map(|e| e.unwrap().path())
            .filter(|path| path.is_file())
            .collect()
    }

    /// Where the agent session `id` keeps its ledger.
    pub fn session_path(&self, id: &str) -> PathBuf {
        self.state_dir().join("sessions").join(format!("{id}.json"))
    }

    /// What the agent session `id`'s file holds, if there is one.
    pub fn session_file(&self, id: &str) -> Option<Value> {
        let text = fs::read_to_string(self.session_path(id)).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }

    /// `dogear`, in `cwd`, with this home and no other.
    pub fn command(&self, cwd: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dogear"));
        cmd.current_dir(cwd)
            .env("HOME", self.home())
            .env("DOGEAR_NO_UPDATE", "1");
        for var in XDG
            .iter()
            .chain(&AMBIENT)
            .chain(&dogear::store::SESSION_VARS)
        {
            cmd.env_remove(var);
        }
        cmd
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(&self.work()).args(args).output().unwrap()
    }

    /// stdout of a run that must succeed, as the agent session `id`
    /// makes it, each dogear without its id and age.
    pub fn session(&self, id: &str, args: &[&str]) -> String {
        let out = self
            .command(&self.work())
            .env("CLAUDE_CODE_SESSION_ID", id)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "dogear {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        plain(&String::from_utf8(out.stdout).unwrap())
    }

    /// stdout of a run that must succeed, each dogear without its id and
    /// age.
    pub fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "dogear {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        plain(&String::from_utf8(out.stdout).unwrap())
    }
}
