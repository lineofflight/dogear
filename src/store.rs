//! Where a ledger lives. An agent session's is a small file of its own,
//! under `$XDG_STATE_HOME/dogear/sessions`, else
//! `~/.local/state/dogear/sessions`, found by the session id the agent
//! gives its commands, so it follows the session wherever it is resumed.
//! The files are all there is: every list, a terminal's or a multiplexer's,
//! reads them through `dogear`.
//!
//! The file also names the workspace the session last ran in, so that
//! `dogear adopt` (`adopt.rs`) finds what an ended session left there and
//! a person at a shell sees every session's dogears (`workspace.rs`), the
//! agent whose session it is, and the pane it ran in, under Herdr, Rex,
//! tmux or Zellij, for `dogear status` to find it by.
//!
//! With no session id, a person in a shell or an agent that gives none,
//! the ledger is a file for the workspace, beside the `sessions` folder.

use crate::ledger::{self, Entry};
use serde_json::{Value, json};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The variables agents give their commands a session id in: Claude
/// Code's, Antigravity's, Codex's and Pi's.
pub const SESSION_VARS: [&str; 4] = [
    "CLAUDE_CODE_SESSION_ID",
    "ANTIGRAVITY_CONVERSATION_ID",
    "CODEX_THREAD_ID",
    "PI_SESSION_ID",
];

/// What each agent is called, in the order of `SESSION_VARS`.
pub const AGENTS: [&str; 4] = ["claude-code", "antigravity", "codex", "pi"];

/// The variables a terminal names the pane a command runs in, and what a
/// session's file calls that terminal: `herdr:<id>`, `rex:<id>`,
/// `tmux:<id>`, `zellij:<id>`.
pub const PANE_VARS: [(&str, &str); 4] = [
    ("HC_TERMINAL_ID", "herdr"),
    ("REX_BLOCK", "rex"),
    ("TMUX_PANE", "tmux"),
    ("ZELLIJ_PANE_ID", "zellij"),
];

/// How long a session's file outlives the session's last use of it.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Why a ledger couldn't be read or written, and the exit code that
/// means.
#[derive(Debug)]
pub struct Error {
    pub message: String,
    pub code: i32,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Error {
            message: message.into(),
            code: 1,
        }
    }
}

/// A ledger's home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Store {
    /// An agent session's file. `workspace` is the one it runs in, kept in
    /// the file for `dogear adopt` to find it by, as are the `agent` whose
    /// session it is and the `pane` it runs in, where known.
    Session {
        id: String,
        file: PathBuf,
        workspace: Option<String>,
        agent: Option<String>,
        pane: Option<String>,
    },
    /// A workspace's file: `root` is the workspace, `file` its ledger.
    Workspace { root: PathBuf, file: PathBuf },
}

/// `value`, trimmed, unless blank.
fn stated(value: String) -> Option<String> {
    Some(value.trim().to_string()).filter(|value| !value.is_empty())
}

/// The agent session a command runs in: the first of `SESSION_VARS` set
/// and not blank.
pub fn session_from_env() -> Option<String> {
    SESSION_VARS
        .iter()
        .find_map(|var| std::env::var(var).ok().and_then(stated))
}

/// The agent whose session `session_from_env` names.
pub fn agent_from_env() -> Option<String> {
    let set = |var: &&str| std::env::var(var).ok().and_then(stated).is_some();
    let at = SESSION_VARS.iter().position(set)?;
    Some(AGENTS[at].to_string())
}

/// The pane a command runs in, as a session's file names it: the first
/// of `PANE_VARS` set and not blank. None in a Claude Code background
/// job, which inherits the pane its daemon was started in.
pub fn pane_from_env() -> Option<String> {
    if std::env::var_os("CLAUDE_JOB_DIR").is_some_and(|dir| !dir.is_empty()) {
        return None;
    }
    PANE_VARS.iter().find_map(|(var, kind)| {
        let id = std::env::var(var).ok().and_then(stated)?;
        Some(format!("{kind}:{id}"))
    })
}

/// The workspace `dir` is in: the nearest directory up from it holding
/// `.git`, a repository's or a worktree's, else `dir` itself.
pub fn workspace_root(dir: &Path) -> PathBuf {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    dir.ancestors()
        .find(|d| d.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or(dir)
}

/// The workspace the current directory is in, as a session's file names
/// it, if there is a current directory.
pub(crate) fn current_workspace() -> Option<String> {
    let dir = std::env::current_dir().ok()?;
    Some(workspace_root(&dir).to_string_lossy().into_owned())
}

/// Where local ledgers are kept: `$XDG_STATE_HOME/dogear`, else
/// `~/.local/state/dogear`. A relative `XDG_STATE_HOME` is ignored, as the
/// XDG specification says.
pub fn state_dir() -> Option<PathBuf> {
    let xdg = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute());
    let base =
        xdg.or_else(|| std::env::home_dir().map(|home| home.join(".local").join("state")))?;
    Some(base.join("dogear"))
}

/// `name` as part of a file's name.
fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The file a workspace's ledger is kept in: its folder's name, for a
/// person looking, and a hash of its full path.
fn workspace_file(dir: &Path, root: &Path) -> PathBuf {
    let name = root
        .file_name()
        .map(|n| safe(&n.to_string_lossy()))
        .unwrap_or_else(|| "root".into());
    let hash = ledger::fnv1a(root.as_os_str().as_encoded_bytes());
    dir.join(format!("{name}-{hash:016x}.json"))
}

/// The JSON in `file`. A missing or corrupt file reads as null, so its
/// ledger starts over.
fn read_json(file: &Path) -> Result<Value, Error> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(serde_json::from_str(&text).unwrap_or_default()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Value::Null),
        Err(e) => Err(Error::new(format!(
            "dogear: failed to read {}: {e}",
            file.display()
        ))),
    }
}

fn write_failed(file: &Path, e: io::Error) -> Error {
    Error::new(format!("dogear: failed to write {}: {e}", file.display()))
}

/// Writes `data` to `file`: beside it, then moved over it, so a reader
/// never sees half a file.
fn write_json(file: &Path, data: &Value) -> Result<(), Error> {
    let failed = |e| write_failed(file, e);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    let partial = file.with_extension(format!("{}.partial", std::process::id()));
    fs::write(&partial, format!("{data:#}\n")).map_err(failed)?;
    fs::rename(&partial, file).map_err(failed)
}

/// Removes `file`, if it is there.
pub(crate) fn remove(file: &Path) -> Result<(), Error> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(write_failed(file, e)),
        _ => Ok(()),
    }
}

/// What a session's file holds: the session's id, its dogears, the
/// workspace the session last ran in and, where known, the agent whose
/// session it is and the pane it last ran in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    pub(crate) session: Option<String>,
    pub(crate) dogears: Vec<Entry>,
    pub(crate) workspace: Option<String>,
    pub(crate) agent: Option<String>,
    pub(crate) pane: Option<String>,
}

impl Saved {
    pub(crate) fn read(file: &Path) -> Result<Saved, Error> {
        let data = read_json(file)?;
        let text = |name: &str| data[name].as_str().map(String::from);
        Ok(Saved {
            session: text("session"),
            dogears: ledger::from_value(&data["dogears"]),
            workspace: text("workspace"),
            agent: text("agent"),
            pane: text("pane"),
        })
    }

    /// Writes the file, and removes the files of sessions long unused.
    /// With no dogears, no file is left behind.
    fn write(&self, file: &Path) -> Result<(), Error> {
        if self.dogears.is_empty() {
            return remove(file);
        }
        let mut data = json!({ "session": self.session, "dogears": self.dogears });
        for (name, value) in [
            ("workspace", &self.workspace),
            ("agent", &self.agent),
            ("pane", &self.pane),
        ] {
            if let Some(value) = value {
                data[name] = json!(value);
            }
        }
        write_json(file, &data)?;
        if let Some(dir) = file.parent() {
            sweep(dir);
        }
        Ok(())
    }
}

/// A session's file, as it is kept.
#[derive(Debug, Clone)]
pub(crate) struct Kept {
    /// The session's id.
    pub(crate) id: String,
    pub(crate) file: PathBuf,
    /// When the session last used the file.
    pub(crate) used: SystemTime,
    pub(crate) saved: Saved,
}

impl Kept {
    /// What `file` keeps, if it is a session's.
    pub(crate) fn read(file: PathBuf) -> Option<Kept> {
        if file.extension()? != "json" {
            return None;
        }
        let used = fs::metadata(&file).and_then(|meta| meta.modified()).ok()?;
        let saved = Saved::read(&file).ok()?;
        let id = saved
            .session
            .clone()
            .or_else(|| Some(file.file_stem()?.to_str()?.to_string()))?;
        Some(Kept {
            id,
            file,
            used,
            saved,
        })
    }

    /// The session's ledger, to read or change from outside the session.
    /// What the file says of where the session runs stays as it is, also
    /// when closing the last dogear removes the file and `Store::reopen`
    /// brings it back.
    pub(crate) fn store(&self) -> Store {
        Store::Session {
            id: self.id.clone(),
            file: self.file.clone(),
            workspace: self.saved.workspace.clone(),
            agent: self.saved.agent.clone(),
            pane: self.saved.pane.clone(),
        }
    }
}

/// The file of the session `id`, if it keeps one.
pub(crate) fn kept(id: &str) -> Option<Kept> {
    let name = format!("{}.json", safe(id));
    let file = state_dir()?.join("sessions").join(name);
    let used = fs::metadata(&file).and_then(|meta| meta.modified()).ok()?;
    let saved = Saved::read(&file).ok()?;
    Some(Kept {
        id: id.to_string(),
        file,
        used,
        saved,
    })
}

/// Every session's file, the last used first.
pub(crate) fn sessions() -> Vec<Kept> {
    let files = state_dir().and_then(|dir| fs::read_dir(dir.join("sessions")).ok());
    let mut kept: Vec<Kept> = files
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Kept::read(entry.path()))
        .collect();
    kept.sort_by(|a, b| (b.used, &a.id).cmp(&(a.used, &b.id)));
    kept
}

/// Every workspace's file, by the workspace's path.
pub(crate) fn workspaces() -> Vec<Store> {
    let files = state_dir().and_then(|dir| fs::read_dir(dir).ok());
    let mut found: Vec<(PathBuf, PathBuf)> = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|ext| ext == "json"))
        .filter_map(|file| {
            let root = read_json(&file).ok()?["workspace"].as_str()?.into();
            Some((root, file))
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .map(|(root, file)| Store::Workspace { root, file })
        .collect()
}

/// Marks `file` as used now, so `sweep` keeps it.
fn touch(file: &Path) {
    if let Ok(file) = fs::File::options().append(true).open(file) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Removes the session files in `dir` unused for longer than `KEPT`:
/// those of sessions that ended with dogears open and never came back.
fn sweep(dir: &Path) {
    let Ok(files) = fs::read_dir(dir) else {
        return;
    };
    for file in files.flatten() {
        let used = file.metadata().and_then(|meta| meta.modified());
        if used.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEPT)) {
            let _ = fs::remove_file(file.path());
        }
    }
}

impl Store {
    /// The ledger of `session`, its own file, or with none, the file of
    /// the workspace the current directory is in.
    pub fn open(session: Option<String>) -> Result<Store, Error> {
        match session.and_then(stated) {
            Some(id) => {
                let state = state_dir().ok_or_else(|| {
                    Error::new("dogear: no home directory to keep this session's dogears in")
                })?;
                let file = state.join("sessions").join(format!("{}.json", safe(&id)));
                Ok(Store::Session {
                    id,
                    file,
                    workspace: current_workspace(),
                    agent: None,
                    pane: pane_from_env(),
                })
            }
            None => {
                let dir = std::env::current_dir()
                    .map_err(|e| Error::new(format!("dogear: no working directory: {e}")))?;
                Store::workspace(&dir)
            }
        }
    }

    /// The ledger of the workspace `dir` is in.
    pub fn workspace(dir: &Path) -> Result<Store, Error> {
        let state = state_dir().ok_or_else(|| {
            Error::new("dogear: no home directory to keep this workspace's dogears in")
        })?;
        let root = workspace_root(dir);
        let file = workspace_file(&state, &root);
        Ok(Store::Workspace { root, file })
    }

    /// This ledger, as that of a session of `agent`. Any other ledger
    /// has no agent.
    pub fn by(mut self, name: Option<String>) -> Store {
        if let Store::Session { agent, .. } = &mut self {
            *agent = name.and_then(stated);
        }
        self
    }

    /// The entries as they are now. A session's read is a use of its file,
    /// which also learns where the session runs now.
    pub fn load(&self) -> Result<Vec<Entry>, Error> {
        match self {
            Store::Session {
                id,
                file,
                workspace,
                agent,
                pane,
            } => {
                let saved = Saved::read(file)?;
                let now = Saved {
                    session: Some(id.clone()),
                    dogears: saved.dogears.clone(),
                    workspace: workspace.clone().or_else(|| saved.workspace.clone()),
                    agent: agent.clone().or_else(|| saved.agent.clone()),
                    pane: pane.clone().or_else(|| saved.pane.clone()),
                };
                if now.dogears.is_empty() {
                    // A read never deletes a file: it may be one a newer or
                    // older server wrote, or corrupt.
                    return Ok(now.dogears);
                }
                if now == saved {
                    touch(file);
                } else {
                    now.write(file)?;
                }
                Ok(now.dogears)
            }
            Store::Workspace { file, .. } => Ok(ledger::from_value(&read_json(file)?["dogears"])),
        }
    }

    /// Closes `closed`, those still open. Whether any was.
    pub(crate) fn close(&self, closed: &[Entry]) -> Result<bool, Error> {
        let entries = self.load()?;
        let left = ledger::merge(&entries, closed, &[]);
        if left == entries {
            return Ok(false);
        }
        self.save(&left)?;
        Ok(true)
    }

    /// Takes back `entry`, closed here a moment ago, as it was and at its
    /// place `at`, unless its text is open again.
    pub(crate) fn reopen(&self, entry: &Entry, at: usize) -> Result<(), Error> {
        let mut entries = self.load()?;
        let text = ledger::fold(&entry.t);
        if entries.iter().all(|open| ledger::fold(&open.t) != text) {
            entries.insert(at.min(entries.len()), entry.clone());
            self.save(&entries)?;
        }
        Ok(())
    }

    /// Replaces the entries with `entries`. None leaves no file.
    pub fn save(&self, entries: &[Entry]) -> Result<(), Error> {
        match self {
            Store::Session {
                id,
                file,
                workspace,
                agent,
                pane,
            } => {
                let saved = Saved::read(file)?;
                let now = Saved {
                    session: Some(id.clone()),
                    dogears: entries.to_vec(),
                    workspace: workspace.clone().or(saved.workspace),
                    agent: agent.clone().or(saved.agent),
                    pane: pane.clone().or(saved.pane),
                };
                now.write(file)
            }
            Store::Workspace { root, file } => {
                if entries.is_empty() {
                    return remove(file);
                }
                let data = json!({ "workspace": root.to_string_lossy(), "dogears": entries });
                write_json(file, &data)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workspace_is_the_nearest_folder_with_git() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        let deep = repo.join("src").join("deep");
        fs::create_dir_all(&deep).unwrap();
        fs::write(repo.join(".git"), "gitdir: elsewhere\n").unwrap();
        let repo = repo.canonicalize().unwrap();
        assert_eq!(workspace_root(&deep), repo);
        assert_eq!(workspace_root(&repo), repo);

        let loose = tmp.path().join("loose");
        fs::create_dir_all(&loose).unwrap();
        assert_eq!(workspace_root(&loose), loose.canonicalize().unwrap());
    }

    #[test]
    fn a_workspace_file_is_named_for_people_and_hashed_for_uniqueness() {
        let file = workspace_file(Path::new("/s"), Path::new("/code/my repo"));
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("my_repo-") && name.ends_with(".json"),
            "{name}"
        );
        assert_ne!(
            file,
            workspace_file(Path::new("/s"), Path::new("/other/my repo"))
        );
        assert_eq!(ledger::fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(ledger::fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
